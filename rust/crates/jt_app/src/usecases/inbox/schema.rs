//! Shared JSON schemas for the request bodies/queries used on both inbox surfaces.
use serde_json::{Value, json};

/// The platform keys `conversations.list` takes, and `null` for none
/// (`super::platforms::keys`).
fn platform_keys() -> Value {
    let mut keys: Vec<Value> = super::platforms::keys()
        .into_iter()
        .map(Value::String)
        .collect();
    keys.push(Value::Null);
    Value::Array(keys)
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type":"object","additionalProperties":false,"properties":properties,"required":required})
}
/// The request schemas of the inbox's actions. `reply` and `send` take `image` (one image, as
/// before files, which since files also goes on Instagram, Messenger and email, and is refused
/// before queueing without a public base URL) or `files` (up to five, each a `file_id` of any
/// upload of the workspace or a `material_id`; one on a chat channel), never both
/// (`usecases::inbox::media`).
pub fn input(action: &str) -> Value {
    let identity = object(
        json!({"channel":{"type":"string","enum":["phone","email","instagram_dm","messenger","tiktok_dm","telegram","webchat"]},"value":{"type":"string","minLength":1},"capability_id":{"type":["string","null"],"format":"uuid"}}),
        &["channel", "value"],
    );
    // An approved WhatsApp template a message goes as (`usecases::inbox::templates`).
    let template = json!({"type":["object","null"],"additionalProperties":false,"required":["name","language"],"description":"WhatsApp only: the approved message template it goes as, instead of text. values: what each variable of its body says.","properties":{"name":{"type":"string"},"language":{"type":"string"},"values":{"type":"object","additionalProperties":{"type":"string"}}}});
    match action {
        "quotes.send" => object(
            json!({"amount_minor":{"type":"integer","minimum":0},"currency":{"type":"string","pattern":"^[A-Z]{3}$"},"valid_until":{"type":"string","format":"date-time"},"file_ref":{"type":["string","null"]},"channel":{"enum":["sms","email","whats_app","messenger","instagram_dm","tiktok_dm","telegram"]},"text":{"type":"string","minLength":1},"intent":{"enum":["reply","commercial"]},"request_key":{"type":["string","null"]}}),
            &[
                "amount_minor",
                "currency",
                "valid_until",
                "channel",
                "text",
                "intent",
            ],
        ),
        "appointments.book" => object(
            json!({"starts_at":{"type":"string","format":"date-time"},"ends_at":{"type":"string","format":"date-time"},"location":{"type":"string","minLength":1},"intent":{"enum":["reply","commercial"]}}),
            &["starts_at", "ends_at", "location", "intent"],
        ),
        "consent.record" => object(
            json!({"channel":{"enum":["sms","email","phone","whats_app","messenger","instagram_dm","tiktok_dm","telegram","webchat"]},"kind":{"enum":["explicit","implied_by_contract","withdrawn"]},"source":{"enum":["form","agent","import","iys_sync","customer"]},"at":{"type":"string","format":"date-time"}}),
            &["channel", "kind", "source", "at"],
        ),
        "ad_share.record" => object(
            json!({"granted":{"type":"boolean","description":"true: the person said their contact may be shared with ad platforms as an audience member; false: they withdrew it."},"source":{"enum":["form","agent","import","customer"]},"at":{"type":"string","format":"date-time"}}),
            &["granted", "source", "at"],
        ),
        "suppressions.add" => object(
            json!({"channel":{"enum":["sms","email","phone","whats_app","messenger","instagram_dm","tiktok_dm","telegram","webchat"]},"reason":{"enum":["manual"]}}),
            &["channel", "reason"],
        ),
        "suppressions.remove" => object(
            json!({"channel":{"enum":["sms","email","phone","whats_app","messenger","instagram_dm","tiktok_dm","telegram","webchat"]},"reason":{"enum":["manual","unsubscribe","bounce","complaint"]}}),
            &["channel", "reason"],
        ),
        "send" => object(
            json!({"template":template,"channel":{"enum":["sms","email","whats_app","messenger","instagram_dm","tiktok_dm","telegram"]},"text":{"type":"string"},"intent":{"enum":["commercial"]},"request_key":{"type":["string","null"]},"subject":{"type":["string","null"],"maxLength":998},"image":{"type":["object","null"],"additionalProperties":false,"description":"One image, as before files: since files it goes on WhatsApp, Instagram, Messenger, TikTok (JPEG or PNG up to 3 MB, where TikTok takes images in the conversation, else tiktok_media_unavailable) and email (refused images_not_supported_on_channel on SMS and comments), and without a public base URL it is refused before queueing (public_base_url_not_configured). Not with files.","properties":{"file_id":{"type":["string","null"],"format":"uuid"},"material_id":{"type":["string","null"],"format":"uuid"}}},"files":{"type":"array","maxItems":5,"description":"Files to send: each a file_id (any upload of this workspace) or a material_id (a library material that may be shared); one on WhatsApp, Instagram, Messenger or TikTok (a JPEG or PNG image only), up to 5 in an email. Not with image.","items":{"type":"object","additionalProperties":false,"properties":{"file_id":{"type":["string","null"],"format":"uuid"},"material_id":{"type":["string","null"],"format":"uuid"}}}}}),
            &["channel", "intent"],
        ),
        "conversations.list" => object(
            json!({"queue":{"type":"string","enum":["ours","unassigned","snoozed","all"],"default":"ours"},"platform":{"type":["string","null"],"enum":platform_keys(),"description":"Only the conversations on this platform: a channel (whats_app, instagram_dm, messenger, tiktok_dm, email, sms, phone, webchat, or one public channel, instagram_comment or facebook_comment), or comments for both public channels. Absent: every platform."},"order":{"type":"string","enum":["created","latest"],"default":"created","description":"created: oldest conversation first by creation (the default, as always). latest: newest first by the conversation's latest inbound message (else its latest outbound one, else its creation); a conversation a new message moves up is not on the later pages and shows at the top when the first page is read again; the key can also go down (an older message time written back), so a conversation already read may come again on a later page: key the rows by id."},"cursor":{"type":["string","null"],"description":"The next_cursor of the page before, read with the same order."},"limit":{"type":["integer","null"],"minimum":1,"maximum":499,"default":50}}),
            &[],
        ),
        "messages.list" => object(
            json!({"cursor":{"type":["string","null"]},"limit":{"type":["integer","null"],"minimum":1,"maximum":499,"default":50}}),
            &[],
        ),
        "message_media" => object(
            json!({"index":{"type":["integer","null"],"minimum":0,"maximum":19,"default":0,"description":"Which of the message's attachments (attachments[].index in messages_list or context; an email lists up to 20)."},"as":{"type":["string","null"],"enum":["content","file",null],"default":"content","description":"content: to be read (an image as an image, a document as its text, a scan as its page). file: the file's own bytes, of any kind, as an embedded resource."},"page":{"type":["integer","null"],"minimum":1,"description":"A PDF's page, from 1, as an image. Not with as: file."},"offset":{"type":["integer","null"],"minimum":0,"default":0,"description":"Where to start: characters of a document's text; bytes with as: file. Pass the next_offset of the answer before."},"length":{"type":["integer","null"],"minimum":1,"description":"The most to hand over: characters of text (default 30000, at most 100000); bytes with as: file (default and at most 4194304)."}}),
            &[],
        ),
        "message_original" => object(
            json!({"as":{"type":["string","null"],"enum":["content","file",null],"default":"content","description":"content: to be read. file: an email's own bytes (.eml, its files inside), as an embedded resource; emails only."},"offset":{"type":["integer","null"],"minimum":0,"default":0,"description":"Where to start: characters of an email's text and HTML; bytes with as: file. Pass the next_offset of the answer before."},"length":{"type":["integer","null"],"minimum":1,"description":"The most to hand over: characters of the text and of the HTML each (default 30000, at most 100000); bytes with as: file (default and at most 4194304)."}}),
            &[],
        ),
        "snooze" => object(
            json!({"until":{"type":"string","format":"date-time"}}),
            &["until"],
        ),
        "reply" => object(
            json!({"template":template,"text":{"type":"string"},"intent":{"type":"string","enum":["reply","commercial"]},"request_key":{"type":["string","null"]},"subject":{"type":["string","null"],"maxLength":998},"in_reply_to":{"type":["string","null"],"maxLength":998},"references":{"type":"array","maxItems":50,"items":{"type":"string","maxLength":998}},"cc":{"type":"array","maxItems":20,"items":{"type":"string","maxLength":320},"description":"Email replies only: who else gets it, named to everyone on it. Addresses, 20 at most with bcc; the customer, this mailbox and repeats are left out, so an email's own to and cc can be passed as they are to answer everyone."},"bcc":{"type":"array","maxItems":20,"items":{"type":"string","maxLength":320},"description":"Email replies only: who else gets it, named to nobody."},"item_id":{"type":["string","null"],"format":"uuid"},"visibility":{"enum":["public","private",null]},"image":{"type":["object","null"],"additionalProperties":false,"description":"One image, as before files: since files it goes on WhatsApp, Instagram, Messenger and email (refused images_not_supported_on_channel on SMS and comments), and without a public base URL it is refused before queueing (public_base_url_not_configured). Not with files.","properties":{"file_id":{"type":["string","null"],"format":"uuid"},"material_id":{"type":["string","null"],"format":"uuid"}}},"files":{"type":"array","maxItems":5,"description":"Files to send: each a file_id (any upload of this workspace) or a material_id (a library material that may be shared); one on WhatsApp, Instagram or Messenger, up to 5 in an email. Not with image.","items":{"type":"object","additionalProperties":false,"properties":{"file_id":{"type":["string","null"],"format":"uuid"},"material_id":{"type":["string","null"],"format":"uuid"}}}}}),
            &["intent"],
        ),
        "merges.apply" => object(json!({"keep":{"type":"string","format":"uuid"}}), &["keep"]),
        "people.erase" | "merges.undo" => {
            object(json!({"confirm":{"type":"boolean","default":false}}), &[])
        }
        "tasks.create" => object(
            json!({"title":{"type":"string","minLength":1},"due_at":{"type":"string","format":"date-time"},"assignee":{"type":["string","null"],"format":"uuid"}}),
            &["title", "due_at"],
        ),
        "tasks.list" => object(
            json!({"queue":{"type":"string","enum":["due_24h","overdue","all"],"default":"due_24h"},"assignee":{"type":["string","null"],"format":"uuid"}}),
            &[],
        ),
        "notes.add" => object(json!({"text":{"type":"string","minLength":1}}), &["text"]),
        "people.search" => object(
            json!({"q":{"type":"string","default":""},"limit":{"type":["integer","null"],"minimum":1,"maximum":500,"default":50},"offset":{"type":["integer","null"],"minimum":0,"default":0}}),
            &[],
        ),
        "people.create" => object(
            json!({"display_name":{"type":"string","minLength":1},"identities":{"type":"array","minItems":1,"items":identity},"source":{"oneOf":[{"type":"string","enum":["meta_ads","import","form","repeat"]},object(json!({"channel":{"type":"string","enum":["whats_app","instagram_dm","messenger","tiktok_dm","telegram","sms","email","webchat","phone"]}}), &["channel"])]}}),
            &["display_name", "identities", "source"],
        ),
        "people.set_kind" => object(
            json!({"kind":{"type":"string","enum":["unknown","business","individual"]},"note":{"type":["string","null"],"maxLength":500}}),
            &["kind"],
        ),
        "identities.add" => identity,
        "events.report" => {
            let variants: Vec<Value> = [
                ("call_made", object(json!({"connected":{"type":"boolean"}}), &["connected"])),
                ("appointment_booked",object(json!({}), &[])),
                ("meeting_held",object(json!({}), &[])),
                ("quote_accepted",object(json!({}), &[])),
                ("won",object(json!({"product":{"type":"string","minLength":1},"amount_minor":{"type":"integer","minimum":0},"currency":{"type":"string","pattern":"^[A-Z]{3}$"}}), &["product","amount_minor","currency"])),
                ("lost",object(json!({"reason_key":{"type":"string","minLength":1}}), &["reason_key"])),
                ("snoozed",object(json!({"until":{"type":"string","format":"date-time"}}), &["until"])),
                ("reopened",object(json!({}), &[])),
            ].into_iter().map(|(kind,payload)| json!({"properties":{"kind":{"const":kind},"payload":payload},"required":["kind","payload"]})).collect();
            let mut schema = object(
                json!({"kind":{"type":"string","enum":["call_made","appointment_booked","meeting_held","quote_accepted","won","lost","snoozed","reopened"]},"idempotency_key":{"type":"string","minLength":1},"payload":{"type":"object"}}),
                &["kind", "idempotency_key", "payload"],
            );
            schema["oneOf"] = json!(variants);
            schema
        }
        "lost_reasons.set" => object(
            json!({"key":{"type":"string","minLength":1},"label":{"type":"string","minLength":1},"active":{"type":"boolean"}}),
            &["key", "label", "active"],
        ),
        "journeys.assign_owner" => object(
            json!({"user_id":{"type":["string","null"],"format":"uuid"}}),
            &[],
        ),
        "public.hide" => object(json!({"hidden":{"type":"boolean"}}), &["hidden"]),
        "public.delete" => object(json!({"confirm":{"type":"boolean","default":false}}), &[]),
        "public.mark_handled" => object(
            json!({"item_ids":{"type":"array","minItems":1,"maxItems":100,"items":{"type":"string","format":"uuid"}},"reason":{"enum":["no_reply_needed","spam","duplicate","answered_elsewhere"]}}),
            &["item_ids", "reason"],
        ),
        "public.approve" => object(
            json!({"text":{"type":["string","null"],"minLength":1}}),
            &[],
        ),
        "status_labels.set" => object(
            json!({"labels":{"type":"object","propertyNames":{"enum":["new","contacted","unreachable","appointment","met","quoted","pending","won","lost"]},"additionalProperties":{"type":"string","minLength":1}}}),
            &["labels"],
        ),
        "comment_rules.set" => object(
            json!({"rules":{"type":"array","maxItems":50,"items":object(
                json!({"key":{"type":"string","minLength":1,"maxLength":60},
                       "keywords":{"type":"array","minItems":1,"maxItems":20,"items":{"type":"string","minLength":1,"maxLength":60}},
                       "capability_id":{"type":["string","null"],"format":"uuid"},
                       "subject_external_id":{"type":["string","null"],"maxLength":128},
                       "private_text":{"type":"string","minLength":1,"maxLength":1000},
                       "public_text":{"type":["string","null"],"maxLength":300},
                       "active":{"type":"boolean"},
                       "auto":{"type":"boolean","default":false}}),
                &["key", "keywords", "private_text", "active"],
            )}}),
            &["rules"],
        ),
        "email_settings_set" => object(
            json!({"sender_company":{"type":"string","maxLength":200},"sender_address":{"type":"string","maxLength":300},"privacy_notice_url":{"type":"string","maxLength":2048},"b2b_basis":{"type":"array","items":{"enum":["email","sms","whats_app","instagram_dm","messenger"]}},"require_iys_lookup":{"type":"boolean"},"legal_ack":object(json!({"counsel_confirmed":{"type":"boolean"},"note":{"type":"string","minLength":1,"maxLength":500}}),&["counsel_confirmed","note"])}),
            &[],
        ),
        "public.label" => object(
            json!({"labels":{"type":"array","minItems":1,"maxItems":100,"items":object(
                json!({"item_id":{"type":"string","format":"uuid"},
                       "label":{"enum":["question","praise","complaint","sale","spam","abuse","other"]},
                       "topic":{"type":["string","null"],"maxLength":80}}),
                &["item_id", "label"],
            )}}),
            &["labels"],
        ),
        "whatsapp_templates.create" => object(
            json!({
                "capability_id":{"type":["string","null"],"format":"uuid"},
                "name":{"type":"string","minLength":1,"maxLength":jt_inbox::MAX_TEMPLATE_NAME,"pattern":"^[a-z0-9_]+$"},
                "language":{"type":"string","minLength":2,"maxLength":7},
                "category":{"enum":["utility","marketing"]},
                "body":{"type":"string","minLength":1,"maxLength":jt_inbox::MAX_TEMPLATE_BODY},
                "footer":{"type":["string","null"],"maxLength":jt_inbox::MAX_TEMPLATE_FOOTER},
                "examples":{"type":"object","additionalProperties":{"type":"string"}}
            }),
            &["name", "language", "category", "body"],
        ),
        "whatsapp_templates.delete" => object(
            json!({
                "capability_id":{"type":["string","null"],"format":"uuid"},
                "name":{"type":"string","minLength":1},
                "language":{"type":"string","minLength":2}
            }),
            &["name", "language"],
        ),
        "community.set" => {
            let contact = object(
                json!({"name":{"type":"string","minLength":1,"maxLength":100},"phone":{"type":"string","maxLength":40}}),
                &["name"],
            );
            let contact = json!({"anyOf":[contact,{"type":"null"}]});
            object(
                json!({
                    "guard":object(json!({
                        "words":{"type":"array","maxItems":200,"items":{"type":"string","minLength":1,"maxLength":60}},
                        "links":{"type":"boolean"},
                        "hide_labelled":{"type":"boolean"},
                        "people":{"type":"array","maxItems":500,"items":object(json!({"person_id":{"type":"string","format":"uuid"},"reason":{"type":"string","maxLength":200}}),&["person_id"])},
                        "rule":{"type":"string","maxLength":1000}}), &[]),
                    "replies":{"type":"array","maxItems":60,"items":object(json!({
                        "key":{"type":"string","minLength":1,"maxLength":60},
                        "situation":{"enum":super::community::SITUATIONS},
                        "text":{"type":"string","minLength":1,"maxLength":1000},
                        "approved":{"type":"boolean","default":false}}), &["key","situation","text"])},
                    "crisis":object(json!({
                        "thresholds":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"integer","minimum":1,"maximum":10000}},
                        "stop_posts_from":{"type":"integer","minimum":0,"maximum":3},
                        "decides":contact,"backup":contact}), &[]),
                    "away":object(json!({"on":{"type":"boolean"},"text":{"type":"string","maxLength":1000}}), &[]),
                    "review_places":{"type":"array","maxItems":20,"items":object(json!({"platform":{"type":"string","minLength":1,"maxLength":60},"url":{"type":"string","minLength":1,"maxLength":500}}),&["platform","url"])},
                    "recovery":{"type":"array","maxItems":20,"items":object(json!({"platform":{"type":"string","minLength":1,"maxLength":60},"backup":{"type":"string","maxLength":100},"note":{"type":"string","maxLength":200},"two_step":{"type":"boolean"}}),&["platform","backup"])},
                    "engage_per_day":{"type":"integer","minimum":0,"maximum":20},
                    "follow_up_days":{"type":"integer","minimum":0,"maximum":7},
                    "mail":{"type":"boolean"}
                }),
                &[],
            )
        }
        "community.open" => object(
            json!({
                "kind":{"enum":["case","crisis","hand","outside"]},
                "title":{"type":"string","minLength":1,"maxLength":200},
                "note":{"type":["string","null"],"maxLength":2000},
                "topic":{"type":["string","null"],"maxLength":80},
                "conversation_id":{"type":["string","null"],"format":"uuid"},
                "person_id":{"type":["string","null"],"format":"uuid"},
                "job":{"enum":["pin","block","engage","hide","reply","other",null]},
                "platform":{"type":["string","null"],"maxLength":60},
                "author":{"type":["string","null"],"maxLength":100},
                "url":{"type":["string","null"],"maxLength":500},
                "rating":{"type":["integer","null"],"minimum":1,"maximum":5},
                "label":{"enum":["question","praise","complaint","sale","spam","abuse","other",null]},
                "reply":{"type":["string","null"],"maxLength":1000},
                "level":{"type":["integer","null"],"minimum":1,"maximum":3}
            }),
            &["kind", "title"],
        ),
        "community.update" => object(
            json!({
                "action":{"enum":["take","replied","note","close","raise","review"]},
                "text":{"type":["string","null"],"maxLength":2000},
                "outcome":{"type":["string","null"],"maxLength":2000},
                "level":{"type":["integer","null"],"minimum":1,"maximum":3},
                "resume_posting":{"type":"boolean","default":false}
            }),
            &["action"],
        ),
        "community.report" => object(
            json!({"days":{"type":"integer","minimum":1,"maximum":90,"default":30}}),
            &[],
        ),
        "community.check" => object(
            json!({
                "what":{"enum":super::community::CHECKS},
                "note":{"type":["string","null"],"maxLength":2000},
                "found":{"type":["integer","null"],"minimum":0},
                "conversation_id":{"type":["string","null"],"format":"uuid"}
            }),
            &["what"],
        ),
        _ => object(json!({}), &[]),
    }
}
/// MCP adds path identifiers to exactly the panel's body/query fields.
pub fn tool(action: &str) -> Value {
    let mut out = input(action);
    let id = match action {
        "context" | "conversations.get" | "messages.list" | "take_over" | "hand_to_agent"
        | "snooze" | "unsnooze" | "close" | "reply" => Some("conversation_id"),
        "people.get"
        | "identities.add"
        | "journeys.open"
        | "people.erase"
        | "people.set_kind"
        | "consent.record"
        | "ad_share.record"
        | "consent.list"
        | "suppressions.add"
        | "suppressions.remove"
        | "send" => Some("person_id"),
        "quotes.send"
        | "quotes.list"
        | "appointments.book"
        | "journeys.get"
        | "journeys.assign_owner"
        | "events.report"
        | "tasks.create"
        | "notes.add" => Some("journey_id"),
        "merges.apply" | "merges.undo" | "merges.refuse" => Some("merge_id"),
        "tasks.complete" => Some("task_id"),
        "quotes.accept" => Some("quote_id"),
        "appointments.cancel" | "appointments.held" => Some("appointment_id"),
        "public.hide" | "public.delete" => Some("item_id"),
        "public.approve" | "public.discard" => Some("outbox_id"),
        "community.update" => Some("record_id"),
        "message_media" | "message_original" => Some("message_id"),
        _ => None,
    };
    if let Some(id) = id {
        out["properties"][id] = json!({"type":"string","format":"uuid"});
        out["required"]
            .as_array_mut()
            .expect("object schema")
            .push(json!(id));
    }
    out
}
