//! The Meta credentials, by what they authenticate as, and the capability's kind and account as
//! the use cases hand them in `public`.

use std::fmt;

use jt_connector::{ConnectorError, Credential, Provider};
use serde_json::Value;

use crate::MetaConnector;
use crate::graph::{Auth, GraphApp, node, wrong_credential};
use crate::messaging::{INSTAGRAM_MESSAGES_SCOPE, UNIFIED_MESSAGES_SCOPE};
use crate::oauth::is_instagram_login;

/// A Meta credential, by what it authenticates as. `Debug` masks every token.
#[derive(Clone, Copy)]
pub(crate) enum MetaCred<'a> {
    /// A Page token, its page's id as recorded with it.
    Page { page_id: &'a str, token: &'a str },
    /// A Facebook Login user token, or a pasted token of unknown kind (Graph `/me` says what it
    /// is: a pasted Page token's `/me` is its page).
    User { token: &'a str },
    /// An Instagram Login token (see the crate docs), for `graph.instagram.com`.
    Instagram { token: &'a str },
    /// A business's token of Instagram Unified Login (see the crate docs), for
    /// `graph.facebook.com`: its `/me` is a system user, so every call names the account.
    InstagramAccount { account_id: &'a str, token: &'a str },
    /// A WhatsApp Cloud number and the token it is reached with.
    WhatsApp {
        phone_number_id: &'a str,
        token: &'a str,
        waba_id: Option<&'a str>,
    },
}

impl<'a> MetaCred<'a> {
    /// `cred` as a Meta credential; `Permanent` for a NetGSM one (it cannot `what` on Meta).
    pub(crate) fn of(cred: &'a Credential, what: &str) -> Result<MetaCred<'a>, ConnectorError> {
        match cred {
            Credential::PageToken { page_id, token } => Ok(MetaCred::Page { page_id, token }),
            Credential::OAuth {
                access_token,
                scopes,
                ..
            } if is_instagram_login(access_token, scopes) => Ok(MetaCred::Instagram {
                token: access_token,
            }),
            Credential::OAuth { access_token, .. } => Ok(MetaCred::User {
                token: access_token,
            }),
            Credential::InstagramAccount {
                account_id, token, ..
            } => Ok(MetaCred::InstagramAccount { account_id, token }),
            Credential::WhatsAppCloud {
                phone_number_id,
                token,
                waba_id,
                ..
            } => Ok(MetaCred::WhatsApp {
                phone_number_id,
                token,
                waba_id: waba_id.as_deref(),
            }),
            other => Err(wrong_credential(other, what)),
        }
    }

    /// [`MetaCred::of`] for a capability of `kind`: an [`MetaCred::InstagramAccount`] reaches its
    /// Instagram account only, so with any other kind it is `Permanent`, never taken for a Page's
    /// or a person's token.
    pub(crate) fn for_kind(
        cred: &'a Credential,
        kind: &str,
        what: &str,
    ) -> Result<MetaCred<'a>, ConnectorError> {
        match MetaCred::of(cred, what)? {
            MetaCred::InstagramAccount { .. } if !matches!(kind, "instagram" | "instagram_dm") => {
                Err(ConnectorError::permanent(format!(
                    "an Instagram account's token cannot {what} for another kind"
                )))
            }
            cred => Ok(cred),
        }
    }

    /// The token, whatever the variant.
    pub(crate) fn token(&self) -> &'a str {
        match self {
            MetaCred::Page { token, .. }
            | MetaCred::User { token }
            | MetaCred::Instagram { token }
            | MetaCred::InstagramAccount { token, .. }
            | MetaCred::WhatsApp { token, .. } => token,
        }
    }
}

/// Prints the variant and the ids, every token as `***`.
impl fmt::Debug for MetaCred<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MetaCred::Page { page_id, .. } => f
                .debug_struct("Page")
                .field("page_id", page_id)
                .field("token", &crate::Masked)
                .finish(),
            MetaCred::User { .. } => f
                .debug_struct("User")
                .field("token", &crate::Masked)
                .finish(),
            MetaCred::Instagram { .. } => f
                .debug_struct("Instagram")
                .field("token", &crate::Masked)
                .finish(),
            MetaCred::InstagramAccount { account_id, .. } => f
                .debug_struct("InstagramAccount")
                .field("account_id", account_id)
                .field("token", &crate::Masked)
                .finish(),
            MetaCred::WhatsApp {
                phone_number_id,
                waba_id,
                ..
            } => f
                .debug_struct("WhatsApp")
                .field("phone_number_id", phone_number_id)
                .field("token", &crate::Masked)
                .field("waba_id", waba_id)
                .finish(),
        }
    }
}

/// Where an Instagram account reached without a Page is called: the same edges under the account's
/// node, on `graph.instagram.com` with an Instagram Login token or on `graph.facebook.com` with a
/// Unified Login one. `Debug` masks the token.
pub(crate) enum AccountApi<'a> {
    Login { token: &'a str },
    Unified { app: GraphApp, token: &'a str },
}

impl fmt::Debug for AccountApi<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            AccountApi::Login { .. } => "Login",
            AccountApi::Unified { .. } => "Unified",
        };
        f.debug_struct(name).field("token", &crate::Masked).finish()
    }
}

impl<'a> AccountApi<'a> {
    /// How `cred` reaches the account of `public`, and that account's node: the id the capability
    /// holds (else `me`) with an Instagram Login token, the credential's own account with a
    /// Unified Login one (whose `me` is no account). `None` for any other credential.
    pub(crate) fn of(
        connector: &MetaConnector,
        cred: MetaCred<'a>,
        public: &'a Value,
    ) -> Result<Option<(AccountApi<'a>, &'a str)>, ConnectorError> {
        Ok(match cred {
            MetaCred::Instagram { token } => {
                let account = match account_of(public) {
                    Some(account) => node(account)?,
                    None => "me",
                };
                Some((AccountApi::Login { token }, account))
            }
            MetaCred::InstagramAccount { account_id, token } => {
                let app = connector.graph_app()?;
                Some((AccountApi::Unified { app, token }, node(account_id)?))
            }
            _ => None,
        })
    }

    pub(crate) fn url(
        &self,
        connector: &MetaConnector,
        segments: &[&str],
        query: &[(&str, &str)],
    ) -> url::Url {
        match self {
            AccountApi::Login { .. } => connector.instagram_url(segments, query),
            AccountApi::Unified { app, .. } => connector.graph_url(&app.version, segments, query),
        }
    }

    pub(crate) fn auth(&self) -> Auth<'_> {
        match self {
            AccountApi::Login { token } => Auth::Bearer(token),
            AccountApi::Unified { app, token } => app.auth(token),
        }
    }

    /// The permission the account's direct messages need under this login.
    pub(crate) fn messages_scope(&self) -> &'static str {
        match self {
            AccountApi::Login { .. } => INSTAGRAM_MESSAGES_SCOPE,
            AccountApi::Unified { .. } => UNIFIED_MESSAGES_SCOPE,
        }
    }
}

/// The reason every operation that depends on the kind refuses a `public` without a Meta kind.
pub(crate) const KIND_MISSING: &str = "kind_key missing";

/// The capability's kind, as the use cases hand it in `public["kind_key"]`: one of the kinds Meta
/// serves, else `Permanent` ([`KIND_MISSING`]). Never guessed from the credential: a Page token
/// reaches a page and its Instagram account alike, and a guess would act on the wrong one.
pub(crate) fn kind_of(public: &Value) -> Result<&str, ConnectorError> {
    public["kind_key"]
        .as_str()
        .filter(|kind| Provider::Meta.kinds().contains(kind))
        .ok_or_else(|| ConnectorError::permanent(KIND_MISSING))
}

/// The scopes of the grant behind `cred`: a Facebook, Instagram or Unified Login token's own; a Page
/// token's, those the use cases recorded with it (`public["access"]["scopes"]`, written anew with
/// every credential sealed). A pasted token's grant is not known: none. An earlier connection's
/// scopes kept in `public["asset"]` outlive the token they came with, so they are not its grant.
pub(crate) fn granted_scopes<'a>(cred: &'a Credential, public: &'a Value) -> Vec<&'a str> {
    match cred {
        Credential::OAuth { scopes, .. } | Credential::InstagramAccount { scopes, .. } => {
            scopes.iter().map(String::as_str).collect()
        }
        _ => public["access"]["scopes"]
            .as_array()
            .map(|scopes| scopes.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default(),
    }
}

/// The capability's account, as the use cases hand it in `public["external_id"]`.
pub(crate) fn account_of(public: &Value) -> Option<&str> {
    public["external_id"]
        .as_str()
        .map(str::trim)
        .filter(|a| !a.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_masks_every_token() {
        let creds = [
            Credential::PageToken {
                page_id: "1234567890".into(),
                token: "EAAB-page-SECRET".into(),
            },
            Credential::OAuth {
                access_token: "EAAB-user-SECRET".into(),
                refresh_token: None,
                expires_at: None,
                scopes: vec![],
            },
            Credential::OAuth {
                access_token: "IGAA-login-SECRET".into(),
                refresh_token: None,
                expires_at: None,
                scopes: vec!["instagram_business_basic".into()],
            },
            Credential::WhatsAppCloud {
                phone_number_id: "5555555555".into(),
                token: "EAAB-wa-SECRET".into(),
                waba_id: Some("4444444444".into()),
                expires_at: None,
            },
            Credential::InstagramAccount {
                account_id: "17841400000000001".into(),
                token: "EAAB-unified-SECRET".into(),
                scopes: vec!["instagram_basic".into()],
                expires_at: None,
                business_id: None,
            },
        ];
        let mut variants = Vec::new();
        for cred in &creds {
            let meta = MetaCred::of(cred, "test").unwrap();
            for printed in [format!("{meta:?}"), format!("{meta:#?}")] {
                assert!(!printed.contains("SECRET"), "{printed}");
                assert!(printed.contains("***"), "{printed}");
            }
            variants.push(
                format!("{meta:?}")
                    .split([' ', '{'])
                    .next()
                    .unwrap()
                    .to_owned(),
            );
        }
        assert_eq!(
            variants,
            ["Page", "User", "Instagram", "WhatsApp", "InstagramAccount"]
        );
        let api = AccountApi::Login {
            token: "IGAA-login-SECRET",
        };
        assert_eq!(format!("{api:?}"), "Login { token: *** }");
        assert!(format!("{:?}", MetaCred::of(&creds[0], "t").unwrap()).contains("1234567890"));
        assert!(format!("{:?}", MetaCred::of(&creds[3], "t").unwrap()).contains("5555555555"));
    }

    #[test]
    fn a_unified_token_is_told_by_its_marker_and_serves_its_account_only() {
        let scopes = vec![
            "instagram_basic".to_owned(),
            "instagram_manage_messages".into(),
        ];
        // The same token and scopes as a Facebook Login user's: only the stored shape differs.
        let user = Credential::OAuth {
            access_token: "EAAB-1".into(),
            refresh_token: None,
            expires_at: None,
            scopes: scopes.clone(),
        };
        let unified = Credential::InstagramAccount {
            account_id: "17841400000000001".into(),
            token: "EAAB-1".into(),
            scopes,
            expires_at: None,
            business_id: None,
        };
        assert!(matches!(
            MetaCred::of(&user, "t").unwrap(),
            MetaCred::User { .. }
        ));
        for kind in ["instagram", "instagram_dm"] {
            assert!(matches!(
                MetaCred::for_kind(&unified, kind, "t").unwrap(),
                MetaCred::InstagramAccount { .. }
            ));
        }
        for kind in ["facebook_page", "messenger", "meta_ads", "whatsapp_cloud"] {
            let e = MetaCred::for_kind(&unified, kind, "publish").unwrap_err();
            assert_eq!(e.kind(), "permanent", "{kind}");
            assert!(MetaCred::for_kind(&user, kind, "publish").is_ok());
        }
    }

    #[test]
    fn the_kind_is_one_meta_serves() {
        assert_eq!(
            kind_of(&serde_json::json!({ "kind_key": "messenger" })).unwrap(),
            "messenger"
        );
        for public in [
            serde_json::json!({}),
            serde_json::json!({ "kind_key": null }),
            serde_json::json!({ "kind_key": 3 }),
            serde_json::json!({ "kind_key": "sms_line" }),
            serde_json::json!({ "kind_key": "Messenger" }),
            serde_json::json!(null),
        ] {
            let e = kind_of(&public).unwrap_err();
            assert_eq!(
                (e.kind(), e.reason()),
                ("permanent", Some(KIND_MISSING)),
                "{public}"
            );
        }
    }
}
