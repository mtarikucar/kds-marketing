import { describe, expect, it } from 'vitest';
import i18n from '@/i18n/config';
import en from '@/i18n/en.json';
import { ApiError } from '@/api/client';
import { callbackErrorMessage, errorMessage, oauthProviderErrorMessage } from './errors';

const t = i18n.t.bind(i18n);

describe('the TikTok direct messages refusals', () => {
  it('says what TikTok allows, in the panel words', () => {
    expect(errorMessage(t, new ApiError('FORBIDDEN', 'x', { reason: 'tiktok_no_customer_message' }, 403))).toBe(
      en.inbox.fence.tiktok_no_customer_message,
    );
    expect(errorMessage(t, new ApiError('FORBIDDEN', 'x', { reason: 'tiktok_message_limit' }, 403))).toBe(
      en.inbox.fence.tiktok_message_limit,
    );
    expect(
      errorMessage(t, new ApiError('VALIDATION', 'x', { field: 'text', reason: 'text_too_long_for_channel' }, 422)),
    ).toBe(en.inbox.fence.text_too_long_for_channel);
    expect(
      errorMessage(
        t,
        new ApiError('CONFLICT', 'x', { reason: 'provider_app_not_configured', provider: 'tiktok', app: 'tiktok_dm' }, 409),
      ),
    ).toBe(en.errors.providerAppMissingTiktokDm);
  });
});

describe('errorMessage', () => {
  it('uses the panel copy for each code, never the server message', () => {
    expect(errorMessage(t, new ApiError('FORBIDDEN', 'forbidden', {}, 403))).toBe(en.errors.FORBIDDEN);
    expect(errorMessage(t, new ApiError('NETWORK', 'Failed to fetch', {}, 0))).toBe(en.errors.NETWORK);
    expect(
      errorMessage(t, new ApiError('UPSTREAM_UNAVAILABLE', 'x', { provider: 'meta', retryable: true }, 503)),
    ).toBe(en.errors.UPSTREAM_UNAVAILABLE);
    expect(errorMessage(t, new ApiError('SOMETHING_NEW', 'x', {}, 418))).toBe(en.errors.unknown);
    expect(errorMessage(t, new Error('boom'))).toBe(en.errors.unknown);
  });

  it('names the invalid field and the known refusal reasons', () => {
    expect(
      errorMessage(t, new ApiError('VALIDATION', 'password must be at least 10 characters', { field: 'password' }, 422)),
    ).toBe('Invalid field: Password.');
    expect(
      errorMessage(t, new ApiError('CONFLICT', 'cannot demote the last owner', { reason: 'last_owner' }, 409)),
    ).toBe(en.errors.lastOwner);
    expect(errorMessage(t, new ApiError('FORBIDDEN', 'x', { reason: 'exceeds_own_authority' }, 403))).toBe(
      en.errors.exceedsAuthority,
    );
    // The general ad budget against Kurallar's ad budget (design 2026-11-19 §4.6.2).
    expect(errorMessage(t, new ApiError('VALIDATION', 'x', { field: 'cap', reason: 'above_rules_cap', cap: 70000 }, 422))).toBe(
      en.errors.aboveRulesCap,
    );
    expect(errorMessage(t, new ApiError('VALIDATION', 'x', { field: 'unit', reason: 'rules_cap_currency', currency: 'TRY' }, 422))).toBe(
      i18n.t('errors.rulesCapCurrency', { currency: 'TRY' }),
    );
    expect(
      errorMessage(
        t,
        new ApiError(
          'CONFLICT',
          'the draft changed since you read it',
          { version_id: 'v', submitted_at: '2026-10-22T10:00:00Z' },
          409,
        ),
      ),
    ).toBe(en.errors.draftChanged);
  });

  it('names_the_leads_refusals', () => {
    expect(errorMessage(t, new ApiError('CONFLICT', 'x', { reason: 'stale_revision', revision: 4 }, 409))).toBe(
      en.leads.errors.stale_revision,
    );
    expect(errorMessage(t, new ApiError('FORBIDDEN', 'x', { reason: 'human_only' }, 403))).toBe(en.leads.errors.human_only);
    expect(errorMessage(t, new ApiError('CONFLICT', 'x', { reason: 'erase_the_person', person_id: 'p' }, 409))).toBe(
      en.leads.errors.erase_the_person,
    );
    expect(errorMessage(t, new ApiError('FORBIDDEN', 'x', { reason: 'outreach_disabled_on_platform' }, 403))).toBe(
      en.leads.errors.outreach_disabled_on_platform,
    );
    expect(errorMessage(t, new ApiError('FORBIDDEN', 'x', { reason: 'owner_required' }, 403))).toBe(en.leads.errors.owner_required);
  });

  it('names the connection refusals', () => {
    expect(
      errorMessage(
        t,
        new ApiError(
          'CONFLICT',
          'provider app not configured',
          { reason: 'provider_app_not_configured', provider: 'meta' },
          409,
        ),
      ),
    ).toBe(en.errors.providerAppMissing);
    expect(
      errorMessage(
        t,
        new ApiError('CONFLICT', 'public base url not configured', { reason: 'public_base_url_not_configured' }, 409),
      ),
    ).toBe(en.errors.publicUrlMissing);
    expect(
      errorMessage(t, new ApiError('VALIDATION', 'x', { field: 'kind_key', reason: 'use_set_credentials' }, 422)),
    ).toBe(en.errors.useSetCredentials);
    expect(errorMessage(t, new ApiError('VALIDATION', 'x', { reason: 'account_mismatch' }, 422))).toBe(
      en.errors.accountMismatch,
    );
    // A provider's refusal: its redacted reason is never shown, even when it reads like one of ours.
    expect(
      errorMessage(
        t,
        new ApiError('VALIDATION', 'x', { provider: 'meta', provider_error: 'auth', reason: 'last_owner' }, 422),
      ),
    ).toBe(en.errors.providerRefused);
    expect(
      errorMessage(t, new ApiError('CONFLICT', 'x', { kind_key: 'facebook_page', external_id: 'page-1' }, 409)),
    ).toBe(en.errors.accountTaken);
    expect(
      errorMessage(t, new ApiError('VALIDATION', 'credential.password must not be blank', { field: 'credential.password' }, 422)),
    ).toBe(i18n.t('errors.invalidField', { field: en.fields.credential.password }));
    expect(errorMessage(t, new ApiError('VALIDATION', 'x', { field: 'selected' }, 422))).toBe(
      i18n.t('errors.invalidField', { field: en.fields.selected }),
    );
  });

  it("maps a provider's OAuth error and a refused state to the panel's own words", () => {
    expect(oauthProviderErrorMessage(t, 'access_denied')).toBe(en.oauthCallback.providerDenied);
    expect(oauthProviderErrorMessage(t, '<script>')).toBe(en.oauthCallback.providerError);
    expect(callbackErrorMessage(t, new ApiError('FORBIDDEN', 'the OAuth state is not valid', {}, 403))).toBe(
      en.oauthCallback.stateRefused,
    );
    // A missing permission is still named as such.
    expect(
      callbackErrorMessage(t, new ApiError('FORBIDDEN', 'x', { permission: 'capabilities.manage' }, 403)),
    ).toBe(i18n.t('errors.missingPermission', { permission: en.permissions.capabilities.manage }));
    expect(callbackErrorMessage(t, new ApiError('WORKSPACE_INACTIVE', 'x', { status: 'suspended' }, 423))).toBe(
      en.errors.WORKSPACE_INACTIVE,
    );
  });

  it("shows a busy provider in the panel's words, never reading its reason as ours", () => {
    expect(
      errorMessage(
        t,
        new ApiError('UPSTREAM_UNAVAILABLE', 'x', { provider: 'meta', retryable: true, reason: 'not_submitted' }, 503),
      ),
    ).toBe(en.errors.UPSTREAM_UNAVAILABLE);
    expect(
      errorMessage(
        t,
        new ApiError(
          'UPSTREAM_UNAVAILABLE',
          'x',
          { provider: 'x', retryable: true, retry_after_s: 45, reason: 'account_mismatch' },
          503,
        ),
      ),
    ).toBe(i18n.t('errors.upstreamRetryAfter', { seconds: 45 }));
    expect(
      callbackErrorMessage(
        t,
        new ApiError('UPSTREAM_UNAVAILABLE', 'x', { provider: 'meta', retryable: true, reason: 'use_set_credentials' }, 503),
      ),
    ).toBe(en.errors.UPSTREAM_UNAVAILABLE);
  });
});
