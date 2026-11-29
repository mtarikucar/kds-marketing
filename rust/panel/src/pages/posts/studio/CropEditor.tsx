import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent as ReactPointerEvent } from 'react';
import { useTranslation } from 'react-i18next';
import { ASPECT_RATIO, type Aspect, type Crop, type MediaRef } from '@/api/postsStudio';
import { cn } from '@/components/ui';
import { aspectName } from './words';

// The framing of one aspect over a picture (design 2026-11-29 §6.2, §11.5): a rectangle locked to
// the aspect, dragged to move, its corner dragged to resize, the arrow keys move it (with Shift
// faster) and + / − resize it; `frame_set` goes when the person lets go. Crops are permille of the
// source frame, as the document keeps them (§4.2).

const MIN = 50;
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

/** The largest crop of `aspect` centred on a source of `ratio` (width ÷ height), in permille. */
export function defaultCrop(aspect: Aspect, ratio: number): Crop {
  const target = ASPECT_RATIO[aspect];
  if (ratio > target) {
    const w = Math.round((1000 * target) / ratio);
    return { x: Math.round((1000 - w) / 2), y: 0, w, h: 1000 };
  }
  const h = Math.round((1000 * ratio) / target);
  return { x: 0, y: Math.round((1000 - h) / 2), w: 1000, h };
}

/**
 * `crop` resized to width `w` (permille) keeping the aspect over a source of `ratio`, kept inside
 * the frame and at least 50 on each side; the top left corner stays where it can.
 */
export function resizeCrop(crop: Crop, w: number, aspect: Aspect, ratio: number): Crop {
  const k = ratio / ASPECT_RATIO[aspect]; // h = w × k in permille
  const maxW = Math.min(1000 - crop.x, (1000 - crop.y) / k, 1000, 1000 / k);
  const width = clamp(w, Math.max(MIN, MIN / k), Math.max(Math.max(MIN, MIN / k), maxW));
  // Rounded down: a crop never reaches past the frame (x + w, y + h ≤ 1000).
  return { x: crop.x, y: crop.y, w: Math.floor(width), h: Math.floor(width * k) };
}

/** `crop` moved by (`dx`, `dy`) permille, kept inside the frame. */
export function moveCrop(crop: Crop, dx: number, dy: number): Crop {
  return { ...crop, x: Math.round(clamp(crop.x + dx, 0, 1000 - crop.w)), y: Math.round(clamp(crop.y + dy, 0, 1000 - crop.h)) };
}

export function CropEditor({
  media,
  aspect,
  crop,
  disabled,
  onCommit,
}: {
  media: MediaRef | undefined;
  aspect: Aspect;
  crop: Crop | null | undefined;
  disabled?: boolean;
  onCommit: (crop: Crop) => void;
}) {
  const { t } = useTranslation();
  const box = useRef<HTMLDivElement>(null);
  const [ratio, setRatioState] = useState(() => (media?.width && media?.height ? media.width / media.height : 1));
  // Until the source's own size is known (from the read or once it loads) no crop is made: one
  // made over a guessed shape would be the wrong one.
  const [known, setKnown] = useState(() => !!(media?.width && media?.height));
  const setRatio = (r: number) => { setRatioState(r); setKnown(true); };
  const locked = disabled || !known;
  const start = crop ?? defaultCrop(aspect, ratio);
  const [rect, setRectState] = useState<Crop>(start);
  // The latest rectangle, for a release that comes before the last move is drawn.
  const latest = useRef<Crop>(start);
  const setRect = (next: Crop) => { latest.current = next; setRectState(next); };
  const drag = useRef<{ kind: 'move' | 'size'; x: number; y: number; from: Crop } | null>(null);
  const dirty = useRef(false);
  useEffect(() => {
    if (!drag.current) setRect(crop ?? defaultCrop(aspect, ratio));
  }, [crop?.x, crop?.y, crop?.w, crop?.h, aspect, ratio]); // the crop's values, not its object

  const perMille = (dxPx: number, dyPx: number) => {
    const r = box.current?.getBoundingClientRect();
    const w = r?.width || 1;
    const h = r?.height || 1;
    return [(dxPx / w) * 1000, (dyPx / h) * 1000] as const;
  };
  const down = (kind: 'move' | 'size') => (e: ReactPointerEvent<HTMLElement>) => {
    if (locked) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture?.(e.pointerId);
    drag.current = { kind, x: e.clientX, y: e.clientY, from: rect };
  };
  const move = (e: ReactPointerEvent<HTMLElement>) => {
    const d = drag.current;
    if (!d) return;
    const [dx, dy] = perMille(e.clientX - d.x, e.clientY - d.y);
    setRect(d.kind === 'move' ? moveCrop(d.from, dx, dy) : resizeCrop(d.from, d.from.w + dx, aspect, ratio));
  };
  const up = () => {
    if (!drag.current) return;
    drag.current = null;
    onCommit(latest.current);
  };
  const key = (e: KeyboardEvent<HTMLDivElement>) => {
    if (locked) return;
    const step = e.shiftKey ? 50 : 10;
    let next: Crop | null = null;
    if (e.key === 'ArrowLeft') next = moveCrop(rect, -step, 0);
    if (e.key === 'ArrowRight') next = moveCrop(rect, step, 0);
    if (e.key === 'ArrowUp') next = moveCrop(rect, 0, -step);
    if (e.key === 'ArrowDown') next = moveCrop(rect, 0, step);
    if (e.key === '+' || e.key === '=') next = resizeCrop(rect, rect.w + step, aspect, ratio);
    if (e.key === '-') next = resizeCrop(rect, rect.w - step, aspect, ratio);
    if (!next) return;
    e.preventDefault();
    dirty.current = true;
    setRect(next);
  };
  const keyUp = () => {
    if (!dirty.current) return;
    dirty.current = false;
    onCommit(latest.current);
  };

  const label = t('postsStudio.crop.label', { aspect: aspectName(t, aspect) });
  return (
    <div
      ref={box}
      className="relative w-full overflow-hidden rounded-lg bg-surface-muted"
      style={{ aspectRatio: String(ratio) }}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
    >
      {media?.url && (media.mime.startsWith('video/') ? (
        <video aria-hidden="true" src={`${media.url}#t=0.1`} muted playsInline preload="metadata" className="absolute inset-0 h-full w-full max-w-none object-fill"
          onLoadedMetadata={(e) => { const v = e.currentTarget; if (v.videoWidth && v.videoHeight) setRatio(v.videoWidth / v.videoHeight); }} />
      ) : (
        <img alt="" src={media.url} className="absolute inset-0 h-full w-full max-w-none object-fill"
          onLoad={(e) => { const i = e.currentTarget; if (i.naturalWidth && i.naturalHeight) setRatio(i.naturalWidth / i.naturalHeight); }} />
      ))}
      <div
        role="group"
        tabIndex={disabled ? -1 : 0}
        aria-label={label}
        aria-roledescription={label}
        data-testid="crop-rect"
        data-crop={`${rect.x},${rect.y},${rect.w},${rect.h}`}
        onKeyDown={key}
        onKeyUp={keyUp}
        onPointerDown={down('move')}
        className={cn(
          'absolute touch-none rounded-sm border-2 border-white shadow-[0_0_0_9999px_rgb(0_0_0/0.45)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
          disabled ? 'cursor-default' : 'cursor-move',
        )}
        style={{ left: `${rect.x / 10}%`, top: `${rect.y / 10}%`, width: `${rect.w / 10}%`, height: `${rect.h / 10}%` }}
      >
        {!disabled && (
          <span
            aria-hidden="true"
            onPointerDown={down('size')}
            className="absolute -bottom-2 -end-2 h-5 w-5 cursor-nwse-resize rounded-full border-2 border-white bg-primary"
          />
        )}
      </div>
    </div>
  );
}
