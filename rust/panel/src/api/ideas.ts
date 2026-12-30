import { request, seg } from './client';
import type { PostFormat } from './posts';

/** An idea's place (`jt_studio::IdeaStatus`). */
export const IDEA_STATUSES = ['new', 'accepted', 'in_production', 'parked', 'rejected'] as const;
export type IdeaStatus = (typeof IDEA_STATUSES)[number];

/** How far an idea got: its production, a post, a measured result. */
export type TraceStage = 'idea' | 'production' | 'posted' | 'measured';

export interface IdeaTrace {
  stage: TraceStage;
  area?: { id: string; title: string; state: unknown };
  posts: { row_id: string; status: unknown; format?: PostFormat; channel?: unknown; publish_at?: string; published_at?: string; url?: string }[];
  results: { row_id: string; window: unknown; measured_at: string; metrics: Record<string, number | null> }[];
}

export interface Idea {
  id: string;
  title: string;
  angle: string;
  audience?: string;
  format?: PostFormat;
  channel?: string;
  goal_metric?: string;
  /** The Istanbul day it is planned to go out on (`YYYY-MM-DD`). */
  day?: string;
  /** What the owner has to shoot or upload for it. */
  shoot?: string;
  /** What the post is for: a month's plan holds all three. */
  purpose?: 'introduce' | 'interest' | 'sell';
  /** The theme its month is told under. */
  theme?: string;
  /** The materials it is made from. */
  material_ids?: string[];
  /** The campaign or the series it belongs to (`api/board.ts`). */
  campaign_id?: string;
  series_id?: string;
  /** What it rests on: a number measured, a question customers asked, a trend. */
  basis?: string;
  status: IdeaStatus;
  reason?: string;
  area_id?: string;
  created_by: { kind: 'person' | 'agent' | 'system'; component?: string };
  revision: number;
  created_at: string;
  updated_at: string;
  trace: IdeaTrace;
  /** Why starting it would be refused now by the workspace's hook rule. */
  start_blocked?: 'hook_score_missing' | 'hook_score_below_minimum';
}

export interface IdeasOut { ideas: Idea[]; counts: Partial<Record<IdeaStatus, number>>; total: number; next_after: string | null }

export interface ProposeInput { title: string; angle?: string; format?: PostFormat; channel?: string; audience?: string; day?: string; shoot?: string }

/** `GET /api/ideas`: the newest ideas with their traces, and how many sit in each status; `after` is the previous page's `next_after`. */
export function listIdeas(status: IdeaStatus[] = [], limit = 100, after?: string): Promise<IdeasOut> {
  return request('GET', '/api/ideas', { query: { status: status.join(',') || undefined, limit, after } });
}
/** `POST /api/ideas`: a new idea; `409 idea_repeats` when the same idea was written lately. */
export function proposeIdea(input: ProposeInput): Promise<Idea> {
  return request('POST', '/api/ideas', { body: input });
}
/** `POST /api/ideas/{id}/plan`: its day and what has to be shot for it; a field left out stays, null takes it off. */
export function planIdea(id: string, change: { day?: string | null; shoot?: string | null }): Promise<Idea> {
  return request('POST', `/api/ideas/${seg(id)}/plan`, { body: change });
}
/** `POST /api/ideas/{id}/decide`: accept, park, reject, or bring a parked one back. */
export function decideIdea(id: string, status: IdeaStatus, reason?: string): Promise<Idea> {
  return request('POST', `/api/ideas/${seg(id)}/decide`, { body: { status, reason } });
}
/** `POST /api/ideas/{id}/start`: opens the idea's production in the Studio. */
export function startIdea(id: string): Promise<Idea> {
  return request('POST', `/api/ideas/${seg(id)}/start`, { body: {} });
}
