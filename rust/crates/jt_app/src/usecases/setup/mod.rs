//! Starting a new business and keeping its accounts in order.
//!
//! One screen and one record ([`SetupState`]) answer what every new customer asks of whoever runs
//! their marketing: what they told us ([`intake`], a form anyone fills in without an account, and
//! the first call), what happens in the first thirty days (`steps`, each proven by the
//! workspace's own records and never ticked by hand), who may reach which account and when that
//! was last looked over, who answers for which job, what people asked about the data kept of
//! them, and the package a business takes along when it leaves ([`handover`]).
//!
//! Nothing here depends on one module: a step about a module that is not installed is not shown.
//! What is late or due is a notice of the daily look (`results::watch`), so it reaches the people
//! who run the workspace by email the same day.

use std::collections::BTreeMap;

use jt_capability::{Capability, StoredStatus};
use jt_connector::{Provider, provider_for_kind};
use jt_inbox::PersonId;
use jt_ledger::Actor;
use jt_studio::supported_formats;
use jt_tenancy::{ApiKeyId, MembershipStatus, Permission, UserId, WorkspaceId};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::inbox::erasure::{self, EraseInput};
use super::knowledge::notes::{self, NoteAddInput};
use super::{Deps, invalid, ledger_entry, modules};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::setup::{
    AccountCare, AccountOwner, Call, DataRequest, Intake, RequestKind, SetupState,
};
use crate::ports::{ApiKeyStatus, CapabilityFilter, GuideFacts, MemberOut, TenantRepos};
use crate::usecases::social::posts as post_rules;

pub mod handover;
pub mod intake;

/// How often somebody looks over who may reach what.
pub const REVIEW_EVERY: Duration = Duration::days(90);
/// An agent key nobody came with for this long is offered to be closed.
pub const IDLE_KEY: Duration = Duration::days(30);
/// The day a request about personal data must be answered by (KVKK art. 13: thirty days).
pub const REQUEST_DAYS: Duration = Duration::days(30);
/// How long before that day it is said aloud.
const REQUEST_WARNS: Duration = Duration::days(10);
/// The people one [`forget_idle`] erases.
const FORGET_AT_ONCE: u32 = 50;
/// The shortest time people may be kept for, in months.
const KEEP_MIN: u16 = 3;
/// A workspace younger than this starts its thirty days by itself, on the day it was made.
const NEW_FOR: Duration = Duration::days(45);
/// The most requests kept; the oldest closed ones go first.
const MAX_REQUESTS: usize = 500;
const MAX_NOTE: usize = 1_000;
const MAX_CALL_NOTES: usize = 3_500;

// ---------------------------------------------------------------------------------------------
// The first thirty days
// ---------------------------------------------------------------------------------------------

/// What the steps are judged by.
struct Seen<'a> {
    state: &'a SetupState,
    facts: &'a GuideFacts,
    managers: &'a [&'a MemberOut],
    accounts_live: usize,
    agent_seen: bool,
    owned: bool,
    first_review: bool,
}

struct Step {
    key: &'static str,
    /// The day of the thirty it is due on.
    day: i64,
    /// The modules it needs; not shown without them.
    needs: &'static [&'static str],
    done: fn(&Seen) -> bool,
}

/// The plan every new business starts with. The first post is due two weeks in, the talk about
/// how it went on day thirty.
const STEPS: &[Step] = &[
    Step {
        key: "intake",
        day: 2,
        needs: &[],
        done: |s| s.state.intake.is_some() || s.facts.card_about > 0,
    },
    Step {
        key: "call",
        day: 3,
        needs: &[],
        done: |s| s.state.call.as_ref().is_some_and(|c| !c.notes.is_empty()),
    },
    Step {
        key: "accounts",
        day: 3,
        needs: &[],
        done: |s| s.accounts_live > 0,
    },
    Step {
        key: "managers",
        day: 3,
        needs: &[],
        done: |s| s.managers.len() > 1,
    },
    Step {
        key: "agent",
        day: 5,
        needs: &[],
        done: |s| s.agent_seen,
    },
    Step {
        key: "cards",
        day: 5,
        needs: &[],
        done: |s| s.facts.cards >= GuideFacts::ENOUGH,
    },
    Step {
        key: "owners",
        day: 7,
        needs: &[],
        done: |s| s.owned,
    },
    Step {
        key: "two_step",
        day: 7,
        needs: &[],
        done: |s| !s.managers.is_empty() && s.managers.iter().all(|m| m.two_step),
    },
    Step {
        key: "materials",
        day: 7,
        needs: &[modules::MATERIALS],
        done: |s| s.facts.materials >= GuideFacts::ENOUGH,
    },
    Step {
        key: "plan",
        day: 10,
        needs: &[modules::SOCIAL],
        done: |s| s.facts.posts_planned > 0,
    },
    Step {
        key: "first_post",
        day: 14,
        needs: &[modules::SOCIAL],
        done: |s| s.facts.posts_published > 0,
    },
    Step {
        key: "review",
        day: 30,
        needs: &[modules::SOCIAL, modules::RESULTS],
        done: |s| s.first_review,
    },
];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StepOut {
    pub key: &'static str,
    #[serde(with = "jt_studio::time_compat::date_option")]
    pub due: Option<Date>,
    pub done: bool,
    /// Its day is over and it is not done.
    pub late: bool,
}

/// The first of the thirty days: the one written down, or, for a young workspace, its first where
/// it is.
fn started(
    state: &SetupState,
    created: OffsetDateTime,
    tz: chrono_tz::Tz,
    now: OffsetDateTime,
) -> Option<Date> {
    state
        .started_on
        .or_else(|| (now - created < NEW_FOR).then(|| post_rules::local_day(tz, created)))
}

/// The first day of the review of the first thirty days, once they are over (`results::reviews`).
pub(crate) async fn first_month(
    r: &mut dyn TenantRepos,
    tz: chrono_tz::Tz,
    now: OffsetDateTime,
) -> Result<Option<Date>, AppError> {
    let state = r.workspace().setup().await?;
    let created = r.workspace().get().await?.created_at;
    Ok(started(&state, created, tz, now))
}

// ---------------------------------------------------------------------------------------------
// What the screen and the agents read
// ---------------------------------------------------------------------------------------------

/// An account on a platform and who can reach it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AccountOut {
    pub capability_id: Uuid,
    pub kind: String,
    pub name: String,
    /// Its connection works now.
    pub live: bool,
    pub two_admins: bool,
    pub two_step: bool,
    pub owner: Option<AccountOwner>,
    /// The company the platform names as the owner of an ad account.
    pub owner_name: Option<String>,
}

/// A key an agent comes with.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AgentKeyOut {
    pub key_id: ApiKeyId,
    pub name: String,
    #[serde(with = "time::serde::rfc3339::option")]
    pub seen_at: Option<OffsetDateTime>,
    /// Nobody came with it for [`IDLE_KEY`].
    pub idle: bool,
}

/// Who answers for a module.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ModuleOwnerOut {
    pub module: String,
    pub owner: Option<UserId>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SetupOut {
    #[serde(with = "jt_studio::time_compat::date_option")]
    pub started_on: Option<Date>,
    pub steps: Vec<StepOut>,
    /// The welcome form's questions, by key, in the order they are asked.
    pub questions: Vec<&'static str>,
    pub intake: Option<Intake>,
    /// The welcome form's address while its link is open; only to a person who runs the workspace.
    pub link: Option<String>,
    pub call: Option<Call>,
    /// The active members who may run the workspace.
    pub managers: usize,
    pub accounts: Vec<AccountOut>,
    pub agent_keys: Vec<AgentKeyOut>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub access_reviewed_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub access_due: OffsetDateTime,
    pub modules: Vec<ModuleOwnerOut>,
    /// The open requests about personal data first, then the last closed ones; only to whoever
    /// may work the inbox.
    pub requests: Vec<DataRequest>,
    pub keep_months: Option<u16>,
    /// How many people are past it, at most `FORGET_AT_ONCE`.
    pub past_keep: usize,
    #[serde(with = "time::serde::rfc3339::option")]
    pub handed_over_at: Option<OffsetDateTime>,
}

/// The kinds of account a person signs in to at a platform: its pages, its ads, its line. Another
/// kind of the same account (its direct messages) is not a second account.
fn is_account(c: &Capability) -> bool {
    c.status != StoredStatus::Retired
        && matches!(
            provider_for_kind(&c.kind_key),
            Some(
                Provider::Meta
                    | Provider::X
                    | Provider::Tiktok
                    | Provider::Linkedin
                    | Provider::Google
            )
        )
        && (!supported_formats(&c.kind_key).is_empty()
            || c.kind_key.ends_with("_ads")
            || c.kind_key == "whatsapp_cloud")
}

fn is_live(c: &Capability) -> bool {
    c.status == StoredStatus::Verified && c.connector_public["reconnect_required"] != true
}

/// The active members whose role runs the workspace.
fn managers<'a>(members: &'a [MemberOut], roles: &[jt_tenancy::RoleDef]) -> Vec<&'a MemberOut> {
    members
        .iter()
        .filter(|m| {
            m.status == MembershipStatus::Active
                && roles
                    .iter()
                    .any(|r| r.key == m.role_key && r.permissions.contains(&Permission::TeamManage))
        })
        .collect()
}

/// The day from which a person nobody wrote with is past what the workspace keeps.
fn keep_since(months: u16, now: OffsetDateTime) -> OffsetDateTime {
    now - Duration::days(i64::from(months) * 365 / 12)
}

struct Whole {
    state: SetupState,
    out: SetupOut,
}

async fn read(d: &Deps, r: &mut dyn TenantRepos, ctx: &Ctx) -> Result<Whole, AppError> {
    let now = ctx.now;
    let state = r.workspace().setup().await?;
    let workspace = r.workspace().get().await?;
    let registry = modules::load(r).await?;
    let installed = |id: &str| {
        registry
            .modules
            .iter()
            .any(|m| m.installed && m.blueprint.id == id)
    };
    let members = r.memberships().list().await?;
    let roles = r.roles().list().await?;
    let managers = managers(&members, &roles);
    let recovery = r.workspace_policy().read().await?.inbox.community.recovery;
    let accounts: Vec<AccountOut> = r
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
        .iter()
        .filter(|c| is_account(c))
        .map(|c| {
            // What was already written down for the day an account is lost holds here too.
            let known = recovery.iter().find(|x| {
                c.kind_key
                    .starts_with(x.platform.trim().to_lowercase().as_str())
            });
            let care = state.accounts.get(&c.id.0).copied().unwrap_or(AccountCare {
                two_admins: known.is_some_and(|x| !x.backup.trim().is_empty()),
                two_step: known.is_some_and(|x| x.two_step),
                owner: None,
            });
            AccountOut {
                capability_id: c.id.0,
                kind: c.kind_key.clone(),
                name: c.name.clone(),
                live: is_live(c),
                two_admins: care.two_admins,
                two_step: care.two_step,
                owner: care.owner,
                owner_name: c.connector_public["owner_business"]["name"]
                    .as_str()
                    .or_else(|| c.connector_public["asset"]["owner_business"]["name"].as_str())
                    .map(str::to_owned),
            }
        })
        .collect();
    let connections = r.agent_connections().list().await?;
    let mut agent_keys: Vec<AgentKeyOut> = r
        .api_keys()
        .list()
        .await?
        .into_iter()
        .filter(|k| k.status == ApiKeyStatus::Active)
        .map(|k| {
            let seen_at = connections
                .iter()
                .filter(|c| c.api_key_id == k.id)
                .map(|c| c.last_seen_at)
                .chain(k.last_used_at)
                .max();
            AgentKeyOut {
                key_id: k.id,
                name: k.name,
                idle: now - seen_at.unwrap_or(k.created_at) > IDLE_KEY,
                seen_at,
            }
        })
        .collect();
    agent_keys.sort_by_key(|k| k.seen_at);
    let owners: Vec<ModuleOwnerOut> = registry
        .modules
        .iter()
        .filter(|m| m.installed)
        .map(|m| ModuleOwnerOut {
            module: m.blueprint.id.clone(),
            owner: m.config.owner.filter(|u| {
                members
                    .iter()
                    .any(|x| x.user_id == Some(*u) && x.status == MembershipStatus::Active)
            }),
        })
        .collect();
    let facts = r.workspace().guide_facts().await?;
    let first_review = r
        .results()
        .reviewed_until()
        .await?
        .iter()
        .any(|(kind, _)| kind == super::results::reviews::FIRST_MONTH);
    let seen = Seen {
        state: &state,
        facts: &facts,
        managers: &managers,
        accounts_live: accounts.iter().filter(|a| a.live).count(),
        agent_seen: !connections.is_empty(),
        owned: owners.iter().all(|o| o.owner.is_some()),
        first_review,
    };
    let tz = post_rules::zone_or_default(&r.studio_posts().posting_settings().await?.tz);
    let start = started(&state, workspace.created_at, tz, now);
    let today = post_rules::local_day(tz, now);
    let steps = STEPS
        .iter()
        .filter(|s| s.needs.iter().all(|m| installed(m)))
        .map(|s| {
            let due = start.map(|d| d + Duration::days(s.day - 1));
            let done = (s.done)(&seen);
            StepOut {
                key: s.key,
                due,
                done,
                late: !done && due.is_some_and(|d| d < today),
            }
        })
        .collect();
    let person = matches!(ctx.actor, Actor::Human { .. });
    let link = match state.link {
        Some(nonce) if person && ctx.require(Permission::TeamManage).is_ok() => {
            Some(intake::path(d, ctx.workspace_id, nonce)?)
        }
        _ => None,
    };
    let requests = if ctx.require(Permission::InboxWork).is_ok() {
        let (open, mut closed): (Vec<_>, Vec<_>) = state
            .requests
            .iter()
            .cloned()
            .partition(|q| q.closed_at.is_none());
        closed.reverse();
        closed.truncate(20);
        open.into_iter().chain(closed).collect()
    } else {
        Vec::new()
    };
    let past_keep = match state.keep_months {
        Some(m) => r
            .workspace()
            .idle_people(keep_since(m, now), FORGET_AT_ONCE)
            .await?
            .len(),
        None => 0,
    };
    let out = SetupOut {
        started_on: start,
        steps,
        questions: intake::QUESTIONS.iter().map(|(key, _)| *key).collect(),
        intake: state.intake.clone(),
        link,
        call: state.call.clone(),
        managers: managers.len(),
        accounts,
        agent_keys,
        access_reviewed_at: state.access_reviewed_at,
        access_due: state.access_reviewed_at.unwrap_or(workspace.created_at) + REVIEW_EVERY,
        modules: owners,
        requests,
        keep_months: state.keep_months,
        past_keep,
        handed_over_at: state.handed_over_at,
    };
    Ok(Whole { state, out })
}

/// `workspace.setup`: how the business was started, what of the first thirty days is done, and
/// who may reach what. Needs `workspace.read`.
pub async fn get(d: &Deps, ctx: &Ctx) -> Result<SetupOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    Ok(read(d, r.as_mut(), ctx).await?.out)
}

// ---------------------------------------------------------------------------------------------
// What a person writes
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkInput {
    pub open: bool,
    /// Gives it a new address: the old one stops working.
    #[serde(default)]
    pub renew: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CallInput {
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    #[serde(default)]
    pub notes: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccountInput {
    pub capability_id: Uuid,
    pub two_admins: bool,
    pub two_step: bool,
    #[serde(default)]
    pub owner: Option<AccountOwner>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnerInput {
    /// `"*"` names every module nobody answers for yet.
    pub module: String,
    #[serde(default)]
    pub owner: Option<UserId>,
}

/// `workspace.setup_save`'s input: only what is given is changed.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SetupSaveInput {
    /// Starts the thirty days today.
    pub start: bool,
    pub link: Option<LinkInput>,
    pub call: Option<CallInput>,
    pub account: Option<AccountInput>,
    pub module_owner: Option<OwnerInput>,
    /// The person looked over who may reach what, now.
    pub access_reviewed: bool,
    /// `0` keeps everybody.
    pub keep_months: Option<u16>,
    pub handed_over: bool,
}

pub(super) fn runs_it(ctx: &Ctx) -> Result<UserId, AppError> {
    ctx.require(Permission::TeamManage)?;
    match ctx.actor {
        Actor::Human { user_id } => Ok(user_id),
        _ => Err(AppError::forbidden_with(
            "a person decides this",
            json!({ "reason": "human_required" }),
        )),
    }
}

/// `workspace.setup_save`: what only the business's own people can say. Needs `team.manage`, in
/// person. The words of the first call also become a note of the knowledge base, which its agents
/// file into cards.
pub async fn save(d: &Deps, ctx: &Ctx, input: SetupSaveInput) -> Result<SetupOut, AppError> {
    let me = runs_it(ctx)?;
    let mut changed: Vec<&str> = Vec::new();
    let mut said = None;
    {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        r.workspace().lock().await?;
        let mut s = r.workspace().setup().await?;
        if input.start {
            let tz = post_rules::zone_or_default(&r.studio_posts().posting_settings().await?.tz);
            s.started_on = Some(post_rules::local_day(tz, ctx.now));
            changed.push("start");
        }
        if let Some(l) = &input.link {
            s.link = match (l.open, s.link) {
                (false, _) => None,
                (true, Some(nonce)) if !l.renew => Some(nonce),
                (true, _) => Some(d.ids.uuid()),
            };
            s.link_by = s.link.map(|_| me);
            changed.push("link");
        }
        if let Some(c) = input.call {
            let notes = c.notes.trim().to_owned();
            if notes.chars().count() > MAX_CALL_NOTES {
                return Err(invalid("notes", "at most 3500 characters"));
            }
            if !notes.is_empty() && s.call.as_ref().is_none_or(|was| was.notes != notes) {
                said = Some(notes.clone());
            }
            s.call = Some(Call { at: c.at, notes });
            changed.push("call");
        }
        if let Some(a) = input.account {
            let known = r
                .capabilities()
                .list(CapabilityFilter::default())
                .await?
                .iter()
                .any(|c| c.id.0 == a.capability_id && is_account(c));
            if !known {
                return Err(AppError::not_found("no such account"));
            }
            s.accounts.insert(
                a.capability_id,
                AccountCare {
                    two_admins: a.two_admins,
                    two_step: a.two_step,
                    owner: a.owner,
                },
            );
            changed.push("account");
        }
        if let Some(o) = input.module_owner {
            name_owner(r.as_mut(), &o).await?;
            changed.push("module_owner");
        }
        if input.access_reviewed {
            s.access_reviewed_at = Some(ctx.now);
            s.access_reviewed_by = Some(me);
            changed.push("access_reviewed");
        }
        if let Some(m) = input.keep_months {
            if m != 0 && m < KEEP_MIN {
                return Err(invalid(
                    "keep_months",
                    "at least 3 months, or 0 to keep everybody",
                ));
            }
            s.keep_months = (m != 0).then_some(m);
            changed.push("keep_months");
        }
        if input.handed_over {
            s.handed_over_at = Some(ctx.now);
            changed.push("handed_over");
        }
        if changed.is_empty() {
            return Err(invalid("input", "nothing to change"));
        }
        r.workspace().save_setup(&s).await?;
        record(
            r.as_mut(),
            ctx,
            "workspace.setup_saved",
            json!({ "changed": changed }),
        )
        .await?;
        r.commit().await?;
    }
    if let Some(notes) = said {
        let text = format!("What was said in the starting call:\n\n{notes}");
        add_note(d, ctx, &format!("setup-call:{}", d.ids.uuid()), text).await?;
    }
    get(d, ctx).await
}

async fn name_owner(r: &mut dyn TenantRepos, o: &OwnerInput) -> Result<(), AppError> {
    if let Some(user) = o.owner {
        r.memberships()
            .find_by_user(user)
            .await?
            .filter(|m| m.status == MembershipStatus::Active)
            .ok_or_else(|| invalid("owner", "not an active member"))?;
    }
    let mut registry = modules::load(r).await?;
    let mut found = o.module == "*";
    for m in registry.modules.iter_mut().filter(|m| m.installed) {
        if m.blueprint.id == o.module || (o.module == "*" && m.config.owner.is_none()) {
            m.config.owner = o.owner;
            found = true;
        }
    }
    if !found {
        return Err(AppError::not_found("module is not installed"));
    }
    modules::save_quiet(r, &registry).await
}

async fn record(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    action: &str,
    payload: Value,
) -> Result<(), AppError> {
    r.ledger()
        .append(ledger_entry(
            ctx,
            action,
            "workspace",
            ctx.workspace_id,
            payload,
        )?)
        .await?;
    Ok(())
}

/// Leaves `text` in the knowledge base for its agents to file, in as many notes as it takes.
async fn add_note(d: &Deps, ctx: &Ctx, key: &str, text: String) -> Result<(), AppError> {
    let mut part = String::new();
    let mut parts = Vec::new();
    for line in text.split_inclusive('\n') {
        if part.chars().count() + line.chars().count() > jt_knowledge::MAX_NOTE_TEXT_CHARS {
            parts.push(std::mem::take(&mut part));
        }
        part.push_str(line);
    }
    parts.push(part);
    for (n, text) in parts
        .into_iter()
        .filter(|p| !p.trim().is_empty())
        .enumerate()
    {
        notes::note_add(
            d,
            ctx,
            NoteAddInput {
                request_key: format!("{key}:{n}"),
                text,
                links: Vec::new(),
                file_ids: Vec::new(),
            },
        )
        .await?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Personal data
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestOpenInput {
    /// `delete`, `copy` or `correct`.
    pub kind: String,
    /// The person it is about, when the inbox knows them.
    #[serde(default)]
    pub person_id: Option<Uuid>,
    /// Who asked, where and for what, in a line.
    pub note: String,
}

/// `workspace.request_open`: somebody asked what is kept of them, or to correct or delete it. A
/// person answers it within [`REQUEST_DAYS`]. Needs `inbox.work`; one open request per person and
/// kind.
pub async fn request_open(
    d: &Deps,
    ctx: &Ctx,
    input: RequestOpenInput,
) -> Result<DataRequest, AppError> {
    ctx.require(Permission::InboxWork)?;
    let kind = match input.kind.as_str() {
        "delete" => RequestKind::Delete,
        "copy" => RequestKind::Copy,
        "correct" => RequestKind::Correct,
        _ => return Err(invalid("kind", "delete, copy or correct")),
    };
    let note = input.note.trim().to_owned();
    if note.is_empty() || note.chars().count() > MAX_NOTE {
        return Err(invalid("note", "1 to 1000 characters"));
    }
    let person_id = input.person_id.map(PersonId);
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    if let Some(id) = person_id
        && r.people().get(id).await?.is_none()
    {
        return Err(AppError::not_found("no such person"));
    }
    r.workspace().lock().await?;
    let mut s = r.workspace().setup().await?;
    if let Some(open) = s.requests.iter().find(|q| {
        q.closed_at.is_none() && q.kind == kind && q.person_id == person_id && person_id.is_some()
    }) {
        return Ok(open.clone());
    }
    let request = DataRequest {
        id: d.ids.uuid(),
        kind,
        person_id,
        note,
        at: ctx.now,
        due: ctx.now + REQUEST_DAYS,
        closed_at: None,
        closed_by: None,
    };
    s.requests.push(request.clone());
    if s.requests.len() > MAX_REQUESTS
        && let Some(n) = s.requests.iter().position(|q| q.closed_at.is_some())
    {
        s.requests.remove(n);
    }
    r.workspace().save_setup(&s).await?;
    record(
        r.as_mut(),
        ctx,
        "workspace.data_request_opened",
        json!({ "request_id": request.id, "kind": kind }),
    )
    .await?;
    r.commit().await?;
    Ok(request)
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestCloseInput {
    /// Deletes the person the request is about before it is closed.
    #[serde(default)]
    pub erase: bool,
}

/// `workspace.request_close`: the request was answered, by a person. One to delete somebody the
/// inbox knows closes only once they are erased (`erase`).
pub async fn request_close(
    d: &Deps,
    ctx: &Ctx,
    id: Uuid,
    input: RequestCloseInput,
) -> Result<SetupOut, AppError> {
    ctx.require(Permission::InboxManage)?;
    let Actor::Human { user_id } = ctx.actor else {
        return Err(AppError::forbidden("a person closes a request"));
    };
    let (request, erased) = {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        let s = r.workspace().setup().await?;
        let q = s
            .requests
            .into_iter()
            .find(|q| q.id == id)
            .ok_or_else(|| AppError::not_found("no such request"))?;
        let erased = match q.person_id {
            Some(p) => r
                .people()
                .get(p)
                .await?
                .is_none_or(|p| p.erased_at.is_some()),
            None => true,
        };
        (q, erased)
    };
    if request.closed_at.is_none() {
        if request.kind == RequestKind::Delete
            && !erased
            && let Some(person) = request.person_id
        {
            if !input.erase {
                return Err(AppError::conflict_with(
                    "the person is not deleted yet",
                    json!({ "reason": "not_erased" }),
                ));
            }
            erasure::erase(d, ctx, person, EraseInput { confirm: true }).await?;
        }
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        r.workspace().lock().await?;
        let mut s = r.workspace().setup().await?;
        if let Some(q) = s
            .requests
            .iter_mut()
            .find(|q| q.id == id && q.closed_at.is_none())
        {
            q.closed_at = Some(ctx.now);
            q.closed_by = Some(user_id);
            // Who asked is personal data too: that it was asked and answered is enough.
            q.note.clear();
            r.workspace().save_setup(&s).await?;
            record(
                r.as_mut(),
                ctx,
                "workspace.data_request_closed",
                json!({ "request_id": id, "kind": request.kind }),
            )
            .await?;
            r.commit().await?;
        }
    }
    get(d, ctx).await
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForgetInput {
    pub confirm: bool,
}

/// `workspace.forget_idle`: erases the people nobody wrote with for longer than the workspace
/// keeps them, the longest silent first, at most fifty at once. A person asks for it each time;
/// nothing is erased by itself.
pub async fn forget_idle(d: &Deps, ctx: &Ctx, input: ForgetInput) -> Result<SetupOut, AppError> {
    ctx.require(Permission::InboxManage)?;
    if !matches!(ctx.actor, Actor::Human { .. }) {
        return Err(AppError::forbidden("a person deletes people"));
    }
    if !input.confirm {
        return Err(invalid("confirm", "confirm must be true to erase people"));
    }
    let people = {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        let months = r.workspace().setup().await?.keep_months.ok_or_else(|| {
            AppError::conflict("the workspace has not said how long it keeps people")
        })?;
        r.workspace()
            .idle_people(keep_since(months, ctx.now), FORGET_AT_ONCE)
            .await?
    };
    for person in people {
        erasure::erase(d, ctx, person, EraseInput { confirm: true }).await?;
    }
    get(d, ctx).await
}

// ---------------------------------------------------------------------------------------------
// The daily look
// ---------------------------------------------------------------------------------------------

/// What the people who run the workspace should know: `(kind, data)` for `results::watch`.
pub(crate) async fn findings(
    d: &Deps,
    r: &mut dyn TenantRepos,
    ws: WorkspaceId,
    now: OffsetDateTime,
) -> Result<Vec<(&'static str, Value)>, AppError> {
    let ctx = Ctx {
        workspace_id: ws,
        actor: Actor::System {
            component: "setup".into(),
        },
        permissions: [Permission::WorkspaceRead].into(),
        role_key: None,
        now,
        agent_connection_id: None,
    };
    let Whole { state, out } = read(d, r, &ctx).await?;
    let mut found = Vec::new();
    // While the first days run, the plan asks for the second manager itself.
    let late: Vec<&str> = out.steps.iter().filter(|s| s.late).map(|s| s.key).collect();
    if !late.is_empty()
        && out
            .started_on
            .is_some_and(|d| now.date() - d < Duration::days(60))
    {
        found.push(("setup_late", json!({ "steps": late })));
    } else if out.managers == 1 {
        found.push(("one_manager", json!({})));
    }
    if out.access_due <= now {
        let idle = out.agent_keys.iter().filter(|k| k.idle).count();
        found.push(("access_review", json!({ "idle": idle })));
    }
    let due: Vec<&DataRequest> = state
        .requests
        .iter()
        .filter(|q| q.closed_at.is_none() && q.due - now <= REQUEST_WARNS)
        .collect();
    if let Some(first) = due.iter().map(|q| q.due).min() {
        found.push((
            "data_request_due",
            json!({ "requests": due.len(), "due": first.date().to_string() }),
        ));
    }
    if out.past_keep > 0 {
        found.push(("keep_past", json!({ "people": out.past_keep })));
    }
    Ok(found)
}

/// The accounts whose connection stopped, of every kind: what comes in and goes out through them
/// waits until a person signs in again.
pub(crate) fn broken(capabilities: &[Capability]) -> BTreeMap<String, &Capability> {
    capabilities
        .iter()
        .filter(|c| {
            c.status != StoredStatus::Retired && c.connector_public["reconnect_required"] == true
        })
        .map(|c| (format!("reconnect:{}", c.id), c))
        .collect()
}
