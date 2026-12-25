import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from 'react';
import { createPortal } from 'react-dom';
import { HelpCircle } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Button, IconButton } from '@/components/ui';
import type { WorkspaceModule } from '@/api/modules';
import { placeCard, visiblePart, type Box } from './position';
import { isOff, markSeen, seenOf, turnOff } from './store';
import { builtinTour, moduleTour, type TourContent, type TourId } from './tours';

/**
 * The tour engine (design 2026-11-30): on a person's first visit to a module it points, step by
 * step, at what the page already draws, then never starts there again. It knows no page: a page
 * says it is open by drawing `<TourHere>` (a gate, a forbidden state, a single item reached by a
 * link draw none, and get no tour and no "?"); the steps come from `tours.ts`, the elements from
 * their `data-tour` names. It waits for the page's elements, never starts over a dialog or drawer
 * (one opening ends it), never takes the focus from a field the person is typing in, and finds
 * each next step when it is asked for, so a list that arrives late still gets its step.
 */

/** Whether `el` can be seen: it has a size and is not clipped away (the studio's canvas clips its nodes). */
export function shownOnScreen(el: HTMLElement): boolean {
  const r = el.getBoundingClientRect();
  if (r.width < 1 || r.height < 1) return false;
  if (getComputedStyle(el).visibility === 'hidden') return false;
  const x = r.left + r.width / 2;
  const y = r.top + r.height / 2;
  for (let parent = el.parentElement; parent && parent !== document.body; parent = parent.parentElement) {
    const style = getComputedStyle(parent);
    const clips = (value: string) => value === 'hidden' || value === 'clip';
    const clipsX = clips(style.overflowX);
    const clipsY = clips(style.overflowY);
    if (!clipsX && !clipsY) continue;
    const box = parent.getBoundingClientRect();
    if (clipsX && (x < box.left || x > box.right)) return false;
    if (clipsY && (y < box.top || y > box.bottom)) return false;
  }
  return true;
}

/** The engine's settings; tests turn the automatic start off (and on again in the tour's own). */
export const tourEnv = {
  autoStart: true,
  /** How often a waiting tour looks at the page. */
  pollMs: 200,
  /** How long it waits for its elements before it starts with what is there. */
  waitMs: 5000,
  /** Once one element is there, how long the others get to appear. */
  settleMs: 1200,
  /** After a dialog of the page closed, how long before a tour may start (its focus settles). */
  afterDialogMs: 700,
  /** How long a step's element may be gone (a list reloading) before the step is left. */
  graceMs: 800,
  isShown: shownOnScreen,
};

/** The first element named `anchors` (in order) that can be seen. */
export function findAnchor(anchors: readonly string[]): HTMLElement | null {
  for (const name of anchors) {
    for (const el of Array.from(document.querySelectorAll<HTMLElement>(`[data-tour~="${name}"]`))) {
      if (tourEnv.isShown(el)) return el;
    }
  }
  return null;
}

/** A dialog, drawer or alert of the page is open: no tour starts over it, and one running ends. */
function blockingDialog(): boolean {
  return !!document.querySelector('[role="dialog"]:not([data-tour-card]), [role="alertdialog"]');
}

const TEXT_INPUTS = /^(text|search|email|url|tel|password|number|date|datetime-local|month|week|time)$/;

/** The person is typing or choosing in it: an automatic tour never takes the focus from it. */
function editing(el: Element | null): boolean {
  if (!(el instanceof HTMLElement)) return false;
  if (el.isContentEditable) return true;
  if (el instanceof HTMLTextAreaElement || el instanceof HTMLSelectElement) return true;
  if (el instanceof HTMLInputElement) return TEXT_INPUTS.test(el.type || 'text');
  const role = el.getAttribute('role');
  return role === 'textbox' || role === 'combobox' || role === 'searchbox';
}

const inCard = () => !!document.activeElement?.closest('[data-tour-card]');

const raf = (cb: () => void): number =>
  typeof window.requestAnimationFrame === 'function' ? window.requestAnimationFrame(cb) : window.setTimeout(cb, 16);
const cancelRaf = (id: number) =>
  typeof window.cancelAnimationFrame === 'function' ? window.cancelAnimationFrame(id) : window.clearTimeout(id);

function useMedia(query: string): boolean {
  const get = () => typeof window.matchMedia === 'function' && window.matchMedia(query).matches;
  const [matches, setMatches] = useState(get);
  useEffect(() => {
    if (typeof window.matchMedia !== 'function') return;
    const list = window.matchMedia(query);
    const change = () => setMatches(list.matches);
    change();
    list.addEventListener?.('change', change);
    return () => list.removeEventListener?.('change', change);
  }, [query]);
  return matches;
}

/** Which page says it is open: one of the panel's own, or a module the workspace added. */
type Place = { kind: 'builtin'; id: TourId } | { kind: 'module'; module: WorkspaceModule };

interface Running {
  /** This opening of a tour (a replay is another). */
  run: number;
  key: string;
  version: string;
  /** The step shown, as an index into the tour's steps; -1: its purpose alone. */
  at: number;
  /** Some step (not only the purpose) was shown. */
  stepped: boolean;
  /** It opened by itself (a first visit), not asked for from the "?". */
  automatic: boolean;
  /** Where the focus goes back to when it closes from inside the card. */
  returnTo: HTMLElement | null;
}

interface TourApi {
  /** The current page has a tour. */
  available: boolean;
  replay: () => void;
}

const TourContext = createContext<TourApi | null>(null);
const PlaceContext = createContext<((place: Place) => () => void) | null>(null);

/** What a page's content waits for: shown once loaded, gone while it failed with nothing to show. */
interface Loaded {
  data?: unknown;
  isError: boolean;
}

/**
 * Whether a page's content is shown, from the queries it waits for: `ready` once each has its
 * data, `failed` while one failed with nothing to show (its error, or a gate, is shown instead).
 */
export function pageShown(...queries: Loaded[]): { ready: boolean; failed: boolean } {
  return {
    ready: queries.every((query) => query.data !== undefined),
    failed: queries.some((query) => query.isError && query.data === undefined),
  };
}

/**
 * A page says it is open, and which tour is its own: drawn only where the module's own page is
 * (not over its gate, its forbidden state or a single item opened by a link), and counted only
 * once the page's content is shown (`ready`, see `pageShown`), never over its loading, its error
 * or a gate its data answered with (`failed`). Once shown, a reload of the content (another filter,
 * a search) keeps it.
 */
export function TourHere(props: ({ tour: TourId } | { module: WorkspaceModule }) & { ready?: boolean; failed?: boolean }) {
  const mark = useContext(PlaceContext);
  const latest = useRef(props);
  latest.current = props;
  const ready = props.ready ?? true;
  const failed = props.failed ?? false;
  const [shown, setShown] = useState(ready);
  useEffect(() => {
    if (ready) setShown(true);
  }, [ready]);
  const open = (shown || ready) && !failed;
  const key = 'tour' in props
    ? props.tour
    : JSON.stringify([props.module.blueprint.id, props.module.blueprint.version, props.module.blueprint.name, props.module.blueprint.description, props.module.blueprint.workflow]);
  useEffect(() => {
    if (!mark || !open) return undefined;
    const p = latest.current;
    return mark('tour' in p ? { kind: 'builtin', id: p.tour } : { kind: 'module', module: p.module });
  }, [mark, key, open]);
  return null;
}

export function TourProvider({ person, children }: { person: string; children: ReactNode }) {
  const { t, i18n } = useTranslation();
  const [place, setPlace] = useState<{ token: number; place: Place } | null>(null);
  const tokens = useRef(0);
  const mark = useCallback((next: Place) => {
    const token = ++tokens.current;
    setPlace({ token, place: next });
    return () => setPlace((current) => (current?.token === token ? null : current));
  }, []);
  const content = useMemo<TourContent | null>(() => {
    if (!place) return null;
    // A tour is words about a page: they can never be what breaks it.
    try {
      return place.place.kind === 'builtin' ? builtinTour(t, place.place.id) : moduleTour(t, place.place.module);
    } catch {
      return null;
    }
  }, [place, t, i18n.language]);

  const [running, setRunning] = useState<Running | null>(null);
  const runningRef = useRef(running);
  runningRef.current = running;
  const contentRef = useRef(content);
  contentRef.current = content;
  const set = (next: Running | null) => {
    runningRef.current = next;
    setRunning(next);
  };

  /** Starts `tour`; whether the card takes the focus is decided when it is drawn (`TourLayer`). */
  const runs = useRef(0);
  const start = useCallback((tour: TourContent, automatic: boolean) => {
    const at = tour.steps.findIndex((step) => !!findAnchor(step.anchors));
    const focused = document.activeElement;
    set({
      run: ++runs.current,
      key: tour.key,
      version: tour.version,
      at,
      stepped: at >= 0,
      automatic,
      returnTo: focused instanceof HTMLElement ? focused : null,
    });
  }, []);

  /**
   * Closes the tour, counted as seen; `never` also stops every automatic start for this person.
   * The focus goes back only from inside the card: never from where the person is working.
   */
  const end = useCallback((how: 'done' | 'never' | 'away') => {
    const was = runningRef.current;
    if (!was) return;
    markSeen(person, was.key, was.version, was.stepped ? 'steps' : 'purpose');
    if (how === 'never') turnOff(person);
    const focusBack = how !== 'away' && inCard();
    set(null);
    if (!focusBack) return;
    const back = was.returnTo && was.returnTo.isConnected && was.returnTo !== document.body
      ? was.returnTo
      : document.getElementById('main-content');
    back?.focus({ preventScroll: true });
  }, [person]);

  // Another page (or none open any more): the tour of the page left behind ends there.
  const key = content?.key ?? null;
  useEffect(() => {
    const was = runningRef.current;
    if (was && was.key !== key) end('away');
  }, [key, end]);

  // The first visit: once the page has drawn its elements and no dialog is open (or just closed).
  useEffect(() => {
    if (!content || !content.starts || !tourEnv.autoStart || isOff(person)) return undefined;
    const { key: tourKey, version } = content;
    const seen = seenOf(person, tourKey, version);
    if (seen === 'steps') return undefined;
    const began = Date.now();
    let firstAt: number | null = null;
    let dialogAt = -Infinity;
    let timer = 0;
    const look = () => {
      const tour = contentRef.current;
      if (!tour || tour.key !== tourKey || runningRef.current) return;
      const now = Date.now();
      if (blockingDialog()) dialogAt = now;
      const present = tour.steps.map((step) => !!findAnchor(step.anchors));
      const some = present.includes(true);
      if (some && firstAt === null) firstAt = now;
      const ready = (some && present.every(Boolean))
        || (firstAt !== null && now - firstAt >= tourEnv.settleMs)
        || now - began >= tourEnv.waitMs;
      if (ready && now - dialogAt >= tourEnv.afterDialogMs) {
        // Shown before as its purpose alone, and still none of its elements: nothing new to show.
        if (seen === 'purpose' && !some) return;
        start(tour, true);
        return;
      }
      timer = window.setTimeout(look, tourEnv.pollMs);
    };
    timer = window.setTimeout(look, tourEnv.pollMs);
    return () => window.clearTimeout(timer);
    // The words may change (the language); the tour to wait for is its key and version.
  }, [content?.key, content?.version, person, start]);

  const replay = useCallback(() => {
    const tour = contentRef.current;
    if (!tour) return;
    if (runningRef.current) end('away');
    start(tour, false);
  }, [end, start]);

  /** The next (or previous) step whose element is on the screen now; past the last, it closes. */
  const move = useCallback((direction: 1 | -1) => {
    const was = runningRef.current;
    const tour = contentRef.current;
    if (!was || !tour) return;
    for (let j = was.at + direction; j >= 0 && j < tour.steps.length; j += direction) {
      if (findAnchor(tour.steps[j].anchors)) {
        set({ ...was, at: j, stepped: true });
        return;
      }
    }
    if (direction === 1) end('done');
  }, [end]);
  const forward = useCallback(() => move(1), [move]);
  const backward = useCallback(() => move(-1), [move]);
  // The step's element went for good (a search that matched nothing): on to the next one there,
  // or closed, the focus left where the person is (it moves back only from inside the card).
  const gone = useCallback(() => move(1), [move]);
  const finish = useCallback(() => end('done'), [end]);
  const never = useCallback(() => end('never'), [end]);
  // A dialog opened over it (the person went on working): it ends, the focus stays where it went.
  const interrupted = useCallback(() => end('away'), [end]);

  const api = useMemo<TourApi>(() => ({ available: !!content, replay }), [content, replay]);
  const shown = running && content && running.key === content.key ? running : null;

  // One polite live region for as long as the panel is open, said into: that a tour opened (once),
  // then each step's words as it comes. When it closes the region is emptied, which is not read
  // out (it relays additions only): nothing lingers for a reader browsing the page later, and the
  // next tour's first words are new text, read even when they are the same words.
  const [said, setSaid] = useState('');
  const lastSaid = useRef<{ run: number; at: number } | null>(null);
  const shownRun = shown?.run;
  const shownAt = shown?.at;
  useEffect(() => {
    if (!shown || !content) {
      lastSaid.current = null;
      setSaid('');
      return;
    }
    const at = shown.at >= 0 ? content.steps[shown.at] : null;
    const before = lastSaid.current;
    lastSaid.current = { run: shown.run, at: shown.at };
    if (!before || before.run !== shown.run) setSaid(t('tour.announce', { title: at ? at.title : content.purpose.title }));
    else if (before.at !== shown.at && at) setSaid(`${at.title}. ${at.body}`);
    // Said when the tour opens or its step changes, not when its words are read again.
  }, [shownRun, shownAt]);
  const step = shown && shown.at >= 0 ? content?.steps[shown.at] : undefined;

  return (
    <PlaceContext.Provider value={mark}>
      <TourContext.Provider value={api}>
        {children}
        <div aria-live="polite" aria-atomic="true" aria-relevant="additions text" data-tour-said="" className="sr-only">{said}</div>
        {shown && content && createPortal(
          <TourLayer
            // Each opening its own card: a replay is drawn, and takes the focus, afresh.
            key={shown.run}
            title={step ? step.title : content.purpose.title}
            body={step ? step.body : content.purpose.body}
            steps={content.steps}
            at={shown.at}
            automatic={shown.automatic}
            onNext={forward}
            onBack={backward}
            onSkip={finish}
            onNever={never}
            onGone={gone}
            onInterrupt={interrupted}
          />,
          document.body,
        )}
      </TourContext.Provider>
    </PlaceContext.Provider>
  );
}

/** The quiet entry point beside the account: replays the current page's tour (only where it is open). */
export function TourButton({ onOpen, className }: { onOpen?: () => void; className?: string }) {
  const { t } = useTranslation();
  const api = useContext(TourContext);
  if (!api?.available) return null;
  return (
    <IconButton aria-label={t('tour.replay')} title={t('tour.replay')} className={className} onClick={() => { onOpen?.(); api.replay(); }}>
      <HelpCircle className="h-4 w-4" />
    </IconButton>
  );
}

const sameBox = (a: Box | null, b: DOMRect) =>
  !!a && Math.abs(a.top - b.top) < 0.5 && Math.abs(a.left - b.left) < 0.5 && Math.abs(a.width - b.width) < 0.5 && Math.abs(a.height - b.height) < 0.5;

/** Room kept free at the bottom of a phone for the docked card when an element is brought into view. */
const DOCK_ROOM = 220;
const PAD = 6;
/** How often the steps on the screen are counted again (the count and the last step follow them). */
const COUNT_MS = 250;

function TourLayer({
  title,
  body,
  steps,
  at,
  automatic,
  onNext,
  onBack,
  onSkip,
  onNever,
  onGone,
  onInterrupt,
}: {
  title: string;
  body: string;
  steps: TourContent['steps'];
  at: number;
  automatic: boolean;
  onNext: () => void;
  onBack: () => void;
  onSkip: () => void;
  onNever: () => void;
  onGone: () => void;
  onInterrupt: () => void;
}) {
  const { t } = useTranslation();
  const titleId = useId();
  const bodyId = useId();
  const card = useRef<HTMLDivElement>(null);
  const primary = useRef<HTMLButtonElement>(null);
  const phone = useMedia('(max-width: 767px)');
  const reduced = useMedia('(prefers-reduced-motion: reduce)');
  const anchors = at >= 0 ? steps[at].anchors : null;
  const [rect, setRect] = useState<Box | null>(null);
  const [view, setView] = useState(() => ({ width: window.innerWidth, height: window.innerHeight }));
  const [size, setSize] = useState({ width: 352, height: 190 });
  // Which steps are on the screen now: the count says "2 / 3" of those, and the last one ends it.
  const count = useCallback(() => {
    const present = steps.map((step, i) => i === at || !!findAnchor(step.anchors));
    return {
      n: present.filter((p, i) => p && i <= at).length,
      total: present.filter(Boolean).length,
      more: present.some((p, i) => p && i > at),
    };
  }, [steps, at]);
  const [counted, setCounted] = useState(count);
  const purpose = at < 0;
  const last = purpose || !counted.more;

  // The focus moves into the card in the same commit that draws it, never a moment after: no one
  // (a key pressed, a click) finds the card drawn and the focus still elsewhere. Whether to take it
  // is decided then too, not when the start was decided a render earlier: an automatic start leaves
  // the focus in a field the person is typing in, even one they went into meanwhile.
  useLayoutEffect(() => {
    if (!automatic || !editing(document.activeElement)) primary.current?.focus({ preventScroll: true });
    // Once, when this opening's card is drawn (it is keyed by the opening).
  }, []);

  // Each step brings its element into view when it is not.
  useEffect(() => {
    setCounted(count());
    if (!anchors) {
      setRect(null);
      return;
    }
    const el = findAnchor(anchors);
    if (!el) return;
    const r = el.getBoundingClientRect();
    const room = window.innerHeight - (phone ? DOCK_ROOM : 0);
    if (r.top < 0 || r.bottom > room || r.left < 0 || r.right > window.innerWidth) {
      el.scrollIntoView({ block: r.height > room * 0.6 ? 'start' : 'center', inline: 'nearest', behavior: reduced ? 'auto' : 'smooth' });
    }
    // Brought into view once per step; the count is read again as the page changes.
  }, [anchors, phone, reduced]);

  // It follows its element (scrolling, a list that grows) and ends when a dialog opens. An element
  // gone for a moment (a list reloading) keeps the step; gone for longer, the step is left.
  useEffect(() => {
    let frame = 0;
    let goneSince: number | null = null;
    let countedAt = 0;
    const follow = () => {
      if (blockingDialog()) {
        onInterrupt();
        return;
      }
      const now = Date.now();
      if (anchors) {
        const el = findAnchor(anchors);
        if (!el) {
          goneSince ??= now;
          if (now - goneSince >= tourEnv.graceMs) {
            onGone();
            return;
          }
        } else {
          goneSince = null;
          const r = el.getBoundingClientRect();
          setRect((prev) => (sameBox(prev, r) ? prev : { top: r.top, left: r.left, width: r.width, height: r.height }));
        }
      }
      if (now - countedAt >= COUNT_MS) {
        countedAt = now;
        const next = count();
        setCounted((prev) => (prev.n === next.n && prev.total === next.total && prev.more === next.more ? prev : next));
      }
      setView((v) => (v.width === window.innerWidth && v.height === window.innerHeight ? v : { width: window.innerWidth, height: window.innerHeight }));
      frame = raf(follow);
    };
    frame = raf(follow);
    return () => cancelRaf(frame);
  }, [anchors, count, onGone, onInterrupt]);

  useLayoutEffect(() => {
    const el = card.current;
    if (!el) return;
    const next = { width: el.offsetWidth, height: el.offsetHeight };
    if (next.width && next.height && (Math.abs(next.width - size.width) > 1 || Math.abs(next.height - size.height) > 1)) setSize(next);
  });

  // Escape closes it wherever the focus is (a page dialog would have ended it already).
  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (event.key === 'Escape' && !event.defaultPrevented && !card.current?.contains(event.target as Node)) onSkip();
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  }, [onSkip]);

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      onSkip();
    } else if (event.key === 'ArrowRight') {
      event.preventDefault();
      if (last) onSkip();
      else onNext();
    } else if (event.key === 'ArrowLeft') {
      event.preventDefault();
      onBack();
    } else if (event.key === 'Enter' && event.target === event.currentTarget) {
      event.preventDefault();
      if (last) onSkip();
      else onNext();
    }
  };

  const placement = placeCard(anchors ? rect : null, size, view, phone);
  const spot = rect && anchors ? visiblePart({ top: rect.top - PAD, left: rect.left - PAD, width: rect.width + 2 * PAD, height: rect.height + 2 * PAD }, view) : null;
  const motion = reduced ? '' : 'transition-[top,left,width,height] duration-200 ease-out';
  const style = placement.mode === 'float'
    ? { top: placement.top, left: placement.left }
    : placement.mode === 'center'
      ? { top: '50%', left: '50%', transform: 'translate(-50%, -50%)' }
      : placement.mode === 'dockTop'
        ? { left: 16, right: 16, top: 'calc(16px + env(safe-area-inset-top, 0px))', marginInline: 'auto' }
        : { left: 16, right: 16, bottom: 'calc(16px + env(safe-area-inset-bottom, 0px))', marginInline: 'auto' };

  return (
    <>
      {spot ? (
        <div
          aria-hidden="true"
          data-tour-spot=""
          className={`pointer-events-none fixed z-[60] rounded-xl ring-2 ring-primary ${motion}`}
          style={{ top: spot.top, left: spot.left, width: spot.width, height: spot.height, boxShadow: '0 0 0 9999px rgb(0 0 0 / 0.5)' }}
        />
      ) : (
        <div aria-hidden="true" data-tour-spot="" className="pointer-events-none fixed inset-0 z-[60] bg-black/50" />
      )}
      <div
        ref={card}
        role="dialog"
        aria-modal="false"
        aria-labelledby={titleId}
        aria-describedby={bodyId}
        data-tour-card=""
        tabIndex={-1}
        onKeyDown={onKeyDown}
        className={`fixed z-[61] w-[min(22rem,calc(100vw-2rem))] min-w-0 rounded-xl border border-border bg-surface p-4 text-foreground shadow-xl outline-none ${placement.mode === 'float' ? motion : ''}`}
        style={style}
      >
        {/* Opened over a field being typed in, it does not take the focus: it says it is there. */}
        {!purpose && counted.total > 1 && <p className="text-xs text-foreground">{t('tour.progress', { n: counted.n, total: counted.total })}</p>}
        <h2 id={titleId} className="mt-1 break-words font-display text-base font-medium [overflow-wrap:anywhere]">{title}</h2>
        <p id={bodyId} className="mt-1 break-words text-sm leading-6 text-foreground [overflow-wrap:anywhere]">{body}</p>
        <div className="mt-4 flex flex-wrap items-center justify-between gap-2">
          <button
            type="button"
            className="min-h-8 rounded-sm text-xs text-foreground underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
            onClick={onNever}
          >
            {t('tour.never')}
          </button>
          <div className="ms-auto flex items-center gap-2">
            {!last && <Button size="sm" variant="ghost" onClick={onSkip}>{t('tour.skip')}</Button>}
            <Button ref={primary} size="sm" onClick={last ? onSkip : onNext}>{last ? t('tour.done') : t('tour.next')}</Button>
          </div>
        </div>
      </div>
    </>
  );
}
