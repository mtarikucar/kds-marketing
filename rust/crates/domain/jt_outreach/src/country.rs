//! The country layer of the business-recipient basis (owner decision 2026-12-19: "ülke
//! bilinmiyorsa kapalı olsun"). Whether a business may get a commercial message without its
//! consent is a matter of the recipient's country's law, so the basis counts only where the
//! recipient's country is known and a rule for that country says on which channels it holds
//! ([`COUNTRY_RULES`]); the workspace's own choice (`OutreachPolicy::b2b_basis`) can only narrow
//! it. A recipient whose country is unknown, or of a country no rule names yet, gets commercial
//! messages on consent only. A country is added by adding its rule here, nothing else changes.
//!
//! The recipient's country is read from what is known of them ([`country_of_phone`],
//! [`country_of_email`]; the use case also takes a prospect's country when the research named
//! it), never assumed.

use jt_inbox::Channel;

use crate::B2B_BASIS_CHANNELS;

/// What one country's law lets a business recipient be written to without consent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CountryRule {
    /// ISO 3166-1 alpha-2, upper case.
    pub country: &'static str,
    /// The channels the business-recipient basis may cover there.
    pub business_basis: &'static [Channel],
    /// Whether the recipient's address must be looked up in the country's registry (Türkiye's
    /// İYS) before the first send on the basis.
    pub registry_lookup: bool,
}

/// The countries with a rule. Türkiye: a trader's or craftsman's address may be written to
/// without prior consent (Ticari İletişim ve Ticari Elektronik İletiler Yönetmeliği m.6/3),
/// with the İYS lookup Jeeta already makes.
pub const COUNTRY_RULES: &[CountryRule] = &[CountryRule {
    country: "TR",
    business_basis: B2B_BASIS_CHANNELS,
    registry_lookup: true,
}];

/// The rule of `country`, when it has one.
pub fn country_rule(country: &str) -> Option<&'static CountryRule> {
    let country = country.trim();
    COUNTRY_RULES
        .iter()
        .find(|r| r.country.eq_ignore_ascii_case(country))
}

/// The channels the business-recipient basis covers for a recipient of `country` (`None`:
/// unknown) when the workspace chose `workspace`: those both the country's rule and the workspace
/// allow, in the workspace's order; none for an unknown country or one without a rule.
pub fn business_channels(country: Option<&str>, workspace: &[Channel]) -> Vec<Channel> {
    let Some(rule) = country.and_then(country_rule) else {
        return Vec::new();
    };
    workspace
        .iter()
        .copied()
        .filter(|c| rule.business_basis.contains(c))
        .collect()
}

/// Calling codes and their country, for the countries a phone number tells for sure (a code
/// shared by several countries, such as `+1` or `+7`, tells none).
const CALLING_CODES: &[(&str, &str)] = &[
    ("90", "TR"),
    ("44", "GB"),
    ("49", "DE"),
    ("33", "FR"),
    ("31", "NL"),
    ("32", "BE"),
    ("39", "IT"),
    ("34", "ES"),
    ("351", "PT"),
    ("41", "CH"),
    ("43", "AT"),
    ("45", "DK"),
    ("46", "SE"),
    ("47", "NO"),
    ("48", "PL"),
    ("30", "GR"),
    ("353", "IE"),
    ("358", "FI"),
    ("994", "AZ"),
    ("995", "GE"),
    ("971", "AE"),
    ("966", "SA"),
    ("974", "QA"),
    ("965", "KW"),
    ("20", "EG"),
    ("91", "IN"),
    ("92", "PK"),
    ("61", "AU"),
    ("81", "JP"),
    ("82", "KR"),
    ("86", "CN"),
    ("55", "BR"),
    ("52", "MX"),
];

/// The country of an E.164 phone number (`+905…`), when its calling code tells one.
pub fn country_of_phone(e164: &str) -> Option<&'static str> {
    let digits = e164.trim().strip_prefix('+')?;
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    CALLING_CODES
        .iter()
        .filter(|(code, _)| digits.starts_with(code))
        .max_by_key(|(code, _)| code.len())
        .map(|(_, country)| *country)
}

/// Country-code domains used as generic names (`.io`, `.co`, `.ai` …): they tell no country.
const GENERIC_CC_DOMAINS: &[&str] = &[
    "io", "co", "ai", "me", "tv", "ly", "fm", "gg", "to", "ws", "cc", "app", "sh", "so", "xyz",
];

/// The country of an email address by its domain's country code (`kafe@ornek.com.tr`: `TR`),
/// when it has one that is not used generically; `.uk` is `GB`.
pub fn country_of_email(address: &str) -> Option<String> {
    let domain = address.trim().rsplit_once('@')?.1;
    let tld = domain.trim_end_matches('.').rsplit('.').next()?;
    if tld.len() != 2
        || !tld.bytes().all(|b| b.is_ascii_alphabetic())
        || GENERIC_CC_DOMAINS.contains(&tld.to_ascii_lowercase().as_str())
    {
        return None;
    }
    let cc = tld.to_ascii_uppercase();
    Some(if cc == "UK" { "GB".to_owned() } else { cc })
}
