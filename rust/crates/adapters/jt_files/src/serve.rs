//! The signed retrieval route, `GET /files/{id}?workspace&expires&signature[&purpose]`
//! ([`router`]): a file the store keeps, while its address is signed for ([`crate::verify_for`]),
//! served as a stream (`FileStore::read_stream`) with its length announced. Neither a large file
//! nor many reads of one at once (a ten-minute `push_file` address that leaked, say) are held in
//! memory whole.
//!
//! - **Checked before it is answered, where it fits.** The file's first chunk (up to
//!   [`crate::READ_CHUNK`] bytes) is read before anything is sent, and the store gives out the
//!   chunk that completes a file only once its hash is the header's: a file that fits in one chunk
//!   (most screenshots) and fails its check, an empty one included, is `404`. A larger one that
//!   fails is cut off short of its announced length, which a client reads as an error.
//! - **A few at a time, per workspace.** A response holds three turns until its last byte is taken
//!   or it is dropped: one of its file's ([`READS_PER_FILE`], so one leaked address cannot take a
//!   workspace's pool), one of its workspace's pool for its use ([`READS_PER_WORKSPACE`]; a
//!   workspace's providers fetching its media and its devices downloading files never share a
//!   pool, so a bridge's downloads never hold up a publish), and one of the process-wide ceiling
//!   ([`MAX_CONCURRENT_READS`], a backstop). They are taken in that order, together within
//!   [`READ_TURN_WAIT`]; a request that gets them not in time is `503` with `Retry-After`. One
//!   workspace's readers never hold up another's, unless every workspace together reaches the
//!   ceiling. The workspace is the address's own, verified before any turn is taken.
//! - **Never held by a reader that stopped.** A response whose client takes nothing for
//!   [`READ_IDLE`], or that runs past [`READ_DEADLINE`], is cut off: its turns and its open file
//!   are let go then (a watchdog does it, since a client that stopped reading stops the body being
//!   asked for more), and the client sees the body end short of its length.
//!
//! An address is a provider's (signed without a purpose, as studio hands its media to Meta and
//! TikTok), a device's (`purpose=device`, signed with it: a `push_file` download, an agent's
//! `file_url`), a mail attachment's (`purpose=attachment`: a person's download from the inbox,
//! spec 2026-10-30-leads-pool-outreach-design.md §3.15) or a person's preview in the panel
//! (`purpose=preview`, design 2026-11-29 §5.6), or a provider's for one file sent to a customer
//! (`purpose=send` with `send` and `type`, signed with them: one send of one file, served whole
//! and checked as that type, a document with its stored name, for at most
//! `MAX_SEND_URL_LIFETIME`). A request for anything else (an address that does not verify, another
//! purpose, a send's parameters on another purpose's address, a file that is not there) is `404`.
//!
//! A preview, and only a preview, is served by byte range, as a browser seeking a `<video>` asks
//! (Safari plays nothing from a server without ranges): one `bytes=a-b`, `a-` or `-n` range
//! ([`range_ask`]) answers `206` with its part, read alone and unchecked (a part has no hash of its
//! own: spec 2026-11-03 D41 as design 2026-11-29 D16 amends it) and `Content-Range`; one that
//! names no byte of the file `416`; several ranges, a `Range` this route does not read (a
//! malformed or backwards one, another unit) or one under `If-Range` (which no validator of this
//! route's can match) the whole file, as RFC 9110 lets a server ignore them. Every preview answer
//! says `Accept-Ranges: bytes` and may be kept by the browser for the address's remaining life,
//! at most [`PREVIEW_MAX_AGE`], since a file's bytes never change. Previews take turns of their
//! own, apart from everyone else's at every level: their workspace's pool
//! ([`PREVIEWS_PER_WORKSPACE`]), their file's ([`READS_PER_FILE`] previews of one file) and their
//! ceiling ([`MAX_CONCURRENT_PREVIEWS`]), so a person's previews never wait on, or hold up, a
//! provider fetching media to publish, not even of the same file. A
//! provider's, a device's and an attachment's address ignore `Range` as before: always the whole,
//! checked file, `no-store`.
//!
//! A small picture (`purpose=small`) is a list's tile: a JPEG the store makes of a stored picture
//! once and keeps ([`FileStore::small_picture`]), held in memory whole since it is a few tens of
//! kilobytes, and kept by the browser as a preview is.
//!
//! A mail attachment is served as a download only, whatever it holds: `Content-Type:
//! application/octet-stream`, `Content-Disposition: attachment` with its stored name
//! (`filename*=UTF-8''…`, RFC 6266 and RFC 8187), `nosniff` and a `Content-Security-Policy` of
//! `sandbox` ([`ATTACHMENT_POLICY`]), so an HTML file a customer mailed never runs in the panel's
//! origin.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration as StdDuration;

use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use jt_app::ports::{
    Clock,
    files::{ByteRange, ByteSource, FileStore},
};
use jt_app::usecases::files::OCTET_STREAM;
use jt_studio::FileId;
use jt_tenancy::WorkspaceId;
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;

/// How many files one workspace is served at once in each of its pools: its providers' fetches,
/// and its devices' downloads and file addresses.
pub const READS_PER_WORKSPACE: usize = 8;
/// How many files one workspace is served at once for its people's previews: a pool of its own,
/// larger, since a preview of several clips holds a read of each it plays and preloads.
pub const PREVIEWS_PER_WORKSPACE: usize = 12;
/// How many small pictures one workspace is served at once: a pool of their own, so a list full
/// of them never waits on a video somebody plays.
pub const SMALL_PER_WORKSPACE: usize = 48;
/// How many small pictures the route serves at once, process-wide: apart from every other read.
const MAX_CONCURRENT_SMALL: usize = 192;
/// How many reads of one file run at once.
pub const READS_PER_FILE: usize = 3;
/// How many files the route serves at once, process-wide: a backstop under the workspaces' pools.
/// Each read holds an open file and a chunk of it while its client takes it.
pub const MAX_CONCURRENT_READS: usize = 96;
/// How many previews the route serves at once, process-wide: a backstop of their own, so every
/// workspace's previews together never take a provider's turn.
pub const MAX_CONCURRENT_PREVIEWS: usize = 96;
/// How long a request waits for its turns before it is answered `503`.
pub const READ_TURN_WAIT: StdDuration = StdDuration::from_secs(10);
/// How long a response may go without its client taking a chunk (or the store yielding one)
/// before it is cut off.
pub const READ_IDLE: StdDuration = StdDuration::from_secs(30);
/// The longest one response may take, however steadily its client reads: the device bridge's own
/// bound on a transfer (`Timing::transfer_timeout`, 30 minutes). The largest file the store keeps
/// (studio's 200 MB video limit) is read within it at about 111 KB/s or faster.
pub const READ_DEADLINE: StdDuration = StdDuration::from_secs(30 * 60);
/// The purpose a device's address is signed with (`purpose=device`).
pub const DEVICE_PURPOSE: &str = "device";
/// The purpose a mail attachment's download address is signed with (`purpose=attachment`).
pub const ATTACHMENT_PURPOSE: &str = "attachment";
/// The purpose a person's preview address is signed with (`purpose=preview`).
pub const PREVIEW_PURPOSE: &str = "preview";
/// The purpose a small picture's address is signed with (`purpose=small`).
pub const SMALL_PURPOSE: &str = "small";
/// The purpose of a provider's address for one file sent to a customer (`purpose=send`, with
/// `send` and `type`, signed with them: [`crate::verify_send`]).
pub const SEND_PURPOSE: &str = "send";
/// The longest a browser may keep a preview answer, in seconds (`Cache-Control: private,
/// max-age=`): an hour, the life a preview address is signed for (design 2026-11-29 §5.6), and
/// never past the address's own expiry.
pub const PREVIEW_MAX_AGE: i64 = 3600;
/// The `Content-Security-Policy` of a mail attachment's download: `sandbox` (spec §3.15), and
/// `frame-ancestors 'none'`, so the server's security headers keep it rather than put their own
/// in its place (`jt_panel_http::security_headers` keeps only a policy that forbids framing).
pub const ATTACHMENT_POLICY: &str = "sandbox; frame-ancestors 'none'";

/// The route's limits ([`router_with_limits`]); [`router`] uses the constants above.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadLimits {
    /// [`MAX_CONCURRENT_READS`].
    pub global: usize,
    /// [`MAX_CONCURRENT_PREVIEWS`].
    pub previews_global: usize,
    /// [`READS_PER_WORKSPACE`].
    pub per_workspace: usize,
    /// [`PREVIEWS_PER_WORKSPACE`].
    pub previews_per_workspace: usize,
    /// [`READS_PER_FILE`].
    pub per_file: usize,
    /// [`READ_TURN_WAIT`].
    pub turn_wait: StdDuration,
    /// [`READ_IDLE`].
    pub idle: StdDuration,
    /// [`READ_DEADLINE`].
    pub deadline: StdDuration,
}

impl Default for ReadLimits {
    fn default() -> Self {
        ReadLimits {
            global: MAX_CONCURRENT_READS,
            previews_global: MAX_CONCURRENT_PREVIEWS,
            per_workspace: READS_PER_WORKSPACE,
            previews_per_workspace: PREVIEWS_PER_WORKSPACE,
            per_file: READS_PER_FILE,
            turn_wait: READ_TURN_WAIT,
            idle: READ_IDLE,
            deadline: READ_DEADLINE,
        }
    }
}

/// Whose read an address is: which of its workspace's pools it takes a turn from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Use {
    /// A provider's fetch of studio media (an address signed without a purpose).
    Provider,
    /// A device's download, or an agent's `file_url` (`purpose=device`).
    Device,
    /// A person's download of a mail attachment (`purpose=attachment`).
    Attachment,
    /// A person's preview in the panel (`purpose=preview`), served by byte range.
    Preview,
    /// A picture small enough for a list (`purpose=small`).
    Small,
}

/// A file's turns: a preview's and a small picture's apart from every other use's.
type FileKey = (WorkspaceId, FileId, Option<Use>);

/// The turns of every read: one semaphore per file (previews of it apart), one per workspace and
/// [`Use`], and the ceiling (previews' apart). A file's or a pool's semaphore is made when it is
/// first asked for, and dropped once no read holds or waits for it.
struct Turns {
    limits: ReadLimits,
    global: Arc<Semaphore>,
    previews: Arc<Semaphore>,
    small: Arc<Semaphore>,
    pools: StdMutex<HashMap<(WorkspaceId, Use), Arc<Semaphore>>>,
    files: StdMutex<HashMap<FileKey, Arc<Semaphore>>>,
}

/// The three turns a response holds (see the module docs).
struct Turn {
    _file: OwnedSemaphorePermit,
    _pool: OwnedSemaphorePermit,
    _global: OwnedSemaphorePermit,
}

/// The semaphore of `key` in `map`, with `permits` when it is made; semaphores nobody else holds
/// (no read holds a turn of them or waits for one) are dropped on the way.
fn semaphore<K: Eq + std::hash::Hash>(
    map: &StdMutex<HashMap<K, Arc<Semaphore>>>,
    key: K,
    permits: usize,
) -> Arc<Semaphore> {
    let mut map = map
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    map.retain(|_, s| Arc::strong_count(s) > 1);
    map.entry(key)
        .or_insert_with(|| Arc::new(Semaphore::new(permits)))
        .clone()
}

impl Turns {
    fn new(limits: ReadLimits) -> Self {
        Turns {
            limits,
            global: Arc::new(Semaphore::new(limits.global)),
            previews: Arc::new(Semaphore::new(limits.previews_global)),
            small: Arc::new(Semaphore::new(MAX_CONCURRENT_SMALL)),
            pools: StdMutex::default(),
            files: StdMutex::default(),
        }
    }

    /// The turns of a read of file `id` of workspace `ws` for `use_`, within
    /// [`ReadLimits::turn_wait`]; `None` when they do not come in time.
    async fn take(&self, ws: WorkspaceId, id: FileId, use_: Use) -> Option<Turn> {
        let apart = matches!(use_, Use::Preview | Use::Small).then_some(use_);
        let file = semaphore(&self.files, (ws, id, apart), self.limits.per_file);
        let permits = match use_ {
            Use::Preview => self.limits.previews_per_workspace,
            Use::Small => SMALL_PER_WORKSPACE,
            Use::Provider | Use::Device | Use::Attachment => self.limits.per_workspace,
        };
        let pool = semaphore(&self.pools, (ws, use_), permits);
        let global = match use_ {
            Use::Preview => self.previews.clone(),
            Use::Small => self.small.clone(),
            Use::Provider | Use::Device | Use::Attachment => self.global.clone(),
        };
        let all = async move {
            let file = file.acquire_owned().await.ok()?;
            let pool = pool.acquire_owned().await.ok()?;
            let global = global.acquire_owned().await.ok()?;
            Some(Turn {
                _file: file,
                _pool: pool,
                _global: global,
            })
        };
        tokio::time::timeout(self.limits.turn_wait, all)
            .await
            .ok()
            .flatten()
    }
}

#[derive(Clone)]
struct Retrieval {
    store: Arc<dyn FileStore>,
    clock: Arc<dyn Clock>,
    key: [u8; 32],
    limits: ReadLimits,
    turns: Arc<Turns>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SignedQuery {
    workspace: WorkspaceId,
    expires: i64,
    signature: String,
    #[serde(default)]
    purpose: Option<String>,
    /// A send's address only: the send (its outbox entry) it was signed for.
    #[serde(default)]
    send: Option<uuid::Uuid>,
    /// A send's address only: the type the file is served as.
    #[serde(default, rename = "type")]
    mime: Option<String>,
}

/// The signed retrieval route (see the module docs), with the default [`ReadLimits`].
pub fn router(store: Arc<dyn FileStore>, clock: Arc<dyn Clock>, key: [u8; 32]) -> axum::Router {
    router_with_limits(store, clock, key, ReadLimits::default())
}

/// [`router`] with these limits.
pub fn router_with_limits(
    store: Arc<dyn FileStore>,
    clock: Arc<dyn Clock>,
    key: [u8; 32],
    limits: ReadLimits,
) -> axum::Router {
    let turns = Arc::new(Turns::new(limits));
    axum::Router::new()
        .route("/files/{id}", axum::routing::get(retrieve))
        .with_state(Retrieval {
            store,
            clock,
            key,
            limits,
            turns,
        })
}

/// What a `Range` header asks of a preview (RFC 9110 §14.2), as [`range_ask`] reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeAsk {
    /// The whole file: no `Range`, or one the route does not read (another unit, a range that is
    /// malformed or ends before it starts), which RFC 9110 lets a server ignore.
    Whole,
    /// One range.
    One(ByteRange),
    /// More than one range, which the route does not serve: it is ignored (the whole file).
    Several,
}

/// What the `Range` header `value` asks for: one `bytes=a-b`, `a-` or `-n` range (the unit in any
/// case, spaces around the range and empty list elements allowed), several, or the whole file.
pub fn range_ask(value: Option<&str>) -> RangeAsk {
    let Some(value) = value else {
        return RangeAsk::Whole;
    };
    let Some((unit, set)) = value.trim().split_once('=') else {
        return RangeAsk::Whole;
    };
    if !unit.trim_end().eq_ignore_ascii_case("bytes") {
        return RangeAsk::Whole;
    }
    let digits = |s: &str| -> Option<u64> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse().ok()
    };
    let mut ranges = Vec::new();
    for spec in set.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let Some((first, last)) = spec.split_once('-') else {
            return RangeAsk::Whole;
        };
        let range = match (first, last) {
            ("", len) => digits(len).map(|len| ByteRange::Last { len }),
            (start, "") => digits(start).map(|start| ByteRange::From { start, end: None }),
            (start, end) => match (digits(start), digits(end)) {
                (Some(start), Some(end)) if start <= end => Some(ByteRange::From {
                    start,
                    end: Some(end),
                }),
                _ => None,
            },
        };
        let Some(range) = range else {
            return RangeAsk::Whole;
        };
        ranges.push(range);
    }
    match ranges.as_slice() {
        [] => RangeAsk::Whole,
        [one] => RangeAsk::One(*one),
        _ => RangeAsk::Several,
    }
}

/// `Cache-Control` of a preview answer whose address expires at `expires` (Unix seconds), at
/// `now`: private, for what is left of the address's life, at most [`PREVIEW_MAX_AGE`].
fn preview_cache(expires: i64, now: time::OffsetDateTime) -> String {
    let left = expires.saturating_sub(now.unix_timestamp());
    format!("private, max-age={}", left.clamp(0, PREVIEW_MAX_AGE))
}

/// `416` for a preview whose range names no byte of the file of `size` bytes.
fn unsatisfiable(size: u64) -> Response {
    (
        StatusCode::RANGE_NOT_SATISFIABLE,
        [
            (header::CONTENT_RANGE, format!("bytes */{size}")),
            (header::ACCEPT_RANGES, "bytes".into()),
            (header::CACHE_CONTROL, "private, no-store".into()),
        ],
    )
        .into_response()
}

/// The body of a response serving `bytes` while it holds `turn`: its first chunk read now (within
/// `limits.idle`), then the rest as its client takes it, cut off as the module docs say. `None`
/// when the first chunk cannot be read (a file that fits in it and fails its check, an empty one
/// included, or a part that cannot be read).
async fn served(mut bytes: Box<dyn ByteSource>, turn: Turn, limits: ReadLimits) -> Option<Body> {
    // The first chunk before anything is answered: a file that fits in it is checked whole.
    let Ok(Ok(first)) = tokio::time::timeout(limits.idle, bytes.next_chunk()).await else {
        return None;
    };
    let held = Arc::new(Mutex::new(
        first.is_some().then(|| Held { bytes, _turn: turn }),
    ));
    let activity = Arc::new(Activity {
        started: Instant::now(),
        last: StdMutex::new(Instant::now()),
        cut: AtomicBool::new(false),
    });
    if first.is_some() {
        watch(held.clone(), activity.clone(), limits);
    }
    let body = Served {
        first,
        held,
        activity,
        limits,
    };
    Some(Body::from_stream(body.into_stream()))
}

/// A preview's one range of file `id`: `206` with its part, `416` when it names no byte of the
/// file, `404` when the file is not there or its part cannot be read.
async fn part(
    s: &Retrieval,
    ws: WorkspaceId,
    id: FileId,
    range: ByteRange,
    turn: Turn,
    cache: String,
) -> Response {
    let Ok(file) = s.store.read_range_stream(ws, id, range).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some((start, len)) = file.part else {
        return unsatisfiable(file.size_bytes);
    };
    let Some(body) = served(file.bytes, turn, s.limits).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let end = start + len - 1;
    (
        StatusCode::PARTIAL_CONTENT,
        [
            (header::CONTENT_TYPE, file.mime),
            (header::CONTENT_LENGTH, len.to_string()),
            (
                header::CONTENT_RANGE,
                format!("bytes {start}-{end}/{}", file.size_bytes),
            ),
            (header::ACCEPT_RANGES, "bytes".into()),
            (header::CACHE_CONTROL, cache),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
        ],
        body,
    )
        .into_response()
}

async fn retrieve(
    State(s): State<Retrieval>,
    Path(id): Path<FileId>,
    Query(q): Query<SignedQuery>,
    headers: HeaderMap,
) -> Response {
    let now = s.clock.now();
    let purpose = q.purpose.as_deref();
    let use_ = match purpose {
        None | Some(SEND_PURPOSE) => Use::Provider,
        Some(DEVICE_PURPOSE) => Use::Device,
        Some(ATTACHMENT_PURPOSE) => Use::Attachment,
        Some(PREVIEW_PURPOSE) => Use::Preview,
        Some(SMALL_PURPOSE) => Use::Small,
        Some(_) => return StatusCode::NOT_FOUND.into_response(),
    };
    // A send's address names its send and type, and only a send's does.
    let send = match (purpose, q.send, q.mime.as_deref()) {
        (Some(SEND_PURPOSE), Some(send), Some(mime)) => Some((send, mime.to_owned())),
        (Some(SEND_PURPOSE), _, _) | (_, Some(_), _) | (_, _, Some(_)) => {
            return StatusCode::NOT_FOUND.into_response();
        }
        _ => None,
    };
    let verified = match &send {
        Some((send, mime)) => crate::verify_send(
            &s.key,
            q.workspace,
            id,
            q.expires,
            *send,
            mime,
            &q.signature,
            now,
        ),
        None => crate::verify_for(
            &s.key,
            q.workspace,
            id,
            q.expires,
            purpose,
            &q.signature,
            now,
        ),
    };
    if verified.is_err() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(turn) = s.turns.take(q.workspace, id, use_).await else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::RETRY_AFTER, "5")],
        )
            .into_response();
    };
    if use_ == Use::Small {
        let Ok(bytes) = s.store.small_picture(q.workspace, id).await else {
            return StatusCode::NOT_FOUND.into_response();
        };
        return (
            [
                (header::CONTENT_TYPE, "image/jpeg".to_owned()),
                (header::CACHE_CONTROL, preview_cache(q.expires, now)),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
            ],
            bytes,
        )
            .into_response();
    }
    // Only a preview reads `Range`; under `If-Range` it is the whole file, since this route gives
    // no validator a client could hold.
    let preview = use_ == Use::Preview;
    let ask = if preview && !headers.contains_key(header::IF_RANGE) {
        range_ask(
            headers
                .get(header::RANGE)
                .and_then(|value| value.to_str().ok()),
        )
    } else {
        RangeAsk::Whole
    };
    let cache = if preview {
        preview_cache(q.expires, now)
    } else {
        "private, no-store".into()
    };
    match ask {
        RangeAsk::One(range) => return part(&s, q.workspace, id, range, turn, cache).await,
        // Several ranges are ignored, as RFC 9110 lets a server: the whole file.
        RangeAsk::Several | RangeAsk::Whole => {}
    }
    let Ok(file) = s.store.read_stream(q.workspace, id).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(body) = served(file.bytes, turn, s.limits).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let length = file.size_bytes.to_string();
    if use_ == Use::Attachment {
        return (
            [
                (header::CONTENT_TYPE, OCTET_STREAM.to_owned()),
                (header::CONTENT_DISPOSITION, disposition(&file.filename)),
                (header::CONTENT_LENGTH, length),
                (header::CACHE_CONTROL, "private, no-store".into()),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
                (header::CONTENT_SECURITY_POLICY, ATTACHMENT_POLICY.into()),
            ],
            body,
        )
            .into_response();
    }
    // A send's file is served as the type its bytes were found to be when the send was queued
    // (signed with the address); a document with its stored name, which the provider may show.
    if let Some((_, mime)) = send {
        let mut response = (
            [
                (header::CONTENT_LENGTH, length),
                (header::CACHE_CONTROL, "private, no-store".into()),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
            ],
            body,
        )
            .into_response();
        let document = !["image/", "audio/", "video/"]
            .iter()
            .any(|p| mime.starts_with(p));
        if let Ok(value) = header::HeaderValue::from_str(&mime) {
            response.headers_mut().insert(header::CONTENT_TYPE, value);
        }
        if document && let Ok(value) = header::HeaderValue::from_str(&disposition(&file.filename)) {
            response
                .headers_mut()
                .insert(header::CONTENT_DISPOSITION, value);
        }
        return response;
    }
    let mut response = (
        [
            (header::CONTENT_TYPE, file.mime),
            (header::CONTENT_LENGTH, length),
            (header::CACHE_CONTROL, cache),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
        ],
        body,
    )
        .into_response();
    if preview {
        response.headers_mut().insert(
            header::ACCEPT_RANGES,
            header::HeaderValue::from_static("bytes"),
        );
    }
    response
}

/// `Content-Disposition` of a download named `name`: `attachment; filename*=UTF-8''` and the
/// name's UTF-8 bytes, every byte but RFC 8187's `attr-char` percent-encoded (so no quote, space,
/// semicolon or control character reaches the header). A blank name reads `attachment`.
pub(crate) fn disposition(name: &str) -> String {
    let name = if name.trim().is_empty() {
        "attachment"
    } else {
        name
    };
    let mut out = String::from("attachment; filename*=UTF-8''");
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// What a response being served holds while its client takes it: the rest of the file, and its
/// turns.
struct Held {
    bytes: Box<dyn ByteSource>,
    _turn: Turn,
}

/// When a response began, when its client last took a chunk, and whether it was cut off.
struct Activity {
    started: Instant,
    last: StdMutex<Instant>,
    cut: AtomicBool,
}

impl Activity {
    fn touch(&self) {
        if let Ok(mut last) = self.last.lock() {
            *last = Instant::now();
        }
    }

    fn last(&self) -> Instant {
        self.last.lock().map_or(self.started, |last| *last)
    }
}

/// A response's body: its first chunk, read already, then the rest as its client takes it.
struct Served {
    first: Option<Vec<u8>>,
    held: Arc<Mutex<Option<Held>>>,
    activity: Arc<Activity>,
    limits: ReadLimits,
}

impl Drop for Served {
    /// A response dropped part way (its client went away) lets go of its file and its turn at
    /// once; when the lock is busy, the watchdog does it at its next look.
    fn drop(&mut self) {
        if let Ok(mut held) = self.held.try_lock() {
            held.take();
        }
    }
}

/// The error a body ends with: short of its announced length, which a client reads as a failed
/// download.
fn cut_off() -> std::io::Error {
    std::io::Error::other("the stored file could not be served")
}

impl Served {
    /// The body's chunks, each as its client asks for it; an error ends it there.
    fn into_stream(
        self,
    ) -> impl futures_util::Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static {
        futures_util::stream::unfold(Some(self), |state| async move {
            let mut state = state?;
            if let Some(first) = state.first.take() {
                state.activity.touch();
                return Some((Ok(Bytes::from(first)), Some(state)));
            }
            let next = {
                let mut held = state.held.lock().await;
                let Some(open) = held.as_mut() else {
                    // Let go: at its end (nothing more), or cut off by the watchdog.
                    let cut = state.activity.cut.load(Ordering::SeqCst);
                    return cut.then(|| (Err(cut_off()), None));
                };
                if state.activity.started.elapsed() > state.limits.deadline {
                    held.take();
                    return Some((Err(cut_off()), None));
                }
                let read = tokio::time::timeout(state.limits.idle, open.bytes.next_chunk()).await;
                match read {
                    Ok(Ok(Some(chunk))) => Some(chunk),
                    Ok(Ok(None)) => {
                        held.take();
                        None
                    }
                    Ok(Err(_)) | Err(_) => {
                        held.take();
                        return Some((Err(cut_off()), None));
                    }
                }
            };
            let chunk = next?;
            state.activity.touch();
            Some((Ok(Bytes::from(chunk)), Some(state)))
        })
    }
}

/// Cuts a response off once its client has taken nothing for `limits.idle` or it has run past
/// `limits.deadline`: its file and its turn are let go, and its next read ends the body with an
/// error. Ends once the response let go of them itself (its end, or dropped).
fn watch(held: Arc<Mutex<Option<Held>>>, activity: Arc<Activity>, limits: ReadLimits) {
    tokio::spawn(async move {
        loop {
            let idle_due = activity.last() + limits.idle;
            let deadline = activity.started + limits.deadline;
            tokio::time::sleep_until(idle_due.min(deadline)).await;
            let mut open = held.lock().await;
            if open.is_none() {
                return;
            }
            let now = Instant::now();
            let gone = Arc::strong_count(&held) == 1;
            if gone || now >= activity.last() + limits.idle || now >= deadline {
                activity.cut.store(true, Ordering::SeqCst);
                open.take();
                return;
            }
        }
    });
}
