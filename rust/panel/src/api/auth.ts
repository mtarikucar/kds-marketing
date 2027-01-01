import { request } from './client';
import { setTabWorkspace, tabWorkspace } from './tab';
import type { MeOut } from './types';

/** `me`, with its workspace kept as this tab's. */
function inThisTab<T extends MeOut | undefined>(me: T): T {
  if (me) setTabWorkspace(me.current_workspace);
  return me;
}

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
export async function register(input: RegisterInput): Promise<MeOut | VerificationSent> {
  const out = await request<MeOut | VerificationSent>('POST', '/api/auth/register', { body: input, redirectOn401: false });
  return isVerificationSent(out) ? out : inThisTab(out);
}

export function isVerificationSent(out: MeOut | VerificationSent): out is VerificationSent {
  return 'verification_sent' in out && out.verification_sent === true;
}

/**
 * `POST /api/auth/verify-email`: opens the mailed link. Signs the person in (the user), or
 * `undefined` when the email was verified already. An unknown or expired link is a 422 with
 * `details.field = "token"`.
 */
export async function verifyEmail(token: string): Promise<MeOut | undefined> {
  return inThisTab(await request<MeOut | undefined>('POST', '/api/auth/verify-email', { body: { token }, redirectOn401: false }));
}

/** `POST /api/auth/resend-verification`: mails a fresh link if one is waiting; answered alike. */
export function resendVerification(input: { email: string }): Promise<void> {
  return request('POST', '/api/auth/resend-verification', { body: input, redirectOn401: false });
}

/**
 * `POST /api/auth/login`. A wrong email or password is a 401 the form shows itself; where the
 * person signs in in two steps, a 403 with `details.reason` `two_step_required`,
 * `two_step_wrong` or `two_step_locked`.
 */
export async function login(input: LoginInput): Promise<MeOut> {
  return inThisTab(await request<MeOut>('POST', '/api/auth/login', { body: input, redirectOn401: false }));
}

/** `POST /api/auth/logout`. */
export function logout(): Promise<void> {
  return request('POST', '/api/auth/logout', { redirectOn401: false });
}

/**
 * `GET /api/auth/me`, in this tab's workspace. One the person is no longer in is forgotten, and the
 * tab goes on in the session's. With `redirectOn401: false`, a visitor is a 401 the
 * caller handles.
 */
export async function me(options: { redirectOn401?: boolean } = {}): Promise<MeOut> {
  const read = () => request<MeOut>('GET', '/api/auth/me', { redirectOn401: options.redirectOn401 });
  let out = await read();
  if (!out.current_workspace && tabWorkspace()) {
    setTabWorkspace(null);
    out = await read();
  }
  return inThisTab(out);
}

/** `POST /api/auth/switch-workspace`: moves this tab, and where the next new tab starts. */
export async function switchWorkspace(workspaceId: string): Promise<MeOut> {
  return inThisTab(await request<MeOut>('POST', '/api/auth/switch-workspace', { body: { workspace_id: workspaceId } }));
}

/**
 * Moves this tab alone into `workspaceId`, a copy of a module or the business it is part of. One
 * taken away meanwhile leaves the tab where the session is.
 */
export function standIn(workspaceId: string): Promise<MeOut> {
  setTabWorkspace(workspaceId);
  return me();
}

export interface ForgotPasswordInput {
  email: string;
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
