//! A module standing a second time in one workspace: a copy. It has its own name, note, goal,
//! owner, agents and accounts; what the business uses it for (a brand, a branch, a country) is in
//! its name only.
//!
//! - **Accounts decide.** An account stands in at most one copy ([`ModuleConfig::capability_ids`]);
//!   one in no copy is the module's own. A post, its plan and its numbers belong to the account
//!   they are on, so nothing says a second time whose they are, and moving an account moves them.
//! - **A material has no account**, so it says itself where it may go out
//!   ([`jt_studio::Material::kept_for`]); one that says nothing goes out anywhere, and so does one
//!   kept for a copy that is gone. `Keeping` is the one place that is asked: planning, the time
//!   check and publishing answer alike.
//! - **A copy is its module everywhere else**: its tools, steps, lines on the map, permissions and
//!   counters are the module's ([`module_of`]), and it stops while the module is removed.
use super::content::studio::renders;
use super::modules::{self, Keep, ModuleConfig, ModulesOut, Registry, WorkspaceModule};
use super::seats;
use super::studio::chain::ORGANIC_KINDS;
use super::work::{WorkItem, WorkKind};
use super::{Deps, social};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::studio::ApprovalTarget;
use jt_capability::CapabilityId;
use jt_studio::{Material, MaterialId, SlotId};
use jt_tenancy::{Permission, WorkspaceId};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};

/// The modules that can stand more than once.
pub const COPYABLE: &[&str] = &[modules::SOCIAL];
/// At most this many copies in a workspace.
pub const MAX_COPIES: usize = 20;
const MAX_NAME_CHARS: usize = 60;
/// Between the module's id and the copy's own part in a copy's id.
const MARK: &str = "-copy-";

/// A second installation of module `of`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleCopy {
    pub id: String,
    pub of: String,
    pub name: String,
    pub config: ModuleConfig,
    pub revision: u32,
}

/// The module `id` names: itself, or the one it is a copy of.
pub fn module_of(id: &str) -> &str {
    match id.split_once(MARK) {
        Some((of, _)) if COPYABLE.contains(&of) => of,
        _ => id,
    }
}

/// Whether `id` has a copy's shape.
pub fn is_copy(id: &str) -> bool {
    module_of(id) != id
}

impl Registry {
    fn copy(&self, id: &str) -> Option<&ModuleCopy> {
        self.copies.iter().find(|c| c.id == id)
    }

    /// The installed module `id`; a copy is its module with the copy's name and configuration.
    pub(crate) fn standing(&self, id: &str) -> Option<WorkspaceModule> {
        let of = module_of(id);
        let mut m = self
            .modules
            .iter()
            .find(|m| m.installed && m.blueprint.id == of)?
            .clone();
        if of != id {
            let copy = self.copy(id)?;
            m.blueprint.name.clone_from(&copy.name);
            m.config = copy.config.clone();
            m.revision = copy.revision;
        }
        Some(m)
    }

    /// Every installed module and copy, by the id it is addressed with.
    pub(crate) fn all_standing(&self) -> Vec<(String, WorkspaceModule)> {
        self.modules
            .iter()
            .map(|m| &m.blueprint.id)
            .chain(self.copies.iter().map(|c| &c.id))
            .filter_map(|id| Some((id.clone(), self.standing(id)?)))
            .collect()
    }

    /// Lets whoever sits on a copy count as sitting on its module, where somebody does: an agent
    /// of the second calendar works calendars.
    pub(crate) fn seat_copies_on_modules(&mut self) {
        for c in &self.copies {
            let of = self.modules.iter_mut().find(|m| m.blueprint.id == c.of);
            if let Some(m) = of.filter(|m| seats::has_seats(m)) {
                m.config.agent_ids.extend(c.config.agent_ids.iter());
                m.config.seat.extend(c.config.seat.iter().cloned());
            }
        }
    }

    /// The copy account `id` stands in, or the module it is the own account of.
    fn place(&self, id: CapabilityId) -> &str {
        self.copies
            .iter()
            .find(|c| c.config.capability_ids.contains(&id))
            .map_or(modules::SOCIAL, |c| &c.id)
    }

    /// `id` as a person knows it.
    fn name(&self, id: &str) -> String {
        let own = self.modules.iter().find(|m| m.blueprint.id == id);
        self.copy(id)
            .map(|c| &c.name)
            .or(own.map(|m| &m.blueprint.name))
            .map_or_else(|| id.to_owned(), Clone::clone)
    }
}

fn no_copy() -> AppError {
    AppError::not_found("no such copy: jeeta_modules_list names them in copies")
}

fn refused(field: &str, reason: &str, message: impl Into<String>) -> AppError {
    AppError::validation(message, json!({"field": field, "reason": reason}))
}

/// A read of every calendar's records or of one's.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopeInput {
    #[serde(default)]
    pub module_id: Option<String>,
}

/// `module_id` as the reads that take it describe it.
pub fn scope_schema() -> Value {
    json!({"type":["string","null"],"maxLength":64,"description":"Where several calendars stand \
        here: the one to read, a copy's id (jeeta_modules_list, copies) or social for the \
        calendar itself. Left out: all of them together."})
}

/// The accounts a read is about: every one, or those of one copy (or of the module itself).
pub(crate) struct Scope {
    registry: Option<Registry>,
    of: String,
}

impl Scope {
    /// `module_id` as a read takes it; none reads every account.
    pub(crate) async fn read(
        r: &mut dyn TenantRepos,
        module_id: Option<&str>,
    ) -> Result<Scope, AppError> {
        let Some(id) = module_id else {
            return Ok(Scope {
                registry: None,
                of: String::new(),
            });
        };
        let registry = modules::load(r).await?;
        if id != modules::SOCIAL && registry.copy(id).is_none() {
            return Err(unknown_calendar("module_id"));
        }
        Ok(Scope {
            registry: Some(registry),
            of: id.to_owned(),
        })
    }

    pub(crate) fn has(&self, account: CapabilityId) -> bool {
        self.registry
            .as_ref()
            .is_none_or(|r| r.place(account) == self.of)
    }
}

/// The refusal of a calendar that does not stand here, named in `field`.
fn unknown_calendar(field: &str) -> AppError {
    refused(
        field,
        "unknown_copy",
        "no such calendar here: jeeta_modules_list names them in copies",
    )
}

/// Where a material may not go out ([`Keeping::elsewhere`]).
pub(crate) const KEPT_ELSEWHERE: &str = "material_kept_elsewhere";

/// The materials kept for one calendar, those made of them included, read once.
pub(crate) struct Keeping {
    registry: Registry,
    kept: BTreeMap<MaterialId, BTreeSet<String>>,
    /// The accounts a calendar can hold; a kept material may go out on any other (an ad account).
    accounts: BTreeSet<CapabilityId>,
}

impl Keeping {
    pub(crate) async fn load(r: &mut dyn TenantRepos) -> Result<Keeping, AppError> {
        let registry = modules::load(r).await?;
        let mut kept: BTreeMap<MaterialId, BTreeSet<String>> = BTreeMap::new();
        // One calendar: there is no elsewhere.
        if registry.copies.is_empty() {
            return Ok(Keeping {
                registry,
                kept,
                accounts: BTreeSet::new(),
            });
        }
        let materials = r.studio_materials().list_materials().await?;
        let mut cuts: Vec<&Material> = Vec::new();
        let mut made: Vec<(MaterialId, Vec<MaterialId>)> = Vec::new();
        for m in &materials {
            if let Some(id) = &m.kept_for
                && (id == modules::SOCIAL || registry.copy(id).is_some())
            {
                kept.entry(m.id).or_default().insert(id.clone());
            }
            if let Some(c) = &m.composition {
                made.push((m.id, c.sources.clone()));
            }
            if m.erased_at.is_none() && renders::render_of(m).is_some() {
                cuts.push(m);
            }
        }
        if kept.is_empty() {
            return Ok(Keeping {
                registry,
                kept,
                accounts: BTreeSet::new(),
            });
        }
        for row in r.studio_productions().list_productions().await? {
            if let Some(output) = row.production.output_material_id {
                let sources = row.production.sources.iter().map(|s| s.material_id);
                made.push((output, sources.collect()));
            }
        }
        spread(&mut kept, &made);
        // A cut goes out with the cover its edit chose, which is not among what it was made of.
        // Only an edit that names a kept material is read whole.
        let mut named: BTreeMap<_, bool> = BTreeMap::new();
        for cut in cuts {
            let Some(edit) = renders::render_of(cut).map(|s| s.edit_id) else {
                continue;
            };
            let names_kept = match named.entry(edit) {
                Entry::Occupied(e) => *e.get(),
                Entry::Vacant(e) => {
                    let text = match r.studio_edits().edit(edit).await? {
                        Some(x) => json!(x.document).to_string(),
                        None => String::new(),
                    };
                    *e.insert(kept.keys().any(|id| text.contains(&id.0.to_string())))
                }
            };
            if names_kept
                && let Some(renders::Cover::Picture(cover, _)) = renders::cover_of(r, cut).await?
                && kept.contains_key(&cover)
            {
                made.push((cut.id, vec![cover]));
            }
        }
        spread(&mut kept, &made);
        let capabilities = r.capabilities().list(Default::default()).await?;
        let accounts = capabilities
            .into_iter()
            .filter(|c| ORGANIC_KINDS.contains(&c.kind_key.as_str()))
            .map(|c| c.id)
            .collect();
        Ok(Keeping {
            registry,
            kept,
            accounts,
        })
    }

    /// The calendar `material` is kept for, when `account` stands in another one.
    fn elsewhere_id(&self, material: MaterialId, place: &str) -> Option<&str> {
        self.kept
            .get(&material)?
            .iter()
            .find(|id| *id != place)
            .map(String::as_str)
    }

    /// The first of `materials` that may not go out on `account`: kept for another calendar.
    pub(crate) fn elsewhere(
        &self,
        materials: impl IntoIterator<Item = MaterialId>,
        account: CapabilityId,
    ) -> Option<Elsewhere> {
        if !self.accounts.contains(&account) {
            return None;
        }
        let place = self.registry.place(account);
        materials.into_iter().find_map(|material_id| {
            let id = self.elsewhere_id(material_id, place)?;
            Some(Elsewhere {
                material_id,
                kept_for: id.to_owned(),
                kept_for_name: self.registry.name(id),
            })
        })
    }

    /// Whether `material` may go out in the calendar `id`.
    pub(crate) fn fits(&self, material: MaterialId, id: &str) -> bool {
        self.elsewhere_id(material, id).is_none()
    }
}

/// Keeps what was made of a kept material with it, and what was made of that.
fn spread(
    kept: &mut BTreeMap<MaterialId, BTreeSet<String>>,
    made: &[(MaterialId, Vec<MaterialId>)],
) {
    let mut grew = true;
    while grew {
        grew = false;
        for (output, sources) in made {
            let from: BTreeSet<String> = sources
                .iter()
                .filter_map(|s| kept.get(s))
                .flatten()
                .cloned()
                .collect();
            if !from.is_empty() {
                let held = kept.entry(*output).or_default();
                let before = held.len();
                held.extend(from);
                grew |= held.len() > before;
            }
        }
    }
}

/// A material and the calendar it is kept for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Elsewhere {
    pub material_id: MaterialId,
    pub kept_for: String,
    pub kept_for_name: String,
}

impl Elsewhere {
    pub(crate) fn error(&self) -> AppError {
        AppError::conflict_with(
            format!(
                "this file is kept for {}: show another one, or let it go out elsewhere too \
                 (jeeta_studio_material_tag, kept_for)",
                self.kept_for_name
            ),
            json!({"reason": KEPT_ELSEWHERE, "material_id": self.material_id,
                "kept_for": self.kept_for, "kept_for_name": self.kept_for_name}),
        )
    }
}

/// `kept_for` as a material may carry it: a calendar that stands here; empty lets it go out
/// anywhere again.
pub(crate) async fn keepable(
    r: &mut dyn TenantRepos,
    m: &Material,
    kept_for: Option<String>,
) -> Result<Option<String>, AppError> {
    let wanted = kept_for
        .map(|id| id.trim().to_owned())
        .filter(|id| !id.is_empty());
    if wanted == m.kept_for {
        return Ok(wanted);
    }
    if let Some(id) = &wanted
        && id != modules::SOCIAL
        && modules::load(r).await?.copy(id).is_none()
    {
        return Err(unknown_calendar("kept_for"));
    }
    Ok(wanted)
}

/// `modules.copy_save`'s input: a new copy, or (with `copy_id` and its `revision`) the changed one.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveInput {
    #[serde(default)]
    pub copy_id: Option<String>,
    /// The copy's revision as it was read; needed with `copy_id`.
    #[serde(default)]
    pub revision: Option<u32>,
    pub name: String,
    pub config: ModuleConfig,
}

/// Adds a copy of module `of`, or changes one. Needs `capabilities.manage`, as a module's own
/// configuration does. An account that stands in another copy is refused by its name.
pub async fn save(
    deps: &Deps,
    ctx: &Ctx,
    of: &str,
    input: SaveInput,
    keep: Keep,
) -> Result<ModulesOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    if !COPYABLE.contains(&of) {
        return Err(AppError::conflict_with(
            "this module cannot stand twice in one workspace yet",
            json!({"reason": "module_not_copyable", "module_id": of, "copyable": COPYABLE}),
        ));
    }
    let name = input.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS || name.contains(char::is_control) {
        return Err(refused("name", "invalid", "a name of 1 to 60 characters"));
    }
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let mut r = modules::load(repos.as_mut()).await?;
    if r.standing(of).is_none() {
        return Err(AppError::module_not_installed(of));
    }
    let at = match &input.copy_id {
        None => None,
        Some(id) => Some(
            r.copies
                .iter()
                .position(|c| c.id == *id && c.of == of)
                .ok_or_else(no_copy)?,
        ),
    };
    if let Some(i) = at
        && input.revision != Some(r.copies[i].revision)
    {
        return Err(AppError::conflict("module changed; reload before saving"));
    }
    if at.is_none() && r.copies.len() >= MAX_COPIES {
        return Err(refused(
            "name",
            "too_many",
            "20 copies stand here, the most there may be: remove one first",
        ));
    }
    let taken = |n: &str| n.to_lowercase() == name.to_lowercase();
    if r.modules
        .iter()
        .any(|m| m.blueprint.id == of && taken(&m.blueprint.name))
        || r.copies
            .iter()
            .enumerate()
            .any(|(i, c)| Some(i) != at && taken(&c.name))
    {
        return Err(refused(
            "name",
            "name_taken",
            "another one here has this name: give this one its own",
        ));
    }
    let before = at.map(|i| r.copies[i].config.clone()).unwrap_or_default();
    let mut config = modules::settle_config(repos.as_mut(), &before, input.config, keep).await?;
    for id in &config.capability_ids {
        let organic = repos
            .capabilities()
            .find(*id)
            .await?
            .is_some_and(|c| ORGANIC_KINDS.contains(&c.kind_key.as_str()));
        if !organic {
            return Err(AppError::validation(
                "a calendar holds social accounts only (jeeta_social_accounts_list)",
                json!({"field":"capability_ids","reason":"not_a_social_account","capability_id":id}),
            ));
        }
        let other = r
            .copies
            .iter()
            .enumerate()
            .find(|(i, c)| Some(*i) != at && c.config.capability_ids.contains(id));
        if let Some((_, c)) = other {
            return Err(AppError::conflict_with(
                format!("this account stands in {}: take it out there first", c.name),
                json!({"reason":"account_in_another_copy","capability_id":id,"copy_id":c.id,"name":c.name}),
            ));
        }
    }
    // The agents of a copy sit on it from the moment they connect, which their key says.
    config.seat = Vec::new();
    for id in &config.agent_ids {
        if let Some(a) = repos.agent_connections().find(*id).await? {
            let holder = seats::agent_holder(a.api_key_id);
            if !config.seat.contains(&holder) {
                config.seat.push(holder);
            }
        }
    }
    let id = match at {
        Some(i) => {
            let c = &mut r.copies[i];
            if c.name != name || c.config != config {
                c.name = name;
                c.config = config;
                c.revision += 1;
            }
            c.id.clone()
        }
        None => {
            let own = deps.ids.uuid().simple().to_string();
            // The last part of a time-ordered id is its random one.
            let id = format!("{of}{MARK}{}", &own[own.len() - 8..]);
            r.copies.push(ModuleCopy {
                id: id.clone(),
                of: of.to_owned(),
                name,
                config,
                revision: 1,
            });
            id
        }
    };
    let action = if at.is_some() {
        "modules.copy_changed"
    } else {
        "modules.copied"
    };
    modules::save(repos.as_mut(), ctx, &r, action, &id).await?;
    let out = modules::answer(repos.as_mut(), r).await?;
    repos.commit().await?;
    Ok(out)
}

/// Takes copy `id` away: its accounts, with everything on them, are the module's own again and the
/// materials kept for it go out anywhere. No post is touched; what is planned goes out.
pub async fn remove(deps: &Deps, ctx: &Ctx, id: &str) -> Result<ModulesOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    repos.workspace().lock().await?;
    let mut r = modules::load(repos.as_mut()).await?;
    let before = r.copies.len();
    r.copies.retain(|c| c.id != id);
    if r.copies.len() == before {
        return Err(no_copy());
    }
    modules::save(repos.as_mut(), ctx, &r, "modules.copy_removed", id).await?;
    let out = modules::answer(repos.as_mut(), r).await?;
    repos.commit().await?;
    Ok(out)
}

/// The account the post of slot `id` is on.
async fn account_of(r: &mut dyn TenantRepos, id: SlotId) -> Result<Option<CapabilityId>, AppError> {
    Ok(r.studio().get_slot(id).await?.map(|s| s.capability_id))
}

/// The slot a work item is about, when it is one post's.
fn slot_of(kind: &WorkKind) -> Option<SlotId> {
    match kind {
        WorkKind::StudioSlot { slot_id, .. } => Some(*slot_id),
        WorkKind::SocialFinalCheck(due) => Some(due.slot_id),
        WorkKind::StudioApproval {
            target: ApprovalTarget::Slot(id),
        } => Some(*id),
        _ => None,
    }
}

/// Which calendars' work an agent reads.
pub(crate) enum Reading<'a> {
    /// One calendar's alone: its own MCP address.
    At(&'a str),
    /// Those it sits on; one who sits on the module also has the copies nobody sits on, whose work
    /// would otherwise wait for ever.
    Seated(&'a [String]),
}

/// Takes out of `items` the posts of the calendars `who` does not read.
pub(crate) async fn narrow(
    deps: &Deps,
    r: &mut dyn TenantRepos,
    who: Reading<'_>,
    items: &mut Vec<WorkItem>,
    now: time::OffsetDateTime,
) -> Result<(), AppError> {
    let registry = modules::load(r).await?;
    if registry.copies.is_empty() {
        return Ok(());
    }
    let reads = |place: &str| match who {
        Reading::At(id) => id == place,
        Reading::Seated(seats) => {
            let on = |id: &str| seats.iter().any(|s| s == id);
            on(place)
                || (on(modules::SOCIAL)
                    && registry
                        .copy(place)
                        .is_some_and(|c| c.config.agent_ids.is_empty() && c.config.seat.is_empty()))
        }
    };
    match &who {
        Reading::At(id) if module_of(id) != modules::SOCIAL => return Ok(()),
        // Whoever sits elsewhere reads a post for that work, not as a calendar's.
        Reading::Seated(s) if !s.iter().any(|id| module_of(id) == modules::SOCIAL) => {
            return Ok(());
        }
        _ => {}
    }
    let mut requests: Option<Vec<jt_studio::PackageRequest>> = None;
    let mut waiting: Option<BTreeMap<uuid::Uuid, Vec<CapabilityId>>> = None;
    let mut out = Vec::with_capacity(items.len());
    for item in std::mem::take(items) {
        let mine = if let Some(id) = slot_of(&item.kind) {
            account_of(r, id)
                .await?
                .is_none_or(|a| reads(registry.place(a)))
        } else if let WorkKind::StudioPostRequest { post_request_id } = &item.kind {
            if requests.is_none() {
                requests = Some(r.studio_posts().list_package_requests().await?);
            }
            requests
                .iter()
                .flatten()
                .find(|q| q.id == *post_request_id)
                .and_then(|q| q.capability_id)
                .is_none_or(|a| reads(registry.place(a)))
        } else if let WorkKind::SocialSchedule { version_id, .. } = &item.kind {
            if waiting.is_none() {
                let packages = social::schedule::waiting(deps, r, now).await?;
                let versions = packages.into_iter().flat_map(|p| p.versions);
                waiting = Some(versions.map(|v| (v.version_id, v.accounts)).collect());
            }
            waiting
                .as_ref()
                .and_then(|w| w.get(version_id))
                .is_none_or(|a| a.is_empty() || a.iter().any(|a| reads(registry.place(*a))))
        } else {
            true
        };
        if mine {
            out.push(item);
        }
    }
    *items = out;
    Ok(())
}

/// The reads that take `module_id`: at a calendar's own address it is filled in.
const READS: &[&str] = &[
    "jeeta_social_accounts_list",
    "jeeta_social_versions_waiting",
    "jeeta_studio_posts_list",
    "jeeta_studio_materials_list",
    "jeeta_studio_pending",
    "jeeta_studio_overview",
];

/// The arguments of `tool` as it is run at the address `at`, or without one. A copy's records on
/// the map are its module's. At the address of one of several calendars a read is about that
/// calendar, and another's account or post is refused: whoever works there can neither see nor
/// touch the others by mistake.
pub async fn arguments_at(
    deps: &Deps,
    workspace: WorkspaceId,
    at: Option<&str>,
    tool: &str,
    mut arguments: Value,
) -> Result<Value, AppError> {
    if tool != "jeeta_flow_module_context"
        && seats::FOR_A_MODULE.contains(&tool)
        && let Some(id) = arguments["module_id"].as_str().filter(|id| is_copy(id))
    {
        arguments["module_id"] = json!(module_of(id));
    }
    let Some(at) = at.filter(|id| COPYABLE.contains(&module_of(id))) else {
        return Ok(arguments);
    };
    let mut repos = deps.uow.tenant(workspace).await?;
    let registry = modules::load(repos.as_mut()).await?;
    if registry.copies.is_empty() {
        return Ok(arguments);
    }
    let other = |place: &str| {
        AppError::conflict_with(
            format!(
                "this belongs to {}, and you are at the address of {}: use its own address, or \
                 the workspace's",
                registry.name(place),
                registry.name(at)
            ),
            json!({"reason":"other_calendar","module_id":place,"name":registry.name(place)}),
        )
    };
    if tool == "jeeta_flow_module_context" && arguments["module_id"] == module_of(at) {
        arguments["module_id"] = json!(at);
    }
    if READS.contains(&tool) {
        match arguments["module_id"].as_str() {
            None => arguments["module_id"] = json!(at),
            Some(id) if id == at => {}
            Some(id) => return Err(other(id)),
        }
    }
    // A step done through the panel's tools has its own input inside.
    let mut named = vec![&arguments];
    if let Some(input) = arguments.get("input") {
        named.push(input);
    }
    let id_in = |v: &Value| v.as_str().and_then(|s| s.parse::<uuid::Uuid>().ok());
    // What is kept for another calendar is let go there, or without an address: not here.
    if arguments.get("kept_for").is_some()
        && let Some(id) = id_in(&arguments["material_id"])
        && let Some(m) = repos
            .studio_materials()
            .get_material(MaterialId(id))
            .await?
        && let Some(kept) = m.kept_for.filter(|k| k != at)
        && (kept == modules::SOCIAL || registry.copy(&kept).is_some())
    {
        return Err(other(&kept));
    }
    let mut accounts = Vec::new();
    for v in named {
        accounts.extend(id_in(&v["capability_id"]).map(CapabilityId));
        for slot in [&v["slot_id"], &v["move_from"], &v["target"]["slot"]] {
            if let Some(id) = id_in(slot) {
                accounts.extend(account_of(repos.as_mut(), SlotId(id)).await?);
            }
        }
    }
    for a in accounts {
        let place = registry.place(a);
        // What is no social account (an MCP source, say) stands in no calendar.
        if place != at
            && (is_copy(place)
                || repos
                    .capabilities()
                    .find(a)
                    .await?
                    .is_some_and(|c| ORGANIC_KINDS.contains(&c.kind_key.as_str())))
        {
            return Err(other(place));
        }
    }
    Ok(arguments)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copys_id_names_its_module_and_no_other_id_does() {
        assert_eq!(module_of("social-copy-1a2b3c4d"), "social");
        assert!(is_copy("social-copy-1a2b3c4d"));
        for plain in ["social", "my-module", "inbox-copy-1", "social-media"] {
            assert_eq!(module_of(plain), plain);
            assert!(!is_copy(plain));
        }
    }
}
