//! The connector ports of `jt_app`, implemented by [`NetgsmConnector`] over the modules beside
//! this one.

use async_trait::async_trait;
use jt_app::ports::connectors::{
    CallReceipt, Connector, ConsentRow, ConsentSync, DeliveryReports, DeliveryStatus,
    InboundEventDraft, IysAnswer, SendReceipt, SmsConsentFilter, SmsSender, Telephony,
};
use jt_connector::{ConnectorError, Credential, ProbeResult, Provider};
use serde_json::Value;
use time::OffsetDateTime;

use crate::credential::NetsippCred;
use crate::{NETGSM_HOSTS, NetgsmConnector, iys, netsipp, probe, santral, sms};

#[async_trait]
impl Connector for NetgsmConnector {
    fn provider(&self) -> Provider {
        Provider::Netgsm
    }

    fn hosts(&self) -> &'static [&'static str] {
        NETGSM_HOSTS
    }

    async fn probe(&self, cred: &Credential, public: &Value) -> ProbeResult {
        probe::probe(self, cred, public).await
    }

    /// NetGSM credentials are entered by hand and never expire on their own: nothing to renew.
    async fn refresh(&self, _cred: &Credential) -> Result<Option<Credential>, ConnectorError> {
        Ok(None)
    }
}

#[async_trait]
impl SmsSender for NetgsmConnector {
    async fn send(
        &self,
        cred: &Credential,
        to: &str,
        text: &str,
        reference: Option<&str>,
        filter: SmsConsentFilter,
    ) -> Result<SendReceipt, ConnectorError> {
        sms::send(self, cred, to, text, reference, filter).await
    }
}

#[async_trait]
impl DeliveryReports for NetgsmConnector {
    async fn report(
        &self,
        cred: &Credential,
        job_ids: &[String],
    ) -> Result<Vec<DeliveryStatus>, ConnectorError> {
        sms::report(self, cred, job_ids).await
    }

    async fn inbox(
        &self,
        cred: &Credential,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> Result<Vec<InboundEventDraft>, ConnectorError> {
        sms::inbox(self, cred, from, to).await
    }
}

/// Whether `cred` is a Netsipp account's; Netsantral's otherwise.
fn is_netsipp(cred: &Credential) -> bool {
    matches!(cred, Credential::NetsippPbx { .. })
}

#[async_trait]
impl Telephony for NetgsmConnector {
    async fn click_to_call(
        &self,
        cred: &Credential,
        public: &Value,
        from_ext: &str,
        to: &str,
    ) -> Result<CallReceipt, ConnectorError> {
        if is_netsipp(cred) {
            return netsipp::click_to_call(self, cred, public, from_ext, to).await;
        }
        santral::click_to_call(self, cred, public, from_ext, to).await
    }

    async fn hangup(&self, cred: &Credential, call_id: &str) -> Result<(), ConnectorError> {
        if is_netsipp(cred) {
            return netsipp::hangup(self, cred, call_id).await;
        }
        santral::hangup(self, cred, call_id).await
    }

    async fn transfer(
        &self,
        cred: &Credential,
        call_id: &str,
        to_ext: &str,
    ) -> Result<(), ConnectorError> {
        if is_netsipp(cred) {
            return netsipp::transfer(self, cred, call_id, to_ext).await;
        }
        santral::transfer(self, cred, call_id, to_ext).await
    }

    async fn call_records(
        &self,
        cred: &Credential,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> Result<Vec<InboundEventDraft>, ConnectorError> {
        NetgsmConnector::call_records(self, cred, from, to).await
    }

    /// The names of a Netsipp account's outside lines; Netsantral lists none.
    async fn numbers(&self, cred: &Credential) -> Result<Vec<String>, ConnectorError> {
        let held = NetsippCred::of(cred, "list its lines")?;
        netsipp::trunks(self, &held).await
    }
}

#[async_trait]
impl ConsentSync for NetgsmConnector {
    async fn add(
        &self,
        cred: &Credential,
        rows: &[ConsentRow],
    ) -> Result<SendReceipt, ConnectorError> {
        iys::add(self, cred, rows).await
    }

    async fn search(
        &self,
        cred: &Credential,
        recipient: &str,
        channel: &str,
    ) -> Result<IysAnswer, ConnectorError> {
        Ok(match self.iys_search(cred, recipient, channel).await? {
            iys::IysStatus::Granted => IysAnswer::Granted,
            iys::IysStatus::Refused => IysAnswer::Refused,
            iys::IysStatus::Absent => IysAnswer::Absent,
        })
    }
}
