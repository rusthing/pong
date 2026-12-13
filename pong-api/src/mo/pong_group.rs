//! SeaORM 实体：拨测目标分组。

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// 树形分组；层级由 `tree_code` 表达。
#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize, Default)]
#[sea_orm(table_name = "pong_group")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false, unique)]
    pub id: i64,
    /// 稳定分类编码。
    #[sea_orm(unique)]
    pub code: String,
    /// 路径枚举树编码。
    #[sea_orm(unique)]
    pub tree_code: String,
    /// 分组名称。
    pub name: String,
    /// 备注。
    pub remark: Option<String>,
    /// 创建者 ID。
    pub creater_id: i64,
    /// 创建时间毫秒。
    pub create_ms: i64,
    /// 更新者 ID。
    pub updater_id: i64,
    /// 更新时间毫秒。
    pub update_ms: i64,
}

impl ActiveModelBehavior for ActiveModel {}
