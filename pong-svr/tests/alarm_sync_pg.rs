//! 可选报警同步重试/收口测试：设置 PONG_TEST_DB_URL 后运行。
//! 使用本地 HTTP mock 代替 alarm-svr，只写临时 target_id=91002 的数据。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use alarm_api_client::setup_alarm_api_client;
use pong_svr::probe::outcome::ProbeOutcome;
use pong_svr::svc::{PongAlarmSyncSvc, PongProbeExecSvc, PongTargetSvc};
use robotech::api::U64;
use sea_orm::{ConnectionTrait, Database, DatabaseConnection, PaginatorTrait, Statement};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const TARGET_ID: i64 = 91002;
const STATE_ID: i64 = 92002;
const NOW: i64 = 1_700_000_000_000;

async fn database() -> Option<DatabaseConnection> {
    let url = std::env::var("PONG_TEST_DB_URL").ok()?;
    let db = Database::connect(url).await.expect("数据库连接失败");
    db.query_one_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        "select 1 from pong_target_state limit 1".to_string(),
    ))
    .await
    .expect("请先执行 pong model 基线");
    Some(db)
}

async fn cleanup(db: &DatabaseConnection) {
    for sql in [
        format!("delete from pong_target_state where target_id={TARGET_ID}"),
        format!("delete from pong_target where id={TARGET_ID}"),
    ] {
        db.execute_raw(Statement::from_string(
            sea_orm::DatabaseBackend::Postgres,
            sql,
        ))
        .await
        .unwrap();
    }
}

async fn seed(db: &DatabaseConnection, pending_close: Option<i16>) {
    cleanup(db).await;
    db.execute_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        format!(
            "insert into pong_target \
             (id,code,event_code,name,protocol,address,config_json,severity,interval_ms,timeout_ms,\
              fail_threshold,recover_threshold,enabled,creater_id,create_ms,updater_id,update_ms) \
             values ({TARGET_ID},'alarm-test','pong.target.{TARGET_ID}','报警测试',1,'127.0.0.1:1',\
             '{{\"host\":\"127.0.0.1\",\"port\":1}}',2,5000,1000,1,2,true,0,{NOW},0,{NOW})"
        ),
    ))
    .await
    .unwrap();
    let pending = pending_close
        .map(|kind| kind.to_string())
        .unwrap_or_else(|| "null".to_string());
    db.execute_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        format!(
            "insert into pong_target_state \
             (id,target_id,event_code,status,fail_count,success_count,next_check_ms,\
              last_run_ms,last_duration_ms,alerted_status,last_trigger_ms,pending_close_kind,\
              creater_id,create_ms,updater_id,update_ms) \
             values ({STATE_ID},{TARGET_ID},'pong.target.{TARGET_ID}',1,1,0,{NOW},\
              {NOW},12,1,{NOW},{pending},0,{NOW},0,{NOW})"
        ),
    ))
    .await
    .unwrap();
}

async fn scalar_i16(db: &DatabaseConnection, sql: &str) -> Option<Option<i16>> {
    db.query_one_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        sql.to_string(),
    ))
    .await
    .unwrap()
    .map(|row| sea_orm::TryGetable::try_get_by_index(&row, 0).unwrap())
}

async fn scalar_i64(db: &DatabaseConnection, sql: &str) -> Option<Option<i64>> {
    db.query_one_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        sql.to_string(),
    ))
    .await
    .unwrap()
    .map(|row| sea_orm::TryGetable::try_get_by_index(&row, 0).unwrap())
}

async fn scalar_i32(db: &DatabaseConnection, sql: &str) -> Option<i32> {
    db.query_one_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        sql.to_string(),
    ))
    .await
    .unwrap()
    .map(|row| sea_orm::TryGetable::try_get_by_index(&row, 0).unwrap())
}

async fn set_lease(db: &DatabaseConnection, token: &str) {
    db.execute_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        format!(
            "update pong_target_state set lease_token='{token}',\
             lease_until_ms={} where id={STATE_ID}",
            NOW + 3_600_000
        ),
    ))
    .await
    .unwrap();
}

async fn persist(db: &DatabaseConnection, outcome: &ProbeOutcome, now: i64, token: &str) {
    let target = pong_svr::mo::pong_target::Entity::find_by_id(TARGET_ID)
        .one(db)
        .await
        .unwrap()
        .unwrap();
    set_lease(db, token).await;
    PongProbeExecSvc::persist_result_for_integration_test(db, &target, outcome, false, now, token)
        .await
        .unwrap();
}

#[derive(Default)]
struct MockState {
    paths: Vec<String>,
    close_kinds: Vec<i32>,
    accepted_triggers: usize,
    close_requests: usize,
    active_on_close_request: Option<usize>,
    close_failures_left: usize,
    close_timeouts_left: usize,
    active_failures_left: usize,
    fail_first_trigger_response: bool,
    legacy_first_business_call_failure: bool,
    trigger_times: Vec<i64>,
}

#[derive(Clone, Default)]
struct MockControl {
    state: Arc<Mutex<MockState>>,
}

fn active_alert_json() -> &'static str {
    concat!(
        r#"{"id":"93002","fingerPrint":null,"alertStatus":1,"eventCode":"pong.target.91002","#,
        r#""labels":null,"annotations":null,"eventPolicyId":"1","alertLevelId":"1","#,
        r#""levelGroupId":null,"regionId":null,"simulated":false,"version":"1","#,
        r#""notifyState":0,"notifyRetryMs":null,"silenced":false,"eventSourceId":"1","#,
        r#""categoryCode":null,"categoryTreeCode":null,"title":"t","content":"c","#,
        r#""triggerCount":1,"firstTriggerMs":"1","lastTriggerMs":"1","notifyCount":0,"#,
        r#""lastBusinessTriggerMs":null,"firstReceiveMs":"1","confirmRemark":null,"#,
        r#""confirmUserId":null,"confirmUserName":null,"confirmMs":null,"endRemark":null,"#,
        r#""endUserId":null,"endUserName":null,"endMs":null,"createrId":"0","#,
        r#""createMs":"1","updaterId":"0","updateMs":"1"}"#
    )
}

async fn spawn_mock(control: MockControl) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let calls = counter.clone();
            let control = control.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 8192];
                loop {
                    let Ok(n) = socket.read(&mut chunk).await else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(header_end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&buf[..header_end]);
                        let content_length = headers
                            .lines()
                            .find_map(|line| {
                                line.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|v| v.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if buf.len() >= header_end + 4 + content_length {
                            break;
                        }
                    }
                }
                let request = String::from_utf8_lossy(&buf).to_string();
                let path = request
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("")
                    .split('?')
                    .next()
                    .unwrap_or("")
                    .to_string();
                let body_start = request
                    .find("\r\n\r\n")
                    .map(|i| i + 4)
                    .unwrap_or(request.len());
                let dto: serde_json::Value =
                    serde_json::from_str(&request[body_start..]).unwrap_or(serde_json::Value::Null);
                let call = calls.fetch_add(1, Ordering::SeqCst) + 1;
                let is_list = path.contains("/alarm/alert/list");
                let is_trigger = path.contains("/alarm/alert/trigger");
                let is_close = path.contains("/alarm/alert/close");
                let mut fail = false;

                if is_trigger {
                    let mut state = control.state.lock().unwrap();
                    state.paths.push(path.clone());
                    state.accepted_triggers += 1;
                    if let Some(trigger_ms) = dto["triggerMs"]
                        .as_str()
                        .and_then(|value| value.parse::<i64>().ok())
                        .or_else(|| dto["triggerMs"].as_i64())
                    {
                        state.trigger_times.push(trigger_ms);
                    }
                    if state.fail_first_trigger_response && state.accepted_triggers == 1 {
                        // 模拟 alarm 已受理，但响应在本地确认前失败/超时。
                        return;
                    }
                }
                if is_close {
                    let mut state = control.state.lock().unwrap();
                    state.paths.push(path.clone());
                    state.close_requests += 1;
                    let close_kind = match &dto["closeKind"] {
                        serde_json::Value::Number(value) => value.as_i64().unwrap_or(0) as i32,
                        serde_json::Value::String(value) if value == "stopped" => 2,
                        serde_json::Value::String(value) if value == "recovered" => 1,
                        serde_json::Value::Object(value) => value
                            .get("value")
                            .and_then(serde_json::Value::as_i64)
                            .unwrap_or(0)
                            as i32,
                        _ => 0,
                    };
                    if close_kind == 0 {
                        eprintln!("无法识别 closeKind: {}", dto["closeKind"]);
                    }
                    state.close_kinds.push(close_kind);
                    if state.close_failures_left > 0 {
                        state.close_failures_left -= 1;
                        fail = true;
                    }
                    if state.close_timeouts_left > 0 {
                        state.close_timeouts_left -= 1;
                        // 不返回响应；客户端 300ms 超时，但请求已被 mock 接收。
                        return;
                    }
                }
                if is_list {
                    let mut state = control.state.lock().unwrap();
                    if state.active_failures_left > 0 {
                        state.active_failures_left -= 1;
                        fail = true;
                    }
                }

                if control
                    .state
                    .lock()
                    .unwrap()
                    .legacy_first_business_call_failure
                    && (is_trigger || is_close)
                    && call == 1
                {
                    fail = true;
                }
                let status = if fail { 500 } else { 200 };
                let active = {
                    let state = control.state.lock().unwrap();
                    is_list
                        && state
                            .active_on_close_request
                            .is_some_and(|active_on| state.close_requests == active_on)
                };
                let extra = if active {
                    format!("[{}]", active_alert_json())
                } else {
                    "[]".to_string()
                };
                let body = if status == 200 && is_list {
                    format!(r#"{{"result":1,"msg":"ok","timestamp":"1","extra":{extra}}}"#)
                } else if status == 200 {
                    r#"{"result":1,"msg":"ok","timestamp":"1"}"#.to_string()
                } else {
                    r#"{"result":-3,"msg":"mock unavailable","timestamp":"1"}"#.to_string()
                };
                let response = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n{body}",
                    reason = if status == 200 {
                        "OK"
                    } else {
                        "Internal Server Error"
                    },
                    len = body.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
            });
        }
    });
    (format!("http://{addr}"), calls)
}

async fn setup_client(base_url: String) {
    let mut api = std::collections::HashMap::new();
    api.insert(
        "alarm".to_string(),
        robotech::api_client::ApiClientConfig::Simple {
            base_url,
            auth: None,
            timeout: std::time::Duration::from_millis(300),
        },
    );
    setup_alarm_api_client(api, &None).await.unwrap();
}

#[tokio::test]
async fn trigger_failure_keeps_confirmation_and_retry_uses_same_business_time() {
    let Some(db) = database().await else {
        eprintln!("跳过：未设置 PONG_TEST_DB_URL");
        return;
    };
    let control = MockControl {
        state: Arc::new(Mutex::new(MockState {
            legacy_first_business_call_failure: true,
            ..Default::default()
        })),
    };
    let (base_url, calls) = spawn_mock(control).await;
    setup_client(base_url).await;
    seed(&db, None).await;

    // 先把 alerted_status 清空，模拟首次 trigger。
    db.execute_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        format!("update pong_target_state set alerted_status=null where id={STATE_ID}"),
    ))
    .await
    .unwrap();

    // 临时库可能有其它测试/历史状态；只按本测试 state 同步需要暴露单项入口，
    // 因此使用带 db 的全量方法，并通过独立一次性数据库保证只有本测试数据。
    let first = PongAlarmSyncSvc::sync_with_db(&db).await;
    assert!(first.is_ok(), "单项失败只记录，不让整轮失败");
    assert!(calls.load(Ordering::SeqCst) >= 1);
    let alerted = scalar_i16(
        &db,
        &format!("select alerted_status from pong_target_state where id={STATE_ID}"),
    )
    .await
    .flatten();
    assert_eq!(alerted, None, "失败不能推进 alerted_status");
    let trigger_before = scalar_i64(
        &db,
        &format!("select last_trigger_ms from pong_target_state where id={STATE_ID}"),
    )
    .await;
    assert_eq!(trigger_before.flatten(), Some(NOW));

    PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
    let alerted = scalar_i16(
        &db,
        &format!("select alerted_status from pong_target_state where id={STATE_ID}"),
    )
    .await
    .flatten();
    assert_eq!(alerted, Some(1), "成功后才记录确认状态");
    let trigger_after = scalar_i64(
        &db,
        &format!("select last_trigger_ms from pong_target_state where id={STATE_ID}"),
    )
    .await;
    assert_eq!(
        trigger_after.flatten(),
        Some(NOW),
        "重试不得更换业务幂等时间"
    );

    cleanup(&db).await;
}

#[tokio::test]
async fn reenabled_failure_after_close_gets_fresh_business_trigger_ms() {
    let Some(db) = database().await else {
        eprintln!("跳过：未设置 PONG_TEST_DB_URL");
        return;
    };
    idworker::setup_id_worker(idworker::IdWorkerConfig::default(), &None).unwrap();
    seed(&db, Some(2)).await;
    // 模拟 Stopped close 成功后的状态：旧 trigger/alert 已清空，计数与异常起点
    // 也必须由同步服务清零。随后重新启用并继续失败。
    db.execute_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        format!(
            "update pong_target_state set pending_close_kind=null,pending_close_ms=null,\
             alerted_status=null,last_trigger_ms=null,fail_count=0,success_count=0,\
             breach_since_ms=null,lease_token='new-token',lease_until_ms={} where id={STATE_ID}",
            NOW + 60_000
        ),
    ))
    .await
    .unwrap();
    db.execute_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        format!("update pong_target set enabled=true where id={TARGET_ID}"),
    ))
    .await
    .unwrap();
    let target = pong_svr::mo::pong_target::Entity::find_by_id(TARGET_ID)
        .one(&db)
        .await
        .unwrap()
        .unwrap();
    let outcome = ProbeOutcome::error(
        1,
        serde_json::Map::new(),
        serde_json::Map::new(),
        "timeout",
        "still failing".to_string(),
    );
    let new_now = NOW + 120_000;
    PongProbeExecSvc::persist_result_for_integration_test(
        &db,
        &target,
        &outcome,
        false,
        new_now,
        "new-token",
    )
    .await
    .unwrap();
    let trigger = scalar_i64(
        &db,
        &format!("select last_trigger_ms from pong_target_state where id={STATE_ID}"),
    )
    .await
    .flatten();
    assert_eq!(
        trigger,
        Some(new_now),
        "重新启用后的新故障轮次必须使用新的 alarm 幂等时间"
    );
    let failures = db
        .query_one_raw(Statement::from_string(
            sea_orm::DatabaseBackend::Postgres,
            format!("select fail_count from pong_target_state where id={STATE_ID}"),
        ))
        .await
        .unwrap()
        .map(|row| {
            let value: i32 = sea_orm::TryGetable::try_get_by_index(&row, 0).unwrap();
            value
        });
    assert_eq!(failures, Some(1));
    cleanup(&db).await;
}

#[tokio::test]
async fn close_failure_keeps_pending_kind_and_success_clears_it() {
    let Some(db) = database().await else {
        eprintln!("跳过：未设置 PONG_TEST_DB_URL");
        return;
    };
    let control = MockControl {
        state: Arc::new(Mutex::new(MockState {
            legacy_first_business_call_failure: true,
            ..Default::default()
        })),
    };
    let (base_url, _calls) = spawn_mock(control).await;
    setup_client(base_url).await;
    seed(&db, Some(2)).await;

    PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
    let pending = scalar_i16(
        &db,
        &format!("select pending_close_kind from pong_target_state where id={STATE_ID}"),
    )
    .await;
    assert_eq!(
        pending.flatten(),
        Some(2),
        "close 失败必须保留 Stopped 待办"
    );

    PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
    let pending = scalar_i16(
        &db,
        &format!("select pending_close_kind from pong_target_state where id={STATE_ID}"),
    )
    .await;
    assert_eq!(pending.flatten(), None, "成功 close 后应清除待关闭标记");
    let alerted = scalar_i16(
        &db,
        &format!("select alerted_status from pong_target_state where id={STATE_ID}"),
    )
    .await;
    assert_eq!(alerted.flatten(), None);

    cleanup(&db).await;
}

async fn seed_unknown_trigger(db: &DatabaseConnection) {
    seed(db, None).await;
    db.execute_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        format!(
            "update pong_target_state set alerted_status=null,fail_count=1,\
             last_trigger_ms={NOW},breach_since_ms={NOW},pending_close_kind=null,\
             pending_close_ms=null where id={STATE_ID}"
        ),
    ))
    .await
    .unwrap();
}

#[tokio::test]
async fn stop_after_unknown_trigger_closes_and_keeps_state_until_inactive() {
    let Some(db) = database().await else {
        eprintln!("跳过：未设置 PONG_TEST_DB_URL");
        return;
    };
    let control = MockControl {
        state: Arc::new(Mutex::new(MockState {
            fail_first_trigger_response: true,
            active_on_close_request: Some(1),
            ..Default::default()
        })),
    };
    let (base_url, _calls) = spawn_mock(control.clone()).await;
    setup_client(base_url).await;
    seed_unknown_trigger(&db).await;

    // 第一次 trigger 已被 mock 接收，但连接不返回；本地不能确认 alerted_status。
    PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
    let alerted = scalar_i16(
        &db,
        &format!("select alerted_status from pong_target_state where id={STATE_ID}"),
    )
    .await
    .flatten();
    assert_eq!(alerted, None);

    PongTargetSvc::set_enabled_with_db(&db, TARGET_ID as u64, false, 0)
        .await
        .unwrap();
    let pending = scalar_i16(
        &db,
        &format!("select pending_close_kind from pong_target_state where id={STATE_ID}"),
    )
    .await;
    assert_eq!(
        pending.flatten(),
        Some(2),
        "未知 trigger 后停用也必须留收口意图"
    );

    // 首次 close 成功但复查仍有活跃报警：pending 必须保留。
    PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
    let pending = scalar_i16(
        &db,
        &format!("select pending_close_kind from pong_target_state where id={STATE_ID}"),
    )
    .await;
    assert_eq!(pending.flatten(), Some(2));
    assert_eq!(control.state.lock().unwrap().close_kinds, vec![2]);

    // 第二次 close 后复查无活跃报警，才清除收口标记并复位轮次计数。
    PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
    let pending = scalar_i16(
        &db,
        &format!("select pending_close_kind from pong_target_state where id={STATE_ID}"),
    )
    .await;
    assert_eq!(pending.flatten(), None);
    let failures = db
        .query_one_raw(Statement::from_string(
            sea_orm::DatabaseBackend::Postgres,
            format!("select fail_count from pong_target_state where id={STATE_ID}"),
        ))
        .await
        .unwrap()
        .map(|row| {
            let value: i32 = sea_orm::TryGetable::try_get_by_index(&row, 0).unwrap();
            value
        });
    assert_eq!(failures, Some(0));
    assert_eq!(control.state.lock().unwrap().close_kinds, vec![2, 2]);

    cleanup(&db).await;
}

#[tokio::test]
async fn recovery_after_unknown_trigger_sends_recovered_and_retries_safely() {
    let Some(db) = database().await else {
        eprintln!("跳过：未设置 PONG_TEST_DB_URL");
        return;
    };
    idworker::setup_id_worker(idworker::IdWorkerConfig::default(), &None).unwrap();
    let control = MockControl {
        state: Arc::new(Mutex::new(MockState {
            fail_first_trigger_response: true,
            close_failures_left: 1,
            active_on_close_request: Some(2),
            ..Default::default()
        })),
    };
    let (base_url, _calls) = spawn_mock(control.clone()).await;
    setup_client(base_url).await;
    seed_unknown_trigger(&db).await;
    PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();

    let target = pong_svr::mo::pong_target::Entity::find_by_id(TARGET_ID)
        .one(&db)
        .await
        .unwrap()
        .unwrap();
    let healthy = ProbeOutcome::healthy(10, serde_json::Map::new(), serde_json::Map::new());

    // 第一次健康：未达到 recover_threshold=2，不应提前收口。
    db.execute_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        format!("update pong_target_state set lease_token='recovery-token-1' where id={STATE_ID}"),
    ))
    .await
    .unwrap();
    PongProbeExecSvc::persist_result_for_integration_test(
        &db,
        &target,
        &healthy,
        false,
        NOW + 1_000,
        "recovery-token-1",
    )
    .await
    .unwrap();
    let pending = scalar_i16(
        &db,
        &format!("select pending_close_kind from pong_target_state where id={STATE_ID}"),
    )
    .await;
    assert_eq!(pending.flatten(), None);

    // 第二次健康：即使 alerted_status=NULL，也必须按可能已受理生成 Recovered。
    db.execute_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        format!("update pong_target_state set lease_token='recovery-token-2' where id={STATE_ID}"),
    ))
    .await
    .unwrap();
    PongProbeExecSvc::persist_result_for_integration_test(
        &db,
        &target,
        &healthy,
        false,
        NOW + 2_000,
        "recovery-token-2",
    )
    .await
    .unwrap();
    let pending = scalar_i16(
        &db,
        &format!("select pending_close_kind from pong_target_state where id={STATE_ID}"),
    )
    .await;
    assert_eq!(pending.flatten(), Some(1));

    // 第一次 Recovered 请求失败：保留 pending=1，不得改成 Stopped。
    PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
    let pending = scalar_i16(
        &db,
        &format!("select pending_close_kind from pong_target_state where id={STATE_ID}"),
    )
    .await;
    assert_eq!(pending.flatten(), Some(1));
    assert_eq!(control.state.lock().unwrap().close_kinds, vec![1]);

    // 第二次 close 成功但复查仍活跃：同样保留 Recovered pending。
    PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
    let pending = scalar_i16(
        &db,
        &format!("select pending_close_kind from pong_target_state where id={STATE_ID}"),
    )
    .await;
    assert_eq!(pending.flatten(), Some(1));
    assert_eq!(control.state.lock().unwrap().close_kinds, vec![1, 1]);

    // 第三次 close 后无活跃报警：清理确认标记、异常轮次和 pending。
    PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
    let pending = scalar_i16(
        &db,
        &format!("select pending_close_kind from pong_target_state where id={STATE_ID}"),
    )
    .await;
    assert_eq!(pending.flatten(), None);
    let triggered = scalar_i16(
        &db,
        &format!("select alerted_status from pong_target_state where id={STATE_ID}"),
    )
    .await;
    assert_eq!(triggered.flatten(), None);
    assert_eq!(control.state.lock().unwrap().close_kinds, vec![1, 1, 1]);

    cleanup(&db).await;
}

#[tokio::test]
async fn delete_after_unknown_trigger_retains_orphan_until_close_confirmed() {
    let Some(db) = database().await else {
        eprintln!("跳过：未设置 PONG_TEST_DB_URL");
        return;
    };
    let control = MockControl {
        state: Arc::new(Mutex::new(MockState {
            fail_first_trigger_response: true,
            close_failures_left: 1,
            ..Default::default()
        })),
    };
    let (base_url, _calls) = spawn_mock(control.clone()).await;
    setup_client(base_url).await;
    seed_unknown_trigger(&db).await;
    PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();

    PongTargetSvc::del_by_id(U64::from(TARGET_ID as u64), Some(&db))
        .await
        .unwrap();
    let target_count: i64 = pong_svr::mo::pong_target::Entity::find_by_id(TARGET_ID)
        .count(&db)
        .await
        .unwrap() as i64;
    assert_eq!(target_count, 0);
    let orphan_exists = scalar_i64(
        &db,
        &format!("select id from pong_target_state where id={STATE_ID}"),
    )
    .await
    .is_some();
    assert!(orphan_exists, "删除目标不能立即丢失 eventCode/收口信息");

    // 第一次 close 失败：孤儿状态必须保留。
    PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
    let orphan_exists = scalar_i64(
        &db,
        &format!("select id from pong_target_state where id={STATE_ID}"),
    )
    .await
    .is_some();
    assert!(orphan_exists);
    assert_eq!(control.state.lock().unwrap().close_kinds, vec![2]);

    // 重试成功且复查无活跃报警后，才允许清理孤儿状态。
    PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
    let orphan = scalar_i64(
        &db,
        &format!("select id from pong_target_state where id={STATE_ID}"),
    )
    .await;
    assert!(orphan.is_none(), "确认收口后才清理孤儿状态");
    assert_eq!(control.state.lock().unwrap().close_kinds, vec![2, 2]);

    cleanup(&db).await;
}

#[tokio::test]
async fn close_preserves_new_failure_round_and_triggers_it_once() {
    let Some(db) = database().await else {
        eprintln!("跳过：未设置 PONG_TEST_DB_URL");
        return;
    };
    idworker::setup_id_worker(idworker::IdWorkerConfig::default(), &None).unwrap();
    let control = MockControl::default();
    let (base_url, _calls) = spawn_mock(control.clone()).await;
    setup_client(base_url).await;
    seed(&db, Some(1)).await;
    // 旧轮次为 6，Recovered 正在重试；随后探测实际写入一次新故障。
    db.execute_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        format!(
            "update pong_target_state set failure_round=6,pending_close_round=6,\
             pending_close_ms={NOW},status=0,fail_count=0,success_count=0,\
             alerted_status=null,last_trigger_ms={NOW} where id={STATE_ID}"
        ),
    ))
    .await
    .unwrap();
    db.execute_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        format!("update pong_target set fail_threshold=1 where id={TARGET_ID}"),
    ))
    .await
    .unwrap();
    let error = ProbeOutcome::error(
        1,
        serde_json::Map::new(),
        serde_json::Map::new(),
        "timeout",
        "new round".to_string(),
    );
    persist(&db, &error, NOW + 10_000, "new-failure-round").await;

    PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
    assert_eq!(control.state.lock().unwrap().close_kinds, vec![1]);
    assert_eq!(
        scalar_i16(
            &db,
            &format!("select pending_close_kind from pong_target_state where id={STATE_ID}")
        )
        .await
        .flatten(),
        None
    );
    assert_eq!(
        scalar_i64(
            &db,
            &format!("select failure_round from pong_target_state where id={STATE_ID}")
        )
        .await
        .flatten(),
        Some(7)
    );
    assert_eq!(
        scalar_i32(
            &db,
            &format!("select fail_count from pong_target_state where id={STATE_ID}")
        )
        .await,
        Some(1),
        "新故障计数不能被旧 close 清零"
    );
    assert_eq!(
        scalar_i64(
            &db,
            &format!("select last_trigger_ms from pong_target_state where id={STATE_ID}")
        )
        .await
        .flatten(),
        Some(NOW + 10_000)
    );

    PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
    assert_eq!(control.state.lock().unwrap().accepted_triggers, 1);
    assert_eq!(
        control.state.lock().unwrap().trigger_times,
        vec![NOW + 10_000]
    );
    assert_eq!(
        scalar_i16(
            &db,
            &format!("select alerted_status from pong_target_state where id={STATE_ID}")
        )
        .await
        .flatten(),
        Some(2)
    );
    cleanup(&db).await;
}

#[tokio::test]
async fn new_failure_below_threshold_can_still_close_after_late_recovery() {
    let Some(db) = database().await else {
        eprintln!("跳过：未设置 PONG_TEST_DB_URL");
        return;
    };
    idworker::setup_id_worker(idworker::IdWorkerConfig::default(), &None).unwrap();
    let control = MockControl::default();
    let (base_url, _calls) = spawn_mock(control.clone()).await;
    setup_client(base_url).await;
    seed(&db, Some(1)).await;
    db.execute_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        format!(
            "update pong_target_state set failure_round=8,pending_close_round=7,\
             pending_close_ms={NOW},status=1,fail_count=2,success_count=0,\
             alerted_status=null,last_trigger_ms={},breach_since_ms={} where id={STATE_ID}",
            NOW + 20_000,
            NOW + 20_000
        ),
    ))
    .await
    .unwrap();
    db.execute_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        format!("update pong_target set fail_threshold=5,recover_threshold=1 where id={TARGET_ID}"),
    ))
    .await
    .unwrap();

    // 新故障尚未达到 trigger 阈值就恢复；此时旧 Recovered 仍在重试。
    let healthy = ProbeOutcome::healthy(10, serde_json::Map::new(), serde_json::Map::new());
    persist(&db, &healthy, NOW + 30_000, "late-recovery").await;

    // 旧 close 成功时新轮次已经发生并恢复；不得清掉 last_trigger_ms 等
    // 可能已受理的痕迹，也不能把新轮次的成功计数一起复位。
    PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
    assert_eq!(control.state.lock().unwrap().close_kinds, vec![1]);
    assert_eq!(
        scalar_i32(
            &db,
            &format!("select success_count from pong_target_state where id={STATE_ID}")
        )
        .await,
        Some(1)
    );
    assert_eq!(
        scalar_i64(
            &db,
            &format!("select last_trigger_ms from pong_target_state where id={STATE_ID}")
        )
        .await
        .flatten(),
        Some(NOW + 20_000)
    );

    // 旧 pending 已清，但新轮次仍留有 trigger 痕迹且恢复阈值已达；
    // 下一轮先持久化推断，再发送属于新轮次的 Recovered。
    PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
    assert_eq!(control.state.lock().unwrap().close_kinds, vec![1, 1]);
    assert_eq!(control.state.lock().unwrap().accepted_triggers, 0);
    assert_eq!(
        scalar_i16(
            &db,
            &format!("select pending_close_kind from pong_target_state where id={STATE_ID}")
        )
        .await
        .flatten(),
        None
    );
    cleanup(&db).await;
}

#[tokio::test]
async fn reenable_upgrades_stop_and_starts_distinct_new_failure_round() {
    let Some(db) = database().await else {
        eprintln!("跳过：未设置 PONG_TEST_DB_URL");
        return;
    };
    idworker::setup_id_worker(idworker::IdWorkerConfig::default(), &None).unwrap();
    let control = MockControl::default();
    let (base_url, _calls) = spawn_mock(control.clone()).await;
    setup_client(base_url).await;
    seed(&db, None).await;
    db.execute_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        format!(
            "update pong_target_state set status=2,fail_count=1,alerted_status=2,\
             failure_round=4,last_trigger_ms={NOW},breach_since_ms={NOW} where id={STATE_ID}"
        ),
    ))
    .await
    .unwrap();

    PongTargetSvc::set_enabled_with_db(&db, TARGET_ID as u64, false, 0)
        .await
        .unwrap();
    assert_eq!(
        scalar_i16(
            &db,
            &format!("select pending_close_kind from pong_target_state where id={STATE_ID}")
        )
        .await
        .flatten(),
        Some(2)
    );
    assert_eq!(
        scalar_i64(
            &db,
            &format!("select pending_close_round from pong_target_state where id={STATE_ID}")
        )
        .await
        .flatten(),
        Some(4)
    );

    PongTargetSvc::set_enabled_with_db(&db, TARGET_ID as u64, true, 0)
        .await
        .unwrap();
    assert_eq!(
        scalar_i16(
            &db,
            &format!("select pending_close_kind from pong_target_state where id={STATE_ID}")
        )
        .await
        .flatten(),
        Some(2),
        "重新启用不能丢弃旧 Stopped 意图"
    );
    assert_eq!(
        scalar_i32(
            &db,
            &format!("select fail_count from pong_target_state where id={STATE_ID}")
        )
        .await,
        Some(0)
    );

    let error = ProbeOutcome::error(
        1,
        serde_json::Map::new(),
        serde_json::Map::new(),
        "timeout",
        "post-reenable".to_string(),
    );
    persist(&db, &error, NOW + 50_000, "post-reenable").await;
    assert_eq!(
        scalar_i64(
            &db,
            &format!("select failure_round from pong_target_state where id={STATE_ID}")
        )
        .await
        .flatten(),
        Some(5)
    );
    assert_eq!(
        scalar_i64(
            &db,
            &format!("select pending_close_round from pong_target_state where id={STATE_ID}")
        )
        .await
        .flatten(),
        Some(4)
    );

    PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
    assert_eq!(control.state.lock().unwrap().close_kinds, vec![2]);
    assert_eq!(
        scalar_i64(
            &db,
            &format!("select last_trigger_ms from pong_target_state where id={STATE_ID}")
        )
        .await
        .flatten(),
        Some(NOW + 50_000)
    );
    PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
    assert_eq!(control.state.lock().unwrap().accepted_triggers, 1);
    assert_eq!(
        control.state.lock().unwrap().trigger_times,
        vec![NOW + 50_000]
    );
    cleanup(&db).await;
}

#[tokio::test]
async fn inferred_close_is_durable_before_close_and_active_failures() {
    let Some(db) = database().await else {
        eprintln!("跳过：未设置 PONG_TEST_DB_URL");
        return;
    };
    for mode in ["close_failure", "close_timeout", "active_failure"] {
        cleanup(&db).await;
        let control = MockControl {
            state: Arc::new(Mutex::new(MockState {
                close_failures_left: usize::from(mode == "close_failure"),
                close_timeouts_left: usize::from(mode == "close_timeout"),
                active_failures_left: usize::from(mode == "active_failure"),
                ..Default::default()
            })),
        };
        let (base_url, _calls) = spawn_mock(control.clone()).await;
        setup_client(base_url).await;
        seed_unknown_trigger(&db).await;
        db.execute_raw(Statement::from_string(
            sea_orm::DatabaseBackend::Postgres,
            "update pong_target_state set status=0,fail_count=0,success_count=2,\
             breach_since_ms=null where id=92002"
                .to_string(),
        ))
        .await
        .unwrap();

        PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
        assert_eq!(
            scalar_i16(
                &db,
                &format!("select pending_close_kind from pong_target_state where id={STATE_ID}")
            )
            .await
            .flatten(),
            Some(1),
            "{mode}: 外部调用失败后推断的 Recovered 必须已持久化"
        );
        assert_eq!(
            scalar_i64(
                &db,
                &format!("select pending_close_round from pong_target_state where id={STATE_ID}")
            )
            .await
            .flatten(),
            Some(0),
            "{mode}: 必须绑定推断时的故障轮次"
        );
        assert_eq!(control.state.lock().unwrap().close_kinds, vec![1]);

        // 下一轮即使重新故障、恢复条件消失，也不能丢旧 close 意图。
        db.execute_raw(Statement::from_string(
            sea_orm::DatabaseBackend::Postgres,
            format!(
                "update pong_target_state set status=2,fail_count=1,success_count=0,\
                 failure_round=1,last_trigger_ms={},breach_since_ms={} where id={STATE_ID}",
                NOW + 40_000,
                NOW + 40_000
            ),
        ))
        .await
        .unwrap();
        PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
        assert_eq!(
            control.state.lock().unwrap().close_kinds,
            vec![1, 1],
            "{mode}"
        );
        assert_eq!(
            scalar_i16(
                &db,
                &format!("select pending_close_kind from pong_target_state where id={STATE_ID}")
            )
            .await
            .flatten(),
            None,
            "{mode}: 第二次 close 后无活跃报警"
        );
        PongAlarmSyncSvc::sync_with_db(&db).await.unwrap();
        assert_eq!(
            control.state.lock().unwrap().accepted_triggers,
            1,
            "{mode}: 旧 close 不能挡住新轮次 trigger"
        );
        assert_eq!(
            control.state.lock().unwrap().trigger_times,
            vec![NOW + 40_000],
            "{mode}"
        );
    }
    cleanup(&db).await;
}
