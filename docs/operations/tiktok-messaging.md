# TikTok direct messages

Jeeta reads and answers a workspace's TikTok direct messages in the inbox (the platform `tiktok_dm`,
"TikTok"), beside WhatsApp, Instagram, Messenger, email, SMS and the phone. It does so through
TikTok's **Business Messaging API** (`business-api.tiktok.com`, TikTok API for Business), with a
platform app of its own: **not** the developers.tiktok.com app that posts videos
([`tiktok.md`](tiktok.md)), and a business account connects it through its own sign-in. The adapter
is `rust/crates/adapters/jt_tiktok` (`messaging.rs`, `webhook_dm.rs`); the inbox's side is
`jt_app::usecases::inbox::tiktok`. Their docs hold every call and the error mapping.

This page is for the operator. No key or secret belongs on this page, in Git or in a chat: they
live in the hosts' environment files only.

**Nothing of this has been run against TikTok yet.** The tests answer from in-process fakes built
from TikTok's own documentation pages (read 2026-12-04). Section 7 lists what only a real app and a
real account can prove.

## 1. The app and the access to apply for

1. A **TikTok for Business developer account** and a **developer app** at
   <https://business-api.tiktok.com/portal> (My Apps). The ads integration's app
   (`JEETA_TIKTOK_ADS_APP_ID`) is one such app: TikTok may grant Business Messaging to that same
   app, or the operator creates another. Jeeta configures the messaging app apart either way (the
   values may be the same).
2. **Business Messaging access** for the app: TikTok grants it only after its reviews ("Access to
   Business Messaging API"): the **Data security & privacy review** (the "DSPR DDQ" questionnaire
   TikTok emails), and for accounts signed up in the US also the US data security review. Apply
   through TikTok's intake form linked from that page; TikTok starts the review within ten working
   days. Exclude the US unless needed: it lengthens the review.
3. The app's **scopes** (permissions): Jeeta asks at sign-in for `user.info.basic`,
   `user.info.username`, `user.info.profile`, `message.list.read`, `message.list.send` and
   `message.list.manage`. Enable these on the app; a sign-in that asks for a scope the app lacks
   is refused by TikTok as a whole.
4. The **TikTok account holder redirect URL** of the app (the "TikTok account" authorization, not
   the advertiser one), exactly:

   | Host | Redirect URL |
   |---|---|
   | production | `https://jeetagrowth.com/oauth/callback/tiktok_dm` |
   | staging | `https://staging.jeetagrowth.com/oauth/callback/tiktok_dm` |

   (`yeni.jeetagrowth.com` no longer exists: register nothing there.)

**Which accounts can connect.** Only a TikTok account with **Advanced Access** or a **Verified
Business Account**, whose owner is over 18, signed up outside the European Economic Area,
Switzerland and the UK (TikTok does not offer the API for those), and outside the US unless the US
review passed. A general (personal) account authorizes the app but every call fails: the
connection shows a permission failure (TikTok's code 40001). Before connecting, set the account to
**accept direct messages from everyone** in the TikTok app; otherwise each new message request must
be accepted by hand in TikTok first.

## 2. Environment

| Variable | Value |
|---|---|
| `JEETA_TIKTOK_DM_APP_ID` | the messaging app's App ID (portal → My Apps → App Detail → Basic Information) |
| `JEETA_TIKTOK_DM_SECRET` | the app's Secret; given with the ID, or neither (half of it stops the start) |
| `JEETA_PUBLIC_BASE_URL` | required once any provider app is set: the redirect and webhook addresses are built from it |

Without the two variables the server starts as before: `tiktok_dm` cannot be connected (the panel
says the messaging app is not set up on this server, `409 provider_app_not_configured` with
`details.app = "tiktok_dm"`) and `/hooks/tiktok_dm` answers `401`. At start the line
`provider apps: ...` names `tiktok_dm` when it is configured.

## 3. The webhook

TikTok takes one callback URL per app and event type, **by API**, not in the portal. Register it
once per app (the operator's job; Jeeta never calls this itself), with the app's ID and secret:

```sh
curl --request POST 'https://business-api.tiktok.com/open_api/v1.3/business/webhook/update/' \
  --header 'Content-Type: application/json' \
  --data '{"app_id": "<app id>", "secret": "<secret>", "event_type": "DIRECT_MESSAGE",
           "callback_url": "https://jeetagrowth.com/hooks/tiktok_dm"}'
```

Answered `"code": 0` with the URL back, it holds for every business that authorized the app. Read
it back with `GET .../business/webhook/list/?app_id=&secret=&event_type=DIRECT_MESSAGE`. Run it from
a shell that keeps no history of the secret. The panel's **Kabiliyetler → Webhook adresleri** shows
the address to register.

**Trust.** TikTok documents no signature for these webhooks, and a delivery is only ever a hint:
Jeeta reads the conversation it names back from TikTok's API with the account's own token, and
stores only what TikTok answers there. Nothing of a delivery is kept (no event, no raw body). When
a delivery carries a `Tiktok-Signature` header, Jeeta checks it (HMAC-SHA256 under the app secret
over `t.body`, within five minutes); one that fails the check (another secret, another body, too
old, malformed) is **not** refused: it is read as an unsigned hint, counted
(`badly_signed_tiktok_dm`) and warned of once a minute in the log ("a direct message webhook
delivery's signature failed its check ... is the messaging app's secret current?"). So a secret
rotated at TikTok, or a signing scheme TikTok changes, never drops real messages. Deliveries
without the header are counted too (`unsigned_tiktok_dm`, an info line a minute).

To refuse every delivery without a valid signature instead (`401`, nothing read), turn on the
switch `jt_webhook::TIKTOK_DM_REQUIRE_SIGNATURE` (a constant in
`rust/crates/adapters/jt_webhook/src/tiktok_dm.rs`, `false` in this build) and release: do it only
once a capture shows TikTok signs every delivery with the messaging app's secret, or real messages
wait for the poll.

The events that make Jeeta read are `im_receive_msg`, `im_send_msg` and `im_referral_msg`; read
receipts (`im_mark_read_msg`), EU messages (`im_receive_msg_eu`, which name no conversation) and
the rest are acknowledged and dropped. Only an account connected and **verified** (its last probe
passed) is read; one waiting for a reconnection is left to the owner.

**Bounds.** A delivery's read-back runs after TikTok is answered, at most four at once and 64
waiting in the process, one per conversation, and at most 30 a minute per connected account. A
hint past those is acknowledged and dropped, counted (`throttled_tiktok_dm`) and warned of once a
minute (per account for the 30-a-minute bound); the poll reads its conversation. So deliveries that
name made-up conversations cost an account at most 30 calls to TikTok a minute. A message TikTok
returns that is neither written by nor to the account, or that names another conversation than the
one read, is never stored: it is counted and warned of once a minute.

**The poll.** Every ten minutes the job `tiktok_dm_poll` lists each verified account's
conversations active in the last 24 hours (TikTok's two lists, one page of up to 100 each; one
list failing leaves the other read) and reads only those that changed since they were last read:
a conversation whose last change is not newer than the newest message Jeeta stored of it, or than
the change the poll last read it at, is skipped at no cost. It reads at most ten a run: five of the
newest and five of the oldest that changed, so a backlog (a webhook outage) is worked through ten
conversations a run without new ones starving old ones or the reverse. A webhook that never came is
caught up within ten minutes while fewer than ten conversations change between runs. TikTok returns
only the 20 latest messages of a conversation: a conversation that received more than 20 messages
while neither the webhook nor the poll reached it loses the older ones.

## 4. Connecting an account (the owner)

Panel → **Hesap bağla** → TikTok → **TikTok mesajları** → sign in at TikTok with the business account
→ back in the panel, choose the account → connected. Jeeta probes it at once by reading one of its
conversations: a permission failure there means the account (or the app) has no Business
Messaging access (section 1).

The access token lives a day and is renewed by the hourly `refresh_tokens` job some 18 hours into
its life; the refresh token lives a year, after which TikTok asks the owner to sign in again (the
panel shows "yeniden bağla"). **Disconnecting** forgets the token in Jeeta; TikTok documents no way
to revoke it by API, so the owner also removes the app's access in the TikTok app if they want it
gone there.

## 5. Sending, and TikTok's limits

- **Who.** TikTok lets a business write only to someone who wrote first. A reply to a conversation
  with no customer message is refused (`tiktok_no_customer_message`).
- **How often** ("Messaging limits for Business Messaging API", "Send a message to a conversation"):
  at most 10 messages within the 48 hours after the customer's last message, then at most 3 more
  until the customer writes again (`tiktok_message_limit`). TikTok's limits page allows more once
  the customer answered the business; Jeeta keeps the stricter rule of the send page. Every
  message the business sent counts, from Jeeta or the TikTok app; an image with its text counts
  two when it is queued; an automatic reply's draft waiting for approval counts only once
  approved; when a message is sent, the messages queued after it are not counted against it (they
  are checked when their turn comes). Jeeta's own 24-hour reply window applies as on every
  channel.
- **Text** up to 6,000 characters (`text_too_long_for_channel` beyond).
- **Images:** one JPEG or PNG of at most 3 MB, no caption (the text goes as a message of its own
  after the image). Only where TikTok says the conversation takes images: TikTok refuses image
  messages when the sender's or the receiver's country does not support them. A vendor reports
  **Turkey**, the EU, the UK and the US among those regions, so expect images to be refused for a
  Turkish business. Jeeta asks TikTok right before it uploads an image, and when a read-back stores
  a new message while the answer it has is missing or more than a day old (the conversation's
  newest message carries the latest answer); where TikTok said no, the panel's file button is off
  with the reason, and a file is refused before anything is queued (`tiktok_media_unavailable`).
  Video, voice and stickers are not sent through the API.
- A message TikTok blocks under its direct message rules (code 40064) fails and is never sent again
  on its own.

## 6. What is received

Text; images and videos (fetched into Jeeta's file store as the other channels' files are, kept 180
days, erased with the person; see section 7 for the download host); stickers and large emoji as
`[sticker]`; a shared post as `[shared post]` with its TikTok page; Q&A cards and anything else as
`[unsupported]`. Who wrote a message is decided by the connected account's own id, not by the role
TikTok gives: another business writing to the account is a customer like any other.

What the business sent from the TikTok app, and TikTok's own automatic messages (welcome, keyword
replies), show as the business's messages; TikTok's automatic messages do not count as a person's
(a price in one does not stop the automatic replies from quoting, as a price a person sent from the
TikTok app does). Jeeta's own sends are recognised when TikTok gives them back: a send whose answer
named TikTok's message id is bound by it; one whose answer was lost (`unknown`) is settled as sent
when TikTok gives back a message sent through the API (`message_tag.source` `API`) with the same
text in that conversation within minutes. Two remaining cases can show a send twice: two of
Jeeta's sends with the same text in flight at once (the echo is left for the receipt to bind, and
if none comes, it is filed as the business's own message beside them), and a send whose answer was
lost and whose echo TikTok marks with another source than `API`.

## 7. What only a real app and account can prove

- The authorize page's address and scope list (from an open-source integration, not TikTok's
  pages).
- The media download call (`POST .../business/message/media/download/`) and the **host of its
  `download_url`**: Jeeta follows it only on the `tiktok` hosts of the egress client's fixed tier,
  and TikTok's pages name none. Until that host is added, **received TikTok images and videos stay
  unavailable**: their messages still read `[image]`/`[video]`, and the file shows "Dosya
  alınamadı" / "The file could not be fetched" (reason `unavailable`, never `expired`). The
  server's log names the host each time it is refused (`refused an outbound request`, scope
  `tiktok`, `host=...`). Once a real download shows it (say `<download host>`), add one line to
  each list and release:

  ```rust
  // rust/crates/adapters/jt_outbound/src/fixed_hosts.rs, in FIXED_HOSTS, after
  // host("tiktok", "business-api.tiktok.com"),
  host("tiktok", "<download host>"),

  // rust/crates/adapters/jt_tiktok/src/lib.rs, in TIKTOK_HOSTS, after
  // "business-api.tiktok.com",
  "<download host>",
  ```

  The two lists must stay equal (a test of `jt_tiktok` checks it). The files that already failed
  are not fetched again.
- Whether TikTok signs these webhooks (`Tiktok-Signature`; until a capture shows it, leave
  `TIKTOK_DM_REQUIRE_SIGNATURE` off, section 3), and whether a conversation's id stays the same
  once the business answers (TikTok's `STRANGER` and `SINGLE` lists).
- Whether the authorize redirect names the code `auth_code` (the panel prefers it) or `code` (taken
  when it is the only one).
- Whether the capability call takes the conversation's type as Jeeta sends it (`SINGLE`, then
  `STRANGER`).

## 8. Troubleshooting

| What the panel or the log says | Meaning | What to do |
|---|---|---|
| TikTok mesajlaşma uygulaması bu sunucuda kurulmamış | `JEETA_TIKTOK_DM_*` unset | section 2 |
| probe `permission`, TikTok code 40001 | the account is not a Business/Advanced Access account, or the app lacks Business Messaging | section 1 |
| probe or refresh `auth` (40105) | the token is no longer valid | reconnect the account |
| `throttle` (40100) | TikTok's rate limit | nothing: it passes |
| a send `permanent ... 40064` | TikTok's direct message rules blocked it | nothing to retry; see section 5 |
| `tiktok_media_unavailable` | TikTok takes no image in that conversation (regional) | send text |
| no messages arrive | the webhook is not registered, or the account does not accept messages from everyone | section 3; the poll still reads within ten minutes |
| log: a direct message webhook delivery's signature failed its check | TikTok signs with another secret than `JEETA_TIKTOK_DM_SECRET` (rotated?), or another scheme | check the secret; messages are still read (section 3) |
| log: a TikTok account's webhook hints asked for more read-backs than a minute allows | more than 30 deliveries a minute for one account (a flood, or made-up deliveries) | nothing: the poll reads the rest; look at the source if it persists |
| a received image or video shows "Dosya alınamadı" | TikTok's download host is not allowed yet | section 7 |
