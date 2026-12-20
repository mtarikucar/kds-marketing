//! Whether a person lets the workspace share their contact with an ad platform, as an audience
//! member. A purpose of its own: a permission to be contacted on a channel ([`crate::Consent`])
//! says nothing of it, and neither does this of that. No provider I/O.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::{ConsentId, ConsentSource, PersonId};

/// One immutable decision in a person's ad-sharing history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdShare {
    /// Decision identity.
    pub id: ConsentId,
    /// Person whose permission changed.
    pub person_id: PersonId,
    /// Given (`true`) or withdrawn.
    pub granted: bool,
    /// Origin of the decision.
    pub source: ConsentSource,
    /// Effective time, not insertion time.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// The decision that stands among `rows` (one person's, aliases included): the latest; a
/// withdrawal wins an equal-time tie, the id settles the rest.
pub fn effective_ad_share(rows: &[AdShare]) -> Option<&AdShare> {
    rows.iter().max_by_key(|r| (r.at, !r.granted, r.id))
}

/// Whether `rows` leave the person shared with ad platforms. No decision is no permission.
pub fn shares_with_ads(rows: &[AdShare]) -> bool {
    effective_ad_share(rows).is_some_and(|r| r.granted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;
    use uuid::Uuid;

    fn row(n: u128, granted: bool, at: OffsetDateTime) -> AdShare {
        AdShare {
            id: ConsentId::from(Uuid::from_u128(n)),
            person_id: PersonId::from(Uuid::from_u128(1)),
            granted,
            source: ConsentSource::Customer,
            at,
        }
    }

    #[test]
    fn the_latest_decision_stands_and_a_withdrawal_wins_a_tie() {
        let early = datetime!(2026-12-01 10:00 UTC);
        let late = datetime!(2026-12-02 10:00 UTC);
        assert!(!shares_with_ads(&[]));
        assert!(shares_with_ads(&[row(1, true, early)]));
        assert!(!shares_with_ads(&[
            row(1, true, early),
            row(2, false, late)
        ]));
        assert!(shares_with_ads(&[row(2, false, early), row(1, true, late)]));
        assert!(!shares_with_ads(&[row(9, true, late), row(1, false, late)]));
    }
}
