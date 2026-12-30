//! The cursor of a list read a page at a time by a time and an id: opaque to its reader.
use time::OffsetDateTime;
use uuid::Uuid;

use super::invalid;
use crate::error::AppError;

/// The place a cursor names; `VALIDATION` for one that no page answered.
pub(crate) fn place(raw: Option<&str>) -> Result<Option<(OffsetDateTime, Uuid)>, AppError> {
    let read = |v: &str| {
        let (at, id) = v.split_once('/')?;
        let at = OffsetDateTime::from_unix_timestamp_nanos(at.parse().ok()?).ok()?;
        Some((at, Uuid::parse_str(id).ok()?))
    };
    raw.map(|v| read(v).ok_or_else(|| invalid("cursor", "invalid cursor")))
        .transpose()
}

/// The cursor of the page after the row at `at` with `id`.
pub(crate) fn cursor(at: OffsetDateTime, id: impl std::fmt::Display) -> String {
    format!("{}/{id}", at.unix_timestamp_nanos())
}
