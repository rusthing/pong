import { AlertTriangle, CheckCircle2 } from 'lucide-react';
import type { PongProbeResultVo } from '@/api/types';
import { formatDurationMs, prettyJson, statusLabel } from '@/dic';
import { Badge } from '@/components/ui/primitives';
import { StatusBadge } from '@/components/StatusTag';

/** 试跑、立即执行和历史详情共用；原始 JSON 保留协议细节与断言。 */
export function ProbeResultView({
  result,
  title = '执行结果',
}: {
  result: Pick<PongProbeResultVo, 'status' | 'durationMs' | 'metricsJson' | 'detailJson' | 'errorKind' | 'errorMsg' | 'busy'>;
  title?: string;
}) {
  if (result.busy) {
    return (
      <div className="rounded-lg border border-warn/25 bg-warn-soft px-3 py-2.5 text-[12px] text-warn">
        目标正在执行，本次没有重复运行；请稍后刷新查看最新结果。
      </div>
    );
  }
  return (
    <div className="min-w-0 space-y-3">
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-[12px] font-medium text-ink-soft">{title}</span>
        <StatusBadge status={result.status} />
        <Badge tone="neutral">{formatDurationMs(result.durationMs)}</Badge>
        {result.errorKind && <Badge tone="danger">{result.errorKind}</Badge>}
      </div>
      {result.errorMsg && (
        <div className="flex items-start gap-2 rounded-lg border border-danger/20 bg-danger-soft px-3 py-2 text-[12px] leading-relaxed text-danger">
          <AlertTriangle size={15} className="mt-0.5 shrink-0" />
          <span className="min-w-0 break-words [overflow-wrap:anywhere]">{result.errorMsg}</span>
        </div>
      )}
      <div className="grid min-w-0 gap-3 lg:grid-cols-2">
        <div className="min-w-0">
          <p className="mb-1 text-[11.5px] font-medium text-muted">测量指标</p>
          <pre className="pong-json-view max-h-64 overflow-auto whitespace-pre-wrap break-words rounded-lg border border-line bg-sunken p-2.5 text-[11px] leading-relaxed">
            {prettyJson(result.metricsJson)}
          </pre>
        </div>
        <div className="min-w-0">
          <p className="mb-1 text-[11.5px] font-medium text-muted">协议详情 / 断言</p>
          <pre className="pong-json-view max-h-64 overflow-auto whitespace-pre-wrap break-words rounded-lg border border-line bg-sunken p-2.5 text-[11px] leading-relaxed">
            {prettyJson(result.detailJson)}
          </pre>
        </div>
      </div>
      {!result.errorMsg && result.status === 0 && (
        <p className="flex items-center gap-1.5 text-[11.5px] text-success">
          <CheckCircle2 size={14} /> 本次{statusLabel(result.status)}，全部断言与质量阈值满足。
        </p>
      )}
    </div>
  );
}
