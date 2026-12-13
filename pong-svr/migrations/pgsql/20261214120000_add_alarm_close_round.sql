-- 为报警收口绑定故障轮次，避免旧 Recovered/Stopped 成功后清除等待期间
-- 新产生的失败计数、异常起点和 trigger 幂等时间。
alter table pong_target_state
    add column if not exists failure_round INT8 not null default 0;

alter table pong_target_state
    add column if not exists pending_close_round INT8;

comment on column pong_target_state.failure_round is
'故障轮次序号；每次从连续健康转为失败时递增，重新启用也开始新轮次，不随报警收口重置';

comment on column pong_target_state.pending_close_round is
'待收口对应的故障轮次；close 成功后仅清理该轮次，新轮次状态保留';
