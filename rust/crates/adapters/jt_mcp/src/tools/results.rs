//! `jeeta_results_*`: the past-results module (`jt_app::usecases::results`). It puts the ads,
//! posts and channels side by side by what they really brought (spend, results, sales traced to
//! them, revenue), measured by the workspace's goal, and keeps the rule that a source is not
//! called better on a few results.

use jt_app::ctx::Ctx;
use jt_app::usecases::Deps;
use jt_app::usecases::results::{self, reviews::KINDS};
use jt_tenancy::Permission;
use schemars::{Schema, json_schema};
use serde_json::Value;

use super::{ToolDef, args, to_json};
use crate::registry::ToolFuture;

pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            use_case: "results.goal_get",
            description: "Read what the workspace measures its sources by: goal (revenue, sales, \
                          leads or conversations), min_sample (results a source needs before it \
                          may be called better than another), window_days (days compared), set \
                          (false while these are the defaults: sales, 20, 30). [risk: READ]",
            permissions: &[Permission::FlowWork],
            schema: empty_schema,
            run: goal_get,
        },
        ToolDef {
            use_case: "results.goal_set",
            description: "Set what the workspace measures its sources by; what you leave out \
                          stays: goal (revenue, sales, leads, conversations), min_sample (3 to \
                          1000), window_days (7 to 180). Answers what jeeta_results_goal_get \
                          does. [risk: WRITE]",
            permissions: &[Permission::FlowWork],
            schema: goal_set_schema,
            run: goal_set,
        },
        ToolDef {
            use_case: "results.pending",
            description: "What waits for the past-results module: waiting (result and sale \
                          records that came in and are not marked yet, by kind), \
                          last_insight_at (when it last wrote what it learned) and goal. \
                          [risk: READ]",
            permissions: &[Permission::FlowWork],
            schema: empty_schema,
            run: pending,
        },
        ToolDef {
            use_case: "results.compare",
            description: "Put every source side by side over the window (window_days, 7 to 180; \
                          the workspace's when left out): sources [{source (ad:<id>, post:<id>, \
                          channel:<name> or unknown), kind, label, measured_by, spent_minor, \
                          impressions, a post's reach, engagements, comments (its last \
                          measurement, never summed over windows), url and published_at, \
                          clicks, results (the platform's own count), sales \
                          (traced to it by first touch), revenue_minor, currency, sample, enough \
                          (sample reached min_sample), value (the goal's), \
                          value_per_100_spent, a post's post (format, engagement_rate, save_rate and \
                          share_rate of 100 reached, own_median and against_own: the middle of \
                          the account's 10 posts before it and the difference in percent, usual \
                          and against_usual: accounts of its size)}], most valuable first, then \
                          most seen; formats (each format's middle post by account); accounts \
                          (each week's followers, gained, reach, profile_visits, link_clicks); \
                          totals (with \
                          untraced_sales); leader (most of the goal per spend among paid sources \
                          that each have enough; none with no_leader small_sample or \
                          nothing_to_compare). Read from the result and sale records the \
                          module's connections bring. [risk: READ]",
            permissions: &[Permission::FlowWork],
            schema: compare_schema,
            run: compare,
        },
        ToolDef {
            use_case: "results.insight_write",
            description: "Write what was learned: statement (one sentence, 10 to 500 \
                          characters), sources (1 to 5, as jeeta_results_compare names them), \
                          window_days, request_key (your key: the same key answers the same \
                          insight). The numbers are measured again now and go with it as a \
                          learning record to Ideas and campaigns. Refused: unknown_source when the \
                          window holds no such source, small_sample when a named source has \
                          fewer results than min_sample; then wait for more, never round up. \
                          [risk: WRITE]",
            permissions: &[Permission::FlowWork],
            schema: insight_schema,
            run: insight_write,
        },
        ToolDef {
            use_case: "results.site",
            description: "What came to the business's own site in the last 30 days: sources \
                          (visits and filled carts by where they came from), last_at (when the \
                          site last said anything; null until the line is on it) and snippet \
                          (the one line to put into every page of the site, before </head>). \
                          Only counts; no visitor is told from another. [risk: READ]",
            permissions: &[Permission::FlowWork],
            schema: empty_schema,
            run: site,
        },
        ToolDef {
            use_case: "results.reviews",
            description: "The reviews of the business's work: due (those to write now: review, \
                          from, to, since), reviews (written ones, the latest first: id, review, \
                          from, to, written_at, answered) and notices (numbers that stopped, \
                          jumps, work that waits too long, an agent that stopped coming). A \
                          review is first_month (a new business's first thirty days), month, quarter, year (reports for the owner), audit, \
                          order_path, strategy, swot, questions, knowledge or quality (checks \
                          repeated on their days). [risk: READ]",
            permissions: &[Permission::FlowWork],
            schema: empty_schema,
            run: reviews,
        },
        ToolDef {
            use_case: "results.review_get",
            description: "Read one review whole (review_id from jeeta_results_reviews): facts \
                          (the numbers it stood on), words by section and the owner's answer \
                          (text, satisfaction 1 to 5). [risk: READ]",
            permissions: &[Permission::FlowWork],
            schema: review_get_schema,
            run: review_get,
        },
        ToolDef {
            use_case: "results.review_open",
            description: "Open a due review to write it (review, its name from \
                          jeeta_results_reviews or a review_due item): from and to (the days it \
                          is about), facts (their numbers, read by the system: now and before, \
                          accounts, best, worst, posts, formats, sources with advertising and \
                          posts together, goals, learned), hint (what to look at), sections \
                          (each with ask and its shape: text with max_sentences, or rows with \
                          min, max and fields beside text) and last (the one before). Keeps \
                          nothing. Refused: not_due. [risk: READ]",
            permissions: &[Permission::FlowWork],
            schema: review_open_schema,
            run: review_open,
        },
        ToolDef {
            use_case: "results.review_write",
            description: "Write a due review: review, and words, an object with one entry per \
                          section of jeeta_results_review_open: a text, or a list of rows, each \
                          {text, and the section's fields}. All values are words in the owner's \
                          language. The numbers are read again and kept with it; a report is \
                          mailed to the people who run the workspace within the hour, with a \
                          link that opens it. It cannot be changed after. Refused with the field \
                          to fix, or: not_due, goals_missing, learnings_missing, unknown_source, \
                          unknown_idea, heading_missing, sample_differs, own_work (another agent \
                          looks at this work). [risk: WRITE]",
            permissions: &[Permission::FlowWork],
            schema: review_write_schema,
            run: review_write,
        },
    ]
}

fn empty_schema() -> Schema {
    json_schema!({ "type": "object", "properties": {}, "additionalProperties": false })
}

fn goal_set_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "goal": { "type": "string", "enum": ["revenue", "sales", "leads", "conversations"] },
            "min_sample": { "type": "integer", "minimum": 3, "maximum": 1000 },
            "window_days": { "type": "integer", "minimum": 7, "maximum": 180 },
        },
        "additionalProperties": false,
    })
}

fn compare_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "window_days": { "type": "integer", "minimum": 7, "maximum": 180 },
        },
        "additionalProperties": false,
    })
}

fn insight_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "statement": { "type": "string", "minLength": 10, "maxLength": 500 },
            "sources": {
                "type": "array",
                "minItems": 1,
                "maxItems": 5,
                "items": { "type": "string", "minLength": 1, "maxLength": 300 },
            },
            "window_days": { "type": "integer", "minimum": 7, "maximum": 180 },
            "request_key": { "type": "string", "minLength": 1, "maxLength": 200 },
        },
        "required": ["statement", "sources", "request_key"],
        "additionalProperties": false,
    })
}

fn review_name() -> Value {
    let names: Vec<_> = KINDS.iter().map(|k| k.key).collect();
    serde_json::json!({ "type": "string", "enum": names })
}

fn review_get_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": { "review_id": { "type": "string", "format": "uuid" } },
        "required": ["review_id"],
        "additionalProperties": false,
    })
}

fn review_open_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": { "review": review_name() },
        "required": ["review"],
        "additionalProperties": false,
    })
}

fn review_write_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "review": review_name(),
            "words": {
                "type": "object",
                "additionalProperties": {
                    "anyOf": [
                        { "type": "string", "maxLength": 1500 },
                        {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "additionalProperties": { "type": "string", "maxLength": 600 },
                            },
                        },
                    ],
                },
            },
        },
        "required": ["review", "words"],
        "additionalProperties": false,
    })
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewId {
    review_id: uuid::Uuid,
}

fn goal_get<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let _: Empty = args(v)?;
        to_json(&results::goal_get(d, c).await?)
    })
}

fn goal_set<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&results::goal_set(d, c, args(v)?).await?) })
}

fn pending<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let _: Empty = args(v)?;
        to_json(&results::pending(d, c).await?)
    })
}

fn compare<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&results::compare(d, c, args(v)?).await?) })
}

fn insight_write<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&results::insight_write(d, c, args(v)?).await?) })
}

fn site<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let _: Empty = args(v)?;
        to_json(&results::site::site(d, c).await?)
    })
}

fn reviews<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let _: Empty = args(v)?;
        to_json(&results::reviews::reviews(d, c).await?)
    })
}

fn review_get<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let i: ReviewId = args(v)?;
        to_json(&results::reviews::review_get(d, c, i.review_id).await?)
    })
}

fn review_open<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&results::reviews::review_open(d, c, args(v)?).await?) })
}

fn review_write<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&results::reviews::review_write(d, c, args(v)?).await?) })
}
