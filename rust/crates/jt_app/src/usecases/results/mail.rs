//! What the module mails to the people who run the workspace: a report once it is written, and at
//! most one email a day about what the look of the day found ([`super::watch`]). Both go out
//! through the platform's own mailbox, like the weekly account of the posts, and stop with it
//! (`PostingPolicy::weekly_report`).
//!
//! What is mailed is marked before it goes out and unmarked only when nothing can have gone out,
//! so nothing is sent twice.
use std::fmt::Write as _;

use jt_studio::turkish_day;
use jt_tenancy::WorkspaceId;
use serde_json::Value;
use time::{Date, Duration, OffsetDateTime};

use super::facts::{Facts, Sums};
use super::{reviews, share};
use crate::error::AppError;
use crate::ports::results::{NoticeRow, ReviewRow};
use crate::usecases::Deps;
use crate::usecases::ads::report::AdSums;
use crate::usecases::inbox::notices::recipients;
use crate::usecases::studio::{posts as post_rules, weekly_report::mail_all};

/// The local hours an email may go out in.
const FROM_HOUR: i64 = 8;
const TO_HOUR: i64 = 21;
/// How long after it was written a report may still go out.
const LATE_FOR: Duration = Duration::hours(36);
/// The least time between two emails about notices: one a day, at about the same hour or earlier.
const NOTICES_EVERY: Duration = Duration::hours(20);
/// The notices that do not wait for it.
const URGENT: &[&str] = &["account_reconnect", "data_request_due"];

/// `from` to `to` as a person reads it: "1 Aralık - 31 Aralık 2026".
pub(crate) fn span(from: Date, to: Date) -> String {
    if from.year() == to.year() {
        format!("{} - {} {}", turkish_day(from), turkish_day(to), to.year())
    } else {
        format!(
            "{} {} - {} {}",
            turkish_day(from),
            from.year(),
            turkish_day(to),
            to.year()
        )
    }
}

/// Mails what waits for it. Answers how many emails' worth went out.
pub(crate) async fn run(d: &Deps, ws: WorkspaceId, now: OffsetDateTime) -> Result<u64, AppError> {
    let mut r = d.uow.tenant(ws).await?;
    let settings = r.studio_posts().posting_settings().await?;
    let tz = post_rules::zone_or_default(&settings.tz);
    let start = post_rules::day_start(tz, post_rules::local_day(tz, now));
    if !settings.policy.weekly_report
        || d.apps.account_mailbox().is_none()
        || now < start + Duration::hours(FROM_HOUR)
        || now >= start + Duration::hours(TO_HOUR)
    {
        return Ok(0);
    }
    let to = recipients(r.as_mut()).await?;
    if to.is_empty() {
        return Ok(0);
    }
    let business = r.workspace().get().await?.name;
    let reports: Vec<ReviewRow> = r
        .results()
        .reviews(20)
        .await?
        .into_iter()
        .filter(|x| {
            x.mailed_at.is_none()
                && now - x.written_at < LATE_FOR
                && reviews::kind(&x.kind).is_some_and(|k| k.report)
        })
        .collect();
    let notices = r.results().notices(now - super::watch::STANDS).await?;
    drop(r);
    let base = d
        .apps
        .public_base_url()
        .map(|u| u.as_str().trim_end_matches('/').to_owned());

    let mut sent = 0;
    for mut row in reports {
        row.mailed_at = Some(now);
        // The report opens without signing in, for as long as someone leaves its link open.
        row.link.get_or_insert_with(|| d.ids.uuid());
        save(d, ws, &row).await?;
        let page = match &base {
            Some(base) => Some(format!("{base}{}", share::path(d, ws, &row)?)),
            None => None,
        };
        let (subject, text) = report_words(&row, &business, page.as_deref(), base.as_deref());
        let about = format!("review.{}", row.id);
        if mail_all(d, ws, to.clone(), (&subject, &text), &about).await {
            sent += 1;
        } else {
            row.mailed_at = None;
            save(d, ws, &row).await?;
        }
    }

    let last = notices.iter().filter_map(|n| n.mailed_at).max();
    let new: Vec<NoticeRow> = notices
        .into_iter()
        .filter(|n| n.mailed_at.is_none() && n.cleared_at.is_none() && n.data["told"] != true)
        .collect();
    // A connection that stopped and a legal deadline are told the same day, whatever went out.
    let urgent = new.iter().any(|n| URGENT.contains(&n.kind.as_str()));
    if new.is_empty() || (!urgent && last.is_some_and(|at| now - at < NOTICES_EVERY)) {
        return Ok(sent);
    }
    let mark = async |at: Option<OffsetDateTime>| -> Result<(), AppError> {
        let mut r = d.uow.tenant(ws).await?;
        for n in &new {
            r.results()
                .save_notice(&NoticeRow {
                    mailed_at: at,
                    ..n.clone()
                })
                .await?;
        }
        r.commit().await
    };
    mark(Some(now)).await?;
    let (subject, text) = notice_words(&new, &business, base.as_deref());
    let about = format!("notices.{}", now.unix_timestamp());
    if mail_all(d, ws, to, (&subject, &text), &about).await {
        sent += 1;
    } else {
        mark(None).await?;
    }
    Ok(sent)
}

async fn save(d: &Deps, ws: WorkspaceId, row: &ReviewRow) -> Result<(), AppError> {
    let mut r = d.uow.tenant(ws).await?;
    r.results().save_review(row).await?;
    r.commit().await
}

/// 1250 as "1.250".
fn count(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// Minor units as "1.250 TRY".
fn money(minor: i64, currency: Option<&str>) -> String {
    format!("{} {}", count(minor / 100), currency.unwrap_or("TRY"))
}

/// The period's numbers beside those before it, one line each; only what was counted.
/// The week's advertising as the email's lines.
fn ad_sums(now: &AdSums, before: &AdSums, currency: &str) -> String {
    let mut t = String::new();
    let mut line = |name: &str, of: fn(&AdSums, &str) -> Option<String>| {
        if let Some(is) = of(now, currency) {
            let was = of(before, currency).unwrap_or_else(|| "yok".to_owned());
            let _ = writeln!(t, "{name}: {is} (önceki dönem: {was})");
        }
    };
    line("Harcama", |s, c| Some(money(s.spent_minor, Some(c))));
    line("Vergiyle", |s, c| s.paid_minor.map(|n| money(n, Some(c))));
    line("Gösterim", |s, _| s.impressions.map(count));
    line("Tıklama", |s, _| s.clicks.map(count));
    line("Sonuç", |s, _| s.results.map(count));
    line("Sonuç başına", |s, c| {
        s.cost_per_result_minor.map(|n| money(n, Some(c)))
    });
    t
}

fn sums(now: &Sums, before: &Sums) -> String {
    let mut t = String::new();
    let mut line = |name: &str, is: Option<String>, was: Option<String>| {
        if let Some(is) = is {
            let was = was.unwrap_or_else(|| "bilinmiyor".to_owned());
            let _ = writeln!(t, "{name}: {is} (önceki dönem: {was})");
        }
    };
    line(
        "Paylaşım",
        Some(now.posts.to_string()),
        Some(before.posts.to_string()),
    );
    if now.stories + before.stories > 0 {
        line(
            "Hikâye",
            Some(now.stories.to_string()),
            Some(before.stories.to_string()),
        );
    }
    line("Erişim", now.reach.map(count), before.reach.map(count));
    line(
        "Etkileşim",
        now.engagements.map(count),
        before.engagements.map(count),
    );
    line(
        "Takipçi",
        now.followers.map(count),
        before.followers.map(count),
    );
    line(
        "Profil ziyareti",
        now.profile_visits.map(count),
        before.profile_visits.map(count),
    );
    line(
        "Bağlantıya tıklama",
        now.link_clicks.map(count),
        before.link_clicks.map(count),
    );
    if !now.site.is_empty() || !before.site.is_empty() {
        let of = |s: &Sums| {
            let visits = s.site.values().map(|c| c.visits).sum();
            let carts = s.site.values().map(|c| c.carts).sum();
            format!("{} ziyaret, {} sepet", count(visits), count(carts))
        };
        line("Site", Some(of(now)), Some(of(before)));
    }
    if now.sales + before.sales > 0 {
        let of = |s: &Sums| {
            format!(
                "{}, {}",
                s.sales,
                money(s.revenue_minor, s.currency.as_deref())
            )
        };
        line("Satış", Some(of(now)), Some(of(before)));
    }
    if now.spent_minor + before.spent_minor > 0 {
        let of = |s: &Sums| money(s.spent_minor, s.currency.as_deref());
        line("Reklam harcaması", Some(of(now)), Some(of(before)));
    }
    t
}

/// A report's email: its summary, its numbers and the sections a busy person needs; the whole is
/// one tap away.
fn report_words(
    row: &ReviewRow,
    business: &str,
    page: Option<&str>,
    base: Option<&str>,
) -> (String, String) {
    let kind = reviews::kind(&row.kind);
    let name = kind.map_or("Rapor", |k| k.tr);
    let subject = format!(
        "{business}: {}, {}",
        name.to_lowercase(),
        span(row.from, row.to)
    );
    let mut t = String::new();
    if let Some(summary) = row.words["summary"].as_str() {
        let _ = writeln!(t, "{summary}");
    }
    if row.kind == reviews::ADS_WEEK {
        let of =
            |k: &str| serde_json::from_value::<AdSums>(row.facts[k].clone()).unwrap_or_default();
        let currency = row.facts["currency"].as_str().unwrap_or("TRY");
        let _ = write!(
            t,
            "\nSAYILAR\n{}",
            ad_sums(&of("now"), &of("before"), currency)
        );
    } else if let Ok(facts) = serde_json::from_value::<Facts>(row.facts.clone()) {
        let _ = write!(t, "\nSAYILAR\n{}", sums(&facts.now, &facts.before));
    }
    let heading = |key: &str| {
        kind.and_then(|k| k.sections.iter().find(|s| s.key == key))
            .map(|s| s.tr.replace('i', "İ").to_uppercase())
    };
    for (key, beside) in [
        ("goals", "now"),
        ("decisions", "because"),
        ("questions", ""),
    ] {
        let rows = row.words[key].as_array().map_or(&[][..], Vec::as_slice);
        let (Some(title), false) = (heading(key), rows.is_empty()) else {
            continue;
        };
        let _ = writeln!(t, "\n{title}");
        for (i, x) in rows.iter().enumerate() {
            let _ = write!(t, "{}. {}", i + 1, x["text"].as_str().unwrap_or_default());
            if let Some(more) = x[beside].as_str() {
                let _ = write!(t, ": {more}");
            }
            t.push('\n');
        }
    }
    if let Some(page) = page {
        let _ = write!(t, "\nRaporun tamamı: {page}\n");
    }
    if let Some(base) = base {
        let _ = writeln!(t, "Yanıtlamak için: {base}/results?rapor={}", row.id);
    }
    (subject, t.trim_end().to_owned())
}

/// The email about what the look of the day found.
fn notice_words(notices: &[NoticeRow], business: &str, base: Option<&str>) -> (String, String) {
    let lines: Vec<String> = notices.iter().filter_map(notice_line).collect();
    let subject = match lines.as_slice() {
        [one] => format!("{business}: {}", one.split(". ").next().unwrap_or(one)),
        more => format!("{business}: bilmeniz gereken {} konu", more.len()),
    };
    let mut t = lines.join("\n\n");
    if let Some(base) = base {
        const SETUP: &[&str] = &[
            "setup_late",
            "one_manager",
            "access_review",
            "data_request_due",
            "keep_past",
        ];
        let page = if notices.iter().all(|n| SETUP.contains(&n.kind.as_str())) {
            "setup"
        } else {
            "results"
        };
        let _ = write!(t, "\n\nAyrıntılar: {base}/{page}");
    }
    (subject.trim_end_matches('.').to_owned(), t)
}

fn notice_line(n: &NoticeRow) -> Option<String> {
    let v = &n.data;
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
    let number = |k: &str| count(v[k].as_i64().unwrap_or_default());
    let day = |k: &str| {
        Date::parse(
            &text(k),
            time::macros::format_description!("[year]-[month]-[day]"),
        )
        .map_or_else(|_| text(k), turkish_day)
    };
    let post = |v: &Value| {
        let title = v["title"].as_str().unwrap_or_default();
        let url = v["url"].as_str().map_or(String::new(), |u| format!(" {u}"));
        if title.is_empty() {
            format!("Bir paylaşım{url}")
        } else {
            format!("“{title}”{url}")
        }
    };
    Some(match n.kind.as_str() {
        "account_reconnect" => format!(
            "{} hesabına yeniden giriş yapmanız gerekiyor. O zamana kadar bu hesaptan mesaj ve sayı gelmez, paylaşım çıkmaz.",
            text("account")
        ),
        "account_unread" => format!(
            "{} hesabının sayıları {} gününden beri gelmiyor.",
            text("account"),
            day("since")
        ),
        "reach_missing" => format!(
            "{} hesabının erişimi iki gündür gelmiyor, takipçi sayısı geliyor. Hesaba yeniden giriş yapmak çoğu zaman düzeltir.",
            text("account")
        ),
        "measure_late" => format!(
            "{} paylaşımın ilk gün sayıları gelmedi: {}",
            number("posts"),
            v["items"]
                .as_array()
                .map(|items| items.iter().map(post).collect::<Vec<_>>().join(", "))
                .unwrap_or_default()
        ),
        "reach_jump" => format!(
            "{} hesabı {} günü {} kişiye ulaştı. Son iki haftanın ortancası {}.",
            text("account"),
            day("day"),
            number("value"),
            number("usual")
        ),
        "followers_jump" => format!(
            "{} hesabının takipçisi bir günde {} iken {} oldu.",
            text("account"),
            number("usual"),
            number("value")
        ),
        "post_jump" => format!(
            "{} {} kişiye ulaştı. Hesabın son paylaşımlarının ortancası {}.",
            post(v),
            number("value"),
            number("usual")
        ),
        "work_old" => format!("{} iş bir haftadan uzun süredir bekliyor.", number("jobs")),
        "agent_absent" => format!(
            "{} adlı ajan {} gününden beri gelmedi. Onun yaptığı işler bekliyor olabilir.",
            text("agent"),
            text("since")
        ),
        "cards_due" => format!(
            "Bilgi bankasında {} kartın kontrol günü geçti: {}. Hâlâ doğruysa kartta “Hâlâ doğru” demeniz yeter.",
            number("cards"),
            v["items"]
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|i| i["title"].as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default()
        ),
        "setup_late" => {
            let steps: Vec<&str> = v["steps"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| step_words(s.as_str()?))
                .collect();
            format!(
                "Başlangıç planında günü geçen adımlar var: {}.",
                steps.join(", ")
            )
        }
        "one_manager" => "Hesabı yönetebilen tek kişi var. O kişi giremezse kimse giremez: ikinci bir yönetici ekleyin.".to_owned(),
        "access_review" => match v["idle"].as_i64().unwrap_or(0) {
            0 => "Kimin nereye erişebildiğini gözden geçirme zamanı geldi.".to_owned(),
            n => format!("Kimin nereye erişebildiğini gözden geçirme zamanı geldi. {n} ajan bağlantısı bir aydır kullanılmıyor."),
        },
        "data_request_due" => format!(
            "{} kişisel veri isteği yanıt bekliyor. İlkinin son günü {}.",
            number("requests"),
            day("due")
        ),
        "keep_past" => format!(
            "Saklama süresi dolan {} kişi var. Silmek için Kurulum ekranını açın.",
            number("people")
        ),
        "ad_stopped_by_rule" => format!(
            "“{}” reklamı kendi durdurma kuralıyla durdu: {} harcadı, sonuç çok pahalıya geldi. Devam edip etmeyeceğine siz karar verirsiniz.",
            text("campaign"),
            money(v["spent_minor"].as_i64().unwrap_or_default(), v["currency"].as_str())
        ),
        "ad_rejected" => format!(
            "“{}” reklamının bir görselini ya da metnini reklam platformu reddetti. Ajan yenisini hazırlıyor.",
            text("campaign")
        ),
        "ad_page_broken" => format!(
            "“{}” reklamının götürdüğü sayfa açılmıyor. Düzelene kadar reklamı durdurun.",
            text("campaign")
        ),
        "expense_waiting" => format!(
            "{} harcama onayınızı bekliyor. Onaylamadan yapılmaz.",
            number("expenses")
        ),
        _ => return None,
    })
}

/// A step of the first thirty days, as an email names it (`usecases::setup`).
fn step_words(key: &str) -> Option<&'static str> {
    Some(match key {
        "intake" => "tanışma formu",
        "call" => "başlangıç görüşmesi",
        "accounts" => "hesapları bağlamak",
        "managers" => "ikinci yönetici",
        "agent" => "ajanı bağlamak",
        "cards" => "bilgi bankasının ilk kartları",
        "owners" => "işlerin sorumluları",
        "two_step" => "iki adımlı giriş",
        "materials" => "ilk fotoğraf ve videolar",
        "plan" => "ilk paylaşım planı",
        "first_post" => "ilk paylaşım",
        "review" => "30. gün görüşmesi",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use time::macros::{date, datetime};
    use uuid::Uuid;

    fn notice(kind: &str, data: Value) -> NoticeRow {
        NoticeRow {
            key: kind.into(),
            kind: kind.into(),
            data,
            at: datetime!(2027-01-02 09:00 UTC),
            mailed_at: None,
            cleared_at: None,
        }
    }

    #[test]
    fn one_notice_is_its_own_subject() {
        let jump = notice(
            "reach_jump",
            json!({ "account": "Instagram (Dükkân)", "day": "2027-01-01", "value": 1250, "usual": 90 }),
        );
        let (subject, text) = notice_words(
            std::slice::from_ref(&jump),
            "Dükkân",
            Some("https://jeeta.example"),
        );
        assert_eq!(
            subject,
            "Dükkân: Instagram (Dükkân) hesabı 1 Ocak günü 1.250 kişiye ulaştı"
        );
        assert!(text.ends_with("ortancası 90.\n\nAyrıntılar: https://jeeta.example/results"));
        let old = notice("work_old", json!({ "jobs": 3 }));
        let (subject, text) = notice_words(&[jump, old], "Dükkân", None);
        assert_eq!(subject, "Dükkân: bilmeniz gereken 2 konu");
        assert!(text.ends_with("3 iş bir haftadan uzun süredir bekliyor."));
    }

    #[test]
    fn a_report_is_read_in_two_minutes() {
        let facts = Facts {
            now: Sums {
                posts: 12,
                reach: Some(1250),
                followers: Some(80),
                ..Sums::default()
            },
            before: Sums {
                posts: 9,
                followers: Some(68),
                ..Sums::default()
            },
            ..Facts::default()
        };
        let row = ReviewRow {
            id: Uuid::nil(),
            kind: "month".into(),
            from: date!(2026 - 12 - 01),
            to: date!(2026 - 12 - 31),
            facts: serde_json::to_value(facts).unwrap(),
            words: json!({
                "summary": "12 paylaşım çıktı.",
                "goals": [{ "text": "Ayda 20 sipariş", "now": "3" }],
                "decisions": [{ "text": "Haftada bir video", "because": "videolar iki kat ulaştı" }],
                "questions": [{ "text": "Şubatta kampanya var mı?" }],
            }),
            written_by: jt_ledger::Actor::System {
                component: "test".into(),
            },
            written_at: datetime!(2027-01-01 09:00 UTC),
            mailed_at: None,
            link: None,
            answer: None,
        };
        let (subject, text) = report_words(&row, "Dükkân", Some("https://j.example/rapor/x"), None);
        assert_eq!(subject, "Dükkân: aylık rapor, 1 Aralık - 31 Aralık 2026");
        assert_eq!(
            text,
            "12 paylaşım çıktı.\n\
             \n\
             SAYILAR\n\
             Paylaşım: 12 (önceki dönem: 9)\n\
             Erişim: 1.250 (önceki dönem: bilinmiyor)\n\
             Takipçi: 80 (önceki dönem: 68)\n\
             \n\
             HEDEFLER\n\
             1. Ayda 20 sipariş: 3\n\
             \n\
             KARARLAR\n\
             1. Haftada bir video: videolar iki kat ulaştı\n\
             \n\
             SANA SORULARIMIZ\n\
             1. Şubatta kampanya var mı?\n\
             \n\
             Raporun tamamı: https://j.example/rapor/x"
        );
    }
}
