import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { me, members, roles } from '@/test/fixtures';
import { mockFetch, renderAt, type FetchRoutes } from '@/test/render';
import { legacyModules } from '@/test/modules';
import { setup } from '@/test/setupPage';
import { PERMISSIONS } from '@/api/types';

const full = { ...me, memberships: [{ ...me.memberships[0], permissions: [...PERMISSIONS] }] };
const routes = (extra: FetchRoutes = {}): FetchRoutes => ({
  'GET /api/auth/me': full,
  'GET /api/workspace/modules': legacyModules,
  'GET /api/workspace/setup': setup,
  'PATCH /api/workspace/setup': setup,
  'GET /api/team': members,
  'GET /api/roles': roles,
  'GET /api/auth/two-step': { on: false, recovery_left: 0 },
  ...extra,
});

describe('the setup page', () => {
  it('says what is late, sends the welcome form and keeps what was said on the call', async () => {
    const user = userEvent.setup();
    const calls = mockFetch(routes({ 'PATCH /api/workspace/setup': { ...setup, link: '/tanisma/abc' } }));
    renderAt('/setup');
    expect(await screen.findByText(/past its day/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Send the form' }));
    expect(await screen.findByLabelText('Form link')).toHaveValue(`${window.location.origin}/tanisma/abc`);
    await user.keyboard('{Escape}');
    await user.click(screen.getByRole('button', { name: 'Write it down' }));
    await user.type(screen.getByLabelText(/What was said/), 'Haftada üç paylaşım');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(calls.some((c) => (c.body as { call?: { notes: string } } | undefined)?.call?.notes === 'Haftada üç paylaşım')).toBe(true));
  });

  it('writes whose an account is with what was ticked before, and closes only the unused connections', async () => {
    const user = userEvent.setup();
    const calls = mockFetch(routes({ 'DELETE /api/api-keys/key-1': null, 'DELETE /api/api-keys/key-2': null }));
    renderAt('/setup?tab=access');
    await user.click(await screen.findByRole('checkbox', { name: 'Has two admins' }));
    await waitFor(() => expect(calls.find((c) => c.method === 'PATCH')?.body).toEqual({ account: { capability_id: 'cap-1', two_admins: true, two_step: false, owner: null } }));
    expect(screen.getByText(/There is one manager/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Close 2 unused connections' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Close 2 unused connections' }));
    await waitFor(() => expect(calls.filter((c) => c.method === 'DELETE').map((c) => c.path)).toEqual(['/api/api-keys/key-1', '/api/api-keys/key-2']));
  });

  it('turns the second step on with the app’s code and shows the recovery codes once', async () => {
    const user = userEvent.setup();
    mockFetch(routes({
      'POST /api/auth/two-step': { secret: 'ABCDEFGH', uri: 'otpauth://totp/Jeeta?secret=ABCDEFGH' },
      'POST /api/auth/two-step/confirm': { recovery_codes: ['aaaa-bbbb', 'cccc-dddd'] },
    }));
    renderAt('/setup?tab=access');
    await user.click(await screen.findByRole('button', { name: 'Turn on' }));
    await user.type(await screen.findByRole('textbox', { name: /code/i }), '123456');
    await user.click(screen.getByRole('button', { name: 'Confirm' }));
    expect(await screen.findByText('aaaa-bbbb')).toBeInTheDocument();
  });

  it('erases a person only after being asked again', async () => {
    const user = userEvent.setup();
    const calls = mockFetch(routes({ 'POST /api/workspace/requests/req-1/close': { ...setup, requests: [] } }));
    renderAt('/setup?tab=data');
    await user.click(await screen.findByRole('button', { name: 'Delete the person and close' }));
    expect(calls.some((c) => c.method === 'POST')).toBe(false);
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Delete the person and close' }));
    expect(await screen.findByText('No request is waiting')).toBeInTheDocument();
    expect(calls.find((c) => c.method === 'POST')?.body).toEqual({ erase: true });
  });

  it('shows someone who cannot run the business nothing to change', async () => {
    mockFetch(routes({ 'GET /api/auth/me': { ...full, memberships: [{ ...full.memberships[0], permissions: ['workspace.read'] }] } }));
    renderAt('/setup');
    await screen.findByText('Fill in the welcome form');
    expect(screen.queryByRole('button', { name: 'Send the form' })).toBeNull();
    expect(screen.queryByRole('tab', { name: 'Handover' })).toBeNull();
    expect(screen.queryByRole('tab', { name: /Personal data/ })).toBeNull();
  });
});
