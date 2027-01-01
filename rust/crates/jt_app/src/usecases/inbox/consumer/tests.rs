use super::*;

/// A shared post's or reel's page is kept only on Instagram's and Facebook's own hosts, over
/// HTTPS, without its query, one line of plain path characters, bounded; and it is no one's
/// words.
#[test]
fn a_page_link_is_kept_only_in_its_allowed_shape_and_is_no_ones_words() {
    assert_eq!(
        page_link(" https://WWW.instagram.com/reel/DInvented01/?igsh=x#y ").as_deref(),
        Some("https://www.instagram.com/reel/DInvented01/")
    );
    assert_eq!(
        page_link("https://fb.watch/abc-1/").as_deref(),
        Some("https://fb.watch/abc-1/")
    );
    for no in [
        "http://www.instagram.com/reel/x/",
        "https://instagram.com.evil.example/reel/x/",
        "https://user@instagram.com/reel/x/",
        "https://instagram.com:8443/reel/x/",
        "https://www.instagram.com/reel/x\"onmouseover=\"a/",
        "https://www.instagram.com/reel/x y/",
        "javascript:alert(1)",
        "https://lookaside.fbsbx.com/ig_messaging_cdn/",
    ] {
        assert_eq!(page_link(no), None, "{no}");
    }
    let long = format!("https://www.instagram.com/{}", "a".repeat(MAX_PAGE_LINK));
    assert_eq!(page_link(&long), None);
    assert_eq!(
        written_text("[reel: X]\nhttps://www.instagram.com/reel/D1/\n450 TL olur mu"),
        "450 TL olur mu"
    );
    assert_eq!(
        written_text("[shared post]\nhttps://www.instagram.com/p/D1/"),
        ""
    );
    assert_eq!(written_text("[reel: X]\nBunun gibi"), "Bunun gibi");
}

fn wa(kind: &str, value: Value) -> Value {
    let mut m = json!({"from": "905551111111", "id": "wamid.X", "type": kind});
    m[kind] = value;
    m
}

#[test]
fn a_place_reads_as_its_name_address_and_coordinates_as_given() {
    let full = wa(
        "location",
        json!({"latitude": 41.0082, "longitude": 28.9784, "name": "Atölye\nÖrnek",
               "address": "Örnek Sk. 1,\r\nKadıköy", "url": "https://example.invalid/x"}),
    );
    assert_eq!(
        whatsapp_body(&full).unwrap(),
        "[location: AtölyeÖrnek]\nÖrnek Sk. 1,  Kadıköy\n41.0082, 28.9784"
    );
    // No name, coordinates as strings; no address is built and no link is kept.
    let bare = wa("location", json!({"latitude": "-33.5", "longitude": "151"}));
    assert_eq!(whatsapp_body(&bare).unwrap(), "[location]\n-33.5, 151");
    // Coordinates out of range or not numbers are left out.
    for (lat, lng) in [
        (json!(91), json!(10)),
        (json!(10), json!(-181)),
        (json!("1e3"), json!(1)),
        (json!("NaN"), json!(1)),
        (json!(null), json!(1)),
    ] {
        let m = wa("location", json!({"latitude": lat, "longitude": lng}));
        assert_eq!(whatsapp_body(&m).unwrap(), "[location]");
    }
    assert_eq!(written_text(&whatsapp_body(&full).unwrap()), "");
}

#[test]
fn a_number_from_a_payload_is_a_short_plain_decimal_or_nothing() {
    for (given, kept) in [
        (json!(41.0082), Some("41.0082")),
        (json!(-33), Some("-33")),
        (json!("  28.9784 "), Some("28.9784")),
        (json!("+1.5"), Some("+1.5")),
        (
            json!("999999999999999.999999999999999"),
            Some("999999999999999.999999999999999"),
        ),
    ] {
        assert_eq!(number_as_given(&given).as_deref(), kept, "{given}");
    }
    for dropped in [
        json!("1".repeat(16)),
        json!(format!("1.{}", "5".repeat(16))),
        json!("9".repeat(10_000)),
        json!("1e3"),
        json!(1e300),
        json!("1.2.3"),
        json!("--1"),
        json!("."),
        json!("1."),
        json!(".5"),
        json!("NaN"),
        json!("0x10"),
        json!(""),
        json!(true),
        json!(null),
    ] {
        assert_eq!(number_as_given(&dropped), None, "{dropped}");
    }
    // An order's item with a number out of shape keeps its line without it.
    let order = json!({"type": "order", "order": {"product_items": [
        {"product_retailer_id": "A", "quantity": "9".repeat(500), "item_price": "1".repeat(500), "currency": "TRY"}
    ]}});
    assert_eq!(whatsapp_body(&order).unwrap(), "[order]\n\n1 x A");
}

#[test]
fn contact_cards_read_as_one_line_each_and_are_cut_with_a_count() {
    let card = |name: &str, phone: &str| json!({"name": {"formatted_name": name}, "phones": [{"phone": phone, "wa_id": "905552223344", "type": "CELL"}]});
    let one = wa(
        "contacts",
        json!([{
            "name": {"first_name": "Mehmet", "last_name": "Örnek"},
            "phones": [{"phone": "+90 555 222 33 44"}, {"wa_id": "905553334455"}],
            "emails": [{"email": "mehmet@example.invalid"}],
            "org": {"company": "Örnek Ltd"}
        }]),
    );
    assert_eq!(
        whatsapp_body(&one).unwrap(),
        "[contact: Mehmet Örnek]\nMehmet Örnek: +90 555 222 33 44, 905553334455, mehmet@example.invalid"
    );
    let many: Vec<Value> = (0..8)
        .map(|i| card(&format!("Kişi {i}"), &format!("+90 555 000 00 0{i}")))
        .collect();
    let body = whatsapp_body(&wa("contacts", Value::Array(many))).unwrap();
    let lines: Vec<&str> = body.lines().collect();
    assert_eq!(lines[0], "[contact: Kişi 0]");
    assert_eq!(lines.len(), 1 + MAX_CONTACTS + 1);
    assert_eq!(*lines.last().unwrap(), "+3 more");
    assert_eq!(written_text(&body), "");
    assert_eq!(
        whatsapp_body(&wa("contacts", json!([]))).unwrap(),
        "[contact]"
    );
}

#[test]
fn a_reaction_names_its_emoji_and_one_taken_back_stores_nothing() {
    let like = wa("reaction", json!({"message_id": "wamid.Y", "emoji": "👍"}));
    assert_eq!(whatsapp_body(&like).unwrap(), "[reaction: 👍]");
    assert!(!reaction_removed(&like));
    assert_eq!(written_text("[reaction: 👍]"), "");
    for gone in [
        wa("reaction", json!({"message_id": "wamid.Y", "emoji": ""})),
        wa("reaction", json!({"message_id": "wamid.Y"})),
    ] {
        assert_eq!(whatsapp_body(&gone), None);
        assert!(reaction_removed(&gone));
    }
}

#[test]
fn an_orders_own_text_is_the_customers_words_and_its_items_are_not() {
    let order = wa(
        "order",
        json!({"catalog_id": "1", "text": "Hediye paketi\nolsun",
        "product_items": [
            {"product_retailer_id": "VAZO-01", "quantity": 2, "item_price": 450, "currency": "TRY"},
            {"product_retailer_id": "TABAK-7", "quantity": "1", "item_price": "99.90", "currency": "TRY"}
        ]}),
    );
    let body = whatsapp_body(&order).unwrap();
    assert_eq!(
        body,
        "[order]\nHediye paketi olsun\n2 x VAZO-01 450 TRY\n1 x TABAK-7 99.90 TRY"
    );
    assert_eq!(written_text(&body), "Hediye paketi olsun");
    // Without a text of their own, the second line stays empty: no item is ever their words.
    let silent = wa(
        "order",
        json!({"product_items": [{"product_retailer_id": "VAZO-01", "quantity": 3, "item_price": 1500, "currency": "TRY"}]}),
    );
    let body = whatsapp_body(&silent).unwrap();
    assert_eq!(body, "[order]\n\n3 x VAZO-01 1500 TRY");
    assert_eq!(written_text(&body), "");
    assert_eq!(whatsapp_body(&wa("order", json!({}))).unwrap(), "[order]");
    let note_only = whatsapp_body(&wa("order", json!({"text": "Fiyat?"}))).unwrap();
    assert_eq!(note_only, "[order]\nFiyat?");
    assert_eq!(written_text(&note_only), "Fiyat?");
    let items: Vec<Value> = (0..25)
        .map(|i| json!({"product_retailer_id": format!("P{i}"), "quantity": 1}))
        .collect();
    let long = whatsapp_body(&wa("order", json!({"product_items": items}))).unwrap();
    assert_eq!(long.lines().count(), 2 + MAX_ORDER_ITEMS + 1);
    assert!(long.ends_with("+5 more"));
}

#[test]
fn a_forms_answers_are_flat_bounded_and_never_a_token() {
    let reply = json!({"from": "905551111111", "id": "wamid.X", "type": "interactive",
        "interactive": {"type": "nfm_reply", "nfm_reply": {"name": "flow", "body": "Sent",
            "response_json": "{\"flow_token\":\"SECRET-FLOW\",\"olcu\":\"30 cm\\nyuvarlak\",\"adet\":2,\"hediye\":true,\"secim\":[\"a\"],\"adres\":{\"il\":\"İstanbul\"},\"bos\":\"\",\"access_token\":\"SECRET\"}"}}});
    let body = whatsapp_body(&reply).unwrap();
    assert_eq!(
        body,
        "[form reply]\nSent\nadet: 2\nhediye: true\nolcu: 30 cm yuvarlak"
    );
    assert!(!body.contains("SECRET"));
    assert_eq!(
        written_text(&body),
        "adet: 2\nhediye: true\nolcu: 30 cm yuvarlak"
    );
    // A body that is not JSON, or not an object, gives no answers; a reply without a label
    // keeps its second line empty.
    for raw in ["not json", "[1,2]", "\"x\""] {
        let mut r = reply.clone();
        r["interactive"]["nfm_reply"]["response_json"] = json!(raw);
        assert_eq!(whatsapp_body(&r).unwrap(), "[form reply]\nSent");
        assert_eq!(written_text("[form reply]\nSent"), "");
    }
    let mut r = reply.clone();
    r["interactive"]["nfm_reply"]["body"] = Value::Null;
    r["interactive"]["nfm_reply"]["response_json"] = json!("{\"a\":\"b\"}");
    assert_eq!(whatsapp_body(&r).unwrap(), "[form reply]\n\na: b");
    let answers: serde_json::Map<String, Value> =
        (0..30).map(|i| (format!("k{i:02}"), json!(i))).collect();
    r["interactive"]["nfm_reply"]["response_json"] = json!(Value::Object(answers).to_string());
    let body = whatsapp_body(&r).unwrap();
    assert_eq!(body.lines().count(), 2 + MAX_FORM_ANSWERS);
}

#[test]
fn anything_else_is_unsupported_and_what_is_no_content_stores_no_text() {
    for kind in [
        "unsupported",
        "ephemeral",
        "some_new_type",
        "request_welcome",
    ] {
        assert_eq!(
            whatsapp_body(&json!({"type": kind})).as_deref(),
            Some("[unsupported]"),
            "{kind}"
        );
    }
    let other_interactive =
        json!({"type": "interactive", "interactive": {"type": "call_permission_reply"}});
    assert_eq!(
        whatsapp_body(&other_interactive).as_deref(),
        Some("[unsupported]")
    );
    for kind in NOT_CONTENT {
        assert_eq!(whatsapp_body(&json!({"type": kind})), None, "{kind}");
    }
    assert_eq!(whatsapp_body(&json!({})), None);
    // What was read before reads as it did.
    assert_eq!(
        whatsapp_body(&json!({"type": "text", "text": {"body": "Merhaba"}})).as_deref(),
        Some("Merhaba")
    );
    assert_eq!(
        whatsapp_body(&json!({"type": "button", "button": {"text": "Evet"}})).as_deref(),
        Some("Evet")
    );
}

#[test]
fn written_text_keeps_only_the_persons_words_for_every_marker() {
    for (body, words) in [
        ("Merhaba, 2.500 TL olur mu?", "Merhaba, 2.500 TL olur mu?"),
        ("[image]\n2.500 TL", "2.500 TL"),
        ("[document: fiyat 900 TL.pdf]", ""),
        ("[story reply]\nBu ne kadar?", "Bu ne kadar?"),
        ("[shared story]\nBuna bak", "Buna bak"),
        ("[location: Mağaza 2500]\nCadde 1500\n41.0, 29.0", ""),
        ("[location]", ""),
        ("[contact: Ali]\nAli: +90 555 2500", ""),
        ("[reaction: 👍]", ""),
        ("[deleted]", ""),
        (
            "[order]\n1000 TL'ye olur mu\n2 x A 450 TRY",
            "1000 TL'ye olur mu",
        ),
        ("[order]\n\n2 x A 450 TRY", ""),
        ("[form reply]\nSent\nbutce: 3000", "butce: 3000"),
        ("[form reply]\nSent", ""),
        // A first line that only looks like a marker is the person's own.
        ("[deleted] ama değil", "[deleted] ama değil"),
        ("[order]x\n1", "[order]x\n1"),
        ("[location 1500]\nx", "[location 1500]\nx"),
    ] {
        assert_eq!(written_text(body), words, "{body}");
    }
}

/// A story shared in the chat (`ig_story`), the business's from its Instagram app or a
/// customer's, reads as a shared story with any text after it: never as content that cannot
/// be shown.
#[test]
fn a_story_shared_in_the_chat_is_a_shared_story() {
    let shared = |echo: bool, text: Option<&str>| {
        let mut message = json!({
            "mid": "m",
            "attachments": [
                { "type": "ig_story", "payload": { "url": "https://lookaside.fbsbx.com/s" } }
            ]
        });
        if echo {
            message["is_echo"] = json!(true);
        }
        if let Some(text) = text {
            message["text"] = json!(text);
        }
        json!({ "messaging": { "message": message } })
    };
    assert_eq!(
        event_body(&shared(true, None)).as_deref(),
        Some(SHARED_STORY_MARKER)
    );
    assert_eq!(
        event_body(&shared(false, Some("Buna bak"))).as_deref(),
        Some("[shared story]\nBuna bak")
    );
    assert_eq!(marker_of("[shared story]"), Some(SHARED_STORY_MARKER));
    assert_eq!(marker_of("[shared story]: x"), None);
}

#[test]
fn a_deleted_or_erased_event_reads_as_nothing() {
    let event = json!({"message": {"type": "text", "text": {"body": "Merhaba"}}});
    assert_eq!(event_body(&event).as_deref(), Some("Merhaba"));
    for mark in ["unsent", "erased_identity"] {
        let mut masked = event.clone();
        masked[mark] = json!(true);
        assert_eq!(event_body(&masked), None, "{mark}");
    }
}
