//! WhatsApp message templates against the in-process Graph mock.

mod support;

use jt_app::ports::connectors::{MessagingSender, OutboundTemplate, TemplateDraft};
use jt_connector::{ConnectorError, Credential};
use serde_json::{Value, json};
use support::*;

const TOKEN: &str = "EAAB-wa-test";
const LIST: &str = "/fb/v27.0/4444444444/message_templates";

fn cred(waba: Option<&str>) -> Credential {
    Credential::WhatsAppCloud {
        phone_number_id: "5555555555".into(),
        token: TOKEN.into(),
        waba_id: waba.map(str::to_owned),
        expires_at: None,
    }
}

fn public(kind: &str) -> Value {
    json!({ "provider": "meta", "kind_key": kind, "external_id": "5555555555" })
}

fn pair(name: &str, value: &str) -> (String, String) {
    (name.into(), value.into())
}

#[tokio::test]
async fn the_accounts_templates_are_read_with_what_a_send_needs() {
    let r = rig().await;
    r.mock.on(
        "GET",
        LIST,
        ok(json!({ "data": [
            {
                "id": "1", "name": "order_ready", "language": "tr", "category": "UTILITY",
                "status": "APPROVED", "rejected_reason": "NONE",
                "components": [
                    { "type": "HEADER", "format": "TEXT", "text": "Your order" },
                    { "type": "BODY", "text": "Hello {{name}}, order {{order}} is ready." },
                    { "type": "FOOTER", "text": "Test Kahve" },
                    { "type": "BUTTONS", "buttons": [{ "type": "QUICK_REPLY", "text": "Thanks" }] },
                ],
            },
            {
                "id": "2", "name": "order_ready_photo", "language": "tr", "category": "MARKETING",
                "status": "REJECTED", "rejected_reason": "INVALID_FORMAT",
                "components": [
                    { "type": "HEADER", "format": "IMAGE" },
                    { "type": "BODY", "text": "New arrivals are in." },
                ],
            },
            {
                "id": "3", "name": "track", "language": "en_US", "category": "UTILITY",
                "status": "PENDING",
                "components": [
                    { "type": "BODY", "text": "On its way." },
                    { "type": "BUTTONS", "buttons": [
                        { "type": "URL", "text": "Track", "url": "https://example.com/{{1}}" },
                    ] },
                ],
            },
        ] })),
    );
    let all = r
        .meta
        .templates(&cred(Some("4444444444")), &public("whatsapp_cloud"), None)
        .await
        .unwrap()
        .unwrap();
    let first = &all[0];
    assert_eq!(
        (&*first.name, &*first.category, &*first.status, first.plain),
        ("order_ready", "utility", "approved", true)
    );
    assert_eq!(first.header.as_deref(), Some("Your order"));
    assert_eq!(first.footer.as_deref(), Some("Test Kahve"));
    assert_eq!(first.variables, ["name", "order"]);
    assert_eq!(first.rejected_reason, None);
    // A picture in the header or a variable in a link takes more than the body's variables.
    assert_eq!((all[1].plain, all[2].plain), (false, false));
    assert_eq!(all[1].rejected_reason.as_deref(), Some("invalid_format"));

    // Meta's name filter also answers names that only contain it.
    let one = r
        .meta
        .templates(
            &cred(Some("4444444444")),
            &public("whatsapp_cloud"),
            Some("order_ready"),
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(one.len(), 1);
    let asked = r.mock.requests("GET", LIST);
    assert_eq!(asked[1].param("name"), Some("order_ready"));
    assert_graph_auth(&asked[1], TOKEN);
}

#[tokio::test]
async fn a_template_is_sent_for_approval_and_deleted() {
    let r = rig().await;
    r.mock.on(
        "POST",
        LIST,
        ok(json!({ "id": "77", "status": "PENDING", "category": "UTILITY" })),
    );
    let mut draft = TemplateDraft {
        name: "order_ready".into(),
        language: "tr".into(),
        category: "utility".into(),
        body: "Hello {{name}}, your order is ready.".into(),
        footer: Some("Test Kahve".into()),
        examples: vec![pair("name", "Deniz")],
    };
    let account = cred(Some("4444444444"));
    let wa = public("whatsapp_cloud");
    assert_eq!(
        r.meta.create_template(&account, &wa, &draft).await.unwrap(),
        ("77".into(), "pending".into())
    );
    assert_eq!(
        r.mock.request("POST", LIST).json(),
        json!({
            "name": "order_ready",
            "language": "tr",
            "category": "UTILITY",
            "parameter_format": "NAMED",
            "components": [
                {
                    "type": "BODY",
                    "text": "Hello {{name}}, your order is ready.",
                    "example": { "body_text_named_params": [
                        { "param_name": "name", "example": "Deniz" },
                    ] },
                },
                { "type": "FOOTER", "text": "Test Kahve" },
            ],
        })
    );
    // Numbered variables go as Meta's older form.
    r.mock.clear();
    r.mock.set("POST", LIST, ok(json!({ "id": "78" })));
    draft.body = "Hello {{1}}, order {{2}} is ready.".into();
    draft.examples = vec![pair("1", "Deniz"), pair("2", "A-12")];
    r.meta.create_template(&account, &wa, &draft).await.unwrap();
    let sent = r.mock.request("POST", LIST).json();
    assert_eq!(sent["parameter_format"], "POSITIONAL");
    assert_eq!(
        sent["components"][0]["example"],
        json!({ "body_text": [["Deniz", "A-12"]] })
    );

    r.mock.set("DELETE", LIST, ok(json!({ "success": true })));
    r.meta
        .delete_template(&account, &wa, "77", "order_ready")
        .await
        .unwrap();
    let gone = r.mock.request("DELETE", LIST);
    assert_eq!(
        (gone.param("hsm_id"), gone.param("name")),
        (Some("77"), Some("order_ready"))
    );
}

#[tokio::test]
async fn an_approved_template_goes_to_a_person_with_its_values() {
    let r = rig().await;
    let path = "/fb/v27.0/5555555555/messages";
    r.mock.on(
        "POST",
        path,
        ok(json!({ "messages": [{ "id": "wamid.TEST-T1", "message_status": "accepted" }] })),
    );
    let receipt = r
        .meta
        .send_template(
            &cred(Some("4444444444")),
            &public("whatsapp_cloud"),
            "905551111111",
            &OutboundTemplate {
                name: "order_ready".into(),
                language: "tr".into(),
                values: vec![pair("name", "Deniz")],
            },
        )
        .await
        .unwrap();
    assert_eq!(receipt.provider_id, "wamid.TEST-T1");
    let sent = r.mock.request("POST", path);
    assert_eq!(
        sent.json(),
        json!({
            "messaging_product": "whatsapp",
            "recipient_type": "individual",
            "to": "905551111111",
            "type": "template",
            "template": {
                "name": "order_ready",
                "language": { "code": "tr" },
                "components": [{ "type": "body", "parameters": [
                    { "type": "text", "parameter_name": "name", "text": "Deniz" },
                ] }],
            },
        })
    );
    assert_graph_auth(&sent, TOKEN);
    // Meta may have taken a send it answered with its own fault: unknown, never failed.
    r.mock.set("POST", path, status(502, json!({})));
    let lost = r
        .meta
        .send_template(
            &cred(Some("4444444444")),
            &public("whatsapp_cloud"),
            "905551111111",
            &OutboundTemplate {
                name: "order_ready".into(),
                language: "tr".into(),
                values: Vec::new(),
            },
        )
        .await;
    assert!(
        matches!(lost, Err(ConnectorError::Unknown { .. })),
        "{lost:?}"
    );
}

#[tokio::test]
async fn only_a_whatsapp_number_whose_account_is_known_has_templates() {
    let r = rig().await;
    let other = r
        .meta
        .templates(&cred(Some("4444444444")), &public("instagram_dm"), None)
        .await;
    assert_eq!(other.unwrap(), None);
    let unknown = r
        .meta
        .templates(&cred(None), &public("whatsapp_cloud"), None)
        .await
        .unwrap_err();
    assert!(
        matches!(&unknown, ConnectorError::Permanent { .. })
            && unknown.to_string().contains("signing in with Meta"),
        "{unknown:?}"
    );
    assert!(r.mock.recorded().is_empty());
}

#[tokio::test]
async fn metas_refusal_of_a_template_keeps_its_words() {
    let r = rig().await;
    r.mock.on(
        "POST",
        LIST,
        status(
            400,
            json!({ "error": {
                "code": 100,
                "type": "OAuthException",
                "message": "Invalid parameter",
                "error_subcode": 2_388_024,
                "error_user_msg": "There is already content in this language, try another.",
            } }),
        ),
    );
    let refused = r
        .meta
        .create_template(
            &cred(Some("4444444444")),
            &public("whatsapp_cloud"),
            &TemplateDraft {
                name: "order_ready".into(),
                language: "tr".into(),
                category: "utility".into(),
                body: "Your order is ready.".into(),
                footer: None,
                examples: Vec::new(),
            },
        )
        .await
        .unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("already content in this language, try"),
        "{refused}"
    );
}
