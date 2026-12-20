//! Telegram messages to a workspace's own bot (capability kind `telegram`): filed as any chat
//! channel's. The bot's webhook delivers each private message (`jt_telegram::update`, stored by
//! `webhook::receive_telegram`); this module reads the stored event the adapter shaped:
//! its text ([`body`], under the inbox's markers like the other channels) and its file
//! ([`files`], fetched by the media job by Telegram's file id, `MessagingSender::fetch_media`).
//!
//! A person is matched by their Telegram id within the bot (`IdentityChannel::Telegram`, scoped
//! to the bot's id), which is also their private chat's id: a reply goes to it. Telegram keeps no
//! reply window of its own, but a bot writes only to someone who wrote to it first; Jeeta's own
//! rules (a reply within a day of the customer's last message, a commercial message only with
//! consent) hold as on every channel.

use jt_inbox::Channel;
use serde_json::{Value, json};

use super::consumer::{
    AUDIO_MARKER, CONTACT_MARKER, DOCUMENT_MARKER, IMAGE_MARKER, STICKER_MARKER,
    UNSUPPORTED_MARKER, VIDEO_MARKER, contacts_body, location_body, masked_by_erasure, titled,
    with_text,
};
use super::media::InboundFile;
use crate::ports::message_media::MediaKind;
use crate::usecases::files::OCTET_STREAM;

/// The capability kind.
pub const KIND: &str = "telegram";
/// The contact channel.
pub const CHANNEL: Channel = Channel::Telegram;
/// The longest text Telegram takes in one message, in characters: a longer one is refused,
/// never cut.
pub const MAX_TEXT_CHARS: usize = 4096;

/// Whether a stored event's `payload` is a Telegram message (the adapter's shape).
pub fn is_message(payload: &Value) -> bool {
    payload["surface"] == "telegram"
}

/// The text a stored Telegram message reads as: its text, or a file's marker with its caption
/// after it, a place's or a contact's marker and lines, or `[unsupported]`. `None` once its
/// sender was erased, or for nothing to show.
pub fn body(payload: &Value) -> Option<String> {
    if masked_by_erasure(payload) || !is_message(payload) {
        return None;
    }
    let text = payload["text"].as_str();
    let body = match payload["type"].as_str().unwrap_or_default() {
        "text" => text.map(str::to_owned),
        "photo" => Some(with_text(IMAGE_MARKER, text)),
        "video" | "animation" | "video_note" => Some(with_text(VIDEO_MARKER, text)),
        "voice" | "audio" => Some(with_text(AUDIO_MARKER, text)),
        "document" => {
            let name = payload["attachments"][0]["filename"].as_str();
            Some(with_text(&titled(DOCUMENT_MARKER, name), text))
        }
        "sticker" => Some(STICKER_MARKER.to_owned()),
        "location" | "venue" => Some(location_body(&payload["location"])),
        "contact" => {
            let c = &payload["contact"];
            let card = json!({
                "name": {"formatted_name": c["name"]},
                "phones": [{"phone": c["phone_number"]}],
            });
            Some(contacts_body(std::slice::from_ref(&card)))
        }
        _ => Some(UNSUPPORTED_MARKER.to_owned()),
    };
    // A contact card with nothing in it still reads as its marker.
    body.filter(|b| !b.trim().is_empty())
        .or_else(|| (payload["type"] == "contact").then(|| format!("{CONTACT_MARKER}]")))
}

/// The file a stored Telegram message carries, at position 0, found by Telegram's file id. None
/// once its sender was erased, nor for an id that cannot be one.
pub(crate) fn files(payload: &Value) -> Vec<InboundFile> {
    if masked_by_erasure(payload) || !is_message(payload) {
        return Vec::new();
    }
    let Some(file) = payload["attachments"][0].as_object() else {
        return Vec::new();
    };
    let kind = match file.get("kind").and_then(Value::as_str) {
        Some("image") => MediaKind::Image,
        Some("video") => MediaKind::Video,
        Some("audio") => MediaKind::Audio,
        Some("document") => MediaKind::Document,
        _ => return Vec::new(),
    };
    let Some(id) = file
        .get("media_id")
        .and_then(Value::as_str)
        .filter(|id| media_id_ok(id))
    else {
        return Vec::new();
    };
    vec![InboundFile {
        kind,
        position: 0,
        media_id: Some(id.to_owned()),
        declared_mime: file
            .get("mime")
            .and_then(Value::as_str)
            .filter(|m| m.contains('/') && m.len() <= 100)
            .unwrap_or(OCTET_STREAM)
            .to_owned(),
        filename: file
            .get("filename")
            .and_then(Value::as_str)
            .map(|n| n.chars().filter(|c| !c.is_control()).take(200).collect())
            .unwrap_or_default(),
    }]
}

/// Whether `id` can be a Telegram file id: letters, digits, `_` and `-`, at most 200.
fn media_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 200
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(extra: Value) -> Value {
        let mut p = json!({"surface": "telegram", "message_id": "5", "sender": {"id": "42"}});
        for (k, v) in extra.as_object().unwrap() {
            p[k] = v.clone();
        }
        p
    }

    #[test]
    fn bodies_read_under_the_inboxs_markers() {
        assert_eq!(
            body(&msg(json!({"type": "text", "text": "Merhaba"}))).as_deref(),
            Some("Merhaba")
        );
        assert_eq!(
            body(&msg(json!({"type": "photo", "text": "Bu"}))).as_deref(),
            Some("[image]\nBu")
        );
        assert_eq!(
            body(&msg(json!({"type": "voice"}))).as_deref(),
            Some("[audio]")
        );
        assert_eq!(
            body(&msg(json!({
                "type": "document",
                "attachments": [{"kind": "document", "media_id": "d", "filename": "teklif.pdf"}],
            })))
            .as_deref(),
            Some("[document: teklif.pdf]")
        );
        assert_eq!(
            body(&msg(json!({"type": "dice"}))).as_deref(),
            Some("[unsupported]")
        );
        let place = body(&msg(
            json!({"type": "location", "location": {"latitude": 41.0, "longitude": 29.0}}),
        ))
        .unwrap();
        assert!(place.starts_with("[location]"), "{place}");
        let card = body(&msg(
            json!({"type": "contact", "contact": {"name": "Bob", "phone_number": "+905551112233"}}),
        ))
        .unwrap();
        assert!(card.starts_with("[contact: Bob]"), "{card}");
        assert!(card.contains("+905551112233"), "{card}");
        assert_eq!(body(&json!({"type": "text", "text": "x"})), None);
        assert_eq!(
            body(&msg(
                json!({"type": "text", "text": "x", "erased_identity": true})
            )),
            None
        );
    }

    #[test]
    fn a_file_is_found_by_its_telegram_id() {
        let f = files(&msg(json!({
            "type": "document",
            "attachments": [{"kind": "document", "media_id": "abc_-1", "mime": "application/pdf", "filename": "a.pdf"}],
        })));
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].kind, MediaKind::Document);
        assert_eq!(f[0].media_id.as_deref(), Some("abc_-1"));
        assert_eq!(f[0].declared_mime, "application/pdf");
        assert_eq!(f[0].filename, "a.pdf");
        let photo = files(&msg(
            json!({"type": "photo", "attachments": [{"kind": "image", "media_id": "p"}]}),
        ));
        assert_eq!(photo[0].declared_mime, OCTET_STREAM);
        assert!(
            files(&msg(
                json!({"type": "photo", "attachments": [{"kind": "image", "media_id": "a/b"}]})
            ))
            .is_empty()
        );
        assert!(files(&msg(json!({"type": "text"}))).is_empty());
    }
}
