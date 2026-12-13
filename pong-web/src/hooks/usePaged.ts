/**
 * # 分页查询 Hook
 *
 * 只做「筛选条件 + 页码 + 页大小 + 刷新」这一件事，`fetchPage` 不必稳定引用。
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import type { PageRx } from '../api/types';
import { ApiError, type QueryParams } from '../api/client';

export interface PagedState<T> {
  data: PageRx<T>;
  loading: boolean;
  error: ApiError | null;
  filters: QueryParams;
  pageNum: number;
  pageSize: number;
  search: (filters: QueryParams) => void;
  reload: () => void;
  setPageNum: (pageNum: number) => void;
  setPageSize: (pageSize: number) => void;
}

export function toApiError(error: unknown): ApiError {
  return error instanceof ApiError ? error : new ApiError(error instanceof Error ? error.message : String(error));
}

export function usePaged<T>(
  fetchPage: (params: QueryParams) => Promise<PageRx<T>>,
  defaultFilters: QueryParams = {},
  defaultPageSize = 10,
): PagedState<T> {
  const [filters, setFilters] = useState<QueryParams>(defaultFilters);
  const [pageNum, setPageNum] = useState(1);
  const [pageSize, setPageSizeState] = useState(defaultPageSize);
  const [nonce, setNonce] = useState(0);
  const [data, setData] = useState<PageRx<T>>({ pageNum: 1, total: 0, list: [] });
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<ApiError | null>(null);

  const fetchRef = useRef(fetchPage);
  fetchRef.current = fetchPage;

  useEffect(() => {
    let alive = true;
    setLoading(true);
    setError(null);
    fetchRef
      .current({ ...filters, _page: pageNum, _size: pageSize })
      .then((result) => {
        if (alive) setData(result);
      })
      .catch((reason: unknown) => {
        if (!alive) return;
        setError(toApiError(reason));
        setData({ pageNum, total: 0, list: [] });
      })
      .finally(() => {
        if (alive) setLoading(false);
      });
    return () => {
      alive = false;
    };
  }, [filters, pageNum, pageSize, nonce]);

  const search = useCallback((next: QueryParams) => {
    setFilters(next);
    setPageNum(1);
    setNonce((value) => value + 1);
  }, []);

  const reload = useCallback(() => setNonce((value) => value + 1), []);

  const setPageSize = useCallback((next: number) => {
    if (next === pageSize) return;
    setPageSizeState(next);
    setPageNum(1);
  }, [pageSize]);

  return { data, loading, error, filters, pageNum, pageSize, search, reload, setPageNum, setPageSize };
}
