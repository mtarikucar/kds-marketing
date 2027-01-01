//! Test support: throwaway test databases, fakes for the application ports, fixtures, and (with
//! the `panel` feature) the panel's HTTP surface in process.

pub mod db;
pub mod fakes;
pub mod flows;
#[cfg(feature = "panel")]
pub mod panel;

pub use db::TestDb;

pub mod inbox_contract;

pub mod inbox_merge_contract;

pub mod board_contract;
pub mod community_contract;
pub mod compliance_contract;
pub mod designs_contract;
pub mod flow_contract;
pub mod results_contract;
pub mod sales_contract;
pub mod services_contract;
pub mod showcase_contract;

pub mod studio_contract;

pub mod studio_attribution_contract;

pub mod billing_contract;

pub mod platform_payment_contract;

pub mod activation_contract;

mod activation_control;

pub mod platform_access_contract;

pub mod devices_bridge_contract;
pub mod devices_contract;

/// Lead distribution's repository contracts, shared by the fake and PostgreSQL.
pub mod distribution_contract;
/// The mail files' repository contracts, shared by the fake and PostgreSQL.
pub mod mail_files_contract;
pub mod mcp_oauth_contract;
pub mod message_media_contract;
/// Outreach's repository contracts, shared by the fake and PostgreSQL.
pub mod outreach_contract;
pub mod prospects_contract;

/// The ad campaign store's contract, shared by the fake and PostgreSQL.
pub mod ads_contract;
/// The knowledge base's repository contract, shared by the fake and PostgreSQL.
pub mod knowledge_contract;
pub mod posts_reads_contract;
pub mod production_areas_contract;
pub mod social_accounts_contract;
/// The content studio's repository contracts (edit documents, runs, models), shared by the fake
/// and PostgreSQL.
pub mod studio_edit_contract;

/// How a module was made, as its maker says it; `proof` is a test's name, or what was seen.
pub fn making(proof: &str) -> jt_app::ports::showcase::Making {
    use jt_app::ports::showcase::{Decision, Making, Story, TwoReviews};
    Making {
        problem: "Shops lose track of what they promised to whom.".into(),
        decisions: vec![Decision {
            asked: "Who writes in it?".into(),
            decided: "Everybody in the business.".into(),
        }],
        stories: vec![Story {
            wants: "See everything that was written down.".into(),
            proof: proof.into(),
        }],
        out_of_scope: "It sends nothing to customers.".into(),
        review: TwoReviews {
            rules: "No rule was broken; one name was made clearer.".into(),
            request: "Everything that was asked for is there and nothing more.".into(),
        },
        support: "help@acme.example".into(),
        sources: "All of it is our own work.".into(),
    }
}

/// Every question a module's maker answers, answered: what an offer to the store needs.
pub fn maker_answers() -> jt_app::usecases::quality::Answers {
    use jt_app::usecases::quality::{self, Answer, State};
    let one = Answer {
        state: State::Met,
        why: "Tried in our own workspace.".into(),
    };
    quality::makers()
        .map(|q| (q.to_owned(), one.clone()))
        .collect()
}
