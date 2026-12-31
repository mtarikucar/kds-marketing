//! The contract every module carries (owner 2026-12-31: "a module must be able to meet all of
//! these on its own"): the same 22 questions, and for each an answer with its reason. Jeeta's own
//! modules answer all of them here. For a module a business made, Jeeta answers what the closed
//! box and the shared ground settle, and its maker answers the rest ([`MAKERS`]) before it goes
//! into the store.
//!
//! An answer is a statement, not a measurement, so what is missing is said as plainly as what is
//! met, and "met" names the test or the page that shows it (`proof`; an architecture test looks
//! that it is there).

use super::Deps;
use super::modules::{self, ADS, CONTENT, DESIGN, IDEAS, INBOX, MATERIALS, RESULTS, SALES, SOCIAL};
use super::modules::{Blueprint, STRATEGY};
use crate::{ctx::Ctx, error::AppError};
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

const OUTREACH: &str = "outreach";
const CALLS: &str = "calls";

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
    /// The file, from the repository's root, that shows it.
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
    made: Option<Said>,
}

const SEEN: &str = "docs/operations/module-quality.md";
const STUDIO_FAMILY: &[&str] = &[CONTENT, SOCIAL, ADS, MATERIALS, RESULTS, IDEAS];

const QUESTIONS: &[Question] = &[
    Question {
        id: "scalability",
        asks: "Does it have its own share when the load grows?",
        base: partly(
            "Long lists come in pages, but all modules draw on one pool of database connections with no share of their own.",
        ),
        but: &[],
        made: Some(partly(
            "Each run has its own limit, but its records use the database connections all modules share.",
        )),
    },
    Question {
        id: "availability",
        asks: "Does it stay up when another module goes down?",
        base: partly(
            "Taking another module out does not stop it, but all of them run in one program on one server.",
        ),
        but: &[],
        made: Some(partly(
            "Its code runs in a box of its own, but its records and its screen need Jeeta to be up.",
        )),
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
                &[ADS, OUTREACH, CALLS],
                unproven("No real ad, campaign or call has gone through it yet."),
            ),
        ],
        made: None,
    },
    Question {
        id: "performance",
        asks: "Was its answer time measured?",
        base: met("Most answers came in under 0.4 seconds.", SEEN),
        but: &[
            (
                &[SOCIAL],
                partly("Mostly quick, but one check of a planned post took 16.3 seconds."),
            ),
            (
                &[ADS, OUTREACH, CALLS, RESULTS],
                partly("Quick when measured, but only one or two calls were."),
            ),
            (&[DESIGN], unproven("No call was measured in real use.")),
        ],
        made: None,
    },
    Question {
        id: "fault_tolerance",
        asks: "Does its failure stay inside it?",
        base: partly(
            "A job that crashes is caught and the rest go on, but a job that hangs has no time limit.",
        ),
        but: &[],
        made: Some(met(
            "It runs in a closed box with a limit on time and memory.",
            "rust/crates/adapters/jt_own_code/tests/away.rs",
        )),
    },
    Question {
        id: "resilience",
        asks: "What happens when an outside service stops answering?",
        base: met(
            "Its own work needs no outside service.",
            "rust/crates/jt_app/tests/modules.rs",
        ),
        but: &[(
            &[INBOX, SOCIAL, ADS, OUTREACH, CALLS, RESULTS, SALES],
            partly(
                "Every outside call ends after 60 seconds, but a service that is down goes on being tried.",
            ),
        )],
        made: Some(met(
            "When the place a Store module runs in does not answer, it runs in the server's own box.",
            "rust/crates/adapters/jt_own_code/tests/away.rs",
        )),
    },
    Question {
        id: "recoverability",
        asks: "Can it alone go back to an earlier state?",
        base: missing("Only the whole database can be restored."),
        but: &[(
            &[STRATEGY, DESIGN],
            partly(
                "Keeps its earlier versions, but its records as a whole come back only with the whole database.",
            ),
        )],
        made: Some(met(
            "Its last change can be undone, code and records together.",
            "rust/bin/jeeta/tests/own_code.rs",
        )),
    },
    Question {
        id: "durability",
        asks: "Can a record be lost?",
        base: partly(
            "Backed up every day and continuously in between; a copy away from the server is not confirmed.",
        ),
        but: &[],
        made: Some(partly(
            "Its records are in Jeeta's own backup; a copy away from the server is not confirmed.",
        )),
    },
    Question {
        id: "consistency",
        asks: "Can half a change be left behind?",
        base: met(
            "A change is written whole or not at all, and two people cannot overwrite each other.",
            "rust/crates/adapters/jt_pg/tests/repos.rs",
        ),
        but: &[],
        made: Some(unproven(
            "What one run writes was not tried for a run that stops halfway.",
        )),
    },
    Question {
        id: "maintainability",
        asks: "Is it small enough for one person to know?",
        base: met("Its code is its own and of a size to read.", SEEN),
        but: &[
            (
                &[INBOX],
                missing("About 35 thousand lines, 8 thousand of them in one file."),
            ),
            (
                STUDIO_FAMILY,
                partly("Shares one engine of about 26 thousand lines with five other modules."),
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
                    "rust/crates/adapters/jt_pg/tests/designs_repos.rs",
                ),
            ),
            (
                STUDIO_FAMILY,
                missing("Shares its engine and its tables with five other modules."),
            ),
        ],
        made: Some(met(
            "Its code runs alone and its records are kept under its own name.",
            "rust/bin/jeeta/tests/own_code.rs",
        )),
    },
    Question {
        id: "extensibility",
        asks: "Can a business add a field without Jeeta changing?",
        base: partly(
            "A business can add a screen and its own inputs and outputs, but no field to its records.",
        ),
        but: &[],
        made: Some(met(
            "Its maker gives its records the fields they need.",
            "rust/crates/jt_app/tests/topics.rs",
        )),
    },
    Question {
        id: "reusability",
        asks: "Can it be installed a second time in one workspace?",
        base: missing("A workspace holds one of it."),
        but: &[],
        made: Some(missing("A workspace holds one of it.")),
    },
    Question {
        id: "testability",
        asks: "Can it be tried on its own?",
        base: met(
            "Its work is tested with no other module there.",
            "rust/crates/jt_app/tests/modules.rs",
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
        base: missing("All of Jeeta's modules go out together, in one program."),
        but: &[],
        made: Some(met(
            "Each version is its own: it is installed, kept, stopped and undone alone.",
            "rust/bin/jeeta/tests/showcase_code.rs",
        )),
    },
    Question {
        id: "security",
        asks: "Is it kept from other businesses and from who may not use it?",
        base: met(
            "The database keeps businesses apart, and every step asks for its permission. No outside penetration test was done.",
            "rust/crates/adapters/jt_pg/tests/rls.rs",
        ),
        but: &[],
        made: Some(met(
            "It runs in a closed box, sees one business's records and does only what its owner agreed to. No outside penetration test was done.",
            "rust/bin/jeeta/tests/showcase_code.rs",
        )),
    },
    Question {
        id: "observability",
        asks: "Does a failure say it was this module?",
        base: met(
            "Every error, answer time and background job carries the module's name.",
            "rust/crates/jt_archtest/tests/errors_name_their_module.rs",
        ),
        but: &[],
        made: Some(met(
            "Each of its runs is kept with how it ended and why.",
            "rust/bin/jeeta/tests/own_code.rs",
        )),
    },
    Question {
        id: "auditability",
        asks: "Does the record say which module did the work?",
        base: met(
            "Every step in the ledger names who did it, with which tool and in which module.",
            "rust/crates/adapters/jt_mcp/tests/mcp_http.rs",
        ),
        but: &[],
        made: Some(partly(
            "The ledger says a business's own code did it, not which of its modules.",
        )),
    },
    Question {
        id: "portability",
        asks: "Can its records be taken out?",
        base: missing("Its records cannot be taken out as a whole."),
        but: &[],
        made: Some(met(
            "All its records can be read out.",
            "rust/bin/jeeta/tests/showcase_code.rs",
        )),
    },
    Question {
        id: "interoperability",
        asks: "Does it work with other modules and tools?",
        base: met(
            "It gives and takes records by topic, and agents can do every step of its screen.",
            "rust/crates/jt_archtest/tests/twin_parity.rs",
        ),
        but: &[],
        made: Some(met(
            "It gives and takes records by topic, and agents reach its tools.",
            "rust/bin/jeeta/tests/own_code.rs",
        )),
    },
    Question {
        id: "usability",
        asks: "Does the work succeed at the first try?",
        base: unproven("Too little real use to say."),
        but: &[
            (
                &[INBOX, STRATEGY],
                met("Worked daily without refusals that repeat.", SEEN),
            ),
            (
                &[CONTENT],
                missing(
                    "20 of 23 deliveries were refused on 31 December 2026; a refusal now names everything at once, not yet seen in real use.",
                ),
            ),
            (
                &[SOCIAL, MATERIALS],
                partly("Used daily, but some steps are still refused at the first try."),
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

fn answer(q: &Question, b: &Blueprint) -> AnswerOut {
    let jeetas = if b.builtin {
        let own = q.but.iter().find(|(ids, _)| ids.contains(&b.id.as_str()));
        Some(own.map_or(&q.base, |(_, said)| said))
    } else {
        q.made.as_ref()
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

/// The 22 answers of a module, always all of them and in one order.
pub fn answers_of(b: &Blueprint) -> Vec<AnswerOut> {
    QUESTIONS.iter().map(|q| answer(q, b)).collect()
}

pub fn of(b: &Blueprint) -> QualityOut {
    let answers = answers_of(b);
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
    let mut repos = deps.uow.tenant(ctx.workspace_id).await?;
    let registry = modules::load(repos.as_mut()).await?;
    drop(repos);
    let Some(id) = module_id else {
        let here = registry.modules.iter().filter(|m| m.installed);
        return Ok(here.map(|m| of(&m.blueprint)).collect());
    };
    let id = modules::today(id.to_owned());
    let known = registry.modules.into_iter().map(|m| m.blueprint);
    known
        .chain(modules::catalog())
        .find(|b| b.id == id)
        .map(|b| vec![of(&b)])
        .ok_or_else(|| AppError::not_found("no such module"))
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

/// The questions its maker has left open, one problem for each.
pub fn open(answers: &Answers) -> Vec<AppError> {
    let left = QUESTIONS.iter().filter(|q| q.made.is_none());
    left.filter(|q| !answers.contains_key(q.id))
        .map(|q| {
            AppError::validation(
                format!(
                    "answers.{}: {} Answer met, partly, missing or unproven, and why; \"missing\" is no reason to be refused",
                    q.id, q.asks
                ),
                json!({"field":"answers","question":q.id,"asks":q.asks}),
            )
        })
        .collect()
}

/// Every file an answer names as its proof.
pub fn proofs() -> impl Iterator<Item = (&'static str, &'static str)> {
    QUESTIONS.iter().flat_map(|q| {
        let all = std::iter::once(&q.base)
            .chain(q.but.iter().map(|(_, said)| said))
            .chain(q.made.as_ref());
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
            for a in answers_of(&b) {
                assert!(a.state.is_some(), "{} leaves {} open", b.id, a.question);
                assert_eq!(a.by, By::Jeeta);
                assert_eq!(a.state == Some(State::Met), a.proof.is_some());
            }
        }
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
