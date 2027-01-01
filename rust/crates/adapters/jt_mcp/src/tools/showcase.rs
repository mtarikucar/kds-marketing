//! `jeeta_showcase_*`: modules businesses offer one another (`jt_app::usecases::showcase`).
//! Offering, asking a price, answering and reviewing speak for the business to another one, so the
//! use cases ask for a person there.

use jt_app::ctx::Ctx;
use jt_app::ports::showcase::{Decision, Making, Pricing, Story, TwoReviews};
use jt_app::usecases::Deps;
use jt_app::usecases::showcase::{
    self, AnswerInput, AskInput, CheckInput, CheckSellerInput, DecideInput, OfferInput,
    ReviewInput, StopInput, TakeInput,
};
use jt_app::usecases::showcase_numbers;
use jt_app::usecases::showcase_sales::{self, BuyInput, PayoutInput, RefundInput};
use jt_app::usecases::showcase_updates::{self, KeepInput};
use jt_tenancy::Permission;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use uuid::Uuid;

use super::{NoArgs, ToolDef, args, to_json};
use crate::registry::{ToolFuture, schema_for};

pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            use_case: "showcase.list",
            description: "Read the showcase: modules other businesses built and offer. offers: \
                          each with offer_id, title, summary, seller, pricing ({kind: free}, \
                          {kind: quote} or {kind: price, price_minor} in minor units, VAT included), version, consumes and \
                          produces (the kinds it takes in and puts out), taken (the version this workspace got, also after it \
                          was removed here: jeeta_modules_list says what is installed; its \
                          module_id here, newer: true when a newer one is listed, trial_until \
                          while it is only tried, runs: false until the owner said yes to its \
                          own code, waits: the proposal that asks them), can_take, can_try, and \
                          quote (this workspace's open request for a price). own: this \
                          workspace's offers with the state of the latest version (pending: \
                          waits for the showcase's reviewer; listed; refused with its reason), \
                          listed_version, stopped (its versions the reviewer stopped everywhere, with why), withdrawn (true: off the showcase, whatever its state; who \
                          took it or has an open quote still sees it) and takers (how many took it). quotes: every request \
                          for a price, selling: true when it was asked of this workspace. \
                          orders: every module bought here or sold from here (selling: true) \
                          with state (waiting, paid, refunding, refunded), pay_url while it can \
                          be paid, the seller and the payer (who the invoice goes to), and \
                          where the seller's share stands (transfer, transfer_from; \
                          transfer_refused: the bank account was not accepted, correct it with \
                          jeeta_showcase_payout_set). payout: who \
                          is paid for what this workspace sells. prices_open: whether a fixed \
                          price can be charged. \
                          seller_known: whether Jeeta checked who owns this workspace; before that \
                          its modules with their own code wait for the reviewer. \
                          reviewer: whether you may answer jeeta_showcase_reviews. [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<NoArgs>,
            run: list,
        },
        ToolDef {
            use_case: "showcase.numbers",
            description: "Read how the showcase grows: every module on it, Jeeta's own \
                          (module_id) and the ones businesses offer (offer_id), the one in the \
                          most businesses first. Each with its name, maker (null: Jeeta), \
                          businesses (how many active businesses have it; trials and its maker \
                          do not count), lately (how many of them took it in the last 7 days) \
                          and since (when it was first listed); both null for Jeeta's own; \
                          weeks (your own offers only: how many had it at the end of each of the \
                          last 8 weeks, this one last) and link (the module's page, to send to \
                          someone: they sign in and land on it). Who has a module is never told. \
                          wanted: work nobody has made a module for yet, each a kind that \
                          modules listen to (waited_by, wherever they are installed) and \
                          nothing writes in that many businesses. To make one, read jeeta_modules_guide, build a module \
                          that produces the kind and offer it with jeeta_showcase_offer. \
                          What fits an open end of this workspace's flow (loose, side output, \
                          in jeeta_flow_graph): the modules whose consumes in \
                          jeeta_showcase_list or jeeta_modules_list has its kind. Add one with \
                          jeeta_showcase_take or jeeta_modules_install. [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<NoArgs>,
            run: numbers,
        },
        ToolDef {
            use_case: "showcase.get",
            description: "Read one offer of another business before taking it: its description, \
                          the steps of its work (headings only while can_take is false), the \
                          record kinds it takes and gives, its requirements and missing (the \
                          requirements this workspace has not connected); code, for one that \
                          runs its own: the Jeeta tools it may ask for, what it does by itself, \
                          its screens and health_records (it keeps records of people's health). [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<OfferIdArgs>,
            run: get,
        },
        ToolDef {
            use_case: "showcase.check",
            description: "See what the automatic inspection finds in a module as it stands, before \
                          offering it; nothing is sent and nobody is asked, so look again after \
                          every change. ready: whether jeeta_showcase_offer would take it to the \
                          reviewer. inspection.checks: each with criteria (standards: the 22 \
                          questions; method: settled, specified, tested, reviewed; architecture: \
                          stands alone, joined by typed topics, asks for no more than it uses; \
                          product), what it asks, verdict (passed; failed: put right first, found \
                          says how; look: the reviewer reads it; jeetas: a limit of Jeeta itself, \
                          not held against it) and found. What is left out is taken from the \
                          module and the version sent before. Works for Jeeta's own modules too \
                          (jeetas_own), which are not sold. [risk: READ]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<CheckArgs>,
            run: check,
        },
        ToolDef {
            use_case: "showcase.offer",
            description: "Offer a module this workspace built to other businesses, as it stands \
                          now, or send its next version (the same module_id again; or, for a \
                          module changed under a new id, that id with the offer_id it follows). pricing: \
                          {kind: free}, {kind: quote} (each business asks and you name a \
                          price) or {kind: price, price_minor} (minor units, VAT included; paid on \
                          Jeeta, which keeps 20 percent; needs prices_open and \
                          jeeta_showcase_payout_set). What goes out is the module's definition: its description, \
                          steps and record kinds; no record, brief, member or connection of this \
                          workspace. Its title, summary, price and this business's name are also \
                          on the public page /blog/modules/, which anyone can read: say so to the \
                          person first. A module that runs its own code (code_modules in \
                          jeeta_showcase_list) goes out with that code, and whoever takes it can \
                          read it: tell the person, and send code_is_read: true when they agree. \
                          Ask them as well whether it keeps records of people's health and send \
                          health_records: such a module runs on Jeeta's own server only, and its \
                          later versions go on as one. \
                          Every version is inspected first and refused with everything it lacks: \
                          run jeeta_showcase_check until it is ready. Then the showcase's \
                          reviewer looks at it, and the version listed before stays until then; one that changes only its \
                          pricing is listed at once, except with own code while seller_known is \
                          false. A person decides it. \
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
                          taken before to the listed version. Works for a free offer, for a paid \
                          one and for one whose quote is open (can_take). The seller sees no record of this \
                          workspace. module_id names it here; left out, it keeps its own id, or a \
                          free one like it when that is in use. One with runs_code is first tried on a copy \
                          of this workspace's records and then waits for its owner's yes: the answer \
                          has proposal, the id jeeta_code_state shows and the owner answers (jeeta_code_decide); \
                          nothing of it runs before. It keeps its own module_id and records. What was set on the module here (brief, goal, \
                          owner, seat) stays through an update. Answers {module_id, version}; \
                          jeeta_modules_remove takes it out again (one with runs_code stops, and \
                          jeeta_code_propose without code then closes it). [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<TakeArgs>,
            run: take,
        },
        ToolDef {
            use_case: "showcase.try",
            description: "Try a module that costs money in this workspace for 7 days, once per \
                          offer (can_try). It is taken out again when the time is over, unless \
                          it was bought by then; what was set on it stays when it is bought. \
                          One with runs_code waits for the owner's yes, as with \
                          jeeta_showcase_take, and the 7 days count from now. \
                          Answers {module_id, version, trial_until, proposal}. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<TakeArgs>,
            run: try_module,
        },
        ToolDef {
            use_case: "showcase.buy",
            description: "Order a module with a fixed price. Nothing is charged yet: give the \
                          person pay_url from the answer, the page where they read the seller's \
                          details and pay by card within 3 days. The module is put into this \
                          workspace by itself once it is paid; one with runs_code is bought by \
                          the workspace's owner, whose yes to its code this is: show them what \
                          code in jeeta_showcase_get says it may do. price_minor is the price the \
                          person said yes to; name, email, phone and address are the payer's, \
                          for the seller's invoice. A person decides it. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<BuyArgs>,
            run: buy,
        },
        ToolDef {
            use_case: "showcase.refund",
            description: "Give a buyer the whole price back, to the card it came from, and take \
                          the module out of their workspace. For the seller (orders, selling: \
                          true) and the showcase's reviewer, while can_refund is true. An order that stays in refunding is settled by \
                          Jeeta itself within minutes. Cannot be \
                          undone. A person decides it. [risk: WRITE]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<RefundArgs>,
            run: refund,
        },
        ToolDef {
            use_case: "showcase.payout_set",
            description: "Say who is paid for the modules this workspace sells: name (the legal \
                          name the bank account is in), iban (TR), address and contact (an \
                          e-mail or telephone). A buyer reads name, address and contact before \
                          paying, never the IBAN. The seller's 80 percent is sent there 22 days \
                          after each payment. A person decides it. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<PayoutArgs>,
            run: payout_set,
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
                          minor units (0 gives it free of charge), or turn_down: true to say no, which \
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
                          and the ones on it (listed), each with its whole blueprint and, while it waits, its code and tests, findings (lines a machine finds worth a second look), news (may_do_more: whoever has it is asked first; what it may do and which lines differ since the version listed before) seller_is (who sells it, and whether they are known), making (how its maker says it was made) and inspection (what the automatic inspection found: read the checks whose verdict is look; null: not inspected yet, which happens by itself within minutes), and every paid sale (sales). running: \
                          every version with code that is in the store, taken somewhere or stopped, with how many businesses \
                          ran each (never who), how often and for how many seconds in the last 30 days, in all and on each day (days), and stopped (why it was stopped). Only for the reviewer (reviewer: true in \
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
                          Only a version that passed the automatic inspection is listed. \
                          One with its own code is listed once its seller is known \
                          (jeeta_showcase_check_seller). Answers what still waits. A person decides it. [risk: WRITE]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<ReviewArgs>,
            run: review,
        },
        ToolDef {
            use_case: "showcase.keep",
            description: "Keep the version of a taken module that runs its own code (keep: \
                          true), or let newer ones arrive again (keep: false, as every taken \
                          module starts). A newer version that may do no more than the one here \
                          arrives by itself once it holds on a copy of the records, and \
                          jeeta_code_undo takes it back; one that may do more waits for \
                          the owner's yes (jeeta_code_decide). Answers the showcase. \
                          [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<KeepArgs>,
            run: keep,
        },
        ToolDef {
            use_case: "showcase.check_seller",
            description: "The showcase's reviewer says who the business behind an offer is \
                          (known: true with who: the name and how that was seen, and owners as \
                          seller_is.owners shows them), once for \
                          everything it sells, or takes that back (known: false). A module that \
                          runs its own code is listed only for a known seller, and its newer \
                          versions arrive by themselves only while everybody who owns the \
                          business was checked: a new owner is checked anew. seller_is in \
                          jeeta_showcase_reviews says what the business tells of itself. \
                          A person decides it. [risk: WRITE]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<CheckSellerArgs>,
            run: check_seller,
        },
        ToolDef {
            use_case: "showcase.stop",
            description: "The showcase's reviewer stops a version of a module that runs its own \
                          code in every business at once (stop: true with a reason that whoever \
                          has it and its seller read) and takes it off the showcase; records \
                          stay, and the same code under another version of the offer stops with it. stop: false lets it run again where it is; listing it again is a new \
                          version the seller sends. version comes from running or listed in \
                          jeeta_showcase_reviews. A person decides it. [risk: WRITE]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<StopArgs>,
            run: stop,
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
    Price,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
struct PricingArgs {
    kind: PricingKind,
    /// For kind price: the price in minor units, VAT included.
    #[serde(default)]
    price_minor: Option<i64>,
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
    /// For a module that runs its own code: the person agreed that whoever takes it can read it.
    #[serde(default)]
    code_is_read: bool,
    /// For a module that runs its own code: whether it keeps records of people's health, as the
    /// person says. Such a module runs on Jeeta's own server only.
    #[serde(default)]
    health_records: Option<bool>,
    /// What its maker answers for it, by question: usability, accessibility, maintainability,
    /// testability, reliability and performance (jeeta_modules_quality asks them). Every one needs
    /// an answer, and one that is missing or unproven is refused. What was answered for the version
    /// before, or on the module itself, stands unless answered here again.
    #[serde(default)]
    answers: BTreeMap<String, super::modules::AnswerArgs>,
    /// How it was made. Left out, what was said for the version before stands.
    #[serde(default)]
    making: Option<MakingArgs>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CheckArgs {
    /// An installed module, one this workspace built or one of Jeeta's own.
    module_id: String,
    /// The offer this is the next version of, when the module has a new id.
    #[serde(default)]
    offer_id: Option<Uuid>,
    /// Left out, the module's name.
    #[serde(default)]
    title: Option<String>,
    /// Left out, the module's description.
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    note: String,
    #[serde(default)]
    health_records: Option<bool>,
    /// As in jeeta_showcase_offer.
    #[serde(default)]
    answers: BTreeMap<String, super::modules::AnswerArgs>,
    /// As in jeeta_showcase_offer.
    #[serde(default)]
    making: Option<MakingArgs>,
}

/// What the way of working leaves behind; every field is needed. Say what was really done.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
struct MakingArgs {
    /// Whose problem it solves, and which: 30 to 600 characters.
    problem: String,
    /// The questions settled with the person before the work began.
    decisions: Vec<DecisionArgs>,
    /// What somebody can do with it, one by one.
    stories: Vec<StoryArgs>,
    /// What it does not do.
    out_of_scope: String,
    review: ReviewsArgs,
    /// How whoever takes it reaches its maker; they read it.
    support: String,
    /// What of it others wrote, with its licence; or that nothing was.
    sources: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
struct DecisionArgs {
    asked: String,
    decided: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
struct StoryArgs {
    wants: String,
    /// The name of the test that shows it; for a module without code, what was seen when tried.
    proof: String,
}
/// What each review found and what became of it, 30 to 600 characters each.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
struct ReviewsArgs {
    /// Against the rules in jeeta_code_guide.
    rules: String,
    /// Against what was asked for.
    request: String,
}

fn making(m: MakingArgs) -> Making {
    let decision = |d: DecisionArgs| Decision {
        asked: d.asked,
        decided: d.decided,
    };
    let story = |s: StoryArgs| Story {
        wants: s.wants,
        proof: s.proof,
    };
    Making {
        problem: m.problem,
        decisions: m.decisions.into_iter().map(decision).collect(),
        stories: m.stories.into_iter().map(story).collect(),
        out_of_scope: m.out_of_scope,
        review: TwoReviews {
            rules: m.review.rules,
            request: m.review.request,
        },
        support: m.support,
        sources: m.sources,
    }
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
struct BuyArgs {
    offer_id: Uuid,
    /// The price in minor units, as the offer shows it.
    price_minor: i64,
    /// The payer's full name or company name, at most 60 characters.
    name: String,
    email: String,
    phone: String,
    /// The invoice address.
    address: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RefundArgs {
    order_id: Uuid,
    /// The order's whole price in minor units, as its amount_minor says.
    amount_minor: i64,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PayoutArgs {
    name: String,
    iban: String,
    address: String,
    contact: String,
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

fn numbers<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(v)?;
        to_json(&showcase_numbers::numbers(d, c).await?)
    })
}

fn get<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: OfferIdArgs = args(v)?;
        to_json(&showcase::get(d, c, a.offer_id).await?)
    })
}

fn check<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: CheckArgs = args(v)?;
        let input = CheckInput {
            module_id: a.module_id,
            offer_id: a.offer_id,
            title: a.title,
            summary: a.summary,
            note: a.note,
            health_records: a.health_records,
            answers: super::modules::answers(a.answers),
            making: a.making.map(making),
        };
        to_json(&showcase::check(d, c, input).await?)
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
                PricingKind::Price => Pricing::Price {
                    // Left out, it is refused as too low a price.
                    price_minor: a.pricing.price_minor.unwrap_or(0),
                },
            },
            note: a.note,
            code_is_read: a.code_is_read,
            health_records: a.health_records,
            answers: super::modules::answers(a.answers),
            making: a.making.map(making),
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

fn try_module<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: TakeArgs = args(v)?;
        let input = TakeInput {
            module_id: a.module_id,
        };
        to_json(&showcase::try_module(d, c, a.offer_id, input).await?)
    })
}

fn buy<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: BuyArgs = args(v)?;
        let input = BuyInput {
            price_minor: a.price_minor,
            name: a.name,
            email: a.email,
            phone: a.phone,
            address: a.address,
        };
        to_json(&showcase_sales::buy(d, c, a.offer_id, input).await?)
    })
}

fn refund<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: RefundArgs = args(v)?;
        let input = RefundInput {
            amount_minor: a.amount_minor,
        };
        to_json(&showcase_sales::refund(d, c, a.order_id, input).await?)
    })
}

fn payout_set<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: PayoutArgs = args(v)?;
        let input = PayoutInput {
            name: a.name,
            iban: a.iban,
            address: a.address,
            contact: a.contact,
        };
        to_json(&showcase_sales::payout_set(d, c, input).await?)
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

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct KeepArgs {
    offer_id: Uuid,
    keep: bool,
}

fn keep<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: KeepArgs = args(v)?;
        let input = KeepInput { keep: a.keep };
        to_json(&showcase_updates::keep(d, c, a.offer_id, input).await?)
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StopArgs {
    offer_id: Uuid,
    version: i32,
    stop: bool,
    /// Why, at most 500 characters; needed to stop it.
    #[serde(default)]
    reason: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CheckSellerArgs {
    offer_id: Uuid,
    known: bool,
    /// Who it is and how that was seen, at most 500 characters; needed with known: true.
    #[serde(default)]
    who: Option<String>,
    /// seller_is.owners as you read it; needed with known: true.
    #[serde(default)]
    owners: Vec<String>,
}

fn check_seller<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: CheckSellerArgs = args(v)?;
        let input = CheckSellerInput {
            known: a.known,
            who: a.who,
            owners: a.owners,
        };
        to_json(&showcase::check_seller(d, c, a.offer_id, input).await?)
    })
}

fn stop<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: StopArgs = args(v)?;
        let input = StopInput {
            version: a.version,
            stop: a.stop,
            reason: a.reason,
        };
        to_json(&showcase::stop(d, c, a.offer_id, input).await?)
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
