//! After an order is done, its customer is asked for a video or photo of what they bought and a
//! word about it (`sales.order_thanks`, migration `0089_customer_thanks`).
//!
//! Off until a person turns it on ([`super::sales::stages_set`] with `ask_customers`): it writes
//! to customers. The agent that answers them is then offered each order [`ASK_AFTER`] it closed
//! (`due`), writes the message in the customer's own conversation, and records what came of it.
//! Nobody is asked twice, and an order closed longer than [`ASK_WITHIN`] ago is left alone.
//!
//! What the customer sends becomes a material of the library with the permission beside it: who
//! gave it, in which words, for what ([`SCOPE`]) and until when ([`TERM_MONTHS`] unless they said
//! otherwise). Their words may be shown only with `may_share`, which needs their answer (`said`).

use crate::usecases::materials;
use jt_studio::{MaterialId, UsageRights, istanbul_day};
use jt_tenancy::Permission;
use serde::Deserialize;
use serde_json::json;
use time::{Date, Duration, Month, OffsetDateTime};
use uuid::Uuid;

use super::sales::{OrderOut, order_out};
use super::{Deps, invalid, ledger_entry};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::sales::{MAX_ORDER_PAGE, OrderRow, Thanks, ThanksState};

/// How long after its last stage an order's customer is asked: they have had it in their hands.
pub const ASK_AFTER: Duration = Duration::days(3);
/// An order closed longer ago is not asked about any more.
pub const ASK_WITHIN: Duration = Duration::days(30);
/// The orders looked at for one work list, the one changed last first.
const LOOK_AT: u32 = MAX_ORDER_PAGE;
/// What a permission covers when the customer says yes to the message.
pub const SCOPE: &str = "Social media, website and ads";
/// How long it holds unless the customer said otherwise.
pub const TERM_MONTHS: u8 = 12;
/// The longest review or answer kept.
const MAX_WORDS: usize = 1000;
/// The most files of one answer.
const MAX_FILES: usize = 20;

/// An order whose customer is to be asked, or has written since they were.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Due {
    pub order_id: Uuid,
    pub conversation_id: jt_inbox::ConversationId,
    /// They were asked and have written since: read what they answered.
    pub answered: bool,
}

/// When and in which conversation the customer of `journey` wrote last.
pub(super) async fn last_written(
    r: &mut dyn TenantRepos,
    journey: jt_inbox::JourneyId,
) -> Result<Option<(OffsetDateTime, jt_inbox::ConversationId)>, AppError> {
    let Some(journey) = r.journeys().get(journey).await? else {
        return Ok(None);
    };
    Ok(r.conversations()
        .list(Some(journey.person_id), 50)
        .await?
        .into_iter()
        .filter_map(|c| Some((c.last_inbound_at?, c.id)))
        .max_by_key(|(at, _)| *at))
}

/// The orders to ask about now, and those whose customer has answered.
pub(crate) async fn due(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<Vec<Due>, AppError> {
    if !r.sales().asks_customers().await? {
        return Ok(Vec::new());
    }
    let registry = r.workspace().module_registry().await?;
    if !super::modules::installed_in(registry.as_ref(), super::modules::SALES)? {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for order in r.sales().orders(false, LOOK_AT).await? {
        let Some(closed) = order.closed_at.filter(|_| !order.cancelled) else {
            continue;
        };
        if closed + ASK_WITHIN < now {
            continue;
        }
        let asked = match &order.thanks {
            None if closed + ASK_AFTER <= now => None,
            Some(t) if t.state == ThanksState::Asked => Some(t.asked_at),
            _ => continue,
        };
        // Where they wrote last is where they are asked.
        let Some((wrote, conversation_id)) = last_written(r, order.journey_id).await? else {
            continue;
        };
        if asked.is_some_and(|at| wrote <= at) {
            continue;
        }
        out.push(Due {
            order_id: order.id,
            conversation_id,
            answered: asked.is_some(),
        });
    }
    Ok(out)
}

/// `sales.order_thanks`'s input: what became of asking.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrderThanksInput {
    pub state: ThanksState,
    /// Files of the library they sent.
    #[serde(default)]
    pub material_ids: Vec<MaterialId>,
    #[serde(default)]
    pub review: Option<String>,
    #[serde(default)]
    pub stars: Option<u8>,
    #[serde(default)]
    pub may_share: bool,
    /// Their answer that allows it, word for word.
    #[serde(default)]
    pub said: Option<String>,
    /// The last day, when they named one; else [`TERM_MONTHS`] from today.
    #[serde(default, with = "jt_studio::time_compat::date_option")]
    pub until: Option<Date>,
}

fn words(field: &str, v: Option<String>) -> Result<Option<String>, AppError> {
    let v = v.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    if v.as_ref().is_some_and(|s| s.chars().count() > MAX_WORDS) {
        return Err(invalid(field, "at most 1000 characters"));
    }
    Ok(v)
}

/// The day `months` after `day`, or the last of that month.
fn months_after(day: Date, months: u8) -> Date {
    let n = i32::from(day.month() as u8) - 1 + i32::from(months);
    let year = day.year() + n / 12;
    let month = Month::try_from(u8::try_from(n % 12 + 1).unwrap_or(1)).unwrap_or(Month::January);
    Date::from_calendar_date(year, month, day.day().min(month.length(year))).unwrap_or(day)
}

fn refused(reason: &str, message: &str) -> AppError {
    AppError::conflict_with(message, json!({ "reason": reason }))
}

/// Records on a done order that its customer was asked, or what they answered. A given file gets
/// the permission beside it, unless a person already recorded one.
pub async fn order_thanks(
    deps: &Deps,
    ctx: &Ctx,
    id: Uuid,
    input: OrderThanksInput,
) -> Result<OrderOut, AppError> {
    ctx.require(Permission::InboxWork)?;
    let given = input.state == ThanksState::Given;
    let (review, said) = (words("review", input.review)?, words("said", input.said)?);
    if input.stars.is_some_and(|n| !(1..=5).contains(&n)) {
        return Err(invalid("stars", "1 to 5"));
    }
    if input.material_ids.len() > MAX_FILES {
        return Err(invalid("material_ids", "at most 20"));
    }
    let something = review.is_some() || input.stars.is_some() || !input.material_ids.is_empty();
    if given != something {
        return Err(invalid(
            "state",
            "`given` carries what they gave: a file, a review or stars; no other state does",
        ));
    }
    if input.may_share && said.is_none() {
        return Err(invalid("said", "the answer that allows it, word for word"));
    }
    if !input.material_ids.is_empty() {
        ctx.require(Permission::MaterialsWork)?;
        if !input.may_share {
            return Err(invalid(
                "may_share",
                "a file is kept only once its customer allowed it to be shown",
            ));
        }
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let r = repos.as_mut();
    let mut order = r
        .sales()
        .lock_order(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such order"))?;
    if order.closed_at.is_none() || order.cancelled {
        return Err(refused("not_done", "the order is not done"));
    }
    if input.state == ThanksState::Asked && order.thanks.is_some() {
        return Err(refused("already_asked", "a customer is asked once"));
    }
    let today = istanbul_day(ctx.now);
    let until = input.may_share.then(|| {
        input
            .until
            .unwrap_or_else(|| months_after(today, TERM_MONTHS))
    });
    if until.is_some_and(|d| d < today) {
        return Err(invalid("until", "a day that has not passed"));
    }
    if let Some(until) = until
        && !input.material_ids.is_empty()
    {
        let who = customer(r, &order).await?;
        r.studio_control().lock_control().await?;
        for m in &input.material_ids {
            let given = UsageRights {
                given_by: who.clone(),
                scope: Some(SCOPE.into()),
                said: said
                    .clone()
                    .map(|s| s.chars().take(jt_studio::MAX_RIGHTS_CHARS).collect()),
                document: None,
                until: Some(until),
                by: ctx.actor.clone(),
                at: ctx.now,
                warned: None,
            };
            materials::library::keep_given_rights(r, ctx, *m, given).await?;
        }
    }
    order.thanks = Some(Thanks {
        state: input.state,
        asked_at: order.thanks.as_ref().map_or(ctx.now, |t| t.asked_at),
        material_ids: input.material_ids,
        review,
        stars: input.stars,
        may_share: input.may_share,
        said,
        until,
        by: ctx.actor.clone(),
    });
    order.updated_at = ctx.now;
    r.sales().save_order(&order).await?;
    // Never their words: an entry is kept for good.
    r.ledger()
        .append(ledger_entry(
            ctx,
            "sales.order.thanks",
            "order",
            order.id,
            json!({"state": input.state, "files": order.thanks.as_ref().map_or(0, |t| t.material_ids.len()),
                "review": order.thanks.as_ref().is_some_and(|t| t.review.is_some()),
                "may_share": input.may_share}),
        )?)
        .await?;
    let out = order_out(r, order).await?;
    repos.commit().await?;
    Ok(out)
}

/// The customer's name, or the order's when none is known.
async fn customer(r: &mut dyn TenantRepos, order: &OrderRow) -> Result<String, AppError> {
    let name = match r.journeys().get(order.journey_id).await? {
        Some(j) => r.people().get(j.person_id).await?.map(|p| p.display_name),
        None => None,
    };
    let name = name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
    Ok(name
        .unwrap_or_else(|| format!("Customer ({})", order.product))
        .chars()
        .take(jt_studio::MAX_RIGHTS_CHARS)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn a_term_ends_on_the_same_day_or_the_months_last() {
        assert_eq!(
            months_after(date!(2026 - 12 - 26), 12),
            date!(2027 - 12 - 26)
        );
        assert_eq!(
            months_after(date!(2028 - 02 - 29), 12),
            date!(2029 - 02 - 28)
        );
        assert_eq!(
            months_after(date!(2026 - 11 - 30), 3),
            date!(2027 - 02 - 28)
        );
    }
}
