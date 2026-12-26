use crate::dic::{ProbeProtocol, TargetSeverity};
use robotech::macros::crud_dto;

/// 拨测目标。
///
/// 不包含 `enabled`：状态只通过列表行内动作修改，避免编辑表单提交旧值。
/// `secret_json` 在请求中是秘密请求头 JSON，服务端加密落库，任何 VO 都不返回。
#[crud_dto]
pub struct PongTargetDto {
    /// 唯一编码。
    /// @len 1..=50
    pub code: String,
    /// 稳定报警事件码，由服务端按 ID 生成且不可修改。
    /// @len 1..=80
    #[fill_by_svc]
    pub event_code: String,
    /// 名称，同时作为报警事件名称。
    /// @len 1..=50
    pub name: String,
    /// 分组 ID；空或 0 表示未分组。修改时 null 明确移出分组，缺失表示不变。
    #[serde(
        default,
        deserialize_with = "wheel_rs::serde::option_option_serde::deserialize",
        serialize_with = "wheel_rs::serde::option_option_serde::serialize",
        skip_serializing_if = "wheel_rs::serde::option_option_serde::is_none"
    )]
    /// @values
    pub group_id: Option<u64>,
    /// 协议类型。
    pub protocol: ProbeProtocol,
    /// 展示与检索地址。
    /// @len 1..=500
    pub address: String,
    /// 版本化协议配置 JSON；由服务端按 protocol 严格校验。
    /// @len 1..=20000
    pub config_json: String,
    /// 秘密请求头 JSON；修改时未提交保留，null/空对象清除，非空整体替换。
    /// 长度、头数量与值由专用解析器校验；Debug 永不输出明文。
    /// @secret
    #[serde(
        default,
        deserialize_with = "wheel_rs::serde::option_option_serde::deserialize",
        serialize_with = "wheel_rs::serde::option_option_serde::serialize",
        skip_serializing_if = "wheel_rs::serde::option_option_serde::is_none"
    )]
    pub secret_json: Option<crate::dto::SecretText>,
    /// 已配置秘密头名称 JSON；由服务端生成，客户端提交值会被覆盖。
    /// @len 0..=2000
    pub secret_names_json: Option<String>,
    /// 标签 JSON 对象。
    /// @len 0..=4000
    pub tags_json: Option<String>,
    /// 严重程度。
    pub severity: TargetSeverity,
    /// 探测周期（毫秒），必须为扫描 tick 的整数倍。
    /// @unit ms
    /// @range 5000..=86400000
    pub interval_ms: u64,
    /// 单次探测超时（毫秒）。
    /// @unit ms
    /// @range 100..=60000
    pub timeout_ms: u64,
    /// 连续失败上报阈值。
    /// @range 1..=60
    pub fail_threshold: i32,
    /// 连续健康恢复阈值。
    /// @range 1..=60
    pub recover_threshold: i32,
    /// 静默截止时间（毫秒）；修改时 null 明确取消静默。
    /// @unit ms
    #[serde(
        default,
        deserialize_with = "wheel_rs::serde::option_option_serde::deserialize",
        serialize_with = "wheel_rs::serde::option_option_serde::serialize",
        skip_serializing_if = "wheel_rs::serde::option_option_serde::is_none"
    )]
    pub silence_until_ms: Option<u64>,
    /// 是否启用；新增/修改钩子强制忽略，仅查询筛选与独立行内动作使用。
    #[db_default]
    pub enabled: bool,
    /// 备注。
    /// @len 0..=200
    pub remark: Option<String>,
}
