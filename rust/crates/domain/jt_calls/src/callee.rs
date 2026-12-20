//! Where the person called is, by the number dialled: the time zones of the number's calling
//! code, for the calling hours a call keeps there (`CallPolicy::callee_from` to `callee_to`), and
//! the countries whose law lets a business's own line be called for a commercial purpose without
//! prior consent ([`BUSINESS_LINE_COUNTRIES`]). A country is added by adding its row here; no
//! other code names a country.
//!
//! A calling code that spans several zones lists the two furthest apart: a call is inside the
//! hours only when it is inside them in every zone listed, so it is never early in the west nor
//! late in the east. A code not listed tells no zone, and the workspace's own zone is used.

/// Calling codes and the time zones their numbers are in (the furthest apart, at most two).
const ZONES: &[(&str, &[&str])] = &[
    ("1", &["America/New_York", "America/Los_Angeles"]),
    ("7", &["Europe/Moscow", "Asia/Vladivostok"]),
    ("20", &["Africa/Cairo"]),
    ("27", &["Africa/Johannesburg"]),
    ("30", &["Europe/Athens"]),
    ("31", &["Europe/Amsterdam"]),
    ("32", &["Europe/Brussels"]),
    ("33", &["Europe/Paris"]),
    ("34", &["Europe/Madrid"]),
    ("36", &["Europe/Budapest"]),
    ("39", &["Europe/Rome"]),
    ("40", &["Europe/Bucharest"]),
    ("41", &["Europe/Zurich"]),
    ("43", &["Europe/Vienna"]),
    ("44", &["Europe/London"]),
    ("45", &["Europe/Copenhagen"]),
    ("46", &["Europe/Stockholm"]),
    ("47", &["Europe/Oslo"]),
    ("48", &["Europe/Warsaw"]),
    ("49", &["Europe/Berlin"]),
    ("52", &["America/Mexico_City", "America/Tijuana"]),
    ("54", &["America/Argentina/Buenos_Aires"]),
    ("55", &["America/Sao_Paulo", "America/Rio_Branco"]),
    ("61", &["Australia/Sydney", "Australia/Perth"]),
    ("62", &["Asia/Jakarta", "Asia/Jayapura"]),
    ("63", &["Asia/Manila"]),
    ("64", &["Pacific/Auckland"]),
    ("65", &["Asia/Singapore"]),
    ("66", &["Asia/Bangkok"]),
    ("81", &["Asia/Tokyo"]),
    ("82", &["Asia/Seoul"]),
    ("84", &["Asia/Ho_Chi_Minh"]),
    ("86", &["Asia/Shanghai"]),
    ("90", &["Europe/Istanbul"]),
    ("91", &["Asia/Kolkata"]),
    ("92", &["Asia/Karachi"]),
    ("98", &["Asia/Tehran"]),
    ("212", &["Africa/Casablanca"]),
    ("234", &["Africa/Lagos"]),
    ("351", &["Europe/Lisbon"]),
    ("353", &["Europe/Dublin"]),
    ("358", &["Europe/Helsinki"]),
    ("359", &["Europe/Sofia"]),
    ("380", &["Europe/Kyiv"]),
    ("420", &["Europe/Prague"]),
    ("880", &["Asia/Dhaka"]),
    ("962", &["Asia/Amman"]),
    ("964", &["Asia/Baghdad"]),
    ("965", &["Asia/Kuwait"]),
    ("966", &["Asia/Riyadh"]),
    ("971", &["Asia/Dubai"]),
    ("972", &["Asia/Jerusalem"]),
    ("974", &["Asia/Qatar"]),
    ("994", &["Asia/Baku"]),
    ("995", &["Asia/Tbilisi"]),
    ("998", &["Asia/Tashkent"]),
];

/// Calling codes of the countries where a business's own line may be called for a commercial
/// purpose without prior consent, a refusal in the country's registry still refusing. Türkiye:
/// Ticari İletişim ve Ticari Elektronik İletiler Hakkında Yönetmelik m.6/3.
pub const BUSINESS_LINE_COUNTRIES: &[&str] = &["90"];

fn digits(e164: &str) -> Option<&str> {
    let d = e164.trim().strip_prefix('+')?;
    (!d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())).then_some(d)
}

/// The time zones of the number `e164` by its calling code; empty when the code tells none.
pub fn zones_of(e164: &str) -> &'static [&'static str] {
    let Some(d) = digits(e164) else {
        return &[];
    };
    ZONES
        .iter()
        .filter(|(code, _)| d.starts_with(code))
        .max_by_key(|(code, _)| code.len())
        .map_or(&[], |(_, zones)| *zones)
}

/// Whether the country of the number `e164` lets a business's own line be called for a
/// commercial purpose without prior consent.
pub fn business_line_allowed(e164: &str) -> bool {
    digits(e164).is_some_and(|d| BUSINESS_LINE_COUNTRIES.iter().any(|c| d.starts_with(c)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_tells_its_zones_by_the_longest_code() {
        assert_eq!(zones_of("+905321112233"), ["Europe/Istanbul"]);
        assert_eq!(zones_of("+3531234567"), ["Europe/Dublin"]);
        assert_eq!(zones_of("+12125550100").len(), 2);
        assert!(zones_of("+2991234").is_empty());
        assert!(zones_of("0532").is_empty());
    }

    #[test]
    fn only_a_listed_country_has_the_business_line_basis() {
        assert!(business_line_allowed("+905321112233"));
        assert!(!business_line_allowed("+4915112345678"));
        assert!(!business_line_allowed("nonsense"));
    }
}
