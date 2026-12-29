import { describe, expect, it } from 'vitest';
import { screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import { mockFetch, renderAt, withStatus } from '@/test/render';

const UNVERIFIED = withStatus(403, {
  code: 'FORBIDDEN',
  message: 'the email address is not verified yet',
  details: { reason: 'email_unverified' },
});

describe('email verification', () => {
  it('shows the inbox to check after registering, with the resend waiting out the cooldown', async () => {
    const calls = mockFetch({
      'POST /api/auth/register': withStatus(202, { verification_sent: true, email: 'new@example.com' }),
    });
    const user = userEvent.setup();
    renderAt('/register');
    await user.type(await screen.findByLabelText(en.fields.display_name, { exact: false }), 'New');
    await user.type(screen.getByLabelText(en.fields.workspace_name, { exact: false }), 'Acme');
    await user.type(screen.getByLabelText(en.fields.email, { exact: false }), 'new@example.com');
    await user.type(screen.getByLabelText(en.fields.password, { exact: false, selector: 'input' }), 'yeterince-uzun-parola');
    await user.click(screen.getByRole('button', { name: en.register.submit }));
    expect(await screen.findByText(en.verifyEmail.checkTitle)).toBeInTheDocument();
    expect(screen.getByText('new@example.com')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Resend/ })).toBeDisabled();
    const post = calls.find((c) => c.path === '/api/auth/register');
    expect(post?.body).toMatchObject({ email: 'new@example.com' });
  });

  it('offers to resend the link when an unverified account signs in', async () => {
    const calls = mockFetch({
      'POST /api/auth/login': UNVERIFIED,
      'POST /api/auth/resend-verification': null,
    });
    const user = userEvent.setup();
    renderAt('/login');
    await user.type(await screen.findByLabelText(en.fields.email, { exact: false }), 'new@example.com');
    await user.type(screen.getByLabelText(en.fields.password, { exact: false, selector: 'input' }), 'yeterince-uzun-parola');
    await user.click(screen.getByRole('button', { name: en.login.submit }));
    await user.click(await screen.findByRole('button', { name: en.verifyEmail.resend }));
    const resend = calls.find((c) => c.path === '/api/auth/resend-verification');
    expect(resend?.body).toEqual({ email: 'new@example.com' });
    expect(await screen.findByRole('button', { name: /Resend/ })).toBeDisabled();
  });

  it('opens the link once and signs the person in', async () => {
    const calls = mockFetch({
      'POST /api/auth/verify-email': {
        user_id: 'u1',
        email: 'new@example.com',
        display_name: 'New',
        current_workspace: null,
        memberships: [],
      },
    });
    renderAt('/verify-email?token=abc');
    await waitFor(() => expect(calls.some((c) => c.path === '/api/auth/verify-email')).toBe(true));
    expect(calls.filter((c) => c.path === '/api/auth/verify-email')).toEqual([
      expect.objectContaining({ method: 'POST', body: { token: 'abc' } }),
    ]);
  });

  it('says so when the link is invalid or expired', async () => {
    mockFetch({
      'POST /api/auth/verify-email': withStatus(422, {
        code: 'VALIDATION',
        message: 'the verification link is invalid or has expired',
        details: { field: 'token' },
      }),
    });
    renderAt('/verify-email?token=old');
    expect(await screen.findByText(en.verifyEmail.invalidLink)).toBeInTheDocument();
  });

  it('sends a verified email to sign in', async () => {
    mockFetch({ 'POST /api/auth/verify-email': null });
    renderAt('/verify-email?token=used');
    expect(await screen.findByText(en.verifyEmail.already)).toBeInTheDocument();
  });
});
