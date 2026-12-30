//! What the ideas are planned from (`usecases::board`): who writes and who agrees, what is asked
//! for while it is missing, what came of a campaign, and the reviews that stand on it.
#[path = "support/studio.rs"]
mod support;

use jt_app::ctx::Ctx;
use jt_app::error::AppError;
use jt_app::ports::UnitOfWork;
use jt_app::ports::board::{BoardRecord, BoardState};
use jt_app::usecases::board::BoardJob;
use jt_app::usecases::results::reviews;
use jt_app::usecases::work::{self, WorkKind};
use jt_app::usecases::{board, ideas, sales};
use jt_ledger::Actor;
use jt_tenancy::AgentConnectionId;
use serde_json::{Value, json};
use support::{World, seat_owner};

fn input<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}
fn reason(e: &AppError) -> &str {
    e.details["reason"].as_str().unwrap_or_default()
}

async fn world() -> (World, Ctx) {
    let w = support::world().await;
    jt_testkit::studio_contract::install_all_modules(&w.uow, w.f.ws).await;
    seat_owner(&w);
    let Actor::Human { user_id } = w.ctx.actor else {
        panic!("the owner in person")
    };
    let connection_id = AgentConnectionId::new_v7();
    let agent = Ctx {
        actor: Actor::Agent {
            user_id,
            connection_id,
        },
        agent_connection_id: Some(connection_id),
        ..w.ctx.clone()
    };
    (w, agent)
}

async fn put(w: &World, ctx: &Ctx, v: Value) -> Result<BoardRecord, AppError> {
    board::put(&w.d, ctx, input(v)).await
}

async fn decide(w: &World, ctx: &Ctx, v: Value) -> Result<BoardRecord, AppError> {
    board::decide(&w.d, ctx, input(v)).await
}

fn day(w: &World, days: i64) -> String {
    (jt_studio::istanbul_day(w.ctx.now) + time::Duration::days(days)).to_string()
}

#[tokio::test]
async fn an_agent_proposes_a_competitor_and_a_person_agrees_or_turns_it_down() {
    let (w, agent) = world().await;
    let rival = |title: &str| {
        json!({"kind": "rival", "title": title,
            "data": {"accounts": ["https://example.com/a"], "why": "Aynı ürünü satıyor"}})
    };
    let first = put(&w, &agent, rival("Minik Heykel")).await.unwrap();
    assert_eq!(first.state, BoardState::Waiting);
    let e = put(&w, &agent, rival("minik  heykel")).await.unwrap_err();
    assert_eq!(reason(&e), "already_there");
    assert_eq!(e.details["record_id"], json!(first.id));
    let e = decide(&w, &agent, json!({"id": first.id, "state": "active"}))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "person_decides");
    let agreed = decide(&w, &w.ctx, json!({"id": first.id, "state": "active"}))
        .await
        .unwrap();
    assert_eq!(agreed.state, BoardState::Active);
    // What a person agreed to, an agent neither changes nor closes.
    let e = put(&w, &agent, json!({"id": first.id, "data": {"why": "x"}}))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "person_wrote");
    let e = decide(
        &w,
        &agent,
        json!({"id": first.id, "state": "closed", "reason": "x"}),
    )
    .await
    .unwrap_err();
    assert_eq!(reason(&e), "person_wrote");
    // One turned down is not offered again, and its writer reads why.
    let second = put(&w, &agent, rival("Başka Atölye")).await.unwrap();
    decide(
        &w,
        &w.ctx,
        json!({"id": second.id, "state": "closed", "reason": "Rakibimiz değil"}),
    )
    .await
    .unwrap();
    let e = put(&w, &agent, rival("Başka Atölye")).await.unwrap_err();
    assert_eq!(e.details["why"], "Rakibimiz değil");
    let seen = board::board(&w.d, &agent, input(json!({"kind": "rival"})))
        .await
        .unwrap();
    assert_eq!(seen.records.len(), 1);
    assert!(seen.form.iter().any(|f| f.key == "accounts" && f.required));
}

#[tokio::test]
async fn an_offer_waits_for_a_person_and_its_orders_are_counted() {
    let (w, agent) = world().await;
    let c = put(
        &w,
        &agent,
        json!({"kind": "campaign", "title": "Valentine's Day", "data": {
            "type": "sale_day", "goal": "20 sipariş", "message": "14 Şubat'a yetişir",
            "from": day(&w, 5), "to": day(&w, 12), "measure": "sipariş",
            "discount": 10, "code": "KALP10"}}),
    )
    .await
    .unwrap();
    assert_eq!(c.state, BoardState::Waiting);
    // The owner sees it among their work; the agent does not.
    let offers = |p: &work::PendingOut| {
        p.items
            .iter()
            .filter(|i| matches!(i.kind, WorkKind::IdeasOffer { .. }))
            .count()
    };
    assert_eq!(offers(&work::pending(&w.d, &w.ctx).await.unwrap()), 1);
    assert_eq!(offers(&work::pending(&w.d, &agent).await.unwrap()), 0);
    decide(&w, &w.ctx, json!({"id": c.id, "state": "active"}))
        .await
        .unwrap();
    assert_eq!(offers(&work::pending(&w.d, &w.ctx).await.unwrap()), 0);

    // Its days are near and no idea is planned for them.
    let ideas_of = |title: &str| {
        json!({"title": title, "angle": "x", "basis": "Müşteriler soruyor",
            "hook": "Hediyen hazır mı?", "hook_options": ["Son hafta"],
            "campaign_id": c.id, "day": day(&w, 6)})
    };
    let needs = board::board(&w.d, &agent, input(json!({})))
        .await
        .unwrap()
        .needs;
    assert_eq!(needs.campaigns[0].missing, ["during"]);
    let written = ideas::propose(&w.d, &agent, input(ideas_of("Son sipariş günü")))
        .await
        .unwrap();
    // The openings that were weighed are the idea's own page's, not every list's.
    assert_eq!(written.idea.hook_options, ["Son hafta"]);
    let listed = ideas::list(&w.d, &agent, input(json!({}))).await.unwrap();
    let row = listed
        .ideas
        .iter()
        .find(|i| i.idea.id == written.idea.id)
        .unwrap();
    assert!(row.idea.hook_options.is_empty());
    let whole = ideas::get(&w.d, &agent, written.idea.id.0).await.unwrap();
    assert_eq!(whole.idea.hook_options, ["Son hafta"]);
    let seen = board::board(&w.d, &agent, input(json!({"kind": "campaign"})))
        .await
        .unwrap();
    assert!(seen.needs.campaigns.is_empty());
    let p = seen.records[0].progress.clone().unwrap();
    assert_eq!((p.ideas, p.orders), (1, 0));

    // An order with the code, however it is typed.
    sales::stages_set(
        &w.d,
        &w.ctx,
        input(
            json!({"stages": [{"key": "making", "label": "Yapımda"}, {"key": "handed", "label": "Teslim"}]}),
        ),
    )
    .await
    .unwrap();
    for (key, code) in [("a", "kalp10"), ("b", "BASKA")] {
        sales::order_open(
            &w.d,
            &w.ctx,
            input(
                json!({"customer": {"name": "Deneme", "email": format!("{key}@example.com")},
                "product": "Figür", "amount_minor": 300_000, "request_key": key, "code": code}),
            ),
        )
        .await
        .unwrap();
    }
    let p = board::board(&w.d, &agent, input(json!({"kind": "campaign"})))
        .await
        .unwrap()
        .records[0]
        .progress
        .clone()
        .unwrap();
    assert_eq!(p.orders, 1);
    assert_eq!(p.sold["TRY"], 300_000);

    // The offer stays as the person agreed to it; what it brought is the agent's to write.
    let e = put(
        &w,
        &agent,
        json!({"id": c.id, "data": {"discount": 30, "result": "1 sipariş"}}),
    )
    .await
    .unwrap_err();
    assert_eq!(reason(&e), "person_wrote");
    let done = put(
        &w,
        &agent,
        json!({"id": c.id, "data": {"result": "1 sipariş"}}),
    )
    .await
    .unwrap();
    assert_eq!(done.state, BoardState::Active);
    let e = put(&w, &agent, json!({"id": c.id, "data": {"discount": 30}}))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "person_wrote");
}

#[tokio::test]
async fn an_agents_idea_says_what_it_rests_on_and_weighs_two_openings() {
    let (w, agent) = world().await;
    let mut idea = json!({"title": "Tezgâhtan", "format": "reel", "hook": "Bu kilden ne çıkar?"});
    let e = ideas::propose(&w.d, &agent, input(idea.clone()))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "basis_missing");
    idea["basis"] = json!("Yapım videoları iki kat izlendi");
    idea["hook_options"] = json!(["bu kilden ne çıkar"]);
    let e = ideas::propose(&w.d, &agent, input(idea.clone()))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "hook_options_missing");
    idea["hook_options"] = json!(["Üç saat, on saniye"]);
    let written = ideas::propose(&w.d, &agent, input(idea.clone()))
        .await
        .unwrap();
    assert_eq!(written.idea.hook_options, ["Üç saat, on saniye"]);
    // A person writes what they like, and a campaign that is not there is not named.
    ideas::propose(&w.d, &w.ctx, input(json!({"title": "Aklıma geldi"})))
        .await
        .unwrap();
    idea["title"] = json!("Başka");
    idea["campaign_id"] = json!(uuid::Uuid::now_v7());
    let e = ideas::propose(&w.d, &agent, input(idea)).await.unwrap_err();
    assert_eq!(e.details["field"], "campaign_id");
}

#[tokio::test]
async fn what_is_missing_is_offered_until_it_is_written() {
    let (w, agent) = world().await;
    let needs = || async {
        board::board(&w.d, &agent, input(json!({})))
            .await
            .unwrap()
            .needs
    };
    // An agent gets it in small pieces, a few at a time, each with its own short instruction.
    let offered = || async {
        let mut items = work::pending(&w.d, &agent).await.unwrap().items;
        items.retain(|i| matches!(i.kind, WorkKind::IdeasBoard(_)));
        items
    };
    let pieces = offered().await;
    assert_eq!(pieces.len(), 2);
    for p in &pieces {
        assert!(p.hint.len() < 1_100, "{}: {}", p.hint.len(), p.hint);
    }
    let first = needs().await;
    assert!(first.writing && first.campaign);
    assert_eq!((first.rivals, first.series), (5, 2));
    let account = first.profiles[0];
    put(
        &w,
        &agent,
        json!({"kind": "writing", "data": {"avoid": ["ucuz"]}}),
    )
    .await
    .unwrap();
    let e = put(
        &w,
        &agent,
        json!({"kind": "profile", "data": {
        "capability_id": account, "parts": {"bio": {"want": "x".repeat(151)}}}}),
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["field"], "data.parts.bio.want");
    let profile = put(
        &w,
        &agent,
        json!({"kind": "profile", "data": {
        "capability_id": account,
        "parts": {"name": {"now": "Atölye", "want": "Atölye | kişiye özel figür"}}}}),
    )
    .await
    .unwrap();
    assert!(!profile.title.is_empty(), "named as its account");
    let left = needs().await;
    assert!(!left.writing);
    assert!(!left.profiles.contains(&account));
    let trend = put(
        &w,
        &agent,
        json!({"kind": "trend", "title": "Hızlı yapım",
        "data": {"what": "On saniyede yapım", "where": "https://example.com/v"}}),
    )
    .await
    .unwrap();
    let left = needs().await;
    assert_eq!(left.trends[0].record_id, trend.id);
    // What has a day comes first.
    let pieces = offered().await;
    assert!(
        matches!(&pieces[0].kind, WorkKind::IdeasBoard(BoardJob::Trend(t)) if t.record_id == trend.id)
    );
    assert_eq!(pieces.len(), 3);
    put(
        &w,
        &agent,
        json!({"id": trend.id,
        "data": {"decision": "skip", "because": "Bize uymuyor"}}),
    )
    .await
    .unwrap();
    let left = needs().await;
    assert!(left.trends.is_empty());

    // Every agent reads the writing rules with the knowledge base.
    let kb = jt_app::usecases::knowledge::read::knowledge_get(&w.d, &agent)
        .await
        .unwrap();
    assert_eq!(kb.writing.unwrap().rules["avoid"], json!(["ucuz"]));
}

#[tokio::test]
async fn the_review_of_competitors_has_a_row_for_each() {
    let (w, agent) = world().await;
    w.publish_evidence().await;
    let later = Ctx {
        now: w.ctx.now + time::Duration::days(2),
        ..agent.clone()
    };
    let rival = put(
        &w,
        &agent,
        json!({"kind": "rival", "title": "Minik Heykel",
        "data": {"accounts": ["https://example.com/a"], "why": "Aynı ürün"}}),
    )
    .await
    .unwrap();
    let open = reviews::review_open(&w.d, &later, input(json!({"review": "rivals"})))
        .await
        .unwrap();
    assert_eq!(open.facts["rival"][0]["title"], "Minik Heykel");
    let write = |rows: Value| {
        reviews::review_write(
            &w.d,
            &later,
            input(json!({"review": "rivals", "words": {"rivals": rows}})),
        )
    };
    let e = write(json!([])).await.unwrap_err();
    assert_eq!(reason(&e), "rival_missing");
    let row = |id: uuid::Uuid| {
        json!([{"text": "Reels'e geçmiş", "record_id": id, "rhythm": "4 Reels",
            "best": "https://example.com/p", "ads": "reklam yok"}])
    };
    let e = write(row(uuid::Uuid::now_v7())).await.unwrap_err();
    assert_eq!(reason(&e), "unknown_record");
    write(row(rival.id)).await.unwrap();
}

#[tokio::test]
async fn a_text_keeps_the_writing_rules() {
    let (w, agent) = world().await;
    put(
        &w,
        &agent,
        json!({"kind": "writing", "data": {"avoid": ["ucuz"], "emoji_most": 1}}),
    )
    .await
    .unwrap();
    put(
        &w,
        &agent,
        json!({"kind": "search_word", "title": "kişiye özel figür",
        "data": {"seen": "Arama önerisi"}}),
    )
    .await
    .unwrap();
    let mut r = w.uow.tenant(w.f.ws).await.unwrap();
    let kinds = ["instagram", "tiktok"];
    for (texts, refused) in [
        (vec!["Kişiye özel figürün hazır 🎁"], None),
        (
            vec!["Kişiye özel figürün hazır 🎁🎉"],
            Some("too_many_emoji"),
        ),
        (vec!["Yeni ürünümüz hazır"], Some("search_word_missing")),
        (
            vec!["Kişiye özel figür. DM'den yaz, linke tıkla."],
            Some("several_calls"),
        ),
        (
            vec!["Kişiye özel figür burada", "Kişiye özel figür burada!"],
            Some("same_text"),
        ),
    ] {
        let copy: Vec<_> = texts
            .iter()
            .zip(kinds)
            .map(|(text, kind)| board::Copy {
                format: jt_studio::PostFormat::Reel,
                channel: Some(kind),
                text,
            })
            .collect();
        let got = board::copy_ok(r.as_mut(), &copy).await;
        assert_eq!(got.as_ref().err().map(reason), refused, "{texts:?}");
    }
    let e = jt_app::usecases::content::delivery::claims_backed(
        r.as_mut(),
        w.ctx.now,
        "",
        &[("Kişiye özel figür, hem de ucuz", &[])],
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["matched"], "ucuz");
}

fn missing(e: AppError) -> String {
    e.details["field"].as_str().unwrap_or_default().to_owned()
}

/// What comes next in record `id`, by whom.
async fn next(w: &World, ctx: &Ctx, id: uuid::Uuid) -> Option<(&'static str, &'static str)> {
    let seen = board::board(&w.d, ctx, input(json!({}))).await.unwrap();
    let rec = seen.records.into_iter().find(|r| r.record.id == id)?;
    rec.step.map(|s| (s.step, s.by))
}

#[tokio::test]
async fn a_collaboration_goes_from_candidate_to_result_and_only_people_speak_to_them() {
    let (w, agent) = world().await;
    let mut ada = json!({"kind": "partner", "title": "Ada", "data": {
        "type": "creator", "account": "https://example.com/ada",
        "why": "Takipçileri hediye arıyor", "followers": 12_000}});
    // Nobody is proposed without a look at whether the followers are real.
    assert_eq!(
        missing(put(&w, &agent, ada.clone()).await.unwrap_err()),
        "data.real"
    );
    ada["data"]["real"] = json!("real");
    ada["data"]["real_why"] = json!("Paylaşım başına 400 beğeni, yorumlar konuyla ilgili");
    ada["data"]["offer"] = json!("Merhaba Ada, dünkü kitaplık videonu izledik.");
    ada["data"]["gives"] = json!("Bir figür");
    let p = put(&w, &agent, ada).await.unwrap();
    assert_eq!(p.state, BoardState::Waiting);
    assert_eq!(next(&w, &agent, p.id).await, None, "waits for a yes");
    decide(&w, &w.ctx, json!({"id": p.id, "state": "active"}))
        .await
        .unwrap();
    assert_eq!(next(&w, &agent, p.id).await, Some(("send_offer", "person")));
    // The offer a person agreed to stays as it is; how it goes on is anybody's to write.
    let change = |data: Value| json!({"id": p.id, "data": data});
    let e = put(&w, &agent, change(json!({"offer": "Başka"})))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "person_wrote");
    let on = put(&w, &agent, change(json!({"stage": "agreed"})))
        .await
        .unwrap();
    assert_eq!(on.state, BoardState::Active);
    assert_eq!(next(&w, &agent, p.id).await, Some(("terms", "agent")));

    // The agreement: all fourteen things, and a new yes.
    let terms =
        |n: usize| -> Vec<String> { (1..=n).map(|i| format!("Madde {i}: kararlaştı")).collect() };
    let few = change(json!({"terms": terms(13), "post_on": day(&w, 6)}));
    assert_eq!(
        missing(put(&w, &agent, few).await.unwrap_err()),
        "data.terms"
    );
    let full = change(json!({"terms": terms(14), "post_on": day(&w, 6)}));
    let asked = put(&w, &agent, full).await.unwrap();
    assert_eq!(asked.state, BoardState::Waiting);
    decide(&w, &w.ctx, json!({"id": p.id, "state": "active"}))
        .await
        .unwrap();
    assert_eq!(next(&w, &agent, p.id).await, Some(("sign", "person")));
    let e = put(&w, &agent, change(json!({"signed_on": day(&w, 0)})))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "person_wrote");
    put(&w, &w.ctx, change(json!({"signed_on": day(&w, 0)})))
        .await
        .unwrap();
    for (step, by, done) in [
        ("brief", "agent", json!({"brief": "İki mesaj"})),
        ("send_product", "person", json!({"sent_on": day(&w, 0)})),
        (
            "ask_draft",
            "person",
            json!({"draft": "https://example.com/taslak"}),
        ),
        ("feedback", "agent", json!({"feedback": "Güzel"})),
    ] {
        assert_eq!(next(&w, &agent, p.id).await, Some((step, by)));
        put(&w, &agent, change(done)).await.unwrap();
    }
    assert_eq!(next(&w, &agent, p.id).await, None, "waits for its day");
    put(
        &w,
        &agent,
        change(json!({"post_on": day(&w, -8), "post": "https://example.com/p"})),
    )
    .await
    .unwrap();
    assert_eq!(next(&w, &agent, p.id).await, Some(("label", "agent")));
    put(&w, &agent, change(json!({"label": "missing"})))
        .await
        .unwrap();
    assert_eq!(next(&w, &agent, p.id).await, Some(("fix_label", "person")));
    put(&w, &agent, change(json!({"label": "shown"})))
        .await
        .unwrap();
    assert_eq!(next(&w, &agent, p.id).await, Some(("result", "agent")));
    let needs = board::board(&w.d, &agent, input(json!({})))
        .await
        .unwrap()
        .needs;
    assert_eq!(
        (needs.steps.len(), needs.creators, needs.brand),
        (1, 9, true)
    );
}

#[tokio::test]
async fn a_prize_draw_has_its_rules_and_no_post_tells_of_it_without_its_permit() {
    let (w, agent) = world().await;
    let mut draw = json!({"kind": "campaign", "title": "Yılbaşı çekilişi", "data": {
        "type": "contest", "goal": "300 katılım", "message": "Bir figür kazan",
        "from": day(&w, -3), "to": day(&w, -1), "measure": "katılım",
        "prize": "Kişiye özel figür", "rules": ["Hesabı takip et"],
        "permit": "needed", "draw_on": day(&w, 0)}});
    assert_eq!(
        missing(put(&w, &agent, draw.clone()).await.unwrap_err()),
        "data.rules"
    );
    draw["data"]["rules"] = json!(["Hesabı takip et", "18 yaşından küçükler katılamaz"]);
    let c = put(&w, &agent, draw).await.unwrap();
    assert_eq!(c.state, BoardState::Waiting, "a prize is a promise");
    decide(&w, &w.ctx, json!({"id": c.id, "state": "active"}))
        .await
        .unwrap();
    assert_eq!(next(&w, &agent, c.id).await, Some(("permit", "person")));
    let given = json!({"id": c.id, "data": {"permit": "given"}});
    assert_eq!(
        missing(put(&w, &w.ctx, given).await.unwrap_err()),
        "data.permit_why"
    );
    put(
        &w,
        &w.ctx,
        json!({"id": c.id, "data": {"permit": "given", "permit_why": "Sayı 12"}}),
    )
    .await
    .unwrap();
    assert_eq!(next(&w, &agent, c.id).await, Some(("draw", "person")));
    put(
        &w,
        &agent,
        json!({"id": c.id, "data": {"announced": "Hikâyede, bugün"}}),
    )
    .await
    .unwrap();
    assert_eq!(next(&w, &agent, c.id).await, None);
}

#[tokio::test]
async fn a_channel_is_chosen_by_a_person_fed_ahead_and_closed_when_it_brings_nothing() {
    let (w, agent) = world().await;
    let mut tube = json!({"kind": "channel", "title": "YouTube", "data": {
        "channel": "youtube", "use": "yes", "why": "Reels buraya da konur"}});
    assert_eq!(
        missing(put(&w, &agent, tube.clone()).await.unwrap_err()),
        "data.per_month"
    );
    tube["data"]["per_month"] = json!(4);
    let c = put(&w, &agent, tube).await.unwrap();
    let needs = || async {
        board::board(&w.d, &agent, input(json!({})))
            .await
            .unwrap()
            .needs
    };
    assert!(needs().await.channel_posts.is_empty(), "waits for a yes");
    decide(&w, &w.ctx, json!({"id": c.id, "state": "active"}))
        .await
        .unwrap();
    let due = needs().await.channel_posts;
    assert_eq!((due[0].missing, due[0].by_hand), (2, true));
    for (title, days) in [("Bir", 0), ("İki", 5)] {
        put(
            &w,
            &agent,
            json!({"kind": "hand_post", "title": title, "data": {
                "channel": "youtube", "day": day(&w, days), "text": "On saniyede bir kedi"}}),
        )
        .await
        .unwrap();
    }
    assert!(needs().await.channel_posts.is_empty());
    // Today's waits for a person; the other one's day has not come.
    let seen = board::board(&w.d, &agent, input(json!({"kind": "hand_post"})))
        .await
        .unwrap();
    let steps: Vec<_> = seen.records.iter().filter_map(|r| r.step.clone()).collect();
    assert_eq!(steps.len(), 1);
    assert_eq!((steps[0].step, steps[0].by), ("hand_post", "person"));
    let sent = serde_json::to_value(&steps[0]).unwrap();
    assert_eq!(sent["until"], day(&w, 0), "a day, as every other one");
    // An agent advises, a person closes.
    let e = put(&w, &agent, json!({"id": c.id, "data": {"use": "no"}}))
        .await
        .unwrap_err();
    assert_eq!(reason(&e), "person_wrote");
    let advice = json!({"id": c.id, "data": {"advice": "close", "advice_why": "40 izlenme",
        "looked_on": day(&w, 0)}});
    put(&w, &agent, advice).await.unwrap();
    assert_eq!(
        next(&w, &agent, c.id).await,
        Some(("close_channel", "person"))
    );
    put(&w, &w.ctx, json!({"id": c.id, "data": {"use": "no"}}))
        .await
        .unwrap();
    assert_eq!(next(&w, &agent, c.id).await, None);
    let long = json!({"kind": "hand_post", "title": "Dizi", "data": {
        "channel": "x", "day": day(&w, 1), "text": "a".repeat(281)}});
    assert_eq!(
        missing(put(&w, &agent, long).await.unwrap_err()),
        "data.text"
    );
}
