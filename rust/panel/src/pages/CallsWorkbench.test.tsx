import { expect, it } from 'vitest';
import { screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { CallPolicy, CallView } from '@/api/calls';
import { me } from '@/test/fixtures';
import { mockFetch, renderAt } from '@/test/render';
import en from '@/i18n/en.json';

const caller = {
  ...me,
  memberships: me.memberships.map((member) => ({ ...member, permissions: [...member.permissions, 'calls.work' as const] })),
};
const manager = {
  ...caller,
  memberships: caller.memberships.map((member) => ({ ...member, permissions: [...member.permissions, 'calls.manage' as const] })),
};
const record: CallView = {
  id: 'call-recorded', capability_id: 'cap-1', direction: 'outbound', purpose: 'service', person_id: 'person-1', journey_id: null,
  mode: { kind: 'human', rep_extension: '101' }, state: 'ended', counterpart: '+90 5** *** ** 67',
  started_at: '2026-10-22T08:00:00Z', answered_at: null, ended_at: '2026-10-22T08:01:00Z', end_cause: null,
  outcome: 'connected', summary: null, duration_s: 60, cost_minor: null, recording: { state: 'off' },
};
const policy: CallPolicy = {
  greeting_inbound: '', voicemail_text: '', recording_announcement: '', disclose_assistant: true, disclosure_sentence: '', holding_default: [],
  max_duration_s: 360, slow_agent_s: 4, holding_again_s: 10, fallback_after_s: 20, caller_silence_s: 6, caller_silence_close_s: 15,
  handoff_extension: null, estimated_minor_per_minute: 0, opening_outbound: null, transcript_notice: null, closing: null,
  attempt_cap: 3, attempt_days: 7, recording_days: 90, attempt_gap_minutes: 240, callee_from: 9, callee_to: 21, languages: ['en'], business_lines: false, desk: { outcomes: [], topics: [], scenarios: [] },
  phrases: { acknowledgements: [], fillers: [], long_wait: [], not_heard: [], still_there: [], fault: [] },
};

it('separates open calls from ended calls awaiting an outcome and gives managers the correct next action', async () => {
  const openStates = ['planned', 'dialing', 'ringing', 'live', 'holding', 'ending'] as const;
  const openCalls = openStates.map((state, index): CallView => ({
    ...record, id: `call-${state}`, state, counterpart: `+90 5** *** ** ${20 + index}`, outcome: null, ended_at: null,
  }));
  const unfinished: CallView = { ...record, id: 'call-unrecorded', counterpart: '+90 5** *** ** 99', outcome: null };
  const requests = mockFetch({
    'GET /api/auth/me': manager, 'GET /api/calls': [...openCalls, unfinished, record], 'GET /api/calls/policy': policy,
  });
  renderAt('/calls');
  await screen.findByRole('table', { name: en.calls.title });
  const user = userEvent.setup();
  const queues = screen.getByRole('group', { name: 'Call work queue' });

  await user.click(within(queues).getByRole('button', { name: 'Awaiting outcome' }));
  const unfinishedTable = screen.getByRole('table', { name: en.calls.title });
  expect(within(unfinishedTable).getAllByRole('row')).toHaveLength(2);
  expect(within(unfinishedTable).getByText(unfinished.counterpart)).toBeInTheDocument();
  expect(within(unfinishedTable).getByRole('link', { name: 'Record outcome' })).toHaveAttribute('href', '/calls/call-unrecorded');
  expect(within(unfinishedTable).queryByText(record.counterpart)).not.toBeInTheDocument();

  await user.click(within(queues).getByRole('button', { name: 'Open calls' }));
  const openTable = screen.getByRole('table', { name: en.calls.title });
  expect(within(openTable).getAllByRole('row')).toHaveLength(openStates.length + 1);
  for (const call of openCalls) expect(within(openTable).getByText(call.counterpart)).toBeInTheDocument();
  expect(within(openTable).queryByRole('link', { name: 'Record outcome' })).not.toBeInTheDocument();
  expect(requests.filter((request) => request.method === 'GET' && request.path === '/api/calls')).toHaveLength(1);
});

it('combines search, queue and direction, then restores all loaded calls without refetching or promising restricted actions', async () => {
  const pending: CallView = { ...record, id: 'inbound-pending', direction: 'inbound', outcome: null, summary: 'issued İzmir randevusu için bilgi' };
  const active: CallView = { ...record, id: 'outbound-live', state: 'live', outcome: null, counterpart: '+90 5** *** ** 42', mode: { kind: 'human', rep_extension: '202' } };
  const answered: CallView = { ...record, id: 'answered', counterpart: '+90 5** *** ** 73', mode: { kind: 'agent' } };
  const requests = mockFetch({ 'GET /api/auth/me': caller, 'GET /api/calls': [pending, active, answered] });
  renderAt('/calls');
  await screen.findByRole('table', { name: en.calls.title });
  const user = userEvent.setup();
  const search = screen.getByRole('searchbox', { name: 'Search number, extension or summary' });
  const queues = screen.getByRole('group', { name: 'Call work queue' });
  const directions = screen.getByRole('group', { name: en.calls.columns.direction });

  await user.type(search, 'izmir');
  expect(within(screen.getByRole('table')).getAllByRole('row')).toHaveLength(2);
  expect(screen.getByText(pending.summary!)).toBeInTheDocument();
  expect(screen.queryByRole('link', { name: 'Record outcome' })).not.toBeInTheDocument();
  expect(within(screen.getByRole('table')).getByRole('link', { name: 'Review call' })).toHaveAttribute('href', '/calls/inbound-pending');

  await user.click(within(queues).getByRole('button', { name: 'Awaiting outcome' }));
  await user.click(within(directions).getByRole('button', { name: en.calls.directions.outbound }));
  expect(screen.getByText('No calls match these filters')).toBeInTheDocument();
  expect(screen.queryByRole('table')).not.toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: en.calls.showAll }));
  expect(search).toHaveValue('');
  expect(within(queues).getByRole('button', { name: 'All calls' })).toHaveAttribute('aria-pressed', 'true');
  expect(within(directions).getByRole('button', { name: en.inbox.queue.all })).toHaveAttribute('aria-pressed', 'true');
  expect(within(screen.getByRole('table')).getAllByRole('row')).toHaveLength(4);

  await user.type(search, '202');
  expect(within(screen.getByRole('table')).getByText(active.counterpart)).toBeInTheDocument();
  expect(within(screen.getByRole('table')).getAllByRole('row')).toHaveLength(2);
  await user.clear(search);
  await user.type(search, '73');
  expect(within(screen.getByRole('table')).getByText(answered.counterpart)).toBeInTheDocument();
  expect(within(screen.getByRole('table')).getAllByRole('row')).toHaveLength(2);
  expect(requests.filter((request) => request.method === 'GET' && request.path === '/api/calls')).toHaveLength(1);
  expect(requests.some((request) => request.method === 'POST')).toBe(false);
  expect(screen.queryByRole('tab', { name: 'Call settings' })).not.toBeInTheDocument();
});

it('loads call settings only when an authorized manager opens the settings tab', async () => {
  const requests = mockFetch({ 'GET /api/auth/me': manager, 'GET /api/calls': [record], 'GET /api/calls/policy': policy });
  renderAt('/calls');
  await screen.findByRole('table', { name: en.calls.title });
  expect(requests.some((request) => request.path === '/api/calls/policy')).toBe(false);
  expect(screen.queryByLabelText(en.calls.policy.fields.greeting_inbound)).not.toBeInTheDocument();
  const user = userEvent.setup();
  await user.click(screen.getByRole('tab', { name: 'Call settings' }));
  const greeting = await screen.findByLabelText(en.calls.policy.fields.greeting_inbound);
  await user.type(greeting, 'Kaydedilmemiş karşılama');
  expect(screen.queryByRole('table', { name: en.calls.title })).not.toBeInTheDocument();
  expect(requests.filter((request) => request.path === '/api/calls/policy')).toHaveLength(1);
  await user.click(screen.getByRole('tab', { name: 'Conversations' }));
  expect(screen.getByRole('table', { name: en.calls.title })).toBeInTheDocument();
  expect(greeting).not.toBeVisible();
  await user.click(screen.getByRole('tab', { name: 'Call settings' }));
  expect(screen.getByLabelText(en.calls.policy.fields.greeting_inbound)).toHaveValue('Kaydedilmemiş karşılama');
  expect(requests.filter((request) => request.path === '/api/calls/policy')).toHaveLength(1);
});

it('reads the older calls on demand and filters what is read', async () => {
  const rows: CallView[] = Array.from({ length: 52 }, (_, index) => ({
    ...record, id: `paged-${index}`, counterpart: `+90 5** *** ** ${30 + index}`, outcome: index === 51 ? null : 'connected',
  }));
  const requests = mockFetch({ 'GET /api/auth/me': caller, 'GET /api/calls': rows.slice(0, 50), 'GET /api/calls?limit=50&before=paged-49': rows.slice(50) });
  renderAt('/calls');
  const table = await screen.findByRole('table', { name: en.calls.title });
  const user = userEvent.setup();
  expect(within(table).getAllByRole('row')).toHaveLength(51);
  await user.click(within(screen.getByRole('group', { name: 'Call work queue' })).getByRole('button', { name: 'Awaiting outcome' }));
  // Nothing read so far waits for an outcome; the older ones are still one press away.
  await user.click(screen.getByRole('button', { name: 'Load more' }));
  expect(await screen.findByText(rows[51].counterpart)).toBeInTheDocument();
  expect(screen.queryByRole('button', { name: 'Load more' })).not.toBeInTheDocument();
  expect(requests.filter((request) => request.path === '/api/calls')).toHaveLength(2);
});
