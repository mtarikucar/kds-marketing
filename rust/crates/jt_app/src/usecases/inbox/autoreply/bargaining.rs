//! A customer who asks for less, and the discount the owner allows.

use super::*;

/// The bargaining discount's state in a journey: its first automatic quote (every step is taken
/// from it, never from a discounted one), its current one (the customer's price now), the next
/// step and its price when one can still be given, and whether the customer bargained since the
/// current quote.
#[derive(Clone, Debug)]
pub(super) struct Bargain {
    pub(super) current: QuoteRow,
    /// `("preferred" | "largest", price in minor units)`.
    pub(super) next: Option<(&'static str, i64)>,
    pub(super) asked: bool,
}

/// `original` less `pct` percent, rounded up to a whole ten of the currency, never below `floor`.
pub(super) fn discounted(original: i64, pct: u8, floor: i64) -> i64 {
    let less = original.saturating_mul(100 - i64::from(pct)) / 100;
    let ten = 1_000;
    let rounded = (less + ten - 1) / ten * ten;
    rounded.max(floor)
}

/// The words a customer bargains with (asks for a discount, says it is expensive): a stem a
/// lower-cased word starts with. A named price counts too ([`rules::states_money`]).
pub(super) const BARGAIN_STEMS: &[&str] = &[
    "indirim",
    "pahal",
    "ucuz",
    "daha uygun",
    "düşür",
    "düşebilir",
    "düşer mi",
    "kırabilir",
    "kırar mı",
    "pazarlık",
    "son fiyat",
    "esnet",
    "discount",
    "cheaper",
    "expensive",
    "lower price",
    "best price",
];

/// Whether a customer's `text` bargains over the current price `current` (minor units): a word or
/// phrase of [`BARGAIN_STEMS`], or an amount in a money form (beside a currency, or with "bin" or
/// "k") lower than `current`. A bare number (an address, a quantity, a postcode) does not.
pub(super) fn bargains(text: &str, year: i32, current: i64) -> bool {
    // Turkish lower case ("İndirim" is "indirim"), the server's own normal form.
    let lower = rules::normalise(text);
    if BARGAIN_STEMS.iter().any(|s| lower.contains(s)) {
        return true;
    }
    if rules::scan(text, year)
        .amounts
        .iter()
        .any(|(_, minor)| *minor < current)
    {
        return true;
    }
    let words: Vec<&str> = lower
        .split(|c: char| c.is_whitespace() || matches!(c, '?' | '!' | ';' | '(' | ')'))
        .filter(|w| !w.is_empty())
        .collect();
    let number = |t: &str| -> Option<f64> {
        let t = t.trim_matches(|c: char| !c.is_ascii_digit());
        (!t.is_empty())
            .then(|| t.replace(',', "."))
            .and_then(|t| t.parse::<f64>().ok())
    };
    words.iter().enumerate().any(|(i, w)| {
        let thousands = if let Some(n) = w.strip_suffix('k').and_then(number) {
            Some(n)
        } else if let Some(n) = w
            .strip_suffix("bin")
            .filter(|n| !n.is_empty())
            .and_then(number)
        {
            Some(n)
        } else if words.get(i + 1).is_some_and(|n| n.starts_with("bin")) {
            number(w)
        } else {
            None
        };
        thousands.is_some_and(|n| (n * 100_000.0) < current as f64)
    })
}

/// [`Bargain`] for conversation `c` at `now`, by the workspace's policy `auto` and price range;
/// none while the policy allows no discount or the open journey has no automatic quote that went
/// out and is still valid.
pub(super) async fn bargain(
    r: &mut dyn TenantRepos,
    c: &Conversation,
    auto: &AutoReply,
    range: Range,
    now: OffsetDateTime,
) -> Result<Option<Bargain>, AppError> {
    let (preferred, largest) = auto.discount();
    if largest == 0 {
        return Ok(None);
    }
    let Some(journey) = r.journeys().open_for(c.person_id).await? else {
        return Ok(None);
    };
    // Each automatic quote, and whether a discount's step gave it.
    let mut automatic = Vec::new();
    for q in r.quotes().list(journey.id).await? {
        if let Some(run) = r.auto_reply().run_by_quote(q.id).await? {
            let step = run
                .reason
                .as_deref()
                .is_some_and(|r| r.starts_with("discount_"));
            automatic.push((q, step));
        }
    }
    automatic.sort_by_key(|(q, _)| (q.created_at, q.id));
    // The steps are counted from the quote of the request as it now is: the latest the `quote`
    // tool gave (a new request's quote starts them again), the current price the latest of all.
    let (Some((original, _)), Some((current, _))) = (
        automatic.iter().rev().find(|(_, step)| !step),
        automatic.last(),
    ) else {
        return Ok(None);
    };
    if current.quote.state != QuoteState::Sent
        || current.quote.valid_until <= now
        || !went_out(r, current.id).await?
    {
        return Ok(None);
    }
    let original = original.quote.amount_minor;
    let now_price = current.quote.amount_minor;
    let next = [("preferred", preferred), ("largest", largest)]
        .into_iter()
        .filter(|(_, pct)| *pct > 0)
        .map(|(step, pct)| (step, discounted(original, pct, range.min_minor)))
        .find(|(_, price)| *price < now_price);
    let year = now.year();
    let asked = r
        .messages()
        .recent(c.id, MAX_HISTORY)
        .await?
        .iter()
        .any(|m| {
            m.direction == Direction::Inbound
                && m.at >= current.created_at
                && bargains(written_text(&m.body), year, current.quote.amount_minor)
        });
    Ok(Some(Bargain {
        current: current.clone(),
        next,
        asked,
    }))
}

/// Whether the automatic message of quote `quote` reached the customer (or may have).
pub(super) async fn went_out(r: &mut dyn TenantRepos, quote: Uuid) -> Result<bool, AppError> {
    let Some(outbox) = r
        .auto_reply()
        .run_by_quote(quote)
        .await?
        .and_then(|run| run.outbox_id)
    else {
        return Ok(false);
    };
    let Some(row) = r.outbox().get(outbox).await? else {
        return Ok(false);
    };
    let sent = match r.messages().get(row.message_id).await? {
        Some(m) => matches!(m.status, MsgStatus::Sent | MsgStatus::Delivered),
        None => false,
    };
    Ok(sent || matches!(row.state.as_str(), "sent" | "sending" | "unknown"))
}

/// The workspace part's bargaining section: only while the workspace allows a discount, the same
/// for every conversation of the workspace (it sits in the cached block): its percentages and
/// the rules. Where a conversation stands goes in its own note ([`bargaining_note`]).
pub(super) fn bargaining_part(auto: &AutoReply) -> Option<String> {
    let (preferred, largest) = auto.discount();
    if largest == 0 {
        return None;
    }
    let steps = if preferred > 0 && preferred < largest {
        format!(
            "{preferred}% first, and only if the customer still bargains after that discounted \
             quote, at most {largest}%"
        )
    } else {
        format!("at most {largest}%")
    };
    Some(format!(
        "\n# Bargaining\nWhen the customer bargains over the price you quoted (asks for a \
         discount, says it is expensive, names a lower price), use `discount`: the business \
         allows {steps} off its first quote, and the server sets the price. Never offer a \
         discount the customer did not ask for. Never bargain in plain words or invent a price. \
         If the customer asks for a lower price and no discount can be given, say kindly that \
         this is the best price you can offer and carry on; do not hand over for this.\n"
    ))
}

/// Where a conversation stands in its bargaining, for the uncached note of its request: only
/// while the workspace allows a discount.
pub(super) fn bargaining_note(
    auto: &AutoReply,
    bargain: Option<&Bargain>,
    human_priced: bool,
) -> Option<String> {
    if auto.discount().1 == 0 {
        return None;
    }
    let now = match (human_priced, bargain) {
        (true, _) => "A person on the team discussed the price: no discount; hand over when the \
                      customer asks about price."
            .to_owned(),
        (false, None) => "There is no quote yet: if the customer bargains, quote first; no \
                          discount before a quote."
            .to_owned(),
        (false, Some(b)) if b.next.is_some() => {
            "A discount can be given now if the customer bargains.".to_owned()
        }
        (false, Some(_)) => "No further discount can be given: if the customer bargains, say \
                             kindly that this is the best price you can offer; do not hand over \
                             for this."
            .to_owned(),
    };
    Some(format!("Bargaining in this conversation: {now}"))
}

/// A whole amount as the customer reads it: `4.680 TL`, `1.250,50 TL`.
pub(super) fn money_text(minor: i64, currency: &str) -> String {
    let whole = (minor / 100).to_string();
    let mut grouped = String::new();
    for (i, ch) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(ch);
    }
    if minor % 100 != 0 {
        grouped.push_str(&format!(",{:02}", minor % 100));
    }
    let unit = if currency == "TRY" { "TL" } else { currency };
    format!("{grouped} {unit}")
}

/// The discounted quote's message: the model's short line (when it passes the reply rules and the
/// two still fit one message of the channel), then the server's line stating the price in the
/// workspace's currency.
pub(super) fn discount_message(lead: &str, price: i64, s: &Snapshot, year: i32) -> String {
    let line = format!("İndirimli fiyatımız: {}.", money_text(price, &s.currency));
    let lead = lead.trim();
    if lead.is_empty() || rules::check_reply(lead, &s.cards, year).is_err() {
        return line;
    }
    let both = format!("{lead}\n{line}");
    if s.fits(&both) { both } else { line }
}
