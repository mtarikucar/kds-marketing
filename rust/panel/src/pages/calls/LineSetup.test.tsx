import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { LineOut, LineView } from '@/api/callLine';
import type { ReadinessCheck } from '@/api/readiness';
import tr from '@/i18n/tr.json';
import { me } from '@/test/fixtures';
import { mockFetch, renderAt, withStatus } from '@/test/render';
import { call, caller } from '../CallsPage.test';

const text = tr.calls.line;
const LINE = '0193b000-0000-7000-8000-0000000000e1';
const strategy: ReadinessCheck = { key: 'strategy', state: 'ok', blocks: true };

const none: LineOut = {
  ready: false,
  line: null,
  checks: [strategy],
  lines: [],
  me: { phone: null, tested: null },
  setup: null,
  recipes: [
    { kind: 'own_phone', brand: '', gives: ['outbound'], price: { monthly_minor: 0, vat_included: true, paid_yearly: false, as_of: '2026-12-25' }, papers: [] },
    { kind: 'netgsm_pbx', brand: 'NetGSM Netsantral', gives: ['outbound', 'inbound', 'recording', 'business_number'], account_url: 'https://portal.example.test', papers: [] },
  ],
};
const ownPhone: LineView = { capability_id: LINE, kind: 'own_phone', name: 'Kendi telefonum', number: null, ready: true, checks: [{ key: 'account', state: 'ok', blocks: true }], checked_at: null };
const byHand: LineOut = { ...none, ready: true, line: LINE, lines: [ownPhone] };
const netgsm = (balance: ReadinessCheck): LineView => ({
  capability_id: LINE,
  kind: 'netgsm_pbx',
  name: 'NetGSM',
  number: '0850 000 00 00',
  ready: balance.state === 'ok',
  checks: [{ key: 'account', state: 'ok', blocks: true }, balance, { key: 'number', state: 'ok', blocks: true, value: '0850 000 00 00' }],
  checked_at: new Date().toISOString(),
});
const funded: ReadinessCheck = { key: 'balance', state: 'ok', blocks: true, value: '120 TL' };
const empty: ReadinessCheck = { key: 'balance', state: 'missing', blocks: true, value: '0 TL', fix: { action: 'top_up', url: 'https://portal.example.test' } };
const pbx = (balance: ReadinessCheck, mine: LineOut['me'] = none.me): LineOut => ({ ...none, ready: balance.state === 'ok', line: LINE, lines: [netgsm(balance)], me: mine });

const light = (key: string) => document.querySelector(`[data-check="${key}"]`) as HTMLElement;

describe('phone line setup', () => {
  it('starts with the ways to a line, and one tap makes the own phone one', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({ 'GET /api/auth/me': caller, 'GET /api/calls': [], 'GET /api/calls/line': none, 'PUT /api/calls/line': byHand });
    renderAt('/calls');
    const card = await screen.findByRole('article', { name: text.ownPhone });
    expect(within(card).getByText(text.free)).toBeInTheDocument();
    expect(card.querySelectorAll('[data-has="false"]')).toHaveLength(3);
    // The call log would refuse without a line: it is not read, and no error stands on the page.
    expect(calls.some((c) => c.path === '/api/calls')).toBe(false);
    await user.click(within(card).getByRole('button', { name: text.useOwn }));
    await user.click(await screen.findByRole('button', { name: text.firstCall }));
    expect(calls.find((c) => c.method === 'PUT')?.body).toEqual({ kind: 'own_phone' });
    // No extension to know about: the person says whom, and calls.
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).queryByLabelText(tr.calls.place.extension)).toBeNull();
  });

  it('never says ready while the balance is empty, and leads to where it is loaded', async () => {
    mockFetch({ 'GET /api/auth/me': caller, 'GET /api/calls': [], 'GET /api/calls/line': pbx(empty) });
    renderAt('/calls');
    await screen.findByText(text.notReady);
    expect(light('balance')).toHaveAttribute('data-state', 'missing');
    expect(within(light('balance')).getByText('0 TL')).toBeInTheDocument();
    expect(within(light('balance')).getByRole('button', { name: text.fixes.top_up })).toBeInTheDocument();
    expect(screen.queryByText(text.ready)).toBeNull();
  });

  it('shows what stands in the way instead of a call form', async () => {
    const user = userEvent.setup();
    mockFetch({ 'GET /api/auth/me': caller, 'GET /api/calls': [], 'GET /api/calls/line': pbx(empty) });
    renderAt('/calls');
    await screen.findByText(text.notReady);
    await user.click(screen.getByRole('button', { name: tr.calls.place.open }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText('0 TL')).toBeInTheDocument();
    expect(within(dialog).queryByLabelText(tr.calls.place.target)).toBeNull();
  });

  it('asks whether the phone rang, and does not take the line for the person', async () => {
    const user = userEvent.setup();
    const tested = { line: LINE, phone: '05000000000', at: '2026-12-25T09:00:00Z' };
    const after = pbx(funded, { phone: tested.phone, tested });
    const calls = mockFetch({
      'GET /api/auth/me': caller,
      'GET /api/calls': [],
      'GET /api/calls/line': { ...pbx(funded), checks: [strategy, { key: 'phone', state: 'missing', blocks: true, fix: { action: 'test_call' } }] },
      'POST /api/calls/line/test': { picked_up: true, failure: null, line: after },
      'POST /api/calls/line/confirm': { ...after, me: { ...after.me, tested: { ...tested, rang: true } } },
    });
    renderAt('/calls');
    await waitFor(() => expect(light('phone')).not.toBeNull());
    await user.click(within(light('phone')).getByRole('button', { name: text.fixes.test_call }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(text.test.phone), '0500 000 00 00');
    await user.click(within(dialog).getByRole('button', { name: text.test.ring }));
    await user.click(await within(dialog).findByRole('button', { name: text.test.rang }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(calls.filter((c) => c.method === 'POST').map((c) => c.body)).toEqual([{ capability_id: LINE, phone: '05000000000' }, { rang: true }]);
  });

  it('tells who cannot connect a line whom to ask', async () => {
    const rep = { ...caller, memberships: [{ ...caller.memberships[0], permissions: ['calls.work' as const] }] };
    mockFetch({ 'GET /api/auth/me': rep, 'GET /api/calls/line': none });
    renderAt('/calls');
    expect(await screen.findByText(text.askManager)).toBeInTheDocument();
  });

  it('dials by hand: the number, its QR code and the outcome on the call itself', async () => {
    const user = userEvent.setup();
    const placed = { call: { ...call, mode: { kind: 'human', rep_extension: '' }, state: 'dialing', outcome: null, end_cause: null, ended_at: null, answered_at: null }, turns: [], dial: '+905321234567' };
    const calls = mockFetch({
      'GET /api/auth/me': caller,
      'GET /api/calls': [],
      'GET /api/calls/line': byHand,
      'POST /api/calls': placed,
      [`GET /api/calls/${call.id}`]: placed,
    });
    renderAt('/calls');
    await screen.findByText(text.ready);
    await user.click(screen.getByRole('button', { name: tr.calls.place.open }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(tr.calls.place.target), '05321234567');
    await user.click(within(dialog).getByRole('button', { name: tr.calls.place.submit }));
    expect(await screen.findByRole('link', { name: tr.calls.dial.call })).toHaveAttribute('href', 'tel:+905321234567');
    expect(screen.getByRole('img', { name: tr.calls.dial.qr })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: tr.calls.detail.end })).toBeInTheDocument();
    expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ phone: '05321234567', purpose: 'service', mode: 'human' });
  });

  it('adds a number nobody holds on the spot instead of stopping', async () => {
    const user = userEvent.setup();
    mockFetch({ 'GET /api/auth/me': caller, 'GET /api/calls': [], 'GET /api/calls/line': byHand, 'POST /api/calls': withStatus(404, { code: 'NOT_FOUND', message: 'no such person', details: {} }) });
    renderAt('/calls');
    await screen.findByText(text.ready);
    await user.click(screen.getByRole('button', { name: tr.calls.place.open }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(tr.calls.place.target), '05321234567');
    await user.click(within(dialog).getByRole('button', { name: tr.calls.place.submit }));
    expect(await within(dialog).findByText(tr.calls.place.stranger)).toBeInTheDocument();
    expect(within(dialog).getByLabelText(tr.peoplePicker.new.phone)).toHaveValue('05321234567');
  });

  it('keeps the page for a member without the call permission', async () => {
    const calls = mockFetch({ 'GET /api/auth/me': me });
    renderAt('/calls');
    expect(await screen.findByText(tr.calls.noPermission)).toBeInTheDocument();
    expect(calls.some((c) => c.path === '/api/calls/line')).toBe(false);
  });
});
