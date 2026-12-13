use robotech::macros::dao;

/// 拨测目标 DAO。`group_id` 是可空引用，删除保护由服务层和数据库 Restrict 共同保证。
#[dao(
    unique_keys: [
        ("code", "编码"),
        ("name", "名称"),
        ("event_code", "报警事件码"),
    ],
    like_columns: [Column::Code, Column::Name, Column::Address, Column::Remark],
)]
pub struct PongTargetDao;
