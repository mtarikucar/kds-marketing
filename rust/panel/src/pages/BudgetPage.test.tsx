import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import type { BudgetItemOut } from '@/api/types';
import { formatDateTime } from '@/lib/format';
import { BUDGET_ITEM_ID, CASH_ITEM_ID, budgetItems, me, spend } from '@/test/fixtures';
import { mockFetch, renderAt } from '@/test/render';
import { ceilingIn, otherCeilingCurrency } from './BudgetPage';

const RETIRED_ID = '0190a000-0000-7000-8000-000000000063';
const RETIRED_AT = '2026-10-01T08:00:00Z';

/** The fixtures and one item retired on 1 October. */
const withRetired: BudgetItemOut[] = [
  ...budgetItems,
  {
    item: { ...budgetItems[1].item, id: RETIRED_ID, name: 'Eylül kasası', retired_at: RETIRED_AT },
    spent_in_period: 0,
    remaining: 50000,
  },
];

/** The table row showing `name`. */
async function rowOf(name: string): Promise<HTMLElement> {
  return (await screen.findByText(name)).closest('tr') as HTMLElement;
}

describe('BudgetPage', () => {
  it('lists the items and flags one over its cap', async () => {
    mockFetch({ 'GET /api/auth/me': me, 'GET /api/budget/items': budgetItems });
    renderAt('/budget');
    expect(await screen.findByRole('heading', { level: 1, name: en.budget.title })).toBeInTheDocument();
    expect(await screen.findByText('Ekim kampanyası')).toBeInTheDocument();
    expect(screen.getByText(en.budget.overCap)).toBeInTheDocument();
    expect(screen.getByRole('region', { name: en.budget.title })).toHaveAttribute('tabindex', '0');
    expect(screen.getByRole('button', { name: en.budget.create })).toBeInTheDocument();
  });

  it('shows the spend history and records spend in minor units', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({
      'GET /api/auth/me': me,
      'GET /api/budget/items': budgetItems,
      [`GET /api/budget/items/${BUDGET_ITEM_ID}/spend`]: spend,
      [`POST /api/budget/items/${BUDGET_ITEM_ID}/spend`]: { spend: spend[0], remaining: -26250 },
    });
    renderAt('/budget');
    const row = (await screen.findByText('Ekim kampanyası')).closest('tr') as HTMLElement;
    await user.click(within(row).getByRole('button', { name: en.budget.spend }));
    const sheet = await screen.findByRole('dialog');
    expect(await within(sheet).findByText('FTR-2026-001')).toBeInTheDocument();
    await user.type(within(sheet).getByLabelText(en.fields.amount, { exact: false }), '12.50');
    await user.type(within(sheet).getByLabelText(en.fields.reference, { exact: false }), 'FTR-2');
    await user.click(within(sheet).getByRole('button', { name: en.budget.spendSheet.record }));
    await waitFor(() =>
      expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ amount: 1250, reference: 'FTR-2' }),
    );
  });

  it('edits an item, sending only what changed, the cap in minor units', async () => {
    const user = userEvent.setup();
    const cash = budgetItems[1];
    const calls = mockFetch({
      'GET /api/auth/me': me,
      'GET /api/budget/items': budgetItems,
      [`PATCH /api/budget/items/${CASH_ITEM_ID}`]: {
        ...cash,
        item: { ...cash.item, name: 'Saha', cap: 75050, period: 'weekly' },
      },
    });
    renderAt('/budget');
    await user.click(within(await rowOf('Saha giderleri')).getByRole('button', { name: en.budget.actions.edit }));
    const dialog = await screen.findByRole('dialog');
    const name = within(dialog).getByLabelText(en.fields.name, { exact: false });
    expect(name).toHaveValue('Saha giderleri');
    const save = within(dialog).getByRole('button', { name: en.common.save });
    expect(save).toBeDisabled();
    await user.clear(name);
    await user.type(name, 'Saha');
    const cap = within(dialog).getByLabelText(en.budget.dialog.cap, { exact: false });
    await user.clear(cap);
    await user.type(cap, '750,50');
    await user.click(within(dialog).getByRole('combobox', { name: en.fields.period }));
    await user.click(await screen.findByRole('option', { name: en.budget.periods.weekly }));
    await user.click(save);
    await waitFor(() =>
      expect(calls.find((c) => c.method === 'PATCH')?.body).toEqual({
        name: 'Saha',
        cap: 75050,
        period: 'weekly',
      }),
    );
    expect(await screen.findByText(en.budget.editDialog.saved)).toBeInTheDocument();
  });

  it('renames an item sending only the name', async () => {
    const user = userEvent.setup();
    const cash = budgetItems[1];
    const calls = mockFetch({
      'GET /api/auth/me': me,
      'GET /api/budget/items': budgetItems,
      [`PATCH /api/budget/items/${CASH_ITEM_ID}`]: { ...cash, item: { ...cash.item, name: 'Saha' } },
    });
    renderAt('/budget');
    await user.click(within(await rowOf('Saha giderleri')).getByRole('button', { name: en.budget.actions.edit }));
    const dialog = await screen.findByRole('dialog');
    const name = within(dialog).getByLabelText(en.fields.name, { exact: false });
    await user.clear(name);
    await user.type(name, ' Saha ');
    await user.click(within(dialog).getByRole('button', { name: en.common.save }));
    await waitFor(() => expect(calls.find((c) => c.method === 'PATCH')?.body).toEqual({ name: 'Saha' }));
  });

  it('retires an item once confirmed, and shows retired items greyed with their date', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({
      'GET /api/auth/me': me,
      'GET /api/budget/items': withRetired,
      [`POST /api/budget/items/${CASH_ITEM_ID}/retire`]: {
        ...budgetItems[1],
        item: { ...budgetItems[1].item, retired_at: '2026-10-22T09:00:00Z' },
      },
    });
    renderAt('/budget');

    // A retired item: greyed, its date shown, nothing to edit or retire.
    const retired = await rowOf('Eylül kasası');
    expect(retired).toHaveAttribute('data-retired', 'true');
    expect(
      within(retired).getByText(en.budget.retiredOn.replace('{{date}}', formatDateTime(RETIRED_AT))),
    ).toBeInTheDocument();
    expect(within(retired).queryByRole('button', { name: en.budget.actions.edit })).not.toBeInTheDocument();
    expect(within(retired).queryByRole('button', { name: en.budget.actions.retire })).not.toBeInTheDocument();
    expect(await rowOf('Saha giderleri')).not.toHaveAttribute('data-retired');

    // Retiring asks first, saying what stops; cancelling sends nothing.
    await user.click(within(await rowOf('Saha giderleri')).getByRole('button', { name: en.budget.actions.retire }));
    let dialog = await screen.findByRole('dialog');
    expect(
      within(dialog).getByText(en.budget.retireDialog.body.replace('{{name}}', 'Saha giderleri')),
    ).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: en.common.cancel }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(calls.some((c) => c.method === 'POST')).toBe(false);

    await user.click(within(await rowOf('Saha giderleri')).getByRole('button', { name: en.budget.actions.retire }));
    dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('button', { name: en.budget.actions.retire }));
    await waitFor(() =>
      expect(calls.find((c) => c.method === 'POST')).toMatchObject({
        path: `/api/budget/items/${CASH_ITEM_ID}/retire`,
        body: { confirm: true },
      }),
    );
    expect(await screen.findByText(en.budget.retireDialog.retired)).toBeInTheDocument();
  });

  it('shows a retired item’s spend but takes no more', async () => {
    const user = userEvent.setup();
    mockFetch({
      'GET /api/auth/me': me,
      'GET /api/budget/items': withRetired,
      [`GET /api/budget/items/${RETIRED_ID}/spend`]: [],
    });
    renderAt('/budget');
    await user.click(within(await rowOf('Eylül kasası')).getByRole('button', { name: en.budget.spend }));
    const sheet = await screen.findByRole('dialog');
    expect(await within(sheet).findByText(en.budget.spendSheet.retired)).toBeInTheDocument();
    expect(within(sheet).queryByRole('button', { name: en.budget.spendSheet.record })).not.toBeInTheDocument();
  });
});


import { studioAnswers } from '@/test/studio';
import { adsAnswers, stop } from '@/test/ads';

it('allows budget managers to stop spending with the current revision', async () => {
  const calls = mockFetch({ ...adsAnswers, 'POST /api/budget/stop': { ...stop, revision: 9, all: true } });
  renderAt('/budget');
  await userEvent.click(await screen.findByRole('button', { name: 'Stop all spending' }));
  await waitFor(() => expect(calls.find(c => c.path === '/api/budget/stop')?.body).toEqual({ scope: 'all', stopped: true, expected_revision: 8 }));
});

it.each(['social.manage', 'ads.manage'])('does not give %s the budget stop permission', async permission => {
  const session = studioAnswers['GET /api/auth/me'];
  const calls = mockFetch({ ...adsAnswers, 'GET /api/auth/me': { ...session, memberships: [{ ...session.memberships[0], permissions: [permission] }] } });
  renderAt('/budget');
  await screen.findByRole('heading', { name: en.budget.title });
  expect(screen.queryByRole('button', { name: 'Stop all spending' })).not.toBeInTheDocument();
  expect(calls.some(c => c.path === '/api/budget/stop')).toBe(false);
});

it('holds a general ad budget to Kurallar’s ceiling, in its period and currency', () => {
  const cap = { amount_minor: 300_000, period: 'monthly' as const, currency: 'TRY' };
  // Prorated as the server’s `check_general` does, rounded down.
  expect(ceilingIn(cap, 'monthly', 'TRY')).toBe(300_000);
  expect(ceilingIn(cap, 'weekly', 'TRY')).toBe(70_000);
  expect(ceilingIn(cap, 'total', 'TRY')).toBeNull();
  expect(ceilingIn(null, 'monthly', 'TRY')).toBeNull();
  // Another currency is no ceiling to compare with: the server refuses it (`rules_cap_currency`).
  expect(ceilingIn(cap, 'monthly', 'EUR')).toBeNull();
  expect(otherCeilingCurrency(cap, 'EUR')).toBe('TRY');
  expect(otherCeilingCurrency(cap, 'TRY')).toBeNull();
  expect(otherCeilingCurrency(null, 'EUR')).toBeNull();
});
