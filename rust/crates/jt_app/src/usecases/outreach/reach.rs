//! What keeps a campaign from reaching anybody, said before and after it runs:
//!
//! - **Before**: with the İYS lookup required and no İYS connection to make it on, a
//!   business-basis email cannot leave. A launch whose audience rests on that basis alone is
//!   refused (`iys_lookup_unavailable`), and the audience preview says so (`iys_missing`).
//! - **While it runs**: enrollments waiting for that connection are read as `waiting_for`; the
//!   dispatcher puts them off and goes on by itself once İYS is connected.
//! - **After**: a completed campaign none of whose emails arrived reads `nobody_reached`.
//!
//! Computed at read time, nothing stored.

use std::collections::BTreeSet;

use jt_inbox::CommercialBasis;
use jt_outreach::{CampaignId, CampaignStatus, EnrollmentStatus};
use serde::Serialize;
use serde_json::json;
use time::Duration;

use super::audience::{count, resolve};
use super::{outreach_policy, refused};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::TenantRepos;
use crate::ports::outreach::{CampaignRow, EnrollmentQuery, MAX_OUTREACH_PAGE, ReportQuery};
use crate::usecases::Deps;

/// The reason key of a business-basis email that has no İYS connection to be looked up on.
pub(crate) const IYS_LOOKUP_UNAVAILABLE: &str = "iys_lookup_unavailable";
/// The most active enrollments of a campaign read for one that waits.
const ENROLLMENTS_READ: usize = 1_000;

/// How a campaign stands beyond its status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Reach {
    /// Completed, and no email of it arrived.
    pub nobody_reached: bool,
    /// What its enrollments wait for: `iys_lookup_unavailable`, or nothing.
    pub waiting_for: Option<&'static str>,
}

/// Whether the policy asks for an İYS lookup the workspace has no connection to make.
pub(crate) async fn iys_missing(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
) -> Result<bool, AppError> {
    if !outreach_policy(r).await?.require_iys_lookup {
        return Ok(false);
    }
    Ok(deps
        .connectors
        .consent(jt_connector::Provider::Netgsm)
        .is_none()
        || crate::usecases::jobs::iys_credential(deps, r, ctx.workspace_id)
            .await?
            .is_none())
}

/// `FORBIDDEN iys_lookup_unavailable` for a campaign that would start with nobody it can reach:
/// the İYS connection is missing and everyone eligible rests on the business-recipient basis.
/// One with consented people too starts, and the others wait for the connection.
pub(crate) async fn launch_check(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    c: &CampaignRow,
) -> Result<(), AppError> {
    if !iys_missing(deps, r, ctx).await? {
        return Ok(());
    }
    let resolved = resolve(deps, ctx, r, &c.definition.audience, Some(c.id)).await?;
    let basis = count(&resolved, false).basis;
    if basis.business_recipient > 0 && basis.consent == 0 {
        return Err(refused(
            ErrorCode::Forbidden,
            IYS_LOOKUP_UNAVAILABLE,
            "the İYS lookup is required and no İYS connection is set up: nobody in the audience \
             can be reached",
            json!({ "business_recipient": basis.business_recipient }),
        ));
    }
    Ok(())
}

/// Those of `campaigns` with an email that arrived or may have (one that bounced, failed or was
/// refused reached nobody).
async fn reached(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    campaigns: &[&CampaignRow],
) -> Result<BTreeSet<CampaignId>, AppError> {
    let Some(from) = campaigns.iter().map(|c| c.created_at).min() else {
        return Ok(BTreeSet::new());
    };
    let rows = r
        .outreach_sends()
        .report(&ReportQuery {
            campaign_id: match campaigns {
                [one] => Some(one.id),
                _ => None,
            },
            from,
            to: ctx.now + Duration::seconds(1),
        })
        .await?;
    Ok(rows
        .iter()
        .filter(|s| s.sent + s.complained + s.unknown > 0)
        .map(|s| s.campaign_id)
        .collect())
}

/// Whether an active enrollment of `campaign` rests on the business-recipient basis.
async fn business_enrolled(
    r: &mut dyn TenantRepos,
    campaign: CampaignId,
) -> Result<bool, AppError> {
    let (mut read, mut after) = (0, None);
    loop {
        let page = r
            .outreach_enrollments()
            .list(
                campaign,
                &EnrollmentQuery {
                    status: Some(EnrollmentStatus::Active),
                    limit: MAX_OUTREACH_PAGE,
                    after,
                },
            )
            .await?;
        read += page.items.len();
        if page
            .items
            .iter()
            .any(|e| e.basis == Some(CommercialBasis::BusinessRecipient))
        {
            return Ok(true);
        }
        match page.next {
            Some(next) if read < ENROLLMENTS_READ => after = Some(next),
            _ => return Ok(false),
        }
    }
}

/// How each of `campaigns` stands, in their order.
pub(crate) async fn reach_of(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    campaigns: &[CampaignRow],
) -> Result<Vec<Reach>, AppError> {
    let completed: Vec<&CampaignRow> = campaigns
        .iter()
        .filter(|c| c.status == CampaignStatus::Completed)
        .collect();
    let reached = reached(r, ctx, &completed).await?;
    let started = |c: &CampaignRow| {
        matches!(
            c.status,
            CampaignStatus::Running | CampaignStatus::Scheduled
        )
    };
    let missing = campaigns.iter().any(started) && iys_missing(deps, r, ctx).await?;
    let mut out = Vec::with_capacity(campaigns.len());
    for c in campaigns {
        let waits = missing && started(c) && business_enrolled(r, c.id).await?;
        out.push(Reach {
            nobody_reached: c.status == CampaignStatus::Completed && !reached.contains(&c.id),
            waiting_for: waits.then_some(IYS_LOOKUP_UNAVAILABLE),
        });
    }
    Ok(out)
}
