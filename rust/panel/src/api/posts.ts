import { request } from './client';
import type { Slot } from './studio';
import type { Subject } from './materials';

// Olay-driven publishing of Growth Studio (spec 2026-11-03 §14): the post requests the planner's
// triggers write for agents, the planned posts, the weekly summary and the posting policy. Shapes
// are the serde forms of `jt_studio::{package, posts}` and `jt_app::usecases::studio::posts`;
// instants are RFC 3339, days `YYYY-MM-DD`.

/** `jt_studio::PostFormat`, every variant, in its order. */
export const POST_FORMATS = ['story', 'feed_post', 'carousel', 'reel', 'tiktok_video'] as const;
export type PostFormat = (typeof POST_FORMATS)[number];

export type FormatMinutes = Record<PostFormat, number>;
/** A protective cap (D29): per channel and local day, at least `spacing_minutes` apart. */
export interface PostCap {
  per_day: number;
  spacing_minutes: number;
}
/** `jt_studio::PostingPolicy`. */
export interface PostingPolicy {
  lead_minutes: FormatMinutes;
  grace_minutes: FormatMinutes;
  feed_cap: PostCap;
  story_cap: PostCap;
  tiktok_video_cap: PostCap;
  quiet_start_hour: number;
  quiet_end_hour: number;
  floor_days: number;
  debounce_minutes: number;
  horizon_days: number;
  /** The week's account by email on Monday; sent only once it is turned off. */
  weekly_report?: boolean;
  /** The days of a week an agent keeps a post, and a story, planned on; sent only when not three. */
  post_days_per_week?: number;
  story_days_per_week?: number;
}
/** The posting policy and the IANA zone its hours and days are read in. */
export interface PostingSettings {
  policy: PostingPolicy;
  tz: string;
  /** Leave a post with its platform's own scheduler where it has one (off unless switched on). */
  provider_scheduling?: boolean;
}

export type RetirementReason =
  | 'cancelled'
  | 'hypothesis_retired'
  | 'strategy_archived'
  | 'week_ended'
  | 'measurements_complete'
  | 'replanned'
  | 'missed_grace';

/** `jt_studio::PlannedPost`: what a slot of olay-driven publishing carries. */
export interface PlannedPost {
  slot_id: string;
  workspace_id: string;
  format: PostFormat;
  capability_id: string;
  publish_at: string;
  /** When it enters the agent's pending work. */
  prep_start_at: string;
  /** Until when it may still go out. */
  grace_until: string;
  olay_id: string | null;
  package_request_id: string;
  material_ids: string[];
  subject: Subject;
  hypothesis_id: string;
  content_type: string;
  retired: { reason: RetirementReason; at: string } | null;
  created_at: string;
}
export interface PostOut {
  post: PlannedPost;
  slot: Slot;
  /** In the agent's pending work now: its preparation started, still to prepare or send. */
  pending: boolean;
}
export interface PostsOut {
  posts: PostOut[];
  /** The content each post made of a content version came from; empty unless the session reads the production line. */
  contents?: { slot_id: string; project_id: string }[];
  /** How many posts are in the window, on every page together. */
  total?: number;
  /** While more follow: the next page's `after`. */
  next_after?: string | null;
  /** With the settings' revision and the accounts a person paused (`social.account_pause`). */
  settings: PostingSettings & { revision?: number; paused_capability_ids?: string[] };
}

const root = '/api/studio';
/** A page of the planned posts, the latest first (30 unless `limit` says, at most 200). */
export const postsList = (q: { from?: string; until?: string; limit?: number; after?: string } = {}) =>
  request<PostsOut>('GET', `${root}/posts`, { query: { ...q } });
/** Every planned post from `from` on, read 200 at a time. */
export async function postsAll(from: string): Promise<PostsOut> {
  const out = await postsList({ from, limit: 200 });
  while (out.next_after) {
    const page = await postsList({ from, limit: 200, after: out.next_after });
    out.posts.push(...page.posts);
    out.contents = [...(out.contents ?? []), ...(page.contents ?? [])];
    out.next_after = page.next_after;
  }
  return out;
}
/** An owner or manager, in person (panel only). */
export const postingPolicySet = (settings: PostingSettings) =>
  request<PostingSettings>('PUT', `${root}/posting-policy`, { body: settings });

