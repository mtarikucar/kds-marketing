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
  'spend_stopped',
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
  /** The PBX's own id of the call, once it gave one. */
  pbx_unique_id?: string | null;
  incall?: InCall;
  /** How it was judged by the workspace's quality card. */
  review?: CallReview;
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
  /** Whether its recording can be listened to. */
  recording_stored?: boolean;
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

/** `jt_calls::Queue`: a list of people to call for one purpose. */
export interface CallQueue {
  key: string;
  name: string;
  purpose: CallPurpose;
  scenario: string | null;
  /** Only a worker holding this skill is handed its items. */
  skill: string | null;
  /** 0 to 9; a higher queue is served first. */
  priority: number;
  max_attempts: number;
  retry_minutes: number;
  active: boolean;
  /** The capability id of the phone line its calls go over. */
  line?: string | null;
}

/** `jt_calls::ItemState`. */
export type QueueItemState = 'waiting' | 'taken' | 'done' | 'dropped';

/** `jt_calls::QueueItem`, with its person's name where a list shows it. */
export interface QueueItem {
  id: string;
  queue: string;
  person_id: string;
  state: QueueItemState;
  due_at: string;
  priority: number;
  attempts: number;
  note?: string;
  taken_by?: string;
  taken_until?: string;
  last_call?: string;
  closed_reason?: string;
  /** The only worker it is handed to. */
  assigned_to?: string;
  created_at: string;
  person_name?: string | null;
}

/** `jt_app::ports::calls::QueueCount`. */
export interface QueueCount {
  queue: string;
  due: number;
  later: number;
  taken: number;
  done: number;
  dropped: number;
}

/** `jt_calls::WorkerState`; `on_call` is set by the calls. */
export type WorkerState = 'available' | 'on_call' | 'break' | 'offline';

/** `jt_app::usecases::calls::queue::WorkerRow`. */
export interface CallWorker {
  key: string;
  kind: 'human' | 'agent';
  state: WorkerState;
  skills: string[];
  extension?: string;
  /** The shift; always on duty when left out. */
  hours?: Inbound['hours'];
  since: string;
  name?: string | null;
  own?: boolean;
}

/** `jt_app::usecases::calls::queue::NextOut`: the next item with what its call needs. */
export interface NextItem {
  item: QueueItem | null;
  queue: CallQueue | null;
  scenario: Scenario | null;
  person: { id: string; name: string; company: string; phone: string | null } | null;
  history: { id: string; started_at: string | null; outcome: CallOutcome | null; result?: string | null; topic?: string | null; summary: string | null }[];
  /** What the reviews of the worker's own latest calls told them. */
  coaching?: { call_id: string; score: number; missed: string[]; note: string; at: string }[];
}

/** `jt_calls::Criterion`: a point of the quality card. */
export interface Criterion {
  key: string;
  label: string;
  weight: number;
  /** A call that misses it scores 0. */
  critical: boolean;
}

export const CALL_MARKS = ['met', 'partly', 'missed', 'not_applicable'] as const;
export type CallMark = (typeof CALL_MARKS)[number];

/** `jt_calls::Review`: the marks with the points as they were when the call was judged. */
export interface CallReview {
  marks: (Criterion & { mark: CallMark })[];
  score: number;
  note: string;
  worker: string | null;
  at: string;
}

/** `jt_calls::Desk`. */
export interface Desk {
  outcomes: OutcomeDef[];
  topics: string[];
  scenarios: Scenario[];
  queues?: CallQueue[];
  inbound?: Inbound;
  /** The points a call is judged by. */
  scorecard?: Criterion[];
}

/** `jt_calls::Target`: where a call that came in is sent. */
export type InboundTarget =
  | { kind: 'line'; code: string }
  | { kind: 'number'; to: string }
  | { kind: 'worker'; skill?: string }
  | { kind: 'voicemail' }
  | { kind: 'callback' }
  | { kind: 'hang_up' };

export const INBOUND_TARGETS = ['line', 'number', 'worker', 'voicemail', 'callback', 'hang_up'] as const;
export type InboundTargetKind = (typeof INBOUND_TARGETS)[number];

/** `jt_calls::InboundStep`: what the caller hears and where the call goes. */
export interface InboundStep {
  say: string;
  to: InboundTarget;
}

/** `jt_calls::Inbound`: the workspace's rules for the calls that come in. */
export interface Inbound {
  active: boolean;
  /** IANA time zone the hours and holidays are read in. */
  tz: string;
  /** Empty: always open. Days are 1 (Monday) to 7; times `HH:MM`. */
  hours: { days: number[]; from: string; to: string }[];
  holidays: { date: string; name: string }[];
  /** E.164 numbers, or a beginning ending with `*`. */
  blocked: string[];
  closed: InboundStep;
  menu: { key: string; label: string; step: InboundStep }[];
  otherwise: InboundStep;
  known: InboundStep | null;
  overflow: InboundStep;
  missed_queue: string | null;
  /** The scenario an agent on duty answers with on its own line. */
  scenario?: string | null;
}

export const INBOUND_REASONS = ['blocked', 'holiday', 'closed', 'known', 'menu', 'otherwise', 'overflow'] as const;
export type InboundReason = (typeof INBOUND_REASONS)[number];

/** `jt_calls::InboundCall`, with its person's name. */
export interface InboundCall {
  id: string;
  at: string;
  call_ref?: string;
  person_id?: string;
  /** The caller's number, masked. */
  from: string;
  key?: string;
  reason: InboundReason;
  to: InboundTarget;
  worker?: string;
  queue_item?: string;
  answered?: boolean;
  person_name?: string | null;
}

/** `jt_app::usecases::calls::inbound::RouteOut`. */
export interface InboundRoute {
  active: boolean;
  reason?: InboundReason;
  say?: string;
  to?: InboundTarget;
  worker?: string;
  extension?: string;
  code?: string;
  caller?: { id: string; name: string };
  queue_item?: string;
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
  | { kind: 'say'; by: 'agent' | 'script' | 'rep' }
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
  /** The number to dial by hand: only for the person who placed a call over their own phone, while it lasts. */
  dial?: string | null;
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
  /** Asks the caller to rate the call with a key from 1 to 5; empty: nobody is asked by key. */
  csat_question?: string;
  /** How many days a call's stored recording is kept. */
  recording_days: number;
  /** What a dialled agent call does when an answering machine picks up. */
  machine?: MachineRule;
  /** What a period's measures are held against. */
  targets?: CallTargets;
}

/** `jt_calls::Targets`. */
export interface CallTargets {
  answer_within_s: number;
  service_percent: number;
  abandoned_percent: number;
  csat: number;
  quality: number;
}

export interface MachineRule {
  detect: boolean;
  words: number;
  then: 'hang_up' | 'leave_message';
  message: string;
}

/** What happened on a call besides its turns. */
export interface InCall {
  held?: boolean;
  recording_paused?: boolean;
  machine?: boolean;
  csat?: { score: number; by: 'key' | 'said' | 'form'; comment?: string; at: string } | null;
}

export interface PlaceInput {
  person_id?: string;
  phone?: string;
  /** The queue item the call is for: the call takes its person and its queue's scenario. */
  queue_item?: string;
  purpose: CallPurpose;
  mode: 'human';
  /** What rings first; none on one's own phone. */
  rep_extension?: string;
  /** The line, when the workspace has several; its own when left out. */
  capability_id?: string;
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

/** `GET /api/calls`: newest first; `before` (the last call read) answers the older ones. */
export function listCalls(query: { person_id?: string; state?: CallState; limit?: number; before?: string } = {}): Promise<CallView[]> {
  return request('GET', '/api/calls', { query: { ...query } });
}

/** `GET /api/calls/{call_id}`. */
export function getCall(id: string): Promise<CallOut> {
  return request('GET', `/api/calls/${seg(id)}`);
}

/** Where to listen to a call's stored recording; the address is good for 15 minutes. */
export interface CallRecording {
  call_id: string;
  url: string;
  url_expires_at: string;
  mime: string;
  size_bytes: number;
  recorded_at: string;
  kept_until: string;
}

/** `GET /api/calls/{call_id}/recording` (calls.manage; each one is ledgered); 404: none stored. */
export function getCallRecording(id: string): Promise<CallRecording> {
  return request('GET', `/api/calls/${seg(id)}/recording`);
}

/** `DELETE /api/calls/{call_id}/recording`: it cannot be brought back. */
export function deleteCallRecording(id: string): Promise<{ deleted: boolean }> {
  return request('DELETE', `/api/calls/${seg(id)}/recording`);
}

/** Whether a call for one purpose would be placed now (`jt_app::usecases::calls::PurposeCheck`). */
export interface PurposeCheck {
  purpose: CallPurpose;
  open: boolean;
  /** Why it would be refused (a {@link RefusalReason}). */
  reason?: string;
  /** When the person may be called again. */
  from?: string;
}

/** `GET /api/calls/check`: what a rep's call would be refused with now, by purpose; nobody is rung. */
export function checkCall(query: { person_id?: string; phone?: string; capability_id?: string; queue_item?: string }): Promise<{ person_id: string; purposes: PurposeCheck[] }> {
  return request('GET', '/api/calls/check', { query });
}

/** `POST /api/calls`: a refusal is `409` with `details.reason` (a {@link RefusalReason}). */
export function placeCall(input: PlaceInput): Promise<CallOut> {
  const body: Record<string, unknown> = {
    purpose: input.purpose,
    mode: input.mode,
  };
  if (input.rep_extension) body.rep_extension = input.rep_extension;
  if (input.capability_id) body.capability_id = input.capability_id;
  if (input.person_id) body.person_id = input.person_id;
  if (input.phone) body.phone = input.phone;
  if (input.scenario) body.scenario = input.scenario;
  if (input.queue_item) body.queue_item = input.queue_item;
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

/** `PUT /api/calls/scorecard`: the whole quality card. */
export function setCallScorecard(criteria: Criterion[]): Promise<{ criteria: Criterion[] }> {
  return request('PUT', '/api/calls/scorecard', { body: { criteria } });
}

/** `POST /api/calls/:id/review`: a mark for every point of the card, and the coaching note. */
export function reviewCall(id: string, input: { marks: Record<string, CallMark>; note: string }): Promise<CallOut> {
  return request('POST', `/api/calls/${seg(id)}/review`, { body: input });
}

/** `PUT /api/calls/scenarios`: one scenario by its key; answers it with its version. */
export function setCallScenario(scenario: Omit<Scenario, 'version'>): Promise<Scenario> {
  return request('PUT', '/api/calls/scenarios', { body: scenario });
}

/** `PUT /api/calls/queues`: one queue by its key. */
export function setCallQueue(queue: CallQueue): Promise<CallQueue> {
  return request('PUT', '/api/calls/queues', { body: queue });
}

/** `POST /api/calls/queue-items`: people onto a queue; who could not be added is named with the reason. */
export function addToCallQueue(input: { queue: string; person_ids: string[]; due_at?: string; note?: string }): Promise<{ added: QueueItem[]; skipped: { person_id: string; reason: string }[] }> {
  return request('POST', '/api/calls/queue-items', { body: input });
}

/** `GET /api/calls/queue-items`: the queues' counts and their items, the soonest due first. */
export function listCallQueueItems(query: { queue?: string; state?: QueueItemState; limit?: number } = {}): Promise<{ counts: QueueCount[]; items: QueueItem[] }> {
  return request('GET', '/api/calls/queue-items', { query: { ...query } });
}

/** `POST /api/calls/next`: takes the next due item; `409` with `details.reason` when the worker may not. */
export function nextCallItem(queue?: string): Promise<NextItem> {
  return request('POST', '/api/calls/next', { body: queue ? { queue } : {} });
}

/** `POST /api/calls/queue-items/{item_id}/release`. */
export function releaseCallItem(id: string, input: { action: 'requeue' | 'drop' | 'done' | 'assign'; worker?: string; due_at?: string }): Promise<QueueItem> {
  return request('POST', `/api/calls/queue-items/${seg(id)}/release`, { body: input });
}

/** `PUT /api/calls/worker`: the caller's own record when `worker` is left out. */
export function setCallWorker(input: { worker?: string; state?: 'available' | 'break' | 'offline'; skills?: string[]; extension?: string; hours?: Inbound['hours'] }): Promise<CallWorker> {
  return request('PUT', '/api/calls/worker', { body: input });
}

/** `GET /api/calls/workers`. */
export function listCallWorkers(): Promise<CallWorker[]> {
  return request('GET', '/api/calls/workers');
}

/** `jt_app::usecases::calls::board::Board`: the calls as they stand right now. */
export interface CallBoard {
  at: string;
  queues: (QueueCount & { name: string; active: boolean; due_since: string | null })[];
  workers: CallWorker[];
  live: {
    id: string;
    direction: 'inbound' | 'outbound';
    purpose: CallPurpose;
    state: CallState;
    counterpart: string;
    person_id: string | null;
    person_name: string | null;
    /** The key of the worker who holds it. */
    worker: string | null;
    started_at: string;
    answered_at: string | null;
    held: boolean;
    consult: { to_extension: string; state: string } | null;
    /** An agent holds it: a supervisor may listen in and whisper. */
    agent: boolean;
    /** A supervisor's phone rings (`listening` false) or hears the call. */
    monitor: { to_extension: string; listening: boolean } | null;
  }[];
}

export interface MeasureSlice {
  key: string;
  count: number;
}

/** `jt_app::usecases::calls::board::MeasuresOut`; `null` where there was nothing to measure. */
export interface CallMeasures {
  from: string;
  to: string;
  targets: CallTargets;
  /** The targets missed: `service`, `abandoned`, `csat`, `quality`. */
  missed: string[];
  placed: { placed: number; reached: number; reached_percent: number | null };
  came_in: {
    offered: number;
    answered: number;
    abandoned: number;
    abandoned_percent: number | null;
    answer_s: number | null;
    service_percent: number | null;
    turned_away: number;
  };
  talk_s: number | null;
  wrap_s: number | null;
  handle_s: number | null;
  first_contact_percent: number | null;
  csat: number | null;
  csat_answers: number;
  /** The mean score of the reviewed calls, and how many were. */
  quality: number | null;
  reviewed: number;
  cost_minor: number;
  cost_per_reached_minor: number | null;
  outcomes: MeasureSlice[];
  topics: MeasureSlice[];
  workers: { worker: string; calls: number; reached: number; handle_s: number | null; csat: number | null; quality: number | null; occupancy_percent: number | null }[];
  lines: { capability_id: string; placed: number; answered_percent: number | null; before_percent: number | null; short_percent: number | null; falling: boolean }[];
  /** By local weekday (Monday first) and hour. */
  heat: number[][];
  complete: boolean;
  tz: string;
  names: Record<string, string>;
}

/** `GET /api/calls/board`. */
export function getCallBoard(): Promise<CallBoard> {
  return request('GET', '/api/calls/board');
}

/** `POST /api/calls/{call_id}/monitor`: rings the caller's own extension to hear the call; `end` stops it. */
export function monitorCall(id: string, input: { end?: boolean } = {}): Promise<unknown> {
  return request('POST', `/api/calls/${seg(id)}/monitor`, { body: input });
}

/** `POST /api/calls/{call_id}/whisper`: a note only the agent on the call reads. */
export function whisperCall(id: string, text: string): Promise<unknown> {
  return request('POST', `/api/calls/${seg(id)}/whisper`, { body: { text } });
}

/** `POST /api/calls/{call_id}/transfer` to the caller's own extension. */
export function takeCallOver(id: string): Promise<unknown> {
  return request('POST', `/api/calls/${seg(id)}/transfer`, { body: { to_me: true } });
}

/** `GET /api/calls/measures?days=`: the last local days (1 is today). Needs `calls.manage`. */
export function getCallMeasures(days: number): Promise<CallMeasures> {
  return request('GET', `/api/calls/measures?days=${days}`);
}

/** `PUT /api/calls/inbound`: the whole rules. */
export function setCallInbound(rules: Inbound): Promise<Inbound> {
  return request('PUT', '/api/calls/inbound', { body: rules });
}

/** `GET /api/calls/inbound`: the rules, whether open now, and the calls that came in, newest first. */
export function listInboundCalls(limit = 50): Promise<{ rules: Inbound; open_now: boolean; calls: InboundCall[] }> {
  return request('GET', '/api/calls/inbound', { query: { limit } });
}

/** `POST /api/calls/inbound/route` as a dry run: where a call would go, nothing recorded. */
export function tryInboundRoute(input: { from: string; key?: string; at?: string }): Promise<InboundRoute> {
  const body: Record<string, unknown> = { from: input.from, dry_run: true };
  if (input.key) body.key = input.key;
  if (input.at) body.at = input.at;
  return request('POST', '/api/calls/inbound/route', { body });
}
