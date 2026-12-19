/**
 * alarm 高密度列表的 kit 原生表格。
 * 保留序号、吸顶/固定列、三态排序、列宽/列偏好、密度、全屏、分页、
 * 单选行与树形展开；不再依赖 kit Table。
 */
import {
  Fragment, useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode,
} from "react";
import { ChevronDown, ChevronRight, Maximize2, Minimize2, RefreshCw } from "lucide-react";
import { Button, EmptyState, LoadingBlock } from "@/components/ui/primitives";
import type { ColumnType, TablePaginationConfig, TableProps } from "./table-types";
import { cn } from "@/lib/utils";

const SEQ_WIDTH = 56;
const SELECT_WIDTH = 44;
const EXPAND_WIDTH = 34;
const MIN_WIDTH = 72;
const MAX_WIDTH = 720;
const DENSITY_KEY = "pong.spec.density";

type Density = "small" | "middle" | "default";
export type SpecSort = { field: string; dir: "asc" | "desc" };
export type SpecTool = "refresh" | "columns" | "density" | "fullscreen";
export type SpecColumn<T> = ColumnType<T> & { sortable?: boolean };

export interface SpecTableProps<T> extends Omit<TableProps<T>, "columns" | "pagination"> {
  pageKey: string;
  columns: SpecColumn<T>[];
  sortable?: boolean;
  seq?: boolean;
  fill?: boolean;
  onReload?: () => void;
  toolbarLeft?: ReactNode;
  tools?: SpecTool[];
  sort?: SpecSort | null;
  onSortChange?: (next: SpecSort | null) => void;
  sortFields?: Record<string, string>;
  minWidth?: number;
  pagination?: TablePaginationConfig;
}

function readJson<T>(key: string, fallback: T): T {
  try { const raw = localStorage.getItem(key); return raw ? JSON.parse(raw) as T : fallback; } catch { return fallback; }
}
function writeJson(key: string, value: unknown) {
  try { localStorage.setItem(key, JSON.stringify(value)); } catch { /* 偏好失败不影响表格 */ }
}
function columnKey<T>(column: ColumnType<T>, index: number): string {
  if (column.key != null) return String(column.key);
  if (column.dataIndex != null) return Array.isArray(column.dataIndex) ? column.dataIndex.join(".") : String(column.dataIndex);
  return `col-${index}`;
}
export function toSnake(field: string): string {
  return field.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`);
}
function valueAt<T>(record: T, dataIndex: ColumnType<T>["dataIndex"]): unknown {
  if (dataIndex == null) return undefined;
  const parts = Array.isArray(dataIndex) ? dataIndex : [dataIndex];
  let value: unknown = record;
  for (const part of parts) value = (value as Record<string | number, unknown>)?.[part as string | number];
  return value;
}
function keyOf<T>(record: T, rowKey: SpecTableProps<T>["rowKey"]): string {
  if (typeof rowKey === "function") return String(rowKey(record));
  return String((record as Record<string, unknown>)[String(rowKey ?? "id")]);
}

interface FlatRow<T> { record: T; depth: number; hasChildren: boolean; }

export function SpecTable<T extends object>({
  pageKey, columns, sortable = true, seq = true, fill = true, onReload, toolbarLeft,
  tools = ["refresh", "columns", "density", "fullscreen"], sort = null, onSortChange,
  sortFields, minWidth = 960, pagination, loading, dataSource = [], rowKey, locale,
  rowSelection, onRow, expandable,
}: SpecTableProps<T>) {
  const [density, setDensity] = useState<Density>(() => readJson<Density>(DENSITY_KEY, "small"));
  const [fullscreen, setFullscreen] = useState(false);
  const [columnMenu, setColumnMenu] = useState(false);
  const [widths, setWidths] = useState<Record<string, number>>(() => readJson(`pong.table.widths.${pageKey}`, {}));
  const [hidden, setHidden] = useState<string[]>(() => readJson(`pong.table.hidden.${pageKey}`, []));
  const [resizing, setResizing] = useState<string | null>(null);
  const dragRef = useRef<{ key: string; startX: number; startWidth: number } | null>(null);

  useEffect(() => {
    const move = (event: PointerEvent) => {
      const drag = dragRef.current;
      if (!drag) return;
      const width = Math.min(MAX_WIDTH, Math.max(MIN_WIDTH, Math.round(drag.startWidth + event.clientX - drag.startX)));
      setWidths((prev) => ({ ...prev, [drag.key]: width }));
    };
    const up = () => {
      if (!dragRef.current) return;
      dragRef.current = null;
      setResizing(null);
      writeJson(`pong.table.widths.${pageKey}`, widths);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    return () => { window.removeEventListener("pointermove", move); window.removeEventListener("pointerup", up); };
  }, [pageKey, widths]);

  const allColumns = useMemo(() => columns.map((column, index) => {
    const key = columnKey(column, index);
    const dataIndex = column.dataIndex;
    const sortField = dataIndex == null || column.sortable === false || !sortable
      ? undefined : sortFields?.[String(dataIndex)] ?? toSnake(String(dataIndex));
    const width = widths[key] ?? (typeof column.width === "number" ? column.width : 150);
    return { column, key, sortField, width, index };
  }), [columns, widths, sortFields, sortable]);

  const visible = allColumns.filter(({ key }) => !hidden.includes(key));

  const rows = useMemo<Array<FlatRow<T>>>(() => {
    if (!expandable) return dataSource.map((record) => ({ record, depth: 0, hasChildren: false }));
    const expanded = new Set((expandable.expandedRowKeys ?? []).map(String));
    const result: FlatRow<T>[] = [];
    const walk = (records: T[], depth: number) => {
      for (const record of records) {
        const children = ((record as Record<string, unknown>).children as T[] | undefined) ?? [];
        const hasChildren = children.length > 0;
        result.push({ record, depth, hasChildren });
        if (hasChildren && expanded.has(keyOf(record, rowKey))) walk(children, depth + 1);
      }
    };
    walk(dataSource, 0);
    return result;
  }, [dataSource, expandable, rowKey]);

  const page: Exclude<TablePaginationConfig, false> | null = pagination ? pagination as Exclude<TablePaginationConfig, false> : null;
  const current = page?.current ?? 1;
  const pageSize = page?.pageSize ?? 10;
  const total = page?.total ?? dataSource.length;
  const pages = Math.max(1, Math.ceil(total / pageSize));
  const selected = new Set((rowSelection?.selectedRowKeys ?? []).map(String));
  const leftOffsets = useMemo(() => {
    let offset = 0;
    if (seq) { offset += SEQ_WIDTH; }
    if (rowSelection) offset += rowSelection.columnWidth ?? SELECT_WIDTH;
    if (expandable) offset += EXPAND_WIDTH;
    return visible.map((item) => {
      const fixed = item.column.fixed;
      const left = fixed === "left" || fixed === true ? offset : undefined;
      if (left !== undefined) offset += item.width;
      return left;
    });
  }, [visible, seq, rowSelection, expandable]);
  const rightOffsets = useMemo(() => {
    let offset = 0;
    return [...visible].reverse().map((item) => {
      const fixed = item.column.fixed;
      const right = fixed === "right" || fixed === true ? offset : undefined;
      if (right !== undefined) offset += item.width;
      return right;
    }).reverse();
  }, [visible]);

  const toggleExpand = (record: T) => {
    if (!expandable?.onExpandedRowsChange) return;
    const id = keyOf(record, rowKey);
    const currentKeys = (expandable.expandedRowKeys ?? []).map(String);
    const next = currentKeys.includes(id) ? currentKeys.filter((key) => key !== id) : [...currentKeys, id];
    expandable.onExpandedRowsChange(next);
  };

  const beginResize = (event: React.PointerEvent, key: string, width: number) => {
    event.preventDefault(); event.stopPropagation();
    dragRef.current = { key, startX: event.clientX, startWidth: width };
    setResizing(key);
  };

  const rowPadding = density === "default" ? "px-3 py-3" : density === "middle" ? "px-3 py-2" : "px-2.5 py-1.5";
  const colCount = visible.length + (seq ? 1 : 0) + (rowSelection ? 1 : 0) + (expandable ? 1 : 0);

  return (
    <div
      className={cn("pong-spec-table-shell flex min-h-0 flex-col", fill && "min-h-[260px] flex-1", fullscreen && "fixed inset-0 z-[70] bg-canvas p-4", resizing && "select-none")}
      data-spec-table={pageKey}
    >
      <div className="flex shrink-0 flex-wrap items-center gap-2 pb-2">
        {toolbarLeft}
        <div className="ml-auto flex items-center gap-1 text-[11.5px] text-muted">
          {onReload && tools.includes("refresh") && (
            <Button size="xs" variant="ghost" aria-label="刷新数据" title="刷新数据" icon={<RefreshCw size={13} />} onClick={onReload} />
          )}
          {tools.includes("columns") && (
            <div className="relative">
              <Button size="xs" variant="ghost" onClick={() => setColumnMenu((open) => !open)}>列设置</Button>
              {columnMenu && (
                <div className="absolute right-0 top-8 z-30 max-h-80 w-52 overflow-auto rounded-lg border border-line bg-surface p-2 shadow-float">
                  {allColumns.map(({ key, column }) => (
                    <label key={key} className="flex items-center gap-2 rounded px-2 py-1.5 text-[12px] text-ink-soft hover:bg-sunken">
                      <input type="checkbox" checked={!hidden.includes(key)} onChange={() => setHidden((prev) => {
                        const next = prev.includes(key) ? prev.filter((item) => item !== key) : [...prev, key];
                        writeJson(`pong.table.hidden.${pageKey}`, next); return next;
                      })} />
                      <span className="truncate">{typeof column.title === "string" ? column.title : key}</span>
                    </label>
                  ))}
                </div>
              )}
            </div>
          )}
          {tools.includes("density") && (
            <select aria-label="表格密度" value={density} className="h-7 rounded-md border border-line bg-surface px-1 text-[11.5px]" onChange={(event) => {
              const next = event.target.value as Density; setDensity(next); writeJson(DENSITY_KEY, next);
            }}>
              <option value="small">紧凑</option><option value="middle">中等</option><option value="default">宽松</option>
            </select>
          )}
          {tools.includes("fullscreen") && (
            <Button size="xs" variant="ghost" aria-label={fullscreen ? "退出全屏" : "全屏"} title={fullscreen ? "退出全屏" : "全屏"} icon={fullscreen ? <Minimize2 size={13} /> : <Maximize2 size={13} />} onClick={() => setFullscreen((value) => !value)} />
          )}
        </div>
      </div>

      <div className="pong-table-scroll min-h-0 flex-1 overflow-auto rounded-lg border border-line bg-surface">
        <table className="pong-spec-table border-separate border-spacing-0 table-fixed" style={{ minWidth }}>
          <colgroup>
            {seq && <col style={{ width: SEQ_WIDTH }} />}
            {rowSelection && <col style={{ width: rowSelection.columnWidth ?? SELECT_WIDTH }} />}
            {expandable && <col style={{ width: EXPAND_WIDTH }} />}
            {visible.map(({ key, width }) => <col key={key} style={{ width }} />)}
          </colgroup>
          <thead className="pong-table-head">
            <tr>
              {seq && <th className={cn("pong-th text-right", rowSelection?.fixed !== false && "pong-sticky-left")} style={{ left: 0, width: SEQ_WIDTH }}>序号</th>}
              {rowSelection && (
                <th className="pong-th text-center pong-sticky-left" style={{ left: seq ? SEQ_WIDTH : 0 }}>
                  {rowSelection.type === "checkbox" ? "选择" : ""}
                </th>
              )}
              {expandable && <th className="pong-th pong-sticky-left" style={{ left: (seq ? SEQ_WIDTH : 0) + (rowSelection ? SELECT_WIDTH : 0) }} />}
              {visible.map(({ column, key, sortField }, index) => {
                const active = sort && sortField && sort.field === sortField;
                const state = active ? sort.dir : null;
                const style: CSSProperties = {
                  width: column.width ?? widths[key],
                  left: leftOffsets[index],
                  right: rightOffsets[index],
                  textAlign: column.align ?? "left",
                };
                const sticky = style.left !== undefined ? "pong-sticky-left" : style.right !== undefined ? "pong-sticky-right" : "";
                return (
                  <th
                    key={key}
                    aria-sort={state === "asc" ? "ascending" : state === "desc" ? "descending" : undefined}
                    className={cn("pong-th select-none", sticky, sortField && onSortChange && "cursor-pointer")}
                    style={style}
                    onClick={() => {
                      if (!sortField || !onSortChange) return;
                      if (state == null) onSortChange({ field: sortField, dir: "asc" });
                      else if (state === "asc") onSortChange({ field: sortField, dir: "desc" });
                      else onSortChange(null);
                    }}
                    {...column.onHeaderCell?.()}
                  >
                    <span className="flex min-w-0 items-center gap-1">
                      <span className="min-w-0 flex-1 truncate">{column.title}</span>
                      {sortField && onSortChange && <span className={cn("text-[9px]", active ? "text-accent" : "text-muted/40")}>{state === "asc" ? "▲" : state === "desc" ? "▼" : "↕"}</span>}
                    </span>
                    <span
                      role="separator" aria-orientation="vertical" aria-label="调整列宽" title="拖拽调整列宽"
                      className="absolute inset-y-0 right-0 z-10 w-2 cursor-col-resize touch-none"
                      onPointerDown={(event) => beginResize(event, key, widths[key] ?? (typeof column.width === "number" ? column.width : 150))}
                      onDoubleClick={(event) => { event.stopPropagation(); setWidths((prev) => { const next = { ...prev }; delete next[key]; writeJson(`pong.table.widths.${pageKey}`, next); return next; }); }}
                    />
                  </th>
                );
              })}
            </tr>
          </thead>
          <tbody>
            {loading ? (
              <tr><td colSpan={colCount}><LoadingBlock /></td></tr>
            ) : rows.length === 0 ? (
              <tr><td colSpan={colCount}><EmptyState title={typeof locale?.emptyText === "string" ? locale.emptyText : "暂无数据"} /></td></tr>
            ) : rows.map(({ record, depth, hasChildren }, rowIndex) => {
              const id = keyOf(record, rowKey);
              const rowProps = onRow?.(record, rowIndex);
              return (
                <Fragment key={id}>
                <tr
                  key={id}
                  className="pong-row group"
                  style={rowProps?.style}
                  onClick={rowProps?.onClick}
                >
                  {seq && <td className={cn("pong-td tnum text-right text-muted", "pong-sticky-left")} style={{ left: 0 }}>{(current - 1) * pageSize + rowIndex + 1}</td>}
                  {rowSelection && (
                    <td className="pong-td text-center pong-sticky-left" style={{ left: seq ? SEQ_WIDTH : 0 }} onClick={(event) => event.stopPropagation()}>
                      <input
                        type={rowSelection.type === "checkbox" ? "checkbox" : "radio"}
                        aria-label="选择当前行"
                        checked={selected.has(id)}
                        onChange={() => rowSelection.onChange?.(rowSelection.type === "checkbox" ? [id] : [id], [record])}
                      />
                    </td>
                  )}
                  {expandable && (
                    <td className="pong-td pong-sticky-left" style={{ left: (seq ? SEQ_WIDTH : 0) + (rowSelection ? SELECT_WIDTH : 0) }}>
                      {hasChildren || expandable.expandedRowRender ? (
                        <button type="button" aria-label={expandable.expandedRowKeys?.includes(id) ? "收起详情" : "展开详情"} onClick={(event) => { event.stopPropagation(); toggleExpand(record); }}>
                          {expandable.expandedRowKeys?.includes(id) ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
                        </button>
                      ) : null}
                    </td>
                  )}
                  {visible.map(({ column, key, width }, index) => {
                    const value = valueAt(record, column.dataIndex);
                    const content = column.render ? column.render(value, record, rowIndex) : value == null ? "—" : String(value);
                    const style: CSSProperties = {
                      width,
                      left: leftOffsets[index], right: rightOffsets[index],
                      textAlign: column.align ?? "left",
                      paddingLeft: index === 0 && depth ? 10 + depth * 18 : undefined,
                    };
                    const sticky = style.left !== undefined ? "pong-sticky-left" : style.right !== undefined ? "pong-sticky-right" : "";
                    return (
                      <td
                        key={key}
                        className={cn("pong-td", rowPadding, column.ellipsis && "truncate", sticky)}
                        style={style}
                        title={column.ellipsis ? (value == null ? undefined : String(value)) : undefined}
                      >
                        {index === 0 && depth > 0 && !expandable ? <span style={{ marginLeft: depth * 16 }} /> : null}
                        {content}
                      </td>
                    );
                  })}
                </tr>
                {expandable?.expandedRowKeys?.map(String).includes(id) && expandable.expandedRowRender && (
                  <tr key={`${id}-expanded`} className="pong-expanded-row">
                    <td className="pong-td bg-sunken p-3" colSpan={colCount}>
                      {expandable.expandedRowRender(record, rowIndex)}
                    </td>
                  </tr>
                )}
                </Fragment>
              );
            })}
          </tbody>
        </table>
      </div>

      {!page && (
        <div className="flex shrink-0 items-center border-t border-line px-1 py-2 text-[12px] text-muted">
          <span>共 {total} 条</span>
        </div>
      )}

      {page && (
        <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-t border-line px-1 py-2 text-[12px] text-muted">
          <span>
            {page?.showTotal
              ? page.showTotal(total, [(current - 1) * pageSize + 1, Math.min(current * pageSize, total)])
              : `共 ${total} 条`}
            {" · "}第 {current} / {pages} 页
          </span>
          <div className="flex items-center gap-2">
            {page.showSizeChanger && (
              <select aria-label="每页条数" value={pageSize} className="h-7 rounded-md border border-line bg-surface px-1" onChange={(event) => page.onChange?.(1, Number(event.target.value))}>
                {[10, 20, 50, 100].map((size) => <option key={size} value={size}>{size} 条/页</option>)}
              </select>
            )}
            <Button size="xs" variant="secondary" disabled={current <= 1} onClick={() => page.onChange?.(current - 1, pageSize)}>上一页</Button>
            <Button size="xs" variant="secondary" disabled={current >= pages} onClick={() => page.onChange?.(current + 1, pageSize)}>下一页</Button>
          </div>
        </div>
      )}
    </div>
  );
}

export default SpecTable;
