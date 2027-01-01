import { describe, expect, it } from 'vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import type { ReactElement } from 'react';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { OwnFields, OwnFieldsButton } from './OwnFields';
import { me } from '@/test/fixtures';
import { mockFetch, type FetchCall } from '@/test/render';

const AT = '/api/workspace/modules/sales/fields';
const fields = [
  { key: 'f1', name: 'Invoice no', type: 'text' as const },
  { key: 'f2', name: 'Kind', type: 'choice' as const, choices: ['Gift', 'Own, or kept'] },
];
const out = (values: Record<string, unknown> = {}, more: object = {}) => ({
  module_id: 'sales', record: 'order', fields, records: [{ record_id: 'o1', values }], ...more,
});

const show = (ui: ReactElement) => render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{ui}</QueryClientProvider>);

describe('OwnFields', () => {
  it('saves_what_is_written_when_the_field_is_left_and_empties_it_again', async () => {
    const calls: FetchCall[] = mockFetch({ 'GET /api/auth/me': me, [`GET ${AT}`]: out({ f1: 'A-1' }), [`PUT ${AT}/o1`]: out({}) });
    show(<OwnFields module="sales" record="o1" />);
    const box = await screen.findByLabelText('Invoice no');
    expect(box).toHaveValue('A-1');
    await userEvent.clear(box);
    await userEvent.tab();
    await waitFor(() => expect(calls.find((c) => c.method === 'PUT')?.body).toEqual({ values: { f1: null } }));
    await userEvent.selectOptions(screen.getByLabelText('Kind'), 'Gift');
    await waitFor(() => expect(calls.filter((c) => c.method === 'PUT').at(-1)?.body).toEqual({ values: { f2: 'Gift' } }));
  });

  it('never_sends_what_is_no_number_and_reads_a_comma', async () => {
    const weight = { fields: [{ key: 'w', name: 'Weight', type: 'number' }] };
    const calls: FetchCall[] = mockFetch({ 'GET /api/auth/me': me, [`GET ${AT}`]: out({ w: 5 }, weight), [`PUT ${AT}/o1`]: out({ w: 12.5 }, weight) });
    show(<OwnFields module="sales" record="o1" />);
    const box = await screen.findByLabelText('Weight');
    await userEvent.clear(box);
    await userEvent.type(box, 'heavy');
    await userEvent.tab();
    expect(await screen.findByText('Write a number.')).toBeVisible();
    expect(calls.some((c) => c.method === 'PUT')).toBe(false);
    await userEvent.clear(box);
    await userEvent.type(box, '12,5');
    await userEvent.tab();
    await waitFor(() => expect(calls.find((c) => c.method === 'PUT')?.body).toEqual({ values: { w: 12.5 } }));
  });

  it('adds_a_field_orders_them_and_puts_one_back', async () => {
    const calls: FetchCall[] = mockFetch({
      'GET /api/auth/me': me, [`GET ${AT}`]: out({}, { taken_off: [{ key: 'f9', name: 'Old', type: 'date' }] }), [`PUT ${AT}`]: out(),
    });
    show(<OwnFields module="sales" record="o1" />);
    await userEvent.click(await screen.findByRole('button', { name: 'Choose the fields' }));
    const dialog = await screen.findByRole('dialog');
    await userEvent.click(within(dialog).getByRole('button', { name: 'Move Kind up' }));
    await userEvent.click(within(dialog).getByRole('button', { name: 'Put Old back' }));
    await userEvent.click(within(dialog).getByRole('button', { name: 'Take Invoice no off' }));
    await userEvent.click(within(dialog).getByRole('button', { name: 'Add a field' }));
    expect(within(dialog).getByRole('button', { name: 'Save' })).toBeDisabled();
    await userEvent.type(within(dialog).getAllByLabelText('Name').at(-1)!, 'Weight');
    await userEvent.selectOptions(within(dialog).getAllByLabelText('Type').at(-1)!, 'number');
    await userEvent.click(within(dialog).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(calls.find((c) => c.method === 'PUT')?.body).toEqual({ fields: [
      { key: 'f2', name: 'Kind', choices: ['Gift', 'Own, or kept'] }, { key: 'f9', name: 'Old' }, { type: 'number', name: 'Weight' },
    ] }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });

  it('shows_nothing_where_no_field_is_and_none_may_be_added', async () => {
    const seller = { ...me, memberships: me.memberships.map((m) => ({ ...m, permissions: ['inbox.work'] })) };
    const calls: FetchCall[] = mockFetch({ 'GET /api/auth/me': seller, [`GET ${AT}`]: out({}, { fields: [] }) });
    const { container } = show(<OwnFields module="sales" record="o1" />);
    await waitFor(() => expect(calls.some((c) => c.path.startsWith(AT))).toBe(true));
    expect(container.querySelector('button, section')).toBeNull();
  });

  it('opens_the_fields_of_one_card_of_many', async () => {
    mockFetch({ 'GET /api/auth/me': me, [`GET ${AT}`]: out({ f1: 'A-1' }) });
    show(<OwnFieldsButton module="sales" record="o1" title="Mug" />);
    await userEvent.click(await screen.findByRole('button', { name: 'Your fields of Mug' }));
    expect(await screen.findByLabelText('Invoice no')).toHaveValue('A-1');
  });
});
