import { useEffect, useRef, useState } from 'react';
import { RefreshCw, RotateCcw } from 'lucide-react';
import type { Id, PongProbeRunVo, PongTargetVo, ProbeProtocol, ProbeStatus } from '@/api/types';
import { runApi } from '@/api/run';
import { targetApi } from '@/api/target';
import { usePaged } from '@/hooks/usePaged';
import {
  PROTOCOL_OPTIONS,
  STATUS_OPTIONS,
  datetimeLocalToMs,
  formatDurationMs,
  formatMs,
  protocolLabel,
} from '@/dic';
import { SpecTable } from '@/components/SpecTable';
import { StatusBadge } from '@/components/StatusTag';
import { ProbeResultView } from '@/components/ProbeResultView';
import { Button, ErrorBlock, Input, PageHeader, Select } from '@/components/ui/primitives';
import { DateRangePicker } from '@/components/ui/date-range-picker';
import { minuteText } from '@/lib/date-range';

/** 相对窗口：结束取「现在」，分钟精度。 */
function relativeRange(hours: number): { start: string; end: string } {
  const end = new Date();
  return { start: minuteText(new Date(end.getTime() - hours * 3_600_000)), end: minuteText(end) };
}

export default function RunsPage() {
  const page = usePaged<PongProbeRunVo>(runApi.page, {}, 20);
  const [targets, setTargets] = useState<PongTargetVo[]>([]);
  const [targetId, setTargetId] = useState('');
  const [status, setStatus] = useState('');
  const [protocol, setProtocol] = useState('');
  const [manual, setManual] = useState('');
  const [begin, setBegin] = useState('');
  const [end, setEnd] = useState('');
  const [keyword, setKeyword] = useState('');
  const [expandedKeys, setExpandedKeys] = useState<Id[]>([]);

  useEffect(() => {
    targetApi.list().then(setTargets).catch(() => setTargets([]));
  }, []);

  const filters = () => ({
    targetId: targetId || undefined,
    status: status === '' ? undefined : Number(status),
    protocol: protocol === '' ? undefined : Number(protocol),
    manual: manual === '' ? undefined : manual === 'true',
    beginMs: datetimeLocalToMs(begin),
    endMs: datetimeLocalToMs(end),
    keyword: keyword.trim() || undefined,
  });

  const apply = () => page.search(filters());
  // 及时查询：时间与关键字停顿 350ms 自动提交，工具栏不再放「查询」按钮。
  const firstRun = useRef(true);
  useEffect(() => {
    if (firstRun.current) {
      firstRun.current = false;
      return;
    }
    const timer = window.setTimeout(() => page.search(filters()), 350);
    return () => window.clearTimeout(timer);
    // filters 由上面的 state 派生，依赖只列真正变化的输入
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [keyword, begin, end]);

  const reset = () => {
    setTargetId(''); setStatus(''); setProtocol(''); setManual(''); setBegin(''); setEnd(''); setKeyword('');
    page.search({});
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <PageHeader
        title="运行记录"
        subtitle="每次实际探测落一条历史；草稿试跑不写记录。时间范围为左闭右开。"
        actions={<Button variant="ghost" icon={<RefreshCw size={14} />} onClick={page.reload}>刷新</Button>}
      />
      <section className="flex min-h-0 flex-1 flex-col rounded-[14px] border border-line bg-surface p-3 shadow-panel">
        <div className="mb-3 flex flex-wrap items-center gap-2">
          <Select className="w-[220px]" value={targetId} onChange={(event) => { setTargetId(event.target.value); page.search({ ...filters(), targetId: event.target.value || undefined }); }}>
            <option value="">全部目标</option>
            {targets.map((target) => <option key={target.id} value={target.id}>{target.name}（{target.code}）</option>)}
          </Select>
          <Select className="w-[126px]" value={status} onChange={(event) => { setStatus(event.target.value); page.search({ ...filters(), status: event.target.value === '' ? undefined : Number(event.target.value) }); }}>
            <option value="">全部结果</option>
            {STATUS_OPTIONS.filter((item) => item.value !== 3).map((item) => <option key={item.value} value={item.value}>{item.label}</option>)}
          </Select>
          <Select className="w-[126px]" value={protocol} onChange={(event) => { setProtocol(event.target.value); page.search({ ...filters(), protocol: event.target.value === '' ? undefined : Number(event.target.value) }); }}>
            <option value="">全部协议</option>
            {PROTOCOL_OPTIONS.map((item) => <option key={item.value} value={item.value}>{item.label}</option>)}
          </Select>
          <Select className="w-[120px]" value={manual} onChange={(event) => { setManual(event.target.value); page.search({ ...filters(), manual: event.target.value === '' ? undefined : event.target.value === 'true' }); }}>
            <option value="">全部触发</option>
            <option value="true">手动执行</option>
            <option value="false">定时执行</option>
          </Select>
          <DateRangePicker
            label="开始时间"
            precision="datetime"
            value={{ start: begin, end }}
            onChange={(next) => { setBegin(next.start ?? ''); setEnd(next.end ?? ''); }}
            presets={[
              { label: '最近 1 小时', value: () => relativeRange(1) },
              { label: '最近 24 小时', value: () => relativeRange(24) },
              { label: '最近 7 天', value: () => relativeRange(24 * 7) },
            ]}
          />
          <Input className="w-[190px]" value={keyword} onChange={(event) => setKeyword(event.target.value)} onKeyDown={(event) => { if (event.key === 'Enter') { event.preventDefault(); apply(); } }} placeholder="目标名称 / 编码 / 错误" />
          <button
            type="button"
            aria-label="重置筛选条件"
            title="重置筛选条件"
            onClick={reset}
            className="inline-flex size-8 items-center justify-center rounded-md border border-transparent text-muted transition-colors hover:bg-sunken hover:text-ink"
          >
            <RotateCcw size={15} />
          </button>
        </div>
        {page.error && <ErrorBlock error={page.error} title="运行记录加载失败" onRetry={page.reload} />}
        {!page.error && (
          <SpecTable<PongProbeRunVo>
            pageKey="pong-runs"
            rowKey="id"
            loading={page.loading}
            dataSource={page.data.list}
            minWidth={1280}
            seq={false}
            onReload={page.reload}
            expandable={{
              expandedRowKeys: expandedKeys,
              onExpandedRowsChange: (keys) => setExpandedKeys(keys.map(String)),
              expandedRowRender: (row) => (
                <ProbeResultView
                  title="本次探测详情"
                  result={{
                    status: row.status,
                    durationMs: String(row.durationMs),
                    metricsJson: row.metricsJson ?? '{}',
                    detailJson: row.detailJson ?? '{}',
                    errorKind: row.errorKind,
                    errorMsg: row.errorMsg,
                    busy: false,
                  }}
                />
              ),
            }}
            pagination={{
              current: page.pageNum,
              pageSize: page.pageSize,
              total: page.data.total,
              showSizeChanger: true,
              showTotal: (total) => `共 ${total} 条`,
              onChange: (nextPage, nextSize) => {
                if (nextSize !== page.pageSize) page.setPageSize(nextSize);
                else page.setPageNum(nextPage);
              },
            }}
            columns={[
              { title: '目标', dataIndex: 'targetName', width: 210, fixed: 'left', render: (value: string, row) => <div className="min-w-0"><div className="truncate font-medium text-ink" title={value}>{value}</div><div className="truncate font-mono text-[10.5px] text-muted">{row.targetCode}</div></div> },
              { title: '执行时间', dataIndex: 'checkMs', width: 165, render: (value: Id) => formatMs(value) },
              { title: '结果', dataIndex: 'status', width: 104, render: (value: ProbeStatus) => <StatusBadge status={value} /> },
              { title: '协议', dataIndex: 'protocol', width: 92, render: (value: ProbeProtocol) => protocolLabel(value) },
              { title: '触发', dataIndex: 'manual', width: 90, render: (value: boolean) => value ? '手动' : '定时' },
              { title: '耗时', dataIndex: 'durationMs', width: 92, render: (value: number) => formatDurationMs(value) },
              { title: '错误类别', dataIndex: 'errorKind', width: 130, render: (value?: string | null) => value ? <span className="break-all font-mono text-[11px] text-danger">{value}</span> : '—' },
              { title: '错误摘要', dataIndex: 'errorMsg', ellipsis: true, render: (value?: string | null) => value ? <span className="text-danger" title={value}>{value}</span> : '—' },
            ]}
            locale={{ emptyText: '当前筛选条件下还没有运行记录' }}
          />
        )}
      </section>
    </div>
  );
}
