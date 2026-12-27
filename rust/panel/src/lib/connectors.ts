import type { ConnectorHealth, CredentialKind, KindKey, Provider } from '@/api/types';

// The connector rules the panel needs to offer only what the server accepts, mirrored from
// `jt_connector::provider_for_kind` and `jt_app::usecases::connector`. The server checks again.

/** The capability kinds each provider serves, in the order the connect page lists them. */
export const PROVIDER_KINDS: Record<Provider, readonly KindKey[]> = {
  meta: ['facebook_page', 'instagram', 'instagram_dm', 'messenger', 'whatsapp_cloud', 'meta_ads', 'review_facebook'],
  netgsm: ['sms_line', 'netgsm_pbx', 'netsipp_pbx'],
  x: ['x', 'x_ads'],
  mail: ['mailbox'],
  tiktok: ['tiktok', 'tiktok_dm', 'tiktok_ads'],
  linkedin: ['linkedin_member', 'linkedin_page', 'linkedin_ads'],
  google: ['google_ads'],
  telegram: ['telegram'],
  verimor: ['verimor_pbx'],
};

/**
 * Kinds a provider serves that cannot be connected yet: no sign-in finds an asset of them and
 * nothing ingests their events (Facebook comments have no comment ingestion), so the connect page
 * does not offer them and a declared one has no connect action.
 */
export const NOT_CONNECTABLE: readonly KindKey[] = ['review_facebook'];

/** Whether `kind` can be connected here: a provider serves it and it is not [`NOT_CONNECTABLE`]. */
export function isConnectable(kind: string): boolean {
  return providerOf(kind) !== null && !(NOT_CONNECTABLE as readonly string[]).includes(kind);
}

/** The kinds the connect page offers for `provider`, in its order. */
export function connectableKinds(provider: Provider): readonly KindKey[] {
  return PROVIDER_KINDS[provider].filter(isConnectable);
}

/** A provider's name as shown (brand names, the same in every language). */
export const PROVIDER_NAMES: Record<Provider, string> = {
  meta: 'Meta',
  netgsm: 'NetGSM',
  x: 'X',
  mail: 'Email',
  tiktok: 'TikTok',
  linkedin: 'LinkedIn',
  google: 'Google',
  telegram: 'Telegram',
  verimor: 'Verimor',
};

/** The provider that serves `kind`, or `null` for a kind none serves yet. */
export function providerOf(kind: string): Provider | null {
  for (const provider of Object.keys(PROVIDER_KINDS) as Provider[]) {
    if ((PROVIDER_KINDS[provider] as readonly string[]).includes(kind)) return provider;
  }
  return null;
}

/** Meta, X, TikTok, LinkedIn and Google kinds connect by signing in at the provider (OAuth). */
export function connectsByOAuth(kind: string): boolean {
  const provider = providerOf(kind);
  return provider !== null && ['meta', 'x', 'tiktok', 'linkedin', 'google'].includes(provider);
}

/** The cloud PBX kinds a rep's calls go over (`jt_connector::PBX_KINDS`). */
export const PBX_KINDS = ['netgsm_pbx', 'netsipp_pbx', 'verimor_pbx'] as const satisfies readonly KindKey[];

export function isPbx(kind: string): boolean {
  return (PBX_KINDS as readonly string[]).includes(kind);
}

/** The credentials a NetGSM kind takes by hand, or `null` for any other kind. */
export function netgsmCredentialKind(kind: string): Extract<CredentialKind, 'netgsm_sms' | 'netgsm_pbx'> | null {
  if (kind === 'sms_line') return 'netgsm_sms';
  if (kind === 'netgsm_pbx') return 'netgsm_pbx';
  return null;
}

/** A pasted Page or WhatsApp token needs the id of its page or phone number. */
export function tokenNeedsExternalId(kind: string): boolean {
  return kind === 'facebook_page' || kind === 'whatsapp_cloud';
}

/**
 * Who keeps a connection's access alive past its expiry, as the server's hourly renewal does it
 * (`jt_app::usecases::jobs::due_for_refresh`):
 * - `self`: X and TikTok, renewed every run whatever the expiry (their refresh tokens outlive the
 *   hours-long access tokens; TikTok's lasts a year, then TikTok asks for a new sign-in; TikTok's
 *   direct messages, `tiktok_dm`, alike: a one-day access token, a year-long refresh token);
 * - `person`: a WhatsApp number connected through the WhatsApp Business app's sign-in, whose
 *   token is never renewed: a person signs in again when it ends; and an Instagram account
 *   connected through Instagram Unified Login (its asset's `login`), alike;
 * - `tries`: any other kind, renewed in the week before its expiry when the provider gives a way
 *   to (a LinkedIn grant may have none); when it cannot be, the capability asks to be reconnected.
 */
export type Renewal = 'self' | 'person' | 'tries';

export function renewalOf(kind: string, onboarding?: unknown, login?: unknown): Renewal {
  const provider = providerOf(kind);
  if (provider === 'x' || provider === 'tiktok') return 'self';
  if (kind === 'whatsapp_cloud' && onboarding === 'whatsapp_business_app') return 'person';
  if (provider === 'meta' && login === 'instagram_unified') return 'person';
  return 'tries';
}

/** How soon an expiring token is flagged. */
export const TOKEN_WARNING_DAYS = 7;

/** A connector's health, as the badge shows it, most pressing first. */
export type HealthView =
  | { kind: 'reconnect' }
  | { kind: 'expired' }
  | { kind: 'expiresSoon'; at: string }
  | { kind: 'failed'; at: string; errorKind: string | null; reason: string | null }
  | { kind: 'ok'; at: string }
  | { kind: 'never' };

export function healthView(health: ConnectorHealth, now: Date = new Date()): HealthView {
  // A probe of the account says nothing of its messages: a grant without them needs a new sign-in.
  if (health.reconnect_required || health.messages === 'reconnect') return { kind: 'reconnect' };
  // X's and TikTok's access tokens live hours and are renewed every hour: their end is no warning.
  if (health.token_expires_at && renewalOf(health.kind_key) !== 'self') {
    const left = new Date(health.token_expires_at).getTime() - now.getTime();
    if (left <= 0) return { kind: 'expired' };
    if (left <= TOKEN_WARNING_DAYS * 86_400_000) return { kind: 'expiresSoon', at: health.token_expires_at };
  }
  if (health.last_probe_at && health.ok === false) {
    return { kind: 'failed', at: health.last_probe_at, errorKind: health.error_kind, reason: health.reason ?? null };
  }
  if (health.last_probe_at && health.ok) return { kind: 'ok', at: health.last_probe_at };
  return { kind: 'never' };
}

/** The `jt_connector::ConnectorError` kinds the panel names (`unknown`: the outcome is not known). */
export const ERROR_KINDS = ['auth', 'permission', 'throttle', 'transient', 'unknown', 'permanent'] as const;
export type ErrorKind = (typeof ERROR_KINDS)[number];

export function isErrorKind(value: unknown): value is ErrorKind {
  return typeof value === 'string' && (ERROR_KINDS as readonly string[]).includes(value);
}

/** Kinds reached over MCP with an address and a bearer token: a tool of the workspace's own, its shop. */
export const MCP_KINDS: readonly string[] = ['tool_mcp', 'shop_mcp'];

/** Whether `kind` is reached over MCP ([`MCP_KINDS`]). */
export function isMcpKind(kind: string): boolean {
  return MCP_KINDS.includes(kind);
}

/** Whether a saved connection of `kind` takes credentials or a sign-in here (to connect or edit them). */
export function hasConnectionForm(kind: string): boolean {
  return isConnectable(kind) || isMcpKind(kind);
}
