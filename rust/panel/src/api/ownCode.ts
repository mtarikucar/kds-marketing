import { request, seg } from './client';

/** What a module may do with one of Jeeta's tools; null when it may not use it at all. */
export type Reach = 'read' | 'write' | 'contact';

/** Where a module came from when another business offered it. */
export interface Origin { offer: string; version: number; seller: string }

/** One of the business's own modules, as the person may use it. */
export interface OwnModule {
  key: string;
  title: string;
  about: string;
  /** The built-in module whose page its screens join; null for a module with a page of its own. */
  place: string | null;
  screens: { name: string; title: string }[];
}
/** What a module looks out for that is so right now. */
export interface OwnAlert {
  module: string; watch: string; key: string; title: string; detail: string;
  /** The page of Jeeta it leads to. */
  open: string | null;
  at: string;
}
export interface OwnCodeOut {
  modules: OwnModule[];
  alerts: OwnAlert[];
  /** Modules that were closed: only their names are left in Jeeta's list. */
  closed: string[];
  /** Those Jeeta stopped in every business, with why. */
  stopped: { key: string; title: string; why: string }[];
}

/** What a trial on a copy of the records found. */
export interface TrialReport {
  ok: boolean;
  title: string;
  place: string | null;
  steps: { step: string; ok: boolean; detail: string }[];
  changes: string[];
  warnings: string[];
  reads: string[];
  writes: string[];
  screens: { name: string; title: string }[];
  /** What it does by itself, in the owner's words. */
  does: string[];
}
export type ProposalStatus = 'waiting' | 'failed' | 'live' | 'refused' | 'taken_back' | 'stale';
export interface OwnProposal {
  id: number;
  at: string;
  by: string;
  module: string;
  /** Whether it closes the module. */
  closes: boolean;
  from: Origin | null;
  title: string;
  reason: string;
  report: TrialReport;
  status: ProposalStatus;
  decided_at: string | null;
  decided_by: string | null;
  note: string | null;
  touches: { tool: string; module: string | null; reach: Reach | null }[];
}
/** A running module as whoever manages the modules sees it. */
export interface RunningModule extends OwnModule {
  functions: { name: string; about: string }[];
  does: { name: string; about: string }[];
}
export interface OwnCodeState {
  /** Whether the person is who decides. */
  may_decide: boolean;
  /** The version that runs now; 0 before the first. */
  version: number;
  modules: RunningModule[];
  /** The keys of those that do not run: removed from Jeeta's list, or their place was. */
  removed: string[];
  /** Why Jeeta stopped a module everywhere, by the module's key; it does not run. */
  stopped: Record<string, string>;
  waiting: OwnProposal[];
  decided: OwnProposal[];
  /** Newest first; only the first can be taken back. */
  versions: { n: number; at: string; by: string; title: string; reason: string }[];
  /** What the modules could not do lately. */
  faults: { module: string; what: string; error: string; times: number; at: string }[];
  /** What modules from the store keep here; `deleted_at` for one that is not in use any more. */
  records: { offer_id: string; title: string; deleted_at: string | null }[];
}
export interface RunOut {
  result: unknown;
  /** What was then done in Jeeta. */
  done: { tool: string | null; ok: boolean; error: string | null }[];
  /** What a tried proposal would have done there. */
  would?: { tool: string; args: unknown }[];
}

const at = (module: string) => `/api/code/modules/${seg(module)}`;

export const getOwnCode = () => request<OwnCodeOut>('GET', '/api/code');
export const getOwnCodeState = () => request<OwnCodeState>('GET', '/api/code/state');
/** With `proposal`, the screen as that proposal would bring it. */
export const getOwnScreen = (module: string, screen: string, proposal?: number) =>
  request<{ title: string; html: string }>('GET', `${at(module)}/screens/${seg(screen)}`, { query: { proposal } });
/** With `proposal`, over that proposal's own copy of the records. */
export const runOwn = (module: string, fn: string, input: unknown, proposal?: number) =>
  request<RunOut>('POST', `${at(module)}/functions/${seg(fn)}`, { body: { input, ...(proposal ? { proposal } : {}) } });
export const decideProposal = (id: number, yes: boolean, why: string) =>
  request<OwnProposal>('POST', `/api/code/proposals/${seg(String(id))}/decision`, { body: { yes, why } });
export const undoVersion = (version: number) => request<OwnCodeState>('POST', `/api/code/versions/${seg(String(version))}/undo`);

interface RecordsPage { tables: { name: string; rows: number }[]; rows: unknown[]; next: number | null }
/** Everything a module from the store keeps here, table by table. */
export async function allRecords(offer: string): Promise<Record<string, unknown[]>> {
  const page = (query: Record<string, string | number>) => request<RecordsPage>('GET', `/api/code/records/${seg(offer)}`, { query });
  const all: Record<string, unknown[]> = {};
  for (const { name } of (await page({})).tables) {
    const rows: unknown[] = [];
    for (let after: number | null = 0; after !== null;) {
      const part: RecordsPage = await page({ table: name, after, limit: 1000 });
      rows.push(...part.rows);
      after = part.next;
    }
    all[name] = rows;
  }
  return all;
}
