//! The automatic inspection between a module's maker and the showcase's reviewer
//! (`jt_app::usecases::showcase_gate`), for modules made of steps. Those with code of their own
//! are in `bin/jeeta/tests/showcase_code.rs`.

#[path = "support/market.rs"]
mod market;
mod support;

use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::ports::UnitOfWork;
use jt_app::ports::showcase::{Inspection, Pricing, Verdict, VersionState};
use jt_app::usecases::modules::{self, Blueprint, InstallInput};
use jt_app::usecases::quality::{Answer, State};
use jt_app::usecases::showcase::{self, CheckInput, CheckOut, OfferInput, ReviewInput};
use jt_app::usecases::showcase_offer;
use jt_ledger::Actor;
use jt_tenancy::WorkspaceStatus;
use jt_testkit::fakes::FakeAppConfig;
use support::{World, world};

/// "Acme", which makes the module `cargo` and is also the showcase's reviewer.
async fn maker() -> World {
    let mut w = world().await;
    w.deps.apps = Arc::new(FakeAppConfig {
        showcase_reviewers: vec!["owner@acme.example".into()],
        ..FakeAppConfig::default()
    });
    let by = Actor::System {
        component: "test".into(),
    };
    let mut p = w.uow.platform().await.unwrap();
    p.workspace_set_status(w.ws, WorkspaceStatus::Active, "test", &by)
        .await
        .unwrap();
    p.commit().await.unwrap();
    install(&w, market::cargo()).await;
    w
}

async fn install(w: &World, b: Blueprint) {
    let id = b.id.clone();
    let input = InstallInput { blueprint: Some(b) };
    modules::install(&w.deps, &w.owner_ctx, &id, input)
        .await
        .unwrap();
}

fn good() -> OfferInput {
    OfferInput {
        pricing: Pricing::Free,
        ..market::priced(0)
    }
}

/// `good` as it is looked at before it is sent.
fn look(module: &str) -> CheckInput {
    let o = good();
    CheckInput {
        module_id: module.into(),
        offer_id: None,
        title: Some(o.title),
        summary: Some(o.summary),
        note: o.note,
        health_records: None,
        answers: o.answers,
        making: o.making,
    }
}

async fn check(w: &World, ctx: &Ctx, input: CheckInput) -> CheckOut {
    showcase::check(&w.deps, ctx, input).await.unwrap()
}

fn of(found: &Inspection, verdict: Verdict) -> Vec<&str> {
    let checks = found.checks.iter().filter(|c| c.verdict == verdict);
    checks.map(|c| c.id.as_str()).collect()
}

#[tokio::test]
async fn a_module_that_falls_short_is_refused_with_everything_it_lacks() {
    let w = maker().await;
    install(
        &w,
        Blueprint {
            id: "draft".into(),
            name: "Draft".into(),
            workflow: vec![
                "Look".into(),
                "Use jeeta_no_such_tool on every order".into(),
            ],
            consumes: vec![],
            ..market::cargo()
        },
    )
    .await;
    let bad = OfferInput {
        module_id: "draft".into(),
        summary: "TODO".into(),
        answers: Default::default(),
        making: None,
        ..good()
    };
    let e = showcase::offer(&w.deps, &w.owner_ctx, bad)
        .await
        .unwrap_err();
    let problems = e.details["problems"].as_array().unwrap();
    let named: Vec<_> = problems
        .iter()
        .filter_map(|p| p["details"]["check"].as_str())
        .collect();
    assert_eq!(
        named,
        [
            "reliability",
            "performance",
            "maintainability",
            "testability",
            "usability",
            "accessibility",
            "settled",
            "specified",
            "proven",
            "reviewed",
            "sources",
            "support",
            "joins_by_topic",
            "honest_listing",
            "readable_words",
            "steps_say_what_to_do",
            "what_it_may_do",
        ]
    );
    let seen = showcase::list(&w.deps, &w.owner_ctx).await.unwrap();
    assert!(seen.own.is_empty(), "nothing was sent");
}

#[tokio::test]
async fn an_agent_looks_as_often_as_it_likes_and_nothing_is_sent() {
    let w = maker().await;
    let agent = w.agent(&["workspace.read", "capabilities.manage"]).await;
    let bare = CheckInput {
        answers: Default::default(),
        making: None,
        ..look("cargo")
    };
    let seen = check(&w, &agent, bare).await;
    assert!(!seen.ready && !seen.jeetas_own);
    assert_eq!(of(&seen.inspection, Verdict::Failed).len(), 12);
    let seen = check(&w, &agent, look("cargo")).await;
    assert!(seen.ready, "{seen:#?}");
    assert!(seen.problems.is_empty());
    let own = showcase::list(&w.deps, &w.owner_ctx).await.unwrap().own;
    assert!(own.is_empty());
    let waiting = showcase::reviews(&w.deps, &w.owner_ctx).await.unwrap();
    assert!(waiting.waiting.is_empty());
}

#[tokio::test]
async fn what_passes_waits_for_the_reviewer_who_reads_what_a_machine_cannot_settle() {
    let w = maker().await;
    let mut input = good();
    input.summary = "The best way to see where every order is.".into();
    let once = Answer {
        state: State::Partly,
        why: "Tried on one phone.".into(),
    };
    input.answers.insert("accessibility".into(), once);
    let own = showcase::offer(&w.deps, &w.owner_ctx, input).await.unwrap();
    assert_eq!(own.state, VersionState::Pending);
    assert!(own.inspection.unwrap().passed);

    let seen = showcase::reviews(&w.deps, &w.owner_ctx).await.unwrap();
    let waiting = &seen.waiting[0];
    assert!(waiting.making.is_some());
    let found = waiting.inspection.as_ref().unwrap();
    assert_eq!(
        of(found, Verdict::Look),
        ["accessibility", "proven", "honest_listing"]
    );
    assert!(of(found, Verdict::Jeetas).contains(&"availability"));
    assert!(of(found, Verdict::Failed).is_empty());
}

#[tokio::test]
async fn the_reviewer_lists_nothing_that_has_not_passed_the_rules_of_today() {
    let w = maker().await;
    let own = showcase::offer(&w.deps, &w.owner_ctx, good())
        .await
        .unwrap();
    let yes = ReviewInput {
        version: 1,
        list: true,
        reason: None,
    };
    let list = || showcase::review(&w.deps, &w.owner_ctx, own.offer_id, yes.clone());
    let passed = own.inspection.unwrap();
    let old = Inspection {
        rules: 0,
        ..passed.clone()
    };
    let failed = Inspection {
        passed: false,
        ..passed
    };
    for found in [failed, old] {
        let mut p = w.uow.platform().await.unwrap();
        p.showcase_inspected(own.offer_id, 1, &found).await.unwrap();
        p.commit().await.unwrap();
        let e = list().await.unwrap_err();
        assert_eq!(e.details["reason"], "not_inspected");
    }
    // What was inspected by older rules is inspected again by itself, once.
    let now = w.owner_ctx.now;
    let again = || showcase_offer::catch_up(&w.deps, now);
    assert_eq!(again().await.unwrap(), (1, 0));
    assert_eq!(again().await.unwrap(), (0, 0));
    list().await.unwrap();
}

#[tokio::test]
async fn a_new_version_keeps_what_the_one_before_promised() {
    let w = maker().await;
    let own = showcase::offer(&w.deps, &w.owner_ctx, good())
        .await
        .unwrap();
    let yes = ReviewInput {
        version: 1,
        list: true,
        reason: None,
    };
    showcase::review(&w.deps, &w.owner_ctx, own.offer_id, yes)
        .await
        .unwrap();
    install(
        &w,
        Blueprint {
            id: "cargo-2".into(),
            workflow: vec!["Find the parcel: by the name of the customer".into()],
            ..market::cargo()
        },
    )
    .await;
    // How it was made is carried over; what is new has to be said.
    let next = OfferInput {
        module_id: "cargo-2".into(),
        offer_id: Some(own.offer_id),
        note: String::new(),
        making: None,
        ..good()
    };
    let e = showcase::offer(&w.deps, &w.owner_ctx, next.clone())
        .await
        .unwrap_err();
    assert_eq!(e.details["check"], "keeps_its_word");
    let said = OfferInput {
        note: "It also finds them by name.".into(),
        ..next
    };
    let own = showcase::offer(&w.deps, &w.owner_ctx, said).await.unwrap();
    assert_eq!(own.making, good().making);
}

/// Jeeta's own modules are held against the same criteria; the table is what is left to do.
#[tokio::test]
async fn jeetas_own_modules_go_through_it_too() {
    let w = maker().await;
    let all = modules::catalog();
    assert_eq!(all.len(), 13);
    for b in all {
        let seen = check(&w, &w.owner_ctx, look(&b.id)).await;
        assert!(seen.jeetas_own);
        let failed = of(&seen.inspection, Verdict::Failed);
        let looks = of(&seen.inspection, Verdict::Look);
        let all = seen.inspection.checks.len();
        println!("{}: {all} failed {failed:?} look {looks:?}", b.name);
        for c in seen
            .inspection
            .checks
            .iter()
            .filter(|c| c.verdict == Verdict::Failed)
        {
            println!("   {}: {:?}", c.id, c.found);
        }
        // The shape of a module holds for every one of them.
        for shape in ["stands_alone", "joins_by_topic", "topics_have_types"] {
            assert!(!failed.contains(&shape), "{}: {failed:?}", b.name);
        }
    }
}
