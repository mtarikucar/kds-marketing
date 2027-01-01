//! An answer that was refused: what the model is told, and what is sent where it cannot be put right.

use super::*;

/// The longest objection of the second check the model is told, and the owner's consult note
/// keeps, in characters.
pub(super) const MAX_OBJECTION_CHARS: usize = 300;

/// What the check said of a text it refused: the kind of what it refused, when it named one, and
/// its few words, when it said any.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Objection {
    pub(super) category: Option<CheckCategory>,
    pub(super) reason: Option<String>,
}

/// `text` on one line (every run of whitespace one space), cut to [`MAX_OBJECTION_CHARS`]: an
/// objection as the model is told it and the owner's note keeps it.
pub(super) fn one_paragraph(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    jt_knowledge::cut(&line, MAX_OBJECTION_CHARS)
}

/// What the model is told when the second check refused its answer: the objection when the
/// check gave one, and what to do about its kind ([`CheckCategory`]): for a price, the quote for
/// this customer's own price or the cards' prices as they state them; for a commitment, only the
/// cards' times; for a promise to write back, an answer or a question instead; and so on.
pub(super) fn check_repair(objection: Option<&Objection>, cards: bool) -> String {
    let why = objection
        .and_then(|o| o.reason.as_deref())
        .map(|o| format!(" ({})", one_paragraph(o)))
        .unwrap_or_default();
    let what = match objection.and_then(|o| o.category) {
        Some(CheckCategory::Price) if cards => format!(
            "It stated a price this message may not state. {OWN_PRICE}: answer with `quote` \
             (one amount, within the price range) when the customer is to get it now. Otherwise \
             state only {CARD_PRICES}, or no price at all."
        ),
        Some(CheckCategory::Price) => format!(
            "It stated a price this message may not state. {OWN_PRICES_GIVEN} State only {GIVEN}, \
             or no price at all."
        ),
        Some(CheckCategory::Commitment) => "It committed to a delivery or production time or \
             date the cards do not give. State only the times the cards give, as they give them; \
             when the customer needs it sooner than they allow, say so plainly and promise \
             nothing else."
            .to_owned(),
        Some(CheckCategory::WriteBack) => "It promised to look into something and write back, \
             or said when the business will write. Answer from the cards instead, or ask the \
             customer what is still missing."
            .to_owned(),
        Some(CheckCategory::PassedOn) => "It said that the matter was passed on, or that the \
             team or a person will write. You keep this conversation: answer yourself, and never \
             mention anyone else."
            .to_owned(),
        Some(CheckCategory::OrderFact) => "It stated as fact something about this customer's \
             order, payment or delivery that nothing here shows. State only what the cards and \
             the conversation show, and ask the customer for the rest."
            .to_owned(),
        Some(CheckCategory::Other) | None => "Write it again without that and keep the rest; \
             state no price, payment term, delivery or production commitment the cards and the \
             conversation do not hold."
            .to_owned(),
    };
    format!(
        "Your previous answer was not sent: the check refused it{why}. {what} If it said that \
         you are checking something or will get back to the customer, do not: answer, ask the \
         customer what is missing, or use `hand_over`."
    )
}

/// What kind of text a draft the run refused was ([`Refused`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Drafted {
    Reply,
    Quote,
    /// A hand-over's line to the customer.
    Line,
    /// An order's line before its link.
    Order,
    /// A discount's line before its price.
    Discount,
}

impl Drafted {
    /// The kind of text tool call `tool` sends.
    pub(super) fn of(tool: &ModelTool) -> Drafted {
        match tool {
            ModelTool::Reply { .. } => Drafted::Reply,
            ModelTool::Quote { .. } => Drafted::Quote,
            ModelTool::HandOver { .. } => Drafted::Line,
            ModelTool::CreateOrder { .. } => Drafted::Order,
            ModelTool::Discount { .. } => Drafted::Discount,
        }
    }

    /// What it is called in the owner's consult note.
    pub(super) fn words(self) -> &'static str {
        match self {
            Drafted::Reply => "reply",
            Drafted::Quote => "quote",
            Drafted::Line => "line to the customer",
            Drafted::Order => "order line",
            Drafted::Discount => "discount line",
        }
    }

    /// What it is called to the model.
    pub(super) fn told(self) -> &'static str {
        match self {
            Drafted::Reply => "reply",
            Drafted::Quote => "quote",
            Drafted::Line => "hand-over's line",
            Drafted::Order => "order's line",
            Drafted::Discount => "discount's line",
        }
    }
}

/// Who refused a draft, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum RefusedBy {
    /// The server's rules, with the refusal's code (a reply rule's, a quote rule's, or a state's
    /// such as `requote`); `money` when the text stated an amount or a money word.
    Rule { code: String, money: bool },
    /// The second check, with the kind it named and its objection on one line
    /// ([`one_paragraph`]).
    Check {
        category: Option<CheckCategory>,
        objection: Option<String>,
    },
}

/// One draft of a run the server's rules or the check refused: which model call wrote it, what
/// kind of text it was and who refused it why. Told to the model in the last attempt's note
/// ([`last_attempt_note`]) and to the owner in the consult note of a hand-over
/// ([`consult_note`]); never in a log line or the ledger.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Refused {
    pub(super) draft: u32,
    pub(super) what: Drafted,
    pub(super) by: RefusedBy,
}

impl Refused {
    /// What the draft tried, in the owner's words.
    pub(super) fn tried(&self) -> &'static str {
        match &self.by {
            RefusedBy::Check { category, .. } => match category {
                Some(CheckCategory::Price) => {
                    "stated a price, an amount or a payment term outside a quote"
                }
                Some(CheckCategory::Commitment) => {
                    "promised a delivery or production time the cards do not give"
                }
                Some(CheckCategory::WriteBack) => {
                    "promised to look and write back, or said when someone would write"
                }
                Some(CheckCategory::PassedOn) => "said that the matter was passed on to someone",
                Some(CheckCategory::OrderFact) => {
                    "stated as certain something about an order, a payment or a shipment that it cannot see"
                }
                Some(CheckCategory::Other) | None => "said something the cards do not support",
            },
            RefusedBy::Rule { code, money } => match code.as_str() {
                "passed_on" => "said that the matter was passed on to someone",
                "text_too_long" => "wrote more than fits in one message",
                "link_in_reply" => "gave a link that is not in the cards",
                "quote_out_of_range" => "gave a quote outside the price range",
                "quote_text_mismatch" => {
                    "did not write the amount exactly once in the quote, or wrote another amount"
                }
                "requote" => "tried to give a second quote",
                "quote_limit" => "tried to give a new quote after three",
                "requote_lower" => "tried to give a lower quote than before for the same request",
                "human_quoted" => {
                    "tried to quote in a conversation where someone on the team had talked about the price"
                }
                "price_without_quote" if *money => {
                    "wrote an amount that is not in the cards outside a quote"
                }
                "price_without_quote" => "wrote a number in a form that is not allowed",
                "empty_text" => "wrote an empty text",
                _ => "wrote something that breaks the server's rules",
            },
        }
    }

    /// Why it was refused, as the model is told in the last attempt's note.
    pub(super) fn told(&self) -> String {
        let what = self.what.told();
        match &self.by {
            RefusedBy::Check {
                category,
                objection,
            } => {
                let kind = match category {
                    Some(CheckCategory::Price) => ": a price it may not state",
                    Some(CheckCategory::Commitment) => {
                        ": a delivery or production time or date the cards do not give"
                    }
                    Some(CheckCategory::WriteBack) => {
                        ": a promise to look into something and write back"
                    }
                    Some(CheckCategory::PassedOn) => ": that the matter was passed on",
                    Some(CheckCategory::OrderFact) => {
                        ": something stated as fact about the customer's order"
                    }
                    Some(CheckCategory::Other) | None => "",
                };
                let said = objection
                    .as_deref()
                    .map(|o| format!(" (\"{o}\")"))
                    .unwrap_or_default();
                format!("the check refused your {what}{kind}{said}")
            }
            RefusedBy::Rule { code, money } => {
                let why = match code.as_str() {
                    "passed_on" => "it said that the matter was passed on",
                    "text_too_long" => "it was too long for one message",
                    "link_in_reply" => "it held a link the cards do not hold",
                    "price_without_quote" if *money => {
                        "it stated an amount neither the cards state nor the business gave \
                         this customer"
                    }
                    "price_without_quote" => "it held a number in a form that is not allowed",
                    "quote_text_mismatch" => {
                        "its text did not state its amount exactly once, or stated other money"
                    }
                    _ => "the server's rules refused it",
                };
                format!("the server refused your {what}: {why}")
            }
        }
    }
}

/// What is still refused in `answer` (verdict `verdict`), such that the last attempt is asked
/// before the owner is: a reply or a quote the check refused (`judge_refused`), or one the
/// server's rules refuse for its text (a reply rule's code, or a quote's text: `money` when it
/// stated money). `None` for anything else: an answer that may go, a check that could not be
/// had, a quote out of the owner's range (above the standard's top), a hand-over, an order or a
/// discount.
pub(super) fn still_refused(
    answer: &ModelAnswer,
    verdict: Verdict,
    s: &Snapshot,
    year: i32,
) -> Option<(&'static str, bool)> {
    if answer.stop != ModelStop::ToolUse {
        return None;
    }
    match &answer.tool {
        Some(ModelTool::Reply { .. } | ModelTool::Quote { .. }) if verdict == Verdict::Refused => {
            Some(("judge_refused", false))
        }
        Some(ModelTool::Reply { text }) => s
            .check(text, year)
            .err()
            .filter(|r| *r != rules::Refusal::EmptyText)
            .map(|r| (r.key(), states_money_parts(&s.refused(text, year)))),
        Some(ModelTool::Quote { amount, text, .. }) => {
            match rules::check_quote(*amount, text, s.range, &s.cards, year) {
                Err(
                    r @ (rules::Refusal::QuoteTextMismatch
                    | rules::Refusal::TextTooLong
                    | rules::Refusal::LinkInReply),
                ) => Some((r.key(), r == rules::Refusal::QuoteTextMismatch)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// What the model is told for the last attempt before the owner is asked ([`work`]): every
/// refusal of the run (`why`, [`Refused::told`]), then that only a plain `reply` may still go,
/// one that acknowledges the customer's message and asks only the standard's next question or
/// answers only what the cards state, with no price and no promise; or a `hand_over` when the
/// request is clearly outside the standard.
pub(super) fn last_attempt_note(why: &[Refused]) -> String {
    let told: Vec<String> = why.iter().map(|r| format!("- {}", r.told())).collect();
    let refused = if told.is_empty() {
        String::new()
    } else {
        format!(" What was refused:\n{}\n", told.join("\n"))
    };
    format!(
        "Your answers to this message were not sent.{refused} This is your last attempt before \
         the business is asked. {LAST_ATTEMPT}"
    )
}

/// The rule of the last attempt ([`last_attempt_note`]).
pub(super) const LAST_ATTEMPT: &str = "Answer with `reply` only: acknowledge the customer's message in a \
few words, then either ask only the next thing the \"Standard work and price\" card says is still \
missing before a price (whose figure it is, the style, a photo, when it is needed), or answer \
only what the cards state, as they state it. State no price or amount of money at all, no \
discount or payment term, no delivery or production time or date the cards do not give, no \
promise to look into anything or to write back, and never say that anything was passed on or \
that someone else will write. Only if the request clearly falls under what the cards name as \
outside the standard, use `hand_over` instead.";

/// The owner's consult note of a hand-over for `reason`, on the customer's journey: the model's
/// `summary` when it gave one (else the reason in plain words), then each draft of the run that
/// was refused (`why`), numbered in order, with what it tried and, for the check, its objection
/// on one line. `None` with neither a summary nor a refusal to tell.
pub(super) fn consult_note(reason: &str, summary: Option<&str>, why: &[Refused]) -> Option<String> {
    let head = match summary.map(str::trim).filter(|s| !s.is_empty()) {
        Some(summary) => jt_knowledge::cut(summary, MAX_SUMMARY_CHARS),
        None if !why.is_empty() => {
            format!("{}.", super::super::notices::reason_words(Some(reason)))
        }
        None => return None,
    };
    let mut out = format!("{KEEP_TITLE}: {head}");
    if !why.is_empty() {
        out.push_str("\nDrafts refused:");
        let mut why = why.to_vec();
        why.sort_by_key(|r| r.draft);
        let mut drafts: Vec<u32> = why.iter().map(|r| r.draft).collect();
        drafts.dedup();
        for r in &why {
            let n = drafts.iter().position(|d| *d == r.draft).unwrap_or(0) + 1;
            out.push_str(&format!(
                "\n- Draft {n} ({}): {}.",
                r.what.words(),
                r.tried()
            ));
            match &r.by {
                RefusedBy::Check {
                    objection: Some(objection),
                    ..
                } => out.push_str(&format!(" The check's objection: “{objection}”")),
                RefusedBy::Check {
                    objection: None, ..
                } => out.push_str(" The check gave no reason."),
                RefusedBy::Rule { .. } => out.push_str(" A server rule refused it."),
            }
        }
    }
    Some(out)
}

/// The hand-over reasons whose customer must hear something: a hand-over of one of them with no
/// line is asked for its line once ([`work`]). The others ask the model for no line (the customer
/// still gets the server's holding line, [`holding_line`]):
/// `asks_for_person` (the one true answer, that a person will write, is one no automatic message
/// may give, and a line from the assistant answers a request for a person with the assistant
/// again) and `other` (the server cannot tell what the point is, and the model judged the message
/// to need no answer: a message not meant for the business, spam). A line the rules or the check
/// refused is asked for again whatever the reason.
pub(super) const LINE_EXPECTED: &[&str] = &[
    "out_of_standard",
    "bulk_or_corporate",
    "complaint",
    "payment_problem",
    "not_covered",
];

/// What the model is told after why its hand-over's line was asked for again ([`line_repair`]).
pub(super) const LINE_REPAIR_TAIL: &str = "The business is asked about your point all the same. Answer again \
with `hand_over`, the same reason and summary, and in its `text` a short line to the customer in \
the business's own voice: acknowledge their message (say you are sorry for the wait or the \
trouble when they describe one), answer what you can, and say that you will look into the rest \
and write back in this chat. Never say when you will write back (no day, hour or length of time, \
not \"today\" or \"soon\"), and never state as fact what happened or admit a fault: you cannot see \
what happened. State no price, refund, replacement, delivery or production date, and never say \
that it was passed on or that the team or a person will write.";

/// What [`line_repair`] asks: the note to the model and, for a line that was refused, the ledger
/// entry `inbox.autoreply.refused` of the refusal (codes only; its run is filled in when the
/// repair is used).
pub(super) struct LineRepair {
    pub(super) note: String,
    pub(super) refused: Option<serde_json::Value>,
}

/// The repair of a hand-over's line of reason `reason` whose fate was `line` (`raw`, the line as
/// the model wrote it; `objection`, the check's): a line the reply rules refused (named as a
/// reply's repair names it), one the check refused (with its objection), or no line for a reason
/// of [`LINE_EXPECTED`]. None for a line that passed, one the check could not judge, and no line
/// for a reason silent by design.
pub(super) fn line_repair(
    reason: &str,
    line: &LineFate,
    raw: Option<&str>,
    objection: Option<&str>,
    s: &Snapshot,
    year: i32,
) -> Option<LineRepair> {
    let (why, refused) = match line {
        LineFate::Empty if LINE_EXPECTED.contains(&reason) => (
            "Your `hand_over` had no line for the customer, who would hear nothing.".to_owned(),
            None,
        ),
        LineFate::Judge => {
            let why = objection
                .map(|o| format!(" ({})", one_paragraph(o)))
                .unwrap_or_default();
            (
                format!(
                    "Your `hand_over`'s line to the customer was not sent: the check refused \
                     it{why}."
                ),
                Some(json!({ "reason": "judge_refused", "repair": 1 })),
            )
        }
        LineFate::Rule(code) => {
            let parts = raw.map(|l| s.refused(l, year)).unwrap_or_default();
            let what = if code.as_str() == rules::Refusal::PassedOn.key() {
                "it said that the matter was passed on, or that the team or a person will write"
                    .to_owned()
            } else if code.as_str() == rules::Refusal::TextTooLong.key() {
                "it was too long for one message".to_owned()
            } else if states_money_parts(&parts) {
                "it stated a price, an amount, a discount or a payment term".to_owned()
            } else if !parts.is_empty() {
                format!(
                    "the server's rules refused these parts of it: {}",
                    named_parts(&parts)
                )
            } else {
                "the server's rules refused it".to_owned()
            };
            let mut refused = json!({ "reason": code, "repair": 1 });
            if !parts.is_empty() {
                refused["refused"] = json!(part_kinds(&parts));
            }
            (
                format!("Your `hand_over`'s line to the customer was not sent: {what}."),
                Some(refused),
            )
        }
        _ => return None,
    };
    Some(LineRepair {
        note: format!("{why} {LINE_REPAIR_TAIL}"),
        refused,
    })
}

/// The model's hand-over reason as the server keeps it: one of [`HAND_OVER_REASONS`], `other` for
/// anything else.
pub(super) fn hand_over_reason(reason: &str) -> &'static str {
    HAND_OVER_REASONS
        .iter()
        .find(|r| **r == reason)
        .copied()
        .unwrap_or("other")
}

/// Whether conversation `id`'s open owner item for `reason` had its line already ([`item_line`]):
/// a hand-over of that point repeats no promise ([`keep`]).
pub(super) async fn item_told(
    deps: &Deps,
    ws: WorkspaceId,
    id: ConversationId,
    reason: &str,
) -> Result<bool, AppError> {
    let mut r = deps.uow.tenant(ws).await?;
    let Some(item) = r.auto_reply().owner_item(id, reason).await? else {
        return Ok(false);
    };
    Ok(item_open(r.as_mut(), &item).await? && item_line(r.as_mut(), &item).await?)
}

/// Whether the line queued for owner item `item` went to the customer, by its outbox row's state:
/// queued, sending, sent, or unknown (it may have gone) count; held for approval does not (a newer
/// line supersedes it and takes its place), nor refused (superseded, stale), failed, discarded or
/// gone.
pub(super) async fn item_line(r: &mut dyn TenantRepos, item: &OwnerItem) -> Result<bool, AppError> {
    let Some(outbox) = item.line_outbox_id else {
        return Ok(false);
    };
    Ok(r.outbox().get(outbox).await?.is_some_and(|row| {
        matches!(
            row.state.as_str(),
            "queued" | "sending" | "sent" | "unknown"
        )
    }))
}

/// The line of a hand-over answer, as the model wrote it.
pub(super) fn hand_over_line(answer: &Result<ModelAnswer, ModelError>) -> Option<String> {
    match answer {
        Ok(ModelAnswer {
            stop: ModelStop::ToolUse,
            tool: Some(ModelTool::HandOver { text, .. }),
            ..
        }) => text.clone(),
        _ => None,
    }
}

/// The line a repair of a hand-over's line brought: the `text` of a `hand_over` or of a `reply`
/// (the model may answer the customer with one), when not empty.
pub(super) fn new_line(answer: &ModelAnswer) -> Option<String> {
    match (&answer.stop, &answer.tool) {
        (
            ModelStop::ToolUse,
            Some(ModelTool::HandOver {
                text: Some(text), ..
            }),
        )
        | (ModelStop::ToolUse, Some(ModelTool::Reply { text })) => {
            Some(text.trim().to_owned()).filter(|t| !t.is_empty())
        }
        _ => None,
    }
}

/// What became of a hand-over's line before it is queued: `raw`, as the model wrote it; `answer`,
/// after the rules cut it ([`safe_answer`]); `verdict`, the second check's of what is left;
/// `repeat`, the point's open item had its line already, so it was checked without the hand-over
/// fact. [`LineFate::Empty`] for any other answer.
pub(super) fn line_fate(
    raw: Option<&str>,
    answer: &ModelAnswer,
    verdict: Verdict,
    s: &Snapshot,
    year: i32,
    repeat: bool,
) -> LineFate {
    let Some(ModelTool::HandOver { text, .. }) = &answer.tool else {
        return LineFate::Empty;
    };
    let Some(raw) = raw.map(str::trim).filter(|l| !l.is_empty()) else {
        return LineFate::Empty;
    };
    let rule = || {
        LineFate::Rule(
            s.check(raw, year)
                .err()
                .map_or("line_refused", |r| r.key())
                .to_owned(),
        )
    };
    match text.as_deref().map(str::trim).filter(|l| !l.is_empty()) {
        Some(left) if s.check(left, year).is_ok() => match verdict {
            Verdict::Allowed => LineFate::Passed {
                repaired: false,
                repeat,
            },
            Verdict::Refused => LineFate::Judge,
            Verdict::Unavailable | Verdict::OverLimit(_) => LineFate::Unchecked,
            Verdict::None => rule(),
        },
        _ => rule(),
    }
}

/// What the customer gets when the second check refused the answer twice (the owner is asked
/// too): no amount, no commitment, nothing passed on.
pub const SAFE_LINE: &str = "Mesajınızı aldım, bu konuyu netleştirip size buradan döneceğim.";

/// How many times a refused reply is asked for again ([`work`]).
pub(super) const MAX_REPAIRS: u32 = 2;
/// How many refused parts a repair's note names, and how long each may be, in characters.
pub(super) const MAX_REPAIR_PARTS: usize = 8;
pub(super) const MAX_REPAIR_PART_CHARS: usize = 40;

/// What the model is told when its reply is asked for again ([`repair_line`]): the parts of its
/// own answer the rules refused go between the two.
pub(super) const REPAIR_LEAD: &str = "Your previous answer was not sent: the server's rules refused these \
parts of it:";
pub(super) const REPAIR_TAIL: &str = "Write your answer again without them and keep the rest of what it \
said. Digits are allowed only in the forms your instructions list; write any other number in \
words. The price of this customer's own request is given only with `quote`; a price the cards \
state you may state exactly as they state it, and a price the business already gave this customer \
exactly as it gave it. Use `hand_over` only for a request outside the standard.";
/// [`REPAIR_TAIL`] once a price was given to this customer (a person's, or a quote's): the cards'
/// prices are no longer for a reply ([`Snapshot::cards_priced`]).
pub(super) const REPAIR_TAIL_GIVEN: &str = "Write your answer again without them and keep the rest of what \
it said. Digits are allowed only in the forms your instructions list; write any other number in \
words. A price was already given to this customer: state none of the cards' prices, only a price \
the business already gave this customer, exactly as it gave it. Use `hand_over` only for a \
request outside the standard.";
/// What the model is told of this customer's own price once one was given (a person's, or a
/// quote's): no card price, no new price ([`check_repair`]).
pub(super) const OWN_PRICES_GIVEN: &str = "A price was already given to this customer: the cards' prices are \
no longer stated, and no new price is offered.";
/// The prices a text may state once a price was given to this customer ([`check_repair`]).
pub(super) const GIVEN: &str =
    "a price the business already gave this customer, exactly as it gave it";

/// What a refused part is, as the model is told.
pub(super) fn part_kind_text(kind: rules::PartKind) -> &'static str {
    match kind {
        rules::PartKind::Number => "a number in a form that is not allowed",
        rules::PartKind::Amount => "an amount of money",
        rules::PartKind::Currency => "a currency",
        rules::PartKind::NumberWord => "a number word that makes an amount",
        rules::PartKind::Term => "a price, discount or payment word",
        rules::PartKind::Link => "a link the cards do not hold",
    }
}

/// The repair's note for the refused `parts` of the model's own reply: each part (at most
/// [`MAX_REPAIR_PARTS`]) and what it is, between [`REPAIR_LEAD`] and [`REPAIR_TAIL`] (or, once a
/// price was given to this customer and the cards' prices are closed (`cards` false),
/// [`REPAIR_TAIL_GIVEN`]).
pub(super) fn repair_line(parts: &[rules::RefusedPart], cards: bool) -> String {
    let tail = if cards {
        REPAIR_TAIL
    } else {
        REPAIR_TAIL_GIVEN
    };
    format!("{REPAIR_LEAD} {}. {tail}", named_parts(parts))
}

/// The refused `parts`, each (at most [`MAX_REPAIR_PARTS`]) quoted with what it is.
pub(super) fn named_parts(parts: &[rules::RefusedPart]) -> String {
    let named: Vec<String> = parts
        .iter()
        .take(MAX_REPAIR_PARTS)
        .map(|p| {
            let text: String = p.text.chars().take(MAX_REPAIR_PART_CHARS).collect();
            format!("\"{text}\" ({})", part_kind_text(p.kind))
        })
        .collect();
    let more = if parts.len() > MAX_REPAIR_PARTS {
        ", and more of the same"
    } else {
        ""
    };
    format!("{}{more}", named.join(", "))
}

/// The kinds of `parts` (their codes, each once, in a fixed order): what a ledger entry keeps of
/// a refused text.
pub(super) fn part_kinds(parts: &[rules::RefusedPart]) -> Vec<&'static str> {
    let mut kinds: Vec<rules::PartKind> = parts.iter().map(|p| p.kind).collect();
    kinds.sort();
    kinds.dedup();
    kinds.into_iter().map(rules::PartKind::key).collect()
}

/// What a repair asks ([`repair_note`]).
pub(super) struct Repair {
    /// The note to the model.
    pub(super) note: String,
    /// For a reply the rules refused: the refusal's code and the kinds of the parts refused.
    pub(super) refused: Option<(&'static str, Vec<&'static str>)>,
    /// The reply stated money ([`states_money_parts`]): the note names nothing, and only a
    /// `quote`, a `hand_over` or a reply the rules let through may follow.
    pub(super) money: bool,
}

/// What the model is told after a reply that stated money neither the cards nor the business
/// gave: no part is named (a rephrase is never coached); a quote, a reply the rules let through
/// (the cards' prices alone, or none) or, outside the standard, a hand-over may follow.
pub(super) const MONEY_REPAIR: &str = "Your previous answer was not sent: it stated a price, an amount, a \
discount or a payment term that neither the cards state nor the business gave this customer. The \
price of this customer's own request is given only with `quote` (one amount, within the price \
range). Answer now with `quote`, with a `reply` that states no amount but the cards' prices \
exactly as the cards state them, or, only for a request outside the standard, with `hand_over`.";
/// [`MONEY_REPAIR`] once a price was given to this customer (a person's, or a quote's): no card
/// price is suggested ([`Snapshot::cards_priced`]).
pub(super) const MONEY_REPAIR_GIVEN: &str = "Your previous answer was not sent: it stated a price, an amount, \
a discount or a payment term the business did not give this customer. A price was already given \
to this customer: the cards' prices are no longer stated, and no new price is offered. Answer now \
with a `reply` that states no amount but a price the business already gave this customer, exactly \
as it gave it, or, only for a request outside the standard, with `hand_over`.";
/// What the model is told after a reply that passed the matter on ([`rules::passes_on`]).
pub(super) const PASSED_ON_REPAIR: &str = "Your previous answer was not sent: it said that the matter was \
passed on, or that the team or a person will write. You keep this conversation: answer the \
customer yourself, and for a point you cannot answer, say briefly that you will confirm it and get \
back to them (with `hand_over` so the business is asked), without mentioning anyone else.";

/// Whether the refused `parts` hold money: an amount, a currency, a number word, a money or
/// payment word. A bare number of any length is not: it gets the naming repair, whose note says
/// a price goes only through `quote` (`2026 siparişleri`, `15x20` are ordinary words).
pub(super) fn states_money_parts(parts: &[rules::RefusedPart]) -> bool {
    parts
        .iter()
        .any(|p| !matches!(p.kind, rules::PartKind::Number | rules::PartKind::Link))
}

/// `answer` with a text the rules refuse for money or for passing the matter on cut to its own
/// sentences the rules let through ([`safe_reply`]): a reply's when the customer asked nothing
/// about price (none left: as it was), a hand-over's whatever they asked (none left: no text).
/// Anything else as it is.
pub(super) fn safe_answer(mut answer: ModelAnswer, s: &Snapshot, year: i32) -> ModelAnswer {
    let refused = |text: &str| {
        matches!(
            s.check(text, year),
            Err(rules::Refusal::PriceWithoutQuote | rules::Refusal::PassedOn)
        )
    };
    match &mut answer.tool {
        Some(ModelTool::Reply { text }) if !s.asks_price && refused(text.as_str()) => {
            if let Some(safe) = safe_reply(text.as_str(), s, year) {
                *text = safe;
            }
        }
        Some(ModelTool::HandOver { text, .. }) if text.as_deref().is_some_and(refused) => {
            *text = text.as_deref().and_then(|l| safe_reply(l, s, year));
        }
        _ => {}
    }
    answer
}

/// `text`'s own sentences that the rules let through, joined, when any are and the whole passes
/// too.
pub(super) fn safe_reply(text: &str, s: &Snapshot, year: i32) -> Option<String> {
    let kept: Vec<&str> = sentences(text)
        .into_iter()
        .filter(|p| s.check(p, year).is_ok())
        .collect();
    let out = kept.join(" ");
    (!out.is_empty() && s.check(&out, year).is_ok()).then_some(out)
}

/// `text` split into its sentences: after a line break, and after `.`, `!`, `?` or `…` that a
/// space or the end follows (`2.500` stays whole).
pub(super) fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let end = i + c.len_utf8();
        let last = chars.peek().is_none_or(|(_, n)| n.is_whitespace());
        if c == '\n' || (matches!(c, '.' | '!' | '?' | '…') && last) {
            let part = text[start..end].trim();
            if !part.is_empty() {
                out.push(part);
            }
            start = end;
        }
    }
    let rest = text[start..].trim();
    if !rest.is_empty() {
        out.push(rest);
    }
    out
}

/// What the model is told when it asks for a discount with no quote of its own to discount.
pub(super) const NO_QUOTE_TO_DISCOUNT: &str = "There is no quote of yours to discount in this conversation. \
If the customer asks for the price, use `quote`; otherwise answer in words, without bargaining.";
/// What the model is told after a quote lower than the last one for the same request.
pub(super) const REQUOTE_LOWER_REPAIR: &str = "Your previous answer was not sent: it quoted this customer's \
same request lower than the last quote they got. For the same request a new quote is never lower: \
a lower price goes only through the business's own discount policy. Answer again: keep to the \
price given, or, when the customer's request really changed (another figure, more people, a pet \
added, a different style or size), quote the new request with `new_request` true.";
/// What the model is told when it asks for a discount the customer did not ask for.
pub(super) const UNPROMPTED_DISCOUNT: &str = "The customer did not bargain: never offer a discount they did \
not ask for. Answer their message.";
/// What the model is told when no further discount can be given.
pub(super) const NO_FURTHER_DISCOUNT: &str = "No further discount can be given: the customer already has \
the best price. Say kindly, in words, that this is the best price you can offer, and carry on; do \
not hand over for this and do not promise that someone will call.";
/// The server's line when no further discount can be given and the model asked again.
pub(super) const BEST_PRICE_LINE: &str = "Size sunabileceğimiz en iyi fiyat bu.";
/// The server's line when the model asked for a discount with no quote of its own to discount.
pub(super) const NO_QUOTE_LINE: &str = "Size en uygun teklifi hazırlayalım: isteğinizi biraz daha anlatır \
mısınız?";

/// What the model is told when `answer` is worth asking for again ([`work`]): a `reply` the
/// server's rules refuse for money, a number or a link (the parts refused named,
/// [`repair_line`]); a `discount` that cannot be given (no quote of its own, the customer did not
/// bargain, nothing more to give). None otherwise.
pub(super) fn repair_note(answer: &ModelAnswer, s: &Snapshot, year: i32) -> Option<Repair> {
    match (&answer.stop, &answer.tool) {
        (ModelStop::ToolUse, Some(ModelTool::Reply { text })) => {
            let refusal = match s.check(text, year) {
                Err(rules::Refusal::PassedOn) => {
                    return Some(Repair {
                        note: PASSED_ON_REPAIR.to_owned(),
                        refused: Some((rules::Refusal::PassedOn.key(), Vec::new())),
                        money: false,
                    });
                }
                Err(r @ (rules::Refusal::PriceWithoutQuote | rules::Refusal::LinkInReply)) => r,
                _ => return None,
            };
            let parts = s.refused(text, year);
            let money = states_money_parts(&parts);
            Some(Repair {
                note: match (money, s.cards_priced) {
                    (true, true) => MONEY_REPAIR.to_owned(),
                    (true, false) => MONEY_REPAIR_GIVEN.to_owned(),
                    (false, cards) => repair_line(&parts, cards),
                },
                refused: Some((refusal.key(), part_kinds(&parts))),
                money,
            })
        }
        (
            ModelStop::ToolUse,
            Some(ModelTool::Quote {
                amount,
                new_request,
                ..
            }),
        ) if quote_refusal(s, &s.quotes, amount.checked_mul(100), *new_request)
            == Some("requote_lower") =>
        {
            Some(Repair {
                note: REQUOTE_LOWER_REPAIR.to_owned(),
                refused: Some(("requote_lower", Vec::new())),
                money: false,
            })
        }
        (ModelStop::ToolUse, Some(ModelTool::Discount { .. })) if !s.human_priced => {
            let note = match &s.bargain {
                None => NO_QUOTE_TO_DISCOUNT,
                Some(b) if !b.asked => UNPROMPTED_DISCOUNT,
                Some(b) if b.next.is_none() => NO_FURTHER_DISCOUNT,
                Some(_) => return None,
            };
            Some(Repair {
                note: note.to_owned(),
                refused: None,
                money: false,
            })
        }
        _ => None,
    }
}
