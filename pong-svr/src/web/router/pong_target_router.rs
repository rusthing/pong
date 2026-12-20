use robotech::macros::router;

/// 静态动作必须排在 `{id}` 之前。
#[router(crud, routes [
    ("/pong/target/run", post(run)),
    ("/pong/target/test", post(test)),
    ("/pong/target/test-draft", post(test_draft)),
    ("/pong/target/enabled", post(enabled)),
    ("/pong/target/silence", post(silence)),
    ("/pong/target/page-by-group", get(page_by_group)),
    ("/pong/target/search/page-by-group", get(search_page_by_group)),
    ("/pong/target/overview", get(overview)),
    ("/pong/target/scan-config", get(scan_config)),
    ("/pong/target/runs", get(runs)),
])]
struct PongTargetRouter;
