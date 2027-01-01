import { request, seg } from './client';
import type { Uuid } from './types';

// The installations of one module (`jt_app::usecases::copies`, docs/adr/0007). Each is a workspace
// of its own under the business's; they are opened, named and taken away from the business, so
// every call here names the business's workspace, also when this tab stands in a copy.

/** `jt_app::usecases::copies::CopyOut`. */
export interface ModuleCopy {
  copy_id: string;
  module_id: string;
  name: string;
  business_name: string;
  address: string;
  workspace_id: Uuid;
  opened_at: string;
  /** Since when it is taken away; it can be put back until `kept_until`. */
  closed_at?: string;
  kept_until?: string;
}
export interface CopiesOut { copies: ModuleCopy[]; next?: string }

export function listCopies(home: Uuid, moduleId: string, after?: string): Promise<CopiesOut> {
  const query = new URLSearchParams({ module_id: moduleId, ...(after && { after }) });
  return request('GET', `/api/workspace/copies?${query.toString()}`, { workspace: home });
}
/** Opens one more, or gives the one named by `copy_id` another name. */
export function saveCopy(home: Uuid, moduleId: string, body: { copy_id?: string; name: string }): Promise<ModuleCopy> {
  return request('POST', `/api/workspace/modules/${seg(moduleId)}/copies`, { body, workspace: home });
}
export function removeCopy(home: Uuid, copyId: string): Promise<ModuleCopy> {
  return request('DELETE', `/api/workspace/copies/${seg(copyId)}`, { workspace: home });
}
export function restoreCopy(home: Uuid, copyId: string): Promise<ModuleCopy> {
  return request('PUT', `/api/workspace/copies/${seg(copyId)}`, { body: {}, workspace: home });
}
