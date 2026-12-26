import { request, seg } from './client';
import type { CommentLabel, PublicItem, Rfc3339, Uuid } from './types';

// The public side (`jt_app::usecases::inbox::community`): complaints, crises, the jobs left to a
// phone, what was read elsewhere, and the workspace's own answers and rules.

export type RecordKind = 'case' | 'crisis' | 'hand' | 'outside';
export const HAND_JOBS = ['pin', 'block', 'engage', 'hide', 'reply', 'other'] as const;
export type HandJob = (typeof HAND_JOBS)[number];

export interface CommunityRecord {
  id: Uuid;
  kind: RecordKind;
  person_id?: Uuid | null;
  conversation_id?: Uuid | null;
  data: {
    title: string;
    note?: string;
    topic?: string;
    owner?: Uuid;
    item_id?: Uuid;
    replied_at?: Rfc3339;
    outcome?: string;
    job?: HandJob;
    platform?: string;
    author?: string;
    url?: string;
    rating?: number;
    label?: CommentLabel;
    reply?: string;
    level?: number;
    signals?: number;
    posts_stopped?: boolean;
    review?: string;
  };
  opened_at: Rfc3339;
  due_at: Rfc3339 | null;
  closed_at: Rfc3339 | null;
  updated_at: Rfc3339;
}

export const SITUATIONS = [
  'praise', 'question', 'price', 'complaint', 'abuse', 'sale', 'after_hours', 'other',
  'crisis_product', 'crisis_post', 'crisis_account',
] as const;
export type Situation = (typeof SITUATIONS)[number];
export const isCrisisSituation = (s: Situation) => s.startsWith('crisis_');

export interface SavedReply {
  key: string;
  situation: Situation;
  text: string;
  /** A crisis statement is used only once a person approved these very words. */
  approved: boolean;
}
export interface Contact { name: string; phone: string }
export interface CrisisPlan {
  thresholds: [number, number, number];
  /** The level the posts stop at; 0 never stops them. */
  stop_posts_from: number;
  decides: Contact | null;
  backup: Contact | null;
}
export interface Guard {
  words: string[];
  links: boolean;
  hide_labelled: boolean;
  people: { person_id: Uuid; reason: string }[];
  rule: string;
}
export interface RecoveryContact { platform: string; backup: string; note: string; two_step: boolean }
export interface CommunitySettings {
  guard: Guard;
  replies: SavedReply[];
  crisis: CrisisPlan;
  away: { on: boolean; text: string };
  review_places: { platform: string; url: string }[];
  recovery: RecoveryContact[];
  engage_per_day: number;
  follow_up_days: number;
  mail: boolean;
}
export type Gap = 'replies' | 'crisis_statements' | 'guard_rule' | 'approve_statements' | 'deciders' | 'recovery';
export interface CommunityOut {
  settings: CommunitySettings;
  gaps: Gap[];
  cases: CommunityRecord[];
  crises: CommunityRecord[];
  hands: CommunityRecord[];
  outside: CommunityRecord[];
  checks: Record<string, Rfc3339>;
  unlabelled: number;
  signals: { now: number; before: number; level: number };
  /** Whether some message line has working hours; without them the after-hours text never goes. */
  hours_set: boolean;
}
export interface OpenInput {
  kind: RecordKind;
  title: string;
  note?: string;
  topic?: string;
  conversation_id?: Uuid;
  job?: HandJob;
  platform?: string;
  author?: string;
  url?: string;
  rating?: number;
  label?: CommentLabel;
  reply?: string;
  level?: number;
}
export interface UpdateInput {
  action: 'take' | 'replied' | 'note' | 'close' | 'raise' | 'review';
  text?: string;
  outcome?: string;
  level?: number;
  resume_posting?: boolean;
}
export interface KindTimes {
  kind_key: string;
  comments: boolean;
  target_hours: number;
  waits: number;
  answered: number;
  waiting: number;
  median_minutes: number | null;
  in_target: number;
  in_a_day: number;
}
export interface CommunityReport {
  days: number;
  times: KindTimes[];
  labels: Partial<Record<CommentLabel, number>>;
  complaint_topics: { topic: string; count: number }[];
  cases_opened: number;
  cases_closed: number;
  regulars: { person_id: Uuid; name: string; days: number; messages: number }[];
}
export interface CommentRule {
  key: string;
  keywords: string[];
  capability_id?: Uuid;
  subject_external_id?: string;
  private_text: string;
  public_text?: string;
  active: boolean;
  /** Whether Jeeta sends the texts itself, the minute the comment arrives. */
  auto?: boolean;
}

const root = '/api/inbox';
export const getCommunity = () => request<CommunityOut>('GET', `${root}/community`);
/** Replaces the parts given; a part left out stays. */
export const setCommunity = (input: Partial<CommunitySettings>) =>
  request<CommunityOut>('PUT', `${root}/community`, { body: input });
export const openRecord = (input: OpenInput) =>
  request<CommunityRecord>('POST', `${root}/community/records`, { body: input });
export const updateRecord = (id: string, input: UpdateInput) =>
  request<CommunityRecord>('POST', `${root}/community/records/${seg(id)}`, { body: input });
export const getReport = (days: number) =>
  request<CommunityReport>('GET', `${root}/community/report`, { query: { days } });
export const labelItem = (item_id: string, label: CommentLabel, topic?: string) =>
  request<{ items: PublicItem[]; cases: CommunityRecord[] }>('POST', `${root}/items/labels`, {
    body: { labels: [{ item_id, label, ...(topic ? { topic } : {}) }] },
  });
export const listCommentRules = () =>
  request<{ rules: (CommentRule & { funnel?: unknown })[]; window_days: number }>('GET', `${root}/comment-rules`);
/** The whole list: it replaces the one that stands. */
export const setCommentRules = (rules: CommentRule[]) =>
  request<{ rules: (CommentRule & { funnel?: unknown })[]; window_days: number }>('PUT', `${root}/comment-rules`, { body: { rules } });
