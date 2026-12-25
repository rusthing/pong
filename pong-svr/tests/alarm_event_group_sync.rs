//! alarm 事件分组对账的真实 HTTP 契约测试，不依赖 PostgreSQL 或公网。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use alarm_api_client::AlarmEventGroupApiClient;
use pong_svr::mo::pong_group::Model as GroupModel;
use pong_svr::utils::PongAlarmUtils;
use robotech::micro_svc::FeignApiClient;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Clone, Default)]
struct Remote {
    next_id: u64,
    rows: HashMap<String, Value>,
    requests: Vec<(String, String, Value)>,
}

#[derive(Clone, Default)]
struct Mock(Arc<Mutex<Remote>>);

impl Mock {
    fn snapshot(&self) -> Remote {
        self.0.lock().unwrap().clone()
    }
}

fn group(id: i64, tree_code: &str, name: &str) -> GroupModel {
    GroupModel {
        id,
        code: format!("pong-group-{id}"),
        tree_code: tree_code.to_string(),
        name: name.to_string(),
        remark: Some(format!("remark-{id}")),
        ..Default::default()
    }
}

fn response(status: &str, body: Value) -> String {
    let body = body.to_string();
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

async fn spawn_mock() -> (String, Mock) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    let mock = Mock::default();
    let shared = mock.0.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let shared = shared.clone();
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
                let raw = String::from_utf8_lossy(&buf).to_string();
                let first = raw.lines().next().unwrap_or("");
                let mut parts = first.split_whitespace();
                let method = parts.next().unwrap_or("").to_string();
                let path = parts
                    .next()
                    .unwrap_or("")
                    .split('?')
                    .next()
                    .unwrap_or("")
                    .to_string();
                let body_start = raw.find("\r\n\r\n").map(|i| i + 4).unwrap_or(raw.len());
                let dto: Value = serde_json::from_str(&raw[body_start..]).unwrap_or(Value::Null);

                let (status, response_body) = {
                    let mut remote = shared.lock().unwrap();
                    remote
                        .requests
                        .push((method.clone(), path.clone(), dto.clone()));
                    if method == "GET" && path == "/alarm/event-group/list" {
                        let extra: Vec<Value> = remote.rows.values().cloned().collect();
                        (
                            "200 OK",
                            json!({"result": 1, "msg": "ok", "timestamp": "1", "extra": extra}),
                        )
                    } else if method == "POST" && path == "/alarm/event-group" {
                        let code = dto["code"].as_str().unwrap().to_string();
                        let parent = dto["parentCode"].as_str().unwrap_or("");
                        remote.next_id += 1;
                        let id = remote.next_id;
                        let parent_tree = if parent.is_empty() {
                            String::new()
                        } else {
                            remote
                                .rows
                                .get(parent)
                                .and_then(|row| row["treeCode"].as_str())
                                .unwrap_or_default()
                                .to_string()
                        };
                        let tree_code = format!("{parent_tree}{:03}", id);
                        let row = json!({
                            "id": id.to_string(),
                            "eventSourceId": "7",
                            "code": code,
                            "treeCode": tree_code,
                            "name": dto["name"],
                            "remark": dto["remark"],
                            "external": true,
                            "archived": false,
                            "createrId": "0",
                            "createMs": "1",
                            "updaterId": "0",
                            "updateMs": "1",
                        });
                        remote.rows.insert(code, row.clone());
                        (
                            "200 OK",
                            json!({"result": 1, "msg": "ok", "timestamp": "1", "extra": row}),
                        )
                    } else if method == "PUT" && path == "/alarm/event-group" {
                        let id = dto["id"].as_str().unwrap_or("");
                        let new_parent_tree = dto.get("parentCode").map(|parent| {
                            let parent = parent.as_str().unwrap_or("");
                            remote
                                .rows
                                .get(parent)
                                .and_then(|row| row["treeCode"].as_str())
                                .unwrap_or("")
                                .to_string()
                        });
                        let mut found = None;
                        for row in remote.rows.values_mut() {
                            if row["id"].as_str() == Some(id) {
                                if let Some(name) = dto.get("name")
                                    && !name.is_null()
                                {
                                    row["name"] = name.clone();
                                }
                                if let Some(remark) = dto.get("remark")
                                    && !remark.is_null()
                                {
                                    row["remark"] = remark.clone();
                                }
                                if let Some(archived) = dto.get("archived")
                                    && !archived.is_null()
                                {
                                    row["archived"] = archived.clone();
                                }
                                if let Some(external) = dto.get("external")
                                    && !external.is_null()
                                {
                                    row["external"] = external.clone();
                                }
                                if let Some(parent_tree) = &new_parent_tree {
                                    let old_tree =
                                        row["treeCode"].as_str().unwrap_or("").to_string();
                                    let suffix = if old_tree.len() >= 3 {
                                        old_tree[old_tree.len() - 3..].to_string()
                                    } else {
                                        "999".to_string()
                                    };
                                    row["treeCode"] = json!(format!("{parent_tree}{suffix}"));
                                }
                                found = Some(row.clone());
                                break;
                            }
                        }
                        (
                            "200 OK",
                            json!({"result": 1, "msg": "ok", "timestamp": "1", "extra": found}),
                        )
                    } else {
                        (
                            "404 Not Found",
                            json!({"result": -1, "msg": "unexpected route"}),
                        )
                    }
                };
                let _ = socket
                    .write_all(response(status, response_body).as_bytes())
                    .await;
            });
        }
    });
    (base_url, mock)
}

#[tokio::test]
async fn event_group_sync_is_idempotent_and_tracks_rename_move_and_archive() {
    let (base_url, mock) = spawn_mock().await;
    let config = robotech::api_client::ApiClientConfig::Simple {
        base_url,
        auth: None,
        timeout: std::time::Duration::from_secs(2),
    };
    let event_group_client = AlarmEventGroupApiClient::new(FeignApiClient::new(config).await);

    let root = group(101, "001", "根分组");
    let child = group(102, "001001", "子分组");
    let first = PongAlarmUtils::sync_event_group_rows_for_test(
        &event_group_client,
        7,
        &[root.clone(), child.clone()],
    )
    .await
    .unwrap();
    assert_eq!(first.len(), 2);
    let root_id = first[&101];
    let child_id = first[&102];
    let snapshot = mock.snapshot();
    assert_eq!(snapshot.rows["pong-group-101"]["parentCode"], Value::Null);
    assert_eq!(snapshot.rows["pong-group-102"]["treeCode"], "001002");
    assert!(
        snapshot.rows["pong-group-102"]["external"]
            .as_bool()
            .unwrap()
    );

    let before_second = mock.snapshot().requests.len();
    let second = PongAlarmUtils::sync_event_group_rows_for_test(
        &event_group_client,
        7,
        &[root.clone(), child.clone()],
    )
    .await
    .unwrap();
    assert_eq!(second, first);
    let second_requests = &mock.snapshot().requests;
    assert!(
        second_requests[before_second..]
            .iter()
            .all(|(_, _, dto)| dto.is_null()
                || dto.as_object().is_none_or(|o| !o.contains_key("id"))),
        "无变化时不应调用修改接口"
    );

    // 改名并移动到另一个根下；模拟 alarm 维护新的 treeCode。
    let other_root = group(103, "002", "另一根");
    let mut renamed_child = child.clone();
    renamed_child.name = "移动后的子分组".to_string();
    renamed_child.tree_code = "002001".to_string();
    renamed_child.remark = Some("changed".to_string());
    let third = PongAlarmUtils::sync_event_group_rows_for_test(
        &event_group_client,
        7,
        &[root, other_root.clone(), renamed_child],
    )
    .await
    .unwrap();
    assert_eq!(third[&102], child_id);
    let moved = mock.snapshot();
    assert_eq!(moved.rows["pong-group-102"]["name"], "移动后的子分组");
    assert_eq!(moved.rows["pong-group-102"]["remark"], "changed");

    // 本地删除 child 后只归档，不删除远端记录。
    PongAlarmUtils::sync_event_group_rows_for_test(&event_group_client, 7, &[other_root])
        .await
        .unwrap();
    let archived = mock.snapshot();
    assert_eq!(archived.rows["pong-group-102"]["archived"], true);
    assert!(archived.rows.contains_key("pong-group-102"));
    assert_eq!(root_id, first[&101]);
}
