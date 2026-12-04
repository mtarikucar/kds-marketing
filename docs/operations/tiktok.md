# TikTok

Jeeta connects a workspace's TikTok account through the platform's TikTok app (Login Kit), posts
its Studio pieces through the Content Posting API (a human always passes the TikTok posting
screen first), reads the account's and its posts' counters, and receives TikTok's webhooks
(spec `docs/superpowers/specs/2026-10-27-tiktok-linkedin-connectors-design.md` §2). The adapter is
`rust/crates/adapters/jt_tiktok`; its crate docs hold the call table and the error mapping.

Direct messages are another app's: the TikTok Business Messaging app and its own sign-in
([`tiktok-messaging.md`](tiktok-messaging.md)). Nothing here changes for them.

This page is for the operator: the two TikTok apps, the environment, what to register in TikTok's
developer portal, how to move from the sandbox app to the production app, and what each error
means. No key or secret belongs on this page, in Git or in a chat: they live in the hosts'
environment files only.

## 1. The two apps

| | Sandbox | Production |
|---|---|---|
| App id (public: it appears in TikTok's URLs) | `7657953727315413012` | `7654940656787277840` |
| Status (2026-10-30) | in use on yeni and staging | **in review** (resubmitted 2026-10-28 after a "Scopes mismatch" rejection) |
| Who can sign in | only the TikTok accounts added as target users in the sandbox | anyone, once approved |
| Posting | unaudited: only to **private** accounts, privacy "Only me" | audited: every privacy the account is offered |

Both have the products **Login Kit** and **Content Posting API** (Direct Post on), and the scopes
`user.info.basic`, `user.info.stats`, `video.list`, `video.publish` and `video.upload` (the last
comes with Content Posting and cannot be removed; Jeeta uses it for "send to TikTok drafts").
Jeeta asks for exactly these five at sign-in, and shows TikTok's consent page every time
(`disable_auto_auth=1`).

A TikTok account has a different `open_id` under each app ("if a partner has X number of
clients, it will get X number of open_id for the same TikTok user",
<https://developers.tiktok.com/doc/tiktok-api-v2-get-user-info>). Jeeta keys a `tiktok` capability
by its `open_id`, so a capability connected through one app is never the same account as one
connected through the other (section 4).

## 2. Environment

| Variable | Value |
|---|---|
| `JEETA_TIKTOK_CLIENT_KEY` | the app's client key (portal → the app → App details) |
| `JEETA_TIKTOK_CLIENT_SECRET` | the app's client secret; given with the key, or neither |
| `JEETA_PUBLIC_BASE_URL` | required once any provider app is set: the redirect and webhook addresses are built from it, and the file store's signed URLs TikTok pulls media from |
| `JEETA_TIKTOK_VIDEO_PULL` | off by default (unset, `0`, `false`); `1` or `true` sends videos as `PULL_FROM_URL` instead of `FILE_UPLOAD`. Turn it on only as section 7 says; any other value stops the start |

The values live in the service's environment file, `root:root` 0600, never printed:

| Host | File | Service |
|---|---|---|
| `jeetagrowth.com` (production) | `/etc/jeeta/jeeta.env` | `jeeta.service` |
| `staging.jeetagrowth.com` | `/etc/jeeta-staging/jeeta.env` | `jeeta-staging.service` |

At start the binary logs one line `provider apps: ...` with `providers=` the configured apps: it
must name `tiktok`; and one line `tiktok videos: ...` with `tiktok_video_pull=` the switch. The client secret signs the OAuth token calls and verifies the webhooks, so the
key and the secret must be the same app's, and the app whose webhooks a host receives (section 3).

## 3. What to register in TikTok's developer portal

**Redirect URIs** (Login Kit → Redirect URI), each exactly, on the app the host runs with:

| When | URI |
|---|---|
| production | `https://jeetagrowth.com/oauth/callback/tiktok` |
| staging | `https://staging.jeetagrowth.com/oauth/callback/tiktok` |

Production moved from `yeni.jeetagrowth.com` to `jeetagrowth.com` on 2026-11-12, and the `yeni`
host was removed on 2026-12-04 (no site, no certificate, no DNS record): an app that still lists a
`yeni.jeetagrowth.com` or v1 (`/api/marketing/social/oauth/tiktok/callback`) URI should drop it.

**Webhook callback URL** (the app's Webhooks section): `https://<host>/hooks/tiktok`. TikTok sends
an app's events to the one callback URL registered for that app
(<https://developers.tiktok.com/doc/webhooks-overview>), so each app points at the host that runs
with its keys:

- the production app: `https://jeetagrowth.com/hooks/tiktok`;
- the sandbox app, while it is used: `https://staging.jeetagrowth.com/hooks/tiktok`.

A host that receives another app's webhooks answers `401` (the signature is the other app's
secret); TikTok then retries for 72 hours and drops the event. Nothing is lost for good: the status
poll settles posts and the hourly probe notices a lost access, only later. The panel shows the
address to paste under Capabilities → Webhook addresses → TikTok (MCP: `jeeta.connector.hooks`,
field `tiktok`), with the events Jeeta acts on. TikTok's documentation describes no per-event
subscription for these events; if the portal offers a choice, select at least the five below.

| Event (<https://developers.tiktok.com/doc/webhooks-events>, <https://developers.tiktok.com/doc/content-posting-api-reference-get-video-status>) | What Jeeta does |
|---|---|
| `authorization.removed` | the account removed the app (or its account was deleted, banned, ...): every capability holding the account, in any workspace, turns unreachable and its owner is asked to reconnect (`connector.authorization_removed` in the ledger once, a reconnect item in pending work). An event older than the capability's last verification (it was reconnected since, or the event reports the revocation of a retired sibling's token) is stored and changes nothing |
| `post.publish.failed`, `post.publish.complete`, `post.publish.inbox_delivered`, `post.publish.publicly_available` | stored in the workspace that sent the post; the post's status is read back at once, exactly as the minute's recovery job does, so the slot settles in seconds. A public post waits up to 15 minutes for its public id; if TikTok's moderation takes longer, the post settles under its publish id (no link, no counters yet), and `post.publish.publicly_available` then upgrades it to its public id and link (`studio.publish.public_id` in the ledger), so its counters read from then on. The event is marked processed once its read-back ran; a read that failed leaves it pending for the agent |
| anything else (`post.publish.no_longer_publicaly_available`, a future event) | stored, left for the agent (`jeeta.events.pending`) |

The delivery is checked before anything is read: header `TikTok-Signature: t=<unix>,s=<hex>`,
HMAC-SHA256 under the client secret over `"{t}.{raw body}"`
(<https://developers.tiktok.com/doc/webhooks-verification>), compared in constant time, `t` within
five minutes of the server's clock. Every refusal is counted (`rejected_tiktok`) and logged at most
once a minute as "a webhook delivery's signature was refused", naming only why: `no_app`,
`missing_header`, `malformed`, `mismatch` or `stale`. TikTok gives its events no id and delivers at
least once: Jeeta
names an event by what it says (its name, account, time and content) and stores it once. A storage
failure answers `500` so that TikTok redelivers; everything else answers `200`.

## 4. Moving from the sandbox key to the production key

Do it once TikTok approved the production app, on staging first, then on production. The release
must carry TikTok webhooks (migration `0018_tiktok_webhooks`); deploy it first with the usual
procedure (`docs/operations/deployment.md`, "Upgrade and rollback") if it does not.

What changes for the accounts already connected: their tokens are the sandbox app's. Once the host
runs with the production app, the hourly refresh presents a sandbox refresh token to the production
app and is refused, so each such capability turns unreachable and asks to be reconnected; and
reconnecting it is refused with `account_mismatch`, because the same TikTok account has another
`open_id` under the production app (section 1). So each one is **retired and connected again**,
as a new capability; retired **before** the switch, its token is still revoked with the sandbox
app it belongs to.

On staging:

1. In the portal, on the production app: status approved; the scopes of section 1; the redirect
   URIs of section 3 (staging's and yeni's); the webhook callback URL of the host it will serve.
2. In the staging panel: cancel the Studio slots still waiting on a TikTok capability (Today →
   Cancel), then retire each TikTok capability (its card → Retire: its token is erased and revoked
   at TikTok). The revocation runs after the answer: before restarting, wait for its log line,
   "a retired capability's access was given back at its provider" (or "... was not given back:
   another capability still holds the account", when another workspace connected the same
   account: retire that one too, last), with
   `sudo journalctl -u jeeta-staging --since '-10 min' | grep 'retired capability'`.
3. On the host, keep a copy and edit in place, pasting the production app's key and secret from
   the portal (never on a command line):

   ```sh
   sudo cp -p /etc/jeeta-staging/jeeta.env /etc/jeeta-staging/jeeta.env.bak-$(date +%Y%m%d%H%M)
   sudoedit /etc/jeeta-staging/jeeta.env   # JEETA_TIKTOK_CLIENT_KEY, JEETA_TIKTOK_CLIENT_SECRET
   sudo systemctl restart jeeta-staging
   sudo journalctl -u jeeta-staging -n 50 --no-pager | grep 'provider apps'   # providers=...tiktok...
   ```

   An environment change needs only the restart, no release.
4. In the panel: Connect → TikTok, sign in with the TikTok account (the consent page lists the
   five scopes), confirm the account, and probe it (its card → Probe; MCP `jeeta.connector.probe`):
   it reads **Verified**. A sandbox capability retired only after the switch logs that its access
   could not be given back (the production app cannot revoke a sandbox token): remove the sandbox
   app from that TikTok account's settings by hand if wanted.
5. Check the posting: on a TikTok slot's posting screen the privacy list now offers "Everyone".
   Post a test, and Today shows it published, with its link once TikTok's moderation passed it.

Then on production, the same with `/etc/jeeta/jeeta.env` and `jeeta.service`
(`sudo systemctl restart jeeta`, `sudo journalctl -u jeeta ...`).

## 5. Rotating the sandbox secret

The sandbox client secret was exposed once; rotate it after the production key is live on both
hosts: portal → the sandbox app → its credentials → reset the client secret. If a host still runs
with the sandbox app (staging, for tests with target users), put the new secret in its environment
file and restart it as in section 4; otherwise nothing more is needed (the old value is dead).
Check which app a host runs with by its client key, which is not secret:
`sudo awk -F= '/^JEETA_TIKTOK_CLIENT_KEY=/{print $2}' /etc/jeeta-staging/jeeta.env`.

## 6. Limits of an unaudited app

Until TikTok audits the app (the production review), and always for the sandbox app:

- it posts directly only to **private** accounts: a public account is refused with
  `unaudited_client_can_only_post_to_private_accounts` (HTTP 403), whatever the privacy chosen;
- the posting screen offers only "Only me" (`SELF_ONLY`); Jeeta never picks a privacy itself;
- only the sandbox's target users can sign in to the sandbox app.

Jeeta files that refusal under its own reason, `app_not_audited` (the adapter's
`Cause::AppNotAudited`, a `Permanent` refusal; not `Permission`), because reconnecting does not help
and the same post fails the same way until the audit passes:

- the attempt's evidence is `app_not_audited`, the ledger's `studio.publish.failure` carries
  `provider_cause: app_not_audited` beside the failure line;
- the pending work's blocker is `publish_app_not_audited` with `next_action: send_as_tiktok_draft`
  (never `reconnect_capability`), or `reconnect_for_tiktok_drafts` when the connection lacks the
  draft grant (`video.upload`, a connection made before drafts existed);
- Paylaşımlar says, in one sentence, that TikTok has not audited Jeeta's app yet so it cannot post
  directly to a public account, and to have it prepared again and try sending it to TikTok as a
  draft; its action is the usual "Tekrar hazırlat". Without the draft grant it says to reconnect
  TikTok first, and its action is "Yeniden bağla";
- the account's posting screens suggest "Send to TikTok as a draft" (it is selected, with one line
  saying why) while the latest **direct** post TikTok answered for the account was refused this way:
  a draft that went out, or a direct post that failed for another reason, does not end it; only a
  direct post that went out does. The human still chooses;
- a post that failed before this release is stored as a `permission` failure; its failure line
  quotes TikTok's code, so it reads as `app_not_audited` everywhere (nothing stored is rewritten).

**Deploy forward only.** The stored evidence category is read strictly: once a release with this
change has stored `app_not_audited` or `media_unfetched`, an earlier binary cannot read that
workspace's publish attempts. Do not roll back past it; fix forward.

TikTok's pages state the restriction for Direct Post only; a draft (the upload to the creator's
inbox) is not documented to be refused this way, but TikTok does not confirm it either: hence
"try" in the owner's words.

To demonstrate posting, make the test account private in TikTok for the session (its privacy
settings, "Private account") and public again afterwards.

## 7. Videos and photos: `FILE_UPLOAD` and `PULL_FROM_URL`

TikTok's guidelines say "If video resources are already on API Clients' servers, do not use
FILE_UPLOAD; use PULL_FROM_URL instead"
(<https://developers.tiktok.com/doc/content-sharing-guidelines>, 2d).

- **Photos go as `PULL_FROM_URL`** (TikTok takes photos no other way): TikTok fetches the file
  store's signed URLs itself, so the file store's public host must be verified in the portal (URL
  properties, a domain or a URL prefix); until it is, photo posts fail `url_ownership_unverified`.
- **Videos go as `PULL_FROM_URL` once `JEETA_TIKTOK_VIDEO_PULL` is on**, through the same path as
  photos: the post's init (`/v2/post/publish/video/init/`, or `/inbox/video/init/` for a draft)
  carries `source_info: {source: PULL_FROM_URL, video_url}`, the file store's signed URL, and no
  bytes are uploaded. While the switch is **off (the default)** they go as `FILE_UPLOAD` as before:
  Jeeta reads the file and uploads it in 10 MiB chunks to the upload URL TikTok answers with
  (`open-upload*.tiktokapis.com`; at most 120 seconds per chunk).

What a pulled video needs, from TikTok's media transfer guide
(<https://developers.tiktok.com/doc/content-posting-api-media-transfer-guide>), and how Jeeta meets
it:

| TikTok asks | Jeeta |
|---|---|
| the URL's domain or URL prefix verified for the app ("URL properties") | the operator's step below; until then the init fails `url_ownership_unverified` |
| `https`, no redirect (a 3xx is invalid) | the URL is `JEETA_PUBLIC_BASE_URL` + `/files/{id}?workspace&expires&signature`, answered by the file route itself (`200`, no redirect); the adapter refuses a non-`https` video URL before anything is sent. A proxy in front must not redirect that path (for example `http`→`https` or a trailing-slash rule) |
| reachable for the whole download, which TikTok ends one hour after it starts | the URL is signed for 24 hours from the moment the post is sent (`PROVIDER_URL_LIFETIME`, the file store's longest), the init follows at once; the file route serves one response for up to 30 minutes (`READ_DEADLINE`) and cuts a reader idle for 30 s |
| content type, range requests | the guide names neither; the route answers `Content-Type: video/mp4` (the stored type) and `Content-Length`, and serves the whole file (no `Range` support) |

How a pulled video can fail, and what Jeeta does (never sent again by itself, section 9):

- `url_ownership_unverified` (HTTP 403 at the init): TikTok refused the URL before downloading
  anything; nothing was posted. Reason `media_unfetched` (`Cause::MediaUnfetched`), blocker
  `publish_media_unfetched` with `next_action: check_media_url_verification`; the owner reads that
  Jeeta's media domain is not verified yet.
- `video_pull_failed` (the post's status `FAILED`, after the init was accepted): TikTok could not
  download it within its hour; nothing was posted. The same reason; the owner reads that TikTok
  could not download the media and can have it prepared again.
- An accepted init whose answer is lost is `Unknown` (TikTok may be downloading it): never sent
  again, never followed by an upload.

The signed URL is a credential for 24 hours: it never reaches a stored reason. The adapter takes
the URL and its parts (query, signature, long path segments) out of any TikTok message it quotes
from an init (videos and photos), and a status's `fail_reason` keeps no word that is a URL.

A refused pull is **not** retried as `FILE_UPLOAD`: after an accepted init TikTok may still post the
pulled video, so a second send could post twice; and an unverified URL means the switch is on too
early.

**Before turning the switch on** (on staging first, then production):

1. In the portal, on the app the host runs with: Content Posting API → URL properties → add the
   file store's host (the host of `JEETA_PUBLIC_BASE_URL`, e.g. `jeetagrowth.com`) as a
   domain (DNS TXT record, which covers its paths) or the URL prefix `https://<host>/files/`, and
   see it verified. Photo posts need the same property, so a working photo post shows it is in
   place.
2. Check that `https://<host>/files/...` reaches the file route without a redirect (a signed photo
   URL from a recent attempt answers `200` with the image; never paste a signed URL into a chat).
3. Set `JEETA_TIKTOK_VIDEO_PULL=1` in the environment file, restart (section 4, step 3), and check
   the `tiktok videos:` start line says `tiktok_video_pull=true`.
4. Post a test video (to a private test account while the app is unaudited); Today shows it
   processing (`PROCESSING_DOWNLOAD`), then published. Turning the switch off again needs only a
   restart.

## 8. Tokens and disconnecting

- The access token lives 24 hours. The refresh job (hourly) renews it when it expires within six
  hours. TikTok's refresh token is valid for 365 days after the first sign-in
  (<https://developers.tiktok.com/doc/oauth-user-access-token-management>): a year after the owner
  connected, the refresh is refused and the capability asks to be reconnected.
- A capability whose access was lost (a refused refresh, `authorization.removed`) is reconnected
  from its card (Reconnect; MCP `jeeta.connector.reconnect`) with the same TikTok account.
- Retiring a TikTok capability erases its sealed credential and revokes its token at TikTok
  (`POST /v2/oauth/revoke/`; an expired token is renewed first), unless another capability, in
  any workspace, still holds the same account: TikTok's revocation ends the account's whole
  grant, so it would cut that one off too. Best effort, after the answer, each outcome logged:
  "... was given back at its provider", "... was not given back: another capability still holds
  the account", or "... could not be given back at its provider" (the app then stays in the
  account's TikTok settings until its owner removes it there).

## 9. A failed post

A TikTok post that failed is never sent again by itself (no Studio publication is: a retry could
post twice). Today shows the slot with TikTok's reason in plain words and a Cancel button; cancel
it, fix the cause, and the agent (or the next planning run) plans it again. In Paylaşımlar the post
waits with "Tekrar hazırlat" (prepare it again), or "Yeniden bağla" when the account itself lost
its access.

What the owner is told depends on the reason: a lost or narrowed grant (`auth`, `permission`)
asks to reconnect, or says the connection was renewed once the account posts again; an app TikTok
has not audited (`app_not_audited`, section 6) never asks to reconnect and points to a draft; media
TikTok could not fetch (`media_unfetched`, section 7) points to the media domain's verification or
to preparing it again.

## 10. Troubleshooting by error code

A failure reads `kind: tiktok: HTTP <status> <code>: <message>` (the attempt's failure reason,
`studio.publish.failure` in the ledger, a probe's health reason), or `kind: tiktok: publish failed:
<fail_reason>` for a post TikTok gave up on.

| Code | Means | Do |
|---|---|---|
| `invalid_client` ("platform client credentials rejected") | the host's client key or secret is wrong, or not the same app's | fix the environment file (section 2), restart |
| `invalid_grant` | a refresh token spent, expired (after 365 days) or revoked, or a sign-in code reused | reconnect the account |
| `access_token_invalid`, HTTP 401 | the token was revoked or expired | reconnect |
| `scope_not_authorized`, `scope_permission_missed` | the grant lacks a scope (connected before it was asked for) | reconnect: the consent page grants all five |
| `unaudited_client_can_only_post_to_private_accounts` | an unaudited app posting directly to a public account (`Permanent`, cause `app_not_audited`; not a permission problem) | do not reconnect: prepare it again and send it as a TikTok draft, or wait for the audit (section 6) |
| `privacy_level_option_mismatch`, "privacy level X not available" | the privacy chosen is not offered for the account (any longer) | cancel, post again with a privacy the screen offers |
| `spam_risk_too_many_posts`, `reached_active_user_cap`, `spam_risk_too_many_pending_share` | daily caps: the creator's posts through apps, the app's daily posting users, drafts waiting in the inbox | wait a day |
| `spam_risk_user_banned_from_posting` | TikTok bars the account from posting | the account's owner, in TikTok |
| `rate_limit_exceeded`, HTTP 429 | too many calls for the account's token | wait; a failed post is planned again |
| `url_ownership_unverified` | photos, or videos with `JEETA_TIKTOK_VIDEO_PULL` on, from a host not verified for the app (`Permanent`, cause `media_unfetched`); nothing was posted | verify the file store's host in the portal, or turn the switch off (section 7) |
| `file_format_check_failed`, `duration_check_failed`, `frame_rate_check_failed`, `picture_size_check_failed` | TikTok refused the media | fix the file (MP4, the account's longest video, frame rate, picture size) |
| `video_pull_failed`, `photo_pull_failed` | TikTok could not download the media within an hour (`Permanent`, cause `media_unfetched`); nothing was posted | check the file route is public, `https` and not redirected (section 7); prepare it again |
| `spam_risk_text`, `spam_risk` | TikTok flagged the caption or the post | change the caption; do not retry as is |
| `auth_removed` | the creator removed the app while the post was processing | reconnect |
| `internal`, `internal_error`, HTTP 5xx | TikTok's side | post again later |
| "the TikTok host is not allowed for the tiktok connector" | TikTok answered an upload URL on a host the egress allowlist does not hold (a new regional upload host) | add the host to `jt_outbound`'s fixed `tiktok` hosts and `jt_tiktok::TIKTOK_HOSTS` (a release) |

Webhooks: `401` answers to TikTok in the access log mean a signature of another app (section 3), a
server clock more than five minutes off (check NTP), or a redelivery still signed with its first,
stale timestamp (TikTok does not document whether it signs retries anew; the poll and the probe
cover what such an event carried). The gate's counters `unrouted_tiktok` and `unparseable_tiktok`
count events dropped because no workspace here holds their account connected (or they name another
app), and signed bodies that are no webhook Jeeta knows.

## 11. Out of scope

- Comments: TikTok offers no public API for them to Login Kit apps.
- Direct messages: not through this app. They come into the inbox through TikTok's Business
  Messaging API, with a separate TikTok for Business app and sign-in (`tiktok_dm`): see
  [`tiktok-messaging.md`](tiktok-messaging.md).
- Ads (`tiktok_ads`): a separate Marketing API app with its own review; spec phase S4.
