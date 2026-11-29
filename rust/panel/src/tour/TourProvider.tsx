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
import { useLocation } from 'react-router-dom';
import { Button, IconButton } from '@/components/ui';
import { useModules } from '@/lib/modules';
import { placeCard, visiblePart, type Box } from './position';
import { isOff, markSeen, seenOf, turnOff } from './store';
import { builtinTour, moduleTour, tourFor, type TourContent } from './tours';

/**
 * The tour engine (design 2026-11-30): on a person's first visit to a module it points, step by
 * step, at what the page already draws, then never starts there again. It knows no page: the
 * steps come from `tours.ts`, the elements from their `data-tour` names. It waits for the page's
 * elements and never starts over a dialog or drawer; one opening ends it.
 */

/** Whether `el` can be seen: it has a size and is not clipped away (the studio's canvas clips its nodes). */
function shownOnScreen(el: HTMLElement): boolean {
  const r = el.getBoundingClientRect();
  if (r.width < 1 || r.height < 1) return false;
  if (getComputedStyle(el).visibility === 'hidden') return false;
  const x = r.left + r.width / 2;
  const y = r.top + r.height / 2;
  for (let parent = el.parentElement; parent && parent !== document.body; parent = parent.parentElement) {
    const style = getComputedStyle(parent);
    const clipsX = style.overflowX === 'hidden' || style.overflowX === 'clip';
    const clipsY = style.overflowY === 'hidden' || style.overflowY === 'clip';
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

interface Running {
  key: string;
  version: string;
  /** The tour's steps whose element was there when it started, as indexes into its steps. */
  steps: number[];
  at: number;
  /** Where the focus goes back to when it closes. */
  returnTo: HTMLElement | null;
}

interface TourApi {
  /** The current page has a tour. */
  available: boolean;
  replay: () => void;
}

const TourContext = createContext<TourApi | null>(null);

export function TourProvider({ person, children }: { person: string; children: ReactNode }) {
  const { t, i18n } = useTranslation();
  const { pathname, search } = useLocation();
  const modules = useModules();
  const match = tourFor(pathname, search);
  const matchKey = match ? (match.kind === 'builtin' ? match.id : `module:${match.moduleId}`) : null;
  const content = useMemo<TourContent | null>(() => {
    if (!match) return null;
    if (match.kind === 'builtin') return builtinTour(t, match.id);
    const module = modules.data?.modules.find((m) => m.blueprint.id === match.moduleId);
    return module?.installed && !module.blueprint.builtin ? moduleTour(t, module) : null;
    // `match` is new on every render; `matchKey` is what it says.
  }, [matchKey, modules.data, t, i18n.language]);

  const [running, setRunning] = useState<Running | null>(null);
  const runningRef = useRef(running);
  runningRef.current = running;
  const contentRef = useRef(content);
  contentRef.current = content;

  const start = useCallback((tour: TourContent) => {
    const steps = tour.steps.flatMap((step, i) => (findAnchor(step.anchors) ? [i] : []));
    const focused = document.activeElement;
    const next: Running = { key: tour.key, version: tour.version, steps, at: 0, returnTo: focused instanceof HTMLElement ? focused : null };
    runningRef.current = next;
    setRunning(next);
  }, []);

  /** Closes the tour, counted as seen; `never` also stops every automatic start for this person. */
  const end = useCallback((how: 'done' | 'never' | 'away', focusBack = true) => {
    const was = runningRef.current;
    if (!was) return;
    markSeen(person, was.key, was.version, was.steps.length > 0 ? 'steps' : 'purpose');
    if (how === 'never') turnOff(person);
    runningRef.current = null;
    setRunning(null);
    if (!focusBack) return;
    const back = was.returnTo && was.returnTo.isConnected && was.returnTo !== document.body
      ? was.returnTo
      : document.getElementById('main-content');
    back?.focus({ preventScroll: true });
  }, [person]);

  // Another page: the tour of the page left behind ends there.
  const key = content?.key ?? null;
  useEffect(() => {
    const was = runningRef.current;
    if (was && was.key !== key) end('away', false);
  }, [key, end]);

  // The first visit: once the page has drawn its elements and no dialog is open.
  useEffect(() => {
    if (!content || !tourEnv.autoStart || isOff(person)) return;
    const { key: tourKey, version } = content;
    const seen = seenOf(person, tourKey, version);
    if (seen === 'steps') return;
    const began = Date.now();
    let firstAt: number | null = null;
    let timer = 0;
    const look = () => {
      const tour = contentRef.current;
      if (!tour || tour.key !== tourKey || runningRef.current) return;
      const present = tour.steps.map((step) => !!findAnchor(step.anchors));
      const some = present.includes(true);
      const now = Date.now();
      if (some && firstAt === null) firstAt = now;
      const ready = (some && present.every(Boolean))
        || (firstAt !== null && now - firstAt >= tourEnv.settleMs)
        || now - began >= tourEnv.waitMs;
      if (ready && !blockingDialog()) {
        // Shown before as its purpose alone, and still none of its elements: nothing new to show.
        if (seen === 'purpose' && !some) return;
        start(tour);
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
    if (runningRef.current) end('away', false);
    start(tour);
  }, [end, start]);

  const move = useCallback((direction: 1 | -1) => {
    const was = runningRef.current;
    const tour = contentRef.current;
    if (!was || !tour) return;
    for (let j = was.at + direction; j >= 0 && j < was.steps.length; j += direction) {
      if (findAnchor(tour.steps[was.steps[j]].anchors)) {
        const next = { ...was, at: j };
        runningRef.current = next;
        setRunning(next);
        return;
      }
    }
    if (direction === 1) end('done');
  }, [end]);
  const forward = useCallback(() => move(1), [move]);
  const backward = useCallback(() => move(-1), [move]);
  const finish = useCallback(() => end('done'), [end]);
  const never = useCallback(() => end('never'), [end]);
  // A dialog opened over it (the person went on working): it ends, the focus stays where it went.
  const interrupted = useCallback(() => end('away', false), [end]);

  const api = useMemo<TourApi>(() => ({ available: !!content, replay }), [content, replay]);
  const step = running && content && running.key === content.key ? running.steps[running.at] : undefined;

  return (
    <TourContext.Provider value={api}>
      {children}
      {running && content && running.key === content.key && createPortal(
        <TourLayer
          title={step === undefined ? content.purpose.title : content.steps[step].title}
          body={step === undefined ? content.purpose.body : content.steps[step].body}
          anchors={step === undefined ? null : content.steps[step].anchors}
          index={running.at}
          total={running.steps.length}
          onNext={forward}
          onBack={backward}
          onSkip={finish}
          onNever={never}
          onGone={forward}
          onInterrupt={interrupted}
        />,
        document.body,
      )}
    </TourContext.Provider>
  );
}

/** The quiet entry point in the header: replays the current page's tour. */
export function TourButton() {
  const { t } = useTranslation();
  const api = useContext(TourContext);
  if (!api?.available) return null;
  return (
    <IconButton aria-label={t('tour.replay')} title={t('tour.replay')} onClick={api.replay}>
      <HelpCircle className="h-4 w-4" />
    </IconButton>
  );
}

const sameBox = (a: Box | null, b: DOMRect) =>
  !!a && Math.abs(a.top - b.top) < 0.5 && Math.abs(a.left - b.left) < 0.5 && Math.abs(a.width - b.width) < 0.5 && Math.abs(a.height - b.height) < 0.5;

/** Room kept free at the bottom of a phone for the docked card when an element is brought into view. */
const DOCK_ROOM = 220;
const PAD = 6;

function TourLayer({
  title,
  body,
  anchors,
  index,
  total,
  onNext,
  onBack,
  onSkip,
  onNever,
  onGone,
  onInterrupt,
}: {
  title: string;
  body: string;
  anchors: readonly string[] | null;
  index: number;
  total: number;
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
  const [rect, setRect] = useState<Box | null>(null);
  const [view, setView] = useState(() => ({ width: window.innerWidth, height: window.innerHeight }));
  const [size, setSize] = useState({ width: 352, height: 190 });
  const last = total === 0 || index >= total - 1;

  // The focus moves into the card when it opens.
  useEffect(() => {
    primary.current?.focus({ preventScroll: true });
  }, []);

  // Each step brings its element into view when it is not.
  useEffect(() => {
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
  }, [anchors, phone, reduced]);

  // It follows its element (scrolling, a list that grows) and ends when a dialog opens.
  useEffect(() => {
    let frame = 0;
    const follow = () => {
      if (blockingDialog()) {
        onInterrupt();
        return;
      }
      if (anchors) {
        const el = findAnchor(anchors);
        if (!el) {
          onGone();
          return;
        }
        const r = el.getBoundingClientRect();
        setRect((prev) => (sameBox(prev, r) ? prev : { top: r.top, left: r.left, width: r.width, height: r.height }));
      }
      setView((v) => (v.width === window.innerWidth && v.height === window.innerHeight ? v : { width: window.innerWidth, height: window.innerHeight }));
      frame = raf(follow);
    };
    frame = raf(follow);
    return () => cancelRaf(frame);
  }, [anchors, onGone, onInterrupt]);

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
      onNext();
    } else if (event.key === 'ArrowLeft') {
      event.preventDefault();
      onBack();
    } else if (event.key === 'Enter' && event.target === event.currentTarget) {
      event.preventDefault();
      onNext();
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
        className={`fixed z-[61] w-[min(22rem,calc(100vw-2rem))] rounded-xl border border-border bg-surface p-4 text-foreground shadow-xl outline-none ${placement.mode === 'float' ? motion : ''}`}
        style={style}
      >
        {total > 1 && <p className="text-xs text-foreground">{t('tour.progress', { n: index + 1, total })}</p>}
        <h2 id={titleId} className="mt-1 font-display text-base font-medium">{title}</h2>
        <p id={bodyId} className="mt-1 text-sm leading-6 text-foreground">{body}</p>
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
