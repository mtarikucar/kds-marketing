//! TikTok's Business Messaging webhooks, read: the body of a delivery to `/hooks/tiktok_dm`
//! (`jt_webhook`), which the gate checks the `Tiktok-Signature` of when one comes. Pure: no call,
//! no clock.
//!
//! **The body** (official page "Subscribe to Business Messaging Webhook events via Webhooks
//! API", "Webhook schema"): one event per delivery, a JSON object of `client_key` (the app's id),
//! `event` (its name), `create_time` (Unix seconds), `user_openid` (the business account's open
//! id: a `tiktok_dm` capability's external id) and `content`, the event's own fields as a
//! serialized JSON string, which names the conversation (`conversation_id`).
//!
//! **What is taken from it: only which conversation to read.** Nothing of the content is trusted
//! or kept: the gate has the conversation read back from TikTok's API with the account's own
//! token (`jt_app::usecases::inbox::tiktok`). The events that do so
//! ([`jt_app::usecases::connector::TIKTOK_DM_HOOK_EVENTS`]): `im_receive_msg` (a customer wrote),
//! `im_send_msg` (the business sent a message: through this system, the TikTok app or an
//! automatic message; the read finds it as the business's own) and `im_referral_msg` (a customer
//! entered the conversation from an ad or a TikTok.me link). Every other event is acknowledged and
//! dropped: `im_mark_read_msg` (a customer read the conversation: read receipts are not kept, as
//! no TikTok message's delivery is tracked), `im_receive_msg_eu` (a message from the EEA,
//! Switzerland or the UK, which names no conversation and whose messages TikTok's API does not
//! give), the automatic messages' settings and reviews, and a high-intent comment.

use jt_app::usecases::connector::TIKTOK_DM_HOOK_EVENTS;
use jt_app::usecases::inbox::tiktok::id_ok;
use serde_json::Value;

/// The longest text field taken (an event name, a client key, an open id), in characters.
const MAX_FIELD_CHARS: usize = 256;

/// Why a body is not a TikTok Business Messaging webhook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// Not a JSON object.
    NotJson,
    /// No event name.
    NoEvent,
}

/// One TikTok Business Messaging webhook, read (see the module docs). `Debug` leaves the open id
/// and the conversation's id out.
#[derive(Clone, PartialEq, Eq)]
pub struct DmHook {
    /// The app it was sent for (`client_key`); empty when the body names none.
    pub client_key: String,
    /// The event's name.
    pub event: String,
    /// The business account's open id (`user_openid`); empty when the body names none.
    pub open_id: String,
    /// The conversation `content.conversation_id` names, when it names one that can be a TikTok
    /// id.
    pub conversation_id: Option<String>,
}

impl std::fmt::Debug for DmHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DmHook")
            .field("event", &self.event)
            .finish_non_exhaustive()
    }
}

/// `value` as a field: a string of at most [`MAX_FIELD_CHARS`] characters, none of them
/// control, trimmed.
fn field(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| {
            !s.is_empty()
                && s.chars().count() <= MAX_FIELD_CHARS
                && !s.chars().any(char::is_control)
        })
        .map(str::to_owned)
}

/// Reads the body `raw` of a delivery (see the module docs).
pub fn parse(raw: &[u8]) -> Result<DmHook, ParseError> {
    let body: Value = serde_json::from_slice(raw).map_err(|_| ParseError::NotJson)?;
    let Value::Object(body) = body else {
        return Err(ParseError::NotJson);
    };
    let event = body
        .get("event")
        .and_then(field)
        .ok_or(ParseError::NoEvent)?;
    // `content` is a serialized JSON string; an object is taken as is.
    let content = match body.get("content") {
        Some(Value::String(text)) => serde_json::from_str::<Value>(text).unwrap_or(Value::Null),
        Some(object @ Value::Object(_)) => object.clone(),
        _ => Value::Null,
    };
    Ok(DmHook {
        client_key: body.get("client_key").and_then(field).unwrap_or_default(),
        event,
        open_id: body.get("user_openid").and_then(field).unwrap_or_default(),
        conversation_id: content["conversation_id"]
            .as_str()
            .map(str::trim)
            .filter(|id| id_ok(id))
            .map(str::to_owned),
    })
}

impl DmHook {
    /// The conversation to read back: the one an event of [`TIKTOK_DM_HOOK_EVENTS`] names; `None`
    /// for any other event, or one naming none.
    pub fn conversation(&self) -> Option<&str> {
        TIKTOK_DM_HOOK_EVENTS
            .contains(&self.event.as_str())
            .then_some(self.conversation_id.as_deref())
            .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `im_receive_msg` example of the official page "Subscribe to Business Messaging Webhook
    /// events via Webhooks API" (its placeholders filled in).
    const RECEIVE: &str = r#"{
  "client_key": "bwo1m23456a7k89",
  "event": "im_receive_msg",
  "create_time": 1701090882,
  "user_openid": "b1d2f34d-5b6c-78fb-91c2-cd345678912b",
  "content": "{\"from\":\"vappe256\",\"to\":\"userxyz\",\"unique_identifier\":\"u-1\",\"from_user\": {\"id\": \"u-1\",\"role\": \"personal_account\"}, \"to_user\": {\"id\": \"b1d2f34d-5b6c-78fb-91c2-cd345678912b\",\"role\": \"business_account\"},\"conversation_id\":\"a1AbcBdeCfghDijkEF2b3+lmGn==\",\"message_id\":\"m-1\", \"timestamp\":1701090879815, \"type\":\"image\",\"image\":{\"media_id\":\"v1=\"},\"scene_type\":0,\"is_follower\":true,\"message_tag\":{\"source\":\"APP\"}}"
}"#;

    #[test]
    fn a_delivery_names_only_the_account_and_the_conversation_to_read() {
        let hook = parse(RECEIVE.as_bytes()).unwrap();
        assert_eq!(hook.client_key, "bwo1m23456a7k89");
        assert_eq!(hook.event, "im_receive_msg");
        assert_eq!(hook.open_id, "b1d2f34d-5b6c-78fb-91c2-cd345678912b");
        assert_eq!(hook.conversation(), Some("a1AbcBdeCfghDijkEF2b3+lmGn=="));
        // Nothing the content says about the message is read, nor shown.
        let printed = format!("{hook:?}");
        assert!(
            !printed.contains("a1Abc") && !printed.contains("b1d2f34d"),
            "{printed}"
        );
    }

    #[test]
    fn only_a_message_event_names_a_conversation_to_read() {
        for event in ["im_receive_msg", "im_send_msg", "im_referral_msg"] {
            let body = RECEIVE.replace("im_receive_msg", event);
            assert!(
                parse(body.as_bytes()).unwrap().conversation().is_some(),
                "{event}"
            );
        }
        for event in [
            "im_mark_read_msg",
            "im_receive_msg_eu",
            "im_auto_message_config_update",
            "im_receive_high_intent_comment",
            "authorization.removed",
        ] {
            let body = RECEIVE.replace("im_receive_msg", event);
            assert_eq!(
                parse(body.as_bytes()).unwrap().conversation(),
                None,
                "{event}"
            );
        }
        // The EU event's own example names no conversation at all.
        let eu = r#"{"client_key":"k","event":"im_receive_msg_eu","create_time":1701090882,"user_openid":"o","content":"{\"to\":\"userxyz\", \"to_user\": {\"id\": \"o\",\"role\": \"business_account\"},\"timestamp\":1701090879815}"}"#;
        assert_eq!(parse(eu.as_bytes()).unwrap().conversation_id, None);
    }

    #[test]
    fn a_body_that_is_not_a_webhook_is_refused_and_a_bad_conversation_is_none() {
        assert_eq!(parse(b"not json"), Err(ParseError::NotJson));
        assert_eq!(parse(b"[1]"), Err(ParseError::NotJson));
        assert_eq!(parse(br#"{"user_openid":"o"}"#), Err(ParseError::NoEvent));
        let bad = r#"{"event":"im_receive_msg","user_openid":"o","content":"{\"conversation_id\":\"a b\"}"}"#;
        assert_eq!(parse(bad.as_bytes()).unwrap().conversation(), None);
        let object =
            r#"{"event":"im_send_msg","user_openid":"o","content":{"conversation_id":"c-1"}}"#;
        assert_eq!(
            parse(object.as_bytes()).unwrap().conversation(),
            Some("c-1")
        );
    }
}
