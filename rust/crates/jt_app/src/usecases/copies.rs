//! A module any number of times in one business (docs/adr/0007, issue #780).
//!
//! A **copy** is one more installation of a module, closed off from the others: its own records,
//! its own people and accounts, its own rules, its own name. It is a **room**, a workspace of its
//! own under the business's ([`Room`]), so every rule that keeps two businesses apart (row level
//! security, the tenant transaction, the jobs' sweep) keeps two installations apart, for every
//! module there is and every one still to come. Nothing in a module's code knows it runs in a copy.
//!
//! The business's people, roles, keys and agents work in its rooms with what they hold at home; a
//! room reads them and can change none (`home_of` in migration 0110). What runs the business itself
//! (the team, keys, billing, adding modules) is done at home ([`allowed`]).
//!
//! A copy is addressed by its id: its own MCP address is `/mcp/m/<id>`, and
//! `jeeta_modules_copy_do` reaches it from the business's. Taken away, nothing runs in it any more
//! and it can be put back for [`KEPT`].

use jt_tenancy::{Permission, UserId, WorkspaceId, WorkspaceStatus};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Duration, OffsetDateTime};

use super::auth::Principal;
use super::{Deps, invalid, knowledge, ledger_entry, modules, seats};
use crate::catalog::{Risk, UseCase};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::{MembershipView, Room, TenantRepos, WorkspaceRow};

/// The longest name of a copy, in characters.
pub const NAME_MAX: usize = 60;
/// How many copies [`list`] answers at once.
pub const PAGE: u32 = 50;
/// How many copies one business opens in an hour. There is no limit on how many it has: this one
/// keeps a run gone wrong from opening them without end.
pub const OPENED_AN_HOUR: i64 = 120;
/// How long a copy taken away can be put back, with everything in it.
pub const KEPT: Duration = Duration::days(30);

/// Opens a copy of `module_id`, or gives the copy `copy_id` another name.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveInput {
    /// The copy to rename; left out: a new one.
    #[serde(default)]
    pub copy_id: Option<String>,
    /// What the business calls it, unlike any other copy of the module.
    pub name: String,
    /// What the copy's customers are told the business is called. Left out: a new copy says the
    /// business's own name, another one keeps what it says.
    #[serde(default)]
    pub business_name: Option<String>,
}

/// Which copies to list.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListInput {
    #[serde(default)]
    pub module_id: Option<String>,
    /// The last page's `next`.
    #[serde(default)]
    pub after: Option<String>,
}

/// Puts a copy back, under another name when its own is taken.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestoreInput {
    #[serde(default)]
    pub name: Option<String>,
}

/// One copy of a module.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CopyOut {
    pub copy_id: String,
    pub module_id: String,
    pub name: String,
    /// What its customers are told the business is called.
    pub business_name: String,
    /// What follows the business's MCP address to reach this copy alone.
    pub address: String,
    /// The workspace the copy is: what a browser tab names to stand in it.
    pub workspace_id: WorkspaceId,
    #[serde(with = "time::serde::rfc3339")]
    pub opened_at: OffsetDateTime,
    /// Since when it is taken away; nothing runs in it.
    #[serde(
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub closed_at: Option<OffsetDateTime>,
    /// Until when a copy taken away can be put back.
    #[serde(
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub kept_until: Option<OffsetDateTime>,
}

/// A page of copies.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CopiesOut {
    pub copies: Vec<CopyOut>,
    /// Give it as `after` to read on; absent on the last page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
}

fn out(row: &WorkspaceRow) -> Result<CopyOut, AppError> {
    let room = room_of(row)?;
    Ok(CopyOut {
        copy_id: row.slug.clone(),
        module_id: room.module_id.clone(),
        name: row.name.clone(),
        business_name: room.business_name.clone(),
        address: format!("/m/{}", row.slug),
        workspace_id: row.id,
        opened_at: row.created_at,
        closed_at: room.closed_at,
        kept_until: room.closed_at.map(|at| at + KEPT),
    })
}

fn room_of(row: &WorkspaceRow) -> Result<&Room, AppError> {
    row.room
        .as_ref()
        .ok_or_else(|| AppError::internal("a copy is a room"))
}

/// The copies of one module or of all, oldest first; those taken away are among them until they
/// are deleted.
pub async fn list(deps: &Deps, ctx: &Ctx, input: ListInput) -> Result<CopiesOut, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let after = match &input.after {
        None => None,
        Some(id) => Some(found(r.as_mut(), id).await?.id),
    };
    let mut rows = r
        .workspace()
        .rooms(input.module_id.as_deref(), after, PAGE + 1)
        .await?;
    let more = rows.len() > PAGE as usize;
    rows.truncate(PAGE as usize);
    Ok(CopiesOut {
        next: rows.last().filter(|_| more).map(|w| w.slug.clone()),
        copies: rows.iter().map(out).collect::<Result<_, _>>()?,
    })
}

/// Opens one more copy of the installed module `module`, empty, or renames the one named.
pub async fn save(
    deps: &Deps,
    ctx: &Ctx,
    module: &str,
    input: SaveInput,
) -> Result<CopyOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let name = named("name", &input.name)?;
    let said = match &input.business_name {
        Some(said) => Some(named("business_name", said)?),
        None => None,
    };
    // Held until the copy stands, so that the business is not stopped behind its back.
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let business = r.workspace().lock().await?;
    if business.room.is_some() {
        return Err(at_home());
    }
    if let Some(id) = &input.copy_id {
        let mut row = found(r.as_mut(), id).await?;
        let room = room_of(&row)?;
        if room.module_id != module {
            return Err(no_such_copy(id));
        }
        still_here(&row)?;
        let before = row.clone();
        row.name = name;
        if let (Some(room), Some(said)) = (row.room.as_mut(), said) {
            room.business_name = said;
        }
        if row != before {
            store(deps, &row).await?;
            note(r.as_mut(), ctx, "modules.copy_renamed", &row).await?;
            r.commit().await?;
        }
        return out(&row);
    }
    let registry = modules::load(r.as_mut()).await?;
    let blueprint = registry.installed(module)?.blueprint.clone();
    if !blueprint.builtin {
        let held = deps.own_code.held(ctx.workspace_id).await?;
        if held.modules.iter().any(|m| m.key == module) {
            return Err(AppError {
                details: json!({
                    "reason": "module_has_code", "module_id": module,
                    "next": "jeeta_modules_install adds a module of your own without code, which can be copied",
                }),
                ..AppError::conflict("a module with code of its own cannot be copied yet")
            });
        }
    }
    let lately = ctx.now - Duration::hours(1);
    if r.workspace().rooms_opened_since(lately).await? >= OPENED_AN_HOUR {
        return Err(AppError {
            details: json!({
                "reason": "too_many_at_once", "an_hour": OPENED_AN_HOUR,
                "next": "open the rest in an hour",
            }),
            ..AppError::conflict("many copies were opened in the last hour: go on later")
        });
    }
    let id = WorkspaceId::new_v7();
    let stem: String = module.chars().take(40).collect();
    // The random end of the id tells two copies apart; the time it begins with does not.
    let end = id.as_uuid().simple().to_string().split_off(20);
    let row = WorkspaceRow {
        id,
        name,
        slug: format!("{stem}-copy-{end}"),
        status: business.status,
        created_at: ctx.now,
        room: Some(Room {
            parent_id: ctx.workspace_id,
            module_id: module.to_owned(),
            business_name: said.unwrap_or(business.name),
            closed_at: None,
        }),
    };
    let timezone = r.studio_posts().posting_settings().await?.tz;
    let inside = at(ctx, &row);
    {
        let mut room = deps.uow.tenant(row.id).await?;
        room.workspace()
            .save_room(&row)
            .await
            .map_err(|e| name_taken(e, &row.name))?;
        room.lost_reasons().initialize().await?;
        let alone = registry.with_only(blueprint)?;
        modules::save(room.as_mut(), &inside, &alone, "modules.installed", module).await?;
        let mut settings = room.studio_posts().posting_settings().await?;
        settings.tz = timezone;
        room.studio_posts().save_posting_settings(settings).await?;
        room.commit().await?;
    }
    note(r.as_mut(), ctx, "modules.copied", &row).await?;
    r.commit().await?;
    if let Err(e) = knowledge::settle::ready(deps, &inside).await {
        // The daily settling does it for every workspace that has none.
        tracing::warn!(
            code = e.code.as_str(),
            "a copy's knowledge base is not settled yet"
        );
    }
    out(&row)
}

/// Takes a copy away: nothing runs in it from now on, a post planned in it included.
pub async fn remove(deps: &Deps, ctx: &Ctx, copy: &str) -> Result<CopyOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.workspace().lock().await?;
    let mut row = found(r.as_mut(), copy).await?;
    if room_of(&row)?.closed_at.is_some() {
        return out(&row);
    }
    row.status = WorkspaceStatus::Suspended;
    if let Some(room) = row.room.as_mut() {
        room.closed_at = Some(ctx.now);
    }
    store(deps, &row).await?;
    note(r.as_mut(), ctx, "modules.copy_removed", &row).await?;
    r.commit().await?;
    out(&row)
}

/// Puts a copy taken away back, with everything in it.
pub async fn restore(
    deps: &Deps,
    ctx: &Ctx,
    copy: &str,
    input: RestoreInput,
) -> Result<CopyOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let business = r.workspace().lock().await?;
    let mut row = found(r.as_mut(), copy).await?;
    let Some(closed) = room_of(&row)?.closed_at else {
        return out(&row);
    };
    if closed + KEPT <= ctx.now {
        return Err(AppError::not_found_with(
            "this copy was kept for 30 days and is gone",
            json!({
                "reason": "copy_expired", "copy_id": copy,
                "next": "jeeta_modules_copy_save opens a new one",
            }),
        ));
    }
    if let Some(new) = &input.name {
        row.name = named("name", new)?;
    }
    row.status = business.status;
    if let Some(room) = row.room.as_mut() {
        room.closed_at = None;
    }
    store(deps, &row).await?;
    note(r.as_mut(), ctx, "modules.copy_restored", &row).await?;
    r.commit().await?;
    out(&row)
}

/// The open copy `id` of the business `home`. `None` when it has no copy of that id: `id` may be a
/// module's own. `NOT_FOUND` (`copy_taken_away`) for one taken away.
pub async fn entered(
    deps: &Deps,
    home: WorkspaceId,
    id: &str,
) -> Result<Option<WorkspaceRow>, AppError> {
    let found = deps.uow.tenant(home).await?.workspace().room(id).await?;
    if let Some(row) = &found {
        still_here(row)?;
    }
    Ok(found)
}

/// `ctx` inside the copy `row`.
pub fn at(ctx: &Ctx, row: &WorkspaceRow) -> Ctx {
    Ctx {
        workspace_id: row.id,
        ..ctx.clone()
    }
}

/// The person's place in `ws`: their membership there or, in a copy, the one in its business,
/// reading as the copy's. `None` when they are in neither, or the copy is taken away.
pub async fn membership_in(
    deps: &Deps,
    theirs: &[MembershipView],
    ws: WorkspaceId,
) -> Result<Option<MembershipView>, AppError> {
    if let Some(m) = theirs.iter().find(|m| m.workspace_id == ws) {
        return Ok(Some(m.clone()));
    }
    let row = match deps.uow.tenant(ws).await?.workspace().get().await {
        Ok(row) => row,
        Err(e) if e.code == ErrorCode::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let Some(room) = row.room.as_ref().filter(|r| r.closed_at.is_none()) else {
        return Ok(None);
    };
    let at_home = theirs.iter().find(|m| m.workspace_id == room.parent_id);
    Ok(at_home.map(|m| MembershipView {
        workspace_id: row.id,
        workspace_name: row.name.clone(),
        workspace_slug: row.slug.clone(),
        workspace_status: row.status,
        copy_of: Some(room.module_id.clone()),
        ..m.clone()
    }))
}

/// [`membership_in`] of `user`, read from the store.
pub(crate) async fn membership_of(
    deps: &Deps,
    user: UserId,
    ws: WorkspaceId,
) -> Result<Option<MembershipView>, AppError> {
    let theirs = deps.uow.user().await?.memberships_of_user(user).await?;
    membership_in(deps, &theirs, ws).await
}

/// Puts `principal` in the workspace `ws`, one of theirs or a copy in one of theirs; in none when
/// it is neither.
pub async fn stand_in(
    deps: &Deps,
    principal: &mut Principal,
    ws: WorkspaceId,
) -> Result<(), AppError> {
    let place = membership_in(deps, &principal.memberships, ws).await?;
    principal.current_workspace = place.as_ref().map(|m| m.workspace_id);
    if let Some(m) = place
        && !principal.memberships.iter().any(|x| x.workspace_id == ws)
    {
        principal.memberships.push(m);
    }
    Ok(())
}

/// `principal` where a request naming `named` is answered: in the copy it is, when it is one the
/// person can stand in, else in `standing`, where they are.
pub(crate) async fn where_named(
    deps: &Deps,
    principal: &Principal,
    standing: WorkspaceId,
    named: WorkspaceId,
) -> Result<(WorkspaceId, Principal), AppError> {
    let mut principal = principal.clone();
    if named != standing {
        let place = membership_in(deps, &principal.memberships, named).await?;
        if place.is_some_and(|m| m.copy_of.is_some()) {
            stand_in(deps, &mut principal, named).await?;
            return Ok((named, principal));
        }
    }
    Ok((standing, principal))
}

/// What sets a copy up and keeps it in order, beside the module's own work: its knowledge base, its
/// accounts, its lines, its settings, its snapshots and its ledger. A trailing `*` stands for the
/// rest of the name.
const SETS_UP: &[&str] = &[
    "jeeta_modules_update",
    "jeeta_modules_fields_save",
    "jeeta_modules_versions",
    "jeeta_modules_snapshot*",
    "jeeta_strategy_*",
    "jeeta_studio_brand_*",
    "jeeta_connector_*",
    "jeeta_capability_*",
    "jeeta_budget_*",
    "jeeta_ledger_list",
    "jeeta_flow_wire",
    "jeeta_flow_port_set",
    "jeeta_flow_topic_save",
    "jeeta_flow_view_save",
];
/// Shared tools that are about the business or the agent itself, not about a module's work.
const AT_HOME: &[&str] = &[
    "jeeta_agent_whoami",
    "jeeta_workspace_setup",
    "jeeta_workspace_request_open",
    "jeeta_work_set_checkin_interval",
    "jeeta_code_list",
    "jeeta_code_run",
    "jeeta_code_screen",
];
/// The panel's steps taken in a copy beside those of the module's own areas, by area or by name.
const STEPS: &[&str] = &[
    "strategy",
    "knowledge",
    "connector",
    "capability",
    "capabilities",
    "budget",
    "ledger",
    "modules.version_set",
    "modules.put_back",
    "modules.records_read",
];

/// The catalog name of `name` in a copy of `module`, when it is done there; `None` for what runs the
/// business itself and for other modules' work.
pub fn allowed(module: &str, name: &str) -> Option<&'static str> {
    if let Some(t) = seats::on_module(module, name) {
        return (!AT_HOME.contains(&t)).then_some(t);
    }
    let t = seats::canonical(name)?;
    sets_up(t).then_some(t)
}

/// Whether the tool `name` sets a copy up, whatever its module.
fn sets_up(name: &str) -> bool {
    SETS_UP.iter().any(|p| match p.strip_suffix('*') {
        Some(stem) => name.starts_with(stem),
        None => *p == name,
    })
}

/// Whether the panel's step `id` is taken in a copy of `module`.
pub fn step_allowed(module: &str, id: &str) -> bool {
    let area = id.split('.').next().unwrap_or_default();
    STEPS.iter().any(|s| *s == id || *s == area) || seats::step_on_module(module, id)
}

/// Whether a panel request for `uc` is served to a person standing in a copy of `module`: whatever
/// only reads, what is theirs rather than the business's (signing out, going back to the business),
/// and the work [`allowed`] and [`step_allowed`] give an agent there.
pub fn served(module: &str, uc: &UseCase) -> bool {
    uc.risk == Risk::Read
        || uc.id.starts_with("auth.")
        || uc.id == "workspace.switch"
        || step_allowed(module, uc.id)
        || uc.mcp_tool.is_some_and(|t| allowed(module, t).is_some())
}

async fn found(r: &mut dyn TenantRepos, id: &str) -> Result<WorkspaceRow, AppError> {
    let row = r.workspace().room(id).await?;
    row.ok_or_else(|| no_such_copy(id))
}

fn no_such_copy(id: &str) -> AppError {
    AppError::not_found_with(
        "no such copy",
        json!({ "copy_id": id, "next": "jeeta_modules_copies lists the copies there are" }),
    )
}

fn still_here(row: &WorkspaceRow) -> Result<(), AppError> {
    if room_of(row)?.closed_at.is_none() {
        return Ok(());
    }
    Err(AppError::not_found_with(
        "this copy was taken away",
        json!({
            "reason": "copy_taken_away", "copy_id": row.slug,
            "next": "jeeta_modules_copy_restore puts it back",
        }),
    ))
}

/// `CONFLICT` (`at_home`): a copy has no copies and runs nothing of the business.
pub fn at_home() -> AppError {
    AppError {
        details: json!({
            "reason": "at_home", "next": "do this on the business's own MCP address",
        }),
        ..AppError::conflict("this is done in the business, not in one of its copies")
    }
}

fn named(field: &str, given: &str) -> Result<String, AppError> {
    let name = given.trim();
    let fits = (1..=NAME_MAX).contains(&name.chars().count());
    if !fits || name.chars().any(char::is_control) {
        return Err(invalid(field, "a name is 1 to 60 characters"));
    }
    Ok(name.to_owned())
}

fn name_taken(e: AppError, name: &str) -> AppError {
    if e.code != ErrorCode::Conflict || e.details.get("reason").is_some() {
        return e;
    }
    AppError {
        details: json!({
            "reason": "name_taken", "name": name, "next": "give it another name",
        }),
        ..AppError::conflict("another copy of this module has this name")
    }
}

/// Stores what changed of the room `row`, from inside it.
async fn store(deps: &Deps, row: &WorkspaceRow) -> Result<(), AppError> {
    let mut room = deps.uow.tenant(row.id).await?;
    let saved = room.workspace().save_room(row).await;
    saved.map_err(|e| name_taken(e, &row.name))?;
    room.commit().await
}

/// A line in the business's own ledger.
async fn note(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    action: &str,
    row: &WorkspaceRow,
) -> Result<(), AppError> {
    let payload = json!({ "module_id": room_of(row)?.module_id, "name": row.name });
    r.ledger()
        .append(ledger_entry(
            ctx,
            action,
            "module_copy",
            &row.slug,
            payload,
        )?)
        .await?;
    Ok(())
}
