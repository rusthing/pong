use robotech::macros::router;

#[router(crud, routes [
    ("/pong/group/tree", get(tree)),
])]
struct PongGroupRouter;
