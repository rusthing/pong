use robotech::macros::router;

#[router(routes [
    ("/pong/target-state", get(get_by_query_dto)),
    ("/pong/target-state/ex", get(get_ex_by_query_dto)),
    ("/pong/target-state/list", get(list_by_query_dto)),
    ("/pong/target-state/count", get(count_by_query_dto)),
    ("/pong/target-state/list-ex", get(list_ex_by_query_dto)),
    ("/pong/target-state/page", get(page_by_query_dto)),
    ("/pong/target-state/page-ex", get(page_ex_by_query_dto)),
    ("/pong/target-state/search", get(search_by_condition)),
    ("/pong/target-state/search/ex", get(search_ex_by_condition)),
    ("/pong/target-state/search/list", get(search_list)),
    ("/pong/target-state/search/list-ex", get(search_list_ex)),
    ("/pong/target-state/search/page", get(search_page)),
    ("/pong/target-state/search/page-ex", get(search_page_ex)),
    ("/pong/target-state/ex/{id}", get(get_ex_by_id)),
    ("/pong/target-state/search/ex/{id}", get(search_ex_by_id)),
    ("/pong/target-state/search/{id}", get(search_by_id)),
    ("/pong/target-state/{id}", get(get_by_id)),
])]
struct PongTargetStateRouter;
