//! MIME bodies are parsed only for message text, attachment metadata and, for inbox mail, the
//! attachments' bytes, which go beside the event draft ([`PolledMail`]), never into it. Protocol
//! errors and attachment contents are never copied into an error, event debug record or status
//! payload.
use jt_app::ports::connectors::{InboundAttachment, InboundEventDraft, MailOriginal, PolledMail};
use jt_connector::{ConnectorError, EventKind};
use mailparse::{MailHeaderMap, ParsedMail};
use serde_json::{Value, json};
use time::OffsetDateTime;

/// Bound recursion and the number of MIME parts before entering mailparse's recursive parser.
/// Every multipart level requires a literal Content-Type header, and every child requires a
/// boundary line starting with '--'. Counting conservatively also includes occurrences in text;
/// rejecting an unusually complex message is preferable to exhausting the poller's stack.
fn bounded_parse(raw: &[u8]) -> Result<ParsedMail<'_>, ConnectorError> {
    if raw
        .windows(b"content-type".len())
        .filter(|w| w.eq_ignore_ascii_case(b"content-type"))
        .take(65)
        .count()
        > 64
        || raw
            .split(|b| *b == b'\n')
            .filter(|line| line.starts_with(b"--"))
            .take(513)
            .count()
            > 512
    {
        return Err(invalid());
    }
    mailparse::parse_mail(raw).map_err(|_| invalid())
}

pub(crate) fn rejected(
    account: &str,
    mailbox: &str,
    validity: u32,
    uid: u32,
    reason: &'static str,
) -> InboundEventDraft {
    InboundEventDraft {
        external_id: format!("imap:{account}:{mailbox}:{validity}:{uid}"),
        kind: EventKind::Unknown("mail_rejected".into()),
        payload: json!({"account_id":account, "mailbox":mailbox, "uid":uid, "reason":reason}),
        occurred_at: None,
    }
}
fn invalid() -> ConnectorError {
    ConnectorError::permanent("invalid MIME message")
}
fn header(mail: &ParsedMail<'_>, name: &str) -> Option<String> {
    mail.headers.get_first_value(name)
}
/// The longest sender display name a payload carries.
const MAX_DISPLAY_NAME: usize = 200;
/// The display name of a `From` address (`Ada Lovelace <ada@example.com>`), its encoded words
/// decoded, control characters dropped, trimmed and cut to [`MAX_DISPLAY_NAME`]; `None` when it
/// is empty or merely repeats the address.
fn display_name(name: Option<&str>, addr: &str) -> Option<String> {
    let name: String = name?
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .trim_matches('"')
        .trim()
        .chars()
        .take(MAX_DISPLAY_NAME)
        .collect();
    let name = name.trim();
    (!name.is_empty() && !name.eq_ignore_ascii_case(addr)).then(|| name.to_owned())
}
fn attachment(mail: &ParsedMail<'_>) -> bool {
    mail.get_content_disposition().disposition == mailparse::DispositionType::Attachment
        || mail
            .get_content_disposition()
            .params
            .contains_key("filename")
        || mail.ctype.params.contains_key("name")
}
/// Whether `mail` is a part with no name and no `attachment` disposition that is still a file of
/// the message: anything but text or a multipart container (an image an HTML body shows inline
/// through `cid:`, a calendar invitation and an enclosed email among them; a report's own
/// machine-read parts are not files, `in_report`). Its body is never rendered: the message's text
/// stays its plain text.
fn unnamed_file(mail: &ParsedMail<'_>, in_report: bool) -> bool {
    let mime = mail.ctype.mimetype.as_str();
    if matches!(mime, "text/calendar" | "message/rfc822") {
        return !in_report;
    }
    !(mime.starts_with("text/") || mime.starts_with("multipart/") || mime.starts_with("message/"))
}

/// The name an unnamed part (`unnamed_file`) is listed with: `inline-<n>` (its place among the
/// message's files, from 1) with the extension of its declared type when it is a common one.
fn unnamed_name(mime: &str, n: usize) -> String {
    let ext = match mime {
        "image/jpeg" | "image/jpg" | "image/pjpeg" => ".jpg",
        "image/png" => ".png",
        "image/gif" => ".gif",
        "image/webp" => ".webp",
        "application/pdf" => ".pdf",
        "audio/mpeg" => ".mp3",
        "audio/ogg" => ".ogg",
        "video/mp4" => ".mp4",
        "text/calendar" => ".ics",
        "message/rfc822" => ".eml",
        _ => "",
    };
    format!("inline-{n}{ext}")
}

/// The parts of a message: its text and HTML bodies, and its attachments, each as the payload
/// lists it (`filename`, `declared_mime`, `size`) and, at the same position, with its bytes.
/// When `files` is off (an email too large to be read whole, cut short), no file is read: only
/// the text.
struct Parts {
    text: Vec<String>,
    html: Vec<String>,
    attachments: Vec<Value>,
    files: Vec<InboundAttachment>,
    keep_files: bool,
    /// The message is a delivery or complaint report.
    report: bool,
}

fn parts(mail: &ParsedMail<'_>, out: &mut Parts, depth: usize) -> Result<(), ConnectorError> {
    if depth > 30 {
        return Err(invalid());
    }
    if attachment(mail) || unnamed_file(mail, out.report) {
        if !out.keep_files {
            return Ok(());
        }
        let name = mail
            .get_content_disposition()
            .params
            .get("filename")
            .cloned()
            .or_else(|| mail.ctype.params.get("name").cloned())
            .unwrap_or_else(|| unnamed_name(&mail.ctype.mimetype, out.files.len() + 1));
        let bytes = mail.get_body_raw().map_err(|_| invalid())?;
        out.attachments
            .push(json!({"filename":name, "declared_mime":mail.ctype.mimetype,
            "size":bytes.len()}));
        out.files.push(InboundAttachment {
            filename: name,
            declared_mime: mail.ctype.mimetype.clone(),
            bytes,
        });
    } else if mail.ctype.mimetype == "text/plain" {
        out.text.push(mail.get_body().map_err(|_| invalid())?);
    } else if mail.ctype.mimetype == "text/html" {
        out.html.push(mail.get_body().map_err(|_| invalid())?);
    } else if mail.ctype.mimetype.starts_with("multipart/") {
        for child in &mail.subparts {
            parts(child, out, depth + 1)?;
        }
    }
    Ok(())
}
// HTML is tokenized without a DOM or recursion. Decode entities, preserve word boundaries,
// and omit comments, scripts, styles and document metadata. This is a plain-text fallback,
// never a sanitizer whose output may be inserted into an HTML document. Only raw metadata
// elements are hidden: </head> and <body> may legally be omitted, so head cannot gate text.
fn html_text(body: &str) -> Result<String, ConnectorError> {
    use html5gum::{DefaultEmitter, Token, Tokenizer};
    let mut emitter = DefaultEmitter::<()>::default();
    emitter.naively_switch_states(true);
    let mut text = String::new();
    let mut hidden: Option<Vec<u8>> = None;
    for token in Tokenizer::new_with_emitter(body, emitter) {
        match token.map_err(|_| invalid())? {
            Token::StartTag(tag) => {
                let name = tag.name.as_slice();
                if matches!(name, b"script" | b"style" | b"title") && hidden.is_none() {
                    hidden = Some(name.to_vec());
                }
                if block_tag(name) {
                    text.push('\n');
                }
            }
            Token::EndTag(tag) => {
                let name = tag.name.as_slice();
                if hidden.as_deref() == Some(name) {
                    hidden = None;
                }
                if block_tag(name) {
                    text.push('\n');
                }
            }
            Token::String(value) if hidden.is_none() => {
                text.push_str(&String::from_utf8_lossy(&value));
            }
            _ => {}
        }
    }
    let mut rendered = String::new();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        if let Some(first) = words.next() {
            if !rendered.is_empty() {
                rendered.push('\n');
            }
            rendered.push_str(first);
            for word in words {
                rendered.push(' ');
                rendered.push_str(word);
            }
        }
    }
    Ok(rendered)
}
fn block_tag(name: &[u8]) -> bool {
    matches!(
        name,
        b"p" | b"div"
            | b"br"
            | b"hr"
            | b"li"
            | b"ul"
            | b"ol"
            | b"tr"
            | b"td"
            | b"th"
            | b"h1"
            | b"h2"
            | b"h3"
            | b"h4"
            | b"h5"
            | b"h6"
            | b"section"
            | b"article"
            | b"blockquote"
            | b"pre"
    )
}
fn find_part<'a, 'b>(mail: &'a ParsedMail<'b>, mime: &str) -> Option<&'a ParsedMail<'b>> {
    if mail.ctype.mimetype == mime {
        return Some(mail);
    }
    mail.subparts.iter().find_map(|part| find_part(part, mime))
}
fn original_id(mail: &ParsedMail<'_>) -> Option<String> {
    for mime in ["text/rfc822-headers", "message/rfc822"] {
        if let Some(part) = find_part(mail, mime) {
            let body = part.get_body_raw().ok()?;
            let original = bounded_parse(&body).ok()?;
            if let Some(id) = header(&original, "Message-ID") {
                return Some(id);
            }
        }
    }
    if let Some(part) = find_part(mail, "message/delivery-status") {
        let body = part.get_body_raw().ok()?;
        let parsed = bounded_parse(&body).ok()?;
        return header(&parsed, "Original-Message-ID");
    }
    None
}
/// The addresses a delivery report (RFC 3464) says failed: of each recipient's block with
/// `Action: failed`, the address the email was sent to (`Original-Recipient`), else the last one
/// it was tried at (`Final-Recipient`).
fn failed_recipients(status: &str) -> Vec<String> {
    let status = status.replace("\r\n", "\n");
    let mut out = Vec::new();
    for block in status.split("\n\n") {
        let of = |name: &str| {
            block.lines().find_map(|line| {
                let (key, value) = line.split_once(':')?;
                key.trim()
                    .eq_ignore_ascii_case(name)
                    .then(|| value.trim().to_owned())
            })
        };
        if !of("Action").is_some_and(|a| a.eq_ignore_ascii_case("failed")) {
            continue;
        }
        if let Some(address) = of("Original-Recipient")
            .or_else(|| of("Final-Recipient"))
            .and_then(|r| r.split_once(';').map(|(_, a)| a.trim().to_owned()))
            .filter(|a| a.contains('@'))
        {
            out.push(address);
        }
    }
    out
}
/// Decode one mailbox message into a provider event without performing network I/O.
pub fn event(
    account: &str,
    mailbox: &str,
    validity: u32,
    uid: u32,
    raw: &[u8],
    is_sent: bool,
) -> Result<InboundEventDraft, ConnectorError> {
    polled(account, mailbox, validity, uid, raw, is_sent).map(|m| m.draft)
}

/// [`event`], with the attachments' bytes of an email of the inbox or the sent folder (not a
/// report or a withdrawal) beside the draft, in the order its payload lists them.
pub(crate) fn polled(
    account: &str,
    mailbox: &str,
    validity: u32,
    uid: u32,
    raw: &[u8],
    is_sent: bool,
) -> Result<PolledMail, ConnectorError> {
    let mail = bounded_parse(raw)?;
    read(account, mailbox, validity, uid, &mail, is_sent, true)
}

/// The email `raw` as its mailbox holds it, opened up: every header, both bodies, its files'
/// names. What cannot be parsed is left out; the bytes are there whatever happens.
pub(crate) fn original(raw: Vec<u8>, size: u64, truncated: bool) -> MailOriginal {
    let mut out = MailOriginal {
        raw: Vec::new(),
        size,
        truncated,
        headers: Vec::new(),
        text: String::new(),
        html: String::new(),
        files: Vec::new(),
    };
    if let Ok(mail) = bounded_parse(&raw) {
        out.headers = mail
            .headers
            .iter()
            .map(|h| (h.get_key(), h.get_value()))
            .collect();
        let mut found = Parts {
            text: Vec::new(),
            html: Vec::new(),
            attachments: Vec::new(),
            files: Vec::new(),
            keep_files: true,
            report: false,
        };
        // A part that cannot be decoded (the last one of a cut message) ends the walk; what was
        // read before it stands.
        let _ = parts(&mail, &mut found, 0);
        out.text = found.text.join("\n");
        out.html = found.html.join("\n");
        out.files = found
            .files
            .into_iter()
            .map(|f| (f.filename, f.declared_mime, f.bytes.len() as u64))
            .collect();
    }
    out.raw = raw;
    out
}

/// The most bytes of an email over the size limit (`MAX_INBOUND_BYTES`) the poller reads: its
/// start, which holds its headers and, in most mail, its text before its files.
pub(crate) const TOO_LARGE_PREFIX: usize = 256 * 1024;

/// The longest text kept of an email over the size limit, in characters.
pub(crate) const TOO_LARGE_TEXT_CHARS: usize = 20_000;

/// An email over the size limit, from `prefix`, the first bytes of it ([`TOO_LARGE_PREFIX`] at
/// most): filed like any email ([`polled`]), from its headers and whatever of its text the prefix
/// holds (at most [`TOO_LARGE_TEXT_CHARS`]; its end may be cut short where the prefix ends),
/// with no file and no file listed, and marked `too_large: true` (the inbox files it under the
/// marker `[email too large]`). When the prefix cannot be read as a message at all, its header
/// block alone; `None` when even that cannot be read, or when an email names no sender (then the
/// poller keeps its `message_too_large` rejection). A bounce, a complaint or the sent folder's
/// copy is filed by what it reports, as [`polled`] files it, when it names the message it is
/// about; else `None` too.
pub(crate) fn too_large(
    account: &str,
    mailbox: &str,
    validity: u32,
    uid: u32,
    prefix: &[u8],
    is_sent: bool,
) -> Option<PolledMail> {
    let prefix = &prefix[..prefix.len().min(TOO_LARGE_PREFIX)];
    let whole = bounded_parse(prefix)
        .ok()
        .and_then(|mail| read(account, mailbox, validity, uid, &mail, is_sent, false).ok());
    let mut polled = match whole {
        Some(polled) => polled,
        None => {
            let end = prefix
                .windows(4)
                .position(|w| w == b"\r\n\r\n")
                .map(|at| at + 4)
                .or_else(|| {
                    prefix
                        .windows(2)
                        .position(|w| w == b"\n\n")
                        .map(|at| at + 2)
                })?;
            let headers = bounded_parse(&prefix[..end]).ok()?;
            read(account, mailbox, validity, uid, &headers, is_sent, false).ok()?
        }
    };
    // An email to file needs its sender; a status (a bounce, a complaint, the sent folder's copy)
    // the message it is about.
    let needed = if polled.draft.kind == EventKind::Message {
        "from"
    } else {
        "message_id"
    };
    if polled.draft.payload[needed].is_null() {
        return None;
    }
    polled.attachments.clear();
    if is_sent || polled.draft.kind == EventKind::Message {
        let text = polled.draft.payload["text"].as_str().unwrap_or_default();
        let kept: String = text.chars().take(TOO_LARGE_TEXT_CHARS).collect();
        polled.draft.payload["text"] = json!(kept.trim_end());
        polled.draft.payload["attachments"] = json!([]);
        polled.draft.payload["too_large"] = json!(true);
    }
    Some(polled)
}

/// The event of the parsed email `mail` (see [`polled`]); its files are read only when
/// `keep_files` is on.
fn read(
    account: &str,
    mailbox: &str,
    validity: u32,
    uid: u32,
    mail: &ParsedMail<'_>,
    is_sent: bool,
    keep_files: bool,
) -> Result<PolledMail, ConnectorError> {
    let mut found = Parts {
        text: Vec::new(),
        html: Vec::new(),
        attachments: Vec::new(),
        files: Vec::new(),
        keep_files,
        report: mail.ctype.mimetype == "multipart/report",
    };
    parts(mail, &mut found, 0)?;
    let Parts {
        text: mut texts,
        html,
        attachments,
        files,
        ..
    } = found;
    if texts.iter().all(|text| text.trim().is_empty()) {
        texts.clear();
        for body in html {
            texts.push(html_text(&body)?);
        }
    }
    let text = texts.join("\n");
    let date = header(mail, "Date");
    let occurred_at = date
        .as_deref()
        .and_then(|d| mailparse::dateparse(d).ok())
        .and_then(|d| OffsetDateTime::from_unix_timestamp(d).ok());
    let sender = mail
        .headers
        .get_first_header("From")
        .and_then(|h| mailparse::addrparse_header(h).ok())
        .and_then(|list| list.extract_single_info());
    let name = sender
        .as_ref()
        .and_then(|single| display_name(single.display_name.as_deref(), &single.addr));
    let from = sender.map(|single| single.addr);
    let subject = header(mail, "Subject").unwrap_or_default();
    // `name` (the sender's display name) is one of the keys erasure masks, like `from`.
    let mut payload = json!({"from":from, "name":name, "to":header(mail,"To"), "subject":subject,
        "text":text, "message_id":header(mail,"Message-ID"), "in_reply_to":header(mail,"In-Reply-To"),
        "date":date, "attachments":attachments, "mailbox":mailbox, "account_id":account});
    // The rest of who it went to and what it answers, under a key erasure masks whole.
    let every = |name: &str| {
        let all = mail.headers.get_all_values(name);
        (!all.is_empty()).then(|| all.join(", "))
    };
    payload["raw"] = json!({"cc":every("Cc"), "bcc":every("Bcc"), "reply_to":header(mail,"Reply-To"),
        "references":header(mail,"References")});
    // What tells a machine's message and the owner's own notices apart (`inbox::notices`): kept
    // only when present, so other mail's payload is unchanged.
    if let Some(v) = header(mail, "Auto-Submitted") {
        payload["auto_submitted"] = json!(v);
    }
    if let Some(v) = header(mail, "X-Jeeta-Notice") {
        payload["jeeta_notice"] = json!(v);
    }
    if mail.ctype.mimetype == "multipart/report" {
        payload["report"] = json!(true);
    }
    let mut kind = EventKind::Message;
    if is_sent {
        kind = EventKind::Status;
        payload["status"] = json!("sent");
    } else if mail.ctype.mimetype == "multipart/report"
        && mail
            .ctype
            .params
            .get("report-type")
            .is_some_and(|t| t.eq_ignore_ascii_case("feedback-report"))
    {
        let feedback = find_part(mail, "message/feedback-report").ok_or_else(invalid)?;
        let body = feedback.get_body_raw().map_err(|_| invalid())?;
        let report = bounded_parse(&body)?;
        let feedback_type = header(&report, "Feedback-Type").ok_or_else(invalid)?;
        if ["abuse", "fraud", "virus"]
            .iter()
            .any(|kind| feedback_type.trim().eq_ignore_ascii_case(kind))
        {
            let original = original_id(mail).ok_or_else(invalid)?;
            kind = EventKind::Status;
            payload = json!({"status":"complaint","message_id":original,"mailbox":mailbox,"account_id":account,"date":date});
        } else {
            kind = EventKind::Unknown("mail_feedback".into());
            payload = json!({"mailbox":mailbox,"account_id":account});
        }
    } else if let Some(dsn) = find_part(mail, "message/delivery-status") {
        let status = dsn.get_body().map_err(|_| invalid())?;
        if status
            .lines()
            .any(|l| l.trim().eq_ignore_ascii_case("Action: failed"))
        {
            // A bounce's own Message-ID cannot reconcile the original outbound message.
            let original = original_id(mail).ok_or_else(invalid)?;
            kind = EventKind::Status;
            payload = json!({"status":"failed", "message_id":original, "mailbox":mailbox,
                "account_id":account, "from":header(mail,"From"), "to":header(mail,"To"), "date":date});
            // Who did not get it: one of the people copied, perhaps, and not whom it was for.
            let failed = failed_recipients(&status);
            if !failed.is_empty() {
                payload["recipient"] = json!(failed.join(", "));
            }
        }
    } else if ["unsubscribe", "withdraw consent", "withdrawal"]
        .iter()
        .any(|word| {
            subject.trim().eq_ignore_ascii_case(word) || text.trim().eq_ignore_ascii_case(word)
        })
    {
        // List-Unsubscribe on ordinary incoming newsletters advertises an endpoint; it is not
        // evidence that this person withdrew consent. Require an actual withdrawal request.
        kind = EventKind::Consent;
        payload["withdrawn"] = json!(true);
        payload["channel"] = json!("email");
    }
    let files = if is_sent || kind == EventKind::Message {
        files
    } else {
        Vec::new()
    };
    Ok(PolledMail {
        draft: InboundEventDraft {
            external_id: format!("imap:{account}:{mailbox}:{validity}:{uid}"),
            kind,
            payload,
            occurred_at,
        },
        attachments: files,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_delivery_report_names_whom_it_failed_for() {
        let report = "Reporting-MTA: dns; mx.example.com\r\n\r\n\
            Original-Recipient: rfc822; ada@example.com\r\n\
            Final-Recipient: rfc822; box@relay.example\r\nAction: failed\r\n\r\n\
            Final-Recipient: rfc822; can@example.com\r\nAction: Failed\r\n\r\n\
            Final-Recipient: rfc822; late@example.com\r\nAction: delayed\r\n";
        assert_eq!(
            super::failed_recipients(report),
            ["ada@example.com", "can@example.com"]
        );
        assert!(super::failed_recipients("Action: failed").is_empty());
    }
    #[test]
    fn a_machines_headers_and_the_notice_marker_reach_the_payload_only_when_present() {
        let draft = super::event("support@example.com", "INBOX", 7, 1,
            b"From: support@example.com\r\nTo: owner@example.com\r\nMessage-ID: <x@provider.example>\r\nSubject: Jeeta\r\nAuto-Submitted: auto-generated\r\nX-Jeeta-Notice: 0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b\r\n\r\nHello", false).unwrap();
        assert_eq!(draft.payload["auto_submitted"], "auto-generated");
        assert_eq!(
            draft.payload["jeeta_notice"],
            "0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b"
        );
        assert!(draft.payload.get("report").is_none());
        let plain = super::event("support@example.com", "INBOX", 7, 2,
            b"From: ada@example.com\r\nTo: support@example.com\r\nMessage-ID: <a@example.com>\r\nSubject: Help\r\n\r\nHello", false).unwrap();
        for key in ["auto_submitted", "jeeta_notice", "report"] {
            assert!(plain.payload.get(key).is_none(), "{key}");
        }
    }

    /// The first bytes of a bounce or a complaint over the size limit are filed by what they
    /// report, never as an email: a `failed` or `complaint` status of the original message.
    #[test]
    fn a_too_large_bounce_or_complaint_is_filed_by_what_it_reports() {
        for (raw, status) in [
            (
                &include_bytes!("../tests/fixtures/bounce.eml")[..],
                "failed",
            ),
            (
                &include_bytes!("../tests/fixtures/complaint.eml")[..],
                "complaint",
            ),
        ] {
            let polled =
                super::too_large("support@example.com", "INBOX", 7, 1, raw, false).unwrap();
            assert_eq!(polled.draft.kind, jt_connector::EventKind::Status);
            assert_eq!(polled.draft.payload["status"], status);
            assert!(polled.draft.payload.get("too_large").is_none());
            assert!(polled.attachments.is_empty());
        }
    }

    /// An image an HTML body shows inline (`cid:`), with no name and no `attachment`
    /// disposition, is kept as a file of the message, named after its type; the body stays the
    /// plain text, and an enclosed message or a text part is never taken for a file.
    #[test]
    fn an_unnamed_inline_image_is_a_file_of_its_message() {
        let raw = b"From: ada@example.com\r\nTo: support@example.com\r\nMessage-ID: <a@example.com>\r\nSubject: Photo\r\nContent-Type: multipart/related; boundary=r\r\n\r\n--r\r\nContent-Type: multipart/alternative; boundary=a\r\n\r\n--a\r\nContent-Type: text/plain\r\n\r\nSee the photo\r\n--a\r\nContent-Type: text/html\r\n\r\n<p>See <img src=\"cid:p1\"></p>\r\n--a--\r\n--r\r\nContent-Type: image/png\r\nContent-ID: <p1>\r\nContent-Transfer-Encoding: base64\r\n\r\niVBORw0KGgo=\r\n--r\r\nContent-Type: text/calendar\r\n\r\nBEGIN:VCALENDAR\r\n--r--\r\n";
        let polled = super::polled("support@example.com", "INBOX", 7, 1, raw, false).unwrap();
        assert_eq!(polled.draft.payload["text"], "See the photo");
        // The calendar invitation beside it is a file too.
        assert_eq!(polled.attachments.len(), 2);
        assert_eq!(polled.attachments[1].filename, "inline-2.ics");
        assert_eq!(polled.attachments[0].filename, "inline-1.png");
        assert_eq!(polled.attachments[0].declared_mime, "image/png");
        assert_eq!(polled.attachments[0].bytes, b"\x89PNG\r\n\x1a\n");
        assert_eq!(
            polled.draft.payload["attachments"],
            serde_json::json!([{"filename": "inline-1.png", "declared_mime": "image/png", "size": 8},
                {"filename": "inline-2.ics", "declared_mime": "text/calendar", "size": 15}])
        );
    }

    #[test]
    fn who_else_an_email_went_to_and_what_it_answers_are_kept() {
        let raw = "From: ada@example.com\r\nTo: support@example.com\r\nCc: =?UTF-8?B?QXnFn2U=?= <ayse@example.com>, b@example.com\r\nReply-To: desk@example.com\r\nReferences: <1@example.com> <2@example.com>\r\nMessage-ID: <a@example.com>\r\nX-Mailer: M\r\nSubject: Help\r\n\r\nHello";
        let kept = super::event("support@example.com", "INBOX", 7, 1, raw.as_bytes(), false)
            .unwrap()
            .payload["raw"]
            .clone();
        assert_eq!(kept["cc"], "Ayşe <ayse@example.com>, b@example.com");
        assert_eq!(kept["reply_to"], "desk@example.com");
        assert_eq!(kept["references"], "<1@example.com> <2@example.com>");
        assert!(kept["bcc"].is_null());
    }

    #[test]
    fn an_original_email_opens_with_every_header_and_both_bodies() {
        let raw = b"Received: by a\r\nReceived: by b\r\nFrom: ada@example.com\r\nX-Mailer: M\r\nContent-Type: multipart/mixed; boundary=m\r\n\r\n--m\r\nContent-Type: multipart/alternative; boundary=a\r\n\r\n--a\r\nContent-Type: text/plain\r\n\r\nPlain\r\n--a\r\nContent-Type: text/html\r\n\r\n<p>Rich</p>\r\n--a--\r\n--m\r\nContent-Type: message/rfc822\r\n\r\nSubject: Inner\r\n\r\nInner body\r\n--m--\r\n";
        let mail = super::original(raw.to_vec(), raw.len() as u64, false);
        let names: Vec<&str> = mail.headers.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            ["Received", "Received", "From", "X-Mailer", "Content-Type"]
        );
        assert_eq!(mail.text.trim(), "Plain");
        assert_eq!(mail.html.trim(), "<p>Rich</p>");
        assert_eq!(mail.files.len(), 1);
        assert_eq!(mail.files[0].0, "inline-1.eml");
        assert_eq!(mail.raw, raw);
        // What cannot be parsed is still handed over.
        let broken = super::original(vec![0xff; 4], 4, false);
        assert_eq!(broken.raw.len(), 4);
    }

    /// The first bytes of an email over the size limit, cut inside its file: filed with its
    /// headers and text, marked too large, no file; bytes that name no sender are not.
    #[test]
    fn a_too_large_emails_start_is_its_text_and_no_file() {
        let raw = b"From: Ada <ada@example.com>\r\nTo: support@example.com\r\nMessage-ID: <a@example.com>\r\nSubject: Big\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nHello\r\n--b\r\nContent-Type: application/pdf; name=x.pdf\r\nContent-Transfer-Encoding: base64\r\n\r\nJVBERi0xLj";
        let polled = super::too_large("support@example.com", "INBOX", 7, 1, raw, false).unwrap();
        assert_eq!(polled.draft.kind, jt_connector::EventKind::Message);
        assert_eq!(polled.draft.payload["too_large"], true);
        assert_eq!(polled.draft.payload["text"], "Hello");
        assert_eq!(polled.draft.payload["name"], "Ada");
        assert_eq!(polled.draft.payload["attachments"], serde_json::json!([]));
        assert!(polled.attachments.is_empty());
        assert!(super::too_large("support@example.com", "INBOX", 7, 1, b"", false).is_none());
        assert!(
            super::too_large("support@example.com", "INBOX", 7, 1, b"garbage", false).is_none()
        );
    }

    #[test]
    fn display_name_from_yields_single_mailbox_identity() {
        let draft = super::event("support@example.com", "INBOX", 7, 1,
            b"From: Ada Lovelace <ADA@Example.com>\r\nTo: support@example.com\r\nMessage-ID: <a@example.com>\r\nSubject: Help\r\n\r\nHello", false).unwrap();
        assert_eq!(draft.payload["from"], "ADA@Example.com");
        assert_eq!(draft.payload["name"], "Ada Lovelace");
    }

    #[test]
    fn the_display_name_is_decoded_cleaned_and_absent_when_it_says_nothing() {
        let draft = |from: &str| {
            let raw = format!(
                "From: {from}\r\nTo: support@example.com\r\nMessage-ID: <a@example.com>\r\nSubject: Help\r\n\r\nHello"
            );
            super::event("support@example.com", "INBOX", 7, 1, raw.as_bytes(), false).unwrap()
        };
        // An RFC 2047 encoded word, as Turkish names usually arrive.
        assert_eq!(
            draft("=?UTF-8?B?QXnFn2UgWcSxbG1heg==?= <ayse@example.com>").payload["name"],
            "Ayşe Yılmaz"
        );
        assert_eq!(
            draft("\"  Ada  \" <ada@example.com>").payload["name"],
            "Ada"
        );
        assert!(draft("ada@example.com").payload["name"].is_null());
        assert!(draft("<ada@example.com>").payload["name"].is_null());
        assert!(draft("\"ada@example.com\" <ada@example.com>").payload["name"].is_null());
        let long = format!("{} <ada@example.com>", "A".repeat(300));
        assert_eq!(
            draft(&long).payload["name"]
                .as_str()
                .unwrap()
                .chars()
                .count(),
            super::MAX_DISPLAY_NAME
        );
    }
}
