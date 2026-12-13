use robotech::macros::dao;

/// 分组 DAO；唯一键必须与基线索引一致。
#[dao(
    unique_keys: [
        ("code", "稳定编码"),
        ("tree_code", "树编码"),
    ],
    like_columns: [Column::Name, Column::Remark],
)]
pub struct PongGroupDao;
