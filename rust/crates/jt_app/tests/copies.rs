//! Two calendars side by side in one workspace (`usecases::copies`, issue #772): each has its own
//! accounts and records, all of them are read together, and a file kept for one never goes out on
//! an account of the other, whoever plans it and whenever it was planned.
#[path = "support/studio.rs"]
mod support;
use jt_app::{
    ctx::Ctx,
    error::{AppError, ErrorCode},
    ports::{UnitOfWork, files::StoredFile},
    usecases::{
        copies::{self, SaveInput},
        materials::library,
        modules::{self, InstallInput, Keep, ModuleConfig, ModulesOut},
        social,
        social::{posts, publish},
        studio::work,
    },
};
use jt_capability::CapabilityId;
use jt_connector::{Credential, Provider};
use jt_studio::*;
use jt_tenancy::UserId;
use jt_testkit::fakes::{
    ConnectorCall, FIXED_NOW, FixedClock, ScriptedConnector, ScriptedRegistry, files::MemoryFiles,
};
use serde_json::{Value, json};
use std::{collections::BTreeSet, sync::Arc};
use support::*;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

fn input<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}

/// A workspace with two connected accounts, and the calendar installed.
struct Shop {
    w: World,
    x: Arc<ScriptedConnector>,
    first: CapabilityId,
    second: CapabilityId,
}

async fn shop() -> Shop {
    let mut w = world().await;
    let x = Arc::new(ScriptedConnector::new(Provider::X));
    w.d.connectors = Arc::new(
        ScriptedRegistry::new()
            .with_connector(w.ads.clone())
            .with_connector(x.clone()),
    );
    w.d.files = Arc::new(MemoryFiles::default());
    w.uow.edit(|s| s.materials = Default::default());
    let first = w.f.slot.capability_id;
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    let mut c = r.capabilities().find(first).await.unwrap().unwrap();
    let second = CapabilityId::new_v7();
    c.id = second;
    c.name = "Second account".into();
    c.external_id = Some("second".into());
    r.capabilities().insert(c, None).await.unwrap();
    let cred = Credential::OAuth {
        access_token: "test".into(),
        refresh_token: None,
        expires_at: None,
        scopes: vec!["tweet.read".into(), "tweet.write".into()],
    };
    let sealed = serde_json::to_vec(&cred).unwrap();
    let sealed = w.d.seal.seal(w.f.ws, &sealed).unwrap();
    r.capabilities()
        .set_sealed(second, Some(sealed), FIXED_NOW)
        .await
        .unwrap();
    r.commit().await.unwrap();
    modules::install(&w.d, &w.ctx, "social", InstallInput { blueprint: None })
        .await
        .unwrap();
    Shop {
        w,
        x,
        first,
        second,
    }
}

impl Shop {
    async fn save(
        &self,
        id: Option<(&str, u32)>,
        name: &str,
        accounts: &[CapabilityId],
    ) -> Result<ModulesOut, AppError> {
        let input = SaveInput {
            copy_id: id.map(|(id, _)| id.to_owned()),
            revision: id.map(|(_, r)| r),
            name: name.into(),
            config: ModuleConfig {
                capability_ids: accounts.to_vec(),
                ..Default::default()
            },
        };
        copies::save(&self.w.d, &self.w.ctx, "social", input, Keep::default()).await
    }

    /// A second calendar with the second account.
    async fn copy(&self) -> String {
        let out = self.save(None, "Prints", &[self.second]).await.unwrap();
        out.copies[0].id.clone()
    }

    /// A genel image a person freed.
    async fn material(&self) -> Material {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend(Uuid::now_v7().as_bytes());
        let upload = MediaUpload {
            bytes,
            mime: "image/png".into(),
            filename: "material.png".into(),
        };
        let files = &self.w.d.files;
        let file: StoredFile = files
            .put(self.w.f.ws, FileId::new_v7(), upload)
            .await
            .unwrap();
        let olay = jt_testkit::studio_contract::confirmed_olay(self.w.f.ws);
        let mut m = jt_testkit::studio_contract::eligible_material(&olay, file.id);
        m.binding = Binding::Genel;
        m.freed = Some(HumanMark {
            by: UserId::new_v7(),
            at: FIXED_NOW,
        });
        let mut r = self.w.uow.tenant(self.w.f.ws).await.unwrap();
        r.studio().save_file(file).await.unwrap();
        r.studio_materials()
            .insert_material(m.clone())
            .await
            .unwrap();
        r.commit().await.unwrap();
        m
    }

    async fn keep(&self, m: &Material, kept_for: Option<&str>) -> Result<Material, AppError> {
        let i = json!({"material_id":m.id,"expected_revision":m.revision,"kept_for":kept_for});
        library::material_tag(&self.w.d, &self.w.ctx, input(i)).await
    }

    async fn plan(
        &self,
        account: CapabilityId,
        m: &Material,
        at: OffsetDateTime,
    ) -> Result<posts::PostOut, AppError> {
        let i = json!({"capability_id":account,"publish_at":rfc(at),"format":"feed_post",
            "material_ids":[m.id],"text":"Yeni sezon","request_key":Uuid::now_v7().to_string()});
        social::post_plan(&self.w.d, &self.w.ctx, input(i)).await
    }

    async fn posts(&self, module_id: Option<&str>) -> BTreeSet<CapabilityId> {
        let q = input(json!({ "module_id": module_id }));
        let out = posts::posts_list(&self.w.d, &self.w.ctx, q).await.unwrap();
        out.posts.iter().map(|p| p.slot.capability_id).collect()
    }

    async fn accounts(&self, module_id: Option<&str>) -> BTreeSet<CapabilityId> {
        let i = input(json!({ "module_id": module_id }));
        let out = social::accounts_list(&self.w.d, &self.w.ctx, i)
            .await
            .unwrap();
        out.iter().map(|a| a.capability_id).collect()
    }

    /// What `tool` is run with at the address `at`.
    async fn at(&self, at: &str, tool: &str, arguments: Value) -> Result<Value, AppError> {
        copies::arguments_at(&self.w.d, self.w.f.ws, Some(at), tool, arguments).await
    }
}

fn rfc(at: OffsetDateTime) -> String {
    at.format(&time::format_description::well_known::Rfc3339)
        .unwrap()
}

fn only(id: CapabilityId) -> BTreeSet<CapabilityId> {
    BTreeSet::from([id])
}

const SOON: OffsetDateTime = FIXED_NOW.saturating_add(Duration::hours(1));

#[tokio::test]
async fn two_calendars_stand_side_by_side_and_together() {
    let s = shop().await;
    let before = modules::list(&s.w.d, &s.w.ctx).await.unwrap();
    // A workspace with one calendar reads as it always did.
    assert!(
        serde_json::to_value(&before)
            .unwrap()
            .get("copies")
            .is_none()
    );
    let copy = s.copy().await;
    assert_eq!(copies::module_of(&copy), "social");
    let m = s.material().await;
    s.plan(s.first, &m, SOON).await.unwrap();
    s.plan(s.second, &m, SOON).await.unwrap();

    let both = BTreeSet::from([s.first, s.second]);
    assert_eq!(s.posts(None).await, both);
    assert_eq!(s.posts(Some("social")).await, only(s.first));
    assert_eq!(s.posts(Some(&copy)).await, only(s.second));
    assert_eq!(s.accounts(None).await, both);
    assert_eq!(s.accounts(Some("social")).await, only(s.first));
    assert_eq!(s.accounts(Some(&copy)).await, only(s.second));
    let pending = |id: &str| input(json!({ "module_id": id }));
    let mine = work::pending_of(&s.w.d, &s.w.ctx, pending(&copy))
        .await
        .unwrap();
    assert!(!mine.slots.is_empty());
    assert!(mine.slots.iter().all(|p| p.slot.capability_id == s.second));
    let unknown = input(json!({"module_id":"social-copy-00000000"}));
    let e = social::accounts_list(&s.w.d, &s.w.ctx, unknown)
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "unknown_copy");

    // Taken away, its account and what is planned there are the calendar's own again.
    let out = copies::remove(&s.w.d, &s.w.ctx, &copy).await.unwrap();
    assert!(out.copies.is_empty());
    assert_eq!(s.posts(Some("social")).await, both);
}

#[tokio::test]
async fn an_account_stands_in_one_copy_and_a_copy_has_a_name_of_its_own() {
    let s = shop().await;
    let copy = s.copy().await;
    let e = s.save(None, "Other", &[s.second]).await.unwrap_err();
    assert_eq!(e.details["reason"], "account_in_another_copy");
    assert_eq!(e.details["name"], "Prints");
    let e = s.save(None, "prints", &[]).await.unwrap_err();
    assert_eq!(e.details["reason"], "name_taken");
    let e = s
        .save(Some((&copy, 7)), "Prints", &[s.second])
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
    let both = [s.first, s.second];
    let out = s.save(Some((&copy, 1)), "All prints", &both).await.unwrap();
    assert_eq!((out.copies.len(), out.copies[0].revision), (1, 2));
    // Only the calendar stands twice for now.
    let one = SaveInput {
        copy_id: None,
        revision: None,
        name: "Second inbox".into(),
        config: ModuleConfig::default(),
    };
    let e = copies::save(&s.w.d, &s.w.ctx, "inbox", one, Keep::default())
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "module_not_copyable");
    // Whoever may not manage the workspace's accounts may not make one.
    let ctx = Ctx {
        permissions: Default::default(),
        ..s.w.ctx.clone()
    };
    let e = copies::remove(&s.w.d, &ctx, &copy).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
}

#[tokio::test]
async fn a_file_kept_for_one_calendar_is_refused_on_the_others_accounts() {
    let s = shop().await;
    let copy = s.copy().await;
    let shared = s.material().await;
    let kept = s.material().await;
    let kept = s.keep(&kept, Some(&copy)).await.unwrap();

    // Before planning, a time says it.
    let ask = json!({"capability_id":s.first,"format":"feed_post","publish_at":rfc(SOON),
        "material_ids":[kept.id]});
    let out = social::time_check(&s.w.d, &s.w.ctx, input(ask))
        .await
        .unwrap();
    assert_eq!(out.reason, Some("material_kept_elsewhere"));
    // An address carries the same list as one text.
    let ask = json!({"capability_id":s.first,"format":"feed_post","publish_at":rfc(SOON),
        "material_ids":format!("{},{}", shared.id, kept.id)});
    let out = social::time_check(&s.w.d, &s.w.ctx, input(ask))
        .await
        .unwrap();
    assert_eq!(out.reason, Some("material_kept_elsewhere"));
    // Planning refuses it, naming the calendar it is kept for.
    let e = s.plan(s.first, &kept, SOON).await.unwrap_err();
    let item = &e.details["items"][0];
    assert_eq!(item["reason"], "material_kept_elsewhere", "{e:?}");
    assert_eq!(item["kept_for_name"], "Prints", "{e:?}");
    s.plan(s.second, &kept, SOON).await.unwrap();
    // One that says nothing goes out in both.
    let later = SOON + Duration::hours(6);
    s.plan(s.first, &shared, later).await.unwrap();
    s.plan(s.second, &shared, later).await.unwrap();

    // The library of one calendar leaves out what is kept for the other.
    let list = async |id: &str| -> BTreeSet<MaterialId> {
        let q = input(json!({ "module_id": id }));
        let out = library::materials_list(&s.w.d, &s.w.ctx, q).await.unwrap();
        out.materials.iter().map(|m| m.id).collect()
    };
    assert_eq!(list("social").await, BTreeSet::from([shared.id]));
    assert_eq!(list(&copy).await, BTreeSet::from([shared.id, kept.id]));

    // A copy taken away keeps nothing back.
    copies::remove(&s.w.d, &s.w.ctx, &copy).await.unwrap();
    let day = SOON + Duration::days(1);
    s.plan(s.first, &kept, day).await.unwrap();
    let other = s.keep(&shared, Some(&copy)).await.unwrap_err();
    assert_eq!(other.details["reason"], "unknown_copy");
}

/// Kept after its post was planned: the publisher holds the post, so the rule cannot be stepped
/// around by the order of things.
#[tokio::test]
async fn a_post_planned_before_its_file_was_kept_elsewhere_does_not_go_out() {
    let mut s = shop().await;
    let copy = s.copy().await;
    let m = s.material().await;
    let post = s.plan(s.first, &m, SOON).await.unwrap();
    let target = jt_app::ports::studio::ApprovalTarget::Slot(post.slot.id);
    let kept = s.keep(&m, Some(&copy)).await.unwrap();
    s.w.d.clock = Arc::new(FixedClock(SOON));
    publish::publish_due(&s.w.d, s.w.f.ws).await.unwrap();
    let sent = |x: &ScriptedConnector| {
        x.calls()
            .iter()
            .filter(|c| matches!(c, ConnectorCall::Publish { .. }))
            .count()
    };
    assert_eq!(sent(&s.x), 0);
    let ctx = Ctx {
        now: SOON,
        ..s.w.ctx.clone()
    };
    let held = work::pending(&s.w.d, &ctx).await.unwrap().blockers;
    let hold = held
        .iter()
        .find(|b| b.target == target && b.reason == "material_check_hold")
        .expect("the post is held");
    let finding = &hold.details.as_ref().unwrap()[0];
    assert_eq!(finding["code"], "material_kept_elsewhere");
    assert_eq!(finding["name"], "Prints");
    // Let go again, nothing holds it.
    s.keep(&kept, None).await.unwrap();
    let held = work::pending(&s.w.d, &ctx).await.unwrap().blockers;
    assert!(held.iter().all(|b| b.target != target));
}

#[tokio::test]
async fn an_address_reads_and_touches_its_own_calendar_only() {
    let s = shop().await;
    let list = "jeeta_studio_posts_list";
    // One calendar: its address is as it was.
    assert_eq!(s.at("social", list, json!({})).await.unwrap(), json!({}));
    let copy = s.copy().await;
    let m = s.material().await;
    let post = s.plan(s.first, &m, SOON).await.unwrap();

    let filled = s.at(&copy, list, json!({})).await.unwrap();
    assert_eq!(filled["module_id"], json!(copy));
    let filled = s.at("social", list, json!({})).await.unwrap();
    assert_eq!(filled["module_id"], "social");

    let slot = post.slot.id;
    for (tool, arguments) in [
        (list, json!({"module_id":"social"})),
        ("jeeta_social_post_plan", json!({"capability_id":s.first})),
        ("jeeta_studio_slot_cancel", json!({"slot_id":slot})),
        ("jeeta_studio_approve", json!({"target":{"slot":slot}})),
        (
            "jeeta_panel_do",
            json!({"step":"studio.slot_cancel","input":{"slot_id":slot}}),
        ),
    ] {
        let e = s.at(&copy, tool, arguments.clone()).await.unwrap_err();
        assert_eq!(e.details["reason"], "other_calendar", "{tool}");
        assert_eq!(e.details["module_id"], "social", "{tool}");
        s.at("social", tool, arguments).await.unwrap();
    }
    // What is kept for one calendar is not let go at the other's address.
    let m = s.keep(&m, Some("social")).await.unwrap();
    let free = json!({"material_id":m.id,"expected_revision":m.revision,"kept_for":null});
    let tag = "jeeta_studio_material_tag";
    let e = s.at(&copy, tag, free.clone()).await.unwrap_err();
    assert_eq!(e.details["reason"], "other_calendar");
    s.at("social", tag, free).await.unwrap();
    // The workspace's own address reads everything, and knows the copy as its module on the map.
    let d = &s.w.d;
    let emit = json!({"module_id":copy});
    let out = copies::arguments_at(d, s.w.f.ws, None, "jeeta_flow_emit", emit)
        .await
        .unwrap();
    assert_eq!(out["module_id"], "social");
}
