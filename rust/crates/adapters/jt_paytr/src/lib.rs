//! The PayTR adapter: the platform's own marketplace store at PayTR, behind the use cases'
//! [`PaymentDesk`] port (<https://dev.paytr.com/en>).
//!
//! | Port | PayTR |
//! |---|---|
//! | [`PaymentDesk::open`] | `POST /odeme/api/get-token` (iFrame API); the form is `/odeme/guvenli/<token>` |
//! | [`PaymentDesk::payment_notice`] | the store's notification address: `merchant_oid`, `status`, `total_amount`, `hash` |
//! | [`PaymentDesk::transfer`] | `POST /odeme/platform/transfer` (Platform Transfer) |
//! | [`PaymentDesk::transfer_notice`] | the store's transfer notification address: `trans_ids`, `hash` |
//! | [`PaymentDesk::refund`] | `POST /odeme/iade` |
//! | [`PaymentDesk::look`] | `POST /odeme/durum-sorgu`: `returns`, `submerchant_payments` |
//!
//! Every request and notice is signed with base64 HMAC-SHA256 under the store's key over the
//! fields in PayTR's own order with the store's salt; a signature is compared in constant time.
//! PayTR answers `{"status": ...}` with HTTP 200 whether it did the work or not. A transfer or a
//! refund whose answer never came is `Unknown`: it may have been done. No key, salt, IBAN or
//! payer is ever logged or quoted in an error.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, KeyInit, Mac};
use jt_app::ports::payments::{Charge, Moved, PaymentDesk, PaymentNotice, Transfer};
use jt_connector::ConnectorError;
use jt_outbound::{Egress, EgressError, EgressScope, Method};
use serde_json::{Value, json};
use sha2::Sha256;
use url::Url;

/// The hosts the adapter reaches, exactly the `paytr` entries of `jt_outbound::FIXED_HOSTS`.
pub const PAYTR_HOSTS: &[&str] = &["www.paytr.com"];

/// How long one call may take, connect to end of answer.
const CALL_TIMEOUT: Duration = Duration::from_secs(20);

/// The largest answer read, in bytes.
const MAX_ANSWER_BYTES: usize = 64 * 1024;

/// The longest piece of PayTR's own words quoted in a reason, in characters.
const MAX_QUOTED_CHARS: usize = 200;

/// The egress scope of every call.
const SCOPE: EgressScope = EgressScope::Connector("paytr");

/// The platform's store at PayTR (`JEETA_PAYTR_*`). `Debug` masks its secrets.
#[derive(Clone, PartialEq, Eq)]
pub struct Store {
    pub merchant_id: String,
    pub merchant_key: String,
    pub merchant_salt: String,
    /// Payments are PayTR's test payments: no money moves.
    pub test: bool,
}

impl fmt::Debug for Store {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Store")
            .field("merchant_id", &self.merchant_id)
            .field("test", &self.test)
            .finish_non_exhaustive()
    }
}

/// The adapter over the egress client and the platform's store.
#[derive(Debug)]
pub struct Paytr {
    egress: Arc<Egress>,
    base: Url,
    store: Store,
}

impl Paytr {
    pub fn new(egress: Arc<Egress>, store: Store) -> Paytr {
        let base = Url::parse("https://www.paytr.com").expect("a valid PayTR base URL");
        Paytr {
            egress,
            base,
            store,
        }
    }

    /// The adapter calling `base` instead of PayTR, for its tests.
    #[doc(hidden)]
    pub fn at(egress: Arc<Egress>, store: Store, base: Url) -> Paytr {
        Paytr {
            egress,
            base,
            store,
        }
    }

    fn mac(&self, signed: &str) -> Hmac<Sha256> {
        let mut mac = Hmac::<Sha256>::new_from_slice(self.store.merchant_key.as_bytes())
            .expect("HMAC takes a key of any length");
        mac.update(signed.as_bytes());
        mac
    }

    /// `fields` joined with the store's salt after them, signed.
    fn sign(&self, fields: &[&str]) -> String {
        let signed = format!("{}{}", fields.concat(), self.store.merchant_salt);
        STANDARD.encode(self.mac(&signed).finalize().into_bytes())
    }

    /// Whether `hash` is the store's signature of `signed`, compared in constant time.
    fn signed_by_store(&self, signed: &str, hash: &str) -> bool {
        STANDARD
            .decode(hash)
            .is_ok_and(|given| self.mac(signed).verify_slice(&given).is_ok())
    }

    /// Posts `form` to `path` and answers PayTR's JSON. `moves_money`: no answer is `Unknown`.
    async fn post(
        &self,
        path: &str,
        form: &[(&str, &str)],
        moves_money: bool,
    ) -> Result<Value, ConnectorError> {
        let url = self
            .base
            .join(path)
            .map_err(|_| ConnectorError::permanent("the PayTR address cannot take a path"))?;
        let lost = |why: &'static str| {
            if moves_money {
                ConnectorError::unknown("PayTR's answer never came: it may have been done")
            } else {
                ConnectorError::transient(why)
            }
        };
        let mut response = self
            .egress
            .prepare(Method::POST, url)
            .form(form)
            .timeout(CALL_TIMEOUT)
            .send(SCOPE)
            .await
            .map_err(|e| match e {
                EgressError::Transport(e) if !e.is_connect() => {
                    lost("the call to PayTR got no answer")
                }
                EgressError::HostNotAllowed { .. } | EgressError::Build(_) => {
                    ConnectorError::permanent("the call to PayTR could not be built")
                }
                _ => ConnectorError::transient("the call to PayTR could not connect"),
            })?;
        let mut raw = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| lost("PayTR's answer broke off"))?
        {
            if raw.len() + chunk.len() > MAX_ANSWER_BYTES {
                return Err(lost("PayTR's answer is too large"));
            }
            raw.extend_from_slice(&chunk);
        }
        let body: Value =
            serde_json::from_slice(&raw).map_err(|_| lost("PayTR did not answer JSON"))?;
        if body["status"] == "success" {
            return Ok(body);
        }
        if !body["status"].is_string() {
            return Err(lost("PayTR's answer names no outcome"));
        }
        let why: String = body["reason"]
            .as_str()
            .or_else(|| body["err_msg"].as_str())
            .unwrap_or("no reason given")
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_QUOTED_CHARS)
            .collect();
        Err(ConnectorError::permanent(format!("PayTR refused: {why}")))
    }
}

/// Kuruş as `lira.kuruş`, the way the basket and a refund are written.
fn lira(minor: i64) -> String {
    format!("{}.{:02}", minor / 100, minor % 100)
}

/// Whether PayTR lists anything in `v`: its documents call the same field an array and a string.
fn listed(v: &Value) -> bool {
    match v {
        Value::Array(items) => !items.is_empty(),
        Value::Object(items) => !items.is_empty(),
        Value::String(s) => !matches!(s.trim(), "" | "[]" | "{}" | "null"),
        _ => false,
    }
}

fn field(form: &[(String, String)], name: &str) -> Option<String> {
    form.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
}

fn form(body: &[u8]) -> Vec<(String, String)> {
    url::form_urlencoded::parse(body).into_owned().collect()
}

#[async_trait]
impl PaymentDesk for Paytr {
    async fn open(&self, charge: &Charge) -> Result<Url, ConnectorError> {
        let amount = charge.amount_minor.to_string();
        let basket =
            STANDARD.encode(json!([[charge.title, lira(charge.amount_minor), 1]]).to_string());
        let test = if self.store.test { "1" } else { "0" };
        // One payment, no instalments.
        let (no_instalment, most_instalments, currency) = ("1", "0", "TL");
        let (id, payer) = (self.store.merchant_id.as_str(), &charge.payer);
        let token = self.sign(&[
            id,
            &payer.ip,
            &charge.order_no,
            &payer.email,
            &amount,
            &basket,
            no_instalment,
            most_instalments,
            currency,
            test,
        ]);
        let answer = self
            .post(
                "/odeme/api/get-token",
                &[
                    ("merchant_id", id),
                    ("user_ip", &payer.ip),
                    ("merchant_oid", &charge.order_no),
                    ("email", &payer.email),
                    ("payment_amount", &amount),
                    ("paytr_token", &token),
                    ("user_basket", &basket),
                    ("debug_on", "0"),
                    ("no_installment", no_instalment),
                    ("max_installment", most_instalments),
                    ("user_name", &payer.name),
                    ("user_address", &payer.address),
                    ("user_phone", &payer.phone),
                    ("merchant_ok_url", charge.paid_url.as_str()),
                    ("merchant_fail_url", charge.failed_url.as_str()),
                    ("timeout_limit", "30"),
                    ("currency", currency),
                    ("test_mode", test),
                    ("lang", "tr"),
                ],
                false,
            )
            .await?;
        answer["token"]
            .as_str()
            .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_alphanumeric()))
            .and_then(|t| self.base.join(&format!("/odeme/guvenli/{t}")).ok())
            .ok_or_else(|| ConnectorError::transient("PayTR's answer names no payment form"))
    }

    fn payment_notice(&self, body: &[u8]) -> Option<PaymentNotice> {
        let form = form(body);
        let order_no = field(&form, "merchant_oid")?;
        let status = field(&form, "status")?;
        let total = field(&form, "total_amount")?;
        let signed = format!("{order_no}{}{status}{total}", self.store.merchant_salt);
        if !self.signed_by_store(&signed, &field(&form, "hash")?) {
            return None;
        }
        Some(PaymentNotice {
            order_no,
            paid: status == "success",
            collected_minor: total.parse().ok()?,
        })
    }

    async fn transfer(&self, t: &Transfer) -> Result<(), ConnectorError> {
        let (seller, total) = (t.seller_minor.to_string(), t.total_minor.to_string());
        let id = self.store.merchant_id.as_str();
        let token = self.sign(&[
            id,
            &t.order_no,
            &t.transfer_no,
            &seller,
            &total,
            &t.name,
            &t.iban,
        ]);
        self.post(
            "/odeme/platform/transfer",
            &[
                ("merchant_id", id),
                ("merchant_oid", &t.order_no),
                ("trans_id", &t.transfer_no),
                ("submerchant_amount", &seller),
                ("total_amount", &total),
                ("transfer_name", &t.name),
                ("transfer_iban", &t.iban),
                ("paytr_token", &token),
            ],
            true,
        )
        .await
        .map(|_| ())
    }

    fn transfer_notice(&self, body: &[u8]) -> Option<Vec<String>> {
        let form = form(body);
        // PayTR signs the list without the backslashes it may escape it with.
        let ids = field(&form, "trans_ids")?.replace('\\', "");
        let signed = format!("{ids}{}", self.store.merchant_salt);
        if !self.signed_by_store(&signed, &field(&form, "hash")?) {
            return None;
        }
        serde_json::from_str(&ids).ok()
    }

    async fn refund(&self, order_no: &str, amount_minor: i64) -> Result<(), ConnectorError> {
        let (id, amount) = (self.store.merchant_id.as_str(), lira(amount_minor));
        let token = self.sign(&[id, order_no, &amount]);
        self.post(
            "/odeme/iade",
            &[
                ("merchant_id", id),
                ("merchant_oid", order_no),
                ("return_amount", &amount),
                ("paytr_token", &token),
            ],
            true,
        )
        .await
        .map(|_| ())
    }

    async fn look(&self, order_no: &str) -> Result<Moved, ConnectorError> {
        let id = self.store.merchant_id.as_str();
        let token = self.sign(&[id, order_no]);
        let answer = self
            .post(
                "/odeme/durum-sorgu",
                &[
                    ("merchant_id", id),
                    ("merchant_oid", order_no),
                    ("paytr_token", &token),
                ],
                false,
            )
            .await?;
        Ok(Moved {
            back: listed(&answer["returns"]),
            shared: listed(&answer["submerchant_payments"]),
        })
    }
}
