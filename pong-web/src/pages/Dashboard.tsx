import { useCallback, useEffect, useState } from 'react';
import { Link } from 'react-router-dom';
import {
  Activity,
  AlertTriangle,
  BellRing,
  CheckCircle2,
  Clock3,
  Gauge,
  PauseCircle,
  RadioTower,
  XCircle,
} from 'lucide-react';
import type { PongOverviewVo, PongProbeRunVo } from '@/api/types';
import { targetApi } from '@/api/target';
import { runApi } from '@/api/run';
import { formatDurationMs, formatMs, formatPercent, protocolLabel, toNumber } from '@/dic';
import { SpecTable } from '@/components/SpecTable';
import { StatusBadge } from '@/components/StatusTag';
import { Alert, Card } from '@/components/ui/compat';
import { Button, PageHeader, StatCard } from '@/components/ui/primitives';

const EMPTY: PongOverviewVo = {
  targetTotal: '0',
  targetEnabled: '0',
  healthyCount: '0',
  unhealthyCount: '0',
  errorCount: '0',
  unknownCount: '0',
  silencedCount: '0',
  openAlertCount: '0',
  runCount24h: '0',
  successCount24h: '0',
  successRate24h: null,
};

export default function Dashboard() {
  const [overview, setOverview] = useState<PongOverviewVo>(EMPTY);
  const [runs, setRuns] = useState<PongProbeRunVo[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState('');

  const load = useCallback(async () => {
    setLoading(true);
    setError('');
    try {
      const [counts, page] = await Promise.all([
        targetApi.overview(),
        runApi.page({ pageNum: 1, pageSize: 8 }),
      ]);
      setOverview(counts ?? EMPTY);
      setRuns(page.list);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => { void load(); }, [load]);

  return (
    <div className="min-w-0">
      <PageHeader
        title="拨测概览"
        subtitle="目标健康、报警与最近 24 小时探测结果，计数均来自服务端聚合。"
        actions={<Link to="/targets"><Button variant="primary" icon={<RadioTower size={14} />}>管理目标</Button></Link>}
      />
      {error && <Alert type="error" showIcon message="概览加载失败" description={error} className="mb-4" />}
      <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
        <StatCard label="目标总数" value={toNumber(overview.targetTotal)} icon={<RadioTower size={17} />} footer={`已启用 ${toNumber(overview.targetEnabled)}`} />
        <StatCard label="健康" value={toNumber(overview.healthyCount)} accent="success" icon={<CheckCircle2 size={17} />} footer="最近状态满足全部断言与阈值" />
        <StatCard label="异常 / 失败" value={`${toNumber(overview.unhealthyCount)} / ${toNumber(overview.errorCount)}`} accent="danger" icon={<XCircle size={17} />} footer={`未探测 ${toNumber(overview.unknownCount)}`} />
        <StatCard label="未收口报警" value={toNumber(overview.openAlertCount)} accent="warn" icon={<BellRing size={17} />} footer={`静默中 ${toNumber(overview.silencedCount)}`} />
      </div>
      <div className="mt-3 grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
        <StatCard label="24 小时探测" value={toNumber(overview.runCount24h)} icon={<Activity size={17} />} footer={`成功 ${toNumber(overview.successCount24h)} 次`} />
        <StatCard label="24 小时成功率" value={formatPercent(overview.successRate24h)} accent={overview.successRate24h == null ? 'default' : overview.successRate24h >= 95 ? 'success' : 'warn'} icon={<Gauge size={17} />} footer={overview.successRate24h == null ? '窗口内还没有探测记录' : '按实际完成次数计算'} />
        <StatCard label="静默目标" value={toNumber(overview.silencedCount)} icon={<PauseCircle size={17} />} footer="静默不停止探测与历史记录" />
        <StatCard label="未探测" value={toNumber(overview.unknownCount)} icon={<Clock3 size={17} />} footer="包括从未执行与状态未知的目标" />
      </div>

      <Card
        className="mt-4"
        title="最近运行"
        extra={<Link to="/runs"><Button size="xs" variant="ghost">全部记录</Button></Link>}
        loading={loading}
      >
        {!loading && !runs.length && !error ? (
          <div className="flex items-center gap-2 py-8 text-[12.5px] text-muted">
            <AlertTriangle size={15} /> 还没有运行记录；目标到点或手动执行后会出现在这里。
          </div>
        ) : (
          <SpecTable<PongProbeRunVo>
            pageKey="pong-dashboard-runs"
            fill={false}
            seq={false}
            tools={["refresh"]}
            onReload={load}
            rowKey="id"
            pagination={false}
            dataSource={runs}
            minWidth={900}
            columns={[
              { title: '目标', dataIndex: 'targetName', width: 200, render: (value: string, row) => <div className="min-w-0"><div className="truncate font-medium text-ink">{value}</div><div className="truncate font-mono text-[10.5px] text-muted">{row.targetCode}</div></div> },
              { title: '时间', dataIndex: 'checkMs', width: 165, render: (value: string) => formatMs(value) },
              { title: '结果', dataIndex: 'status', width: 100, render: (value) => <StatusBadge status={value} /> },
              { title: '协议', dataIndex: 'protocol', width: 90, render: (value: number) => protocolLabel(value) },
              { title: '触发', dataIndex: 'manual', width: 80, render: (value: boolean) => value ? '手动' : '定时' },
              { title: '耗时', dataIndex: 'durationMs', width: 90, render: (value: number) => formatDurationMs(value) },
              { title: '错误', dataIndex: 'errorMsg', ellipsis: true, render: (value?: string | null) => value ? <span className="text-danger" title={value}>{value}</span> : '—' },
            ]}
          />
        )}
      </Card>
    </div>
  );
}
