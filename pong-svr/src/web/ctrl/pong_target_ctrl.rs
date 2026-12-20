use robotech::cst::user_id_cst::SYS_OPERATOR_USER_ID;
use robotech::macros::ctrl;

use crate::dto::{
    PongRunPageDto, PongTargetEnabledDto, PongTargetRunDto, PongTargetSilenceDto,
    PongTargetTestDraftDto, PongTargetTestDto,
};
use crate::svc::PongProbeExecSvc;
use crate::vo::{
    PongOverviewVo, PongProbeResultVo, PongProbeRunVo, PongScanConfigVo, PongTargetListItemVo,
};

/// 拨测目标 CRUD；状态只在列表/状态接口只读展示。
#[ctrl]
struct PongTargetCtrl;

fn operator(headers: &HeaderMap) -> u64 {
    get_current_user_id(headers)
        .map(|id| id.0)
        .unwrap_or(SYS_OPERATOR_USER_ID)
}

/// 立即执行。
#[utoipa::path(post, path = "/pong/target/run", request_body = PongTargetRunDto, responses((status = OK, body = Ro<Vec<PongProbeResultVo>>)))]
#[debug_handler]
#[log_call]
pub async fn run(
    headers: HeaderMap,
    Json(dto): Json<PongTargetRunDto>,
) -> Result<Json<Ro<Vec<PongProbeResultVo>>>, CtrlError> {
    Ok(Json(
        PongProbeExecSvc::run_now(&dto.ids, operator(&headers)).await?,
    ))
}

/// 已保存目标试跑。
#[utoipa::path(post, path = "/pong/target/test", request_body = PongTargetTestDto, responses((status = OK, body = Ro<PongProbeResultVo>)))]
#[debug_handler]
#[log_call]
pub async fn test(
    Json(dto): Json<PongTargetTestDto>,
) -> Result<Json<Ro<PongProbeResultVo>>, CtrlError> {
    Ok(Json(PongProbeExecSvc::test_saved(dto.id.0).await?))
}

/// 草稿试跑，不写状态、历史或报警。
#[utoipa::path(post, path = "/pong/target/test-draft", request_body = PongTargetTestDraftDto, responses((status = OK, body = Ro<PongProbeResultVo>)))]
#[debug_handler]
#[log_call]
pub async fn test_draft(
    #[skip_log] Json(dto): Json<PongTargetTestDraftDto>,
) -> Result<Json<Ro<PongProbeResultVo>>, CtrlError> {
    Ok(Json(PongProbeExecSvc::test_draft(dto).await?))
}

/// 行内启停。
#[utoipa::path(post, path = "/pong/target/enabled", request_body = PongTargetEnabledDto, responses((status = OK, body = Ro<PongTargetVo>)))]
#[debug_handler]
#[log_call]
pub async fn enabled(
    headers: HeaderMap,
    Json(dto): Json<PongTargetEnabledDto>,
) -> Result<Json<Ro<PongTargetVo>>, CtrlError> {
    Ok(Json(
        PongTargetSvc::set_enabled(dto.id.0, dto.enabled, operator(&headers)).await?,
    ))
}

/// 设置/取消静默。
#[utoipa::path(post, path = "/pong/target/silence", request_body = PongTargetSilenceDto, responses((status = OK, body = Ro<PongTargetVo>)))]
#[debug_handler]
#[log_call]
pub async fn silence(
    Json(dto): Json<PongTargetSilenceDto>,
) -> Result<Json<Ro<PongTargetVo>>, CtrlError> {
    let until = if dto.cancel {
        None
    } else {
        Some(dto.silence_until_ms)
    };
    Ok(Json(PongProbeExecSvc::silence(dto.id.0, until).await?))
}

/// 按分组树分页。
#[utoipa::path(get, path = "/pong/target/page-by-group", responses((status = OK, body = Ro<PageRx<PongTargetListItemVo>>)))]
#[debug_handler]
#[log_call]
pub async fn page_by_group(
    Query(dto): Query<crate::dto::PongTargetPageDto>,
) -> Result<Json<Ro<PageRx<PongTargetListItemVo>>>, CtrlError> {
    Ok(Json(PongProbeExecSvc::page_by_group(dto).await?))
}

/// 按分组树 + 通用检索参数分页。
#[utoipa::path(get, path = "/pong/target/search/page-by-group", responses((status = OK, body = Ro<PageRx<PongTargetListItemVo>>)))]
#[debug_handler]
#[log_call]
pub async fn search_page_by_group(
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Ro<PageRx<PongTargetListItemVo>>>, CtrlError> {
    let params = robotech::dao::SearchParams::from_query(&query);
    Ok(Json(PongProbeExecSvc::search_page_by_group(params).await?))
}

/// 总览。
#[utoipa::path(get, path = "/pong/target/overview", responses((status = OK, body = Ro<PongOverviewVo>)))]
#[debug_handler]
#[log_call]
pub async fn overview() -> Result<Json<Ro<PongOverviewVo>>, CtrlError> {
    Ok(Json(PongProbeExecSvc::overview().await?))
}

/// 扫描周期与默认值。
#[utoipa::path(get, path = "/pong/target/scan-config", responses((status = OK, body = Ro<PongScanConfigVo>)))]
#[debug_handler]
#[log_call]
pub async fn scan_config() -> Result<Json<Ro<PongScanConfigVo>>, CtrlError> {
    let config = crate::config::get_app_config()
        .map(|app| app.pong.clone())
        .unwrap_or_default();
    Ok(Json(Ro::success("查询成功".to_string()).extra(Some(
        PongScanConfigVo {
            scan_tick_ms: config.scan_tick_ms,
            history_retention_days: config.history_retention_days,
            default_fail_threshold: 3,
            default_recover_threshold: 2,
        },
    ))))
}

/// 历史分页与时间范围筛选。
#[utoipa::path(get, path = "/pong/target/runs", responses((status = OK, body = Ro<PageRx<PongProbeRunVo>>)))]
#[debug_handler]
#[log_call]
pub async fn runs(
    Query(dto): Query<PongRunPageDto>,
) -> Result<Json<Ro<PageRx<PongProbeRunVo>>>, CtrlError> {
    Ok(Json(PongProbeExecSvc::page_runs(dto).await?))
}
