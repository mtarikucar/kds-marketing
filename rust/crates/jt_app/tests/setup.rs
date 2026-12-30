//! How a new business is started and kept in order (`usecases::setup`): the first thirty days, the
//! welcome form, who answers for what, requests about personal data and the handover package.
#[path = "support/studio.rs"]
mod support;

use jt_app::ctx::Ctx;
use jt_app::error::{AppError, ErrorCode};
use jt_app::ports::UnitOfWork;
use jt_app::ports::setup::RequestKind;
use jt_app::usecases::inbox::people;
use jt_app::usecases::jobs::Job;
use jt_app::usecases::results::reviews;
use jt_app::usecases::setup::{
    self, ForgetInput, RequestCloseInput, RequestOpenInput, SetupOut, SetupSaveInput,
    handover::{handover, handover_file},
    intake::{self, IntakeSendInput},
};
use jt_ledger::Actor;
use jt_tenancy::{AgentConnectionId, MembershipStatus};
use jt_testkit::fakes::FIXED_NOW;
use serde_json::{Value, json};
use support::{World, seat_owner};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

fn input<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}
fn reason(e: &AppError) -> &str {
    e.details["reason"].as_str().unwrap_or_default()
}

async fn world() -> World {
    let mut w = support::world().await;
    w.d.files = std::sync::Arc::new(jt_testkit::fakes::files::MemoryFiles::default());
    jt_testkit::studio_contract::install_all_modules(&w.uow, w.f.ws).await;
    seat_owner(&w);
    w
}

fn agent(w: &World) -> Ctx {
    let Actor::Human { user_id } = w.ctx.actor else {
        panic!("the owner in person")
    };
    let connection_id = AgentConnectionId::new_v7();
    Ctx {
        actor: Actor::Agent {
            user_id,
            connection_id,
        },
        agent_connection_id: Some(connection_id),
        ..w.ctx.clone()
    }
}

fn at(w: &World, now: OffsetDateTime) -> Ctx {
    Ctx {
        now,
        ..w.ctx.clone()
    }
}

async fn save(w: &World, v: Value) -> Result<SetupOut, AppError> {
    setup::save(&w.d, &w.ctx, input::<SetupSaveInput>(v)).await
}

fn step<'a>(s: &'a SetupOut, key: &str) -> &'a setup::StepOut {
    s.steps.iter().find(|x| x.key == key).unwrap()
}

async fn notes(w: &World) -> Vec<String> {
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    let notes = r.knowledge().notes(None, 20).await.unwrap();
    notes.into_iter().map(|n| n.text).collect()
}

#[tokio::test]
async fn the_first_thirty_days_are_proven_by_the_records() {
    let w = world().await;
    let s = save(&w, json!({ "start": true })).await.unwrap();
    let day = s.started_on.unwrap();
    assert_eq!(step(&s, "intake").due, Some(day + Duration::days(1)));
    assert_eq!(step(&s, "first_post").due, Some(day + Duration::days(13)));
    assert_eq!(step(&s, "review").due, Some(day + Duration::days(29)));
    assert!(!step(&s, "call").done && !step(&s, "call").late);

    // The talk is kept word for word and reaches the agents as a note, once.
    let call =
        json!({ "call": { "at": "2026-01-01T10:00:00Z", "notes": "Düğün sezonu mayısta." } });
    let s = save(&w, call.clone()).await.unwrap();
    assert!(step(&s, "call").done);
    save(&w, call).await.unwrap();
    let said = notes(&w).await;
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("Düğün sezonu mayısta."));

    // One name for every job nobody answers for.
    let Actor::Human { user_id } = w.ctx.actor else {
        unreachable!()
    };
    assert!(!step(&s, "owners").done);
    let owner = json!({ "module_owner": { "module": "*", "owner": user_id } });
    let s = save(&w, owner).await.unwrap();
    assert!(step(&s, "owners").done);
    assert!(s.modules.iter().all(|m| m.owner == Some(user_id)));
    let nobody = json!({ "module_owner": { "module": "*", "owner": Uuid::nil() } });
    assert_eq!(
        save(&w, nobody).await.unwrap_err().details["field"],
        "owner"
    );

    // Four days on, what is open is late, and the people who run the business hear of it once.
    let later = FIXED_NOW + Duration::days(4);
    let s = setup::get(&w.d, &at(&w, later)).await.unwrap();
    assert!(step(&s, "intake").late && !step(&s, "first_post").late);
    Job::ResultsWatch.run(&w.d, later).await;
    let found = reviews::reviews(&w.d, &at(&w, later)).await.unwrap();
    let late = found
        .notices
        .iter()
        .find(|n| n.kind == "setup_late")
        .unwrap();
    assert!(
        late.data["steps"]
            .as_array()
            .unwrap()
            .contains(&json!("intake"))
    );

    // Only a person decides, and only one who runs the business.
    let e = setup::save(&w.d, &agent(&w), input(json!({ "start": true })))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "human_required");
    assert!(setup::get(&w.d, &agent(&w)).await.unwrap().link.is_none());
}

#[tokio::test]
async fn the_welcome_form_is_filled_in_without_an_account_until_it_is_closed() {
    let w = world().await;
    let link = async |open: bool, renew: bool| {
        save(&w, json!({ "link": { "open": open, "renew": renew } }))
            .await
            .unwrap()
            .link
    };
    let token = |path: Option<String>| {
        path.unwrap()
            .strip_prefix(intake::PAGE_PATH)
            .unwrap()
            .to_owned()
    };
    let send = async |token: &str, answers: Value| {
        let i: IntakeSendInput = input(json!({ "name": "Ayşe", "answers": answers }));
        intake::intake_send(&w.d, token, i, FIXED_NOW).await
    };
    let first = token(link(true, false).await);
    let page = intake::intake_page(&w.d, &first, FIXED_NOW).await.unwrap();
    assert!(!page.sent && page.questions.contains(&"products"));

    for (answers, field) in [
        (json!({}), "answers"),
        (json!({ "business": "  " }), "answers"),
        (json!({ "salary": "çok" }), "answers"),
        (json!({ "business": "x".repeat(1501) }), "business"),
    ] {
        let e = send(&first, answers).await.unwrap_err();
        assert_eq!(e.details["field"], field);
    }
    send(
        &first,
        json!({ "business": "Seramik atölyesi", "never": "Rakip adı" }),
    )
    .await
    .unwrap();
    // Sent again: what is new is added, what was told stays, and nothing is noted twice.
    send(&first, json!({ "business": "Seramik atölyesi" }))
        .await
        .unwrap();
    let s = setup::get(&w.d, &w.ctx).await.unwrap();
    assert!(step(&s, "intake").done);
    assert_eq!(s.intake.unwrap().answers["never"], "Rakip adı");
    let told = notes(&w).await;
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("What must never be said or shown") && told[0].contains("Rakip adı"));

    // Renewed, closed and mistyped links answer alike, and so does one of a person who left.
    let second = token(link(true, true).await);
    let mut wrong = second.clone();
    wrong.replace_range(63.., if second.ends_with('0') { "1" } else { "0" });
    for bad in [first.as_str(), wrong.as_str(), "x"] {
        let e = intake::intake_page(&w.d, bad, FIXED_NOW).await.unwrap_err();
        assert_eq!(e.code, ErrorCode::NotFound);
    }
    intake::intake_page(&w.d, &second, FIXED_NOW).await.unwrap();
    let mine = |status| {
        w.uow.edit(|s| {
            for m in s
                .memberships
                .iter_mut()
                .filter(|m| m.workspace_id == w.f.ws)
            {
                m.status = status;
            }
        });
    };
    mine(MembershipStatus::Removed);
    assert!(intake::intake_page(&w.d, &second, FIXED_NOW).await.is_err());
    mine(MembershipStatus::Active);
    assert_eq!(link(false, false).await, None);
    assert!(intake::intake_page(&w.d, &second, FIXED_NOW).await.is_err());
}

#[tokio::test]
async fn a_request_about_personal_data_has_a_day_and_a_person_answers_it() {
    let w = world().await;
    let person = async |name: &str| {
        people::create(
            &w.d,
            &w.ctx,
            input(json!({ "display_name": name, "source": "form", "identities": [{ "channel": "email", "value": format!("{name}@example.com") }] })),
        )
        .await
        .unwrap()
        .person
        .id
    };
    let ada = person("Ada").await;
    let open = async |ctx: &Ctx, v: Value| {
        setup::request_open(&w.d, ctx, input::<RequestOpenInput>(v)).await
    };
    let ask = json!({ "kind": "delete", "person_id": ada, "note": "Instagram'dan yazdı" });
    let me = agent(&w);
    let q = open(&me, ask.clone()).await.unwrap();
    assert_eq!(
        (q.kind, q.due),
        (RequestKind::Delete, FIXED_NOW + Duration::days(30))
    );
    assert_eq!(open(&me, ask).await.unwrap().id, q.id, "the same request");
    let e = open(&me, json!({ "kind": "sell", "note": "x" }))
        .await
        .unwrap_err();
    assert_eq!(e.details["field"], "kind");

    // Its day comes near: told, whatever else went out that day.
    let near = FIXED_NOW + Duration::days(25);
    Job::ResultsWatch.run(&w.d, near).await;
    let notices = reviews::reviews(&w.d, &at(&w, near)).await.unwrap().notices;
    assert!(notices.iter().any(|n| n.kind == "data_request_due"));

    let close = async |ctx: &Ctx, erase: bool| {
        setup::request_close(&w.d, ctx, q.id, RequestCloseInput { erase }).await
    };
    assert_eq!(
        close(&me, true).await.unwrap_err().code,
        ErrorCode::Forbidden
    );
    assert_eq!(
        reason(&close(&w.ctx, false).await.unwrap_err()),
        "not_erased"
    );
    let s = close(&w.ctx, true).await.unwrap();
    assert!(s.requests[0].closed_at.is_some());
    assert_eq!(s.requests[0].note, "", "who asked is not kept");
    assert!(w.uow.snapshot().inbox.people[0].erased_at.is_some());

    // People nobody wrote with for longer than they are kept: shown, erased only when asked.
    let bora = person("Bora").await;
    let long = FIXED_NOW + Duration::days(200);
    let forget = async |confirm: bool| {
        setup::forget_idle(&w.d, &at(&w, long), ForgetInput { confirm }).await
    };
    assert_eq!(forget(true).await.unwrap_err().code, ErrorCode::Conflict);
    let e = save(&w, json!({ "keep_months": 1 })).await.unwrap_err();
    assert_eq!(e.details["field"], "keep_months");
    let s = save(&w, json!({ "keep_months": 6 })).await.unwrap();
    assert_eq!(s.past_keep, 0);
    let s = setup::get(&w.d, &at(&w, long)).await.unwrap();
    assert_eq!(s.past_keep, 1);
    assert!(forget(false).await.is_err());
    assert_eq!(forget(true).await.unwrap().past_keep, 0);
    let people = w.uow.snapshot().inbox.people;
    let gone = people.iter().find(|p| p.id == bora).unwrap();
    assert!(gone.erased_at.is_some());
}

#[tokio::test]
async fn the_package_holds_the_posts_the_words_and_the_files() {
    let w = world().await;
    w.publish_evidence().await;
    let (material, _) = w.stored().await;
    save(
        &w,
        json!({ "link": { "open": true }, "call": { "at": "2026-01-01T10:00:00Z", "notes": "" } }),
    )
    .await
    .unwrap();
    let what = handover(&w.d, &w.ctx).await.unwrap();
    assert_eq!((what.posts, what.parts.len()), (1, 1));
    assert!(what.files >= 1 && what.bytes > 0);
    assert!(handover(&w.d, &agent(&w)).await.is_err());
    assert!(handover_file(&w.d, &w.ctx, 0).await.is_err());
    assert!(handover_file(&w.d, &w.ctx, 2).await.is_err());

    let mut f = handover_file(&w.d, &w.ctx, 1).await.unwrap();
    assert!(f.filename.ends_with(".zip"), "{}", f.filename);
    let mut zip = Vec::new();
    while let Some(chunk) = f.bytes.next_chunk().await.unwrap() {
        zip.extend_from_slice(&chunk);
    }
    // For opening by hand: `target/tmp/handover.zip`.
    std::fs::write(
        std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("handover.zip"),
        &zip,
    )
    .unwrap();
    let end = zip.len() - 22;
    assert_eq!(&zip[end..end + 4], b"PK\x05\x06");
    let entries = usize::from(u16::from_le_bytes([zip[end + 10], zip[end + 11]]));
    let has = |name: &str| zip.windows(name.len()).any(|x| x == name.as_bytes());
    assert!(entries > what.files);
    assert!(has("posts.csv") && has("files/"));
    assert!(material.erased_at.is_none());
}
