//! What a person decided, carried out by their agent (docs/adr/0003).
//!
//! Some steps only a person may take: an approval, a budget, a file's permission to be shared.
//! The person need not open the panel for them. An agent holding `person.relay` asks the person
//! in its own conversation, then carries the step out **as the person who connected it**, quoting
//! their yes. The words, the step and the connection are ledgered (`person.said`, by the agent)
//! before the step runs, so whoever reads the ledger sees which decisions came through an agent
//! and on what words.
//!
//! The person's context reaches no further than the connection does: its permissions are the
//! connection's own. The one addition is the owner's side of the workspace (`team.manage`) and the
//! keys, which the consent page never grants (`mcp_oauth::NOT_GRANTABLE`) and the person's words
//! open for the one step: see [`opened`]. A key made this way never carries those two
//! ([`check_key`]), so no answer given once turns into a standing right.

use std::collections::BTreeSet;

use jt_ledger::Actor;
use jt_tenancy::{Permission, SessionId, UserId};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::api_keys::AgentPrincipal;
use super::auth::Principal;
use super::{Deps, invalid, ledger_entry, mcp_oauth};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::MembershipView;

/// The fewest characters of a person's words: "ok" says too little to be read back later.
pub const SAID_MIN: usize = 3;
/// The most characters of a person's words kept in the ledger.
pub const SAID_MAX: usize = 300;
/// The most characters of an amount.
pub const AMOUNT_MAX: usize = 80;

/// The permissions a connection is never granted, which its person's words reach all the same.
pub const PERSONS_OWN: [Permission; 2] = [Permission::TeamManage, Permission::ApiKeysManage];

/// The permissions of [`PERSONS_OWN`] the words open for `step`, on a connection that was `given`
/// these. `team.manage` also stands for the owner's side of a module (the knowledge base, the
/// setup), open to every connection that may pass on a decision; the team, the roles and the keys
/// themselves only to one that was given everything the consent page offers.
fn opened(step: &str, given: &BTreeSet<Permission>) -> Vec<Permission> {
    let of = |areas: &[&str]| areas.iter().any(|a| step.starts_with(a));
    let whole = mcp_oauth::grantable().is_subset(given);
    if of(&["api_keys.", "agents."]) {
        return if whole {
            PERSONS_OWN.to_vec()
        } else {
            Vec::new()
        };
    }
    if of(&["team.", "roles."]) && !whole {
        return Vec::new();
    }
    vec![Permission::TeamManage]
}

/// `VALIDATION` when `step` makes or widens a key without naming its permissions, or with one of
/// [`PERSONS_OWN`].
pub fn check_key(step: &str, input: &Map<String, Value>) -> Result<(), AppError> {
    if !["api_keys.create", "api_keys.set_scopes"].contains(&step) {
        return Ok(());
    }
    let scopes: Vec<&str> = input
        .get("scopes")
        .and_then(Value::as_array)
        .map(|s| s.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if scopes.is_empty() || PERSONS_OWN.iter().any(|p| scopes.contains(&p.key())) {
        return Err(invalid(
            "scopes",
            "name what the key may do; team.manage and api_keys.manage are never given this way",
        ));
    }
    Ok(())
}

/// Whether `amount`, as the person said it, names the sum `minor` (hundredths): "500 TL",
/// "1.500,00 TL" or "1 500" for 50000, 150000 and 150000.
fn names_sum(amount: &str, minor: i64) -> bool {
    let mut numbers = vec![String::new()];
    let chars: Vec<char> = amount.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        let inside = matches!(c, '.' | ',' | ' ' | '\u{a0}' | '\'')
            && i > 0
            && chars[i - 1].is_ascii_digit()
            && chars.get(i + 1).is_some_and(char::is_ascii_digit);
        match numbers.last_mut() {
            Some(n) if c.is_ascii_digit() || inside => n.push(*c),
            Some(n) if !n.is_empty() => numbers.push(String::new()),
            _ => {}
        }
    }
    numbers.iter().filter(|n| !n.is_empty()).any(|n| {
        let digits: String = n.chars().filter(char::is_ascii_digit).collect();
        let decimals = n.len() > 3 && matches!(n.as_bytes()[n.len() - 3], b'.' | b',');
        let said = digits.parse::<i64>().ok();
        let said = if decimals {
            said
        } else {
            said.and_then(|s| s.checked_mul(100))
        };
        said == Some(minor)
    })
}

/// The person's own words for one step.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Said {
    /// Their answer, as they gave it.
    pub said: String,
    /// The money they agreed to, for a step that spends it.
    #[serde(default)]
    pub amount: Option<String>,
}

/// What a step does with money.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Money {
    /// It spends some, so the person's answer names the amount.
    pub spent: bool,
    /// The sum it sets, in hundredths, when its input says so: the answer names this one.
    pub sum: Option<i64>,
}

/// The context of the person who connected the agent behind `agent` and `ctx`, for the one step
/// `step`, after their words are ledgered.
///
/// `FORBIDDEN` without `person.relay`; `VALIDATION` when the words are shorter than [`SAID_MIN`]
/// or longer than [`SAID_MAX`] characters, or when `money` is spent and the amount is not named or
/// is another one.
pub async fn as_person(
    deps: &Deps,
    agent: &AgentPrincipal,
    ctx: &Ctx,
    step: &str,
    said: &Said,
    money: Money,
) -> Result<Ctx, AppError> {
    ctx.require(Permission::PersonRelay)?;
    let words = said.said.trim();
    if !(SAID_MIN..=SAID_MAX).contains(&words.chars().count()) {
        return Err(invalid(
            "person.said",
            &format!("quote the person's own yes, {SAID_MIN} to {SAID_MAX} characters"),
        ));
    }
    let amount = said
        .amount
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty());
    if amount.is_some_and(|a| a.chars().count() > AMOUNT_MAX) {
        return Err(invalid("person.amount", "name the amount alone"));
    }
    if money.spent && amount.is_none() {
        return Err(invalid(
            "person.amount",
            "this step spends money: name the amount the person agreed to",
        ));
    }
    if let (Some(sum), Some(amount)) = (money.sum, amount)
        && !names_sum(amount, sum)
    {
        return Err(AppError::validation(
            "the amount the person agreed to is not the one this step sets: ask again, and write it in digits",
            json!({ "field": "person.amount", "step_sets_minor": sum }),
        ));
    }
    let person = agent.issued_by;
    let mut permissions = ctx.permissions.clone();
    if over_oauth(deps, agent).await? {
        let role = membership(deps, ctx, person).await?.permissions;
        permissions.extend(
            opened(step, &ctx.permissions)
                .into_iter()
                .filter(|p| role.contains(p)),
        );
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "person.said",
            "use_case",
            step,
            json!({ "step": step, "said": words, "amount": amount, "person": person }),
        )?)
        .await?;
    repos.commit().await?;
    Ok(Ctx {
        workspace_id: ctx.workspace_id,
        actor: Actor::Human { user_id: person },
        permissions,
        role_key: ctx.role_key.clone(),
        now: ctx.now,
        agent_connection_id: None,
    })
}

/// The panel's principal of the person behind `ctx`, a member of `ctx`'s workspace only and with
/// `ctx`'s permissions there, whatever else they belong to or hold.
pub async fn principal_of(deps: &Deps, ctx: &Ctx) -> Result<Principal, AppError> {
    let user = super::acting_user(&ctx.actor)
        .ok_or_else(|| AppError::forbidden("no person stands behind this call"))?;
    let mut membership = membership(deps, ctx, user).await?;
    membership.permissions.clone_from(&ctx.permissions);
    let mut repos = deps.uow.user().await?;
    let user = repos
        .users()
        .find_by_id(user)
        .await?
        .ok_or_else(|| AppError::unauthenticated("no such user"))?;
    Ok(Principal {
        // No session stands behind an agent's call; none of its steps reads or changes one.
        session_id: SessionId(uuid::Uuid::nil()),
        user_id: user.id,
        email: user.email,
        display_name: user.display_name,
        current_workspace: Some(ctx.workspace_id),
        memberships: vec![membership],
    })
}

/// Whether a person approved the connection behind `agent` on the consent page, where the team
/// and the keys are not offered; an API key's issuer chooses them by name.
async fn over_oauth(deps: &Deps, agent: &AgentPrincipal) -> Result<bool, AppError> {
    let mut repos = deps.uow.tenant(agent.workspace_id).await?;
    let grant = repos.mcp_oauth().grant_by_key(agent.api_key_id).await?;
    Ok(grant.is_some())
}

async fn membership(deps: &Deps, ctx: &Ctx, user: UserId) -> Result<MembershipView, AppError> {
    let mut repos = deps.uow.user().await?;
    repos
        .memberships_of_user(user)
        .await?
        .into_iter()
        .find(|m| m.workspace_id == ctx.workspace_id)
        .ok_or_else(|| AppError::forbidden("the person is no longer a member here"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_is_the_one_the_step_sets() {
        for (amount, minor) in [
            ("500 TL", 50_000),
            ("500,00 TL", 50_000),
            ("1.500 TL", 150_000),
            ("1 500 TL toplam", 150_000),
            ("1.500,50 TL", 150_050),
            ("7 gün, 500 TL", 50_000),
        ] {
            assert!(names_sum(amount, minor), "{amount}");
        }
        for (amount, minor) in [
            ("1 TL", 5_000_000),
            ("50000 TL", 50_000),
            ("beş yüz", 50_000),
        ] {
            assert!(!names_sum(amount, minor), "{amount}");
        }
    }

    #[test]
    fn a_narrow_connection_reaches_the_owners_side_but_not_the_team() {
        let narrow = BTreeSet::from([Permission::WorkspaceRead, Permission::PersonRelay]);
        assert_eq!(
            opened("strategy.proposal_accept", &narrow),
            [Permission::TeamManage]
        );
        for step in ["team.invite", "roles.create", "api_keys.create"] {
            assert!(opened(step, &narrow).is_empty(), "{step}");
        }
        assert_eq!(
            opened("api_keys.create", &mcp_oauth::grantable()),
            PERSONS_OWN
        );
    }

    #[test]
    fn a_key_made_on_a_persons_word_carries_neither_team_nor_keys() {
        let key = |scopes: Value| {
            json!({ "name": "a", "scopes": scopes })
                .as_object()
                .unwrap()
                .clone()
        };
        for scopes in [
            json!([]),
            json!(["content.work", "api_keys.manage"]),
            json!(["team.manage"]),
        ] {
            assert!(check_key("api_keys.create", &key(scopes)).is_err());
        }
        assert!(check_key("api_keys.create", &key(json!(["content.work"]))).is_ok());
    }
}
