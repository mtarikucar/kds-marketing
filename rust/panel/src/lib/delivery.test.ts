import { describe, expect, it } from 'vitest';
import i18n from '@/i18n/config';
import en from '@/i18n/en.json';
import { deliveryText, failureText } from './delivery';

const t = i18n.t.bind(i18n);

describe('failureText', () => {
  it('explains the provider codes an owner can act on', () => {
    expect(
      failureText(t, 'permanent: meta: HTTP 400 OAuthException (#131030): Recipient phone number not in allowed list'),
    ).toBe(en.failure.recipientNotAllowed);
    expect(failureText(t, 'permanent: meta: HTTP 400 (#131047): Re-engagement message')).toBe(en.failure.windowClosed);
    expect(failureText(t, 'auth: meta: HTTP 400 OAuthException (#190/463): Session has expired')).toBe(
      en.failure.reconnect,
    );
  });

  it('explains what X says about credits and duplicate posts', () => {
    expect(failureText(t, 'permanent: x: HTTP 402 CreditsDepleted: Your enrolled account has no credits')).toBe(
      en.failure.xCredits,
    );
    expect(
      failureText(t, 'permission: x: HTTP 403 Forbidden: You are not allowed to create a Tweet with duplicate content.'),
    ).toBe(en.failure.xDuplicate);
    // Another X refusal falls back to its kind.
    expect(failureText(t, 'permission: x: HTTP 403 Forbidden: client not enrolled')).toBe(en.failure.permission);
  });

  it("explains TikTok's own codes, before the error kind", () => {
    const cases: [string, string][] = [
      [
        'permission: tiktok: HTTP 403 unaudited_client_can_only_post_to_private_accounts: Please review our integration guidelines',
        en.failure.tiktokUnaudited,
      ],
      [
        'permission: tiktok: privacy level PUBLIC_TO_EVERYONE not available (app not audited or private account)',
        en.failure.tiktokPrivacy,
      ],
      ['permission: tiktok: HTTP 400 privacy_level_option_mismatch: no', en.failure.tiktokPrivacy],
      ['throttle: tiktok: HTTP 200 spam_risk_too_many_posts: cap', en.failure.tiktokCap],
      ['throttle: tiktok: HTTP 403 spam_risk_too_many_pending_share: cap', en.failure.tiktokCap],
      ['throttle: tiktok: HTTP 200 reached_active_user_cap: app cap', en.failure.tiktokAppCap],
      ['permission: tiktok: HTTP 403 spam_risk_user_banned_from_posting: banned', en.failure.tiktokBanned],
      ['permanent: tiktok: HTTP 403 url_ownership_unverified: verify', en.failure.tiktokDomain],
      [
        'permanent: tiktok: HTTP 403 unaudited_client_can_only_post_to_private_accounts: Unaudited clients can only post to a private account.',
        en.failure.tiktokUnaudited,
      ],
      ['permanent: tiktok: publish failed: video_pull_failed', en.failure.tiktokPull],
      ['permanent: tiktok: publish failed: photo_pull_failed', en.failure.tiktokPull],
      ['permanent: tiktok: publish failed: spam_risk_text', en.failure.tiktokSpam],
      ['permanent: tiktok: publish failed: spam_risk', en.failure.tiktokSpam],
      ['permanent: tiktok: publish failed: duration_check_failed', en.failure.tiktokMedia],
      ['permanent: tiktok: publish failed: picture_size_check_failed', en.failure.tiktokMedia],
    ];
    for (const [line, text] of cases) expect(failureText(t, line)).toBe(text);
    // The creator removed the app's access while it processed: reconnect, by the error kind.
    expect(failureText(t, 'auth: tiktok: publish failed: auth_removed')).toBe(en.failure.reconnect);
    // Another TikTok code falls back to the kind, or TikTok's own words.
    expect(failureText(t, 'throttle: tiktok: HTTP 429 rate_limit_exceeded: slow')).toBe(en.failure.throttled);
    expect(failureText(t, 'permanent: tiktok: publish failed: internal')).toBe('publish failed: internal');
    // A code is TikTok's only on a TikTok line.
    expect(failureText(t, 'permanent: x: spam_risk_text')).toBe('spam_risk_text');
  });

  it("explains TikTok's direct message refusals, before the error kind", () => {
    // TikTok's return code 40064: the message is blocked by its direct message rules.
    expect(failureText(t, 'permanent: tiktok: HTTP 200 40064: The message is blocked due to limitation of direct message rules')).toBe(
      en.failure.tiktokDmBlocked,
    );
    // An image TikTok takes in no message of this conversation (its capability check, asked right before the upload).
    expect(failureText(t, 'permanent: tiktok: tiktok_media_unavailable: TikTok takes no image in this conversation')).toBe(
      en.failure.tiktokDmMedia,
    );
    // A number that is not TikTok's code there (an HTTP status, an id) is not one.
    expect(failureText(t, 'permanent: tiktok: HTTP 400 140064: no')).toBe('HTTP 400 140064: no');
  });

  it('explains an error kind or stable reason without a known code', () => {
    expect(failureText(t, 'auth: meta: the credential was refused')).toBe(en.failure.reconnect);
    expect(failureText(t, 'throttle: x')).toBe(en.failure.throttled);
    expect(failureText(t, 'send_configuration_invalid')).toBe(en.failure.configuration);
  });

  it("falls back to the provider's own words", () => {
    expect(failureText(t, 'permanent: meta: HTTP 400 (#100): Invalid parameter')).toBe('HTTP 400 (#100): Invalid parameter');
    expect(failureText(t, 'permanent: media: VALIDATION file_too_large')).toBe('media: VALIDATION file_too_large');
    expect(failureText(t, 'mystery')).toBe('mystery');
  });
});

describe('a TikTok send refused before it went', () => {
  it('names TikTok\'s rule in the owner\'s words', () => {
    for (const reason of ['tiktok_media_unavailable', 'tiktok_no_customer_message', 'tiktok_message_limit'] as const) {
      expect(deliveryText(t, { status: { refused: { reason } }, failure_reason: null })).toBe(
        i18n.t('inbox.delivery.refused', { reason: en.inbox.delivery.reason[reason] }),
      );
    }
  });
});

describe('deliveryText', () => {
  it('adds the explained reason to a failed or uncertain message, and nothing else changes', () => {
    expect(
      deliveryText(t, {
        status: 'failed',
        failure_reason: 'permanent: meta: HTTP 400 OAuthException (#131030): Recipient phone number not in allowed list',
      }),
    ).toBe(`Not sent: ${en.failure.recipientNotAllowed}`);
    expect(deliveryText(t, { status: 'unknown', failure_reason: 'unknown: meta: lost acknowledgement' })).toBe(
      'Delivery is uncertain; do not resend (lost acknowledgement).',
    );
    expect(deliveryText(t, { status: 'failed', failure_reason: null })).toBe(en.inbox.delivery.failed);
    expect(deliveryText(t, { status: 'sent' })).toBe(en.inbox.delivery.sent);
    expect(deliveryText(t, { status: { refused: { reason: 'IZIN_YOK' } } })).toBe('Send refused: IZIN_YOK');
  });
});
