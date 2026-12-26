import { request, seg } from './client';
import type { RowStatus, WaitFacts } from './postsPage';
import type { Rfc3339, Uuid } from './types';

// The content production studio (design 2026-11-29 "İçerik üretim stüdyosu", §3, §4, §8–§11,
// §10.7): every server shape the panel's studio relies on, in one file, held against the server's
// DTOs line by line. The reads are `jt_app::usecases::content::studio::graph` (`StudioGraph`,
// `StudioNode`, `StudioNodeOut`, `NodeEdit`), the writes `…::studio::person` (`studio_set`,
// `step_edit`, `step_approve`, `models_default_set`) and `…::studio::edit` (`edit_command`), the
// document's own words `jt_studio::edit` (`Target`, `Field`, `Command`, `Crop`, `CoverRef`), the
// routes `jt_panel_http::routes::{mod, content}`. Every `Option` is serialised as `null`, every
// `Vec` as an array; the one field the server leaves out when empty is a node's `accounts`.

// ---------------------------------------------------------------------------------------------
// Words of the document (§1.4, §2.4, §2.5): `jt_studio::edit::{Aspect, StudioKind, StudioMode}`
// ---------------------------------------------------------------------------------------------

/** `Aspect` (§2.4): the four output frames, keyed as the routes key them. */
export type Aspect = '9x16' | '16x9' | '1x1' | '4x5';
export const ASPECTS: readonly Aspect[] = ['9x16', '16x9', '1x1', '4x5'];
/** Width ÷ height of each aspect. */
export const ASPECT_RATIO: Record<Aspect, number> = { '9x16': 9 / 16, '16x9': 16 / 9, '1x1': 1, '4x5': 4 / 5 };

/** `StudioKind` (§2.4); the graph's `KindOut` adds `undecided` before step 3 (D45). */
export type StudioKind = 'video' | 'photo';
export type GraphKind = StudioKind | 'undecided';

/** `StudioMode` (§7.5): `Otomatik` / `Ben yöneteyim`. */
export type StudioMode = 'auto' | 'guided';

/** `StudioNode.key` (§3.1): `NodeKey`, and the undecided production's `?` node (`undecided`). */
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

/** `why.code` of a `waiting` node (§3.5, §10.7). */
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
  // A node whose file is still being analysed (`{material_ids}`): the agent's to finish.
  'files_analysing',
  'no_account_for_aspect',
  'no_account',
  'account_unavailable',
  'account_paused',
  'media',
  'material_removed',
  'failed',
  'braked',
] as const;
/** `why.code` of a `person_turn` node (§3.2 rule 2), and a delivered post's other row waits. */
export const PERSON_CODES = ['step_approval', 'edit_conflict', 'capture', 'approval', 'posting_screen', 'pick_time', 'tiktok_draft'] as const;
/** `why.code` of a `stale` node (§3.4, §10.7): `upstream_changed {node}`, `render_stale {aspect}`. */
export const STALE_CODES = ['upstream_changed', 'render_stale'] as const;
export type WhyCode =
  | (typeof WAITING_CODES)[number]
  | (typeof BLOCKED_CODES)[number]
  | (typeof PERSON_CODES)[number]
  | (typeof STALE_CODES)[number];

/**
 * `Why.facts` (a JSON object per code, §10.7): the post wait facts where the code is a row's wait
 * (`capture {request, request_id}`, `files_permission`…), and `node` (`previous`, which may be
 * `null`; `awaits_person_elsewhere`, `upstream_changed`, `step_approval`), `aspect`
 * (`no_account_for_aspect`, `render_stale`), `edit_id` and `count` (`edit_conflict`).
 */
export interface WhyFacts extends WaitFacts {
  aspect?: Aspect | null;
  edit_id?: Uuid;
  count?: number;
}

/** `graph::Why` (§3.1): for waiting, blocked, person_turn and stale nodes. */
export interface Why {
  code: WhyCode | (string & {});
  facts: WhyFacts;
  until: Rfc3339 | null;
}

/** `graph::Who` (`name` empty when the workspace knows none). */
export interface Who {
  kind: 'agent' | 'person' | 'system';
  name: string;
  /** This person is the signed-in viewer: said as "you", never guessed from a name. */
  you: boolean;
}

/** `graph::Money` (§8.3): minor units of `currency`; `estimated` when any part was. */
export interface Money {
  amount_minor: number;
  currency: string;
  estimated: boolean;
}

/** `graph::NodeCounts`. */
export interface NodeCounts {
  items: number | null;
  candidates: number | null;
  duration_ms: number | null;
  sources: number | null;
}

/**
 * `graph::NodeActions` (§3.6, §10.7): only what this viewer may do now, each with the
 * precondition its write needs; every field is `null` when not offered. `ask` comes on every
 * node (the panel offers it on stages and branches only, §3.6); `approve` whenever the node waits
 * for the person (locked or not) and on a complete node of the agent's not approved yet, never on
 * `source` or a skipped node; `upload` (`UploadRef`, the node target of `content.files_add`)
 * on `source` and `material`, and on `image`, `cover` and `versions:{aspect}` once there is a
 * document; `commands` only once a document exists.
 */
export interface NodeActions {
  ask?: { package_revision: number | null } | null;
  upload?: UploadRef | null;
  approve?: { fingerprint: string } | null;
  edit_text?: { steps: number[] } | null;
  commands?: { edit_id: Uuid; expected_revision: number } | null;
  model?: { expected_revision: number } | null;
}

/** `graph::UploadRef`: the node a person's own file goes to (`content.files_add`, §7.4). */
export interface UploadRef {
  project_id: Uuid;
  node_id: string;
}

/** `graph::PublishAccount` (§3.3). */
export interface PublishAccount {
  capability_id: Uuid;
  kind: string;
  name: string;
  requires_human_approval: boolean;
}

/** `graph::StudioNode` (§3.1). */
export interface StudioNode {
  /** §2.5: `source`, `versions:9x16`, `publish:9x16`, `publish:slot:{uuid}`, `model:edit:text`, `undecided`. */
  id: string;
  key: NodeKey;
  aspect: Aspect | null;
  column: number;
  /** 0 the main line; the branches spread around 0; a model its stage's lane + 2 (+1 per further kind). */
  lane: number;
  status: NodeStatus;
  why: Why | null;
  by: Who[];
  locked: boolean;
  approved: { by_name: string; at: Rfc3339 } | null;
  line: string | null;
  counts: NodeCounts | null;
  cost: Money[];
  actions: NodeActions;
  row_id: string | null;
  /** Present on `publish:{aspect}` before delivery only. */
  accounts?: PublishAccount[];
}

/** `graph::SiblingOut`: a post of the current package as Paylaşımlar's siblings say it. */
export interface ConsequencePost {
  row_id: string;
  channel: { capability_id: Uuid; kind: string; name: string; label: string } | null;
  publish_at: Rfc3339 | null;
  status: RowStatus;
}

/** `graph::Consequence` (§7.7, §11.4): `null` before delivery. */
export interface Consequence {
  unsent: ConsequencePost[];
  published: number;
}

/** `graph::StudioGraph`: `GET /api/content/areas/{project_id}/studio`. */
export interface StudioGraph {
  project_id: Uuid;
  title: string;
  /** The area's revision: what `studio_set` names. */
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
  /** `set`: a person with `content.manage` on an area not archived. */
  actions: { set: boolean };
  /** Previews are signed for this viewer (`materials.work`). */
  previews: boolean;
}

// ---------------------------------------------------------------------------------------------
// The edit document as the node panel reads it (§4.2, §4.3): `graph::NodeEdit`
// ---------------------------------------------------------------------------------------------

/** `jt_studio::edit::Crop`: permille of the source frame, `w` and `h` at least 50. */
export interface Crop {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** `jt_studio::edit::Field`, by its key; every override is a lock. */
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

/** `jt_studio::edit::Target`: `{"kind": "item", "id": "c2"}`, `{"kind": "voice"}`. */
export type EditTarget =
  | { kind: 'item'; id: string }
  | { kind: 'cue'; id: string }
  | { kind: 'overlay'; id: string }
  | { kind: 'voice' }
  | { kind: 'cover' };

/** `graph::CandidateOut` (§6.1): `model` the label of the model its run declared. */
export interface Candidate {
  id: string;
  material_id: Uuid;
  kind: 'original' | 'corrected' | 'generated' | 'person';
  model: string | null;
}

/**
 * `graph::ItemOut`: an item of the merged view, the removed ones after the live item before them
 * in the base, the missing ones (material gone) last; `locked` the fields the person holds.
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
  /** Its material is gone (erased, or no longer the area's): it is not shown. */
  missing: boolean;
  locked: LockField[];
}

/** `graph::CueOut`. */
export interface EditCue {
  id: string;
  start_ms: number;
  end_ms: number;
  text: string;
  locked: boolean;
}

/** `graph::OverlayOut`; `aspects` empty: every format. */
export interface EditOverlay extends EditCue {
  place: 'top' | 'center' | 'bottom';
  aspects: Aspect[];
}

/** `jt_studio::edit::CoverRef` (untagged): a frame of an item, or a still. */
export type CoverRef = { item: string; at_ms: number } | { material_id: Uuid };

/** `jt_studio::edit::Proposal` as stored (§4.5): `reason` is the agent's own words. */
export interface EditProposal {
  id: string;
  target: EditTarget;
  field: LockField;
  value: unknown;
  reason: string;
  by: Uuid;
  at: Rfc3339;
}

/** `jt_studio::edit::ConflictCause` (§4.4): `range` cannot be kept (`not_keepable`). */
export type ConflictCause = 'item' | 'cue' | 'overlay' | 'anchor' | 'range';

/** `graph::ConflictView`: the person's change a re-plan could not place. */
export interface EditConflict {
  id: string;
  target: EditTarget;
  field: LockField;
  snapshot: { label?: string; text?: string } & Record<string, unknown>;
  at: Rfc3339;
  cause: ConflictCause;
}

/** `studio::RenderOut` (§5.3): `fresh` while its fingerprint is the aspect's current one. */
export interface RenderView {
  material_id: Uuid;
  edit_revision: number;
  fresh: boolean;
  by: 'agent' | 'person';
}

/** `graph::NodeEdit`: the merged view flat, with the person's locks on each line. */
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
  duration_ms: number;
  proposals: EditProposal[];
  conflicts: EditConflict[];
  /** `"9x16"` (cut) | `"9x16:{item}"` (still) | `"cover:9x16"`. */
  renders: Record<string, RenderView>;
}

/**
 * `jt_studio::edit::Merged`, as `CONFLICT edit_changed` carries it in `details.merged`: the
 * document as it shows now (live items; the removed apart).
 */
export interface MergedDetails {
  kind: StudioKind;
  aspects: Aspect[];
  items: Array<Pick<EditItem, 'id' | 'material_id' | 'in_ms' | 'out_ms' | 'label'> & { frames?: Partial<Record<Aspect, Crop>>; pick?: string | null }>;
  removed?: Array<Pick<EditItem, 'id'>>;
  captions?: Array<Pick<EditCue, 'id' | 'start_ms' | 'end_ms' | 'text'>>;
  voice?: { text: string } | null;
}

// ---------------------------------------------------------------------------------------------
// The node's read (§11.4): `graph::StudioNodeOut`
// ---------------------------------------------------------------------------------------------

/**
 * `graph::MediaRef`: a file the panel can show with its signed address (`null` without
 * `materials.work`; a source's proxy when it has one), signed for 60 minutes: a `device` address
 * today, the `preview` purpose with byte ranges once PR 3's signing lands (§5.6).
 */
export interface MediaRef {
  material_id: Uuid;
  mime: string;
  title: string | null;
  url: string | null;
  width: number | null;
  height: number | null;
  duration_ms: number | null;
  ai_generated: boolean;
  by: 'agent' | 'person' | 'system';
}

/** `graph::DeliveryOut`: one delivery of the content, by its first version. */
export interface DeliveryOut {
  revision: number;
  delivered_at: Rfc3339;
  text: string;
  material_ids: Uuid[];
}

/** `graph::NodeStep` (§7.3): every step of the node's span, reported or not (`at` `null`). */
export interface NodeStep {
  step: number;
  at: Rfc3339 | null;
  note: string;
  output: string | null;
  text: string | null;
  edited: { by_name: string; at: Rfc3339 } | null;
  proposal: { output: string | null; text: string | null; at: Rfc3339 } | null;
}

/** `graph::NodeRequest` (§7.2). */
export interface NodeRequest {
  id: Uuid;
  kind: 'note' | 'edited';
  note: string | null;
  by_name: string;
  at: Rfc3339;
  answered_at: Rfc3339 | null;
}

/** History codes (§8.2), as `graph::history` writes them. */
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
 * `facts` of a history item, by code (`graph::history`): `step_report {step, note, output}`;
 * `step_edit {step}`; `run` and `file` (a person's upload run) `{summary, status, tool, deviation,
 * count}`; `plan {base_number, duration_ms}`; `edit {op, index (1-based), aspect, kind}`;
 * `request {request, note, answered}`; `approval {current}`; `file {count}` (a source the person
 * added); `proposal {reason, state}` or, for a step, `{step, output, state}`; `conflict {label,
 * state}`.
 */
export interface HistoryFacts {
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
  current?: boolean;
  reason?: string | null;
  state?: 'open' | 'accepted' | 'dismissed' | 'superseded' | 'kept' | 'dropped';
  label?: string | null;
}

/** `graph::HistoryItem` (§8.2). */
export interface HistoryItem {
  at: Rfc3339;
  who: Who;
  code: HistoryCode | (string & {});
  facts: HistoryFacts;
  model: string | null;
  cost: Money | null;
}

/** `studio::EffectiveModel` (§9.5). */
export interface EffectiveModel {
  model_id: Uuid;
  key: string;
  label: string;
  by: 'production' | 'workspace';
  unavailable: boolean;
}

/** `graph::ModelNodeOut` (§9.6). */
export interface ModelNodeOut {
  job_kind: JobKind;
  stage: string;
  used: { key: string; label: string; provider: string | null; deviation: boolean } | null;
  choice: EffectiveModel | null;
  production: Uuid | null;
}

/** `graph::StudioNodeOut`: `GET /api/content/areas/{project_id}/studio/nodes/{node_id}`. */
export interface StudioNodeOut {
  node: StudioNode;
  steps: NodeStep[];
  /** Document nodes and branches, once there is a document. */
  edit: EditView | null;
  media: Record<Uuid, MediaRef>;
  /** The node's own files: a source's, the area's materials, a composed production's delivered ones. */
  files: Uuid[];
  /** The area's videos a clip may be replaced with (`Değiştir`). */
  choices: Uuid[];
  history: HistoryItem[];
  /** On the formats and the post: each delivery kept, newest first, once there are two. */
  deliveries?: DeliveryOut[];
  total: Money[];
  requests: NodeRequest[];
  model: ModelNodeOut | null;
  /** When the signed addresses of `media` lapse (§5.6.4): read again before. */
  preview_expires_at: Rfc3339 | null;
}

// ---------------------------------------------------------------------------------------------
// Models (§9): `studio::models::ModelsOut`
// ---------------------------------------------------------------------------------------------

/** `jt_studio::edit::JobKind` (§9.1), a closed list. */
export type JobKind = 'text' | 'transcription' | 'video_gen' | 'image_gen' | 'image_edit' | 'voice' | 'music';
export const JOB_KINDS: readonly JobKind[] = ['text', 'transcription', 'video_gen', 'image_gen', 'image_edit', 'voice', 'music'];

export type PriceUnit = 'second' | 'image' | 'request' | 'minute' | '1k_chars' | '1m_tokens';

/** A declared model as listed (§9.2); `unavailable` when its key is revoked. */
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

/** `content.models_list`: `defaults` names only the kinds that have one. */
export interface ModelsOut {
  kinds: JobKind[];
  declared: DeclaredModel[];
  defaults: Partial<Record<JobKind, Uuid>>;
  revision: number;
}

// ---------------------------------------------------------------------------------------------
// The edit commands (§4.6, §4.7): `jt_studio::edit::Command`
// ---------------------------------------------------------------------------------------------

/** A clip's source as `replace` and its `expect` name it (`Field::Material`'s value). */
export interface MaterialValue {
  material_id: Uuid;
  in_ms: number;
  out_ms: number;
}

/** A photo item's pick as its `expect` names it (`Field::Pick`'s value). */
export type PickValue = { candidate: string } | { material_id: Uuid };

/**
 * One command of `content.edit_command` as a person sends it. `expect` is the bare merged value
 * the person saw of the field the command writes (`null` where there is none), required on every
 * command that writes a value: `trim` the whole `{in_ms, out_ms}`, `move` the item it follows,
 * `remove` `false`, `replace` the clip's `{material_id, in_ms, out_ms}` or the item's pick,
 * `caption_edit` the text, `frame_set` the crop, `cover_set` the cover, `lock` the field's value.
 * `restore`, `unlock` and the proposal and conflict commands carry none.
 */
export type EditCommand =
  | { op: 'trim'; item: string; in_ms?: number; out_ms?: number; expect: { in_ms: number; out_ms: number } }
  | { op: 'move'; item: string; after: string | null; expect: string | null }
  | { op: 'remove'; item: string; expect: false }
  | { op: 'restore'; item: string }
  | { op: 'replace'; item: string; material_id: Uuid; in_ms?: number; out_ms?: number; expect: MaterialValue | null }
  | { op: 'replace'; item: string; candidate: string; expect: PickValue | null }
  | { op: 'caption_edit'; target: EditTarget; text: string; expect: string | null }
  | { op: 'frame_set'; item: string; aspect: Aspect; crop: Crop; expect: Crop | null }
  | { op: 'cover_set'; cover: CoverRef; expect: CoverRef | null }
  | { op: 'lock'; target: EditTarget; field: LockField; expect: unknown }
  | { op: 'unlock'; target: EditTarget; field: LockField }
  | { op: 'proposal_accept' | 'proposal_dismiss'; proposal: string }
  | { op: 'conflict_keep' | 'conflict_drop'; override: string };

/**
 * `edit::CommandOut`: `edit` is the agent's `EditView` (merged view nested under `merged`, the
 * overrides apart); the panel reads its revision and reads the node again.
 */
export interface EditCommandOut {
  edit: { edit_id: Uuid; revision: number; base_number: number } & Record<string, unknown>;
  applied: number;
  stale_aspects: Aspect[];
}

// ---------------------------------------------------------------------------------------------
// Calls (§10.1)
// ---------------------------------------------------------------------------------------------

const areas = '/api/content/areas';

/** `content.studio_graph`. */
export const studioGraph = (projectId: Uuid) => request<StudioGraph>('GET', `${areas}/${seg(projectId)}/studio`);

/** `content.studio_node`; `VALIDATION {field: node_id, reason: node_unknown}` for an id the graph has not. */
export const studioNode = (projectId: Uuid, nodeId: string) =>
  request<StudioNodeOut>('GET', `${areas}/${seg(projectId)}/studio/nodes/${seg(nodeId)}`);

/** `person::StudioSetInput` (the path names the project). */
export interface StudioSetBody {
  expected_revision: number;
  mode?: StudioMode;
  kind?: StudioKind;
  aspects?: Aspect[];
  /** `null` takes the workspace's default again. */
  models?: Partial<Record<JobKind, Uuid | null>>;
}
/** `gates::DroppedRequest`: a standing request whose node is gone. */
export interface DroppedRequest {
  id: Uuid;
  node: string;
  note: string | null;
}
/**
 * `gates::Dropped`: what a change of kind or formats dropped with the nodes it took away (§7.2,
 * §10.7): the requests standing at them and their records (approvals, guided completions).
 */
export interface Dropped {
  requests: DroppedRequest[];
  nodes: string[];
}
/** `person::StudioSetOut`: a write that changed nothing answers the same revision. */
export interface StudioSetOut {
  revision: number;
  dropped: Dropped;
}
/**
 * `content.studio_set`. Refusals: `VALIDATION aspects invalid`, `kind kind_fixed`,
 * `models model_unknown`; a setting the call touches changed after `expected_revision`:
 * `CONFLICT studio_changed {revision, settings}` (an agent's report that changes none of them
 * never refuses it).
 */
export const studioSet = (projectId: Uuid, body: StudioSetBody) =>
  request<StudioSetOut>('PUT', `${areas}/${seg(projectId)}/studio`, { body });

/** `person::StepEditInput`: one action at a time (an edit, a proposal choice, or `unlock`). */
export interface StepEditBody {
  expected_at?: Rfc3339;
  output?: string;
  text?: string;
  proposal?: 'accept' | 'dismiss';
  unlock?: boolean;
}
/** `person::StepEditOut`. */
export interface StepEditOut {
  revision: number;
  step: { step: number; at: Rfc3339 } & Record<string, unknown>;
  /** The change stood a redo of the delivered content (§7.7). */
  redo: boolean;
}
/**
 * `content.step_edit`. Refusals: `CONFLICT step_changed {step, at}`, `VALIDATION step one_action |
 * invalid`, `text not_for_step`, `output invalid`, `proposal none`, `unlock not_locked`.
 */
export const stepEdit = (projectId: Uuid, step: number, body: StepEditBody) =>
  request<StepEditOut>('PUT', `${areas}/${seg(projectId)}/steps/${step}`, { body });

/**
 * `content.step_approve` → `{revision, released}`. Refusals: `CONFLICT node_changed {node,
 * fingerprint}`, `node_not_complete {node}`, `VALIDATION node_id node_unknown`.
 */
export const stepApprove = (projectId: Uuid, nodeId: string, fingerprint: string) =>
  request<{ revision: number; released: boolean }>('POST', `${areas}/${seg(projectId)}/studio/nodes/${seg(nodeId)}/approve`, { body: { fingerprint } });

/**
 * `content.edit_command` (§4.6): 1–20 commands, one revision. Refusals as `from_edit` maps
 * `EditRefusal`: `CONFLICT {reason}` (`edit_changed {revision, merged}`, `override_would_conflict
 * {index, overrides}`, `edit_from_later_release`, `field_locked {target, field, value}`,
 * `material_not_in_area {index}`, `area_archived`…), `VALIDATION {field, index, reason}`
 * (`clip_out_of_range`, `not_keepable`, …), `FORBIDDEN {reason}`.
 */
export const editCommand = (editId: Uuid, body: { expected_revision: number; request_key: string; commands: EditCommand[] }) =>
  request<EditCommandOut>('POST', `/api/content/edits/${seg(editId)}/commands`, { body });

/** `content.models_list` (§9). */
export const modelsList = () => request<ModelsOut>('GET', '/api/content/models');

/**
 * `content.models_default_set` (owner or manager in person) → as `models_list`. Refusals:
 * `CONFLICT settings_changed {revision}`, `VALIDATION defaults model_unknown`.
 */
export const modelsDefaultSet = (body: { expected_revision: number; defaults: Partial<Record<JobKind, Uuid | null>> }) =>
  request<ModelsOut>('PUT', '/api/content/models/defaults', { body });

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

/** The items of the merged view that play (not removed, not missing). */
export const liveItems = (edit: Pick<EditView, 'items'>) => edit.items.filter((i) => !i.removed && !i.missing);

/** An item's target. */
export const itemTarget = (id: string): EditTarget => ({ kind: 'item', id });

/** Whether two targets name the same thing. */
export function sameTarget(a: EditTarget, b: EditTarget): boolean {
  return a.kind === b.kind && ('id' in a ? a.id : null) === ('id' in b ? b.id : null);
}
