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
        content::{self, projects, studio},
        copies,
        materials::{files, library},
        modules,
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
        "captions": [{"id": "k1", "start_ms": 0, "end_ms": 1000, "text": "A first line"}],
        "cover": {"item": "c1", "at_ms": 500}})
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
    ready_changed(w, key, |_| ()).await
}

/// [`ready`], its first plan changed by `change`.
async fn ready_changed(w: &World, key: &str, change: impl FnOnce(&mut Value)) -> Ready {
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
    let mut first = plan(p.id, &token, "plan-1", 0, &source, 4000);
    change(&mut first);
    let out = studio::edit_plan(&w.d, &a, input(first)).await.unwrap();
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

/// A reel goes out finished: something to read in its first seconds, captions for what is said,
/// a cover, a right to its music.
#[tokio::test]
async fn an_unfinished_reel_is_not_delivered() {
    let voice = json!({"text": "Atölyemizden merhaba"});
    let cases: [(&str, Value, &str); 4] = [
        ("opening", json!({"captions": []}), "opening_empty"),
        (
            "speech",
            json!({"captions": [], "voice": voice,
                "overlays": [{"id": "o1", "start_ms": 0, "end_ms": 2000, "text": "Bak",
                    "place": "top"}]}),
            "captions_missing",
        ),
        ("cover", json!({"cover": null}), "cover_missing"),
        (
            "music",
            json!({"music": {"label": "Bir şarkı", "start_ms": 0, "source": "library"}}),
            "music_unlicensed",
        ),
    ];
    for (key, change, refusal) in cases {
        let (w, _) = publishing_world().await;
        let r = ready_changed(&w, key, |v| {
            v.as_object_mut()
                .unwrap()
                .extend(change.as_object().unwrap().clone());
        })
        .await;
        let revision = get(&w, &r.a, r.p).await.edit.unwrap().revision;
        let cut = render(&w, &r, "cut", &mp4(1080, 1920, 4000, true), revision)
            .await
            .unwrap();
        let e = deliver(
            &w,
            &r,
            "deliver",
            vec![reel(&w, cut.material.material_id, "Our workshop")],
        )
        .await
        .unwrap_err();
        assert_eq!(e.details["reason"], refusal, "{key}");
    }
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

// ---------------------------------------------------------------------------------------------
// The second review of the agent surface (PR 2)
// ---------------------------------------------------------------------------------------------

/// Another connection of `a`'s key (a new client version of the same agent).
async fn same_key(w: &World, a: &Ctx) -> Ctx {
    let mut t = w.uow.tenant(w.f.ws).await.unwrap();
    let key = t
        .agent_connections()
        .find(a.agent_connection_id.unwrap())
        .await
        .unwrap()
        .unwrap()
        .api_key_id;
    let (connection_id, _) = t
        .agent_connections()
        .upsert_on_initialize(AgentConnectionRow {
            id: AgentConnectionId::new_v7(),
            workspace_id: w.f.ws,
            api_key_id: key,
            client_name: format!("agent-{}", Uuid::now_v7()),
            client_version: "2".into(),
            protocol_version: "2025-06-18".into(),
            first_seen_at: w.ctx.now,
            last_seen_at: w.ctx.now,
            tool_calls: 0,
        })
        .await
        .unwrap();
    t.commit().await.unwrap();
    let Actor::Agent { user_id, .. } = a.actor else {
        panic!()
    };
    Ctx {
        actor: Actor::Agent {
            user_id,
            connection_id,
        },
        agent_connection_id: Some(connection_id),
        ..a.clone()
    }
}

async fn declare(w: &World, a: &Ctx, models: Value) -> studio::models::DeclareOut {
    studio::models_declare(&w.d, a, input(json!({ "models": models })))
        .await
        .unwrap()
}

async fn record(
    w: &World,
    a: &Ctx,
    r: &Ready,
    v: Value,
) -> Result<studio::runs::RunRecordOut, AppError> {
    let mut body = json!({"project_id": r.p, "claim_token": r.token,
        "request_key": format!("run-{}", Uuid::now_v7()), "tool": "tts"});
    for (k, x) in v.as_object().cloned().unwrap_or_default() {
        body[k] = x;
    }
    studio::run_record(&w.d, a, input(body)).await
}

/// A finish keeps what its start recorded and the finish leaves out; it is the agent key's,
/// whatever its connection; and the person's state never holds it (the work it ends began
/// before).
#[tokio::test]
async fn a_finish_keeps_what_its_start_recorded() {
    let (w, _) = publishing_world().await;
    let mut r = ready(&w, "finish").await;
    declare(
        &w,
        &r.a,
        json!([{"key": "tts-x", "label": "Voice", "provider": "Example", "kinds": ["voice"]}]),
    )
    .await;
    let start = record(
        &w,
        &r.a,
        &r,
        json!({"node": "voice", "status": "running", "model_key": "tts-x",
            "prompt": "Read the lines", "inputs": {"material_ids": [r.source.id]},
            "cost": {"amount_minor": 30, "currency": "USD", "basis": "estimated"}}),
    )
    .await
    .unwrap();
    // The client restarts: its next connection, of the same key, takes the area again.
    content::area_release(
        &w.d,
        &r.a,
        input(json!({"project_id": r.p, "claim_token": r.token, "reason": "Restarting"})),
    )
    .await
    .unwrap();
    let next = same_key(&w, &r.a).await;
    r.token = claim(&w, &next, &stored(&w, r.p).await).await.claim_token;
    r.a = next;
    // A guided gate stands before `voice`: a new run there is held, the finish is not.
    let at = w.ctx.now;
    update_area(&w, r.p, |area| {
        let s = area.studio.get_or_insert_with(Default::default);
        s.mode = StudioMode::Guided;
        s.nodes.entry("edit".into()).or_default().done = Some(NodeDone {
            by: jt_studio::edit::Maker::Agent,
            at,
            fingerprint: "seen-by-nobody".into(),
        });
    })
    .await;
    let e = record(&w, &r.a, &r, json!({"node": "voice", "status": "done"}))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "node_awaits_person");
    let done = record(
        &w,
        &r.a,
        &r,
        json!({"run_id": start.run.run_id, "node": "voice", "status": "done"}),
    )
    .await
    .unwrap();
    // Past the gate the finish is a record only: no completion, the claim still live.
    assert!(done.released.is_none());
    assert!(stored(&w, r.p).await.claim.is_some());
    assert_eq!(done.run.model_key.as_deref(), Some("tts-x"));
    assert_eq!(done.run.job_kind, Some(JobKind::Voice));
    assert_eq!(done.run.cost.as_ref().map(|c| c.amount_minor), Some(30));
    assert_eq!(done.run.inputs.material_ids, vec![r.source.id]);
    let mut t = w.uow.tenant(w.f.ws).await.unwrap();
    let row = t
        .studio_runs()
        .run(start.run.run_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.prompt.as_deref(), Some("Read the lines"));
    assert!(row.finished_at.is_some());
}

fn request_at(node: &str, by: UserId, at: time::OffsetDateTime) -> RedoRequest {
    RedoRequest {
        note: "Change it".into(),
        by,
        at,
        withdrawn: vec![],
        node: Some(node.into()),
        items: vec![RedoItem {
            id: Uuid::now_v7(),
            node: Some(node.into()),
            kind: RedoKind::Note,
            note: Some("Change it".into()),
            by,
            at,
            answered_at: None,
        }],
        unknown: Default::default(),
    }
}

/// Only a done run answers a request: a node the agent skipped did not do what was asked.
#[tokio::test]
async fn a_skipped_run_answers_no_request() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "skipped").await;
    let (by, at) = (person(&w), w.ctx.now);
    update_area(&w, r.p, |area| {
        area.redo = Some(request_at("voice", by, at))
    })
    .await;
    run(&w, &r.a, r.p, &r.token, "voice", "skipped").await;
    assert!(
        stored(&w, r.p).await.redo.unwrap().items[0]
            .answered_at
            .is_none()
    );
    run(&w, &r.a, r.p, &r.token, "voice", "done").await;
    assert!(
        stored(&w, r.p).await.redo.unwrap().items[0]
            .answered_at
            .is_some()
    );
}

/// A run's job kind is one its model does, named when the model does several; the inputs a
/// store would refuse are answered `VALIDATION` before anything is read.
#[tokio::test]
async fn a_run_is_checked_whole_before_it_is_stored() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "checked").await;
    declare(
        &w,
        &r.a,
        json!([{"key": "av-x", "label": "Sound", "provider": "Example",
            "kinds": ["voice", "music"]}]),
    )
    .await;
    let field = |e: &AppError| {
        (
            e.code,
            e.details["field"].as_str().unwrap_or_default().to_owned(),
            reason(e).to_owned(),
        )
    };
    let e = record(
        &w,
        &r.a,
        &r,
        json!({"node": "voice", "status": "done", "model_key": "av-x"}),
    )
    .await
    .unwrap_err();
    assert_eq!(
        field(&e),
        (ErrorCode::Validation, "job_kind".into(), "required".into())
    );
    let e = record(
        &w,
        &r.a,
        &r,
        json!({"node": "voice", "status": "done", "model_key": "av-x", "job_kind": "image_gen"}),
    )
    .await
    .unwrap_err();
    assert_eq!(
        field(&e),
        (
            ErrorCode::Validation,
            "job_kind".into(),
            "not_of_model".into()
        )
    );
    let ok = record(
        &w,
        &r.a,
        &r,
        json!({"node": "voice", "status": "done", "model_key": "av-x", "job_kind": "music"}),
    )
    .await
    .unwrap();
    assert_eq!(ok.run.job_kind, Some(JobKind::Music));
    for (bad, name) in [
        (json!({"request_key": "with\u{7}bell"}), "request_key"),
        (
            json!({"inputs": {"edit_revision": u64::MAX}}),
            "edit_revision",
        ),
        (json!({"prompt": "a\u{0}b"}), "prompt"),
        (json!({"params": {"seed": 1e300}}), "params"),
        (json!({"params": {"note": "a\u{0}b"}}), "params"),
    ] {
        let mut v = json!({"node": "voice", "status": "done"});
        for (k, x) in bad.as_object().cloned().unwrap() {
            v[k] = x;
        }
        let e = record(&w, &r.a, &r, v).await.unwrap_err();
        assert_eq!(
            (e.code, field(&e).1),
            (ErrorCode::Validation, name.to_owned()),
            "{name}"
        );
    }
}

/// A declaration that changes nothing writes nothing: the settings' revision a person's change
/// of the defaults names stays.
#[tokio::test]
async fn a_declaration_that_changes_nothing_writes_nothing() {
    let (w, _) = publishing_world().await;
    let a = agent(&w).await;
    let models = json!([{"key": "img-x", "label": "Images", "provider": "Example",
        "kinds": ["image_gen"]}]);
    declare(&w, &a, models.clone()).await;
    let before = studio::models_list(&w.d, &w.ctx, input(json!({})))
        .await
        .unwrap();
    declare(&w, &a, models).await;
    let after = studio::models_list(&w.d, &w.ctx, input(json!({})))
        .await
        .unwrap();
    assert_eq!(after.revision, before.revision);
    assert_eq!(after.declared, before.declared);
}

/// A cut goes out with its cover: a cover kept for one calendar keeps the cut off the others'
/// accounts, though the cut was not made of it (issue #772).
async fn kept_with_its_cover(w: &World, cut: jt_studio::MaterialId, cover: jt_studio::MaterialId) {
    let registry = modules::list(&w.d, &w.ctx).await.unwrap();
    if !registry
        .modules
        .iter()
        .any(|m| m.installed && m.blueprint.id == "social")
    {
        let blueprint = modules::InstallInput { blueprint: None };
        modules::install(&w.d, &w.ctx, "social", blueprint)
            .await
            .unwrap();
    }
    let copy =
        json!({"name": "Prints", "config": {"brief": "", "agent_ids": [], "capability_ids": []}});
    let out = copies::save(
        &w.d,
        &w.ctx,
        "social",
        input(copy),
        modules::Keep::default(),
    )
    .await
    .unwrap();
    let id = out.copies[0].id.clone();
    let materials = async |module: &str| {
        let q = input(json!({"module_id": module}));
        let out = library::materials_list(&w.d, &w.ctx, q).await.unwrap();
        out.materials.iter().map(|m| m.id).collect::<Vec<_>>()
    };
    assert!(materials("social").await.contains(&cut));
    let m = library::material_get(&w.d, &w.ctx, input(json!({"material_id": cover})))
        .await
        .unwrap()
        .material;
    let keep = json!({"material_id": cover, "expected_revision": m.revision, "kept_for": id});
    library::material_tag(&w.d, &w.ctx, input(keep))
        .await
        .unwrap();
    assert!(!materials("social").await.contains(&cut));
    assert!(materials(&id).await.contains(&cut));
    copies::remove(&w.d, &w.ctx, &id).await.unwrap();
}

/// A cover image registered while the edit chooses none stands for the cut and is fresh; a
/// cover key never makes its format due.
#[tokio::test]
async fn a_cover_with_no_cover_chosen_is_fresh() {
    let (w, _) = publishing_world().await;
    let r = ready_changed(&w, "cover", |v| v["cover"] = Value::Null).await;
    let file = upload(&w, "cover.png", "image/png", &png(1080, 1920)).await;
    let out = studio::render_add(
        &w.d,
        &r.a,
        input(
            json!({"project_id": r.p, "claim_token": r.token, "request_key": "cover",
            "kind": "cover", "aspect": "9x16", "file_id": file.id}),
        ),
    )
    .await
    .unwrap();
    assert!(out.fresh);
    let edit = get(&w, &r.a, r.p).await.edit.unwrap();
    assert!(edit.renders["cover:9x16"].fresh);
    let cut = render(&w, &r, "cut", &mp4(1080, 1920, 4000, true), edit.revision)
        .await
        .unwrap();
    assert!(cut.stale_aspects.is_empty());
    kept_with_its_cover(&w, cut.material.material_id, out.material.material_id).await;
    // A cover chosen since stales the cover image and the cut (which carries the cover), and
    // names the format once.
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    let set = studio::edit_command(
        &w.d,
        &r.a,
        input(
            json!({"edit_id": r.edit_id, "expected_revision": rev, "claim_token": r.token,
            "commands": [{"op": "cover_set", "cover": {"item": "c1", "at_ms": 500}}]}),
        ),
    )
    .await
    .unwrap();
    assert!(!set.edit.renders["cover:9x16"].fresh);
    assert_eq!(set.stale_aspects, vec![jt_studio::edit::Aspect::Tall]);
}

/// An area of `sources` claimed through step 9 with one plan of the first source.
async fn ready_with(w: &World, key: &str, sources: &[&Material]) -> Ready {
    let p = area(w, key, sources).await;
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
        input(plan(p.id, &token, "plan-1", 0, sources[0], 4000)),
    )
    .await
    .unwrap();
    Ready {
        a,
        p: p.id,
        token,
        source: sources[0].clone(),
        edit_id: out.edit.edit_id,
    }
}

/// An MP4 like [`mp4`] (fast start) whose media data is `pad` bytes.
fn mp4_padded(w: u32, h: u32, ms: u32, pad: usize) -> Vec<u8> {
    let whole = mp4(w, h, ms, true);
    // `mp4` ends with an `mdat` box of 64 bytes: replace it.
    let head = &whole[..whole.len() - 72];
    [head, &mp4_box(b"mdat", &vec![0u8; pad])].concat()
}

async fn proxy(
    w: &World,
    r: &Ready,
    key: &str,
    source: &Material,
    bytes: &[u8],
) -> Result<studio::renders::RenderAddOut, AppError> {
    let file = upload(w, "proxy.mp4", "video/mp4", bytes).await;
    studio::render_add(
        &w.d,
        &r.a,
        input(
            json!({"project_id": r.p, "claim_token": r.token, "request_key": key,
            "kind": "proxy", "source_material_id": source.id, "file_id": file.id}),
        ),
    )
    .await
}

/// A proxy of a source is registered within its limits (§5.5): 540 px on its short side at
/// most, 25 MiB per minute at most; the plan read its source's head with no lock held.
#[tokio::test]
async fn a_proxy_keeps_its_limits() {
    let (w, _) = publishing_world().await;
    let o = olay(&w).await;
    let main = video_source(&w, &o, 10_000).await;
    let short = video_source(&w, &o, 200).await;
    let r = ready_with(&w, "proxy", &[&main, &short]).await;
    let edit = get(&w, &r.a, r.p).await.edit.unwrap();
    assert_eq!(edit.sources[&main.id].duration_ms, Some(10_000));
    let e = proxy(&w, &r, "big", &main, &mp4(1280, 720, 10_000, true))
        .await
        .unwrap_err();
    assert_eq!(e.details["cause"], "resolution");
    let e = proxy(&w, &r, "heavy", &short, &mp4_padded(960, 540, 200, 100_000))
        .await
        .unwrap_err();
    assert_eq!(e.details["cause"], "size");
    let out = proxy(&w, &r, "ok", &main, &mp4(960, 540, 10_000, true))
        .await
        .unwrap();
    assert!(!out.material.ai_generated);
    let edit = get(&w, &r.a, r.p).await.edit.unwrap();
    assert_eq!(edit.proxies[&main.id], out.material.material_id);
}

/// A photo item's still is registered for its format, a composition of the item's pick.
#[tokio::test]
async fn a_still_is_registered_for_its_item() {
    let (w, _) = publishing_world().await;
    let o = olay(&w).await;
    let file = upload(&w, "photo.png", "image/png", &png(1600, 1600)).await;
    let mut image = jt_testkit::studio_contract::eligible_material(&o, file.id);
    image.mime = "image/png".into();
    {
        let mut t = w.uow.tenant(w.f.ws).await.unwrap();
        t.studio_materials()
            .insert_material(image.clone())
            .await
            .unwrap();
        t.commit().await.unwrap();
    }
    let p = area(&w, "photo", &[&image]).await;
    let a = agent(&w).await;
    let token = claim(&w, &a, &p).await.claim_token;
    let out = studio::edit_plan(
        &w.d,
        &a,
        input(
            json!({"project_id": p.id, "claim_token": token, "request_key": "plan",
            "expected_base": 0, "kind": "photo", "aspects": ["1x1"],
            "items": [{"id": "p1", "candidates": [{"id": "a", "material_id": image.id,
                "kind": "original"}], "pick": "a"}]}),
        ),
    )
    .await
    .unwrap();
    let still = upload(&w, "still.png", "image/png", &png(1080, 1080)).await;
    let reg = studio::render_add(
        &w.d,
        &a,
        input(
            json!({"project_id": p.id, "claim_token": token, "request_key": "still",
            "kind": "still", "aspect": "1x1", "item": "p1", "edit_revision": out.edit.revision,
            "file_id": still.id}),
        ),
    )
    .await
    .unwrap();
    assert!(reg.fresh);
    let m = {
        let mut t = w.uow.tenant(w.f.ws).await.unwrap();
        t.studio_materials()
            .get_material(reg.material.material_id)
            .await
            .unwrap()
            .unwrap()
    };
    let c = m.composition.unwrap();
    assert_eq!(c.sources, vec![image.id]);
    assert_eq!(serde_json::to_value(&c.role).unwrap(), "studio_still");
    let s = get(&w, &a, p.id).await;
    assert!(
        s.nodes
            .iter()
            .any(|n| n.id == "versions:1x1" && n.state == "done")
    );
}

/// Every studio tool answers the same request key with the same answer and does nothing
/// again; two calls racing with one key are one registration.
#[tokio::test]
async fn the_same_key_replays_every_tool() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "replay").await;
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    let again = studio::edit_plan(
        &w.d,
        &r.a,
        input(plan(r.p, &r.token, "plan-1", 0, &r.source, 4000)),
    )
    .await
    .unwrap();
    assert_eq!(again.edit.revision, rev);
    let command = json!({"edit_id": r.edit_id, "expected_revision": rev,
        "claim_token": r.token, "request_key": "trim",
        "commands": [{"op": "trim", "item": "c1", "out_ms": 3000}]});
    let first = studio::edit_command(&w.d, &r.a, input(command.clone()))
        .await
        .unwrap();
    let second = studio::edit_command(&w.d, &r.a, input(command))
        .await
        .unwrap();
    assert_eq!(second.edit.revision, first.edit.revision);
    let body = json!({"project_id": r.p, "claim_token": r.token, "request_key": "one-run",
        "node": "edit", "status": "done", "tool": "ffmpeg"});
    let x = studio::run_record(&w.d, &r.a, input(body.clone()))
        .await
        .unwrap();
    let y = studio::run_record(&w.d, &r.a, input(body)).await.unwrap();
    assert_eq!(x.run.run_id, y.run.run_id);
    let file = upload(&w, "cut.mp4", "video/mp4", &mp4(1080, 1920, 3000, true)).await;
    let cut = json!({"project_id": r.p, "claim_token": r.token, "request_key": "race",
        "kind": "cut", "aspect": "9x16", "edit_revision": first.edit.revision,
        "file_id": file.id});
    let (a, b) = tokio::join!(
        studio::render_add(&w.d, &r.a, input(cut.clone())),
        studio::render_add(&w.d, &r.a, input(cut))
    );
    assert_eq!(a.unwrap(), b.unwrap());
}

/// An undecided production's next is `idea` until its kind is known, never a delivery.
#[tokio::test]
async fn an_undecided_production_does_not_deliver() {
    let (w, _) = publishing_world().await;
    let p = area(&w, "undecided", &[]).await;
    let a = agent(&w).await;
    let token = claim(&w, &a, &p).await.claim_token;
    for step in 1..=6 {
        progress(&w, &a, p.id, &token, step, json!({}))
            .await
            .unwrap();
    }
    let s = get(&w, &a, p.id).await;
    assert_eq!(serde_json::to_value(s.kind).unwrap(), "undecided");
    assert_eq!(s.next.node, "idea");
    assert_eq!(
        serde_json::to_value(s.next.because).unwrap(),
        "kind_undecided"
    );
}

/// A cut is AI-generated while it carries generated work: a narration voiced by a generation
/// run, running or done, whatever the agent fixed since in the captions; once the narration is
/// out of the edit, it is not.
#[tokio::test]
async fn a_cut_is_ai_while_it_carries_generated_work() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "carried").await;
    declare(
        &w,
        &r.a,
        json!([{"key": "tts-x", "label": "Voice", "provider": "Example", "kinds": ["voice"]}]),
    )
    .await;
    let mut voiced = plan(r.p, &r.token, "plan-voiced", 1, &r.source, 4000);
    voiced["voice"] = json!({"text": "A line spoken over the opening"});
    studio::edit_plan(&w.d, &r.a, input(voiced)).await.unwrap();
    let running = record(
        &w,
        &r.a,
        &r,
        json!({"node": "voice", "status": "running", "model_key": "tts-x"}),
    )
    .await
    .unwrap();
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    let cut = render(&w, &r, "while-running", &mp4(1080, 1920, 4000, true), rev)
        .await
        .unwrap();
    assert!(cut.material.ai_generated, "a running generation run counts");
    record(
        &w,
        &r.a,
        &r,
        json!({"run_id": running.run.run_id, "node": "voice", "status": "done"}),
    )
    .await
    .unwrap();
    // The agent's own caption fix keeps the narration it voiced.
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    let fixed = studio::edit_command(
        &w.d,
        &r.a,
        input(
            json!({"edit_id": r.edit_id, "expected_revision": rev, "claim_token": r.token,
            "commands": [{"op": "caption_edit", "target": {"kind": "cue", "id": "k1"},
                          "text": "Another first line"}]}),
        ),
    )
    .await
    .unwrap();
    let cut = render(
        &w,
        &r,
        "after-fix",
        &mp4(1086, 1931, 4000, true),
        fixed.edit.revision,
    )
    .await
    .unwrap();
    assert!(cut.material.ai_generated, "a caption fix keeps the voice");
    // A plan without the narration: nothing generated is shown any more.
    let base = get(&w, &r.a, r.p).await.edit.unwrap().base_number;
    let plain = studio::edit_plan(
        &w.d,
        &r.a,
        input(plan(r.p, &r.token, "plan-plain", base, &r.source, 4000)),
    )
    .await
    .unwrap();
    let cut = render(
        &w,
        &r,
        "no-voice",
        &mp4(1090, 1938, 4000, true),
        plain.edit.revision,
    )
    .await
    .unwrap();
    assert!(!cut.material.ai_generated);
}

/// A source a generation run made is AI in every attempt: once a delivery began a new attempt, a
/// cut that still shows it is AI-generated.
#[tokio::test]
async fn a_generated_source_is_ai_in_any_attempt() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "attempts").await;
    declare(
        &w,
        &r.a,
        json!([{"key": "video-x", "label": "Video", "provider": "Example",
            "kinds": ["video_gen"]}]),
    )
    .await;
    record(
        &w,
        &r.a,
        &r,
        json!({"node": "material", "status": "done", "model_key": "video-x",
            "outputs": {"material_ids": [r.source.id]}}),
    )
    .await
    .unwrap();
    // A delivery after that run: the run is of an earlier attempt now.
    let by = r.a.agent_connection_id.unwrap();
    let delivered_at = w.ctx.now + time::Duration::minutes(1);
    update_area(&w, r.p, |area| {
        area.packages.push(ContentPackage {
            revision: 1,
            delivered_at,
            by: Some(by),
            summary: "An earlier package".into(),
            versions: vec![],
            released: None,
            steps: vec![],
        })
    })
    .await;
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    let cut = render(&w, &r, "later", &mp4(1080, 1920, 4000, true), rev)
        .await
        .unwrap();
    assert!(
        cut.material.ai_generated,
        "the earlier attempt's output is still generated"
    );
}

/// The claim and the step reports of a production no studio write touched read no library, no
/// document and no run: the claim reads the workspace's model settings, a report nothing.
#[tokio::test]
async fn claim_and_progress_of_an_untouched_production_read_little() {
    let (w, _) = publishing_world().await;
    let o = olay(&w).await;
    let source = video_source(&w, &o, 8000).await;
    let p = area(&w, "untouched", &[&source]).await;
    let a = agent(&w).await;
    let before = w.uow.studio_reads();
    let token = claim(&w, &a, &p).await.claim_token;
    assert_eq!(
        w.uow.studio_reads() - before,
        1,
        "the claim reads the settings"
    );
    let before = w.uow.studio_reads();
    for step in 1..=3 {
        progress(&w, &a, p.id, &token, step, json!({}))
            .await
            .unwrap();
    }
    assert_eq!(w.uow.studio_reads() - before, 0);
}

/// A finish answers only what the person asked before its work began; a key closes its own run
/// once its claim is gone, and the record changes nothing of the production then.
#[tokio::test]
async fn a_finish_answers_only_what_was_asked_before_it_began() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "asked").await;
    let running = record(&w, &r.a, &r, json!({"node": "voice", "status": "running"}))
        .await
        .unwrap();
    let (by, at) = (person(&w), w.ctx.now + time::Duration::minutes(1));
    update_area(&w, r.p, |area| {
        area.redo = Some(request_at("voice", by, at))
    })
    .await;
    let mut later = r.a.clone();
    later.now = w.ctx.now + time::Duration::minutes(2);
    record(
        &w,
        &later,
        &r,
        json!({"run_id": running.run.run_id, "node": "voice", "status": "done"}),
    )
    .await
    .unwrap();
    assert!(
        stored(&w, r.p).await.redo.unwrap().items[0]
            .answered_at
            .is_none(),
        "work begun before the request does not answer it"
    );
    record(&w, &later, &r, json!({"node": "voice", "status": "done"}))
        .await
        .unwrap();
    assert!(
        stored(&w, r.p).await.redo.unwrap().items[0]
            .answered_at
            .is_some()
    );
    // A run left open when the claim ended is closed by its key, as a record only.
    let open = record(&w, &later, &r, json!({"node": "edit", "status": "running"}))
        .await
        .unwrap();
    content::area_release(
        &w.d,
        &later,
        input(json!({"project_id": r.p, "claim_token": r.token, "reason": "Done for now"})),
    )
    .await
    .unwrap();
    let revision = stored(&w, r.p).await.revision;
    let closed = record(
        &w,
        &later,
        &r,
        json!({"run_id": open.run.run_id, "node": "edit", "status": "done"}),
    )
    .await
    .unwrap();
    assert_eq!(
        closed.run.status,
        jt_app::ports::studio_runs::RunStatus::Done
    );
    assert_eq!(stored(&w, r.p).await.revision, revision);
}

/// A plan reads no file head before its replay and its claim are checked, and none of a video
/// that is not the area's.
#[tokio::test]
async fn a_plan_reads_the_heads_of_its_area_only() {
    let (mut w, _) = publishing_world().await;
    let files = std::sync::Arc::new(jt_testkit::fakes::files::MemoryFiles::default());
    w.d.files = files.clone();
    let heads = || files.range_reads.load(std::sync::atomic::Ordering::SeqCst);
    let o = olay(&w).await;
    let source = video_source(&w, &o, 8000).await;
    let other = video_source(&w, &o, 8000).await;
    let p = area(&w, "heads", &[&source]).await;
    let a = agent(&w).await;
    let token = claim(&w, &a, &p).await.claim_token;
    let before = heads();
    let e = studio::edit_plan(
        &w.d,
        &a,
        input(plan(p.id, "not-the-token", "x", 0, &source, 4000)),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
    assert_eq!(heads(), before, "no head before the claim is checked");
    studio::edit_plan(&w.d, &a, input(plan(p.id, &token, "y", 0, &other, 4000)))
        .await
        .unwrap_err();
    assert_eq!(heads(), before, "no head of another area's video");
    studio::edit_plan(&w.d, &a, input(plan(p.id, &token, "z", 0, &source, 4000)))
        .await
        .unwrap();
    assert!(heads() > before);
}

/// A report of a format's step is the work of every format's branch: it answers a request at
/// one.
#[tokio::test]
async fn a_branch_s_request_is_answered_by_its_steps() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "branch").await;
    let (by, at) = (person(&w), w.ctx.now);
    update_area(&w, r.p, |area| {
        area.redo = Some(request_at("versions:9x16", by, at))
    })
    .await;
    let out = progress(&w, &r.a, r.p, &r.token, 11, json!({}))
        .await
        .unwrap();
    assert!(out.requests.is_empty());
}

/// Once a plan fixed the formats, a step 3 naming others is kept aside and said; an archived
/// area's plan is refused by name.
#[tokio::test]
async fn the_plan_s_formats_hold_and_an_archived_area_is_named() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "formats").await;
    let out = progress(&w, &r.a, r.p, &r.token, 3, json!({"aspects": ["1x1"]}))
        .await
        .unwrap();
    assert!(out.locked.contains(&json!("aspects")));
    let s = get(&w, &r.a, r.p).await;
    assert_eq!(s.aspects, vec![jt_studio::edit::Aspect::Tall]);
    update_area(&w, r.p, |area| area.archived = true).await;
    let e = studio::edit_plan(
        &w.d,
        &r.a,
        input(plan(r.p, &r.token, "plan-2", 1, &r.source, 4000)),
    )
    .await
    .unwrap_err();
    assert_eq!(reason(&e), "area_archived");
}

/// `work.pending` reads what the studio's summaries share once, whatever the number of areas:
/// a production no studio write touched costs no read, a studio one its document and runs.
#[tokio::test]
async fn the_pending_list_reads_the_studio_once() {
    let (w, _) = publishing_world().await;
    let a = agent(&w).await;
    let o = olay(&w).await;
    let source = video_source(&w, &o, 8000).await;
    let first = area(&w, "n1", &[&source]).await;
    let reads = || w.uow.studio_reads();
    let before = reads();
    work::pending(&w.d, &a).await.unwrap();
    let one = reads() - before;
    for n in 2..=6 {
        area(&w, &format!("n{n}"), &[&source]).await;
    }
    let before = reads();
    let pending = work::pending(&w.d, &a).await.unwrap();
    assert_eq!(reads() - before, one);
    let items = pending
        .items
        .iter()
        .filter(|i| {
            matches!(
                &i.kind,
                WorkKind::ContentArea {
                    studio: Some(_),
                    ..
                }
            )
        })
        .count();
    assert_eq!(items, 6);
    update_area(&w, first.id, |p| p.studio = Some(Default::default())).await;
    let before = reads();
    work::pending(&w.d, &a).await.unwrap();
    assert_eq!(reads() - before, one + 2);
}

/// The document's own word makes a cut AI-generated, no run needed: a narration voiced by a
/// model, or generated music.
#[tokio::test]
async fn the_document_alone_can_say_a_cut_is_ai() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "document").await;
    let mut voiced = plan(r.p, &r.token, "plan-voiced", 1, &r.source, 4000);
    voiced["voice"] = json!({"text": "Spoken by a model", "model_key": "tts-x"});
    let out = studio::edit_plan(&w.d, &r.a, input(voiced)).await.unwrap();
    let cut = render(
        &w,
        &r,
        "voiced",
        &mp4(1080, 1920, 4000, true),
        out.edit.revision,
    )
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
            generator: "tts-x".into()
        }
    );
    let mut music = plan(r.p, &r.token, "plan-music", 2, &r.source, 4000);
    music["music"] = json!({"label": "A beat", "start_ms": 0, "source": "generated"});
    let out = studio::edit_plan(&w.d, &r.a, input(music)).await.unwrap();
    let cut = render(
        &w,
        &r,
        "music",
        &mp4(1086, 1931, 4000, true),
        out.edit.revision,
    )
    .await
    .unwrap();
    assert!(cut.material.ai_generated);
}

/// A narration run counts whatever it names: the audio it uploaded is never one of the cut's
/// sources.
#[tokio::test]
async fn a_voice_run_naming_its_audio_still_counts() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "audio").await;
    declare(
        &w,
        &r.a,
        json!([{"key": "tts-x", "label": "Voice", "provider": "Example", "kinds": ["voice"]}]),
    )
    .await;
    let mut voiced = plan(r.p, &r.token, "plan-voiced", 1, &r.source, 4000);
    voiced["voice"] = json!({"text": "A spoken line"});
    let out = studio::edit_plan(&w.d, &r.a, input(voiced)).await.unwrap();
    record(
        &w,
        &r.a,
        &r,
        json!({"node": "voice", "status": "done", "model_key": "tts-x",
            "outputs": {"material_ids": [Uuid::now_v7()]}}),
    )
    .await
    .unwrap();
    let cut = render(
        &w,
        &r,
        "narrated",
        &mp4(1080, 1920, 4000, true),
        out.edit.revision,
    )
    .await
    .unwrap();
    assert!(cut.material.ai_generated);
}

// ---------------------------------------------------------------------------------------------
// The person's side (PR 4)
// ---------------------------------------------------------------------------------------------

async fn graph(w: &World, p: Uuid) -> Value {
    let g = serde_json::to_value(
        studio::graph::studio_graph(&w.d, &w.ctx, input(json!({"project_id": p})))
            .await
            .unwrap(),
    )
    .unwrap();
    // A node waiting for an earlier one names it (S6).
    for n in g["nodes"].as_array().unwrap() {
        if n["why"]["code"] == "previous" {
            assert!(n["why"]["facts"]["node"].is_string(), "{}", n["id"]);
        }
    }
    g
}

fn node<'a>(g: &'a Value, id: &str) -> &'a Value {
    g["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == id)
        .unwrap_or_else(|| panic!("no node {id}"))
}

async fn node_read(w: &World, p: Uuid, id: &str) -> Result<Value, AppError> {
    studio::graph::studio_node(&w.d, &w.ctx, input(json!({"project_id": p, "node_id": id})))
        .await
        .map(|n| serde_json::to_value(n).unwrap())
}

/// The graph draws every node with its status, its reason and what the person may do there,
/// with the precondition each write names; the node read gives the side panel the rest.
#[tokio::test]
async fn the_graph_and_a_node_give_the_panel_what_it_draws() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "graph").await;
    let g = graph(&w, r.p).await;
    assert_eq!(g["kind"], "video");
    assert_eq!(g["legacy"], false);
    assert_eq!(g["delivered"], false);
    assert_eq!(g["actions"]["set"], true);
    assert_eq!(node(&g, "idea")["status"], "done_agent");
    assert_eq!(node(&g, "voice")["status"], "skipped");
    // The agent holds the claim and the cut is what it does next.
    assert_eq!(node(&g, "versions:9x16")["status"], "agent_working");
    // The workspace's one account takes no 9:16 format.
    let publish = node(&g, "publish:9x16");
    assert_eq!(publish["status"], "blocked");
    assert_eq!(publish["why"]["code"], "no_account_for_aspect");
    let edit = node(&g, "edit");
    assert_eq!(edit["actions"]["commands"]["edit_id"], json!(r.edit_id));
    assert!(edit["actions"]["approve"]["fingerprint"].is_string());
    assert_eq!(
        node(&g, "idea")["actions"]["edit_text"]["steps"],
        json!([1, 2, 3, 4, 5, 6])
    );
    let n = node_read(&w, r.p, "edit").await.unwrap();
    assert_eq!(n["edit"]["items"][0]["id"], "c1");
    assert_eq!(n["edit"]["items"][0]["removed"], false);
    assert_eq!(n["edit"]["captions"][0]["locked"], false);
    assert!(n["media"][r.source.id.to_string()]["url"].is_string());
    assert!(n["preview_expires_at"].is_string());
    assert!(
        n["history"]
            .as_array()
            .unwrap()
            .iter()
            .any(|h| h["code"] == "plan")
    );
    let idea = node_read(&w, r.p, "idea").await.unwrap();
    assert_eq!(idea["steps"].as_array().unwrap().len(), 6);
    assert!(idea["steps"][5]["at"].is_string());
    let e = node_read(&w, r.p, "nowhere").await.unwrap_err();
    assert_eq!(e.details["reason"], "node_unknown");
}

/// A step set by hand is the person's: the agent's report of it is kept as a proposal, which the
/// person takes; the step's time is the precondition; unlocking gives it back.
#[tokio::test]
async fn a_step_edited_by_hand_is_the_person_s() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "steps").await;
    let at = stored(&w, r.p)
        .await
        .steps
        .iter()
        .find(|s| s.step == 8)
        .unwrap()
        .at;
    let edit = |body: Value| {
        let mut body = body;
        body["project_id"] = json!(r.p);
        body["step"] = json!(8);
        studio::person::step_edit(&w.d, &w.ctx, input(body))
    };
    let stale = edit(json!({"expected_at": "2020-01-01T00:00:00Z", "text": "Mine"}))
        .await
        .unwrap_err();
    assert_eq!(reason(&stale), "step_changed");
    let rfc = |t: time::OffsetDateTime| {
        t.format(&time::format_description::well_known::Rfc3339)
            .unwrap()
    };
    let out = edit(json!({"expected_at": rfc(at), "text": "The person's script"}))
        .await
        .unwrap();
    assert!(out.step.edited.is_some());
    // The person's change is approved, so only a request reaching it lets the agent report again.
    content::area_redo(
        &w.d,
        &w.ctx,
        input(json!({"project_id": r.p, "note": "Another script", "node": "script"})),
    )
    .await
    .unwrap();
    let reported = progress(
        &w,
        &r.a,
        r.p,
        &r.token,
        8,
        json!({"text": "The agent's script"}),
    )
    .await
    .unwrap();
    assert!(reported.locked.contains(&json!(8)));
    let step = stored(&w, r.p)
        .await
        .steps
        .into_iter()
        .find(|s| s.step == 8)
        .unwrap();
    assert_eq!(step.text.as_deref(), Some("The person's script"));
    assert!(step.proposal.is_some());
    let taken = edit(json!({"expected_at": rfc(step.at), "proposal": "accept"}))
        .await
        .unwrap();
    assert_eq!(taken.step.text.as_deref(), Some("The agent's script"));
    let given = edit(json!({"expected_at": rfc(taken.step.at), "unlock": true}))
        .await
        .unwrap();
    assert!(given.step.edited.is_none());
}

/// Guided mode: the agent's completion waits for the person, whose approval at the output they
/// saw lets the agent go on; an approval of something else is refused by name.
#[tokio::test]
async fn an_approval_lets_a_guided_production_go_on() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "approve").await;
    let set = studio::person::studio_set(
        &w.d,
        &w.ctx,
        input(
            json!({"project_id": r.p, "expected_revision": stored(&w, r.p).await.revision,
            "mode": "guided"}),
        ),
    )
    .await
    .unwrap();
    assert!(set.revision > 0);
    let done = run(&w, &r.a, r.p, &r.token, "voice", "done").await;
    assert_eq!(done.released.unwrap().awaits_person, "voice");
    let g = graph(&w, r.p).await;
    let voice = node(&g, "voice");
    assert_eq!(voice["status"], "person_turn");
    assert_eq!(voice["why"]["code"], "step_approval");
    let fingerprint = voice["actions"]["approve"]["fingerprint"].clone();
    // The person's items and the content row say it.
    let pending = work::pending(&w.d, &w.ctx).await.unwrap();
    assert!(pending.items.iter().any(|i| matches!(
        &i.kind,
        WorkKind::ContentStepApproval { node, .. } if node == "voice"
    )));
    let rows = content::posts(&w.d, &w.ctx, input(json!({})))
        .await
        .unwrap();
    let row = rows
        .rows
        .iter()
        .find(|row| row.area_id == Some(r.p))
        .unwrap();
    assert!(row.actions.studio.is_some());
    let row = serde_json::to_value(row).unwrap();
    assert!(
        row["waits"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["code"] == "step_approval")
    );
    let wrong = studio::person::step_approve(
        &w.d,
        &w.ctx,
        input(json!({"project_id": r.p, "node_id": "voice", "fingerprint": "0000"})),
    )
    .await
    .unwrap_err();
    assert_eq!(reason(&wrong), "node_changed");
    let out = studio::person::step_approve(
        &w.d,
        &w.ctx,
        input(json!({"project_id": r.p, "node_id": "voice", "fingerprint": fingerprint})),
    )
    .await
    .unwrap();
    assert!(out.released);
    assert!(stored(&w, r.p).await.needs_agent(w.ctx.now));
}

/// The header's choices: the kind a document fixed is refused by name, the formats go to the
/// hints; the workspace's default models are the owner's, at the settings' revision.
#[tokio::test]
async fn the_header_and_the_default_models() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "header").await;
    let revision = stored(&w, r.p).await.revision;
    let e = studio::person::studio_set(
        &w.d,
        &w.ctx,
        input(json!({"project_id": r.p, "expected_revision": revision, "kind": "photo"})),
    )
    .await
    .unwrap_err();
    assert_eq!(reason(&e), "kind_fixed");
    let declared = declare(
        &w,
        &r.a,
        json!([{"key": "video-x", "label": "Video", "provider": "Example",
            "kinds": ["video_gen"]}]),
    )
    .await;
    let model = declared.models[0].id;
    let list = studio::models_list(&w.d, &w.ctx, input(json!({})))
        .await
        .unwrap();
    let stale = studio::person::models_default_set(
        &w.d,
        &w.ctx,
        input(json!({"expected_revision": list.revision + 1, "defaults": {"video_gen": model}})),
    )
    .await
    .unwrap_err();
    assert_eq!(reason(&stale), "settings_changed");
    let set = studio::person::models_default_set(
        &w.d,
        &w.ctx,
        input(json!({"expected_revision": list.revision, "defaults": {"video_gen": model}})),
    )
    .await
    .unwrap();
    assert_eq!(set.defaults.get(&JobKind::VideoGen), Some(&model));
    let e = studio::person::models_default_set(
        &w.d,
        &w.ctx,
        input(json!({"expected_revision": set.revision,
            "defaults": {"voice": model}})),
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["reason"], "model_unknown");
    let out = studio::person::studio_set(
        &w.d,
        &w.ctx,
        input(json!({"project_id": r.p, "expected_revision": revision,
            "aspects": ["9x16", "1x1"], "models": {"video_gen": null}})),
    )
    .await
    .unwrap();
    assert!(out.revision > revision);
    // A format added drops nothing.
    assert_eq!(out.dropped, Default::default());
    assert_eq!(
        stored(&w, r.p).await.hints.aspects,
        vec![
            jt_studio::edit::Aspect::Tall,
            jt_studio::edit::Aspect::Square
        ]
    );
}

/// "Ne değişsin?" at a node: the request names it, the steps from it go (the person's stay), and
/// the agent's later work waits for it.
#[tokio::test]
async fn a_request_at_a_node_redoes_from_there() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "redo").await;
    content::area_redo(
        &w.d,
        &w.ctx,
        input(json!({"project_id": r.p, "note": "Tighter cuts", "node": "edit"})),
    )
    .await
    .unwrap();
    let p = stored(&w, r.p).await;
    let redo = p.redo.clone().unwrap();
    assert_eq!(redo.node.as_deref(), Some("edit"));
    assert_eq!(redo.items[0].node.as_deref(), Some("edit"));
    assert!(p.steps.iter().all(|s| s.step < 10));
    let e = progress(&w, &r.a, r.p, &r.token, 11, json!({}))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "request_unanswered");
    let e = content::area_redo(
        &w.d,
        &w.ctx,
        input(json!({"project_id": r.p, "note": "Elsewhere", "node": "nowhere"})),
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["reason"], "node_unknown");
}

/// A person's hand change of a delivered production stands a redo from the node it changed.
#[tokio::test]
async fn a_hand_change_after_delivery_stands_a_redo() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "after").await;
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    let cut = render(&w, &r, "cut", &mp4(1080, 1920, 4000, true), rev)
        .await
        .unwrap();
    deliver(
        &w,
        &r,
        "deliver",
        vec![reel(&w, cut.material.material_id, "Our workshop")],
    )
    .await
    .unwrap();
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    studio::edit_command(
        &w.d,
        &w.ctx,
        input(json!({"edit_id": r.edit_id, "expected_revision": rev,
            "commands": [{"op": "trim", "item": "c1", "out_ms": 3000,
                          "expect": {"in_ms": 0, "out_ms": 4000}}]})),
    )
    .await
    .unwrap();
    let redo = stored(&w, r.p).await.redo.unwrap();
    assert_eq!(redo.items[0].kind, RedoKind::Edited);
    assert_eq!(redo.items[0].node.as_deref(), Some("edit"));
    // The cause is data: no sentence stands in for the person's own words.
    assert!(redo.items[0].note.is_none());
    assert_eq!(redo.note, "");
    assert!(stored(&w, r.p).await.needs_agent(w.ctx.now));
    // A request the person writes after it is the redo's note, and a hand change after that
    // keeps it.
    content::area_redo(
        &w.d,
        &w.ctx,
        input(
            json!({"project_id": r.p, "package_revision": 1, "note": "Slower at the start",
            "node": "edit"}),
        ),
    )
    .await
    .unwrap();
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    studio::edit_command(
        &w.d,
        &w.ctx,
        input(json!({"edit_id": r.edit_id, "expected_revision": rev,
            "commands": [{"op": "trim", "item": "c1", "out_ms": 2500,
                          "expect": {"in_ms": 0, "out_ms": 3000}}]})),
    )
    .await
    .unwrap();
    let redo = stored(&w, r.p).await.redo.unwrap();
    assert_eq!(redo.note, "Slower at the start");
    assert!(redo.items.iter().any(|i| i.kind == RedoKind::Edited));
}

/// A photo production the agent composes without a plan (the kind and formats at step 3, the
/// slides by `studio.post_render`, one run at `image`): its branches are done by the steps and by
/// the delivery, the server's next is the delivery, and once delivered every node reads done,
/// nothing stale, nothing waiting for the person; the graph offers no edit command.
#[tokio::test]
async fn a_production_composed_without_a_document_reads_finished() {
    let (w, _) = publishing_world().await;
    let o = olay(&w).await;
    let file = upload(&w, "photo.png", "image/png", &png(1600, 1600)).await;
    let mut image = jt_testkit::studio_contract::eligible_material(&o, file.id);
    image.mime = "image/png".into();
    {
        let mut t = w.uow.tenant(w.f.ws).await.unwrap();
        t.studio_materials()
            .insert_material(image.clone())
            .await
            .unwrap();
        t.commit().await.unwrap();
    }
    let p = area(&w, "composed", &[&image]).await;
    let a = agent(&w).await;
    let token = claim(&w, &a, &p).await.claim_token;
    for step in 1..=14 {
        let extra = if step == 3 {
            json!({"kind": "photo", "aspects": ["1x1"]})
        } else if step == 12 {
            json!({"text": "Our workshop today"})
        } else {
            json!({})
        };
        progress(&w, &a, p.id, &token, step, extra).await.unwrap();
    }
    studio::run_record(
        &w.d,
        &a,
        input(
            json!({"project_id": p.id, "claim_token": token, "request_key": "slides",
            "node": "image", "status": "done", "tool": "jeeta_studio_post_render",
            "outputs": {"material_ids": [image.id]}}),
        ),
    )
    .await
    .unwrap();
    let s = get(&w, &a, p.id).await;
    assert!(s.edit.is_none());
    assert_eq!(s.next.node, "publish");
    content::area_deliver(
        &w.d,
        &a,
        input(
            json!({"project_id": p.id, "claim_token": token, "request_key": "deliver",
            "summary": "The slides", "versions": [{"format": "feed_post",
            "text": "Our workshop today", "material_ids": [image.id],
            "hypothesis_id": w.f.slot.chain.hypothesis_id}]}),
        ),
    )
    .await
    .unwrap();
    let g = graph(&w, p.id).await;
    for n in g["nodes"].as_array().unwrap() {
        if n["key"] == "publish" || n["key"] == "model" {
            continue;
        }
        assert!(
            ["done_agent", "done_person", "skipped"].contains(&n["status"].as_str().unwrap()),
            "{}: {}",
            n["id"],
            n["status"]
        );
        assert!(n["actions"]["commands"].is_null(), "{}", n["id"]);
    }
    let branch = node_read(&w, p.id, "versions:1x1").await.unwrap();
    assert_eq!(branch["files"], json!([image.id]));
    let s = get(&w, &a, p.id).await;
    assert!(s.nodes.iter().all(|n| !n.stale && !n.awaits_person));
}

// ---------------------------------------------------------------------------------------------
// The review of the person's side (PR 4)
// ---------------------------------------------------------------------------------------------

fn rfc(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap()
}

async fn step_edit(w: &World, p: Uuid, step: u8, body: Value) -> Result<Value, AppError> {
    let mut body = body;
    body["project_id"] = json!(p);
    body["step"] = json!(step);
    studio::person::step_edit(&w.d, &w.ctx, input(body))
        .await
        .map(|o| serde_json::to_value(o).unwrap())
}

async fn approve(w: &World, p: Uuid, node_id: &str) -> studio::person::StepApproveOut {
    let g = graph(w, p).await;
    let fingerprint = node(&g, node_id)["actions"]["approve"]["fingerprint"].clone();
    assert!(fingerprint.is_string(), "{node_id}: no approve");
    studio::person::step_approve(
        &w.d,
        &w.ctx,
        input(json!({"project_id": p, "node_id": node_id, "fingerprint": fingerprint})),
    )
    .await
    .unwrap()
}

/// Reports `steps` as agent `a` (`extra` per step), approving every node a guided completion
/// waits at and taking the area again: the nodes that waited, in order.
async fn guided_steps(
    w: &World,
    a: &Ctx,
    p: Uuid,
    steps: std::ops::RangeInclusive<u8>,
    extra: impl Fn(u8) -> Value,
) -> Vec<String> {
    let mut token: Option<String> = None;
    let mut waited = Vec::new();
    for step in steps {
        if token.is_none() {
            token = Some(claim(w, a, &stored(w, p).await).await.claim_token);
        }
        let held = token.as_deref().unwrap_or_default();
        let out = progress(w, a, p, held, step, extra(step)).await.unwrap();
        if out.released.is_none() {
            continue;
        }
        // Every node the report completed waits, one approval each.
        while let Some(gate) = stored(w, p)
            .await
            .studio
            .and_then(|s| s.gate().map(str::to_owned))
        {
            let g = graph(w, p).await;
            assert_eq!(node(&g, &gate)["status"], "person_turn", "{gate}");
            approve(w, p, &gate).await;
            waited.push(gate);
        }
        // The claim ended: the next step takes the area again.
        token = None;
    }
    waited
}

/// Approval is offered whenever a node waits for the person, locked or not, and never on
/// `source`; a hand change of a node that is not complete approves nothing, so the agent's run
/// completing it goes on (M1, M2).
#[tokio::test]
async fn a_waiting_node_is_approved_locked_or_not() {
    let (w, _) = publishing_world().await;
    let o = olay(&w).await;
    let source = video_source(&w, &o, 10_000).await;
    let r = ready_with(&w, "locked-gate", &[&source]).await;
    studio::person::studio_set(
        &w.d,
        &w.ctx,
        input(
            json!({"project_id": r.p, "expected_revision": stored(&w, r.p).await.revision,
            "mode": "guided"}),
        ),
    )
    .await
    .unwrap();
    // The person trims the cut before the agent's edit run.
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    studio::edit_command(
        &w.d,
        &w.ctx,
        input(json!({"edit_id": r.edit_id, "expected_revision": rev,
            "commands": [{"op": "trim", "item": "c1", "out_ms": 3000,
                          "expect": {"in_ms": 0, "out_ms": 4000}}]})),
    )
    .await
    .unwrap();
    let edit = stored(&w, r.p)
        .await
        .studio
        .and_then(|s| s.nodes.get("edit").cloned());
    assert!(edit.is_none_or(|n| n.approved.is_none() && n.done.is_none()));
    // The agent's run completes the node: a guided completion, locked by the person.
    let done = run(&w, &r.a, r.p, &r.token, "edit", "done").await;
    assert_eq!(done.released.unwrap().awaits_person, "edit");
    let g = graph(&w, r.p).await;
    let edit = node(&g, "edit");
    assert_eq!(edit["status"], "person_turn");
    assert_eq!(edit["locked"], true);
    assert!(edit["actions"]["approve"]["fingerprint"].is_string());
    assert!(node(&g, "source")["actions"]["approve"].is_null());
    assert!(approve(&w, r.p, "edit").await.released);
    assert!(stored(&w, r.p).await.needs_agent(w.ctx.now));
}

/// A step the person sets before its node is complete is theirs, and the agent still finishes
/// the node: step 7 by hand, then the agent's step 8; an idea step before step 6; a photo's
/// text before step 12 (M2).
#[tokio::test]
async fn a_hand_change_before_a_node_is_complete_approves_nothing() {
    let (w, _) = publishing_world().await;
    let o = olay(&w).await;
    let source = video_source(&w, &o, 10_000).await;
    let a = agent(&w).await;
    let kind = |k: &str, aspect: &str| json!({"kind": k, "aspects": [aspect]});
    // Step 7 by hand, then step 8.
    let p = area(&w, "by-hand-7", &[&source]).await;
    let token = claim(&w, &a, &p).await.claim_token;
    for step in 1..=6 {
        let extra = if step == 3 {
            kind("video", "9x16")
        } else {
            json!({})
        };
        progress(&w, &a, p.id, &token, step, extra).await.unwrap();
    }
    step_edit(&w, p.id, 7, json!({"text": "Our opening line"}))
        .await
        .unwrap();
    let out = progress(
        &w,
        &a,
        p.id,
        &token,
        7,
        json!({"text": "The agent's opening"}),
    )
    .await
    .unwrap();
    assert!(out.locked.contains(&json!(7)));
    progress(
        &w,
        &a,
        p.id,
        &token,
        8,
        json!({"text": "The agent's script"}),
    )
    .await
    .unwrap();
    let g = graph(&w, p.id).await;
    assert!(node(&g, "script")["approved"].is_null());
    // An idea step before step 6.
    let p = area(&w, "by-hand-idea", &[&source]).await;
    let token = claim(&w, &a, &p).await.claim_token;
    for step in 1..=2 {
        progress(&w, &a, p.id, &token, step, json!({}))
            .await
            .unwrap();
    }
    let at = stored(&w, p.id).await.steps[1].at;
    step_edit(
        &w,
        p.id,
        2,
        json!({"expected_at": rfc(at), "output": "The person's angle"}),
    )
    .await
    .unwrap();
    for step in 3..=6 {
        let extra = if step == 3 {
            kind("video", "9x16")
        } else {
            json!({})
        };
        progress(&w, &a, p.id, &token, step, extra).await.unwrap();
    }
    // A photo's text before step 12.
    let p = area(&w, "by-hand-text", &[&source]).await;
    let token = claim(&w, &a, &p).await.claim_token;
    for step in 1..=7 {
        let extra = if step == 3 {
            kind("photo", "1x1")
        } else {
            json!({})
        };
        progress(&w, &a, p.id, &token, step, extra).await.unwrap();
    }
    step_edit(&w, p.id, 8, json!({"text": "The person's caption"}))
        .await
        .unwrap();
    for step in 8..=12 {
        progress(&w, &a, p.id, &token, step, json!({}))
            .await
            .unwrap();
    }
    let g = graph(&w, p.id).await;
    assert_eq!(node(&g, "text")["locked"], true);
    assert!(node(&g, "text")["approved"].is_null());
}

/// A format the person takes away drops the requests and records at its nodes, says so, and
/// holds nothing after: the delivery of the formats left goes through (M3).
#[tokio::test]
async fn a_format_taken_away_drops_what_was_at_it() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "reshape").await;
    let set = |aspects: Value, revision: u64| {
        studio::person::studio_set(
            &w.d,
            &w.ctx,
            input(json!({"project_id": r.p, "expected_revision": revision, "aspects": aspects})),
        )
    };
    set(json!(["9x16", "16x9"]), stored(&w, r.p).await.revision)
        .await
        .unwrap();
    content::area_redo(
        &w.d,
        &w.ctx,
        input(json!({"project_id": r.p, "note": "Wider framing", "node": "versions:16x9"})),
    )
    .await
    .unwrap();
    let out = set(json!(["9x16"]), stored(&w, r.p).await.revision)
        .await
        .unwrap();
    assert_eq!(out.dropped.requests.len(), 1);
    assert_eq!(out.dropped.requests[0].node, "versions:16x9");
    assert_eq!(
        out.dropped.requests[0].note.as_deref(),
        Some("Wider framing")
    );
    let p = stored(&w, r.p).await;
    assert!(p.redo.is_none());
    assert!(
        p.studio
            .as_ref()
            .is_none_or(|s| !s.nodes.contains_key("versions:16x9"))
    );
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    let cut = render(&w, &r, "cut", &mp4(1080, 1920, 4000, true), rev)
        .await
        .unwrap();
    deliver(
        &w,
        &r,
        "deliver",
        vec![reel(&w, cut.material.material_id, "Our workshop")],
    )
    .await
    .unwrap();
}

/// A step edit that changes nothing writes nothing: on a delivered production no post is taken
/// back and no redo stands; a real change then does (S1).
#[tokio::test]
async fn an_edit_that_changes_nothing_writes_nothing() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "no-op").await;
    let at = stored(&w, r.p).await.steps[7].at;
    step_edit(
        &w,
        r.p,
        8,
        json!({"expected_at": rfc(at), "text": "The person's script"}),
    )
    .await
    .unwrap();
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    let cut = render(&w, &r, "cut", &mp4(1080, 1920, 4000, true), rev)
        .await
        .unwrap();
    deliver(
        &w,
        &r,
        "deliver",
        vec![reel(&w, cut.material.material_id, "Our workshop")],
    )
    .await
    .unwrap();
    let before = stored(&w, r.p).await;
    let at = before.steps.iter().find(|s| s.step == 8).unwrap().at;
    let same = step_edit(
        &w,
        r.p,
        8,
        json!({"expected_at": rfc(at), "text": "The person's script"}),
    )
    .await
    .unwrap();
    assert_eq!(same["redo"], false);
    assert_eq!(same["revision"], json!(before.revision));
    let after = stored(&w, r.p).await;
    assert_eq!(after.revision, before.revision);
    assert!(after.redo.is_none());
    let changed = step_edit(
        &w,
        r.p,
        8,
        json!({"expected_at": rfc(at), "text": "Another script"}),
    )
    .await
    .unwrap();
    assert_eq!(changed["redo"], true);
    assert!(stored(&w, r.p).await.redo.is_some());
}

/// Guided mode holds every open production: a legacy one at each node it completes, a composed
/// one at its document node and its format branch too (S2).
#[tokio::test]
async fn guided_mode_holds_legacy_and_composed_productions() {
    let (w, _) = publishing_world().await;
    let o = olay(&w).await;
    let source = video_source(&w, &o, 8000).await;
    let a = agent(&w).await;
    let guided = |p: &ProductionProject| {
        studio::person::studio_set(
            &w.d,
            &w.ctx,
            input(json!({"project_id": p.id, "expected_revision": p.revision,
                "mode": "guided"})),
        )
    };
    // Legacy: no kind, no formats, no document.
    let p = area(&w, "guided-legacy", &[&source]).await;
    guided(&p).await.unwrap();
    let waited = guided_steps(&w, &a, p.id, 1..=14, |_| json!({})).await;
    assert_eq!(graph(&w, p.id).await["legacy"], true);
    assert_eq!(waited, ["idea", "script", "material", "edit"]);
    // Composed: a photo whose kind and format come at step 3, with no plan.
    let file = upload(&w, "photo.png", "image/png", &png(1600, 1600)).await;
    let mut image = jt_testkit::studio_contract::eligible_material(&o, file.id);
    image.mime = "image/png".into();
    {
        let mut t = w.uow.tenant(w.f.ws).await.unwrap();
        t.studio_materials()
            .insert_material(image.clone())
            .await
            .unwrap();
        t.commit().await.unwrap();
    }
    let p = area(&w, "guided-composed", &[&image]).await;
    guided(&p).await.unwrap();
    let waited = guided_steps(&w, &a, p.id, 1..=14, |step| {
        if step == 3 {
            json!({"kind": "photo", "aspects": ["1x1"]})
        } else {
            json!({})
        }
    })
    .await;
    assert_eq!(
        waited,
        ["idea", "material", "image", "text", "versions:1x1"]
    );
}

/// A finished production's model sub-nodes show the models that made its package: the attempt
/// counts from the delivery before the last (S7).
#[tokio::test]
async fn a_finished_production_shows_the_models_that_made_it() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "models-made").await;
    declare(
        &w,
        &r.a,
        json!([{"key": "tts-x", "label": "Voice", "provider": "Example", "kinds": ["voice"]}]),
    )
    .await;
    let mut voiced = plan(r.p, &r.token, "plan-voiced", 1, &r.source, 4000);
    voiced["voice"] = json!({"text": "A spoken line"});
    let out = studio::edit_plan(&w.d, &r.a, input(voiced)).await.unwrap();
    record(
        &w,
        &r.a,
        &r,
        json!({"node": "voice", "status": "done", "model_key": "tts-x", "job_kind": "voice",
            "outputs": {"material_ids": [Uuid::now_v7()]}}),
    )
    .await
    .unwrap();
    let cut = render(
        &w,
        &r,
        "narrated",
        &mp4(1080, 1920, 4000, true),
        out.edit.revision,
    )
    .await
    .unwrap();
    // Delivered a minute after the run.
    let later = Ctx {
        now: r.a.now + time::Duration::minutes(1),
        ..r.a.clone()
    };
    content::area_deliver(
        &w.d,
        &later,
        input(
            json!({"project_id": r.p, "claim_token": r.token, "request_key": "deliver",
            "summary": "Made the reel",
            "versions": [reel(&w, cut.material.material_id, "Our workshop, made with AI")]}),
        ),
    )
    .await
    .unwrap();
    let g = graph(&w, r.p).await;
    let model = g["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["key"] == "model" && n["id"].as_str().unwrap().starts_with("model:voice:"))
        .expect("the voice's model");
    assert_eq!(model["status"], "done_agent");
}

/// The node read's media: a source shows through its live proxy, with the proxy's type; an
/// erased proxy is not shown; a file that cannot be signed has no address and the read stands;
/// the clips to choose are sources, not the studio's renders (S5, note 6).
#[tokio::test]
async fn a_node_s_media_show_what_can_be_shown() {
    let (w, _) = publishing_world().await;
    let o = olay(&w).await;
    // A source recorded as a phone does (its material's type QuickTime's).
    let file = upload(&w, "clip.mp4", "video/mp4", &mp4(1920, 1080, 10_000, true)).await;
    let mut source = jt_testkit::studio_contract::eligible_material(&o, file.id);
    source.mime = "video/quicktime".into();
    {
        let mut t = w.uow.tenant(w.f.ws).await.unwrap();
        t.studio_materials()
            .insert_material(source.clone())
            .await
            .unwrap();
        t.commit().await.unwrap();
    }
    let r = ready_with(&w, "media", &[&source]).await;
    run(&w, &r.a, r.p, &r.token, "edit", "done").await;
    let px = proxy(&w, &r, "px", &source, &mp4(960, 540, 10_000, true))
        .await
        .unwrap();
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    let cut = render(&w, &r, "cut", &mp4(1080, 1920, 4000, true), rev)
        .await
        .unwrap();
    let proxy_file = {
        let mut t = w.uow.tenant(w.f.ws).await.unwrap();
        t.studio_materials()
            .get_material(px.material.material_id)
            .await
            .unwrap()
            .unwrap()
    };
    let n = node_read(&w, r.p, "edit").await.unwrap();
    let seen = &n["media"][source.id.to_string()];
    assert_eq!(seen["mime"], "video/mp4");
    assert!(
        seen["url"]
            .as_str()
            .unwrap()
            .ends_with(&format!("{}?purpose=preview", proxy_file.file_id))
    );
    let choices = n["choices"].as_array().unwrap();
    assert!(choices.contains(&json!(source.id)));
    assert!(!choices.contains(&json!(px.material.material_id)));
    assert!(!choices.contains(&json!(cut.material.material_id)));
    // The proxy erased: the source itself, with its own type.
    {
        let mut t = w.uow.tenant(w.f.ws).await.unwrap();
        let mut erased = proxy_file.clone();
        erased.erased_at = Some(w.ctx.now);
        erased.revision += 1;
        t.studio_materials()
            .update_material(erased, proxy_file.revision)
            .await
            .unwrap();
        t.commit().await.unwrap();
    }
    let n = node_read(&w, r.p, "edit").await.unwrap();
    let seen = &n["media"][source.id.to_string()];
    assert_eq!(seen["mime"], "video/quicktime");
    assert!(
        seen["url"]
            .as_str()
            .unwrap()
            .ends_with(&format!("{}?purpose=preview", file.id))
    );
    // The source's file gone from the store: no address, the read stands.
    jt_app::ports::files::FileStore::delete(&*w.d.files, w.f.ws, file.id)
        .await
        .unwrap();
    let n = node_read(&w, r.p, "edit").await.unwrap();
    assert!(n["media"][source.id.to_string()]["url"].is_null());
}

/// The graph and a node cost the same reads whatever the workspace's number of areas: no other
/// area is listed (S8).
#[tokio::test]
async fn a_graph_and_a_node_read_their_area_only() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "cost").await;
    let cost = |w: &World| (w.uow.studio_reads(), w.uow.area_rows_read());
    let measure = || async {
        let before = cost(&w);
        graph(&w, r.p).await;
        let after_graph = cost(&w);
        node_read(&w, r.p, "edit").await.unwrap();
        let after_node = cost(&w);
        (
            (after_graph.0 - before.0, after_graph.1 - before.1),
            (after_node.0 - after_graph.0, after_node.1 - after_graph.1),
        )
    };
    let one = measure().await;
    let o = olay(&w).await;
    let source = video_source(&w, &o, 8000).await;
    for n in 2..=6 {
        let p = area(&w, &format!("cost-{n}"), &[&source]).await;
        update_area(&w, p.id, |p| p.studio = Some(Default::default())).await;
    }
    assert_eq!(measure().await, one);
    assert_eq!((one.0.1, one.1.1), (0, 0), "no list of the areas");
}

/// "Stüdyoda aç" is offered only while the content module is installed (note 6).
#[tokio::test]
async fn the_studio_action_needs_the_content_module() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "module").await;
    let studio_of = || async {
        content::posts(&w.d, &w.ctx, input(json!({})))
            .await
            .unwrap()
            .rows
            .into_iter()
            .find(|row| row.area_id == Some(r.p))
            .unwrap()
            .actions
            .studio
    };
    assert!(studio_of().await.is_some());
    jt_app::usecases::modules::remove(&w.d, &w.ctx, jt_app::usecases::modules::CONTENT)
        .await
        .unwrap();
    assert!(studio_of().await.is_none());
}

/// Before its first package a legacy production's publish node waits for its last stage, each
/// on a lane of its own (note 6).
#[tokio::test]
async fn a_legacy_production_s_publish_nodes_follow_its_last_stage() {
    let (w, _) = publishing_world().await;
    let o = olay(&w).await;
    let source = video_source(&w, &o, 8000).await;
    let p = area(&w, "legacy-publish", &[&source]).await;
    update_area(&w, p.id, |p| {
        p.hints.aspects = vec![
            jt_studio::edit::Aspect::Tall,
            jt_studio::edit::Aspect::Square,
        ];
    })
    .await;
    let g = graph(&w, p.id).await;
    assert_eq!(g["legacy"], true);
    let publish: Vec<&Value> = g["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["key"] == "publish")
        .collect();
    assert_eq!(publish.len(), 2);
    let lanes: std::collections::BTreeSet<i64> = publish
        .iter()
        .map(|n| n["lane"].as_i64().unwrap())
        .collect();
    assert_eq!(lanes.len(), 2);
    for n in publish {
        if n["why"]["code"] == "previous" {
            assert_eq!(n["why"]["facts"]["node"], "edit");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// One's own file for a node (PR 4 after #468)
// ---------------------------------------------------------------------------------------------

/// A QuickTime movie as a phone records it, streamed by the person (`studio.file_stream`).
async fn movie(w: &World, key: &str) -> StoredFile {
    let mut bytes = mp4_box(b"ftyp", b"qt  \0\0\0\0qt  ");
    bytes.extend(mp4_box(b"mdat", &[7u8; 64]));
    let out = files::file_stream(
        &w.d,
        &w.ctx,
        files::FileStreamInput {
            request_key: key.into(),
            filename: "IMG_0001.MOV".into(),
            content_type: Some(files::QUICKTIME.into()),
            declared_len: None,
            content_range: None,
        },
        &mut jt_testkit::fakes::files::Chunks::of(&bytes),
    )
    .await
    .unwrap();
    match out {
        files::StreamOut::Stored(file) => file,
        files::StreamOut::Received(r) => panic!("not finished: {r:?}"),
    }
}

async fn node_files(
    w: &World,
    p: Uuid,
    node_id: &str,
    item: Option<&str>,
    files: &[&StoredFile],
) -> Result<(), AppError> {
    let mut target = json!({"kind": "node", "project_id": p, "node_id": node_id});
    if let Some(item) = item {
        target["item"] = json!(item);
    }
    content::files_add(
        &w.d,
        &w.ctx,
        input(
            json!({"request_key": format!("node-{}", Uuid::now_v7()), "target": target,
            "file_ids": files.iter().map(|f| f.id).collect::<Vec<_>>()}),
        ),
    )
    .await
    .map(|_| ())
}

/// A phone's QuickTime video goes to `source` only: it joins the sources, waiting for its share;
/// the same file anywhere else is refused by name; the graph offers the upload on the nodes that
/// take one.
#[tokio::test]
async fn a_quicktime_video_goes_to_the_source_only() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "own-source").await;
    let g = graph(&w, r.p).await;
    for id in ["source", "material", "cover", "versions:9x16"] {
        assert_eq!(
            node(&g, id)["actions"]["upload"],
            json!({"project_id": r.p, "node_id": id}),
            "{id}"
        );
    }
    assert!(node(&g, "idea")["actions"]["upload"].is_null());
    assert!(node(&g, "edit")["actions"]["upload"].is_null());
    let mov = movie(&w, "mov-1").await;
    let e = node_files(&w, r.p, "material", None, &[&mov])
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "source_only");
    node_files(&w, r.p, "source", None, &[&mov]).await.unwrap();
    let p = stored(&w, r.p).await;
    let added = p
        .sources
        .iter()
        .find(|s| s.material_id != r.source.id)
        .expect("the movie is a source")
        .material_id;
    assert!(p.pending_files.contains(&added));
    // A person's run at the source.
    let n = node_read(&w, r.p, "source").await.unwrap();
    assert!(
        n["history"]
            .as_array()
            .unwrap()
            .iter()
            .any(|h| h["code"] == "file")
    );
    let photo = upload(&w, "shot.png", "image/png", &png(1080, 1080)).await;
    let e = node_files(&w, r.p, "nowhere", None, &[&photo])
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "node_unknown");
}

/// The person's own cut is the format's render, made by the person: always fresh, the agent's
/// render of that format refused `render_locked`, the branch the person's.
#[tokio::test]
async fn a_person_s_own_cut_is_the_format_s_render() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "own-cut").await;
    let cut = upload(&w, "mine.mp4", "video/mp4", &mp4(1080, 1920, 4000, true)).await;
    let e = node_files(&w, r.p, "versions:9x16", Some("c1"), &[&cut])
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "not_for_node");
    node_files(&w, r.p, "versions:9x16", None, &[&cut])
        .await
        .unwrap();
    let edit = get(&w, &r.a, r.p).await.edit.unwrap();
    assert!(edit.renders["9x16"].fresh);
    let doc = {
        let mut t = w.uow.tenant(w.f.ws).await.unwrap();
        t.studio_edits().edit(r.edit_id).await.unwrap().unwrap()
    };
    assert_eq!(
        doc.document.renders["9x16"].by,
        jt_studio::edit::Maker::Person
    );
    let g = graph(&w, r.p).await;
    let branch = node(&g, "versions:9x16");
    assert_eq!(branch["locked"], true);
    // Its file waits for its share there.
    assert_eq!(branch["status"], "blocked");
    // The branch is the person's: the agent's cut is refused by the approval, and once a
    // request reaches the branch, by the person's render.
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    let e = render(&w, &r, "agent-cut", &mp4(1080, 1920, 4000, true), rev)
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "node_approved");
    content::area_redo(
        &w.d,
        &w.ctx,
        input(json!({"project_id": r.p, "note": "Another take", "node": "versions:9x16"})),
    )
    .await
    .unwrap();
    let e = render(&w, &r, "agent-cut-2", &mp4(1080, 1920, 4000, true), rev)
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "render_locked");
    // The person's own cover stands for every format.
    let cover = upload(&w, "cover.png", "image/png", &png(1080, 1920)).await;
    node_files(&w, r.p, "cover", None, &[&cover]).await.unwrap();
    let doc = {
        let mut t = w.uow.tenant(w.f.ws).await.unwrap();
        t.studio_edits().edit(r.edit_id).await.unwrap().unwrap()
    };
    assert_eq!(
        doc.document.renders["cover:9x16"].by,
        jt_studio::edit::Maker::Person
    );
}

// ---------------------------------------------------------------------------------------------
// The second review of the person's side (PR 4)
// ---------------------------------------------------------------------------------------------

/// The person gives material `id` its share (`İzin ver`).
async fn share(w: &World, id: jt_studio::MaterialId) {
    let m = {
        let mut t = w.uow.tenant(w.f.ws).await.unwrap();
        t.studio_materials()
            .get_material(id)
            .await
            .unwrap()
            .unwrap()
    };
    jt_app::usecases::materials::library::material_permission(
        &w.d,
        &w.ctx,
        input(json!({"material_id": id, "expected_revision": m.revision,
            "permission": "shareable"})),
    )
    .await
    .unwrap();
}

fn no_stale(g: &Value) {
    for n in g["nodes"].as_array().unwrap() {
        assert_ne!(n["status"], "stale", "{}", n["id"]);
    }
}

/// A person's own cover and cut are the area's own files, not its sources: nothing upstream goes
/// stale, the agent is not sent back, the person's approvals hold, and the own cut, once shared,
/// is the format's render the delivery takes (M1).
#[tokio::test]
async fn a_person_s_own_cut_and_cover_move_nothing_upstream() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "own-upstream").await;
    approve(&w, r.p, "idea").await;
    let cover = upload(&w, "cover.png", "image/png", &png(1080, 1920)).await;
    node_files(&w, r.p, "cover", None, &[&cover]).await.unwrap();
    let cut = upload(&w, "mine.mp4", "video/mp4", &mp4(1080, 1920, 4000, true)).await;
    node_files(&w, r.p, "versions:9x16", None, &[&cut])
        .await
        .unwrap();
    let g = graph(&w, r.p).await;
    no_stale(&g);
    assert!(node(&g, "idea")["approved"].is_object());
    assert_eq!(get(&w, &r.a, r.p).await.next.node, "publish");
    // The own files wait for their share at their nodes, not at the source.
    assert_eq!(node(&g, "versions:9x16")["status"], "blocked");
    assert!(
        node(&g, "source")["status"]
            .as_str()
            .unwrap()
            .starts_with("done")
    );
    let p = stored(&w, r.p).await;
    assert_eq!(p.sources.len(), 1);
    let own = p.studio.unwrap().own_files;
    assert_eq!(own.len(), 2);
    for id in &own {
        share(&w, *id).await;
    }
    assert!(stored(&w, r.p).await.pending_files.is_empty());
    let mine = {
        let mut t = w.uow.tenant(w.f.ws).await.unwrap();
        t.studio_materials()
            .material_by_file(cut.id)
            .await
            .unwrap()
            .unwrap()
            .id
    };
    deliver(&w, &r, "deliver", vec![reel(&w, mine, "Our workshop")])
        .await
        .unwrap();
}

/// A person's own photo for a photo item is the item's pick: nothing before the image node goes
/// stale and the approvals hold (M1).
#[tokio::test]
async fn a_person_s_own_photo_moves_nothing_upstream() {
    let (w, _) = publishing_world().await;
    let o = olay(&w).await;
    let file = upload(&w, "photo.png", "image/png", &png(1600, 1600)).await;
    let mut image = jt_testkit::studio_contract::eligible_material(&o, file.id);
    image.mime = "image/png".into();
    {
        let mut t = w.uow.tenant(w.f.ws).await.unwrap();
        t.studio_materials()
            .insert_material(image.clone())
            .await
            .unwrap();
        t.commit().await.unwrap();
    }
    let p = area(&w, "own-photo", &[&image]).await;
    let a = agent(&w).await;
    let token = claim(&w, &a, &p).await.claim_token;
    for step in 1..=9 {
        let extra = if step == 3 {
            json!({"kind": "photo", "aspects": ["1x1"]})
        } else {
            json!({})
        };
        progress(&w, &a, p.id, &token, step, extra).await.unwrap();
    }
    studio::edit_plan(
        &w.d,
        &a,
        input(
            json!({"project_id": p.id, "claim_token": token, "request_key": "plan",
            "expected_base": 0, "kind": "photo", "aspects": ["1x1"],
            "items": [{"id": "p1", "candidates": [{"id": "a", "material_id": image.id,
                "kind": "original"}], "pick": "a"}]}),
        ),
    )
    .await
    .unwrap();
    approve(&w, p.id, "idea").await;
    let mine = upload(&w, "mine.png", "image/png", &png(1080, 1080)).await;
    node_files(&w, p.id, "image", Some("p1"), &[&mine])
        .await
        .unwrap();
    let g = graph(&w, p.id).await;
    no_stale(&g);
    assert!(node(&g, "idea")["approved"].is_object());
    assert_eq!(node(&g, "image")["locked"], true);
    assert_ne!(get(&w, &a, p.id).await.next.node, "idea");
    assert_eq!(stored(&w, p.id).await.sources.len(), 1);
}

/// The agent's re-plan that drops a format keeps the person's request at it: it holds nothing
/// while the format is gone and holds again when it comes back (S1).
#[tokio::test]
async fn the_agent_s_plan_keeps_the_person_s_request() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "keep-request").await;
    let with = |key: &str, base: u32, aspects: Value| {
        let mut v = plan(r.p, &r.token, key, base, &r.source, 4000);
        v["aspects"] = aspects;
        v
    };
    studio::edit_plan(
        &w.d,
        &r.a,
        input(with("plan-2", 1, json!(["9x16", "16x9"]))),
    )
    .await
    .unwrap();
    content::area_redo(
        &w.d,
        &w.ctx,
        input(json!({"project_id": r.p, "note": "Wider framing", "node": "versions:16x9"})),
    )
    .await
    .unwrap();
    studio::edit_plan(&w.d, &r.a, input(with("plan-3", 2, json!(["9x16"]))))
        .await
        .unwrap();
    let redo = stored(&w, r.p).await.redo.unwrap();
    assert!(
        redo.items
            .iter()
            .any(|i| i.node.as_deref() == Some("versions:16x9") && i.answered_at.is_none())
    );
    studio::edit_plan(
        &w.d,
        &r.a,
        input(with("plan-4", 3, json!(["9x16", "16x9"]))),
    )
    .await
    .unwrap();
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    let cut = render(&w, &r, "cut", &mp4(1080, 1920, 4000, true), rev)
        .await
        .unwrap();
    let e = deliver(
        &w,
        &r,
        "deliver",
        vec![reel(&w, cut.material.material_id, "Our workshop")],
    )
    .await
    .unwrap_err();
    assert_eq!(reason(&e), "request_unanswered");
    assert_eq!(e.details["node"], "versions:16x9");
}

/// A guided wait at a node the production no longer draws strands nothing: a video source the
/// person adds turns an inferred photo into a video, the wait at `text` goes, the agent may go
/// on and no work item names it (S2).
#[tokio::test]
async fn a_wait_at_a_node_that_went_holds_nothing() {
    let (w, _) = publishing_world().await;
    let o = olay(&w).await;
    let file = upload(&w, "photo.png", "image/png", &png(1600, 1600)).await;
    let mut image = jt_testkit::studio_contract::eligible_material(&o, file.id);
    image.mime = "image/png".into();
    {
        let mut t = w.uow.tenant(w.f.ws).await.unwrap();
        t.studio_materials()
            .insert_material(image.clone())
            .await
            .unwrap();
        t.commit().await.unwrap();
    }
    let p = area(&w, "stranded", &[&image]).await;
    studio::person::studio_set(
        &w.d,
        &w.ctx,
        input(json!({"project_id": p.id, "expected_revision": p.revision, "mode": "guided"})),
    )
    .await
    .unwrap();
    let a = agent(&w).await;
    // Through step 9: `material`'s wait approved, the claim ended.
    let waited = guided_steps(&w, &a, p.id, 1..=9, |_| json!({})).await;
    assert_eq!(waited, ["idea", "material"]);
    let token = claim(&w, &a, &stored(&w, p.id).await).await.claim_token;
    for step in 10..=11 {
        progress(&w, &a, p.id, &token, step, json!({}))
            .await
            .unwrap();
    }
    let out = progress(&w, &a, p.id, &token, 12, json!({"text": "Our workshop"}))
        .await
        .unwrap();
    assert_eq!(out.released.unwrap().awaits_person, "text");
    let video = video_source(&w, &o, 8000).await;
    let at = stored(&w, p.id).await;
    projects::project_materials(
        &w.d,
        &w.ctx,
        input(json!({"project_id": p.id, "expected_revision": at.revision, "add": [video.id]})),
    )
    .await
    .unwrap();
    let at = stored(&w, p.id).await;
    assert!(at.studio.as_ref().unwrap().gate().is_none());
    assert!(at.needs_agent(w.ctx.now));
    let pending = work::pending(&w.d, &w.ctx).await.unwrap();
    assert!(!pending.items.iter().any(|i| matches!(
        &i.kind,
        WorkKind::ContentStepApproval { project_id, .. } if *project_id == p.id
    )));
}

/// A step the person writes before the rest of its node's steps approves nothing: the caption
/// before steps 7 and 8, step 6 before 3 to 5, step 8 before 7 (S3).
#[tokio::test]
async fn a_completing_step_written_first_approves_nothing() {
    let (w, _) = publishing_world().await;
    let o = olay(&w).await;
    let source = video_source(&w, &o, 10_000).await;
    let a = agent(&w).await;
    let kind = |k: &str, aspect: &str| json!({"kind": k, "aspects": [aspect]});
    // A photo's caption first.
    let p = area(&w, "caption-first", &[&source]).await;
    let token = claim(&w, &a, &p).await.claim_token;
    for step in 1..=6 {
        let extra = if step == 3 {
            kind("photo", "1x1")
        } else {
            json!({})
        };
        progress(&w, &a, p.id, &token, step, extra).await.unwrap();
    }
    step_edit(&w, p.id, 12, json!({"text": "The person's caption"}))
        .await
        .unwrap();
    for step in 7..=8 {
        progress(&w, &a, p.id, &token, step, json!({}))
            .await
            .unwrap();
    }
    // Step 6 before 3 to 5.
    let p = area(&w, "idea-first", &[&source]).await;
    let token = claim(&w, &a, &p).await.claim_token;
    for step in 1..=2 {
        progress(&w, &a, p.id, &token, step, json!({}))
            .await
            .unwrap();
    }
    step_edit(&w, p.id, 6, json!({"output": "The person's plan"}))
        .await
        .unwrap();
    for step in 3..=5 {
        let extra = if step == 3 {
            kind("video", "9x16")
        } else {
            json!({})
        };
        progress(&w, &a, p.id, &token, step, extra).await.unwrap();
    }
    // Step 8 before 7.
    let p = area(&w, "script-first", &[&source]).await;
    let token = claim(&w, &a, &p).await.claim_token;
    for step in 1..=6 {
        let extra = if step == 3 {
            kind("video", "9x16")
        } else {
            json!({})
        };
        progress(&w, &a, p.id, &token, step, extra).await.unwrap();
    }
    step_edit(&w, p.id, 8, json!({"text": "The person's script"}))
        .await
        .unwrap();
    progress(&w, &a, p.id, &token, 7, json!({})).await.unwrap();
}

/// A person's own file leaves a legacy production legacy: only the agent's runs end it (S4).
#[tokio::test]
async fn a_person_s_own_file_leaves_a_production_legacy() {
    let (w, _) = publishing_world().await;
    let o = olay(&w).await;
    let source = video_source(&w, &o, 8000).await;
    let p = area(&w, "legacy-own", &[&source]).await;
    let photo = upload(&w, "shot.png", "image/png", &png(1080, 1080)).await;
    node_files(&w, p.id, "source", None, &[&photo])
        .await
        .unwrap();
    assert_eq!(graph(&w, p.id).await["legacy"], true);
}

/// On a delivered production a person's own file takes the posts back and stands the redo when
/// its share is set, not before (S5).
#[tokio::test]
async fn an_own_file_changes_a_delivered_content_once_shared() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "own-delivered").await;
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    let agent_cut = render(&w, &r, "cut", &mp4(1080, 1920, 4000, true), rev)
        .await
        .unwrap();
    deliver(
        &w,
        &r,
        "deliver",
        vec![reel(&w, agent_cut.material.material_id, "Our workshop")],
    )
    .await
    .unwrap();
    // Bytes of the person's own (not the agent's cut again).
    let cut = upload(&w, "mine.mp4", "video/mp4", &mp4(1080, 1920, 4000, false)).await;
    node_files(&w, r.p, "versions:9x16", None, &[&cut])
        .await
        .unwrap();
    assert!(stored(&w, r.p).await.redo.is_none());

    let mine = stored(&w, r.p).await.studio.unwrap().own_files[0];
    share(&w, mine).await;
    let redo = stored(&w, r.p).await.redo.unwrap();
    assert!(
        redo.items
            .iter()
            .any(|i| i.kind == RedoKind::Edited && i.node.as_deref() == Some("versions:9x16"))
    );
}

/// The nodes one report completes wait as one: on a video composed without a document, step 10
/// completes `edit`, `voice` and `cover`, and one approval lets all three go (note).
#[tokio::test]
async fn the_nodes_one_report_completes_wait_as_one() {
    let (w, _) = publishing_world().await;
    let o = olay(&w).await;
    let source = video_source(&w, &o, 8000).await;
    let p = area(&w, "one-wait", &[&source]).await;
    studio::person::studio_set(
        &w.d,
        &w.ctx,
        input(json!({"project_id": p.id, "expected_revision": p.revision, "mode": "guided"})),
    )
    .await
    .unwrap();
    let a = agent(&w).await;
    let waited = guided_steps(&w, &a, p.id, 1..=14, |step| {
        if step == 3 {
            json!({"kind": "video", "aspects": ["9x16"]})
        } else {
            json!({})
        }
    })
    .await;
    assert_eq!(
        waited,
        ["idea", "script", "material", "cover", "versions:9x16"]
    );
    let g = graph(&w, p.id).await;
    for id in ["edit", "voice", "cover"] {
        assert!(node(&g, id)["approved"].is_object(), "{id}");
    }
}

/// `edit_changed` carries the current merged view on every path: a person's command (checked
/// before any post is taken back) and the agent's (M-panel 1).
#[tokio::test]
async fn edit_changed_carries_the_merged_view() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "changed").await;
    let seen = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    studio::edit_plan(
        &w.d,
        &r.a,
        input(plan(r.p, &r.token, "plan-2", 1, &r.source, 5000)),
    )
    .await
    .unwrap();
    let trim = json!([{"op": "trim", "item": "c1", "out_ms": 3000,
                       "expect": {"in_ms": 0, "out_ms": 4000}}]);
    let e = studio::edit_command(
        &w.d,
        &w.ctx,
        input(json!({"edit_id": r.edit_id, "expected_revision": seen, "commands": trim})),
    )
    .await
    .unwrap_err();
    assert_eq!(reason(&e), "edit_changed");
    assert!(e.details["merged"].is_object());
    let e = studio::edit_command(
        &w.d,
        &r.a,
        input(json!({"edit_id": r.edit_id, "expected_revision": seen,
            "claim_token": r.token, "commands": trim})),
    )
    .await
    .unwrap_err();
    assert_eq!(reason(&e), "edit_changed");
    assert!(e.details["merged"].is_object());
}

/// The history says which person entries are the viewer's own (`who.you`), and an agent's never
/// is (panel 2).
#[tokio::test]
async fn the_history_says_which_entries_are_the_viewer_s() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "you").await;
    let at = stored(&w, r.p).await.steps[7].at;
    step_edit(
        &w,
        r.p,
        8,
        json!({"expected_at": rfc(at), "text": "The person's script"}),
    )
    .await
    .unwrap();
    let n = node_read(&w, r.p, "script").await.unwrap();
    let history = n["history"].as_array().unwrap();
    assert!(
        history
            .iter()
            .any(|h| h["who"]["kind"] == "person" && h["who"]["you"] == true)
    );
    assert!(
        history
            .iter()
            .filter(|h| h["who"]["kind"] == "agent")
            .all(|h| h["who"]["you"] == false)
    );
}

/// `studio_set`'s precondition is the settings it touches: an agent's report in between never
/// refuses a mode switch; a setting changed since the revision the person saw is refused by
/// name with the area's revision (panel 3).
#[tokio::test]
async fn studio_set_checks_the_settings_it_touches() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "settings").await;
    let seen = stored(&w, r.p).await.revision;
    progress(&w, &r.a, r.p, &r.token, 10, json!({}))
        .await
        .unwrap();
    let set = |body: Value| {
        let mut body = body;
        body["project_id"] = json!(r.p);
        studio::person::studio_set(&w.d, &w.ctx, input(body))
    };
    set(json!({"expected_revision": seen, "aspects": ["9x16", "1x1"]}))
        .await
        .unwrap();
    // The mode was not touched since.
    set(json!({"expected_revision": seen, "mode": "guided"}))
        .await
        .unwrap();
    let e = set(json!({"expected_revision": seen, "aspects": ["9x16"]}))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "studio_changed");
    assert_eq!(e.details["settings"], json!(["aspects"]));
    assert_eq!(e.details["revision"], json!(stored(&w, r.p).await.revision));
}

// ---------------------------------------------------------------------------------------------
// A person's own files as an upload leaves them: not analysed yet
// ---------------------------------------------------------------------------------------------

/// An agent that takes the content and the materials work and that a routine reaches: with it a
/// person's file waits for its analysis, and the wakes for it are recorded. Its key and context.
async fn reachable_agent(w: &World) -> (jt_tenancy::ApiKeyId, Ctx) {
    use jt_app::ports::MembershipRow;
    use jt_app::ports::{ApiKeyRow, ApiKeyStatus};
    use jt_app::usecases::wake::{self, SetWake, WakeKind};
    use jt_tenancy::{ApiKeyId, Permission};
    use jt_tenancy::{MembershipId, MembershipStatus, RoleDef, RoleId};
    // The owner holds every permission (an agent takes what both its key and its issuer hold).
    let by = person(w);
    let role = RoleDef {
        id: RoleId::new_v7(),
        key: "studio-owner".into(),
        name: "Owner".into(),
        permissions: Permission::all().iter().copied().collect(),
        is_system: false,
    };
    let ws = w.f.ws;
    let now = w.ctx.now;
    w.uow.edit(|s| {
        s.memberships.push(MembershipRow {
            id: MembershipId::new_v7(),
            workspace_id: ws,
            user_id: Some(by),
            role_id: role.id,
            status: MembershipStatus::Active,
            invited_email: None,
            invite_token_hash: None,
            invite_expires_at: None,
            invited_by: None,
            created_at: now,
        });
        s.roles.push(jt_testkit::fakes::StoredRole {
            workspace_id: ws,
            role,
        });
    });
    let key = ApiKeyId::new_v7();
    let mut t = w.uow.tenant(w.f.ws).await.unwrap();
    t.api_keys()
        .insert(ApiKeyRow {
            id: key,
            workspace_id: w.f.ws,
            name: "studio agent".into(),
            prefix: "jt_live_wxyz".into(),
            key_hash: format!("hash-{}", Uuid::now_v7()),
            scopes: [
                Permission::WorkspaceRead,
                Permission::ContentWork,
                Permission::MaterialsWork,
            ]
            .into_iter()
            .collect(),
            issued_by: by,
            status: ApiKeyStatus::Active,
            created_at: w.ctx.now,
            scopes_at: None,
            last_used_at: None,
            revoked_at: None,
        })
        .await
        .unwrap();
    let (connection_id, _) = t
        .agent_connections()
        .upsert_on_initialize(AgentConnectionRow {
            id: AgentConnectionId::new_v7(),
            workspace_id: w.f.ws,
            api_key_id: key,
            client_name: "claude-code".into(),
            client_version: "2.1".into(),
            protocol_version: "2025-06-18".into(),
            first_seen_at: w.ctx.now,
            last_seen_at: w.ctx.now,
            tool_calls: 0,
        })
        .await
        .unwrap();
    t.commit().await.unwrap();
    wake::set(
        &w.d,
        &w.ctx,
        SetWake {
            api_key_id: key,
            kind: WakeKind::ClaudeRoutine,
            routine_id: Some("trig_01Studio".into()),
            token: Some("sk-ant-oat01-test-routine-token".into()),
            url: None,
            secret: None,
        },
    )
    .await
    .unwrap();
    let ctx = Ctx {
        actor: Actor::Agent {
            user_id: by,
            connection_id,
        },
        agent_connection_id: Some(connection_id),
        ..w.ctx.clone()
    };
    (key, ctx)
}

/// The materials agent `a` completes its analysis of material `id`, `depicts` found: with none
/// the person-upload rule shares it.
async fn analyse(w: &World, a: &Ctx, id: jt_studio::MaterialId, depicts: &[&str]) {
    use jt_app::usecases::materials::library;
    let m = {
        let mut t = w.uow.tenant(w.f.ws).await.unwrap();
        t.studio_materials()
            .get_material(id)
            .await
            .unwrap()
            .unwrap()
    };
    let claim = library::material_analysis_claim(
        &w.d,
        a,
        input(json!({"material_id": id, "expected_revision": m.revision})),
    )
    .await
    .unwrap();
    library::material_analysis_complete(
        &w.d,
        a,
        input(json!({"material_id": id, "claim_token": claim.claim_token,
            "expected_revision": claim.expected_revision, "description": "A clip",
            "labels": [], "date_source": "unknown", "depicts": depicts,
            "sensitive_checked": true})),
    )
    .await
    .unwrap();
}

/// The real order with a person's own cut and cover uploaded while the agent works a guided
/// production, before any analysis: each node blocked with `files_analysing` and the person's,
/// the file listed once; the agent's guided completion approved; the area held for the files
/// (the old claim gone, nothing offered); then the analysis (`depicts`: none, shared by rule;
/// else `files_permission` and the person's permission): the nodes the person's and done, the
/// area its agent's again with the `content_edited` wake, the agent's next step reported.
async fn own_files_come_back(key: &str, depicts: &[&str]) {
    let (w, _) = publishing_world().await;
    let (agent_key, a) = reachable_agent(&w).await;
    let o = olay(&w).await;
    let source = video_source(&w, &o, 10_000).await;
    let p = area(&w, key, &[&source]).await;
    let token = claim(&w, &a, &p).await.claim_token;
    for step in 1..=9 {
        let extra = if step == 3 {
            json!({"kind": "video", "aspects": ["9x16", "1x1"]})
        } else {
            json!({})
        };
        progress(&w, &a, p.id, &token, step, extra).await.unwrap();
    }
    let mut first = plan(p.id, &token, "plan-1", 0, &source, 4000);
    first["aspects"] = json!(["9x16", "1x1"]);
    studio::edit_plan(&w.d, &a, input(first)).await.unwrap();
    studio::person::studio_set(
        &w.d,
        &w.ctx,
        input(
            json!({"project_id": p.id, "expected_revision": stored(&w, p.id).await.revision,
            "mode": "guided"}),
        ),
    )
    .await
    .unwrap();
    // The person's own cut and cover, as their uploads leave them.
    let cut = upload(&w, "mine.mp4", "video/mp4", &mp4(1080, 1920, 4000, false)).await;
    node_files(&w, p.id, "versions:9x16", None, &[&cut])
        .await
        .unwrap();
    let cover = upload(&w, "cover.png", "image/png", &png(1080, 1920)).await;
    node_files(&w, p.id, "cover", None, &[&cover])
        .await
        .unwrap();
    let own = stored(&w, p.id).await.studio.unwrap().own_files;
    assert_eq!(own.len(), 2);
    let g = graph(&w, p.id).await;
    for (id, m) in [("versions:9x16", own[0]), ("cover", own[1])] {
        let n = node(&g, id);
        assert_eq!(n["status"], "blocked", "{id}");
        assert_eq!(n["why"]["code"], "files_analysing", "{id}");
        assert_eq!(n["why"]["facts"]["material_ids"], json!([m]), "{id}");
        assert_eq!(n["locked"], true, "{id}");
        assert!(
            n["by"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b["kind"] == "person" && b["you"] == true),
            "{id}: {}",
            n["by"]
        );
    }
    assert!(
        node(&g, "source")["status"]
            .as_str()
            .unwrap()
            .starts_with("done")
    );
    let read = node_read(&w, p.id, "cover").await.unwrap();
    assert_eq!(read["files"], json!([own[1]]));
    // The agent completes the edit: its guided completion ends the claim; the person approves.
    let done = run(&w, &a, p.id, &token, "edit", "done").await;
    assert_eq!(done.released.unwrap().awaits_person, "edit");
    assert!(approve(&w, p.id, "edit").await.released);
    // The files still wait: the old claim is gone and the area is not the agent's yet.
    let e = progress(&w, &a, p.id, &token, 10, json!({}))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
    assert!(!stored(&w, p.id).await.needs_agent(w.ctx.now));
    let offered = |out: &work::PendingOut| {
        out.items.iter().any(
            |i| matches!(&i.kind, WorkKind::ContentArea { project_id, .. } if *project_id == p.id),
        )
    };
    assert!(!offered(&work::pending(&w.d, &a).await.unwrap()));
    // The analysis.
    for id in &own {
        analyse(&w, &a, *id, depicts).await;
    }
    if !depicts.is_empty() {
        let g = graph(&w, p.id).await;
        for id in ["versions:9x16", "cover"] {
            assert_eq!(node(&g, id)["why"]["code"], "files_permission", "{id}");
        }
        assert!(!stored(&w, p.id).await.needs_agent(w.ctx.now));
        for id in &own {
            share(&w, *id).await;
        }
    }
    let g = graph(&w, p.id).await;
    for id in ["versions:9x16", "cover"] {
        assert_eq!(node(&g, id)["status"], "done_person", "{id}");
    }
    let at = stored(&w, p.id).await;
    assert!(at.pending_files.is_empty());
    assert!(at.needs_agent(w.ctx.now));
    let wakes = jt_app::usecases::wake::list(&w.d, &w.ctx).await.unwrap();
    let pending = wakes
        .agents
        .iter()
        .find(|x| x.api_key_id == agent_key)
        .and_then(|x| x.pending.clone())
        .expect("a wake is pending for the agent");
    assert!(
        pending
            .reasons
            .contains(&jt_app::ports::wake::WakeReason::ContentEdited),
        "{:?}",
        pending.reasons
    );
    assert!(offered(&work::pending(&w.d, &a).await.unwrap()));
    let token = claim(&w, &a, &at).await.claim_token;
    progress(&w, &a, p.id, &token, 10, json!({})).await.unwrap();
}

/// Shared by rule after their analysis, the person's own files give the area back to its agent
/// (faults 1 to 4).
#[tokio::test]
async fn own_files_shared_by_rule_give_the_area_back() {
    own_files_come_back("own-by-rule", &[]).await;
}

/// Held after their analysis (a face), the person's own files give the area back once the
/// person gives their permission (faults 1 to 4).
#[tokio::test]
async fn own_files_permitted_by_the_person_give_the_area_back() {
    own_files_come_back("own-by-person", &["face"]).await;
}

/// A file a person adds at the source of a production no agent touched reads as being analysed
/// there, by name (fault 1).
#[tokio::test]
async fn a_source_being_analysed_says_so() {
    let (w, _) = publishing_world().await;
    reachable_agent(&w).await;
    let o = olay(&w).await;
    let source = video_source(&w, &o, 8000).await;
    let p = area(&w, "analysing-source", &[&source]).await;
    let photo = upload(&w, "shot.png", "image/png", &png(1080, 1080)).await;
    node_files(&w, p.id, "source", None, &[&photo])
        .await
        .unwrap();
    let added = stored(&w, p.id).await.pending_files;
    assert_eq!(added.len(), 1);
    let g = graph(&w, p.id).await;
    let s = node(&g, "source");
    assert_eq!(s["status"], "blocked");
    assert_eq!(s["why"]["code"], "files_analysing");
    assert_eq!(s["why"]["facts"]["material_ids"], json!(added));
}

// ---------------------------------------------------------------------------------------------
// Follow-ups of the own files on a real server
// ---------------------------------------------------------------------------------------------

/// A material whose stored file is gone from the file store (a restore whose database is newer
/// than its files) costs only its preview: the posts list still draws its row, the studio graph
/// still reads, and a node still lists the file, with no address (follow-up 1).
#[tokio::test]
async fn a_file_gone_from_the_store_costs_only_its_preview() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "file-gone").await;
    jt_app::ports::files::FileStore::delete(&*w.d.files, w.f.ws, r.source.file_id)
        .await
        .unwrap();
    let page = content::posts(&w.d, &w.ctx, input(json!({})))
        .await
        .unwrap();
    let row = page
        .rows
        .iter()
        .find(|row| row.area_id == Some(r.p))
        .expect("the content's row");
    let cover = row.cover.as_ref().expect("the row's cover");
    assert_eq!(cover.material_id, r.source.id);
    assert!(cover.preview_url.is_none());
    assert!(cover.preview_expires_at.is_none());
    let g = graph(&w, r.p).await;
    assert!(!g["nodes"].as_array().unwrap().is_empty());
    let n = node_read(&w, r.p, "source").await.unwrap();
    assert_eq!(n["files"], json!([r.source.id]));
    assert!(n["media"][r.source.id.to_string()]["url"].is_null());
}

/// The agent registers its cover image for 9:16.
async fn agent_cover(w: &World, r: &Ready) {
    let file = upload(w, "cover.png", "image/png", &png(1080, 1920)).await;
    studio::render_add(
        &w.d,
        &r.a,
        input(
            json!({"project_id": r.p, "claim_token": r.token, "request_key": "agent-cover",
            "kind": "cover", "aspect": "9x16", "file_id": file.id}),
        ),
    )
    .await
    .unwrap();
}

fn makers(g: &Value, id: &str) -> Vec<Value> {
    node(g, id)["by"].as_array().unwrap().clone()
}

/// An own cover in place of the agent's is the person's alone: every cover the node shows is the
/// person's file (follow-up 2).
#[tokio::test]
async fn an_own_cover_in_place_of_the_agent_s_is_the_person_s_alone() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "own-cover-alone").await;
    agent_cover(&w, &r).await;
    let g = graph(&w, r.p).await;
    assert!(makers(&g, "cover").iter().any(|b| b["kind"] == "agent"));
    let mine = upload(&w, "mine.png", "image/png", &png(1200, 2133)).await;
    node_files(&w, r.p, "cover", None, &[&mine]).await.unwrap();
    let own = stored(&w, r.p).await.studio.unwrap().own_files[0];
    share(&w, own).await;
    let g = graph(&w, r.p).await;
    let by = makers(&g, "cover");
    assert_eq!(by.len(), 1, "{by:?}");
    assert_eq!(by[0]["kind"], "person");
    assert_eq!(by[0]["you"], true);
    assert_eq!(node(&g, "cover")["status"], "done_person");
}

/// A person's change of a field of the agent's cover, the agent's cover image still standing, is
/// credited to both (follow-up 2).
#[tokio::test]
async fn a_change_of_the_agent_s_cover_is_credited_to_both() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "cover-changed").await;
    agent_cover(&w, &r).await;
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    studio::edit_command(
        &w.d,
        &w.ctx,
        input(json!({"edit_id": r.edit_id, "expected_revision": rev,
            "commands": [{"op": "cover_set", "cover": {"item": "c1", "at_ms": 500},
                          "expect": null}]})),
    )
    .await
    .unwrap();
    let g = graph(&w, r.p).await;
    let by = makers(&g, "cover");
    assert!(by.iter().any(|b| b["kind"] == "agent"), "{by:?}");
    assert!(
        by.iter().any(|b| b["kind"] == "person" && b["you"] == true),
        "{by:?}"
    );
}

/// An own cut in place of the agent's is the person's alone at its branch (follow-up 2).
#[tokio::test]
async fn an_own_cut_in_place_of_the_agent_s_is_the_person_s_alone() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "own-cut-alone").await;
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    render(&w, &r, "cut", &mp4(1080, 1920, 4000, true), rev)
        .await
        .unwrap();
    let g = graph(&w, r.p).await;
    assert!(
        makers(&g, "versions:9x16")
            .iter()
            .any(|b| b["kind"] == "agent")
    );
    let mine = upload(&w, "mine.mp4", "video/mp4", &mp4(1080, 1920, 4000, false)).await;
    node_files(&w, r.p, "versions:9x16", None, &[&mine])
        .await
        .unwrap();
    let g = graph(&w, r.p).await;
    let by = makers(&g, "versions:9x16");
    assert_eq!(by.len(), 1, "{by:?}");
    assert_eq!(by[0]["kind"], "person");
    assert_eq!(by[0]["you"], true);
}

// ---------------------------------------------------------------------------------------------
// The person's own files after the agent re-plans
// ---------------------------------------------------------------------------------------------

/// An own cover and an own cut, shared, stay the person's and fresh when the agent re-plans (the
/// cut changes): the nodes are done and not stale, `next` passes them by, the renders are fresh,
/// the graph reads them done by the person, and once the agent redid what the plan changed the
/// delivery takes the own cut.
#[tokio::test]
async fn own_files_stay_fresh_after_a_re_plan() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "own-fresh").await;
    let cover = upload(&w, "mine.png", "image/png", &png(1200, 2133)).await;
    node_files(&w, r.p, "cover", None, &[&cover]).await.unwrap();
    let cut = upload(&w, "mine.mp4", "video/mp4", &mp4(1080, 1920, 4000, false)).await;
    node_files(&w, r.p, "versions:9x16", None, &[&cut])
        .await
        .unwrap();
    for id in stored(&w, r.p).await.studio.unwrap().own_files {
        share(&w, id).await;
    }
    // The agent re-plans: the cut changes.
    studio::edit_plan(
        &w.d,
        &r.a,
        input(plan(r.p, &r.token, "plan-2", 1, &r.source, 5000)),
    )
    .await
    .unwrap();
    let s = get(&w, &r.a, r.p).await;
    for id in ["cover", "versions:9x16"] {
        let n = s.nodes.iter().find(|n| n.id == id).unwrap();
        assert!(!n.stale, "{id}");
        assert_eq!(n.state, "done", "{id}");
        assert!(n.locked, "{id}");
    }
    let edit = s.edit.as_ref().unwrap();
    assert!(edit.renders["9x16"].fresh);
    assert!(edit.renders["cover:9x16"].fresh);
    assert_eq!(s.next.node, "edit");
    let g = graph(&w, r.p).await;
    for id in ["cover", "versions:9x16"] {
        assert_eq!(node(&g, id)["status"], "done_person", "{id}");
    }
    // What the plan changed is the agent's (the cut and its narration); the person's files are
    // not.
    run(&w, &r.a, r.p, &r.token, "edit", "done").await;
    run(&w, &r.a, r.p, &r.token, "voice", "skipped").await;
    let s = get(&w, &r.a, r.p).await;
    assert_eq!(s.next.node, "publish");
    assert!(s.nodes.iter().all(|n| !n.stale), "{:?}", s.nodes);
    let mine = {
        let mut t = w.uow.tenant(w.f.ws).await.unwrap();
        t.studio_materials()
            .material_by_file(cut.id)
            .await
            .unwrap()
            .unwrap()
            .id
    };
    deliver(&w, &r, "deliver", vec![reel(&w, mine, "Our workshop")])
        .await
        .unwrap();
}

/// The agent's own cover still goes stale when the cut it was made from changes: only the
/// person's files are always fresh.
#[tokio::test]
async fn the_agent_s_cover_still_goes_stale() {
    let (w, _) = publishing_world().await;
    let r = ready(&w, "agent-cover-stale").await;
    agent_cover(&w, &r).await;
    let rev = get(&w, &r.a, r.p).await.edit.unwrap().revision;
    studio::edit_command(
        &w.d,
        &r.a,
        input(
            json!({"edit_id": r.edit_id, "expected_revision": rev, "claim_token": r.token,
            "commands": [{"op": "cover_set", "cover": {"item": "c1", "at_ms": 1500}}]}),
        ),
    )
    .await
    .unwrap();
    let edit = get(&w, &r.a, r.p).await.edit.unwrap();
    assert!(!edit.renders["cover:9x16"].fresh);
}
