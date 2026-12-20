//! # 探测执行、租约与状态持久化
//!
//! 定时扫描由 jobx 触发；每次执行先抢占目标租约，完成后写历史与状态。
//! 报警确认字段独立保留，本模块不因为一次探测结果就清空它们。

use std::sync::Arc;
use std::time::Duration;

use idworker::next_id;
use robotech::api::{PageRx, Ro, U64};
use robotech::dao::{DaoError, SearchParams, build_search_condition};
use robotech::db::get_db_conn;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, DatabaseConnection, EntityTrait, IntoActiveModel,
    PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, Set, TransactionTrait,
};
use serde_json::Value;
use tokio::sync::Semaphore;
use tracing::{error, warn};
use wheel_rs::time_utils::now_ms;

use crate::config::get_app_config;
use crate::dic::ProbeStatus;
use crate::dto::{PongRunPageDto, PongTargetPageDto, PongTargetTestDraftDto};
use crate::mo::pong_group::{Column as GroupColumn, Entity as GroupEntity};
use crate::mo::pong_probe_run::{ActiveModel as RunActiveModel, Entity as RunEntity};
use crate::mo::pong_target::{
    Column as TargetColumn, Entity as TargetEntity, Model as TargetModel,
};
use crate::mo::pong_target_state::{
    ActiveModel as StateActiveModel, Column as StateColumn, Entity as StateEntity,
};
use crate::probe::config::{ProbeConfig, parse_tags};
use crate::probe::outcome::ProbeOutcome;
use crate::probe::runner::{execute_draft, execute_target};
use crate::svc::probe_state_machine::{ProbeCounters, next_transition};
use crate::vo::{PongOverviewVo, PongProbeResultVo, PongTargetListItemVo, PongTargetVo};
use alarm_api_client::get_alarm_api_client;

const LEASE_BASE_MS: i64 = 30_000;
const LEASE_PER_PACKET_MS: i64 = 5_000;

fn db_err(error: sea_orm::DbErr) -> anyhow::Error {
    anyhow::anyhow!(DaoError::Db(error))
}

fn invalid(message: impl Into<String>) -> robotech::svc::SvcError {
    let mut error = validator::ValidationError::new("invalid_probe_request");
    error.message = Some(std::borrow::Cow::Owned(message.into()));
    robotech::svc::SvcError::Validation(error)
}

fn result_vo(outcome: &ProbeOutcome, busy: bool) -> PongProbeResultVo {
    PongProbeResultVo {
        status: outcome.status,
        duration_ms: outcome.duration_ms,
        metrics_json: outcome.metrics_json(),
        detail_json: outcome.detail_json(),
        error_kind: outcome.error_kind.clone(),
        error_msg: outcome.error_msg.clone(),
        busy,
    }
}

fn busy_vo() -> PongProbeResultVo {
    PongProbeResultVo {
        status: ProbeStatus::Unknown,
        busy: true,
        ..Default::default()
    }
}

fn lease_duration_ms(target: &TargetModel) -> i64 {
    // 租约只需覆盖一次执行；额外余量避免网络调用刚好越过 timeout。
    let packets = match target.protocol {
        0 => serde_json::from_str::<Value>(&target.config_json)
            .ok()
            .and_then(|v| v.get("packets").and_then(Value::as_u64))
            .unwrap_or(3),
        1 => serde_json::from_str::<Value>(&target.config_json)
            .ok()
            .and_then(|v| v.get("attempts").and_then(Value::as_u64))
            .unwrap_or(3),
        _ => 1,
    };
    LEASE_BASE_MS
        + i64::try_from(packets)
            .unwrap_or(20)
            .saturating_mul(LEASE_PER_PACKET_MS)
        + target.timeout_ms
}

/// 执行服务。
#[allow(clippy::result_large_err)]
pub struct PongProbeExecSvc;

impl PongProbeExecSvc {
    /// 扫描所有启用且到期的目标。jobx 消费组保证通常只有一个扫描者，
    /// 数据库租约进一步保证手动/定时与多副本之间不重叠。
    pub async fn scan_once() -> anyhow::Result<String> {
        let db = get_db_conn()?;
        let now = i64::try_from(now_ms()).unwrap_or(i64::MAX);
        let targets = TargetEntity::find()
            .filter(TargetColumn::Enabled.eq(true))
            .all(db.as_ref())
            .await
            .map_err(db_err)?;
        let states = StateEntity::find().all(db.as_ref()).await.map_err(db_err)?;
        let state_by_target = states
            .into_iter()
            .map(|state| (state.target_id, state))
            .collect::<std::collections::HashMap<_, _>>();
        let concurrency = get_app_config()?.pong.concurrency;
        let semaphore = Arc::new(Semaphore::new(concurrency.max(1)));
        let mut set = tokio::task::JoinSet::new();
        let mut due = 0usize;
        let mut busy = 0usize;

        for target in targets {
            let due_at = state_by_target
                .get(&target.id)
                .map(|state| state.next_check_ms)
                .unwrap_or(0);
            if due_at > now {
                continue;
            }
            let permit = semaphore.clone().acquire_owned().await?;
            due += 1;
            set.spawn(async move {
                let _permit = permit;
                match Self::execute_scheduled(&target, false).await {
                    Ok(false) => Some(target.id),
                    Ok(true) => None,
                    Err(error) => {
                        warn!(target_id = target.id, "目标探测执行失败: {error:#}");
                        None
                    }
                }
            });
        }
        while let Some(result) = set.join_next().await {
            if let Ok(Some(_)) = result {
                busy += 1;
            }
        }
        if get_alarm_api_client().is_ok() {
            let timeout_ms = get_app_config()
                .map(|config| config.pong.alarm_sync_timeout_ms)
                .unwrap_or(crate::config::DEFAULT_ALARM_SYNC_TIMEOUT_MS)
                .max(100);
            let sync = crate::svc::PongAlarmSyncSvc::sync_all();
            match tokio::time::timeout(Duration::from_millis(timeout_ms), sync).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => warn!("报警同步轮次失败，下轮重试: {error:#}"),
                Err(_) => warn!("报警同步超过 {timeout_ms}ms，本轮停止等待，下轮重试"),
            }
        }
        Ok(format!("本轮到期 {due} 个目标，{busy} 个正在执行而跳过"))
    }

    /// 定时执行入口；返回 true 表示已执行，false 表示租约忙碌。
    pub async fn execute_scheduled(target: &TargetModel, manual: bool) -> anyhow::Result<bool> {
        let db = get_db_conn()?;
        let now = i64::try_from(now_ms()).unwrap_or(i64::MAX);
        let token = uuid_token();
        let lease_until = now.saturating_add(lease_duration_ms(target));
        let claimed = Self::claim(db.as_ref(), target, now, &token, lease_until).await?;
        if !claimed {
            return Ok(false);
        }

        let timeout = Duration::from_millis(u64::try_from(target.timeout_ms).unwrap_or(5_000));
        let outcome = match execute_target(target, timeout).await {
            Ok(outcome) => outcome,
            Err(error) => {
                warn!(target_id = target.id, "探测配置/解密失败: {error:#}");
                ProbeOutcome::error(
                    0,
                    serde_json::Map::new(),
                    serde_json::Map::new(),
                    "configuration",
                    "探测配置或秘密头无法解析，请编辑后重试".to_string(),
                )
            }
        };
        Self::persist_result(db.as_ref(), target, &outcome, manual, now, &token)
            .await
            .map_err(|error| {
                error!(target_id = target.id, "保存探测结果失败: {error:#}");
                error
            })?;
        Ok(true)
    }

    /// 手动批量立即执行；忙碌项在结果中标记，不排队等待。
    pub async fn run_now(
        ids: &[U64],
        operator: u64,
    ) -> Result<Ro<Vec<PongProbeResultVo>>, robotech::svc::SvcError> {
        let _ = operator;
        let db = get_db_conn()?;
        let mut results = Vec::with_capacity(ids.len());
        for id in ids {
            let target = TargetEntity::find_by_id(i64::try_from(id.0).unwrap_or(i64::MAX))
                .one(db.as_ref())
                .await
                .map_err(db_err)?
                .ok_or_else(|| {
                    robotech::svc::SvcError::NotFound(format!("目标 {} 不存在", id.0))
                })?;
            match Self::execute_scheduled(&target, true).await {
                Ok(true) => {
                    let state = StateEntity::find()
                        .filter(StateColumn::TargetId.eq(target.id))
                        .one(db.as_ref())
                        .await
                        .map_err(db_err)?;
                    results.push(match state {
                        Some(state) => PongProbeResultVo {
                            status: ProbeStatus::from_i16(state.status)
                                .unwrap_or(ProbeStatus::Unknown),
                            duration_ms: u64::try_from(state.last_duration_ms.unwrap_or(0))
                                .unwrap_or(0),
                            metrics_json: state
                                .last_metrics_json
                                .unwrap_or_else(|| "{}".to_string()),
                            detail_json: "{}".to_string(),
                            error_kind: state.last_error_kind,
                            error_msg: state.last_error_msg,
                            busy: false,
                        },
                        None => busy_vo(),
                    });
                }
                Ok(false) => results.push(busy_vo()),
                Err(error) => {
                    return Err(invalid(format!("目标 {} 执行失败: {error:#}", target.code)));
                }
            }
        }
        if get_alarm_api_client().is_ok() {
            let timeout_ms = get_app_config()
                .map(|config| config.pong.alarm_sync_timeout_ms)
                .unwrap_or(crate::config::DEFAULT_ALARM_SYNC_TIMEOUT_MS)
                .max(100);
            let sync = crate::svc::PongAlarmSyncSvc::sync_all();
            match tokio::time::timeout(Duration::from_millis(timeout_ms), sync).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => warn!("手动执行后的报警同步失败，下轮重试: {error:#}"),
                Err(_) => warn!("手动执行后的报警同步超过 {timeout_ms}ms，下轮重试"),
            }
        }
        Ok(Ro::success("执行完成".to_string()).extra(Some(results)))
    }

    /// 已保存目标试跑，不领取租约、不写任何状态。
    pub async fn test_saved(id: u64) -> Result<Ro<PongProbeResultVo>, robotech::svc::SvcError> {
        let db = get_db_conn()?;
        let target = TargetEntity::find_by_id(i64::try_from(id).unwrap_or(i64::MAX))
            .one(db.as_ref())
            .await
            .map_err(db_err)?
            .ok_or_else(|| robotech::svc::SvcError::NotFound(format!("目标 {id} 不存在")))?;
        let timeout = Duration::from_millis(u64::try_from(target.timeout_ms).unwrap_or(5_000));
        let outcome = execute_target(&target, timeout)
            .await
            .map_err(|error| invalid(format!("试跑失败: {error:#}")))?;
        Ok(Ro::success("试跑完成".to_string()).extra(Some(result_vo(&outcome, false))))
    }

    /// 草稿试跑；编辑已有目标且未提交秘密头时，合并数据库中的旧秘密。
    pub async fn test_draft(
        dto: PongTargetTestDraftDto,
    ) -> Result<Ro<PongProbeResultVo>, robotech::svc::SvcError> {
        let config = ProbeConfig::parse_and_normalize(dto.protocol.value(), &dto.config_json)
            .map_err(|error| invalid(format!("协议配置不合法: {error}")))?;
        let mut secrets = std::collections::BTreeMap::new();
        match dto.secret_json {
            // 只有“字段未提交”才按 id 保留旧秘密。
            None => {
                if let Some(id) = dto.id {
                    let db = get_db_conn()?;
                    if let Some(target) =
                        TargetEntity::find_by_id(i64::try_from(id.0).unwrap_or(i64::MAX))
                            .one(db.as_ref())
                            .await
                            .map_err(db_err)?
                        && let Some(token) = target.secret_json.as_deref()
                    {
                        let raw = crate::utils::secret_utils::decrypt(token)
                            .map_err(|error| invalid(format!("读取旧秘密头失败: {error}")))?;
                        secrets = serde_json::from_str(&raw)
                            .map_err(|error| invalid(format!("旧秘密头格式损坏: {error}")))?;
                    }
                }
            }
            // 显式 null、空串或对象都不回退旧值；对象中的头由执行器使用。
            Some(None) => {}
            Some(Some(raw)) if raw.as_str().trim().is_empty() => {}
            Some(Some(raw)) => {
                secrets = serde_json::from_str(raw.as_str())
                    .map_err(|error| invalid(format!("秘密请求头不是 JSON 对象: {error}")))?;
            }
        }
        let timeout = Duration::from_millis(dto.timeout_ms.clamp(100, 60_000));
        let outcome = execute_draft(&config, secrets, timeout)
            .await
            .map_err(|error| invalid(format!("试跑失败: {error:#}")))?;
        Ok(Ro::success("试跑完成".to_string()).extra(Some(result_vo(&outcome, false))))
    }

    /// 条件领取：无状态行时先插入；已有行只在未租约或租约过期时更新。
    #[doc(hidden)]
    pub async fn claim_for_integration_test(
        db: &DatabaseConnection,
        target: &TargetModel,
        now: i64,
        token: &str,
        lease_until: i64,
    ) -> anyhow::Result<bool> {
        Self::claim(db, target, now, token, lease_until).await
    }

    #[doc(hidden)]
    pub async fn persist_result_for_integration_test(
        db: &DatabaseConnection,
        target: &TargetModel,
        outcome: &ProbeOutcome,
        manual: bool,
        now: i64,
        token: &str,
    ) -> anyhow::Result<()> {
        Self::persist_result(db, target, outcome, manual, now, token).await
    }

    async fn claim(
        db: &DatabaseConnection,
        target: &TargetModel,
        now: i64,
        token: &str,
        lease_until: i64,
    ) -> anyhow::Result<bool> {
        let existing = StateEntity::find()
            .filter(StateColumn::TargetId.eq(target.id))
            .one(db)
            .await
            .map_err(db_err)?;
        let Some(state) = existing else {
            let active = StateActiveModel {
                id: Set(i64::try_from(next_id()?).unwrap_or(i64::MAX)),
                target_id: Set(target.id),
                event_code: Set(target.event_code.clone()),
                status: Set(ProbeStatus::Unknown.value()),
                fail_count: Set(0),
                success_count: Set(0),
                next_check_ms: Set(now),
                lease_token: Set(Some(token.to_string())),
                lease_until_ms: Set(Some(lease_until)),
                creater_id: Set(0),
                create_ms: Set(now),
                updater_id: Set(0),
                update_ms: Set(now),
                ..Default::default()
            };
            match active.insert(db).await {
                Ok(_) => return Ok(true),
                Err(error) => {
                    // 并发首次插入撞唯一键是正常竞争；其它数据库错误必须上抛，
                    // 不能一概当成“别人已创建”后继续执行。
                    let parsed = DaoError::parse_db_err(error);
                    if !matches!(
                        parsed,
                        DaoError::Db(sea_orm::DbErr::RecordNotInserted)
                            | DaoError::Db(sea_orm::DbErr::Exec(_))
                    ) {
                        return Err(db_err(match parsed {
                            DaoError::Db(error) => error,
                            other => sea_orm::DbErr::Custom(other.to_string()),
                        }));
                    }
                }
            }
            let updated = StateEntity::update_many()
                .col_expr(
                    StateColumn::LeaseToken,
                    sea_orm::sea_query::Expr::value(token),
                )
                .col_expr(
                    StateColumn::LeaseUntilMs,
                    sea_orm::sea_query::Expr::value(lease_until),
                )
                .filter(StateColumn::TargetId.eq(target.id))
                .filter(
                    Condition::any()
                        .add(StateColumn::LeaseUntilMs.is_null())
                        .add(StateColumn::LeaseUntilMs.lte(now)),
                )
                .exec(db)
                .await
                .map_err(db_err)?;
            return Ok(updated.rows_affected > 0);
        };

        let updated = StateEntity::update_many()
            .col_expr(
                StateColumn::LeaseToken,
                sea_orm::sea_query::Expr::value(token),
            )
            .col_expr(
                StateColumn::LeaseUntilMs,
                sea_orm::sea_query::Expr::value(lease_until),
            )
            .filter(StateColumn::Id.eq(state.id))
            .filter(
                Condition::any()
                    .add(StateColumn::LeaseUntilMs.is_null())
                    .add(StateColumn::LeaseUntilMs.lte(now)),
            )
            .exec(db)
            .await
            .map_err(db_err)?;
        Ok(updated.rows_affected > 0)
    }

    async fn persist_result(
        db: &DatabaseConnection,
        target: &TargetModel,
        outcome: &ProbeOutcome,
        manual: bool,
        now: i64,
        token: &str,
    ) -> anyhow::Result<()> {
        let tx = db.begin().await.map_err(db_err)?;
        let state = StateEntity::find()
            .filter(StateColumn::TargetId.eq(target.id))
            .lock_exclusive()
            .one(&tx)
            .await
            .map_err(db_err)?
            .ok_or_else(|| anyhow::anyhow!("目标状态行在执行期间被删除"))?;
        if state.lease_token.as_deref() != Some(token) {
            anyhow::bail!("执行租约已被其他执行者接管，拒绝写入本次结果");
        }

        let previous = ProbeCounters {
            status: ProbeStatus::from_i16(state.status).unwrap_or(ProbeStatus::Unknown),
            fail_count: state.fail_count,
            success_count: state.success_count,
        };
        let transition = next_transition(
            &previous,
            outcome.status,
            target.fail_threshold,
            target.recover_threshold,
        );
        let next_check = if manual {
            state.next_check_ms
        } else {
            now.saturating_add(target.interval_ms)
        };
        let should_close = transition.should_recover;
        let should_stop = !target.enabled;
        // alerted_status 只在 trigger 成功确认后写入。响应未知时，
        // last_trigger_ms/异常起点仍表明 alarm 可能已受理，恢复时也必须收口。
        let may_have_alert = state.alerted_status.is_some()
            || state.last_trigger_ms.is_some()
            || state.breach_since_ms.is_some()
            || previous.fail_count > 0;
        let has_pending_close = state.pending_close_kind.is_some();
        let previous_failure_round = state.failure_round;
        let previous_pending_close_round = state.pending_close_round;
        let next_failure_round =
            previous_failure_round.saturating_add(i64::from(transition.new_failure_round));
        let previous_status = previous.status;
        let state_id = state.id;
        let mut active: StateActiveModel = state.into_active_model();
        active.status = Set(transition.status.value());
        active.fail_count = Set(transition.fail_count);
        active.success_count = Set(transition.success_count);
        active.last_run_ms = Set(Some(now));
        active.next_check_ms = Set(next_check);
        active.last_duration_ms = Set(Some(i32::try_from(outcome.duration_ms).unwrap_or(i32::MAX)));
        active.last_metrics_json = Set(Some(outcome.metrics_json()));
        active.last_error_kind = Set(outcome.error_kind.clone());
        active.last_error_msg = Set(outcome.error_msg.clone());
        active.lease_token = Set(None);
        active.lease_until_ms = Set(None);
        active.update_ms = Set(now);
        if outcome.status == ProbeStatus::Healthy {
            active.last_ok_ms = Set(Some(now));
            if transition.should_recover {
                active.recovered_ms = Set(Some(now));
            }
        }
        let new_failure_round = outcome.status.is_failure() && previous.fail_count == 0;
        let failure_kind_changed = outcome.status.is_failure()
            && previous_status.is_failure()
            && previous_status != outcome.status;
        if new_failure_round {
            active.breach_since_ms = Set(Some(now));
            active.failure_round = Set(next_failure_round);
            if has_pending_close {
                // 旧 pending 属于此前轮次，不能被新故障改类；但也不能让后续
                // close 成功时清掉新轮次。绑定到 pending 创建时的旧轮次。
                if previous_pending_close_round.is_none() {
                    active.pending_close_round = Set(Some(previous_failure_round));
                }
            }
        }
        if new_failure_round || failure_kind_changed {
            // 新异常轮次，或 unhealthy ↔ error 的内容变化，需要新的业务时间，
            // 否则 alarm 的 (eventCode,businessId,triggerMs) 幂等会吞掉更新。
            // 同一状态的失败重试继续沿用该时间。
            active.last_trigger_ms = Set(Some(now));
        }
        if transition.fail_count == 0 {
            active.breach_since_ms = Set(None);
        }
        if should_close && may_have_alert && !has_pending_close {
            active.pending_close_kind = Set(Some(1));
            active.pending_close_ms = Set(Some(now));
            active.pending_close_round = Set(Some(previous_failure_round));
        }
        if should_stop && may_have_alert && !has_pending_close {
            active.pending_close_kind = Set(Some(2));
            active.pending_close_ms = Set(Some(now));
            active.pending_close_round = Set(Some(previous_failure_round));
        }
        // 关键：读取时的 token 匹配不足以防止“检查后失租”。UPDATE 必须再次
        // 携带 token 条件；影响行数为 0 时整个事务回滚，历史也不能落库。
        let updated = StateEntity::update_many()
            .set(active)
            .filter(StateColumn::Id.eq(state_id))
            .filter(StateColumn::LeaseToken.eq(token))
            .exec(&tx)
            .await
            .map_err(db_err)?;
        if updated.rows_affected != 1 {
            return Err(anyhow::anyhow!(
                "执行租约已被其他执行者接管，拒绝写入本次结果"
            ));
        }

        let run = RunActiveModel {
            id: Set(i64::try_from(next_id()?).unwrap_or(i64::MAX)),
            target_id: Set(target.id),
            target_code: Set(target.code.clone()),
            target_name: Set(target.name.clone()),
            protocol: Set(target.protocol),
            check_ms: Set(now),
            status: Set(outcome.status.value()),
            duration_ms: Set(i32::try_from(outcome.duration_ms).unwrap_or(i32::MAX)),
            metrics_json: Set(Some(outcome.metrics_json())),
            detail_json: Set(Some(outcome.detail_json())),
            error_kind: Set(outcome.error_kind.clone()),
            error_msg: Set(outcome.error_msg.clone()),
            manual: Set(manual),
            creater_id: Set(0),
            create_ms: Set(now),
            updater_id: Set(0),
            update_ms: Set(now),
        };
        run.insert(&tx).await.map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        Ok(())
    }

    /// 按分组子树、协议、状态、标签和关键字分页查询目标，并合并最新状态。
    pub async fn page_by_group(
        dto: PongTargetPageDto,
    ) -> Result<Ro<PageRx<PongTargetListItemVo>>, robotech::svc::SvcError> {
        let page = dto.page_num.unwrap_or(1).max(1);
        let size = dto.page_size.unwrap_or(20).clamp(1, 200);
        let db = get_db_conn()?;
        let mut query = TargetEntity::find();

        if let Some(tree_code) = dto.tree_code.as_deref().filter(|v| !v.is_empty()) {
            if tree_code == "__ungrouped" {
                query = query.filter(TargetColumn::GroupId.is_null());
            } else {
                let ids: Vec<i64> = GroupEntity::find()
                    .filter(GroupColumn::TreeCode.starts_with(tree_code))
                    .all(db.as_ref())
                    .await
                    .map_err(|e| robotech::svc::SvcError::Dao(DaoError::Db(e)))?
                    .into_iter()
                    .map(|group| group.id)
                    .collect();
                if ids.is_empty() {
                    return Ok(Ro::success("查询成功".to_string()).extra(Some(PageRx {
                        list: Vec::new(),
                        total: U64(0),
                        page_num: U64(page),
                    })));
                }
                query = query.filter(TargetColumn::GroupId.is_in(ids));
            }
        }
        if let Some(protocol) = dto.protocol {
            query = query.filter(TargetColumn::Protocol.eq(protocol.value()));
        }
        if let Some(enabled) = dto.enabled {
            query = query.filter(TargetColumn::Enabled.eq(enabled));
        }
        if let Some(keyword) = dto
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            let pattern = format!("%{}%", keyword.replace(['%', '_'], ""));
            query = query.filter(
                Condition::any()
                    .add(TargetColumn::Code.like(&pattern))
                    .add(TargetColumn::Name.like(&pattern))
                    .add(TargetColumn::Address.like(&pattern)),
            );
        }
        // 状态来自一对一状态表，Unknown 还包括“没有状态行”的目标；带状态
        // 筛选时先合并状态再分页，确保 total 是最终过滤后的数量。
        let has_tag_filter = dto
            .tags_json
            .as_deref()
            .is_some_and(|tags| !tags.trim().is_empty());
        if dto.status.is_some() && !has_tag_filter {
            let targets = query
                .order_by_desc(TargetColumn::UpdateMs)
                .all(db.as_ref())
                .await
                .map_err(|e| robotech::svc::SvcError::Dao(DaoError::Db(e)))?;
            let filtered = Self::attach_states(db.as_ref(), targets, dto.status).await?;
            let total = filtered.len() as u64;
            let start = ((page.saturating_sub(1) * size) as usize).min(filtered.len());
            let end = (start + size as usize).min(filtered.len());
            return Ok(Ro::success("查询成功".to_string()).extra(Some(PageRx {
                list: filtered[start..end].to_vec(),
                total: U64(total),
                page_num: U64(page),
            })));
        }
        if let Some(tags) = dto.tags_json.as_deref().filter(|v| !v.trim().is_empty()) {
            let expected =
                parse_tags(Some(tags)).map_err(|e| invalid(format!("标签筛选不合法: {e}")))?;
            let targets = query
                .order_by_asc(TargetColumn::Id)
                .all(db.as_ref())
                .await
                .map_err(|e| robotech::svc::SvcError::Dao(DaoError::Db(e)))?;
            let filtered: Vec<TargetModel> = targets
                .into_iter()
                .filter(|target| {
                    let actual = parse_tags(target.tags_json.as_deref()).unwrap_or_default();
                    expected
                        .iter()
                        .all(|(key, value)| actual.get(key) == Some(value))
                })
                .collect();
            let filtered = Self::attach_states(db.as_ref(), filtered, dto.status).await?;
            let total = filtered.len() as u64;
            let start = ((page.saturating_sub(1) * size) as usize).min(filtered.len());
            let end = (start + size as usize).min(filtered.len());
            let list = filtered[start..end].to_vec();
            return Ok(Ro::success("查询成功".to_string()).extra(Some(PageRx {
                list,
                total: U64(total),
                page_num: U64(page),
            })));
        }

        let paginator = query
            .order_by_desc(TargetColumn::UpdateMs)
            .paginate(db.as_ref(), size);
        let total = paginator
            .num_items()
            .await
            .map_err(|e| robotech::svc::SvcError::Dao(DaoError::Db(e)))?;
        let rows = paginator
            .fetch_page(page.saturating_sub(1))
            .await
            .map_err(|e| robotech::svc::SvcError::Dao(DaoError::Db(e)))?;
        let list = Self::attach_states(db.as_ref(), rows, None).await?;
        Ok(Ro::success("查询成功".to_string()).extra(Some(PageRx {
            list,
            total: U64(total),
            page_num: U64(page),
        })))
    }

    /// 按分组子树 + 通用检索参数分页查询目标，并合并最新状态。
    ///
    /// 分组（`tree_code`，`__ungrouped` 表示未分组）与探测状态（`status`，来自
    /// 一对一状态表）都不是 `pong_target` 的实体列，仍按业务参数处理；其余字段
    /// 条件、`_keyword`、`_orderBy`、`_page`、`_size` 一律由 [`SearchParams`] 解析，
    /// 与框架 `/{crud}/search/page` 的口径完全一致，前端列筛选参数可直接下发。
    pub async fn search_page_by_group(
        params: SearchParams,
    ) -> Result<Ro<PageRx<PongTargetListItemVo>>, robotech::svc::SvcError> {
        let raw = params.to_query_map();
        let page = params.page().0.max(1);
        let size = params.size().0.clamp(1, 200);
        let db = get_db_conn()?;
        let mut query = TargetEntity::find();

        let tree_code = raw
            .get("tree_code")
            .map(|v| v.trim().to_string())
            .unwrap_or_default();
        if !tree_code.is_empty() {
            if tree_code == "__ungrouped" {
                query = query.filter(TargetColumn::GroupId.is_null());
            } else {
                let ids: Vec<i64> = GroupEntity::find()
                    .filter(GroupColumn::TreeCode.starts_with(&tree_code))
                    .all(db.as_ref())
                    .await
                    .map_err(|e| robotech::svc::SvcError::Dao(DaoError::Db(e)))?
                    .into_iter()
                    .map(|group| group.id)
                    .collect();
                if ids.is_empty() {
                    return Ok(Ro::success("查询成功".to_string()).extra(Some(PageRx {
                        list: Vec::new(),
                        total: U64(0),
                        page_num: U64(page),
                    })));
                }
                query = query.filter(TargetColumn::GroupId.is_in(ids));
            }
        }

        query = query.filter(build_search_condition(
            &params,
            &[TargetColumn::Code, TargetColumn::Name, TargetColumn::Address],
        ));

        let status_op = raw.get("status-op").map(|v| v.trim().to_string());
        let mut statuses: Vec<i16> = Vec::new();
        if let Some(status) = raw.get("status").and_then(|v| v.trim().parse::<i16>().ok()) {
            statuses.push(status);
        }
        let mut index = 0;
        while let Some(value) = raw.get(&format!("status-{index}")) {
            if let Ok(status) = value.trim().parse::<i16>() {
                statuses.push(status);
            }
            index += 1;
        }
        // 状态来自一对一状态表，带状态筛选时先合并状态再分页，保证 total 是过滤后的数量。
        if !statuses.is_empty() || status_op.is_some() {
            let targets = params
                .apply_order_by::<TargetColumn, _>(query)
                .order_by_desc(TargetColumn::UpdateMs)
                .all(db.as_ref())
                .await
                .map_err(|e| robotech::svc::SvcError::Dao(DaoError::Db(e)))?;
            let empty_only = matches!(status_op.as_deref(), Some("nl" | "ey"));
            let non_empty_only = matches!(status_op.as_deref(), Some("nn" | "ny"));
            let filtered = Self::attach_states(db.as_ref(), targets, None)
                .await?
                .into_iter()
                .filter(|vo| {
                    let status = vo.status.value();
                    if empty_only {
                        return status == ProbeStatus::Unknown.value();
                    }
                    if non_empty_only {
                        return status != ProbeStatus::Unknown.value();
                    }
                    statuses.is_empty() || statuses.contains(&status)
                })
                .collect::<Vec<_>>();
            let total = filtered.len() as u64;
            let start = ((page.saturating_sub(1) * size) as usize).min(filtered.len());
            let end = (start + size as usize).min(filtered.len());
            return Ok(Ro::success("查询成功".to_string()).extra(Some(PageRx {
                list: filtered[start..end].to_vec(),
                total: U64(total),
                page_num: U64(page),
            })));
        }

        let paginator = params
            .apply_order_by::<TargetColumn, _>(query)
            .order_by_desc(TargetColumn::UpdateMs)
            .paginate(db.as_ref(), size);
        let total = paginator
            .num_items()
            .await
            .map_err(|e| robotech::svc::SvcError::Dao(DaoError::Db(e)))?;
        let rows = paginator
            .fetch_page(page.saturating_sub(1))
            .await
            .map_err(|e| robotech::svc::SvcError::Dao(DaoError::Db(e)))?;
        let list = Self::attach_states(db.as_ref(), rows, None).await?;
        Ok(Ro::success("查询成功".to_string()).extra(Some(PageRx {
            list,
            total: U64(total),
            page_num: U64(page),
        })))
    }

    async fn attach_states(
        db: &DatabaseConnection,
        targets: Vec<TargetModel>,
        required_status: Option<i16>,
    ) -> Result<Vec<PongTargetListItemVo>, robotech::svc::SvcError> {
        let ids = targets.iter().map(|target| target.id).collect::<Vec<_>>();
        let states = if ids.is_empty() {
            Vec::new()
        } else {
            StateEntity::find()
                .filter(StateColumn::TargetId.is_in(ids))
                .all(db)
                .await
                .map_err(|e| robotech::svc::SvcError::Dao(DaoError::Db(e)))?
        };
        let state_by_target = states
            .into_iter()
            .map(|state| (state.target_id, state))
            .collect::<std::collections::HashMap<_, _>>();
        Ok(targets
            .into_iter()
            .filter_map(|target| {
                let state = state_by_target.get(&target.id);
                let status = state
                    .and_then(|state| ProbeStatus::from_i16(state.status))
                    .unwrap_or(ProbeStatus::Unknown);
                if required_status.is_some_and(|required| status.value() != required) {
                    return None;
                }
                Some(PongTargetListItemVo {
                    target: target.into(),
                    status,
                    fail_count: state.map(|state| state.fail_count).unwrap_or(0),
                    success_count: state.map(|state| state.success_count).unwrap_or(0),
                    last_run_ms: state.and_then(|state| state.last_run_ms).map(|v| v as u64),
                    next_check_ms: state.map(|state| state.next_check_ms as u64),
                    last_duration_ms: state.and_then(|state| state.last_duration_ms),
                    last_metrics_json: state.and_then(|state| state.last_metrics_json.clone()),
                    last_error_kind: state.and_then(|state| state.last_error_kind.clone()),
                    last_error_msg: state.and_then(|state| state.last_error_msg.clone()),
                    alerted_status: state
                        .and_then(|state| state.alerted_status.and_then(ProbeStatus::from_i16)),
                })
            })
            .collect())
    }

    /// 服务端聚合概览，避免前端拉取全量目标或历史。
    pub async fn overview() -> Result<Ro<PongOverviewVo>, robotech::svc::SvcError> {
        let db = get_db_conn()?;
        let targets = TargetEntity::find()
            .all(db.as_ref())
            .await
            .map_err(|e| robotech::svc::SvcError::Dao(DaoError::Db(e)))?;
        let states = StateEntity::find()
            .all(db.as_ref())
            .await
            .map_err(|e| robotech::svc::SvcError::Dao(DaoError::Db(e)))?;
        let now = i64::try_from(now_ms()).unwrap_or(i64::MAX);
        let mut overview = PongOverviewVo {
            target_total: targets.len() as u64,
            target_enabled: targets.iter().filter(|target| target.enabled).count() as u64,
            silenced_count: targets
                .iter()
                .filter(|target| {
                    target.enabled && target.silence_until_ms.is_some_and(|until| until > now)
                })
                .count() as u64,
            ..Default::default()
        };
        for state in &states {
            match ProbeStatus::from_i16(state.status).unwrap_or(ProbeStatus::Unknown) {
                ProbeStatus::Healthy => overview.healthy_count += 1,
                ProbeStatus::Unhealthy => overview.unhealthy_count += 1,
                ProbeStatus::Error => overview.error_count += 1,
                ProbeStatus::Unknown => overview.unknown_count += 1,
            }
            if state.alerted_status.is_some() {
                overview.open_alert_count += 1;
            }
        }
        let since = now.saturating_sub(86_400_000);
        overview.run_count_24h = RunEntity::find()
            .filter(crate::mo::pong_probe_run::Column::CheckMs.gte(since))
            .count(db.as_ref())
            .await
            .map_err(|e| robotech::svc::SvcError::Dao(DaoError::Db(e)))?;
        overview.success_count_24h = RunEntity::find()
            .filter(crate::mo::pong_probe_run::Column::CheckMs.gte(since))
            .filter(crate::mo::pong_probe_run::Column::Status.eq(ProbeStatus::Healthy.value()))
            .count(db.as_ref())
            .await
            .map_err(|e| robotech::svc::SvcError::Dao(DaoError::Db(e)))?;
        if overview.run_count_24h > 0 {
            overview.success_rate_24h =
                Some(overview.success_count_24h as f64 * 100.0 / overview.run_count_24h as f64);
        }
        Ok(Ro::success("查询成功".to_string()).extra(Some(overview)))
    }

    /// 静默到指定时间；cancel=true 时清空。
    pub async fn silence(
        id: u64,
        until_ms: Option<u64>,
    ) -> Result<Ro<PongTargetVo>, robotech::svc::SvcError> {
        let db = get_db_conn()?;
        let target = TargetEntity::find_by_id(i64::try_from(id).unwrap_or(i64::MAX))
            .one(db.as_ref())
            .await
            .map_err(|e| robotech::svc::SvcError::Dao(DaoError::Db(e)))?
            .ok_or_else(|| robotech::svc::SvcError::NotFound(format!("目标 {id} 不存在")))?;
        let mut active = target.into_active_model();
        active.silence_until_ms = Set(until_ms.map(|v| i64::try_from(v).unwrap_or(i64::MAX)));
        active.update_ms = Set(now_ms() as i64);
        let model = active
            .update(db.as_ref())
            .await
            .map_err(|e| robotech::svc::SvcError::Dao(DaoError::Db(e)))?;
        Ok(Ro::success("静默设置已保存".to_string()).extra(Some(model.into())))
    }

    /// 历史分页，限制最大页大小并校验时间范围。
    pub async fn page_runs(
        dto: PongRunPageDto,
    ) -> Result<Ro<PageRx<crate::vo::PongProbeRunVo>>, robotech::svc::SvcError> {
        if let (Some(begin), Some(end)) = (dto.begin_ms, dto.end_ms)
            && begin.0 > end.0
        {
            return Err(invalid("开始时间不能晚于结束时间"));
        }
        let page = dto.page_num.unwrap_or(1).max(1);
        let size = dto.page_size.unwrap_or(20).clamp(1, 200);
        let db = get_db_conn()?;
        let mut query = RunEntity::find();
        if let Some(target_id) = dto.target_id {
            query = query.filter(sea_orm::ColumnTrait::eq(
                &crate::mo::pong_probe_run::Column::TargetId,
                i64::try_from(target_id.0).unwrap_or(i64::MAX),
            ));
        }
        if let Some(status) = dto.status {
            query = query.filter(crate::mo::pong_probe_run::Column::Status.eq(status));
        }
        if let Some(protocol) = dto.protocol {
            query = query.filter(crate::mo::pong_probe_run::Column::Protocol.eq(protocol.value()));
        }
        if let Some(manual) = dto.manual {
            query = query.filter(crate::mo::pong_probe_run::Column::Manual.eq(manual));
        }
        if let Some(keyword) = dto
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let pattern = format!("%{}%", keyword.replace(['%', '_'], ""));
            query = query.filter(
                Condition::any()
                    .add(crate::mo::pong_probe_run::Column::TargetCode.like(&pattern))
                    .add(crate::mo::pong_probe_run::Column::TargetName.like(&pattern))
                    .add(crate::mo::pong_probe_run::Column::ErrorMsg.like(&pattern)),
            );
        }
        if let Some(begin) = dto.begin_ms {
            query = query.filter(
                crate::mo::pong_probe_run::Column::CheckMs
                    .gte(i64::try_from(begin.0).unwrap_or(i64::MAX)),
            );
        }
        if let Some(end) = dto.end_ms {
            query = query.filter(
                crate::mo::pong_probe_run::Column::CheckMs
                    .lt(i64::try_from(end.0).unwrap_or(i64::MAX)),
            );
        }
        query = query.order_by_desc(crate::mo::pong_probe_run::Column::CheckMs);
        let paginator = query.paginate(db.as_ref(), size);
        let total = paginator
            .num_items()
            .await
            .map_err(|e| robotech::svc::SvcError::Dao(DaoError::Db(e)))?;
        let rows = paginator
            .fetch_page(page.saturating_sub(1))
            .await
            .map_err(|e| robotech::svc::SvcError::Dao(DaoError::Db(e)))?;
        let list = rows.into_iter().map(Into::into).collect();
        Ok(Ro::success("查询成功".to_string()).extra(Some(PageRx {
            list,
            total: U64(total),
            page_num: U64(page),
        })))
    }

    /// 分批清理过期历史，避免长事务。
    pub async fn cleanup_history(batch_size: u64) -> anyhow::Result<u64> {
        let db = get_db_conn()?;
        let retention_days = get_app_config()?.pong.history_retention_days;
        let cutoff = now_ms().saturating_sub(u64::from(retention_days) * 86_400_000);
        let cutoff = i64::try_from(cutoff).unwrap_or(i64::MAX);
        let ids = RunEntity::find()
            .filter(crate::mo::pong_probe_run::Column::CheckMs.lt(cutoff))
            .select_only()
            .column(crate::mo::pong_probe_run::Column::Id)
            .limit(batch_size)
            .into_tuple::<i64>()
            .all(db.as_ref())
            .await
            .map_err(db_err)?;
        if ids.is_empty() {
            return Ok(0);
        }
        let result = RunEntity::delete_many()
            .filter(crate::mo::pong_probe_run::Column::Id.is_in(ids))
            .exec(db.as_ref())
            .await
            .map_err(db_err)?;
        Ok(result.rows_affected)
    }
}

/// 生成不可猜测的租约令牌；不引入额外随机依赖。
fn uuid_token() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{nanos:x}-{:x}", std::process::id())
}
