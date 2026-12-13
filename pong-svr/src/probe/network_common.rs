//! ICMP/TCP 网络探测的公共辅助逻辑。
//!
//! 这里的时间预算均指整次 `probe_*` 调用；单次 I/O 只能使用剩余时间，
//! 避免“每包一个完整超时”把总耗时放大为数倍。

use crate::probe::outcome::ProbeOutcome;
use serde_json::{Map, Value};
use std::io;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

/// 已执行次数与成功响应的汇总。
#[derive(Debug, Default)]
pub(crate) struct ProbeStats {
    /// 已开始的探测次数（包括未能发出包/连接的尝试）。
    pub sent: u32,
    /// 收到匹配 ICMP 回包或 TCP 连接建立成功的次数。
    pub received: u32,
    rtts_ms: Vec<f64>,
}

impl ProbeStats {
    /// 记录一次已开始的尝试。
    pub fn record_attempt(&mut self) {
        self.sent = self.sent.saturating_add(1);
    }

    /// 记录一次成功响应及其 RTT（毫秒）。
    pub fn record_success(&mut self, rtt_ms: f64) {
        self.received = self.received.saturating_add(1);
        if rtt_ms.is_finite() && rtt_ms >= 0.0 {
            self.rtts_ms.push(rtt_ms);
        }
    }

    /// 转换为统一指标。无成功响应时 RTT 指标为 0，丢包率为 100%。
    pub fn metrics(&self) -> Map<String, Value> {
        let (min, avg, max) = if self.rtts_ms.is_empty() {
            (0.0, 0.0, 0.0)
        } else {
            let mut min = f64::INFINITY;
            let mut max = 0.0_f64;
            let mut sum = 0.0_f64;
            for rtt in &self.rtts_ms {
                min = min.min(*rtt);
                max = max.max(*rtt);
                sum += *rtt;
            }
            (
                round_millis(min),
                round_millis(sum / self.rtts_ms.len() as f64),
                round_millis(max),
            )
        };
        let loss = if self.sent == 0 {
            100.0
        } else {
            let lost = self.sent.saturating_sub(self.received);
            round_loss(lost as f64 * 100.0 / self.sent as f64)
        };

        let mut metrics = Map::new();
        metrics.insert("sent".to_string(), Value::from(self.sent));
        metrics.insert("received".to_string(), Value::from(self.received));
        metrics.insert("lossPercent".to_string(), Value::from(loss));
        metrics.insert("rttMinMs".to_string(), Value::from(min));
        metrics.insert("rttAvgMs".to_string(), Value::from(avg));
        metrics.insert("rttMaxMs".to_string(), Value::from(max));
        metrics
    }
}

/// 探测失败的稳定类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FailureKind {
    /// 主机名解析失败。
    Dns,
    /// 整体或单次 I/O 超时。
    Timeout,
    /// 缺少 raw socket 或连接权限。
    Permission,
    /// 拒绝连接、网络/主机不可达及其它网络错误。
    Network,
}

impl FailureKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dns => "dns",
            Self::Timeout => "timeout",
            Self::Permission => "permission",
            Self::Network => "network",
        }
    }

    /// 固定展示文案，不拼接主机返回内容或底层配置，避免泄露敏感信息。
    pub fn message(self) -> &'static str {
        match self {
            Self::Dns => "主机名解析失败",
            Self::Timeout => "探测超时",
            Self::Permission => "没有执行该网络探测的权限",
            Self::Network => "目标拒绝连接或网络不可达",
        }
    }
}

/// 汇总多次尝试的失败类别；全部失败时优先报告更明确的权限/网络错误。
#[derive(Debug, Default)]
pub(crate) struct FailureSummary {
    dns: bool,
    timeout: bool,
    permission: bool,
    network: bool,
}

impl FailureSummary {
    pub fn record(&mut self, kind: FailureKind) {
        match kind {
            FailureKind::Dns => self.dns = true,
            FailureKind::Timeout => self.timeout = true,
            FailureKind::Permission => self.permission = true,
            FailureKind::Network => self.network = true,
        }
    }

    pub fn dominant(&self) -> FailureKind {
        if self.permission {
            FailureKind::Permission
        } else if self.network {
            FailureKind::Network
        } else if self.dns {
            FailureKind::Dns
        } else {
            // 没有任何尝试记录通常表示剩余时间已经为零，也应归为超时。
            FailureKind::Timeout
        }
    }
}

/// 构造只包含协议名的详情对象，不回显主机配置或系统错误文本。
pub(crate) fn protocol_detail(protocol: &'static str) -> Map<String, Value> {
    let mut detail = Map::new();
    detail.insert("protocol".to_string(), Value::String(protocol.to_string()));
    detail
}

/// 整次调用剩余的时间预算。
pub(crate) fn remaining(started: Instant, timeout: Duration) -> Duration {
    timeout.saturating_sub(started.elapsed())
}

/// 总耗时（毫秒，饱和转换）。
pub(crate) fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// 将常见 socket 错误映射为稳定类别。
pub(crate) fn classify_io(error: &io::Error) -> FailureKind {
    match error.kind() {
        io::ErrorKind::PermissionDenied => FailureKind::Permission,
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => FailureKind::Timeout,
        _ => FailureKind::Network,
    }
}

/// 在整体剩余预算内解析主机，并去除重复地址。
pub(crate) async fn resolve_host(
    host: &str,
    port: u16,
    budget: Duration,
) -> Result<Vec<SocketAddr>, FailureKind> {
    if budget.is_zero() {
        return Err(FailureKind::Timeout);
    }
    let lookup = tokio::net::lookup_host((host, port));
    let addresses = match tokio::time::timeout(budget, lookup).await {
        Ok(Ok(addresses)) => addresses,
        Ok(Err(_)) => return Err(FailureKind::Dns),
        Err(_) => return Err(FailureKind::Timeout),
    };

    let mut unique = Vec::new();
    for address in addresses {
        if !unique.contains(&address) {
            unique.push(address);
        }
    }
    if unique.is_empty() {
        Err(FailureKind::Dns)
    } else {
        Ok(unique)
    }
}

/// 在两次尝试之间等待；若等待耗尽整体预算则返回 `false`。
pub(crate) async fn wait_interval(
    started: Instant,
    timeout: Duration,
    interval: Duration,
    failures: &mut FailureSummary,
) -> bool {
    let left = remaining(started, timeout);
    if left.is_zero() {
        failures.record(FailureKind::Timeout);
        return false;
    }
    if interval.is_zero() {
        return true;
    }

    tokio::time::sleep(interval.min(left)).await;
    if remaining(started, timeout).is_zero() {
        failures.record(FailureKind::Timeout);
        false
    } else {
        true
    }
}

/// 生成全部失败时的统一错误结果。
pub(crate) fn error_outcome(
    started: Instant,
    stats: &ProbeStats,
    detail: Map<String, Value>,
    kind: FailureKind,
) -> ProbeOutcome {
    ProbeOutcome::error(
        elapsed_ms(started),
        stats.metrics(),
        detail,
        kind.as_str(),
        kind.message().to_string(),
    )
}

fn round_millis(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

fn round_loss(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_cover_partial_loss_and_rtt() {
        let mut stats = ProbeStats::default();
        stats.record_attempt();
        stats.record_success(10.0);
        stats.record_attempt();
        stats.record_success(20.0);
        // 第三次已开始但失败，不计入 RTT 样本。
        stats.record_attempt();

        let metrics = stats.metrics();
        assert_eq!(metrics["sent"], 3);
        assert_eq!(metrics["received"], 2);
        assert_eq!(metrics["lossPercent"], Value::from(33.33));
        assert_eq!(metrics["rttMinMs"], Value::from(10.0));
        assert_eq!(metrics["rttAvgMs"], Value::from(15.0));
        assert_eq!(metrics["rttMaxMs"], Value::from(20.0));
    }

    #[test]
    fn all_failed_stats_have_full_loss_and_zero_rtt() {
        let mut stats = ProbeStats::default();
        stats.record_attempt();
        stats.record_attempt();
        let metrics = stats.metrics();
        assert_eq!(metrics["sent"], 2);
        assert_eq!(metrics["received"], 0);
        assert_eq!(metrics["lossPercent"], Value::from(100.0));
        assert_eq!(metrics["rttAvgMs"], Value::from(0.0));
    }

    #[tokio::test]
    async fn interval_wait_is_limited_by_overall_budget() {
        let started = Instant::now();
        let mut failures = FailureSummary::default();
        let can_continue = wait_interval(
            started,
            Duration::from_millis(20),
            Duration::from_secs(60),
            &mut failures,
        )
        .await;

        assert!(!can_continue);
        assert_eq!(failures.dominant(), FailureKind::Timeout);
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn failure_priority_keeps_permission_explicit() {
        let mut failures = FailureSummary::default();
        failures.record(FailureKind::Timeout);
        failures.record(FailureKind::Network);
        assert_eq!(failures.dominant(), FailureKind::Network);
        failures.record(FailureKind::Permission);
        assert_eq!(failures.dominant(), FailureKind::Permission);
    }
}
