import { setup } from '@/test/setupPage';
import { beforeEach, describe, expect, it } from 'vitest';
import { act, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import tr from '@/i18n/tr.json';
import type { ModulesOut } from '@/api/modules';
import { PERMISSIONS, type MeOut, type Permission } from '@/api/types';
import { me, workspace } from '@/test/fixtures';
import { legacyModules } from '@/test/modules';
import { emptyKnowledge } from '@/test/knowledge';
import { postsAnswers } from '@/test/postsPage';
import { delayed, mockFetch, renderAt, withStatus, type FetchRoutes } from '@/test/render';
import { tourEnv } from './TourProvider';

// The tours on the panel's own pages: a page says it is open by drawing its TourHere, so a tour
// (its "?", its card) exists only where the module's own page is drawn.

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

/** What each page's content waits for, answered: the pages open with their content shown. */
const CONTENT: Record<string, unknown> = {
  'GET /api/knowledge': emptyKnowledge,
  'GET /api/inbox/conversations': { items: [], next_cursor: null },
  'GET /api/inbox/people': [],
  'GET /api/ads/campaigns': { campaigns: [], next_before: null },
  'GET /api/prospects': { items: [], next: null },
  'GET /api/outreach/campaigns': { items: [], next: null },
  'GET /api/calls': [],
  'GET /api/budget/items': [],
  'GET /api/team': [],
  'GET /api/roles': [],
  'GET /api/showcase': { offers: [], own: [], quotes: [], orders: [], payout: null, prices_open: false, taken_modules: [], reviewer: false },
  'GET /api/workspace/setup': setup,
  'GET /api/capabilities': [],
  'GET /api/agents': [],
  'GET /api/api-keys': [],
  'GET /api/flow': { kinds: [], nodes: [], edges: [], loose: [] },
};

/** Every answer a page needs to open with its content, with `extra` over them. */
function answers(extra: FetchRoutes = {}, who: MeOut = member()): FetchRoutes {
  return { ...postsAnswers(), ...CONTENT, 'GET /api/auth/me': who, 'GET /api/workspace': workspace, 'GET /api/workspace/modules': custom, ...extra };
}

/** A member who may open everything, or everything but `without`. */
function member(without: Permission[] = []): MeOut {
  return { ...me, memberships: me.memberships.map((m) => ({ ...m, permissions: PERMISSIONS.filter((p) => !without.includes(p)) })) };
}

const replayButton = () => screen.queryByRole('button', { name: tr.tour.replay });

/** No card and no "?" after longer than a tour waits to start. */
async function noTour() {
  await act(() => new Promise((resolve) => setTimeout(resolve, 250)));
  expect(document.querySelector('[data-tour-card]')).toBeNull();
  expect(replayButton()).toBeNull();
}

describe('the tours of the panel’s pages', () => {
  it('give every entry of the menu a tour its page draws', async () => {
    mockFetch(answers());
    const menu = renderAt('/onboarding');
    await userEvent.click(await screen.findByRole('button', { name: /^Tümü/ }));
    await screen.findByRole('link', { name: 'Kargo takibi' });
    const inMenu = () => Array.from(document.querySelectorAll('aside nav a[href], [role="menu"] a[href]')).map((a) => a.getAttribute('href') ?? '');
    const modules = inMenu();
    await userEvent.click(screen.getByRole('button', { name: tr.nav.settings }));
    const hrefs = [...new Set([...modules, ...inMenu()])];
    menu.unmount();
    // Home, the showcase, the knowledge base, every installed module and the five of Ayarlar.
    expect(hrefs.length, hrefs.join(' ')).toBeGreaterThanOrEqual(13);
    const without: string[] = [];
    for (const href of hrefs) {
      mockFetch(answers());
      const page = renderAt(href);
      try {
        await screen.findByRole('button', { name: tr.tour.replay }, { timeout: 4000 });
      } catch {
        without.push(href);
      }
      page.unmount();
    }
    expect(without).toEqual([]);
  }, 120_000);

  describe('where the module’s own page is not drawn', () => {
    beforeEach(() => {
      // Started by itself, with nothing on the screen (jsdom draws nothing): a page that said it
      // was open would get its purpose card at once.
      Object.assign(tourEnv, { autoStart: true, pollMs: 5, waitMs: 40, settleMs: 0, afterDialogMs: 0 });
    });

    // Each page waits for its content: when it fails (an error shown, or a gate its data answered
    // with), the page draws no tour.
    it.each([
      ['/knowledge', 'GET /api/knowledge'],
      ['/inbox', 'GET /api/inbox/conversations'],
      ['/posts', 'GET /api/content/posts'],
      ['/ads', 'GET /api/ads/campaigns'],
      ['/prospects', 'GET /api/prospects'],
      ['/outreach', 'GET /api/outreach/campaigns'],
      ['/calls', 'GET /api/calls'],
      ['/budget', 'GET /api/budget/items'],
      ['/users', 'GET /api/team'],
      ['/setup', 'GET /api/workspace/setup'],
      ['/capabilities', 'GET /api/capabilities'],
      ['/agents', 'GET /api/agents'],
      ['/team/distribution', 'GET /api/distribution'],
      ['/billing', 'GET /api/billing'],
    ])('has none on %s when its content fails to load', async (href, endpoint) => {
      mockFetch(answers({ [endpoint]: withStatus(500, { code: 'INTERNAL', message: 'down', details: {} }) }));
      renderAt(href);
      await screen.findAllByRole('heading', { level: 1 });
      await noTour();
    });

    it('has none while its content is still loading, and its tour once it has come', async () => {
      mockFetch(answers({ 'GET /api/knowledge': delayed(600, emptyKnowledge) }));
      renderAt('/knowledge');
      await screen.findByRole('heading', { level: 1, name: tr.knowledge.title });
      // Longer than a tour waits before showing its purpose alone: nothing over the skeleton.
      await noTour();
      expect(await screen.findByRole('button', { name: tr.tour.replay }, { timeout: 3000 })).toBeInTheDocument();
    });

    it('has none over a module’s gate', async () => {
      const locked: ModulesOut = { ...legacyModules, availability: { inbox: { ready: false, missing: ['messaging'] } } };
      mockFetch({ 'GET /api/auth/me': member(), 'GET /api/workspace': workspace, 'GET /api/workspace/modules': locked });
      renderAt('/inbox');
      await screen.findByRole('heading', { level: 1 });
      await noTour();
    });

    it('has none for a member the page is forbidden to', async () => {
      mockFetch({ 'GET /api/auth/me': member(['ads.work']), 'GET /api/workspace': workspace });
      renderAt('/ads');
      await screen.findByRole('alert');
      await noTour();
    });

    it('has none without a current workspace', async () => {
      mockFetch({ 'GET /api/auth/me': { ...member(), current_workspace: null }, 'GET /api/workspace': workspace });
      renderAt('/');
      await screen.findByRole('heading', { level: 1, name: tr.shell.chooseWorkspace });
      await noTour();
    });

    it('has none on one item reached by a link (a single ad campaign)', async () => {
      mockFetch({ 'GET /api/auth/me': member(), 'GET /api/workspace': workspace });
      renderAt('/ads?campaign=campaign-1');
      await screen.findAllByRole('heading', { level: 1 });
      await noTour();
    });

    it('has none on a built-in module’s settings page', async () => {
      mockFetch({ 'GET /api/auth/me': member(), 'GET /api/workspace': workspace });
      renderAt('/modules/inbox');
      await screen.findAllByRole('heading', { level: 1 });
      await noTour();
    });

    it('draws a module address with a stray % without breaking the page', async () => {
      mockFetch({ 'GET /api/auth/me': member(), 'GET /api/workspace': workspace });
      renderAt('/modules/100%');
      await screen.findAllByRole('heading', { level: 1 });
      expect(document.body.textContent).not.toMatch(/Unexpected Application Error/);
      expect(document.getElementById('main-content')).not.toBeNull();
      await noTour();
    });
  });
});
