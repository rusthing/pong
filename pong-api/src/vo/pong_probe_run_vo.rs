use crate::dic::{ProbeProtocol, ProbeStatus};
use robotech::macros::vo;

/// 探测历史。
#[vo]
pub struct PongProbeRunVo {
    /// ID。
    pub id: u64,
    /// 目标 ID。
    pub target_id: u64,
    /// 目标编码快照。
    pub target_code: String,
    /// 目标名称快照。
    pub target_name: String,
    /// 协议快照。
    pub protocol: ProbeProtocol,
    /// 探测时间。
    pub check_ms: u64,
    /// 结果。
    pub status: ProbeStatus,
    /// 耗时。
    pub duration_ms: i32,
    /// 指标 JSON。
    pub metrics_json: Option<String>,
    /// 详情 JSON。
    pub detail_json: Option<String>,
    /// 错误类别。
    pub error_kind: Option<String>,
    /// 错误摘要。
    pub error_msg: Option<String>,
    /// 是否手动触发。
    pub manual: bool,
    /// 创建者 ID。
    pub creater_id: u64,
    /// 创建时间。
    pub create_ms: u64,
    /// 更新者 ID。
    pub updater_id: u64,
    /// 更新时间。
    pub update_ms: u64,
}
