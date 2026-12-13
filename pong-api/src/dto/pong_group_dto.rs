use robotech::macros::crud_dto;

/// 目标分组写入/查询模型。`tree_code` 与 `code` 由服务端维护。
#[crud_dto]
pub struct PongGroupDto {
    /// 分组名称。
    /// @len 1..=50
    pub name: String,
    /// 路径编码；新增时由服务端生成。
    /// @len 3..=30
    /// @check is_tree_code
    #[fill_by_svc]
    pub tree_code: String,
    /// 稳定分类编码；新增时由服务端生成。
    /// @len 1..=100
    #[fill_by_svc]
    pub code: String,
    /// 父分组 treeCode；仅用于新增/移动，不落库。
    /// @check is_tree_code
    #[req_only]
    pub parent_code: Option<String>,
    /// 备注。
    /// @len 0..=200
    pub remark: Option<String>,
}
