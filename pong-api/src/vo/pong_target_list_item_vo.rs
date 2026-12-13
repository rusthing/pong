use crate::dic::ProbeStatus;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use wheel_rs::serde::u64_option_serde;

/// 目标列表项：目标配置 + 最新状态摘要。
///
/// `flatten` 保持前端直接读取 `id/name/protocol` 等目标字段，同时避免为列表
/// 再复制一份完整目标模型。秘密值仍不在 `target` 中。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PongTargetListItemVo {
    /// 目标配置。
    #[serde(flatten)]
    pub target: super::PongTargetVo,
    /// 当前状态；无状态行时为未探测。
    pub status: ProbeStatus,
    /// 连续失败次数。
    pub fail_count: i32,
    /// 连续成功次数。
    pub success_count: i32,
    /// 最近执行时间。
    #[serde(with = "u64_option_serde")]
    pub last_run_ms: Option<u64>,
    /// 下次计划执行时间。
    #[serde(with = "u64_option_serde")]
    pub next_check_ms: Option<u64>,
    /// 最近耗时。
    pub last_duration_ms: Option<i32>,
    /// 最近测量指标 JSON。
    pub last_metrics_json: Option<String>,
    /// 最近错误类别。
    pub last_error_kind: Option<String>,
    /// 最近错误摘要。
    pub last_error_msg: Option<String>,
    /// 已获确认的报警状态。
    pub alerted_status: Option<ProbeStatus>,
}
