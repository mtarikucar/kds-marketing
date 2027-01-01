//! The prices, notes and business facts given with a conversation.

use super::*;

/// Whether a person on the team stated money in the person's current open `journey` (in the panel
/// or from the business's own app, by `presence`'s rule: never an automation's echo, the
/// assistant's own messages or one a person approved), among the messages `around` holds
/// ([`rules::states_money`] over their words: a bare number counts). Then the automatic replies
/// never quote in that journey, and state no card price.
pub(super) fn human_priced(
    around: &super::super::presence::Around,
    journey: Option<&Journey>,
    year: i32,
) -> bool {
    let Some(journey) = journey else {
        return false;
    };
    around.messages().iter().any(|m| {
        m.at >= journey.opened_at
            && around.writer(m) == Some(super::super::presence::Writer::Person)
            && rules::states_money(written_text(&m.body), year)
    })
}

/// The most notes on the customer the model reads ([`customer_notes`]): the latest.
pub(super) const MAX_NOTES: usize = 10;
/// The longest note on the customer the model reads, in characters.
pub(super) const MAX_NOTE_CHARS: usize = 1_000;

/// The business's own notes on conversation `c`'s customer (their journey, the open one or the
/// latest), oldest first: a person's or an agent's, at most [`MAX_NOTES`] (the latest), each cut to
/// [`MAX_NOTE_CHARS`]. The server's own notes (a hand-over's summary, an order's) are not read.
pub(super) async fn customer_notes(
    r: &mut dyn TenantRepos,
    c: &Conversation,
) -> Result<Vec<CustomerNote>, AppError> {
    let Some(journey) = super::super::active_or_latest_journey(r, c.person_id).await? else {
        return Ok(Vec::new());
    };
    let mut notes: Vec<Note> = r
        .notes()
        .list(journey.id)
        .await?
        .into_iter()
        .filter(|n| n.author != EventSource::System && !n.text.trim().is_empty())
        .collect();
    notes.sort_by_key(|n| n.at);
    let skip = notes.len().saturating_sub(MAX_NOTES);
    Ok(notes
        .into_iter()
        .skip(skip)
        .map(|n| CustomerNote {
            persons: matches!(n.author, EventSource::Human(_)),
            text: jt_knowledge::cut(n.text.trim(), MAX_NOTE_CHARS).replace('\n', " "),
        })
        .collect())
}

/// One of the business's notes on the customer ([`customer_notes`]), as the model reads it.
pub(super) struct CustomerNote {
    /// A person of the business wrote it (an agent's note is read, but its prices are not this
    /// customer's own: [`given_prices`]).
    persons: bool,
    text: String,
}

/// What the model is told of the business's notes on the customer ([`customer_notes`]).
pub(super) fn notes_part(notes: &[CustomerNote]) -> String {
    let mut out = String::from(
        "The business's own notes on this customer, oldest first (written by the business, never \
         by the customer; what they state holds, such as an agreed price, what is included and the \
         next steps):",
    );
    for note in notes {
        out.push_str("\n- ");
        out.push_str(&note.text);
    }
    out
}

/// The prices the business already gave this customer, in minor units: what a text that is not a
/// quote may state again exactly, even as this customer's own price ([`GIVEN_PRICES`]). Only a
/// person's or a quote's: the amounts ([`rules::amounts_stated`]) of the messages `around` holds
/// that a person of the business wrote (by `presence`'s rule), of the `notes` a person wrote, and
/// the quotes that went out (`quotes`, [`journey_quotes`]). The assistant's own messages, an
/// automation's and the business's other messages give none: what they stated of the cards'
/// prices stays a card's price ([`Snapshot::card_prices`]), and goes once the cards' prices do.
pub(super) fn given_prices(
    around: &super::super::presence::Around,
    notes: &[CustomerNote],
    quotes: &[i64],
    year: i32,
) -> Vec<i64> {
    let mut given: Vec<i64> = around
        .messages()
        .iter()
        .filter(|m| around.writer(m) == Some(super::super::presence::Writer::Person))
        .flat_map(|m| rules::amounts_stated(written_text(&m.body), year))
        .chain(
            notes
                .iter()
                .filter(|n| n.persons)
                .flat_map(|n| rules::amounts_stated(&n.text, year)),
        )
        .chain(quotes.iter().copied())
        .collect();
    given.sort_unstable();
    given.dedup();
    given
}

/// Whether the business named the payment method to this customer, in its messages among
/// `messages` that went out (whoever of it wrote them) or its `notes` on them: a reply may too.
pub(super) fn names_payment(messages: &[Message], notes: &[CustomerNote]) -> bool {
    messages
        .iter()
        .filter(|m| {
            m.direction == Direction::Outbound
                && matches!(m.status, MsgStatus::Sent | MsgStatus::Delivered)
        })
        .map(|m| written_text(&m.body))
        .chain(notes.iter().map(|n| n.text.as_str()))
        .any(rules::names_payment_method)
}

/// The words a customer asks about a price with: a stem a lower-cased word starts with.
pub(super) const PRICE_ASK_STEMS: &[&str] = &[
    "fiyat",
    "ücret",
    "tutar",
    "kaç para",
    "ne kadar",
    "kaça",
    "price",
    "cost",
    "how much",
];

/// Whether a customer's `text` asks about a price: a word of [`PRICE_ASK_STEMS`] or
/// [`BARGAIN_STEMS`], an amount or a currency it names.
pub(super) fn asks_price(text: &str, year: i32) -> bool {
    let lower = rules::normalise(text);
    let s = rules::scan(text, year);
    PRICE_ASK_STEMS
        .iter()
        .chain(BARGAIN_STEMS)
        .any(|w| lower.contains(w))
        || !s.amounts.is_empty()
        || !s.currency.is_empty()
}

/// The workspace's part of the instructions: who the business is, its cards, its rules, its
/// notes, its range. The same while none of them changes, so a provider can cache it.
pub(super) fn workspace_part(
    live: &Live,
    frame: Option<&jt_strategy::StrategyVersion>,
    price: &jt_knowledge::PriceRange,
    human_priced: bool,
) -> String {
    let identity = live.identity(frame);
    let mut out = format!("# The business\nName: {}\n", live.workspace_name());
    for (label, value) in [
        ("What it offers", &identity.product),
        ("How it speaks", &identity.voice),
        ("Its position", &identity.positioning),
        ("What sets it apart", &identity.usp),
    ] {
        if !value.trim().is_empty() {
            out.push_str(&format!("{label}: {}\n", value.trim()));
        }
    }
    out.push_str("\n# Knowledge cards\n");
    for (title, body) in live.reply_cards() {
        out.push_str(&format!("\n## {title}\n{body}\n"));
    }
    let brief = live.brief();
    if !brief.rules.is_empty() {
        out.push_str("\n# Rules: never break them\n");
        for line in &brief.rules {
            out.push_str(&format!("- {line}\n"));
        }
    }
    if !brief.notes.is_empty() {
        out.push_str("\n# The owner's latest notes\n");
        for line in &brief.notes {
            out.push_str(&format!("- {line}\n"));
        }
    }
    out.push_str(&format!(
        "\n# Price range for quotes\n{}–{} {} (the `quote` tool's amount is in whole {}, within \
         this range).\n",
        whole(price.min_minor),
        whole(price.max_minor),
        price.currency,
        price.currency,
    ));
    if human_priced {
        out.push_str(
            "\n# The team\nA person on the team already discussed the price in this conversation: \
             do not quote a new one. Repeat a price they gave exactly as they gave it, and \
             answer the rest yourself; hand over only when the customer wants a price they did \
             not give.\n",
        );
    }
    out
}

/// Minor units as whole units, with the kuruş only when there are some.
pub(super) fn whole(minor: i64) -> String {
    if minor % 100 == 0 {
        (minor / 100).to_string()
    } else {
        format!("{}.{:02}", minor / 100, (minor % 100).abs())
    }
}
