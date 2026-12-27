//! A customer-list audience (`jeeta_ads_audience_create`, `of.kind = customer_list`): the
//! workspace's own people, sent to the ad platform as hashes.
//!
//! Only a person whose standing ad-sharing decision is a yes goes
//! (`jeeta_inbox_ad_share_record`; [`jt_inbox::shares_with_ads`]). A permission to be contacted
//! on a channel is another purpose and sends no one. An erased person has no identity left to
//! send; a merged person's decisions count for the person they were merged into.
//!
//! What leaves Jeeta is the SHA-256 of a lowercased email and of a phone's digits with its
//! country code, never the values. Asked again under the same name the whole list is sent in
//! place of the old one, so whoever withdrew since leaves the audience.

use std::collections::BTreeMap;

use jt_capability::CapabilityId;
use jt_inbox::{AdShare, IdentityChannel, PersonId, shares_with_ads};
use sha2::{Digest, Sha256};

use super::reach::{AudienceCreated, ad_account, no_audiences};
use super::refuse;
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::connectors::{AudienceSpec, HashedContact};
use crate::usecases::Deps;
use crate::usecases::connector::provider_error;

/// The most people with a decision one list is read from.
const MAX_PEOPLE: u32 = 50_000;
/// How far a chain of merges is followed.
const MAX_MERGE_HOPS: usize = 16;

fn sha256_hex(value: &str) -> String {
    Sha256::digest(value.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The hash of an email as ad platforms match it: trimmed, lowercased. `None` when it is none.
pub(crate) fn email_hash(value: &str) -> Option<String> {
    let email = value.trim().to_lowercase();
    (email.contains('@') && !email.contains(char::is_whitespace)).then(|| sha256_hex(&email))
}

/// The hash of a phone as ad platforms match it: its digits, country code first, no leading
/// zeros. `None` for fewer than 8 or more than 15 digits.
pub(crate) fn phone_hash(value: &str) -> Option<String> {
    let digits: String = value.chars().filter(char::is_ascii_digit).collect();
    let digits = digits.trim_start_matches('0');
    (8..=15).contains(&digits.len()).then(|| sha256_hex(digits))
}

/// The person `id` stands for now: itself, or the one it was merged into.
async fn standing_person(
    r: &mut dyn TenantRepos,
    id: PersonId,
) -> Result<Option<jt_inbox::Person>, AppError> {
    let mut at = id;
    for _ in 0..MAX_MERGE_HOPS {
        let Some(person) = r.people().get(at).await? else {
            return Ok(None);
        };
        match person.merged_into {
            Some(next) => at = next,
            None => return Ok(Some(person)),
        }
    }
    Ok(None)
}

/// The members of the workspace's customer list: `(people, their hashed contacts)`.
pub(crate) async fn members(
    r: &mut dyn TenantRepos,
) -> Result<(usize, Vec<HashedContact>), AppError> {
    let mut decisions: BTreeMap<PersonId, Vec<AdShare>> = BTreeMap::new();
    for id in r.ad_shares().people(MAX_PEOPLE).await? {
        let Some(person) = standing_person(r, id).await? else {
            continue;
        };
        if person.erased_at.is_some() {
            continue;
        }
        let rows = r.ad_shares().list(id).await?;
        decisions.entry(person.id).or_default().extend(rows);
    }
    let mut people = 0;
    let mut out = Vec::new();
    for (person, rows) in decisions {
        if !shares_with_ads(&rows) {
            continue;
        }
        let identities = r.identities().list(person).await?;
        let mut emails: Vec<String> = identities
            .iter()
            .filter(|i| i.channel == IdentityChannel::Email)
            .filter_map(|i| email_hash(&i.value_normalized))
            .collect();
        let mut phones: Vec<String> = identities
            .iter()
            .filter(|i| i.channel == IdentityChannel::Phone)
            .filter_map(|i| phone_hash(&i.value_normalized))
            .collect();
        emails.sort();
        emails.dedup();
        phones.sort();
        phones.dedup();
        let rows = emails.len().max(phones.len());
        if rows == 0 {
            continue;
        }
        people += 1;
        let (mut emails, mut phones) = (emails.into_iter(), phones.into_iter());
        for _ in 0..rows {
            out.push(HashedContact {
                email_sha256: emails.next(),
                phone_sha256: phones.next(),
            });
        }
    }
    Ok((people, out))
}

/// Makes (or sends anew) customer-list audience `name` on ad account `capability_id`.
pub(super) async fn make(
    d: &Deps,
    ctx: &Ctx,
    capability_id: CapabilityId,
    name: String,
) -> Result<AudienceCreated, AppError> {
    let a = ad_account(d, ctx, capability_id).await?;
    let (people, list) = {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        members(r.as_mut()).await?
    };
    if list.is_empty() {
        return Err(refuse(
            "no_one_shares_with_ads",
            "no person with an email or a phone has said they may be shared with ad platforms",
        ));
    }
    let standing = a
        .writer
        .audiences(&a.credential, &a.public)
        .await
        .map_err(|e| provider_error(a.provider, e))?
        .ok_or_else(no_audiences)?;
    let (audience_id, replace) = match standing.into_iter().find(|s| s.name == name) {
        Some(same) if same.kind == "custom" => (same.id, true),
        Some(_) => {
            return Err(refuse(
                "name_taken_by_another_audience",
                "an audience of another kind already has this name",
            ));
        }
        None => {
            let id = a
                .writer
                .create_audience(&a.credential, &a.public, &name, &AudienceSpec::CustomerList)
                .await
                .map_err(|e| provider_error(a.provider, e))?
                .ok_or_else(no_audiences)?;
            (id, false)
        }
    };
    let session = (d.ids.uuid().as_u128() & u128::from(u64::MAX >> 1)) as u64;
    let fill = a
        .writer
        .fill_audience(
            &a.credential,
            &a.public,
            &audience_id,
            session,
            &list,
            replace,
        )
        .await
        .map_err(|e| provider_error(a.provider, e))?
        .ok_or_else(no_audiences)?;
    super::book::list_sent(d, ctx, &audience_id, &name, people).await?;
    Ok(AudienceCreated {
        capability_id: a.id,
        audience_id,
        name,
        people_sent: Some(people),
        platform: Some(fill),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contacts_are_normalised_before_they_are_hashed() {
        let hash = email_hash("  A@B.co ").unwrap();
        assert_eq!(hash, email_hash("a@b.co").unwrap());
        assert_eq!(hash.len(), 64);
        assert!(
            hash.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        assert_eq!(email_hash("not an email"), None);
        assert_eq!(
            phone_hash("+90 (532) 111 22 33"),
            phone_hash("00905321112233")
        );
        assert_eq!(
            phone_hash("+905321112233").unwrap(),
            sha256_hex("905321112233")
        );
        assert_eq!(phone_hash("12345"), None);
    }
}
