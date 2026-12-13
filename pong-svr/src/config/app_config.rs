use crate::config::PongConfig;
use arc_swap::ArcSwapOption;
use idworker::IdWorkerConfig;
use robotech::api_client::ApiClientConfig;
use robotech::cfg::CfgError;
use robotech::db::DbConnConfig;
use robotech::web::WebServerConfig;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Arc;

/// 未显式声明环境时按生产口径处理，避免误开免登录。
pub const DEFAULT_PROFILE: &str = "prod";
/// 支持的运行环境；拼写错误不得静默回落为 dev 或 prod。
pub const ALLOWED_PROFILES: [&str; 3] = ["dev", "test", "prod"];

static APP_CONFIG: ArcSwapOption<AppConfig> = ArcSwapOption::const_empty();
static APP_PROFILE: ArcSwapOption<String> = ArcSwapOption::const_empty();

/// 获取已初始化的全局配置。
pub fn get_app_config() -> Result<Arc<AppConfig>, CfgError> {
    APP_CONFIG
        .load_full()
        .ok_or(CfgError::NotInit("AppConfig not initialized".to_string()))
}

/// 保存当前应用配置；配置热更新时整体替换。
pub fn setup_app_config(app_config: AppConfig) {
    APP_CONFIG.store(Some(Arc::new(app_config)));
}

/// 缓存当前 profile，供身份中间件在不依赖请求扩展的情况下读取。
pub fn set_app_profile(profile: Option<&str>) {
    APP_PROFILE.store(Some(Arc::new(
        profile.unwrap_or(DEFAULT_PROFILE).trim().to_string(),
    )));
}

/// 当前 profile；未初始化时按生产处理。
pub fn profile_name() -> String {
    APP_PROFILE
        .load_full()
        .map(|profile| (*profile).clone())
        .unwrap_or_else(|| DEFAULT_PROFILE.to_string())
}

/// 是否为开发环境；只有 dev 固定免登录操作人。
pub fn is_dev_profile() -> bool {
    profile_name() == "dev"
}

/// Pong 配置。
#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "kebab-case")]
pub struct AppConfig {
    /// 运行环境；`APP_PROFILE` 由启动环境传入，缺省 prod。
    #[serde(default)]
    pub profile: Option<String>,
    /// Pong 自身元数据库。
    pub db: DbConnConfig,
    /// Web 服务配置。
    #[serde(default = "WebServerConfig::default")]
    pub web: WebServerConfig,
    /// 雪花 ID 配置。
    #[serde(default = "IdWorkerConfig::default")]
    pub id_worker: IdWorkerConfig,
    /// Redis 配置；接入 jobx 时使用。
    #[serde(default)]
    pub redis: Option<robotech::redis::RedisConfig>,
    /// Pong 探测、历史与安全配置。
    #[serde(default = "PongConfig::default")]
    pub pong: PongConfig,
    /// 下游客户端配置（jobx、alarm 等）。
    #[serde(default = "HashMap::default")]
    pub api: HashMap<String, ApiClientConfig>,
}

impl AppConfig {
    /// 返回去除空白后的 profile。
    pub fn profile_name(&self) -> &str {
        self.profile
            .as_deref()
            .map(str::trim)
            .filter(|profile| !profile.is_empty())
            .unwrap_or(DEFAULT_PROFILE)
    }

    /// 是否开发环境。
    pub fn is_dev(&self) -> bool {
        self.profile_name() == "dev"
    }
}

/// 启动期校验，避免拼错 profile 后意外绕过身份要求。
pub fn validate_app_config(config: &AppConfig) -> Result<(), String> {
    let profile = config.profile_name();
    if !ALLOWED_PROFILES.contains(&profile) {
        return Err(format!(
            "profile={profile} 不是受支持的运行环境（{}）",
            ALLOWED_PROFILES.join(" / ")
        ));
    }
    if config.is_dev() {
        tracing::warn!("profile=dev：Pong 不校验登录令牌，业务请求操作人固定为 0，禁止用于生产");
    }
    Ok(())
}
