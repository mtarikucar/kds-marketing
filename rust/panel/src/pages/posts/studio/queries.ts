import { useMutation, useQuery, useQueryClient, type QueryClient } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import {
  editCommand,
  modelsList,
  studioGraph,
  studioNode,
  type EditCommand,
  type EditItem,
  type EditView,
  type StudioGraph,
  type StudioNodeOut,
} from '@/api/postsStudio';
import { useSession } from '@/auth/useSession';
import { toast } from '@/components/ui';
import { useStudioKey } from '../../StudioShared';
import { invalidatePosts, POSTS_KEY } from '../queries';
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
    queryFn: () => studioNode(projectId, nodeId!),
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

/**
 * A studio write. Success reads the page and the studio again; a refusal is said in the owner's
 * words, and a "changed meanwhile" one reads again (never retried with a guessed revision).
 */
export function useStudioWrite<T, R>(fn: (value: T) => Promise<R>, onSuccess?: (out: R, value: T) => void | Promise<void>) {
  const client = useQueryClient();
  const studioKey = useStudioKey();
  const { t } = useTranslation();
  return useMutation({
    mutationFn: fn,
    onSuccess: async (out, value) => {
      await onSuccess?.(out, value);
      await invalidatePosts(client, studioKey);
    },
    onError: async (err) => {
      toast.error(refusalText(t, err));
      if (isChanged(err) || (err as { code?: string }).code === 'CONFLICT') await invalidatePosts(client, studioKey);
    },
  });
}

// --- The edit document's commands, shown at once (§4.6, §11.5) ---------------------------------

const lockOf = (item: EditItem, field: EditItem['locked'][number]): EditItem['locked'] =>
  item.locked.includes(field) ? item.locked : [...item.locked, field];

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
          in_ms: command.in_ms ?? items[i].in_ms,
          out_ms: command.out_ms ?? items[i].out_ms,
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
    case 'caption_edit': {
      if ('cue' in command) return { ...edit, captions: edit.captions.map((c) => (c.id === command.cue ? { ...c, text: command.text, locked: true } : c)) };
      if ('overlay' in command) return { ...edit, overlays: edit.overlays.map((o) => (o.id === command.overlay ? { ...o, text: command.text, locked: true } : o)) };
      return { ...edit, voice: { text: command.text, locked: true } };
    }
    case 'cover_set':
      return { ...edit, cover: { ...command.cover, locked: true } };
    case 'unlock': {
      if ('item' in command.target) {
        const i = at(command.target.item);
        if (i >= 0) items[i] = { ...items[i], locked: items[i].locked.filter((f) => f !== command.field) };
      }
      break;
    }
    case 'lock':
      break;
    case 'proposal_accept':
    case 'proposal_dismiss':
      return { ...edit, proposals: edit.proposals.filter((p) => p.id !== command.proposal) };
    case 'conflict_keep':
    case 'conflict_drop':
      return { ...edit, conflicts: edit.conflicts.filter((c) => c.id !== command.override) };
  }
  return { ...edit, items };
}

function patchEdit(client: QueryClient, key: readonly unknown[], change: (edit: EditView) => EditView) {
  client.setQueryData<StudioNodeOut>(key, (out) => (out?.edit ? { ...out, edit: change(out.edit) } : out));
}

/**
 * A person's edit commands on the node's document: shown at once (the cache takes them before
 * the server answers), sent one call after another (each with the revision the last answer gave
 * and the values the person saw), and read again after. A "changed meanwhile" answer reads the
 * document again and says so.
 */
export function useEditCommands(projectId: string, nodeId: string) {
  const client = useQueryClient();
  const workspace = useWorkspace();
  const studioKey = useStudioKey();
  const { t } = useTranslation();
  const key = nodeKey(workspace, projectId, nodeId);
  const mutation = useMutation({
    scope: { id: `studio-edit:${projectId}` },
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
      patchEdit(client, key, (e) => commands.reduce(applyLocal, e));
      return { before };
    },
    onError: async (err, _commands, context) => {
      if (isChanged(err)) toast.message(refusalText(t, err));
      else {
        toast.error(refusalText(t, err));
        if (context?.before) client.setQueryData(key, context.before);
      }
    },
    onSettled: async () => {
      if (client.isMutating({ mutationKey: undefined, predicate: (m) => m.options.scope?.id === `studio-edit:${projectId}` }) > 1) return;
      await invalidatePosts(client, studioKey);
    },
  });
  return { send: (commands: EditCommand[]) => mutation.mutate(commands), pending: mutation.isPending, error: mutation.error };
}
