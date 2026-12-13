use crate::dic::ProbeStatus;
use robotech::macros::vo;

/// 目标当前状态；租约字段只用于运维排查，不参与编辑表单。
#[vo]
pub struct PongTargetStateVo {
    /// ID。
    pub id: u64,
    /// 目标 ID。
    pub target_id: u64,
    /// 报警事件码。
    pub event_code: String,
    /// 当前状态。
    pub status: ProbeStatus,
    /// 连续失败次数。
    pub fail_count: i32,
    /// 连续成功次数。
    pub success_count: i32,
    /// 异常开始时间。
    pub breach_since_ms: Option<u64>,
    /// 最近健康时间。
    pub last_ok_ms: Option<u64>,
    /// 最近执行时间。
    pub last_run_ms: Option<u64>,
    /// 下次计划执行时间。
    pub next_check_ms: u64,
    /// 最近恢复时间。
    pub recovered_ms: Option<u64>,
    /// 最近耗时。
    pub last_duration_ms: Option<i32>,
    /// 最近指标 JSON。
    pub last_metrics_json: Option<String>,
    /// 最近错误类别。
    pub last_error_kind: Option<String>,
    /// 最近错误摘要。
    pub last_error_msg: Option<String>,
    /// 已确认上报状态。
    pub alerted_status: Option<ProbeStatus>,
    /// 最近报警确认时间。
    pub last_alert_ms: Option<u64>,
    /// 当前异常轮次幂等时间。
    pub last_trigger_ms: Option<u64>,
    /// 待收口类别。
    pub pending_close_kind: Option<i16>,
    /// 待收口时间。
    pub pending_close_ms: Option<u64>,
    /// 租约令牌。
    pub lease_token: Option<String>,
    /// 租约到期时间。
    pub lease_until_ms: Option<u64>,
    /// 创建者 ID。
    pub creater_id: u64,
    /// 创建时间。
    pub create_ms: u64,
    /// 更新者 ID。
    pub updater_id: u64,
    /// 更新时间。
    pub update_ms: u64,
}
