//! `inbox.community.report`: how fast customers were answered, what the comments were, what the
//! complaints are about and who comes back most.

use std::collections::BTreeMap;

use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use time::Duration;

use super::MAX_RECORDS;
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::community::{RecordKind, Regular, Wait};
use crate::ports::inbox::MAX_INBOX_PAGE;
use crate::usecases::{Deps, invalid};

/// The hours a comment, and a message, is answered in.
pub const COMMENT_HOURS: i64 = 2;
pub const MESSAGE_HOURS: i64 = 4;
const REGULARS: u32 = 10;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportInput {
    /// The days to look back, 1 to 90.
    #[serde(default = "month")]
    pub days: i64,
}

fn month() -> i64 {
    30
}

/// How long the customers of one kind waited.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct KindTimes {
    pub kind_key: String,
    /// Whether it is comments rather than messages.
    pub comments: bool,
    pub target_hours: i64,
    pub waits: usize,
    pub answered: usize,
    /// Not answered yet.
    pub waiting: usize,
    /// The middle answer's minutes.
    pub median_minutes: Option<i64>,
    pub in_target: usize,
    pub in_a_day: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TopicCount {
    pub topic: String,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Report {
    pub days: i64,
    pub times: Vec<KindTimes>,
    pub labels: BTreeMap<&'static str, usize>,
    pub complaint_topics: Vec<TopicCount>,
    pub cases_opened: usize,
    pub cases_closed: usize,
    pub regulars: Vec<Regular>,
}

fn times(waits: Vec<Wait>) -> Vec<KindTimes> {
    let mut by: BTreeMap<String, Vec<Wait>> = BTreeMap::new();
    for w in waits {
        by.entry(w.kind_key.clone()).or_default().push(w);
    }
    by.into_iter()
        .map(|(kind_key, waits)| {
            let comments = jt_inbox::public_channel_for_kind(&kind_key).is_some();
            let target_hours = if comments {
                COMMENT_HOURS
            } else {
                MESSAGE_HOURS
            };
            let mut took: Vec<Duration> = waits
                .iter()
                .filter_map(|w| w.answered_at.map(|at| at - w.asked_at))
                .collect();
            took.sort();
            let within = |hours: i64| {
                took.iter()
                    .filter(|t| **t <= Duration::hours(hours))
                    .count()
            };
            KindTimes {
                comments,
                target_hours,
                waits: waits.len(),
                answered: took.len(),
                waiting: waits.len() - took.len(),
                median_minutes: took.get(took.len() / 2).map(|t| t.whole_minutes()),
                in_target: within(target_hours),
                in_a_day: within(24),
                kind_key,
            }
        })
        .collect()
}

/// The figures of the last `input.days` days.
pub async fn report(deps: &Deps, ctx: &Ctx, input: ReportInput) -> Result<Report, AppError> {
    ctx.require_any(&[Permission::InboxWork, Permission::InboxManage])?;
    if !(1..=90).contains(&input.days) {
        return Err(invalid("days", "1 to 90"));
    }
    let since = ctx.now - Duration::days(input.days);
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut labels = BTreeMap::new();
    for item in r.public_items().since(since, MAX_INBOX_PAGE).await? {
        *labels
            .entry(item.label.map_or("unlabelled", |l| l.key()))
            .or_insert(0) += 1;
    }
    let cases = r
        .community()
        .list(RecordKind::Case, since, MAX_RECORDS)
        .await?;
    let mut topics: BTreeMap<String, usize> = BTreeMap::new();
    for case in cases.iter().filter(|c| c.opened_at >= since) {
        if let Some(topic) = &case.data.topic {
            *topics.entry(topic.to_lowercase()).or_default() += 1;
        }
    }
    let mut complaint_topics: Vec<TopicCount> = topics
        .into_iter()
        .map(|(topic, count)| TopicCount { topic, count })
        .collect();
    complaint_topics.sort_by_key(|t| std::cmp::Reverse(t.count));
    Ok(Report {
        days: input.days,
        times: times(r.community().waits(since).await?),
        labels,
        complaint_topics,
        cases_opened: cases.iter().filter(|c| c.opened_at >= since).count(),
        cases_closed: cases
            .iter()
            .filter(|c| c.closed_at.is_some_and(|at| at >= since))
            .count(),
        regulars: r.community().regulars(since, REGULARS).await?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use jt_inbox::ConversationId;
    use time::macros::datetime;

    #[test]
    fn a_wait_not_answered_is_waiting_and_never_in_the_median() {
        let at = datetime!(2026-12-20 09:00 UTC);
        let wait = |minutes: Option<i64>| Wait {
            conversation_id: ConversationId::new_v7(),
            kind_key: "instagram".into(),
            asked_at: at,
            answered_at: minutes.map(|m| at + Duration::minutes(m)),
        };
        let out = times(vec![
            wait(Some(10)),
            wait(None),
            wait(Some(200)),
            wait(Some(60)),
        ]);
        assert_eq!(out.len(), 1);
        let t = &out[0];
        assert!(t.comments);
        assert_eq!((t.waits, t.answered, t.waiting), (4, 3, 1));
        assert_eq!(t.median_minutes, Some(60));
        assert_eq!((t.in_target, t.in_a_day), (2, 3));
    }
}
