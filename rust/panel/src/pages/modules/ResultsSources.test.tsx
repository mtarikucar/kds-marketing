import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { CompareOut, GoalOut } from '@/api/results';
import { me } from '@/test/fixtures';
import { LOADED } from '@/test/leads';
import { resultsRoutes } from '@/test/modules';
import { mockFetch, renderAt, type FetchCall } from '@/test/render';

// Past results as a person reads them: every source side by side by what it brought, the one
// ahead marked only when it has enough results, and the goal one tap away.

const active = {
  ...me,
  memberships: [{ ...me.memberships[0], workspace_status: 'active' as const, permissions: [...me.memberships[0].permissions, 'flow.work'] }],
};
const goal: GoalOut = { goal: 'sales', min_sample: 3, window_days: 30, set: true, goals: ['revenue', 'sales', 'leads', 'conversations'] };
const source = (id: string, spent: number, sales: number, enough: boolean) => ({
  source: `ad:${id}`, kind: 'ad' as const, label: `Ad ${id}`, measured_by: ['ads'], spent_minor: spent, results: 10,
  sales, revenue_minor: sales * 300_000, currency: 'TRY', sample: sales, enough, value: sales, value_per_100_spent: (sales * 100) / spent,
});
const compare: CompareOut = {
  goal: 'sales', min_sample: 3, window_days: 30, since: '2026-11-19T00:00:00Z',
  sources: [source('A', 10_000, 5, true), source('B', 10_000, 3, true), source('C', 5_000, 1, false)],
  formats: [], accounts: [],
  totals: { spent_minor: 25_000, results: 30, sales: 10, revenue_minor: 3_000_000, untraced_sales: 1 },
  leader: 'ad:A', records: 12,
};

describe('Results sources', () => {
  it('marks_the_leader_and_changes_the_goal_in_one_tap', async () => {
    const calls: FetchCall[] = mockFetch({
      'GET /api/auth/me': active,
      ...resultsRoutes,
      'GET /api/results/goal': goal,
      'GET /api/results/compare': compare,
      'PUT /api/results/goal': { ...goal, goal: 'revenue' },
    });
    renderAt('/results');
    const region = await screen.findByRole('region', { name: 'Sources' }, LOADED);
    const rows = await within(region).findAllByRole('row');
    expect(within(rows[1]).getByLabelText('Ahead')).toBeTruthy();
    expect(within(rows[3]).getByText('1/3')).toBeTruthy();
    await userEvent.click(within(region).getByRole('radio', { name: 'Revenue' }));
    await waitFor(() => expect(calls.some((c) => c.method === 'PUT' && c.path === '/api/results/goal')).toBe(true));
  });

  it('shows_posts_by_what_they_reached_with_their_own_words', async () => {
    const post = (id: string, label: string, reach: number) => ({
      source: `post:${id}`, kind: 'post' as const, label, measured_by: ['social'], reach, engagements: 8, comments: 1,
      url: `https://example.com/${id}`, published_at: '2026-12-02T09:00:00Z', sales: 0, revenue_minor: 0, sample: 0, enough: false, value: 0,
    });
    mockFetch({
      'GET /api/auth/me': active,
      ...resultsRoutes,
      'GET /api/results/goal': goal,
      'GET /api/results/compare': { ...compare, leader: null, sources: [post('a', 'O figür kimin olsun?', 150), post('b', 'Yeni gelenler', 57)] },
    });
    renderAt('/results');
    const region = await screen.findByRole('region', { name: 'Sources' }, LOADED);
    const link = await within(region).findByRole('link', { name: 'O figür kimin olsun?' });
    expect(link.getAttribute('href')).toBe('https://example.com/a');
    expect(within(region).getByText('150')).toBeTruthy();
    expect(within(region).getByRole('columnheader', { name: 'Reach' })).toBeTruthy();
    expect(within(region).queryByRole('columnheader', { name: 'Spend' })).toBeNull();
  });

  it('draws_twenty_five_sources_at_a_time', async () => {
    mockFetch({
      'GET /api/auth/me': active,
      ...resultsRoutes,
      'GET /api/results/goal': goal,
      'GET /api/results/compare': { ...compare, sources: Array.from({ length: 30 }, (_, i) => source(String(i), 10_000, 40 - i, true)) },
    });
    renderAt('/results');
    const region = await screen.findByRole('region', { name: 'Sources' }, LOADED);
    expect(await within(region).findByText('Showing 25 of 30')).toBeTruthy();
    expect(within(region).getAllByRole('row')).toHaveLength(26);
    await userEvent.click(within(region).getByRole('button', { name: 'Load more' }));
    expect(within(region).getAllByRole('row')).toHaveLength(31);
    expect(within(region).queryByRole('button', { name: 'Load more' })).toBeNull();
  });
});
