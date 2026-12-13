//! # 报警状态同步
//!
//! 只在 alarm 确认后修改 `alerted_status`。每个目标状态行在事务内排他锁定，
//! 使探测结果落库、停用/删除标记和 trigger/close 不会基于过期状态互相覆盖。
//! 目标删除后状态行仍保留事件码，因而仍可完成 Stopped 收口；成功后才删除孤儿状态。

use alarm_api::dic::AlarmCloseKind;
use alarm_api_client::get_alarm_api_client;
use robotech::db::get_db_conn;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, IntoActiveModel, QueryFilter, QuerySelect, Set,
    TransactionTrait,
};
use tracing::{info, warn};
use wheel_rs::time_utils::now_ms;

use crate::dic::{ProbeStatus, TargetSeverity};
use crate::mo::pong_group::Entity as GroupEntity;
use crate::mo::pong_target::{Column as TargetColumn, Entity as TargetEntity};
use crate::mo::pong_target_state::{ActiveModel as StateActiveModel, Entity as StateEntity};
use crate::probe::outcome::ProbeOutcome;
use crate::utils::PongAlarmUtils;

/// 报警同步服务。
pub struct PongAlarmSyncSvc;

/// 是否存在“alarm 已受理但本地尚未确认”的可能。
///
/// 失败计数和异常起点在达到上报阈值前就会存在，因此这里采用保守口径：
/// 宁可对未创建的报警执行一次幂等 close，也不能漏掉未知结果的 trigger。
fn may_have_active_alert(state: &crate::mo::pong_target_state::Model) -> bool {
    state.alerted_status.is_some()
        || state.fail_count > 0
        || state.last_trigger_ms.is_some()
        || state.breach_since_ms.is_some()
}

impl PongAlarmSyncSvc {
    /// 同步全部状态行；单项失败只记录，不阻塞其它目标。
    pub async fn sync_all() -> anyhow::Result<()> {
        if get_alarm_api_client().is_err() {
            return Ok(());
        }
        let db = get_db_conn()?;
        Self::sync_with_db(db.as_ref()).await
    }

    #[doc(hidden)]
    pub async fn sync_with_db(db: &sea_orm::DatabaseConnection) -> anyhow::Result<()> {
        let states = StateEntity::find().all(db).await?;
        let now = i64::try_from(now_ms()).unwrap_or(i64::MAX);
        for state in states {
            if let Err(error) = Self::sync_one(db, state.id, now).await {
                warn!(
                    target_id = state.target_id,
                    event_code = %state.event_code,
                    "报警同步失败，保留确认标记等待重试: {error:#}"
                );
            }
        }
        Ok(())
    }

    async fn sync_one(
        db: &sea_orm::DatabaseConnection,
        state_id: i64,
        now: i64,
    ) -> anyhow::Result<()> {
        let tx = db.begin().await?;
        // 行锁一直持有到本次 alarm 调用及本地确认提交结束。停用/删除和探测
        // 持久化使用同一把锁，避免“trigger 成功后才发现目标已停止”的漏收口。
        let state = StateEntity::find_by_id(state_id)
            .lock_exclusive()
            .one(&tx)
            .await?;
        let Some(state) = state else {
            return Ok(());
        };
        let target = TargetEntity::find()
            .filter(TargetColumn::Id.eq(state.target_id))
            .one(&tx)
            .await?;

        let stopped = target.as_ref().is_none_or(|target| !target.enabled);
        let status = ProbeStatus::from_i16(state.status).unwrap_or(ProbeStatus::Unknown);
        let recovery_reached = target.as_ref().is_some_and(|target| {
            status == ProbeStatus::Healthy && state.success_count >= target.recover_threshold
        });
        // 未确认 trigger 不等于 alarm 未受理。停止/删除或已达恢复阈值时，
        // 即使旧版本尚未写入 pending，也要根据异常轮次推断收口类别。
        let inferred_close_kind =
            if state.pending_close_kind.is_some() || !may_have_active_alert(&state) {
                None
            } else if stopped {
                Some(2)
            } else if recovery_reached {
                Some(1)
            } else {
                None
            };
        let close_kind_code = state.pending_close_kind.or(inferred_close_kind);

        if let Some(kind) = close_kind_code {
            let close_kind = if kind == 1 {
                AlarmCloseKind::Recovered
            } else {
                AlarmCloseKind::Stopped
            };
            let remark = if kind == 1 {
                "连续探测成功达到恢复阈值，Pong 上报恢复"
            } else {
                "目标已停用或删除，巡检终止（不代表探测恢复）"
            };
            PongAlarmUtils::close(&state.event_code, close_kind, remark).await?;
            if PongAlarmUtils::has_active_alert(&state.event_code).await? {
                // alarm 可能因并发版本冲突跳过结束但仍返回成功。确保持久化
                // pending，下一轮重新 close；不能清掉唯一收口依据或删除孤儿状态。
                if state.pending_close_kind.is_none() {
                    let mut active: StateActiveModel = state.clone().into_active_model();
                    active.pending_close_kind = Set(Some(kind));
                    active.pending_close_ms = Set(Some(now));
                    active.update(&tx).await?;
                    tx.commit().await?;
                } else {
                    tx.rollback().await?;
                }
                return Ok(());
            }

            let mut active: StateActiveModel = state.clone().into_active_model();
            active.alerted_status = Set(None);
            active.last_trigger_ms = Set(None);
            active.pending_close_kind = Set(None);
            active.pending_close_ms = Set(None);
            // 关闭代表上一异常轮次结束。清空计数/异常起点，重新启用后若仍失败，
            // 会被视为新故障轮次并生成新的 triggerMs，不会命中 alarm 旧事件幂等键。
            active.fail_count = Set(0);
            active.success_count = Set(0);
            active.breach_since_ms = Set(None);
            active.recovered_ms = Set(None);
            active.update(&tx).await?;

            if target.is_none() {
                StateEntity::delete_by_id(state.id).exec(&tx).await?;
                info!(
                    target_id = state.target_id,
                    "目标已删除且报警收口完成，清理孤儿状态"
                );
            }
            tx.commit().await?;
            return Ok(());
        }

        if stopped {
            if may_have_active_alert(&state) {
                // 兼容旧数据或非标准写入路径：没有待关闭标记的停用/删除目标，
                // 先补 Stopped 意图，下一轮在同一把锁内执行 close。
                let mut active: StateActiveModel = state.into_active_model();
                active.pending_close_kind = Set(Some(2));
                active.pending_close_ms = Set(Some(now));
                active.update(&tx).await?;
                tx.commit().await?;
            } else if target.is_none() {
                // 从未进入失败轮次，不存在需要收口的报警，才允许清理孤儿状态。
                StateEntity::delete_by_id(state.id).exec(&tx).await?;
                tx.commit().await?;
            } else {
                tx.commit().await?;
            }
            return Ok(());
        }
        let target = target.expect("stopped 已排除 None");

        if !status.is_failure() || state.fail_count < target.fail_threshold {
            tx.commit().await?;
            return Ok(());
        }
        // 同一异常状态已确认过则不重复 trigger；unhealthy ↔ error 允许更新一次。
        if state.alerted_status == Some(status.value()) {
            tx.commit().await?;
            return Ok(());
        }

        let trigger_ms = state
            .last_trigger_ms
            .or(state.breach_since_ms)
            .or(state.last_run_ms)
            .unwrap_or(now);
        let outcome = ProbeOutcome::new(
            status,
            u64::try_from(state.last_duration_ms.unwrap_or(0)).unwrap_or(0),
            state
                .last_metrics_json
                .as_deref()
                .and_then(|raw| {
                    serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(raw).ok()
                })
                .unwrap_or_default(),
            serde_json::Map::new(),
            state.last_error_kind.as_deref(),
            state.last_error_msg.clone(),
        );
        let group = match target.group_id {
            Some(group_id) => GroupEntity::find_by_id(group_id).one(&tx).await?,
            None => None,
        };
        let labels =
            PongAlarmUtils::labels_of(&target, group.as_ref(), status, Some(&outcome), None);
        let severity = TargetSeverity::from_i16(target.severity).unwrap_or(TargetSeverity::Severe);
        let level_id = PongAlarmUtils::level_id(severity);
        let silenced = target.silence_until_ms.is_some_and(|until| until > now);
        PongAlarmUtils::send(
            &target,
            status,
            u64::try_from(trigger_ms).unwrap_or(0),
            labels,
            level_id,
            silenced,
        )
        .await?;

        let mut active: StateActiveModel = state.into_active_model();
        active.alerted_status = Set(Some(status.value()));
        active.last_alert_ms = Set(Some(now));
        // 若 trigger 前已有停止意图，上面的 pending 分支会先处理；持有行锁期间
        // 不可能插入新的停止标记，因此这里不会覆盖其它字段。
        active.update(&tx).await?;
        tx.commit().await?;
        Ok(())
    }
}
