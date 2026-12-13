//! DNS 记录查询与期望值断言。

use crate::probe::config::{DnsConfig, DnsRecordType};
use crate::probe::outcome::ProbeOutcome;
use anyhow::{Context, Result};
use hickory_resolver::TokioResolver;
use hickory_resolver::config::{ConnectionConfig, NameServerConfig, ResolverConfig};
use hickory_resolver::net::{DnsError, NetError};
use hickory_resolver::proto::rr::{RData, RecordType};
use serde_json::{Map, Value};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};
use tokio::time::timeout;

/// 执行一次 DNS 查询。查询失败被转换为结构化探测错误；`Err` 仅保留给
/// 调用方需要感知的内部初始化失败（当前初始化失败也会形成 network 结果）。
pub async fn probe_dns(config: &DnsConfig, deadline: Duration) -> Result<ProbeOutcome> {
    let started = Instant::now();
    let resolver_text = config
        .resolver
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("system");
    let base_detail = detail(config, resolver_text);

    let remaining = || deadline.saturating_sub(started.elapsed());
    let resolver = match build_resolver(config.resolver.as_deref(), remaining()) {
        Ok(resolver) => resolver,
        Err(error) => {
            return Ok(error_outcome(
                started,
                base_detail,
                "network",
                format!("初始化 DNS resolver 失败: {error:#}"),
            ));
        }
    };

    let record_type = config.record_type;
    let query = resolver.lookup(config.name.trim(), hickory_type(record_type));
    match timeout(remaining(), query).await {
        Ok(Ok(lookup)) => {
            // 只统计所查询类型的答案；CNAME 跟随过程中的其他类型不计入。
            let record_count = lookup
                .answers()
                .iter()
                .filter(|record| record.record_type() == hickory_type(record_type))
                .count();
            let mut records = Vec::new();
            for record in lookup.answers() {
                if record.record_type() == hickory_type(record_type)
                    && let Some(value) = normalize_rdata(&record.data)
                {
                    push_unique(&mut records, value);
                }
            }

            if records.is_empty() {
                return Ok(error_outcome(
                    started,
                    base_detail,
                    "no_record",
                    format!("{} 没有 {} 记录", config.name, type_name(record_type)),
                ));
            }

            let missing = missing_expected(record_type, &records, &config.expected_values);
            let mut detail = base_detail;
            detail.insert(
                "records".to_string(),
                Value::Array(records.into_iter().map(Value::String).collect()),
            );
            detail.insert(
                "missingExpected".to_string(),
                Value::Array(missing.iter().cloned().map(Value::String).collect()),
            );
            let metrics = metrics(started, record_count);

            if missing.is_empty() {
                Ok(ProbeOutcome::healthy(elapsed_ms(started), metrics, detail))
            } else {
                Ok(ProbeOutcome::unhealthy(
                    elapsed_ms(started),
                    metrics,
                    detail,
                    "assertion",
                    format!("DNS 期望记录未全部命中，缺少: {}", missing.join(", ")),
                ))
            }
        }
        Ok(Err(error)) => {
            let kind = classify_dns_error(&error);
            let message = match kind {
                "dns" => format!("域名不存在或 DNS 响应错误: {error}"),
                "no_record" => format!("没有匹配的 DNS 记录: {error}"),
                "timeout" => format!("DNS 查询超时: {error}"),
                _ => format!("DNS 查询失败: {error}"),
            };
            Ok(error_outcome(started, base_detail, kind, message))
        }
        Err(_) => Ok(error_outcome(
            started,
            base_detail,
            "timeout",
            format!("DNS 查询超过 {} ms", deadline.as_millis()),
        )),
    }
}

fn build_resolver(raw: Option<&str>, deadline: Duration) -> Result<TokioResolver> {
    let mut builder = if let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) {
        let socket = parse_resolver(raw)?;
        let mut udp = ConnectionConfig::udp();
        udp.port = socket.port();
        let mut tcp = ConnectionConfig::tcp();
        tcp.port = socket.port();
        let name_server = NameServerConfig::new(socket.ip(), true, vec![udp, tcp]);
        TokioResolver::builder_with_config(
            ResolverConfig::from_name_servers(vec![name_server]),
            Default::default(),
        )
    } else {
        TokioResolver::builder_tokio().context("读取系统 DNS 配置失败")?
    };
    builder.options_mut().timeout = deadline;
    // 整体探测已有 deadline；避免 Hickory 的默认多次重试放大查询耗时。
    builder.options_mut().attempts = 1;
    builder.build().context("构建 DNS resolver 失败")
}

fn parse_resolver(raw: &str) -> Result<SocketAddr> {
    raw.parse::<SocketAddr>()
        .or_else(|_| raw.parse::<IpAddr>().map(|ip| SocketAddr::new(ip, 53)))
        .with_context(|| format!("DNS resolver 必须是 IP 或 IP:53: {raw}"))
}

const fn hickory_type(record_type: DnsRecordType) -> RecordType {
    match record_type {
        DnsRecordType::A => RecordType::A,
        DnsRecordType::AAAA => RecordType::AAAA,
        DnsRecordType::CNAME => RecordType::CNAME,
        DnsRecordType::MX => RecordType::MX,
        DnsRecordType::TXT => RecordType::TXT,
        DnsRecordType::NS => RecordType::NS,
    }
}

const fn type_name(record_type: DnsRecordType) -> &'static str {
    match record_type {
        DnsRecordType::A => "A",
        DnsRecordType::AAAA => "AAAA",
        DnsRecordType::CNAME => "CNAME",
        DnsRecordType::MX => "MX",
        DnsRecordType::TXT => "TXT",
        DnsRecordType::NS => "NS",
    }
}

fn normalize_name(name: &str) -> String {
    let value = name.trim().to_ascii_lowercase();
    value.strip_suffix('.').unwrap_or(&value).to_string()
}

/// 将 RDATA 转为稳定的单条展示值：域名去末尾根点并转小写；TXT 的多个
/// character-string 直接拼接；MX 展示为 "priority host"。
fn normalize_rdata(data: &RData) -> Option<String> {
    match data {
        RData::A(address) => Some(address.0.to_string()),
        RData::AAAA(address) => Some(address.0.to_string()),
        RData::CNAME(name) => Some(normalize_name(&name.0.to_utf8())),
        RData::NS(name) => Some(normalize_name(&name.0.to_utf8())),
        RData::MX(mx) => Some(format!(
            "{} {}",
            mx.preference,
            normalize_name(&mx.exchange.to_utf8())
        )),
        RData::TXT(txt) => {
            // TXT 是任意字节文本，不能像域名一样裁剪末尾点或转小写。
            let bytes: Vec<u8> = txt.txt_data.iter().flatten().copied().collect();
            Some(String::from_utf8_lossy(&bytes).into_owned())
        }
        _ => None,
    }
}

/// 每个期望值独立匹配任一实际记录，全部命中才返回空列表。
/// 域名忽略两端空白、大小写和末尾根点；MX 可填主机名或完整
/// "priority host"；TXT 保留期望文本的首尾空白并逐字比较。
fn missing_expected(
    record_type: DnsRecordType,
    records: &[String],
    expected: &[String],
) -> Vec<String> {
    expected
        .iter()
        .filter(|value| !value.trim().is_empty())
        .map(|value| {
            if record_type == DnsRecordType::TXT {
                value.as_str()
            } else {
                value.trim()
            }
        })
        .filter(|expected| {
            !records
                .iter()
                .any(|actual| record_matches(record_type, actual, expected))
        })
        .map(str::to_string)
        .collect()
}

fn record_matches(record_type: DnsRecordType, actual: &str, expected: &str) -> bool {
    match record_type {
        DnsRecordType::CNAME | DnsRecordType::NS => {
            normalize_name(actual) == normalize_name(expected)
        }
        DnsRecordType::MX => mx_matches(actual, expected),
        DnsRecordType::A | DnsRecordType::AAAA => actual
            .parse::<IpAddr>()
            .ok()
            .zip(expected.parse::<IpAddr>().ok())
            .is_some_and(|(actual, expected)| actual == expected),
        // TXT 必须保持大小写、空白与内容。
        DnsRecordType::TXT => actual == expected,
    }
}

fn mx_matches(actual: &str, expected: &str) -> bool {
    let Some((actual_priority, actual_host)) = parse_mx(actual) else {
        return false;
    };
    if let Some((expected_priority, expected_host)) = parse_mx(expected) {
        actual_priority == expected_priority
            && normalize_name(actual_host) == normalize_name(expected_host)
    } else {
        // 只填主机名时不限制优先级，便于匹配多台 MX。
        normalize_name(actual_host) == normalize_name(expected)
    }
}

fn parse_mx(value: &str) -> Option<(u16, &str)> {
    let mut parts = value.split_whitespace();
    let priority = parts.next()?.parse::<u16>().ok()?;
    let host = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    Some((priority, host))
}

fn push_unique(values: &mut Vec<String>, value: String) {
    // 空 TXT 是合法记录，因此不能在这里按空字符串过滤。
    if !values.contains(&value) {
        values.push(value);
    }
}

fn classify_dns_error(error: &NetError) -> &'static str {
    match error {
        NetError::Timeout => "timeout",
        NetError::Io(io) if io.kind() == std::io::ErrorKind::TimedOut => "timeout",
        error if error.is_nx_domain() => "dns",
        error if error.is_no_records_found() => "no_record",
        NetError::Dns(DnsError::ResponseCode(_)) => "dns",
        _ => "network",
    }
}

fn elapsed_ms(started: Instant) -> u64 {
    started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64
}

fn metrics(started: Instant, record_count: usize) -> Map<String, Value> {
    let mut metrics = Map::new();
    metrics.insert("durationMs".to_string(), Value::from(elapsed_ms(started)));
    metrics.insert("recordCount".to_string(), Value::from(record_count));
    metrics
}

fn detail(config: &DnsConfig, resolver: &str) -> Map<String, Value> {
    let mut detail = Map::new();
    detail.insert(
        "name".to_string(),
        Value::String(config.name.trim().to_string()),
    );
    detail.insert(
        "recordType".to_string(),
        Value::String(type_name(config.record_type).to_string()),
    );
    detail.insert("resolver".to_string(), Value::String(resolver.to_string()));
    detail
}

fn error_outcome(
    started: Instant,
    mut detail: Map<String, Value>,
    kind: &str,
    message: String,
) -> ProbeOutcome {
    detail.insert("records".to_string(), Value::Array(Vec::new()));
    detail.insert("missingExpected".to_string(), Value::Array(Vec::new()));
    ProbeOutcome::error(
        elapsed_ms(started),
        metrics(started, 0),
        detail,
        kind,
        message,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use hickory_resolver::proto::rr::Name;
    use hickory_resolver::proto::rr::rdata::{CNAME, MX, NS, TXT};
    use std::str::FromStr;

    fn name(value: &str) -> Name {
        Name::from_str(value).unwrap()
    }

    #[test]
    fn normalizes_names_and_ipv6() {
        assert_eq!(normalize_name("NS.Example.COM."), "ns.example.com");
        let cname = RData::CNAME(CNAME(name("Alias.Example.COM.")));
        assert_eq!(
            normalize_rdata(&cname).as_deref(),
            Some("alias.example.com")
        );
        let ns = RData::NS(NS(name("Ns.Example.COM.")));
        assert_eq!(normalize_rdata(&ns).as_deref(), Some("ns.example.com"));
        let aaaa = "2001:db8::1".parse().unwrap();
        assert_eq!(
            normalize_rdata(&RData::AAAA(hickory_resolver::proto::rr::rdata::AAAA(aaaa)))
                .as_deref(),
            Some("2001:db8::1")
        );
    }

    #[test]
    fn concatenates_txt_without_changing_text() {
        let txt = TXT::try_new([&b"v=spf1 "[..], &b"include:example.com"[..]].into_iter()).unwrap();
        let record = normalize_rdata(&RData::TXT(txt)).unwrap();
        assert_eq!(record, "v=spf1 include:example.com");
        assert!(record_matches(
            DnsRecordType::TXT,
            &record,
            "v=spf1 include:example.com"
        ));
        assert!(!record_matches(
            DnsRecordType::TXT,
            &record,
            "V=SPF1 include:example.com"
        ));
        assert!(!record_matches(DnsRecordType::TXT, "v=spf1.", "v=spf1"));
        assert!(record_matches(DnsRecordType::TXT, " spf1 ", " spf1 "));
        assert!(!record_matches(DnsRecordType::TXT, " spf1 ", "spf1"));
    }

    #[test]
    fn mx_supports_full_and_hostname_expected_values() {
        let mx = RData::MX(MX::new(10, name("Mail.Example.COM.")));
        let record = normalize_rdata(&mx).unwrap();
        assert_eq!(record, "10 mail.example.com");
        assert!(record_matches(
            DnsRecordType::MX,
            &record,
            "mail.example.com"
        ));
        assert!(record_matches(
            DnsRecordType::MX,
            &record,
            "MAIL.EXAMPLE.COM."
        ));
        assert!(record_matches(
            DnsRecordType::MX,
            &record,
            "10 mail.example.com."
        ));
        assert!(!record_matches(
            DnsRecordType::MX,
            &record,
            "20 mail.example.com"
        ));
    }

    #[test]
    fn expected_values_require_every_value() {
        let records = vec!["192.0.2.1".to_string(), "192.0.2.2".to_string()];
        assert!(
            missing_expected(
                DnsRecordType::A,
                &records,
                &["192.0.2.1".into(), "192.0.2.2".into()]
            )
            .is_empty()
        );
        assert_eq!(
            missing_expected(
                DnsRecordType::A,
                &records,
                &["192.0.2.2".into(), "192.0.2.3".into()]
            ),
            vec!["192.0.2.3"]
        );
        assert!(record_matches(
            DnsRecordType::AAAA,
            "2001:db8::1",
            "2001:0db8:0000:0000:0000:0000:0000:0001"
        ));
    }

    #[test]
    fn missing_mx_host_is_reported_once() {
        let records = vec!["10 mail.example.com".to_string()];
        let missing = missing_expected(
            DnsRecordType::MX,
            &records,
            &["mail.example.com".into(), "20 backup.example.com.".into()],
        );
        assert_eq!(missing, vec!["20 backup.example.com."]);
    }

    #[test]
    fn resolver_accepts_ip_and_ip_port() {
        assert_eq!(
            parse_resolver("1.1.1.1").unwrap(),
            "1.1.1.1:53".parse().unwrap()
        );
        assert_eq!(
            parse_resolver("[2001:db8::1]:5353").unwrap(),
            "[2001:db8::1]:5353".parse().unwrap()
        );
        assert!(parse_resolver("dns.example.com").is_err());
    }
}
