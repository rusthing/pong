//! 按规范化配置分派协议执行器。

use crate::mo::pong_target::Model as TargetModel;
use crate::probe::config::ProbeConfig;
use crate::probe::outcome::ProbeOutcome;
use crate::{dic::ProbeProtocol, utils::secret_utils};
use std::collections::BTreeMap;
use std::time::Duration;

/// 解密 HTTP 秘密头并执行目标；普通配置中不包含秘密值。
pub async fn execute_target(
    target: &TargetModel,
    timeout: Duration,
) -> anyhow::Result<ProbeOutcome> {
    let config = ProbeConfig::parse_and_normalize(target.protocol, &target.config_json)?;
    execute_config(&config, target.secret_json.as_deref(), timeout).await
}

/// 使用已解析配置执行，供草稿试跑复用。
pub async fn execute_config(
    config: &ProbeConfig,
    encrypted_secrets: Option<&str>,
    timeout: Duration,
) -> anyhow::Result<ProbeOutcome> {
    let empty = BTreeMap::new();
    let secrets = match encrypted_secrets {
        Some(token) if !token.is_empty() => {
            let raw = secret_utils::decrypt(token)?;
            serde_json::from_str::<BTreeMap<String, String>>(&raw)?
        }
        _ => empty,
    };
    match config {
        ProbeConfig::Icmp(config) => crate::probe::icmp::probe_icmp(config, timeout).await,
        ProbeConfig::Tcp(config) => crate::probe::tcp::probe_tcp(config, timeout).await,
        ProbeConfig::Http(config) => {
            crate::probe::http::probe_http(config, &secrets, timeout).await
        }
        ProbeConfig::Dns(config) => crate::probe::dns::probe_dns(config, timeout).await,
        ProbeConfig::Tls(config) => crate::probe::tls::probe_tls(config, timeout).await,
    }
}

/// 草稿试跑的秘密头是本次请求中的明文，不经过数据库密文。
pub async fn execute_draft(
    config: &ProbeConfig,
    plain_secrets: BTreeMap<String, String>,
    timeout: Duration,
) -> anyhow::Result<ProbeOutcome> {
    match config {
        ProbeConfig::Icmp(config) => crate::probe::icmp::probe_icmp(config, timeout).await,
        ProbeConfig::Tcp(config) => crate::probe::tcp::probe_tcp(config, timeout).await,
        ProbeConfig::Http(config) => {
            crate::probe::http::probe_http(config, &plain_secrets, timeout).await
        }
        ProbeConfig::Dns(config) => crate::probe::dns::probe_dns(config, timeout).await,
        ProbeConfig::Tls(config) => crate::probe::tls::probe_tls(config, timeout).await,
    }
}

/// 协议值转枚举，未知值视为数据损坏而不是默认成 TCP。
pub fn protocol_of(target: &TargetModel) -> anyhow::Result<ProbeProtocol> {
    ProbeProtocol::from_i16(target.protocol)
        .ok_or_else(|| anyhow::anyhow!("目标 {} 的协议值 {} 未知", target.id, target.protocol))
}
