use crate::dic::ProbeStatus;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use wheel_rs::serde::u64_serde;

/// 试跑或立即执行的结构化结果。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PongProbeResultVo {
    /// 状态。
    pub status: ProbeStatus,
    /// 总耗时。
    #[serde(with = "u64_serde")]
    pub duration_ms: u64,
    /// 指标 JSON。
    pub metrics_json: String,
    /// 详情 JSON。
    pub detail_json: String,
    /// 错误类别。
    pub error_kind: Option<String>,
    /// 错误摘要。
    pub error_msg: Option<String>,
    /// 是否因目标正在执行而未运行。
    #[serde(default)]
    pub busy: bool,
}
