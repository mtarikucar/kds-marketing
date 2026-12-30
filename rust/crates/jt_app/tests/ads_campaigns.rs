//! Reklam yönetimi (design 2026-11-10 §8): from a goal and a budget to a running ad an agent
//! watches and improves, with money that never passes its limits. The plan's Review Focus:
//! a lost answer never builds twice (1), two plans make one build (2), two campaigns cannot
//! share one remainder (3), a stop half way activates nothing (4), a proposal expires (5), one
//! ad turned down is replaced alone (6).
#[path = "support/studio.rs"]
mod support;
use jt_app::{
    ctx::Ctx,
    error::ErrorCode,
    ports::{
        UnitOfWork,
        ads::*,
        connectors::{
            AdAccountLimits, AdDay, AdLevel, AdStatus, CallToAction, CampaignProviderState,
            ProviderAd, ProviderAdStatus,
        },
        files::StoredFile,
    },
    usecases::{
        ads::{self, watch::watch_all},
        budget, flow, jobs,
        knowledge::{rules, seed},
        modules, spending,
        work::{self, WorkKind},
    },
};
use jt_capability::{Capability, CapabilityId, NewCapability, StoredStatus};
use jt_connector::{ConnectorError, Credential, Provider};
use jt_ledger::Actor;
use jt_studio::*;
use jt_tenancy::{AgentConnectionId, WorkspaceStatus};
use jt_testkit::fakes::{
    ConnectorCall, FIXED_NOW, FixedClock, ScriptedConnector, ScriptedRegistry, files::MemoryFiles,
};
use serde_json::{Value, json};
use std::sync::Arc;
use support::*;
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

fn input<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}

fn agent(w: &World) -> Ctx {
    let Actor::Human { user_id } = w.ctx.actor else {
        panic!()
    };
    let connection_id = AgentConnectionId::new_v7();
    Ctx {
        actor: Actor::Agent {
            user_id,
            connection_id,
        },
        agent_connection_id: Some(connection_id),
        ..w.ctx.clone()
    }
}

fn at(time: OffsetDateTime) -> String {
    time.format(&Rfc3339).unwrap()
}

/// What an ads test stands on: the Studio world (its strategy caps the paid lane at 100.000 a
/// month), a general ad budget of the same, an ad account, a Facebook Page and one image.
struct Ads {
    w: World,
    account: CapabilityId,
    page: CapabilityId,
    image: MaterialId,
}

async fn connection(w: &World, kind: &str, external: &str, scopes: &[&str]) -> CapabilityId {
    let mut c = Capability::new(
        CapabilityId::new_v7(),
        w.f.ws,
        NewCapability {
            kind_key: kind.into(),
            name: external.into(),
            external_id: Some(external.into()),
            connector_public: json!({"access":{"scopes":scopes}}),
            ..Default::default()
        },
        FIXED_NOW,
    )
    .unwrap();
    c.status = StoredStatus::Verified;
    c.last_verified_at = Some(FIXED_NOW);
    let cred = Credential::OAuth {
        access_token: "test".into(),
        refresh_token: None,
        expires_at: None,
        scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
    };
    let sealed =
        w.d.seal
            .seal(w.f.ws, &serde_json::to_vec(&cred).unwrap())
            .unwrap();
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    r.capabilities()
        .insert(c.clone(), Some(sealed))
        .await
        .unwrap();
    r.commit().await.unwrap();
    c.id
}

async fn image(w: &World) -> MaterialId {
    image_of(w, b"\x89PNG\r\n\x1a\n", "image/png").await
}

/// A shareable image of the library that starts with `magic` and is of type `mime`.
async fn image_of(w: &World, magic: &[u8], mime: &str) -> MaterialId {
    material_of(w, magic, mime, false).await
}

/// [`image_of`], `freed` marked by a person as free to use for any subject (an ad that shows
/// materials of several subjects shows only such ones, as a post does).
async fn material_of(w: &World, magic: &[u8], mime: &str, freed: bool) -> MaterialId {
    let mut bytes = magic.to_vec();
    bytes.extend(Uuid::now_v7().as_bytes());
    let file: StoredFile =
        w.d.files
            .put(
                w.f.ws,
                FileId::new_v7(),
                MediaUpload {
                    bytes,
                    mime: mime.into(),
                    filename: "ad".into(),
                },
            )
            .await
            .unwrap();
    let olay = jt_testkit::studio_contract::confirmed_olay(w.f.ws);
    let mut m = jt_testkit::studio_contract::eligible_material(&olay, file.id);
    m.mime = mime.into();
    if freed {
        m.freed = Some(HumanMark {
            by: jt_tenancy::UserId::new_v7(),
            at: FIXED_NOW,
        });
    }
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    r.studio().save_file(file).await.unwrap();
    r.studio_materials().insert_olay(olay).await.unwrap();
    r.studio_materials()
        .insert_material(m.clone())
        .await
        .unwrap();
    r.commit().await.unwrap();
    m.id
}

async fn ads_world() -> Ads {
    let mut w = world().await;
    w.d.files = Arc::new(MemoryFiles::default());
    w.uow.edit(|s| s.materials = Default::default());
    budget::create_item(
        &w.d,
        &w.ctx,
        input(
            json!({"name":"Reklam","kind":"ad_budget","unit":{"kind":"currency","value":"TRY"},
            "cap":100_000,"period":"monthly","general":true}),
        ),
    )
    .await
    .unwrap();
    let account = connection(&w, "meta_ads", "act_9", &["ads_read", "ads_management"]).await;
    let page = connection(&w, "facebook_page", "page_9", &["pages_manage_posts"]).await;
    let image = image(&w).await;
    Ads {
        w,
        account,
        page,
        image,
    }
}

impl Ads {
    async fn open(
        &self,
        key: &str,
        budget_minor: i64,
    ) -> Result<AdCampaign, jt_app::error::AppError> {
        ads::campaign_open(
            &self.w.d,
            &self.w.ctx,
            input(
                json!({"request_key":key,"goal":"Yeni sezon kayıtlarını duyur",
                "budget_minor":budget_minor,"start_at":at(FIXED_NOW)}),
            ),
        )
        .await
    }

    fn ad(&self, name: &str) -> Value {
        json!({"name":name,"material_ids":[self.image],"primary_text":"Yeni sezon başlıyor",
            "headline":"Kayıtlar açık","description":null,"call_to_action":"LEARN_MORE",
            "page":self.page,"instagram":null,
            "hypothesis_id":self.w.f.slot.chain.hypothesis_id})
    }

    fn plan(&self, ads: Vec<Value>) -> Value {
        json!({"ad_account":self.account,"result":"link_click",
            "destination":{"kind":"website","url":"https://ornek.example/kayit"},
            "special_ad_categories":[],
            "audience":{"countries":["TR"],"age_min":18,"age_max":65,"broad":true},
            "placements":"automatic","end_at":at(FIXED_NOW + Duration::days(7)),
            "ads":ads,"summary":"Kayıt sayfasına trafik","audience_summary":"Türkiye, 18-65"})
    }

    /// Claims campaign `c` as `a` and delivers `plan`.
    async fn submit(
        &self,
        a: &Ctx,
        c: &AdCampaign,
        key: &str,
        plan: Value,
    ) -> Result<AdCampaign, jt_app::error::AppError> {
        let claim = ads::campaign_claim(
            &self.w.d,
            a,
            input(json!({"campaign_id":c.id,"expected_revision":c.revision})),
        )
        .await?;
        ads::plan_submit(
            &self.w.d,
            a,
            input(json!({"campaign_id":c.id,"claim_token":claim.claim_token,
                "request_key":key,"plan":plan})),
        )
        .await
    }

    fn limits(&self) {
        self.w.ads.push_account_limits(Ok(AdAccountLimits {
            currency: "TRY".into(),
            minor_unit_exponent: 2,
            timezone: "Europe/Istanbul".into(),
            min_daily_budget_minor: 100,
            min_total_budget_minor: 0,
        }));
    }

    /// Scripts a whole build of `n` ads that finds nothing at the provider, and its activation.
    fn build(&self, n: usize) {
        let x = &self.w.ads;
        x.push_find_by_name(Ok(None));
        x.push_create_campaign(Ok("cmp-1".into()));
        x.push_find_by_name(Ok(None));
        x.push_create_adset(Ok("set-1".into()));
        for i in 0..n {
            self.one_ad(i);
        }
        for _ in 0..n + 2 {
            x.push_set_status(Ok(()));
        }
    }

    fn one_ad(&self, i: usize) {
        let x = &self.w.ads;
        x.push_upload_image(Ok(format!("hash-{i}")));
        x.push_find_by_name(Ok(None));
        x.push_create_creative(Ok(format!("cr-{i}")));
        x.push_find_by_name(Ok(None));
        x.push_create_ad(Ok(format!("ad-{i}")));
    }

    async fn get(&self, id: Uuid) -> AdCampaign {
        ads::campaign_get(&self.w.d, &self.w.ctx, input(json!({"campaign_id":id})))
            .await
            .unwrap()
            .campaign
    }

    fn state(c: &AdCampaign) -> CampaignState {
        c.state.as_ref().unwrap().state
    }

    fn calls(&self, pick: impl Fn(&ConnectorCall) -> bool) -> usize {
        self.w.ads.calls().iter().filter(|c| pick(c)).count()
    }

    fn statuses(&self) -> Vec<(String, AdStatus)> {
        self.w
            .ads
            .calls()
            .into_iter()
            .filter_map(|c| match c {
                ConnectorCall::SetAdStatus {
                    entity_id, status, ..
                } => Some((entity_id, status)),
                _ => None,
            })
            .collect()
    }

    /// A campaign opened, planned with `n` ads, built and activated.
    async fn running(&self, key: &str, budget_minor: i64, n: usize) -> AdCampaign {
        let c = self.open(key, budget_minor).await.unwrap();
        self.limits();
        self.build(n);
        let ads = (0..n).map(|i| self.ad(&format!("Reklam {i}"))).collect();
        self.submit(&agent(&self.w), &c, &format!("{key}-plan"), self.plan(ads))
            .await
            .unwrap()
    }

    /// What the provider says of the campaign on the next read.
    fn provider(&self, ads: &[(&str, ProviderAdStatus, Option<&str>)], days: Vec<AdDay>) {
        self.w.ads.push_campaign_state(Ok(CampaignProviderState {
            campaign: ProviderAdStatus::Active,
            ads: ads
                .iter()
                .map(|(id, status, feedback)| ProviderAd {
                    ad_id: (*id).into(),
                    name: (*id).into(),
                    status: status.clone(),
                    feedback: feedback.map(str::to_owned),
                })
                .collect(),
        }));
        self.w.ads.push_ad_days(Ok(days));
    }
}

fn day(ad: &str, offset: i64, spend: i64, results: Option<i64>) -> AdDay {
    AdDay {
        ad_id: ad.into(),
        day: (FIXED_NOW + Duration::days(offset)).date(),
        spend_minor: Some(spend),
        impressions: Some(spend * 10),
        clicks: None,
        results,
    }
}

#[tokio::test]
async fn a_person_opens_a_campaign_and_two_cannot_share_one_remainder() {
    let t = ads_world().await;
    let a = agent(&t.w);
    // An agent does not open one; nor is a budget of nothing a budget.
    let e = ads::campaign_open(
        &t.w.d,
        &a,
        input(json!({"request_key":"k","goal":"g","budget_minor":10,"start_at":at(FIXED_NOW)})),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden, "{e:?}");
    let e = t.open("zero", 0).await.unwrap_err();
    assert_eq!(e.details["field"], "budget_minor");

    let first = t.open("first", 60_000).await.unwrap();
    assert_eq!(Ads::state(&first), CampaignState::Queued);
    assert_eq!(first.currency, "TRY");
    assert_eq!(first.title, "Yeni sezon kayıtlarını duyur");
    assert!(matches!(first.opened_by, CampaignOpenedBy::Human { .. }));
    // The same request is the same campaign.
    assert_eq!(t.open("first", 60_000).await.unwrap().id, first.id);
    // Review Focus 3: 100.000 in the general budget, 60.000 held: a second 60.000 is refused
    // with what is left, and what is left is taken.
    let e = t.open("second", 60_000).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict, "{e:?}");
    assert_eq!(e.details["reason"], "above_general_budget");
    assert_eq!(e.details["left"], 40_000);
    // Both are known before anyone opens one: there is room, and for how much.
    let list = ads::campaigns_list(&t.w.d, &a, input(json!({})))
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(list.room).unwrap(),
        json!({"open": true, "limit": "above_general_budget", "left": 40_000, "currency": "TRY"})
    );
    let second = t.open("second-smaller", 40_000).await.unwrap();
    let room = ads::campaigns_list(&t.w.d, &a, input(json!({})))
        .await
        .unwrap()
        .room
        .unwrap();
    assert_eq!(room.reason.as_deref(), Some("above_general_budget"));
    assert_eq!((room.open, room.left), (false, Some(0)));
    let e = t.open("third", 1).await.unwrap_err();
    assert_eq!(e.details["left"], 0);
    // The budget's own page says what the campaigns hold of the general ad budget: nothing is
    // spent yet, and none of it is free.
    let held = |b: spending::Breakdown| b.items.iter().map(|i| i.held_minor).sum::<i64>();
    let breakdown = spending::breakdown(&t.w.d, &t.w.ctx, input(json!({})))
        .await
        .unwrap();
    assert_eq!(held(breakdown), 100_000);

    // Both wait for an agent's plan; ending one frees what it held.
    let listed = ads::campaigns_list(&t.w.d, &a, input(json!({})))
        .await
        .unwrap();
    assert_eq!(
        listed
            .campaigns
            .iter()
            .map(|c| c.id)
            .collect::<Vec<_>>()
            .len(),
        2
    );
    let items = work::pending(&t.w.d, &a).await.unwrap().items;
    let plans: Vec<_> = items
        .iter()
        .filter(|i| matches!(i.kind, WorkKind::AdsCampaignPlan { .. }))
        .collect();
    assert_eq!(plans.len(), 2);
    assert!(plans[0].hint.contains("jeeta_ads_plan_submit"));
    ads::campaign_end(
        &t.w.d,
        &t.w.ctx,
        input(json!({"campaign_id":second.id,"expected_revision":second.revision})),
    )
    .await
    .unwrap();
    let breakdown = spending::breakdown(&t.w.d, &t.w.ctx, input(json!({})))
        .await
        .unwrap();
    assert_eq!(held(breakdown), 60_000, "an ended campaign holds nothing");
    t.open("after-end", 40_000).await.unwrap();
    let closed = ads::campaigns_list(&t.w.d, &a, input(json!({"scope":"closed"})))
        .await
        .unwrap();
    assert_eq!(closed.campaigns.len(), 1);
    assert_eq!(
        closed.campaigns[0].state.as_ref().unwrap().state,
        CampaignState::Ended
    );

    // Without a general ad budget nothing is opened.
    let bare = world().await;
    let e = ads::campaign_open(
        &bare.d,
        &bare.ctx,
        input(json!({"request_key":"k","goal":"g","budget_minor":10,"start_at":at(FIXED_NOW)})),
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["reason"], "no_general_ad_budget");
}

#[tokio::test]
async fn a_proposal_spends_nothing_until_a_person_approves_it_and_runs_out() {
    let t = ads_world().await;
    let a = agent(&t.w);
    let propose = |key: &str| {
        json!({"request_key":key,"goal":"Atölye için kayıt topla","budget_minor":90_000,
            "start_at":at(FIXED_NOW),"reason":"Geçen ayın gönderileri ilgi gördü"})
    };
    // A person does not propose; an agent does, once a week.
    let e = ads::campaign_propose(&t.w.d, &t.w.ctx, input(propose("p")))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden, "{e:?}");
    let p = ads::campaign_propose(&t.w.d, &a, input(propose("p")))
        .await
        .unwrap();
    assert_eq!(Ads::state(&p), CampaignState::Proposed);
    assert_eq!(
        p.reason.as_deref(),
        Some("Geçen ayın gönderileri ilgi gördü")
    );
    let e = ads::campaign_propose(&t.w.d, &a, input(propose("p2")))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "proposal_limit");
    // It holds no money and asks no agent for a plan: a person decides first.
    t.open("meanwhile", 100_000).await.unwrap();
    assert!(
        work::pending(&t.w.d, &t.w.ctx)
            .await
            .unwrap()
            .items
            .iter()
            .any(|i| matches!(i.kind, WorkKind::AdsCampaignProposal { campaign_id } if campaign_id == p.id))
    );
    let decide = json!({"campaign_id":p.id,"expected_revision":p.revision});
    // Approving it is a person's, and needs the money to be there: the proposal says so itself.
    let detail = ads::campaign_get(&t.w.d, &a, input(json!({"campaign_id": p.id})))
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(detail.room).unwrap(),
        json!({"open": false, "reason": "above_general_budget", "limit": "above_general_budget",
            "left": 0, "currency": "TRY"})
    );
    let e = ads::campaign_approve(&t.w.d, &a, input(decide.clone()))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden, "{e:?}");
    let e = ads::campaign_approve(&t.w.d, &t.w.ctx, input(decide.clone()))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "above_general_budget");

    // Review Focus 5: on its eighth day it is over, and cannot be approved.
    let later = Ctx {
        now: FIXED_NOW + Duration::days(7) + Duration::minutes(1),
        ..t.w.ctx.clone()
    };
    let e = ads::campaign_approve(&t.w.d, &later, input(decide.clone()))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "proposal_expired");
    assert_eq!(watch_all(&t.w.d, t.w.f.ws, later.now).await.unwrap(), 1);
    let closed = ads::campaigns_list(&t.w.d, &later, input(json!({"scope":"closed"})))
        .await
        .unwrap();
    assert_eq!(
        closed.campaigns[0].state.as_ref().unwrap().state,
        CampaignState::Expired
    );

    // A new proposal, declined with why; and one approved, which then waits for a plan.
    let agent_later = Ctx {
        now: later.now,
        ..a.clone()
    };
    let p = ads::campaign_propose(&t.w.d, &agent_later, input(propose("p3")))
        .await
        .unwrap();
    let e = ads::campaign_decline(
        &t.w.d,
        &later,
        input(json!({"campaign_id":p.id,"expected_revision":p.revision})),
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["field"], "reason");
    let declined = ads::campaign_decline(
        &t.w.d,
        &later,
        input(json!({"campaign_id":p.id,"expected_revision":p.revision,"reason":"Bu ay değil"})),
    )
    .await
    .unwrap();
    assert_eq!(Ads::state(&declined), CampaignState::Declined);
}

#[tokio::test]
async fn a_plan_is_checked_whole_and_the_campaign_is_built_once_paused_then_activated() {
    let t = ads_world().await;
    let a = agent(&t.w);
    let c = t.open("launch", 50_000).await.unwrap();

    // A malformed plan is the caller's mistake: it names its field and counts for nothing.
    let claim = ads::campaign_claim(
        &t.w.d,
        &a,
        input(json!({"campaign_id":c.id,"expected_revision":c.revision})),
    )
    .await
    .unwrap();
    assert_eq!(Ads::state(&claim.campaign), CampaignState::Planning);
    let submit = |key: &str, plan: Value| json!({"campaign_id":c.id,"claim_token":claim.claim_token,"request_key":key,"plan":plan});
    let mut seven = t.plan(vec![t.ad("a")]);
    seven["ads"] = json!((0..7).map(|i| t.ad(&format!("a{i}"))).collect::<Vec<_>>());
    let e = ads::plan_submit(&t.w.d, &a, input(submit("seven", seven)))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation, "{e:?}");
    assert_eq!(e.details["field"], "ads");
    // A plan that breaks rules is refused with every finding, and counted.
    let mut bad = t.plan(vec![t.ad("a")]);
    bad["special_ad_categories"] = json!(["HOUSING"]);
    bad["audience"]["countries"] = json!(["TR", "DE"]);
    bad["ads"][0]["page"] = json!(t.account);
    t.limits();
    let e = ads::plan_submit(&t.w.d, &a, input(submit("bad", bad)))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict, "{e:?}");
    assert_eq!(e.details["reason"], "plan_refused");
    let reasons: Vec<&str> = e.details["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["reason"].as_str().unwrap())
        .collect();
    assert_eq!(
        reasons,
        [
            "special_category_not_supported",
            "eu_targeting_needs_payer",
            "not_a_live_facebook_page"
        ]
    );
    assert_eq!(t.get(c.id).await.refused, 1);
    assert!(t.calls(|c| matches!(c, ConnectorCall::CreateCampaign { .. })) == 0);

    // The plan that holds: built at the provider by Jeeta, every object paused, then activated.
    t.limits();
    t.build(2);
    let built = ads::plan_submit(
        &t.w.d,
        &a,
        input(submit("good", t.plan(vec![t.ad("Bir"), t.ad("İki")]))),
    )
    .await
    .unwrap();
    assert_eq!(Ads::state(&built), CampaignState::InReview);
    assert_eq!(built.refused, 0);
    let b = built.built.as_ref().unwrap();
    assert_eq!(b.campaign_id.as_deref(), Some("cmp-1"));
    assert_eq!(b.adset_id.as_deref(), Some("set-1"));
    assert_eq!(
        b.ads
            .iter()
            .map(|x| x.ad_id.clone().unwrap())
            .collect::<Vec<_>>(),
        ["ad-0", "ad-1"]
    );
    assert!(b.activated_at.is_some());
    let calls = t.w.ads.calls();
    // The campaign carries its budget as the provider's own total, under a name of ours.
    let campaign = calls
        .iter()
        .find_map(|c| match c {
            ConnectorCall::CreateCampaign { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(campaign.lifetime_budget_minor, 50_000);
    assert_eq!(campaign.name, format!("jeeta:{}:campaign", c.id));
    let looked: Vec<_> = calls
        .iter()
        .filter_map(|c| match c {
            ConnectorCall::FindByName { level, .. } => Some(*level),
            _ => None,
        })
        .collect();
    assert_eq!(
        looked,
        [
            AdLevel::Campaign,
            AdLevel::AdSet,
            AdLevel::Creative,
            AdLevel::Ad,
            AdLevel::Creative,
            AdLevel::Ad
        ],
        "everything is looked for by its name before it is created"
    );
    // Activated last, and only once everything exists: the ads, the ad set, the campaign.
    assert_eq!(
        t.statuses(),
        [
            ("ad-0".to_owned(), AdStatus::Active),
            ("ad-1".to_owned(), AdStatus::Active),
            ("set-1".to_owned(), AdStatus::Active),
            ("cmp-1".to_owned(), AdStatus::Active)
        ]
    );
    // Review Focus 2: the plan is the campaign's; a second one makes no second build.
    let e = ads::plan_submit(&t.w.d, &a, input(submit("again", t.plan(vec![t.ad("x")]))))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict, "{e:?}");
    assert_eq!(
        t.calls(|c| matches!(c, ConnectorCall::CreateCampaign { .. })),
        1
    );
    // The same delivery again is the same campaign.
    let again = ads::plan_submit(
        &t.w.d,
        &a,
        input(submit("good", t.plan(vec![t.ad("Bir"), t.ad("İki")]))),
    )
    .await
    .unwrap();
    assert_eq!(again.id, c.id);

    // An hour later the provider is read: both ads run; what they spent and brought is kept,
    // a number the provider does not give stays absent, and the spend is in Bütçe by campaign.
    let later = FIXED_NOW + Duration::hours(2);
    t.provider(
        &[
            ("ad-0", ProviderAdStatus::Active, None),
            ("ad-1", ProviderAdStatus::Active, None),
        ],
        vec![day("ad-0", 0, 1_200, Some(3)), day("ad-1", 0, 800, None)],
    );
    assert_eq!(watch_all(&t.w.d, t.w.f.ws, later).await.unwrap(), 1);
    let ctx = Ctx {
        now: later,
        ..t.w.ctx.clone()
    };
    let detail = ads::campaign_get(&t.w.d, &ctx, input(json!({"campaign_id":c.id})))
        .await
        .unwrap();
    assert_eq!(Ads::state(&detail.campaign), CampaignState::Live);
    assert_eq!(
        serde_json::to_value(detail.campaign.totals.as_ref().unwrap()).unwrap(),
        json!({"spent_minor":2_000,"results":3,"result_kind":"link_click",
               "impressions":20_000,"clicks":null})
    );
    assert_eq!(detail.days.len(), 2);
    assert_eq!(detail.materials.len(), 1);
    let breakdown = spending::breakdown(&t.w.d, &ctx, Default::default())
        .await
        .unwrap();
    let ads_spend = &breakdown.items[0].modules[0];
    assert_eq!(
        (ads_spend.module.as_str(), ads_spend.spent_minor),
        ("ads", 2_000)
    );
    assert_eq!(ads_spend.campaigns[0].campaign_id, c.id);
    assert_eq!(ads_spend.campaigns[0].title, "Yeni sezon kayıtlarını duyur");
    // The same reading again adds no spend; and within the hour the provider is not asked.
    assert_eq!(
        watch_all(&t.w.d, t.w.f.ws, later + Duration::minutes(5))
            .await
            .unwrap(),
        0
    );
    // A running campaign nobody looked at today is the agent's daily look.
    let agent_later = Ctx {
        now: later,
        ..a.clone()
    };
    assert!(
        work::pending(&t.w.d, &agent_later)
            .await
            .unwrap()
            .items
            .iter()
            .any(|i| matches!(i.kind, WorkKind::AdsCampaignReview { campaign_id } if campaign_id == c.id))
    );
    // The provider's own preview of a built ad.
    t.w.ads.push_preview(Ok("<iframe></iframe>".into()));
    let preview = ads::ad_preview(
        &t.w.d,
        &a,
        input(json!({"campaign_id":c.id,"index":1,"placement":"instagram_feed"})),
    )
    .await
    .unwrap();
    assert_eq!(preview.html, "<iframe></iframe>");
    reach_of_a_built_campaign(&t, &a, c.id).await;
    test_between_the_ads(&t, &a, c.id).await;
    // What is built keeps its budget and its end: those are not changed afterwards.
    let now = t.get(c.id).await;
    let e = ads::campaign_update(
        &t.w.d,
        &t.w.ctx,
        input(json!({"campaign_id":c.id,"expected_revision":now.revision,"budget_minor":60_000})),
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["reason"], "already_built");
}

/// The test between a campaign's own ads (`ads::test`): written down, read with each ad's own
/// numbers, and no winner named on a small sample.
async fn test_between_the_ads(t: &Ads, a: &Ctx, campaign: Uuid) {
    let d = &t.w.d;
    let e = ads::test_read(d, a, input(json!({"campaign_id":campaign})))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "no_test");
    let e = ads::test_set(
        d,
        a,
        input(
            json!({"campaign_id":campaign,"question":"Hangi görsel?","variable":"görsel",
                     "metric":"results","arms":[0,5]}),
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation, "{e:?}");
    let set = ads::test_set(
        d,
        a,
        input(
            json!({"campaign_id":campaign,"question":"Hangi görsel daha çok sonuç getirir?",
                     "variable":"görsel","metric":"results","min_sample":2}),
        ),
    )
    .await
    .unwrap();
    assert_eq!(set.test.arms, vec![0, 1]);
    let wire = serde_json::to_value(&set).unwrap();
    assert_eq!(
        wire["arms"],
        json!([
            {"ad":0,"name":"Bir","spent_minor":1_200,"impressions":12_000,"clicks":0,"results":3,
             "spend_share_bp":6_000,"value":3,"sample":3,"enough":true},
            {"ad":1,"name":"İki","spent_minor":800,"impressions":8_000,"clicks":0,"results":0,
             "spend_share_bp":4_000,"value":0,"sample":0,"enough":false},
        ])
    );
    assert_eq!((set.ready, set.leader, set.tie), (false, None, false));
    // One ad is short of the sample: no winner yet.
    let e = ads::test_close(d, a, input(json!({"campaign_id":campaign,"winner":0})))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "small_sample");
    assert_eq!(e.details["min_sample"], 2);
    // Ending it without a winner says why, and is the end.
    let e = ads::test_close(d, a, input(json!({"campaign_id":campaign,"winner":null})))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    let closed = ads::test_close(
        d,
        a,
        input(json!({"campaign_id":campaign,"winner":null,"note":"Bütçe bitti"})),
    )
    .await
    .unwrap();
    let outcome = closed.test.outcome.as_ref().unwrap();
    assert_eq!(outcome.winner, None);
    assert_eq!(outcome.arms.len(), 2);
    for call in ["set", "close"] {
        let e = match call {
            "set" => ads::test_set(
                d,
                a,
                input(json!({"campaign_id":campaign,"question":"x","variable":"y",
                             "metric":"click_rate"})),
            )
            .await
            .unwrap_err(),
            _ => ads::test_close(d, a, input(json!({"campaign_id":campaign,"winner":0})))
                .await
                .unwrap_err(),
        };
        assert_eq!(e.details["reason"], "test_closed");
    }
    let read = ads::test_read(d, a, input(json!({"campaign_id":campaign})))
        .await
        .unwrap();
    assert_eq!(read, closed);
}

/// What an ad agent reads and sets beyond a campaign's plan (`ads::reach`): the numbers cut one
/// way, the placements asked against applied, the account's placement controls and audiences.
async fn reach_of_a_built_campaign(t: &Ads, a: &Ctx, campaign: Uuid) {
    use jt_app::ports::connectors::{
        AdBreakdown, AdBreakdownRow, AppliedPlacements, AudienceSpec, PlacementControls,
        SavedAudience, VideoWatched,
    };
    let d = &t.w.d;
    let row = |key: &str, spend, results| AdBreakdownRow {
        key: key.into(),
        spend_minor: Some(spend),
        impressions: Some(1_000),
        clicks: None,
        results,
    };
    // By the hour: in the hour's order, each with what a result cost and its share of spend.
    t.w.ads.push_breakdown(Ok(Some(vec![
        row("21", 6_000, Some(12)),
        row("9", 2_000, Some(1)),
        row("3", 2_000, None),
    ])));
    let out = ads::breakdown(d, a, input(json!({"campaign_id":campaign,"by":"hour"})))
        .await
        .unwrap();
    let wire = serde_json::to_value(&out).unwrap();
    assert_eq!(wire["by"], "hour");
    let keys: Vec<&str> = out.rows.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(keys, ["3", "9", "21"]);
    assert_eq!(wire["rows"][2]["cost_per_result_minor"], 500);
    assert_eq!(wire["rows"][2]["spend_share_bp"], 6_000);
    assert_eq!(wire["rows"][0]["cost_per_result_minor"], Value::Null);
    assert_eq!(wire["rows"][0]["clicks"], Value::Null);
    let (asked_campaign, by, since, until) = t.w.ads.breakdown_calls().pop().unwrap();
    assert!(!asked_campaign.is_empty());
    assert_eq!(by, AdBreakdown::Hour);
    assert!(since <= until);
    // A reversed or too long period, and a platform that cuts nothing this way.
    for (since, until, reason) in [
        ("2026-06-10", "2026-06-01", "since_after_until"),
        ("2026-01-01", "2026-06-01", "at_most_90_days"),
    ] {
        let e = ads::breakdown(
            d,
            a,
            input(json!({"campaign_id":campaign,"by":"age","since":since,"until":until})),
        )
        .await
        .unwrap_err();
        assert_eq!(e.details["reason"], reason);
    }
    let e = ads::breakdown(d, a, input(json!({"campaign_id":campaign,"by":"age"})))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "no_breakdown_on_this_platform");

    // The plan left the placements to the platform: nothing to keep, whatever is applied.
    t.w.ads.push_applied_placements(Ok(Some(AppliedPlacements {
        automatic: false,
        platforms: vec!["facebook".into(), "instagram".into()],
        positions: vec![],
    })));
    let check = ads::placement_check(d, a, input(json!({"campaign_id":campaign})))
        .await
        .unwrap();
    assert!(check.kept && check.asked.automatic);
    assert_eq!(check.applied.platforms, ["facebook", "instagram"]);
    let e = ads::placement_check(d, a, input(json!({"campaign_id":campaign})))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "no_placements_on_this_platform");

    // The account's placement controls: none on a platform without them, then read and set.
    let account = json!({"capability_id":t.account});
    let e = ads::placement_controls_get(d, a, input(account.clone()))
        .await
        .unwrap_err();
    assert_eq!(
        e.details["reason"],
        "no_placement_controls_on_this_platform"
    );
    t.w.ads.set_placement_controls(PlacementControls {
        excluded: vec![],
        options: vec![
            "audience_network_classic".into(),
            "facebook_marketplace".into(),
        ],
    });
    let got = ads::placement_controls_get(d, a, input(account.clone()))
        .await
        .unwrap();
    assert!(got.excluded.is_empty() && got.options.len() == 2);
    let set = ads::placement_controls_set(
        d,
        a,
        input(json!({"capability_id":t.account,
            "excluded":["facebook_marketplace","audience_network_classic","facebook_marketplace"]})),
    )
    .await
    .unwrap();
    assert_eq!(
        set.excluded,
        ["audience_network_classic", "facebook_marketplace"]
    );
    let e = ads::placement_controls_set(
        d,
        a,
        input(json!({"capability_id":t.account,"excluded":["instagram_reels"]})),
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["reason"], "a_listed_option");
    // Something that is no ad account.
    let e = ads::placement_controls_get(d, a, input(json!({"capability_id":t.page})))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);

    // The account's audiences: listed, and one made of a reel's viewers, once.
    let standing = SavedAudience {
        id: "600".into(),
        name: "Site ziyaretçileri".into(),
        kind: "website".into(),
        people_min: Some(1_000),
        people_max: Some(1_500),
        usable: Some(true),
        state: None,
    };
    t.w.ads
        .push_saved_audiences(Ok(Some(vec![standing.clone()])));
    let listed = ads::audiences_list(d, a, input(account.clone()))
        .await
        .unwrap();
    assert_eq!(listed.audiences, std::slice::from_ref(&standing));
    let viewers = json!({"capability_id":t.account,"name":" Reel izleyenler ",
        "of":{"kind":"video_viewers","videos":["18000000000000007"],"watched":"percent50"}});
    t.w.ads
        .push_saved_audiences(Ok(Some(vec![standing.clone()])));
    let made = ads::audience_create(d, a, input(viewers.clone()))
        .await
        .unwrap();
    assert_eq!(
        (made.audience_id.as_str(), made.name.as_str()),
        ("audience-1", "Reel izleyenler")
    );
    assert_eq!(
        t.w.ads.created_audiences(),
        [(
            "Reel izleyenler".to_owned(),
            AudienceSpec::VideoViewers {
                videos: vec!["18000000000000007".into()],
                watched: VideoWatched::Percent50
            }
        )]
    );
    // Asked again with the audience standing: answered with it, nothing made twice.
    t.w.ads.push_saved_audiences(Ok(Some(vec![SavedAudience {
        id: "audience-1".into(),
        name: "Reel izleyenler".into(),
        kind: "engagement".into(),
        people_min: None,
        people_max: None,
        usable: Some(false),
        state: None,
    }])));
    let again = ads::audience_create(d, a, input(viewers)).await.unwrap();
    assert_eq!(again.audience_id, "audience-1");
    assert_eq!(t.w.ads.created_audiences().len(), 1);
    // A lookalike of it, and what is refused before the provider is asked.
    t.w.ads.push_saved_audiences(Ok(Some(vec![])));
    let alike = ads::audience_create(
        d,
        a,
        input(json!({"capability_id":t.account,"name":"Benzerler %2",
            "of":{"kind":"lookalike","source_audience_id":"audience-1","country":"TR","percent":2}})),
    )
    .await
    .unwrap();
    assert_eq!(alike.audience_id, "audience-2");
    for (of, reason) in [
        (
            json!({"kind":"lookalike","source_audience_id":"audience-1","country":"tr","percent":2}),
            "two_capital_letters",
        ),
        (
            json!({"kind":"lookalike","source_audience_id":"audience-1","country":"TR","percent":11}),
            "1_to_10",
        ),
        (
            json!({"kind":"video_viewers","videos":[],"watched":"seconds3"}),
            "1_to_50_videos",
        ),
        (
            json!({"kind":"video_viewers","videos":["../x"],"watched":"seconds3"}),
            "not_a_video_id",
        ),
    ] {
        let e = ads::audience_create(
            d,
            a,
            input(json!({"capability_id":t.account,"name":"x","of":of})),
        )
        .await
        .unwrap_err();
        assert_eq!(e.details["reason"], reason);
    }
    assert_eq!(t.w.ads.created_audiences().len(), 2);

    // A customer list: only the people whose standing ad-sharing decision is a yes, as hashes.
    use jt_app::usecases::inbox::{consent, people};
    let list = json!({"capability_id":t.account,"name":"Müşteriler","of":{"kind":"customer_list"}});
    let e = ads::audience_create(d, a, input(list.clone()))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "no_one_shares_with_ads");
    let now = a.now.format(&Rfc3339).unwrap();
    let mut ids = Vec::new();
    for (name, channel, value) in [
        ("Evet", "email", "Evet@Example.com"),
        ("Geri aldı", "email", "geri@example.com"),
        ("Sormadık", "phone", "05321234567"),
        ("Yalnızca iletişim izni", "phone", "05321234568"),
    ] {
        let person = people::create(
            d,
            a,
            input(json!({"display_name":name,"identities":[{"channel":channel,"value":value}],"source":"form"})),
        )
        .await
        .unwrap()
        .person;
        ids.push(person.id);
    }
    let share =
        |granted: bool, at: &str| input(json!({"granted":granted,"source":"customer","at":at}));
    consent::record_ad_share(d, a, ids[0], share(true, &now))
        .await
        .unwrap();
    consent::record_ad_share(d, a, ids[1], share(true, &now))
        .await
        .unwrap();
    consent::record_ad_share(d, a, ids[1], share(false, &now))
        .await
        .unwrap();
    // A permission to be contacted is another purpose: it sends no one.
    consent::record_consent(
        d,
        a,
        ids[3],
        input(json!({"channel":"sms","kind":"explicit","source":"form","at":now})),
    )
    .await
    .unwrap();
    let shown = consent::list(d, a, ids[1]).await.unwrap();
    assert_eq!((shown.ad_shares.len(), shown.shared_with_ads), (2, false));
    t.w.ads.push_saved_audiences(Ok(Some(vec![])));
    let made = ads::audience_create(d, a, input(list.clone()))
        .await
        .unwrap();
    assert_eq!(
        (made.audience_id.as_str(), made.people_sent),
        ("audience-3", Some(1))
    );
    let filled = t.w.ads.filled_audiences();
    assert_eq!(filled.len(), 1);
    let (to, members, replace) = &filled[0];
    assert_eq!(
        (to.as_str(), *replace, members.len()),
        ("audience-3", false, 1)
    );
    let hash = members[0].email_sha256.as_deref().unwrap();
    assert_eq!(hash.len(), 64);
    assert!(!hash.contains("example") && members[0].phone_sha256.is_none());
    // The second person says yes again; asked under the same name the list is sent anew, whole.
    let later = (a.now + Duration::seconds(1)).format(&Rfc3339).unwrap();
    let mut after = a.clone();
    after.now = a.now + Duration::seconds(2);
    consent::record_ad_share(d, &after, ids[1], share(true, &later))
        .await
        .unwrap();
    let customers = |kind: &str| SavedAudience {
        id: "audience-3".into(),
        name: "Müşteriler".into(),
        kind: kind.into(),
        people_min: None,
        people_max: None,
        usable: Some(false),
        state: None,
    };
    t.w.ads
        .push_saved_audiences(Ok(Some(vec![customers("custom")])));
    let again = ads::audience_create(d, &after, input(list.clone()))
        .await
        .unwrap();
    assert_eq!(
        (again.audience_id.as_str(), again.people_sent),
        ("audience-3", Some(2))
    );
    assert_eq!(t.w.ads.created_audiences().len(), 3);
    let filled = t.w.ads.filled_audiences();
    assert_eq!((filled[1].1.len(), filled[1].2), (2, true));
    // A name another kind of audience holds is never written over.
    t.w.ads
        .push_saved_audiences(Ok(Some(vec![customers("lookalike")])));
    let e = ads::audience_create(d, &after, input(list))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "name_taken_by_another_audience");
    assert_eq!(t.w.ads.filled_audiences().len(), 2);
}

/// Review Focus 1: the answer to "create campaign" is lost; the next run finds the campaign by
/// its name and goes on. The provider holds one campaign.
#[tokio::test]
async fn a_lost_answer_never_builds_twice_and_a_refusal_for_good_holds_the_campaign() {
    let t = ads_world().await;
    let c = t.open("lost", 50_000).await.unwrap();
    t.limits();
    t.w.ads.push_find_by_name(Ok(None));
    t.w.ads
        .push_create_campaign(Err(ConnectorError::unknown("connection reset")));
    let planned = t
        .submit(&agent(&t.w), &c, "lost-plan", t.plan(vec![t.ad("Bir")]))
        .await
        .unwrap();
    assert_eq!(Ads::state(&planned), CampaignState::Building);
    assert_eq!(planned.built.as_ref().unwrap().campaign_id, None);
    // The campaign is there under our name: adopted, and the build goes on to the end.
    t.w.ads.push_find_by_name(Ok(Some("cmp-1".into())));
    t.w.ads.push_find_by_name(Ok(None));
    t.w.ads.push_create_adset(Ok("set-1".into()));
    t.one_ad(0);
    for _ in 0..3 {
        t.w.ads.push_set_status(Ok(()));
    }
    watch_all(&t.w.d, t.w.f.ws, FIXED_NOW).await.unwrap();
    let built = t.get(c.id).await;
    assert_eq!(Ads::state(&built), CampaignState::InReview);
    assert_eq!(
        built.built.as_ref().unwrap().campaign_id.as_deref(),
        Some("cmp-1")
    );
    assert_eq!(
        t.calls(|c| matches!(c, ConnectorCall::CreateCampaign { .. })),
        1
    );

    // A step the provider refuses for good ends the build with what it said: the campaign waits
    // for a person, and nothing is activated.
    let t = ads_world().await;
    let c = t.open("refused", 50_000).await.unwrap();
    t.limits();
    t.w.ads.push_find_by_name(Ok(None));
    t.w.ads.push_create_campaign(Ok("cmp-1".into()));
    t.w.ads.push_find_by_name(Ok(None));
    t.w.ads
        .push_create_adset(Err(ConnectorError::permanent("the audience is too narrow")));
    let held = t
        .submit(&agent(&t.w), &c, "refused-plan", t.plan(vec![t.ad("Bir")]))
        .await
        .unwrap();
    assert_eq!(Ads::state(&held), CampaignState::Held);
    assert!(
        held.state
            .as_ref()
            .unwrap()
            .note
            .as_deref()
            .is_some_and(|n| n.starts_with("ad set: ")),
        "{:?}",
        held.state
    );
    assert!(t.statuses().is_empty());
    assert!(
        work::pending(&t.w.d, &t.w.ctx)
            .await
            .unwrap()
            .items
            .iter()
            .any(|i| matches!(i.kind, WorkKind::AdsCampaignHeld { campaign_id } if campaign_id == c.id))
    );
}

/// Review Focus 4: a stop in Bütçe while the build is half way: nothing is activated; let go
/// on, the build continues from where it was.
#[tokio::test]
async fn a_stop_half_way_activates_nothing_and_the_build_goes_on_when_it_is_lifted() {
    let t = ads_world().await;
    let c = t.open("half", 50_000).await.unwrap();
    t.limits();
    t.w.ads.push_find_by_name(Ok(None));
    t.w.ads.push_create_campaign(Ok("cmp-1".into()));
    t.w.ads.push_find_by_name(Ok(None));
    t.w.ads.push_create_adset(Ok("set-1".into()));
    t.w.ads
        .push_upload_image(Err(ConnectorError::transient("timeout")));
    let half = t
        .submit(&agent(&t.w), &c, "half-plan", t.plan(vec![t.ad("Bir")]))
        .await
        .unwrap();
    assert_eq!(Ads::state(&half), CampaignState::Building);
    assert_eq!(
        half.built.as_ref().unwrap().adset_id.as_deref(),
        Some("set-1")
    );

    let stop = spending::breakdown(&t.w.d, &t.w.ctx, Default::default())
        .await
        .unwrap()
        .stop;
    let stopped = spending::stop(
        &t.w.d,
        &t.w.ctx,
        input(json!({"scope":{"module":"ads"},"stopped":true,"expected_revision":stop.revision})),
    )
    .await
    .unwrap();
    assert_eq!(stopped.modules, ["ads"]);
    // Stopped: the campaign is paused by the budget, the build does not go on, nothing runs.
    watch_all(&t.w.d, t.w.f.ws, FIXED_NOW).await.unwrap();
    let paused = t.get(c.id).await;
    assert_eq!(Ads::state(&paused), CampaignState::Paused);
    assert_eq!(paused.stop.as_ref().unwrap().by, StopBy::Budget);
    assert!(t.statuses().is_empty());
    assert_eq!(
        t.calls(|c| matches!(c, ConnectorCall::UploadImage { .. })),
        1
    );
    // A person does not override the budget's stop on one campaign.
    let e = ads::campaign_resume(
        &t.w.d,
        &t.w.ctx,
        input(json!({"campaign_id":c.id,"expected_revision":paused.revision})),
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["reason"], "stopped_by_budget");

    // Let go on in Bütçe: the build continues with the image and activates.
    t.one_ad(0);
    for _ in 0..3 {
        t.w.ads.push_set_status(Ok(()));
    }
    spending::stop(
        &t.w.d,
        &t.w.ctx,
        input(
            json!({"scope":{"module":"ads"},"stopped":false,"expected_revision":stopped.revision}),
        ),
    )
    .await
    .unwrap();
    let live = t.get(c.id).await;
    assert_eq!(Ads::state(&live), CampaignState::InReview);
    assert!(live.stop.is_none());
    assert_eq!(
        t.calls(|c| matches!(c, ConnectorCall::CreateCampaign { .. })),
        1
    );
    assert_eq!(
        t.calls(|c| matches!(c, ConnectorCall::CreateAdset { .. })),
        1
    );
    assert_eq!(t.statuses().len(), 3);
}

/// Review Focus 6: the provider turns one of three ads down. The campaign is the agent's to
/// fix; the other two keep running; the fix replaces only that ad.
#[tokio::test]
async fn an_ad_the_provider_turns_down_is_replaced_alone_and_moves_are_kept_with_their_reasons() {
    let t = ads_world().await;
    let a = agent(&t.w);
    let c = t.running("three", 50_000, 3).await;
    let later = FIXED_NOW + Duration::hours(2);
    t.provider(
        &[
            ("ad-0", ProviderAdStatus::Active, None),
            (
                "ad-1",
                ProviderAdStatus::Disapproved,
                Some("The image contains too much text"),
            ),
            ("ad-2", ProviderAdStatus::Active, None),
        ],
        vec![],
    );
    watch_all(&t.w.d, t.w.f.ws, later).await.unwrap();
    let ctx = Ctx {
        now: later,
        ..t.w.ctx.clone()
    };
    let agent_later = Ctx {
        now: later,
        ..a.clone()
    };
    let rejected = ads::campaign_get(&t.w.d, &ctx, input(json!({"campaign_id":c.id})))
        .await
        .unwrap()
        .campaign;
    assert_eq!(Ads::state(&rejected), CampaignState::Rejected);
    let item = work::pending(&t.w.d, &agent_later)
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|i| matches!(i.kind, WorkKind::AdsCampaignPlan { .. }))
        .expect("the rejected campaign is the agent's work");
    assert!(
        matches!(&item.kind, WorkKind::AdsCampaignPlan { rejected: Some(why), .. }
        if why == "The image contains too much text")
    );
    let before = t.statuses().len();

    // The fix: the old ad is paused, a new creative and ad are built in its place and started.
    t.one_ad(1);
    t.w.ads.push_set_status(Ok(())); // the old ad, paused
    t.w.ads.push_set_status(Ok(())); // the new ad, started
    let fixed = ads::campaign_move(
        &t.w.d,
        &agent_later,
        input(json!({"campaign_id":c.id,"request_key":"fix-1",
            "move":{"kind":"fix_ad","ad":1,"with":t.ad("İki, yeniden"),
                    "reason":"Görseldeki yazıyı azalttım"}})),
    )
    .await
    .unwrap();
    let ads_now = &fixed.built.as_ref().unwrap().ads;
    assert_eq!(ads_now[1].generation, 1);
    assert_eq!(ads_now[1].replaced_ad_ids, ["ad-1"]);
    assert_eq!(ads_now[1].status, BuiltAdStatus::InReview);
    assert_eq!(
        (ads_now[0].ad_id.as_deref(), ads_now[2].ad_id.as_deref()),
        (Some("ad-0"), Some("ad-2"))
    );
    let after: Vec<_> = t.statuses().split_off(before);
    assert_eq!(
        after,
        [
            ("ad-1".to_owned(), AdStatus::Paused),
            ("ad-1".to_owned(), AdStatus::Active)
        ],
        "only the turned-down ad is touched (the scripted provider names the new ad ad-1 again)"
    );
    let names: Vec<String> =
        t.w.ads
            .calls()
            .into_iter()
            .filter_map(|c| match c {
                ConnectorCall::CreateAd { spec, .. } => Some(spec.name),
                _ => None,
            })
            .collect();
    assert_eq!(names.last().unwrap(), &format!("jeeta:{}:ad:1:1", c.id));
    assert_eq!(Ads::state(&fixed), CampaignState::InReview);

    // Other moves: pause and resume one ad, look and change nothing; each kept with its reason.
    t.w.ads.push_set_status(Ok(()));
    ads::campaign_move(
        &t.w.d,
        &agent_later,
        input(json!({"campaign_id":c.id,"request_key":"pause-0",
            "move":{"kind":"pause_ad","ad":0,"reason":"Tıklama getirmiyor"}})),
    )
    .await
    .unwrap();
    assert_eq!(
        t.statuses().last().unwrap(),
        &("ad-0".to_owned(), AdStatus::Paused)
    );
    let noted = ads::campaign_move(
        &t.w.d,
        &agent_later,
        input(json!({"campaign_id":c.id,"request_key":"none-1",
            "move":{"kind":"none","reason":"Yeterli veri yok"}})),
    )
    .await
    .unwrap();
    assert_eq!(
        noted
            .moves
            .iter()
            .map(|m| (m.kind, m.ad, m.outcome, m.reason.as_str()))
            .collect::<Vec<_>>(),
        [
            (
                MoveKind::FixAd,
                Some(1),
                MoveOutcome::Done,
                "Görseldeki yazıyı azalttım"
            ),
            (
                MoveKind::PauseAd,
                Some(0),
                MoveOutcome::Done,
                "Tıklama getirmiyor"
            ),
            (MoveKind::None, None, MoveOutcome::Done, "Yeterli veri yok"),
        ]
    );
    assert!(noted.built.as_ref().unwrap().ads[0].held);
    // The same move again changes nothing.
    let replay = ads::campaign_move(
        &t.w.d,
        &agent_later,
        input(json!({"campaign_id":c.id,"request_key":"none-1",
            "move":{"kind":"none","reason":"Yeterli veri yok"}})),
    )
    .await
    .unwrap();
    assert_eq!(replay.moves.len(), 3);
    // A new ad that does not hold is refused with its findings, and the refusal is kept.
    let mut wrong = t.ad("Yanlış");
    wrong["page"] = json!(t.account);
    let e = ads::campaign_move(
        &t.w.d,
        &agent_later,
        input(json!({"campaign_id":c.id,"request_key":"add-1",
            "move":{"kind":"add_ad","ad":wrong,"reason":"Bir seçenek daha"}})),
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["reason"], "move_refused");
    let kept = ads::campaign_get(&t.w.d, &ctx, input(json!({"campaign_id":c.id})))
        .await
        .unwrap()
        .campaign;
    assert_eq!(kept.moves.last().unwrap().outcome, MoveOutcome::Refused);
    assert_eq!(kept.plan.as_ref().unwrap().ads.len(), 3);
    assert_eq!(
        e.details["findings"][0]["reason"],
        "not_a_live_facebook_page"
    );
}

#[tokio::test]
async fn a_campaign_is_stopped_let_go_on_and_ended_and_the_budget_ends_it_too() {
    let t = ads_world().await;
    let a = agent(&t.w);
    let c = t.running("run", 50_000, 1).await;
    let decide = |c: &AdCampaign, reason: Option<&str>| json!({"campaign_id":c.id,"expected_revision":c.revision,"reason":reason});
    // An agent may stop what runs, with why; the provider pauses it at once.
    let e = ads::campaign_pause(&t.w.d, &a, input(decide(&c, None)))
        .await
        .unwrap_err();
    assert_eq!(e.details["field"], "reason");
    t.w.ads.push_set_status(Ok(()));
    let paused = ads::campaign_pause(&t.w.d, &a, input(decide(&c, Some("Sonuç gelmiyor"))))
        .await
        .unwrap();
    assert_eq!(Ads::state(&paused), CampaignState::Paused);
    assert_eq!(paused.stop.as_ref().unwrap().by, StopBy::Agent);
    assert!(paused.built.as_ref().unwrap().provider_paused);
    assert_eq!(
        t.statuses().last().unwrap(),
        &("cmp-1".to_owned(), AdStatus::Paused)
    );
    // Only a person lets it go on.
    let e = ads::campaign_resume(&t.w.d, &a, input(decide(&paused, None)))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden, "{e:?}");
    t.w.ads.push_set_status(Ok(()));
    let resumed = ads::campaign_resume(&t.w.d, &t.w.ctx, input(decide(&paused, None)))
        .await
        .unwrap();
    assert!(resumed.stop.is_none());
    assert!(!resumed.built.as_ref().unwrap().provider_paused);
    assert_eq!(
        t.statuses().last().unwrap(),
        &("cmp-1".to_owned(), AdStatus::Active)
    );

    // The general ad budget's period is used up by spend elsewhere: every campaign stops, and
    // goes on by itself in the next period (B31).
    let general = budget::list_items(&t.w.d, &t.w.ctx).await.unwrap()[0]
        .item
        .id;
    budget::record_spend(&t.w.d, &t.w.ctx, general, 100_000, None)
        .await
        .unwrap();
    t.w.ads.push_set_status(Ok(()));
    // The same pass reads the campaign for the first time: nothing spent yet.
    t.provider(&[("ad-0", ProviderAdStatus::Active, None)], vec![]);
    watch_all(&t.w.d, t.w.f.ws, FIXED_NOW + Duration::minutes(1))
        .await
        .unwrap();
    let held = t.get(c.id).await;
    assert_eq!(
        held.stop.as_ref().map(|s| (s.by, s.reason.as_str())),
        Some((StopBy::Budget, "budget_exhausted"))
    );
    assert_eq!(
        t.statuses().last().unwrap(),
        &("cmp-1".to_owned(), AdStatus::Paused)
    );
    let next_month = FIXED_NOW + Duration::days(12);
    t.w.ads.push_set_status(Ok(()));
    // Its end date (seven days after its start) has passed by then: read, it ends.
    t.provider(
        &[("ad-0", ProviderAdStatus::Active, None)],
        vec![day("ad-0", 1, 4_000, Some(9))],
    );
    t.w.ads.push_set_status(Ok(()));
    watch_all(&t.w.d, t.w.f.ws, next_month).await.unwrap();
    let ctx = Ctx {
        now: next_month,
        ..t.w.ctx.clone()
    };
    let ended = ads::campaign_get(&t.w.d, &ctx, input(json!({"campaign_id":c.id})))
        .await
        .unwrap()
        .campaign;
    assert_eq!(Ads::state(&ended), CampaignState::Ended);
    assert_eq!(ended.ended.as_ref().unwrap().reason, EndReason::EndDate);
    assert_eq!(ended.totals.as_ref().unwrap().spent_minor, 4_000);
    // What it brought is the ads module's own result: the ad's finished day and the whole
    // campaign, each once, for the modules that take results.
    let produced = flow::records(
        &t.w.d,
        &ctx,
        flow::RecordsInput {
            module_id: "ads".into(),
            view: flow::RecordsView::Produced,
            limit: None,
            topic: None,
        },
    )
    .await
    .unwrap()
    .records;
    let results: Vec<&Value> = produced
        .iter()
        .filter(|r| r.kind == "result")
        .map(|r| &r.data)
        .collect();
    assert_eq!(results.len(), 2, "{results:?}");
    let total = results.iter().find(|d| d["scope"] == "campaign").unwrap();
    assert_eq!(total["campaign_id"], json!(c.id));
    assert_eq!(total["metrics"]["spent_minor"], 4_000);
    assert_eq!(total["metrics"]["results"], 9);
    assert_eq!(total["metrics"]["cost_per_result_minor"], 444);
    assert!(
        total["metrics"].get("clicks").is_none(),
        "an unknown number is absent"
    );
    let one = results.iter().find(|d| d["scope"] == "ad").unwrap();
    assert_eq!(one["ad_id"], "ad-0");
    assert_eq!(one["window"], "day");
    let read_day = (FIXED_NOW + Duration::days(1)).date().to_string();
    assert_eq!(one["from"], read_day);
    assert_eq!(one["to"], read_day);
    let read = one["measured_at"]
        .as_str()
        .expect("a moment, as every date");
    assert!(
        time::OffsetDateTime::parse(read, &time::format_description::well_known::Rfc3339).is_ok(),
        "{read}"
    );
    assert_eq!(
        t.statuses().last().unwrap(),
        &("cmp-1".to_owned(), AdStatus::Paused)
    );
    // Over, it holds nothing; it cannot be stopped or changed any more.
    let e = ads::campaign_pause(&t.w.d, &ctx, input(decide(&ended, Some("x"))))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "not_running");
    // Read again, nothing is put down twice.
    t.provider(
        &[("ad-0", ProviderAdStatus::Paused, None)],
        vec![day("ad-0", 1, 4_000, Some(9))],
    );
    watch_all(&t.w.d, t.w.f.ws, next_month + Duration::hours(2))
        .await
        .unwrap();
    let again = flow::records(
        &t.w.d,
        &ctx,
        flow::RecordsInput {
            module_id: "ads".into(),
            view: flow::RecordsView::Produced,
            limit: None,
            topic: None,
        },
    )
    .await
    .unwrap()
    .records;
    assert_eq!(again.iter().filter(|r| r.kind == "result").count(), 2);

    // A campaign whose budget is spent ends as soon as the provider says so.
    let t = ads_world().await;
    let c = t.running("spent", 5_000, 1).await;
    t.provider(
        &[("ad-0", ProviderAdStatus::Active, None)],
        vec![day("ad-0", 0, 5_000, None)],
    );
    t.w.ads.push_set_status(Ok(()));
    watch_all(&t.w.d, t.w.f.ws, FIXED_NOW + Duration::hours(2))
        .await
        .unwrap();
    let ctx = Ctx {
        now: FIXED_NOW + Duration::hours(2),
        ..t.w.ctx.clone()
    };
    let ended = ads::campaign_get(&t.w.d, &ctx, input(json!({"campaign_id":c.id})))
        .await
        .unwrap()
        .campaign;
    assert_eq!(ended.ended.as_ref().unwrap().reason, EndReason::BudgetSpent);
    let _ = FixedClock(FIXED_NOW);
}

/// Kurallar's ad budget (design 2026-11-19 §4.6.2, journey `lowering_the_ad_budget_stops_what_
/// reached_it`): a campaign runs, 3.200 is spent this month; the owner lowers the budget to 3.000
/// and the same save stops it; a new campaign of 500 is refused; an agent raising the general
/// ad budget back up is refused.
#[tokio::test]
async fn lowering_the_ad_budget_stops_what_reached_it() {
    let t = ads_world().await;
    let c = t.running("run", 50_000, 1).await;
    seed::ensure(&t.w.d, &t.w.ctx).await.unwrap();
    let general = budget::list_items(&t.w.d, &t.w.ctx).await.unwrap()[0]
        .item
        .id;
    budget::record_spend(&t.w.d, &t.w.ctx, general, 3_200, None)
        .await
        .unwrap();
    let s = {
        let mut r = t.w.uow.tenant(t.w.f.ws).await.unwrap();
        r.knowledge().settings().await.unwrap().unwrap()
    };
    assert_eq!(s.ad_cap.as_ref().map(|c| c.amount_minor), Some(100_000));
    // What the watch the save runs meets at the provider.
    t.w.ads.push_set_status(Ok(()));
    t.provider(&[("ad-0", ProviderAdStatus::Active, None)], vec![]);
    let out = rules::rules_save(
        &t.w.d,
        &t.w.ctx,
        rules::RulesInput {
            expected_revision: s.rules_revision,
            prohibitions: s.prohibitions.clone(),
            ad_budget: Some(jt_knowledge::CapInput {
                amount_minor: 3_000,
                period: None,
            }),
            message_budget: None,
            post_approval: s.post_approval,
            post_approval_accounts: None,
            auto_reply: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(out.stopped_campaigns, 1);
    let held = t.get(c.id).await;
    assert_eq!(
        held.stop.as_ref().map(|s| (s.by, s.reason.as_str())),
        Some((StopBy::Budget, "budget_exhausted"))
    );
    assert!(
        t.open("more", 500).await.is_err(),
        "nothing is left this month"
    );
    let e = budget::update_item(
        &t.w.d,
        &agent(&t.w),
        general,
        input(json!({ "cap": 100_000 })),
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["reason"], "above_rules_cap");
    assert_eq!(e.details["cap"], 3_000);
}

#[tokio::test]
async fn an_ended_campaign_is_followed_until_the_provider_is_quiet_and_its_last_spend_is_read() {
    let t = ads_world().await;
    let c = t.running("end", 50_000, 1).await;
    // A person ends it while the provider does not answer (nothing is scripted for the pause):
    // it is over here, and the provider's pause is still owed.
    let ended = ads::campaign_end(
        &t.w.d,
        &t.w.ctx,
        input(json!({"campaign_id":c.id,"expected_revision":c.revision,"reason":null})),
    )
    .await
    .unwrap();
    assert_eq!(Ads::state(&ended), CampaignState::Ended);
    assert_eq!(
        ended.state.as_ref().unwrap().note.as_deref(),
        Some("provider_still_running")
    );
    assert!(!ended.built.as_ref().unwrap().provider_paused);
    // Until the provider confirms, what is left of it stays held: the provider may still spend
    // it, so another campaign cannot take it.
    let e = t.open("second", 60_000).await.unwrap_err();
    assert_eq!(e.details["reason"], "above_general_budget", "{e:?}");
    assert_eq!(e.details["left"], 50_000);

    // The watch tries the pause again, and reads what the provider reports as spent up to the
    // end: the hours since the last read are not lost.
    t.w.ads.push_set_status(Ok(()));
    t.provider(
        &[("ad-0", ProviderAdStatus::Paused, None)],
        vec![day("ad-0", 0, 3_000, Some(2))],
    );
    watch_all(&t.w.d, t.w.f.ws, FIXED_NOW + Duration::minutes(5))
        .await
        .unwrap();
    let quiet = t.get(c.id).await;
    assert!(quiet.built.as_ref().unwrap().provider_paused);
    assert_eq!(quiet.state.as_ref().unwrap().note, None);
    assert_eq!(
        t.statuses().last().unwrap(),
        &("cmp-1".to_owned(), AdStatus::Paused)
    );
    // It keeps the end a person gave it, and its spend is in the budget.
    assert_eq!(quiet.ended.as_ref().unwrap().reason, EndReason::Person);
    assert_eq!(quiet.ended.as_ref().unwrap().at, FIXED_NOW);
    assert_eq!(quiet.totals.as_ref().unwrap().spent_minor, 3_000);
    let general = &budget::list_items(&t.w.d, &t.w.ctx).await.unwrap()[0];
    assert_eq!(general.spent_in_period, 3_000);
    // Quiet at the provider, the rest of its budget is free again.
    t.open("second", 60_000).await.unwrap();

    // What the provider reports late is still read, an hour apart, for two days.
    t.provider(
        &[("ad-0", ProviderAdStatus::Paused, None)],
        vec![day("ad-0", 0, 3_400, Some(2))],
    );
    watch_all(&t.w.d, t.w.f.ws, FIXED_NOW + Duration::hours(2))
        .await
        .unwrap();
    assert_eq!(
        t.get(c.id).await.totals.as_ref().unwrap().spent_minor,
        3_400
    );
    assert_eq!(
        budget::list_items(&t.w.d, &t.w.ctx).await.unwrap()[0].spent_in_period,
        3_400
    );
    // After that it is left alone: nothing is asked of the provider (an unscripted read fails
    // the test).
    let before = t.w.ads.calls().len();
    watch_all(&t.w.d, t.w.f.ws, FIXED_NOW + Duration::hours(49))
        .await
        .unwrap();
    assert_eq!(t.w.ads.calls().len(), before);
}

#[tokio::test]
async fn campaigns_stop_at_the_provider_while_the_ads_module_is_removed() {
    let t = ads_world().await;
    let c = t.running("module", 50_000, 1).await;
    // Removing the module pauses what Jeeta built: nobody would look at it. (The same pass
    // reads the campaign for the first time.)
    t.w.ads.push_set_status(Ok(()));
    t.provider(&[("ad-0", ProviderAdStatus::Paused, None)], vec![]);
    modules::remove(&t.w.d, &t.w.ctx, modules::ADS)
        .await
        .unwrap();
    let stored = {
        let mut r = t.w.d.uow.tenant(t.w.f.ws).await.unwrap();
        r.ads().get_campaign(c.id).await.unwrap().unwrap()
    };
    assert_eq!(
        stored.stop.as_ref().map(|s| (s.by, s.reason.as_str())),
        Some((StopBy::Budget, "module_removed"))
    );
    assert!(stored.built.as_ref().unwrap().provider_paused);
    assert_eq!(
        t.statuses().last().unwrap(),
        &("cmp-1".to_owned(), AdStatus::Paused)
    );
    // Installed again, the campaign goes on by itself.
    t.w.ads.push_set_status(Ok(()));
    modules::install(&t.w.d, &t.w.ctx, modules::ADS, Default::default())
        .await
        .unwrap();
    let back = t.get(c.id).await;
    assert!(back.stop.is_none());
    assert!(!back.built.as_ref().unwrap().provider_paused);
    assert_eq!(
        t.statuses().last().unwrap(),
        &("cmp-1".to_owned(), AdStatus::Active)
    );
}

async fn workspace_status(t: &Ads, status: WorkspaceStatus) {
    let mut r = t.w.uow.platform().await.unwrap();
    r.workspace_set_status(
        t.w.f.ws,
        status,
        "test status transition",
        &Actor::System {
            component: "test".into(),
        },
    )
    .await
    .unwrap();
    r.commit().await.unwrap();
}

#[tokio::test]
async fn campaigns_stop_at_the_provider_while_the_workspace_is_not_active() {
    let t = ads_world().await;
    let c = t.running("inactive", 50_000, 1).await;
    for inactive in [WorkspaceStatus::Suspended, WorkspaceStatus::PendingPayment] {
        // The workspace is not active: its panel is closed, nobody could stop the ads. The
        // control job, which does nothing else there, pauses what Jeeta built.
        workspace_status(&t, inactive).await;
        t.w.ads.push_set_status(Ok(()));
        if inactive == WorkspaceStatus::Suspended {
            // The first pass reads the campaign for the first time.
            t.provider(&[("ad-0", ProviderAdStatus::Paused, None)], vec![]);
        }
        let report = jobs::run_studio_control(&t.w.d).await;
        assert_eq!((report.failed, report.touched), (0, 1), "{inactive:?}");
        let stored = {
            let mut r = t.w.d.uow.tenant(t.w.f.ws).await.unwrap();
            r.ads().get_campaign(c.id).await.unwrap().unwrap()
        };
        assert_eq!(
            stored.stop.as_ref().map(|s| (s.by, s.reason.as_str())),
            Some((StopBy::Budget, "workspace_inactive")),
            "{inactive:?}"
        );
        assert!(stored.built.as_ref().unwrap().provider_paused);
        assert_eq!(
            t.statuses().last().unwrap(),
            &("cmp-1".to_owned(), AdStatus::Paused)
        );
        // Paused and recorded, a further pass changes nothing and asks the provider nothing.
        let calls = t.w.ads.calls().len();
        let again = jobs::run_studio_control(&t.w.d).await;
        assert_eq!((again.failed, again.touched, again.changed), (0, 0, 0));
        assert_eq!(t.w.ads.calls().len(), calls);

        // Active again, the campaign goes on by itself.
        workspace_status(&t, WorkspaceStatus::Active).await;
        t.w.ads.push_set_status(Ok(()));
        watch_all(&t.w.d, t.w.f.ws, FIXED_NOW).await.unwrap();
        let back = t.get(c.id).await;
        assert!(back.stop.is_none(), "{inactive:?}");
        assert!(!back.built.as_ref().unwrap().provider_paused);
        assert_eq!(
            t.statuses().last().unwrap(),
            &("cmp-1".to_owned(), AdStatus::Active)
        );
    }
}

#[tokio::test]
async fn three_refused_plans_hand_the_campaign_to_a_person() {
    let t = ads_world().await;
    let a = agent(&t.w);
    let mut c = t.open("three", 50_000).await.unwrap();
    for n in 1..=3u8 {
        let mut bad = t.plan(vec![t.ad("a")]);
        bad["audience"]["countries"] = json!(["FR"]);
        t.limits();
        let e = t
            .submit(&a, &c, &format!("bad-{n}"), bad)
            .await
            .unwrap_err();
        assert_eq!(e.details["refused"], n);
        c = t.get(c.id).await;
        // The claim stays the agent's until the third refusal, and is released for the next try.
        if n < 3 {
            let token_free = ads::campaign_claim(
                &t.w.d,
                &a,
                input(json!({"campaign_id":c.id,"expected_revision":c.revision})),
            )
            .await;
            assert!(token_free.is_err(), "the campaign is still claimed");
            let mut r = t.w.uow.tenant(t.w.f.ws).await.unwrap();
            let mut stored = r.ads().lock_campaign(c.id).await.unwrap().unwrap();
            stored.claim = None;
            stored.revision += 1;
            r.ads()
                .save_campaign(stored, Some(c.revision), None)
                .await
                .unwrap();
            r.commit().await.unwrap();
            c = t.get(c.id).await;
        }
    }
    assert_eq!(Ads::state(&c), CampaignState::Held);
    assert!(c.refusal.is_some());
    assert!(
        !work::pending(&t.w.d, &a)
            .await
            .unwrap()
            .items
            .iter()
            .any(|i| matches!(i.kind, WorkKind::AdsCampaignPlan { .. }))
    );
    assert!(
        work::pending(&t.w.d, &t.w.ctx)
            .await
            .unwrap()
            .items
            .iter()
            .any(|i| matches!(i.kind, WorkKind::AdsCampaignHeld { .. }))
    );
}

#[tokio::test]
async fn a_plan_on_an_ad_account_that_may_only_be_read_names_the_missing_permission() {
    let t = ads_world().await;
    let a = agent(&t.w);
    let finding = |e: &jt_app::error::AppError| {
        assert_eq!(e.details["reason"], "plan_refused", "{e:?}");
        e.details["findings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["field"] == "ad_account")
            .cloned()
            .expect("the ad account is what holds the plan")
    };

    // An ad account whose grant only reads: what Meta gives when the sign-in leaves
    // `ads_management` out. The refusal says so, so that a person knows what to allow.
    let read_only = connection(&t.w, "meta_ads", "act_10", &["ads_read"]).await;
    let c = t.open("read-only", 30_000).await.unwrap();
    let mut plan = t.plan(vec![t.ad("a")]);
    plan["ad_account"] = json!(read_only);
    let e = t.submit(&a, &c, "read-only", plan).await.unwrap_err();
    assert_eq!(
        finding(&e),
        json!({"field":"ad_account","reason":"credential_scope_missing",
            "needs":["ads_management"]})
    );
    assert!(t.calls(|c| matches!(c, ConnectorCall::CreateCampaign { .. })) == 0);

    // Something that is no ad account at all is still just that.
    let c = t.open("no-account", 30_000).await.unwrap();
    let mut plan = t.plan(vec![t.ad("a")]);
    plan["ad_account"] = json!(t.page);
    let e = t.submit(&a, &c, "no-account", plan).await.unwrap_err();
    assert_eq!(
        finding(&e),
        json!({"field":"ad_account","reason":"not_a_usable_ad_account"})
    );
}

#[tokio::test]
async fn the_list_carries_what_a_row_shows_and_the_campaign_itself_the_rest() {
    let t = ads_world().await;
    let c = t.running("list", 60_000, 2).await;
    let list = ads::campaigns_list(&t.w.d, &t.w.ctx, input(json!({})))
        .await
        .unwrap();
    let row = serde_json::to_value(&list.campaigns[0]).unwrap();
    assert_eq!(row["id"], json!(c.id));
    assert_eq!(row["budget_minor"], 60_000);
    assert!(row["state"]["state"].is_string() && row["totals"]["spent_minor"].is_number());
    let keys = |v: &serde_json::Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&row["plan"]), ["placements", "summary"]);
    assert!(row.get("moves").is_none() && row.get("results").is_none());
    assert_eq!(t.get(c.id).await.plan.unwrap().ads.len(), 2);
}

#[tokio::test]
async fn campaign_store_contract() {
    let t = ads_world().await;
    let other = jt_testkit::studio_contract::ready(&t.w.uow).await;
    jt_testkit::ads_contract::exercise(&t.w.uow, t.w.f.ws, other.ws).await;
}

// ---------------------------------------------------------------------------------------------
// Other ad platforms (design 2026-11-11): the campaign is the same, the plan is the platform's.
// ---------------------------------------------------------------------------------------------

const ADWORDS: &str = "https://www.googleapis.com/auth/adwords";

/// The ads world with a Google Ads account beside the Meta one, and Google's scripted adapter.
struct Search {
    t: Ads,
    google: Arc<ScriptedConnector>,
    account: CapabilityId,
}

async fn search_world() -> Search {
    let mut t = ads_world().await;
    let google = Arc::new(ScriptedConnector::new(Provider::Google));
    t.w.d.connectors = Arc::new(
        ScriptedRegistry::new()
            .with_connector(t.w.ads.clone())
            .with_connector(google.clone()),
    );
    let account = connection(&t.w, "google_ads", "1234567890", &[ADWORDS]).await;
    Search { t, google, account }
}

impl Search {
    fn ad(&self, name: &str) -> Value {
        json!({"name":name,
            "headlines":["Yeni sezon kayıtları","Kayıtlar açıldı","Hemen kayıt ol"],
            "descriptions":["Yeni sezon başlıyor, yerini ayırt.","Kayıt birkaç dakika sürer."],
            "hypothesis_id":self.t.w.f.slot.chain.hypothesis_id})
    }

    fn plan(&self, ads: Vec<Value>) -> Value {
        json!({"ad_account":self.account,"result":"link_click",
            "destination":{"kind":"website","url":"https://ornek.example/kayit"},
            "audience":{"countries":["TR"]},
            "keywords":["yeni sezon kayıt","kurs kayıt"],
            "end_at":at(FIXED_NOW + Duration::days(7)),
            "ads":ads,"summary":"Kayıt arayanlara metin reklamı",
            "audience_summary":"Türkiye'de kayıt arayanlar"})
    }

    fn limits(&self, min_total: i64) {
        self.google.push_account_limits(Ok(AdAccountLimits {
            currency: "TRY".into(),
            minor_unit_exponent: 2,
            timezone: "Europe/Istanbul".into(),
            min_daily_budget_minor: 0,
            min_total_budget_minor: min_total,
        }));
    }

    fn calls(&self, pick: impl Fn(&ConnectorCall) -> bool) -> usize {
        self.google.calls().iter().filter(|c| pick(c)).count()
    }
}

/// What a malformed plan names: its field and why.
fn refused_field(e: &jt_app::error::AppError) -> (String, String) {
    assert_eq!(e.code, ErrorCode::Validation, "{e:?}");
    (
        e.details["field"].as_str().unwrap().to_owned(),
        e.details["reason"].as_str().unwrap().to_owned(),
    )
}

/// Review Focus 2 of plan 2026-11-11: a field the platform of the plan's ad account does not
/// take is refused naming the field, on either platform, and counts for nothing.
#[tokio::test]
async fn a_plan_carries_only_what_its_platform_takes() {
    let s = search_world().await;
    let a = agent(&s.t.w);
    let c = s.t.open("search", 50_000).await.unwrap();
    let claim = ads::campaign_claim(
        &s.t.w.d,
        &a,
        input(json!({"campaign_id":c.id,"expected_revision":c.revision})),
    )
    .await
    .unwrap();
    let submit = |key: &str, plan: Value| {
        let d = &s.t.w.d;
        let a = &a;
        let body = json!({"campaign_id":c.id,"claim_token":claim.claim_token,
            "request_key":key,"plan":plan});
        async move { ads::plan_submit(d, a, input(body)).await }
    };
    let not_taken = "field_not_for_this_platform";

    // A search ad is its headlines and descriptions: it has no image, no page, no texts of an
    // image ad and no call to action. What Google takes on its other campaign types only is
    // refused as not for a search campaign.
    let other_type = "not_for_this_campaign_type";
    for (field, value, reason) in [
        ("primary_text", json!("Yeni sezon başlıyor"), not_taken),
        ("headline", json!("Kayıtlar açık"), other_type),
        ("description", json!("Kısa açıklama"), other_type),
        ("call_to_action", json!("LEARN_MORE"), other_type),
        ("material_ids", json!([s.t.image]), other_type),
        ("business_name", json!("Figurunica"), other_type),
        ("long_headlines", json!(["Uzun başlık"]), other_type),
        ("page", json!(s.t.page), not_taken),
        ("instagram", json!(s.t.page), not_taken),
    ] {
        let mut plan = s.plan(vec![s.ad("a")]);
        plan["ads"][0][field] = value;
        let e = submit(&format!("g-{field}"), plan).await.unwrap_err();
        assert_eq!(
            refused_field(&e),
            (format!("ads[0].{field}"), reason.to_owned()),
            "{field}"
        );
    }
    // How many headlines, how long, none twice.
    let headlines = |list: Value| {
        let mut plan = s.plan(vec![s.ad("a")]);
        plan["ads"][0]["headlines"] = list;
        plan
    };
    let e = submit("g-two", headlines(json!(["Bir", "İki"])))
        .await
        .unwrap_err();
    assert_eq!(
        refused_field(&e),
        ("ads[0].headlines".into(), "3_to_15_items".into())
    );
    let e = submit(
        "g-long",
        headlines(json!(["a".repeat(31), "İki başlık", "Üç başlık"])),
    )
    .await
    .unwrap_err();
    assert_eq!(
        refused_field(&e),
        ("ads[0].headlines[0]".into(), "1_to_30_characters".into())
    );
    let e = submit("g-twice", headlines(json!(["Bir", "İki", "bir "])))
        .await
        .unwrap_err();
    assert_eq!(
        refused_field(&e),
        ("ads[0].headlines[2]".into(), "given_twice".into())
    );
    // The plan itself: its searches, and no audience or placement Google's search ads lack.
    let changed = |path: &[&str], value: Value| {
        let mut plan = s.plan(vec![s.ad("a")]);
        let mut at = &mut plan;
        for key in &path[..path.len() - 1] {
            at = &mut at[*key];
        }
        at[path[path.len() - 1]] = value;
        plan
    };
    for (path, value, field, reason) in [
        (
            vec!["placements"],
            json!({"platforms":["youtube_shorts"]}),
            "placements",
            "not_for_this_campaign_type",
        ),
        (
            vec!["keywords"],
            json!(["bir iki üç dört beş altı yedi sekiz dokuz on onbir"]),
            "keywords[0]",
            "at_most_10_words_on_one_line",
        ),
        (
            vec!["audience", "age_min"],
            json!(25),
            "audience.age_min",
            not_taken,
        ),
        (
            vec!["audience", "genders"],
            json!([2]),
            "audience.genders",
            not_taken,
        ),
        (
            vec!["audience", "cities"],
            json!(["Ankara"]),
            "audience.cities",
            not_taken,
        ),
        // Google's placements are Demand Gen's channels: Meta's are none of them.
        (
            vec!["placements"],
            json!({"platforms":["facebook"]}),
            "placements.platforms",
            "a_listed_platform",
        ),
    ] {
        let key = format!("g-{field}-{reason}");
        let e = submit(&key, changed(&path, value)).await.unwrap_err();
        assert_eq!(
            refused_field(&e),
            (field.to_owned(), reason.to_owned()),
            "{field}"
        );
    }
    // A search campaign named as one needs its searches; without them and unnamed, the plan is
    // a Demand Gen campaign, whose ads need a business name.
    let mut bare = s.plan(vec![s.ad("a")]);
    bare["keywords"] = json!([]);
    bare["campaign_type"] = json!("search");
    let e = submit("g-no-keywords", bare.clone()).await.unwrap_err();
    assert_eq!(
        refused_field(&e),
        ("keywords".into(), "1_to_20_items".into())
    );
    bare["campaign_type"] = Value::Null;
    let e = submit("g-demand-gen", bare).await.unwrap_err();
    assert_eq!(
        refused_field(&e),
        (
            "ads[0].business_name".into(),
            "required_for_this_campaign_type".into()
        )
    );
    let mut broad = s.plan(vec![s.ad("a")]);
    broad["audience"]["broad"] = json!(true);
    let e = submit("g-broad", broad).await.unwrap_err();
    assert_eq!(
        refused_field(&e),
        ("audience.broad".into(), not_taken.into())
    );
    let mut form = s.plan(vec![s.ad("a")]);
    form["result"] = json!("lead_form");
    form["destination"] = json!({"kind":"lead_form","page":s.t.page,"name":"Form",
        "questions":["EMAIL"],"privacy_policy_url":"https://ornek.example/gizlilik",
        "thank_you_url":"https://ornek.example/tesekkur"});
    let e = submit("g-form", form).await.unwrap_err();
    assert_eq!(refused_field(&e), ("result".into(), not_taken.into()));

    // The other way round: a Meta ad takes no search headlines and no keywords, and needs the
    // page it speaks as.
    let mut meta = s.t.plan(vec![s.t.ad("a")]);
    meta["keywords"] = json!(["kurs kayıt"]);
    let e = submit("m-keywords", meta).await.unwrap_err();
    assert_eq!(refused_field(&e), ("keywords".into(), not_taken.into()));
    let mut meta = s.t.plan(vec![s.t.ad("a")]);
    meta["ads"][0]["headlines"] = json!(["Bir", "İki", "Üç"]);
    let e = submit("m-headlines", meta).await.unwrap_err();
    assert_eq!(
        refused_field(&e),
        ("ads[0].headlines".into(), not_taken.into())
    );
    // Google knows an ad only by what it says: two ads of a plan may not say the same.
    let e = submit("g-same", s.plan(vec![s.ad("a"), s.ad("b")]))
        .await
        .unwrap_err();
    assert_eq!(
        refused_field(&e),
        ("ads[1]".into(), "same_as_another_ad".into())
    );
    let mut meta = s.t.plan(vec![s.t.ad("a")]);
    meta["ads"][0]
        .as_object_mut()
        .unwrap()
        .remove("page")
        .unwrap();
    let e = submit("m-page", meta).await.unwrap_err();
    assert_eq!(
        refused_field(&e),
        ("ads[0].page".into(), "required_on_this_platform".into())
    );

    // None of it counted, and nothing was asked of either provider.
    assert_eq!(s.t.get(c.id).await.refused, 0);
    assert!(s.google.calls().is_empty() && s.t.w.ads.calls().is_empty());
}

/// A search campaign from its plan to a running ad: what the platform's own limits refuse is a
/// finding, the build has no image step, the specs carry what a search campaign is made of, and
/// an ad that is held but still runs at the provider is paused again by the watch.
#[tokio::test]
async fn a_search_campaign_is_planned_built_without_an_image_and_watched() {
    let s = search_world().await;
    let a = agent(&s.t.w);
    let c = s.t.open("search", 50_000).await.unwrap();
    let finding = |e: &jt_app::error::AppError, field: &str| {
        assert_eq!(e.details["reason"], "plan_refused", "{e:?}");
        e.details["findings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["field"] == field)
            .cloned()
            .unwrap_or_else(|| panic!("no finding on {field}: {e:?}"))
    };

    // One claim carries the agent through its refused plans to the one that holds.
    let claim = ads::campaign_claim(
        &s.t.w.d,
        &a,
        input(json!({"campaign_id":c.id,"expected_revision":c.revision})),
    )
    .await
    .unwrap();
    let submit = |key: &str, plan: Value| {
        let d = &s.t.w.d;
        let a = &a;
        let body = json!({"campaign_id":c.id,"claim_token":claim.claim_token,
            "request_key":key,"plan":plan});
        async move { ads::plan_submit(d, a, input(body)).await }
    };

    // Google runs a campaign with a total budget for three days at least.
    let mut short = s.plan(vec![s.ad("a")]);
    short["end_at"] = json!(at(FIXED_NOW + Duration::days(2)));
    s.limits(0);
    let e = submit("short", short).await.unwrap_err();
    assert_eq!(
        finding(&e, "end_at"),
        json!({"field":"end_at","reason":"duration_not_supported",
            "least_hours":72,"most_days":89})
    );
    // And the account's own least total is a finding too.
    s.limits(60_000);
    let e = submit("small", s.plan(vec![s.ad("a")])).await.unwrap_err();
    assert_eq!(
        finding(&e, "budget_minor"),
        json!({"field":"budget_minor","reason":"below_the_accounts_minimum","least":60_000})
    );
    assert_eq!(s.t.get(c.id).await.refused, 2);
    assert_eq!(
        s.calls(|c| matches!(c, ConnectorCall::CreateCampaign { .. })),
        0
    );

    // The plan that holds: campaign, ad group, then each ad; no image is uploaded.
    s.limits(0);
    let x = &s.google;
    x.push_find_by_name(Ok(None));
    x.push_create_campaign(Ok("g-cmp".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_adset(Ok("g-grp".into()));
    for i in 0..2 {
        x.push_find_by_name(Ok(None));
        x.push_create_creative(Ok("inline".into()));
        x.push_find_by_name(Ok(None));
        x.push_create_ad(Ok(format!("g-ad-{i}")));
    }
    for _ in 0..4 {
        x.push_set_status(Ok(()));
    }
    let mut second = s.ad("İki");
    second["headlines"] = json!(["Kayıt için son hafta", "Yerini şimdi ayırt", "Kayıt ol"]);
    let built = submit("good", s.plan(vec![s.ad("Bir"), second.clone()]))
        .await
        .unwrap();
    assert_eq!(Ads::state(&built), CampaignState::InReview);
    let b = built.built.as_ref().unwrap();
    assert_eq!(b.platform, AdsPlatform::Google);
    assert_eq!(b.campaign_id.as_deref(), Some("g-cmp"));
    assert_eq!(b.adset_id.as_deref(), Some("g-grp"));
    assert!(b.ads.iter().all(|ad| ad.image_hash.is_none()));
    assert!(b.activated_at.is_some());
    assert_eq!(
        s.calls(|c| matches!(c, ConnectorCall::UploadImage { .. })),
        0
    );
    assert!(s.t.w.ads.calls().is_empty(), "nothing is asked of Meta");
    let calls = s.google.calls();
    // The campaign carries the total budget and the time it runs.
    let campaign = calls
        .iter()
        .find_map(|c| match c {
            ConnectorCall::CreateCampaign { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(campaign.lifetime_budget_minor, 50_000);
    assert_eq!(campaign.start_at, FIXED_NOW);
    assert_eq!(campaign.end_at, FIXED_NOW + Duration::days(7));
    // The level under it carries the searches, the country and the budget once more.
    let group = calls
        .iter()
        .find_map(|c| match c {
            ConnectorCall::CreateAdset { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(group.campaign_id, "g-cmp");
    assert_eq!(group.keywords, ["yeni sezon kayıt", "kurs kayıt"]);
    assert_eq!(group.budget_minor, 50_000);
    assert_eq!(group.audience.countries, ["TR"]);
    assert_eq!((group.audience.age_min, group.audience.age_max), (18, 65));
    // The ad carries its own content: headlines and descriptions, no page, no image, no call
    // to action; and the ad step is handed the same creative.
    let ad = calls
        .iter()
        .find_map(|c| match c {
            ConnectorCall::CreateAd { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(ad.adset_id, "g-grp");
    assert_eq!(ad.creative_id, "inline");
    assert_eq!(ad.creative.headlines.len(), 3);
    assert_eq!(ad.creative.descriptions.len(), 2);
    assert_eq!(ad.creative.identity_id, None);
    assert_eq!(ad.creative.image, None);
    assert_eq!(ad.creative.call_to_action, None);
    assert!(ad.creative.primary_text.is_empty());
    // Activated last: the ads, the ad group, the campaign.
    let statuses: Vec<(String, AdStatus)> = calls
        .iter()
        .filter_map(|c| match c {
            ConnectorCall::SetAdStatus {
                entity_id, status, ..
            } => Some((entity_id.clone(), *status)),
            _ => None,
        })
        .collect();
    assert_eq!(
        statuses,
        [
            ("g-ad-0".to_owned(), AdStatus::Active),
            ("g-ad-1".to_owned(), AdStatus::Active),
            ("g-grp".to_owned(), AdStatus::Active),
            ("g-cmp".to_owned(), AdStatus::Active)
        ]
    );
    // What a plan must look like on each platform travels with the campaign.
    let detail = ads::campaign_get(&s.t.w.d, &s.t.w.ctx, input(json!({"campaign_id":c.id})))
        .await
        .unwrap();
    let rules = serde_json::to_value(&detail.platforms).unwrap();
    assert_eq!(rules[0]["platform"], "meta");
    assert_eq!(rules[1]["platform"], "google");
    // The widest of Google's campaign types: a search ad itself needs 3 to 15.
    assert_eq!(rules[1]["headlines"], json!({"min":1,"max":15,"chars":30}));
    assert_eq!(rules[1]["image"], true);
    assert_eq!(rules[1]["max_images"], 20);
    assert_eq!(rules[1]["min_run_hours"], 72);
    assert_eq!(rules[1]["max_run_days"], 89);
    assert_eq!(rules[1]["distinct_ads"], true);
    // An ad added later may not say what an ad of the campaign already says.
    let e = ads::campaign_move(
        &s.t.w.d,
        &a,
        input(json!({"campaign_id":c.id,"request_key":"same",
            "move":{"kind":"add_ad","ad":second,"reason":"Bir tane daha"}})),
    )
    .await
    .unwrap_err();
    assert_eq!(
        refused_field(&e),
        ("move.ad".into(), "same_as_another_ad".into())
    );
    // Google shows no preview of an ad.
    let e = ads::ad_preview(
        &s.t.w.d,
        &a,
        input(json!({"campaign_id":c.id,"index":0,"placement":"facebook_feed"})),
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["reason"], "no_preview_on_this_platform");

    // Review Focus 4: the agent holds the first ad, but its pause does not reach the provider.
    x.push_set_status(Err(ConnectorError::transient("no answer")));
    let moved = ads::campaign_move(
        &s.t.w.d,
        &a,
        input(json!({"campaign_id":c.id,"request_key":"hold",
            "move":{"kind":"pause_ad","ad":0,"reason":"İlk başlıklar zayıf"}})),
    )
    .await
    .unwrap();
    assert!(moved.built.as_ref().unwrap().ads[0].held);
    // An hour later the provider still reports it as running: the watch pauses it again.
    let later = FIXED_NOW + Duration::hours(2);
    x.push_campaign_state(Ok(CampaignProviderState {
        campaign: ProviderAdStatus::Active,
        ads: ["g-ad-0", "g-ad-1"]
            .iter()
            .map(|id| ProviderAd {
                ad_id: (*id).into(),
                name: (*id).into(),
                status: ProviderAdStatus::Active,
                feedback: None,
            })
            .collect(),
    }));
    x.push_ad_days(Ok(vec![day("g-ad-1", 0, 900, Some(4))]));
    x.push_set_status(Ok(()));
    assert_eq!(watch_all(&s.t.w.d, s.t.w.f.ws, later).await.unwrap(), 1);
    let last = s.google.calls().into_iter().next_back().unwrap();
    assert!(
        matches!(&last, ConnectorCall::SetAdStatus { entity_id, status, .. }
            if entity_id == "g-ad-0" && *status == AdStatus::Paused),
        "{last:?}"
    );
}

/// A person who fixes the end of a campaign on an ad account they chose learns at once when
/// that platform does not run a campaign so short.
#[tokio::test]
async fn an_end_the_chosen_accounts_platform_does_not_take_is_refused_at_opening() {
    let s = search_world().await;
    let open = |key: &str, account: CapabilityId, days: i64| {
        let d = &s.t.w.d;
        let ctx = &s.t.w.ctx;
        let body = json!({"request_key":key,"goal":"Kayıtları duyur","budget_minor":20_000,
            "start_at":at(FIXED_NOW),"end_at":at(FIXED_NOW + Duration::days(days)),
            "account":account});
        async move { ads::campaign_open(d, ctx, input(body)).await }
    };
    let e = open("two-days-google", s.account, 2).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation, "{e:?}");
    assert_eq!(
        e.details,
        json!({"field":"end_at","reason":"duration_not_supported",
            "least_hours":72,"most_days":89})
    );
    // The same two days are fine on Meta, and three are fine on Google.
    open("two-days-meta", s.t.account, 2).await.unwrap();
    let c = open("three-days-google", s.account, 3).await.unwrap();
    // Changing the end afterwards is held against the same platform.
    let e = ads::campaign_update(
        &s.t.w.d,
        &s.t.w.ctx,
        input(json!({"campaign_id":c.id,"expected_revision":c.revision,
            "end_at":at(FIXED_NOW + Duration::days(1))})),
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["reason"], "duration_not_supported", "{e:?}");
}

// ---------------------------------------------------------------------------------------------
// LinkedIn (design 2026-11-11 §3.2, B85 to B87)

/// The ads world with a LinkedIn ad account beside the Meta one, and LinkedIn's scripted adapter.
struct Sponsored {
    t: Ads,
    linkedin: Arc<ScriptedConnector>,
    account: CapabilityId,
}

async fn sponsored_world() -> Sponsored {
    let mut t = ads_world().await;
    let linkedin = Arc::new(ScriptedConnector::new(Provider::Linkedin));
    t.w.d.connectors = Arc::new(
        ScriptedRegistry::new()
            .with_connector(t.w.ads.clone())
            .with_connector(linkedin.clone()),
    );
    let account = connection(&t.w, "linkedin_ads", "512000001", &["rw_ads", "r_ads"]).await;
    Sponsored {
        t,
        linkedin,
        account,
    }
}

impl Sponsored {
    fn ad(&self, name: &str) -> Value {
        json!({"name":name,"material_ids":[self.t.image],
            "primary_text":"Yeni sezon başlıyor","headline":"Kayıtlar açık",
            "call_to_action":"SIGN_UP",
            "hypothesis_id":self.t.w.f.slot.chain.hypothesis_id})
    }

    fn plan(&self, ads: Vec<Value>) -> Value {
        json!({"ad_account":self.account,"result":"link_click",
            "destination":{"kind":"website","url":"https://ornek.example/kayit"},
            "audience":{"countries":["TR"]},
            "end_at":at(FIXED_NOW + Duration::days(7)),
            "ads":ads,"summary":"Kayıt sayfasına trafik",
            "audience_summary":"Türkiye'deki LinkedIn üyeleri"})
    }

    fn limits(&self) {
        self.linkedin.push_account_limits(Ok(AdAccountLimits {
            currency: "TRY".into(),
            minor_unit_exponent: 2,
            timezone: "UTC".into(),
            min_daily_budget_minor: 0,
            min_total_budget_minor: 0,
        }));
    }
}

/// A LinkedIn campaign from its plan to its activation: the ad is an image, a text, a headline
/// and a button under the company page of its ad account (the plan names no page), the audience
/// is the countries alone, an image of a type LinkedIn does not take is a finding before the
/// build, and the build uploads the image and activates the creative, the campaign and the
/// campaign group, in that order.
#[tokio::test]
async fn a_linkedin_campaign_shows_an_image_as_its_accounts_page_and_is_built_and_activated() {
    let s = sponsored_world().await;
    let a = agent(&s.t.w);
    let c = s.t.open("sponsored", 50_000).await.unwrap();
    let claim = ads::campaign_claim(
        &s.t.w.d,
        &a,
        input(json!({"campaign_id":c.id,"expected_revision":c.revision})),
    )
    .await
    .unwrap();
    let submit = |key: &str, plan: Value| {
        let d = &s.t.w.d;
        let a = &a;
        let body = json!({"campaign_id":c.id,"claim_token":claim.claim_token,
            "request_key":key,"plan":plan});
        async move { ads::plan_submit(d, a, input(body)).await }
    };
    let not_taken = "field_not_for_this_platform";

    // What an ad of another platform carries is refused naming the field.
    for (field, value, reason) in [
        ("page", json!(s.t.page), not_taken),
        ("instagram", json!(s.t.page), not_taken),
        ("description", json!("Kısa açıklama"), not_taken),
        ("headlines", json!(["Bir", "İki", "Üç"]), not_taken),
        (
            "descriptions",
            json!(["Bir açıklama", "İki açıklama"]),
            not_taken,
        ),
        // LinkedIn has no button for it.
        (
            "call_to_action",
            json!("BOOK_NOW"),
            "a_listed_call_to_action",
        ),
        ("material_ids", json!([]), "one_image"),
    ] {
        let mut plan = s.plan(vec![s.ad("a")]);
        plan["ads"][0][field] = value;
        let e = submit(&format!("li-{field}"), plan).await.unwrap_err();
        assert_eq!(
            refused_field(&e),
            (format!("ads[0].{field}"), reason.to_owned()),
            "{field}"
        );
    }
    // The audience is the countries: no age range, no gender, nothing left to the platform.
    for (field, value, named) in [
        ("age_min", json!(25), "audience.age_min"),
        ("genders", json!([2]), "audience.genders"),
        ("regions", json!(["3886"]), "audience.regions"),
    ] {
        let mut plan = s.plan(vec![s.ad("a")]);
        plan["audience"][field] = value;
        let e = submit(&format!("li-audience-{field}"), plan)
            .await
            .unwrap_err();
        assert_eq!(refused_field(&e), (named.to_owned(), not_taken.to_owned()));
    }
    let mut searched = s.plan(vec![s.ad("a")]);
    searched["keywords"] = json!(["kayıt"]);
    let e = submit("li-keywords", searched).await.unwrap_err();
    assert_eq!(refused_field(&e), ("keywords".into(), not_taken.into()));
    assert_eq!(s.t.get(c.id).await.refused, 0);
    assert!(s.linkedin.calls().is_empty());

    // LinkedIn takes a JPG, a PNG or a GIF: another image is a finding of the plan, not a
    // refusal at the build after the plan was accepted.
    let webp = image_of(&s.t.w, b"RIFF\x00\x00\x00\x00WEBPVP8 ", "image/webp").await;
    let mut other = s.ad("a");
    other["material_ids"] = json!([webp]);
    s.limits();
    let e = submit("li-webp", s.plan(vec![other])).await.unwrap_err();
    assert_eq!(e.details["reason"], "plan_refused", "{e:?}");
    let found = e.details["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["reason"] == "image_type_not_taken")
        .cloned()
        .unwrap_or_else(|| panic!("{e:?}"));
    assert_eq!(
        found,
        json!({"field":"ads[0].material_ids","reason":"image_type_not_taken",
            "material_id":webp,"takes":["image/jpeg","image/png","image/gif"]})
    );
    assert_eq!(s.t.get(c.id).await.refused, 1);

    // The plan that holds.
    s.limits();
    let x = &s.linkedin;
    x.push_find_by_name(Ok(None));
    x.push_create_campaign(Ok("li:512000001:group:9".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_adset(Ok("li:512000001:campaign:7".into()));
    x.push_upload_image(Ok("urn:li:image:C4E10AQtest".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_creative(Ok("inline".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_ad(Ok("li:512000001:creative:1".into()));
    for _ in 0..3 {
        x.push_set_status(Ok(()));
    }
    let built = submit("li-good", s.plan(vec![s.ad("Bir")])).await.unwrap();
    assert_eq!(Ads::state(&built), CampaignState::InReview);
    let b = built.built.as_ref().unwrap();
    assert_eq!(b.platform, AdsPlatform::Linkedin);
    assert_eq!(b.campaign_id.as_deref(), Some("li:512000001:group:9"));
    assert_eq!(b.adset_id.as_deref(), Some("li:512000001:campaign:7"));
    assert_eq!(
        b.ads[0].image_hash.as_deref(),
        Some("urn:li:image:C4E10AQtest")
    );
    assert!(b.activated_at.is_some());
    assert!(s.t.w.ads.calls().is_empty(), "nothing is asked of Meta");

    let calls = s.linkedin.calls();
    let level = calls
        .iter()
        .find_map(|c| match c {
            ConnectorCall::CreateAdset { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(level.campaign_id, "li:512000001:group:9");
    assert_eq!(level.budget_minor, 50_000);
    assert_eq!(level.audience.countries, ["TR"]);
    assert!(level.audience.genders.is_empty() && !level.audience.broad);
    // The ad carries its image, its texts and its button, and names no page: it speaks as the
    // company page of the ad account, which the adapter reads at LinkedIn.
    let ad = calls
        .iter()
        .find_map(|c| match c {
            ConnectorCall::CreateAd { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(ad.adset_id, "li:512000001:campaign:7");
    assert_eq!(ad.creative.identity_id, None);
    assert_eq!(
        ad.creative.image.as_deref(),
        Some("urn:li:image:C4E10AQtest")
    );
    assert_eq!(ad.creative.primary_text, "Yeni sezon başlıyor");
    assert_eq!(ad.creative.headline, "Kayıtlar açık");
    assert_eq!(ad.creative.call_to_action, Some(CallToAction::SignUp));
    // Activated last: the creative, the campaign, the campaign group.
    let statuses: Vec<(String, AdStatus)> = calls
        .iter()
        .filter_map(|c| match c {
            ConnectorCall::SetAdStatus {
                entity_id, status, ..
            } => Some((entity_id.clone(), *status)),
            _ => None,
        })
        .collect();
    assert_eq!(
        statuses,
        [
            ("li:512000001:creative:1".to_owned(), AdStatus::Active),
            ("li:512000001:campaign:7".to_owned(), AdStatus::Active),
            ("li:512000001:group:9".to_owned(), AdStatus::Active)
        ]
    );
    // What a LinkedIn plan must look like travels with the campaign.
    let detail = ads::campaign_get(&s.t.w.d, &s.t.w.ctx, input(json!({"campaign_id":c.id})))
        .await
        .unwrap();
    let rules = serde_json::to_value(&detail.platforms).unwrap();
    assert_eq!(rules[2]["platform"], "linkedin");
    assert_eq!(rules[2]["account_kind"], "linkedin_ads");
    assert_eq!(rules[2]["page_kind"], Value::Null);
    assert_eq!(rules[2]["image"], true);
    assert_eq!(
        rules[2]["image_types"],
        json!(["image/jpeg", "image/png", "image/gif"])
    );
    assert_eq!(rules[2]["primary_text"], 3000);
    assert_eq!(rules[2]["headline"], 200);
    assert_eq!(rules[2]["description"], Value::Null);
    assert_eq!(rules[2]["audience_age_and_gender"], false);
    assert_eq!(rules[2]["hard_budget_cap"], true);
    assert_eq!(rules[2]["preview"], false);
    assert_eq!(rules[0]["image_types"], json!([]), "Meta takes any image");
}

/// A LinkedIn ad account whose connection may only read names the permission that is missing.
#[tokio::test]
async fn a_linkedin_ad_account_that_may_only_be_read_names_the_missing_permission() {
    let mut s = sponsored_world().await;
    s.account = connection(&s.t.w, "linkedin_ads", "512000002", &["r_ads"]).await;
    let a = agent(&s.t.w);
    let c = s.t.open("read-only", 50_000).await.unwrap();
    let e =
        s.t.submit(&a, &c, "li-read-only", s.plan(vec![s.ad("a")]))
            .await
            .unwrap_err();
    let found = e.details["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["field"] == "ad_account")
        .cloned()
        .unwrap_or_else(|| panic!("{e:?}"));
    assert_eq!(
        found,
        json!({"field":"ad_account","reason":"credential_scope_missing","needs":["rw_ads"]})
    );
    assert!(s.linkedin.calls().is_empty());
}

// ---------------------------------------------------------------------------------------------
// TikTok (design 2026-11-11 §3.3, B69, B88 to B90)

/// A TikTok campaign from its plan to its activation: the ad is one image, one short text
/// without emoji and a button under the TikTok account linked to its ad account (the plan names
/// no account); TikTok's least budgets are the account's own limits and a finding of the plan;
/// the build uploads the image and activates the ad, the ad group and the campaign.
#[tokio::test]
async fn a_tiktok_campaign_is_one_image_and_a_short_text_and_is_built_and_activated() {
    let mut t = ads_world().await;
    let tiktok = Arc::new(ScriptedConnector::new(Provider::Tiktok));
    t.w.d.connectors = Arc::new(
        ScriptedRegistry::new()
            .with_connector(t.w.ads.clone())
            .with_connector(tiktok.clone()),
    );
    // A TikTok advertiser's authorization names no scope to hold a write against.
    let account = connection(
        &t.w,
        "tiktok_ads",
        "7200000000000000001",
        &["tiktok_business:2"],
    )
    .await;
    let a = agent(&t.w);
    let c = t.open("tiktok", 60_000).await.unwrap();
    let claim = ads::campaign_claim(
        &t.w.d,
        &a,
        input(json!({"campaign_id":c.id,"expected_revision":c.revision})),
    )
    .await
    .unwrap();
    let submit = |key: &str, plan: Value| {
        let d = &t.w.d;
        let a = &a;
        let body = json!({"campaign_id":c.id,"claim_token":claim.claim_token,
            "request_key":key,"plan":plan});
        async move { ads::plan_submit(d, a, input(body)).await }
    };
    let ad = |text: &str| {
        json!({"name":"Bir","material_ids":[t.image],"primary_text":text,
            "call_to_action":"SIGN_UP","hypothesis_id":t.w.f.slot.chain.hypothesis_id})
    };
    let plan = |ads: Vec<Value>| {
        json!({"ad_account":account,"result":"link_click",
            "destination":{"kind":"website","url":"https://ornek.example/kayit"},
            "audience":{"countries":["TR"]},
            "end_at":at(FIXED_NOW + Duration::days(7)),
            "ads":ads,"summary":"Kayıt sayfasına trafik",
            "audience_summary":"Türkiye'deki TikTok kullanıcıları"})
    };
    let limits = |min_daily: i64, min_total: i64| {
        tiktok.push_account_limits(Ok(AdAccountLimits {
            currency: "TRY".into(),
            minor_unit_exponent: 2,
            timezone: "Europe/Istanbul".into(),
            min_daily_budget_minor: min_daily,
            min_total_budget_minor: min_total,
        }));
    };
    let not_taken = "field_not_for_this_platform";

    // A TikTok ad has one text: no headline, no description, no page; at most 100 characters,
    // and no emoji.
    for (field, value, reason) in [
        ("headline", json!("Kayıtlar açık"), not_taken),
        ("description", json!("Kısa açıklama"), not_taken),
        ("page", json!(t.page), not_taken),
        (
            "primary_text",
            json!("x".repeat(101)),
            "1_to_100_characters",
        ),
        ("primary_text", json!("Yeni sezon başlıyor 🎉"), "no_emoji"),
        ("material_ids", json!([]), "one_image"),
    ] {
        let mut p = plan(vec![ad("Yeni sezon başlıyor")]);
        p["ads"][0][field] = value;
        let e = submit(&format!("tt-{field}-{reason}"), p)
            .await
            .unwrap_err();
        assert_eq!(
            refused_field(&e),
            (format!("ads[0].{field}"), reason.to_owned()),
            "{field}"
        );
    }
    let mut regions = plan(vec![ad("Yeni sezon başlıyor")]);
    regions["audience"]["regions"] = json!(["3847"]);
    let e = submit("tt-regions", regions).await.unwrap_err();
    assert_eq!(
        refused_field(&e),
        ("audience.regions".into(), not_taken.into())
    );
    assert_eq!(t.get(c.id).await.refused, 0);
    assert!(tiktok.calls().is_empty());

    // TikTok's least budgets are a finding of the plan: 200 a day for seven days here.
    limits(20_000, 50_000);
    let e = submit("tt-small", plan(vec![ad("Yeni sezon başlıyor")]))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "plan_refused", "{e:?}");
    assert!(
        e.details["findings"]
            .as_array()
            .unwrap()
            .contains(&json!({"field":"budget_minor",
                "reason":"below_the_accounts_minimum","least":140_000})),
        "{e:?}"
    );
    // An image TikTok does not take in a carousel is a finding too.
    let gif = image_of(&t.w, b"GIF89a", "image/gif").await;
    let mut other = ad("Yeni sezon başlıyor");
    other["material_ids"] = json!([gif]);
    limits(0, 0);
    let e = submit("tt-gif", plan(vec![other])).await.unwrap_err();
    assert!(
        e.details["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["reason"] == "image_type_not_taken"
                && f["takes"] == json!(["image/jpeg", "image/png"])),
        "{e:?}"
    );

    // The plan that holds.
    limits(0, 0);
    let x = &tiktok;
    x.push_find_by_name(Ok(None));
    x.push_create_campaign(Ok("tt:72:campaign:1".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_adset(Ok("tt:72:adgroup:2".into()));
    x.push_upload_image(Ok("ad-site/synthetic-image".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_creative(Ok("inline".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_ad(Ok("tt:72:ad:3".into()));
    for _ in 0..3 {
        x.push_set_status(Ok(()));
    }
    let built = submit("tt-good", plan(vec![ad("Yeni sezon başlıyor")]))
        .await
        .unwrap();
    assert_eq!(Ads::state(&built), CampaignState::InReview);
    let b = built.built.as_ref().unwrap();
    assert_eq!(b.platform, AdsPlatform::Tiktok);
    assert_eq!(
        b.ads[0].image_hash.as_deref(),
        Some("ad-site/synthetic-image")
    );
    assert!(b.activated_at.is_some());
    let calls = tiktok.calls();
    let made = calls
        .iter()
        .find_map(|c| match c {
            ConnectorCall::CreateAd { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(made.creative.identity_id, None);
    assert_eq!(made.creative.primary_text, "Yeni sezon başlıyor");
    assert!(made.creative.headline.is_empty());
    assert_eq!(made.creative.call_to_action, Some(CallToAction::SignUp));
    let statuses: Vec<(String, AdStatus)> = calls
        .iter()
        .filter_map(|c| match c {
            ConnectorCall::SetAdStatus {
                entity_id, status, ..
            } => Some((entity_id.clone(), *status)),
            _ => None,
        })
        .collect();
    assert_eq!(
        statuses,
        [
            ("tt:72:ad:3".to_owned(), AdStatus::Active),
            ("tt:72:adgroup:2".to_owned(), AdStatus::Active),
            ("tt:72:campaign:1".to_owned(), AdStatus::Active)
        ]
    );
    let detail = ads::campaign_get(&t.w.d, &t.w.ctx, input(json!({"campaign_id":c.id})))
        .await
        .unwrap();
    let rules = serde_json::to_value(&detail.platforms).unwrap();
    assert_eq!(rules[3]["platform"], "tiktok");
    assert_eq!(rules[3]["primary_text"], 100);
    assert_eq!(rules[3]["headline"], Value::Null);
    assert_eq!(rules[3]["no_emoji"], true);
    assert_eq!(rules[3]["image_types"], json!(["image/jpeg", "image/png"]));
    assert_eq!(rules[2]["no_emoji"], false);
}

/// TikTok takes a single video, a carousel of several images and a Spark Ad of the linked
/// account's post, for reach, video views or a pixel's conversions, on TikTok's own apps; an
/// image or a Spark Ad shows on TikTok itself only.
#[tokio::test]
async fn a_tiktok_campaign_runs_a_video_a_carousel_and_a_spark_ad() {
    let mut t = ads_world().await;
    let tiktok = Arc::new(ScriptedConnector::new(Provider::Tiktok));
    t.w.d.connectors = Arc::new(
        ScriptedRegistry::new()
            .with_connector(t.w.ads.clone())
            .with_connector(tiktok.clone()),
    );
    let account = connection(&t.w, "tiktok_ads", "72", &["tiktok_business:2"]).await;
    let poster = connection(&t.w, "tiktok", "tt-open-1", &["video.publish"]).await;
    let png = b"\x89PNG\r\n\x1a\n";
    let video = material_of(&t.w, b"\0\0\0\x18ftypmp42", "video/mp4", true).await;
    let first = material_of(&t.w, png, "image/png", true).await;
    let second = material_of(&t.w, png, "image/png", true).await;
    let a = agent(&t.w);
    let c = t.open("tiktok-formats", 60_000).await.unwrap();
    let hypothesis = t.w.f.slot.chain.hypothesis_id;
    let video_ad = json!({"name":"Video","format":"video","material_ids":[video],
        "primary_text":"Yeni sezon","call_to_action":"SHOP_NOW","hypothesis_id":hypothesis});
    let carousel = json!({"name":"Kartlar","format":"carousel","primary_text":"Yeni sezon",
        "cards":[{"material_id":first,"headline":""},{"material_id":second,"headline":""}],
        "call_to_action":"LEARN_MORE","hypothesis_id":hypothesis});
    let spark = json!({"name":"Spark","format":"existing_post",
        "source_post":{"account":poster,"post_id":"7350000000000000001"},
        "call_to_action":"SHOP_NOW","hypothesis_id":hypothesis});
    let plan = |ads: Vec<Value>| {
        json!({"ad_account":account,"result":"conversions",
            "destination":{"kind":"website","url":"https://ornek.example/kayit",
                "conversion":{"pixel_id":"7100000000000000001","event":"PURCHASE"}},
            "audience":{"countries":["TR"],"age_min":25,"age_max":40,"genders":[2]},
            "bid":{"strategy":"cost_cap","amount_minor":10_000},
            "schedule":[],
            "end_at":at(FIXED_NOW + Duration::days(7)),
            "ads":ads,"summary":"Satış","audience_summary":"Türkiye'de 25-40 kadınlar"})
    };
    let claim = ads::campaign_claim(
        &t.w.d,
        &a,
        input(json!({"campaign_id":c.id,"expected_revision":c.revision})),
    )
    .await
    .unwrap();
    let submit = |key: &str, plan: Value| {
        let d = &t.w.d;
        let a = &a;
        let body = json!({"campaign_id":c.id,"claim_token":claim.claim_token,
            "request_key":key,"plan":plan});
        async move { ads::plan_submit(d, a, input(body)).await }
    };
    // An image or a Spark Ad shows on TikTok itself; a card has no headline or link of its own.
    let mut elsewhere = plan(vec![carousel.clone()]);
    elsewhere["placements"] = json!({"platforms":["tiktok","pangle"]});
    let e = submit("tt-pangle", elsewhere).await.unwrap_err();
    assert_eq!(
        refused_field(&e),
        ("ads[0].format".into(), "shown_on_tiktok_itself_only".into())
    );
    let mut titled = carousel.clone();
    titled["cards"][0]["headline"] = json!("Başlık");
    let e = submit("tt-card", plan(vec![titled])).await.unwrap_err();
    assert_eq!(
        refused_field(&e),
        (
            "ads[0].cards[0].headline".into(),
            "field_not_for_this_platform".into()
        )
    );
    // A Meta-only result is refused.
    let mut engaged = plan(vec![video_ad.clone()]);
    engaged["result"] = json!("post_engagement");
    engaged["destination"] = json!({"kind":"none"});
    engaged["bid"] = Value::Null;
    engaged["ads"][0]
        .as_object_mut()
        .unwrap()
        .remove("call_to_action");
    let e = submit("tt-engage", engaged).await.unwrap_err();
    assert_eq!(
        refused_field(&e),
        ("result".into(), "field_not_for_this_platform".into())
    );
    assert!(tiktok.calls().is_empty());

    let mut good = plan(vec![video_ad, carousel, spark]);
    good["placements"] = json!({"platforms":["tiktok"]});
    tiktok.push_account_limits(Ok(AdAccountLimits {
        currency: "TRY".into(),
        minor_unit_exponent: 2,
        timezone: "Europe/Istanbul".into(),
        min_daily_budget_minor: 0,
        min_total_budget_minor: 0,
    }));
    let x = &tiktok;
    x.push_find_by_name(Ok(None));
    x.push_create_campaign(Ok("tt:72:campaign:1".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_adset(Ok("tt:72:adgroup:2".into()));
    x.push_upload_video(Ok("v-1".into()));
    for n in 0..3 {
        if n == 1 {
            x.push_upload_image(Ok("img-a".into()));
            x.push_upload_image(Ok("img-b".into()));
        }
        x.push_find_by_name(Ok(None));
        x.push_create_creative(Ok("inline".into()));
        x.push_find_by_name(Ok(None));
        x.push_create_ad(Ok(format!("tt:72:ad:{}", 3 + n)));
    }
    for _ in 0..5 {
        x.push_set_status(Ok(()));
    }
    let built = submit("tt-formats", good).await.unwrap();
    let b = built.built.as_ref().unwrap();
    assert!(b.activated_at.is_some(), "{b:?}");
    assert_eq!(b.ads[0].uploaded, ["video:v-1"]);
    assert_eq!(b.ads[1].uploaded, ["img-a", "img-b"]);
    let calls = tiktok.calls();
    let campaign = calls
        .iter()
        .find_map(|c| match c {
            ConnectorCall::CreateCampaign { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    use jt_app::ports::connectors::{
        AdGender, AdObjective, AdPlacements, AdPlatform, AdSetGoal, CreativeFormat, PixelEvent,
    };
    assert_eq!(campaign.objective, AdObjective::Sales(PixelEvent::Purchase));
    let adset = calls
        .iter()
        .find_map(|c| match c {
            ConnectorCall::CreateAdset { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        adset.goal,
        AdSetGoal::Conversions {
            pixel_id: "7100000000000000001".into(),
            event: PixelEvent::Purchase
        }
    );
    assert_eq!(
        adset.placements,
        AdPlacements::Platforms(vec![AdPlatform::Tiktok])
    );
    assert_eq!((adset.audience.age_min, adset.audience.age_max), (25, 40));
    assert_eq!(adset.audience.genders, [AdGender::Female]);
    assert_eq!(adset.options.bid_amount_minor, Some(10_000));
    let creatives: Vec<_> = calls
        .iter()
        .filter_map(|c| match c {
            ConnectorCall::CreateAd { spec, .. } => Some(spec.creative.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        creatives[0].format,
        CreativeFormat::Video {
            video: "v-1".into(),
            thumbnail: None
        }
    );
    let CreativeFormat::Carousel { cards } = &creatives[1].format else {
        panic!("{:?}", creatives[1].format)
    };
    assert_eq!(cards.len(), 2);
    assert_eq!(
        creatives[2].format,
        CreativeFormat::ExistingPost {
            instagram_media_id: None,
            page_post_id: None,
            post_id: Some("7350000000000000001".into()),
            source_video: None,
        }
    );
}

// ---------------------------------------------------------------------------------------------
// X (design 2026-11-11 §3.4, B67, B92 to B97)

/// An X campaign from its plan to its end: the ad is a text and a website card (one image, a
/// title and the address; no button, no description, and the plan names no account) under the
/// ads account's own X user. X does not say that a campaign's total budget is never exceeded:
/// the campaign's rules say so, a running X campaign is read every fifteen minutes and not
/// every hour, what X reports as spent is recorded whole (above the budget too), and the
/// campaign ends and is paused at X as soon as its budget is reached.
#[tokio::test]
async fn an_x_campaign_is_a_text_and_a_card_and_is_read_every_fifteen_minutes() {
    let mut t = ads_world().await;
    let x = Arc::new(ScriptedConnector::new(Provider::X));
    t.w.d.connectors = Arc::new(
        ScriptedRegistry::new()
            .with_connector(t.w.ads.clone())
            .with_connector(x.clone()),
    );
    let account = connection(
        &t.w,
        "x_ads",
        "18ce54d4x5t",
        &["tweet.read", "ads.read", "ads.write"],
    )
    .await;
    let a = agent(&t.w);
    let c = t.open("x", 60_000).await.unwrap();
    let claim = ads::campaign_claim(
        &t.w.d,
        &a,
        input(json!({"campaign_id":c.id,"expected_revision":c.revision})),
    )
    .await
    .unwrap();
    let submit = |key: &str, plan: Value| {
        let d = &t.w.d;
        let a = &a;
        let body = json!({"campaign_id":c.id,"claim_token":claim.claim_token,
            "request_key":key,"plan":plan});
        async move { ads::plan_submit(d, a, input(body)).await }
    };
    let ad = || {
        json!({"name":"Bir","material_ids":[t.image],"primary_text":"Yeni sezon başlıyor",
            "headline":"Kayıtlar açık","hypothesis_id":t.w.f.slot.chain.hypothesis_id})
    };
    let plan = |account: CapabilityId, ads: Vec<Value>| {
        json!({"ad_account":account,"result":"link_click",
            "destination":{"kind":"website","url":"https://ornek.example/kayit"},
            "audience":{"countries":["TR"]},
            "end_at":at(FIXED_NOW + Duration::days(7)),
            "ads":ads,"summary":"Kayıt sayfasına trafik",
            "audience_summary":"Türkiye'deki X kullanıcıları"})
    };
    let limits = || {
        // X names no least budget.
        x.push_account_limits(Ok(AdAccountLimits {
            currency: "TRY".into(),
            minor_unit_exponent: 2,
            timezone: "Europe/Istanbul".into(),
            min_daily_budget_minor: 0,
            min_total_budget_minor: 0,
        }));
    };
    let not_taken = "field_not_for_this_platform";

    // An X ad is a text of at most 280 characters and a card title of at most 70: no
    // description, no button, no page.
    for (field, value, reason) in [
        ("description", json!("Kısa açıklama"), not_taken),
        ("call_to_action", json!("LEARN_MORE"), not_taken),
        ("page", json!(t.page), not_taken),
        (
            "primary_text",
            json!("x".repeat(281)),
            "1_to_280_characters",
        ),
        ("headline", json!("x".repeat(71)), "1_to_70_characters"),
        ("headline", json!(""), "1_to_70_characters"),
        // The card carries the address: the post's text carries no link of its own.
        (
            "primary_text",
            json!("Kayıt için: https://ornek.example/kayit"),
            "no_link",
        ),
        ("primary_text", json!("Kayıt: www.ornek.example"), "no_link"),
        ("material_ids", json!([]), "one_image"),
    ] {
        let mut p = plan(account, vec![ad()]);
        p["ads"][0][field] = value;
        let e = submit(&format!("x-{field}-{reason}"), p).await.unwrap_err();
        assert_eq!(
            refused_field(&e),
            (format!("ads[0].{field}"), reason.to_owned()),
            "{field}"
        );
    }
    let mut aged = plan(account, vec![ad()]);
    aged["audience"]["age_min"] = json!(25);
    let e = submit("x-age", aged).await.unwrap_err();
    assert_eq!(
        refused_field(&e),
        ("audience.age_min".into(), not_taken.into())
    );
    assert_eq!(t.get(c.id).await.refused, 0);
    assert!(x.calls().is_empty());

    // An ads account whose sign-in may only read names the permission that is missing.
    let read_only = connection(&t.w, "x_ads", "18ce54d4x5u", &["tweet.read", "ads.read"]).await;
    let e = submit("x-read-only", plan(read_only, vec![ad()]))
        .await
        .unwrap_err();
    assert!(
        e.details["findings"].as_array().unwrap().contains(
            &json!({"field":"ad_account","reason":"credential_scope_missing",
                "needs":["ads.write"]})
        ),
        "{e:?}"
    );
    assert!(x.calls().is_empty());
    // An image a card does not take is a finding too.
    let gif = image_of(&t.w, b"GIF89a", "image/gif").await;
    let mut other = ad();
    other["material_ids"] = json!([gif]);
    limits();
    let e = submit("x-gif", plan(account, vec![other]))
        .await
        .unwrap_err();
    assert!(
        e.details["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["reason"] == "image_type_not_taken"
                && f["takes"] == json!(["image/jpeg", "image/png"])),
        "{e:?}"
    );

    // The plan that holds: the campaign, the line item, the image, the card, the promoted post.
    const CAMPAIGN: &str = "xa:18ce54d4x5t:campaign:hwtbm";
    const LINE: &str = "xa:18ce54d4x5t:line:8v7jo";
    const AD: &str = "xa:18ce54d4x5t:ad:8v7jo:1822333526255120384";
    limits();
    x.push_find_by_name(Ok(None));
    x.push_create_campaign(Ok(CAMPAIGN.into()));
    x.push_find_by_name(Ok(None));
    x.push_create_adset(Ok(LINE.into()));
    x.push_upload_image(Ok("3_1880028106020515840".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_creative(Ok("card://1321554298900107264".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_ad(Ok(AD.into()));
    for _ in 0..3 {
        x.push_set_status(Ok(()));
    }
    let built = submit("x-good", plan(account, vec![ad()])).await.unwrap();
    assert_eq!(Ads::state(&built), CampaignState::InReview);
    let b = built.built.as_ref().unwrap();
    assert_eq!(b.platform, AdsPlatform::X);
    assert!(b.activated_at.is_some());
    let calls = x.calls();
    let made = calls
        .iter()
        .find_map(|c| match c {
            ConnectorCall::CreateAd { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(made.adset_id, LINE);
    assert_eq!(made.creative_id, "card://1321554298900107264");
    assert_eq!(made.creative.identity_id, None);
    assert_eq!(
        made.creative.image.as_deref(),
        Some("3_1880028106020515840")
    );
    assert_eq!(made.creative.primary_text, "Yeni sezon başlıyor");
    assert_eq!(made.creative.headline, "Kayıtlar açık");
    assert_eq!(made.creative.call_to_action, None);
    let statuses = || -> Vec<(String, AdStatus)> {
        x.calls()
            .into_iter()
            .filter_map(|c| match c {
                ConnectorCall::SetAdStatus {
                    entity_id, status, ..
                } => Some((entity_id, status)),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        statuses(),
        [
            (AD.to_owned(), AdStatus::Active),
            (LINE.to_owned(), AdStatus::Active),
            (CAMPAIGN.to_owned(), AdStatus::Active)
        ]
    );

    // X's own total is not a hard limit, and the campaign's rules say so.
    let detail = ads::campaign_get(&t.w.d, &t.w.ctx, input(json!({"campaign_id":c.id})))
        .await
        .unwrap();
    let rules = serde_json::to_value(&detail.platforms).unwrap();
    assert_eq!(rules[4]["platform"], "x");
    assert_eq!(rules[4]["account_kind"], "x_ads");
    assert_eq!(rules[4]["page_kind"], Value::Null);
    assert_eq!(rules[4]["primary_text"], 280);
    assert_eq!(rules[4]["headline"], 70);
    assert_eq!(rules[4]["description"], Value::Null);
    assert_eq!(rules[4]["calls_to_action"], json!([]));
    assert_eq!(rules[4]["image_types"], json!(["image/jpeg", "image/png"]));
    assert_eq!(rules[4]["no_link"], true);
    assert_eq!(rules[0]["no_link"], false);
    assert_eq!(rules[4]["hard_budget_cap"], false);
    assert_eq!(rules[4]["watch_minutes"], 15);
    for other in 0..4 {
        assert_eq!(rules[other]["hard_budget_cap"], true, "{other}");
        assert_eq!(rules[other]["watch_minutes"], 60, "{other}");
    }

    // The first reading: a third of the budget is spent.
    let reads = || {
        x.calls()
            .iter()
            .filter(|c| matches!(c, ConnectorCall::CampaignState { .. }))
            .count()
    };
    let says = |spent: i64| {
        x.push_campaign_state(Ok(CampaignProviderState {
            campaign: ProviderAdStatus::Active,
            ads: vec![ProviderAd {
                ad_id: AD.into(),
                name: "1822333526255120384".into(),
                status: ProviderAdStatus::Active,
                feedback: None,
            }],
        }));
        x.push_ad_days(Ok(vec![day(AD, 0, spent, Some(12))]));
    };
    says(20_000);
    watch_all(&t.w.d, t.w.f.ws, FIXED_NOW + Duration::minutes(1))
        .await
        .unwrap();
    assert_eq!(reads(), 1);
    // Nine minutes later it is not read again; fifteen minutes after the first reading it is
    // (an hour would pass on a platform whose own limit is a hard one).
    watch_all(&t.w.d, t.w.f.ws, FIXED_NOW + Duration::minutes(10))
        .await
        .unwrap();
    assert_eq!(reads(), 1);
    // By then X reports more than the budget: all of it is recorded, the campaign ends and is
    // paused at X.
    says(61_500);
    x.push_set_status(Ok(()));
    let later = FIXED_NOW + Duration::minutes(16);
    watch_all(&t.w.d, t.w.f.ws, later).await.unwrap();
    assert_eq!(reads(), 2);
    let ctx = Ctx {
        now: later,
        ..t.w.ctx.clone()
    };
    let ended = ads::campaign_get(&t.w.d, &ctx, input(json!({"campaign_id":c.id})))
        .await
        .unwrap()
        .campaign;
    assert_eq!(ended.ended.as_ref().unwrap().reason, EndReason::BudgetSpent);
    assert_eq!(ended.totals.as_ref().unwrap().spent_minor, 61_500);
    assert_eq!(ended.recorded_spend_minor, 61_500);
    assert_eq!(
        statuses().last().unwrap(),
        &(CAMPAIGN.to_owned(), AdStatus::Paused)
    );
}

#[tokio::test]
async fn a_meta_campaign_runs_a_video_a_carousel_and_a_published_reel() {
    let t = ads_world().await;
    let a = agent(&t.w);
    let png = b"\x89PNG\r\n\x1a\n";
    let video = material_of(&t.w, b"\0\0\0\x18ftypmp42", "video/mp4", true).await;
    let first = material_of(&t.w, png, "image/png", true).await;
    let second = material_of(&t.w, png, "image/png", true).await;
    let instagram = connection(&t.w, "instagram", "17841400000000001", &["instagram_basic"]).await;
    let c = t.open("formats", 50_000).await.unwrap();
    let hypothesis = t.w.f.slot.chain.hypothesis_id;
    let video_ad = json!({"name":"Video","format":"video","material_ids":[video],
        "thumbnail":first,"primary_text":"Yeni sezon başlıyor","call_to_action":"SHOP_NOW",
        "page":t.page,"hypothesis_id":hypothesis});
    let carousel = json!({"name":"Kartlar","format":"carousel","primary_text":"Yeni sezon",
        "cards":[{"material_id":first,"headline":"Bir"},
                 {"material_id":video,"headline":"İki","url":"https://ornek.example/iki"},
                 {"material_id":second,"headline":"Üç","description":"Son"}],
        "call_to_action":"LEARN_MORE","page":t.page,"hypothesis_id":hypothesis});
    let reel = json!({"name":"Reel","format":"existing_post",
        "source_post":{"account":instagram,"post_id":"18000000000000001"},
        "page":t.page,"hypothesis_id":hypothesis});
    let mut plan = t.plan(vec![video_ad.clone(), carousel.clone(), reel.clone()]);
    plan["placements"] = json!({"platforms":["facebook","instagram"],
        "positions":["instagram_reels","instagram_story","facebook_feed"],"devices":["mobile"]});
    plan["bid"] = json!({"strategy":"cost_cap","amount_minor":500});
    t.limits();
    let x = &t.w.ads;
    x.push_find_by_name(Ok(None));
    x.push_create_campaign(Ok("cmp-1".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_adset(Ok("set-1".into()));
    // The video ad: its video and its cover; the carousel: three cards; the Reel: nothing.
    x.push_upload_video(Ok("v-1".into()));
    x.push_upload_image(Ok("cover".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_creative(Ok("cr-0".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_ad(Ok("ad-0".into()));
    x.push_upload_image(Ok("card-1".into()));
    x.push_upload_video(Ok("v-2".into()));
    x.push_upload_image(Ok("card-3".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_creative(Ok("cr-1".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_ad(Ok("ad-1".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_creative(Ok("cr-2".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_ad(Ok("ad-2".into()));
    for _ in 0..5 {
        x.push_set_status(Ok(()));
    }
    let built = t.submit(&a, &c, "formats-plan", plan).await.unwrap();
    let b = built.built.as_ref().unwrap();
    assert!(b.activated_at.is_some(), "{b:?}");
    assert_eq!(b.ads[0].uploaded, ["video:v-1", "cover"]);
    assert_eq!(b.ads[1].uploaded, ["card-1", "video:v-2", "card-3"]);
    assert!(b.ads[2].uploaded.is_empty());

    let calls = x.calls();
    let videos: Vec<_> = calls
        .iter()
        .filter_map(|c| match c {
            ConnectorCall::UploadVideo { url, .. } => Some(url.as_str().to_owned()),
            _ => None,
        })
        .collect();
    assert_eq!(videos.len(), 2);
    assert!(videos[0].starts_with("https://files.example.com/files/"));
    let creatives: Vec<_> = calls
        .iter()
        .filter_map(|c| match c {
            ConnectorCall::CreateCreative { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .collect();
    use jt_app::ports::connectors::CreativeFormat;
    assert_eq!(
        creatives[0].format,
        CreativeFormat::Video {
            video: "v-1".into(),
            thumbnail: Some("cover".into())
        }
    );
    let CreativeFormat::Carousel { cards } = &creatives[1].format else {
        panic!("{:?}", creatives[1].format)
    };
    assert_eq!(cards[1].video.as_deref(), Some("v-2"));
    assert_eq!(
        cards[1].url.as_ref().unwrap().as_str(),
        "https://ornek.example/iki?utm_source=facebook&utm_medium=paid&utm_campaign=00000002"
    );
    assert_eq!(
        creatives[2].format,
        CreativeFormat::ExistingPost {
            instagram_media_id: Some("18000000000000001".into()),
            page_post_id: None,
            post_id: None,
            source_video: None,
        }
    );
    // The Reel speaks as the Instagram account that published it.
    assert_eq!(
        creatives[2].instagram_user_id.as_deref(),
        Some("17841400000000001")
    );
    assert_eq!(creatives[2].call_to_action, None);
    let adset = calls
        .iter()
        .find_map(|c| match c {
            ConnectorCall::CreateAdset { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(adset.options.positions.len(), 3);
    assert_eq!(adset.options.devices, ["mobile"]);
    assert_eq!(adset.options.bid_amount_minor, Some(500));
}

#[tokio::test]
async fn a_format_that_does_not_fit_its_campaign_or_platform_is_refused_naming_the_field() {
    let t = ads_world().await;
    let a = agent(&t.w);
    let c = t.open("misfit", 50_000).await.unwrap();
    let claim = ads::campaign_claim(
        &t.w.d,
        &a,
        input(json!({"campaign_id":c.id,"expected_revision":c.revision})),
    )
    .await
    .unwrap();
    let hypothesis = t.w.f.slot.chain.hypothesis_id;
    let try_plan = |key: &'static str, plan: Value| {
        let d = t.w.d.clone();
        let a = a.clone();
        let body = json!({"campaign_id":c.id,"claim_token":claim.claim_token,
            "request_key":key,"plan":plan});
        async move { ads::plan_submit(&d, &a, input(body)).await.unwrap_err() }
    };
    let field = |e: jt_app::error::AppError| {
        assert_eq!(e.code, ErrorCode::Validation, "{e:?}");
        (
            e.details["field"].as_str().unwrap().to_owned(),
            e.details["reason"].as_str().unwrap().to_owned(),
        )
    };
    // Video views need a video.
    let mut p = t.plan(vec![t.ad("a")]);
    p["result"] = json!("video_views");
    assert_eq!(
        field(try_plan("vv", p).await),
        ("ads[0].format".into(), "video_views_need_a_video".into())
    );
    // A carousel leads to a website.
    let mut p = t.plan(vec![
        json!({"name":"k","format":"carousel","primary_text":"x",
        "cards":[{"material_id":t.image,"headline":"a"},{"material_id":t.image,"headline":"b"}],
        "page":t.page,"hypothesis_id":hypothesis}),
    ]);
    p["result"] = json!("reach");
    p["destination"] = json!({"kind":"none"});
    assert_eq!(
        field(try_plan("car", p).await),
        (
            "ads[0].format".into(),
            "a_carousel_leads_to_a_website".into()
        )
    );
    // One card is not a carousel.
    let p = t.plan(vec![
        json!({"name":"k","format":"carousel","primary_text":"x",
        "cards":[{"material_id":t.image,"headline":"a"}],"call_to_action":"LEARN_MORE",
        "page":t.page,"hypothesis_id":hypothesis}),
    ]);
    assert_eq!(
        field(try_plan("one", p).await),
        ("ads[0].cards".into(), "2_to_10_cards".into())
    );
    // A published post says what it already says.
    let p = t.plan(vec![
        json!({"name":"r","format":"existing_post","primary_text":"x",
        "source_post":{"account":t.page,"post_id":"1"},"page":t.page,
        "hypothesis_id":hypothesis}),
    ]);
    assert_eq!(
        field(try_plan("post", p).await),
        (
            "ads[0].primary_text".into(),
            "an_existing_post_says_its_own".into()
        )
    );
    // A messages campaign's button is the app's; an Instagram conversation needs the account.
    let mut p = t.plan(vec![t.ad("a")]);
    p["result"] = json!("messages");
    p["destination"] = json!({"kind":"messages","page":t.page,"apps":["instagram"]});
    assert_eq!(
        field(try_plan("msg", p.clone()).await),
        (
            "ads[0].call_to_action".into(),
            "the_messages_app_is_the_button".into()
        )
    );
    p["ads"][0]["call_to_action"] = json!("");
    assert_eq!(
        field(try_plan("msg2", p).await),
        (
            "ads[0].instagram".into(),
            "required_for_instagram_messages".into()
        )
    );
    // Places are Meta's, and named from its list.
    let mut p = t.plan(vec![t.ad("a")]);
    p["placements"] = json!({"platforms":["instagram"],"positions":["facebook_feed"]});
    assert_eq!(
        field(try_plan("pos", p).await),
        (
            "placements.positions[0]".into(),
            "its_platform_is_not_in_platforms".into()
        )
    );
    // Hours of the week are whole hours.
    let mut p = t.plan(vec![t.ad("a")]);
    p["schedule"] = json!([{"days":[1],"start_minute":30,"end_minute":600}]);
    assert_eq!(
        field(try_plan("hours", p).await),
        (
            "schedule[0]".into(),
            "whole_hours_start_before_end_within_the_day".into()
        )
    );
    // A conversion campaign names its pixel.
    let mut p = t.plan(vec![t.ad("a")]);
    p["result"] = json!("conversions");
    p["destination"] = json!({"kind":"website","url":"https://ornek.example/",
        "conversion":{"pixel_id":"abc","event":"PURCHASE"}});
    assert_eq!(
        field(try_plan("pixel", p).await),
        (
            "destination.conversion.pixel_id".into(),
            "the_pixels_numeric_id".into()
        )
    );
    // Nothing reached the provider and nothing counted as a refusal.
    assert_eq!(
        t.calls(|c| matches!(c, ConnectorCall::CreateCampaign { .. })),
        0
    );
    assert_eq!(t.get(c.id).await.refused, 0);
}

/// LinkedIn runs one format per campaign, a carousel card's headline is at most 45 characters,
/// and a video is uploaded as its bytes (LinkedIn takes no address to fetch it from); a video
/// views campaign shows it.
#[tokio::test]
async fn a_linkedin_campaign_is_one_format_and_its_video_is_uploaded_as_bytes() {
    let s = sponsored_world().await;
    let a = agent(&s.t.w);
    let c = s.t.open("sponsored-video", 50_000).await.unwrap();
    let claim = ads::campaign_claim(
        &s.t.w.d,
        &a,
        input(json!({"campaign_id":c.id,"expected_revision":c.revision})),
    )
    .await
    .unwrap();
    let submit = |key: &str, plan: Value| {
        let d = &s.t.w.d;
        let a = &a;
        let body = json!({"campaign_id":c.id,"claim_token":claim.claim_token,
            "request_key":key,"plan":plan});
        async move { ads::plan_submit(d, a, input(body)).await }
    };
    let video = material_of(&s.t.w, b"\0\0\0\x18ftypmp42", "video/mp4", true).await;
    let hypothesis = s.t.w.f.slot.chain.hypothesis_id;
    let video_ad = json!({"name":"Video","format":"video","material_ids":[video],
        "primary_text":"Yeni sezon başlıyor","call_to_action":"SIGN_UP",
        "hypothesis_id":hypothesis});
    let e = submit("li-mixed", s.plan(vec![video_ad.clone(), s.ad("Görsel")]))
        .await
        .unwrap_err();
    assert_eq!(
        refused_field(&e),
        (
            "ads[1].format".into(),
            "one_format_per_campaign_on_this_platform".into()
        )
    );
    let carousel = json!({"name":"Kartlar","format":"carousel","primary_text":"Yeni sezon",
        "cards":[{"material_id":s.t.image,"headline":"x".repeat(46)},
                 {"material_id":s.t.image,"headline":"İkinci"}],
        "call_to_action":"SIGN_UP","hypothesis_id":hypothesis});
    let e = submit("li-card", s.plan(vec![carousel])).await.unwrap_err();
    assert_eq!(
        refused_field(&e),
        (
            "ads[0].cards[0].headline".into(),
            "1_to_45_characters".into()
        )
    );
    assert!(s.linkedin.calls().is_empty());

    let mut plan = s.plan(vec![video_ad]);
    plan["result"] = json!("video_views");
    s.limits();
    let x = &s.linkedin;
    x.push_find_by_name(Ok(None));
    x.push_create_campaign(Ok("li:512000001:group:9".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_adset(Ok("li:512000001:campaign:7".into()));
    x.push_upload_video(Ok("urn:li:video:D4E10AQtest".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_creative(Ok("inline".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_ad(Ok("li:512000001:creative:1".into()));
    for _ in 0..3 {
        x.push_set_status(Ok(()));
    }
    let built = submit("li-video", plan).await.unwrap();
    let b = built.built.as_ref().unwrap();
    assert!(b.activated_at.is_some(), "{b:?}");
    assert_eq!(b.ads[0].uploaded, ["video:urn:li:video:D4E10AQtest"]);
    let calls = s.linkedin.calls();
    assert!(
        calls
            .iter()
            .any(|c| matches!(c, ConnectorCall::UploadVideoFile { bytes, .. } if *bytes > 0)),
        "{calls:?}"
    );
    assert!(
        !calls
            .iter()
            .any(|c| matches!(c, ConnectorCall::UploadVideo { .. }))
    );
    use jt_app::ports::ads::AdFormat;
    use jt_app::ports::connectors::{AdSetGoal, CreativeFormat};
    let adset = calls
        .iter()
        .find_map(|c| match c {
            ConnectorCall::CreateAdset { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(adset.goal, AdSetGoal::ThruPlay);
    assert_eq!(adset.options.ad_format, Some(AdFormat::Video));
    let ad = calls
        .iter()
        .find_map(|c| match c {
            ConnectorCall::CreateAd { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        ad.creative.format,
        CreativeFormat::Video {
            video: "urn:li:video:D4E10AQtest".into(),
            thumbnail: None
        }
    );
}

/// An X ad with media leads to a website and has a card title; a video is uploaded as its
/// bytes; a published X post is promoted as it is, with no link.
#[tokio::test]
async fn an_x_campaign_shows_a_video_card_or_promotes_a_published_post() {
    let mut t = ads_world().await;
    let x = Arc::new(ScriptedConnector::new(Provider::X));
    t.w.d.connectors = Arc::new(
        ScriptedRegistry::new()
            .with_connector(t.w.ads.clone())
            .with_connector(x.clone()),
    );
    let account = connection(
        &t.w,
        "x_ads",
        "18ce54d4x5t",
        &["tweet.read", "ads.read", "ads.write"],
    )
    .await;
    let a = agent(&t.w);
    let c = t.open("x-formats", 60_000).await.unwrap();
    let claim = ads::campaign_claim(
        &t.w.d,
        &a,
        input(json!({"campaign_id":c.id,"expected_revision":c.revision})),
    )
    .await
    .unwrap();
    let submit = |key: &str, plan: Value| {
        let d = &t.w.d;
        let a = &a;
        let body = json!({"campaign_id":c.id,"claim_token":claim.claim_token,
            "request_key":key,"plan":plan});
        async move { ads::plan_submit(d, a, input(body)).await }
    };
    let video = material_of(&t.w, b"\0\0\0\x18ftypmp42", "video/mp4", true).await;
    let hypothesis = t.w.f.slot.chain.hypothesis_id;
    let video_ad = json!({"name":"Video","format":"video","material_ids":[video],
        "primary_text":"Yeni sezon başlıyor","headline":"Kayıtlar açık",
        "hypothesis_id":hypothesis});
    let plan = |result: &str, destination: Value, ads: Vec<Value>| {
        json!({"ad_account":account,"result":result,"destination":destination,
            "audience":{"countries":["TR"]},
            "end_at":at(FIXED_NOW + Duration::days(7)),
            "ads":ads,"summary":"İzlenme","audience_summary":"Türkiye'deki X kullanıcıları"})
    };
    let website = json!({"kind":"website","url":"https://ornek.example/kayit"});
    let e = submit(
        "x-nolink",
        plan(
            "video_views",
            json!({"kind":"none"}),
            vec![video_ad.clone()],
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(
        refused_field(&e),
        (
            "ads[0].format".into(),
            "an_x_ad_with_media_leads_to_a_website".into()
        )
    );
    let mut untitled = video_ad.clone();
    untitled["headline"] = json!("");
    let e = submit(
        "x-untitled",
        plan("video_views", website.clone(), vec![untitled]),
    )
    .await
    .unwrap_err();
    assert_eq!(
        refused_field(&e),
        ("ads[0].headline".into(), "required_on_this_platform".into())
    );
    // A published post is of the X account the ads account speaks as.
    let poster = connection(&t.w, "x", "1700000000000000001", &["tweet.read"]).await;
    let promoted = json!({"name":"Post","format":"existing_post",
        "source_post":{"account":poster,"post_id":"1822333526255120384"},
        "hypothesis_id":hypothesis});
    let mut wrong = promoted.clone();
    wrong["source_post"]["account"] = json!(account);
    x.push_account_limits(Ok(AdAccountLimits {
        currency: "TRY".into(),
        minor_unit_exponent: 2,
        timezone: "Europe/Istanbul".into(),
        min_daily_budget_minor: 0,
        min_total_budget_minor: 0,
    }));
    let e = submit(
        "x-wrong-post",
        plan("reach", json!({"kind":"none"}), vec![wrong]),
    )
    .await
    .unwrap_err();
    assert!(
        e.details["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |f| f["reason"] == "not_a_live_account_whose_posts_this_platform_runs"
                    && f["takes"] == json!(["x"])
            ),
        "{e:?}"
    );
    assert!(x.calls().iter().all(|c| !matches!(
        c,
        ConnectorCall::CreateCampaign { .. } | ConnectorCall::UploadVideoFile { .. }
    )));

    x.push_account_limits(Ok(AdAccountLimits {
        currency: "TRY".into(),
        minor_unit_exponent: 2,
        timezone: "Europe/Istanbul".into(),
        min_daily_budget_minor: 0,
        min_total_budget_minor: 0,
    }));
    x.push_find_by_name(Ok(None));
    x.push_create_campaign(Ok("xa:18ce54d4x5t:campaign:hwtbm".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_adset(Ok("xa:18ce54d4x5t:line:8v7jo".into()));
    x.push_upload_video(Ok("13_1880028106020515841".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_creative(Ok("card://1321554298900107264".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_ad(Ok("xa:18ce54d4x5t:ad:8v7jo:1".into()));
    for _ in 0..3 {
        x.push_set_status(Ok(()));
    }
    let built = submit("x-video", plan("video_views", website, vec![video_ad]))
        .await
        .unwrap();
    let b = built.built.as_ref().unwrap();
    assert!(b.activated_at.is_some(), "{b:?}");
    assert_eq!(b.ads[0].uploaded, ["video:13_1880028106020515841"]);
    use jt_app::ports::connectors::{AdObjective, CreativeFormat};
    let calls = x.calls();
    assert!(
        calls
            .iter()
            .any(|c| matches!(c, ConnectorCall::UploadVideoFile { .. }))
    );
    let campaign = calls
        .iter()
        .find_map(|c| match c {
            ConnectorCall::CreateCampaign { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(campaign.objective, AdObjective::VideoViews);
    let ad = calls
        .iter()
        .find_map(|c| match c {
            ConnectorCall::CreateAd { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        ad.creative.format,
        CreativeFormat::Video {
            video: "13_1880028106020515841".into(),
            thumbnail: None
        }
    );
}

/// A claim carries what feeds the ad plan: social's recent posts and their results, the most
/// engaging first; older ones and other modules' records stay out.
#[tokio::test]
async fn a_claim_carries_the_recent_posts_and_their_results_most_engaging_first() {
    use jt_app::ports::flow::FlowRecordRow;
    let t = ads_world().await;
    let a = agent(&t.w);
    let ws = t.w.ctx.workspace_id;
    let now = t.w.ctx.now;
    let row =
        |producer: &str, kind: &str, key: &str, engagements: i64, days_ago: i64| FlowRecordRow {
            id: Uuid::now_v7(),
            kind: kind.into(),
            producer: producer.into(),
            title: key.into(),
            summary: String::new(),
            link: None,
            data: json!({"metrics":{"engagements":engagements}}),
            inputs: vec![],
            request_key: key.into(),
            created_by: t.w.ctx.actor.clone(),
            created_at: now - Duration::days(days_ago),
        };
    let rows = vec![
        row("social", "post", "post-1", 0, 1),
        row("social", "post", "post-old", 0, 20),
        row("social", "result", "quiet", 3, 1),
        row("social", "result", "loud", 40, 2),
        row("social", "result", "old", 99, 20),
        row("materials", "material", "m", 0, 1),
    ];
    t.w.uow
        .edit(|s| s.flow.records.extend(rows.into_iter().map(|r| (ws, r))));
    let c = t.open("fed", 50_000).await.unwrap();
    let claim = ads::campaign_claim(
        &t.w.d,
        &a,
        input(json!({"campaign_id":c.id,"expected_revision":c.revision})),
    )
    .await
    .unwrap();
    let titles = |v: &[jt_app::usecases::flow::RecordOut]| {
        v.iter().map(|r| r.title.clone()).collect::<Vec<_>>()
    };
    assert_eq!(titles(&claim.inputs.posts), vec!["post-1"]);
    assert_eq!(titles(&claim.inputs.results), vec!["loud", "quiet"]);
}

/// A Google plan without keywords is a Demand Gen campaign: its image ad carries several images,
/// a business name and a logo, each uploaded to Google, on the channels the plan picks; a
/// Performance Max ad needs two images at least.
#[tokio::test]
async fn a_google_demand_gen_ad_uploads_its_images_and_logo_on_the_channels_picked() {
    use jt_app::ports::connectors::{AdPlacements, AdPlatform, CampaignKind, CreativeFormat};
    let s = search_world().await;
    let a = agent(&s.t.w);
    let c = s.t.open("demand-gen", 50_000).await.unwrap();
    let claim = ads::campaign_claim(
        &s.t.w.d,
        &a,
        input(json!({"campaign_id":c.id,"expected_revision":c.revision})),
    )
    .await
    .unwrap();
    let submit = |key: &str, plan: Value| {
        let d = &s.t.w.d;
        let a = &a;
        let body = json!({"campaign_id":c.id,"claim_token":claim.claim_token,
            "request_key":key,"plan":plan});
        async move { ads::plan_submit(d, a, input(body)).await }
    };
    let png = b"\x89PNG\r\n\x1a\n";
    let first = material_of(&s.t.w, png, "image/png", true).await;
    let second = material_of(&s.t.w, png, "image/png", true).await;
    let logo = material_of(&s.t.w, png, "image/png", true).await;
    let ad = json!({"name":"Figür","material_ids":[first, second],"logo":logo,
        "business_name":"Figurunica","headlines":["Kendi figürün"],
        "descriptions":["Fotoğraftan elde boyanmış figür."],"call_to_action":"SHOP_NOW",
        "hypothesis_id":s.t.w.f.slot.chain.hypothesis_id});
    let plan = |ad: Value| {
        let mut plan = s.plan(vec![ad]);
        plan.as_object_mut().unwrap().remove("keywords");
        plan["placements"] = json!({"platforms":["youtube_shorts","discover"]});
        plan
    };

    // Performance Max shows one set of images everywhere: it needs two at least, and picks
    // its own places.
    let mut pmax = plan(ad.clone());
    pmax["campaign_type"] = json!("performance_max");
    pmax["result"] = json!("conversions");
    pmax["ads"][0]["material_ids"] = json!([first]);
    let e = submit("pmax-one", pmax.clone()).await.unwrap_err();
    assert_eq!(
        refused_field(&e),
        (
            "ads[0].material_ids".into(),
            "a_1.91:1_and_a_1:1_image_at_least".into()
        )
    );
    pmax["ads"][0]["material_ids"] = json!([first, second]);
    pmax["ads"][0]["headlines"] = json!(["Kendi figürün", "Elde boyanmış", "Hediye"]);
    pmax["ads"][0]["long_headlines"] = json!(["Kendi figürün, elde boyanmış"]);
    pmax["ads"][0]["descriptions"] = json!(["Fotoğraftan figür.", "Türkiye'ye kargo."]);
    let e = submit("pmax-placed", pmax).await.unwrap_err();
    assert_eq!(
        refused_field(&e),
        ("placements".into(), "not_for_this_campaign_type".into())
    );
    let mut no_logo = ad.clone();
    no_logo.as_object_mut().unwrap().remove("logo");
    let e = submit("dg-no-logo", plan(no_logo)).await.unwrap_err();
    assert_eq!(
        refused_field(&e),
        (
            "ads[0].logo".into(),
            "required_for_this_campaign_type".into()
        )
    );

    s.limits(0);
    let x = &s.google;
    x.push_find_by_name(Ok(None));
    x.push_create_campaign(Ok("g-cmp".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_adset(Ok("g-grp".into()));
    x.push_upload_image(Ok("customers/1/assets/1".into()));
    x.push_upload_image(Ok("customers/1/assets/2".into()));
    x.push_upload_image(Ok("customers/1/assets/3".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_creative(Ok("inline".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_ad(Ok("g-ad-0".into()));
    for _ in 0..3 {
        x.push_set_status(Ok(()));
    }
    let built = submit("dg", plan(ad)).await.unwrap();
    let b = built.built.as_ref().unwrap();
    assert!(b.activated_at.is_some(), "{b:?}");
    let calls = s.google.calls();
    assert_eq!(
        calls
            .iter()
            .filter(|c| matches!(c, ConnectorCall::UploadImage { .. }))
            .count(),
        3,
        "both images and the logo: {calls:?}"
    );
    let campaign = calls
        .iter()
        .find_map(|c| match c {
            ConnectorCall::CreateCampaign { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(campaign.kind, CampaignKind::DemandGen);
    let adset = calls
        .iter()
        .find_map(|c| match c {
            ConnectorCall::CreateAdset { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(adset.options.kind, CampaignKind::DemandGen);
    assert_eq!(
        adset.placements,
        AdPlacements::Platforms(vec![AdPlatform::YoutubeShorts, AdPlatform::Discover])
    );
    assert!(adset.keywords.is_empty());
    let made = calls
        .iter()
        .find_map(|c| match c {
            ConnectorCall::CreateAd { spec, .. } => Some(spec.clone()),
            _ => None,
        })
        .unwrap();
    let creative = made.creative;
    assert_eq!(creative.format, CreativeFormat::Image);
    assert_eq!(creative.image.as_deref(), Some("customers/1/assets/1"));
    assert_eq!(creative.brand.business_name.as_deref(), Some("Figurunica"));
    assert_eq!(creative.brand.images, ["customers/1/assets/2"]);
    assert_eq!(creative.brand.logo.as_deref(), Some("customers/1/assets/3"));
    assert_eq!(creative.headlines, ["Kendi figürün"]);
}

/// An ad added to a running campaign that the provider refuses for good is that ad's failure
/// alone: the campaign runs on and is still read, and a fix builds the ad again. A campaign held
/// for such an ad before (when the failure was the campaign's) is let go on by the watch.
#[tokio::test]
async fn an_added_ad_the_provider_refuses_fails_alone_and_the_campaign_runs_on() {
    let t = ads_world().await;
    let a = agent(&t.w);
    let c = t.running("added", 50_000, 1).await;
    assert!(c.built.as_ref().unwrap().activated_at.is_some());
    let x = &t.w.ads;
    x.push_upload_image(Ok("hash-1".into()));
    x.push_find_by_name(Ok(None));
    x.push_create_creative(Err(ConnectorError::permanent(
        "Instagram video must be uploaded to Facebook",
    )));
    let added = ads::campaign_move(
        &t.w.d,
        &a,
        input(json!({"campaign_id":c.id,"request_key":"add-reel",
            "move":{"kind":"add_ad","ad":t.ad("Reel"),"reason":"Reels'i de deneyelim"}})),
    )
    .await
    .unwrap();
    let built = added.built.as_ref().unwrap();
    assert!(built.failed.is_none(), "{:?}", built.failed);
    assert_eq!(built.ads[0].ad_id.as_deref(), Some("ad-0"));
    assert_eq!(built.ads[1].status, BuiltAdStatus::Disapproved);
    assert!(
        built.ads[1]
            .failed
            .as_deref()
            .is_some_and(|f| f.starts_with("creative: ")),
        "{:?}",
        built.ads[1]
    );
    assert_ne!(Ads::state(&added), CampaignState::Held);

    // The campaign is still read, and the failed ad is not built again by the watch.
    let later = FIXED_NOW + Duration::hours(2);
    t.provider(
        &[("ad-0", ProviderAdStatus::Active, None)],
        vec![day("ad-0", 0, 1_000, Some(3))],
    );
    let creatives = t.calls(|c| matches!(c, ConnectorCall::CreateCreative { .. }));
    watch_all(&t.w.d, t.w.f.ws, later).await.unwrap();
    let read = t.get(c.id).await;
    assert!(read.built.as_ref().unwrap().watched_at.is_some());
    assert_eq!(
        t.calls(|c| matches!(c, ConnectorCall::CreateCreative { .. })),
        creatives
    );

    // A fix builds it again, and it starts with the campaign.
    t.one_ad(1);
    t.w.ads.push_set_status(Ok(()));
    let agent_later = Ctx {
        now: later,
        ..a.clone()
    };
    let fixed = ads::campaign_move(
        &t.w.d,
        &agent_later,
        input(json!({"campaign_id":c.id,"request_key":"fix-reel",
            "move":{"kind":"fix_ad","ad":1,"with":t.ad("Reels, görsel"),
                    "reason":"Görselle deneyelim"}})),
    )
    .await
    .unwrap();
    let ad = &fixed.built.as_ref().unwrap().ads[1];
    assert!(ad.failed.is_none());
    assert_eq!(ad.ad_id.as_deref(), Some("ad-1"));

    // A campaign held for an added ad before this change: the watch moves the failure to the ad.
    let held = t.running("held", 20_000, 1).await;
    t.w.uow.edit(|s| {
        let stored = s
            .ads_campaigns
            .iter_mut()
            .find(|s| s.campaign.id == held.id)
            .unwrap();
        let plan = stored.campaign.plan.as_mut().unwrap();
        let first = plan.ads[0].clone();
        plan.ads.push(first);
        let built = stored.campaign.built.as_mut().unwrap();
        let mut extra = built.ads[0].clone();
        extra.index = 1;
        extra.ad_id = None;
        extra.creative_id = None;
        built.ads.push(extra);
        built.failed = Some("creative: Instagram video must be uploaded to Facebook".into());
    });
    assert_eq!(Ads::state(&t.get(held.id).await), CampaignState::Held);
    t.provider(&[("ad-0", ProviderAdStatus::Active, None)], vec![]);
    t.provider(&[("ad-0", ProviderAdStatus::Active, None)], vec![]);
    watch_all(&t.w.d, t.w.f.ws, later).await.unwrap();
    let healed = t.get(held.id).await;
    let built = healed.built.as_ref().unwrap();
    assert!(built.failed.is_none());
    assert!(built.ads[1].failed.is_some());
    assert_ne!(Ads::state(&healed), CampaignState::Held);
}

#[tokio::test]
async fn a_plans_own_rule_stops_it_and_the_book_says_what_it_really_cost() {
    let t = ads_world().await;
    let a = agent(&t.w);
    let c = t.open("rule", 50_000).await.unwrap();
    t.limits();
    t.build(1);
    let mut plan = t.plan(vec![t.ad("Bir")]);
    plan["stop_rule"] = json!({"max_cost_per_result_minor": 2_000, "after_spend_minor": 5_000});
    let c = t.submit(&a, &c, "rule-plan", plan).await.unwrap();
    assert!(c.built.is_some());
    let active = [("ad-0", ProviderAdStatus::Active, None)];

    // Dear, but too little spent to say so.
    t.provider(&active, vec![day("ad-0", 0, 4_000, Some(1))]);
    watch_all(&t.w.d, t.w.f.ws, FIXED_NOW + Duration::hours(2))
        .await
        .unwrap();
    assert_eq!(Ads::state(&t.get(c.id).await), CampaignState::Live);

    // 60 a result where the plan allows 20.
    t.w.ads.push_set_status(Ok(()));
    t.provider(&active, vec![day("ad-0", 0, 6_000, Some(1))]);
    watch_all(&t.w.d, t.w.f.ws, FIXED_NOW + Duration::hours(4))
        .await
        .unwrap();
    let stopped = t.get(c.id).await;
    assert_eq!(Ads::state(&stopped), CampaignState::Paused);
    assert_eq!(stopped.stop.as_ref().unwrap().by, StopBy::Rule);
    assert_eq!(
        t.statuses().last().unwrap(),
        &("cmp-1".to_owned(), AdStatus::Paused)
    );

    // Once the tax is known, the month shows what the business really pays.
    let book = ads::book::tax_set(&t.w.d, &t.w.ctx, input(json!({"tax_percent": 20})))
        .await
        .unwrap();
    assert_eq!(book.months[0].spent_minor, 6_000);
    let month = serde_json::to_value(&book.months[0]).unwrap();
    assert!(
        month
            .as_object()
            .unwrap()
            .values()
            .any(|v| v == &json!(7_200)),
        "{month}"
    );
}
