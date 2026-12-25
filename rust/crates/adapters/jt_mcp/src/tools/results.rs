//! `jeeta_results_*`: the past-results module (`jt_app::usecases::results`). It puts the ads,
//! posts and channels side by side by what they really brought (spend, results, sales traced to
//! them, revenue), measured by the workspace's goal, and keeps the rule that a source is not
//! called better on a few results.

use jt_app::ctx::Ctx;
use jt_app::usecases::Deps;
use jt_app::usecases::results;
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
                          value_per_100_spent}], most valuable first, then most seen; totals (with \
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
                          learning record to Fikir ve kampanya. Refused: unknown_source when the \
                          window holds no such source, small_sample when a named source has \
                          fewer results than min_sample; then wait for more, never round up. \
                          [risk: WRITE]",
            permissions: &[Permission::FlowWork],
            schema: insight_schema,
            run: insight_write,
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

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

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
