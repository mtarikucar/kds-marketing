import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { FlowJob, FlowNode, FlowService, GraphOut } from '@/api/flow';
import { me } from '@/test/fixtures';
import { legacyModules } from '@/test/modules';
import { mockFetch, renderAt } from '@/test/render';

const KEY = '0190a000-0000-7000-8000-000000000001';
const node = (id: string, name: string): FlowNode => ({
  id, name, description: '', builtin: false, installed: true, required: false, consumes: [], produces: [], agents: 0, ready: true, work: 0, inputs: [], added_inputs: [], added_outputs: [], works: [],
});
const service = (extra: Partial<FlowService> = {}): FlowService => ({
  key: 'draw', label: 'Görsel üret', description: '', request: 'idea', response: 'material', long: true, timeout_s: 600,
  provider: { node: 'painter' }, provider_name: 'Çizim', askers: ['planner'], open: 1, ...extra,
});
const graph = (services: FlowService[]): GraphOut => ({
  kinds: [
    { key: 'idea', description: '', type: 'idea', fields: [{ name: 'angle', type: 'text' }] },
    { key: 'material', description: '', type: 'material', fields: [{ name: 'mime', type: 'text' }] },
  ],
  nodes: [node('planner', 'Planlama'), node('painter', 'Çizim')], edges: [], loose: [], services,
  workers: [{ id: `agent:${KEY}`, kind: 'agent', name: 'Codex', model: null, every_minutes: null, last_seen_at: null, calls: 3, feeds: [] }],
});
const job = (extra: Partial<FlowJob>): FlowJob => ({
  id: '0190a000-0000-7000-8000-0000000000aa', source: 'service', service: 'draw', title: 'Görsel üret', state: 'accepted', progress: 40, note: 'İkinci kare', asker: 'planner', provider: 'painter',
  asked_at: '2026-12-29T10:00:00Z', updated_at: '2026-12-29T10:01:00Z', expires_at: '2026-12-29T10:11:00Z', can_cancel: true, ...extra,
});
const activeMe = { ...me, memberships: me.memberships.map(m => ({ ...m, workspace_status: 'active' as const, permissions: [...m.permissions, 'flow.work' as const] })) };
const base = { 'GET /api/auth/me': activeMe, 'GET /api/workspace/modules': legacyModules };
const sent = (calls: { method: string; path: string; body?: unknown }[], path: string) => calls.filter(c => c.path === path).map(c => c.body);

async function open() {
  renderAt('/flow');
  await userEvent.click((await screen.findAllByRole('button', { name: /^İşler/ }))[0]!);
}

describe('the jobs and services of the map', () => {
  it('shows a job with how far it is, and calls it off', async () => {
    const api = mockFetch({ ...base, 'GET /api/flow': graph([service()]), 'GET /api/flow/jobs': { jobs: [job({}), job({ id: '0190a000-0000-7000-8000-0000000000bb', title: 'Eski iş', state: 'done', can_cancel: false })] }, 'POST /api/flow/jobs/cancel': { jobs: [] } });
    await open();
    expect(screen.getByRole('button', { name: 'İşler: 1' })).toBeInTheDocument();
    const running = await screen.findByRole('list', { name: 'Süren' });
    expect(within(running).getByRole('progressbar', { name: 'Görsel üret' })).toHaveAttribute('aria-valuenow', '40');
    expect(within(running).queryByText('Eski iş')).not.toBeInTheDocument();
    await userEvent.click(within(running).getByRole('button', { name: 'Görsel üret: iptal et' }));
    await waitFor(() => expect(sent(api, '/api/flow/jobs/cancel')).toEqual([{ id: job({}).id, source: 'service' }]));
  });

  it('drops what a job was doing once it is called off', async () => {
    mockFetch({ ...base, 'GET /api/flow': graph([service()]), 'GET /api/flow/jobs': { jobs: [job({ state: 'cancelled', can_cancel: false })] } });
    await open();
    expect(await screen.findByText('İptal edildi')).toBeInTheDocument();
    expect(screen.queryByText('İkinci kare')).not.toBeInTheDocument();
  });

  it('puts another end in a service’s place, and opens a new service', async () => {
    const api = mockFetch({ ...base, 'GET /api/flow': graph([service()]), 'GET /api/flow/jobs': { jobs: [] }, 'POST /api/flow/services/provider': service(), 'POST /api/flow/services': service() });
    await open();
    await userEvent.selectOptions(await screen.findByRole('combobox', { name: 'Görsel üret: kim cevaplıyor' }), 'Codex');
    await waitFor(() => expect(sent(api, '/api/flow/services/provider')).toEqual([{ service: 'draw', provider: `agent-${KEY}`, connected: true }]));
    await userEvent.click(screen.getByRole('button', { name: 'Servis ekle' }));
    const form = screen.getByRole('form', { name: 'Servis ekle' });
    await userEvent.type(within(form).getByRole('textbox', { name: 'Adı' }), 'Puan ver');
    await userEvent.selectOptions(within(form).getByRole('combobox', { name: 'Ne sorulur' }), 'idea');
    await userEvent.selectOptions(within(form).getByRole('combobox', { name: 'Ne döner' }), 'material');
    await userEvent.click(within(form).getByRole('button', { name: 'Ekle' }));
    await waitFor(() => expect(sent(api, '/api/flow/services')).toEqual([{ service: 'puan_ver', label: 'Puan ver', request: 'idea', response: 'material', long: false }]));
  });

  it('asks a service in its type’s fields and shows what came back', async () => {
    const api = mockFetch({ ...base, 'GET /api/flow': graph([service()]), 'GET /api/flow/jobs': { jobs: [job({ state: 'done', can_cancel: false, response: { mime: 'image/png' } })] }, 'POST /api/flow/calls': job({ state: 'asked' }) });
    await open();
    expect(within(await screen.findByRole('list', { name: 'Biten' })).getByText('image/png')).toBeInTheDocument();
    await userEvent.click(await screen.findByRole('button', { name: 'Görsel üret: sor' }));
    await userEvent.type(screen.getByRole('textbox', { name: 'Ne anlatıyor' }), 'Yılbaşı');
    await userEvent.click(screen.getByRole('button', { name: 'Sor' }));
    await waitFor(() => expect(sent(api, '/api/flow/calls')).toEqual([{ service: 'draw', request: { angle: 'Yılbaşı' }, request_key: expect.any(String), wait_s: 0 }]));
  });

  it('puts the provider back when the change is refused, and says why a job ended in words', async () => {
    mockFetch({ ...base, 'GET /api/flow': graph([service()]), 'GET /api/flow/jobs': { jobs: [job({ state: 'failed', can_cancel: false, note: 'tool_unreachable' }), job({ id: '0190a000-0000-7000-8000-0000000000bb', title: 'Afiş', state: 'failed', can_cancel: false, note: 'own_code_7' })] } });
    await open();
    const ended = await screen.findByRole('list', { name: 'Biten' });
    expect(within(ended).getByText('Araca ulaşılamadı.')).toBeInTheDocument();
    expect(within(ended).queryByText('own_code_7')).not.toBeInTheDocument();
    const who = screen.getByRole('combobox', { name: 'Görsel üret: kim cevaplıyor' });
    await userEvent.selectOptions(who, 'Codex');
    await screen.findByRole('alert');
    expect(who).toHaveValue('painter');
  });

  it('draws who asks and who answers as one line on the map', async () => {
    mockFetch({ ...base, 'GET /api/flow': graph([service()]) });
    renderAt('/flow');
    expect(await screen.findByLabelText('Planlama ⇄ Çizim: Görsel üret')).toBeInTheDocument();
  });
});
