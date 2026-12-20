/**
 * # 状态标签（pong 侧）
 *
 * 徽标本体走 kit 的 `ui/status-tag`（`variant="badge"`：带状态点，概览页一眼分辨），
 * 这里只把探测状态的字典与颜色接上去。
 */
import type { ProbeStatus } from '@/api/types';
import { STATUS_LABEL } from '@/dic';
import { StatusTag as KitStatusTag, type StatusItem } from '@/components/ui/status-tag';

const PROBE_ITEMS: StatusItem<ProbeStatus>[] = [
  { value: 0, label: STATUS_LABEL[0], color: 'success' },
  { value: 1, label: STATUS_LABEL[1], color: 'warn' },
  { value: 2, label: STATUS_LABEL[2], color: 'danger' },
  { value: 3, label: STATUS_LABEL[3], color: 'neutral' },
];

export function StatusBadge({ status }: { status: ProbeStatus }) {
  return <KitStatusTag items={PROBE_ITEMS} value={status} variant={status === 3 ? 'tag' : 'badge'} />;
}

/** 状态标签的兼容导出名；新页面可直接使用 StatusBadge。 */
export function StatusTag({ status }: { status: ProbeStatus }) {
  return <StatusBadge status={status} />;
}
