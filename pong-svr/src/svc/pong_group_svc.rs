//! # 目标分组服务
//!
//! 复用路径枚举树：`tree_code` 每层 3 位，移动与删除由 robotech 排序工具处理。
//! 删除前检查整棵子树是否仍有目标，绝不级联删除拨测配置。

use std::collections::HashMap;

use anyhow::anyhow;
use robotech::dao::DaoError;
use robotech::dao::sort::{
    TreeMoveArgs, TreeSort, compact_tree_after_delete, compact_tree_gaps, delete_tree_descendants,
    next_child_code, tree_lock, tree_move_node,
};
use robotech::db::get_db_conn;
use robotech::macros::svc;
use sea_orm::{ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder};
use tracing::info;

use crate::dto::{PongGroupAddDto, PongGroupModifyDto};
use crate::mo::pong_group::{Column as GroupColumn, Entity as GroupEntity};
use crate::mo::pong_target::{Column as TargetColumn, Entity as TargetEntity};
use crate::vo::PongGroupTreeVo;

const GROUP_SORT: TreeSort = TreeSort::new("pong_group");

fn parent_code_of(tree_code: &str) -> Option<String> {
    (tree_code.len() > 3).then(|| tree_code[..tree_code.len() - 3].to_string())
}

/// 目标分组 CRUD 与树操作。
#[svc(
    before_sync = Self::reject_sync,
    before_add = Self::before_add,
    before_modify = Self::before_modify,
    before_del_by_id = Self::before_del_by_id,
    after_del_by_id = Self::after_del_by_id,
    before_del_by_query_dto = Self::before_del_by_query_dto,
    after_del_by_query_dto = Self::after_del_by_query_dto,
    after_write = Self::after_write
)]
pub struct PongGroupSvc;

#[allow(clippy::result_large_err)]
async fn ensure_code_unchanged<C>(db: &C, id: U64, submitted: &str) -> Result<(), SvcError>
where
    C: ConnectionTrait + Sync,
{
    let Some(old) = GroupEntity::find_by_id(id.0 as i64)
        .one(db)
        .await
        .map_err(|e| SvcError::Dao(DaoError::Db(e)))?
    else {
        return Ok(());
    };
    if submitted != old.code {
        return Err(SvcError::Validation(
            validator::ValidationError::new("pong_group_code_immutable")
                .with_message(format!("分组稳定编码不可修改：{} -> {submitted}", old.code).into()),
        ));
    }
    Ok(())
}

/// 删除前确认当前组及全部子孙均无目标。
#[allow(clippy::result_large_err)]
pub async fn check_group_delete_guard<C>(db: &C, id: u64) -> Result<(), SvcError>
where
    C: ConnectionTrait + Sync,
{
    let id = i64::try_from(id).unwrap_or(i64::MAX);
    let group = GroupEntity::find_by_id(id)
        .one(db)
        .await
        .map_err(|e| SvcError::Dao(DaoError::Db(e)))?
        .ok_or_else(|| SvcError::NotFound(format!("分组 {id} 不存在")))?;
    let subtree_ids: Vec<i64> = GroupEntity::find()
        .filter(GroupColumn::TreeCode.starts_with(&group.tree_code))
        .all(db)
        .await
        .map_err(|e| SvcError::Dao(DaoError::Db(e)))?
        .into_iter()
        .map(|item| item.id)
        .collect();
    let count = if subtree_ids.is_empty() {
        0
    } else {
        TargetEntity::find()
            .filter(TargetColumn::GroupId.is_in(subtree_ids))
            .count(db)
            .await
            .map_err(|e| SvcError::Dao(DaoError::Db(e)))?
    };
    if count > 0 {
        return Err(SvcError::Runtime(anyhow!(format!(
            "分组「{}」及其子分组下还有 {count} 个拨测目标，请先移走再删除",
            group.name
        ))));
    }
    Ok(())
}

#[allow(clippy::result_large_err)]
impl PongGroupSvc {
    /// 分组树编码与父子关系由本服务维护，不接受外部版本同步直写。
    async fn reject_sync<C>(
        _dto: crate::dto::PongGroupSyncDto,
        _db: &C,
    ) -> Result<crate::dto::PongGroupSyncDto, SvcError>
    where
        C: ConnectionTrait + Sync,
    {
        Err(SvcError::Validation(
            validator::ValidationError::new("pong_group_sync_unsupported")
                .with_message("目标分组不支持 /sync；请使用新增、修改或树移动接口".into()),
        ))
    }

    async fn before_add<C>(mut dto: PongGroupAddDto, db: &C) -> Result<PongGroupAddDto, SvcError>
    where
        C: ConnectionTrait + Sync,
    {
        let id = dto.id.map(|value| value.0).unwrap_or(idworker::next_id()?);
        dto.id = Some(U64(id));
        dto.code = Some(format!("pong-group-{id}"));
        tree_lock(db, &GROUP_SORT).await?;
        let parent = dto.parent_code.clone().flatten().unwrap_or_default();
        if !parent.is_empty()
            && !GroupEntity::find()
                .filter(GroupColumn::TreeCode.eq(&parent))
                .one(db)
                .await
                .map_err(|e| SvcError::Dao(DaoError::Db(e)))?
                .is_some()
        {
            return Err(SvcError::Validation(
                validator::ValidationError::new("pong_group_parent_missing")
                    .with_message(format!("父分组 treeCode {parent} 不存在").into()),
            ));
        }
        dto.tree_code = Some(next_child_code(db, &GROUP_SORT, None, &parent).await?);
        Ok(dto)
    }

    async fn before_modify<C>(
        mut dto: PongGroupModifyDto,
        db: &C,
    ) -> Result<PongGroupModifyDto, SvcError>
    where
        C: ConnectionTrait + Sync,
    {
        if let (Some(id), Some(code)) = (dto.id, dto.code.as_deref()) {
            ensure_code_unchanged(db, id, code).await?;
        }
        dto.code = None;
        dto.tree_code = None;
        let Some(id) = dto.id else {
            return Ok(dto);
        };
        if let Some(new_parent) = dto
            .parent_code
            .as_ref()
            .map(|value| value.clone().unwrap_or_default())
        {
            let operator = (dto._current_user_id.0 != 0).then_some(dto._current_user_id.0);
            tree_move_node(
                db,
                TreeMoveArgs {
                    spec: &GROUP_SORT,
                    id: id.0,
                    new_scope: None,
                    new_parent: Some(new_parent),
                    operator_id: operator,
                },
            )
            .await?;
        }
        Ok(dto)
    }

    async fn before_del_by_id<C>(id: U64, db: &C) -> Result<U64, SvcError>
    where
        C: ConnectionTrait + Sync,
    {
        check_group_delete_guard(db, id.0).await?;
        delete_tree_descendants(db, &GROUP_SORT, id.0, None).await?;
        Ok(id)
    }

    async fn after_del_by_id<C>(
        _id: U64,
        one: crate::vo::PongGroupVo,
        db: &C,
    ) -> Result<crate::vo::PongGroupVo, SvcError>
    where
        C: ConnectionTrait + Sync,
    {
        compact_tree_after_delete(db, &GROUP_SORT, None, &one.tree_code, None).await?;
        Ok(one)
    }

    async fn before_del_by_query_dto<C>(
        dto: crate::dto::PongGroupQueryDto,
        db: &C,
    ) -> Result<crate::dto::PongGroupQueryDto, SvcError>
    where
        C: ConnectionTrait + Sync,
    {
        let rows = Self::list_by_query_dto(dto.clone(), Some(db))
            .await?
            .extra
            .unwrap_or_default();
        for row in &rows {
            check_group_delete_guard(db, row.id.0).await?;
        }
        for row in &rows {
            delete_tree_descendants(db, &GROUP_SORT, row.id.0, None).await?;
        }
        Ok(dto)
    }

    async fn after_del_by_query_dto<C>(
        dto: crate::dto::PongGroupQueryDto,
        rows_affected: u64,
        db: &C,
    ) -> Result<u64, SvcError>
    where
        C: ConnectionTrait + Sync,
    {
        let _ = dto;
        compact_tree_gaps(db, &GROUP_SORT).await?;
        Ok(rows_affected)
    }

    /// 本地事务提交后对账事件分组；alarm 不可用只记录，不回滚分组写入。
    async fn after_write() {
        let Ok(config) = crate::config::get_app_config() else {
            return;
        };
        if !config.api.contains_key("alarm") {
            return;
        }
        if let Err(error) = crate::utils::PongAlarmUtils::sync_event_groups(&config.pong.alarm).await
        {
            tracing::warn!("分组写后同步 alarm 事件分组失败（下次启动/写入重试）: {error:#}");
        }
    }

    /// 查询全部分组与目标计数，按 treeCode 前序拼成树。
    pub async fn tree() -> Result<Ro<Vec<PongGroupTreeVo>>, SvcError> {
        let db = get_db_conn()?;
        let groups = GroupEntity::find()
            .order_by_asc(GroupColumn::TreeCode)
            .all(db.as_ref())
            .await
            .map_err(|e| SvcError::Dao(DaoError::Db(e)))?;
        let targets = TargetEntity::find()
            .all(db.as_ref())
            .await
            .map_err(|e| SvcError::Dao(DaoError::Db(e)))?;
        let mut direct: HashMap<i64, u64> = HashMap::new();
        for target in targets {
            if let Some(group_id) = target.group_id {
                *direct.entry(group_id).or_default() += 1;
            }
        }

        let index_by_code: HashMap<String, usize> = groups
            .iter()
            .enumerate()
            .map(|(index, group)| (group.tree_code.clone(), index))
            .collect();
        let mut parent_of = vec![None; groups.len()];
        let mut children = vec![Vec::new(); groups.len()];
        let mut roots = Vec::new();
        for (index, group) in groups.iter().enumerate() {
            if let Some(parent) = parent_code_of(&group.tree_code)
                .as_deref()
                .and_then(|code| index_by_code.get(code).copied())
            {
                parent_of[index] = Some(parent);
                children[parent].push(index);
            } else {
                roots.push(index);
            }
        }
        let direct: Vec<u64> = groups
            .iter()
            .map(|group| direct.get(&group.id).copied().unwrap_or_default())
            .collect();
        let mut total = direct.clone();
        for index in (0..groups.len()).rev() {
            if let Some(parent) = parent_of[index] {
                total[parent] += total[index];
            }
        }

        fn build(
            index: usize,
            groups: &[crate::mo::pong_group::Model],
            children: &[Vec<usize>],
            direct: &[u64],
            total: &[u64],
        ) -> PongGroupTreeVo {
            let group = &groups[index];
            PongGroupTreeVo {
                id: group.id.to_string(),
                tree_code: group.tree_code.clone(),
                code: group.code.clone(),
                parent_code: parent_code_of(&group.tree_code),
                name: group.name.clone(),
                remark: group.remark.clone(),
                target_count: direct[index],
                total_target_count: total[index],
                children: children[index]
                    .iter()
                    .map(|child| build(*child, groups, children, direct, total))
                    .collect(),
            }
        }

        let tree = roots
            .iter()
            .map(|index| build(*index, &groups, &children, &direct, &total))
            .collect();
        info!("查询拨测分组树：{} 个根节点", roots.len());
        Ok(Ro::success("查询成功".to_string()).extra(Some(tree)))
    }
}
