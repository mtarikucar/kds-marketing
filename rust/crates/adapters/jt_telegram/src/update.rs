//! The updates a bot's webhook delivers (`/hooks/telegram/<workspace>/<bot>`), read into the one
//! inbound event the inbox files (`jt_app::usecases::inbox::telegram`). Pure: no I/O.
//!
//! Only a `message` in a **private** chat is taken (a person writing to the bot); an edit, a
//! group's or a channel's message, a message from another bot and any other update are
//! acknowledged and dropped ([`parse`] answers `Ok(None)`). The event:
//!
//! - **id**: `<bot id>:<chat id>:<message id>`, unique within the workspace, so a redelivery is
//!   stored once;
//! - **kind**: `Message`;
//! - **payload** (the inbox's own shape, never Telegram's whole update; the keys that name or
//!   quote the person are among those an erasure masks): `surface: "telegram"`, `message_id` (the
//!   chat's message id, as a string), `sender.id` (the person's Telegram id, which is their chat's
//!   id with the bot), `name` (their first and last name), `username`, `type` (`text`, `photo`,
//!   `video`, `animation`, `video_note`, `voice`, `audio`, `document`, `sticker`, `location`,
//!   `venue`, `contact`, or `other`), `text` (the text, or the file's caption), `attachments`
//!   (the file: `kind` `image`, `video`, `audio` or `document`, its `media_id` (Telegram's
//!   `file_id`), `mime` and `filename` when Telegram names them), `location` (`latitude`,
//!   `longitude`, and a venue's `name` and `address`), `contact` (`phone_number`, `name`);
//! - **occurred_at**: the message's `date`.

use jt_app::ports::connectors::InboundEventDraft;
use jt_connector::EventKind;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;

/// The longest Telegram file id taken (Telegram's are under 100 characters).
pub const MAX_FILE_ID: usize = 200;

/// An update the parser cannot read (not JSON, not an object).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unreadable;

/// Whether `id` can be a Telegram `file_id`: letters, digits, `_` and `-`, at most
/// [`MAX_FILE_ID`].
pub fn file_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_FILE_ID
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn int_text(v: &Value) -> Option<String> {
    v.as_i64().map(|n| n.to_string())
}

/// The event update `raw` makes for bot `bot_id` (see the module docs): `Ok(None)` for an update
/// the inbox does not take.
pub fn parse(raw: &[u8], bot_id: &str) -> Result<Option<InboundEventDraft>, Unreadable> {
    let update: Value = serde_json::from_slice(raw).map_err(|_| Unreadable)?;
    if !update.is_object() {
        return Err(Unreadable);
    }
    let m = &update["message"];
    if !m.is_object() || m["chat"]["type"] != "private" || m["from"]["is_bot"] == true {
        return Ok(None);
    }
    let (Some(chat), Some(message_id), Some(sender)) = (
        int_text(&m["chat"]["id"]),
        int_text(&m["message_id"]),
        int_text(&m["from"]["id"]),
    ) else {
        return Ok(None);
    };
    let name = [
        m["from"]["first_name"].as_str(),
        m["from"]["last_name"].as_str(),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    let text = m["text"].as_str().or(m["caption"].as_str());
    let mut payload = Map::new();
    payload.insert("surface".into(), json!("telegram"));
    payload.insert("message_id".into(), json!(message_id));
    payload.insert("sender".into(), json!({"id": sender}));
    if !name.is_empty() {
        payload.insert("name".into(), json!(name));
    }
    if let Some(username) = m["from"]["username"].as_str() {
        payload.insert("username".into(), json!(username));
    }
    if let Some(text) = text.filter(|t| !t.trim().is_empty()) {
        payload.insert("text".into(), json!(text));
    }
    let file = |kind: &str, f: &Value| -> Option<Value> {
        let id = f["file_id"].as_str().filter(|id| file_id_ok(id))?;
        let mut out = json!({"kind": kind, "media_id": id});
        if let Some(mime) = f["mime_type"].as_str() {
            out["mime"] = json!(mime);
        }
        if let Some(name) = f["file_name"].as_str() {
            out["filename"] = json!(name);
        }
        Some(out)
    };
    let (kind, attachment) = if m["text"].is_string() {
        ("text", None)
    } else if let Some(sizes) = m["photo"].as_array() {
        // The largest size Telegram made of the photo is the last.
        ("photo", sizes.last().and_then(|p| file("image", p)))
    } else if m["video"].is_object() {
        ("video", file("video", &m["video"]))
    } else if m["animation"].is_object() {
        ("animation", file("video", &m["animation"]))
    } else if m["video_note"].is_object() {
        ("video_note", file("video", &m["video_note"]))
    } else if m["voice"].is_object() {
        ("voice", file("audio", &m["voice"]))
    } else if m["audio"].is_object() {
        ("audio", file("audio", &m["audio"]))
    } else if m["document"].is_object() {
        ("document", file("document", &m["document"]))
    } else if m["sticker"].is_object() {
        // Only a still sticker (a WebP image) is kept as a file; an animated or video one is
        // named by its marker alone.
        let still = m["sticker"]["is_animated"] != true && m["sticker"]["is_video"] != true;
        (
            "sticker",
            still.then(|| file("image", &m["sticker"])).flatten(),
        )
    } else if m["venue"].is_object() {
        let v = &m["venue"];
        payload.insert(
            "location".into(),
            json!({
                "latitude": v["location"]["latitude"],
                "longitude": v["location"]["longitude"],
                "name": v["title"],
                "address": v["address"],
            }),
        );
        ("venue", None)
    } else if m["location"].is_object() {
        payload.insert(
            "location".into(),
            json!({"latitude": m["location"]["latitude"], "longitude": m["location"]["longitude"]}),
        );
        ("location", None)
    } else if m["contact"].is_object() {
        let c = &m["contact"];
        let name = [c["first_name"].as_str(), c["last_name"].as_str()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        payload.insert(
            "contact".into(),
            json!({"phone_number": c["phone_number"], "name": name}),
        );
        ("contact", None)
    } else {
        ("other", None)
    };
    payload.insert("type".into(), json!(kind));
    if let Some(attachment) = attachment {
        payload.insert("attachments".into(), json!([attachment]));
    }
    let occurred_at = m["date"]
        .as_i64()
        .and_then(|s| OffsetDateTime::from_unix_timestamp(s).ok());
    Ok(Some(InboundEventDraft {
        external_id: format!("{bot_id}:{chat}:{message_id}"),
        kind: EventKind::Message,
        payload: Value::Object(payload),
        occurred_at,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(update: Value) -> Option<InboundEventDraft> {
        parse(update.to_string().as_bytes(), "77").unwrap()
    }

    fn private(extra: Value) -> Value {
        let mut m = json!({
            "message_id": 5,
            "date": 1_766_000_000,
            "from": {"id": 42, "is_bot": false, "first_name": "Ada", "last_name": "L", "username": "ada"},
            "chat": {"id": 42, "type": "private"},
        });
        for (k, v) in extra.as_object().unwrap() {
            m[k] = v.clone();
        }
        json!({"update_id": 1, "message": m})
    }

    #[test]
    fn a_private_text_is_one_message() {
        let d = parsed(private(json!({"text": "Merhaba"}))).unwrap();
        assert_eq!(d.external_id, "77:42:5");
        assert_eq!(d.kind, EventKind::Message);
        assert_eq!(d.payload["surface"], "telegram");
        assert_eq!(d.payload["sender"]["id"], "42");
        assert_eq!(d.payload["name"], "Ada L");
        assert_eq!(d.payload["username"], "ada");
        assert_eq!(d.payload["type"], "text");
        assert_eq!(d.payload["text"], "Merhaba");
        assert!(d.payload.get("attachments").is_none());
        assert_eq!(d.occurred_at.unwrap().unix_timestamp(), 1_766_000_000);
    }

    #[test]
    fn a_photo_keeps_its_largest_size_and_caption() {
        let d = parsed(private(json!({
            "photo": [{"file_id": "small-1"}, {"file_id": "large_2"}],
            "caption": "Bunu istiyorum",
        })))
        .unwrap();
        assert_eq!(d.payload["type"], "photo");
        assert_eq!(d.payload["text"], "Bunu istiyorum");
        assert_eq!(
            d.payload["attachments"],
            json!([{"kind": "image", "media_id": "large_2"}])
        );
    }

    #[test]
    fn files_carry_their_kind_type_and_name() {
        let d = parsed(private(json!({
            "document": {"file_id": "doc", "mime_type": "application/pdf", "file_name": "teklif.pdf"},
        })))
        .unwrap();
        assert_eq!(
            d.payload["attachments"],
            json!([{"kind": "document", "media_id": "doc", "mime": "application/pdf", "filename": "teklif.pdf"}])
        );
        let voice = parsed(private(
            json!({"voice": {"file_id": "v", "mime_type": "audio/ogg"}}),
        ))
        .unwrap();
        assert_eq!(voice.payload["type"], "voice");
        assert_eq!(voice.payload["attachments"][0]["kind"], "audio");
        let animated = parsed(private(
            json!({"sticker": {"file_id": "s", "is_animated": true}}),
        ))
        .unwrap();
        assert_eq!(animated.payload["type"], "sticker");
        assert!(animated.payload.get("attachments").is_none());
        let bad_id = parsed(private(json!({"video": {"file_id": "a/b"}}))).unwrap();
        assert!(bad_id.payload.get("attachments").is_none());
    }

    #[test]
    fn places_and_contacts_are_kept_apart() {
        let d = parsed(private(
            json!({"location": {"latitude": 41.0, "longitude": 29.0}}),
        ))
        .unwrap();
        assert_eq!(d.payload["type"], "location");
        assert_eq!(d.payload["location"]["latitude"], 41.0);
        let c = parsed(private(
            json!({"contact": {"phone_number": "+905551112233", "first_name": "Bob"}}),
        ))
        .unwrap();
        assert_eq!(c.payload["contact"]["phone_number"], "+905551112233");
        assert_eq!(c.payload["contact"]["name"], "Bob");
    }

    #[test]
    fn what_the_inbox_does_not_take_is_dropped() {
        let mut group = private(json!({"text": "hi"}));
        group["message"]["chat"]["type"] = json!("group");
        assert!(parsed(group).is_none());
        let mut bot = private(json!({"text": "hi"}));
        bot["message"]["from"]["is_bot"] = json!(true);
        assert!(parsed(bot).is_none());
        assert!(parsed(json!({"update_id": 2, "edited_message": {"text": "x"}})).is_none());
        assert!(parsed(json!({"update_id": 3})).is_none());
        assert_eq!(parse(b"not json", "77"), Err(Unreadable));
        assert_eq!(parse(b"[]", "77"), Err(Unreadable));
    }
}
