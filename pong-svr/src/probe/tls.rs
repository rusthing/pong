//! TLS 连接、证书链/主机名校验与证书有效期探测。

use crate::probe::config::TlsConfig;
use crate::probe::outcome::ProbeOutcome;
use anyhow::{Context, Result, bail};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{WebPkiSupportedAlgorithms, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    ClientConfig, DigitallySignedStruct, Error as RustlsError, ProtocolVersion, RootCertStore,
    SignatureScheme,
};
use serde_json::{Map, Value};
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::{TcpStream, lookup_host};
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use x509_parser::prelude::{ASN1Time, parse_x509_certificate};

const SECONDS_PER_DAY: i64 = 86_400;

/// 执行一次 TCP + TLS 握手，并检查叶子证书剩余有效期。
/// DNS、网络、握手和证书解析失败均转换为结构化探测结果。
pub async fn probe_tls(config: &TlsConfig, deadline: Duration) -> Result<ProbeOutcome> {
    let started = Instant::now();
    let sni = config
        .sni
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(config.host.trim());
    let mut base_detail = detail(config, sni);
    base_detail.insert(
        "hostnameVerified".to_string(),
        Value::Bool(config.verify_hostname),
    );

    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let builder = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .context("初始化 TLS 协议版本失败")?;
    let tls_config = if config.verify_hostname {
        let roots = match load_system_roots() {
            Ok(roots) => roots,
            Err(error) => {
                return Ok(error_outcome(
                    started,
                    base_detail,
                    "tls",
                    format!("加载系统可信根证书失败: {error:#}"),
                    None,
                ));
            }
        };
        builder.with_root_certificates(roots).with_no_client_auth()
    } else {
        // 风险：此分支完全跳过证书链、有效期与主机名身份验证，只适用于
        // 明确需要观察自签名/主机名不匹配证书的探测场景，不能用于安全通信。
        let verifier = NoCertificateVerification {
            supported: provider.signature_verification_algorithms,
        };
        builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(verifier))
            .with_no_client_auth()
    };
    let connector = TlsConnector::from(Arc::new(tls_config));

    let address = (config.host.trim(), config.port);
    let remaining = || deadline.saturating_sub(started.elapsed());
    let addresses = match timeout(remaining(), lookup_host(address)).await {
        Ok(Ok(addresses)) => addresses.collect::<Vec<_>>(),
        Ok(Err(error)) => {
            return Ok(error_outcome(
                started,
                base_detail,
                "dns",
                format!("TLS 目标域名解析失败: {error}"),
                None,
            ));
        }
        Err(_) => {
            return Ok(error_outcome(
                started,
                base_detail,
                "timeout",
                format!("DNS 解析超过 {} ms", deadline.as_millis()),
                None,
            ));
        }
    };
    if addresses.is_empty() {
        return Ok(error_outcome(
            started,
            base_detail,
            "dns",
            "TLS 目标域名没有可用地址".to_string(),
            None,
        ));
    }

    let stream = match timeout(remaining(), TcpStream::connect(addresses.as_slice())).await {
        Ok(Ok(stream)) => stream,
        Ok(Err(error)) => {
            let kind = if error.kind() == std::io::ErrorKind::TimedOut {
                "timeout"
            } else {
                "tls"
            };
            return Ok(error_outcome(
                started,
                base_detail,
                kind,
                format!("TCP 连接失败: {error}"),
                None,
            ));
        }
        Err(_) => {
            return Ok(error_outcome(
                started,
                base_detail,
                "timeout",
                format!("TCP 连接超过 {} ms", deadline.as_millis()),
                None,
            ));
        }
    };

    let server_name = match ServerName::try_from(sni.to_string()) {
        Ok(name) => name,
        Err(error) => {
            return Ok(error_outcome(
                started,
                base_detail,
                "tls",
                format!("SNI/主机名不合法: {error}"),
                None,
            ));
        }
    };
    let handshake_budget = config
        .max_handshake_ms
        .map(Duration::from_millis)
        .unwrap_or(deadline)
        .min(remaining());
    let stream = match timeout(handshake_budget, connector.connect(server_name, stream)).await {
        Ok(Ok(stream)) => stream,
        Ok(Err(error)) => {
            let kind = classify_handshake_error(&error);
            return Ok(error_outcome(
                started,
                base_detail,
                kind,
                format!("TLS 握手/证书校验失败: {error}"),
                None,
            ));
        }
        Err(_) => {
            return Ok(error_outcome(
                started,
                base_detail,
                "timeout",
                format!("TLS 握手超过 {} ms", handshake_budget.as_millis()),
                None,
            ));
        }
    };
    let (_, connection) = stream.get_ref();
    if let Some(protocol) = connection.protocol_version().map(protocol_name) {
        base_detail.insert("protocol".to_string(), Value::String(protocol.to_string()));
    }

    let Some(der) = connection
        .peer_certificates()
        .and_then(|chain| chain.first())
    else {
        return Ok(error_outcome(
            started,
            base_detail,
            "certificate",
            "TLS 对端未提供叶子证书".to_string(),
            None,
        ));
    };

    let (_, certificate) = match parse_x509_certificate(der.as_ref()) {
        Ok(parsed) => parsed,
        Err(error) => {
            return Ok(error_outcome(
                started,
                base_detail,
                "certificate",
                format!("叶子证书 DER 解析失败: {error}"),
                None,
            ));
        }
    };

    let not_before = certificate.validity().not_before;
    let not_after = certificate.validity().not_after;
    let not_before_secs = not_before.timestamp();
    let not_after_secs = not_after.timestamp();
    let now_secs = current_unix_seconds();
    let remaining_days = certificate_remaining_days(now_secs, not_after_secs);
    let not_after_ms = not_after_secs.checked_mul(1000);

    base_detail.insert(
        "subject".to_string(),
        Value::String(certificate.subject().to_string()),
    );
    base_detail.insert(
        "issuer".to_string(),
        Value::String(certificate.issuer().to_string()),
    );
    base_detail.insert(
        "serialNumber".to_string(),
        Value::String(certificate.tbs_certificate.serial.to_str_radix(16)),
    );
    base_detail.insert(
        "notBefore".to_string(),
        Value::String(format_certificate_time(not_before, not_before_secs)),
    );
    base_detail.insert(
        "notAfter".to_string(),
        Value::String(format_certificate_time(not_after, not_after_secs)),
    );

    let mut metrics = base_metrics(started);
    metrics.insert("remainingDays".to_string(), Value::from(remaining_days));
    metrics.insert(
        "notAfterMs".to_string(),
        not_after_ms.map(Value::from).unwrap_or(Value::Null),
    );

    if needs_expiry_alert(remaining_days, config.min_remaining_days) {
        let message = format!(
            "证书剩余有效天数 {remaining_days} 低于最小要求 {}",
            config.min_remaining_days
        );
        return Ok(ProbeOutcome::unhealthy(
            elapsed_ms(started),
            metrics,
            base_detail,
            "certificate-expiry",
            message,
        ));
    }

    Ok(ProbeOutcome::healthy(
        elapsed_ms(started),
        metrics,
        base_detail,
    ))
}

/// rustls 没有内置 NoVerifier；仅关闭证书身份验证，握手签名仍使用 provider
/// 提供的真实算法完成校验。
struct NoCertificateVerification {
    supported: WebPkiSupportedAlgorithms,
}

impl fmt::Debug for NoCertificateVerification {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NoCertificateVerification { certificate_verification: disabled }")
    }
}

impl ServerCertVerifier for NoCertificateVerification {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, RustlsError> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        verify_tls12_signature(message, cert, dss, &self.supported)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        verify_tls13_signature(message, cert, dss, &self.supported)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.supported.supported_schemes()
    }
}

#[cfg(unix)]
fn load_system_roots() -> Result<RootCertStore> {
    use std::path::PathBuf;

    const DEFAULT_BUNDLES: &[&str] = &[
        "/etc/ssl/cert.pem",
        "/etc/ssl/certs/ca-certificates.crt",
        "/etc/pki/tls/certs/ca-bundle.crt",
        "/etc/ssl/ca-bundle.pem",
        "/etc/pki/tls/cacert.pem",
        "/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem",
    ];

    let explicit = std::env::var_os("SSL_CERT_FILE");
    let paths: Vec<PathBuf> = match &explicit {
        Some(path) => vec![PathBuf::from(path)],
        None => DEFAULT_BUNDLES.iter().map(PathBuf::from).collect(),
    };

    let mut roots = RootCertStore::empty();
    let mut read_errors = Vec::new();
    for path in paths {
        let pem = match std::fs::read(&path) {
            Ok(pem) => pem,
            Err(error) => {
                if explicit.is_some() || error.kind() != std::io::ErrorKind::NotFound {
                    read_errors.push(format!("{}: {error}", path.display()));
                }
                continue;
            }
        };

        let mut decoded = Vec::new();
        let mut malformed_pem = 0usize;
        for item in CertificateDer::pem_slice_iter(&pem) {
            match item {
                Ok(certificate) => decoded.push(certificate),
                Err(_) => malformed_pem += 1,
            }
        }
        let before = roots.len();
        let (accepted, rejected) = roots.add_parsable_certificates(decoded);
        if accepted > 0 {
            tracing::debug!(
                path = %path.display(),
                accepted,
                rejected,
                malformed_pem,
                "loaded TLS roots from PEM bundle"
            );
        } else if roots.len() == before {
            read_errors.push(format!(
                "{}: 未找到可用 CA 证书（PEM 错误 {malformed_pem}，不受信任/无法解析 {rejected}）",
                path.display()
            ));
        }
    }

    if roots.is_empty() {
        bail!(
            "没有可用的系统 CA PEM 根证书；可设置 SSL_CERT_FILE。{}",
            read_errors.join("; ")
        );
    }
    Ok(roots)
}

#[cfg(not(unix))]
fn load_system_roots() -> Result<RootCertStore> {
    bail!("当前平台尚未接入原生证书库；请在支持的 Unix 平台运行或配置 SSL_CERT_FILE")
}

fn classify_handshake_error(error: &std::io::Error) -> &'static str {
    if error.kind() == std::io::ErrorKind::TimedOut {
        "timeout"
    } else {
        // rustls 的链、主机名、签名和协议错误由 tokio-rustls 包装为
        // io::Error；保留为 TLS 类别，错误文本中包含具体原因。
        "tls"
    }
}

fn protocol_name(version: ProtocolVersion) -> &'static str {
    match version {
        ProtocolVersion::TLSv1_2 => "TLSv1.2",
        ProtocolVersion::TLSv1_3 => "TLSv1.3",
        _ => "TLS",
    }
}

fn current_unix_seconds() -> i64 {
    chrono::Utc::now().timestamp()
}

/// 向下取整到完整天数；过期不足一天也返回 -1，而不是被截断为 0。
fn certificate_remaining_days(now_secs: i64, not_after_secs: i64) -> i64 {
    not_after_secs
        .saturating_sub(now_secs)
        .div_euclid(SECONDS_PER_DAY)
}

fn needs_expiry_alert(remaining_days: i64, min_remaining_days: i64) -> bool {
    remaining_days < min_remaining_days
}

fn format_certificate_time(time: ASN1Time, timestamp_secs: i64) -> String {
    chrono::DateTime::from_timestamp(timestamp_secs, 0)
        .map(|date_time| date_time.to_rfc3339())
        .unwrap_or_else(|| time.to_string())
}

fn elapsed_ms(started: Instant) -> u64 {
    started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64
}

fn base_metrics(started: Instant) -> Map<String, Value> {
    let mut metrics = Map::new();
    metrics.insert("durationMs".to_string(), Value::from(elapsed_ms(started)));
    metrics
}

fn detail(config: &TlsConfig, sni: &str) -> Map<String, Value> {
    let mut detail = Map::new();
    detail.insert(
        "host".to_string(),
        Value::String(config.host.trim().to_string()),
    );
    detail.insert("port".to_string(), Value::from(config.port));
    detail.insert("sni".to_string(), Value::String(sni.to_string()));
    detail
}

fn error_outcome(
    started: Instant,
    detail: Map<String, Value>,
    kind: &str,
    message: String,
    remaining_days: Option<i64>,
) -> ProbeOutcome {
    let mut metrics = base_metrics(started);
    if let Some(days) = remaining_days {
        metrics.insert("remainingDays".to_string(), Value::from(days));
    }
    ProbeOutcome::error(elapsed_ms(started), metrics, detail, kind, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remaining_days_floors_positive_and_negative_values() {
        let now = 1_800_000_000;
        assert_eq!(
            certificate_remaining_days(now, now + 14 * SECONDS_PER_DAY),
            14
        );
        assert_eq!(
            certificate_remaining_days(now, now + 14 * SECONDS_PER_DAY - 1),
            13
        );
        assert_eq!(certificate_remaining_days(now, now - 1), -1);
        assert_eq!(certificate_remaining_days(now, now - SECONDS_PER_DAY), -1);
        assert_eq!(
            certificate_remaining_days(now, now - SECONDS_PER_DAY - 1),
            -2
        );
    }

    #[test]
    fn expiry_threshold_is_strictly_below_minimum() {
        assert!(!needs_expiry_alert(14, 14));
        assert!(needs_expiry_alert(13, 14));
        assert!(!needs_expiry_alert(0, 0));
        assert!(needs_expiry_alert(-1, 0));
    }

    #[test]
    fn certificate_dates_are_formatted_as_rfc3339() {
        let time = ASN1Time::from_timestamp(0).unwrap();
        assert_eq!(
            format_certificate_time(time, 0),
            "1970-01-01T00:00:00+00:00"
        );
    }
}
