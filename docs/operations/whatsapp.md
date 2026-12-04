# WhatsApp

Jeeta connects a workspace's WhatsApp number as a `whatsapp_cloud` capability through the
platform's Meta app, in one of two ways the owner chooses in the panel (Hesap bağla → WhatsApp
Business):

| Panel choice | Sign-in | What happens to the number |
|---|---|---|
| "Telefonda WhatsApp Business uygulamasında kullandığım numara" | Embedded Signup of a number already in the WhatsApp Business app ("coexistence", flow `whatsapp_business_app`) | it keeps working in the app on the phone; Jeeta never registers it; the app's contacts and history are asked for once |
| "Yeni bir Cloud API numarası" | Facebook Login, as before | Jeeta registers it for the Cloud API (`POST /{phone_number_id}/register`) |

Spec: `docs/superpowers/specs/2026-11-03-whatsapp-coexistence-design.md`. The adapter is
`rust/crates/adapters/jt_meta` (its crate and module docs hold the calls); Meta's page for the
coexistence onboarding is
<https://developers.facebook.com/documentation/business-messaging/whatsapp/embedded-signup/onboarding-business-app-users>.

This page is for the operator and the owner: what to configure, what Jeeta does by itself, and
how to read what it reports. No key, secret or token belongs on this page, in Git or in a chat.

## 1. Environment

| Variable | Value |
|---|---|
| `JEETA_META_APP_ID`, `JEETA_META_APP_SECRET` | the Meta app |
| `JEETA_META_VERIFY_TOKEN` | the webhook verify token of **this host** (`GET /hooks/meta` answers Meta's challenge for it) |
| `JEETA_META_WHATSAPP_CONFIG_ID` | the Facebook Login for Business configuration of WhatsApp Embedded Signup; without it the business-app choice is refused (`CONFLICT provider_product_not_enabled`, the panel says the configuration is missing) |
| `JEETA_PUBLIC_BASE_URL` | this host's public address: the redirect URI and the webhook override are built from it |

Hosts: `yeni.jeetagrowth.com` (`/etc/jeeta/jeeta.env`) and `staging.jeetagrowth.com`
(`/etc/jeeta-staging/jeeta.env`). Each host has its own public base URL and may have its own verify
token; nothing in the code names a host.

## 2. What the owner configures in the Meta app dashboard

Jeeta changes nothing in the dashboard. Each item below is for the owner (or whoever holds the Meta
app), and each says what is known and what is not.

1. **The Embedded Signup configuration** (Facebook Login for Business → Configurations). v1 used
   configuration `1621685652883996` (template "WhatsApp embedded sign-up configuration with 60-day
   expiry token"). Check it still exists and set its id as `JEETA_META_WHATSAPP_CONFIG_ID` on the
   host. Meta's page says the feature is on when the account-selection screen of the sign-in
   offers to connect an existing WhatsApp Business account; whether the configuration needs a
   separate coexistence option, or a new configuration for Embedded Signup v4/v5, is **not
   verified**: open the sign-in on staging and look for that option on the account-selection
   screen. Meta also says the app must be a Tech Provider or Solution Partner.
2. **Redirect URI.** The sign-in comes back to `https://<host>/oauth/callback/meta`, the address
   every Facebook Login flow of that host already uses (Valid OAuth Redirect URIs). Where Facebook
   Login works on a host, nothing new is needed.
3. **Webhook fields** (Webhooks → WhatsApp Business Account): keep `messages`, and subscribe
   `smb_message_echoes`, `history`, `smb_app_state_sync` and `account_update` (the four Meta's
   page names for these numbers). Without them nothing the phone sends, no history and no
   disconnection reaches Jeeta.
4. **Permissions.** `whatsapp_business_management` and `whatsapp_business_messaging`; a business
   outside the app's own portfolio needs them with Advanced Access (App Review).

## 3. Which host receives a WhatsApp account's webhooks

The Meta app has one callback URL (during App Review it points at staging). When a number is
connected, Jeeta subscribes its WhatsApp Business Account and then sets an **override** on it
(`POST /{waba_id}/subscribed_apps` with `override_callback_uri` = this host's public base URL +
`/hooks/meta` and this host's verify token; Meta's page:
<https://developers.facebook.com/documentation/business-messaging/whatsapp/webhooks/override/>).
So a number connected on yeni sends its messages, echoes, history and contacts to yeni, and one
connected on staging to staging, whatever the app's callback URL is.

- The override is reported on the capability as `connector_public.callback_override` (`true` once
  Meta took it). `false` means the plain subscription stands and the events go to the app's
  callback URL: check that `JEETA_PUBLIC_BASE_URL` and `JEETA_META_VERIFY_TOKEN` are set on the host
  and that `https://<host>/hooks/meta?hub.mode=subscribe&hub.verify_token=<token>&hub.challenge=1`
  answers `1`.
- A number connected before this change has no override: reconnect it once (panel → the
  capability → Yeniden bağla) to set it.
- **`account_update` never follows an override** (Meta's override page): disconnections always go
  to the app's callback URL. While that points at staging, yeni does not hear its numbers'
  disconnections; the hourly probe is the only backstop, and whether a disconnected number fails
  its probe is not verified.

## 4. After a business-app number is connected

- **No registration.** The connection step asks Meta `is_on_biz_app` and never registers a number
  on the app or one connected through the business-app sign-in (`connector_public.registered` is
  `false`, `on_business_app` says what Meta answered).
- **One-time sharing, within 24 hours.** The job `whatsapp_app_sync` (every 5 minutes) asks for the
  app's contacts, then its history (`POST /{phone_number_id}/smb_app_data`), once each, while the
  capability is verified (an unreachable one waits, and turns `expired` once its 24 hours pass).
  Where each stands is on the capability, `connector_public.business_app`
  (panel: "WhatsApp Business uygulamasından aktarım" on the connection; MCP:
  `jeeta.capability.get`):

  | State | Meaning | What to do |
  |---|---|---|
  | `due` | not asked yet (`retry_reason`: Meta was busy, asked again on the next run) | wait 5 minutes |
  | `requested` | Meta took it (`request_id`, keep it for Meta support); the data arrives only if the business allows sharing in the app | keep the app open on the phone |
  | `refused` | Meta refused (`reason`: its error, e.g. a country or account the feature is not offered for) | read the reason; Turkey's (+90) support is not confirmed either way |
  | `unknown` | the request may have reached Meta but its answer was lost; never asked twice | ask Meta support with the time |
  | `expired` | the 24 hours passed first | Meta's page: the business must be offboarded and go through the flow again (it disconnects in the app, then reconnects the number here); a reconnection without offboarding starts a new window in Jeeta, and Meta's answer to the new request shows as `requested` or `refused` |

  A business that declined to share its history shows in the ledger as `inbox.whatsapp_history`
  with `declined: true` (Meta's code 2593109); each history chunk's progress as
  `inbox.whatsapp_history` with `progress`.
- **The history is the past.** History messages are filed in each customer's conversation at
  their own time, from the customer or from "İşletme · WhatsApp Business uygulaması"; a
  conversation they start is open with nothing owed, no journey moves, no 24-hour customer
  service window opens, and no agent is asked to answer (the events are stored already
  processed). Contacts become people (source "İçe aktarma"); a contact removed in the app changes
  nobody.
- **The history's files.** A file in the shared history comes first as a placeholder
  (`media_placeholder`): the message is filed with no text. Meta then sends, under the same
  `history` field, a message of its own per file (`value.messages[]`: the placeholder's `wamid`
  and the file's media id; only for messages of about the last 14 days). Each that names the
  customer (a `to`, or a `from` that is not the business's own number) is stored
  (`history-media:<wamid>`), and its file is recorded on the message already filed, fetched by
  the media job by its media id as any WhatsApp file, and the message reads as the file's marker
  and caption. One whose message is not filed yet waits and is tried again; nothing is recorded
  for an erased person. A file of the business's own that names no customer is left out (an
  erasure could not find it).
- **What the business sends from the phone** appears in the thread as "İşletme · WhatsApp
  Business uygulaması". When it answers the customer's last message, the conversation is no
  longer waiting for a reply, so the agent does not answer again.
- **What the business deletes or edits from the phone.** An echo of `type: revoke`
  (`revoke.original_message_id`) deletes the message it names, when it is one the business sent:
  its text becomes `[deleted]` ("Bu mesajı sildin" in the thread), its files end `deleted`
  (`unsent`) and their bytes go, and the echo's stored event is masked as an erasure masks one.
  An echo of `type: edit` (`edit.original_message_id`, the new content in `edit.message`) gives
  that message the new content's text, stored as any message of its kind; WhatsApp edits a text
  or a caption only, so the file a message carries stays the one it had. A deleted message is
  never edited back; an edit of a message never stored stores nothing. Neither becomes a message
  of its own, opens a window or changes the conversation's state. A deletion is stored under the
  id of what it deletes (`<wamid>:revoked`, so two deliveries of it are one): when it comes
  before the echo or the history message it deletes, that message is filed as `[deleted]`, with
  no file, its event masked, answering nothing. A history message deleted before its file came
  never takes the file (the file's event is masked too).

  **Known limit:** edits are applied in the order they arrive. An older edit that arrives after a
  newer one wins, until the next edit; Jeeta keeps no time of the edit it applied, and finding the
  earlier edits of a message would mean reading every stored echo of the number.

## 5. Chat files

What a customer sends, and what the business sends from the WhatsApp Business app
(`smb_message_echoes`), is stored with its message; its file is fetched by the `inbox_media` job
(every 15 s) by the media id the webhook names (`GET /{media-id}`, then its address on
`lookaside.fbsbx.com` with the number's token), checked by its bytes, kept in the workspace's file
store, listed on the message and opened in the panel (an image, an audio or a video inline, a
document as a download) or by an agent (`jeeta.inbox.message_media`). Meta's media ids expire after
7 days, a media address after 5 minutes; a file Meta no longer serves ends `failed` `expired` and
the thread says a file was there.

| What was sent | The message's text | The file kept as |
|---|---|---|
| photo | `[image]`, its caption on the next line | `image` (JPEG, PNG, WebP), at most 8 MiB |
| sticker (static or animated WebP) | `[sticker]` | `image` (`image/webp`) |
| voice message, audio | `[audio]` | `audio` (Ogg/Opus, MP3, M4A, AAC, AMR, WAV), at most 16 MiB |
| video | `[video]`, its caption on the next line | `video` (MP4, QuickTime, 3GP, WebM), at most 25 MiB |
| document | `[document: name]`, its caption on the next line | `document` (PDF, an image, Word/Excel/PowerPoint old and new, plain text, CSV, vCard), at most 10 MiB, a download only |

A file's type is its bytes', never what Meta names. Files from Meta (a
customer's and the business app's) are kept 180 days, at most 500 MiB a workspace a day, and go
with the person's erasure.

## 5b. Sending files

A person in the panel (the reply box's paperclip) and an agent (`jeeta.inbox.reply`,
`jeeta.inbox.send`: `files [{file_id}]` or `[{material_id}]`) send one file per message: any
studio upload of the workspace (`jeeta.studio.file_upload`, which also takes audio, 3GP/WebM video,
Office documents and plain text for this; whoever may reply may send the workspace's uploads, as
`image {file_id}` always could, and upload ids cannot be guessed or listed through the inbox
tools) or a library material that may be shared (`material_refusal`: the share and AI rules,
whatever its kind). What a file is comes from its bytes, never its name; nothing is converted.
Every rule of a text holds: the 24-hour window, the executor, consent and suppression, the strategy
gate, the outbox, the ledger.

| Kind | Types (by their bytes) | At most | Text |
|---|---|---|---|
| `image` | JPEG, PNG, a static WebP that is no sticker | 5 MiB | the caption, at most 1024 characters |
| `sticker` | a WebP of exactly 512 × 512 | 100 KiB static, 500 KiB animated | a message of its own, after the file |
| `video` | MP4, 3GP | 16 MiB | the caption |
| `audio` | AAC, AMR, MP3, M4A, Ogg/Opus mono (sent with `voice: true`, a voice message; Ogg that is not Opus mono is refused) | 16 MiB | a message of its own, after the file |
| `document` | PDF; DOC(X), XLS(X), PPT(X), TXT | 20 MB (studio's PDF upload bound); 10 MiB | the caption; `filename` is the stored name |

A static WebP of 512 × 512 within 100 KiB goes as a sticker, any other static WebP as an image; an
animated WebP that is not 512 × 512 is refused (`animated_webp_not_a_sticker`), since WhatsApp
would report a bad sticker only later. Anything else is refused before anything is sent
(`VALIDATION {field: files, reason}`: `file_type_not_supported_on_channel`,
`file_type_not_supported`, `file_too_large`, `too_many_files`, `caption_too_long`, a material's
reason). The message is `POST /{phone-number-id}/messages` with `type` the kind and `{link}`: Meta
fetches the file from the workspace's file store at an address signed for that one send (the
outbox entry) and that one file, served whole and checked as the type its bytes were found to be,
valid 15 minutes (`purpose=send`; the store refuses to sign one for longer than 30 minutes and
never logs or stores it). Without `JEETA_PUBLIC_BASE_URL` a file is refused
`CONFLICT public_base_url_not_configured` before anything is queued. The thread reads the sent file
as a received one (`[document: name]` and the caption, ...), and the message lists it (an outbound
row, `upload` or `material`), opened as any file is.

**What "the text goes after the file" guarantees on WhatsApp.** An audio or a sticker with text
goes as two messages, the file first. The text goes only once the file's message is `sent`, and a
file that failed (or whose outcome is unknown) refuses its text (`file_part_not_sent`); neither
part is ever sent twice. On WhatsApp `sent` means only that WhatsApp accepted the request: it
fetches the file afterwards, and a file it cannot fetch is reported by its status webhook, which
turns the file's message `failed` in the thread, possibly after the text went. (Instagram and
Messenger fetch the file while they answer, so there a sent file was fetched.) Uploading the bytes
to `POST /{phone-number-id}/media` first and sending by id would close this gap; it is not done yet.

The old `image {file_id}` argument means one image, as before; since files it also goes on
Instagram, Messenger and email (it used to be refused there with `images_not_supported_on_channel`,
still the answer on SMS and comments), and it is refused before queueing without a public base
URL. A file the store fails to read when its send is claimed (a transient fault) leaves the send
queued for the recovery job's next turn; a file gone, a type no longer taken or a material no
longer shareable refuses it. The automatic replies send no files.

Known limit: while a file's send is with Meta (`sending`), an echo with the same generic body
(`[image]`, ...) could bind to it, as a text's echo with the same text can.

## 5a. Content that is not a file

What a customer (or the business, from the app) sends that is no file is stored as readable text:
a marker line, then what Meta sent, every text on one line, without control characters, of a
bounded length. Nothing is followed or fetched for any of these.

| What was sent | The message's text |
|---|---|
| location (`location`) | `[location: <name>]` (or `[location]`), its address on the next line when it has one, then its coordinates as `<latitude>, <longitude>` as Meta gave them; Meta's `url` is not kept. The panel opens the coordinates on OpenStreetMap (`https://www.openstreetmap.org/?mlat=…&mlon=…`) in a new tab |
| contact cards (`contacts`) | `[contact: <first card's name>]`, then one line per card, `<name>: <numbers>, <emails>` (at most 3 of each); past 5 cards `+N more` |
| reaction (`reaction`) | `[reaction: <emoji>]`, a message of its own, inbound, as before; a reaction taken back (no emoji) stores nothing |
| order from the catalog (`order`) | `[order]`, the customer's own note on the next line (empty when they wrote none and items follow), then one line per item, `<quantity> x <product id> <price> <currency>`; past 20 items `+N more` |
| form reply (`interactive.nfm_reply`) | `[form reply]`, the form's own label on the next line (empty when it has none and answers follow), then one `field: answer` line per answer of `response_json` (a flat object only, by field name, at most 20; a nested value, an empty one and any field named like a token, a secret or a password, such as `flow_token`, are left out) |
| not supported by WhatsApp (`unsupported`), or any type Jeeta does not know | `[unsupported]` |

What a person wrote, for the automatic replies' own checks, is an order's note and a form's
answers, never an order's items, a place, a contact card or a reaction. A person's erasure masks
a form's answers and an order's items in the stored events too (`0062_chat_content_every_kind`).
A message stored before this release with no text (a place, a contact card, ...) reads as its
marker the first time its conversation is read.

## 6. Disconnection

`account_update` `PARTNER_REMOVED` (with Meta's `disconnection_info.reason`) or
`ACCOUNT_OFFBOARDED` turns every number of that WhatsApp Business Account in the workspace
`unreachable` with `reconnect_required`, its reason on the capability's health line and the ledger
entry `connector.authorization_removed`. Meta's page: the Deregister API cannot be used on such a
number; the business disconnects in the app (Settings → Account → Business Platform → Disconnect
Account).

## 7. Limits (Meta's page)

20 messages per second for a number on both the app and the Cloud API; no group chats; no
disappearing or view-once messages, live locations, broadcast lists, calls or catalogs through
the Cloud API; the app version must be 2.24.17 or later.
