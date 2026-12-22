import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import tr from '@/i18n/tr.json';
import type { CallBoard, CallMeasures } from '@/api/calls';
import type { MeOut } from '@/api/types';
import { me } from '@/test/fixtures';
import { mockFetch, renderAt } from '@/test/render';
import { clock } from './CallsBoard';

const as = (...permissions: string[]): MeOut => ({
  ...me,
  memberships: [{ ...me.memberships[0], permissions: [...me.memberships[0].permissions, ...permissions] }],
}) as MeOut;

export const board: CallBoard = {
  at: '2026-12-22T09:00:00Z',
  queues: [{ queue: 'yenileme', name: 'Yenilemeler', active: true, due: 3, due_since: '2026-12-22T08:57:50Z', later: 1, taken: 1, done: 4, dropped: 1 }],
  workers: [{ key: 'agent:1', kind: 'agent', state: 'on_call', skills: ['satis'], since: '2026-12-22T08:59:12Z', name: 'Codex', own: false }],
  live: [
    {
      id: '018f0000-0000-7000-8000-0000000000c1', direction: 'outbound', purpose: 'service', state: 'live', counterpart: '+90 5** *** ** 67', person_id: null,
      person_name: 'Ada Yılmaz', worker: 'agent:1', started_at: '2026-12-22T08:59:00Z', answered_at: '2026-12-22T08:59:12Z', held: true, consult: null, agent: true, monitor: null,
    },
  ],
};
export const measures: CallMeasures = {
  from: '2026-12-15T21:00:00Z', to: '2026-12-22T09:00:00Z', targets: { answer_within_s: 20, service_percent: 80, abandoned_percent: 5, csat: 4, quality: 80 }, missed: ['abandoned', 'quality'],
  placed: { placed: 40, reached: 22, reached_percent: 55 },
  came_in: { offered: 50, answered: 45, abandoned: 5, abandoned_percent: 10, answer_s: 14, service_percent: 86.5, turned_away: 3 },
  talk_s: 180, wrap_s: 40, handle_s: 220, first_contact_percent: 74.2, csat: null, csat_answers: 0, quality: 72.5, reviewed: 6, cost_minor: 0, cost_per_reached_minor: null,
  outcomes: [{ key: 'connected', count: 22 }, { key: 'no_answer', count: 18 }], topics: [],
  workers: [{ worker: 'agent:1', calls: 40, reached: 22, handle_s: 220, csat: null, quality: 72.5, occupancy_percent: 61.5 }],
  lines: [{ capability_id: 'cap', placed: 40, answered_percent: 30, before_percent: 60, short_percent: 12, falling: true }],
  heat: Array.from({ length: 7 }, () => Array.from({ length: 24 }, () => 0)), complete: true, tz: 'Europe/Istanbul', names: { 'agent:1': 'Codex', cap: 'Santral' },
};

describe('the call board', () => {
  it('counts a clock past the hour', () => {
    expect([clock(9), clock(130), clock(3725)]).toEqual(['0:09', '2:10', '1:02:05']);
  });

  it('shows a manager who waits, who works, the live calls and the targets missed', async () => {
    const user = userEvent.setup();
    mockFetch({
      'GET /api/auth/me': as('calls.work', 'calls.manage'),
      'GET /api/calls': [],
      'GET /api/calls/policy': { desk: { outcomes: [], topics: [], scenarios: [], queues: [] }, languages: ['tr'] },
      'GET /api/calls/board': board,
      'GET /api/calls/measures': measures,
    });
    renderAt('/calls');
    await user.click(await screen.findByRole('tab', { name: tr.calls.board.tab }));
    const queues = await screen.findByRole('list', { name: tr.calls.queues.queues });
    expect(within(queues).getByText(/en uzun 2:1/)).toBeInTheDocument();
    expect(within(queues).getByRole('img', { name: '10 kişinin 5 tanesi bitti' })).toBeInTheDocument();
    const live = screen.getByRole('region', { name: tr.calls.board.live });
    expect(within(live).getByRole('link', { name: 'Ada Yılmaz' })).toHaveAttribute('href', `/calls/${board.live[0].id}`);
    expect(within(live).getByText('Codex')).toBeInTheDocument();
    expect(within(live).getByLabelText(tr.calls.board.held)).toBeInTheDocument();
    expect(await screen.findByText('%86,5')).not.toHaveClass('text-danger');
    expect(screen.getByText('%10')).toHaveClass('text-danger');
    expect(screen.getByText('hedef 80 · 6 görüşme')).toHaveClass('text-danger');
    expect(screen.getByText(tr.calls.board.falling)).toBeInTheDocument();
    expect(screen.getByText(tr.calls.outcomes.no_answer)).toBeInTheDocument();
  });

  it('keeps the measures from a worker who only calls', async () => {
    const user = userEvent.setup();
    const requests = mockFetch({ 'GET /api/auth/me': as('calls.work'), 'GET /api/calls': [], 'GET /api/calls/board': board });
    renderAt('/calls');
    await user.click(await screen.findByRole('tab', { name: tr.calls.board.tab }));
    expect(await screen.findByRole('region', { name: tr.calls.board.live })).toBeInTheDocument();
    expect(screen.queryByText(tr.calls.board.measures)).toBeNull();
    expect(requests.some((r) => r.path.startsWith('/api/calls/measures'))).toBe(false);
  });

  it('lets a manager listen in, whisper to the agent and take the call over', async () => {
    const user = userEvent.setup();
    const own = { key: 'human:1', kind: 'human' as const, state: 'available' as const, skills: [], since: board.at, name: 'Ben', own: true };
    const call = `/api/calls/${board.live[0].id}`;
    const show = (extension?: string) =>
      mockFetch({
        'GET /api/auth/me': as('calls.work', 'calls.manage'),
        'GET /api/calls': [],
        'GET /api/calls/policy': { desk: { outcomes: [], topics: [], scenarios: [], queues: [] }, languages: ['tr'] },
        'GET /api/calls/board': { ...board, workers: [...board.workers, { ...own, extension }] },
        'GET /api/calls/measures': measures,
        [`POST ${call}/monitor`]: {},
        [`POST ${call}/whisper`]: {},
        [`POST ${call}/transfer`]: {},
      });
    const requests = show('103');
    const sent = (what: string) => requests.filter((r) => r.path === `${call}/${what}`).map((r) => r.body);
    renderAt('/calls');
    await user.click(await screen.findByRole('tab', { name: tr.calls.board.tab }));
    const live = await screen.findByRole('region', { name: tr.calls.board.live });
    const press = (name: string) => user.click(within(live).getByRole('button', { name }));
    await press(tr.calls.board.listen);
    await press(tr.calls.board.whisper);
    await user.type(within(live).getByRole('textbox', { name: tr.calls.board.whisperNote }), 'İndirimi hatırlat');
    await press(tr.calls.board.send);
    await waitFor(() => expect(within(live).queryByRole('textbox')).not.toBeInTheDocument());
    await press(tr.calls.board.takeOver);
    await waitFor(() => expect(sent('transfer')).toEqual([{ to_me: true }]));
    expect(sent('monitor')).toEqual([{}]);
    expect(sent('whisper')).toEqual([{ text: 'İndirimi hatırlat' }]);
  });
});
