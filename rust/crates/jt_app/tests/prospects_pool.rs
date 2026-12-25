//! Recording, checking, editing and reading prospects (spec 2026-10-30-leads-pool-outreach-design.md
//! §3.1, §3.3, §3.7 caps). Every value is invented: `example.invalid` addresses, numbers made of
//! zeros, made-up business names.

mod support;

use jt_app::ctx::Ctx;
use jt_app::error::{AppError, ErrorCode};
use jt_app::ports::UnitOfWork;
use jt_app::ports::prospects::SortBy;
use jt_app::usecases::inbox::{erasure, people};
use jt_app::usecases::prospects::{self, CheckInput, Flag, ListInput};
use jt_inbox::{IdentityChannel, Source};
use jt_ledger::Actor;
use jt_prospects::{
    Bucket, CreateInput, EntityKind, FieldInput, FieldName, ProspectId, ProspectStatus, Recorder,
    SetFields, SourceRefInput, TaskKind, UpdateInput,
};
use jt_testkit::fakes::FIXED_NOW;
use serde_json::json;
use support::*;
use time::Duration;
use time::macros::datetime;

const PHONE: &str = "0500 000 00 00";
const EMAIL: &str = "bilgi@ornek-kafe.example.invalid";

fn field(value: &str) -> Option<FieldInput<String>> {
    Some(FieldInput {
        value: value.into(),
        sources: vec![SourceRefInput::Url {
            url: "https://ornek-kafe.example.invalid/iletisim".into(),
            note: None,
        }],
        captured_at: FIXED_NOW - Duration::days(1),
    })
}

fn input(name: &str, phone: &str) -> CreateInput {
    CreateInput {
        business_name: name.into(),
        entity_kind: EntityKind::LegalEntity,
        sector: Some("kafe".into()),
        city: Some("İstanbul".into()),
        district: None,
        language: Some("tr".into()),
        segment_key: Some("kafeler".into()),
        country: None,
        labels: vec![],
        phone: field(phone),
        email: None,
        website: None,
        instagram: None,
        tiktok: None,
        address: None,
        contact_person: None,
        size: None,
        signals: vec![],
        notes: String::new(),
        icp_key: None,
        research_task_id: None,
        discovered_at: vec![],
        distinct_from: vec![],
        request_key: None,
    }
}

fn reason(e: &AppError) -> &str {
    e.details["reason"].as_str().unwrap_or_default()
}

fn assert_refused(e: &AppError, code: ErrorCode, why: &str) {
    assert_eq!(e.code, code, "{e:?}");
    assert_eq!(reason(e), why, "{e:?}");
}

async fn create(w: &World, ctx: &Ctx, i: CreateInput) -> Result<jt_prospects::Prospect, AppError> {
    prospects::create(&w.deps, ctx, i).await.map(|o| o.prospect)
}

/// A person in the inbox with `phone`.
async fn inbox_person(w: &World, phone: &str) -> jt_inbox::PersonId {
    people::create(
        &w.deps,
        &w.owner_ctx,
        people::CreateInput {
            display_name: "Örnek Kafe".into(),
            identities: vec![people::IdentityInput {
                channel: IdentityChannel::Phone,
                value: phone.into(),
                capability_id: None,
            }],
            source: Source::Import,
        },
    )
    .await
    .unwrap()
    .person
    .id
}

/// An open ad-hoc research task with `daily_cap`, under an approved strategy.
async fn task(w: &World, daily_cap: u16) -> jt_prospects::ResearchTaskId {
    let version = w.approve_strategy().await;
    let t = jt_testkit::prospects_contract::task(
        w.ws,
        w.owner,
        version,
        TaskKind::AdHoc {
            target_count: 100,
            icp_key: None,
        },
        FIXED_NOW,
    );
    let t = jt_prospects::ResearchTask { daily_cap, ..t };
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.research_tasks().insert(&t).await.unwrap();
    r.commit().await.unwrap();
    t.id
}

#[tokio::test]
async fn create_records_the_agent_connection_as_recorder() {
    let w = world().await;
    let agent = w.agent(&["prospects.work"]).await;
    let p = create(&w, &agent, input("Örnek Kafe", PHONE))
        .await
        .unwrap();
    let Actor::Agent {
        connection_id,
        user_id,
    } = agent.actor.clone()
    else {
        panic!("an agent")
    };
    let expected = Recorder::Agent {
        connection_id,
        user_id,
    };
    assert_eq!(
        p.contact.phone.as_ref().unwrap().evidence.recorder,
        expected
    );
    assert_eq!(p.origin.recorder, expected);
    assert_eq!(p.status, ProspectStatus::New);
    assert_eq!(
        p.purge_after,
        Some(FIXED_NOW + Duration::days(180)),
        "unpromoted retention"
    );
    let entries = w.entries("prospects.created");
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].payload["fields"],
        json!(["sector", "city", "language", "segment_key", "phone"])
    );
}

#[tokio::test]
async fn create_by_human_records_the_user() {
    let w = world().await;
    let p = create(&w, &w.owner_ctx, input("Örnek Kafe", PHONE))
        .await
        .unwrap();
    let expected = Recorder::Human { user_id: w.owner };
    assert_eq!(p.contact.phone.unwrap().evidence.recorder, expected);
    assert_eq!(p.origin.via, jt_prospects::OriginVia::Manual);
}

#[tokio::test]
async fn system_actor_cannot_create() {
    let w = world().await;
    let system = Ctx {
        actor: Actor::System {
            component: "importer".into(),
        },
        ..w.owner_ctx.clone()
    };
    let e = err(create(&w, &system, input("Örnek Kafe", PHONE)).await);
    assert_refused(&e, ErrorCode::Forbidden, "system_actor");
}

#[tokio::test]
async fn refuses_erased_identity_before_anything_else() {
    let w = world().await;
    let person = inbox_person(&w, PHONE).await;
    erasure::erase(
        &w.deps,
        &w.owner_ctx,
        person,
        erasure::EraseInput { confirm: true },
    )
    .await
    .unwrap();
    let e = err(create(&w, &w.owner_ctx, input("Örnek Kafe", PHONE)).await);
    assert_refused(&e, ErrorCode::Forbidden, "erased_identity");
    assert_eq!(
        e.details,
        json!({"reason": "erased_identity"}),
        "no other detail"
    );
}

#[tokio::test]
async fn refuses_blocklisted_key() {
    let w = world().await;
    blocklist(
        &w,
        PHONE,
        jt_app::ports::prospects::BlockReason::DoNotContact,
    )
    .await;
    let e = err(create(&w, &w.owner_ctx, input("Örnek Kafe", PHONE)).await);
    assert_refused(&e, ErrorCode::Forbidden, "do_not_contact");
    assert_eq!(
        e.details,
        json!({"reason": "do_not_contact"}),
        "never a hash"
    );
}

#[tokio::test]
async fn previously_rejected_key_is_a_conflict() {
    let w = world().await;
    blocklist(&w, PHONE, jt_app::ports::prospects::BlockReason::Rejected).await;
    let e = err(create(&w, &w.owner_ctx, input("Örnek Kafe", PHONE)).await);
    assert_refused(&e, ErrorCode::Conflict, "previously_rejected");
}

/// Puts the phone key of `phone` on the workspace's blocklist with `reason`, hashed as the pool
/// hashes it.
async fn blocklist(w: &World, phone: &str, reason: jt_app::ports::prospects::BlockReason) {
    use hmac::{Hmac, KeyInit, Mac};
    let value = jt_prospects::normalise_key(jt_prospects::KeyKind::Phone, phone).unwrap();
    let secret = w
        .deps
        .seal
        .hmac_key(w.ws, prospects::BLOCKLIST_PURPOSE)
        .unwrap();
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(secret.as_ref()).unwrap();
    mac.update(&jt_prospects::blocklist_material(
        jt_prospects::KeyKind::Phone,
        &value,
    ));
    let hash: String = mac
        .finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let expires = (reason == jt_app::ports::prospects::BlockReason::Rejected)
        .then_some(FIXED_NOW + Duration::days(365));
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.prospect_blocklist()
        .insert(
            jt_prospects::KeyKind::Phone,
            &hash,
            reason,
            FIXED_NOW,
            expires,
            jt_testkit::prospects_contract::FP,
        )
        .await
        .unwrap();
    r.commit().await.unwrap();
}

#[tokio::test]
async fn phone_in_inbox_answers_in_inbox_with_person_id() {
    let w = world().await;
    let person = inbox_person(&w, "+905000000000").await;
    let e = err(create(&w, &w.owner_ctx, input("Örnek Kafe", PHONE)).await);
    assert_refused(&e, ErrorCode::Conflict, "in_inbox");
    assert_eq!(e.details["person_id"], json!(person));
}

#[tokio::test]
async fn duplicate_hard_key_names_the_prospect() {
    let w = world().await;
    let first = create(&w, &w.owner_ctx, input("Örnek Kafe", PHONE))
        .await
        .unwrap();
    let e = err(create(&w, &w.owner_ctx, input("Başka Ad", "+90 500 000 00 00")).await);
    assert_refused(&e, ErrorCode::Conflict, "duplicate");
    assert_eq!(e.details["prospect_id"], json!(first.id));
}

#[tokio::test]
async fn possible_duplicate_is_a_flag_not_a_refusal() {
    let w = world().await;
    let first = create(
        &w,
        &w.owner_ctx,
        input("Örnek Kafe Ltd. Şti.", "0500 000 00 01"),
    )
    .await
    .unwrap();
    let out = prospects::create(&w.deps, &w.owner_ctx, input("ÖRNEK KAFE", "0500 000 00 02"))
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(&out.flags).unwrap(),
        json!([{
            "flag": "possible_duplicate",
            "candidates": [{
                "prospect_id": first.id,
                "business_name": "Örnek Kafe Ltd. Şti.",
                "city": "İstanbul",
                "status": "new",
                "matched": ["name_city"],
            }],
        }])
    );
    assert_eq!(w.entries("prospects.created").len(), 2, "both recorded");
}

#[tokio::test]
async fn distinct_from_silences_the_flag_and_is_recorded() {
    let w = world().await;
    let first = create(&w, &w.owner_ctx, input("Örnek Kafe", "0500 000 00 01"))
        .await
        .unwrap();
    let mut branch = input("Örnek Kafe", "0500 000 00 02");
    branch.distinct_from = vec![first.id];
    let second = prospects::create(&w.deps, &w.owner_ctx, branch)
        .await
        .unwrap();
    assert!(second.flags.is_empty());
    assert_eq!(second.prospect.origin.distinct_from, [first.id]);
    let entry = w.entries("prospects.created").pop().unwrap();
    assert_eq!(entry.payload["distinct_from"], 1);
}

#[tokio::test]
async fn a_soft_key_of_a_rejection_is_a_soft_flag() {
    let w = world().await;
    let mut i = input("Örnek Kafe", "0500 000 00 01");
    i.website = field("https://ornek-kafe.example.invalid");
    let first = create(&w, &w.owner_ctx, i).await.unwrap();
    prospects::decide(
        &w.deps,
        &w.owner_ctx,
        first.id,
        prospects::DecideInput {
            decision: prospects::DecideKind::Reject,
            reason: Some(jt_prospects::RejectReason::NotIcp),
            note: None,
            expected_revision: 1,
        },
    )
    .await
    .unwrap();
    // Another phone, the same website: recorded, with the rejection as a soft flag.
    let mut again = input("Başka Ad", "0500 000 00 02");
    again.website = field("https://www.ornek-kafe.example.invalid/menu");
    let out = prospects::create(&w.deps, &w.owner_ctx, again)
        .await
        .unwrap();
    let [Flag::PreviouslyRejectedSoft { candidates }] = out.flags.as_slice() else {
        panic!("one soft rejection flag: {:?}", out.flags)
    };
    assert_eq!(candidates[0].prospect_id, first.id);
    assert_eq!(candidates[0].matched, [jt_prospects::KeyKind::Domain]);
}

#[tokio::test]
async fn daily_cap_per_task_in_workspace_time_zone() {
    // 23:30 UTC on the 30th: already the 31st in Istanbul (UTC+3), still the 30th in New York.
    for (tz, before_midnight, next_day) in [
        (
            "Europe/Istanbul",
            datetime!(2026-10-30 20:30 UTC),
            datetime!(2026-10-30 23:30 UTC),
        ),
        (
            "America/New_York",
            datetime!(2026-10-30 23:30 UTC),
            datetime!(2026-10-31 04:30 UTC),
        ),
    ] {
        let w = world().await;
        set_timezone(&w, tz).await;
        let task = task(&w, 2).await;
        let mut ctx = at(&w.owner_ctx, before_midnight - Duration::hours(1));
        for n in 0..2 {
            let mut i = input(&format!("Kafe {n}"), &format!("0500 000 00 0{n}"));
            i.research_task_id = Some(task);
            create(&w, &ctx, i).await.unwrap();
        }
        ctx = at(&w.owner_ctx, before_midnight);
        let mut third = input("Kafe 3", "0500 000 00 03");
        third.research_task_id = Some(task);
        let e = err(create(&w, &ctx, third.clone()).await);
        assert_refused(&e, ErrorCode::Conflict, "daily_cap");
        assert_eq!(e.details["scope"], "task", "{tz}");
        // The next local day takes it.
        ctx = at(&w.owner_ctx, next_day);
        create(&w, &ctx, third)
            .await
            .unwrap_or_else(|e| panic!("{tz}: {e:?}"));
    }
}

async fn set_timezone(w: &World, tz: &str) {
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.workspace_policy()
        .patch_leads(json!({ "timezone": tz }), FIXED_NOW)
        .await
        .unwrap();
    r.commit().await.unwrap();
}

#[tokio::test]
async fn workspace_ceiling_500() {
    let w = world().await;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    for n in 0..500u32 {
        let p = jt_testkit::prospects_contract::prospect(
            w.ws,
            w.owner,
            input(&format!("Kafe {n}"), &format!("0500 {n:03} 00 00")),
            FIXED_NOW,
        );
        r.prospects().insert(&p, &[]).await.unwrap();
    }
    r.commit().await.unwrap();
    let e = err(create(&w, &w.owner_ctx, input("Bir Kafe Daha", "0500 999 99 99")).await);
    assert_refused(&e, ErrorCode::Conflict, "daily_cap");
    assert_eq!(e.details["scope"], "workspace");
    assert_eq!(e.details["cap"], 500);
    assert!(e.details["resets_at"].is_string());
}

#[tokio::test]
async fn request_key_replays() {
    let w = world().await;
    let mut i = input("Örnek Kafe", PHONE);
    i.request_key = Some("k-1".into());
    let first = create(&w, &w.owner_ctx, i.clone()).await.unwrap();
    let again = create(&w, &w.owner_ctx, i.clone()).await.unwrap();
    assert_eq!(again, first);
    assert_eq!(w.entries("prospects.created").len(), 1);
    // The key stores the id only, never the record's values.
    let stored: Vec<serde_json::Value> = w
        .uow
        .snapshot()
        .inbox
        .request_keys
        .iter()
        .map(|k| k.response.clone())
        .collect();
    assert_eq!(stored, [json!({ "prospect_id": first.id })]);
    // A replay reads the record again: it answers the current revision.
    prospects::update(
        &w.deps,
        &w.owner_ctx,
        first.id,
        update_input(
            1,
            SetFields {
                notes: Some("updated".into()),
                ..SetFields::default()
            },
            vec![],
        ),
    )
    .await
    .unwrap();
    let replayed = create(&w, &w.owner_ctx, i).await.unwrap();
    assert_eq!(replayed.id, first.id);
    assert_eq!(replayed.revision, 2);
    assert_eq!(replayed.notes, "updated");
}

/// A key reused for another business never answers with the first one: the caller would go on to
/// score the wrong prospect.
#[tokio::test]
async fn a_request_key_is_refused_for_another_business() {
    let w = world().await;
    let mut i = input("Örnek Kafe", PHONE);
    i.request_key = Some("k-1".into());
    create(&w, &w.owner_ctx, i).await.unwrap();
    let mut other = input("Başka Kafe", "0500 999 99 99");
    other.request_key = Some("k-1".into());
    let e = err(create(&w, &w.owner_ctx, other.clone()).await);
    assert_eq!(e.code, ErrorCode::Conflict, "{e:?}");
    assert_eq!(w.entries("prospects.created").len(), 1);
    other.request_key = Some("k-2".into());
    create(&w, &w.owner_ctx, other).await.unwrap();
    assert_eq!(w.entries("prospects.created").len(), 2);
}

#[tokio::test]
async fn check_writes_nothing() {
    let w = world().await;
    let ok = prospects::check(
        &w.deps,
        &w.owner_ctx,
        CheckInput {
            phone: Some(PHONE.into()),
            business_name: Some("Örnek Kafe".into()),
            city: Some("İstanbul".into()),
            ..CheckInput::default()
        },
    )
    .await
    .unwrap();
    assert!(ok.ok);
    let first = create(&w, &w.owner_ctx, input("Örnek Kafe", PHONE))
        .await
        .unwrap();
    let before = w.uow.snapshot();
    let dup = prospects::check(
        &w.deps,
        &w.owner_ctx,
        CheckInput {
            phone: Some("+905000000000".into()),
            ..CheckInput::default()
        },
    )
    .await
    .unwrap();
    assert!(!dup.ok);
    assert_eq!(
        serde_json::to_value(&dup).unwrap(),
        json!({"ok": false, "reason": "duplicate", "prospect_id": first.id, "flags": []})
    );
    let soft = prospects::check(
        &w.deps,
        &w.owner_ctx,
        CheckInput {
            business_name: Some("ÖRNEK KAFE LTD".into()),
            city: Some("istanbul".into()),
            ..CheckInput::default()
        },
    )
    .await
    .unwrap();
    assert!(soft.ok, "a soft key never refuses");
    assert!(matches!(
        soft.flags.as_slice(),
        [Flag::PossibleDuplicate { candidates }] if candidates[0].prospect_id == first.id
    ));
    assert_eq!(
        w.uow.snapshot().ledger.len(),
        before.ledger.len(),
        "nothing written"
    );
    let e = err(prospects::check(&w.deps, &w.owner_ctx, CheckInput::default()).await);
    assert_eq!(e.code, ErrorCode::Validation);
}

fn update_input(revision: u32, set: SetFields, clear: Vec<FieldName>) -> UpdateInput {
    UpdateInput {
        expected_revision: revision,
        set,
        clear,
        distinct_from: vec![],
    }
}

#[tokio::test]
async fn update_changes_keys_and_rechecks_dedupe() {
    let w = world().await;
    let other = create(&w, &w.owner_ctx, input("Başka Kafe", "0500 000 00 09"))
        .await
        .unwrap();
    let p = create(&w, &w.owner_ctx, input("Örnek Kafe", PHONE))
        .await
        .unwrap();
    let steal = update_input(
        1,
        SetFields {
            phone: field("0500 000 00 09"),
            ..SetFields::default()
        },
        vec![],
    );
    let e = err(prospects::update(&w.deps, &w.owner_ctx, p.id, steal).await);
    assert_refused(&e, ErrorCode::Conflict, "duplicate");
    assert_eq!(e.details["prospect_id"], json!(other.id));
    let ok = update_input(
        1,
        SetFields {
            email: field(EMAIL),
            ..SetFields::default()
        },
        vec![FieldName::Phone],
    );
    let out = prospects::update(&w.deps, &w.owner_ctx, p.id, ok)
        .await
        .unwrap();
    assert_eq!(out.prospect.revision, 2);
    // The phone is free now.
    create(&w, &w.owner_ctx, input("Yeni Kafe", PHONE))
        .await
        .unwrap();
    let entry = w.entries("prospects.updated").pop().unwrap();
    assert_eq!(entry.payload["fields"], json!(["phone", "email"]));
}

#[tokio::test]
async fn update_clear_persists() {
    let w = world().await;
    let mut i = input("Örnek Kafe", PHONE);
    i.district = Some("Kadıköy".into());
    i.notes = "a corner cafe".into();
    let p = create(&w, &w.owner_ctx, i).await.unwrap();
    prospects::update(
        &w.deps,
        &w.owner_ctx,
        p.id,
        update_input(
            1,
            SetFields::default(),
            vec![FieldName::District, FieldName::Notes],
        ),
    )
    .await
    .unwrap();
    let back = prospects::get(&w.deps, &w.owner_ctx, p.id)
        .await
        .unwrap()
        .prospect;
    assert_eq!(back.district, None);
    assert_eq!(back.notes, "");
    assert_eq!(back.revision, 2);
}

#[tokio::test]
async fn stale_revision_is_a_conflict() {
    let w = world().await;
    let p = create(&w, &w.owner_ctx, input("Örnek Kafe", PHONE))
        .await
        .unwrap();
    let edit = |rev| {
        update_input(
            rev,
            SetFields {
                notes: Some("x".into()),
                ..SetFields::default()
            },
            vec![],
        )
    };
    prospects::update(&w.deps, &w.owner_ctx, p.id, edit(1))
        .await
        .unwrap();
    let e = err(prospects::update(&w.deps, &w.owner_ctx, p.id, edit(1)).await);
    assert_refused(&e, ErrorCode::Conflict, "stale_revision");
    assert_eq!(e.details["revision"], 2);
    let e = err(prospects::update(&w.deps, &w.owner_ctx, ProspectId::new_v7(), edit(1)).await);
    assert_eq!(e.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn list_filters_by_status_task_city_score_bucket() {
    let w = world().await;
    let task = task(&w, 50).await;
    let mut ids = Vec::new();
    for n in 0..4u8 {
        let mut i = input(&format!("Kafe {n}"), &format!("0500 000 00 0{n}"));
        if n < 2 {
            i.research_task_id = Some(task);
        }
        if n == 3 {
            i.city = Some("Ankara".into());
        }
        let ctx = at(&w.owner_ctx, FIXED_NOW + Duration::seconds(i64::from(n)));
        ids.push(create(&w, &ctx, i).await.unwrap().id);
    }
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.prospects()
        .record_score(&jt_app::ports::prospects::ScoreRow {
            id: uuid::Uuid::now_v7(),
            prospect_id: ids[1],
            score: 80,
            reasons: vec![],
            rubric_digest: "d".into(),
            strategy_version_id: None,
            recorder: Recorder::Human { user_id: w.owner },
            at: FIXED_NOW,
        })
        .await
        .unwrap();
    r.prospects()
        .set_status(ids[1], ProspectStatus::Qualified, None, FIXED_NOW, 1)
        .await
        .unwrap();
    r.commit().await.unwrap();
    let list = |i: ListInput| async {
        prospects::list(&w.deps, &w.owner_ctx, i)
            .await
            .unwrap()
            .items
            .iter()
            .map(|r| r.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        list(ListInput::default()).await,
        [ids[3], ids[2], ids[1], ids[0]]
    );
    assert_eq!(
        list(ListInput {
            status: Some("qualified".into()),
            ..ListInput::default()
        })
        .await,
        [ids[1]]
    );
    assert_eq!(
        list(ListInput {
            research_task_id: Some(task.to_string()),
            ..ListInput::default()
        })
        .await,
        [ids[1], ids[0]]
    );
    assert_eq!(
        list(ListInput {
            city: Some("Ankara".into()),
            ..ListInput::default()
        })
        .await,
        [ids[3]]
    );
    assert_eq!(
        list(ListInput {
            bucket: Some("75-100".into()),
            ..ListInput::default()
        })
        .await,
        [ids[1]]
    );
    assert_eq!(
        list(ListInput {
            q: Some(" KAFE 2 ".into()),
            ..ListInput::default()
        })
        .await,
        [ids[2]]
    );
    assert_eq!(
        list(ListInput {
            q: Some("  ".into()),
            ..ListInput::default()
        })
        .await
        .len(),
        4,
        "a blank search is no filter"
    );
    let page = prospects::list(
        &w.deps,
        &w.owner_ctx,
        ListInput {
            limit: Some(3),
            ..ListInput::default()
        },
    )
    .await
    .unwrap();
    let next = page.next.unwrap();
    assert_eq!(
        list(ListInput {
            before_at: Some(next.before_at),
            before_id: Some(next.before_id),
            ..ListInput::default()
        })
        .await,
        [ids[0]]
    );
    let rows = serde_json::to_value(&page.items).unwrap();
    assert!(
        rows[0].get("contact").is_none(),
        "a list row carries no contact values"
    );
    // Each row's purge time under the current policy.
    assert_eq!(
        page.items[2].purge_after,
        Some(FIXED_NOW + Duration::days(180)),
        "the qualified one counts from its last update"
    );
    let e = err(prospects::list(
        &w.deps,
        &w.owner_ctx,
        ListInput {
            limit: Some(0),
            ..ListInput::default()
        },
    )
    .await);
    assert_invalid(&e, "limit");
    // Several values at once, the unscored among them, best score first, page by page.
    let sorted = |offset| ListInput {
        bucket: Some("75-100| - ".into()),
        sort: Some(SortBy::Score),
        limit: Some(2),
        offset: Some(offset),
        ..ListInput::default()
    };
    let page = prospects::list(&w.deps, &w.owner_ctx, sorted(0))
        .await
        .unwrap();
    assert_eq!(page.items[0].id, ids[1]);
    assert_eq!((page.next, page.next_offset), (None, Some(2)));
    let last = prospects::list(&w.deps, &w.owner_ctx, sorted(2))
        .await
        .unwrap();
    assert_eq!(last.next_offset, None);
    for (field, input) in [
        (
            "status",
            ListInput {
                status: Some("new|nope".into()),
                ..ListInput::default()
            },
        ),
        (
            "research_task_id",
            ListInput {
                research_task_id: Some("x".into()),
                ..ListInput::default()
            },
        ),
        (
            "created_from",
            ListInput {
                created_from: Some("dün".into()),
                ..ListInput::default()
            },
        ),
        (
            "before_at",
            ListInput {
                before_at: Some("2026-12-25T00:00:00Z".into()),
                before_id: Some(ids[0].as_uuid()),
                ..sorted(0)
            },
        ),
    ] {
        assert_invalid(
            &err(prospects::list(&w.deps, &w.owner_ctx, input).await),
            field,
        );
    }
}

#[tokio::test]
async fn get_includes_evidence_and_scores() {
    let w = world().await;
    let first = create(&w, &w.owner_ctx, input("Örnek Kafe", "0500 000 00 01"))
        .await
        .unwrap();
    let mut branch = input("Örnek Kafe", "0500 000 00 02");
    branch.distinct_from = vec![first.id];
    let p = create(&w, &w.owner_ctx, branch).await.unwrap();
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.prospects()
        .record_score(&jt_app::ports::prospects::ScoreRow {
            id: uuid::Uuid::now_v7(),
            prospect_id: p.id,
            score: 40,
            reasons: vec![],
            rubric_digest: "d".into(),
            strategy_version_id: None,
            recorder: Recorder::Human { user_id: w.owner },
            at: FIXED_NOW,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    let out = prospects::get(&w.deps, &w.owner_ctx, p.id).await.unwrap();
    assert_eq!(
        out.prospect
            .contact
            .phone
            .as_ref()
            .unwrap()
            .evidence
            .sources
            .len(),
        1
    );
    assert_eq!(out.scores.len(), 1);
    assert_eq!(out.duplicate_candidates.len(), 1);
    assert_eq!(out.duplicate_candidates[0].prospect_id, first.id);
    assert_eq!(out.ledger.len(), 1);
    assert_eq!(out.ledger[0].entry.action.as_str(), "prospects.created");
    let e = err(prospects::get(&w.deps, &w.owner_ctx, ProspectId::new_v7()).await);
    assert_eq!(e.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn pool_requires_prospects_work() {
    let w = world().await;
    let rep = w.member("rep").await;
    let e = err(create(&w, &rep, input("Örnek Kafe", PHONE)).await);
    assert_forbidden(&e, "prospects.work");
    let e = err(prospects::list(&w.deps, &rep, ListInput::default()).await);
    assert_forbidden(&e, "prospects.work");
    let e = err(prospects::check(&w.deps, &rep, CheckInput::default()).await);
    assert_forbidden(&e, "prospects.work");
    let agent = w.agent(&["inbox.work"]).await;
    let e = err(create(&w, &agent, input("Örnek Kafe", PHONE)).await);
    assert_forbidden(&e, "prospects.work");
}

/// Every value the fixture holds, as it could appear in a ledger payload.
fn values() -> Vec<&'static str> {
    vec![
        "905000000000",
        "0500 000",
        "Örnek",
        "ornek",
        "bilgi@",
        "İstanbul",
        "istanbul",
        "corner",
    ]
}

#[tokio::test]
async fn ledger_payloads_hold_no_values() {
    use jt_app::usecases::prospects::{
        DecideInput, DecideKind, DncInput, EraseInput, RawKey, SettingsInput,
    };
    let w = world().await;
    let rubric = jt_strategy::Rubric {
        criteria: vec![jt_strategy::Criterion {
            key: "fit".into(),
            name: "Ad".into(),
            description: "serves coffee".into(),
            weight: 100,
        }],
        qualify_at: 50,
    };
    approve_prospecting(&w, rubric.clone()).await;
    let mut i = input("Örnek Kafe", PHONE);
    i.email = field(EMAIL);
    i.notes = "a corner cafe".into();
    let p = create(&w, &w.owner_ctx, i).await.unwrap();
    prospects::update(
        &w.deps,
        &w.owner_ctx,
        p.id,
        update_input(
            1,
            SetFields {
                website: field("https://ornek-kafe.example.invalid"),
                ..SetFields::default()
            },
            vec![FieldName::Notes],
        ),
    )
    .await
    .unwrap();
    // Score (qualifies it), then reject, reopen and mark do-not-contact.
    prospects::score(
        &w.deps,
        &w.owner_ctx,
        p.id,
        jt_prospects::ScoreInput {
            score: 80,
            reasons: vec![jt_prospects::ReasonInput {
                criterion: "fit".into(),
                points: 80,
                evidence: "Örnek Kafe serves coffee in İstanbul".into(),
                source: None,
            }],
            rubric_digest: prospects::rubric_digest(&rubric),
        },
    )
    .await
    .unwrap();
    let decide = |decision, reason, rev| DecideInput {
        decision,
        reason,
        note: Some("ornek: not a fit".into()),
        expected_revision: rev,
    };
    prospects::decide(
        &w.deps,
        &w.owner_ctx,
        p.id,
        decide(
            DecideKind::Reject,
            Some(jt_prospects::RejectReason::Other),
            3,
        ),
    )
    .await
    .unwrap();
    prospects::decide(
        &w.deps,
        &w.owner_ctx,
        p.id,
        decide(DecideKind::Reopen, None, 4),
    )
    .await
    .unwrap();
    prospects::do_not_contact(
        &w.deps,
        &w.owner_ctx,
        DncInput {
            confirm: true,
            prospect_id: Some(p.id),
            keys: vec![],
            reason: jt_prospects::DncReason::Other,
            note: Some("Örnek asked by phone".into()),
        },
    )
    .await
    .unwrap();
    // Raw keys, an erasure and the settings.
    prospects::do_not_contact(
        &w.deps,
        &w.owner_ctx,
        DncInput {
            confirm: true,
            prospect_id: None,
            keys: vec![RawKey {
                kind: jt_prospects::KeyKind::Email,
                value: "bilgi@ornek-kafe.example.invalid".into(),
            }],
            reason: jt_prospects::DncReason::Objected,
            note: None,
        },
    )
    .await
    .unwrap();
    let other = create(&w, &w.owner_ctx, input("Örnek Pastane", "0500 000 00 05"))
        .await
        .unwrap();
    prospects::erase(
        &w.deps,
        &w.owner_ctx,
        other.id,
        EraseInput { confirm: true },
    )
    .await
    .unwrap();
    prospects::settings_set(
        &w.deps,
        &w.owner_ctx,
        SettingsInput {
            timezone: Some("Europe/Istanbul".into()),
            rejected_memory_days: Some(10),
            ..SettingsInput::default()
        },
    )
    .await
    .unwrap();
    let entries = w.ledger("prospects.");
    for action in [
        "prospects.created",
        "prospects.updated",
        "prospects.scored",
        "prospects.qualified",
        "prospects.rejected",
        "prospects.reopened",
        "prospects.do_not_contact",
        "prospects.erased",
        "prospects.settings_set",
    ] {
        assert!(
            entries.iter().any(|e| e.action.as_str() == action),
            "{action} written"
        );
    }
    for e in entries {
        let text = e.payload.to_string();
        for v in values() {
            assert!(
                !text.contains(v),
                "{} carries {v}: {text}",
                e.action.as_str()
            );
        }
    }
}

/// The rubric the purpose tests score under: one criterion.
fn fit_rubric() -> jt_strategy::Rubric {
    jt_strategy::Rubric {
        criteria: vec![jt_strategy::Criterion {
            key: "fit".into(),
            name: "Ad".into(),
            description: "serves coffee".into(),
            weight: 100,
        }],
        qualify_at: 60,
    }
}

/// An open standing task for the ICP entry `kafeler` under the approved version.
async fn standing_task(w: &World) -> jt_prospects::ResearchTask {
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    let version = r.strategy().current_approved().await.unwrap().unwrap().id;
    let t = jt_testkit::prospects_contract::task(
        w.ws,
        w.owner,
        version,
        TaskKind::Standing {
            icp_key: "kafeler".into(),
        },
        FIXED_NOW,
    );
    assert!(r.research_tasks().insert(&t).await.unwrap());
    r.commit().await.unwrap();
    t
}

#[tokio::test]
async fn the_purpose_comes_from_the_task_or_names_an_icp_entry() {
    let w = world().await;
    approve_prospecting(&w, fit_rubric()).await;
    let t = standing_task(&w).await;
    // A prospect recorded for a standing task is sought for the task's entry.
    let mut i = input("Örnek Kafe", "0500 000 00 21");
    i.research_task_id = Some(t.id);
    let from_task = create(&w, &w.owner_ctx, i).await.unwrap();
    assert_eq!(from_task.icp_key.as_deref(), Some("kafeler"));
    assert!(from_task.field_names().contains(&FieldName::IcpKey));
    // Naming another entry for the task is refused.
    let mut i = input("Örnek Kafe 2", "0500 000 00 22");
    i.research_task_id = Some(t.id);
    i.icp_key = Some("kafeler_sahil".into());
    let e = err(create(&w, &w.owner_ctx, i).await);
    assert_invalid(&e, "icp_key");
    assert_eq!(reason(&e), "not_the_tasks_entry");
    // Outside a task, the purpose given must be an entry of the approved ICP.
    let mut i = input("Örnek Kafe 3", "0500 000 00 23");
    i.icp_key = Some("yok_boyle".into());
    let e = err(create(&w, &w.owner_ctx, i).await);
    assert_invalid(&e, "icp_key");
    assert_eq!(reason(&e), "unknown_icp_entry");
    let mut i = input("Örnek Kafe 3", "0500 000 00 23");
    i.icp_key = Some("kafeler".into());
    let given = create(&w, &w.owner_ctx, i).await.unwrap();
    assert_eq!(given.icp_key.as_deref(), Some("kafeler"));
    // None given, none recorded: the pool does not guess.
    let none = create(&w, &w.owner_ctx, input("Örnek Kafe 4", "0500 000 00 24"))
        .await
        .unwrap();
    assert_eq!(none.icp_key, None);
    // A person sets it to an entry and clears it; an unknown entry is refused.
    let set = |key: &str| SetFields {
        icp_key: Some(key.into()),
        ..SetFields::default()
    };
    let e = err(prospects::update(
        &w.deps,
        &w.owner_ctx,
        none.id,
        update_input(1, set("yok_boyle"), vec![]),
    )
    .await);
    assert_eq!(reason(&e), "unknown_icp_entry");
    let out = prospects::update(
        &w.deps,
        &w.owner_ctx,
        none.id,
        update_input(1, set("kafeler"), vec![]),
    )
    .await
    .unwrap();
    assert_eq!(out.prospect.icp_key.as_deref(), Some("kafeler"));
    let out = prospects::update(
        &w.deps,
        &w.owner_ctx,
        none.id,
        update_input(2, SetFields::default(), vec![FieldName::IcpKey]),
    )
    .await
    .unwrap();
    assert_eq!(out.prospect.icp_key, None);
    // The ledger names the field changed, never a value.
    let updated = w.entries("prospects.updated");
    assert_eq!(payload(&updated[0])["fields"], json!(["icp_key"]));
}

#[tokio::test]
async fn the_list_filters_by_purpose_counts_every_class_and_get_says_where_it_came_from() {
    let w = world().await;
    approve_prospecting(&w, fit_rubric()).await;
    let t = standing_task(&w).await;
    let mut i = input("Örnek Kafe", "0500 000 00 31");
    i.research_task_id = Some(t.id);
    let sought = create(&w, &w.owner_ctx, i).await.unwrap();
    let mut i = input("Örnek Kafe 2", "0500 000 00 32");
    i.city = Some("Ankara".into());
    let unsought = create(&w, &w.owner_ctx, i).await.unwrap();
    let page = prospects::list(
        &w.deps,
        &w.owner_ctx,
        ListInput {
            icp_key: Some("kafeler".into()),
            ..ListInput::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        page.items.iter().map(|r| r.id).collect::<Vec<_>>(),
        [sought.id]
    );
    assert_eq!(page.items[0].icp_key.as_deref(), Some("kafeler"));
    // Counts only when asked: the answer is as it was.
    assert_eq!(page.counts, None);
    assert!(serde_json::to_value(&page).unwrap().get("counts").is_none());
    // Each filter counted under the others: the city's own counts ignore the city chosen.
    let out = prospects::list(
        &w.deps,
        &w.owner_ctx,
        ListInput {
            city: Some("İstanbul".into()),
            counts: true,
            limit: Some(1),
            ..ListInput::default()
        },
    )
    .await
    .unwrap();
    let counts = out.counts.unwrap();
    let pairs = |rows: &[prospects::CountOut]| {
        rows.iter()
            .map(|c| (c.key.clone(), c.count))
            .collect::<Vec<_>>()
    };
    let s = |v: &str| Some(v.to_owned());
    assert_eq!(counts.total, 1);
    assert_eq!(pairs(&counts.city), [(s("Ankara"), 1), (s("İstanbul"), 1)]);
    assert_eq!(pairs(&counts.icp_key), [(s("kafeler"), 1)]);
    assert_eq!(pairs(&counts.status), [(s("new"), 1)]);
    assert_eq!(pairs(&counts.segment_key), [(s("kafeler"), 1)]);
    assert_eq!(pairs(&counts.bucket), [(None, 1)]);
    assert_eq!(
        pairs(&counts.research_task_id),
        [(Some(t.id.to_string()), 1)]
    );
    // Without a filter: largest first, the prospects without a value last.
    let all = prospects::list(
        &w.deps,
        &w.owner_ctx,
        ListInput {
            counts: true,
            ..ListInput::default()
        },
    )
    .await
    .unwrap()
    .counts
    .unwrap();
    assert_eq!(all.total, 2);
    assert_eq!(pairs(&all.icp_key), [(s("kafeler"), 1), (None, 1)]);
    // The candidate opens with the task it came from and the rubric its score was made under.
    prospects::score(
        &w.deps,
        &w.owner_ctx,
        sought.id,
        jt_prospects::ScoreInput {
            score: 40,
            reasons: vec![jt_prospects::ReasonInput {
                criterion: "fit".into(),
                points: 40,
                evidence: "Kahve var, menü kısa".into(),
                source: None,
            }],
            rubric_digest: prospects::rubric_digest(&fit_rubric()),
        },
    )
    .await
    .unwrap();
    let got = prospects::get(&w.deps, &w.owner_ctx, sought.id)
        .await
        .unwrap();
    assert_eq!(got.scored_under, Some(fit_rubric()));
    assert_eq!(got.scores[0].reasons[0].evidence, "Kahve var, menü kısa");
    let task = got.research_task.unwrap();
    assert_eq!(task.id, t.id);
    assert_eq!(task.kind.icp_key(), Some("kafeler"));
    // Of no task and never scored: neither.
    let got = prospects::get(&w.deps, &w.owner_ctx, unsought.id)
        .await
        .unwrap();
    assert_eq!(got.research_task, None);
    assert_eq!(got.scored_under, None);
}

/// Puts an approved version with prospecting on (one ICP entry) and `rubric` in force.
async fn approve_prospecting(w: &World, rubric: jt_strategy::Rubric) {
    let mut t = w.uow.tenant(w.ws).await.unwrap();
    t.strategy()
        .insert(jt_strategy::StrategyVersion {
            id: jt_strategy::StrategyVersionId::new_v7(),
            workspace_id: w.ws,
            number: 1,
            status: jt_strategy::VersionStatus::Approved,
            sections: jt_strategy::Sections {
                prospecting: jt_strategy::Prospecting {
                    icp: vec![icp_entry()],
                    rubric,
                },
                ..jt_strategy::Sections::default()
            },
            created_at: FIXED_NOW,
            created_by: Actor::Human { user_id: w.owner },
            submitted_at: Some(FIXED_NOW),
            approved_at: Some(FIXED_NOW),
            approved_by: Some(w.owner),
            archived_at: None,
        })
        .await
        .unwrap();
    t.commit().await.unwrap();
}

/// One ICP entry: cafes in İstanbul.
fn icp_entry() -> jt_strategy::IcpEntry {
    jt_strategy::IcpEntry {
        key: "kafeler".into(),
        name: "Ad".into(),
        segment_key: "kafeler".into(),
        sectors: vec!["kafe".into()],
        areas: vec![jt_strategy::Area {
            city: "İstanbul".into(),
            district: None,
        }],
        signals: vec![],
        exclusions: vec![],
        size_hint: String::new(),
        language: None,
        daily_cap: 20,
        backlog_target: 0,
    }
}
