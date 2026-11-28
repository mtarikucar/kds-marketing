import { request, seg } from './client';
import type { Sibling, WaitFacts } from './postsPage';
import type { Rfc3339, Uuid } from './types';

// The content production studio (design 2026-11-29 "İçerik üretim stüdyosu", §3, §4, §8–§11):
// every server shape the panel's studio relies on, in one file, to be held against the server's
// DTOs (`jt_app::usecases::content::studio`, routes in `jt_panel_http::routes::content`) line by
// line. The server PRs (§15.1, PR 2 and PR 4) were written in parallel from the same spec, so where
// the spec names a field only in prose the shape here is this panel's reading of it; each such
// place says "assumed". As in `postsPage.ts`: every `Option` is serialised as `null`, every `Vec`
// as an array, sum types are internally tagged where the spec tags them.

// ---------------------------------------------------------------------------------------------
// Words of the document (§1.4, §2.4, §2.5)
// ---------------------------------------------------------------------------------------------

/** `Aspect` (§2.4): the four output frames, keyed as the routes key them. */
export type Aspect = '9x16' | '16x9' | '1x1' | '4x5';
export const ASPECTS: readonly Aspect[] = ['9x16', '16x9', '1x1', '4x5'];
/** Width ÷ height of each aspect. */
export const ASPECT_RATIO: Record<Aspect, number> = { '9x16': 9 / 16, '16x9': 16 / 9, '1x1': 1, '4x5': 4 / 5 };

/** `StudioKind` (§2.4); the graph says `undecided` before step 3 (D45). */
export type StudioKind = 'video' | 'photo';
export type GraphKind = StudioKind | 'undecided';

/** `AreaStudio.mode` (§7.5): `Otomatik` / `Ben yöneteyim`. */
export type StudioMode = 'auto' | 'guided';

/**
 * `NodeKey` (§3.1). `undecided` is the `?` node of a production whose kind is not known yet
 * (§2.4: "drawn as `source → idea → ?`"); the spec gives it no id, so its id and key are assumed
 * to be `undecided`.
 */
export type NodeKey =
  | 'source'
  | 'idea'
  | 'script'
  | 'material'
  | 'edit'
  | 'voice'
  | 'cover'
  | 'image'
  | 'text'
  | 'versions'
  | 'publish'
  | 'model'
  | 'undecided';

/** `NodeStatus` (§3.2), snake case on the wire. */
export type NodeStatus =
  | 'done_agent'
  | 'done_person'
  | 'person_turn'
  | 'agent_working'
  | 'waiting'
  | 'stale'
  | 'blocked'
  | 'skipped';
export const NODE_STATUSES: readonly NodeStatus[] = [
  'done_agent', 'done_person', 'person_turn', 'agent_working', 'waiting', 'stale', 'blocked', 'skipped',
];

/** `why.code` of a `waiting` node (§3.5), in the spec's order. */
export const WAITING_CODES = [
  'previous',
  'kind_undecided',
  'starts_at',
  'agent_now',
  'agent_settle',
  'agent_next',
  'agent_late',
  'awaits_person_elsewhere',
] as const;
/** `why.code` of a `blocked` node (§3.2 rule 1); most are the post row's own wait codes. */
export const BLOCKED_CODES = [
  'delivery_held',
  'no_agent',
  'files_permission',
  'files_quality',
  'no_account_for_aspect',
  'no_account',
  'account_unavailable',
  'account_paused',
  'media',
  'material_removed',
  'failed',
  'braked',
] as const;
/** `why.code` of a `person_turn` node (§3.2 rule 2). */
export const PERSON_CODES = ['step_approval', 'edit_conflict', 'capture', 'approval', 'posting_screen', 'pick_time'] as const;
/**
 * `why.code` of a `stale` node (§3.4). The spec names none: `upstream_changed` (an upstream
 * fingerprint differs from the basis, `facts.node` the first such node) and `render_stale` (a
 * render whose fingerprint is not the aspect's current one) are assumed.
 */
export const STALE_CODES = ['upstream_changed', 'render_stale'] as const;
export type WhyCode =
  | (typeof WAITING_CODES)[number]
  | (typeof BLOCKED_CODES)[number]
  | (typeof PERSON_CODES)[number]
  | (typeof STALE_CODES)[number];

/**
 * `Why.facts` (§3.1): the post wait facts where the code is a post wait's, plus `node` (the node
 * a `previous`, `awaits_person_elsewhere` or `upstream_changed` reason names) and `aspect`
 * (`no_account_for_aspect`). Assumed beyond the spec's `{code, facts, until}`.
 */
export interface WhyFacts extends WaitFacts {
  aspect?: Aspect | null;
}

/** `Why` (§3.1): for waiting, blocked, person_turn and stale nodes. `until` from `agents.wakes` and the area's own times. */
export interface Why {
  code: WhyCode | (string & {});
  facts: WhyFacts;
  until: Rfc3339 | null;
}

/** `Who` (§3.1): who made a node's current output. */
export interface Who {
  kind: 'agent' | 'person' | 'system';
  name: string;
}

/**
 * `Money` (§3.1, §8.3): a declared cost in minor units of `currency` (ISO 4217); `estimated` when
 * any cost in the sum was declared `estimated` (the panel says `yaklaşık`). Assumed field name.
 */
export interface Money {
  amount_minor: number;
  currency: string;
  estimated: boolean;
}

/** `NodeCounts` (§3.1). */
export interface NodeCounts {
  items: number | null;
  candidates: number | null;
  duration_ms: number | null;
  sources: number | null;
}

/**
 * `NodeActions` (§3.6): only what this viewer may do now, each with the precondition it carries.
 * The post row's actions of a `publish:{row_id}` node come with its row (`content.post_get`).
 * Field shapes beyond the spec's table are assumed: `upload` names the files target the panel
 * hands to `content.files_add` (§7.4); `edit_text` lists the steps the person may edit (their
 * report times come with the node's read); `model` carries the area revision `studio_set` needs.
 */
export interface NodeActions {
  ask?: { package_revision: number | null } | null;
  upload?: { project_id: Uuid; node_id: string } | null;
  approve?: { fingerprint: string } | null;
  edit_text?: { steps: number[] } | null;
  commands?: { edit_id: Uuid; expected_revision: number } | null;
  model?: { expected_revision: number } | null;
}

/** A postable account a `publish:{aspect}` node lists before the first package (§3.3). Assumed field. */
export interface PublishAccount {
  capability_id: Uuid;
  kind: string;
  name: string;
  requires_human_approval: boolean;
}

/** `StudioNode` (§3.1). */
export interface StudioNode {
  /** §2.5: `source`, `edit`, `versions:9x16`, `publish:slot:{uuid}`, `model:edit:text`, … */
  id: string;
  key: NodeKey;
  aspect: Aspect | null;
  /** The logical grid (§11.3): the panel only places. */
  column: number;
  /** Half-steps: 0 the main line, ±1 … the branches; a model sub-node its stage's lane + 2. */
  lane: number;
  status: NodeStatus;
  why: Why | null;
  by: Who[];
  locked: boolean;
  approved: { by_name: string; at: Rfc3339 } | null;
  /** Its one-line output (a step's output, a run's summary, a model's label), the maker's words. */
  line: string | null;
  counts: NodeCounts | null;
  cost: Money[];
  actions: NodeActions;
  /** Publish nodes after delivery: the post row the existing panel opens. */
  row_id: string | null;
  /** `publish:{aspect}` before a package: the accounts that publish a format of the aspect (assumed). */
  accounts?: PublishAccount[];
}

/**
 * What a hand change or a request takes back on a delivered production (§7.7, §11.4: "the
 * consequence line of design 2026-11-19 §2.7.1"): the current package's unsent posts and whether
 * some are published. `null` before delivery. Assumed field.
 */
export interface Consequence {
  unsent: Sibling[];
  published: number;
}

/**
 * `content.studio_graph` (§10.1), `GET /api/content/areas/{project_id}/studio`. The graph's own
 * fields beyond `nodes` and `legacy` (§2.3) are the header's (§11.2) and assumed: the area's title
 * and revision (what `studio_set` names), kind, mode, aspects, whether it is delivered or archived,
 * the production's total (§8.3), whether this viewer may change the header (`actions.set`) and
 * whether previews are signed for it (`materials.work`). Edges are not sent: the panel draws them
 * from the node keys (§11.3, `layout.ts`).
 */
export interface StudioGraph {
  project_id: Uuid;
  title: string;
  revision: number;
  kind: GraphKind;
  mode: StudioMode;
  aspects: Aspect[];
  legacy: boolean;
  delivered: boolean;
  archived: boolean;
  nodes: StudioNode[];
  total: Money[];
  consequence: Consequence | null;
  actions: { set: boolean };
  previews: boolean;
}

// ---------------------------------------------------------------------------------------------
// The edit document as the node panel reads it (§4.2, §4.3)
// ---------------------------------------------------------------------------------------------

/** `Crop` (§4.2): permille of the source frame, `w` and `h` at least 50. */
export interface Crop {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** An override's field (§4.3); every override is a lock. */
export type LockField =
  | 'in_ms'
  | 'out_ms'
  | 'after'
  | 'removed'
  | 'material'
  | 'pick'
  | `frame.${Aspect}`
  | 'text'
  | 'cover'
  | 'insert';

/** An override's target (§4.3: `{item}`, `{cue}`, `{overlay}`, `{voice}`, `{cover}`; the last two assumed as `true`). */
export type EditTarget = { item: string } | { cue: string } | { overlay: string } | { voice: true } | { cover: true };

/**
 * `Candidate` (§4.2, §6.1): a photo item's candidate. `model` is the label of the model its run
 * declared (`Ajan · {model}`), resolved by the server from `run_id` (assumed).
 */
export interface Candidate {
  id: string;
  material_id: Uuid;
  kind: 'original' | 'corrected' | 'generated' | 'person';
  model: string | null;
}

/**
 * An item of the merged view (§4.3). Removed items stay in the list, marked, so the clip list can
 * offer `Geri al` (the merged view itself drops them; assumed: the read keeps them at their
 * place). `locked` lists the fields the person holds.
 */
export interface EditItem {
  id: string;
  material_id: Uuid | null;
  in_ms: number;
  out_ms: number;
  label: string;
  frames: Partial<Record<Aspect, Crop>>;
  candidates: Candidate[];
  pick: string | null;
  removed: boolean;
  locked: LockField[];
}

export interface EditCue {
  id: string;
  start_ms: number;
  end_ms: number;
  text: string;
  locked: boolean;
}

export interface EditOverlay extends EditCue {
  place: 'top' | 'center' | 'bottom';
  /** Empty: every aspect. */
  aspects: Aspect[];
}

/** `CoverRef` (§4.2): a frame of an item, or a still. */
export type CoverRef = { item: string; at_ms: number } | { material_id: Uuid };

/** An open proposal on a locked field (§4.5). `reason` is the agent's own words. */
export interface EditProposal {
  id: string;
  target: EditTarget;
  field: LockField;
  value: unknown;
  reason: string;
  at: Rfc3339;
}

/** An override whose target is gone (§4.4); `snapshot` is the target as the person last saw it. */
export interface EditConflict {
  id: string;
  target: EditTarget;
  field: LockField;
  snapshot: { label?: string; text?: string } & Record<string, unknown>;
  at: Rfc3339;
}

/** A render (§5.1): `fresh` while its fingerprint is the aspect's current one (§5.3). */
export interface RenderView {
  material_id: Uuid;
  edit_revision: number;
  fresh: boolean;
  by: 'agent' | 'person';
}

/** The edit document's merged view, with the person's locks, proposals, conflicts and renders. */
export interface EditView {
  edit_id: Uuid;
  revision: number;
  base_number: number;
  aspects: Aspect[];
  items: EditItem[];
  captions: EditCue[];
  overlays: EditOverlay[];
  voice: { text: string; locked: boolean } | null;
  music: { label: string; start_ms: number; end_ms: number | null; source: 'library' | 'generated' | 'none' } | null;
  cover: (CoverRef & { locked: boolean }) | null;
  /** The merged duration (video), live items only. */
  duration_ms: number;
  proposals: EditProposal[];
  conflicts: EditConflict[];
  /** `"9x16"` (cut) | `"9x16:{item}"` (still) | `"cover:9x16"`. */
  renders: Record<string, RenderView>;
}

// ---------------------------------------------------------------------------------------------
// The node's read (§11.4)
// ---------------------------------------------------------------------------------------------

/**
 * A file the node panel can show (sources, candidates, renders, the area's materials), with its
 * signed `preview` address (§5.6: Range, 60 minutes; a source's proxy when it has one, §5.5),
 * `null` without `materials.work`; its head facts from the document's cache (§5.4).
 */
export interface MediaRef {
  material_id: Uuid;
  mime: string;
  /** The material's title, for the replace picker's names. */
  title: string | null;
  url: string | null;
  width: number | null;
  height: number | null;
  duration_ms: number | null;
  ai_generated: boolean;
  by: 'agent' | 'person';
}

/** A step of the node's span in the current attempt (§7.3); `at` is what `step_edit` names as `expected_at`. */
export interface NodeStep {
  step: number;
  at: Rfc3339 | null;
  note: string;
  output: string | null;
  /** Steps 7, 8, 12 only. */
  text: string | null;
  edited: { by_name: string; at: Rfc3339 } | null;
  proposal: { output: string | null; text: string | null; at: Rfc3339 } | null;
}

/** A standing or answered request reaching the node (§7.2 `RedoRequest.items`). */
export interface NodeRequest {
  id: string;
  kind: 'note' | 'edited';
  note: string | null;
  by_name: string;
  at: Rfc3339;
  answered_at: Rfc3339 | null;
}

/** History codes (§8.2); the panel words each from its facts (no server prose but the maker's). */
export const HISTORY_CODES = ['step_report', 'step_edit', 'run', 'plan', 'edit', 'request', 'approval', 'file', 'proposal', 'conflict'] as const;
export type HistoryCode = (typeof HISTORY_CODES)[number];

/** The edit commands a history `edit` item names (§4.6). */
export type EditOp =
  | 'trim'
  | 'move'
  | 'remove'
  | 'restore'
  | 'replace'
  | 'caption_edit'
  | 'frame_set'
  | 'cover_set'
  | 'lock'
  | 'unlock'
  | 'propose'
  | 'proposal_accept'
  | 'proposal_dismiss'
  | 'conflict_keep'
  | 'conflict_drop';
export const EDIT_OPS: readonly EditOp[] = [
  'trim', 'move', 'remove', 'restore', 'replace', 'caption_edit', 'frame_set', 'cover_set', 'lock', 'unlock',
  'propose', 'proposal_accept', 'proposal_dismiss', 'conflict_keep', 'conflict_drop',
];

/**
 * `facts` of a history item, by code (assumed): `step_report` {step, note, output}; `step_edit`
 * {step}; `run` {summary, status, tool, deviation}; `plan` {base_number, duration_ms}; `edit` {op,
 * index (1-based), aspect, kind}; `request` {request, note, answered}; `file` {count}; `proposal`
 * {reason, state}; `conflict` {label, state}.
 */
export interface HistoryFacts {
  /** A `request` item's kind: the person's note, or the request a hand change stood (§7.7). */
  request?: 'note' | 'edited';
  step?: number;
  note?: string | null;
  output?: string | null;
  summary?: string | null;
  status?: 'running' | 'done' | 'failed' | 'skipped';
  tool?: string | null;
  deviation?: boolean;
  base_number?: number;
  duration_ms?: number | null;
  op?: EditOp;
  index?: number | null;
  aspect?: Aspect | null;
  kind?: StudioKind;
  answered?: boolean;
  count?: number;
  reason?: string | null;
  state?: 'open' | 'accepted' | 'dismissed' | 'superseded' | 'kept' | 'dropped';
  label?: string | null;
}

/** One line of "Nasıl üretildi" (§8.2): `{at, who, code, facts, model?, cost?}`. */
export interface HistoryItem {
  at: Rfc3339;
  who: Who;
  code: HistoryCode | (string & {});
  facts: HistoryFacts;
  model: string | null;
  cost: Money | null;
}

/** The effective model of a job kind (§9.5). */
export interface EffectiveModel {
  model_id: Uuid;
  key: string;
  label: string;
  by: 'production' | 'workspace';
  unavailable: boolean;
}

/** A `model:{node}:{job_kind}` sub-node's panel (§9.6); assumed shape. */
export interface ModelNodeOut {
  job_kind: JobKind;
  /** The stage node it hangs under. */
  stage: string;
  /** The model the node's runs used in the current attempt; `deviation` when not the effective one. */
  used: { key: string; label: string; provider: string | null; deviation: boolean } | null;
  choice: EffectiveModel | null;
  /** `AreaStudio.models[job_kind]`: the production's own choice, `null` for the workspace's. */
  production: Uuid | null;
}

/**
 * `content.studio_node` (§10.1), `GET /api/content/areas/{project_id}/studio/nodes/{node_id}`:
 * the side panel's read (§11.4). Assumed shape: the node, its steps, the edit document (document
 * nodes and `versions:*`), its files, the history with the production's total, the standing
 * requests, the model panel, and when the signed addresses lapse.
 */
export interface StudioNodeOut {
  node: StudioNode;
  steps: NodeStep[];
  edit: EditView | null;
  /** Every file this read can show, by material id. */
  media: Record<Uuid, MediaRef>;
  /** The node's own files (`source`: the sources, `material`: the area's materials), in order. */
  files: Uuid[];
  /** The area's materials a clip may be replaced with (`Değiştir`, §11.5). */
  choices: Uuid[];
  history: HistoryItem[];
  /** The production's total over every attempt (§8.3). */
  total: Money[];
  requests: NodeRequest[];
  model: ModelNodeOut | null;
  /** When the signed addresses of `media` lapse (§5.6.4); the panel reads again 5 minutes before. */
  preview_expires_at: Rfc3339 | null;
}

// ---------------------------------------------------------------------------------------------
// Models (§9)
// ---------------------------------------------------------------------------------------------

/** `JobKind` (§9.1), a closed list. */
export type JobKind = 'text' | 'transcription' | 'video_gen' | 'image_gen' | 'image_edit' | 'voice' | 'music';
export const JOB_KINDS: readonly JobKind[] = ['text', 'transcription', 'video_gen', 'image_gen', 'image_edit', 'voice', 'music'];

export type PriceUnit = 'second' | 'image' | 'request' | 'minute' | '1k_chars' | '1m_tokens';

/** `studio_models` row as listed (§9.2); `unavailable` when its key is revoked. */
export interface DeclaredModel {
  id: Uuid;
  key: string;
  label: string;
  provider: string;
  kinds: JobKind[];
  price: { amount_minor: number; currency: string; unit: PriceUnit } | null;
  note: string;
  status: 'live' | 'retired';
  unavailable: boolean;
  declared_at: Rfc3339;
  updated_at: Rfc3339;
}

/** `content.models_list` (§10.2): `{kinds, declared, defaults, revision}`. */
export interface ModelsOut {
  kinds: JobKind[];
  declared: DeclaredModel[];
  defaults: Partial<Record<JobKind, Uuid | null>>;
  revision: number;
}

// ---------------------------------------------------------------------------------------------
// The edit commands (§4.6, §4.7)
// ---------------------------------------------------------------------------------------------

/**
 * One command of `content.edit_command`. A person's command names `expect`: the merged value it
 * saw for each field it changes (§4.7), so a call on an older revision applies when they still
 * hold. The shape of `expect` (an object of the changed fields' seen values) is assumed.
 */
export type EditCommand =
  | { op: 'trim'; item: string; in_ms?: number; out_ms?: number; expect: { in_ms?: number; out_ms?: number } }
  | { op: 'move'; item: string; after: string | null; expect: { after: string | null } }
  | { op: 'remove'; item: string; expect: { removed: false } }
  | { op: 'restore'; item: string; expect: { removed: true } }
  | { op: 'replace'; item: string; material_id: Uuid; in_ms?: number; out_ms?: number; expect: { material: { material_id: Uuid | null; in_ms: number; out_ms: number } } }
  | { op: 'replace'; item: string; candidate: string; expect: { pick: string | null } }
  | { op: 'caption_edit'; cue: string; text: string; expect: { text: string } }
  | { op: 'caption_edit'; overlay: string; text: string; expect: { text: string } }
  | { op: 'caption_edit'; voice: true; text: string; expect: { text: string } }
  | { op: 'frame_set'; item: string; aspect: Aspect; crop: Crop; expect: { crop: Crop | null } }
  | { op: 'cover_set'; cover: CoverRef; expect: { cover: CoverRef | null } }
  | { op: 'lock' | 'unlock'; target: EditTarget; field: LockField }
  | { op: 'proposal_accept' | 'proposal_dismiss'; proposal: string }
  | { op: 'conflict_keep' | 'conflict_drop'; override: string };

/** `content.edit_command`'s answer (§10.2 `{edit, applied, stale_aspects}`). */
export interface EditCommandOut {
  edit: { edit_id: Uuid; revision: number; base_number: number };
  applied: number;
  stale_aspects: Aspect[];
}

// ---------------------------------------------------------------------------------------------
// Calls (§10.1)
// ---------------------------------------------------------------------------------------------

const areas = '/api/content/areas';

/** `content.studio_graph`. */
export const studioGraph = (projectId: Uuid) => request<StudioGraph>('GET', `${areas}/${seg(projectId)}/studio`);

/** `content.studio_node`. */
export const studioNode = (projectId: Uuid, nodeId: string) =>
  request<StudioNodeOut>('GET', `${areas}/${seg(projectId)}/studio/nodes/${seg(nodeId)}`);

/** `content.studio_set`'s body (§10.1): kind and aspects go to the area's hints, the rest to its studio. */
export interface StudioSetBody {
  expected_revision: number;
  mode?: StudioMode;
  kind?: StudioKind;
  aspects?: Aspect[];
  models?: Partial<Record<JobKind, Uuid | null>>;
}
/** `content.studio_set`: the answer's area revision is all the panel reads (assumed `{revision}`). */
export const studioSet = (projectId: Uuid, body: StudioSetBody) =>
  request<{ revision: number }>('PUT', `${areas}/${seg(projectId)}/studio`, { body });

/** `content.step_edit` (§7.3); `expected_at` is the report time the person saw (absent: not reported). */
export interface StepEditBody {
  expected_at?: Rfc3339;
  output?: string;
  text?: string;
  proposal?: 'accept' | 'dismiss';
  unlock?: boolean;
}
export const stepEdit = (projectId: Uuid, step: number, body: StepEditBody) =>
  request<unknown>('PUT', `${areas}/${seg(projectId)}/steps/${step}`, { body });

/** `content.step_approve` (§7.6): the fingerprint the person saw. */
export const stepApprove = (projectId: Uuid, nodeId: string, fingerprint: string) =>
  request<unknown>('POST', `${areas}/${seg(projectId)}/studio/nodes/${seg(nodeId)}/approve`, { body: { fingerprint } });

/** `content.edit_command` (§4.6): 1–20 commands, one revision. */
export const editCommand = (editId: Uuid, body: { expected_revision: number; request_key: string; commands: EditCommand[] }) =>
  request<EditCommandOut>('POST', `/api/content/edits/${seg(editId)}/commands`, { body });

/** `content.models_list` (§9). */
export const modelsList = () => request<ModelsOut>('GET', '/api/content/models');

/** `content.models_default_set` (§9.3): owner or manager in person. */
export const modelsDefaultSet = (body: { expected_revision: number; defaults: Partial<Record<JobKind, Uuid | null>> }) =>
  request<ModelsOut>('PUT', '/api/content/models/defaults', { body });

/**
 * `studio.file_stream` (§5.6.5), `POST /api/studio/files/stream`: the file's raw bytes as the body,
 * its type as `Content-Type`, `X-Jeeta-Filename` and `X-Jeeta-Request-Key`; answers as
 * `studio.file_upload` does (`{id}`).
 */
export const fileStream = (file: Blob, filename: string, requestKey: string) =>
  request<{ id: Uuid }>('POST', '/api/studio/files/stream', {
    raw: {
      body: file,
      type: file.type,
      headers: { 'X-Jeeta-Filename': encodeURIComponent(filename || 'dosya'), 'X-Jeeta-Request-Key': requestKey },
    },
  });

// ---------------------------------------------------------------------------------------------
// Helpers on the shapes
// ---------------------------------------------------------------------------------------------

/** The stage node a `model:{node}:{job_kind}` id hangs under, and its job kind. */
export function modelParts(id: string): { stage: string; jobKind: JobKind } | null {
  const parts = id.split(':');
  if (parts[0] !== 'model' || parts.length < 3) return null;
  const jobKind = parts[parts.length - 1] as JobKind;
  return JOB_KINDS.includes(jobKind) ? { stage: parts.slice(1, -1).join(':'), jobKind } : null;
}

/** Whether a node is one the agent's work completes and it is waiting on the person (a guided gate). */
export const isGate = (node: StudioNode) => node.status === 'person_turn' && node.why?.code === 'step_approval';

/** The items of the merged view that play (not removed). */
export const liveItems = (edit: Pick<EditView, 'items'>) => edit.items.filter((i) => !i.removed);
