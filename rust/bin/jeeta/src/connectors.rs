//! The provider adapters the server runs: Meta (`jt_meta`), NetGSM (`jt_netgsm`), X (`jt_x`),
//! TikTok (`jt_tiktok`), LinkedIn (`jt_linkedin`), Google (`jt_google`) and mail (`jt_mail`),
//! each sending to its production hosts through the one egress client the server builds, behind
//! the use cases' [`ConnectorRegistry`] port.
//!
//! Each adapter is offered for exactly the operations it implements:
//!
//! | provider | connector | OAuth | SMS, calls, consent, delivery reports | publishing, counters | messaging, lead-gen | ad campaigns, ad statuses |
//! |---|---|---|---|---|---|---|
//! | Meta | ✓ | ✓ | — | ✓ | ✓ | ✓ |
//! | NetGSM | ✓ | — (credentials by hand) | ✓ | — | — | — |
//! | X | ✓ | ✓ | — | ✓ | — | — |
//! | TikTok | ✓ | ✓ | — | ✓ | messaging (a business account's direct messages, and their read-back, `chat_reader`) | ✓ |
//! | LinkedIn | ✓ | ✓ | — | ✓ | — | — |
//! | Google | ✓ | ✓ | — | — | — | ✓ |
//! | Telegram | ✓ | — (a bot's token by hand) | — | — | messaging (a workspace's own bot) | — |
//! | Verimor | ✓ | — (an API key by hand) | calls | — | — | — |
//!
//! Mail additionally offers `MailSender` and `MailboxPoller`, each scoped by the call's workspace.
//! A workspace's own shop over MCP (`jt_mcp_client`, `Provider::Mcp`) is a connector (its probe)
//! and the automatic replies' shop client (`shop`); it needs no platform configuration, and
//! reaches only the tenant host its capability names.
//! The inbox's automatic replies' model (`jt_claude`, the Claude API) is offered only when the
//! platform's key is configured (`JEETA_ANTHROPIC_API_KEY`); without it `reply_model` is `None`.
//! The showcase's payments (`jt_paytr`, PayTR) are offered only when the platform's store is
//! configured (`JEETA_PAYTR_MERCHANT_ID`); without it `payments` is `None`.
//!
//! (the same matrix `jt_testkit::fakes::ScriptedRegistry` offers, so the use cases' tests never
//! count on more than production has). The OAuth flows need the platform's provider apps
//! ([`PlatformAppConfig`], from the environment: `crate::config::EnvPlatformApps`), read at call
//! time; without one they answer `CONFLICT` "provider app not configured".

use std::sync::Arc;

use jt_app::ports::connectors::{
    AdBudgetWriter, AdCampaignWriter, ChatReader, Connector, ConnectorRegistry, ConsentSync,
    ConversionReporter, DeliveryReports, InsightsReader, LeadGenFetcher, MailSender, MailboxPoller,
    MessagingSender, OAuthProvider, PlatformAppConfig, PublicPoller, PublicSurface, Publisher,
    SmsSender, Telephony,
};
use jt_app::ports::draft_model::DraftModel;
use jt_app::ports::payments::PaymentDesk;
use jt_app::ports::reply_model::ReplyModel;
use jt_app::ports::shop::ShopClient;
use jt_app::ports::wake::AgentWaker;
use jt_claude::{ClaudeBases, ClaudeModel};
use jt_connector::Provider;
use jt_google::{GoogleBases, GoogleConnector};
use jt_linkedin::{LinkedinBases, LinkedinConnector};
use jt_mail::MailConnector;
use jt_mcp_client::McpClient;
use jt_meta::{MetaBases, MetaConnector};
use jt_netgsm::{NetgsmBases, NetgsmConnector};
use jt_outbound::Egress;
use jt_paytr::Paytr;
use jt_telegram::{TelegramBases, TelegramConnector};
use jt_tiktok::{TiktokBases, TiktokConnector};
use jt_verimor::{VerimorBases, VerimorConnector};
use jt_wake::{EgressWaker, WakeBases};
use jt_x::{XBases, XConnector};

/// The registry of the production adapters over `egress` (the client whose tenant tier
/// the use cases' host registry fills), reading the platform's provider apps from `apps` at call
/// time.
pub fn registry(
    egress: Arc<Egress>,
    apps: Arc<dyn PlatformAppConfig>,
    auto_reply: Option<&crate::config::AutoReplyModel>,
    paytr: Option<&jt_paytr::Store>,
) -> Arc<dyn ConnectorRegistry> {
    // The inbox's automatic replies' model, only with the platform's key (`JEETA_ANTHROPIC_API_KEY`).
    let reply_model = auto_reply.and_then(|a| {
        ClaudeModel::new(
            Arc::clone(&egress),
            ClaudeBases::production(),
            a.key.clone(),
            &a.model,
        )
        .map(Arc::new)
    });
    Arc::new(ProviderRegistry {
        reply_model,
        paytr: paytr.map(|store| Arc::new(Paytr::new(Arc::clone(&egress), store.clone()))),
        meta: Arc::new(MetaConnector::new(
            Arc::clone(&egress),
            MetaBases::production(),
            Arc::clone(&apps),
        )),
        netgsm: Arc::new(NetgsmConnector::new(
            Arc::clone(&egress),
            NetgsmBases::production(),
        )),
        mail: Arc::new(MailConnector::new(Arc::clone(&egress)).with_apps(Arc::clone(&apps))),
        mcp: Arc::new(McpClient::new(Arc::clone(&egress))),
        mcp_tools: Arc::new(
            McpClient::new(Arc::clone(&egress)).with_timeout(jt_mcp_client::TOOL_TIMEOUT),
        ),
        x: Arc::new(XConnector::new(
            Arc::clone(&egress),
            XBases::production(),
            Arc::clone(&apps),
        )),
        tiktok: Arc::new(TiktokConnector::new(
            Arc::clone(&egress),
            TiktokBases::production(),
            Arc::clone(&apps),
        )),
        linkedin: Arc::new(LinkedinConnector::new(
            Arc::clone(&egress),
            LinkedinBases::production(),
            Arc::clone(&apps),
        )),
        telegram: Arc::new(TelegramConnector::new(
            Arc::clone(&egress),
            TelegramBases::production(),
            Arc::clone(&apps),
        )),
        verimor: Arc::new(VerimorConnector::new(
            Arc::clone(&egress),
            VerimorBases::production(),
            Arc::clone(&apps),
        )),
        google: Arc::new(GoogleConnector::new(
            Arc::clone(&egress),
            GoogleBases::production(),
            apps,
        )),
        waker: Arc::new(EgressWaker::new(egress, WakeBases::production())),
    })
}

/// The adapters, each shared by every operation it offers.
struct ProviderRegistry {
    meta: Arc<MetaConnector>,
    mail: Arc<MailConnector>,
    mcp: Arc<McpClient>,
    /// The same client with more time, for a module's attached MCP sources an agent calls.
    mcp_tools: Arc<McpClient>,
    netgsm: Arc<NetgsmConnector>,
    x: Arc<XConnector>,
    tiktok: Arc<TiktokConnector>,
    linkedin: Arc<LinkedinConnector>,
    google: Arc<GoogleConnector>,
    telegram: Arc<TelegramConnector>,
    verimor: Arc<VerimorConnector>,
    waker: Arc<EgressWaker>,
    reply_model: Option<Arc<ClaudeModel>>,
    paytr: Option<Arc<Paytr>>,
}

impl ConnectorRegistry for ProviderRegistry {
    fn payments(&self) -> Option<Arc<dyn PaymentDesk>> {
        self.paytr.clone().map(|p| p as Arc<dyn PaymentDesk>)
    }

    fn connector(&self, provider: Provider) -> Option<Arc<dyn Connector>> {
        Some(match provider {
            Provider::Meta => self.meta.clone(),
            Provider::Netgsm => self.netgsm.clone(),
            Provider::X => self.x.clone(),
            Provider::Mail => self.mail.clone(),
            Provider::Tiktok => self.tiktok.clone(),
            Provider::Linkedin => self.linkedin.clone(),
            Provider::Google => self.google.clone(),
            Provider::Mcp => self.mcp.clone(),
            Provider::Telegram => self.telegram.clone(),
            Provider::Verimor => self.verimor.clone(),
        })
    }

    fn oauth(&self, provider: Provider) -> Option<Arc<dyn OAuthProvider>> {
        match provider {
            Provider::Meta => Some(self.meta.clone()),
            Provider::X => Some(self.x.clone()),
            Provider::Tiktok => Some(self.tiktok.clone()),
            Provider::Linkedin => Some(self.linkedin.clone()),
            Provider::Google => Some(self.google.clone()),
            // A mailbox signs in with Google or Microsoft through its flow; by hand otherwise.
            Provider::Mail => Some(self.mail.clone()),
            Provider::Netgsm | Provider::Mcp | Provider::Telegram | Provider::Verimor => None,
        }
    }

    fn mail_sender(&self, provider: Provider) -> Option<Arc<dyn MailSender>> {
        (provider == Provider::Mail).then(|| self.mail.clone() as Arc<dyn MailSender>)
    }

    fn mailbox_poller(&self, provider: Provider) -> Option<Arc<dyn MailboxPoller>> {
        (provider == Provider::Mail).then(|| self.mail.clone() as Arc<dyn MailboxPoller>)
    }

    fn sms(&self, provider: Provider) -> Option<Arc<dyn SmsSender>> {
        (provider == Provider::Netgsm).then(|| self.netgsm.clone() as Arc<dyn SmsSender>)
    }

    fn publisher(&self, provider: Provider) -> Option<Arc<dyn Publisher>> {
        match provider {
            Provider::Meta => Some(self.meta.clone()),
            Provider::X => Some(self.x.clone()),
            Provider::Tiktok => Some(self.tiktok.clone()),
            Provider::Linkedin => Some(self.linkedin.clone()),
            Provider::Netgsm
            | Provider::Mail
            | Provider::Google
            | Provider::Mcp
            | Provider::Telegram
            | Provider::Verimor => None,
        }
    }

    fn insights(&self, provider: Provider) -> Option<Arc<dyn InsightsReader>> {
        match provider {
            Provider::Meta => Some(self.meta.clone()),
            Provider::X => Some(self.x.clone()),
            Provider::Tiktok => Some(self.tiktok.clone()),
            Provider::Linkedin => Some(self.linkedin.clone()),
            Provider::Netgsm
            | Provider::Mail
            | Provider::Google
            | Provider::Mcp
            | Provider::Telegram
            | Provider::Verimor => None,
        }
    }

    fn messaging(&self, provider: Provider) -> Option<Arc<dyn MessagingSender>> {
        match provider {
            Provider::Meta => Some(self.meta.clone()),
            // A TikTok business account's direct messages (`tiktok_dm`).
            Provider::Tiktok => Some(self.tiktok.clone()),
            // A workspace's own Telegram bot (`telegram`).
            Provider::Telegram => Some(self.telegram.clone()),
            _ => None,
        }
    }

    fn chat_reader(&self, provider: Provider) -> Option<Arc<dyn ChatReader>> {
        (provider == Provider::Tiktok).then(|| self.tiktok.clone() as Arc<dyn ChatReader>)
    }

    fn ad_campaigns(&self, provider: Provider) -> Option<Arc<dyn AdCampaignWriter>> {
        match provider {
            Provider::Meta => Some(self.meta.clone()),
            Provider::Google => Some(self.google.clone()),
            Provider::Linkedin => Some(self.linkedin.clone()),
            Provider::Tiktok => Some(self.tiktok.clone()),
            Provider::X => Some(self.x.clone()),
            _ => None,
        }
    }

    fn ads(&self, provider: Provider) -> Option<Arc<dyn AdBudgetWriter>> {
        match provider {
            Provider::Meta => Some(self.meta.clone()),
            Provider::Google => Some(self.google.clone()),
            Provider::Linkedin => Some(self.linkedin.clone()),
            Provider::Tiktok => Some(self.tiktok.clone()),
            Provider::X => Some(self.x.clone()),
            _ => None,
        }
    }

    fn leadgen(&self, provider: Provider) -> Option<Arc<dyn LeadGenFetcher>> {
        (provider == Provider::Meta).then(|| self.meta.clone() as Arc<dyn LeadGenFetcher>)
    }

    fn conversions(&self, provider: Provider) -> Option<Arc<dyn ConversionReporter>> {
        (provider == Provider::Meta).then(|| self.meta.clone() as Arc<dyn ConversionReporter>)
    }

    fn telephony(&self, provider: Provider) -> Option<Arc<dyn Telephony>> {
        match provider {
            Provider::Netgsm => Some(self.netgsm.clone()),
            Provider::Verimor => Some(self.verimor.clone()),
            _ => None,
        }
    }

    fn consent(&self, provider: Provider) -> Option<Arc<dyn ConsentSync>> {
        (provider == Provider::Netgsm).then(|| self.netgsm.clone() as Arc<dyn ConsentSync>)
    }

    fn delivery_reports(&self, provider: Provider) -> Option<Arc<dyn DeliveryReports>> {
        (provider == Provider::Netgsm).then(|| self.netgsm.clone() as Arc<dyn DeliveryReports>)
    }

    fn public(&self, provider: Provider) -> Option<Arc<dyn PublicSurface>> {
        (provider == Provider::Meta).then(|| self.meta.clone() as Arc<dyn PublicSurface>)
    }

    fn public_poller(&self, provider: Provider) -> Option<Arc<dyn PublicPoller>> {
        (provider == Provider::Meta).then(|| self.meta.clone() as Arc<dyn PublicPoller>)
    }

    fn agent_waker(&self) -> Option<Arc<dyn AgentWaker>> {
        Some(self.waker.clone())
    }

    fn reply_model(&self) -> Option<Arc<dyn ReplyModel>> {
        self.reply_model.clone().map(|m| m as Arc<dyn ReplyModel>)
    }

    fn shop(&self) -> Option<Arc<dyn ShopClient>> {
        Some(self.mcp.clone())
    }

    fn tools(&self) -> Option<Arc<dyn ShopClient>> {
        Some(self.mcp_tools.clone())
    }

    /// The first-message drafts ask the same model, with the same key: none without it.
    fn draft_model(&self) -> Option<Arc<dyn DraftModel>> {
        self.reply_model.clone().map(|m| m as Arc<dyn DraftModel>)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use jt_app::std_impls::NoPlatformApps;
    use jt_outbound::FIXED_HOSTS;
    use jt_testkit::fakes::{
        ScriptedConnector, ScriptedOAuth, ScriptedPoller, ScriptedPublic, ScriptedRegistry,
    };

    use super::*;

    /// The operations `registry` offers for `provider`, by name.
    fn offered(registry: &dyn ConnectorRegistry, provider: Provider) -> BTreeSet<&'static str> {
        [
            ("connector", registry.connector(provider).is_some()),
            ("oauth", registry.oauth(provider).is_some()),
            ("sms", registry.sms(provider).is_some()),
            ("mail_sender", registry.mail_sender(provider).is_some()),
            (
                "mailbox_poller",
                registry.mailbox_poller(provider).is_some(),
            ),
            ("publisher", registry.publisher(provider).is_some()),
            ("insights", registry.insights(provider).is_some()),
            ("messaging", registry.messaging(provider).is_some()),
            ("ads", registry.ads(provider).is_some()),
            ("ad_campaigns", registry.ad_campaigns(provider).is_some()),
            ("leadgen", registry.leadgen(provider).is_some()),
            ("telephony", registry.telephony(provider).is_some()),
            ("consent", registry.consent(provider).is_some()),
            (
                "delivery_reports",
                registry.delivery_reports(provider).is_some(),
            ),
            // Replies on public items (Meta's, task M2) and their polls (task M4 of plan
            // 2026-10-30-inbox-comments-marketplace-plan.md).
            ("public", registry.public(provider).is_some()),
            ("public_poller", registry.public_poller(provider).is_some()),
            // The read-back of TikTok's direct message conversations.
            ("chat_reader", registry.chat_reader(provider).is_some()),
        ]
        .into_iter()
        .filter_map(|(name, some)| some.then_some(name))
        .collect()
    }

    fn production() -> Arc<dyn ConnectorRegistry> {
        let egress = Arc::new(Egress::new(FIXED_HOSTS));
        registry(egress, Arc::new(NoPlatformApps), None, None)
    }

    #[test]
    fn the_reply_model_is_offered_only_with_the_platforms_key() {
        assert!(production().reply_model().is_none());
        let egress = Arc::new(Egress::new(FIXED_HOSTS));
        let config = crate::config::AutoReplyModel {
            key: jt_claude::ApiKey::new("sk-ant-api03-SYNTHETIC".into()),
            model: jt_claude::DEFAULT_MODEL.into(),
        };
        let with_key = registry(egress, Arc::new(NoPlatformApps), Some(&config), None);
        assert_eq!(
            with_key.reply_model().map(|m| m.model().to_owned()),
            Some("claude-haiku-5-5".to_owned())
        );
        assert!(ScriptedRegistry::new().reply_model().is_none());
        // The drafts come with the same key, and only with it.
        assert!(production().draft_model().is_none());
        assert_eq!(
            with_key.draft_model().map(|m| m.model().to_owned()),
            Some("claude-haiku-5-5".to_owned())
        );
    }

    #[test]
    fn the_shop_client_is_always_offered_and_the_scripted_one_only_when_given_one() {
        assert!(production().shop().is_some());
        assert!(ScriptedRegistry::new().shop().is_none());
    }

    #[test]
    fn the_production_registry_wakes_agents_and_the_scripted_one_only_when_given_one() {
        assert!(production().agent_waker().is_some());
        assert!(ScriptedRegistry::new().agent_waker().is_none());
    }

    #[test]
    fn each_adapter_is_offered_for_what_it_implements() {
        let registry = production();
        let expected = [
            (
                Provider::Meta,
                vec![
                    "connector",
                    "oauth",
                    "publisher",
                    "insights",
                    "messaging",
                    "ads",
                    "ad_campaigns",
                    "leadgen",
                    "public",
                    "public_poller",
                ],
            ),
            (
                Provider::Netgsm,
                vec![
                    "connector",
                    "sms",
                    "telephony",
                    "consent",
                    "delivery_reports",
                ],
            ),
            (
                Provider::X,
                vec![
                    "connector",
                    "oauth",
                    "publisher",
                    "insights",
                    "ads",
                    "ad_campaigns",
                ],
            ),
            (
                Provider::Mail,
                vec!["connector", "oauth", "mail_sender", "mailbox_poller"],
            ),
            (
                Provider::Tiktok,
                vec![
                    "connector",
                    "oauth",
                    "publisher",
                    "insights",
                    "messaging",
                    "chat_reader",
                    "ads",
                    "ad_campaigns",
                ],
            ),
            (
                Provider::Linkedin,
                vec![
                    "connector",
                    "oauth",
                    "publisher",
                    "insights",
                    "ads",
                    "ad_campaigns",
                ],
            ),
            (
                Provider::Google,
                vec!["connector", "oauth", "ads", "ad_campaigns"],
            ),
            (Provider::Mcp, vec!["connector"]),
            (Provider::Telegram, vec!["connector", "messaging"]),
            (Provider::Verimor, vec!["connector", "telephony"]),
        ];
        assert_eq!(expected.len(), Provider::all().len());
        assert_eq!(
            expected
                .iter()
                .map(|(provider, _)| *provider)
                .collect::<BTreeSet<_>>(),
            Provider::all().iter().copied().collect()
        );
        for (provider, operations) in expected {
            let operations: BTreeSet<&str> = operations.into_iter().collect();
            assert_eq!(
                offered(registry.as_ref(), provider),
                operations,
                "{}",
                provider.key()
            );
        }
    }

    #[test]
    fn the_scripted_registry_offers_no_more_than_production() {
        // Register every production adapter and compare the complete operation sets.
        let mut scripted = ScriptedRegistry::new();
        for provider in Provider::all().iter().copied() {
            scripted = scripted.with_connector(Arc::new(ScriptedConnector::new(provider)));
            if matches!(
                provider,
                Provider::Meta
                    | Provider::X
                    | Provider::Tiktok
                    | Provider::Linkedin
                    | Provider::Google
                    | Provider::Mail
            ) {
                scripted = scripted.with_oauth(Arc::new(ScriptedOAuth::new(provider)));
            }
            // Meta's comments: its public surface and its poll (tasks M2 and M4), inert until a
            // grant and the platform's flags enable a capability's comments.
            if provider == Provider::Meta {
                scripted = scripted
                    .with_public(Arc::new(ScriptedPublic::new(provider)))
                    .with_poller(Arc::new(ScriptedPoller::new(provider)));
            }
        }
        let registry = production();
        for provider in Provider::all() {
            assert_eq!(
                offered(&scripted, *provider),
                offered(registry.as_ref(), *provider),
                "{}",
                provider.key()
            );
        }
    }

    #[test]
    fn each_adapter_names_its_provider_and_only_its_fixed_hosts() {
        let registry = production();
        for provider in Provider::all() {
            if matches!(provider, Provider::Mail | Provider::Mcp) {
                let connector = registry.connector(*provider).expect("tenant-host adapter");
                assert_eq!(connector.provider(), *provider);
                assert!(
                    connector.hosts().is_empty(),
                    "mail and a shop use registered tenant hosts"
                );
                // Mail's fixed hosts are only the token endpoints of its Google and Microsoft
                // sign-ins; a shop has none.
                let fixed: BTreeSet<&str> = FIXED_HOSTS
                    .iter()
                    .filter(|h| h.connector == provider.key())
                    .map(|h| h.host)
                    .collect();
                let expected: BTreeSet<&str> = if *provider == Provider::Mail {
                    ["oauth2.googleapis.com", "login.microsoftonline.com"].into()
                } else {
                    BTreeSet::new()
                };
                assert_eq!(fixed, expected);
                continue;
            }
            let connector = registry.connector(*provider).unwrap();
            assert_eq!(connector.provider(), *provider);
            let fixed: BTreeSet<&str> = FIXED_HOSTS
                .iter()
                .filter(|h| h.connector == provider.key())
                .map(|h| h.host)
                .collect();
            assert!(!connector.hosts().is_empty(), "{}", provider.key());
            for host in connector.hosts() {
                assert!(fixed.contains(host), "{} reaches {host}", provider.key());
            }
        }
    }
}
