//! What a workspace keeps about its advertising beside the campaigns: the tax the platforms'
//! bills carry, the bill of each month, and what the website's signals said when last looked at.
use std::collections::{BTreeMap, BTreeSet};

use jt_capability::CapabilityId;
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Date, Duration, OffsetDateTime};

use super::reach::ad_account;
use super::{invalid, open_tx, refuse};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::ads::*;
use crate::ports::connectors::SiteSignal;
use crate::usecases::connector::provider_error;
use crate::usecases::records::Left;
use crate::usecases::{Deps, ledger_entry};

/// The most bills kept, about five years of five platforms.
const MAX_INVOICES: usize = 300;
/// Server events that match people worse than this (in tenths) are worth fixing.
pub const GOOD_MATCH: u8 = 80;
/// What a shop's website should tell: someone looked, filled a cart, bought.
pub const SHOP_EVENTS: &[&str] = &["ViewContent", "AddToCart", "Purchase"];

/// `amount` with `percent` tax on top.
pub(crate) fn with_tax(amount: i64, percent: Option<u8>) -> Option<i64> {
    percent.map(|p| amount.saturating_add((amount.saturating_mul(i64::from(p)) + 50) / 100))
}

fn month_of(day: Date) -> Date {
    day.replace_day(1).unwrap_or(day)
}

/// What a month cost on a platform, as the platform's daily numbers say, and its bill.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MonthOut {
    #[serde(with = "jt_studio::time_compat::date")]
    pub month: Date,
    pub platform: AdsPlatform,
    pub currency: String,
    pub spent_minor: i64,
    /// With the tax the workspace said its bills carry; unset when it said none.
    pub paid_minor: Option<i64>,
    pub invoice: Option<AdInvoice>,
    /// The month is over, money was spent and its bill is not here.
    pub missing: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BookOut {
    pub tax_percent: Option<u8>,
    /// The newest month first.
    pub months: Vec<MonthOut>,
    pub signals: Vec<SignalOut>,
}

/// What an ad account's website signals said, and what is wrong with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SignalOut {
    pub capability_id: CapabilityId,
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    pub pixels: Vec<SiteSignal>,
    /// The events of a shop's website that did not come in the last seven days.
    pub missing: Vec<&'static str>,
    /// The events whose server copy matches people badly.
    pub weak: Vec<String>,
}

fn signal_out(capability_id: CapabilityId, seen: SignalsSeen) -> SignalOut {
    let events = || seen.pixels.iter().flat_map(|p| &p.events);
    let came: BTreeSet<&str> = events()
        .filter(|e| e.browser + e.server > 0)
        .map(|e| e.event.as_str())
        .collect();
    let missing = SHOP_EVENTS
        .iter()
        .copied()
        .filter(|e| !came.contains(e))
        .collect();
    let weak: BTreeSet<String> = events()
        .filter(|e| e.match_score.is_some_and(|s| s < GOOD_MATCH))
        .map(|e| e.event.clone())
        .collect();
    SignalOut {
        capability_id,
        at: seen.at,
        missing,
        weak: weak.into_iter().collect(),
        pixels: seen.pixels,
    }
}

/// Every campaign whose spend may still be asked about.
pub(crate) async fn campaigns(r: &mut dyn TenantRepos) -> Result<Vec<AdCampaign>, AppError> {
    let mut all = r.ads().list_campaigns(CampaignScope::Open, None).await?;
    all.extend(r.ads().list_campaigns(CampaignScope::Closed, None).await?);
    Ok(all)
}

/// The months money was spent in or a bill was saved for, the newest first.
pub(crate) fn months(campaigns: &[AdCampaign], book: &AdsBook, today: Date) -> Vec<MonthOut> {
    let mut spent: BTreeMap<(Date, String, String), (AdsPlatform, i64)> = BTreeMap::new();
    let key = |month, platform: AdsPlatform, currency: &str| {
        (month, format!("{platform:?}"), currency.to_owned())
    };
    for c in campaigns {
        let Some(platform) = c.built.as_ref().map(|b| b.platform) else {
            continue;
        };
        for row in &c.results {
            let Some(n) = row.spent_minor.filter(|n| *n > 0) else {
                continue;
            };
            spent
                .entry(key(month_of(row.day), platform, &c.currency))
                .or_insert((platform, 0))
                .1 += n;
        }
    }
    for i in &book.invoices {
        spent
            .entry(key(i.month, i.platform, &i.currency))
            .or_insert((i.platform, 0));
    }
    let mut out: Vec<MonthOut> = spent
        .into_iter()
        .map(|((month, _, currency), (platform, spent_minor))| {
            let invoice = book
                .invoices
                .iter()
                .find(|i| i.month == month && i.platform == platform && i.currency == currency)
                .cloned();
            MonthOut {
                missing: invoice.is_none() && spent_minor > 0 && month < month_of(today),
                paid_minor: with_tax(spent_minor, book.tax_percent),
                month,
                platform,
                currency,
                spent_minor,
                invoice,
            }
        })
        .collect();
    out.reverse();
    out
}

fn out(campaigns: &[AdCampaign], book: AdsBook, now: OffsetDateTime) -> BookOut {
    BookOut {
        tax_percent: book.tax_percent,
        months: months(campaigns, &book, now.date()),
        signals: book
            .signals
            .into_iter()
            .map(|(id, seen)| signal_out(id, seen))
            .collect(),
    }
}

/// `ads.book_get`: what each month cost with its tax and its bill, and the website's signals.
pub async fn book_get(d: &Deps, ctx: &Ctx) -> Result<BookOut, AppError> {
    let mut r = open_tx(d, ctx, Permission::AdsWork).await?;
    let campaigns = campaigns(r.as_mut()).await?;
    let book = r.ads().book(false).await?;
    Ok(out(&campaigns, book, ctx.now))
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaxInput {
    /// 0 to 50; `null` when the business does not know it.
    pub tax_percent: Option<u8>,
}

/// `ads.tax_set`: the tax the platforms' bills carry on top, which a person knows. Panel-only.
pub async fn tax_set(d: &Deps, ctx: &Ctx, i: TaxInput) -> Result<BookOut, AppError> {
    ctx.require(Permission::AdsManage)?;
    if i.tax_percent.is_some_and(|p| p > 50) {
        return Err(invalid("tax_percent", "0_to_50"));
    }
    let mut r = open_tx(d, ctx, Permission::AdsManage).await?;
    let mut book = r.ads().book(true).await?;
    book.tax_percent = i.tax_percent;
    keep(r.as_mut(), ctx, &book, "ads.tax_set").await?;
    let campaigns = campaigns(r.as_mut()).await?;
    r.commit().await?;
    Ok(out(&campaigns, book, ctx.now))
}

/// Puts the tax and the bills of `then` back over `now` (`usecases::records`): a bill saved since
/// stays, and one saved again since is the earlier one again.
pub(crate) fn put_back(now: &Value, then: &mut Value) -> Option<Left> {
    let read = |v: &Value| serde_json::from_value::<AdsBook>(v["data"].clone()).ok();
    let (Some(book), Some(mut old)) = (read(now), read(then)) else {
        return Some(Left::Refused);
    };
    let of = |i: &AdInvoice| (i.month, format!("{:?}", i.platform), i.currency.clone());
    let had: BTreeSet<_> = old.invoices.iter().map(of).collect();
    let since = book.invoices.iter().filter(|i| !had.contains(&of(i)));
    old.invoices.extend(since.cloned());
    if old.invoices.len() > MAX_INVOICES {
        return Some(Left::NoRoom);
    }
    then["data"] = if old == book {
        now["data"].clone()
    } else {
        json!(old)
    };
    None
}

async fn keep(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    book: &AdsBook,
    action: &str,
) -> Result<(), AppError> {
    r.ads().save_book(book).await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            action,
            "ads_book",
            ctx.workspace_id.0,
            json!({}),
        )?)
        .await?;
    Ok(())
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InvoiceInput {
    /// Any day of the bill's month.
    #[serde(with = "jt_studio::time_compat::date")]
    pub month: Date,
    pub platform: AdsPlatform,
    pub amount_minor: i64,
    pub tax_minor: i64,
    pub currency: String,
    pub number: String,
    #[serde(default)]
    pub link: Option<String>,
}

/// `ads.invoice_save`: a platform's bill of a month; saved again it takes the earlier one's
/// place. It is a record of what was billed and pays nothing.
pub async fn invoice_save(d: &Deps, ctx: &Ctx, i: InvoiceInput) -> Result<BookOut, AppError> {
    ctx.require(Permission::AdsWork)?;
    let month = month_of(i.month);
    if month > ctx.now.date() {
        return Err(invalid("month", "not_in_the_future"));
    }
    if i.amount_minor <= 0 {
        return Err(invalid("amount_minor", "positive"));
    }
    if i.tax_minor < 0 || i.tax_minor > i.amount_minor {
        return Err(invalid("tax_minor", "0_to_the_amount"));
    }
    if i.currency.len() != 3 || !i.currency.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(invalid("currency", "three_capital_letters"));
    }
    let number = i.number.trim().to_owned();
    if number.is_empty() || number.chars().count() > 80 {
        return Err(invalid("number", "1_to_80_characters"));
    }
    let link = i
        .link
        .as_deref()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| {
            url::Url::parse(l)
                .ok()
                .filter(|u| u.scheme() == "https" && l.len() <= 2_000)
                .map(String::from)
                .ok_or_else(|| invalid("link", "an_https_address"))
        })
        .transpose()?;
    let mut r = open_tx(d, ctx, Permission::AdsWork).await?;
    let mut book = r.ads().book(true).await?;
    book.invoices
        .retain(|x| !(x.month == month && x.platform == i.platform && x.currency == i.currency));
    if book.invoices.len() >= MAX_INVOICES {
        return Err(refuse("too_many_invoices", "no more bills are kept"));
    }
    book.invoices.push(AdInvoice {
        id: d.ids.uuid(),
        month,
        platform: i.platform,
        amount_minor: i.amount_minor,
        tax_minor: i.tax_minor,
        currency: i.currency,
        number,
        link,
        saved_at: ctx.now,
    });
    keep(r.as_mut(), ctx, &book, "ads.invoice_save").await?;
    let campaigns = campaigns(r.as_mut()).await?;
    r.commit().await?;
    Ok(out(&campaigns, book, ctx.now))
}

/// `ads.signals_check`: what the ad account's website signals received in the last seven days,
/// asked of the platform now and kept as the last look.
pub async fn signals_check(
    d: &Deps,
    ctx: &Ctx,
    i: super::reach::AccountInput,
) -> Result<SignalOut, AppError> {
    let a = ad_account(d, ctx, i.capability_id).await?;
    let pixels = a
        .writer
        .site_signals(&a.credential, &a.public, ctx.now - Duration::days(7))
        .await
        .map_err(|e| provider_error(a.provider, e))?
        .ok_or_else(|| {
            refuse(
                "no_signals_on_this_platform",
                "this ad platform's website signals are not read here",
            )
        })?;
    let seen = SignalsSeen {
        at: ctx.now,
        pixels,
    };
    let mut r = open_tx(d, ctx, Permission::AdsWork).await?;
    let mut book = r.ads().book(true).await?;
    book.signals.insert(a.id, seen.clone());
    keep(r.as_mut(), ctx, &book, "ads.signals_check").await?;
    r.commit().await?;
    Ok(signal_out(a.id, seen))
}

/// Keeps when customer list `audience_id` was last sent.
pub(super) async fn list_sent(
    d: &Deps,
    ctx: &Ctx,
    audience_id: &str,
    name: &str,
    people: usize,
) -> Result<(), AppError> {
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let mut book = r.ads().book(true).await?;
    book.lists.insert(
        audience_id.to_owned(),
        ListSent {
            name: name.to_owned(),
            at: ctx.now,
            people,
        },
    );
    keep(r.as_mut(), ctx, &book, "ads.list_sent").await?;
    r.commit().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tax_is_added_to_the_nearest_kurus() {
        assert_eq!(with_tax(10_000, Some(20)), Some(12_000));
        assert_eq!(with_tax(333, Some(20)), Some(400));
        assert_eq!(with_tax(10_000, None), None);
    }

    #[test]
    fn a_shops_site_is_told_what_it_does_not_say() {
        let event = |event: &str, browser, match_score| crate::ports::connectors::SiteEvent {
            event: event.into(),
            browser,
            server: 0,
            match_score,
        };
        let seen = SignalsSeen {
            at: OffsetDateTime::UNIX_EPOCH,
            pixels: vec![SiteSignal {
                id: "1".into(),
                name: "Site".into(),
                events: vec![
                    event("ViewContent", 9, None),
                    event("AddToCart", 0, None),
                    event("Purchase", 2, Some(61)),
                ],
            }],
        };
        let out = signal_out(CapabilityId::new_v7(), seen);
        assert_eq!(out.missing, ["AddToCart"]);
        assert_eq!(out.weak, ["Purchase"]);
    }
}
