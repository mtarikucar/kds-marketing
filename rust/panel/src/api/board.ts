import { request } from './client';
import type { Rfc3339, Uuid } from './types';

// What the ideas are planned from (`usecases::board`): competitors, trends, campaigns, series, collaborations,
// hashtag sets, searched words, examples, proofs, the writing rules and each account's profile.

export type BoardKind = 'rival' | 'trend' | 'campaign' | 'series' | 'partner' | 'team_post' | 'channel' | 'hand_post' | 'tag_set' | 'search_word' | 'example' | 'proof' | 'writing' | 'profile';
export type BoardState = 'waiting' | 'active' | 'closed';
export interface ProfilePart { now?: string; want?: string; done?: boolean }

export interface BoardRecord {
  id: Uuid;
  kind: BoardKind;
  title: string;
  state: BoardState;
  data: Record<string, unknown>;
  reason: string | null;
  written_by: { kind: string };
  created_at: Rfc3339;
  updated_at: Rfc3339;
}
export type Phase = 'before' | 'during' | 'after';
/** What comes next in a collaboration or a contest, by whom and until when. */
export interface BoardStep { step: string; by: 'agent' | 'person'; until?: string }
export interface BoardItem extends BoardRecord {
  step?: BoardStep;
  progress?: { ideas: number; missing: Phase[]; posts: number; published: number; measured: Record<string, number>; orders: number; sold: Record<string, number> };
  /** A profile's parts that do not read as they should: a person changes them, then they are looked at. */
  due?: { part: string; state: 'change' | 'check' }[];
  findings?: string[];
}
export interface FormField {
  key: string;
  required: boolean;
  shape: 'text' | 'lines' | 'choice' | 'day' | 'number' | 'link' | 'id' | 'ids' | 'parts';
  choices?: string[];
  most?: number;
}
export interface BoardOut { records: BoardItem[]; form?: FormField[] }

/** `GET /api/ideas/board`: the open records, the newest first; with a kind, its fields too. */
export const getBoard = (kind?: BoardKind): Promise<BoardOut> => request('GET', '/api/ideas/board', { query: { kind } });
/** `POST /api/ideas/board`: writes a record or changes one; a field left out stays, null takes it out. */
export const putBoard = (input: { id?: Uuid; kind?: BoardKind; title?: string; data: Record<string, unknown> }): Promise<BoardRecord> =>
  request('POST', '/api/ideas/board', { body: input });
/** `POST /api/ideas/board/decide`: agrees to a record or closes it. */
export const decideBoard = (id: Uuid, state: 'active' | 'closed', reason?: string): Promise<BoardRecord> =>
  request('POST', '/api/ideas/board/decide', { body: { id, state, reason: reason || undefined } });
