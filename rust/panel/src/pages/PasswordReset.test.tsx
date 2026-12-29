import { describe, expect, it } from 'vitest';
import { screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import en from '@/i18n/en.json';
import { mockFetch, renderAt, withStatus } from '@/test/render';

const NEW_PASSWORD = 'yeni-parola-123';

describe('forgot password', () => {
  it('is linked from the sign-in page', async () => {
    mockFetch({});
    const user = userEvent.setup();
    renderAt('/login');
    await user.click(await screen.findByRole('link', { name: en.login.forgotLink }));
    expect(await screen.findByRole('heading', { level: 1, name: en.passwordReset.forgotTitle })).toBeInTheDocument();
  });

  it('asks for a reset link and says it was sent', async () => {
    const calls = mockFetch({ 'POST /api/auth/forgot-password': null });
    const user = userEvent.setup();
    renderAt('/forgot-password');
    await user.type(await screen.findByLabelText(en.fields.email, { exact: false }), 'owner@example.com');
    await user.click(screen.getByRole('button', { name: en.passwordReset.forgotSubmit }));
    expect(
      await screen.findByText(en.passwordReset.sent.replace('{{email}}', 'owner@example.com')),
    ).toBeInTheDocument();
    const post = calls.find((c) => c.method === 'POST');
    expect(post?.body).toEqual({ email: 'owner@example.com' });
  });

  it('says so when the server cannot mail', async () => {
    mockFetch({
      'POST /api/auth/forgot-password': withStatus(503, {
        code: 'UPSTREAM_UNAVAILABLE',
        message: 'password reset by email is not available',
        details: {},
      }),
    });
    const user = userEvent.setup();
    renderAt('/forgot-password');
    await user.type(await screen.findByLabelText(en.fields.email, { exact: false }), 'owner@example.com');
    await user.click(screen.getByRole('button', { name: en.passwordReset.forgotSubmit }));
    expect(await screen.findByText(en.passwordReset.unavailable)).toBeInTheDocument();
  });
});

describe('reset password', () => {
  it('sets the new password with the link token', async () => {
    const calls = mockFetch({ 'POST /api/auth/reset-password': null });
    const user = userEvent.setup();
    renderAt('/reset-password?token=tok-123');
    await user.type(
      await screen.findByLabelText(en.passwordReset.newPassword, { exact: false, selector: 'input' }),
      NEW_PASSWORD,
    );
    await user.type(
      screen.getByLabelText(en.passwordReset.confirmPassword, { exact: false, selector: 'input' }),
      NEW_PASSWORD,
    );
    await user.click(screen.getByRole('button', { name: en.passwordReset.resetSubmit }));
    expect(await screen.findByText(en.passwordReset.done)).toBeInTheDocument();
    const post = calls.find((c) => c.method === 'POST');
    expect(post?.body).toEqual({ token: 'tok-123', password: NEW_PASSWORD });
  });

  it('refuses two different passwords without asking the server', async () => {
    const calls = mockFetch({});
    const user = userEvent.setup();
    renderAt('/reset-password?token=tok-123');
    await user.type(
      await screen.findByLabelText(en.passwordReset.newPassword, { exact: false, selector: 'input' }),
      NEW_PASSWORD,
    );
    await user.type(
      screen.getByLabelText(en.passwordReset.confirmPassword, { exact: false, selector: 'input' }),
      `${NEW_PASSWORD}x`,
    );
    await user.click(screen.getByRole('button', { name: en.passwordReset.resetSubmit }));
    expect(await screen.findByText(en.passwordReset.mismatch)).toBeInTheDocument();
    expect(calls.filter((c) => c.method === 'POST')).toEqual([]);
  });

  it('explains an expired link and offers a new one', async () => {
    mockFetch({
      'POST /api/auth/reset-password': withStatus(422, {
        code: 'VALIDATION',
        message: 'the reset link is invalid or has expired',
        details: { field: 'token' },
      }),
    });
    const user = userEvent.setup();
    renderAt('/reset-password?token=old');
    await user.type(
      await screen.findByLabelText(en.passwordReset.newPassword, { exact: false, selector: 'input' }),
      NEW_PASSWORD,
    );
    await user.type(
      screen.getByLabelText(en.passwordReset.confirmPassword, { exact: false, selector: 'input' }),
      NEW_PASSWORD,
    );
    await user.click(screen.getByRole('button', { name: en.passwordReset.resetSubmit }));
    expect(await screen.findByText(en.passwordReset.invalidLink)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: en.passwordReset.requestNew })).toHaveAttribute('href', '/forgot-password');
  });

  it('shows a link without a token as invalid', async () => {
    mockFetch({});
    renderAt('/reset-password');
    expect(await screen.findByText(en.passwordReset.invalidLink)).toBeInTheDocument();
  });
});
