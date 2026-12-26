//! # 网络拨测报警接入
//!
//! 每个拨测目标对应一条 alarm 事件策略和一个稳定事件码。上报标签中的
//! `targetId` 是指纹来源；恢复与停用只能由拨测服务显式关闭，不能依赖
//! alarm 的合并窗口自动恢复。

use alarm_api::dic::AlarmCloseKind;
use alarm_api::dto::{
    AlarmAlertCloseDto, AlarmAlertLevelQueryDto, AlarmEventGroupAddDto,
    AlarmEventGroupModifyDto, AlarmEventGroupQueryDto, AlarmEventPolicyAddDto,
    AlarmEventPolicyAddWithRulesDto, AlarmEventPolicyModifyDto, AlarmEventPolicyQueryDto,
    AlarmEventSourceAddDto, AlarmEventSourceQueryDto, AlarmEventTriggerDto,
    AlarmMessageQueueQueryDto, AlarmPolicyLevelRuleOverrideDto,
};
use alarm_api::vo::{AlarmAlertLevelVo, AlarmEventGroupVo, AlarmEventPolicyVo};
use alarm_api_client::{
    AlarmAlertLevelApiClient, AlarmEventGroupApiClient, AlarmEventPolicyApiClient,
    AlarmEventSourceApiClient, AlarmMessageQueueApiClient, get_alarm_api_client,
};
use robotech::api::{RO_CODE_WARNING_DUPLICATE_KEY, Ro, U64};
use robotech::cst::user_id_cst::SYS_OPERATOR_USER_ID;
use robotech::db::get_db_conn;
use robotech::micro_svc::FeignApiClient;
use sea_orm::{EntityTrait, QueryOrder};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fmt::{Debug, Display};
use std::sync::{OnceLock, PoisonError, RwLock};
use tracing::{info, warn};
use wheel_rs::time_utils::now_ms;

use crate::config::get_app_config;
use crate::dic::{ProbeProtocol, ProbeStatus, TargetSeverity};
use crate::mo::pong_group::{Column as GroupColumn, Entity as GroupEntity, Model as GroupModel};
use crate::mo::pong_target::{
    Column as TargetColumn, Entity as TargetEntity, Model as TargetModel,
};
use crate::probe::outcome::ProbeOutcome;

/// 报警来源与策略默认参数。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct PongAlarmConfig {
    /// 事件来源编码。
    #[serde(default = "default_source_code")]
    pub event_source_code: String,
    /// 事件来源名称。
    #[serde(default = "default_source_name")]
    pub event_source_name: String,
    /// 来源备注。
    #[serde(default = "default_source_remark")]
    pub event_source_remark: Option<String>,
    /// 合并窗口。
    #[serde(default = "default_merge_window")]
    pub merge_window_ms: u64,
    /// 重复提醒间隔。
    #[serde(default = "default_repeat_interval")]
    pub repeat_interval_ms: u64,
}

impl Default for PongAlarmConfig {
    fn default() -> Self {
        Self {
            event_source_code: default_source_code(),
            event_source_name: default_source_name(),
            event_source_remark: default_source_remark(),
            merge_window_ms: default_merge_window(),
            repeat_interval_ms: default_repeat_interval(),
        }
    }
}

fn default_source_code() -> String {
    "pong".to_string()
}

fn default_source_name() -> String {
    "网络拨测".to_string()
}

fn default_source_remark() -> Option<String> {
    Some("网络拨测目标".to_string())
}

fn default_merge_window() -> u64 {
    90_000
}

fn default_repeat_interval() -> u64 {
    600_000
}

/// 严重程度 → alarm 级别 ID；`setup` 成功解析后缓存。
static LEVEL_IDS: OnceLock<RwLock<HashMap<TargetSeverity, u64>>> = OnceLock::new();

/// alarm 聚合客户端尚未挂载分组字段，使用同一份 `[api.alarm]` 配置独立构造。
static EVENT_GROUP_CLIENT: arc_swap::ArcSwapOption<AlarmEventGroupApiClient> =
    arc_swap::ArcSwapOption::const_empty();

/// 同一进程内串行化分组对账，避免并发写接口同时新增同一稳定编码。
static EVENT_GROUP_SYNC_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// 拨测报警工具。
pub struct PongAlarmUtils;

impl PongAlarmUtils {
    /// 登记事件来源、四档级别路由以及全部目标的事件策略。
    ///
    /// 新策略写入模板、合并窗口、重复提醒、启用状态和所属分组；已存在策略只同步
    /// 名称、分组、`auto_recover=false` 与 `hold_ms=None`，不覆盖运营维护的其他配置。
    pub async fn setup(config: &PongAlarmConfig) -> anyhow::Result<()> {
        let client = get_alarm_api_client().map_err(|error| {
            anyhow::anyhow!("alarm client 未初始化，无法登记拨测报警: {error:?}")
        })?;
        init_event_group_client().await?;
        let event_source_id = register_event_source(&client.event_source, config).await?;
        let event_group_ids = sync_event_groups_for_source(event_source_id).await?;

        let mut level_ids = HashMap::with_capacity(TargetSeverity::ALL.len());
        let mut level_rules = Vec::with_capacity(TargetSeverity::ALL.len());
        let mut level_group_id = None;
        for severity in TargetSeverity::ALL {
            let level = query_alert_level(&client.alert_level, severity.alarm_level_code())
                .await?
                .ok_or_else(|| {
                    anyhow::anyhow!(
                        "alarm 缺少共享级别 `{}`（应使用 alarm init-data 中的 default_* 级别）",
                        severity.alarm_level_code()
                    )
                })?;
            match level_group_id {
                None => level_group_id = Some(level.alert_level_group_id.0),
                Some(group_id) if group_id == level.alert_level_group_id.0 => {}
                Some(group_id) => anyhow::bail!(
                    "四档拨测级别映射到了不同的 alarm 级别分组（{group_id} / {}），无法注册级别规则",
                    level.alert_level_group_id.0
                ),
            }

            let queue_code = format!("msg.publish.alarm.{}", level.value);
            let queue_id = query_message_queue(&client.message_queue, &queue_code)
                .await?
                .ok_or_else(|| anyhow::anyhow!("alarm 缺少消息队列 `{queue_code}`"))?;
            level_ids.insert(severity, level.id.0);
            level_rules.push(AlarmPolicyLevelRuleOverrideDto {
                level_id: level.id.0,
                message_queue_id: queue_id,
            });
        }
        let level_group_id =
            level_group_id.ok_or_else(|| anyhow::anyhow!("未能解析任何拨测报警级别"))?;
        cache_level_ids(level_ids);

        let db = get_db_conn()?;
        let targets = TargetEntity::find()
            .order_by_asc(TargetColumn::Id)
            .all(db.as_ref())
            .await?;
        for target in &targets {
            let event_group_id = match target.group_id {
                Some(group_id) => Some(event_group_ids.get(&group_id).copied().ok_or_else(|| {
                    anyhow::anyhow!("目标 {} 的分组 {group_id} 未映射到 alarm 事件分组", target.code)
                })?),
                None => None,
            };
            let spec = PolicySpec {
                event_code: Self::event_code_of(target.id),
                name: target.name.clone(),
                remark: Some(format!("网络拨测目标：{}", truncate(&target.code, 40))),
                group_id: event_group_id,
            };
            register_event_policy(
                &client.event_policy,
                spec,
                config,
                event_source_id,
                level_group_id,
                level_rules.clone(),
            )
            .await?;
        }

        info!(
            source = %config.event_source_code,
            targets = targets.len(),
            "网络拨测报警事件登记完成"
        );
        Ok(())
    }

    /// 轻量同步分组目录，供分组新增、改名、移动和删除后的写后钩子调用。
    pub async fn sync_event_groups(config: &PongAlarmConfig) -> anyhow::Result<()> {
        let client = get_alarm_api_client().map_err(|error| {
            anyhow::anyhow!("alarm client 未初始化，无法同步拨测分组: {error:?}")
        })?;
        init_event_group_client().await?;
        let event_source_id = register_event_source(&client.event_source, config).await?;
        sync_event_groups_for_source(event_source_id).await?;
        Ok(())
    }

    /// 直接对给定分组执行目录对账，供 HTTP 契约测试使用。
    #[doc(hidden)]
    pub async fn sync_event_group_rows_for_test(
        client: &AlarmEventGroupApiClient,
        event_source_id: u64,
        groups: &[GroupModel],
    ) -> anyhow::Result<HashMap<i64, u64>> {
        sync_event_group_rows(client, event_source_id, groups).await
    }

    /// 目标 ID 对应的稳定报警事件码。
    pub fn event_code_of(target_id: impl Display) -> String {
        format!("pong.target.{target_id}")
    }

    /// 生成报警模板与指纹所需标签。
    ///
    /// 只从 `config_json` 的白名单标量字段提取目标地址，绝不读取或展开请求头、
    /// `secret_json`、秘密头名称等字段。没有测量值时对应标签为空字符串，避免把
    /// “未测量”误报成 0。
    pub fn labels_of(
        target: &TargetModel,
        group: Option<&crate::mo::pong_group::Model>,
        status: ProbeStatus,
        outcome: Option<&ProbeOutcome>,
        error: Option<&str>,
    ) -> HashMap<String, String> {
        let severity = TargetSeverity::from_i16(target.severity).unwrap_or(TargetSeverity::Severe);
        let protocol = ProbeProtocol::from_i16(target.protocol)
            .map(|value| value.to_string())
            .unwrap_or_default();
        let error_kind = outcome
            .and_then(|value| value.error_kind.as_deref())
            .unwrap_or_default();
        let error_msg = error
            .or_else(|| outcome.and_then(|value| value.error_msg.as_deref()))
            .unwrap_or_default();
        let duration_ms = outcome
            .map(|value| value.duration_ms.to_string())
            .unwrap_or_default();
        let loss_percent = outcome
            .and_then(|value| value.metrics.get("lossPercent"))
            .and_then(scalar_label)
            .unwrap_or_default();

        HashMap::from([
            ("targetId".to_string(), target.id.to_string()),
            ("targetCode".to_string(), target.code.clone()),
            ("targetName".to_string(), target.name.clone()),
            (
                "groupId".to_string(),
                group.map(|item| item.id.to_string()).unwrap_or_default(),
            ),
            (
                "groupCode".to_string(),
                group.map(|item| item.code.clone()).unwrap_or_default(),
            ),
            (
                "groupName".to_string(),
                group.map(|item| item.name.clone()).unwrap_or_default(),
            ),
            ("protocol".to_string(), protocol),
            (
                "target".to_string(),
                target_from_config(&target.config_json),
            ),
            ("severity".to_string(), severity.code().to_string()),
            ("severityName".to_string(), severity.name_cn().to_string()),
            ("status".to_string(), status.to_string()),
            ("statusName".to_string(), status.name_cn().to_string()),
            ("errorKind".to_string(), truncate(error_kind, 200)),
            ("errorMsg".to_string(), truncate(error_msg, 500)),
            ("durationMs".to_string(), duration_ms),
            ("lossPercent".to_string(), loss_percent),
        ])
    }

    /// 上报一次报警事件。
    ///
    /// `trigger_ms` 必须由调用方在同一异常轮次内保持不变；网络错误和 alarm
    /// 返回的 Warn/拒绝均为 `Err`，调用方不得据此推进报警确认标记。
    pub async fn send(
        target: &TargetModel,
        status: ProbeStatus,
        trigger_ms: u64,
        labels: HashMap<String, String>,
        level_id: Option<u64>,
        silenced: bool,
    ) -> anyhow::Result<()> {
        let client = get_alarm_api_client().map_err(|error| {
            anyhow::anyhow!("alarm client 未初始化，无法上报拨测报警: {error:?}")
        })?;
        let event_code = Self::event_code_of(target.id);
        let dto = AlarmEventTriggerDto {
            event_code: event_code.clone(),
            // 使用位模式转换，保持 i64 主键与 u64 业务 ID 的双射。
            business_id: target.id as u64,
            trigger_ms,
            labels,
            annotations: HashMap::new(),
            title: None,
            content: None,
            alert_level_id: level_id,
            notify: Some(true),
            silent: Some(silenced),
            ..Default::default()
        };

        let ro = client
            .alert
            .trigger(&dto, SYS_OPERATOR_USER_ID)
            .await
            .map_err(|error| anyhow::anyhow!("上报拨测报警 {event_code} 失败: {error:?}"))?;
        if !ro.is_ok() {
            anyhow::bail!("alarm 拒绝拨测报警 {event_code}: {ro:?}");
        }
        info!(
            target_id = target.id,
            status = %status,
            trigger_ms,
            silenced,
            "网络拨测报警已上报"
        );
        Ok(())
    }

    /// 按事件码关闭该目标的全部活跃报警。
    ///
    /// 不传指纹是因为 alarm 存储的是哈希后的指纹；按单目标事件码收口足够精确。
    pub async fn close(event_code: &str, kind: AlarmCloseKind, remark: &str) -> anyhow::Result<()> {
        let client = get_alarm_api_client().map_err(|error| {
            anyhow::anyhow!("alarm client 未初始化，无法关闭拨测报警: {error:?}")
        })?;
        let kind_name = kind.name_cn();
        let dto = AlarmAlertCloseDto {
            event_code: event_code.to_string(),
            finger_print: None,
            close_kind: kind,
            close_ms: now_ms(),
            remark: Some(remark.to_string()),
            region_id: None,
        };
        let ro = client
            .alert
            .close(&dto, SYS_OPERATOR_USER_ID)
            .await
            .map_err(|error| anyhow::anyhow!("关闭拨测报警 {event_code} 失败: {error:?}"))?;
        if !ro.is_ok() {
            anyhow::bail!("alarm 拒绝关闭拨测报警 {event_code}: {ro:?}");
        }
        info!(event_code, kind = kind_name, remark, "网络拨测报警已结束");
        Ok(())
    }

    /// close 成功码不等于所有活跃报警都已结束：alarm 在乐观锁竞争跳过更新时
    /// 仍可能返回成功。清理本地状态前按 eventCode 复查活跃状态。
    pub async fn has_active_alert(event_code: &str) -> anyhow::Result<bool> {
        use alarm_api::dic::AlertStatus;
        use alarm_api::dto::AlarmAlertQueryDto;

        let client = get_alarm_api_client()
            .map_err(|error| anyhow::anyhow!("alarm client 未初始化: {error:?}"))?;
        for status in [
            AlertStatus::Temporary,
            AlertStatus::InProgress,
            AlertStatus::Confirmed,
        ] {
            let ro = client
                .alert
                .list_by_query_dto(
                    &AlarmAlertQueryDto {
                        event_code: Some(event_code.to_string()),
                        alert_status: Some(status),
                        ..Default::default()
                    },
                    SYS_OPERATOR_USER_ID,
                )
                .await
                .map_err(|error| {
                    anyhow::anyhow!("查询拨测事件 {event_code} 的活跃报警失败: {error:?}")
                })?;
            check_ro(&format!("查询拨测事件 {event_code} 活跃报警被拒绝"), &ro)?;
            if ro.extra.is_some_and(|items| !items.is_empty()) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 读取 `setup` 缓存的 alarm 级别 ID；未初始化或未 setup 时返回 `None`。
    pub fn level_id(severity: TargetSeverity) -> Option<u64> {
        let cache = LEVEL_IDS.get()?;
        let levels = cache.read().unwrap_or_else(PoisonError::into_inner);
        levels.get(&severity).copied()
    }
}

fn cache_level_ids(ids: HashMap<TargetSeverity, u64>) {
    let cache = LEVEL_IDS.get_or_init(|| RwLock::new(HashMap::new()));
    let mut levels = cache.write().unwrap_or_else(PoisonError::into_inner);
    *levels = ids;
}

/// 只从非敏感配置的固定键中提取展示目标。
fn target_from_config(raw: &str) -> String {
    let Ok(Value::Object(config)) = serde_json::from_str(raw) else {
        return String::new();
    };
    for key in ["host", "url", "name", "address", "target"] {
        if let Some(value) = config
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            return value.to_string();
        }
    }
    String::new()
}

/// 指标只接受标量，禁止把整个 JSON 对象展开成报警标签。
fn scalar_label(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        Value::Bool(value) => Some(value.to_string()),
        _ => None,
    }
}

/// 按字符截断，避免错误摘要或备注把报警载荷撑大。
fn truncate(raw: &str, max_chars: usize) -> String {
    if raw.chars().count() <= max_chars {
        return raw.to_string();
    }
    let mut result: String = raw.chars().take(max_chars).collect();
    result.push('…');
    result
}

struct PolicySpec {
    event_code: String,
    name: String,
    remark: Option<String>,
    group_id: Option<u64>,
}

async fn init_event_group_client() -> anyhow::Result<()> {
    if EVENT_GROUP_CLIENT.load_full().is_some() {
        return Ok(());
    }
    let api_config = get_app_config()
        .ok()
        .and_then(|app| app.api.get("alarm").cloned())
        .ok_or_else(|| anyhow::anyhow!("缺少 [api.alarm] 配置，无法初始化分组客户端"))?;
    let client = AlarmEventGroupApiClient::new(FeignApiClient::new(api_config).await);
    EVENT_GROUP_CLIENT.store(Some(std::sync::Arc::new(client)));
    Ok(())
}

fn check_ro<T: Debug>(action: &str, ro: &Ro<T>) -> anyhow::Result<()> {
    if ro.is_ok() {
        Ok(())
    } else {
        Err(anyhow::anyhow!("{action}: {ro:?}"))
    }
}

/// 对账 Pong 分组与同一事件来源下的 alarm 事件分组，返回本地分组 ID → alarm 事件分组 ID。
async fn sync_event_groups_for_source(event_source_id: u64) -> anyhow::Result<HashMap<i64, u64>> {
    let client = EVENT_GROUP_CLIENT
        .load_full()
        .ok_or_else(|| anyhow::anyhow!("alarm 事件分组客户端尚未初始化"))?;
    let _guard = EVENT_GROUP_SYNC_LOCK.lock().await;
    let db = get_db_conn()?;
    let groups = GroupEntity::find()
        .order_by_asc(GroupColumn::TreeCode)
        .all(db.as_ref())
        .await?;
    sync_event_group_rows(&client, event_source_id, &groups).await
}

async fn sync_event_group_rows(
    client: &AlarmEventGroupApiClient,
    event_source_id: u64,
    groups: &[GroupModel],
) -> anyhow::Result<HashMap<i64, u64>> {
    let local_by_tree: HashMap<&str, &GroupModel> = groups
        .iter()
        .map(|group| (group.tree_code.as_str(), group))
        .collect();

    let query = AlarmEventGroupQueryDto {
        event_source_id: Some(U64(event_source_id)),
        ..Default::default()
    };
    let remote = client
        .list_by_query_dto(&query, SYS_OPERATOR_USER_ID)
        .await
        .map_err(|error| anyhow::anyhow!("查询 alarm 事件分组失败: {error:?}"))?;
    check_ro("查询 alarm 事件分组被拒绝", &remote)?;
    let remote = remote.extra.unwrap_or_default();
    let remote_parent_by_code = remote_parent_codes(&remote);
    let mut remote_by_code: HashMap<String, AlarmEventGroupVo> = remote
        .into_iter()
        .map(|event_group| (event_group.code.clone(), event_group))
        .collect();
    let mut id_by_group = HashMap::with_capacity(groups.len());

    for group in groups {
        let parent_code = parent_tree_code(&group.tree_code)
            .and_then(|parent_tree| local_by_tree.get(parent_tree))
            .map(|parent| parent.code.clone());
        let group_id = if let Some(existing) = remote_by_code.get(&group.code) {
            sync_one_event_group(
                client,
                existing,
                &group.name,
                group.remark.as_deref(),
                parent_code.as_deref(),
                remote_parent_by_code
                    .get(&group.code)
                    .and_then(|parent| parent.as_deref()),
            )
            .await?;
            existing.id.0
        } else {
            add_event_group(
                client,
                event_source_id,
                &group.code,
                &group.name,
                group.remark.as_deref(),
                parent_code.as_deref(),
            )
            .await?
        };

        if let Some(existing) = remote_by_code.get_mut(&group.code) {
            existing.name = group.name.clone();
            existing.remark = group.remark.clone();
            existing.archived = false;
        }
        id_by_group.insert(group.id, group_id);
    }

    // 本地删除的分组只在 alarm 归档，保留策略和历史引用。只处理 Pong 稳定编码，
    // 避免误归档同一来源中人工创建或其它用途的分组。
    for event_group in remote_by_code.values() {
        if event_group.external
            && event_group.code.starts_with("pong-group-")
            && !groups.iter().any(|group| group.code == event_group.code)
        {
            archive_event_group(client, event_group).await?;
        }
    }

    info!(
        source = event_source_id,
        groups = groups.len(),
        "拨测分组已对账到 alarm 事件分组"
    );
    Ok(id_by_group)
}

/// 路径枚举每层固定 3 位；根分组没有父编码。
fn parent_tree_code(tree_code: &str) -> Option<&str> {
    (tree_code.len() > 3).then(|| &tree_code[..tree_code.len() - 3])
}

/// 分组列表不带 parentCode，用来源内 treeCode 反推稳定父编码。
fn remote_parent_codes(rows: &[AlarmEventGroupVo]) -> HashMap<String, Option<String>> {
    let code_by_tree: HashMap<&str, &str> = rows
        .iter()
        .map(|event_group| (event_group.tree_code.as_str(), event_group.code.as_str()))
        .collect();
    rows.iter()
        .map(|event_group| {
            let parent = parent_tree_code(&event_group.tree_code)
                .and_then(|parent_tree| code_by_tree.get(parent_tree))
                .map(|code| (*code).to_string());
            (event_group.code.clone(), parent)
        })
        .collect()
}

async fn add_event_group(
    client: &AlarmEventGroupApiClient,
    event_source_id: u64,
    code: &str,
    name: &str,
    remark: Option<&str>,
    parent_code: Option<&str>,
) -> anyhow::Result<u64> {
    let dto = AlarmEventGroupAddDto {
        event_source_id: Some(U64(event_source_id)),
        code: Some(code.to_string()),
        name: Some(name.to_string()),
        remark: Some(remark.map(str::to_string)),
        parent_code: Some(parent_code.map(str::to_string)),
        external: Some(true),
        archived: Some(false),
        _current_user_id: U64(SYS_OPERATOR_USER_ID),
        ..Default::default()
    };
    match client.add(&dto).await {
        Ok(ro) if ro.is_ok() => ro
            .extra
            .map(|event_group| event_group.id.0)
            .ok_or_else(|| anyhow::anyhow!("新增 alarm 事件分组 {code} 未返回记录")),
        Ok(ro) if ro.is_warn_code(RO_CODE_WARNING_DUPLICATE_KEY) => {
            let query = AlarmEventGroupQueryDto {
                event_source_id: Some(U64(event_source_id)),
                code: Some(code.to_string()),
                ..Default::default()
            };
            let existing = client
                .get_by_query_dto(&query, SYS_OPERATOR_USER_ID)
                .await
                .map_err(|error| anyhow::anyhow!("复查 alarm 事件分组 {code} 失败: {error:?}"))?
                .extra
                .ok_or_else(|| anyhow::anyhow!("alarm 事件分组 {code} 唯一键冲突但查询不到"))?;
            Ok(existing.id.0)
        }
        Ok(ro) => anyhow::bail!("新增 alarm 事件分组 {code} 失败: {ro:?}"),
        Err(error) => anyhow::bail!("新增 alarm 事件分组 {code} 失败: {error:?}"),
    }
}

/// 只修改 Pong 拥有的名称、备注、父级、external 和归档状态。
async fn sync_one_event_group(
    client: &AlarmEventGroupApiClient,
    existing: &AlarmEventGroupVo,
    name: &str,
    remark: Option<&str>,
    parent_code: Option<&str>,
    old_parent_code: Option<&str>,
) -> anyhow::Result<()> {
    let parent_changed = parent_code != old_parent_code;
    let modify = AlarmEventGroupModifyDto {
        id: Some(U64(existing.id.0)),
        name: (existing.name != name).then(|| name.to_string()),
        remark: (existing.remark.as_deref() != remark).then(|| remark.map(str::to_string)),
        parent_code: parent_changed.then(|| parent_code.map(str::to_string)),
        external: (!existing.external).then_some(true),
        archived: existing.archived.then_some(false),
        _current_user_id: U64(SYS_OPERATOR_USER_ID),
        ..Default::default()
    };
    if modify.name.is_none()
        && modify.remark.is_none()
        && modify.parent_code.is_none()
        && modify.external.is_none()
        && modify.archived.is_none()
    {
        return Ok(());
    }
    match client.modify(&modify).await {
        Ok(ro) if ro.is_ok() => Ok(()),
        Ok(ro) => anyhow::bail!("修改 alarm 事件分组 {} 失败: {ro:?}", existing.code),
        Err(error) => anyhow::bail!("修改 alarm 事件分组 {} 失败: {error:?}", existing.code),
    }
}

async fn archive_event_group(
    client: &AlarmEventGroupApiClient,
    event_group: &AlarmEventGroupVo,
) -> anyhow::Result<()> {
    if event_group.archived {
        return Ok(());
    }
    let modify = AlarmEventGroupModifyDto {
        id: Some(U64(event_group.id.0)),
        archived: Some(true),
        _current_user_id: U64(SYS_OPERATOR_USER_ID),
        ..Default::default()
    };
    match client.modify(&modify).await {
        Ok(ro) if ro.is_ok() => {
            info!(event_group = %event_group.code, "alarm 遗留拨测事件分组已归档");
            Ok(())
        }
        Ok(ro) => anyhow::bail!("归档 alarm 事件分组 {} 失败: {ro:?}", event_group.code),
        Err(error) => anyhow::bail!("归档 alarm 事件分组 {} 失败: {error:?}", event_group.code),
    }
}

async fn register_event_source(
    api_client: &AlarmEventSourceApiClient,
    config: &PongAlarmConfig,
) -> anyhow::Result<u64> {
    if let Some(id) = find_event_source(
        api_client,
        &config.event_source_code,
        &config.event_source_name,
    )
    .await?
    {
        return Ok(id);
    }

    let dto = AlarmEventSourceAddDto {
        code: Some(config.event_source_code.clone()),
        name: Some(config.event_source_name.clone()),
        remark: Some(config.event_source_remark.clone()),
        _current_user_id: U64(SYS_OPERATOR_USER_ID),
        ..Default::default()
    };
    match api_client.add(&dto).await {
        Ok(ro) if ro.is_ok() => ro.extra.map(|vo| vo.id.0).ok_or_else(|| {
            anyhow::anyhow!(
                "alarm 事件来源 {} 新增后未返回记录",
                config.event_source_code
            )
        }),
        Ok(ro) if ro.is_warn_code(RO_CODE_WARNING_DUPLICATE_KEY) => find_event_source(
            api_client,
            &config.event_source_code,
            &config.event_source_name,
        )
        .await?
        .ok_or_else(|| {
            anyhow::anyhow!(
                "alarm 事件来源 {} 唯一键冲突后仍查询不到",
                config.event_source_code
            )
        }),
        Ok(ro) => anyhow::bail!(
            "alarm 事件来源 {} 登记失败: {ro:?}",
            config.event_source_code
        ),
        Err(error) => anyhow::bail!(
            "alarm 事件来源 {} 登记失败: {error:?}",
            config.event_source_code
        ),
    }
}

async fn find_event_source(
    api_client: &AlarmEventSourceApiClient,
    code: &str,
    name: &str,
) -> anyhow::Result<Option<u64>> {
    let ro = api_client
        .get_by_query_dto(
            &AlarmEventSourceQueryDto {
                code: Some(code.to_string()),
                ..Default::default()
            },
            SYS_OPERATOR_USER_ID,
        )
        .await
        .map_err(|error| anyhow::anyhow!("查询 alarm 事件来源 {code} 失败: {error:?}"))?;
    check_ro(&format!("查询 alarm 事件来源 {code} 被拒绝"), &ro)?;
    if let Some(vo) = ro.extra {
        return Ok(Some(vo.id.0));
    }

    let ro = api_client
        .get_by_query_dto(
            &AlarmEventSourceQueryDto {
                name: Some(name.to_string()),
                ..Default::default()
            },
            SYS_OPERATOR_USER_ID,
        )
        .await
        .map_err(|error| anyhow::anyhow!("按名称查询 alarm 事件来源 {name} 失败: {error:?}"))?;
    check_ro(&format!("按名称查询 alarm 事件来源 {name} 被拒绝"), &ro)?;
    Ok(ro.extra.map(|vo| vo.id.0))
}

async fn query_alert_level(
    api_client: &AlarmAlertLevelApiClient,
    code: &str,
) -> anyhow::Result<Option<AlarmAlertLevelVo>> {
    let ro = api_client
        .get_by_query_dto(
            &AlarmAlertLevelQueryDto {
                code: Some(code.to_string()),
                ..Default::default()
            },
            SYS_OPERATOR_USER_ID,
        )
        .await
        .map_err(|error| anyhow::anyhow!("查询 alarm 级别 {code} 失败: {error:?}"))?;
    check_ro(&format!("查询 alarm 级别 {code} 被拒绝"), &ro)?;
    Ok(ro.extra)
}

async fn query_message_queue(
    api_client: &AlarmMessageQueueApiClient,
    code: &str,
) -> anyhow::Result<Option<u64>> {
    let ro = api_client
        .get_by_query_dto(
            &AlarmMessageQueueQueryDto {
                code: Some(code.to_string()),
                ..Default::default()
            },
            SYS_OPERATOR_USER_ID,
        )
        .await
        .map_err(|error| anyhow::anyhow!("查询 alarm 消息队列 {code} 失败: {error:?}"))?;
    check_ro(&format!("查询 alarm 消息队列 {code} 被拒绝"), &ro)?;
    Ok(ro.extra.map(|vo| vo.id.0))
}

fn build_policy_with_rules(
    spec: &PolicySpec,
    config: &PongAlarmConfig,
    event_source_id: u64,
    level_group_id: u64,
    level_rules: Vec<AlarmPolicyLevelRuleOverrideDto>,
) -> AlarmEventPolicyAddWithRulesDto {
    let policy = AlarmEventPolicyAddDto {
        event_code: Some(spec.event_code.clone()),
        name: Some(spec.name.clone()),
        // 指纹只取目标 ID；同一目标的不同状态/轮次仍合并到同一事件。
        finger_print_labels: Some(Some("targetId".to_string())),
        title_template: Some(Some("网络拨测异常：{{targetName}}".to_string())),
        content_template: Some(Some(
            "拨测目标 {{targetName}}（{{targetCode}}，{{protocol}}）状态为 {{statusName}}；\
             地址 {{target}}，错误类别 {{errorKind}}，错误信息 {{errorMsg}}，\
             耗时 {{durationMs}} ms，丢包率 {{lossPercent}}%。\
             恢复或停用由拨测服务显式结束，不按窗口自动恢复。"
                .to_string(),
        )),
        event_source_id: Some(U64(event_source_id)),
        // 0 是 alarm 约定的“显式未分组”哨兵，由 alarm 写入钩子改写成 NULL。
        group_id: Some(Some(U64(spec.group_id.unwrap_or(0)))),
        level_group_id: Some(U64(level_group_id)),
        // 级别由上报方按目标严重程度给出，队列由四档级别规则决定。
        alert_level_id: Some(None),
        message_queue_id: Some(None),
        repeat_interval_ms: Some(Some(U64(config.repeat_interval_ms))),
        merge_window_ms: Some(Some(U64(config.merge_window_ms))),
        debounce_count: Some(Some(U64(0))),
        debounce_window_ms: Some(None),
        debounce_ms: Some(None),
        hold_ms: Some(None),
        // 留空表示使用本策略事件码对应的消息配置。
        msg_event_code: Some(None),
        // 拨测没有可判定的恢复条件：禁止窗口自动恢复，但允许人工按当前事实收尾。
        auto_recover: Some(false),
        allow_manual_close: Some(true),
        remark: Some(spec.remark.clone()),
        enabled: Some(true),
        _current_user_id: U64(SYS_OPERATOR_USER_ID),
        ..Default::default()
    };
    AlarmEventPolicyAddWithRulesDto {
        policy,
        level_rules,
        timeout_rules: Vec::new(),
    }
}

async fn register_event_policy(
    api_client: &AlarmEventPolicyApiClient,
    spec: PolicySpec,
    config: &PongAlarmConfig,
    event_source_id: u64,
    level_group_id: u64,
    level_rules: Vec<AlarmPolicyLevelRuleOverrideDto>,
) -> anyhow::Result<()> {
    if let Some(existing) = find_policy(api_client, &spec.event_code).await? {
        sync_policy_contract(api_client, &existing, &spec).await?;
        return Ok(());
    }

    let dto = build_policy_with_rules(&spec, config, event_source_id, level_group_id, level_rules);
    match api_client.add_with_rules(&dto).await {
        Ok(ro) if ro.is_ok() => Ok(()),
        Ok(ro) if ro.is_warn_code(RO_CODE_WARNING_DUPLICATE_KEY) => {
            warn!(event_code = %spec.event_code, "并发登记策略发生唯一键冲突，复查已有策略");
            let existing = find_policy(api_client, &spec.event_code)
                .await?
                .ok_or_else(|| {
                    anyhow::anyhow!("事件策略 {} 唯一键冲突后仍查询不到", spec.event_code)
                })?;
            sync_policy_contract(api_client, &existing, &spec).await
        }
        Ok(ro) => anyhow::bail!("事件策略 {} 登记失败: {ro:?}", spec.event_code),
        Err(error) => anyhow::bail!("事件策略 {} 登记失败: {error:?}", spec.event_code),
    }
}

async fn find_policy(
    api_client: &AlarmEventPolicyApiClient,
    event_code: &str,
) -> anyhow::Result<Option<AlarmEventPolicyVo>> {
    let ro = api_client
        .get_by_query_dto(
            &AlarmEventPolicyQueryDto {
                event_code: Some(event_code.to_string()),
                ..Default::default()
            },
            SYS_OPERATOR_USER_ID,
        )
        .await
        .map_err(|error| anyhow::anyhow!("查询事件策略 {event_code} 失败: {error:?}"))?;
    check_ro(&format!("查询事件策略 {event_code} 被拒绝"), &ro)?;
    Ok(ro.extra)
}

/// 计算已有策略需要修正的 Pong 自有字段；其它运营配置一律不出现在修改 DTO 中。
fn policy_contract_patch(
    existing: &AlarmEventPolicyVo,
    spec: &PolicySpec,
) -> AlarmEventPolicyModifyDto {
    let mut dto = AlarmEventPolicyModifyDto {
        id: Some(U64(existing.id.0)),
        _current_user_id: U64(SYS_OPERATOR_USER_ID),
        ..Default::default()
    };
    if existing.name != spec.name {
        dto.name = Some(spec.name.clone());
    }
    if existing.group_id.as_ref().map(|id| id.0) != spec.group_id {
        dto.group_id = Some(Some(U64(spec.group_id.unwrap_or(0))));
    }
    if existing.auto_recover {
        dto.auto_recover = Some(false);
    }
    if existing.hold_ms.is_some() {
        dto.hold_ms = Some(None);
    }
    dto
}

/// 只修正拨测服务拥有的名称、分组与粘性/自动恢复契约。
async fn sync_policy_contract(
    api_client: &AlarmEventPolicyApiClient,
    existing: &AlarmEventPolicyVo,
    spec: &PolicySpec,
) -> anyhow::Result<()> {
    let dto = policy_contract_patch(existing, spec);
    if dto.name.is_none()
        && dto.group_id.is_none()
        && dto.auto_recover.is_none()
        && dto.hold_ms.is_none()
    {
        return Ok(());
    }

    match api_client.modify(&dto).await {
        Ok(ro) if ro.is_ok() => {
            info!(event_code = %spec.event_code, "已同步拨测事件策略契约");
            Ok(())
        }
        Ok(ro) => anyhow::bail!("事件策略 {} 契约同步失败: {ro:?}", spec.event_code),
        Err(error) => {
            anyhow::bail!("事件策略 {} 契约同步失败: {error:?}", spec.event_code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Map;

    fn target(config_json: &str) -> TargetModel {
        TargetModel {
            id: 42,
            code: "target-code".to_string(),
            name: "目标名称".to_string(),
            protocol: 2,
            severity: 3,
            config_json: config_json.to_string(),
            secret_json: Some("encrypted-secret-value".to_string()),
            ..Default::default()
        }
    }

    fn outcome(loss_percent: Option<f64>) -> ProbeOutcome {
        let mut metrics = Map::new();
        if let Some(loss) = loss_percent {
            metrics.insert("lossPercent".to_string(), Value::from(loss));
        }
        ProbeOutcome::unhealthy(
            123,
            metrics,
            Map::new(),
            "timeout",
            "dial tcp timeout".to_string(),
        )
    }

    #[test]
    fn event_code_is_stable_for_signed_and_unsigned_ids() {
        assert_eq!(PongAlarmUtils::event_code_of(42_i64), "pong.target.42");
        assert_eq!(PongAlarmUtils::event_code_of(42_u64), "pong.target.42");
    }

    #[test]
    fn labels_contain_complete_alarm_context() {
        let target =
            target(r#"{"url":"https://example.com/health","headers":{"X-Test":"visible"}}"#);
        let labels = PongAlarmUtils::labels_of(
            &target,
            None,
            ProbeStatus::Unhealthy,
            Some(&outcome(Some(12.5))),
            None,
        );

        let required = [
            "targetId",
            "targetCode",
            "targetName",
            "protocol",
            "target",
            "severity",
            "status",
            "statusName",
            "errorKind",
            "errorMsg",
            "durationMs",
            "lossPercent",
        ];
        for key in required {
            assert!(labels.contains_key(key), "缺少标签 {key}");
        }
        assert_eq!(labels["targetId"], "42");
        assert_eq!(labels["targetCode"], "target-code");
        assert_eq!(labels["targetName"], "目标名称");
        assert_eq!(labels["protocol"], "http");
        assert_eq!(labels["target"], "https://example.com/health");
        assert_eq!(labels["severity"], "urgent");
        assert_eq!(labels["status"], "unhealthy");
        assert_eq!(labels["statusName"], "异常");
        assert_eq!(labels["errorKind"], "timeout");
        assert_eq!(labels["errorMsg"], "dial tcp timeout");
        assert_eq!(labels["durationMs"], "123");
        assert_eq!(labels["lossPercent"], "12.5");
    }

    #[test]
    fn missing_optional_label_values_are_empty_not_fabricated() {
        let target = target("{}");
        let labels = PongAlarmUtils::labels_of(&target, None, ProbeStatus::Unknown, None, None);

        assert_eq!(labels["target"], "");
        assert_eq!(labels["errorKind"], "");
        assert_eq!(labels["errorMsg"], "");
        assert_eq!(labels["durationMs"], "");
        assert_eq!(labels["lossPercent"], "");
        assert_eq!(labels["status"], "unknown");
    }

    #[test]
    fn invalid_config_and_secret_values_never_enter_labels() {
        let mut secret_target = target(
            r#"{"url":"https://example.com","headers":{"Authorization":"Bearer top-secret-header-value"},"secretHeaders":["X-Secret"]}"#,
        );
        secret_target.secret_names_json = Some(r#"["X-Secret"]"#.to_string());
        let labels = PongAlarmUtils::labels_of(
            &secret_target,
            None,
            ProbeStatus::Error,
            None,
            Some("probe failed"),
        );
        let serialized = labels.values().cloned().collect::<Vec<_>>().join("\n");

        assert!(!serialized.contains("top-secret-header-value"));
        assert!(!serialized.contains("encrypted-secret-value"));
        assert!(!serialized.contains("Authorization"));
        assert!(!serialized.contains("X-Secret"));
        assert_eq!(labels["errorMsg"], "probe failed");

        let invalid = target("not-json");
        let labels = PongAlarmUtils::labels_of(&invalid, None, ProbeStatus::Error, None, None);
        assert_eq!(labels["target"], "");
    }

    #[test]
    fn policy_patch_preserves_operator_owned_templates_windows_and_enabled() {
        let existing = AlarmEventPolicyVo {
            id: U64(9),
            name: "目标名称".to_string(),
            auto_recover: false,
            hold_ms: None,
            title_template: Some("自定义标题 {{targetName}}".to_string()),
            content_template: Some("自定义内容".to_string()),
            merge_window_ms: Some(U64(12345)),
            repeat_interval_ms: Some(U64(54321)),
            enabled: false,
            ..Default::default()
        };
        let spec = PolicySpec {
            event_code: "pong.target.42".to_string(),
            name: existing.name.clone(),
            remark: None,
            group_id: existing.group_id.as_ref().map(|id| id.0),
        };
        let patch = policy_contract_patch(&existing, &spec);
        assert!(patch.name.is_none());
        assert!(patch.auto_recover.is_none());
        assert!(patch.hold_ms.is_none());
        // ModifyDto 根本没有触碰这些运营字段；None 表示不更新。
        assert!(patch.title_template.is_none());
        assert!(patch.content_template.is_none());
        assert!(patch.merge_window_ms.is_none());
        assert!(patch.repeat_interval_ms.is_none());
        assert!(patch.enabled.is_none());
    }

    #[test]
    fn policy_patch_follows_target_group_without_touching_operator_fields() {
        let mut existing = AlarmEventPolicyVo {
            id: U64(9),
            name: "目标名称".to_string(),
            auto_recover: false,
            hold_ms: None,
            group_id: Some(U64(11)),
            title_template: Some("运营标题".to_string()),
            content_template: Some("运营内容".to_string()),
            merge_window_ms: Some(U64(12345)),
            repeat_interval_ms: Some(U64(54321)),
            enabled: true,
            ..Default::default()
        };
        let spec = PolicySpec {
            event_code: "pong.target.42".to_string(),
            name: existing.name.clone(),
            remark: None,
            group_id: Some(22),
        };
        let patch = policy_contract_patch(&existing, &spec);
        assert_eq!(patch.group_id.flatten().map(|id| id.0), Some(22));
        assert!(patch.title_template.is_none());
        assert!(patch.content_template.is_none());
        assert!(patch.merge_window_ms.is_none());
        assert!(patch.repeat_interval_ms.is_none());
        assert!(patch.enabled.is_none());

        existing.group_id = Some(U64(22));
        let ungrouped = PolicySpec {
            group_id: None,
            ..spec
        };
        let patch = policy_contract_patch(&existing, &ungrouped);
        assert_eq!(patch.group_id.flatten().map(|id| id.0), Some(0));
    }

    #[test]
    fn default_policy_templates_only_use_labels_provided_by_pong() {
        let config = PongAlarmConfig::default();
        let spec = PolicySpec {
            event_code: PongAlarmUtils::event_code_of(42),
            name: "目标名称".to_string(),
            remark: None,
            group_id: None,
        };
        let dto = build_policy_with_rules(&spec, &config, 7, 9, Vec::new());
        let target = target("{}");
        let labels =
            PongAlarmUtils::labels_of(&target, None, ProbeStatus::Error, None, Some("failure"));
        for template in [
            dto.policy.title_template.flatten().unwrap_or_default(),
            dto.policy.content_template.flatten().unwrap_or_default(),
        ] {
            for start in template.match_indices("{{").map(|(index, _)| index) {
                let rest = &template[start + 2..];
                let end = rest.find("}}").expect("模板占位符必须闭合");
                let variable = rest[..end].split(':').next().expect("变量名").trim();
                assert!(
                    labels.contains_key(variable),
                    "默认模板使用了 labels_of 未提供的变量 {variable}: {template}"
                );
            }
        }
    }

    #[test]
    fn new_policy_uses_pong_contract() {
        let config = PongAlarmConfig::default();
        let spec = PolicySpec {
            event_code: PongAlarmUtils::event_code_of(42),
            name: "目标名称".to_string(),
            remark: None,
            group_id: None,
        };
        let dto = build_policy_with_rules(&spec, &config, 7, 9, Vec::new());
        let policy = dto.policy;

        assert_eq!(
            policy.finger_print_labels,
            Some(Some("targetId".to_string()))
        );
        assert_eq!(policy.msg_event_code, Some(None));
        assert_eq!(policy.auto_recover, Some(false));
        assert_eq!(policy.hold_ms, Some(None));
        assert_eq!(policy.enabled, Some(true));
        assert_eq!(policy.group_id.flatten().map(|value| value.0), Some(0));
        assert_eq!(policy.alert_level_id, Some(None));
        assert_eq!(policy.message_queue_id, Some(None));
        assert_eq!(
            policy.merge_window_ms.flatten().map(|value| value.0),
            Some(90_000)
        );
        assert_eq!(
            policy.repeat_interval_ms.flatten().map(|value| value.0),
            Some(600_000)
        );
        assert_eq!(policy.event_source_id, Some(U64(7)));
        assert_eq!(policy.level_group_id, Some(U64(9)));
    }
}
