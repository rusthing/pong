import type { ProbeProtocol, ProbeStatus, TargetSeverity } from '@/api/types';

export const PROTOCOL_OPTIONS: Array<{ value: ProbeProtocol; label: string }> = [
  { value: 0, label: 'ICMP' },
  { value: 1, label: 'TCP' },
  { value: 2, label: 'HTTP' },
  { value: 3, label: 'DNS' },
  { value: 4, label: 'TLS 证书' },
];

export const STATUS_OPTIONS: Array<{ value: ProbeStatus; label: string }> = [
  { value: 0, label: '健康' },
  { value: 1, label: '异常' },
  { value: 2, label: '探测失败' },
  { value: 3, label: '未探测' },
];

export const SEVERITY_OPTIONS: Array<{ value: TargetSeverity; label: string }> = [
  { value: 0, label: '一般' },
  { value: 1, label: '较重' },
  { value: 2, label: '严重' },
  { value: 3, label: '紧急' },
];

export const PROTOCOL_LABEL: Record<ProbeProtocol, string> = {
  0: 'ICMP',
  1: 'TCP',
  2: 'HTTP',
  3: 'DNS',
  4: 'TLS 证书',
};

export const STATUS_LABEL: Record<ProbeStatus, string> = {
  0: '健康',
  1: '异常',
  2: '探测失败',
  3: '未探测',
};

export const STATUS_COLOR: Record<ProbeStatus, 'success' | 'warn' | 'danger' | 'default'> = {
  0: 'success',
  1: 'warn',
  2: 'danger',
  3: 'default',
};

export const SEVERITY_LABEL: Record<TargetSeverity, string> = {
  0: '一般',
  1: '较重',
  2: '严重',
  3: '紧急',
};

export const SEVERITY_TONE: Record<TargetSeverity, 'neutral' | 'info' | 'warn' | 'danger'> = {
  0: 'neutral',
  1: 'info',
  2: 'warn',
  3: 'danger',
};

export function protocolLabel(value: number | null | undefined): string {
  return PROTOCOL_LABEL[Number(value) as ProbeProtocol] ?? `协议 ${value ?? '—'}`;
}

export function statusLabel(value: number | null | undefined): string {
  return STATUS_LABEL[Number(value) as ProbeStatus] ?? `状态 ${value ?? '—'}`;
}

export function severityLabel(value: number | null | undefined): string {
  return SEVERITY_LABEL[Number(value) as TargetSeverity] ?? `级别 ${value ?? '—'}`;
}

export function toNumber(value: unknown, fallback = 0): number {
  const parsed = Number(value);
  return Number.isFinite(parsed) ? parsed : fallback;
}

export function formatMs(value?: string | number | null): string {
  if (value === undefined || value === null || value === '') return '—';
  const date = new Date(Number(value));
  if (Number.isNaN(date.getTime())) return String(value);
  const pad = (part: number) => String(part).padStart(2, '0');
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

export function formatDurationMs(value?: number | string | null): string {
  if (value === undefined || value === null || value === '') return '—';
  const ms = Number(value);
  if (!Number.isFinite(ms)) return String(value);
  if (ms < 1000) return `${Math.round(ms)} ms`;
  if (ms < 60_000) return `${(ms / 1000).toFixed(2)} s`;
  return `${(ms / 60_000).toFixed(1)} min`;
}

export function formatPercent(value?: number | null): string {
  if (value === undefined || value === null || !Number.isFinite(value)) return '—';
  return `${value.toFixed(2)}%`;
}

export function parseJson<T>(raw: string | null | undefined, fallback: T): T {
  if (!raw) return fallback;
  try {
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

export function prettyJson(raw?: string | null): string {
  if (!raw) return '—';
  try {
    return JSON.stringify(JSON.parse(raw), null, 2);
  } catch {
    return raw;
  }
}

/** datetime-local 值转毫秒；空值由调用方决定是否不传。 */
export function datetimeLocalToMs(value: string): string | undefined {
  if (!value) return undefined;
  const ms = new Date(value).getTime();
  return Number.isFinite(ms) ? String(ms) : undefined;
}

export function msToDatetimeLocal(value?: string | number | null): string {
  if (value === undefined || value === null || value === '') return '';
  const date = new Date(Number(value));
  if (Number.isNaN(date.getTime())) return '';
  const pad = (part: number) => String(part).padStart(2, '0');
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}
