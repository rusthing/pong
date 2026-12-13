/*==============================================================*/
/* Pong 1.0.0 基线：表结构                                       */
/* 全新 PostgreSQL 库执行；与 pong-api/src/mo 保持一致。           */
/*==============================================================*/

/*==============================================================*/
/* Table: pong_group                                             */
/*==============================================================*/
create table pong_group (
   id                   INT8                 not null,
   code                 VARCHAR(100)         not null,
   tree_code            VARCHAR(30)          not null,
   name                 VARCHAR(50)          not null,
   remark               VARCHAR(200),
   creater_id           INT8                 not null,
   create_ms            INT8                 not null,
   updater_id           INT8                 not null,
   update_ms            INT8                 not null,
   constraint PK_PONG_GROUP primary key (id)
);

comment on table pong_group is
'拨测目标树形分组：层级由 tree_code 路径编码表达，code 为报警分类稳定编码';

comment on column pong_group.code is
'稳定分类编码，新增后不可修改；用于报警/消息分类对账';

comment on column pong_group.tree_code is
'路径枚举树编码：每层 3 位数字，如 001 / 001002；由服务端维护';

/*==============================================================*/
/* Table: pong_target                                            */
/*==============================================================*/
create table pong_target (
   id                   INT8                 not null,
   code                 VARCHAR(50)          not null,
   event_code           VARCHAR(80)          not null,
   name                 VARCHAR(50)          not null,
   group_id             INT8,
   protocol             INT2                 not null,
   address              VARCHAR(500)         not null,
   config_json          TEXT                 not null,
   secret_json          TEXT,
   secret_names_json    TEXT,
   tags_json            TEXT,
   severity             INT2                 not null,
   interval_ms          INT8                 not null,
   timeout_ms           INT8                 not null,
   fail_threshold       INT4                 not null,
   recover_threshold    INT4                 not null,
   silence_until_ms     INT8,
   enabled              BOOL                 not null default true,
   remark               VARCHAR(200),
   creater_id           INT8                 not null,
   create_ms            INT8                 not null,
   updater_id           INT8                 not null,
   update_ms            INT8                 not null,
   constraint PK_PONG_TARGET primary key (id),
   constraint FK_PONG_TARGET_GROUP foreign key (group_id)
      references pong_group (id) on delete restrict on update restrict
);

comment on table pong_target is
'拨测目标：一行 = 一种协议的一个探测对象及其阈值、周期和报警配置';

comment on column pong_target.event_code is
'稳定报警事件码 pong.target.<ID>，新增后不可修改；目标删除后也不复用';

comment on column pong_target.address is
'展示与检索用目标地址；真实 URL/host/port 等以 config_json 的规范化内容为准';

comment on column pong_target.config_json is
'版本化、严格校验的非敏感协议配置 JSON，不含明文秘密请求头';

comment on column pong_target.secret_json is
'AES-256-GCM 加密的秘密请求头 JSON；VO、日志和报警 labels 均不返回';

comment on column pong_target.secret_names_json is
'已配置秘密请求头名称 JSON 数组，供编辑页展示；不含秘密值';

comment on column pong_target.tags_json is
'结构化标签 JSON 对象，用于筛选及报警模板变量';

comment on column pong_target.protocol is
'协议：0=ICMP，1=TCP，2=HTTP，3=DNS，4=TLS';

comment on column pong_target.severity is
'严重程度：0=一般，1=较重，2=严重，3=紧急';

comment on column pong_target.fail_threshold is
'连续失败达到该次数才上报报警，范围 1..=60';

comment on column pong_target.recover_threshold is
'连续健康达到该次数才上报恢复，范围 1..=60';

comment on column pong_target.enabled is
'是否启用；只允许列表行内动作修改，编辑表单不提交状态';

/*==============================================================*/
/* Table: pong_target_state                                     */
/*==============================================================*/
create table pong_target_state (
   id                   INT8                 not null,
   target_id            INT8                 not null,
   event_code           VARCHAR(80)          not null,
   status               INT2                 not null,
   fail_count           INT4                 not null default 0,
   success_count        INT4                 not null default 0,
   breach_since_ms      INT8,
   last_ok_ms           INT8,
   last_run_ms          INT8,
   next_check_ms        INT8                 not null,
   recovered_ms         INT8,
   last_duration_ms     INT4,
   last_metrics_json    TEXT,
   last_error_kind      VARCHAR(50),
   last_error_msg       TEXT,
   alerted_status       INT2,
   last_alert_ms        INT8,
   last_trigger_ms      INT8,
   failure_round        INT8                 not null default 0,
   pending_close_kind   INT2,
   pending_close_ms     INT8,
   pending_close_round  INT8,
   lease_token          VARCHAR(64),
   lease_until_ms       INT8,
   creater_id           INT8                 not null,
   create_ms            INT8                 not null,
   updater_id           INT8                 not null,
   update_ms            INT8                 not null,
   constraint PK_PONG_TARGET_STATE primary key (id)
);

comment on table pong_target_state is
'目标当前状态与执行租约；每个目标一行，保留报警确认及待收口信息。无外键，删除目标后留待报警收口';

comment on column pong_target_state.status is
'当前状态：0=健康，1=异常，2=探测失败，3=未探测';

comment on column pong_target_state.alerted_status is
'已获报警中心确认的上报状态；有值表示远端仍有未收口报警，close 成功后才清空';

comment on column pong_target_state.last_trigger_ms is
'当前异常轮次 trigger 的幂等时间；同一轮失败重试保持不变，恢复/新异常轮次才更换';

comment on column pong_target_state.pending_close_kind is
'待收口类别：1=恢复正常，2=巡检终止；close 成功后与 pending_close_ms 一起清空';

comment on column pong_target_state.failure_round is
'故障轮次序号；每次从连续健康转为失败时递增，重新启用也开始新轮次，不随报警收口重置';

comment on column pong_target_state.pending_close_round is
'待收口对应的故障轮次；close 成功后仅清理该轮次，新轮次状态保留';

comment on column pong_target_state.lease_token is
'本次执行租约随机令牌；完成时必须匹配，避免旧执行者覆盖新租约';

comment on column pong_target_state.lease_until_ms is
'租约到期毫秒时间戳；过期后其他执行者可接管崩溃任务';

/*==============================================================*/
/* Table: pong_probe_run                                        */
/*==============================================================*/
create table pong_probe_run (
   id                   INT8                 not null,
   target_id            INT8                 not null,
   target_code          VARCHAR(50)          not null,
   target_name          VARCHAR(50)          not null,
   protocol             INT2                 not null,
   check_ms             INT8                 not null,
   status               INT2                 not null,
   duration_ms          INT4                 not null,
   metrics_json         TEXT,
   detail_json          TEXT,
   error_kind           VARCHAR(50),
   error_msg            TEXT,
   manual               BOOL                 not null default false,
   creater_id           INT8                 not null,
   create_ms            INT8                 not null,
   updater_id           INT8                 not null,
   update_ms            INT8                 not null,
   constraint PK_PONG_PROBE_RUN primary key (id)
);

comment on table pong_probe_run is
'实际探测历史：只读、按保留期分批清理；保存目标快照，不建目标外键';

comment on column pong_probe_run.metrics_json is
'统一测量指标 JSON，如 durationMs、sent、received、lossPercent、rttAvgMs';

comment on column pong_probe_run.detail_json is
'协议详情与断言结果 JSON；写入前截断并屏蔽秘密请求头';

comment on column pong_probe_run.manual is
'是否为用户立即探测；试跑不落本表';
