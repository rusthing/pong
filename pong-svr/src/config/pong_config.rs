use serde::{Deserialize, Serialize};

/// 默认扫描 tick；目标周期必须是它的整数倍。
pub const DEFAULT_SCAN_TICK_MS: u64 = 5_000;
/// 默认历史保留天数。
pub const DEFAULT_HISTORY_RETENTION_DAYS: u32 = 7;
/// 默认探测并发。
pub const DEFAULT_CONCURRENCY: usize = 8;
/// 默认单轮报警同步截止时间。
pub const DEFAULT_ALARM_SYNC_TIMEOUT_MS: u64 = 5_000;

/// Pong 业务部署参数；具体目标规则保存在数据库中。
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "kebab-case")]
pub struct PongConfig {
    /// jobx 计划分组名称。
    #[serde(default = "default_job_group_name")]
    pub job_group_name: String,
    /// 扫描执行器编码。
    #[serde(default = "default_executor_code")]
    pub executor_code: String,
    /// 扫描 tick，同时作为目标可选周期的最小粒度。
    #[serde(default = "default_scan_tick_ms")]
    pub scan_tick_ms: u64,
    /// 单轮最多并发探测数。
    #[serde(default = "default_concurrency")]
    pub concurrency: usize,
    /// 探测历史保留天数。
    #[serde(default = "default_history_retention_days")]
    pub history_retention_days: u32,
    /// 单轮报警同步截止时间（毫秒）。
    #[serde(default = "default_alarm_sync_timeout_ms")]
    pub alarm_sync_timeout_ms: u64,
    /// HTTP 秘密请求头加密密钥（32 字节 base64）。
    #[serde(default)]
    pub secret_key: String,
    /// 报警来源、策略默认参数。
    #[serde(default)]
    pub alarm: crate::utils::PongAlarmConfig,
}

impl std::fmt::Debug for PongConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PongConfig")
            .field("job_group_name", &self.job_group_name)
            .field("executor_code", &self.executor_code)
            .field("scan_tick_ms", &self.scan_tick_ms)
            .field("concurrency", &self.concurrency)
            .field("history_retention_days", &self.history_retention_days)
            .field("alarm_sync_timeout_ms", &self.alarm_sync_timeout_ms)
            .field("secret_key", &"[REDACTED]")
            .field("alarm", &self.alarm)
            .finish()
    }
}

impl Default for PongConfig {
    fn default() -> Self {
        Self {
            job_group_name: default_job_group_name(),
            executor_code: default_executor_code(),
            scan_tick_ms: DEFAULT_SCAN_TICK_MS,
            concurrency: DEFAULT_CONCURRENCY,
            history_retention_days: DEFAULT_HISTORY_RETENTION_DAYS,
            alarm_sync_timeout_ms: DEFAULT_ALARM_SYNC_TIMEOUT_MS,
            secret_key: String::new(),
            alarm: crate::utils::PongAlarmConfig::default(),
        }
    }
}

fn default_job_group_name() -> String {
    "网络拨测中心".to_string()
}

fn default_executor_code() -> String {
    "pong.scan".to_string()
}

fn default_scan_tick_ms() -> u64 {
    DEFAULT_SCAN_TICK_MS
}

fn default_concurrency() -> usize {
    DEFAULT_CONCURRENCY
}

fn default_history_retention_days() -> u32 {
    DEFAULT_HISTORY_RETENTION_DAYS
}

fn default_alarm_sync_timeout_ms() -> u64 {
    DEFAULT_ALARM_SYNC_TIMEOUT_MS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_config_redacts_master_secret() {
        let config = PongConfig {
            secret_key: "top-secret-master-key".to_string(),
            ..Default::default()
        };
        let debug = format!("{config:?}");
        assert!(!debug.contains("top-secret-master-key"));
        assert!(debug.contains("[REDACTED]"));
    }
}
