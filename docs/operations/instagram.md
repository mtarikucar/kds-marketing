# Instagram

Jeeta reaches a workspace's Instagram professional account in one of two ways: through the
Facebook Page it is linked to (Facebook Login, the Meta app), or on its own (Instagram Login, the
Meta app's Instagram product with its own app id and secret). The adapter is
`rust/crates/adapters/jt_meta`; its crate and module docs hold the calls and the error mapping.

This page is for the operator: what the Instagram Login product must offer in Meta's app dashboard,
the environment, and what an existing account must do after a permission is added. No key or
secret belongs on this page, in Git or in a chat: they live in the hosts' environment files only.

## 1. Environment

| Variable | What |
|---|---|
| `JEETA_INSTAGRAM_APP_ID`, `JEETA_INSTAGRAM_APP_SECRET` | the Instagram Login product's app id and secret (both or neither) |
| `JEETA_INSTAGRAM_COMMENT_SCOPES` | `1` to ask for the comment permissions too (off by default; turn on only after Meta's App Review approved them, spec 2026-10-30-inbox-comments-marketplace-design.md §11) |
| `JEETA_INSTAGRAM_MESSAGE_SCOPES` | `1` to ask for `instagram_business_manage_messages` too, so an Instagram Login account's direct messages connect without a Facebook Page (off by default; turn on only once the Instagram product offers the permission, §4: Instagram refuses a whole sign-in that asks for one it does not) |

## 2. The permissions Instagram Login asks for

At every sign-in Jeeta asks Instagram Login for (`jt_meta::INSTAGRAM_SCOPES`):

| Permission | Why |
|---|---|
| `instagram_business_basic` | the account itself |
| `instagram_business_content_publish` | Studio publishes the account's posts |
| `instagram_business_manage_insights` | Studio reads the account's and its posts' counters (spec D29, from 2026-11-04) |

and, while `JEETA_INSTAGRAM_COMMENT_SCOPES` is on, `instagram_business_manage_comments` and
`instagram_business_manage_messages` (comments and private replies); while
`JEETA_INSTAGRAM_MESSAGE_SCOPES` is on, `instagram_business_manage_messages` (direct messages, §4;
asked for once when both flags are on).

**In Meta's app dashboard**, the Instagram product's Instagram Login settings must offer every
permission above, `instagram_business_manage_insights` included. After enabling it, check with one
sign-in on staging that Instagram's consent page lists it.

**Advanced Access: unverified.** Whether `instagram_business_manage_insights` needs Advanced Access
(and so App Review) before accounts that are not the app's testers can grant it has not been
checked. Until it is, try one sign-in with a non-tester account on staging after enabling it, and
record the result here (no account names or ids).

## 3. Accounts connected before the insights permission

An account connected through Instagram Login before 2026-11-04 holds a grant without
`instagram_business_manage_insights`. It still publishes, but Studio cannot measure it. Jeeta says
so rather than calling it unsupported:

- its probe reports `insights: false`;
- its capability card says to reconnect (`connector.health` gives it `measure: reconnect`);
- the Studio overview's organic lane gives the reason `connector_reconnect_required` when that is
  all its accounts lack.

The fix is the owner's: **Kabiliyetler → the account's card → Yeniden bağla**, accepting the new permission
on Instagram's consent page. Nothing else changes for the account.

## 4. Direct messages through Instagram Login

An account connected through Instagram Login has no Facebook Page, so its direct messages
(`instagram_dm`) cannot come through Facebook Login. With `JEETA_INSTAGRAM_MESSAGE_SCOPES` on:

- Instagram Login asks for `instagram_business_manage_messages` (`jt_meta::INSTAGRAM_MESSAGE_SCOPES`);
  off, its request is byte for byte what it was before.
- "Instagram mesajları" signs in through Instagram Login when the workspace's Instagram account
  was connected that way (or there is no Meta app); otherwise through Facebook Login, as before
  (`connector::start_oauth`). A grant holding the permission lists the account as `instagram` and
  `instagram_dm` together, and confirming it renews the account's existing `instagram` capability
  in place (same capability: its posts and history stay) and creates its `instagram_dm`.
- Each connection step subscribes the account (`POST graph.instagram.com/{ig-id}/subscribed_apps`)
  to `messages,messaging_postbacks`, beside `comments,live_comments` when comments are granted, and
  then `message_echoes` too (Meta's fields reference lists the echoes under the comment
  permission). A refused subscription is asked once more with the fields of before the extras.
- A message Meta delivers to `/hooks/meta` (signed with the Instagram app's secret) is routed by
  the entry's account to `instagram_dm`; a reply goes out as `POST graph.instagram.com/{ig-id}/messages`
  with the account's token (at most 1000 bytes), and only within 24 hours of the person's last
  message (Instagram's standard messaging window; the inbox refuses later replies).

**In Meta's app dashboard**, before turning the flag on:

1. Instagram product → API setup with Instagram business login: add
   `instagram_business_manage_messages` to the permissions it offers.
2. Instagram product → webhooks (Instagram Login): the callback URL is the Meta webhook
   (`{JEETA_PUBLIC_BASE_URL}/hooks/meta`, `connector.hooks` shows it) with the Meta app's verify
   token (`JEETA_META_VERIFY_TOKEN`); subscribe the app to `messages` and `messaging_postbacks`
   (and `message_echoes` when comments are on). An account receives only the fields the app is
   subscribed to.
3. The app must be Live to receive webhooks for its users. For accounts that do not have a role on
   the app, `instagram_business_manage_messages` needs Advanced Access, which App Review grants;
   until then only accounts with a role on the app (and on the Instagram account) can grant it.

Then turn the flag on, deploy, and check with one sign-in on staging that Instagram's consent page
lists the messages permission. The owner then reconnects: **Kabiliyetler → the Instagram account's
card → Yeniden bağla** (or **Bağla → Meta → Instagram mesajları**), accepts the permission, and on
the panel's return page connects the account (shown as Instagram + Instagram mesajları).

**Unverified:** whether the Instagram account must also allow access to its messages in its own
app settings (Messages → Connected tools) under Instagram Login, as Facebook Login's messaging
needs; check it on the first account if no message arrives.

## 5. Files in direct messages (Instagram and Messenger)

A direct message's attachments (`messaging.message.attachments[]`), whether the customer sent them
or the business sent them from the Instagram or Messenger app (the echo), are stored with the
message: its text starts with a marker naming the first one, the customer's text on the next line.
Instagram's and Messenger's webhooks name a file only by an address on Meta's media CDN
(`payload.url`), never a media id. The `inbox_media` job reads that address from the stored event
(it is never copied anywhere else, and the person's erasure masks it), follows it only on one of
Meta's media hosts (`lookaside.fbsbx.com`, `cdn.fbsbx.com` where Messenger serves voice clips and
files, `*.cdninstagram.com`, `*.fbcdn.net`, the `meta` entries of the egress allowlist) over HTTPS
with no token and no redirect, and checks the file by its bytes. When the address no longer serves it, the job asks Meta for the message again with the
account's own token (`GET /{message-id}?fields=attachments`, on `graph.instagram.com` for an
Instagram Login account, on Graph for a Page) and follows the fresh address the same way, taking
it only when Meta's answer lists exactly the attachments the webhook named and the one at the
file's place is of the file's kind (a photo's `image_data`, a video's `video_data`, an audio's or
a document's `file_url`); otherwise nothing is guessed. Meta answers this for a conversation's
latest 20 messages only, so an older file ends `failed` `expired`.

| Attachment | The message's text | Kept as |
|---|---|---|
| `image` (a GIF too) | `[image]` | `image`, at most 8 MiB |
| Messenger sticker (`sticker`, or an `image` with a `sticker_id`) | `[sticker]` | `image` |
| `audio` (a voice message) | `[audio]` | `audio`, at most 16 MiB |
| `video` | `[video]` | `video`, at most 25 MiB |
| `file` | `[document]` | `document`, a download only |
| `share`, `ig_post` | `[shared post: title]` (`[shared post]` without one), then its page's address on the next line when it names one | its image, when its address is on one of Meta's media hosts |
| `reel`, `ig_reel` | `[reel: title]` (`[reel]`), then its page's address on the next line when it names one | its video, when its address is on one of Meta's media hosts |
| `story_mention` | `[story mention]` | nothing: Meta's terms forbid storing its media (it can be looked at from the thread, below) |
| a reply to the business's story (`reply_to.story`) | `[story reply]`, the text after it | nothing, as a mention |
| Messenger link (`fallback`) | `[link: title]` | nothing |
| view-once (`ephemeral`), `is_unsupported`, a template, a type not known | `[unsupported]` | nothing |

A message received before this release with no text is given its marker, and its files are
fetched, the first time its page is read in the panel; never for a person who was erased.

**A shared reel or post is a link, not a file**, unless its address is on one of Meta's media hosts
(the rule the fetch keeps, decided by the address, whatever the attachment's type). With an
Instagram Login account a shared reel names its page (`https://www.instagram.com/reel/<code>/`):
no file is recorded for it, and the page's address is kept on the line after the marker, only
when it is `https` on `instagram.com`, `www.instagram.com`, `facebook.com`, `www.facebook.com` or
`fb.watch`, without its query, one line of at most 200 characters (any other address is not
kept). The panel shows it as a link that opens in a new tab; the automatic replies' model is told
it is a link to a reel or post it cannot open. A message stored before with the marker alone gains
the address the first time its page is read, from its event (never for an erased person); in the
same read, a file row the release before recorded for such a page and gave up on (`failed`,
`expired`, found by its event) is removed, so the thread no longer says a file was lost.

### Sending files (Instagram and Messenger)

A person in the panel and an agent (`jeeta.inbox.reply`, `jeeta.inbox.send` with
`files [{file_id} or {material_id}]`) send one file per message, any studio upload of the
workspace (whoever may reply may send the workspace's uploads, as `image {file_id}` always could)
or a library material that may be shared, of a kind the channel takes by its bytes (nothing is
converted):

| Channel | Takes | At most |
|---|---|---|
| Instagram (Instagram Login and Page-linked) | `image` JPEG, PNG | 8 MiB |
| | `video` MP4, MOV, WebM; `audio` AAC, M4A, WAV | 25 MiB |
| | `file` PDF | 20 MB (studio's PDF upload bound) |
| Messenger (**unverified**: Meta's size table could not be read) | `image` JPEG, PNG, GIF | 25 MB (studio's image upload bound) |
| | `video` MP4; `audio` MP3, AAC, M4A, WAV | 25 MiB |
| | `file` PDF; Office, TXT | 20 MB; 10 MiB |

Instagram's OGG and AVI video are not taken: their bytes are not told apart here. The message is
`POST /me/messages` (Instagram Login: `graph.instagram.com/{account}/messages`; a Page: Graph,
`messaging_type: RESPONSE`, `is_reusable: false`) with `message.attachment {type, payload {url}}`:
Meta fetches the file from the workspace's file store at an address signed for that one send and
that one file, served as its checked type (a document with its stored name), valid 15 minutes,
never logged or stored, while it answers the request: a file sent was fetched. Without a public
base URL the send is refused `public_base_url_not_configured` before it is queued. No text rides
with an attachment, so a file with text goes as two messages, the file first, then the text, which
goes only once the file was sent (a file that failed or whose outcome is unknown refuses it:
`file_part_not_sent`). The thread stores the file's message with the marker its echo reads as
(`[image]`, `[video]`, `[audio]`, `[document]`) and the file as an outbound row of it; Meta's echo
of the send binds to that message (by the provider id its receipt stored, or, when the echo comes
first, by that body while the send is in flight), so no second message or file row is recorded.
The old `image {file_id}` argument now goes here too (it used to be refused
`images_not_supported_on_channel`). Known limit: an echo with the same generic body arriving while
another send of ours is in flight could bind to that one, as a text's echo with the same text can.

### Stories, looked at from the thread

A story mention and a story reply keep the story's address in their stored event only
(`attachments[].payload.url` of the `story_mention`, `reply_to.story.url`). Meta's terms let the
address be kept, forbid storing or caching the media, and ask for a placeholder once the story no
longer renders (deleted, or past its 24 hours). So the panel offers "Hikâyeyi gör" on such a
message: only when a person who may read the conversation (`inbox.work`) presses it, the server
reads the address in memory (`GET /api/inbox/messages/{message_id}/story`, `inbox.message_story`,
panel only): on Meta's media hosts only, over HTTPS, with no token, no redirect and no fresh
address asked of Meta, at most 25 MiB, within 20 s. It answers the bytes themselves, from the
panel's own origin, with the type they are (a JPEG, PNG, WebP or GIF image, or a video), never
cached (`Cache-Control: no-store`) and never written to the file store; the address itself is
never in the answer, so the browser never learns it. Each look is recorded (`inbox.story.opened`,
the message and whether it was a mention or a reply, never the address). A story the address no
longer serves, or bytes that are no image or video, is `CONFLICT` `story_unavailable`, and the
panel says quietly "Bu hikâye artık görüntülenemiyor." At most 4 stories are read at once in the
process; a look beyond them is `UPSTREAM_UNAVAILABLE` `story_busy` and the panel says to try again
shortly, with a button that asks once more. Nothing is read for an erased person or
from a masked event. A story is never shown to the automatic replies' model, and not to an agent
over MCP in this release.

Why through the server rather than handing the address to the browser: the panel's own policy
(`frame-ancestors 'none'` only) would let an `<img>` load Meta's CDN directly, but the address
would then sit in our answers' bodies and in each browser's history and network log, and each
person's browser would call Meta's CDN itself; read by the server, the address never leaves it,
the same host and size rules as every other Meta media fetch apply, and each look is recorded.

### Unsent messages

A customer who unsends a message (or the business, from the Instagram or Messenger app) makes Meta
send its `mid` again with `message.is_deleted: true`. It is stored as `<mid>:deleted` (a `Status`
of the message, never the message itself) and the message stored for that `mid` is deleted: its
text becomes `[deleted]` ("Müşteri bu mesajı sildi", or "Bu mesajı sildin" for the business's own),
its files' rows end `deleted` (`unsent`) and their bytes go from the store, and its stored event is
masked as a person's erasure masks one (marked `unsent`, its raw delivery body removed: migration
`0062_chat_content_every_kind`), so neither its text nor its attachments' addresses can be read
again. A deletion for a message never stored stores nothing itself (an event not yet filed is
masked and never filed); a message that comes after its deletion (Meta retried a delivery that
failed on our side) finds it by its key and is filed as `[deleted]`, with no file, its event
masked, opening no window and asking no reply. A deletion delivered twice is one. The raw body of
the deletion's message's delivery is removed from whichever event of that delivery holds it (the
events received with it at the same instant). A deletion opens no automatic reply and no reply window, and changes nothing already
sent; the conversation's state, order and times stay.

**Unverified (staging only):** whether `GET /{message-id}?fields=attachments` answers on
`graph.instagram.com` (Meta's Instagram Login page shows only `id,created_time,from,to,message`);
without it an expired address ends `expired`. Whether Meta's answer lists the same attachments as
the webhook (a shared post or a story mention left out would make the counts differ, and the file
then ends `expired` rather than risk another's address).
