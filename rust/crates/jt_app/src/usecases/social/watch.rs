//! What became of the posts that are out (the owner, 26 December 2026: an agency notices the same
//! day when a post of its client is gone or reads otherwise). Once a day, with the account's
//! numbers (`accounts::read_days`), the account's own list is held against what Jeeta published
//! there: a post no longer on it was removed, by the business or by the platform; one whose words
//! are no longer those sent was edited there. Either is written in the ledger once, shown on the
//! post, and a removal goes to the people who run the workspace by email, since the platform
//! itself may have taken it down.
use std::collections::BTreeMap;

use jt_capability::Capability;
use jt_connector::Credential;
use jt_studio::{PostFormat, SlotId};
use jt_tenancy::WorkspaceId;
use serde_json::json;
use time::{Duration, OffsetDateTime};

use crate::{
    error::AppError,
    ports::{
        LedgerFilter, TenantRepos,
        connectors::{InsightsReader, OwnPostsQuery},
    },
    usecases::{
        Deps,
        connector::adapter_public,
        content::posts::{first_line, platform_name},
        ledger_entry,
        results::measure::system_ctx,
        social::{publish, weekly_report},
    },
};

const ACTIONS: &str = "social.published_change.";
const REMOVED: &str = "social.published_change.removed";
const TEXT: &str = "social.published_change.text";
const LEDGER_PAGE: u32 = 500;
/// How long a post that is out is followed.
const FOLLOWED_FOR: Duration = Duration::days(30);
/// A platform's list may not hold a post at once.
const SETTLES: Duration = Duration::hours(1);
/// How many of the account's posts are read.
const LOOK_AT: u32 = 50;

/// What happened to a published post on its own platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// It is no longer on the account.
    Removed,
    /// Its words are not the ones that were sent.
    Text,
}

/// The posts found changed on their platform, by slot; a removal stands over an edit.
pub(crate) async fn changes(r: &mut dyn TenantRepos) -> Result<BTreeMap<SlotId, Change>, AppError> {
    let mut out = BTreeMap::new();
    let rows = r
        .ledger()
        .list(LedgerFilter {
            action_prefix: Some(ACTIONS.into()),
            actor_kind: None,
            agent_connection_id: None,
            limit: LEDGER_PAGE,
            before_id: None,
        })
        .await?;
    for row in rows {
        let Some(id) = row.entry.subject.and_then(|s| s.id.parse().ok()) else {
            continue;
        };
        let change = match row.entry.action.as_str() {
            REMOVED => Change::Removed,
            _ => Change::Text,
        };
        let kept = out.entry(id).or_insert(change);
        if change == Change::Removed {
            *kept = change;
        }
    }
    Ok(out)
}

/// Holds the own posts of account `c` against what was published there: how many changes were
/// found. A list that cannot be read, or that does not reach back to a post, says nothing of it.
pub(crate) async fn look(
    d: &Deps,
    ws: WorkspaceId,
    now: OffsetDateTime,
    c: &Capability,
    reader: &dyn InsightsReader,
    credential: &Credential,
) -> Result<u32, AppError> {
    // What was sent, by slot: the platform's id of the post, its time and address, its words.
    let sent = {
        let mut r = d.uow.tenant(ws).await?;
        let known = changes(r.as_mut()).await?;
        let mut out = Vec::new();
        for p in r
            .studio()
            .publications_between(now - FOLLOWED_FOR, now)
            .await?
        {
            let followed = p.capability_id == c.id
                && (p.account_id.is_none() || p.account_id == c.external_id)
                && p.published_at + SETTLES <= now
                && p.published_at + FOLLOWED_FOR > now;
            if !followed || known.get(&p.slot_id) == Some(&Change::Removed) {
                continue;
            }
            // A story is on no list of the account's posts, and is gone in a day.
            let story = r
                .studio_posts()
                .get_post(p.slot_id)
                .await?
                .is_some_and(|post| post.format == PostFormat::Story);
            if !story {
                let edited = known.contains_key(&p.slot_id);
                out.push((p, edited));
            }
        }
        let slots: Vec<_> = out.iter().map(|(p, _)| p.slot_id).collect();
        let attempts = match slots.is_empty() {
            true => Vec::new(),
            false => r.studio().slots_evidence(&slots).await?.0,
        };
        out.into_iter()
            .map(|(p, edited)| {
                let text = attempts
                    .iter()
                    .find(|a| a.id() == p.attempt_id)
                    .map(|a| publish::content(a.piece(), c).0.to_owned())
                    .unwrap_or_default();
                (p, edited, text)
            })
            .collect::<Vec<_>>()
    };
    if sent.is_empty() || jt_studio::requires_posting_screen(&c.kind_key) {
        return Ok(0);
    }
    let query = OwnPostsQuery {
        limit: LOOK_AT,
        cursor: None,
        insights: false,
    };
    let Ok(Some(page)) = reader
        .own_posts(credential, &adapter_public(c), &query)
        .await
    else {
        return Ok(0);
    };
    let oldest = page.posts.iter().filter_map(|p| p.published_at).min();
    let mut found = 0;
    for (p, edited, text) in sent {
        let there = page.posts.iter().find(|x| x.id == p.external_id);
        let change = match there {
            // Only a list that goes further back than the post can miss it.
            None if oldest.is_some_and(|at| at < p.published_at) => Change::Removed,
            Some(x)
                if !edited
                    && !publish::words(&text).is_empty()
                    && !publish::words(x.caption.as_deref().unwrap_or_default())
                        .starts_with(&publish::words(&text)) =>
            {
                Change::Text
            }
            _ => continue,
        };
        let mut r = d.uow.tenant(ws).await?;
        // Two runs at once write it, and tell of it, once.
        r.studio_control().lock_control().await?;
        let known = changes(r.as_mut()).await?.get(&p.slot_id).copied();
        if known == Some(Change::Removed) || known == Some(change) {
            continue;
        }
        r.ledger()
            .append(ledger_entry(
                &system_ctx(ws, now),
                match change {
                    Change::Removed => REMOVED,
                    Change::Text => TEXT,
                },
                "studio_slot",
                p.slot_id,
                json!({"capability_id": c.id, "post_id": p.external_id}),
            )?)
            .await?;
        r.commit().await?;
        found += 1;
        if change == Change::Removed {
            weekly_report::mail_published_removed(
                d,
                ws,
                p.slot_id,
                platform_name(&c.kind_key),
                p.published_at,
                &first_line(&text),
            )
            .await?;
        }
    }
    Ok(found)
}
