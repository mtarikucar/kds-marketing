import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import tr from '@/i18n/tr.json';
import { me } from '@/test/fixtures';
import { mockFetch, renderAt } from '@/test/render';

const OTHER = '0190a000-0000-7000-8000-0000000000aa';
const two = { ...me, memberships: [...me.memberships, { ...me.memberships[0], membership_id: OTHER, workspace_id: OTHER, workspace_name: 'Kahveci' }] };
const customers = [
  { id: OTHER, name: 'Kahveci', status: 'active', week: { followers: 1200, gained: -3, reach: 4300, posts: 2, last_post_at: '2026-10-20T10:00:00Z', planned: 0, orders: 1, notices: [{ kind: 'expense_waiting', data: { expenses: 2 }, at: '2026-10-22T09:00:00Z' }, { kind: 'cards_due', data: { cards: 4 }, at: '2026-10-22T09:00:00Z' }] } },
  { id: me.current_workspace, name: 'Merkez', status: 'pending_payment', week: null },
];

describe('CustomersPage', () => {
  it('shows every business by its week and moves to the one chosen', async () => {
    const calls = mockFetch({ 'GET /api/auth/me': two, 'GET /api/workspace/customers': customers, 'POST /api/auth/switch-workspace': { ...two, current_workspace: OTHER } });
    renderAt('/customers');
    const row = (await screen.findByRole('button', { name: 'Kahveci' })).closest('tr') as HTMLElement;
    expect(within(row).getByText('4.300')).toBeInTheDocument();
    expect(within(row).getByText('2 harcama onayını bekliyor')).toBeInTheDocument();
    expect(within(row).getByText('1 uyarı daha')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: tr.nav.customers })).toBeInTheDocument();
    await userEvent.setup().click(within(row).getByRole('button', { name: 'Kahveci' }));
    await waitFor(() => expect(calls.find((c) => c.path === '/api/auth/switch-workspace')?.body).toEqual({ workspace_id: OTHER }));
  });

  it('is not in the menu of whoever runs one business', async () => {
    mockFetch({ 'GET /api/auth/me': me, 'GET /api/budget/items': [] });
    renderAt('/budget');
    await screen.findByRole('heading', { level: 1 });
    expect(screen.queryByRole('link', { name: tr.nav.customers })).toBeNull();
  });
});
