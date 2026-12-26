use jt_studio::*;
use jt_tenancy::{UserId, WorkspaceId};
use time::macros::datetime;
use uuid::Uuid;

fn idea(title: &str) -> Idea {
    Idea {
        id: IdeaId(Uuid::now_v7()),
        workspace_id: WorkspaceId(Uuid::nil()),
        title: title.into(),
        angle: String::new(),
        hypothesis_id: None,
        audience: None,
        format: None,
        channel: None,
        goal_metric: None,
        sources: vec![],
        hook: None,
        day: None,
        shoot: None,
        purpose: None,
        theme: None,
        campaign_id: None,
        series_id: None,
        hook_options: Vec::new(),
        basis: None,
        material_ids: vec![],
        status: IdeaStatus::New,
        reason: None,
        area_id: None,
        created_by: IdeaAuthor::Person {
            user_id: UserId(Uuid::nil()),
        },
        revision: 1,
        created_at: datetime!(2026-12-19 10:00 UTC),
        updated_at: datetime!(2026-12-19 10:00 UTC),
    }
}

#[test]
fn the_same_title_on_the_same_topic_is_one_idea_for_thirty_days() {
    let a = idea("İstanbul'da Kurumsal Hediye!");
    let mut b = idea("istanbul da kurumsal   hediye");
    assert!(b.repeats(&a));
    b.created_at += time::Duration::days(31);
    assert!(!b.repeats(&a));
    let mut rejected = a.clone();
    rejected.id = IdeaId(Uuid::now_v7());
    rejected.status = IdeaStatus::Rejected;
    rejected.reason = Some("eski".into());
    let c = idea("İstanbul'da kurumsal hediye");
    assert!(!c.repeats(&rejected), "a turned-down idea may come back");
    assert_eq!(fold("Çiğ ŞÖVALYE ığüö"), "cig sovalye iguo");
}

#[test]
fn an_idea_moves_only_along_its_life_and_says_why_it_stops() {
    let now = datetime!(2026-12-20 10:00 UTC);
    let mut i = idea("Önce-sonra");
    assert_eq!(
        i.decide(IdeaStatus::Parked, None, now),
        Err(IdeaRefusal::ReasonRequired)
    );
    let mut i2 = idea("Önce-sonra");
    i2.decide(IdeaStatus::Accepted, None, now).unwrap();
    i2.started(Uuid::nil(), now).unwrap();
    assert_eq!(i2.status, IdeaStatus::InProduction);
    assert_eq!(
        i2.decide(IdeaStatus::Rejected, Some("x".into()), now),
        Err(IdeaRefusal::NotAllowed)
    );
    assert_eq!(i2.started(Uuid::nil(), now), Err(IdeaRefusal::NotAllowed));
    assert_eq!(i.status, IdeaStatus::New, "a refused move changes nothing");
    i.decide(IdeaStatus::Parked, Some("sonra".into()), now)
        .unwrap();
    i.decide(IdeaStatus::New, None, now).unwrap();
    assert_eq!(i.reason, None);
    assert_eq!(idea("").validate(), Err(IdeaRefusal::TitleRequired));
}

#[test]
fn a_hook_keeps_its_score_until_its_words_change() {
    let now = datetime!(2026-12-20 10:00 UTC);
    let mut i = idea("Kurumsal hediye");
    assert_eq!(
        i.set_hook(None, None, None, now),
        Err(IdeaRefusal::HookRequired)
    );
    let score = HookScore {
        total: 72,
        criteria: [("merak".to_owned(), 80)].into(),
        note: None,
        by: i.created_by.clone(),
        at: now,
    };
    i.set_hook(
        Some(" Patronunuza ne alacaksınız? ".into()),
        Some("Soru".into()),
        Some(score.clone()),
        now,
    )
    .unwrap();
    let h = i.hook.clone().unwrap();
    assert_eq!(h.text, "Patronunuza ne alacaksınız?");
    assert_eq!(h.pattern.as_deref(), Some("soru"));
    assert_eq!(i.hook_score(), Some(72));
    // The same words: pattern and score stay.
    i.set_hook(None, None, None, now).unwrap();
    assert_eq!(i.hook_score(), Some(72));
    // Other words: the score judged the old ones.
    i.set_hook(Some("Bu hediyeyi kimse unutmaz".into()), None, None, now)
        .unwrap();
    assert_eq!(i.hook_score(), None);
    assert_eq!(i.hook.as_ref().unwrap().pattern, None);
    let over = HookScore {
        total: 101,
        ..score
    };
    assert_eq!(
        i.set_hook(None, None, Some(over), now),
        Err(IdeaRefusal::ScoreOutOfRange)
    );
}

#[test]
fn an_idea_names_its_account_by_the_first_words_of_its_kind() {
    let mut a = idea("Boyama");
    assert!(a.is_for("instagram"));
    a.channel = Some("Facebook".into());
    assert!(a.is_for("facebook_page"));
    assert!(!a.is_for("instagram"));
    assert!(!a.is_for("facebookish"));
}
