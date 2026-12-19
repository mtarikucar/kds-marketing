use jt_inbox::Channel;
use jt_outreach::*;

#[test]
fn an_unknown_country_gets_no_business_basis() {
    let all = B2B_BASIS_CHANNELS;
    assert!(business_channels(None, all).is_empty());
    // A country without a rule yet: consent only.
    assert!(business_channels(Some("DE"), all).is_empty());
    assert_eq!(business_channels(Some("tr"), all), all.to_vec());
    // The workspace narrows, never widens.
    assert_eq!(
        business_channels(Some("TR"), &[Channel::Email]),
        vec![Channel::Email]
    );
}

#[test]
fn the_country_is_read_from_a_phone_or_an_email_never_assumed() {
    assert_eq!(country_of_phone("+905321112233"), Some("TR"));
    assert_eq!(country_of_phone("+35312345678"), Some("IE"));
    assert_eq!(country_of_phone("+12025550100"), None);
    assert_eq!(country_of_phone("05321112233"), None);
    assert_eq!(country_of_email("kafe@ornek.com.tr").as_deref(), Some("TR"));
    assert_eq!(country_of_email("a@b.co.uk").as_deref(), Some("GB"));
    assert_eq!(country_of_email("a@b.com"), None);
    assert_eq!(country_of_email("a@studio.io"), None);
}
