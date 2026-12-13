/**
 * 与 pong-api 的 VO / DTO 对齐。
 *
 * 雪花 ID 与 u64 时间戳按字符串处理；分页总数、计数和 i32 指标为 number。
 * 可空字段在后端为 None 时可能不出现，因此统一声明为可选。
 */

export type Id = string;

export interface Ro<T> {
  result: number;
  msg: string;
  timestamp: Id;
  extra?: T;
  detail?: string;
  code?: string;
}

export interface PageRx<T> {
  pageNum: number;
  total: number;
  list: T[];
}

export interface PageRxWire<T> {
  pageNum?: string | number;
  total?: string | number;
  list?: T[];
}

export interface AuditFields {
  createrId?: Id;
  createMs?: Id;
  updaterId?: Id;
  updateMs?: Id;
}

/** 0 ICMP，1 TCP，2 HTTP，3 DNS，4 TLS。 */
export type ProbeProtocol = 0 | 1 | 2 | 3 | 4;
/** 0 健康，1 异常，2 探测失败，3 未探测。 */
export type ProbeStatus = 0 | 1 | 2 | 3;
/** 0 一般，1 较重，2 严重，3 紧急。 */
export type TargetSeverity = 0 | 1 | 2 | 3;

export interface PongTargetVo extends AuditFields {
  id: Id;
  code: string;
  eventCode: string;
  name: string;
  groupId?: Id | null;
  protocol: ProbeProtocol;
  address: string;
  configJson: string;
  /** 已配置秘密请求头名称的 JSON 字符串数组；没有秘密时为空。 */
  secretNamesJson?: string | null;
  tagsJson?: string | null;
  severity: TargetSeverity;
  intervalMs: Id;
  timeoutMs: Id;
  failThreshold: number;
  recoverThreshold: number;
  silenceUntilMs?: Id | null;
  enabled: boolean;
  remark?: string | null;
}

export interface PongTargetListItemVo extends PongTargetVo {
  status: ProbeStatus;
  failCount: number;
  successCount: number;
  lastRunMs?: Id | null;
  nextCheckMs?: Id | null;
  lastDurationMs?: number | null;
  lastMetricsJson?: string | null;
  lastErrorKind?: string | null;
  lastErrorMsg?: string | null;
  alertedStatus?: ProbeStatus | null;
}

export interface PongTargetInput {
  code: string;
  name: string;
  groupId?: Id | null;
  protocol: ProbeProtocol;
  configJson: string;
  /** undefined 保留旧值；null / 空串清除；非空 JSON 对象整体替换。 */
  secretJson?: string | null;
  tagsJson?: string | null;
  severity: TargetSeverity;
  intervalMs: Id;
  timeoutMs: Id;
  failThreshold: number;
  recoverThreshold: number;
  silenceUntilMs?: Id | null;
  remark?: string | null;
}

export type PongTargetModifyInput = Partial<PongTargetInput> & { id: Id };

export interface PongTargetTestDraftInput {
  id?: Id;
  protocol: ProbeProtocol;
  configJson: string;
  secretJson?: string | null;
  timeoutMs: number;
}

export interface PongTargetPageQuery {
  treeCode?: string;
  protocol?: ProbeProtocol;
  status?: ProbeStatus;
  enabled?: boolean;
  tagsJson?: string;
  keyword?: string;
  pageNum?: number;
  pageSize?: number;
}

export interface PongProbeRunVo extends AuditFields {
  id: Id;
  targetId: Id;
  targetCode: string;
  targetName: string;
  protocol: ProbeProtocol;
  checkMs: Id;
  status: ProbeStatus;
  durationMs: number;
  metricsJson?: string | null;
  detailJson?: string | null;
  errorKind?: string | null;
  errorMsg?: string | null;
  manual: boolean;
}

export interface PongRunPageQuery {
  targetId?: Id;
  status?: ProbeStatus;
  protocol?: ProbeProtocol;
  manual?: boolean;
  beginMs?: Id;
  endMs?: Id;
  keyword?: string;
  pageNum?: number;
  pageSize?: number;
}

export interface PongProbeResultVo {
  status: ProbeStatus;
  durationMs: Id;
  metricsJson: string;
  detailJson: string;
  errorKind?: string | null;
  errorMsg?: string | null;
  busy?: boolean;
}

export interface PongOverviewVo {
  targetTotal: Id;
  targetEnabled: Id;
  healthyCount: Id;
  unhealthyCount: Id;
  errorCount: Id;
  unknownCount: Id;
  silencedCount: Id;
  openAlertCount: Id;
  runCount24h: Id;
  successCount24h: Id;
  successRate24h?: number | null;
}

export interface PongScanConfigVo {
  scanTickMs: Id;
  historyRetentionDays: number;
  defaultFailThreshold: number;
  defaultRecoverThreshold: number;
}

export interface PongGroupVo extends AuditFields {
  id: Id;
  treeCode: string;
  code: string;
  parentCode?: string | null;
  name: string;
  remark?: string | null;
}

export interface PongGroupTreeVo {
  id: Id;
  treeCode: string;
  code: string;
  /** 父节点 treeCode；根节点为空。 */
  parentCode?: string | null;
  name: string;
  remark?: string | null;
  targetCount: number;
  totalTargetCount: number;
  children: PongGroupTreeVo[];
}

export interface PongGroupInput {
  name: string;
  /** 新增时指定父分组 treeCode；修改时传入会触发移动。 */
  parentCode?: string | null;
  remark?: string | null;
}

export type PongGroupModifyInput = Partial<PongGroupInput> & { id: Id };
