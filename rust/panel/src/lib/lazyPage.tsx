import { lazy, type ComponentType, type LazyExoticComponent, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import type { RouteMatch, RouteObject } from 'react-router-dom';
import { QueryStateBoundary } from '@/components/ui';
import { runningEntry } from '@/lib/freshBuild';

type Load = () => Promise<unknown>;
/** The page itself, as a component with its own props. */
type PageOf<C> = C extends (props: infer P) => ReactNode ? ComponentType<P> : never;
const loads = new Map<unknown, Load>();

const RELOADED_KEY = 'jeeta.page.reloaded';

/** Whether to reload for a page file that did not arrive: once for each build, so it cannot loop. */
function mayReload(): boolean {
  try {
    const build = runningEntry() ?? 'dev';
    if (window.sessionStorage.getItem(RELOADED_KEY) === build) return false;
    window.sessionStorage.setItem(RELOADED_KEY, build);
    return true;
  } catch { return false; }
}

function PageNotLoaded() {
  const { t } = useTranslation();
  return <QueryStateBoundary isLoading={false} isError errorMessage={t('common.pageNotLoaded')} retryLabel={t('common.retry')} onRetry={() => window.location.reload()} />;
}

/** While a page's file is on its way, on a first load; later moves keep the old page until it is here. */
export function PageLoading() {
  return <QueryStateBoundary isLoading isError={false} />;
}

/**
 * A page in a file of its own, fetched when it is first shown. A tab opened before a release asks
 * for a file the server no longer has: the address is already the new page's, so the panel reloads
 * there once, and says so with a retry if that did not help.
 */
export function lazyPage<M, K extends keyof M>(load: () => Promise<M>, name: K): LazyExoticComponent<PageOf<M[K]>> {
  const page = lazy(async (): Promise<{ default: PageOf<M[K]> }> => {
    try {
      return { default: (await load())[name] as PageOf<M[K]> };
    } catch {
      if (navigator.onLine && mayReload()) {
        window.location.reload();
        return await new Promise<never>(() => undefined);
      }
      return { default: PageNotLoaded as unknown as PageOf<M[K]> };
    }
  });
  loads.set(page, load);
  return page;
}

function pagesIn(node: ReactNode): Load[] {
  if (!node || typeof node !== 'object' || !('type' in node)) return [];
  const own = loads.get(node.type);
  return [...(own ? [own] : []), ...pagesIn((node.props as { children?: ReactNode }).children)];
}

/** Starts fetching the pages of an address at once, beside the session, not after it. */
export function fetchPagesOf(matches: RouteMatch<string, RouteObject>[] | null) {
  for (const match of matches ?? []) for (const load of pagesIn(match.route.element)) load().catch(() => undefined);
}

/**
 * Fetches the pages not opened yet, one at a time while the browser has nothing else to do, so
 * opening one does not wait for the network. Not on a connection asked to save data.
 */
export function fetchRestWhenIdle() {
  const saveData = (navigator as { connection?: { saveData?: boolean } }).connection?.saveData;
  if (saveData) return;
  // Safari has no idle callback.
  const whenIdle = (run: () => void) => { if ('requestIdleCallback' in window) window.requestIdleCallback(run); else setTimeout(run, 200); };
  const rest = [...loads.values()];
  const next = () => {
    const load = rest.shift();
    // The first failure ends it: the page itself deals with a missing file when it is opened.
    if (load) whenIdle(() => void load().then(next, () => undefined));
  };
  next();
}
