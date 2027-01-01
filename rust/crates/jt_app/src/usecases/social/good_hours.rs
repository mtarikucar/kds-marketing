//! The hours worth posting at on an account, best first (job 8.06): from what its own posts
//! reached, once there are enough to compare, else the hours that hold for most accounts.

use std::collections::BTreeMap;

use jt_capability::CapabilityId;
use serde::Serialize;

use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::usecases::social::posts::{offset_at, zone_or_default};

/// The posts an hour needs before its reach says something.
const PER_HOUR: usize = 3;
/// The hours that need as many before one is better than another.
const HOURS: usize = 2;
/// The most hours named.
const MOST: usize = 3;
/// What reaches people on most accounts: the evening, noon and the start of the day (Buffer, 2025
/// and 2026: Wednesday 18 and 12, Thursday 9).
const USUAL: [u8; MOST] = [18, 12, 9];

/// Where an hour's word comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HourBasis {
    /// The account's own posts.
    OwnPosts,
    /// What holds for most accounts: this one has too few measured posts yet.
    MostAccounts,
}

/// An hour of the day to post at, in the workspace's posting time zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct GoodHour {
    pub hour: u8,
    pub basis: HourBasis,
    /// The middle reach of the account's posts at that hour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reach: Option<i64>,
}

/// The good hours of an account whose posts went out at (hour, reach).
fn good_hours(posts: &[(u8, i64)]) -> Vec<GoodHour> {
    let mut by_hour: BTreeMap<u8, Vec<i64>> = BTreeMap::new();
    for (hour, reach) in posts {
        by_hour.entry(*hour).or_default().push(*reach);
    }
    let mut own: Vec<GoodHour> = by_hour
        .into_iter()
        .filter(|(_, reached)| reached.len() >= PER_HOUR)
        .map(|(hour, mut reached)| {
            reached.sort_unstable();
            GoodHour {
                hour,
                basis: HourBasis::OwnPosts,
                reach: Some(reached[reached.len() / 2]),
            }
        })
        .collect();
    if own.len() < HOURS {
        return USUAL
            .map(|hour| GoodHour {
                hour,
                basis: HourBasis::MostAccounts,
                reach: None,
            })
            .to_vec();
    }
    own.sort_by_key(|h| (std::cmp::Reverse(h.reach), h.hour));
    own.truncate(MOST);
    own
}

/// The good hours of every account that has published, and of any other through
/// [`GoodHours::of`]; none falls in the workspace's quiet hours.
pub(crate) struct GoodHours {
    posts: BTreeMap<CapabilityId, Vec<(u8, i64)>>,
    policy: jt_studio::PostingPolicy,
}

impl GoodHours {
    pub(crate) async fn load(r: &mut dyn TenantRepos) -> Result<Self, AppError> {
        let settings = r.studio_posts().posting_settings().await?;
        let tz = zone_or_default(&settings.tz);
        let mut reached = BTreeMap::new();
        for m in r.studio().list_measurements().await? {
            let reach = ["reach", "impressions"]
                .iter()
                .find_map(|k| m.raw_metrics.get(*k).copied().flatten());
            if let (Some(id), Some(reach)) = (m.publication_id, reach) {
                let best = reached.entry(id).or_insert(reach);
                *best = reach.max(*best);
            }
        }
        let mut posts: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for p in r.studio().list_publications().await? {
            if let Some(reach) = reached.get(&p.id) {
                let hour = p
                    .published_at
                    .to_offset(offset_at(tz, p.published_at))
                    .hour();
                posts
                    .entry(p.capability_id)
                    .or_default()
                    .push((hour, *reach));
            }
        }
        Ok(Self {
            posts,
            policy: settings.policy,
        })
    }

    pub(crate) fn of(&self, account: CapabilityId) -> Vec<GoodHour> {
        let mut hours = good_hours(self.posts.get(&account).map_or(&[], Vec::as_slice));
        hours.retain(|h| !self.policy.is_quiet_hour(h.hour));
        hours
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_accounts_own_posts_name_its_hours_once_two_hours_can_be_compared() {
        let hours = |posts: &[(u8, i64)]| -> Vec<(u8, HourBasis)> {
            good_hours(posts)
                .iter()
                .map(|h| (h.hour, h.basis))
                .collect()
        };
        let most = HourBasis::MostAccounts;
        assert_eq!(hours(&[]), [(18, most), (12, most), (9, most)]);
        // Many posts at one hour say nothing about another.
        assert_eq!(hours(&[(19, 40); 9])[0], (18, most));
        let own = HourBasis::OwnPosts;
        let posts = [
            (19, 40),
            (19, 38),
            (19, 900),
            (12, 70),
            (12, 60),
            (12, 65),
            (21, 500),
        ];
        // The middle reach counts, not one lucky post; one post at 21 says nothing.
        assert_eq!(hours(&posts), [(12, own), (19, own)]);
    }
}
