import { useMutation, useQuery, useQueryClient, type QueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { isApiError } from '@/api/client';
import { UploadCancelled } from '@/api/fileStream';
import {
  editCommand,
  modelsList,
  studioGraph,
  studioNode,
  studioSet,
  type StudioSetBody,
  type StudioSetOut,
  type EditCommand,
  type EditItem,
  type EditTarget,
  type EditView,
  type LockField,
  type MergedDetails,
  type StudioGraph,
  type StudioNodeOut,
} from '@/api/postsStudio';
import { useSession } from '@/auth/useSession';
import { toast } from '@/components/ui';
import { useStudioKey } from '../../StudioShared';
import { invalidatePosts, POSTS_KEY } from '../queries';
import { steadyMedia } from './signed';
import { isChanged, refusalText } from './words';

// The studio's reads and writes (design 2026-11-29 §11.7, D48). Every key starts with the page's
// own, so any write of Paylaşımlar reads the studio again and every studio write reads the page.

function useWorkspace() {
  return useSession().data?.current_workspace ?? undefined;
}

export const graphKey = (workspace: string | undefined, projectId: string) => [...POSTS_KEY, workspace, 'studio', projectId] as const;
export const nodeKey = (workspace: string | undefined, projectId: string, nodeId: string) => [...graphKey(workspace, projectId), 'node', nodeId] as const;
export const modelsKey = (workspace: string | undefined) => [...POSTS_KEY, workspace, 'models'] as const;

/** An agent is at work, or a wake is on its way (§11.7): the graph is read every 5 s, else every 30 s. */
export function isBusy(graph: StudioGraph | undefined): boolean {
  return !!graph?.nodes.some((n) => n.status === 'agent_working' || n.why?.code === 'agent_now' || n.why?.code === 'agent_settle');
}

export const BUSY_MS = 5_000;
export const IDLE_MS = 30_000;
/** Signed preview addresses are read again this long before they lapse (§5.6.4). */
export const PREVIEW_MARGIN_MS = 5 * 60_000;

/** How often the graph is read (D48). TanStack never polls a hidden tab. */
export const pollInterval = (graph: StudioGraph | undefined) => (isBusy(graph) ? BUSY_MS : IDLE_MS);

/** How often a node is read: as the graph, and before its signed addresses lapse. */
export function nodeInterval(busy: boolean, expiresAt: string | null | undefined, now = Date.now()): number {
  const poll = busy ? BUSY_MS : IDLE_MS;
  if (!expiresAt) return poll;
  const due = Date.parse(expiresAt) - PREVIEW_MARGIN_MS - now;
  return Number.isFinite(due) ? Math.max(1_000, Math.min(poll, due)) : poll;
}

/** `content.studio_graph` of `projectId`. */
export function useStudioGraph(projectId: string | undefined) {
  const workspace = useWorkspace();
  return useQuery({
    queryKey: graphKey(workspace, projectId ?? ''),
    queryFn: () => studioGraph(projectId!),
    enabled: !!workspace && !!projectId,
    retry: false,
    refetchInterval: (query) => pollInterval(query.state.data),
  });
}

/** `content.studio_node` of the selected node; `busy` follows the graph's. */
export function useStudioNode(projectId: string, nodeId: string | undefined, busy: boolean) {
  const workspace = useWorkspace();
  return useQuery({
    queryKey: nodeKey(workspace, projectId, nodeId ?? ''),
    // Each read signs the previews again: the addresses already drawn stay while good.
    queryFn: async () => steadyMedia(await studioNode(projectId, nodeId!)),
    enabled: !!workspace && !!nodeId,
    retry: false,
    refetchInterval: (query) => nodeInterval(busy, query.state.data?.preview_expires_at),
  });
}

/** `content.models_list`: the declared models and the workspace's defaults (§9). */
export function useModels(enabled = true) {
  const workspace = useWorkspace();
  return useQuery({ queryKey: modelsKey(workspace), queryFn: modelsList, enabled: enabled && !!workspace, retry: false });
}

/** What a studio write touched: the production, the node it was made at, and whether posts stand. */
export interface StudioScope {
  projectId: string;
  nodeId?: string;
  /** The production is delivered: its posts (the table's rows) may change too. */
  delivered?: boolean;
}

/**
 * Reads again what a studio write changed: the graph and the node it was made at, the table when
 * its posts may change; the rest of the page and the work items are only marked stale (read when
 * next shown), so one crop does not read the whole page again.
 */
export async function invalidateStudio(client: QueryClient, workspace: string | undefined, scope: StudioScope) {
  await Promise.all([
    client.invalidateQueries({ queryKey: graphKey(workspace, scope.projectId), exact: true }),
    scope.nodeId ? client.invalidateQueries({ queryKey: nodeKey(workspace, scope.projectId, scope.nodeId), exact: true }) : undefined,
    scope.delivered ? client.invalidateQueries({ queryKey: [...POSTS_KEY, workspace, 'list'] }) : undefined,
    client.invalidateQueries({ queryKey: POSTS_KEY, refetchType: 'none' }),
    client.invalidateQueries({ queryKey: ['work'], refetchType: 'none' }),
  ]);
}

/**
 * A studio write. Success reads again what it changed (`scope`; without one, the page and the
 * studio); a refusal is said in the owner's words, and a "changed meanwhile" one reads again
 * (never retried with a guessed revision). A cancel by the person says nothing.
 */
export function useStudioWrite<T, R>(fn: (value: T) => Promise<R>, onSuccess?: (out: R, value: T) => void | Promise<void>, scope?: StudioScope) {
  const client = useQueryClient();
  const studioKey = useStudioKey();
  const workspace = useWorkspace();
  const { t } = useTranslation();
  const refresh = () => (scope ? invalidateStudio(client, workspace, scope) : invalidatePosts(client, studioKey));
  return useMutation({
    mutationFn: fn,
    onSuccess: async (out, value) => {
      await onSuccess?.(out, value);
      await refresh();
    },
    onError: async (err) => {
      if (err instanceof UploadCancelled) return;
      toast.error(refusalText(t, err));
      if (isChanged(err) || (err as { code?: string }).code === 'CONFLICT') await refresh();
    },
  });
}

/** A plain `CONFLICT`: the area's revision moved (every agent report moves it), nothing else. */
const movedOn = (err: unknown) => isApiError(err) && err.code === 'CONFLICT' && !err.details.reason;

/**
 * `content.studio_set` of `change` at `revision`, sent once more when the area only moved on
 * meanwhile: the graph is read again and, when what the person changes still stands as they saw it
 * (`stillSeen`), the change goes again at the new revision (`revisionOf` the fresh graph);
 * otherwise the refusal stands and the new state shows.
 */
export async function studioSetFresh(
  client: QueryClient,
  workspace: string | undefined,
  projectId: string,
  revision: number,
  change: Omit<StudioSetBody, 'expected_revision'>,
  stillSeen: (fresh: StudioGraph) => boolean | Promise<boolean>,
  revisionOf: (fresh: StudioGraph) => number = (g) => g.revision,
): Promise<StudioSetOut> {
  try {
    return await studioSet(projectId, { expected_revision: revision, ...change });
  } catch (err) {
    if (!movedOn(err)) throw err;
    const fresh = await client.fetchQuery({ queryKey: graphKey(workspace, projectId), queryFn: () => studioGraph(projectId), staleTime: 0 });
    if (!(await stillSeen(fresh))) throw err;
    return studioSet(projectId, { expected_revision: revisionOf(fresh), ...change });
  }
}

/** `studioSetFresh` with this page's client and workspace. */
export function useStudioSetFresh() {
  const client = useQueryClient();
  const workspace = useWorkspace();
  return {
    client,
    workspace,
    set: (projectId: string, revision: number, change: Omit<StudioSetBody, 'expected_revision'>, stillSeen: (fresh: StudioGraph) => boolean | Promise<boolean>, revisionOf?: (fresh: StudioGraph) => number) =>
      studioSetFresh(client, workspace, projectId, revision, change, stillSeen, revisionOf),
  };
}

// --- The edit document's commands, shown at once (§4.6, §11.5) ---------------------------------

const lockOf = (item: EditItem, field: LockField): LockField[] =>
  item.locked.includes(field) ? item.locked : [...item.locked, field];

/** Applies `change` to the text holder `target` names (a caption, an overlay or the narration). */
function onText(edit: EditView, target: EditTarget, change: (locked: boolean) => { text?: string; locked: boolean }): EditView {
  switch (target.kind) {
    case 'cue':
      return { ...edit, captions: edit.captions.map((c) => (c.id === target.id ? { ...c, ...change(c.locked) } : c)) };
    case 'overlay':
      return { ...edit, overlays: edit.overlays.map((o) => (o.id === target.id ? { ...o, ...change(o.locked) } : o)) };
    case 'voice':
      return edit.voice ? { ...edit, voice: { ...edit.voice, ...change(edit.voice.locked) } } : edit;
    case 'cover':
      return edit.cover ? { ...edit, cover: { ...edit.cover, locked: change(edit.cover.locked).locked } } : edit;
    default:
      return edit;
  }
}

/**
 * `edit` with a person's `command` applied as the server will apply it to the merged view (a
 * person's command is an override, so a lock): what the preview and the lists show until the
 * server's answer is read. Commands it cannot foresee (a proposal's value) leave the view as is
 * but close the proposal or conflict they name.
 */
export function applyLocal(edit: EditView, command: EditCommand): EditView {
  const items = edit.items.map((i) => ({ ...i }));
  const at = (id: string) => items.findIndex((i) => i.id === id);
  switch (command.op) {
    case 'trim': {
      const i = at(command.item);
      if (i < 0) return edit;
      if (command.in_ms != null) items[i] = { ...items[i], in_ms: command.in_ms, locked: lockOf(items[i], 'in_ms') };
      if (command.out_ms != null) items[i] = { ...items[i], out_ms: command.out_ms, locked: lockOf(items[i], 'out_ms') };
      break;
    }
    case 'move': {
      const i = at(command.item);
      if (i < 0) return edit;
      const [moved] = items.splice(i, 1);
      const anchor = command.after == null ? -1 : items.findIndex((x) => x.id === command.after);
      items.splice(anchor + 1, 0, { ...moved, locked: lockOf(moved, 'after') });
      break;
    }
    case 'remove':
    case 'restore': {
      const i = at(command.item);
      if (i < 0) return edit;
      const removed = command.op === 'remove';
      items[i] = { ...items[i], removed, locked: removed ? lockOf(items[i], 'removed') : items[i].locked.filter((f) => f !== 'removed') };
      break;
    }
    case 'replace': {
      const i = at(command.item);
      if (i < 0) return edit;
      if ('candidate' in command) items[i] = { ...items[i], pick: command.candidate, locked: lockOf(items[i], 'pick') };
      else {
        items[i] = {
          ...items[i],
          material_id: command.material_id,
          in_ms: command.in_ms ?? 0,
          out_ms: command.out_ms ?? items[i].out_ms - items[i].in_ms,
          locked: lockOf(items[i], 'material'),
        };
      }
      break;
    }
    case 'frame_set': {
      const i = at(command.item);
      if (i < 0) return edit;
      items[i] = { ...items[i], frames: { ...items[i].frames, [command.aspect]: command.crop }, locked: lockOf(items[i], `frame.${command.aspect}`) };
      break;
    }
    case 'caption_edit':
      return onText(edit, command.target, () => ({ text: command.text, locked: true }));
    case 'cover_set':
      return { ...edit, cover: { ...command.cover, locked: true } };
    case 'lock':
    case 'unlock': {
      const locking = command.op === 'lock';
      if (command.target.kind === 'item') {
        const i = at(command.target.id);
        if (i < 0) return edit;
        items[i] = { ...items[i], locked: locking ? lockOf(items[i], command.field) : items[i].locked.filter((f) => f !== command.field) };
        break;
      }
      return onText(edit, command.target, () => ({ locked: locking }));
    }
    case 'proposal_accept':
    case 'proposal_dismiss':
      return { ...edit, proposals: edit.proposals.filter((p) => p.id !== command.proposal) };
    case 'conflict_keep':
    case 'conflict_drop':
      return { ...edit, conflicts: edit.conflicts.filter((c) => c.id !== command.override) };
  }
  return { ...edit, items };
}

/**
 * `edit` as the server's merged view in `CONFLICT edit_changed` says it stands now: its live
 * items in their order and values, the removed ones where they were, its captions and narration;
 * each line keeps the locks this read knew until the node is read again.
 */
export function mergeChanged(edit: EditView, merged: MergedDetails): EditView {
  const old = new Map(edit.items.map((i) => [i.id, i]));
  const live: EditItem[] = merged.items.map((m) => {
    const was = old.get(m.id);
    return {
      ...(was ?? { candidates: [], locked: [], frames: {}, missing: false }),
      id: m.id,
      material_id: m.material_id ?? null,
      in_ms: m.in_ms,
      out_ms: m.out_ms,
      label: m.label ?? was?.label ?? '',
      frames: m.frames ?? was?.frames ?? {},
      pick: m.pick ?? was?.pick ?? null,
      removed: false,
      missing: false,
    } as EditItem;
  });
  const removedIds = new Set((merged.removed ?? []).map((r) => r.id));
  const items = [...live];
  edit.items.forEach((i, n) => {
    if (!removedIds.has(i.id)) return;
    const before = edit.items.slice(0, n).reverse().find((x) => items.some((y) => y.id === x.id));
    const at = before ? items.findIndex((y) => y.id === before.id) + 1 : 0;
    items.splice(at, 0, { ...i, removed: true });
  });
  const cues = new Map(edit.captions.map((c) => [c.id, c]));
  return {
    ...edit,
    aspects: merged.aspects ?? edit.aspects,
    items,
    captions: merged.captions ? merged.captions.map((c) => ({ ...c, locked: cues.get(c.id)?.locked ?? false })) : edit.captions,
    voice: merged.voice ? { text: merged.voice.text, locked: edit.voice?.locked ?? false } : merged.voice === null ? null : edit.voice,
  };
}

function patchEdit(client: QueryClient, key: readonly unknown[], change: (edit: EditView) => EditView) {
  client.setQueryData<StudioNodeOut>(key, (out) => (out?.edit ? { ...out, edit: change(out.edit) } : out));
}

/**
 * What the server last held of each node's document while commands are on their way: the read
 * before the first of them, moved on by each one the server took. A refused command's view is
 * this, with the commands still queued shown on it again; never a snapshot that may hold another
 * refused change.
 */
const bases = new Map<string, StudioNodeOut>();

/**
 * A person's edit commands on the node's document: shown at once (the cache takes them before
 * the server answers), sent one call after another (each with the revision the last answer gave
 * and the values the person saw), and read again after. A refusal shows what the server holds
 * with the commands still queued on it, and says why; `edit_changed` puts the server's merged
 * view on screen at once.
 */
export function useEditCommands(projectId: string, nodeId: string) {
  const client = useQueryClient();
  const workspace = useWorkspace();
  const { t } = useTranslation();
  const key = nodeKey(workspace, projectId, nodeId);
  const id = JSON.stringify(key);
  const mutationKey = ['studio-edit', projectId, nodeId];
  const scope = `studio-edit:${projectId}`;
  /** This node's commands on their way, but `except`. */
  const queued = (except?: EditCommand[]) =>
    client.getMutationCache().findAll({ mutationKey, exact: true, predicate: (m) => m.state.status === 'pending' && m.state.variables !== except });
  const mutation = useMutation({
    mutationKey,
    scope: { id: scope },
    mutationFn: async (commands: EditCommand[]) => {
      const edit = client.getQueryData<StudioNodeOut>(key)?.edit;
      if (!edit) throw new Error('edit_missing');
      const out = await editCommand(edit.edit_id, { expected_revision: edit.revision, request_key: crypto.randomUUID(), commands });
      patchEdit(client, key, (e) => ({ ...e, revision: out.edit.revision, base_number: out.edit.base_number }));
      return out;
    },
    onMutate: async (commands) => {
      await client.cancelQueries({ queryKey: key });
      const before = client.getQueryData<StudioNodeOut>(key);
      // The first of a run: what the server holds now.
      if (before && queued(commands).length === 0) bases.set(id, before);
      patchEdit(client, key, (e) => commands.reduce(applyLocal, e));
    },
    onSuccess: (out, commands) => {
      const base = bases.get(id);
      if (base?.edit) bases.set(id, { ...base, edit: { ...commands.reduce(applyLocal, base.edit), revision: out.edit.revision, base_number: out.edit.base_number } });
    },
    onError: async (err, commands) => {
      const base = bases.get(id);
      if (base?.edit) {
        const still = queued(commands).flatMap((m) => (m.state.variables as EditCommand[] | undefined) ?? []);
        client.setQueryData<StudioNodeOut>(key, { ...base, edit: still.reduce(applyLocal, base.edit) });
      }
      const merged = isApiError(err) && err.details.reason === 'edit_changed' ? (err.details.merged as MergedDetails | undefined) : undefined;
      if (merged && Array.isArray(merged.items)) patchEdit(client, key, (e) => mergeChanged(e, merged));
      if (isChanged(err)) toast.message(refusalText(t, err));
      else toast.error(refusalText(t, err));
    },
    onSettled: async () => {
      if (client.isMutating({ predicate: (m) => m.options.scope?.id === scope }) > 1) return;
      bases.delete(id);
      await invalidateStudio(client, workspace, { projectId, nodeId });
    },
  });
  return { send: (commands: EditCommand[]) => mutation.mutate(commands), pending: mutation.isPending, error: mutation.error };
}
