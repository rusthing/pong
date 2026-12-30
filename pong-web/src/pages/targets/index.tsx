import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  BellOff,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  Trash2,
} from 'lucide-react';
import type {
  Id,
  PongGroupTreeVo,
  PongProbeResultVo,
  PongTargetListItemVo,
  ProbeProtocol,
  ProbeStatus,
} from '@/api/types';
import { groupApi } from '@/api/group';
import { targetApi } from '@/api/target';
import type { QueryParams } from '@/api/client';
import { usePagedQuery } from '@/lib/usePagedQuery';
import {
  PROTOCOL_OPTIONS,
  STATUS_OPTIONS,
  formatDurationMs,
  formatMs,
  parseJson,
  prettyJson,
  severityLabel,
  SEVERITY_TONE,
  protocolLabel,
} from '@/dic';
import { flattenGroups } from '@/lib/group-tree';
import { SpecTable, specColumnFilterParams, type SpecColumn, type SpecSort } from '@/components/SpecTable';
import { orderByParam } from '@/lib/table-sort';
import { columnValuesLoader } from '@/lib/crud-api';

const loadColumnValues = columnValuesLoader('/pong/target');
import { DateTimeInput } from '@/components/ui/date-time-input';
import type { ColumnFilterValues } from '@/components/crud/column-filter';
import { StatusBadge } from '@/components/StatusTag';
import { ProbeResultView } from '@/components/ProbeResultView';
import { Badge, Button, ErrorBlock, PageHeader, ResetFiltersButton, SearchInput, Select, Switch } from '@/components/ui/primitives';
import { useToast } from '@/components/ui/overlay';
import { Alert, Form, Input, Modal, Select as CompatSelect, useAuditConfirm } from '@/components/ui/compat';
import { TargetForm } from './TargetForm';

import { listImportConfig } from '@/lib/list-import';

/** 列表导入：经 adm 代理走 IEH，逐行调用 `POST /pong/target`。 */
const importConfig = listImportConfig({
  prefix: "/pong/target",
  title: "探测目标",
  columns: [
    { label: "编码", field: "code", required: true },
    { label: "名称", field: "name", required: true },
    { label: "分组ID", field: "groupId" },
    { label: "协议", field: "protocol", kind: 1, required: true },
    { label: "探测配置", field: "configJson", required: true },
    { label: "标签", field: "tagsJson" },
    { label: "严重程度", field: "severity", kind: 1, required: true },
    { label: "探测周期（毫秒）", field: "intervalMs", kind: 1, required: true },
    { label: "超时（毫秒）", field: "timeoutMs", kind: 1, required: true },
    { label: "失败阈值", field: "failThreshold", kind: 1, required: true },
    { label: "恢复阈值", field: "recoverThreshold", kind: 1, required: true },
    { label: "备注", field: "remark" },
  ],
});

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

interface GroupFormValues {
  name: string;
  parentCode: string;
  remark: string;
}

function latestMetrics(raw?: string | null): Array<[string, string]> {
  const metrics = parseJson<Record<string, unknown>>(raw, {});
  return Object.entries(metrics)
    .filter(([, value]) => ['number', 'string', 'boolean'].includes(typeof value))
    .slice(0, 3)
    .map(([key, value]) => [key, typeof value === 'number' ? String(Math.round(value * 100) / 100) : String(value)]);
}

export default function TargetsPage() {
  const toast = useToast();
  const auditConfirm = useAuditConfirm();
  const page = usePagedQuery<PongTargetListItemVo>(targetApi.searchPageByGroup, {}, 20, 'pong-targets-page');
  const [groups, setGroups] = useState<PongGroupTreeVo[]>([]);
  const [groupsError, setGroupsError] = useState('');
  const [scanTickMs, setScanTickMs] = useState(60_000);
  const [treeCode, setTreeCode] = useState('');
  const [groupId, setGroupId] = useState('');
  const [keyword, setKeyword] = useState('');
  const [columnFilters, setColumnFilters] = useState<ColumnFilterValues>({});
  const [sorts, setSorts] = useState<SpecSort[]>([]);
  const [formOpen, setFormOpen] = useState(false);
  const [editing, setEditing] = useState<PongTargetListItemVo | null>(null);
  const [createGroupId, setCreateGroupId] = useState('');
  const [expandedKeys, setExpandedKeys] = useState<Id[]>([]);
  const [busyId, setBusyId] = useState<Id | null>(null);
  const [result, setResult] = useState<{ title: string; value: PongProbeResultVo } | null>(null);
  const [silenceTarget, setSilenceTarget] = useState<PongTargetListItemVo | null>(null);
  /** 静默截止时刻（毫秒时间戳）：与 DateTimeInput、lib/date-range 同一份换算。 */
  const [silenceUntilMs, setSilenceUntilMs] = useState<number | null>(null);
  const [silenceSaving, setSilenceSaving] = useState(false);
  const [groupEditing, setGroupEditing] = useState<PongGroupTreeVo | null>(null);
  const [groupCreating, setGroupCreating] = useState<{ parentCode: string } | null>(null);
  const [groupSaving, setGroupSaving] = useState(false);
  const [groupForm] = Form.useForm<GroupFormValues>();

  const flatGroups = useMemo(() => flattenGroups(groups), [groups]);
  const groupNames = useMemo(
    () => new Map(flatGroups.map(({ node }) => [String(node.id), node.name])),
    [flatGroups],
  );

  /** 列筛选一律走服务端检索参数：字段名用实体列 snake_case，聚合列不声明 `filter`。 */
  const columns: SpecColumn<PongTargetListItemVo>[] = [
    {
      title: '名称 / 编码', dataIndex: 'name', width: 210, fixed: 'left',
      filter: {
        fields: [
          { label: '名称', field: 'name', type: 'text', required: true, placeholder: '名称包含…' },
          { label: '编码', field: 'code', type: 'text', required: true, placeholder: '编码包含…' },
        ],
      },
      render: (_, row) => (
        <div className="min-w-0">
          <div className="flex items-center gap-1.5">
            <span className="truncate text-[12.5px] font-medium text-ink" title={row.name}>{row.name}</span>
            <Badge tone={SEVERITY_TONE[row.severity]}>{severityLabel(row.severity)}</Badge>
          </div>
          <div className="mt-0.5 truncate font-mono text-[10.5px] text-muted" title={row.code}>{row.code}</div>
        </div>
      ),
    },
    {
      title: '分组', dataIndex: 'groupId', width: 110,
      render: (value: Id | null) => value ? groupNames.get(String(value)) ?? value : '未分组',
      filter: {
        field: 'group_id', type: 'id', emptyOp: 'null', dbValues: true,
        loadOptions: async () => flatGroups.map(({ node }) => ({ value: String(node.id), label: node.name })),
      },
    },
    {
      title: '协议', dataIndex: 'protocol', width: 92,
      render: (value: ProbeProtocol) => protocolLabel(value),
      filter: { field: 'protocol', type: 'number', required: true, options: PROTOCOL_OPTIONS.map((item) => ({ value: String(item.value), label: item.label })) },
    },
    { title: '地址', dataIndex: 'address', width: 220, ellipsis: true, filter: { field: 'address', type: 'text' }, render: (value: string) => <span title={value} className="break-all">{value}</span> },
    {
      title: '状态', dataIndex: 'status', width: 104,
      render: (value: ProbeStatus) => <StatusBadge status={value} />,
      filter: { field: 'status', type: 'number', emptyOp: 'null', options: STATUS_OPTIONS.map((item) => ({ value: String(item.value), label: item.label })) },
    },
    {
      title: '最新指标', dataIndex: 'lastMetricsJson', width: 190,
      render: (value: string | null) => {
        const items = latestMetrics(value);
        return items.length ? <div className="space-y-0.5">{items.map(([key, metric]) => <div key={key} className="truncate font-mono text-[10.5px] text-ink-soft" title={`${key}=${metric}`}>{key}={metric}</div>)}</div> : <span className="text-muted">—</span>;
      },
    },
    { title: '最近耗时', dataIndex: 'lastDurationMs', width: 92, render: (value: number | null) => formatDurationMs(value) },
    { title: '最近执行', dataIndex: 'lastRunMs', width: 158, render: (value: Id | null) => formatMs(value) },
    {
      title: '错误', dataIndex: 'lastErrorMsg', width: 150,
      render: (value: string | null, row) => value ? (
        <button type="button" className="max-w-full truncate text-left text-[11.5px] text-danger hover:underline"
          title={value} onClick={() => setResult({ title: `最近错误 · ${row.name}`, value: rowResult(row) })}>
          {row.lastErrorKind ? `${row.lastErrorKind}: ` : ''}{value}
        </button>
      ) : <span className="text-muted">—</span>,
    },
    {
      title: '静默至', dataIndex: 'silenceUntilMs', width: 158, filter: { field: 'silence_until_ms', type: 'number', emptyOp: 'null' },
      render: (value: Id | null) => value && Number(value) > Date.now() ? <span className="text-warn">{formatMs(value)}</span> : '—',
    },
    {
      title: '启用', dataIndex: 'enabled', filter: { field: 'enabled', type: 'boolean', required: true },
      render: (value: boolean, row) => <Switch size="sm" checked={value} disabled={busyId === row.id} label={value ? '已启用' : '已停用'}
        onChange={(next) => void toggleEnabled(row, next)} />,
    },
    {
      title: '操作', key: 'actions', fixed: 'right', sortable: false,
      render: (_, row) => (
        <div className="flex flex-wrap items-center gap-1" onClick={(event) => event.stopPropagation()}>
          <Button size="xs" variant="ghost" icon={<Pencil size={12} />} onClick={() => openEdit(row)} aria-label="编辑" title="编辑" />
          <Button size="xs" variant="ghost" disabled={busyId === row.id} onClick={() => void testSaved(row)}>试跑</Button>
          <Button size="xs" variant="ghost" icon={<Play size={12} />} disabled={busyId === row.id} onClick={() => void runSaved(row)}>执行</Button>
          <Button size="xs" variant="ghost" icon={<BellOff size={12} />} onClick={() => openSilence(row)}>静默</Button>
          <Button size="xs" variant="ghost" icon={<Trash2 size={12} />} className="text-danger hover:bg-danger-soft" onClick={() => remove(row)} aria-label={`删除 ${row.name}`} />
        </div>
      ),
    },
  ];

  const loadGroups = useCallback(async () => {
    setGroupsError('');
    try {
      setGroups(await groupApi.tree());
    } catch (error) {
      setGroupsError(errorText(error));
    }
  }, []);

  useEffect(() => {
    void loadGroups();
    targetApi.scanConfig().then((config) => setScanTickMs(Number(config.scanTickMs) || 60_000)).catch(() => undefined);
  }, [loadGroups]);

  const openGroupCreate = (parentCode = '') => {
    setGroupEditing(null);
    setGroupCreating({ parentCode });
    groupForm.resetFields();
    groupForm.setFieldsValue({ name: '', parentCode, remark: '' });
  };

  const openGroupEdit = (node: PongGroupTreeVo) => {
    setGroupCreating(null);
    setGroupEditing(node);
    groupForm.resetFields();
    groupForm.setFieldsValue({ name: node.name, parentCode: node.parentCode ?? '', remark: node.remark ?? '' });
  };

  const closeGroupEditor = () => {
    if (groupSaving) return;
    setGroupEditing(null);
    setGroupCreating(null);
  };

  const submitGroup = async () => {
    const values = await groupForm.validateFields();
    setGroupSaving(true);
    try {
      const nextParentCode = values.parentCode || null;
      const payload = {
        name: values.name.trim(),
        // 父级未变化时不提交 parentCode，避免每次普通改名都触发树移动。
        parentCode: groupEditing && nextParentCode === (groupEditing.parentCode ?? null) ? undefined : nextParentCode,
        remark: values.remark?.trim() || null,
      };
      if (groupEditing) await groupApi.modify({ id: groupEditing.id, ...payload });
      else await groupApi.add(payload);
      toast.success(groupEditing ? '分组已保存' : '分组已创建');
      closeGroupEditor();
      await loadGroups();
      page.reload();
    } catch (reason) {
      toast.error('保存分组失败', errorText(reason));
    } finally {
      setGroupSaving(false);
    }
  };

  const removeGroup = (node: PongGroupTreeVo) => {
    void auditConfirm({
      title: `确认删除分组「${node.name}」？`,
      content: `删除会连同其下空的子分组一起清理；若本组或子组仍有拨测目标，服务端会拒绝删除。请输入审核口令。`,
      okText: '删除分组',
      onOk: async () => {
        await groupApi.remove(node.id);
        toast.success('分组已删除');
        if (treeCode && (treeCode === node.treeCode || treeCode.startsWith(node.treeCode))) {
          setTreeCode('');
          setGroupId('');
          page.search({});
        } else {
          page.reload();
        }
        await loadGroups();
      },
    }).catch((reason) => toast.error('删除分组失败', errorText(reason)));
  };

  const editingTreeCode = groupEditing?.treeCode;
  const parentOptions = flatGroups
    .filter(({ node }) => !editingTreeCode || !node.treeCode.startsWith(editingTreeCode))
    .map(({ node, depth }) => ({
      value: node.treeCode,
      label: `${'\u00a0\u00a0'.repeat(depth)}${depth ? '└ ' : ''}${node.name}`,
    }));

  const query = useCallback((overrides: QueryParams = {}): QueryParams => ({
    // 分组子树是业务参数（要展开成 group_id 集合），其余一律列筛选 + `_keyword`。
    tree_code: treeCode || undefined,
    ...specColumnFilterParams(columns, columnFilters),
    _keyword: keyword.trim() || undefined,
    ...(sorts.length > 0 ? { _orderBy: orderByParam(sorts, '') } : {}),
    ...overrides,
  }), [treeCode, keyword, columnFilters, columns, sorts]);

  const applyFilters = (overrides: QueryParams = {}) => page.search(query(overrides));
  const resetFilters = () => {
    setTreeCode(''); setGroupId(''); setKeyword(''); setColumnFilters({}); setSorts([]);
    page.search({});
  };

  const selectTree = (nextTreeCode: string, nextGroupId = '') => {
    setTreeCode(nextTreeCode);
    setGroupId(nextGroupId);
    applyFilters({ treeCode: nextTreeCode || undefined });
  };

  const openCreate = () => {
    setEditing(null);
    setCreateGroupId(treeCode && treeCode !== '__ungrouped' ? groupId : '');
    setFormOpen(true);
  };

  const openEdit = (row: PongTargetListItemVo) => {
    setEditing(row);
    setFormOpen(true);
  };

  const runSaved = async (row: PongTargetListItemVo) => {
    setBusyId(row.id);
    try {
      const results = await targetApi.run([row.id]);
      const first = results?.[0];
      if (first) setResult({ title: `立即执行 · ${row.name}`, value: first });
      toast.success(first?.busy ? '目标正在执行，本次未重复运行' : '立即执行已完成');
      page.reload();
    } catch (error) {
      toast.error('立即执行失败', errorText(error));
    } finally {
      setBusyId(null);
    }
  };

  const testSaved = async (row: PongTargetListItemVo) => {
    setBusyId(row.id);
    try {
      const value = await targetApi.testSaved(row.id);
      setResult({ title: `已保存配置试跑 · ${row.name}`, value });
    } catch (error) {
      toast.error('试跑失败', errorText(error));
    } finally {
      setBusyId(null);
    }
  };

  const toggleEnabled = async (row: PongTargetListItemVo, next: boolean) => {
    setBusyId(row.id);
    try {
      await targetApi.setEnabled(row.id, next);
      toast.success(next ? '目标已启用' : '目标已停用');
      page.reload();
    } catch (error) {
      toast.error('状态切换失败', errorText(error));
    } finally {
      setBusyId(null);
    }
  };

  const remove = (row: PongTargetListItemVo) => {
    void auditConfirm({
      title: `确认删除目标「${row.name}」？`,
      content: '删除后停止后续巡检，历史运行记录保留；若存在未收口报警，服务端会安排 Stopped 收口。请输入审核口令。',
      okText: '删除目标',
      onOk: async () => {
        await targetApi.remove(row.id);
        toast.success('目标已删除');
        page.reload();
      },
    }).catch((error) => toast.error('删除失败', errorText(error)));
  };

  const openSilence = (row: PongTargetListItemVo) => {
    setSilenceTarget(row);
    // 默认给一小时后的整分：DateTimeInput 只选到分，带上秒会显示成下一秒前的空档。
    const next = new Date(Date.now() + 60 * 60 * 1000);
    next.setSeconds(0, 0);
    setSilenceUntilMs(next.getTime());
  };

  const submitSilence = async (cancel = false) => {
    if (!silenceTarget) return;
    const until = silenceUntilMs;
    if (!cancel && !until) {
      toast.error('请选择静默截止时间');
      return;
    }
    setSilenceSaving(true);
    try {
      await targetApi.silence(silenceTarget.id, until === null ? '0' : String(until), cancel);
      toast.success(cancel ? '已取消静默' : '静默时间已更新');
      setSilenceTarget(null);
      page.reload();
    } catch (error) {
      toast.error('静默设置失败', errorText(error));
    } finally {
      setSilenceSaving(false);
    }
  };

  const rowResult = (row: PongTargetListItemVo): PongProbeResultVo => ({
    status: row.status,
    durationMs: String(row.lastDurationMs ?? 0),
    metricsJson: row.lastMetricsJson ?? '{}',
    detailJson: '{}',
    errorKind: row.lastErrorKind,
    errorMsg: row.lastErrorMsg,
    busy: false,
  });

  return (
    <div className="flex h-full min-h-0 flex-col">
      <PageHeader
        title="拨测目标"
        subtitle="按分组子树管理协议、探测策略与最新状态；立即执行会写历史，试跑不会。"
        actions={<Button variant="primary" icon={<Plus size={14} />} onClick={() => openCreate()}>新建目标</Button>}
      />
      <div className="flex min-h-0 flex-1 gap-3">
        <aside className="hidden w-60 shrink-0 flex-col rounded-[14px] border border-line bg-surface p-2 shadow-panel lg:flex">
          <div className="flex items-center justify-between gap-1 px-2 py-1.5">
            <span className="text-[12px] font-semibold text-ink">目标分组</span>
            <div className="flex items-center">
              <Button size="xs" variant="ghost" icon={<Plus size={12} />} onClick={() => openGroupCreate()}
                aria-label="新建根分组" title="新建根分组" />
              <Button size="xs" variant="ghost" icon={<RefreshCw size={12} />} onClick={() => void loadGroups()}
                aria-label="刷新分组" title="刷新分组" />
            </div>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto">
            <button type="button" onClick={() => selectTree('')}
              className={`mb-0.5 flex w-full items-center justify-between rounded-md px-2 py-1.5 text-left text-[12px] ${!treeCode ? 'bg-accent-soft font-medium text-accent' : 'text-ink-soft hover:bg-sunken'}`}>
              <span>全部目标</span><span className="text-[10.5px] text-muted">{flatGroups.reduce((sum, item) => sum + item.node.targetCount, 0)}</span>
            </button>
            <button type="button" onClick={() => selectTree('__ungrouped')}
              className={`mb-0.5 flex w-full rounded-md px-2 py-1.5 text-left text-[12px] ${treeCode === '__ungrouped' ? 'bg-accent-soft font-medium text-accent' : 'text-ink-soft hover:bg-sunken'}`}>
              未分组
            </button>
            {flatGroups.map(({ node, depth }) => (
              <div key={node.id}>
                <div role="button" tabIndex={0} title={node.remark ?? node.name}
                  onClick={() => selectTree(node.treeCode, node.id)}
                  onKeyDown={(event) => {
                    if (event.key === 'Enter' || event.key === ' ') {
                      event.preventDefault();
                      selectTree(node.treeCode, node.id);
                    }
                  }}
                  className={`group flex w-full cursor-pointer items-center justify-between gap-2 rounded-md px-2 py-1.5 text-left text-[12px] ${treeCode === node.treeCode ? 'bg-accent-soft font-medium text-accent' : 'text-ink-soft hover:bg-sunken'}`}
                  style={{ paddingLeft: 8 + depth * 14 }}>
                  <span className="min-w-0 truncate">{node.name}</span>
                  <span className="flex shrink-0 items-center gap-1">
                    <span className={treeCode === node.treeCode ? 'text-[10.5px] text-accent' : 'text-[10.5px] text-muted'}>{node.totalTargetCount}</span>
                    <span className="flex items-center opacity-0 transition-opacity group-hover:opacity-100">
                      <Button size="xs" variant="ghost" icon={<Plus size={11} />} className="h-5 w-5 px-0"
                        aria-label={`在「${node.name}」下新建子分组`} title="新建子分组"
                        onClick={(event) => { event.stopPropagation(); openGroupCreate(node.treeCode); }} />
                      <Button size="xs" variant="ghost" icon={<Pencil size={11} />} className="h-5 w-5 px-0"
                        aria-label={`编辑「${node.name}」`} title="编辑分组"
                        onClick={(event) => { event.stopPropagation(); openGroupEdit(node); }} />
                      <Button size="xs" variant="ghost" icon={<Trash2 size={11} />} className="h-5 w-5 px-0 text-danger hover:bg-danger-soft"
                        aria-label={`删除「${node.name}」`} title="删除分组"
                        onClick={(event) => { event.stopPropagation(); removeGroup(node); }} />
                    </span>
                  </span>
                </div>
              </div>
            ))}
            {!groups.length && !groupsError && <p className="px-2 py-4 text-[11.5px] text-muted">暂无分组，点击右上角 + 新建根分组。</p>}
            {groupsError && <p className="px-2 py-3 text-[11.5px] leading-relaxed text-danger">{groupsError}</p>}
          </div>
        </aside>

        <section className="flex min-w-0 flex-1 flex-col rounded-[14px] border border-line bg-surface p-3 shadow-panel">
          <div className="mb-3 flex flex-wrap items-center gap-2">
            <Select className="w-[170px] lg:hidden" value={groupId} onChange={(event) => {
              const id = event.target.value;
              const node = flatGroups.find((item) => item.node.id === id)?.node;
              selectTree(node?.treeCode ?? (id === '__ungrouped' ? '__ungrouped' : ''), id);
            }}>
              <option value="">全部分组</option>
              <option value="__ungrouped">未分组</option>
              {flatGroups.map(({ node, depth }) => <option key={node.id} value={node.id}>{`${'\u00a0\u00a0'.repeat(depth)}${node.name}`}</option>)}
            </Select>
            {/* 协议 / 状态 / 启停已收口到表头列筛选，筛选行只留分组树与关键字。 */}
            <SearchInput
              value={keyword}
              onChange={setKeyword}
              onEnter={(value) => {
                const next = (value ?? keyword).trim();
                setKeyword(next);
                applyFilters({ _keyword: next || undefined });
              }}
              onEscape={() => {
                setKeyword('');
                applyFilters({ _keyword: undefined });
              }}
              placeholder="编码 / 名称 / 地址"
              className="w-[240px]"
              ariaLabel="搜索拨测目标"
            />
            <ResetFiltersButton onReset={resetFilters} />
          </div>

          {page.error && <ErrorBlock error={page.error} title="目标列表加载失败" onRetry={page.reload} />}
          <SpecTable<PongTargetListItemVo>
              importConfig={importConfig}
              pageKey="pong-targets"
              sorts={sorts}
              onSortsChange={(next) => {
                setSorts(next);
                page.search(query({ _orderBy: next.length > 0 ? orderByParam(next, '') : undefined }));
              }}
              columnFilters={columnFilters}
              onColumnFiltersChange={(next) => { setColumnFilters(next); page.search(query(specColumnFilterParams(columns, next))); }}
              loadColumnValues={loadColumnValues}
              rowKey="id"
              loading={page.loading}
              dataSource={page.data.list}
              minWidth={1760}
              onReload={page.reload}
              pagination={{
                current: page.pageNum,
                pageSize: page.pageSize,
                total: page.data.total,
                showSizeChanger: true,
                onChange: (nextPage, nextSize) => {
                  if (nextSize !== page.pageSize) page.setPageSize(nextSize);
                  else page.setPageNum(nextPage);
                },
              }}
              locale={{ emptyText: '没有符合条件的拨测目标' }}
              expandable={{
                expandedRowKeys: expandedKeys,
                onExpandedRowsChange: (keys) => setExpandedKeys(keys.map(String)),
                expandedRowRender: (row) => (
                  <div className="grid min-w-0 gap-4 lg:grid-cols-2">
                    <div className="min-w-0 space-y-2 text-[12px] text-ink-soft">
                      <p><span className="text-muted">事件码：</span><span className="break-all font-mono text-[11px]">{row.eventCode}</span></p>
                      <p><span className="text-muted">标签：</span><span className="break-words">{row.tagsJson ?? '—'}</span></p>
                      <p><span className="text-muted">秘密头名称：</span><span className="break-all font-mono text-[11px]">{parseJson<string[]>(row.secretNamesJson, []).join(', ') || '—'}</span></p>
                      <p><span className="text-muted">连续失败 / 成功：</span>{row.failCount} / {row.successCount}</p>
                      <p><span className="text-muted">下次检查：</span>{formatMs(row.nextCheckMs)}</p>
                      <p><span className="text-muted">备注：</span><span className="break-words">{row.remark || '—'}</span></p>
                      {row.lastErrorMsg && <Alert type="error" showIcon message={row.lastErrorKind || '最近探测错误'} description={<span className="break-words">{row.lastErrorMsg}</span>} />}
                    </div>
                    <div className="min-w-0">
                      <p className="mb-1 text-[11.5px] font-medium text-muted">非敏感协议配置</p>
                      <pre className="pong-json-view max-h-64 overflow-auto whitespace-pre-wrap break-words rounded-lg border border-line bg-sunken p-2.5 text-[11px]">{prettyJson(row.configJson)}</pre>
                    </div>
                  </div>
                ),
              }}
              columns={columns}
            />
        </section>
      </div>

      {(groupCreating || groupEditing) && (
        <Modal open title={groupEditing ? `编辑分组 · ${groupEditing.name}` : '新建目标分组'} onCancel={closeGroupEditor}
          onOk={() => void submitGroup()} okText={groupEditing ? '保存' : '创建'} confirmLoading={groupSaving}>
          <Form form={groupForm} layout="vertical">
            <Form.Item name="name" label="分组名称" rules={[{ required: true, whitespace: true, message: '请填写分组名称' }, { max: 50, message: '不能超过 50 个字符' }]}>
              <Input maxLength={50} placeholder="如 华东机房" />
            </Form.Item>
            <Form.Item name="parentCode" label="父分组" extra={groupEditing ? '修改父分组会移动整棵子树；不能移动到自身或自己的子孙下。' : '留空表示根分组。'}>
              <CompatSelect
                placeholder="根分组（留空）"
                options={parentOptions}
              />
            </Form.Item>
            <Form.Item name="remark" label="备注" rules={[{ max: 200, message: '不能超过 200 个字符' }]}>
              <Input.TextArea rows={3} maxLength={200} />
            </Form.Item>
          </Form>
        </Modal>
      )}

      {formOpen && (
        <TargetForm
          target={editing}
          defaultGroupId={createGroupId}
          groups={groups}
          scanTickMs={scanTickMs}
          onClose={() => setFormOpen(false)}
          onSaved={async () => { page.reload(); await loadGroups(); }}
        />
      )}

      {result && (
        <Modal open width={860} title={result.title} onCancel={() => setResult(null)}
          footer={<Button size="sm" variant="secondary" onClick={() => setResult(null)}>关闭</Button>}>
          <ProbeResultView result={result.value} />
        </Modal>
      )}

      {silenceTarget && (
        <Modal open title={`静默 · ${silenceTarget.name}`} onCancel={() => setSilenceTarget(null)}
          onOk={() => void submitSilence(false)} okText="保存静默" confirmLoading={silenceSaving}
          footer={
            <>
              {silenceTarget.silenceUntilMs && <Button size="sm" variant="danger" disabled={silenceSaving} onClick={() => void submitSilence(true)}>取消静默</Button>}
              <Button size="sm" variant="ghost" onClick={() => setSilenceTarget(null)} disabled={silenceSaving}>关闭</Button>
              <Button size="sm" variant="primary" loading={silenceSaving} onClick={() => void submitSilence(false)}>保存静默</Button>
            </>
          }>
          <div className="space-y-3">
            <p className="text-[12px] leading-relaxed text-muted">静默期间仍按计划探测和记录历史，但不发送报警。截止时间按本机时区选择，提交时转换为毫秒时间戳。</p>
            <DateTimeInput
              value={silenceUntilMs}
              onChange={setSilenceUntilMs}
              ariaLabel="静默截止时间"
              placeholder="选择静默截止时间"
            />
          </div>
        </Modal>
      )}
    </div>
  );
}
