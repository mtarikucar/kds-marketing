//! A message as text: the markers that stand for its files, places, cards and forms.

use super::*;

/// The first line of a stored message that carries a photo (an image file): this marker, then its
/// caption or text on the next line when it has one. The file itself is recorded apart
/// (`super::super::media`), fetched by the media job; the automatic replies read a customer's photo
/// from the store or the provider, in memory.
pub(crate) const IMAGE_MARKER: &str = "[image]";
/// The first line of a stored message that carries a document: this marker (with the file's name,
/// `[document: name]`, when it has one, else `[document]`), then its caption on the next line when
/// it has one.
pub(crate) const DOCUMENT_MARKER: &str = "[document";
/// The first line of a stored message that carries an audio (a voice message among them).
pub(crate) const AUDIO_MARKER: &str = "[audio]";
/// The first line of a stored message that carries a video, its caption or text after it.
pub(crate) const VIDEO_MARKER: &str = "[video]";
/// The first line of a stored message that carries a sticker (kept as an image).
pub(crate) const STICKER_MARKER: &str = "[sticker]";
/// The first line of a message in which an Instagram customer mentioned the business in their
/// story: its media is never kept (Meta lets no one store it).
pub(crate) const STORY_MENTION_MARKER: &str = "[story mention]";
/// The first line of a customer's reply to the business's story, their text after it.
pub(crate) const STORY_REPLY_MARKER: &str = "[story reply]";
/// The first line of a message that shares an Instagram story in the chat (`ig_story`: the
/// business sharing one of its own stories from the Instagram app, or a customer sharing one),
/// its text after it. Like a story mention, its media is never kept (Meta lets no one store a
/// story's): the panel reads it when a person asks (`story`), the automatic replies' model in
/// memory for one answer.
pub(crate) const SHARED_STORY_MARKER: &str = "[shared story]";
/// The first line of a message sharing a post (`[shared post: title]` with its title); the page
/// it links to on the next line when its address is one ([`page_link`]), then the person's text.
pub(crate) const SHARED_POST_MARKER: &str = "[shared post";
/// The first line of a message sharing a reel (`[reel: title]` with its title); the page it
/// links to on the next line when its address is one ([`page_link`]), then the person's text.
pub(crate) const REEL_MARKER: &str = "[reel";
/// The first line of a Messenger message sharing a link, `[link: title]`.
pub(crate) const LINK_MARKER: &str = "[link";
/// The first line of a message whose content cannot be read here: a view-once photo or video, a
/// message the provider says it does not support, a type no one knows.
pub(crate) const UNSUPPORTED_MARKER: &str = "[unsupported]";
/// The first line of a WhatsApp message sharing a place (`[location: name]` with the place's
/// name, else `[location]`): its address on the next line when it has one, then its coordinates
/// on a line of their own as `<latitude>, <longitude>`.
pub(crate) const LOCATION_MARKER: &str = "[location";
/// The first line of a WhatsApp message sharing contact cards (`[contact: name]`, the first
/// card's name): one line per card after it, its name, numbers and email ([`MAX_CONTACTS`]).
pub(crate) const CONTACT_MARKER: &str = "[contact";
/// The first line of a WhatsApp reaction, `[reaction: <emoji>]`: alone, the message it answers
/// named only in its event (`reaction.message_id`).
pub(crate) const REACTION_MARKER: &str = "[reaction";
/// The first line of an order sent from a WhatsApp catalog: the customer's own text on the second
/// line (empty when they wrote none and items follow), then one line per item
/// (`<quantity> x <product id> <price> <currency>`, [`MAX_ORDER_ITEMS`]).
pub(crate) const ORDER_MARKER: &str = "[order]";
/// The first line of the answers to a WhatsApp form (a Flow's `nfm_reply`): the form's own label
/// on the second line (empty when it has none and answers follow), then one `field: answer` line
/// per answer ([`MAX_FORM_ANSWERS`]).
pub(crate) const FORM_REPLY_MARKER: &str = "[form reply]";
/// The whole body of a message its sender deleted after it was stored (a customer who unsent it
/// on Instagram or Messenger, the business deleting it from the WhatsApp Business app): nothing of
/// what it said is kept.
pub(crate) const DELETED_MARKER: &str = "[deleted]";
/// The first line of an email too large to be read whole (over the mail adapter's bound on a
/// message): the text that could be read from its first bytes follows on the next lines, when
/// there is any; none of its files was kept.
pub(crate) const EMAIL_TOO_LARGE_MARKER: &str = "[email too large]";

/// The most contact cards one message lists; the rest are counted.
pub(crate) const MAX_CONTACTS: usize = 5;
/// The most numbers, and emails, listed for one contact card.
pub(super) const MAX_CONTACT_FIELDS: usize = 3;
/// The most items one order lists; the rest are counted.
pub(crate) const MAX_ORDER_ITEMS: usize = 20;
/// The most answers one form reply lists.
pub(crate) const MAX_FORM_ANSWERS: usize = 20;
/// The longest field name of a form answer kept, in characters.
pub(super) const MAX_FORM_KEY: usize = 60;
/// The longest emoji of a reaction kept, in characters.
pub(super) const MAX_EMOJI: usize = 16;

/// `text` as one line: every space, tab or line end a single space, any other control character
/// gone, trimmed, at most `max` characters.
pub(super) fn one_line(text: &str, max: usize) -> String {
    let line: String = text
        .chars()
        .filter_map(|c| {
            if c.is_whitespace() {
                Some(' ')
            } else if c.is_control() {
                None
            } else {
                Some(c)
            }
        })
        .collect();
    let line: String = line.trim().chars().take(max).collect();
    line.trim_end().to_owned()
}

/// The most digits on either side of a number's decimal point a payload's number may have.
pub(super) const MAX_NUMBER_DIGITS: usize = 15;

/// A number a payload gives as a JSON number or a string of one, as given (a string trimmed),
/// when it is a plain decimal: an optional sign, 1 to [`MAX_NUMBER_DIGITS`] digits, and
/// optionally a point and 1 to [`MAX_NUMBER_DIGITS`] more (so at most a few dozen characters).
/// Anything else (an exponent, a long run of digits, any other character) is dropped.
pub(super) fn number_as_given(v: &Value) -> Option<String> {
    let given = match v {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.trim().to_owned(),
        _ => return None,
    };
    let unsigned = given.strip_prefix(['-', '+']).unwrap_or(&given);
    let (whole, fraction) = match unsigned.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (unsigned, None),
    };
    let digits = |part: &str| {
        (1..=MAX_NUMBER_DIGITS).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit())
    };
    (digits(whole) && fraction.is_none_or(digits)).then_some(given)
}

/// A WhatsApp `location` object as stored (see [`LOCATION_MARKER`]): the coordinates only when
/// both read as numbers within their ranges; no address is built from them here.
pub(crate) fn location_body(l: &Value) -> String {
    let mut lines = vec![titled(LOCATION_MARKER, text(l, "name"))];
    if let Some(address) = text(l, "address").map(|a| one_line(a, MAX_SENDER_NAME)) {
        lines.push(address);
    }
    let within = |v: &Option<String>, max: f64| {
        v.as_deref()
            .and_then(|v| v.parse::<f64>().ok())
            .is_some_and(|v| v.abs() <= max)
    };
    let (lat, lng) = (
        number_as_given(&l["latitude"]),
        number_as_given(&l["longitude"]),
    );
    if within(&lat, 90.0)
        && within(&lng, 180.0)
        && let (Some(lat), Some(lng)) = (lat, lng)
    {
        lines.push(format!("{lat}, {lng}"));
    }
    lines.retain(|l| !l.is_empty());
    lines.join("\n")
}

/// A contact card's name: its `formatted_name`, else its first and last names.
pub(super) fn contact_name(c: &Value) -> Option<String> {
    let name = &c["name"];
    let full = text(name, "formatted_name")
        .map(str::to_owned)
        .or_else(|| {
            let parts: Vec<&str> = ["first_name", "last_name"]
                .iter()
                .filter_map(|k| text(name, k))
                .collect();
            (!parts.is_empty()).then(|| parts.join(" "))
        })?;
    Some(one_line(&full, MAX_SENDER_NAME)).filter(|n| !n.is_empty())
}

/// WhatsApp `contacts` cards as stored (see [`CONTACT_MARKER`]): each card's line names it, then
/// its numbers (`phone`, else `wa_id`) and its emails, at most [`MAX_CONTACT_FIELDS`] of each; past
/// [`MAX_CONTACTS`] cards, how many more there are.
pub(crate) fn contacts_body(cards: &[Value]) -> String {
    let mut lines = vec![titled(
        CONTACT_MARKER,
        cards.first().and_then(contact_name).as_deref(),
    )];
    for card in cards.iter().take(MAX_CONTACTS) {
        let mut fields: Vec<String> = card["phones"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| text(p, "phone").or(text(p, "wa_id")))
            .map(|p| one_line(p, 40))
            .take(MAX_CONTACT_FIELDS)
            .collect();
        fields.extend(
            card["emails"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|e| text(e, "email"))
                .map(|e| one_line(e, MAX_SENDER_NAME))
                .take(MAX_CONTACT_FIELDS),
        );
        fields.retain(|f| !f.is_empty());
        let line = match (contact_name(card), fields.is_empty()) {
            (Some(name), true) => name,
            (Some(name), false) => format!("{name}: {}", fields.join(", ")),
            (None, false) => fields.join(", "),
            (None, true) => continue,
        };
        lines.push(line);
    }
    if cards.len() > MAX_CONTACTS {
        lines.push(format!("+{} more", cards.len() - MAX_CONTACTS));
    }
    lines.join("\n")
}

/// A WhatsApp `order` as stored (see [`ORDER_MARKER`]): the customer's text, then each item as
/// `<quantity> x <product id> <price> <currency>`, past [`MAX_ORDER_ITEMS`] how many more.
pub(super) fn order_body(o: &Value) -> String {
    let note = text(o, "text")
        .map(|t| one_line(t, MAX_ORDER_TEXT))
        .unwrap_or_default();
    let all = o["product_items"].as_array().map_or(&[][..], Vec::as_slice);
    let mut items: Vec<String> = all
        .iter()
        .take(MAX_ORDER_ITEMS)
        .filter_map(|item| {
            let id = one_line(text(item, "product_retailer_id")?, 100);
            let quantity = number_as_given(&item["quantity"]).unwrap_or_else(|| "1".into());
            let mut line = format!("{quantity} x {id}");
            if let Some(price) = number_as_given(&item["item_price"]) {
                line.push(' ');
                line.push_str(&price);
                if let Some(currency) = text(item, "currency").map(|c| one_line(c, 8)) {
                    line.push(' ');
                    line.push_str(&currency);
                }
            }
            Some(line)
        })
        .collect();
    if all.len() > MAX_ORDER_ITEMS {
        items.push(format!("+{} more", all.len() - MAX_ORDER_ITEMS));
    }
    match (note.is_empty(), items.is_empty()) {
        (true, true) => ORDER_MARKER.to_owned(),
        (false, true) => format!("{ORDER_MARKER}\n{note}"),
        _ => format!("{ORDER_MARKER}\n{note}\n{}", items.join("\n")),
    }
}

/// The longest text of an order kept, in characters.
pub(super) const MAX_ORDER_TEXT: usize = 1_000;

/// Whether a form field named `key` may hold a secret a form passes around (a Flow's
/// `flow_token`, any other token, a password): never stored.
pub(super) fn secret_field(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    ["token", "secret", "password", "passwd"]
        .iter()
        .any(|word| key.contains(word))
}

/// A WhatsApp form's answers (`interactive.nfm_reply`) as stored (see [`FORM_REPLY_MARKER`]): its
/// `body`, then each answer of `response_json` when it parses as a flat object, `field: answer`,
/// by field name: a text, a number or a yes/no; a nested value, an empty one and a secret's field
/// ([`secret_field`]) are left out; at most [`MAX_FORM_ANSWERS`].
pub(super) fn form_reply_body(reply: &Value) -> String {
    let label = text(reply, "body")
        .map(|b| one_line(b, MAX_SENDER_NAME))
        .unwrap_or_default();
    let parsed: Option<serde_json::Map<String, Value>> = reply["response_json"]
        .as_str()
        .and_then(|raw| serde_json::from_str(raw).ok());
    let answers: Vec<String> = parsed
        .into_iter()
        .flatten()
        .filter(|(key, _)| !secret_field(key))
        .filter_map(|(key, value)| {
            let value = match value {
                Value::String(s) => one_line(&s, MAX_SENDER_NAME),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => return None,
            };
            let key = one_line(&key, MAX_FORM_KEY);
            (!key.is_empty() && !value.is_empty()).then(|| format!("{key}: {value}"))
        })
        .take(MAX_FORM_ANSWERS)
        .collect();
    match (label.is_empty(), answers.is_empty()) {
        (true, true) => FORM_REPLY_MARKER.to_owned(),
        (false, true) => format!("{FORM_REPLY_MARKER}\n{label}"),
        _ => format!("{FORM_REPLY_MARKER}\n{label}\n{}", answers.join("\n")),
    }
}

/// The emoji of a WhatsApp `reaction`, cleaned; `None` when it has none (the reaction was taken
/// back).
pub(super) fn reaction_emoji(m: &Value) -> Option<String> {
    text(&m["reaction"], "emoji")
        .map(|e| one_line(e, MAX_EMOJI))
        .filter(|e| !e.is_empty())
}

/// Whether WhatsApp message object `m` is a reaction taken back: a `reaction` with no emoji. It
/// stores nothing.
pub(crate) fn reaction_removed(m: &Value) -> bool {
    m["type"] == "reaction" && reaction_emoji(m).is_none()
}

/// `marker`, then `text` (trimmed) on the next line when there is any.
pub(crate) fn with_text(marker: &str, text: Option<&str>) -> String {
    match text.map(str::trim).filter(|t| !t.is_empty()) {
        Some(text) => format!("{marker}\n{text}"),
        None => marker.to_owned(),
    }
}

/// `[prefix: title]` with `title` cleaned to one line ([`clean_name`]), or `[prefix]` without
/// one.
pub(crate) fn titled(prefix: &str, title: Option<&str>) -> String {
    match title.map(clean_name).filter(|t| !t.is_empty()) {
        Some(title) => format!("{prefix}: {title}]"),
        None => format!("{prefix}]"),
    }
}

/// The WhatsApp message types that are no content of their own and store no message: a
/// notice that the customer's number or id changed (`system`), what the WhatsApp Business app
/// says of an earlier message (`revoke`, `edit`: `app_echo` applies them to it), and a shared
/// history's place for a file sent after it (`media_placeholder`: the file's own webhook fills
/// it in, `history_media`).
pub(super) const NOT_CONTENT: [&str; 4] = ["system", "revoke", "edit", "media_placeholder"];

/// The text a WhatsApp message object `m` of a person (a customer's `message`, the business
/// app's `echo`, a shared history's message, an edit's new content) is stored with: a text's
/// body, a button's or a list item's title; for a file its marker ([`IMAGE_MARKER`],
/// [`DOCUMENT_MARKER`], [`AUDIO_MARKER`], [`VIDEO_MARKER`], [`STICKER_MARKER`]) and its caption; a
/// place ([`LOCATION_MARKER`]), contact cards ([`CONTACT_MARKER`]), a reaction
/// ([`REACTION_MARKER`]), an order ([`ORDER_MARKER`]) or a form's answers
/// ([`FORM_REPLY_MARKER`]) as their markers describe; [`UNSUPPORTED_MARKER`] for a message the
/// provider does not support and any other type. `None` for a message with no type, a reaction
/// taken back, and the types that are no content ([`NOT_CONTENT`]). Every text taken from the
/// payload is one line, without control characters, of a bounded length.
pub(super) fn whatsapp_body(m: &Value) -> Option<String> {
    let plain = m["text"]["body"]
        .as_str()
        .or(m["button"]["text"].as_str())
        .or(m["interactive"]["button_reply"]["title"].as_str())
        .or(m["interactive"]["list_reply"]["title"].as_str());
    if let Some(plain) = plain {
        return Some(plain.to_owned());
    }
    let kind = m["type"].as_str()?;
    if NOT_CONTENT.contains(&kind) {
        return None;
    }
    let marker = match kind {
        "image" => IMAGE_MARKER.to_owned(),
        "video" => VIDEO_MARKER.to_owned(),
        "audio" => AUDIO_MARKER.to_owned(),
        "sticker" => STICKER_MARKER.to_owned(),
        "document" => titled(DOCUMENT_MARKER, text(&m["document"], "filename")),
        "location" => return Some(location_body(&m["location"])),
        "contacts" => {
            let cards = m["contacts"].as_array().map_or(&[][..], Vec::as_slice);
            return Some(contacts_body(cards));
        }
        "reaction" => return reaction_emoji(m).map(|e| format!("{REACTION_MARKER}: {e}]")),
        "order" => return Some(order_body(&m["order"])),
        "interactive" if m["interactive"]["nfm_reply"].is_object() => {
            return Some(form_reply_body(&m["interactive"]["nfm_reply"]));
        }
        _ => return Some(UNSUPPORTED_MARKER.to_owned()),
    };
    Some(with_text(&marker, text(&m[kind], "caption")))
}

/// The marker of an Instagram or Messenger attachment `a` (see the markers above): a photo, a
/// sticker (typed `sticker`, or an image with a `sticker_id`), a video, an audio, a file, a shared
/// post or reel with its title, a story mention, a shared story (`ig_story`), a link with its
/// title; anything else (a template, a view-once message, a link without a title, a type not
/// known) is unsupported.
pub(super) fn attachment_marker(a: &Value) -> String {
    let title = text(a, "title").or(text(&a["payload"], "title"));
    match a["type"].as_str().unwrap_or_default() {
        "image" if !a["payload"]["sticker_id"].is_null() => STICKER_MARKER.to_owned(),
        "image" => IMAGE_MARKER.to_owned(),
        "sticker" => STICKER_MARKER.to_owned(),
        "video" => VIDEO_MARKER.to_owned(),
        "audio" => AUDIO_MARKER.to_owned(),
        "file" => format!("{DOCUMENT_MARKER}]"),
        "share" | "ig_post" => titled(SHARED_POST_MARKER, title),
        "reel" | "ig_reel" => titled(REEL_MARKER, title),
        "story_mention" => STORY_MENTION_MARKER.to_owned(),
        "ig_story" => SHARED_STORY_MARKER.to_owned(),
        "fallback" if title.is_some() => titled(LINK_MARKER, title),
        _ => UNSUPPORTED_MARKER.to_owned(),
    }
}

/// The hosts a shared post's or reel's page address may be on to be kept ([`page_link`]).
pub(crate) const PAGE_LINK_HOSTS: [&str; 5] = [
    "instagram.com",
    "www.instagram.com",
    "facebook.com",
    "www.facebook.com",
    "fb.watch",
];
/// The longest page address kept, in bytes.
pub(crate) const MAX_PAGE_LINK: usize = 200;

/// The page `address` names, as a message keeps it on the line after a shared post's or reel's
/// marker: `https://` on one of [`PAGE_LINK_HOSTS`] (no user, password or port), its path of
/// letters, digits and `-._~/%` only, without its query or fragment, at most [`MAX_PAGE_LINK`]
/// bytes; `None` for any other address, which is never kept.
pub(crate) fn page_link(address: &str) -> Option<String> {
    let rest = address.trim().strip_prefix("https://")?;
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    let rest = &rest[..end];
    let (host, path) = match rest.find('/') {
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, ""),
    };
    let host = host.to_ascii_lowercase();
    if !PAGE_LINK_HOSTS.contains(&host.as_str())
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~/%".contains(&b))
    {
        return None;
    }
    let link = format!("https://{host}{path}");
    (link.len() <= MAX_PAGE_LINK).then_some(link)
}

/// The page a shared post or reel attachment `a` (`share`, `ig_post`, `reel`, `ig_reel`) links
/// to ([`page_link`] of its `payload.url`); `None` for another attachment, and for one whose
/// address is not a page (a media host's: then it is a file).
pub(super) fn shared_link(a: &Value) -> Option<String> {
    matches!(
        a["type"].as_str(),
        Some("share" | "ig_post" | "reel" | "ig_reel")
    )
    .then(|| page_link(a["payload"]["url"].as_str()?))
    .flatten()
}

/// The text an Instagram or Messenger item `m` (an event's `messaging`: a customer's message, a
/// postback, or the echo of what the business sent) is stored with: its text (or a postback's
/// title), after a marker when it carries more: its first attachment's ([`attachment_marker`]),
/// else [`STORY_REPLY_MARKER`] for a reply to the business's story, else [`UNSUPPORTED_MARKER`]
/// for a message the provider says it does not support. `None` for an item with neither.
pub(super) fn direct_body(m: &Value) -> Option<String> {
    let message = &m["message"];
    let plain = text(message, "text").or(text(&m["postback"], "title"));
    let marker = match message["attachments"]
        .as_array()
        .and_then(|all| all.first())
    {
        // A shared post or reel keeps the page it links to on the line after its marker, when
        // its address is one ([`page_link`]).
        Some(first) => Some(match shared_link(first) {
            Some(link) => format!("{}\n{link}", attachment_marker(first)),
            None => attachment_marker(first),
        }),
        None if message["reply_to"]["story"].is_object() => Some(STORY_REPLY_MARKER.to_owned()),
        None if message["is_unsupported"] == true => Some(UNSUPPORTED_MARKER.to_owned()),
        None => None,
    };
    match marker {
        Some(marker) => Some(with_text(&marker, plain)),
        None => plain.map(str::to_owned),
    }
}

/// Whether a Meta message's stored event `payload` was masked: because its sender was erased
/// (marked so when it arrived after the erasure, `erased_identity`, `erasure::scrub_inbound`; or
/// masked by the person's erasure itself, `ErasureRepo::scrub` writing the person's id into it,
/// which no Meta webhook payload carries), or because its message was deleted after it was
/// stored (`unsent`, `InboundEventRepo::mask_unsent`). Nothing is read from such an event any
/// more.
pub(crate) fn masked_by_erasure(payload: &Value) -> bool {
    payload["erased_identity"] == true
        || payload.get("person_id").is_some()
        || payload["unsent"] == true
}

/// The text a chat message's stored event `payload` reads as, whatever its channel: an
/// Instagram or Messenger item's ([`direct_body`]), a WhatsApp message's or the business app's
/// echo's ([`whatsapp_body`]), a TikTok direct message's (`super::super::tiktok::body`), a Telegram
/// message's (`super::super::telegram::body`). `None` once its sender was erased ([`masked_by_erasure`]),
/// or for an event with no text: never an empty text.
pub(crate) fn event_body(payload: &Value) -> Option<String> {
    if masked_by_erasure(payload) {
        return None;
    }
    let body = if super::super::tiktok::is_dm(payload) {
        super::super::tiktok::body(payload)
    } else if super::super::telegram::is_message(payload) {
        super::super::telegram::body(payload)
    } else if payload.get("messaging").is_some() {
        direct_body(&payload["messaging"])
    } else if payload.get("echo").is_some() {
        whatsapp_body(&payload["echo"])
    } else {
        whatsapp_body(&payload["message"])
    };
    body.filter(|b| !b.trim().is_empty())
}

/// Every marker a stored body's first line may be (see the markers above): exactly one of the
/// plain ones, or a prefix and its `: title]`.
pub(super) const MARKERS: [&str; 19] = [
    IMAGE_MARKER,
    EMAIL_TOO_LARGE_MARKER,
    AUDIO_MARKER,
    VIDEO_MARKER,
    STICKER_MARKER,
    STORY_MENTION_MARKER,
    STORY_REPLY_MARKER,
    SHARED_STORY_MARKER,
    UNSUPPORTED_MARKER,
    ORDER_MARKER,
    FORM_REPLY_MARKER,
    DELETED_MARKER,
    DOCUMENT_MARKER,
    SHARED_POST_MARKER,
    REEL_MARKER,
    LINK_MARKER,
    LOCATION_MARKER,
    CONTACT_MARKER,
    REACTION_MARKER,
];

/// The titled marker of [`MARKERS`] (`[document`, `[location`, …) the line `first` starts as,
/// whether or not the line ends as one: for a line cut short inside the marker's title.
pub(crate) fn titled_marker_start(first: &str) -> Option<&'static str> {
    MARKERS.into_iter().find(|marker| {
        !marker.ends_with(']')
            && first
                .strip_prefix(marker)
                .is_some_and(|tail| tail.starts_with(": "))
    })
}

/// The marker of [`MARKERS`] the line `first` is, if it is one.
pub(crate) fn marker_of(first: &str) -> Option<&'static str> {
    MARKERS.into_iter().find(|marker| {
        first.strip_prefix(marker).is_some_and(|tail| {
            if marker.ends_with(']') {
                tail.is_empty()
            } else {
                tail == "]" || (tail.starts_with(": ") && tail.ends_with(']'))
            }
        })
    })
}

/// What a person wrote in a stored message `body`, when its first line is one of the [`MARKERS`]:
/// a file's caption, the text with a story reply or a shared post or link (whose titles and names,
/// and a shared post's or reel's page address, are no one's words here); an order's own text (its second line), never its items; a form's
/// answers (from its third line), never the form's label; nothing at all of a place, contact
/// cards, a reaction or a deleted message, which carry no words of the person's own. Any other
/// body is all theirs. What the server reads a person's words for (a price stated, a discount
/// asked, an order's details) reads this, never the marker.
pub(crate) fn written_text(body: &str) -> &str {
    let (first, rest) = body.split_once('\n').unwrap_or((body, ""));
    match marker_of(first) {
        // A shared post's or reel's page address is no one's words (a TikTok post's too).
        Some(SHARED_POST_MARKER | REEL_MARKER) => {
            let (second, after) = rest.split_once('\n').unwrap_or((rest, ""));
            if page_link(second).as_deref() == Some(second)
                || super::super::tiktok::post_link(second).as_deref() == Some(second)
            {
                after
            } else {
                rest
            }
        }
        None => body,
        Some(ORDER_MARKER) => rest.split_once('\n').map_or(rest, |(note, _)| note),
        Some(FORM_REPLY_MARKER) => rest.split_once('\n').map_or("", |(_, answers)| answers),
        Some(LOCATION_MARKER | CONTACT_MARKER | REACTION_MARKER | DELETED_MARKER) => "",
        Some(_) => rest,
    }
}
