import { Suspense, useContext, useEffect, useState, type ReactNode } from 'react';
import { useLocation } from 'react-router-dom';
import { useSession } from '@/auth/useSession';
import { PageFrameContext, Skeleton } from '@/components/ui';
import { guideOf, onTheWay, useGuide } from '@/lib/guide';
import { lazyPage } from '@/lib/lazyPage';
import { modulePath, useModules } from '@/lib/modules';
import { currentMembership } from '@/lib/roles';

/** How often the steps are read again while a person is on the way: an agent's work moves them on. */
const WALK_MS = 10_000;

/** The modules with first steps of their own; their forms are in `Walk`. */
const WITH_STEPS = ['strategy', 'ideas', 'materials', 'content', 'prospects', 'sales', 'results', 'social'] as const;
export type GuidedModule = (typeof WITH_STEPS)[number];
const hasSteps = (id: string): id is GuidedModule => (WITH_STEPS as readonly string[]).includes(id);

/** Every module's forms, fetched only for whoever is still on the way. */
const Walk = lazyPage(() => import('./Walk'), 'Walk');

/**
 * A module's screen, opened on its first steps while there are any (owner 2026-12-25: "in every
 * module people don't know what to do"): one question at a time until the person has seen the
 * module's first result, then the module itself. An address naming something in the module (a
 * file, a record, a filter) opens it at once, and so does whoever chose to work without the steps.
 */
export function Guided({ moduleId, skip = false, children }: { moduleId: string; skip?: boolean; children: ReactNode }) {
  // Kept per module, so a page two modules share stays the same page between them.
  const [decided, setDecided] = useState<{ module: string; walking: boolean } | null>(null);
  const walking = decided?.module === moduleId ? decided.walking : null;
  const guide = useGuide(walking ? WALK_MS : undefined);
  const active = currentMembership(useSession().data)?.workspace_status === 'active';
  const module = useModules().data?.modules.find((m) => m.blueprint.id === moduleId);
  const { pathname, search, hash } = useLocation();
  const framed = useContext(PageFrameContext);
  const mine = guideOf(guide.data, moduleId);
  const asked = hasSteps(moduleId) && active && !skip && !search && !hash && !!module && pathname === modulePath(module);
  // Decided once the module's own answer is there (one just added comes with the next read), and
  // kept: the last step's result is shown before the module.
  const starts = asked && onTheWay(mine);
  useEffect(() => {
    if (walking === null && asked && (mine || guide.isError)) setDecided({ module: moduleId, walking: starts });
  }, [walking, mine, guide.isError, asked, starts, moduleId]);
  const waiting = <div role="status" className="mx-auto flex w-full max-w-4xl flex-col gap-8 py-4"><Skeleton className="h-8 w-full" /><Skeleton className="h-64 w-full rounded-2xl" /></div>;
  if (walking === null && asked && !mine && guide.isFetching) {
    return waiting;
  }
  if (!mine || !asked || !(walking ?? starts)) return <>{children}</>;
  const walk = <Walk key={moduleId} guide={mine} name={module!.blueprint.name} onOpen={() => setDecided({ module: moduleId, walking: false })} />;
  // A module whose own page fills the area edge to edge has no margins to stand in.
  // On a phone the menu button floats over the top corner.
  return <div className={framed ? 'max-md:pt-10' : 'p-4 max-md:pt-14'}><Suspense fallback={waiting}>{walk}</Suspense></div>;
}
