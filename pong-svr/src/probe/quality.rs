//! 丢包率与 RTT 阈值判定。

use crate::dic::ProbeStatus;
use crate::probe::config::QualityThresholds;
use crate::probe::outcome::ProbeOutcome;
use serde_json::Value;

/// 从指标 JSON 读取数值。
pub fn metric_f64(outcome: &ProbeOutcome, key: &str) -> Option<f64> {
    outcome.metrics.get(key).and_then(Value::as_f64)
}

/// 当可达性探测成功但质量超限时，把健康结果改为异常；已有错误不覆盖。
pub fn apply_quality(mut outcome: ProbeOutcome, thresholds: &QualityThresholds) -> ProbeOutcome {
    if outcome.status != ProbeStatus::Healthy {
        return outcome;
    }
    let mut reasons = Vec::new();
    if let Some(max) = thresholds.max_loss_percent
        && metric_f64(&outcome, "lossPercent").is_some_and(|actual| actual > max)
    {
        reasons.push(format!(
            "丢包率 {actual:.1}% > {max:.1}%",
            actual = metric_f64(&outcome, "lossPercent").unwrap_or(0.0)
        ));
    }
    if let Some(max) = thresholds.max_rtt_avg_ms
        && metric_f64(&outcome, "rttAvgMs").is_some_and(|actual| actual > max as f64)
    {
        reasons.push(format!(
            "平均 RTT {actual:.1}ms > {max}ms",
            actual = metric_f64(&outcome, "rttAvgMs").unwrap_or(0.0)
        ));
    }
    if let Some(max) = thresholds.max_rtt_max_ms
        && metric_f64(&outcome, "rttMaxMs").is_some_and(|actual| actual > max as f64)
    {
        reasons.push(format!(
            "最大 RTT {actual:.1}ms > {max}ms",
            actual = metric_f64(&outcome, "rttMaxMs").unwrap_or(0.0)
        ));
    }
    if reasons.is_empty() {
        return outcome;
    }
    outcome.status = ProbeStatus::Unhealthy;
    outcome.error_kind = Some("quality".to_string());
    outcome.error_msg = Some(reasons.join("；"));
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe_json;

    fn outcome(loss: f64, avg: f64, max: f64) -> ProbeOutcome {
        ProbeOutcome::healthy(
            100,
            probe_json!("lossPercent": loss, "rttAvgMs": avg, "rttMaxMs": max),
            serde_json::Map::new(),
        )
    }

    #[test]
    fn equal_threshold_is_healthy_and_exceeding_is_unhealthy() {
        let thresholds = QualityThresholds {
            max_loss_percent: Some(10.0),
            max_rtt_avg_ms: Some(50),
            max_rtt_max_ms: Some(100),
        };
        assert_eq!(
            apply_quality(outcome(10.0, 50.0, 100.0), &thresholds).status,
            ProbeStatus::Healthy
        );
        assert_eq!(
            apply_quality(outcome(10.1, 10.0, 20.0), &thresholds).status,
            ProbeStatus::Unhealthy
        );
        assert_eq!(
            apply_quality(outcome(0.0, 50.1, 20.0), &thresholds).status,
            ProbeStatus::Unhealthy
        );
        assert_eq!(
            apply_quality(outcome(0.0, 10.0, 100.1), &thresholds).status,
            ProbeStatus::Unhealthy
        );
    }

    #[test]
    fn execution_error_is_not_overwritten() {
        let error = ProbeOutcome::error(
            1,
            serde_json::Map::new(),
            serde_json::Map::new(),
            "timeout",
            "timed out".into(),
        );
        let result = apply_quality(
            error,
            &QualityThresholds {
                max_loss_percent: Some(0.0),
                ..Default::default()
            },
        );
        assert_eq!(result.status, ProbeStatus::Error);
        assert_eq!(result.error_kind.as_deref(), Some("timeout"));
    }
}
