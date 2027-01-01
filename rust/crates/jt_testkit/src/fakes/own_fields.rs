//! The in-memory own fields (`ports::own_fields`). Every record stands but those in
//! [`MemOwnFields::missing`]: what a table holds is tried against the database
//! (`jt_pg/tests/own_fields.rs`).

use async_trait::async_trait;
use jt_app::error::AppError;
use jt_app::ports::own_fields::{Field, OwnFieldsRepo, Values};
use jt_tenancy::WorkspaceId;
use std::collections::BTreeMap;
use time::OffsetDateTime;
use uuid::Uuid;

use super::state::{MemBundle, MemState};
use super::tenant::MemTenant;

#[derive(Clone, Debug, Default)]
pub struct MemOwnFields {
    pub fields: BTreeMap<(WorkspaceId, String), Vec<Field>>,
    pub values: BTreeMap<(WorkspaceId, String, Uuid), Values>,
    pub missing: Vec<Uuid>,
}

impl MemTenant {
    fn write_own(
        &mut self,
        change: impl Fn(&mut MemOwnFields) + Send + Sync + 'static,
    ) -> Result<(), AppError> {
        self.call(|t| {
            t.tx.write(move |s: &mut MemState| change(&mut s.own_fields));
            Ok(())
        })
    }
    fn own_values(&self, module: &str) -> Vec<(Uuid, Values)> {
        let held = self.state().own_fields.values.iter();
        held.filter(|((ws, m, _), _)| *ws == self.ws && m == module)
            .map(|((_, _, id), v)| (*id, v.clone()))
            .collect()
    }
}

#[async_trait]
impl OwnFieldsRepo for MemTenant {
    async fn fields(&mut self, module: &str, _: bool) -> Result<Vec<Field>, AppError> {
        let key = (self.ws, module.to_owned());
        let held = &self.state().own_fields.fields;
        Ok(held.get(&key).cloned().unwrap_or_default())
    }
    async fn save_fields(
        &mut self,
        module: &str,
        fields: &[Field],
        _: OffsetDateTime,
    ) -> Result<(), AppError> {
        let (key, fields) = ((self.ws, module.to_owned()), fields.to_vec());
        self.write_own(move |own| {
            own.fields.insert(key.clone(), fields.clone());
        })
    }
    async fn values(
        &mut self,
        module: &str,
        records: &[Uuid],
    ) -> Result<Vec<(Uuid, Values)>, AppError> {
        let held = &self.state().own_fields.values;
        let of = |id: &Uuid| {
            let found = held.get(&(self.ws, module.to_owned(), *id));
            found.map(|v| (*id, v.clone()))
        };
        Ok(records.iter().filter_map(of).collect())
    }
    async fn count_values(&mut self, module: &str) -> Result<u64, AppError> {
        Ok(self.own_values(module).len() as u64)
    }
    async fn page_of_values(
        &mut self,
        module: &str,
        after: u64,
        limit: u64,
    ) -> Result<Vec<(Uuid, Values)>, AppError> {
        let all = self.own_values(module).into_iter();
        Ok(all.skip(after as usize).take(limit as usize).collect())
    }
    async fn save_values(
        &mut self,
        module: &str,
        record: Uuid,
        values: &Values,
        _: OffsetDateTime,
    ) -> Result<(), AppError> {
        if values.is_empty() {
            return self.forget(module, record).await;
        }
        let (key, values) = ((self.ws, module.to_owned(), record), values.clone());
        self.write_own(move |own| {
            own.values.insert(key.clone(), values.clone());
        })
    }
    async fn forget(&mut self, module: &str, record: Uuid) -> Result<(), AppError> {
        let key = (self.ws, module.to_owned(), record);
        self.write_own(move |own| {
            own.values.remove(&key);
        })
    }
    async fn stands(&mut self, _: &'static str, record: Uuid) -> Result<bool, AppError> {
        Ok(!self.state().own_fields.missing.contains(&record))
    }
}
