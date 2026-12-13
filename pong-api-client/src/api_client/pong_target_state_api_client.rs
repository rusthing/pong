use pong_api::dto::*;
use pong_api::vo::*;
use robotech::macros::feign;
use robotech::micro_svc::FeignApiClient;

/// 目标状态只读客户端。
#[feign]
pub struct PongTargetStateApiClient {
    client: FeignApiClient,
}

impl PongTargetStateApiClient {
    pub fn new(client: FeignApiClient) -> Self {
        Self { client }
    }
}
