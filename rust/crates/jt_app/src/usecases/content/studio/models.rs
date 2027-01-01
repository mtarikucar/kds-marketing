//! The generation models agents declare (design 2026-11-29 "İçerik üretim stüdyosu" §9):
//! `content.models_declare` replaces the caller key's list (a model left out is retired, never
//! deleted), `content.models_list` reads every key's and the workspace's defaults, and the
//! effective model of a job kind is the production's choice, else the workspace's default, else
//! none (the agent chooses, §9.5). No credential, address or provider key is taken (P1): the
//! inputs have no field for one.
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;

use jt_studio::StudioModelId;
use jt_studio::edit::{JobKind, valid_model_key};
use jt_tenancy::{ApiKeyId, Permission};

use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{
        ApiKeyStatus, TenantRepos,
        production_projects::ProductionProject,
        studio_models::{
            MAX_MODEL_LABEL_CHARS, MAX_MODEL_NOTE_CHARS, MAX_MODEL_PROVIDER_CHARS,
            MAX_MODELS_PER_KEY, ModelPrice, ModelRow, ModelSettings, ModelSettingsRecord,
            ModelStatus,
        },
        studio_runs::{MAX_COST_MINOR, currency_ok},
    },
    usecases::{Deps, content::areas, ledger_entry, materials::library},
};

use super::{EffectiveModel, ModelBy, READ_PERMISSIONS, refused};

/// One model as an agent declares it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelInput {
    /// The agent's own id of the model.
    pub key: String,
    pub label: String,
    pub provider: String,
    pub kinds: Vec<JobKind>,
    #[serde(default)]
    pub price: Option<ModelPrice>,
    #[serde(default)]
    pub note: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclareInput {
    pub models: Vec<ModelInput>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListInput {}

/// A declared model as the answers say it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclaredModel {
    pub id: StudioModelId,
    pub key: String,
    pub label: String,
    pub provider: String,
    pub kinds: Vec<JobKind>,
    pub price: Option<ModelPrice>,
    pub note: String,
    pub status: ModelStatus,
    /// Retired, or its key revoked: a choice of it is ignored (§9.5).
    pub unavailable: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub declared_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// `content.models_list`'s answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelsOut {
    /// The closed list of job kinds (§9.1).
    pub kinds: Vec<JobKind>,
    pub declared: Vec<DeclaredModel>,
    /// By job kind, the workspace's default model.
    pub defaults: BTreeMap<JobKind, StudioModelId>,
    /// The settings' revision (0 before anything set them), for `content.models_default_set`.
    pub revision: u64,
}

/// `content.models_declare`'s answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclareOut {
    /// The caller key's models, live and retired.
    pub models: Vec<DeclaredModel>,
    pub defaults: BTreeMap<JobKind, StudioModelId>,
    /// The job kinds the workspace chose no default for.
    pub kinds_without_default: Vec<JobKind>,
}

fn invalid(field: &str, index: usize, reason: &str) -> AppError {
    AppError::validation(
        format!("{field}: {reason}"),
        json!({"field": field, "index": index, "reason": reason}),
    )
}

fn text_ok(text: &str, max: usize, required: bool) -> bool {
    (!required || !text.trim().is_empty())
        && text.chars().count() <= max
        && !text.chars().any(char::is_control)
}

/// The revoked keys of the workspace.
pub(crate) async fn revoked(r: &mut dyn TenantRepos) -> Result<BTreeSet<ApiKeyId>, AppError> {
    Ok(r.api_keys()
        .list()
        .await?
        .into_iter()
        .filter(|k| k.status == ApiKeyStatus::Revoked)
        .map(|k| k.id)
        .collect())
}

fn out(m: &ModelRow, revoked: &BTreeSet<ApiKeyId>) -> DeclaredModel {
    DeclaredModel {
        id: m.id,
        key: m.key.clone(),
        label: m.label.clone(),
        provider: m.provider.clone(),
        kinds: m.kinds.clone(),
        price: m.price.clone(),
        note: m.note.clone(),
        status: m.status,
        unavailable: m.status == ModelStatus::Retired || revoked.contains(&m.api_key_id),
        declared_at: m.declared_at,
        updated_at: m.updated_at,
    }
}

/// The caller's API key: an agent's connection names it.
async fn caller_key(r: &mut dyn TenantRepos, ctx: &Ctx) -> Result<ApiKeyId, AppError> {
    let agent = areas::agent(ctx)?;
    r.agent_connections()
        .find(agent)
        .await?
        .map(|c| c.api_key_id)
        .ok_or_else(|| AppError::forbidden("models are declared by an agent's key"))
}

/// The effective model of each job kind for production `p` (§9.5): its own choice, else the
/// workspace's default, the first that can be used; a choice whose model is retired or whose key
/// is revoked is passed over, and said (`unavailable`) when nothing after it can be used.
pub(crate) async fn effective(
    r: &mut dyn TenantRepos,
    p: &ProductionProject,
) -> Result<BTreeMap<JobKind, EffectiveModel>, AppError> {
    let settings = r
        .studio_models()
        .model_settings()
        .await?
        .map(|s| s.settings)
        .unwrap_or_default();
    let own = p.studio.as_ref().is_some_and(|s| !s.models.is_empty());
    if !own && settings.defaults.is_empty() {
        return Ok(BTreeMap::new());
    }
    let facts = ModelFacts {
        settings,
        models: r.studio_models().models().await?,
        revoked: revoked(r).await?,
    };
    Ok(effective_in(&facts, p))
}

/// What the effective choice of any production reads (§9.5), read once per call however many
/// it judges: the workspace's settings, its declared models and its revoked keys.
pub(crate) struct ModelFacts {
    settings: ModelSettings,
    models: Vec<ModelRow>,
    revoked: BTreeSet<ApiKeyId>,
}

impl ModelFacts {
    /// Every declared model of the workspace, live and retired.
    pub(crate) fn models(&self) -> &[ModelRow] {
        &self.models
    }

    pub(crate) async fn read(r: &mut dyn TenantRepos) -> Result<ModelFacts, AppError> {
        Ok(ModelFacts {
            settings: r
                .studio_models()
                .model_settings()
                .await?
                .map(|s| s.settings)
                .unwrap_or_default(),
            models: r.studio_models().models().await?,
            revoked: revoked(r).await?,
        })
    }
}

/// [`effective`] over [`ModelFacts`]: no read.
pub(crate) fn effective_in(
    f: &ModelFacts,
    p: &ProductionProject,
) -> BTreeMap<JobKind, EffectiveModel> {
    let (settings, models, revoked) = (&f.settings, &f.models, &f.revoked);
    let own = p
        .studio
        .as_ref()
        .map(|s| s.models.clone())
        .unwrap_or_default();
    let mut out = BTreeMap::new();
    for &kind in JobKind::ALL {
        let choices = [
            own.get(&kind).map(|m| (*m, ModelBy::Production)),
            settings
                .defaults
                .get(&kind)
                .map(|m| (*m, ModelBy::Workspace)),
        ];
        let mut first_unavailable = None;
        for (id, by) in choices.into_iter().flatten() {
            let Some(m) = models.iter().find(|m| m.id == id) else {
                continue;
            };
            let e = EffectiveModel {
                model_id: m.id,
                key: m.key.clone(),
                label: m.label.clone(),
                by,
                unavailable: m.status == ModelStatus::Retired || revoked.contains(&m.api_key_id),
            };
            if e.unavailable {
                first_unavailable.get_or_insert(e);
            } else {
                out.insert(kind, e);
                break;
            }
        }
        if let (false, Some(e)) = (out.contains_key(&kind), first_unavailable) {
            out.insert(kind, e);
        }
    }
    out
}

/// What a run names of its model (§8.1): the declared model of the caller's key, its job kind
/// (the one given, else the model's only one) and whether it deviates from the effective choice.
pub(crate) struct RunModel {
    pub model_id: Option<StudioModelId>,
    pub job_kind: Option<JobKind>,
    pub deviation: bool,
}

/// [`RunModel`] for a run of production `p` by key `api_key` naming `model_key`: `CONFLICT
/// model_not_declared` when the key holds no live model of that key.
pub(crate) async fn run_model(
    r: &mut dyn TenantRepos,
    p: &ProductionProject,
    api_key: Option<ApiKeyId>,
    model_key: Option<&str>,
    job_kind: Option<JobKind>,
) -> Result<RunModel, AppError> {
    let Some(key) = model_key else {
        return Ok(RunModel {
            model_id: None,
            job_kind,
            deviation: false,
        });
    };
    let model = r
        .studio_models()
        .models()
        .await?
        .into_iter()
        .find(|m| Some(m.api_key_id) == api_key && m.key == key && m.status == ModelStatus::Live)
        .ok_or_else(|| refused("model_not_declared", json!({"model_key": key})))?;
    // The job kind is the run's: one the model has, named unless the model has only one (the
    // AI flag of a render reads it, §5.2).
    let job_kind = match job_kind {
        Some(k) if !model.kinds.contains(&k) => {
            return Err(AppError::validation(
                "the model does not do that job kind",
                json!({"field": "job_kind", "reason": "not_of_model", "kinds": model.kinds}),
            ));
        }
        Some(k) => Some(k),
        None if model.kinds.len() == 1 => Some(model.kinds[0]),
        None => {
            return Err(AppError::validation(
                "name the job kind: the model does several",
                json!({"field": "job_kind", "reason": "required", "kinds": model.kinds}),
            ));
        }
    };
    let deviation = match job_kind {
        Some(k) => effective(r, p)
            .await?
            .get(&k)
            .is_some_and(|e| !e.unavailable && e.model_id != model.id),
        None => false,
    };
    Ok(RunModel {
        model_id: Some(model.id),
        job_kind,
        deviation,
    })
}

/// Each model's shape (§9.2), before anything is read.
fn shaped(models: &[ModelInput]) -> Result<(), AppError> {
    if models.len() > MAX_MODELS_PER_KEY {
        return Err(AppError::validation(
            "at most 50 models",
            json!({"field": "models", "reason": "too_many"}),
        ));
    }
    let mut keys = BTreeSet::new();
    for (n, m) in models.iter().enumerate() {
        if !valid_model_key(&m.key) {
            return Err(invalid("models.key", n, "invalid"));
        }
        if !keys.insert(m.key.as_str()) {
            return Err(invalid("models.key", n, "duplicate"));
        }
        if !text_ok(&m.label, MAX_MODEL_LABEL_CHARS, true) {
            return Err(invalid("models.label", n, "invalid"));
        }
        if !text_ok(&m.provider, MAX_MODEL_PROVIDER_CHARS, true) {
            return Err(invalid("models.provider", n, "invalid"));
        }
        if !text_ok(&m.note, MAX_MODEL_NOTE_CHARS, false) {
            return Err(invalid("models.note", n, "invalid"));
        }
        let kinds: BTreeSet<_> = m.kinds.iter().collect();
        if m.kinds.is_empty() || kinds.len() != m.kinds.len() {
            return Err(invalid("models.kinds", n, "invalid"));
        }
        if m.price
            .as_ref()
            .is_some_and(|p| !currency_ok(&p.currency) || p.amount_minor > MAX_COST_MINOR)
        {
            return Err(invalid("models.price", n, "invalid"));
        }
    }
    Ok(())
}

/// `content.models_declare`: the calling agent's key replaces its list of models (§9.2). A model
/// it names again keeps its id and first declaration; one it leaves out is retired; an empty
/// list is an answer too ("I have none") and is remembered.
pub async fn models_declare(d: &Deps, ctx: &Ctx, i: DeclareInput) -> Result<DeclareOut, AppError> {
    ctx.require(Permission::ContentWork)?;
    areas::agent(ctx)?;
    shaped(&i.models)?;
    let mut r = library::open(d, ctx, Permission::ContentWork).await?;
    r.studio_control().lock_control().await?;
    let key = caller_key(r.as_mut(), ctx).await?;
    let existing: Vec<ModelRow> = r
        .studio_models()
        .models()
        .await?
        .into_iter()
        .filter(|m| m.api_key_id == key)
        .collect();
    let mut retired = 0usize;
    for m in &existing {
        if m.status == ModelStatus::Live && !i.models.iter().any(|x| x.key == m.key) {
            r.studio_models()
                .save_model(&ModelRow {
                    status: ModelStatus::Retired,
                    updated_at: ctx.now,
                    ..m.clone()
                })
                .await?;
            retired += 1;
        }
    }
    // A model named again as it stands is not written again.
    let mut written = 0usize;
    for m in &i.models {
        let old = existing.iter().find(|x| x.key == m.key);
        let row = ModelRow {
            id: old.map_or_else(|| StudioModelId(d.ids.uuid()), |o| o.id),
            api_key_id: key,
            key: m.key.clone(),
            label: m.label.trim().to_owned(),
            provider: m.provider.trim().to_owned(),
            kinds: m.kinds.clone(),
            price: m.price.clone(),
            note: m.note.trim().to_owned(),
            status: ModelStatus::Live,
            declared_at: old.map_or(ctx.now, |o| o.declared_at),
            updated_at: ctx.now,
        };
        if old.is_some_and(|o| {
            ModelRow {
                updated_at: o.updated_at,
                ..row.clone()
            } == *o
        }) {
            continue;
        }
        r.studio_models().save_model(&row).await?;
        written += 1;
    }
    let stored = r.studio_models().model_settings().await?;
    let mut settings = stored
        .as_ref()
        .map(|s| s.settings.clone())
        .unwrap_or_else(ModelSettings::default);
    // A declaration that changes nothing writes nothing: the settings' revision, which a
    // person's change of the defaults names, moves only when something moved.
    let first = !settings.declared.contains_key(&key);
    if first || written > 0 || retired > 0 {
        settings.declared.insert(key, ctx.now);
        let revision = stored.as_ref().map_or(1, |s| s.revision + 1);
        r.studio_models()
            .save_model_settings(&ModelSettingsRecord {
                settings: settings.clone(),
                revision,
                updated_at: ctx.now,
            })
            .await?;
        r.ledger()
            .append(ledger_entry(
                ctx,
                "content.models.declared",
                "api_key",
                key,
                json!({"api_key_id": key, "declared": i.models.len(), "retired": retired}),
            )?)
            .await?;
    }
    let revoked = revoked(r.as_mut()).await?;
    let models = r
        .studio_models()
        .models()
        .await?
        .iter()
        .filter(|m| m.api_key_id == key)
        .map(|m| out(m, &revoked))
        .collect();
    r.commit().await?;
    Ok(DeclareOut {
        models,
        kinds_without_default: JobKind::ALL
            .iter()
            .copied()
            .filter(|k| !settings.defaults.contains_key(k))
            .collect(),
        defaults: settings.defaults,
    })
}

/// `content.models_list`: every model the workspace's agents declared, and the workspace's
/// default per job kind (§9.3). Read by agents (`content.work`) and people (`content.manage`).
pub async fn models_list(d: &Deps, ctx: &Ctx, _i: ListInput) -> Result<ModelsOut, AppError> {
    ctx.require_any(READ_PERMISSIONS)?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    crate::usecases::studio::chain::active(r.as_mut()).await?;
    let stored = r.studio_models().model_settings().await?;
    let revoked = revoked(r.as_mut()).await?;
    let declared = r
        .studio_models()
        .models()
        .await?
        .iter()
        .map(|m| out(m, &revoked))
        .collect();
    Ok(ModelsOut {
        kinds: JobKind::ALL.to_vec(),
        declared,
        defaults: stored
            .as_ref()
            .map(|s| s.settings.defaults.clone())
            .unwrap_or_default(),
        revision: stored.map_or(0, |s| s.revision),
    })
}

/// Whether the key `key` ever declared (an empty declaration counts), for `work.pending`'s
/// `studio_models_declare`.
pub(crate) async fn declared(r: &mut dyn TenantRepos, key: ApiKeyId) -> Result<bool, AppError> {
    Ok(r.studio_models()
        .model_settings()
        .await?
        .is_some_and(|s| s.settings.declared.contains_key(&key)))
}
