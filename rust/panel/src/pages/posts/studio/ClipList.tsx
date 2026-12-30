import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';
import { useTranslation } from 'react-i18next';
import * as RadixSlider from '@radix-ui/react-slider';
import { ArrowDown, ArrowUp, Clapperboard, GripVertical, Image as ImageIcon, Lock, MoreHorizontal, X } from 'lucide-react';
import { itemTarget, type EditCommand, type EditItem, type EditView, type LockField, type MediaRef, type StudioKind } from '@/api/postsStudio';
import {
  Button,
  cn,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
  IconButton,
} from '@/components/ui';
import { clock, PILL } from './words';

// The clip list (design 2026-11-29 §11.5, D34): plain own components over Radix parts. One row per
// item of the merged view: its poster, its label, where it sits in the output, who made it as it
// is, a two-thumb slider for its head and tail, move up and down (buttons, the arrow keys on the
// handle, or dragging the handle), remove and `Geri al`, replace, and `Kilidi aç`. Every change is
// one `content.edit_command` with the values the person saw, shown at once.

/** Who the row is as it stands (§11.5): the person's override wins, the agent's otherwise. */
export function maker(item: EditItem): 'replaced' | 'trimmed' | 'moved' | 'agent' {
  const has = (f: LockField) => item.locked.includes(f);
  if (has('material') || has('pick')) return 'replaced';
  if (has('in_ms') || has('out_ms')) return 'trimmed';
  if (has('after') || has('insert')) return 'moved';
  return 'agent';
}

/** The fields the person holds on an item that `Kilidi aç` gives back (a removal is undone by `Geri al`). */
const unlockable = (item: EditItem) => item.locked.filter((f) => f !== 'removed' && f !== 'insert');

/** A small still of a file: a video's frame at `atMs`, an image, or the kind's icon. */
export function Poster({ media, atMs = 0, className }: { media: MediaRef | undefined; atMs?: number; className?: string }) {
  // The address that failed to load: a newer one (signed again) is tried.
  const [failedUrl, setFailedUrl] = useState<string | null>(null);
  const failed = !!media?.url && failedUrl === media.url;
  const setFailed = () => setFailedUrl(media?.url ?? null);
  const box = cn('relative flex shrink-0 items-center justify-center overflow-hidden rounded-md bg-surface-muted', className ?? 'h-10 w-16');
  if (!media?.url || failed) {
    const Icon = media?.mime.startsWith('video/') ? Clapperboard : ImageIcon;
    return <span className={box}><Icon aria-hidden="true" className="h-4 w-4 text-muted-foreground" /></span>;
  }
  return (
    <span className={box}>
      {media.mime.startsWith('video/') ? (
        <video aria-hidden="true" src={`${media.url}#t=${(atMs / 1000).toFixed(1)}`} preload="metadata" muted playsInline className="h-full w-full object-cover" onError={setFailed} />
      ) : (
        <img alt="" src={media.url} className="h-full w-full object-cover" loading="lazy" decoding="async" onError={setFailed} />
      )}
    </span>
  );
}

function TrimSlider({ item, duration, label, disabled, onCommit }: { item: EditItem; duration: number; label: string; disabled: boolean; onCommit: (inMs: number, outMs: number) => void }) {
  const { t } = useTranslation();
  const [value, setValue] = useState<number[]>([item.in_ms, item.out_ms]);
  useEffect(() => setValue([item.in_ms, item.out_ms]), [item.in_ms, item.out_ms]);
  const thumb = 'block h-5 w-5 rounded-full border-2 border-primary bg-surface shadow-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-1 focus-visible:ring-offset-background';
  return (
    <div role="group" aria-label={`${label}: ${t('postsStudio.clip.range')}`} className="basis-full px-1 pt-1">
      <RadixSlider.Root
        value={value}
        min={0}
        max={duration}
        step={100}
        minStepsBetweenThumbs={1}
        disabled={disabled}
        onValueChange={setValue}
        onValueCommit={(v) => onCommit(v[0], v[1])}
        className="relative flex h-6 w-full touch-none select-none items-center"
      >
        <RadixSlider.Track className="relative h-1.5 w-full grow overflow-hidden rounded-full bg-surface-muted">
          <RadixSlider.Range className="absolute h-full bg-primary" />
        </RadixSlider.Track>
        <RadixSlider.Thumb aria-label={t('postsStudio.clip.head')} aria-valuetext={clock(value[0])} className={thumb} />
        <RadixSlider.Thumb aria-label={t('postsStudio.clip.tail')} aria-valuetext={clock(value[1])} className={thumb} />
      </RadixSlider.Root>
    </div>
  );
}

export interface ClipListProps {
  edit: EditView;
  media: Record<string, MediaRef>;
  /** The area's materials an item may be replaced with. */
  choices: string[];
  kind: StudioKind;
  /** The viewer may change the document (`actions.commands`). */
  canEdit: boolean;
  send: (commands: EditCommand[]) => void;
  /** Video: opens the framing of an item for the previewed aspect. */
  onFrame?: (item: string) => void;
  /** Photo: the item whose candidates and crops show. */
  selected?: string;
  onSelect?: (item: string) => void;
}

export function ClipList({ edit, media, choices, kind, canEdit, send, onFrame, selected, onSelect }: ClipListProps) {
  const { t } = useTranslation();
  // A clip whose material is gone is not shown (§4.3); the removed ones stay for `Geri al`.
  const items = edit.items.filter((i) => !i.missing);
  const list = useRef<HTMLOListElement>(null);
  const [drag, setDrag] = useState<{ id: string; from: number; over: number } | null>(null);
  const [replacing, setReplacing] = useState<EditItem | null>(null);
  const photo = kind === 'photo';

  // Where each live item sits in the output (`0:04–0:11`).
  const starts = new Map<string, number>();
  let at = 0;
  for (const item of items) {
    if (item.removed) continue;
    starts.set(item.id, at);
    at += Math.max(0, item.out_ms - item.in_ms);
  }

  /** The live item before `id` in `list` (the merged view leaves the removed out): `null` first. */
  const liveBefore = (list: EditItem[], id: string) => {
    const live = list.filter((i) => !i.removed);
    const at = live.findIndex((i) => i.id === id);
    return at > 0 ? live[at - 1].id : null;
  };
  /**
   * Moves the item at `from` so it stands at `to` of the list without it: `after` is the live item
   * it then follows, `expect` the one it follows now, as the merged view has them.
   */
  const moveTo = (from: number, to: number) => {
    if (to === from || to < 0 || to >= items.length) return;
    const item = items[from];
    const next = items.filter((_, i) => i !== from);
    next.splice(to, 0, item);
    const after = liveBefore(next, item.id);
    const expect = liveBefore(items, item.id);
    if (after === expect) return;
    send([{ op: 'move', item: item.id, after, expect }]);
  };
  /** One step up or down among the live rows (a removed row is passed over). */
  const stepTo = (from: number, dir: -1 | 1) => {
    let to = from + dir;
    while (to >= 0 && to < items.length && items[to].removed) to += dir;
    moveTo(from, to);
  };
  // A row moved by the keyboard keeps the focus on its handle wherever it lands.
  const refocus = useRef<string | null>(null);
  useEffect(() => {
    const id = refocus.current;
    if (!id) return;
    refocus.current = null;
    list.current?.querySelector<HTMLButtonElement>(`[data-handle="${id}"]`)?.focus();
  }, [items]);
  const live = items.filter((i) => !i.removed);
  const label = (index: number) => (photo ? t('postsStudio.items.item', { n: index + 1 }) : t('postsStudio.clip.n', { n: index + 1 }));

  const startDrag = (e: ReactPointerEvent<HTMLButtonElement>, id: string, from: number) => {
    if (!canEdit || e.button !== 0) return;
    e.currentTarget.setPointerCapture?.(e.pointerId);
    setDrag({ id, from, over: from });
  };
  const moveDrag = (e: ReactPointerEvent<HTMLButtonElement>) => {
    if (!drag || !list.current) return;
    const rows = Array.from(list.current.children) as HTMLElement[];
    // The row the pointer is above the middle of; past the last row, the end.
    let over = rows.length;
    for (let i = 0; i < rows.length; i += 1) {
      const r = rows[i].getBoundingClientRect();
      if (e.clientY < r.top + r.height / 2) { over = i; break; }
    }
    if (over !== drag.over) setDrag({ ...drag, over });
  };
  const endDrag = () => {
    // Below its own place the dragged row's slot closes up: one less among the others.
    if (drag) moveTo(drag.from, drag.over > drag.from ? drag.over - 1 : drag.over);
    setDrag(null);
  };

  return (
    <section aria-label={photo ? t('postsStudio.items.label') : t('postsStudio.clip.list')} className="space-y-2">
      <ol ref={list} className="space-y-2">
        {items.map((item, index) => {
          const name = label(index);
          const source = item.material_id ? media[item.material_id] : undefined;
          const pick = photo ? item.candidates.find((c) => c.id === item.pick) : undefined;
          const poster = photo ? (pick ? media[pick.material_id] : undefined) : source;
          const start = starts.get(item.id) ?? 0;
          const who = maker(item);
          const locks = unlockable(item);
          const duration = source?.duration_ms ?? null;
          const isSelected = photo && selected === item.id;
          return (
            <li
              key={item.id}
              data-item={item.id}
              data-removed={item.removed || undefined}
              className={cn(
                'flex min-w-0 flex-wrap items-center gap-2 rounded-lg border bg-surface p-2',
                isSelected ? 'border-primary' : 'border-border',
                drag?.over === index && drag.from !== index && 'ring-2 ring-primary/40',
                item.removed && 'bg-surface-muted',
              )}
            >
              {canEdit && !item.removed && (
                <button
                  type="button"
                  aria-label={`${name}: ${t('postsStudio.clip.drag')}`}
                  className="flex min-h-11 w-8 shrink-0 cursor-grab touch-none items-center justify-center rounded-md text-muted-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                  onPointerDown={(e) => startDrag(e, item.id, index)}
                  onPointerMove={moveDrag}
                  onPointerUp={endDrag}
                  onPointerCancel={() => setDrag(null)}
                  data-handle={item.id}
                  onKeyDown={(e) => {
                    if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
                    e.preventDefault();
                    refocus.current = item.id;
                    stepTo(index, e.key === 'ArrowUp' ? -1 : 1);
                  }}
                >
                  <GripVertical aria-hidden="true" className="h-4 w-4" />
                </button>
              )}
              <Poster media={poster} atMs={item.in_ms} />
              <div className="min-w-0 flex-[1_1_8rem]">
                {photo && onSelect ? (
                  <button type="button" aria-pressed={isSelected} className="block max-w-full truncate rounded text-start text-sm font-medium focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" onClick={() => onSelect(item.id)}>
                    {name}{item.label ? ` · ${item.label}` : ''}
                  </button>
                ) : (
                  <p className={cn('truncate text-sm font-medium', item.removed && 'line-through')}>{item.label || name}</p>
                )}
                {!photo && !item.removed && <p className="text-xs tabular-nums text-muted-foreground">{clock(start)}–{clock(start + item.out_ms - item.in_ms)}</p>}
              </div>
              {item.removed ? (
                <>
                  <span className={cn('rounded-full px-2 py-0.5 text-xs font-semibold', PILL.grey)}>{t('postsStudio.clip.removed')}</span>
                  {canEdit && <Button size="sm" variant="outline" onClick={() => send([{ op: 'restore', item: item.id }])}>{t('postsStudio.clip.undo')}</Button>}
                </>
              ) : (
                <>
                  <span data-testid="clip-maker" className={cn('inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-xs font-semibold', who === 'agent' ? PILL.grey : PILL.amber)}>
                    {who !== 'agent' && <Lock aria-hidden="true" className="h-3 w-3" />}
                    {photo && who === 'replaced' ? t('postsStudio.candidates.youPicked') : t(`postsStudio.clip.${who}`)}
                  </span>
                  {canEdit && (
                    <div className="flex shrink-0 items-center">
                      <IconButton size="sm" variant="ghost" aria-label={`${name}: ${t('postsStudio.clip.up')}`} disabled={live[0]?.id === item.id} onClick={() => stepTo(index, -1)}>
                        <ArrowUp className="h-4 w-4" />
                      </IconButton>
                      <IconButton size="sm" variant="ghost" aria-label={`${name}: ${t('postsStudio.clip.down')}`} disabled={live.at(-1)?.id === item.id} onClick={() => stepTo(index, 1)}>
                        <ArrowDown className="h-4 w-4" />
                      </IconButton>
                      <IconButton size="sm" variant="ghost" aria-label={`${name}: ${t('postsStudio.clip.remove')}`} onClick={() => send([{ op: 'remove', item: item.id, expect: false }])}>
                        <X className="h-4 w-4" />
                      </IconButton>
                      {(!photo || locks.length > 0 || onFrame) && (
                        <DropdownMenu>
                          <DropdownMenuTrigger asChild>
                            <IconButton size="sm" variant="ghost" aria-label={`${name}: ${t('postsStudio.clip.more')}`}>
                              <MoreHorizontal className="h-4 w-4" />
                            </IconButton>
                          </DropdownMenuTrigger>
                          <DropdownMenuContent align="end">
                            {!photo && <DropdownMenuItem onSelect={() => setReplacing(item)}>{t('postsStudio.clip.replace')}</DropdownMenuItem>}
                            {onFrame && <DropdownMenuItem onSelect={() => onFrame(item.id)}>{t('postsStudio.clip.frame')}</DropdownMenuItem>}
                            {locks.length > 0 && (
                              <DropdownMenuItem onSelect={() => send(locks.map((field) => ({ op: 'unlock' as const, target: itemTarget(item.id), field })))}>
                                {t('postsStudio.clip.unlock')}
                              </DropdownMenuItem>
                            )}
                          </DropdownMenuContent>
                        </DropdownMenu>
                      )}
                    </div>
                  )}
                  {!photo && duration != null && duration > 0 && (
                    <TrimSlider
                      item={item}
                      duration={Math.max(duration, item.out_ms)}
                      label={name}
                      disabled={!canEdit}
                      onCommit={(inMs, outMs) => {
                        const changed: { in_ms?: number; out_ms?: number } = {};
                        if (inMs !== item.in_ms) changed.in_ms = inMs;
                        if (outMs !== item.out_ms) changed.out_ms = outMs;
                        // `expect` is the whole range the person saw, whichever end moved.
                        if (changed.in_ms != null || changed.out_ms != null) send([{ op: 'trim', item: item.id, ...changed, expect: { in_ms: item.in_ms, out_ms: item.out_ms } }]);
                      }}
                    />
                  )}
                </>
              )}
            </li>
          );
        })}
      </ol>
      {replacing && (
        <Dialog open onOpenChange={(open) => { if (!open) setReplacing(null); }}>
          <DialogContent className="max-w-lg">
            <DialogTitle>{t('postsStudio.clip.pick')}</DialogTitle>
            <DialogDescription className="sr-only">{replacing.label}</DialogDescription>
            {choices.filter((id) => id !== replacing.material_id).length === 0 ? (
              <p className="text-sm text-muted-foreground">{t('postsStudio.clip.noChoice')}</p>
            ) : (
              <ul className="grid grid-cols-2 gap-2 sm:grid-cols-3">
                {choices.filter((id) => id !== replacing.material_id).map((id, i) => {
                  const ref = media[id];
                  const length = replacing.out_ms - replacing.in_ms;
                  const outMs = ref?.duration_ms ? Math.min(ref.duration_ms, Math.max(100, length)) : length;
                  return (
                    <li key={id}>
                      <button
                        type="button"
                        aria-label={ref?.title || t('postsStudio.clip.n', { n: i + 1 })}
                        className="flex w-full flex-col gap-1 rounded-lg border border-border p-1.5 text-start text-xs hover:border-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                        onClick={() => {
                          send([{
                            op: 'replace',
                            item: replacing.id,
                            material_id: id,
                            in_ms: 0,
                            out_ms: outMs,
                            expect: replacing.material_id ? { material_id: replacing.material_id, in_ms: replacing.in_ms, out_ms: replacing.out_ms } : null,
                          }]);
                          setReplacing(null);
                        }}
                      >
                        <Poster media={ref} className="aspect-video w-full" />
                        {ref?.title && <span className="truncate">{ref.title}</span>}
                      </button>
                    </li>
                  );
                })}
              </ul>
            )}
          </DialogContent>
        </Dialog>
      )}
    </section>
  );
}
