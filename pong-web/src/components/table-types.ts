import type { Key, ReactNode } from "react";

/** 领域表格沿用 kit 风格列描述，SpecTable 负责渲染为 kit 原生表格。 */
export interface ColumnType<T> {
  title?: ReactNode;
  dataIndex?: keyof T | string | Array<string | number>;
  key?: string | number;
  width?: number | string;
  fixed?: "left" | "right" | boolean;
  align?: "left" | "right" | "center";
  ellipsis?: boolean | { showTitle?: boolean };
  render?: (value: any, record: T, index: number) => ReactNode;
  onHeaderCell?: () => Record<string, unknown>;
  [key: string]: unknown;
}

export type ColumnsType<T> = Array<ColumnType<T>>;
export type TablePaginationConfig = false | {
  current?: number;
  pageSize?: number;
  total?: number;
  showSizeChanger?: boolean;
  showTotal?: (total: number, range: [number, number]) => ReactNode;
  onChange?: (page: number, pageSize: number) => void;
  [key: string]: unknown;
};

export interface TableProps<T = any> {
  rowKey?: string | ((record: T) => Key);
  columns?: ColumnsType<T>;
  dataSource?: T[];
  loading?: boolean;
  pagination?: TablePaginationConfig;
  locale?: { emptyText?: ReactNode };
  rowSelection?: {
    type?: "radio" | "checkbox";
    selectedRowKeys?: Key[];
    onChange?: (keys: Key[], rows: T[]) => void;
    columnWidth?: number;
    fixed?: boolean | "left" | "right";
  };
  onRow?: (record: T, index?: number) => {
    onClick?: (event: React.MouseEvent<HTMLTableRowElement>) => void;
    style?: React.CSSProperties;
    [key: string]: unknown;
  };
  expandable?: {
    expandedRowKeys?: Key[];
    onExpandedRowsChange?: (keys: readonly Key[]) => void;
    rowExpandable?: (record: T) => boolean;
    expandedRowRender?: (record: T, index?: number) => ReactNode;
  };
  onChange?: (...args: any[]) => void;
}
