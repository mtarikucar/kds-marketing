//! The fields a business adds to a module's main record, and what each record says in them
//! (`usecases::own_fields`, migration `0111_own_fields`).
//!
//! Contracts every adapter keeps: only the bundle's own workspace is read and written, and a
//! record that is deleted takes its values with it.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::AppError;

/// What a field holds. It is chosen once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    Text,
    Number,
    /// A day, `2027-01-31`.
    Date,
    YesNo,
    /// One of the field's `choices`.
    Choice,
    /// An http or https address.
    Link,
}

/// A field of a module's main record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
    /// Made from its first name; it stays when the field is renamed.
    pub key: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: FieldType,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    /// It was taken off: nobody sees or fills it, and its values stand.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

/// What a record says in its fields, by their key.
pub type Values = Map<String, Value>;

#[async_trait]
pub trait OwnFieldsRepo: Send + Sync {
    /// The fields of `module`'s record in their order, those taken off too. `hold`: nobody else
    /// changes them until this bundle ends.
    async fn fields(&mut self, module: &str, hold: bool) -> Result<Vec<Field>, AppError>;
    async fn save_fields(
        &mut self,
        module: &str,
        fields: &[Field],
        now: OffsetDateTime,
    ) -> Result<(), AppError>;
    /// What each of `records` says; one that says nothing is not among them.
    async fn values(
        &mut self,
        module: &str,
        records: &[Uuid],
    ) -> Result<Vec<(Uuid, Values)>, AppError>;
    /// How many records say something.
    async fn count_values(&mut self, module: &str) -> Result<u64, AppError>;
    /// At most `limit` of them, by the record's id, after the first `after`.
    async fn page_of_values(
        &mut self,
        module: &str,
        after: u64,
        limit: u64,
    ) -> Result<Vec<(Uuid, Values)>, AppError>;
    /// Replaces what `record` says; nothing at all deletes it.
    async fn save_values(
        &mut self,
        module: &str,
        record: Uuid,
        values: &Values,
        now: OffsetDateTime,
    ) -> Result<(), AppError>;
    /// Deletes what `record` says.
    async fn forget(&mut self, module: &str, record: Uuid) -> Result<(), AppError>;
    /// Whether `record` is in `table` and was not erased; it is not erased or deleted until this
    /// bundle ends.
    async fn stands(&mut self, table: &'static str, record: Uuid) -> Result<bool, AppError>;
}
