import { useCallback, useEffect, useRef, useState, type FormEvent, type PointerEvent } from 'react';
import { ArrowLeft, Circle, CornerDownLeft, LayoutGrid, RefreshCw, Send, Sun } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { act, getCommand, isFinal, observe, type CommandOut, type DeviceCommand, type DeviceKey } from '@/api/devices';
import {
  Button,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  IconButton,
  PasswordInput,
  Spinner,
} from '@/components/ui';
import { fileUrl } from '@/lib/browser';
import { errorMessage } from '@/lib/errors';

/** The feature a bridge lists when it can press the `wakeup` key (`jt_devices::KEY_WAKEUP`). */
const KEY_WAKEUP = 'key.wakeup';
/** How long a command or a look at the screen is waited for, in seconds (20 at most). */
const WAIT_S = 15;
/** The pause between two looks at the screen while nothing is pressed. */
export const SCREEN_REFRESH_MS = 2_500;
/** How often an open view wakes the phone again, so its screen does not time out. */
const KEEP_AWAKE_MS = 15_000;
/** A press held this long without moving is a long press. */
const LONG_PRESS_MS = 600;
/** A press that moves less than this many pixels (on the picture) is a tap, not a swipe. */
const TAP_SLOP_PX = 8;

type Element_ = HTMLImageElement | SVGSVGElement;

/** One thing on screen, as an observation lists it (`jt_devices::Element`). */
interface Element {
  text: string | null;
  desc: string | null;
  bounds: [number, number, number, number];
  clickable: boolean;
  editable: boolean;
}

/**
 * What the view shows: the screenshot, or, when the app on screen refuses screenshots (as
 * Instagram's chats do: `screencap` gives no image), the screen's elements drawn as boxes with
 * their text, on the screen's own size.
 */
type View = { kind: 'shot'; url: string } | { kind: 'layout'; w: number; h: number; elements: Element[] };

/** The layout an observation produced, or `null` when it has none. */
function layoutOf(out: CommandOut): View | null {
  const result = out.result as { kind?: string; screen?: { w?: number; h?: number }; elements?: Element[] } | null;
  if (out.status !== 'done' || result?.kind !== 'observation') return null;
  const w = result.screen?.w ?? 0;
  const h = result.screen?.h ?? 0;
  return w > 0 && h > 0 ? { kind: 'layout', w, h, elements: result.elements ?? [] } : null;
}

/** Waits for a command to end, `WAIT_S` seconds at a time, at most three times. */
async function settled(out: CommandOut): Promise<CommandOut> {
  let current = out;
  for (let i = 0; i < 3 && !isFinal(current.status); i++) {
    current = await getCommand(current.command_id, { wait_s: WAIT_S });
  }
  return current;
}

/**
 * The screenshot a `screenshot` command produced, or `null` when it has none. A screenshot is the
 * phone's full screen (`adb screencap`), so its own size is the screen's size in pixels; it needs
 * no reading of the screen's elements, which an asleep or busy phone can refuse.
 */
function shotOf(out: CommandOut): string | null {
  return out.status === 'done' && out.file_url ? fileUrl(out.file_url) : null;
}

/**
 * The phone's screen, live: who holds `devices.work` sees it and uses it from the panel. A click
 * on the picture taps there, a drag swipes, a press held still long-presses; the keys under it
 * are back, home, recent apps and wake. What is typed goes to the phone as private text: typed
 * there, shown as `•••` in every record and wiped once typed, so a password stays out of Jeeta.
 * Opening it wakes the phone (and keeps it awake while open) when its bridge can. The screen is looked at again after each press and every few seconds while the dialog is open
 * and the browser tab is shown.
 */
export function RemoteScreenDialog({
  capabilityId,
  name,
  features,
  open,
  onOpenChange,
}: {
  capabilityId: string;
  name: string;
  features: string[];
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      {/* Mounted only while open: nothing is looked at once it closes. */}
      {open && <RemoteScreen capabilityId={capabilityId} name={name} features={features} />}
    </Dialog>
  );
}

function RemoteScreen({ capabilityId, name, features }: { capabilityId: string; name: string; features: string[] }) {
  const { t } = useTranslation();
  const [view, setView] = useState<View | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [typed, setTyped] = useState('');
  const alive = useRef(true);
  // A look in flight, so two never overlap; a press waits for it.
  const looking = useRef<Promise<void> | null>(null);
  const pressing = useRef(false);
  const press = useRef<{ x: number; y: number; at: number } | null>(null);
  const surface = useRef<HTMLImageElement | SVGSVGElement | null>(null);

  const look = useCallback((): Promise<void> => {
    if (looking.current) return looking.current;
    const run = (async () => {
      try {
        const out = await settled(await act(capabilityId, { command: { kind: 'screenshot' }, wait_s: WAIT_S }));
        if (!alive.current) return;
        const url = shotOf(out);
        let next: View | null = url ? { kind: 'shot', url } : null;
        if (!next && out.status === 'failed') {
          // The app on screen may refuse screenshots: draw what the screen lists instead.
          next = layoutOf(await settled(await observe(capabilityId, { screenshot: false, wait_s: WAIT_S })));
        }
        if (!alive.current) return;
        if (next) {
          setView(next);
          setError(null);
        } else {
          setError(t('capabilities.phone.screen.noAnswer'));
        }
      } catch (err) {
        if (alive.current) setError(errorMessage(t, err));
      } finally {
        looking.current = null;
      }
    })();
    looking.current = run;
    return run;
  }, [capabilityId, t]);

  const canWake = features.includes(KEY_WAKEUP);

  // Wakes the phone first (an asleep phone shows a black picture), then looks again a moment
  // after each look ends, while the tab is shown and nothing is pressed; wakes it again every
  // `KEEP_AWAKE_MS` so its screen does not time out while the view is open.
  useEffect(() => {
    alive.current = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let wokeAt = 0;
    const wake = async () => {
      wokeAt = Date.now();
      try {
        await act(capabilityId, { command: { kind: 'key', key: 'wakeup' }, wait_s: WAIT_S });
      } catch {
        // The look that follows says what is wrong with the phone.
      }
    };
    const loop = async () => {
      if (!alive.current) return;
      if (!pressing.current && document.visibilityState === 'visible') {
        if (canWake && Date.now() - wokeAt >= KEEP_AWAKE_MS) await wake();
        await look();
      }
      if (alive.current) timer = setTimeout(() => void loop(), SCREEN_REFRESH_MS);
    };
    void loop();
    return () => {
      alive.current = false;
      if (timer) clearTimeout(timer);
    };
  }, [look, canWake, capabilityId]);

  const send = async (command: DeviceCommand, secret = false) => {
    if (pressing.current) return;
    pressing.current = true;
    setBusy(true);
    try {
      if (looking.current) await looking.current;
      const out = await settled(await act(capabilityId, { command, wait_s: WAIT_S, private: secret }));
      if (out.status === 'failed' && alive.current) {
        setError(out.reason ? t(`capabilities.phone.log.reasons.${out.reason}`) : t('capabilities.phone.screen.noAnswer'));
      }
    } catch (err) {
      if (alive.current) setError(errorMessage(t, err));
    } finally {
      pressing.current = false;
      if (alive.current) setBusy(false);
    }
    if (alive.current) await look();
  };

  /** A point on the picture, in the phone's pixels. */
  const toScreen = (clientX: number, clientY: number): { x: number; y: number } | null => {
    const el = surface.current;
    if (!el || !view) return null;
    const box = el.getBoundingClientRect();
    const w = view.kind === 'layout' ? view.w : (el as HTMLImageElement).naturalWidth;
    const h = view.kind === 'layout' ? view.h : (el as HTMLImageElement).naturalHeight;
    if (box.width === 0 || box.height === 0 || w === 0 || h === 0) return null;
    const clamp = (v: number, max: number) => Math.min(Math.max(Math.round(v), 0), max - 1);
    return {
      x: clamp(((clientX - box.left) / box.width) * w, w),
      y: clamp(((clientY - box.top) / box.height) * h, h),
    };
  };

  const onPointerDown = (e: PointerEvent<Element_>) => {
    e.preventDefault();
    press.current = { x: e.clientX, y: e.clientY, at: Date.now() };
  };

  const onPointerUp = (e: PointerEvent<Element_>) => {
    const start = press.current;
    press.current = null;
    if (!start || busy) return;
    const from = toScreen(start.x, start.y);
    const to = toScreen(e.clientX, e.clientY);
    if (!from || !to) return;
    const held = Date.now() - start.at;
    const moved = Math.hypot(e.clientX - start.x, e.clientY - start.y);
    if (moved < TAP_SLOP_PX) {
      void send(held >= LONG_PRESS_MS ? { kind: 'long_press', x: from.x, y: from.y, ms: 800 } : { kind: 'tap', x: from.x, y: from.y });
      return;
    }
    const ms = Math.min(Math.max(held, 150), 1000);
    void send({ kind: 'swipe', x1: from.x, y1: from.y, x2: to.x, y2: to.y, ms });
  };

  const key = (k: DeviceKey) => void send({ kind: 'key', key: k });

  const onType = (e: FormEvent) => {
    e.preventDefault();
    if (!typed || busy) return;
    const value = typed;
    setTyped('');
    void send({ kind: 'text', value }, true);
  };

  const keys: { k: DeviceKey; label: string; Icon: typeof ArrowLeft }[] = [
    { k: 'back', label: t('capabilities.phone.screen.back'), Icon: ArrowLeft },
    { k: 'home', label: t('capabilities.phone.screen.home'), Icon: Circle },
    { k: 'app_switch', label: t('capabilities.phone.screen.apps'), Icon: LayoutGrid },
    ...(canWake
      ? [{ k: 'wakeup' as DeviceKey, label: t('capabilities.phone.screen.wake'), Icon: Sun }]
      : []),
  ];

  return (
    <DialogContent className="max-w-md">
      <DialogHeader>
        <DialogTitle>{name}</DialogTitle>
        <DialogDescription>{t('capabilities.phone.screen.description')}</DialogDescription>
      </DialogHeader>
      <div className="relative flex min-h-64 items-center justify-center overflow-hidden rounded-lg border border-border bg-black">
        {view?.kind === 'shot' ? (
          <img
            ref={(el) => {
              surface.current = el;
            }}
            src={view.url}
            alt={t('capabilities.phone.screen.alt')}
            draggable={false}
            onPointerDown={onPointerDown}
            onPointerUp={onPointerUp}
            onPointerLeave={() => (press.current = null)}
            className="max-h-[62dvh] w-auto cursor-pointer touch-none select-none"
          />
        ) : view?.kind === 'layout' ? (
          <svg
            ref={(el) => {
              surface.current = el;
            }}
            role="img"
            aria-label={t('capabilities.phone.screen.alt')}
            viewBox={`0 0 ${view.w} ${view.h}`}
            onPointerDown={onPointerDown}
            onPointerUp={onPointerUp}
            onPointerLeave={() => (press.current = null)}
            className="h-[62dvh] max-w-full cursor-pointer touch-none select-none bg-white"
          >
            {view.elements.map((el, i) => {
              const [l, top, r, b] = el.bounds;
              const label = el.text ?? el.desc ?? '';
              const size = Math.max(Math.min((b - top) * 0.45, view.w / 22), view.w / 40);
              return (
                <g key={i}>
                  {(el.clickable || el.editable) && (
                    <rect
                      x={l}
                      y={top}
                      width={Math.max(r - l, 1)}
                      height={Math.max(b - top, 1)}
                      rx={view.w / 80}
                      fill={el.editable ? '#eef2ff' : 'none'}
                      stroke={el.editable ? '#6366f1' : '#cbd5e1'}
                      strokeWidth={view.w / 360}
                    />
                  )}
                  {label && (
                    <text
                      x={l + view.w / 60}
                      y={(top + b) / 2}
                      dominantBaseline="middle"
                      fontSize={size}
                      fill="#0f172a"
                    >
                      {label.length > 60 ? `${label.slice(0, 60)}…` : label}
                    </text>
                  )}
                </g>
              );
            })}
          </svg>
        ) : (
          !error && (
            <span className="text-white">
              <Spinner />
            </span>
          )
        )}
        {busy && (
          <span className="absolute end-2 top-2 rounded-full bg-background/80 p-1">
            <Spinner className="h-4 w-4" />
          </span>
        )}
      </div>
      {error && (
        <p role="alert" className="text-caption text-danger">
          {error}
        </p>
      )}
      <div className="flex items-center justify-center gap-2">
        {keys.map(({ k, label, Icon }) => (
          <IconButton key={k} variant="outline" aria-label={label} title={label} disabled={busy} onClick={() => key(k)}>
            <Icon className="h-4 w-4" />
          </IconButton>
        ))}
        <IconButton
          variant="ghost"
          aria-label={t('capabilities.phone.screen.refresh')}
          title={t('capabilities.phone.screen.refresh')}
          onClick={() => void look()}
        >
          <RefreshCw className="h-4 w-4" />
        </IconButton>
      </div>
      <form className="flex items-center gap-2" onSubmit={onType}>
        <div className="min-w-0 flex-1">
          <PasswordInput
            aria-label={t('capabilities.phone.screen.type')}
            placeholder={t('capabilities.phone.screen.type')}
            autoComplete="off"
            data-1p-ignore=""
            data-lpignore="true"
            value={typed}
            onChange={(e) => setTyped(e.target.value)}
          />
        </div>
        <IconButton type="submit" variant="primary" aria-label={t('capabilities.phone.screen.send')} title={t('capabilities.phone.screen.send')} disabled={busy || !typed}>
          <Send className="h-4 w-4" />
        </IconButton>
        <IconButton variant="outline" aria-label={t('capabilities.phone.screen.enter')} title={t('capabilities.phone.screen.enter')} disabled={busy} onClick={() => key('enter')}>
          <CornerDownLeft className="h-4 w-4" />
        </IconButton>
      </form>
    </DialogContent>
  );
}

/** "Open the screen" on a phone's card, for a phone that takes commands now. */
export function RemoteScreenButton({ capabilityId, name, features }: { capabilityId: string; name: string; features: string[] }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button type="button" size="sm" className="self-start" onClick={() => setOpen(true)}>
        {t('capabilities.phone.screen.open')}
      </Button>
      <RemoteScreenDialog capabilityId={capabilityId} name={name} features={features} open={open} onOpenChange={setOpen} />
    </>
  );
}
