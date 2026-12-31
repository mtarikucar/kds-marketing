//! The pieces passing through the map (`jt_app::usecases::flow_pieces`, spec #698): each one's
//! way is read from what its records were made from, whoever the modules are.
use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::error::{AppError, ErrorCode};
use jt_app::ports::flow::ReceiptOutcome;
use jt_app::usecases::flow::{self, AckInput, EmitInput};
use jt_app::usecases::flow_pieces::{self, Piece, PiecesInput};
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

/// A workspace whose own modules hand a trend on: dig, wash, sort.
async fn world() -> World {
    let uow = InMemoryUow::new();
    let d = Deps {
        tokens: Arc::new(FixedTokenGen::new(["aaaa", "a1"])),
        ..deps(Arc::new(uow.clone()))
    };
    let r = auth::register(
        &d,
        RegisterInput {
            email: "a@example.test".into(),
            password: "correct horse battery".into(),
            display_name: "Owner".into(),
            workspace_name: "Alpha".into(),
        },
    )
    .await
    .unwrap();
    let p = auth::resolve_session(&d, "a1").await.unwrap();
    let owner = auth::ctx_for(&p, r.me.current_workspace.unwrap(), FIXED_NOW).unwrap();
    jt_testkit::flows::activate_workspace(&deps(Arc::new(uow)), owner.workspace_id).await;
    let w = World { deps: d, owner };
    w.own("dig", &[], &["trend"]).await;
    w.own("wash", &["trend"], &["brief"]).await;
    w.own("sort", &["brief"], &[]).await;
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

    /// `module` puts `title` down `minutes` after the start, made from `inputs`.
    async fn put(
        &self,
        module: &str,
        kind: &str,
        title: &str,
        inputs: Vec<Uuid>,
        minutes: i64,
    ) -> Uuid {
        let input = EmitInput {
            module_id: module.into(),
            kind: kind.into(),
            title: title.into(),
            summary: String::new(),
            link: None,
            data: Some(match kind {
                "trend" => json!({"topic": title}),
                _ => json!({"day": "2026-12-18", "points": []}),
            }),
            inputs,
            request_key: title.into(),
        };
        let ctx = Ctx {
            now: FIXED_NOW + Duration::minutes(minutes),
            ..self.owner.clone()
        };
        flow::emit(&self.deps, &ctx, input).await.unwrap().record.id
    }

    async fn used(&self, module: &str, record: Uuid) {
        let input = AckInput {
            module_id: module.into(),
            topic: None,
            record_ids: vec![record],
            outcome: ReceiptOutcome::Used,
            note: String::new(),
        };
        flow::ack(&self.deps, &self.owner, input).await.unwrap();
    }

    async fn read(&self, input: PiecesInput) -> Result<Vec<Piece>, AppError> {
        flow_pieces::pieces(&self.deps, &self.owner, input)
            .await
            .map(|o| o.pieces)
    }
}

fn way(p: &Piece) -> Vec<(&str, &str)> {
    p.steps
        .iter()
        .map(|s| (s.module_id.as_str(), s.title.as_str()))
        .collect()
}

fn next(p: &Piece) -> Vec<(&str, bool)> {
    p.next
        .iter()
        .map(|n| (n.module_id.as_str(), n.waits))
        .collect()
}

#[tokio::test]
async fn a_piece_is_followed_from_where_it_began_to_who_it_waits_for() {
    let w = world().await;
    let found = w.put("dig", "trend", "Found", vec![], 0).await;
    let pieces = w.read(PiecesInput::default()).await.unwrap();
    assert_eq!(pieces.len(), 1);
    assert_eq!(pieces[0].module_id, "dig");
    assert_eq!(next(&pieces[0]), [("wash", true)]);

    // Taken: it is where it was taken, and waits for nobody.
    w.used("wash", found).await;
    let pieces = w.read(PiecesInput::default()).await.unwrap();
    assert_eq!(pieces[0].module_id, "wash");
    assert_eq!(pieces[0].used_by, ["wash"]);
    assert_eq!(next(&pieces[0]), []);
    for (module, there) in [("wash", 1), ("dig", 0)] {
        let input = PiecesInput {
            module_ids: vec![module.into()],
            ..Default::default()
        };
        let n = w.read(input).await.unwrap().len();
        assert_eq!(n, there, "asked by where it is, not where it came from");
    }

    // What is made from it is the same piece, further on.
    let washed = w.put("wash", "brief", "Washed", vec![found], 5).await;
    let pieces = w.read(PiecesInput::default()).await.unwrap();
    assert_eq!(pieces.len(), 1, "one piece, not one for each record");
    assert_eq!(pieces[0].id, washed);
    assert_eq!(way(&pieces[0]), [("dig", "Found"), ("wash", "Washed")]);
    assert_eq!(next(&pieces[0]), [("sort", true)]);
}

#[tokio::test]
async fn pieces_are_asked_for_by_module_and_by_any_record_on_their_way() {
    let w = world().await;
    let first = w.put("dig", "trend", "First", vec![], 0).await;
    let washed = w.put("wash", "brief", "First washed", vec![first], 1).await;
    let second = w.put("dig", "trend", "Second", vec![], 2).await;
    let ids = |v: Vec<Piece>| v.iter().map(|p| p.id).collect::<Vec<_>>();
    assert_eq!(
        ids(w.read(PiecesInput::default()).await.unwrap()),
        [second, washed],
        "the newest first"
    );
    let in_wash = PiecesInput {
        module_ids: vec!["wash".into()],
        ..Default::default()
    };
    assert_eq!(ids(w.read(in_wash).await.unwrap()), [washed]);
    let of_first = PiecesInput {
        record_id: Some(first),
        ..Default::default()
    };
    assert_eq!(ids(w.read(of_first).await.unwrap()), [washed]);
    let one = PiecesInput {
        limit: Some(1),
        ..Default::default()
    };
    assert_eq!(ids(w.read(one).await.unwrap()), [second]);
}

#[tokio::test]
async fn what_nobody_can_answer_is_refused() {
    let w = world().await;
    for limit in [0, flow_pieces::MAX_PIECES + 1] {
        let input = PiecesInput {
            limit: Some(limit),
            ..Default::default()
        };
        assert_eq!(w.read(input).await.unwrap_err().code, ErrorCode::Validation);
    }
    let nowhere = PiecesInput {
        module_ids: vec!["nowhere".into()],
        ..Default::default()
    };
    assert_eq!(w.read(nowhere).await.unwrap_err().code, ErrorCode::NotFound);
    let nothing = PiecesInput {
        record_id: Some(Uuid::now_v7()),
        ..Default::default()
    };
    assert_eq!(w.read(nothing).await.unwrap_err().code, ErrorCode::NotFound);
}
