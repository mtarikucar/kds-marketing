import { request } from './client';
import type { Notice } from './reviews';
import type { Rfc3339, Uuid, WorkspaceOut, WorkspaceStatus } from './types';

/** `GET /api/workspace`: the session's current workspace, with the caller's role there. */
export function getWorkspace(): Promise<WorkspaceOut> {
  return request('GET', '/api/workspace');
}
