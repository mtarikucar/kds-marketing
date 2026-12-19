//! The recipient's country for the business-recipient basis (`jt_outreach::business_channels`,
//! owner decision 2026-12-19: unknown country, no basis). Read from what is known of the person,
//! never assumed: the country the research named for the prospect they were promoted from, else
//! the calling code of one of their phone numbers, else the country domain of one of their email
//! addresses.

use jt_inbox::{Channel, IdentityChannel, Person, Source};

use crate::{error::AppError, ports::TenantRepos};

/// The country of `person`, when something known of them tells it.
pub(crate) async fn recipient_country(
    r: &mut dyn TenantRepos,
    person: &Person,
) -> Result<Option<String>, AppError> {
    if matches!(person.first_touch.source, Source::Prospect { .. })
        && let Some(p) = r.prospects().by_person(person.id).await?
        && p.country_given
    {
        return Ok(Some(p.country));
    }
    let identities = r.identities().list(person.id).await?;
    let phone = identities
        .iter()
        .filter(|i| i.active && i.channel == IdentityChannel::Phone)
        .find_map(|i| jt_outreach::country_of_phone(&i.value_normalized));
    if let Some(c) = phone {
        return Ok(Some(c.to_owned()));
    }
    Ok(identities
        .iter()
        .filter(|i| i.active && i.channel == IdentityChannel::Email)
        .find_map(|i| jt_outreach::country_of_email(&i.value_normalized)))
}

/// The channels the business-recipient basis covers for `person` when the workspace's policy
/// covers `workspace`: none when `workspace` is empty (nothing is read then), or the person's
/// country is unknown or has no rule.
pub(crate) async fn business_channels(
    r: &mut dyn TenantRepos,
    person: &Person,
    workspace: &[Channel],
) -> Result<Vec<Channel>, AppError> {
    if workspace.is_empty() {
        return Ok(Vec::new());
    }
    let country = recipient_country(r, person).await?;
    Ok(jt_outreach::business_channels(
        country.as_deref(),
        workspace,
    ))
}
