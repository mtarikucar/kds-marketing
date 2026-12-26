//! The in-memory past-results module (`ports::results`, migrations `0080_results`
//! and `0088_results_reviews`).

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::results::{GoalRow, NoticeRow, ResultsRepo, ReviewRow, SiteDay};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

#[allow(unused_imports)]
use super::state::{MemBundle, MemState};
use super::tenant::MemTenant;

#[async_trait]
impl ResultsRepo for MemTenant {
    async fn goal(&mut self) -> Result<Option<GoalRow>, AppError> {
        let ws = self.ws;
        Ok(self
            .state()
            .results_goals
            .iter()
            .find(|(w, _)| *w == ws)
            .map(|(_, g)| g.clone()))
    }
    async fn save_goal(&mut self, row: &GoalRow) -> Result<(), AppError> {
        let row = row.clone();
        self.call(|t| {
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| {
                s.results_goals.retain(|(w, _)| *w != ws);
                s.results_goals.push((ws, row.clone()));
            });
            Ok(())
        })
    }
    async fn insert_review(&mut self, row: &ReviewRow) -> Result<bool, AppError> {
        let ws = self.ws;
        if self
            .state()
            .results_reviews
            .iter()
            .any(|(w, r)| *w == ws && r.kind == row.kind && r.to == row.to)
        {
            return Ok(false);
        }
        let row = row.clone();
        self.call(|t| {
            t.tx.write(move |s: &mut MemState| s.results_reviews.push((ws, row.clone())));
            Ok(true)
        })
    }
    async fn reviews(&mut self, limit: u32) -> Result<Vec<ReviewRow>, AppError> {
        let ws = self.ws;
        let mut out: Vec<_> = self
            .state()
            .results_reviews
            .iter()
            .filter(|(w, _)| *w == ws)
            .map(|(_, r)| r.clone())
            .collect();
        out.sort_by_key(|r| (std::cmp::Reverse((r.to, r.written_at)), r.id));
        out.truncate(limit as usize);
        Ok(out)
    }
    async fn review(&mut self, id: Uuid) -> Result<Option<ReviewRow>, AppError> {
        Ok(self
            .reviews(u32::MAX)
            .await?
            .into_iter()
            .find(|r| r.id == id))
    }
    async fn reviewed_until(&mut self) -> Result<Vec<(String, Date)>, AppError> {
        let mut out = std::collections::BTreeMap::new();
        for r in self.reviews(u32::MAX).await? {
            let day = out.entry(r.kind).or_insert(r.to);
            *day = r.to.max(*day);
        }
        Ok(out.into_iter().collect())
    }
    async fn save_review(&mut self, row: &ReviewRow) -> Result<(), AppError> {
        if self.review(row.id).await?.is_none() {
            return Err(AppError::not_found("review"));
        }
        let row = row.clone();
        self.call(|t| {
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| {
                for (w, r) in &mut s.results_reviews {
                    if *w == ws && r.id == row.id {
                        *r = row.clone();
                    }
                }
            });
            Ok(())
        })
    }
    async fn save_notice(&mut self, row: &NoticeRow) -> Result<(), AppError> {
        let row = row.clone();
        self.call(|t| {
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| {
                s.results_notices
                    .retain(|(w, n)| *w != ws || n.key != row.key);
                s.results_notices.push((ws, row.clone()));
            });
            Ok(())
        })
    }
    async fn notices(&mut self, since: OffsetDateTime) -> Result<Vec<NoticeRow>, AppError> {
        let ws = self.ws;
        let mut out: Vec<_> = self
            .state()
            .results_notices
            .iter()
            .filter(|(w, n)| *w == ws && (n.at >= since || n.cleared_at.is_none()))
            .map(|(_, n)| n.clone())
            .collect();
        out.sort_by(|a, b| b.at.cmp(&a.at).then(a.key.cmp(&b.key)));
        Ok(out)
    }
    async fn work_seen(
        &mut self,
        keys: &[String],
        now: OffsetDateTime,
    ) -> Result<Vec<(String, OffsetDateTime)>, AppError> {
        let ws = self.ws;
        let keys = keys.to_vec();
        self.call(|t| {
            t.tx.write(move |s: &mut MemState| {
                s.results_work_seen
                    .retain(|(w, k, _)| *w != ws || keys.contains(k));
                for k in &keys {
                    if !s
                        .results_work_seen
                        .iter()
                        .any(|(w, x, _)| *w == ws && x == k)
                    {
                        s.results_work_seen.push((ws, k.clone(), now));
                    }
                }
            });
            Ok(())
        })?;
        let mut out: Vec<_> = self
            .state()
            .results_work_seen
            .iter()
            .filter(|(w, _, _)| *w == ws)
            .map(|(_, k, at)| (k.clone(), *at))
            .collect();
        out.sort_by(|a, b| (a.1, &a.0).cmp(&(b.1, &b.0)));
        Ok(out)
    }

    async fn count_site(
        &mut self,
        day: Date,
        source: &str,
        cart: bool,
        at: OffsetDateTime,
    ) -> Result<(), AppError> {
        let source = source.to_owned();
        self.call(|t| {
            let ws = t.ws;
            t.tx.write(move |s: &mut MemState| {
                let i = s
                    .site_days
                    .iter()
                    .position(|(w, d)| *w == ws && d.day == day && d.source == source)
                    .unwrap_or_else(|| {
                        s.site_days.push((
                            ws,
                            SiteDay {
                                day,
                                source: source.clone(),
                                visits: 0,
                                carts: 0,
                                last_at: at,
                            },
                        ));
                        s.site_days.len() - 1
                    });
                let d = &mut s.site_days[i].1;
                d.visits += i64::from(!cart);
                d.carts += i64::from(cart);
                d.last_at = d.last_at.max(at);
            });
            Ok(())
        })
    }
    async fn site_days(&mut self, from: Date, to: Date) -> Result<Vec<SiteDay>, AppError> {
        let ws = self.ws;
        let mut out: Vec<_> = self
            .state()
            .site_days
            .iter()
            .filter(|(w, d)| *w == ws && d.day >= from && d.day <= to)
            .map(|(_, d)| d.clone())
            .collect();
        out.sort_by(|a, b| (a.day, &a.source).cmp(&(b.day, &b.source)));
        Ok(out)
    }
}
