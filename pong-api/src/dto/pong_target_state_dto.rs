use crate::dic::ProbeStatus;
use robotech::macros::crud_dto;

/// 目标当前状态；写入由探测流程负责，通用 CRUD 在服务层跳过。
#[crud_dto]
pub struct PongTargetStateDto {
    /// 目标 ID。
    pub target_id: u64,
    /// 冗余报警事件码。
    /// @len 1..=80
    pub event_code: String,
    /// 当前状态。
    pub status: ProbeStatus,
    /// 连续失败次数。
    pub fail_count: i32,
    /// 连续成功次数。
    pub success_count: i32,
    /// 本轮异常开始时间。
    /// @unit ms
    pub breach_since_ms: Option<u64>,
    /// 最近健康时间。
    /// @unit ms
    pub last_ok_ms: Option<u64>,
    /// 最近执行时间。
    /// @unit ms
    pub last_run_ms: Option<u64>,
    /// 下次计划执行时间。
    /// @unit ms
    pub next_check_ms: u64,
    /// 最近恢复时间。
    /// @unit ms
    pub recovered_ms: Option<u64>,
    /// 最近耗时。
    /// @unit ms
    pub last_duration_ms: Option<i32>,
    /// 最近测量指标 JSON。
    /// @len 0..=10000
    pub last_metrics_json: Option<String>,
    /// 最近错误类别。
    /// @len 0..=50
    pub last_error_kind: Option<String>,
    /// 最近错误摘要。
    /// @len 0..=4000
    pub last_error_msg: Option<String>,
    /// 已确认的报警状态。
    pub alerted_status: Option<ProbeStatus>,
    /// 最近报警确认时间。
    /// @unit ms
    pub last_alert_ms: Option<u64>,
    /// 当前异常轮次 trigger 幂等时间。
    /// @unit ms
    pub last_trigger_ms: Option<u64>,
    /// 内部故障轮次序号；通用状态写接口不开放。
    pub failure_round: u64,
    /// 待收口类别：1=恢复，2=停止。
    pub pending_close_kind: Option<i16>,
    /// 待收口时间。
    /// @unit ms
    pub pending_close_ms: Option<u64>,
    /// 内部待收口轮次；通用状态写接口不开放。
    pub pending_close_round: Option<u64>,
    /// 租约令牌。
    /// @len 0..=64
    pub lease_token: Option<String>,
    /// 租约到期时间。
    /// @unit ms
    pub lease_until_ms: Option<u64>,
}
