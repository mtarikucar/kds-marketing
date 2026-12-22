import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import tr from '@/i18n/tr.json';
import type { CallQueue, CallWorker, NextItem, QueueItem } from '@/api/calls';
import type { MeOut } from '@/api/types';
import { me } from '@/test/fixtures';
import { mockFetch, renderAt } from '@/test/render';
import { call } from '../CallsPage.test';

const worker: MeOut = {
  ...me,
  memberships: [{ ...me.memberships[0], permissions: [...me.memberships[0].permissions, 'calls.work'] }],
};

const queue: CallQueue = { key: 'yenileme', name: 'Yenilemeler', purpose: 'commercial', scenario: null, skill: 'satis', priority: 5, max_attempts: 3, retry_minutes: 240, active: true };
const item: QueueItem = {
  id: '018f0000-0000-7000-8000-0000000000a1', queue: 'yenileme', person_id: '018f0000-0000-7000-8000-0000000000b1', state: 'waiting',
  due_at: '2026-12-20T09:00:00Z', priority: 5, attempts: 1, note: 'Mayısta yeniliyor', created_at: '2026-12-20T08:00:00Z', person_name: 'Ada Yılmaz',
};
const own: CallWorker = { key: 'user:1', kind: 'human', state: 'available', skills: ['satis'], extension: '101', since: '2026-12-20T08:00:00Z', name: 'Tarık', own: true };
const next: NextItem = {
  item: { ...item, state: 'taken' },
  queue,
  scenario: null,
  person: { id: item.person_id, name: 'Ada Yılmaz', company: 'Ada Ltd', phone: '+90 5** *** ** 67' },
  history: [{ id: 'c1', started_at: '2026-12-19T10:00:00Z', outcome: 'no_answer', summary: null }],
};

describe('the call queues', () => {
  it('hands the worker the next person and places the call for that item', async () => {
    const user = userEvent.setup();
    const requests = mockFetch({
      'GET /api/auth/me': worker,
      'GET /api/calls': [],
      'GET /api/calls/policy': { desk: { outcomes: [], topics: [], scenarios: [], queues: [queue] }, languages: ['tr'] },
      'GET /api/calls/queue-items': { counts: [{ queue: 'yenileme', due: 1, later: 0, taken: 0, done: 2, dropped: 0 }], items: [item] },
      'GET /api/calls/workers': [own],
      'POST /api/calls/next': next,
      'POST /api/calls': { call: { ...call, state: 'dialing' }, turns: [] },
      [`GET /api/calls/${call.id}`]: { call, turns: [] },
    });
    renderAt('/calls');
    await user.click(await screen.findByRole('tab', { name: tr.calls.queues.tab }));
    // The queue shows what waits in it; a worker who only calls cannot edit it.
    const queues = await screen.findByRole('region', { name: tr.calls.queues.queues });
    expect(within(queues).getByText('Yenilemeler')).toBeInTheDocument();
    expect(within(queues).getByText('1 sırada')).toBeInTheDocument();
    expect(within(queues).queryByRole('button', { name: tr.calls.queues.newQueue })).toBeNull();
    expect(within(await screen.findByRole('region', { name: tr.calls.queues.waiting })).getByText('Ada Yılmaz')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: new RegExp(tr.calls.queues.next) }));
    const taken = await screen.findByRole('region', { name: tr.calls.queues.taken });
    expect(within(taken).getByText('Ada Ltd')).toBeInTheDocument();
    expect(within(taken).getByText('Mayısta yeniliyor')).toBeInTheDocument();
    expect(within(taken).getByText('2. deneme / 3')).toBeInTheDocument();
    // The worker's own extension is already there.
    expect(within(taken).getByLabelText(tr.calls.place.extension)).toHaveValue('101');
    await user.click(within(taken).getByRole('button', { name: tr.calls.queues.call }));
    await waitFor(() =>
      expect(requests.filter((r) => r.method === 'POST' && r.path === '/api/calls').map((r) => r.body)).toEqual([
        { purpose: 'commercial', mode: 'human', rep_extension: '101', queue_item: item.id },
      ]),
    );
  });

  it('lets a manager give a waiting person to a worker and write a shift', async () => {
    const user = userEvent.setup();
    const manager = { ...worker, memberships: [{ ...worker.memberships[0], permissions: [...worker.memberships[0].permissions, 'calls.manage'] }] } as MeOut;
    const requests = mockFetch({
      'GET /api/auth/me': manager,
      'GET /api/calls': [],
      'GET /api/calls/policy': { desk: { outcomes: [], topics: [], scenarios: [], queues: [queue] }, languages: ['tr'] },
      'GET /api/calls/queue-items': { counts: [], items: [item] },
      'GET /api/calls/workers': [own],
      [`POST /api/calls/queue-items/${item.id}/release`]: { ...item, assigned_to: own.key },
      'PUT /api/calls/worker': own,
    });
    renderAt('/calls');
    await user.click(await screen.findByRole('tab', { name: tr.calls.queues.tab }));
    await user.selectOptions(await screen.findByRole('combobox', { name: 'Ada Yılmaz kime verilsin' }), 'Tarık');
    await waitFor(() => expect(requests.find((r) => r.path.endsWith('/release'))?.body).toEqual({ action: 'assign', worker: 'user:1' }));

    await user.click(screen.getByRole('button', { name: 'Tarık vardiyası' }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getAllByRole('button', { name: /aralığı ekle|saat ekle|ekle/i })[0]);
    await user.click(within(dialog).getByRole('button', { name: tr.common.save }));
    await waitFor(() =>
      expect(requests.find((r) => r.method === 'PUT' && r.path === '/api/calls/worker')?.body).toEqual({ worker: 'user:1', hours: [{ days: [1], from: '09:00', to: '18:00' }] }),
    );
  });
});
