//! 输出真实注册路由，供 adm perm-sync 的 `--code-routes pong-svr:<file>` 对账。
//! 每行格式为 `METHOD /path`，不连接数据库、配置中心或 Redis。

use pong_svr as _;

fn main() {
    let mut routes = robotech::web::collect_route_specs()
        .into_iter()
        .map(|spec| (spec.method.to_ascii_uppercase(), spec.template.to_string()))
        .collect::<Vec<_>>();
    routes.sort();
    for (method, path) in routes {
        println!("{method} {path}");
    }
}
