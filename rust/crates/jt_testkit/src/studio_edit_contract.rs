//! The content studio's repository contracts (`jt_app::ports::studio_edits`, `studio_runs`,
//! `studio_models`; design 2026-11-29 "İçerik üretim stüdyosu" §14.1), exercised by both
//! adapters: the in-memory fake (`tests/studio_edit_fakes.rs`) and PostgreSQL
//! (`jt_pg/tests/studio_edit_repos.rs`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use jt_app::error::ErrorCode;
use jt_app::ports::production_projects::{AreaHints, OpenedBy, ProductionProject};
use jt_app::ports::studio_edits::{EditLogRow, EditRecord};
use jt_app::ports::studio_models::{
    ModelPrice, ModelRow, ModelSettings, ModelSettingsRecord, ModelStatus, PriceUnit,
};
use jt_app::ports::studio_runs::{
    CostBasis, MAX_COST_MINOR, RunActor, RunCost, RunInputs, RunOutputs, RunRow, RunStatus,
    RunTotal,
};
use jt_app::ports::{ApiKeyRow, ApiKeyStatus, UnitOfWork};
use jt_studio::edit::{
    AreaMaterials, Aspect, EditActor, EditBase, EditDocument, Item, ItemId, JobKind, Medium,
    NodeKey, StudioKind,
};
use jt_studio::{EditId, FileId, MaterialId, StudioModelId, StudioRunId};
use jt_tenancy::{AgentConnectionId, ApiKeyId, Permission, UserId, WorkspaceId};
use serde_json::json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::fakes::FIXED_NOW;
use crate::inbox_contract::Fixture;

/// `FIXED_NOW` plus `m` minutes.
fn at(m: i64) -> OffsetDateTime {
    FIXED_NOW + Duration::minutes(m)
}

/// A new area of `ws`.
pub async fn area(uow: &dyn UnitOfWork, ws: WorkspaceId) -> Uuid {
    let p = ProductionProject {
        id: Uuid::now_v7(),
        workspace_id: ws,
        title: "Area".into(),
        brief: "A goal".into(),
        revision: 1,
        archived: false,
        sources: vec![],
        requests: vec![],
        outputs: vec![],
        production_ids: vec![],
        invalidated_production_ids: vec![],
        pending_files: vec![],
        olay_id: None,
        steps: vec![],
        created_at: FIXED_NOW,
        updated_at: FIXED_NOW,
        start_at: Some(FIXED_NOW),
        opened_by: OpenedBy::Human,
        requested_by: None,
        hints: AreaHints::default(),
        claim: None,
        progress: None,
        packages: vec![],
        redo: None,
        refused: 0,
        refusal: None,
        given_back: None,
        state: None,
        studio: None,
        unknown: BTreeMap::new(),
    };
    let mut t = uow.tenant(ws).await.unwrap();
    t.studio_projects()
        .save_project(p.clone(), None)
        .await
        .unwrap();
    t.commit().await.unwrap();
    p.id
}

/// A new active API key of `ws`, issued by `by`.
pub async fn api_key(uow: &dyn UnitOfWork, ws: WorkspaceId, by: UserId) -> ApiKeyId {
    let id = ApiKeyId::new_v7();
    let mut t = uow.tenant(ws).await.unwrap();
    t.api_keys()
        .insert(ApiKeyRow {
            id,
            workspace_id: ws,
            name: "agent".into(),
            prefix: "jt_live_abcd".into(),
            key_hash: format!("hash-{}", Uuid::now_v7()),
            scopes: BTreeSet::from([Permission::WorkspaceRead]),
            issued_by: by,
            status: ApiKeyStatus::Active,
            created_at: FIXED_NOW,
            scopes_at: None,
            last_used_at: None,
            revoked_at: None,
        })
        .await
        .unwrap();
    t.commit().await.unwrap();
    id
}

/// A video document after its first plan: two clips of materials the area holds.
pub fn document() -> EditDocument {
    let (a, b) = (MaterialId::new_v7(), MaterialId::new_v7());
    let clip = |id: &str, m: MaterialId| Item {
        id: ItemId::new(id),
        material_id: Some(m),
        in_ms: 0,
        out_ms: 3000,
        label: format!("Clip {id}"),
        frames: BTreeMap::new(),
        candidates: vec![],
        pick: None,
    };
    let mut doc = EditDocument::new(StudioKind::Video);
    doc.plan(
        EditBase {
            number: 0,
            by: AgentConnectionId::new_v7(),
            at: FIXED_NOW,
            run_id: None,
            aspects: vec![Aspect::Tall],
            items: vec![clip("c1", a), clip("c2", b)],
            captions: vec![],
            overlays: vec![],
            voice: None,
            music: None,
            cover: None,
        },
        0,
        &AreaMaterials::new([(a, Medium::Video), (b, Medium::Video)]),
    )
    .expect("a valid plan");
    doc
}

pub fn record(project_id: Uuid) -> EditRecord {
    EditRecord {
        id: EditId::new_v7(),
        project_id,
        document: document(),
        created_at: FIXED_NOW,
        updated_at: FIXED_NOW,
    }
}

pub fn log_row(edit_id: EditId, revision: u64) -> EditLogRow {
    EditLogRow {
        edit_id,
        revision,
        // The same row for the same document and revision.
        actor: EditActor::Agent {
            connection_id: AgentConnectionId(edit_id.0),
        },
        commands: vec![json!({"op": "trim", "item": "c1", "in_ms": 100})],
        base_number: 1,
        fingerprints: BTreeMap::from([("9x16".to_owned(), "0123456789abcdef".to_owned())]),
        duration_ms: 5900,
        at: at(revision as i64),
        redacted_at: None,
    }
}

/// A running run of an agent at the `edit` node of `project_id`, started at `at(minute)`.
pub fn run(project_id: Uuid, minute: i64) -> RunRow {
    RunRow {
        id: StudioRunId::new_v7(),
        project_id,
        node: NodeKey::Edit,
        aspect: None,
        step: Some(10),
        actor: RunActor::Agent,
        agent_connection_id: Some(AgentConnectionId::new_v7()),
        api_key_id: Some(ApiKeyId::new_v7()),
        user_id: None,
        tool: "ffmpeg".into(),
        model_id: None,
        model_key: None,
        job_kind: None,
        status: RunStatus::Running,
        cost: None,
        deviation: false,
        inputs: RunInputs {
            material_ids: vec![MaterialId::new_v7()],
            file_ids: vec![],
            edit_revision: Some(1),
        },
        outputs: RunOutputs::default(),
        prompt: None,
        params: Some(json!({"crf": 20})),
        summary: None,
        error_code: None,
        request_key: format!("run-{}", Uuid::now_v7()),
        started_at: at(minute),
        finished_at: None,
        revision: 1,
        redacted_at: None,
    }
}

/// `row` finished `status` at `at(minute)` with `cost`.
pub fn finished(row: &RunRow, status: RunStatus, cost: Option<RunCost>, minute: i64) -> RunRow {
    RunRow {
        status,
        cost,
        finished_at: Some(at(minute)),
        summary: Some("Cut to the beat.".into()),
        outputs: RunOutputs {
            material_ids: vec![MaterialId::new_v7()],
            edit_revision: Some(2),
        },
        revision: row.revision + 1,
        ..row.clone()
    }
}

fn cost(amount_minor: u64, currency: &str, basis: CostBasis) -> Option<RunCost> {
    Some(RunCost {
        amount_minor,
        currency: currency.into(),
        basis,
    })
}

pub fn model(api_key_id: ApiKeyId, key: &str) -> ModelRow {
    ModelRow {
        id: StudioModelId::new_v7(),
        api_key_id,
        key: key.into(),
        label: "A model".into(),
        provider: "A provider".into(),
        kinds: vec![JobKind::VideoGen, JobKind::ImageGen],
        price: Some(ModelPrice {
            amount_minor: 12,
            currency: "USD".into(),
            unit: PriceUnit::Second,
        }),
        note: String::new(),
        status: ModelStatus::Live,
        declared_at: FIXED_NOW,
        updated_at: FIXED_NOW,
    }
}

fn code<T: std::fmt::Debug>(r: Result<T, jt_app::error::AppError>) -> ErrorCode {
    r.expect_err("refused").code
}

/// One document per area, written at the revision after the stored one; a stale or skipped
/// revision, a second document for the area, an area the workspace does not hold and a document
/// past its size are refused; the documents of several areas read at once.
pub async fn edit_documents_follow_their_revision(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let (a1, a2) = (area(&*f.uow, f.ws).await, area(&*f.uow, f.ws).await);
    let first = record(a1);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    t.studio_edits().save_edit(&first, None).await.unwrap();
    t.commit().await.unwrap();

    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.studio_edits().edit(first.id).await.unwrap(),
        Some(first.clone())
    );
    assert_eq!(
        t.studio_edits().lock_edit(first.id).await.unwrap(),
        Some(first.clone())
    );
    assert_eq!(
        t.studio_edits().edit_of_area(a1).await.unwrap(),
        Some(first.clone())
    );
    assert_eq!(t.studio_edits().edit_of_area(a2).await.unwrap(), None);
    drop(t);

    // A second document for the area is refused, and so is a taken id.
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        code(t.studio_edits().save_edit(&record(a1), None).await),
        ErrorCode::Conflict
    );
    drop(t);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let taken = EditRecord {
        project_id: a2,
        ..first.clone()
    };
    assert_eq!(
        code(t.studio_edits().save_edit(&taken, None).await),
        ErrorCode::Conflict
    );
    drop(t);
    // An area the workspace does not hold.
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        code(
            t.studio_edits()
                .save_edit(&record(Uuid::now_v7()), None)
                .await
        ),
        ErrorCode::Internal
    );
    drop(t);

    // A document's kind is its own for good.
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let mut other_kind = first.clone();
    other_kind.document.revision = 2;
    other_kind.document.kind = match first.document.kind {
        jt_studio::edit::StudioKind::Video => jt_studio::edit::StudioKind::Photo,
        jt_studio::edit::StudioKind::Photo => jt_studio::edit::StudioKind::Video,
    };
    assert_eq!(
        code(t.studio_edits().save_edit(&other_kind, Some(1)).await),
        ErrorCode::Conflict
    );
    drop(t);

    // The next revision follows; its area and creation time stay.
    let mut next = first.clone();
    next.document.revision = 2;
    next.document.changed.insert("edit".into(), 2);
    next.updated_at = at(5);
    let mut moved = next.clone();
    moved.project_id = a2;
    moved.created_at = at(9);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    t.studio_edits().save_edit(&moved, Some(1)).await.unwrap();
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.studio_edits().edit(first.id).await.unwrap(),
        Some(next.clone())
    );
    drop(t);
    // A stale expectation, a skipped revision and an unknown document are refused.
    for (doc_revision, expected) in [(2, Some(1)), (4, Some(2)), (3, Some(1))] {
        let mut stale = next.clone();
        stale.document.revision = doc_revision;
        let mut t = f.uow.tenant(f.ws).await.unwrap();
        assert_eq!(
            code(t.studio_edits().save_edit(&stale, expected).await),
            ErrorCode::Conflict,
            "{doc_revision} after {expected:?}"
        );
    }
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let mut unknown = record(a2);
    unknown.document.revision = 2;
    assert_eq!(
        code(t.studio_edits().save_edit(&unknown, Some(1)).await),
        ErrorCode::Conflict
    );
    drop(t);
    // A document past the store's size.
    let mut big = record(a2);
    big.document
        .unknown
        .insert("padding".into(), json!("x".repeat(400_000)));
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        code(t.studio_edits().save_edit(&big, None).await),
        ErrorCode::Internal
    );
    drop(t);

    // The documents of several areas in one read, by id.
    let second = record(a2);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    t.studio_edits().save_edit(&second, None).await.unwrap();
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let mut expected = vec![next, second];
    expected.sort_by_key(|r| r.id);
    assert_eq!(
        t.studio_edits()
            .edits_of_areas(&[a1, a2, Uuid::now_v7()])
            .await
            .unwrap(),
        expected
    );
    assert!(
        t.studio_edits()
            .edits_of_areas(&[])
            .await
            .unwrap()
            .is_empty()
    );
    // Their conflicts counted as stored, with no document decoded.
    let counts = t
        .studio_edits()
        .conflict_counts(&[a1, a2, Uuid::now_v7()])
        .await
        .unwrap();
    let mut want: Vec<_> = expected
        .iter()
        .map(|r| {
            let n = r
                .document
                .overrides
                .iter()
                .filter(|o| o.state == jt_studio::edit::OverrideState::Conflict)
                .count();
            (r.project_id, r.id, n)
        })
        .collect();
    want.sort_by_key(|x| x.1);
    assert_eq!(counts, want);
    assert!(
        t.studio_edits()
            .conflict_counts(&[])
            .await
            .unwrap()
            .is_empty()
    );
}

/// A revision's row is written once; it names a document of the workspace; the log reads newest
/// first, in pages.
pub async fn the_edit_log_is_written_once_per_revision(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let a = area(&*f.uow, f.ws).await;
    let doc = record(a);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    t.studio_edits().save_edit(&doc, None).await.unwrap();
    for revision in 1..=5 {
        t.studio_edits()
            .append_edit_log(&log_row(doc.id, revision))
            .await
            .unwrap();
    }
    t.commit().await.unwrap();

    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.studio_edits().edit_log_row(doc.id, 3).await.unwrap(),
        Some(log_row(doc.id, 3))
    );
    assert_eq!(
        t.studio_edits().edit_log_row(doc.id, 9).await.unwrap(),
        None
    );
    let page = t.studio_edits().edit_log(doc.id, None, 2).await.unwrap();
    assert_eq!(page.iter().map(|r| r.revision).collect::<Vec<_>>(), [5, 4]);
    let rest = t
        .studio_edits()
        .edit_log(doc.id, Some(4), 10)
        .await
        .unwrap();
    assert_eq!(
        rest.iter().map(|r| r.revision).collect::<Vec<_>>(),
        [3, 2, 1]
    );
    drop(t);
    // Once per revision.
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        code(t.studio_edits().append_edit_log(&log_row(doc.id, 3)).await),
        ErrorCode::Conflict
    );
    drop(t);
    // A document the workspace does not hold; a row with no command.
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        code(
            t.studio_edits()
                .append_edit_log(&log_row(EditId::new_v7(), 1))
                .await
        ),
        ErrorCode::Internal
    );
    drop(t);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let empty = EditLogRow {
        commands: vec![],
        ..log_row(doc.id, 6)
    };
    assert_eq!(
        code(t.studio_edits().append_edit_log(&empty).await),
        ErrorCode::Internal
    );
    drop(t);

    // A person's erasure takes the texts out of every row once, stamped; the rest stays. Times
    // read back to the microsecond.
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let texts = EditLogRow {
        commands: vec![
            json!({"op": "caption_edit", "target": {"kind": "cue", "id": "k1"},
                              "text": "A name", "expect": "Before"}),
        ],
        at: at(6) + Duration::nanoseconds(1_500),
        ..log_row(doc.id, 6)
    };
    t.studio_edits().append_edit_log(&texts).await.unwrap();
    assert_eq!(
        t.studio_edits()
            .redact_edit_log(doc.id, at(30))
            .await
            .unwrap(),
        6
    );
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let row = t
        .studio_edits()
        .edit_log_row(doc.id, 6)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        row,
        EditLogRow {
            commands: vec![
                json!({"op": "caption_edit", "target": {"kind": "cue", "id": "k1"},
                                  "text": "", "expect": ""})
            ],
            at: at(6) + Duration::microseconds(1),
            redacted_at: Some(at(30)),
            ..texts.clone()
        }
    );
    assert_eq!(
        t.studio_edits().edit_log_row(doc.id, 3).await.unwrap(),
        Some(EditLogRow {
            redacted_at: Some(at(30)),
            ..log_row(doc.id, 3)
        })
    );
    assert_eq!(
        t.studio_edits()
            .redact_edit_log(doc.id, at(31))
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        t.studio_edits()
            .redact_edit_log(EditId::new_v7(), at(31))
            .await
            .unwrap(),
        0
    );
}

/// A run is written running and finished once, keeping its place; a finished run, a moved
/// revision, a taken request key, an area the workspace does not hold and a broken rule are
/// refused; the area's runs read newest first, and their costs sum per node and currency.
pub async fn runs_are_finished_once(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let a = area(&*f.uow, f.ws).await;
    let running = run(a, 0);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    t.studio_runs().insert_run(&running).await.unwrap();
    t.commit().await.unwrap();

    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.studio_runs().run(running.id).await.unwrap(),
        Some(running.clone())
    );
    assert_eq!(
        t.studio_runs()
            .run_by_request_key(&running.request_key)
            .await
            .unwrap(),
        Some(running.clone())
    );
    drop(t);

    // Finished: the place it worked at and who did it stay as they were.
    let done = finished(
        &running,
        RunStatus::Done,
        cost(150, "USD", CostBasis::Declared),
        3,
    );
    let mut sent = done.clone();
    sent.node = NodeKey::Cover;
    sent.request_key = "another".into();
    sent.started_at = at(30);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    t.studio_runs().finish_run(&sent, 1).await.unwrap();
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.studio_runs().run(running.id).await.unwrap(),
        Some(done.clone())
    );
    drop(t);
    // Never again; nor at a moved revision; nor an unknown run.
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let again = finished(&done, RunStatus::Failed, None, 4);
    assert_eq!(
        code(t.studio_runs().finish_run(&again, 2).await),
        ErrorCode::Conflict
    );
    drop(t);
    let other = run(a, 1);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    t.studio_runs().insert_run(&other).await.unwrap();
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let skipped = finished(&other, RunStatus::Skipped, None, 2);
    assert_eq!(
        code(t.studio_runs().finish_run(&skipped, 7).await),
        ErrorCode::Conflict
    );
    drop(t);
    // A finish writes the revision after the one it read, no other.
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let jumped = RunRow {
        revision: 3,
        ..finished(&other, RunStatus::Skipped, None, 2)
    };
    assert_eq!(
        code(t.studio_runs().finish_run(&jumped, 1).await),
        ErrorCode::Conflict
    );
    drop(t);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        code(
            t.studio_runs()
                .finish_run(&finished(&run(a, 0), RunStatus::Done, None, 1), 1)
                .await
        ),
        ErrorCode::NotFound
    );
    drop(t);
    // Refused writes: a taken request key, an unknown area, a finished run with no end, a
    // person's run naming a key, a bad currency.
    let refusals: Vec<(RunRow, ErrorCode)> = vec![
        (
            RunRow {
                request_key: running.request_key.clone(),
                ..run(a, 2)
            },
            ErrorCode::Conflict,
        ),
        (run(Uuid::now_v7(), 2), ErrorCode::Internal),
        (
            RunRow {
                status: RunStatus::Done,
                ..run(a, 2)
            },
            ErrorCode::Internal,
        ),
        (
            RunRow {
                actor: RunActor::Person,
                agent_connection_id: None,
                user_id: Some(f.user),
                ..run(a, 2)
            },
            ErrorCode::Internal,
        ),
        (
            RunRow {
                cost: cost(5, "usd", CostBasis::Declared),
                ..run(a, 2)
            },
            ErrorCode::Internal,
        ),
        (
            RunRow {
                cost: cost(MAX_COST_MINOR + 1, "USD", CostBasis::Declared),
                ..run(a, 2)
            },
            ErrorCode::Internal,
        ),
    ];
    for (row, expected) in refusals {
        let mut t = f.uow.tenant(f.ws).await.unwrap();
        assert_eq!(
            code(t.studio_runs().insert_run(&row).await),
            expected,
            "{row:?}"
        );
    }

    // More finished runs, then the area's list and its totals.
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let voice = RunRow {
        node: NodeKey::Voice,
        ..finished(
            &run(a, 5),
            RunStatus::Done,
            cost(40, "USD", CostBasis::Estimated),
            6,
        )
    };
    let voice_try = RunRow {
        node: NodeKey::Voice,
        ..finished(
            &run(a, 7),
            RunStatus::Failed,
            cost(10, "USD", CostBasis::Declared),
            8,
        )
    };
    let in_lira = finished(
        &run(a, 9),
        RunStatus::Done,
        cost(300, "TRY", CostBasis::Declared),
        9,
    );
    let person = RunRow {
        actor: RunActor::Person,
        agent_connection_id: None,
        api_key_id: None,
        user_id: Some(f.user),
        tool: "upload".into(),
        node: NodeKey::Source,
        ..finished(&run(a, 10), RunStatus::Done, None, 10)
    };
    for row in [&voice, &voice_try, &in_lira, &person] {
        t.studio_runs().insert_run(row).await.unwrap();
    }
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let list = t.studio_runs().runs_of_area(a, 3).await.unwrap();
    assert_eq!(
        list.iter().map(|r| r.id).collect::<Vec<_>>(),
        [person.id, in_lira.id, voice_try.id]
    );
    assert_eq!(t.studio_runs().runs_of_area(a, 100).await.unwrap().len(), 6);
    assert_eq!(
        t.studio_runs().run_totals(a).await.unwrap(),
        [
            RunTotal {
                node: NodeKey::Edit,
                currency: "TRY".into(),
                amount_minor: 300,
                estimated: false,
            },
            RunTotal {
                node: NodeKey::Edit,
                currency: "USD".into(),
                amount_minor: 150,
                estimated: false,
            },
            RunTotal {
                node: NodeKey::Voice,
                currency: "USD".into(),
                amount_minor: 50,
                estimated: true,
            },
        ]
    );
    drop(t);

    // A person's erasure clears every run's prompt, settings and summary, once, stamped; the
    // rest of a finished run stays as it was, and it still never finishes again.
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(t.studio_runs().redact_runs(a, at(20)).await.unwrap(), 6);
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    for r in t.studio_runs().runs_of_area(a, 100).await.unwrap() {
        assert_eq!(
            (r.prompt, r.params, r.summary, r.redacted_at),
            (None, None, None, Some(at(20)))
        );
    }
    assert_eq!(
        t.studio_runs().run(done.id).await.unwrap(),
        Some(RunRow {
            prompt: None,
            params: None,
            summary: None,
            redacted_at: Some(at(20)),
            ..done.clone()
        })
    );
    assert_eq!(t.studio_runs().redact_runs(a, at(21)).await.unwrap(), 0);
    let again = finished(&done, RunStatus::Failed, None, 22);
    assert_eq!(
        code(t.studio_runs().finish_run(&again, 2).await),
        ErrorCode::Conflict
    );
    drop(t);
    // A run redacted while it ran stays redacted when its agent finishes it with its whole row.
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let late = RunRow {
        prompt: Some("A prompt naming someone".into()),
        params: Some(json!({"seed": 7})),
        ..finished(&other, RunStatus::Done, None, 23)
    };
    t.studio_runs().finish_run(&late, 1).await.unwrap();
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let read = t.studio_runs().run(other.id).await.unwrap().unwrap();
    assert_eq!(
        (read.prompt, read.params, read.summary, read.redacted_at),
        (None, None, None, Some(at(20)))
    );
    assert_eq!(read.status, RunStatus::Done);
}

/// A key's models, one per key of the agent's: written over by id, their API key and first
/// declaration kept; a key's model twice, an API key the workspace does not hold and a broken rule
/// are refused. The settings move one revision at a time.
pub async fn models_and_their_settings(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let (k1, k2) = (
        api_key(&*f.uow, f.ws, f.user).await,
        api_key(&*f.uow, f.ws, f.user).await,
    );
    let (video, image, same_on_k2) = (
        model(k1, "vendor/video-1"),
        model(k1, "vendor/image-2"),
        model(k2, "vendor/video-1"),
    );
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    for m in [&video, &image, &same_on_k2] {
        t.studio_models().save_model(m).await.unwrap();
    }
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let mut expected = vec![video.clone(), image.clone(), same_on_k2.clone()];
    expected.sort_by(|a, b| (a.api_key_id, &a.key).cmp(&(b.api_key_id, &b.key)));
    assert_eq!(t.studio_models().models().await.unwrap(), expected);
    drop(t);

    // Retired, relabelled: written over; its API key and first declaration stay.
    let retired = ModelRow {
        status: ModelStatus::Retired,
        label: "Old model".into(),
        price: None,
        updated_at: FIXED_NOW + Duration::hours(1),
        declared_at: FIXED_NOW + Duration::hours(1),
        ..video.clone()
    };
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    t.studio_models().save_model(&retired).await.unwrap();
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let read = t
        .studio_models()
        .models()
        .await
        .unwrap()
        .into_iter()
        .find(|m| m.id == video.id)
        .unwrap();
    assert_eq!(
        read,
        ModelRow {
            declared_at: FIXED_NOW,
            ..retired
        }
    );
    drop(t);
    // Refused: a key's model twice, an unknown API key, no job kind, a key with a space.
    let refusals: Vec<(ModelRow, ErrorCode)> = vec![
        (model(k1, "vendor/image-2"), ErrorCode::Conflict),
        (model(ApiKeyId::new_v7(), "vendor/x"), ErrorCode::Internal),
        (
            ModelRow {
                kinds: vec![],
                ..model(k1, "vendor/y")
            },
            ErrorCode::Internal,
        ),
        (model(k1, "a key"), ErrorCode::Internal),
    ];
    for (row, expected) in refusals {
        let mut t = f.uow.tenant(f.ws).await.unwrap();
        assert_eq!(
            code(t.studio_models().save_model(&row).await),
            expected,
            "{row:?}"
        );
    }

    // The settings: revision 1, then 2; a repeated or skipped revision is refused.
    let settings = |revision: u64| ModelSettingsRecord {
        settings: ModelSettings {
            defaults: BTreeMap::from([(JobKind::VideoGen, video.id)]),
            declared: BTreeMap::from([(k1, FIXED_NOW), (k2, FIXED_NOW + Duration::minutes(1))]),
            unknown: BTreeMap::new(),
        },
        revision,
        updated_at: FIXED_NOW + Duration::minutes(revision as i64),
    };
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(t.studio_models().model_settings().await.unwrap(), None);
    t.studio_models()
        .save_model_settings(&settings(1))
        .await
        .unwrap();
    t.commit().await.unwrap();
    for refused in [1, 3] {
        let mut t = f.uow.tenant(f.ws).await.unwrap();
        assert_eq!(
            code(
                t.studio_models()
                    .save_model_settings(&settings(refused))
                    .await
            ),
            ErrorCode::Conflict,
            "{refused}"
        );
    }
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    t.studio_models()
        .save_model_settings(&settings(2))
        .await
        .unwrap();
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.studio_models().model_settings().await.unwrap(),
        Some(settings(2))
    );
}

/// Every row is its workspace's: another workspace reads none of them, and cannot name the
/// first one's area, document or API key.
pub async fn rows_are_workspace_scoped(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let a = area(&*f.uow, f.ws).await;
    let key = api_key(&*f.uow, f.ws, f.user).await;
    let doc = record(a);
    let r = run(a, 0);
    let m = model(key, "vendor/video-1");
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    t.studio_edits().save_edit(&doc, None).await.unwrap();
    t.studio_edits()
        .append_edit_log(&log_row(doc.id, 1))
        .await
        .unwrap();
    t.studio_runs().insert_run(&r).await.unwrap();
    t.studio_models().save_model(&m).await.unwrap();
    t.studio_models()
        .save_model_settings(&ModelSettingsRecord {
            settings: ModelSettings::default(),
            revision: 1,
            updated_at: FIXED_NOW,
        })
        .await
        .unwrap();
    t.commit().await.unwrap();

    let mut o = f.uow.tenant(f.other).await.unwrap();
    assert_eq!(o.studio_edits().edit(doc.id).await.unwrap(), None);
    assert_eq!(o.studio_edits().edit_of_area(a).await.unwrap(), None);
    assert!(
        o.studio_edits()
            .edits_of_areas(&[a])
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        o.studio_edits().edit_log_row(doc.id, 1).await.unwrap(),
        None
    );
    assert!(
        o.studio_edits()
            .edit_log(doc.id, None, 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(o.studio_runs().run(r.id).await.unwrap(), None);
    assert_eq!(
        o.studio_runs()
            .run_by_request_key(&r.request_key)
            .await
            .unwrap(),
        None
    );
    assert!(
        o.studio_runs()
            .runs_of_area(a, 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(o.studio_runs().run_totals(a).await.unwrap().is_empty());
    assert!(o.studio_models().models().await.unwrap().is_empty());
    assert_eq!(o.studio_models().model_settings().await.unwrap(), None);
    drop(o);
    // Its own rows may not name the first workspace's area, document or key.
    let mut o = f.uow.tenant(f.other).await.unwrap();
    assert_eq!(
        code(o.studio_edits().save_edit(&record(a), None).await),
        ErrorCode::Internal
    );
    drop(o);
    let mut o = f.uow.tenant(f.other).await.unwrap();
    assert_eq!(
        code(o.studio_edits().append_edit_log(&log_row(doc.id, 2)).await),
        ErrorCode::Internal
    );
    drop(o);
    let mut o = f.uow.tenant(f.other).await.unwrap();
    assert_eq!(
        code(o.studio_runs().insert_run(&run(a, 1)).await),
        ErrorCode::Internal
    );
    drop(o);
    let mut o = f.uow.tenant(f.other).await.unwrap();
    assert_eq!(
        code(o.studio_models().save_model(&model(key, "vendor/z")).await),
        ErrorCode::Internal
    );
    drop(o);
    // The other workspace has its own settings row.
    let mut o = f.uow.tenant(f.other).await.unwrap();
    o.studio_models()
        .save_model_settings(&ModelSettingsRecord {
            settings: ModelSettings::default(),
            revision: 1,
            updated_at: FIXED_NOW,
        })
        .await
        .unwrap();
    o.commit().await.unwrap();
}

/// The files the runs worked from are named, redacted runs' too, and only within the workspace:
/// a person's erasure keeps their bytes (`usecases::inbox::erasure`).
pub async fn runs_name_the_files_they_worked_from(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let a = area(&*f.uow, f.ws).await;
    let (used, unused) = (FileId::new_v7(), FileId::new_v7());
    let mut worked = run(a, 0);
    worked.inputs.file_ids = vec![used];
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    t.studio_runs().insert_run(&worked).await.unwrap();
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.studio_runs()
            .referenced_files(&[used, unused, used])
            .await
            .unwrap(),
        [used]
    );
    t.studio_runs().redact_runs(a, at(40)).await.unwrap();
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.studio_runs().referenced_files(&[used]).await.unwrap(),
        [used]
    );
    drop(t);
    let mut t = f.uow.tenant(f.other).await.unwrap();
    assert!(
        t.studio_runs()
            .referenced_files(&[used])
            .await
            .unwrap()
            .is_empty()
    );
}
