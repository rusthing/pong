//! # Pong 网络拨测服务
//!
//! 持续探测 ICMP/TCP/HTTP/DNS/TLS 目标，并把连续失败与恢复可靠同步到报警中心。
//! 分层与 robotech 业务服务保持一致：`config / probe / dao / svc / wkr / web`。

pub mod config;
pub mod dao;
pub mod probe;
pub mod svc;
pub mod utils;
pub mod web;
pub mod wkr;

pub use pong_api::*;

/// # 契约门禁：代码注册的路由 vs `data/route.jsonl` 声明
///
/// 判定与报错文案在框架里（`robotech::web::assert_route_declarations`），13 个
/// 服务共用一份实现。放在 `src/` 下的单元测试里：`ROUTE_SPEC_SLICE` 是
/// `distributed_slice` 静态，不随 rlib 链接进集成测试二进制，放 `tests/` 会
/// 让 `collect_route_specs()` 返回空集、门禁永远通过。
#[cfg(test)]
mod contract_gate {
    /// 路由路径前缀；与 `data/meta.jsonl` 里的 `svc`（登记归属）不是一回事
    const SERVICE: &str = "pong";

    #[test]
    fn 路由声明与代码注册双向相等() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/route.jsonl");
        let declared =
            std::fs::read_to_string(path).unwrap_or_else(|error| panic!("读取 {path}：{error}"));
        robotech::web::assert_route_declarations(SERVICE, &declared);
    }
}
