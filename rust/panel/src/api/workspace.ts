import { request } from './client';
import type { Notice } from './reviews';
import type { Rfc3339, Uuid, WorkspaceOut, WorkspaceStatus } from './types';

/** `GET /api/workspace`: the session's current workspace, with the caller's role there. */
export function getWorkspace(): Promise<WorkspaceOut> {
  return request('GET', '/api/workspace');
}

/** `usecases::workspace::CustomerWeek`: a workspace's last seven days and what it waits for. */
export interface CustomerWeek {
  followers: number | null;
  gained: number | null;
  reach: number | null;
  posts: number;
  last_post_at: Rfc3339 | null;
  /** Planned for the next seven days. */
  planned: number;
  orders: number;
  notices: Notice[];
}
export interface CustomerOut {
  id: Uuid;
  name: string;
  status: WorkspaceStatus;
  /** `null` where the workspace is not running or the role does not see the numbers. */
  week: CustomerWeek | null;
}
/** `GET /api/workspace/customers`: every workspace the person works in, the ones with something to know first. */
export const getCustomers = (): Promise<CustomerOut[]> => request('GET', '/api/workspace/customers');
