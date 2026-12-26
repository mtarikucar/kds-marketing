import { request } from './client';
import type { PostFormat } from './posts';
import type { Rfc3339, Uuid } from './types';

// The shoot page (`usecases::studio::shoot_page`): the owner's one link, and the page it opens for
// whoever films, with no account. A 401 never happens on the page's own calls.

/** The open link; both `null` while none is. */
export interface ShootLink {
  path: string | null;
  opened_at: Rfc3339 | null;
}
export const shootLink = () => request<ShootLink>('GET', '/api/studio/shoot-link');
export const shootLinkOpen = (renew = false) => request<ShootLink>('POST', '/api/studio/shoot-link', { body: { renew } });
export const shootLinkClose = () => request<ShootLink>('DELETE', '/api/studio/shoot-link');

export interface ShootPageItem {
  id: Uuid;
  text: string;
  title: string | null;
  format: PostFormat | null;
  /** The Istanbul day the post goes out (`YYYY-MM-DD`). */
  day: string | null;
  /** The last day it can be filmed. */
  by: string | null;
  /** Who films it, when someone was named. */
  person: string | null;
  /** How the post opens. */
  hook: string | null;
  files: number;
}
export interface ShootPage {
  business: string;
  items: ShootPageItem[];
}
const at = (token: string) => `/api/shoot/${encodeURIComponent(token)}`;
export const shootPage = (token: string) => request<ShootPage>('GET', at(token), { redirectOn401: false });
/** Where the page's files are streamed (`fileStream`'s `route`). */
export const shootFilesRoute = (token: string) => `${at(token)}/files`;
export const shootSend = (token: string, requestId: string, file_ids: string[]) =>
  request<ShootPage>('POST', `${at(token)}/requests/${requestId}`, { body: { request_key: crypto.randomUUID(), file_ids }, redirectOn401: false });
