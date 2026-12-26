//! What the posts bring to the business's own site: how many visits and filled carts came from
//! where, by day.
//!
//! The site carries one line of ours ([`SiteOut::snippet`]). Its script says once per visit that
//! somebody came, and once that something went into the cart, naming the address' `utm_source` and
//! the page before it ([`hit`]). Only counts are kept: no cookie, no address, nothing that tells
//! one visitor from another.
//!
//! The line's token is the workspace's id and a MAC under the workspace's key: it names whose
//! site it is and opens nothing. One that cannot be used is answered alike whatever is wrong with
//! it.
use std::collections::BTreeMap;

use hmac::{Hmac, KeyInit, Mac};
use jt_tenancy::{Permission, WorkspaceId, WorkspaceStatus};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::results::SiteDay;
use crate::usecases::mcp_oauth::ct_eq;
use crate::usecases::studio::posts as post_rules;
use crate::usecases::{Deps, modules};

/// Where the script is served and answers to, before the token.
pub const SCRIPT_PATH: &str = "/s/";
const PURPOSE: &str = "results.site";
/// Bytes of the MAC a token carries.
const MAC_BYTES: usize = 16;
/// How many days the module's screen shows.
const DAYS: i64 = 30;

/// Where a visit can come from, each with the words its `utm_source` or its address holds.
const KNOWN: &[(&str, &[&str])] = &[
    ("instagram", &["instagram"]),
    ("facebook", &["facebook", "fb.com", "fb.me", "messenger"]),
    ("tiktok", &["tiktok"]),
    ("youtube", &["youtube", "youtu.be"]),
    ("pinterest", &["pinterest", "pin.it"]),
    ("linkedin", &["linkedin", "lnkd.in"]),
    ("x", &["twitter", "x.com", "t.co"]),
    ("whatsapp", &["whatsapp", "wa.me"]),
    ("google", &["google"]),
    ("search", &["bing", "yandex", "duckduckgo", "yahoo"]),
    ("email", &["mail", "newsletter"]),
];
/// Every source a day is counted under.
pub const SOURCES: &[&str] = &[
    "instagram",
    "facebook",
    "tiktok",
    "youtube",
    "pinterest",
    "linkedin",
    "x",
    "whatsapp",
    "google",
    "search",
    "email",
    "direct",
    "other",
];

/// What a visitor's page says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hit<'a> {
    pub cart: bool,
    /// The address' `utm_source`, as it stands there.
    pub utm: &'a str,
    /// The host of the page before it; empty when there was none.
    pub referrer: &'a str,
}

/// The source of a hit: what the link says of itself first, then the page it was on.
pub fn source(hit: &Hit<'_>) -> &'static str {
    let named = |text: &str| {
        let text = text.trim().to_ascii_lowercase();
        // Short names are whole words, or everything ending in "x" would be X.
        let is = |word: &str| {
            if word.contains('.') {
                text == word || text.ends_with(&format!(".{word}"))
            } else {
                text.contains(word)
            }
        };
        match text.as_str() {
            "" => None,
            "ig" => Some("instagram"),
            "fb" => Some("facebook"),
            "x" => Some("x"),
            _ => KNOWN
                .iter()
                .find(|(_, words)| words.iter().any(|w| is(w)))
                .map(|(key, _)| *key),
        }
    };
    named(hit.utm)
        .or_else(|| named(hit.referrer))
        .unwrap_or_else(|| {
            if hit.utm.trim().is_empty() && hit.referrer.trim().is_empty() {
                "direct"
            } else {
                "other"
            }
        })
}

/// The visits and carts of a source over a period.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteCount {
    pub visits: i64,
    pub carts: i64,
}

/// `days` by source.
pub(crate) fn by_source(days: &[SiteDay]) -> BTreeMap<String, SiteCount> {
    let mut out: BTreeMap<String, SiteCount> = BTreeMap::new();
    for d in days {
        let c = out.entry(d.source.clone()).or_default();
        c.visits += d.visits;
        c.carts += d.carts;
    }
    out
}

/// The site as the module's screen shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SiteOut {
    /// The line the site's pages carry; `null` while the server has no public address.
    pub snippet: Option<String>,
    /// When the line last said anything; `null` until it is on the site.
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_at: Option<OffsetDateTime>,
    #[serde(with = "jt_studio::time_compat::date")]
    pub from: Date,
    #[serde(with = "jt_studio::time_compat::date")]
    pub to: Date,
    pub sources: BTreeMap<String, SiteCount>,
}

/// The answer to a token that cannot be used.
pub fn gone() -> AppError {
    AppError::not_found("no such site")
}

fn mac(d: &Deps, ws: WorkspaceId) -> Result<[u8; MAC_BYTES], AppError> {
    let key = d.seal.hmac_key(ws, PURPOSE)?;
    let mut m = Hmac::<Sha256>::new_from_slice(key.as_ref())
        .map_err(|_| AppError::internal("site key unavailable"))?;
    m.update(ws.0.as_bytes());
    let mut out = [0; MAC_BYTES];
    out.copy_from_slice(&m.finalize().into_bytes()[..MAC_BYTES]);
    Ok(out)
}

fn token(d: &Deps, ws: WorkspaceId) -> Result<String, AppError> {
    let mac = Uuid::from_bytes(mac(d, ws)?);
    Ok(format!("{}{}", ws.0.simple(), mac.simple()))
}

/// The workspace `token` names, once its MAC holds.
pub fn workspace_of(d: &Deps, token: &str) -> Result<WorkspaceId, AppError> {
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(gone());
    }
    let part = |n: usize| Uuid::try_parse(&token[n * 32..(n + 1) * 32]).map_err(|_| gone());
    let ws = WorkspaceId(part(0)?);
    if ct_eq(&mac(d, ws)?, part(1)?.as_bytes()) {
        Ok(ws)
    } else {
        Err(gone())
    }
}

/// The line for the site and what came through it in the last [`DAYS`] days. Needs `flow.work`.
pub async fn site(d: &Deps, ctx: &Ctx) -> Result<SiteOut, AppError> {
    ctx.require(Permission::FlowWork)?;
    let snippet = match d.apps.public_base_url() {
        Some(base) => Some(format!(
            "<script async src=\"{}{SCRIPT_PATH}{}\"></script>",
            base.as_str().trim_end_matches('/'),
            token(d, ctx.workspace_id)?
        )),
        None => None,
    };
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let tz = post_rules::zone_or_default(&r.studio_posts().posting_settings().await?.tz);
    let to = post_rules::local_day(tz, ctx.now);
    let from = to - Duration::days(DAYS - 1);
    let days = r.results().site_days(from, to).await?;
    Ok(SiteOut {
        snippet,
        last_at: days.iter().map(|d| d.last_at).max(),
        from,
        to,
        sources: by_source(&days),
    })
}

/// Counts what a page of the site behind `token` said.
pub async fn hit(
    d: &Deps,
    token: &str,
    hit: &Hit<'_>,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    let ws = workspace_of(d, token)?;
    let mut r = d.uow.tenant(ws).await?;
    if r.workspace().get().await?.status == WorkspaceStatus::Suspended
        || !modules::installed(r.as_mut(), modules::RESULTS).await?
    {
        return Err(gone());
    }
    let tz = post_rules::zone_or_default(&r.studio_posts().posting_settings().await?.tz);
    r.results()
        .count_site(post_rules::local_day(tz, now), source(hit), hit.cart, now)
        .await?;
    r.commit().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_visit_is_named_by_its_link_then_by_the_page_before() {
        let of = |utm, referrer| {
            source(&Hit {
                cart: false,
                utm,
                referrer,
            })
        };
        assert_eq!(of("ig", "l.facebook.com"), "instagram");
        assert_eq!(of("", "l.instagram.com"), "instagram");
        assert_eq!(of("", "www.google.com.tr"), "google");
        assert_eq!(of("", "t.co"), "x");
        assert_eq!(of("", "netflix.com"), "other");
        assert_eq!(of("Klaviyo_Email", ""), "email");
        assert_eq!(of("bahar", ""), "other");
        assert_eq!(of("", ""), "direct");
        for (key, _) in KNOWN {
            assert!(SOURCES.contains(key), "{key}");
        }
    }
}
