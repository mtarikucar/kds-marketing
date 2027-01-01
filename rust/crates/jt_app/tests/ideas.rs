//! The ideas module's own records (review 2026-12-19, "iş izi"): an idea is written before
//! anything is made, the same idea is not written twice, parking and rejecting say why, a
//! production opens from an idea, and a production opened another way writes its own idea.
#[path = "support/studio_acceptance.rs"]
mod acceptance;
use acceptance::{publishing_world, world::World};
use jt_app::{
    error::ErrorCode,
    ports::UnitOfWork,
    usecases::{content::projects, ideas},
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
        input(json!({"request_key":"hand","title":"New Year","brief":"Yılbaşı hediyesi figür"})),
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
    assert_eq!(idea.title, "New Year");
    assert_eq!(idea.angle, "Yılbaşı hediyesi figür");
    // A replay of the same request opens nothing and writes no second idea.
    drop(r);
    projects::project_create(
        &w.d,
        &w.ctx,
        input(json!({"request_key":"hand","title":"New Year","brief":"Yılbaşı hediyesi figür"})),
    )
    .await
    .unwrap();
    let all = ideas::list(&w.d, &w.ctx, input(json!({}))).await.unwrap();
    assert_eq!(all.ideas.len(), 1);
}

#[tokio::test]
async fn a_hook_is_scored_kept_in_the_library_and_held_by_the_workspaces_rule() {
    let (w, _) = publishing_world().await;
    let a = propose(
        &w,
        json!({"title":"Kurumsal hediye","format":"reel",
               "hook":"Patronunuza ne alacaksınız?","hook_pattern":"Soru"}),
    )
    .await
    .unwrap();
    assert_eq!(
        a.idea.hook.as_ref().unwrap().pattern.as_deref(),
        Some("soru")
    );
    let b = propose(&w, json!({"title":"Atölyeden bir gün"}))
        .await
        .unwrap();
    // No rule yet: the library reads the hooks, and nothing is held.
    let lib = ideas::hooks(&w.d, &w.ctx, input(json!({}))).await.unwrap();
    assert_eq!(lib.min_score, None);
    assert_eq!(lib.hooks.len(), 1);
    assert_eq!(lib.patterns["soru"].hooks, 1);
    assert_eq!(lib.patterns["soru"].scored, 0);
    // The rule: 70 before production.
    let e = ideas::hook_rule_set(&w.d, &w.ctx, input(json!({"min_score":101})))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    ideas::hook_rule_set(&w.d, &w.ctx, input(json!({"min_score":70})))
        .await
        .unwrap();
    for id in [a.idea.id, b.idea.id] {
        let e = ideas::start(&w.d, &w.ctx, input(json!({"idea_id":id})))
            .await
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::Conflict);
        assert_eq!(e.details["reason"], "hook_score_missing");
        assert_eq!(e.details["min_score"], 70);
    }
    // Whoever reads the ideas knows it before they start one.
    let blocked = |out: &ideas::IdeasOut, id| {
        let idea = out.ideas.iter().find(|i| i.idea.id == id).unwrap();
        idea.start_blocked
    };
    let read = ideas::list(&w.d, &w.ctx, input(json!({}))).await.unwrap();
    assert_eq!(blocked(&read, a.idea.id), Some("hook_score_missing"));
    // A low score holds it too; nothing was opened meanwhile.
    let scored = ideas::hook_score(
        &w.d,
        &w.ctx,
        input(json!({"idea_id":a.idea.id,"total":55,"criteria":{"Merak":60,"Netlik":50}})),
    )
    .await
    .unwrap();
    assert_eq!(scored.idea.hook_score(), Some(55));
    assert_eq!(scored.start_blocked, Some("hook_score_below_minimum"));
    let e = ideas::start(&w.d, &w.ctx, input(json!({"idea_id":a.idea.id})))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "hook_score_below_minimum");
    assert_eq!(e.details["score"], 55);
    assert_eq!(
        ideas::get(&w.d, &w.ctx, a.idea.id.0)
            .await
            .unwrap()
            .idea
            .status,
        IdeaStatus::New
    );
    // Rewritten and scored again, it starts.
    let e = ideas::hook_score(
        &w.d,
        &w.ctx,
        input(json!({"idea_id":a.idea.id,"note":"neden"})),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    ideas::hook_score(
        &w.d,
        &w.ctx,
        input(json!({"idea_id":a.idea.id,"hook":"Bu hediyeyi kimse unutmaz","total":82})),
    )
    .await
    .unwrap();
    let lib = ideas::hooks(&w.d, &w.ctx, input(json!({}))).await.unwrap();
    assert_eq!(lib.min_score, Some(70));
    assert_eq!(lib.patterns["-"].average_score, Some(82));
    let started = ideas::start(&w.d, &w.ctx, input(json!({"idea_id":a.idea.id})))
        .await
        .unwrap();
    assert_eq!(started.idea.status, IdeaStatus::InProduction);
    // The rule taken off, the other idea starts with no hook at all; a production opened by
    // hand, which writes its own idea, was never held.
    ideas::hook_rule_set(&w.d, &w.ctx, input(json!({"min_score":null})))
        .await
        .unwrap();
    ideas::start(&w.d, &w.ctx, input(json!({"idea_id":b.idea.id})))
        .await
        .unwrap();
}

#[tokio::test]
async fn the_ideas_are_read_a_page_at_a_time() {
    let (w, _) = publishing_world().await;
    for title in [
        "Kupa boyama",
        "Düğün figürü",
        "Evcil hayvan",
        "Kurumsal hediye",
    ] {
        propose(&w, json!({"title": title})).await.unwrap();
    }
    let page = async |q: Value| ideas::list(&w.d, &w.ctx, input(q)).await;
    let ids = |out: &ideas::IdeasOut| out.ideas.iter().map(|i| i.idea.id).collect::<Vec<_>>();
    let whole = page(json!({"status": ["new"]})).await.unwrap();
    assert_eq!((whole.total, whole.next_after), (4, None));
    let first = page(json!({"status": ["new"], "limit": 2})).await.unwrap();
    assert_eq!((first.total, ids(&first).len()), (4, 2));
    // The page's last idea is decided on in between: the next page still follows it.
    let last = first.next_after.unwrap();
    let decided = json!({"idea_id": last, "status": "accepted"});
    ideas::decide(&w.d, &w.ctx, input(decided)).await.unwrap();
    let rest = page(json!({"status": ["new"], "limit": 2, "after": last}))
        .await
        .unwrap();
    assert_eq!((rest.total, rest.next_after), (3, None));
    assert_eq!([ids(&first), ids(&rest)].concat(), ids(&whole));
    let e = page(json!({"after": uuid::Uuid::nil()})).await.unwrap_err();
    assert_eq!(e.details["field"], "after");
}
