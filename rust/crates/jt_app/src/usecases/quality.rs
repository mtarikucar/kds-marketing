//! The contract every module carries (owner 2026-12-31: "a module must be able to meet all of
//! these on its own"): the same 22 questions, and for each an answer with its reason. Jeeta's own
//! modules answer all of them here. For a module a business made, Jeeta answers what the closed
//! box and the shared ground settle, and its maker answers the rest ([`makers`]) before it goes
//! into the store.
//!
//! An answer is a statement, not a measurement, so what is missing is said as plainly as what is
//! met, and "met" names the test or the page that shows it (`proof`; an architecture test looks
//! that it is there).

use super::Deps;
use super::modules::{self, ADS, CALLS, CONTENT, DESIGN, IDEAS, INBOX, MATERIALS, OUTREACH};
use super::modules::{Blueprint, PROSPECTS, RESULTS, SALES, SOCIAL, STRATEGY};
use crate::{ctx::Ctx, error::AppError};
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

/// How a question is answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Met,
    Partly,
    Missing,
    /// Built, but nobody has seen it in real use.
    Unproven,
}

/// What a module's maker answers to one question.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub state: State,
    /// Why, in a sentence or two: how it was tried, or what is missing.
    pub why: String,
}

/// A maker's answers by question.
pub type Answers = BTreeMap<String, Answer>;

pub const MAX_WHY: usize = 300;

struct Said {
    state: State,
    why: &'static str,
    /// What shows it: a file from the repository's root, `#`, and the test or the heading in it.
    proof: Option<&'static str>,
}

const fn met(why: &'static str, proof: &'static str) -> Said {
    Said {
        state: State::Met,
        why,
        proof: Some(proof),
    }
}
const fn partly(why: &'static str) -> Said {
    said(State::Partly, why)
}
const fn missing(why: &'static str) -> Said {
    said(State::Missing, why)
}
const fn unproven(why: &'static str) -> Said {
    said(State::Unproven, why)
}
const fn said(state: State, why: &'static str) -> Said {
    Said {
        state,
        why,
        proof: None,
    }
}

struct Question {
    id: &'static str,
    asks: &'static str,
    /// The answer of every module of Jeeta that `but` does not name.
    base: Said,
    but: &'static [(&'static [&'static str], Said)],
    /// Jeeta's answer for a module a business made; `None` leaves it to its maker.
    made: Option<Made>,
}

/// A business's module runs code of its own, or is steps an agent works and records Jeeta keeps.
struct Made {
    code: Said,
    steps: Said,
}
const fn made(code: Said, steps: Said) -> Option<Made> {
    Some(Made { code, steps })
}

const SEEN: &str = "docs/operations/module-quality.md#Seen in real use";
const MEASURED: &str = "docs/operations/module-quality.md#Measured";
const LOAD: &str = "docs/operations/module-quality.md#Under load";
const SIZE: &str = "docs/operations/module-quality.md#Size";
const ROLLED_BACK: &str = "rust/crates/adapters/jt_pg/tests/repos.rs#uow_tenant_commit_persists_and_rollback_on_drop_discards";
const APART: &str = "rust/crates/adapters/jt_pg/tests/rls.rs#tenant_tx_sees_only_its_workspace";
const COPIES: &str = "rust/crates/adapters/jt_mcp/tests/copies_mcp.rs#no_copy_of_any_module_sees_another_or_the_module";
const BY_TOPIC: &str =
    "rust/crates/jt_app/tests/topics.rs#a_topic_of_a_type_is_another_channel_with_the_same_fields";
const PUT_BACK: &str = "rust/crates/adapters/jt_pg/tests/records.rs#a_change_goes_back_what_went_on_stays_and_the_whole_can_be_undone";
const READ_OUT: &str = "rust/crates/adapters/jt_pg/tests/records.rs#a_module_is_read_out_page_by_page_without_its_keys";
const OWN_READ_OUT: &str =
    "rust/bin/jeeta/tests/own_code.rs#what_a_module_of_the_business_keeps_is_read_out";
const STUDIO_FAMILY: &[&str] = &[CONTENT, SOCIAL, ADS, MATERIALS, RESULTS, IDEAS];

const QUESTIONS: &[Question] = &[
    Question {
        id: "scalability",
        asks: "Does it have its own share when the load grows?",
        base: partly(
            "It has its own share of the database connections, so one overloaded module does not hold it up, but several at once still can. It was tried under load with few records of its own.",
        ),
        but: &[
            (
                &[INBOX, CONTENT, IDEAS, PROSPECTS],
                met(
                    "It has its own share of the database connections, and with 100 agents at work in all modules at once 95% of its answers came within 0.6 seconds on a test machine.",
                    LOAD,
                ),
            ),
            (
                &[SALES],
                partly(
                    "It has its own share of the database connections, but orders are opened one after another: with 100 agents at work at once opening one took 1.5 seconds on a test machine.",
                ),
            ),
        ],
        made: made(
            partly(
                "Each run has its own limit, but the modules a business made have one share of the database connections together.",
            ),
            partly(
                "Its records come in pages, but the modules a business made have one share of the database connections together.",
            ),
        ),
    },
    Question {
        id: "availability",
        asks: "Does it stay up when another module goes down?",
        base: partly(
            "Taking another module out does not stop it, but all of them run in one program on one server.",
        ),
        but: &[],
        made: made(
            partly(
                "Its code runs in a box of its own, but its records and its screen need Jeeta to be up.",
            ),
            partly(
                "Taking another module out does not stop it, but its records need Jeeta to be up.",
            ),
        ),
    },
    Question {
        id: "reliability",
        asks: "Was it seen working in real use?",
        base: met("Worked on its own in a live workspace.", SEEN),
        but: &[
            (
                &[SALES],
                met("Orders are opened, moved and paid in daily use.", SEEN),
            ),
            (
                &[INBOX, SOCIAL],
                partly("Works live together with other modules; not shown there on its own."),
            ),
            (
                &[ADS],
                met(
                    "A real ad was planned, reviewed, run and read to its end here.",
                    SEEN,
                ),
            ),
            (
                &[OUTREACH],
                partly(
                    "One real campaign, to our own mailbox, was accepted by the mail server, but its arrival was not seen; none has gone to other businesses yet.",
                ),
            ),
            (
                &[CALLS],
                unproven("No real call has been answered through it yet."),
            ),
        ],
        made: None,
    },
    Question {
        id: "performance",
        asks: "Was its answer time measured?",
        base: met("Most answers came in under 0.4 seconds.", MEASURED),
        but: &[
            (
                &[ADS, OUTREACH, CALLS, RESULTS],
                partly("Under 0.3 seconds when measured, but only 10 to 15 calls were."),
            ),
            (
                &[DESIGN],
                partly("Under 0.1 seconds when measured, but only a few calls were."),
            ),
        ],
        made: None,
    },
    Question {
        id: "fault_tolerance",
        asks: "Does its failure stay inside it?",
        base: met(
            "A job of it that crashes or hangs is stopped, and the other modules go on.",
            "rust/bin/jeeta/src/scheduler.rs#a_run_that_hangs_is_stopped_its_lock_given_back_and_the_job_runs_again",
        ),
        but: &[],
        made: made(
            met(
                "It runs in a closed box with a limit on time and memory.",
                "rust/crates/adapters/jt_own_code/tests/away.rs#code_that_is_late_is_stopped_and_never_brought_here",
            ),
            partly(
                "It runs no code in Jeeta; what its agent does wrong is refused, but has no limit of its own.",
            ),
        ),
    },
    Question {
        id: "resilience",
        asks: "What happens when an outside service stops answering?",
        base: met(
            "Whoever calls hears at once that nothing was sent, and Jeeta tries the service again by itself.",
            "rust/crates/adapters/jt_outbound/tests/egress.rs#a_host_that_does_not_answer_is_left_alone_and_nothing_is_sent",
        ),
        but: &[
            (
                &[STRATEGY, DESIGN],
                met(
                    "Its own work needs no outside service.",
                    "rust/crates/jt_app/tests/modules.rs#strategy never waits for a capability",
                ),
            ),
            (
                &[INBOX, OUTREACH],
                partly(
                    "A service that is down is left alone and tried again, but a mail server that is down is tried at every round.",
                ),
            ),
        ],
        made: made(
            partly(
                "When the place a Store module runs in does not answer, it runs on Jeeta's own server; what it calls outside is its maker's.",
            ),
            partly("Its work waits when its agent stops, and nothing takes over."),
        ),
    },
    Question {
        id: "recoverability",
        asks: "Can it alone go back to an earlier state?",
        base: partly(
            "What people wrote and set here goes back alone to an earlier day, up to 30 days; what was sent, paid or said stays as it happened.",
        ),
        but: &[
            (
                &[STRATEGY, IDEAS, DESIGN],
                met(
                    "It goes back alone to an earlier day, up to 30 days, after showing what will change, and that can be undone.",
                    PUT_BACK,
                ),
            ),
            (
                &[ADS],
                partly(
                    "The tax rate and the bills written here go back alone to an earlier day, up to 30 days; campaigns, budgets and what was spent stay as the platform has them.",
                ),
            ),
            (
                &[CALLS],
                partly(
                    "What is said, outcomes, scenarios, queues, scorecard and who takes calls go back alone to an earlier day, up to 30 days; calls made, permissions, limits and what must be announced stay.",
                ),
            ),
            (
                &[PROSPECTS],
                partly(
                    "Notes, labels, size and signals of businesses go back alone to an earlier day, up to 30 days; their names, contacts and research, and who may be contacted, stay.",
                ),
            ),
        ],
        made: made(
            partly("Its last change can be undone, but its records stay as they are."),
            missing("Only the whole database can be restored."),
        ),
    },
    Question {
        id: "durability",
        asks: "Can a record be lost?",
        base: partly(
            "Backed up every day and continuously in between; a copy away from the server is not confirmed.",
        ),
        but: &[],
        made: made(
            partly(
                "Its records are in Jeeta's own backup; a copy away from the server is not confirmed.",
            ),
            partly(
                "Its records are in Jeeta's own backup; a copy away from the server is not confirmed.",
            ),
        ),
    },
    Question {
        id: "consistency",
        asks: "Can half a change be left behind?",
        base: met("A change is written whole or not at all.", ROLLED_BACK),
        but: &[],
        made: made(
            unproven("What one run writes was not tried for a run that stops halfway."),
            met("A change is written whole or not at all.", ROLLED_BACK),
        ),
    },
    Question {
        id: "maintainability",
        asks: "Is it small enough for one person to know?",
        base: met("Its code is its own and of a size to read.", SIZE),
        but: &[
            (
                &[INBOX],
                partly(
                    "Its code is its own and no file of its use cases is over 2 thousand lines, but they are about 37 thousand lines.",
                ),
            ),
            (
                &[CONTENT],
                partly("Its code is its own, but about 20 thousand lines."),
            ),
            (
                &[SOCIAL, ADS],
                partly("Its code is its own, but more than 10 thousand lines."),
            ),
        ],
        made: None,
    },
    Question {
        id: "modularity",
        asks: "Are its code and its tables its own?",
        base: partly("Its code is its own; its tables point at those of other modules."),
        but: &[
            (
                &[DESIGN],
                met(
                    "Its code and its tables are its own.",
                    "rust/crates/adapters/jt_pg/tests/designs_repos.rs#parts_versions_files_and_work_orders",
                ),
            ),
            (
                STUDIO_FAMILY,
                partly(
                    "Its code is its own, and a new link into another module's fails a test; its tables are still shared with five other modules.",
                ),
            ),
        ],
        made: made(
            met(
                "Its code runs alone and its records are kept under its own name.",
                "rust/crates/adapters/jt_own_code/tests/away.rs#a_module_at_two_businesses_and_its_seller_shares_nothing",
            ),
            partly("It has no code; its records stand in topics other modules can use too."),
        ),
    },
    Question {
        id: "extensibility",
        asks: "Can a business add a field without Jeeta changing?",
        base: met(
            "A business adds its own fields to its records; both people and agents fill them.",
            "rust/crates/jt_app/tests/own_fields.rs#a_business_adds_a_field_to_any_modules_record_and_fills_it",
        ),
        but: &[],
        made: made(
            met(
                "Its maker gives its records the fields they need.",
                "rust/crates/jt_app/tests/topics.rs#a_type_changes_only_by_addition",
            ),
            met(
                "Its maker gives its records the fields they need.",
                "rust/crates/jt_app/tests/topics.rs#a_type_changes_only_by_addition",
            ),
        ),
    },
    Question {
        id: "reusability",
        asks: "Can it be installed any number of times in one workspace, each apart?",
        base: met(
            "Can be installed any number of times, each with its own records, people and rules.",
            COPIES,
        ),
        but: &[],
        made: made(
            missing("A module with code of its own is installed once."),
            met(
                "Can be installed any number of times, each with its own records.",
                COPIES,
            ),
        ),
    },
    Question {
        id: "testability",
        asks: "Can it be tried on its own?",
        base: met(
            "Was tried on its own in a live workspace, with no other module there.",
            SEEN,
        ),
        but: &[(
            &[INBOX, SOCIAL, ADS, OUTREACH, CALLS],
            partly("Has its own tests, but a real trial needs an outside account."),
        )],
        made: None,
    },
    Question {
        id: "deployability",
        asks: "Can it be released and taken back alone?",
        base: partly(
            "A change to what it does can be a version of its own, taken back here alone, but none is yet. The program goes out whole.",
        ),
        but: &[(
            &[CONTENT],
            met(
                "Its version 2 can be taken back alone, in one business or everywhere. What changed before that cannot.",
                "rust/crates/jt_app/tests/content_areas.rs#the_studio_goes_back_to_the_version_before_alone",
            ),
        )],
        made: made(
            met(
                "Each version arrives alone and can be undone alone.",
                "rust/bin/jeeta/tests/showcase_code.rs#a_newer_version_that_may_do_no_more_arrives_by_itself_and_can_be_undone",
            ),
            partly("Each version arrives alone, but an earlier one cannot be put back."),
        ),
    },
    Question {
        id: "security",
        asks: "Is it kept from other businesses and from who may not use it?",
        base: met(
            "The database keeps businesses apart, and every step asks for its permission. No outside penetration test was done.",
            APART,
        ),
        but: &[],
        made: made(
            met(
                "It runs in a closed box, sees one business's records and does only what its owner agreed to. No outside penetration test was done.",
                "rust/bin/jeeta/tests/showcase_code.rs#a_version_that_may_do_more_waits_for_the_owner",
            ),
            met(
                "The database keeps businesses apart, and every step asks for its permission. No outside penetration test was done.",
                APART,
            ),
        ),
    },
    Question {
        id: "observability",
        asks: "Does a failure say it was this module?",
        base: met(
            "Every error Jeeta reports carries the module's name.",
            "rust/crates/jt_archtest/tests/errors_name_their_module.rs#every_error_that_ships_names_its_module",
        ),
        but: &[],
        made: made(
            met(
                "What it does wrong is told as its own.",
                "rust/crates/adapters/jt_own_code/tests/away.rs#a_fault_of_the_code_is_told_and_not_tried_here_again",
            ),
            partly(
                "It runs no code in Jeeta; what its agent was refused stands in the ledger, not under its name.",
            ),
        ),
    },
    Question {
        id: "auditability",
        asks: "Does the record say which module did the work?",
        base: met(
            "Every line of the ledger names the module whose work it was and who did it: a person, an agent or Jeeta.",
            "rust/crates/jt_app/tests/ledger.rs#every_line_names_the_module_whoever_did_it",
        ),
        but: &[],
        made: made(
            partly("The ledger says a business's own code did it, not which of its modules."),
            partly("The ledger names the agent and the tool, not always the module it worked for."),
        ),
    },
    Question {
        id: "portability",
        asks: "Can its records be taken out?",
        base: met(
            "All its records can be read out, page by page or as one file; its pictures and videos are named there and downloaded one by one.",
            READ_OUT,
        ),
        but: &[],
        made: made(
            met(
                "All its records can be read out, page by page or as one file.",
                OWN_READ_OUT,
            ),
            partly("Its records can be read by topic, but not taken out as a whole."),
        ),
    },
    Question {
        id: "interoperability",
        asks: "Does it work with other modules and tools?",
        base: met(
            "It gives and takes records by topic, and agents can do every step of its screen.",
            "rust/crates/jt_archtest/tests/twin_parity.rs#panel_mcp_consumer_effect_parity",
        ),
        but: &[],
        made: made(
            met(
                "It gives and takes records by topic.",
                "rust/bin/jeeta/tests/own_code.rs#it_works_on_a_topic_added_to_it_and_not_past_a_line_taken_off",
            ),
            met("It gives and takes records by topic.", BY_TOPIC),
        ),
    },
    Question {
        id: "usability",
        asks: "Does the work succeed at the first try?",
        base: partly(
            "Every step of a trial in a live workspace worked at the first try, but there is too little daily use to say more.",
        ),
        but: &[
            (
                &[STRATEGY, PROSPECTS],
                met("In five days of use no change was refused.", MEASURED),
            ),
            (
                &[INBOX],
                partly("Used daily; about one change in six is refused at first."),
            ),
            (
                &[CONTENT],
                partly(
                    "Most deliveries of December were refused at first. Since a refusal names everything at once, two were tried live: one went in at the second try, one at the first.",
                ),
            ),
            (
                &[MATERIALS],
                partly("Used daily; about one change in ten is refused at first."),
            ),
            (
                &[IDEAS],
                partly(
                    "Every step of a live trial worked at the first try, but in daily use 3 of 15 changes were refused.",
                ),
            ),
            (
                &[ADS],
                partly(
                    "The first real campaign needed several tries and the next was built at once, but the one change of the last five days measured was refused.",
                ),
            ),
            (
                &[OUTREACH],
                partly(
                    "One real campaign was written and sent without a refusal, but the one change of the five days before was refused.",
                ),
            ),
            (&[CALLS], unproven("Too little real use to say.")),
            (
                &[SOCIAL],
                partly(
                    "Used daily, but the check of a planned post is often refused at the first try.",
                ),
            ),
        ],
        made: None,
    },
    Question {
        id: "accessibility",
        asks: "Can everybody use its screens?",
        base: partly(
            "Keyboard, labels and contrast are tested; not tried with a screen reader or by a person on a phone.",
        ),
        but: &[],
        made: None,
    },
];

/// The questions a module's maker answers.
pub fn makers() -> impl Iterator<Item = &'static str> {
    QUESTIONS.iter().filter(|q| q.made.is_none()).map(|q| q.id)
}

/// Whose word an answer is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    Jeeta,
    Maker,
}

#[derive(Clone, Debug, Serialize)]
pub struct AnswerOut {
    pub question: &'static str,
    pub asks: &'static str,
    /// `null` while its maker has not answered.
    pub state: Option<State>,
    pub why: Option<String>,
    pub by: By,
    /// Where Jeeta's code shows a "met".
    pub proof: Option<&'static str>,
}

#[derive(Clone, Debug, Serialize)]
pub struct QualityOut {
    pub module_id: String,
    pub name: String,
    /// How many of the questions it meets.
    pub met: usize,
    pub answers: Vec<AnswerOut>,
}

fn answer(q: &Question, b: &Blueprint, runs_code: bool) -> AnswerOut {
    let jeetas = if b.builtin {
        let own = q.but.iter().find(|(ids, _)| ids.contains(&b.id.as_str()));
        Some(own.map_or(&q.base, |(_, said)| said))
    } else {
        let made = q.made.as_ref();
        made.map(|m| if runs_code { &m.code } else { &m.steps })
    };
    let (state, why, by, proof) = match jeetas {
        Some(said) => (
            Some(said.state),
            Some(said.why.to_owned()),
            By::Jeeta,
            said.proof,
        ),
        None => {
            let theirs = b.answers.get(q.id);
            (
                theirs.map(|a| a.state),
                theirs.map(|a| a.why.clone()),
                By::Maker,
                None,
            )
        }
    };
    AnswerOut {
        question: q.id,
        asks: q.asks,
        state,
        why,
        by,
        proof,
    }
}

/// The 22 answers of a module, always all of them and in one order. `runs_code`: a business made
/// it, and it runs code of its own.
pub fn answers_of(b: &Blueprint, runs_code: bool) -> Vec<AnswerOut> {
    QUESTIONS.iter().map(|q| answer(q, b, runs_code)).collect()
}

fn of(b: &Blueprint, runs_code: bool) -> QualityOut {
    let answers = answers_of(b, runs_code);
    QualityOut {
        module_id: b.id.clone(),
        name: b.name.clone(),
        met: answers
            .iter()
            .filter(|a| a.state == Some(State::Met))
            .count(),
        answers,
    }
}

/// How the modules here answer: every installed one, or `module_id` alone.
pub async fn read(
    deps: &Deps,
    ctx: &Ctx,
    module_id: Option<&str>,
) -> Result<Vec<QualityOut>, AppError> {
    ctx.require(Permission::WorkspaceRead)?;
    let held = deps.own_code.held(ctx.workspace_id).await?.modules;
    let runs_code = |b: &Blueprint| held.iter().any(|m| m.key == b.id);
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let registry = modules::load(repos.as_mut()).await?;
    let mut asked: Vec<Blueprint> = match module_id {
        None => {
            let here = registry.modules.into_iter().filter(|m| m.installed);
            here.map(|m| m.blueprint).collect()
        }
        Some(id) => {
            let id = modules::today(id.to_owned());
            let known = registry.modules.into_iter().map(|m| m.blueprint);
            let one = known.chain(modules::catalog()).find(|b| b.id == id);
            vec![one.ok_or_else(|| {
                AppError::not_found("no such module here; the module list names those there are")
            })?]
        }
    };
    // Code that came from the store stands here under its own name; what its maker said of it is
    // with the version that was taken.
    let takings = repos.showcase().takings().await?;
    for b in asked
        .iter_mut()
        .filter(|b| !b.builtin && b.answers.is_empty())
    {
        if let Some(t) = takings.iter().find(|t| !t.ended && t.module_id == b.id)
            && let Some(v) = repos.showcase().version(t.offer_id, t.version).await?
        {
            b.answers = v.package.blueprint.answers;
        }
    }
    Ok(asked.iter().map(|b| of(b, runs_code(b))).collect())
}

/// What is wrong with `answers` as they were given, each on its own.
pub fn problems(answers: &Answers) -> Vec<AppError> {
    let mut found = Vec::new();
    for (question, answer) in answers {
        let refuse = |message: String| {
            AppError::validation(message, json!({"field":"answers","question":question}))
        };
        if !makers().any(|q| q == question) {
            found.push(refuse(format!(
                "answers: {question} is not a question its maker answers; those are {}",
                makers().collect::<Vec<_>>().join(", ")
            )));
        } else if answer.why.trim().is_empty() || answer.why.chars().count() > MAX_WHY {
            found.push(refuse(format!(
                "answers.{question}.why: say why in 1 to {MAX_WHY} characters"
            )));
        }
    }
    found
}

/// Every file an answer names as its proof.
pub fn proofs() -> impl Iterator<Item = (&'static str, &'static str)> {
    QUESTIONS.iter().flat_map(|q| {
        let all = std::iter::once(&q.base)
            .chain(q.but.iter().map(|(_, said)| said))
            .chain(q.made.iter().flat_map(|m| [&m.code, &m.steps]));
        all.filter_map(|said| Some((q.id, said.proof?)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_module_answers_the_same_22_questions() {
        let ids: BTreeSet<_> = QUESTIONS.iter().map(|q| q.id).collect();
        assert_eq!((ids.len(), QUESTIONS.len()), (22, 22));
        for b in modules::catalog() {
            for a in answers_of(&b, false) {
                assert!(a.state.is_some(), "{} leaves {} open", b.id, a.question);
                assert_eq!(a.by, By::Jeeta);
                assert_eq!(a.state == Some(State::Met), a.proof.is_some());
            }
        }
    }

    #[test]
    fn a_module_that_runs_code_says_it_is_installed_once() {
        let mut made = modules::catalog().remove(0);
        made.builtin = false;
        let said = |runs_code| {
            let all = answers_of(&made, runs_code);
            all.iter()
                .find(|a| a.question == "reusability")
                .unwrap()
                .state
        };
        assert_eq!(said(true), Some(State::Missing));
        assert_eq!(said(false), Some(State::Met));
    }

    /// A new module of Jeeta answers for itself: it must not inherit "seen in real use".
    #[test]
    fn no_module_of_jeeta_is_answered_for_by_accident() {
        let answered: BTreeSet<&str> = [
            INBOX,
            STRATEGY,
            CONTENT,
            SOCIAL,
            ADS,
            MATERIALS,
            "prospects",
            OUTREACH,
            CALLS,
            DESIGN,
            RESULTS,
            IDEAS,
            SALES,
        ]
        .into();
        let here: BTreeSet<String> = modules::catalog().into_iter().map(|b| b.id).collect();
        let here: BTreeSet<&str> = here.iter().map(String::as_str).collect();
        assert_eq!(
            here, answered,
            "go through QUESTIONS for the module that was added, then name it here"
        );
        for q in QUESTIONS {
            for id in q.but.iter().flat_map(|(ids, _)| *ids) {
                assert!(here.contains(id), "{}: {id} is no module", q.id);
            }
        }
    }
}
