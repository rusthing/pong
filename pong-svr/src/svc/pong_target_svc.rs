//! # 拨测目标服务
//!
//! 写前统一完成协议、标签、周期、分组和秘密头校验。`enabled` 不允许通过普通
//! Add/Modify/Save 改变，只能走 [`PongTargetSvc::set_enabled`]；事件码创建后不可改。

use std::collections::{BTreeMap, BTreeSet};

use robotech::dao::DaoError;
use robotech::db::get_db_conn;
use robotech::macros::svc;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, IntoActiveModel, PaginatorTrait, QueryFilter, Set,
    TransactionTrait,
};

use crate::config::get_app_config;
use crate::dic::ProbeProtocol;
use crate::dto::{PongTargetAddDto, PongTargetModifyDto};
use crate::mo::pong_group::Entity as GroupEntity;
use crate::mo::pong_target::{
    ActiveModel as TargetActiveModel, Column as TargetColumn, Entity as TargetEntity,
};
use crate::probe::config::{HttpConfig, ProbeConfig, parse_tags};
use crate::utils::secret_utils;

/// 目标 CRUD。
#[svc(
    before_sync = Self::reject_sync_hook,
    before_add = Self::before_add_hook,
    before_modify = Self::before_modify_hook,
    before_del_by_id = Self::before_del_by_id_hook,
    before_del_by_query_dto = Self::before_del_by_query_hook,
    after_write = Self::after_write_hook
)]
#[allow(clippy::result_large_err)]
pub struct PongTargetSvc;

fn invalid(message: impl Into<String>) -> SvcError {
    let mut error = validator::ValidationError::new("invalid_pong_target");
    error.message = Some(std::borrow::Cow::Owned(message.into()));
    SvcError::Validation(error)
}

fn db_err(error: sea_orm::DbErr) -> SvcError {
    SvcError::Dao(DaoError::Db(error))
}

fn event_code_of(id: u64) -> String {
    format!("pong.target.{id}")
}

/// 停用/删除安排 Stopped 收口。
///
/// `alerted_status` 为空并不能证明 alarm 未受理：trigger 可能已经创建报警，
/// 但响应超时或进程在本地确认前崩溃。因此只要存在失败轮次/上报时间，也必须
/// 留下收口意图；最终由报警同步服务查询活跃报警并安全清理。
async fn mark_stopped<C: ConnectionTrait>(db: &C, id: u64, _reason: &str) -> Result<(), SvcError> {
    use crate::mo::pong_target_state::{Column as StateColumn, Entity as StateEntity};
    use sea_orm::Condition;

    let target_id = i64::try_from(id).unwrap_or(i64::MAX);
    // 只写 pending_close 两列。不能把读出的整行 ActiveModel 写回，否则可能
    // 覆盖报警同步刚刚提交的 alerted_status / last_trigger_ms。
    StateEntity::update_many()
        .col_expr(
            StateColumn::PendingCloseKind,
            sea_orm::sea_query::Expr::value(2i16),
        )
        .col_expr(
            StateColumn::PendingCloseMs,
            sea_orm::sea_query::Expr::value(
                i64::try_from(wheel_rs::time_utils::now_ms()).unwrap_or(i64::MAX),
            ),
        )
        // 已有 pending 可能绑定旧轮次；从 Recovered 升级为 Stopped 时不能改绑，
        // 否则旧 close 完成后会误清等待期间出现的新故障轮次。
        .col_expr(
            StateColumn::PendingCloseRound,
            sea_orm::sea_query::Expr::cust("coalesce(pending_close_round, failure_round)"),
        )
        .filter(StateColumn::TargetId.eq(target_id))
        // 已确认、已进入失败轮次或曾计算 triggerMs 的状态都可能已有活跃报警。
        // 从未失败的健康/未知目标不制造无意义的 close 待办。若 alarm sync 正
        // 持有该行锁，UPDATE 会等待提交并重新检查条件，避免 trigger/停用交错。
        .filter(
            Condition::any()
                .add(StateColumn::AlertedStatus.is_not_null())
                .add(StateColumn::FailCount.gt(0))
                .add(StateColumn::LastTriggerMs.is_not_null())
                .add(StateColumn::BreachSinceMs.is_not_null()),
        )
        .filter(
            Condition::any()
                .add(StateColumn::PendingCloseKind.is_null())
                .add(StateColumn::PendingCloseKind.ne(2)),
        )
        .exec(db)
        .await
        .map_err(db_err)?;
    Ok(())
}

fn normalize_code_name(code: &str, name: &str) -> Result<(String, String), SvcError> {
    let code = code.trim().to_string();
    let name = name.trim().to_string();
    if code.is_empty() || code.chars().count() > 50 {
        return Err(invalid("目标编码长度必须为 1..=50 字符"));
    }
    if name.is_empty() || name.chars().count() > 50 {
        return Err(invalid("目标名称长度必须为 1..=50 字符"));
    }
    Ok((code, name))
}

async fn ensure_group<C: ConnectionTrait>(
    group_id: Option<U64>,
    db: &C,
) -> Result<Option<U64>, SvcError> {
    let Some(group_id) = group_id else {
        return Ok(None);
    };
    if group_id.0 == 0 {
        return Ok(None);
    }
    let exists = GroupEntity::find_by_id(i64::try_from(group_id.0).unwrap_or(i64::MAX))
        .one(db)
        .await
        .map_err(db_err)?
        .is_some();
    if !exists {
        return Err(invalid(format!("目标分组 {} 不存在", group_id.0)));
    }
    Ok(Some(group_id))
}

async fn ensure_unique<C: ConnectionTrait>(
    code: &str,
    name: &str,
    except_id: Option<i64>,
    db: &C,
) -> Result<(), SvcError> {
    let code_exists = TargetEntity::find()
        .filter(TargetColumn::Code.eq(code))
        .filter(except_id.map_or_else(
            || TargetColumn::Id.is_not_null(),
            |id| TargetColumn::Id.ne(id),
        ))
        .count(db)
        .await
        .map_err(db_err)?;
    if code_exists > 0 {
        return Err(invalid(format!("目标编码 {code} 已存在")));
    }
    let name_exists = TargetEntity::find()
        .filter(TargetColumn::Name.eq(name))
        .filter(except_id.map_or_else(
            || TargetColumn::Id.is_not_null(),
            |id| TargetColumn::Id.ne(id),
        ))
        .count(db)
        .await
        .map_err(db_err)?;
    if name_exists > 0 {
        return Err(invalid(format!(
            "目标名称 {name} 已存在；名称同时是报警事件名称，必须全局唯一"
        )));
    }
    Ok(())
}

fn ensure_interval(interval_ms: u64) -> Result<(), SvcError> {
    let tick = get_app_config()
        .map(|config| config.pong.scan_tick_ms)
        .unwrap_or(crate::config::DEFAULT_SCAN_TICK_MS)
        .max(1);
    if interval_ms < tick || interval_ms > 86_400_000 || !interval_ms.is_multiple_of(tick) {
        return Err(invalid(format!(
            "探测周期必须是 {tick}ms 的整数倍，且位于 {tick}..=86400000ms"
        )));
    }
    Ok(())
}

fn ensure_thresholds(fail: i32, recover: i32) -> Result<(), SvcError> {
    if !(1..=60).contains(&fail) || !(1..=60).contains(&recover) {
        return Err(invalid("失败/恢复连续阈值必须在 1..=60 之间"));
    }
    Ok(())
}

fn parse_secret_map(raw: &str) -> Result<BTreeMap<String, String>, SvcError> {
    let map: BTreeMap<String, String> = serde_json::from_str(raw)
        .map_err(|e| invalid(format!("秘密请求头必须是 JSON 对象: {e}")))?;
    if map.len() > 50 {
        return Err(invalid("秘密请求头不能超过 50 个"));
    }
    for (name, value) in &map {
        if name.trim().is_empty()
            || name.len() > 100
            || value.len() > 8_000
            || value.contains(['\r', '\n'])
        {
            return Err(invalid(format!("秘密请求头 {name} 的名称或值不合法")));
        }
    }
    Ok(map)
}

fn required_secret_names(config: &ProbeConfig) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    if let ProbeConfig::Http(http) = config {
        let HttpConfig {
            headers,
            secret_headers,
            ..
        } = http.as_ref();
        names.extend(secret_headers.iter().cloned());
        for name in headers.keys() {
            if crate::probe::config::is_sensitive_header(name) {
                names.insert(name.clone());
            }
        }
    }
    names
}

fn secret_names_json(map: &BTreeMap<String, String>) -> Result<String, SvcError> {
    serde_json::to_string(&map.keys().collect::<Vec<_>>())
        .map_err(|e| invalid(format!("秘密头名称序列化失败: {e}")))
}

fn encrypt_secrets(map: &BTreeMap<String, String>) -> Result<Option<String>, SvcError> {
    if map.is_empty() {
        return Ok(None);
    }
    let raw = serde_json::to_string(map).map_err(|e| invalid(format!("秘密头序列化失败: {e}")))?;
    secret_utils::encrypt(&raw)
        .map(Some)
        .map_err(|e| invalid(format!("秘密请求头加密失败: {e}")))
}

fn decrypt_secrets(token: Option<&str>) -> Result<BTreeMap<String, String>, SvcError> {
    let Some(token) = token.filter(|value| !value.is_empty()) else {
        return Ok(BTreeMap::new());
    };
    let raw = secret_utils::decrypt(token)
        .map_err(|e| invalid(format!("读取已保存秘密请求头失败: {e}")))?;
    serde_json::from_str(&raw).map_err(|e| invalid(format!("已保存秘密请求头格式损坏: {e}")))
}

fn validate_secret_coverage(
    config: &ProbeConfig,
    secrets: &BTreeMap<String, String>,
) -> Result<(), SvcError> {
    let required = required_secret_names(config);
    let missing = required
        .iter()
        .filter(|name| !secrets.contains_key(*name))
        .cloned()
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        return Err(invalid(format!("缺少秘密请求头值: {}", missing.join(", "))));
    }
    Ok(())
}

#[allow(clippy::result_large_err)]
impl PongTargetSvc {
    /// Pong 目标只允许经过专用写前校验的新增/编辑，不接受外部版本同步直写。
    async fn reject_sync_hook<C: ConnectionTrait>(
        _dto: crate::dto::PongTargetSyncDto,
        _db: &C,
    ) -> Result<crate::dto::PongTargetSyncDto, SvcError> {
        Err(invalid(
            "拨测目标不支持 /sync；请使用新增、修改或专用启停接口",
        ))
    }

    async fn before_add_hook<C: ConnectionTrait>(
        mut dto: PongTargetAddDto,
        db: &C,
    ) -> Result<PongTargetAddDto, SvcError> {
        let id = dto.id.map(|value| value.0).unwrap_or(idworker::next_id()?);
        dto.id = Some(U64(id));
        dto.event_code = Some(event_code_of(id));

        let (code, name) = normalize_code_name(
            dto.code.as_deref().ok_or_else(|| invalid("缺少目标编码"))?,
            dto.name.as_deref().ok_or_else(|| invalid("缺少目标名称"))?,
        )?;
        ensure_unique(&code, &name, None, db).await?;
        dto.code = Some(code);
        dto.name = Some(name);
        dto.group_id = Some(ensure_group(dto.group_id.flatten(), db).await?);

        let protocol = dto.protocol.ok_or_else(|| invalid("缺少协议类型"))?;
        let raw_config = dto
            .config_json
            .as_deref()
            .ok_or_else(|| invalid("缺少协议配置"))?;
        let config = ProbeConfig::parse_and_normalize(protocol.value(), raw_config)
            .map_err(|e| invalid(format!("协议配置不合法: {e}")))?;
        dto.config_json = Some(config.to_json().map_err(|e| invalid(e.to_string()))?);
        dto.address = Some(config.display_address());

        let interval = dto.interval_ms.ok_or_else(|| invalid("缺少探测周期"))?.0;
        ensure_interval(interval)?;
        let fail = dto.fail_threshold.ok_or_else(|| invalid("缺少失败阈值"))?;
        let recover = dto
            .recover_threshold
            .ok_or_else(|| invalid("缺少恢复阈值"))?;
        ensure_thresholds(fail, recover)?;
        if let Some(tags) = dto.tags_json.clone().flatten() {
            parse_tags(Some(&tags)).map_err(|e| invalid(format!("标签不合法: {e}")))?;
        }

        let raw_secrets = dto
            .secret_json
            .clone()
            .flatten()
            .map(|secret| secret.into_inner())
            .unwrap_or_default();
        let secrets = if raw_secrets.trim().is_empty() {
            BTreeMap::new()
        } else {
            parse_secret_map(&raw_secrets)?
        };
        validate_secret_coverage(&config, &secrets)?;
        dto.secret_json = Some(encrypt_secrets(&secrets)?.map(Into::into));
        dto.secret_names_json = Some(Some(secret_names_json(&secrets)?));
        // 新建也使用数据库默认值 true；不接受客户端状态。
        dto.enabled = None;
        Ok(dto)
    }

    async fn before_modify_hook<C: ConnectionTrait>(
        mut dto: PongTargetModifyDto,
        db: &C,
    ) -> Result<PongTargetModifyDto, SvcError> {
        let id = dto.id.ok_or_else(|| invalid("缺少目标 ID"))?;
        let target_id = i64::try_from(id.0).unwrap_or(i64::MAX);
        let old = TargetEntity::find_by_id(target_id)
            .one(db)
            .await
            .map_err(db_err)?
            .ok_or_else(|| SvcError::NotFound(format!("目标 {target_id} 不存在")))?;

        if dto.event_code.is_some() {
            return Err(invalid("报警事件码不可修改"));
        }
        dto.event_code = None;
        dto.enabled = None;

        if let Some(code) = dto.code.as_deref()
            && code.trim().is_empty()
        {
            return Err(invalid("目标编码不能为空"));
        }
        if let Some(name) = dto.name.as_deref()
            && name.trim().is_empty()
        {
            return Err(invalid("目标名称不能为空"));
        }
        let code = dto
            .code
            .as_deref()
            .map(str::trim)
            .unwrap_or(&old.code)
            .to_string();
        let name = dto
            .name
            .as_deref()
            .map(str::trim)
            .unwrap_or(&old.name)
            .to_string();
        let (code, name) = normalize_code_name(&code, &name)?;
        ensure_unique(&code, &name, Some(target_id), db).await?;
        dto.code = Some(code);
        dto.name = Some(name);

        if dto.group_id.is_some() {
            dto.group_id = Some(ensure_group(dto.group_id.flatten(), db).await?);
        }
        if let Some(interval) = dto.interval_ms {
            ensure_interval(interval.0)?;
        }
        if dto.fail_threshold.is_some() || dto.recover_threshold.is_some() {
            ensure_thresholds(
                dto.fail_threshold.unwrap_or(old.fail_threshold),
                dto.recover_threshold.unwrap_or(old.recover_threshold),
            )?;
        }
        if let Some(Some(tags)) = dto.tags_json.clone() {
            parse_tags(Some(&tags)).map_err(|e| invalid(format!("标签不合法: {e}")))?;
        }

        let protocol = dto
            .protocol
            .unwrap_or_else(|| ProbeProtocol::from_i16(old.protocol).unwrap_or(ProbeProtocol::Tcp));
        if dto.protocol.is_some() && dto.config_json.is_none() && protocol.value() != old.protocol {
            return Err(invalid("修改协议时必须同时提交新的协议配置"));
        }
        let config = if let Some(raw) = dto.config_json.as_deref() {
            let parsed = ProbeConfig::parse_and_normalize(protocol.value(), raw)
                .map_err(|e| invalid(format!("协议配置不合法: {e}")))?;
            dto.config_json = Some(parsed.to_json().map_err(|e| invalid(e.to_string()))?);
            dto.address = Some(parsed.display_address());
            Some(parsed)
        } else {
            None
        };

        // 未提交 secret_json：保持原密文，不进入 UPDATE SET。
        // Some(None) / Some(Some(""))：显式清除；Some(Some(raw))：整体替换。
        match dto.secret_json.clone() {
            None => {
                dto.secret_json = None;
                dto.secret_names_json = None;
                if let Some(config) = &config {
                    let existing = decrypt_secrets(old.secret_json.as_deref())?;
                    validate_secret_coverage(config, &existing)?;
                }
            }
            Some(None) => {
                if let Some(config) = &config {
                    validate_secret_coverage(config, &BTreeMap::new())?;
                }
                dto.secret_json = Some(None);
                dto.secret_names_json = Some(Some("[]".to_string()));
            }
            Some(Some(raw)) if raw.as_str().trim().is_empty() => {
                if let Some(config) = &config {
                    validate_secret_coverage(config, &BTreeMap::new())?;
                }
                dto.secret_json = Some(None);
                dto.secret_names_json = Some(Some("[]".to_string()));
            }
            Some(Some(raw)) => {
                let secrets = parse_secret_map(raw.as_str())?;
                let effective_config = match &config {
                    Some(config) => config,
                    None => &ProbeConfig::parse_and_normalize(old.protocol, &old.config_json)
                        .map_err(|e| invalid(format!("旧协议配置无法解析: {e}")))?,
                };
                validate_secret_coverage(effective_config, &secrets)?;
                dto.secret_json = Some(encrypt_secrets(&secrets)?.map(Into::into));
                dto.secret_names_json = Some(Some(secret_names_json(&secrets)?));
            }
        }
        Ok(dto)
    }

    /// 事务提交后幂等补齐/纠正策略；alarm 故障不回滚已保存的目标。
    async fn after_write_hook() {
        let Ok(config) = get_app_config() else {
            return;
        };
        if !config.api.contains_key("alarm") {
            return;
        }
        if let Err(error) = crate::utils::PongAlarmUtils::setup(&config.pong.alarm).await {
            tracing::warn!("目标写后同步报警策略失败，下次启动/写入会重试: {error:#}");
        }
    }

    /// 删除配置前保留状态行，只标记 Stopped；报警同步成功后才允许清理。
    async fn before_del_by_id_hook<C: ConnectionTrait>(id: U64, db: &C) -> Result<U64, SvcError> {
        mark_stopped(db, id.0, "目标已删除，巡检终止").await?;
        Ok(id)
    }

    /// 条件批量删除先取出命中的目标，逐个保留收口状态。
    async fn before_del_by_query_hook<C: ConnectionTrait>(
        dto: crate::dto::PongTargetQueryDto,
        db: &C,
    ) -> Result<crate::dto::PongTargetQueryDto, SvcError> {
        let rows = Self::list_by_query_dto(dto.clone(), Some(db))
            .await?
            .extra
            .unwrap_or_default();
        for row in rows {
            mark_stopped(db, row.id.0, "目标已删除，巡检终止").await?;
        }
        Ok(dto)
    }

    /// 行内启用/禁用；不经过编辑 DTO，避免旧表单值覆盖。
    pub async fn set_enabled(
        id: u64,
        enabled: bool,
        operator: u64,
    ) -> Result<Ro<PongTargetVo>, SvcError> {
        let db = get_db_conn()?;
        Self::set_enabled_with_db(db.as_ref(), id, enabled, operator).await
    }

    /// 可注入数据库的启停实现，供 PostgreSQL 集成测试复用真实事务逻辑。
    #[doc(hidden)]
    pub async fn set_enabled_with_db(
        db: &sea_orm::DatabaseConnection,
        id: u64,
        enabled: bool,
        operator: u64,
    ) -> Result<Ro<PongTargetVo>, SvcError> {
        // enabled 与 Stopped 意图同事务，避免目标仍启用却留下独立提交的收口标记。
        let tx = db.begin().await.map_err(db_err)?;
        let target_id = i64::try_from(id).unwrap_or(i64::MAX);
        let old = TargetEntity::find_by_id(target_id)
            .one(&tx)
            .await
            .map_err(db_err)?
            .ok_or_else(|| SvcError::NotFound(format!("目标 {id} 不存在")))?;
        if !enabled {
            mark_stopped(&tx, id, "目标已停用，巡检终止").await?;
        } else if !old.enabled {
            // 重新启用前，旧轮次若可能已上报，仍需先完成旧 close。随后重置
            // 连续计数和业务时间，让启用后的首次失败开启独立的新故障轮次；
            // pending 及其 pending_close_round 不受重置影响。
            mark_stopped(&tx, id, "重新启用前收口旧巡检轮次").await?;
            use crate::mo::pong_target_state::{Column as StateColumn, Entity as StateEntity};
            StateEntity::update_many()
                .col_expr(StateColumn::FailCount, sea_orm::sea_query::Expr::value(0))
                .col_expr(
                    StateColumn::SuccessCount,
                    sea_orm::sea_query::Expr::value(0),
                )
                .col_expr(
                    StateColumn::BreachSinceMs,
                    sea_orm::sea_query::Expr::value(None::<i64>),
                )
                .col_expr(
                    StateColumn::LastTriggerMs,
                    sea_orm::sea_query::Expr::value(None::<i64>),
                )
                .col_expr(
                    StateColumn::RecoveredMs,
                    sea_orm::sea_query::Expr::value(None::<i64>),
                )
                .filter(StateColumn::TargetId.eq(target_id))
                .exec(&tx)
                .await
                .map_err(db_err)?;
        }
        let mut active: TargetActiveModel = old.into_active_model();
        active.enabled = Set(enabled);
        active.updater_id = Set(i64::try_from(operator).unwrap_or(0));
        active.update_ms = Set(chrono::Utc::now().timestamp_millis());
        let model = active.update(&tx).await.map_err(db_err)?;
        tx.commit().await.map_err(db_err)?;
        Ok(
            Ro::success(if enabled { "已启用" } else { "已停用" }.to_string())
                .extra(Some(model.into())),
        )
    }
}
