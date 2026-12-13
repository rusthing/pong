import { apiGetPage, type QueryParams } from './client';
import type { PongProbeRunVo } from './types';

export const runApi = {
  page: (params: QueryParams) =>
    apiGetPage<PongProbeRunVo>('/pong/target/runs', {
      ...params,
      pageNum: params.pageNum ?? params._page,
      pageSize: params.pageSize ?? params._size,
      _page: undefined,
      _size: undefined,
    }),
};
