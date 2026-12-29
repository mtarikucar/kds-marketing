import type { TFunction } from 'i18next';
import type { WorkspaceModule } from '@/api/modules';

/**
 * The module tours (design 2026-11-30): a few steps per module, each pointing at an element the
 * page already draws (`data-tour="<tour>-<step>"`), with a title and one sentence. The engine
 * (`TourProvider`) knows nothing about any page: a page that is open names its tour by drawing
 * `<TourHere tour="…">`; this file is the only list of the steps.
 */

/** Every page with a tour of its own; installed modules of the workspace's own use `module`. */
export const TOUR_IDS = [
  'knowledge',
  'flow',
  'inbox',
  'posts',
  'studio',
  'ads',
  'prospects',
  'outreach',
  'calls',
  'budget',
  'users',
  'showcase',
  'setup',
  'capabilities',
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
  /** Its module opens on its own first steps, so the tour only answers the "?": it never starts itself. */
  led?: true;
  steps: readonly TourStepDef[];
}

export const TOURS: Record<TourId, TourDef> = {
  knowledge: { version: 1, led: true, steps: [{ name: 'composer' }, { name: 'rules' }, { name: 'cards' }, { name: 'proposals' }] },
  flow: { version: 1, steps: [{ name: 'map' }, { name: 'side' }, { name: 'add' }] },
  inbox: { version: 2, steps: [{ name: 'platforms' }, { name: 'list' }, { name: 'search' }] },
  posts: { version: 1, led: true, steps: [{ name: 'composer' }, { name: 'filters' }, { name: 'list' }, { name: 'tools' }] },
  studio: {
    version: 1,
    led: true,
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
  prospects: { version: 1, led: true, steps: [{ name: 'list' }, { name: 'status' }, { name: 'add' }] },
  outreach: { version: 1, steps: [{ name: 'list' }, { name: 'new' }, { name: 'templates' }] },
  calls: { version: 1, led: true, steps: [{ name: 'place' }, { name: 'tabs' }, { name: 'list' }] },
  budget: { version: 1, steps: [{ name: 'create' }, { name: 'items' }, { name: 'period' }] },
  users: { version: 1, steps: [{ name: 'invite' }, { name: 'team' }, { name: 'roles' }] },
  showcase: { version: 1, steps: [{ name: 'tabs' }, { name: 'list' }] },
  setup: { version: 1, steps: [{ name: 'tabs' }, { name: 'days' }] },
  capabilities: { version: 1, steps: [{ name: 'goal' }, { name: 'inventory' }, { name: 'connect' }] },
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
  /** Whether it starts by itself on a person's first visit. */
  starts: boolean;
  /** The card shown alone when no step's element is on the screen. */
  purpose: { title: string; body: string };
  steps: { anchors: readonly string[]; title: string; body: string }[];
}

/** The words of a tour of the panel's own. */
export function builtinTour(t: TFunction, id: TourId): TourContent {
  const def = TOURS[id];
  const word = (key: string) => t(`tour.${id}.${key}` as never);
  return {
    key: id,
    version: String(def.version),
    starts: !def.led,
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
    starts: true,
    purpose: { title: short(name, 40), body: about },
    steps: [
      { anchors: ['module-head'], title: short(name, 40), body: about },
      { anchors: ['module-steps'], title: t('tour.module.steps.title'), body: /[.!?…]$/.test(flow) ? flow : `${flow}.` },
      { anchors: ['module-reqs'], title: t('tour.module.reqs.title'), body: t('tour.module.reqs.body') },
    ],
  };
}
