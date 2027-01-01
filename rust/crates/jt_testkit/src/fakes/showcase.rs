//! The in-memory showcase (`ports::showcase`, migration `0099_showcase`).

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::showcase::{
    Inspection, Offer, OfferVersion, Order, OrderState, PayoutAccount, Quote, QuoteState,
    SellerCheck, ShowcaseRepo, Stop, Taking, Use, VersionState,
};
use jt_tenancy::WorkspaceId;
use std::cmp::Reverse;
use std::collections::HashMap;
use uuid::Uuid;

#[allow(unused_imports)]
use super::state::{MemBundle, MemState};
use super::tenant::MemTenant;

#[derive(Clone, Debug, Default)]
pub struct MemShowcase {
    pub offers: Vec<Offer>,
    pub versions: Vec<OfferVersion>,
    pub quotes: Vec<Quote>,
    pub takings: Vec<Taking>,
    pub payouts: Vec<PayoutAccount>,
    pub orders: Vec<Order>,
    pub stops: Vec<Stop>,
    pub checks: Vec<(WorkspaceId, SellerCheck)>,
}

impl MemShowcase {
    pub(super) fn version(&self, offer: Uuid, version: i32) -> Option<OfferVersion> {
        self.versions
            .iter()
            .find(|v| v.offer_id == offer && v.version == version)
            .cloned()
    }

    /// Whether `ws` may see `o` ([`ShowcaseRepo::listed`]).
    fn seen(&self, ws: WorkspaceId, o: &Offer) -> bool {
        let opened =
            |q: &Quote| (q.workspace_id, q.offer_id, q.state) == (ws, o.id, QuoteState::Open);
        let paid =
            |b: &Order| (b.workspace_id, b.offer_id, b.state) == (ws, o.id, OrderState::Paid);
        o.listed_version.is_some()
            && (!o.withdrawn || self.quotes.iter().any(opened) || self.orders.iter().any(paid))
    }

    pub(super) fn payout(&self, ws: WorkspaceId) -> Option<PayoutAccount> {
        self.payouts.iter().find(|a| a.workspace_id == ws).cloned()
    }

    pub(super) fn paid_orders(&self) -> Vec<Order> {
        let mut out: Vec<_> = self
            .orders
            .iter()
            .filter(|b| b.state != OrderState::Waiting)
            .cloned()
            .collect();
        out.sort_by_key(|b| (Reverse(b.paid_at), b.id));
        out
    }

    pub(super) fn trials_over(&self, now: time::OffsetDateTime) -> Vec<Taking> {
        self.takings
            .iter()
            .filter(|t| !t.ended && t.trial_until.is_some_and(|until| until <= now))
            .cloned()
            .collect()
    }

    pub(super) fn in_use(
        &self,
        active: &[WorkspaceId],
        registries: Vec<(WorkspaceId, Option<serde_json::Value>)>,
    ) -> Use {
        let mut first_listed = HashMap::new();
        for v in self
            .versions
            .iter()
            .filter(|v| v.state == VersionState::Listed)
        {
            if let Some(at) = v.decided_at {
                let first = first_listed.entry(v.offer_id).or_insert(at);
                *first = at.min(*first);
            }
        }
        let counts = |t: &&Taking| {
            active.contains(&t.workspace_id) && t.workspace_id != t.seller_workspace_id && !t.ended
        };
        Use {
            registries,
            takings: self.takings.iter().filter(counts).cloned().collect(),
            first_listed,
        }
    }

    pub(super) fn pending(&self) -> Vec<(Offer, OfferVersion)> {
        let mut out: Vec<_> = self
            .offers
            .iter()
            .filter(|o| !o.withdrawn)
            .filter_map(|o| Some((o.clone(), self.version(o.id, o.latest_version)?)))
            .filter(|(_, v)| v.state == VersionState::Pending)
            .collect();
        out.sort_by_key(|(o, v)| (v.created_at, o.id));
        out
    }

    pub(super) fn on_show(&self) -> Vec<(Offer, OfferVersion)> {
        let mut out: Vec<_> = self
            .offers
            .iter()
            .filter(|o| !o.withdrawn)
            .filter_map(|o| Some((o.clone(), self.version(o.id, o.listed_version?)?)))
            .collect();
        out.sort_by_key(|(o, _)| (Reverse(o.updated_at), o.id));
        out
    }

    pub(super) fn answerable(&self) -> Vec<(Offer, OfferVersion)> {
        [self.pending(), self.on_show()].concat()
    }

    pub(super) fn inspected(&mut self, offer: Uuid, version: i32, found: &Inspection) {
        let all = self.versions.iter_mut();
        for v in all.filter(|v| (v.offer_id, v.version) == (offer, version)) {
            v.inspection = Some(found.clone());
        }
    }
    pub(super) fn decide(&mut self, v: &OfferVersion) {
        for old in &mut self.versions {
            if old.offer_id == v.offer_id && old.version == v.version {
                *old = v.clone();
            }
        }
        if v.state == VersionState::Listed {
            for o in self.offers.iter_mut().filter(|o| o.id == v.offer_id) {
                o.listed_version = Some(v.version);
                o.updated_at = v.decided_at.unwrap_or(o.updated_at);
            }
        } else {
            for o in self.offers.iter_mut().filter(|o| o.id == v.offer_id) {
                o.listed_version = o.listed_version.filter(|n| *n != v.version);
            }
        }
    }
}

#[async_trait]
impl ShowcaseRepo for MemTenant {
    async fn listed(&mut self) -> Result<Vec<(Offer, OfferVersion)>, AppError> {
        let ws = self.ws;
        let s = &self.state().showcase;
        let mut out: Vec<_> = s
            .offers
            .iter()
            .filter(|o| o.workspace_id != ws && s.seen(ws, o))
            .filter_map(|o| Some((o.clone(), s.version(o.id, o.listed_version?)?)))
            .collect();
        out.sort_by_key(|(o, _)| (Reverse(o.updated_at), o.id));
        Ok(out)
    }
    async fn offer(&mut self, id: Uuid) -> Result<Option<Offer>, AppError> {
        let ws = self.ws;
        let s = &self.state().showcase;
        Ok(s.offers
            .iter()
            .find(|o| o.id == id && (o.workspace_id == ws || s.seen(ws, o)))
            .cloned())
    }
    async fn own(&mut self) -> Result<Vec<Offer>, AppError> {
        let ws = self.ws;
        let mut out: Vec<_> = self
            .state()
            .showcase
            .offers
            .iter()
            .filter(|o| o.workspace_id == ws)
            .cloned()
            .collect();
        out.sort_by_key(|o| (Reverse(o.created_at), o.id));
        Ok(out)
    }
    async fn lock_own(&mut self, id: Uuid) -> Result<Option<Offer>, AppError> {
        Ok(self.own().await?.into_iter().find(|o| o.id == id))
    }
    async fn save_offer(&mut self, offer: &Offer) -> Result<(), AppError> {
        let offer = offer.clone();
        self.call(|t| {
            t.tx.write(move |s: &mut MemState| {
                s.showcase.offers.retain(|o| o.id != offer.id);
                s.showcase.offers.push(offer.clone());
            });
            Ok(())
        })
    }
    async fn add_version(&mut self, version: &OfferVersion) -> Result<(), AppError> {
        let version = version.clone();
        self.call(|t| {
            t.tx.write(move |s: &mut MemState| s.showcase.versions.push(version.clone()));
            Ok(())
        })
    }
    async fn version(
        &mut self,
        offer: Uuid,
        version: i32,
    ) -> Result<Option<OfferVersion>, AppError> {
        let ws = self.ws;
        let s = &self.state().showcase;
        let seen = s.offers.iter().any(|o| {
            o.id == offer
                && (o.workspace_id == ws || (o.listed_version == Some(version) && s.seen(ws, o)))
        });
        Ok(seen.then(|| s.version(offer, version)).flatten())
    }
    async fn takers(&mut self, offer: Uuid) -> Result<i64, AppError> {
        let ws = self.ws;
        let n = self
            .state()
            .showcase
            .takings
            .iter()
            .filter(|t| t.seller_workspace_id == ws && t.offer_id == offer)
            .filter(|t| t.trial_until.is_none() && !t.ended)
            .count();
        Ok(i64::try_from(n).unwrap_or(i64::MAX))
    }
    async fn takings(&mut self) -> Result<Vec<Taking>, AppError> {
        let ws = self.ws;
        let mut out: Vec<_> = self
            .state()
            .showcase
            .takings
            .iter()
            .filter(|t| t.workspace_id == ws)
            .cloned()
            .collect();
        out.sort_by_key(|t| (Reverse(t.taken_at), t.offer_id));
        Ok(out)
    }
    async fn stops(&mut self) -> Result<Vec<Stop>, AppError> {
        let ws = self.ws;
        let s = &self.state().showcase;
        let took = |offer: Uuid| {
            let mut all = s.takings.iter();
            all.any(|t| (t.workspace_id, t.offer_id) == (ws, offer))
        };
        let ours = s
            .stops
            .iter()
            .filter(|x| x.seller_workspace_id == ws || took(x.offer_id));
        Ok(ours.cloned().collect())
    }
    async fn save_taking(&mut self, taking: &Taking) -> Result<(), AppError> {
        let taking = taking.clone();
        self.call(|t| {
            t.tx.write(move |s: &mut MemState| {
                s.showcase.takings.retain(|x| {
                    (x.workspace_id, x.offer_id) != (taking.workspace_id, taking.offer_id)
                });
                s.showcase.takings.push(taking.clone());
            });
            Ok(())
        })
    }
    async fn quotes(&mut self) -> Result<Vec<Quote>, AppError> {
        let ws = self.ws;
        let mut out: Vec<_> = self
            .state()
            .showcase
            .quotes
            .iter()
            .filter(|q| q.workspace_id == ws || q.seller_workspace_id == ws)
            .cloned()
            .collect();
        out.sort_by_key(|q| {
            let closed = q.state == QuoteState::Closed;
            (closed, q.workspace_id != ws, Reverse(q.created_at), q.id)
        });
        Ok(out)
    }
    async fn lock_quote(&mut self, id: Uuid) -> Result<Option<Quote>, AppError> {
        Ok(self.quotes().await?.into_iter().find(|q| q.id == id))
    }
    async fn add_quote(&mut self, quote: &Quote) -> Result<bool, AppError> {
        let quote = quote.clone();
        self.call(|t| {
            if t.state().showcase.quotes.iter().any(|q| {
                (q.workspace_id, q.offer_id) == (quote.workspace_id, quote.offer_id)
                    && q.state != QuoteState::Closed
            }) {
                return Ok(false);
            }
            t.tx.write(move |s: &mut MemState| s.showcase.quotes.push(quote.clone()));
            Ok(true)
        })
    }
    async fn save_quote(&mut self, quote: &Quote) -> Result<(), AppError> {
        if self.lock_quote(quote.id).await?.is_none() {
            return Err(AppError::not_found("no such quote"));
        }
        let quote = quote.clone();
        self.call(|t| {
            t.tx.write(move |s: &mut MemState| {
                for q in s.showcase.quotes.iter_mut().filter(|q| q.id == quote.id) {
                    *q = quote.clone();
                }
            });
            Ok(())
        })
    }
    async fn payout(&mut self) -> Result<Option<PayoutAccount>, AppError> {
        let ws = self.ws;
        Ok(self.state().showcase.payout(ws))
    }
    async fn save_payout(&mut self, account: &PayoutAccount) -> Result<(), AppError> {
        let account = account.clone();
        self.call(|t| {
            t.tx.write(move |s: &mut MemState| {
                let payouts = &mut s.showcase.payouts;
                payouts.retain(|a| a.workspace_id != account.workspace_id);
                payouts.push(account.clone());
            });
            Ok(())
        })
    }
    async fn add_order(&mut self, order: &Order) -> Result<(), AppError> {
        let order = order.clone();
        self.call(|t| {
            t.tx.write(move |s: &mut MemState| s.showcase.orders.push(order.clone()));
            Ok(())
        })
    }
    async fn orders(&mut self) -> Result<Vec<Order>, AppError> {
        let ws = self.ws;
        let mut out: Vec<_> = self
            .state()
            .showcase
            .orders
            .iter()
            .filter(|b| {
                b.workspace_id == ws
                    || (b.seller_workspace_id == ws && b.state != OrderState::Waiting)
            })
            .cloned()
            .collect();
        out.sort_by_key(|b| (Reverse(b.created_at), b.id));
        Ok(out)
    }
}
