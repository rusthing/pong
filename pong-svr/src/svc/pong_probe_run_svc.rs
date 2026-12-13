//! # 探测历史服务（只读）

use robotech::macros::svc;

/// 通用写方法全部跳过；历史只由探测执行流程写入。
#[svc(skip: [add, modify, save, upsert, sync, del_by_id, del_by_query_dto])]
pub struct PongProbeRunSvc;
