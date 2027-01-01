import { request, seg } from './client';

// One module's records, kept and put back alone (`jt_app::usecases::records`).

export interface Snapshot {
  id: string;
  module_id: string;
  cause: 'asked' | 'nightly' | 'before_put_back';
  taken_at: string;
  expires_at: string;
  rows: number;
}
export interface SnapshotsOut {
  module_id: string;
  /** What putting back does to each table: `out` can only be read. */
  tables: { table: string; how: 'back' | 'add' | 'out' }[];
  /** The newest first. */
  snapshots: Snapshot[];
}
export type LeftWhy = 'went_on' | 'decided' | 'in_use' | 'erased' | 'needs_another' | 'place_taken' | 'no_room' | 'refused';
export interface PutBackOut {
  snapshot: Snapshot;
  done: boolean;
  tables: { table: string; added: number; changed: number; same: number; left: number }[];
  left: { table: string; name: string; why: LeftWhy }[];
  /** Fields of the snapshot that Jeeta no longer has. */
  gone: { table: string; field: string }[];
  /** The changed records as they were just before; null when none changed. */
  undo: string | null;
}
interface RecordsPage { tables: { name: string; rows: number }[]; rows: unknown[]; next: number | null }

export const listSnapshots = (module: string): Promise<SnapshotsOut> =>
  request('GET', `/api/workspace/modules/${seg(module)}/snapshots`);
export const takeSnapshot = (module: string): Promise<Snapshot> =>
  request('POST', `/api/workspace/modules/${seg(module)}/snapshots`);
export const checkSnapshot = (id: string): Promise<PutBackOut> =>
  request('GET', `/api/workspace/snapshots/${seg(id)}`);
export const putBack = (id: string): Promise<PutBackOut> =>
  request('PUT', `/api/workspace/snapshots/${seg(id)}`);

const page = (module: string, query = ''): Promise<RecordsPage> => request('GET', `/api/workspace/modules/${seg(module)}/records${query}`);
/** The tables a module keeps here; refused for one that keeps none. */
export const recordTables = async (module: string) => (await page(module)).tables;
/** Everything a module holds here, read page by page: each table's rows by its name. */
export async function readRecords(module: string): Promise<Record<string, unknown[]>> {
  const all: Record<string, unknown[]> = {};
  for (const { name } of await recordTables(module)) {
    const rows: unknown[] = [];
    let after: number | null = 0;
    while (after !== null) {
      const read: RecordsPage = await page(module, `?table=${encodeURIComponent(name)}&after=${after}&limit=1000`);
      rows.push(...read.rows);
      after = read.next;
    }
    all[name] = rows;
  }
  return all;
}
