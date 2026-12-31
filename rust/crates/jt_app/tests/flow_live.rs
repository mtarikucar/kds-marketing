//! The flow as it runs (`jt_app::usecases::flow_live`, spec #724): topics with who stands on
//! them, what just happened, who is at work.
use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::error::ErrorCode;
use jt_app::ports::flow::ReceiptOutcome;
use jt_app::usecases::flow::{self, AckInput, EmitInput};
use jt_app::usecases::flow_live::{self, Happened, Listener, LiveInput, LiveOut, Writer};
use jt_app::usecases::modules::{self, Blueprint, InstallInput};
use jt_app::usecases::{
    Deps,
    auth::{self, RegisterInput},
};
use jt_testkit::fakes::{FIXED_NOW, FixedTokenGen, InMemoryUow, deps};
use serde_json::json;
use time::Duration;
use uuid::Uuid;

struct World {
    deps: Deps,
    owner: Ctx,
}

/// A workspace where dig writes trends and wash and sort both listen to them.
async fn world() -> World {
    let uow = InMemoryUow::new();
    let d = Deps {
        tokens: Arc::new(FixedTokenGen::new(["aaaa", "a1"])),
        ..deps(Arc::new(uow.clone()))
    };
    let input = RegisterInput {
        email: "a@example.test".into(),
        password: "correct horse battery".into(),
        display_name: "Owner".into(),
        workspace_name: "Alpha".into(),
    };
    let r = auth::register(&d, input).await.unwrap();
    let p = auth::resolve_session(&d, "a1").await.unwrap();
    let owner = auth::ctx_for(&p, r.me.current_workspace.unwrap(), FIXED_NOW).unwrap();
    jt_testkit::flows::activate_workspace(&deps(Arc::new(uow)), owner.workspace_id).await;
    let w = World { deps: d, owner };
    w.own("dig", &[], &["trend"]).await;
    w.own("wash", &["trend"], &["brief"]).await;
    w.own("sort", &["trend"], &[]).await;
    w
}

impl World {
    async fn own(&self, id: &str, consumes: &[&str], produces: &[&str]) {
        let words = |v: &[&str]| v.iter().map(|k| (*k).to_owned()).collect();
        let blueprint = Blueprint {
            id: id.into(),
            name: format!("Module {id}"),
            description: String::new(),
            version: "1".into(),
            requirements: vec![],
            workflow: vec!["Work".into()],
            builtin: false,
            consumes: words(consumes),
            produces: words(produces),
            formats: vec![],
            answers: Default::default(),
        };
        let input = InstallInput {
            blueprint: Some(blueprint),
        };
        modules::install(&self.deps, &self.owner, id, input)
            .await
            .unwrap();
    }

    fn ago(&self, ago: Duration) -> Ctx {
        Ctx {
            now: FIXED_NOW - ago,
            ..self.owner.clone()
        }
    }

    fn trend(module: &str, title: &str) -> EmitInput {
        EmitInput {
            module_id: module.into(),
            kind: "trend".into(),
            title: title.into(),
            summary: String::new(),
            link: None,
            data: Some(json!({"topic": title})),
            inputs: vec![],
            request_key: title.into(),
        }
    }

    /// dig wrote `title` that long ago.
    async fn wrote(&self, title: &str, ago: Duration) -> Uuid {
        let input = Self::trend("dig", title);
        let out = flow::emit(&self.deps, &self.ago(ago), input).await.unwrap();
        out.record.id
    }

    async fn marked(&self, module: &str, record: Uuid, outcome: ReceiptOutcome, ago: Duration) {
        let input = AckInput {
            module_id: module.into(),
            topic: None,
            record_ids: vec![record],
            outcome,
            note: "seen".into(),
        };
        flow::ack(&self.deps, &self.ago(ago), input).await.unwrap();
    }

    async fn live(&self, input: LiveInput) -> LiveOut {
        flow_live::live(&self.deps, &self.owner, input)
            .await
            .unwrap()
    }
}

fn told(out: &LiveOut) -> Vec<(Happened, &str, &str)> {
    let events = out.events.iter();
    events
        .map(|e| (e.happened, e.module_id.as_str(), e.title.as_str()))
        .collect()
}

fn module(id: &str) -> LiveInput {
    LiveInput {
        module_id: Some(id.into()),
        ..LiveInput::default()
    }
}

/// A topic says who writes to it, who listens and what waits for each, and how fast it runs.
#[tokio::test]
async fn a_topic_says_who_stands_on_it_and_how_it_runs() {
    let w = world().await;
    let old = w.wrote("old", Duration::days(2)).await;
    w.wrote("new", Duration::minutes(5)).await;
    w.marked("wash", old, ReceiptOutcome::Used, Duration::days(1))
        .await;
    let out = w.live(LiveInput::default()).await;
    let t = out.topics.first().unwrap();
    assert_eq!(t.topic, "trend", "the one written to last stands first");
    assert_eq!((t.last_hour, t.last_days, t.waiting), (1, 2, 3));
    assert_eq!(t.last_at, Some(FIXED_NOW - Duration::minutes(5)));
    let dig = Writer {
        module_id: "dig".into(),
        written: Some(2),
    };
    assert!(t.writers.contains(&dig), "{:?}", t.writers);
    for (id, waiting) in [("sort", 2), ("wash", 1)] {
        let l = Listener {
            module_id: id.into(),
            waiting,
        };
        assert!(t.listeners.contains(&l), "{:?}", t.listeners);
    }
}

/// Writing, giving, taking and leaving aside all show, the newest first; a filter keeps to one
/// topic, or to what one module wrote and took and what became of what it wrote.
#[tokio::test]
async fn what_happened_stands_the_newest_first() {
    use Happened::{Given, Skipped, Used, Written};
    let w = world().await;
    let one = w.wrote("one", Duration::minutes(50)).await;
    w.marked("wash", one, ReceiptOutcome::Used, Duration::minutes(40))
        .await;
    w.marked("sort", one, ReceiptOutcome::Skipped, Duration::minutes(30))
        .await;
    let at = w.ago(Duration::minutes(20));
    let two = flow::give(&w.deps, &at, World::trend("sort", "two"))
        .await
        .unwrap();
    w.marked(
        "sort",
        two.record.id,
        ReceiptOutcome::Used,
        Duration::minutes(10),
    )
    .await;
    let out = w.live(LiveInput::default()).await;
    let all = [
        (Used, "sort", "two"),
        (Given, "sort", "two"),
        (Skipped, "sort", "one"),
        (Used, "wash", "one"),
        (Written, "dig", "one"),
    ];
    assert_eq!(told(&out), all);
    assert_eq!(out.events[0].from, None, "it was given, nobody wrote it");
    assert_eq!(out.events[3].from.as_deref(), Some("dig"));
    assert_eq!(out.events[3].note, "seen");
    let sort = w.live(module("sort")).await;
    let heard = [all[0], all[1], all[2], all[4]];
    assert_eq!(told(&sort), heard, "what it hears is its business too");
    assert_eq!(told(&w.live(module("dig")).await), all[2..]);
    let brief = LiveInput {
        topic: Some("brief".into()),
        ..LiveInput::default()
    };
    let out = w.live(brief).await;
    assert!(out.events.is_empty());
    assert_eq!(out.topics.len(), 1);
    let two = LiveInput {
        limit: Some(2),
        ..LiveInput::default()
    };
    assert_eq!(told(&w.live(two).await), all[..2]);
}

#[tokio::test]
async fn a_name_that_is_not_there_and_a_wrong_limit_are_refused() {
    let w = world().await;
    let inputs = [
        LiveInput {
            topic: Some("nothing_such".into()),
            ..LiveInput::default()
        },
        LiveInput {
            limit: Some(0),
            ..LiveInput::default()
        },
        LiveInput {
            limit: Some(flow_live::MAX_EVENTS + 1),
            ..LiveInput::default()
        },
    ];
    for input in inputs {
        let e = flow_live::live(&w.deps, &w.owner, input).await.unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation);
    }
    let e = flow_live::live(&w.deps, &w.owner, module("nobody")).await;
    assert_eq!(e.unwrap_err().code, ErrorCode::NotFound);
}
