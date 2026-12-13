//! # 连续阈值状态机（纯函数）
//!
//! 这里不调用数据库或报警中心，只根据上一状态与本次探测结果计算下一状态。
//! 报警确认字段（`alerted_status`、`last_alert_ms`）不由探测结果修改。

use crate::dic::ProbeStatus;

/// 状态机输入；由状态行与目标阈值组成。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeCounters {
    /// 上一状态；新目标使用 Unknown。
    pub status: ProbeStatus,
    /// 已连续失败次数。
    pub fail_count: i32,
    /// 已连续成功次数。
    pub success_count: i32,
}

impl Default for ProbeCounters {
    fn default() -> Self {
        Self {
            status: ProbeStatus::Unknown,
            fail_count: 0,
            success_count: 0,
        }
    }
}

/// 状态迁移结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateTransition {
    /// 本轮探测后的展示状态（未达报警阈值时也反映最新单次结果）。
    pub status: ProbeStatus,
    /// 新的连续失败次数。
    pub fail_count: i32,
    /// 新的连续成功次数。
    pub success_count: i32,
    /// 是否达到异常上报阈值。
    pub should_report: bool,
    /// 是否达到恢复收口阈值。
    pub should_recover: bool,
    /// 异常轮次是否刚刚开始（用于生成新的 trigger 幂等时间）。
    pub new_failure_round: bool,
}

/// 计算下一次状态。
///
/// 规则：
/// - 任意失败：失败 +1、成功清零；达到 N 次后 `should_report=true`。
/// - 任意健康：成功 +1、失败清零；达到 M 次后 `should_recover=true`。
/// - `new_failure_round` 只在从“无连续失败”进入失败时为 true。
/// - `should_report` 在持续失败且已达到阈值后仍为 true，由报警同步层根据
///   `alerted_status` 判断是否真正需要重报。
pub fn next_transition(
    previous: &ProbeCounters,
    current: ProbeStatus,
    fail_threshold: i32,
    recover_threshold: i32,
) -> StateTransition {
    debug_assert!((1..=60).contains(&fail_threshold));
    debug_assert!((1..=60).contains(&recover_threshold));
    if current.is_failure() {
        let new_failure_round = previous.fail_count == 0;
        let fail_count = previous.fail_count.saturating_add(1);
        StateTransition {
            status: current,
            fail_count,
            success_count: 0,
            should_report: fail_count >= fail_threshold,
            should_recover: false,
            new_failure_round,
        }
    } else if current == ProbeStatus::Healthy {
        let success_count = previous.success_count.saturating_add(1);
        StateTransition {
            status: current,
            fail_count: 0,
            success_count,
            should_report: false,
            should_recover: success_count >= recover_threshold,
            new_failure_round: false,
        }
    } else {
        // Unknown 不是一次真实探测，不应进入这里；保守保持原计数。
        StateTransition {
            status: previous.status,
            fail_count: previous.fail_count,
            success_count: previous.success_count,
            should_report: false,
            should_recover: false,
            new_failure_round: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counters(status: ProbeStatus, failures: i32, successes: i32) -> ProbeCounters {
        ProbeCounters {
            status,
            fail_count: failures,
            success_count: successes,
        }
    }

    #[test]
    fn report_only_after_n_consecutive_failures_and_reset_on_success() {
        let first = next_transition(&ProbeCounters::default(), ProbeStatus::Error, 3, 2);
        assert!(!first.should_report);
        assert!(first.new_failure_round);
        assert_eq!(first.fail_count, 1);
        let second = next_transition(
            &counters(first.status, first.fail_count, 0),
            ProbeStatus::Unhealthy,
            3,
            2,
        );
        assert!(!second.should_report);
        let third = next_transition(
            &counters(second.status, second.fail_count, 0),
            ProbeStatus::Error,
            3,
            2,
        );
        assert!(third.should_report);
        assert!(!third.new_failure_round);

        let recovered = next_transition(
            &counters(third.status, third.fail_count, 0),
            ProbeStatus::Healthy,
            3,
            2,
        );
        assert_eq!(recovered.fail_count, 0);
        assert_eq!(recovered.success_count, 1);
        assert!(!recovered.should_recover);
        assert!(!recovered.should_report);
    }

    #[test]
    fn recover_only_after_m_consecutive_successes_and_reset_on_failure() {
        let one = next_transition(
            &counters(ProbeStatus::Error, 5, 0),
            ProbeStatus::Healthy,
            2,
            2,
        );
        assert!(!one.should_recover);
        let failure = next_transition(
            &counters(ProbeStatus::Healthy, 0, 1),
            ProbeStatus::Unhealthy,
            2,
            2,
        );
        assert_eq!(failure.success_count, 0);
        let success = next_transition(
            &counters(failure.status, failure.fail_count, 0),
            ProbeStatus::Healthy,
            2,
            2,
        );
        assert!(!success.should_recover);
        let second = next_transition(
            &counters(success.status, 0, success.success_count),
            ProbeStatus::Healthy,
            2,
            2,
        );
        assert!(second.should_recover);
    }

    #[test]
    fn unhealthy_and_error_change_current_status_but_keep_failure_round() {
        let one = next_transition(&ProbeCounters::default(), ProbeStatus::Unhealthy, 1, 1);
        let two = next_transition(&counters(one.status, 1, 0), ProbeStatus::Error, 1, 1);
        assert_eq!(two.status, ProbeStatus::Error);
        assert!(!two.new_failure_round);
        assert!(two.should_report);
    }

    #[test]
    fn thresholds_equal_one_trigger_immediately() {
        let failure = next_transition(&ProbeCounters::default(), ProbeStatus::Error, 1, 1);
        assert!(failure.should_report);
        let success = next_transition(&ProbeCounters::default(), ProbeStatus::Healthy, 1, 1);
        assert!(success.should_recover);
    }
}
