import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { ModulesOut, WorkspaceModule } from '@/api/modules';
import type { CapabilityOut } from '@/api/types';
import en from '@/i18n/en.json';
import { capabilities, connectorHealth, groups, budgetItems, me, repMe } from '@/test/fixtures';
import { mockFetch, renderAt } from '@/test/render';

/** A connection's row in the list: a button that opens its panel, named by the connection first. */
const row = (name: string) => screen.queryByRole('button', { name: new RegExp(`^${name}`) });
const purpose = () => screen.getByRole('combobox', { name: en.capabilities.workbench.purposeLabel });

const custom: CapabilityOut = {
  ...capabilities[0],
  capability: {
    ...capabilities[0].capability,
    id: '0193a000-0000-7000-8000-0000000000c1',
    kind_key: 'other', key_detail: 'workshop-cad', name: 'Atölye CAD',
    description: 'Parça ölçülerinden teknik çizim üretir.',
    status: 'declared', reach: 'agent', has_sealed_config: false,
  },
  effective_status: 'declared',
};
function module(id: string, name: string, ids: string[], installed = true): WorkspaceModule {
  return { blueprint: { id, name, description: '', version: '1.0', requirements: [], workflow: [], builtin: false },
    installed, required: false, revision: 1, config: { brief: '', agent_ids: [], capability_ids: ids } };
}
const registry: ModulesOut = { modules: [
  module('engineering', 'Ürün geliştirme', [custom.capability.id]),
  module('quality', 'Kalite kontrol', [custom.capability.id]),
  module('old', 'Kaldırılmış modül', [capabilities[0].capability.id], false),
], catalog: [] };
const routes = {
  'GET /api/auth/me': me,
  'GET /api/workspace/modules': registry,
  'GET /api/capabilities': [...capabilities, custom],
  'GET /api/capability-groups': groups,
  'GET /api/budget/items': budgetItems,
  'GET /api/connectors/health': connectorHealth,
};

describe('extensible ability inventory', () => {
  it('records a source of its own from the one new-connection picker, without inventing an adapter connection', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({ ...routes, 'POST /api/capabilities': custom, [`GET /api/capabilities/${custom.capability.id}`]: custom });
    renderAt('/capabilities');
    await user.click(await screen.findByRole('button', { name: en.connections.new }));
    await user.click(await screen.findByRole('button', { name: /^Your own source/ }));
    await user.click(screen.getByLabelText(en.connect.own.name));
    await user.paste('Renk ölçümü');
    await user.click(screen.getByLabelText(en.connect.own.about));
    await user.paste('USB ölçüm cihazından renk değerini okur.');
    // With no address nothing asks for a key: the agent holds this one itself.
    expect(screen.queryByLabelText(en.connect.mcp.token)).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: en.connect.own.submit }));
    await waitFor(() => expect(calls.filter(call => call.method === 'POST')).toEqual([
      expect.objectContaining({ path: '/api/capabilities', body: {
        kind_key: 'other', key_detail: 'renk-olcumu', name: 'Renk ölçümü',
        description: 'USB ölçüm cihazından renk değerini okur.',
      } }),
    ]));
    expect(calls.some(call => call.path.includes('/connectors/') && call.method !== 'GET')).toBe(false);
    // Recorded, it opens as itself.
    expect(await screen.findByRole('heading', { level: 2, name: custom.capability.name })).toBeInTheDocument();
  });

  it('filters custom abilities and searches their stable identifier', async () => {
    const user = userEvent.setup();
    mockFetch(routes);
    renderAt('/capabilities');
    await waitFor(() => expect(row(custom.capability.name)).toBeInTheDocument());
    await user.selectOptions(purpose(), 'custom');
    expect(row(custom.capability.name)).toBeInTheDocument();
    expect(row('Atölye Instagram')).not.toBeInTheDocument();
    await user.type(screen.getByRole('textbox', { name: en.capabilities.workbench.search }), 'workshop-cad');
    expect(row(custom.capability.name)).toBeInTheDocument();
  });

  it('shows shared module usage and ignores removed module bindings', async () => {
    const user = userEvent.setup();
    mockFetch({ ...routes, [`GET /api/capabilities/${custom.capability.id}`]: custom });
    renderAt('/capabilities');
    await waitFor(() => expect(row(custom.capability.name)).toHaveTextContent('Ürün geliştirme, Kalite kontrol'));
    const selector = screen.getByRole('combobox', { name: 'Used by module' });
    expect(within(selector).queryByRole('option', { name: 'Kaldırılmış modül' })).not.toBeInTheDocument();
    await user.selectOptions(selector, 'engineering');
    expect(row('Atölye Instagram')).not.toBeInTheDocument();
    await user.click(row(custom.capability.name) as HTMLElement);
    const panel = within(await screen.findByRole('dialog'));
    expect(await panel.findByRole('link', { name: 'Ürün geliştirme' })).toHaveAttribute('href', '/modules/engineering');
    expect(panel.getByRole('link', { name: 'Kalite kontrol' })).toHaveAttribute('href', '/modules/quality');
  });

  it('unassigned shows only what no installed module uses', async () => {
    const user = userEvent.setup();
    mockFetch(routes);
    renderAt('/capabilities');
    await waitFor(() => expect(row(custom.capability.name)).toBeInTheDocument());
    await user.selectOptions(screen.getByRole('combobox', { name: 'Used by module' }), 'unassigned');
    expect(row(custom.capability.name)).not.toBeInTheDocument();
    expect(row('Atölye Instagram')).toBeInTheDocument();
  });

  it('allows read-only discovery while hiding all creation controls', async () => {
    mockFetch({ ...routes, 'GET /api/auth/me': repMe });
    renderAt('/capabilities?goal=custom');
    await waitFor(() => expect(row(custom.capability.name)).toBeInTheDocument());
    expect(screen.queryByRole('button', { name: en.connections.new })).not.toBeInTheDocument();
  });

  it('brings phones and computer access into the same device view', async () => {
    const user = userEvent.setup();
    const computerAccess: CapabilityOut = { ...custom, capability: {
      ...custom.capability, id: '0193a000-0000-7000-8000-0000000000c2',
      kind_key: 'shell', key_detail: null, name: 'Atölye bilgisayarı erişimi',
    } };
    mockFetch({ ...routes, 'GET /api/capabilities': [...capabilities, computerAccess] });
    renderAt('/capabilities');
    await waitFor(() => expect(row('Saha telefonu')).toBeInTheDocument());
    await user.selectOptions(purpose(), 'devices');
    expect(row('Saha telefonu')).toBeInTheDocument();
    expect(row(computerAccess.capability.name)).toBeInTheDocument();
    expect(row('Atölye Instagram')).not.toBeInTheDocument();
  });
});
