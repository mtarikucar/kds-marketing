//! The fixed tier's contents (spec §4.3, "sabit katman"): the provider hosts each connector may
//! reach, and the one provider endpoint reached over plain http.
//!
//! **The plain-http exception is a provider limitation.** NetGSM's Netsantral (the cloud PBX)
//! serves its click-to-call endpoint only as plain `http` on port 9111 of
//! `crmsntrl.netgsm.com.tr`; there is no `https` endpoint to use instead. So that one host and
//! port, under the `netgsm` connector's scope alone, is reached over plain http
//! ([`PLAIN_HTTP_EXCEPTIONS`], [`allow_plain_http`]). Every other host, the other NetGSM hosts
//! included, is `https` only. The exception widens the scheme, not the allowlist: the host must
//! still be on the connector's fixed tier, and the DNS guard still checks what it resolves to.

use crate::allowlist::AllowedHost;
use crate::client::EgressScope;

const fn host(connector: &'static str, host: &'static str) -> AllowedHost {
    AllowedHost { connector, host }
}

/// The fixed tier: the provider hosts each connector may reach, and nothing else. A connector
/// scope reaches only the entries carrying its own name; an entry with a port only that port.
///
/// - `meta`: the Graph API (`graph.facebook.com`), the Instagram Graph API and Instagram login
///   (`graph.instagram.com`, `api.instagram.com`), the resumable media upload
///   (`rupload.facebook.com`), the download of a media file a person sent to a WhatsApp number
///   (`lookaside.fbsbx.com`, the host of the `url` Graph names for a media id), the files and voice
///   clips a person sends on Messenger (`cdn.fbsbx.com`, an exact name: the host of the
///   `attachments[].payload.url` Messenger's webhook names for them, read without a token), and
///   Meta's media CDN (`*.cdninstagram.com`, `*.fbcdn.net`: the hosts of the `media_url` and
///   `thumbnail_url` Graph names for an Instagram post, numbered per region, hence wildcard
///   entries; read without a token, their addresses being signed);
/// - `netgsm`: SMS and the account API (`api.netgsm.com.tr`), WhatsApp
///   (`whatsappapi.netgsm.com.tr`), voice files (`sesdosya.netgsm.com.tr`) and the Netsantral
///   click-to-call endpoint (`crmsntrl.netgsm.com.tr:9111`, plain http: see the module docs) and
///   its successor Netsipp (`api.netsipp.com`);
/// - `x`: the X API under both its names (`api.twitter.com`, `api.x.com`);
/// - `tiktok`: the Open API and its token endpoint (`open.tiktokapis.com`) and the video upload
///   (the host of the `upload_url` the Content Posting API returns: `open-upload.tiktokapis.com`,
///   or the regional `open-upload-sg.tiktokapis.com`, which it answered with for a Turkish
///   account);
/// - `linkedin`: the REST API and OpenID userinfo (`api.linkedin.com`), and the OAuth token
///   endpoint and media uploads (`www.linkedin.com`, the host of the `uploadUrl` the Images and
///   Videos APIs return);
/// - `google`: the Google Ads API (`googleads.googleapis.com`) and the OAuth token and revoke
///   endpoints (`oauth2.googleapis.com`);
/// - `mail`: the token endpoints a mailbox signed in with Google or Microsoft renews its access
///   token at (`oauth2.googleapis.com`, `login.microsoftonline.com`); its IMAP and SMTP hosts are
///   the workspace's own, from its credential;
/// - `paytr`: the platform's payment store, for modules sold on the showcase (`www.paytr.com`);
/// - `telegram`: the Bot API and the download of a file a person sent to a bot
///   (`api.telegram.org`, both under it);
/// - `verimor`: the cloud PBX's API (`api.bulutsantralim.com`);
/// - `anthropic`: a Claude Code routine's API trigger, which wakes an agent (`api.anthropic.com`,
///   `jt_wake`).
pub const FIXED_HOSTS: &[AllowedHost] = &[
    host("meta", "graph.facebook.com"),
    host("meta", "graph.instagram.com"),
    host("meta", "api.instagram.com"),
    host("meta", "rupload.facebook.com"),
    host("meta", "lookaside.fbsbx.com"),
    host("meta", "cdn.fbsbx.com"),
    host("meta", "*.cdninstagram.com"),
    host("meta", "*.fbcdn.net"),
    host("netgsm", "api.netgsm.com.tr"),
    host("netgsm", "whatsappapi.netgsm.com.tr"),
    host("netgsm", "sesdosya.netgsm.com.tr"),
    host("netgsm", "crmsntrl.netgsm.com.tr:9111"),
    host("netgsm", "api.netsipp.com"),
    host("x", "api.twitter.com"),
    host("x", "api.x.com"),
    host("x", "ads-api.x.com"),
    host("tiktok", "open.tiktokapis.com"),
    host("tiktok", "open-upload.tiktokapis.com"),
    host("tiktok", "open-upload-sg.tiktokapis.com"),
    host("tiktok", "business-api.tiktok.com"),
    host("linkedin", "api.linkedin.com"),
    host("linkedin", "www.linkedin.com"),
    host("google", "googleads.googleapis.com"),
    host("google", "oauth2.googleapis.com"),
    host("mail", "oauth2.googleapis.com"),
    host("mail", "login.microsoftonline.com"),
    host("telegram", "api.telegram.org"),
    host("verimor", "api.bulutsantralim.com"),
    host("paytr", "www.paytr.com"),
    // Where Store modules run: our own Worker (`cloud/modules`).
    host("modules", "modules.jeetagrowth.com"),
    host("anthropic", "api.anthropic.com"),
    // The server's own error reports (`JEETA_SENTRY_DSN`), to Sentry's ingest hosts.
    host("sentry", "*.ingest.sentry.io"),
    host("sentry", "*.ingest.de.sentry.io"),
    host("sentry", "*.ingest.us.sentry.io"),
];

/// The endpoints reached over plain `http`, as `(connector, host, port)`: only NetGSM's
/// Netsantral, a provider limitation (see the module docs).
pub const PLAIN_HTTP_EXCEPTIONS: &[(&str, &str, u16)] =
    &[("netgsm", "crmsntrl.netgsm.com.tr", 9111)];

/// Whether a plain-`http` request to `host` (compared ignoring ASCII case) on `port` may be sent
/// under `scope`: only for an entry of [`PLAIN_HTTP_EXCEPTIONS`], under that entry's connector
/// scope. Never for a tenant scope. The allowlist still has to let the host in for the scope.
pub fn allow_plain_http(scope: &EgressScope, host: &str, port: u16) -> bool {
    let EgressScope::Connector(connector) = scope else {
        return false;
    };
    PLAIN_HTTP_EXCEPTIONS
        .iter()
        .any(|(c, h, p)| c == connector && host.eq_ignore_ascii_case(h) && *p == port)
}

#[cfg(test)]
mod tests {
    use jt_tenancy::WorkspaceId;

    use super::*;
    use crate::{AllowedHost, Egress, EgressScope, Url, validate_public_host};

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn fixed_hosts_are_exactly_the_documented_set() {
        let table: Vec<(&str, &str)> = FIXED_HOSTS.iter().map(|h| (h.connector, h.host)).collect();
        assert_eq!(
            table,
            [
                ("meta", "graph.facebook.com"),
                ("meta", "graph.instagram.com"),
                ("meta", "api.instagram.com"),
                ("meta", "rupload.facebook.com"),
                ("meta", "lookaside.fbsbx.com"),
                ("meta", "cdn.fbsbx.com"),
                ("meta", "*.cdninstagram.com"),
                ("meta", "*.fbcdn.net"),
                ("netgsm", "api.netgsm.com.tr"),
                ("netgsm", "whatsappapi.netgsm.com.tr"),
                ("netgsm", "sesdosya.netgsm.com.tr"),
                ("netgsm", "crmsntrl.netgsm.com.tr:9111"),
                ("netgsm", "api.netsipp.com"),
                ("x", "api.twitter.com"),
                ("x", "api.x.com"),
                ("x", "ads-api.x.com"),
                ("tiktok", "open.tiktokapis.com"),
                ("tiktok", "open-upload.tiktokapis.com"),
                ("tiktok", "open-upload-sg.tiktokapis.com"),
                ("tiktok", "business-api.tiktok.com"),
                ("linkedin", "api.linkedin.com"),
                ("linkedin", "www.linkedin.com"),
                ("google", "googleads.googleapis.com"),
                ("google", "oauth2.googleapis.com"),
                ("mail", "oauth2.googleapis.com"),
                ("mail", "login.microsoftonline.com"),
                ("telegram", "api.telegram.org"),
                ("verimor", "api.bulutsantralim.com"),
                ("paytr", "www.paytr.com"),
                ("modules", "modules.jeetagrowth.com"),
                ("anthropic", "api.anthropic.com"),
                ("sentry", "*.ingest.sentry.io"),
                ("sentry", "*.ingest.de.sentry.io"),
                ("sentry", "*.ingest.us.sentry.io"),
            ]
        );
        // Every provider host is on the public internet, and the table builds a client.
        for entry in FIXED_HOSTS {
            let host = entry.host.strip_prefix("*.").unwrap_or(entry.host);
            assert_eq!(validate_public_host(host), Ok(()), "{entry:?}");
        }
        Egress::new(FIXED_HOSTS);
    }

    #[test]
    fn each_connector_reaches_only_its_own_hosts() {
        let egress = Egress::new(FIXED_HOSTS);
        for (connector, allowed) in [
            ("meta", "https://graph.facebook.com/v21.0/me"),
            ("meta", "https://graph.instagram.com/me"),
            ("meta", "https://api.instagram.com/oauth/access_token"),
            ("meta", "https://rupload.facebook.com/ig-api-upload/1"),
            (
                "meta",
                "https://scontent-ams2-1.cdninstagram.com/v/t51.29350-15/1_n.jpg?oh=1",
            ),
            (
                "meta",
                "https://scontent.xx.fbcdn.net/v/t51.29350-15/1_n.jpg",
            ),
            (
                "meta",
                "https://lookaside.fbsbx.com/whatsapp_business/attachments/?mid=1",
            ),
            (
                "meta",
                "https://cdn.fbsbx.com/v/t59.3654-21/1_audioclip.mp4",
            ),
            ("netgsm", "https://api.netgsm.com.tr/sms/send/get"),
            ("netgsm", "https://whatsappapi.netgsm.com.tr/"),
            ("netgsm", "https://sesdosya.netgsm.com.tr/"),
            ("netgsm", "https://crmsntrl.netgsm.com.tr:9111/"),
            ("x", "https://api.twitter.com/2/tweets"),
            ("x", "https://api.x.com/2/tweets"),
            ("tiktok", "https://open.tiktokapis.com/v2/user/info/"),
            (
                "tiktok",
                "https://open-upload.tiktokapis.com/video/?upload_id=1",
            ),
            (
                "tiktok",
                "https://open-upload-sg.tiktokapis.com/upload/?upload_id=1",
            ),
            ("linkedin", "https://api.linkedin.com/rest/posts"),
            ("linkedin", "https://www.linkedin.com/oauth/v2/accessToken"),
            (
                "google",
                "https://googleads.googleapis.com/v26/customers:listAccessibleCustomers",
            ),
            ("google", "https://oauth2.googleapis.com/token"),
        ] {
            let target = url(allowed);
            assert!(
                egress.permits(EgressScope::Connector(connector), &target),
                "{connector}: {allowed}"
            );
            for other in ["meta", "netgsm", "x", "tiktok", "linkedin", "google"] {
                if other != connector {
                    assert!(
                        !egress.permits(EgressScope::Connector(other), &target),
                        "{other} must not reach {allowed}"
                    );
                }
            }
            assert!(
                !egress.permits(EgressScope::Tenant(WorkspaceId::new_v7()), &target),
                "no tenant reaches {allowed}"
            );
        }
        for refused in [
            // A port the entry does not name, a sub-domain, a look-alike.
            "https://crmsntrl.netgsm.com.tr/",
            "https://evil.graph.facebook.com/",
            "https://graph.facebook.com.evil.example/",
            // An exact name is that name only: never another under its domain.
            "https://evil.cdn.fbsbx.com/",
            "https://other.fbsbx.com/",
            // A wildcard entry is every name under its own, never the name itself or a
            // look-alike ending with it.
            "https://cdninstagram.com/",
            "https://evilcdninstagram.com/",
            "https://fbcdn.net.evil.example/",
            "http://scontent.cdninstagram.com/",
            "https://scontent.cdninstagram.com:8443/",
            // Plain http to an https-only provider host.
            "http://graph.facebook.com/v21.0/me",
            "http://api.x.com/2/tweets",
            "http://api.linkedin.com/rest/posts",
            // The browser-only authorize hosts are never reached.
            "https://www.tiktok.com/v2/auth/authorize/",
            "https://linkedin.com/oauth/v2/authorization",
        ] {
            for connector in ["meta", "netgsm", "x", "tiktok", "linkedin"] {
                assert!(
                    !egress.permits(EgressScope::Connector(connector), &url(refused)),
                    "{connector}: {refused}"
                );
            }
        }
    }

    #[test]
    fn plain_http_only_for_netsantral() {
        assert_eq!(
            PLAIN_HTTP_EXCEPTIONS,
            [("netgsm", "crmsntrl.netgsm.com.tr", 9111)]
        );
        let netgsm = EgressScope::Connector("netgsm");
        assert!(allow_plain_http(&netgsm, "crmsntrl.netgsm.com.tr", 9111));
        assert!(allow_plain_http(&netgsm, "CRMSNTRL.Netgsm.com.tr", 9111));
        for (host, port) in [
            ("crmsntrl.netgsm.com.tr", 80),
            ("crmsntrl.netgsm.com.tr", 443),
            ("crmsntrl.netgsm.com.tr", 9112),
            ("api.netgsm.com.tr", 9111),
            ("api.netgsm.com.tr", 80),
            ("whatsappapi.netgsm.com.tr", 80),
            ("sesdosya.netgsm.com.tr", 9111),
            ("crmsntrl.netgsm.com.tr.evil.example", 9111),
            ("evil.crmsntrl.netgsm.com.tr", 9111),
            ("127.0.0.1", 9111),
        ] {
            assert!(!allow_plain_http(&netgsm, host, port), "{host}:{port}");
        }

        let egress = Egress::new(FIXED_HOSTS);
        assert!(egress.permits(
            netgsm,
            &url("http://crmsntrl.netgsm.com.tr:9111/linkup?username=x&customer_num=1")
        ));
        for refused in [
            "http://crmsntrl.netgsm.com.tr/",
            "http://crmsntrl.netgsm.com.tr:80/",
            "http://crmsntrl.netgsm.com.tr:9112/",
            "http://api.netgsm.com.tr/sms/send/get",
            "http://api.netgsm.com.tr:9111/",
            "http://whatsappapi.netgsm.com.tr/",
            "http://sesdosya.netgsm.com.tr/",
            "ftp://crmsntrl.netgsm.com.tr:9111/",
        ] {
            assert!(!egress.permits(netgsm, &url(refused)), "{refused}");
        }
    }

    #[tokio::test]
    async fn netsantral_userinfo_trick_is_refused() {
        // The text before `@` is userinfo: the host is `evil.example`, whatever the URL starts
        // with, so neither the exception nor the fixed tier lets it through.
        let egress = Egress::new(FIXED_HOSTS);
        let netgsm = EgressScope::Connector("netgsm");
        for trick in [
            "http://crmsntrl.netgsm.com.tr:9111@evil.example/",
            "http://crmsntrl.netgsm.com.tr:9111@evil.example:9111/",
            "https://crmsntrl.netgsm.com.tr:9111@evil.example:9111/",
            "http://user:pw@crmsntrl.netgsm.com.tr:9111@evil.example:9111/",
        ] {
            let target = url(trick);
            assert_eq!(target.host_str(), Some("evil.example"), "{trick}");
            assert!(!egress.permits(netgsm, &target), "{trick}");
            match egress
                .send(netgsm, crate::Request::new(crate::Method::GET, target))
                .await
            {
                Err(crate::EgressError::HostNotAllowed { host }) => {
                    assert_eq!(host, "evil.example", "{trick}")
                }
                other => panic!("{trick} must be refused, got {other:?}"),
            }
        }
    }

    #[test]
    fn plain_http_is_refused_for_netsantral_under_other_scopes() {
        let ws = WorkspaceId::new_v7();
        for scope in [
            EgressScope::Connector("meta"),
            EgressScope::Connector("x"),
            EgressScope::Connector("netgsm2"),
            EgressScope::Connector("NETGSM"),
            EgressScope::Tenant(ws),
        ] {
            assert!(
                !allow_plain_http(&scope, "crmsntrl.netgsm.com.tr", 9111),
                "{scope:?}"
            );
        }

        // Even when the scope's own list holds the host, only https reaches it.
        let egress = Egress::new(&[AllowedHost {
            connector: "meta",
            host: "crmsntrl.netgsm.com.tr:9111",
        }]);
        egress.allow_tenant_host(ws, "crmsntrl.netgsm.com.tr:9111");
        for scope in [EgressScope::Connector("meta"), EgressScope::Tenant(ws)] {
            assert!(
                !egress.permits(scope, &url("http://crmsntrl.netgsm.com.tr:9111/linkup")),
                "{scope:?}"
            );
            assert!(
                egress.permits(scope, &url("https://crmsntrl.netgsm.com.tr:9111/linkup")),
                "{scope:?}"
            );
        }
    }
}
