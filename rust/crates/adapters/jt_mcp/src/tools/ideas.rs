//! `jeeta_ideas_*`: the ideas module's own records (`jt_app::usecases::ideas`). Every production
//! starts from an idea; an idea's trace reads what came of it (its production, its posts, their
//! results).

use jt_app::ctx::Ctx;
use jt_app::usecases::Deps;
use jt_app::usecases::ideas;
use jt_tenancy::Permission;
use schemars::{Schema, json_schema};
use serde_json::{Value, json};

use super::{ToolDef, args, to_json};
use crate::registry::ToolFuture;

const READ: &[Permission] = &[
    Permission::ContentWork,
    Permission::ContentManage,
    Permission::SocialWork,
];

pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            use_case: "ideas.list",
            description: "List the ideas, newest first (limit 1 to 200, 50 when left out; status \
                          to keep only some: new, accepted, in_production, parked, rejected). \
                          Each idea carries its trace: stage (idea, production, posted, \
                          measured), the production opened from it, its posts (status, format, \
                          channel, publish_at, published_at, url) and their measured results. \
                          counts gives how many ideas each status holds. Read it before you \
                          propose, so you do not write the same idea again. [risk: READ]",
            permissions: READ,
            schema: list_schema,
            run: list,
        },
        ToolDef {
            use_case: "ideas.get",
            description: "Read one idea (idea_id) with its trace, as jeeta_ideas_list gives it. \
                          [risk: READ]",
            permissions: READ,
            schema: get_schema,
            run: get,
        },
        ToolDef {
            use_case: "ideas.propose",
            description: "Write an idea down before anything is made: title (1 to 160), angle \
                          (what it says and how, the hook, why it may work), hypothesis_id (the \
                          knowledge base topic it tests), audience, format (story, feed_post, \
                          carousel, reel, tiktok_video), channel (instagram, tiktok, ...), \
                          goal_metric (what would show it worked), sources (ids of the records \
                          it came from: a trend, a learning, a customer's question). It starts \
                          as new. Refused with idea_repeats (naming idea_id) when the same idea \
                          (same topic, same title's words) was written in the last 30 days and \
                          not rejected. [risk: WRITE]",
            permissions: READ,
            schema: propose_schema,
            run: propose,
        },
        ToolDef {
            use_case: "ideas.decide",
            description: "Decide on an idea (idea_id): status accepted (a new or parked one), \
                          parked or rejected (not yet in production; reason required), or new \
                          (bring a parked one back). Refused with status_change_not_allowed \
                          otherwise. [risk: WRITE]",
            permissions: &[Permission::ContentWork, Permission::ContentManage],
            schema: decide_schema,
            run: decide,
        },
        ToolDef {
            use_case: "ideas.start",
            description: "Open the production of an idea (idea_id, new or accepted): its goal \
                          is the idea's title and angle, its format the idea's; capability_ids \
                          (the accounts it is for), material_ids (what it starts from) and \
                          start_at are optional. The idea moves to in_production and its trace \
                          follows the production from then on. Every production starts from an \
                          idea: one opened another way writes its own. [risk: WRITE]",
            permissions: &[Permission::ContentManage],
            schema: start_schema,
            run: start,
        },
    ]
}

fn uuid(description: &str) -> Value {
    json!({ "type": "string", "format": "uuid", "description": description })
}

fn status() -> Value {
    json!({ "type": "string", "enum": ["new", "accepted", "in_production", "parked", "rejected"] })
}

fn list_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "status": { "type": "array", "items": status(), "maxItems": 5 },
            "limit": { "type": "integer", "minimum": 1, "maximum": 200 },
        },
        "additionalProperties": false,
    })
}

fn get_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": { "idea_id": uuid("The idea.") },
        "required": ["idea_id"],
        "additionalProperties": false,
    })
}

fn propose_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "title": { "type": "string", "minLength": 1, "maxLength": 160 },
            "angle": { "type": "string", "maxLength": 1000 },
            "hypothesis_id": uuid("The knowledge base topic it tests."),
            "audience": { "type": "string", "maxLength": 300 },
            "format": { "type": "string", "enum": ["story", "feed_post", "carousel", "reel", "tiktok_video"] },
            "channel": { "type": "string", "maxLength": 300 },
            "goal_metric": { "type": "string", "maxLength": 300 },
            "sources": { "type": "array", "items": uuid("A record it came from."), "maxItems": 20 },
        },
        "required": ["title"],
        "additionalProperties": false,
    })
}

fn decide_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "idea_id": uuid("The idea."),
            "status": { "type": "string", "enum": ["new", "accepted", "parked", "rejected"] },
            "reason": { "type": "string", "maxLength": 300 },
        },
        "required": ["idea_id", "status"],
        "additionalProperties": false,
    })
}

fn start_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "idea_id": uuid("The idea."),
            "start_at": { "type": "string", "format": "date-time" },
            "capability_ids": { "type": "array", "items": uuid("An account."), "maxItems": 100 },
            "material_ids": { "type": "array", "items": uuid("A material."), "maxItems": 100 },
        },
        "required": ["idea_id"],
        "additionalProperties": false,
    })
}

fn list<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ideas::list(d, c, args(v)?).await?) })
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct GetArgs {
    idea_id: uuid::Uuid,
}

fn get<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: GetArgs = args(v)?;
        to_json(&ideas::get(d, c, a.idea_id).await?)
    })
}

fn propose<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ideas::propose(d, c, args(v)?).await?) })
}

fn decide<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ideas::decide(d, c, args(v)?).await?) })
}

fn start<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ideas::start(d, c, args(v)?).await?) })
}
