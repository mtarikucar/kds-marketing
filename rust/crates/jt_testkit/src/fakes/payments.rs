//! A payment desk a test drives (`ports::payments`): it remembers what it was asked, and answers
//! money calls from a script.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use async_trait::async_trait;
use jt_app::ports::payments::{Charge, Moved, PaymentDesk, PaymentNotice, Transfer};
use jt_connector::ConnectorError;
use url::Url;

use super::state::lock;

/// Notices are `order_no,paid|failed,kuruş` and, for transfers, the numbers joined with `,`; a
/// body starting with `forged` is not the company's.
#[derive(Default)]
pub struct ScriptedDesk {
    pub charges: Mutex<Vec<Charge>>,
    pub transfers: Mutex<Vec<Transfer>>,
    pub refunds: Mutex<Vec<(String, i64)>>,
    /// What became of the payments, by order number.
    pub moved: Mutex<HashMap<String, Moved>>,
    /// What the next transfers and refunds answer; `Ok` once it is empty.
    pub answers: Mutex<VecDeque<ConnectorError>>,
}

impl ScriptedDesk {
    pub fn fail_next(&self, e: ConnectorError) {
        lock(&self.answers).push_back(e);
    }

    /// Notes what became of a payment, as if the company had done it.
    pub fn note(&self, order_no: &str, what: impl FnOnce(&mut Moved)) {
        what(lock(&self.moved).entry(order_no.to_owned()).or_default());
    }

    fn answer(&self) -> Result<(), ConnectorError> {
        lock(&self.answers).pop_front().map_or(Ok(()), Err)
    }
}

fn genuine(body: &[u8]) -> Option<&str> {
    std::str::from_utf8(body)
        .ok()
        .filter(|b| !b.starts_with("forged"))
}

#[async_trait]
impl PaymentDesk for ScriptedDesk {
    async fn open(&self, charge: &Charge) -> Result<Url, ConnectorError> {
        lock(&self.charges).push(charge.clone());
        Ok(Url::parse("https://pay.test/form").expect("a valid test URL"))
    }
    fn payment_notice(&self, body: &[u8]) -> Option<PaymentNotice> {
        let mut parts = genuine(body)?.split(',');
        Some(PaymentNotice {
            order_no: parts.next()?.to_owned(),
            paid: parts.next()? == "paid",
            collected_minor: parts.next()?.parse().ok()?,
        })
    }
    async fn transfer(&self, transfer: &Transfer) -> Result<(), ConnectorError> {
        lock(&self.transfers).push(transfer.clone());
        self.answer()?;
        self.note(&transfer.order_no, |m| m.shared = true);
        Ok(())
    }
    fn transfer_notice(&self, body: &[u8]) -> Option<Vec<String>> {
        Some(genuine(body)?.split(',').map(str::to_owned).collect())
    }
    async fn refund(&self, order_no: &str, amount_minor: i64) -> Result<(), ConnectorError> {
        lock(&self.refunds).push((order_no.to_owned(), amount_minor));
        self.answer()?;
        self.note(order_no, |m| m.back = true);
        Ok(())
    }
    async fn look(&self, order_no: &str) -> Result<Moved, ConnectorError> {
        Ok(lock(&self.moved).get(order_no).copied().unwrap_or_default())
    }
}
