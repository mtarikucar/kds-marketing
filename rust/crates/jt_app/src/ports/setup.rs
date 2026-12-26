//! What two-step sign-in and a business's start and upkeep keep (migration
//! `0093_business_setup`): the rows of `usecases::two_step` and `usecases::setup`.

use std::collections::BTreeMap;
use std::fmt;

use jt_inbox::PersonId;
use jt_tenancy::UserId;
use serde::{Deserialize, Serialize};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

/// A user's second step. `Debug` masks the secret and the recovery codes.
#[derive(Clone, PartialEq, Eq)]
pub struct TwoStepRow {
    pub user_id: UserId,
    /// The secret their app holds, sealed.
    pub secret: Vec<u8>,
    /// Unset until a first code proved that the app holds the secret: only then is it asked for.
    pub confirmed_at: Option<OffsetDateTime>,
    /// The hashes of the recovery codes not used yet.
    pub recovery: Vec<String>,
    /// The last time step a code was taken for.
    pub last_step: i64,
    /// Wrong codes since the last right one.
    pub failed: u32,
    pub locked_until: Option<OffsetDateTime>,
}

impl fmt::Debug for TwoStepRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TwoStepRow")
            .field("user_id", &self.user_id)
            .field("secret", &"***")
            .field("confirmed_at", &self.confirmed_at)
            .field("recovery", &self.recovery.len())
            .field("failed", &self.failed)
            .field("locked_until", &self.locked_until)
            .finish_non_exhaustive()
    }
}

/// How the workspace was started and how it is kept in order. Every field has a default, so a
/// workspace that wrote nothing yet reads as one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SetupState {
    /// The first of the first thirty days.
    #[serde(with = "jt_studio::time_compat::date_option")]
    pub started_on: Option<Date>,
    /// The nonce of the welcome form's open link.
    pub link: Option<Uuid>,
    /// Who opened it: what comes in through it is written on their authority.
    pub link_by: Option<UserId>,
    pub intake: Option<Intake>,
    /// How many times the form was sent.
    pub intakes: u32,
    pub call: Option<Call>,
    /// By the capability's id.
    pub accounts: BTreeMap<Uuid, AccountCare>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub access_reviewed_at: Option<OffsetDateTime>,
    pub access_reviewed_by: Option<UserId>,
    /// Newest last.
    pub requests: Vec<DataRequest>,
    /// How many months a person nobody wrote with is kept; unset keeps them.
    pub keep_months: Option<u16>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub handed_over_at: Option<OffsetDateTime>,
}

/// The welcome form as it was last sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Intake {
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// Who filled it in, as they wrote it.
    pub name: String,
    /// By the question's key.
    pub answers: BTreeMap<String, String>,
}

/// The first call with the business.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Call {
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// What was said; empty until it took place.
    #[serde(default)]
    pub notes: String,
}

/// Whose an account is on its platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountOwner {
    /// The business the workspace works for.
    Business,
    /// Whoever runs its accounts for it.
    Agency,
}

/// What a person said about an account that its platform does not tell Jeeta.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountCare {
    /// At least two people can manage it.
    pub two_admins: bool,
    /// Its people sign in to the platform in two steps.
    pub two_step: bool,
    pub owner: Option<AccountOwner>,
}

/// What somebody asked for about the data kept of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestKind {
    Delete,
    Copy,
    Correct,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataRequest {
    pub id: Uuid,
    pub kind: RequestKind,
    /// Who it is about, when the inbox knows them.
    #[serde(default)]
    pub person_id: Option<PersonId>,
    /// Who asked and how, in a line; emptied once the request is over.
    pub note: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub due: OffsetDateTime,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub closed_at: Option<OffsetDateTime>,
    #[serde(default)]
    pub closed_by: Option<UserId>,
}
