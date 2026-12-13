use robotech::macros::router;

/// 历史只开放查询；分页/时间筛选动作由目标控制器提供 `/pong/target/runs`。
#[router(routes [
    ("/pong/probe-run", get(get_by_query_dto)),
    ("/pong/probe-run/ex", get(get_ex_by_query_dto)),
    ("/pong/probe-run/list", get(list_by_query_dto)),
    ("/pong/probe-run/count", get(count_by_query_dto)),
    ("/pong/probe-run/list-ex", get(list_ex_by_query_dto)),
    ("/pong/probe-run/page", get(page_by_query_dto)),
    ("/pong/probe-run/page-ex", get(page_ex_by_query_dto)),
    ("/pong/probe-run/search", get(search_by_condition)),
    ("/pong/probe-run/search/ex", get(search_ex_by_condition)),
    ("/pong/probe-run/search/list", get(search_list)),
    ("/pong/probe-run/search/list-ex", get(search_list_ex)),
    ("/pong/probe-run/search/page", get(search_page)),
    ("/pong/probe-run/search/page-ex", get(search_page_ex)),
    ("/pong/probe-run/ex/{id}", get(get_ex_by_id)),
    ("/pong/probe-run/search/ex/{id}", get(search_ex_by_id)),
    ("/pong/probe-run/search/{id}", get(search_by_id)),
    ("/pong/probe-run/{id}", get(get_by_id)),
])]
struct PongProbeRunRouter;
