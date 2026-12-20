import { request, seg } from './client';

// Phone calls (`/api/calls`, voice V0): the call log, one call with its turns, placing a rep's
// call, recording how it went, and the call policy. Numbers arrive masked (`counterpart`); only
// a person holding `calls.manage` gets `counterpart_e164` in one call's view.

/** `jt_calls::CallState`. */
export type CallState = 'planned' | 'dialing' | 'ringing' | 'live' | 'holding' | 'ending' | 'ended';
/** `jt_calls::CallPurpose`. */
export type CallPurpose = 'service' | 'commercial' | 'callback';
export const CALL_PURPOSES: readonly CallPurpose[] = ['service', 'commercial', 'callback'];
/** `jt_calls::CallOutcome`. */
export type CallOutcome =
  | 'connected'
  | 'no_answer'
  | 'voicemail'
  | 'refused_by_customer'
  | 'appointment'
  | 'callback_requested'
  | 'other';
export const CALL_OUTCOMES: readonly CallOutcome[] = [
  'connected',
  'no_answer',
  'voicemail',
  'refused_by_customer',
  'appointment',
  'callback_requested',
  'other',
];
/** `jt_calls::RefusalReason` keys, as `details.reason` of a refused `POST /api/calls`. */
export const REFUSAL_REASONS = [
  'workspace_inactive',
  'strategy_required',
  'bridge_offline',
  'bridge_busy',
  'person_erased',
  'person_merged',
  'no_phone_identity',
  'suppressed',
  'journey_lost',
  'consent_missing',
  'no_relationship',
  'no_recent_inbound',
  'outside_work_hours',
  'daily_ops_cap',
  'budget_exhausted',
  'disclosure_missing',
  'attempt_limit',
  'attempt_gap',
  'outside_callee_hours',
  'language_not_enabled',
] as const;
export type RefusalReason = (typeof REFUSAL_REASONS)[number];

/** A call as the server shows it (`jt_app::usecases::calls::CallOut.call`). */
export interface CallView {
  id: string;
  capability_id: string;
  direction: 'inbound' | 'outbound';
  purpose: CallPurpose;
  person_id: string | null;
  journey_id: string | null;
  mode: { kind: 'agent' } | { kind: 'human'; rep_extension: string };
  state: CallState;
  /** Masked, e.g. `+90 5** *** ** 67`. */
  counterpart: string;
  /** Only for a person holding `calls.manage`, in one call's view. */
  counterpart_e164?: string;
  started_at: string;
  answered_at: string | null;
  ended_at: string | null;
  end_cause: { cause: string; detail?: string } | null;
  outcome: CallOutcome | null;
  summary: string | null;
  duration_s: number | null;
  cost_minor: number | null;
  recording: { state: 'off' | 'pending' | 'recording'; file_ref?: string | null };
  /** The call's turn timings, summed up; absent from a server before it measured them. */
  latency?: LatencySummary;
  /** The scenario the call was placed with, as it was then. */
  scenario?: ScenarioRef;
  /** The workspace's own outcome the call ended with (`outcome` is its class). */
  result?: string;
  topic?: string;
  /** What the call brought back, by the scenario's fields. */
  fields?: Record<string, string | number | boolean>;
}

/** `jt_calls::OutcomeDef`: one of the workspace's own outcomes. */
export interface OutcomeDef {
  key: string;
  label: string;
  base: CallOutcome;
  note_required: boolean;
  follow_up_required: boolean;
}

/** `jt_calls::FieldKind`. */
export type FieldKind = 'text' | 'number' | 'yes_no' | 'choice' | 'date';
export const FIELD_KINDS: readonly FieldKind[] = ['text', 'number', 'yes_no', 'choice', 'date'];

/** `jt_calls::FieldDef`: a field a call made by a scenario comes back with. */
export interface FieldDef {
  key: string;
  label: string;
  kind: FieldKind;
  options?: string[];
  required: boolean;
}

/** `jt_calls::Scenario`: a script and what a call made by it brings back. */
export interface Scenario {
  key: string;
  name: string;
  /** Kept by the server: one more with every change of the content. */
  version: number;
  purpose: CallPurpose | null;
  language: string;
  opening: string;
  goal: string;
  guide: string[];
  closing: string;
  fields: FieldDef[];
  /** The outcome keys a call made by it may end with; every outcome when empty. */
  outcomes: string[];
  active: boolean;
}

/** `jt_calls::ScenarioRef`. */
export interface ScenarioRef {
  key: string;
  version: number;
  fields?: FieldDef[];
  outcomes?: string[];
}

/** `jt_calls::Desk`. */
export interface Desk {
  outcomes: OutcomeDef[];
  topics: string[];
  scenarios: Scenario[];
}

/** `jt_calls::Percentiles`. */
export interface Percentiles {
  n: number;
  p50: number | null;
  p95: number | null;
}

/** `jt_calls::LatencySummary`: a call's turn timings, in ms. */
export interface LatencySummary {
  turns: number;
  perceived: Percentiles;
  content: Percentiles;
  endpoint: Percentiles;
  stt_final: Percentiles;
  core_round: Percentiles;
  agent: Percentiles;
  barge_in_stop: Percentiles;
  transport: Percentiles;
  backchannel_cuts: number;
  alerts: string[];
}

/** `jt_calls::TurnKind`. */
export type TurnKind =
  | { kind: 'utterance' }
  | { kind: 'say'; by: 'agent' | 'script' }
  | { kind: 'holding' }
  | { kind: 'fallback' }
  | { kind: 'dtmf' }
  | { kind: 'event'; name: string };

/** `jt_calls::Turn`. */
export interface CallTurn {
  seq: number;
  at: string;
  kind: TurnKind;
  text: string;
  meta: { confidence?: number; latency_ms?: number; interrupted_at_char?: number; stt_ms?: number };
}

export interface CallOut {
  call: CallView;
  turns: CallTurn[];
}

/** `jt_calls::BridgePhrases`: what the voice bridge may play on its own. */
export interface CallPhrases {
  acknowledgements: string[];
  fillers: string[];
  long_wait: string[];
  not_heard: string[];
  still_there: string[];
  fault: string[];
}

/**
 * `jt_calls::CallPolicy`. `GET` shows the workspace's approved templates filled in where the owner
 * wrote none; a text saved exactly as shown keeps following the workspace's name.
 */
export interface CallPolicy {
  greeting_inbound: string;
  voicemail_text: string;
  recording_announcement: string;
  disclose_assistant: boolean;
  disclosure_sentence: string;
  holding_default: string[];
  max_duration_s: number;
  slow_agent_s: number;
  holding_again_s: number;
  fallback_after_s: number;
  caller_silence_s: number;
  caller_silence_close_s: number;
  handoff_extension: string | null;
  estimated_minor_per_minute: number;
  /** Played first on an outbound agent call; `null` (stored): the approved template; empty: none. */
  opening_outbound: string | null;
  /** Played after the opening on every agent call; `null` (stored): the approved notice; empty: none. */
  transcript_notice: string | null;
  /** Played before an agent's call ends when its plan brings none; empty: every plan brings its own. */
  closing: string | null;
  phrases: CallPhrases;
  /** The most calls to one person inside `attempt_days`; 0: no cap. */
  attempt_cap: number;
  attempt_days: number;
  /** The least minutes between two calls to one person; 0: none. */
  attempt_gap_minutes: number;
  /** The calling hours where the person called is (local hours). */
  callee_from: number;
  callee_to: number;
  /** The languages an agent's call may be held in. */
  languages: string[];
  /** A business's own line may be called commercially without prior consent where its country allows. */
  business_lines: boolean;
  /** The workspace's outcomes, topics and scenarios; changed by their own calls, not with the policy. */
  desk: Desk;
}

export interface PlaceInput {
  person_id?: string;
  phone?: string;
  purpose: CallPurpose;
  mode: 'human';
  rep_extension: string;
  scenario?: string;
}

export interface EndInput {
  /** A built-in outcome, or `result`: the key of one of the workspace's own. */
  outcome?: CallOutcome;
  result?: string;
  topic?: string;
  fields?: Record<string, string | number | boolean>;
  summary?: string;
}

/** `GET /api/calls`: newest first. */
export function listCalls(query: { person_id?: string; state?: CallState; limit?: number } = {}): Promise<CallView[]> {
  return request('GET', '/api/calls', { query: { ...query } });
}

/** `GET /api/calls/{call_id}`. */
export function getCall(id: string): Promise<CallOut> {
  return request('GET', `/api/calls/${seg(id)}`);
}

/** `POST /api/calls`: a refusal is `409` with `details.reason` (a {@link RefusalReason}). */
export function placeCall(input: PlaceInput): Promise<CallOut> {
  const body: Record<string, unknown> = {
    purpose: input.purpose,
    mode: input.mode,
    rep_extension: input.rep_extension,
  };
  if (input.person_id) body.person_id = input.person_id;
  if (input.phone) body.phone = input.phone;
  if (input.scenario) body.scenario = input.scenario;
  return request('POST', '/api/calls', { body });
}

/** `POST /api/calls/{call_id}/end`. */
export function endCall(id: string, input: EndInput): Promise<CallOut> {
  const body: Record<string, unknown> = input.result ? { result: input.result } : { outcome: input.outcome };
  if (input.topic) body.topic = input.topic;
  if (input.fields && Object.keys(input.fields).length > 0) body.fields = input.fields;
  if (input.summary?.trim()) body.summary = input.summary.trim();
  return request('POST', `/api/calls/${seg(id)}/end`, { body });
}

/** `POST /api/calls/{call_id}/approval`: a person's answer to an agent's planned call. */
export function approveCall(id: string, approve: boolean): Promise<CallOut> {
  return request('POST', `/api/calls/${seg(id)}/approval`, { body: { approve } });
}

/** `GET /api/calls/policy`. */
export function getCallPolicy(): Promise<CallPolicy> {
  return request('GET', '/api/calls/policy');
}

/** `PUT /api/calls/policy`: the whole policy. */
export function setCallPolicy(policy: CallPolicy): Promise<CallPolicy> {
  return request('PUT', '/api/calls/policy', { body: policy });
}

/** `PUT /api/calls/outcomes`: the outcome list, the topics, or both; answers the desk. */
export function setCallOutcomes(input: { outcomes?: OutcomeDef[]; topics?: string[] }): Promise<Desk> {
  return request('PUT', '/api/calls/outcomes', { body: input });
}

/** `PUT /api/calls/scenarios`: one scenario by its key; answers it with its version. */
export function setCallScenario(scenario: Omit<Scenario, 'version'>): Promise<Scenario> {
  return request('PUT', '/api/calls/scenarios', { body: scenario });
}
