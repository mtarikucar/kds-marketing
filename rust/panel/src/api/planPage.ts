import { request, seg } from './client';
import type { PostFormat } from './posts';
import type { Rfc3339 } from './types';

// The plan page (`usecases::social::plan_page`): the owner's one link, and the page it opens for
// someone with no account.

/** The open link; `path` and `opened_at` are `null` while none is. */
export interface PlanLink {
  path: string | null;
  opened_at: Rfc3339 | null;
  /** Whoever holds it may answer a post that waits for approval. */
  may_approve: boolean;
}
export const planLinkOpen = (body: { renew?: boolean; may_approve?: boolean } = {}) => request<PlanLink>('POST', '/api/social/plan-link', { body });
export const planLinkClose = () => request<PlanLink>('DELETE', '/api/social/plan-link');

export interface PlanPageItem {
  /** `null` while it is only planned: there is no post to open yet. */
  row_id: string | null;
  /** The Istanbul day (`YYYY-MM-DD`). */
  day: string;
  at: Rfc3339 | null;
  title: string;
  format: PostFormat | null;
  channel: string | null;
  cover_url: string | null;
  state: 'planned' | 'ready' | 'waiting';
}
export interface PlanPage {
  business: string;
  may_approve: boolean;
  items: PlanPageItem[];
}
export interface PlanPagePost {
  item: PlanPageItem;
  text: string;
  media: { url: string; mime: string }[];
  /** What an answer names; `null` when none can be given. */
  revision: number | null;
  can_ask_change: boolean;
}
const at = (token: string) => `/api/plan/${seg(token)}`;
const post = (token: string, row: string) => `${at(token)}/posts/${seg(row)}`;
export const planPage = (token: string) => request<PlanPage>('GET', at(token), { redirectOn401: false });
export const planPost = (token: string, row: string) => request<PlanPagePost>('GET', post(token, row), { redirectOn401: false });
export const planApprove = (token: string, row: string, revision: number) => request<PlanPage>('POST', `${post(token, row)}/approve`, { body: { revision }, redirectOn401: false });
export const planChange = (token: string, row: string, revision: number, note: string) => request<PlanPage>('POST', `${post(token, row)}/change`, { body: { revision, note }, redirectOn401: false });
