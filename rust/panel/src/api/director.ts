import { request, seg } from './client';

/** One of the business's own modules, made by its operations director. */
export interface OwnModule {
  key: string;
  title: string;
  about: string;
  /** The Jeeta module whose page its screens join; null for a module standing by itself. */
  place: string | null;
  screens: { name: string; title: string }[];
}
export interface OwnModulesOut {
  /** This server is a copy: nothing it does leaves the computer. */
  local: boolean;
  modules: OwnModule[];
  /** Its modules that were taken back: only their names are left, so they are not offered again. */
  gone: string[];
}
export interface Trial {
  ok: boolean;
  /** The Jeeta module whose page it joins; null for a module of its own, absent when it closes one. */
  place?: string | null;
  steps: { step: string; ok: boolean; detail: string }[];
  changes: string[];
  warnings: string[];
  /** Name and title of each screen of the proposed module. */
  screens: [string, string][];
  /** What it does by itself, whether or not anybody looks. */
  does?: string[];
}
export interface Proposal {
  id: number;
  at: string;
  kind: 'module' | 'idea';
  title: string;
  reason: string;
  /** Null for an idea. */
  report: Trial | null;
  payload: { evidence?: string; first_step?: string; measure?: string } | null;
  /** What it uses: the tool, the module or the other system the tool belongs to, and whether it changes something there. */
  touches: { tool: string; module: string | null; system?: string | null; write: boolean }[];
  module?: string;
  /** The step of the map it closes. */
  step?: string | null;
  /** What a second look found wrong with it: empty when nothing, absent before one was finished. */
  faults?: string | null;
}
export interface Decision {
  id: number;
  title: string;
  reason: string;
  status: 'live' | 'accepted' | 'refused' | 'stale' | 'failed';
  decided_at: string;
  note: string;
}
/** One step of how the business really runs, as the director found it. */
export interface MapStep {
  key: string;
  title: string;
  /** Who or what does it today, and where. */
  how: string;
  state: 'covered' | 'partial' | 'missing' | 'unseen';
  count: number | null;
  /** What the system does not carry; empty for a covered step. */
  gap: string;
}
export interface DirectorPageOut {
  may_decide: boolean;
  /** In the order the work goes; empty until the director found out. */
  map: MapStep[];
  /** The steps to close, the one that hurts the business most first. */
  map_first: string[];
  map_at: string | null;
  modules: OwnModule[];
  learned: { topic: string; text: string; at: string }[];
  /** Newest first; only the first can be taken back. */
  versions: { n: number; at: string; by: string; title: string; reason: string }[];
  waiting: Proposal[];
  decided: Decision[];
  /** The conversation, oldest first; `mine` is the director's own. */
  talk: { id: number; at: string; by: string; mine: boolean; text: string }[];
  /** What the modules' own watches see right now; gone once it is over. */
  alerts?: { module: string; watch: string; key: string; title: string; detail: string; /** The page of Jeeta it is about. */ open?: string | null; at: string }[];
  /** How much of what the director said the owner has not seen. */
  unread?: number;
  /** Something said to the director is not answered yet. */
  owes: boolean;
  noticed: number;
  /** The director is at its post right now. */
  open: boolean;
  busy: '' | 'answering' | 'looking' | 'resting';
  visited: string | null;
}
export interface RunOut {
  result: unknown;
  /** What was asked of Jeeta's own modules; with `preview`, what would be. */
  done: { tool: string | null; ok: boolean; error?: string | null; preview?: boolean }[];
}

export const getOwnModules = () => request<OwnModulesOut>('GET', '/api/director/modules');
export const getDirector = () => request<DirectorPageOut>('GET', '/api/director');
export const getOwnScreen = (module: string, name: string, preview?: number) =>
  request<{ title: string; html: string }>('GET', '/api/director/screen', { query: { module, name, preview } });
export const runOwn = (module: string, name: string, input: unknown, preview?: number) =>
  request<RunOut>('POST', '/api/director/run', { body: { module, name, input, ...(preview ? { preview } : {}) } });
export const tellDirector = (text: string) => request<object>('POST', '/api/director/talk', { body: { text } });
export const seenDirector = () => request<object>('POST', '/api/director/seen', { body: {} });
export const answerProposal = (id: number, yes: boolean, why: string) =>
  request<{ status: Decision['status'] }>('POST', `/api/director/requests/${seg(String(id))}`, { body: { yes, why } });
export const takeBack = (n: number) => request<object>('POST', `/api/director/versions/${seg(String(n))}/undo`, { body: {} });
