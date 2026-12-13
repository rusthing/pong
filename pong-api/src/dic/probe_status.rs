use robotech::macros::dic;
use strum::{AsRefStr, Display, EnumString};

/// 单次探测及目标当前状态。
///
/// `Unknown` 只用于从未执行的目标；历史记录不会出现该值。
#[dic(default = Unknown)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, AsRefStr, Display, EnumString)]
#[strum(serialize_all = "kebab-case")]
pub enum ProbeStatus {
    /// 尚未探测。
    Unknown = 3,
    /// 探测成功且全部断言、质量阈值满足。
    Healthy = 0,
    /// 目标可达，但断言、质量或证书有效期不满足。
    Unhealthy = 1,
    /// 连接、解析、超时、权限或协议执行失败。
    Error = 2,
}

impl ProbeStatus {
    /// 中文名。
    pub const fn name_cn(self) -> &'static str {
        match self {
            Self::Unknown => "未探测",
            Self::Healthy => "健康",
            Self::Unhealthy => "异常",
            Self::Error => "探测失败",
        }
    }

    /// 是否属于需要连续失败确认的异常结果。
    pub const fn is_failure(self) -> bool {
        matches!(self, Self::Unhealthy | Self::Error)
    }
}
