//! # 统一探测结果
//!
//! 协议执行器只描述“看到了什么”，连续失败/恢复与报警动作由状态机决定。

use crate::dic::ProbeStatus;
use serde_json::{Map, Value};

/// 一次实际探测的规范化结果。
#[derive(Debug, Clone, PartialEq)]
pub struct ProbeOutcome {
    /// 健康、断言/质量异常或执行错误。
    pub status: ProbeStatus,
    /// 总耗时。
    pub duration_ms: u64,
    /// 数值指标；JSON 值仅允许数字、字符串、布尔或 null。
    pub metrics: Value,
    /// 协议详情、断言结果或脱敏摘要。
    pub detail: Value,
    /// 稳定错误类别，如 timeout / dns / permission / assertion / tls。
    pub error_kind: Option<String>,
    /// 可展示错误摘要，禁止包含秘密请求头。
    pub error_msg: Option<String>,
}

impl ProbeOutcome {
    /// 构造结果并保证指标/详情是 JSON 对象。
    pub fn new(
        status: ProbeStatus,
        duration_ms: u64,
        metrics: Map<String, Value>,
        detail: Map<String, Value>,
        error_kind: Option<&str>,
        error_msg: Option<String>,
    ) -> Self {
        Self {
            status,
            duration_ms,
            metrics: Value::Object(metrics),
            detail: Value::Object(detail),
            error_kind: error_kind.map(str::to_string),
            error_msg,
        }
    }

    /// 健康结果。
    pub fn healthy(
        duration_ms: u64,
        metrics: Map<String, Value>,
        detail: Map<String, Value>,
    ) -> Self {
        Self::new(
            ProbeStatus::Healthy,
            duration_ms,
            metrics,
            detail,
            None,
            None,
        )
    }

    /// 目标可达但不满足断言或质量阈值。
    pub fn unhealthy(
        duration_ms: u64,
        metrics: Map<String, Value>,
        detail: Map<String, Value>,
        error_kind: &str,
        error_msg: String,
    ) -> Self {
        Self::new(
            ProbeStatus::Unhealthy,
            duration_ms,
            metrics,
            detail,
            Some(error_kind),
            Some(error_msg),
        )
    }

    /// 未能完成探测。
    pub fn error(
        duration_ms: u64,
        metrics: Map<String, Value>,
        detail: Map<String, Value>,
        error_kind: &str,
        error_msg: String,
    ) -> Self {
        Self::new(
            ProbeStatus::Error,
            duration_ms,
            metrics,
            detail,
            Some(error_kind),
            Some(error_msg),
        )
    }

    /// 序列化指标。
    pub fn metrics_json(&self) -> String {
        self.metrics.to_string()
    }

    /// 序列化详情。
    pub fn detail_json(&self) -> String {
        self.detail.to_string()
    }
}

/// 便捷创建 JSON 对象。
#[macro_export]
macro_rules! probe_json {
    ($($key:literal : $value:expr),* $(,)?) => {{
        let mut map = serde_json::Map::new();
        $(map.insert($key.to_string(), serde_json::to_value($value).unwrap_or(serde_json::Value::Null));)*
        map
    }};
}
