import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { OrderOut, StagesOut } from '@/api/sales';
import { me } from '@/test/fixtures';
import { LOADED } from '@/test/leads';
import { legacyModules } from '@/test/modules';
import { mockFetch, renderAt, type FetchCall } from '@/test/render';

// The sales board as a person reads it: the stages after the sale as columns, each order with
// what it has paid and what keeps it from its next stage; the next stage is one tap once nothing
// does.

const modules = {
  ...legacyModules,
  modules: [
    ...legacyModules.modules,
    { blueprint: { id: 'sales', name: 'Sales and orders', description: '', version: '1', requirements: [], workflow: [], builtin: true }, required: false, installed: true, config: { brief: '', agent_ids: [], capability_ids: [] }, revision: 1 },
  ],
};
const stage = (key: string, label: string, rules: Partial<StagesOut['stages'][number]> = {}) => ({
  key, label, inbox: false, needs_approval: false, needs_payment: false, needs_full_payment: false, ...rules,
});
const template = {
  key: 'custom_product', label: 'Kişiye özel ürün',
  stages: [stage('deposit', 'Deposit', { needs_payment: true }), stage('proof', 'the approval at Preview', { needs_approval: true })],
};
const unset: StagesOut = { set: false, stages: [], templates: [template] };
const set: StagesOut = {
  set: true,
  stages: [{ ...stage('won', 'Won'), inbox: true }, stage('deposit', 'Deposit', { needs_payment: true }), stage('proof', 'the approval at Preview', { needs_approval: true }), stage('production', 'Production')],
  templates: [template],
};
const order = (id: string, at: string, paid: number, blocked: OrderOut['blocked_by'], next: string): OrderOut => ({
  order: {
    id, journey_id: 'j', request_key: id, product: `Figür ${id}`, amount_minor: 300_000, currency: 'TRY', paid_minor: paid,
    stage: at, history: [{ what: 'opened', to: 'deposit', at: '2026-12-19T20:00:00Z' }],
    created_at: '2026-12-19T20:00:00Z', updated_at: '2026-12-19T20:00:00Z', closed_at: null, cancelled: false,
  },
  stage_label: at, next, blocked_by: blocked, approvals: [],
});

function answers(stages: StagesOut, items: OrderOut[] = []): Record<string, unknown> {
  return {
    'GET /api/auth/me': me,
    'GET /api/workspace/modules': modules,
    'GET /api/sales/orders': { items, stages },
    'PUT /api/sales/stages': set,
    'POST /api/sales/orders/b/move': order('b', 'production', 100_000, null, 'shipping'),
  };
}

describe('SalesPage', () => {
  it('offers_the_ready_made_stage_lists_until_one_is_chosen', async () => {
    const calls: FetchCall[] = mockFetch(answers(unset));
    renderAt('/sales');
    const list = await screen.findByRole('region', { name: 'Choose the stages after the sale' }, LOADED);
    await userEvent.click(within(list).getByRole('button', { name: /Kişiye özel ürün/ }));
    await waitFor(() => expect(calls.some((c) => c.method === 'PUT' && c.path === '/api/sales/stages')).toBe(true));
  });

  it('shows_each_order_under_its_stage_with_what_keeps_it', async () => {
    const calls: FetchCall[] = mockFetch(answers(set, [order('a', 'deposit', 0, 'needs_payment', 'proof'), order('b', 'proof', 100_000, null, 'production')]));
    renderAt('/sales');
    const deposit = await screen.findByRole('region', { name: 'Deposit' }, LOADED);
    expect(within(deposit).getByText('Figür a')).toBeInTheDocument();
    expect(within(deposit).getByText('Needs a deposit')).toBeInTheDocument();
    // Held: the way on is what frees it, not a button that refuses.
    expect(within(deposit).queryByRole('button', { name: 'Move to the approval at Preview' })).not.toBeInTheDocument();
    const proof = screen.getByRole('region', { name: 'the approval at Preview' });
    await userEvent.click(within(proof).getByRole('button', { name: 'Move to Production' }));
    await waitFor(() => expect(calls.some((c) => c.method === 'POST' && c.path === '/api/sales/orders/b/move')).toBe(true));
  });

  it('shows_where_the_customer_heard_of_the_business_and_takes_the_answer', async () => {
    const calls: FetchCall[] = mockFetch({
      ...answers(set, [{ ...order('a', 'deposit', 100_000, null, 'proof'), came_by: { channel: 'instagram_dm', kind: 'ad', source_url: null, headline: 'Yılbaşı figürü' } }]),
      'PUT /api/sales/orders/a/heard': order('a', 'deposit', 100_000, null, 'proof'),
    });
    renderAt('/sales');
    await userEvent.click(await screen.findByText('Figür a', undefined, LOADED));
    expect(await screen.findByText('Instagram · Yılbaşı figürü')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('combobox', { name: 'How they heard of you' }));
    await userEvent.click(await screen.findByRole('option', { name: 'Word of mouth' }));
    await waitFor(() => expect(calls.find((c) => c.method === 'PUT' && c.path === '/api/sales/orders/a/heard')?.body).toEqual({ heard_from: 'friend' }));
  });

  it('asks_customers_only_once_turned_on_and_keeps_what_one_said_with_their_yes', async () => {
    const done = order('c', 'production', 300_000, null, '');
    done.order.closed_at = '2026-12-19T20:00:00Z';
    const calls: FetchCall[] = mockFetch({
      ...answers(set, [done]),
      'PUT /api/sales/orders/c/thanks': { ...done, order: { ...done.order, thanks: { state: 'given', asked_at: '2026-12-23T09:00:00Z', review: 'Çok beğendik', stars: 5, may_share: true, said: 'Paylaşabilirsiniz' } } },
    });
    const sent = (path: string) => calls.filter((c) => c.method === 'PUT' && c.path === path).map((c) => c.body);
    renderAt('/sales');
    await userEvent.click((await screen.findAllByRole('button', { name: 'Closed' }, LOADED))[0]!);
    const ask = await screen.findByRole('switch', { name: 'Ask customers for a video and a review after delivery' });
    expect(ask).not.toBeChecked();
    await userEvent.click(ask);
    await waitFor(() => expect(sent('/api/sales/stages')).toEqual([{ ask_customers: true }]));

    await userEvent.click(screen.getAllByText('Figür c')[0]!);
    const given = within(await screen.findByRole('region', { name: 'The customer’s video and review' }));
    await userEvent.type(given.getByRole('textbox', { name: 'What did they say?' }), 'Çok beğendik');
    await userEvent.click(given.getByRole('button', { name: '5 stars' }));
    await userEvent.click(given.getByRole('checkbox', { name: 'They allowed us to share it' }));
    // A yes is kept with the words it was given in.
    expect(given.getByRole('button', { name: 'Save' })).toBeDisabled();
    await userEvent.type(given.getByRole('textbox', { name: 'What they wrote when allowing it' }), 'Paylaşabilirsiniz');
    await userEvent.click(given.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(sent('/api/sales/orders/c/thanks')).toEqual([{ state: 'given', review: 'Çok beğendik', stars: 5, may_share: true, said: 'Paylaşabilirsiniz' }]));
  });
});
