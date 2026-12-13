//! 防止 API client 初始化/热更新日志泄露认证配置和数据库口令。

use std::collections::HashMap;
use std::io::{self, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use alarm_api_client::setup_alarm_api_client;
use jobx_api_client::setup_jobx_api_client;
use robotech::api_client::{ApiAuthStrategy, ApiClientConfig};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;

const API_TOKEN: &str = "pong-log-test-token-7f6a";
const BASIC_PASSWORD: &str = "pong-log-test-basic-password";
const BEARER_PRIVATE_KEY: &str = "pong-log-test-bearer-private-key";
const DB_PASSWORD: &str = "pong-log-test-db-password";

#[derive(Clone, Default)]
struct SharedBuffer(Arc<Mutex<Vec<u8>>>);

impl SharedBuffer {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

struct BufferWriter(SharedBuffer);

impl Write for BufferWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for SharedBuffer {
    type Writer = BufferWriter;

    fn make_writer(&'a self) -> Self::Writer {
        BufferWriter(self.clone())
    }
}

fn api_configs() -> HashMap<String, ApiClientConfig> {
    let simple = |auth| ApiClientConfig::Simple {
        base_url: "http://127.0.0.1:9".to_string(),
        auth: Some(auth),
        timeout: Duration::from_millis(50),
    };
    HashMap::from([
        (
            "alarm".to_string(),
            simple(ApiAuthStrategy::Bearer {
                algorithm: "ES256".to_string(),
                private_key: BEARER_PRIVATE_KEY.to_string(),
                sub: "0".to_string(),
                iss: "pong-test".to_string(),
                expires_in: Duration::from_secs(60),
            }),
        ),
        (
            "jobx".to_string(),
            simple(ApiAuthStrategy::Basic {
                username: "pong".to_string(),
                password: Some(BASIC_PASSWORD.to_string()),
            }),
        ),
        (
            "unused".to_string(),
            simple(ApiAuthStrategy::Token {
                header: "X-API-Key".to_string(),
                token: API_TOKEN.to_string(),
            }),
        ),
    ])
}

fn changed_with_db_url() -> Option<HashMap<String, config::Value>> {
    Some(HashMap::from([(
        "db.url".to_string(),
        config::Value::from(format!(
            "postgresql://pong:{DB_PASSWORD}@127.0.0.1:5432/pong"
        )),
    )]))
}

fn install_filter_from_log_toml() -> EnvFilter {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("log.toml");
    let config = config::Config::builder()
        .add_source(config::File::from(path))
        .build()
        .unwrap();
    let level = config.get_string("level").unwrap();
    let modules: HashMap<String, String> = config.get("modules").unwrap();
    let mut filter = level;
    for (module, level) in modules {
        filter.push_str(&format!(",{module}={level}"));
    }
    EnvFilter::new(filter)
}

fn exercise_client_setup(runtime: &tokio::runtime::Runtime) {
    runtime.block_on(async {
        let apis = api_configs();
        setup_alarm_api_client(apis.clone(), &None).await.unwrap();
        setup_jobx_api_client(apis.clone(), &None).await.unwrap();
        setup_alarm_api_client(apis.clone(), &changed_with_db_url())
            .await
            .unwrap();
        setup_jobx_api_client(apis, &changed_with_db_url())
            .await
            .unwrap();
    });
}

#[test]
fn actual_log_config_suppresses_sensitive_api_client_init_details() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();

    // 正向对照：不加模块过滤时，宏的 INFO 确实会打印全部敏感字段和 changed。
    let raw = SharedBuffer::default();
    let raw_subscriber = tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::new("info"))
        .with_writer(raw.clone())
        .with_ansi(false)
        .finish();
    tracing::subscriber::with_default(raw_subscriber, || exercise_client_setup(&runtime));
    let raw_logs = raw.text();
    assert!(raw_logs.contains("setup alarm api client"));
    assert!(raw_logs.contains(API_TOKEN), "测试未走到 token 日志路径");
    assert!(
        raw_logs.contains(BASIC_PASSWORD),
        "测试未走到 basic 日志路径"
    );
    assert!(
        raw_logs.contains(BEARER_PRIVATE_KEY),
        "测试未走到 bearer 私钥日志路径"
    );
    assert!(
        raw_logs.contains(DB_PASSWORD),
        "测试未走到 changed 日志路径"
    );

    // 使用仓库实际 log.toml 的 level/modules 过滤；额外探针必须可见。
    let filtered = SharedBuffer::default();
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(install_filter_from_log_toml())
        .with_writer(filtered.clone())
        .with_ansi(false)
        .finish();
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!("pong-log-capture-probe");
        exercise_client_setup(&runtime);
    });
    let logs = filtered.text();
    assert!(logs.contains("pong-log-capture-probe"));
    for secret in [API_TOKEN, BASIC_PASSWORD, BEARER_PRIVATE_KEY, DB_PASSWORD] {
        assert!(
            !logs.contains(secret),
            "实际 log.toml 仍输出敏感配置: {secret}\n{logs}"
        );
    }
}
