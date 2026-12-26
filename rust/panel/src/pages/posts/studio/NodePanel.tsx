import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Link } from 'react-router-dom';
import { Lock, Upload } from 'lucide-react';
import { filesAdd, type BrakeState, type PostRow } from '@/api/postsPage';
import { ApiError } from '@/api/client';
import { abandonUpload, fileType, forgetUploadKey, renewUploadKey, streamUpload, uploadKeyFor } from '@/api/fileStream';
import { useSession } from '@/auth/useSession';
import { can, canAny } from '@/lib/roles';
import {
  ASPECT_RATIO,
  liveItems,
  stepApprove,
  type Aspect,
  type CoverRef,
  type EditCommand,
  type EditConflict,
  type EditProposal,
  type EditTarget,
  type EditView,
  type GraphKind,
  type MediaRef,
  type StudioGraph,
  type StudioNode,
  type StudioNodeOut,
  type UploadRef,
} from '@/api/postsStudio';
import { RunNowButton } from '@/components/AgentWakeLine';
import { Button, Callout, cn, Skeleton, toast } from '@/components/ui';
import { useNeedWake, useNow } from '@/lib/wake';
import { LIMITS } from '../../content/uploads';
import { DetailPanel, GonePanel, isGone, PanelSkeleton } from '../DetailPanel';
import { closedPlace, withRow, type PostsPlace } from '../location';
import { usePostDetail } from '../queries';
import { addFiles, PickFiles, SendProgress, useSendProgress } from '../SpecialDays';
import { waitSentence } from '../words';
import { AskBox } from './AskBox';
import { Candidates } from './Candidates';
import { ClipList, Poster } from './ClipList';
import { Deliveries } from './Deliveries';
import { CropEditor } from './CropEditor';
import { cropStyle, EditPreview, frameStyle } from './EditPreview';
import { History } from './History';
import { ModelPanel } from './ModelPanel';
import { isBusy, useEditCommands, useStudioNode, useStudioWrite } from './queries';
import { Steps } from './Steps';
import { aspectName, consequenceLines, nodeName, PILL, statusTone, statusWord, whyFallback, whySentence } from './words';

// The node's side panel (design 2026-11-29 §11.4): only what the node has, top to bottom — its
// name and pill with what it waits for and its one action; the preview; its own list (clips,
// candidates, crops, captions); the agent's proposal and a lost change; "Ne değişsin?"; the own-file
// upload and `Bu adımı onayla`; "Nasıl üretildi". A delivered post is the existing post panel.

export interface NodePanelProps {
  projectId: string;
  graph: StudioGraph;
  node: StudioNode;
  rows: readonly PostRow[];
  brake: BrakeState | null;
  place: PostsPlace;
  go: (next: PostsPlace, options?: { replace?: boolean }) => void;
  onClose: () => void;
  onResume: () => void;
  /** The node's own sentence (what it waits for, until when), said again under a request. */
  waitLine?: string | null;
}

/** The store's types and limits for a person's file (§5.6.6), a phone's QuickTime video with them. */
const STREAM_LIMITS: Record<string, number> = { ...LIMITS, 'video/quicktime': 200_000_000 };
const isImage = (type: string) => type.startsWith('image/');

/**
 * What a node takes as the person's own file (`upload::check`, §7.4): anything the store keeps at
 * `source` (a QuickTime video there only), pictures and MP4 at `material`, one picture at `image`
 * and `cover`, and at a branch one picture (a photo's) or one MP4 (a video's).
 */
export function nodeTakes(nodeKey: StudioNode['key'], kind: GraphKind): { fits: (type: string) => boolean; one: boolean } {
  switch (nodeKey) {
    case 'source':
      return { fits: () => true, one: false };
    case 'material':
      return { fits: (m) => isImage(m) || m === 'video/mp4', one: false };
    case 'image':
    case 'cover':
      return { fits: isImage, one: true };
    case 'versions':
      return { fits: kind === 'photo' ? isImage : (m) => m === 'video/mp4', one: true };
    default:
      return { fits: () => false, one: true };
  }
}
const acceptsOf = (nodeKey: StudioNode['key'], kind: GraphKind) => {
  const takes = nodeTakes(nodeKey, kind);
  const types = Object.keys(STREAM_LIMITS).filter((m) => takes.fits(m) && (m !== 'video/quicktime' || nodeKey === 'source'));
  return [...types, ...(types.includes('video/quicktime') ? ['.mov'] : [])].join(',');
};
export const fileFits = (file: File, nodeKey: StudioNode['key'], kind: GraphKind = 'video') => {
  const type = fileType(file);
  // QuickTime is a production's source only (`files_add` refuses it anywhere else).
  if (type === 'video/quicktime' && nodeKey !== 'source') return false;
  const limit = STREAM_LIMITS[type];
  return !!limit && file.size > 0 && file.size <= limit && nodeTakes(nodeKey, kind).fits(type);
};

/** Whether a node's own file names a photo's picture (`upload::check`: the image node and a photo's branch). */
export const takesItem = (nodeKey: StudioNode['key'], kind: GraphKind) => nodeKey === 'image' || (nodeKey === 'versions' && kind === 'photo');

/**
 * What `upload::check` would refuse in `files` for a node, said before a byte is sent: more than
 * one file where one goes (`one_file`), a QuickTime video anywhere but `source` (`source_only`), a
 * type the node does not take (`not_for_node`), a picture to name and none named
 * (`item_required`); `null` when they all go.
 */
export function checkNodeFiles(files: File[], nodeKey: StudioNode['key'], kind: GraphKind, item: string | undefined): 'one_file' | 'source_only' | 'not_for_node' | 'item_required' | null {
  if (nodeTakes(nodeKey, kind).one && files.length > 1) return 'one_file';
  if (nodeKey !== 'source' && files.some((f) => fileType(f) === 'video/quicktime')) return 'source_only';
  if (!files.every((f) => fileFits(f, nodeKey, kind))) return 'not_for_node';
  if (takesItem(nodeKey, kind) && !item) return 'item_required';
  return null;
}

/** How far a node's upload has come: the bytes the server holds of all its files. */
export interface UploadProgress {
  held: number;
  total: number;
}

/**
 * Streams `files` (§5.6.5), one after the other, each under the tab's key for that file (picking
 * it again after a failure or a reload resumes it), and hands them to `content.files_add` for the
 * node the server offered (`UploadRef`, §7.4; a photo's `image` and branch name the `item`).
 * `onProgress` follows the bytes the server holds; `signal` cancels. The files are checked
 * against the node's rules first (`checkNodeFiles`): a refusal comes before any byte is sent.
 */
export async function uploadNodeFiles(
  files: File[],
  target: UploadRef & { item?: string },
  kind: GraphKind,
  options: { onProgress?: (p: UploadProgress) => void; signal?: AbortSignal } = {},
) {
  const nodeKey = target.node_id.split(':')[0] as StudioNode['key'];
  const refused = checkNodeFiles(files, nodeKey, kind, target.item);
  if (refused) {
    const field = refused === 'item_required' ? 'item' : 'file_ids';
    throw new ApiError('VALIDATION', refused, { field, reason: refused === 'item_required' ? 'required' : refused }, 422);
  }
  const total = files.reduce((sum, f) => sum + f.size, 0);
  let done = 0;
  const ids: string[] = [];
  for (const file of files.slice(0, 10)) {
    const out = await streamUpload(file, {
      requestKey: uploadKeyFor(file),
      signal: options.signal,
      onProgress: (held) => options.onProgress?.({ held: done + held, total }),
      // The key held another file: the new one is this file's from now on.
      onKey: (next) => renewUploadKey(file, next),
    });
    forgetUploadKey(file);
    done += file.size;
    ids.push(out.id);
  }
  return filesAdd({
    request_key: crypto.randomUUID(),
    target: { kind: 'node', project_id: target.project_id, node_id: target.node_id, ...(target.item ? { item: target.item } : {}) },
    file_ids: ids,
  });
}

function RunNow() {
  const wake = useNeedWake('content');
  const now = useNow(30_000);
  if (wake?.state !== 'schedule' || !wake.run_now) return null;
  return <RunNowButton run={wake.run_now} now={now} />;
}

/** The waiting or blocked node's one action (§3.5, §11.4 item 1). */
function WhyAction({ projectId, node, place, go, brake, onResume }: Pick<NodePanelProps, 'projectId' | 'node' | 'place' | 'go' | 'brake' | 'onResume'>) {
  const { t } = useTranslation();
  const session = useSession();
  const files = can(session.data, 'materials.work');
  const accounts = canAny(session.data, ['social.work', 'social.manage']);
  const sending = useSendProgress();
  const capture = useStudioWrite(async (picked: File[]) => {
    try {
      return await addFiles(picked, { kind: 'capture', project_id: projectId, request_id: node.why!.facts.request_id! }, sending.start(picked));
    } finally {
      sending.end();
    }
  }, undefined, { projectId, nodeId: node.id });
  const why = node.why;
  if (!why) return null;
  const f = why.facts;
  switch (why.code) {
    case 'agent_late':
      return <RunNow />;
    case 'no_agent':
      return <Button size="sm" asChild><Link to="/agents">{t('postsPage.actions.connectAgent')}</Link></Button>;
    case 'files_permission':
    case 'files_quality':
      return f.material_ids?.[0] && files
        ? <Button size="sm" variant="outline" onClick={() => go({ ...closedPlace(place), files: true, file: f.material_ids![0] })}>{t('postsStudio.panel.openFile')}</Button>
        : null;
    case 'no_account':
    case 'no_account_for_aspect':
    case 'account_unavailable':
    case 'account_paused':
      return accounts ? <Button size="sm" variant="outline" onClick={() => go({ ...closedPlace(place), accounts: true })}>{t('postsPage.actions.connect')}</Button> : null;
    case 'braked':
      return brake?.can_resume ? <Button size="sm" variant="outline" onClick={onResume}>{t('postsPage.actions.resume')}</Button> : null;
    case 'capture':
      return f.request_id && files
        ? <PickFiles label={t('postsPage.actions.addFile')} loading={capture.isPending} onFiles={(picked) => capture.mutate(picked)} progress={{ percent: sending.percent, cancel: () => { sending.cancel(); capture.reset(); } }} />
        : null;
    default:
      return null;
  }
}

/** Which node shows a proposal or a lost change (§4.5, §4.4): captions and the voice on `voice`, the cover on `cover`, the items on `edit` / `image`. */
function ownsTarget(nodeKey: StudioNode['key'], target: EditTarget): boolean {
  if (target.kind === 'cue' || target.kind === 'overlay' || target.kind === 'voice') return nodeKey === 'voice';
  if (target.kind === 'cover') return nodeKey === 'cover';
  return nodeKey === 'edit' || nodeKey === 'image';
}

function ProposalBox({ proposal, canEdit, send }: { proposal: EditProposal; canEdit: boolean; send: (c: EditCommand[]) => void }) {
  const { t } = useTranslation();
  return (
    <div data-proposal={proposal.id} className="flex flex-wrap items-center gap-2 rounded-lg bg-info-subtle px-3.5 py-3 text-sm">
      <p className="min-w-0 flex-[1_1_12rem] font-medium [overflow-wrap:anywhere]">{t('postsStudio.proposal.lead')} {proposal.reason}</p>
      {canEdit && (
        <div className="flex gap-2">
          <Button size="sm" onClick={() => send([{ op: 'proposal_accept', proposal: proposal.id }])}>{t('postsStudio.proposal.apply')}</Button>
          <Button size="sm" variant="outline" onClick={() => send([{ op: 'proposal_dismiss', proposal: proposal.id }])}>{t('postsStudio.proposal.dismiss')}</Button>
        </div>
      )}
    </div>
  );
}

function ConflictBox({ conflict, canEdit, send }: { conflict: EditConflict; canEdit: boolean; send: (c: EditCommand[]) => void }) {
  const { t } = useTranslation();
  const what = conflict.snapshot.label ?? conflict.snapshot.text ?? '';
  // A trim or source a re-plan broke cannot come back (`not_keepable`): it can only be dropped.
  const keepable = conflict.cause !== 'range';
  return (
    <div data-conflict={conflict.id} className="flex flex-wrap items-center gap-2 rounded-lg border border-warning/40 bg-warning-subtle px-3.5 py-3 text-sm">
      <p className="min-w-0 flex-[1_1_12rem] [overflow-wrap:anywhere]">
        <span className="font-medium">{keepable ? t('postsStudio.conflict.lead') : t('postsStudio.conflict.range')}</span>{what ? ` · ${what}` : ''}
      </p>
      {canEdit && (
        <div className="flex gap-2">
          {keepable && <Button size="sm" onClick={() => send([{ op: 'conflict_keep', override: conflict.id }])}>{t('postsStudio.conflict.keep')}</Button>}
          <Button size="sm" variant={keepable ? 'outline' : 'primary'} onClick={() => send([{ op: 'conflict_drop', override: conflict.id }])}>{t('postsStudio.conflict.drop')}</Button>
        </div>
      )}
    </div>
  );
}

/**
 * A caption or the narration, typed into freely: what the person types stays on screen through a
 * refusal or an agent's change read meanwhile (they are told, and leaving the field again sends
 * it), and it is saved when the field is left or the panel closes (§11.4 item 3).
 */
function DraftText({ value, canEdit, onSave, ...field }: {
  value: string;
  canEdit: boolean;
  /** Sends `text` over `seen`, the server's text the person typed over. */
  onSave: (text: string, seen: string) => void;
} & Omit<React.TextareaHTMLAttributes<HTMLTextAreaElement>, 'value' | 'onChange' | 'onBlur' | 'readOnly'>) {
  const [draft, setDraft] = useState(value);
  // Once typed into, the field keeps the person's text (a person's text is locked, so the agent
  // does not change it after); before, the server's text shows as it comes.
  const typed = useRef(false);
  const sent = useRef<string | null>(null);
  useEffect(() => {
    if (!typed.current) setDraft(value);
    // Only a new server value is news here.
  }, [value]);
  const save = (text: string, seen: string) => {
    sent.current = text;
    onSave(text, seen);
  };
  const latest = useRef({ draft, value, canEdit, save });
  latest.current = { draft, value, canEdit, save };
  // Closing the panel saves what was typed and never sent.
  useEffect(() => () => {
    const l = latest.current;
    if (l.canEdit && typed.current && l.draft !== l.value && l.draft !== sent.current) l.save(l.draft, l.value);
  }, []);
  return (
    <textarea
      {...field}
      value={draft}
      readOnly={!canEdit}
      onChange={(e) => { typed.current = true; setDraft(e.target.value); }}
      onBlur={() => { if (canEdit && typed.current && draft !== value) save(draft, value); }}
    />
  );
}

/** The captions and the narration text, inline rows saved when the field is left (§11.4 item 3). */
function Captions({ edit, canEdit, send }: { edit: EditView; canEdit: boolean; send: (c: EditCommand[]) => void }) {
  const { t } = useTranslation();
  const row = 'w-full min-w-0 rounded-md border border-input bg-background px-3 py-2 text-base sm:text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring';
  return (
    <section aria-label={t('postsStudio.captions.label')} className="space-y-2">
      {edit.captions.length > 0 && (
        <ol className="space-y-1.5">
          {edit.captions.map((c, i) => (
            <li key={c.id} className="flex items-start gap-2">
              <span className="mt-2.5 w-10 shrink-0 text-xs tabular-nums text-muted-foreground">{t('postsStudio.captions.at', { s: Math.floor(c.start_ms / 1000) })}</span>
              <DraftText
                aria-label={t('postsStudio.captions.cue', { n: i + 1 })}
                className={cn(row, 'min-h-11 resize-y')}
                rows={1}
                maxLength={200}
                value={c.text}
                canEdit={canEdit}
                onSave={(text, seen) => send([{ op: 'caption_edit', target: { kind: 'cue', id: c.id }, text, expect: seen }])}
              />
              {c.locked && <Lock aria-hidden="true" className="mt-3 h-3.5 w-3.5 shrink-0 text-warning" />}
            </li>
          ))}
        </ol>
      )}
      {edit.voice && (
        <label className="block space-y-1 text-sm">
          <span className="font-medium">{t('postsStudio.captions.voice')}</span>
          <DraftText
            className={cn(row, 'min-h-24')}
            maxLength={5000}
            value={edit.voice.text}
            canEdit={canEdit}
            onSave={(text, seen) => send([{ op: 'caption_edit', target: { kind: 'voice' }, text, expect: seen }])}
          />
        </label>
      )}
      {edit.music && edit.music.source !== 'none' && <p className="text-sm text-muted-foreground">{t('postsStudio.captions.music', { label: edit.music.label })}</p>}
    </section>
  );
}

/** A still of a photo item for an aspect: its render when there is one, else the crop over the pick, at once (§6.2). */
function Still({ edit, media, itemId, aspect }: { edit: EditView; media: Record<string, MediaRef>; itemId: string; aspect: Aspect }) {
  const item = edit.items.find((i) => i.id === itemId);
  const render = edit.renders[`${aspect}:${itemId}`];
  const renderUrl = render ? media[render.material_id]?.url : null;
  const pick = item?.candidates.find((c) => c.id === item.pick);
  const url = renderUrl ?? (pick ? media[pick.material_id]?.url : null);
  // An address that does not load (a file gone from the store) shows the empty still, never a broken image.
  const [failed, setFailed] = useState<string | null>(null);
  return (
    <span className="relative block overflow-hidden rounded-lg bg-surface-muted" style={{ aspectRatio: String(ASPECT_RATIO[aspect]), width: ASPECT_RATIO[aspect] < 1 ? '96px' : '120px' }}>
      {url && failed !== url && <img alt="" src={url} onError={() => setFailed(url)} style={renderUrl ? { position: 'absolute', inset: 0, width: '100%', height: '100%', objectFit: 'cover' } : cropStyle(item?.frames[aspect])} />}
    </span>
  );
}

function Files({ detail }: { detail: StudioNodeOut }) {
  const { t } = useTranslation();
  if (!detail.files.length) return null;
  return (
    <ul className="grid grid-cols-3 gap-2">
      {detail.files.map((id) => {
        const ref = detail.media[id];
        return (
          <li key={id} className="space-y-1">
            <Poster media={ref} className="aspect-square w-full" />
            {/* Who added it; a file the server itself made (`system`, a render) names no one. */}
            {(ref?.by === 'person' || ref?.by === 'agent') && (
              <span className={cn('inline-flex rounded-full px-2 py-0.5 text-[11px] font-semibold', ref.by === 'person' ? PILL.amber : PILL.grey)}>
                {ref.by === 'person' ? t('postsStudio.panel.youAdded') : t('postsStudio.clip.agent')}
              </span>
            )}
          </li>
        );
      })}
    </ul>
  );
}

/** A delivered post: the existing post panel over `content.post_get` (§3.3, P9). */
function PublishRowPanel({ graph, node, rows, brake, place, go, onClose, onResume }: NodePanelProps) {
  const detail = usePostDetail(node.row_id ?? undefined);
  const row = rows.find((r) => r.id === node.row_id) ?? detail.data?.row;
  if (!row) {
    if (detail.isError) return <GonePanel onClose={onClose} />;
    return <PanelSkeleton />;
  }
  if (isGone(detail.data, detail.error)) return <GonePanel onClose={onClose} />;
  return (
    <DetailPanel
      row={row}
      detail={detail.data}
      detailError={detail.error}
      brake={brake}
      onResumeAll={onResume}
      onAccounts={() => go({ ...closedPlace(place), accounts: true })}
      onTiktok={(slot) => go({ ...closedPlace(place), tiktok: slot })}
      onSelect={(rowId) => {
        const other = graph.nodes.find((n) => n.row_id === rowId);
        go(other ? { ...closedPlace(place), node: other.id } : withRow({}, rowId));
      }}
      onClose={onClose}
      onRetry={() => void detail.refetch()}
    />
  );
}

/** The node's body by its key, over its read. */
function Body({ props, detail }: { props: NodePanelProps; detail: StudioNodeOut }) {
  const { t, i18n } = useTranslation();
  const { projectId, graph, node, go, place } = props;
  const kind = graph.kind === 'photo' ? 'photo' : 'video';
  const edit = detail.edit;
  const commands = node.actions.commands;
  const canEdit = !!commands && !!edit;
  const { send } = useEditCommands(projectId, node.id);
  const [aspect, setAspect] = useState<Aspect>(node.aspect ?? edit?.aspects[0] ?? graph.aspects[0] ?? '9x16');
  const [framing, setFraming] = useState<string | null>(null);
  const firstItem = edit ? liveItems(edit)[0]?.id ?? edit.items[0]?.id : undefined;
  const [selectedItem, setSelectedItem] = useState<string | undefined>(firstItem);
  const item = edit?.items.find((i) => i.id === (selectedItem ?? firstItem));
  // The image node's own photo goes to the picture shown; a photo branch's, to the still picked.
  const upload = useNodeUpload(props, node.key === 'image' ? item?.id : undefined);
  const aspects = edit?.aspects.length ? edit.aspects : graph.aspects;
  const proposals = edit ? edit.proposals.filter((p) => ownsTarget(node.key, p.target)) : [];
  const conflicts = edit ? edit.conflicts.filter((c) => ownsTarget(node.key, c.target)) : [];
  const editable = node.actions.edit_text?.steps ?? [];
  // A delivered production's posts are taken back by a change here (§7.7): said once, above every
  // control that makes one (the lists, the steps, the cover, the upload).
  const consequence = canEdit || editable.length > 0 || upload.offered ? consequenceLines(t, graph.consequence, i18n.language) : [];
  const steps = detail.steps.length > 0 && <Steps projectId={projectId} nodeId={node.id} steps={detail.steps} editable={editable} />;
  // A production composed without a document (§2.3, §10.7): its branches and its picture show the
  // package's composed materials, and nothing is edited by hand.
  const files = <Files detail={detail} />;
  const framed = framing ? edit?.items.find((i) => i.id === framing) : undefined;

  let main: React.ReactNode = null;
  switch (node.key) {
    case 'source':
    case 'material':
      main = <>{<Files detail={detail} />}{steps}</>;
      break;
    case 'idea':
    case 'script':
    case 'text':
      main = steps;
      break;
    case 'edit':
      main = edit ? (
        <>
          <EditPreview edit={edit} media={detail.media} aspect={aspect} aspects={aspects} onAspect={setAspect} />
          {framed && framed.material_id && (
            <section aria-label={t('postsStudio.crop.label', { aspect: aspectName(t, aspect) })} className="space-y-2">
              <CropEditor
                media={detail.media[framed.material_id]}
                aspect={aspect}
                crop={framed.frames[aspect]}
                disabled={!canEdit}
                onCommit={(crop) => send([{ op: 'frame_set', item: framed.id, aspect, crop, expect: framed.frames[aspect] ?? null }])}
              />
              <Button size="sm" variant="ghost" onClick={() => setFraming(null)}>{t('postsStudio.panel.close')}</Button>
            </section>
          )}
          <ClipList edit={edit} media={detail.media} choices={detail.choices} kind="video" canEdit={canEdit} send={send} onFrame={canEdit ? setFraming : undefined} />
        </>
      ) : <>{files}{steps}</>;
      break;
    case 'voice':
      main = edit ? (
        <>
          <EditPreview edit={edit} media={detail.media} aspect={aspect} aspects={aspects} onAspect={setAspect} />
          <Captions edit={edit} canEdit={canEdit} send={send} />
        </>
      ) : <>{files}{steps}</>;
      break;
    case 'cover': {
      const cover = edit?.renders[`cover:${aspect}`];
      const coverUrl = cover ? detail.media[cover.material_id]?.url : null;
      main = edit ? (
        <>
          {coverUrl && (
            <span className="relative mx-auto block overflow-hidden rounded-lg bg-surface-muted" style={frameStyle(aspect)}>
              {/* A cover that does not load leaves the empty frame, never a broken image. */}
              <img alt="" src={coverUrl} className="absolute inset-0 h-full w-full object-cover" onError={(e) => { e.currentTarget.style.display = 'none'; }} />
            </span>
          )}
          <EditPreview
            edit={edit}
            media={detail.media}
            aspect={aspect}
            aspects={aspects}
            onAspect={setAspect}
            onCover={canEdit ? (itemId, atMs) => send([{ op: 'cover_set', cover: { item: itemId, at_ms: Math.round(atMs) }, expect: edit.cover ? coverRef(edit.cover) : null }]) : undefined}
          />
        </>
      ) : files;
      break;
    }
    case 'image':
      main = edit ? (
        <>
          {edit.items.length > 1 && <ClipList edit={edit} media={detail.media} choices={detail.choices} kind="photo" canEdit={canEdit} send={send} selected={item?.id} onSelect={setSelectedItem} />}
          {item && <Candidates item={item} media={detail.media} canEdit={canEdit} send={send} />}
          {item && (
            <section aria-label={t('postsStudio.formats')} className="space-y-2">
              <h3 className="text-[15px] font-semibold">{t('postsStudio.formats')}</h3>
              <div role="group" aria-label={t('postsStudio.preview.aspect')} className="flex flex-wrap gap-1.5">
                {aspects.map((x) => {
                  const mine = item.locked.includes(`frame.${x}`);
                  return (
                    <button key={x} type="button" aria-pressed={x === aspect} onClick={() => setAspect(x)}
                      className="inline-flex min-h-9 items-center gap-1 rounded-full border border-border px-3 text-[13px] font-medium aria-pressed:border-primary aria-pressed:bg-primary aria-pressed:text-primary-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring">
                      {mine && <Lock aria-hidden="true" className="h-3 w-3" />}
                      {aspectName(t, x)} · {mine ? t('postsStudio.crop.person') : t('postsStudio.crop.agent')}
                    </button>
                  );
                })}
              </div>
              {(() => {
                const pick = item.candidates.find((c) => c.id === item.pick);
                return pick ? (
                  <CropEditor
                    key={`${item.id}:${aspect}`}
                    media={detail.media[pick.material_id]}
                    aspect={aspect}
                    crop={item.frames[aspect]}
                    disabled={!canEdit}
                    onCommit={(crop) => send([{ op: 'frame_set', item: item.id, aspect, crop, expect: item.frames[aspect] ?? null }])}
                  />
                ) : null;
              })()}
            </section>
          )}
        </>
      ) : <>{files}{steps}</>;
      break;
    case 'versions':
      main = (
        <>
          {edit && kind === 'video' && (
            <EditPreview edit={edit} media={detail.media} aspect={node.aspect ?? aspect} aspects={[node.aspect ?? aspect]} onAspect={() => {}} />
          )}
          {edit && kind === 'photo' && node.aspect && (
            <ul className="flex flex-wrap gap-2">
              {liveItems(edit).map((i, n) => (
                <li key={i.id} className="flex flex-col items-start gap-1">
                  <Still edit={edit} media={detail.media} itemId={i.id} aspect={node.aspect!} />
                  {/* Each picture takes its own file for this format (`item`, §7.4). */}
                  {upload.offered && (
                    <Button size="sm" variant="ghost" className="px-1.5" loading={upload.pending} aria-label={t('postsStudio.upload.forItem', { n: n + 1 })} title={t('postsStudio.upload.forItem', { n: n + 1 })} onClick={() => upload.pick(i.id)}>
                      <Upload aria-hidden="true" className="h-4 w-4" />
                    </Button>
                  )}
                </li>
              ))}
            </ul>
          )}
          {!edit && files}
          {steps}
        </>
      );
      break;
    case 'publish':
      main = (
        <ul className="space-y-1.5">
          {(node.accounts ?? []).length === 0 && <li className="text-sm text-muted-foreground">{t('postsStudio.panel.noAccounts')}</li>}
          {(node.accounts ?? []).map((a) => (
            <li key={a.capability_id} className="flex flex-wrap items-center gap-2 text-sm">
              <span className="font-medium">{a.name}</span>
              {a.requires_human_approval && <span className={cn('rounded-full px-2 py-0.5 text-xs font-semibold', PILL.grey)}>{t('postsStudio.panel.approval')}</span>}
            </li>
          ))}
        </ul>
      );
      break;
    case 'model':
      main = detail.model ? (
        <ModelPanel projectId={projectId} node={node} model={detail.model} onSettings={() => go({ ...closedPlace(place), settings: true, section: 'models' })} />
      ) : null;
      break;
    default:
      main = null;
  }

  return (
    <>
      {consequence.map((line) => <p key={line} data-testid="node-consequence" className="text-sm text-muted-foreground">{line}</p>)}
      {main}
      <Deliveries projectId={projectId} node={node} items={detail.deliveries ?? []} media={detail.media} canAsk={graph.nodes.some((n) => n.actions.ask)} />
      {conflicts.map((c) => <ConflictBox key={c.id} conflict={c} canEdit={canEdit} send={send} />)}
      {proposals.map((p) => <ProposalBox key={p.id} proposal={p} canEdit={canEdit} send={send} />)}
      {node.actions.ask && node.key !== 'publish' && node.key !== 'model' && (
        <AskBox projectId={projectId} node={node} requests={detail.requests} consequence={graph.consequence} sayConsequence={!consequence.length} waitLine={props.waitLine ?? null} />
      )}
      <Actions props={props} item={node.key === 'image' ? item?.id : undefined} upload={upload} perItem={node.key === 'versions' && kind === 'photo'} />
      {node.key !== 'publish' && node.key !== 'model' && <History items={detail.history} cost={node.cost} total={detail.total} />}
    </>
  );
}

/** The cover as a command names it (the merged view's lock left out). */
const coverRef = (cover: CoverRef): CoverRef => ('item' in cover ? { item: cover.item, at_ms: cover.at_ms } : { material_id: cover.material_id });

/**
 * A node's own-file upload (§7.4, §11.4 item 6): one hidden input, picked for the node or for one
 * picture of it; the files are checked against the node's rules before a byte goes (the refusal in
 * the person's words), then stream with their progress and `Vazgeç`, which stops them and gives
 * their staged bytes up (§5.6.5).
 */
function useNodeUpload(props: NodePanelProps, shownItem?: string) {
  const { t } = useTranslation();
  const { graph, node, projectId } = props;
  const input = useRef<HTMLInputElement>(null);
  const forItem = useRef<string | undefined>(undefined);
  const [progress, setProgress] = useState<UploadProgress | null>(null);
  const stopper = useRef<AbortController | null>(null);
  const picked = useRef<File[]>([]);
  const upload = useStudioWrite(
    async ({ files, item }: { files: File[]; item?: string }) => {
      const controller = new AbortController();
      stopper.current = controller;
      picked.current = files;
      try {
        return await uploadNodeFiles(files, { ...node.actions.upload!, ...(item ? { item } : {}) }, graph.kind, { onProgress: setProgress, signal: controller.signal });
      } finally {
        setProgress(null);
        stopper.current = null;
        picked.current = [];
      }
    },
    () => { toast.success(t('postsStudio.upload.done')); },
    { projectId, nodeId: node.id, delivered: graph.delivered },
  );
  const cancel = () => {
    stopper.current?.abort();
    for (const f of picked.current) abandonUpload(f);
  };
  const one = nodeTakes(node.key, graph.kind).one;
  const percent = progress && progress.total ? Math.floor((progress.held / progress.total) * 100) : 0;
  return {
    offered: !!node.actions.upload,
    pending: upload.isPending,
    /** Opens the picker for the node, or for picture `item` of it. */
    pick(item?: string) {
      forItem.current = item;
      input.current?.click();
    },
    element: node.actions.upload ? (
      <>
        <input
          ref={input}
          type="file"
          multiple={!one}
          accept={acceptsOf(node.key, graph.kind)}
          className="sr-only"
          tabIndex={-1}
          aria-hidden="true"
          data-testid="node-upload"
          onChange={(e) => {
            const files = Array.from(e.target.files ?? []);
            e.target.value = '';
            if (!files.length) return;
            const item = forItem.current ?? shownItem;
            const refused = checkNodeFiles(files, node.key, graph.kind, item);
            if (refused) {
              toast.error(t(`postsStudio.refusals.${refused}`));
              return;
            }
            upload.mutate({ files, ...(item ? { item } : {}) });
          }}
        />
        {progress && (
          <div role="status" data-testid="node-upload-progress" className="flex basis-full items-center gap-2 text-sm">
            <span role="progressbar" aria-label={t('postsStudio.upload.progress', { n: percent })} aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent} className="relative h-1.5 min-w-0 flex-1 overflow-hidden rounded-full bg-surface-muted">
              <span className="absolute inset-y-0 start-0 bg-primary" style={{ width: `${percent}%` }} />
            </span>
            <span className="shrink-0 tabular-nums text-muted-foreground">{t('postsStudio.upload.progress', { n: percent })}</span>
            <Button size="sm" variant="ghost" onClick={cancel}>{t('postsStudio.upload.cancel')}</Button>
          </div>
        )}
      </>
    ) : null,
  };
}
type NodeUpload = ReturnType<typeof useNodeUpload>;

/**
 * The two quiet buttons of a node (§11.4 item 6): the own-file upload by node (a photo branch's
 * pictures each have their own, by the still), `Bu adımı onayla`.
 */
function Actions({ props, item, upload, perItem }: { props: NodePanelProps; item?: string; upload: NodeUpload; perItem: boolean }) {
  const { t } = useTranslation();
  const { projectId, graph, node } = props;
  const approve = useStudioWrite(() => stepApprove(projectId, node.id, node.actions.approve!.fingerprint), () => { toast.success(t('postsStudio.approved')); }, { projectId, nodeId: node.id });
  if (!upload.offered && !node.actions.approve) return null;
  const label = node.key === 'versions'
    ? (graph.kind === 'photo' ? t('postsStudio.upload.photo') : t('postsStudio.upload.edit'))
    : node.key === 'image' ? t('postsStudio.upload.photo') : t('postsStudio.upload.file');
  const gate = node.status === 'person_turn' && node.why?.code === 'step_approval';
  return (
    <div className="flex flex-wrap gap-2">
      {upload.offered && !perItem && <Button size="sm" variant="outline" loading={upload.pending} onClick={() => upload.pick(item)}>{label}</Button>}
      {node.actions.approve && (
        <Button size="sm" variant={gate ? 'primary' : 'outline'} loading={approve.isPending} onClick={() => approve.mutate(undefined)}>{t('postsStudio.approve')}</Button>
      )}
      {upload.element}
    </div>
  );
}

/** The node panel (§11.4): the head, then the body once the node's read answers. */
export function NodePanel(props: NodePanelProps) {
  if (props.node.key === 'publish' && props.node.row_id) return <PublishRowPanel {...props} />;
  return <StageNodePanel {...props} />;
}

function StageNodePanel(props: NodePanelProps) {
  const { t, i18n } = useTranslation();
  const language = i18n.language;
  const { graph, node, projectId } = props;
  const detail = useStudioNode(projectId, node.id, isBusy(graph));
  const name = nodeName(t, node, graph.kind, props.rows.find((r) => r.id === node.row_id));
  const pill = statusWord(t, node);
  // A reason this panel does not know still says something plain (`whyFallback`).
  const sentence = whySentence(t, node.why, graph.kind, language, (code, why) => waitSentence(t, { code, since: '', facts: why.facts }, null, null, language)) ?? whyFallback(t, node);
  const blocked = node.status === 'blocked';
  // The node's own read is the fresher where both say it (its actions carry its preconditions).
  const live = detail.data?.node ?? node;
  // An opened node takes the focus to its panel, past the canvas and its buttons (§11.4).
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => { heading.current?.focus({ preventScroll: true }); }, [node.id]);
  return (
    <div className="flex min-w-0 flex-col gap-4" data-panel-node={node.id}>
      <header className="space-y-2">
        <div className="flex flex-wrap items-center gap-2">
          <h2 ref={heading} tabIndex={-1} className="text-[17px] font-bold leading-snug focus-visible:outline-none">{name}</h2>
          <span data-testid="node-pill" className={cn('inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-xs font-semibold', PILL[statusTone(node)])}>
            {node.locked && <Lock aria-hidden="true" className="h-3 w-3" />}
            {pill}
          </span>
        </div>
        {node.line && node.key !== 'model' && <p className="text-sm text-muted-foreground [overflow-wrap:anywhere]">{node.line}</p>}
        {sentence && (
          <div className={cn('flex flex-wrap items-center gap-2 rounded-lg border px-3 py-2.5 text-sm', blocked ? 'border-danger/40 bg-danger-subtle' : 'border-border bg-surface-muted')}>
            <p data-testid="node-why" className="min-w-0 flex-[1_1_12rem]">{sentence}</p>
            <WhyAction {...props} />
          </div>
        )}
      </header>
      {detail.isLoading ? (
        <div className="space-y-3" aria-hidden="true"><Skeleton className="aspect-video w-full rounded-lg" /><Skeleton className="h-16 w-full" /></div>
      ) : detail.isError ? (
        <Callout tone="danger">
          <p>{t('postsStudio.panel.loadError')}</p>
          <Button className="mt-2" size="sm" variant="outline" onClick={() => void detail.refetch()}>{t('common.retry')}</Button>
        </Callout>
      ) : detail.data ? (
        <Body props={{ ...props, node: live, waitLine: sentence }} detail={detail.data} />
      ) : null}
    </div>
  );
}
