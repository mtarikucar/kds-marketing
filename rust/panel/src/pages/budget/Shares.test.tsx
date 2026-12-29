import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import type { BudgetItemOut } from '@/api/types';
import { budgetItems, me } from '@/test/fixtures';
import { mockFetch, renderAt } from '@/test/render';
import { sharesOf } from './Shares';

const item = (id: string, over: Partial<BudgetItemOut['item']>, spent = 0): BudgetItemOut => ({
  item: { ...budgetItems[1].item, id, unit: { kind: 'currency', value: 'TRY' }, retired_at: null, period: 'monthly', ...over },
  spent_in_period: spent,
  remaining: 0,
});
const items = [
  item('a', { kind: 'ad_budget', name: 'Advertising', cap: 600_000 }, 300_000),
  item('b', { kind: 'cash', name: 'Production', cap: 10_000, period: 'daily' }),
  item('c', { kind: 'cash', name: 'Eski', cap: 999_999, retired_at: '2026-10-01T00:00:00Z' }),
  item('d', { kind: 'sms_budget', name: 'SMS', cap: 50_000 }),
];

describe('budget shares', () => {
  it('splits the month between advertising, production and tools', () => {
    const [{ currency, groups }] = sharesOf(items);
    expect(currency).toBe('TRY');
    expect(groups.map((g) => [g.kind, g.cap, Math.round(g.share)])).toEqual([['ad_budget', 600_000, 67], ['cash', 300_000, 33], ['tools', 0, 0]]);
    expect(groups[0].used).toBe(0.5);
    expect(sharesOf([items[3]])).toEqual([]);
  });

  it('answers an expense and opens a missing share ready to fill', async () => {
    const waiting = [{ id: 'x1', subject_kind: 'expense', subject_id: 'b', version: '30000', file_ref: null, question: 'Kargo kutusu, 50 adet', asked_at: '2026-10-20T10:00:00Z', answer: null, approver: null, note: '', answered_at: null }];
    const calls = mockFetch({ 'GET /api/auth/me': me, 'GET /api/budget/items': [items[0], { ...items[1], waiting }], 'POST /api/approvals/x1/answer': waiting[0] });
    const user = userEvent.setup();
    renderAt('/budget');
    const box = (await screen.findByText('Kargo kutusu, 50 adet')).closest('li') as HTMLElement;
    expect(within(box).getByText(/300/)).toBeInTheDocument();
    await user.click(within(box).getByRole('button', { name: 'Approve' }));
    await waitFor(() => expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ answer: 'approved', by: 'member', note: '' }));
    await user.click(screen.getByRole('button', { name: 'Set a share' }));
    expect(within(await screen.findByRole('dialog')).getByRole('combobox', { name: new RegExp(en.fields.kind) })).toHaveTextContent(en.budget.kinds.tools);
  });
});
