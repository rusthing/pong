import { apiGetPage, type QueryParams } from './client';
import type { PongProbeRunVo } from './types';

export const runApi = {
  /** 框架通用检索：`_page`/`_size`/`_orderBy`/`_keyword` + 列筛选参数，与 `/{crud}/search/page` 同口径。 */
  searchPage: (params: QueryParams) =>
    apiGetPage<PongProbeRunVo>('/pong/probe-run/search/page', params),
  /** 旧 DTO 端点：仅总览看板等固定取数还在用。 */
  page: (params: QueryParams) =>
    apiGetPage<PongProbeRunVo>('/pong/target/runs', {
      ...params,
      pageNum: params.pageNum ?? params._page,
      pageSize: params.pageSize ?? params._size,
      _page: undefined,
      _size: undefined,
    }),
};
