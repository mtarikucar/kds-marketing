import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import tr from '@/i18n/tr.json';
import type { Inbound, InboundCall } from '@/api/calls';
import type { MeOut } from '@/api/types';
import { me } from '@/test/fixtures';
import { mockFetch, renderAt } from '@/test/render';
import { hoursOf, weekOf } from './CallsInbound';

const manager: MeOut = {
  ...me,
  memberships: [{ ...me.memberships[0], permissions: [...me.memberships[0].permissions, 'calls.work', 'calls.manage'] }],
};

const rules: Inbound = {
  active: true,
  tz: 'Europe/Istanbul',
  hours: [{ days: [1, 2, 3, 4, 5], from: '09:00', to: '18:00' }],
  holidays: [{ date: '2027-01-01', name: 'Yılbaşı' }],
  blocked: ['+905320000000'],
  closed: { say: 'Şu an kapalıyız.', to: { kind: 'voicemail' } },
  menu: [{ key: '1', label: 'Satış', step: { say: '', to: { kind: 'worker', skill: 'satis' } } }],
  otherwise: { say: '', to: { kind: 'line', code: '0' } },
  known: null,
  overflow: { say: 'Sizi arayacağız.', to: { kind: 'callback' } },
  missed_queue: 'cevapsiz',
};
const missed: InboundCall = {
  id: '018f0000-0000-7000-8000-0000000000c1', at: '2026-12-20T09:00:00Z', from: '+90 5** *** ** 67', key: '1',
  reason: 'overflow', to: { kind: 'callback' }, queue_item: '018f0000-0000-7000-8000-0000000000a1', answered: false, person_name: 'Ada Yılmaz',
};
const queue = { key: 'cevapsiz', name: 'Cevapsızlar', purpose: 'callback', scenario: null, skill: null, priority: 0, max_attempts: 3, retry_minutes: 240, active: true };

describe('the inbound rules', () => {
  it('keeps a week as the hours the server stores and back', () => {
    const week = weekOf([{ days: [1, 2], from: '09:00', to: '24:00' }, { days: [1], from: '06:00', to: '08:00' }]);
    expect(week[1]).toEqual([{ from: '09:00', to: '00:00' }, { from: '06:00', to: '08:00' }]);
    expect(week[3]).toEqual([]);
    expect(hoursOf(week)).toEqual([
      { days: [1, 2], from: '09:00', to: '24:00' },
      { days: [1], from: '06:00', to: '08:00' },
    ]);
  });

  it('shows whether the workspace is open, what came in, and saves a changed menu', async () => {
    const user = userEvent.setup();
    const requests = mockFetch({
      'GET /api/auth/me': manager,
      'GET /api/calls': [],
      'GET /api/calls/policy': { desk: { outcomes: [], topics: [], scenarios: [], queues: [queue] }, languages: ['tr'] },
      'GET /api/calls/inbound': { rules, open_now: false, calls: [missed] },
      'PUT /api/calls/inbound': rules,
      'POST /api/calls/inbound/route': { active: true, reason: 'closed', say: 'Şu an kapalıyız.', to: { kind: 'voicemail' }, code: 'voicemail', caller: { id: 'p1', name: 'Ada Yılmaz' } },
    });
    renderAt('/calls');
    await user.click(await screen.findByRole('tab', { name: tr.calls.inbound.tab }));
    expect(within(await screen.findByRole('region', { name: tr.calls.inbound.state })).getByText(tr.calls.inbound.closedNow)).toBeInTheDocument();
    // What came in: who, why, where, and that a callback is owed.
    const calls = screen.getByRole('region', { name: tr.calls.inbound.calls });
    expect(within(calls).getByText('Ada Yılmaz')).toBeInTheDocument();
    expect(within(calls).getByText(tr.calls.inbound.reasons.overflow)).toBeInTheDocument();
    expect(within(calls).getByText(tr.calls.inbound.unanswered)).toBeInTheDocument();
    expect(within(calls).getByText(tr.calls.inbound.queued)).toBeInTheDocument();

    // A second key, sent to the line's own route.
    const menu = screen.getByRole('region', { name: tr.calls.inbound.menu });
    await user.click(within(menu).getByRole('button', { name: tr.calls.inbound.addKey }));
    await user.type(within(menu).getByLabelText('2 tuşunun adı'), 'Destek');
    await user.selectOptions(within(menu).getByLabelText('Destek: nereye'), 'line');
    await user.type(within(menu).getByLabelText('Destek: santral kodu'), '7');
    await user.click(screen.getByRole('button', { name: tr.common.save }));
    await waitFor(() => expect(requests.some((r) => r.method === 'PUT' && r.path === '/api/calls/inbound')).toBe(true));
    const sent = requests.find((r) => r.method === 'PUT' && r.path === '/api/calls/inbound')?.body as Inbound;
    expect(sent.menu).toEqual([
      rules.menu[0],
      { key: '2', label: 'Destek', step: { say: '', to: { kind: 'line', code: '7' } } },
    ]);
    expect(sent.hours).toEqual(rules.hours);
    expect(sent.missed_queue).toBe('cevapsiz');

    // A trial asks without recording.
    const trial = screen.getByRole('region', { name: tr.calls.inbound.trial });
    await user.type(within(trial).getByLabelText(tr.calls.inbound.caller), '05321234567');
    await user.click(within(trial).getByRole('button', { name: tr.calls.inbound.try }));
    const result = await within(trial).findByRole('status');
    expect(within(result).getByText(tr.calls.inbound.reasons.closed)).toBeInTheDocument();
    expect(within(result).getByText(tr.calls.inbound.targets.voicemail)).toBeInTheDocument();
    expect(requests.find((r) => r.method === 'POST' && r.path === '/api/calls/inbound/route')?.body).toEqual({ from: '05321234567', dry_run: true });
  });
});
