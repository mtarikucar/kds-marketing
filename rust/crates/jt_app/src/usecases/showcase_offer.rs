//! Sending a module to the showcase, and seeing beforehand whether it would be let through.
//!
//! What is sent is put together twice: once for the inspection, which takes a while and holds
//! nothing, and again under the business's lock, where it has to be the same.

use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use jt_tenancy::Permission;

use super::jobs::JobReport;
use super::knowledge::conflict;
use super::modules::{self, Registry};
use super::own_code::{self, Offered};
use super::showcase::{
    MIN_PRICE_MINOR, OwnOut, gone, latest, listed_before, own_out, price, seller, speaks, text,
};
use super::showcase_gate::{self, Subject};
use super::{Deps, hash_token, invalid, ledger_entry, quality};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::showcase::{
    Inspection, Making, Offer, OfferVersion, Package, Pricing, VersionState,
};

/// How many versions one pass of the background work inspects.
const AT_ONCE: usize = 5;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfferInput {
    pub module_id: String,
    /// The offer this is the next version of, when the module has another id than the version
    /// before: a changed module is a new identity in its workspace (`modules::install`).
    #[serde(default)]
    pub offer_id: Option<Uuid>,
    pub title: String,
    pub summary: String,
    pub pricing: Pricing,
    #[serde(default)]
    pub note: String,
    /// The seller knows that whoever takes the module can read its code; needed for one that runs
    /// its own.
    #[serde(default)]
    pub code_is_read: bool,
    /// Whether it keeps records of people's health; needed for one that runs its own code.
    #[serde(default)]
    pub health_records: Option<bool>,
    /// What its maker answers for it (`usecases::quality`), over what the version before and the
    /// module itself said already.
    #[serde(default)]
    pub answers: quality::Answers,
    /// How it was made; left out, as it was said for the version before.
    #[serde(default)]
    pub making: Option<Making>,
}

/// What to look at before it is sent; what is left out is taken as the module itself says it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckInput {
    pub module_id: String,
    #[serde(default)]
    pub offer_id: Option<Uuid>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub health_records: Option<bool>,
    #[serde(default)]
    pub answers: quality::Answers,
    #[serde(default)]
    pub making: Option<Making>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CheckOut {
    pub module_id: String,
    /// Whether it would reach the reviewer as it stands.
    pub ready: bool,
    /// One of Jeeta's own, which every business has and nobody sells.
    pub jeetas_own: bool,
    pub inspection: Inspection,
    /// What else is to be put right before it is sent.
    pub problems: Vec<String>,
}

/// A version as it would be sent, and what stands in its way before anybody looks inside.
struct Draft {
    problems: Vec<AppError>,
    title: String,
    summary: String,
    note: String,
    seller_name: String,
    package: Package,
    digest: String,
    before: Option<Offer>,
    listed: Option<OfferVersion>,
    /// The workspace's modules, this one with its answers as they go out.
    registry: Registry,
    answers_changed: bool,
}

impl Draft {
    async fn inspected(&self, deps: &Deps, ctx: &Ctx) -> Result<Inspection, AppError> {
        let of = Subject {
            made_by: ctx.workspace_id,
            title: &self.title,
            summary: &self.summary,
            note: &self.note,
            package: &self.package,
            before: self.listed.as_ref().map(|v| &v.package),
        };
        showcase_gate::inspect(deps, of, ctx.now).await
    }
}

/// What only the person can say of a module with its own code, before it goes out.
fn agreed(input: &OfferInput) -> Vec<AppError> {
    let mut problems = Vec::new();
    if !input.code_is_read {
        problems.push(conflict(
            "code_is_read",
            "this module runs its own code, and whoever takes it can read that code: say so to \
             the person and send code_is_read when they agree",
        ));
    }
    if input.health_records.is_none() {
        problems.push(conflict(
            "health_records",
            "say whether this module keeps records of people's health: ask the person and send \
             health_records, true or false",
        ));
    }
    problems
}

/// Puts together what `input` would send, under the business's lock.
async fn draft(
    deps: &Deps,
    repos: &mut dyn TenantRepos,
    input: &OfferInput,
    code: Option<Offered>,
) -> Result<Draft, AppError> {
    let mut problems = Vec::new();
    let mut words = |field, value: &str, max, needed| {
        AppError::aside(&mut problems, text(field, value, max, needed))
            .map(Option::unwrap_or_default)
    };
    let title = words("title", &input.title, 120, true)?;
    let summary = words("summary", &input.summary, 600, true)?;
    let note = words("note", &input.note, 500, false)?;
    if let Pricing::Price { price_minor } = input.pricing {
        match price(price_minor) {
            Ok(asked) if asked >= MIN_PRICE_MINOR => {}
            Ok(_) => problems.push(invalid(
                "price_minor",
                &format!(
                    "price_minor: at least {MIN_PRICE_MINOR}, in minor units, or offer it free"
                ),
            )),
            Err(e) => problems.push(e),
        }
        if deps.connectors.payments().is_none() {
            problems.push(conflict(
                "payments_not_open",
                "a fixed price cannot be charged on Jeeta yet: offer it free or by quote",
            ));
        }
    }
    let (mut code, in_a_page) = match code {
        Some(o) => (Some(o.packed), o.in_a_page),
        None => (None, None),
    };
    if let Some(code) = &mut code {
        code.health_records = input.health_records.unwrap_or(false);
    }
    let seller = repos.workspace().lock().await?;
    if matches!(input.pricing, Pricing::Price { .. }) && repos.showcase().payout().await?.is_none()
    {
        problems.push(conflict(
            "payout_needed",
            "say first who is paid for what this business sells: the name and the IBAN",
        ));
    }
    let mut registry = modules::load(repos).await?;
    let mut module = registry
        .modules
        .iter_mut()
        .find(|m| m.blueprint.id == input.module_id && m.installed);
    let blueprint = module.as_ref().map(|m| m.blueprint.clone());
    let blueprint = blueprint
        .or(in_a_page)
        .ok_or_else(|| AppError::not_found("module is not installed"))?;
    if blueprint.builtin {
        return Err(conflict(
            "jeetas_own_module",
            "every business has Jeeta's own modules already: offer one you built",
        ));
    }
    if repos
        .showcase()
        .takings()
        .await?
        .iter()
        .any(|t| !t.ended && t.module_id == input.module_id)
    {
        return Err(conflict(
            "not_your_module",
            "this module came from another business: only who built it offers it",
        ));
    }
    let mut package = Package {
        blueprint,
        code,
        making: None,
    };
    let own = repos.showcase().own().await?;
    let offered = own.iter().find(|o| o.module_id == input.module_id);
    let next_of = match (input.offer_id, offered) {
        (Some(id), _) if own.iter().all(|o| o.id != id) => return Err(gone()),
        (Some(id), Some(o)) if o.id != id => {
            return Err(conflict(
                "offered_already",
                "this module is in the store as another offer: send its version there",
            ));
        }
        (given, offered) => given.or(offered.map(|o| o.id)),
    };
    let before = match next_of {
        Some(id) => repos.showcase().lock_own(id).await?,
        None => None,
    };
    let listed = match before
        .as_ref()
        .and_then(|o| Some((o.id, o.listed_version?)))
    {
        Some((id, n)) => repos.showcase().version(id, n).await?,
        None => None,
    };
    let mut said = quality::Answers::new();
    let mut making = input.making.clone();
    if let Some(o) = &before {
        let last = latest(repos, o).await?.package;
        said = last.blueprint.answers.clone();
        making = making.or_else(|| last.making.clone());
        // Whoever took it has its code, and its records, under the first name.
        let moved = o.module_id != input.module_id || last.code.is_some() != package.code.is_some();
        if moved && (last.code.is_some() || package.code.is_some()) {
            return Err(conflict(
                "another_module",
                "a module that runs its own code is followed only by versions of itself: withdraw \
                 this offer and send the other module as an offer of its own",
            ));
        }
        let keeps = |p: &Package| p.code.as_ref().is_some_and(|c| c.health_records);
        if let Some(code) = package
            .code
            .as_mut()
            .filter(|_| input.health_records.is_none())
        {
            code.health_records = keeps(&last);
        }
        if keeps(&last) && !keeps(&package) {
            return Err(conflict(
                "keeps_health_records",
                "this module was offered as one that keeps records of people's health, and goes on \
                 as one: send health_records: true, or withdraw this offer and send the module as \
                 another one",
            ));
        }
    }
    said.extend(std::mem::take(&mut package.blueprint.answers));
    said.extend(input.answers.clone());
    problems.extend(quality::problems(&said));
    let mut answers_changed = false;
    // Its own page here says what its buyers read.
    if let Some(m) = module.as_mut().filter(|m| m.blueprint.answers != said) {
        m.blueprint.answers.clone_from(&said);
        answers_changed = true;
    }
    package.blueprint.answers = said;
    package.making = making;
    let digest = hash_token(
        &serde_json::to_string(&package).map_err(|_| AppError::internal("encode a package"))?,
    );
    Ok(Draft {
        problems,
        title,
        summary,
        note,
        seller_name: seller.name,
        package,
        digest,
        before,
        listed,
        registry,
        answers_changed,
    })
}

/// Sends the module as it stands now to the showcase, or a new version of it. What fails the
/// inspection is refused with everything it lacks; the rest waits for the reviewer and is listed
/// once they say yes; the version listed before stays until then. A new price for the same module
/// and the same words needs no second look from them.
pub async fn offer(deps: &Deps, ctx: &Ctx, input: OfferInput) -> Result<OwnOut, AppError> {
    speaks(ctx)?;
    let code = own_code::offered(deps, ctx, &input.module_id).await?;
    let known = code.is_none() || seller(deps, ctx.workspace_id).await?.is_known();
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let mut looked_at = draft(deps, repos.as_mut(), &input, code.clone()).await?;
    drop(repos);
    let inspection = looked_at.inspected(deps, ctx).await?;
    // Everything the offer lacks at once; nobody learns it one refusal at a time.
    let mut problems = match code {
        Some(_) => agreed(&input),
        None => vec![],
    };
    problems.append(&mut looked_at.problems);
    problems.extend(inspection.refusals());
    AppError::all_of(problems)?;

    let code = own_code::offered(deps, ctx, &input.module_id).await?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let Draft {
        title,
        summary,
        note,
        seller_name,
        package,
        digest,
        before,
        listed,
        registry,
        answers_changed,
        ..
    } = draft(deps, repos.as_mut(), &input, code).await?;
    let version_of = |o: &Option<Offer>| o.as_ref().map(|o| (o.id, o.latest_version));
    if (&digest, version_of(&before)) != (&looked_at.digest, version_of(&looked_at.before)) {
        return Err(conflict(
            "changed_meanwhile",
            "the module or its offer changed while it was inspected: send it again",
        ));
    }
    if answers_changed {
        modules::save(
            repos.as_mut(),
            ctx,
            &registry,
            "modules.answered",
            &input.module_id,
        )
        .await?;
    }
    // What waits for the reviewer's look at the seller waits for them, also when it is not new.
    let same = known
        && listed.is_some_and(|l| {
            (&l.digest, &l.title, &l.summary, &l.seller_name)
                == (&digest, &title, &summary, &seller_name)
                && (note.is_empty() || note == l.note)
        });
    let mut offer = before.unwrap_or_else(|| Offer {
        id: deps.ids.uuid(),
        workspace_id: ctx.workspace_id,
        module_id: input.module_id.clone(),
        latest_version: 0,
        listed_version: None,
        withdrawn: false,
        created_at: ctx.now,
        updated_at: ctx.now,
    });
    offer.module_id.clone_from(&input.module_id);
    offer.latest_version += 1;
    if offer.withdrawn && !same {
        // What was taken off the showcase does not come back while the new version waits.
        offer.listed_version = None;
    }
    offer.withdrawn = false;
    offer.updated_at = ctx.now;
    if same {
        offer.listed_version = Some(offer.latest_version);
    }
    let version = OfferVersion {
        workspace_id: ctx.workspace_id,
        offer_id: offer.id,
        version: offer.latest_version,
        seller_name,
        title,
        summary,
        pricing: input.pricing,
        note,
        package,
        digest,
        inspection: Some(inspection),
        state: if same {
            VersionState::Listed
        } else {
            VersionState::Pending
        },
        reason: None,
        decided_by: None,
        decided_at: same.then_some(ctx.now),
        created_at: ctx.now,
    };
    repos.showcase().save_offer(&offer).await?;
    repos.showcase().add_version(&version).await?;
    let payload = json!({
        "module_id": offer.module_id, "version": version.version, "pricing": version.pricing,
    });
    repos
        .ledger()
        .append(ledger_entry(
            ctx,
            "showcase.offered",
            "offer",
            offer.id,
            payload,
        )?)
        .await?;
    let out = own_out(repos.as_mut(), offer, version).await?;
    repos.commit().await?;
    Ok(out)
}

/// What the inspection finds in a module as it stands now, sent or not. It changes and sends
/// nothing, so an agent looks as often as it likes while it works.
pub async fn check(deps: &Deps, ctx: &Ctx, input: CheckInput) -> Result<CheckOut, AppError> {
    ctx.require(Permission::CapabilitiesManage)?;
    let id = modules::today(input.module_id.clone());
    if let Some(own) = modules::catalog().into_iter().find(|b| b.id == id) {
        let inspection = showcase_gate::inspect_own(&own, ctx.now);
        return Ok(CheckOut {
            module_id: id,
            ready: inspection.passed,
            jeetas_own: true,
            inspection,
            problems: vec![],
        });
    }
    let code = own_code::offered(deps, ctx, &input.module_id).await?;
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let registry = modules::load(repos.as_mut()).await?;
    let here = registry.modules.into_iter().map(|m| m.blueprint);
    let (name, about) = here
        .into_iter()
        .find(|b| b.id == input.module_id)
        .map(|b| (b.name, b.description))
        .unwrap_or_default();
    let input = OfferInput {
        module_id: input.module_id,
        offer_id: input.offer_id,
        title: input.title.unwrap_or(name),
        summary: input
            .summary
            .unwrap_or_else(|| about.chars().take(600).collect()),
        pricing: Pricing::Free,
        note: input.note,
        // What the person agrees to is asked when it is sent.
        code_is_read: false,
        health_records: input.health_records,
        answers: input.answers,
        making: input.making,
    };
    let draft = draft(deps, repos.as_mut(), &input, code).await?;
    drop(repos);
    let inspection = draft.inspected(deps, ctx).await?;
    Ok(CheckOut {
        module_id: input.module_id,
        ready: inspection.passed && draft.problems.is_empty(),
        jeetas_own: false,
        inspection,
        problems: draft.problems.into_iter().map(|p| p.message).collect(),
    })
}

/// Inspects what waits for the reviewer or is listed and was never held against the rules of
/// today, a few at a time, and counts them in `report`. It takes nothing off the showcase: the
/// reviewer reads what was found.
pub async fn catch_up(deps: &Deps, now: OffsetDateTime, report: &mut JobReport) {
    match uninspected(deps, now).await {
        Ok(old) => {
            for v in old {
                let seen = again(deps, &v, now).await;
                report.touched += 1;
                report.changed += u64::from(seen.is_ok());
                if let Err(e) = seen {
                    not_looked_at(report, &e, Some(&v));
                }
            }
        }
        Err(e) => not_looked_at(report, &e, None),
    }
}

fn not_looked_at(report: &mut JobReport, e: &AppError, of: Option<&OfferVersion>) {
    report.failed += 1;
    tracing::error!(
        tags.module = crate::gate::CORE,
        offer = ?of.map(|v| v.offer_id),
        code = e.code.as_str(),
        error = %e,
        "the showcase's modules could not be inspected"
    );
}

async fn uninspected(deps: &Deps, now: OffsetDateTime) -> Result<Vec<OfferVersion>, AppError> {
    let mut platform = deps.uow.platform().await?;
    let mut all = platform.showcase_pending().await?;
    all.extend(platform.showcase_listed().await?);
    drop(platform);
    let old = all.into_iter().map(|(_, v)| v);
    let old = old.filter(|v| v.inspection.as_ref().is_none_or(|i| i.is_old(now)));
    let mut old: Vec<OfferVersion> = old.collect();
    // Each pass begins elsewhere, so that one that cannot be looked at holds up no other.
    if !old.is_empty() {
        let pass = now.unix_timestamp().unsigned_abs() / 600;
        let first = usize::try_from(pass).unwrap_or(0) % old.len();
        old.rotate_left(first);
    }
    old.truncate(AT_ONCE);
    Ok(old)
}

async fn again(deps: &Deps, v: &OfferVersion, now: OffsetDateTime) -> Result<(), AppError> {
    let mut platform = deps.uow.platform().await?;
    let before = listed_before(platform.as_mut(), v).await?;
    drop(platform);
    let of = Subject {
        made_by: v.workspace_id,
        title: &v.title,
        summary: &v.summary,
        note: &v.note,
        package: &v.package,
        before: before.as_ref().map(|b| &b.package),
    };
    let found = showcase_gate::inspect(deps, of, now).await?;
    let mut platform = deps.uow.platform().await?;
    platform
        .showcase_inspected(v.offer_id, v.version, &found)
        .await?;
    platform.commit().await
}
