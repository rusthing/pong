use pong_api::dto::*;
use pong_api::vo::*;
use robotech::macros::feign;
use robotech::micro_svc::FeignApiClient;

/// 目标分组 CRUD 客户端。
#[feign]
pub struct PongGroupApiClient {
    client: FeignApiClient,
}

impl PongGroupApiClient {
    pub fn new(client: FeignApiClient) -> Self {
        Self { client }
    }
}
