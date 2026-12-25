//! The past-results module (`jt_app::usecases::results`): sources side by side by what they
//! brought, read from what the module's connections bring, and no winner on a small sample.
mod support;
use jt_app::{
    error::ErrorCode,
    ports::{UnitOfWork, results::GoalRow},
    usecases::{
        flow::{self, EmitInput, RecordOut},
        modules::{self, Blueprint, InstallInput},
        results,
    },
};
use jt_ledger::Actor;
use serde_json::{Value, json};
use support::*;
use time::OffsetDateTime;
use uuid::Uuid;

fn input<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}

fn reason(e: &jt_app::error::AppError) -> &str {
    e.details["reason"].as_str().unwrap_or_default()
}

fn record(kind: &str, title: &str, data: Value) -> RecordOut {
    RecordOut {
        id: Uuid::now_v7(),
        kind: kind.into(),
        producer: "tracker".into(),
        title: title.into(),
        summary: String::new(),
        link: None,
        data,
        inputs: vec![],
        created_by: Actor::System {
            component: "test".into(),
        },
        created_at: OffsetDateTime::UNIX_EPOCH,
        receipt: None,
    }
}

fn ad_day(ad: &str, spent: i64, results: i64) -> RecordOut {
    record(
        flow::kind::RESULT,
        &format!("Reklam sonucu: Kampanya · reklam {ad} · 2026-12-18"),
        json!({"scope":"ad","ad_id":ad,"metrics":{"spent_minor":spent,"results":results,"currency":"TRY"}}),
    )
}

fn sale(ad: Option<&str>, amount: i64) -> RecordOut {
    let touch = ad.map_or(
        Value::Null,
        |a| json!({"channel":"whatsapp","ad_id":a,"headline":"Figür"}),
    );
    record(
        flow::kind::SALE,
        "Figür",
        json!({"amount_minor":amount,"currency":"TRY","first_touch":touch}),
    )
}

fn goal(goal: &str, min: u32) -> GoalRow {
    GoalRow {
        goal: goal.into(),
        min_sample: min,
        window_days: 30,
        updated_at: OffsetDateTime::UNIX_EPOCH,
    }
}

#[test]
fn sales_are_put_beside_the_ad_that_brought_them() {
    let records = vec![
        ad_day("A", 10_000, 8),
        ad_day("A", 10_000, 7),
        ad_day("B", 5_000, 3),
        sale(Some("A"), 300_000),
        sale(Some("A"), 275_000),
        sale(Some("B"), 400_000),
        sale(None, 100_000),
        // A campaign's whole total repeats its days: not counted again.
        record(
            flow::kind::RESULT,
            "Reklam sonucu: Kampanya · toplam",
            json!({"scope":"campaign","ad_id":"A","metrics":{"spent_minor":20_000}}),
        ),
    ];
    let (rows, totals) = results::tally(&records, &goal("revenue", 2));
    let a = rows.iter().find(|r| r.source == "ad:A").unwrap();
    assert_eq!(a.spent_minor, Some(20_000));
    assert_eq!(a.results, Some(15));
    assert_eq!(a.sales, 2);
    assert_eq!(a.revenue_minor, 575_000);
    assert_eq!(a.label, "Reklam sonucu: Kampanya · reklam A");
    assert!(a.enough);
    let b = rows.iter().find(|r| r.source == "ad:B").unwrap();
    assert!(!b.enough, "one sale is below a sample of two");
    assert_eq!(totals.spent_minor, 25_000);
    assert_eq!(totals.sales, 4);
    assert_eq!(totals.untraced_sales, 1);
    assert_eq!(rows[0].source, "ad:A", "the most valuable first");
}

#[test]
fn a_post_counts_once_by_its_last_measurement() {
    let measured = |post: &str, window: &str, reach: i64, comments: i64| {
        record(
            flow::kind::RESULT,
            "Sonuç: instagram",
            json!({"publication_id": post, "window": window,
                "metrics": {"reach": reach, "impressions": reach, "engagements": reach / 10,
                    "comments": comments}}),
        )
    };
    // Newest first, as the records are read; a post's counts are whole each time.
    let records = vec![
        measured("a", "days7", 148, 2),
        measured("b", "hours24", 200, 0),
        measured("a", "hours72", 140, 1),
        measured("a", "hours24", 132, 1),
    ];
    let (rows, _) = results::tally(&records, &goal("sales", 3));
    let read: Vec<_> = rows
        .iter()
        .map(|r| {
            (
                r.source.as_str(),
                r.reach,
                r.impressions,
                r.engagements,
                r.comments,
            )
        })
        .collect();
    assert_eq!(
        read,
        [
            ("post:b", Some(200), Some(200), Some(20), Some(0)),
            ("post:a", Some(148), Some(148), Some(14), Some(2)),
        ],
        "none is summed over its windows, and the most seen stands first"
    );
}

#[test]
fn a_leader_is_named_only_among_sources_with_enough_results() {
    let mut records = vec![ad_day("A", 10_000, 30), ad_day("B", 10_000, 5)];
    let (rows, _) = results::tally(&records, &goal("conversations", 20));
    assert_eq!(results::leader(&rows), (None, Some("small_sample".into())));
    records.push(ad_day("B", 10_000, 20));
    let (rows, _) = results::tally(&records, &goal("conversations", 20));
    // A: 30 for 100.00; B: 25 for 200.00.
    assert_eq!(results::leader(&rows).0.as_deref(), Some("ad:A"));
    let (rows, _) = results::tally(&[ad_day("A", 10_000, 30)], &goal("conversations", 20));
    assert_eq!(
        results::leader(&rows),
        (None, Some("nothing_to_compare".into()))
    );
}

fn tracker() -> Blueprint {
    Blueprint {
        id: "tracker".into(),
        name: "Satış izleyici".into(),
        description: String::new(),
        version: "1".into(),
        requirements: vec![],
        workflow: vec!["Ölç".into()],
        builtin: false,
        consumes: vec![],
        produces: vec!["result".into(), "sale".into()],
        formats: vec![],
    }
}

async fn emit(w: &World, kind: &str, key: &str, data: Value) {
    flow::emit(
        &w.deps,
        &w.owner_ctx,
        EmitInput {
            module_id: "tracker".into(),
            kind: kind.into(),
            title: "Reklam sonucu: Kampanya · reklam 1 · gün".into(),
            summary: String::new(),
            link: None,
            data: Some(data),
            inputs: vec![],
            request_key: key.into(),
        },
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn any_connected_module_feeds_the_comparison_and_insights_wait_for_a_sample() {
    let w = world().await;
    for id in ["results"] {
        let _ = modules::install(&w.deps, &w.owner_ctx, id, InstallInput { blueprint: None }).await;
    }
    modules::install(
        &w.deps,
        &w.owner_ctx,
        "tracker",
        InstallInput {
            blueprint: Some(tracker()),
        },
    )
    .await
    .unwrap();
    let g = results::goal_get(&w.deps, &w.owner_ctx).await.unwrap();
    assert!(!g.set);
    assert_eq!(g.goal, "sales");
    let g = results::goal_set(
        &w.deps,
        &w.owner_ctx,
        input(json!({"goal":"sales","min_sample":3})),
    )
    .await
    .unwrap();
    assert!(g.set);
    assert_eq!(g.min_sample, 3);
    assert_eq!(
        results::goal_set(&w.deps, &w.owner_ctx, input(json!({"goal":"likes"})))
            .await
            .unwrap_err()
            .code,
        ErrorCode::Validation
    );

    emit(
        &w,
        "result",
        "a-1",
        json!({"scope":"ad","ad_id":"A","metrics":{"spent_minor":10_000,"results":9,"currency":"TRY"}}),
    )
    .await;
    for i in 0..2 {
        emit(
            &w,
            "sale",
            &format!("s-{i}"),
            json!({"amount_minor":300_000,"currency":"TRY","first_touch":{"channel":"whatsapp","ad_id":"A"}}),
        )
        .await;
    }
    let c = results::compare(&w.deps, &w.owner_ctx, input(json!({})))
        .await
        .unwrap();
    assert_eq!(c.records, 3);
    let a = c.sources.iter().find(|r| r.source == "ad:A").unwrap();
    assert_eq!((a.sales, a.revenue_minor, a.enough), (2, 600_000, false));
    assert_eq!(a.measured_by, ["tracker"]);

    let write = |key: &str| results::InsightInput {
        statement: "Reklam A konuşmaları satışa çeviriyor".into(),
        sources: vec!["ad:A".into()],
        window_days: None,
        request_key: key.into(),
    };
    let e = results::insight_write(&w.deps, &w.owner_ctx, write("i-1"))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "small_sample");
    let e = results::insight_write(
        &w.deps,
        &w.owner_ctx,
        results::InsightInput {
            sources: vec!["ad:Z".into()],
            ..write("i-2")
        },
    )
    .await
    .unwrap_err();
    assert_eq!(reason(&e), "unknown_source");

    emit(
        &w,
        "sale",
        "s-2",
        json!({"amount_minor":300_000,"currency":"TRY","first_touch":{"channel":"whatsapp","ad_id":"A"}}),
    )
    .await;
    let out = results::insight_write(&w.deps, &w.owner_ctx, write("i-3"))
        .await
        .unwrap();
    assert_eq!(out.sources[0].sales, 3);
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let learned = r.flow().produced("results", 10).await.unwrap();
    assert_eq!(learned.len(), 1);
    assert_eq!(learned[0].kind, flow::kind::LEARNING);
    assert_eq!(learned[0].data["channel"], "ads");
    drop(r);
    let p = results::pending(&w.deps, &w.owner_ctx).await.unwrap();
    assert!(p.last_insight_at.is_some());
    assert_eq!(p.waiting.get("sale"), Some(&3));
}
