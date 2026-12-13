//! SeaORM 实体：目标当前状态、执行租约与报警确认。

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

/// 每个目标一行；目标删除后允许短期保留用于报警收口。
#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel, Serialize, Deserialize, Default)]
#[sea_orm(table_name = "pong_target_state")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false, unique)]
    pub id: i64,
    /// 目标 ID，唯一但不建外键。
    #[sea_orm(unique)]
    pub target_id: i64,
    /// 冗余稳定事件码，目标删除后仍可收口。
    pub event_code: String,
    /// 当前状态。
    pub status: i16,
    /// 连续失败次数。
    pub fail_count: i32,
    /// 连续成功次数。
    pub success_count: i32,
    /// 本轮异常开始毫秒。
    pub breach_since_ms: Option<i64>,
    /// 最近健康毫秒。
    pub last_ok_ms: Option<i64>,
    /// 最近执行毫秒。
    pub last_run_ms: Option<i64>,
    /// 下次计划执行毫秒。
    pub next_check_ms: i64,
    /// 最近恢复毫秒。
    pub recovered_ms: Option<i64>,
    /// 最近执行耗时。
    pub last_duration_ms: Option<i32>,
    /// 最近测量指标 JSON。
    #[sea_orm(column_type = "Text")]
    pub last_metrics_json: Option<String>,
    /// 最近错误类别。
    pub last_error_kind: Option<String>,
    /// 最近错误摘要。
    #[sea_orm(column_type = "Text")]
    pub last_error_msg: Option<String>,
    /// 已确认上报的异常状态。
    pub alerted_status: Option<i16>,
    /// 最近报警确认时间。
    pub last_alert_ms: Option<i64>,
    /// 当前异常轮次 trigger 幂等时间。
    pub last_trigger_ms: Option<i64>,
    /// 故障轮次序号；每次从连续健康转为失败时递增，不随报警收口重置。
    pub failure_round: i64,
    /// 待收口类别：1=恢复，2=停止。
    pub pending_close_kind: Option<i16>,
    /// 待收口请求时间。
    pub pending_close_ms: Option<i64>,
    /// 待收口对应的故障轮次，防止旧 close 清除等待期间出现的新轮次。
    pub pending_close_round: Option<i64>,
    /// 执行租约令牌。
    pub lease_token: Option<String>,
    /// 租约到期毫秒。
    pub lease_until_ms: Option<i64>,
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
