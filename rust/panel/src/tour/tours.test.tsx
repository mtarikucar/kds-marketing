import { describe, expect, it } from 'vitest';
import type { TFunction } from 'i18next';
import tr from '@/i18n/tr.json';
import en from '@/i18n/en.json';
import i18n from '@/i18n/config';
import type { ModulesOut } from '@/api/modules';
import { legacyModules } from '@/test/modules';
import { placeCard } from './position';
import { TOURS, TOUR_IDS, builtinTour, moduleTour, stepAnchors } from './tours';

/** Every source file of the panel, as text: the tours' elements must be named in them. */
const sources = import.meta.glob('/src/**/*.tsx', { query: '?raw', import: 'default', eager: true }) as Record<string, string>;
const code = Object.entries(sources)
  .filter(([path]) => !path.includes('.test.') && !path.startsWith('/src/tour/'))
  .map(([, text]) => text)
  .join('\n');

const custom: ModulesOut = {
  ...legacyModules,
  modules: [
    ...legacyModules.modules,
    {
      blueprint: { id: 'kargo', name: 'Kargo takibi', description: 'Kargoları izler.', version: '1', requirements: [], workflow: ['Al', 'Gönder'], builtin: false },
      installed: true,
      required: false,
      config: { brief: '', agent_ids: [], capability_ids: [] },
      revision: 1,
    },
  ],
};

describe('the tours', () => {
  it('are each drawn by the page they belong to', () => {
    const undrawn = TOUR_IDS.filter((id) => !new RegExp(`<TourHere tour="${id}"[\\s/]`).test(code));
    expect(undrawn).toEqual([]);
    expect(code).toContain('<TourHere module={module} />');
  });

  it('point only at elements the pages name', () => {
    const names = TOUR_IDS.flatMap((id) => TOURS[id].steps.flatMap((step) => stepAnchors(id, step)));
    const unnamed = names.filter((name) => !new RegExp(`data-tour="[^"]*\\b${name}\\b|'${name}'|tour="${name}"`).test(code));
    expect(unnamed).toEqual([]);
    for (const name of ['module-head', 'module-steps', 'module-reqs']) expect(code).toContain(name);
  });

  it('have two to four steps each, with words in both languages', () => {
    for (const id of TOUR_IDS) {
      expect(TOURS[id].steps.length, id).toBeGreaterThanOrEqual(2);
      expect(TOURS[id].steps.length, id).toBeLessThanOrEqual(4);
      for (const words of [tr.tour, en.tour] as Record<string, unknown>[]) {
        const tour = words[id] as Record<string, unknown>;
        expect(typeof tour.name, id).toBe('string');
        expect(typeof tour.purpose, id).toBe('string');
        for (const step of TOURS[id].steps) expect(tour[step.name], `${id}.${step.name}`).toMatchObject({ title: expect.any(String), body: expect.any(String) });
      }
    }
  });

  it('say very little: a short title, one plain sentence, no dash', () => {
    const t = i18n.getFixedT('tr') as TFunction;
    const too: string[] = [];
    for (const lng of ['tr', 'en']) {
      const fixed = i18n.getFixedT(lng) as TFunction;
      for (const id of TOUR_IDS) {
        const tour = builtinTour(fixed, id);
        for (const { title, body } of [tour.purpose, ...tour.steps]) {
          if (title.split(/\s+/).length > 4) too.push(`${lng} ${id} title: ${title}`);
          if (body.length > 95) too.push(`${lng} ${id} body (${body.length}): ${body}`);
          // One sentence: no full stop before the end.
          if (/[.!?]\s/.test(body)) too.push(`${lng} ${id} two sentences: ${body}`);
          if (/[—–]/.test(title + body)) too.push(`${lng} ${id} dash: ${body}`);
        }
      }
    }
    expect(too).toEqual([]);
    expect(t('tour.next')).toBe('İleri');
  });

  it('take a module’s own words from its blueprint, kept short', () => {
    const t = i18n.getFixedT('tr') as TFunction;
    const module = {
      ...custom.modules[custom.modules.length - 1],
      blueprint: {
        ...custom.modules[custom.modules.length - 1].blueprint,
        description: 'Gönderilen her siparişin kargosunu ilk taramadan teslim edilene kadar adım adım izler ve gecikmeleri haber verir. Devamı.',
        workflow: [],
      },
    };
    const tour = moduleTour(t, module);
    expect(tour.key).toBe('module:kargo');
    expect(tour.steps[0].title).toBe('Kargo takibi');
    expect(tour.steps[0].body.length).toBeLessThanOrEqual(110);
    expect(tour.steps[0].body).toMatch(/…$/);
    expect(tour.steps[1].body).toBe(tr.tour.module.steps.body);
  });
});

describe('where the card goes', () => {
  const view = { width: 1440, height: 900 };
  const card = { width: 352, height: 190 };
  it('goes below its element, else above, else beside it, and docks on a phone or for a huge one', () => {
    expect(placeCard({ top: 100, left: 300, width: 200, height: 40 }, card, view, false)).toEqual({ mode: 'float', top: 152, left: 300 });
    expect(placeCard({ top: 700, left: 300, width: 200, height: 40 }, card, view, false)).toEqual({ mode: 'float', top: 498, left: 300 });
    expect(placeCard({ top: 50, left: 100, width: 300, height: 800 }, card, view, false)).toEqual({ mode: 'float', top: 50, left: 412 });
    expect(placeCard({ top: 0, left: 0, width: 1440, height: 900 }, card, view, false)).toEqual({ mode: 'dock' });
    expect(placeCard({ top: 100, left: 20, width: 200, height: 40 }, card, { width: 390, height: 844 }, true)).toEqual({ mode: 'dock' });
    // At the end of a page that cannot scroll further, the bottom would cover it: the top does not.
    expect(placeCard({ top: 640, left: 20, width: 300, height: 52 }, card, { width: 390, height: 844 }, true)).toEqual({ mode: 'dockTop' });
    // As tall as the window: nowhere is free, the bottom it is.
    expect(placeCard({ top: 0, left: 0, width: 390, height: 844 }, card, { width: 390, height: 844 }, true)).toEqual({ mode: 'dock' });
    expect(placeCard(null, card, view, false)).toEqual({ mode: 'center' });
  });

  it('keeps the card inside the window along its element', () => {
    const placed = placeCard({ top: 100, left: 1300, width: 120, height: 40 }, card, view, false);
    expect(placed).toEqual({ mode: 'float', top: 152, left: 1440 - 352 - 16 });
  });
});
