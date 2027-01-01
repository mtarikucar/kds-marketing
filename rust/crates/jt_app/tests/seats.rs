//! A module as a unit an agent sits in (`jt_app::usecases::seats`): every tool belongs to a module
//! or is shared or the workspace's own; a person seats an agent, or a source, in a module's worker
//! place on the map; a seated agent is told its modules' contract and sees their work only. Nothing
//! here names an agent kind or a source kind: any module, any holder.
use std::sync::Arc;

use jt_app::catalog::CATALOG;
use jt_app::ctx::Ctx;
use jt_app::error::ErrorCode;
use jt_app::usecases::agents::{self, ClientInfo};
use jt_app::usecases::api_keys::{self, CreateKey};
use jt_app::usecases::flow::{self, EmitInput, WireInput};
use jt_app::usecases::flow_context::{self, ContextInput};
use jt_app::usecases::modules::{self, Blueprint, InstallInput};
use jt_app::usecases::seats;
use jt_app::usecases::work::{self, WorkKind};
use jt_app::usecases::{
    Deps,
    auth::{self, RegisterInput},
};
use jt_capability::{Capability, CapabilityId, NewCapability};
use jt_tenancy::ApiKeyId;
use jt_testkit::fakes::{FIXED_NOW, FixedTokenGen, InMemoryUow, deps};
use time::Duration;

struct World {
    deps: Deps,
    owner: Ctx,
    source: CapabilityId,
}

fn custom(id: &str, consumes: &[&str], produces: &[&str]) -> Blueprint {
    Blueprint {
        id: id.into(),
        name: format!("Modül {id}"),
        description: format!("{id} işini yapar."),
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

async fn world() -> World {
    let uow = InMemoryUow::new();
    let d = Deps {
        tokens: Arc::new(FixedTokenGen::new([
            "aaaa",
            "a1",
            "keyaaaaaaaaaaaaaaaaaaaaaaaaaaaa1",
            "keyaaaaaaaaaaaaaaaaaaaaaaaaaaaa2",
            "keyaaaaaaaaaaaaaaaaaaaaaaaaaaaa3",
            "keyaaaaaaaaaaaaaaaaaaaaaaaaaaaa4",
            "keyaaaaaaaaaaaaaaaaaaaaaaaaaaaa5",
            "keyaaaaaaaaaaaaaaaaaaaaaaaaaaaa6",
        ])),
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
    for (id, bp) in [
        ("finder", custom("finder", &[], &["lead"])),
        ("taker", custom("taker", &["lead"], &[])),
    ] {
        modules::install(
            &d,
            &owner,
            id,
            InstallInput {
                blueprint: Some(bp),
            },
        )
        .await
        .unwrap();
    }
    let cap = Capability::new(
        CapabilityId::new_v7(),
        owner.workspace_id,
        NewCapability {
            kind_key: "other".into(),
            key_detail: Some("bir-api".into()),
            name: "Bir API".into(),
            description: "Herhangi bir API.".into(),
            ..Default::default()
        },
        FIXED_NOW - Duration::days(2),
    )
    .unwrap();
    let source = cap.id;
    let mut repos = d.uow.tenant(owner.workspace_id).await.unwrap();
    repos.capabilities().insert(cap, None).await.unwrap();
    repos.commit().await.unwrap();
    World {
        deps: d,
        owner,
        source,
    }
}

/// An agent of the owner, through a new key, connected now: its key and its context.
async fn agent(w: &World, name: &str) -> (ApiKeyId, Ctx) {
    let key = api_keys::create(
        &w.deps,
        &w.owner,
        CreateKey {
            name: name.into(),
            scopes: vec!["workspace.read".into(), "flow.work".into()],
        },
    )
    .await
    .unwrap();
    let principal = api_keys::authenticate(&w.deps, &key.plaintext)
        .await
        .unwrap();
    let connection = agents::register_initialize(
        &w.deps,
        &principal,
        ClientInfo {
            name: name.into(),
            version: "1.0".into(),
            protocol_version: "2025-06-18".into(),
        },
        FIXED_NOW,
    )
    .await
    .unwrap();
    (
        key.id,
        api_keys::ctx_for_agent(&principal, connection, FIXED_NOW),
    )
}

async fn wire(w: &World, from: String, to: &str, connected: bool, seat: bool) -> flow::GraphOut {
    flow::wire(
        &w.deps,
        &w.owner,
        WireInput {
            from,
            to: to.into(),
            connected,
            kind: None,
            seat,
            side: None,
        },
    )
    .await
    .unwrap()
}

fn inbox_modules(items: &[work::WorkItem]) -> Vec<String> {
    items
        .iter()
        .filter_map(|i| match &i.kind {
            WorkKind::FlowInbox { module_id, .. } => Some(module_id.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn every_tool_belongs_to_a_module_or_is_shared_or_the_workspaces_own() {
    let admin = |t: &str| {
        seats::ADMIN_TOOLS
            .iter()
            .any(|p| match p.strip_suffix('*') {
                Some(prefix) => t.starts_with(prefix),
                None => *p == t,
            })
    };
    for tool in CATALOG.iter().filter_map(|uc| uc.mcp_tool) {
        assert!(
            seats::SHARED_TOOLS.contains(&tool)
                || admin(tool)
                || !seats::modules_of_tool(tool).is_empty(),
            "`{tool}` belongs to no module: add it to seats::MODULE_TOOLS, SHARED_TOOLS or ADMIN_TOOLS"
        );
    }
    for tool in seats::SHARED_TOOLS {
        assert!(
            seats::canonical(tool).is_some(),
            "shared `{tool}` is no tool"
        );
    }
    // A client's underscore spelling reads the same.
    assert_eq!(
        seats::modules_of_tool("jeeta_studio_material_analysis_claim"),
        vec!["materials", "content", "social", "ads"]
    );
    assert!(
        seats::tools_of_module("materials").contains(&"jeeta_studio_material_production_complete")
    );
    assert!(seats::lists(&["materials".into()], "jeeta_agent_seat"));
    assert!(!seats::lists(
        &["materials".into()],
        "jeeta_ads_campaign_propose"
    ));
    // Who filled in an ad's form is reached from advertising itself, with no inbox installed.
    assert!(seats::modules_of_tool("jeeta_inbox_people_get").contains(&"ads"));
}

#[tokio::test]
async fn a_seated_agent_reads_its_modules_contract_and_sees_their_work_only() {
    let w = world().await;
    let (key_a, a) = agent(&w, "codex").await;
    let (_, b) = agent(&w, "claude").await;
    flow::emit(
        &w.deps,
        &w.owner,
        EmitInput {
            module_id: "finder".into(),
            kind: "lead".into(),
            title: "Bir aday".into(),
            summary: String::new(),
            link: None,
            data: Some(serde_json::json!({"name": "Atölye Kaya"})),
            inputs: vec![],
            request_key: "one".into(),
        },
    )
    .await
    .unwrap();

    // Seated nowhere: every module's work, and the modules to be seated on.
    let pending = work::pending(&w.deps, &a).await.unwrap();
    assert_eq!(inbox_modules(&pending.items), vec!["taker".to_owned()]);
    let seat = seats::seat(&w.deps, &a).await.unwrap();
    assert!(!seat.seated);
    assert!(seat.modules.iter().any(|m| m.id == "taker"));

    // The person seats agent A on the finder: the map draws it there.
    let holder = format!("agent:{}", key_a.as_uuid());
    let g = wire(&w, holder.clone(), "finder", true, false).await;
    let node = g.nodes.iter().find(|n| n.id == "finder").unwrap();
    assert_eq!(node.seat, vec![holder.clone()]);
    let worker = g.workers.iter().find(|x| x.id == holder).unwrap();
    assert_eq!(worker.seats, vec!["finder".to_owned()]);

    // A reads its contract and sees the finder's work only; B, seated nowhere, still sees all.
    let seat = seats::seat(&w.deps, &a).await.unwrap();
    assert!(seat.seated);
    assert_eq!(seat.seats.len(), 1);
    assert_eq!(seat.seats[0].context.module.id, "finder");
    assert_eq!(
        seat.seats[0].steps,
        vec!["Oku".to_owned(), "Üret".to_owned()]
    );
    assert_eq!(
        seat.seats[0].context.outputs[0].to,
        vec!["taker".to_owned()]
    );
    assert!(inbox_modules(&work::pending(&w.deps, &a).await.unwrap().items).is_empty());

    // The module's own screen shows the person the very contract A reads, and who sits there.
    let screen = seats::module_seat(&w.deps, &w.owner, "finder")
        .await
        .unwrap();
    assert_eq!(screen.seat.steps, seat.seats[0].steps);
    assert_eq!(screen.seat.tools, seat.seats[0].tools);
    assert_eq!(
        serde_json::to_value(&screen.seat.context).unwrap(),
        serde_json::to_value(&seat.seats[0].context).unwrap()
    );
    assert_eq!(screen.holders.len(), 1);
    assert_eq!(screen.holders[0].id, holder);
    assert_eq!(screen.holders[0].name, "codex");
    assert_eq!(screen.holders[0].kind, "agent");
    assert_eq!(
        inbox_modules(&work::pending(&w.deps, &b).await.unwrap().items),
        vec!["taker".to_owned()]
    );
    // The finder is A's now: B may not work it.
    let err = flow_context::module_context(
        &w.deps,
        &b,
        ContextInput {
            module_id: "finder".into(),
            tools: Some(false),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::Forbidden);
    let text = seats::instructions(&w.deps, w.owner.workspace_id, key_a)
        .await
        .unwrap();
    assert!(text.contains("Modül finder"), "{text}");
    assert!(text.contains("jeeta_agent_seat"), "{text}");

    // Taken out, A is seated nowhere again.
    wire(&w, holder, "finder", false, false).await;
    assert!(!seats::seat(&w.deps, &a).await.unwrap().seated);
    assert_eq!(
        inbox_modules(&work::pending(&w.deps, &a).await.unwrap().items),
        vec!["taker".to_owned()]
    );
}

/// The same agent asking `days` later.
fn later(ctx: &Ctx, days: i64) -> Ctx {
    let mut ctx = ctx.clone();
    ctx.now = FIXED_NOW + Duration::days(days);
    ctx
}

/// Figurunica, 20 to 25 December 2026: an agent seated for a trial never came back, and the
/// module's work waited for it while the workspace's daily agent was told there was none.
#[tokio::test]
async fn work_of_a_seated_agent_that_stopped_coming_is_offered_to_others() {
    let w = world().await;
    let (key_a, a) = agent(&w, "trial").await;
    let (_, b) = agent(&w, "daily").await;
    flow::emit(
        &w.deps,
        &w.owner,
        EmitInput {
            module_id: "finder".into(),
            kind: "lead".into(),
            title: "Bir aday".into(),
            summary: String::new(),
            link: None,
            data: Some(serde_json::json!({"name": "Atölye Kaya"})),
            inputs: vec![],
            request_key: "one".into(),
        },
    )
    .await
    .unwrap();
    let holder = format!("agent:{}", key_a.as_uuid());
    wire(&w, holder.clone(), "taker", true, false).await;
    let sees = async |ctx: Ctx| inbox_modules(&work::pending(&w.deps, &ctx).await.unwrap().items);
    let reads = async |ctx: Ctx| {
        flow_context::module_context(
            &w.deps,
            &ctx,
            ContextInput {
                module_id: "taker".into(),
                tools: Some(false),
            },
        )
        .await
        .map(|_| ())
        .map_err(|e| e.code)
    };

    // While the seated agent comes, the work is its alone.
    assert!(sees(later(&b, 1)).await.is_empty());
    assert_eq!(reads(later(&b, 1)).await, Err(ErrorCode::Forbidden));
    assert_eq!(sees(later(&a, 1)).await, vec!["taker".to_owned()]);

    // Unseen for longer than an agent may stay away: another takes the work, the seat stays.
    assert_eq!(sees(later(&b, 5)).await, vec!["taker".to_owned()]);
    assert_eq!(reads(later(&b, 5)).await, Ok(()));
    let g = flow::graph(&w.deps, &later(&w.owner, 5)).await.unwrap();
    let node = g.nodes.iter().find(|n| n.id == "taker").unwrap();
    assert_eq!(node.seat, vec![holder]);
}

#[tokio::test]
async fn a_source_takes_a_worker_place_the_same_way() {
    let w = world().await;
    let holder = format!("src:{}", w.source.0);
    let g = wire(&w, holder.clone(), "taker", true, true).await;
    assert_eq!(
        g.nodes.iter().find(|n| n.id == "taker").unwrap().seat,
        vec![holder.clone()]
    );
    let s = g
        .sources
        .iter()
        .find(|s| s.capability_id == w.source)
        .unwrap();
    assert_eq!(s.seats, vec!["taker".to_owned()]);
    // Attaching it (no seat) is another thing: it is not seated by that.
    assert!(!s.linked.contains(&"taker".to_owned()));
    let g = wire(&w, holder, "taker", false, true).await;
    assert!(
        g.nodes
            .iter()
            .find(|n| n.id == "taker")
            .unwrap()
            .seat
            .is_empty()
    );
}

#[tokio::test]
async fn the_map_says_when_an_agent_last_worked_in_each_module() {
    let w = world().await;
    modules::install(
        &w.deps,
        &w.owner,
        "prospects",
        InstallInput { blueprint: None },
    )
    .await
    .unwrap();
    let (key, ctx) = agent(&w, "claude").await;
    for (tool, ago) in [
        ("jeeta_prospects_list", Duration::hours(5)),
        ("jeeta_prospects_create", Duration::hours(2)),
        // Every agent's own: the work of no module.
        ("jeeta_work_checkin", Duration::minutes(1)),
        // The work of a module that is not installed.
        ("jeeta_design_list", Duration::hours(1)),
    ] {
        let at = Ctx {
            now: FIXED_NOW - ago,
            ..ctx.clone()
        };
        let call = agents::ToolCall {
            tool,
            module: None,
            owner: None,
            risk: None,
            ok: true,
            duration_ms: 1,
            error_code: None,
            refused_for: vec![],
        };
        agents::record_tool_call(&w.deps, &at, call).await.unwrap();
    }
    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    let id = format!("agent:{}", key.as_uuid());
    let worker = g.workers.iter().find(|x| x.id == id).unwrap();
    assert_eq!(
        worker.worked,
        vec![flow::Worked {
            module: "prospects".into(),
            at: FIXED_NOW - Duration::hours(2),
        }]
    );
}

#[tokio::test]
async fn a_call_that_names_its_module_is_that_modules_work() {
    let args = |m: &str| serde_json::json!({ "module_id": m });
    assert_eq!(
        seats::called_for("jeeta_flow_records", None, &args("kargo")).as_deref(),
        Some("kargo")
    );
    // On a module's own address every call is for it, whatever it names.
    assert_eq!(
        seats::called_for("jeeta_inbox_send", Some("replies"), &args("inbox")).as_deref(),
        Some("replies")
    );
    // Installing or giving to a module is not working in it.
    for tool in ["jeeta_modules_install", "jeeta_flow_give"] {
        assert_eq!(seats::called_for(tool, None, &args("kargo")), None);
    }

    let w = world().await;
    for id in ["prospects", "design"] {
        modules::install(&w.deps, &w.owner, id, InstallInput { blueprint: None })
            .await
            .unwrap();
    }
    let (key, ctx) = agent(&w, "claude").await;
    let call = agents::ToolCall {
        tool: "jeeta_flow_emit",
        module: Some("design"),
        owner: None,
        risk: None,
        ok: true,
        duration_ms: 1,
        error_code: None,
        refused_for: vec![],
    };
    agents::record_tool_call(&w.deps, &ctx, call).await.unwrap();
    let g = flow::graph(&w.deps, &w.owner).await.unwrap();
    let id = format!("agent:{}", key.as_uuid());
    let worker = g.workers.iter().find(|x| x.id == id).unwrap();
    assert_eq!(worker.feeds, vec!["design".to_owned()]);
    assert_eq!(worker.worked[0].module, "design");
}

/// The live view shows an agent in the module it worked in the last hour, not where it was before.
#[tokio::test]
async fn an_agent_is_at_work_where_it_called_in_the_last_hour() {
    use jt_app::usecases::flow_live::{self, LiveInput};
    let w = world().await;
    let blueprint = InstallInput { blueprint: None };
    modules::install(&w.deps, &w.owner, "prospects", blueprint)
        .await
        .unwrap();
    let (key, ctx) = agent(&w, "claude").await;
    for (module, ago) in [
        ("taker", Duration::hours(3)),
        ("prospects", Duration::minutes(20)),
        ("prospects", Duration::minutes(10)),
    ] {
        let at = Ctx {
            now: FIXED_NOW - ago,
            ..ctx.clone()
        };
        let call = agents::ToolCall {
            tool: "jeeta_flow_emit",
            module: Some(module),
            owner: None,
            risk: None,
            ok: true,
            duration_ms: 1,
            error_code: None,
            refused_for: vec![],
        };
        agents::record_tool_call(&w.deps, &at, call).await.unwrap();
    }
    let of = |module: &str| LiveInput {
        module_id: Some(module.into()),
        ..LiveInput::default()
    };
    let live = async |input| {
        flow_live::live(&w.deps, &w.owner, input)
            .await
            .unwrap()
            .agents
    };
    let working = live(LiveInput::default()).await;
    assert_eq!(
        working,
        vec![flow_live::AtWork {
            agent: format!("agent-{}", key.as_uuid()),
            name: "claude".into(),
            module_id: Some("prospects".into()),
            calls: 2,
            last_at: FIXED_NOW - Duration::minutes(10),
        }]
    );
    assert_eq!(live(of("prospects")).await, working);
    assert!(live(of("taker")).await.is_empty());
}
