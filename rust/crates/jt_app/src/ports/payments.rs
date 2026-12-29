//! The desk that takes the money of a module sold on the showcase (`usecases::showcase`): the
//! platform's own marketplace store at a payment company. The buyer pays the store, the store
//! sends the seller its share, and the company's commission comes out of what stays.
//!
//! Contracts every adapter keeps:
//! - Amounts are kuruş. No card number ever reaches Jeeta: the buyer types it on the company's
//!   own page.
//! - A notice counts only when its signature holds ([`PaymentDesk::payment_notice`],
//!   [`PaymentDesk::transfer_notice`] answer `None` otherwise).
//! - [`PaymentDesk::transfer`] and [`PaymentDesk::refund`] move money: a call whose answer never
//!   came is `Unknown` and is never repeated blindly: [`PaymentDesk::look`] says first whether
//!   the money moved.

use async_trait::async_trait;
use jt_connector::ConnectorError;
use url::Url;

/// Who pays, as the payment company asks for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Payer {
    pub name: String,
    pub email: String,
    pub phone: String,
    pub address: String,
    /// The address the payer's browser calls from.
    pub ip: String,
}

/// One payment to take.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Charge {
    /// The order's number at the payment company: letters and digits, at most 64.
    pub order_no: String,
    /// What the payer reads on the form.
    pub title: String,
    pub amount_minor: i64,
    pub payer: Payer,
    /// Where the browser goes after a payment that worked, and after one that did not.
    pub paid_url: Url,
    pub failed_url: Url,
}

/// What the company says of a payment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentNotice {
    pub order_no: String,
    pub paid: bool,
    /// What was collected, in kuruş.
    pub collected_minor: i64,
}

/// What became of a payment that was collected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Moved {
    /// Money of it went back to the card.
    pub back: bool,
    /// The seller's share of it was sent.
    pub shared: bool,
}

/// A seller's share to send.
#[derive(Clone, PartialEq, Eq)]
pub struct Transfer {
    pub order_no: String,
    /// This transfer's own number: letters and digits, at most 60.
    pub transfer_no: String,
    pub seller_minor: i64,
    /// What the buyer paid.
    pub total_minor: i64,
    /// The account's holder.
    pub name: String,
    pub iban: String,
}

#[async_trait]
pub trait PaymentDesk: Send + Sync {
    /// Opens a payment and answers the page the payer types the card on.
    async fn open(&self, charge: &Charge) -> Result<Url, ConnectorError>;
    /// Reads a payment's notice (a form body); `None` when it is not the company's.
    fn payment_notice(&self, body: &[u8]) -> Option<PaymentNotice>;
    /// Asks for the seller's share to be sent; not before the day after the payment.
    async fn transfer(&self, transfer: &Transfer) -> Result<(), ConnectorError>;
    /// Reads the notice that transfers arrived (their numbers); `None` when it is not the
    /// company's.
    fn transfer_notice(&self, body: &[u8]) -> Option<Vec<String>>;
    /// Gives `amount_minor` of an order back to the card it came from.
    async fn refund(&self, order_no: &str, amount_minor: i64) -> Result<(), ConnectorError>;
    /// Asks what became of the money of a collected payment.
    async fn look(&self, order_no: &str) -> Result<Moved, ConnectorError>;
}
