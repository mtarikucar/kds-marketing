import { tabAddress } from './tab';
import { request, seg } from './client';
import type { Rfc3339, Uuid } from './types';

// How a business is started and kept in order (`usecases::setup`), and the welcome form it opens
// for someone with no account.

export interface SetupStep { key: string; due: string | null; done: boolean; late: boolean }
export type AccountOwner = 'business' | 'agency';
export interface SetupAccount {
  capability_id: Uuid;
  kind: string;
  name: string;
  live: boolean;
  two_admins: boolean;
  two_step: boolean;
  owner: AccountOwner | null;
  /** The business the platform itself names as the owner, when it told. */
  owner_name: string | null;
}
export interface SetupAgentKey { key_id: Uuid; name: string; seen_at: Rfc3339 | null; idle: boolean }
export type RequestKind = 'delete' | 'copy' | 'correct';
export interface DataRequest { id: Uuid; kind: RequestKind; person_id: Uuid | null; note: string; at: Rfc3339; due: Rfc3339; closed_at: Rfc3339 | null }
export interface SetupOut {
  /** The first of the thirty days (`YYYY-MM-DD`); `null` when none was named. */
  started_on: string | null;
  steps: SetupStep[];
  questions: string[];
  intake: { at: Rfc3339; name: string; answers: Record<string, string> } | null;
  link: string | null;
  call: { at: Rfc3339; notes: string } | null;
  managers: number;
  accounts: SetupAccount[];
  agent_keys: SetupAgentKey[];
  access_reviewed_at: Rfc3339 | null;
  access_due: Rfc3339;
  modules: { module: string; owner: Uuid | null }[];
  requests: DataRequest[];
  keep_months: number | null;
  past_keep: number;
  handed_over_at: Rfc3339 | null;
}
/** Only what is given is changed. */
export interface SetupSave {
  start?: boolean;
  link?: { open: boolean; renew?: boolean };
  call?: { at: Rfc3339; notes: string };
  account?: { capability_id: Uuid; two_admins: boolean; two_step: boolean; owner: AccountOwner | null };
  module_owner?: { module: string; owner: Uuid | null };
  access_reviewed?: boolean;
  keep_months?: number;
  handed_over?: boolean;
}
export interface HandoverOut {
  posts: number;
  cards: number;
  reports: number;
  files: number;
  bytes: number;
  parts: { part: number; files: number; bytes: number }[];
}
export const getSetup = () => request<SetupOut>('GET', '/api/workspace/setup');
export const saveSetup = (body: SetupSave) => request<SetupOut>('PATCH', '/api/workspace/setup', { body });
export const openRequest = (body: { kind: RequestKind; person_id?: Uuid; note: string }) => request<DataRequest>('POST', '/api/workspace/requests', { body });
export const closeRequest = (id: Uuid, erase: boolean) => request<SetupOut>('POST', `/api/workspace/requests/${seg(id)}/close`, { body: { erase } });
export const forgetIdle = () => request<SetupOut>('POST', '/api/workspace/forget', { body: { confirm: true } });
export const getHandover = () => request<HandoverOut>('GET', '/api/workspace/handover');
/** Where one part of the package downloads from. */
export const handoverHref = (part: number) => tabAddress(`/api/workspace/handover/${part}`);

export interface IntakePage { business: string; questions: string[]; sent: boolean }
export const intakePage = (token: string) => request<IntakePage>('GET', `/api/intake/${seg(token)}`, { redirectOn401: false });
export const intakeSend = (token: string, body: { name: string; answers: Record<string, string> }) => request<IntakePage>('POST', `/api/intake/${seg(token)}`, { body, redirectOn401: false });
