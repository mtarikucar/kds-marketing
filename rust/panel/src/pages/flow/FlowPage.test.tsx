import { describe, expect, it, vi } from 'vitest';
import { act, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { GraphOut } from '@/api/flow';
import { me } from '@/test/fixtures';
import { legacyModules } from '@/test/modules';
import { mockFetch, renderAt, withStatus } from '@/test/render';

const node = (id: string, name: string, consumes: string[], produces: string[], extra: Partial<GraphOut['nodes'][number]> = {}) => ({
  id, name, description: '', builtin: true, installed: true, required: false, consumes, produces, agents: 0, ready: true, work: 0, inputs: [], ...extra,
});
const graph: GraphOut = {
  kinds: [],
  nodes: [
    node('prospects', 'Aday bulma', ['knowledge'], ['lead']),
    node('outreach', 'Campaigns', ['knowledge', 'lead', 'person'], ['engagement']),
    node('trend-radar', 'Trend radarı', [], ['trend'], { builtin: false, inputs: [] }),
    node('content', 'Content', ['trend', 'olay'], ['content_package'], { inputs: [{ kind: 'trend', waiting: 2, from: ['trend-radar'] }] }),
  ],
  edges: [
    { from: 'prospects', to: 'outreach', kind: 'lead', native: true, waiting: 4, moved: 0 },
    { from: 'trend-radar', to: 'content', kind: 'trend', native: false, waiting: 2, moved: 3 },
  ],
  loose: [{ module: 'content', kind: 'olay', side: 'input' }],
};
const activeMe = { ...me, memberships: me.memberships.map(m => ({ ...m, workspace_status: 'active' as const })) };

describe('the flow screen', () => {
  it('draws the modules, what waits, and what nothing feeds; a module opens as itself', async () => {
    mockFetch({ 'GET /api/auth/me': activeMe, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': graph });
    renderAt('/flow');
    expect(await screen.findByRole('heading', { level: 1, name: 'Flow' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Feedback arrows' })).not.toBeInTheDocument();
    const map = await screen.findByRole('group', { name: 'Module map' });
    expect(within(map).getByRole('button', { name: 'Content: 2 jobs waiting for you' })).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Status' }));
    // Only what waits untaken is trouble; an input nothing feeds is not.
    expect(screen.queryByText(/No installed module produces/)).not.toBeInTheDocument();
    expect(screen.getByText('Stuck')).toBeInTheDocument();
    expect(screen.getByText(/^Aday bulma → Campaigns: .* waiting over 7 days$/)).toBeInTheDocument();
    await userEvent.click(within(map).getByRole('button', { name: /^Content/ }));
    // The module itself takes the map's place; what it takes and makes in full stands behind its details.
    expect(screen.queryByRole('group', { name: 'Module map' })).not.toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Open' })).toHaveAttribute('href', '/content');
    await userEvent.click(screen.getByRole('button', { name: 'Details' }));
    expect(screen.getAllByRole('heading', { level: 2, name: 'Content' })).toHaveLength(2);
    expect(screen.getByText('Fed by: Trend radarı')).toBeInTheDocument();
    expect(screen.getByText('No installed module produces this.')).toBeInTheDocument();
  });

  it('gathers shift-picked boxes into a named group, folds it into one box and unfolds it', async () => {
    window.localStorage.clear();
    mockFetch({ 'GET /api/auth/me': activeMe, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': graph, 'PUT /api/flow/canvas': null });
    const user = userEvent.setup();
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Module map' });
    // Groups, bends and line styles belong to placing the boxes by hand.
    await userEvent.click(screen.getByRole('button', { name: 'Tidy', pressed: true }));
    await user.keyboard('{Shift>}');
    await user.click(within(map).getByRole('button', { name: /^Content/ }));
    await user.click(within(map).getByRole('button', { name: /^Trend radarı(:|$)/ }));
    await user.keyboard('{/Shift}');
    expect(screen.getByRole('status', { name: '2 boxes picked' })).toBeInTheDocument();
    await user.click(within(screen.getByRole('toolbar', { name: 'Selection' })).getByRole('button', { name: 'Group' }));
    const name = screen.getByRole('textbox', { name: 'Group name' });
    await user.clear(name);
    await user.type(name, 'Production');
    expect(within(map).getByRole('button', { name: 'Production' })).toBeInTheDocument();
    await user.click(within(map).getByRole('button', { name: 'Production: Fold' }));
    expect(within(map).queryByRole('button', { name: /^Content/ })).not.toBeInTheDocument();
    const stored = JSON.parse(window.localStorage.getItem(Object.keys(window.localStorage).find(k => k.startsWith('jeeta.flow.canvas.'))!)!);
    expect(stored.groups[0]).toMatchObject({ name: 'Production', collapsed: true });
    await user.click(within(map).getByRole('button', { name: 'Production' }));
    await user.click(screen.getByRole('button', { name: 'Unfold' }));
    expect(within(map).getByRole('button', { name: /^Content/ })).toBeInTheDocument();
  });

  it('frames boxes with the mouse, takes them off with Del, brings them back with undo and keeps the map on the server', async () => {
    window.localStorage.clear();
    const calls = mockFetch({ 'GET /api/auth/me': activeMe, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': graph, 'PUT /api/flow/canvas': null });
    const user = userEvent.setup();
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Module map' });
    await user.pointer([
      { keys: '[MouseLeft>]', target: map, coords: { clientX: -5000, clientY: -5000 } },
      { target: map, coords: { clientX: 0, clientY: 0 } },
      { target: map, coords: { clientX: 5000, clientY: 5000 } },
      { keys: '[/MouseLeft]', target: map },
    ]);
    expect(screen.getByRole('status', { name: '4 boxes picked' })).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await user.keyboard('{Shift>}');
    await user.click(within(map).getByRole('button', { name: /^Content/ }));
    await user.keyboard('{/Shift}{Delete}');
    expect(within(map).queryByRole('button', { name: /^Content/ })).not.toBeInTheDocument();
    await user.keyboard('{Control>}z{/Control}');
    expect(within(map).getByRole('button', { name: /^Content/ })).toBeInTheDocument();
    await user.keyboard('{Control>}{Shift>}z{/Shift}{/Control}');
    expect(within(map).queryByRole('button', { name: /^Content/ })).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Bring back what you took off (1)' }));
    expect(within(map).getByRole('button', { name: /^Content/ })).toBeInTheDocument();
    await waitFor(() => expect(calls.some(c => c.method === 'PUT' && c.path === '/api/flow/canvas')).toBe(true));
    const saved = calls.filter(c => c.method === 'PUT' && c.path === '/api/flow/canvas').at(-1)?.body as { canvas: { hidden: string[] } };
    expect(saved.canvas.hidden).toEqual([]);
  });

  it('nests groups: each folds on its own and a folded group adds up what waits inside', async () => {
    window.localStorage.clear();
    const canvas = { v: 1, pos: {}, hidden: [], bends: {}, route: 'square', groups: [
      { id: 'o', name: 'All', color: '#6366f1', members: ['grp:i', 'prospects'], collapsed: false },
      { id: 'i', name: 'Production', color: '#10b981', members: ['content', 'trend-radar'], collapsed: false },
    ] };
    mockFetch({ 'GET /api/auth/me': activeMe, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': { ...graph, canvas }, 'PUT /api/flow/canvas': null });
    const user = userEvent.setup();
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Module map' });
    // Groups, bends and line styles belong to placing the boxes by hand.
    await userEvent.click(screen.getByRole('button', { name: 'Tidy', pressed: true }));
    await user.click(await within(map).findByRole('button', { name: 'Production: Fold' }));
    expect(within(map).queryByRole('button', { name: /^Content/ })).not.toBeInTheDocument();
    expect(within(map).getByRole('button', { name: 'All' })).toBeInTheDocument();
    expect(within(map).getByRole('button', { name: /^Aday bulma(:|$)/ })).toBeInTheDocument();
    await user.click(within(map).getByRole('button', { name: 'All: Fold' }));
    expect(within(map).queryByRole('button', { name: 'Production' })).not.toBeInTheDocument();
    expect(within(map).queryByRole('button', { name: /^Aday bulma(:|$)/ })).not.toBeInTheDocument();
    expect(within(within(map).getByRole('button', { name: 'All' })).getByText('2')).toBeInTheDocument();
  });

  it('groups a group together with another box', async () => {
    window.localStorage.clear();
    const canvas = { v: 1, pos: {}, hidden: [], bends: {}, route: 'square', groups: [{ id: 'i', name: 'Production', color: '#10b981', members: ['content', 'trend-radar'], collapsed: false }] };
    mockFetch({ 'GET /api/auth/me': activeMe, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': { ...graph, canvas }, 'PUT /api/flow/canvas': null });
    const user = userEvent.setup();
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Module map' });
    // Groups, bends and line styles belong to placing the boxes by hand.
    await userEvent.click(screen.getByRole('button', { name: 'Tidy', pressed: true }));
    await user.click(await within(map).findByRole('button', { name: 'Production' }));
    await user.keyboard('{Shift>}');
    await user.click(within(map).getByRole('button', { name: /^Aday bulma(:|$)/ }));
    await user.keyboard('{/Shift}');
    await user.click(within(screen.getByRole('toolbar', { name: 'Selection' })).getByRole('button', { name: 'Group' }));
    await waitFor(() => {
      const stored = JSON.parse(window.localStorage.getItem(Object.keys(window.localStorage).find(k => k.startsWith('jeeta.flow.canvas.'))!)!) as { groups: { id: string; members: string[] }[] };
      const outer = stored.groups.find(x => x.id !== 'i');
      expect(outer?.members.sort()).toEqual(['grp:i', 'prospects']);
      expect(stored.groups.find(x => x.id === 'i')?.members).toEqual(['content', 'trend-radar']);
    });
    expect(within(map).getByRole('button', { name: 'Production' })).toBeInTheDocument();
  });

  it('shows a change made on another device or tab without a reload', async () => {
    window.localStorage.clear();
    const answers: Record<string, unknown> = { 'GET /api/auth/me': activeMe, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': { ...graph, canvas: { v: 1, pos: {}, groups: [], hidden: [], bends: {}, route: 'square' } }, 'PUT /api/flow/canvas': null };
    mockFetch(answers as Parameters<typeof mockFetch>[0]);
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Module map' });
    expect(within(map).getByRole('button', { name: /^Content/ })).toBeInTheDocument();
    answers['GET /api/flow'] = { ...graph, canvas: { v: 1, pos: {}, groups: [], hidden: ['content'], bends: {}, route: 'square' } };
    const other = new BroadcastChannel(`jeeta.flow.${activeMe.current_workspace}`);
    other.postMessage('changed');
    await waitFor(() => expect(within(map).queryByRole('button', { name: /^Content/ })).not.toBeInTheDocument());
    other.close();
  });

  it('switches between circuit and straight lines and opens the map menu on a right click', async () => {
    window.localStorage.clear();
    mockFetch({ 'GET /api/auth/me': activeMe, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': { ...graph, canvas: { v: 1, pos: {}, groups: [], hidden: [], bends: { 'trend-radar>content': [{ x: 10, y: 10 }] }, route: 'square' } } });
    const user = userEvent.setup();
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Module map' });
    // Groups, bends and line styles belong to placing the boxes by hand.
    await userEvent.click(screen.getByRole('button', { name: 'Tidy', pressed: true }));
    await user.click(screen.getByRole('button', { name: 'Circuit lines', pressed: true }));
    expect(screen.getByRole('button', { name: 'Circuit lines', pressed: false })).toBeInTheDocument();
    await user.pointer({ keys: '[MouseRight]', target: within(map).getByRole('button', { name: 'Trend radarı → Content' }) });
    const menu = screen.getByRole('menu', { name: 'Map menu' });
    await user.click(within(menu).getByRole('menuitem', { name: 'Remove bends' }));
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
  });
});

describe('the sources on the map', () => {
  const managing = { ...activeMe, memberships: activeMe.memberships.map(m => ({ ...m, permissions: [...m.permissions, 'capabilities.manage' as const] })) };
  const withSources: GraphOut = {
    ...graph,
    nodes: graph.nodes.map(n => (n.id === 'outreach' ? { ...n, accepts: ['mailbox', 'whatsapp_cloud'] } : n)),
    sources: [
      { capability_id: 'c1', name: 'Shop', kind_key: 'shop_mcp', group: 'commerce', status: 'verified', feeds: [], linked: [] },
      { capability_id: 'c2', name: 'Ad account', kind_key: 'meta_ads', group: 'ads', status: 'verified', feeds: [], linked: [] },
    ],
    workers: [
      { id: 'agent:k1', kind: 'agent', name: 'content-routine', model: null, every_minutes: 60, last_seen_at: '2026-12-11T16:01:00Z', calls: 120, feeds: ['content'] },
      { id: 'model:reply', kind: 'model', name: 'claude-haiku-5-5', model: 'claude-haiku-5-5', every_minutes: null, last_seen_at: null, calls: 0, feeds: [] },
    ],
  };

  it('adds from one button that leads three ways', async () => {
    mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': withSources });
    const user = userEvent.setup();
    renderAt('/flow');
    await user.click(await screen.findByRole('button', { name: 'Add' }));
    expect(screen.getAllByRole('menuitem').map(i => i.textContent)).toEqual([expect.stringMatching(/^Module from the store/), expect.stringMatching(/^Your own module/), expect.stringMatching(/^Account or agent/)]);
    await user.click(screen.getByRole('menuitem', { name: /^Account or agent/ }));
    expect(await screen.findByRole('heading', { name: 'Account or agent' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Connect an agent' })).toHaveAttribute('href', '/agents?connect=1');
    await user.click(screen.getByRole('button', { name: 'Add' }));
    await user.click(screen.getByRole('menuitem', { name: /^Your own module/ }));
    expect(await screen.findByRole('button', { name: 'My modules', pressed: true })).toBeInTheDocument();
  });

  it('sends the old add-a-module links to the store', async () => {
    mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': withSources });
    renderAt('/?add=module');
    expect(await screen.findByRole('heading', { level: 1, name: 'Store' })).toBeInTheDocument();
  });

  it('keeps every tool of the map in the one bar', async () => {
    mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': withSources });
    renderAt('/flow');
    const bar = await screen.findByRole('toolbar', { name: 'Map tools' });
    for (const name of ['Connect', 'Select (V)', 'Pan (H)', 'Tidy', 'Show modules you could add', 'Status', 'Jobs', 'Undo', 'Redo', 'Zoom in', 'Zoom out', 'Fit to screen']) expect(within(bar).getByRole('button', { name })).toBeInTheDocument();
    // Arranging by hand has two tools of its own.
    await userEvent.click(within(bar).getByRole('button', { name: 'Tidy' }));
    expect(within(bar).getByRole('button', { name: 'Group' })).toBeInTheDocument();
    expect(within(bar).getByRole('button', { name: 'Circuit lines' })).toBeInTheDocument();
  });

  describe('the plus where the work stops', () => {
    const [first, ...others] = legacyModules.modules;
    const put = (id: string, consumes: string[], produces: string[], installed: boolean) => ({ ...first, installed, required: false, blueprint: { ...others[0].blueprint, id, name: id, builtin: true, consumes, produces } });
    const registry = { ...legacyModules, modules: [put('inbox', ['knowledge'], ['person'], true), put('calls', ['person'], ['engagement'], false), put('ads', ['knowledge'], ['lead'], false)] };
    const empty = { offers: [], own: [], quotes: [], orders: [], payout: null, prices_open: false, taken_modules: [], code_modules: [], reviewer: false };
    const inbox = node('inbox', 'Inbox', ['knowledge'], ['person']);
    const young = { ...graph, nodes: [inbox], edges: [], loose: [{ module: 'inbox', kind: 'person', side: 'output' }] };
    const base = { 'GET /api/workspace/modules': registry, 'GET /api/showcase': empty, 'GET /api/flow': young };

    it('adds what takes the module on, and connects it', async () => {
      const calls = mockFetch({ ...base, 'GET /api/auth/me': managing, 'PUT /api/workspace/modules/calls': registry, 'POST /api/flow/wires': young });
      renderAt('/flow');
      await userEvent.click(await screen.findByRole('button', { name: `After ${inbox.name}` }));
      const card = await screen.findByRole('dialog', { name: `After ${inbox.name}` });
      // Only the module that takes what this one gives; then the other ways to add.
      expect(within(card).queryByRole('button', { name: 'Add: ads' })).not.toBeInTheDocument();
      for (const name of ['Module from the store', 'Your own module', 'Account or agent']) expect(within(card).getByRole('button', { name })).toBeInTheDocument();
      await userEvent.click(within(card).getByRole('button', { name: 'Add: calls' }));
      await waitFor(() => expect(calls.find(c => c.path === '/api/flow/wires')?.body).toEqual({ from: 'inbox', to: 'calls', connected: true }));
      await waitFor(() => expect(screen.queryByRole('dialog', { name: `After ${inbox.name}` })).not.toBeInTheDocument());
    });

    it('suggests there what most businesses use, adds it at a touch, and closes it for good', async () => {
      const offer = { offer_id: 'o1', title: 'Kargo', seller: 'Başka işletme', summary: '', consumes: ['person'], produces: [], pricing: { kind: 'free' } };
      const numbers = { modules: [{ offer_id: 'o1', businesses: 34 }], wanted: [] };
      const calls = mockFetch({ ...base, 'GET /api/auth/me': managing, 'GET /api/showcase': { ...empty, offers: [offer] }, 'GET /api/showcase/numbers': numbers, 'PUT /api/flow/canvas': {} });
      const { unmount } = renderAt('/flow');
      const near = await screen.findByRole('region', { name: `Suggested after ${inbox.name}: Kargo` });
      expect(near).toHaveTextContent(/Başka işletme.*34/);
      // An offer is read first: there is nothing to add it with here.
      expect(within(near).getByRole('button', { name: 'See it: Kargo' })).toBeInTheDocument();
      expect(within(near).queryByRole('button', { name: 'Add: Kargo' })).not.toBeInTheDocument();
      await userEvent.click(within(near).getByRole('button', { name: 'Close the suggestion: Kargo' }));
      expect(screen.queryByRole('region', { name: /^Suggested after/ })).not.toBeInTheDocument();
      expect(screen.getByRole('button', { name: `After ${inbox.name}` })).toBeInTheDocument();
      await waitFor(() => expect(calls.find(c => c.path === '/api/flow/canvas')?.body).toMatchObject({ canvas: { closedSuggestions: ['inbox>o1'] } }));
      unmount();
      window.localStorage.clear();
      const again = mockFetch({ ...base, 'GET /api/auth/me': managing, 'GET /api/showcase/numbers': { modules: [], wanted: [] }, 'PUT /api/workspace/modules/calls': registry, 'POST /api/flow/wires': young });
      renderAt('/flow');
      await userEvent.click(within(await screen.findByRole('region', { name: `Suggested after ${inbox.name}: calls` })).getByRole('button', { name: 'Add: calls' }));
      await waitFor(() => expect(again.find(c => c.path === '/api/flow/wires')?.body).toEqual({ from: 'inbox', to: 'calls', connected: true }));
    });

    it('adds what feeds the module from its own view, and reads an offer before taking it', async () => {
      const offer = { offer_id: 'o1', title: 'Kargo', seller: 'Başka işletme', summary: '', consumes: ['person'], produces: [], pricing: { kind: 'free' } };
      const calls = mockFetch({ ...base, 'GET /api/auth/me': managing, 'GET /api/showcase': { ...empty, offers: [offer] }, 'GET /api/workspace/modules': { ...registry, modules: [registry.modules[0], put('ads', [], ['knowledge'], false)] },
        'PUT /api/workspace/modules/ads': registry, 'POST /api/flow/wires': young, 'GET /api/flow/modules/inbox/records': { module_id: 'inbox', view: 'produced', records: [] } });
      const { router } = renderAt('/?module=inbox');
      await userEvent.click(await screen.findByRole('button', { name: 'Knowledge card: add' }));
      await userEvent.click(await screen.findByRole('button', { name: 'Add: ads' }));
      await waitFor(() => expect(calls.find(c => c.path === '/api/flow/wires')?.body).toEqual({ from: 'ads', to: 'inbox', connected: true }));
      await userEvent.click(await screen.findByRole('button', { name: 'Person: add' }));
      await userEvent.click(await screen.findByRole('button', { name: 'See it: Kargo' }));
      expect(router.state.location.pathname).toBe('/showcase/o1');
    });

    it('is not there where everything is taken, nor for who may not manage', async () => {
      mockFetch({ ...base, 'GET /api/auth/me': managing, 'GET /api/flow': { ...young, loose: [] } });
      const { unmount } = renderAt('/flow');
      await screen.findByRole('group', { name: 'Module map' });
      expect(screen.queryByRole('button', { name: `After ${inbox.name}` })).not.toBeInTheDocument();
      unmount();
      mockFetch({ ...base, 'GET /api/auth/me': { ...managing, memberships: managing.memberships.map(m => ({ ...m, permissions: m.permissions.filter(p => p !== 'capabilities.manage') })) } });
      renderAt('/flow');
      await screen.findByRole('group', { name: 'Module map' });
      expect(screen.queryByRole('button', { name: `After ${inbox.name}` })).not.toBeInTheDocument();
    });
  });

  it('makes an own module that takes a kind Jeeta never named', async () => {
    vi.spyOn(Math, 'random').mockReturnValue(0.5);
    const calls = mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': withSources, 'GET /api/showcase': { offers: [], own: [], quotes: [], orders: [], payout: null, prices_open: false, taken_modules: [], code_modules: [], reviewer: false }, 'PUT /api/workspace/modules/yorum-analizi-i': legacyModules });
    const user = userEvent.setup();
    renderAt('/showcase?tab=own');
    await user.click(await screen.findByRole('button', { name: /^Define it yourself/ }));
    const form = screen.getByRole('form', { name: 'New module' });
    await user.type(within(form).getByLabelText('Name'), 'Yorum analizi');
    await user.type(within(form).getByLabelText('Its job'), 'Gönderileri oku{Enter}Duyguyu çıkar');
    const takes = within(form).getByRole('group', { name: 'Which records should come to this module?' });
    await user.click(within(takes).getByRole('button', { name: 'Post' }));
    const gives = within(form).getByRole('group', { name: 'Which records does this module produce?' });
    await user.type(within(gives).getByLabelText('New kind'), 'Duygu Analizi{Enter}');
    expect(within(gives).getByRole('button', { name: 'duygu analizi', pressed: true })).toBeInTheDocument();
    // The new kind gets its format: what a record of it carries.
    const format = within(form).getByRole('group', { name: 'duygu analizi format' });
    await user.click(within(format).getByRole('button', { name: 'Add field' }));
    await user.type(within(format).getByLabelText('Field name'), 'Duygu');
    await user.click(within(format).getByRole('button', { name: 'Add field' }));
    await user.type(within(format).getAllByLabelText('Field name')[1], 'puan');
    await user.selectOptions(within(format).getAllByLabelText('Type')[1], 'number');
    await user.click(within(form).getByRole('button', { name: 'Create' }));
    await waitFor(() => expect(calls.some(c => c.method === 'PUT' && c.path === '/api/workspace/modules/yorum-analizi-i')).toBe(true));
    const put = calls.find(c => c.method === 'PUT' && c.path === '/api/workspace/modules/yorum-analizi-i')!;
    vi.restoreAllMocks();
    expect(put.body).toMatchObject({ blueprint: { name: 'Yorum analizi', workflow: ['Gönderileri oku', 'Duyguyu çıkar'], consumes: ['post'], produces: ['duygu_analizi'], builtin: false,
      formats: [{ kind: 'duygu_analizi', fields: [{ name: 'duygu', type: 'text', required: true }, { name: 'puan', type: 'number', required: false }] }] } });
  });

  it('draws the scheduled agents and models that work the modules', async () => {
    mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': withSources });
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Module map' });
    await userEvent.click(within(map).getByRole('button', { name: 'content-routine: hourly' }));
    expect(screen.getByText('Scheduled agent · hourly')).toBeInTheDocument();
    expect(within(map).getByRole('button', { name: 'Auto-reply · claude-haiku-5-5: AI model' })).toBeInTheDocument();
  });

  it('draws an agent on a topic by itself as its own card, meets its line there and cuts it', async () => {
    const key = '0190a0b0-0000-7000-8000-000000000001', own = `agent-${key}`;
    const alone: GraphOut = {
      ...withSources,
      workers: [{ ...withSources.workers![0], id: `agent:${key}`, name: 'Araştırmacı', every_minutes: null, feeds: [] }],
      outside: [{ id: own, name: 'Araştırmacı', inputs: [], outputs: ['lead'] }],
      edges: [...graph.edges, { from: own, to: 'outreach', kind: 'lead', native: false, waiting: 2, moved: 3 }],
    };
    const calls = mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': alone, 'POST /api/flow/wires': alone });
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Module map' });
    await userEvent.click(within(map).getByRole('button', { name: 'Araştırmacı: Agent' }));
    expect(screen.getByText('Goes to: Campaigns')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Add an output' })).toBeInTheDocument();
    await userEvent.click(within(map).getByRole('button', { name: /Araştırmacı.*Campaigns/ }));
    await userEvent.keyboard('{Delete}');
    await waitFor(() => expect(calls.find(c => c.path === '/api/flow/wires')?.body).toMatchObject({ from: own, to: 'outreach', connected: false }));
  });

  it('puts a source on the topic it feeds, and offers an account only where the module acts through it', async () => {
    const calls = mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': withSources, 'POST /api/flow/wires': withSources });
    renderAt('/?module=outreach');
    await userEvent.click(await screen.findByRole('button', { name: 'Lead: add' }));
    expect(screen.queryByRole('button', { name: 'Connect: Ad account' })).not.toBeInTheDocument();
    await userEvent.click(await screen.findByRole('button', { name: 'Connect: Shop' }));
    await waitFor(() => expect(calls.find(c => c.path === '/api/flow/wires')?.body).toEqual({ from: 'src:c1', to: 'outreach', connected: true, kind: 'lead', side: 'input' }));
    await userEvent.click(screen.getByRole('button', { name: 'Add a connection' }));
    expect(await screen.findByRole('heading', { name: 'Campaigns: add a connection' })).toBeInTheDocument();
    expect(screen.queryByRole('list', { name: 'Connected sources' })).not.toBeInTheDocument();
  });

  it('shows each account once, above the module, with what it brings and carries', async () => {
    const acting: GraphOut = {
      ...withSources,
      nodes: withSources.nodes.map(n => (n.id === 'outreach' ? { ...n, produces: ['reply'], connection: { brings: [], carries: [{ kind: 'reply', moved: 196 }] } } : n)),
      sources: [
        { capability_id: 'c3', name: 'Mailbox', kind_key: 'mailbox', group: 'email', status: 'verified', feeds: ['outreach'], linked: [], stands: [{ module: 'outreach', role: 'connection' }] },
        { capability_id: 'c1', name: 'Shop', kind_key: 'shop_mcp', group: 'commerce', status: 'verified', feeds: ['outreach'], linked: ['outreach'], stands: [{ module: 'outreach', role: 'source', topic: 'lead', side: 'input' }] },
      ],
    };
    const calls = mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': acting, 'POST /api/flow/wires': acting });
    renderAt('/?module=outreach');
    const accounts = await screen.findByRole('region', { name: 'Connections' });
    expect(within(accounts).getByRole('button', { name: 'Mailbox' })).toBeInTheDocument();
    expect(within(accounts).getByRole('group', { name: 'What goes out through the accounts' })).toHaveTextContent('Reply196');
    expect(screen.getAllByText('Mailbox')).toHaveLength(1);
    // The one-way source stands on the topic it feeds, and what only the accounts take is no open need.
    const lead = within(screen.getByRole('region', { name: 'Comes in' })).getByRole('group', { name: 'Lead' });
    expect(within(lead).getByRole('button', { name: 'Shop' })).toBeInTheDocument();
    expect(within(screen.getByRole('region', { name: 'Goes out' })).queryByRole('group', { name: 'Reply' })).not.toBeInTheDocument();
    await userEvent.click(within(lead).getByRole('button', { name: 'Take the link to Shop off' }));
    await waitFor(() => expect(calls.find(c => c.path === '/api/flow/wires')?.body).toEqual({ from: 'src:c1', to: 'outreach', connected: false }));
  });

  it('seats an agent in a module, and takes it out again', async () => {
    const seated: GraphOut = {
      ...withSources,
      nodes: withSources.nodes.map(n => (n.id === 'outreach' ? { ...n, seat: ['agent:k1'] } : n)),
      workers: withSources.workers!.map(w => (w.id === 'agent:k1' ? { ...w, seats: ['outreach'] } : w)),
    };
    const calls = mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': withSources, 'POST /api/flow/wires': seated });
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Module map' });
    await userEvent.click(within(map).getByRole('button', { name: 'content-routine: hourly' }));
    await userEvent.click(screen.getByRole('button', { name: 'Seat in a module' }));
    await userEvent.click(within(map).getByRole('button', { name: /^Campaigns/ }));
    await waitFor(() => expect(calls.find(c => c.path === '/api/flow/wires')?.body).toEqual({ from: 'agent:k1', to: 'outreach', connected: true, seat: false }));
  });

  it('shows who sits in a module and takes an agent out of its seat', async () => {
    const seated: GraphOut = {
      ...withSources,
      nodes: withSources.nodes.map(n => (n.id === 'outreach' ? { ...n, seat: ['agent:k1'] } : n)),
      workers: withSources.workers!.map(w => (w.id === 'agent:k1' ? { ...w, seats: ['outreach'] } : w)),
    };
    const calls = mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': seated, 'POST /api/flow/wires': withSources });
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Module map' });
    await userEvent.click(within(map).getByRole('button', { name: /^Campaigns/ }));
    await userEvent.click(screen.getByRole('button', { name: 'content-routine: take out of the seat' }));
    await waitFor(() => expect(calls.find(c => c.path === '/api/flow/wires')?.body).toEqual({ from: 'agent:k1', to: 'outreach', connected: false, seat: false }));
  });

  const hours = (n: number) => new Date(Date.now() - n * 3_600_000).toISOString();
  const touched: GraphOut = {
    ...withSources,
    nodes: [
      ...withSources.nodes.map(n => (n.id === 'content' ? { ...n, description: 'İçerikleri hazırlar.', waits: [{ unit: 'content', count: 3 }, { unit: 'approval', count: 1 }], produces: ['content_package'] } : n)),
      node('social', 'Calendar', ['content_package'], ['post']),
    ],
    edges: [...graph.edges, { from: 'trend-radar', to: 'social', kind: 'trend', native: false, waiting: 0, moved: 1 }],
    workers: [
      { ...withSources.workers![0]!, worked: [{ module: 'content', at: hours(2) }] },
      { ...withSources.workers![0]!, id: 'agent:k2', name: 'video-ajani', every_minutes: null, last_seen_at: hours(0), worked: [{ module: 'content', at: hours(0) }] },
      { ...withSources.workers![0]!, id: 'agent:k3', name: 'aday-ajani', feeds: ['prospects'] },
    ],
  };
  const produced = { id: 'r1', kind: 'content_package', producer: 'content', title: 'Kahve köşesi', summary: '', link: null, data: {}, inputs: [], created_by: null, created_at: hours(3) };

  it('shows a tapped module alone: what comes in, who works it now, what waits, what goes out', async () => {
    mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': touched, 'GET /api/flow/modules/content/records': { module_id: 'content', view: 'produced', records: [produced] } });
    const { router } = renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Module map' });
    await userEvent.click(within(map).getByRole('button', { name: /^Content/ }));
    expect(router.state.location.search).toBe('?module=content');
    const card = screen.getByRole('region', { name: 'Content' });
    expect(within(card).getByText('İçerikleri hazırlar.')).toBeInTheDocument();
    const now = within(card).getByRole('list', { name: 'Right now' });
    expect(within(now).getAllByRole('listitem').map(i => i.textContent)).toEqual(['video-ajaniworking', 'content-routine2 hours ago']);
    expect(within(card).getByRole('list', { name: 'What waits' })).toHaveTextContent(/^4wait for you$/);
    const comes = screen.getByRole('region', { name: 'Comes in' });
    expect(within(comes).getAllByText('Trend')[0]).toBeInTheDocument();
    expect(within(comes).queryByText('Aday bulma')).not.toBeInTheDocument();
    // The module next to it opens the same way, and back leads to the whole map.
    await userEvent.click(within(comes).getAllByRole('button', { name: /^Trend radarı/ })[0]!);
    expect(screen.getByRole('region', { name: 'Trend radarı' })).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Whole flow' }));
    expect(await screen.findByRole('group', { name: 'Module map' })).toBeInTheDocument();
  });

  it('connects and cuts from the module itself', async () => {
    const calls = mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': touched, 'POST /api/flow/wires': touched, 'GET /api/flow/modules/content/records': { module_id: 'content', view: 'produced', records: [] } });
    const user = userEvent.setup();
    renderAt('/?module=content');
    await user.click(await screen.findByRole('button', { name: 'Content package: add' }));
    // What takes what it makes comes first; any other module can take it into its inbox.
    const card = await screen.findByRole('dialog', { name: 'After Content' });
    expect(within(card).getAllByRole('button', { name: /^Connect/ })[0]).toHaveAccessibleName('Connect: Calendar');
    await user.click(within(card).getByRole('button', { name: 'Connect: Calendar' }));
    await waitFor(() => expect(calls.filter(c => c.path === '/api/flow/wires').at(-1)?.body).toEqual({ from: 'content', to: 'social', connected: true, kind: 'content_package' }));
    await user.click(screen.getByRole('button', { name: 'Take the link to Trend radarı off' }));
    await waitFor(() => expect(calls.filter(c => c.path === '/api/flow/wires').at(-1)?.body).toEqual({ from: 'trend-radar', to: 'content', connected: false, kind: 'trend' }));
    await user.click(screen.getByRole('button', { name: 'Seat an agent' }));
    await user.click(screen.getByRole('menuitem', { name: 'aday-ajani' }));
    await waitFor(() => expect(calls.filter(c => c.path === '/api/flow/wires').at(-1)?.body).toEqual({ from: 'agent:k3', to: 'content', connected: true, seat: false }));
  });

  it('says why a connection was refused on the module itself, and closes what was open on the way back', async () => {
    mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': touched, 'POST /api/flow/wires': withStatus(409, { code: 'CONFLICT', message: 'no', details: { reason: 'format_mismatch' } }), 'GET /api/flow/modules/content/records': { module_id: 'content', view: 'produced', records: [] } });
    const user = userEvent.setup();
    const { router } = renderAt('/flow');
    await user.click(within(await screen.findByRole('group', { name: 'Module map' })).getByRole('button', { name: /^Content/ }));
    await user.click(screen.getByRole('button', { name: 'Content package: add' }));
    await user.click(await screen.findByRole('button', { name: 'Connect: Calendar' }));
    expect(await within(screen.getByRole('region', { name: 'Content' })).findByRole('alert')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Details' }));
    await act(() => router.navigate(-1));
    expect(await screen.findByRole('group', { name: 'Module map' })).toBeInTheDocument();
    expect(screen.queryByRole('heading', { level: 2, name: 'Content' })).not.toBeInTheDocument();
  });

  it('shows a member without the right the module, and nothing to change on it', async () => {
    const member = { ...activeMe, memberships: activeMe.memberships.map(m => ({ ...m, permissions: m.permissions.filter(p => p !== 'capabilities.manage') })) };
    mockFetch({ 'GET /api/auth/me': member, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': touched, 'GET /api/flow/modules/content/records': { module_id: 'content', view: 'produced', records: [] } });
    renderAt('/?module=content');
    expect(await screen.findByRole('region', { name: 'Content' })).toBeInTheDocument();
    for (const name of ['Add an input', 'Add an output', 'Add a connection', 'Trend: add', 'Seat an agent', 'Take the link to Trend radarı off']) expect(screen.queryByRole('button', { name })).not.toBeInTheDocument();
  });

  it('opens the same picker for a module from its page link', async () => {
    const calls = mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': withSources, 'POST /api/flow/wires': withSources });
    renderAt('/?add=source&to=outreach');
    expect(await screen.findByRole('heading', { name: 'Campaigns: add a source' })).toBeInTheDocument();
    const offered = await screen.findByRole('list', { name: 'Connected sources' });
    await userEvent.click(within(offered).getByRole('button', { name: /Shop/ }));
    expect(calls.find(c => c.path === '/api/flow/wires')?.body).toEqual({ from: 'src:c1', to: 'outreach', connected: true });
  });
});

describe('one line of work alone', () => {
  const managing = { ...activeMe, memberships: activeMe.memberships.map(m => ({ ...m, permissions: [...new Set([...m.permissions, 'capabilities.manage' as const])] })) };
  const found = { name: 'Trend radarı', module_ids: ['trend-radar', 'content'], saved: false };
  const seen = { ...graph, views: [found] };
  const base = { 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow/modules/content/records': { module_id: 'content', view: 'produced', records: [] } };

  it('shows the whole map first, then only the modules of the line picked, and back', async () => {
    mockFetch({ ...base, 'GET /api/flow': seen });
    const user = userEvent.setup();
    const { router } = renderAt('/flow');
    const strip = await screen.findByRole('group', { name: 'Views' });
    expect(within(strip).getByRole('button', { name: 'Whole flow' })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByRole('group', { name: 'Module map' })).toBeInTheDocument();
    await user.click(within(strip).getByRole('button', { name: 'Trend radarı' }));
    const line = screen.getByRole('region', { name: 'Trend radarı' });
    expect(within(line).getAllByRole('button', { name: /^Content/ }).length).toBeGreaterThan(0);
    expect(within(line).queryByRole('button', { name: /^Campaigns/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('group', { name: 'Module map' })).not.toBeInTheDocument();
    // A module opened from the line leads back to the line.
    await user.click(within(line).getAllByRole('button', { name: /^Content/ })[0]!);
    await user.click((await screen.findAllByRole('button', { name: 'Trend radarı' }))[0]!);
    expect(router.state.location.search).toBe('?view=%7Etrend-radar');
    await user.keyboard('{Escape}');
    expect(await screen.findByRole('group', { name: 'Module map' })).toBeInTheDocument();
    expect(router.state.location.search).toBe('');
  });

  it('follows one piece: where it passed, where it is, who it waits for', async () => {
    const step = (record_id: string, module_id: string, kind: string) => ({ record_id, module_id, kind, title: 'Yeni fincan', link: null, at: '2026-12-29T10:00:00Z' });
    const cup = { id: 'r2', kind: 'content_package', title: 'Yeni fincan', link: '/content', module_id: 'content', since: '2026-12-29T10:00:00Z', steps: [step('r1', 'trend-radar', 'trend'), step('r2', 'content', 'content_package')], used_by: [], next: [{ module_id: 'social', waits: true }] };
    const other = { ...cup, id: 'r3', title: 'Workshop', module_id: 'trend-radar', steps: [step('r3', 'trend-radar', 'trend')], next: [] };
    const calls = mockFetch({ ...base, 'GET /api/flow': seen, 'GET /api/flow/pieces': { pieces: [other, cup] } });
    const user = userEvent.setup();
    const { router } = renderAt('/?view=~trend-radar');
    const passing = await screen.findByRole('region', { name: 'Passing through now' });
    expect(calls.find(c => c.path === '/api/flow/pieces')?.search).toBe('?module_ids=trend-radar%2Ccontent');
    const card = within(passing).getByRole('button', { name: /^Yeni fincan/ });
    expect(card).toHaveTextContent('Waiting for ');
    await user.click(card);
    expect(router.state.location.search).toContain('piece=r2');
    const line = screen.getByRole('region', { name: 'Trend radarı' });
    expect(within(line).getAllByRole('button', { name: /passed$/ })[0]).toHaveAccessibleName(/^Trend radarı/);
    expect(within(line).getAllByRole('button', { current: 'step' })[0]).toHaveAccessibleName(/^Content/);
    expect(within(passing).getByRole('link', { name: 'Open Yeni fincan' })).toHaveAttribute('href', '/content');
    // Pressed again, the whole line of work stands as before.
    await user.click(card);
    expect(router.state.location.search).not.toContain('piece');
    expect(within(line).queryByRole('button', { current: 'step' })).not.toBeInTheDocument();
  });

  const mine = { name: 'Benim', module_ids: ['content'], saved: true };
  it('keeps a line of work under a name', async () => {
    const calls = mockFetch({ ...base, 'GET /api/flow': seen, 'POST /api/flow/views': { ...seen, views: [found, mine] } });
    const user = userEvent.setup();
    const { router } = renderAt('/flow');
    await user.click(await screen.findByRole('button', { name: 'New view' }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText('Name'), 'Benim');
    expect(within(dialog).getByRole('button', { name: 'Save' })).toBeDisabled();
    await user.click(within(dialog).getByRole('checkbox', { name: 'Content' }));
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(calls.find(c => c.path === '/api/flow/views')?.body).toEqual({ name: 'Benim', module_ids: ['content'] });
    await waitFor(() => expect(router.state.location.search).toBe('?view=Benim'));
  });

  it('does not write a new one over a saved one of the same name', async () => {
    const calls = mockFetch({ ...base, 'GET /api/flow': { ...seen, views: [found, mine] } });
    const user = userEvent.setup();
    renderAt('/flow');
    await user.click(await screen.findByRole('button', { name: 'New view' }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('checkbox', { name: 'Content' }));
    await user.type(within(dialog).getByLabelText('Name'), 'Benim');
    expect(within(dialog).getByRole('alert')).toHaveTextContent('A view has this name already');
    expect(within(dialog).getByRole('button', { name: 'Save' })).toBeDisabled();
    expect(calls.some(c => c.path === '/api/flow/views')).toBe(false);
  });

  it('renames a saved one, and takes it away', async () => {
    const calls = mockFetch({ ...base, 'GET /api/flow': { ...seen, views: [found, mine] }, 'POST /api/flow/views': { ...seen, views: [found, { ...mine, name: 'Bizim' }] } });
    const user = userEvent.setup();
    const { router } = renderAt('/?view=Benim');
    await user.click(await screen.findByRole('button', { name: 'Benim: edit' }));
    const name = within(await screen.findByRole('dialog')).getByLabelText('Name');
    await user.clear(name);
    await user.type(name, 'Bizim');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(calls.find(c => c.path === '/api/flow/views')?.body).toEqual({ name: 'Benim', new_name: 'Bizim' });
    await waitFor(() => expect(router.state.location.search).toBe('?view=Bizim'));
    await act(() => router.navigate('/?view=Benim'));
    await user.click(await screen.findByRole('button', { name: 'Benim: edit' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Delete view' }));
    expect(calls.filter(c => c.path === '/api/flow/views').at(-1)?.body).toEqual({ name: 'Benim', remove: true });
  });

  it('offers a member without the right the lines, and nothing to change', async () => {
    const member = { ...activeMe, memberships: activeMe.memberships.map(m => ({ ...m, permissions: m.permissions.filter(p => p !== 'capabilities.manage') })) };
    mockFetch({ ...base, 'GET /api/auth/me': member, 'GET /api/flow': seen });
    renderAt('/?view=~trend-radar');
    expect(await screen.findByRole('region', { name: 'Trend radarı' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'New view' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Trend radarı: edit' })).not.toBeInTheDocument();
  });
});

describe('a module screen’s records', () => {
  const own = {
    blueprint: { id: 'trend-radar', name: 'Trend radarı', description: 'Trendleri izler.', version: '1', requirements: [], workflow: ['Search'], builtin: false, consumes: ['knowledge'], produces: ['trend'] },
    installed: true, required: false, revision: 1, config: { brief: '', agent_ids: [], capability_ids: [] },
  };
  const registry = { modules: [...legacyModules.modules, own], catalog: [...legacyModules.modules.map(m => m.blueprint), own.blueprint] };
  const waiting = {
    id: 'r1', kind: 'knowledge', producer: 'strategy', title: 'Fiyat aralığı', summary: '2.750 ile 15.000 TL arası.', link: '/knowledge',
    data: {}, inputs: [], created_by: null, created_at: '2026-12-11T08:00:00Z',
  };
  const allMe = { ...activeMe, memberships: activeMe.memberships.map(m => ({ ...m, permissions: [...m.permissions, 'flow.work' as const] })) };

  it('lists what waits, marks it used, and sends a record of its own kind', async () => {
    const calls = mockFetch({
      'GET /api/auth/me': allMe, 'GET /api/workspace/modules': registry,
      'GET /api/flow/modules/trend-radar/records': { module_id: 'trend-radar', view: 'inbox', records: [waiting] },
      'GET /api/flow': graph,
      'POST /api/flow/receipts': { marked: 1, already: 0 },
      'POST /api/flow/records': { record: { ...waiting, id: 'r2', kind: 'trend', producer: 'trend-radar' }, created: true, consumers: ['content'] },
    });
    renderAt('/modules/trend-radar');
    await userEvent.click(await screen.findByRole('button', { name: 'Records in and out' }));
    expect(await screen.findByText('Fiyat aralığı')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Used' }));
    expect(calls.find(c => c.method === 'POST' && c.path === '/api/flow/receipts')?.body).toEqual({ module_id: 'trend-radar', record_ids: ['r1'], outcome: 'used', note: '' });
    await userEvent.click(screen.getByRole('button', { name: 'Send to the next module' }));
    await userEvent.type(screen.getByLabelText('Title'), 'Figür videoları yükselişte');
    await userEvent.click(screen.getByRole('button', { name: 'Send' }));
    const sent = calls.find(c => c.method === 'POST' && c.path === '/api/flow/records')?.body as Record<string, unknown>;
    expect(sent).toMatchObject({ module_id: 'trend-radar', kind: 'trend', title: 'Figür videoları yükselişte', data: {} });
    expect(typeof sent.request_key).toBe('string');
  });

  it('sets the connected tool that runs the module', async () => {
    const managing = { ...allMe, memberships: allMe.memberships.map(m => ({ ...m, permissions: [...m.permissions, 'capabilities.manage' as const] })) };
    const tool = { capability: { id: 'c1', kind_key: 'tool_mcp', name: 'Fikir aracı', status: 'verified' }, effective_status: 'verified' };
    const calls = mockFetch({
      'GET /api/auth/me': managing, 'GET /api/workspace/modules': registry,
      'GET /api/flow/modules/trend-radar/records': { module_id: 'trend-radar', view: 'inbox', records: [] },
      'GET /api/flow': { ...graph, runners: [] },
      'GET /api/capabilities': [tool],
      'POST /api/flow/runners': { capability_id: 'c1', name: 'Fikir aracı', runner: { module_id: 'trend-radar', enabled: true, tool: 'make_trends', arguments: {}, produces: 'trend' } },
    });
    renderAt('/modules/trend-radar');
    await userEvent.click(await screen.findByRole('button', { name: 'Records in and out' }));
    await userEvent.type(await screen.findByLabelText('Tool name'), 'make_trends');
    await userEvent.selectOptions(screen.getByLabelText('Save the answer as'), 'trend');
    await userEvent.type(screen.getByLabelText('Arguments (JSON, optional)'), '[[1]');
    await userEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(screen.getByText('The arguments must be a JSON object.')).toBeInTheDocument();
    await userEvent.clear(screen.getByLabelText('Arguments (JSON, optional)'));
    await userEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(calls.find(c => c.method === 'POST' && c.path === '/api/flow/runners')?.body).toEqual({ capability_id: 'c1', module_id: 'trend-radar', enabled: true, tool: 'make_trends', produces: 'trend' });
  });
});
