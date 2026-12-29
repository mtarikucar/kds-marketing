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
//! connection's own. The one addition is the team and the keys, which no connection is ever
//! granted (`mcp_oauth::NOT_GRANTABLE`): one that was given everything else its person has may
//! touch them with that person's words.

use jt_ledger::Actor;
use jt_tenancy::{Permission, SessionId, UserId};
use serde::Deserialize;
use serde_json::json;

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
const PERSONS_OWN: [Permission; 2] = [Permission::TeamManage, Permission::ApiKeysManage];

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

/// The context of the person who connected the agent behind `agent` and `ctx`, for the one step
/// `step`, after their words are ledgered.
///
/// `FORBIDDEN` without `person.relay`; `VALIDATION` when the words are shorter than [`SAID_MIN`]
/// or longer than [`SAID_MAX`] characters, or when `amount_needed` and no amount is named.
pub async fn as_person(
    deps: &Deps,
    agent: &AgentPrincipal,
    ctx: &Ctx,
    step: &str,
    said: &Said,
    amount_needed: bool,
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
    if amount_needed && amount.is_none() {
        return Err(invalid(
            "person.amount",
            "this step spends money: name the amount the person agreed to",
        ));
    }
    let person = agent.issued_by;
    let mut permissions = ctx.permissions.clone();
    if mcp_oauth::grantable().is_subset(&permissions) && over_oauth(deps, agent).await? {
        let role = membership(deps, ctx, person).await?.permissions;
        permissions.extend(PERSONS_OWN.into_iter().filter(|p| role.contains(p)));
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
