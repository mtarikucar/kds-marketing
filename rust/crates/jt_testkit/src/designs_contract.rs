//! The design module's repository contracts (`jt_app::ports::designs`), exercised by both
//! adapters: the in-memory fake (`tests/designs_fakes.rs`) and PostgreSQL
//! (`jt_pg/tests/designs_repos.rs`).

use std::sync::Arc;

use jt_app::error::ErrorCode;
use jt_app::ports::UnitOfWork;
use jt_app::ports::designs::{
    DesignFileRow, DesignRow, DesignStatus, DesignVersionRow, FileRole, ManualApproval, Process,
    VersionSummary, WorkOrderRow,
};
use jt_ledger::Actor;
use jt_studio::FileId;
use serde_json::json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::fakes::FIXED_NOW;
use crate::inbox_contract::Fixture;

/// `FIXED_NOW` plus `m` minutes.
fn at(m: i64) -> OffsetDateTime {
    FIXED_NOW + Duration::minutes(m)
}

fn actor() -> Actor {
    Actor::System {
        component: "designs_contract".into(),
    }
}

/// A part named `key`, ready, at its first version, last changed at `at(minute)`.
pub fn design(key: &str, minute: i64) -> DesignRow {
    DesignRow {
        id: Uuid::now_v7(),
        key: key.into(),
        name: "Motor braketi".into(),
        request: "3 mm S235 sac, taban 80, kanat 60".into(),
        process: Process::Sheet,
        material: "S235 çelik".into(),
        status: DesignStatus::Ready,
        latest_version: 1,
        open_items: 0,
        image_file_id: None,
        created_at: at(minute),
        updated_at: at(minute),
    }
}

/// Version `version` of part `design`.
pub fn version(design: Uuid, version: u32) -> DesignVersionRow {
    DesignVersionRow {
        design_id: design,
        version,
        note: "İlk tasarım".into(),
        record: json!({"dimension_checks": [], "measurements": {"mass_kg": 0.154}}),
        open_items: json!([]),
        created_by: actor(),
        created_at: at(i64::from(version)),
        checked_at: at(i64::from(version)),
    }
}

/// A file of `role` of version `version` of part `design`, stored at `at(minute)`.
pub fn file(design: Uuid, version: u32, role: FileRole, minute: i64) -> DesignFileRow {
    DesignFileRow {
        id: FileId(Uuid::now_v7()),
        design_id: design,
        version,
        role,
        filename: format!("motor-braketi.{}", role.key()),
        mime: role.mime().into(),
        size_bytes: 2048,
        sha256: std::iter::repeat_n('a', 64).collect(),
        created_at: at(minute),
    }
}

fn order(design: Uuid, version: u32, number: &str) -> WorkOrderRow {
    WorkOrderRow {
        design_id: design,
        version,
        number: number.into(),
        quantity: 25,
        due_date: Some(time::macros::date!(2026 - 12 - 20)),
        note: "Çapaklar alınacak".into(),
        manual_approval: Some(ManualApproval {
            by: "Ayşe Usta".into(),
            codes: vec!["Ö4".into()],
        }),
        sent_by: actor(),
        sent_at: at(30),
    }
}

/// A part is stored under its key and read back whole; a save writes everything but its key and
/// its creation time; its versions, files and work orders are stored under it and read back in
/// their orders; a taken key, version or work order is `CONFLICT`; `kept` names the files' ids.
pub async fn parts_versions_files_and_work_orders(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let first = design("motor-braketi", 0);
    let second = design("pompa-flansi", 5);

    let mut t = f.uow.tenant(f.ws).await.unwrap();
    t.designs().insert(&first).await.unwrap();
    t.designs().insert(&second).await.unwrap();
    t.designs()
        .insert_version(&version(first.id, 1))
        .await
        .unwrap();
    t.designs()
        .insert_version(&version(second.id, 1))
        .await
        .unwrap();
    t.commit().await.unwrap();

    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.designs().find_by_key("motor-braketi").await.unwrap(),
        Some(first.clone())
    );
    assert_eq!(
        t.designs().lock_by_key("pompa-flansi").await.unwrap(),
        Some(second.clone())
    );
    assert_eq!(t.designs().find_by_key("yok").await.unwrap(), None);
    // The part changed last comes first, and the limit holds.
    assert_eq!(
        t.designs().list(10, None).await.unwrap(),
        vec![second.clone(), first.clone()]
    );
    assert_eq!(
        t.designs().list(1, None).await.unwrap(),
        vec![second.clone()]
    );
    // The next page starts after the last part of the one before.
    let after = Some((second.updated_at, second.id));
    assert_eq!(
        t.designs().list(1, after).await.unwrap(),
        vec![first.clone()]
    );
    let after = Some((first.updated_at, first.id));
    assert!(t.designs().list(1, after).await.unwrap().is_empty());
    drop(t);

    // A second part of a taken key.
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let e = t
        .designs()
        .insert(&design("motor-braketi", 9))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
    drop(t);

    // A save writes the row; the key and the creation time stay.
    let image = FileId(Uuid::now_v7());
    let saved = DesignRow {
        key: "another-key".into(),
        name: "Motor braketi (uzun)".into(),
        request: "Kanadı 80 yap".into(),
        process: Process::Cnc,
        material: "5754 alüminyum".into(),
        status: DesignStatus::OpenItems,
        latest_version: 2,
        open_items: 3,
        image_file_id: Some(image),
        created_at: at(99),
        updated_at: at(10),
        ..first.clone()
    };
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    t.designs().save(&saved).await.unwrap();
    let mut second_version = version(first.id, 2);
    second_version.note = "Kanat 80".into();
    t.designs().insert_version(&second_version).await.unwrap();
    t.commit().await.unwrap();
    let expected = DesignRow {
        key: first.key.clone(),
        created_at: first.created_at,
        ..saved.clone()
    };
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.designs().find_by_key("motor-braketi").await.unwrap(),
        Some(expected.clone())
    );
    assert_eq!(t.designs().find_by_key("another-key").await.unwrap(), None);
    assert_eq!(
        t.designs().list(10, None).await.unwrap(),
        vec![expected.clone(), second.clone()]
    );
    // The versions, the newest first.
    assert_eq!(
        t.designs().versions(first.id).await.unwrap(),
        vec![
            VersionSummary {
                version: 2,
                note: "Kanat 80".into(),
                created_at: at(2),
            },
            VersionSummary {
                version: 1,
                note: "İlk tasarım".into(),
                created_at: at(1),
            },
        ]
    );
    assert_eq!(
        t.designs().version(first.id, 2).await.unwrap(),
        Some(second_version.clone())
    );
    assert_eq!(t.designs().version(first.id, 3).await.unwrap(), None);
    drop(t);

    // A save of no part, and a version taken already.
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let e = t.designs().save(&design("yok", 0)).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    drop(t);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let e = t
        .designs()
        .insert_version(&version(first.id, 2))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
    drop(t);
    // A version, a file and a work order of no part or version of the workspace.
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let e = t
        .designs()
        .insert_version(&version(Uuid::now_v7(), 1))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Internal);
    drop(t);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let e = t
        .designs()
        .insert_file(&file(first.id, 7, FileRole::Step, 0))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Internal);
    drop(t);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let e = t
        .designs()
        .insert_work_order(&order(first.id, 7, "IE-yok-v7"))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Internal);
    drop(t);

    // A version's checks are written again; who saved it and when stay.
    let rechecked = DesignVersionRow {
        note: "another note".into(),
        record: json!({"dimension_checks": [{"code": "Ö1"}]}),
        open_items: json!([{"kind": "no_dimension_table"}]),
        created_by: Actor::System {
            component: "another".into(),
        },
        created_at: at(50),
        checked_at: at(20),
        ..second_version.clone()
    };
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    t.designs().save_version(&rechecked).await.unwrap();
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.designs().version(first.id, 2).await.unwrap(),
        Some(DesignVersionRow {
            record: rechecked.record.clone(),
            open_items: rechecked.open_items.clone(),
            checked_at: at(20),
            ..second_version.clone()
        })
    );
    let e = t
        .designs()
        .save_version(&version(first.id, 9))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    drop(t);

    // Files: by role, then the oldest first; removed by id; `kept` names what is stored.
    let source_late = file(first.id, 2, FileRole::Source, 9);
    let source_early = file(first.id, 2, FileRole::Source, 3);
    let glb = file(first.id, 2, FileRole::Glb, 8);
    let step = file(first.id, 2, FileRole::Step, 7);
    let old = file(first.id, 1, FileRole::Step, 1);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    for row in [&source_late, &source_early, &glb, &step, &old] {
        t.designs().insert_file(row).await.unwrap();
    }
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.designs().files(first.id, 2).await.unwrap(),
        vec![
            step.clone(),
            glb.clone(),
            source_early.clone(),
            source_late.clone()
        ]
    );
    assert_eq!(
        t.designs().files(first.id, 1).await.unwrap(),
        vec![old.clone()]
    );
    assert!(t.designs().files(second.id, 1).await.unwrap().is_empty());
    assert_eq!(t.designs().file(glb.id).await.unwrap(), Some(glb.clone()));
    let stranger = FileId(Uuid::now_v7());
    assert_eq!(t.designs().file(stranger).await.unwrap(), None);
    let mut kept = t.designs().kept(&[glb.id, stranger, old.id]).await.unwrap();
    kept.sort();
    let mut expected_kept = vec![glb.id, old.id];
    expected_kept.sort();
    assert_eq!(kept, expected_kept);
    assert!(t.designs().kept(&[]).await.unwrap().is_empty());
    assert!(t.designs().delete_file(glb.id).await.unwrap());
    assert!(!t.designs().delete_file(glb.id).await.unwrap());
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(t.designs().file(glb.id).await.unwrap(), None);
    assert!(t.designs().kept(&[glb.id]).await.unwrap().is_empty());
    drop(t);
    // A file id is taken once.
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let e = t.designs().insert_file(&step).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
    drop(t);

    // Work orders: one per version, the newest version first, its number unique.
    let first_order = order(first.id, 1, "IE-motor-braketi-v1");
    let second_order = WorkOrderRow {
        due_date: None,
        manual_approval: None,
        ..order(first.id, 2, "IE-motor-braketi-v2")
    };
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    t.designs().insert_work_order(&first_order).await.unwrap();
    t.designs().insert_work_order(&second_order).await.unwrap();
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.designs().work_orders(first.id).await.unwrap(),
        vec![second_order.clone(), first_order.clone()]
    );
    assert!(t.designs().work_orders(second.id).await.unwrap().is_empty());
    drop(t);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let e = t
        .designs()
        .insert_work_order(&order(first.id, 1, "IE-motor-braketi-v1-again"))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
    drop(t);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let e = t
        .designs()
        .insert_work_order(&order(second.id, 1, "IE-motor-braketi-v1"))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
}

/// A row that breaks the rules of `jt_app::ports::designs` is refused as `INTERNAL`.
pub async fn invalid_rows_are_refused(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let part = design("motor-braketi", 0);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    t.designs().insert(&part).await.unwrap();
    t.designs()
        .insert_version(&version(part.id, 1))
        .await
        .unwrap();
    t.commit().await.unwrap();

    for bad in [
        DesignRow {
            key: "Motor Braketi".into(),
            ..design("x", 0)
        },
        DesignRow {
            name: String::new(),
            ..design("no-name", 0)
        },
        // Open items and the status say the same thing.
        DesignRow {
            open_items: 2,
            ..design("ready-with-open-items", 0)
        },
        DesignRow {
            status: DesignStatus::OpenItems,
            ..design("open-without-items", 0)
        },
        DesignRow {
            latest_version: 0,
            ..design("no-version", 0)
        },
    ] {
        let mut t = f.uow.tenant(f.ws).await.unwrap();
        let e = t.designs().insert(&bad).await.unwrap_err();
        assert_eq!(e.code, ErrorCode::Internal, "{}", bad.key);
    }
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let e = t
        .designs()
        .insert_version(&DesignVersionRow {
            record: json!([]),
            ..version(part.id, 2)
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Internal);
    drop(t);
    for bad in [
        DesignFileRow {
            mime: "text/html".into(),
            ..file(part.id, 1, FileRole::Step, 0)
        },
        DesignFileRow {
            size_bytes: 0,
            ..file(part.id, 1, FileRole::Step, 0)
        },
        DesignFileRow {
            sha256: "abc".into(),
            ..file(part.id, 1, FileRole::Step, 0)
        },
    ] {
        let mut t = f.uow.tenant(f.ws).await.unwrap();
        let e = t.designs().insert_file(&bad).await.unwrap_err();
        assert_eq!(e.code, ErrorCode::Internal, "{bad:?}");
    }
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let e = t
        .designs()
        .insert_work_order(&WorkOrderRow {
            quantity: 0,
            ..order(part.id, 1, "IE-motor-braketi-v1")
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Internal);
}

/// A workspace reads and writes its own parts only; another workspace may use the same key.
pub async fn rows_are_workspace_scoped(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let mine = design("motor-braketi", 0);
    let step = file(mine.id, 1, FileRole::Step, 0);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    t.designs().insert(&mine).await.unwrap();
    t.designs()
        .insert_version(&version(mine.id, 1))
        .await
        .unwrap();
    t.designs().insert_file(&step).await.unwrap();
    t.designs()
        .insert_work_order(&order(mine.id, 1, "IE-motor-braketi-v1"))
        .await
        .unwrap();
    t.commit().await.unwrap();

    let mut t = f.uow.tenant(f.other).await.unwrap();
    assert!(t.designs().list(10, None).await.unwrap().is_empty());
    assert_eq!(
        t.designs().find_by_key("motor-braketi").await.unwrap(),
        None
    );
    assert_eq!(
        t.designs().lock_by_key("motor-braketi").await.unwrap(),
        None
    );
    assert_eq!(t.designs().version(mine.id, 1).await.unwrap(), None);
    assert!(t.designs().versions(mine.id).await.unwrap().is_empty());
    assert!(t.designs().files(mine.id, 1).await.unwrap().is_empty());
    assert_eq!(t.designs().file(step.id).await.unwrap(), None);
    assert!(t.designs().work_orders(mine.id).await.unwrap().is_empty());
    assert!(t.designs().kept(&[step.id]).await.unwrap().is_empty());
    assert!(!t.designs().delete_file(step.id).await.unwrap());
    drop(t);
    // Another workspace's part is no part to save, and no part to add a version to.
    let mut t = f.uow.tenant(f.other).await.unwrap();
    let e = t.designs().save(&mine).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    drop(t);
    let mut t = f.uow.tenant(f.other).await.unwrap();
    let e = t
        .designs()
        .insert_version(&version(mine.id, 2))
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Internal);
    drop(t);

    // The same key and the same work order number, in the other workspace.
    let theirs = design("motor-braketi", 1);
    let mut t = f.uow.tenant(f.other).await.unwrap();
    t.designs().insert(&theirs).await.unwrap();
    t.designs()
        .insert_version(&version(theirs.id, 1))
        .await
        .unwrap();
    t.designs()
        .insert_work_order(&order(theirs.id, 1, "IE-motor-braketi-v1"))
        .await
        .unwrap();
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.designs().list(10, None).await.unwrap(),
        vec![mine.clone()]
    );
    assert_eq!(t.designs().file(step.id).await.unwrap(), Some(step));
}
