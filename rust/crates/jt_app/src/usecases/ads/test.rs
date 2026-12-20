//! A test between a campaign's own ads (`ads.test_*`): the record of what is asked, the one
//! thing that differs between the ads, the metric that decides and the sample each ad needs.
//!
//! The rule lives here, not in an agent's instructions: a winner is named only when every ad
//! of the test reached the sample, and only the ad the metric puts first is named
//! (`small_sample`, `not_the_leader`, `tie`). A test may always end without a winner, with why.
//! The numbers are the campaign's own daily rows (`AdCampaign::results`), the ones the watch
//! reads from the provider; nothing is read from the provider here and nothing is changed
//! there: pausing the ads that lost is a move (`ads.campaign_move`), a decision of its own.
//!
//! Ads of one campaign share its ad set, and a platform does not split spend evenly between
//! them: every ad carries its share of the spend, so an uneven test is seen as one. Sources
//! that are not ads of one campaign are put side by side by the past-results module
//! (`results.compare`).

use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use super::{invalid, load, open_tx, refuse, save};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::ads::{AdCampaign, AdTest, TestArm, TestMetric, TestOutcome};
use crate::usecases::Deps;

/// The sample of a test that names none.
pub const DEFAULT_TEST_SAMPLE: u32 = 20;
const MAX_QUESTION: usize = 300;
const MAX_VARIABLE: usize = 120;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestSetInput {
    pub campaign_id: Uuid,
    pub question: String,
    pub variable: String,
    pub metric: TestMetric,
    #[serde(default)]
    pub min_sample: Option<u32>,
    #[serde(default)]
    pub arms: Option<Vec<usize>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestInput {
    pub campaign_id: Uuid,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestCloseInput {
    pub campaign_id: Uuid,
    pub winner: Option<usize>,
    #[serde(default)]
    pub note: Option<String>,
}

/// A campaign's test as it stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TestOut {
    pub campaign_id: Uuid,
    pub test: AdTest,
    /// Each ad's numbers now (a closed test's: the ones it was decided on).
    pub arms: Vec<TestArm>,
    /// Whether every ad reached the sample.
    pub ready: bool,
    /// The ad the metric puts first, once the test is ready and it is not a tie.
    pub leader: Option<usize>,
    /// Whether the first two are level.
    pub tie: bool,
}

/// The arms of `test` with the campaign's numbers.
pub fn arms_of(c: &AdCampaign, test: &AdTest) -> Vec<TestArm> {
    let mut arms: Vec<TestArm> = test
        .arms
        .iter()
        .map(|&ad| {
            let rows = c.results.iter().filter(|r| r.ad == ad);
            let (mut spent, mut impressions, mut clicks, mut results) = (0i64, 0i64, 0i64, 0i64);
            for r in rows {
                spent += r.spent_minor.unwrap_or(0);
                impressions += r.impressions.unwrap_or(0);
                clicks += r.clicks.unwrap_or(0);
                results += r.results.unwrap_or(0);
            }
            let (value, sample) = match test.metric {
                TestMetric::Results => (Some(results), results),
                TestMetric::CostPerResult => ((results > 0).then(|| spent / results), results),
                TestMetric::ClickRate => (
                    (impressions > 0).then(|| clicks * 10_000 / impressions),
                    clicks,
                ),
            };
            TestArm {
                ad,
                name: c
                    .plan
                    .as_ref()
                    .and_then(|p| p.ads.get(ad))
                    .map(|a| a.name.clone())
                    .unwrap_or_default(),
                spent_minor: spent,
                impressions,
                clicks,
                results,
                spend_share_bp: 0,
                value,
                sample,
                enough: sample >= i64::from(test.min_sample),
            }
        })
        .collect();
    let total: i64 = arms.iter().map(|a| a.spent_minor).sum();
    if total > 0 {
        for a in &mut arms {
            a.spend_share_bp = a.spent_minor * 10_000 / total;
        }
    }
    arms
}

/// Whether every arm has enough, the arm the metric puts first, and whether the first two are
/// level. No leader until the test is ready.
pub fn standing(metric: TestMetric, arms: &[TestArm]) -> (bool, Option<usize>, bool) {
    let ready = !arms.is_empty() && arms.iter().all(|a| a.enough && a.value.is_some());
    if !ready {
        return (false, None, false);
    }
    let mut ranked: Vec<(i64, usize)> = arms
        .iter()
        .filter_map(|a| a.value.map(|v| (v, a.ad)))
        .collect();
    match metric {
        TestMetric::CostPerResult => ranked.sort(),
        TestMetric::Results | TestMetric::ClickRate => {
            ranked.sort_by_key(|r| std::cmp::Reverse(r.0))
        }
    }
    let tie = ranked.len() > 1 && ranked[0].0 == ranked[1].0;
    (true, (!tie).then(|| ranked[0].1), tie)
}

fn out(c: &AdCampaign, test: AdTest) -> TestOut {
    let arms = match &test.outcome {
        Some(o) => o.arms.clone(),
        None => arms_of(c, &test),
    };
    let (ready, leader, tie) = standing(test.metric, &arms);
    TestOut {
        campaign_id: c.id,
        test,
        arms,
        ready,
        leader,
        tie,
    }
}

fn text(v: &str, field: &str, max: usize) -> Result<String, AppError> {
    let v = v.trim();
    if v.is_empty() {
        return Err(invalid(field, "required"));
    }
    if v.chars().count() > max {
        return Err(invalid(field, "too_long"));
    }
    Ok(v.to_owned())
}

/// `ads.test_set`: writes the test of a planned campaign's ads, or changes one still open.
pub async fn test_set(d: &Deps, ctx: &Ctx, i: TestSetInput) -> Result<TestOut, AppError> {
    let question = text(&i.question, "question", MAX_QUESTION)?;
    let variable = text(&i.variable, "variable", MAX_VARIABLE)?;
    let min_sample = i.min_sample.unwrap_or(DEFAULT_TEST_SAMPLE);
    if !(1..=100_000).contains(&min_sample) {
        return Err(invalid("min_sample", "min_sample is 1 to 100000"));
    }
    let mut r = open_tx(d, ctx, Permission::AdsWork).await?;
    let mut c = load(r.as_mut(), i.campaign_id, None).await?;
    let ads = c.plan.as_ref().map_or(0, |p| p.ads.len());
    if ads < 2 {
        return Err(refuse(
            "needs_two_ads",
            "a test compares at least two ads of the campaign's plan",
        ));
    }
    if c.test.as_ref().is_some_and(|t| t.outcome.is_some()) {
        return Err(refuse("test_closed", "the campaign's test has ended"));
    }
    let mut arms = i.arms.unwrap_or_else(|| (0..ads).collect());
    arms.sort_unstable();
    arms.dedup();
    if arms.len() < 2 || arms.iter().any(|a| *a >= ads) {
        return Err(invalid("arms", "two or more of the plan's ads"));
    }
    let test = AdTest {
        question,
        variable,
        metric: i.metric,
        min_sample,
        arms,
        set_at: c.test.as_ref().map_or(ctx.now, |t| t.set_at),
        outcome: None,
    };
    c.test = Some(test.clone());
    let c = save(r.as_mut(), ctx, c, "ads.test.set").await?;
    r.commit().await?;
    Ok(out(&c, test))
}

/// `ads.test_read`: the test with each ad's numbers and where it stands.
pub async fn test_read(d: &Deps, ctx: &Ctx, i: TestInput) -> Result<TestOut, AppError> {
    ctx.require_any(&[Permission::AdsWork, Permission::AdsManage])?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let c = r
        .ads()
        .get_campaign(i.campaign_id)
        .await?
        .ok_or_else(|| AppError::not_found("ad campaign"))?;
    let test = c
        .test
        .clone()
        .ok_or_else(|| refuse("no_test", "the campaign has no test"))?;
    Ok(out(&c, test))
}

/// `ads.test_close`: ends the test, naming the winner or none.
pub async fn test_close(d: &Deps, ctx: &Ctx, i: TestCloseInput) -> Result<TestOut, AppError> {
    let note = match i.note.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => Some(text(n, "note", MAX_QUESTION)?),
        None => None,
    };
    let mut r = open_tx(d, ctx, Permission::AdsWork).await?;
    let mut c = load(r.as_mut(), i.campaign_id, None).await?;
    let mut test = c
        .test
        .clone()
        .ok_or_else(|| refuse("no_test", "the campaign has no test"))?;
    if test.outcome.is_some() {
        return Err(refuse("test_closed", "the campaign's test has ended"));
    }
    let arms = arms_of(&c, &test);
    let (ready, leader, tie) = standing(test.metric, &arms);
    match i.winner {
        None if note.is_none() => return Err(invalid("note", "required")),
        None => {}
        Some(w) if !test.arms.contains(&w) => return Err(invalid("winner", "not_in_the_test")),
        Some(_) if !ready => {
            return Err(AppError::conflict_with(
                "not every ad of the test reached the sample: wait, or end it without a winner",
                json!({"reason": "small_sample", "min_sample": test.min_sample,
                       "samples": arms.iter().map(|a| json!({"ad": a.ad, "sample": a.sample})).collect::<Vec<_>>()}),
            ));
        }
        Some(_) if tie => {
            return Err(refuse(
                "tie",
                "the first two ads are level: end the test without a winner",
            ));
        }
        Some(w) if leader != Some(w) => {
            return Err(AppError::conflict_with(
                "the metric puts another ad first",
                json!({"reason": "not_the_leader", "leader": leader}),
            ));
        }
        Some(_) => {}
    }
    test.outcome = Some(TestOutcome {
        winner: i.winner,
        note,
        at: ctx.now,
        arms,
    });
    c.test = Some(test.clone());
    let c = save(r.as_mut(), ctx, c, "ads.test.closed").await?;
    r.commit().await?;
    Ok(out(&c, test))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arm(ad: usize, value: Option<i64>, enough: bool) -> TestArm {
        TestArm {
            ad,
            name: String::new(),
            spent_minor: 0,
            impressions: 0,
            clicks: 0,
            results: 0,
            spend_share_bp: 0,
            value,
            sample: 0,
            enough,
        }
    }

    #[test]
    fn a_leader_is_named_only_when_every_ad_has_enough_and_the_first_two_differ() {
        use TestMetric::*;
        // One ad short: nothing is said.
        let short = [arm(0, Some(30), true), arm(1, Some(4), false)];
        assert_eq!(standing(Results, &short), (false, None, false));
        // The most results, or the highest click rate, leads.
        let arms = [arm(0, Some(30), true), arm(1, Some(41), true)];
        assert_eq!(standing(Results, &arms), (true, Some(1), false));
        assert_eq!(standing(ClickRate, &arms), (true, Some(1), false));
        // The lowest cost per result leads.
        assert_eq!(standing(CostPerResult, &arms), (true, Some(0), false));
        // Level: ready, no leader.
        let level = [
            arm(0, Some(30), true),
            arm(1, Some(30), true),
            arm(2, Some(9), true),
        ];
        assert_eq!(standing(Results, &level), (true, None, true));
        // A cost that cannot be worked out is not enough.
        let unknown = [arm(0, Some(30), true), arm(1, None, true)];
        assert_eq!(standing(CostPerResult, &unknown), (false, None, false));
    }
}
