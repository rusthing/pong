//! 目标当前状态只读服务。

use robotech::macros::svc;

#[svc(skip: [add, modify, save, upsert, sync, del_by_id, del_by_query_dto])]
pub struct PongTargetStateSvc;
