//! Who else an email reply goes to: `cc` (named to everyone on the email) and `bcc` (named to
//! nobody). Bare addresses, each once, never the conversation's own recipient nor the mailbox it
//! is sent from. A person erased, or suppressed on email, gets no copy.
use jt_capability::Capability;
use jt_inbox::{Channel, IdentityChannel, normalise};
use serde_json::{Value, json};

use crate::error::{AppError, ErrorCode};
use crate::ports::TenantRepos;

/// The most people one email may be copied to, `cc` and `bcc` together.
pub const MAX_COPIES: usize = 20;

/// The people an email is copied to.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Copies {
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
}

impl Copies {
    /// `cc` and `bcc` as given (`a@example.com` or `Ada <a@example.com>`), without the email's own
    /// recipient `to`, the mailbox `cap` and repeats, so the addresses of an email being answered
    /// can be passed as they are. One that is no address is `VALIDATION` on its field.
    pub(crate) fn of(
        cc: &[String],
        bcc: &[String],
        to: &str,
        cap: &Capability,
    ) -> Result<Self, AppError> {
        let own = cap.external_id.as_deref().unwrap_or_default();
        let mut seen: Vec<String> = [to, own]
            .iter()
            .filter_map(|a| normalise(IdentityChannel::Email, a).ok())
            .collect();
        let mut read = |field: &str, given: &[String]| -> Result<Vec<String>, AppError> {
            let mut out = Vec::new();
            for address in given {
                let address = normalise(IdentityChannel::Email, bare(address))
                    .ok()
                    .filter(|a| !a.contains(['<', '>', ',', ';', ':', '"', '(', ')']))
                    .ok_or_else(|| {
                        AppError::validation("not an email address", json!({ "field": field }))
                    })?;
                if !seen.contains(&address) {
                    seen.push(address.clone());
                    out.push(address);
                }
            }
            Ok(out)
        };
        let copies = Copies {
            cc: read("cc", cc)?,
            bcc: read("bcc", bcc)?,
        };
        if copies.all().count() > MAX_COPIES {
            return Err(refused_on("too_many_copies"));
        }
        Ok(copies)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.cc.is_empty() && self.bcc.is_empty()
    }

    pub(crate) fn all(&self) -> impl Iterator<Item = &String> {
        self.cc.iter().chain(&self.bcc)
    }
}

/// `VALIDATION` on `cc`, for `reason`.
pub(crate) fn refused_on(reason: &str) -> AppError {
    AppError::validation(
        "this message cannot be copied to others",
        json!({ "field": "cc", "reason": reason }),
    )
}

/// The addresses queued send `intent` is copied to.
pub(crate) fn of_intent(intent: &Value) -> Vec<String> {
    ["cc", "bcc"]
        .iter()
        .filter_map(|key| intent["mail"][*key].as_array())
        .flatten()
        .filter_map(|a| a.as_str().map(str::to_owned))
        .collect()
}

/// `FORBIDDEN` when one of `addresses` is an erased person's (`erased_identity`) or of somebody
/// suppressed on email (`copy_recipient_suppressed`).
pub(crate) async fn allowed(
    r: &mut dyn TenantRepos,
    addresses: impl Iterator<Item = &String>,
) -> Result<(), AppError> {
    for address in addresses {
        super::erasure::check_identity(r, IdentityChannel::Email, address).await?;
        let Some(person) = r
            .people()
            .find_by_identity(IdentityChannel::Email, address)
            .await?
        else {
            continue;
        };
        if r.suppressions()
            .list(person.id)
            .await?
            .iter()
            .any(|s| s.channel == Channel::Email)
        {
            let reason = "copy_recipient_suppressed";
            return Err(AppError {
                code: ErrorCode::Forbidden,
                message: reason.into(),
                details: json!({ "reason": reason, "address": address }),
            });
        }
    }
    Ok(())
}

/// The address in `Name <address>`, or the text itself.
pub(crate) fn bare(field: &str) -> &str {
    match (field.rfind('<'), field.rfind('>')) {
        (Some(a), Some(b)) if a < b => &field[a + 1..b],
        _ => field.trim(),
    }
}

/// The people an address header names, in order: each one's display name (blank when it gives
/// none) and address, normalised. What is no address is left out.
pub(crate) fn people(header: &str) -> Vec<(String, String)> {
    let mut parts = vec![String::new()];
    let mut quoted = false;
    for c in header.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' | ';' if !quoted => parts.push(String::new()),
            _ => {
                if let Some(last) = parts.last_mut() {
                    last.push(c);
                }
            }
        }
    }
    parts
        .iter()
        .filter_map(|part| {
            let address = normalise(IdentityChannel::Email, bare(part)).ok()?;
            let name = part.rfind('<').map_or("", |at| part[..at].trim());
            Some((name.to_owned(), address))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::people;

    #[test]
    fn an_address_header_names_its_people() {
        let of = |h: &str| people(h);
        let pair = |n: &str, a: &str| (n.to_owned(), a.to_owned());
        assert_eq!(
            of("\"Doe, Ada\" <Ada@Example.com>, b@example.com; Can <c@example.com>"),
            [
                pair("Doe, Ada", "ada@example.com"),
                pair("", "b@example.com"),
                pair("Can", "c@example.com")
            ]
        );
        assert!(of("undisclosed-recipients:;").is_empty());
        assert!(of("").is_empty());
    }
}
