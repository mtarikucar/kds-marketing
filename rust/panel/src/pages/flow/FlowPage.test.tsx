import { describe, expect, it } from 'vitest';
import { screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { GraphOut } from '@/api/flow';
import { me } from '@/test/fixtures';
import { coreModules } from '@/test/modules';
import { mockFetch, renderAt } from '@/test/render';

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
    { from: 'prospects', to: 'outreach', kind: 'lead', native: true, waiting: null, moved: 0 },
    { from: 'trend-radar', to: 'content', kind: 'trend', native: false, waiting: 2, moved: 3 },
  ],
  loose: [{ module: 'content', kind: 'olay', side: 'input' }],
};
const activeMe = { ...me, memberships: me.memberships.map(m => ({ ...m, workspace_status: 'active' as const })) };

describe('the flow screen', () => {
  it('draws the modules, what waits, and what nothing feeds; a module opens its side and its screen', async () => {
    mockFetch({ 'GET /api/auth/me': activeMe, 'GET /api/workspace/modules': coreModules, 'GET /api/flow': graph });
    renderAt('/flow');
    expect(await screen.findByRole('heading', { level: 1, name: 'Akış' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Geri besleme okları' })).not.toBeInTheDocument();
    const map = await screen.findByRole('group', { name: 'Modül haritası' });
    expect(within(map).getByRole('button', { name: 'İçerik: 2 kayıt bekliyor' })).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Durum' }));
    expect(screen.getByText('İçerik: Olay alıyor ama hiçbir modül üretmiyor')).toBeInTheDocument();
    expect(screen.getByText('Son 7 günde akmayanlar')).toBeInTheDocument();
    expect(screen.getByText(/^Aday bulma → Kampanyalar: .* geçmedi$/)).toBeInTheDocument();
    await userEvent.click(within(map).getByRole('button', { name: /^İçerik/ }));
    // A tapped box shows its own actions on the map; the details open only when asked.
    expect(within(map).getByRole('button', { name: 'Ekranını aç' })).toBeInTheDocument();
    expect(screen.queryByRole('heading', { level: 2, name: 'İçerik' })).not.toBeInTheDocument();
    await userEvent.click(within(map).getByRole('button', { name: 'Ayrıntılar' }));
    expect(screen.getByRole('heading', { level: 2, name: 'İçerik' })).toBeInTheDocument();
    expect(screen.getByText('Besleyen: Trend radarı')).toBeInTheDocument();
    expect(screen.getByText('Bunu üreten ekli bir modül yok.')).toBeInTheDocument();
  });

  it('gathers boxes into a named group, folds it into one box and unfolds it', async () => {
    window.localStorage.clear();
    mockFetch({ 'GET /api/auth/me': activeMe, 'GET /api/workspace/modules': coreModules, 'GET /api/flow': graph });
    renderAt('/flow');
    const map = await screen.findByRole('group', { name: 'Modül haritası' });
    await userEvent.click(screen.getByRole('button', { name: 'Grupla' }));
    await userEvent.click(within(map).getByRole('button', { name: /^İçerik/ }));
    await userEvent.click(within(map).getByRole('button', { name: /^Trend radarı(:|$)/ }));
    expect(screen.getByRole('status', { name: '2 kutu seçili' })).toBeInTheDocument();
    await userEvent.type(screen.getByRole('textbox', { name: 'Grup adı' }), 'Üretim');
    await userEvent.click(screen.getByRole('button', { name: 'Grubu kur' }));
    expect(within(map).getByRole('button', { name: 'Üretim' })).toBeInTheDocument();
    await userEvent.click(within(map).getByRole('button', { name: 'Üretim: Katla' }));
    expect(within(map).queryByRole('button', { name: /^İçerik/ })).not.toBeInTheDocument();
    expect(JSON.parse(window.localStorage.getItem(Object.keys(window.localStorage).find(k => k.startsWith('jeeta.flow.groups.'))!)!)[0]).toMatchObject({ name: 'Üretim', collapsed: true });
    await userEvent.click(within(map).getByRole('button', { name: 'Üretim' }));
    await userEvent.click(screen.getByRole('button', { name: 'Aç' }));
    expect(within(map).getByRole('button', { name: /^İçerik/ })).toBeInTheDocument();
  });
});

describe('a module screen’s records', () => {
  const own = {
    blueprint: { id: 'trend-radar', name: 'Trend radarı', description: 'Trendleri izler.', version: '1', requirements: [], workflow: ['Ara'], builtin: false, consumes: ['knowledge'], produces: ['trend'] },
    installed: true, required: false, revision: 1, config: { brief: '', agent_ids: [], capability_ids: [] },
  };
  const registry = { modules: [...coreModules.modules, own], catalog: [...coreModules.modules.map(m => m.blueprint), own.blueprint] };
  const waiting = {
    id: 'r1', kind: 'knowledge', producer: 'strategy', title: 'Fiyat aralığı', summary: '2.750 ile 15.000 TL arası.', link: '/knowledge',
    data: {}, inputs: [], created_by: null, created_at: '2026-12-11T08:00:00Z',
  };
  const allMe = { ...activeMe, memberships: activeMe.memberships.map(m => ({ ...m, permissions: [...m.permissions, 'flow.work' as const] })) };

  it('lists what waits, marks it used, and sends a record of its own kind', async () => {
    const calls = mockFetch({
      'GET /api/auth/me': allMe, 'GET /api/workspace/modules': registry,
      'GET /api/flow/modules/trend-radar/records': { module_id: 'trend-radar', view: 'inbox', records: [waiting] },
      'POST /api/flow/receipts': { marked: 1, already: 0 },
      'POST /api/flow/records': { record: { ...waiting, id: 'r2', kind: 'trend', producer: 'trend-radar' }, created: true, consumers: ['content'] },
    });
    renderAt('/modules/trend-radar');
    await userEvent.click(await screen.findByRole('button', { name: 'Gelen ve giden kayıtlar' }));
    expect(await screen.findByText('Fiyat aralığı')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Kullanıldı' }));
    expect(calls.find(c => c.method === 'POST' && c.path === '/api/flow/receipts')?.body).toEqual({ module_id: 'trend-radar', record_ids: ['r1'], outcome: 'used', note: '' });
    await userEvent.type(screen.getByLabelText('Başlık'), 'Figür videoları yükselişte');
    await userEvent.click(screen.getByRole('button', { name: 'Gönder' }));
    const sent = calls.find(c => c.method === 'POST' && c.path === '/api/flow/records')?.body as Record<string, unknown>;
    expect(sent).toMatchObject({ module_id: 'trend-radar', kind: 'trend', title: 'Figür videoları yükselişte', link: null });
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
