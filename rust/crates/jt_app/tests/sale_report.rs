//! Won sales reported back to the ad platform (`jt_app::usecases::ads::conversions`): once per
//! sale whose customer wrote from an ad, never for one that did not, held (not lost) while the
//! connection lacks the permission, and never resent once the platform may have taken it.
mod support;
use jt_app::{
    ports::{
        UnitOfWork,
        flow::{FlowRecordRow, ReceiptOutcome},
        inbox::TouchRow,
    },
    usecases::{ads::conversions, flow, inbox::people},
};
use jt_capability::{Capability, CapabilityId, NewCapability, StoredStatus};
use jt_connector::{ConnectorError, Credential, Provider};
use jt_inbox::{
    ConvState, Conversation, ConversationId, Executor, Identity, IdentityChannel, IdentityId,
    JourneyId,
};
use jt_testkit::fakes::{ConnectorCall, ScriptedConnector, ScriptedRegistry};
use serde_json::json;
use std::sync::Arc;
use support::*;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

struct Setup {
    w: World,
    cap: CapabilityId,
    journey: JourneyId,
    meta: Arc<ScriptedConnector>,
}

async fn setup() -> Setup {
    let mut w = world().await;
    jt_testkit::flows::activate_workspace(&w.deps, w.ws).await;
    w.install_module("ads").await;
    let meta = Arc::new(ScriptedConnector::new(Provider::Meta));
    w.deps.connectors = Arc::new(ScriptedRegistry::new().with_connector(meta.clone()));
    let mut cap = Capability::new(
        CapabilityId::new_v7(),
        w.ws,
        NewCapability {
            kind_key: "whatsapp_cloud".into(),
            name: "WhatsApp".into(),
            ..Default::default()
        },
        w.owner_ctx.now,
    )
    .unwrap();
    cap.status = StoredStatus::Verified;
    cap.external_id = Some("1111111111".into());
    let cred = Credential::WhatsAppCloud {
        phone_number_id: "1111111111".into(),
        token: "secret-wa-token".into(),
        waba_id: Some("2222222222".into()),
        expires_at: None,
    };
    let sealed = w
        .deps
        .seal
        .seal(w.ws, &serde_json::to_vec(&cred).unwrap())
        .unwrap();
    let cap_id = cap.id;
    let p = people::create(
        &w.deps,
        &w.owner_ctx,
        serde_json::from_value(json!({"display_name":"Ada","identities":[{"channel":"phone","value":"05321234567"}],"source":"form"})).unwrap(),
    )
    .await
    .unwrap();
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.capabilities().insert(cap, Some(sealed)).await.unwrap();
    let journey = r
        .journeys()
        .open_for(p.person.id)
        .await
        .unwrap()
        .unwrap()
        .id;
    r.commit().await.unwrap();
    Setup {
        w,
        cap: cap_id,
        journey,
        meta,
    }
}

impl Setup {
    async fn touch(&self, kind: &str, click: Option<&str>) {
        let mut r = self.w.uow.tenant(self.w.ws).await.unwrap();
        r.touches()
            .insert_if_new(&TouchRow {
                id: Uuid::new_v4(),
                workspace_id: self.w.ws,
                journey_id: self.journey,
                conversation_id: None,
                capability_id: Some(self.cap),
                channel: "whatsapp".into(),
                kind: kind.into(),
                ad_id: Some("3333333333".into()),
                post_id: None,
                source_url: None,
                headline: Some("Figür reklamı".into()),
                click_id: click.map(str::to_owned),
                reference: None,
                event_key: "wamid.1".into(),
                at: self.w.owner_ctx.now,
            })
            .await
            .unwrap();
        r.commit().await.unwrap();
    }

    async fn sale(&self, at: OffsetDateTime) -> Uuid {
        let id = Uuid::new_v4();
        let mut r = self.w.uow.tenant(self.w.ws).await.unwrap();
        r.flow()
            .insert_record(&FlowRecordRow {
                id,
                kind: flow::kind::SALE.into(),
                producer: "inbox".into(),
                title: "Figür · 3000.00 TRY".into(),
                summary: String::new(),
                link: Some("/inbox".into()),
                data: json!({"product":"Figür","amount_minor":300000,"currency":"TRY","journey_id":self.journey}),
                inputs: vec![],
                request_key: format!("journey:{}:won:{id}", self.journey),
                created_by: self.w.owner_ctx.actor.clone(),
                created_at: at,
            })
            .await
            .unwrap();
        r.commit().await.unwrap();
        id
    }

    async fn run(&self) -> conversions::RunOut {
        conversions::run_workspace(&self.w.deps, self.w.ws, self.w.owner_ctx.now)
            .await
            .unwrap()
    }

    async fn mark(&self, id: Uuid) -> Option<(ReceiptOutcome, String)> {
        let mut r = self.w.uow.tenant(self.w.ws).await.unwrap();
        r.flow()
            .receipts(id)
            .await
            .unwrap()
            .into_iter()
            .find(|m| m.consumer == "ads")
            .map(|m| (m.outcome, m.note))
    }

    fn reports(&self) -> Vec<ConnectorCall> {
        self.meta
            .calls()
            .into_iter()
            .filter(|c| matches!(c, ConnectorCall::ReportSale { .. }))
            .collect()
    }
}

#[tokio::test]
async fn a_sale_from_an_ad_is_reported_once_with_its_click_id() {
    let s = setup().await;
    s.touch("ad", Some("CLICK-1")).await;
    let id = s.sale(s.w.owner_ctx.now).await;
    s.meta.push_report_sale(Ok(()));
    let out = s.run().await;
    assert_eq!(
        (out.sent, out.reported, out.skipped, out.held),
        (1, 1, 0, 0)
    );
    let calls = s.reports();
    let [ConnectorCall::ReportSale { public, sale, .. }] = calls.as_slice() else {
        panic!("one report: {calls:?}")
    };
    assert_eq!(public["kind_key"], "whatsapp_cloud");
    assert_eq!(sale.click_id.as_deref(), Some("CLICK-1"));
    assert_eq!(sale.recipient, None);
    assert_eq!((sale.value_minor, sale.currency.as_str()), (300000, "TRY"));
    assert_eq!(sale.event_id, id.to_string());
    assert_eq!(
        s.mark(id).await,
        Some((ReceiptOutcome::Used, "reported".into()))
    );
    assert_eq!(s.w.entries("ads.sale.reported").len(), 1);
    // Settled: never sent again.
    let again = s.run().await;
    assert_eq!(again.sent, 0);
    assert_eq!(s.reports().len(), 1);
}

#[tokio::test]
async fn a_missing_permission_holds_the_sale_until_it_is_granted() {
    let s = setup().await;
    s.touch("ad", Some("CLICK-1")).await;
    let id = s.sale(s.w.owner_ctx.now).await;
    s.meta.push_report_sale(Err(ConnectorError::permission(
        "no whatsapp_business_manage_events",
    )));
    let out = s.run().await;
    assert_eq!((out.sent, out.held), (1, 1));
    assert_eq!(s.mark(id).await, None, "held, not settled");
    s.meta.push_report_sale(Ok(()));
    let out = s.run().await;
    assert_eq!(out.reported, 1);
    assert_eq!(s.mark(id).await.unwrap().0, ReceiptOutcome::Used);
}

#[tokio::test]
async fn an_answer_that_may_have_been_taken_is_never_sent_again() {
    let s = setup().await;
    s.touch("ad", Some("CLICK-1")).await;
    let id = s.sale(s.w.owner_ctx.now).await;
    s.meta
        .push_report_sale(Err(ConnectorError::unknown("timeout")));
    s.run().await;
    assert_eq!(
        s.mark(id).await,
        Some((ReceiptOutcome::Skipped, "unknown_outcome".into()))
    );
    s.run().await;
    assert_eq!(s.reports().len(), 1);
}

#[tokio::test]
async fn sales_not_from_an_ad_or_too_old_are_settled_without_a_call() {
    let s = setup().await;
    s.touch("post", None).await;
    let not_ad = s.sale(s.w.owner_ctx.now).await;
    let old = s.sale(s.w.owner_ctx.now - Duration::days(8)).await;
    let out = s.run().await;
    assert_eq!((out.sent, out.skipped), (0, 2));
    assert!(s.reports().is_empty());
    assert_eq!(s.mark(not_ad).await.unwrap().1, "not_from_ad");
    assert_eq!(s.mark(old).await.unwrap().1, "too_old");
}

#[tokio::test]
async fn a_whatsapp_ad_without_a_click_id_is_not_reported() {
    let s = setup().await;
    s.touch("ad", None).await;
    let id = s.sale(s.w.owner_ctx.now).await;
    s.run().await;
    assert!(s.reports().is_empty());
    assert_eq!(s.mark(id).await.unwrap().1, "no_click_id");
}

#[tokio::test]
async fn the_line_cut_leaves_the_sales_where_they_are() {
    let s = setup().await;
    s.touch("ad", Some("CLICK-1")).await;
    let id = s.sale(s.w.owner_ctx.now).await;
    s.w.install_module("inbox").await;
    flow::wire(
        &s.w.deps,
        &s.w.owner_ctx,
        serde_json::from_value(json!({"from":"inbox","to":"ads","connected":false})).unwrap(),
    )
    .await
    .unwrap();
    let out = s.run().await;
    assert_eq!(out, conversions::RunOut::default());
    assert_eq!(s.mark(id).await, None);
    assert!(s.reports().is_empty());
}

const PAGE: &str = "4444444444";
const IG: &str = "17841400000000001";

fn page_token(page: &str) -> Credential {
    Credential::PageToken {
        page_id: page.into(),
        token: format!("secret-page-{page}"),
    }
}

impl Setup {
    async fn connect(
        &self,
        kind: &str,
        account: &str,
        cred: &Credential,
        scopes: &[&str],
    ) -> CapabilityId {
        let mut cap = Capability::new(
            CapabilityId::new_v7(),
            self.w.ws,
            NewCapability {
                kind_key: kind.into(),
                name: format!("{kind} {account}"),
                ..Default::default()
            },
            self.w.owner_ctx.now,
        )
        .unwrap();
        cap.status = StoredStatus::Verified;
        cap.external_id = Some(account.into());
        cap.connector_public = json!({"access": {"scopes": scopes}});
        let sealed = self
            .w
            .deps
            .seal
            .seal(self.w.ws, &serde_json::to_vec(cred).unwrap())
            .unwrap();
        let id = cap.id;
        let mut r = self.w.uow.tenant(self.w.ws).await.unwrap();
        r.capabilities().insert(cap, Some(sealed)).await.unwrap();
        r.commit().await.unwrap();
        id
    }

    /// The customer writes from an ad on `cap`, where the platform calls them `user`.
    async fn writes_from_an_ad(&self, cap: CapabilityId, kind: &str, account: &str, user: &str) {
        let now = self.w.owner_ctx.now;
        let mut r = self.w.uow.tenant(self.w.ws).await.unwrap();
        let person = r
            .journeys()
            .get(self.journey)
            .await
            .unwrap()
            .unwrap()
            .person_id;
        r.identities()
            .insert(Identity {
                id: IdentityId::new_v7(),
                workspace_id: self.w.ws,
                person_id: person,
                channel: if kind == "messenger" {
                    IdentityChannel::Messenger
                } else {
                    IdentityChannel::InstagramDm
                },
                value_normalized: format!("{account}:{user}"),
                value_display: user.into(),
                active: true,
                first_seen_at: now,
            })
            .await
            .unwrap();
        let conversation = ConversationId::new_v7();
        r.conversations()
            .upsert_on_inbound(Conversation {
                id: conversation,
                workspace_id: self.w.ws,
                person_id: person,
                capability_id: cap,
                kind_key: kind.into(),
                state: ConvState::Ours,
                executor: Executor::Agent,
                executor_generation: 0,
                last_inbound_at: Some(now),
                last_outbound_at: None,
                created_at: now,
                updated_at: now,
            })
            .await
            .unwrap();
        r.touches()
            .insert_if_new(&TouchRow {
                id: Uuid::new_v4(),
                workspace_id: self.w.ws,
                journey_id: self.journey,
                conversation_id: Some(conversation),
                capability_id: Some(cap),
                channel: kind.into(),
                kind: "ad".into(),
                ad_id: Some("3333333333".into()),
                post_id: None,
                source_url: None,
                headline: None,
                click_id: None,
                reference: None,
                event_key: "mid.1".into(),
                at: now,
            })
            .await
            .unwrap();
        r.commit().await.unwrap();
    }

    fn sent_with(&self) -> Vec<Credential> {
        self.reports()
            .into_iter()
            .map(|c| match c {
                ConnectorCall::ReportSale { credential, .. } => credential,
                _ => unreachable!(),
            })
            .collect()
    }
}

fn instagram_login() -> Credential {
    Credential::OAuth {
        access_token: "IGAA-secret".into(),
        refresh_token: None,
        expires_at: None,
        scopes: vec!["instagram_business_basic".into()],
    }
}

#[tokio::test]
async fn an_instagram_sale_goes_out_with_the_page_the_account_is_linked_to() {
    let s = setup().await;
    let ig = s
        .connect(
            "instagram_dm",
            IG,
            &instagram_login(),
            &["instagram_business_basic"],
        )
        .await;
    for page in ["5555555555", PAGE] {
        s.connect(
            "facebook_page",
            page,
            &page_token(page),
            &["instagram_manage_events"],
        )
        .await;
    }
    s.writes_from_an_ad(ig, "instagram_dm", IG, "IGSID-1").await;
    let id = s.sale(s.w.owner_ctx.now).await;
    // The first page asked is linked to another account, the second to this one.
    s.meta.push_page_speaks_for(Ok(false));
    s.meta.push_page_speaks_for(Ok(true));
    s.meta.push_report_sale(Ok(()));
    assert_eq!(s.run().await.reported, 1);
    let calls = s.reports();
    let [
        ConnectorCall::ReportSale {
            credential,
            public,
            sale,
        },
    ] = calls.as_slice()
    else {
        panic!("one report: {calls:?}")
    };
    assert!(matches!(credential, Credential::PageToken { .. }));
    assert_eq!(public["external_id"], IG);
    assert_eq!(sale.recipient.as_deref(), Some("IGSID-1"));
    assert_eq!(
        s.mark(id).await,
        Some((ReceiptOutcome::Used, "reported".into()))
    );
}

#[tokio::test]
async fn an_instagram_sale_no_page_speaks_for_is_held() {
    let s = setup().await;
    let ig = s.connect("instagram_dm", IG, &instagram_login(), &[]).await;
    // Not asked at all: its grant lacks the permission.
    s.connect(
        "facebook_page",
        "5555555555",
        &page_token("5555555555"),
        &["pages_show_list"],
    )
    .await;
    s.connect(
        "facebook_page",
        PAGE,
        &page_token(PAGE),
        &["instagram_manage_events"],
    )
    .await;
    s.writes_from_an_ad(ig, "instagram_dm", IG, "IGSID-1").await;
    let id = s.sale(s.w.owner_ctx.now).await;
    s.meta.push_page_speaks_for(Ok(false));
    s.meta
        .push_report_sale(Err(ConnectorError::permission("through its page")));
    let out = s.run().await;
    assert_eq!((out.reported, out.skipped, out.held), (0, 0, 1));
    assert_eq!(s.sent_with(), vec![instagram_login()]);
    assert_eq!(s.mark(id).await, None);
}

#[tokio::test]
async fn a_messenger_sale_borrows_only_its_own_pages_permission() {
    let s = setup().await;
    let own = Credential::PageToken {
        page_id: PAGE.into(),
        token: "secret-old-grant".into(),
    };
    let chat = s
        .connect("messenger", PAGE, &own, &["pages_messaging"])
        .await;
    for page in ["5555555555", PAGE] {
        s.connect("facebook_page", page, &page_token(page), &["page_events"])
            .await;
    }
    s.writes_from_an_ad(chat, "messenger", PAGE, "PSID-1").await;
    s.sale(s.w.owner_ctx.now).await;
    s.meta.push_report_sale(Ok(()));
    assert_eq!(s.run().await.reported, 1);
    assert_eq!(s.sent_with(), vec![page_token(PAGE)]);
}

#[tokio::test]
async fn a_channel_with_the_permission_reports_with_its_own_grant() {
    let s = setup().await;
    let own = Credential::PageToken {
        page_id: PAGE.into(),
        token: "secret-own".into(),
    };
    let chat = s.connect("messenger", PAGE, &own, &["page_events"]).await;
    s.connect("facebook_page", PAGE, &page_token(PAGE), &["page_events"])
        .await;
    s.writes_from_an_ad(chat, "messenger", PAGE, "PSID-1").await;
    s.sale(s.w.owner_ctx.now).await;
    s.meta.push_report_sale(Ok(()));
    assert_eq!(s.run().await.reported, 1);
    assert_eq!(s.sent_with(), vec![own]);
}
