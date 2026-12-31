//! `/blog/modules/`: the modules businesses offer, for anyone to read. The page itself is built
//! with the panel (`site/landing/pages.mjs`); here the offers on show go between its two marks.

use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use jt_app::error::AppError;
use jt_app::ports::showcase::Pricing;
use jt_app::usecases::showcase::{self, PublicOffer};

use crate::error::ApiError;
use crate::state::AppState;
use crate::static_files::PAGE_CACHE;

/// Where the page is served, and where it lies in the panel's directory.
pub const PATH: &str = "/blog/modules/";
const FILE: &str = "blog/modules/index.html";
const OPEN: &str = "<!--offers-->";
const CLOSE: &str = "<!--/offers-->";

/// `200` with the page; `404` where the server has no built panel.
pub async fn page(State(state): State<AppState>) -> Result<Response, ApiError> {
    let missing = || AppError::not_found("no such page in the panel");
    let dir = state.panel_dir.as_deref().ok_or_else(missing)?;
    let page = std::fs::read_to_string(dir.join(FILE)).map_err(|_| missing())?;
    let page = filled(&page, &showcase::on_show(&state.deps).await?);
    let headers = [
        (header::CONTENT_TYPE, "text/html; charset=utf-8"),
        (header::CACHE_CONTROL, PAGE_CACHE),
    ];
    Ok((headers, page).into_response())
}

/// The page with `offers` in it; as it was built while there are none.
fn filled(page: &str, offers: &[PublicOffer]) -> String {
    let (Some(from), Some(to)) = (page.find(OPEN), page.find(CLOSE)) else {
        return page.to_owned();
    };
    if offers.is_empty() || to < from {
        return page.to_owned();
    }
    let list: String = offers.iter().map(item).collect();
    format!("{}<ul>{list}</ul>{}", &page[..from], &page[to..])
}

fn item(offer: &PublicOffer) -> String {
    let given = match offer.pricing {
        Pricing::Free => "Free".to_owned(),
        Pricing::Quote => "By quote".to_owned(),
        Pricing::Price { price_minor } => {
            format!(
                "{}.{:02} {}",
                price_minor / 100,
                price_minor % 100,
                showcase::CURRENCY
            )
        }
    };
    format!(
        "<li><h2>{}</h2><p class=\"by\">{} · {given}</p><p>{}</p></li>",
        escaped(&offer.title),
        escaped(&offer.seller),
        escaped(&offer.summary),
    )
}

/// A business wrote these words: none of them is markup here.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "<main><!--offers--><p>none yet</p><!--/offers--></main>";

    fn offer(pricing: Pricing) -> PublicOffer {
        PublicOffer {
            title: "Courier <script>".into(),
            summary: "Books the courier & tells the customer.".into(),
            seller: "A \"workshop\"".into(),
            pricing,
        }
    }

    #[test]
    fn the_page_stays_as_built_while_nothing_is_on_show() {
        assert_eq!(filled(PAGE, &[]), PAGE);
    }

    #[test]
    fn a_business_s_words_are_shown_and_never_run() {
        let page = filled(
            PAGE,
            &[
                offer(Pricing::Free),
                offer(Pricing::Price {
                    price_minor: 29_005,
                }),
            ],
        );
        assert!(
            !page.contains("none yet") && !page.contains("<script>"),
            "{page}"
        );
        assert!(page.contains("Courier &lt;script&gt;"), "{page}");
        assert!(page.contains("A &quot;workshop&quot; · Free"), "{page}");
        assert!(page.contains("290.05 TRY"), "{page}");
        assert!(page.contains("courier &amp; tells"), "{page}");
    }
}
