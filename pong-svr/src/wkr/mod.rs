//! jobx 扫描执行器注册。

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use jobx_api::vo::JobxTaskVo;
use jobx_api_client::get_jobx_api_client;
use jobx_wkr::{
    JobxExecutorConfig, JobxTaskHandler, ensure_existing_job_group, ensure_job_group,
    init_jobx_executor,
};
use robotech::api::{RO_CODE_WARNING_DUPLICATE_KEY, U64};
use tracing::info;

use crate::config::PongConfig;
use crate::svc::PongProbeExecSvc;

/// 计划分组与名称。
pub const JOB_GROUP_NAME: &str = "网络拨测中心";
const JOB_GROUP_REMARK: &str = "Pong 网络拨测目标的到期扫描与报警同步";
const SCAN_JOB_NAME: &str = "网络拨测扫描";

struct ScanHandler;

#[async_trait]
impl JobxTaskHandler for ScanHandler {
    async fn handle(&self, _task: &JobxTaskVo) -> anyhow::Result<String> {
        PongProbeExecSvc::scan_once().await
    }
}

/// 注册执行器、分组和固定频率计划；重复启动只确认已有计划归属。
pub async fn setup_jobx(config: &PongConfig) -> anyhow::Result<()> {
    let executor = JobxExecutorConfig::builder()
        .executor_code(config.executor_code.clone())
        .max_messages(100_000)
        .last_only(true)
        .build();
    init_jobx_executor(executor, Arc::new(ScanHandler)).await?;

    let group_name = if config.job_group_name.trim().is_empty() {
        JOB_GROUP_NAME.to_string()
    } else {
        config.job_group_name.clone()
    };
    let group_id = ensure_job_group(&group_name, Some(JOB_GROUP_REMARK)).await?;
    let client = get_jobx_api_client()?;
    let job = jobx_wkr::JobxJobConfig::builder()
        .name(SCAN_JOB_NAME.to_string())
        .executor_code(config.executor_code.clone())
        .interval_duration(Some(Duration::from_millis(config.scan_tick_ms)))
        .stream_max_len(Some(100))
        .build();
    let mut add: jobx_api::dto::JobxJobAddDto = job.into();
    add.group_id = Some(Some(U64::from(group_id)));
    match client.job.add(&add).await {
        Ok(ro) if ro.is_ok() => {
            info!("网络拨测扫描计划已登记: interval={}ms", config.scan_tick_ms);
        }
        Ok(ro) if ro.is_warn_code(RO_CODE_WARNING_DUPLICATE_KEY) => {
            ensure_existing_job_group(SCAN_JOB_NAME, group_id).await?;
            info!("网络拨测扫描计划已存在，分组归属已确认");
        }
        Ok(ro) => anyhow::bail!("网络拨测扫描计划登记失败: {ro:?}"),
        Err(error) => anyhow::bail!("网络拨测扫描计划登记失败: {error:?}"),
    }
    Ok(())
}
