/**
 * pong / msg 业务 HTTP。
 *
 * 普通请求复用 kit `lib/http`：统一 Ro 信封、凭据、401/ADM00005 会话失效与错误分类。
 * pong 与 msg 使用不同 base；msg 的通知目标接口通过 `baseUrl` 显式区分，绝不借用
 * `/adm/*`。业务 u64 始终按字符串保留，只有分页计数转 number。
 */
import { API_BASE, request } from '@/lib/http';
import type { PageQuery } from '@/lib/api-types';
import type { PageRx, PageRxWire } from './types';

export { ApiError, toQueryString } from '@/lib/http';
/** 一律用框架分页/检索口径：`_page`/`_size`/`_orderBy`/`_keyword` + 列筛选参数（值可为数组）。 */
export type QueryParams = PageQuery;

/** msg-svr 的网关前缀：dev 留空走 vite 代理，生产为 `/msg-rs-svr`。 */
export const MSG_API_BASE = (import.meta.env.VITE_MSG_API_BASE ?? '').replace(/\/+$/, '');
/** 保留旧导出名；pong 业务前缀由 VITE_API_BASE 提供。 */
export const PONG_API_BASE = API_BASE;

export async function apiGet<T>(path: string, params?: QueryParams): Promise<T> {
  return (await request<T>(path, { query: params })) as T;
}

export async function apiGetList<T>(path: string, params?: QueryParams): Promise<T[]> {
  return (await request<T[]>(path, { query: params })) ?? [];
}

export async function apiGetPage<T>(path: string, params?: QueryParams): Promise<PageRx<T>> {
  const page = await request<PageRxWire<T>>(path, { query: params });
  if (!page) return { pageNum: 1, total: 0, list: [] };
  return {
    pageNum: Number(page.pageNum ?? 1) || 1,
    total: Number(page.total ?? 0) || 0,
    list: page.list ?? [],
  };
}

export async function apiPost<T>(path: string, body?: unknown): Promise<T> {
  return (await request<T>(path, { method: 'POST', body })) as T;
}

export async function apiPut<T>(path: string, body?: unknown): Promise<T> {
  return (await request<T>(path, { method: 'PUT', body })) as T;
}

export async function apiDelete<T>(path: string, params?: QueryParams): Promise<T> {
  return (await request<T>(path, { method: 'DELETE', query: params })) as T;
}

export async function apiGetAt<T>(base: string, path: string, params?: QueryParams): Promise<T> {
  return (await request<T>(path, { baseUrl: base, query: params })) as T;
}

export async function apiGetListAt<T>(base: string, path: string, params?: QueryParams): Promise<T[]> {
  return (await request<T[]>(path, { baseUrl: base, query: params })) ?? [];
}

export async function apiPostAt<T>(base: string, path: string, body?: unknown): Promise<T> {
  return (await request<T>(path, { baseUrl: base, method: 'POST', body })) as T;
}

export async function apiPutAt<T>(base: string, path: string, body?: unknown): Promise<T> {
  return (await request<T>(path, { baseUrl: base, method: 'PUT', body })) as T;
}

export async function apiDeleteAt<T>(base: string, path: string, params?: QueryParams): Promise<T> {
  return (await request<T>(path, { baseUrl: base, method: 'DELETE', query: params })) as T;
}
