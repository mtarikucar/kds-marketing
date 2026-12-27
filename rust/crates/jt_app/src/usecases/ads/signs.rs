//! What about a campaign asks for a look, read from what is already known of it: still learning,
//! the same people seeing it too often, an old or tired ad, no rule that stops it, nobody kept
//! out, an old customer list, few clicks, a slow or broken page behind it.
//!
//! Nothing here changes anything: the agent that looks at the campaign each day reads the signs
//! (`jeeta_ads_campaign_get`) and decides, and a person sees them on the campaign's page. The one
//! thing that acts by itself is the plan's own [`StopRule`], and it only ever stops spending
//! (`super::watch`).
use serde_json::{Value, json};
use time::{Date, Duration, OffsetDateTime};

use crate::ports::ads::*;

/// How many results in [`LEARNING_DAYS`] days a Meta ad set needs before its delivery settles.
pub const LEARNING_RESULTS: i64 = 50;
pub const LEARNING_DAYS: i64 = 7;
/// How often, in hundredths, the people of a cold audience and of one that knows the business
/// see the ads in seven days before they tire of them.
pub const OFTEN_COLD: i64 = 300;
pub const OFTEN_WARM: i64 = 500;
/// After how many days an ad is due for a new one in its place.
pub const CREATIVE_DAYS: i64 = 30;
/// A customer list older than this no longer names today's customers.
pub const LIST_DAYS: i64 = 90;
/// The middle click rate of link-click ads on Meta in the United States, in hundredths of a
/// percent: something to hold a campaign against, not a goal for another country.
pub const USUAL_CLICKS_BP: i64 = 193;
/// Below this many impressions a rate says nothing.
const ENOUGH_SHOWN: i64 = 1_000;
/// A page that takes longer than this loses its visitors.
pub const SLOW_PAGE_MILLIS: u32 = 3_000;
/// How many days an ad's first and last days are compared over.
const TREND_DAYS: i64 = 7;

fn sign(kind: &'static str, ad: Option<usize>, data: Value) -> Sign {
    Sign { kind, ad, data }
}

/// The sum of `pick` over the rows of `days`, `None` when none of them has the number.
fn sum(
    c: &AdCampaign,
    ad: Option<usize>,
    (from, to): (Date, Date),
    pick: fn(&AdDayRow) -> Option<i64>,
) -> Option<i64> {
    c.results
        .iter()
        .filter(|r| ad.is_none_or(|a| a == r.ad) && r.day >= from && r.day <= to)
        .filter_map(pick)
        .fold(None, |s, n| Some(s.unwrap_or(0i64).saturating_add(n)))
}

/// Clicks of `shown` impressions, in hundredths of a percent, when enough were shown.
fn click_rate(clicks: Option<i64>, shown: Option<i64>) -> Option<i64> {
    let (clicks, shown) = clicks.zip(shown)?;
    (shown >= ENOUGH_SHOWN)
        .then(|| i64::try_from(i128::from(clicks) * 10_000 / i128::from(shown)).unwrap_or(0))
}

/// Whether what `c`'s plan names counts only people who already know the business.
fn warm(plan: &CampaignPlan) -> bool {
    !plan.audience.custom_audiences.is_empty()
}

/// Whether `c` broke its own stop rule: what it spent and brought since it began, or since a
/// person last let it go on.
pub fn rule_broken(c: &AdCampaign) -> bool {
    let Some(rule) = c.plan.as_ref().and_then(|p| p.stop_rule) else {
        return false;
    };
    let from = c.rule_from.unwrap_or(Date::MIN);
    let days = (from, Date::MAX);
    rule.broken(
        sum(c, None, days, |r| r.spent_minor).unwrap_or(0),
        sum(c, None, days, |r| r.results),
    )
}

/// The signs of `c` at `now`; none for a campaign that is not running.
pub fn signs(c: &AdCampaign, book: &AdsBook, now: OffsetDateTime) -> Vec<Sign> {
    let mut out = Vec::new();
    let (Some(plan), Some(built)) = (&c.plan, &c.built) else {
        return out;
    };
    let Some(began) = built.activated_at.filter(|_| !c.closed_at(now)) else {
        return out;
    };
    let today = now.date();
    let meta = built.platform == AdsPlatform::Meta;
    let ran = (today - began.date()).whole_days();

    if let Some(page) = &built.page {
        if page.status >= 400 {
            out.push(sign("page_broken", None, json!({ "status": page.status })));
        } else if page.millis > SLOW_PAGE_MILLIS {
            out.push(sign("page_slow", None, json!({ "millis": page.millis })));
        }
    }
    if plan.stop_rule.is_none() {
        out.push(sign("no_stop_rule", None, json!({})));
    }
    if meta && !matches!(plan.result, AdResult::Reach) {
        let week = (today - Duration::days(LEARNING_DAYS - 1), today);
        if let Some(results) = sum(c, None, week, |r| r.results)
            && results < LEARNING_RESULTS
        {
            out.push(sign(
                "learning",
                None,
                // After its first week it will not get there at this budget and this goal.
                json!({ "results": results, "needed": LEARNING_RESULTS, "stuck": ran >= LEARNING_DAYS }),
            ));
        }
    }
    if let Some(seen) = built.reach.filter(|s| s.reach > 0) {
        let often = i64::try_from(i128::from(seen.impressions) * 100 / i128::from(seen.reach))
            .unwrap_or(i64::MAX);
        let limit = if warm(plan) { OFTEN_WARM } else { OFTEN_COLD };
        if often > limit {
            out.push(sign(
                "seen_too_often",
                None,
                json!({ "times_x100": often, "limit_x100": limit }),
            ));
        }
    }
    if meta && !warm(plan) && plan.audience.excluded_custom_audiences.is_empty() {
        out.push(sign("nobody_kept_out", None, json!({})));
    }
    if let Some(sent) = plan
        .audience
        .excluded_custom_audiences
        .iter()
        .chain(&plan.audience.custom_audiences)
        .filter_map(|id| book.lists.get(id))
        .min_by_key(|l| l.at)
        && now - sent.at > Duration::days(LIST_DAYS)
    {
        out.push(sign(
            "list_old",
            None,
            json!({ "name": sent.name, "days": (now - sent.at).whole_days() }),
        ));
    }
    let all = (Date::MIN, Date::MAX);
    if meta
        && plan.result == AdResult::LinkClick
        && let Some(rate) = click_rate(
            sum(c, None, all, |r| r.clicks),
            sum(c, None, all, |r| r.impressions),
        )
        && rate < USUAL_CLICKS_BP
    {
        out.push(sign(
            "few_clicks",
            None,
            json!({ "rate_bp": rate, "usual_bp": USUAL_CLICKS_BP }),
        ));
    }
    for ad in built.ads.iter().filter(|a| !a.held) {
        let Some(first) = c
            .results
            .iter()
            .filter(|r| r.ad == ad.index && r.impressions.unwrap_or(0) > 0)
            .map(|r| r.day)
            .min()
        else {
            continue;
        };
        let days = (today - first).whole_days();
        if days >= CREATIVE_DAYS {
            out.push(sign("ad_old", Some(ad.index), json!({ "days": days })));
        }
        if days < 2 * TREND_DAYS {
            continue;
        }
        let rate = |span| {
            click_rate(
                sum(c, Some(ad.index), span, |r| r.clicks),
                sum(c, Some(ad.index), span, |r| r.impressions),
            )
        };
        let before = rate((first, first + Duration::days(TREND_DAYS - 1)));
        let lately = rate((today - Duration::days(TREND_DAYS), today));
        if let (Some(before), Some(lately)) = (before, lately)
            && lately * 10 < before * 7
        {
            out.push(sign(
                "ad_tired",
                Some(ad.index),
                json!({ "before_bp": before, "now_bp": lately }),
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stop_rule_waits_for_its_spend_and_then_counts() {
        let rule = StopRule {
            max_cost_per_result_minor: 5_000,
            after_spend_minor: 20_000,
        };
        assert!(!rule.broken(19_999, Some(0)), "too early to tell");
        assert!(rule.broken(20_000, Some(0)), "nothing came of it");
        assert!(
            !rule.broken(20_000, Some(4)),
            "exactly the most it may cost"
        );
        assert!(rule.broken(20_001, Some(4)));
        assert!(!rule.broken(90_000, None), "nobody counted the results");
    }

    #[test]
    fn a_rate_of_few_impressions_is_no_rate() {
        assert_eq!(click_rate(Some(10), Some(999)), None);
        assert_eq!(click_rate(Some(10), Some(1_000)), Some(100));
        assert_eq!(click_rate(None, Some(5_000)), None);
    }
}
