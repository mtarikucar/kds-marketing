//! What the ideas are planned from (`ideas.board*`, migration `0092_board`): the competitors
//! watched, the trends seen and what was decided on them, the campaigns, the series, the hashtag
//! sets, the words people search for, posts worth learning from, the proofs, the writing rules
//! and each account's profile; the creators and brands worked with, and the posts the people of
//! the business share.
//!
//! **One shape for all.** A record has a [`Kind`]: its fields, what makes it one of its kind and
//! whether a person answers for it. The form an agent reads, the checks and the panel's page
//! follow from it, so adding a kind is adding a [`KINDS`] entry.
//!
//! **Who writes.** An agent or a person who plans content. What an agent writes of a kind the
//! business answers for (competitors, the writing rules, a campaign that promises a discount or
//! costs money) waits for a person ([`decide`]); a competitor and the writing rules are worked
//! with meanwhile, an offer is not. What a person wrote, an agent does not change.
//!
//! **What reads it.** The work list offers what is missing (`needs`); the checks an agency
//! repeats are reviews (`results::reviews`) that stand on it; a delivered text keeps the writing
//! rules ([`copy_ok`]); a campaign counts its ideas, their posts and the orders that came with
//! its code ([`Progress`]).

use std::collections::BTreeMap;

use jt_capability::{CapabilityId, StoredStatus};
use jt_ledger::Actor;
use jt_studio::{Idea, IdeaStatus, PostFormat, SlotState, fold, istanbul_day};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::ideas::READ;
use super::{Deps, invalid, ledger_entry, modules};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::board::{BoardKind, BoardRecord, BoardState};
use crate::ports::studio::SlotQuery;
use crate::ports::{CapabilityFilter, TenantRepos};

/// What a field holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Words, up to that many characters.
    Text(usize),
    /// Up to so many lines of up to so many characters.
    Lines(usize, usize),
    /// One of these.
    Choice(&'static [&'static str]),
    /// A calendar day, `YYYY-MM-DD`.
    Day,
    Number(i64, i64),
    /// An http(s) address.
    Link,
    /// Another record's id.
    Id,
    Ids(usize),
    /// A profile's parts ([`PARTS`]), each with how it reads `now`, how it should (`want`) and
    /// whether a person changed it (`done`).
    Parts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    pub key: &'static str,
    pub shape: Shape,
    pub required: bool,
    /// What to write in it, in English, for an agent.
    pub ask: &'static str,
}

/// Whether what an agent writes waits for a person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asks {
    Never,
    Always,
    /// When it promises something or costs money.
    Offer,
}

/// What makes a record one of its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OneBy {
    Title,
    TitleAnd(&'static str),
    Field(&'static str),
    /// One per workspace.
    Workspace,
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kind {
    pub kind: BoardKind,
    asks: Asks,
    one_by: OneBy,
    /// The fields that go on after a person agreed: an agent writes them without another yes.
    after: &'static [&'static str],
    /// The fields an agent may add to an agreed record once: the record then waits for a new yes.
    adds: &'static [&'static str],
    pub fields: &'static [Field],
}

const fn must(key: &'static str, shape: Shape, ask: &'static str) -> Field {
    Field {
        key,
        shape,
        required: true,
        ask,
    }
}
const fn may(key: &'static str, shape: Shape, ask: &'static str) -> Field {
    Field {
        key,
        shape,
        required: false,
        ask,
    }
}

const SHORT: Shape = Shape::Text(300);
const LONG: Shape = Shape::Text(1_000);

/// The parts of a profile, with the most characters and lines the platform or the visitor takes.
pub const PARTS: &[(&str, usize, usize)] = &[
    ("name", 64, 1),
    ("bio", 150, 8),
    ("links", 1_000, 5),
    ("photo", 300, 4),
    ("contact", 300, 4),
    ("category", 100, 1),
    ("pins", 900, 3),
    ("highlights", 600, 12),
];

/// The places a business can post in. Jeeta publishes in the first ones, once their account is
/// connected ([`PUBLISHED_IN`]); in the others a person posts what an agent prepared.
const CHANNELS: &[&str] = &[
    "instagram",
    "facebook",
    "tiktok",
    "x",
    "linkedin",
    "youtube",
    "pinterest",
    "threads",
    "google_business",
    "whatsapp_channel",
    "whatsapp_status",
    "telegram_channel",
    "instagram_channel",
    "facebook_groups",
    "shop",
];
/// The kinds of account each published channel goes out through.
const PUBLISHED_IN: &[(&str, &[&str])] = &[
    ("instagram", &["instagram"]),
    ("facebook", &["facebook_page"]),
    ("tiktok", &["tiktok"]),
    ("x", &["x"]),
    ("linkedin", &["linkedin_page", "linkedin_member"]),
];
/// A channel is kept or closed by a look at its numbers once in so many days.
const CHANNEL_LOOK_DAYS: i64 = 90;
/// How far ahead a channel's posts should be there.
const CHANNEL_AHEAD_DAYS: i64 = 14;

/// What an agreement with a creator or a brand settles, a line each.
const TERMS: usize = 14;
const TERMS_ASK: &str = "the 14 things settled, one per line as subject: what was agreed: who, \
    what is made and how many, platform, days, what each gives, brief and messages, draft and \
    changes, approval before it goes out, advertising label, who may use the content where and \
    how long, other brands meanwhile, numbers shared afterwards, personal data, what happens when \
    one of them stops";

/// The kinds, in the order they are listed in.
pub const KINDS: &[Kind] = &[
    Kind {
        kind: BoardKind::Rival,
        asks: Asks::Always,
        one_by: OneBy::Title,
        after: &[],
        adds: &[],
        fields: &[
            must(
                "accounts",
                Shape::Lines(6, 300),
                "the addresses of its accounts and site, one per line",
            ),
            must("why", SHORT, "why this one is watched"),
            may("good_at", SHORT, "what it does better than this business"),
            may("weak_at", SHORT, "what it leaves open"),
        ],
    },
    Kind {
        kind: BoardKind::Trend,
        asks: Asks::Never,
        one_by: OneBy::Title,
        after: &[],
        adds: &[],
        fields: &[
            must("what", LONG, "what people do, as seen: shape, sound, words"),
            must("where", Shape::Link, "a post that shows it"),
            may(
                "decision",
                Shape::Choice(&["do", "skip"]),
                "do or skip, within 48 hours",
            ),
            may("because", SHORT, "why; comes with the decision"),
            may("idea_id", Shape::Id, "the idea it became, when it is done"),
        ],
    },
    Kind {
        kind: BoardKind::Campaign,
        asks: Asks::Offer,
        one_by: OneBy::TitleAnd("from"),
        after: &["result", "announced"],
        adds: &[],
        fields: &[
            must(
                "type",
                Shape::Choice(&["campaign", "launch", "sale_day", "contest", "event", "live"]),
                "launch: a new product; contest: a prize draw; event: a fair, a workshop, an \
                 opening; live: a live stream. All of these but campaign and sale_day are told before, \
                 on and after their days",
            ),
            must("goal", SHORT, "what it is for, with a number"),
            must("message", SHORT, "the one thing every post of it says"),
            must("from", Shape::Day, "its first day"),
            must("to", Shape::Day, "its last day"),
            must("measure", SHORT, "the number it is judged by"),
            may("audience", SHORT, "who it speaks to"),
            may(
                "budget",
                SHORT,
                "what it costs, when it costs something; a person agrees to it",
            ),
            may(
                "discount",
                Shape::Number(1, 90),
                "percent off; a person agrees to it",
            ),
            may(
                "code",
                Shape::Text(40),
                "the code a customer gives; orders opened with it are counted",
            ),
            may(
                "prize",
                SHORT,
                "contest: what is won, never money or gold; a person agrees to it",
            ),
            may(
                "rules",
                Shape::Lines(12, 300),
                "contest: who may join and how, until when, how many win, how the winner is drawn, \
                 one per line; one says that nobody under 18 may join",
            ),
            may(
                "permit",
                Shape::Choice(&["needed", "given", "not_needed"]),
                "contest: the permit of the lottery authority (in Türkiye Milli Piyango İdaresi). \
                 No post tells of a contest whose permit is still needed",
            ),
            may(
                "permit_why",
                SHORT,
                "contest: the permit's number, or the rule that says none is needed",
            ),
            may(
                "draw_on",
                Shape::Day,
                "contest: the day the winner is drawn",
            ),
            may(
                "announced",
                SHORT,
                "contest: where and when the winners were told, within 7 days of the draw; never \
                 their full names without their permission",
            ),
            may(
                "place",
                SHORT,
                "event: where it is and where the business stands",
            ),
            may(
                "tasks",
                Shape::Lines(20, 200),
                "event, live: what is done before, on the day (what is filmed, who asks whom for \
                 permission) and after, one per line, each with its day",
            ),
            may("result", LONG, "what it brought, once it is over"),
        ],
    },
    Kind {
        kind: BoardKind::Series,
        asks: Asks::Never,
        one_by: OneBy::Title,
        after: &[],
        adds: &[],
        fields: &[
            must("what", LONG, "what each part shows and how it is told"),
            must(
                "rhythm",
                Shape::Text(120),
                "how often, e.g. every second Tuesday",
            ),
            may("format", Shape::Text(60), "reel, carousel, story"),
            may("opening", SHORT, "how each part begins"),
        ],
    },
    Kind {
        kind: BoardKind::Partner,
        asks: Asks::Always,
        one_by: OneBy::Field("account"),
        after: &[
            "stage",
            "post_on",
            "brief",
            "sent_on",
            "draft",
            "feedback",
            "post",
            "label",
            "code",
            "reach",
            "messages",
            "result",
            "reuse",
            "followers",
            "views",
            "likes",
            "real",
            "real_why",
            "why",
        ],
        adds: &["offer", "gives", "terms"],
        fields: &[
            must(
                "type",
                Shape::Choice(&["creator", "brand"]),
                "a content creator, or another business to do something together with",
            ),
            must("account", Shape::Link, "its account or site"),
            must("why", SHORT, "why its audience is this business's audience"),
            may("followers", Shape::Number(0, 2_000_000_000), "followers"),
            may(
                "views",
                Shape::Number(0, 2_000_000_000),
                "the middle one of the views of its last ten posts",
            ),
            may(
                "likes",
                Shape::Number(0, 2_000_000_000),
                "likes and comments of a post, the middle one of its last ten",
            ),
            may(
                "real",
                Shape::Choice(&["real", "doubt", "fake"]),
                "whether its followers look real; needed for a creator",
            ),
            may(
                "real_why",
                SHORT,
                "what that was read from: likes and comments against followers, what the comments \
                 say, sudden growth",
            ),
            may(
                "offer",
                LONG,
                "the first message, written for this one: what of theirs was seen, what is \
                 proposed. A person sends it, never an agent",
            ),
            may(
                "gives",
                SHORT,
                "what the business gives: its product or service; money only when a card says the \
                 business pays",
            ),
            may(
                "stage",
                Shape::Choice(&["candidate", "offered", "agreed"]),
                "offered: the message went out; agreed: they said yes",
            ),
            may("terms", Shape::Lines(14, 300), TERMS_ASK),
            may(
                "signed_on",
                Shape::Day,
                "the day both agreed to the terms; a person writes it",
            ),
            may("post_on", Shape::Day, "the day its post goes out"),
            may(
                "brief",
                LONG,
                "what the post is about: two or three messages, what must be seen, what is not \
                 said; 14 days before",
            ),
            may("sent_on", Shape::Day, "the day the product went to them"),
            may("draft", Shape::Link, "their draft, 7 days before"),
            may(
                "feedback",
                LONG,
                "what to change in the draft, or that it is good; 3 days before",
            ),
            may(
                "post",
                Shape::Link,
                "the post, a joint one where the platform has it",
            ),
            may(
                "label",
                Shape::Choice(&["shown", "missing"]),
                "whether the post says in plain sight that it is advertising or a collaboration; \
                 a product given for free needs it too",
            ),
            may(
                "code",
                Shape::Text(40),
                "the code their followers give; orders opened with it are counted",
            ),
            may(
                "reach",
                Shape::Number(0, 2_000_000_000),
                "how many it reached",
            ),
            may(
                "messages",
                Shape::Number(0, 1_000_000),
                "how many wrote because of it",
            ),
            may(
                "result",
                LONG,
                "what it brought and whether to work together again",
            ),
            may(
                "reuse",
                SHORT,
                "where its content was used again within 30 to 90 days, or why it was not",
            ),
        ],
    },
    Kind {
        kind: BoardKind::TeamPost,
        asks: Asks::Never,
        one_by: OneBy::Field("link"),
        after: &[],
        adds: &[],
        fields: &[
            must("link", Shape::Link, "the post that went out"),
            must(
                "text",
                LONG,
                "what a person of the business may write above it, in their own voice; it says \
                 that they work there",
            ),
            may("until", Shape::Day, "the last day it is worth sharing"),
        ],
    },
    Kind {
        kind: BoardKind::Channel,
        asks: Asks::Always,
        one_by: OneBy::Field("channel"),
        after: &["looked_on", "numbers", "advice", "advice_why", "link"],
        adds: &[],
        fields: &[
            must(
                "channel",
                Shape::Choice(CHANNELS),
                "shop: the products of the shop shown on Instagram and Facebook",
            ),
            must(
                "use",
                Shape::Choice(&["yes", "no"]),
                "whether the business posts there; a no is worth writing too, so nobody asks again",
            ),
            must(
                "why",
                SHORT,
                "which of its customers are there and what for, or why it is not worth it",
            ),
            may(
                "per_month",
                Shape::Number(0, 120),
                "how many posts a month. As an agency plans: tiktok 10, x 12, linkedin 8 (two of \
                 them documents), youtube 4 (the reels without a watermark), pinterest 12, threads \
                 12, google_business 4, facebook_groups 8, whatsapp_channel 8, instagram_channel 4 \
                 (from 1,000 followers on); instagram and facebook follow the calendar's own rhythm",
            ),
            may("link", Shape::Link, "its address"),
            may(
                "looked_on",
                Shape::Day,
                "the last look at whether it is worth it",
            ),
            may(
                "numbers",
                SHORT,
                "what that look saw: posts, reach, followers, messages and orders since the last",
            ),
            may(
                "advice",
                Shape::Choice(&["keep", "close"]),
                "what the look says; a person closes a channel",
            ),
            may("advice_why", SHORT, "why"),
        ],
    },
    Kind {
        kind: BoardKind::HandPost,
        asks: Asks::Never,
        one_by: OneBy::Nothing,
        after: &[],
        adds: &[],
        fields: &[
            must(
                "channel",
                Shape::Choice(CHANNELS),
                "where a person posts it",
            ),
            must("day", Shape::Day, "the day it is posted"),
            must(
                "text",
                Shape::Text(5_000),
                "the whole text, ready to paste, written for this channel. A thread on X: its \
                 posts one after another, an empty line between them, each at most 280 characters",
            ),
            may("material_ids", Shape::Ids(10), "its files in the library"),
            may(
                "how",
                SHORT,
                "what to choose there: the group, the board, the title, the button, a document",
            ),
            may(
                "done_on",
                Shape::Day,
                "the day it went out; a person says it",
            ),
            may("link", Shape::Link, "where it stands"),
        ],
    },
    Kind {
        kind: BoardKind::TagSet,
        asks: Asks::Never,
        one_by: OneBy::Title,
        after: &[],
        adds: &[],
        fields: &[
            must(
                "tags",
                Shape::Lines(30, 60),
                "the hashtags, without the sign, one per line",
            ),
            may("when", SHORT, "for which posts"),
        ],
    },
    Kind {
        kind: BoardKind::SearchWord,
        asks: Asks::Never,
        one_by: OneBy::Title,
        after: &[],
        adds: &[],
        fields: &[
            must(
                "seen",
                SHORT,
                "where it was seen that people look for it (search suggestions, customers' words)",
            ),
            may("use", SHORT, "what to write about for it"),
        ],
    },
    Kind {
        kind: BoardKind::Example,
        asks: Asks::Never,
        one_by: OneBy::Field("link"),
        after: &[],
        adds: &[],
        fields: &[
            must("link", Shape::Link, "the post"),
            must("why", SHORT, "why it works"),
            must("take", SHORT, "what this business could take from it"),
        ],
    },
    Kind {
        kind: BoardKind::Proof,
        asks: Asks::Never,
        one_by: OneBy::Nothing,
        after: &[],
        adds: &[],
        fields: &[
            must(
                "type",
                Shape::Choice(&["review", "photo", "video", "number", "press"]),
                "what it is",
            ),
            must("text", LONG, "word for word, or what it shows"),
            must(
                "permission",
                Shape::Choice(&["given", "asked", "none"]),
                "whether it may be shown; only given may go out",
            ),
            may(
                "person",
                Shape::Text(120),
                "whose, only when they allowed the name",
            ),
            may("link", Shape::Link, "where it stands"),
            may("until", Shape::Day, "the last day it may be shown"),
            may("material_ids", Shape::Ids(10), "its files in the library"),
        ],
    },
    Kind {
        kind: BoardKind::Writing,
        asks: Asks::Always,
        one_by: OneBy::Workspace,
        after: &[],
        adds: &[],
        fields: &[
            may(
                "use",
                Shape::Lines(60, 80),
                "words the business says, one per line",
            ),
            may(
                "avoid",
                Shape::Lines(60, 80),
                "words it never says; a text with one is not taken",
            ),
            may(
                "address",
                Shape::Choice(&["sen", "siz"]),
                "how it speaks to a reader",
            ),
            may(
                "emoji_most",
                Shape::Number(0, 30),
                "the most emoji in one text",
            ),
            may("emoji", Shape::Text(120), "the emoji it uses"),
            may(
                "call",
                SHORT,
                "what a text asks for at its end when nothing else is said",
            ),
            may(
                "openings",
                Shape::Lines(20, 200),
                "patterns of a first line, with ... where the subject goes",
            ),
            may(
                "second_language",
                Shape::Text(40),
                "the other language texts go out in too",
            ),
            may("second_voice", SHORT, "how it sounds in that language"),
            may(
                "second_words",
                Shape::Lines(60, 160),
                "the business's words in that language: word = word",
            ),
        ],
    },
    Kind {
        kind: BoardKind::Profile,
        asks: Asks::Never,
        one_by: OneBy::Field("capability_id"),
        after: &[],
        adds: &[],
        fields: &[
            must("capability_id", Shape::Id, "the account"),
            must(
                "parts",
                Shape::Parts,
                "name (at most 64 characters, a searched word in it), bio (at most 150, one \
                 promise and one call), links (at most 5, one per line), photo (the same on every \
                 account), contact, category, pins (at most 3 posts, one per line: who, what, how \
                 to buy), highlights (one per line); each {now, want}",
            ),
        ],
    },
];

/// The entry of `kind`.
pub fn kind(kind: BoardKind) -> &'static Kind {
    KINDS
        .iter()
        .find(|k| k.kind == kind)
        .expect("every kind has its entry")
}

/// How long a trend may wait for its decision.
const DECIDE_WITHIN: Duration = Duration::hours(48);
/// The competitors watched at least.
const RIVALS: usize = 5;
/// The most competitors on the list, the declined ones counted: past it none is asked for.
const RIVALS_SEEN: usize = 20;
/// The series running at least.
const SERIES: usize = 2;
/// The longest campaign, in days.
const CAMPAIGN_DAYS: i64 = 120;
/// A campaign is planned when none began in the last or begins in the next so many days: two a
/// year at least.
const CAMPAIGN_GAP: i64 = 150;
/// From how many days before a campaign its ideas should be there.
const CAMPAIGN_IDEAS_DAYS: i64 = 21;
/// How much of a text a reader sees before it is opened.
const FIRST_LINES: usize = 125;
/// The creators looked for in 30 days, and the most that may wait for an answer.
const CREATORS: usize = 10;
/// A brand to work with is looked for once in so many days.
const BRAND_DAYS: i64 = 90;
/// The winners are told within so many days of the draw.
const TELL_WINNERS_DAYS: i64 = 7;

fn conflict(reason: &str, message: &str, mut details: Value) -> AppError {
    details["reason"] = json!(reason);
    AppError::conflict_with(message, details)
}

/// `raw` as `shape` keeps it, or why not.
fn shaped(field: &str, shape: Shape, raw: &Value) -> Result<Value, AppError> {
    let text = |v: &Value, most: usize| -> Result<String, AppError> {
        let s = v
            .as_str()
            .map(str::trim)
            .ok_or_else(|| invalid(field, "words are needed here"))?;
        if s.is_empty() || s.chars().count() > most {
            return Err(invalid(field, &format!("1 to {most} characters")));
        }
        if s.chars().any(|c| c.is_control() && c != '\n') {
            return Err(invalid(field, "no control characters"));
        }
        Ok(s.to_owned())
    };
    let id = |v: &Value| -> Result<Value, AppError> {
        v.as_str()
            .and_then(|s| Uuid::parse_str(s).ok())
            .map(|id| json!(id))
            .ok_or_else(|| invalid(field, "a record's id"))
    };
    let list = |most: usize| -> Result<&Vec<Value>, AppError> {
        raw.as_array()
            .filter(|l| !l.is_empty() && l.len() <= most)
            .ok_or_else(|| invalid(field, &format!("a list of 1 to {most}")))
    };
    Ok(match shape {
        Shape::Text(most) => json!(text(raw, most)?),
        Shape::Lines(most, chars) => {
            let mut out: Vec<String> = Vec::new();
            for v in list(most)? {
                let line = text(v, chars)?;
                if !out.contains(&line) {
                    out.push(line);
                }
            }
            json!(out)
        }
        Shape::Choice(of) => match raw.as_str().filter(|s| of.contains(s)) {
            Some(s) => json!(s),
            None => return Err(invalid(field, &format!("one of {}", of.join(", ")))),
        },
        Shape::Day => json!(day(field, raw)?.to_string()),
        Shape::Number(least, most) => match raw.as_i64().filter(|n| (least..=most).contains(n)) {
            Some(n) => json!(n),
            None => return Err(invalid(field, &format!("{least} to {most}"))),
        },
        Shape::Link => {
            let s = text(raw, 600)?;
            let ok = url::Url::parse(&s)
                .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host().is_some());
            if !ok {
                return Err(invalid(field, "an http or https address"));
            }
            json!(s)
        }
        Shape::Id => id(raw)?,
        Shape::Ids(most) => Value::Array(list(most)?.iter().map(id).collect::<Result<_, _>>()?),
        Shape::Parts => parts(field, raw)?,
    })
}

fn day(field: &str, raw: &Value) -> Result<Date, AppError> {
    raw.as_str()
        .and_then(|s| Date::parse(s, &time::format_description::well_known::Iso8601::DATE).ok())
        .ok_or_else(|| invalid(field, "a day, YYYY-MM-DD"))
}

fn parts(field: &str, raw: &Value) -> Result<Value, AppError> {
    let given = raw
        .as_object()
        .ok_or_else(|| invalid(field, "the profile's parts"))?;
    let mut out = Map::new();
    for (name, part) in given {
        let at = format!("{field}.{name}");
        let Some((_, chars, lines)) = PARTS.iter().find(|(p, _, _)| p == name) else {
            return Err(invalid(&at, "not a part of a profile"));
        };
        let part = part
            .as_object()
            .ok_or_else(|| invalid(&at, "now, want and done"))?;
        let mut kept = Map::new();
        for (k, v) in part {
            match k.as_str() {
                "now" | "want" => {
                    let s = v
                        .as_str()
                        .map(str::trim)
                        .ok_or_else(|| invalid(&format!("{at}.{k}"), "words are needed here"))?;
                    // How it reads today may break any limit; how it should read keeps them.
                    let most = if k == "want" { *chars } else { 1_500 };
                    if s.chars().count() > most {
                        return Err(invalid(
                            &format!("{at}.{k}"),
                            &format!("at most {most} characters"),
                        ));
                    }
                    if k == "want" && s.lines().filter(|l| !l.trim().is_empty()).count() > *lines {
                        return Err(invalid(
                            &format!("{at}.{k}"),
                            &format!("at most {lines} lines"),
                        ));
                    }
                    kept.insert(k.clone(), json!(s));
                }
                "done" => {
                    let done = v
                        .as_bool()
                        .ok_or_else(|| invalid(&format!("{at}.done"), "true or false"))?;
                    if done {
                        kept.insert(k.clone(), json!(true));
                    }
                }
                _ => return Err(invalid(&format!("{at}.{k}"), "now, want or done")),
            }
        }
        out.insert(name.clone(), Value::Object(kept));
    }
    Ok(Value::Object(out))
}

/// The fields of a record after `change`: a null takes one out, a profile's parts are changed one
/// by one, the rest stays; then what its kind asks of the whole.
fn merged(
    k: &Kind,
    old: &Map<String, Value>,
    change: &Map<String, Value>,
) -> Result<Map<String, Value>, AppError> {
    let mut out = old.clone();
    for (key, raw) in change {
        let at = format!("data.{key}");
        let Some(f) = k.fields.iter().find(|f| f.key == key) else {
            return Err(invalid(&at, "not a field of this kind"));
        };
        if raw.is_null() {
            out.remove(key);
            continue;
        }
        let value = shaped(&at, f.shape, raw)?;
        if f.shape == Shape::Parts {
            let mut all = out
                .get(key)
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            for (name, part) in value.as_object().into_iter().flatten() {
                let mut whole = all
                    .get(name)
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                // Another wish, or a look that found it otherwise, is not done yet.
                let said = |k: &str| part.get(k).is_some_and(|v| whole.get(k) != Some(v));
                if said("want") || said("now") {
                    whole.remove("done");
                }
                for (k, v) in part.as_object().into_iter().flatten() {
                    whole.insert(k.clone(), v.clone());
                }
                all.insert(name.clone(), Value::Object(whole));
            }
            out.insert(key.clone(), Value::Object(all));
        } else {
            out.insert(key.clone(), value);
        }
    }
    if let Some(f) = k
        .fields
        .iter()
        .find(|f| f.required && !out.contains_key(f.key))
    {
        return Err(invalid(&format!("data.{}", f.key), "needed"));
    }
    match k.kind {
        BoardKind::Trend => {
            if out.contains_key("decision") != out.contains_key("because") {
                return Err(invalid("data.because", "a decision and why go together"));
            }
        }
        BoardKind::Campaign => {
            let (from, to) = (day("data.from", &out["from"])?, day("data.to", &out["to"])?);
            if to < from || to - from > Duration::days(CAMPAIGN_DAYS) {
                return Err(invalid(
                    "data.to",
                    &format!("from its first day to {CAMPAIGN_DAYS} days later"),
                ));
            }
            if out["type"] == json!("contest") {
                contest_ok(&out, to)?;
            }
        }
        BoardKind::Partner => partner_ok(&out)?,
        BoardKind::Channel
            if out["use"] == json!("yes") && !out.contains_key("per_month") && by_hand(&out) =>
        {
            return Err(invalid("data.per_month", "how many posts a month"));
        }
        BoardKind::HandPost if out["channel"] == json!("x") => {
            let long = |p: &str| p.trim().chars().count() > 280;
            let text = out["text"].as_str().unwrap_or_default();
            if text.split("\n\n").any(long) {
                return Err(invalid(
                    "data.text",
                    "each post of a thread at most 280 characters, an empty line between them",
                ));
            }
        }
        BoardKind::Writing if out.is_empty() => {
            return Err(invalid("data", "at least one rule"));
        }
        BoardKind::TagSet => {
            let tags: Vec<String> = out["tags"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|t| t.trim_start_matches('#').to_owned())
                .collect();
            if tags
                .iter()
                .any(|t| t.is_empty() || t.chars().any(|c| !c.is_alphanumeric() && c != '_'))
            {
                return Err(invalid("data.tags", "letters, numbers and _ only"));
            }
            out.insert("tags".into(), json!(tags));
        }
        _ => {}
    }
    Ok(out)
}

/// Whether a person posts in the channel, as Jeeta has no way to.
fn by_hand(data: &Map<String, Value>) -> bool {
    let of = data["channel"].as_str().unwrap_or_default();
    !PUBLISHED_IN.iter().any(|(c, _)| *c == of)
}

/// A prize draw says what is won, by which rules, when it is drawn and what the permit is.
fn contest_ok(data: &Map<String, Value>, to: Date) -> Result<(), AppError> {
    if let Some(f) = ["prize", "rules", "permit", "draw_on"]
        .into_iter()
        .find(|f| !data.contains_key(*f))
    {
        return Err(invalid(&format!("data.{f}"), "a contest needs it"));
    }
    if data["permit"] != json!("needed") && !data.contains_key("permit_why") {
        return Err(invalid(
            "data.permit_why",
            "the permit's number, or why none is needed",
        ));
    }
    if day("data.draw_on", &data["draw_on"])? < to {
        return Err(invalid("data.draw_on", "on its last day or later"));
    }
    if !lines_of(&data["rules"]).any(|l| l.contains("18")) {
        return Err(invalid(
            "data.rules",
            "one of them says that nobody under 18 may join",
        ));
    }
    Ok(())
}

fn partner_ok(data: &Map<String, Value>) -> Result<(), AppError> {
    let has = |f: &str| data.contains_key(f);
    if data["type"] == json!("creator") && !(has("real") && has("real_why")) {
        return Err(invalid(
            "data.real",
            "look at its last posts: whether its followers are real, and what says so",
        ));
    }
    if let Some(terms) = data.get("terms") {
        let full = |l: &str| {
            l.split_once(':')
                .is_some_and(|(a, b)| !a.trim().is_empty() && !b.trim().is_empty())
        };
        if lines_of(terms).count() != TERMS || !lines_of(terms).all(full) {
            return Err(invalid(
                "data.terms",
                &format!("{TERMS} lines, each subject: what was agreed"),
            ));
        }
        if !has("post_on") {
            return Err(invalid("data.post_on", "the agreement names the day"));
        }
    }
    Ok(())
}

fn lines_of(v: &Value) -> impl Iterator<Item = &str> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str)
}

/// Whether the record promises something or costs money.
fn offers(data: &Map<String, Value>) -> bool {
    ["budget", "discount", "code", "prize"]
        .iter()
        .any(|k| data.contains_key(*k))
}

fn key_of(k: &Kind, title: &str, data: &Map<String, Value>) -> Option<String> {
    let field = |f: &str| data.get(f).and_then(Value::as_str).unwrap_or_default();
    let key = match k.one_by {
        OneBy::Title => fold(title),
        OneBy::TitleAnd(f) => format!("{}:{}", fold(title), field(f)),
        OneBy::Field(f) => field(f).to_owned(),
        OneBy::Workspace => k.kind.key().to_owned(),
        OneBy::Nothing => return None,
    };
    Some(key).filter(|k| !k.is_empty())
}

// ---------------------------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------------------------

/// What came of a campaign or a series: its ideas, their posts and the orders with its code.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Progress {
    pub ideas: usize,
    /// The parts of it no idea is planned for: `before`, `during`, `after` its days.
    pub missing: Vec<&'static str>,
    pub posts: usize,
    pub published: usize,
    /// The latest numbers of its posts, summed.
    pub measured: BTreeMap<String, i64>,
    /// The orders opened with its code, the cancelled ones left out.
    pub orders: usize,
    /// What they came to, in minor units per currency.
    pub sold: BTreeMap<String, i64>,
}

/// A part of a profile that does not read as it should.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PartDue {
    pub part: String,
    /// `change` (a person changes it on the phone) or `check` (a person did, nobody looked yet).
    pub state: &'static str,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BoardItem {
    #[serde(flatten)]
    pub record: BoardRecord,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
    /// A profile's parts still to change or to look at.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub due: Vec<PartDue>,
    /// What comes next in a collaboration, a contest, a channel or a post by hand, when it is time for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<Step>,
    /// What does not hold in it: `name_without_search_word`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<&'static str>,
}

/// What comes next in a record that goes on for weeks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Step {
    /// A collaboration: `offer`, `send_offer`, `answer`, `terms`, `sign`, `brief`, `send_product`,
    /// `ask_draft`, `feedback`, `post`, `label`, `fix_label`, `result`, `reuse`. A contest:
    /// `permit`, `draw`, `announce`. A channel: `close_channel`. A post by hand: `hand_post`.
    pub step: &'static str,
    /// `agent` or `person`: what reaches somebody outside is a person's.
    pub by: &'static str,
    /// The last day for it.
    #[serde(
        with = "jt_studio::time_compat::date_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub until: Option<Date>,
}

/// What comes next in `rec` on `today`; nothing while it waits for a yes or before its time.
fn step(rec: &BoardRecord, today: Date) -> Option<Step> {
    if rec.state != BoardState::Active {
        return None;
    }
    match rec.kind {
        BoardKind::Partner => partner_step(rec, today),
        BoardKind::Campaign if rec.text("type") == Some("contest") => contest_step(rec, today),
        BoardKind::Channel
            if rec.text("use") == Some("yes") && rec.text("advice") == Some("close") =>
        {
            Some(Step {
                step: "close_channel",
                by: "person",
                until: None,
            })
        }
        BoardKind::HandPost if rec.text("done_on").is_none() => {
            let due = day_of(rec, "day").filter(|d| *d <= today)?;
            Some(Step {
                step: "hand_post",
                by: "person",
                until: Some(due),
            })
        }
        _ => None,
    }
}

fn day_of(rec: &BoardRecord, field: &str) -> Option<Date> {
    rec.data.get(field).and_then(|v| day(field, v).ok())
}

fn contest_step(rec: &BoardRecord, today: Date) -> Option<Step> {
    let person = |step, until| {
        Some(Step {
            step,
            by: "person",
            until,
        })
    };
    if rec.text("permit") == Some("needed") {
        return person("permit", day_of(rec, "from"));
    }
    let draw = day_of(rec, "draw_on")?;
    if today < draw || rec.text("announced").is_some() {
        return None;
    }
    if today == draw {
        return person("draw", Some(draw));
    }
    person("announce", Some(draw + Duration::days(TELL_WINNERS_DAYS)))
}

fn partner_step(rec: &BoardRecord, today: Date) -> Option<Step> {
    let has = |f: &str| rec.data.contains_key(f);
    let to = |step, by, until| Some(Step { step, by, until });
    match rec.text("stage").unwrap_or("candidate") {
        "candidate" if !has("offer") => return to("offer", "agent", None),
        "candidate" => return to("send_offer", "person", None),
        "offered" => return to("answer", "person", None),
        _ => {}
    }
    if !has("terms") {
        return to("terms", "agent", None);
    }
    if !has("signed_on") {
        return to("sign", "person", None);
    }
    let out = day_of(rec, "post_on")?;
    // How many days before its post a step ends; it is shown a week earlier.
    let before = |days: i64| Some(out - Duration::days(days));
    let near = |days: i64| out - today <= Duration::days(days + 7);
    if has("post") {
        return match rec.text("label") {
            None => to("label", "agent", Some(out + Duration::days(1))),
            Some("missing") => to("fix_label", "person", Some(out + Duration::days(1))),
            _ if today - out < Duration::days(7) => None,
            _ if !has("result") => to("result", "agent", Some(out + Duration::days(14))),
            _ if !has("reuse") && today - out >= Duration::days(30) => {
                to("reuse", "agent", Some(out + Duration::days(90)))
            }
            _ => None,
        };
    }
    if today >= out {
        return to("post", "person", Some(out));
    }
    if !has("brief") {
        return if near(14) {
            to("brief", "agent", before(14))
        } else {
            None
        };
    }
    if has("gives") && !has("sent_on") {
        return to("send_product", "person", before(14));
    }
    if !has("draft") {
        return if near(7) {
            to("ask_draft", "person", before(7))
        } else {
            None
        };
    }
    if !has("feedback") {
        return to("feedback", "agent", before(3));
    }
    None
}

/// A field as the form shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FieldForm {
    pub key: &'static str,
    pub required: bool,
    /// `text`, `lines`, `choice`, `day`, `number`, `link`, `id`, `ids` or `parts`.
    pub shape: &'static str,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub choices: &'static [&'static str],
    /// The most characters, lines, ids, or the highest number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub most: Option<i64>,
    pub ask: &'static str,
}

impl From<&Field> for FieldForm {
    fn from(f: &Field) -> Self {
        let (shape, choices, most): (_, &'static [&'static str], _) = match f.shape {
            Shape::Text(n) => ("text", &[], Some(n as i64)),
            Shape::Lines(n, _) => ("lines", &[], Some(n as i64)),
            Shape::Choice(of) => ("choice", of, None),
            Shape::Day => ("day", &[], None),
            Shape::Number(_, n) => ("number", &[], Some(n)),
            Shape::Link => ("link", &[], None),
            Shape::Id => ("id", &[], None),
            Shape::Ids(n) => ("ids", &[], Some(n as i64)),
            Shape::Parts => ("parts", &[], None),
        };
        FieldForm {
            key: f.key,
            required: f.required,
            shape,
            choices,
            most,
            ask: f.ask,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BoardOut {
    pub records: Vec<BoardItem>,
    /// The fields of the kind asked for.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub form: Vec<FieldForm>,
    pub needs: Needs,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardInput {
    /// Only records of this kind.
    #[serde(default)]
    pub kind: Option<BoardKind>,
    /// The closed ones too.
    #[serde(default)]
    pub closed: bool,
}

fn parts_due(rec: &BoardRecord) -> Vec<PartDue> {
    let parts = rec.data.get("parts").and_then(Value::as_object);
    PARTS
        .iter()
        .filter_map(|(name, _, _)| {
            let part = parts?.get(*name)?;
            let want = part["want"].as_str().filter(|w| !w.is_empty())?;
            if part["now"].as_str() == Some(want) {
                return None;
            }
            Some(PartDue {
                part: (*name).to_owned(),
                state: if part["done"] == json!(true) {
                    "check"
                } else {
                    "change"
                },
            })
        })
        .collect()
}

fn findings(rec: &BoardRecord, words: &[String]) -> Vec<&'static str> {
    let name = &rec.data.get("parts").unwrap_or(&Value::Null)["name"];
    let name = name["want"]
        .as_str()
        .filter(|w| !w.is_empty())
        .or(name["now"].as_str())
        .unwrap_or_default();
    if !name.is_empty() && !words.is_empty() && !words.iter().any(|w| says(name, w)) {
        vec!["name_without_search_word"]
    } else {
        Vec::new()
    }
}

/// Whether `text` has every word of `phrase`, whatever is added to its end: "figürü" says
/// "figür", and "kitaplığı" says "kitaplık".
fn says(text: &str, phrase: &str) -> bool {
    let text = fold(text);
    let said: Vec<&str> = text.split(' ').collect();
    fold(phrase).split(' ').all(|w| {
        let chars = w.chars().count();
        let stem: String = w
            .chars()
            .take(if chars > 4 { chars - 1 } else { chars })
            .collect();
        said.iter().any(|s| s.starts_with(&stem))
    })
}

/// The words people look for, as the business keeps them.
async fn search_words(r: &mut dyn TenantRepos) -> Result<Vec<String>, AppError> {
    Ok(r.board()
        .list(Some(BoardKind::SearchWord), false)
        .await?
        .into_iter()
        .map(|w| w.title)
        .collect())
}

/// The parts of campaign `rec` none of `ideas` is planned for.
fn phases_missing(rec: &BoardRecord, ideas: &[&Idea]) -> Vec<&'static str> {
    let at = |f: &str| rec.data.get(f).and_then(|v| day(f, v).ok());
    let (Some(from), Some(to)) = (at("from"), at("to")) else {
        return Vec::new();
    };
    let days: Vec<Date> = ideas.iter().filter_map(|i| i.day).collect();
    let mut out = Vec::new();
    let launch = matches!(
        rec.text("type"),
        Some("launch" | "contest" | "event" | "live")
    );
    if launch && !days.iter().any(|d| *d < from) {
        out.push("before");
    }
    if !days.iter().any(|d| (from..=to).contains(d)) {
        out.push("during");
    }
    if launch && !days.iter().any(|d| *d > to) {
        out.push("after");
    }
    out
}

fn belongs(idea: &Idea, rec: &BoardRecord) -> bool {
    idea.status != IdeaStatus::Rejected
        && idea.status != IdeaStatus::Parked
        && match rec.kind {
            BoardKind::Campaign => idea.campaign_id == Some(rec.id),
            BoardKind::Series => idea.series_id == Some(rec.id),
            _ => false,
        }
}

/// The records, the newest first, with what came of the campaigns and the series and what is
/// missing on the board. Needs what the ideas need.
pub async fn board(d: &Deps, ctx: &Ctx, i: BoardInput) -> Result<BoardOut, AppError> {
    ctx.require_any(READ)?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let rows = r.board().list(i.kind, i.closed).await?;
    let words = search_words(r.as_mut()).await?;
    let has = |k: BoardKind| rows.iter().any(|b| b.kind == k);
    let ideas = if has(BoardKind::Campaign) || has(BoardKind::Series) {
        r.ideas().list_ideas().await?
    } else {
        Vec::new()
    };
    let orders = if rows.iter().any(|b| b.text("code").is_some()) {
        r.sales()
            .orders(false, crate::ports::sales::MAX_ORDER_PAGE)
            .await?
    } else {
        Vec::new()
    };
    let mut records = Vec::with_capacity(rows.len());
    for rec in rows {
        let counted = matches!(rec.kind, BoardKind::Campaign | BoardKind::Series)
            || rec.kind == BoardKind::Partner && rec.text("code").is_some();
        let progress = if counted {
            let mine: Vec<Idea> = ideas.iter().filter(|x| belongs(x, &rec)).cloned().collect();
            let mut p = Progress {
                ideas: mine.len(),
                missing: phases_missing(&rec, &mine.iter().collect::<Vec<_>>()),
                ..Progress::default()
            };
            for t in super::ideas::traces(d, r.as_mut(), ctx, &mine).await? {
                p.posts += t.posts.len();
                p.published += t.posts.iter().filter(|x| x.published_at.is_some()).count();
                for (k, v) in super::ideas::measured_of(&t) {
                    *p.measured.entry(k).or_default() += v;
                }
            }
            if let Some(code) = rec.text("code").map(fold) {
                for o in orders.iter().filter(|o| {
                    !o.cancelled && o.code.as_deref().map(fold).as_deref() == Some(&code)
                }) {
                    p.orders += 1;
                    *p.sold.entry(o.currency.clone()).or_default() += o.amount_minor;
                }
            }
            Some(p)
        } else {
            None
        };
        let (due, findings) = if rec.kind == BoardKind::Profile {
            (parts_due(&rec), findings(&rec, &words))
        } else {
            (Vec::new(), Vec::new())
        };
        records.push(BoardItem {
            step: step(&rec, istanbul_day(ctx.now)),
            record: rec,
            progress,
            due,
            findings,
        });
    }
    Ok(BoardOut {
        records,
        form: i.kind.map_or_else(Vec::new, |k| {
            kind(k).fields.iter().map(FieldForm::from).collect()
        }),
        needs: needs(r.as_mut(), ctx.now).await?,
    })
}

// ---------------------------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PutInput {
    /// The record to change; left out, a new one is written.
    #[serde(default)]
    pub id: Option<Uuid>,
    /// A new record's kind.
    #[serde(default)]
    pub kind: Option<BoardKind>,
    /// Its name, 1 to 160 characters.
    #[serde(default)]
    pub title: Option<String>,
    /// Its fields; one left out stays, null takes it out.
    #[serde(default)]
    pub data: Map<String, Value>,
}

fn by_person(rec: &BoardRecord) -> bool {
    matches!(rec.written_by, Actor::Human { .. })
}

fn title_ok(raw: &str) -> Result<String, AppError> {
    let t = raw.trim();
    if t.is_empty() || t.chars().count() > 160 || t.chars().any(char::is_control) {
        return Err(invalid("title", "1 to 160 characters"));
    }
    Ok(t.to_owned())
}

/// What a record names is there: a profile's account, a trend's idea, a proof's files.
async fn named_ok(
    r: &mut dyn TenantRepos,
    data: &Map<String, Value>,
) -> Result<Option<String>, AppError> {
    let id = |f: &str| {
        data.get(f)
            .and_then(Value::as_str)
            .and_then(|s| Uuid::parse_str(s).ok())
    };
    if let Some(idea) = id("idea_id")
        && r.ideas().get_idea(jt_studio::IdeaId(idea)).await?.is_none()
    {
        return Err(invalid("data.idea_id", "no such idea"));
    }
    for m in data
        .get("material_ids")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| Uuid::parse_str(v.as_str()?).ok())
    {
        crate::usecases::studio::projects::material(r, jt_studio::MaterialId(m)).await?;
    }
    let Some(account) = id("capability_id") else {
        return Ok(None);
    };
    match r.capabilities().find(CapabilityId(account)).await? {
        Some(c) if c.status != StoredStatus::Retired => Ok(Some(c.name)),
        _ => Err(invalid("data.capability_id", "no such account")),
    }
}

/// Writes a record or changes one. `CONFLICT` `already_there` (`record_id`, `state`) for one that
/// is on the board already, `closed` for a change of a closed one, `person_wrote` when an agent
/// changes the writing rules, a competitor or an offer a person wrote or agreed to (what a
/// campaign brought may always be written).
pub async fn put(d: &Deps, ctx: &Ctx, i: PutInput) -> Result<BoardRecord, AppError> {
    ctx.require_any(READ)?;
    let person = crate::usecases::studio::library::person(ctx).is_some();
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let old = match i.id {
        Some(id) => Some(
            r.board()
                .lock(id)
                .await?
                .ok_or_else(|| AppError::not_found("no such record"))?,
        ),
        None => None,
    };
    let of = match (&old, i.kind) {
        (Some(o), None) => o.kind,
        (Some(o), Some(k)) if o.kind == k => k,
        (Some(_), Some(_)) => return Err(invalid("kind", "a record keeps its kind")),
        (None, Some(k)) => k,
        (None, None) => return Err(invalid("kind", "a new record needs its kind")),
    };
    let k = kind(of);
    let none = Map::new();
    let before = old.as_ref().map_or(&none, |o| &o.data);
    let data = merged(k, before, &i.data)?;
    // What goes on after the yes is not part of what a person agreed to.
    let outcome =
        old.is_some() && i.title.is_none() && i.data.keys().all(|f| k.after.contains(&f.as_str()));
    // What was not there when they agreed is added, and waits for a new yes.
    let addition = old.is_some()
        && i.title.is_none()
        && i.data.keys().all(|f| {
            k.after.contains(&f.as_str()) || k.adds.contains(&f.as_str()) && !before.contains_key(f)
        });
    let asks = match k.asks {
        Asks::Never => false,
        Asks::Always => !outcome,
        Asks::Offer => !outcome && (offers(&data) || offers(before)),
    };
    if let Some(o) = &old {
        if !o.is_open() {
            return Err(conflict(
                "closed",
                "the record is closed",
                json!({ "why": o.reason }),
            ));
        }
        if asks && !addition && !person && by_person(o) {
            return Err(conflict(
                "person_wrote",
                "a person wrote this or agreed to it: leave it as it is",
                json!({ "record_id": o.id }),
            ));
        }
    }
    let account = named_ok(r.as_mut(), &data).await?;
    let title = match (i.title, &old) {
        (Some(t), _) => title_ok(&t)?,
        (None, Some(o)) => o.title.clone(),
        (None, None) => match (k.one_by, account) {
            (OneBy::Workspace, _) => "Writing rules".to_owned(),
            (_, Some(name)) => title_ok(&name.chars().take(160).collect::<String>())?,
            _ => return Err(invalid("title", "a new record needs a title")),
        },
    };
    let key = key_of(k, &title, &data);
    let state = match (&old, asks && !person) {
        (Some(o), false) if !person => o.state,
        (_, true) => BoardState::Waiting,
        (_, false) => BoardState::Active,
    };
    let row = BoardRecord {
        id: old.as_ref().map_or_else(|| d.ids.uuid(), |o| o.id),
        kind: of,
        key: key.clone(),
        state,
        title,
        data,
        reason: None,
        written_by: match &old {
            Some(o) if outcome && !person => o.written_by.clone(),
            _ => ctx.actor.clone(),
        },
        created_at: old.as_ref().map_or(ctx.now, |o| o.created_at),
        updated_at: ctx.now,
    };
    let taken = match &key {
        Some(key) => r
            .board()
            .list(Some(of), true)
            .await?
            .into_iter()
            .find(|b| b.key.as_ref() == Some(key) && b.id != row.id),
        None => None,
    };
    let written = match (&taken, &old) {
        (Some(_), _) => false,
        (None, Some(_)) => {
            r.board().update(&row).await?;
            true
        }
        (None, None) => r.board().insert(&row).await?,
    };
    if !written {
        return Err(conflict(
            "already_there",
            "this is on the board already: change that one",
            json!({
                "record_id": taken.as_ref().map(|t| t.id),
                "state": taken.as_ref().map(|t| t.state),
                "why": taken.as_ref().and_then(|t| t.reason.clone()),
            }),
        ));
    }
    r.ledger()
        .append(ledger_entry(
            ctx,
            "ideas.board.written",
            "board_record",
            row.id,
            json!({"kind": row.kind, "state": row.state, "new": old.is_none()}),
        )?)
        .await?;
    r.commit().await?;
    Ok(row)
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecideInput {
    pub id: Uuid,
    /// `active` (agreed to, or brought back) or `closed` (turned down, over, no longer true).
    pub state: BoardState,
    /// Why it is closed (up to 300 characters); an agent always says it.
    #[serde(default)]
    pub reason: Option<String>,
}

/// Agrees to a record, closes it or brings it back. Only a person agrees or brings back
/// (`person_decides`); an agent closes what an agent wrote, saying why.
pub async fn decide(d: &Deps, ctx: &Ctx, i: DecideInput) -> Result<BoardRecord, AppError> {
    ctx.require_any(READ)?;
    let person = crate::usecases::studio::library::person(ctx).is_some();
    let reason = i
        .reason
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    if reason.as_deref().is_some_and(|s| s.chars().count() > 300) {
        return Err(invalid("reason", "up to 300 characters"));
    }
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let mut row = r
        .board()
        .lock(i.id)
        .await?
        .ok_or_else(|| AppError::not_found("no such record"))?;
    match i.state {
        BoardState::Waiting => return Err(invalid("state", "active or closed")),
        BoardState::Active if !person => {
            return Err(conflict(
                "person_decides",
                "a person of the business answers this",
                json!({}),
            ));
        }
        BoardState::Closed if !person && by_person(&row) => {
            return Err(conflict(
                "person_wrote",
                "a person wrote this or agreed to it: leave it as it is",
                json!({ "record_id": row.id }),
            ));
        }
        BoardState::Closed if !person && reason.is_none() => {
            return Err(invalid("reason", "say why it is closed"));
        }
        _ => {}
    }
    let from = row.state;
    row.state = i.state;
    row.reason = reason.filter(|_| i.state == BoardState::Closed);
    row.written_by = ctx.actor.clone();
    row.updated_at = ctx.now;
    r.board().update(&row).await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "ideas.board.decided",
            "board_record",
            row.id,
            json!({"kind": row.kind, "from": from, "to": row.state, "reason": row.reason}),
        )?)
        .await?;
    r.commit().await?;
    Ok(row)
}

/// An idea may name `id` as its campaign or series: an open record of `kind`.
pub(crate) async fn named(
    r: &mut dyn TenantRepos,
    field: &str,
    kind: BoardKind,
    id: Option<Uuid>,
) -> Result<(), AppError> {
    let Some(id) = id else { return Ok(()) };
    let open = r.board().list(Some(kind), false).await?;
    if open.iter().any(|b| b.id == id) {
        Ok(())
    } else {
        Err(AppError::not_found_with(
            "no such record on the board",
            json!({ "field": field }),
        ))
    }
}

// ---------------------------------------------------------------------------------------------
// What is missing
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TrendDue {
    pub record_id: Uuid,
    pub title: String,
    #[serde(with = "time::serde::rfc3339")]
    pub until: OffsetDateTime,
}

/// What is an agent's to do next in a collaboration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StepDue {
    pub record_id: Uuid,
    pub title: String,
    #[serde(flatten)]
    pub step: Step,
}

/// A channel whose next two weeks hold less than was decided.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChannelDue {
    pub record_id: Uuid,
    pub channel: String,
    pub missing: usize,
    /// Write its posts as `hand_post` records: Jeeta does not publish there, or no account of it
    /// is connected.
    pub by_hand: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CampaignDue {
    pub record_id: Uuid,
    pub title: String,
    /// The parts of it no idea is planned for: `before`, `during`, `after`.
    pub missing: Vec<&'static str>,
}

/// What an agency would have ready and this board has not.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Needs {
    /// The trends without a decision.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub trends: Vec<TrendDue>,
    /// The campaigns near whose ideas are not planned.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub campaigns: Vec<CampaignDue>,
    /// The campaigns that are over and do not say what they brought.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<Uuid>,
    /// None began lately or is coming.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub campaign: bool,
    /// How many more series.
    #[serde(skip_serializing_if = "is_zero")]
    pub series: usize,
    /// How many more competitors.
    #[serde(skip_serializing_if = "is_zero")]
    pub rivals: usize,
    /// The collaborations an agent goes on with.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<StepDue>,
    /// How many more creators to look at this month.
    #[serde(skip_serializing_if = "is_zero")]
    pub creators: usize,
    /// No brand to work with was found in three months.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub brand: bool,
    /// A campaign is on and the people of the business have nothing of it to share.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub team_post: bool,
    /// Nobody said yet where the business posts and where not.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub channels: bool,
    /// The channels with too few posts ahead.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub channel_posts: Vec<ChannelDue>,
    /// The channels in use nobody looked at for three months.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub channel_looks: Vec<Uuid>,
    /// There are no writing rules.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub writing: bool,
    /// The social accounts whose profile nobody looked at.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub profiles: Vec<CapabilityId>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// One piece of what is missing, which an agent does in one go. `missing` says how many of its
/// kind are still to be written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "task", rename_all = "snake_case")]
pub enum BoardJob {
    /// A trend to do or skip.
    Trend(TrendDue),
    /// A campaign whose ideas are not planned.
    CampaignIdeas(CampaignDue),
    /// A campaign that is over and does not say what it brought.
    CampaignResult {
        record_id: Uuid,
    },
    /// What comes next in a collaboration.
    Collaboration(StepDue),
    /// Something of the running campaign for the people of the business to share.
    TeamPost,
    /// A channel with too few posts ahead.
    ChannelPosts(ChannelDue),
    Writing,
    Rival {
        missing: usize,
    },
    Campaign,
    Profile {
        capability_id: CapabilityId,
        missing: usize,
    },
    Series {
        missing: usize,
    },
    Channels,
    ChannelLook {
        record_id: Uuid,
    },
    Creator {
        missing: usize,
    },
    Brand,
}

/// The most jobs offered at a time that have a day, and as many of those that have none.
const JOBS_AT_ONCE: usize = 2;

/// The first `JOBS_AT_ONCE` of `jobs`, beginning with another one every hour: one an agent cannot
/// do does not keep the others from it.
fn in_turn(mut jobs: Vec<BoardJob>, now: OffsetDateTime) -> Vec<BoardJob> {
    if !jobs.is_empty() {
        // 24 hours and 5 more make 29, a prime: an agent that comes once a day, always at the
        // same hour, begins with another one too.
        let hours = now.unix_timestamp() / 3_600;
        let turn = hours + 5 * (hours / 24);
        let first = usize::try_from(turn).unwrap_or(0) % jobs.len();
        jobs.rotate_left(first);
        jobs.truncate(JOBS_AT_ONCE);
    }
    jobs
}

/// What is missing as single jobs, a few at a time: what has a day first.
pub(crate) fn jobs(n: Needs, now: OffsetDateTime) -> Vec<BoardJob> {
    let mut dated: Vec<BoardJob> = n.trends.into_iter().map(BoardJob::Trend).collect();
    dated.extend(n.campaigns.into_iter().map(BoardJob::CampaignIdeas));
    dated.extend(n.steps.into_iter().map(BoardJob::Collaboration));
    dated.extend(n.team_post.then_some(BoardJob::TeamPost));
    dated.extend(n.channel_posts.into_iter().map(BoardJob::ChannelPosts));
    dated.extend(
        n.results
            .into_iter()
            .map(|record_id| BoardJob::CampaignResult { record_id }),
    );

    let some = |missing: usize| (missing > 0).then_some(missing);
    let mut standing: Vec<BoardJob> = Vec::new();
    standing.extend(n.writing.then_some(BoardJob::Writing));
    standing.extend(some(n.rivals).map(|missing| BoardJob::Rival { missing }));
    standing.extend(n.campaign.then_some(BoardJob::Campaign));
    standing.extend(n.profiles.first().map(|id| BoardJob::Profile {
        capability_id: *id,
        missing: n.profiles.len(),
    }));
    standing.extend(some(n.series).map(|missing| BoardJob::Series { missing }));
    standing.extend(n.channels.then_some(BoardJob::Channels));
    standing.extend(
        n.channel_looks
            .into_iter()
            .map(|record_id| BoardJob::ChannelLook { record_id }),
    );
    standing.extend(some(n.creators).map(|missing| BoardJob::Creator { missing }));
    standing.extend(n.brand.then_some(BoardJob::Brand));

    let mut out = in_turn(dated, now);
    out.extend(in_turn(standing, now));
    out
}

/// What is missing on the board now; nothing while the ideas are not installed or the workspace
/// has no social account.
pub(crate) async fn needs(r: &mut dyn TenantRepos, now: OffsetDateTime) -> Result<Needs, AppError> {
    let mut out = Needs::default();
    if !modules::installed(r, modules::IDEAS).await? {
        return Ok(out);
    }
    let accounts: Vec<CapabilityId> = r
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
        .into_iter()
        .filter(|c| {
            c.status == StoredStatus::Verified
                && crate::usecases::studio::chain::ORGANIC_KINDS.contains(&c.kind_key.as_str())
        })
        .map(|c| c.id)
        .collect();
    if accounts.is_empty() {
        return Ok(out);
    }
    let today = istanbul_day(now);
    let rows = r.board().list(None, true).await?;
    let of = |k: BoardKind| rows.iter().filter(move |b| b.kind == k);
    let open = |k: BoardKind| of(k).filter(|b| b.is_open());
    for t in open(BoardKind::Trend).filter(|t| t.text("decision").is_none()) {
        out.trends.push(TrendDue {
            record_id: t.id,
            title: t.title.clone(),
            until: t.created_at + DECIDE_WITHIN,
        });
    }
    let at = |b: &BoardRecord, f: &str| b.data.get(f).and_then(|v| day(f, v).ok());
    out.campaign = !of(BoardKind::Campaign).any(|c| {
        at(c, "from").is_some_and(|d| (d - today).whole_days().abs() <= CAMPAIGN_GAP)
            && (c.is_open() || at(c, "from").is_some_and(|d| d <= today))
    });
    let ideas = r.ideas().list_ideas().await?;
    for c in open(BoardKind::Campaign) {
        let (Some(from), Some(to)) = (at(c, "from"), at(c, "to")) else {
            continue;
        };
        if to < today {
            // Its posts are measured for a week after they went out.
            if today - to > Duration::days(7) && c.text("result").is_none() {
                out.results.push(c.id);
            }
            continue;
        }
        if from - today > Duration::days(CAMPAIGN_IDEAS_DAYS) {
            continue;
        }
        let mine: Vec<&Idea> = ideas.iter().filter(|i| belongs(i, c)).collect();
        let mut missing = phases_missing(c, &mine);
        // What had to come before its first day is past.
        missing.retain(|m| *m != "before" || from > today);
        if !missing.is_empty() {
            out.campaigns.push(CampaignDue {
                record_id: c.id,
                title: c.title.clone(),
                missing,
            });
        }
    }
    out.series = SERIES.saturating_sub(open(BoardKind::Series).count());
    if of(BoardKind::Rival).count() < RIVALS_SEEN {
        out.rivals = RIVALS.saturating_sub(open(BoardKind::Rival).count());
    }
    for p in open(BoardKind::Partner) {
        if let Some(step) = step(p, today).filter(|s| s.by == "agent") {
            out.steps.push(StepDue {
                record_id: p.id,
                title: p.title.clone(),
                step,
            });
        }
    }
    let partners = |of_type: &'static str, days: i64| {
        of(BoardKind::Partner)
            .filter(move |p| {
                p.text("type") == Some(of_type) && now - p.created_at < Duration::days(days)
            })
            .count()
    };
    let unanswered = open(BoardKind::Partner)
        .filter(|p| p.state == BoardState::Waiting)
        .count();
    out.creators = CREATORS
        .saturating_sub(partners("creator", 30))
        .min(CREATORS.saturating_sub(unanswered));
    out.brand = partners("brand", BRAND_DAYS) == 0;
    // What is on now, told since it began.
    let on = open(BoardKind::Campaign)
        .filter(|c| c.state == BoardState::Active && at(c, "to").is_some_and(|d| d >= today))
        .filter_map(|c| at(c, "from").filter(|d| *d <= today))
        .min();
    out.team_post =
        on.is_some_and(|from| !of(BoardKind::TeamPost).any(|p| istanbul_day(p.created_at) >= from));
    out.channels = of(BoardKind::Channel).next().is_none();
    let used: Vec<&BoardRecord> = open(BoardKind::Channel)
        .filter(|c| c.state == BoardState::Active && c.text("use") == Some("yes"))
        .collect();
    out.channel_looks = used
        .iter()
        .filter(|c| {
            let seen = at(c, "looked_on").unwrap_or_else(|| istanbul_day(c.created_at));
            today - seen >= Duration::days(CHANNEL_LOOK_DAYS)
        })
        .map(|c| c.id)
        .collect();
    out.channel_posts = channel_posts(r, &used, &rows, now).await?;
    out.writing = of(BoardKind::Writing).next().is_none();
    out.profiles = accounts
        .into_iter()
        .filter(|id| {
            let key = id.to_string();
            !of(BoardKind::Profile).any(|p| p.key.as_deref() == Some(&key))
        })
        .collect();
    Ok(out)
}

/// Which of the channels `used` hold too few posts for the next two weeks. Instagram and Facebook
/// are left to the calendar's rhythm (`studio::outlook`).
async fn channel_posts(
    r: &mut dyn TenantRepos,
    used: &[&BoardRecord],
    rows: &[BoardRecord],
    now: OffsetDateTime,
) -> Result<Vec<ChannelDue>, AppError> {
    let used: Vec<(&BoardRecord, i64)> = used
        .iter()
        .filter(|c| !matches!(c.text("channel"), Some("instagram" | "facebook")))
        .filter_map(|c| Some((*c, c.data.get("per_month")?.as_i64()?)))
        .filter(|(_, n)| *n > 0)
        .collect();
    if used.is_empty() {
        return Ok(Vec::new());
    }
    let today = istanbul_day(now);
    let until = now + Duration::days(CHANNEL_AHEAD_DAYS);
    let accounts: BTreeMap<CapabilityId, String> = r
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
        .into_iter()
        .filter(|c| c.status == StoredStatus::Verified)
        .map(|c| (c.id, c.kind_key.as_str().to_owned()))
        .collect();
    let planned: Vec<CapabilityId> = r
        .studio()
        .list_slots(SlotQuery {
            from: now,
            until,
            hypothesis_id: None,
            lane: None,
        })
        .await?
        .into_iter()
        .filter(|s| s.state != SlotState::Retired)
        .map(|s| s.capability_id)
        .collect();
    let mut out = Vec::new();
    for (c, per_month) in used {
        let channel = c.text("channel").unwrap_or_default();
        let kinds = PUBLISHED_IN
            .iter()
            .find(|(of, _)| *of == channel)
            .map_or(&[][..], |(_, kinds)| *kinds);
        let of_it = |id: &CapabilityId| {
            accounts
                .get(id)
                .is_some_and(|k| kinds.contains(&k.as_str()))
        };
        let by_hand = !accounts.keys().any(of_it);
        let ahead = planned.iter().filter(|id| of_it(id)).count()
            + rows
                .iter()
                .filter(|p| {
                    p.kind == BoardKind::HandPost
                        && p.is_open()
                        && p.text("channel") == Some(channel)
                        && day_of(p, "day").is_some_and(|d| d >= today && d <= istanbul_day(until))
                })
                .count();
        // Two weeks of a month, a part of a post counted as one.
        let wanted = usize::try_from((per_month * CHANNEL_AHEAD_DAYS + 29) / 30).unwrap_or(0);
        if ahead < wanted {
            out.push(ChannelDue {
                record_id: c.id,
                channel: channel.to_owned(),
                missing: wanted - ahead,
                by_hand,
            });
        }
    }
    Ok(out)
}

/// What a review of the ideas stands on (`results::reviews`): the open records, their fields
/// whole, and what is missing.
pub(crate) async fn facts(r: &mut dyn TenantRepos, now: OffsetDateTime) -> Result<Value, AppError> {
    let mut out = Map::new();
    for rec in r.board().list(None, false).await? {
        let list = out
            .entry(rec.kind.key())
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .expect("a list");
        // Older examples and proofs are read on the board.
        if list.len() < 60 {
            list.push(
                json!({"id": rec.id, "title": rec.title, "state": rec.state, "data": rec.data}),
            );
        }
    }
    out.insert("needs".into(), serde_json::to_value(needs(r, now).await?)?);
    Ok(Value::Object(out))
}

// ---------------------------------------------------------------------------------------------
// The writing rules on a text
// ---------------------------------------------------------------------------------------------

/// How the business writes, as every agent reads it beside the knowledge base.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct WritingOut {
    pub rules: Map<String, Value>,
    /// The words people look for: one of them stands in a post's first lines.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub search_words: Vec<String>,
    /// The hashtags of each subject.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub tag_sets: BTreeMap<String, Vec<String>>,
}

pub(crate) async fn writing(r: &mut dyn TenantRepos) -> Result<Option<WritingOut>, AppError> {
    let rows = r.board().list(None, false).await?;
    let out = WritingOut {
        rules: rows
            .iter()
            .find(|b| b.kind == BoardKind::Writing)
            .map(|b| b.data.clone())
            .unwrap_or_default(),
        search_words: rows
            .iter()
            .filter(|b| b.kind == BoardKind::SearchWord)
            .map(|b| b.title.clone())
            .collect(),
        tag_sets: rows
            .iter()
            .filter(|b| b.kind == BoardKind::TagSet)
            .map(|b| (b.title.clone(), b.lines("tags")))
            .collect(),
    };
    Ok((out != WritingOut::default()).then_some(out))
}

/// The words the writing rules rule out, folded as `jt_studio::check_words` compares them.
pub(crate) async fn avoided(r: &mut dyn TenantRepos) -> Result<Vec<String>, AppError> {
    Ok(r.board()
        .list(Some(BoardKind::Writing), false)
        .await?
        .iter()
        .flat_map(|b| b.lines("avoid"))
        .map(|w| fold(&w))
        .filter(|w| !w.is_empty())
        .collect())
}

/// The offers a person agreed to that hold today, as words a text may stand on.
pub(crate) async fn offers_in_force(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<String, AppError> {
    let today = istanbul_day(now);
    let mut out = String::new();
    for c in r.board().list(Some(BoardKind::Campaign), false).await? {
        let over = c
            .data
            .get("to")
            .and_then(|v| day("to", v).ok())
            .is_none_or(|to| to < today);
        if c.state != BoardState::Active
            || over
            || !offers(&c.data)
            || c.text("permit") == Some("needed")
        {
            continue;
        }
        out.push_str(&format!(
            "{}\n{}\n",
            c.title,
            c.text("message").unwrap_or_default()
        ));
        if let Some(n) = c.data.get("discount").and_then(Value::as_i64) {
            out.push_str(&format!("%{n} indirim, {n}% discount\n"));
        }
        if let Some(prize) = c.text("prize") {
            out.push_str(&format!("çekiliş ödülü, giveaway prize {prize}\n"));
        }
        if let Some(code) = c.text("code") {
            out.push_str(&format!("indirim kodu, discount code {code}\n"));
        }
    }
    Ok(out)
}

/// A text about to go out.
#[derive(Clone, Copy, Debug)]
pub struct Copy<'a> {
    pub format: PostFormat,
    /// The kind of the account it is for, when it is known.
    pub channel: Option<&'a str>,
    pub text: &'a str,
}

/// What a text asks its reader to do, one entry per thing.
const CALLS: &[(&str, &[&str])] = &[
    (
        "write",
        &[
            "dm den",
            "dm at",
            "dm yaz",
            "mesaj at",
            "mesaj yaz",
            "bize yaz",
            "whatsapp tan",
            "whatsapp dan",
            "dm us",
            "message us",
        ],
    ),
    (
        "link",
        &[
            "linke tikla",
            "linkten",
            "linkteki",
            "profildeki link",
            "biyografideki link",
            "link in bio",
        ],
    ),
    (
        "comment",
        &[
            "yoruma yaz",
            "yorumlara yaz",
            "yorumlarda bulus",
            "yorum yap",
            "yorum birak",
            "comment below",
        ],
    ),
    (
        "keep",
        &[
            "kaydet",
            "arkadasina gonder",
            "arkadasini etiketle",
            "save this",
        ],
    ),
];

fn emoji(text: &str) -> usize {
    let mut n = 0;
    let mut joined = false;
    for c in text.chars() {
        let u = c as u32;
        let tone = (0x1F3FB..=0x1F3FF).contains(&u);
        let is = !tone
            && ((0x1F300..=0x1FAFF).contains(&u)
                || (0x2600..=0x27BF).contains(&u)
                || matches!(u, 0x2B50 | 0x2B55 | 0x2B1B | 0x2B1C));
        // Two letters make a flag, and what a joiner adds is the same picture.
        if is && !joined {
            n += 2;
        } else if (0x1F1E6..=0x1F1FF).contains(&u) {
            n += 1;
        }
        joined = u == 0x200D;
    }
    n / 2
}

/// The texts of one delivery keep the writing rules: no more emoji than the business uses, one
/// thing asked of the reader, a searched word in the first lines, and each kind of account its
/// own text. `VALIDATION` naming the text and what to change; not a refused delivery.
pub async fn copy_ok(r: &mut dyn TenantRepos, texts: &[Copy<'_>]) -> Result<(), AppError> {
    AppError::all_of(copy_problems(r, texts).await?)
}

/// Everything [`copy_ok`] refuses in `texts`.
pub(crate) async fn copy_problems(
    r: &mut dyn TenantRepos,
    texts: &[Copy<'_>],
) -> Result<Vec<AppError>, AppError> {
    let mut problems = Vec::new();
    let most = r
        .board()
        .list(Some(BoardKind::Writing), false)
        .await?
        .iter()
        .find_map(|b| b.data.get("emoji_most").and_then(Value::as_i64));
    let words = search_words(r).await?;
    let mut refuse = |index: usize, reason: &str, message: &str, more: Value| {
        let mut details = json!({"field": format!("versions[{index}].text"), "reason": reason});
        for (k, v) in more.as_object().into_iter().flatten() {
            details[k] = v.clone();
        }
        problems.push(AppError::validation(message, details));
    };
    for (index, c) in texts.iter().enumerate() {
        // A story's text never goes out.
        if c.format == PostFormat::Story || c.text.trim().is_empty() {
            continue;
        }
        let used = emoji(c.text);
        if let Some(most) = most.filter(|m| used as i64 > *m) {
            refuse(
                index,
                "too_many_emoji",
                "the business writes with fewer emoji",
                json!({"max": most, "count": used}),
            );
        }
        let folded = format!(" {} ", fold(c.text));
        let asked: Vec<&str> = CALLS
            .iter()
            .filter(|(_, ways)| ways.iter().any(|w| folded.contains(&format!(" {w}"))))
            .map(|(name, _)| *name)
            .collect();
        if asked.len() > 1 {
            refuse(
                index,
                "several_calls",
                "the text asks its reader for more than one thing: keep the one that matters \
                 for this post",
                json!({ "calls": asked }),
            );
        }
        let first: String = c.text.chars().take(FIRST_LINES).collect();
        if !words.is_empty() && !words.iter().any(|w| says(&first, w)) {
            refuse(
                index,
                "search_word_missing",
                "none of the words people look for stands in the first two lines: open with the \
                 one that fits the post, in a natural sentence",
                json!({ "search_words": words }),
            );
        }
        if let Some(channel) = c.channel
            && let Some(other) = texts[..index].iter().position(|o| {
                o.format != PostFormat::Story
                    && o.channel.is_some_and(|k| k != channel)
                    && fold(o.text) == fold(c.text)
            })
        {
            refuse(
                index,
                "same_text",
                "two kinds of account get the same text: write this one for its own readers \
                 (length, tone, links, hashtags)",
                json!({ "same_as": format!("versions[{other}].text") }),
            );
        }
    }
    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap()
    }

    fn field(e: AppError) -> String {
        e.details["field"].as_str().unwrap_or_default().to_owned()
    }

    #[test]
    fn what_is_missing_is_offered_a_few_jobs_at_a_time_each_in_its_turn() {
        let at = |hours: i64| OffsetDateTime::UNIX_EPOCH + Duration::hours(490_000 + hours);
        assert!(jobs(Needs::default(), at(0)).is_empty());
        let needs = Needs {
            results: vec![Uuid::now_v7()],
            campaign: true,
            series: 2,
            rivals: 5,
            creators: 10,
            brand: true,
            channels: true,
            writing: true,
            profiles: vec![CapabilityId::new_v7(), CapabilityId::new_v7()],
            ..Needs::default()
        };
        // Every hour, and once a day at the same hour.
        for step in [1, 24] {
            let mut seen = std::collections::BTreeSet::new();
            for n in 0..8 {
                let now = jobs(needs.clone(), at(n * step));
                assert!(matches!(now[0], BoardJob::CampaignResult { .. }));
                assert_eq!(now.len(), 1 + JOBS_AT_ONCE);
                for j in &now[1..] {
                    let j = serde_json::to_value(j).unwrap();
                    seen.insert(j["task"].as_str().unwrap().to_owned());
                }
            }
            assert_eq!(seen.len(), 8, "{seen:?}");
        }
        let left = Needs {
            rivals: 3,
            ..Needs::default()
        };
        assert_eq!(jobs(left, at(0)), [BoardJob::Rival { missing: 3 }]);
    }

    #[test]
    fn every_kind_has_one_entry() {
        assert_eq!(KINDS.len(), BoardKind::ALL.len());
        for k in BoardKind::ALL {
            assert_eq!(kind(k).kind, k);
            assert_eq!(BoardKind::parse(k.key()), Some(k));
        }
    }

    #[test]
    fn a_record_keeps_its_form() {
        let k = kind(BoardKind::Campaign);
        let good = data(
            json!({"type": "launch", "goal": "20 sipariş", "message": "Yeni seri",
            "from": "2027-02-01", "to": "2027-02-14", "measure": "sipariş"}),
        );
        let kept = merged(k, &Map::new(), &good).unwrap();
        let with = |v: Value| merged(k, &kept, &data(v));
        assert_eq!(
            with(json!({"goal": null})).map_err(field),
            Err("data.goal".into())
        );
        assert_eq!(
            with(json!({"to": "2027-01-14"})).map_err(field),
            Err("data.to".into())
        );
        assert_eq!(
            with(json!({"mood": "x"})).map_err(field),
            Err("data.mood".into())
        );
        assert_eq!(
            with(json!({"discount": 95})).map_err(field),
            Err("data.discount".into())
        );
        assert!(offers(&with(json!({"code": "SUBAT10"})).unwrap()));
        assert!(!offers(&kept));
        let trend = kind(BoardKind::Trend);
        let seen = data(json!({"what": "x", "where": "https://example.com/p", "decision": "do"}));
        assert_eq!(
            merged(trend, &Map::new(), &seen).map_err(field),
            Err("data.because".into())
        );
        let tags = kind(BoardKind::TagSet);
        let kept = merged(
            tags,
            &Map::new(),
            &data(json!({"tags": ["#figür", "hediye"]})),
        )
        .unwrap();
        assert_eq!(kept["tags"], json!(["figür", "hediye"]));
    }

    #[test]
    fn a_profiles_part_is_done_until_it_reads_otherwise() {
        let k = kind(BoardKind::Profile);
        let id = Uuid::now_v7();
        let write = |old: &Map<String, Value>, v: Value| merged(k, old, &data(v)).unwrap();
        let mut rec = write(
            &Map::new(),
            json!({"capability_id": id, "parts": {"bio": {"now": "eski", "want": "yeni"}}}),
        );
        let due = |d: &Map<String, Value>| {
            parts_due(&BoardRecord {
                id,
                kind: BoardKind::Profile,
                key: None,
                state: BoardState::Active,
                title: "x".into(),
                data: d.clone(),
                reason: None,
                written_by: Actor::System {
                    component: "t".into(),
                },
                created_at: OffsetDateTime::UNIX_EPOCH,
                updated_at: OffsetDateTime::UNIX_EPOCH,
            })
            .into_iter()
            .map(|p| p.state)
            .collect::<Vec<_>>()
        };
        assert_eq!(due(&rec), ["change"]);
        rec = write(&rec, json!({"parts": {"bio": {"done": true}}}));
        assert_eq!(due(&rec), ["check"]);
        rec = write(&rec, json!({"parts": {"bio": {"now": "yine eski"}}}));
        assert_eq!(due(&rec), ["change"]);
        rec = write(&rec, json!({"parts": {"bio": {"now": "yeni"}}}));
        assert!(due(&rec).is_empty());
        let long = json!({"parts": {"bio": {"want": "a".repeat(151)}}});
        assert_eq!(
            merged(k, &rec, &data(long)).map_err(field),
            Err("data.parts.bio.want".into())
        );
        let links = json!({"parts": {"links": {"want": "a\nb\nc\nd\ne\nf"}}});
        assert!(merged(k, &rec, &data(links)).is_err());
    }

    #[test]
    fn a_searched_word_is_found_with_its_endings() {
        assert!(says("Kişiye özel figürünü yaptırdı", "kişiye özel figür"));
        assert!(says("Düğün hediyesi arayanlara", "düğün hediyesi"));
        assert!(says("Duvardaki kitaplığın yanı", "kitaplık"));
        assert!(!says("Bir kupa daha", "figür"));
    }

    #[test]
    fn emoji_are_counted_as_seen() {
        assert_eq!(emoji("Merhaba"), 0);
        assert_eq!(emoji("Hazır 🎉🎁"), 2);
        assert_eq!(emoji("Aile 👨‍👩‍👧 ve bayrak 🇹🇷"), 2);
        assert_eq!(emoji("El 👍🏽 kalp ❤️"), 2);
    }
}
