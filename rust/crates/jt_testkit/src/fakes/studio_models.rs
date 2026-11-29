//! The in-memory model registry and settings, with the constraints migration
//! `0058_content_studio` enforces: a model keeps the rules of `jt_app::ports::studio_models`
//! (`model_row_valid`), names an API key of the bundle's workspace, and holds a key no other model
//! of that API key holds; the settings move one revision at a time. Times are kept to the
//! microsecond, as PostgreSQL keeps them.

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::studio_models::{
    ModelRow, ModelSettingsRecord, StudioModelRepo, model_row_valid,
};

use super::state::{MemBundle, MemState, unique};
use super::studio_edits::micros;
use super::tenant::MemTenant;

impl MemTenant {
    fn model_rows(&self) -> impl Iterator<Item = &ModelRow> {
        let ws = self.ws;
        self.studio_store()
            .models
            .iter()
            .filter(move |(w, _)| *w == ws)
            .map(|(_, r)| r)
    }
}

#[async_trait]
impl StudioModelRepo for MemTenant {
    async fn models(&mut self) -> Result<Vec<ModelRow>, AppError> {
        self.tx.count_studio_read();
        let mut rows: Vec<ModelRow> = self.model_rows().cloned().collect();
        rows.sort_by(|a, b| (a.api_key_id, &a.key).cmp(&(b.api_key_id, &b.key)));
        Ok(rows)
    }

    async fn save_model(&mut self, row: &ModelRow) -> Result<(), AppError> {
        let row = ModelRow {
            declared_at: micros(row.declared_at),
            updated_at: micros(row.updated_at),
            ..row.clone()
        };
        self.call(|t| {
            if !model_row_valid(&row) {
                return Err(AppError::internal("invalid studio model row"));
            }
            let ws = t.ws;
            if !t
                .state()
                .api_keys
                .iter()
                .any(|k| k.workspace_id == ws && k.id == row.api_key_id)
            {
                return Err(AppError::internal(
                    "studio_models references a row that does not exist",
                ));
            }
            let old = t.model_rows().find(|m| m.id == row.id).cloned();
            if old.as_ref().is_some_and(|o| o.api_key_id != row.api_key_id) {
                return Err(AppError::internal(
                    "studio_models references a row that does not exist",
                ));
            }
            unique(
                !t.model_rows()
                    .any(|m| m.id != row.id && m.api_key_id == row.api_key_id && m.key == row.key),
                "the key's model is already declared",
            )?;
            t.tx.write(move |s: &mut MemState| {
                let models = &mut s.studio_store.models;
                match models.iter_mut().find(|(w, m)| *w == ws && m.id == row.id) {
                    // Its API key and first declaration stay as they were.
                    Some((_, m)) => {
                        *m = ModelRow {
                            api_key_id: m.api_key_id,
                            declared_at: m.declared_at,
                            ..row.clone()
                        }
                    }
                    None => models.push((ws, row.clone())),
                }
            });
            Ok(())
        })
    }

    async fn model_settings(&mut self) -> Result<Option<ModelSettingsRecord>, AppError> {
        self.tx.count_studio_read();
        let ws = self.ws;
        Ok(self
            .studio_store()
            .model_settings
            .iter()
            .find(|(w, _)| *w == ws)
            .map(|(_, r)| r.clone()))
    }

    async fn save_model_settings(&mut self, record: &ModelSettingsRecord) -> Result<(), AppError> {
        let mut record = record.clone();
        record.updated_at = micros(record.updated_at);
        for at in record.settings.declared.values_mut() {
            *at = micros(*at);
        }
        self.call(|t| {
            let ws = t.ws;
            let stored = t
                .studio_store()
                .model_settings
                .iter()
                .find(|(w, _)| *w == ws)
                .map(|(_, r)| r.revision);
            let follows = match stored {
                None => record.revision == 1,
                Some(r) => record.revision == r + 1,
            };
            if !follows || record.revision == 0 {
                return Err(AppError::conflict("studio model settings revision changed"));
            }
            t.tx.write(move |s: &mut MemState| {
                let rows = &mut s.studio_store.model_settings;
                rows.retain(|(w, _)| *w != ws);
                rows.push((ws, record.clone()));
            });
            Ok(())
        })
    }
}
