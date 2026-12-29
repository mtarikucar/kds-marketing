import { describe, expect, it } from 'vitest';
import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import tr from '@/i18n/tr.json';
import { me, members, repMe, roles } from '@/test/fixtures';
import { mockFetch, renderAt } from '@/test/render';

describe('TeamPage', () => {
  it('lists the members', async () => {
    mockFetch({ 'GET /api/auth/me': me, 'GET /api/team': members, 'GET /api/roles': roles });
    renderAt('/users');
    expect(await screen.findByRole('heading', { level: 1, name: tr.nav.users })).toBeInTheDocument();
    expect(screen.getByRole('heading', { level: 2, name: tr.team.members })).toBeInTheDocument();
    expect(await screen.findByText('invitee@alpha.example')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: tr.team.invite })).toBeInTheDocument();
  });
});

describe('TeamPage invite dialog', () => {
  it('shows the one-time invite link with a copy button', async () => {
    const user = userEvent.setup();
    const calls = mockFetch({
      'GET /api/auth/me': me,
      'GET /api/team': members,
      'GET /api/roles': roles,
      'POST /api/team/invites': {
        membership_id: '0190a000-0000-7000-8000-000000000005',
        invite_token: 'ornek-davet-jetonu',
        expires_at: '2026-10-29T10:00:00Z',
      },
    });
    renderAt('/team');
    await user.click(await screen.findByRole('button', { name: tr.team.invite }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(tr.fields.email, { exact: false }), 'new@alpha.example');
    await user.click(within(dialog).getByRole('button', { name: tr.team.dialog.submit }));

    expect(
      await within(dialog).findByDisplayValue(`${window.location.origin}/invite/ornek-davet-jetonu`),
    ).toBeInTheDocument();
    expect(within(dialog).getByText(tr.team.dialog.linkWarning)).toBeInTheDocument();
    expect(within(dialog).getByRole('button', { name: tr.common.copy })).toBeInTheDocument();
    const post = calls.find((c) => c.method === 'POST');
    // The fixture roles have no "rep", so the default is the first role the server listed.
    expect(post?.body).toEqual({ email: 'new@alpha.example', role_key: 'owner' });

    // While the link is shown, only the explicit Close button closes the dialog.
    await user.keyboard('{Escape}');
    fireEvent.pointerDown(document.body);
    expect(screen.getByRole('dialog')).toBeInTheDocument();
    expect(within(dialog).getAllByRole('button', { name: tr.common.close })).toHaveLength(1);
    await user.click(within(dialog).getByRole('button', { name: tr.common.close }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
  });
});


it('offers an invitation from the empty team state only to managers', async () => {
  mockFetch({ 'GET /api/auth/me': me, 'GET /api/team': [], 'GET /api/roles': roles });
  const view = renderAt('/team');
  await screen.findByText(tr.team.empty);
  await waitFor(() => expect(screen.getByRole('button', { name: tr.team.invite })).toBeEnabled());
  await userEvent.click(screen.getByRole('button', { name: tr.team.invite }));
  expect(await screen.findByRole('dialog')).toBeVisible();
  view.unmount();
  mockFetch({ 'GET /api/auth/me': repMe, 'GET /api/team': [], 'GET /api/roles': roles });
  renderAt('/team');
  await screen.findByText(tr.team.empty);
  expect(screen.queryByRole('button', { name: tr.team.invite })).not.toBeInTheDocument();
});
