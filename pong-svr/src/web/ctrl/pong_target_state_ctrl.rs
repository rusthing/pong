use robotech::macros::ctrl;

/// 当前状态只读控制器；状态只能由探测与报警同步流程修改。
#[ctrl(skip: [add, modify, save, upsert, sync, del_by_id, del_by_query_dto])]
struct PongTargetStateCtrl;
