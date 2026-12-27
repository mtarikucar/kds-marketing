//! What the advertising cost and brought between two days, for the week's summary and the
//! quarter's audit (`usecases::results::reviews`), and the good post worth putting money behind.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::book::{self, MonthOut, with_tax};
use super::signs::{self, USUAL_CLICKS_BP};
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::ads::*;
use crate::usecases::results::facts::posts_between;

/// The sums of some days. What no provider counted is unset.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AdSums {
    pub spent_minor: i64,
    /// With the tax the bills carry; unset when the business has not said it.
    pub paid_minor: Option<i64>,
    pub impressions: Option<i64>,
    pub clicks: Option<i64>,
    /// Clicks of impressions, in hundredths of a percent.
    pub click_rate_bp: Option<i64>,
    pub results: Option<i64>,
    pub cost_per_result_minor: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CampaignFact {
    pub id: Uuid,
    pub title: String,
    pub platform: AdsPlatform,
    pub state: CampaignState,
    pub stage: Option<PlanStage>,
    pub result: Option<AdResult>,
    pub budget_minor: i64,
    pub now: AdSums,
    pub before: AdSums,
    pub signs: Vec<Sign>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AdFacts {
    pub currency: Option<String>,
    pub tax_percent: Option<u8>,
    pub now: AdSums,
    pub before: AdSums,
    /// The share of the period's money spent on trying something new; unset when no campaign
    /// says what its money is for.
    pub test_share_percent: Option<i64>,
    /// How many ads were seen for the first time in the last thirty days of the period.
    pub new_ads: usize,
    /// The middle click rate of link-click ads on Meta in the United States.
    pub usual_click_rate_bp: i64,
    pub campaigns: Vec<CampaignFact>,
    /// The months that are over and whose bill is not saved.
    pub invoices_missing: Vec<MonthOut>,
}

fn sums<'a>(rows: impl Iterator<Item = &'a AdDayRow>, tax: Option<u8>) -> AdSums {
    let mut s = AdSums::default();
    let add = |to: &mut Option<i64>, n: Option<i64>| {
        if let Some(n) = n {
            *to = Some(to.unwrap_or(0).saturating_add(n));
        }
    };
    for r in rows {
        s.spent_minor = s.spent_minor.saturating_add(r.spent_minor.unwrap_or(0));
        add(&mut s.impressions, r.impressions);
        add(&mut s.clicks, r.clicks);
        add(&mut s.results, r.results);
    }
    s.paid_minor = with_tax(s.spent_minor, tax);
    s.click_rate_bp = s
        .clicks
        .zip(s.impressions.filter(|n| *n > 0))
        .map(|(c, i)| c.saturating_mul(10_000) / i);
    s.cost_per_result_minor = s.results.filter(|n| *n > 0).map(|n| s.spent_minor / n);
    s
}

/// Whether money was spent on ads between `from` and `to`, both counted.
pub(crate) async fn spent_between(
    r: &mut dyn TenantRepos,
    from: Date,
    to: Date,
) -> Result<bool, AppError> {
    Ok(book::campaigns(r).await?.iter().any(|c| {
        c.results
            .iter()
            .any(|x| x.day >= from && x.day <= to && x.spent_minor.unwrap_or(0) > 0)
    }))
}

/// The advertising of `from` to `to` beside the same number of days before. Only the campaigns in
/// the currency most was spent in are added up: money of two currencies has no sum.
pub(crate) async fn facts(
    r: &mut dyn TenantRepos,
    from: Date,
    to: Date,
    now: OffsetDateTime,
) -> Result<AdFacts, AppError> {
    let kept = r.ads().book(false).await?;
    let all = book::campaigns(r).await?;
    let tax = kept.tax_percent;
    let days = to - from + Duration::days(1);
    let (before_from, before_to) = (from - days, from - Duration::days(1));
    let within = |(a, b): (Date, Date)| move |x: &&AdDayRow| x.day >= a && x.day <= b;
    let mut by_currency = std::collections::BTreeMap::<&str, i64>::new();
    for c in &all {
        *by_currency.entry(&c.currency).or_default() += c
            .results
            .iter()
            .filter(within((from, to)))
            .filter_map(|x| x.spent_minor)
            .sum::<i64>();
    }
    let currency = by_currency
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map(|(c, _)| c.to_owned());
    let all: Vec<AdCampaign> = all
        .into_iter()
        .filter(|c| Some(&c.currency) == currency.as_ref())
        .collect();
    let rows = |span| all.iter().flat_map(|c| &c.results).filter(within(span));
    let campaigns: Vec<CampaignFact> = all
        .iter()
        .map(|c| CampaignFact {
            id: c.id,
            title: c.title.clone(),
            platform: c.built.as_ref().map(|b| b.platform).unwrap_or_default(),
            state: c.state_at(now),
            stage: c.plan.as_ref().and_then(|p| p.stage),
            result: c.plan.as_ref().map(|p| p.result),
            budget_minor: c.budget_minor,
            now: sums(c.results.iter().filter(within((from, to))), tax),
            before: sums(
                c.results.iter().filter(within((before_from, before_to))),
                tax,
            ),
            signs: signs::signs(c, &kept, now),
        })
        .filter(|c| c.now.spent_minor > 0 || c.state == CampaignState::Live)
        .collect();
    let of = |stage| {
        campaigns
            .iter()
            .filter(|c| c.stage == Some(stage))
            .map(|c| c.now.spent_minor)
            .sum::<i64>()
    };
    let (test, scale) = (of(PlanStage::Test), of(PlanStage::Scale));
    let month_ago = to - Duration::days(29);
    let new_ads = all
        .iter()
        .flat_map(|c| {
            let mut first = std::collections::BTreeMap::<usize, Date>::new();
            for x in c.results.iter().filter(|x| x.impressions.unwrap_or(0) > 0) {
                let day = first.entry(x.ad).or_insert(x.day);
                *day = (*day).min(x.day);
            }
            first.into_values()
        })
        .filter(|day| *day >= month_ago && *day <= to)
        .count();
    Ok(AdFacts {
        now: sums(rows((from, to)), tax),
        before: sums(rows((before_from, before_to)), tax),
        test_share_percent: (test + scale > 0).then(|| test * 100 / (test + scale)),
        new_ads,
        usual_click_rate_bp: USUAL_CLICKS_BP,
        invoices_missing: book::months(&all, &kept, now.date())
            .into_iter()
            .filter(|m| m.missing)
            .collect(),
        campaigns,
        currency,
        tax_percent: tax,
    })
}

/// How far back a good post is looked for: an older one has had its day.
const BOOST_DAYS: i64 = 14;
/// Against its account's own middle, in percent: this far above it a post is worth money.
const BOOST_FROM: i64 = 150;
/// The most posts put forward in thirty days.
const BOOSTS: usize = 2;

/// A post of the business that did much better than its others and that no campaign promotes yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoodPost {
    /// The post's id at its platform: `boosts` of a proposal, `source_post.post_id` of an ad.
    pub post_id: String,
    pub account: jt_capability::CapabilityId,
    pub title: String,
    pub reach: Option<i64>,
    /// Against its account's own middle post, in percent.
    pub against_own: i64,
}

/// The good post to propose a campaign for now: none while an agent may not propose one (one a
/// week, and two posts in thirty days).
pub(crate) async fn good_post(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<Option<GoodPost>, AppError> {
    let all = book::campaigns(r).await?;
    let ago = |days| now - Duration::days(days);
    if all.iter().any(|c| {
        matches!(c.opened_by, CampaignOpenedBy::System { .. }) && c.created_at > ago(PROPOSAL_DAYS)
    }) || all
        .iter()
        .filter(|c| c.boosts.is_some() && c.created_at > ago(30))
        .count()
        >= BOOSTS
    {
        return Ok(None);
    }
    let used: Vec<&str> = all
        .iter()
        .flat_map(|c| {
            c.plan
                .iter()
                .flat_map(|p| &p.ads)
                .filter_map(|a| a.source_post.as_ref())
                .map(|s| s.post_id.as_str())
                .chain(c.boosts.as_deref())
        })
        .collect();
    let published = r.studio().list_publications().await?;
    let mut best: Option<GoodPost> = None;
    // A day old at least: before that its numbers are not in.
    for row in posts_between(r, ago(BOOST_DAYS), ago(1)).await? {
        let Some(against_own) = row.post.as_ref().and_then(|v| v.against_own) else {
            continue;
        };
        if against_own < BOOST_FROM || best.as_ref().is_some_and(|b| b.against_own >= against_own) {
            continue;
        }
        let Some(p) = published
            .iter()
            .find(|p| row.source == format!("post:{}", p.id.0))
        else {
            continue;
        };
        if used.contains(&p.external_id.as_str()) {
            continue;
        }
        best = Some(GoodPost {
            post_id: p.external_id.clone(),
            account: p.capability_id,
            title: row.label.clone(),
            reach: row.reach,
            against_own,
        });
    }
    Ok(best)
}

/// What the day's look finds in the advertising that its people should know the same day
/// (`usecases::results::watch`): `(key, kind, data)`.
pub(crate) async fn findings(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<Vec<(String, &'static str, Value)>, AppError> {
    let mut out = Vec::new();
    for c in r.ads().list_campaigns(CampaignScope::Open, None).await? {
        let about = json!({ "campaign": c.title, "id": c.id });
        if c.stop.as_ref().is_some_and(|s| s.by == StopBy::Rule) {
            let mut data = about.clone();
            data["spent_minor"] = json!(c.spent_minor());
            data["currency"] = json!(c.currency);
            out.push((format!("ad_rule:{}", c.id), "ad_stopped_by_rule", data));
        }
        if c.state_at(now) == CampaignState::Rejected {
            out.push((
                format!("ad_rejected:{}", c.id),
                "ad_rejected",
                about.clone(),
            ));
        }
        if c.at_provider()
            && c.built
                .as_ref()
                .and_then(|b| b.page.as_ref())
                .is_some_and(|p| p.status >= 400)
        {
            out.push((format!("ad_page:{}", c.id), "ad_page_broken", about));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_know_what_nobody_counted() {
        let row = |spent, impressions, clicks, results| AdDayRow {
            day: Date::MIN,
            ad: 0,
            spent_minor: spent,
            impressions,
            clicks,
            results,
        };
        let rows = [
            row(Some(10_000), Some(4_000), Some(80), None),
            row(Some(5_000), None, None, Some(3)),
        ];
        let s = sums(rows.iter(), Some(20));
        assert_eq!((s.spent_minor, s.paid_minor), (15_000, Some(18_000)));
        assert_eq!(s.click_rate_bp, Some(200));
        assert_eq!(s.cost_per_result_minor, Some(5_000));
        assert_eq!(sums([].iter(), None), AdSums::default());
    }
}
