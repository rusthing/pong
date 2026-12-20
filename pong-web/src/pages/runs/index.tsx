import { useCallback, useEffect, useRef, useState } from 'react';
import { RefreshCw, RotateCcw } from 'lucide-react';
import type { Id, PongProbeRunVo, ProbeProtocol, ProbeStatus } from '@/api/types';
import { runApi } from '@/api/run';
import type { QueryParams } from '@/api/client';
import { usePagedQuery } from '@/lib/usePagedQuery';
import {
  PROTOCOL_OPTIONS,
  STATUS_OPTIONS,
  formatDurationMs,
  formatMs,
  protocolLabel,
} from '@/dic';
import { SpecTable, specColumnFilterParams, type SpecColumn } from '@/components/SpecTable';
import type { ColumnFilterValues } from '@/components/crud/column-filter';
import { StatusBadge } from '@/components/StatusTag';
import { ProbeResultView } from '@/components/ProbeResultView';
import { Button, ErrorBlock, Input, PageHeader } from '@/components/ui/primitives';

export default function RunsPage() {
  const page = usePagedQuery<PongProbeRunVo>(runApi.searchPage, {}, 20, 'pong-runs-page');
  const [keyword, setKeyword] = useState('');
  const [columnFilters, setColumnFilters] = useState<ColumnFilterValues>({});
  const [expandedKeys, setExpandedKeys] = useState<Id[]>([]);

  /** 列筛选一律走服务端检索参数：字段名用实体列 snake_case，历史表没有聚合列。 */
  const columns: SpecColumn<PongProbeRunVo>[] = [
    {
      title: '目标', dataIndex: 'targetName', width: 210, fixed: 'left',
      filter: { field: 'target_name', type: 'code' },
      render: (value: string, row) => <div className="min-w-0"><div className="truncate font-medium text-ink" title={value}>{value}</div><div className="truncate font-mono text-[10.5px] text-muted">{row.targetCode}</div></div>,
    },
    {
      title: '执行时间', dataIndex: 'checkMs', width: 165,
      filter: { field: 'check_ms', type: 'date', precision: 'datetime' },
      render: (value: Id) => formatMs(value),
    },
    {
      title: '结果', dataIndex: 'status', width: 104,
      filter: {
        field: 'status', type: 'number', required: true,
        options: STATUS_OPTIONS.filter((item) => item.value !== 3).map((item) => ({ value: String(item.value), label: item.label })),
      },
      render: (value: ProbeStatus) => <StatusBadge status={value} />,
    },
    {
      title: '协议', dataIndex: 'protocol', width: 92,
      filter: { field: 'protocol', type: 'number', required: true, options: PROTOCOL_OPTIONS.map((item) => ({ value: String(item.value), label: item.label })) },
      render: (value: ProbeProtocol) => protocolLabel(value),
    },
    {
      title: '触发', dataIndex: 'manual', width: 90,
      filter: { field: 'manual', type: 'boolean', required: true },
      render: (value: boolean) => value ? '手动' : '定时',
    },
    {
      title: '耗时', dataIndex: 'durationMs', width: 92,
      filter: { field: 'duration_ms', type: 'number' },
      render: (value: number) => formatDurationMs(value),
    },
    {
      title: '错误类别', dataIndex: 'errorKind', width: 130,
      filter: { field: 'error_kind', type: 'text', emptyOp: 'null' },
      render: (value?: string | null) => value ? <span className="break-all font-mono text-[11px] text-danger">{value}</span> : '—',
    },
    {
      title: '错误摘要', dataIndex: 'errorMsg', ellipsis: true,
      filter: { field: 'error_msg', type: 'text' },
      render: (value?: string | null) => value ? <span className="text-danger" title={value}>{value}</span> : '—',
    },
  ];

  const query = useCallback((overrides: QueryParams = {}): QueryParams => ({
    ...specColumnFilterParams(columns, columnFilters),
    _keyword: keyword.trim() || undefined,
    ...overrides,
  }), [columns, columnFilters, keyword]);

  const apply = () => page.search(query());
  // 及时查询：关键字停顿 350ms 自动提交，工具栏不再放「查询」按钮。
  const firstRun = useRef(true);
  useEffect(() => {
    if (firstRun.current) {
      firstRun.current = false;
      return;
    }
    const timer = window.setTimeout(() => page.search(query()), 350);
    return () => window.clearTimeout(timer);
    // query 由 state 派生，依赖只列真正变化的输入
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [keyword]);

  const reset = () => {
    setKeyword(''); setColumnFilters({});
    page.search({});
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <PageHeader
        title="运行记录"
        subtitle="每次实际探测落一条历史；草稿试跑不写记录。时间范围按「执行时间」列的区间筛选取闭区间。"
        actions={<Button variant="ghost" icon={<RefreshCw size={14} />} onClick={page.reload}>刷新</Button>}
      />
      <section className="flex min-h-0 flex-1 flex-col rounded-[14px] border border-line bg-surface p-3 shadow-panel">
        <div className="mb-3 flex flex-wrap items-center gap-2">
          {/* 目标 / 结果 / 协议 / 触发 / 执行时间已收口到表头列筛选，筛选行只留关键字。 */}
          <Input className="w-[220px]" value={keyword} onChange={(event) => setKeyword(event.target.value)} onKeyDown={(event) => { if (event.key === 'Enter') { event.preventDefault(); apply(); } }} placeholder="目标名称 / 编码 / 错误（回车查询）" />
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
            columnFilters={columnFilters}
            onColumnFiltersChange={(next) => { setColumnFilters(next); page.search(query(specColumnFilterParams(columns, next))); }}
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
            columns={columns}
            locale={{ emptyText: '当前筛选条件下还没有运行记录' }}
          />
        )}
      </section>
    </div>
  );
}
