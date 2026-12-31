import { useMemo, useState, type ReactNode } from 'react';
import { Plus, Trash2 } from 'lucide-react';
import type {
  PongGroupTreeVo,
  PongProbeResultVo,
  PongTargetInput,
  PongTargetListItemVo,
  PongTargetTestDraftInput,
  ProbeProtocol,
  TargetSeverity,
} from '@/api/types';
import { targetApi } from '@/api/target';
import {
  PROTOCOL_OPTIONS,
  SEVERITY_OPTIONS,
  parseJson,
  prettyJson,
  toNumber,
} from '@/dic';
import { flattenGroups } from '@/lib/group-tree';
import { Button, Checkbox, Field, Input, NumberInput as KitNumberInput, Select, Textarea } from '@/components/ui/primitives';
import { DateTimeInput } from '@/components/ui/date-time-input';
import { useToast } from '@/components/ui/overlay';
import { Alert, Modal } from '@/components/ui/compat';
import { ProbeResultView } from '@/components/ProbeResultView';

type Config = Record<string, any>;
type SecretMode = 'keep' | 'replace' | 'clear';
type Step = 0 | 1 | 2;

interface HeaderRow {
  name: string;
  value: string;
}

interface FormState {
  code: string;
  name: string;
  groupId: string;
  protocol: ProbeProtocol;
  severity: TargetSeverity;
  intervalMs: string;
  timeoutMs: string;
  failThreshold: string;
  recoverThreshold: string;
  /** 静默截止时刻（毫秒时间戳，null = 不静默）；输入框统一用 DateTimeInput。 */
  silenceUntil: number | null;
  remark: string;
  tagsText: string;
}

const PROTOCOL_NAME = ['icmp', 'tcp', 'http', 'dns', 'tls'] as const;

function defaultsFor(protocol: ProbeProtocol): Config {
  const quality = { maxLossPercent: null, maxRttAvgMs: null, maxRttMaxMs: null };
  switch (protocol) {
    case 0:
      return { version: 1, host: '', packets: 3, packetIntervalMs: 200, quality: { ...quality } };
    case 1:
      return { version: 1, host: '', port: 80, attempts: 3, attemptIntervalMs: 200, quality: { ...quality } };
    case 2:
      return {
        version: 1,
        url: '',
        method: 'GET',
        headers: {},
        secretHeaders: [],
        body: '',
        followRedirects: true,
        verifyTls: true,
        expectedStatus: ['200-399'],
        bodyContains: [],
        bodyNotContains: [],
        bodyRegex: '',
        maxResponseMs: null,
        bodyExcerptChars: 500,
      };
    case 3:
      return { version: 1, name: '', recordType: 'A', resolver: '', expectedValues: [] };
    case 4:
      return {
        version: 1,
        host: '',
        port: 443,
        sni: '',
        verifyHostname: true,
        minRemainingDays: 14,
        maxHandshakeMs: null,
      };
  }
}

function mergeConfig(protocol: ProbeProtocol, raw?: string | null): Config {
  const fallback = defaultsFor(protocol);
  const saved = parseJson<Config>(raw, {});
  const merged = { ...fallback, ...saved };
  if (protocol === 0 || protocol === 1) {
    merged.quality = { ...fallback.quality, ...(saved.quality ?? {}) };
  }
  return merged;
}

function headerRows(headers?: Record<string, string>): HeaderRow[] {
  return Object.entries(headers ?? {}).map(([name, value]) => ({ name, value }));
}

function lines(value: unknown): string {
  return Array.isArray(value) ? value.join('\n') : '';
}

function splitLines(value: string): string[] {
  return value.split('\n').map((item) => item.trim()).filter(Boolean);
}

function tagsToText(raw?: string | null): string {
  const tags = parseJson<Record<string, unknown>>(raw, {});
  return Object.entries(tags).map(([key, value]) => `${key}=${String(value)}`).join('\n');
}

function parseTags(text: string): string | null {
  const result: Record<string, string> = {};
  for (const line of text.split('\n').map((item) => item.trim()).filter(Boolean)) {
    const index = line.indexOf('=');
    if (index <= 0) throw new Error(`标签「${line}」应为 key=value 格式`);
    const key = line.slice(0, index).trim();
    const value = line.slice(index + 1).trim();
    if (!key) throw new Error('标签名不能为空');
    result[key] = value;
  }
  return Object.keys(result).length ? JSON.stringify(result) : null;
}

/** 数值输入兼容旧调用方：对外仍收发字符串，草稿与小数中间态由共用 NumberInput 承载。 */
function NumberInput({
  value,
  onChange,
  min,
  max,
  step = 1,
  placeholder,
}: {
  value: number | string | null | undefined;
  onChange: (value: string) => void;
  min?: number;
  max?: number;
  step?: number;
  placeholder?: string;
}) {
  const parsed = typeof value === 'string' ? (value.trim() === '' ? null : Number(value)) : (value ?? null);
  return (
    <KitNumberInput
      value={parsed !== null && Number.isFinite(parsed) ? parsed : null}
      min={min}
      max={max}
      step={step}
      placeholder={placeholder}
      onChange={(next) => onChange(next === null ? '' : String(next))}
    />
  );
}

function ProtocolFields({
  protocol,
  config,
  onChange,
}: {
  protocol: ProbeProtocol;
  config: Config;
  onChange: (next: Config) => void;
}) {
  const set = (key: string, value: unknown) => onChange({ ...config, [key]: value });
  const setQuality = (key: string, value: unknown) =>
    onChange({ ...config, quality: { ...(config.quality ?? {}), [key]: value } });
  const quality = config.quality ?? {};

  const qualityFields = (
    <div className="grid gap-3 rounded-lg border border-line bg-sunken/70 p-3 sm:grid-cols-3">
      <Field label="最大丢包率 %（留空不检查）">
        <NumberInput value={quality.maxLossPercent} min={0} max={100} step={0.1}
          onChange={(value) => setQuality('maxLossPercent', value === '' ? null : Number(value))} />
      </Field>
      <Field label="最大平均 RTT ms">
        <NumberInput value={quality.maxRttAvgMs} min={1} max={60_000}
          onChange={(value) => setQuality('maxRttAvgMs', value === '' ? null : Number(value))} />
      </Field>
      <Field label="最大单次 RTT ms">
        <NumberInput value={quality.maxRttMaxMs} min={1} max={60_000}
          onChange={(value) => setQuality('maxRttMaxMs', value === '' ? null : Number(value))} />
      </Field>
    </div>
  );

  if (protocol === 0 || protocol === 1) {
    const tcp = protocol === 1;
    return (
      <div className="space-y-4">
        <div className="grid gap-3 sm:grid-cols-[1fr_160px]">
          <Field label="主机名或 IP" required>
            <Input value={config.host ?? ''} placeholder="如 10.0.0.1 或 example.com"
              onChange={(event) => set('host', event.target.value)} />
          </Field>
          {tcp && (
            <Field label="端口" required>
              <NumberInput value={config.port} min={1} max={65535} onChange={(value) => set('port', Number(value))} />
            </Field>
          )}
        </div>
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label={tcp ? '连接次数' : '探测包数'} required>
            <NumberInput value={tcp ? config.attempts : config.packets} min={1} max={20}
              onChange={(value) => set(tcp ? 'attempts' : 'packets', Number(value))} />
          </Field>
          <Field label={tcp ? '连接间隔 ms' : '包间隔 ms'}>
            <NumberInput value={tcp ? config.attemptIntervalMs : config.packetIntervalMs} min={0} max={60_000}
              onChange={(value) => set(tcp ? 'attemptIntervalMs' : 'packetIntervalMs', Number(value))} />
          </Field>
        </div>
        <div>
          <p className="mb-2 text-[12px] font-medium text-ink-soft">质量阈值</p>
          {qualityFields}
        </div>
      </div>
    );
  }

  if (protocol === 2) {
    const rows = headerRows(config.headers);
    const updateRows = (next: HeaderRow[]) => {
      const headers: Record<string, string> = {};
      for (const row of next) if (row.name.trim()) headers[row.name.trim()] = row.value;
      set('headers', headers);
    };
    return (
      <div className="space-y-4">
        <div className="grid gap-3 sm:grid-cols-[130px_1fr]">
          <Field label="请求方法" required>
            <Select value={config.method ?? 'GET'} onChange={(event) => set('method', event.target.value)}>
              {['GET', 'HEAD', 'POST', 'PUT', 'PATCH', 'DELETE'].map((method) => <option key={method}>{method}</option>)}
            </Select>
          </Field>
          <Field label="完整 URL" required>
            <Input value={config.url ?? ''} placeholder="https://example.com/health"
              onChange={(event) => set('url', event.target.value)} />
          </Field>
        </div>
        <Field label="请求体" hint="仅文本类内容，最大 64 KiB；GET/HEAD 通常留空。">
          <Textarea rows={3} value={config.body ?? ''} onChange={(event) => set('body', event.target.value)} />
        </Field>
        <div className="grid gap-3 sm:grid-cols-3">
          <Checkbox checked={config.followRedirects !== false} onChange={(value) => set('followRedirects', value)} label="跟随重定向" />
          <Checkbox checked={config.verifyTls !== false} onChange={(value) => set('verifyTls', value)} label="校验 TLS 证书" />
          <Field label="响应摘要字符数">
            <NumberInput value={config.bodyExcerptChars} min={0} max={2000}
              onChange={(value) => set('bodyExcerptChars', Number(value))} />
          </Field>
        </div>
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label="期望状态码" hint="每行一个，如 200、200-399、2xx。">
            <Textarea rows={3} value={lines(config.expectedStatus)} onChange={(event) => set('expectedStatus', splitLines(event.target.value))} />
          </Field>
          <Field label="最大响应时间 ms" hint="留空使用目标超时。">
            <NumberInput value={config.maxResponseMs} min={100} max={60_000}
              onChange={(value) => set('maxResponseMs', value === '' ? null : Number(value))} />
          </Field>
          <Field label="正文必须包含" hint="每行一条，最多 20 条。">
            <Textarea rows={3} value={lines(config.bodyContains)} onChange={(event) => set('bodyContains', splitLines(event.target.value))} />
          </Field>
          <Field label="正文不得包含" hint="每行一条，最多 20 条。">
            <Textarea rows={3} value={lines(config.bodyNotContains)} onChange={(event) => set('bodyNotContains', splitLines(event.target.value))} />
          </Field>
        </div>
        <Field label="正文正则（可选）">
          <Input value={config.bodyRegex ?? ''} placeholder={'如 "status":"ok"'}
            onChange={(event) => set('bodyRegex', event.target.value)} />
        </Field>
        <div>
          <div className="mb-2 flex items-center justify-between">
            <p className="text-[12px] font-medium text-ink-soft">普通请求头</p>
            <Button size="xs" variant="ghost" icon={<Plus size={13} />}
              onClick={() => updateRows([...rows, { name: '', value: '' }])}>添加请求头</Button>
          </div>
          <div className="space-y-2">
            {rows.map((row, index) => (
              <div key={index} className="grid grid-cols-[180px_1fr_32px] items-center gap-2">
                <Input value={row.name} placeholder="Header 名称" onChange={(event) => {
                  const next = [...rows]; next[index] = { ...row, name: event.target.value }; updateRows(next);
                }} />
                <Input value={row.value} placeholder="非敏感值" onChange={(event) => {
                  const next = [...rows]; next[index] = { ...row, value: event.target.value }; updateRows(next);
                }} />
                <Button size="xs" variant="ghost" aria-label="删除请求头" onClick={() => updateRows(rows.filter((_, i) => i !== index))}>
                  <Trash2 size={14} className="text-danger" />
                </Button>
              </div>
            ))}
            {rows.length === 0 && <p className="text-[11.5px] text-muted">暂无普通请求头；Authorization、Cookie、X-API-Key 等请放在下方秘密头。</p>}
          </div>
        </div>
      </div>
    );
  }

  if (protocol === 3) {
    return (
      <div className="space-y-4">
        <div className="grid gap-3 sm:grid-cols-[1fr_150px]">
          <Field label="查询域名" required>
            <Input value={config.name ?? ''} placeholder="example.com" onChange={(event) => set('name', event.target.value)} />
          </Field>
          <Field label="记录类型">
            <Select value={config.recordType ?? 'A'} onChange={(event) => set('recordType', event.target.value)}>
              {['A', 'AAAA', 'CNAME', 'MX', 'TXT', 'NS'].map((type) => <option key={type}>{type}</option>)}
            </Select>
          </Field>
        </div>
        <Field label="指定 DNS 服务器" hint="如 1.1.1.1:53；留空使用系统 resolver。">
          <Input value={config.resolver ?? ''} onChange={(event) => set('resolver', event.target.value)} />
        </Field>
        <Field label="期望记录值" hint="每行一个；所有值都出现在查询结果中才算通过。留空只检查解析成功。">
          <Textarea rows={5} value={lines(config.expectedValues)} onChange={(event) => set('expectedValues', splitLines(event.target.value))} />
        </Field>
      </div>
    );
  }

  return (
    <div className="space-y-4">
      <div className="grid gap-3 sm:grid-cols-[1fr_160px]">
        <Field label="主机名或 IP" required>
          <Input value={config.host ?? ''} onChange={(event) => set('host', event.target.value)} />
        </Field>
        <Field label="TLS 端口" required>
          <NumberInput value={config.port} min={1} max={65535} onChange={(value) => set('port', Number(value))} />
        </Field>
      </div>
      <div className="grid gap-3 sm:grid-cols-2">
        <Field label="SNI" hint="留空使用 host。">
          <Input value={config.sni ?? ''} onChange={(event) => set('sni', event.target.value)} />
        </Field>
        <Field label="最小剩余有效天数">
          <NumberInput value={config.minRemainingDays} min={0} max={3650}
            onChange={(value) => set('minRemainingDays', Number(value))} />
        </Field>
        <Field label="最大握手耗时 ms" hint="留空使用目标超时。">
          <NumberInput value={config.maxHandshakeMs} min={100} max={60_000}
            onChange={(value) => set('maxHandshakeMs', value === '' ? null : Number(value))} />
        </Field>
        <div className="flex items-end pb-2"><Checkbox checked={config.verifyHostname !== false}
          onChange={(value) => set('verifyHostname', value)} label="校验证书链与主机名" /></div>
      </div>
    </div>
  );
}

export function TargetForm({
  target,
  defaultGroupId = '',
  groups,
  scanTickMs,
  onClose,
  onSaved,
}: {
  target: PongTargetListItemVo | null;
  /** 新建时从左侧分组树带入的预填分组。 */
  defaultGroupId?: string;
  groups: PongGroupTreeVo[];
  scanTickMs: number;
  onClose: () => void;
  onSaved: () => void | Promise<void>;
}) {
  const toast = useToast();
  const flatGroups = useMemo(() => flattenGroups(groups), [groups]);
  const existingSecrets = useMemo(
    () => parseJson<string[]>(target?.secretNamesJson, []),
    [target?.secretNamesJson],
  );
  const [step, setStep] = useState<Step>(0);
  const [state, setState] = useState<FormState>(() => ({
    code: target?.code ?? '',
    name: target?.name ?? '',
    groupId: target?.groupId ? String(target.groupId) : defaultGroupId,
    protocol: target?.protocol ?? 1,
    severity: target?.severity ?? 2,
    intervalMs: String(target?.intervalMs ?? (() => {
      const tick = scanTickMs || 60_000;
      return Math.ceil(60_000 / tick) * tick;
    })()),
    timeoutMs: String(target?.timeoutMs ?? 5000),
    failThreshold: String(target?.failThreshold ?? 3),
    recoverThreshold: String(target?.recoverThreshold ?? 2),
    silenceUntil: target?.silenceUntilMs ? Number(target.silenceUntilMs) : null,
    remark: target?.remark ?? '',
    tagsText: tagsToText(target?.tagsJson),
  }));
  const [configs, setConfigs] = useState<Record<number, Config>>(() => {
    const initial = target?.protocol ?? 1;
    return { [initial]: mergeConfig(initial, target?.configJson) };
  });
  const [secretMode, setSecretMode] = useState<SecretMode>(target ? 'keep' : 'replace');
  const [secretRows, setSecretRows] = useState<HeaderRow[]>(
    existingSecrets.map((name) => ({ name, value: '' })),
  );
  const [error, setError] = useState('');
  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState(false);
  const [result, setResult] = useState<PongProbeResultVo | null>(null);

  const config = configs[state.protocol] ?? defaultsFor(state.protocol);
  const setConfig = (next: Config) => setConfigs((current) => ({ ...current, [state.protocol]: next }));
  const update = <K extends keyof FormState>(key: K, value: FormState[K]) =>
    setState((current) => ({ ...current, [key]: value }));

  const validateBasic = (): string | null => {
    if (!state.code.trim()) return '请填写目标编码';
    if (state.code.trim().length > 50) return '目标编码不能超过 50 个字符';
    if (!state.name.trim()) return '请填写目标名称';
    if (state.name.trim().length > 50) return '目标名称不能超过 50 个字符';
    const interval = toNumber(state.intervalMs);
    const timeout = toNumber(state.timeoutMs);
    if (interval < 5000 || interval > 86_400_000) return '探测周期必须在 5000..=86400000 毫秒之间';
    if (scanTickMs > 0 && interval % scanTickMs !== 0) return `探测周期必须是扫描 tick ${scanTickMs}ms 的整数倍`;
    if (timeout < 100 || timeout > 60_000) return '超时时间必须在 100..=60000 毫秒之间';
    for (const [label, value] of [['失败阈值', state.failThreshold], ['恢复阈值', state.recoverThreshold]] as const) {
      const number = toNumber(value);
      if (!Number.isInteger(number) || number < 1 || number > 60) return `${label}必须是 1..=60 的整数`;
    }
    try { parseTags(state.tagsText); } catch (reason) { return reason instanceof Error ? reason.message : String(reason); }
    return null;
  };

  const validateProtocol = (): string | null => {
    if (state.protocol === 0 || state.protocol === 1 || state.protocol === 4) {
      if (!String(config.host ?? '').trim()) return '请填写主机名或 IP';
    }
    if (state.protocol === 1 || state.protocol === 4) {
      const port = toNumber(config.port);
      if (port < 1 || port > 65535) return '端口必须在 1..=65535 之间';
    }
    if (state.protocol === 2) {
      if (!String(config.url ?? '').trim()) return '请填写 HTTP URL';
      for (const name of Object.keys(config.headers ?? {})) {
        if (/^(authorization|proxy-authorization|cookie|set-cookie|x-api-key|x-auth-token)$/i.test(name)) {
          return `普通请求头 ${name} 属于敏感头，请移到秘密请求头`;
        }
      }
    }
    if (state.protocol === 3 && !String(config.name ?? '').trim()) return '请填写 DNS 查询域名';
    if (secretMode === 'replace') {
      const names = new Set<string>();
      for (const row of secretRows) {
        const name = row.name.trim();
        if (!name && !row.value) continue;
        if (!name || !row.value) return '替换秘密头时，每一行都必须填写名称和值；不再需要的行请删除';
        if (names.has(name)) return `秘密头 ${name} 重复`;
        names.add(name);
      }
    }
    return null;
  };

  const buildConfig = (): Config => {
    const next: Config = { ...config, protocol: PROTOCOL_NAME[state.protocol] };
    if (state.protocol === 2) {
      const secretNames = secretMode === 'keep'
        ? (next.secretHeaders ?? [])
        : secretMode === 'replace'
          ? secretRows.map((row) => row.name.trim()).filter(Boolean)
          : [];
      next.secretHeaders = secretNames;
      // 同一请求头不能同时保留明文和秘密两份值；秘密通道中的名称必须从普通
      // headers 移除，后端也会拒绝重复，避免明文副本落库。
      const ordinaryHeaders = { ...(next.headers ?? {}) };
      for (const name of secretNames) {
        for (const key of Object.keys(ordinaryHeaders)) {
          if (key.toLowerCase() === name.toLowerCase()) delete ordinaryHeaders[key];
        }
      }
      next.headers = ordinaryHeaders;
    }
    for (const key of ['sni', 'resolver', 'bodyRegex']) {
      if (key in next && !String(next[key] ?? '').trim()) next[key] = null;
    }
    if (state.protocol === 2 && !next.body) next.body = null;
    return next;
  };

  const secretPayload = (): string | null | undefined => {
    if (secretMode === 'keep') return undefined;
    if (secretMode === 'clear') return null;
    const map: Record<string, string> = {};
    for (const row of secretRows) if (row.name.trim()) map[row.name.trim()] = row.value;
    return JSON.stringify(map);
  };

  const buildInput = (): PongTargetInput => ({
    code: state.code.trim(),
    name: state.name.trim(),
    groupId: state.groupId || null,
    protocol: state.protocol,
    configJson: JSON.stringify(buildConfig()),
    secretJson: secretPayload(),
    tagsJson: parseTags(state.tagsText),
    severity: state.severity,
    intervalMs: String(toNumber(state.intervalMs)),
    timeoutMs: String(toNumber(state.timeoutMs)),
    failThreshold: toNumber(state.failThreshold),
    recoverThreshold: toNumber(state.recoverThreshold),
    silenceUntilMs: state.silenceUntil === null ? null : String(state.silenceUntil),
    remark: state.remark.trim() || null,
  });

  const runDraft = async () => {
    const protocolError = validateProtocol();
    if (protocolError) { setError(protocolError); setStep(1); return; }
    setTesting(true);
    setError('');
    try {
      const secret = secretPayload();
      const input: PongTargetTestDraftInput = {
        // 仅 secretJson=undefined（保留旧值）时由后端按 id 合并；显式 null
        // 表示清除，不会回退旧秘密。
        id: target?.id,
        protocol: state.protocol,
        configJson: JSON.stringify(buildConfig()),
        secretJson: secret,
        timeoutMs: toNumber(state.timeoutMs),
      };
      setResult(await targetApi.testDraft(input));
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setTesting(false);
    }
  };

  const save = async () => {
    const basicError = validateBasic();
    if (basicError) { setError(basicError); setStep(0); return; }
    const protocolError = validateProtocol();
    if (protocolError) { setError(protocolError); setStep(1); return; }
    setSaving(true);
    setError('');
    try {
      const input = buildInput();
      if (target) await targetApi.modify({ ...input, id: target.id });
      else await targetApi.add(input);
      toast.success(target ? '目标配置已保存' : '拨测目标已创建');
      await onSaved();
      onClose();
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setSaving(false);
    }
  };

  const stepTitles = ['基本信息', '协议配置', '策略与预览'];
  const footer: ReactNode = (
    <>
      <Button variant="ghost" onClick={onClose} disabled={saving || testing}>取消</Button>
      {step > 0 && <Button variant="secondary" onClick={() => setStep((step - 1) as Step)} disabled={saving || testing}>上一步</Button>}
      {step < 2 && <Button variant="primary" onClick={() => {
        const message = step === 0 ? validateBasic() : validateProtocol();
        if (message) { setError(message); return; }
        setError('');
        setStep((step + 1) as Step);
      }}>下一步</Button>}
      {step === 2 && <Button variant="secondary" loading={testing} onClick={() => void runDraft()} disabled={saving}>草稿试跑</Button>}
      {step === 2 && <Button variant="primary" loading={saving} onClick={() => void save()} disabled={testing}>保存目标</Button>}
    </>
  );

  return (
    <Modal
      open
      width={900}
      title={target ? `编辑目标 · ${target.name}` : '新建拨测目标'}
      onCancel={onClose}
      footer={footer}
    >
      <div className="min-w-0">
        <div className="mb-4 flex flex-wrap gap-1 border-b border-line pb-2">
          {stepTitles.map((title, index) => (
            <button key={title} type="button" onClick={() => setStep(index as Step)}
              className={`rounded-md px-3 py-1.5 text-[12px] font-medium ${step === index ? 'bg-accent-soft text-accent' : 'text-muted hover:bg-sunken hover:text-ink'}`}>
              {index + 1}. {title}
            </button>
          ))}
        </div>
        {error && <Alert type="error" showIcon message={error} className="mb-3" />}
        <div className="max-h-[min(62vh,680px)] min-h-[330px] overflow-y-auto pr-1">
          {step === 0 && (
            <div className="grid gap-x-4 gap-y-1 sm:grid-cols-2">
              <Field label="目标编码" required hint="全局唯一，创建后仍可修改但建议保持稳定。">
                <Input value={state.code} maxLength={50} onChange={(event) => update('code', event.target.value)} placeholder="如 hq-dns-01" />
              </Field>
              <Field label="目标名称" required hint="同时作为报警事件名称，必须全局唯一。">
                <Input value={state.name} maxLength={50} onChange={(event) => update('name', event.target.value)} />
              </Field>
              <Field label="所属分组">
                <Select value={state.groupId} onChange={(event) => update('groupId', event.target.value)}>
                  <option value="">未分组</option>
                  {flatGroups.map(({ node, depth }) => (
                    <option key={node.id} value={node.id}>{`${'\u00a0\u00a0'.repeat(depth)}${depth ? '└ ' : ''}${node.name}`}</option>
                  ))}
                </Select>
              </Field>
              <Field label="严重程度" required>
                <Select value={state.severity} onChange={(event) => update('severity', Number(event.target.value) as TargetSeverity)}>
                  {SEVERITY_OPTIONS.map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}
                </Select>
              </Field>
              <Field label="协议" required hint="切换协议会分别保留已填写的配置。">
                <Select value={state.protocol} onChange={(event) => update('protocol', Number(event.target.value) as ProbeProtocol)}>
                  {PROTOCOL_OPTIONS.map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}
                </Select>
              </Field>
              <Field label="标签" hint="每行一个 key=value；用于筛选与通知目标动态取值。">
                <Textarea rows={3} value={state.tagsText} onChange={(event) => update('tagsText', event.target.value)} placeholder="env=prod&#10;region=hq" />
              </Field>
              <Field label="备注" className="sm:col-span-2">
                <Textarea rows={2} maxLength={200} value={state.remark} onChange={(event) => update('remark', event.target.value)} />
              </Field>
              <div className="sm:col-span-2 rounded-lg bg-sunken px-3 py-2 text-[11.5px] leading-relaxed text-muted">
                启用状态只在列表行内切换，不会随编辑表单提交。事件码由服务端按目标 ID 生成且不可修改。
                {target?.eventCode && <span className="ml-1 font-mono text-ink-soft">{target.eventCode}</span>}
              </div>
            </div>
          )}
          {step === 1 && (
            <div className="space-y-4">
              <ProtocolFields protocol={state.protocol} config={config} onChange={setConfig} />
              {state.protocol === 2 && (
                <div className="rounded-lg border border-line p-3">
                  <div className="mb-2 flex items-center justify-between gap-2">
                    <div>
                      <p className="text-[12px] font-medium text-ink-soft">秘密请求头</p>
                      <p className="mt-0.5 text-[11.5px] text-muted">值只用于本次提交与试跑，不会回显；服务端加密保存，仅返回名称。</p>
                    </div>
                    <Select className="w-[150px]" value={secretMode} onChange={(event) => setSecretMode(event.target.value as SecretMode)}>
                      {target && <option value="keep">保留旧值</option>}
                      <option value="replace">整体替换</option>
                      {target && <option value="clear">清除全部</option>}
                    </Select>
                  </div>
                  {secretMode === 'keep' && (
                    <div className="flex flex-wrap gap-1.5 text-[11.5px]">
                      {existingSecrets.length ? existingSecrets.map((name) => (
                        <span key={name} className="rounded bg-sunken px-2 py-1 font-mono text-ink-soft">{name}</span>
                      )) : <span className="text-muted">当前没有已保存的秘密头，保存时不提交该字段。</span>}
                    </div>
                  )}
                  {secretMode === 'clear' && <p className="text-[12px] text-danger">保存后清空全部秘密请求头；若协议仍要求这些头，服务端会拒绝保存。</p>}
                  {secretMode === 'replace' && (
                    <div className="space-y-2">
                      {secretRows.map((row, index) => (
                        <div key={index} className="grid grid-cols-[180px_1fr_32px] items-center gap-2">
                          <Input value={row.name} placeholder="如 Authorization" onChange={(event) => {
                            const next = [...secretRows]; next[index] = { ...row, name: event.target.value }; setSecretRows(next);
                          }} />
                          <Input type="password" autoComplete="new-password" value={row.value} placeholder="输入新的秘密值" onChange={(event) => {
                            const next = [...secretRows]; next[index] = { ...row, value: event.target.value }; setSecretRows(next);
                          }} />
                          <Button size="xs" variant="ghost" aria-label="删除秘密头" onClick={() => setSecretRows(secretRows.filter((_, i) => i !== index))}>
                            <Trash2 size={14} className="text-danger" />
                          </Button>
                        </div>
                      ))}
                      <Button size="xs" variant="ghost" icon={<Plus size={13} />} onClick={() => setSecretRows([...secretRows, { name: '', value: '' }])}>添加秘密头</Button>
                      <p className="text-[11.5px] text-muted">整体替换会覆盖旧对象；请填写所有仍需保留的秘密头名称和新值。</p>
                    </div>
                  )}
                </div>
              )}
            </div>
          )}
          {step === 2 && (
            <div className="space-y-4">
              <div className="grid gap-x-4 gap-y-1 sm:grid-cols-2">
                <Field label="探测周期 ms" required hint={scanTickMs ? `必须是 ${scanTickMs}ms 的整数倍。` : '必须是扫描 tick 的整数倍。'}>
                  <NumberInput value={state.intervalMs} min={5000} max={86_400_000} step={scanTickMs || 1000}
                    onChange={(value) => update('intervalMs', value)} />
                </Field>
                <Field label="单次超时 ms" required>
                  <NumberInput value={state.timeoutMs} min={100} max={60_000} onChange={(value) => update('timeoutMs', value)} />
                </Field>
                <Field label="连续失败上报阈值">
                  <NumberInput value={state.failThreshold} min={1} max={60} onChange={(value) => update('failThreshold', value)} />
                </Field>
                <Field label="连续健康恢复阈值">
                  <NumberInput value={state.recoverThreshold} min={1} max={60} onChange={(value) => update('recoverThreshold', value)} />
                </Field>
                <Field label="静默截止时间" hint="留空表示不静默；也可在列表行内快捷设置或取消。">
                  <DateTimeInput
                    value={state.silenceUntil}
                    onChange={(next) => update('silenceUntil', next)}
                    ariaLabel="静默截止时间"
                    placeholder="留空表示不静默"
                  />
                </Field>
              </div>
              <Field label="当前协议配置（只读预览）" hint="包含 protocol envelope；最终规范化与严格校验由服务端完成。">
                <pre className="pong-json-view max-h-64 overflow-auto whitespace-pre-wrap break-words rounded-lg border border-line bg-sunken p-3 text-[11px] leading-relaxed">
                  {prettyJson(JSON.stringify(buildConfig()))}
                </pre>
              </Field>
              {result && <ProbeResultView result={result} title="草稿试跑结果（不写历史、不改变状态）" />}
            </div>
          )}
        </div>
      </div>
    </Modal>
  );
}
