import { request, seg } from './client';

/** A record kind of the module graph (`jt_app::usecases::flow::KINDS`). */
/** One field of a record kind's format: what a record of the kind carries. */
export interface FormatField { name: string; type: 'text' | 'number' | 'boolean' | 'date' | 'list' | 'object' | 'any'; required?: boolean; about?: string }
export interface RecordKindOut { key: string; description: string; /** Named by the workspace's own modules. */ own?: boolean; /** Its format; empty: free. */ fields?: FormatField[]; /** The type it carries: its own name unless it is a further topic of a type. */ type?: string; /** What a person named it. */ label?: string }
/** How many of one kind of thing wait in a module (`jt_app::usecases::flow::Waits`). */
export interface FlowWaits { /** Whom it waits for; `list`: a stock nobody has to work off. Absent on a server older than the panel. */ who?: WaitsFor; unit: string; count: number }
export type WaitsFor = 'person' | 'agent' | 'list';
export interface FlowInput { kind: string; waiting: number; from: string[] }
export interface FlowNode {
  id: string;
  name: string;
  description: string;
  builtin: boolean;
  installed: boolean;
  required: boolean;
  consumes: string[];
  produces: string[];
  agents: number;
  /** Who sits in its worker place: `agent:<key id>` or `src:<capability id>`. */
  seat?: string[];
  ready: boolean;
  /** Its own pending work items. */
  work: number;
  /** Everything that waits in it, by what it is; absent on a server older than the panel. */
  waits?: FlowWaits[];
  inputs: FlowInput[];
  /** The inputs and outputs that may be taken off: those a person added, all of a workspace's own module. */
  added_inputs?: string[];
  added_outputs?: string[];
  /** The types it works by itself, with nobody in its place. */
  works?: string[];
  /** The connection kinds its requirements admit: what may be connected for it. */
  accepts?: string[];
  /** The topics between it and the accounts it acts through; absent on a server older than the panel. */
  connection?: { brings: Carried[]; carries: Carried[] };
}
/** One topic on the line between a module and its accounts; `moved`: in the last 7 days, null when not counted. */
export interface Carried { kind: string; moved: number | null }
/** What a connected thing is to a module, and the topic it stands on (`jt_app::usecases::places`). */
export interface FlowStand { module: string; role: 'connection' | 'source' | 'worker'; topic?: string; side?: 'input' | 'output' }
export interface FlowEdge {
  from: string;
  to: string;
  kind: string;
  /** Both ends builtin: one of their own paths. */
  native: boolean;
  /** Records waiting on it; null when only the input's total is known. */
  waiting: number | null;
  /** Records its producer really put down in the last 7 days; null when that path is not counted. */
  moved?: number | null;
  /** It carries results back to past results: a feedback loop. */
  feedback?: boolean;
  /** What flows along it is spent only after a person approves it. */
  approval?: boolean;
  /** A person can take it off the map. */
}
/** A link a person took off: the whole of it, or `topic` alone. */
export interface Cut { from: string; to: string; topic?: string }
export interface LooseEnd { module: string; kind: string; side: 'input' | 'output' }
/** A connected MCP tool Jeeta calls with a module's waiting records (`jt_app::usecases::flow_run::Runner`). */
export interface Runner { module_id: string; enabled: boolean; tool: string; arguments: Record<string, unknown>; produces: string | null }
export interface RunnerOut { capability_id: string; name: string; runner: Runner }
export interface RunnerInput { capability_id: string; module_id: string; enabled: boolean; tool: string; arguments?: Record<string, unknown>; produces?: string | null }
/** A connected account or tool on the map, with the installed modules it serves. */
export interface FlowSource {
  capability_id: string; name: string; kind_key: string; group: string | null;
  status: 'declared' | 'verified' | 'unreachable' | 'retired'; feeds: string[];
  /** Those of `feeds` a person linked it to on the map; they may be taken off. */
  linked?: string[];
  /** The modules whose worker place it sits in. */
  seats?: string[];
  /** What it is to each module it is on; absent on a server older than the panel. */
  stands?: FlowStand[];
}
/**
 * What works the modules without being a connected account: an agent calling in with an API key (a
 * scheduled run when `every_minutes` is known) or a model the platform asks for a module.
 */
export interface FlowWorker {
  id: string; kind: 'agent' | 'model'; name: string; model: string | null; every_minutes: number | null;
  last_seen_at: string | null; calls: number; feeds: string[];
  /** The modules whose worker place it sits in: a person put it there on the map. */
  seats?: string[];
  /** When it last worked in each module, of the last 7 days. */
  worked?: { module: string; at: string }[];
}
/** An agent (`agent-<key id>`) or a tool (`src-<capability id>`) on topics by itself, with no module; its lines are among `edges`. */
export interface FlowOutside { id: string; name: string; inputs: FlowInput[]; outputs: string[] }
/** A service: whoever asks it does not know who answers. `provider` is a module's id or an outside end. */
export interface FlowService {
  key: string; label: string; description: string; request: string; response: string; long?: boolean; timeout_s: number;
  provider?: { node: string; tool?: string }; provider_name: string | null; askers: string[]; open: number;
}
export type JobState = 'asked' | 'accepted' | 'cancelling' | 'done' | 'refused' | 'failed' | 'cancelled' | 'timed_out';
/** A long job, whatever it is, in one shape. */
export interface FlowJob {
  id: string; source: 'service' | 'research' | 'production'; service: string | null; title: string; state: JobState;
  progress: number | null; note: string; asker: string | null; provider: string | null;
  asked_at: string; updated_at: string; expires_at: string | null; can_cancel: boolean; response?: Record<string, unknown>;
}
/** What an installed module needs and nothing connected gives: any one of `kinds` meets it. */
export interface FlowWant { module: string; requirement: string; kinds: string[] }
export interface GraphOut {
  kinds: RecordKindOut[]; nodes: FlowNode[]; edges: FlowEdge[]; loose: LooseEnd[]; runners?: RunnerOut[]; cuts?: Cut[];
  sources?: FlowSource[]; wants?: FlowWant[]; workers?: FlowWorker[]; outside?: FlowOutside[]; services?: FlowService[];
  /** How a person arranged the map, kept for every device; null until then. */
  canvas?: Record<string, unknown> | null;
  views?: FlowView[];
}
/** One line of work on the map: found from what really passes, or saved under a name. */
export interface FlowView { name: string; module_ids: string[]; saved: boolean }
/** One idea, lead or order on its way through the modules; `id` is its last record. */
export interface FlowPiece {
  id: string; kind: string; title: string; link: string | null; /** Where it is now, and since when. */ module_id: string; since: string;
  /** Its way until now, the oldest first. */
  steps: { record_id: string; module_id: string; kind: string; title: string; link: string | null; at: string }[];
  /** The modules that used the last record on its way. */ used_by: string[];
  /** Who has not taken it; `waits`: it stands in that module's inbox. */
  next: { module_id: string; waits: boolean }[];
}
export interface WireInput { from: string; to: string; connected: boolean; kind?: string; /** With a source: put it in the module's worker place. */ seat?: boolean; /** With a source and `kind`: it feeds that topic of the module, or takes it. */ side?: 'input' | 'output' }

export type Actor =
  | { kind: 'human'; user_id: string }
  | { kind: 'agent'; connection_id: string; user_id: string }
  | { kind: 'system'; component: string };
export interface Receipt { record_id: string; consumer: string; outcome: 'used' | 'skipped'; note: string; acked_at: string }
export interface FlowRecord {
  id: string;
  kind: string;
  producer: string;
  title: string;
  summary: string;
  link: string | null;
  data: Record<string, unknown>;
  inputs: string[];
  created_by: unknown;
  created_at: string;
  receipt?: Receipt;
}
export type RecordsView = 'inbox' | 'produced' | 'received' | 'arrived';
export interface RecordsOut { module_id: string; view: RecordsView; records: FlowRecord[] }
export interface EmitInput {
  module_id: string;
  kind: string;
  title: string;
  summary?: string;
  link?: string | null;
  data?: Record<string, unknown>;
  inputs?: string[];
  request_key: string;
}
export interface EmitOut { record: FlowRecord; created: boolean; consumers: string[] }

export function getFlowGraph(): Promise<GraphOut> {
  return request('GET', '/api/flow');
}
/** Takes a link off the map or puts one on; answers the map after. */
/** Keeps how a person arranged the map (`PUT /api/flow/canvas`). */
export function saveFlowCanvas(canvas: Record<string, unknown>): Promise<void> {
  return request('PUT', '/api/flow/canvas', { body: { canvas } });
}
export function wireFlow(input: WireInput): Promise<GraphOut> {
  return request('POST', '/api/flow/wires', { body: input });
}
/** Keeps a view of the map, changes one or takes it away (`flow.view_save`). */
export function saveFlowView(input: { name: string; new_name?: string; module_ids?: string[]; remove?: boolean }): Promise<GraphOut> {
  return request('POST', '/api/flow/views', { body: input });
}
/** Opens a topic, with a type there is or fields of its own (`flow.topic_save`). */
export function saveFlowTopic(input: { topic: string; type?: string; label?: string; description?: string; fields?: FormatField[] }): Promise<GraphOut> {
  return request('POST', '/api/flow/topics', { body: input });
}
/** Adds an input or output to a module, or takes an added one off (`flow.port_set`). */
export function setFlowPort(input: { module_id: string; topic: string; side: 'input' | 'output'; connected: boolean; waiting?: boolean }): Promise<GraphOut> {
  return request('POST', '/api/flow/ports', { body: input });
}
/** Opens a service, changes its words, or takes it away (`flow.service_save`). */
export function saveService(input: { service: string; label?: string; description?: string; request?: string; response?: string; long?: boolean; timeout_s?: number; remove?: boolean }): Promise<FlowService | null> {
  return request('POST', '/api/flow/services', { body: input });
}
/** Who answers a service from now on, or nobody (`flow.service_provide`). */
export function setServiceProvider(input: { service: string; provider: string; tool?: string; connected: boolean }): Promise<FlowService> {
  return request('POST', '/api/flow/services/provider', { body: input });
}
/** Asks a service, whoever answers it; the call comes back open and its end is read among the jobs. */
export function askService(input: { service: string; request: Record<string, unknown>; request_key: string }): Promise<FlowJob> {
  return request('POST', '/api/flow/calls', { body: { ...input, wait_s: 0 } });
}
/** The newest jobs, or only those still going on. */
export function getFlowJobs(q: { open?: boolean; limit?: number } = {}): Promise<{ jobs: FlowJob[] }> {
  return request('GET', '/api/flow/jobs', { query: { limit: q.limit ?? 30, ...(q.open ? { open: true } : {}) } });
}
export function cancelFlowJob(job: Pick<FlowJob, 'id' | 'source'>): Promise<{ jobs: FlowJob[] }> {
  return request('POST', '/api/flow/jobs/cancel', { body: { id: job.id, source: job.source } });
}
export interface LiveTopic {
  topic: string;
  /** `written`: in 7 days; null when what it gives here is not counted. */
  writers: { module_id: string; written: number | null }[];
  listeners: { module_id: string; waiting: number }[];
  last_at: string | null; last_hour: number; last_days: number; waiting: number;
}
export interface LiveEvent {
  at: string; happened: 'written' | 'given' | 'used' | 'skipped'; topic: string; record_id: string; title: string; link: string | null;
  /** Who wrote it, was given it, used it or left it aside. */
  module_id: string; from: string | null; note: string;
}
/** The flow as it runs now (`flow.live`). */
export interface FlowLive {
  at: string; topics: LiveTopic[]; events: LiveEvent[];
  /** In the last hour, the last one first; `module_id` null: calls that were for no module. */
  agents: { agent: string; name: string; module_id: string | null; calls: number; last_at: string }[];
  jobs: FlowJob[];
}
export function getFlowLive(q: { topic: string | null; module: string | null }): Promise<FlowLive> {
  return request('GET', '/api/flow/live', { query: { limit: 60, ...(q.topic ? { topic: q.topic } : {}), ...(q.module ? { module_id: q.module } : {}) } });
}
/** The pieces in `modules` now, or the one `record` belongs to. */
export function getFlowPieces(q: { modules: string[] } | { record: string }): Promise<{ pieces: FlowPiece[] }> {
  return request('GET', '/api/flow/pieces', { query: 'record' in q ? { record_id: q.record } : { module_ids: q.modules.join(',') } });
}
export function getFlowRecords(moduleId: string, view: RecordsView, limit = 50): Promise<RecordsOut> {
  return request('GET', `/api/flow/modules/${seg(moduleId)}/records`, { query: { view, limit } });
}
export function emitFlowRecord(input: EmitInput): Promise<EmitOut> {
  return request('POST', '/api/flow/records', { body: input });
}
/** Puts a record into a module's inbox by hand, with no module behind it (`flow.give`). */
export function giveFlowRecord(input: EmitInput): Promise<EmitOut> {
  return request('POST', '/api/flow/inbox', { body: input });
}
/** The producer of a record given by hand is `given-<module>` (`flow::given_to`). */
export const isGiven = (producer: string) => producer.startsWith('given-');
export function ackFlowRecords(moduleId: string, recordIds: string[], outcome: 'used' | 'skipped', note = ''): Promise<{ marked: number; already: number }> {
  return request('POST', '/api/flow/receipts', { body: { module_id: moduleId, record_ids: recordIds, outcome, note } });
}
/** `POST /api/flow/runners`: sets (or turns off) what Jeeta sends a connected MCP tool; a person only. */
export function setFlowRunner(input: RunnerInput): Promise<RunnerOut> {
  return request('POST', '/api/flow/runners', { body: input });
}

/** Who sits in a module's worker place: an agent (`agent:<key id>`) or a source (`src:<capability id>`). */
export interface SeatHolder { id: string; name: string; kind: 'agent' | 'source' }
/** A module's seat for a person: the very contract an agent sitting there reads (`jeeta_agent_seat`). */
export interface ModuleSeat {
  module: { id: string; name: string; description: string; brief: string };
  sources: { capability_id: string; name: string; kind_key: string; status: string; callable: boolean }[];
  inputs: FlowInput[];
  outputs: { kind: string; to: string[] }[];
  steps: string[];
  tools: string[];
  work: { kind: string; priority: number }[];
  holders: SeatHolder[];
  shared_tools: string[];
}
export function getModuleSeat(moduleId: string): Promise<ModuleSeat> {
  return request('GET', `/api/flow/modules/${seg(moduleId)}/seat`);
}
