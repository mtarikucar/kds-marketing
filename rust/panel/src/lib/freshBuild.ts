import { anyUnsaved } from '@/components/ui/typed';
import { useEffect, useRef } from 'react';
import { useLocation } from 'react-router-dom';

/** The entry script a page names: `/assets/index-<hash>.js`, or null in dev and tests. */
export function entryOf(html: string): string | null {
  return html.match(/src="(\/assets\/index-[^"]+\.js)"/)?.[1] ?? null;
}

/** The entry script this tab runs: it names the build. */
export function runningEntry(): string | null {
  const src = document.querySelector<HTMLScriptElement>('script[type="module"][src*="/assets/index-"]')?.getAttribute('src');
  if (!src) return null;
  try { return new URL(src, window.location.origin).pathname; } catch { return src; }
}

const EVERY_MS = 60_000;

/**
 * A panel left open never misses a release (owner 2026-12-11: "çıkmadı mı" with a tab open from
 * before the deploy): it asks the server for the page every minute and when the tab comes back,
 * and once the page names another build it reloads at the next moment nothing is lost: the next
 * move to another page, or the tab coming back into view.
 */
export function useFreshBuild() {
  const { pathname } = useLocation();
  const stale = useRef(false);
  const first = useRef(true);
  useEffect(() => {
    const current = runningEntry();
    if (!current) return;
    let stopped = false;
    const check = async () => {
      if (stopped || stale.current) return;
      try {
        // Any page path answers with the panel's index.html; it is never cached.
        const res = await fetch('/overview', { cache: 'no-store', headers: { Accept: 'text/html' }, credentials: 'same-origin' });
        if (!res.ok) return;
        const next = entryOf(await res.text());
        if (next && next !== current) stale.current = true;
      } catch { /* offline: ask again later */ }
    };
    const onVisible = () => {
      if (document.visibilityState !== 'visible') return;
      if (stale.current && !anyUnsaved()) window.location.reload();
      else void check().then(() => { if (stale.current && document.visibilityState === 'visible' && !document.hasFocus() && !anyUnsaved()) window.location.reload(); });
    };
    const timer = window.setInterval(() => void check(), EVERY_MS);
    document.addEventListener('visibilitychange', onVisible);
    window.addEventListener('focus', onVisible);
    return () => { stopped = true; window.clearInterval(timer); document.removeEventListener('visibilitychange', onVisible); window.removeEventListener('focus', onVisible); };
  }, []);
  useEffect(() => {
    if (first.current) { first.current = false; return; }
    // Moving to another page loses nothing typed: the new build opens there.
    if (stale.current) window.location.reload();
  }, [pathname]);
}
