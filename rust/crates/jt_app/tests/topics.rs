//! Types, topics and ports (`jt_app::usecases::topics`, spec #677): any module gets an input or
//! an output, whoever writes to a topic reaches whoever listens to it, a type changes only by
//! addition, and what a person added comes off again.
use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::error::ErrorCode;
use jt_app::usecases::flow::{self, EmitInput, GraphOut, RecordsInput, RecordsView, Side};
use jt_app::usecases::formats::Field;
use jt_app::usecases::modules::{self, Blueprint, InstallInput};
use jt_app::usecases::topics::{self, PortInput, TopicInput};
use jt_app::usecases::{
    Deps,
    auth::{self, RegisterInput},
};
use jt_tenancy::Permission;
use jt_testkit::fakes::{FIXED_NOW, FixedTokenGen, InMemoryUow, deps};
use serde_json::{Value, json};
use time::Duration;

struct World {
    deps: Deps,
    owner: Ctx,
}

async fn world(modules: &[&str]) -> World {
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
    let w = World { deps: d, owner };
    for id in modules {
        modules::install(&w.deps, &w.owner, id, InstallInput { blueprint: None })
            .await
            .unwrap();
    }
    w
}

impl World {
    async fn own(&self, id: &str, consumes: &[&str], produces: &[&str]) {
        let blueprint = Blueprint {
            id: id.into(),
            name: format!("Modül {id}"),
            description: String::new(),
            version: "1".into(),
            requirements: vec![],
            workflow: vec!["Üret".into()],
            builtin: false,
            consumes: consumes.iter().map(|k| (*k).to_owned()).collect(),
            produces: produces.iter().map(|k| (*k).to_owned()).collect(),
            formats: vec![],
            answers: Default::default(),
        };
        modules::install(
            &self.deps,
            &self.owner,
            id,
            InstallInput {
                blueprint: Some(blueprint),
            },
        )
        .await
        .unwrap();
    }

    async fn port(
        &self,
        module: &str,
        topic: &str,
        side: Side,
        connected: bool,
    ) -> Result<GraphOut, jt_app::error::AppError> {
        topics::port_set(
            &self.deps,
            &self.owner,
            PortInput {
                module_id: module.into(),
                topic: topic.into(),
                side,
                connected,
                waiting: false,
            },
        )
        .await
    }

    async fn topic(&self, v: Value) -> Result<GraphOut, jt_app::error::AppError> {
        let input: TopicInput = serde_json::from_value(v).unwrap();
        topics::topic_save(&self.deps, &self.owner, input).await
    }

    async fn emit(
        &self,
        at: &Ctx,
        module: &str,
        topic: &str,
        key: &str,
        data: Value,
    ) -> Result<Vec<String>, jt_app::error::AppError> {
        flow::emit(
            &self.deps,
            at,
            EmitInput {
                module_id: module.into(),
                kind: topic.into(),
                title: key.into(),
                summary: String::new(),
                link: None,
                data: Some(data),
                inputs: vec![],
                request_key: key.into(),
            },
        )
        .await
        .map(|o| o.consumers)
    }

    async fn titles(&self, module: &str, view: RecordsView) -> Vec<String> {
        let mut t: Vec<String> = flow::records(
            &self.deps,
            &self.later(),
            RecordsInput {
                module_id: module.into(),
                view,
                limit: None,
                topic: None,
            },
        )
        .await
        .unwrap()
        .records
        .into_iter()
        .map(|r| r.title)
        .collect();
        t.sort();
        t
    }

    /// The same owner an hour on.
    fn later(&self) -> Ctx {
        Ctx {
            now: self.owner.now + Duration::hours(1),
            ..self.owner.clone()
        }
    }
}

fn node<'a>(g: &'a GraphOut, id: &str) -> &'a flow::Node {
    g.nodes.iter().find(|n| n.id == id).unwrap()
}

fn edge(g: &GraphOut, from: &str, to: &str, kind: &str) -> bool {
    g.edges
        .iter()
        .any(|e| e.from == from && e.to == to && e.kind == kind)
}

/// The page that started this: the prospect pool takes an input a person adds, the module that
/// writes to it is met by itself, and the input comes off again.
#[tokio::test]
async fn a_person_adds_an_input_to_a_builtin_module_and_whoever_writes_to_it_arrives() {
    let w = world(&["prospects"]).await;
    w.own("fair", &[], &["visitor"]).await;
    let before = w.emit(&w.owner, "fair", "visitor", "v-0", json!({})).await;
    assert!(before.unwrap().is_empty());

    let g = topics::port_set(
        &w.deps,
        &w.later(),
        PortInput {
            module_id: "prospects".into(),
            topic: "visitor".into(),
            side: Side::Input,
            connected: true,
            waiting: false,
        },
    )
    .await
    .unwrap();
    assert!(edge(&g, "fair", "prospects", "visitor"));
    assert_eq!(node(&g, "prospects").added_inputs, ["visitor"]);

    let later = w.later();
    let took = w.emit(&later, "fair", "visitor", "v-1", json!({})).await;
    assert_eq!(took.unwrap(), ["prospects"]);
    // From now on: what was written before the input was added does not flood in.
    assert_eq!(w.titles("prospects", RecordsView::Inbox).await, ["v-1"]);
    assert_eq!(w.titles("prospects", RecordsView::Arrived).await, ["v-1"]);

    // The module's own input is its work, not something added.
    let e = w.port("prospects", "knowledge", Side::Input, false).await;
    assert_eq!(e.unwrap_err().details["reason"], "builtin_port");

    let g = w.port("prospects", "visitor", Side::Input, false).await;
    let g = g.unwrap();
    assert!(!edge(&g, "fair", "prospects", "visitor"));
    assert!(node(&g, "prospects").added_inputs.is_empty());
    assert!(w.titles("prospects", RecordsView::Inbox).await.is_empty());
}

#[tokio::test]
async fn an_input_may_take_what_waits_already_too() {
    let w = world(&["prospects"]).await;
    w.own("fair", &[], &["visitor"]).await;
    w.emit(&w.owner, "fair", "visitor", "v-0", json!({}))
        .await
        .unwrap();
    topics::port_set(
        &w.deps,
        &w.later(),
        PortInput {
            module_id: "prospects".into(),
            topic: "visitor".into(),
            side: Side::Input,
            connected: true,
            waiting: true,
        },
    )
    .await
    .unwrap();
    assert_eq!(w.titles("prospects", RecordsView::Inbox).await, ["v-0"]);
}

/// Two topics of one type stay apart, and each carries the type's format.
#[tokio::test]
async fn a_topic_of_a_type_is_another_channel_with_the_same_fields() {
    let w = world(&["prospects", "inbox"]).await;
    let g = w
        .topic(json!({"topic":"fair_lead","type":"lead","label":"Fuar adayı"}))
        .await
        .unwrap();
    let k = g.kinds.iter().find(|k| k.key == "fair_lead").unwrap();
    assert_eq!(
        (k.type_key.as_str(), k.label.as_str()),
        ("lead", "Fuar adayı")
    );
    assert!(k.own && k.fields.iter().any(|f| f.name == "name" && f.required));

    w.own("fair", &[], &["fair_lead"]).await;
    let e = w
        .emit(&w.owner, "fair", "fair_lead", "l-0", json!({}))
        .await;
    assert_eq!(e.unwrap_err().details["wrong"], json!(["name: required"]));
    w.port("prospects", "fair_lead", Side::Input, true)
        .await
        .unwrap();
    // The inbox takes leads, not the raw ones of this topic.
    let took = w.emit(&w.owner, "fair", "fair_lead", "l-1", json!({"name":"A"}));
    assert_eq!(took.await.unwrap(), ["prospects"]);

    // A topic keeps its type, and a new topic names a type there is.
    let e = w.topic(json!({"topic":"fair_lead","type":"sale"})).await;
    assert_eq!(e.unwrap_err().details["reason"], "topic_type");
    let e = w.topic(json!({"topic":"odd","type":"nothing_such"})).await;
    assert_eq!(e.unwrap_err().details["reason"], "unknown_type");
    let e = w.topic(json!({"topic":"odd","type":"fair_lead"})).await;
    assert_eq!(e.unwrap_err().details["reason"], "not_a_type");
    let e = w.port("prospects", "nothing_such", Side::Input, true).await;
    assert_eq!(e.unwrap_err().details["reason"], "unknown_topic");
}

#[tokio::test]
async fn a_type_changes_only_by_addition() {
    let w = world(&[]).await;
    let part = |fields: Value| json!({"topic":"part","label":"Parça","fields":fields});
    let code = json!({"name":"code","type":"text","required":true});
    let g = w.topic(part(json!([code]))).await.unwrap();
    assert!(
        g.kinds
            .iter()
            .any(|k| k.key == "part" && k.label == "Parça")
    );

    let weight = json!({"name":"weight","type":"number"});
    let g = w.topic(part(json!([code, weight]))).await.unwrap();
    let k = g.kinds.iter().find(|k| k.key == "part").unwrap();
    assert_eq!(k.fields.len(), 2);

    for (fields, broken) in [
        (json!([weight]), "code: may not be removed"),
        (
            json!([{"name":"code","type":"number","required":true}, weight]),
            "code: stays text",
        ),
        (
            json!([{"name":"code","type":"text"}, weight]),
            "code: stays required",
        ),
        (
            json!([code, weight, {"name":"lot","type":"text","required":true}]),
            "lot: a new field is optional",
        ),
    ] {
        let e = w.topic(part(fields)).await.unwrap_err();
        assert_eq!(e.details["reason"], "breaks_type");
        assert_eq!(e.details["broken"], json!([broken]));
    }
    // Jeeta's own types are not a workspace's to change.
    let e = w.topic(json!({"topic":"lead","fields":[code]})).await;
    assert_eq!(e.unwrap_err().details["reason"], "builtin");
}

/// An output added to a builtin module carries what that module makes of the type, beside its own.
#[tokio::test]
async fn an_output_added_to_a_builtin_module_is_written_to_as_well() {
    let w = world(&["ideas", "prospects"]).await;
    w.topic(json!({"topic":"press","type":"lead"}))
        .await
        .unwrap();
    let g = w
        .port("prospects", "press", Side::Output, true)
        .await
        .unwrap();
    assert_eq!(node(&g, "prospects").added_outputs, ["press"]);
    w.own("paper", &["press"], &[]).await;
    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    assert!(edge(&g, "prospects", "paper", "press"));
    // Whoever sits in the module may write to it too.
    let took = w.emit(&w.owner, "prospects", "press", "p-1", json!({"name":"A"}));
    assert_eq!(took.await.unwrap(), ["paper"]);
}

/// A module that leaves a topic leaves its type to those still on it.
#[tokio::test]
async fn a_type_outlives_the_module_that_brought_it() {
    let w = world(&[]).await;
    let fields: Vec<Field> =
        serde_json::from_value(json!([{"name":"code","type":"text","required":true}])).unwrap();
    let mut maker = Blueprint {
        id: "maker".into(),
        name: "Maker".into(),
        description: String::new(),
        version: "1".into(),
        requirements: vec![],
        workflow: vec![],
        builtin: false,
        consumes: vec![],
        produces: vec!["part".into()],
        formats: vec![],
        answers: Default::default(),
    };
    maker.formats = vec![jt_app::usecases::formats::Format {
        kind: "part".into(),
        fields,
    }];
    modules::install(
        &w.deps,
        &w.owner,
        "maker",
        InstallInput {
            blueprint: Some(maker),
        },
    )
    .await
    .unwrap();
    w.own("second", &[], &["part"]).await;
    w.port("maker", "part", Side::Output, false).await.unwrap();
    let e = w.emit(&w.owner, "second", "part", "x", json!({})).await;
    assert_eq!(e.unwrap_err().details["wrong"], json!(["code: required"]));
}

/// A module may not change, by its next version, a type another module here uses.
#[tokio::test]
async fn a_type_in_use_is_not_broken_by_the_module_that_brought_it() {
    let w = world(&[]).await;
    let maker = |fields: Value| {
        let blueprint: Blueprint = serde_json::from_value(json!({"id":"maker","name":"Maker",
            "description":"","version":"1","requirements":[],"workflow":["Make"],"builtin":false,
            "consumes":[],"produces":["part"],"formats":[{"kind":"part","fields":fields}]}))
        .unwrap();
        InstallInput {
            blueprint: Some(blueprint),
        }
    };
    let code = json!({"name":"code","type":"text","required":true});
    let install = |i| modules::install(&w.deps, &w.owner, "maker", i);
    install(maker(json!([code]))).await.unwrap();
    // Nobody else uses it: its maker may still change it.
    let number = json!({"name":"code","type":"number","required":true});
    install(maker(json!([number]))).await.unwrap();
    install(maker(json!([code]))).await.unwrap();
    w.own("reader", &["part"], &[]).await;
    let refused = install(maker(json!([number]))).await.unwrap_err();
    assert_eq!(refused.details["reason"], "type_in_use");
    let size = json!({"name":"size","type":"text","required":false});
    install(maker(json!([code, size]))).await.unwrap();
}

#[tokio::test]
async fn only_who_manages_the_map_adds_ports_and_topics() {
    let w = world(&["prospects"]).await;
    let mut ctx = w.owner.clone();
    ctx.permissions.remove(&Permission::CapabilitiesManage);
    let input: TopicInput = serde_json::from_value(json!({"topic":"odd","type":"lead"})).unwrap();
    let e = topics::topic_save(&w.deps, &ctx, input).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
    let input = PortInput {
        module_id: "prospects".into(),
        topic: "sale".into(),
        side: Side::Input,
        connected: true,
        waiting: false,
    };
    let e = topics::port_set(&w.deps, &ctx, input).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
}
