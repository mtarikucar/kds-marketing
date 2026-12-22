use crate::search_read::SearchRead;
use crate::{IO_TIMEOUT, MAX_INBOUND_BYTES, MailConnector, MailCred, parse, socket};
use async_imap::{Client, Session};
use futures_util::TryStreamExt;
use jt_app::ports::connectors::{MailOriginal, MailboxCursor, MailboxPosition, PolledMail};
use jt_connector::{ConnectorError, MailTls};
use jt_outbound::TcpStream;
use jt_tenancy::WorkspaceId;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio_rustls::client::TlsStream;

/// What a poll reads at most, unless its first email alone is larger.
const POLL_BYTES: usize = 20 * 1024 * 1024;
/// What a session reads at most: one email of the largest size and what surrounds it.
const SESSION_BYTES: usize = MAX_INBOUND_BYTES + POLL_BYTES + 1024 * 1024;
/// An email is read in pieces of this many bytes, each an operation of its own ([`bounded`]), so
/// a large one needs no more speed of its server than a small one.
const PIECE_BYTES: usize = 1024 * 1024;
/// How long one email may take to read in all; one that takes longer is filed by its start.
const MAIL_TIME: std::time::Duration = std::time::Duration::from_secs(60);
const UID_WINDOW: u32 = 5_000;
const POLL_WINDOWS: usize = 20;
type MailSession = Session<socket::LimitedRead<SearchRead<TlsStream<TcpStream>>>>;
fn error(_: async_imap::error::Error) -> ConnectorError {
    ConnectorError::transient("IMAP operation failed")
}

pub(crate) async fn login(
    connector: &MailConnector,
    ws: WorkspaceId,
    cred: &MailCred<'_>,
) -> Result<MailSession, ConnectorError> {
    let socket = socket::open(connector, ws, cred.imap_host, cred.imap_port).await?;
    // IMAP writes command tags and arguments separately. Disable Nagle so discovery and
    // bounded body fetches do not each wait for a delayed ACK.
    socket
        .set_nodelay(true)
        .map_err(|_| ConnectorError::transient("IMAP socket configuration failed"))?;
    let client = match cred.tls {
        MailTls::Implicit => {
            let stream = socket::encrypt(connector, cred.imap_host, socket).await?;
            let mut client = Client::new(socket::LimitedRead::new(
                SearchRead::new(stream, SESSION_BYTES),
                SESSION_BYTES,
            ));
            client
                .read_response()
                .await
                .map_err(|e| error(e.into()))?
                .ok_or_else(|| ConnectorError::transient("IMAP greeting missing"))?;
            client
        }
        MailTls::StartTls => {
            let mut client = Client::new(socket::LimitedRead::new(socket, 64 * 1024));
            client
                .read_response()
                .await
                .map_err(|e| error(e.into()))?
                .ok_or_else(|| ConnectorError::transient("IMAP greeting missing"))?;
            client
                .run_command_and_check_ok("STARTTLS", None)
                .await
                .map_err(|_| ConnectorError::permanent("IMAP requires STARTTLS"))?;
            let stream =
                socket::encrypt(connector, cred.imap_host, client.into_inner().into_inner())
                    .await?;
            Client::new(socket::LimitedRead::new(
                SearchRead::new(stream, SESSION_BYTES),
                SESSION_BYTES,
            ))
        }
    };
    let authed = match connector.secret(cred).await? {
        crate::Secret::Password(password) => client.login(cred.username, password).await,
        crate::Secret::Bearer(token) => {
            client
                .authenticate(
                    "XOAUTH2",
                    crate::oauth::XOAuth2 {
                        user: cred.username.to_owned(),
                        token,
                        sent: false,
                    },
                )
                .await
        }
    };
    authed.map_err(|(e, _)| match e {
        async_imap::error::Error::No(_) | async_imap::error::Error::Bad(_) => {
            ConnectorError::auth("IMAP authentication refused")
        }
        _ => error(e),
    })
}

/// The server a mailbox's events are bound to, as their ids carry it.
fn binding(cred: &MailCred<'_>) -> String {
    Sha256::digest(format!(
        "{}:{}",
        cred.imap_host.trim().to_ascii_lowercase(),
        cred.imap_port
    ))[..6]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Where a polled event's email is: its mailbox, UIDVALIDITY and UID, read back from the event id
/// [`poll`] gave it; `None` for an id of another account or server.
fn place<'a>(external_id: &'a str, account: &str, binding: &str) -> Option<(&'a str, u32, u32)> {
    let rest = external_id
        .strip_prefix("imap:")?
        .strip_prefix(account)?
        .strip_prefix(':')?
        .strip_prefix(binding)?
        .strip_prefix(':')?;
    let (rest, uid) = rest.rsplit_once(':')?;
    let (mailbox, validity) = rest.rsplit_once(':')?;
    Some((mailbox, validity.parse().ok()?, uid.parse().ok()?))
}

/// The email a poll filed as `external_id`, read again (`BODY.PEEK` on a mailbox opened read-only:
/// nothing of it changes); its first [`parse::TOO_LARGE_PREFIX`] bytes when it is over
/// [`MAX_INBOUND_BYTES`]. `None` when it is no longer there.
pub(crate) async fn original(
    connector: &MailConnector,
    ws: WorkspaceId,
    cred: &MailCred<'_>,
    public: &Value,
    external_id: &str,
) -> Result<Option<MailOriginal>, ConnectorError> {
    let account = public["external_id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ConnectorError::permanent("mailbox external account id required"))?;
    let Some((mailbox, validity, uid)) = place(external_id, account, &binding(cred)) else {
        return Ok(None);
    };
    let mut session = bounded(login(connector, ws, cred)).await?;
    let found = read_original(&mut session, mailbox, validity, uid).await;
    use tokio::io::AsyncWriteExt;
    let _ = tokio::time::timeout(
        std::time::Duration::from_millis(50),
        session.get_mut().shutdown(),
    )
    .await;
    found
}

async fn read_original(
    session: &mut MailSession,
    mailbox: &str,
    validity: u32,
    uid: u32,
) -> Result<Option<MailOriginal>, ConnectorError> {
    let info = bounded(async {
        match session.examine(mailbox).await {
            Ok(info) => Ok(Some(info)),
            Err(async_imap::error::Error::No(_)) => Ok(None),
            Err(e) => Err(error(e)),
        }
    })
    .await?;
    if info.and_then(|i| i.uid_validity) != Some(validity) {
        return Ok(None);
    }
    let size = bounded(async {
        let mut stream = session
            .uid_fetch(uid.to_string(), "(UID RFC822.SIZE)")
            .await
            .map_err(error)?;
        let mut size = None;
        while let Some(fetch) = stream.try_next().await.map_err(error)? {
            if fetch.uid == Some(uid) {
                size = fetch.size;
            }
        }
        Ok(size)
    })
    .await?;
    let Some(size) = size.map(|s| s as usize) else {
        return Ok(None);
    };
    let raw = match read_whole(session, uid, size).await? {
        Whole::Read(raw) => (raw, false),
        Whole::Start(raw) => (raw, true),
        Whole::Gone => return Ok(None),
    };
    Ok(Some(parse::original(raw.0, size as u64, raw.1)))
}

/// An email's bytes as [`read_whole`] found them.
enum Whole {
    /// All of them.
    Read(Vec<u8>),
    /// Its first [`parse::TOO_LARGE_PREFIX`] at most: it is over [`MAX_INBOUND_BYTES`], or took
    /// longer than [`MAIL_TIME`].
    Start(Vec<u8>),
    /// It is no longer there.
    Gone,
}

/// Bytes `from..from + take` of email `uid` of the opened mailbox (fewer at its end), without
/// marking it read; `None` when it is not there.
async fn piece(
    session: &mut MailSession,
    uid: u32,
    from: usize,
    take: usize,
) -> Result<Option<Vec<u8>>, ConnectorError> {
    bounded(async {
        let mut stream = session
            .uid_fetch(uid.to_string(), format!("(UID BODY.PEEK[]<{from}.{take}>)"))
            .await
            .map_err(error)?;
        let mut raw = None;
        while let Some(fetch) = stream.try_next().await.map_err(error)? {
            if fetch.uid == Some(uid) && raw.is_none() {
                raw = Some(fetch.body().unwrap_or_default().to_vec());
            }
        }
        Ok(raw)
    })
    .await
}

/// Email `uid` of the opened mailbox, about `size` bytes as its server says (Exchange answers an
/// estimate): read piece by piece to where it ends.
async fn read_whole(
    session: &mut MailSession,
    uid: u32,
    size: usize,
) -> Result<Whole, ConnectorError> {
    if size > MAX_INBOUND_BYTES {
        return Ok(
            match piece(session, uid, 0, parse::TOO_LARGE_PREFIX).await? {
                Some(raw) => Whole::Start(raw),
                None => Whole::Gone,
            },
        );
    }
    let started = tokio::time::Instant::now();
    let mut raw: Vec<u8> = Vec::with_capacity(size);
    loop {
        if raw.len() > MAX_INBOUND_BYTES || started.elapsed() > MAIL_TIME {
            raw.truncate(parse::TOO_LARGE_PREFIX);
            return Ok(Whole::Start(raw));
        }
        // One byte past the size its server said, to see that it ends there.
        let take = PIECE_BYTES.min(size.saturating_sub(raw.len()).saturating_add(1));
        let take = if raw.len() > size { PIECE_BYTES } else { take };
        let Some(read) = piece(session, uid, raw.len(), take).await? else {
            return Ok(Whole::Gone);
        };
        raw.extend_from_slice(&read);
        if read.is_empty() || (read.len() < take && raw.len() >= size) {
            return Ok(Whole::Read(raw));
        }
    }
}

pub(crate) async fn poll(
    connector: &MailConnector,
    ws: WorkspaceId,
    cred: &MailCred<'_>,
    public: &Value,
    cursor: &MailboxCursor,
) -> Result<(Vec<PolledMail>, MailboxCursor), ConnectorError> {
    let account = public["external_id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ConnectorError::permanent("mailbox external account id required"))?;
    let binding = binding(cred);
    let mut session = bounded(login(connector, ws, cred)).await?;
    let esearch = bounded(async {
        session
            .capabilities()
            .await
            .map(|caps| caps.iter().any(|cap| matches!(cap, async_imap::types::Capability::Atom(name) if name.eq_ignore_ascii_case("ESEARCH"))))
            .map_err(error)
    })
    .await?;
    let sent = sent_mailbox(&mut session).await?;
    // Finish the current command before returning a partial batch, so only fully consumed
    // FETCH responses can advance the persisted cursor. Each command has its own hard limit.
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(8);
    let mut next = cursor.clone();
    let mut events = Vec::new();
    let mut budget = POLL_BYTES;
    let mut remaining = 100;
    let mut windows_left = POLL_WINDOWS;
    for (mailbox, is_sent) in
        std::iter::once(("INBOX", false)).chain(sent.as_deref().map(|name| (name, true)))
    {
        if remaining == 0 || windows_left == 0 || tokio::time::Instant::now() >= deadline {
            break;
        }
        let info = match bounded(async {
            session.examine(mailbox).await.map_err(|e| match e {
                async_imap::error::Error::No(_) if is_sent => {
                    ConnectorError::permanent("optional sent mailbox unavailable")
                }
                other => error(other),
            })
        })
        .await
        {
            Ok(info) => info,
            Err(ConnectorError::Permanent { .. }) if is_sent => continue,
            Err(error) => return Err(error),
        };
        let validity = info
            .uid_validity
            .filter(|v| *v != 0)
            .ok_or_else(|| ConnectorError::transient("IMAP UIDVALIDITY missing"))?;
        let upper = info
            .uid_next
            .filter(|n| *n != 0)
            .ok_or_else(|| ConnectorError::transient("IMAP UIDNEXT missing"))?
            - 1;
        let known = cursor
            .mailboxes
            .get(mailbox)
            .filter(|p| p.uidvalidity == validity)
            .map(|p| p.last_uid);
        // A mailbox without a position in this UIDVALIDITY generation starts at its current end
        // (see `MailboxCursor`): only mail arriving from now on is ingested, not its history.
        let last = match known {
            Some(last) => last,
            None if cursor.read_history => 0,
            None => {
                next.mailboxes.insert(
                    mailbox.to_owned(),
                    MailboxPosition {
                        uidvalidity: validity,
                        last_uid: upper,
                    },
                );
                continue;
            }
        };
        let mut position = MailboxPosition {
            uidvalidity: validity,
            last_uid: last,
        };
        let mut selected = std::collections::BTreeSet::new();
        let mut scanned = last;
        let mut last_empty_end = last;
        if esearch && scanned < upper {
            let (_, minimum) = search(
                &mut session,
                &format!("RETURN (MIN) UID {}:*", scanned + 1),
                true,
            )
            .await?;
            match minimum
                .first()
                .copied()
                .filter(|uid| *uid > scanned && *uid <= upper)
            {
                Some(uid) => {
                    // MIN itself is an existing UID; retain it even if the lookup consumed
                    // the poll budget and no window search can start this time.
                    selected.insert(uid);
                    scanned = uid - 1;
                    last_empty_end = scanned;
                    position.last_uid = scanned;
                }
                None => {
                    scanned = upper;
                    last_empty_end = upper;
                    position.last_uid = upper;
                }
            }
        }
        let mut width = UID_WINDOW;
        // Empty windows grow; overflowing responses are drained with bounded storage and
        // retried on the lower half. Only a fully scanned, accepted range advances `scanned`.
        while scanned < upper && windows_left > 0 && selected.len() < remaining {
            // Leave time to ingest selected messages rather than rediscovering them forever.
            let discovery_deadline = if selected.is_empty() {
                deadline
            } else {
                deadline - std::time::Duration::from_secs(2)
            };
            if tokio::time::Instant::now() >= discovery_deadline {
                break;
            }
            let start = scanned + 1;
            let mut end = start.saturating_add(width - 1).min(upper);
            let found = loop {
                // Do not discard narrowing progress solely because a slow overflowing
                // response consumed the soft deadline. Finish a bounded bisection when
                // nothing can be fetched yet; the shared search-count limit still applies.
                if windows_left == 0
                    || (!selected.is_empty() && tokio::time::Instant::now() >= discovery_deadline)
                {
                    break None;
                }
                windows_left -= 1;
                let (overflow, found) =
                    search(&mut session, &format!("UID {start}:{end}"), false).await?;
                if !overflow {
                    break Some(found);
                }
                if end == start {
                    return Err(ConnectorError::transient("IMAP SEARCH range overflow"));
                }
                end = start + (end - start) / 2;
            };
            let Some(found) = found else {
                break;
            };
            scanned = end;
            let sorted: std::collections::BTreeSet<_> = found
                .into_iter()
                .filter(|uid| (start..=end).contains(uid))
                .collect();
            if sorted.is_empty() {
                last_empty_end = end;
                if selected.is_empty() {
                    position.last_uid = end;
                }
                width = (end - start + 1).saturating_mul(2);
            } else {
                let additional: Vec<_> = sorted
                    .difference(&selected)
                    .take(remaining - selected.len())
                    .copied()
                    .collect();
                selected.extend(additional);
                width = UID_WINDOW;
            }
        }
        // The standalone MIME parser retains its legacy IDs. Every polled event, including
        // rejected mail, receives the server binding before it reaches durable deduplication.
        let bind = |mut mail: PolledMail, uid| {
            mail.draft.external_id = format!("imap:{account}:{binding}:{mailbox}:{validity}:{uid}");
            mail
        };
        let rejected = |uid, reason| {
            PolledMail::from(parse::rejected(account, mailbox, validity, uid, reason))
        };
        if !selected.is_empty() {
            let sequence = selected
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let mut sizes = std::collections::BTreeMap::new();
            bounded(async {
                let mut stream = session
                    .uid_fetch(sequence, "(UID RFC822.SIZE)")
                    .await
                    .map_err(error)?;
                while let Some(fetch) = stream.try_next().await.map_err(error)? {
                    let uid = fetch
                        .uid
                        .ok_or_else(|| ConnectorError::transient("IMAP UID missing"))?;
                    if !selected.contains(&uid) {
                        continue;
                    }
                    let size = fetch
                        .size
                        .ok_or_else(|| ConnectorError::transient("IMAP size missing"))?;
                    sizes.insert(uid, size as usize);
                }
                Ok(())
            })
            .await?;
            let mut processed = false;
            for (uid, size) in sizes {
                // A single slow SEARCH can overrun the discovery reserve. Allow one bounded
                // fetch to make progress; subsequent messages still honor the poll deadline.
                if tokio::time::Instant::now() >= deadline && (processed || !events.is_empty()) {
                    break;
                }
                processed = true;
                // Over the bound, only its first bytes are read. Within it, an email larger than
                // what is left waits for the next poll, which it starts: the first one is read
                // whatever its size.
                let cost = if size > MAX_INBOUND_BYTES {
                    parse::TOO_LARGE_PREFIX
                } else {
                    size
                };
                if cost > budget && !events.is_empty() {
                    break;
                }
                budget = budget.saturating_sub(cost);
                let draft = match read_whole(&mut session, uid, size).await? {
                    Whole::Gone => None,
                    Whole::Read(body) if body.is_empty() => {
                        Some(rejected(uid, "invalid_body_size"))
                    }
                    Whole::Read(body) => Some(
                        parse::polled(account, mailbox, validity, uid, &body, is_sent)
                            .unwrap_or_else(|_| rejected(uid, "invalid_mime")),
                    ),
                    // Filed with its headers and what of its text its start holds, marked too
                    // large, with no file (`parse::too_large`); when they name no sender, its
                    // rejection.
                    Whole::Start(body) => Some(
                        parse::too_large(account, mailbox, validity, uid, &body, is_sent)
                            .unwrap_or_else(|| rejected(uid, "message_too_large")),
                    ),
                };
                if let Some(draft) = draft {
                    events.push(bind(draft, uid));
                }
                remaining -= 1;
                // A message expunged between metadata and body fetch has no content to ingest.
                position.last_uid = uid;
            }
        }
        if selected.last().is_none_or(|uid| *uid <= position.last_uid) {
            position.last_uid = position.last_uid.max(last_empty_end);
        }
        next.mailboxes.insert(mailbox.to_owned(), position);
    }
    // TLS close_notify is bounded cleanup, never an IMAP LOGOUT round trip and never a reason
    // to discard the completed events/cursor if the peer stops reading.
    use tokio::io::AsyncWriteExt;
    let _ = tokio::time::timeout(
        std::time::Duration::from_millis(50),
        session.get_mut().shutdown(),
    )
    .await;
    Ok((events, next))
}

/// Drain each tagged command completely before using any returned UID or overflow signal.
async fn search(
    session: &mut MailSession,
    query: &str,
    esearch: bool,
) -> Result<(bool, std::collections::BTreeSet<u32>), ConnectorError> {
    use async_imap::imap_proto::{MailboxDatum, Response, Status};
    bounded(async {
        let tag = session
            .run_command(format!("UID SEARCH {query}"))
            .await
            .map_err(error)?;
        session.get_mut().begin_search(tag.0.clone(), esearch);
        let mut found = std::collections::BTreeSet::new();
        loop {
            let response = session
                .read_response()
                .await
                .map_err(|e| error(e.into()))?
                .ok_or_else(|| ConnectorError::transient("IMAP SEARCH response missing"))?;
            match response.parsed() {
                Response::MailboxData(MailboxDatum::Search(uids)) => found.extend(uids),
                Response::Done {
                    tag: actual,
                    status,
                    ..
                } => {
                    if *actual != tag || *status != Status::Ok {
                        return Err(ConnectorError::transient("IMAP SEARCH refused"));
                    }
                    let overflow = session
                        .get_mut()
                        .inner_mut()
                        .finish()
                        .map_err(|e| error(e.into()))?;
                    return Ok((overflow, found));
                }
                Response::Data {
                    status: Status::Bye,
                    ..
                } => return Err(ConnectorError::transient("IMAP SEARCH disconnected")),
                _ => {}
            }
        }
    })
    .await
}

async fn bounded<T>(
    operation: impl std::future::Future<Output = Result<T, ConnectorError>>,
) -> Result<T, ConnectorError> {
    tokio::time::timeout(IO_TIMEOUT, operation)
        .await
        .map_err(|_| ConnectorError::transient("IMAP operation timed out"))?
}

async fn sent_mailbox(session: &mut MailSession) -> Result<Option<String>, ConnectorError> {
    use async_imap::types::NameAttribute;
    bounded(async {
        let mut names = session.list(Some(""), Some("*")).await.map_err(error)?;
        let mut special = None;
        let mut fallback = None;
        while let Some(name) = names.try_next().await.map_err(error)? {
            if name.attributes().contains(&NameAttribute::NoSelect)
                || name.name().eq_ignore_ascii_case("INBOX")
            {
                continue;
            }
            if name.attributes().contains(&NameAttribute::Sent) && special.is_none() {
                special = Some(name.name().to_owned());
            } else if ["Sent", "Sent Items", "Sent Messages", "[Gmail]/Sent Mail"]
                .iter()
                .any(|candidate| name.name().eq_ignore_ascii_case(candidate))
                && fallback.is_none()
            {
                fallback = Some(name.name().to_owned());
            }
        }
        Ok(special.or(fallback))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::place;

    #[test]
    fn an_event_id_says_where_its_email_is() {
        let id = "imap:a@example.com:00ff00ff00ff:INBOX:7:42";
        assert_eq!(
            place(id, "a@example.com", "00ff00ff00ff"),
            Some(("INBOX", 7, 42))
        );
        // A mailbox's name may hold a colon; another account's or server's email is not ours.
        assert_eq!(
            place(
                "imap:a@example.com:00ff00ff00ff:Work: old:7:42",
                "a@example.com",
                "00ff00ff00ff"
            ),
            Some(("Work: old", 7, 42))
        );
        assert_eq!(place(id, "b@example.com", "00ff00ff00ff"), None);
        assert_eq!(place(id, "a@example.com", "000000000000"), None);
        assert_eq!(place("wamid.x", "a@example.com", "00ff00ff00ff"), None);
    }
}
