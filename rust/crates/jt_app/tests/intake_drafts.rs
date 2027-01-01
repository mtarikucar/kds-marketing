//! A finished post from a workspace's own module in the calendar (ticket #681), beside the
//! studio's or in its place.
#[path = "support/studio_acceptance.rs"]
mod acceptance;
use acceptance::publishing_world;
use jt_app::ports::UnitOfWork;
use jt_app::ports::flow::ReceiptOutcome;
use jt_app::usecases::flow::{self, EmitInput, EmitOut};
use jt_app::usecases::modules::{self, Blueprint, InstallInput};
use jt_app::usecases::{social::schedule, studio::work::EmptyInput};
use serde_json::{Value, json};

#[tokio::test]
async fn an_own_modules_post_waits_in_the_calendar_by_the_same_checks() {
    let (w, _) = publishing_world().await;
    let m = jt_testkit::studio_contract::seed_material(&w.uow, w.f.ws).await;
    let blueprint = Blueprint {
        id: "atolye".into(),
        name: "Atölye".into(),
        description: String::new(),
        version: "1".into(),
        requirements: vec![],
        workflow: vec!["Üret".into()],
        builtin: false,
        consumes: vec!["idea".into()],
        produces: vec!["post_draft".into()],
        formats: vec![],
        answers: Default::default(),
    };
    let input = InstallInput {
        blueprint: Some(blueprint),
    };
    modules::install(&w.d, &w.ctx, "atolye", input)
        .await
        .unwrap();
    let emit = async |key: &str, data: Value| -> EmitOut {
        let input = EmitInput {
            module_id: "atolye".into(),
            kind: "post_draft".into(),
            title: "Atölyeden bir an".into(),
            summary: String::new(),
            link: None,
            data: Some(data),
            inputs: vec![],
            request_key: key.into(),
        };
        flow::emit(&w.d, &w.ctx, input).await.unwrap()
    };
    let good = json!({"format": "feed_post", "text": "A moment from our workshop",
        "material_ids": [m.id]});
    // The studio's own line off: what the own module makes still comes in.
    let cut = serde_json::from_value(json!({"from": "content", "to": "social",
        "connected": false}))
    .unwrap();
    flow::wire(&w.d, &w.ctx, cut).await.unwrap();
    let out = emit("1", good).await;
    assert_eq!(
        (out.receipts.len(), out.receipts[0].outcome),
        (1, ReceiptOutcome::Used),
        "{:?}",
        out.receipts
    );
    let waiting = schedule::versions_waiting(&w.d, &w.ctx, EmptyInput {})
        .await
        .unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].versions[0].material_ids, [m.id]);
    // It makes posts from ideas: its own post is not told to it as a new one.
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    assert!(r.flow().produced("ideas", 10).await.unwrap().is_empty());
    drop(r);

    // What the studio's delivery is refused for, this is refused for, with the reason.
    let unbacked = json!({"format": "feed_post", "text": "Bugün %50 indirim",
        "material_ids": [m.id]});
    let out = emit("2", unbacked).await;
    assert_eq!(out.receipts[0].outcome, ReceiptOutcome::Skipped);
    assert!(!out.receipts[0].note.is_empty());
    let nowhere = json!({"format": "feed_post", "text": "Bir an",
        "material_ids": [uuid::Uuid::from_u128(5)]});
    let out = emit("3", nowhere).await;
    assert_eq!(out.receipts[0].outcome, ReceiptOutcome::Skipped);
    let waiting = schedule::versions_waiting(&w.d, &w.ctx, EmptyInput {})
        .await
        .unwrap();
    assert_eq!(waiting.len(), 1);
}
