import type { ProbeStatus } from '@/api/types';
import { STATUS_LABEL } from '@/dic';
import { Badge } from '@/components/ui/primitives';

const TONE = {
  0: 'success',
  1: 'warn',
  2: 'danger',
  3: 'neutral',
} as const;

export function StatusBadge({ status }: { status: ProbeStatus }) {
  return <Badge tone={TONE[status] ?? 'neutral'} dot={status !== 3}>{STATUS_LABEL[status] ?? `状态 ${status}`}</Badge>;
}

/** 状态标签的兼容导出名；新页面可直接使用 StatusBadge。 */
export function StatusTag({ status }: { status: ProbeStatus }) {
  return <StatusBadge status={status} />;
}
