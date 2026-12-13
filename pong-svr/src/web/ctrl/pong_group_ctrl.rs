use crate::vo::PongGroupTreeVo;
use robotech::macros::ctrl;

/// 目标分组 CRUD 与分组树。
#[ctrl]
struct PongGroupCtrl;

/// 分组树。
#[utoipa::path(
    get,
    path = "/pong/group/tree",
    responses((status = OK, body = Ro<Vec<PongGroupTreeVo>>))
)]
#[debug_handler]
#[log_call]
pub async fn tree() -> Result<Json<Ro<Vec<PongGroupTreeVo>>>, CtrlError> {
    Ok(Json(PongGroupSvc::tree().await?))
}
