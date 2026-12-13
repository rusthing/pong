//! HTTP 探测：有限响应体、状态码/正文断言与脱敏结果。

use crate::probe::config::HttpConfig;
use crate::probe::outcome::ProbeOutcome;
use crate::probe_json;
use anyhow::anyhow;
use regex::Regex;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

/// 响应体最多保留 1 MiB（解压后的字节）。
const MAX_RESPONSE_BODY_BYTES: usize = 1024 * 1024;
/// 自动跟随重定向时的最大次数。
const MAX_REDIRECTS: usize = 10;
/// 脱敏标记；扫描替换结果时不会再次匹配标记本身。
const REDACTED: &str = "[REDACTED]";

/// 执行一次 HTTP 探测。
///
/// 普通网络错误均转换为 [`ProbeOutcome::error`]；只有 URL、方法、请求头、
/// 正则或 Client 构建等配置/编程错误才返回 `Err`，且错误链不包含请求头值。
pub async fn probe_http(
    config: &HttpConfig,
    secret_headers: &BTreeMap<String, String>,
    timeout: Duration,
) -> anyhow::Result<ProbeOutcome> {
    let started = Instant::now();
    let method = config.method.trim().to_ascii_uppercase();
    let method = reqwest::Method::from_bytes(method.as_bytes())
        .map_err(|_| anyhow!("HTTP 请求方法不合法"))?;
    let url = reqwest::Url::parse(&config.url).map_err(|_| anyhow!("HTTP URL 不合法"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(anyhow!("HTTP URL 只允许 http/https"));
    }

    let status_patterns = config
        .expected_status
        .iter()
        .map(|raw| parse_status_pattern(raw).ok_or_else(|| anyhow!("HTTP 期望状态码配置不合法")))
        .collect::<anyhow::Result<Vec<_>>>()?;
    let body_regex = config
        .body_regex
        .as_deref()
        .filter(|pattern| !pattern.is_empty())
        .map(|pattern| Regex::new(pattern).map_err(|_| anyhow!("HTTP 正文正则配置不合法")))
        .transpose()?;

    let mut merged_headers: Vec<(&str, &str)> = config
        .headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    // HTTP 头名大小写不敏感。先移除同名普通头，避免无效的普通头值在秘密头
    // 覆盖之前导致构建失败。
    for (name, value) in secret_headers {
        merged_headers.retain(|(ordinary_name, _)| !ordinary_name.eq_ignore_ascii_case(name));
        merged_headers.push((name.as_str(), value.as_str()));
    }
    let redactor = SecretRedactor::from_values(merged_headers.iter().map(|(_, value)| *value));
    let mut headers = HeaderMap::new();
    for (name, value) in merged_headers {
        let name = HeaderName::from_bytes(name.as_bytes())
            .map_err(|_| anyhow!("HTTP 请求头名称或值不合法"))?;
        let value =
            HeaderValue::from_str(value).map_err(|_| anyhow!("HTTP 请求头名称或值不合法"))?;
        headers.insert(name, value);
    }

    let effective_timeout = config
        .max_response_ms
        .map_or(timeout, |max_ms| timeout.min(Duration::from_millis(max_ms)));
    let client = reqwest::Client::builder()
        .default_headers(headers)
        .redirect(if config.follow_redirects {
            reqwest::redirect::Policy::limited(MAX_REDIRECTS)
        } else {
            reqwest::redirect::Policy::none()
        })
        .danger_accept_invalid_certs(!config.verify_tls)
        .timeout(effective_timeout)
        .pool_max_idle_per_host(0)
        .build()
        .map_err(|_| anyhow!("无法构建 HTTP 客户端"))?;

    let mut request = client.request(method.clone(), url);
    if let Some(body) = config.body.as_deref() {
        request = request.body(body.to_string());
    }
    let request = request
        .build()
        .map_err(|_| anyhow!("HTTP 请求配置不合法"))?;

    let mut detail = base_detail(&config.url, method.as_str(), &redactor);
    match client.execute(request).await {
        Ok(response) => {
            let status = response.status();
            let final_url = redactor.redact(response.url().as_str());
            detail.insert("url".to_string(), Value::String(final_url));
            detail.insert(
                "statusCode".to_string(),
                Value::Number(status.as_u16().into()),
            );

            let mut response = response;
            let mut body_bytes = Vec::new();
            let mut truncated = false;
            loop {
                match response.chunk().await {
                    Ok(Some(chunk)) => {
                        let remaining = MAX_RESPONSE_BODY_BYTES.saturating_sub(body_bytes.len());
                        if chunk.len() > remaining {
                            body_bytes.extend_from_slice(&chunk[..remaining]);
                            truncated = true;
                            break;
                        }
                        body_bytes.extend_from_slice(&chunk);
                    }
                    Ok(None) => break,
                    Err(error) => {
                        let duration_ms = elapsed_ms(started);
                        let response_bytes = body_bytes.len() as u64;
                        let excerpt = build_excerpt(
                            &String::from_utf8_lossy(&body_bytes),
                            config.body_excerpt_chars,
                            &redactor,
                        );
                        detail.insert("bodyExcerpt".to_string(), Value::String(excerpt));
                        detail.insert("truncated".to_string(), Value::Bool(truncated));
                        let metrics = probe_json!(
                            "durationMs": duration_ms,
                            "statusCode": status.as_u16(),
                            "responseBytes": response_bytes
                        );
                        return Ok(ProbeOutcome::error(
                            duration_ms,
                            metrics,
                            detail,
                            classify_network_error(&error),
                            redactor.redact(&network_error_message(&error)),
                        ));
                    }
                }
            }

            let response_bytes = body_bytes.len() as u64;
            let body = String::from_utf8_lossy(&body_bytes);
            let excerpt = build_excerpt(&body, config.body_excerpt_chars, &redactor);
            detail.insert("bodyExcerpt".to_string(), Value::String(excerpt));
            detail.insert("truncated".to_string(), Value::Bool(truncated));

            let mut assertions = Vec::new();
            let status_passed = status_patterns.is_empty()
                || status_patterns
                    .iter()
                    .any(|pattern| pattern.matches(status.as_u16()));
            assertions.push(json!({
                "type": "status",
                "passed": status_passed,
            }));

            let mut failure_reasons = Vec::new();
            if !status_passed {
                failure_reasons.push(format!("状态码 {} 不匹配", status.as_u16()));
            }

            for (index, expected) in config.body_contains.iter().enumerate() {
                let passed = body.contains(expected);
                assertions.push(json!({
                    "type": "bodyContains",
                    "index": index,
                    "passed": passed,
                }));
                if !passed {
                    failure_reasons.push(format!("正文包含断言 #{} 失败", index + 1));
                }
            }

            for (index, forbidden) in config.body_not_contains.iter().enumerate() {
                let passed = !body.contains(forbidden);
                assertions.push(json!({
                    "type": "bodyNotContains",
                    "index": index,
                    "passed": passed,
                }));
                if !passed {
                    failure_reasons.push(format!("正文不包含断言 #{} 失败", index + 1));
                }
            }

            if let Some(regex) = body_regex.as_ref() {
                let passed = regex.is_match(&body);
                assertions.push(json!({
                    "type": "bodyRegex",
                    "passed": passed,
                }));
                if !passed {
                    failure_reasons.push("正文正则断言失败".to_string());
                }
            }

            let all_passed = failure_reasons.is_empty();
            detail.insert("assertions".to_string(), Value::Array(assertions));
            let duration_ms = elapsed_ms(started);
            let metrics = probe_json!(
                "durationMs": duration_ms,
                "statusCode": status.as_u16(),
                "responseBytes": response_bytes
            );

            if all_passed {
                Ok(ProbeOutcome::healthy(duration_ms, metrics, detail))
            } else {
                let error_msg = redactor.redact(&failure_reasons.join("；"));
                Ok(ProbeOutcome::unhealthy(
                    duration_ms,
                    metrics,
                    detail,
                    "assertion",
                    error_msg,
                ))
            }
        }
        Err(error) => {
            let duration_ms = elapsed_ms(started);
            let error_kind = classify_network_error(&error);
            let error_msg = redactor.redact(&network_error_message(&error));
            let metrics = probe_json!(
                "durationMs": duration_ms,
                "statusCode": Option::<u16>::None,
                "responseBytes": 0u64
            );
            Ok(ProbeOutcome::error(
                duration_ms,
                metrics,
                detail,
                error_kind,
                error_msg,
            ))
        }
    }
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn base_detail(
    url: &str,
    method: &str,
    redactor: &SecretRedactor,
) -> serde_json::Map<String, Value> {
    probe_json!(
        "url": redactor.redact(url),
        "method": redactor.redact(method),
        "statusCode": Option::<u16>::None,
        "bodyExcerpt": "",
        "truncated": false,
        "assertions": Vec::<Value>::new()
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatusPattern {
    Exact(u16),
    Range(u16, u16),
    Family(u16),
}

impl StatusPattern {
    fn matches(self, status: u16) -> bool {
        match self {
            Self::Exact(expected) => status == expected,
            Self::Range(start, end) => (start..=end).contains(&status),
            Self::Family(family) => status / 100 == family,
        }
    }
}

fn parse_status_pattern(raw: &str) -> Option<StatusPattern> {
    let value = raw.trim();
    if let Some((start, end)) = value.split_once("..").or_else(|| value.split_once('-')) {
        let start = start.trim().parse::<u16>().ok()?;
        let end = end.trim().parse::<u16>().ok()?;
        if (100..=599).contains(&start) && start <= end && (100..=599).contains(&end) {
            return Some(StatusPattern::Range(start, end));
        }
        return None;
    }

    let lowercase = value.to_ascii_lowercase();
    if let Some(family) = lowercase.strip_suffix("xx") {
        return match family {
            "1" => Some(StatusPattern::Family(1)),
            "2" => Some(StatusPattern::Family(2)),
            "3" => Some(StatusPattern::Family(3)),
            "4" => Some(StatusPattern::Family(4)),
            "5" => Some(StatusPattern::Family(5)),
            _ => None,
        };
    }

    let status = value.parse::<u16>().ok()?;
    (100..=599)
        .contains(&status)
        .then_some(StatusPattern::Exact(status))
}

/// 仅在内部用于选择类别，绝不把原始错误文本写入结果。
fn classify_network_error(error: &reqwest::Error) -> &'static str {
    if error.is_timeout() {
        return "timeout";
    }

    let mut parts = Vec::new();
    let mut source = Some(error as &dyn std::error::Error);
    while let Some(current) = source {
        parts.push(current.to_string().to_ascii_lowercase());
        source = current.source();
    }
    let chain = parts.join(" | ");

    if [
        "tls",
        "rustls",
        "ssl",
        "certificate",
        "handshake",
        "hostname verification",
    ]
    .iter()
    .any(|needle| chain.contains(needle))
    {
        return "tls";
    }
    if [
        "dns",
        "resolve",
        "lookup",
        "no such host",
        "name or service not known",
        "nodename nor servname",
        "failed to lookup address",
    ]
    .iter()
    .any(|needle| chain.contains(needle))
    {
        return "dns";
    }
    "network"
}

fn network_error_message(error: &reqwest::Error) -> String {
    match classify_network_error(error) {
        "timeout" => "HTTP 探测超时".to_string(),
        "dns" => "HTTP 域名解析失败".to_string(),
        "tls" => "HTTP TLS 握手或证书校验失败".to_string(),
        _ => "HTTP 连接或响应传输失败".to_string(),
    }
}

/// 先扫描完整的有限正文，再按字符截断，避免截断边界留下半段敏感值。
/// 替换过程是单步扫描，不会递归处理 `[REDACTED]` 标记。
fn build_excerpt(body: &str, max_chars: usize, redactor: &SecretRedactor) -> String {
    if max_chars == 0 {
        return String::new();
    }
    redactor.redact(body).chars().take(max_chars).collect()
}

struct SecretRedactor {
    values: Vec<String>,
    candidates_by_first_char: HashMap<char, Vec<usize>>,
}

impl SecretRedactor {
    #[cfg(test)]
    fn new(secret_headers: &BTreeMap<String, String>) -> Self {
        Self::from_values(secret_headers.values().map(String::as_str))
    }

    fn from_values<'a>(values: impl IntoIterator<Item = &'a str>) -> Self {
        let mut redacted_values = Vec::new();
        for value in values {
            if !value.is_empty() {
                redacted_values.push(value.to_string());
            }
            let trimmed = value.trim();
            if !trimmed.is_empty() && trimmed != value {
                redacted_values.push(trimmed.to_string());
            }
        }
        let mut values = redacted_values;
        values.sort_by_key(|value| std::cmp::Reverse(value.chars().count()));
        values.dedup();
        let mut candidates_by_first_char = HashMap::new();
        for (index, value) in values.iter().enumerate() {
            if let Some(first) = value.chars().next() {
                candidates_by_first_char
                    .entry(first)
                    .or_insert_with(Vec::new)
                    .push(index);
            }
        }
        Self {
            values,
            candidates_by_first_char,
        }
    }

    fn redact(&self, text: &str) -> String {
        if self.values.is_empty() {
            return text.to_string();
        }

        let mut output = String::with_capacity(text.len());
        let mut rest = text;
        while !rest.is_empty() {
            let ch = rest.chars().next().expect("非空字符串必有首字符");
            // 同一起点优先替换最长值，避免重叠秘密留下后半段。
            let matched_len = self
                .candidates_by_first_char
                .get(&ch)
                .into_iter()
                .flatten()
                .map(|index| self.values[*index].as_str())
                .filter(|secret| rest.starts_with(secret))
                .map(str::len)
                .max();
            if let Some(len) = matched_len {
                output.push_str(REDACTED);
                rest = &rest[len..];
            } else {
                output.push(ch);
                rest = &rest[ch.len_utf8()..];
            }
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dic::ProbeStatus;
    use axum::Router;
    use axum::http::HeaderMap as AxumHeaderMap;
    use axum::response::Redirect;
    use axum::routing::{get, post};
    use std::collections::BTreeSet;
    use tokio::net::TcpListener;

    fn config(base_url: &str, path: &str) -> HttpConfig {
        HttpConfig {
            version: 1,
            url: format!("{base_url}{path}"),
            method: "GET".to_string(),
            headers: BTreeMap::new(),
            secret_headers: BTreeSet::new(),
            body: None,
            follow_redirects: true,
            verify_tls: true,
            expected_status: vec!["200".to_string()],
            body_contains: Vec::new(),
            body_not_contains: Vec::new(),
            body_regex: None,
            max_response_ms: None,
            body_excerpt_chars: 500,
        }
    }

    async fn spawn_server() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let app = Router::new()
            .route("/ok", get(|| async { "hello probe world" }))
            .route(
                "/missing",
                get(|| async { (axum::http::StatusCode::NOT_FOUND, "missing needle body") }),
            )
            .route("/redirect", get(|| async { Redirect::to("/final") }))
            .route("/final", get(|| async { "final destination" }))
            .route("/echo-secret", get(echo_secret))
            .route("/echo-body", post(echo_body))
            .route("/large", get(large_body))
            .route("/slow", get(slow_body));
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        format!("http://{address}")
    }

    async fn echo_secret(headers: AxumHeaderMap) -> String {
        let secret = headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("missing");
        let ordinary = headers
            .get("x-ordinary")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("missing");
        format!(
            "secret_match={secret_match};ordinary_match={ordinary_match};authorization={secret};x-ordinary={ordinary}",
            secret_match = secret == "Bearer super-secret-token",
            ordinary_match = ordinary == "ordinary-echo-value"
        )
    }

    async fn echo_body(body: String) -> String {
        body
    }

    async fn large_body() -> String {
        "x".repeat(MAX_RESPONSE_BODY_BYTES + 32 * 1024)
    }

    async fn slow_body() -> &'static str {
        tokio::time::sleep(Duration::from_secs(2)).await;
        "too late"
    }

    #[tokio::test]
    async fn success_checks_status_and_contains_body() {
        let base = spawn_server().await;
        let mut config = config(&base, "/ok");
        config.expected_status = vec!["200-399".to_string()];
        config.body_contains = vec!["hello probe".to_string()];
        config.body_not_contains = vec!["unexpected".to_string()];
        config.body_regex = Some("^hello probe world$".to_string());

        let outcome = probe_http(&config, &BTreeMap::new(), Duration::from_secs(3))
            .await
            .unwrap();

        assert_eq!(outcome.status, ProbeStatus::Healthy);
        assert_eq!(outcome.error_kind, None);
        assert_eq!(outcome.metrics["statusCode"], 200);
        assert!(outcome.metrics["responseBytes"].as_u64().unwrap() > 0);
        assert!(outcome.metrics["durationMs"].is_number());
        assert_eq!(outcome.detail["statusCode"], 200);
        assert_eq!(outcome.detail["truncated"], false);
        assert!(
            outcome.detail["bodyExcerpt"]
                .as_str()
                .unwrap()
                .contains("hello probe world")
        );
        assert!(
            outcome.detail["assertions"]
                .as_array()
                .unwrap()
                .iter()
                .all(|assertion| assertion["passed"] == true)
        );
    }

    #[tokio::test]
    async fn aggregates_status_and_all_body_assertion_failures() {
        let base = spawn_server().await;
        let mut config = config(&base, "/missing");
        config.body_contains = vec!["present".to_string()];
        config.body_not_contains = vec!["missing".to_string()];
        config.body_regex = Some("^present$".to_string());

        let outcome = probe_http(&config, &BTreeMap::new(), Duration::from_secs(3))
            .await
            .unwrap();

        assert_eq!(outcome.status, ProbeStatus::Unhealthy);
        assert_eq!(outcome.error_kind.as_deref(), Some("assertion"));
        assert_eq!(outcome.metrics["statusCode"], 404);
        assert_eq!(outcome.detail["statusCode"], 404);
        let assertions = outcome.detail["assertions"].as_array().unwrap();
        assert_eq!(assertions.len(), 4);
        assert!(
            assertions
                .iter()
                .all(|assertion| assertion["passed"] == false)
        );
        let message = outcome.error_msg.unwrap();
        assert!(message.contains("状态码"));
        assert!(message.contains("包含断言"));
        assert!(message.contains("不包含断言"));
        assert!(message.contains("正则断言"));
    }

    #[tokio::test]
    async fn follows_redirects_and_reports_final_url() {
        let base = spawn_server().await;
        let mut config = config(&base, "/redirect");
        config.body_contains = vec!["final destination".to_string()];

        let followed = probe_http(&config, &BTreeMap::new(), Duration::from_secs(3))
            .await
            .unwrap();
        assert_eq!(followed.status, ProbeStatus::Healthy);
        assert!(followed.detail["url"].as_str().unwrap().ends_with("/final"));

        config.follow_redirects = false;
        config.expected_status = vec!["303".to_string()];
        config.body_contains.clear();
        let not_followed = probe_http(&config, &BTreeMap::new(), Duration::from_secs(3))
            .await
            .unwrap();
        assert_eq!(not_followed.status, ProbeStatus::Healthy);
        assert!(
            not_followed.detail["url"]
                .as_str()
                .unwrap()
                .ends_with("/redirect")
        );
    }

    #[tokio::test]
    async fn echoed_secret_is_redacted_from_failed_outcome() {
        let base = spawn_server().await;
        let mut config = config(&base, "/echo-secret");
        // 同名普通头应被秘密头覆盖；这里故意放入不同值。
        config
            .headers
            .insert("X-Ordinary".to_string(), "ordinary-echo-value".to_string());
        config.headers.insert(
            "Authorization".to_string(),
            "Bearer ordinary-value".to_string(),
        );
        config.expected_status = vec!["201".to_string()];
        config.body_contains = vec!["not-present".to_string()];
        let secrets = BTreeMap::from([(
            "authorization".to_string(),
            "Bearer super-secret-token".to_string(),
        )]);

        let outcome = probe_http(&config, &secrets, Duration::from_secs(3))
            .await
            .unwrap();

        assert_eq!(outcome.status, ProbeStatus::Unhealthy);
        let rendered = format!("{outcome:?}");
        assert!(!rendered.contains("super-secret-token"));
        assert!(!rendered.contains("Bearer super-secret"));
        assert!(!rendered.contains("ordinary-echo-value"));
        assert!(!rendered.contains("Bearer ordinary-value"));
        let excerpt = outcome.detail["bodyExcerpt"].as_str().unwrap();
        assert!(excerpt.contains("secret_match=true"));
        assert!(excerpt.contains("ordinary_match=true"));
        assert!(excerpt.contains(REDACTED));
        assert!(!outcome.error_msg.unwrap().contains("super-secret-token"));
    }

    #[tokio::test]
    async fn post_method_and_body_are_sent() {
        let base = spawn_server().await;
        let mut config = config(&base, "/echo-body");
        config.method = "POST".to_string();
        config.body = Some("request-payload".to_string());
        config.body_contains = vec!["request-payload".to_string()];

        let outcome = probe_http(&config, &BTreeMap::new(), Duration::from_secs(3))
            .await
            .unwrap();

        assert_eq!(outcome.status, ProbeStatus::Healthy);
        assert_eq!(outcome.detail["method"], "POST");
        assert_eq!(outcome.detail["bodyExcerpt"], "request-payload");
    }

    #[tokio::test]
    async fn response_body_is_capped_and_marked_truncated_without_failure() {
        let base = spawn_server().await;
        let mut config = config(&base, "/large");
        config.body_excerpt_chars = 16;

        let outcome = probe_http(&config, &BTreeMap::new(), Duration::from_secs(5))
            .await
            .unwrap();

        assert_eq!(outcome.status, ProbeStatus::Healthy);
        assert_eq!(outcome.detail["truncated"], true);
        assert_eq!(
            outcome.metrics["responseBytes"].as_u64().unwrap(),
            MAX_RESPONSE_BODY_BYTES as u64
        );
        assert_eq!(
            outcome.detail["bodyExcerpt"]
                .as_str()
                .unwrap()
                .chars()
                .count(),
            16
        );
    }

    #[tokio::test]
    async fn response_timeout_is_an_error_outcome_not_err_result() {
        let base = spawn_server().await;
        let mut config = config(&base, "/slow");
        config.max_response_ms = Some(100);

        let started = Instant::now();
        let outcome = probe_http(&config, &BTreeMap::new(), Duration::from_secs(3))
            .await
            .unwrap();

        assert_eq!(outcome.status, ProbeStatus::Error);
        assert_eq!(outcome.error_kind.as_deref(), Some("timeout"));
        assert!(started.elapsed() < Duration::from_secs(1));
        assert!(!outcome.error_msg.unwrap().is_empty());
    }

    #[test]
    fn status_patterns_support_exact_ranges_and_families() {
        assert_eq!(parse_status_pattern("200"), Some(StatusPattern::Exact(200)));
        assert_eq!(
            parse_status_pattern("200-399"),
            Some(StatusPattern::Range(200, 399))
        );
        assert_eq!(
            parse_status_pattern("200..399"),
            Some(StatusPattern::Range(200, 399))
        );
        assert!(parse_status_pattern("200-399").unwrap().matches(399));
        assert!(!parse_status_pattern("200-399").unwrap().matches(400));
        assert!(parse_status_pattern("2XX").unwrap().matches(299));
        assert!(!parse_status_pattern("2xx").unwrap().matches(300));
        assert_eq!(parse_status_pattern("600"), None);
    }

    #[test]
    fn excerpt_is_utf8_safe_char_limited_and_does_not_split_secret() {
        let redactor = SecretRedactor::new(&BTreeMap::from([(
            "x-secret".to_string(),
            "秘密".to_string(),
        )]));
        let excerpt = build_excerpt("12345678秘密尾", 9, &redactor);
        assert_eq!(excerpt.chars().count(), 9);
        assert!(!excerpt.contains("秘密"));
        assert!(excerpt.starts_with("12345678"));

        let no_secrets = SecretRedactor::new(&BTreeMap::new());
        assert_eq!(build_excerpt("你好世界", 2, &no_secrets), "你好");
    }
}
