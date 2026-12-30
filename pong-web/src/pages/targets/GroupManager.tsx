import { useCallback, useEffect, useMemo, useState } from 'react';
import { Pencil, Plus, Trash2 } from 'lucide-react';
import type { PongGroupTreeVo } from '@/api/types';
import { groupApi } from '@/api/group';
import { flattenGroups } from '@/lib/group-tree';
import { SpecTable } from '@/components/SpecTable';
import { Alert, Button, Form, Input, Modal, Select, useAuditConfirm } from '@/components/ui/compat';
import { TreeExpandControls } from '@/components/ui/tree-expand-controls';
import { useToast } from '@/components/ui/overlay';

import { listImportConfig } from '@/lib/list-import';

/** 列表导入：经 adm 代理走 IEH，逐行调用 `POST /pong/group`。 */
const importConfig = listImportConfig({
  prefix: "/pong/group",
  title: "探测分组",
  columns: [
    { label: "名称", field: "name", required: true },
    { label: "父分组编码", field: "parentCode" },
    { label: "备注", field: "remark" },
  ],
});

interface GroupFormValues {
  name: string;
  parentCode: string;
  remark: string;
}

function allParentCodes(nodes: PongGroupTreeVo[]): string[] {
  return nodes.flatMap((node) => [node.treeCode, ...allParentCodes(node.children ?? [])]);
}

export function GroupManager({ onChanged }: { onChanged?: () => void }) {
  const toast = useToast();
  const auditConfirm = useAuditConfirm();
  const [tree, setTree] = useState<PongGroupTreeVo[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');
  const [expandedKeys, setExpandedKeys] = useState<string[]>([]);
  const [editing, setEditing] = useState<PongGroupTreeVo | null>(null);
  const [creating, setCreating] = useState<{ parentCode: string } | null>(null);
  const [saving, setSaving] = useState(false);
  const [form] = Form.useForm<GroupFormValues>();

  const flat = useMemo(() => flattenGroups(tree), [tree]);
  const parentCodes = useMemo(() => allParentCodes(tree), [tree]);

  const load = useCallback(async () => {
    setLoading(true);
    setError('');
    try {
      const data = await groupApi.tree();
      setTree(data);
      setExpandedKeys((current) => {
        const valid = new Set(allParentCodes(data));
        const kept = current.filter((code) => valid.has(code));
        return kept.length ? kept : (current.length ? [] : [...valid]);
      });
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => { void load(); }, [load]);

  const openCreate = (parentCode = '') => {
    setEditing(null);
    setCreating({ parentCode });
    form.resetFields();
    form.setFieldsValue({ name: '', parentCode, remark: '' });
  };

  const openEdit = (node: PongGroupTreeVo) => {
    setCreating(null);
    setEditing(node);
    form.resetFields();
    form.setFieldsValue({ name: node.name, parentCode: node.parentCode ?? '', remark: node.remark ?? '' });
  };

  const close = () => {
    if (saving) return;
    setEditing(null);
    setCreating(null);
  };

  const submit = async () => {
    const values = await form.validateFields();
    setSaving(true);
    try {
      const nextParentCode = values.parentCode || null;
      const payload = {
        name: values.name.trim(),
        // 父级未变化时不提交 parentCode，避免每次普通改名都触发树移动。
        parentCode: editing && nextParentCode === (editing.parentCode ?? null) ? undefined : nextParentCode,
        remark: values.remark?.trim() || null,
      };
      if (editing) await groupApi.modify({ id: editing.id, ...payload });
      else await groupApi.add(payload);
      toast.success(editing ? '分组已保存' : '分组已创建');
      close();
      await load();
      onChanged?.();
    } catch (reason) {
      toast.error('保存分组失败', reason instanceof Error ? reason.message : String(reason));
    } finally {
      setSaving(false);
    }
  };

  const remove = (node: PongGroupTreeVo) => {
    void auditConfirm({
      title: `确认删除分组「${node.name}」？`,
      content: `删除会连同其下空的子分组一起清理；若本组或子组仍有拨测目标，服务端会拒绝删除。请输入审核口令。`,
      okText: '删除分组',
      onOk: async () => {
        await groupApi.remove(node.id);
        toast.success('分组已删除');
        await load();
        onChanged?.();
      },
    }).catch((reason) => toast.error('删除分组失败', reason instanceof Error ? reason.message : String(reason)));
  };

  const editingTreeCode = editing?.treeCode;
  const selectableParents = flat.filter(({ node }) =>
    !editingTreeCode || !node.treeCode.startsWith(editingTreeCode),
  );

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <h2 className="text-[14px] font-semibold text-ink">目标分组</h2>
          <p className="mt-0.5 text-[12px] text-muted">路径枚举树按层级管理；计数分别表示直属目标与含子树目标。</p>
        </div>
        <div className="flex items-center gap-2">
          {/* 规范 §7 第 8 条：展开 / 收起只留图标 + hint。 */}
          <TreeExpandControls
            label="分组"
            allExpanded={parentCodes.length > 0 && parentCodes.every((code) => expandedKeys.includes(code))}
            allCollapsed={expandedKeys.length === 0}
            onExpandAll={() => setExpandedKeys(parentCodes)}
            onCollapseAll={() => setExpandedKeys([])}
          />
          <Button type="primary" icon={<Plus size={14} />} onClick={() => openCreate()}>新建根分组</Button>
        </div>
      </div>
      <section className="flex min-h-0 flex-1 flex-col rounded-[14px] border border-line bg-surface p-3 shadow-panel">
        {error && <Alert type="error" showIcon message="分组树加载失败" description={error} className="mb-3" />}
        <SpecTable<PongGroupTreeVo>
          importConfig={importConfig}
          pageKey="pong-groups"
          rowKey="id"
          dataSource={tree}
          loading={loading}
          onReload={load}
          seq={false}
          minWidth={900}
          expandable={{
            expandedRowKeys: expandedKeys,
            onExpandedRowsChange: (keys) => setExpandedKeys(keys.map(String)),
          }}
          columns={[
            { title: '分组名称', dataIndex: 'name', width: 280, render: (value: string, row) => <span className="font-medium text-ink" title={row.treeCode}>{value}</span> },
            { title: '直属目标', dataIndex: 'targetCount', width: 100, align: 'right' },
            { title: '含子树目标', dataIndex: 'totalTargetCount', width: 110, align: 'right' },
            { title: '稳定编码', dataIndex: 'code', width: 210, render: (value: string) => <span className="break-all font-mono text-[11px] text-muted">{value}</span> },
            { title: 'treeCode', dataIndex: 'treeCode', width: 130, render: (value: string) => <span className="font-mono text-[11px] text-muted">{value}</span> },
            { title: '备注', dataIndex: 'remark', ellipsis: true, render: (value?: string | null) => value || '—' },
            {
              title: '操作', key: 'actions', fixed: 'right', sortable: false,
              render: (_, row) => (
                <div className="flex items-center gap-1">
                  <Button size="xs" variant="ghost" icon={<Plus size={12} />} onClick={() => openCreate(row.treeCode)}>子分组</Button>
                  {/* 编辑 / 删除只留图标 + hint，文字会挤占 230px 的操作列 */}
                  <Button
                    size="xs" variant="ghost" icon={<Pencil size={12} />}
                    aria-label={`编辑「${row.name}」`} title={`编辑「${row.name}」`}
                    onClick={() => openEdit(row)}
                  />
                  <Button
                    size="xs" variant="ghost" icon={<Trash2 size={12} />}
                    className="text-danger hover:bg-danger-soft"
                    aria-label={`删除「${row.name}」`} title={`删除「${row.name}」`}
                    onClick={() => remove(row)}
                  />
                </div>
              ),
            },
          ]}
          locale={{ emptyText: '还没有目标分组，点击「新建根分组」开始' }}
        />
      </section>

      {(creating || editing) && (
        <Modal open title={editing ? `编辑分组 · ${editing.name}` : '新建目标分组'} onCancel={close}
          onOk={() => void submit()} okText={editing ? '保存' : '创建'} confirmLoading={saving}>
          <Form form={form} layout="vertical">
            <Form.Item name="name" label="分组名称" rules={[{ required: true, whitespace: true, message: '请填写分组名称' }, { max: 50, message: '不能超过 50 个字符' }]}>
              <Input maxLength={50} placeholder="如 华东机房" />
            </Form.Item>
            <Form.Item name="parentCode" label="父分组" extra={editing ? '修改父分组会移动整棵子树；不能移动到自身或自己的子孙下。' : '留空表示根分组。'}>
              <Select
                placeholder="根分组（留空）"
                options={selectableParents.map(({ node, depth }) => ({
                  value: node.treeCode,
                  label: `${'\u00a0\u00a0'.repeat(depth)}${depth ? '└ ' : ''}${node.name}`,
                }))}
              />
            </Form.Item>
            <Form.Item name="remark" label="备注" rules={[{ max: 200, message: '不能超过 200 个字符' }]}>
              <Input.TextArea rows={3} maxLength={200} />
            </Form.Item>
          </Form>
        </Modal>
      )}
    </div>
  );
}
