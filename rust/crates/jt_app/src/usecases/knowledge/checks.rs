//! Who answers for a card and when it must be looked at again.
//!
//! What the business knows of itself goes stale without anyone touching it: a price changes, a
//! product goes. Every card with text has a person who answers for it (whoever wrote it last,
//! until another is named) and a day to be looked at again, [`EVERY_DAYS`] days after somebody
//! last wrote it or said it still holds (`strategy.card_check`). A card past its day is a notice
//! of the look of the day (`results::watch`).
use jt_knowledge::{Card, KnowledgeCardId};
use jt_ledger::Actor;
use jt_tenancy::{MembershipStatus, UserId};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Duration, OffsetDateTime};

use super::{editor, seed};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::knowledge::CardCheck;
use crate::usecases::{Deps, invalid, ledger_entry, nothing_to_change};

/// How long a card holds unless its own check says otherwise.
pub const EVERY_DAYS: u16 = 90;

/// Who answers for a card and until when it holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CheckOut {
    /// `null` for a card no person wrote or took on.
    pub owner: Option<UserId>,
    pub every_days: u16,
    /// When somebody last wrote it or said it still holds.
    #[serde(with = "time::serde::rfc3339")]
    pub checked_at: OffsetDateTime,
    /// When it must be looked at again.
    #[serde(with = "time::serde::rfc3339")]
    pub due_at: OffsetDateTime,
}

/// `strategy.card_check`'s input: the fields given change.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardCheckInput {
    /// The person read it and it still holds.
    #[serde(default)]
    pub right: bool,
    /// The member who answers for it from now on.
    #[serde(default)]
    pub owner: Option<UserId>,
    /// 7 to 365.
    #[serde(default)]
    pub every_days: Option<u16>,
}

/// `card`'s check, with what `kept` says of it; none for a card without text.
pub(crate) fn check_of(card: &Card, kept: &[CardCheck]) -> Option<CheckOut> {
    if !card.is_live() || !card.has_text() {
        return None;
    }
    let own = kept.iter().find(|c| c.card_id == card.id);
    let person = |a: &Actor| match a {
        Actor::Human { user_id } => Some(*user_id),
        _ => None,
    };
    let every_days = own.map_or(EVERY_DAYS, |c| c.every_days);
    let checked_at = own
        .and_then(|c| c.checked_at)
        .map_or(card.updated_at, |at| at.max(card.updated_at));
    Some(CheckOut {
        owner: own
            .and_then(|c| c.owner)
            .or_else(|| person(&card.updated_by))
            .or_else(|| person(&card.created_by)),
        every_days,
        checked_at,
        due_at: checked_at + Duration::days(i64::from(every_days)),
    })
}

/// The live cards past their day at `now`, the longest first.
pub(crate) async fn past(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<Vec<(Card, CheckOut)>, AppError> {
    let kept = r.knowledge().card_checks().await?;
    let mut out: Vec<(Card, CheckOut)> = r
        .knowledge()
        .cards()
        .await?
        .into_iter()
        .filter_map(|c| {
            let check = check_of(&c, &kept).filter(|x| x.due_at <= now)?;
            Some((c, check))
        })
        .collect();
    out.sort_by_key(|(_, x)| x.due_at);
    Ok(out)
}

/// `strategy.card_check`: says a card still holds, names who answers for it or how often it is
/// looked at. Needs `team.manage` and a person in person.
pub async fn card_check(
    deps: &Deps,
    ctx: &Ctx,
    id: KnowledgeCardId,
    input: CardCheckInput,
) -> Result<CheckOut, AppError> {
    editor(ctx)?;
    if !input.right && input.owner.is_none() && input.every_days.is_none() {
        return Err(nothing_to_change(&["right", "owner", "every_days"]));
    }
    if input.every_days.is_some_and(|n| !(7..=365).contains(&n)) {
        return Err(invalid(
            "every_days",
            "a card is checked every 7 to 365 days",
        ));
    }
    seed::ensure(deps, ctx).await?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let card = r
        .knowledge()
        .cards()
        .await?
        .into_iter()
        .find(|c| c.id == id && c.is_live() && c.has_text())
        .ok_or_else(|| AppError::not_found("no such card with text"))?;
    if let Some(owner) = input.owner
        && !r
            .memberships()
            .find_by_user(owner)
            .await?
            .is_some_and(|m| m.status == MembershipStatus::Active)
    {
        return Err(invalid("owner", "the owner is an active member"));
    }
    let mut kept = r.knowledge().card_checks().await?;
    kept.retain(|c| c.card_id == id);
    let mut check = kept.pop().unwrap_or(CardCheck {
        card_id: id,
        owner: None,
        checked_at: None,
        every_days: EVERY_DAYS,
    });
    if input.right {
        check.checked_at = Some(ctx.now);
    }
    check.owner = input.owner.or(check.owner);
    check.every_days = input.every_days.unwrap_or(check.every_days);
    r.knowledge().save_card_check(&check).await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "strategy.card_check",
            "knowledge_card",
            id,
            json!({ "right": input.right, "owner": input.owner, "every_days": input.every_days }),
        )?)
        .await?;
    r.commit().await?;
    check_of(&card, &[check]).ok_or_else(|| AppError::internal("a checked card has a check"))
}
