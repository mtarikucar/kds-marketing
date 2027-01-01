//! Reviews: what an agency writes for its client on fixed days (the month's report, the
//! quarter's, the year's) and what it looks over again and again on its own (the accounts, the
//! path from a post to an order, the strategy, the knowledge base, its own work).
//!
//! **One shape for all.** A review has a [`Kind`]: how often it is due, the sections its words
//! have and what to look at. The system reads the numbers (`super::facts`) and keeps them with
//! the words, so a report never shows a number its writer typed. Adding a review is adding a
//! [`KINDS`] entry; the work list, the form, the checks, the page, the email and the link follow.
//!
//! **Who writes.** An agent (or a person) with `flow.work`: `work.pending` offers a due one
//! (`review_due`), [`review_open`] answers its numbers and its form, [`review_write`] keeps it. The
//! system then mails the reports among them to the people who run the workspace
//! (`super::mail`), who answer in Jeeta ([`review_answer`]): the answer is a note in the
//! knowledge base, dated, which the agents file.
use std::collections::BTreeSet;

use jt_ledger::Actor;
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::facts::{self, Facts};
use super::{others, refused};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::board::BoardKind;
use crate::ports::results::{ReviewAnswer, ReviewRow};
use crate::usecases::social::posts as post_rules;
use crate::usecases::{Deps, invalid, ledger_entry, modules};

/// How often a review is due.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Every {
    /// Once a run of whole calendar months is over (1 a month, 3 a quarter, 12 a year), about
    /// those months.
    Months(i32),
    /// That many days after the last one, about the days since then and at least `look` days;
    /// the first at once.
    Days { days: i64, look: i64 },
    /// Once, when the first `after` days of a new business are over, about those days.
    Once { after: i64 },
}

/// What a review's section holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A few sentences.
    Text { max_sentences: usize },
    /// Rows, each a `text` and the named extra words; `optional` ones may be left out.
    Rows {
        min: usize,
        max: usize,
        fields: &'static [&'static str],
        optional: &'static [&'static str],
    },
}

/// One section of a review's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    pub key: &'static str,
    /// Its heading, for the email.
    pub title: &'static str,
    /// What to write in it, in English, for its writer.
    pub ask: &'static str,
    pub shape: Shape,
}

/// What numbers a review stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reads {
    /// The period's posts, accounts, money and learnings.
    Numbers,
    /// Those, and nothing more than the knowledge base's cards with their age.
    Cards,
    /// The advertising of the period (`usecases::ads::report`).
    Ads,
    /// Twenty pieces of finished work.
    Sample,
    /// What the ideas are planned from (`usecases::board`).
    Board,
    Nothing,
}

/// A kind of review.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kind {
    pub key: &'static str,
    /// Its name, for the email.
    pub name: &'static str,
    pub every: Every,
    /// Mailed to the people who run the workspace, who may answer it.
    pub report: bool,
    /// It asks how content they are with the work.
    pub asks_satisfaction: bool,
    /// The module whose work it looks at; without it there is nothing to review.
    module: &'static str,
    reads: Reads,
    /// What its writer does, in English.
    pub hint: &'static str,
    pub sections: &'static [Section],
}

impl Kind {
    /// The permission without which its writer cannot read what it stands on.
    pub(crate) fn needs(&self) -> Option<Permission> {
        match (self.reads, self.module) {
            (Reads::Ads, _) => Some(Permission::AdsWork),
            (_, "inbox") => Some(Permission::InboxWork),
            _ => None,
        }
    }
}

const fn text(key: &'static str, title: &'static str, ask: &'static str, max: usize) -> Section {
    Section {
        key,
        title,
        ask,
        shape: Shape::Text { max_sentences: max },
    }
}
const fn rows(
    key: &'static str,
    title: &'static str,
    ask: &'static str,
    (min, max): (usize, usize),
    fields: &'static [&'static str],
    optional: &'static [&'static str],
) -> Section {
    Section {
        key,
        title,
        ask,
        shape: Shape::Rows {
            min,
            max,
            fields,
            optional,
        },
    }
}

const SUMMARY: Section = text(
    "summary",
    "Summary",
    "At most five sentences a busy owner reads first: what went out, what it brought against the \
     period before, what comes next. Say plainly when it went badly.",
    5,
);
const GOALS: Section = rows(
    "goals",
    "Goals",
    "One row for each of facts.goals, in its order: text the goal, now the number today (or \
     'cannot be measured' and why).",
    (0, 20),
    &["now"],
    &["next"],
);
const DECISIONS: Section = rows(
    "decisions",
    "Decisions",
    "At most three things that will be done differently, each with the learning it follows from \
     (because) and the idea it became (idea_id, from jeeta_ideas_propose) when it is one.",
    (1, 3),
    &["because"],
    &["idea_id"],
);
const LEARNED: Section = rows(
    "learned",
    "Learned",
    "What the period taught, each with the numbers it rests on (evidence). Two at least when \
     anything went out; say 'not certain yet' when a few posts are all there is.",
    (0, 6),
    &["evidence"],
    &[],
);

/// The review at the end of a new business's first thirty days (`usecases::setup`).
pub const FIRST_MONTH: &str = "first_month";

/// The report on the competitors watched.
const RIVALS: &str = "rivals";

/// The week's advertising summary.
pub const ADS_WEEK: &str = "ads_week";

/// The reviews, in the order they are listed in; the work list offers the due reports first and
/// takes the checks in turns.
pub const KINDS: &[Kind] = &[
    Kind {
        key: FIRST_MONTH,
        name: "First 30 days",
        every: Every::Once { after: 30 },
        report: true,
        asks_satisfaction: true,
        module: modules::SOCIAL,
        reads: Reads::Numbers,
        hint: "Write how the first thirty days went, for the owner of a business that has just \
               started, in the language they write in. Read jeeta_workspace_setup for what they \
               told us at the start and which steps are not done: hold the work against that, not \
               against the numbers alone.",
        sections: &[
            SUMMARY,
            GOALS,
            text(
                "kept",
                "What we agreed at the start",
                "What was agreed at the start (the welcome form, the first call) and what of it \
                 was done and was not. Say plainly what is late and why.",
                6,
            ),
            LEARNED,
            DECISIONS,
            text(
                "plan",
                "What comes next",
                "What goes out next month and why, from the calendar.",
                6,
            ),
            rows(
                "questions",
                "Our questions for you",
                "One to three questions only the owner can answer and the work needs.",
                (1, 3),
                &[],
                &[],
            ),
        ],
    },
    Kind {
        key: "month",
        name: "Monthly report",
        every: Every::Months(1),
        report: true,
        asks_satisfaction: false,
        module: modules::SOCIAL,
        reads: Reads::Numbers,
        hint: "Write last month's report for the owner, in the language they write in, from the \
               numbers given. Read the posts named in best and worst (jeeta_social_own_post) \
               before you say why, jeeta_social_audience for the audience, \
               jeeta_inbox_community_report for how fast people were answered and what they \
               complained of, and the calendar for what comes next. A tool refused because its \
               module is not installed is left out: go by the numbers given.",
        sections: &[
            SUMMARY,
            GOALS,
            rows(
                "best",
                "Best posts",
                "Up to three of facts.best: source, and because, the reason you can point at in \
                 the post itself.",
                (0, 3),
                &["source", "because"],
                &[],
            ),
            rows(
                "worst",
                "Weakest posts",
                "Up to three of facts.worst, the same way.",
                (0, 3),
                &["source", "because"],
                &[],
            ),
            text(
                "audience",
                "Audience",
                "Who follows and who responds: ages, places, the hours they are there, and what \
                 changed. Below 100 followers the platform tells nothing: say that.",
                6,
            ),
            LEARNED,
            rows(
                "experiment",
                "Next experiment",
                "The one thing tried next month: variable (one, everything else kept the same), \
                 a and b (its two values), measure (the number that decides) and last_result \
                 (what last month's told).",
                (0, 1),
                &["variable", "a", "b", "measure"],
                &["last_result"],
            ),
            DECISIONS,
            text(
                "plan",
                "What comes next",
                "What goes out next month and why, from the calendar.",
                6,
            ),
            rows(
                "competitors",
                "Competitors and trends",
                "Up to five things worth knowing from the last review of the competitors \
                 (jeeta_results_reviews, review rivals) and the trends on the board \
                 (jeeta_ideas_board), each with where (its address).",
                (0, 5),
                &["where"],
                &[],
            ),
            rows(
                "questions",
                "Our questions for you",
                "One to three questions only the owner can answer and the work needs.",
                (1, 3),
                &[],
                &[],
            ),
        ],
    },
    Kind {
        key: "quarter",
        name: "Quarterly review",
        every: Every::Months(3),
        report: true,
        asks_satisfaction: true,
        module: modules::SOCIAL,
        reads: Reads::Numbers,
        hint: "Look at the last three months together: read the monthly reports \
               (jeeta_results_reviews) and the numbers given, and say what the quarter changed.",
        sections: &[
            SUMMARY,
            GOALS,
            rows(
                "trends",
                "How the period went",
                "What rose and what fell over the three months, with its numbers (evidence).",
                (1, 6),
                &["evidence"],
                &[],
            ),
            LEARNED,
            DECISIONS,
            text(
                "plan",
                "What comes next",
                "What the next three months are about.",
                6,
            ),
        ],
    },
    Kind {
        key: "year",
        name: "Yearly review",
        every: Every::Months(12),
        report: true,
        asks_satisfaction: true,
        module: modules::SOCIAL,
        reads: Reads::Numbers,
        hint: "Look back on the year from its quarterly reviews (jeeta_results_reviews) and the \
               numbers given, and set the year ahead.",
        sections: &[
            SUMMARY,
            GOALS,
            rows(
                "highlights",
                "Highlights of the year",
                "The posts, campaigns or changes that mattered most, with their numbers \
                 (evidence).",
                (1, 8),
                &["evidence"],
                &[],
            ),
            LEARNED,
            DECISIONS,
            text(
                "plan",
                "What comes next",
                "The year ahead in a few sentences.",
                8,
            ),
        ],
    },
    Kind {
        key: ADS_WEEK,
        name: "Weekly ad summary",
        every: Every::Days { days: 7, look: 7 },
        report: true,
        asks_satisfaction: false,
        module: modules::ADS,
        reads: Reads::Ads,
        hint: "Write the week's advertising summary for the owner, in the language they write in, \
               from the numbers given. Before you write, cut each campaign that spent by age, by \
               hour and by placement (jeeta_ads_breakdown), and see what its customers bought \
               (jeeta_results_compare). signs of a campaign name what is wrong with it: act on \
               them (jeeta_ads_campaign_move, or a new ad from the library), and say what you did. \
               Costs are what the platform reports; paid_minor adds the tax the business pays. \
               usual_click_rate_bp is the United States' middle, a comparison and not a goal.",
        sections: &[
            text(
                "summary",
                "Summary",
                "At most four sentences: what was spent, what it brought, what a customer cost \
                 against last week, what you change. Say plainly when it went badly.",
                4,
            ),
            rows(
                "campaigns",
                "Ads",
                "One row for each of facts.campaigns: campaign its id, text what happened, next \
                 what is done about it.",
                (0, 40),
                &["campaign", "next"],
                &[],
            ),
            rows(
                "learned",
                "Learned",
                "What the breakdowns told: which ages, hours and places brought results for the \
                 least (evidence: the numbers). Nothing from a row with few results.",
                (0, 4),
                &["evidence"],
                &[],
            ),
            rows(
                "decisions",
                "Decisions",
                "At most three changes for next week, each with why (because). Moving budget \
                 between campaigns two or three times a month is enough; more restarts their \
                 learning.",
                (0, 3),
                &["because"],
                &[],
            ),
        ],
    },
    Kind {
        key: "ads_audit",
        name: "Ad account audit",
        every: Every::Days { days: 90, look: 90 },
        report: false,
        asks_satisfaction: false,
        module: modules::ADS,
        reads: Reads::Ads,
        hint: "Audit the ad account as a new agency would. Ask the website's signals first \
               (jeeta_ads_signals_check), the account's audiences (jeeta_ads_audiences_list), \
               where its ads may be shown (jeeta_ads_placement_controls_get) and the bills \
               (jeeta_ads_book_get), then go through the campaigns given.",
        sections: &[
            rows(
                "headings",
                "Headings",
                "Ten rows, one per heading: heading (signals, match_quality, structure, \
                 test_share, audiences, exclusions, placements, creatives, landing_page, bills), \
                 state (good, weak or missing) and text what you saw.",
                (10, 10),
                &["heading", "state"],
                &[],
            ),
            rows(
                "todo",
                "To do",
                "What to put right, the most important first, and who can (who: agent or \
                 person).",
                (0, 10),
                &["who"],
                &[],
            ),
        ],
    },
    Kind {
        key: "audit",
        name: "Account audit",
        every: Every::Days { days: 90, look: 90 },
        report: false,
        asks_satisfaction: false,
        module: modules::SOCIAL,
        reads: Reads::Numbers,
        hint: "Audit the social accounts as a new agency would. Look at each profile as a \
               visitor sees it, go through the last 90 days (facts.posts, and \
               jeeta_social_own_posts for posts made outside Jeeta), open the five best and the \
               five weakest (jeeta_social_own_post), and look for accounts that pretend to be \
               this one. Only a person removes followers or reports an account: put that in \
               todo.",
        sections: &[
            rows(
                "headings",
                "Headings",
                "Eleven rows, one per heading: heading (profile, link, look, posts, formats, \
                 rhythm, audience, conversation, fake_followers, impostors, order_path), state \
                 (good, weak or missing) and text what you saw.",
                (11, 11),
                &["heading", "state"],
                &[],
            ),
            rows(
                "best",
                "Best posts",
                "Up to five of facts.best: source and because.",
                (0, 5),
                &["source", "because"],
                &[],
            ),
            rows(
                "worst",
                "Weakest posts",
                "Up to five of facts.worst: source and because.",
                (0, 5),
                &["source", "because"],
                &[],
            ),
            rows(
                "todo",
                "To do",
                "What to put right, the most important first, and who can (who: agent or \
                 person).",
                (0, 10),
                &["who"],
                &[],
            ),
        ],
    },
    Kind {
        key: "search_week",
        name: "Weekly look around",
        every: Every::Days { days: 7, look: 7 },
        report: false,
        asks_satisfaction: false,
        module: modules::IDEAS,
        reads: Reads::Board,
        hint: "Look around for the business as an agency does every week, with whatever you can \
               read the web and the platforms with. Trends: what people in its field are making \
               now; write each worth a decision on the board (jeeta_ideas_board_put, kind trend) \
               with do or skip and why, and turn a do into an idea at once. Questions: read the \
               week's conversations and comments and make an idea of what several people asked. \
               Mentions: search for posts that name or tag the business and write each down where \
               it can be answered (jeeta_inbox_community_open, record outside).",
        sections: &[
            rows(
                "trends",
                "Trends",
                "Each trend of the week that is on the board (record_id): text what was decided.",
                (0, 6),
                &["record_id"],
                &[],
            ),
            rows(
                "asked",
                "Topics from customer questions",
                "What customers asked about this week, never a name or their words: text the \
                 question, idea_id the idea it became (jeeta_ideas_propose).",
                (0, 6),
                &["idea_id"],
                &["times"],
            ),
            rows(
                "mentions",
                "Who mentions you",
                "Posts by others that name, tag or show the business: text who and what, where \
                 its address.",
                (0, 20),
                &["where"],
                &[],
            ),
            text(
                "looked",
                "Where we looked",
                "Where you looked and with which words; what you could not see, said as such.",
                5,
            ),
        ],
    },
    Kind {
        key: RIVALS,
        name: "Competitor report",
        every: Every::Days { days: 30, look: 30 },
        report: false,
        asks_satisfaction: false,
        module: modules::IDEAS,
        reads: Reads::Board,
        hint: "Visit each competitor of facts.rival: its accounts for the last 30 days, and its \
               ads in the public libraries (facebook.com/ads/library, and TikTok's), which list \
               them without an account. Compare with this business's own numbers \
               (jeeta_social_audience, jeeta_results_compare). Copy nothing: say what it tells \
               this business to do.",
        sections: &[
            rows(
                "rivals",
                "Competitors",
                "One row for each competitor of facts.rival (record_id): text what changed this \
                 month, rhythm (posts a week and in which formats), best (its post people \
                 answered most, with its address and why), ads (how many run and what they \
                 promise, or 'no ads', or 'could not be seen').",
                (0, 12),
                &["record_id", "rhythm", "best", "ads"],
                &["followers"],
            ),
            rows(
                "decisions",
                "What it tells us",
                "What this business does because of it, each with because and the idea it became \
                 (idea_id) when it is one.",
                (0, 5),
                &["because"],
                &["idea_id"],
            ),
        ],
    },
    Kind {
        key: "market",
        name: "Monthly market note",
        every: Every::Days { days: 30, look: 30 },
        report: false,
        asks_satisfaction: false,
        module: modules::IDEAS,
        reads: Reads::Board,
        hint: "What changed around the business this month. Platform rules: read the platforms' \
               own announcements and help pages for the accounts in use. The business's name: \
               search for it and its usual misspellings on the web, on review sites and forums. \
               Examples: write about ten posts of any field that work, with why, on the board \
               (jeeta_ideas_board_put, kind example).",
        sections: &[
            rows(
                "rules",
                "Platform rules",
                "What changed on the platforms in use, where (the announcement), and does, what \
                 this business does about it.",
                (0, 8),
                &["where", "does"],
                &[],
            ),
            rows(
                "brand",
                "Where your name appears",
                "Where the business's name was found: text what was said, where, tone (good, bad \
                 or neutral). One that needs an answer goes to jeeta_inbox_community_open.",
                (0, 20),
                &["where", "tone"],
                &[],
            ),
            rows(
                "examples",
                "Examples",
                "The examples added this month (record_id), text what this business could take \
                 from it.",
                (0, 12),
                &["record_id"],
                &[],
            ),
            text(
                "looked",
                "Where we looked",
                "Where you looked; what you could not see, said as such.",
                5,
            ),
        ],
    },
    Kind {
        key: "words",
        name: "Searched words and hashtags",
        every: Every::Days { days: 90, look: 90 },
        report: false,
        asks_satisfaction: false,
        module: modules::IDEAS,
        reads: Reads::Board,
        hint: "Which words people type when they look for what the business sells: search \
               suggestions of the platforms and of Google, the words of customers in \
               conversations, never a guess. Keep ten to twenty on the board \
               (jeeta_ideas_board_put, kind search_word) and close the ones nobody looks for \
               (jeeta_ideas_board_decide). Then one set of three to five hashtags per subject the \
               business posts about (kind tag_set), each looked at: in use, about this subject, \
               not blocked.",
        sections: &[
            rows(
                "words",
                "Searched words",
                "The words kept (record_id): text how it was found, new or kept.",
                (5, 20),
                &["record_id"],
                &[],
            ),
            rows(
                "tags",
                "Hashtag sets",
                "The sets kept (record_id): text what changed in it.",
                (1, 15),
                &["record_id"],
                &[],
            ),
        ],
    },
    Kind {
        key: "profile",
        name: "Profile check",
        every: Every::Days { days: 30, look: 30 },
        report: false,
        asks_satisfaction: false,
        module: modules::IDEAS,
        reads: Reads::Board,
        hint: "Look at each social account's profile as a visitor on a phone does and keep it on \
               the board (jeeta_ideas_board_put, kind profile, one record per account): for each \
               part how it reads now and how it should (want). A name holds a word people search \
               for; the bio one promise and one call; at most five links, each opened; the same \
               photo, name and phone on every account and on the site; a way to write and the \
               right category; three pinned posts (who, what, how to buy); highlights for the \
               questions that come again. Parts a person marked done: look whether they are. \
               Only a person changes a profile; they see what to paste.",
        sections: &[
            rows(
                "accounts",
                "Accounts",
                "One row per account looked at (record_id): text what is right and what is not, \
                 state (good or change).",
                (1, 12),
                &["record_id", "state"],
                &[],
            ),
            rows(
                "differences",
                "Differences between accounts",
                "What does not say the same on two accounts or on the site: text what, where.",
                (0, 10),
                &["where"],
                &[],
            ),
        ],
    },
    Kind {
        key: "order_path",
        name: "The way to an order",
        every: Every::Days { days: 30, look: 30 },
        report: false,
        asks_satisfaction: false,
        module: modules::SOCIAL,
        reads: Reads::Nothing,
        hint: "Walk the way a customer goes from a post to an order, as on a phone: the profile, \
               its link, the page it opens, the price, the way to write or to buy. Stop before \
               sending a message or paying. Say where it breaks or takes too long.",
        sections: &[
            rows(
                "steps",
                "Steps",
                "Each step in order: text what you did and saw, state (good, slow or broken).",
                (2, 12),
                &["state"],
                &["where"],
            ),
            rows(
                "todo",
                "To do",
                "What to put right, and who can (who: agent or person).",
                (0, 6),
                &["who"],
                &[],
            ),
        ],
    },
    Kind {
        key: "strategy",
        name: "Strategy review",
        every: Every::Days { days: 90, look: 90 },
        report: false,
        asks_satisfaction: false,
        module: modules::STRATEGY,
        reads: Reads::Numbers,
        hint: "Read the knowledge base (jeeta_strategy_knowledge_get) against the numbers given \
               and say what still holds. What should change goes to the owner as a proposal \
               (jeeta_strategy_proposal_create); spend nothing and change no budget.",
        sections: &[
            SUMMARY,
            rows(
                "keep",
                "Stays",
                "What works and stays.",
                (1, 5),
                &["because"],
                &[],
            ),
            rows(
                "change",
                "Changes",
                "What should change, and because.",
                (0, 5),
                &["because"],
                &[],
            ),
            rows(
                "channels",
                "What each channel is for",
                "One row per channel in use (text its name): purpose, rhythm (posts a week) and \
                 measure (the number it is judged by).",
                (1, 10),
                &["purpose", "rhythm", "measure"],
                &[],
            ),
            rows(
                "budget",
                "Budget share",
                "How the money should be shared between advertising, production and tools (text \
                 the item, share in percent), a proposal for the owner.",
                (0, 6),
                &["share", "because"],
                &[],
            ),
        ],
    },
    Kind {
        key: "swot",
        name: "Strengths and weaknesses",
        every: Every::Days {
            days: 182,
            look: 182,
        },
        report: false,
        asks_satisfaction: false,
        module: modules::STRATEGY,
        reads: Reads::Numbers,
        hint: "What the business is strong and weak at, and what the market opens or threatens, \
               from the knowledge base, the conversations and competitors' accounts. Then offer \
               it as a knowledge card (jeeta_strategy_proposal_create), so the owner can add to \
               it.",
        sections: &[
            rows(
                "strengths",
                "Strengths",
                "Each with its evidence.",
                (1, 6),
                &["evidence"],
                &[],
            ),
            rows(
                "weaknesses",
                "Weaknesses",
                "Each with its evidence.",
                (1, 6),
                &["evidence"],
                &[],
            ),
            rows(
                "opportunities",
                "Opportunities",
                "Each with its evidence.",
                (1, 6),
                &["evidence"],
                &[],
            ),
            rows(
                "threats",
                "Threats",
                "Each with its evidence.",
                (1, 6),
                &["evidence"],
                &[],
            ),
        ],
    },
    Kind {
        key: "questions",
        name: "Frequent questions and objections",
        every: Every::Days { days: 30, look: 30 },
        report: false,
        asks_satisfaction: false,
        module: "inbox",
        reads: Reads::Nothing,
        hint: "Read the period's conversations and comments and collect what people ask and what \
               holds them back, never a name, a number or a message as written. Answers come from \
               the knowledge base; one it has no answer for is proposed as a card \
               (jeeta_strategy_proposal_create).",
        sections: &[rows(
            "questions",
            "Questions and objections",
            "The ten most frequent (fewer when there are fewer): text the question or objection, \
             kind (question or objection), answer (or 'no answer'), times about how often.",
            (0, 10),
            &["kind", "answer"],
            &["times"],
        )],
    },
    Kind {
        key: "knowledge",
        name: "Knowledge check",
        every: Every::Days { days: 30, look: 30 },
        report: false,
        asks_satisfaction: false,
        module: modules::STRATEGY,
        reads: Reads::Cards,
        hint: "Go through every card (jeeta_strategy_knowledge_get): what is no longer true, \
               what contradicts another card, the site or the prices in use, what is missing. \
               Offer each correction (jeeta_strategy_proposal_create); the owner decides.",
        sections: &[rows(
            "findings",
            "Findings",
            "One row per finding: text what is wrong, card (its title), kind (stale, \
             contradiction or missing), fix. None when all is well.",
            (0, 20),
            &["card", "kind", "fix"],
            &[],
        )],
    },
    Kind {
        key: "quality",
        name: "Work quality check",
        every: Every::Days { days: 30, look: 30 },
        report: false,
        asks_satisfaction: false,
        module: modules::RESULTS,
        reads: Reads::Sample,
        hint: "Look again at the finished work named in facts.sample, as someone who did not \
               make it: open each one and judge it against the knowledge base and the brand's \
               rules.",
        sections: &[
            rows(
                "checked",
                "Work looked at",
                "One row per piece looked at: work (its id in facts.sample), state (good or \
                 poor), text what you saw.",
                (0, 20),
                &["work", "state"],
                &[],
            ),
            rows(
                "decisions",
                "Decisions",
                "What the work should do differently from now on, and because.",
                (0, 3),
                &["because"],
                &[],
            ),
        ],
    },
];

/// The longest a word of a review may be, in characters.
const MAX_TEXT: usize = 1_500;
const MAX_FIELD: usize = 600;
/// The most reviews one list answers.
const MAX_REVIEWS: u32 = 60;
/// How many days an ended period's report may still be written: after that the next one is.
const LATE_DAYS: i64 = 45;

/// The kind `key` names.
pub fn kind(key: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.key == key)
}

/// A review that is due, with the days it looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Due {
    pub kind: &'static Kind,
    pub from: Date,
    pub to: Date,
}

/// The days the review of `kind` looks at now, when it is due: `last` is the last day looked at
/// before.
fn due_of(
    kind: &'static Kind,
    last: Option<Date>,
    started: Option<Date>,
    today: Date,
) -> Option<Due> {
    let (from, to) = match kind.every {
        Every::Months(n) => {
            // The last whole run of n months of the year that is over.
            let month = i32::from(u8::from(today.month())) - 1;
            let this = facts::months_back(today.replace_day(1).ok()?, month % n);
            let from = facts::months_back(this, n);
            let to = this - Duration::days(1);
            if today - to > Duration::days(LATE_DAYS) {
                return None;
            }
            (from, to)
        }
        Every::Once { after } => {
            let from = started?;
            let to = from + Duration::days(after - 1);
            if last.is_some() || to >= today || today - to > Duration::days(LATE_DAYS) {
                return None;
            }
            (from, to)
        }
        Every::Days { days, look } => {
            let to = today - Duration::days(1);
            if last.is_some_and(|l| to - l < Duration::days(days)) {
                return None;
            }
            (to - Duration::days(look - 1), to)
        }
    };
    (last.is_none_or(|l| l < to)).then_some(Due { kind, from, to })
}

/// How far back other modules' numbers are looked for: a year and what a late report may wait.
const OTHERS_BACK: i64 = 400;

/// The reviews due today, in the order of [`KINDS`].
pub(crate) async fn due(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
) -> Result<Vec<Due>, AppError> {
    let registry = r.workspace().module_registry().await?;
    if !modules::installed_in(registry.as_ref(), modules::RESULTS)? {
        return Ok(Vec::new());
    }
    let tz = post_rules::zone_or_default(&r.studio_posts().posting_settings().await?.tz);
    let today = post_rules::local_day(tz, now);
    let last = r.results().reviewed_until().await?;
    let started = crate::usecases::setup::first_month(r, tz, now).await?;
    let mut out = Vec::new();
    let mut looked = None;
    // What other modules measured is something to report too, with no account of Jeeta's own.
    let others_first = others::first_at(r, now - Duration::days(OTHERS_BACK), now)
        .await?
        .map(|at| post_rules::local_day(tz, at));
    for k in KINDS {
        let on_others = others_first.is_some() && k.report && k.reads == Reads::Numbers;
        if !on_others && !modules::installed_in(registry.as_ref(), k.module)? {
            continue;
        }
        let until = last.iter().find(|(key, _)| key == k.key).map(|(_, d)| *d);
        let Some(d) = due_of(k, until, started, today) else {
            continue;
        };
        // Advertising is looked over only where money was spent on it.
        if k.reads == Reads::Ads {
            if crate::usecases::ads::report::spent_between(r, d.from, d.to).await? {
                out.push(d);
            }
            continue;
        }
        // A period nothing was seen in has nothing to report: neither a post, nor an account
        // that was read, nor another module's numbers.
        let first = match looked {
            Some(first) => first,
            None => {
                let own = first_day(r, tz).await?;
                let first = [own, others_first].into_iter().flatten().min();
                looked = Some(first);
                first
            }
        };
        // Several months of which only the end is known are no quarter and no year.
        let known_by = match k.every {
            Every::Months(n) if n > 1 => d.to - (d.to - d.from) / 3,
            _ => d.to,
        };
        if [modules::SOCIAL, modules::IDEAS].contains(&k.module)
            && first.is_none_or(|f| f > known_by)
        {
            continue;
        }
        // No competitor on the board: finding one is the board's own work.
        if k.key == RIVALS
            && r.board()
                .list(Some(BoardKind::Rival), false)
                .await?
                .is_empty()
        {
            continue;
        }
        out.push(d);
    }
    Ok(out)
}

/// When a review was last written, of the latest ones.
pub(crate) async fn last_written(
    r: &mut dyn TenantRepos,
) -> Result<Option<OffsetDateTime>, AppError> {
    Ok(r.results()
        .reviews(MAX_REVIEWS)
        .await?
        .iter()
        .map(|w| w.written_at)
        .max())
}

/// The first day the workspace has a post or an account's numbers of.
async fn first_day(r: &mut dyn TenantRepos, tz: chrono_tz::Tz) -> Result<Option<Date>, AppError> {
    let post = r
        .studio()
        .list_publications()
        .await?
        .iter()
        .map(|p| p.published_at)
        .min()
        .map(|at| post_rules::local_day(tz, at));
    let mut first = post;
    for c in r.studio_posts().latest_account_days().await? {
        let from = c.day - Duration::days(crate::usecases::social::accounts::ACCOUNT_DAYS_KEPT);
        let day = r
            .studio_posts()
            .account_days(c.capability_id, from, c.day)
            .await?
            .first()
            .map(|d| d.day);
        first = match (first, day) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
    }
    Ok(first)
}

/// A due review as the work list and the page show it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DueOut {
    pub review: &'static str,
    #[serde(with = "jt_studio::time_compat::date")]
    pub from: Date,
    #[serde(with = "jt_studio::time_compat::date")]
    pub to: Date,
    /// The day it became due.
    #[serde(with = "jt_studio::time_compat::date")]
    pub since: Date,
}

impl From<Due> for DueOut {
    fn from(d: Due) -> Self {
        Self {
            review: d.kind.key,
            from: d.from,
            to: d.to,
            since: d.to + Duration::days(1),
        }
    }
}

/// A review in the list.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReviewLine {
    pub id: Uuid,
    pub review: String,
    #[serde(with = "jt_studio::time_compat::date")]
    pub from: Date,
    #[serde(with = "jt_studio::time_compat::date")]
    pub to: Date,
    pub report: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub written_at: OffsetDateTime,
    pub written_by: Actor,
    #[serde(with = "time::serde::rfc3339::option")]
    pub mailed_at: Option<OffsetDateTime>,
    pub answered: bool,
    pub shared: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReviewsOut {
    pub due: Vec<DueOut>,
    /// What the people who run the workspace should know now (`usecases::results::watch`).
    pub notices: Vec<super::watch::NoticeOut>,
    pub reviews: Vec<ReviewLine>,
}

/// A whole review.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReviewOut {
    #[serde(flatten)]
    pub line: ReviewLine,
    pub facts: Value,
    pub words: Value,
    /// Its sections in order, for whoever shows it.
    pub sections: Vec<&'static str>,
    pub asks_satisfaction: bool,
    pub answer: Option<ReviewAnswer>,
}

fn line(row: &ReviewRow) -> ReviewLine {
    ReviewLine {
        id: row.id,
        review: row.kind.clone(),
        from: row.from,
        to: row.to,
        report: kind(&row.kind).is_some_and(|k| k.report),
        written_at: row.written_at,
        written_by: row.written_by.clone(),
        mailed_at: row.mailed_at,
        answered: row.answer.is_some(),
        shared: row.link.is_some(),
    }
}

pub(crate) fn whole(row: ReviewRow) -> ReviewOut {
    let k = kind(&row.kind);
    ReviewOut {
        line: line(&row),
        facts: row.facts,
        words: row.words,
        sections: k.map_or_else(Vec::new, |k| k.sections.iter().map(|s| s.key).collect()),
        asks_satisfaction: k.is_some_and(|k| k.asks_satisfaction),
        answer: row.answer,
    }
}

/// The reviews written, the latest period first, and those due now. Needs `flow.work`.
pub async fn reviews(deps: &Deps, ctx: &Ctx) -> Result<ReviewsOut, AppError> {
    ctx.require(Permission::FlowWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    Ok(ReviewsOut {
        due: due(r.as_mut(), ctx.now)
            .await?
            .into_iter()
            .map(DueOut::from)
            .collect(),
        notices: super::watch::standing(r.as_mut(), ctx.now).await?,
        reviews: r
            .results()
            .reviews(MAX_REVIEWS)
            .await?
            .iter()
            .map(line)
            .collect(),
    })
}

/// One review whole. Needs `flow.work`.
pub async fn review_get(deps: &Deps, ctx: &Ctx, id: Uuid) -> Result<ReviewOut, AppError> {
    ctx.require(Permission::FlowWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.results()
        .review(id)
        .await?
        .map(whole)
        .ok_or_else(|| AppError::not_found("review"))
}

/// Which review: its kind.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewOpenInput {
    pub review: String,
}

/// A due review's numbers and its form.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReviewForm {
    #[serde(flatten)]
    pub due: DueOut,
    pub hint: &'static str,
    pub facts: Value,
    pub sections: Vec<SectionForm>,
    /// The last one of its kind, to go on from.
    pub last: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SectionForm {
    pub key: &'static str,
    pub ask: &'static str,
    /// `text` or `rows`.
    pub shape: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_sentences: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<usize>,
    /// What each row has beside `text`.
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub fields: &'static [&'static str],
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub optional: &'static [&'static str],
}

impl From<&Section> for SectionForm {
    fn from(s: &Section) -> Self {
        let form = SectionForm {
            key: s.key,
            ask: s.ask,
            shape: "text",
            max_sentences: None,
            min: None,
            max: None,
            fields: &[],
            optional: &[],
        };
        match s.shape {
            Shape::Text { max_sentences } => SectionForm {
                max_sentences: Some(max_sentences),
                ..form
            },
            Shape::Rows {
                min,
                max,
                fields,
                optional,
            } => SectionForm {
                shape: "rows",
                min: Some(min),
                max: Some(max),
                fields,
                optional,
                ..form
            },
        }
    }
}

async fn due_named(
    r: &mut dyn TenantRepos,
    now: OffsetDateTime,
    key: &str,
) -> Result<Due, AppError> {
    let named =
        kind(key).ok_or_else(|| invalid("review", "not a review; see jeeta_results_reviews"))?;
    due(r, now)
        .await?
        .into_iter()
        .find(|d| d.kind.key == named.key)
        .ok_or_else(|| refused("not_due", "this review is not due now", json!({})))
}

/// The numbers `d` stands on, read now.
async fn facts_of(
    r: &mut dyn TenantRepos,
    d: &Due,
    now: OffsetDateTime,
) -> Result<Value, AppError> {
    let tz = post_rules::zone_or_default(&r.studio_posts().posting_settings().await?.tz);
    match d.kind.reads {
        Reads::Numbers => serde_json::to_value(facts::read(r, tz, d.from, d.to).await?)
            .map_err(|_| AppError::internal("a review's numbers cannot be written")),
        Reads::Ads => {
            serde_json::to_value(crate::usecases::ads::report::facts(r, d.from, d.to, now).await?)
                .map_err(|_| AppError::internal("a review's numbers cannot be written"))
        }
        Reads::Cards => facts::cards(r, now).await,
        Reads::Sample => {
            facts::sample(
                r,
                post_rules::day_start(tz, d.from),
                post_rules::day_start(tz, d.to + Duration::days(1)),
            )
            .await
        }
        Reads::Board => crate::usecases::board::facts(r, now).await,
        Reads::Nothing => Ok(json!({})),
    }
}

/// A due review's numbers and form, for whoever writes it; nothing is kept. Needs `flow.work`.
/// `CONFLICT` `not_due` when it is not due.
pub async fn review_open(
    deps: &Deps,
    ctx: &Ctx,
    input: ReviewOpenInput,
) -> Result<ReviewForm, AppError> {
    ctx.require(Permission::FlowWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let d = due_named(r.as_mut(), ctx.now, &input.review).await?;
    let last = r
        .results()
        .reviews(MAX_REVIEWS)
        .await?
        .into_iter()
        .find(|x| x.kind == d.kind.key)
        .map(
            |x| json!({ "id": x.id, "to": x.to.to_string(), "words": x.words, "answer": x.answer }),
        );
    Ok(ReviewForm {
        hint: d.kind.hint,
        facts: facts_of(r.as_mut(), &d, ctx.now).await?,
        sections: d.kind.sections.iter().map(SectionForm::from).collect(),
        last,
        due: d.into(),
    })
}

/// `results.review_write`'s input: the kind, and its words by section.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewWriteInput {
    pub review: String,
    pub words: Map<String, Value>,
}

fn sentences(text: &str) -> usize {
    let mut n = 0;
    let mut open = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if matches!(c, '.' | '!' | '?' | '…') {
            // 1.250 and 3.5 are numbers, not two sentences.
            if chars.peek().is_none_or(|n| n.is_whitespace()) && open {
                n += 1;
                open = false;
            }
        } else if !c.is_whitespace() {
            open = true;
        }
    }
    n + usize::from(open)
}

fn plain(field: &str, v: &Value, max: usize) -> Result<String, AppError> {
    let text = v
        .as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| invalid(field, "words are needed here"))?;
    if text.chars().count() > max {
        return Err(invalid(field, &format!("at most {max} characters")));
    }
    Ok(text.to_owned())
}

/// The words of a review of `kind`, checked against its form: every section there, nothing else.
fn checked(kind: &Kind, words: &Map<String, Value>) -> Result<Map<String, Value>, AppError> {
    if let Some(other) = words
        .keys()
        .find(|k| !kind.sections.iter().any(|s| s.key == k.as_str()))
    {
        return Err(invalid(
            &format!("words.{other}"),
            "not a section of this review",
        ));
    }
    let mut out = Map::new();
    for s in kind.sections {
        let field = format!("words.{}", s.key);
        let given = words.get(s.key);
        let value = match s.shape {
            Shape::Text { max_sentences } => {
                let text = plain(&field, given.unwrap_or(&Value::Null), MAX_TEXT)?;
                if sentences(&text) > max_sentences {
                    return Err(invalid(
                        &field,
                        &format!("at most {max_sentences} sentences"),
                    ));
                }
                Value::String(text)
            }
            Shape::Rows {
                min,
                max,
                fields,
                optional,
            } => {
                let none = Vec::new();
                let rows = match given {
                    None | Some(Value::Null) => &none,
                    Some(Value::Array(rows)) => rows,
                    Some(_) => return Err(invalid(&field, "a list of rows")),
                };
                if rows.len() < min || rows.len() > max {
                    return Err(invalid(&field, &format!("{min} to {max} rows")));
                }
                let mut kept = Vec::new();
                for (i, row) in rows.iter().enumerate() {
                    let at = |k: &str| format!("{field}[{i}].{k}");
                    let row = row
                        .as_object()
                        .ok_or_else(|| invalid(&format!("{field}[{i}]"), "a row"))?;
                    if let Some(k) = row.keys().find(|k| {
                        *k != "text"
                            && !fields.contains(&k.as_str())
                            && !optional.contains(&k.as_str())
                    }) {
                        return Err(invalid(&at(k), "not a field of this row"));
                    }
                    let mut clean = Map::new();
                    for k in ["text"].iter().chain(fields) {
                        let v = row.get(*k).unwrap_or(&Value::Null);
                        clean.insert((*k).to_owned(), plain(&at(k), v, MAX_FIELD)?.into());
                    }
                    for k in optional {
                        if let Some(v) = row.get(*k).filter(|v| !v.is_null()) {
                            clean.insert((*k).to_owned(), plain(&at(k), v, MAX_FIELD)?.into());
                        }
                    }
                    kept.push(Value::Object(clean));
                }
                Value::Array(kept)
            }
        };
        out.insert(s.key.to_owned(), value);
    }
    Ok(out)
}

fn cells<'a>(words: &'a Map<String, Value>, section: &str, field: &'a str) -> Vec<&'a str> {
    words
        .get(section)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|r| r.get(field).and_then(Value::as_str))
        .collect()
}

/// What the words must agree with in the numbers: a post named is one of the period's, every goal
/// has its row, a period with posts taught at least two things, twenty pieces were looked at by
/// someone who did not make them.
async fn agreed(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    kind: &Kind,
    facts: &Value,
    words: &Map<String, Value>,
) -> Result<(), AppError> {
    for s in kind.sections {
        for idea in cells(words, s.key, "idea_id") {
            let known = match Uuid::parse_str(idea) {
                Ok(id) => r.ideas().get_idea(jt_studio::IdeaId(id)).await?.is_some(),
                Err(_) => false,
            };
            if !known {
                return Err(refused(
                    "unknown_idea",
                    "no such idea",
                    json!({ "idea_id": idea }),
                ));
            }
        }
    }
    if kind.reads == Reads::Board {
        on_the_board(r, kind, words).await?;
    }
    if kind.reads == Reads::Numbers {
        let read: Facts = serde_json::from_value(facts.clone())
            .map_err(|_| AppError::internal("a review's numbers cannot be read"))?;
        for (section, posts) in [("best", &read.best), ("worst", &read.worst)] {
            for source in cells(words, section, "source") {
                if !posts.iter().any(|p| p.source == source) {
                    return Err(refused(
                        "unknown_source",
                        "the post is not among the period's best or weakest",
                        json!({ "section": section, "source": source }),
                    ));
                }
            }
        }
        let has = |key: &str| kind.sections.iter().any(|s| s.key == key);
        if has("goals") && cells(words, "goals", "text").len() != read.goals.len() {
            return Err(refused(
                "goals_missing",
                "each goal needs its row, in its order",
                json!({ "goals": read.goals }),
            ));
        }
        if has("learned") && read.now.posts >= 2 && cells(words, "learned", "text").len() < 2 {
            return Err(refused(
                "learnings_missing",
                "a period with posts teaches at least two things",
                json!({ "posts": read.now.posts }),
            ));
        }
    }
    if kind.key == ADS_WEEK {
        let ids: BTreeSet<&str> = facts["campaigns"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c["id"].as_str())
            .collect();
        let given: BTreeSet<&str> = cells(words, "campaigns", "campaign").into_iter().collect();
        if ids != given {
            return Err(refused(
                "campaigns_differ",
                "each campaign of facts.campaigns needs one row, and nothing else",
                json!({ "campaigns": ids }),
            ));
        }
    }
    const AUDIT: &[&str] = &[
        "profile",
        "link",
        "look",
        "posts",
        "formats",
        "rhythm",
        "audience",
        "conversation",
        "fake_followers",
        "impostors",
        "order_path",
    ];
    const ADS_AUDIT: &[&str] = &[
        "signals",
        "match_quality",
        "structure",
        "test_share",
        "audiences",
        "exclusions",
        "placements",
        "creatives",
        "landing_page",
        "bills",
    ];
    let headings = match kind.key {
        "audit" => AUDIT,
        "ads_audit" => ADS_AUDIT,
        _ => &[],
    };
    let given: BTreeSet<&str> = cells(words, "headings", "heading").into_iter().collect();
    if let Some(missing) = headings.iter().find(|h| !given.contains(*h)) {
        return Err(refused(
            "heading_missing",
            "every heading needs its row",
            json!({ "heading": missing }),
        ));
    }
    if kind.reads == Reads::Sample {
        let sample = facts["sample"].as_array().cloned().unwrap_or_default();
        let ids: BTreeSet<&str> = sample.iter().filter_map(|w| w["work"].as_str()).collect();
        let seen: BTreeSet<&str> = cells(words, "checked", "work").into_iter().collect();
        if ids != seen {
            return Err(refused(
                "sample_differs",
                "each piece of facts.sample needs one row, and nothing else",
                json!({ "missing": ids.difference(&seen).collect::<Vec<_>>() }),
            ));
        }
        // Where another agent works, one does not judge its own work.
        let me = ctx.agent_connection_id.map(|id| id.to_string());
        let maker = |w: &Value| w["made_by"]["connection_id"].as_str().map(str::to_owned);
        let mine = sample
            .iter()
            .filter(|w| maker(w) == me && me.is_some())
            .count();
        if mine * 2 > sample.len() && others_work(r, ctx).await? {
            return Err(refused(
                "own_work",
                "most of this work is yours: another agent looks at it",
                json!({ "yours": mine }),
            ));
        }
    }
    Ok(())
}

/// The records a review of the ideas names are on the board and open, and the review of the
/// competitors has a row for each of them.
async fn on_the_board(
    r: &mut dyn TenantRepos,
    kind: &Kind,
    words: &Map<String, Value>,
) -> Result<(), AppError> {
    let open = r.board().list(None, false).await?;
    for s in kind.sections {
        let named = cells(words, s.key, "record_id");
        if let Some(id) = named
            .iter()
            .find(|id| !open.iter().any(|b| b.id.to_string() == **id))
        {
            return Err(refused(
                "unknown_record",
                "no such record on the board: write it down first (jeeta_ideas_board_put)",
                json!({ "section": s.key, "record_id": id }),
            ));
        }
        if s.key == "rivals"
            && let Some(left) = open
                .iter()
                .find(|b| b.kind == BoardKind::Rival && !named.contains(&b.id.to_string().as_str()))
        {
            return Err(refused(
                "rival_missing",
                "each competitor on the board needs its row",
                json!({ "record_id": left.id, "title": left.title }),
            ));
        }
    }
    Ok(())
}

/// Whether an agent of another key was here in the last two days.
pub(crate) async fn others_work(r: &mut dyn TenantRepos, ctx: &Ctx) -> Result<bool, AppError> {
    let all = r.agent_connections().list().await?;
    let mine = all
        .iter()
        .find(|c| Some(c.id) == ctx.agent_connection_id)
        .map(|c| c.api_key_id);
    Ok(all
        .iter()
        .any(|c| Some(c.api_key_id) != mine && ctx.now - c.last_seen_at < Duration::days(2)))
}

/// Keeps a due review: its words checked against its form, its numbers read again now. Needs
/// `flow.work`. A report goes to the people who run the workspace within minutes.
pub async fn review_write(
    deps: &Deps,
    ctx: &Ctx,
    input: ReviewWriteInput,
) -> Result<ReviewOut, AppError> {
    ctx.require(Permission::FlowWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let d = due_named(r.as_mut(), ctx.now, &input.review).await?;
    let words = checked(d.kind, &input.words)?;
    let facts = facts_of(r.as_mut(), &d, ctx.now).await?;
    agreed(r.as_mut(), ctx, d.kind, &facts, &words).await?;
    let row = ReviewRow {
        id: deps.ids.uuid(),
        kind: d.kind.key.to_owned(),
        from: d.from,
        to: d.to,
        facts,
        words: Value::Object(words),
        written_by: ctx.actor.clone(),
        written_at: ctx.now,
        mailed_at: None,
        link: None,
        answer: None,
    };
    if !r.results().insert_review(&row).await? {
        return Err(refused(
            "not_due",
            "this review was written already",
            json!({}),
        ));
    }
    r.ledger()
        .append(ledger_entry(
            ctx,
            "results.review.written",
            "results_review",
            row.id,
            json!({ "review": row.kind, "from": d.from.to_string(), "to": d.to.to_string() }),
        )?)
        .await?;
    r.commit().await?;
    Ok(whole(row))
}

/// A person's answer to a review.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewAnswerInput {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub satisfaction: Option<u8>,
}

/// Keeps the answer of a person who runs the workspace (`team.manage`, in person). What they
/// wrote is also a note to the agents in the knowledge base, dated and naming the report, so it
/// reaches the plan the same day.
pub async fn review_answer(
    deps: &Deps,
    ctx: &Ctx,
    id: Uuid,
    input: ReviewAnswerInput,
) -> Result<ReviewOut, AppError> {
    use crate::usecases::knowledge::notes;
    ctx.require(Permission::TeamManage)?;
    let Actor::Human { user_id } = ctx.actor else {
        return Err(AppError::forbidden("a person answers a report"));
    };
    let text = input.text.trim().to_owned();
    if text.is_empty() && input.satisfaction.is_none() {
        return Err(invalid("text", "an answer is needed"));
    }
    if text.chars().count() > MAX_TEXT {
        return Err(invalid("text", &format!("at most {MAX_TEXT} characters")));
    }
    if input.satisfaction.is_some_and(|n| !(1..=5).contains(&n)) {
        return Err(invalid("satisfaction", "1 to 5"));
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut row = r
        .results()
        .review(id)
        .await?
        .ok_or_else(|| AppError::not_found("review"))?;
    let k = kind(&row.kind).ok_or_else(|| AppError::not_found("review"))?;
    let answer = ReviewAnswer {
        text: text.clone(),
        satisfaction: input.satisfaction,
        by: user_id,
        at: ctx.now,
    };
    row.answer = Some(answer);
    r.results().save_review(&row).await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "results.review.answered",
            "results_review",
            id,
            json!({ "review": row.kind, "satisfaction": input.satisfaction }),
        )?)
        .await?;
    let knowledge = modules::installed(r.as_mut(), modules::STRATEGY).await?;
    r.commit().await?;
    if knowledge {
        let mut note = format!(
            "{} ({}), answered on {}.",
            k.name,
            super::mail::span(row.from, row.to),
            super::day_text(ctx.now)
        );
        if let Some(n) = input.satisfaction {
            note.push_str(&format!("\nSatisfaction: {n}/5"));
        }
        if !text.is_empty() {
            note.push('\n');
            note.push_str(&text);
        }
        notes::note_add(
            deps,
            ctx,
            notes::NoteAddInput {
                request_key: format!("review:{id}:{}", ctx.now.unix_timestamp()),
                text: note,
                links: Vec::new(),
                file_ids: Vec::new(),
            },
        )
        .await?;
    }
    Ok(whole(row))
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    fn days(key: &str, last: Option<Date>, today: Date) -> Option<(Date, Date)> {
        due_of(kind(key).unwrap(), last, None, today).map(|d| (d.from, d.to))
    }

    #[test]
    fn a_calendar_report_is_about_the_whole_months_that_ended() {
        let november = (date!(2026 - 11 - 01), date!(2026 - 11 - 30));
        assert_eq!(days("month", None, date!(2026 - 12 - 26)), Some(november));
        assert_eq!(days("month", Some(november.1), date!(2026 - 12 - 26)), None);
        assert_eq!(
            days("month", Some(november.1), date!(2027 - 01 - 01)),
            Some((date!(2026 - 12 - 01), date!(2026 - 12 - 31)))
        );
        let last_quarter = Some((date!(2026 - 10 - 01), date!(2026 - 12 - 31)));
        assert_eq!(days("quarter", None, date!(2027 - 01 - 01)), last_quarter);
        assert_eq!(days("quarter", None, date!(2027 - 02 - 10)), last_quarter);
        // Too late for the quarter that ended in December, too early for the next.
        assert_eq!(days("quarter", None, date!(2027 - 03 - 20)), None);
        assert_eq!(
            days("year", None, date!(2027 - 01 - 03)),
            Some((date!(2026 - 01 - 01), date!(2026 - 12 - 31)))
        );
        assert_eq!(days("year", None, date!(2026 - 12 - 26)), None);
    }

    #[test]
    fn a_repeated_review_is_due_at_once_and_then_after_its_days() {
        let today = date!(2026 - 12 - 26);
        assert_eq!(
            days("audit", None, today),
            Some((date!(2026 - 09 - 27), date!(2026 - 12 - 25)))
        );
        let last = Some(date!(2026 - 12 - 25));
        assert_eq!(days("audit", last, date!(2027 - 03 - 25)), None);
        assert!(days("audit", last, date!(2027 - 03 - 26)).is_some());
    }

    #[test]
    fn a_reviews_words_have_its_form() {
        let k = kind("order_path").unwrap();
        let step = json!({ "text": "Profil açıldı.", "state": "good" });
        let good = json!({ "steps": [step, step] });
        let words = |v: &Value| checked(k, v.as_object().unwrap());
        let kept = words(&good).unwrap();
        assert_eq!(kept["todo"], json!([]));
        let field = |v: Value| words(&v).unwrap_err().details["field"].clone();
        assert_eq!(field(json!({ "steps": [step] })), "words.steps");
        assert_eq!(
            field(json!({ "steps": [step, { "text": "x" }] })),
            "words.steps[1].state"
        );
        assert_eq!(
            field(json!({ "steps": [step, { "text": "x", "state": "good", "mood": "y" }] })),
            "words.steps[1].mood"
        );
        assert_eq!(
            field(json!({ "steps": [step, step], "extra": "x" })),
            "words.extra"
        );
    }

    #[test]
    fn a_number_is_not_two_sentences() {
        assert_eq!(sentences("Erişim 1.250 oldu. Bu iyi!"), 2);
        assert_eq!(sentences("Tek cümle"), 1);
        assert_eq!(sentences("Bitti..."), 1);
        assert_eq!(sentences("  "), 0);
    }

    #[test]
    fn a_review_of_the_advertising_needs_the_permission_to_read_it() {
        for key in [ADS_WEEK, "ads_audit"] {
            assert_eq!(kind(key).unwrap().needs(), Some(Permission::AdsWork));
        }
        assert_eq!(kind("month").unwrap().needs(), None);
    }

    #[test]
    fn every_kind_has_its_own_key_and_sections() {
        for (i, k) in KINDS.iter().enumerate() {
            assert!(KINDS[..i].iter().all(|o| o.key != k.key), "{}", k.key);
            for (n, s) in k.sections.iter().enumerate() {
                assert!(k.sections[..n].iter().all(|o| o.key != s.key));
            }
        }
    }
}
