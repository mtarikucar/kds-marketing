import { describe, expect, it } from 'vitest';
import { act, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import tr from '@/i18n/tr.json';
import en from '@/i18n/en.json';
import { flatten } from '@/i18n/flatten';
import { PERMISSIONS, type MeOut } from '@/api/types';
import { WS_ID, me, workspace } from '@/test/fixtures';
import { mockFetch, renderAt, withStatus } from '@/test/render';
import { coreModules, legacyModules } from '@/test/modules';
import type { FlowNode } from '@/api/flow';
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
    await userEvent.click(await within(nav).findByRole('button', { name: /^Tümü/ }));
    for (const label of [tr.nav.flow, tr.nav.showcase, tr.nav.knowledge]) {
      expect(within(nav).getByRole('link', { name: label })).toBeInTheDocument();
    }
    await userEvent.click(within(nav).getByRole('button', { name: tr.nav.settings }));
    for (const label of [
      tr.nav.capabilities,
      tr.nav.budget,
      tr.nav.users,
      tr.nav.agents,
      tr.nav.setup,
    ]) {
      expect(await screen.findByRole('menuitem', { name: label })).toHaveAttribute('href');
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
    await user.click(within(drawer).getByRole('button', { name: /^Tümü/ }));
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
    await userEvent.click(within(nav).getByRole('button', { name: /^Tümü/ }));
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

  it('shows the knowledge base and the showcase alone in a new workspace', async () => {
    mockFetch({ 'GET /api/auth/me': me, 'GET /api/workspace/modules': coreModules });
    renderAt('/');
    const nav = (await screen.findAllByRole('navigation', { name: tr.nav.label }))[0];
    expect(within(nav).queryByRole('link', { name: tr.nav.inbox })).not.toBeInTheDocument();
    expect(within(nav).getByRole('link', { name: tr.nav.knowledge })).toBeInTheDocument();
    expect(within(nav).getByRole('link', { name: tr.nav.showcase })).toHaveAttribute('href', '/showcase');
    expect(within(nav).queryByRole('button', { name: /^Tümü/ })).not.toBeInTheDocument();
    expect(within(nav).queryByRole('link', { name: tr.nav.studio })).not.toBeInTheDocument();
  });

  it('adds arbitrary installed blueprints to navigation without accepting external paths', async () => {
    const custom = { ...legacyModules.modules[0], required: false, blueprint: {
      id: 'quality-control', name: 'Kalite kontrol', description: '', version: '1', requirements: [], workflow: [], builtin: false,
    } };
    mockFetch({ 'GET /api/auth/me': me, 'GET /api/workspace/modules': { ...coreModules, modules: [...coreModules.modules, custom] } });
    renderAt('/');
    const nav = (await screen.findAllByRole('navigation', { name: tr.nav.label }))[0];
    await userEvent.click(await within(nav).findByRole('button', { name: /^Tümü/ }));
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

describe('the pinned modules', () => {
  const everything: MeOut = { ...me, memberships: [{ ...me.memberships[0], permissions: [...PERMISSIONS] }] };
  const menu = async () => within((await screen.findAllByRole('navigation', { name: tr.nav.label }))[0]);
  const hrefs = (nav: Awaited<ReturnType<typeof menu>>) => nav.getAllByRole('link').map((a) => a.getAttribute('href'));
  const PINS = ['/', '/showcase', '/inbox', '/social', '/content', '/prospects', '/ads'];

  it('stand in the menu in their order, the rest under Tümü', async () => {
    mockFetch({ 'GET /api/auth/me': everything });
    renderAt('/');
    const nav = await menu();
    await nav.findByRole('link', { name: tr.nav.inbox });
    expect(hrefs(nav)).toEqual(PINS);
    // Gelen kutusu and Kişiler open one screen: one entry.
    await userEvent.click(nav.getByRole('button', { name: 'Tümü (9)' }));
    expect(hrefs(nav)).toEqual([...PINS, '/knowledge', '/materials', '/outreach', '/calls']);
    await userEvent.click(nav.getByRole('button', { name: 'Daha az' }));
    expect(hrefs(nav)).toEqual(PINS);
  });

  it('are put there and taken off in the menu', async () => {
    const calls = mockFetch({ 'GET /api/auth/me': everything, 'PUT /api/workspace/pins': { ...legacyModules, pinned: ['calls'] } });
    renderAt('/');
    const nav = await menu();
    await userEvent.click(await nav.findByRole('button', { name: /^Tümü/ }));
    await userEvent.click(nav.getByRole('button', { name: 'Aramalar menüye sabitle' }));
    const sent = () => calls.filter((c) => c.method === 'PUT').map((c) => c.body);
    await waitFor(() => expect(sent()).toEqual([{ module_ids: ['inbox', 'social', 'content', 'prospects', 'ads', 'calls'] }]));
    await userEvent.click(await nav.findByRole('button', { name: 'Aramalar menüden kaldır' }));
    await waitFor(() => expect(sent()[1]).toEqual({ module_ids: [] }));
  });

  it('are not changed by a member who may not manage modules', async () => {
    mockFetch({ 'GET /api/auth/me': { ...me, memberships: [{ ...me.memberships[0], permissions: PERMISSIONS.filter((p) => p !== 'capabilities.manage') }] } });
    renderAt('/');
    const nav = await menu();
    await userEvent.click(await nav.findByRole('button', { name: /^Tümü/ }));
    expect(nav.queryByRole('button', { name: /sabitle|kaldır/ })).not.toBeInTheDocument();
  });

  it('keep in sight what waits in the others, and open on a page of theirs', async () => {
    const node = { id: 'calls', name: 'Aramalar', installed: true, waits: [{ unit: 'approval', count: 3 }], inputs: [], outputs: [], work: 0 } as unknown as FlowNode;
    mockFetch({ 'GET /api/auth/me': everything, 'GET /api/flow': { kinds: [], nodes: [node], edges: [], loose: [], sources: [] } });
    const first = renderAt('/budget');
    expect(await (await menu()).findByRole('button', { name: /^Tümü \(9\)\s*3 onay/ })).toBeInTheDocument();
    first.unmount();
    const calls = renderAt('/calls');
    const nav = await menu();
    expect(await nav.findByRole('link', { name: /^Aramalar/ })).toHaveAttribute('aria-current', 'page');
    expect(nav.getByRole('button', { name: 'Daha az' })).toHaveAttribute('aria-expanded', 'true');
    // Shut by hand here, it is open again on coming back.
    await userEvent.click(nav.getByRole('button', { name: 'Daha az' }));
    await userEvent.click(nav.getByRole('link', { name: tr.nav.showcase }));
    await act(() => calls.router.navigate('/calls'));
    expect(await nav.findByRole('button', { name: 'Daha az' })).toBeInTheDocument();
  });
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

describe('the place of the businesses', () => {
  const OTHER = '0190a000-0000-7000-8000-0000000000aa';
  const two: MeOut = { ...me, memberships: [...me.memberships, { ...me.memberships[0], membership_id: OTHER, workspace_id: OTHER, workspace_name: 'Kahveci' }] };

  it('only switches between them, and their old page leads to the flow', async () => {
    mockFetch({ 'GET /api/auth/me': two, 'GET /api/workspace': workspace });
    const { router } = renderAt('/customers');
    const sidebar = await screen.findByTestId('sidebar');
    expect(within(sidebar).getByRole('combobox', { name: tr.shell.switchWorkspace })).toBeInTheDocument();
    await waitFor(() => expect(router.state.location.pathname).toBe('/'));
    expect(within(sidebar).queryByRole('link', { name: 'İşletmeler' })).not.toBeInTheDocument();
  });

  it('switches from the narrow menu too', async () => {
    window.localStorage.setItem('jeeta.sidebar', 'collapsed');
    const calls = mockFetch({ 'GET /api/auth/me': two, 'GET /api/workspace': workspace, 'POST /api/auth/switch-workspace': { ...two, current_workspace: OTHER } });
    renderAt('/');
    const user = userEvent.setup();
    await user.click(within(await screen.findByTestId('sidebar')).getByRole('button', { name: tr.shell.switchWorkspace }));
    await user.click(await screen.findByRole('menuitem', { name: 'Kahveci' }));
    await waitFor(() => expect(calls.find((c) => c.path === '/api/auth/switch-workspace')?.body).toEqual({ workspace_id: OTHER }));
    window.localStorage.removeItem('jeeta.sidebar');
  });
});
