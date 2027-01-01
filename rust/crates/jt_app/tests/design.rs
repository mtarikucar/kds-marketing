//! The design module's use cases (`jt_app::usecases::design`): a part's versions, their checks
//! and files, and the one rule Jeeta holds itself: an open check keeps a version from the
//! workshop.
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use jt_app::ctx::Ctx;
use jt_app::error::ErrorCode;
use jt_app::ports::designs::{DesignStatus, FileRole, Process};
use jt_app::ports::files::FileMaintenance;
use jt_app::ports::studio::FileId;
use jt_app::usecases::design::{
    self, CheckResult, DimensionCheck, FileUploadInput, GetInput, ListInput, OpenItem,
    RecheckInput, SaveInput, SendInput, VersionRecord, WorkshopCheck, WorkshopItem,
};
use jt_app::usecases::{
    Deps,
    auth::{self, RegisterInput},
    jobs,
};
use jt_tenancy::{Permission, WorkspaceId};
use jt_testkit::fakes::files::MemoryFiles;
use jt_testkit::fakes::{FIXED_NOW, FixedTokenGen, InMemoryUow, deps};
use serde_json::json;
use time::OffsetDateTime;

struct World {
    deps: Deps,
    files: Arc<MemoryFiles>,
    /// The owner of the first workspace.
    a: Ctx,
    /// The owner of the second.
    b: Ctx,
}

async fn world() -> World {
    let uow = InMemoryUow::new();
    let files = Arc::new(MemoryFiles::default());
    let d = Deps {
        tokens: Arc::new(FixedTokenGen::new(["aaaa", "a1", "bbbb", "b1"])),
        files: files.clone(),
        ..deps(Arc::new(uow.clone()))
    };
    let mut contexts = Vec::new();
    for (email, name, token) in [
        ("a@example.test", "Alpha", "a1"),
        ("b@example.test", "Beta", "b1"),
    ] {
        let r = auth::register(
            &d,
            RegisterInput {
                email: email.into(),
                password: "correct horse battery".into(),
                display_name: "Owner".into(),
                workspace_name: name.into(),
            },
        )
        .await
        .unwrap();
        let p = auth::resolve_session(&d, token).await.unwrap();
        contexts.push(auth::ctx_for(&p, r.me.current_workspace.unwrap(), FIXED_NOW).unwrap());
    }
    World {
        deps: d,
        files,
        a: contexts.remove(0),
        b: contexts.remove(0),
    }
}

fn dimension(code: &str, result: CheckResult) -> DimensionCheck {
    DimensionCheck {
        code: code.into(),
        what: "Taban boyu".into(),
        note: String::new(),
        manual: false,
        wanted: "80 mm ±0.2".into(),
        measured: "80 mm".into(),
        result,
        reason: String::new(),
    }
}

fn manual(code: &str) -> DimensionCheck {
    DimensionCheck {
        what: "Çapak alma".into(),
        manual: true,
        wanted: "var".into(),
        measured: String::new(),
        reason: "Araç ölçemez".into(),
        ..dimension(code, CheckResult::Unchecked)
    }
}

fn item(result: CheckResult) -> WorkshopItem {
    WorkshopItem {
        rule: "Açınım lazer tablasına sığıyor mu".into(),
        value: "3200 × 200 mm".into(),
        limit: "3000 × 1500 mm".into(),
        result,
        source: "atölye kartı".into(),
        advice: String::new(),
    }
}

fn workshop(items: Vec<WorkshopItem>) -> WorkshopCheck {
    let open = items
        .iter()
        .any(|i| matches!(i.result, CheckResult::Failed | CheckResult::Unchecked));
    WorkshopCheck {
        result: if open {
            CheckResult::Failed
        } else {
            CheckResult::Passed
        },
        summary: "Atölyede üretilebilir.".into(),
        source: "Jeeta bilgi bankası, revizyon 3".into(),
        items,
        previous: vec![],
    }
}

fn record(dimensions: Vec<DimensionCheck>, items: Vec<WorkshopItem>) -> VersionRecord {
    VersionRecord {
        model_ref: "443c3dcf".into(),
        measurements: json!({"box_mm": [80.0, 50.0, 60.0], "mass_kg": 0.154}),
        dimension_checks: dimensions,
        workshop_check: workshop(items),
        changes: vec![],
        assumptions: vec!["M8 için Ø9 geçiş deliği".into()],
        input: json!({"thickness": 3.0, "script": "src/motor_braketi.py"}),
    }
}

fn save(record: VersionRecord) -> SaveInput {
    SaveInput {
        name: "Motor braketi".into(),
        request: Some("3 mm S235 sac, taban 80, kanat 60".into()),
        process: Process::Sheet,
        material: Some("S235 çelik".into()),
        note: "İlk tasarım".into(),
        record,
    }
}

fn passing() -> VersionRecord {
    record(
        vec![dimension("Ö1", CheckResult::Passed)],
        vec![item(CheckResult::Passed)],
    )
}

fn send_input() -> SendInput {
    SendInput {
        quantity: 25,
        due_date: Some(time::macros::date!(2026 - 12 - 20)),
        note: "Acil".into(),
        manual_checks_confirmed_by: None,
    }
}

fn upload(version: u32, role: FileRole, filename: &str, bytes: &[u8]) -> FileUploadInput {
    FileUploadInput {
        version,
        role,
        filename: filename.into(),
        content_base64: STANDARD.encode(bytes),
    }
}

const STEP: &[u8] = b"ISO-10303-21;\nHEADER;\nENDSEC;\nEND-ISO-10303-21;\n";
const GLB: &[u8] = b"glTF\x02\x00\x00\x00\x14\x00\x00\x00JSON{}";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR";

fn stored(w: &World, ws: WorkspaceId) -> Vec<FileId> {
    w.files
        .files
        .lock()
        .unwrap()
        .keys()
        .filter(|(x, _)| *x == ws)
        .map(|(_, id)| *id)
        .collect()
}

#[tokio::test]
async fn a_part_is_created_by_its_first_version_and_grows_by_the_next() {
    let w = world().await;
    let first = design::version_save(&w.deps, &w.a, "motor-braketi", save(passing()))
        .await
        .unwrap();
    assert_eq!(first.design.key, "motor-braketi");
    assert_eq!(first.design.status, DesignStatus::Ready);
    assert_eq!(
        (first.design.latest_version, first.design.open_items),
        (1, 0)
    );
    assert_eq!(first.version.version, 1);
    assert_eq!(first.version.record, passing());
    assert!(first.version.open_items.is_empty());
    assert!(first.version.files.is_empty() && first.version.work_order.is_none());
    assert_eq!(first.version.created_by, w.a.actor);

    // The next version of the same key belongs to the same part, which takes its name and
    // material; the first stays readable.
    let mut changed = save(record(
        vec![dimension("Ö1", CheckResult::Failed)],
        vec![item(CheckResult::Passed)],
    ));
    changed.name = "Motor braketi (uzun kanat)".into();
    changed.note = "Kanat 80".into();
    // What a new version does not say about the part stays as it was.
    changed.request = None;
    changed.material = None;
    let second = design::version_save(&w.deps, &w.a, "motor-braketi", changed)
        .await
        .unwrap();
    assert_eq!(second.design.id, first.design.id);
    assert_eq!(second.design.name, "Motor braketi (uzun kanat)");
    assert_eq!(second.design.request, first.design.request);
    assert_eq!(second.design.material, first.design.material);
    assert_eq!(second.design.status, DesignStatus::OpenItems);
    assert_eq!(
        (second.design.latest_version, second.design.open_items),
        (2, 1)
    );
    let versions: Vec<(u32, &str, bool)> = second
        .versions
        .iter()
        .map(|v| (v.version, v.note.as_str(), v.sent))
        .collect();
    assert_eq!(
        versions,
        [(2, "Kanat 80", false), (1, "İlk tasarım", false)]
    );
    let old = design::get(
        &w.deps,
        &w.a,
        "motor-braketi",
        GetInput { version: Some(1) },
    )
    .await
    .unwrap();
    assert_eq!(old.version.record, passing());
    assert!(old.version.open_items.is_empty());

    let listed = design::list(&w.deps, &w.a, ListInput::default())
        .await
        .unwrap();
    assert_eq!(listed.items, vec![second.design.clone()]);
    // Another workspace sees none of it, and may use the key itself.
    assert!(
        design::list(&w.deps, &w.b, ListInput::default())
            .await
            .unwrap()
            .items
            .is_empty()
    );
    let e = design::get(&w.deps, &w.b, "motor-braketi", GetInput::default())
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    let theirs = design::version_save(&w.deps, &w.b, "motor-braketi", save(passing()))
        .await
        .unwrap();
    assert_ne!(theirs.design.id, first.design.id);
    assert_eq!(theirs.design.latest_version, 1);
}

#[tokio::test]
async fn an_open_check_keeps_a_version_from_the_workshop_and_nothing_is_written() {
    let w = world().await;
    let failing = record(
        vec![
            dimension("Ö1", CheckResult::Passed),
            dimension("Ö2", CheckResult::Failed),
            dimension("Ö3", CheckResult::Unchecked),
        ],
        vec![item(CheckResult::Failed)],
    );
    let saved = design::version_save(&w.deps, &w.a, "konveyor-yan-sac", save(failing))
        .await
        .unwrap();
    assert_eq!(saved.design.status, DesignStatus::OpenItems);
    assert_eq!(saved.design.open_items, 3);

    // Naming a person closes none of them: none is a manual check.
    let mut named = send_input();
    named.manual_checks_confirmed_by = Some("Ayşe Usta".into());
    for input in [send_input(), named] {
        let e = design::send(&w.deps, &w.a, "konveyor-yan-sac", input)
            .await
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::Conflict);
        assert_eq!(e.details["reason"], "open_items");
        let open: Vec<OpenItem> = serde_json::from_value(e.details["open_items"].clone()).unwrap();
        assert_eq!(open, saved.version.open_items);
        assert_eq!(open.len(), 3);
    }
    let after = design::get(&w.deps, &w.a, "konveyor-yan-sac", GetInput::default())
        .await
        .unwrap();
    assert_eq!(after, saved);
    assert!(after.version.work_order.is_none());
}

#[tokio::test]
async fn a_persons_name_closes_the_manual_checks_and_a_sent_version_is_never_written_again() {
    let w = world().await;
    let with_manual = record(
        vec![dimension("Ö1", CheckResult::Passed), manual("Ö4")],
        vec![item(CheckResult::Passed)],
    );
    let saved = design::version_save(&w.deps, &w.a, "pompa-flansi", save(with_manual))
        .await
        .unwrap();
    assert_eq!(saved.design.status, DesignStatus::OpenItems);
    assert!(matches!(
        &saved.version.open_items[..],
        [OpenItem::DimensionUnchecked { code, manual: true, .. }] if code == "Ö4"
    ));
    // Without a name the manual check is open.
    let e = design::send(&w.deps, &w.a, "pompa-flansi", send_input())
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "open_items");

    let mut named = send_input();
    named.manual_checks_confirmed_by = Some("  Ayşe Usta ".into());
    let sent = design::send(&w.deps, &w.a, "pompa-flansi", named.clone())
        .await
        .unwrap();
    assert_eq!(sent.design.status, DesignStatus::Sent);
    assert_eq!(sent.design.open_items, 0);
    assert!(sent.version.open_items.is_empty());
    let order = sent.version.work_order.clone().unwrap();
    assert_eq!(order.number, "IE-pompa-flansi-v1");
    assert_eq!((order.quantity, order.version), (25, 1));
    assert_eq!(order.due_date, Some(time::macros::date!(2026 - 12 - 20)));
    let approval = order.manual_approval.unwrap();
    assert_eq!(
        (approval.by.as_str(), approval.codes),
        ("Ayşe Usta", vec!["Ö4".to_owned()])
    );
    assert_eq!(order.sent_by, w.a.actor);
    assert!(sent.versions[0].sent);

    // What was sent is not sent again, checked again, or given another file.
    let reason = |e: jt_app::error::AppError| {
        assert_eq!(e.code, ErrorCode::Conflict);
        e.details["reason"].as_str().unwrap().to_owned()
    };
    let e = design::send(&w.deps, &w.a, "pompa-flansi", named)
        .await
        .unwrap_err();
    assert_eq!(reason(e), "already_sent");
    let e = design::recheck(
        &w.deps,
        &w.a,
        "pompa-flansi",
        RecheckInput {
            dimension_checks: vec![dimension("Ö1", CheckResult::Passed)],
            workshop_check: workshop(vec![]),
            measurements: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(reason(e), "already_sent");
    let e = design::file_upload(
        &w.deps,
        &w.a,
        "pompa-flansi",
        upload(1, FileRole::Step, "pompa-flansi.step", STEP),
    )
    .await
    .unwrap_err();
    assert_eq!(reason(e), "already_sent");
    assert!(stored(&w, w.a.workspace_id).is_empty());

    // A change is a new version: unsent, with the first one's order kept.
    let next = design::version_save(&w.deps, &w.a, "pompa-flansi", save(passing()))
        .await
        .unwrap();
    assert_eq!(next.design.status, DesignStatus::Ready);
    assert!(next.version.work_order.is_none());
    let sent_flags: Vec<(u32, bool)> = next.versions.iter().map(|v| (v.version, v.sent)).collect();
    assert_eq!(sent_flags, [(2, false), (1, true)]);
    let first = design::get(&w.deps, &w.a, "pompa-flansi", GetInput { version: Some(1) })
        .await
        .unwrap();
    assert_eq!(
        first.version.work_order.unwrap().number,
        "IE-pompa-flansi-v1"
    );
    // A version with no manual check records no approval, whoever is named.
    let mut named = send_input();
    named.manual_checks_confirmed_by = Some("Ayşe Usta".into());
    let again = design::send(&w.deps, &w.a, "pompa-flansi", named)
        .await
        .unwrap();
    let order = again.version.work_order.unwrap();
    assert_eq!(order.number, "IE-pompa-flansi-v2");
    assert_eq!(order.manual_approval, None);
}

#[tokio::test]
async fn a_version_is_checked_again_when_the_workshop_changed() {
    let w = world().await;
    let too_long = record(
        vec![dimension("Ö1", CheckResult::Passed)],
        vec![item(CheckResult::Failed)],
    );
    let saved = design::version_save(&w.deps, &w.a, "konveyor-yan-sac", save(too_long))
        .await
        .unwrap();
    assert_eq!(saved.design.status, DesignStatus::OpenItems);

    // The workshop's card names a longer table now.
    let mut now = workshop(vec![item(CheckResult::Passed)]);
    now.source = "Jeeta bilgi bankası, revizyon 4".into();
    let checked = design::recheck(
        &w.deps,
        &w.a,
        "konveyor-yan-sac",
        RecheckInput {
            dimension_checks: vec![dimension("Ö1", CheckResult::Passed)],
            workshop_check: now.clone(),
            measurements: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(checked.design.status, DesignStatus::Ready);
    assert_eq!(checked.design.latest_version, 1);
    assert!(checked.version.open_items.is_empty());
    let check = &checked.version.record.workshop_check;
    assert_eq!(check.source, "Jeeta bilgi bankası, revizyon 4");
    // The check it replaced is kept, and what was measured stays.
    assert_eq!(check.previous.len(), 1);
    assert_eq!(check.previous[0].result, CheckResult::Failed);
    assert_eq!(check.previous[0].source, "Jeeta bilgi bankası, revizyon 3");
    assert_eq!(
        checked.version.record.measurements,
        saved.version.record.measurements
    );
    assert_eq!(checked.version.record.input, saved.version.record.input);
    design::send(&w.deps, &w.a, "konveyor-yan-sac", send_input())
        .await
        .unwrap();

    // A caller never writes the history itself, and no part is no part to check.
    let mut forged = now;
    forged.previous = check.previous.clone();
    let e = design::recheck(
        &w.deps,
        &w.a,
        "konveyor-yan-sac",
        RecheckInput {
            dimension_checks: vec![],
            workshop_check: forged,
            measurements: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    let e = design::recheck(
        &w.deps,
        &w.a,
        "yok",
        RecheckInput {
            dimension_checks: vec![],
            workshop_check: workshop(vec![]),
            measurements: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn a_versions_files_are_kept_by_role_and_checked_by_their_bytes() {
    let w = world().await;
    design::version_save(&w.deps, &w.a, "motor-braketi", save(passing()))
        .await
        .unwrap();
    let step = design::file_upload(
        &w.deps,
        &w.a,
        "motor-braketi",
        upload(1, FileRole::Step, " motor-braketi.step ", STEP),
    )
    .await
    .unwrap();
    assert_eq!(step.filename, "motor-braketi.step");
    assert_eq!(
        (step.mime.as_str(), step.size_bytes),
        ("model/step", STEP.len() as u64)
    );
    let image = design::file_upload(
        &w.deps,
        &w.a,
        "motor-braketi",
        upload(1, FileRole::Image, "motor-braketi.png", PNG),
    )
    .await
    .unwrap();
    design::file_upload(
        &w.deps,
        &w.a,
        "motor-braketi",
        upload(1, FileRole::Glb, "motor-braketi.glb", GLB),
    )
    .await
    .unwrap();
    let got = design::get(&w.deps, &w.a, "motor-braketi", GetInput::default())
        .await
        .unwrap();
    // The picture is the list's picture; the files come by role.
    assert_eq!(got.design.image_file_id, Some(image.id));
    let roles: Vec<FileRole> = got.version.files.iter().map(|f| f.role).collect();
    assert_eq!(roles, [FileRole::Step, FileRole::Glb, FileRole::Image]);

    // A person reads a file's bytes as the type its role gave it; another workspace reads none.
    let content = design::file(&w.deps, &w.a, step.id).await.unwrap();
    assert_eq!(
        (content.mime.as_str(), content.bytes.as_slice()),
        ("model/step", STEP)
    );
    assert_eq!(content.filename, "motor-braketi.step");
    // What has no small copy is read as it is.
    let small = design::small_file(&w.deps, &w.a, step.id).await.unwrap();
    assert_eq!(small, content);
    let e = design::file(&w.deps, &w.b, step.id).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);

    // Another file of the role replaces the first, bytes and all.
    let replaced = design::file_upload(
        &w.deps,
        &w.a,
        "motor-braketi",
        upload(1, FileRole::Step, "motor-braketi-v1.step", STEP),
    )
    .await
    .unwrap();
    assert_ne!(replaced.id, step.id);
    let e = design::file(&w.deps, &w.a, step.id).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    let kept = stored(&w, w.a.workspace_id);
    assert_eq!(kept.len(), 3);
    assert!(!kept.contains(&step.id) && kept.contains(&replaced.id));

    // Bytes that are not what the role says, an empty file and a path are refused, and leave
    // nothing in the store.
    for input in [
        upload(1, FileRole::Step, "part.step", b"<html></html>"),
        upload(1, FileRole::Glb, "part.glb", PNG),
        upload(1, FileRole::Drawing, "part.pdf", STEP),
        upload(1, FileRole::Image, "part.png", b""),
        upload(1, FileRole::Step, "../part.step", STEP),
        FileUploadInput {
            content_base64: "not base64!".into(),
            ..upload(1, FileRole::Step, "part.step", STEP)
        },
    ] {
        let e = design::file_upload(&w.deps, &w.a, "motor-braketi", input)
            .await
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation);
    }
    assert_eq!(stored(&w, w.a.workspace_id).len(), 3);

    // Sources: one of the same name replaces it, and a version keeps ten.
    for n in 0..10 {
        design::file_upload(
            &w.deps,
            &w.a,
            "motor-braketi",
            upload(1, FileRole::Source, &format!("kaynak_{n}.py"), b"x = 1\n"),
        )
        .await
        .unwrap();
    }
    design::file_upload(
        &w.deps,
        &w.a,
        "motor-braketi",
        upload(1, FileRole::Source, "kaynak_3.py", b"x = 2\n"),
    )
    .await
    .unwrap();
    let e = design::file_upload(
        &w.deps,
        &w.a,
        "motor-braketi",
        upload(1, FileRole::Source, "kaynak_10.py", b"x = 3\n"),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(stored(&w, w.a.workspace_id).len(), 13);

    // A new version starts without files and without a picture; the old version takes no more.
    let next = design::version_save(&w.deps, &w.a, "motor-braketi", save(passing()))
        .await
        .unwrap();
    assert_eq!(next.design.image_file_id, None);
    assert!(next.version.files.is_empty());
    let e = design::file_upload(
        &w.deps,
        &w.a,
        "motor-braketi",
        upload(1, FileRole::Image, "motor-braketi.png", PNG),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
    assert_eq!(e.details["reason"], "not_latest");
    assert_eq!(e.details["latest_version"], 2);
    let e = design::file_upload(
        &w.deps,
        &w.a,
        "yok",
        upload(1, FileRole::Image, "motor-braketi.png", PNG),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    assert_eq!(stored(&w, w.a.workspace_id).len(), 13);
    // The first version's files stay with it.
    let old = design::get(
        &w.deps,
        &w.a,
        "motor-braketi",
        GetInput { version: Some(1) },
    )
    .await
    .unwrap();
    assert_eq!(old.version.files.len(), 13);
}

/// Every file of the workspace's store is an orphan candidate (as a day-old file the store's
/// sweep lists).
struct EveryFile(Arc<MemoryFiles>);

#[async_trait::async_trait]
impl FileMaintenance for EveryFile {
    async fn orphan_candidates(
        &self,
        ws: WorkspaceId,
        _: OffsetDateTime,
    ) -> Result<Vec<FileId>, jt_app::error::AppError> {
        Ok(self
            .0
            .files
            .lock()
            .unwrap()
            .keys()
            .filter(|(w, _)| *w == ws)
            .map(|(_, id)| *id)
            .collect())
    }
}

#[tokio::test]
async fn the_stores_sweep_keeps_a_designs_files_and_takes_what_no_row_names() {
    let mut w = world().await;
    w.deps.file_maintenance = Arc::new(EveryFile(w.files.clone()));
    design::version_save(&w.deps, &w.a, "motor-braketi", save(passing()))
        .await
        .unwrap();
    let step = design::file_upload(
        &w.deps,
        &w.a,
        "motor-braketi",
        upload(1, FileRole::Step, "motor-braketi.step", STEP),
    )
    .await
    .unwrap();
    // Bytes no row names: a replaced file whose own delete did not happen.
    let leftover = FileId(uuid::Uuid::now_v7());
    w.files.files.lock().unwrap().insert(
        (w.a.workspace_id, leftover),
        jt_app::ports::connectors::MediaUpload {
            bytes: STEP.to_vec(),
            mime: "application/octet-stream".into(),
            filename: "old.step".into(),
        },
    );
    jobs::run_studio_files_cleanup(&w.deps).await;
    assert_eq!(stored(&w, w.a.workspace_id), vec![step.id]);
    assert_eq!(
        design::file(&w.deps, &w.a, step.id).await.unwrap().bytes,
        STEP
    );
}

#[tokio::test]
async fn every_use_case_needs_design_work_and_refuses_what_it_cannot_keep() {
    let w = world().await;
    design::version_save(&w.deps, &w.a, "motor-braketi", save(passing()))
        .await
        .unwrap();
    let mut reader = w.a.clone();
    reader.permissions.remove(&Permission::DesignWork);
    let forbidden = |e: jt_app::error::AppError| {
        assert_eq!(e.code, ErrorCode::Forbidden);
        assert_eq!(e.details["permission"], "design.work");
    };
    forbidden(
        design::list(&w.deps, &reader, ListInput::default())
            .await
            .unwrap_err(),
    );
    forbidden(
        design::get(&w.deps, &reader, "motor-braketi", GetInput::default())
            .await
            .unwrap_err(),
    );
    forbidden(
        design::version_save(&w.deps, &reader, "motor-braketi", save(passing()))
            .await
            .unwrap_err(),
    );
    forbidden(
        design::recheck(
            &w.deps,
            &reader,
            "motor-braketi",
            RecheckInput {
                dimension_checks: vec![],
                workshop_check: workshop(vec![]),
                measurements: None,
            },
        )
        .await
        .unwrap_err(),
    );
    forbidden(
        design::file_upload(
            &w.deps,
            &reader,
            "motor-braketi",
            upload(1, FileRole::Step, "a.step", STEP),
        )
        .await
        .unwrap_err(),
    );
    forbidden(
        design::file(&w.deps, &reader, FileId(uuid::Uuid::now_v7()))
            .await
            .unwrap_err(),
    );
    forbidden(
        design::send(&w.deps, &reader, "motor-braketi", send_input())
            .await
            .unwrap_err(),
    );

    let field = |e: jt_app::error::AppError| {
        assert_eq!(e.code, ErrorCode::Validation);
        e.details["field"].as_str().unwrap().to_owned()
    };
    let e = design::version_save(&w.deps, &w.a, "Motor Braketi", save(passing()))
        .await
        .unwrap_err();
    assert_eq!(field(e), "key");
    let mut nameless = save(passing());
    nameless.name = "  ".into();
    let e = design::version_save(&w.deps, &w.a, "motor-braketi", nameless)
        .await
        .unwrap_err();
    assert_eq!(field(e), "name");
    let mut none = send_input();
    none.quantity = 0;
    let e = design::send(&w.deps, &w.a, "motor-braketi", none)
        .await
        .unwrap_err();
    assert_eq!(field(e), "quantity");
    let e = design::list(
        &w.deps,
        &w.a,
        ListInput {
            limit: Some(0),
            cursor: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(field(e), "limit");
    let e = design::get(
        &w.deps,
        &w.a,
        "motor-braketi",
        GetInput { version: Some(9) },
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    // Nothing a refusal touched: the part is as it was saved.
    let got = design::get(&w.deps, &w.a, "motor-braketi", GetInput::default())
        .await
        .unwrap();
    assert_eq!(
        (got.design.latest_version, got.design.status),
        (1, DesignStatus::Ready)
    );
}
