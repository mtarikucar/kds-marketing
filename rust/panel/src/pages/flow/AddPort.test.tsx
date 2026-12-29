import { describe, expect, it } from 'vitest';
import { screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { FlowNode, GraphOut } from '@/api/flow';
import { me } from '@/test/fixtures';
import { legacyModules } from '@/test/modules';
import { mockFetch, renderAt } from '@/test/render';

const node = (id: string, name: string, consumes: string[], produces: string[], extra: Partial<FlowNode> = {}): FlowNode => ({
  id, name, description: '', builtin: true, installed: true, required: false, consumes, produces, agents: 0, ready: true, work: 0, inputs: [], added_inputs: [], added_outputs: [], works: [], ...extra,
});
const graph = (added: string[] = []): GraphOut => ({
  kinds: [
    { key: 'lead', description: '', type: 'lead', fields: [{ name: 'name', type: 'text', required: true }] },
    { key: 'raw_lead', description: '', type: 'lead', fields: [{ name: 'name', type: 'text', required: true }] },
    { key: 'visitor', description: '', type: 'visitor', label: 'Fuar ziyaretçisi', own: true, fields: [] },
  ],
  nodes: [
    node('prospects', 'Prospects', ['raw_lead', ...added], ['lead'], { works: ['lead'], added_inputs: added }),
    node('fair', 'Fuar standı', [], ['visitor'], { builtin: false }),
  ],
  edges: [],
  loose: [{ module: 'prospects', kind: 'raw_lead', side: 'input' }],
});
const activeMe = { ...me, memberships: me.memberships.map(m => ({ ...m, workspace_status: 'active' as const })) };
const base = { 'GET /api/auth/me': activeMe, 'GET /api/workspace/modules': legacyModules, 'GET /api/flow': graph() };

async function openAdd(name = 'Add an input') {
  await userEvent.click((await screen.findAllByRole('button', { name }))[0]!);
  return screen.findByRole('dialog');
}

describe('adding an input or output to a module', () => {
  it('shows on the page what the module listens to with nobody writing yet', async () => {
    mockFetch(base);
    renderAt('/modules/prospects');
    const trail = await screen.findByRole('navigation', { name: 'Place in the flow' });
    expect(within(trail).getByText('Raw lead')).toBeInTheDocument();
  });

  it('adds one there is, says who writes it, and takes it off again', async () => {
    const answers = { ...base, 'POST /api/flow/ports': graph(['visitor']) };
    const calls = mockFetch(answers);
    const posts = () => calls.filter(c => c.method === 'POST' && c.path === '/api/flow/ports').map(c => c.body);
    renderAt('/modules/prospects');
    let dialog = await openAdd();
    await userEvent.click(within(dialog).getByRole('radio', { name: 'Fuar ziyaretçisi' }));
    expect(within(dialog).getByText(/Fuar standı/)).toBeInTheDocument();
    expect(within(dialog).getByText('Whoever sits in the module works this.')).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole('button', { name: 'Add' }));
    expect(posts()).toEqual([{ module_id: 'prospects', topic: 'visitor', side: 'input', connected: true, waiting: false }]);
    answers['GET /api/flow'] = graph(['visitor']);
    dialog = await openAdd();
    await userEvent.click(within(dialog).getByRole('button', { name: 'Fuar ziyaretçisi: take off' }));
    expect(posts()[1]).toEqual({ module_id: 'prospects', topic: 'visitor', side: 'input', connected: false });
  });

  it('opens a new one like a type there is, then adds it', async () => {
    const calls = mockFetch({ ...base, 'POST /api/flow/topics': graph(), 'POST /api/flow/ports': graph() });
    renderAt('/modules/prospects');
    const dialog = await openAdd();
    await userEvent.type(within(dialog).getByRole('textbox', { name: 'Write a new one' }), 'Fuar adayı');
    await userEvent.selectOptions(within(dialog).getByRole('combobox', { name: 'Its fields' }), 'lead');
    expect(within(dialog).getByText('The module works this by itself.')).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole('button', { name: 'Add' }));
    expect(calls.filter(c => c.method === 'POST').map(c => c.body)).toEqual([
      { topic: 'fuar_adayi', label: 'Fuar adayı', type: 'lead' },
      { module_id: 'prospects', topic: 'fuar_adayi', side: 'input', connected: true, waiting: false },
    ]);
  });
});
