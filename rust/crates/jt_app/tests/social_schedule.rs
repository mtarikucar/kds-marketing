//! A finished content package goes out without a person (design 2026-11-10 §7.2): its versions
//! wait for a time, the social agent gives each one an account and a time through one use case,
//! and the unchanged posting engine plans, checks and publishes it.
#[path = "support/studio.rs"]
mod support;
use jt_app::{
    ctx::Ctx,
    error::ErrorCode,
    ports::{
        UnitOfWork,
        connectors::{
            AccountMailbox, AccountMetrics, MailMessage, OwnPost, OwnPostKind, OwnPostsPage,
            PublishReceipt, SendReceipt,
        },
        files::StoredFile,
        production_projects::*,
    },
    usecases::{
        content,
        content::projects,
        jobs, social,
        social::publish,
        work::{self, WorkKind},
    },
};
use jt_connector::{Cause, ConnectorError, MailTls, Provider};
use jt_ledger::Actor;
use jt_studio::*;
use jt_tenancy::{AgentConnectionId, Permission, UserId};
use jt_testkit::fakes::{
    ConnectorCall, FIXED_NOW, FakeAppConfig, FixedClock, ScriptedConnector, ScriptedRegistry,
    files::MemoryFiles,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};
use support::*;
use time::{OffsetDateTime, macros::datetime};
use uuid::Uuid;

fn input<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}

/// The Studio world with a real file store, an empty library, and its X account's scripted
/// provider.
async fn social_world() -> (World, Arc<ScriptedConnector>) {
    let mut w = world().await;
    let x = Arc::new(ScriptedConnector::new(Provider::X));
    w.d.connectors = Arc::new(
        ScriptedRegistry::new()
            .with_connector(w.ads.clone())
            .with_connector(x.clone()),
    );
    w.d.files = Arc::new(MemoryFiles::default());
    w.uow.edit(|s| s.materials = Default::default());
    (w, x)
}

fn sent() -> PublishReceipt {
    PublishReceipt {
        external_id: "post-1".into(),
        url: None,
    }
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

/// A shareable, publishable image with its bytes stored: of a confirmed workshop on FIXED_NOW's
/// day when `of_olay`, else genel and freed by a person.
async fn material(w: &World, of_olay: bool) -> Material {
    // A PNG signature, then bytes of its own: one file is one material.
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend(Uuid::now_v7().as_bytes());
    let file: StoredFile =
        w.d.files
            .put(
                w.f.ws,
                FileId::new_v7(),
                MediaUpload {
                    bytes,
                    mime: "image/png".into(),
                    filename: "material.png".into(),
                },
            )
            .await
            .unwrap();
    let olay = jt_testkit::studio_contract::confirmed_olay(w.f.ws);
    let mut m = jt_testkit::studio_contract::eligible_material(&olay, file.id);
    if !of_olay {
        m.binding = Binding::Genel;
        m.freed = Some(HumanMark {
            by: UserId::new_v7(),
            at: FIXED_NOW,
        });
    }
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    r.studio().save_file(file).await.unwrap();
    if of_olay {
        r.studio_materials().insert_olay(olay).await.unwrap();
    }
    r.studio_materials()
        .insert_material(m.clone())
        .await
        .unwrap();
    r.commit().await.unwrap();
    m
}

fn version(w: &World, m: &Material, patch: Value) -> Value {
    let mut v = json!({"format":"feed_post","text":"Yeni sezon başlıyor","tags":["seramik"],
        "material_ids":[m.id],"hypothesis_id":w.f.slot.chain.hypothesis_id});
    v.as_object_mut()
        .unwrap()
        .extend(patch.as_object().unwrap().clone());
    v
}

/// An area a person opened and an agent finished with `versions`.
async fn finished(
    w: &World,
    key: &str,
    materials: &[&Material],
    versions: Vec<Value>,
) -> ProductionProject {
    finished_as(w, &w.ctx, key, materials, versions).await
}

/// An area `opener` opened and an agent finished with `versions`.
async fn finished_as(
    w: &World,
    opener: &Ctx,
    key: &str,
    materials: &[&Material],
    versions: Vec<Value>,
) -> ProductionProject {
    let p = projects::project_create(
        &w.d,
        opener,
        input(json!({"request_key":key,"brief":"Yeni sezonu duyur",
            "material_ids":materials.iter().map(|m| m.id).collect::<Vec<_>>()})),
    )
    .await
    .unwrap();
    let a = agent(w);
    let c = content::area_claim(
        &w.d,
        &a,
        input(json!({"project_id":p.id,"expected_revision":p.revision})),
    )
    .await
    .unwrap();
    content::area_deliver(
        &w.d,
        &a,
        input(json!({"project_id":p.id,"claim_token":c.claim_token,"request_key":format!("{key}-delivery"),
            "summary":"Hazır","versions":versions})),
    )
    .await
    .unwrap()
    .project
}

const WHEN: OffsetDateTime = datetime!(2026-10-24 10:00 UTC);

fn schedule_input(
    p: &ProductionProject,
    version: usize,
    w: &World,
    at: OffsetDateTime,
    key: &str,
) -> Value {
    json!({"project_id":p.id,"version_id":p.packages.last().unwrap().versions[version].id,
        "capability_id":w.f.slot.capability_id,
        "publish_at":at.format(&time::format_description::well_known::Rfc3339).unwrap(),
        "request_key":key})
}

#[tokio::test]
async fn a_finished_version_waits_is_scheduled_ready_and_goes_out_through_the_publisher() {
    let (mut w, x) = social_world().await;
    let m = material(&w, true).await;
    let p = finished(&w, "launch", &[&m], vec![version(&w, &m, json!({}))]).await;
    let a = agent(&w);

    // It waits for a time, with the account that can take it, and is the agent's work.
    let waiting = social::versions_waiting(&w.d, &a, input(json!({})))
        .await
        .unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].project_id, p.id);
    assert_eq!(waiting[0].goal, "Yeni sezonu duyur");
    let v = &waiting[0].versions[0];
    assert_eq!(v.version_id, p.packages[0].versions[0].id);
    assert_eq!(v.accounts, [w.f.slot.capability_id]);
    // Nothing of the account is measured yet: the hours that hold for most accounts.
    let hours = &v.good_hours[&w.f.slot.capability_id];
    assert!(hours.iter().map(|h| h.hour).eq([18, 12, 9]));
    let items = work::pending(&w.d, &a).await.unwrap().items;
    let item = items
        .iter()
        .find(|i| matches!(i.kind, WorkKind::SocialSchedule { .. }))
        .expect("the waiting version is the agent's work");
    assert!(
        matches!(item.kind, WorkKind::SocialSchedule { project_id, version_id }
        if project_id == p.id && version_id == v.version_id)
    );
    assert!(item.hint.contains("jeeta_social_version_schedule"));
    // A person has nothing to do about it.
    assert!(
        !work::pending(&w.d, &w.ctx)
            .await
            .unwrap()
            .items
            .iter()
            .any(|i| matches!(i.kind, WorkKind::SocialSchedule { .. }))
    );

    // One call plans the post and makes its slot ready with the version as its piece.
    let out = social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, WHEN, "time-1")))
        .await
        .unwrap();
    let slot = out.publication.slot.clone();
    assert_eq!(slot.state, SlotState::Ready);
    assert_eq!(out.publication.post.publish_at, WHEN);
    assert_eq!(out.publication.post.format, PostFormat::FeedPost);
    assert_eq!(out.project.packages[0].versions[0].slot_id, Some(slot.id));
    let s = w.uow.snapshot();
    let piece = s
        .studio
        .pieces
        .iter()
        .find(|(id, _)| *id == slot.id)
        .map(|(_, p)| p.clone())
        .expect("the version is the slot's piece");
    assert_eq!(piece.text, "Yeni sezon başlıyor\n\n#seramik");
    assert_eq!(piece.media, [MediaAsset::File { id: m.file_id }]);
    // Nothing waits any more: no work, no waiting package.
    assert!(
        social::versions_waiting(&w.d, &a, input(json!({})))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        !work::pending(&w.d, &a)
            .await
            .unwrap()
            .items
            .iter()
            .any(|i| matches!(i.kind, WorkKind::SocialSchedule { .. }))
    );

    // The same call replays; another call for the same version is refused. One post, ever.
    let again =
        social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, WHEN, "time-1")))
            .await
            .unwrap();
    assert_eq!(again.publication.slot.id, slot.id);
    let e = social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, WHEN, "time-2")))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
    assert_eq!(e.details["reason"], "version_already_scheduled");
    assert_eq!(
        w.uow
            .snapshot()
            .posts
            .posts
            .iter()
            .filter(|x| x.package_request_id == out.publication.post.package_request_id)
            .count(),
        1
    );

    // Nobody approves: at its time the unchanged publisher sends it.
    assert_eq!(publish::publish_due(&w.d, w.f.ws).await.unwrap(), 0);
    w.d.clock = Arc::new(FixedClock(WHEN));
    x.push_publish(Ok(sent()));
    assert_eq!(publish::publish_due(&w.d, w.f.ws).await.unwrap(), 1);
    let s = w.uow.snapshot();
    assert!(s.studio.publications.iter().any(|x| x.slot_id == slot.id));
}

/// The map follows a post back to its idea (spec #698): each record says what it was made from.
#[tokio::test]
async fn a_post_is_followed_back_to_its_idea_and_its_picture() {
    use jt_app::usecases::{
        flow_pieces::{self, PiecesInput},
        ideas,
        materials::library,
    };
    let (mut w, x) = social_world().await;
    let idea = ideas::propose(&w.d, &w.ctx, input(json!({"title":"Yeni sezon"})))
        .await
        .unwrap()
        .idea;
    // One step after another, as in life: the last record is told by its time.
    w.ctx.now += time::Duration::seconds(1);
    ideas::decide(
        &w.d,
        &w.ctx,
        input(json!({"idea_id":idea.id,"status":"accepted"})),
    )
    .await
    .unwrap();
    let file: StoredFile =
        w.d.files
            .put(
                w.f.ws,
                FileId::new_v7(),
                MediaUpload {
                    bytes: b"\x89PNG\r\n\x1a\nseason".to_vec(),
                    mime: "image/png".into(),
                    filename: "season.png".into(),
                },
            )
            .await
            .unwrap();
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    r.studio().save_file(file.clone()).await.unwrap();
    r.commit().await.unwrap();
    let m = library::material_add(
        &w.d,
        &w.ctx,
        input(
            json!({"request_key":"season","file_id":file.id,"genel":true,"origin":{"kind":"real"},
            "title":"Vazo","quality":"publishable","depicts":[],"share":"shareable"}),
        ),
    )
    .await
    .unwrap()
    .material;
    w.ctx.now += time::Duration::seconds(1);
    let started = ideas::start(
        &w.d,
        &w.ctx,
        input(json!({"idea_id":idea.id,"material_ids":[m.id]})),
    )
    .await
    .unwrap();
    let area = started.idea.area_id.unwrap();
    w.ctx.now += time::Duration::seconds(1);
    let a = agent(&w);
    let c = content::area_claim(
        &w.d,
        &a,
        input(json!({"project_id":area,"expected_revision":1})),
    )
    .await
    .unwrap();
    let p = content::area_deliver(
        &w.d,
        &a,
        input(
            json!({"project_id":area,"claim_token":c.claim_token,"request_key":"season-delivery",
            "summary":"Hazır","versions":[version(&w, &m, json!({}))]}),
        ),
    )
    .await
    .unwrap()
    .project;
    social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, WHEN, "season")))
        .await
        .unwrap();
    // An idea nobody will make passes nowhere.
    let no = ideas::propose(&w.d, &w.ctx, input(json!({"title":"Vazgeçilen"})))
        .await
        .unwrap()
        .idea;
    ideas::decide(
        &w.d,
        &w.ctx,
        input(json!({"idea_id":no.id,"status":"rejected","reason":"Mevsimi geçti"})),
    )
    .await
    .unwrap();
    // With its time given, it is one piece still, and in the calendar.
    let pieces = flow_pieces::pieces(&w.d, &w.ctx, PiecesInput::default())
        .await
        .unwrap()
        .pieces;
    let planned: Vec<_> = pieces.iter().filter(|p| p.kind != "material").collect();
    let told: Vec<_> = planned.iter().map(|p| (&p.kind, &p.title)).collect();
    assert_eq!(planned.len(), 1, "{told:?}");
    assert_eq!(planned[0].kind, "content_package");
    assert_eq!(planned[0].module_id, "social");
    w.d.clock = Arc::new(FixedClock(WHEN));
    x.push_publish(Ok(sent()));
    assert_eq!(publish::publish_due(&w.d, w.f.ws).await.unwrap(), 1);

    let ctx = Ctx {
        now: WHEN,
        ..w.ctx.clone()
    };
    let pieces = flow_pieces::pieces(&w.d, &ctx, PiecesInput::default())
        .await
        .unwrap()
        .pieces;
    let post = pieces.iter().find(|p| p.kind == "post").unwrap();
    let told = w.uow.snapshot().flow.records;
    let told = told
        .iter()
        .find(|(_, r)| r.id == post.id)
        .unwrap()
        .1
        .data
        .clone();
    assert_eq!(told["channel"], "x");
    assert!(told["published_at"].is_string(), "{told}");
    let way: Vec<&str> = post.steps.iter().map(|s| s.module_id.as_str()).collect();
    for module in ["ideas", "materials", "content"] {
        assert!(way.contains(&module), "{module} in {way:?}");
    }
    assert_eq!(way.last(), Some(&"social"));
}

#[tokio::test]
async fn a_planned_post_moves_to_another_time_in_one_step_or_stays_where_it_was() {
    let (w, _) = social_world().await;
    let m = material(&w, true).await;
    let p = finished(&w, "move", &[&m], vec![version(&w, &m, json!({}))]).await;
    let first = social::version_schedule(
        &w.d,
        &agent(&w),
        input(schedule_input(&p, 0, &w, WHEN, "first")),
    )
    .await
    .unwrap()
    .publication
    .slot;
    let to = |at: OffsetDateTime, from: SlotId, key: &str| {
        let mut v = schedule_input(&p, 0, &w, at, key);
        v["move_from"] = json!(from);
        input(v)
    };
    let state = |id: SlotId| {
        let s = w.uow.snapshot();
        s.studio
            .slots
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.state)
            .unwrap()
    };
    let next = WHEN + time::Duration::days(1);

    // A time the limits refuse leaves the post as it was.
    let far = FIXED_NOW + time::Duration::days(400);
    social::version_schedule(&w.d, &w.ctx, to(far, first.id, "far"))
        .await
        .unwrap_err();
    assert_eq!(state(first.id), SlotState::Ready);

    let moved = social::version_schedule(&w.d, &w.ctx, to(next, first.id, "next"))
        .await
        .unwrap();
    let slot = moved.publication.slot;
    assert_ne!(slot.id, first.id);
    assert_eq!(moved.publication.post.publish_at, next);
    assert_eq!(slot.state, SlotState::Ready);
    assert_ne!(state(first.id), SlotState::Ready);
    let held = &moved.project.packages[0].versions[0];
    assert!(held.slot_id == Some(slot.id) && held.cancelled.is_none());

    // The old plan is not there to be moved again.
    let e = social::version_schedule(&w.d, &w.ctx, to(WHEN, first.id, "stale"))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "post_not_there");
}

#[tokio::test]
async fn the_engines_limits_refuse_a_time_and_store_nothing() {
    let (w, _) = social_world().await;
    let m = material(&w, true).await;
    let p = finished(&w, "limits", &[&m], vec![version(&w, &m, json!({}))]).await;
    let a = agent(&w);
    let before = w.uow.snapshot();
    // Quiet hours (Istanbul night), and beyond the planning horizon.
    for at in [
        datetime!(2026-10-24 23:00 UTC),
        datetime!(2027-06-01 10:00 UTC),
    ] {
        let e = social::version_schedule(
            &w.d,
            &a,
            input(schedule_input(&p, 0, &w, at, &format!("limit-{at}"))),
        )
        .await
        .unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation, "{e:?}");
        assert_eq!(e.details["reason"], "package_refused", "{e:?}");
    }
    let after = w.uow.snapshot();
    assert_eq!(after.posts.posts.len(), before.posts.posts.len());
    assert_eq!(after.posts.requests.len(), before.posts.requests.len());
    assert_eq!(after.studio.slots.len(), before.studio.slots.len());
    let area = projects::project_get(&w.d, &w.ctx, projects::ProjectIdInput { project_id: p.id })
        .await
        .unwrap()
        .project;
    assert_eq!(area.packages[0].versions[0].slot_id, None);
    // The version still waits, and a time inside the limits is taken.
    assert_eq!(
        social::versions_waiting(&w.d, &a, input(json!({})))
            .await
            .unwrap()
            .len(),
        1
    );
    social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, WHEN, "ok")))
        .await
        .unwrap();
}

#[tokio::test]
async fn what_may_not_be_scheduled_is_refused_with_its_reason() {
    let (w, _) = social_world().await;
    let m = material(&w, true).await;
    let other = Uuid::now_v7();
    let p = finished(
        &w,
        "refusals",
        &[&m],
        vec![
            version(&w, &m, json!({})),
            version(&w, &m, json!({"capability_id":w.f.slot.capability_id})),
        ],
    )
    .await;
    let a = agent(&w);
    // Working permission of the module, and an agent or a person alike.
    let mut stranger = a.clone();
    stranger.permissions.remove(&Permission::SocialWork);
    assert_eq!(
        social::version_schedule(
            &w.d,
            &stranger,
            input(schedule_input(&p, 0, &w, WHEN, "no"))
        )
        .await
        .unwrap_err()
        .code,
        ErrorCode::Forbidden
    );
    // A version made for one account goes out on no other.
    let mut wrong = schedule_input(&p, 1, &w, WHEN, "wrong");
    wrong["capability_id"] = json!(other);
    let e = social::version_schedule(&w.d, &a, input(wrong))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(e.details["reason"], "version_made_for_another_account");
    // An unknown version.
    let mut unknown = schedule_input(&p, 0, &w, WHEN, "unknown");
    unknown["version_id"] = json!(other);
    assert_eq!(
        social::version_schedule(&w.d, &a, input(unknown))
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    // "Olmamış": what is there is not what should go out, and it no longer waits.
    content::area_redo(
        &w.d,
        &w.ctx,
        input(json!({"project_id":p.id,"package_revision":1,"note":"Daha sade"})),
    )
    .await
    .unwrap();
    let e = social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, WHEN, "redo")))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "area_redo_open");
    assert!(
        social::versions_waiting(&w.d, &a, input(json!({})))
            .await
            .unwrap()
            .is_empty()
    );
}

/// Design B45: a package a person accepted although the text check held it goes out; the
/// person's word travels with the version to the publisher's own check.
#[tokio::test]
async fn a_released_packages_version_is_not_held_again_at_publishing() {
    let (mut w, x) = social_world().await;
    let m = material(&w, true).await;
    let p = projects::project_create(
        &w.d,
        &w.ctx,
        input(json!({"request_key":"released","brief":"Atölyeyi anlat","material_ids":[m.id]})),
    )
    .await
    .unwrap();
    let a = agent(&w);
    let c = content::area_claim(
        &w.d,
        &a,
        input(json!({"project_id":p.id,"expected_revision":p.revision})),
    )
    .await
    .unwrap();
    // The material's olay is one day; the text states another date: held three times.
    for n in 1..=3 {
        let e = content::area_deliver(
            &w.d,
            &a,
            input(json!({"project_id":p.id,"claim_token":c.claim_token,"request_key":format!("held-{n}"),
                "summary":"Hazır","versions":[version(&w, &m, json!({"text":"03.01.2020 tarihinde atölyedeydik"}))]})),
        )
        .await
        .unwrap_err();
        assert_eq!(
            e.details["versions"][0]["findings"][0]["code"],
            "date_outside_olay"
        );
    }
    let held = projects::project_get(&w.d, &w.ctx, projects::ProjectIdInput { project_id: p.id })
        .await
        .unwrap()
        .project;
    let accepted = content::delivery_accept(
        &w.d,
        &w.ctx,
        input(json!({"project_id":p.id,"expected_revision":held.revision})),
    )
    .await
    .unwrap()
    .project;
    let out = social::version_schedule(
        &w.d,
        &a,
        input(schedule_input(&accepted, 0, &w, WHEN, "released")),
    )
    .await
    .unwrap();
    let Actor::Human { user_id } = w.ctx.actor else {
        panic!()
    };
    let release = w
        .uow
        .snapshot()
        .materials
        .releases
        .iter()
        .find(|(_, x)| x.slot_id == out.publication.slot.id)
        .map(|(_, x)| x.clone())
        .expect("the person's acceptance is the slot's release");
    assert_eq!(release.by, user_id);
    w.d.clock = Arc::new(FixedClock(WHEN));
    x.push_publish(Ok(sent()));
    assert_eq!(publish::publish_due(&w.d, w.f.ws).await.unwrap(), 1);
}

/// Design B7: "Olmamış" takes back what has not gone out; what went out stays.
#[tokio::test]
async fn a_redo_cancels_the_planned_posts_that_have_not_gone_out_and_keeps_the_published() {
    let (mut w, x) = social_world().await;
    let m = material(&w, true).await;
    let other = material(&w, true).await;
    let p = finished(
        &w,
        "redo",
        &[&m, &other],
        vec![
            version(&w, &m, json!({})),
            version(&w, &other, json!({"text":"İkinci gönderi"})),
        ],
    )
    .await;
    let a = agent(&w);
    let first = social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, WHEN, "first")))
        .await
        .unwrap();
    let later = datetime!(2026-10-26 10:00 UTC);
    let second =
        social::version_schedule(&w.d, &a, input(schedule_input(&p, 1, &w, later, "second")))
            .await
            .unwrap();
    // The first goes out; the second is still planned when the person says "Olmamış".
    w.d.clock = Arc::new(FixedClock(WHEN));
    x.push_publish(Ok(sent()));
    assert_eq!(publish::publish_due(&w.d, w.f.ws).await.unwrap(), 1);
    let mut person = w.ctx.clone();
    person.now = WHEN;
    let redo = content::area_redo(
        &w.d,
        &person,
        input(json!({"project_id":p.id,"package_revision":1,"note":"Daha sade"})),
    )
    .await
    .unwrap()
    .project;
    let versions = &redo.packages[0].versions;
    assert_eq!(versions[0].slot_id, Some(first.publication.slot.id));
    assert_eq!(versions[1].slot_id, None);
    let s = w.uow.snapshot();
    let state = |id| s.studio.slots.iter().find(|x| x.id == id).unwrap().state;
    assert_eq!(state(first.publication.slot.id), SlotState::Published);
    assert_eq!(state(second.publication.slot.id), SlotState::Retired);
    let post = s
        .posts
        .posts
        .iter()
        .find(|x| x.slot_id == second.publication.slot.id)
        .unwrap();
    assert_eq!(
        post.retired.as_ref().unwrap().reason,
        RetirementReason::Cancelled
    );
    // Nothing more goes out for this package, at any later time.
    w.d.clock = Arc::new(FixedClock(later));
    assert_eq!(publish::publish_due(&w.d, w.f.ws).await.unwrap(), 0);
}

/// The social page asks for a revision from a post: `studio.slot_get` names the post's content,
/// its package and what a redo does to each of its posts, to a reader of the production line
/// only; the redo names the posts it took back, and a note written again keeps them.
#[tokio::test]
async fn a_posts_content_shows_with_its_slot_to_a_content_reader_only() {
    let (mut w, x) = social_world().await;
    let m = material(&w, true).await;
    let other = material(&w, true).await;
    let p = finished(
        &w,
        "content-of-slot",
        &[&m, &other],
        vec![
            version(&w, &m, json!({})),
            version(&w, &other, json!({"text":"İkinci gönderi"})),
        ],
    )
    .await;
    let a = agent(&w);
    let first = social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, WHEN, "c1")))
        .await
        .unwrap()
        .publication
        .slot;
    let later = datetime!(2026-10-26 10:00 UTC);
    let second = social::version_schedule(&w.d, &a, input(schedule_input(&p, 1, &w, later, "c2")))
        .await
        .unwrap()
        .publication
        .slot;
    w.d.clock = Arc::new(FixedClock(WHEN));
    x.push_publish(Ok(sent()));
    assert_eq!(publish::publish_due(&w.d, w.f.ws).await.unwrap(), 1);
    let mut person = w.ctx.clone();
    person.now = WHEN;

    // The owner reads the content with the post: the area, its package, and both its posts.
    let out = jt_app::usecases::studio::work::slot_get(&w.d, &person, second.id)
        .await
        .unwrap();
    let c = out
        .content
        .expect("a content reader sees the post's content");
    assert_eq!(c.project_id, p.id);
    assert_eq!(c.title, p.title);
    assert_eq!(c.package_revision, Some(1));
    assert!(c.current);
    assert_eq!(c.redo, None);
    assert_eq!(c.posts.len(), 2);
    assert_eq!(c.posts[0].slot_id, first.id);
    assert!(c.posts[0].published);
    assert!(!c.posts[0].withdrawn_by_redo);
    assert_eq!(c.posts[1].slot_id, second.id);
    assert_eq!(c.posts[1].format, PostFormat::FeedPost);
    assert_eq!(c.posts[1].capability_id, w.f.slot.capability_id);
    assert!(c.posts[1].account_name.is_some());
    assert_eq!(c.posts[1].scheduled_at, later);
    assert!(!c.posts[1].published);
    assert!(c.posts[1].withdrawn_by_redo);
    // The answer is the same JSON for the panel and the agent, the time in RFC 3339.
    let json = serde_json::to_value(
        jt_app::usecases::studio::work::slot_get(&w.d, &person, second.id)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(json["content"]["project_id"], json!(p.id));
    assert_eq!(
        json["content"]["posts"][1]["withdrawn_by_redo"],
        json!(true)
    );
    assert!(json["content"]["posts"][1]["scheduled_at"].is_string());

    // A session that may not read the production line sees the post without its content.
    let mut social_only = person.clone();
    social_only.permissions.remove(&Permission::ContentWork);
    social_only.permissions.remove(&Permission::ContentManage);
    let out = jt_app::usecases::studio::work::slot_get(&w.d, &social_only, second.id)
        .await
        .unwrap();
    assert!(out.content.is_none());
    assert!(serde_json::to_value(&out).unwrap().get("content").is_none());
    // A content worker reads it.
    let mut worker = social_only.clone();
    worker.permissions.insert(Permission::ContentWork);
    assert!(
        jt_app::usecases::studio::work::slot_get(&w.d, &worker, second.id)
            .await
            .unwrap()
            .content
            .is_some()
    );
    // A post of no content has none.
    assert!(
        jt_app::usecases::studio::work::slot_get(&w.d, &person, w.f.slot.id)
            .await
            .unwrap()
            .content
            .is_none()
    );

    // The redo takes back the planned one and names it; the published one stays.
    let redo = content::area_redo(
        &w.d,
        &person,
        input(json!({"project_id":p.id,"package_revision":c.package_revision,"note":"Daha sade"})),
    )
    .await
    .unwrap()
    .project
    .redo
    .expect("the redo stands");
    assert_eq!(redo.withdrawn, [second.id]);
    // The post taken back still names its content, no longer of its package.
    let back = jt_app::usecases::studio::work::slot_get(&w.d, &person, second.id)
        .await
        .unwrap()
        .content
        .expect("the post's content");
    assert!(!back.current);
    assert_eq!(
        back.redo.as_ref().map(|r| r.note.as_str()),
        Some("Daha sade")
    );
    assert_eq!(
        back.posts.iter().map(|x| x.slot_id).collect::<Vec<_>>(),
        [first.id]
    );
    // A note written again keeps what the first one took back.
    let again = content::area_redo(
        &w.d,
        &person,
        input(json!({"project_id":p.id,"package_revision":1,"note":"Daha da sade"})),
    )
    .await
    .unwrap()
    .project
    .redo
    .unwrap();
    assert_eq!(again.note, "Daha da sade");
    assert_eq!(again.withdrawn, [second.id]);
}

/// Sets how many organic posts a week the hypothesis asks for in the strategy in force.
async fn organic_slots(w: &World, hypothesis: jt_strategy::HypothesisId, slots: u16) {
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    let mut h = r
        .hypotheses()
        .list(w.current)
        .await
        .unwrap()
        .into_iter()
        .find(|h| h.id == hypothesis)
        .unwrap();
    h.cadence
        .get_mut(&jt_strategy::LaneKind::Organic)
        .unwrap()
        .slots_per_week = slots;
    r.hypotheses().upsert(w.current, h).await.unwrap();
    r.commit().await.unwrap();
}

/// Design 2026-11-10 B53: a finished version always has a way out, or says what is in its way.
#[tokio::test]
async fn a_label_the_strategy_does_not_know_still_goes_out_and_a_blocked_version_says_why() {
    let (w, _) = social_world().await;
    let a = agent(&w);
    let account = w.f.slot.capability_id;

    // The agent that made the content labelled its version with a type the strategy does not
    // name. The post is planned all the same, under the hypothesis's own type ("text" here).
    let m = material(&w, true).await;
    let labelled = finished(
        &w,
        "label",
        &[&m],
        vec![version(&w, &m, json!({"content_type":"duyuru"}))],
    )
    .await;
    let out = social::version_schedule(
        &w.d,
        &a,
        input(schedule_input(&labelled, 0, &w, WHEN, "label-1")),
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(out.publication.slot.state, SlotState::Ready);
    let arm = out.publication.slot.chain.arm_id;
    let s = w.uow.snapshot();
    let arm = s.studio.arms.iter().find(|x| x.id == arm).expect("the arm");
    assert_eq!(arm.key.content_type, "text");

    // A version nothing can take says why, to the agent and to the person alike. An agent's
    // content: a person's would go out under the owner's request on any account (design
    // 2026-11-19 §3.5).
    let m = material(&w, true).await;
    finished_as(&w, &a, "blocked", &[&m], vec![version(&w, &m, json!({}))]).await;
    let blocked = || async {
        let waiting = social::versions_waiting(&w.d, &a, input(json!({})))
            .await
            .unwrap();
        let v = &waiting[0].versions[0];
        (v.accounts.clone(), v.blocked)
    };
    assert_eq!(blocked().await, (vec![account], None));

    // A person paused the account.
    let pause = |paused: bool, revision: u64| json!({"capability_id":account,"paused":paused,"expected_revision":revision});
    let settings = social::account_pause(&w.d, &w.ctx, input(pause(true, 0)))
        .await
        .unwrap();
    assert_eq!(blocked().await, (vec![], Some("account_paused")));
    social::account_pause(&w.d, &w.ctx, input(pause(false, settings.revision)))
        .await
        .unwrap();

    // The hypothesis does not post: it names an organic cadence of nothing.
    let hypothesis = w.f.slot.chain.hypothesis_id;
    organic_slots(&w, hypothesis, 0).await;
    assert_eq!(blocked().await, (vec![], Some("hypothesis_does_not_post")));
    assert!(
        !work::pending(&w.d, &a)
            .await
            .unwrap()
            .items
            .iter()
            .any(|i| matches!(i.kind, WorkKind::SocialSchedule { .. })),
        "a version nothing can take is nobody's work"
    );
    organic_slots(&w, hypothesis, 7).await;

    // The account is not connected any more.
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    let mut c = r.capabilities().find(account).await.unwrap().unwrap();
    c.status = jt_capability::StoredStatus::Declared;
    r.capabilities().update(c).await.unwrap();
    r.commit().await.unwrap();
    assert_eq!(blocked().await, (vec![], Some("no_connected_account")));
}

#[tokio::test]
async fn an_agent_that_cancels_a_planned_version_gives_it_another_time_and_a_persons_cancel_ends_it()
 {
    use jt_app::usecases::studio::work::{CancelSlotInput, slot_cancel};
    let (w, _) = social_world().await;
    let m = material(&w, true).await;
    let p = finished(&w, "move", &[&m], vec![version(&w, &m, json!({}))]).await;
    let a = agent(&w);
    let first = social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, WHEN, "t-1")))
        .await
        .unwrap()
        .publication
        .slot;

    // The agent has no other way to move a planned post: it cancels it before anything was
    // sent, and the version waits for a time again.
    slot_cancel(
        &w.d,
        &a,
        CancelSlotInput {
            slot_id: first.id,
            expected_revision: first.revision,
            reason: "another time".into(),
        },
    )
    .await
    .unwrap();
    let waiting = social::versions_waiting(&w.d, &a, input(json!({})))
        .await
        .unwrap();
    assert_eq!(waiting.len(), 1, "the version waits again");
    assert_eq!(
        waiting[0].versions[0].version_id,
        p.packages[0].versions[0].id
    );
    let later = WHEN + time::Duration::hours(4);
    let second = social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, later, "t-2")))
        .await
        .unwrap()
        .publication;
    assert_ne!(second.slot.id, first.id);
    assert_eq!(second.slot.state, SlotState::Ready);
    assert_eq!(second.post.publish_at, later);

    // A person who cancels it decided it does not go out: it is not offered again.
    slot_cancel(
        &w.d,
        &w.ctx,
        CancelSlotInput {
            slot_id: second.slot.id,
            expected_revision: second.slot.revision,
            reason: "not this one".into(),
        },
    )
    .await
    .unwrap();
    assert!(
        social::versions_waiting(&w.d, &a, input(json!({})))
            .await
            .unwrap()
            .is_empty()
    );
    let e = social::version_schedule(
        &w.d,
        &a,
        input(schedule_input(
            &p,
            0,
            &w,
            later + time::Duration::hours(4),
            "t-3",
        )),
    )
    .await
    .unwrap_err();
    // Its only version cancelled and nothing out, the content was archived with it.
    assert_eq!(e.code, ErrorCode::Conflict);
    let s = w.uow.snapshot();
    let area = s.production_projects.iter().find(|x| x.id == p.id).unwrap();
    assert!(area.archived);
    assert_eq!(
        area.packages[0].versions[0]
            .cancelled
            .as_ref()
            .map(|c| c.reason.as_str()),
        Some("not this one")
    );
}

/// The production line's row of area `p` (`content.areas`).
async fn line_row(w: &World, p: &ProductionProject) -> content::views::AreaRow {
    content::areas(&w.d, &w.ctx, projects::ProjectQuery::default())
        .await
        .unwrap()
        .areas
        .into_iter()
        .find(|r| r.area.id == p.id)
        .expect("the area is on the production line")
}

fn stage(
    row: &content::views::AreaRow,
    key: content::pipeline::StageKey,
) -> content::pipeline::Stage {
    row.pipeline.stage(key).unwrap().clone()
}

/// The slot `id` as stored now.
fn slot_now(w: &World, id: SlotId) -> Slot {
    w.uow
        .snapshot()
        .studio
        .slots
        .into_iter()
        .find(|s| s.id == id)
        .unwrap()
}

/// Review fix 5: a post that went out stays in the pipeline, with its results and counted as
/// published, while a redo stands and after the next package.
#[tokio::test]
async fn a_published_post_stays_on_the_line_through_a_redo_and_the_next_package() {
    use content::pipeline::{StageKey, StageState};
    let (mut w, x) = social_world().await;
    let m = material(&w, true).await;
    let other = material(&w, true).await;
    let p = finished(
        &w,
        "kept",
        &[&m, &other],
        vec![
            version(&w, &m, json!({})),
            version(&w, &other, json!({"text":"İkinci gönderi"})),
        ],
    )
    .await;
    let a = agent(&w);
    let first = social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, WHEN, "k1")))
        .await
        .unwrap();
    let later = datetime!(2026-10-26 10:00 UTC);
    social::version_schedule(&w.d, &a, input(schedule_input(&p, 1, &w, later, "k2")))
        .await
        .unwrap();
    w.d.clock = Arc::new(FixedClock(WHEN));
    x.push_publish(Ok(sent()));
    assert_eq!(publish::publish_due(&w.d, w.f.ws).await.unwrap(), 1);
    let mut person = w.ctx.clone();
    person.now = WHEN;
    content::area_redo(
        &w.d,
        &person,
        input(json!({"project_id":p.id,"package_revision":1,"note":"Daha sade"})),
    )
    .await
    .unwrap();
    // The redo stands: the area is not finished, but what went out is still there.
    let check = |row: &content::views::AreaRow, onay: StageState| {
        assert!(row.pipeline.published());
        let yayin = stage(row, StageKey::Yayin);
        let out: Vec<_> = yayin
            .publications
            .iter()
            .filter(|f| f.published_at.is_some())
            .collect();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].slot_id, first.publication.slot.id);
        assert_ne!(yayin.state, StageState::Todo);
        assert_ne!(yayin.state, StageState::Problem);
        assert_eq!(stage(row, StageKey::Onay).state, onay);
        assert_eq!(stage(row, StageKey::Sonuc).state, StageState::Current);
    };
    let row = line_row(&w, &p).await;
    check(&row, StageState::Done);
    assert!(row.pipeline.unscheduled.is_empty());
    assert!(!row.pipeline.has_problem());
    let tree = content::tree(&w.d, &w.ctx).await.unwrap();
    assert_eq!(tree.genel.published, 1);
    // The agent delivers the next package: the published post of the first one stays.
    let c = content::area_claim(
        &w.d,
        &a,
        input(json!({"project_id":p.id,"expected_revision":line_row(&w, &p).await.area.revision})),
    )
    .await
    .unwrap();
    content::area_deliver(
        &w.d,
        &a,
        input(
            json!({"project_id":p.id,"claim_token":c.claim_token,"request_key":"kept-2",
            "summary":"Yeniden","versions":[version(&w, &m, json!({"text":"Daha sade"}))]}),
        ),
    )
    .await
    .unwrap();
    let row = line_row(&w, &p).await;
    assert_eq!(
        row.pipeline
            .stage(StageKey::Paket)
            .unwrap()
            .package
            .as_ref()
            .unwrap()
            .revision,
        2
    );
    // The new package's version has no time yet: Onay says so, the published post stays.
    check(&row, StageState::Current);
    assert_eq!(row.pipeline.unscheduled.len(), 1);
    assert!(row.pipeline.awaits_time());
    assert_eq!(
        content::tree(&w.d, &w.ctx).await.unwrap().genel.published,
        1
    );
}

/// Review fix 5: a person's cancellation is not a problem; a post whose one attempt failed is;
/// one whose outcome is still unknown is not (it is being asked about).
#[tokio::test]
async fn a_cancelled_post_is_no_problem_and_a_failed_one_is() {
    use content::pipeline::{StageKey, StageState};
    use jt_app::usecases::studio::work::{CancelSlotInput, slot_cancel};
    use jt_connector::ConnectorError;
    let (mut w, x) = social_world().await;
    let a = agent(&w);
    let m = material(&w, true).await;
    // Two versions: the content outlives the cancel of one (its last one would archive it).
    let cancelled = finished(
        &w,
        "cancelled",
        &[&m],
        vec![version(&w, &m, json!({})), version(&w, &m, json!({}))],
    )
    .await;
    let slot = social::version_schedule(
        &w.d,
        &a,
        input(schedule_input(&cancelled, 0, &w, WHEN, "c1")),
    )
    .await
    .unwrap()
    .publication
    .slot;
    slot_cancel(
        &w.d,
        &w.ctx,
        CancelSlotInput {
            slot_id: slot.id,
            expected_revision: slot.revision,
            reason: "not this one".into(),
        },
    )
    .await
    .unwrap();
    let row = line_row(&w, &cancelled).await;
    let yayin = stage(&row, StageKey::Yayin);
    assert_eq!(
        yayin.publications[0].retirement,
        Some(RetirementReason::Cancelled)
    );
    assert!(!yayin.publications[0].failed);
    assert_ne!(yayin.state, StageState::Problem);
    assert!(!row.pipeline.has_problem());
    let tree = content::tree(&w.d, &w.ctx).await.unwrap();
    assert_eq!(tree.waiting.problem_contents, 0);

    // Its one attempt failed: a problem, for good (a planned post is never sent twice).
    let failing = finished(&w, "failing", &[&m], vec![version(&w, &m, json!({}))]).await;
    let day = WHEN + time::Duration::days(1);
    let failed =
        social::version_schedule(&w.d, &a, input(schedule_input(&failing, 0, &w, day, "f1")))
            .await
            .unwrap()
            .publication
            .slot;
    w.d.clock = Arc::new(FixedClock(day));
    x.push_publish(Err(ConnectorError::permanent("refused by the platform")));
    publish::publish_due(&w.d, w.f.ws).await.unwrap();
    let row = line_row(&w, &failing).await;
    let yayin = stage(&row, StageKey::Yayin);
    assert!(yayin.publications[0].failed);
    assert_eq!(yayin.state, StageState::Problem);
    assert!(row.pipeline.has_problem());
    assert_eq!(
        content::tree(&w.d, &w.ctx)
            .await
            .unwrap()
            .waiting
            .problem_contents,
        1
    );

    // The outcome is unknown: still asked about, not a problem.
    let unsure = finished(&w, "unsure", &[&m], vec![version(&w, &m, json!({}))]).await;
    let next = WHEN + time::Duration::days(2);
    social::version_schedule(&w.d, &a, input(schedule_input(&unsure, 0, &w, next, "u1")))
        .await
        .unwrap();
    w.d.clock = Arc::new(FixedClock(next));
    x.push_publish(Err(ConnectorError::unknown("response lost")));
    publish::publish_due(&w.d, w.f.ws).await.unwrap();
    let row = line_row(&w, &unsure).await;
    let yayin = stage(&row, StageKey::Yayin);
    assert!(!yayin.publications[0].failed);
    assert_eq!(yayin.state, StageState::Current);

    // A person cancels the failed post: a decision, not a problem any more.
    let failed = slot_now(&w, failed.id);
    slot_cancel(
        &w.d,
        &w.ctx,
        CancelSlotInput {
            slot_id: failed.id,
            expected_revision: failed.revision,
            reason: "leave it".into(),
        },
    )
    .await
    .unwrap();
    // It was the content's only version and nothing went out: the content is archived with it.
    assert!(
        w.uow
            .snapshot()
            .production_projects
            .iter()
            .any(|x| x.id == failing.id && x.archived)
    );
    assert_eq!(
        content::tree(&w.d, &w.ctx)
            .await
            .unwrap()
            .waiting
            .problem_contents,
        0
    );
}

/// Review fix 4: the tree counts a folder the way its list shows it.
#[tokio::test]
async fn the_trees_numbers_agree_with_the_lists_of_the_same_folder() {
    use content::views::WaitReason;
    use jt_connector::ConnectorError;
    let (mut w, x) = social_world().await;
    let a = agent(&w);
    let m = material(&w, true).await;
    let olay = m.olay_id().unwrap();
    let in_olay = |key: &'static str| {
        let (w, a, m) = (&w, &a, &m);
        async move {
            let p = projects::project_create(
                &w.d,
                &w.ctx,
                input(json!({"request_key":key,"brief":"Atölyeden bir gün",
                    "material_ids":[m.id],"olay_id":olay})),
            )
            .await
            .unwrap();
            let c = content::area_claim(
                &w.d,
                a,
                input(json!({"project_id":p.id,"expected_revision":p.revision})),
            )
            .await
            .unwrap();
            (p, c.claim_token)
        }
    };
    let deliver = |p: ProductionProject, token: String, key: &'static str| {
        let (w, a, m) = (&w, &a, &m);
        async move {
            content::area_deliver(
                &w.d,
                a,
                input(
                    json!({"project_id":p.id,"claim_token":token,"request_key":key,
                    "summary":"Hazır","versions":[version(w, m, json!({}))]}),
                ),
            )
            .await
            .unwrap()
            .project
        }
    };
    // One published, one failed, one finished with no time yet, one waiting for a capture.
    let (p, t) = in_olay("published").await;
    let published = deliver(p, t, "published-d").await;
    let (p, t) = in_olay("failed").await;
    let failed = deliver(p, t, "failed-d").await;
    let (p, t) = in_olay("waiting").await;
    deliver(p, t, "waiting-d").await;
    let (p, t) = in_olay("asking").await;
    let p = content::area_progress(
        &w.d,
        &a,
        input(json!({"project_id":p.id,"claim_token":t,"step":9,"note":"Yakın plan lazım"})),
    )
    .await
    .unwrap()
    .project;
    projects::project_request(
        &w.d,
        &a,
        input(
            json!({"project_id":p.id,"expected_revision":p.revision,"request_key":"shot",
            "text":"Yakın plan"}),
        ),
    )
    .await
    .unwrap();
    social::version_schedule(
        &w.d,
        &a,
        input(schedule_input(&published, 0, &w, WHEN, "t1")),
    )
    .await
    .unwrap();
    let day = WHEN + time::Duration::days(1);
    social::version_schedule(&w.d, &a, input(schedule_input(&failed, 0, &w, day, "t2")))
        .await
        .unwrap();
    w.d.clock = Arc::new(FixedClock(WHEN));
    x.push_publish(Ok(sent()));
    publish::publish_due(&w.d, w.f.ws).await.unwrap();
    w.d.clock = Arc::new(FixedClock(day));
    x.push_publish(Err(ConnectorError::permanent("refused")));
    publish::publish_due(&w.d, w.f.ws).await.unwrap();

    let tree = content::tree(&w.d, &w.ctx).await.unwrap();
    let mut all = Vec::new();
    for (folder, filter) in [
        (
            tree.olays
                .iter()
                .find(|o| o.olay.id() == olay)
                .unwrap()
                .folder
                .clone(),
            json!(olay),
        ),
        (tree.genel.clone(), json!("genel")),
    ] {
        let q: projects::ProjectQuery = input(json!({ "olay_id": filter }));
        let rows = content::areas(&w.d, &w.ctx, q).await.unwrap().areas;
        assert_eq!(folder.areas as usize, rows.len());
        assert_eq!(
            folder.published as usize,
            rows.iter().filter(|r| r.pipeline.published()).count()
        );
        let area_waits = |reason: WaitReason, holds: bool| {
            assert_eq!(folder.waits.contains(&reason), holds, "{reason:?}");
        };
        area_waits(
            WaitReason::MaterialRequest,
            rows.iter().any(|r| r.area.open_requests > 0),
        );
        area_waits(
            WaitReason::ContentApproval,
            rows.iter().any(|r| r.pipeline.awaits_approval()),
        );
        area_waits(
            WaitReason::ContentProblem,
            rows.iter().any(|r| r.pipeline.has_problem()),
        );
        area_waits(
            WaitReason::ContentTime,
            rows.iter().any(|r| r.pipeline.awaits_time()),
        );
        all.extend(rows);
    }
    assert_eq!(tree.areas as usize, all.len());
    assert_eq!(
        tree.waiting.problem_contents as usize,
        all.iter().filter(|r| r.pipeline.has_problem()).count()
    );
    assert_eq!(
        tree.waiting.content_approvals as usize,
        all.iter()
            .flat_map(|r| r.pipeline.stage(content::pipeline::StageKey::Onay))
            .flat_map(|s| s.approvals.iter())
            .filter(|f| f.waiting)
            .count()
    );
    assert_eq!(
        tree.waiting.content_times as usize,
        all.iter().filter(|r| r.pipeline.awaits_time()).count()
    );
    // The olay's flow counts the same contents its list shows.
    let view = content::olay_view(&w.d, &w.ctx, input(json!({ "olay_id": olay })))
        .await
        .unwrap();
    let contents = view.contents.unwrap();
    assert_eq!(
        view.flow.awaiting_time as usize,
        contents.iter().filter(|r| r.pipeline.awaits_time()).count()
    );
    assert_eq!(
        view.flow.problems as usize,
        contents.iter().filter(|r| r.pipeline.has_problem()).count()
    );
    // What this world holds, so the agreement is not vacuous.
    let node = &tree
        .olays
        .iter()
        .find(|o| o.olay.id() == olay)
        .unwrap()
        .folder;
    assert_eq!(node.areas, 4);
    assert_eq!(node.published, 1);
    assert!(node.waits.contains(&WaitReason::MaterialRequest));
    assert!(node.waits.contains(&WaitReason::ContentProblem));
    assert!(node.waits.contains(&WaitReason::ContentTime));
    assert_eq!(tree.waiting.content_times, 1);
    assert_eq!(view.flow.awaiting_time, 1);
}

/// A finished package whose versions have no time yet says so: Onay is current with the
/// versions that wait, the content is counted as waiting for a time (the agent gives it on its
/// next run, or a person does), and a version no account can take is a problem with its reason.
#[tokio::test]
async fn a_finished_package_with_no_time_says_so_and_a_blocked_version_is_a_problem() {
    use content::pipeline::{StageKey, StageState};
    use content::views::WaitReason;
    let (w, _) = social_world().await;
    let account = w.f.slot.capability_id;
    let m = material(&w, true).await;
    let olay = m.olay_id().unwrap();
    let p = projects::project_create(
        &w.d,
        &w.ctx,
        input(json!({"request_key":"untimed","brief":"Atölyeden bir gün",
            "material_ids":[m.id],"olay_id":olay})),
    )
    .await
    .unwrap();
    let a = agent(&w);
    let c = content::area_claim(
        &w.d,
        &a,
        input(json!({"project_id":p.id,"expected_revision":p.revision})),
    )
    .await
    .unwrap();
    let p = content::area_deliver(
        &w.d,
        &a,
        input(
            json!({"project_id":p.id,"claim_token":c.claim_token,"request_key":"untimed-d",
            "summary":"Hazır","versions":[version(&w, &m, json!({}))]}),
        ),
    )
    .await
    .unwrap()
    .project;
    let version_id = p.packages[0].versions[0].id;

    let row = line_row(&w, &p).await;
    assert_eq!(row.pipeline.unscheduled.len(), 1);
    let wait = &row.pipeline.unscheduled[0];
    assert_eq!(wait.version_id, version_id);
    assert_eq!(wait.accounts, vec![account]);
    assert_eq!(wait.blocked, None);
    assert!(row.pipeline.awaits_time());
    assert!(!row.pipeline.has_problem());
    assert_eq!(stage(&row, StageKey::Onay).state, StageState::Current);
    assert_eq!(stage(&row, StageKey::Yayin).state, StageState::Todo);
    let tree = content::tree(&w.d, &w.ctx).await.unwrap();
    let node = &tree
        .olays
        .iter()
        .find(|o| o.olay.id() == olay)
        .unwrap()
        .folder;
    assert!(node.waits.contains(&WaitReason::ContentTime));
    assert_eq!(tree.waiting.content_times, 1);
    assert_eq!(tree.waiting.problem_contents, 0);
    let view = content::olay_view(&w.d, &w.ctx, input(json!({ "olay_id": olay })))
        .await
        .unwrap();
    assert_eq!(view.flow.awaiting_time, 1);
    assert_eq!(view.flow.in_production, 0);
    assert_eq!(view.flow.problems, 0);
    let json = serde_json::to_value(&row.pipeline).unwrap();
    assert_eq!(json["unscheduled"][0]["version_id"], json!(version_id));
    assert!(json["unscheduled"][0].get("blocked").is_none());

    // A person paused the only account: nothing can take the version. That is a problem a
    // person fixes, with its reason, and no longer a content the agent will time.
    let pause = |paused: bool, revision: u64| json!({"capability_id":account,"paused":paused,"expected_revision":revision});
    let settings = social::account_pause(&w.d, &w.ctx, input(pause(true, 0)))
        .await
        .unwrap();
    let row = line_row(&w, &p).await;
    assert_eq!(row.pipeline.unscheduled[0].blocked, Some("account_paused"));
    assert!(row.pipeline.unscheduled[0].accounts.is_empty());
    assert!(!row.pipeline.awaits_time());
    assert!(row.pipeline.has_problem());
    assert_eq!(stage(&row, StageKey::Yayin).state, StageState::Problem);
    let tree = content::tree(&w.d, &w.ctx).await.unwrap();
    let node = &tree
        .olays
        .iter()
        .find(|o| o.olay.id() == olay)
        .unwrap()
        .folder;
    assert!(node.waits.contains(&WaitReason::ContentProblem));
    assert!(!node.waits.contains(&WaitReason::ContentTime));
    assert_eq!(tree.waiting.content_times, 0);
    assert_eq!(tree.waiting.problem_contents, 1);
    let view = content::olay_view(&w.d, &w.ctx, input(json!({ "olay_id": olay })))
        .await
        .unwrap();
    assert_eq!(view.flow.problems, 1);
    assert_eq!(view.flow.awaiting_time, 0);

    // Resumed and given its time: nothing waits for a time any more.
    social::account_pause(&w.d, &w.ctx, input(pause(false, settings.revision)))
        .await
        .unwrap();
    social::version_schedule(
        &w.d,
        &a,
        input(schedule_input(&p, 0, &w, WHEN, "untimed-t")),
    )
    .await
    .unwrap();
    let row = line_row(&w, &p).await;
    assert!(row.pipeline.unscheduled.is_empty());
    assert!(!row.pipeline.has_problem());
    assert_eq!(stage(&row, StageKey::Onay).state, StageState::Done);
    assert_eq!(stage(&row, StageKey::Yayin).state, StageState::Current);
    assert_eq!(
        content::tree(&w.d, &w.ctx)
            .await
            .unwrap()
            .waiting
            .content_times,
        0
    );
}

/// "İptal et" on a post of a content: a person's cancel ends that version for good, with the
/// reason on the content; the content's other planned post stays; the post is not planned again
/// by the agent, nor do its images open a new content; once the last version is cancelled and
/// nothing went out, the content is archived with it.
#[tokio::test]
async fn a_persons_cancel_ends_one_version_keeps_the_others_and_archives_the_content_with_the_last()
{
    use content::pipeline::StageKey;
    use jt_app::usecases::{
        social::{planner, posts::posts_list},
        studio::work::{CancelSlotInput, slot_cancel, slot_get},
    };
    let (w, _) = social_world().await;
    let m = material(&w, true).await;
    let other = material(&w, true).await;
    let p = finished(
        &w,
        "two-posts",
        &[&m, &other],
        vec![
            version(&w, &m, json!({})),
            version(&w, &other, json!({"text":"İkinci gönderi"})),
        ],
    )
    .await;
    let a = agent(&w);
    let first = social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, WHEN, "x1")))
        .await
        .unwrap()
        .publication
        .slot;
    let later = datetime!(2026-10-26 10:00 UTC);
    let second = social::version_schedule(&w.d, &a, input(schedule_input(&p, 1, &w, later, "x2")))
        .await
        .unwrap()
        .publication
        .slot;

    // Before: neither post is the content's last, and the posts list names their content.
    let c = slot_get(&w.d, &w.ctx, first.id)
        .await
        .unwrap()
        .content
        .unwrap();
    assert!(!c.cancel_archives);
    let listed = posts_list(&w.d, &w.ctx, input(json!({}))).await.unwrap();
    for s in [first.id, second.id] {
        assert!(
            listed
                .contents
                .iter()
                .any(|x| x.slot_id == s && x.project_id == p.id)
        );
    }
    let mut social_only = w.ctx.clone();
    social_only.permissions.remove(&Permission::ContentWork);
    social_only.permissions.remove(&Permission::ContentManage);
    assert!(
        posts_list(&w.d, &social_only, input(json!({})))
            .await
            .unwrap()
            .contents
            .is_empty()
    );

    // The person cancels the first post with a reason.
    slot_cancel(
        &w.d,
        &w.ctx,
        CancelSlotInput {
            slot_id: first.id,
            expected_revision: slot_now(&w, first.id).revision,
            reason: " Yinelenen paylaşım ".into(),
        },
    )
    .await
    .unwrap();
    let area = |w: &World| {
        w.uow
            .snapshot()
            .production_projects
            .into_iter()
            .find(|x| x.id == p.id)
            .unwrap()
    };
    let now = area(&w);
    assert!(!now.archived, "the other version still goes out");
    let versions = &now.packages[0].versions;
    let cancelled = versions[0]
        .cancelled
        .as_ref()
        .expect("the version is cancelled");
    assert_eq!(cancelled.reason, "Yinelenen paylaşım");
    assert_eq!(cancelled.slot_id, Some(first.id));
    assert_eq!(
        versions[0].slot_id,
        Some(first.id),
        "it keeps its retired post"
    );
    assert_eq!(versions[1].cancelled, None);
    assert_eq!(versions[1].slot_id, Some(second.id));
    assert_eq!(slot_now(&w, first.id).state, SlotState::Retired);
    assert_eq!(slot_now(&w, second.id).state, SlotState::Ready);

    // Nobody plans it again: it does not wait for a time, and scheduling it is refused.
    assert!(
        social::versions_waiting(&w.d, &a, input(json!({})))
            .await
            .unwrap()
            .is_empty()
    );
    let e = social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, later, "x3")))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "version_cancelled");
    // The planner opens no content for its images: they are this content's.
    planner::plan(&w.d, w.f.ws, FIXED_NOW + time::Duration::hours(2))
        .await
        .unwrap();
    assert!(
        !w.uow
            .snapshot()
            .production_projects
            .iter()
            .any(|x| matches!(
                &x.opened_by,
                OpenedBy::System {
                    trigger: AreaTrigger::Olay,
                    ..
                }
            ))
    );
    // The content says where the cancelled version stopped, and why.
    let row = line_row(&w, &p).await;
    let package = stage(&row, StageKey::Paket).package.unwrap();
    assert_eq!(
        package.versions[0]
            .cancelled
            .as_ref()
            .map(|x| x.reason.as_str()),
        Some("Yinelenen paylaşım")
    );
    assert_eq!(
        stage(&row, StageKey::Yayin).publications[0].retirement,
        Some(RetirementReason::Cancelled)
    );
    assert!(!row.pipeline.has_problem());

    // The second is now the last one: cancelling it archives the content.
    let c = slot_get(&w.d, &w.ctx, second.id)
        .await
        .unwrap()
        .content
        .unwrap();
    assert!(c.cancel_archives);
    slot_cancel(
        &w.d,
        &w.ctx,
        CancelSlotInput {
            slot_id: second.id,
            expected_revision: slot_now(&w, second.id).revision,
            reason: "Bu da olmasın".into(),
        },
    )
    .await
    .unwrap();
    let now = area(&w);
    assert!(now.archived);
    assert!(
        now.packages[0]
            .versions
            .iter()
            .all(|v| v.cancelled.is_some())
    );
    assert!(
        w.uow
            .snapshot()
            .ledger
            .iter()
            .any(|e| e.entry.action.as_str() == "content.area.archived")
    );
}

/// A content with a published post is not archived when its other posts are cancelled: what
/// went out stays on the content page.
#[tokio::test]
async fn a_content_that_went_out_is_kept_when_its_last_planned_post_is_cancelled() {
    use jt_app::usecases::studio::work::{CancelSlotInput, slot_cancel};
    let (mut w, x) = social_world().await;
    let m = material(&w, true).await;
    let other = material(&w, true).await;
    let p = finished(
        &w,
        "went-out",
        &[&m, &other],
        vec![
            version(&w, &m, json!({})),
            version(&w, &other, json!({"text":"İkinci gönderi"})),
        ],
    )
    .await;
    let a = agent(&w);
    social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, WHEN, "o1")))
        .await
        .unwrap();
    let later = datetime!(2026-10-26 10:00 UTC);
    let second = social::version_schedule(&w.d, &a, input(schedule_input(&p, 1, &w, later, "o2")))
        .await
        .unwrap()
        .publication
        .slot;
    w.d.clock = Arc::new(FixedClock(WHEN));
    x.push_publish(Ok(sent()));
    assert_eq!(publish::publish_due(&w.d, w.f.ws).await.unwrap(), 1);
    let mut person = w.ctx.clone();
    person.now = WHEN;
    slot_cancel(
        &w.d,
        &person,
        CancelSlotInput {
            slot_id: second.id,
            expected_revision: slot_now(&w, second.id).revision,
            reason: "Yeter".into(),
        },
    )
    .await
    .unwrap();
    let s = w.uow.snapshot();
    let now = s.production_projects.iter().find(|x| x.id == p.id).unwrap();
    assert!(!now.archived);
    assert!(now.packages[0].versions[1].cancelled.is_some());
    assert!(now.packages[0].versions[0].cancelled.is_none());
}

/// The calendar plans a post by itself (owner 2026-12-22): a file, a text, an account and a time,
/// with no content area behind it. A person's goes out when they say; an agent's keeps the lead
/// the workspace set, and is told the earliest time.
#[tokio::test]
async fn a_post_is_planned_from_a_file_and_a_text_alone() {
    let (mut w, x) = social_world().await;
    let m = material(&w, false).await;
    let soon = FIXED_NOW + time::Duration::minutes(5);
    let plan = |at: OffsetDateTime, key: &str| -> social::plan::PostPlanInput {
        input(json!({
            "capability_id": w.f.slot.capability_id,
            "publish_at": at.format(&time::format_description::well_known::Rfc3339).unwrap(),
            "format": "feed_post", "material_ids": [m.id], "text": "Yeni sezon",
            "tags": ["seramik"], "request_key": key,
        }))
    };
    let e = social::plan::post_plan(&w.d, &agent(&w), plan(soon, "agent-1"))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "package_refused", "{e:?}");
    let refused = &e.details["items"][0];
    assert_eq!(refused["reason"], "lead_too_short", "{e:?}");
    assert!(refused["earliest_at"].is_string(), "{e:?}");
    let out = social::plan::post_plan(&w.d, &w.ctx, plan(soon, "person-1"))
        .await
        .unwrap();
    assert_eq!(out.slot.state, SlotState::Ready);
    // The same key is the same post.
    let again = social::plan::post_plan(&w.d, &w.ctx, plan(soon, "person-1"))
        .await
        .unwrap();
    assert_eq!(again.slot.id, out.slot.id);
    // At its time the unchanged publisher sends it.
    w.d.clock = Arc::new(FixedClock(soon));
    x.push_publish(Ok(sent()));
    assert_eq!(publish::publish_due(&w.d, w.f.ws).await.unwrap(), 1);
}

/// What the engine would refuse a time with is known before a post is made for it, with the next
/// time it would take (tarik, 30 December 2026: no error that shows only after acting).
#[tokio::test]
async fn a_time_is_known_to_be_taken_before_a_post_is_planned() {
    let (w, _) = social_world().await;
    let m = material(&w, false).await;
    let rfc = |at: OffsetDateTime| {
        at.format(&time::format_description::well_known::Rfc3339)
            .unwrap()
    };
    let ask = async |ctx: &Ctx, at: OffsetDateTime, format: &str| {
        let i = json!({"capability_id": w.f.slot.capability_id, "publish_at": rfc(at),
            "format": format});
        social::time_check(&w.d, ctx, input(i)).await.unwrap()
    };
    let a = agent(&w);
    let soon = FIXED_NOW + time::Duration::minutes(5);
    // The lead is an agent's: a person's ready post may go out at once.
    let out = ask(&a, soon, "feed_post").await;
    assert_eq!((out.open, out.reason), (false, Some("lead_too_short")));
    let next = out.next_at.unwrap();
    assert!(ask(&a, next, "feed_post").await.open);
    assert!(ask(&w.ctx, soon, "feed_post").await.open);
    assert_eq!(
        ask(&w.ctx, soon, "tiktok_video").await.reason,
        Some("format_unsupported")
    );
    // Beside a planned post: too close, and its own time is free again when it is the one moving.
    let planned = social::plan::post_plan(
        &w.d,
        &w.ctx,
        input(json!({
            "capability_id": w.f.slot.capability_id, "publish_at": rfc(soon),
            "format": "feed_post", "material_ids": [m.id], "text": "Yeni sezon",
            "request_key": "taken",
        })),
    )
    .await
    .unwrap();
    let near = soon + time::Duration::minutes(1);
    let out = ask(&w.ctx, near, "feed_post").await;
    assert!(
        matches!(out.reason, Some("spacing" | "cap_per_day")),
        "{out:?}"
    );
    assert!(ask(&w.ctx, out.next_at.unwrap(), "feed_post").await.open);
    let moving = json!({"capability_id": w.f.slot.capability_id, "publish_at": rfc(near),
        "format": "feed_post", "move_from": planned.slot.id});
    let moving = social::time_check(&w.d, &w.ctx, input(moving))
        .await
        .unwrap();
    assert!(moving.open);
    // Only the planned post exists: asking wrote nothing.
    assert_eq!(w.uow.snapshot().posts.posts.len(), 1);
}

/// A content made for a planned day (26 December 2026) goes out on it: an agent's other day is
/// refused naming the planned one, and moving the idea's day opens the new one.
#[tokio::test]
async fn an_agent_schedules_a_planned_content_on_its_day() {
    let (w, _) = social_world().await;
    let m = material(&w, true).await;
    let p = finished(&w, "plan-day", &[&m], vec![version(&w, &m, json!({}))]).await;
    let day = jt_studio::istanbul_day(WHEN);
    w.uow.edit(|s| {
        for x in s.production_projects.iter_mut().filter(|x| x.id == p.id) {
            x.hints.publish_day = Some(day + time::Duration::days(1));
        }
    });
    let waiting = social::versions_waiting(&w.d, &w.ctx, input(json!({})))
        .await
        .unwrap();
    assert_eq!(waiting[0].publish_day, Some(day + time::Duration::days(1)));
    let a = agent(&w);
    let e = social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, WHEN, "d-1")))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "planned_day");
    assert_eq!(
        e.details["day"],
        (day + time::Duration::days(1)).to_string()
    );
    let next = WHEN + time::Duration::days(1);
    social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, next, "d-2")))
        .await
        .unwrap();
}

/// The post's second look: what `work.pending` offers `a` at `now`.
async fn checks(w: &World, a: &Ctx, now: OffsetDateTime) -> Vec<(SlotId, u64, String)> {
    let ctx = Ctx { now, ..a.clone() };
    work::pending(&w.d, &ctx)
        .await
        .unwrap()
        .items
        .into_iter()
        .filter_map(|i| match i.kind {
            WorkKind::SocialFinalCheck(c) => Some((c.slot_id, c.expected_revision, i.hint)),
            _ => None,
        })
        .collect()
}

fn verdict(slot: SlotId, revision: u64, verdict: &str) -> social::final_check::PostCheckInput {
    input(
        json!({"slot_id":slot,"expected_revision":revision,"verdict":verdict,
        "note":"İkinci görselde yazı yüzü kapatıyor"}),
    )
}

/// A good word on a post that shows `m` whole.
fn passed(
    slot: SlotId,
    revision: u64,
    m: MaterialId,
    note: &str,
) -> social::final_check::PostCheckInput {
    input(
        json!({"slot_id":slot,"expected_revision":revision,"verdict":"good","note":note,
        "framing":{m.to_string():"whole"}}),
    )
}

/// A good word says of each picture how its main thing stands in it, and is about its own post.
#[tokio::test]
async fn a_post_is_not_passed_without_a_look_at_each_picture() {
    let (w, _) = social_world().await;
    let a = agent(&w);
    let mut slots = Vec::new();
    for (key, days) in [("first", 0), ("second", 1)] {
        let m = material(&w, true).await;
        let p = finished(&w, key, &[&m], vec![version(&w, &m, json!({}))]).await;
        let at = WHEN + time::Duration::days(days);
        let slot = social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, at, key)))
            .await
            .unwrap()
            .publication
            .slot;
        slots.push((slot, m.id));
    }
    let at = Ctx {
        now: FIXED_NOW + time::Duration::hours(1),
        ..a.clone()
    };
    let (slot, m) = &slots[0];
    let e = social::post_check(&w.d, &at, verdict(slot.id, slot.revision, "good"))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "look_incomplete");
    assert_eq!(e.details["missing"], json!([m]));
    let mut cut = passed(slot.id, slot.revision, *m, "Evin altı kesik");
    cut.framing.insert(*m, social::final_check::Framing::Cut);
    let e = social::post_check(&w.d, &at, cut).await.unwrap_err();
    assert_eq!(e.details["reason"], "subject_cut");
    social::post_check(&w.d, &at, passed(slot.id, slot.revision, *m, "Net"))
        .await
        .unwrap();

    let (slot, m) = &slots[1];
    let e = social::post_check(&w.d, &at, passed(slot.id, slot.revision, *m, "Net"))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "note_repeats");
    let own = "Figür masada, tabanı görünüyor";
    social::post_check(&w.d, &at, passed(slot.id, slot.revision, *m, own))
        .await
        .unwrap();
}

#[tokio::test]
async fn a_scheduled_post_is_looked_at_once_more_on_a_later_visit() {
    let (w, _) = social_world().await;
    let m = material(&w, true).await;
    let p = finished(&w, "look", &[&m], vec![version(&w, &m, json!({}))]).await;
    let a = agent(&w);
    let slot = social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, WHEN, "t")))
        .await
        .unwrap()
        .publication
        .slot;

    // Whoever made it does not judge it: nothing is offered yet, and a check is refused.
    assert!(checks(&w, &a, FIXED_NOW).await.is_empty());
    let e = social::post_check(&w.d, &a, verdict(slot.id, slot.revision, "good"))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "just_made");

    // On a later visit it is the agent's, said first; a person is not asked.
    let later = FIXED_NOW + time::Duration::hours(1);
    let due = checks(&w, &a, later).await;
    assert_eq!(due.len(), 1);
    assert_eq!((due[0].0, due[0].1), (slot.id, slot.revision));
    assert!(due[0].2.starts_with("This is yours to do"));
    assert!(checks(&w, &w.ctx, later).await.is_empty());

    // Good: it goes out as it is, and is not offered again.
    let at = Ctx {
        now: later,
        ..a.clone()
    };
    let out = social::post_check(&w.d, &at, passed(slot.id, slot.revision, m.id, "baktım"))
        .await
        .unwrap();
    assert!(!out.held && out.project_id.is_none());
    assert!(checks(&w, &a, later).await.is_empty());
    let s = w.uow.snapshot();
    let kept = s.studio.slots.iter().find(|x| x.id == slot.id).unwrap();
    assert_eq!(kept.state, SlotState::Ready);
}

#[tokio::test]
async fn a_post_found_wanting_goes_back_to_its_maker_and_the_third_time_to_a_person() {
    let (w, _) = social_world().await;
    let m = material(&w, true).await;
    let mut p = finished(&w, "back", &[&m], vec![version(&w, &m, json!({}))]).await;
    let a = agent(&w);
    let mut now = FIXED_NOW;
    for round in 1..=3 {
        let at = Ctx { now, ..a.clone() };
        let slot = social::version_schedule(
            &w.d,
            &at,
            input(schedule_input(&p, 0, &w, WHEN, &format!("round-{round}"))),
        )
        .await
        .unwrap()
        .publication
        .slot;
        now += time::Duration::hours(1);
        let at = Ctx { now, ..a.clone() };
        let out = social::post_check(&w.d, &at, verdict(slot.id, slot.revision, "fix"))
            .await
            .unwrap();
        assert_eq!(out.project_id, Some(p.id));
        assert_eq!(out.held, round == 3);
        // It does not go out, and its maker reads what to change.
        let s = w.uow.snapshot();
        let gone = s.studio.slots.iter().find(|x| x.id == slot.id).unwrap();
        assert!(!matches!(gone.state, SlotState::Ready | SlotState::Planned));
        p = projects::project_get(&w.d, &w.ctx, projects::ProjectIdInput { project_id: p.id })
            .await
            .unwrap()
            .project;
        let redo = p.redo.as_ref().expect("the note stands on the content");
        assert!(
            serde_json::to_string(redo)
                .unwrap()
                .contains("yüzü kapatıyor")
        );
        assert_eq!(p.needs_agent(now), round != 3);
        if round == 3 {
            break;
        }
        let c = content::area_claim(
            &w.d,
            &at,
            input(json!({"project_id":p.id,"expected_revision":p.revision})),
        )
        .await
        .unwrap();
        p = content::area_deliver(
            &w.d,
            &at,
            input(json!({"project_id":p.id,"claim_token":c.claim_token,
                "request_key":format!("again-{round}"),"summary":"Düzeltildi",
                "versions":[version(&w, &m, json!({}))]})),
        )
        .await
        .unwrap()
        .project;
    }
}

#[tokio::test]
async fn a_hashtag_already_in_the_text_is_not_written_again() {
    let (w, _) = social_world().await;
    let m = material(&w, true).await;
    let p = finished(
        &w,
        "tags",
        &[&m],
        vec![version(
            &w,
            &m,
            json!({"text":"Yeni sezon başlıyor #Seramik","tags":["seramik","#atölye","atölye"]}),
        )],
    )
    .await;
    let slot = social::version_schedule(
        &w.d,
        &agent(&w),
        input(schedule_input(&p, 0, &w, WHEN, "t")),
    )
    .await
    .unwrap()
    .publication
    .slot;
    let s = w.uow.snapshot();
    let (_, piece) = s
        .studio
        .pieces
        .iter()
        .find(|(id, _)| *id == slot.id)
        .unwrap();
    assert_eq!(piece.text, "Yeni sezon başlıyor #Seramik\n\n#atölye");
}

/// With its good word the agent leaves what the picture shows, and it goes out with the post.
#[tokio::test]
async fn what_a_picture_shows_goes_out_with_the_post() {
    let (mut w, x) = social_world().await;
    let m = material(&w, true).await;
    let other = material(&w, true).await;
    let p = finished(&w, "alt", &[&m], vec![version(&w, &m, json!({}))]).await;
    let a = agent(&w);
    let slot = social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, WHEN, "t")))
        .await
        .unwrap()
        .publication
        .slot;
    let at = Ctx {
        now: FIXED_NOW + time::Duration::hours(1),
        ..a.clone()
    };
    let good = |id: MaterialId| {
        input::<social::final_check::PostCheckInput>(json!({"slot_id":slot.id,
            "expected_revision":slot.revision,"verdict":"good","note":"baktım",
            "framing":{m.id.to_string():"whole"},
            "alt_texts":{id.to_string():"Boyanmış bir figür, ahşap masada"}}))
    };
    let e = social::post_check(&w.d, &at, good(other.id))
        .await
        .unwrap_err();
    assert_eq!(e.details["field"], "alt_texts");
    social::post_check(&w.d, &at, good(m.id)).await.unwrap();
    w.d.clock = Arc::new(FixedClock(WHEN));
    x.push_publish(Ok(sent()));
    assert_eq!(publish::publish_due(&w.d, w.f.ws).await.unwrap(), 1);
    let request = x
        .calls()
        .into_iter()
        .find_map(|c| match c {
            ConnectorCall::Publish { request, .. } => Some(request),
            _ => None,
        })
        .unwrap();
    assert_eq!(request.alt_texts, ["Boyanmış bir figür, ahşap masada"]);
}

/// The platform's account mailbox, and an owner its emails go to.
fn mailbox(w: &mut World) -> Arc<ScriptedConnector> {
    let mail = Arc::new(ScriptedConnector::new(Provider::Mail));
    w.d.connectors = Arc::new(ScriptedRegistry::new().with_connector(mail.clone()));
    w.d.apps = Arc::new(FakeAppConfig {
        account_mailbox: Some(AccountMailbox {
            smtp_host: "smtp.example.com".into(),
            smtp_port: 465,
            tls: MailTls::Implicit,
            username: "noreply@jeeta.example".into(),
            password: "app-password".into(),
            from_address: "noreply@jeeta.example".into(),
            from_name: "Jeeta".into(),
        }),
        ..FakeAppConfig::default()
    });
    seat_owner(w);
    mail
}

/// The emails sent, oldest first.
fn mails(mail: &ScriptedConnector) -> Vec<MailMessage> {
    mail.calls()
        .into_iter()
        .filter_map(|c| match c {
            ConnectorCall::SendMail { message, .. } => Some(message),
            _ => None,
        })
        .collect()
}

/// The same day the people who run the workspace hear of a post that did not go out and why, and
/// of an account that needs a new sign-in: once each, an account again when it is lost anew.
#[tokio::test]
async fn a_post_that_did_not_go_out_and_a_lost_account_are_told_the_same_day() {
    let (mut w, x) = social_world().await;
    let m = material(&w, true).await;
    let p = finished(&w, "told", &[&m], vec![version(&w, &m, json!({}))]).await;
    let slot = social::version_schedule(
        &w.d,
        &agent(&w),
        input(schedule_input(&p, 0, &w, WHEN, "t")),
    )
    .await
    .unwrap()
    .publication
    .slot;
    w.d.clock = Arc::new(FixedClock(WHEN));
    x.push_publish(Err(ConnectorError::permanent_because(
        Cause::AccountRestricted,
        "HTTP 400 OAuthException (#25/2207050)",
    )));
    publish::publish_due(&w.d, w.f.ws).await.unwrap();
    let mail = mailbox(&mut w);
    let run = async |w: &World, minutes: i64| {
        let now = WHEN + time::Duration::minutes(minutes);
        let _ = jobs::run_studio_plan(&w.d, now).await;
        mails(&mail)
            .into_iter()
            .filter(|m| m.message_id.contains(".alert."))
            .collect::<Vec<_>>()
    };
    let received = || {
        Ok(SendReceipt {
            provider_id: "smtp-1".into(),
            cost_minor: None,
        })
    };
    // An email that could not go out is tried again.
    mail.push_mail(Err(ConnectorError::permanent("550")));
    assert_eq!(run(&w, 1).await.len(), 1);
    mail.push_mail(received());
    let told = run(&w, 11).await;
    assert_eq!(told.len(), 2);
    assert!(
        told[1].subject.ends_with("a planned post did not go out")
            && told[1]
                .text
                .contains("the platform has restricted this account")
            && told[1].text.contains("Yeni sezon başlıyor"),
        "{:?}",
        told[1]
    );
    assert_eq!(run(&w, 21).await.len(), 2);

    let lose = |w: &World, verified: time::OffsetDateTime| {
        w.uow.edit(|s| {
            for c in &mut s.capabilities {
                if c.capability.id == slot.capability_id {
                    c.capability.last_verified_at = Some(verified);
                    c.capability.connector_public["reconnect_required"] = json!(true);
                }
            }
        });
    };
    lose(&w, WHEN);
    mail.push_mail(received());
    let told = run(&w, 31).await;
    assert_eq!(told.len(), 3);
    assert!(
        told[2]
            .subject
            .ends_with("an account needs you to sign in again"),
        "{:?}",
        told[2]
    );
    assert_eq!(run(&w, 41).await.len(), 3);
    // It worked again and was lost again.
    lose(&w, WHEN + time::Duration::minutes(45));
    mail.push_mail(received());
    assert_eq!(run(&w, 51).await.len(), 4);
}

/// A post that is out is looked at once, as it stands; what is wrong goes to the people who run
/// the workspace, and nothing is taken down.
#[tokio::test]
async fn a_post_that_is_out_is_looked_at_once_and_a_problem_is_told_by_email() {
    let (mut w, x) = social_world().await;
    let m = material(&w, true).await;
    let p = finished(&w, "out", &[&m], vec![version(&w, &m, json!({}))]).await;
    let a = agent(&w);
    let slot = social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, WHEN, "t")))
        .await
        .unwrap()
        .publication
        .slot;
    w.d.clock = Arc::new(FixedClock(WHEN));
    x.push_publish(Ok(sent()));
    assert_eq!(publish::publish_due(&w.d, w.f.ws).await.unwrap(), 1);
    let later = WHEN + time::Duration::hours(1);
    // An account whose posts no agent can see offers none.
    assert!(checks(&w, &a, later).await.is_empty());
    w.uow.edit(|s| {
        for c in &mut s.capabilities {
            if c.capability.id == slot.capability_id {
                c.capability.kind_key = "instagram".into();
            }
        }
    });
    let mail = mailbox(&mut w);
    let due = checks(&w, &a, later).await;
    assert_eq!(due.len(), 1);
    assert!(due[0].2.contains("this post is out"));
    let at = Ctx {
        now: later,
        ..a.clone()
    };
    mail.push_mail(Ok(SendReceipt {
        provider_id: "smtp-1".into(),
        cost_minor: None,
    }));
    let out = social::post_check(&w.d, &at, verdict(slot.id, due[0].1, "fix"))
        .await
        .unwrap();
    assert!(out.told && out.project_id.is_none());
    let mails: Vec<_> = mail
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            ConnectorCall::SendMail { message, .. } => Some(message),
            _ => None,
        })
        .collect();
    assert_eq!(mails.len(), 1);
    assert!(
        mails[0].text.contains("yüzü kapatıyor"),
        "{}",
        mails[0].text
    );
    assert!(checks(&w, &a, later).await.is_empty());
    let s = w.uow.snapshot();
    let kept = s.studio.slots.iter().find(|x| x.id == slot.id).unwrap();
    assert_eq!(kept.state, SlotState::Published);
    // Two days on nobody is asked any more.
    w.uow.edit(|s| {
        s.ledger
            .retain(|r| !r.entry.action.as_str().contains("published_check"))
    });
    assert_eq!(checks(&w, &a, later).await.len(), 1);
    assert!(
        checks(&w, &a, WHEN + time::Duration::days(2))
            .await
            .is_empty()
    );
    // A story is looked at while the account still shows it.
    let format = |f: PostFormat| {
        w.uow.edit(|s| {
            for p in &mut s.posts.posts {
                if p.slot_id == slot.id {
                    p.format = f;
                }
            }
        });
    };
    format(PostFormat::Story);
    assert_eq!(checks(&w, &a, later).await.len(), 1);
    assert!(
        checks(&w, &a, WHEN + time::Duration::hours(24))
            .await
            .is_empty()
    );
    format(PostFormat::FeedPost);

    // Once a day its account's own list is held against it.
    w.uow.edit(|s| {
        for c in &mut s.capabilities {
            if c.capability.id == slot.capability_id {
                c.capability.last_verified_at = Some(later);
                c.capability.connector_public["access"]["scopes"] =
                    json!(["instagram_basic", "instagram_manage_insights"]);
            }
        }
    });
    let meta = Arc::new(ScriptedConnector::new(Provider::Meta));
    w.d.connectors = Arc::new(
        ScriptedRegistry::new()
            .with_connector(mail.clone())
            .with_connector(meta.clone()),
    );
    let publication = w.uow.snapshot().studio.publications[0].clone();
    let sent = {
        let mut r = w.uow.tenant(w.f.ws).await.unwrap();
        let (attempts, _) = r.studio().slots_evidence(&[slot.id]).await.unwrap();
        attempts[0].piece().text.clone()
    };
    let own = |id: &str, caption: &str, at: time::OffsetDateTime| OwnPost {
        id: id.into(),
        permalink: None,
        kind: OwnPostKind::Image,
        caption: Some(caption.into()),
        published_at: Some(at),
        items: None,
        metrics: BTreeMap::new(),
    };
    let before = own("older", "Eski", WHEN - time::Duration::days(3));
    let list = |posts: Vec<OwnPost>| {
        Ok(Some(OwnPostsPage {
            posts,
            ..OwnPostsPage::default()
        }))
    };
    let days = |n: i64| WHEN + time::Duration::days(n) + time::Duration::hours(2);
    let found = |w: &support::World| -> Vec<String> {
        w.uow
            .snapshot()
            .ledger
            .iter()
            .map(|r| r.entry.action.as_str().to_owned())
            .filter(|a| a.starts_with("social.published_change."))
            .collect()
    };
    let there = |caption: &str| own(&publication.external_id, caption, publication.published_at);
    let day = async |w: &support::World, n: i64, posts: Vec<OwnPost>| {
        meta.push_account_metrics(Ok(AccountMetrics {
            metrics: [("followers_count".into(), 68)].into(),
        }));
        meta.push_own_posts(list(posts));
        assert_eq!(
            social::accounts::read_days(&w.d, w.f.ws, days(n))
                .await
                .unwrap(),
            1
        );
    };
    // As it was sent, its white space changed; then a list too short to miss it.
    day(&w, 0, vec![there(&sent.replace(' ', "\n")), before.clone()]).await;
    day(&w, 1, vec![]).await;
    assert!(found(&w).is_empty());
    day(&w, 2, vec![there("Başka söz"), before.clone()]).await;
    day(&w, 3, vec![there("Yine başka"), before.clone()]).await;
    assert_eq!(found(&w), ["social.published_change.text"]);
    mail.push_mail(Ok(SendReceipt {
        provider_id: "smtp-2".into(),
        cost_minor: None,
    }));
    day(&w, 4, vec![before.clone()]).await;
    assert_eq!(found(&w).len(), 2);
    let removed = mail.calls().into_iter().rev().find_map(|c| match c {
        ConnectorCall::SendMail { message, .. } => Some(message),
        _ => None,
    });
    let removed = removed.unwrap();
    assert!(
        removed.subject.ends_with("a post is no longer live")
            && removed
                .text
                .contains("The Instagram post published on 24 October, Saturday is no longer"),
        "{removed:?}"
    );
    // Known to be gone, nothing is asked of the platform or told again; the post says so.
    let asked = meta.own_posts_calls().len();
    meta.push_account_metrics(Ok(AccountMetrics {
        metrics: [("followers_count".into(), 68)].into(),
    }));
    social::accounts::read_days(&w.d, w.f.ws, days(5))
        .await
        .unwrap();
    assert_eq!(meta.own_posts_calls().len(), asked);
    let owner = Ctx {
        now: days(5),
        ..w.ctx.clone()
    };
    let rows = jt_app::usecases::content::posts::posts(&w.d, &owner, Default::default())
        .await
        .unwrap()
        .rows;
    let row = rows.iter().find(|r| r.slot_id == Some(slot.id)).unwrap();
    assert_eq!(
        serde_json::to_value(row).unwrap()["changed_there"],
        "removed"
    );
}

/// What the version names beside its text goes to the platform with the post, its link says where
/// the visitors come from, and its first comment is written once it is out.
#[tokio::test]
async fn what_a_version_names_goes_out_beside_its_text() {
    let (mut w, x) = social_world().await;
    let m = material(&w, true).await;
    let p = finished(
        &w,
        "beside",
        &[&m],
        vec![version(
            &w,
            &m,
            json!({"text":"Yeni sezon: https://atolye.example/sezon","link":"https://atolye.example/sezon",
                "first_comment":" En sevdiğin renk hangisi? ","tagged":["@Seramik.Atolye","seramik.atolye"],
                "collaborators":["ortak_marka"]}),
        )],
    )
    .await;
    social::version_schedule(
        &w.d,
        &agent(&w),
        input(schedule_input(&p, 0, &w, WHEN, "t")),
    )
    .await
    .unwrap();
    w.d.clock = Arc::new(FixedClock(WHEN));
    x.push_publish(Ok(sent()));
    assert_eq!(publish::publish_due(&w.d, w.f.ws).await.unwrap(), 1);
    let calls = x.calls();
    let request = calls
        .iter()
        .find_map(|c| match c {
            ConnectorCall::Publish { request, .. } => Some(request),
            _ => None,
        })
        .unwrap();
    assert_eq!(request.extras.tagged, ["seramik.atolye"]);
    assert_eq!(request.extras.collaborators, ["ortak_marka"]);
    let link = request.link.as_ref().unwrap().as_str();
    assert!(
        link.starts_with("https://atolye.example/sezon?utm_source="),
        "{link}"
    );
    assert!(link.ends_with("&utm_medium=social"));
    assert!(request.text.contains(link), "{}", request.text);
    assert!(calls.iter().any(
        |c| matches!(c, ConnectorCall::FirstComment { external_id, text, .. }
        if external_id == "post-1" && text == "En sevdiğin renk hangisi?")
    ));
}

/// A text of an agent's own is sent back to its writer for a price or a shortage nobody at the
/// business wrote, a tag nobody can read aloud, and a picture AI made that does not say so.
#[tokio::test]
async fn a_delivery_that_would_mislead_a_reader_is_refused_with_its_reason() {
    let (w, _) = social_world().await;
    let m = material(&w, true).await;
    let drawn = material(&w, true).await;
    w.uow.edit(|s| {
        for x in &mut s.materials.materials {
            if x.id == drawn.id {
                x.origin = jt_studio::Origin::AiGenerated {
                    generator: "model".into(),
                };
            }
        }
    });
    let p = projects::project_create(
        &w.d,
        &w.ctx,
        input(json!({"request_key":"mislead","brief":"Yeni sezonu duyur","material_ids":[m.id, drawn.id]})),
    )
    .await
    .unwrap();
    let a = agent(&w);
    let c = content::area_claim(
        &w.d,
        &a,
        input(json!({"project_id":p.id,"expected_revision":p.revision})),
    )
    .await
    .unwrap();
    for (n, (shown, patch, reason)) in [
        (
            &m,
            json!({"text":"Figürler 1.250 TL"}),
            "price_not_in_cards",
        ),
        (&m, json!({"text":"Son 3 adet kaldı"}), "stock_not_in_cards"),
        (
            &m,
            json!({"first_comment":"Figürler 1.250 TL"}),
            "price_not_in_cards",
        ),
        (&m, json!({"tags":["elyapımıseramik"]}), "tag_not_readable"),
        (&drawn, json!({}), "ai_not_said"),
    ]
    .into_iter()
    .enumerate()
    {
        let e = content::area_deliver(
            &w.d,
            &a,
            input(json!({"project_id":p.id,"claim_token":c.claim_token,
                "request_key":format!("try-{n}"),"summary":"Hazır",
                "versions":[version(&w, shown, patch)]})),
        )
        .await
        .err()
        .unwrap_or_else(|| panic!("{reason} was let through"));
        assert_eq!(e.details["reason"], reason);
    }
}

/// On the day a post goes out an agent looks at the news once; `wait` moves the day's posts on and
/// asks for a new time.
#[tokio::test]
async fn the_day_of_a_post_is_looked_at_once_and_a_bad_day_moves_its_posts() {
    let (w, _) = social_world().await;
    let m = material(&w, true).await;
    let p = finished(&w, "day", &[&m], vec![version(&w, &m, json!({}))]).await;
    let a = agent(&w);
    let slot = social::version_schedule(&w.d, &a, input(schedule_input(&p, 0, &w, WHEN, "t")))
        .await
        .unwrap()
        .publication
        .slot;
    let look = Ctx {
        now: FIXED_NOW + time::Duration::hours(1),
        ..a.clone()
    };
    let e = social::post_check(&w.d, &look, verdict(slot.id, slot.revision, "wait"))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "not_today");
    social::post_check(&w.d, &look, passed(slot.id, slot.revision, m.id, "baktım"))
        .await
        .unwrap();
    assert!(checks(&w, &a, look.now).await.is_empty());

    // The morning of the day: is it a day to post?
    let morning = WHEN - time::Duration::hours(4);
    let due = checks(&w, &a, morning).await;
    assert_eq!(due.len(), 1);
    assert!(due[0].2.contains("Search today's news"), "{}", due[0].2);
    let at = Ctx {
        now: morning,
        ..a.clone()
    };
    let before = w.uow.snapshot();
    social::post_check(&w.d, &at, verdict(slot.id, slot.revision, "good"))
        .await
        .unwrap();
    assert!(checks(&w, &a, morning).await.is_empty());

    // The same morning, on a bad day.
    w.uow.edit(|s| *s = before);
    let out = social::post_check(&w.d, &at, verdict(slot.id, slot.revision, "wait"))
        .await
        .unwrap();
    assert_eq!(out.moved_to.as_deref(), Some("2026-10-27"));
    assert_eq!(out.project_id, Some(p.id));
    let s = w.uow.snapshot();
    let gone = s.studio.slots.iter().find(|x| x.id == slot.id).unwrap();
    assert!(!matches!(gone.state, SlotState::Ready | SlotState::Planned));
    let p = projects::project_get(&w.d, &w.ctx, projects::ProjectIdInput { project_id: p.id })
        .await
        .unwrap()
        .project;
    assert_eq!(
        p.hints.publish_day,
        Some(time::macros::date!(2026 - 10 - 27))
    );
    assert!(p.packages.last().unwrap().versions[0].slot_id.is_none());
    assert!(p.redo.is_none(), "nothing is wrong with the post itself");
}

/// Someone with no account sees the coming posts by the owner's link, and answers what waits for
/// approval only when the owner lets them.
#[tokio::test]
async fn the_plan_is_shown_and_answered_by_its_link_alone() {
    use jt_app::usecases::social::plan_page::*;
    let gate = jt_app::gate::NoStrategyYet;
    let (w, _) = social_world().await;
    seat_owner(&w);
    w.approval(true).await;
    // The world's own ready post would be on the plan too.
    let own = w.f.slot.id;
    w.uow.edit(|s| s.studio.slots.retain(|x| x.id != own));
    let (m, other) = (material(&w, true).await, material(&w, true).await);
    let p = finished(
        &w,
        "plan-link",
        &[&m, &other],
        vec![
            version(&w, &m, json!({})),
            version(&w, &other, json!({"text":"İkinci gönderi"})),
        ],
    )
    .await;
    let a = agent(&w);
    let later = datetime!(2026-10-26 10:00 UTC);
    for (n, at) in [(0, WHEN), (1, later)] {
        let key = format!("plan-{n}");
        social::version_schedule(&w.d, &a, input(schedule_input(&p, n, &w, at, &key)))
            .await
            .unwrap();
    }

    // The link is a person's to give away, and at first it only shows.
    assert!(plan_link_open(&w.d, &a, Default::default()).await.is_err());
    let open = plan_link_open(&w.d, &w.ctx, Default::default())
        .await
        .unwrap();
    assert!(!open.may_approve);
    let path = open.path.clone().unwrap();
    let token = path.strip_prefix(PAGE_PATH).unwrap();
    let page = plan_page(&w.d, &gate, token).await.unwrap();
    assert!(
        page.items.iter().map(|i| (i.title.as_str(), i.state)).eq([
            ("Yeni sezon başlıyor", PlanPageState::Waiting),
            ("İkinci gönderi", PlanPageState::Waiting)
        ]),
        "{:?}",
        page.items
    );
    let row = page.items[0].row_id.clone().unwrap();
    let post = plan_page_post(&w.d, &gate, token, &row).await.unwrap();
    assert!(post.text.contains("#seramik"));
    assert_eq!((post.media.len(), post.revision), (1, None));
    let e = plan_page_approve(
        &w.d,
        &gate,
        token,
        &row,
        PlanPageApproveInput { revision: 1 },
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);

    // Let to answer, by the same address.
    let may = plan_link_open(&w.d, &w.ctx, input(json!({"may_approve":true})))
        .await
        .unwrap();
    assert_eq!((may.path.as_deref(), may.may_approve), (Some(&*path), true));
    let post = plan_page_post(&w.d, &gate, token, &row).await.unwrap();
    let revision = post.revision.unwrap();
    // An answer to a text that changed meanwhile is refused.
    let stale = PlanPageApproveInput {
        revision: revision + 1,
    };
    let e = plan_page_approve(&w.d, &gate, token, &row, stale)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
    let page = plan_page_approve(&w.d, &gate, token, &row, PlanPageApproveInput { revision })
        .await
        .unwrap();
    assert_eq!(page.items[0].state, PlanPageState::Ready);

    // A change asked for sends the content back to its maker with the reader's words.
    let second = page.items[1].row_id.clone().unwrap();
    let post = plan_page_post(&w.d, &gate, token, &second).await.unwrap();
    assert!(post.can_ask_change);
    let page = plan_page_change(
        &w.d,
        &gate,
        token,
        &second,
        PlanPageChangeInput {
            revision: post.revision.unwrap(),
            note: "Daha kısa olsun".into(),
        },
    )
    .await
    .unwrap();
    assert!(
        page.items
            .iter()
            .all(|i| i.row_id.as_ref() != Some(&second))
    );
    let s = w.uow.snapshot();
    let area = s.production_projects.iter().find(|x| x.id == p.id).unwrap();
    assert_eq!(area.redo.as_ref().unwrap().note, "Daha kısa olsun");
    let said: Vec<&str> = s
        .ledger
        .iter()
        .map(|e| e.entry.action.as_str())
        .filter(|a| a.starts_with("social.plan_link."))
        .collect();
    assert_eq!(
        said,
        [
            "social.plan_link.opened",
            "social.plan_link.opened",
            "social.plan_link.approved",
            "social.plan_link.change_asked"
        ]
    );

    // Closed, the address opens nothing, as one that never was.
    plan_link_close(&w.d, &w.ctx).await.unwrap();
    for bad in [token, "x"] {
        assert_eq!(
            plan_page(&w.d, &gate, bad).await.unwrap_err().message,
            gone().message
        );
    }
}

/// A post an agent planned straight into the calendar is looked at as one made in the studio is:
/// with no content to go back to it comes off the plan and people are told; a person's stays.
#[tokio::test]
async fn a_post_planned_without_a_content_is_looked_at_too() {
    let (mut w, _) = social_world().await;
    let m = material(&w, true).await;
    let a = agent(&w);
    let plan = async |w: &World, ctx: &Ctx, days: i64, key: &str| {
        let at = WHEN + time::Duration::days(days);
        let at = at
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap();
        let i = json!({"capability_id": w.f.slot.capability_id, "publish_at": at,
            "format": "feed_post", "material_ids": [m.id], "text": "Yeni sezon",
            "request_key": key});
        social::plan::post_plan(&w.d, ctx, input(i))
            .await
            .unwrap()
            .slot
    };
    let slot = plan(&w, &a, 0, "agents").await;
    let owners = plan(&w, &w.ctx, 1, "owners").await;
    let look = Ctx {
        now: FIXED_NOW + time::Duration::hours(1),
        ..a.clone()
    };
    let due = checks(&w, &a, look.now).await;
    assert_eq!(due.len(), 1);
    assert_eq!((due[0].0, due[0].1), (slot.id, slot.revision));
    let e = social::post_check(&w.d, &look, verdict(owners.id, owners.revision, "fix"))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "not_an_agents_post");

    let mail = mailbox(&mut w);
    let told = || {
        mail.push_mail(Ok(SendReceipt {
            provider_id: "smtp-1".into(),
            cost_minor: None,
        }));
    };
    let state = |w: &World, id: SlotId| {
        let s = w.uow.snapshot();
        s.studio.slots.iter().find(|x| x.id == id).unwrap().state
    };
    let before = w.uow.snapshot();
    told();
    let out = social::post_check(&w.d, &look, verdict(slot.id, slot.revision, "fix"))
        .await
        .unwrap();
    assert!(out.told && !out.held && out.project_id.is_none());
    assert!(!matches!(
        state(&w, slot.id),
        SlotState::Ready | SlotState::Planned
    ));
    assert_eq!(state(&w, owners.id), SlotState::Ready);
    let sent = mails(&mail);
    assert_eq!(sent.len(), 1);
    assert!(sent[0].text.contains("yüzü kapatıyor"), "{}", sent[0].text);

    // Good, and its day is looked at; on a bad day it comes off the plan as well.
    w.uow.edit(|s| *s = before);
    social::post_check(&w.d, &look, passed(slot.id, slot.revision, m.id, "baktım"))
        .await
        .unwrap();
    assert_eq!(state(&w, slot.id), SlotState::Ready);
    let morning = Ctx {
        now: WHEN - time::Duration::hours(4),
        ..a.clone()
    };
    assert_eq!(checks(&w, &a, morning.now).await.len(), 1);
    told();
    let out = social::post_check(&w.d, &morning, verdict(slot.id, slot.revision, "wait"))
        .await
        .unwrap();
    assert!(out.told && out.moved_to.is_none() && out.project_id.is_none());
    assert!(!matches!(
        state(&w, slot.id),
        SlotState::Ready | SlotState::Planned
    ));
}
