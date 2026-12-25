import type { ProspectListQuery, ProspectSort } from '@/api/types';

// What the pool's list shows, as the address holds it: the values chosen of each class, the name
// searched for, how recent, the order and the page. Kept in the address so that a reload, the back
// button and a shared link all show the same list.

/** `jt_app::ports::prospects::NO_VALUE`: "without one", as a class's value. */
export const NO_VALUE = '-';
const SEPARATOR = '|';

/** Every class of the pool: its name in the address and in the server's query. */
export const CLASSES = {
  status: 'status',
  bucket: 'bucket',
  segment: 'segment_key',
  purpose: 'icp_key',
  city: 'city',
  sector: 'sector',
  task: 'research_task_id',
} as const satisfies Record<string, keyof ProspectListQuery>;
export type ClassKey = keyof typeof CLASSES;
export const CLASS_KEYS = Object.keys(CLASSES) as ClassKey[];

/** Recorded since the start of today, or of the day six or twenty-nine days before. */
export const RECENT = { today: 0, week: 6, month: 29 } as const;
export type Recent = keyof typeof RECENT;

const SORTS: readonly ProspectSort[] = ['created', 'score', 'name', 'sector', 'city', 'status', 'segment_key', 'icp_key'];

export interface PoolSort {
  by: ProspectSort;
  descending: boolean;
}
export const NEWEST_FIRST: PoolSort = { by: 'created', descending: true };

export interface PoolView {
  among: Record<ClassKey, readonly string[]>;
  /** Part of the business name. */
  name: string;
  recent: Recent | '';
  sort: PoolSort;
  /** From 1. */
  page: number;
}

export function readView(params: URLSearchParams): PoolView {
  const among = {} as Record<ClassKey, readonly string[]>;
  for (const key of CLASS_KEYS) {
    among[key] = [...new Set((params.get(key) ?? '').split(SEPARATOR).filter(Boolean))];
  }
  const recent = params.get('recent') ?? '';
  const by = SORTS.find((s) => s === params.get('sort'));
  const page = Number(params.get('page'));
  return {
    among,
    name: params.get('q') ?? '',
    recent: Object.keys(RECENT).includes(recent) ? (recent as Recent) : '',
    sort: by ? { by, descending: params.get('order') === 'desc' } : NEWEST_FIRST,
    page: Number.isSafeInteger(page) && page > 1 ? page : 1,
  };
}

/** The address of `view`; what is as usual is left out. */
export function writeView(view: PoolView): URLSearchParams {
  const params = new URLSearchParams();
  for (const key of CLASS_KEYS) if (view.among[key].length) params.set(key, view.among[key].join(SEPARATOR));
  if (view.name) params.set('q', view.name);
  if (view.recent) params.set('recent', view.recent);
  if (!sameSort(view.sort, NEWEST_FIRST)) {
    params.set('sort', view.sort.by);
    params.set('order', view.sort.descending ? 'desc' : 'asc');
  }
  if (view.page > 1) params.set('page', String(view.page));
  return params;
}

export const sameSort = (a: PoolSort, b: PoolSort) => a.by === b.by && a.descending === b.descending;

/** Whether anything narrows the list. */
export const narrowed = (view: PoolView) => !!view.name || !!view.recent || CLASS_KEYS.some((key) => view.among[key].length > 0);

/** `view` with nothing narrowing it, in the same order. */
export const cleared = (view: PoolView): PoolView => ({ ...readView(new URLSearchParams()), sort: view.sort });

/** The conditions of `view` as the server takes them; `now` says which day today is. */
export function conditionsOf(view: PoolView, now = new Date()): ProspectListQuery {
  const query: Record<string, string> = {};
  for (const key of CLASS_KEYS) if (view.among[key].length) query[CLASSES[key]] = view.among[key].join(SEPARATOR);
  if (view.name) query.q = view.name;
  if (view.recent) query.created_from = new Date(now.getFullYear(), now.getMonth(), now.getDate() - RECENT[view.recent]).toISOString();
  return query;
}
