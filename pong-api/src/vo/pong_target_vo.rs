use crate::dic::{ProbeProtocol, TargetSeverity};
use robotech::macros::vo;

/// 拨测目标；不包含加密秘密或秘密值，只返回已配置头名称。
#[vo]
pub struct PongTargetVo {
    /// ID。
    pub id: u64,
    /// 编码。
    pub code: String,
    /// 报警事件码。
    pub event_code: String,
    /// 名称。
    pub name: String,
    /// 分组 ID。
    pub group_id: Option<u64>,
    /// 协议。
    pub protocol: ProbeProtocol,
    /// 展示地址。
    pub address: String,
    /// 非敏感协议配置 JSON。
    pub config_json: String,
    /// 已配置秘密头名称 JSON 数组。
    pub secret_names_json: Option<String>,
    /// 标签 JSON 对象。
    pub tags_json: Option<String>,
    /// 严重程度。
    pub severity: TargetSeverity,
    /// 周期。
    pub interval_ms: u64,
    /// 超时。
    pub timeout_ms: u64,
    /// 失败阈值。
    pub fail_threshold: i32,
    /// 恢复阈值。
    pub recover_threshold: i32,
    /// 静默截止时间。
    pub silence_until_ms: Option<u64>,
    /// 是否启用。
    pub enabled: bool,
    /// 备注。
    pub remark: Option<String>,
    /// 创建者 ID。
    pub creater_id: u64,
    /// 创建时间。
    pub create_ms: u64,
    /// 更新者 ID。
    pub updater_id: u64,
    /// 更新时间。
    pub update_ms: u64,
}
