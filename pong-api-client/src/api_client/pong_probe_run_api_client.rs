use pong_api::dto::*;
use pong_api::vo::*;
use robotech::macros::feign;
use robotech::micro_svc::FeignApiClient;

/// 探测历史只读客户端。
#[feign]
pub struct PongProbeRunApiClient {
    client: FeignApiClient,
}

impl PongProbeRunApiClient {
    pub fn new(client: FeignApiClient) -> Self {
        Self { client }
    }
}
