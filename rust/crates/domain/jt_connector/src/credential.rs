//! The credentials a connector capability is reached with. Sealed, never shown.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

use crate::Masked;

/// Mandatory mailbox encryption mode; there is no plaintext variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailTls {
    Implicit,
    StartTls,
}

/// Who issued a mailbox's OAuth sign-in: the mailbox is reached over IMAP and SMTP with
/// `XOAUTH2`, an access token the refresh token is exchanged for at the provider's token endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailOAuthProvider {
    /// Gmail and Google Workspace (`https://mail.google.com/`).
    Google,
    /// Outlook, Hotmail and Microsoft 365 (`IMAP.AccessAsUser.All`, `SMTP.Send`).
    Microsoft,
}

impl MailOAuthProvider {
    /// Its key, also the sealed form's: `google` or `microsoft`.
    pub fn key(self) -> &'static str {
        match self {
            MailOAuthProvider::Google => "google",
            MailOAuthProvider::Microsoft => "microsoft",
        }
    }
}

/// A mailbox signed in with its provider instead of a password. The refresh token is private.
/// `renew_by` is when the refresh token is exchanged again so that a provider rotating it
/// (Microsoft's last 90 days from issue) never lets it lapse; it shows as the credential's
/// `expires_at`, which the token renewal job reads. Missing reads as `None` (renewed at once).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailOAuth {
    pub provider: MailOAuthProvider,
    pub refresh_token: String,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub renew_by: Option<OffsetDateTime>,
}

impl fmt::Debug for MailOAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MailOAuth")
            .field("provider", &self.provider)
            .field("refresh_token", &Masked)
            .field("renew_by", &self.renew_by)
            .finish()
    }
}

/// What an adapter authenticates with, one variant per credential shape (spec §6.1: "kimlik
/// bilgileri mühürlü").
///
/// `Serialize`/`Deserialize` exist only so the value can be sealed into
/// `capabilities.connector_sealed` (and `oauth_pending.assets_sealed`) and read back: the serial
/// form carries every secret and must never be returned, logged or written to the ledger. `Debug`
/// masks every secret as `***`; [`Credential::redact_for_public`] gives what may be shown.
///
/// The sealed form is tagged by `kind` ([`Credential::kind`]) and tolerant on read: an unknown
/// field is ignored, and a missing optional field reads as `None` (or no scopes). A missing
/// secret or identifying field does not read: such a blob cannot reach the provider anyway.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum Credential {
    /// SMTP/IMAP credentials, sealed together. The login and password are private. A mailbox
    /// signed in with Google or Microsoft holds `oauth` and an empty password; missing reads as
    /// `None` (a password mailbox).
    #[serde(rename = "mailbox")]
    Mailbox {
        smtp_host: String,
        smtp_port: u16,
        imap_host: String,
        imap_port: u16,
        username: String,
        password: String,
        from_address: String,
        tls: MailTls,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        oauth: Option<MailOAuth>,
    },
    /// A user access token from an OAuth flow (Meta user token, Instagram login, X).
    #[serde(rename = "oauth")]
    OAuth {
        access_token: String,
        /// Missing reads as `None`.
        #[serde(default)]
        refresh_token: Option<String>,
        /// When the access token stops working, when the provider said. Missing reads as `None`.
        #[serde(default, with = "time::serde::rfc3339::option")]
        expires_at: Option<OffsetDateTime>,
        /// The scopes granted. Missing reads as none.
        #[serde(default)]
        scopes: Vec<String>,
    },
    /// A Facebook Page access token (no refresh token, does not expire on its own).
    #[serde(rename = "page_token")]
    PageToken { page_id: String, token: String },
    /// An Instagram professional account and the business's token that reaches it, from Meta's
    /// "Instagram API with Unified Login" (a business integration system user access token of
    /// Facebook Login for Business). A shape of its own, never inferred: the token looks like any
    /// Facebook token and its permissions carry the names Facebook Login's do
    /// (`instagram_basic`, …), but its `/me` is the business's system user, not a person, a Page
    /// or the account, so every call names `account_id`.
    #[serde(rename = "instagram_account")]
    InstagramAccount {
        /// The Instagram professional account (`user_id` of Instagram Login, the id webhooks name).
        account_id: String,
        token: String,
        /// The permissions granted. Missing reads as none.
        #[serde(default)]
        scopes: Vec<String>,
        /// When the token stops working, when the provider said: it is not renewed, the account
        /// is connected again. Missing reads as `None` (it does not expire on its own).
        #[serde(default, with = "time::serde::rfc3339::option")]
        expires_at: Option<OffsetDateTime>,
        /// The business portfolio that granted it (`client_business_id`). Missing reads as `None`.
        #[serde(default)]
        business_id: Option<String>,
    },
    /// A WhatsApp Cloud API phone number and its access token.
    #[serde(rename = "whatsapp_cloud")]
    WhatsAppCloud {
        phone_number_id: String,
        token: String,
        /// The WhatsApp Business Account. Missing reads as `None`.
        #[serde(default)]
        waba_id: Option<String>,
        /// When the token stops working, when the provider said: a Facebook Login user's token
        /// (about 60 days) has one and is renewed like the user's; a system user's token has
        /// none and does not expire on its own. Missing reads as `None`.
        #[serde(default, with = "time::serde::rfc3339::option")]
        expires_at: Option<OffsetDateTime>,
    },
    /// A NetGSM SMS API sub-user and the approved sender name.
    #[serde(rename = "netgsm_sms")]
    NetgsmSms {
        usercode: String,
        password: String,
        msgheader: String,
    },
    /// A NetGSM Netsantral (PBX) user.
    #[serde(rename = "netgsm_pbx")]
    NetgsmPbx {
        username: String,
        password: String,
        /// Missing reads as `None`.
        #[serde(default)]
        trunk: Option<String>,
        /// Missing reads as `None`.
        #[serde(default)]
        pbxnum: Option<String>,
    },
    /// A NetGSM İYS (consent registry) user and the brand code.
    #[serde(rename = "netgsm_iys")]
    NetgsmIys {
        usercode: String,
        password: String,
        brand_code: String,
    },
    /// The key of an API user at Netsipp (NetGSM's cloud PBX), the account's service number and the
    /// one of its outside lines this line calls through, by name. The key opens the whole PBX.
    #[serde(rename = "netsipp_pbx")]
    NetsippPbx {
        service: String,
        key: String,
        /// As the PBX lists it.
        trunk: String,
    },
    /// The API key of a Verimor cloud PBX and the one of its numbers this line calls from. The key
    /// opens the whole PBX; several lines may hold it, each with a number of its own.
    #[serde(rename = "verimor_pbx")]
    VerimorPbx {
        key: String,
        /// As the PBX lists it (`908501234567`).
        number: String,
    },
    /// A bearer token for an endpoint the capability names (a shop's MCP endpoint, kept in
    /// `connector_public.endpoint`). The token is private.
    #[serde(rename = "bearer")]
    Bearer { token: String },
}

impl Credential {
    /// The stable key of the variant, which is also the `kind` tag of the sealed form:
    /// `"mailbox"`, `"oauth"`, `"page_token"`, `"instagram_account"`, `"whatsapp_cloud"`, `"netgsm_sms"`,
    /// `"netgsm_pbx"`, `"netgsm_iys"`, `"netsipp_pbx"`, `"verimor_pbx"` or `"bearer"`.
    pub fn kind(&self) -> &'static str {
        match self {
            Credential::Mailbox { .. } => "mailbox",
            Credential::OAuth { .. } => "oauth",
            Credential::PageToken { .. } => "page_token",
            Credential::InstagramAccount { .. } => "instagram_account",
            Credential::WhatsAppCloud { .. } => "whatsapp_cloud",
            Credential::NetgsmSms { .. } => "netgsm_sms",
            Credential::NetgsmPbx { .. } => "netgsm_pbx",
            Credential::NetgsmIys { .. } => "netgsm_iys",
            Credential::NetsippPbx { .. } => "netsipp_pbx",
            Credential::VerimorPbx { .. } => "verimor_pbx",
            Credential::Bearer { .. } => "bearer",
        }
    }

    /// Whether the credential stops working within `within` of `now` (or already has): only an
    /// `OAuth`, `InstagramAccount` or `WhatsAppCloud` token with a known `expires_at` at or before `now + within`.
    /// Every other credential has no expiry of its own and answers `false`.
    pub fn expires_soon(&self, now: OffsetDateTime, within: Duration) -> bool {
        match self {
            Credential::OAuth {
                expires_at: Some(at),
                ..
            }
            | Credential::InstagramAccount {
                expires_at: Some(at),
                ..
            }
            | Credential::WhatsAppCloud {
                expires_at: Some(at),
                ..
            } => *at - now <= within,
            _ => false,
        }
    }

    /// The non-secret facts of the credential, fit for `connector_public`: its `kind`, and
    /// - `Mailbox`: its hosts, ports and `from_address`; signed in with a provider, also
    ///   `sign_in` (`google`, `microsoft`) and `expires_at` (when its refresh token is renewed);
    /// - `OAuth`: `expires_at` (RFC 3339, or `null`) and `scopes`;
    /// - `PageToken`: `page_id`;
    /// - `InstagramAccount`: `account_id`, `expires_at` (RFC 3339, or `null`), `scopes`, and
    ///   `business_id` when known;
    /// - `WhatsAppCloud`: `phone_number_id`, and `waba_id` and `expires_at` (RFC 3339) when known;
    /// - `NetgsmSms`: `usercode` and `msgheader`;
    /// - `NetgsmPbx`: `username`, and `trunk` and `pbxnum` when known;
    /// - `NetgsmIys`: `usercode` and `brand_code`;
    /// - `NetsippPbx`: `service` and `trunk`;
    /// - `VerimorPbx`: `number`;
    /// - `Bearer`: nothing but its kind.
    ///
    /// Never a token, a refresh token, a login or a password.
    pub fn redact_for_public(&self) -> Value {
        let mut facts = Map::new();
        facts.insert("kind".to_owned(), json!(self.kind()));
        let mut put = |key: &str, value: Value| {
            facts.insert(key.to_owned(), value);
        };
        match self {
            Credential::Mailbox {
                smtp_host,
                smtp_port,
                imap_host,
                imap_port,
                from_address,
                oauth,
                ..
            } => {
                put("smtp_host", json!(smtp_host));
                put("smtp_port", json!(smtp_port));
                put("imap_host", json!(imap_host));
                put("imap_port", json!(imap_port));
                put("from_address", json!(from_address));
                if let Some(oauth) = oauth {
                    put("sign_in", json!(oauth.provider.key()));
                    let renew_by = oauth.renew_by.and_then(|at| at.format(&Rfc3339).ok());
                    put("expires_at", json!(renew_by));
                }
            }
            Credential::OAuth {
                expires_at, scopes, ..
            } => {
                let expires_at = expires_at.and_then(|at| at.format(&Rfc3339).ok());
                put("expires_at", json!(expires_at));
                put("scopes", json!(scopes));
            }
            Credential::PageToken { page_id, .. } => put("page_id", json!(page_id)),
            Credential::InstagramAccount {
                account_id,
                scopes,
                expires_at,
                business_id,
                ..
            } => {
                let expires_at = expires_at.and_then(|at| at.format(&Rfc3339).ok());
                put("account_id", json!(account_id));
                put("expires_at", json!(expires_at));
                put("scopes", json!(scopes));
                if let Some(business_id) = business_id {
                    put("business_id", json!(business_id));
                }
            }
            Credential::WhatsAppCloud {
                phone_number_id,
                waba_id,
                expires_at,
                ..
            } => {
                put("phone_number_id", json!(phone_number_id));
                if let Some(waba_id) = waba_id {
                    put("waba_id", json!(waba_id));
                }
                if let Some(at) = expires_at.and_then(|at| at.format(&Rfc3339).ok()) {
                    put("expires_at", json!(at));
                }
            }
            Credential::NetgsmSms {
                usercode,
                msgheader,
                ..
            } => {
                put("usercode", json!(usercode));
                put("msgheader", json!(msgheader));
            }
            Credential::NetgsmPbx {
                username,
                trunk,
                pbxnum,
                ..
            } => {
                put("username", json!(username));
                if let Some(trunk) = trunk {
                    put("trunk", json!(trunk));
                }
                if let Some(pbxnum) = pbxnum {
                    put("pbxnum", json!(pbxnum));
                }
            }
            Credential::NetgsmIys {
                usercode,
                brand_code,
                ..
            } => {
                put("usercode", json!(usercode));
                put("brand_code", json!(brand_code));
            }
            Credential::NetsippPbx { service, trunk, .. } => {
                put("service", json!(service));
                put("trunk", json!(trunk));
            }
            Credential::VerimorPbx { number, .. } => put("number", json!(number)),
            Credential::Bearer { .. } => {}
        }
        Value::Object(facts)
    }
}

/// The account a Netsipp line is held by: the PBX's service number and the line's name there, since
/// a name is the PBX's own and several lines may be of one PBX.
pub fn netsipp_account(service: &str, trunk: &str) -> String {
    format!("{service}/{trunk}")
}

/// `Some(***)` for a present secret, `None` for an absent one.
fn masked(secret: &Option<String>) -> Option<Masked> {
    secret.as_ref().map(|_| Masked)
}

/// Every secret field (tokens, refresh tokens, logins, passwords) prints as `***`; the rest as
/// is.
impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Credential::Mailbox {
                smtp_host,
                smtp_port,
                imap_host,
                imap_port,
                from_address,
                tls,
                oauth,
                ..
            } => f
                .debug_struct("Mailbox")
                .field("smtp_host", smtp_host)
                .field("smtp_port", smtp_port)
                .field("imap_host", imap_host)
                .field("imap_port", imap_port)
                .field("username", &Masked)
                .field("password", &Masked)
                .field("from_address", from_address)
                .field("tls", tls)
                .field("oauth", oauth)
                .finish(),
            Credential::OAuth {
                access_token: _,
                refresh_token,
                expires_at,
                scopes,
            } => f
                .debug_struct("OAuth")
                .field("access_token", &Masked)
                .field("refresh_token", &masked(refresh_token))
                .field("expires_at", expires_at)
                .field("scopes", scopes)
                .finish(),
            Credential::PageToken { page_id, token: _ } => f
                .debug_struct("PageToken")
                .field("page_id", page_id)
                .field("token", &Masked)
                .finish(),
            Credential::InstagramAccount {
                account_id,
                token: _,
                scopes,
                expires_at,
                business_id,
            } => f
                .debug_struct("InstagramAccount")
                .field("account_id", account_id)
                .field("token", &Masked)
                .field("scopes", scopes)
                .field("expires_at", expires_at)
                .field("business_id", business_id)
                .finish(),
            Credential::WhatsAppCloud {
                phone_number_id,
                token: _,
                waba_id,
                expires_at,
            } => f
                .debug_struct("WhatsAppCloud")
                .field("phone_number_id", phone_number_id)
                .field("token", &Masked)
                .field("waba_id", waba_id)
                .field("expires_at", expires_at)
                .finish(),
            Credential::NetgsmSms {
                usercode,
                password: _,
                msgheader,
            } => f
                .debug_struct("NetgsmSms")
                .field("usercode", usercode)
                .field("password", &Masked)
                .field("msgheader", msgheader)
                .finish(),
            Credential::NetgsmPbx {
                username,
                password: _,
                trunk,
                pbxnum,
            } => f
                .debug_struct("NetgsmPbx")
                .field("username", username)
                .field("password", &Masked)
                .field("trunk", trunk)
                .field("pbxnum", pbxnum)
                .finish(),
            Credential::NetgsmIys {
                usercode,
                password: _,
                brand_code,
            } => f
                .debug_struct("NetgsmIys")
                .field("usercode", usercode)
                .field("password", &Masked)
                .field("brand_code", brand_code)
                .finish(),
            Credential::NetsippPbx {
                service,
                key: _,
                trunk,
            } => f
                .debug_struct("NetsippPbx")
                .field("service", service)
                .field("key", &Masked)
                .field("trunk", trunk)
                .finish(),
            Credential::VerimorPbx { key: _, number } => f
                .debug_struct("VerimorPbx")
                .field("key", &Masked)
                .field("number", number)
                .finish(),
            Credential::Bearer { token: _ } => {
                f.debug_struct("Bearer").field("token", &Masked).finish()
            }
        }
    }
}
