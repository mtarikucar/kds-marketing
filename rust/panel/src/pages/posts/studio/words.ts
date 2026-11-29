import type { TFunction } from 'i18next';
import { isApiError } from '@/api/client';
import type { PostRow, WaitCode } from '@/api/postsPage';
import { POST_FORMATS, type PostFormat } from '@/api/posts';
import {
  ASPECTS,
  modelParts,
  type Aspect,
  type Consequence,
  type DeclaredModel,
  type Dropped,
  type GraphKind,
  type JobKind,
  type ModelsOut,
  type HistoryItem,
  type Money,
  type NodeKey,
  type PriceUnit,
  type StudioNode,
  type Why,
} from '@/api/postsStudio';
import { uploadRefusal } from '@/api/fileStream';
import { errorMessage } from '@/lib/errors';
import { formatMoney } from '@/lib/format';
import { wakeTime, wakeTimeIn } from '@/lib/wake';
import { channelAndTime } from '../words';

// The studio's words (design 2026-11-29 §1.4, §3.2, §3.5, §8.2): every sentence the canvas and the
// node panel say is built here from the server's codes and facts, so the owner-word test reads one
// source. The post rows' own waits keep their words (`../words.ts`).

export type Tone = 'red' | 'amber' | 'violet' | 'grey' | 'green' | 'blue';

/** A pill's classes by tone, from the panel's tokens. */
export const PILL: Record<Tone, string> = {
  red: 'bg-danger-subtle text-danger',
  amber: 'bg-warning-subtle text-warning',
  violet: 'bg-primary/10 text-primary',
  blue: 'bg-info-subtle text-info',
  grey: 'bg-surface-muted text-muted-foreground',
  green: 'bg-success-subtle text-success',
};

/** The tone of each status (§3.2): the canvas's only legend is the pill's word and colour. */
export function statusTone(node: Pick<StudioNode, 'status'> & { why?: StudioNode['why'] }): Tone {
  if (node.status === 'blocked' && node.why?.code === 'files_analysing') return 'violet';
  switch (node.status) {
    case 'blocked':
      return 'red';
    case 'person_turn':
      return 'blue';
    case 'stale':
    case 'done_person':
      return 'amber';
    case 'agent_working':
      return 'violet';
    case 'done_agent':
      return 'green';
    default:
      return 'grey';
  }
}

const isFormat = (value: string): value is PostFormat => (POST_FORMATS as readonly string[]).includes(value);
const isAspect = (value: string | null | undefined): value is Aspect => !!value && (ASPECTS as readonly string[]).includes(value);

/** An aspect's name (`Dikey 9:16`). */
export const aspectName = (t: TFunction, aspect: Aspect) => t(`postsStudio.aspect.${aspect}`);

/** The node key a node id stands for (§2.5). */
export function keyOf(id: string): NodeKey {
  const head = id.split(':')[0];
  return (['source', 'idea', 'script', 'material', 'edit', 'voice', 'cover', 'image', 'text', 'versions', 'publish', 'model', 'undecided'] as const)
    .find((k) => k === head) ?? 'undecided';
}

/** A stage's own word, by key (`Ham çekim`, `Fotoğraflar` on a photo production, `Kurgu` …). */
export function stageWord(t: TFunction, key: NodeKey, kind: GraphKind = 'video'): string {
  if (key === 'source') return t(kind === 'photo' ? 'postsStudio.node.sourcePhoto' : 'postsStudio.node.source');
  return t(`postsStudio.node.${key}`);
}

/**
 * A node's name as the canvas and the panel say it: the stage's word; a format branch by its
 * aspect (a legacy one by its post format); a post by its account (the table's row when read, else
 * the accounts a not yet delivered aspect can go to); a model by its label.
 */
export function nodeName(t: TFunction, node: Pick<StudioNode, 'id' | 'key' | 'aspect' | 'line' | 'accounts'>, kind: GraphKind, row?: PostRow | null): string {
  switch (node.key) {
    case 'versions': {
      if (node.aspect) return aspectName(t, node.aspect);
      const suffix = node.id.slice('versions:'.length);
      if (isAspect(suffix)) return aspectName(t, suffix);
      return isFormat(suffix) ? t(`postsPage.format.${suffix}`) : t('postsStudio.node.versions');
    }
    case 'publish': {
      if (row?.channel) return row.channel.label || row.channel.name;
      const names = [...new Set((node.accounts ?? []).map((a) => platformWord(a.kind)))];
      return names.length ? names.join(' · ') : t('postsStudio.node.publish');
    }
    case 'model':
      return node.line || t('postsStudio.node.model');
    default:
      return stageWord(t, node.key, kind);
  }
}

/** A node named in another node's reason (`facts.node`): its stage's word or its aspect. */
export function nodeNameById(t: TFunction, id: string | null | undefined, kind: GraphKind = 'video'): string {
  if (!id) return '';
  const key = keyOf(id);
  if (key === 'versions') {
    const suffix = id.slice('versions:'.length);
    if (isAspect(suffix)) return aspectName(t, suffix);
    if (isFormat(suffix)) return t(`postsPage.format.${suffix}`);
  }
  if (key === 'model') return t('postsStudio.node.model');
  return stageWord(t, key, kind);
}

/**
 * What a change of kind or formats dropped with the nodes it took away (`StudioSetOut.dropped`,
 * §7.2), in one short line; `null` when nothing was.
 */
export function droppedLine(t: TFunction, dropped: Dropped | null | undefined, kind: GraphKind = 'video'): string | null {
  if (!dropped) return null;
  const parts: string[] = [];
  const requests = dropped.requests;
  if (requests.length === 1) {
    const note = requests[0].note?.trim();
    parts.push(note ? t('postsStudio.dropped.request', { note: note.length > 60 ? `${note.slice(0, 59)}…` : note }) : t('postsStudio.dropped.requestBare'));
  } else if (requests.length > 1) parts.push(t('postsStudio.dropped.requests', { count: requests.length }));
  const names = [...new Set(dropped.nodes.map((id) => {
    const suffix = id.split(':')[1] ?? '';
    return keyOf(id) === 'publish' && isAspect(suffix) ? aspectName(t, suffix) : nodeNameById(t, id, kind);
  }))].filter(Boolean);
  if (names.length) parts.push(t('postsStudio.dropped.nodes', { names: names.join(', ') }));
  return parts.length ? t('postsStudio.dropped.line', { what: parts.join(t('postsStudio.dropped.and')) }) : null;
}

const PLATFORMS: Record<string, string> = {
  tiktok: 'TikTok',
  instagram: 'Instagram',
  facebook_page: 'Facebook',
  x: 'X',
  linkedin_page: 'LinkedIn',
  linkedin_member: 'LinkedIn',
  youtube: 'YouTube',
};
const platformWord = (kind: string) => PLATFORMS[kind] ?? kind;

/**
 * The pill's word (§3.2): a person's output says whether they made it or changed the agent's; a
 * braked post says `Durduruldu`; a delivered post says its row's word where the table read it.
 */
export function statusWord(t: TFunction, node: Pick<StudioNode, 'status' | 'by' | 'why'>): string {
  // A file still being analysed holds the node: the agent's work, not a fault.
  if (node.status === 'blocked' && node.why?.code === 'files_analysing') return t('postsStudio.status.files_analysing');
  if (node.status === 'done_person') {
    const edited = node.by.some((w) => w.kind === 'agent');
    // The viewer is "you"; a colleague is named (`Who.you`, never guessed from a name).
    const person = node.by.find((w) => w.kind === 'person');
    if (person && !person.you) {
      const name = person.name || t('postsStudio.history.someone');
      return edited ? t('postsStudio.status.done_other_edited', { name }) : t('postsStudio.status.done_other', { name });
    }
    return edited ? t('postsStudio.status.done_person_edited') : t('postsStudio.status.done_person');
  }
  if (node.status === 'blocked' && node.why?.code === 'braked') return t('postsStudio.status.braked');
  return t(`postsStudio.status.${node.status}`);
}

/** The post wait codes a node's reason may carry (§3.2 rule 1 and 2), worded as the table words them. */
const POST_WAITS: readonly string[] = [
  'delivery_held', 'no_agent', 'files_permission', 'files_quality', 'no_account', 'account_unavailable', 'account_paused',
  'media', 'material_removed', 'failed', 'capture', 'approval', 'posting_screen', 'pick_time',
] satisfies readonly WaitCode[];
export const isPostWait = (code: string): code is WaitCode => POST_WAITS.includes(code);

/**
 * A waiting, blocked, person's-turn or stale node's sentence (§3.5), with its time; `null` when
 * the node has none or the code is one this panel does not know (said by the pill alone).
 */
export function whySentence(t: TFunction, why: Why | null | undefined, kind: GraphKind, language: string, postWait: (code: WaitCode, why: Why) => string): string | null {
  if (!why) return null;
  const f = why.facts ?? {};
  const node = nodeNameById(t, f.node, kind);
  const at = why.until;
  switch (why.code) {
    case 'previous':
      return node ? t('postsStudio.why.previous', { node }) : null;
    case 'awaits_person_elsewhere':
      return node ? t('postsStudio.why.awaits_person_elsewhere', { node }) : t('postsStudio.why.step_approval');
    case 'upstream_changed':
      return node ? t('postsStudio.why.upstream_changed', { node }) : null;
    case 'starts_at':
      return at ? t('postsStudio.why.starts_at', { at: wakeTimeIn(at, language, 'loc') }) : null;
    case 'agent_settle':
      return at ? t('postsStudio.why.agent_settle', { at: wakeTimeIn(at, language, 'loc') }) : t('postsStudio.why.agent_now');
    case 'agent_next':
      return at ? t('postsStudio.why.agent_next', { at: wakeTime(at, language) }) : t('postsStudio.why.agent_nextUnknown');
    case 'agent_late':
      return at ? t('postsStudio.why.agent_late', { at: wakeTime(at, language) }) : null;
    case 'no_account_for_aspect':
      return t('postsStudio.why.no_account_for_aspect', { aspect: f.aspect ? aspectName(t, f.aspect) : '' });
    case 'files_analysing':
    case 'kind_undecided':
    case 'agent_now':
    case 'step_approval':
    case 'edit_conflict':
    case 'braked':
    case 'render_stale':
      return t(`postsStudio.why.${why.code as 'kind_undecided'}`);
    default:
      return isPostWait(why.code) ? postWait(why.code, why) : null;
  }
}

/**
 * What a node says when its reason is one this panel does not know (a newer server's code): a
 * plain sentence by its state, never a raw code nor an empty line.
 */
export function whyFallback(t: TFunction, node: Pick<StudioNode, 'status' | 'why'>): string | null {
  if (!node.why) return null;
  switch (node.status) {
    case 'blocked':
      return t('postsStudio.why.unknown.blocked');
    case 'person_turn':
      return t('postsStudio.why.unknown.person_turn');
    case 'stale':
      return t('postsStudio.why.unknown.stale');
    case 'waiting':
      return t('postsStudio.why.unknown.waiting');
    default:
      return null;
  }
}

/** `0:27`, `1:04:05`: a length in the output timeline. */
export function clock(ms: number): string {
  const total = Math.max(0, Math.round(ms / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = String(total % 60).padStart(2, '0');
  return h ? `${h}:${String(m).padStart(2, '0')}:${s}` : `${m}:${s}`;
}

/**
 * Declared costs (§8.3): one amount per currency, joined, never converted; `yaklaşık` before a sum
 * that holds an estimated cost. Empty for none.
 */
export function moneyWords(t: TFunction, costs: readonly Money[] | null | undefined, language: string): string {
  const list = (costs ?? []).filter((c) => Number.isFinite(c.amount_minor));
  if (!list.length) return '';
  const amount = list.map((c) => formatMoney(c.amount_minor, c.currency, language)).join(' + ');
  return list.some((c) => c.estimated) ? t('postsStudio.approx', { amount }) : amount;
}

/** A declared model's price per unit (`₺0,40 / saniye`). */
export function priceWords(t: TFunction, price: { amount_minor: number; currency: string; unit: PriceUnit } | null, language: string): string {
  if (!price) return '';
  return t('postsStudio.models.price', { amount: formatMoney(price.amount_minor, price.currency, language), unit: t(`postsStudio.models.unit.${price.unit}`) });
}

/** A step's own name (`Ana mesaj`). */
export function stepName(t: TFunction, step: number): string {
  return step >= 1 && step <= 14 ? t(`postsStudio.step.s${step as 1}`) : String(step);
}

/** Who did a history item: `Sen` for the viewer (`who.you`), a colleague by name, the agent, Jeeta. */
export function whoWord(t: TFunction, item: HistoryItem): string {
  if (item.who.kind === 'agent') return t('postsStudio.history.agent');
  if (item.who.kind === 'system') return t('postsStudio.history.system');
  return item.who.you ? t('postsStudio.history.you') : item.who.name || t('postsStudio.history.someone');
}

/** What a history item says (§8.2), from its code and facts; the maker's own words where it has them. */
export function historyText(t: TFunction, item: HistoryItem, mine: boolean, language: string): string {
  const f = item.facts ?? {};
  const them = mine ? undefined : 'them';
  switch (item.code) {
    case 'step_report':
      return t('postsStudio.history.step_report', { step: stepName(t, f.step ?? 0), text: f.output || f.note || '' });
    case 'step_edit':
      return t('postsStudio.history.step_edit', { step: stepName(t, f.step ?? 0), context: them });
    case 'run': {
      const said = f.summary || t(`postsStudio.history.run.${f.status ?? 'done'}`);
      return f.deviation ? `${said} · ${t('postsStudio.history.deviation')}` : said;
    }
    case 'plan':
      return f.duration_ms != null
        ? t('postsStudio.history.plan', { n: f.base_number ?? 1, duration: clock(f.duration_ms) })
        : t('postsStudio.history.planShort', { n: f.base_number ?? 1 });
    case 'edit': {
      if (item.who.kind !== 'person') return t(f.op === 'propose' ? 'postsStudio.history.edit.propose' : 'postsStudio.history.edit.agent');
      const op = f.op === 'replace' && f.kind === 'photo' ? 'pick' : f.op;
      const n = f.index ?? 1;
      const aspect = f.aspect ? aspectName(t, f.aspect) : '';
      switch (op) {
        case 'trim':
        case 'move':
        case 'remove':
        case 'restore':
        case 'replace':
        case 'pick':
        case 'caption_edit':
        case 'frame_set':
        case 'cover_set':
        case 'lock':
        case 'unlock':
        case 'proposal_accept':
        case 'proposal_dismiss':
        case 'conflict_keep':
        case 'conflict_drop':
          return t(`postsStudio.history.edit.${op}`, { n, aspect, context: them });
        default:
          return t('postsStudio.history.other');
      }
    }
    case 'request':
      // A hand change's request carries the server's note for the agent: never shown (§7.7).
      if (f.request === 'edited' || !f.note) return t('postsStudio.history.requestEdited');
      return t(f.answered ? 'postsStudio.history.requestAnswered' : 'postsStudio.history.request', { note: f.note });
    case 'approval':
      return t('postsStudio.history.approval', { context: them });
    case 'file':
      return t('postsStudio.history.file', { count: f.count ?? 1, context: them });
    case 'proposal': {
      const state = f.state === 'accepted' || f.state === 'dismissed' || f.state === 'superseded' ? f.state : 'open';
      // A step's proposal names its output, the document's its reason.
      return t(`postsStudio.history.proposal.${state}`, { reason: f.reason ?? f.output ?? '' });
    }
    case 'conflict': {
      const state = f.state === 'kept' || f.state === 'dropped' ? f.state : 'open';
      return t(`postsStudio.history.conflict.${state}`, { label: f.label ?? '' });
    }
    default:
      void language;
      return t('postsStudio.history.other');
  }
}

/** The `CONFLICT` reasons a person meets in the studio, each said in their words (§10.3, §10.7). */
const CONFLICT_REASONS = [
  'edit_changed',
  'studio_changed',
  'override_would_conflict',
  'edit_from_later_release',
  'field_locked',
  'node_changed',
  'step_changed',
  'settings_changed',
  'node_not_complete',
  'edit_missing',
  'area_archived',
  'material_not_in_area',
  'withdraw_unconfirmed',
] as const;
/** The `VALIDATION` reasons a person meets in the studio. */
const INVALID_REASONS = [
  'clip_out_of_range', 'not_keepable', 'kind_fixed', 'model_unknown', 'node_unknown',
  // A person's own file for a node (`upload::check`, `files_add`, §7.4).
  'one_file', 'not_for_node', 'item_unknown', 'source_only', 'file_not_media', 'not_uploadable', 'duplicate',
] as const;

/**
 * A refusal in the person's words (§10.3, §10.7): every reason the studio's writes can answer; a
 * plain `CONFLICT` (a revision that moved) reads as a change meanwhile; anything else is the
 * panel's own words for its code.
 */
export function refusalText(t: TFunction, err: unknown): string {
  if (isApiError(err)) {
    const reason = typeof err.details.reason === 'string' ? err.details.reason : '';
    if (err.code === 'CONFLICT') {
      if (reason === 'override_would_conflict') {
        const count = Array.isArray(err.details.overrides) ? err.details.overrides.length : 1;
        return t('postsStudio.refusals.override_would_conflict', { count: Math.max(1, count) });
      }
      if ((CONFLICT_REASONS as readonly string[]).includes(reason)) return t(`postsStudio.refusals.${reason as 'edit_changed'}`);
      if (!reason) return t('postsStudio.refusals.edit_changed');
    }
    if (err.code === 'VALIDATION') {
      if (err.details.field === 'item' && reason === 'required') return t('postsStudio.refusals.item_required');
      if (err.details.field === 'item' && reason === 'not_for_node') return t('postsStudio.refusals.item_not_for_node');
      if ((INVALID_REASONS as readonly string[]).includes(reason)) return t(`postsStudio.refusals.${reason as 'node_unknown'}`);
      return uploadErrorText(t, err) ?? t('postsStudio.refusals.field');
    }
  }
  return uploadErrorText(t, err) ?? errorMessage(t, err);
}

/** Whether `err` means "it changed since you read it": read again, never retry with a guess. */
export function isChanged(err: unknown): boolean {
  if (!isApiError(err) || err.code !== 'CONFLICT') return false;
  const reason = String(err.details.reason ?? '');
  return !reason || ['edit_changed', 'studio_changed', 'step_changed', 'node_changed', 'settings_changed'].includes(reason);
}

/** An upload that could not go, in the person's words (§5.6.5); `null` when it is not one of those. */
export function uploadErrorText(t: TFunction, err: unknown): string | null {
  const why = uploadRefusal(err);
  if (!why) return null;
  if (why === 'too_large' && isApiError(err) && typeof err.details.max_bytes === 'number') {
    return t('postsPage.upload.too_large', { max: `${Math.floor(err.details.max_bytes / 1_000_000)} MB` });
  }
  return t(`postsPage.upload.${why}`, { max: '' });
}

/**
 * What a request or a hand change takes back on a delivered production (§7.7): the consequence
 * line of "Düzenleme iste" (design 2026-11-19 §2.7.1), from the package's unsent posts.
 */
export function consequenceLines(t: TFunction, consequence: Consequence | null | undefined, language: string): string[] {
  if (!consequence) return [];
  const lines: string[] = [];
  if (consequence.unsent.length) {
    lines.push(t('postsPage.redo.siblings', {
      count: consequence.unsent.length,
      list: consequence.unsent.map((s) => channelAndTime(t, s.channel, s.publish_at, language)).join(', '),
    }));
  }
  if (consequence.published > 0) lines.push(t('postsPage.redo.published'));
  return lines;
}

/** A job kind's word (`Video üretimi`), from a `model:{node}:{job_kind}` id or a kind. */
export function jobKindWord(t: TFunction, idOrKind: string): string {
  const kind = modelParts(idOrKind)?.jobKind ?? idOrKind;
  return t(`postsStudio.models.kind.${kind as 'text'}`);
}

/** The live declared models of a job kind (§9.2), as a select's options. */
export function liveModels(models: ModelsOut | undefined, kind: JobKind): DeclaredModel[] {
  return (models?.declared ?? []).filter((m) => m.status === 'live' && !m.unavailable && m.kinds.includes(kind));
}

/** `label · provider · price` (§11.6). */
export function modelOption(t: TFunction, m: DeclaredModel, language: string): string {
  const price = priceWords(t, m.price, language);
  return price ? t('postsStudio.models.optionPrice', { label: m.label, provider: m.provider, price }) : t('postsStudio.models.option', { label: m.label, provider: m.provider });
}
