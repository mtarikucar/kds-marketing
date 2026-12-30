import { describe, expect, it } from 'vitest';
import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { FlowRecord, GraphOut } from '@/api/flow';
import { istanbulDay } from '@/api/materials';
import { capabilities, me } from '@/test/fixtures';
import { legacyModules } from '@/test/modules';
import { mockFetch, renderAt, withStatus } from '@/test/render';
import { postRow, postsAnswers, postsOut, setViewport, wait, TIKTOK } from '@/test/postsPage';

// Every module opens its own screen for its own job (owner 2026-12-11): no two modules share a page.

const activeMe = {
  ...me,
  memberships: me.memberships.map((m) => ({
    ...m,
    workspace_status: 'active' as const,
    permissions: [...new Set([...m.permissions, 'flow.work' as const, 'inbox.work' as const, 'content.manage' as const, 'capabilities.manage' as const])],
  })),
};
const builtin = (id: string, name: string) => ({
  blueprint: { id, name, description: '', version: '1', requirements: [], workflow: [], builtin: true, consumes: [], produces: [] },
  installed: true, required: false, revision: 1, config: { brief: '', agent_ids: [], capability_ids: [] },
});
const registry = {
  ...legacyModules,
  modules: [...legacyModules.modules, builtin('ideas', 'Ideas and campaigns'), builtin('results', 'Past results'), builtin('daily', 'Günlük içerik ajanı')],
};
const record = (id: string, kind: string, producer: string, title: string, data: Record<string, unknown> = {}, summary = ''): FlowRecord => ({
  id, kind, producer, title, summary, link: null, data, inputs: [], created_by: null, created_at: new Date().toISOString(),
});
/** An idea as `GET /api/ideas` lists it. */
const idea = (id: string, title: string, status: string, stage: string, extra: Record<string, unknown> = {}) => ({
  id, title, angle: '', status, created_by: { kind: 'system', component: 'planner' }, revision: 1,
  created_at: '2026-12-12T09:00:00Z', updated_at: '2026-12-12T09:00:00Z',
  trace: { stage, posts: [], results: [] }, ...extra,
});

describe('Stüdyo', () => {
  it('lays the contents in the making out by step, and a card opens that content’s production', async () => {
    setViewport('desk');
    const rows = [
      postRow('content:a1', { kind: 'content', title: 'Yılbaşı figürü', progress: { index: 2, state: 'current' }, channel: null, publish_at: null }),
      postRow('content:a2', { kind: 'content', title: 'Atölyeden bir gün', progress: { index: 3, state: 'waiting_person' }, waits: [wait('approval')], channel: null, publish_at: null }),
      postRow('slot:s9', { title: 'Yayındaki', progress: { index: 7, state: 'done' }, status: 'published' }),
    ];
    mockFetch({
      ...postsAnswers(postsOut({ rows })),
      'GET /api/auth/me': activeMe,
      'GET /api/workspace/modules': registry,
      'GET /api/flow/modules/ideas/records?view=produced&limit=8': { module_id: 'ideas', view: 'produced', records: [record('i1', 'idea', 'ideas', 'Evcil hayvan figürü')] },
    });
    const { router } = renderAt('/content');
    const board = await screen.findByRole('list', { name: 'Production board' });
    const text = within(board).getByRole('listitem', { name: /Text/ });
    expect(await within(text).findByText('Yılbaşı figürü')).toBeInTheDocument();
    const visual = within(board).getByRole('listitem', { name: /Visual/ });
    expect(within(visual).getByText('Atölyeden bir gün')).toBeInTheDocument();
    expect(within(visual).getByText('Waiting for your approval')).toBeInTheDocument();
    // What went out is the calendar's, not the studio's.
    expect(within(board).queryByText('Yayındaki')).not.toBeInTheDocument();
    expect(await screen.findByText('Evcil hayvan figürü')).toBeInTheDocument();
    await userEvent.click(within(text).getByRole('button', { name: /Yılbaşı figürü/ }));
    await waitFor(() => expect(router.state.location.search).toBe('?studio=area-a1'));
  });
});

describe('Takvim', () => {
  it('puts each post on its day with its account and time, and what waits for approval beside', async () => {
    setViewport('desk');
    const today = new Date();
    today.setHours(15, 30, 0, 0);
    const rows = [
      postRow('slot:s1', { title: 'Bugünkü reel', publish_at: today.toISOString(), progress: { index: 6, state: 'current' } }),
      postRow('slot:s2', { title: 'To review', channel: TIKTOK, publish_at: null, progress: { index: 5, state: 'waiting_person' }, waits: [wait('approval')], status: 'waiting_you' }),
      postRow('content:a3', { kind: 'content', title: 'In production', channel: null, publish_at: null, progress: { index: 2, state: 'current' } }),
    ];
    mockFetch({ ...postsAnswers(postsOut({ rows })), 'GET /api/auth/me': activeMe, 'GET /api/workspace/modules': registry });
    const { router } = renderAt('/social');
    const month = await screen.findByRole('list', { name: 'Month' });
    const entry = await within(month).findByRole('button', { name: /Bugünkü reel/ });
    expect(entry).toHaveTextContent('15:30');
    expect(entry).toHaveTextContent('Instagram');
    expect(screen.getByRole('heading', { name: /Waiting for your approval/ })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /To review/ })).toBeInTheDocument();
    // A content in the making is the studio's.
    expect(screen.queryByText('In production')).not.toBeInTheDocument();
    await userEvent.click(entry);
    await waitFor(() => expect(router.state.location.search).toBe('?slot=s1'));
    await userEvent.click(within(screen.getByRole('group', { name: 'View' })).getByRole('button', { name: 'Week' }));
    expect(within(screen.getByRole('list', { name: 'Week' })).getByText('Bugünkü reel')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Next' }));
    expect(within(screen.getByRole('list', { name: 'Week' })).queryByText('Bugünkü reel')).not.toBeInTheDocument();
  });

  it('shows the plan on its days and what has to be shot for it, moves an idea and takes a new one', async () => {
    setViewport('desk');
    const at = (days: number) => { const d = new Date(); d.setDate(d.getDate() + days); return istanbulDay(d); };
    const idea = (id: string, title: string, extra: Record<string, unknown>) => ({
      id, title, angle: '', status: 'new', format: 'reel', created_by: { kind: 'system', component: 'planner' }, revision: 1,
      created_at: '2026-12-12T09:00:00Z', updated_at: '2026-12-12T09:00:00Z', trace: { stage: 'idea', posts: [], results: [] }, ...extra,
    });
    const calls = mockFetch({
      ...postsAnswers(postsOut({ rows: [postRow('need:r1', { kind: 'need', title: 'Kutudan çıkarma videosu', channel: null, publish_at: null, waits: [wait('need_photo')], status: 'waiting_you' })] })),
      'GET /api/auth/me': activeMe,
      'GET /api/workspace/modules': registry,
      'GET /api/ideas?status=new%2Caccepted%2Cin_production&limit=200': {
        ideas: [
          idea('i1', 'Kutu açılışı', { day: at(5), shoot: 'Kutudan çıkarma videosu' }),
          idea('i2', 'Couple figurine', { day: at(8), material_ids: ['m1'] }),
          idea('i3', 'Çoktan çıktı', { day: at(9), trace: { stage: 'published', posts: [{ row_id: 'p', published_at: '2026-12-12T09:00:00Z', status: 'published', format: 'reel' }], results: [] } }),
        ],
        counts: {},
      },
      'GET /api/studio/shoot-requests': [{ id: 'r1', reason: { kind: 'idea', idea_id: 'i1' }, text: 'Kutudan çıkarma videosu', status: 'open', by: at(5), created_at: '2026-12-12T09:00:00Z' }],
      'POST /api/ideas/i1/plan': idea('i1', 'Kutu açılışı', { day: at(6) }),
      'POST /api/ideas': idea('i4', 'New idea', { day: at(3) }),
    });
    renderAt('/social');
    const month = await screen.findByRole('list', { name: 'Month' });
    const planned = await within(month).findByRole('button', { name: /Kutu açılışı/ });
    expect(planned).toHaveTextContent('To shoot');
    expect(within(month).getByRole('button', { name: /Couple figurine/ })).toHaveTextContent('Material ready');
    expect(within(month).queryByText('Çoktan çıktı')).not.toBeInTheDocument();
    const shoots = screen.getByRole('region', { name: 'To shoot' });
    expect(within(shoots).getByRole('button', { name: 'Kutudan çıkarma videosu' })).toBeInTheDocument();
    await waitFor(() => expect(shoots).toHaveTextContent(String(Number(at(5).slice(8)))));

    await userEvent.click(planned);
    const dialog = await screen.findByRole('dialog');
    fireEvent.change(within(dialog).getByLabelText('Posting day'), { target: { value: at(6) } });
    await userEvent.click(within(dialog).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(calls.find((c) => c.path === '/api/ideas/i1/plan')?.body).toEqual({ day: at(6) }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());

    await userEvent.click(screen.getAllByRole('button', { name: /Add an idea to this day/ })[0]);
    await userEvent.type(await screen.findByRole('textbox', { name: 'What will be posted?' }), 'New idea');
    await userEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(calls.find((c) => c.method === 'POST' && c.path === '/api/ideas')?.body).toMatchObject({ title: 'New idea', day: at(0) }));
  }, 20_000);
});

describe('the modules of the content chain', () => {
  it('Ideas and campaigns lists its ideas with how far each got, decides them and adds a new one', async () => {
    const counts = { new: 1, in_production: 1, parked: 1 };
    const calls = mockFetch({
      'GET /api/auth/me': activeMe,
      'GET /api/workspace/modules': registry,
      'GET /api/ideas?status=accepted%2Cin_production%2Cparked&limit=30': {
        ideas: [
          idea('i1', 'Yılbaşı kurumsal hediye', 'in_production', 'measured', {
            format: 'reel', channel: 'instagram', angle: 'Şirketlere toplu sipariş.',
            trace: { stage: 'measured', area: { id: 'a1', title: 'Yılbaşı reel', state: 'done' }, posts: [{ row_id: 'p1', status: 'published', format: 'reel' }], results: [{ row_id: 'p1', window: 'd7', measured_at: '2026-12-15T09:00:00Z', metrics: { reach: 4120 } }] },
          }),
        ],
        counts, total: 2, next_after: 'i1',
      },
      'GET /api/ideas?status=accepted%2Cin_production%2Cparked&limit=30&after=i1': {
        ideas: [idea('i0', 'Kupa boyama', 'parked', 'idea')], counts, total: 2, next_after: null,
      },
      'GET /api/ideas?status=new&limit=30': { ideas: [idea('i2', 'Evcil hayvan figürü', 'new', 'idea')], counts, total: 1, next_after: null },
      'GET /api/flow/modules/ideas/records?view=arrived&limit=20': { module_id: 'ideas', view: 'arrived', records: [record('l1', 'learning', 'results', 'Reel öne çıktı')] },
      'GET /api/flow/modules/ideas/records?view=inbox&limit=20': { module_id: 'ideas', view: 'inbox', records: [] },
      'POST /api/ideas/i2/decide': idea('i2', 'Evcil hayvan figürü', 'accepted', 'idea'),
      'POST /api/ideas': idea('i3', 'Düğün figürü', 'new', 'idea'),
    });
    renderAt('/ideas');
    expect(await screen.findByRole('heading', { level: 1, name: 'Ideas and campaigns' })).toBeInTheDocument();
    expect(await screen.findByText('Yılbaşı kurumsal hediye')).toBeInTheDocument();
    expect(screen.getByRole('list', { name: 'Idea › Production › Post › Result' })).toBeInTheDocument();
    expect(screen.getByText('reach 4120')).toBeInTheDocument();
    // What waits for the person stands first, apart from what is decided.
    const [waits, decided] = screen.getAllByRole('region', { name: /Waits for your decision|Decided/ });
    expect(within(waits).getByText('Evcil hayvan figürü')).toBeInTheDocument();
    expect(within(decided).getByText('Yılbaşı kurumsal hediye')).toBeInTheDocument();
    // The older ones come on demand; how many there are is said from the start.
    expect(within(decided).getByText('Showing 1 of 2')).toBeInTheDocument();
    await userEvent.click(within(decided).getByRole('button', { name: 'Load more' }));
    expect(await within(decided).findByText('Kupa boyama')).toBeInTheDocument();
    expect(await screen.findByText('Reel öne çıktı')).toBeInTheDocument();
    await userEvent.click(within(waits).getByRole('button', { name: 'Accept' }));
    await waitFor(() => expect(calls.find((c) => c.path === '/api/ideas/i2/decide')?.body).toEqual({ status: 'accepted' }));
    await userEvent.type(screen.getByRole('textbox', { name: 'Idea' }), 'Düğün figürü');
    await userEvent.type(screen.getByLabelText('What it says, to whom, from which angle'), 'Gelin damat');
    await userEvent.click(screen.getByRole('button', { name: 'Add the idea' }));
    expect(await screen.findByText('The idea was added.')).toBeInTheDocument();
    expect(calls.find((c) => c.method === 'POST' && c.path === '/api/ideas')?.body).toEqual({ title: 'Düğün figürü', angle: 'Gelin damat' });
  });

  it('an idea whose hook rule holds it says so before its production is started', async () => {
    const counts = { new: 1, accepted: 0, in_production: 0, parked: 0, rejected: 0 };
    mockFetch({
      'GET /api/auth/me': activeMe,
      'GET /api/workspace/modules': registry,
      'GET /api/ideas?status=new&limit=30': { ideas: [{ id: 'i2', title: 'Evcil hayvan figürü', angle: '', status: 'new', created_by: { kind: 'agent' }, revision: 1, created_at: '2026-12-10T09:00:00Z', updated_at: '2026-12-10T09:00:00Z', trace: { stage: 'idea', posts: [], results: [] }, start_blocked: 'hook_score_missing' }], counts, total: 1, next_after: null },
      'GET /api/ideas?status=accepted%2Cin_production%2Cparked&limit=30': { ideas: [], counts, total: 0, next_after: null },
    });
    renderAt('/ideas');
    expect(await screen.findByText(/Its opening has no score yet/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Start production' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Accept' })).toBeEnabled();
  });

  it('several waiting ideas are decided with one answer, and the one that failed stays chosen', async () => {
    const idea = (id: string, title: string, status = 'new') => ({
      id, title, angle: '', status, created_by: { kind: 'system', component: 'planner' }, revision: 1,
      created_at: '2026-12-12T09:00:00Z', updated_at: '2026-12-12T09:00:00Z', trace: { stage: 'idea', posts: [], results: [] },
    });
    const calls = mockFetch({
      'GET /api/auth/me': activeMe,
      'GET /api/workspace/modules': registry,
      'GET /api/ideas?status=new&limit=30': { ideas: [idea('i1', 'Gift box'), idea('i2', 'Pet figurine')], counts: { new: 2, accepted: 1 }, total: 2, next_after: null },
      'GET /api/ideas?status=accepted%2Cin_production%2Cparked&limit=30': { ideas: [idea('i3', 'Already in', 'accepted')], counts: { new: 2, accepted: 1 }, total: 1, next_after: null },
      'POST /api/ideas/i1/decide': idea('i1', 'Gift box', 'rejected'),
      'POST /api/ideas/i2/decide': withStatus(409, { code: 'conflict', message: 'conflict' }),
    });
    renderAt('/ideas');
    const waits = await screen.findByRole('region', { name: 'Waits for your decision' });
    await userEvent.click(within(waits).getByRole('button', { name: 'Select' }));
    await userEvent.click(within(waits).getByRole('checkbox', { name: 'Select all' }));
    await userEvent.click(within(within(waits).getByRole('toolbar')).getByRole('button', { name: 'Reject' }));
    const dialog = await screen.findByRole('dialog');
    await userEvent.type(within(dialog).getByRole('textbox'), 'Too late');
    await userEvent.click(within(dialog).getByRole('button', { name: 'Reject' }));
    await waitFor(() => expect(calls.filter((c) => c.path.endsWith('/decide')).map((c) => [c.path, c.body])).toEqual([
      ['/api/ideas/i1/decide', { status: 'rejected', reason: 'Too late' }],
      ['/api/ideas/i2/decide', { status: 'rejected', reason: 'Too late' }],
    ]));
    await waitFor(() => expect(within(waits).getByRole('checkbox', { name: 'Select Gift box' })).not.toBeChecked());
    expect(within(waits).getByRole('checkbox', { name: 'Select Pet figurine' })).toBeChecked();
    // The keyboard goes back to where the choosing began.
    await userEvent.click(within(waits).getByRole('button', { name: 'Cancel' }));
    expect(within(waits).getByRole('button', { name: 'Select' })).toHaveFocus();
  });

  it('keeps the ideas on screen when the next page cannot be read', async () => {
    const counts = { new: 2, accepted: 0, in_production: 0, parked: 0, rejected: 0 };
    const waiting = idea('i2', 'Evcil hayvan figürü', 'new', 'idea');
    mockFetch({
      'GET /api/auth/me': activeMe,
      'GET /api/workspace/modules': registry,
      'GET /api/ideas?status=new&limit=30': { ideas: [waiting], counts, total: 2, next_after: 'i2' },
      'GET /api/ideas?status=accepted%2Cin_production%2Cparked&limit=30': { ideas: [], counts, total: 0, next_after: null },
      'GET /api/ideas?status=new&limit=30&after=i2': withStatus(500, { code: 'INTERNAL', message: 'down', details: {} }),
    });
    renderAt('/ideas');
    expect(await screen.findByText('Evcil hayvan figürü')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Load more' }));
    expect(await screen.findByText('The rest could not be loaded.')).toBeInTheDocument();
    expect(screen.getByText('Evcil hayvan figürü')).toBeInTheDocument();
  });

  it('Past results says what rose and what fell, with the chance before and after', async () => {
    mockFetch({
      'GET /api/auth/me': activeMe,
      'GET /api/workspace/modules': registry,
      'GET /api/flow/modules/results/records?view=produced&limit=50': { module_id: 'results', view: 'produced', records: [record('r1', 'learning', 'results', 'Instagram · reel rose', { weight_before: 0.2, weight_after: 0.3, metrics: { reach: 4120 } }), record('r2', 'learning', 'results', 'TikTok · video geriledi', { weight_before: 0.3, weight_after: 0.25 })] },
      'GET /api/flow/modules/results/records?view=arrived&limit=20': { module_id: 'results', view: 'arrived', records: [] },
    });
    renderAt('/results');
    expect(await screen.findByText('Instagram · reel rose')).toBeInTheDocument();
    expect(screen.getByText('1 rose')).toBeInTheDocument();
    expect(screen.getByText('1 fell')).toBeInTheDocument();
    expect(screen.getByText(/20% →/)).toBeInTheDocument();
    expect(screen.getByText('4120')).toBeInTheDocument();
  });
});

describe('the home canvas', () => {
  const node = (id: string, name: string, consumes: string[], produces: string[]) => ({
    id, name, description: '', builtin: true, installed: true, required: false, consumes, produces, agents: 0, ready: true, work: 0, inputs: [],
  });
  const graph: GraphOut = {
    kinds: [],
    nodes: [node('social', 'Calendar', ['content_package'], ['post']), node('ads', 'Ad', ['post'], ['lead'])],
    edges: [{ from: 'social', to: 'ads', kind: 'post', native: true, waiting: 0, moved: 4, feedback: false, approval: true }],
    loose: [],
    cuts: [],
  };
  it('is the home page, and a link comes off the map', async () => {
    const calls = mockFetch({
      'GET /api/auth/me': activeMe,
      'GET /api/workspace/modules': legacyModules,
      'GET /api/flow': graph,
      'POST /api/flow/wires': { ...graph, edges: [], cuts: [{ from: 'social', to: 'ads' }] },
    });
    renderAt('/');
    const map = await screen.findByRole('group', { name: 'Module map' });
    await userEvent.click(within(map).getByRole('button', { name: 'Calendar → Ad' }));
    await userEvent.click(await screen.findByRole('button', { name: /Take the link off/ }));
    await waitFor(() => expect(calls.find((c) => c.path === '/api/flow/wires')?.body).toEqual({ from: 'social', to: 'ads', connected: false }));
  });

  it('lists the links taken off and puts one back', async () => {
    const calls = mockFetch({
      'GET /api/auth/me': activeMe,
      'GET /api/workspace/modules': legacyModules,
      'GET /api/flow': { ...graph, edges: [], cuts: [{ from: 'social', to: 'ads' }] },
      'POST /api/flow/wires': graph,
    });
    renderAt('/');
    await screen.findByRole('group', { name: 'Module map' });
    await userEvent.click(screen.getByRole('button', { name: /^Status/ }));
    expect(await screen.findByText('Calendar → Ad')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: /Put back/ }));
    await waitFor(() => expect(calls.find((c) => c.path === '/api/flow/wires')?.body).toEqual({ from: 'social', to: 'ads', connected: true }));
  });
  it('links any two modules from the bar, and asks what the link carries when the feeder makes several kinds', async () => {
    const g2: GraphOut = { ...graph, nodes: [...graph.nodes, node('daily', 'Log', [], ['brief'])] };
    const calls = mockFetch({
      'GET /api/auth/me': activeMe,
      'GET /api/workspace/modules': legacyModules,
      'GET /api/flow': g2,
      'POST /api/flow/wires': g2,
    });
    renderAt('/');
    const map = await screen.findByRole('group', { name: 'Module map' });
    await userEvent.click(screen.getByRole('button', { name: 'Connect' }));
    expect(screen.getByRole('status')).toHaveTextContent('Tap the module that feeds, then the module it should feed.');
    await userEvent.click(within(map).getByRole('button', { name: 'Log' }));
    expect(screen.getByRole('status')).toHaveTextContent('Log picked.');
    await userEvent.click(within(map).getByRole('button', { name: 'Calendar' }));
    await waitFor(() => expect(calls.find((c) => c.path === '/api/flow/wires')?.body).toEqual({ from: 'daily', to: 'social', connected: true }));
    await waitFor(() => expect(screen.queryByRole('status')).not.toBeInTheDocument());
  });

  it('offers the kinds when the server needs one named', async () => {
    mockFetch({
      'GET /api/auth/me': activeMe,
      'GET /api/workspace/modules': legacyModules,
      'GET /api/flow': graph,
      'POST /api/flow/wires': withStatus(422, { code: 'VALIDATION', message: 'name the kind the link carries', details: { field: 'wire', reason: 'kind_needed' } }),
    });
    renderAt('/');
    const map = await screen.findByRole('group', { name: 'Module map' });
    await userEvent.click(screen.getByRole('button', { name: 'Connect' }));
    await userEvent.click(within(map).getByRole('button', { name: 'Ad' }));
    await userEvent.click(within(map).getByRole('button', { name: 'Calendar' }));
    expect(await screen.findByText('Ad → Calendar: what should this link carry?')).toBeInTheDocument();
  });

  it('draws the connected accounts as sources, and connects what a module still needs right on the map', async () => {
    mockFetch({
      'GET /api/auth/me': activeMe,
      'GET /api/workspace/modules': legacyModules,
      'GET /api/flow': {
        ...graph,
        sources: [{ capability_id: 'c1', name: 'Figurunica reklam', kind_key: 'meta_ads', group: 'ads', status: 'verified', feeds: ['ads'] }],
        wants: [{ module: 'social', requirement: 'instagram|facebook_page', kinds: ['instagram', 'facebook_page'] }],
      },
      'GET /api/capabilities/c1': { ...capabilities[2], capability: { ...capabilities[2].capability, id: 'c1', name: 'Figurunica reklam', kind_key: 'meta_ads', reach: 'connector' } },
      'GET /api/capabilities': [],
    });
    renderAt('/');
    const map = await screen.findByRole('group', { name: 'Module map' });
    await userEvent.click(within(map).getByRole('button', { name: /^Figurunica reklam/ }));
    expect(await screen.findByRole('heading', { level: 2, name: 'Figurunica reklam' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { level: 3, name: 'Modules it feeds' }).nextElementSibling).toHaveTextContent('Ad');
    await userEvent.click(within(map).getByRole('button', { name: 'Calendar needs a connection' }));
    expect(await screen.findByRole('heading', { level: 2, name: 'Calendar needs a connection' })).toBeInTheDocument();
    expect(screen.getAllByRole('button', { name: /Instagram|Facebook/ }).length).toBeGreaterThanOrEqual(2);
  });

  it('adds a source Jeeta reaches and attaches it to a module', async () => {
    const calls = mockFetch({
      'GET /api/auth/me': activeMe,
      'GET /api/workspace/modules': legacyModules,
      'GET /api/flow': graph,
      'POST /api/connectors/credentials': { capability: { id: 'c9', kind_key: 'tool_mcp', name: 'Sipariş veritabanı' }, effective_status: 'verified' },
      'PATCH /api/capabilities/c9': { capability: { id: 'c9' }, verification_reset: false },
      'POST /api/flow/wires': graph,
    });
    renderAt('/');
    await screen.findByRole('group', { name: 'Module map' });
    await userEvent.click(screen.getByRole('button', { name: 'Add' }));
    await userEvent.click(screen.getByRole('menuitem', { name: /^Account or agent/ }));
    await userEvent.click(await screen.findByRole('button', { name: /^Your own source/ }));
    await userEvent.type(screen.getByLabelText('Name', { selector: 'input' }), 'Sipariş veritabanı');
    await userEvent.type(screen.getByLabelText('What it is for, how to use it'), 'Siparişleri okur.');
    await userEvent.type(screen.getByLabelText('Address (MCP, if any)'), 'https://db.example.com/mcp');
    await userEvent.type(screen.getByLabelText('Access key'), 'secret');
    await userEvent.selectOptions(screen.getByLabelText('Attached to'), 'ads');
    const form = screen.getByLabelText('Name', { selector: 'input' }).closest('form') as HTMLElement;
    await userEvent.click(within(form).getByRole('button', { name: 'Add' }));
    await waitFor(() => expect(calls.find((c) => c.path === '/api/flow/wires')?.body).toEqual({ from: 'src:c9', to: 'ads', connected: true }));
    expect(calls.find((c) => c.path === '/api/connectors/credentials')?.body).toEqual({
      kind_key: 'tool_mcp', name: 'Sipariş veritabanı', credential: { kind: 'mcp_bearer', endpoint: 'https://db.example.com/mcp', token: 'secret' },
    });
    expect(calls.find((c) => c.path === '/api/capabilities/c9')?.body).toEqual({ description: 'Siparişleri okur.' });
  });

  it('adds a source the agent holds itself, with no address', async () => {
    const calls = mockFetch({
      'GET /api/auth/me': activeMe,
      'GET /api/workspace/modules': legacyModules,
      'GET /api/flow': graph,
      'POST /api/capabilities': { capability: { id: 'c8', kind_key: 'other', name: 'Şehir rehberi' }, effective_status: 'declared' },
      'POST /api/flow/wires': graph,
    });
    renderAt('/');
    await screen.findByRole('group', { name: 'Module map' });
    await userEvent.click(screen.getByRole('button', { name: 'Add' }));
    await userEvent.click(screen.getByRole('menuitem', { name: /^Account or agent/ }));
    await userEvent.click(await screen.findByRole('button', { name: /^Your own source/ }));
    await userEvent.type(screen.getByLabelText('Name', { selector: 'input' }), 'Şehir rehberi');
    expect(screen.queryByLabelText('Access key')).toBeNull();
    await userEvent.selectOptions(screen.getByLabelText('Attached to'), 'ads');
    const form = screen.getByLabelText('Name', { selector: 'input' }).closest('form') as HTMLElement;
    await userEvent.click(within(form).getByRole('button', { name: 'Add' }));
    await waitFor(() => expect(calls.find((c) => c.path === '/api/flow/wires')?.body).toEqual({ from: 'src:c8', to: 'ads', connected: true }));
    expect(calls.find((c) => c.method === 'POST' && c.path === '/api/capabilities')?.body).toEqual({ kind_key: 'other', key_detail: 'sehir-rehberi', name: 'Şehir rehberi', description: '' });
  });
});
