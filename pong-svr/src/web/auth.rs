//! # 网关身份透传
//!
//! Pong 不自行校验令牌或权限点。生产环境只接受网关注入的 `X-User-Id`；
//! `dev` 固定为系统操作人 0，并覆盖客户端传入的任意身份。
//!
//! 只包业务路由（`ROUTER_LAYER_SLICE`）：契约面（`/{service}/openapi.json` 与
//! `authn` 模式的 Swagger UI）由框架在钩子之后合并，登录要求由网关判，服务侧不拦。

use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use linkme::distributed_slice;
use robotech::api::Ro;
use robotech::cst::user_id_cst::USER_ID_HEADER_NAME;
use robotech::web::ROUTER_LAYER_SLICE;

#[distributed_slice(ROUTER_LAYER_SLICE)]
static REQUIRE_IDENTITY_LAYER: fn(Router) -> Router = require_identity_layer;

fn require_identity_layer(router: Router) -> Router {
    router.route_layer(axum::middleware::from_fn(require_identity))
}

/// 校验或补齐身份头，未知路径不会被此中间件改写成 401。
pub async fn require_identity(mut request: Request, next: Next) -> Response {
    match identity_header(request.headers(), crate::config::is_dev_profile()) {
        Ok(value) => {
            request.headers_mut().insert(USER_ID_HEADER_NAME, value);
            next.run(request).await
        }
        Err(detail) => unauthorized(&detail),
    }
}

fn identity_header(headers: &HeaderMap, dev: bool) -> Result<HeaderValue, String> {
    if dev {
        return Ok(HeaderValue::from_static("0"));
    }
    let value = headers
        .get(USER_ID_HEADER_NAME)
        .ok_or_else(|| format!("请求头缺少 {USER_ID_HEADER_NAME}：Pong 只接受网关注入的身份"))?;
    let text = value
        .to_str()
        .map_err(|_| format!("请求头 {USER_ID_HEADER_NAME} 不是合法 ASCII 文本"))?;
    text.trim()
        .parse::<u64>()
        .map_err(|_| format!("请求头 {USER_ID_HEADER_NAME} 应为 u64，实际收到 {text:?}"))?;
    Ok(value.clone())
}

fn unauthorized(detail: &str) -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(Ro::<()>::warn("未登录或身份缺失".to_string()).detail(Some(detail.to_string()))),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(user_id: Option<&str>) -> HeaderMap {
        let mut map = HeaderMap::new();
        if let Some(user_id) = user_id {
            map.insert(USER_ID_HEADER_NAME, HeaderValue::from_str(user_id).unwrap());
        }
        map
    }

    #[test]
    fn dev_overrides_client_identity() {
        assert_eq!(identity_header(&headers(Some("123")), true).unwrap(), "0");
        assert_eq!(identity_header(&headers(None), true).unwrap(), "0");
    }

    #[test]
    fn prod_requires_valid_gateway_identity() {
        assert!(identity_header(&headers(None), false).is_err());
        assert!(identity_header(&headers(Some("abc")), false).is_err());
        assert!(identity_header(&headers(Some("")), false).is_err());
        assert_eq!(
            identity_header(&headers(Some("10086")), false).unwrap(),
            "10086"
        );
    }
}
