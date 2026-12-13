//! SeaORM 实体：只读探测历史。

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// 每次真实定时/手动探测一行。
#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize, Default)]
#[sea_orm(table_name = "pong_probe_run")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false, unique)]
    pub id: i64,
    /// 目标 ID；无外键，删除后历史保留至过期。
    pub target_id: i64,
    /// 目标编码快照。
    pub target_code: String,
    /// 目标名称快照。
    pub target_name: String,
    /// 协议快照。
    pub protocol: i16,
    /// 探测时刻毫秒。
    pub check_ms: i64,
    /// 探测结果。
    pub status: i16,
    /// 总耗时毫秒。
    pub duration_ms: i32,
    /// 测量指标 JSON。
    #[sea_orm(column_type = "Text")]
    pub metrics_json: Option<String>,
    /// 协议详情/断言 JSON。
    #[sea_orm(column_type = "Text")]
    pub detail_json: Option<String>,
    /// 错误类别。
    pub error_kind: Option<String>,
    /// 错误摘要。
    #[sea_orm(column_type = "Text")]
    pub error_msg: Option<String>,
    /// 是否手动触发。
    pub manual: bool,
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
