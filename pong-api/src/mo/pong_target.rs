//! SeaORM 实体：拨测目标。

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// 一条目标对应一种协议及其完整探测/报警配置。
#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize, Default)]
#[sea_orm(table_name = "pong_target")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false, unique)]
    pub id: i64,
    /// 唯一编码。
    #[sea_orm(unique)]
    pub code: String,
    /// 稳定报警事件码。
    #[sea_orm(unique)]
    pub event_code: String,
    /// 名称，同时作为报警事件名称。
    #[sea_orm(unique)]
    pub name: String,
    /// 分组；空表示未分组。
    pub group_id: Option<i64>,
    /// 协议判别值。
    pub protocol: i16,
    /// 展示与检索地址。
    pub address: String,
    /// 规范化非敏感协议配置 JSON。
    #[sea_orm(column_type = "Text")]
    pub config_json: String,
    /// 加密的秘密请求头 JSON。
    #[sea_orm(column_type = "Text")]
    pub secret_json: Option<String>,
    /// 已配置秘密头名称 JSON。
    #[sea_orm(column_type = "Text")]
    pub secret_names_json: Option<String>,
    /// 标签 JSON。
    #[sea_orm(column_type = "Text")]
    pub tags_json: Option<String>,
    /// 严重程度。
    pub severity: i16,
    /// 探测周期毫秒。
    pub interval_ms: i64,
    /// 单次超时毫秒。
    pub timeout_ms: i64,
    /// 连续失败上报阈值。
    pub fail_threshold: i32,
    /// 连续健康恢复阈值。
    pub recover_threshold: i32,
    /// 静默截止毫秒。
    pub silence_until_ms: Option<i64>,
    /// 是否启用。
    pub enabled: bool,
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
