import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { Blueprint, ModulesOut, WorkspaceModule } from '@/api/modules';
import { agents, capabilities, me, repMe } from '@/test/fixtures';
import { coreModules, legacyModules } from '@/test/modules';
import { mockFetch, renderAt, withStatus } from '@/test/render';
import { parseBlueprint, portableBlueprint } from '@/lib/modules';

const blueprint: Blueprint = {
  id: 'field-research', name: 'Saha araştırması', description: 'Sahadan gelen kayıtları incele ve raporla.',
  version: '1.0.0', requirements: ['phone-control', 'research-sensor'], workflow: ['Kaydı al', 'Bulguları incele'], builtin: false,
};
const module: WorkspaceModule = {
  blueprint, installed: true, required: false, revision: 4,
  config: { brief: 'Saha verilerini incele.', agent_ids: [], capability_ids: [] },
};
function registry(extra: WorkspaceModule[] = [module]): ModulesOut { return { modules: [...coreModules.modules, ...extra], catalog: [...coreModules.modules.map(m => m.blueprint), blueprint] }; }
const activeMe = { ...me, memberships: me.memberships.map(m => ({ ...m, workspace_status: 'active' as const })) };
function answers(extra: Record<string, unknown> = {}) {
  return { 'GET /api/auth/me': activeMe, 'GET /api/workspace/modules': registry(), 'GET /api/agents': agents, 'GET /api/capabilities': capabilities, 'GET /api/flow': { kinds: [], nodes: [], edges: [], loose: [], sources: [] }, ...extra };
}

describe('modular agent center', () => {
  it('locks the campaigns until a messaging channel is connected, without asking them anything', async () => {
    const locked = { ...registry(), pinned: ['outreach'], modules: registry().modules.map(m => m.blueprint.id === 'outreach' ? { ...m, installed: true } : m), availability: { outreach: { ready: false, missing: ['messaging'] }, strategy: { ready: true, missing: [] } } };
    const calls = mockFetch(answers({ 'GET /api/workspace/modules': locked }));
    renderAt('/outreach');
    expect(await screen.findByRole('heading', { name: 'Connect an account for Campaigns', level: 1 })).toBeInTheDocument();
    expect(await within(screen.getByTestId('module-missing')).findByRole('button', { name: /WhatsApp/ })).toBeInTheDocument();
    expect(calls.some(call => call.path.startsWith('/api/outreach/'))).toBe(false);
  });

  it('shows on the module screen who sits in it and what the seat holds, as the agent reads it', async () => {
    const seat = {
      module: { id: 'field-research', name: 'Saha araştırması', description: '', brief: '' },
      sources: [{ capability_id: 'c9', name: 'Analiz MCP', kind_key: 'tool_mcp', status: 'verified', callable: true }],
      inputs: [{ kind: 'post', waiting: 3, from: ['social'] }], outputs: [{ kind: 'duygu_analizi', to: ['ideas'] }],
      steps: ['Kaydı al'], tools: ['jeeta_flow_records'], work: [{ kind: 'flow_inbox', priority: 2 }],
      holders: [{ id: 'agent:k1', name: 'codex', kind: 'agent' }], shared_tools: [],
    };
    mockFetch(answers({ 'GET /api/flow/modules/field-research/seat': seat }));
    renderAt('/modules/field-research');
    const box = await screen.findByRole('region', { name: 'In the seat' });
    expect(await within(box).findByText('codex')).toBeInTheDocument();
    expect(within(box).getByText('1 jobs waiting')).toBeInTheDocument();
    expect(within(within(box).getByRole('list', { name: 'Kinds it takes' })).getByText('Post')).toBeInTheDocument();
    expect(within(within(box).getByRole('list', { name: 'Kinds it produces' })).getByText('duygu analizi')).toBeInTheDocument();
    expect(within(box).getByText('Analiz MCP')).toBeInTheDocument();
    await userEvent.click(within(box).getByRole('button', { name: /1 tools/ }));
    expect(within(box).getByText('jeeta_flow_records')).toBeInTheDocument();
  });

  it('says what the module cannot do on its own, and why at a tap', async () => {
    const answer = { question: 'reusability', asks: 'Can it be installed a second time?', state: 'missing', why: 'A workspace holds one of it.', by: 'jeeta' };
    mockFetch(answers({ 'GET /api/workspace/quality': [{ module_id: 'field-research', name: 'Saha', met: 0, answers: [answer] }] }));
    renderAt('/modules/field-research');
    const box = within(await screen.findByRole('region', { name: /Stands on its own/ }));
    expect(box.getByText('Does not meet')).toBeInTheDocument();
    await userEvent.click(box.getByRole('button', { name: answer.asks }));
    expect(box.getByText(answer.why)).toBeInTheDocument();
  });

  it('turns the latest version of a module off and on again, and not one Jeeta holds', async () => {
    const user = userEvent.setup();
    const at = (version: number, held: unknown = null) => ({ module_id: 'content', version, newest: 2, lowest: 1, chosen: version === 2 ? null : version, held, versions: [{ version: 2, day: '2027-01-01', name: 'Everything at once', what: 'Names every problem.' }] });
    const answer = { 'GET /api/workspace/modules': legacyModules, 'GET /api/workspace/modules/content/version': at(2), 'PUT /api/workspace/modules/content/version': at(1) };
    const calls = mockFetch(answers(answer));
    const shown = renderAt('/modules/content');
    const box = await screen.findByRole('region', { name: /^Versions/ });
    await user.click(within(box).getByRole('button', { name: 'Turn off: Everything at once' }));
    expect(await within(box).findByText('Version 1 in use')).toBeInTheDocument();
    await user.click(within(box).getByRole('button', { name: 'Turn on: Everything at once' }));
    await waitFor(() => expect(calls.filter(c => c.method === 'PUT').map(c => c.body)).toEqual([{ version: 1 }, { version: null }]));
    shown.unmount();
    mockFetch(answers({ ...answer, 'GET /api/workspace/modules/content/version': { ...at(1, { version: 1, why: 'Too long', at: '2027-01-01T08:00:00Z' }), chosen: null } }));
    renderAt('/modules/content');
    const held = await screen.findByRole('region', { name: /^Versions/ });
    expect(within(held).getByText('Jeeta keeps it off: Too long')).toBeInTheDocument();
    expect(within(held).queryByRole('button')).toBeNull();
  });

  it('puts an earlier state of a module back after showing what it does, and offers to undo it', async () => {
    const user = userEvent.setup();
    const snapshot = (id: string, cause: string) => ({ id, module_id: 'strategy', cause, taken_at: '2027-01-01T08:00:00Z', expires_at: '2027-01-31T08:00:00Z', rows: 7 });
    const out = (done: boolean) => ({ snapshot: snapshot('s1', 'nightly'), done, tables: [{ table: 'knowledge_cards', added: 2, changed: 1, same: 3, left: 1 }], left: [{ table: 'knowledge_cards', name: 'Prices', why: 'place_taken' }, { table: 'design_versions', name: '', why: 'decided' }], gone: [{ table: 'ideas', field: 'old_mood' }], undo: done ? 's2' : null });
    const calls = mockFetch(answers({
      'GET /api/workspace/modules/strategy/snapshots': { module_id: 'strategy', tables: [{ table: 'knowledge_cards', how: 'back' }], snapshots: [snapshot('s1', 'nightly')] },
      'GET /api/workspace/snapshots/s1': out(false), 'PUT /api/workspace/snapshots/s1': out(true), 'GET /api/workspace/snapshots/s2': { ...out(false), snapshot: snapshot('s2', 'before_put_back') },
    }));
    renderAt('/modules/strategy');
    const box = await screen.findByRole('region', { name: 'Records' });
    await user.click(await within(box).findByRole('button', { name: /^Go back to/ }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(await dialog.findByText('Prices')).toBeInTheDocument();
    expect(dialog.getByText('Its place is taken')).toBeInTheDocument();
    expect(dialog.getByText('Design version')).toBeInTheDocument();
    expect(dialog.getByText('No longer kept in Jeeta: old mood')).toBeInTheDocument();
    expect(dialog.getByRole('status')).toHaveTextContent('Come back');
    expect(calls.some(c => c.method === 'PUT')).toBe(false);
    await user.click(dialog.getByRole('button', { name: 'Go back' }));
    expect(await dialog.findByText('Back to this state')).toBeInTheDocument();
    expect(dialog.getByText('2 that came back will stay')).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Undo' }));
    await waitFor(() => expect(calls.some(c => c.path === '/api/workspace/snapshots/s2')).toBe(true));
    expect(dialog.getByText('Go back to this state?')).toBeInTheDocument();
  });

  it('downloads every record of a module, page after page', async () => {
    let file: Blob | undefined;
    const before = { create: URL.createObjectURL, revoke: URL.revokeObjectURL };
    URL.createObjectURL = (b: Blob) => { file = b; return 'blob:x'; };
    URL.revokeObjectURL = () => undefined;
    try {
      const at = '/api/workspace/modules/field-research/records';
      const calls = mockFetch(answers({
        [`GET ${at}`]: { tables: [{ name: 'notes', rows: 2 }], rows: [], next: null },
        [`GET ${at}?table=notes&after=0&limit=1000`]: { tables: [], rows: [{ id: 1 }], next: 1 },
        [`GET ${at}?table=notes&after=1&limit=1000`]: { tables: [], rows: [{ id: 2 }], next: null },
      }));
      renderAt('/modules/field-research');
      const box = await screen.findByRole('region', { name: 'Records' });
      expect(within(box).queryByRole('button', { name: 'Keep as it is now' })).toBeNull();
      await userEvent.click(within(box).getByRole('button', { name: 'Download all' }));
      await waitFor(() => expect(file).toBeDefined());
      expect(calls.filter(c => c.path.startsWith(at))).toHaveLength(4);
      const text = await new Promise<string>(done => { const r = new FileReader(); r.onload = () => done(String(r.result)); r.readAsText(file!); });
      expect(JSON.parse(text).records).toEqual({ notes: [{ id: 1 }, { id: 2 }] });
    } finally { URL.createObjectURL = before.create; URL.revokeObjectURL = before.revoke; }
  });

  it('names an either-or requirement in words and marks whether it is connected', async () => {
    const outreach = { ...legacyModules.modules.find(m => m.blueprint.id === 'outreach')!, blueprint: { ...legacyModules.modules.find(m => m.blueprint.id === 'outreach')!.blueprint, requirements: ['mailbox|sms_line|whatsapp_cloud', 'Serbest not'] } };
    const data = { ...legacyModules, modules: legacyModules.modules.map(m => m.blueprint.id === 'outreach' ? outreach : m), availability: { outreach: { ready: false, missing: ['mailbox|sms_line|whatsapp_cloud'] } } };
    mockFetch(answers({ 'GET /api/workspace/modules': data }));
    renderAt('/modules/outreach');
    const label = await screen.findByText('Mailbox, SMS line or WhatsApp Business');
    expect(label.closest('li')?.querySelector('[aria-label="Not connected"]')).not.toBeNull();
    expect(screen.getByText('Serbest not').closest('li')?.querySelector('[aria-label]')).toBeNull();
  });

  it('persists the instructions and an agent over the module\'s current links, with the revision stamp', async () => {
    const user = userEvent.setup();
    const linked = { ...module, config: { ...module.config, capability_ids: [capabilities[0].capability.id] } };
    const next = { ...linked, revision: 5, config: { brief: 'Yeni talimat', agent_ids: [agents[0].id], capability_ids: [capabilities[0].capability.id] } };
    const calls = mockFetch(answers({ 'GET /api/workspace/modules': registry([linked]), 'PATCH /api/workspace/modules/field-research': registry([next]) }));
    renderAt('/modules/field-research');
    await user.click(await screen.findByRole('button', { name: 'Agents and capabilities' }));
    const brief = screen.getByLabelText('Working instructions');
    await user.clear(brief); await user.type(brief, 'Yeni talimat');
    await user.click(await screen.findByRole('checkbox', { name: /ornek-istemci/ }));
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(calls.find(call => call.method === 'PATCH')?.body).toEqual({ config: next.config, revision: 4 }));
    expect(calls.filter(call => call.method !== 'GET')).toHaveLength(1);
  });

  it('lists the sources the map links to the module and links more through the map', async () => {
    const user = userEvent.setup();
    const source = (id: string, name: string, linked: boolean) => ({ capability_id: id, name, kind_key: 'tool_mcp', group: 'tool', status: 'verified', feeds: ['field-research'], linked: linked ? ['field-research'] : [] });
    const graph = { kinds: [], nodes: [], edges: [], loose: [], sources: [source('c1', 'Firecrawl', true), source('c2', 'Phone', false), { ...source('c3', 'Other', false), feeds: ['inbox'] }] };
    const calls = mockFetch(answers({ 'GET /api/flow': graph, 'POST /api/flow/wires': { ...graph, sources: graph.sources.slice(1) } }));
    renderAt('/modules/field-research');
    await user.click(await screen.findByRole('button', { name: 'Agents and capabilities' }));
    const list = await screen.findByRole('region', { name: 'Connected sources' });
    expect(within(list).getByRole('link', { name: 'Firecrawl' })).toHaveAttribute('href', '/capabilities?open=c1');
    expect(within(list).queryByText('Other')).not.toBeInTheDocument();
    // Only a link a person made comes off; one a requirement makes stays.
    expect(within(list).queryByRole('button', { name: /Phone/ })).not.toBeInTheDocument();
    expect(within(list).getByRole('link', { name: 'Add a source' })).toHaveAttribute('href', '/?add=source&to=field-research');
    await user.click(within(list).getByRole('button', { name: 'Take the link to Firecrawl off' }));
    await waitFor(() => expect(calls.find(call => call.method === 'POST')?.body).toEqual({ from: 'src:c1', to: 'field-research', connected: false }));
  });

  it('keeps a stale edit visible when the server rejects its revision', async () => {
    const user = userEvent.setup();
    const calls = mockFetch(answers({ 'PATCH /api/workspace/modules/field-research': withStatus(409, { code: 'CONFLICT', message: 'revision changed', details: {} }) }));
    renderAt('/modules/field-research');
    await user.click(await screen.findByRole('button', { name: 'Agents and capabilities' }));
    await user.type(screen.getByLabelText('Working instructions'), ' Taslak korunacak.');
    await user.click(await screen.findByRole('button', { name: 'Save' }));
    await waitFor(() => expect(calls.some(call => call.method === 'PATCH')).toBe(true));
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(screen.getByLabelText('Working instructions')).toHaveValue('Saha verilerini incele. Taslak korunacak.');
  });

  it('requires confirmation to remove an optional module and never deletes its capabilities', async () => {
    const user = userEvent.setup();
    const calls = mockFetch(answers({ 'DELETE /api/workspace/modules/field-research': registry([{ ...module, installed: false }]) }));
    const { router } = renderAt('/modules/field-research');
    await user.click(await screen.findByRole('button', { name: 'Remove module' }));
    expect(calls.filter(call => call.method === 'DELETE')).toHaveLength(0);
    const dialog = screen.getByRole('dialog');
    expect(dialog).toHaveTextContent('are retained');
    await user.click(within(dialog).getByRole('button', { name: 'Remove module' }));
    await waitFor(() => expect(router.state.location.pathname).toBe('/'));
    expect(calls.filter(call => call.method === 'DELETE').map(call => call.path)).toEqual(['/api/workspace/modules/field-research']);
  });

  it('does not offer removal for required modules', async () => {
    mockFetch(answers());
    renderAt('/modules/inbox');
    expect(await screen.findByRole('heading', { name: 'Inbox', level: 1 })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Remove module' })).not.toBeInTheDocument();
  });

  it('does not offer mutation controls without capability management permission', async () => {
    mockFetch(answers({ 'GET /api/auth/me': { ...repMe, memberships: repMe.memberships.map(m => ({ ...m, workspace_status: 'active' })) } }));
    const { router } = renderAt('/modules');
    // The catalog lives in the showcase now; without management it offers nothing to add.
    await waitFor(() => expect(router.state.location.pathname).toBe('/showcase'));
    expect(await screen.findByRole('heading', { level: 1, name: 'Store' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Add/ })).not.toBeInTheDocument();
  });
});

describe('portable blueprint boundary', () => {
  it('accepts arbitrary declarative requirements while rejecting URLs, code, bindings and built-in overrides', () => {
    const portable = portableBlueprint(blueprint);
    expect(parseBlueprint(portable)).toEqual(blueprint);
    for (const extra of [{ route: 'https://example.com' }, { script: 'alert(1)' }, { agent_ids: [agents[0].id] }, { builtin: true }]) {
      expect(parseBlueprint({ ...portable, ...extra })).toBeNull();
    }
    expect(parseBlueprint({ ...portable, id: '../inbox' })).toBeNull();
  });
});

describe('what a module is for, who answers for it and its documents', () => {
  const team = [{ membership_id: 'm1', user_id: 'u-ayse', email: 'ayse@example.test', display_name: 'Ayşe Kaya', role_key: 'owner', role_name: 'Owner', status: 'active', created_at: '2026-01-01T00:00:00Z' }];
  const seat = { module: { id: 'field-research', name: 'Saha araştırması', description: '', brief: '' }, sources: [], inputs: [], outputs: [], holders: [], tools: [], work: [] };
  const filled: WorkspaceModule = { ...module, config: { ...module.config, goal: { text: 'Müşteriye hızlı dön', measure: 'First reply time', target: '15 min' }, owner: 'u-ayse', links: [{ title: 'Yanıt kılavuzu', url: 'https://example.test/kilavuz' }] } };

  it('shows the goal, the responsible person and the documents on the module screen', async () => {
    mockFetch(answers({ 'GET /api/workspace/modules': registry([filled]), 'GET /api/team': team, 'GET /api/flow/modules/field-research/seat': seat }));
    renderAt('/modules/field-research');
    const identity = await screen.findByRole('region', { name: 'Goal, owner and documents' });
    expect(within(identity).getByText('Müşteriye hızlı dön')).toBeInTheDocument();
    expect(within(identity).getByText('First reply time')).toBeInTheDocument();
    expect(within(identity).getByText('15 min')).toBeInTheDocument();
    expect(await within(identity).findByText('Ayşe Kaya')).toBeInTheDocument();
    expect(within(identity).getByRole('link', { name: 'Yanıt kılavuzu' })).toHaveAttribute('href', 'https://example.test/kilavuz');
  });

  it('saves a goal, a responsible person and a document from the settings', async () => {
    const calls = mockFetch(answers({ 'GET /api/team': team, 'GET /api/flow/modules/field-research/seat': seat, 'PATCH /api/workspace/modules/field-research': registry([filled]) }));
    renderAt('/modules/field-research');
    const user = userEvent.setup();
    await user.click(await screen.findByRole('button', { name: 'Agents and capabilities' }));
    await user.type(screen.getByLabelText('What must this module achieve?'), 'Müşteriye hızlı dön');
    await user.type(screen.getByLabelText('Measure'), 'First reply time');
    await user.type(screen.getByLabelText('Target'), '15 min');
    await waitFor(() => expect(screen.getByRole('option', { name: 'Ayşe Kaya' })).toBeInTheDocument());
    await user.selectOptions(screen.getByLabelText('Responsible'), 'u-ayse');
    await user.click(screen.getByRole('button', { name: 'Add a document' }));
    await user.type(screen.getByLabelText('Document name'), 'Yanıt kılavuzu');
    // A document without a web address is not sent.
    expect(screen.getByRole('alert')).toHaveTextContent('http');
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
    await user.type(screen.getByLabelText('Link'), 'https://example.test/kilavuz');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(calls.some(c => c.method === 'PATCH')).toBe(true));
    const sent = calls.find(c => c.method === 'PATCH')!.body as { config: WorkspaceModule['config']; revision: number };
    expect(sent.revision).toBe(4);
    expect(sent.config).toMatchObject({ brief: 'Saha verilerini incele.', goal: { text: 'Müşteriye hızlı dön', measure: 'First reply time', target: '15 min' }, owner: 'u-ayse', links: [{ title: 'Yanıt kılavuzu', url: 'https://example.test/kilavuz' }] });
  });
});
