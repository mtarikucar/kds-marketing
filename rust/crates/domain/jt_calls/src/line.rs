//! How a workspace gets a phone line, for a person who has never set one up: what each way
//! (one's own mobile phone, a provider's line) costs, needs and gives ([`RECIPES`]), where the
//! workspace is on that way ([`LineSetup`]), and the proof that the worker's own phone rang
//! ([`LineTest`]).

use jt_capability::CapabilityId;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// The kind of a line that is the caller's own mobile phone: no provider, no account. The person
/// dials, and writes how the call went.
pub const OWN_PHONE: &str = "own_phone";

/// The PBX of NetGSM.
pub const NETGSM_PBX: &str = "netgsm_pbx";

/// The cloud PBX NetGSM sells to new customers.
pub const NETSIPP_PBX: &str = "netsipp_pbx";

/// The cloud PBX of Verimor.
pub const VERIMOR_PBX: &str = "verimor_pbx";

/// The kinds a rep's call goes through, the preferred ones first: a provider's line, which
/// records and takes calls that come in, before one's own phone.
pub const REP_LINES: &[&str] = &[NETGSM_PBX, NETSIPP_PBX, VERIMOR_PBX, OWN_PHONE];

/// What a line brings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gives {
    Outbound,
    Inbound,
    Recording,
    /// The person called sees the business's number, not the caller's own.
    BusinessNumber,
}

/// A paper the provider asks for before it opens the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Paper {
    IdCard,
    TaxCertificate,
    SignatureCircular,
    EDevlet,
}

/// What a way costs, as its provider lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Price {
    /// In kurus, a month; 0 is free.
    pub monthly_minor: i64,
    /// `None` when its page does not say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vat_included: Option<bool>,
    /// Paid for the whole year at once.
    pub paid_yearly: bool,
    /// The day the price was read, `YYYY-MM-DD`.
    pub as_of: &'static str,
}

/// One way to a phone line. The panel draws the setup from this and agents read it: a new
/// provider is a new row, not a new screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LineRecipe {
    /// The capability kind it ends in.
    pub kind: &'static str,
    /// The provider's name as people know it; empty for one's own phone.
    pub brand: &'static str,
    pub gives: &'static [Gives],
    /// `None`: the provider lists no price to a new customer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<Price>,
    /// Where a new customer applies; none when the provider sells it to nobody new.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apply_url: Option<&'static str>,
    /// Where the account's own page is: the keys, the number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_url: Option<&'static str>,
    /// Where credit is loaded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topup_url: Option<&'static str>,
    pub papers: &'static [Paper],
    /// How many outside lines the plan has. Ringing one's own mobile first takes two.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<u8>,
}

/// Every way to a line, the simplest first.
pub const RECIPES: &[LineRecipe] = &[
    LineRecipe {
        kind: OWN_PHONE,
        brand: "",
        gives: &[Gives::Outbound],
        price: Some(Price {
            monthly_minor: 0,
            vat_included: Some(true),
            paid_yearly: false,
            as_of: "2026-12-25",
        }),
        apply_url: None,
        account_url: None,
        topup_url: None,
        papers: &[],
        lines: None,
    },
    LineRecipe {
        kind: NETGSM_PBX,
        brand: "NetGSM Netsantral",
        gives: &[
            Gives::Outbound,
            Gives::Inbound,
            Gives::Recording,
            Gives::BusinessNumber,
        ],
        price: None,
        apply_url: None,
        account_url: Some("https://portal.netgsm.com.tr"),
        topup_url: Some("https://portal.netgsm.com.tr"),
        papers: &[],
        lines: None,
    },
    LineRecipe {
        kind: NETSIPP_PBX,
        brand: "NetGSM Netsipp",
        // Netsipp records only as a product of its own.
        gives: &[Gives::Outbound, Gives::Inbound, Gives::BusinessNumber],
        price: Some(Price {
            monthly_minor: 48_300,
            vat_included: None,
            paid_yearly: false,
            as_of: "2026-12-25",
        }),
        apply_url: Some("https://portal.netsipp.com/register"),
        account_url: Some("https://portal.netsipp.com"),
        topup_url: None,
        papers: &[Paper::EDevlet],
        lines: Some(1),
    },
    LineRecipe {
        kind: VERIMOR_PBX,
        brand: "Verimor Bulut Santral",
        gives: &[
            Gives::Outbound,
            Gives::Inbound,
            Gives::Recording,
            Gives::BusinessNumber,
        ],
        price: Some(Price {
            monthly_minor: 47_800,
            vat_included: Some(false),
            paid_yearly: true,
            as_of: "2026-12-25",
        }),
        apply_url: Some("https://oim.verimor.com.tr/abonelik-basvurusu"),
        account_url: Some("https://oim.verimor.com.tr/switch/domain/edit"),
        topup_url: None,
        papers: &[
            Paper::IdCard,
            Paper::TaxCertificate,
            Paper::SignatureCircular,
            Paper::EDevlet,
        ],
        lines: Some(2),
    },
];

/// The way that ends in `kind`, if there is one.
pub fn recipe(kind: &str) -> Option<&'static LineRecipe> {
    RECIPES.iter().find(|r| r.kind == kind)
}

/// How far a workspace is on the way it chose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupStage {
    #[default]
    Chosen,
    /// The application is with the provider: a number takes a day or more, and the person comes
    /// back to where they left.
    Applied,
}

/// The way to a line a workspace is on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineSetup {
    /// The kind of the [`LineRecipe`].
    pub kind: String,
    #[serde(default)]
    pub stage: SetupStage,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
}

/// The last time a worker had a line ring their own phone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineTest {
    pub line: CapabilityId,
    /// The phone or extension that was rung.
    pub phone: String,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// What the person said: it rang, it did not; `None` until they say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rang: Option<bool>,
}

/// Seconds between two tests by one worker: the phone may still be ringing.
pub const TEST_GAP_S: i64 = 30;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rep_line_has_a_way_to_it() {
        for kind in REP_LINES {
            assert!(recipe(kind).is_some(), "{kind}");
        }
        assert_eq!(RECIPES.len(), REP_LINES.len());
        assert!(RECIPES.iter().all(|r| r.gives.contains(&Gives::Outbound)));
    }
}
