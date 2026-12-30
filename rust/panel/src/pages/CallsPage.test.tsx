import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { formatWhen } from '@/lib/format';
import en from '@/i18n/en.json';
import i18n from '@/i18n/config';
import type { CallView } from '@/api/calls';
import type { MeOut } from '@/api/types';
import { me } from '@/test/fixtures';
import { failureText } from './calls/callFailure';
import { mockFetch, renderAt, withStatus } from '@/test/render';

/** The owner, holding the call permissions. */
/** A member who may do everything but call. */
export const noCalls: MeOut = { ...me, memberships: me.memberships.map((m) => ({ ...m, permissions: m.permissions.filter((p) => p !== 'calls.work') })) };
export const caller: MeOut = {
  ...me,
  memberships: [
    {
      ...me.memberships[0],
      permissions: [...me.memberships[0].permissions, 'calls.work'],
    },
  ],
};

export const call: CallView = {
  id: '0193b000-0000-7000-8000-0000000000c1',
  capability_id: '0193b000-0000-7000-8000-0000000000c2',
  direction: 'outbound',
  purpose: 'commercial',
  person_id: '0193b000-0000-7000-8000-0000000000c3',
  journey_id: null,
  mode: { kind: 'human', rep_extension: '101' },
  state: 'ended',
  counterpart: '+90 5** *** ** 67',
  started_at: '2026-10-22T08:00:00Z',
  answered_at: '2026-10-22T08:00:10Z',
  ended_at: '2026-10-22T08:01:45Z',
  end_cause: { cause: 'caller_hangup' },
  outcome: 'connected',
  summary: null,
  duration_s: 95,
  cost_minor: 300,
  recording: { state: 'off' },
};

describe('CallsPage', () => {
  it('lists_calls_with_masked_numbers', async () => {
    mockFetch({ 'GET /api/auth/me': caller, 'GET /api/calls': [call] });
    const { container } = renderAt('/calls');
    const table = await screen.findByRole('table', { name: en.calls.title });
    expect(within(table).getByText('+90 5** *** ** 67')).toBeInTheDocument();
    expect(within(table).getByText('1:35')).toBeInTheDocument();
    expect(within(table).getByText(en.calls.outcomes.connected)).toBeInTheDocument();
    // No unmasked number anywhere on the page.
    expect(container.innerHTML).not.toMatch(/\+?90\s?5\d{9}/);
    expect(screen.getByRole('link', { name: /2026|22/ })).toHaveAttribute('href', `/calls/${call.id}`);
  });

  it('shows an empty direction and restores the full call log without refetching', async () => {
    const user = userEvent.setup();
    const requests = mockFetch({ 'GET /api/auth/me': caller, 'GET /api/calls': [call] });
    renderAt('/calls');
    await screen.findByRole('table', { name: en.calls.title });
    const directions = screen.getByRole('group', { name: en.calls.columns.direction });
    const readsBefore = requests.filter((request) => request.method === 'GET' && request.path === '/api/calls').length;

    await user.click(within(directions).getByRole('button', { name: en.calls.directions.inbound }));
    expect(screen.getByText(en.calls.filterEmpty)).toBeInTheDocument();
    expect(screen.queryByRole('table')).not.toBeInTheDocument();
    expect(within(directions).getByRole('button', { name: en.calls.directions.inbound })).toHaveAttribute('aria-pressed', 'true');

    await user.click(screen.getByRole('button', { name: en.calls.showAll }));
    expect(within(screen.getByRole('table', { name: en.calls.title })).getByText(call.counterpart)).toBeInTheDocument();
    expect(within(directions).getByRole('button', { name: en.inbox.queue.all })).toHaveAttribute('aria-pressed', 'true');
    expect(requests.filter((request) => request.method === 'GET' && request.path === '/api/calls')).toHaveLength(readsBefore);
  });

  it('place_call_dialog_refusal_shows_reason', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({
      'GET /api/auth/me': caller,
      'GET /api/calls': [],
      'GET /api/calls/check': { person_id: 'p1', purposes: [] },
      'POST /api/calls': withStatus(409, {
        code: 'CONFLICT',
        message: 'the call is refused: consent_missing',
        details: { reason: 'consent_missing' },
      }),
    });
    renderAt('/calls');
    await user.click(await screen.findByRole('button', { name: en.calls.place.open }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(en.calls.place.target), '05321234567');
    await user.type(within(dialog).getByLabelText(en.calls.place.extension), '101');
    await user.click(within(dialog).getByRole('radio', { name: new RegExp(en.calls.purposes.commercial) }));
    await user.click(within(dialog).getByRole('button', { name: en.calls.place.submit }));
    expect(
      await within(dialog).findByText(i18n.t('calls.place.refused', { reason: en.calls.refusals.consent_missing })),
    ).toBeInTheDocument();
    await waitFor(() =>
      expect(calls.filter((c) => c.method === 'POST' && c.path === '/api/calls').map((c) => c.body)).toEqual([
        { purpose: 'commercial', mode: 'human', rep_extension: '101', phone: '05321234567' },
      ]),
    );
  });

  const openDialog = async (user: ReturnType<typeof userEvent.setup>, number = '05321234567') => {
    renderAt('/calls');
    await user.click(await screen.findByRole('button', { name: en.calls.place.open }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(en.calls.place.extension), '101');
    await user.type(within(dialog).getByLabelText(en.calls.place.target), number);
    return dialog;
  };
  const checks = (service: object, commercial: object, callback: object) => ({
    person_id: 'p1',
    purposes: [{ purpose: 'service', ...service }, { purpose: 'commercial', ...commercial }, { purpose: 'callback', ...callback }],
  });

  it('shows which calls the person can get before one is placed, and leaves the choice of another to them', async () => {
    const user = userEvent.setup();
    const requests = mockFetch({
      'GET /api/auth/me': caller,
      'GET /api/calls': [],
      'GET /api/calls/check': checks({ open: false, reason: 'no_relationship' }, { open: true }, { open: false, reason: 'no_recent_inbound' }),
    });
    const dialog = await openDialog(user);
    expect(await within(dialog).findByText(en.calls.refusals.no_relationship)).toBeInTheDocument();
    expect(within(dialog).getByRole('radio', { name: new RegExp(en.calls.purposes.service) })).toBeDisabled();
    expect(within(dialog).getByRole('radio', { name: new RegExp(en.calls.purposes.commercial) })).not.toBeChecked();
    expect(within(dialog).getByRole('button', { name: en.calls.place.submit })).toBeDisabled();
    await user.click(within(dialog).getByRole('radio', { name: new RegExp(en.calls.purposes.commercial) }));
    expect(within(dialog).getByRole('button', { name: en.calls.place.submit })).toBeEnabled();
    expect(requests.filter((r) => r.method === 'POST' && r.path === '/api/calls')).toEqual([]);
  });

  it('a person called a short while ago cannot be called until the gap is over, and it says when', async () => {
    const user = userEvent.setup();
    const from = '2030-01-05T10:20:00Z';
    const gap = { open: false, reason: 'attempt_gap', from };
    mockFetch({ 'GET /api/auth/me': caller, 'GET /api/calls': [], 'GET /api/calls/check': checks(gap, gap, gap) });
    const dialog = await openDialog(user);
    expect(await within(dialog).findByText(i18n.t('calls.place.from', { at: formatWhen(from) }))).toBeInTheDocument();
    expect(within(dialog).queryByRole('radio')).toBeNull();
    expect(within(dialog).getByRole('button', { name: en.calls.place.submit })).toBeDisabled();
  });

  it('a number nobody holds asks for the name before the call', async () => {
    const user = userEvent.setup();
    mockFetch({
      'GET /api/auth/me': caller,
      'GET /api/calls': [],
      'GET /api/calls/check': withStatus(404, { code: 'NOT_FOUND', message: 'no such person', details: {} }),
    });
    const dialog = await openDialog(user);
    expect(await within(dialog).findByText(en.calls.place.stranger)).toBeInTheDocument();
  });

  it('says why a call never left instead of saying that it rings', async () => {
    const user = userEvent.setup();
    const failed = (detail: string) => ({
      call: { ...call, end_cause: { cause: 'failed', detail }, outcome: null, answered_at: null, duration_s: null },
      turns: [],
    });
    mockFetch({
      'GET /api/auth/me': caller,
      'GET /api/calls': [],
      'POST /api/calls': failed('permanent: netgsm: the PBX trunk is not set'),
    });
    renderAt('/calls');
    await user.click(await screen.findByRole('button', { name: en.calls.place.open }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(en.calls.place.target), '05321234567');
    await user.type(within(dialog).getByLabelText(en.calls.place.extension), '101');
    await user.click(within(dialog).getByRole('button', { name: en.calls.place.submit }));
    expect(
      await within(dialog).findByText(i18n.t('calls.place.failed', { reason: en.calls.failures.noNumber })),
    ).toBeInTheDocument();
    expect(screen.queryByText(en.calls.place.placed)).toBeNull();
  });

  it('reads the failure line of a call', () => {
    expect(failureText(i18n.t, 'auth: netgsm: refused')).toBe(en.calls.failures.auth);
    expect(failureText(i18n.t, 'throttle: netgsm')).toBe(en.calls.failures.throttle);
    expect(failureText(i18n.t, 'permanent: netgsm: odd: thing')).toBe('odd: thing');
    expect(failureText(i18n.t, 'permanent: pbx: the call was not started')).toBe(
      en.calls.failures.notStarted,
    );
    expect(
      failureText(i18n.t, 'permanent: netgsm: Netsantral refused the linkup: No registration Or Busy'),
    ).toBe(en.calls.failures.notStarted);
    expect(failureText(i18n.t, undefined)).toBe(en.calls.causes.failed);
  });

  it('asks for the calls permission instead of listing', async () => {
    mockFetch({ 'GET /api/auth/me': noCalls });
    renderAt('/calls');
    expect(await screen.findByText(en.calls.noPermission)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: en.calls.place.open })).toBeNull();
  });
});
