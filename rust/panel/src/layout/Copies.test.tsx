import { describe, expect, it } from 'vitest';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import type { ModuleCopy } from '@/api/copies';
import type { MeOut } from '@/api/types';
import { WS_ID, me as someone, workspace } from '@/test/fixtures';
import { mockFetch, renderAt, type FetchRoutes } from '@/test/render';

// The installations of a module (docs/adr/0007): seen under it in the menu, entered from there,
// opened and taken away from the business.

const C = en.copies;
const me: MeOut = { ...someone, memberships: someone.memberships.map((m) => ({ ...m, permissions: [...m.permissions, 'outreach.work'] })) };
const ROOM = '0190a000-0000-7000-8000-0000000000aa';
const copy: ModuleCopy = {
  copy_id: 'outreach-copy-1', module_id: 'outreach', name: 'Abroad', business_name: 'Alfa', address: '/m/outreach-copy-1',
  workspace_id: ROOM, opened_at: '2027-01-01T08:00:00Z',
};
const inRoom: MeOut = {
  ...me, current_workspace: ROOM,
  memberships: [...me.memberships, { ...me.memberships[0], workspace_id: ROOM, workspace_name: 'Abroad', copy_of: 'outreach' }],
};
const LIST = 'GET /api/workspace/copies';
const show = (extra: FetchRoutes = {}) => mockFetch({ 'GET /api/auth/me': me, 'GET /api/workspace': workspace, [LIST]: { copies: [copy] }, ...extra });
const list = () => screen.findByRole('list', { name: 'Copies of Campaigns' });

describe('copies of a module', () => {
  it('moves this tab into a copy and back, and keeps the business in every call about copies', async () => {
    const user = userEvent.setup();
    const routes = { 'GET /api/auth/me': me as MeOut, 'GET /api/workspace': workspace, [LIST]: { copies: [copy] } };
    const calls = mockFetch(routes);
    renderAt('/outreach');
    const rows = within(await list()).getAllByRole('button').map((b) => b.textContent);
    expect(rows).toEqual([C.main, 'Abroad', C.manage]);
    routes['GET /api/auth/me'] = inRoom;
    await user.click(within(await list()).getByRole('button', { name: 'Abroad' }));
    await waitFor(async () => expect(within(await list()).getByRole('button', { name: 'Abroad' })).toHaveAttribute('aria-current', 'true'));
    expect(calls.filter((c) => c.path === '/api/auth/me').at(-1)?.headers.get('X-Jeeta-Workspace')).toBe(ROOM);
    // What runs the business itself is not offered there, nor one more business to choose.
    expect(screen.queryByRole('link', { name: en.nav.showcase })).not.toBeInTheDocument();
    expect(screen.queryByRole('combobox', { name: en.shell.switchWorkspace })).not.toBeInTheDocument();
    await waitFor(() => expect(calls.filter((c) => c.path === '/api/workspace/copies').length).toBeGreaterThan(1));
    for (const c of calls.filter((c) => c.path === '/api/workspace/copies')) expect(c.headers.get('X-Jeeta-Workspace')).toBe(WS_ID);
    routes['GET /api/auth/me'] = me;
    await user.click(within(await list()).getByRole('button', { name: C.main }));
    expect(await screen.findByRole('link', { name: en.nav.showcase })).toBeInTheDocument();
  });

  it('opens one more by its name', async () => {
    const user = userEvent.setup();
    const calls = show({ [LIST]: { copies: [] }, 'POST /api/workspace/modules/outreach/copies': copy });
    renderAt('/outreach');
    await user.click(await screen.findByRole('button', { name: C.add }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(C.newName), 'Abroad');
    await user.click(within(dialog).getByRole('button', { name: C.create }));
    await waitFor(() => expect(calls.filter((c) => c.path === '/api/auth/me').at(-1)?.headers.get('X-Jeeta-Workspace')).toBe(ROOM));
    expect(calls.find((c) => c.method === 'POST' && c.path.endsWith('/copies'))?.body).toEqual({ name: 'Abroad' });
  });

  it('takes one away after asking, and puts one back', async () => {
    const user = userEvent.setup();
    const gone = { ...copy, copy_id: 'outreach-copy-2', name: 'Old', closed_at: '2027-01-01T09:00:00Z', kept_until: '2027-01-31T09:00:00Z' };
    const calls = show({
      [LIST]: { copies: [copy, gone] },
      'DELETE /api/workspace/copies/outreach-copy-1': copy, 'PUT /api/workspace/copies/outreach-copy-2': gone,
    });
    renderAt('/outreach');
    expect(within(await list()).queryByText('Old')).not.toBeInTheDocument();
    await user.click(within(await list()).getByRole('button', { name: C.manage }));
    await user.click(await screen.findByRole('button', { name: C.restore }));
    await waitFor(() => expect(calls.some((c) => c.method === 'PUT')).toBe(true));
    await user.click(screen.getByRole('button', { name: 'Take away Abroad' }));
    expect(calls.some((c) => c.method === 'DELETE')).toBe(false);
    await user.click(within(await screen.findByRole('dialog', { name: 'Take away Abroad' })).getByRole('button', { name: C.remove }));
    await waitFor(() => expect(calls.some((c) => c.method === 'DELETE')).toBe(true));
  });

  it('offers nothing to a member who may not open one, while there is none', async () => {
    const reader = { ...me, memberships: [{ ...me.memberships[0], permissions: me.memberships[0].permissions.filter((p) => p !== 'capabilities.manage') }] };
    const calls = show({ 'GET /api/auth/me': reader, [LIST]: { copies: [] } });
    renderAt('/outreach');
    await waitFor(() => expect(calls.some((c) => c.path === '/api/workspace/copies')).toBe(true));
    expect(screen.queryByRole('button', { name: C.add })).not.toBeInTheDocument();
  });
});
