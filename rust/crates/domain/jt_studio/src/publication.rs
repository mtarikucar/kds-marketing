use crate::{
    Chain, Piece, PieceId, PublicationId, PublishAttemptId, Slot, SlotId, SlotState, StudioError,
    require_id,
};
use jt_capability::CapabilityId;
use jt_ledger::Actor;
use jt_strategy::StrategyVersionId;
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use url::Url;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishReceipt {
    pub external_id: String,
    pub url: Option<Url>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Publication {
    pub id: PublicationId,
    pub chain: Chain,
    pub slot_id: SlotId,
    pub piece_id: PieceId,
    pub capability_id: CapabilityId,
    /// Account frozen at dispatch, used to reject later credential rebinding.
    #[serde(default)]
    pub account_id: Option<String>,
    pub executed_version_id: StrategyVersionId,
    pub external_id: String,
    pub url: Option<Url>,
    #[serde(with = "crate::time_compat")]
    pub published_at: OffsetDateTime,
    pub actor: Actor,
    pub attempt_id: PublishAttemptId,
}
impl Publication {
    /// This publication under `receipt`, the public receipt its provider named once the post was
    /// settled under a provisional one (see [`PublishAttempt::upgrade_receipt`]): the same
    /// publication, its external id and page replaced. The same receipt again changes nothing.
    pub fn upgrade_receipt(&self, receipt: &PublishReceipt) -> Result<Self, StudioError> {
        let current = PublishReceipt {
            external_id: self.external_id.clone(),
            url: self.url.clone(),
        };
        upgraded(&current, receipt)?;
        let mut next = self.clone();
        next.external_id = receipt.external_id.clone();
        next.url = receipt.url.clone();
        Ok(next)
    }
    pub fn validate_for_slot(&self, slot: &Slot) -> Result<(), StudioError> {
        slot.validate()?;
        self.chain.require_same(&slot.chain)?;
        for (id, key) in [
            (self.id.0, "publication_id"),
            (self.piece_id.0, "piece_id"),
            (self.executed_version_id.0, "executed_version_id"),
            (self.attempt_id.0, "attempt_id"),
        ] {
            require_id(id, key)?;
        }
        if self.slot_id != slot.id || self.capability_id != slot.capability_id {
            return Err(StudioError::ChainMismatch("publication slot/capability"));
        }
        validate_receipt(&PublishReceipt {
            external_id: self.external_id.clone(),
            url: self.url.clone(),
        })
    }
}
/// Whether settled `current` may become `receipt`: the same receipt, or `current` provisional (no
/// page) and `receipt` another, valid id. `InvalidTransition` otherwise.
fn upgraded(current: &PublishReceipt, receipt: &PublishReceipt) -> Result<(), StudioError> {
    if current == receipt {
        return Ok(());
    }
    if current.url.is_some() || current.external_id == receipt.external_id {
        return Err(StudioError::InvalidTransition);
    }
    validate_receipt(receipt)
}
fn validate_receipt(receipt: &PublishReceipt) -> Result<(), StudioError> {
    if receipt.external_id.trim().is_empty() {
        return Err(StudioError::InvalidEvidence("external_id"));
    }
    if let Some(url) = &receipt.url {
        crate::piece::validate_public_url(url)?;
    }
    Ok(())
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PublishState {
    Queued,
    Sending,
    Succeeded,
    Failed,
    Unknown,
    Refused,
}

/// Closed, redacted evidence codes: no provider message, credentials, raw payload or URL tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedactedPublishError {
    Auth,
    Permission,
    Permanent,
    Throttle,
    Transient,
    Unknown,
    Policy,
    Internal,
    /// The provider refused the post because it has not audited the platform's app for it
    /// (`jt_connector::Cause::AppNotAudited`): not the connection's fault, and not the
    /// content's; the same post fails the same way until the provider passes the app.
    AppNotAudited,
    /// The provider could not fetch the media from the URL it was given
    /// (`jt_connector::Cause::MediaUnfetched`): its host unverified at the provider, or the
    /// download failed; nothing was posted.
    MediaUnfetched,
    /// The platform limits the account itself (`jt_connector::Cause::AccountRestricted`): nothing
    /// goes out on it until its owner opens the platform's own app and does what it asks.
    AccountRestricted,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", content = "evidence", rename_all = "snake_case")]
pub enum PublishOutcome {
    /// Receipt captured durably; recovery must verify this exact ID before completing.
    Observed(PublishReceipt),
    Succeeded(PublishReceipt),
    Failed(RedactedPublishError),
    Unknown(RedactedPublishError),
    Refused(RedactedPublishError),
}

/// Frozen dispatch snapshot. Only shared references escape; later piece edits cannot change it.
/// Deserialization is for trusted storage, followed by `validate()` before use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishAttempt {
    id: PublishAttemptId,
    slot_id: SlotId,
    piece: Piece,
    capability_id: CapabilityId,
    #[serde(default)]
    account_id: Option<String>,
    slot_revision: u64,
    executed_version_id: StrategyVersionId,
    control_revision: u64,
    actor: Actor,
    #[serde(with = "crate::time_compat")]
    claimed_at: OffsetDateTime,
    #[serde(default, with = "crate::time_compat::option")]
    observed_at: Option<OffsetDateTime>,
    state: PublishState,
    outcome: Option<PublishOutcome>,
    /// Why a failed or uncertain attempt failed, as the provider said it (bounded, secret-free):
    /// display text for the owner, never evidence; learning and attribution read only the closed
    /// categories of `outcome`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    failure_reason: Option<String>,
    /// When the provider's own scheduler sends the post (design 2026-11-10 §7.3): the attempt
    /// left the post with the provider ahead of its time instead of sending it. `None` for a
    /// post Jeeta sent itself. Never written when `None`.
    #[serde(
        default,
        with = "crate::time_compat::option",
        skip_serializing_if = "Option::is_none"
    )]
    held_until: Option<OffsetDateTime>,
    /// How many earlier sends of this attempt ended with nothing posted and were made again
    /// ([`PublishAttempt::retry`]). Never written when zero.
    #[serde(default, skip_serializing_if = "is_zero")]
    retries: u32,
    /// The provider named this post once ([`PublishOutcome::Observed`]): it took it, so whatever
    /// is learnt later, the post is never sent again. Never written when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    taken: bool,
}
fn is_zero(n: &u32) -> bool {
    *n == 0
}
/// The longest failure reason an attempt keeps.
pub const MAX_FAILURE_REASON: usize = 300;
/// How long after a passing failure a post is sent again, one wait for each time: three tries
/// after the first, over about an hour.
pub const RETRY_WAITS: [Duration; 3] = [
    Duration::minutes(5),
    Duration::minutes(15),
    Duration::minutes(45),
];
impl PublishAttempt {
    pub fn claim(
        id: PublishAttemptId,
        slot: &Slot,
        piece: &Piece,
        executed_version_id: StrategyVersionId,
        control_revision: u64,
        actor: Actor,
        claimed_at: OffsetDateTime,
    ) -> Result<Self, StudioError> {
        slot.validate()?;
        if slot.state != SlotState::Ready {
            return Err(StudioError::InvalidTransition);
        }
        slot.chain.require_same(&piece.chain)?;
        let attempt = Self {
            id,
            slot_id: slot.id,
            piece: piece.clone(),
            capability_id: slot.capability_id,
            account_id: None,
            slot_revision: slot.revision,
            executed_version_id,
            control_revision,
            actor,
            claimed_at,
            observed_at: None,
            state: PublishState::Sending,
            outcome: None,
            failure_reason: None,
            held_until: None,
            retries: 0,
            taken: false,
        };
        attempt.validate()?;
        Ok(attempt)
    }
    /// How many times this post was sent again after a passing failure.
    pub fn retries(&self) -> u32 {
        self.retries
    }
    /// When this post is sent again: it failed in passing (the provider was unreachable or asked
    /// to wait), which says nothing was posted, and waits are left. A post the provider's own
    /// scheduler did not take is sent by Jeeta, at its time. `None` for any other attempt: one
    /// refused for good fails the same way again, and one whose outcome is unknown may be out.
    pub fn retry_at(&self) -> Option<OffsetDateTime> {
        let Some(PublishOutcome::Failed(
            RedactedPublishError::Transient | RedactedPublishError::Throttle,
        )) = self.outcome
        else {
            return None;
        };
        if self.taken {
            return None;
        }
        let wait = RETRY_WAITS.get(usize::try_from(self.retries).ok()?)?;
        let at = self.observed_at.unwrap_or(self.claimed_at) + *wait;
        Some(self.held_until.map_or(at, |held| held.max(at)))
    }
    /// The next send of this attempt, from its [`PublishAttempt::retry_at`] on: the same post of
    /// the same slot revision, under the authority of now.
    pub fn retry(
        &self,
        slot: &Slot,
        executed_version_id: StrategyVersionId,
        control_revision: u64,
        now: OffsetDateTime,
    ) -> Result<Self, StudioError> {
        if self.slot_id != slot.id || self.capability_id != slot.capability_id {
            return Err(StudioError::ChainMismatch("retry slot/capability"));
        }
        if self.retry_at().is_none_or(|at| at > now) {
            return Err(StudioError::InvalidTransition);
        }
        let mut next = Self::claim(
            self.id,
            slot,
            &self.piece,
            executed_version_id,
            control_revision,
            self.actor.clone(),
            now,
        )?;
        next.retries = self.retries + 1;
        Ok(next)
    }
    /// Keep the provider's failure line on a failed, uncertain or refused attempt, without
    /// control characters and cut to [`MAX_FAILURE_REASON`]; `None` keeps the one it has. Any
    /// other attempt keeps none.
    pub fn with_failure_reason(mut self, reason: Option<String>) -> Self {
        if !matches!(
            self.state,
            PublishState::Failed | PublishState::Unknown | PublishState::Refused
        ) {
            self.failure_reason = None;
        } else if let Some(reason) = reason {
            self.failure_reason = Some(
                reason
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(MAX_FAILURE_REASON)
                    .collect(),
            );
        }
        self
    }
    pub fn failure_reason(&self) -> Option<&str> {
        self.failure_reason.as_deref()
    }
    /// Freeze the connector account before persisting this new Sending attempt.
    pub fn with_account(mut self, account_id: Option<String>) -> Self {
        self.account_id = account_id;
        self
    }
    /// Mark this new Sending attempt as one that leaves the post with the provider's own
    /// scheduler until `at`, before persisting it.
    pub fn with_hold(mut self, at: Option<OffsetDateTime>) -> Self {
        self.held_until = at;
        self
    }
    /// When the provider's scheduler sends the post this attempt left with it; `None` for a post
    /// Jeeta sent itself.
    pub fn held_until(&self) -> Option<OffsetDateTime> {
        self.held_until
    }
    /// Whether the post is with the provider's scheduler and has not gone out: left there, its
    /// receipt captured, and neither settled nor taken back.
    pub fn is_held(&self) -> bool {
        self.held_until.is_some() && matches!(self.outcome, Some(PublishOutcome::Observed(_)))
    }
    pub fn validate(&self) -> Result<(), StudioError> {
        self.piece.validate_persisted()?;
        if self.held_until.is_some_and(|at| at < self.claimed_at) {
            return Err(StudioError::InvalidEvidence("held_until"));
        }
        for (id, key) in [
            (self.id.0, "attempt_id"),
            (self.slot_id.0, "slot_id"),
            (self.capability_id.0, "capability_id"),
            (self.executed_version_id.0, "executed_version_id"),
        ] {
            require_id(id, key)?;
        }
        if self.piece.revision != self.slot_revision {
            return Err(StudioError::RevisionConflict);
        }
        match (&self.state, &self.outcome) {
            (PublishState::Queued | PublishState::Sending, None) => Ok(()),
            (PublishState::Succeeded, Some(PublishOutcome::Succeeded(receipt)))
            | (PublishState::Unknown, Some(PublishOutcome::Observed(receipt))) => {
                validate_receipt(receipt)
            }
            (PublishState::Failed, Some(PublishOutcome::Failed(_)))
            | (PublishState::Unknown, Some(PublishOutcome::Unknown(_)))
            | (PublishState::Refused, Some(PublishOutcome::Refused(_))) => Ok(()),
            _ => Err(StudioError::InvalidEvidence("attempt outcome")),
        }
    }
    pub fn id(&self) -> PublishAttemptId {
        self.id
    }
    pub fn slot_id(&self) -> SlotId {
        self.slot_id
    }
    pub fn piece(&self) -> &Piece {
        &self.piece
    }
    pub fn capability_id(&self) -> CapabilityId {
        self.capability_id
    }
    pub fn account_id(&self) -> Option<&str> {
        self.account_id.as_deref()
    }
    pub fn slot_revision(&self) -> u64 {
        self.slot_revision
    }
    pub fn executed_version_id(&self) -> StrategyVersionId {
        self.executed_version_id
    }
    pub fn control_revision(&self) -> u64 {
        self.control_revision
    }
    pub fn actor(&self) -> &Actor {
        &self.actor
    }
    pub fn claimed_at(&self) -> OffsetDateTime {
        self.claimed_at
    }
    pub fn state(&self) -> PublishState {
        self.state
    }
    pub fn outcome(&self) -> Option<&PublishOutcome> {
        self.outcome.as_ref()
    }

    /// No outcome returns to Queued/Sending; only [`Self::retry`] sends again, after a failure
    /// that posted nothing. Unknown may be resolved by read-back
    /// evidence, never by retrying publication. Replaying the same outcome is a no-op.
    pub fn finish(&self, outcome: &PublishOutcome) -> Result<Self, StudioError> {
        self.validate()?;
        if self.outcome.as_ref() == Some(outcome) {
            return Ok(self.clone());
        }
        if !matches!(self.state, PublishState::Sending | PublishState::Unknown) {
            return Err(StudioError::InvalidTransition);
        }
        let mut next = self.clone();
        next.state = match outcome {
            PublishOutcome::Observed(receipt) => {
                validate_receipt(receipt)?;
                PublishState::Unknown
            }
            PublishOutcome::Succeeded(receipt) => {
                validate_receipt(receipt)?;
                PublishState::Succeeded
            }
            PublishOutcome::Failed(_) => PublishState::Failed,
            PublishOutcome::Unknown(_) => PublishState::Unknown,
            PublishOutcome::Refused(_) => PublishState::Refused,
        };
        next.taken |= matches!(outcome, PublishOutcome::Observed(_));
        next.outcome = Some(outcome.clone());
        Ok(next)
    }
    /// This succeeded attempt under `receipt`, the public receipt its provider named after the
    /// post was settled under a provisional one: a provider that names a post's public id late
    /// (TikTok, once its moderation passed the post) leaves the attempt settled under the id it
    /// had, with no page, until then. Only a settled receipt without a page may be upgraded, once,
    /// to another id; the same receipt again changes nothing; anything else is
    /// `InvalidTransition` (a failed or uncertain attempt has no receipt to upgrade).
    pub fn upgrade_receipt(&self, receipt: &PublishReceipt) -> Result<Self, StudioError> {
        self.validate()?;
        let (PublishState::Succeeded, Some(PublishOutcome::Succeeded(current))) =
            (self.state, &self.outcome)
        else {
            return Err(StudioError::InvalidTransition);
        };
        upgraded(current, receipt)?;
        let mut next = self.clone();
        next.outcome = Some(PublishOutcome::Succeeded(receipt.clone()));
        Ok(next)
    }
    /// Observation time is supplied by the completion caller, independently of dispatch time.
    pub fn finish_at(
        &self,
        outcome: &PublishOutcome,
        observed_at: OffsetDateTime,
    ) -> Result<Self, StudioError> {
        let mut next = self.finish(outcome)?;
        if next != *self {
            next.observed_at = Some(observed_at);
        }
        Ok(next)
    }
    pub fn observed_at(&self) -> Option<OffsetDateTime> {
        self.observed_at
    }
    pub fn publication(
        &self,
        id: PublicationId,
        published_at: OffsetDateTime,
    ) -> Result<Publication, StudioError> {
        self.validate()?;
        require_id(id.0, "publication_id")?;
        let Some(PublishOutcome::Succeeded(receipt)) = &self.outcome else {
            return Err(StudioError::InvalidEvidence("no accepted receipt"));
        };
        Ok(Publication {
            id,
            chain: self.piece.chain.clone(),
            slot_id: self.slot_id,
            piece_id: self.piece.id,
            capability_id: self.capability_id,
            account_id: self.account_id.clone(),
            executed_version_id: self.executed_version_id,
            external_id: receipt.external_id.clone(),
            url: receipt.url.clone(),
            published_at,
            actor: self.actor.clone(),
            attempt_id: self.id,
        })
    }
}
