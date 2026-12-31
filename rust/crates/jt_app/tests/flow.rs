//! The module graph (`jt_app::usecases::flow`): edges follow from what each module declares it
//! consumes and produces; a workspace's own module plugs in by kind, puts records down and finds
//! the records it consumes in its inbox until it marks them.
use std::collections::BTreeSet;
use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::error::ErrorCode;
use jt_app::ports::flow::ReceiptOutcome;
use jt_app::usecases::flow::{self, AckInput, EmitInput, RecordsInput, RecordsView, Side};
use jt_app::usecases::modules::{self, Blueprint, InstallInput};
use jt_app::usecases::work::{self, WorkKind};
use jt_app::usecases::{
    Deps,
    auth::{self, RegisterInput},
};
use jt_tenancy::Permission;
use jt_testkit::fakes::{FIXED_NOW, FixedTokenGen, InMemoryUow, deps};
use serde_json::json;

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
    // Activation signs the operator in with tokens of its own.
    jt_testkit::flows::activate_workspace(&deps(Arc::new(uow.clone())), owner.workspace_id).await;
    World { deps: d, owner }
}

fn custom(id: &str, consumes: &[&str], produces: &[&str]) -> Blueprint {
    Blueprint {
        id: id.into(),
        name: format!("Modül {id}"),
        description: String::new(),
        version: "1".into(),
        requirements: vec![],
        workflow: vec!["Oku".into(), "Üret".into()],
        builtin: false,
        consumes: consumes.iter().map(|k| (*k).to_owned()).collect(),
        produces: produces.iter().map(|k| (*k).to_owned()).collect(),
        formats: vec![],
        answers: Default::default(),
    }
}

async fn install(w: &World, id: &str, blueprint: Option<Blueprint>) {
    modules::install(&w.deps, &w.owner, id, InstallInput { blueprint })
        .await
        .unwrap();
}

fn emit_input(module: &str, kind: &str, key: &str) -> EmitInput {
    EmitInput {
        module_id: module.into(),
        kind: kind.into(),
        title: "Yapay zekâ figürleri yükselişte".into(),
        summary: "TikTok'ta #figur etiketi bu hafta iki katına çıktı.".into(),
        link: Some("https://www.tiktok.com/tag/figur".into()),
        // Data in the kind's format: the day's note, else a trend.
        data: Some(if kind == "brief" {
            json!({"day":"2026-12-18","points":["Figür siparişleri arttı"]})
        } else {
            json!({"channel":"tiktok","topic":"figür","strength":0.8})
        }),
        inputs: vec![],
        request_key: key.into(),
    }
}

#[tokio::test]
async fn kinds_matching_by_name_draw_no_path_the_code_never_takes() {
    let w = world().await;
    for id in ["social", "ads", "outreach"] {
        install(&w, id, None).await;
    }
    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    let has = |from: &str, to: &str, kind: &str| {
        g.edges
            .iter()
            .any(|e| e.from == from && e.to == to && e.kind == kind)
    };
    // Ads plan from the calendar's posts and results; an email reply is not among them.
    assert!(has("social", "ads", "post"));
    // The comments and messages the inbox receives are, whichever account they came through.
    assert!(!has("social", "ads", "engagement"));
    assert!(!has("outreach", "ads", "engagement"));
    let ads = g.nodes.iter().find(|n| n.id == "ads").unwrap();
    let input = ads.inputs.iter().find(|i| i.kind == "engagement").unwrap();
    assert!(!input.from.iter().any(|f| f == "outreach"));
}

#[tokio::test]
async fn builtin_declarations_give_the_edges_their_code_takes_and_the_loose_ends() {
    let w = world().await;
    for id in [
        "materials",
        "content",
        "social",
        "ideas",
        "results",
        "inbox",
    ] {
        install(&w, id, None).await;
    }
    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    let has = |from: &str, to: &str, kind: &str| {
        g.edges
            .iter()
            .any(|e| e.from == from && e.to == to && e.kind == kind && e.native)
    };
    // The chain: the knowledge base and past results feed the ideas; the ideas feed the library
    // and the studio; the studio the calendar; the calendar, as feedback, past results. Kişiler and the daily agent are no modules (owner 2026-12-18): the day's note is
    // an open input of the ideas that any connected module or agent gives.
    assert!(has("strategy", "ideas", "knowledge"));
    assert!(has("results", "ideas", "learning"));
    assert!(!g.nodes.iter().any(|n| n.id == "daily" || n.id == "people"));
    assert!(
        g.loose
            .iter()
            .any(|l| l.module == "ideas" && l.kind == "brief")
    );
    assert!(has("ideas", "materials", "idea"));
    assert!(has("ideas", "content", "idea"));
    assert!(has("materials", "content", "material"));
    assert!(has("materials", "content", "olay"));
    assert!(has("content", "social", "content_package"));
    // What customers write comes to the inbox through its accounts, not from the calendar.
    assert!(!has("social", "inbox", "engagement"));
    let inbox = g.nodes.iter().find(|n| n.id == "inbox").unwrap();
    let kinds = |c: &[jt_app::usecases::places::Carried]| -> Vec<String> {
        c.iter().map(|c| c.kind.clone()).collect()
    };
    assert_eq!(kinds(&inbox.connection.brings), ["engagement"]);
    assert_eq!(kinds(&inbox.connection.carries), ["reply"]);
    assert!(
        !g.loose
            .iter()
            .any(|l| l.module == "inbox" && l.kind == "reply")
    );
    assert!(has("social", "results", "result"));
    assert!(!has("strategy", "content", "knowledge"));
    assert!(!has("social", "ideas", "result"));
    let edge = |from: &str, to: &str| {
        g.edges
            .iter()
            .find(|e| e.from == from && e.to == to)
            .unwrap()
    };
    assert!(edge("social", "results").feedback);
    assert!(!edge("content", "social").feedback);
    // Nothing installed makes trends; the posts go out through the accounts, so they are no loose
    // end though no module takes them.
    let loose = |m: &str, k: &str, side: Side| {
        g.loose
            .iter()
            .any(|l| l.module == m && l.kind == k && l.side == side)
    };
    assert!(loose("ideas", "trend", Side::Input));
    assert!(!loose("content", "idea", Side::Input));
    assert!(!loose("social", "post", Side::Output));
    assert!(!loose("content", "material", Side::Input));
    // Every module of the registry is a node, the installed ones first.
    let calls = g.nodes.iter().find(|n| n.id == "calls").unwrap();
    assert!(!calls.installed);
    // The six installed and the knowledge base, which every workspace has; nothing came along.
    assert_eq!(g.nodes.iter().take_while(|n| n.installed).count(), 7);
    assert_eq!(g.nodes.iter().filter(|n| n.installed).count(), 7);
    assert!(!g.edges.iter().any(|e| e.from == "calls" || e.to == "calls"));
}

#[tokio::test]
async fn a_custom_module_names_any_well_formed_kind_and_it_flows_between_own_modules() {
    let w = world().await;
    // A badly shaped kind or a repeated one is refused.
    let e = modules::install(
        &w.deps,
        &w.owner,
        "trends",
        InstallInput {
            blueprint: Some(custom("trends", &[], &["trend", "Rumour!"])),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(e.details["field"], "blueprint.produces");
    assert_eq!(e.details["kind"], "Rumour!");
    let e = modules::install(
        &w.deps,
        &w.owner,
        "trends",
        InstallInput {
            blueprint: Some(custom("trends", &["post", "post"], &["trend"])),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(e.details["field"], "blueprint.consumes");

    // A kind Jeeta never heard of: one module puts it out, another takes it in.
    install(
        &w,
        "analyser",
        Some(custom("analyser", &["post"], &["analysis"])),
    )
    .await;
    install(&w, "reader", Some(custom("reader", &["analysis"], &[]))).await;
    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    assert!(
        g.edges
            .iter()
            .any(|e| e.from == "analyser" && e.to == "reader" && e.kind == "analysis")
    );
    let own = g.kinds.iter().find(|k| k.key == "analysis").unwrap();
    assert!(own.own);
    assert!(g.kinds.iter().any(|k| k.key == "idea" && !k.own));
    let out = flow::emit(&w.deps, &w.owner, emit_input("analyser", "analysis", "a1"))
        .await
        .unwrap();
    assert!(out.created);
    assert_eq!(out.consumers, vec!["reader".to_owned()]);
}

#[tokio::test]
async fn a_custom_module_plugs_in_by_kind_and_its_records_flow_until_marked() {
    let w = world().await;
    install(&w, "content", None).await;
    install(&w, "ideas", None).await;
    install(
        &w,
        "trends",
        Some(custom("trends", &["knowledge"], &["trend"])),
    )
    .await;
    install(
        &w,
        "idea-lab",
        Some(custom("idea-lab", &["trend"], &["idea"])),
    )
    .await;

    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    let edge = |from: &str, to: &str, kind: &str| {
        g.edges
            .iter()
            .find(|e| e.from == from && e.to == to && e.kind == kind)
            .cloned()
    };
    let t = edge("trends", "ideas", "trend").expect("trends feed the ideas module");
    assert!(!t.native);
    assert_eq!(t.waiting, Some(0));
    assert!(edge("trends", "idea-lab", "trend").is_some());
    assert!(edge("idea-lab", "content", "idea").is_some());
    assert!(edge("trends", "content", "trend").is_none());
    assert!(edge("strategy", "trends", "knowledge").is_some());
    assert!(
        !g.loose
            .iter()
            .any(|l| l.module == "ideas" && l.kind == "trend")
    );

    // A kind the module does not produce is refused; the module must be installed.
    let e = flow::emit(&w.deps, &w.owner, emit_input("trends", "idea", "k0"))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    let e = flow::emit(&w.deps, &w.owner, emit_input("social", "post", "k0"))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::ModuleNotInstalled);

    let out = flow::emit(&w.deps, &w.owner, emit_input("trends", "trend", "w50"))
        .await
        .unwrap();
    assert!(out.created);
    assert_eq!(
        out.consumers,
        vec!["ideas".to_owned(), "idea-lab".to_owned()]
    );
    // The same key and the same record answer the first put; another payload is a conflict.
    let again = flow::emit(&w.deps, &w.owner, emit_input("trends", "trend", "w50"))
        .await
        .unwrap();
    assert!(!again.created);
    assert_eq!(again.record.id, out.record.id);
    let mut changed = emit_input("trends", "trend", "w50");
    changed.title = "Başka".into();
    let e = flow::emit(&w.deps, &w.owner, changed).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);

    // It waits for both consumers, and the graph counts it on both edges.
    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    let waiting = |to: &str| {
        g.edges
            .iter()
            .find(|e| e.from == "trends" && e.to == to)
            .and_then(|e| e.waiting)
    };
    assert_eq!(waiting("ideas"), Some(1));
    assert_eq!(waiting("idea-lab"), Some(1));
    // What really moved in the last days: the record on both of its edges; a builtin path that
    // keeps records counts what it put down (none yet), one that keeps none is not counted.
    let moved = |from: &str, to: &str, kind: &str| {
        g.edges
            .iter()
            .find(|e| e.from == from && e.to == to && e.kind == kind)
            .unwrap()
            .moved
    };
    assert_eq!(moved("trends", "ideas", "trend"), Some(1));
    assert_eq!(moved("trends", "idea-lab", "trend"), Some(1));
    assert_eq!(moved("strategy", "ideas", "knowledge"), Some(0));
    let ideas = g.nodes.iter().find(|n| n.id == "ideas").unwrap();
    assert_eq!(
        ideas
            .inputs
            .iter()
            .find(|i| i.kind == "trend")
            .unwrap()
            .waiting,
        1
    );
    let inbox = |module: &str| RecordsInput {
        module_id: module.into(),
        view: RecordsView::Inbox,
        limit: None,
        topic: None,
    };
    let got = flow::records(&w.deps, &w.owner, inbox("idea-lab"))
        .await
        .unwrap();
    assert_eq!(got.records.len(), 1);
    assert_eq!(got.records[0].producer, "trends");
    assert_eq!(got.records[0].data["topic"], "figür");
    // The producer never waits for its own record.
    assert!(
        flow::records(&w.deps, &w.owner, inbox("trends"))
            .await
            .unwrap()
            .records
            .is_empty()
    );

    // Pending work offers it to who can mark it, once per module.
    let pending = work::pending(&w.deps, &w.owner).await.unwrap();
    let offered: Vec<(String, u64)> = pending
        .items
        .iter()
        .filter_map(|i| match &i.kind {
            WorkKind::FlowInbox {
                module_id, count, ..
            } => Some((module_id.clone(), *count)),
            _ => None,
        })
        .collect();
    assert!(offered.contains(&("idea-lab".to_owned(), 1)));
    assert!(offered.contains(&("ideas".to_owned(), 1)));

    // The ideas module uses it and puts down an idea made from it.
    let marked = flow::ack(
        &w.deps,
        &w.owner,
        AckInput {
            module_id: "idea-lab".into(),
            topic: None,
            record_ids: vec![out.record.id],
            outcome: ReceiptOutcome::Used,
            note: "Figür akımı için fikir".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!((marked.marked, marked.already), (1, 0));
    let twice = flow::ack(
        &w.deps,
        &w.owner,
        AckInput {
            module_id: "idea-lab".into(),
            topic: None,
            record_ids: vec![out.record.id],
            outcome: ReceiptOutcome::Skipped,
            note: String::new(),
        },
    )
    .await
    .unwrap();
    assert_eq!((twice.marked, twice.already), (0, 1));
    let mut idea = emit_input("idea-lab", "idea", "idea-1");
    idea.inputs = vec![out.record.id];
    idea.link = Some("/posts".into());
    let idea = flow::emit(&w.deps, &w.owner, idea).await.unwrap();
    assert_eq!(idea.record.inputs, vec![out.record.id]);
    assert_eq!(idea.consumers, vec!["content".to_owned()]);

    assert!(
        flow::records(&w.deps, &w.owner, inbox("idea-lab"))
            .await
            .unwrap()
            .records
            .is_empty()
    );
    let received = flow::records(
        &w.deps,
        &w.owner,
        RecordsInput {
            module_id: "idea-lab".into(),
            view: RecordsView::Received,
            limit: None,
            topic: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(received.records.len(), 1);
    assert_eq!(
        received.records[0].receipt.as_ref().unwrap().outcome,
        ReceiptOutcome::Used
    );
    // Content opened a production from the idea; the ideas module still has the trend.
    assert_eq!(idea.receipts.len(), 1);
    assert_eq!(idea.receipts[0].consumer, "content");
    assert_eq!(idea.receipts[0].outcome, ReceiptOutcome::Used);
    let content_inbox = flow::records(&w.deps, &w.owner, inbox("content"))
        .await
        .unwrap();
    assert!(content_inbox.records.is_empty());
    // A module cannot mark a record of a kind it does not consume, nor its own.
    let e = flow::ack(
        &w.deps,
        &w.owner,
        AckInput {
            module_id: "trends".into(),
            topic: None,
            record_ids: vec![out.record.id],
            outcome: ReceiptOutcome::Used,
            note: String::new(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    let e = g
        .edges
        .iter()
        .find(|e| e.from == "trends" && e.to == "idea-lab")
        .unwrap();
    assert_eq!(e.waiting, Some(0));
}

#[tokio::test]
async fn putting_down_and_marking_need_flow_work_and_reading_does_not() {
    let w = world().await;
    install(&w, "trends", Some(custom("trends", &[], &["trend"]))).await;
    let mut reader = w.owner.clone();
    reader.permissions.remove(&Permission::FlowWork);
    let e = flow::emit(&w.deps, &reader, emit_input("trends", "trend", "k"))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
    assert_eq!(e.details["permission"], "flow.work");
    flow::graph(&w.deps, &reader).await.unwrap();
    // A link is a panel path or an https URL, nothing else.
    for link in ["javascript:alert(1)", "//evil.test/x", "http://plain.test"] {
        let mut i = emit_input("trends", "trend", "k");
        i.link = Some(link.into());
        let e = flow::emit(&w.deps, &w.owner, i).await.unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation, "{link}");
    }
    let mut i = emit_input("trends", "trend", "k");
    i.data = Some(json!(["not", "an", "object"]));
    let e = flow::emit(&w.deps, &w.owner, i).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
}

#[tokio::test]
async fn a_builtin_module_declares_without_storing_its_declarations() {
    let w = world().await;
    install(&w, "content", None).await;
    let listed = modules::list(&w.deps, &w.owner).await.unwrap();
    let content = listed
        .modules
        .iter()
        .find(|m| m.blueprint.id == "content")
        .unwrap();
    assert!(content.blueprint.consumes.contains(&"olay".to_owned()));
    assert_eq!(
        content.blueprint.produces,
        vec!["content_package".to_owned()]
    );
}

#[tokio::test]
async fn an_own_module_rewires_in_place_but_nothing_else_changes_in_place() {
    let w = world().await;
    install(
        &w,
        "trend-radar",
        Some(custom("trend-radar", &[], &["trend"])),
    )
    .await;
    // Same identity, new place in the graph: accepted, the revision moves on.
    install(
        &w,
        "trend-radar",
        Some(custom("trend-radar", &["knowledge"], &["trend", "idea"])),
    )
    .await;
    let listed = modules::list(&w.deps, &w.owner).await.unwrap();
    let m = listed
        .modules
        .iter()
        .find(|m| m.blueprint.id == "trend-radar")
        .unwrap();
    assert_eq!(m.blueprint.consumes, vec!["knowledge".to_owned()]);
    assert_eq!(
        m.blueprint.produces,
        vec!["trend".to_owned(), "idea".to_owned()]
    );
    assert_eq!(m.revision, 2);
    // A badly shaped kind is still refused on the way in.
    let e = modules::install(
        &w.deps,
        &w.owner,
        "trend-radar",
        InstallInput {
            blueprint: Some(custom("trend-radar", &["Weather"], &[])),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, jt_app::error::ErrorCode::Validation);
    // Any other change is a new identity.
    let mut renamed = custom("trend-radar", &["knowledge"], &["trend", "idea"]);
    renamed.name = "Başka".into();
    let e = modules::install(
        &w.deps,
        &w.owner,
        "trend-radar",
        InstallInput {
            blueprint: Some(renamed),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, jt_app::error::ErrorCode::Conflict);
    // A built-in module's place is fixed by its code.
    install(&w, "content", None).await;
    let mut content = modules::list(&w.deps, &w.owner)
        .await
        .unwrap()
        .modules
        .into_iter()
        .find(|m| m.blueprint.id == "content")
        .unwrap()
        .blueprint;
    content.produces.push("trend".into());
    let e = modules::install(
        &w.deps,
        &w.owner,
        "content",
        InstallInput {
            blueprint: Some(content),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, jt_app::error::ErrorCode::Conflict);
}

/// An agent's daily note, made by a workspace's own module, reaches the ideas module; a person takes the link off the map and the
/// notes stop, puts it back and they wait again. A builtin module's own path cannot be taken
/// off, and two builtin modules are linked only by the kinds their code takes.
#[tokio::test]
async fn a_person_takes_a_link_off_the_map_and_nothing_flows_along_it_until_it_is_back() {
    use flow::WireInput;
    let w = world().await;
    for id in ["content", "social", "materials", "ideas", "results"] {
        install(&w, id, None).await;
    }
    install(&w, "inbox", None).await;
    install(&w, "prospects", None).await;
    install(&w, "calls", None).await;
    install(&w, "notes", Some(custom("notes", &[], &["brief"]))).await;
    let inbox = |module: &str| RecordsInput {
        module_id: module.into(),
        view: RecordsView::Inbox,
        limit: None,
        topic: None,
    };
    let wire = |from: &str, to: &str, connected: bool, kind: Option<&str>| WireInput {
        from: from.into(),
        to: to.into(),
        connected,
        kind: kind.map(str::to_owned),
        seat: false,
        side: None,
    };
    let note = flow::emit(&w.deps, &w.owner, emit_input("notes", "brief", "day-1"))
        .await
        .unwrap();
    assert_eq!(note.consumers, vec!["ideas".to_owned()]);
    assert_eq!(
        flow::records(&w.deps, &w.owner, inbox("ideas"))
            .await
            .unwrap()
            .records
            .len(),
        1
    );

    let g = flow::wire(&w.deps, &w.owner, wire("notes", "ideas", false, None))
        .await
        .unwrap();
    assert!(!g.edges.iter().any(|e| e.from == "notes" && e.to == "ideas"));
    assert_eq!(g.cuts.len(), 1);
    // With the line off, the ideas' notes are an open input again.
    assert!(
        g.loose
            .iter()
            .any(|l| l.module == "ideas" && l.kind == "brief")
    );
    assert!(
        flow::records(&w.deps, &w.owner, inbox("ideas"))
            .await
            .unwrap()
            .records
            .is_empty()
    );
    let later = flow::emit(&w.deps, &w.owner, emit_input("notes", "brief", "day-2"))
        .await
        .unwrap();
    assert!(later.consumers.is_empty());

    // Two builtin modules with no path between them have no line to take off: refused, the map
    // unchanged.
    let e = flow::wire(&w.deps, &w.owner, wire("materials", "social", false, None))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(e.details["reason"], "no_link");
    // A builtin module gives only what its own work makes.
    let e = flow::wire(
        &w.deps,
        &w.owner,
        wire("notes", "social", true, Some("lead")),
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["reason"], "builtin_kinds");
    // A builtin consumer takes any kind a person links into it, and lets it go again.
    let g = flow::wire(&w.deps, &w.owner, wire("notes", "social", true, None))
        .await
        .unwrap();
    assert!(
        g.edges
            .iter()
            .any(|e| e.from == "notes" && e.to == "social")
    );
    flow::wire(&w.deps, &w.owner, wire("notes", "social", false, None))
        .await
        .unwrap();
    // A module whose kind carries a package's fields: the calendar takes it into its inbox, from
    // that producer; the link comes off whole.
    let mut packer = custom("packer", &[], &["bundle"]);
    packer.formats = vec![modules_format(
        "bundle",
        &[("project_id", "text", true), ("versions", "number", true)],
    )];
    install(&w, "packer", Some(packer)).await;
    let g = flow::wire(&w.deps, &w.owner, wire("packer", "social", true, None))
        .await
        .unwrap();
    let linked = g
        .edges
        .iter()
        .find(|e| e.from == "packer" && e.to == "social")
        .expect("the new link");
    assert_eq!(linked.kind, "bundle");
    assert!(!linked.native);
    let g = flow::wire(&w.deps, &w.owner, wire("packer", "social", false, None))
        .await
        .unwrap();
    assert!(
        !g.edges
            .iter()
            .any(|e| e.from == "packer" && e.to == "social")
    );
    assert!(
        g.cuts
            .iter()
            .all(|c| !(c.from == "packer" && c.to == "social"))
    );
    let social = g.nodes.iter().find(|n| n.id == "social").unwrap();
    assert!(!social.consumes.contains(&"bundle".to_owned()));

    // Back on: both notes wait for the ideas module.
    let g = flow::wire(&w.deps, &w.owner, wire("notes", "ideas", true, None))
        .await
        .unwrap();
    assert!(g.cuts.is_empty());
    assert!(g.edges.iter().any(|e| e.from == "notes" && e.to == "ideas"));
    assert_eq!(
        flow::records(&w.deps, &w.owner, inbox("ideas"))
            .await
            .unwrap()
            .records
            .len(),
        2
    );

    // A new link to a workspace's own module adds the kind to what it takes.
    install(&w, "reader", Some(custom("reader", &[], &[]))).await;
    let e = flow::wire(&w.deps, &w.owner, wire("social", "reader", true, None))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "kind_needed");
    let g = flow::wire(
        &w.deps,
        &w.owner,
        wire("notes", "reader", true, Some("brief")),
    )
    .await
    .unwrap();
    assert!(
        g.edges
            .iter()
            .any(|e| e.from == "notes" && e.to == "reader" && e.kind == "brief")
    );
    let reader = g.nodes.iter().find(|n| n.id == "reader").unwrap();
    assert_eq!(reader.consumes, vec!["brief".to_owned()]);

    // Only who manages the workspace's modules wires them.
    let mut reader_only = w.owner.clone();
    reader_only
        .permissions
        .remove(&Permission::CapabilitiesManage);
    let e = flow::wire(&w.deps, &reader_only, wire("notes", "ideas", false, None))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
}

/// A connected source need not do any one module's work: a person links it to as many modules as
/// they like and takes each link off again; a link nobody put on cannot be taken off.
#[tokio::test]
async fn a_person_links_a_source_to_any_module_and_takes_it_off() {
    use jt_app::usecases::capabilities::{self, DeclareInput};
    let w = world().await;
    install(&w, "content", None).await;
    install(&w, "ideas", None).await;
    let tool = capabilities::declare(
        &w.deps,
        &w.owner,
        DeclareInput {
            kind_key: "other".into(),
            key_detail: Some("orders-db".into()),
            name: "Sipariş veritabanı".into(),
            ..DeclareInput::default()
        },
    )
    .await
    .unwrap();
    let from = format!("src:{}", tool.capability.id.as_uuid());
    let wire = |to: &str, connected: bool| flow::WireInput {
        from: from.clone(),
        to: to.into(),
        connected,
        kind: None,
        seat: false,
        side: None,
    };
    let feeds = |g: &flow::GraphOut| {
        let s = g
            .sources
            .iter()
            .find(|s| s.capability_id == tool.capability.id)
            .unwrap();
        (s.feeds.clone(), s.linked.clone())
    };
    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    assert!(feeds(&g).0.is_empty());
    for to in ["content", "ideas"] {
        flow::wire(&w.deps, &w.owner, wire(to, true)).await.unwrap();
    }
    let g = flow::wire(&w.deps, &w.owner, wire("content", true))
        .await
        .unwrap();
    let mut linked = feeds(&g).1;
    linked.sort();
    assert_eq!(linked, vec!["content".to_owned(), "ideas".to_owned()]);
    let g = flow::wire(&w.deps, &w.owner, wire("content", false))
        .await
        .unwrap();
    assert_eq!(feeds(&g).0, vec!["ideas".to_owned()]);
    let e = flow::wire(&w.deps, &w.owner, wire("content", false))
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "no_link");
    let e = flow::wire(&w.deps, &w.owner, wire("inbox", true))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::ModuleNotInstalled);
}

/// A source stands on a topic of the module it is linked to, never on the module itself: moved to
/// another with one call, and an account the module acts through is its connection instead.
#[tokio::test]
async fn a_linked_source_stands_on_one_of_the_modules_topics() {
    use jt_app::usecases::capabilities::{self, DeclareInput};
    use jt_app::usecases::flow::Side;
    use jt_app::usecases::places::Role;
    let w = world().await;
    install(&w, "prospects", None).await;
    install(&w, "social", None).await;
    let declare = async |kind: &str| {
        let input = DeclareInput {
            kind_key: kind.into(),
            name: kind.into(),
            ..DeclareInput::default()
        };
        capabilities::declare(&w.deps, &w.owner, input)
            .await
            .unwrap()
            .capability
            .id
    };
    let tool = declare("firecrawl").await;
    let account = declare("instagram").await;
    let wire = async |kind: Option<&str>, side: Option<Side>, connected: bool| {
        let input = flow::WireInput {
            from: format!("src:{}", tool.as_uuid()),
            to: "prospects".into(),
            connected,
            kind: kind.map(Into::into),
            seat: false,
            side,
        };
        flow::wire(&w.deps, &w.owner, input).await
    };
    let stands = |g: &flow::GraphOut, id| {
        let s = g.sources.iter().find(|s| s.capability_id == id).unwrap();
        s.stands
            .iter()
            .map(|s| (s.module.clone(), s.role, s.topic.clone(), s.side))
            .collect::<Vec<_>>()
    };
    let at = |topic: &str, side| {
        vec![(
            "prospects".to_owned(),
            Role::Source,
            Some(topic.to_owned()),
            Some(side),
        )]
    };
    let g = wire(None, None, true).await.unwrap();
    assert_eq!(stands(&g, tool), at("raw_lead", Side::Input));
    assert_eq!(
        stands(&g, account),
        [("social".to_owned(), Role::Connection, None, None)]
    );
    let g = wire(Some("knowledge"), None, true).await.unwrap();
    assert_eq!(stands(&g, tool), at("knowledge", Side::Input));
    let g = wire(Some("lead"), Some(Side::Output), true).await.unwrap();
    assert_eq!(stands(&g, tool), at("lead", Side::Output));

    let e = wire(Some("sale"), None, true).await.unwrap_err();
    assert_eq!(e.details["reason"], "not_its_topic");

    // What only the accounts bring is no open need of the module.
    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    let open = |kind: &str| {
        g.loose
            .iter()
            .any(|l| l.module == "inbox" && l.kind == kind)
    };
    assert!(!open("engagement"));

    // Taken off and linked again, it is back where the module's need puts it.
    let g = wire(None, None, false).await.unwrap();
    assert!(stands(&g, tool).is_empty());
    let g = wire(None, None, true).await.unwrap();
    assert_eq!(stands(&g, tool), at("raw_lead", Side::Input));
}

/// The agents' tools name the module whose work they do.
#[test]
fn an_agents_tool_names_the_module_it_works() {
    for (tool, module) in [
        ("jeeta_content_area_claim", Some("content")),
        ("jeeta_studio_material_analysis_claim", Some("materials")),
        ("jeeta_studio_olays_list", Some("materials")),
        ("jeeta_social_version_schedule", Some("social")),
        ("jeeta_studio_post_requests", Some("ideas")),
        ("jeeta_studio_post_render", Some("content")),
        ("jeeta_strategy_note_file", None),
        ("jeeta_strategy_frame_apply", Some("strategy")),
        ("jeeta_prospects_create", Some("prospects")),
        ("jeeta_research_tasks_claim", Some("prospects")),
        ("jeeta_work_checkin", None),
        ("jeeta_agents_whoami", None),
    ] {
        assert_eq!(flow::tool_module(tool), module, "{tool}");
    }
}

/// A type changes only by addition, so a thing that had two names keeps both: whichever a module
/// writes, the others are filled, and one written against the older name goes on working.
#[tokio::test]
async fn a_record_is_read_under_the_older_name_of_a_field_too() {
    let w = world().await;
    install(
        &w,
        "radar",
        Some(custom("radar", &[], &["trend", "engagement"])),
    )
    .await;
    let mut trend = emit_input("radar", "trend", "t-1");
    trend.data = Some(json!({"topic": "figür", "url": "https://a.example/t"}));
    let mut said = emit_input("radar", "engagement", "e-1");
    said.data = Some(json!({"type": "review", "platform": "Trustpilot"}));
    // One put down before both names were filled is the same record when it is sent again.
    let mut before = emit_input("radar", "engagement", "e-0");
    before.data = Some(json!({"type": "review", "platform": "Trustpilot"}));
    let mut repos = w.deps.uow.tenant(w.owner.workspace_id).await.unwrap();
    repos
        .flow()
        .insert_record(&jt_app::ports::flow::FlowRecordRow {
            id: uuid::Uuid::from_u128(7),
            kind: "engagement".into(),
            producer: "radar".into(),
            title: before.title.clone(),
            summary: before.summary.clone(),
            link: before.link.clone(),
            data: before.data.clone().unwrap(),
            inputs: vec![],
            request_key: "e-0".into(),
            created_by: w.owner.actor.clone(),
            created_at: FIXED_NOW,
        })
        .await
        .unwrap();
    repos.commit().await.unwrap();
    let again = flow::emit(&w.deps, &w.owner, before).await.unwrap();
    assert!(!again.created);
    let mut data = Vec::new();
    for input in [trend, said] {
        data.push(
            flow::emit(&w.deps, &w.owner, input)
                .await
                .unwrap()
                .record
                .data,
        );
    }
    assert_eq!(data[0]["source_url"], "https://a.example/t");
    assert_eq!(data[1]["channel"], "Trustpilot");
}

#[tokio::test]
async fn what_moves_has_a_format_the_gate_keeps_and_any_module_may_listen() {
    let w = world().await;
    install(&w, "content", None).await;
    // An own module brings a kind of its own with its format: a photo with its file and size.
    let mut camera = custom("camera", &[], &["photo"]);
    camera.formats = vec![modules_format(
        "photo",
        &[
            ("material_id", "text", true),
            ("mime", "text", true),
            ("width", "number", false),
        ],
    )];
    install(&w, "camera", Some(camera)).await;
    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    let photo = g.kinds.iter().find(|k| k.key == "photo").unwrap();
    assert_eq!(photo.fields.len(), 3);
    let material = g.kinds.iter().find(|k| k.key == "material").unwrap();
    assert!(
        material
            .fields
            .iter()
            .any(|f| f.name == "material_id" && f.required)
    );

    // The gate: a record that does not fit is refused with every wrong field.
    let mut bad = emit_input("camera", "photo", "p-1");
    bad.data = Some(json!({"mime": 3, "width": "wide"}));
    let e = flow::emit(&w.deps, &w.owner, bad).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(
        e.details["wrong"],
        json!([
            "material_id: required",
            "mime: must be text",
            "width: must be number"
        ])
    );
    let mut good = emit_input("camera", "photo", "p-2");
    good.data = Some(json!({"material_id": "m-1", "mime": "image/jpeg", "width": 1080}));
    flow::emit(&w.deps, &w.owner, good).await.unwrap();

    // The photo carries what the studio's materials require: it may feed the studio.
    let g = flow::wire(
        &w.deps,
        &w.owner,
        wire("camera", "content", true, Some("photo")),
    )
    .await
    .unwrap();
    assert!(
        g.edges
            .iter()
            .any(|e| e.from == "camera" && e.to == "content" && e.kind == "photo")
    );

    // A note with no format may feed it too (spec #677): what is no material waits for whoever
    // works the studio.
    install(&w, "notebook", Some(custom("notebook", &[], &["note"]))).await;
    let g = flow::wire(
        &w.deps,
        &w.owner,
        wire("notebook", "content", true, Some("note")),
    )
    .await
    .unwrap();
    assert!(
        g.edges
            .iter()
            .any(|e| e.from == "notebook" && e.to == "content")
    );

    // Two modules that bring one kind must mean the same by it.
    let mut other = custom("camera2", &[], &["photo"]);
    other.formats = vec![modules_format("photo", &[("url", "text", true)])];
    let e = modules::install(
        &w.deps,
        &w.owner,
        "camera2",
        InstallInput {
            blueprint: Some(other),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    // Jeeta's own kinds keep their format.
    let mut own = custom("cheat", &[], &["material"]);
    own.formats = vec![modules_format("material", &[("x", "text", true)])];
    assert!(
        modules::install(
            &w.deps,
            &w.owner,
            "cheat",
            InstallInput {
                blueprint: Some(own)
            }
        )
        .await
        .is_err()
    );
}

fn modules_format(kind: &str, fields: &[(&str, &str, bool)]) -> jt_app::usecases::formats::Format {
    serde_json::from_value(json!({
        "kind": kind,
        "fields": fields.iter().map(|(n, t, r)| json!({"name": n, "type": t, "required": r})).collect::<Vec<_>>(),
    }))
    .unwrap()
}

fn wire(from: &str, to: &str, connected: bool, kind: Option<&str>) -> flow::WireInput {
    flow::WireInput {
        from: from.into(),
        to: to.into(),
        connected,
        kind: kind.map(str::to_owned),
        seat: false,
        side: None,
    }
}

/// Advertising reads its inputs from whatever the map connects to it, not from the calendar by
/// name: an own module whose records are posts feeds it, its contract names the fields of each
/// kind it takes, and taking the link off stops it.
#[tokio::test]
async fn a_builtin_module_reads_what_its_connections_bring_whoever_brings_it() {
    use jt_app::usecases::flow_context::{self, ContextInput};
    let w = world().await;
    install(&w, "social", None).await;
    install(&w, "ads", None).await;
    install(&w, "reels", Some(custom("reels", &[], &["post"]))).await;
    let ads_context = || async {
        flow_context::module_context(
            &w.deps,
            &w.owner,
            ContextInput {
                module_id: "ads".into(),
                tools: Some(false),
            },
        )
        .await
        .unwrap()
    };

    // The calendar's link to advertising is read by connection: a person may take it off.
    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    let edge = |from: &str, kind: &str| {
        g.edges
            .iter()
            .find(|e| e.from == from && e.to == "ads" && e.kind == kind)
            .cloned()
    };
    let calendar = edge("social", "post").expect("the calendar feeds advertising");
    assert!(!calendar.native, "{calendar:?}");
    assert!(edge("reels", "post").is_some());

    let mut post = emit_input("reels", "post", "reel-1");
    post.title = "Kısa video".into();
    post.data = Some(json!({"external_id":"reel-1"}));
    flow::emit(&w.deps, &w.owner, post).await.unwrap();

    let c = ads_context().await;
    let titles: Vec<&str> = c.arrived.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["Kısa video"]);
    let post_format = c.formats.iter().find(|f| f.kind == "post").unwrap();
    assert!(
        post_format
            .fields
            .iter()
            .any(|f| f.name == "external_id" && f.required)
    );

    // Taken off the map, the module brings advertising nothing.
    flow::wire(&w.deps, &w.owner, wire("reels", "ads", false, None))
        .await
        .unwrap();
    assert!(ads_context().await.arrived.is_empty());
}

/// What a Jeeta module says it gives, it really puts down: every kind a builtin module declares
/// it produces is one its code writes as a record (`flow::RECORDED`), so nothing on the map
/// promises an output that never comes.
#[test]
fn every_output_a_builtin_module_declares_is_really_written() {
    let mut never = Vec::new();
    for m in modules::catalog() {
        for k in &m.produces {
            if !flow::RECORDED.contains(&(m.id.as_str(), k.as_str())) {
                never.push(format!("{} → {k}", m.id));
            }
        }
    }
    assert!(never.is_empty(), "declared but never written: {never:?}");
}

/// Every line between Jeeta's own modules can be taken off the map.
#[tokio::test]
async fn every_builtin_path_can_be_taken_off() {
    let w = world().await;
    for id in [
        "content",
        "social",
        "ads",
        "results",
        "ideas",
        "inbox",
        "prospects",
        "outreach",
        "calls",
        "materials",
        "sales",
    ] {
        install(&w, id, None).await;
    }
    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    // Every line between Jeeta's own modules can be taken off: the knowledge base's to each
    // module included.
    let lines: BTreeSet<_> = g.edges.iter().map(|e| (&e.from, &e.to)).collect();
    assert!(lines.len() > 20, "{lines:?}");
    for (from, to) in lines {
        flow::wire(&w.deps, &w.owner, wire(from, to, false, None))
            .await
            .unwrap();
    }
    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    assert!(g.edges.is_empty(), "{:?}", g.edges);
}

/// What a module takes may come by hand (owner 2026-12-22): a person or an agent gives it the
/// record no module beside it makes, in the kind's own format, and it waits in its work.
#[tokio::test]
async fn a_record_given_by_hand_waits_for_the_module_that_takes_it() {
    let w = world().await;
    install(&w, "ideas", None).await;
    let e = flow::give(&w.deps, &w.owner, emit_input("ideas", "lead", "g-0"))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(e.details["field"], "kind");
    let given = flow::give(&w.deps, &w.owner, emit_input("ideas", "trend", "g-1"))
        .await
        .unwrap();
    assert!(given.created);
    assert_eq!(given.consumers, vec!["ideas".to_owned()]);
    let again = flow::give(&w.deps, &w.owner, emit_input("ideas", "trend", "g-1"))
        .await
        .unwrap();
    assert!(!again.created);
    let waiting = flow::records(
        &w.deps,
        &w.owner,
        RecordsInput {
            module_id: "ideas".into(),
            view: RecordsView::Inbox,
            limit: None,
            topic: None,
        },
    )
    .await
    .unwrap()
    .records;
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].id, given.record.id);
    // Not to a module that is not there.
    let e = flow::give(&w.deps, &w.owner, emit_input("content", "idea", "g-2"))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::ModuleNotInstalled);
}

/// Two modules may share several topics; one is taken off, and put back, without the others.
#[tokio::test]
async fn one_topic_of_a_line_comes_off_alone() {
    let w = world().await;
    install(&w, "ads", None).await;
    install(&w, "social", None).await;
    let has = |g: &flow::GraphOut, kind: &str| {
        g.edges
            .iter()
            .any(|e| e.from == "social" && e.to == "ads" && e.kind == kind)
    };
    let set = async |connected: bool, kind: Option<&str>| {
        flow::wire(&w.deps, &w.owner, wire("social", "ads", connected, kind))
            .await
            .unwrap()
    };
    let g = set(false, Some("post")).await;
    assert!(!has(&g, "post") && has(&g, "result"));
    assert_eq!(g.cuts[0].topic.as_deref(), Some("post"));
    let g = set(true, Some("post")).await;
    assert!(has(&g, "post") && has(&g, "result") && g.cuts.is_empty());

    // The last one takes the line off whole; put back by name, what was off before stays off.
    set(false, Some("post")).await;
    let g = set(false, Some("result")).await;
    assert!(!has(&g, "post") && !has(&g, "result"));
    let g = set(true, Some("result")).await;
    assert!(!has(&g, "post") && has(&g, "result"));
    let g = set(true, None).await;
    assert!(has(&g, "post") && g.cuts.is_empty());
}
