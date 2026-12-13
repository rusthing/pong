use crate::dic::{ProbeProtocol, ProbeStatus};
use robotech::macros::crud_dto;

/// 探测历史；仅扫描与手动执行流程写入，不开放通用写接口。
#[crud_dto]
pub struct PongProbeRunDto {
    /// 目标 ID。
    pub target_id: u64,
    /// 目标编码快照。
    /// @len 1..=50
    pub target_code: String,
    /// 目标名称快照。
    /// @len 1..=50
    pub target_name: String,
    /// 协议快照。
    pub protocol: ProbeProtocol,
    /// 探测时刻。
    /// @unit ms
    pub check_ms: u64,
    /// 探测结果。
    pub status: ProbeStatus,
    /// 总耗时。
    /// @unit ms
    pub duration_ms: i32,
    /// 指标 JSON。
    /// @len 0..=10000
    pub metrics_json: Option<String>,
    /// 协议详情与断言 JSON。
    /// @len 0..=20000
    pub detail_json: Option<String>,
    /// 错误类别。
    /// @len 0..=50
    pub error_kind: Option<String>,
    /// 错误摘要。
    /// @len 0..=4000
    pub error_msg: Option<String>,
    /// 是否手动触发。
    pub manual: bool,
}
