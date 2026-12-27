//! A won sale reported back to Meta (Conversions API for business messaging) against the
//! in-process Graph mock: the account's dataset, then one `Purchase` event naming the customer
//! only by Meta's own ids.

mod support;

use jt_app::ports::connectors::{ConversionReporter, SaleReport};
use jt_connector::{ConnectorError, Credential};
use serde_json::{Value, json};
use support::*;
use time::OffsetDateTime;

const WABA: &str = "2222222222";
const PAGE: &str = "1234567890";
const IG: &str = "17841400000000001";

fn sale(channel: &str, recipient: Option<&str>, click: Option<&str>) -> SaleReport {
    SaleReport {
        event_id: "0190c0de-0000-7000-8000-000000000001".into(),
        event_time: OffsetDateTime::from_unix_timestamp(1_790_000_000).unwrap(),
        channel: channel.into(),
        recipient: recipient.map(str::to_owned),
        click_id: click.map(str::to_owned),
        value_minor: 300_050,
        currency: "try".into(),
    }
}

fn public(kind: &str, account: &str) -> Value {
    json!({ "provider": "meta", "kind_key": kind, "external_id": account })
}

fn wa(waba: Option<&str>) -> Credential {
    Credential::WhatsAppCloud {
        phone_number_id: "5555555555".into(),
        token: "EAAB-wa-test".into(),
        waba_id: waba.map(str::to_owned),
        expires_at: None,
    }
}

fn page() -> Credential {
    Credential::PageToken {
        page_id: PAGE.into(),
        token: "EAAB-page-1234567890".into(),
    }
}

fn kind_of<T>(r: Result<T, ConnectorError>) -> &'static str {
    match r {
        Ok(_) => "ok",
        Err(e) => e.kind(),
    }
}

#[tokio::test]
async fn a_whatsapp_sale_goes_to_the_business_accounts_dataset_with_the_click_id() {
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        &format!("/fb/v19.0/{WABA}/dataset"),
        ok(json!({ "id": "777" })),
    );
    m.on(
        "POST",
        "/fb/v19.0/777/events",
        ok(json!({ "events_received": 1 })),
    );
    r.meta
        .report_sale(
            &wa(Some(WABA)),
            &public("whatsapp_cloud", "5555555555"),
            &sale("whatsapp_cloud", None, Some("CLICK-1")),
        )
        .await
        .unwrap();
    let body = m.request("POST", "/fb/v19.0/777/events").json();
    let e = &body["data"][0];
    assert_eq!(e["event_name"], "Purchase");
    assert_eq!(e["action_source"], "business_messaging");
    assert_eq!(e["messaging_channel"], "whatsapp");
    assert_eq!(e["event_time"], 1_790_000_000);
    assert_eq!(
        e["user_data"],
        json!({ "whatsapp_business_account_id": WABA, "ctwa_clid": "CLICK-1" })
    );
    assert_eq!(
        e["custom_data"],
        json!({ "currency": "TRY", "value": 3000.5 })
    );
    assert_eq!(body["partner_agent"], "jeeta");
}

#[tokio::test]
async fn messenger_and_instagram_name_the_customer_by_their_scoped_id() {
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        &format!("/fb/v19.0/{PAGE}/dataset"),
        ok(json!({ "id": "801" })),
    );
    m.on(
        "POST",
        "/fb/v19.0/801/events",
        ok(json!({ "events_received": 1 })),
    );
    m.on(
        "POST",
        &format!("/fb/v19.0/{IG}/dataset"),
        ok(json!({ "id": "802" })),
    );
    m.on(
        "POST",
        "/fb/v19.0/802/events",
        ok(json!({ "events_received": 1 })),
    );
    r.meta
        .report_sale(
            &page(),
            &public("messenger", PAGE),
            &sale("messenger", Some("PSID-1"), None),
        )
        .await
        .unwrap();
    r.meta
        .report_sale(
            &page(),
            &public("instagram_dm", IG),
            &sale("instagram_dm", Some("IGSID-1"), None),
        )
        .await
        .unwrap();
    let fb = m.request("POST", "/fb/v19.0/801/events").json();
    assert_eq!(fb["data"][0]["messaging_channel"], "messenger");
    assert_eq!(
        fb["data"][0]["user_data"],
        json!({ "page_id": PAGE, "page_scoped_user_id": "PSID-1" })
    );
    let ig = m.request("POST", "/fb/v19.0/802/events").json();
    assert_eq!(ig["data"][0]["messaging_channel"], "instagram");
    assert_eq!(
        ig["data"][0]["user_data"],
        json!({ "instagram_business_account_id": IG, "ig_sid": "IGSID-1" })
    );
}

#[tokio::test]
async fn a_grant_without_the_events_permission_is_a_permission_error() {
    let r = rig().await;
    let m = &r.mock;
    m.on(
        "POST",
        &format!("/fb/v19.0/{WABA}/dataset"),
        ok(json!({ "id": "777" })),
    );
    m.on(
        "POST",
        "/fb/v19.0/777/events",
        status(
            403,
            json!({ "error": { "type": "OAuthException", "code": 200, "message": "m" } }),
        ),
    );
    let got = r
        .meta
        .report_sale(
            &wa(Some(WABA)),
            &public("whatsapp_cloud", "5555555555"),
            &sale("whatsapp_cloud", None, Some("CLICK-1")),
        )
        .await;
    assert_eq!(kind_of(got), "permission");
}

#[tokio::test]
async fn what_cannot_be_reported_is_refused_without_a_call() {
    let r = rig().await;
    let wa_public = public("whatsapp_cloud", "5555555555");
    for (cred, public, s) in [
        // No business account known.
        (
            wa(None),
            wa_public.clone(),
            sale("whatsapp_cloud", None, Some("C")),
        ),
        // No click id.
        (
            wa(Some(WABA)),
            wa_public.clone(),
            sale("whatsapp_cloud", None, None),
        ),
        // No customer id on Messenger.
        (
            page(),
            public("messenger", PAGE),
            sale("messenger", None, None),
        ),
    ] {
        assert_eq!(
            kind_of(r.meta.report_sale(&cred, &public, &s).await),
            "permanent"
        );
    }
    let mut zero = sale("whatsapp_cloud", None, Some("C"));
    zero.value_minor = 0;
    assert_eq!(
        kind_of(r.meta.report_sale(&wa(Some(WABA)), &wa_public, &zero).await),
        "permanent"
    );
    assert!(r.mock.recorded().is_empty());
}

#[tokio::test]
async fn an_instagram_login_account_waits_for_the_page_it_is_linked_to() {
    let r = rig().await;
    let m = &r.mock;
    let own = Credential::OAuth {
        access_token: "IGAA-own-token".into(),
        refresh_token: None,
        expires_at: None,
        scopes: vec!["instagram_business_basic".into()],
    };
    let got = r
        .meta
        .report_sale(
            &own,
            &public("instagram_dm", IG),
            &sale("instagram_dm", Some("IGSID-1"), None),
        )
        .await;
    assert_eq!(kind_of(got), "permission");
    assert!(
        !r.meta
            .page_speaks_for(&own, &public("instagram_dm", IG))
            .await
            .unwrap()
    );
    assert!(m.recorded().is_empty());

    m.on(
        "GET",
        &format!("/fb/v19.0/{PAGE}"),
        ok(json!({ "id": PAGE, "instagram_business_account": { "id": IG } })),
    );
    assert!(
        r.meta
            .page_speaks_for(&page(), &public("instagram_dm", IG))
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn a_page_speaks_for_no_account_but_its_linked_one() {
    let r = rig().await;
    let m = &r.mock;
    for linked in [
        json!({ "id": PAGE, "instagram_business_account": { "id": "17841400000000099" } }),
        json!({ "id": PAGE }),
    ] {
        m.on("GET", &format!("/fb/v19.0/{PAGE}"), ok(linked));
        assert!(
            !r.meta
                .page_speaks_for(&page(), &public("instagram_dm", IG))
                .await
                .unwrap()
        );
    }
}

/// A Unified Login account reports its own sales only when its grant holds the events permission;
/// otherwise the sale waits for the account's Page, as an Instagram Login account's does.
#[tokio::test]
async fn a_unified_login_account_reports_only_with_the_events_permission() {
    let r = rig().await;
    let m = &r.mock;
    let own = |scopes: &[&str]| Credential::InstagramAccount {
        account_id: IG.into(),
        token: "EAAB-unified-test".into(),
        scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
        expires_at: None,
        business_id: None,
    };
    let dm = public("instagram_dm", IG);
    let sold = sale("instagram_dm", Some("IGSID-1"), None);
    let without = own(&["instagram_manage_messages"]);
    let got = r.meta.report_sale(&without, &dm, &sold).await;
    assert_eq!(kind_of(got), "permission");
    assert!(!r.meta.page_speaks_for(&without, &dm).await.unwrap());
    assert!(m.recorded().is_empty());

    m.on(
        "POST",
        &format!("/fb/v19.0/{IG}/dataset"),
        ok(json!({ "id": "802" })),
    );
    m.on(
        "POST",
        "/fb/v19.0/802/events",
        ok(json!({ "events_received": 1 })),
    );
    let with = own(&["instagram_manage_messages", "instagram_manage_events"]);
    r.meta.report_sale(&with, &dm, &sold).await.unwrap();
    let call = m.request("POST", "/fb/v19.0/802/events");
    assert_eq!(call.bearer(), Some("EAAB-unified-test"));
    assert_eq!(
        call.json()["data"][0]["user_data"],
        json!({ "instagram_business_account_id": IG, "ig_sid": "IGSID-1" })
    );
}
