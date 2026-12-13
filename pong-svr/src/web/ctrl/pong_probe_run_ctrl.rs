use robotech::macros::ctrl;

/// 探测历史只读控制器。
#[ctrl(skip: [add, modify, save, upsert, sync, del_by_id, del_by_query_dto])]
struct PongProbeRunCtrl;
