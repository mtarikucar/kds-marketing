//! With the content module installed the planner's triggers open production areas (design
//! 2026-11-10 §6.3): an olay's new materials, a special day within its lead and a quiet channel
//! each give an agent an area to work, and nobody is asked for a package of posts. Without the
//! module the same triggers ask for posts as before (`studio_posts`).
#[path = "support/studio.rs"]
mod support;
use jt_app::{
    ports::{
        UnitOfWork,
        files::StoredFile,
        posts::{PackageStatus, PackageTrigger},
        production_projects::*,
    },
    usecases::{
        ideas, modules,
        studio::{library, planner, work as studio_work},
        work::{self, WorkKind},
    },
};
use jt_ledger::Actor;
use jt_studio::*;
use jt_tenancy::AgentConnectionId;
use jt_testkit::fakes::{FIXED_NOW, files::MemoryFiles};
use serde_json::json;
use std::sync::Arc;
use support::*;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// The Studio world (every module installed) with a real file store and an empty library.
async fn content_world() -> World {
    let mut w = world().await;
    w.d.files = Arc::new(MemoryFiles::default());
    w.uow.edit(|s| s.materials = Default::default());
    w
}

fn minutes(n: i64) -> OffsetDateTime {
    FIXED_NOW + Duration::minutes(n)
}

async fn workshop(w: &World) -> Olay {
    let o = jt_testkit::studio_contract::confirmed_olay(w.f.ws);
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    r.studio_materials().insert_olay(o.clone()).await.unwrap();
    r.commit().await.unwrap();
    o
}

/// A shareable, publishable image of `olay`, added at `at`.
async fn material(w: &World, olay: &Olay, at: OffsetDateTime) -> Material {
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
    let mut m = jt_testkit::studio_contract::eligible_material(olay, file.id);
    m.created_at = at;
    if let Some(share) = &mut m.share {
        share.at = at;
    }
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    r.studio().save_file(file).await.unwrap();
    r.studio_materials()
        .insert_material(m.clone())
        .await
        .unwrap();
    r.commit().await.unwrap();
    m
}

async fn plan(w: &World, at: OffsetDateTime) {
    planner::plan(&w.d, w.f.ws, at).await.unwrap();
}

/// The areas the system opened by `trigger`, oldest first.
fn opened(w: &World, trigger: AreaTrigger) -> Vec<ProductionProject> {
    let mut areas: Vec<_> = w
        .uow
        .snapshot()
        .production_projects
        .into_iter()
        .filter(|p| {
            p.workspace_id == w.f.ws
                && matches!(&p.opened_by, OpenedBy::System { trigger: t, .. } if *t == trigger)
        })
        .collect();
    areas.sort_by_key(|p| (p.created_at, p.id));
    areas
}

fn agent_at(w: &World, now: OffsetDateTime) -> jt_app::ctx::Ctx {
    let Actor::Human { user_id } = w.ctx.actor else {
        panic!()
    };
    let connection_id = AgentConnectionId::new_v7();
    jt_app::ctx::Ctx {
        actor: Actor::Agent {
            user_id,
            connection_id,
        },
        agent_connection_id: Some(connection_id),
        now,
        ..w.ctx.clone()
    }
}

#[tokio::test]
async fn an_olays_new_materials_open_one_area_for_an_agent_and_ask_nobody_for_posts() {
    let w = content_world().await;
    let o = workshop(&w).await;
    let first = material(&w, &o, minutes(0)).await;
    let second = material(&w, &o, minutes(1)).await;
    // Still settling: nothing yet. Half an hour after the last change: one area.
    plan(&w, minutes(20)).await;
    assert!(opened(&w, AreaTrigger::Olay).is_empty());
    plan(&w, minutes(31)).await;
    let areas = opened(&w, AreaTrigger::Olay);
    assert_eq!(areas.len(), 1);
    let area = &areas[0];
    assert_eq!(
        area.brief,
        "Prepare a post from the new materials of the event “Atölye”"
    );
    assert_eq!(area.start_at, Some(minutes(31)));
    assert_eq!(
        area.sources
            .iter()
            .map(|s| s.material_id)
            .collect::<Vec<_>>(),
        [first.id, second.id]
    );
    assert_eq!(area.hints.formats.first(), Some(&PostFormat::FeedPost));
    assert!(area.needs_agent(minutes(31)));

    // The request is kept as the record of what was asked for, answered at once: no agent is
    // asked for posts, and the area is the content agent's work.
    let s = w.uow.snapshot();
    let request = s
        .posts
        .requests
        .iter()
        .find(|q| q.trigger == PackageTrigger::Olay)
        .expect("the trigger's record");
    assert_eq!(request.status, PackageStatus::Answered);
    let OpenedBy::System { key, .. } = &area.opened_by else {
        panic!()
    };
    assert_eq!(&request.key, key);
    let a = agent_at(&w, minutes(31));
    assert!(
        studio_work::pending(&w.d, &a)
            .await
            .unwrap()
            .post_requests
            .is_empty()
    );
    let items = work::pending(&w.d, &a).await.unwrap().items;
    assert!(items.iter().any(
        |i| matches!(i.kind, WorkKind::ContentArea { project_id, .. } if project_id == area.id)
    ));
    assert!(
        !items
            .iter()
            .any(|i| matches!(i.kind, WorkKind::StudioPostRequest { .. }))
    );

    // Later runs open nothing twice; a new material, once settled, opens an area of its own.
    plan(&w, minutes(60)).await;
    plan(&w, minutes(300)).await;
    assert_eq!(opened(&w, AreaTrigger::Olay).len(), 1);
    let third = material(&w, &o, minutes(310)).await;
    plan(&w, minutes(341)).await;
    let areas = opened(&w, AreaTrigger::Olay);
    assert_eq!(areas.len(), 2);
    assert_eq!(
        areas[1]
            .sources
            .iter()
            .map(|s| s.material_id)
            .collect::<Vec<_>>(),
        [third.id]
    );
}

#[tokio::test]
async fn a_quiet_channel_gets_one_area_until_it_is_made_and_no_one_is_asked_to_shoot() {
    let w = content_world().await;
    // No material at all: the agent may make the visual itself (the setting is on).
    plan(&w, minutes(0)).await;
    let areas = opened(&w, AreaTrigger::Floor);
    assert_eq!(areas.len(), 1);
    let area = &areas[0];
    assert!(area.sources.is_empty());
    assert_eq!(area.hints.capability_ids, [w.f.slot.capability_id]);
    assert!(
        area.brief
            .ends_with("has no post yet; prepare the first one"),
        "{}",
        area.brief
    );
    let unfilled = |w: &World| {
        w.uow
            .snapshot()
            .materials
            .shoot_requests
            .iter()
            .filter(|q| matches!(q.reason, ShootReason::SlotUnfilled { .. }))
            .count()
    };
    assert_eq!(unfilled(&w), 0);
    // The days go by and the area is not finished: the channel asks for no second one.
    for day in 1..=3 {
        plan(&w, FIXED_NOW + Duration::days(day)).await;
    }
    assert_eq!(opened(&w, AreaTrigger::Floor).len(), 1);

    // Where the workspace wants a real capture in every content, the channel asks for one.
    let w = content_world().await;
    library::material_policy_set(
        &w.d,
        &w.ctx,
        serde_json::from_value(
            json!({"lead_days":21,"reuse_days":14,"recap_days":30,"ai_standalone":false}),
        )
        .unwrap(),
    )
    .await
    .unwrap();
    plan(&w, minutes(0)).await;
    assert!(opened(&w, AreaTrigger::Floor).is_empty());
    assert_eq!(unfilled(&w), 1);
}

#[tokio::test]
async fn without_the_social_module_materials_still_open_areas_and_no_channel_is_watched() {
    let w = content_world().await;
    modules::remove(&w.d, &w.ctx, modules::SOCIAL)
        .await
        .unwrap();
    let o = workshop(&w).await;
    material(&w, &o, minutes(0)).await;
    plan(&w, minutes(31)).await;
    assert_eq!(opened(&w, AreaTrigger::Olay).len(), 1);
    assert!(opened(&w, AreaTrigger::Floor).is_empty());
    // A person's brake stops the triggers altogether.
    let w = content_world().await;
    jt_app::usecases::studio::control::brake(
        &w.d,
        &w.ctx,
        serde_json::from_value(json!({"engaged":true,"lane":"organic","expected_revision":0}))
            .unwrap(),
    )
    .await
    .unwrap();
    let o = workshop(&w).await;
    material(&w, &o, minutes(0)).await;
    plan(&w, minutes(31)).await;
    assert!(opened(&w, AreaTrigger::Olay).is_empty());
    assert!(opened(&w, AreaTrigger::Floor).is_empty());
}

/// A content a person opened, with `materials` as its sources.
async fn content_of(w: &World, key: &str, materials: &[&Material]) -> ProductionProject {
    jt_app::usecases::studio::projects::project_create(
        &w.d,
        &w.ctx,
        serde_json::from_value(json!({"request_key":key,"brief":"Haftanın paylaşımı",
            "material_ids":materials.iter().map(|m| m.id).collect::<Vec<_>>()}))
        .unwrap(),
    )
    .await
    .unwrap()
}

/// Adds `materials` to area `p`'s sources, as an agent does with `studio.project_materials`.
async fn attach(w: &World, p: &ProductionProject, materials: &[&Material]) -> ProductionProject {
    let a = agent_at(w, w.ctx.now);
    jt_app::usecases::studio::projects::project_materials(
        &w.d,
        &a,
        serde_json::from_value(json!({"project_id":p.id,"expected_revision":p.revision,
            "add":materials.iter().map(|m| m.id).collect::<Vec<_>>()}))
        .unwrap(),
    )
    .await
    .unwrap()
}

/// An agent takes area `p` at `at` and delivers one version showing `shown`.
async fn deliver(w: &World, p: &ProductionProject, shown: &Material, at: OffsetDateTime) {
    let a = agent_at(w, at);
    let c = jt_app::usecases::content::area_claim(
        &w.d,
        &a,
        serde_json::from_value(json!({"project_id":p.id,"expected_revision":p.revision})).unwrap(),
    )
    .await
    .unwrap();
    jt_app::usecases::content::area_deliver(
        &w.d,
        &a,
        serde_json::from_value(json!({"project_id":p.id,"claim_token":c.claim_token,
            "request_key":format!("{}-delivery", p.id),"summary":"Hazır",
            "versions":[{"format":"feed_post","text":"Yeni hali","tags":[],
                "material_ids":[shown.id],"hypothesis_id":w.f.slot.chain.hypothesis_id}]}))
        .unwrap(),
    )
    .await
    .unwrap();
}

fn sources(p: &ProductionProject) -> Vec<MaterialId> {
    p.sources.iter().map(|s| s.material_id).collect()
}

/// The production sequence of 19 November 2026: two images of a confirmed olay are attached by
/// an agent to two contents that already existed, and the agent delivers their new versions
/// with those images. Half an hour after the images arrived the olay trigger finds nothing new:
/// it used to open a third content for the same two images. A new image later still
/// opens a content of its own, of that image alone.
#[tokio::test]
async fn images_an_agent_attached_to_existing_contents_open_no_content_of_their_own() {
    let w = content_world().await;
    let o = workshop(&w).await;
    let first = content_of(&w, "first", &[]).await;
    let second = content_of(&w, "second", &[]).await;
    let a = material(&w, &o, minutes(0)).await;
    let b = material(&w, &o, minutes(0)).await;
    let first = attach(&w, &first, &[&a]).await;
    let second = attach(&w, &second, &[&b]).await;
    deliver(&w, &first, &a, minutes(33)).await;
    deliver(&w, &second, &b, minutes(33)).await;
    plan(&w, minutes(33)).await;
    plan(&w, minutes(120)).await;
    assert!(
        opened(&w, AreaTrigger::Olay).is_empty(),
        "the images are already the two contents'"
    );
    assert!(
        !w.uow
            .snapshot()
            .posts
            .requests
            .iter()
            .any(|q| q.trigger == PackageTrigger::Olay),
        "nothing is asked for them"
    );

    // The olay keeps receiving its daily images: the next batch is new, and makes one content.
    let next = material(&w, &o, minutes(400)).await;
    plan(&w, minutes(431)).await;
    let areas = opened(&w, AreaTrigger::Olay);
    assert_eq!(areas.len(), 1);
    assert_eq!(sources(&areas[0]), [next.id]);
}

/// Of a batch where some images are already a content's and some are new, the new ones make the
/// request; an image held only by an archived content stays taken (giving it back would open the
/// content the person closed again); an image taken out of a content's sources is new again.
#[tokio::test]
async fn a_mixed_batch_asks_for_its_new_images_and_an_archived_content_keeps_its_own() {
    let w = content_world().await;
    let o = workshop(&w).await;
    let used = material(&w, &o, minutes(0)).await;
    let archived = material(&w, &o, minutes(0)).await;
    let removed = material(&w, &o, minutes(0)).await;
    let fresh = material(&w, &o, minutes(1)).await;
    content_of(&w, "holder", &[&used]).await;
    let closed = content_of(&w, "closed", &[&archived]).await;
    jt_app::usecases::studio::projects::project_update(
        &w.d,
        &w.ctx,
        serde_json::from_value(
            json!({"project_id":closed.id,"expected_revision":closed.revision,"archived":true}),
        )
        .unwrap(),
    )
    .await
    .unwrap();
    let left = content_of(&w, "left", &[&removed]).await;
    jt_app::usecases::studio::projects::project_materials(
        &w.d,
        &w.ctx,
        serde_json::from_value(
            json!({"project_id":left.id,"expected_revision":left.revision,
            "remove":[removed.id]}),
        )
        .unwrap(),
    )
    .await
    .unwrap();
    plan(&w, minutes(32)).await;
    let areas = opened(&w, AreaTrigger::Olay);
    assert_eq!(areas.len(), 1);
    assert_eq!(sources(&areas[0]), [removed.id, fresh.id]);
    // The request lists what it asked for: nothing more is asked later.
    plan(&w, minutes(300)).await;
    assert_eq!(opened(&w, AreaTrigger::Olay).len(), 1);
}

async fn planned(w: &World, v: serde_json::Value) -> Idea {
    ideas::propose(&w.d, &w.ctx, serde_json::from_value(v).unwrap())
        .await
        .unwrap()
        .idea
}

fn stored(w: &World, id: IdeaId) -> Idea {
    w.uow
        .snapshot()
        .ideas
        .into_iter()
        .map(|(_, i)| i)
        .find(|i| i.id == id)
        .unwrap()
}

/// The çekim listesi's request of idea `id`.
fn shoot_of(w: &World, id: IdeaId) -> ShootRequest {
    w.uow
        .snapshot()
        .materials
        .shoot_requests
        .into_iter()
        .find(|q| q.reason == ShootReason::Idea { idea_id: id })
        .unwrap()
}

/// The plan (26 December 2026): an idea with a day and a shoot asks the owner for it, the file
/// they upload is the idea's, and five days before its day its production opens by itself, once,
/// with that file and that day. No other trigger takes the file meanwhile.
#[tokio::test]
async fn a_planned_idea_asks_for_its_shoot_and_is_made_for_its_day() {
    let w = content_world().await;
    let today = istanbul_day(FIXED_NOW);
    let day = today + Duration::days(10);
    let idea = planned(
        &w,
        json!({"title":"Boyama videosu","angle":"Fırça darbeleri","format":"feed_post",
            "day":day.to_string(),"shoot":"Boyama yaparken 10 saniye, yandan"}),
    )
    .await;
    let q = shoot_of(&w, idea.id);
    assert_eq!(q.status, ShootStatus::Open);
    assert_eq!(q.text, "Boyama yaparken 10 saniye, yandan");
    assert!(q.week_start <= day && day < q.week_start + Duration::days(7));

    // The owner's file: the request is done and the idea is made from it.
    let o = workshop(&w).await;
    let m = material(&w, &o, minutes(0)).await;
    jt_app::usecases::content::compose::files_add(
        &w.d,
        &w.ctx,
        serde_json::from_value(json!({"request_key":"cekim-1",
            "target":{"kind":"need","shoot_request_id":q.id},"file_ids":[m.file_id]}))
        .unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(shoot_of(&w, idea.id).status, ShootStatus::Done);
    assert_eq!(stored(&w, idea.id).material_ids, [m.id]);

    // Too early, and the olay trigger leaves the file to the plan.
    plan(&w, minutes(60)).await;
    assert!(opened(&w, AreaTrigger::Plan).is_empty());
    assert!(opened(&w, AreaTrigger::Olay).is_empty());

    plan(&w, FIXED_NOW + Duration::days(5)).await;
    plan(&w, FIXED_NOW + Duration::days(6)).await;
    let areas = opened(&w, AreaTrigger::Plan);
    assert_eq!(areas.len(), 1);
    assert_eq!(sources(&areas[0]), [m.id]);
    assert_eq!(areas[0].hints.publish_day, Some(day));
    assert_eq!(areas[0].hints.formats, [PostFormat::FeedPost]);
    assert_eq!(areas[0].brief, "Boyama videosu: Fırça darbeleri");
    let made = stored(&w, idea.id);
    assert_eq!(made.status, IdeaStatus::InProduction);
    assert_eq!(made.area_id, Some(areas[0].id));

    // In production only its day moves, and the production is told.
    let later = (day + Duration::days(2)).to_string();
    ideas::plan(
        &w.d,
        &w.ctx,
        serde_json::from_value(json!({"idea_id":idea.id,"day":later})).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(
        opened(&w, AreaTrigger::Plan)[0].hints.publish_day,
        Some(day + Duration::days(2))
    );
    let e = ideas::plan(
        &w.d,
        &w.ctx,
        serde_json::from_value(json!({"idea_id":idea.id,"material_ids":[]})).unwrap(),
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["reason"], "status_change_not_allowed");
}

#[tokio::test]
async fn a_plan_without_its_shoot_makes_nothing_and_a_shoot_nobody_will_do_frees_the_day() {
    let w = content_world().await;
    let today = istanbul_day(FIXED_NOW);
    let idea = planned(
        &w,
        json!({"title":"Atölyeden kareler","day":(today + Duration::days(2)).to_string(),
            "shoot":"Atölyeden 3 kare"}),
    )
    .await;
    plan(&w, minutes(0)).await;
    assert!(opened(&w, AreaTrigger::Plan).is_empty());
    // Its account is not kept waiting for it: the quiet channel still gets its content.
    assert_eq!(opened(&w, AreaTrigger::Floor).len(), 1);
    // The words change with the plan, on the same request.
    let first = shoot_of(&w, idea.id);
    ideas::plan(
        &w.d,
        &w.ctx,
        serde_json::from_value(json!({"idea_id":idea.id,"shoot":"Atölyeden 5 kare"})).unwrap(),
    )
    .await
    .unwrap();
    let q = shoot_of(&w, idea.id);
    assert_eq!((q.id, q.text.as_str()), (first.id, "Atölyeden 5 kare"));
    library::shoot_resolve(
        &w.d,
        &w.ctx,
        serde_json::from_value(json!({"request_id":q.id,"status":"dismissed"})).unwrap(),
    )
    .await
    .unwrap();
    let parked = stored(&w, idea.id);
    assert_eq!(parked.status, IdeaStatus::Parked);
    assert!(parked.reason.is_some());

    // A day that passed is not planned, and an idea whose day passed is not made by itself.
    let e = ideas::propose(
        &w.d,
        &w.ctx,
        serde_json::from_value(
            json!({"title":"Geç kaldı","day":(today - Duration::days(1)).to_string()}),
        )
        .unwrap(),
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["field"], "day");
    planned(&w, json!({"title":"Bugünün fikri","day":today.to_string()})).await;
    plan(&w, FIXED_NOW + Duration::days(2)).await;
    assert!(opened(&w, AreaTrigger::Plan).is_empty());
}

#[tokio::test]
async fn a_channel_the_plan_reaches_soon_is_not_quiet() {
    let w = content_world().await;
    let day = istanbul_day(FIXED_NOW) + Duration::days(1);
    planned(&w, json!({"title":"Yarının fikri","day":day.to_string()})).await;
    plan(&w, minutes(0)).await;
    assert_eq!(opened(&w, AreaTrigger::Plan).len(), 1);
    assert!(opened(&w, AreaTrigger::Floor).is_empty());
}

/// The shoot page (26 December 2026): the owner's one link shows whoever holds it what is to be
/// shot, the nearest day first, takes an iPhone's video for it with no account, and ends when it
/// is closed, replaced, or its opener loses the role.
#[tokio::test]
async fn anyone_with_the_link_sends_a_shoot_from_their_phone() {
    use jt_app::usecases::studio::{
        files::{FileStreamInput, QUICKTIME, StreamOut},
        shoot_page::*,
    };
    let w = content_world().await;
    let gate = jt_app::gate::NoStrategyYet;
    seat_owner(&w);
    let today = istanbul_day(FIXED_NOW);
    let day = |n| (today + Duration::days(n)).to_string();
    let later = planned(
        &w,
        json!({"title":"Kutu açılışı","day":day(14),"shoot":"Kutuyu açarken 10 saniye"}),
    )
    .await;
    let first = planned(
        &w,
        json!({"title":"Boyama videosu","format":"reel","day":day(10),
            "shoot":"Boyama yaparken 10 saniye, yandan"}),
    )
    .await;

    assert_eq!(shoot_link_get(&w.d, &w.ctx).await.unwrap().path, None);
    let mut rep = w.ctx.clone();
    rep.role_key = Some("rep".into());
    assert!(
        shoot_link_open(&w.d, &rep, Default::default())
            .await
            .is_err()
    );
    let open = shoot_link_open(&w.d, &w.ctx, Default::default())
        .await
        .unwrap();
    let again = shoot_link_open(&w.d, &w.ctx, Default::default())
        .await
        .unwrap();
    assert_eq!(open, again);
    assert_eq!(shoot_link_get(&w.d, &w.ctx).await.unwrap(), open);
    let token = open
        .path
        .unwrap()
        .strip_prefix(PAGE_PATH)
        .unwrap()
        .to_owned();

    let page = shoot_page(&w.d, &gate, &token).await.unwrap();
    assert_eq!(
        page.items
            .iter()
            .map(|i| (i.title.as_deref(), i.format, i.files))
            .collect::<Vec<_>>(),
        [
            (Some("Boyama videosu"), Some(PostFormat::Reel), 0),
            (Some("Kutu açılışı"), None, 0)
        ]
    );
    // Another address of the same workspace, and one of nobody's, are told alike.
    let mut forged = token.clone().into_bytes();
    forged[63] = if forged[63] == b'0' { b'1' } else { b'0' };
    for bad in [
        String::from_utf8(forged).unwrap(),
        "x".into(),
        "0".repeat(64),
    ] {
        assert_eq!(
            shoot_page(&w.d, &gate, &bad).await.unwrap_err().message,
            gone().message
        );
    }

    let request = shoot_of(&w, first.id).id;
    let input = |key: &str, mime: &str| FileStreamInput {
        request_key: key.into(),
        filename: "IMG_0001.MOV".into(),
        content_type: Some(mime.into()),
        declared_len: None,
        content_range: None,
    };
    let mut movie = 16u32.to_be_bytes().to_vec();
    movie.extend(b"ftypqt  \0\0\0\0");
    movie.extend(72u32.to_be_bytes());
    movie.extend(b"mdat");
    movie.extend([7u8; 64]);
    let mut body = jt_testkit::fakes::files::Chunks::of(&movie);
    let e = shoot_page_file(
        &w.d,
        &gate,
        &token,
        input("pdf", "application/pdf"),
        &mut body,
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["reason"], "type");
    let StreamOut::Stored(file) =
        shoot_page_file(&w.d, &gate, &token, input("mov", QUICKTIME), &mut body)
            .await
            .unwrap()
    else {
        panic!("sent whole")
    };
    let send = |key: &str| ShootPageSendInput {
        request_key: key.into(),
        file_ids: vec![file.id],
    };
    let page = shoot_page_send(&w.d, &gate, &token, request, send("s1"))
        .await
        .unwrap();
    assert_eq!((page.items[0].files, page.items[0].room), (1, 19));
    // It is the owner's file for that request: their analysis and share decide as ever.
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    let m = r
        .studio_materials()
        .material_by_file(file.id)
        .await
        .unwrap()
        .unwrap();
    drop(r);
    let upload = m.upload_for.unwrap();
    assert_eq!(upload.shoot_request_id, Some(request));
    assert_eq!(Actor::Human { user_id: upload.by }, w.ctx.actor);
    assert!(m.share.is_none());
    // On the map the file is made from the idea it was shot for.
    let s = w.uow.snapshot();
    let record = |field: &str, id: serde_json::Value| {
        let mut of = s.flow.records.iter().map(|(_, r)| r);
        of.rfind(|r| r.data.get(field) == Some(&id)).unwrap()
    };
    let reason = s.materials.shoot_requests.iter().find(|q| q.id == request);
    let ShootReason::Idea { idea_id } = &reason.unwrap().reason else {
        panic!("an idea asked for it")
    };
    let idea = record("idea_id", json!(idea_id));
    assert_eq!(record("material_id", json!(m.id)).inputs, [idea.id]);
    assert_eq!(shoot_of(&w, first.id).status, ShootStatus::Open);
    assert_eq!(shoot_of(&w, later.id).status, ShootStatus::Open);

    // Whoever opened it may no longer open one: it stops with them.
    w.uow
        .edit(|s| s.memberships[0].status = jt_tenancy::MembershipStatus::Removed);
    assert_eq!(
        shoot_page(&w.d, &gate, &token).await.unwrap_err().message,
        gone().message
    );
    w.uow
        .edit(|s| s.memberships[0].status = jt_tenancy::MembershipStatus::Active);

    // A new address ends the old one; closing ends them all.
    let renewed = shoot_link_open(&w.d, &w.ctx, ShootLinkOpenInput { renew: true })
        .await
        .unwrap()
        .path
        .unwrap();
    let fresh = renewed.strip_prefix(PAGE_PATH).unwrap();
    assert_ne!(fresh, token);
    assert_eq!(
        shoot_page(&w.d, &gate, &token).await.unwrap_err().message,
        gone().message
    );
    shoot_page(&w.d, &gate, fresh).await.unwrap();
    assert_eq!(
        shoot_link_close(&w.d, &w.ctx).await.unwrap(),
        shoot_link_get(&w.d, &w.ctx).await.unwrap()
    );
    assert_eq!(
        shoot_page(&w.d, &gate, fresh).await.unwrap_err().message,
        gone().message
    );
}

/// A day whose post fell through is filled from ideas kept without a day, as many as the good files
/// no idea uses can carry.
#[tokio::test]
async fn good_files_nobody_uses_are_kept_as_spare_ideas() {
    use jt_app::usecases::studio::outlook::PlanJob;
    let w = content_world().await;
    let olay = workshop(&w).await;
    let agent = agent_at(&w, FIXED_NOW);
    let mut files = Vec::new();
    for _ in 0..18 {
        files.push(material(&w, &olay, FIXED_NOW).await.id);
    }
    let spare = async || {
        plan_jobs(&w, &agent)
            .await
            .into_iter()
            .find_map(|j| match j {
                PlanJob::Spare { missing, files } => Some((missing, files)),
                _ => None,
            })
            .unwrap()
    };
    // Sixteen missing days need a file each first: twelve of the weeks ahead, one that is left of
    // this week and three of the next.
    let (missing, kept) = spare().await;
    assert_eq!((missing, kept.len()), (2, 2));
    // An empty day is offered with photos no other day is offered; the nearest ones, too near for a
    // shoot, are offered because there are photos.
    let days: Vec<_> = plan_jobs(&w, &agent)
        .await
        .into_iter()
        .filter_map(|j| match j {
            PlanJob::Day(d) => Some(d),
            _ => None,
        })
        .collect();
    let today = istanbul_day(FIXED_NOW);
    assert_eq!(days.len(), 3);
    assert!(days.iter().all(|d| !d.reel));
    // Four days are all it takes for a shoot to be too late.
    let near = today + Duration::days(jt_studio::IDEA_PREP_DAYS);
    assert!(days.iter().all(|d| d.soon == (d.day < near)));
    assert!(days[0].soon && days[0].day >= today + Duration::days(2));
    let offered: std::collections::BTreeSet<_> =
        days.iter().flat_map(|d| &d.files).chain(&kept).collect();
    assert_eq!(offered.len(), 14);

    planned(
        &w,
        json!({"title": "Atölyeden bir kare", "format": "feed_post", "material_ids": [files[0]]}),
    )
    .await;
    assert_eq!(spare().await.0, 1);
}

/// A day too near for a shoot, with no photo left and no spare idea, takes an idea of a later day
/// that is ready to be made; the later day has time for a shoot.
#[tokio::test]
async fn a_near_day_without_a_photo_takes_a_later_idea_that_is_ready() {
    use jt_app::usecases::studio::outlook::PlanJob;
    let w = content_world().await;
    let olay = workshop(&w).await;
    let agent = agent_at(&w, FIXED_NOW);
    let today = istanbul_day(FIXED_NOW);
    let near = async || {
        plan_jobs(&w, &agent)
            .await
            .into_iter()
            .find_map(|j| match j {
                PlanJob::Day(d) if d.soon => Some(d),
                _ => None,
            })
    };
    let ready = async |days: i64| {
        let file = material(&w, &olay, FIXED_NOW).await.id;
        planned(
            &w,
            json!({"title": format!("Hazır {days}"), "format": "feed_post",
                "day": (today + Duration::days(days)).to_string(), "material_ids": [file]}),
        )
        .await
        .id
    };
    // The next one's own day would be left without time for a shoot.
    ready(13).await;
    assert_eq!(near().await, None);
    let (first, last) = (ready(14).await, ready(20).await);
    let day = near().await.unwrap();
    assert_eq!(day.spare, [last, first]);
    assert!(day.files.is_empty());
    // A photo no idea uses comes before a post of another day.
    for _ in 0..12 {
        material(&w, &olay, FIXED_NOW).await;
    }
    let day = near().await.unwrap();
    assert!(day.spare.is_empty() && !day.files.is_empty());
}

/// The pieces of the plan an agent is offered.
async fn plan_jobs(
    w: &World,
    ctx: &jt_app::ctx::Ctx,
) -> Vec<jt_app::usecases::studio::outlook::PlanJob> {
    use jt_app::usecases::work::{self, WorkKind};
    work::pending(&w.d, ctx)
        .await
        .unwrap()
        .items
        .into_iter()
        .filter_map(|i| match i.kind {
            WorkKind::IdeasPlanAhead(j) => Some(j),
            _ => None,
        })
        .collect()
}

/// One person of the business films: an agent asks for three shoots a week at most, a person for as
/// many as they like.
#[tokio::test]
async fn an_agent_asks_for_three_shoots_a_week_at_most() {
    let w = content_world().await;
    let agent = agent_at(&w, FIXED_NOW);
    let day = istanbul_day(FIXED_NOW) + Duration::days(21);
    let monday = day - Duration::days(i64::from(day.weekday().number_days_from_monday()));
    let ask = async |ctx: &jt_app::ctx::Ctx, n: i64, week: i64| {
        ideas::propose(
            &w.d,
            ctx,
            serde_json::from_value(json!({"title": format!("Çekim {n}"), "format": "reel",
                "day": (monday + Duration::days(7 * week + n)).to_string(),
                "basis": "Müşteriler soruyor", "hook": format!("Bu masada {n} ne var?"),
                "hook_options": ["İlk fırça darbesi"], "shoot": "Boyama masasını çek"}))
            .unwrap(),
        )
        .await
    };
    ask(&agent, 0, 0).await.unwrap();
    let second = ask(&agent, 1, 0).await.unwrap();
    ask(&agent, 2, 0).await.unwrap();
    let e = ask(&agent, 3, 0).await.unwrap_err();
    assert_eq!(e.details["reason"], "shoot_week_full");
    ask(&w.ctx, 4, 0).await.unwrap();
    // Another week has room, and a shoot already asked for is not asked twice.
    ask(&agent, 5, 1).await.unwrap();
    ideas::plan(
        &w.d,
        &agent,
        serde_json::from_value(
            json!({"idea_id": second.idea.id, "shoot": "Boyamayı yakından çek"}),
        )
        .unwrap(),
    )
    .await
    .unwrap();
}

/// The plan fills itself (26 December 2026), one empty day at a time (27 December): an agent is
/// offered the nearest empty days, and which idea's shoot did not come in time, until all is right.
#[tokio::test]
async fn an_agent_is_asked_to_fill_the_weeks_ahead_and_to_move_what_was_not_shot() {
    use jt_app::usecases::studio::outlook::PlanJob;
    let w = content_world().await;
    let today = istanbul_day(FIXED_NOW);
    let agent = agent_at(&w, FIXED_NOW);
    // A person is not asked to plan.
    assert_eq!(plan_jobs(&w, &w.ctx).await, []);

    // Next week and four more of three posts, three days at a time. Without a photo in hand the days
    // too near for a shoot are not asked for.
    let mut filled = Vec::new();
    for _ in 0..5 {
        let jobs = plan_jobs(&w, &agent).await;
        assert_eq!(jobs.len(), 3);
        let before = filled.clone();
        for j in jobs {
            let PlanJob::Day(d) = j else {
                panic!("the account takes neither stories nor reels: {j:?}")
            };
            assert!(!d.reel);
            assert!(d.day >= today + Duration::days(5) && !filled.contains(&d.day));
            assert_eq!(d.theme.as_deref(), filled_theme(&before, d.day));
            planned(
                &w,
                json!({"title": format!("Fikir {}", d.day), "format": "feed_post",
                    "purpose": "interest", "theme": "Kış", "day": d.day.to_string()}),
            )
            .await;
            filled.push(d.day);
        }
    }
    assert_eq!(plan_jobs(&w, &agent).await, []);

    // Its shoot has not come three days before: it is late until it moves.
    let late = planned(
        &w,
        json!({"title": "Boyama", "day": (today + Duration::days(3)).to_string(),
            "purpose": "introduce", "theme": "Kış",
            "shoot": "Boyama videosu"}),
    )
    .await;
    assert_eq!(plan_jobs(&w, &agent).await, []);
    let next_day = agent_at(&w, FIXED_NOW + Duration::days(1));
    let moves = async || {
        plan_jobs(&w, &next_day)
            .await
            .into_iter()
            .find_map(|j| match j {
                PlanJob::Move { ideas } => Some(ideas),
                _ => None,
            })
    };
    assert_eq!(
        moves()
            .await
            .unwrap()
            .iter()
            .map(|l| l.idea_id)
            .collect::<Vec<_>>(),
        [late.id]
    );
    ideas::plan(
        &w.d,
        &next_day,
        serde_json::from_value(
            json!({"idea_id": late.id, "day": (today + Duration::days(14)).to_string()}),
        )
        .unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(moves().await, None);

    // An idea that does not say what it is for is asked about, beside what its month is made of.
    let day = filled[3] + Duration::days(1);
    let unsaid = planned(
        &w,
        json!({"title": "Sipariş nasıl verilir", "format": "carousel", "day": day.to_string()}),
    )
    .await;
    let jobs = plan_jobs(&w, &agent).await;
    let [
        PlanJob::Say {
            month,
            theme,
            missing,
            ideas: named,
        },
    ] = &jobs[..]
    else {
        panic!("one thing is left to say: {jobs:?}")
    };
    assert_eq!(*month, day.to_string()[..7]);
    assert_eq!(theme.as_deref(), Some("Kış"));
    assert!(missing.contains(&jt_studio::IdeaPurpose::Sell));
    assert_eq!(*named, [unsaid.id]);
    ideas::plan(
        &w.d,
        &agent,
        serde_json::from_value(json!({"idea_id": unsaid.id, "purpose": "sell", "theme": "Kış"}))
            .unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(plan_jobs(&w, &agent).await, []);
}

/// The theme a day is offered with: its month's, once an idea of that month named one.
fn filled_theme(filled: &[time::Date], day: time::Date) -> Option<&'static str> {
    filled
        .iter()
        .any(|f| (f.year(), f.month()) == (day.year(), day.month()))
        .then_some("Kış")
}

#[tokio::test]
async fn the_week_is_reported_once_on_monday_morning_and_not_when_turned_off() {
    use jt_app::{
        ports::connectors::{ACCOUNT_MAIL_SCOPE, AccountMailbox, SendReceipt},
        usecases::studio::weekly_report,
    };
    use jt_connector::{ConnectorError, MailTls, Provider};
    use jt_testkit::fakes::{ConnectorCall, FakeAppConfig, ScriptedConnector, ScriptedRegistry};

    let mut w = content_world().await;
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
    let sent = || -> Vec<_> {
        mail.calls()
            .into_iter()
            .filter_map(|c| match c {
                ConnectorCall::SendMail {
                    workspace_id,
                    message,
                    ..
                } => {
                    assert_eq!(workspace_id, ACCOUNT_MAIL_SCOPE);
                    Some(message)
                }
                _ => None,
            })
            .collect()
    };
    let send = async |at| weekly_report::mail_week(&w.d, w.f.ws, at).await.unwrap();
    // Thursday 22 October 2026, 12:00 in Istanbul; the next Monday is the 26th.
    let monday = time::macros::datetime!(2026-10-26 06:00 UTC);

    seat_owner(&w);
    // Neither a post nor a plan: nothing to report.
    assert!(!send(monday).await);
    planned(
        &w,
        json!({"title": "Boyama", "day": "2026-10-30", "shoot": "Boyama videosu"}),
    )
    .await;
    // Not before nine, nor days late.
    assert!(!send(monday - Duration::minutes(1)).await);
    assert!(!send(monday + Duration::days(2)).await);
    assert!(sent().is_empty());

    // The mail server is busy: tried again later, then once and no more.
    mail.push_mail(Err(ConnectorError::transient("busy")));
    assert!(!send(monday).await);
    mail.push_mail(Ok(SendReceipt {
        provider_id: "smtp-1".into(),
        cost_minor: None,
    }));
    assert!(send(monday + Duration::hours(1)).await);
    assert!(!send(monday + Duration::hours(2)).await);
    let mails = sent();
    assert_eq!(mails.len(), 2);
    assert!(mails[1].text.contains("30 October, Friday: “Boyama”"));
    assert!(mails[1].text.contains("To film by 27 October"));
    assert!(mails[1].auto_submitted);

    // Turned off: the next week brings none.
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    let mut s = r.studio_posts().posting_settings().await.unwrap();
    s.policy.weekly_report = false;
    r.studio_posts().save_posting_settings(s).await.unwrap();
    r.commit().await.unwrap();
    assert!(!send(monday + Duration::days(7)).await);
    assert_eq!(sent().len(), 2);
}

/// Whoever films is told 7 and 2 days before, once each, with everything one visit can cover; an
/// agent names nobody the workspace does not know.
#[tokio::test]
async fn who_films_is_reminded_a_week_and_two_days_before() {
    use jt_app::{
        ports::connectors::{AccountMailbox, SendReceipt},
        usecases::studio::{library, shoot_reminders::remind},
    };
    use jt_connector::{MailTls, Provider};
    use jt_testkit::fakes::{ConnectorCall, FakeAppConfig, ScriptedConnector, ScriptedRegistry};

    let mut w = content_world().await;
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
    let sent = || {
        mail.calls()
            .into_iter()
            .filter_map(|c| match c {
                ConnectorCall::SendMail { message, .. } => Some(message),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    // Filmed by the 6th and the 12th of November at the latest.
    for (title, day) in [("Boyama", "2026-11-09"), ("Kalıp", "2026-11-15")] {
        planned(
            &w,
            json!({"title": title, "day": day, "shoot": format!("{title} videosu")}),
        )
        .await;
    }
    let plan = |v: serde_json::Value| serde_json::from_value::<library::ShootPlanInput>(v).unwrap();
    let stranger = json!({"person": {"name": "Usta", "email": "usta@example.com"}});
    let e = library::shoot_plan(&w.d, &agent_at(&w, w.ctx.now), plan(stranger.clone()))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "email_needs_person");
    // One day for both: the later one is brought forward, and none can go past its last day.
    let mut one_day = stranger;
    one_day["day"] = json!("2026-11-05");
    one_day["from_now_on"] = json!(true);
    let rows = library::shoot_plan(&w.d, &w.ctx, plan(one_day))
        .await
        .unwrap();
    assert_eq!(rows.len(), 2);
    for row in &rows {
        assert_eq!(row.by, Some(time::macros::date!(2026 - 11 - 05)));
        assert_eq!(row.person.as_ref().unwrap().name, "Usta");
    }
    let e = library::shoot_plan(
        &w.d,
        &w.ctx,
        plan(json!({"request_ids": [rows[0].request.id, rows[1].request.id], "day": "2026-11-20"})),
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["reason"], "day_too_late");

    let ok = || {
        mail.push_mail(Ok(SendReceipt {
            provider_id: "smtp".into(),
            cost_minor: None,
        }));
    };
    let send = async |at| remind(&w.d, w.f.ws, at).await.unwrap();
    // Eight days before: nothing yet. Then the week before, in the day's hours, once.
    assert_eq!(send(time::macros::datetime!(2026-10-28 08:00 UTC)).await, 0);
    let week = time::macros::datetime!(2026-10-29 08:00 UTC);
    assert_eq!(send(week - Duration::hours(4)).await, 0);
    ok();
    assert_eq!(send(week).await, 1);
    assert_eq!(send(week + Duration::hours(1)).await, 0);
    assert_eq!(send(week + Duration::days(3)).await, 0);
    let mails = sent();
    assert_eq!(mails.len(), 1);
    assert!(mails[0].text.contains("Hello Usta"));
    assert!(mails[0].text.contains("Boyama videosu") && mails[0].text.contains("Kalıp videosu"));
    ok();
    assert_eq!(send(week + Duration::days(5)).await, 1);
    assert_eq!(send(week + Duration::days(6)).await, 0);
    assert_eq!(sent().len(), 2);
}
