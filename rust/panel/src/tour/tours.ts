import type { TFunction } from 'i18next';
import type { WorkspaceModule } from '@/api/modules';

/**
 * The module tours (design 2026-11-30): a few steps per module, each pointing at an element the
 * page already draws (`data-tour="<tour>-<step>"`), with a title and one sentence. The engine
 * (`TourProvider`) knows nothing about any page; this file is the only list of them.
 */

/** Every page with a tour of its own; installed modules of the workspace's own use `module`. */
export const TOUR_IDS = [
  'home',
  'knowledge',
  'inbox',
  'posts',
  'studio',
  'ads',
  'people',
  'prospects',
  'outreach',
  'calls',
  'modules',
  'budget',
  'users',
  'capabilities',
  'connect',
  'agents',
  'distribution',
  'billing',
] as const;
export type TourId = (typeof TOUR_IDS)[number];

/**
 * A step: its name (the words are `tour.<tour>.<name>.title|body`) and, when the element can be
 * one of several, the anchors to try in order (default `<tour>-<name>`).
 */
export interface TourStepDef {
  name: string;
  anchors?: readonly string[];
}

/** A tour's steps, in the order they are shown. A new version shows a rewritten tour again. */
export interface TourDef {
  version: number;
  steps: readonly TourStepDef[];
}

export const TOURS: Record<TourId, TourDef> = {
  home: { version: 1, steps: [{ name: 'agents' }, { name: 'work' }, { name: 'calendar' }] },
  knowledge: { version: 1, steps: [{ name: 'composer' }, { name: 'rules' }, { name: 'cards' }, { name: 'proposals' }] },
  inbox: { version: 1, steps: [{ name: 'queues' }, { name: 'list' }, { name: 'search' }] },
  posts: { version: 1, steps: [{ name: 'composer' }, { name: 'filters' }, { name: 'list' }, { name: 'tools' }] },
  studio: {
    version: 1,
    steps: [
      { name: 'line' },
      // Opening a step: one that is not the person's to approve, when there is one.
      { name: 'step', anchors: ['studio-open', 'studio-step'] },
      { name: 'mode' },
      // A step waiting for the person, or else where the post waits for them before it goes out.
      { name: 'approve', anchors: ['studio-waiting', 'studio-publish'] },
    ],
  },
  ads: { version: 1, steps: [{ name: 'tabs' }, { name: 'tools' }, { name: 'budget' }] },
  people: { version: 1, steps: [{ name: 'search' }, { name: 'list' }] },
  prospects: { version: 1, steps: [{ name: 'list' }, { name: 'status' }, { name: 'add' }] },
  outreach: { version: 1, steps: [{ name: 'list' }, { name: 'new' }, { name: 'templates' }] },
  calls: { version: 1, steps: [{ name: 'place' }, { name: 'tabs' }, { name: 'list' }] },
  modules: { version: 1, steps: [{ name: 'tabs' }, { name: 'search' }, { name: 'grid' }] },
  budget: { version: 1, steps: [{ name: 'create' }, { name: 'items' }, { name: 'period' }] },
  users: { version: 1, steps: [{ name: 'invite' }, { name: 'team' }, { name: 'roles' }] },
  capabilities: { version: 1, steps: [{ name: 'goal' }, { name: 'inventory' }, { name: 'connect' }] },
  connect: { version: 1, steps: [{ name: 'kind' }, { name: 'step' }] },
  agents: { version: 1, steps: [{ name: 'connect' }, { name: 'list' }] },
  distribution: { version: 1, steps: [{ name: 'counts' }, { name: 'tabs' }, { name: 'rules' }] },
  billing: { version: 1, steps: [{ name: 'status' }, { name: 'transfer' }, { name: 'report' }] },
};

/** The anchors a step of `tour` is looked for at, in order. */
export function stepAnchors(tour: string, step: TourStepDef): readonly string[] {
  return step.anchors ?? [`${tour}-${step.name}`];
}

/** What the engine shows: the words resolved, the anchors to look for. */
export interface TourContent {
  /** The key its seen state is kept under (`home`, `module:<id>`). */
  key: string;
  version: string;
  /** The card shown alone when no step's element is on the screen. */
  purpose: { title: string; body: string };
  steps: { anchors: readonly string[]; title: string; body: string }[];
}

/** Which tour the page at `pathname` (with `search`) has, before the workspace's modules are known. */
export type TourMatch = { kind: 'builtin'; id: TourId } | { kind: 'module'; moduleId: string };

const EXACT: Record<string, TourId> = {
  '/': 'home',
  '/knowledge': 'knowledge',
  '/ads': 'ads',
  '/people': 'people',
  '/outreach': 'outreach',
  '/calls': 'calls',
  '/modules': 'modules',
  '/budget': 'budget',
  '/users': 'users',
  '/capabilities': 'capabilities',
  '/connect': 'connect',
  '/agents': 'agents',
  '/team/distribution': 'distribution',
  '/billing': 'billing',
};

/**
 * The tour of a page, or null for a page without one (sign-in, onboarding, the provider's return,
 * a module's inner pages such as templates or a single call).
 */
export function tourFor(pathname: string, search: string): TourMatch | null {
  const path = pathname.length > 1 ? pathname.replace(/\/+$/, '') : pathname;
  const exact = EXACT[path];
  if (exact) return { kind: 'builtin', id: exact };
  if (path === '/posts') return { kind: 'builtin', id: new URLSearchParams(search).get('studio') ? 'studio' : 'posts' };
  if (path === '/inbox' || (path.startsWith('/inbox/') && path !== '/inbox/merges')) return { kind: 'builtin', id: 'inbox' };
  if (path === '/prospects' || (path.startsWith('/prospects/') && path !== '/prospects/tasks')) return { kind: 'builtin', id: 'prospects' };
  const module = /^\/modules\/([^/]+)$/.exec(path);
  if (module) return { kind: 'module', moduleId: decodeURIComponent(module[1]) };
  return null;
}

/** The words of a tour of the panel's own. */
export function builtinTour(t: TFunction, id: TourId): TourContent {
  const def = TOURS[id];
  const word = (key: string) => t(`tour.${id}.${key}` as never);
  return {
    key: id,
    version: String(def.version),
    purpose: { title: word('name'), body: word('purpose') },
    steps: def.steps.map((step) => ({
      anchors: stepAnchors(id, step),
      title: word(`${step.name}.title`),
      body: word(`${step.name}.body`),
    })),
  };
}

/** At most `max` characters, cut at a word, with an ellipsis when cut. */
function short(text: string, max: number): string {
  const clean = text.replace(/\s+/g, ' ').trim();
  if (clean.length <= max) return clean;
  const cut = clean.slice(0, max - 1);
  return `${cut.slice(0, Math.max(cut.lastIndexOf(' '), max / 2)).replace(/[\s,;:.]+$/, '')}…`;
}

/** The first sentence of `text`. */
function firstSentence(text: string): string {
  const clean = text.replace(/\s+/g, ' ').trim();
  const end = clean.search(/[.!?](\s|$)/);
  return end === -1 ? clean : clean.slice(0, end + 1);
}

/**
 * The tour of a module the workspace added for itself: its words are the module's own (its name,
 * what it is for and its first steps), only the frame is the panel's.
 */
export function moduleTour(t: TFunction, module: WorkspaceModule): TourContent {
  const { id, name, description, workflow, version } = module.blueprint;
  const about = short(firstSentence(description), 110) || t('tour.module.head.body');
  const steps = workflow.map((step) => step.trim()).filter(Boolean);
  const flow = steps.length > 0
    ? short(steps.slice(0, 3).map((step) => firstSentence(step).replace(/[.!?]$/, '')).join(', '), 110)
    : t('tour.module.steps.body');
  return {
    key: `module:${id}`,
    version,
    purpose: { title: short(name, 40), body: about },
    steps: [
      { anchors: ['module-head'], title: short(name, 40), body: about },
      { anchors: ['module-steps'], title: t('tour.module.steps.title'), body: /[.!?…]$/.test(flow) ? flow : `${flow}.` },
      { anchors: ['module-reqs'], title: t('tour.module.reqs.title'), body: t('tour.module.reqs.body') },
    ],
  };
}
