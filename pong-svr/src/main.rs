use alarm_api_client::setup_alarm_api_client;
use anyhow::anyhow;
use config::Value;
use jobx_api_client::setup_jobx_api_client;
use pong_svr::config::{AppConfig, set_app_profile, setup_app_config, validate_app_config};
use pong_svr::svc::PongProbeExecSvc;
use pong_svr::utils::secret_utils;
use pong_svr::wkr::setup_jobx;
use robotech::app::setup_id_worker;
use robotech::db::setup_db_conn;
use robotech::macros::{bootstrap, db_migrate, log_call};
use robotech::redis::setup_redis_conn;
use robotech::web::setup_web_server;
use std::collections::HashMap;
use std::sync::Arc;
use tracing::warn;

bootstrap!(AppConfig);

#[log_call]
async fn setup(
    #[skip_log] app_config: &Arc<AppConfig>,
    #[skip_log] changed: &Option<HashMap<String, Value>>,
    port: Option<u16>,
    old_pid: Option<u32>,
) -> Result<(), anyhow::Error> {
    validate_app_config(app_config).map_err(anyhow::Error::msg)?;
    set_app_profile(Some(app_config.profile_name()));
    setup_app_config(app_config.as_ref().clone());

    // 全新库执行基线；已有库由 sqlx 版本记录管理，不在这里手工改表。
    let db_url = app_config.db.get_url();
    db_migrate!(db_url);

    secret_utils::setup_secret_key(&app_config.pong.secret_key)?;
    setup_id_worker(app_config.id_worker.clone(), changed).await?;
    setup_db_conn(app_config.db.clone(), changed).await?;
    if let Some(redis) = app_config.redis.clone() {
        setup_redis_conn(redis, changed).await?;
    }

    if app_config.api.contains_key("jobx") {
        setup_jobx_api_client(app_config.api.clone(), changed).await?;
        if changed.is_none() {
            setup_jobx(&app_config.pong).await?;
        }
    } else {
        warn!("未配置 [api.jobx]：只提供管理/试跑 API，不注册周期扫描");
    }

    if app_config.api.contains_key("alarm") {
        setup_alarm_api_client(app_config.api.clone(), changed).await?;
        if changed.is_none()
            || changed
                .as_ref()
                .is_some_and(|sections| sections.contains_key("api.alarm"))
        {
            pong_svr::utils::PongAlarmUtils::setup(&app_config.pong.alarm).await?;
        }
    } else {
        warn!("未配置 [api.alarm]：探测与状态正常保存，但不会上报报警中心");
    }

    if changed.is_none() {
        // 启动后每小时清理一次，每轮最多删除 100 批、每批 1000 行；
        // 每批独立事务，避免长事务。当前状态与报警标记不在历史表中，不受影响。
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(3600));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                for _ in 0..100 {
                    match PongProbeExecSvc::cleanup_history(1_000).await {
                        Ok(0) => break,
                        Ok(deleted) => tracing::info!(deleted, "过期探测历史一批已清理"),
                        Err(error) => {
                            warn!(%error, "过期探测历史清理失败，下轮重试");
                            break;
                        }
                    }
                }
            }
        });
    }

    setup_web_server(app_config.web.clone(), port, old_pid, changed).await?;
    Ok(())
}
