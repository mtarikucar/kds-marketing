import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import { useTranslation } from 'react-i18next';
import { Pause, Play } from 'lucide-react';
import { ASPECT_RATIO, liveItems, type Aspect, type Crop, type EditItem, type EditView, type MediaRef } from '@/api/postsStudio';
import { Button, cn, IconButton } from '@/components/ui';
import { aspectName, clock } from './words';

// The preview of the merged view (design 2026-11-29 §5.7, §11.5): no render needed. Two stacked
// <video> elements play the items in order, each from its in point to its out point, the next one
// loaded and seeked while the current one plays; each is framed by the aspect's crop with CSS; the
// captions and overlays are DOM text at their times. A fresh render of the aspect plays instead.

/** One item of the preview's timeline: where it starts in the output and how long it lasts. */
export interface Segment {
  item: EditItem;
  media: MediaRef;
  start: number;
  duration: number;
  video: boolean;
}

/** The merged view's live items that have something to play, laid end to end (pure). */
export function timeline(edit: Pick<EditView, 'items'>, media: Record<string, MediaRef>): Segment[] {
  const out: Segment[] = [];
  let start = 0;
  for (const item of liveItems(edit)) {
    const ref = item.material_id ? media[item.material_id] : undefined;
    if (!ref?.url) continue;
    const duration = Math.max(0, item.out_ms - item.in_ms);
    out.push({ item, media: ref, start, duration, video: ref.mime.startsWith('video/') });
    start += duration;
  }
  return out;
}

/** The index of the segment that plays at `ms` of the output (the last one at its end). */
export function segmentAt(segments: readonly Segment[], ms: number): number {
  if (!segments.length) return -1;
  const i = segments.findIndex((s) => ms < s.start + s.duration);
  return i < 0 ? segments.length - 1 : i;
}

/**
 * The CSS that frames a source by a crop in permille of its frame: the element is sized so the
 * crop fills the box and shifted so the crop's corner is the box's (no transform needed, and it
 * holds for any source size). Without a crop the source covers the box, centred.
 */
export function cropStyle(crop: Crop | null | undefined): CSSProperties {
  if (!crop || crop.w <= 0 || crop.h <= 0) {
    return { position: 'absolute', inset: 0, width: '100%', height: '100%', maxWidth: 'none', objectFit: 'cover' };
  }
  return {
    position: 'absolute',
    width: `${100000 / crop.w}%`,
    height: `${100000 / crop.h}%`,
    left: `${(-crop.x * 100) / crop.w}%`,
    top: `${(-crop.y * 100) / crop.h}%`,
    maxWidth: 'none',
    objectFit: 'cover',
  };
}

/** The frame of an aspect, at most as tall as the panel allows. */
export function frameStyle(aspect: Aspect): CSSProperties {
  const ratio = ASPECT_RATIO[aspect];
  return { aspectRatio: String(ratio), width: ratio < 1 ? `min(100%, ${Math.round(400 * ratio)}px)` : '100%' };
}

/** Within this many milliseconds of an out point the next item starts. */
const EPSILON = 40;

const PLACE: Record<'top' | 'center' | 'bottom', string> = {
  top: 'top-3',
  center: 'top-1/2 -translate-y-1/2',
  bottom: 'bottom-12',
};

function Player({ edit, media, aspect, onCover }: { edit: EditView; media: Record<string, MediaRef>; aspect: Aspect; onCover?: (item: string, atMs: number) => void }) {
  const { t } = useTranslation();
  const segments = useMemo(() => timeline(edit, media), [edit, media]);
  const total = segments.reduce((sum, s) => sum + s.duration, 0);
  const a = useRef<HTMLVideoElement>(null);
  const b = useRef<HTMLVideoElement>(null);
  const videos = useMemo(() => [a, b], []);
  const segs = useRef(segments);
  segs.current = segments;
  const state = useRef({ index: 0, playing: false, imageAt: 0, last: 0, raf: 0 });
  const [index, setIndex] = useState(0);
  const [time, setTime] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [slots, setSlots] = useState<[string | null, string | null]>([null, null]);

  const slotOf = (i: number) => i % 2;
  const elementOf = useCallback((i: number) => videos[i % 2].current, [videos]);

  /** Loads segment `i` into its element, seeked to `atMs` of its source (its in point by default). */
  const prime = useCallback((i: number, atMs?: number) => {
    const seg = segs.current[i];
    const v = elementOf(i);
    if (!seg || !v || !seg.video || !seg.media.url) return;
    // A read signs a new address for the same file: the element keeps the file it holds.
    if (v.dataset.material !== seg.media.material_id) {
      v.dataset.material = seg.media.material_id;
      v.src = seg.media.url;
    }
    const url = seg.media.url;
    v.onerror = () => { if (v.src !== url) v.src = url; };
    v.dataset.item = seg.item.id;
    const at = (atMs ?? seg.item.in_ms) / 1000;
    const seekTo = () => { try { v.currentTime = at; } catch { /* not seekable yet */ } };
    seekTo();
    v.onloadedmetadata = seekTo;
    setSlots((current) => {
      const next: [string | null, string | null] = [...current];
      next[slotOf(i)] = seg.item.id;
      return next;
    });
  }, [elementOf]);

  const pauseAll = useCallback(() => { for (const v of videos) v.current?.pause(); }, [videos]);

  const show = (i: number) => {
    state.current.index = i;
    setIndex(i);
  };

  const advance = useCallback(() => {
    const s = state.current;
    const list = segs.current;
    elementOf(s.index)?.pause();
    const next = s.index + 1;
    if (next >= list.length) {
      s.playing = false;
      setPlaying(false);
      setTime(list.reduce((sum, x) => sum + x.duration, 0));
      return;
    }
    show(next);
    s.imageAt = 0;
    s.last = performance.now();
    const seg = list[next];
    setTime(seg.start);
    if (seg.video) {
      const v = elementOf(next);
      if (v && v.dataset.item !== seg.item.id) prime(next);
      void v?.play()?.catch?.(() => {});
    }
    if (next + 1 < list.length) prime(next + 1);
  }, [elementOf, prime]);

  const tick = useCallback(() => {
    const s = state.current;
    if (!s.playing) return;
    const seg = segs.current[s.index];
    if (!seg) return;
    if (seg.video) {
      const v = elementOf(s.index);
      if (!v) return;
      const src = v.currentTime * 1000;
      if (src >= seg.item.out_ms - EPSILON) {
        advance();
        return;
      }
      setTime(seg.start + Math.max(0, src - seg.item.in_ms));
    } else {
      const now = performance.now();
      s.imageAt += now - s.last;
      s.last = now;
      if (s.imageAt >= seg.duration) {
        advance();
        return;
      }
      setTime(seg.start + s.imageAt);
    }
  }, [advance, elementOf]);

  const loop = useCallback(() => {
    if (!state.current.playing || typeof requestAnimationFrame !== 'function') return;
    tick();
    state.current.raf = requestAnimationFrame(loop);
  }, [tick]);

  const startAt = useCallback((i: number) => {
    const seg = segs.current[i];
    state.current.last = performance.now();
    if (seg?.video) void elementOf(i)?.play()?.catch?.(() => {});
    if (typeof cancelAnimationFrame === 'function') cancelAnimationFrame(state.current.raf);
    if (typeof requestAnimationFrame === 'function') state.current.raf = requestAnimationFrame(loop);
  }, [elementOf, loop]);

  const seek = useCallback((ms: number) => {
    const list = segs.current;
    const i = segmentAt(list, ms);
    pauseAll();
    if (i < 0) return;
    const seg = list[i];
    show(i);
    setTime(ms);
    if (seg.video) prime(i, seg.item.in_ms + Math.max(0, ms - seg.start));
    else state.current.imageAt = Math.max(0, ms - seg.start);
    if (i + 1 < list.length) prime(i + 1);
    if (state.current.playing) startAt(i);
  }, [pauseAll, prime, startAt]);

  // A hand change shows at once: the preview reloads where it stood. A read that changes nothing
  // the preview plays (a new signature on the same files) leaves it playing.
  const timeRef = useRef(time);
  timeRef.current = time;
  const shape = segments.map((s) => `${s.item.id}:${s.media.material_id}:${s.item.in_ms}:${s.item.out_ms}`).join('|');
  useEffect(() => {
    seek(Math.min(timeRef.current, Math.max(0, total - 1)));
  }, [shape, total]); // `seek` reads the latest segments through its ref.
  useEffect(() => () => {
    state.current.playing = false;
    if (typeof cancelAnimationFrame === 'function') cancelAnimationFrame(state.current.raf);
  }, []);

  const play = () => {
    if (!segments.length) return;
    if (time >= total) seek(0);
    state.current.playing = true;
    setPlaying(true);
    startAt(state.current.index);
  };
  const pause = () => {
    state.current.playing = false;
    setPlaying(false);
    pauseAll();
  };

  const current = segments[index];
  const items = new Map(edit.items.map((i) => [i.id, i]));
  const cues = edit.captions.filter((c) => c.start_ms <= time && time < c.end_ms);
  const overlays = edit.overlays.filter((o) => (o.aspects.length === 0 || o.aspects.includes(aspect)) && o.start_ms <= time && time < o.end_ms);

  if (!segments.length) return <p className="text-sm text-muted-foreground">{t('postsStudio.preview.empty')}</p>;
  return (
    <div className="space-y-2">
      <div data-testid="studio-preview" data-aspect={aspect} className="relative mx-auto overflow-hidden rounded-xl bg-black" style={frameStyle(aspect)}>
        {videos.map((ref, slot) => {
          const item = slots[slot] ? items.get(slots[slot]!) : undefined;
          const active = !!current?.video && slotOf(index) === slot;
          return (
            <video
              key={slot}
              ref={ref}
              data-testid={`preview-video-${slot}`}
              data-active={active || undefined}
              playsInline
              preload="auto"
              aria-hidden={!active}
              onTimeUpdate={() => { if (slotOf(state.current.index) === slot) tick(); }}
              className={cn('transition-none', active ? 'opacity-100' : 'pointer-events-none opacity-0')}
              style={cropStyle(item?.frames[aspect])}
            />
          );
        })}
        {current && !current.video && current.media.url && (
          <img src={current.media.url} alt="" style={cropStyle(current.item.frames[aspect])} />
        )}
        {overlays.map((o) => (
          <p key={o.id} className={cn('absolute inset-x-3 text-center text-base font-semibold text-white [text-shadow:0_1px_3px_rgb(0_0_0/0.8)]', PLACE[o.place])}>{o.text}</p>
        ))}
        {cues.map((c) => (
          <p key={c.id} data-testid="preview-cue" className="absolute inset-x-3 bottom-3 whitespace-pre-line text-center text-sm font-medium text-white [text-shadow:0_1px_3px_rgb(0_0_0/0.9)]">{c.text}</p>
        ))}
      </div>
      <div className="flex items-center gap-2">
        <IconButton size="sm" variant="outline" aria-label={playing ? t('postsStudio.preview.pause') : t('postsStudio.preview.play')} onClick={playing ? pause : play}>
          {playing ? <Pause className="h-4 w-4" /> : <Play className="h-4 w-4" />}
        </IconButton>
        <input
          type="range"
          aria-label={t('postsStudio.preview.position')}
          aria-valuetext={`${clock(time)} / ${clock(total)}`}
          min={0}
          max={Math.max(total, 1)}
          step={100}
          value={Math.min(time, total)}
          onChange={(e) => seek(Number(e.target.value))}
          className="h-11 min-w-0 flex-1 accent-[var(--primary)]"
        />
        <span className="shrink-0 text-xs tabular-nums text-muted-foreground">{clock(time)} / {clock(total)}</span>
      </div>
      {onCover && current && (
        <Button size="sm" variant="ghost" className="px-1.5 underline underline-offset-4" onClick={() => onCover(current.item.id, current.item.in_ms + Math.max(0, time - current.start))}>
          {t('postsStudio.preview.cover')}
        </Button>
      )}
    </div>
  );
}

/**
 * The node panel's preview: one chip per aspect, then the aspect's fresh render (`Son hâli`) when
 * there is one, else the merged view played from the sources (`Önizleme`).
 */
export function EditPreview({
  edit,
  media,
  aspect,
  aspects,
  onAspect,
  onCover,
}: {
  edit: EditView;
  media: Record<string, MediaRef>;
  aspect: Aspect;
  aspects: Aspect[];
  onAspect: (aspect: Aspect) => void;
  /** Picks the cover at the playing frame: the merged view plays then, never the render. */
  onCover?: (item: string, atMs: number) => void;
}) {
  const { t } = useTranslation();
  const render = edit.renders[aspect];
  const renderUrl = !onCover && render?.fresh ? media[render.material_id]?.url ?? null : null;
  return (
    <section aria-label={t('postsStudio.preview.label')} className="space-y-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        {aspects.length > 1 ? (
          <div role="group" aria-label={t('postsStudio.preview.aspect')} className="inline-flex flex-wrap gap-1.5">
            {aspects.map((x) => (
              <button
                key={x}
                type="button"
                aria-pressed={x === aspect}
                onClick={() => onAspect(x)}
                className="min-h-9 rounded-full border border-border px-3 text-[13px] font-medium aria-pressed:border-primary aria-pressed:bg-primary aria-pressed:text-primary-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
              >
                {aspectName(t, x)}
              </button>
            ))}
          </div>
        ) : <span className="text-[13px] font-medium">{aspectName(t, aspect)}</span>}
        <span data-testid="preview-kind" className="text-xs font-semibold text-muted-foreground">
          {renderUrl ? t('postsStudio.preview.final') : t('postsStudio.preview.draft')}
        </span>
      </div>
      {renderUrl ? (
        <div className="relative mx-auto overflow-hidden rounded-xl bg-black" style={frameStyle(aspect)}>
          <video data-testid="preview-render" src={renderUrl} controls playsInline preload="metadata" className="absolute inset-0 h-full w-full object-contain" />
        </div>
      ) : (
        <Player key={aspect} edit={edit} media={media} aspect={aspect} onCover={onCover} />
      )}
    </section>
  );
}
