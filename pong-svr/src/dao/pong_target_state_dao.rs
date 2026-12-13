use robotech::macros::dao;

/// 目标状态 DAO；写入主要由探测流程的条件更新完成。
#[dao(
    unique_keys: [("target_id", "目标状态")],
)]
pub struct PongTargetStateDao;
