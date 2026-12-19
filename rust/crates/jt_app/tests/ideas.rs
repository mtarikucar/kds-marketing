//! The ideas module's own records (review 2026-12-19, "iş izi"): an idea is written before
//! anything is made, the same idea is not written twice, parking and rejecting say why, a
//! production opens from an idea, and a production opened another way writes its own idea.
#[path = "support/studio_acceptance.rs"]
mod acceptance;
use acceptance::{publishing_world, world::World};
use jt_app::{
    error::ErrorCode,
    ports::UnitOfWork,
    usecases::{ideas, studio::projects},
};
use jt_studio::IdeaStatus;
use serde_json::{Value, json};

fn input<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}

async fn propose(w: &World, v: Value) -> Result<ideas::IdeaOut, jt_app::error::AppError> {
    ideas::propose(&w.d, &w.ctx, input(v)).await
}

#[tokio::test]
async fn an_idea_is_written_once_decided_with_a_reason_and_started_into_a_production() {
    let (w, _) = publishing_world().await;
    let a = propose(
        &w,
        json!({"title":"Önce-sonra: fotoğraftan figüre","angle":"Müşteri fotoğrafı ile bitmiş \
               figür yan yana","format":"carousel","goal_metric":"dm"}),
    )
    .await
    .unwrap();
    assert_eq!(a.idea.status, IdeaStatus::New);
    assert_eq!(a.trace.stage, "idea");
    // The same idea, written differently, is refused and named.
    let e = propose(&w, json!({"title":"önce sonra — fotoğraftan FİGÜRE"}))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
    assert_eq!(e.details["reason"], "idea_repeats");
    assert_eq!(e.details["idea_id"], json!(a.idea.id));
    // Parking says why; a refused move changes nothing.
    let e = ideas::decide(
        &w.d,
        &w.ctx,
        input(json!({"idea_id":a.idea.id,"status":"parked"})),
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["reason"], "reason_required");
    let accepted = ideas::decide(
        &w.d,
        &w.ctx,
        input(json!({"idea_id":a.idea.id,"status":"accepted"})),
    )
    .await
    .unwrap();
    assert_eq!(accepted.idea.status, IdeaStatus::Accepted);
    // Started: a production opens from it, and the trace follows it.
    let started = ideas::start(&w.d, &w.ctx, input(json!({"idea_id":a.idea.id})))
        .await
        .unwrap();
    assert_eq!(started.idea.status, IdeaStatus::InProduction);
    let area = started.trace.area.as_ref().expect("its production");
    assert_eq!(started.trace.stage, "production");
    assert_eq!(Some(area.id), started.idea.area_id);
    let p = w
        .uow
        .tenant(w.ctx.workspace_id)
        .await
        .unwrap()
        .studio_projects()
        .get_project(area.id)
        .await
        .unwrap()
        .unwrap();
    assert!(
        p.brief
            .starts_with("Önce-sonra: fotoğraftan figüre: Müşteri")
    );
    assert_eq!(p.hints.formats, vec![jt_studio::PostFormat::Carousel]);
    // Once in production it is neither started again nor rejected.
    let e = ideas::start(&w.d, &w.ctx, input(json!({"idea_id":a.idea.id})))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "status_change_not_allowed");
    let listed = ideas::list(&w.d, &w.ctx, input(json!({"status":["in_production"]})))
        .await
        .unwrap();
    assert_eq!(listed.ideas.len(), 1);
    assert_eq!(listed.counts["in_production"], 1);
    // It flows on as an idea record, once per status.
    let s = w.uow.snapshot();
    let records: Vec<_> = s
        .flow
        .records
        .iter()
        .map(|(_, r)| r)
        .filter(|r| r.producer == "ideas" && r.data.get("idea_id").is_some())
        .collect();
    assert_eq!(records.len(), 3, "new, accepted, in production");
}

#[tokio::test]
async fn a_production_opened_by_hand_writes_its_own_idea() {
    let (w, _) = publishing_world().await;
    let p = projects::project_create(
        &w.d,
        &w.ctx,
        input(json!({"request_key":"hand","title":"Yılbaşı","brief":"Yılbaşı hediyesi figür"})),
    )
    .await
    .unwrap();
    let mut r = w.uow.tenant(w.ctx.workspace_id).await.unwrap();
    let idea = r
        .ideas()
        .idea_of_area(p.id)
        .await
        .unwrap()
        .expect("its idea");
    assert_eq!(idea.status, IdeaStatus::InProduction);
    assert_eq!(idea.title, "Yılbaşı");
    assert_eq!(idea.angle, "Yılbaşı hediyesi figür");
    // A replay of the same request opens nothing and writes no second idea.
    drop(r);
    projects::project_create(
        &w.d,
        &w.ctx,
        input(json!({"request_key":"hand","title":"Yılbaşı","brief":"Yılbaşı hediyesi figür"})),
    )
    .await
    .unwrap();
    let all = ideas::list(&w.d, &w.ctx, input(json!({}))).await.unwrap();
    assert_eq!(all.ideas.len(), 1);
}
