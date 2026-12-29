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
    node('outreach', 'Kampanyalar', ['knowledge', 'lead', 'person'], ['engagement']),
    node('trend-radar', 'Trend radarı', [], ['trend'], { builtin: false, inputs: [] }),
    node('content', 'İçerik', ['trend', 'olay'], ['content_package'], { inputs: [{ kind: 'trend', waiting: 2, from: ['trend-radar'] }] }),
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
    expect(await screen.findByRole('heading', { level: 1, name: 'Akış' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Geri besleme okları' })).not.toBeInTheDocument();
    const map = await screen.findByRole('group', { name: 'Modül haritası' });
    expect(within(map).getByRole('button', { name: 'İçerik: 2 iş bekliyor' })).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Durum' }));
    // Only what waits untaken is trouble; an input nothing feeds is not.
    expect(screen.queryByText(/hiçbir modül üretmiyor/)).not.toBeInTheDocument();
    expect(screen.getByText('Takılanlar')).toBeInTheDocument();
    expect(screen.getByText(/^Aday bulma → Kampanyalar: .* 7 günden uzun bekliyor$/)).toBeInTheDocument();
    await userEvent.click(within(map).getByRole('button', { name: /^İçerik/ }));
    // The module itself takes the map's place; what it takes and makes in full stands behind its details.
    expect(screen.queryByRole('group', { name: 'Modül haritası' })).not.toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Aç' })).toHaveAttribute('href', '/content');
    await userEvent.click(screen.getByRole('button', { name: 'Ayrıntılar' }));
    expect(screen.getAllByRole('heading', { level: 2, name: 'İçerik' })).toHaveLength(2);
    expect(screen.getByText('Besleyen: Trend radarı')).toBeInTheDocument();
    expect(screen.getByText('Bunu üreten ekli bir modül yok.')).toBeInTheDocument();
  });

  it('gathers shift-picked boxes into a named group, folds it into one box and unfolds it', async () => {
    window.localStorage.clear();
    mockFetch({ 'GET /api/auth/me': activeMe, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': graph, 'PUT /api/flow/canvas': null });
    const user = userEvent.setup();
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Modül haritası' });
    // Groups, bends and line styles belong to placing the boxes by hand.
    await userEvent.click(screen.getByRole('button', { name: 'Düzenli', pressed: true }));
    await user.keyboard('{Shift>}');
    await user.click(within(map).getByRole('button', { name: /^İçerik/ }));
    await user.click(within(map).getByRole('button', { name: /^Trend radarı(:|$)/ }));
    await user.keyboard('{/Shift}');
    expect(screen.getByRole('status', { name: '2 kutu seçili' })).toBeInTheDocument();
    await user.click(within(screen.getByRole('toolbar', { name: 'Seçilenler' })).getByRole('button', { name: 'Grupla' }));
    const name = screen.getByRole('textbox', { name: 'Grup adı' });
    await user.clear(name);
    await user.type(name, 'Üretim');
    expect(within(map).getByRole('button', { name: 'Üretim' })).toBeInTheDocument();
    await user.click(within(map).getByRole('button', { name: 'Üretim: Katla' }));
    expect(within(map).queryByRole('button', { name: /^İçerik/ })).not.toBeInTheDocument();
    const stored = JSON.parse(window.localStorage.getItem(Object.keys(window.localStorage).find(k => k.startsWith('jeeta.flow.canvas.'))!)!);
    expect(stored.groups[0]).toMatchObject({ name: 'Üretim', collapsed: true });
    await user.click(within(map).getByRole('button', { name: 'Üretim' }));
    await user.click(screen.getByRole('button', { name: 'Aç' }));
    expect(within(map).getByRole('button', { name: /^İçerik/ })).toBeInTheDocument();
  });

  it('frames boxes with the mouse, takes them off with Del, brings them back with undo and keeps the map on the server', async () => {
    window.localStorage.clear();
    const calls = mockFetch({ 'GET /api/auth/me': activeMe, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': graph, 'PUT /api/flow/canvas': null });
    const user = userEvent.setup();
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Modül haritası' });
    await user.pointer([
      { keys: '[MouseLeft>]', target: map, coords: { clientX: -5000, clientY: -5000 } },
      { target: map, coords: { clientX: 0, clientY: 0 } },
      { target: map, coords: { clientX: 5000, clientY: 5000 } },
      { keys: '[/MouseLeft]', target: map },
    ]);
    expect(screen.getByRole('status', { name: '4 kutu seçili' })).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await user.keyboard('{Shift>}');
    await user.click(within(map).getByRole('button', { name: /^İçerik/ }));
    await user.keyboard('{/Shift}{Delete}');
    expect(within(map).queryByRole('button', { name: /^İçerik/ })).not.toBeInTheDocument();
    await user.keyboard('{Control>}z{/Control}');
    expect(within(map).getByRole('button', { name: /^İçerik/ })).toBeInTheDocument();
    await user.keyboard('{Control>}{Shift>}z{/Shift}{/Control}');
    expect(within(map).queryByRole('button', { name: /^İçerik/ })).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Kaldırılanları geri getir (1)' }));
    expect(within(map).getByRole('button', { name: /^İçerik/ })).toBeInTheDocument();
    await waitFor(() => expect(calls.some(c => c.method === 'PUT' && c.path === '/api/flow/canvas')).toBe(true));
    const saved = calls.filter(c => c.method === 'PUT' && c.path === '/api/flow/canvas').at(-1)?.body as { canvas: { hidden: string[] } };
    expect(saved.canvas.hidden).toEqual([]);
  });

  it('nests groups: each folds on its own and a folded group adds up what waits inside', async () => {
    window.localStorage.clear();
    const canvas = { v: 1, pos: {}, hidden: [], bends: {}, route: 'square', groups: [
      { id: 'o', name: 'Hepsi', color: '#6366f1', members: ['grp:i', 'prospects'], collapsed: false },
      { id: 'i', name: 'Üretim', color: '#10b981', members: ['content', 'trend-radar'], collapsed: false },
    ] };
    mockFetch({ 'GET /api/auth/me': activeMe, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': { ...graph, canvas }, 'PUT /api/flow/canvas': null });
    const user = userEvent.setup();
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Modül haritası' });
    // Groups, bends and line styles belong to placing the boxes by hand.
    await userEvent.click(screen.getByRole('button', { name: 'Düzenli', pressed: true }));
    await user.click(await within(map).findByRole('button', { name: 'Üretim: Katla' }));
    expect(within(map).queryByRole('button', { name: /^İçerik/ })).not.toBeInTheDocument();
    expect(within(map).getByRole('button', { name: 'Hepsi' })).toBeInTheDocument();
    expect(within(map).getByRole('button', { name: /^Aday bulma(:|$)/ })).toBeInTheDocument();
    await user.click(within(map).getByRole('button', { name: 'Hepsi: Katla' }));
    expect(within(map).queryByRole('button', { name: 'Üretim' })).not.toBeInTheDocument();
    expect(within(map).queryByRole('button', { name: /^Aday bulma(:|$)/ })).not.toBeInTheDocument();
    expect(within(within(map).getByRole('button', { name: 'Hepsi' })).getByText('2')).toBeInTheDocument();
  });

  it('groups a group together with another box', async () => {
    window.localStorage.clear();
    const canvas = { v: 1, pos: {}, hidden: [], bends: {}, route: 'square', groups: [{ id: 'i', name: 'Üretim', color: '#10b981', members: ['content', 'trend-radar'], collapsed: false }] };
    mockFetch({ 'GET /api/auth/me': activeMe, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': { ...graph, canvas }, 'PUT /api/flow/canvas': null });
    const user = userEvent.setup();
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Modül haritası' });
    // Groups, bends and line styles belong to placing the boxes by hand.
    await userEvent.click(screen.getByRole('button', { name: 'Düzenli', pressed: true }));
    await user.click(await within(map).findByRole('button', { name: 'Üretim' }));
    await user.keyboard('{Shift>}');
    await user.click(within(map).getByRole('button', { name: /^Aday bulma(:|$)/ }));
    await user.keyboard('{/Shift}');
    await user.click(within(screen.getByRole('toolbar', { name: 'Seçilenler' })).getByRole('button', { name: 'Grupla' }));
    await waitFor(() => {
      const stored = JSON.parse(window.localStorage.getItem(Object.keys(window.localStorage).find(k => k.startsWith('jeeta.flow.canvas.'))!)!) as { groups: { id: string; members: string[] }[] };
      const outer = stored.groups.find(x => x.id !== 'i');
      expect(outer?.members.sort()).toEqual(['grp:i', 'prospects']);
      expect(stored.groups.find(x => x.id === 'i')?.members).toEqual(['content', 'trend-radar']);
    });
    expect(within(map).getByRole('button', { name: 'Üretim' })).toBeInTheDocument();
  });

  it('shows a change made on another device or tab without a reload', async () => {
    window.localStorage.clear();
    const answers: Record<string, unknown> = { 'GET /api/auth/me': activeMe, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': { ...graph, canvas: { v: 1, pos: {}, groups: [], hidden: [], bends: {}, route: 'square' } }, 'PUT /api/flow/canvas': null };
    mockFetch(answers as Parameters<typeof mockFetch>[0]);
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Modül haritası' });
    expect(within(map).getByRole('button', { name: /^İçerik/ })).toBeInTheDocument();
    answers['GET /api/flow'] = { ...graph, canvas: { v: 1, pos: {}, groups: [], hidden: ['content'], bends: {}, route: 'square' } };
    const other = new BroadcastChannel(`jeeta.flow.${activeMe.current_workspace}`);
    other.postMessage('changed');
    await waitFor(() => expect(within(map).queryByRole('button', { name: /^İçerik/ })).not.toBeInTheDocument());
    other.close();
  });

  it('switches between circuit and straight lines and opens the map menu on a right click', async () => {
    window.localStorage.clear();
    mockFetch({ 'GET /api/auth/me': activeMe, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': { ...graph, canvas: { v: 1, pos: {}, groups: [], hidden: [], bends: { 'trend-radar>content': [{ x: 10, y: 10 }] }, route: 'square' } } });
    const user = userEvent.setup();
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Modül haritası' });
    // Groups, bends and line styles belong to placing the boxes by hand.
    await userEvent.click(screen.getByRole('button', { name: 'Düzenli', pressed: true }));
    await user.click(screen.getByRole('button', { name: 'Devre çizgileri', pressed: true }));
    expect(screen.getByRole('button', { name: 'Devre çizgileri', pressed: false })).toBeInTheDocument();
    await user.pointer({ keys: '[MouseRight]', target: within(map).getByRole('button', { name: 'Trend radarı → İçerik' }) });
    const menu = screen.getByRole('menu', { name: 'Harita menüsü' });
    await user.click(within(menu).getByRole('menuitem', { name: 'Kırılmaları kaldır' }));
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
  });
});

describe('the sources on the map', () => {
  const managing = { ...activeMe, memberships: activeMe.memberships.map(m => ({ ...m, permissions: [...m.permissions, 'capabilities.manage' as const] })) };
  const withSources: GraphOut = {
    ...graph,
    nodes: graph.nodes.map(n => (n.id === 'outreach' ? { ...n, accepts: ['mailbox', 'whatsapp_cloud'] } : n)),
    sources: [
      { capability_id: 'c1', name: 'Mağaza', kind_key: 'shop_mcp', group: 'commerce', status: 'verified', feeds: [], linked: [] },
      { capability_id: 'c2', name: 'Reklam hesabı', kind_key: 'meta_ads', group: 'ads', status: 'verified', feeds: [], linked: [] },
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
    await user.click(await screen.findByRole('button', { name: 'Ekle' }));
    expect(screen.getAllByRole('menuitem').map(i => i.textContent)).toEqual([expect.stringMatching(/^Vitrinden modül/), expect.stringMatching(/^Kendi modülün/), expect.stringMatching(/^Hesap ya da ajan/)]);
    await user.click(screen.getByRole('menuitem', { name: /^Hesap ya da ajan/ }));
    expect(await screen.findByRole('heading', { name: 'Hesap ya da ajan' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Ajan bağla' })).toHaveAttribute('href', '/agents?connect=1');
    await user.click(screen.getByRole('button', { name: 'Ekle' }));
    await user.click(screen.getByRole('menuitem', { name: /^Kendi modülün/ }));
    expect(await screen.findByRole('button', { name: 'Benim modüllerim', pressed: true })).toBeInTheDocument();
  });

  it('sends the old add-a-module links to the showcase', async () => {
    mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': withSources });
    renderAt('/?add=module');
    expect(await screen.findByRole('heading', { level: 1, name: 'Vitrin' })).toBeInTheDocument();
  });

  it('keeps every tool of the map in the one bar', async () => {
    mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': withSources });
    renderAt('/flow');
    const bar = await screen.findByRole('toolbar', { name: 'Harita araçları' });
    for (const name of ['Bağla', 'Seçme (V)', 'Kaydırma (H)', 'Düzenli', 'Eklenebilecekleri de göster', 'Durum', 'İşler', 'Geri al', 'Yinele', 'Yakınlaştır', 'Uzaklaştır', 'Ekrana sığdır']) expect(within(bar).getByRole('button', { name })).toBeInTheDocument();
    // Arranging by hand has two tools of its own.
    await userEvent.click(within(bar).getByRole('button', { name: 'Düzenli' }));
    expect(within(bar).getByRole('button', { name: 'Grupla' })).toBeInTheDocument();
    expect(within(bar).getByRole('button', { name: 'Devre çizgileri' })).toBeInTheDocument();
  });

  it('offers a young flow what goes on from it, and a grown one nothing', async () => {
    const [first, ...others] = legacyModules.modules;
    const put = (m: typeof first, id: string, consumes: string[], produces: string[], installed: boolean) => ({ ...m, installed, required: false, blueprint: { ...m.blueprint, id, name: id, builtin: true, consumes, produces } });
    const registry = { ...legacyModules, modules: [put(first, 'inbox', ['knowledge'], ['person'], true), put(others[0], 'calls', ['person'], ['engagement'], false), put(others[0], 'ads', ['knowledge'], ['lead'], false)] };
    const young = { ...graph, nodes: graph.nodes.slice(0, 2), edges: graph.edges.slice(0, 1), loose: [] };
    const base = { 'GET /api/auth/me': managing, 'GET /api/workspace/modules': registry };
    mockFetch({ ...base, 'GET /api/flow': young });
    const { unmount } = renderAt('/flow');
    const strip = await screen.findByRole('region', { name: 'Akışına uyanlar' });
    expect(within(strip).getAllByRole('listitem')).toHaveLength(1);
    expect(within(strip).getByRole('button', { name: 'Ekle: calls' })).toBeInTheDocument();
    unmount();
    mockFetch({ ...base, 'GET /api/flow': graph });
    renderAt('/flow');
    await screen.findByRole('group', { name: 'Modül haritası' });
    expect(screen.queryByRole('region', { name: 'Akışına uyanlar' })).not.toBeInTheDocument();
  });

  it('makes an own module that takes a kind Jeeta never named', async () => {
    vi.spyOn(Math, 'random').mockReturnValue(0.5);
    const calls = mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': withSources, 'GET /api/showcase': { offers: [], own: [], quotes: [], orders: [], payout: null, prices_open: false, taken_modules: [], code_modules: [], reviewer: false }, 'PUT /api/workspace/modules/yorum-analizi-i': legacyModules });
    const user = userEvent.setup();
    renderAt('/showcase?tab=own');
    await user.click(await screen.findByRole('button', { name: /^Kendin tanımla/ }));
    const form = screen.getByRole('form', { name: 'Yeni modül' });
    await user.type(within(form).getByLabelText('Adı'), 'Yorum analizi');
    await user.type(within(form).getByLabelText('İşi'), 'Gönderileri oku{Enter}Duyguyu çıkar');
    const takes = within(form).getByRole('group', { name: 'Bu modüle hangi kayıtlar gelsin?' });
    await user.click(within(takes).getByRole('button', { name: 'Gönderi' }));
    const gives = within(form).getByRole('group', { name: 'Bu modül hangi kayıtları üretir?' });
    await user.type(within(gives).getByLabelText('Yeni tür'), 'Duygu Analizi{Enter}');
    expect(within(gives).getByRole('button', { name: 'duygu analizi', pressed: true })).toBeInTheDocument();
    // The new kind gets its format: what a record of it carries.
    const format = within(form).getByRole('group', { name: 'duygu analizi biçimi' });
    await user.click(within(format).getByRole('button', { name: 'Alan ekle' }));
    await user.type(within(format).getByLabelText('Alan adı'), 'Duygu');
    await user.click(within(format).getByRole('button', { name: 'Alan ekle' }));
    await user.type(within(format).getAllByLabelText('Alan adı')[1], 'puan');
    await user.selectOptions(within(format).getAllByLabelText('Türü')[1], 'number');
    await user.click(within(form).getByRole('button', { name: 'Oluştur' }));
    await waitFor(() => expect(calls.some(c => c.method === 'PUT' && c.path === '/api/workspace/modules/yorum-analizi-i')).toBe(true));
    const put = calls.find(c => c.method === 'PUT' && c.path === '/api/workspace/modules/yorum-analizi-i')!;
    vi.restoreAllMocks();
    expect(put.body).toMatchObject({ blueprint: { name: 'Yorum analizi', workflow: ['Gönderileri oku', 'Duyguyu çıkar'], consumes: ['post'], produces: ['duygu_analizi'], builtin: false,
      formats: [{ kind: 'duygu_analizi', fields: [{ name: 'duygu', type: 'text', required: true }, { name: 'puan', type: 'number', required: false }] }] } });
  });

  it('draws the scheduled agents and models that work the modules', async () => {
    mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': withSources });
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Modül haritası' });
    await userEvent.click(within(map).getByRole('button', { name: 'content-routine: saatte bir' }));
    expect(screen.getByText('Zamanlanmış ajan · saatte bir')).toBeInTheDocument();
    expect(within(map).getByRole('button', { name: 'Otomatik yanıt · claude-haiku-5-5: Yapay zekâ modeli' })).toBeInTheDocument();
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
    const map = await screen.findByRole('group', { name: 'Modül haritası' });
    await userEvent.click(within(map).getByRole('button', { name: 'Araştırmacı: Ajan' }));
    expect(screen.getByText('Gidiyor: Kampanyalar')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Çıkış ekle' })).toBeInTheDocument();
    await userEvent.click(within(map).getByRole('button', { name: /Araştırmacı.*Kampanyalar/ }));
    await userEvent.keyboard('{Delete}');
    await waitFor(() => expect(calls.find(c => c.path === '/api/flow/wires')?.body).toMatchObject({ from: own, to: 'outreach', connected: false }));
  });

  it('offers a module only the sources it can use, and links one to it', async () => {
    const calls = mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': withSources, 'POST /api/flow/wires': withSources });
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Modül haritası' });
    await userEvent.click(within(map).getByRole('button', { name: /^Kampanyalar/ }));
    await userEvent.click(screen.getByRole('button', { name: 'Kaynak' }));
    const offered = screen.getByRole('list', { name: 'Bağlı kaynaklar' });
    expect(within(offered).queryByText('Reklam hesabı')).not.toBeInTheDocument();
    await userEvent.click(within(offered).getByRole('button', { name: /Mağaza/ }));
    expect(calls.find(c => c.path === '/api/flow/wires')?.body).toEqual({ from: 'src:c1', to: 'outreach', connected: true });
  });

  it('seats an agent in a module, and takes it out again', async () => {
    const seated: GraphOut = {
      ...withSources,
      nodes: withSources.nodes.map(n => (n.id === 'outreach' ? { ...n, seat: ['agent:k1'] } : n)),
      workers: withSources.workers!.map(w => (w.id === 'agent:k1' ? { ...w, seats: ['outreach'] } : w)),
    };
    const calls = mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': withSources, 'POST /api/flow/wires': seated });
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Modül haritası' });
    await userEvent.click(within(map).getByRole('button', { name: 'content-routine: saatte bir' }));
    await userEvent.click(screen.getByRole('button', { name: 'Bir modüle oturt' }));
    await userEvent.click(within(map).getByRole('button', { name: /^Kampanyalar/ }));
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
    const map = await screen.findByRole('group', { name: 'Modül haritası' });
    await userEvent.click(within(map).getByRole('button', { name: /^Kampanyalar/ }));
    await userEvent.click(screen.getByRole('button', { name: 'content-routine: yerinden kaldır' }));
    await waitFor(() => expect(calls.find(c => c.path === '/api/flow/wires')?.body).toEqual({ from: 'agent:k1', to: 'outreach', connected: false, seat: false }));
  });

  const hours = (n: number) => new Date(Date.now() - n * 3_600_000).toISOString();
  const touched: GraphOut = {
    ...withSources,
    nodes: [
      ...withSources.nodes.map(n => (n.id === 'content' ? { ...n, description: 'İçerikleri hazırlar.', waits: [{ unit: 'content', count: 3 }, { unit: 'approval', count: 1 }], produces: ['content_package'] } : n)),
      node('social', 'Takvim', ['content_package'], ['post']),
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
    const map = await screen.findByRole('group', { name: 'Modül haritası' });
    await userEvent.click(within(map).getByRole('button', { name: /^İçerik/ }));
    expect(router.state.location.search).toBe('?module=content');
    const card = screen.getByRole('region', { name: 'İçerik' });
    expect(within(card).getByText('İçerikleri hazırlar.')).toBeInTheDocument();
    const now = within(card).getByRole('list', { name: 'Şu an' });
    expect(await within(now).findByText('Kahve köşesi')).toBeInTheDocument();
    expect(within(now).getAllByRole('listitem').map(i => i.textContent)).toEqual(['video-ajaniçalışıyor', 'content-routine2 saat önce', 'Kahve köşesi3 saat önce', '3 içerik bekliyor1 onay bekliyor']);
    const comes = screen.getByRole('region', { name: 'Gelen' });
    expect(within(comes).getAllByText('Trend')[0]).toBeInTheDocument();
    expect(within(comes).queryByText('Aday bulma')).not.toBeInTheDocument();
    // The module next to it opens the same way, and back leads to the whole map.
    await userEvent.click(within(comes).getAllByRole('button', { name: /^Trend radarı/ })[0]!);
    expect(screen.getByRole('region', { name: 'Trend radarı' })).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Bütün akış' }));
    expect(await screen.findByRole('group', { name: 'Modül haritası' })).toBeInTheDocument();
  });

  it('connects and cuts from the module itself', async () => {
    const calls = mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': touched, 'POST /api/flow/wires': touched, 'GET /api/flow/modules/content/records': { module_id: 'content', view: 'produced', records: [] } });
    const user = userEvent.setup();
    renderAt('/?module=content');
    await user.click(await screen.findByRole('button', { name: 'Giden bağla' }));
    // What takes what it makes comes first; any other module can take it into its inbox.
    expect(screen.getAllByRole('menuitem')[0]).toHaveTextContent('Takvimİçerik paketi');
    await user.click(screen.getByRole('menuitem', { name: /^Takvim/ }));
    await waitFor(() => expect(calls.filter(c => c.path === '/api/flow/wires').at(-1)?.body).toEqual({ from: 'content', to: 'social', connected: true }));
    await user.click(screen.getByRole('button', { name: 'Trend radarı bağlantısını sök' }));
    await waitFor(() => expect(calls.filter(c => c.path === '/api/flow/wires').at(-1)?.body).toEqual({ from: 'trend-radar', to: 'content', connected: false }));
    await user.click(screen.getByRole('button', { name: 'Ajan oturt' }));
    await user.click(screen.getByRole('menuitem', { name: 'aday-ajani' }));
    await waitFor(() => expect(calls.filter(c => c.path === '/api/flow/wires').at(-1)?.body).toEqual({ from: 'agent:k3', to: 'content', connected: true, seat: false }));
  });

  it('says why a connection was refused on the module itself, and closes what was open on the way back', async () => {
    mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': touched, 'POST /api/flow/wires': withStatus(409, { code: 'CONFLICT', message: 'no', details: { reason: 'format_mismatch' } }), 'GET /api/flow/modules/content/records': { module_id: 'content', view: 'produced', records: [] } });
    const user = userEvent.setup();
    const { router } = renderAt('/flow');
    await user.click(within(await screen.findByRole('group', { name: 'Modül haritası' })).getByRole('button', { name: /^İçerik/ }));
    await user.click(screen.getByRole('button', { name: 'Giden bağla' }));
    await user.click(screen.getByRole('menuitem', { name: /^Takvim/ }));
    expect(await within(screen.getByRole('region', { name: 'İçerik' })).findByRole('alert')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Ayrıntılar' }));
    await act(() => router.navigate(-1));
    expect(await screen.findByRole('group', { name: 'Modül haritası' })).toBeInTheDocument();
    expect(screen.queryByRole('heading', { level: 2, name: 'İçerik' })).not.toBeInTheDocument();
  });

  it('shows a member without the right the module, and nothing to change on it', async () => {
    const member = { ...activeMe, memberships: activeMe.memberships.map(m => ({ ...m, permissions: m.permissions.filter(p => p !== 'capabilities.manage') })) };
    mockFetch({ 'GET /api/auth/me': member, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': touched, 'GET /api/flow/modules/content/records': { module_id: 'content', view: 'produced', records: [] } });
    renderAt('/?module=content');
    expect(await screen.findByRole('region', { name: 'İçerik' })).toBeInTheDocument();
    for (const name of ['Gelen bağla', 'Giden bağla', 'Kaynak', 'Ajan oturt', 'Trend radarı bağlantısını sök']) expect(screen.queryByRole('button', { name })).not.toBeInTheDocument();
  });

  it('opens the same picker for a module from its page link', async () => {
    const calls = mockFetch({ 'GET /api/auth/me': managing, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': withSources, 'POST /api/flow/wires': withSources });
    renderAt('/?add=source&to=outreach');
    expect(await screen.findByRole('heading', { name: 'Kampanyalar: kaynak ekle' })).toBeInTheDocument();
    const offered = await screen.findByRole('list', { name: 'Bağlı kaynaklar' });
    await userEvent.click(within(offered).getByRole('button', { name: /Mağaza/ }));
    expect(calls.find(c => c.path === '/api/flow/wires')?.body).toEqual({ from: 'src:c1', to: 'outreach', connected: true });
  });
});

describe('a module screen’s records', () => {
  const own = {
    blueprint: { id: 'trend-radar', name: 'Trend radarı', description: 'Trendleri izler.', version: '1', requirements: [], workflow: ['Ara'], builtin: false, consumes: ['knowledge'], produces: ['trend'] },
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
    await userEvent.click(await screen.findByRole('button', { name: 'Gelen ve giden kayıtlar' }));
    expect(await screen.findByText('Fiyat aralığı')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Kullanıldı' }));
    expect(calls.find(c => c.method === 'POST' && c.path === '/api/flow/receipts')?.body).toEqual({ module_id: 'trend-radar', record_ids: ['r1'], outcome: 'used', note: '' });
    await userEvent.click(screen.getByRole('button', { name: 'Sonraki modüle gönder' }));
    await userEvent.type(screen.getByLabelText('Başlık'), 'Figür videoları yükselişte');
    await userEvent.click(screen.getByRole('button', { name: 'Gönder' }));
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
    await userEvent.click(await screen.findByRole('button', { name: 'Gelen ve giden kayıtlar' }));
    await userEvent.type(await screen.findByLabelText('Aracın adı'), 'make_trends');
    await userEvent.selectOptions(screen.getByLabelText('Cevap ne olarak kaydedilsin?'), 'trend');
    await userEvent.type(screen.getByLabelText('Argümanlar (JSON, isteğe bağlı)'), '[[1]');
    await userEvent.click(screen.getByRole('button', { name: 'Kaydet' }));
    expect(screen.getByText('Argümanlar bir JSON nesnesi olmalı.')).toBeInTheDocument();
    await userEvent.clear(screen.getByLabelText('Argümanlar (JSON, isteğe bağlı)'));
    await userEvent.click(screen.getByRole('button', { name: 'Kaydet' }));
    expect(calls.find(c => c.method === 'POST' && c.path === '/api/flow/runners')?.body).toEqual({ capability_id: 'c1', module_id: 'trend-radar', enabled: true, tool: 'make_trends', produces: 'trend' });
  });
});
