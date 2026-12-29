//! `jeeta_showcase_*`: modules businesses offer one another (`jt_app::usecases::showcase`).
//! Offering, asking a price, answering and reviewing speak for the business to another one, so the
//! use cases ask for a person there.

use jt_app::ctx::Ctx;
use jt_app::ports::showcase::Pricing;
use jt_app::usecases::Deps;
use jt_app::usecases::showcase::{
    self, AnswerInput, AskInput, DecideInput, OfferInput, ReviewInput, TakeInput,
};
use jt_tenancy::Permission;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use super::{NoArgs, ToolDef, args, to_json};
use crate::registry::{ToolFuture, schema_for};

pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            use_case: "showcase.list",
            description: "Read the showcase: modules other businesses built and offer. offers: \
                          each with offer_id, title, summary, seller, pricing ({kind: free} or \
                          {kind: quote}), version, taken (the version this workspace has, its \
                          module_id here, newer: true when a newer one is listed), can_take, and \
                          quote (this workspace's open request for a price). own: this \
                          workspace's offers with the state of the latest version (pending: \
                          waits for the showcase's reviewer; listed; refused with its reason), \
                          listed_version and takers (how many took it). quotes: every request \
                          for a price, selling: true when it was asked of this workspace. \
                          reviewer: whether you may answer jeeta_showcase_reviews. [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<NoArgs>,
            run: list,
        },
        ToolDef {
            use_case: "showcase.get",
            description: "Read one offer of another business before taking it: its description, \
                          the steps of its work (headings only while can_take is false), the \
                          record kinds it takes and gives, its requirements and missing (the \
                          requirements this workspace has not connected). [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<OfferIdArgs>,
            run: get,
        },
        ToolDef {
            use_case: "showcase.offer",
            description: "Offer a module this workspace built to other businesses, as it stands \
                          now, or send its next version (the same module_id again; or, for a \
                          module changed under a new id, that id with the offer_id it follows). pricing: \
                          {kind: free} or {kind: quote} (each business asks and you name a \
                          price). What goes out is the module's definition: its description, \
                          steps and record kinds; no record, brief, member or connection of this \
                          workspace. The showcase's reviewer looks at every version first; the \
                          version listed before stays until then. A person decides it. \
                          [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<OfferArgs>,
            run: offer,
        },
        ToolDef {
            use_case: "showcase.withdraw",
            description: "Take this workspace's offer off the showcase. Whoever took the module \
                          keeps it; offering the module again brings it back. A person decides \
                          it. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<OfferIdArgs>,
            run: withdraw,
        },
        ToolDef {
            use_case: "showcase.take",
            description: "Put another business's module into this workspace, or move the one \
                          taken before to the listed version. Works for a free offer and for one \
                          whose quote is open (can_take). The seller sees no record of this \
                          workspace. module_id names it here; left out, it keeps its own id, or a \
                          free one like it when that is in use. What was set on the module here (brief, goal, \
                          owner, seat) stays through an update. Answers {module_id, version}; \
                          jeeta_modules_remove takes it out again. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<TakeArgs>,
            run: take,
        },
        ToolDef {
            use_case: "showcase.quote_ask",
            description: "Ask the seller the price of a module offered by quote. message says \
                          what this business needs (1 to 1000 characters); the seller sees it \
                          with this workspace's name. One open request per offer. A person \
                          decides it. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<AskArgs>,
            run: quote_ask,
        },
        ToolDef {
            use_case: "showcase.quote_answer",
            description: "Answer a request for a price asked of this workspace (state asked, or \
                          answered to change it before the buyer said yes): price_minor in \
                          kurus (0 gives it free of charge), or turn_down: true to say no, which \
                          also ends an accepted one that was never paid. answer: a word beside \
                          it, at most 1000 characters. A person decides it. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<AnswerArgs>,
            run: quote_answer,
        },
        ToolDef {
            use_case: "showcase.quote_decide",
            description: "Say yes or no to the price a seller named. accept: true needs the \
                          price_minor the person said yes to, as the quote shows it \
                          (price_changed otherwise). A yes to 0 opens the module at once; a yes \
                          to a price waits until the seller has the money, which is paid to the \
                          seller outside Jeeta; from then on only the seller ends it. accept: \
                          false closes the request. A person decides it. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<DecideArgs>,
            run: quote_decide,
        },
        ToolDef {
            use_case: "showcase.quote_open",
            description: "The seller has the money of an accepted quote: open the module to the \
                          buyer, who may then take it. Cannot be undone. A person decides it. \
                          [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<QuoteIdArgs>,
            run: quote_open,
        },
        ToolDef {
            use_case: "showcase.reviews",
            description: "Read the module versions waiting for the showcase's reviewer (waiting) \
                          and the ones on it (listed), each with its whole blueprint. Only for the reviewer (reviewer: true in \
                          jeeta_showcase_list). [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<NoArgs>,
            run: reviews,
        },
        ToolDef {
            use_case: "showcase.review",
            description: "The showcase's reviewer lists a waiting version (list: true: every \
                          business sees it) or refuses it (list: false with a reason the seller \
                          reads); list: false on a listed version takes it off the showcase. \
                          Answers what still waits. A person decides it. [risk: WRITE]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<ReviewArgs>,
            run: review,
        },
    ]
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OfferIdArgs {
    offer_id: Uuid,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct QuoteIdArgs {
    quote_id: Uuid,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
enum PricingKind {
    Free,
    Quote,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
struct PricingArgs {
    kind: PricingKind,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OfferArgs {
    /// An installed module this workspace built.
    module_id: String,
    /// The offer this is the next version of, when the module has a new id.
    #[serde(default)]
    offer_id: Option<Uuid>,
    /// What other businesses read as its name, 1 to 120 characters.
    title: String,
    /// What it does for the business that takes it, 1 to 600 characters.
    summary: String,
    pricing: PricingArgs,
    /// What is new in this version, at most 500 characters.
    #[serde(default)]
    note: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TakeArgs {
    offer_id: Uuid,
    /// Its id in this workspace; may be left out.
    #[serde(default)]
    module_id: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AskArgs {
    offer_id: Uuid,
    message: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AnswerArgs {
    quote_id: Uuid,
    #[serde(default)]
    price_minor: Option<i64>,
    /// Says no instead of naming a price.
    #[serde(default)]
    turn_down: bool,
    #[serde(default)]
    answer: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DecideArgs {
    quote_id: Uuid,
    accept: bool,
    #[serde(default)]
    price_minor: Option<i64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReviewArgs {
    offer_id: Uuid,
    /// The version that was read.
    version: i32,
    list: bool,
    /// Needed when list is false; at most 500 characters.
    #[serde(default)]
    reason: Option<String>,
}

fn list<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(v)?;
        to_json(&showcase::list(d, c).await?)
    })
}

fn get<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: OfferIdArgs = args(v)?;
        to_json(&showcase::get(d, c, a.offer_id).await?)
    })
}

fn offer<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: OfferArgs = args(v)?;
        let input = OfferInput {
            module_id: a.module_id,
            offer_id: a.offer_id,
            title: a.title,
            summary: a.summary,
            pricing: match a.pricing.kind {
                PricingKind::Free => Pricing::Free,
                PricingKind::Quote => Pricing::Quote,
            },
            note: a.note,
        };
        to_json(&showcase::offer(d, c, input).await?)
    })
}

fn withdraw<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: OfferIdArgs = args(v)?;
        to_json(&showcase::withdraw(d, c, a.offer_id).await?)
    })
}

fn take<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: TakeArgs = args(v)?;
        let input = TakeInput {
            module_id: a.module_id,
        };
        to_json(&showcase::take(d, c, a.offer_id, input).await?)
    })
}

fn quote_ask<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: AskArgs = args(v)?;
        let input = AskInput { message: a.message };
        to_json(&showcase::quote_ask(d, c, a.offer_id, input).await?)
    })
}

fn quote_answer<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: AnswerArgs = args(v)?;
        let input = AnswerInput {
            price_minor: a.price_minor,
            turn_down: a.turn_down,
            answer: a.answer,
        };
        to_json(&showcase::quote_answer(d, c, a.quote_id, input).await?)
    })
}

fn quote_decide<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: DecideArgs = args(v)?;
        let input = DecideInput {
            accept: a.accept,
            price_minor: a.price_minor,
        };
        to_json(&showcase::quote_decide(d, c, a.quote_id, input).await?)
    })
}

fn quote_open<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: QuoteIdArgs = args(v)?;
        to_json(&showcase::quote_open(d, c, a.quote_id).await?)
    })
}

fn reviews<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(v)?;
        to_json(&showcase::reviews(d, c).await?)
    })
}

fn review<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: ReviewArgs = args(v)?;
        let input = ReviewInput {
            version: a.version,
            list: a.list,
            reason: a.reason,
        };
        to_json(&showcase::review(d, c, a.offer_id, input).await?)
    })
}
