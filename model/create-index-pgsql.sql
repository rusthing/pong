/*==============================================================*/
/* Pong 1.0.0 基线：唯一约束与查询索引                            */
/*==============================================================*/

create unique index AK_PONG_GROUP_CODE on pong_group (code);
create unique index AK_PONG_GROUP_TREE_CODE on pong_group (tree_code);

create unique index AK_PONG_TARGET_CODE on pong_target (code);
create unique index AK_PONG_TARGET_NAME on pong_target (name);
create unique index AK_PONG_TARGET_EVENT_CODE on pong_target (event_code);
create index IDX_PONG_TARGET_GROUP on pong_target (group_id);
create index IDX_PONG_TARGET_ENABLED on pong_target (enabled);
create index IDX_PONG_TARGET_PROTOCOL on pong_target (protocol);

create unique index AK_PONG_STATE_TARGET on pong_target_state (target_id);
create index IDX_PONG_STATE_DUE on pong_target_state (next_check_ms);
create index IDX_PONG_STATE_ALERTED on pong_target_state (alerted_status);
create index IDX_PONG_STATE_PENDING_CLOSE on pong_target_state (pending_close_kind);
create index IDX_PONG_STATE_LEASE on pong_target_state (lease_until_ms);

create index IDX_PONG_RUN_TARGET_TIME on pong_probe_run (target_id, check_ms);
create index IDX_PONG_RUN_CHECK_MS on pong_probe_run (check_ms);
create index IDX_PONG_RUN_STATUS_TIME on pong_probe_run (status, check_ms);
