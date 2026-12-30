//! Pure inbox domain: people, conversations, journeys, compliance and commercial records. No I/O.
//!
//! Stored records ignore unknown fields and default missing non-identity fields. Required
//! identity and relationship fields are never invented on read. Deserialisation is for storage,
//! not input validation: application code normalises identities before writing or matching.
//!
//! Consent/suppression govern commercial fences; quotes validate assigned ISO 4217 codes,
//! appointments export escaped/folded UTC ICS, and scoped identity hashes prevent erased identities from reappearing. `sms_segments`
//! counts GSM-7 septets or UTF-16 units; send boundaries must validate body size first.
//!
//! Public surfaces ([`public`]): comments are items of a public conversation, each with its own
//! reply rules, fence and lifecycle; [`relay`] recognises Amazon's buyer messages relayed through
//! a mailbox.

mod ad_share;
mod appointment;
pub mod autoreply;
mod consent;
mod conversation;
mod distribution;
mod erasure;
mod fence;
mod identity;
mod ids;
mod journey;
mod merge;
mod message;
mod note;
pub mod order;
mod person;
pub mod public;
mod quote;
pub mod relay;
mod sms;
mod suppression;
mod task;
mod template;
mod text;

pub use ad_share::{AdShare, effective_ad_share, shares_with_ads};
pub use appointment::{Appointment, AppointmentError, AppointmentState, ics};
pub use consent::{
    CommercialBasis, Consent, ConsentKind, ConsentSource, IzinYok, SyncState, commercial_allowed,
    commercial_basis, effective_consent,
};
pub use conversation::{ConvState, Conversation, Executor};
pub use distribution::{
    Candidate, Cause, Choice, DefaultRule, LeadFacts, Match, MemberPool, Method, RepProfile, Rule,
    SourceKind, choose, fold, rule_matches, source_kind,
};
pub use erasure::identity_hash;
pub use fence::{FenceCtx, FenceRefusal, SendIntent, may_send, reply_window, reply_window_open};
pub use identity::{
    Channel, Identity, IdentityChannel, IdentityError, MAX_WHATSAPP_USER_ID, channel_for_kind,
    conversation_channel, is_whatsapp_user_id, kinds_for_channel, normalise,
    public_channel_for_kind, scope_opaque,
};
pub use ids::{
    AssignmentId, ConsentId, ConversationId, IdentityId, JourneyEventId, JourneyId, MergeId,
    MessageId, NoteId, PersonId, PublicItemId, PublicSubjectId, RuleId, TaskId,
};
pub use journey::{
    ImportedJourney, InitialJourney, Journey, JourneyEffect, JourneyEvent, JourneyEventKind,
    JourneyPatch, JourneyStatus, LostReason, ReduceError, ReduceInput, ReducePolicy, Transition,
    begin_journey, import_journey, reduce, v1_journey_status,
};
pub use merge::{MergeConflict, MergeDecision, PersonView, decide_merge};
pub use message::{Author, Direction, Message, MsgStatus};
pub use note::Note;
pub use person::{EventSource, FirstTouch, Person, RecipientKind, Source};
pub use public::{
    AnswerState, AnsweredBy, CommentLabel, HandledReason, ItemEvent, ItemTransitionError,
    Moderation, PrivateRule, PublicItem, PublicKind, PublicRefusal, PublicRules, PublicSubject,
    SubjectKind, TextBounds, Visibility,
};
pub use quote::{Quote, QuoteError, QuoteState};
pub use relay::{Relay, RelayRefusal};
pub use sms::sms_segments;
pub use suppression::{Suppression, SuppressionReason};
pub use task::{Task, TaskStatus};
pub use template::{
    MAX_TEMPLATE_BODY, MAX_TEMPLATE_FOOTER, MAX_TEMPLATE_NAME, TemplateFault, check_template,
    fill_template, named_variables, template_value, template_variables,
};

fn epoch() -> time::OffsetDateTime {
    time::OffsetDateTime::UNIX_EPOCH
}

#[cfg(test)]
mod tests;
