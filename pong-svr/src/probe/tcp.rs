//! TCP 连接探测。
//!
//! 每次尝试只完成 TCP 三次握手并立即关闭连接，不发送任何应用层数据。

use crate::probe::config::TcpConfig;
use crate::probe::network_common::{
    FailureKind, FailureSummary, ProbeStats, elapsed_ms, error_outcome, protocol_detail, remaining,
    resolve_host, wait_interval,
};
use crate::probe::outcome::ProbeOutcome;
use crate::probe::quality::apply_quality;
use std::net::SocketAddr;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;

/// 执行一轮 TCP 连接探测。
pub async fn probe_tcp(config: &TcpConfig, timeout: Duration) -> anyhow::Result<ProbeOutcome> {
    let started = Instant::now();
    let detail = protocol_detail("tcp");
    let mut stats = ProbeStats::default();
    let mut failures = FailureSummary::default();

    let addresses = match resolve_host(&config.host, config.port, remaining(started, timeout)).await
    {
        Ok(addresses) => addresses,
        Err(kind) => {
            return Ok(error_outcome(started, &stats, detail, kind));
        }
    };

    for attempt in 0..config.attempts {
        if attempt > 0 {
            let can_continue = wait_interval(
                started,
                timeout,
                Duration::from_millis(config.attempt_interval_ms),
                &mut failures,
            )
            .await;
            if !can_continue {
                break;
            }
        }

        let budget = remaining(started, timeout);
        if budget.is_zero() {
            failures.record(FailureKind::Timeout);
            break;
        }

        stats.record_attempt();
        let attempt_started = Instant::now();
        match connect_any(&addresses, budget).await {
            Ok(()) => stats.record_success(elapsed_millis_f64(attempt_started)),
            Err(kind) => failures.record(kind),
        }

        if remaining(started, timeout).is_zero() {
            break;
        }
    }

    if stats.received == 0 {
        return Ok(error_outcome(started, &stats, detail, failures.dominant()));
    }

    let outcome = ProbeOutcome::healthy(elapsed_ms(started), stats.metrics(), detail);
    Ok(apply_quality(outcome, &config.quality))
}

/// 在本次剩余预算内依次尝试地址；单个地址失败后可继续尝试下一个地址。
async fn connect_any(addresses: &[SocketAddr], budget: Duration) -> Result<(), FailureKind> {
    let deadline = Instant::now() + budget;
    let mut failures = FailureSummary::default();

    for address in addresses {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            failures.record(FailureKind::Timeout);
            return Err(failures.dominant());
        }

        match tokio::time::timeout(left, TcpStream::connect(*address)).await {
            Ok(Ok(stream)) => {
                // 探测只关心连接是否建立；drop 会立即关闭套接字。
                drop(stream);
                return Ok(());
            }
            Ok(Err(error)) => {
                failures.record(crate::probe::network_common::classify_io(&error));
            }
            Err(_) => {
                failures.record(FailureKind::Timeout);
                return Err(failures.dominant());
            }
        }
    }

    Err(failures.dominant())
}

fn elapsed_millis_f64(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dic::ProbeStatus;
    use crate::probe::config::{CONFIG_VERSION, QualityThresholds};
    use crate::probe::quality::metric_f64;
    use tokio::net::TcpListener;

    fn config(host: String, port: u16, attempts: u32, interval_ms: u64) -> TcpConfig {
        TcpConfig {
            version: CONFIG_VERSION,
            host,
            port,
            attempts,
            attempt_interval_ms: interval_ms,
            quality: QualityThresholds::default(),
        }
    }

    #[tokio::test]
    async fn connects_to_local_listener_and_closes() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let accept = tokio::spawn(async move {
            for _ in 0..2 {
                let (stream, _) = listener.accept().await.unwrap();
                drop(stream);
            }
        });

        let outcome = probe_tcp(
            &config("127.0.0.1".to_string(), port, 2, 0),
            Duration::from_secs(3),
        )
        .await
        .unwrap();
        accept.await.unwrap();

        assert_eq!(outcome.status, ProbeStatus::Healthy);
        assert_eq!(outcome.metrics["sent"], 2);
        assert_eq!(outcome.metrics["received"], 2);
        assert_eq!(outcome.metrics["lossPercent"], 0.0);
        assert!(metric_f64(&outcome, "rttAvgMs").unwrap() >= 0.0);
        assert!(outcome.error_kind.is_none());
    }

    #[tokio::test]
    async fn zero_budget_returns_timeout_without_dialing() {
        let outcome = probe_tcp(
            &config("127.0.0.1".to_string(), 9, 3, 60_000),
            Duration::ZERO,
        )
        .await
        .unwrap();

        assert_eq!(outcome.status, ProbeStatus::Error);
        assert_eq!(outcome.error_kind.as_deref(), Some("timeout"));
        assert_eq!(outcome.metrics["sent"], 0);
        assert_eq!(outcome.metrics["lossPercent"], 100.0);
    }

    #[tokio::test]
    async fn closed_local_port_is_an_error_without_fixed_port_assumption() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let outcome = probe_tcp(
            &config("127.0.0.1".to_string(), port, 1, 0),
            Duration::from_secs(3),
        )
        .await
        .unwrap();

        assert_eq!(outcome.status, ProbeStatus::Error);
        assert_eq!(outcome.error_kind.as_deref(), Some("network"));
        assert_eq!(outcome.metrics["sent"], 1);
        assert_eq!(outcome.metrics["received"], 0);
        assert_eq!(outcome.metrics["lossPercent"], 100.0);
        assert!(!outcome.error_msg.as_deref().unwrap_or_default().is_empty());
    }
}
