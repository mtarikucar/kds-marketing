import { beforeEach, describe, expect, it } from 'vitest';
import { act, screen } from '@testing-library/react';
import tr from '@/i18n/tr.json';
import type { ModulesOut } from '@/api/modules';
import { PERMISSIONS, type MeOut, type Permission } from '@/api/types';
import { me, workspace } from '@/test/fixtures';
import { legacyModules } from '@/test/modules';
import { mockFetch, renderAt } from '@/test/render';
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
    mockFetch({ 'GET /api/auth/me': member(), 'GET /api/workspace': workspace, 'GET /api/workspace/modules': custom });
    const menu = renderAt('/onboarding');
    await screen.findByRole('link', { name: 'Kargo takibi' });
    const hrefs = Array.from(document.querySelectorAll('aside nav a[href]')).map((a) => a.getAttribute('href') ?? '');
    menu.unmount();
    // Home, the knowledge base, every installed module, "Modül ekle" and the four of Yönetim.
    expect(hrefs.length, hrefs.join(' ')).toBeGreaterThanOrEqual(15);
    const without: string[] = [];
    for (const href of hrefs) {
      mockFetch({ 'GET /api/auth/me': member(), 'GET /api/workspace': workspace, 'GET /api/workspace/modules': custom });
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
