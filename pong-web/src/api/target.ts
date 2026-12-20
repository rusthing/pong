import { apiDelete, apiGet, apiGetList, apiGetPage, apiPost, apiPut, type QueryParams } from './client';
import type {
  Id,
  PongOverviewVo,
  PongProbeResultVo,
  PongScanConfigVo,
  PongTargetInput,
  PongTargetListItemVo,
  PongTargetModifyInput,
  PongTargetTestDraftInput,
  PongTargetVo,
} from './types';

const BASE = '/pong/target';

export const targetApi = {
  pageByGroup: (params: QueryParams) =>
    apiGetPage<PongTargetListItemVo>(`${BASE}/page-by-group`, {
      ...params,
      pageNum: params.pageNum ?? params._page,
      pageSize: params.pageSize ?? params._size,
      _page: undefined,
      _size: undefined,
    }),
  /** 分组树 + 通用检索参数（列筛选、关键字、排序、分页）分页，口径同 `/{crud}/search/page`。 */
  searchPageByGroup: (params: QueryParams) =>
    apiGetPage<PongTargetListItemVo>(`${BASE}/search/page-by-group`, params),
  get: (id: Id) => apiGet<PongTargetVo>(`${BASE}/${id}`),
  list: () => apiGetList<PongTargetVo>(`${BASE}/list`),
  add: (input: PongTargetInput) => apiPost<PongTargetVo>(BASE, input),
  modify: (input: PongTargetModifyInput) => apiPut<PongTargetVo>(BASE, input),
  remove: (id: Id) => apiDelete<PongTargetVo>(`${BASE}/${id}`),
  run: (ids: Id[]) => apiPost<PongProbeResultVo[]>(`${BASE}/run`, { ids }),
  testSaved: (id: Id) => apiPost<PongProbeResultVo>(`${BASE}/test`, { id }),
  testDraft: (input: PongTargetTestDraftInput) =>
    apiPost<PongProbeResultVo>(`${BASE}/test-draft`, input),
  setEnabled: (id: Id, enabled: boolean) =>
    apiPost<PongTargetVo>(`${BASE}/enabled`, { id, enabled }),
  silence: (id: Id, silenceUntilMs: Id, cancel = false) =>
    apiPost<PongTargetVo>(`${BASE}/silence`, { id, silenceUntilMs, cancel }),
  overview: () => apiGet<PongOverviewVo>(`${BASE}/overview`),
  scanConfig: () => apiGet<PongScanConfigVo>(`${BASE}/scan-config`),
};
