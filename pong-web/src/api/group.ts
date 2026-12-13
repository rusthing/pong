import { apiDelete, apiGet, apiPost, apiPut } from './client';
import type {
  Id,
  PongGroupInput,
  PongGroupModifyInput,
  PongGroupTreeVo,
  PongGroupVo,
} from './types';

const BASE = '/pong/group';

export const groupApi = {
  tree: () => apiGet<PongGroupTreeVo[]>(`${BASE}/tree`),
  add: (input: PongGroupInput) => apiPost<PongGroupVo>(BASE, input),
  modify: (input: PongGroupModifyInput) => apiPut<PongGroupVo>(BASE, input),
  remove: (id: Id) => apiDelete<PongGroupVo>(`${BASE}/${id}`),
};
