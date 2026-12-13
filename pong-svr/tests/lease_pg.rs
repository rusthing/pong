//! 可选 PostgreSQL 租约验证：设置 PONG_TEST_DB_URL 后运行，否则明确跳过。
//!
//! 基线由外部 psql 在一次性空库执行；测试使用独立 target_id=91001，
//! 结束后只清理自己插入的目标、状态与历史，不触碰其它数据。

use pong_svr::probe::outcome::ProbeOutcome;
use pong_svr::svc::PongProbeExecSvc;
use sea_orm::{ConnectionTrait, Database, DatabaseConnection, Statement};

const TARGET_ID: i64 = 91001;
const NOW: i64 = 1_700_000_000_000;

async fn db() -> Option<DatabaseConnection> {
    let url = std::env::var("PONG_TEST_DB_URL").ok()?;
    let db = Database::connect(url)
        .await
        .expect("PONG_TEST_DB_URL 可用但连接失败");
    db.query_one_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        "select 1 from pong_target_state limit 1".to_string(),
    ))
    .await
    .expect("pong_target_state 不存在，请先用 psql 执行 model 基线");
    Some(db)
}

async fn cleanup(db: &DatabaseConnection) {
    for sql in [
        format!("delete from pong_probe_run where target_id = {TARGET_ID}"),
        format!("delete from pong_target_state where target_id = {TARGET_ID}"),
        format!("delete from pong_target where id = {TARGET_ID}"),
    ] {
        db.execute_raw(Statement::from_string(
            sea_orm::DatabaseBackend::Postgres,
            sql,
        ))
        .await
        .expect("清理测试数据失败");
    }
}

async fn insert_target(db: &DatabaseConnection) {
    cleanup(db).await;
    db.execute_raw(Statement::from_string(
        sea_orm::DatabaseBackend::Postgres,
        format!(
            "insert into pong_target \
             (id,code,event_code,name,protocol,address,config_json,severity,interval_ms,timeout_ms,\
              fail_threshold,recover_threshold,enabled,creater_id,create_ms,updater_id,update_ms) \
             values ({TARGET_ID},'lease-test','pong.target.{TARGET_ID}','租约测试',1,'127.0.0.1:1',\
             '{{\"host\":\"127.0.0.1\",\"port\":1}}',2,5000,1000,3,2,true,0,{NOW},0,{NOW})"
        ),
    ))
    .await
    .expect("插入测试目标失败");
}

fn target() -> pong_svr::mo::pong_target::Model {
    pong_svr::mo::pong_target::Model {
        id: TARGET_ID,
        code: "lease-test".to_string(),
        event_code: format!("pong.target.{TARGET_ID}"),
        name: "租约测试".to_string(),
        protocol: 1,
        config_json: r#"{"host":"127.0.0.1","port":1}"#.to_string(),
        interval_ms: 5_000,
        timeout_ms: 1_000,
        fail_threshold: 3,
        recover_threshold: 2,
        enabled: true,
        ..Default::default()
    }
}

#[tokio::test]
async fn conditional_lease_prevents_second_claim_and_stale_result_overwrite() {
    let Some(db) = db().await else {
        eprintln!("跳过：未设置 PONG_TEST_DB_URL");
        return;
    };
    idworker::setup_id_worker(idworker::IdWorkerConfig::default(), &None)
        .expect("初始化测试 ID worker");
    insert_target(&db).await;

    let target = target();
    assert!(
        PongProbeExecSvc::claim_for_integration_test(&db, &target, NOW, "a", NOW + 30_000)
            .await
            .unwrap(),
        "首次领取应成功"
    );
    assert!(
        !PongProbeExecSvc::claim_for_integration_test(&db, &target, NOW + 1_000, "b", NOW + 31_000)
            .await
            .unwrap(),
        "租约期内不能被抢占"
    );
    assert!(
        PongProbeExecSvc::claim_for_integration_test(
            &db,
            &target,
            NOW + 31_000,
            "b",
            NOW + 61_000,
        )
        .await
        .unwrap(),
        "过期后可接管"
    );

    let outcome = ProbeOutcome::error(
        1,
        serde_json::Map::new(),
        serde_json::Map::new(),
        "timeout",
        "stale result must be rejected".to_string(),
    );
    let stale = PongProbeExecSvc::persist_result_for_integration_test(
        &db,
        &target,
        &outcome,
        false,
        NOW + 32_000,
        "a",
    )
    .await;
    assert!(stale.is_err(), "旧 token 不能写入状态或历史");

    let state: Option<(String, Option<String>)> = db
        .query_one_raw(Statement::from_string(
            sea_orm::DatabaseBackend::Postgres,
            format!(
                "select lease_token,last_error_msg from pong_target_state where target_id={TARGET_ID}"
            ),
        ))
        .await
        .unwrap()
        .map(|row| {
            use sea_orm::TryGetable;
            (
                String::try_get_by(&row, 0).unwrap(),
                Option::<String>::try_get_by(&row, 1).unwrap(),
            )
        });
    let (token, error_msg) = state.expect("状态行应存在");
    assert_eq!(token, "b", "旧执行者不能清空新租约");
    assert!(error_msg.is_none(), "失租结果不能覆盖新状态");

    let runs: i64 = db
        .query_one_raw(Statement::from_string(
            sea_orm::DatabaseBackend::Postgres,
            format!("select count(*) from pong_probe_run where target_id={TARGET_ID}"),
        ))
        .await
        .unwrap()
        .map(|row| row.try_get_by_index::<i64>(0).unwrap())
        .unwrap();
    assert_eq!(runs, 0, "失租执行者不能写历史");

    cleanup(&db).await;
}
