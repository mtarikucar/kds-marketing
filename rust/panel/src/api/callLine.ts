import { request } from './client';
import type { ReadinessCheck } from './readiness';

// The phone line's setup (`/api/calls/line`, `jt_app::usecases::calls::line`): whether a call can
// be made and what stands in the way, the ways to a line, and one's own phone rung to prove it.

/** `jt_calls::line::OWN_PHONE`: the caller's own mobile phone as the line. */
export const OWN_PHONE = 'own_phone';
export const VOICE_BRIDGE = 'voice_bridge';

export const LINE_GIVES = ['outbound', 'inbound', 'recording', 'business_number'] as const;
export type LinePaper = 'id_card' | 'tax_certificate' | 'signature_circular' | 'e_devlet';
export type LineGives = (typeof LINE_GIVES)[number];

/** `jt_calls::line::LineRecipe`: one way to a phone line. */
export interface LineRecipe {
  kind: string;
  /** The provider's name; empty for one's own phone. */
  brand: string;
  gives: LineGives[];
  price?: { monthly_minor: number; /** Absent when the provider's page does not say. */ vat_included?: boolean; paid_yearly: boolean; as_of: string };
  apply_url?: string;
  account_url?: string;
  topup_url?: string;
  papers: LinePaper[];
  lines?: number;
}

export interface LineView {
  capability_id: string;
  kind: string;
  name: string;
  number: string | null;
  ready: boolean;
  checks: ReadinessCheck[];
  checked_at: string | null;
}

export interface LineTest {
  line: string;
  phone: string;
  at: string;
  /** What the person said; absent until they say. */
  rang?: boolean;
}

export interface LineOut {
  ready: boolean;
  /** The line a call goes through when none is named. */
  line: string | null;
  checks: ReadinessCheck[];
  lines: LineView[];
  me: { phone: string | null; tested: LineTest | null };
  setup: { kind: string; stage: 'chosen' | 'applied'; at: string } | null;
  recipes: LineRecipe[];
}

export interface LineTestOut {
  picked_up: boolean;
  failure: string | null;
  line: LineOut;
}

export function getCallLine(): Promise<LineOut> {
  return request('GET', '/api/calls/line');
}

/** `PUT /api/calls/line`: the way chosen (`own_phone` is a line at once), or none to leave it. */
export function setCallLine(input: { kind?: string; stage?: 'chosen' | 'applied' }): Promise<LineOut> {
  return request('PUT', '/api/calls/line', { body: input });
}

/** `POST /api/calls/line/test`: rings the caller's own phone; `409` with `details.reason` when it cannot. */
export function testCallLine(input: { capability_id?: string; phone?: string }): Promise<LineTestOut> {
  return request('POST', '/api/calls/line/test', { body: input });
}

/** `POST /api/calls/line/confirm`: whether the phone rang. */
export function confirmCallLine(rang: boolean): Promise<LineOut> {
  return request('POST', '/api/calls/line/confirm', { body: { rang } });
}
