//! The in-memory community records (`ports::community`, migration `0088_community`).

use std::collections::BTreeMap;

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::community::{CommunityRecord, CommunityRepo, RecordKind, Regular, Wait};
use jt_inbox::Direction;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

#[allow(unused_imports)]
use super::state::{MemBundle, MemState};
use super::tenant::MemTenant;

impl MemTenant {
    fn community_of(&self, keep: impl Fn(&CommunityRecord) -> bool) -> Vec<CommunityRecord> {
        let ws = self.ws;
        self.state()
            .community
            .iter()
            .filter(|(w, c)| *w == ws && keep(c))
            .map(|(_, c)| c.clone())
            .collect()
    }
}

#[async_trait]
impl CommunityRepo for MemTenant {
    async fn insert(&mut self, row: &CommunityRecord) -> Result<bool, AppError> {
        let row = row.clone();
        self.call(|t| {
            let ws = t.ws;
            if row.key.is_some()
                && !t
                    .community_of(|c| c.kind == row.kind && c.key == row.key)
                    .is_empty()
            {
                return Ok(false);
            }
            t.tx.write(move |s: &mut MemState| s.community.push((ws, row.clone())));
            Ok(true)
        })
    }
    async fn lock(&mut self, id: Uuid) -> Result<Option<CommunityRecord>, AppError> {
        Ok(self.community_of(|c| c.id == id).pop())
    }
    async fn by_key(
        &mut self,
        kind: RecordKind,
        key: &str,
    ) -> Result<Option<CommunityRecord>, AppError> {
        Ok(self
            .community_of(|c| c.kind == kind && c.key.as_deref() == Some(key))
            .pop())
    }
    async fn update(&mut self, row: &CommunityRecord) -> Result<(), AppError> {
        let row = row.clone();
        self.call(|t| {
            let ws = t.ws;
            if t.community_of(|c| c.id == row.id).is_empty() {
                return Err(AppError::not_found("no such record"));
            }
            t.tx.write(move |s: &mut MemState| {
                for (w, c) in &mut s.community {
                    if *w == ws && c.id == row.id {
                        *c = row.clone();
                    }
                }
            });
            Ok(())
        })
    }
    async fn list(
        &mut self,
        kind: RecordKind,
        since: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<CommunityRecord>, AppError> {
        let mut rows = self.community_of(|c| {
            c.kind == kind
                && ((c.closed_at.is_none() && kind != RecordKind::Check)
                    || c.opened_at >= since
                    || c.closed_at.is_some_and(|at| at >= since))
        });
        rows.sort_by_key(|c| std::cmp::Reverse((c.opened_at, c.id)));
        rows.truncate(limit as usize);
        Ok(rows)
    }
    async fn waits(&mut self, since: OffsetDateTime) -> Result<Vec<Wait>, AppError> {
        let ws = self.ws;
        let s = self.state();
        let mut out = Vec::new();
        for c in s
            .inbox
            .conversations
            .iter()
            .filter(|c| c.workspace_id == ws)
        {
            let mut messages: Vec<_> = s
                .inbox
                .messages
                .iter()
                .filter(|m| {
                    m.workspace_id == ws
                        && m.conversation_id == c.id
                        && m.at >= since - Duration::days(30)
                })
                .collect();
            messages.sort_by_key(|m| (m.at, m.id));
            let mut before = None;
            for m in &messages {
                if m.direction == Direction::Inbound
                    && before != Some(Direction::Inbound)
                    && m.at >= since
                {
                    out.push(Wait {
                        conversation_id: c.id,
                        kind_key: c.kind_key.clone(),
                        asked_at: m.at,
                        answered_at: messages
                            .iter()
                            .filter(|o| o.direction == Direction::Outbound && o.at >= m.at)
                            .map(|o| o.at)
                            .min(),
                    });
                }
                before = Some(m.direction);
            }
        }
        out.sort_by_key(|w| w.asked_at);
        Ok(out)
    }
    async fn regulars(
        &mut self,
        since: OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<Regular>, AppError> {
        let ws = self.ws;
        let s = self.state();
        let mut seen: BTreeMap<_, Vec<OffsetDateTime>> = BTreeMap::new();
        for c in s.inbox.conversations.iter().filter(|c| {
            c.workspace_id == ws && !matches!(c.kind_key.as_str(), "mailbox" | "sms_line")
        }) {
            for m in s.inbox.messages.iter().filter(|m| {
                m.conversation_id == c.id && m.direction == Direction::Inbound && m.at >= since
            }) {
                seen.entry(c.person_id).or_default().push(m.at);
            }
        }
        let mut out: Vec<Regular> = seen
            .into_iter()
            .filter(|(_, at)| at.len() > 1)
            .filter_map(|(id, at)| {
                let p = s.inbox.people.iter().find(|p| p.id == id)?;
                let days: std::collections::BTreeSet<_> = at.iter().map(|t| t.date()).collect();
                p.erased_at.is_none().then(|| Regular {
                    person_id: id,
                    name: p.display_name.clone(),
                    days: days.len() as u32,
                    messages: at.len() as u32,
                })
            })
            .collect();
        out.sort_by_key(|r| (std::cmp::Reverse((r.days, r.messages)), r.person_id));
        out.truncate(limit as usize);
        Ok(out)
    }
}
