use robotech::macros::dic;
use strum::{AsRefStr, Display, EnumString};

/// 目标严重程度，映射 alarm 共享级别与消息队列。
#[dic(default = Severe)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, AsRefStr, Display, EnumString)]
#[strum(serialize_all = "kebab-case")]
pub enum TargetSeverity {
    /// 一般。
    General = 0,
    /// 较重。
    Major = 1,
    /// 严重。
    Severe = 2,
    /// 紧急。
    Urgent = 3,
}

impl TargetSeverity {
    /// 稳定编码。
    pub const fn code(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Major => "major",
            Self::Severe => "severe",
            Self::Urgent => "urgent",
        }
    }

    /// 中文名。
    pub const fn name_cn(self) -> &'static str {
        match self {
            Self::General => "一般",
            Self::Major => "较重",
            Self::Severe => "严重",
            Self::Urgent => "紧急",
        }
    }

    /// alarm init-data 中的共享级别编码。
    pub const fn alarm_level_code(self) -> &'static str {
        match self {
            Self::General => "default_general",
            Self::Major => "default_major",
            Self::Severe => "default_severe",
            Self::Urgent => "default_urgent",
        }
    }

    /// 全部档位。
    pub const ALL: [Self; 4] = [Self::General, Self::Major, Self::Severe, Self::Urgent];
}
