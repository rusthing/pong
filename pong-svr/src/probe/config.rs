//! # 协议配置与严格校验
//!
//! 数据库中的 `config_json` 只保存非敏感字段；秘密 HTTP 头由 `secret_json`
//! 单独加密。所有结构默认拒绝未知字段，避免把拼写错误当成静默默认值执行。

use anyhow::{Context, bail};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, SocketAddr};
use url::Url;

/// 配置结构版本；不兼容变更必须提升版本号。
pub const CONFIG_VERSION: u16 = 1;
/// 单次探测允许的最大包/连接数。
pub const MAX_PROBE_PACKETS: u32 = 20;
/// 最大标签数。
pub const MAX_TAGS: usize = 20;
/// 单个响应正文摘要的最大字符数。
pub const MAX_BODY_EXCERPT_CHARS: usize = 2_000;

/// 版本化协议配置 envelope。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "protocol", rename_all = "kebab-case", deny_unknown_fields)]
pub enum ProbeConfig {
    /// ICMP。
    Icmp(IcmpConfig),
    /// TCP。
    Tcp(TcpConfig),
    /// HTTP。
    Http(Box<HttpConfig>),
    /// DNS。
    Dns(DnsConfig),
    /// TLS。
    Tls(TlsConfig),
}

/// 通用质量阈值；`None` 表示不检查该指标。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QualityThresholds {
    /// 最大允许丢包率百分比（0..=100）。
    pub max_loss_percent: Option<f64>,
    /// 最大平均 RTT（毫秒）。
    pub max_rtt_avg_ms: Option<u64>,
    /// 最大单次 RTT（毫秒）。
    pub max_rtt_max_ms: Option<u64>,
}

/// ICMP 配置。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IcmpConfig {
    /// 配置版本。
    #[serde(default = "version")]
    pub version: u16,
    /// 主机名或 IP。
    pub host: String,
    /// 单次探测包数。
    #[serde(default = "default_packets")]
    pub packets: u32,
    /// 包间隔毫秒。
    #[serde(default = "default_packet_interval_ms")]
    pub packet_interval_ms: u64,
    /// 质量阈值。
    #[serde(default)]
    pub quality: QualityThresholds,
}

/// TCP 配置。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TcpConfig {
    /// 配置版本。
    #[serde(default = "version")]
    pub version: u16,
    /// 主机名或 IP。
    pub host: String,
    /// 端口。
    pub port: u16,
    /// 单次探测连接数。
    #[serde(default = "default_packets")]
    pub attempts: u32,
    /// 连接间隔毫秒。
    #[serde(default = "default_packet_interval_ms")]
    pub attempt_interval_ms: u64,
    /// 质量阈值。
    #[serde(default)]
    pub quality: QualityThresholds,
}

/// HTTP 配置。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HttpConfig {
    /// 配置版本。
    #[serde(default = "version")]
    pub version: u16,
    /// 完整 HTTP/HTTPS URL。
    pub url: String,
    /// 请求方法。
    #[serde(default = "default_method")]
    pub method: String,
    /// 普通请求头；敏感头必须放入 `secret_headers` 或直接由服务端识别。
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// 用户指定需要加密的头名称；已知敏感头也会强制加密。
    #[serde(default)]
    pub secret_headers: BTreeSet<String>,
    /// 请求体；仅允许文本类内容，大小受限。
    #[serde(default)]
    pub body: Option<String>,
    /// 是否跟随重定向。
    #[serde(default = "default_true")]
    pub follow_redirects: bool,
    /// 是否校验 TLS 证书；关闭时有明确安全风险。
    #[serde(default = "default_true")]
    pub verify_tls: bool,
    /// 期望状态码，支持单个码、闭区间和 `2xx` 形式。
    #[serde(default = "default_expected_status")]
    pub expected_status: Vec<String>,
    /// 正文必须包含的文本。
    #[serde(default)]
    pub body_contains: Vec<String>,
    /// 正文不得包含的文本。
    #[serde(default)]
    pub body_not_contains: Vec<String>,
    /// 正文匹配正则。
    #[serde(default)]
    pub body_regex: Option<String>,
    /// 最大响应时间毫秒；为空时使用目标超时。
    pub max_response_ms: Option<u64>,
    /// 是否保存响应正文摘要；默认保存最多 500 字符。
    #[serde(default = "default_body_excerpt_chars")]
    pub body_excerpt_chars: usize,
}

/// DNS 配置。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DnsConfig {
    /// 配置版本。
    #[serde(default = "version")]
    pub version: u16,
    /// 待查询域名。
    pub name: String,
    /// 记录类型。
    #[serde(default = "default_record_type")]
    pub record_type: DnsRecordType,
    /// 指定 DNS 服务器，如 `1.1.1.1:53`；为空使用系统配置。
    pub resolver: Option<String>,
    /// 期望记录值；全部包含才算通过。
    #[serde(default)]
    pub expected_values: Vec<String>,
}

/// 支持的 DNS 记录类型。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "UPPERCASE")]
pub enum DnsRecordType {
    /// IPv4。
    #[default]
    A,
    /// IPv6。
    AAAA,
    /// 别名。
    CNAME,
    /// 邮件交换。
    MX,
    /// 文本。
    TXT,
    /// 域名服务器。
    NS,
}

/// TLS 证书配置。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TlsConfig {
    /// 配置版本。
    #[serde(default = "version")]
    pub version: u16,
    /// 主机名或 IP。
    pub host: String,
    /// TLS 端口。
    #[serde(default = "default_tls_port")]
    pub port: u16,
    /// SNI；为空使用 host。
    pub sni: Option<String>,
    /// 是否校验证书链与主机名。
    #[serde(default = "default_true")]
    pub verify_hostname: bool,
    /// 最小剩余有效天数。
    #[serde(default = "default_min_days")]
    pub min_remaining_days: i64,
    /// 最大握手耗时毫秒；为空使用目标超时。
    pub max_handshake_ms: Option<u64>,
}

fn version() -> u16 {
    CONFIG_VERSION
}
fn default_packets() -> u32 {
    3
}
fn default_packet_interval_ms() -> u64 {
    200
}
fn default_method() -> String {
    "GET".to_string()
}
fn default_true() -> bool {
    true
}
fn default_expected_status() -> Vec<String> {
    vec!["200-399".to_string()]
}
fn default_body_excerpt_chars() -> usize {
    500
}
fn default_record_type() -> DnsRecordType {
    DnsRecordType::A
}
fn default_tls_port() -> u16 {
    443
}
fn default_min_days() -> i64 {
    14
}

impl ProbeConfig {
    /// 按协议解析 envelope 并执行语义校验，返回规范化 JSON。
    pub fn parse_and_normalize(protocol: i16, raw: &str) -> anyhow::Result<Self> {
        if raw.trim().is_empty() {
            bail!("协议配置不能为空");
        }
        let mut value: serde_json::Value =
            serde_json::from_str(raw).context("协议配置不是合法 JSON")?;
        let object = value
            .as_object_mut()
            .ok_or_else(|| anyhow::anyhow!("协议配置必须是 JSON 对象"))?;
        // 允许前端省略 envelope 的 protocol，由目标上的协议字段补齐；若提交则必须一致。
        if let Some(actual) = object.get("protocol").and_then(|v| v.as_str()) {
            let expected = protocol_name(protocol)?;
            if actual != expected {
                bail!("协议配置 protocol={actual} 与目标协议 {expected} 不一致");
            }
        } else {
            object.insert(
                "protocol".to_string(),
                serde_json::Value::String(protocol_name(protocol)?.to_string()),
            );
        }
        let config: Self = serde_json::from_value(value).context("协议配置字段不合法")?;
        config.validate()?;
        Ok(config)
    }

    /// 校验各协议语义。
    pub fn validate(&self) -> anyhow::Result<()> {
        match self {
            Self::Icmp(c) => {
                validate_version(c.version)?;
                validate_host(&c.host)?;
                validate_count(c.packets)?;
                validate_interval(c.packet_interval_ms)?;
                validate_quality(&c.quality)?;
            }
            Self::Tcp(c) => {
                validate_version(c.version)?;
                validate_host(&c.host)?;
                validate_port(c.port)?;
                validate_count(c.attempts)?;
                validate_interval(c.attempt_interval_ms)?;
                validate_quality(&c.quality)?;
            }
            Self::Http(c) => c.validate()?,
            Self::Dns(c) => {
                validate_version(c.version)?;
                validate_host(&c.name)?;
                if let Some(resolver) = c.resolver.as_deref().filter(|v| !v.trim().is_empty()) {
                    parse_resolver(resolver)?;
                }
                if c.expected_values.iter().any(|v| v.trim().is_empty()) {
                    bail!("DNS 期望记录值不能是空字符串");
                }
            }
            Self::Tls(c) => {
                validate_version(c.version)?;
                validate_host(&c.host)?;
                validate_port(c.port)?;
                if c.min_remaining_days < 0 || c.min_remaining_days > 3650 {
                    bail!("证书最小剩余天数必须在 0..=3650 之间");
                }
                if let Some(ms) = c.max_handshake_ms
                    && !(100..=60_000).contains(&ms)
                {
                    bail!("TLS 握手阈值必须在 100..=60000 毫秒之间");
                }
            }
        }
        Ok(())
    }

    /// 规范化为紧凑 JSON。
    pub fn to_json(&self) -> anyhow::Result<String> {
        Ok(serde_json::to_string(self)?)
    }

    /// 目标展示地址。
    pub fn display_address(&self) -> String {
        match self {
            Self::Icmp(c) => c.host.clone(),
            Self::Tcp(c) => format!("{}:{}", c.host, c.port),
            Self::Http(c) => c.url.clone(),
            Self::Dns(c) => format!("{} {:?}", c.name, c.record_type),
            Self::Tls(c) => format!("{}:{}", c.host, c.port),
        }
    }

    /// 协议名。
    pub const fn protocol_name(&self) -> &'static str {
        match self {
            Self::Icmp(_) => "icmp",
            Self::Tcp(_) => "tcp",
            Self::Http(_) => "http",
            Self::Dns(_) => "dns",
            Self::Tls(_) => "tls",
        }
    }
}

impl HttpConfig {
    fn validate(&self) -> anyhow::Result<()> {
        validate_version(self.version)?;
        let url = Url::parse(&self.url).context("HTTP URL 不合法")?;
        if !matches!(url.scheme(), "http" | "https") {
            bail!("HTTP URL 只允许 http/https");
        }
        let method = self.method.trim().to_ascii_uppercase();
        if !matches!(
            method.as_str(),
            "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE"
        ) {
            bail!("不支持的 HTTP 方法 {method}");
        }
        if self.headers.len() > 50 || self.secret_headers.len() > 50 {
            bail!("请求头数量不能超过 50");
        }
        for name in self.headers.keys() {
            validate_header_name(name)?;
            if self
                .secret_headers
                .iter()
                .any(|secret| secret.eq_ignore_ascii_case(name))
            {
                bail!(
                    "请求头 {name} 同时出现在普通 headers 与 secretHeaders；请从普通 headers 删除，避免明文保存"
                );
            }
            if is_sensitive_header(name) {
                bail!("敏感请求头 {name} 必须放入 secretHeaders 加密通道");
            }
        }
        for name in &self.secret_headers {
            validate_header_name(name)?;
        }
        for value in self.headers.values() {
            if value.len() > 8_000 || value.contains(['\r', '\n']) {
                bail!("普通请求头值过长或包含换行");
            }
        }
        if let Some(body) = &self.body
            && body.len() > 64 * 1024
        {
            bail!("请求体不能超过 64 KiB");
        }
        for status in &self.expected_status {
            validate_status_pattern(status)?;
        }
        if self.body_contains.len() > 20
            || self.body_not_contains.len() > 20
            || self.body_contains.iter().any(|v| v.is_empty())
            || self.body_not_contains.iter().any(|v| v.is_empty())
        {
            bail!("正文包含/不包含规则最多 20 条，且不能为空");
        }
        if let Some(pattern) = self.body_regex.as_deref().filter(|v| !v.is_empty()) {
            regex::Regex::new(pattern).map_err(|e| anyhow::anyhow!("正文正则不合法: {e}"))?;
        }
        if let Some(ms) = self.max_response_ms
            && !(100..=60_000).contains(&ms)
        {
            bail!("HTTP 响应时间阈值必须在 100..=60000 毫秒之间");
        }
        if self.body_excerpt_chars > MAX_BODY_EXCERPT_CHARS {
            bail!("响应摘要最多保存 {MAX_BODY_EXCERPT_CHARS} 字符");
        }
        Ok(())
    }
}

/// 已知敏感头，即使用户未显式标记也禁止进入普通配置。
pub fn is_sensitive_header(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "authorization"
            | "proxy-authorization"
            | "cookie"
            | "set-cookie"
            | "x-api-key"
            | "x-auth-token"
    )
}

fn protocol_name(protocol: i16) -> anyhow::Result<&'static str> {
    match protocol {
        0 => Ok("icmp"),
        1 => Ok("tcp"),
        2 => Ok("http"),
        3 => Ok("dns"),
        4 => Ok("tls"),
        other => bail!("未知协议类型 {other}"),
    }
}

fn validate_version(version: u16) -> anyhow::Result<()> {
    if version != CONFIG_VERSION {
        bail!("不支持的协议配置版本 {version}，当前为 {CONFIG_VERSION}");
    }
    Ok(())
}

fn validate_host(host: &str) -> anyhow::Result<()> {
    let host = host.trim();
    if host.is_empty()
        || host.len() > 253
        || host.contains('/')
        || host.contains(char::is_whitespace)
    {
        bail!("主机名/IP 不合法");
    }
    // IP 直接通过；域名只做保守字符与标签校验，实际解析由探测器返回明确错误。
    if host.parse::<IpAddr>().is_ok() {
        return Ok(());
    }
    if host.split('.').any(|label| {
        label.is_empty()
            || label.len() > 63
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            || label.starts_with('-')
            || label.ends_with('-')
    }) {
        bail!("主机名/IP 不合法: {host}");
    }
    Ok(())
}

fn validate_port(port: u16) -> anyhow::Result<()> {
    if port == 0 {
        bail!("端口必须在 1..=65535 之间");
    }
    Ok(())
}

fn validate_count(count: u32) -> anyhow::Result<()> {
    if !(1..=MAX_PROBE_PACKETS).contains(&count) {
        bail!("包/连接数必须在 1..={MAX_PROBE_PACKETS} 之间");
    }
    Ok(())
}

fn validate_interval(ms: u64) -> anyhow::Result<()> {
    if ms > 60_000 {
        bail!("包/连接间隔不能超过 60000 毫秒");
    }
    Ok(())
}

fn validate_quality(quality: &QualityThresholds) -> anyhow::Result<()> {
    if let Some(loss) = quality.max_loss_percent
        && (!loss.is_finite() || !(0.0..=100.0).contains(&loss))
    {
        bail!("最大丢包率必须在 0..=100 之间");
    }
    for value in [quality.max_rtt_avg_ms, quality.max_rtt_max_ms] {
        if let Some(ms) = value
            && (ms == 0 || ms > 60_000)
        {
            bail!("RTT 阈值必须在 1..=60000 毫秒之间");
        }
    }
    Ok(())
}

fn validate_header_name(name: &str) -> anyhow::Result<()> {
    if name.is_empty()
        || name.len() > 100
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        bail!("HTTP 请求头名称不合法: {name}");
    }
    Ok(())
}

fn validate_status_pattern(raw: &str) -> anyhow::Result<()> {
    let value = raw.trim();
    let range = value.split_once("..").or_else(|| value.split_once('-'));
    let valid = if let Some((start, end)) = range {
        match (start.parse::<u16>(), end.parse::<u16>()) {
            (Ok(start), Ok(end)) => (100..=599).contains(&start) && start <= end && end <= 599,
            _ => false,
        }
    } else if let Some(family) = value
        .strip_suffix("xx")
        .or_else(|| value.strip_suffix("XX"))
    {
        matches!(family, "1" | "2" | "3" | "4" | "5")
    } else {
        value
            .parse::<u16>()
            .is_ok_and(|code| (100..=599).contains(&code))
    };
    if !valid {
        bail!("期望状态码 {raw:?} 不合法，可使用 200、200-399 或 2xx");
    }
    Ok(())
}

fn parse_resolver(raw: &str) -> anyhow::Result<SocketAddr> {
    raw.parse::<SocketAddr>()
        .or_else(|_| raw.parse::<IpAddr>().map(|ip| SocketAddr::new(ip, 53)))
        .map_err(|_| anyhow::anyhow!("DNS 服务器必须是 IP 或 IP:53 形式的 SocketAddr"))
}

/// 解析标签 JSON，并限制为简单字符串键值。
pub fn parse_tags(raw: Option<&str>) -> anyhow::Result<BTreeMap<String, String>> {
    let Some(raw) = raw.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(BTreeMap::new());
    };
    let map: BTreeMap<String, serde_json::Value> =
        serde_json::from_str(raw).context("标签必须是 JSON 对象")?;
    if map.len() > MAX_TAGS {
        bail!("标签数量不能超过 {MAX_TAGS}");
    }
    let mut result = BTreeMap::new();
    for (key, value) in map {
        if key.is_empty()
            || key.len() > 50
            || !key
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '-' || c == '.')
        {
            bail!("标签键 {key:?} 不合法");
        }
        let value = match value {
            serde_json::Value::String(value) => value,
            serde_json::Value::Number(value) => value.to_string(),
            serde_json::Value::Bool(value) => value.to_string(),
            _ => bail!("标签 {key} 的值必须是字符串、数字或布尔值"),
        };
        if value.len() > 200 {
            bail!("标签 {key} 的值不能超过 200 字符");
        }
        result.insert(key, value);
    }
    Ok(result)
}

/// 解析请求/响应中的结构化 JSON，统一错误上下文。
pub fn parse_json<T: DeserializeOwned>(raw: &str) -> anyhow::Result<T> {
    Ok(serde_json::from_str(raw)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(protocol: i16, raw: &str) -> anyhow::Result<ProbeConfig> {
        ProbeConfig::parse_and_normalize(protocol, raw)
    }

    #[test]
    fn accepts_tcp_and_normalizes_envelope() {
        let config = parse(1, r#"{"host":"127.0.0.1","port":80}"#).unwrap();
        assert_eq!(config.protocol_name(), "tcp");
        assert!(config.to_json().unwrap().contains("\"protocol\":\"tcp\""));
    }

    #[test]
    fn rejects_unknown_protocol_fields() {
        assert!(parse(1, r#"{"host":"127.0.0.1","port":80,"unexpected":true}"#).is_err());
    }

    #[test]
    fn rejects_bad_ports_counts_and_quality() {
        assert!(parse(1, r#"{"host":"localhost","port":0}"#).is_err());
        assert!(parse(0, r#"{"host":"localhost","packets":0}"#).is_err());
        assert!(
            parse(
                0,
                r#"{"host":"localhost","quality":{"maxLossPercent":101}}"#
            )
            .is_err()
        );
        assert!(parse(0, r#"{"host":"localhost","quality":{"maxLossPercent":50}}"#).is_ok());
    }

    #[test]
    fn http_requires_sensitive_headers_in_secret_channel() {
        let err = parse(
            2,
            r#"{"url":"https://example.com","headers":{"Authorization":"Bearer x"}}"#,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("secretHeaders"));
        let ok = parse(
            2,
            r#"{"url":"https://example.com","headers":{"X-Test":"a"},"secretHeaders":["Authorization"]}"#,
        );
        assert!(ok.is_ok());

        let duplicate = parse(
            2,
            r#"{"url":"https://example.com","headers":{"authorization":"Bearer plaintext"},"secretHeaders":["Authorization"]}"#,
        )
        .unwrap_err()
        .to_string();
        assert!(duplicate.contains("同时出现"));
    }

    #[test]
    fn validates_http_assertions_and_status_patterns() {
        assert!(parse(2, r#"{"url":"ftp://example.com"}"#).is_err());
        assert!(parse(2, r#"{"url":"https://example.com","bodyRegex":"["}"#).is_err());
        assert!(
            parse(
                2,
                r#"{"url":"https://example.com","expectedStatus":["2xx","404"]}"#
            )
            .is_ok()
        );
        assert!(
            parse(
                2,
                r#"{"url":"https://example.com","expectedStatus":["600"]}"#
            )
            .is_err()
        );
    }

    #[test]
    fn validates_dns_and_tls() {
        assert!(
            parse(
                3,
                r#"{"name":"example.com","recordType":"MX","expectedValues":[""]}"#
            )
            .is_err()
        );
        assert!(
            parse(
                3,
                r#"{"name":"example.com","recordType":"TXT","resolver":"1.1.1.1"}"#
            )
            .is_ok()
        );
        assert!(
            parse(
                4,
                r#"{"host":"example.com","port":443,"minRemainingDays":14}"#
            )
            .is_ok()
        );
        assert!(
            parse(
                4,
                r#"{"host":"example.com","port":443,"minRemainingDays":-1}"#
            )
            .is_err()
        );
    }

    #[test]
    fn tags_are_limited_and_simple() {
        let tags = parse_tags(Some(r#"{"env":"prod","rank":1,"enabled":true}"#)).unwrap();
        assert_eq!(tags.get("env").unwrap(), "prod");
        assert!(parse_tags(Some(r#"{"bad":{"nested":true}}"#)).is_err());
        assert!(parse_tags(Some("[]")).is_err());
    }
}
