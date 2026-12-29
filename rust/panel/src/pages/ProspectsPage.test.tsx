import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import { mockFetch, renderAt, withStatus } from '@/test/render';
import { LOADED, agentsList, leadsMe, playbook, prospect, prospectId, prospectOut, row, task, taskId, team } from '@/test/leads';
import { approvedVersion, sections } from '@/test/fixtures';
import { segmentOptions } from './ProspectsPage';

function answers(extra: Record<string, unknown> = {}) {
  return {
    'GET /api/auth/me': leadsMe,
    'GET /api/agents': agentsList,
    'GET /api/team': team,
    'GET /api/research/tasks': { items: [{ task: task(1), remaining_today: 8, found: 0, qualified: 0, found_today: 0, last_found_at: null }], next: null },
    'GET /api/strategy': { approved: { ...approvedVersion, sections: { ...sections, audience: [{ key: 'kafeler', name: 'Kafeler', description: '' }] } }, draft: null, gaps: [] },
    'GET /api/prospects': { items: [row(1), row(2), row(3, { status: 'new', latest_score: null, bucket: null })], next: null, next_offset: 50 },
    ...extra,
  };
}

/** The list's page reads (not the counts' reads, which ask `counts=true`). */
const listCalls = (calls: { path: string; method: string; search: string }[]) =>
  calls
    .filter((c) => c.method === 'GET' && c.path === '/api/prospects')
    .map((c) => new URLSearchParams(c.search))
    .filter((q) => q.get('counts') !== 'true');

/** The counts' reads: the filters chosen, one row each, `counts=true`. */
const countCalls = (calls: { path: string; method: string; search: string }[]) =>
  calls
    .filter((c) => c.method === 'GET' && c.path === '/api/prospects')
    .map((c) => new URLSearchParams(c.search))
    .filter((q) => q.get('counts') === 'true');

/** How full each class is, as `prospects.list` answers it with `counts`. */
const COUNTS = {
  total: 3,
  status: [
    { key: 'qualified', count: 2 },
    { key: 'new', count: 1 },
  ],
  segment_key: [{ key: 'kafeler', count: 3 }],
  icp_key: [
    { key: 'kafeler_izmir', count: 2 },
    { key: null, count: 1 },
  ],
  bucket: [
    { key: '50-74', count: 2 },
    { key: null, count: 1 },
  ],
  city: [
    { key: 'İzmir', count: 2 },
    { key: 'Manisa', count: 1 },
  ],
  sector: [{ key: 'cafe', count: 3 }],
  research_task_id: [
    { key: taskId(1), count: 2 },
    { key: taskId(2), count: 1 },
  ],
};

const strip = () => within(screen.getByRole('group', { name: 'Filter and sort' }));
/** Opens one field's menu; `name` is the field's, whatever is chosen of it. */
const openField = async (user: ReturnType<typeof userEvent.setup>, name: string) => {
  await user.click(strip().getByRole('button', { name: new RegExp(`^${name}(:|,|$)`) }));
  return within(await screen.findByRole('dialog', { name }));
};
/** The menus stay open while values are chosen; Escape shuts the one that is. */
const pick = async (user: ReturnType<typeof userEvent.setup>, name: string, ...values: RegExp[]) => {
  const menu = await openField(user, name);
  for (const value of values) await user.click(await menu.findByRole('checkbox', { name: value }));
  await user.keyboard('{Escape}');
};

describe('segmentOptions', () => {
  it('lists_the_workspaces_own_segments_by_name', () => {
    const icp = [{ segment_key: 'toplu' }, { segment_key: 'atolye' }, { segment_key: 'toplu' }];
    const audience = [
      { key: 'atolye', name: 'Atölye ortakları' },
      { key: 'toplu', name: 'Bulk order' },
      { key: 'kisiye_ozel', name: 'Personalised' },
    ];
    // ICP order, each segment once; a segment without an ICP entry is not offered.
    expect(segmentOptions(icp, audience)).toEqual([
      { key: 'toplu', name: 'Bulk order' },
      { key: 'atolye', name: 'Atölye ortakları' },
    ]);
    // A segment a listed prospect or the filter carries stays selectable; without
    // the strategy the key stands in for the name.
    expect(segmentOptions([], [], ['bayi', null, 'bayi', 'eski'])).toEqual([
      { key: 'bayi', name: 'bayi' },
      { key: 'eski', name: 'eski' },
    ]);
  });
});

describe('ProspectsPage', () => {
  it('filters_and_paging', async () => {
    const user = userEvent.setup();
    const calls = mockFetch(answers());
    const { router } = renderAt('/prospects');
    expect(await screen.findByRole('link', { name: 'Örnek Kafe 1' }, LOADED)).toHaveAttribute('href', `/prospects/${prospectId(1)}`);

    // Every class is a field of its own, any number of its values at once.
    await pick(user, 'Status', /^Qualified/, /^New/);
    await pick(user, 'Score', /^75-100/);
    // A task is named as the tasks page names it (its audience, never its key), with its day.
    await pick(user, 'Task', /^Kafeler · /);
    // The audience is chosen from the workspace's own segments, the purpose from its ICP entries.
    await pick(user, 'Audience', /^Kafeler/);
    await pick(user, 'Purpose', /^Kafeler izmir/);
    await waitFor(() => {
      const q = listCalls(calls).at(-1)!;
      expect(q.get('status')).toBe('qualified|new');
      expect(q.get('bucket')).toBe('75-100');
      expect(q.get('research_task_id')).toBe(task(1).id);
      expect(q.get('segment_key')).toBe('kafeler');
      expect(q.get('icp_key')).toBe('kafeler_izmir');
      expect(q.get('limit')).toBe('50');
      expect(q.get('offset')).toBe('0');
    });
    expect(strip().getByRole('button', { name: /^Status: Qualified \+1/ })).toBeInTheDocument();
    // The counts are read under the same filters, one row at a time.
    await waitFor(() => {
      const q = countCalls(calls).at(-1)!;
      expect(q.get('icp_key')).toBe('kafeler_izmir');
      expect(q.get('status')).toBe('qualified|new');
      expect(q.get('limit')).toBe('1');
    });

    // The next page keeps the filters, and is where a reload would be.
    expect(screen.getByRole('button', { name: en.leads.prospects.previous })).toBeDisabled();
    await user.click(screen.getByRole('button', { name: en.leads.prospects.next }));
    await waitFor(() => expect(listCalls(calls).at(-1)!.get('offset')).toBe('50'));
    expect(listCalls(calls).at(-1)!.get('status')).toBe('qualified|new');
    expect(new URLSearchParams(router.state.location.search).get('page')).toBe('2');
    await user.click(screen.getByRole('button', { name: en.leads.prospects.previous }));
    await waitFor(() => expect(new URLSearchParams(router.state.location.search).get('page')).toBeNull());
    // A changed filter starts from the first page again.
    await user.click(screen.getByRole('button', { name: en.leads.prospects.next }));
    await waitFor(() => expect(listCalls(calls).at(-1)!.get('offset')).toBe('50'));
    await user.click(strip().getByRole('button', { name: 'Remove the filter Status' }));
    await waitFor(() => {
      const q = listCalls(calls).at(-1)!;
      expect(q.get('status')).toBeNull();
      expect(q.get('offset')).toBe('0');
    });
    // Many steps, each a render of the list: more time than one interaction needs.
  }, 30_000);

  it('orders the list by any field, either way', async () => {
    const user = userEvent.setup();
    const calls = mockFetch(answers());
    renderAt('/prospects');
    await screen.findByRole('link', { name: 'Örnek Kafe 1' }, LOADED);
    const order = () => [listCalls(calls).at(-1)!.get('sort'), listCalls(calls).at(-1)!.get('order')];
    expect(order()).toEqual(['created', 'desc']);
    await user.click((await openField(user, 'Score')).getByRole('button', { name: 'Highest first' }));
    await waitFor(() => expect(order()).toEqual(['score', 'desc']));
    // The field in force says so on its button, the others do not.
    expect(strip().getByRole('button', { name: /^Score\s*, Highest first$/ })).toBeInTheDocument();
    expect(strip().getByRole('button', { name: 'Recorded' })).toBeInTheDocument();
    await user.click((await openField(user, 'City')).getByRole('button', { name: 'Z to A' }));
    await waitFor(() => expect(order()).toEqual(['city', 'desc']));
    // Only how recent and how ordered, one time at a time.
    const recent = await openField(user, 'Recorded');
    await user.click(recent.getByRole('checkbox', { name: 'Today' }));
    await user.click(recent.getByRole('checkbox', { name: 'Last 7 days' }));
    expect(recent.getByRole('checkbox', { name: 'Today' })).not.toBeChecked();
    await waitFor(() => {
      const now = new Date();
      expect(listCalls(calls).at(-1)!.get('created_from')).toBe(new Date(now.getFullYear(), now.getMonth(), now.getDate() - 6).toISOString());
    });
    expect(order()).toEqual(['city', 'desc']);
  }, 15_000);

  it('goes to the last page when the address names one past it', async () => {
    const calls = mockFetch(answers({ 'GET /api/prospects': { items: [row(1), row(2), row(3)], next: null, counts: COUNTS } }));
    const { router } = renderAt('/prospects?page=9&sort=score&order=desc');
    await screen.findByRole('link', { name: 'Örnek Kafe 1' }, LOADED);
    await waitFor(() => expect(router.state.location.search).toBe('?sort=score&order=desc'));
    await waitFor(() => expect(listCalls(calls).at(-1)!.get('offset')).toBe('0'));
  });

  it('switches_to_the_research_tasks_from_its_own_header', async () => {
    mockFetch(answers());
    renderAt('/prospects');
    const nav = within(await screen.findByRole('navigation', { name: 'Prospects sections' }, LOADED));
    expect(nav.getByRole('link', { name: 'Prospects' })).toHaveAttribute('aria-current', 'page');
    expect(nav.getByRole('link', { name: 'Research tasks' })).toHaveAttribute('href', '/prospects/tasks');
    expect(nav.getByRole('link', { name: 'Research tasks' })).not.toHaveAttribute('aria-current');
  });

  it('keeps a task filter visible when opened from a research task', async () => {
    const calls = mockFetch(answers());
    renderAt(`/prospects?task=${task(1).id}`);
    expect(await screen.findByRole('button', { name: /^Task: / }, LOADED)).toBeInTheDocument();
    await waitFor(() => expect(listCalls(calls).at(-1)!.get('research_task_id')).toBe(task(1).id));
  });

  it('clears filters when no prospects match', async () => {
    const user = userEvent.setup();
    const calls = mockFetch(answers({ 'GET /api/prospects': { items: [], next: null } }));
    renderAt('/prospects');
    await screen.findByText(en.leads.prospects.empty, {}, LOADED);
    await pick(user, 'Status', /^Qualified/);
    await pick(user, 'Score', /^75-100/);
    const title = await screen.findByText(en.leads.filteredEmpty.title);
    const empty = title.parentElement!.parentElement!;
    expect(within(empty).queryByRole('link', { name: en.leads.prospects.tasksLink })).not.toBeInTheDocument();
    await waitFor(() => expect(listCalls(calls).at(-1)!.get('bucket')).toBe('75-100'));
    await user.click(within(empty).getByRole('button', { name: en.leads.filteredEmpty.clear }));
    expect(strip().queryByRole('button', { name: /Remove filtresini$/ })).not.toBeInTheDocument();
    await waitFor(() => {
      expect(listCalls(calls).at(-1)!.get('status')).toBeNull();
      expect(listCalls(calls).at(-1)!.get('bucket')).toBeNull();
    });
    expect(await screen.findByText(en.leads.prospects.empty)).toBeInTheDocument();
  });

  it('counts every class under the other filters, and a choice keeps the others', async () => {
    const user = userEvent.setup();
    const calls = mockFetch(
      answers({
        'GET /api/prospects': { items: [row(1), row(2), row(3, { status: 'new', icp_key: null, latest_score: null, bucket: null })], next: null, counts: COUNTS },
        'GET /api/research/tasks': {
          items: [
            { task: task(1), remaining_today: 8, found: 2, qualified: 2, found_today: 0, last_found_at: null },
            {
              task: task(2, { kind: { type: 'ad_hoc', target_count: 10 }, status: 'done', closed_at: '2026-11-02T08:00:00Z', created_at: '2026-11-02T08:00:00Z' }),
              remaining_today: 0,
              found: 1,
              qualified: 0,
              found_today: 0,
              last_found_at: null,
            },
          ],
          next: null,
        },
      }),
    );
    renderAt('/prospects');
    await screen.findByRole('link', { name: 'Örnek Kafe 1' }, LOADED);
    expect(await screen.findByRole('heading', { name: '3 prospects' })).toBeInTheDocument();
    // Each value with its count; one no prospect holds is not offered, "without one" stands last.
    const values = (menu: { getAllByRole: (role: string) => HTMLElement[] }) => menu.getAllByRole('checkbox').map((o) => o.closest('label')!.textContent);
    expect(values(await openField(user, 'Status'))).toEqual(['New1', 'Qualified2']);
    await user.keyboard('{Escape}');
    expect(values(await openField(user, 'Purpose'))).toEqual(['Kafeler izmir2', 'Not given1']);
    await user.keyboard('{Escape}');
    expect(values(await openField(user, 'Score'))).toEqual(['50-742', 'Unscored1']);
    await user.keyboard('{Escape}');
    // A closed task with prospects is still a choice.
    await (await openField(user, 'Task')).findByRole('checkbox', { name: /^cafe · .*1$/ });
    await user.keyboard('{Escape}');
    await pick(user, 'City', /^Manisa/);
    expect(strip().getByRole('button', { name: 'City: Manisa' })).toBeInTheDocument();
    // A row says whom it belongs to: its audience by name.
    const rows = within(screen.getByRole('list', { name: 'Prospects' })).getAllByTestId('prospect-row');
    expect(rows[0]).toHaveTextContent('Kafeler');
    expect(rows[0]).not.toHaveTextContent('Kafeler izmir');
    expect(rows[0]).toHaveTextContent('Qualified');
    expect(rows[2]).toHaveTextContent('New');
    // A city chosen narrows the list and the other counts, and "Tümünü temizle" lets every field go.
    await pick(user, 'Status', /^Qualified/);
    await waitFor(() => {
      expect(listCalls(calls).at(-1)!.get('city')).toBe('Manisa');
      expect(countCalls(calls).at(-1)!.get('city')).toBe('Manisa');
    });
    await user.click(screen.getByRole('button', { name: 'Clear all' }));
    await waitFor(() => {
      const q = listCalls(calls).at(-1)!;
      expect(q.get('city')).toBeNull();
      expect(q.get('status')).toBeNull();
    });
    expect(screen.queryByRole('button', { name: 'Clear all' })).not.toBeInTheDocument();
  });

  it('searches by name once typing rests, from the first page, and lets it go', async () => {
    const user = userEvent.setup();
    const calls = mockFetch(answers());
    renderAt('/prospects');
    await screen.findByRole('link', { name: 'Örnek Kafe 1' }, LOADED);
    await user.click(screen.getByRole('button', { name: en.leads.prospects.next }));
    const before = listCalls(calls).length;
    await user.type(screen.getByRole('searchbox', { name: 'Search prospects' }), 'Kafe 2');
    await waitFor(() => expect(listCalls(calls).at(-1)!.get('q')).toBe('Kafe 2'));
    expect(listCalls(calls).at(-1)!.get('offset')).toBe('0');
    // One read for the whole word, not one a letter.
    expect(listCalls(calls).length - before).toBeLessThanOrEqual(2);
    await waitFor(() => expect(countCalls(calls).at(-1)!.get('q')).toBe('Kafe 2'));
    await user.click(screen.getByRole('button', { name: 'Clear the search' }));
    await waitFor(() => expect(listCalls(calls).at(-1)!.get('q')).toBeNull());
  });

  it('sums this month’s funnel from the pool’s report', async () => {
    const group = { scored: 0, contacted: 0, meetings: 0, quoted: 0 };
    mockFetch(
      answers({
        'GET /api/prospects/report': {
          from: '2026-11-01T00:00:00Z',
          to: '2026-12-01T00:00:00Z',
          truncated: false,
          groups: [
            { ...group, key: 'manual', created: 1, qualified: 0, promoted: 0, replied: 0, won: 0 },
            { ...group, key: 'research_task', created: 10, qualified: 6, promoted: 2, replied: 1, won: 0 },
          ],
        },
      }),
    );
    renderAt('/prospects');
    const funnel = await screen.findByLabelText('This month’s funnel', {}, LOADED);
    expect(funnel).toHaveTextContent('11 found');
    expect(funnel).toHaveTextContent('6 qualified');
    expect(funnel).toHaveTextContent('2 in contact');
    expect(funnel).toHaveTextContent('1 replied');
    expect(funnel).toHaveTextContent('0 won');
  });

  it('opens a prospect beside the list and keeps the list and its filter', async () => {
    const user = userEvent.setup();
    const calls = mockFetch(answers({ [`GET /api/prospects/${prospectId(1)}`]: prospectOut(1) }));
    const { router } = renderAt('/prospects');
    await screen.findByRole('link', { name: 'Örnek Kafe 1' }, LOADED);
    await pick(user, 'Status', /^Qualified/);
    await user.click(await screen.findByRole('link', { name: 'Örnek Kafe 1' }));
    await waitFor(() => expect(router.state.location.pathname).toBe(`/prospects/${prospectId(1)}`));
    expect(await screen.findByRole('heading', { name: 'Örnek Kafe 1', level: 2 }, LOADED)).toBeInTheDocument();
    // The list is still there, the chosen row marked, and the filter was not reset by opening it.
    const rows = within(screen.getByRole('list', { name: 'Prospects' }));
    expect(rows.getByRole('link', { name: 'Örnek Kafe 1' })).toHaveAttribute('aria-current', 'page');
    expect(rows.getByRole('link', { name: 'Örnek Kafe 2' })).not.toHaveAttribute('aria-current');
    expect(strip().getByRole('button', { name: 'Status: Qualified' })).toBeInTheDocument();
    expect(listCalls(calls).at(-1)!.get('status')).toBe('qualified');
    // Closing it goes back to that same list.
    await user.click(screen.getByRole('link', { name: 'Back to the list' }));
    await waitFor(() => expect(router.state.location.pathname + router.state.location.search).toBe('/prospects?status=qualified'));
  });

  it('there is no "promote to inbox" action in the pool any more', async () => {
    mockFetch(answers());
    renderAt('/prospects');
    await screen.findByRole('link', { name: 'Örnek Kafe 1' }, LOADED);
    const user = userEvent.setup();
    // The boxes come with "Seç", so the list is plain until someone selects.
    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Select' }));
    await user.click(screen.getByRole('checkbox', { name: 'Select Örnek Kafe 1' }));
    const bar = within(screen.getByRole('toolbar', { name: en.leads.bulk.label }));
    expect(bar.getByRole('button', { name: en.leads.bulk.reject })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /aktar/i })).not.toBeInTheDocument();
  });

  it('bulk_reject_shows_per_item_outcomes', async () => {
    const user = userEvent.setup();
    const calls = mockFetch(
      answers({
        [`POST /api/prospects/${prospectId(1)}/decision`]: { prospect: {}, flags: [] },
        [`POST /api/prospects/${prospectId(2)}/decision`]: withStatus(409, {
          code: 'CONFLICT',
          message: 'stale',
          details: { reason: 'stale_revision' },
        }),
      }),
    );
    renderAt('/prospects');
    await user.click(await screen.findByRole('button', { name: 'Select' }, LOADED));
    await user.click(screen.getByRole('checkbox', { name: 'Select Örnek Kafe 1' }));
    await user.click(screen.getByRole('checkbox', { name: 'Select Örnek Kafe 2' }));
    const bar = screen.getByRole('toolbar', { name: en.leads.bulk.label });
    await user.click(within(bar).getByRole('button', { name: en.leads.bulk.reject }));
    const dialog = await screen.findByRole('dialog');
    const submit = within(dialog).getByRole('button', { name: en.leads.reject.submit });
    expect(submit).toBeDisabled();
    await user.selectOptions(within(dialog).getByRole('combobox', { name: en.leads.reject.reason }), 'not_icp');
    await user.click(submit);
    await waitFor(() =>
      expect(calls.find((c) => c.path === `/api/prospects/${prospectId(1)}/decision`)?.body).toEqual({
        decision: 'reject',
        reason: 'not_icp',
        expected_revision: 3,
      }),
    );
    // One refusal never stops the rest: each prospect gets its own line.
    const results = await screen.findByRole('list', { name: en.leads.bulk.results });
    const items = within(results).getAllByRole('listitem');
    expect(items).toHaveLength(2);
    expect(items[0]).toHaveTextContent('Örnek Kafe 1');
    expect(items[0]).toHaveAttribute('data-ok', 'true');
    expect(items[1]).toHaveTextContent('Örnek Kafe 2');
    expect(items[1]).toHaveAttribute('data-ok', 'false');
  });

  it('a person adds a prospect by hand, under their own source note', async () => {
    const user = userEvent.setup();
    const added = { business_name: 'Örnek Atölye', status: 'new' as const };
    const calls = mockFetch(
      answers({
        'GET /api/prospects/playbook': { ...playbook, workspace: { ...playbook.workspace, icp: [{ key: 'atolye_mekan', segment_key: 'atolye' }] } },
        'POST /api/prospects': { prospect: prospect(9, added), flags: [] },
        [`GET /api/prospects/${prospectId(9)}`]: prospectOut(9, added),
      }),
    );
    const { router } = renderAt('/prospects');
    await user.click(await screen.findByRole('button', { name: 'Add prospect' }, LOADED));
    const form = within(screen.getByRole('form', { name: 'New prospect' }));
    // Nothing is sent while the name is missing.
    await user.click(form.getByRole('button', { name: 'Add prospect' }));
    expect(form.getByText('This field is required.')).toBeInTheDocument();
    expect(calls.some((c) => c.method === 'POST')).toBe(false);

    await user.type(form.getByRole('textbox', { name: /Business name/ }), 'Örnek Atölye');
    // The audiences and the purposes offered are the workspace's own.
    await user.selectOptions(form.getByRole('combobox', { name: 'Audience' }), 'atolye');
    await user.selectOptions(form.getByRole('combobox', { name: 'Purpose' }), 'atolye_mekan');
    await user.type(form.getByRole('textbox', { name: en.leads.fields.phone }), '0532 000 00 00');
    await user.click(form.getByRole('button', { name: 'Add prospect' }));
    // The new prospect opens beside the list.
    await waitFor(() => expect(router.state.location.pathname).toBe(`/prospects/${prospectId(9)}`));
    const body = calls.find((c) => c.method === 'POST' && c.path === '/api/prospects')!.body as Record<string, unknown>;
    const manual = { kind: 'manual', note: 'Entered by hand' };
    expect(body).toMatchObject({
      business_name: 'Örnek Atölye',
      entity_kind: 'unknown_business',
      segment_key: 'atolye',
      icp_key: 'atolye_mekan',
      discovered_at: [manual],
      phone: { value: '0532 000 00 00', sources: [manual] },
    });
    expect(body).not.toHaveProperty('email');
    expect(typeof body.request_key).toBe('string');
  });

  it('a duplicate is refused with the way to the record that holds the contact', async () => {
    const user = userEvent.setup();
    mockFetch(
      answers({
        'POST /api/prospects': withStatus(409, {
          code: 'CONFLICT',
          message: 'another prospect holds this contact',
          details: { reason: 'duplicate', prospect_id: prospectId(2) },
        }),
      }),
    );
    renderAt('/prospects');
    await user.click(await screen.findByRole('button', { name: 'Add prospect' }, LOADED));
    const form = within(screen.getByRole('form', { name: 'New prospect' }));
    await user.type(form.getByRole('textbox', { name: /Business name/ }), 'Örnek Kafe 2');
    await user.click(form.getByRole('button', { name: 'Add prospect' }));
    expect(await form.findByText(en.leads.errors.duplicate)).toBeInTheDocument();
    expect(form.getByRole('link', { name: 'Open the existing record' })).toHaveAttribute('href', `/prospects/${prospectId(2)}`);
  });
});
