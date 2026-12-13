use robotech::macros::vo;

/// 目标分组。
#[vo]
pub struct PongGroupVo {
    /// ID。
    pub id: u64,
    /// 稳定编码。
    pub code: String,
    /// 树路径编码。
    pub tree_code: String,
    /// 名称。
    pub name: String,
    /// 备注。
    pub remark: Option<String>,
    /// 创建者 ID。
    pub creater_id: u64,
    /// 创建时间。
    pub create_ms: u64,
    /// 更新者 ID。
    pub updater_id: u64,
    /// 更新时间。
    pub update_ms: u64,
}
