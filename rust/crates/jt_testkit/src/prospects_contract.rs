//! The prospect pool's repository contracts (`jt_app::ports::prospects`), exercised by both
//! adapters: the in-memory fake (`tests/prospects_fakes.rs`) and PostgreSQL
//! (`jt_pg/tests/prospects_repos.rs`). Races between bundles are PostgreSQL's own tests.
//! Every value is invented: `example.invalid` addresses, numbers made of zeros.

use std::sync::Arc;

use jt_app::ports::prospects::{
    BlockReason, CountBy, Inserted, ListCursor, NO_VALUE, Promoted, ProspectQuery, ProspectSort,
    ResearchTaskQuery, ScoreRow, SortBy, TaskTally, Updated,
};
use jt_app::ports::{UnitOfWork, WorkspacePolicy};
use jt_ledger::Actor;
use jt_prospects::{
    Brief, Bucket, Claim, CreateInput, DecisionKind, EntityKind, FieldInput, Key, KeyKind,
    Prospect, ProspectId, ProspectStatus, Reason, Recorder, RejectReason, ResearchTask,
    ResearchTaskId, SourceRef, SourceRefInput, TaskKind, TaskStatus, derive_keys,
};
use jt_strategy::{Area, Sections, StrategyVersion, StrategyVersionId, VersionStatus};
use jt_tenancy::{UserId, WorkspaceId};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::fakes::FIXED_NOW;
use crate::inbox_contract::Fixture;

/// `FIXED_NOW` plus `s` seconds.
pub fn at(s: i64) -> OffsetDateTime {
    FIXED_NOW + Duration::seconds(s)
}

/// The recorder the contracts write as.
pub fn human(user: UserId) -> Recorder {
    Recorder::Human { user_id: user }
}

fn source() -> Vec<SourceRefInput> {
    vec![SourceRefInput::Url {
        url: "https://ornek.example.invalid/iletisim".into(),
        note: Some("contact page".into()),
    }]
}

fn field(value: &str) -> Option<FieldInput<String>> {
    Some(FieldInput {
        value: value.to_owned(),
        sources: source(),
        captured_at: FIXED_NOW - Duration::days(1),
    })
}

/// A valid create input for a business called `name` in İstanbul with phone `phone`.
pub fn input(name: &str, phone: &str) -> CreateInput {
    CreateInput {
        business_name: name.into(),
        entity_kind: EntityKind::LegalEntity,
        sector: Some("kafe".into()),
        city: Some("İstanbul".into()),
        district: Some("Kadıköy".into()),
        language: Some("tr".into()),
        segment_key: Some("kafeler".into()),
        country: None,
        labels: vec!["sicak".into()],
        phone: field(phone),
        email: None,
        website: None,
        instagram: None,
        tiktok: None,
        address: None,
        contact_person: None,
        size: None,
        signals: vec![],
        notes: "a corner cafe".into(),
        icp_key: None,
        research_task_id: None,
        discovered_at: vec![],
        distinct_from: vec![],
        request_key: None,
    }
}

/// The prospect `input` builds for workspace `ws`, created at `created_at`.
pub fn prospect(
    ws: WorkspaceId,
    user: UserId,
    input: CreateInput,
    created_at: OffsetDateTime,
) -> Prospect {
    jt_prospects::validate_create(&input, created_at, &human(user)).expect("a valid input");
    jt_prospects::build(
        input,
        ProspectId(Uuid::now_v7()),
        ws,
        created_at,
        human(user),
    )
}

/// Stores `p` with its derived keys in one bundle.
pub async fn store(uow: &Arc<dyn UnitOfWork>, p: &Prospect) -> Inserted {
    let mut t = uow.tenant(p.workspace_id).await.unwrap();
    t.prospects().lock_pool().await.unwrap();
    let out = t.prospects().insert(p, &derive_keys(p)).await.unwrap();
    t.commit().await.unwrap();
    out
}

async fn get(uow: &Arc<dyn UnitOfWork>, ws: WorkspaceId, id: ProspectId) -> Option<Prospect> {
    let mut t = uow.tenant(ws).await.unwrap();
    t.prospects().get(id).await.unwrap()
}

/// An approved strategy version of `ws`, for research tasks to hang off.
pub async fn approved_version(uow: &Arc<dyn UnitOfWork>, ws: WorkspaceId) -> StrategyVersionId {
    let id = StrategyVersionId::new_v7();
    let mut t = uow.tenant(ws).await.unwrap();
    t.strategy()
        .insert(StrategyVersion {
            id,
            workspace_id: ws,
            number: 1,
            status: VersionStatus::Approved,
            sections: Sections::default(),
            created_at: FIXED_NOW,
            created_by: Actor::System {
                component: "prospects_contract".into(),
            },
            submitted_at: Some(FIXED_NOW),
            approved_at: Some(FIXED_NOW),
            approved_by: None,
            archived_at: None,
        })
        .await
        .unwrap();
    t.commit().await.unwrap();
    id
}

/// An open task of `ws` under `version`.
pub fn task(
    ws: WorkspaceId,
    user: UserId,
    version: StrategyVersionId,
    kind: TaskKind,
    created_at: OffsetDateTime,
) -> ResearchTask {
    ResearchTask {
        id: ResearchTaskId(Uuid::now_v7()),
        workspace_id: ws,
        kind,
        strategy_version_id: version,
        brief: Brief {
            segment_key: Some("kafeler".into()),
            sectors: vec!["kafe".into()],
            areas: vec![Area {
                city: "İstanbul".into(),
                district: None,
            }],
            ..Brief::default()
        },
        rubric_digest: "d".repeat(64),
        daily_cap: 20,
        status: TaskStatus::Open,
        claim: None,
        created_by: human(user),
        created_at,
        closed_at: None,
        close_note: String::new(),
    }
}

fn hash(n: u8) -> String {
    format!("{n:02x}").repeat(32)
}

/// The key fingerprint the contracts block under.
pub const FP: &str = "0123456789abcdef";

/// A rejection of `p` decided at `at`.
fn rejected(p: &Prospect, user: UserId, at: OffsetDateTime) -> Prospect {
    Prospect {
        status: ProspectStatus::Rejected,
        decision: Some(jt_prospects::Decision {
            kind: DecisionKind::Rejected(RejectReason::NotIcp),
            note: String::new(),
            by: human(user),
            at,
        }),
        ..p.clone()
    }
}

pub async fn insert_then_get_round_trips_every_field(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let version = approved_version(&uow, f.ws).await;
    let t = task(
        f.ws,
        f.user,
        version,
        TaskKind::AdHoc {
            target_count: 5,
            icp_key: None,
        },
        at(0),
    );
    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert!(tx.research_tasks().insert(&t).await.unwrap());
    tx.commit().await.unwrap();

    let mut i = input("Örnek Kafe", "0500 000 00 00");
    i.email = field("bilgi@ornek.example.invalid");
    i.website = field("https://www.ornek.example.invalid/");
    i.instagram = field("@ornek.kafe");
    i.tiktok = field("@ornek.kafe");
    i.address = field("Örnek Sokak 0");
    i.contact_person = Some(FieldInput {
        value: jt_prospects::ContactPerson {
            name: "Ayşe Örnek".into(),
            role: "Kurucu".into(),
        },
        sources: source(),
        captured_at: FIXED_NOW,
    });
    i.size = Some(FieldInput {
        value: jt_prospects::SizeHint {
            branches: Some(2),
            employees: Some(jt_prospects::EmployeeBand::B10To49),
            note: Some("two branches".into()),
        },
        sources: source(),
        captured_at: FIXED_NOW,
    });
    i.signals = vec![jt_prospects::SignalInput {
        text: "new menu".into(),
        source: source().remove(0),
    }];
    i.research_task_id = Some(t.id);
    i.icp_key = Some("kafeler_ist".into());
    i.discovered_at = source();
    i.distinct_from = vec![ProspectId(Uuid::from_u128(7))];
    let mut p = prospect(f.ws, f.user, i, at(1));
    p.contact.email.as_mut().unwrap().deliverable = false;
    assert_eq!(store(&uow, &p).await, Inserted::Ok);
    assert_eq!(get(&uow, f.ws, p.id).await.as_ref(), Some(&p));
    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert_eq!(tx.prospects().lock(p.id).await.unwrap().as_ref(), Some(&p));
    assert_eq!(tx.prospects().keys_of(p.id).await.unwrap(), derive_keys(&p));
    let back = tx.research_tasks().get(t.id).await.unwrap();
    assert_eq!(back.as_ref(), Some(&t));
    assert_eq!(
        tx.prospects().get(ProspectId::new_v7()).await.unwrap(),
        None
    );
    // A taken id is a conflict.
    let err = tx.prospects().insert(&p, &[]).await.unwrap_err();
    assert_eq!(err.code, jt_app::error::ErrorCode::Conflict);
    drop(tx);
    // No purge time is stored: the use cases compute it from the current policy.
    let mut timed = prospect(f.ws, f.user, input("Zamanlı Kafe", "0500 000 00 99"), at(2));
    timed.purge_after = Some(at(1_000));
    assert_eq!(store(&uow, &timed).await, Inserted::Ok);
    assert_eq!(get(&uow, f.ws, timed.id).await.unwrap().purge_after, None);
}

pub async fn keys_are_bounded_and_decisions_match_the_status(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let p = prospect(f.ws, f.user, input("Örnek Kafe", "0500 000 00 00"), at(0));
    let long = Key {
        kind: KeyKind::Domain,
        value: "a".repeat(401),
    };
    let mut t = uow.tenant(f.ws).await.unwrap();
    let err = t.prospects().insert(&p, &[long]).await.unwrap_err();
    assert_eq!(err.code, jt_app::error::ErrorCode::Internal);
    drop(t);
    let mut t = uow.tenant(f.ws).await.unwrap();
    let longest = Key {
        kind: KeyKind::Domain,
        value: "a".repeat(400),
    };
    assert_eq!(
        t.prospects().insert(&p, &[longest]).await.unwrap(),
        Inserted::Ok
    );
    t.commit().await.unwrap();
    // A rejection has its decision, a new prospect none.
    let mut t = uow.tenant(f.ws).await.unwrap();
    let undecided = Prospect {
        status: ProspectStatus::Rejected,
        revision: 2,
        ..p.clone()
    };
    let err = t.prospects().update(&undecided, &[], 1).await.unwrap_err();
    assert_eq!(err.code, jt_app::error::ErrorCode::Internal);
    drop(t);
    let mut t = uow.tenant(f.ws).await.unwrap();
    let err = t
        .prospects()
        .set_status(p.id, ProspectStatus::Rejected, None, at(1), 1)
        .await
        .unwrap_err();
    assert_eq!(err.code, jt_app::error::ErrorCode::Internal);
    drop(t);
    let mut t = uow.tenant(f.ws).await.unwrap();
    let decided = rejected(&p, f.user, at(1));
    let err = t
        .prospects()
        .set_status(
            p.id,
            ProspectStatus::New,
            decided.decision.as_ref(),
            at(1),
            1,
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, jt_app::error::ErrorCode::Internal);
}

pub async fn hard_key_duplicate_is_reported_with_its_owner(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let first = prospect(f.ws, f.user, input("Örnek Kafe", "0500 000 00 00"), at(0));
    assert_eq!(store(&uow, &first).await, Inserted::Ok);
    let second = prospect(f.ws, f.user, input("Başka Kafe", "+90 500 000 0000"), at(1));
    assert_eq!(
        store(&uow, &second).await,
        Inserted::DuplicateKey {
            kind: KeyKind::Phone,
            prospect_id: first.id
        }
    );
    assert_eq!(get(&uow, f.ws, second.id).await, None, "nothing written");
    // The other workspace may hold the same number.
    let other = prospect(
        f.other,
        f.user,
        input("Örnek Kafe", "0500 000 00 00"),
        at(2),
    );
    assert_eq!(store(&uow, &other).await, Inserted::Ok);
}

pub async fn soft_keys_never_conflict(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let mut a = input("Örnek Kafe", "0500 000 00 01");
    a.website = field("https://ornek.example.invalid");
    let mut b = input("Örnek Kafe", "0500 000 00 02");
    b.website = field("https://ornek.example.invalid/sube");
    let (a, b) = (
        prospect(f.ws, f.user, a, at(0)),
        prospect(f.ws, f.user, b, at(1)),
    );
    assert_eq!(store(&uow, &a).await, Inserted::Ok);
    assert_eq!(store(&uow, &b).await, Inserted::Ok);
    let mut t = uow.tenant(f.ws).await.unwrap();
    let found = t
        .prospects()
        .find_by_keys(&[
            Key {
                kind: KeyKind::Domain,
                value: "ornek.example.invalid".into(),
            },
            Key {
                kind: KeyKind::NameCity,
                value: "ornek kafe|istanbul".into(),
            },
        ])
        .await
        .unwrap();
    let mut expected = vec![
        (KeyKind::Domain, a.id),
        (KeyKind::Domain, b.id),
        (KeyKind::NameCity, a.id),
        (KeyKind::NameCity, b.id),
    ];
    expected.sort();
    assert_eq!(found, expected);
    assert!(t.prospects().find_by_keys(&[]).await.unwrap().is_empty());
}

pub async fn update_is_revision_checked(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let p = prospect(f.ws, f.user, input("Örnek Kafe", "0500 000 00 00"), at(0));
    store(&uow, &p).await;
    let mut changed = p.clone();
    changed.notes = "changed".into();
    changed.revision = 2;
    changed.updated_at = at(10);
    let mut t = uow.tenant(f.ws).await.unwrap();
    let keys = derive_keys(&changed);
    assert_eq!(
        t.prospects().update(&changed, &keys, 2).await.unwrap(),
        Updated::Stale
    );
    assert_eq!(
        t.prospects().update(&changed, &keys, 1).await.unwrap(),
        Updated::Ok
    );
    t.commit().await.unwrap();
    let back = get(&uow, f.ws, p.id).await.unwrap();
    assert_eq!(back.notes, "changed");
    assert_eq!(back.revision, 2);
    assert_eq!(back.updated_at, at(10));
    assert_eq!(back.created_at, p.created_at);
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.prospects().update(&changed, &keys, 1).await.unwrap(),
        Updated::Stale,
        "the same revision twice"
    );
    let mut missing = changed.clone();
    missing.id = ProspectId::new_v7();
    let err = t.prospects().update(&missing, &[], 1).await.unwrap_err();
    assert_eq!(err.code, jt_app::error::ErrorCode::NotFound);
}

pub async fn update_replaces_keys(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let p = prospect(f.ws, f.user, input("Örnek Kafe", "0500 000 00 00"), at(0));
    let q = prospect(f.ws, f.user, input("Başka Kafe", "0500 000 00 09"), at(1));
    store(&uow, &p).await;
    store(&uow, &q).await;
    let mut changed = p.clone();
    changed.contact.phone = None;
    changed.contact.email = Some(jt_prospects::Field {
        value: "bilgi@ornek.example.invalid".into(),
        evidence: p.contact.phone.clone().unwrap().evidence,
        deliverable: true,
    });
    let keys = derive_keys(&changed);
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.prospects().update(&changed, &keys, 1).await.unwrap(),
        Updated::Ok
    );
    assert_eq!(t.prospects().keys_of(p.id).await.unwrap(), keys);
    t.commit().await.unwrap();
    // The old phone is free now; the other prospect's phone is not.
    let reuse = prospect(f.ws, f.user, input("Yeni Kafe", "0500 000 00 00"), at(2));
    assert_eq!(store(&uow, &reuse).await, Inserted::Ok);
    let mut steal = get(&uow, f.ws, p.id).await.unwrap();
    steal.contact.phone = q.contact.phone.clone();
    let keys = derive_keys(&steal);
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.prospects().update(&steal, &keys, 2).await.unwrap(),
        Updated::DuplicateKey {
            kind: KeyKind::Phone,
            prospect_id: q.id
        }
    );
    t.commit().await.unwrap();
    assert_eq!(
        get(&uow, f.ws, p.id).await.unwrap().revision,
        2,
        "nothing written"
    );
}

pub async fn record_score_sets_latest_in_the_same_call(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let p = prospect(f.ws, f.user, input("Örnek Kafe", "0500 000 00 00"), at(0));
    store(&uow, &p).await;
    let row = |id: u128, score: u8, s: i64| ScoreRow {
        id: Uuid::from_u128(id),
        prospect_id: p.id,
        score,
        reasons: vec![Reason {
            criterion: "fit".into(),
            points: score,
            evidence: "their menu".into(),
            source: Some(SourceRef::Url {
                url: "https://ornek.example.invalid/menu".into(),
                note: None,
            }),
        }],
        rubric_digest: format!("digest-{id}"),
        strategy_version_id: None,
        recorder: human(f.user),
        at: at(s),
    };
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.prospects().record_score(&row(1, 40, 10)).await.unwrap();
    t.prospects().record_score(&row(2, 80, 20)).await.unwrap();
    // An older score recorded late is history, not the latest.
    t.prospects().record_score(&row(3, 10, 5)).await.unwrap();
    t.commit().await.unwrap();
    let back = get(&uow, f.ws, p.id).await.unwrap();
    let latest = back.latest_score.unwrap();
    assert_eq!(
        (latest.score, latest.digest.as_str(), latest.at),
        (80, "digest-2", at(20))
    );
    assert_eq!(back.revision, 1, "a score is not an edit");
    assert_eq!(back.updated_at, p.updated_at);
    let mut t = uow.tenant(f.ws).await.unwrap();
    let scores = t.prospects().scores(p.id, 2).await.unwrap();
    assert_eq!(scores, vec![row(2, 80, 20), row(1, 40, 10)]);
    assert_eq!(t.prospects().count_unscored("digest-2").await.unwrap(), 0);
    assert_eq!(t.prospects().count_unscored("digest-9").await.unwrap(), 1);
    let mut missing = row(4, 1, 1);
    missing.prospect_id = ProspectId::new_v7();
    let err = t.prospects().record_score(&missing).await.unwrap_err();
    assert_eq!(err.code, jt_app::error::ErrorCode::NotFound);
}

pub async fn list_filters_and_cursor(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let version = approved_version(&uow, f.ws).await;
    let t = task(
        f.ws,
        f.user,
        version,
        TaskKind::AdHoc {
            target_count: 5,
            icp_key: None,
        },
        at(0),
    );
    let mut tx = uow.tenant(f.ws).await.unwrap();
    tx.research_tasks().insert(&t).await.unwrap();
    tx.commit().await.unwrap();
    let mut ids = Vec::new();
    for n in 0..5u8 {
        let mut i = input(&format!("Kafe {n}"), &format!("0500 000 00 0{n}"));
        if n % 2 == 0 {
            i.research_task_id = Some(t.id);
        }
        if n == 4 {
            i.city = Some("Ankara".into());
        }
        let p = prospect(f.ws, f.user, i, at(i64::from(n)));
        store(&uow, &p).await;
        ids.push(p.id);
    }
    // One scored 60 (bucket 50-74) and qualified.
    let mut tx = uow.tenant(f.ws).await.unwrap();
    tx.prospects()
        .record_score(&ScoreRow {
            id: Uuid::now_v7(),
            prospect_id: ids[2],
            score: 60,
            reasons: vec![],
            rubric_digest: "d".into(),
            strategy_version_id: None,
            recorder: human(f.user),
            at: at(30),
        })
        .await
        .unwrap();
    tx.prospects()
        .set_status(ids[2], ProspectStatus::Qualified, None, at(31), 1)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let all = |q: ProspectQuery| ProspectQuery { limit: 10, ..q };
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let page = tx
        .prospects()
        .list(&all(ProspectQuery::default()))
        .await
        .unwrap();
    let listed: Vec<ProspectId> = page.items.iter().map(|r| r.id).collect();
    assert_eq!(
        listed,
        ids.iter().rev().copied().collect::<Vec<_>>(),
        "newest first"
    );
    assert_eq!(page.next, None);
    // The fields a row holds, never their values: sector, city, district, language, segment,
    // labels, phone, notes.
    assert_eq!(page.items[0].fields.len(), 8);
    drop(tx);
    let by = |q: ProspectQuery| {
        let uow = uow.clone();
        let ws = f.ws;
        async move {
            let mut t = uow.tenant(ws).await.unwrap();
            let page = t.prospects().list(&all(q)).await.unwrap();
            page.items.iter().map(|r| r.id).collect::<Vec<_>>()
        }
    };
    assert_eq!(
        by(ProspectQuery::default().only(CountBy::Status, ProspectStatus::Qualified.key())).await,
        [ids[2]]
    );
    assert_eq!(
        by(ProspectQuery::default().only(CountBy::Task, t.id)).await,
        [ids[4], ids[2], ids[0]]
    );
    assert_eq!(
        by(ProspectQuery::default().only(CountBy::City, "Ankara")).await,
        [ids[4]]
    );
    assert_eq!(
        by(ProspectQuery::default().only(CountBy::Bucket, Bucket::B50To74.key())).await,
        [ids[2]]
    );
    assert!(
        by(ProspectQuery::default().only(CountBy::Bucket, Bucket::B75To100.key()))
            .await
            .is_empty()
    );
    // A task's prospects, counted whatever their status.
    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert_eq!(tx.prospects().count_for_task(t.id).await.unwrap(), 3);
    assert_eq!(
        tx.prospects()
            .count_for_task(ResearchTaskId::new_v7())
            .await
            .unwrap(),
        0
    );
    // The tasks' tallies in one read: found, qualified now, the newest's time; a task with none
    // is left out.
    // The "day" asked about here is [at(1), at(4)): only the prospect created at(2) is in it.
    let none = ResearchTaskId::new_v7();
    assert_eq!(
        tx.prospects()
            .task_tallies(&[none, t.id], at(1), at(4))
            .await
            .unwrap(),
        [TaskTally {
            task_id: t.id,
            found: 3,
            qualified: 1,
            found_today: 1,
            last_found_at: at(4),
        }]
    );
    assert!(
        tx.prospects()
            .task_tallies(&[], at(0), at(9))
            .await
            .unwrap()
            .is_empty()
    );
    drop(tx);
    let mut o = uow.tenant(f.other).await.unwrap();
    assert_eq!(o.prospects().count_for_task(t.id).await.unwrap(), 0);
    assert!(
        o.prospects()
            .task_tallies(&[t.id], at(0), at(9))
            .await
            .unwrap()
            .is_empty(),
        "another workspace's prospects are not counted"
    );
    drop(o);
    // Pages of two, following the cursor.
    let mut t = uow.tenant(f.ws).await.unwrap();
    let mut seen = Vec::new();
    let mut after: Option<ListCursor> = None;
    loop {
        let page = t
            .prospects()
            .list(&ProspectQuery {
                limit: 2,
                after,
                ..Default::default()
            })
            .await
            .unwrap();
        seen.extend(page.items.iter().map(|r| r.id));
        match page.next {
            Some(c) => after = Some(c),
            None => break,
        }
    }
    assert_eq!(seen, ids.iter().rev().copied().collect::<Vec<_>>());
}

/// `rows` in value order (`None` first), to compare a count whose order is the adapter's.
fn sorted(mut rows: Vec<(Option<String>, u32)>) -> Vec<(Option<String>, u32)> {
    rows.sort();
    rows
}

pub async fn the_purpose_filters_and_every_filter_counts(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let version = approved_version(&uow, f.ws).await;
    let t = task(
        f.ws,
        f.user,
        version,
        TaskKind::Standing {
            icp_key: "kafeler_merkez".into(),
        },
        at(0),
    );
    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert!(tx.research_tasks().insert(&t).await.unwrap());
    tx.commit().await.unwrap();
    // Two prospects sought for the central cafes (the task's, one of them in Ankara), one for the
    // seaside ones, one for no purpose.
    let mut ids = Vec::new();
    for (n, purpose, city, from_task) in [
        (0u8, Some("kafeler_merkez"), "İstanbul", Some(t.id)),
        (1, Some("kafeler_merkez"), "Ankara", Some(t.id)),
        (2, Some("kafeler_sahil"), "İstanbul", None),
        (3, None, "İstanbul", None),
    ] {
        let label = if n == 3 { "Işık Kafe" } else { "Kafe" };
        let mut i = input(&format!("{label} {n}"), &format!("0500 000 00 1{n}"));
        i.icp_key = purpose.map(str::to_owned);
        i.city = Some(city.into());
        i.research_task_id = from_task;
        let p = prospect(f.ws, f.user, i, at(i64::from(n)));
        assert_eq!(store(&uow, &p).await, Inserted::Ok);
        ids.push(p.id);
    }
    // The first scored 80 (bucket 75-100) and qualified.
    let mut tx = uow.tenant(f.ws).await.unwrap();
    tx.prospects()
        .record_score(&ScoreRow {
            id: Uuid::now_v7(),
            prospect_id: ids[0],
            score: 80,
            reasons: vec![],
            rubric_digest: "d".into(),
            strategy_version_id: None,
            recorder: human(f.user),
            at: at(30),
        })
        .await
        .unwrap();
    tx.prospects()
        .set_status(ids[0], ProspectStatus::Qualified, None, at(31), 1)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let s = |v: &str| Some(v.to_owned());
    let all = ProspectQuery {
        limit: 10,
        ..Default::default()
    };
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let page = tx
        .prospects()
        .list(&all.clone().only(CountBy::Purpose, "kafeler_merkez"))
        .await
        .unwrap();
    assert_eq!(
        page.items.iter().map(|r| r.id).collect::<Vec<_>>(),
        [ids[1], ids[0]]
    );
    assert_eq!(page.items[0].icp_key.as_deref(), Some("kafeler_merkez"));
    // Every filter's values, counted under no filter.
    let p = tx.prospects();
    assert_eq!(
        sorted(p.count_by(&all, CountBy::Status).await.unwrap()),
        [(s("new"), 3), (s("qualified"), 1)]
    );
    assert_eq!(
        sorted(p.count_by(&all, CountBy::Segment).await.unwrap()),
        [(s("kafeler"), 4)]
    );
    assert_eq!(
        sorted(p.count_by(&all, CountBy::Purpose).await.unwrap()),
        [(None, 1), (s("kafeler_merkez"), 2), (s("kafeler_sahil"), 1)]
    );
    assert_eq!(
        sorted(p.count_by(&all, CountBy::Bucket).await.unwrap()),
        [(None, 3), (s("75-100"), 1)]
    );
    assert_eq!(
        sorted(p.count_by(&all, CountBy::City).await.unwrap()),
        [(s("Ankara"), 1), (s("İstanbul"), 3)]
    );
    assert_eq!(
        sorted(p.count_by(&all, CountBy::Task).await.unwrap()),
        [(None, 2), (Some(t.id.to_string()), 2)]
    );
    // Under a filter: only what it selects is counted.
    let in_istanbul = all.clone().only(CountBy::City, "İstanbul");
    assert_eq!(
        sorted(p.count_by(&in_istanbul, CountBy::Purpose).await.unwrap()),
        [(None, 1), (s("kafeler_merkez"), 1), (s("kafeler_sahil"), 1)]
    );
    let new = all.clone().only(CountBy::Status, ProspectStatus::New.key());
    assert_eq!(
        sorted(p.count_by(&new, CountBy::City).await.unwrap()),
        [(s("Ankara"), 1), (s("İstanbul"), 2)]
    );
    let top = all.clone().only(CountBy::Bucket, Bucket::B75To100.key());
    assert_eq!(
        sorted(p.count_by(&top, CountBy::Purpose).await.unwrap()),
        [(s("kafeler_merkez"), 1)]
    );
    let central = all.clone().only(CountBy::Purpose, "kafeler_merkez");
    assert_eq!(
        sorted(p.count_by(&central, CountBy::Task).await.unwrap()),
        [(Some(t.id.to_string()), 2)]
    );
    // A part of the name finds it in either letter case, the Turkish letters included, and every
    // filter is counted under the search; a wildcard is an ordinary character.
    for (name, found) in [
        ("ışık", 1),
        ("ISIK", 1),
        ("İŞIK", 1),
        ("kafe 2", 1),
        ("kafe", 4),
        ("kafe 7", 0),
        ("%", 0),
    ] {
        let named = ProspectQuery {
            name: Some(jt_prospects::search_fold(name)),
            ..all.clone()
        };
        let page = tx.prospects().list(&named).await.unwrap();
        assert_eq!(page.items.len(), found, "{name}");
        let by_status = tx.prospects().count_by(&named, CountBy::Status).await;
        let counted: u32 = by_status.unwrap().iter().map(|(_, n)| n).sum();
        assert_eq!(counted as usize, found, "{name}");
    }
    // Several values of one class: any of them passes, "without one" among them.
    let both = ProspectQuery {
        among: [(
            CountBy::Purpose,
            vec!["kafeler_sahil".to_owned(), NO_VALUE.to_owned()],
        )]
        .into(),
        ..all.clone()
    };
    let found = tx.prospects().list(&both).await.unwrap().items;
    assert_eq!(
        found.iter().map(|r| r.id).collect::<Vec<_>>(),
        [ids[3], ids[2]]
    );
    let recent = ProspectQuery {
        created_from: Some(at(2)),
        ..all.clone()
    };
    assert_eq!(tx.prospects().list(&recent).await.unwrap().items.len(), 2);
    // Every order, those without a value last in both directions; equals newest first.
    let ranks: Vec<String> = vec!["kafeler_sahil".into(), "kafeler_merkez".into()];
    for (by, descending, expected) in [
        (SortBy::Created, false, [0, 1, 2, 3]),
        (SortBy::Score, true, [0, 3, 2, 1]),
        (SortBy::Score, false, [0, 3, 2, 1]),
        (SortBy::Name, false, [3, 0, 1, 2]),
        (SortBy::Name, true, [2, 1, 0, 3]),
        (SortBy::City, false, [1, 3, 2, 0]),
        (SortBy::City, true, [3, 2, 0, 1]),
        (SortBy::Purpose, false, [2, 1, 0, 3]),
        (SortBy::Purpose, true, [1, 0, 2, 3]),
        (SortBy::Status, true, [3, 2, 1, 0]),
    ] {
        let sorted = ProspectQuery {
            sort: ProspectSort {
                by,
                descending,
                ranks: ranks.clone(),
            },
            ..all.clone()
        };
        let expected = expected.map(|i: usize| ids[i]);
        let page = tx.prospects().list(&sorted).await.unwrap();
        let got: Vec<_> = page.items.iter().map(|r| r.id).collect();
        assert_eq!(got, expected, "{by:?} descending {descending}");
        // The same order page by page.
        let second = ProspectQuery {
            limit: 2,
            offset: 2,
            ..sorted
        };
        let page = tx.prospects().list(&second).await.unwrap();
        let got: Vec<_> = page.items.iter().map(|r| r.id).collect();
        assert_eq!(got, expected[2..], "{by:?} from the third");
        assert_eq!(page.next, None);
    }
    drop(tx);
    // Another workspace counts none of them.
    let mut o = uow.tenant(f.other).await.unwrap();
    assert!(
        o.prospects()
            .count_by(&all, CountBy::Status)
            .await
            .unwrap()
            .is_empty()
    );
    drop(o);
    // A purpose is written with the record and read back.
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let mut changed = tx.prospects().lock(ids[3]).await.unwrap().unwrap();
    changed.icp_key = s("kafeler_sahil");
    changed.revision = 2;
    assert_eq!(
        tx.prospects()
            .update(&changed, &derive_keys(&changed), 1)
            .await
            .unwrap(),
        Updated::Ok
    );
    tx.commit().await.unwrap();
    assert_eq!(
        get(&uow, f.ws, ids[3]).await.unwrap().icp_key.as_deref(),
        Some("kafeler_sahil")
    );
    // A purpose that is no key is never stored.
    let mut bad = prospect(f.ws, f.user, input("Kafe 9", "0500 000 00 19"), at(9));
    bad.icp_key = s("Kafe Merkez");
    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert!(
        tx.prospects()
            .insert(&bad, &derive_keys(&bad))
            .await
            .is_err()
    );
}

pub async fn delete_returns_keys_and_cascades_scores(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let p = prospect(f.ws, f.user, input("Örnek Kafe", "0500 000 00 00"), at(0));
    store(&uow, &p).await;
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.prospects()
        .record_score(&ScoreRow {
            id: Uuid::now_v7(),
            prospect_id: p.id,
            score: 10,
            reasons: vec![],
            rubric_digest: "d".into(),
            strategy_version_id: None,
            recorder: human(f.user),
            at: at(1),
        })
        .await
        .unwrap();
    // Deleting the scores keeps the record and its latest score.
    assert_eq!(t.prospects().delete_scores(p.id).await.unwrap(), 1);
    assert!(t.prospects().scores(p.id, 10).await.unwrap().is_empty());
    let kept = t.prospects().get(p.id).await.unwrap().unwrap();
    assert_eq!(kept.latest_score.map(|s| s.score), Some(10));
    assert_eq!(t.prospects().delete_scores(p.id).await.unwrap(), 0, "twice");
    t.prospects()
        .record_score(&ScoreRow {
            id: Uuid::now_v7(),
            prospect_id: p.id,
            score: 20,
            reasons: vec![],
            rubric_digest: "d".into(),
            strategy_version_id: None,
            recorder: human(f.user),
            at: at(2),
        })
        .await
        .unwrap();
    assert_eq!(t.prospects().delete(p.id).await.unwrap(), derive_keys(&p));
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(t.prospects().get(p.id).await.unwrap(), None);
    assert!(t.prospects().keys_of(p.id).await.unwrap().is_empty());
    assert!(t.prospects().scores(p.id, 10).await.unwrap().is_empty());
    assert!(
        t.prospects().delete(p.id).await.unwrap().is_empty(),
        "twice"
    );
    // Its phone is free again.
    let again = prospect(f.ws, f.user, input("Örnek Kafe", "0500 000 00 00"), at(2));
    t.prospects()
        .insert(&again, &derive_keys(&again))
        .await
        .unwrap();
}

pub async fn due_for_purge_respects_time(uow: Arc<dyn UnitOfWork>) {
    use jt_prospects::PurgeCutoffs;
    let f = Fixture::new(uow.clone()).await;
    // New prospects by their last update, rejections by their decision time.
    let fresh = prospect(f.ws, f.user, input("Bir", "0500 000 00 01"), at(10));
    let stale = prospect(f.ws, f.user, input("İki", "0500 000 00 02"), at(5));
    let base = prospect(f.ws, f.user, input("Üç", "0500 000 00 03"), at(0));
    let rejection = rejected(&base, f.user, at(7));
    let other = prospect(f.other, f.user, input("Dört", "0500 000 00 04"), at(0));
    for p in [&fresh, &stale, &rejection, &other] {
        store(&uow, p).await;
    }
    let due = |rejected: i64, unpromoted: i64, limit: u32| {
        let uow = uow.clone();
        let ws = f.ws;
        async move {
            let mut t = uow.tenant(ws).await.unwrap();
            t.prospects()
                .due_for_purge(
                    PurgeCutoffs {
                        rejected: at(rejected),
                        unpromoted: at(unpromoted),
                    },
                    limit,
                )
                .await
                .unwrap()
        }
    };
    assert!(due(6, 4, 10).await.is_empty());
    assert_eq!(due(6, 5, 10).await, [stale.id], "at the cutoff is due");
    assert_eq!(due(7, 5, 10).await, [stale.id, rejection.id]);
    assert_eq!(
        due(7, 10, 10).await,
        [stale.id, rejection.id, fresh.id],
        "earliest first"
    );
    assert_eq!(due(7, 10, 1).await, [stale.id]);
    // The rejection counts from its decision, not its last update.
    assert_eq!(due(6, 1_000, 10).await, [stale.id, fresh.id]);
    // A promoted or do-not-contact prospect is never due.
    let person = f.insert_person("Bir").await;
    let journey = jt_inbox::begin_journey(
        jt_inbox::JourneyId::new_v7(),
        f.ws,
        person.id,
        jt_inbox::Source::Import,
        FIXED_NOW,
    );
    let journey_id = journey.journey().id;
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.people().set_write_time(FIXED_NOW).await.unwrap();
    t.journeys().insert_initial(journey).await.unwrap();
    let promoted = t
        .prospects()
        .set_promoted(
            fresh.id,
            &jt_prospects::Promotion {
                person_id: person.id,
                journey_id,
                at: at(11),
                score: None,
                bucket: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(promoted, Promoted::Ok);
    let dnc = jt_prospects::Decision {
        kind: DecisionKind::DoNotContact(jt_prospects::DncReason::Objected),
        note: String::new(),
        by: human(f.user),
        at: at(1),
    };
    t.prospects()
        .set_status(stale.id, ProspectStatus::DoNotContact, Some(&dnc), at(1), 1)
        .await
        .unwrap();
    t.commit().await.unwrap();
    assert_eq!(due(1_000, 1_000, 10).await, [rejection.id]);
}

pub async fn status_promotion_and_counts(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let p = prospect(f.ws, f.user, input("Örnek Kafe", "0500 000 00 00"), at(0));
    let q = prospect(f.ws, f.user, input("Başka Kafe", "0500 000 00 01"), at(5));
    store(&uow, &p).await;
    store(&uow, &q).await;
    let decision = jt_prospects::Decision {
        kind: DecisionKind::Rejected(RejectReason::NotIcp),
        note: String::new(),
        by: human(f.user),
        at: at(10),
    };
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.prospects()
            .set_status(p.id, ProspectStatus::Rejected, Some(&decision), at(10), 2)
            .await
            .unwrap(),
        Updated::Stale
    );
    assert_eq!(
        t.prospects()
            .set_status(p.id, ProspectStatus::Rejected, Some(&decision), at(10), 1)
            .await
            .unwrap(),
        Updated::Ok
    );
    t.commit().await.unwrap();
    let back = get(&uow, f.ws, p.id).await.unwrap();
    assert_eq!(back.status, ProspectStatus::Rejected);
    assert_eq!(back.decision, Some(decision));
    assert_eq!(
        (back.purge_after, back.updated_at, back.revision),
        (None, at(10), 2)
    );
    assert_eq!(back.contact, p.contact, "a decision keeps the record");
    let mut t = uow.tenant(f.ws).await.unwrap();
    // A reopen clears the decision.
    t.prospects()
        .set_status(p.id, ProspectStatus::New, None, at(11), 2)
        .await
        .unwrap();
    assert_eq!(
        t.prospects().get(p.id).await.unwrap().unwrap().decision,
        None
    );
    assert_eq!(t.prospects().backlog("kafeler").await.unwrap(), 2);
    assert_eq!(t.prospects().backlog("other").await.unwrap(), 0);
    t.prospects()
        .set_status(q.id, ProspectStatus::Qualified, None, at(12), 1)
        .await
        .unwrap();
    assert_eq!(t.prospects().count_qualified_unpromoted().await.unwrap(), 1);
    assert_eq!(
        t.prospects()
            .created_between(None, at(0), at(5))
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        t.prospects()
            .created_between(None, at(0), at(6))
            .await
            .unwrap(),
        2
    );
    assert_eq!(
        t.prospects()
            .created_between(Some(ResearchTaskId::new_v7()), at(0), at(6))
            .await
            .unwrap(),
        0
    );
    t.commit().await.unwrap();

    // Promotion needs a person and a journey of the workspace.
    let person = f.insert_person("Örnek Kafe").await;
    let journey = jt_inbox::begin_journey(
        jt_inbox::JourneyId::new_v7(),
        f.ws,
        person.id,
        jt_inbox::Source::Import,
        FIXED_NOW,
    );
    let journey_id = journey.journey().id;
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.people().set_write_time(FIXED_NOW).await.unwrap();
    t.journeys().insert_initial(journey).await.unwrap();
    let promotion = jt_prospects::Promotion {
        person_id: person.id,
        journey_id,
        at: at(20),
        score: Some(60),
        bucket: Some(Bucket::B50To74),
    };
    assert_eq!(
        t.prospects().set_promoted(q.id, &promotion).await.unwrap(),
        Promoted::Ok
    );
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    let back = t.prospects().by_person(person.id).await.unwrap().unwrap();
    assert_eq!(back.id, q.id);
    assert_eq!(back.status, ProspectStatus::Promoted);
    assert_eq!(back.promoted, Some(promotion.clone()));
    assert_eq!(back.purge_after, None);
    assert_eq!(back.revision, 3);
    assert_eq!(t.prospects().count_qualified_unpromoted().await.unwrap(), 0);
    assert_eq!(
        t.prospects()
            .promoted_between(at(20), at(21))
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        t.prospects()
            .promoted_between(at(21), at(22))
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        derive_keys(&back),
        t.prospects().keys_of(q.id).await.unwrap(),
        "a promoted prospect keeps its keys"
    );
    // A report reads the prospects created or promoted in its half-open range, oldest first.
    let ids = |rows: Vec<Prospect>| rows.into_iter().map(|p| p.id).collect::<Vec<_>>();
    assert_eq!(
        ids(t.prospects().report_rows(at(0), at(6), 100).await.unwrap()),
        [p.id, q.id]
    );
    assert_eq!(
        ids(t.prospects().report_rows(at(0), at(5), 100).await.unwrap()),
        [p.id]
    );
    assert_eq!(
        ids(t
            .prospects()
            .report_rows(at(20), at(21), 100)
            .await
            .unwrap()),
        [q.id]
    );
    assert!(
        t.prospects()
            .report_rows(at(6), at(20), 100)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        ids(t.prospects().report_rows(at(0), at(21), 1).await.unwrap()),
        [p.id]
    );
    let err = t
        .prospects()
        .set_promoted(ProspectId::new_v7(), &back.promoted.clone().unwrap())
        .await
        .unwrap_err();
    assert_eq!(err.code, jt_app::error::ErrorCode::NotFound);
    // A typed refusal, nothing written: a promoted prospect again, a person another prospect
    // holds.
    assert_eq!(
        t.prospects().set_promoted(q.id, &promotion).await.unwrap(),
        Promoted::NotPromotable {
            status: ProspectStatus::Promoted
        }
    );
    assert_eq!(
        t.prospects().set_promoted(p.id, &promotion).await.unwrap(),
        Promoted::PersonAlreadyLinked { prospect_id: q.id }
    );
    let rejection = rejected(
        &t.prospects().get(p.id).await.unwrap().unwrap(),
        f.user,
        at(30),
    );
    t.prospects()
        .set_status(
            p.id,
            ProspectStatus::Rejected,
            rejection.decision.as_ref(),
            at(30),
            3,
        )
        .await
        .unwrap();
    let other_person = f.insert_person("Başka Kafe").await;
    let other_promotion = jt_prospects::Promotion {
        person_id: other_person.id,
        ..promotion.clone()
    };
    assert_eq!(
        t.prospects()
            .set_promoted(p.id, &other_promotion)
            .await
            .unwrap(),
        Promoted::NotPromotable {
            status: ProspectStatus::Rejected
        }
    );
    assert_eq!(
        t.prospects().get(p.id).await.unwrap().unwrap().status,
        ProspectStatus::Rejected
    );
}

pub async fn research_tasks_round_trip_and_one_standing_per_entry(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let version = approved_version(&uow, f.ws).await;
    let standing = |key: &str, s: i64| {
        task(
            f.ws,
            f.user,
            version,
            TaskKind::Standing {
                icp_key: key.into(),
            },
            at(s),
        )
    };
    let (a, a_again, b) = (
        standing("kafeler", 0),
        standing("kafeler", 1),
        standing("pastaneler", 2),
    );
    let adhoc = task(
        f.ws,
        f.user,
        version,
        TaskKind::AdHoc {
            target_count: 10,
            icp_key: None,
        },
        at(3),
    );
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert!(t.research_tasks().insert(&a).await.unwrap());
    assert!(
        !t.research_tasks().insert(&a_again).await.unwrap(),
        "one open per entry"
    );
    assert!(t.research_tasks().insert(&b).await.unwrap());
    assert!(t.research_tasks().insert(&adhoc).await.unwrap());
    t.commit().await.unwrap();
    // A refusal spoils its bundle: each one in a bundle of its own.
    let mut t = uow.tenant(f.ws).await.unwrap();
    let err = t.research_tasks().insert(&a).await.unwrap_err();
    assert_eq!(err.code, jt_app::error::ErrorCode::Conflict, "a taken id");
    drop(t);
    let mut stray = adhoc.clone();
    stray.id = ResearchTaskId::new_v7();
    stray.strategy_version_id = StrategyVersionId::new_v7();
    let mut t = uow.tenant(f.ws).await.unwrap();
    let err = t.research_tasks().insert(&stray).await.unwrap_err();
    assert_eq!(
        err.code,
        jt_app::error::ErrorCode::NotFound,
        "no such version"
    );
    drop(t);
    let mut t = uow.tenant(f.ws).await.unwrap();
    let open: Vec<ResearchTaskId> = t
        .research_tasks()
        .open_standing(version)
        .await
        .unwrap()
        .iter()
        .map(|t| t.id)
        .collect();
    assert_eq!(open, [a.id, b.id]);
    // Closing one makes room for a new open one of the same entry.
    t.research_tasks()
        .set_status(a.id, TaskStatus::Superseded, at(10), "new version")
        .await
        .unwrap();
    assert!(t.research_tasks().insert(&a_again).await.unwrap());
    let claim = Claim {
        by: human(f.user),
        until: at(7_200),
    };
    t.research_tasks()
        .set_claim(b.id, Some(&claim))
        .await
        .unwrap();
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    let closed = t.research_tasks().get(a.id).await.unwrap().unwrap();
    assert_eq!(closed.status, TaskStatus::Superseded);
    assert_eq!(closed.closed_at, Some(at(10)));
    assert_eq!(closed.close_note, "new version");
    assert_eq!(
        t.research_tasks().lock(b.id).await.unwrap().unwrap().claim,
        Some(claim)
    );
    t.research_tasks().set_claim(b.id, None).await.unwrap();
    assert_eq!(
        t.research_tasks().get(b.id).await.unwrap().unwrap().claim,
        None
    );
    let page = t
        .research_tasks()
        .list(&ResearchTaskQuery {
            status: Some(TaskStatus::Open),
            limit: 2,
            after: None,
        })
        .await
        .unwrap();
    let listed: Vec<ResearchTaskId> = page.items.iter().map(|t| t.id).collect();
    assert_eq!(listed, [adhoc.id, b.id], "newest first");
    let rest = t
        .research_tasks()
        .list(&ResearchTaskQuery {
            status: Some(TaskStatus::Open),
            limit: 2,
            after: page.next,
        })
        .await
        .unwrap();
    assert_eq!(
        rest.items.iter().map(|t| t.id).collect::<Vec<_>>(),
        [a_again.id]
    );
    assert_eq!(rest.next, None);
    let err = t
        .research_tasks()
        .set_status(ResearchTaskId::new_v7(), TaskStatus::Done, at(1), "")
        .await
        .unwrap_err();
    assert_eq!(err.code, jt_app::error::ErrorCode::NotFound);
}

/// `ResearchTaskRepo::carry` (design 2026-11-19 K5): an open standing task re-stamped to a newer
/// version keeps its id, claim and brief, and takes the version's rubric digest and daily cap;
/// nothing else can be carried, and the one-open-standing-task-per-entry rule still holds.
pub async fn research_tasks_are_carried_to_a_newer_version(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let v1 = approved_version(&uow, f.ws).await;
    let v2 = StrategyVersionId::new_v7();
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.strategy()
        .insert(StrategyVersion {
            id: v2,
            workspace_id: f.ws,
            number: 2,
            status: VersionStatus::Draft,
            sections: Sections::default(),
            created_at: FIXED_NOW,
            created_by: Actor::System {
                component: "prospects_contract".into(),
            },
            submitted_at: None,
            approved_at: None,
            approved_by: None,
            archived_at: None,
        })
        .await
        .unwrap();
    let standing = |version, key: &str, s: i64| {
        task(
            f.ws,
            f.user,
            version,
            TaskKind::Standing {
                icp_key: key.into(),
            },
            at(s),
        )
    };
    let (a, b) = (standing(v1, "kafeler", 0), standing(v1, "pastaneler", 1));
    let taken = standing(v2, "pastaneler", 2);
    let adhoc = task(
        f.ws,
        f.user,
        v1,
        TaskKind::AdHoc {
            target_count: 5,
            icp_key: None,
        },
        at(3),
    );
    for x in [&a, &b, &taken, &adhoc] {
        assert!(t.research_tasks().insert(x).await.unwrap());
    }
    let claim = Claim {
        by: human(f.user),
        until: at(7_200),
    };
    t.research_tasks()
        .set_claim(a.id, Some(&claim))
        .await
        .unwrap();
    let digest = "e".repeat(64);
    t.research_tasks()
        .carry(a.id, v2, &digest, 33)
        .await
        .unwrap();
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    let carried = t.research_tasks().get(a.id).await.unwrap().unwrap();
    assert_eq!(
        (
            carried.strategy_version_id,
            carried.rubric_digest.as_str(),
            carried.daily_cap,
            carried.status,
        ),
        (v2, digest.as_str(), 33, TaskStatus::Open)
    );
    assert_eq!(carried.claim, Some(claim));
    assert_eq!(carried.brief, a.brief);
    assert_eq!(carried.created_at, a.created_at);
    let open: Vec<ResearchTaskId> = t
        .research_tasks()
        .open_standing(v2)
        .await
        .unwrap()
        .iter()
        .map(|t| t.id)
        .collect();
    assert_eq!(open, [a.id, taken.id]);
    t.research_tasks()
        .set_status(a.id, TaskStatus::Superseded, at(10), "")
        .await
        .unwrap();
    t.commit().await.unwrap();
    // An ad-hoc task, an unknown one, an unknown version and a closed task are not carried; each
    // refusal in a bundle of its own (a refusal spoils it).
    for (id, version, what) in [
        (adhoc.id, v2, "an ad-hoc task"),
        (ResearchTaskId::new_v7(), v2, "an unknown task"),
        (b.id, StrategyVersionId::new_v7(), "an unknown version"),
        (a.id, v1, "a closed task"),
    ] {
        let mut t = uow.tenant(f.ws).await.unwrap();
        let err = t
            .research_tasks()
            .carry(id, version, &digest, 10)
            .await
            .unwrap_err();
        assert_eq!(err.code, jt_app::error::ErrorCode::NotFound, "{what}");
    }
    // The entry already has an open standing task of the target version: refused.
    let mut t = uow.tenant(f.ws).await.unwrap();
    let err = t
        .research_tasks()
        .carry(b.id, v2, &digest, 10)
        .await
        .unwrap_err();
    assert_eq!(err.code, jt_app::error::ErrorCode::Conflict);
}

pub async fn blocklist_dnc_upgrades_rejected(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let mut t = uow.tenant(f.ws).await.unwrap();
    let b = t.prospect_blocklist();
    b.insert(
        KeyKind::Phone,
        &hash(1),
        BlockReason::Rejected,
        at(0),
        Some(at(100)),
        FP,
    )
    .await
    .unwrap();
    // A longer rejection memory wins; a shorter one does not shorten it.
    b.insert(
        KeyKind::Phone,
        &hash(1),
        BlockReason::Rejected,
        at(1),
        Some(at(200)),
        FP,
    )
    .await
    .unwrap();
    b.insert(
        KeyKind::Phone,
        &hash(1),
        BlockReason::Rejected,
        at(2),
        Some(at(150)),
        FP,
    )
    .await
    .unwrap();
    assert_eq!(
        b.contains(KeyKind::Phone, &hash(1), at(199)).await.unwrap(),
        Some(BlockReason::Rejected)
    );
    assert_eq!(
        b.contains(KeyKind::Phone, &hash(1), at(200)).await.unwrap(),
        None
    );
    b.insert(
        KeyKind::Phone,
        &hash(1),
        BlockReason::DoNotContact,
        at(3),
        None,
        FP,
    )
    .await
    .unwrap();
    assert_eq!(
        b.contains(KeyKind::Phone, &hash(1), at(10_000))
            .await
            .unwrap(),
        Some(BlockReason::DoNotContact),
        "an objection never expires"
    );
    // A weaker reason never downgrades; an erasure is the strongest.
    b.insert(
        KeyKind::Phone,
        &hash(1),
        BlockReason::Rejected,
        at(4),
        Some(at(5)),
        FP,
    )
    .await
    .unwrap();
    assert_eq!(
        b.contains(KeyKind::Phone, &hash(1), at(10_000))
            .await
            .unwrap(),
        Some(BlockReason::DoNotContact)
    );
    b.insert(
        KeyKind::Phone,
        &hash(1),
        BlockReason::Erased,
        at(5),
        None,
        FP,
    )
    .await
    .unwrap();
    b.insert(
        KeyKind::Phone,
        &hash(1),
        BlockReason::DoNotContact,
        at(6),
        None,
        FP,
    )
    .await
    .unwrap();
    assert_eq!(
        b.contains(KeyKind::Phone, &hash(1), at(10_000))
            .await
            .unwrap(),
        Some(BlockReason::Erased)
    );
    // Kinds are apart.
    assert_eq!(
        b.contains(KeyKind::Email, &hash(1), at(0)).await.unwrap(),
        None
    );
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    let err = t
        .prospect_blocklist()
        .insert(
            KeyKind::Phone,
            "not-hex",
            BlockReason::Erased,
            at(0),
            None,
            FP,
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, jt_app::error::ErrorCode::Internal);
    let mut t = uow.tenant(f.ws).await.unwrap();
    let err = t
        .prospect_blocklist()
        .insert(
            KeyKind::Phone,
            &hash(2),
            BlockReason::Rejected,
            at(0),
            None,
            FP,
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, jt_app::error::ErrorCode::Internal);
    // Only a hard key is blocklisted, under a fingerprint of 16 lowercase hex digits.
    for soft in [KeyKind::Domain, KeyKind::NameCity] {
        let mut t = uow.tenant(f.ws).await.unwrap();
        let err = t
            .prospect_blocklist()
            .insert(soft, &hash(2), BlockReason::DoNotContact, at(0), None, FP)
            .await
            .unwrap_err();
        assert_eq!(err.code, jt_app::error::ErrorCode::Internal, "{soft:?}");
    }
    for bad in ["0123", "0123456789ABCDEF", "0123456789abcdeg"] {
        let mut t = uow.tenant(f.ws).await.unwrap();
        let err = t
            .prospect_blocklist()
            .insert(
                KeyKind::Phone,
                &hash(2),
                BlockReason::DoNotContact,
                at(0),
                None,
                bad,
            )
            .await
            .unwrap_err();
        assert_eq!(err.code, jt_app::error::ErrorCode::Internal, "{bad}");
    }
}

pub async fn blocklist_counts_entries_by_key_fingerprint(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let old = "fedcba9876543210";
    let mut t = uow.tenant(f.ws).await.unwrap();
    let b = t.prospect_blocklist();
    assert!(b.key_fingerprints().await.unwrap().is_empty());
    for (n, fp) in [(1, FP), (2, FP), (3, old)] {
        b.insert(
            KeyKind::Phone,
            &hash(n),
            BlockReason::DoNotContact,
            at(0),
            None,
            fp,
        )
        .await
        .unwrap();
    }
    // One hash under one key: a second write of it keeps the stored fingerprint.
    b.insert(
        KeyKind::Phone,
        &hash(3),
        BlockReason::Erased,
        at(1),
        None,
        FP,
    )
    .await
    .unwrap();
    assert_eq!(
        b.key_fingerprints().await.unwrap(),
        vec![(FP.to_owned(), 2), (old.to_owned(), 1)]
    );
    t.commit().await.unwrap();
    let mut o = uow.tenant(f.other).await.unwrap();
    assert!(
        o.prospect_blocklist()
            .key_fingerprints()
            .await
            .unwrap()
            .is_empty()
    );
}

pub async fn request_keys_are_forgotten_by_prefix_and_field(uow: Arc<dyn UnitOfWork>) {
    use serde_json::json;
    let f = Fixture::new(uow.clone()).await;
    let id = Uuid::from_u128(5).to_string();
    let mut t = uow.tenant(f.ws).await.unwrap();
    let r = t.request_keys();
    for (key, response) in [
        ("prospects.create:a", json!({"prospect_id": id})),
        ("prospects.create:b", json!({"prospect_id": id})),
        ("prospects.create:c", json!({"prospect_id": "other"})),
        ("inbox.send:d", json!({"prospect_id": id})),
        ("prospects.create_x", json!({"prospect_id": id})),
    ] {
        assert!(r.store(key, response, FIXED_NOW).await.unwrap(), "{key}");
    }
    assert_eq!(
        r.forget("prospects.create:", "prospect_id", &id)
            .await
            .unwrap(),
        2
    );
    assert_eq!(
        r.forget("prospects.create:", "prospect_id", &id)
            .await
            .unwrap(),
        0,
        "twice"
    );
    for (key, kept) in [
        ("prospects.create:a", false),
        ("prospects.create:b", false),
        ("prospects.create:c", true),
        ("inbox.send:d", true),
        ("prospects.create_x", true),
    ] {
        assert_eq!(
            r.get(key, FIXED_NOW).await.unwrap().is_some(),
            kept,
            "{key}"
        );
    }
    t.commit().await.unwrap();
    // Another workspace's keys are its own.
    let mut o = uow.tenant(f.other).await.unwrap();
    assert!(
        o.request_keys()
            .store("prospects.create:a", json!({"prospect_id": id}), FIXED_NOW)
            .await
            .unwrap()
    );
    o.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.request_keys()
            .forget("prospects.create:", "prospect_id", &id)
            .await
            .unwrap(),
        0
    );
    drop(t);
    let mut o = uow.tenant(f.other).await.unwrap();
    assert!(
        o.request_keys()
            .get("prospects.create:a", FIXED_NOW)
            .await
            .unwrap()
            .is_some()
    );
}

pub async fn blocklist_expired_rejected_is_ignored(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let mut t = uow.tenant(f.ws).await.unwrap();
    let b = t.prospect_blocklist();
    b.insert(
        KeyKind::Tiktok,
        &hash(3),
        BlockReason::Rejected,
        at(0),
        Some(at(10)),
        FP,
    )
    .await
    .unwrap();
    b.insert(
        KeyKind::Tiktok,
        &hash(4),
        BlockReason::Rejected,
        at(0),
        Some(at(20)),
        FP,
    )
    .await
    .unwrap();
    b.insert(
        KeyKind::Tiktok,
        &hash(5),
        BlockReason::DoNotContact,
        at(0),
        None,
        FP,
    )
    .await
    .unwrap();
    assert_eq!(
        b.contains(KeyKind::Tiktok, &hash(3), at(10)).await.unwrap(),
        None
    );
    assert_eq!(b.purge_expired(at(10)).await.unwrap(), 1);
    assert_eq!(b.purge_expired(at(10)).await.unwrap(), 0);
    assert_eq!(b.purge_expired(at(1_000)).await.unwrap(), 1);
    assert_eq!(
        b.contains(KeyKind::Tiktok, &hash(5), at(1_000))
            .await
            .unwrap(),
        Some(BlockReason::DoNotContact),
        "purging never touches an objection"
    );
}

pub async fn lift_refuses_erased(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let mut t = uow.tenant(f.ws).await.unwrap();
    let b = t.prospect_blocklist();
    b.insert(
        KeyKind::Email,
        &hash(6),
        BlockReason::DoNotContact,
        at(0),
        None,
        FP,
    )
    .await
    .unwrap();
    b.insert(
        KeyKind::Email,
        &hash(7),
        BlockReason::Erased,
        at(0),
        None,
        FP,
    )
    .await
    .unwrap();
    b.insert(
        KeyKind::Email,
        &hash(8),
        BlockReason::Rejected,
        at(0),
        Some(at(99)),
        FP,
    )
    .await
    .unwrap();
    assert!(b.lift(KeyKind::Email, &hash(6)).await.unwrap());
    assert!(!b.lift(KeyKind::Email, &hash(6)).await.unwrap(), "twice");
    assert!(!b.lift(KeyKind::Email, &hash(7)).await.unwrap());
    assert!(!b.lift(KeyKind::Email, &hash(8)).await.unwrap());
    assert_eq!(
        b.contains(KeyKind::Email, &hash(6), at(1)).await.unwrap(),
        None
    );
    assert_eq!(
        b.contains(KeyKind::Email, &hash(7), at(1)).await.unwrap(),
        Some(BlockReason::Erased)
    );
}

pub async fn rows_are_workspace_scoped(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let version = approved_version(&uow, f.ws).await;
    let p = prospect(f.ws, f.user, input("Örnek Kafe", "0500 000 00 00"), at(0));
    store(&uow, &p).await;
    let tk = task(
        f.ws,
        f.user,
        version,
        TaskKind::AdHoc {
            target_count: 1,
            icp_key: None,
        },
        at(0),
    );
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.research_tasks().insert(&tk).await.unwrap();
    t.prospect_blocklist()
        .insert(
            KeyKind::Phone,
            &hash(9),
            BlockReason::DoNotContact,
            at(0),
            None,
            FP,
        )
        .await
        .unwrap();
    t.commit().await.unwrap();

    let mut o = uow.tenant(f.other).await.unwrap();
    assert_eq!(o.prospects().get(p.id).await.unwrap(), None);
    assert_eq!(o.prospects().lock(p.id).await.unwrap(), None);
    assert!(o.prospects().keys_of(p.id).await.unwrap().is_empty());
    assert!(
        o.prospects()
            .find_by_keys(&derive_keys(&p))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        o.prospects()
            .list(&ProspectQuery {
                limit: 10,
                ..Default::default()
            })
            .await
            .unwrap()
            .items
            .is_empty()
    );
    assert!(o.prospects().delete(p.id).await.unwrap().is_empty());
    assert_eq!(o.research_tasks().get(tk.id).await.unwrap(), None);
    assert_eq!(
        o.prospect_blocklist()
            .contains(KeyKind::Phone, &hash(9), at(1))
            .await
            .unwrap(),
        None
    );
    assert!(
        !o.prospect_blocklist()
            .lift(KeyKind::Phone, &hash(9))
            .await
            .unwrap()
    );
    // A row for another workspace is refused.
    let err = o.prospects().insert(&p, &[]).await.unwrap_err();
    assert_eq!(err.code, jt_app::error::ErrorCode::Internal);
    drop(o);
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.prospects().get(p.id).await.unwrap().as_ref(),
        Some(&p),
        "still there"
    );
}

pub async fn leads_policy_merges_defaults_key_by_key(uow: Arc<dyn UnitOfWork>) {
    use serde_json::json;
    let f = Fixture::new(uow.clone()).await;
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.workspace_policy().get().await.unwrap(),
        WorkspacePolicy::default()
    );
    assert_eq!(
        t.workspace_policy().read().await.unwrap(),
        WorkspacePolicy::default()
    );
    // Only the keys given are stored; the others keep following their defaults.
    let leads = t
        .workspace_policy()
        .patch_leads(
            json!({"timezone": "America/New_York", "prospects": {"rejected_retention_days": 7}}),
            at(0),
        )
        .await
        .unwrap();
    let mut expected = WorkspacePolicy::default();
    expected.leads.prospects.rejected_retention_days = 7;
    expected.leads.timezone = "America/New_York".into();
    assert_eq!(leads, expected.leads);
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    let leads = t
        .workspace_policy()
        .patch_leads(json!({"prospects": {"rejected_memory_days": 0}}), at(1))
        .await
        .unwrap();
    expected.leads.prospects.rejected_memory_days = 0;
    assert_eq!(leads, expected.leads, "a second patch keeps the first");
    t.commit().await.unwrap();
    // Saving the other policies writes no leads key.
    let mut t = uow.tenant(f.ws).await.unwrap();
    let mut other = t.workspace_policy().get().await.unwrap();
    other.agent_checkin_interval_minutes = 60;
    other.leads.prospects.unpromoted_retention_days = 1;
    t.workspace_policy().set(other, at(2)).await.unwrap();
    t.commit().await.unwrap();
    expected.agent_checkin_interval_minutes = 60;
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(t.workspace_policy().get().await.unwrap(), expected);
    assert_eq!(t.workspace_policy().read().await.unwrap(), expected);
    // A patch that is not an object, or that does not read as a policy, writes nothing.
    let err = t
        .workspace_policy()
        .patch_leads(json!([1]), at(3))
        .await
        .unwrap_err();
    assert_eq!(err.code, jt_app::error::ErrorCode::Internal);
    drop(t);
    let mut t = uow.tenant(f.ws).await.unwrap();
    let err = t
        .workspace_policy()
        .patch_leads(
            json!({"prospects": {"rejected_retention_days": "x"}}),
            at(3),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, jt_app::error::ErrorCode::Internal);
    drop(t);
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(t.workspace_policy().read().await.unwrap(), expected);
    // Another workspace reads its own defaults.
    let mut o = uow.tenant(f.other).await.unwrap();
    assert_eq!(
        o.workspace_policy().read().await.unwrap(),
        WorkspacePolicy::default()
    );
    // A stored partial object reads every missing key as its default (bug class "stale stored
    // aggregate").
    let partial: jt_app::ports::LeadsPolicy = serde_json::from_value(
        serde_json::json!({"prospects": {"rejected_memory_days": 0}, "attachments": {}}),
    )
    .unwrap();
    let mut expected = jt_app::ports::LeadsPolicy::default();
    expected.prospects.rejected_memory_days = 0;
    assert_eq!(partial, expected);
}
