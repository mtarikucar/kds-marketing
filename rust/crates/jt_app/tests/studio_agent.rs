//! The content studio's agent surface (design 2026-11-29 "İçerik üretim stüdyosu" §10, §14.1):
//! reading a production (`content.studio_get`), the edit's plan and commands by either actor,
//! registering renders with their head checks and compositions, the runs and the declared
//! models, the gates the person's state sets, the delivery's checks, and `work.pending`.
#[path = "support/studio_acceptance.rs"]
mod acceptance;
use acceptance::{publishing_world, world::World};
use base64::Engine;
use jt_app::{
    ctx::Ctx,
    error::{AppError, ErrorCode},
    ports::{AgentConnectionRow, UnitOfWork, files::StoredFile, production_projects::*},
    usecases::{
        content::{self, studio},
        studio::{files, projects},
        work::{self, WorkKind},
    },
};
use jt_ledger::Actor;
use jt_studio::Material;
use jt_studio::edit::{JobKind, StudioMode};
use jt_tenancy::{AgentConnectionId, UserId};
use serde_json::{Value, json};
use uuid::Uuid;

fn input<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}

fn reason(e: &AppError) -> &str {
    e.details["reason"].as_str().unwrap_or_default()
}

/// An agent of the world's owner, its connection registered under a key of its own.
async fn agent(w: &World) -> Ctx {
    let Actor::Human { user_id } = w.ctx.actor else {
        panic!()
    };
    let key = jt_testkit::studio_edit_contract::api_key(&w.uow, w.f.ws, user_id).await;
    let mut t = w.uow.tenant(w.f.ws).await.unwrap();
    let (connection_id, _) = t
        .agent_connections()
        .upsert_on_initialize(AgentConnectionRow {
            id: AgentConnectionId::new_v7(),
            workspace_id: w.f.ws,
            api_key_id: key,
            client_name: format!("agent-{}", Uuid::now_v7()),
            client_version: "1".into(),
            protocol_version: "2025-06-18".into(),
            first_seen_at: w.ctx.now,
            last_seen_at: w.ctx.now,
            tool_calls: 0,
        })
        .await
        .unwrap();
    t.commit().await.unwrap();
    Ctx {
        actor: Actor::Agent {
            user_id,
            connection_id,
        },
        agent_connection_id: Some(connection_id),
        ..w.ctx.clone()
    }
}

fn person(w: &World) -> UserId {
    let Actor::Human { user_id } = w.ctx.actor else {
        panic!()
    };
    user_id
}

fn mp4_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = ((payload.len() + 8) as u32).to_be_bytes().to_vec();
    out.extend_from_slice(kind);
    out.extend_from_slice(payload);
    out
}

/// An MP4 of `w` × `h` lasting `ms`, its `moov` first when `fast`.
fn mp4(w: u32, h: u32, ms: u32, fast: bool) -> Vec<u8> {
    let mut mvhd = vec![0u8; 100];
    mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
    mvhd[16..20].copy_from_slice(&ms.to_be_bytes());
    let mut tkhd = vec![0u8; 84];
    for (n, at) in [0usize, 16].iter().enumerate() {
        let _ = n;
        tkhd[40 + at..44 + at].copy_from_slice(&0x10000i32.to_be_bytes());
    }
    tkhd[72..76].copy_from_slice(&0x4000_0000u32.to_be_bytes());
    tkhd[76..80].copy_from_slice(&(w << 16).to_be_bytes());
    tkhd[80..84].copy_from_slice(&(h << 16).to_be_bytes());
    let mut hdlr = vec![0u8; 24];
    hdlr[8..12].copy_from_slice(b"vide");
    let trak = mp4_box(
        b"trak",
        &[
            mp4_box(b"tkhd", &tkhd),
            mp4_box(b"mdia", &mp4_box(b"hdlr", &hdlr)),
        ]
        .concat(),
    );
    let moov = mp4_box(b"moov", &[mp4_box(b"mvhd", &mvhd), trak].concat());
    let ftyp = mp4_box(b"ftyp", b"isom\0\0\x02\0isomiso2avc1mp41");
    let mdat = mp4_box(b"mdat", &[0u8; 64]);
    if fast {
        [ftyp, moov, mdat].concat()
    } else {
        [ftyp, mdat, moov].concat()
    }
}

/// A PNG of `w` × `h` (its signature and `IHDR`).
fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend_from_slice(&13u32.to_be_bytes());
    out.extend_from_slice(b"IHDR");
    out.extend_from_slice(&w.to_be_bytes());
    out.extend_from_slice(&h.to_be_bytes());
    out.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    out
}

async fn upload(w: &World, name: &str, mime: &str, bytes: &[u8]) -> StoredFile {
    files::file_upload(
        &w.d,
        &w.ctx,
        input(
            json!({"request_key": format!("up-{}", Uuid::now_v7()), "filename": name,
            "mime": mime, "content": {"kind": "bytes_base64",
            "data": base64::engine::general_purpose::STANDARD.encode(bytes)}}),
        ),
    )
    .await
    .unwrap()
}

/// A shareable video source of `ms` of the olay `olay`.
async fn video_source(w: &World, olay: &jt_studio::Olay, ms: u32) -> Material {
    let file = upload(w, "clip.mp4", "video/mp4", &mp4(1920, 1080, ms, true)).await;
    let mut m = jt_testkit::studio_contract::eligible_material(olay, file.id);
    m.mime = "video/mp4".into();
    let mut t = w.uow.tenant(w.f.ws).await.unwrap();
    t.studio_materials()
        .insert_material(m.clone())
        .await
        .unwrap();
    t.commit().await.unwrap();
    m
}

async fn olay(w: &World) -> jt_studio::Olay {
    let o = jt_testkit::studio_contract::confirmed_olay(w.f.ws);
    let mut t = w.uow.tenant(w.f.ws).await.unwrap();
    t.studio_materials().insert_olay(o.clone()).await.unwrap();
    t.commit().await.unwrap();
    o
}

/// An area holding `sources`.
async fn area(w: &World, key: &str, sources: &[&Material]) -> ProductionProject {
    let p = projects::project_create(
        &w.d,
        &w.ctx,
        input(json!({"request_key": key, "brief": "Show our workshop"})),
    )
    .await
    .unwrap();
    projects::project_materials(
        &w.d,
        &w.ctx,
        input(json!({"project_id": p.id, "expected_revision": p.revision,
            "add": sources.iter().map(|m| m.id).collect::<Vec<_>>()})),
    )
    .await
    .unwrap()
}

async fn claim(w: &World, a: &Ctx, p: &ProductionProject) -> content::areas::ClaimOut {
    content::area_claim(
        &w.d,
        a,
        input(json!({"project_id": p.id, "expected_revision": p.revision})),
    )
    .await
    .unwrap()
}

async fn progress(
    w: &World,
    a: &Ctx,
    p: Uuid,
    token: &str,
    step: u8,
    extra: Value,
) -> Result<content::areas::ProgressOut, AppError> {
    let mut v = json!({"project_id": p, "claim_token": token, "step": step, "note": "Working"});
    for (k, x) in extra.as_object().cloned().unwrap_or_default() {
        v[k] = x;
    }
    content::area_progress(&w.d, a, input(v)).await
}

async fn get(w: &World, a: &Ctx, p: Uuid) -> studio::StudioOut {
    studio::studio_get(&w.d, a, input(json!({"project_id": p})))
        .await
        .unwrap()
}

fn plan(p: Uuid, token: &str, key: &str, base: u32, source: &Material, out_ms: u32) -> Value {
    json!({"project_id": p, "claim_token": token, "request_key": key, "expected_base": base,
        "kind": "video", "aspects": ["9x16"],
        "items": [{"id": "c1", "material_id": source.id, "in_ms": 0, "out_ms": out_ms,
                   "label": "Opening"}],
        "captions": [{"id": "k1", "start_ms": 0, "end_ms": 1000, "text": "A first line"}]})
}

async fn run(
    w: &World,
    a: &Ctx,
    p: Uuid,
    token: &str,
    node: &str,
    status: &str,
) -> studio::runs::RunRecordOut {
    studio::run_record(
        &w.d,
        a,
        input(json!({"project_id": p, "claim_token": token,
            "request_key": format!("run-{}", Uuid::now_v7()), "node": node, "status": status,
            "tool": "ffmpeg"})),
    )
    .await
    .unwrap()
}

/// A claimed video area through step 9, its first plan written, the edit, voice and cover runs
/// recorded: what is left is the 9:16 cut.
struct Ready {
    a: Ctx,
    p: Uuid,
    token: String,
    source: Material,
    edit_id: jt_studio::EditId,
}

async fn ready(w: &World, key: &str) -> Ready {
    let o = olay(w).await;
    let source = video_source(w, &o, 10_000).await;
    let p = area(w, key, &[&source]).await;
    let a = agent(w).await;
    let c = claim(w, &a, &p).await;
    let token = c.claim_token.clone();
    for step in 1..=9 {
        let extra = if step == 3 {
            json!({"kind": "video", "aspects": ["9x16"]})
        } else {
            json!({})
        };
        progress(w, &a, p.id, &token, step, extra).await.unwrap();
    }
    let out = studio::edit_plan(
        &w.d,
        &a,
        input(plan(p.id, &token, "plan-1", 0, &source, 4000)),
    )
    .await
    .unwrap();
    for (node, status) in [("edit", "done"), ("voice", "skipped"), ("cover", "skipped")] {
        run(w, &a, p.id, &token, node, status).await;
    }
    Ready {
        a,
        p: p.id,
        token,
        source,
        edit_id: out.edit.edit_id,
    }
}

async fn render(
    w: &World,
    r: &Ready,
    key: &str,
    bytes: &[u8],
    revision: u64,
) -> Result<studio::renders::RenderAddOut, AppError> {
    let file = upload(w, "cut.mp4", "video/mp4", bytes).await;
    studio::render_add(
        &w.d,
        &r.a,
        input(
            json!({"project_id": r.p, "claim_token": r.token, "request_key": key,
            "kind": "cut", "aspect": "9x16", "edit_revision": revision, "file_id": file.id}),
        ),
    )
    .await
}

fn reel(w: &World, material: jt_studio::MaterialId, text: &str) -> Value {
    json!({"format": "reel", "text": text, "material_ids": [material],
           "hypothesis_id": w.f.slot.chain.hypothesis_id})
}

async fn deliver(
    w: &World,
    r: &Ready,
    key: &str,
    versions: Vec<Value>,
) -> Result<content::areas::AreaOut, AppError> {
    content::area_deliver(
        &w.d,
        &r.a,
        input(
            json!({"project_id": r.p, "claim_token": r.token, "request_key": key,
            "summary": "Made the reel", "versions": versions}),
        ),
    )
    .await
}

/// A production nobody touched in the studio reads as legacy, its kind inferred from its source.
#[tokio::test]
async fn a_production_without_a_document_reads_as_before() {
    let (w, _) = publishing_world().await;
    let o = olay(&w).await;
    let source = video_source(&w, &o, 8000).await;
    let p = area(&w, "legacy", &[&source]).await;
    let a = agent(&w).await;
    let s = get(&w, &a, p.id).await;
    assert!(s.legacy);
    assert_eq!(serde_json::to_value(s.kind).unwrap(), "video");
    assert_eq!(serde_json::to_value(s.kind_by).unwrap(), "inferred");
    assert!(s.edit.is_none());
    assert_eq!(s.next.node, "idea");
    // The claim answers the studio too.
    let c = claim(&w, &a, &p).await;
    assert_eq!(c.studio.next.node, "idea");
    assert!(c.studio.runs.is_none());
}

/// The agent's whole flow: steps, plan, runs, a cut, delivery.
#[tokio::test]
async fn a_video_is_planned_rendered_recorded_and_delivered() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "flow").await;
    let s = get(&w, &r.a, r.p).await;
    assert!(!s.legacy);
    assert_eq!(s.next.node, "versions:9x16");
    let edit = s.edit.unwrap();
    assert_eq!(edit.base_number, 1);
    assert_eq!(edit.merged.duration_ms, 4000);
    let out = render(&w, &r, "cut-1", &mp4(1080, 1920, 4000, true), edit.revision)
        .await
        .unwrap();
    assert!(out.fresh && !out.material.reused && !out.material.ai_generated);
    assert!(out.stale_aspects.is_empty());
    // The cut is a composition of the edit's source.
    let m = {
        let mut t = w.uow.tenant(w.f.ws).await.unwrap();
        t.studio_materials()
            .get_material(out.material.material_id)
            .await
            .unwrap()
            .unwrap()
    };
    let c = m.composition.clone().unwrap();
    assert_eq!(c.sources, vec![r.source.id]);
    assert_eq!(serde_json::to_value(&c.role).unwrap(), "studio_cut");
    assert_eq!(c.studio.unwrap().edit_id, r.edit_id);
    assert_eq!(m.binding, r.source.binding);
    let s = get(&w, &r.a, r.p).await;
    assert_eq!(s.next.node, "publish");
    // The same bytes again are the same material.
    let again = render(&w, &r, "cut-2", &mp4(1080, 1920, 4000, true), edit.revision)
        .await
        .unwrap();
    assert!(again.material.reused);
    assert_eq!(again.material.material_id, out.material.material_id);
    deliver(
        &w,
        &r,
        "deliver",
        vec![reel(&w, out.material.material_id, "Our workshop")],
    )
    .await
    .unwrap();
}

/// What `render_add` refuses, by name and cause.
#[tokio::test]
async fn a_render_is_refused_by_cause() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "causes").await;
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    for (n, (bytes, cause)) in [
        (mp4(1920, 1080, 4000, true), "aspect"),
        (mp4(540, 960, 4000, true), "resolution"),
        (mp4(1080, 1920, 5000, true), "duration"),
        (mp4(1080, 1920, 4000, false), "not_fast_start"),
    ]
    .into_iter()
    .enumerate()
    {
        let e = render(&w, &r, &format!("bad-{n}"), &bytes, rev)
            .await
            .unwrap_err();
        assert_eq!(
            (reason(&e), e.details["cause"].as_str()),
            ("render_mismatch", Some(cause))
        );
    }
    let still = upload(&w, "x.png", "image/png", &png(1080, 1920)).await;
    let e = studio::render_add(
        &w.d,
        &r.a,
        input(
            json!({"project_id": r.p, "claim_token": r.token, "request_key": "png",
            "kind": "cut", "aspect": "9x16", "edit_revision": rev, "file_id": still.id}),
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["cause"], "type");
    let e = render(&w, &r, "unknown", &mp4(1080, 1920, 4000, true), 99)
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "render_revision_unknown");
    let file = upload(&w, "w.mp4", "video/mp4", &mp4(1920, 1080, 4000, true)).await;
    let e = studio::render_add(
        &w.d,
        &r.a,
        input(
            json!({"project_id": r.p, "claim_token": r.token, "request_key": "wide",
            "kind": "cut", "aspect": "16x9", "edit_revision": rev, "file_id": file.id}),
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(reason(&e), "aspect_not_in_production");
    // A trim since: the old revision's cut is stale before it is registered.
    studio::edit_command(
        &w.d,
        &r.a,
        input(
            json!({"edit_id": r.edit_id, "expected_revision": rev, "claim_token": r.token,
            "commands": [{"op": "trim", "item": "c1", "out_ms": 3000}]}),
        ),
    )
    .await
    .unwrap();
    let e = render(&w, &r, "old", &mp4(1080, 1920, 4000, true), rev)
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "render_stale");
}

/// The delivery's studio checks: a stale render, a source shown instead of the render, a
/// format the aspect does not fit, a caption the person wrote.
#[tokio::test]
async fn delivery_holds_the_studio_s_rules() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "deliver").await;
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    let cut = render(&w, &r, "cut", &mp4(1080, 1920, 4000, true), rev)
        .await
        .unwrap()
        .material
        .material_id;
    let e = deliver(&w, &r, "src", vec![reel(&w, r.source.id, "Our workshop")])
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "render_missing");
    let feed = json!({"format": "feed_post", "text": "Our workshop", "material_ids": [cut],
                      "hypothesis_id": w.f.slot.chain.hypothesis_id});
    let e = deliver(&w, &r, "feed", vec![feed]).await.unwrap_err();
    assert_eq!(reason(&e), "aspect_not_for_format");
    // A person-written caption is every version's text.
    {
        let mut t = w.uow.tenant(w.f.ws).await.unwrap();
        let mut p = t.studio_projects().get_project(r.p).await.unwrap().unwrap();
        let rev = p.revision;
        p.record_step(AreaStep {
            step: 12,
            note: "Caption".into(),
            at: w.ctx.now,
            output: None,
            material_ids: vec![],
            text: Some("The person's words".into()),
            edited: Some(StepEdit {
                by: person(&w),
                at: w.ctx.now,
            }),
            proposal: None,
            unknown: Default::default(),
        });
        p.revision += 1;
        t.studio_projects()
            .save_project(p, Some(rev))
            .await
            .unwrap();
        t.commit().await.unwrap();
    }
    let e = deliver(&w, &r, "caption", vec![reel(&w, cut, "Other words")])
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "caption_locked");
    // A trim after the render: the render is stale.
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    studio::edit_command(
        &w.d,
        &r.a,
        input(
            json!({"edit_id": r.edit_id, "expected_revision": rev, "claim_token": r.token,
            "commands": [{"op": "trim", "item": "c1", "out_ms": 3500}]}),
        ),
    )
    .await
    .unwrap();
    let e = deliver(&w, &r, "stale", vec![reel(&w, cut, "The person's words")])
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "render_stale");
    // None of these counted as a refused delivery.
    let mut t = w.uow.tenant(w.f.ws).await.unwrap();
    assert_eq!(
        t.studio_projects()
            .get_project(r.p)
            .await
            .unwrap()
            .unwrap()
            .refused,
        0
    );
}

/// A person's command needs no claim and locks the field; the agent's is refused on it and its
/// plan keeps the person's value aside.
#[tokio::test]
async fn the_person_s_change_is_a_lock() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "lock").await;
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    let out = studio::edit_command(
        &w.d,
        &w.ctx,
        input(json!({"edit_id": r.edit_id, "expected_revision": rev,
            "commands": [{"op": "trim", "item": "c1", "out_ms": 3000,
                          "expect": {"in_ms": 0, "out_ms": 4000}}]})),
    )
    .await
    .unwrap();
    assert_eq!(out.applied, 1);
    assert_eq!(out.edit.overrides.len(), 1);
    // The person's hand change counts as approved, at its new output.
    let s = get(&w, &r.a, r.p).await;
    assert!(
        s.nodes
            .iter()
            .any(|n| n.id == "edit" && n.approved && n.locked)
    );
    let e = studio::edit_command(
        &w.d,
        &r.a,
        input(
            json!({"edit_id": r.edit_id, "expected_revision": out.edit.revision,
            "claim_token": r.token,
            "commands": [{"op": "trim", "item": "c1", "out_ms": 3500}]}),
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(reason(&e), "field_locked");
    assert_eq!(e.details["value"], 3000);
    let p = studio::edit_plan(
        &w.d,
        &r.a,
        input(plan(r.p, &r.token, "plan-2", 1, &r.source, 5000)),
    )
    .await
    .unwrap();
    assert_eq!(p.locked_hits.len(), 1);
    assert_eq!(p.edit.merged.items[0].out_ms, 3000);
    // An agent without the claim is refused; a person's command without `expect` too.
    let e = studio::edit_command(
        &w.d,
        &agent(&w).await,
        input(
            json!({"edit_id": r.edit_id, "expected_revision": p.edit.revision,
            "claim_token": r.token,
            "commands": [{"op": "caption_edit", "target": {"kind": "cue", "id": "k1"},
                          "text": "Other"}]}),
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
    let e = studio::edit_command(
        &w.d,
        &w.ctx,
        input(
            json!({"edit_id": r.edit_id, "expected_revision": p.edit.revision,
            "commands": [{"op": "caption_edit", "target": {"kind": "cue", "id": "k1"},
                          "text": "Other"}]}),
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
}

/// The person's state holds the agent: a standing request at an earlier node, a guided gate,
/// an approval; the writes at the request's node answer it.
#[tokio::test]
async fn the_person_s_state_holds_the_agent() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "gates").await;
    // A standing request at `edit` (a person's "Ne değişsin?" arrives with PR 4; set here).
    let by = person(&w);
    let at = w.ctx.now;
    update_area(&w, r.p, |area| {
        area.redo = Some(RedoRequest {
            note: "Shorter".into(),
            by,
            at,
            withdrawn: vec![],
            node: Some("edit".into()),
            items: vec![RedoItem {
                id: Uuid::now_v7(),
                node: Some("edit".into()),
                kind: RedoKind::Note,
                note: Some("Shorter".into()),
                by,
                at,
                answered_at: None,
            }],
            unknown: Default::default(),
        });
    })
    .await;
    let s = get(&w, &r.a, r.p).await;
    assert_eq!(s.next.node, "edit");
    let e = progress(&w, &r.a, r.p, &r.token, 11, json!({}))
        .await
        .unwrap_err();
    assert_eq!(
        (reason(&e), e.details["node"].as_str()),
        ("request_unanswered", Some("edit"))
    );
    // A done run of `edit` answers it; the later step goes through.
    run(&w, &r.a, r.p, &r.token, "edit", "done").await;
    let out = progress(&w, &r.a, r.p, &r.token, 11, json!({}))
        .await
        .unwrap();
    assert!(out.requests.is_empty());
    // Guided: the write that completes a node ends the claim.
    update_area(&w, r.p, |area| {
        area.studio.get_or_insert_with(Default::default).mode = StudioMode::Guided;
    })
    .await;
    let done = run(&w, &r.a, r.p, &r.token, "voice", "done").await;
    assert_eq!(done.released.unwrap().awaits_person, "voice");
    let e = run_err(&w, &r, "cover").await;
    assert_eq!(e.code, ErrorCode::Conflict);
    let area = stored(&w, r.p).await;
    assert!(area.claim.is_none());
    assert!(!area.needs_agent(w.ctx.now));
    let s = get(&w, &r.a, r.p).await;
    assert!(s.nodes.iter().any(|n| n.id == "voice" && n.awaits_person));
    // The person's approval of that output lets the agent go on.
    update_area(&w, r.p, |area| {
        let record = area
            .studio
            .as_mut()
            .unwrap()
            .nodes
            .get_mut("voice")
            .unwrap();
        record.approved = Some(NodeApproval {
            by,
            at,
            fingerprint: record.done.as_ref().unwrap().fingerprint.clone(),
        });
    })
    .await;
    let area = stored(&w, r.p).await;
    assert!(area.needs_agent(w.ctx.now));
    // An approved node is pinned: the agent's write of it is refused.
    let c = claim(&w, &r.a, &area).await;
    let e = studio::run_record(
        &w.d,
        &r.a,
        input(
            json!({"project_id": r.p, "claim_token": c.claim_token, "request_key": "pinned",
            "node": "voice", "status": "done", "tool": "ffmpeg"}),
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(reason(&e), "node_approved");
}

async fn stored(w: &World, id: Uuid) -> ProductionProject {
    let mut t = w.uow.tenant(w.f.ws).await.unwrap();
    t.studio_projects().get_project(id).await.unwrap().unwrap()
}

/// Changes area `id` as a person's write would (PR 4's), at its next revision.
async fn update_area(w: &World, id: Uuid, f: impl FnOnce(&mut ProductionProject)) {
    let mut t = w.uow.tenant(w.f.ws).await.unwrap();
    let mut area = t.studio_projects().get_project(id).await.unwrap().unwrap();
    let rev = area.revision;
    f(&mut area);
    area.revision += 1;
    t.studio_projects()
        .save_project(area, Some(rev))
        .await
        .unwrap();
    t.commit().await.unwrap();
}

async fn run_err(w: &World, r: &Ready, node: &str) -> AppError {
    studio::run_record(
        &w.d,
        &r.a,
        input(json!({"project_id": r.p, "claim_token": r.token,
            "request_key": format!("run-{}", Uuid::now_v7()), "node": node, "status": "done",
            "tool": "ffmpeg"})),
    )
    .await
    .unwrap_err()
}

/// Runs name a declared model, deviate from the effective one without refusal, and finish
/// once; a generation run makes the render AI-generated.
#[tokio::test]
async fn runs_and_models() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "runs").await;
    let record = |key: &str, extra: Value| {
        let mut v = json!({"project_id": r.p, "claim_token": r.token, "request_key": key,
            "node": "material", "status": "done", "tool": "generator"});
        for (k, x) in extra.as_object().cloned().unwrap_or_default() {
            v[k] = x;
        }
        studio::run_record(&w.d, &r.a, input(v))
    };
    let e = record("undeclared", json!({"model_key": "video-model.v1"}))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "model_not_declared");
    // The work item asks the key to declare until it does.
    let pending = work::pending(&w.d, &r.a).await.unwrap();
    assert!(
        pending
            .items
            .iter()
            .any(|i| matches!(i.kind, WorkKind::StudioModelsDeclare))
    );
    let declared = studio::models_declare(
        &w.d,
        &r.a,
        input(json!({"models": [
            {"key": "video-model.v1", "label": "Video", "provider": "Example", "kinds": ["video_gen"],
             "price": {"amount_minor": 5, "currency": "USD", "unit": "second"}},
            {"key": "other-model", "label": "Other", "provider": "Example", "kinds": ["video_gen"]}
        ]})),
    )
    .await
    .unwrap();
    assert_eq!(declared.models.len(), 2);
    let pending = work::pending(&w.d, &r.a).await.unwrap();
    assert!(
        !pending
            .items
            .iter()
            .any(|i| matches!(i.kind, WorkKind::StudioModelsDeclare))
    );
    // The workspace's default is the other model: using this one is a deviation, not a refusal.
    let other = declared
        .models
        .iter()
        .find(|m| m.key == "other-model")
        .unwrap()
        .id;
    {
        let mut t = w.uow.tenant(w.f.ws).await.unwrap();
        let mut s = t.studio_models().model_settings().await.unwrap().unwrap();
        s.settings.defaults.insert(JobKind::VideoGen, other);
        s.revision += 1;
        t.studio_models().save_model_settings(&s).await.unwrap();
        t.commit().await.unwrap();
    }
    let out = record(
        "generated",
        json!({"model_key": "video-model.v1", "outputs": {"material_ids": [r.source.id]},
               "cost": {"amount_minor": 120, "currency": "USD", "basis": "declared"}}),
    )
    .await
    .unwrap();
    assert!(out.run.deviation);
    assert_eq!(out.run.job_kind, Some(JobKind::VideoGen));
    // Running, then finished once.
    let running = record("long", json!({"status": "running"})).await.unwrap();
    let finish = |key: &str| {
        studio::run_record(
            &w.d,
            &r.a,
            input(
                json!({"project_id": r.p, "claim_token": r.token, "request_key": key,
                "run_id": running.run.run_id, "node": "material", "status": "done",
                "tool": "generator"}),
            ),
        )
    };
    finish("finish").await.unwrap();
    assert_eq!(reason(&finish("again").await.unwrap_err()), "run_not_open");
    // The cut carries the generated source: AI-generated, named after the model.
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    let cut = render(&w, &r, "cut", &mp4(1080, 1920, 4000, true), rev)
        .await
        .unwrap();
    assert!(cut.material.ai_generated);
    let m = {
        let mut t = w.uow.tenant(w.f.ws).await.unwrap();
        t.studio_materials()
            .get_material(cut.material.material_id)
            .await
            .unwrap()
            .unwrap()
    };
    assert_eq!(
        m.origin,
        jt_studio::Origin::AiGenerated {
            generator: "video-model.v1".into()
        }
    );
    // A new declaration retires what it leaves out; the list says it.
    studio::models_declare(&w.d, &r.a, input(json!({"models": []})))
        .await
        .unwrap();
    let list = studio::models_list(&w.d, &w.ctx, input(json!({})))
        .await
        .unwrap();
    assert!(list.declared.iter().all(|m| m.unavailable));
    assert_eq!(list.defaults.get(&JobKind::VideoGen), Some(&other));
}

/// `work.pending` says, for each area an agent may take, what the studio expects next.
#[tokio::test]
async fn the_area_item_carries_the_studio() {
    let (w, _) = publishing_world().await;
    let o = olay(&w).await;
    let source = video_source(&w, &o, 8000).await;
    let p = area(&w, "pending", &[&source]).await;
    let a = agent(&w).await;
    let pending = work::pending(&w.d, &a).await.unwrap();
    let item = pending
        .items
        .iter()
        .find_map(|i| match &i.kind {
            WorkKind::ContentArea {
                project_id, studio, ..
            } if *project_id == p.id => Some(studio.clone()),
            _ => None,
        })
        .expect("the area's item");
    let item = serde_json::to_value(item).unwrap();
    assert_eq!(item["kind"], "video");
    assert_eq!(item["next"]["node"], "idea");
    assert_eq!(item["next"]["because"], "first_incomplete");
}
