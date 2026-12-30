//! The past-results module's reviews (`usecases::results::reviews`), their emails and links, and
//! what is told the same day (`watch`).
#[path = "support/studio.rs"]
mod support;

use std::collections::BTreeSet;
use std::sync::Arc;

use jt_app::ctx::Ctx;
use jt_app::error::{AppError, ErrorCode};
use jt_app::ports::UnitOfWork;
use jt_app::ports::connectors::{AccountMailbox, MailMessage, SendReceipt};
use jt_app::ports::posts::{AccountDay, AccountNumbers};
use jt_app::usecases::board;
use jt_app::usecases::flow;
use jt_app::usecases::jobs::Job;
use jt_app::usecases::modules;
use jt_app::usecases::results::reviews::{self, ReviewWriteInput};
use jt_app::usecases::results::share::{self, ReportLinkInput};
use jt_app::usecases::work::{self, WorkKind};
use jt_connector::{ConnectorError, MailTls, Provider};
use jt_ledger::Actor;
use jt_studio::*;
use jt_tenancy::{AgentConnectionId, Permission};
use jt_testkit::fakes::{ConnectorCall, FakeAppConfig, ScriptedConnector, ScriptedRegistry};
use serde_json::{Value, json};
use support::{World, seat_owner};
use time::macros::{date, datetime};
use time::{Date, Duration, OffsetDateTime};

/// Monday 2 November 2026, 10:00 in Istanbul: October is over.
const NOVEMBER: OffsetDateTime = datetime!(2026-11-02 07:00 UTC);

fn input<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}
fn reason(e: &AppError) -> &str {
    e.details["reason"].as_str().unwrap_or_default()
}

/// The Studio world with every module, its owner seated and the platform's mailbox.
async fn world() -> (World, Arc<ScriptedConnector>) {
    let mut w = support::world().await;
    let mail = Arc::new(ScriptedConnector::new(Provider::Mail));
    w.d.connectors = Arc::new(
        ScriptedRegistry::new()
            .with_connector(mail.clone())
            .with_connector(Arc::new(ScriptedConnector::new(Provider::X))),
    );
    w.d.apps = Arc::new(FakeAppConfig {
        account_mailbox: Some(AccountMailbox {
            smtp_host: "smtp.example.com".into(),
            smtp_port: 465,
            tls: MailTls::Implicit,
            username: "noreply@jeeta.example".into(),
            password: "app-password".into(),
            from_address: "noreply@jeeta.example".into(),
            from_name: "Jeeta".into(),
        }),
        ..FakeAppConfig::default()
    });
    jt_testkit::studio_contract::install_all_modules(&w.uow, w.f.ws).await;
    seat_owner(&w);
    (w, mail)
}

/// The mail server takes the next `n` emails.
fn takes(mail: &ScriptedConnector, n: usize) {
    for i in 0..n {
        mail.push_mail(Ok(SendReceipt {
            provider_id: format!("smtp-{i}"),
            cost_minor: None,
        }));
    }
}

fn sent(mail: &ScriptedConnector) -> Vec<MailMessage> {
    mail.calls()
        .into_iter()
        .filter_map(|c| match c {
            ConnectorCall::SendMail { message, .. } => Some(message),
            _ => None,
        })
        .collect()
}

fn owner(w: &World, now: OffsetDateTime) -> Ctx {
    Ctx {
        now,
        ..w.ctx.clone()
    }
}

fn agent(w: &World, now: OffsetDateTime) -> Ctx {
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
        ..owner(w, now)
    }
}

async fn measured(w: &World, id: PublicationId, reach: i64) {
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    let p = r.studio().get_publication(id).await.unwrap().unwrap();
    r.studio()
        .record_measurement(Measurement {
            id: MeasurementId::new_v7(),
            chain: p.chain.clone(),
            evidence_key: "post/24h".into(),
            publication_id: Some(id),
            binding_id: None,
            window: MeasurementWindow::Hours24,
            evidence_revision: 0,
            scheduled_at: None,
            account_timezone: None,
            minor_unit_exponent: None,
            measured_at: p.published_at + Duration::days(1),
            source: "x".into(),
            raw_metrics: [
                ("reach".into(), Some(reach)),
                ("engagements".into(), Some(5)),
            ]
            .into(),
            metric_scope: "post".into(),
            date: None,
            currency: None,
            status: MeasurementStatus::Complete,
            failure: None,
            rule_version: "v1".into(),
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
}

async fn account_day(w: &World, day: Date, followers: i64, reach: Option<i64>) {
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    r.studio_posts()
        .insert_account_day(AccountDay {
            workspace_id: w.f.ws,
            capability_id: w.f.slot.capability_id,
            day,
            numbers: AccountNumbers {
                followers: Some(followers),
                reach,
                ..AccountNumbers::default()
            },
            raw: Default::default(),
            read_at: day.midnight().assume_utc(),
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
}

/// The reviews in the work list of `ctx`, with their priority.
async fn offered(w: &World, ctx: &Ctx) -> Vec<(&'static str, u8)> {
    let pending = work::pending(&w.d, ctx).await.unwrap();
    pending
        .items
        .iter()
        .filter_map(|i| match &i.kind {
            WorkKind::ReviewDue(d) => Some((d.review, i.priority)),
            _ => None,
        })
        .collect()
}

fn month(words: Value) -> ReviewWriteInput {
    input(json!({ "review": "month", "words": words }))
}

/// What a month with one post and no goal needs.
fn october(source: &str) -> Value {
    json!({
        "summary": "Ekimde bir paylaşım çıktı. 40 kişiye ulaştı.",
        "best": [{ "text": "Tek paylaşım", "source": source, "because": "Ürün yakından görünüyor" }],
        "audience": "Kitle henüz küçük.",
        "decisions": [{ "text": "Haftada üç paylaşım", "because": "Tek paylaşım az" }],
        "plan": "Kasımda on iki paylaşım.",
        "questions": [{ "text": "Kasımda indirim var mı?" }],
    })
}

#[tokio::test]
async fn a_months_report_is_written_mailed_opened_by_its_link_and_answered() {
    let (w, mail) = world().await;
    let post = w.publish_evidence().await;
    measured(&w, post, 40).await;
    account_day(&w, date!(2026 - 09 - 30), 60, None).await;
    account_day(&w, date!(2026 - 10 - 31), 72, Some(12)).await;
    let me = agent(&w, NOVEMBER);

    // Offered to an agent, at most two at a time, the report first.
    let first = offered(&w, &me).await;
    assert_eq!((first.len(), first[0], first[1].1), (2, ("month", 2), 3));

    let form = reviews::review_open(&w.d, &me, input(json!({ "review": "month" })))
        .await
        .unwrap();
    assert_eq!(
        (form.due.from, form.due.to),
        (date!(2026 - 10 - 01), date!(2026 - 10 - 31))
    );
    let now = &form.facts["now"];
    assert_eq!(
        (
            &now["posts"],
            &now["reach"],
            &now["followers"],
            &now["gained"]
        ),
        (&json!(1), &json!(40), &json!(72), &json!(12))
    );
    assert_eq!(form.facts["before"]["reach"], Value::Null);
    let source = format!("post:{}", post.0);
    assert_eq!(form.facts["best"][0]["source"], source.as_str());

    // A post that is none of the month's is refused, and so is a section left out.
    let e = reviews::review_write(&w.d, &me, month(october("post:other")))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "unknown_source");
    let mut words = october(&source);
    words.as_object_mut().unwrap().remove("plan");
    let e = reviews::review_write(&w.d, &me, month(words))
        .await
        .unwrap_err();
    assert_eq!(e.details["field"], "words.plan");
    let written = reviews::review_write(&w.d, &me, month(october(&source)))
        .await
        .unwrap();
    let e = reviews::review_write(&w.d, &me, month(october(&source)))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "not_due");
    // One was just written: the next check waits among the other work, for three hours.
    assert_eq!(offered(&w, &me).await[0].1, 3);
    let later = agent(&w, NOVEMBER + Duration::hours(3));
    assert_eq!(offered(&w, &later).await[0].1, 2);

    // The competitors' report waits for a competitor to look at.
    let due = |w: &World| {
        let (d, me) = (w.d.clone(), me.clone());
        async move {
            reviews::reviews(&d, &me)
                .await
                .unwrap()
                .due
                .iter()
                .any(|d| d.review == "rivals")
        }
    };
    assert!(!due(&w).await);
    board::put(
        &w.d,
        &owner(&w, NOVEMBER),
        input(json!({ "kind": "rival", "title": "Minik Heykel",
            "data": { "accounts": ["https://example.com/a"], "why": "Aynı ürünü satıyor" } })),
    )
    .await
    .unwrap();
    assert!(due(&w).await);

    // The checks take turns by the hour, and only those the key can look at are offered.
    let mut blind = me.clone();
    blind.permissions.remove(&Permission::InboxWork);
    let (mut all, mut seen) = (BTreeSet::new(), BTreeSet::new());
    for h in 0..14 {
        let now = NOVEMBER + Duration::hours(h);
        all.insert(offered(&w, &Ctx { now, ..me.clone() }).await[0].0);
        for (key, _) in offered(
            &w,
            &Ctx {
                now,
                ..blind.clone()
            },
        )
        .await
        {
            seen.insert(key);
        }
    }
    assert!(all.len() > 3 && all.remove("questions"), "{all:?}");
    assert_eq!(all, seen);

    // Mailed once; a server that is busy is tried again.
    mail.push_mail(Err(ConnectorError::transient("busy")));
    takes(&mail, 2);
    assert_eq!(Job::ResultsWatch.run(&w.d, NOVEMBER).await.failed, 0);
    Job::ResultsWatch
        .run(&w.d, NOVEMBER + Duration::minutes(30))
        .await;
    Job::ResultsWatch
        .run(&w.d, NOVEMBER + Duration::hours(1))
        .await;
    let reports: Vec<_> = sent(&mail)
        .into_iter()
        .filter(|m| m.subject.contains("monthly report"))
        .collect();
    assert_eq!(reports.len(), 2, "refused once, sent once");
    assert!(reports[1].text.contains("Reach: 40"));

    // Its link opens it without an account, until it is closed.
    let person = owner(&w, NOVEMBER + Duration::hours(2));
    let link = async |v: Value| {
        share::report_link(&w.d, &person, written.line.id, input::<ReportLinkInput>(v)).await
    };
    let path = link(json!({ "open": true })).await.unwrap().path.unwrap();
    assert!(reports[1].text.contains(&path), "the address in the email");
    let token = path.strip_prefix(share::PAGE_PATH).unwrap().to_owned();
    let page = share::report_page(&w.d, &token).await.unwrap();
    assert_eq!(page.words["plan"], "Kasımda on iki paylaşım.");
    let mut wrong = token.clone();
    wrong.replace_range(95.., if token.ends_with('0') { "1" } else { "0" });
    for bad in [wrong.as_str(), "x", &token[..95]] {
        let e = share::report_page(&w.d, bad).await.unwrap_err();
        assert_eq!(e.code, ErrorCode::NotFound);
    }
    link(json!({ "open": true, "renew": true })).await.unwrap();
    assert!(share::report_page(&w.d, &token).await.is_err(), "replaced");
    let path = link(json!({ "open": false })).await.unwrap().path;
    assert_eq!(path, None);
    let e = share::report_link(&w.d, &me, written.line.id, Default::default())
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);

    // The owner's answer reaches the agents as a dated note.
    let answer = || input(json!({ "text": "Kasımda indirim yok.", "satisfaction": 4 }));
    let e = reviews::review_answer(&w.d, &me, written.line.id, answer())
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Forbidden);
    let answered = reviews::review_answer(&w.d, &person, written.line.id, answer())
        .await
        .unwrap();
    assert_eq!(answered.answer.unwrap().satisfaction, Some(4));
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    let notes = r.knowledge().notes(None, 10).await.unwrap();
    assert!(
        notes.iter().any(|n| n.text
            == "Monthly report (1 October - 31 October 2026), answered on 02.11.2026.\n\
                Satisfaction: 4/5\nKasımda indirim yok."),
        "{notes:?}"
    );
}

#[tokio::test]
async fn numbers_that_stop_and_jump_are_told_once_the_same_day() {
    let (w, mail) = world().await;
    takes(&mail, 2);
    // Published on 22 October 2026 and never measured; its account read each day since the 10th.
    w.publish_evidence().await;
    for n in 0..14 {
        account_day(&w, date!(2026 - 10 - 10) + Duration::days(n), 60, Some(50)).await;
    }
    account_day(&w, date!(2026 - 10 - 24), 75, Some(400)).await;
    account_day(&w, date!(2026 - 10 - 25), 75, None).await;
    // 25 October, 12:00 in Istanbul.
    let at = datetime!(2026-10-25 09:00 UTC);
    Job::ResultsWatch.run(&w.d, at).await;
    Job::ResultsWatch.run(&w.d, at + Duration::hours(1)).await;
    let kinds = async |at| -> Vec<String> {
        let mut found: Vec<_> = reviews::reviews(&w.d, &owner(&w, at))
            .await
            .unwrap()
            .notices
            .into_iter()
            .map(|n| n.kind)
            // The first days of a new business have their own test (`setup.rs`).
            .filter(|k| k != "setup_late")
            .collect();
        found.sort();
        found
    };
    assert_eq!(kinds(at).await, ["measure_late", "reach_jump"]);
    let mails = sent(&mail);
    assert_eq!(mails.len(), 1, "one email for what one look found");
    assert!(mails[0].subject.ends_with("3 things to know"));
    assert!(mails[0].text.contains("reached 400 people on 24 October"));

    // The numbers came: that one is over; the jump stands for a week.
    let post = w.uow.snapshot().studio.publications[0].id;
    measured(&w, post, 40).await;
    let later = at + Duration::hours(3);
    Job::ResultsWatch.run(&w.d, later).await;
    assert_eq!(kinds(later).await, ["reach_jump"]);
    // Two days without a reading: told, and in the next day's email.
    let days = at + Duration::days(2);
    Job::ResultsWatch.run(&w.d, days).await;
    assert_eq!(kinds(days).await, ["account_unread", "reach_jump"]);
    assert_eq!(sent(&mail).len(), 2);
    // Nothing at night.
    account_day(&w, date!(2026 - 10 - 28), 75, None).await;
    let night = datetime!(2026-10-31 22:00 UTC);
    Job::ResultsWatch.run(&w.d, night).await;
    assert_eq!(sent(&mail).len(), 2);
}

/// Another module that measures Jeeta's own post by the platform's id does not make two of it.
#[tokio::test]
async fn our_own_post_measured_elsewhere_too_is_one_post() {
    let (w, _) = world().await;
    w.publish_evidence().await;
    let post = w.uow.snapshot().studio.publications[0].clone();
    measured(&w, post.id, 40).await;
    let me = owner(&w, datetime!(2026-10-24 09:00 UTC));
    let own = json!({"blueprint": {"id": "tracker", "name": "Tracker", "description": "",
        "version": "1", "requirements": [], "workflow": ["Measure"], "builtin": false,
        "consumes": [], "produces": ["result"]}});
    modules::install(&w.d, &me, "tracker", input(own))
        .await
        .unwrap();
    for (key, id) in [("1", post.external_id.as_str()), ("2", "elsewhere")] {
        let record = json!({"module_id": "tracker", "kind": "result", "title": "A post",
            "request_key": key, "data": {"post_id": id, "metrics": {"reach": 60}}});
        flow::emit(&w.d, &me, input(record)).await.unwrap();
    }
    let later = owner(&w, datetime!(2026-11-02 09:00 UTC));
    let open = input(json!({ "review": "month" }));
    let out = reviews::review_open(&w.d, &later, open).await.unwrap();
    let facts = serde_json::to_value(&out).unwrap()["facts"].clone();
    assert_eq!(facts["now"]["posts"], 2, "{facts}");
    assert_eq!(facts["now"]["reach"], 100);
}
