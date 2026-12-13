use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use wheel_rs::serde::u64_serde;

/// 概览计数；所有计数以字符串输出，避免前端大整数精度问题。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PongOverviewVo {
    /// 目标总数。
    #[serde(with = "u64_serde")]
    pub target_total: u64,
    /// 启用目标数。
    #[serde(with = "u64_serde")]
    pub target_enabled: u64,
    /// 健康目标数。
    #[serde(with = "u64_serde")]
    pub healthy_count: u64,
    /// 断言/质量异常数。
    #[serde(with = "u64_serde")]
    pub unhealthy_count: u64,
    /// 探测失败数。
    #[serde(with = "u64_serde")]
    pub error_count: u64,
    /// 未探测数。
    #[serde(with = "u64_serde")]
    pub unknown_count: u64,
    /// 静默中的目标数。
    #[serde(with = "u64_serde")]
    pub silenced_count: u64,
    /// 已确认且尚未收口的报警数。
    #[serde(with = "u64_serde")]
    pub open_alert_count: u64,
    /// 最近 24 小时实际完成的探测数。
    #[serde(with = "u64_serde")]
    pub run_count_24h: u64,
    /// 最近 24 小时成功探测数。
    #[serde(with = "u64_serde")]
    pub success_count_24h: u64,
    /// 成功率百分比；无记录时为 null，避免把零分母误显示为 0%。
    pub success_rate_24h: Option<f64>,
}

/// 扫描计划只读配置。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PongScanConfigVo {
    /// 最小调度粒度。
    #[serde(with = "u64_serde")]
    pub scan_tick_ms: u64,
    /// 历史保留天数。
    pub history_retention_days: u32,
    /// 默认失败阈值。
    pub default_fail_threshold: i32,
    /// 默认恢复阈值。
    pub default_recover_threshold: i32,
}
