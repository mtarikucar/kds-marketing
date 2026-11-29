//! The generation models agents declare (design 2026-11-29 "İçerik üretim stüdyosu" §9,
//! `0058_content_studio`): a small registry per API key (`studio_models`, the agent's identity,
//! D28), and one settings row per workspace (`studio_model_settings`): the default model per job
//! kind, and when each key last declared. No credential, address or provider key is stored: the
//! rows have no field for one (P1). A declared model is never deleted (runs keep naming it): one
//! an agent leaves out is retired.
//!
//! Contracts every adapter keeps beyond the rules of [`model_row_valid`]:
//! - A model names an API key of its workspace; one that names none, or breaks the rules, is
//!   `INTERNAL`. A key holds one model per `key`: saving a second row with a key another row of
//!   the same API key holds is `CONFLICT`.
//! - [`StudioModelRepo::save_model`] inserts a new id or writes over its row, keeping its API key
//!   and first declaration time.
//! - [`StudioModelRepo::save_model_settings`] writes revision 1 as a new row and revision `n` over
//!   revision `n − 1`; anything else is `CONFLICT` and writes nothing.
//! - The repositories never read a clock: every time comes from the caller.

use std::collections::BTreeMap;

use async_trait::async_trait;
use jt_studio::StudioModelId;
use jt_studio::edit::{JobKind, valid_model_key};
use jt_tenancy::ApiKeyId;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;

use crate::error::AppError;
use crate::ports::studio_runs::{MAX_COST_MINOR, currency_ok};

/// The most models one key declares at once.
pub const MAX_MODELS_PER_KEY: usize = 50;
pub const MAX_MODEL_LABEL_CHARS: usize = 60;
pub const MAX_MODEL_PROVIDER_CHARS: usize = 40;
pub const MAX_MODEL_NOTE_CHARS: usize = 200;

/// Whether a declared model can still be chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelStatus {
    Live,
    /// Its agent left it out of a later declaration.
    Retired,
}

impl ModelStatus {
    pub fn key(self) -> &'static str {
        match self {
            ModelStatus::Live => "live",
            ModelStatus::Retired => "retired",
        }
    }

    pub fn parse(key: &str) -> Option<ModelStatus> {
        [ModelStatus::Live, ModelStatus::Retired]
            .into_iter()
            .find(|s| s.key() == key)
    }
}

/// What a model's price is counted in (§9.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PriceUnit {
    #[serde(rename = "second")]
    Second,
    #[serde(rename = "image")]
    Image,
    #[serde(rename = "request")]
    Request,
    #[serde(rename = "minute")]
    Minute,
    #[serde(rename = "1k_chars")]
    ThousandChars,
    #[serde(rename = "1m_tokens")]
    MillionTokens,
}

impl PriceUnit {
    pub const ALL: [PriceUnit; 6] = [
        PriceUnit::Second,
        PriceUnit::Image,
        PriceUnit::Request,
        PriceUnit::Minute,
        PriceUnit::ThousandChars,
        PriceUnit::MillionTokens,
    ];

    pub fn key(self) -> &'static str {
        match self {
            PriceUnit::Second => "second",
            PriceUnit::Image => "image",
            PriceUnit::Request => "request",
            PriceUnit::Minute => "minute",
            PriceUnit::ThousandChars => "1k_chars",
            PriceUnit::MillionTokens => "1m_tokens",
        }
    }

    pub fn parse(key: &str) -> Option<PriceUnit> {
        Self::ALL.into_iter().find(|u| u.key() == key)
    }
}

/// A model's price as its agent declares it: minor units of an ISO 4217 currency per unit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelPrice {
    pub amount_minor: u64,
    pub currency: String,
    pub unit: PriceUnit,
}

/// One declared model (`studio_models`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelRow {
    pub id: StudioModelId,
    /// The agent that declared it.
    pub api_key_id: ApiKeyId,
    /// The agent's own id of the model ([`valid_model_key`]).
    pub key: String,
    pub label: String,
    pub provider: String,
    /// What it is used for: 1–7 distinct job kinds.
    pub kinds: Vec<JobKind>,
    pub price: Option<ModelPrice>,
    pub note: String,
    pub status: ModelStatus,
    pub declared_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

fn text_ok(text: &str, max: usize, required: bool) -> bool {
    (!required || !text.trim().is_empty())
        && text.chars().count() <= max
        && !text.chars().any(char::is_control)
}

/// Whether `row` keeps the rules of the migration's checks (the adapters refuse one that does
/// not).
pub fn model_row_valid(row: &ModelRow) -> bool {
    let mut kinds = row.kinds.clone();
    kinds.sort();
    kinds.dedup();
    valid_model_key(&row.key)
        && text_ok(&row.label, MAX_MODEL_LABEL_CHARS, true)
        && text_ok(&row.provider, MAX_MODEL_PROVIDER_CHARS, true)
        && text_ok(&row.note, MAX_MODEL_NOTE_CHARS, false)
        && !row.kinds.is_empty()
        && kinds.len() == row.kinds.len()
        && row
            .price
            .as_ref()
            .is_none_or(|p| currency_ok(&p.currency) && p.amount_minor <= MAX_COST_MINOR)
        && row.declared_at <= row.updated_at
}

/// The workspace's model settings (`studio_model_settings.data`, §9.3).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSettings {
    /// By job kind, the workspace's default model.
    #[serde(default)]
    pub defaults: BTreeMap<JobKind, StudioModelId>,
    /// By API key, when it last declared (an empty declaration counts: "I have none").
    #[serde(default, with = "jt_studio::time_compat::instant_map")]
    pub declared: BTreeMap<ApiKeyId, OffsetDateTime>,
    /// Fields a later release added, kept as they were read.
    #[serde(flatten)]
    pub unknown: BTreeMap<String, Value>,
}

/// The settings row: the settings, how many times they were set, and when last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelSettingsRecord {
    pub settings: ModelSettings,
    pub revision: u64,
    pub updated_at: OffsetDateTime,
}

#[async_trait]
pub trait StudioModelRepo: Send + Sync {
    /// Every model of the workspace, live and retired, by API key then key.
    async fn models(&mut self) -> Result<Vec<ModelRow>, AppError>;
    /// Inserts or writes over one model (see the module docs).
    async fn save_model(&mut self, row: &ModelRow) -> Result<(), AppError>;
    async fn model_settings(&mut self) -> Result<Option<ModelSettingsRecord>, AppError>;
    /// Stores the settings at `record.revision` (see the module docs).
    async fn save_model_settings(&mut self, record: &ModelSettingsRecord) -> Result<(), AppError>;
}
