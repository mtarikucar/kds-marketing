import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import tr from '@/i18n/tr.json';
import en from '@/i18n/en.json';
import { flatten } from '@/i18n/flatten';
import { PERMISSIONS, type MeOut } from '@/api/types';
import { WS_ID, me, workspace } from '@/test/fixtures';
import { mockFetch, renderAt, withStatus } from '@/test/render';
import { coreModules, legacyModules } from '@/test/modules';
import { ownsPage } from './Shell';

const NO_SESSION = withStatus(401, { code: 'UNAUTHENTICATED', message: 'no session', details: {} });

describe('ownsPage', () => {
  it('lights the entry a page without its own entry belongs to', () => {
    expect(ownsPage('/users', undefined, '/team/distribution')).toBe(true);
    expect(ownsPage('/capabilities', undefined, '/connect')).toBe(true);
    expect(ownsPage('/capabilities', undefined, '/settings/email')).toBe(true);
    // A module's settings are the module's own entry's.
    expect(ownsPage('/outreach', ['outreach'], '/modules/outreach')).toBe(true);
    expect(ownsPage('/inbox', ['inbox'], '/modules/outreach')).toBe(false);
    // A workspace's own module is at that address: its link lights itself.
    expect(ownsPage('/modules/mine', ['mine'], '/modules/mine')).toBe(false);
    expect(ownsPage('/users', undefined, '/users')).toBe(false);
    expect(ownsPage('/inbox', ['inbox'], '/outreach')).toBe(false);
  });
});

describe('Shell', () => {
  it('shows the menu, the workspace and its status in Turkish by default', async () => {
    mockFetch({ 'GET /api/auth/me': me, 'GET /api/workspace': workspace });
    renderAt('/');
    const nav = (await screen.findAllByRole('navigation', { name: tr.nav.label }))[0];
    await userEvent.click(within(nav).getByText('Yönetim'));
    for (const label of [
      tr.nav.flow,
      tr.nav.knowledge,
      tr.nav.capabilities,
      tr.nav.budget,
      tr.nav.users,
      tr.nav.agents,
    ]) {
      expect(within(nav).getByRole('link', { name: label })).toBeInTheDocument();
    }
    expect(screen.getAllByText('Alfa Atölye').length).toBeGreaterThan(0);
    expect(document.documentElement.lang).toBe('tr');
  });

  it('opens the navigation drawer, follows a link and dismisses the drawer', async () => {
    const user = userEvent.setup();
    mockFetch({ 'GET /api/auth/me': me, 'GET /api/workspace': workspace });
    const { router } = renderAt('/');
    await user.click(await screen.findByRole('button', { name: tr.nav.label }));
    const drawer = await screen.findByRole('dialog');
    expect(within(drawer).getByRole('link', { name: tr.nav.inbox })).toHaveAttribute('href', '/inbox');
    await user.click(await within(drawer).findByRole('link', { name: tr.nav.knowledge }));
    await waitFor(() => expect(router.state.location.pathname).toBe('/knowledge'));
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('shows only the name, without a switcher, for a single current workspace', async () => {
    mockFetch({ 'GET /api/auth/me': me, 'GET /api/workspace': workspace });
    renderAt('/knowledge');
    expect(await screen.findByRole('heading', { level: 1 })).toBeInTheDocument();
    expect(screen.queryByRole('combobox', { name: tr.shell.switchWorkspace })).not.toBeInTheDocument();
  });

  it('offers the switcher when there is a membership but no current workspace', async () => {
    const user = userEvent.setup();
    const adrift: MeOut = { ...me, current_workspace: null };
    const calls = mockFetch({
      'GET /api/auth/me': adrift,
      'POST /api/auth/switch-workspace': me,
      'GET /api/workspace': workspace,
    });
    renderAt('/');
    // Not a dead end: the page says to choose, and offers the choice under it.
    expect(await screen.findByText(tr.shell.chooseWorkspace)).toBeInTheDocument();
    const switcher = screen.getByRole('combobox', { name: tr.shell.switchWorkspace });
    await user.click(switcher);
    await user.click(await screen.findByRole('option', { name: 'Alfa Atölye' }));
    await waitFor(() =>
      expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ workspace_id: WS_ID }),
    );
    expect(await screen.findByText(tr.shell.switched)).toBeInTheDocument();
  });

  it('nav_lists_new_pages_for_permitted_users', async () => {
    const permitted: MeOut = {
      ...me,
      memberships: [
        {
          ...me.memberships[0],
          permissions: [...me.memberships[0].permissions, 'prospects.work', 'outreach.work'],
        },
      ],
    };
    mockFetch({ 'GET /api/auth/me': permitted, 'GET /api/workspace': workspace });
    const first = renderAt('/');
    const nav = (await screen.findAllByRole('navigation', { name: tr.nav.label }))[0];
    expect(await within(nav).findByRole('link', { name: tr.nav.prospects })).toHaveAttribute('href', '/prospects');
    // The campaigns are a module of their own, with their own screen (owner 2026-12-11).
    expect(within(nav).getByRole('link', { name: /Kampanyalar/ })).toHaveAttribute('href', '/outreach');
    first.unmount();

    // On the campaigns' screen only the campaigns are the current page: no other module lights up.
    mockFetch({ 'GET /api/auth/me': permitted, 'GET /api/workspace': workspace });
    const onCampaigns = renderAt('/outreach');
    const campaignsNav = (await screen.findAllByRole('navigation', { name: tr.nav.label }))[0];
    expect(await within(campaignsNav).findByRole('link', { name: /Kampanyalar/ })).toHaveAttribute('aria-current', 'page');
    expect(within(campaignsNav).getAllByRole('link').filter(l => l.getAttribute('aria-current') === 'page')).toHaveLength(1);
    onCampaigns.unmount();

    // Without the permissions the pages are not offered (the server refuses them anyway).
    mockFetch({ 'GET /api/auth/me': me, 'GET /api/workspace': workspace });
    renderAt('/');
    const plain = (await screen.findAllByRole('navigation', { name: tr.nav.label }))[0];
    expect(within(plain).getByRole('link', { name: tr.nav.flow })).toBeInTheDocument();
    expect(within(plain).queryByRole('link', { name: tr.nav.prospects })).not.toBeInTheDocument();
    expect(within(plain).queryByRole('link', { name: tr.nav.outreach })).not.toBeInTheDocument();
  });

  it('keeps core modules and the add action while hiding optional modules in a new workspace', async () => {
    mockFetch({ 'GET /api/auth/me': me, 'GET /api/workspace/modules': coreModules });
    renderAt('/');
    const nav = (await screen.findAllByRole('navigation', { name: tr.nav.label }))[0];
    expect(within(nav).queryByRole('link', { name: tr.nav.inbox })).not.toBeInTheDocument();
    expect(within(nav).getByRole('link', { name: tr.nav.knowledge })).toBeInTheDocument();
    expect(within(nav).getByRole('link', { name: 'Modül ekle' })).toHaveAttribute('href', '/?add=module');
    expect(within(nav).queryByRole('link', { name: tr.nav.studio })).not.toBeInTheDocument();
  });

  it('adds arbitrary installed blueprints to navigation without accepting external paths', async () => {
    const custom = { ...legacyModules.modules[0], required: false, blueprint: {
      id: 'quality-control', name: 'Kalite kontrol', description: '', version: '1', requirements: [], workflow: [], builtin: false,
    } };
    mockFetch({ 'GET /api/auth/me': me, 'GET /api/workspace/modules': { ...coreModules, modules: [...coreModules.modules, custom] } });
    renderAt('/');
    const nav = (await screen.findAllByRole('navigation', { name: tr.nav.label }))[0];
    expect(await within(nav).findByRole('link', { name: 'Kalite kontrol' })).toHaveAttribute('href', '/modules/quality-control');
  });

  it('blocks direct navigation to an uninstalled optional screen without fetching its business data', async () => {
    const calls = mockFetch({ 'GET /api/auth/me': me, 'GET /api/workspace/modules': coreModules });
    renderAt('/studio');
    expect(await screen.findByRole('heading', { name: 'Bu modül çalışma alanına eklenmemiş' })).toBeInTheDocument();
    expect(calls.some(c => c.path.startsWith('/api/studio/'))).toBe(false);
    expect(screen.getByRole('link', { name: 'Modülü incele' })).toHaveAttribute('href', '/modules/content');
  });

  it('permissions_copy_parity', () => {
    for (const key of ['prospects.work', 'prospects.manage', 'outreach.work', 'outreach.manage']) {
      expect(PERMISSIONS).toContain(key);
    }
    const trFlat = flatten(tr);
    const enFlat = flatten(en);
    for (const permission of PERMISSIONS) {
      expect(trFlat[`permissions.${permission}`], permission).toBeTruthy();
      expect(enFlat[`permissions.${permission}`], permission).toBeTruthy();
    }
    expect(en.nav.prospects).toBe('Prospects');
    expect(en.nav.outreach).toBe('Campaigns');
    expect(tr.nav.prospects).toBe('Aday havuzu');
    expect(tr.nav.outreach).toBe('Kampanyalar');
  });

  it('sends a visitor to the sign-in page', async () => {
    mockFetch({ 'GET /api/auth/me': NO_SESSION });
    const { router } = renderAt('/team');
    expect(await screen.findByRole('heading', { level: 1, name: tr.login.title })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe('/login');
  });

  it('sends an operator without a session to the platform sign-in page', async () => {
    mockFetch({ 'GET /api/platform/workspaces': NO_SESSION });
    const { router } = renderAt('/platform/workspaces');
    expect(
      await screen.findByRole('heading', { level: 1, name: tr.platform.login.title }),
    ).toBeInTheDocument();
    expect(router.state.location.pathname).toBe('/platform/login');
  });
});

it('orders core, installed modules including inbox, then management without removed pages', async () => {
  mockFetch({ 'GET /api/auth/me': { ...me, memberships: [{ ...me.memberships[0], permissions: [...PERMISSIONS] }] } });
  renderAt('/');
  const nav = (await screen.findAllByRole('navigation', { name: tr.nav.label }))[0];
  // Each module is its own entry, opening its own screen (owner 2026-12-11).
  await within(nav).findByRole('link', { name: tr.nav.inbox });
  await userEvent.click(within(nav).getByText('Yönetim'));
  expect(within(nav).getAllByRole('link').map(a => a.getAttribute('href'))).toEqual([
    '/', '/knowledge', '/?add=module', '/inbox', '/content', '/social', '/ads', '/materials', '/prospects', '/outreach', '/calls',
    '/budget', '/users', '/showcase', '/setup', '/capabilities', '/agents',
  ]);
  expect(within(nav).queryByText('İş takibi')).not.toBeInTheDocument();
  expect(within(nav).queryByText('Günlük')).not.toBeInTheDocument();
});

it.each([['posts', 'content'], ['materials', 'materials'], ['content', 'content'], ['social', 'social'], ['ads', 'ads'], ['ideas', 'ideas'], ['results', 'results'], ['daily', 'ideas'], ['replies', 'replies']])('gates /%s before any business query', async (path, module) => {
  const calls = mockFetch({ 'GET /api/auth/me': me, 'GET /api/workspace/modules': coreModules });
  renderAt(`/${path}`);
  expect(await screen.findByRole('heading', { name: 'Bu modül çalışma alanına eklenmemiş' })).toBeVisible();
  expect(screen.getByRole('link', { name: 'Modülü incele' })).toHaveAttribute('href', `/modules/${module}`);
  expect(calls.some(c => c.path.startsWith('/api/studio/') || c.path.startsWith('/api/content/'))).toBe(false);
});

it('opens Takvim, its own screen, with the social module alone, and lists it for a social member', async () => {
  const socialOnly = { ...coreModules, modules: coreModules.modules.map(m => (m.blueprint.id === 'social' ? { ...m, installed: true } : m)) };
  const member = { ...me, memberships: [{ ...me.memberships[0], permissions: ['social.work' as const] }] };
  mockFetch({ 'GET /api/auth/me': member, 'GET /api/workspace/modules': socialOnly, 'GET /api/content/posts': { rows: [], next_cursor: null, counts: { all: 0, you: 0, stages: {} }, days: [], days_more: 0, composer: { allowed: false, files_allowed: false, stops: [], advice: [], connected: [] }, knowledge_empty: false, brake: null, as_of: '2026-11-20T09:00:00Z' } });
  renderAt('/social');
  const name = socialOnly.modules.find(m => m.blueprint.id === 'social')!.blueprint.name;
  expect(await screen.findByRole('heading', { level: 1, name })).toBeInTheDocument();
  expect(await screen.findByRole('list', { name: 'Ay' })).toBeInTheDocument();
  const nav = (await screen.findAllByRole('navigation', { name: tr.nav.label }))[0];
  expect(await within(nav).findByRole('link', { name })).toHaveAttribute('href', '/social');
});

it('offers a module installation link when a read reports MODULE_NOT_INSTALLED', async () => {
  mockFetch({ 'GET /api/auth/me': me, 'GET /api/budget/items': withStatus(409, { code: 'MODULE_NOT_INSTALLED', message: 'removed', details: { module: 'ads' } }) });
  renderAt('/budget');
  expect(await screen.findByRole('link', { name: 'Modülü incele' })).toHaveAttribute('href', '/modules/ads');
  expect(screen.getByText(tr.gates.moduleBody)).toBeVisible();
});

it('narrows the side menu to its icons and keeps the choice', async () => {
  window.localStorage.removeItem('jeeta.sidebar');
  mockFetch({ 'GET /api/auth/me': me, 'GET /api/workspace': workspace });
  const first = renderAt('/');
  const user = userEvent.setup();
  const sidebar = await screen.findByTestId('sidebar');
  expect(sidebar).toHaveAttribute('data-collapsed', 'false');
  await user.click(screen.getByRole('button', { name: tr.shell.account }));
  await user.click(await screen.findByRole('menuitem', { name: tr.nav.collapse }));
  expect(sidebar).toHaveAttribute('data-collapsed', 'true');
  // Icons only, each still named for a screen reader and as a tooltip.
  const home = within(sidebar).getByRole('link', { name: tr.nav.flow });
  expect(home).toHaveAttribute('title', tr.nav.flow);
  first.unmount();
  mockFetch({ 'GET /api/auth/me': me, 'GET /api/workspace': workspace });
  renderAt('/');
  expect(await screen.findByTestId('sidebar')).toHaveAttribute('data-collapsed', 'true');
  await user.click(screen.getByRole('button', { name: tr.shell.account }));
  await user.click(await screen.findByRole('menuitem', { name: tr.nav.expand }));
  expect(screen.getByTestId('sidebar')).toHaveAttribute('data-collapsed', 'false');
  window.localStorage.removeItem('jeeta.sidebar');
});
