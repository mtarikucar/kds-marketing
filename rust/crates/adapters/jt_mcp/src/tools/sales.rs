//! `jeeta_sales_*` and `jeeta_approvals_*`: the sales and order module
//! (`jt_app::usecases::sales`). An order is opened on a won journey and goes through the
//! workspace's own stages after the sale; the rules of each stage (an approval, a deposit, the
//! whole payment) are the tools' own and they refuse what breaks them. Approvals are one record
//! for every module that shows something for approval.

use jt_app::ctx::Ctx;
use jt_app::error::AppError;
use jt_app::usecases::Deps;
use jt_app::usecases::aftercare;
use jt_app::usecases::sales;
use jt_tenancy::Permission;
use schemars::{Schema, json_schema};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{ToolDef, args, to_json};
use crate::registry::ToolFuture;

pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            use_case: "sales.stages_get",
            description: "Read the workspace's one stage list: the inbox's nine stages up to the \
                          sale (inbox: true; they move with the conversation), then the \
                          workspace's own stages after it, each {key, label, needs_approval, \
                          needs_payment, needs_full_payment}. set is false until the workspace \
                          names its stages after the sale; templates are the ready-made lists \
                          (custom_product, service, shop, b2b). [risk: READ]",
            permissions: &[Permission::InboxWork],
            schema: empty_schema,
            run: stages_get,
        },
        ToolDef {
            use_case: "sales.stages_set",
            description: "Set the stages after the sale, whole: give stages [{key, label, \
                          needs_approval, needs_payment, needs_full_payment}] in their order (1 \
                          to 20; a key is 2 to 32 of a-z, 0-9 and _, never one of the inbox's), \
                          or template (custom_product, service, shop, b2b). A stage that needs an \
                          approval is left only after the order's latest approval is approved; \
                          one that needs a payment once something is paid; one that needs the \
                          full payment once the whole amount is paid. Refused with stage_in_use \
                          while an open order stands at a stage the new list drops. Answers what \
                          jeeta_sales_stages_get does. [risk: WRITE]",
            permissions: &[Permission::InboxManage],
            schema: stages_set_schema,
            run: stages_set,
        },
        ToolDef {
            use_case: "sales.orders_list",
            description: "List the orders, the one changed last first: open ones only, unless \
                          all: true; or only one journey's (journey_id). Each item is what \
                          jeeta_sales_order_get answers, so you see what each order waits for. \
                          Answers {items, stages, next_cursor}; while next_cursor is not \
                          null more follow, pass it as cursor. [risk: READ]",
            permissions: &[Permission::InboxWork],
            schema: orders_list_schema,
            run: orders_list,
        },
        ToolDef {
            use_case: "sales.order_get",
            description: "Read one order (order_id). Answers {order: {id, journey_id, request_key, \
                          product, amount_minor, currency, paid_minor, stage, history, \
                          created_at, updated_at, closed_at, cancelled}, stage_label, next (the \
                          next stage's key; none once closed), blocked_by (needs_approval, \
                          needs_payment or needs_full_payment: what keeps it from the next \
                          stage; none when nothing does), approvals, came_by (the ad, post or link the \
                          customer's first message came through, when the platform told it)}. \
                          order.heard_from is where the customer says they heard of the \
                          business; empty until asked. The order tools answer \
                          the same. [risk: READ]",
            permissions: &[Permission::InboxWork],
            schema: order_id_schema,
            run: order_get,
        },
        ToolDef {
            use_case: "sales.order_open",
            description: "Open an order when a customer buys. Say who with exactly one of \
                          journey_id (the conversation's journey), person_id (a known person) \
                          or customer {name, phone, email} (whoever they are: matched to a \
                          known person by phone or email, else kept as a new one). Then product, amount_minor (in the currency's smallest unit: \
                          275000 is 2,750.00), currency (TRY when left out), paid_minor (a \
                          deposit taken with the sale), request_key (your own key: the same key \
                          answers the same order, so a retry never opens two), note, heard_from \
                          (where the customer says they heard of the business, as \
                          jeeta_sales_order_heard takes it), code (the discount code the \
                          customer gave: its campaign counts the order). A journey \
                          not won yet is reported won first. The order starts at the first \
                          stage after the sale. Refused: no_stages before the stages are set, \
                          out_of_range for an amount outside the knowledge base's price range \
                          less its largest discount, journey_lost. Never force a refusal; say \
                          why. [risk: WRITE]",
            permissions: &[Permission::InboxWork],
            schema: order_open_schema,
            run: order_open,
        },
        ToolDef {
            use_case: "sales.order_move",
            description: "Move an order (order_id) to the next stage (to: its key) with a note. \
                          One stage at a time (skipped_stage otherwise); the stage it leaves \
                          refuses with needs_approval, needs_payment or needs_full_payment until \
                          its rule is kept. The last stage closes the order. [risk: WRITE]",
            permissions: &[Permission::InboxWork],
            schema: order_move_schema,
            run: order_move,
        },
        ToolDef {
            use_case: "sales.order_pay",
            description: "Record a payment received on an order (order_id): amount_minor, note. \
                          Refused with overpaid past the order's amount. [risk: WRITE]",
            permissions: &[Permission::InboxWork],
            schema: order_pay_schema,
            run: order_pay,
        },
        ToolDef {
            use_case: "sales.order_heard",
            description: "Record where an order's (order_id) customer heard of the business, as \
                          they said it (heard_from: instagram, facebook, tiktok, google, \
                          website, marketplace, friend, returning, other; unknown when they do \
                          not remember). Also on a closed order. Ask it on every order; never \
                          guess it. [risk: WRITE]",
            permissions: &[Permission::InboxWork],
            schema: order_heard_schema,
            run: order_heard,
        },
        ToolDef {
            use_case: "sales.order_cancel",
            description: "Cancel an order (order_id) with why (note): it closes where it \
                          stands; the sale on the journey stays. Needs inbox.manage. [risk: \
                          WRITE]",
            permissions: &[Permission::InboxManage],
            schema: order_cancel_schema,
            run: order_cancel,
        },
        ToolDef {
            use_case: "sales.order_thanks",
            description: "Record that the customer of a done order (order_id) was asked for a \
                          video or photo and a word about it, or what they answered. state: \
                          asked (once per order; already_asked otherwise), given (with \
                          material_ids, review or stars), refused, unreachable. may_share only \
                          when they said yes to being shown, with that answer word for word in \
                          said; files need it, and the permission is kept with each for 12 \
                          months, or to until when they named a day. Files need \
                          materials.work. [risk: WRITE]",
            permissions: &[Permission::InboxWork],
            schema: order_thanks_schema,
            run: order_thanks,
        },
        ToolDef {
            use_case: "approvals.ask",
            description: "Record that something was shown for approval: subject_kind (order, \
                          design, content, or another module's word), subject_id (an order's \
                          id, a design's key ...), version (which version was shown), file_ref, \
                          question. For an order, an open order. Then record the answer with \
                          jeeta_approvals_answer. Before you spend money given for production \
                          or tools: subject_kind expense, subject_id the budget item's id, \
                          version the amount in its unit, question what it buys; a person \
                          answers it (jeeta_panel_do). Everything else needs inbox.work. Answers \
                          the approval {id, ...}. [risk: WRITE]",
            permissions: &[Permission::WorkspaceRead],
            schema: approval_ask_schema,
            run: approval_ask,
        },
        ToolDef {
            use_case: "approvals.answer",
            description: "Record an approval's (approval_id) answer, once: answer (approved, \
                          changes, rejected), by (customer: the customer's answer as you read \
                          it in a message, with its message_id; member: the person calling, \
                          never an agent), note (the answer's words). After changes, show the \
                          new version and ask again. [risk: WRITE]",
            permissions: &[Permission::InboxWork],
            schema: approval_answer_schema,
            run: approval_answer,
        },
        ToolDef {
            use_case: "approvals.list",
            description: "List a subject's approvals (subject_kind, subject_id), the oldest \
                          first. [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: approvals_list_schema,
            run: approvals_list,
        },
    ]
}

fn text(max: usize, description: &str) -> Value {
    json!({ "type": "string", "maxLength": max, "description": description })
}

fn uuid(description: &str) -> Value {
    json!({ "type": "string", "format": "uuid", "description": description })
}

fn empty_schema() -> Schema {
    json_schema!({ "type": "object", "properties": {}, "additionalProperties": false })
}

fn stages_set_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "stages": {
                "type": "array",
                "minItems": 1,
                "maxItems": 20,
                "items": {
                    "type": "object",
                    "properties": {
                        "key": { "type": "string", "pattern": "^[a-z][a-z0-9_]{1,31}$" },
                        "label": { "type": "string", "minLength": 1, "maxLength": 60 },
                        "needs_approval": { "type": "boolean" },
                        "needs_payment": { "type": "boolean" },
                        "needs_full_payment": { "type": "boolean" },
                    },
                    "required": ["key", "label"],
                    "additionalProperties": false,
                },
            },
            "template": { "type": "string", "enum": ["custom_product", "service", "shop", "b2b"] },
            "ask_customers": { "type": "boolean", "description": "Whether a done order's customer is asked for a video and a word. Only a person turns it on." },
        },
        "additionalProperties": false,
    })
}

fn orders_list_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "all": { "type": "boolean", "description": "Closed orders too." },
            "journey_id": uuid("Only this journey's orders."),
            "limit": { "type": "integer", "minimum": 1, "maximum": 200 },
            "cursor": text(80, "The next_cursor of the page before."),
        },
        "additionalProperties": false,
    })
}

fn order_id_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": { "order_id": uuid("The order.") },
        "required": ["order_id"],
        "additionalProperties": false,
    })
}

fn order_open_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "journey_id": uuid("The conversation's journey."),
            "person_id": uuid("A known person, when there is no conversation."),
            "customer": {
                "type": "object",
                "description": "Whoever buys, when neither is known: a name and a phone or an email.",
                "properties": {
                    "name": { "type": "string", "minLength": 1, "maxLength": 200 },
                    "phone": { "type": "string", "maxLength": 40 },
                    "email": { "type": "string", "maxLength": 254 },
                },
                "required": ["name"],
                "additionalProperties": false,
            },
            "product": { "type": "string", "minLength": 1, "maxLength": 200 },
            "amount_minor": { "type": "integer", "minimum": 1 },
            "currency": { "type": "string", "pattern": "^[A-Z]{3}$" },
            "paid_minor": { "type": "integer", "minimum": 0 },
            "request_key": { "type": "string", "minLength": 1, "maxLength": 120 },
            "note": text(500, "A note."),
            "heard_from": heard_from(),
            "code": text(40, "The discount code the customer gave."),
        },
        "required": ["product", "amount_minor", "request_key"],
        "additionalProperties": false,
    })
}

fn order_move_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "order_id": uuid("The order."),
            "to": { "type": "string", "pattern": "^[a-z][a-z0-9_]{1,31}$", "description": "The next stage's key." },
            "note": text(500, "A note."),
        },
        "required": ["order_id", "to"],
        "additionalProperties": false,
    })
}

fn order_pay_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "order_id": uuid("The order."),
            "amount_minor": { "type": "integer", "minimum": 1 },
            "note": text(500, "A note: how it was paid."),
        },
        "required": ["order_id", "amount_minor"],
        "additionalProperties": false,
    })
}

fn heard_from() -> Value {
    json!({
        "type": "string",
        "enum": sales::HEARD_FROM,
        "description": "Where the customer says they heard of the business.",
    })
}

fn order_heard_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": { "order_id": uuid("The order."), "heard_from": heard_from() },
        "required": ["order_id", "heard_from"],
        "additionalProperties": false,
    })
}

fn order_cancel_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "order_id": uuid("The order."),
            "note": { "type": "string", "minLength": 1, "maxLength": 500, "description": "Why." },
        },
        "required": ["order_id", "note"],
        "additionalProperties": false,
    })
}

fn order_thanks_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "order_id": uuid("The order."),
            "state": { "type": "string", "enum": ["asked", "given", "refused", "unreachable"] },
            "material_ids": { "type": "array", "maxItems": 20, "items": uuid("A file of the library they sent.") },
            "review": text(1000, "What they said of it, as they wrote it."),
            "stars": { "type": "integer", "minimum": 1, "maximum": 5 },
            "may_share": { "type": "boolean" },
            "said": text(1000, "Their answer that allows it, word for word."),
            "until": { "type": "string", "format": "date", "description": "The last day, when they named one." },
        },
        "required": ["order_id", "state"],
        "additionalProperties": false,
    })
}

fn approval_ask_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "subject_kind": { "type": "string", "pattern": "^[a-z][a-z0-9_]{1,31}$" },
            "subject_id": { "type": "string", "minLength": 1, "maxLength": 120 },
            "version": { "type": "string", "minLength": 1, "maxLength": 60 },
            "file_ref": { "type": "string", "minLength": 1, "maxLength": 300 },
            "question": text(1000, "What was asked."),
        },
        "required": ["subject_kind", "subject_id", "version"],
        "additionalProperties": false,
    })
}

fn approval_answer_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "approval_id": uuid("The approval."),
            "answer": { "type": "string", "enum": ["approved", "changes", "rejected"] },
            "by": { "type": "string", "enum": ["customer", "member"] },
            "message_id": uuid("The customer's message that answered."),
            "note": text(1000, "The answer's words."),
        },
        "required": ["approval_id", "answer", "by"],
        "additionalProperties": false,
    })
}

fn approvals_list_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "subject_kind": { "type": "string", "pattern": "^[a-z][a-z0-9_]{1,31}$" },
            "subject_id": { "type": "string", "minLength": 1, "maxLength": 120 },
        },
        "required": ["subject_kind", "subject_id"],
        "additionalProperties": false,
    })
}

/// A tool's arguments without the id named `field`, and the id: the use cases take it apart from
/// their input, as the panel's routes take it from the path.
fn with_id(mut raw: Value, field: &str) -> Result<(Uuid, Value), AppError> {
    let missing =
        || AppError::validation(format!("{field} is required"), json!({ "field": field }));
    let id = raw
        .as_object_mut()
        .and_then(|o| o.remove(field))
        .ok_or_else(missing)?;
    match id.as_str().map(str::parse::<Uuid>) {
        Some(Ok(id)) => Ok((id, raw)),
        _ => Err(missing()),
    }
}

fn stages_get<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let _: Empty = args(v)?;
        to_json(&sales::stages_get(d, c).await?)
    })
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

fn stages_set<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&sales::stages_set(d, c, args(v)?).await?) })
}

fn orders_list<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&sales::orders_list(d, c, args(v)?).await?) })
}

fn order_get<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = with_id(v, "order_id")?;
        let _: Empty = args(rest)?;
        to_json(&sales::order_get(d, c, id).await?)
    })
}

fn order_open<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&sales::order_open(d, c, args(v)?).await?) })
}

fn order_move<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = with_id(v, "order_id")?;
        to_json(&sales::order_move(d, c, id, args(rest)?).await?)
    })
}

fn order_pay<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = with_id(v, "order_id")?;
        to_json(&sales::order_pay(d, c, id, args(rest)?).await?)
    })
}

fn order_heard<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = with_id(v, "order_id")?;
        to_json(&sales::order_heard(d, c, id, args(rest)?).await?)
    })
}

fn order_cancel<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = with_id(v, "order_id")?;
        to_json(&sales::order_cancel(d, c, id, args(rest)?).await?)
    })
}

fn order_thanks<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = with_id(v, "order_id")?;
        to_json(&aftercare::order_thanks(d, c, id, args(rest)?).await?)
    })
}

fn approval_ask<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&sales::approval_ask(d, c, args(v)?).await?) })
}

fn approval_answer<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = with_id(v, "approval_id")?;
        to_json(&sales::approval_answer(d, c, id, args(rest)?).await?)
    })
}

fn approvals_list<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&sales::approvals_list(d, c, args(v)?).await?) })
}
