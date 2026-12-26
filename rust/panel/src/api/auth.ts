import { request } from './client';
import type { MeOut } from './types';

export interface RegisterInput {
  email: string;
  password: string;
  display_name: string;
  workspace_name: string;
}

export interface LoginInput {
  email: string;
  password: string;
  /** From the person's app, or a recovery code, once the server asked for one. */
  code?: string;
}

/** What registering answers when the email must be verified first: nobody is signed in yet. */
export interface VerificationSent {
  verification_sent: true;
  email: string;
}

/**
 * `POST /api/auth/register`: creates the user and their first workspace. Signs them in (`201`
 * with the user), or, where the server verifies emails, mails a link and signs nobody in (`202`
 * with {@link VerificationSent}).
 */
export function register(input: RegisterInput & { lang?: string }): Promise<MeOut | VerificationSent> {
  return request('POST', '/api/auth/register', { body: input, redirectOn401: false });
}

export function isVerificationSent(out: MeOut | VerificationSent): out is VerificationSent {
  return 'verification_sent' in out && out.verification_sent === true;
}

/**
 * `POST /api/auth/verify-email`: opens the mailed link. Signs the person in (the user), or
 * `undefined` when the email was verified already. An unknown or expired link is a 422 with
 * `details.field = "token"`.
 */
export function verifyEmail(token: string): Promise<MeOut | undefined> {
  return request('POST', '/api/auth/verify-email', { body: { token }, redirectOn401: false });
}

/** `POST /api/auth/resend-verification`: mails a fresh link if one is waiting; answered alike. */
export function resendVerification(input: { email: string; lang?: string }): Promise<void> {
  return request('POST', '/api/auth/resend-verification', { body: input, redirectOn401: false });
}

/**
 * `POST /api/auth/login`. A wrong email or password is a 401 the form shows itself; where the
 * person signs in in two steps, a 403 with `details.reason` `two_step_required`,
 * `two_step_wrong` or `two_step_locked`.
 */
export function login(input: LoginInput): Promise<MeOut> {
  return request('POST', '/api/auth/login', { body: input, redirectOn401: false });
}

/** `POST /api/auth/logout`. */
export function logout(): Promise<void> {
  return request('POST', '/api/auth/logout', { redirectOn401: false });
}

/** `GET /api/auth/me`. With `redirectOn401: false`, a visitor is a 401 the caller handles. */
export function me(options: { redirectOn401?: boolean } = {}): Promise<MeOut> {
  return request('GET', '/api/auth/me', { redirectOn401: options.redirectOn401 });
}

/** `POST /api/auth/switch-workspace`. */
export function switchWorkspace(workspaceId: string): Promise<MeOut> {
  return request('POST', '/api/auth/switch-workspace', { body: { workspace_id: workspaceId } });
}

export interface ForgotPasswordInput {
  email: string;
  /** The panel's language: the reset mail is written in it. */
  lang?: string;
}

export interface ResetPasswordInput {
  token: string;
  password: string;
}

/**
 * `POST /api/auth/forgot-password`: mails a reset link if the email is registered. The answer is
 * the same either way; a server without an account mailbox answers 503 `UPSTREAM_UNAVAILABLE`.
 */
export function forgotPassword(input: ForgotPasswordInput): Promise<void> {
  return request('POST', '/api/auth/forgot-password', { body: input, redirectOn401: false });
}

/**
 * `POST /api/auth/reset-password`: sets the new password with the link's token and ends every
 * session of the user. An unknown, expired or spent link is a 422 with `details.field = "token"`.
 */
export function resetPassword(input: ResetPasswordInput): Promise<void> {
  return request('POST', '/api/auth/reset-password', { body: input, redirectOn401: false });
}

export interface TwoStepOut { on: boolean; recovery_left: number }
/** The secret, shown once: `uri` for the square the app reads. */
export interface TwoStepStartOut { secret: string; uri: string }

/** `/api/auth/two-step`: the signed-in person's own second step. */
export const getTwoStep = () => request<TwoStepOut>('GET', '/api/auth/two-step');
export const startTwoStep = () => request<TwoStepStartOut>('POST', '/api/auth/two-step');
/** A wrong code is a 422 with `details.field = "code"`. The recovery codes are shown once. */
export const confirmTwoStep = (code: string) => request<{ recovery_codes: string[] }>('POST', '/api/auth/two-step/confirm', { body: { code } });
export const stopTwoStep = (code: string) => request<TwoStepOut>('POST', '/api/auth/two-step/off', { body: { code } });
