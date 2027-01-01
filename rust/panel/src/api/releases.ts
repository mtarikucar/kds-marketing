import { request, seg } from './client';

// The versions of one of Jeeta's own modules (`jt_app::usecases::releases`).

export interface ModuleVersions {
  module_id: string;
  /** The version in force here. */
  version: number;
  newest: number;
  lowest: number;
  /** The version this business stays at; null: it follows the newest. */
  chosen: number | null;
  /** Jeeta keeps the module from being newer than this. */
  held: { version: number; why: string; at: string } | null;
  /** The newest first; version 1 is the module before them. */
  versions: { version: number; day: string; name: string; what: string; settled?: string }[];
}

const path = (module: string) => `/api/workspace/modules/${seg(module)}/version`;
export const readVersions = (module: string): Promise<ModuleVersions> => request('GET', path(module));
/** `null`: the newest, now and as new ones come. */
export const setVersion = (module: string, version: number | null): Promise<ModuleVersions> =>
  request('PUT', path(module), { body: { version } });
