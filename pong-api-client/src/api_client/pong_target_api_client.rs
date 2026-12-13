use pong_api::dto::*;
use pong_api::vo::*;
use robotech::api::{PageRx, Ro};
use robotech::macros::feign;
use robotech::micro_svc::FeignApiClient;

/// 拨测目标 CRUD 客户端。
#[feign]
pub struct PongTargetApiClient {
    client: FeignApiClient,
}

impl PongTargetApiClient {
    pub fn new(client: FeignApiClient) -> Self {
        Self { client }
    }

    /// 立即执行一批目标。
    pub async fn run_now(
        &self,
        dto: &PongTargetRunDto,
        current_user_id: u64,
    ) -> Result<Ro<Vec<PongProbeResultVo>>, robotech::api_client::ApiClientError> {
        let headers = Self::build_headers(current_user_id, None)?;
        self.client
            .request(
                reqwest::Method::POST,
                "/pong/target/run",
                None,
                Some(dto),
                Some(&headers),
            )
            .await
    }

    /// 按已保存配置试跑。
    pub async fn test(
        &self,
        dto: &PongTargetTestDto,
    ) -> Result<Ro<PongProbeResultVo>, robotech::api_client::ApiClientError> {
        self.client
            .request(
                reqwest::Method::POST,
                "/pong/target/test",
                None,
                Some(dto),
                None,
            )
            .await
    }

    /// 草稿试跑。
    pub async fn test_draft(
        &self,
        dto: &PongTargetTestDraftDto,
    ) -> Result<Ro<PongProbeResultVo>, robotech::api_client::ApiClientError> {
        self.client
            .request(
                reqwest::Method::POST,
                "/pong/target/test-draft",
                None,
                Some(dto),
                None,
            )
            .await
    }

    /// 行内启停。
    pub async fn set_enabled(
        &self,
        dto: &PongTargetEnabledDto,
        current_user_id: u64,
    ) -> Result<Ro<PongTargetVo>, robotech::api_client::ApiClientError> {
        let headers = Self::build_headers(current_user_id, None)?;
        self.client
            .request(
                reqwest::Method::POST,
                "/pong/target/enabled",
                None,
                Some(dto),
                Some(&headers),
            )
            .await
    }

    /// 设置或取消静默。
    pub async fn silence(
        &self,
        dto: &PongTargetSilenceDto,
    ) -> Result<Ro<PongTargetVo>, robotech::api_client::ApiClientError> {
        self.client
            .request(
                reqwest::Method::POST,
                "/pong/target/silence",
                None,
                Some(dto),
                None,
            )
            .await
    }

    /// 服务端聚合概览。
    pub async fn overview(
        &self,
    ) -> Result<Ro<PongOverviewVo>, robotech::api_client::ApiClientError> {
        self.client
            .request::<(), PongOverviewVo>(
                reqwest::Method::GET,
                "/pong/target/overview",
                None,
                None,
                None,
            )
            .await
    }

    /// 历史分页。
    pub async fn runs(
        &self,
        query: &PongRunPageDto,
    ) -> Result<Ro<PageRx<PongProbeRunVo>>, robotech::api_client::ApiClientError> {
        self.client
            .request(
                reqwest::Method::GET,
                "/pong/target/runs",
                Some(query),
                None,
                None,
            )
            .await
    }
}
