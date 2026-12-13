/**
 * # 消息中心（msg-svr）接口
 *
 * 报警通知的接收人属于消息中心，不落 pong 库。拨测目标页要读写「某个事件编码对应
 * 的消息目标」时，直接调 msg-svr，保证 pong 只做展示入口，配置只有一份。
 *
 * 开发态 `MSG_API_BASE` 留空，由 vite 把 `/msg/**` 反代到 msg-svr:9002；生产态
 * 网关前缀是 `/msg-rs-svr`，见 `.env.production`。
 */

import { MSG_API_BASE, apiDeleteAt, apiGetListAt, apiPostAt, apiPutAt } from './client';
import type { Id } from './types';

/** 消息 */
export interface MsgMessageRow {
  id: Id;
  eventCode: string;
  name: string;
  enabled: boolean;
}

/** 目标类别 */
export interface MsgTargetCategoryRow {
  id: Id;
  code: string;
  name: string;
  allowBroadcast: boolean;
  /** 非人员类别才用：从消息 labels 取目标标识 */
  targetKeys?: string | null;
}

/** 渠道 */
export interface MsgChannelRow {
  id: Id;
  channelType: string;
  name: string;
  enabled: boolean;
}

/** 目标类别绑定的渠道（决定新增目标时的默认渠道） */
export interface MsgTargetCategoryChannelRow {
  id: Id;
  targetCategoryId: Id;
  channelId: Id;
  isDefault: boolean;
}

/** 消息目标 */
export interface MsgMessageTargetRow {
  id: Id;
  messageId: Id;
  targetCategoryId: Id;
  targetId: string;
}

/** 消息目标 → 渠道绑定 */
export interface MsgMessageTargetChannelRow {
  id: Id;
  messageTargetId: Id;
  channelId: Id;
}

/** 新增/修改消息目标的请求体 */
export interface MsgMessageTargetInput {
  id?: Id;
  messageId: Id;
  targetCategoryId: Id;
  targetId: string;
  channelIds: Id[];
}

export const msgApi = {
  /** 按事件编码查消息；查不到返回 null */
  messageByEventCode: async (eventCode: string): Promise<MsgMessageRow | null> => {
    const rows = await apiGetListAt<MsgMessageRow>(MSG_API_BASE, '/msg/message/list', { eventCode });
    return rows.find((row) => row.eventCode === eventCode) ?? null;
  },
  targets: (messageId: Id): Promise<MsgMessageTargetRow[]> =>
    apiGetListAt<MsgMessageTargetRow>(MSG_API_BASE, '/msg/message-target/list', { messageId }),
  bindings: (): Promise<MsgMessageTargetChannelRow[]> =>
    apiGetListAt<MsgMessageTargetChannelRow>(MSG_API_BASE, '/msg/message-target-channel/list'),
  categories: (): Promise<MsgTargetCategoryRow[]> =>
    apiGetListAt<MsgTargetCategoryRow>(MSG_API_BASE, '/msg/target-category/list'),
  channels: (): Promise<MsgChannelRow[]> =>
    apiGetListAt<MsgChannelRow>(MSG_API_BASE, '/msg/channel/list', { enabled: true }),
  categoryChannels: (): Promise<MsgTargetCategoryChannelRow[]> =>
    apiGetListAt<MsgTargetCategoryChannelRow>(MSG_API_BASE, '/msg/target-category-channel/list'),
  addTarget: (input: MsgMessageTargetInput): Promise<MsgMessageTargetRow> =>
    apiPostAt<MsgMessageTargetRow>(MSG_API_BASE, '/msg/message-target', input),
  modifyTarget: (input: MsgMessageTargetInput & { id: Id }): Promise<MsgMessageTargetRow> =>
    apiPutAt<MsgMessageTargetRow>(MSG_API_BASE, '/msg/message-target', input),
  removeTarget: (id: Id): Promise<MsgMessageTargetRow> =>
    apiDeleteAt<MsgMessageTargetRow>(MSG_API_BASE, `/msg/message-target/${id}`),
};
