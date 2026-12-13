use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// 分组树节点，附带直属及子树目标计数。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PongGroupTreeVo {
    /// ID。
    pub id: String,
    /// 树编码。
    pub tree_code: String,
    /// 稳定编码。
    pub code: String,
    /// 父分组 treeCode。
    pub parent_code: Option<String>,
    /// 名称。
    pub name: String,
    /// 备注。
    pub remark: Option<String>,
    /// 直属目标数。
    pub target_count: u64,
    /// 含子树目标数。
    pub total_target_count: u64,
    /// 子节点。运行时仍是完整递归树；OpenAPI 只展开一层，避免 schema 无限递归。
    #[schema(no_recursion)]
    pub children: Vec<PongGroupTreeVo>,
}
