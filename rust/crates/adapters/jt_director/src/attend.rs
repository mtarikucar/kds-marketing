//! The director at its post: one call that stays open until somebody writes to it, the owner
//! decides something, or something happens in the business. Nothing here runs by the clock; the
//! agent that holds the call works the moment it is answered and then holds the next one.

use std::collections::BTreeMap;

use jt_app::ctx::Ctx;
use jt_app::error::AppError;
use jt_app::ports::{LedgerFilter, LedgerRow, TOOL_CALL_ACTION};
use jt_ledger::Actor;
use jt_tenancy::Permission;
use serde::Deserialize;
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

use crate::{Director, brief, text};

/// When the director last held a call, and what it is doing beside it.
pub(crate) const HERE: &str = "here";
pub(crate) const BUSY: &str = "busy";
/// Set once the first call has taken what had happened before it as known.
const BEGAN: &str = "began";
const LONGEST: u64 = 100;
/// Things that belong together are told together: a while after the last of them, or when the
/// first has waited long enough.
const SETTLE: Duration = Duration::seconds(45);
const PATIENCE: Duration = Duration::minutes(5);
const FRESH: Duration = Duration::days(2);
const ROWS: u32 = 500;
/// What says nothing about the business: signing in, an agent's check-in, a watch that saw nothing.
const QUIET: &[&str] = &[
    "auth.",
    "session.",
    "agent",
    "api_keys.",
    "oauth.",
    "mcp.",
    "work.",
];
const INBOX: &str = "jeeta_inbox_conversations_list";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wait {
    /// Whether it can take the owner's words and decisions now.
    #[serde(default)]
    pub owner: bool,
    /// Whether it can take what happened in the business now.
    #[serde(default)]
    pub work: bool,
    /// Whether it can take up what it owes the business by itself ([`crate::room::Room::duty`]).
    #[serde(default)]
    pub duty: bool,
    /// Whether it can take what a module gives Claude to think about now.
    #[serde(default)]
    pub think: bool,
    /// The duty it was given last came to nothing: Claude did not finish.
    #[serde(default)]
    pub undone: bool,
    /// What it is doing meanwhile, for the owner's page: `answering`, `looking` or nothing.
    #[serde(default)]
    pub busy: String,
    #[serde(default)]
    pub seconds: u64,
}

pub(crate) fn open(here: &Option<String>, now: OffsetDateTime) -> bool {
    here.as_deref()
        .and_then(|h| OffsetDateTime::parse(h, &Rfc3339).ok())
        .is_some_and(|h| now - h < Duration::seconds(30))
}

/// Something that happened, under a key that is its own for ever.
struct Event {
    key: String,
    at: OffsetDateTime,
    what: String,
    about: String,
}

impl Director {
    /// Answers `{messages, decisions}`, `{think}`, `{happened}` or `{duty}`, whichever comes first and was
    /// asked for; `{}` when nothing did in the time given.
    pub async fn wait(&self, ctx: &Ctx, ask: Wait) -> Result<Value, AppError> {
        ctx.require(Permission::CapabilitiesManage)?;
        let clock = self.0.deps.clock.clone();
        let until = clock.now() + Duration::seconds(ask.seconds.clamp(1, LONGEST) as i64);
        let mut turn = 0u32;
        if ask.undone {
            self.room(ctx, |r| r.undone()).await?;
        }
        loop {
            let ctx = Ctx {
                now: clock.now(),
                ..ctx.clone()
            };
            let (busy, owner) = (ask.busy.clone(), ask.owner);
            let due = turn.is_multiple_of(10);
            let said = self
                .room(&ctx, move |r| {
                    if due {
                        r.set(HERE, &r.now)?;
                        r.set(BUSY, &busy)?;
                    }
                    if !owner {
                        return Ok(None);
                    }
                    let decided = r.requests("status in ('live','accepted','refused','stale','failed') and decided_at is not null")?;
                    let keys: Vec<String> = decided.iter().map(|q| format!("karar:{}:{}", q.id, q.status)).collect();
                    let untold = r.untold(&keys)?;
                    let messages = r.unanswered()?;
                    let decisions: Vec<Value> = decided.iter().zip(&untold).filter(|(_, new)| **new).map(|(q, _)| brief(q)).collect();
                    if messages.is_empty() && decisions.is_empty() {
                        return Ok(None);
                    }
                    r.tell(&keys)?;
                    Ok(Some(json!({"messages": messages, "decisions": decisions})))
                })
                .await?;
            if let Some(said) = said {
                return Ok(said);
            }
            if ask.think
                && due
                && let Some(think) = self.room(&ctx, |r| r.thinks("true")).await?
            {
                return Ok(json!({ "think": think }));
            }
            // The business is looked at every tenth second.
            if ask.work
                && due
                && let Some(happened) = self.happened(&ctx).await?
            {
                return Ok(json!({ "happened": happened }));
            }
            if ask.duty && due {
                let sees = self.sees();
                if let Some(duty) = self.room(&ctx, move |r| r.duty(&sees)).await? {
                    return Ok(json!({ "duty": duty }));
                }
            }
            if clock.now() >= until {
                return Ok(json!({}));
            }
            turn += 1;
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
    }

    /// What the director was not told of yet, once it has settled.
    async fn happened(&self, ctx: &Ctx) -> Result<Option<Vec<Value>>, AppError> {
        let rows = {
            let mut repos = self.0.deps.uow.tenant(ctx.workspace_id).await?;
            repos
                .ledger()
                .list(LedgerFilter {
                    action_prefix: None,
                    actor_kind: None,
                    agent_connection_id: None,
                    limit: ROWS,
                    before_id: None,
                })
                .await?
        };
        let mut events: Vec<Event> = rows.iter().filter_map(|r| event(r, &ctx.actor)).collect();
        // A customer's message is not in the ledger. No inbox, or no right to it: nothing to tell.
        let inbox = json!({"queue": "all", "order": "latest", "limit": 50});
        if let Ok(list) = self.0.jeeta.call(ctx, INBOX, inbox).await {
            events.extend(
                list["items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(message),
            );
        }
        events.retain(|e| ctx.now - e.at < FRESH);
        let now = ctx.now;
        self.room(ctx, move |r| {
            for f in r.findings("status='open'")? {
                events.push(Event {
                    key: format!("bulgu:{}:", f.id),
                    at: OffsetDateTime::parse(&f.at, &Rfc3339).unwrap_or(now),
                    what: "director.finding".into(),
                    about: format!("{}: {}", f.id, f.title),
                });
            }
            let keys: Vec<String> = events.iter().map(|e| e.key.clone()).collect();
            if r.get(BEGAN)?.is_none() {
                r.tell(&keys)?;
                r.set(BEGAN, &r.now)?;
                return Ok(None);
            }
            let untold = r.untold(&keys)?;
            let new: Vec<&Event> = events
                .iter()
                .zip(untold)
                .filter(|(_, new)| *new)
                .map(|(e, _)| e)
                .collect();
            let (Some(first), Some(last)) = (
                new.iter().map(|e| e.at).min(),
                new.iter().map(|e| e.at).max(),
            ) else {
                return Ok(None);
            };
            if now - last < SETTLE && now - first < PATIENCE {
                return Ok(None);
            }
            r.tell(&keys)?;
            r.pass(new.len())?;
            Ok(Some(told(&new)))
        })
        .await
    }
}

fn event(row: &LedgerRow, me: &Actor) -> Option<Event> {
    let e = &row.entry;
    let what = e.action.as_str();
    if what == TOOL_CALL_ACTION
        || e.actor == *me
        || what.ends_with(".watched")
        || QUIET.iter().any(|q| what.starts_with(q))
    {
        return None;
    }
    Some(Event {
        // A copy's own entries and those that come from the original may share a number.
        key: format!("defter:{}:{}", row.id, e.at.unix_timestamp_nanos()),
        at: e.at,
        what: what.to_owned(),
        about: e
            .subject
            .as_ref()
            .map_or_else(String::new, |s| format!("{} {}", s.kind, s.id)),
    })
}

fn message(row: &Value) -> Option<Event> {
    let (id, at) = (row["id"].as_str()?, row["last_inbound_at"].as_str()?);
    Some(Event {
        key: format!("mesaj:{id}:{at}"),
        at: OffsetDateTime::parse(at, &Rfc3339).ok()?,
        what: "inbox.message_received".into(),
        about: format!("conversation {id}"),
    })
}

/// One line for each kind of thing: how often, when last, and what it was about.
fn told(events: &[&Event]) -> Vec<Value> {
    let mut kinds: BTreeMap<&str, (usize, OffsetDateTime, Vec<&str>)> = BTreeMap::new();
    for e in events {
        let k = kinds.entry(&e.what).or_insert((0, e.at, vec![]));
        k.0 += 1;
        k.1 = k.1.max(e.at);
        if k.2.len() < 8 && !e.about.is_empty() && !k.2.contains(&e.about.as_str()) {
            k.2.push(&e.about);
        }
    }
    kinds
        .into_iter()
        .map(|(what, (n, last, about))| json!({"what": what, "times": n, "last": text(last), "about": about}))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(second: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000 + second).unwrap()
    }

    #[test]
    fn a_kind_of_event_is_told_once_with_its_count_and_last_time() {
        let of = |key: &str, what: &str, second, about: &str| Event {
            key: key.into(),
            at: at(second),
            what: what.into(),
            about: about.into(),
        };
        let events = [
            of("1", "inbox.message_received", 5, "conversation a"),
            of("2", "sales.order_opened", 1, ""),
            of("3", "inbox.message_received", 9, "conversation a"),
        ];
        assert_eq!(
            told(&events.iter().collect::<Vec<_>>()),
            [
                json!({"what": "inbox.message_received", "times": 2, "last": text(at(9)), "about": ["conversation a"]}),
                json!({"what": "sales.order_opened", "times": 1, "last": text(at(1)), "about": []}),
            ]
        );
    }

    #[test]
    fn it_is_open_only_while_somebody_holds_the_call() {
        assert!(!open(&None, at(0)));
        assert!(open(&Some(text(at(0))), at(12)));
        assert!(!open(&Some(text(at(0))), at(31)));
    }
}
