//! The views of the map (`jt_app::usecases::flow_views`, spec #698): found from what really
//! passes with no module named, and saved, renamed and taken away by whoever manages the map.
use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::error::{AppError, ErrorCode};
use jt_app::usecases::flow::{self, EmitInput, GraphOut};
use jt_app::usecases::flow_views::{self, ViewInput};
use jt_app::usecases::modules::{self, Blueprint, InstallInput};
use jt_app::usecases::{
    Deps,
    auth::{self, RegisterInput},
};
use jt_tenancy::Permission;
use jt_testkit::fakes::{FIXED_NOW, FixedTokenGen, InMemoryUow, deps};
use serde_json::{Value, json};

struct World {
    deps: Deps,
    owner: Ctx,
}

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
    jt_testkit::flows::activate_workspace(&deps(Arc::new(uow.clone())), owner.workspace_id).await;
    World { deps: d, owner }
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

    async fn emit(&self, module: &str, kind: &str) {
        let input = EmitInput {
            module_id: module.into(),
            kind: kind.into(),
            title: "One".into(),
            summary: String::new(),
            link: None,
            data: Some(match kind {
                "trend" => json!({"topic": "One"}),
                _ => json!({"day": "2026-12-18", "points": []}),
            }),
            inputs: vec![],
            request_key: format!("{module}-{kind}"),
        };
        flow::emit(&self.deps, &self.owner, input).await.unwrap();
    }

    async fn save(&self, v: Value) -> Result<GraphOut, AppError> {
        let input: ViewInput = serde_json::from_value(v).unwrap();
        flow_views::view_save(&self.deps, &self.owner, input).await
    }

    async fn views(&self) -> Vec<(String, Vec<String>, bool)> {
        seen(&flow::graph(&self.deps, &self.owner).await.unwrap())
    }
}

fn seen(g: &GraphOut) -> Vec<(String, Vec<String>, bool)> {
    g.views
        .iter()
        .map(|v| (v.name.clone(), v.module_ids.clone(), v.saved))
        .collect()
}

fn view(name: &str, ids: &[&str], saved: bool) -> (String, Vec<String>, bool) {
    (
        name.into(),
        ids.iter().map(|i| (*i).to_owned()).collect(),
        saved,
    )
}

#[tokio::test]
async fn a_view_is_found_only_along_what_really_passed() {
    let w = world().await;
    w.own("dig", &[], &["trend"]).await;
    w.own("wash", &["trend"], &["brief"]).await;
    w.own("sort", &["brief"], &[]).await;
    assert_eq!(
        w.views().await,
        [],
        "lines nothing passed along are no work"
    );

    w.emit("dig", "trend").await;
    assert_eq!(
        w.views().await,
        [view("Module dig", &["dig", "wash"], false)]
    );
    w.emit("wash", "brief").await;
    assert_eq!(
        w.views().await,
        [view("Module dig", &["dig", "wash", "sort"], false)]
    );
}

#[tokio::test]
async fn work_that_goes_round_is_found_once() {
    let w = world().await;
    w.own("ping", &["brief"], &["trend"]).await;
    w.own("pong", &["trend"], &["brief"]).await;
    w.emit("ping", "trend").await;
    w.emit("pong", "brief").await;
    assert_eq!(
        w.views().await,
        [view("Module ping", &["ping", "pong"], false)]
    );
}

#[tokio::test]
async fn a_view_is_saved_renamed_changed_and_taken_away() {
    let w = world().await;
    w.own("dig", &[], &["trend"]).await;
    w.own("wash", &["trend"], &[]).await;
    w.emit("dig", "trend").await;

    let g = w
        .save(json!({"name": " Mine ", "module_ids": ["dig", "wash"]}))
        .await
        .unwrap();
    let mine = view("Mine", &["dig", "wash"], true);
    assert_eq!(
        seen(&g),
        std::slice::from_ref(&mine),
        "a found one saved is listed once"
    );
    assert_eq!(w.views().await, [mine]);

    let g = w
        .save(json!({"name": "Mine", "new_name": "Ore", "module_ids": ["wash"]}))
        .await
        .unwrap();
    let found = view("Module dig", &["dig", "wash"], false);
    assert_eq!(seen(&g), [found.clone(), view("Ore", &["wash"], true)]);

    // A module no longer installed leaves the view, and comes back to it.
    modules::remove(&w.deps, &w.owner, "wash").await.unwrap();
    assert_eq!(w.views().await, [view("Ore", &[], true)]);
    w.save(json!({"name": "Ore", "module_ids": ["dig"]}))
        .await
        .unwrap();
    w.own("wash", &["trend"], &[]).await;
    assert_eq!(
        w.views().await,
        [view("Ore", &["dig", "wash"], true)],
        "and the found one is that one now"
    );

    let g = w
        .save(json!({"name": "Ore", "remove": true}))
        .await
        .unwrap();
    assert_eq!(seen(&g), [found]);
}

#[tokio::test]
async fn a_view_is_refused_with_what_to_do() {
    let w = world().await;
    w.own("dig", &[], &["trend"]).await;
    for (input, field) in [
        (json!({"name": " "}), "name"),
        (json!({"name": "A"}), "module_ids"),
        (json!({"name": "A", "module_ids": []}), "module_ids"),
        (
            json!({"name": "A", "module_ids": ["nowhere"]}),
            "module_ids",
        ),
        (
            json!({"name": "A", "module_ids": ["dig", "dig"]}),
            "module_ids",
        ),
    ] {
        let e = w.save(input.clone()).await.unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation, "{input}");
        assert_eq!(e.details["field"], field, "{input}");
    }
    for name in ["A", "B"] {
        w.save(json!({"name": name, "module_ids": ["dig"]}))
            .await
            .unwrap();
    }
    let e = w
        .save(json!({"name": "A", "new_name": "B"}))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "taken");
    let e = w
        .save(json!({"name": "C", "remove": true}))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);

    let e = w
        .save(json!({"name": "C", "new_name": "D", "module_ids": ["dig"]}))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound, "a rename opens nothing new");

    let mut reader = w.owner.clone();
    reader.permissions.remove(&Permission::CapabilitiesManage);
    let input: ViewInput = serde_json::from_value(json!({"name": "A", "remove": true})).unwrap();
    let e = flow_views::view_save(&w.deps, &reader, input)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
}
