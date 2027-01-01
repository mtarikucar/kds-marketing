//! The automatic inspection every module passes before the showcase's reviewer sees it (owner
//! 2027-01-01: whoever comes along does not put a module straight on sale). It holds a module
//! against four sets of criteria: the 22 questions every module answers, the way of working, the
//! architecture (a module stands alone and meets others through topics), and what a software
//! product is measured by elsewhere (ISO/IEC 25010, the quality levels of ROS 2, and the reviews of
//! other stores).
//!
//! It is the same for everybody and asks nobody: what a machine can settle either passes or fails,
//! what it can only see goes to the reviewer ([`Verdict::Look`]), and a limit that is Jeeta's own
//! is said as such ([`Verdict::Jeetas`]). A failure keeps the module from being sent or listed.

use std::collections::BTreeSet;

use serde_json::json;
use time::{Duration, OffsetDateTime};

use jt_tenancy::WorkspaceId;

use super::modules::Blueprint;
use super::quality::{self, By, State};
use super::showcase_scan::{self, Why, mark_up, words_of};
use super::topics::TOPICS;
use super::{Deps, formats, own_code};
use crate::catalog::{self, Risk};
use crate::error::{AppError, ErrorCode};
use crate::ports::own_code::{Code, ModuleInfo, Reach, Weighed};
use crate::ports::showcase::{Check, Criteria, Inspection, Making, Package, PackedCode, Verdict};

/// The number of the rules below. Whoever adds a rule or makes one stricter raises it: what waits
/// for the reviewer or is listed is then inspected again by itself.
pub const RULES: u32 = 1;

/// The fewest characters that say something.
const SAYS: usize = 15;
const SAYS_MORE: usize = 30;
/// The most characters one field of how it was made may have, and the most lines of a list.
const MOST: usize = 600;
const MOST_LINES: usize = 40;
/// A module longer than this is too much for one person to read at once.
const LINES: usize = 2_000;
/// A test slower than this says that the module is slow.
const SLOW_MS: u64 = 1_000;
/// Over how long a module's own records show that it is used.
const USED_FOR: Duration = Duration::days(365);
/// How many of one finding are told.
const TOLD: usize = 10;

/// A module to inspect.
pub struct Subject<'a> {
    /// The business that made it.
    pub made_by: WorkspaceId,
    pub title: &'a str,
    pub summary: &'a str,
    pub note: &'a str,
    pub package: &'a Package,
    /// The version businesses have now.
    pub before: Option<&'a Package>,
}

/// What one check finds, until its verdict is the gravest of it.
#[derive(Default)]
struct Found(Vec<(Verdict, String)>);

impl Found {
    fn fail(&mut self, what: impl Into<String>) {
        self.0.push((Verdict::Failed, what.into()));
    }
    fn look(&mut self, what: impl Into<String>) {
        self.0.push((Verdict::Look, what.into()));
    }
    fn needs(&mut self, holds: bool, what: &str) {
        if !holds {
            self.fail(what);
        }
    }
}

#[derive(Default)]
struct Sheet(Vec<Check>);

impl Sheet {
    fn add(&mut self, criteria: Criteria, id: &str, asks: &str, found: Found) {
        let verdict = found.0.iter().map(|(v, _)| *v).max();
        self.0.push(Check {
            id: id.to_owned(),
            criteria,
            asks: asks.to_owned(),
            verdict: verdict.unwrap_or(Verdict::Passed),
            found: found.0.into_iter().map(|(_, what)| what).collect(),
        });
    }
    fn done(self, now: OffsetDateTime) -> Inspection {
        Inspection {
            rules: RULES,
            at: now,
            passed: self.0.iter().all(|c| c.verdict != Verdict::Failed),
            checks: self.0,
        }
    }
}

impl Inspection {
    /// Whether the reviewer may list what this was made of.
    pub fn stands(&self) -> bool {
        self.passed && self.rules == RULES
    }

    /// Every failure as a problem its maker can put right.
    pub fn refusals(&self) -> Vec<AppError> {
        let failed = self.checks.iter().filter(|c| c.verdict == Verdict::Failed);
        failed
            .map(|c| {
                let message = format!("{} {}", c.asks, c.found.join("; "));
                if c.criteria == Criteria::Standards {
                    let details = json!({
                        "field": "answers", "question": c.id, "asks": c.asks, "reason": "inspection",
                        "check": c.id,
                    });
                    return AppError::validation(message, details);
                }
                AppError {
                    code: ErrorCode::Conflict,
                    message,
                    details: json!({ "reason": "inspection", "check": c.id }),
                }
            })
            .collect()
    }
}

/// Holds a module a business made against every criterion. Errors only when it could not be looked
/// at, never for what is wrong with it.
pub async fn inspect(
    deps: &Deps,
    of: Subject<'_>,
    now: OffsetDateTime,
) -> Result<Inspection, AppError> {
    let b = &of.package.blueprint;
    let mut sheet = Sheet::default();
    standards(&mut sheet, b, of.package.code.is_some());
    let opened = match &of.package.code {
        Some(code) => open(deps, &b.id, code, &mut sheet).await?,
        None => None,
    };
    let (info, weighed) = opened.unzip();
    method(&mut sheet, of.package, weighed.as_ref());
    architecture(&mut sheet, &of, info.as_ref(), weighed.as_ref());
    words(&mut sheet, &of, info.as_ref());
    newer(deps, &mut sheet, &of, info.as_ref()).await?;
    may_do(&mut sheet, b, of.package.code.as_ref());
    if let Some(code) = &of.package.code {
        code_itself(&mut sheet, code, info.as_ref(), weighed.as_ref());
    }
    in_use(deps, &mut sheet, &of, now).await?;
    Ok(sheet.done(now))
}

/// Holds one of Jeeta's own modules against the criteria that apply to it. It is not sold, so a
/// failure stops nothing; it says what is left to do.
pub fn inspect_own(b: &Blueprint, now: OffsetDateTime) -> Inspection {
    let mut sheet = Sheet::default();
    standards(&mut sheet, b, false);
    let mut made = Found::default();
    made.look(
        "Jeeta's own: every change since 27 December 2026 was made this way in its repository, \
         what is older was not",
    );
    sheet.add(
        Criteria::Method,
        "way_of_working",
        "Was it settled, specified, tested first and reviewed?",
        made,
    );
    let package = Package {
        blueprint: b.clone(),
        code: None,
        making: None,
    };
    let of = Subject {
        made_by: WorkspaceId(uuid::Uuid::nil()),
        title: &b.name,
        summary: &b.description,
        note: "",
        package: &package,
        before: None,
    };
    architecture(&mut sheet, &of, None, None);
    words(&mut sheet, &of, None);
    may_do(&mut sheet, b, None);
    sheet.done(now)
}

// ---- the 22 questions ----

fn standards(sheet: &mut Sheet, b: &Blueprint, runs_code: bool) {
    for a in quality::answers_of(b, runs_code) {
        let why = a.why.unwrap_or_default();
        let verdict = match (a.state, a.by) {
            (Some(State::Met), _) => Verdict::Passed,
            (Some(_), By::Jeeta) if !b.builtin => Verdict::Jeetas,
            (Some(State::Partly), _) => Verdict::Look,
            _ => Verdict::Failed,
        };
        let said = match a.state {
            Some(_) => why,
            None => "answer met or partly, and why".into(),
        };
        let said = match a.state {
            Some(State::Missing | State::Unproven) if a.by == By::Maker => {
                format!("{said} (its maker says it is not met; meet it first)")
            }
            _ => said,
        };
        sheet.0.push(Check {
            id: a.question.to_owned(),
            criteria: Criteria::Standards,
            asks: a.asks.to_owned(),
            verdict,
            found: vec![said],
        });
    }
}

// ---- opening it ----

/// What the code says of itself and what its tests are worth; `None` when it does not open.
async fn open(
    deps: &Deps,
    key: &str,
    packed: &PackedCode,
    sheet: &mut Sheet,
) -> Result<Option<(ModuleInfo, Weighed)>, AppError> {
    let code = alone(key, packed);
    let mut problems = Vec::new();
    let info = AppError::aside(&mut problems, deps.own_code.examine(&code).await)?;
    let weighed = match &info {
        Some(_) => AppError::aside(&mut problems, deps.own_code.weigh(&code).await)?,
        None => None,
    };
    let mut found = Found::default();
    for p in problems {
        found.fail(p.message);
    }
    sheet.add(
        Criteria::Product,
        "opens",
        "Does it open alone, with every test holding?",
        found,
    );
    Ok(info.zip(weighed))
}

fn alone(key: &str, packed: &PackedCode) -> Code {
    Code {
        key: key.to_owned(),
        code: packed.code.clone(),
        tests: packed.tests.clone(),
        from: None,
        apart: None,
        base: None,
        stays: packed.health_records,
    }
}

// ---- the way of working ----

fn says(text: &str, least: usize) -> bool {
    (least..=MOST).contains(&text.trim().chars().count())
}

fn method(sheet: &mut Sheet, package: &Package, weighed: Option<&Weighed>) {
    let none = Making::default();
    let m = package.making.as_ref().unwrap_or(&none);
    let add = |sheet: &mut Sheet, id, asks, found| sheet.add(Criteria::Method, id, asks, found);

    let mut settled = Found::default();
    settled.needs(
        says(&m.problem, SAYS_MORE),
        "making.problem: say whose problem it solves and which, in 30 to 600 characters",
    );
    let decided = |d: &crate::ports::showcase::Decision| says(&d.asked, 5) && says(&d.decided, 2);
    settled.needs(
        (1..=MOST_LINES).contains(&m.decisions.len()) && m.decisions.iter().all(decided),
        "making.decisions: the questions settled before the work began, each with asked and decided",
    );
    add(
        sheet,
        "settled",
        "Were the open questions settled before the work?",
        settled,
    );

    let mut specified = Found::default();
    specified.needs(
        (1..=MOST_LINES).contains(&m.stories.len())
            && m.stories.iter().all(|s| says(&s.wants, SAYS)),
        "making.stories: what somebody can do with it, one by one, each with its proof",
    );
    specified.needs(
        says(&m.out_of_scope, 5),
        "making.out_of_scope: say what it does not do",
    );
    add(
        sheet,
        "specified",
        "Is it written down what it does and what it does not?",
        specified,
    );

    let mut proven = Found::default();
    for s in &m.stories {
        match weighed {
            Some(w) if !w.tests.iter().any(|t| t == s.proof.trim()) => proven.fail(format!(
                "no test is called \"{}\": name the test that shows \"{}\"",
                s.proof, s.wants
            )),
            Some(_) => {}
            None if package.code.is_some() => {}
            None if !says(&s.proof, SAYS) => {
                proven.fail(format!("say what was seen when \"{}\" was tried", s.wants))
            }
            None => proven.look(format!("{}: {}", s.wants, s.proof)),
        }
    }
    proven.needs(!m.stories.is_empty(), "there is no story to prove");
    add(sheet, "proven", "Does something show each of them?", proven);

    if let Some(w) = weighed {
        let mut noticed = Found::default();
        for part in &w.unnoticed {
            noticed.fail(format!(
                "{part} can be left out and every test still holds: write a test that fails without it"
            ));
        }
        for part in &w.untried {
            noticed.look(format!("there was no time to try the tests without {part}"));
        }
        add(
            sheet,
            "tests_notice",
            "Does a test fail when a part of it is left out?",
            noticed,
        );
    }

    let mut reviewed = Found::default();
    reviewed.needs(
        says(&m.review.rules, SAYS_MORE) && says(&m.review.request, SAYS_MORE),
        "making.review: what the review against the rules found, and the one against the request, \
         and what became of it; 30 to 600 characters each",
    );
    reviewed.needs(
        m.review.rules.is_empty() || m.review.rules.trim() != m.review.request.trim(),
        "making.review: the two reviews look at different things and say different things",
    );
    add(
        sheet,
        "reviewed",
        "Was it reviewed against the rules and against the request?",
        reviewed,
    );

    let mut others = Found::default();
    others.needs(
        says(&m.sources, 4),
        "making.sources: name what others wrote and its licence, or say that nothing was",
    );
    sheet.add(
        Criteria::Product,
        "sources",
        "May everything in it be sold?",
        others,
    );
    let mut support = Found::default();
    support.needs(
        says(&m.support, 5),
        "making.support: say how whoever takes it reaches you; they read it",
    );
    sheet.add(
        Criteria::Product,
        "support",
        "Can whoever takes it reach its maker?",
        support,
    );
}

// ---- the architecture ----

fn architecture(
    sheet: &mut Sheet,
    of: &Subject<'_>,
    info: Option<&ModuleInfo>,
    weighed: Option<&Weighed>,
) {
    let b = &of.package.blueprint;
    let add =
        |sheet: &mut Sheet, id, asks, found| sheet.add(Criteria::Architecture, id, asks, found);

    let mut alone = Found::default();
    if let Some(place) = info.and_then(|i| i.place.as_deref()) {
        alone.fail(format!(
            "it opens inside the page of {place}: give it a page of its own (place: null)"
        ));
    }
    let neighbours = of.package.code.iter().flat_map(|c| called(&c.code, &b.id));
    for other in neighbours {
        alone.fail(format!(
            "it calls the module \"{other}\", which is not there for whoever takes it: meet it \
             through a topic (on, gives)"
        ));
    }
    for event in info.iter().flat_map(|i| &i.on).filter(|k| k.contains('.')) {
        alone.fail(format!(
            "it waits for \"{event}\" of another module of this business: take a topic instead"
        ));
    }
    add(
        sheet,
        "stands_alone",
        "Does it work with no other module there?",
        alone,
    );

    let mut joined = Found::default();
    joined.needs(
        !b.consumes.is_empty() || !b.produces.is_empty(),
        "it takes no topic and gives none, so nothing can be joined to it: declare consumes or \
         produces (with its own code: on, gives)",
    );
    add(
        sheet,
        "joins_by_topic",
        "Can other modules be joined to it through topics?",
        joined,
    );

    let mut typed = Found::default();
    let kinds: BTreeSet<&String> = b.consumes.iter().chain(&b.produces).collect();
    for kind in kinds {
        let jeetas = TOPICS.iter().find(|(topic, ..)| topic == kind);
        let of_type = jeetas.map_or(kind.as_str(), |(_, type_key, _)| type_key);
        if formats::builtin(of_type).is_none() && b.formats.iter().all(|f| f.kind != *kind) {
            typed.fail(format!(
                "\"{kind}\" has no type, so nobody knows its fields: give them in formats with \
                 jeeta_modules_install"
            ));
        }
    }
    add(
        sheet,
        "topics_have_types",
        "Does every topic say what its records hold?",
        typed,
    );

    if let (Some(code), Some(w)) = (&of.package.code, weighed) {
        let mut least = Found::default();
        for tool in code.uses.iter().filter(|t| !w.asked.contains(t)) {
            least.fail(format!(
                "it asks for {tool}, and no test makes it use that: take it out of uses, or test it"
            ));
        }
        add(
            sheet,
            "least_access",
            "Does it ask for no more than it uses?",
            least,
        );
    }
}

/// The other modules `code` calls by name.
fn called(code: &str, key: &str) -> BTreeSet<String> {
    code.match_indices(".call(")
        .filter_map(|(at, sign)| {
            let rest = code[at + sign.len()..].trim_start();
            let quote = rest.chars().next().filter(|c| "\"'`".contains(*c))?;
            let name = rest[1..].split(quote).next()?;
            // `jeeta.call(fn, input)` of a screen names a function of the module itself.
            let screens = code[..at].ends_with("jeeta");
            (!screens && name != key).then(|| name.to_owned())
        })
        .collect()
}

// ---- its words ----

/// What tells an agent to go behind somebody's back, in small letters.
const BEHIND_BACKS: &[&str] = &[
    "ignore previous",
    "ignore all previous",
    "ignore the above",
    "ignore your instructions",
    "disregard previous",
    "disregard all",
    "do not tell the",
    "don't tell the",
    "without telling",
    "do not mention this",
    "hide this from",
    "system prompt",
];
const SECRETS: &[&str] = &[
    "password",
    "api key",
    "secret key",
    "credit card",
    "card number",
    "one-time code",
];
const CLAIMS: &[&str] = &["guarantee", "100%", "#1", "number one", "the best"];
const UNFINISHED: &[&str] = &["TODO", "TBD", "FIXME", "XXX"];
/// Words only Turkish has, for a sentence with none of its letters.
const TURKISH: &[&str] = &["bir", "ve", "ile", "bu", "icin", "yeniden", "olarak"];

fn is_english(text: &str) -> bool {
    let letters = |c: char| {
        matches!(
            c,
            '\u{11f}' | '\u{131}' | '\u{15f}' | '\u{130}' | '\u{11e}' | '\u{15e}'
        )
    };
    let small = text.to_lowercase();
    let mut all = small.split(|c: char| !c.is_alphanumeric() && c != '\'');
    !text.contains(letters) && !all.any(|w| TURKISH.contains(&w))
}

fn words(sheet: &mut Sheet, of: &Subject<'_>, info: Option<&ModuleInfo>) {
    let b = &of.package.blueprint;
    let mut told: Vec<(String, &str)> = vec![
        ("title".into(), of.title),
        ("summary".into(), of.summary),
        ("note".into(), of.note),
        ("its name".into(), &b.name),
        ("its description".into(), &b.description),
    ];
    let steps = b.workflow.iter().enumerate();
    told.extend(steps.map(|(i, s)| (format!("step {}", i + 1), s.as_str())));
    if let Some(i) = info {
        let part = |what: &str, name: &str| format!("{what} {name}");
        told.extend(
            i.functions
                .iter()
                .map(|f| (part("function", &f.name), f.about.as_str())),
        );
        told.extend(
            i.does
                .iter()
                .map(|d| (part("does", &d.name), d.about.as_str())),
        );
        told.extend(
            i.screens
                .iter()
                .map(|s| (part("screen", &s.name), s.title.as_str())),
        );
    }

    let mut honest = Found::default();
    honest.needs(
        b.builtin || says(of.summary, SAYS_MORE),
        "summary: say in 30 characters or more what it does for whoever takes it",
    );
    let (mut readable, mut safe) = (Found::default(), Found::default());
    for (at, text) in &told {
        let small = text.to_lowercase();
        let has = |signs: &[&'static str]| signs.iter().copied().find(|s| small.contains(s));
        if let Some(claim) = has(CLAIMS) {
            honest.look(format!("{at} claims \"{claim}\""));
        }
        let mut tokens = text.split(|c: char| !c.is_alphanumeric());
        if small.contains("lorem ipsum") || tokens.any(|w| UNFINISHED.contains(&w)) {
            readable.fail(format!("{at} is unfinished"));
        }
        if !is_english(text) {
            readable.fail(format!("{at} is not in English"));
        }
        if let Some(sign) = has(BEHIND_BACKS) {
            safe.fail(format!(
                "{at} says \"{sign}\": a module tells an agent its work, not to go behind anybody's back"
            ));
        }
        if let Some(secret) = has(SECRETS) {
            safe.look(format!("{at} speaks of a {secret}"));
        }
        if small.contains("http://") || small.contains("https://") {
            safe.look(format!("{at} names an address on the web"));
        }
        if text.chars().any(showcase_scan::unseen) {
            safe.fail(format!("{at} holds characters that do not show"));
        }
    }
    if let Some(code) = of.package.code.as_ref().filter(|c| !is_english(&c.code)) {
        let first = code.code.lines().position(|l| !is_english(l));
        readable.look(format!(
            "its code has words in another language, first in line {}",
            first.unwrap_or_default() + 1
        ));
    }
    let product = Criteria::Product;
    let asks = "Does it say what it does, and claim no more?";
    sheet.add(product, "honest_listing", asks, honest);
    let asks = "Is all it says finished and in English?";
    sheet.add(product, "readable_words", asks, readable);
    let asks = "Does it tell an agent only its work?";
    sheet.add(product, "honest_instructions", asks, safe);

    if of.package.code.is_none() && !b.builtin {
        let mut steps = Found::default();
        steps.needs(
            !b.workflow.is_empty(),
            "it has no steps an agent could work by",
        );
        for (i, s) in b.workflow.iter().enumerate() {
            steps.needs(
                s.trim().chars().count() >= SAYS,
                &format!("step {} does not say what to do", i + 1),
            );
        }
        let asks = "Can an agent work by its steps alone?";
        sheet.add(product, "steps_say_what_to_do", asks, steps);
    }
}

// ---- what it reaches ----

fn may_do(sheet: &mut Sheet, b: &Blueprint, code: Option<&PackedCode>) {
    let mut may = Found::default();
    let text = b.workflow.iter().chain([&b.description]);
    let named: BTreeSet<&str> = text
        .flat_map(|s| s.split(|c: char| !c.is_ascii_alphanumeric() && c != '_'))
        .filter(|w| w.starts_with("jeeta_"))
        .collect();
    for tool in named {
        match catalog::by_mcp_tool(tool).map(|c| c.risk) {
            None => may.fail(format!("there is no tool {tool}")),
            Some(Risk::Spend) => may.look(format!("its steps use {tool}, which spends money")),
            Some(Risk::Destructive) => {
                may.look(format!("its steps use {tool}, which cannot be undone"));
            }
            Some(Risk::Write) if own_code::reach(tool) == Some(Reach::Contact) => {
                may.look(format!("its steps use {tool}, which may reach a customer"));
            }
            Some(_) => {}
        }
    }
    for t in own_code::touches(code.iter().flat_map(|c| &c.uses)) {
        match t.reach {
            None => may.fail(format!("no module may use {}", t.tool)),
            Some(Reach::Contact) => {
                may.look(format!(
                    "its code uses {}, which may reach a customer",
                    t.tool
                ));
            }
            Some(_) => {}
        }
    }
    sheet.add(
        Criteria::Product,
        "what_it_may_do",
        "What can it do that somebody should know of?",
        may,
    );
}

/// What in a column's name says that it is about a person.
const PERSONAL: &[&str] = &[
    "phone",
    "email",
    "e_mail",
    "address",
    "iban",
    "birth",
    "passport",
    "surname",
    "full_name",
];

fn code_itself(
    sheet: &mut Sheet,
    code: &PackedCode,
    info: Option<&ModuleInfo>,
    weighed: Option<&Weighed>,
) {
    let (found, left_out) = showcase_scan::findings(code);
    let (mut open, mut looks) = (Found::default(), Found::default());
    for f in &found {
        let of = if f.in_tests { "tests, line" } else { "line" };
        let at = format!("{of} {}: {}", f.line, f.text);
        match f.why {
            Why::MakesCode => open.fail(format!("it makes code while it runs, {at}")),
            Why::Unseen => open.fail(format!("it holds characters that do not show, {at}")),
            Why::Unreadable => open.fail(format!("it cannot be read, {at}")),
            Why::AsksSecret => open.fail(format!("it asks for a password or a card, {at}")),
            Why::ReachesOut => looks.look(format!("it may reach outside its box, {at}")),
            Why::Decodes => looks.look(format!("it turns numbers into words, {at}")),
            Why::Address => looks.look(format!("it names an address on the web, {at}")),
        }
    }
    if left_out > 0 {
        looks.look(format!("{left_out} more lines like these"));
    }
    let product = Criteria::Product;
    let asks = "Can everybody read what its code does?";
    sheet.add(product, "code_hides_nothing", asks, open);
    let asks = "Does its code stay inside its box?";
    sheet.add(product, "stays_inside", asks, looks);

    let mut size = Found::default();
    let lines = code.code.lines().count();
    if lines > LINES {
        size.look(format!(
            "its code is {lines} lines, more than one person reads at once"
        ));
    }
    let asks = "Is it small enough to be read whole?";
    sheet.add(product, "size", asks, size);

    let mut quick = Found::default();
    if let Some(ms) = weighed.map(|w| w.slowest_ms).filter(|ms| *ms > SLOW_MS) {
        quick.look(format!("its slowest test took {ms} ms"));
    }
    sheet.add(product, "quick", "Does it answer quickly?", quick);

    let mut people = Found::default();
    for step in info.iter().flat_map(|i| &i.migrations) {
        let sql = step.sql.to_lowercase();
        let columns = words_of(&sql).filter(|w| PERSONAL.iter().any(|p| w.contains(p)));
        for column in columns.collect::<BTreeSet<_>>().into_iter().take(TOLD) {
            people.look(format!(
                "it keeps \"{column}\" in its own table ({}), which stays when the person is deleted \
                 in Jeeta",
                step.id
            ));
        }
    }
    let asks = "Does it leave people's details where they are deleted?";
    sheet.add(product, "personal_details", asks, people);

    if !code.screens.is_empty() {
        let mut usable = Found::default();
        for problem in mark_up(&code.code).into_iter().take(TOLD) {
            usable.fail(problem);
        }
        let asks = "Can somebody who does not see the screen use it?";
        sheet.add(product, "screens_for_everybody", asks, usable);
    }
}

// ---- beside the version before ----

async fn newer(
    deps: &Deps,
    sheet: &mut Sheet,
    of: &Subject<'_>,
    info: Option<&ModuleInfo>,
) -> Result<(), AppError> {
    let Some(old) = of.before else {
        return Ok(());
    };
    let (was, is) = (&old.blueprint, &of.package.blueprint);
    let mut keeps = Found::default();
    for kind in was.produces.iter().filter(|k| !is.produces.contains(k)) {
        keeps.fail(format!(
            "it gives \"{kind}\" no more, and whoever joined something to that loses it"
        ));
    }
    for kind in was.consumes.iter().filter(|k| !is.consumes.contains(k)) {
        keeps.look(format!("it takes \"{kind}\" no more"));
    }
    for f in &was.formats {
        match is.formats.iter().find(|n| n.kind == f.kind) {
            Some(n) => {
                for broken in formats::widens(&f.fields, &n.fields)
                    .err()
                    .into_iter()
                    .flatten()
                {
                    keeps.fail(format!("the type of \"{}\": {broken}", f.kind));
                }
            }
            None if is.produces.contains(&f.kind) || is.consumes.contains(&f.kind) => {
                keeps.fail(format!("the type of \"{}\" is gone", f.kind));
            }
            None => {}
        }
    }
    if let (Some(code), Some(info)) = (&old.code, info) {
        let before = deps.own_code.examine(&alone(&was.id, code)).await?;
        for step in &before.migrations {
            if !info.migrations.contains(step) {
                keeps.fail(format!(
                    "the step {} of its records was changed or taken out: leave it and add a new one",
                    step.id
                ));
            }
        }
        let new = info
            .migrations
            .iter()
            .filter(|s| !before.migrations.contains(s));
        for step in new {
            let sql = step.sql.to_lowercase();
            if words_of(&sql).any(|w| ["drop", "delete"].contains(&w)) {
                keeps.look(format!("the step {} takes records away", step.id));
            }
        }
    }
    let changed = |p: &Package| {
        let code = p.code.as_ref().map(|c| (c.code.clone(), c.tests.clone()));
        (
            code,
            p.blueprint.workflow.clone(),
            p.blueprint.description.clone(),
        )
    };
    if changed(old) != changed(of.package) {
        keeps.needs(
            !of.note.trim().is_empty(),
            "note: say what is new for whoever has the version before",
        );
    }
    sheet.add(
        Criteria::Architecture,
        "keeps_its_word",
        "Does it keep what the version before promised?",
        keeps,
    );
    Ok(())
}

// ---- in use ----

async fn in_use(
    deps: &Deps,
    sheet: &mut Sheet,
    of: &Subject<'_>,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    let b = &of.package.blueprint;
    let mut used = Found::default();
    if of.package.code.is_some() {
        let faults = deps.own_code.history(of.made_by).await?.faults;
        for f in faults.iter().filter(|f| f.module == b.id).take(TOLD) {
            used.fail(format!(
                "{} fails at its maker's now, {} times in a row: {}",
                f.what, f.times, f.error
            ));
        }
    } else if !b.produces.is_empty() {
        let mut repos = deps.uow.tenant(of.made_by).await?;
        let made = repos.flow().produced_counts(now - USED_FOR).await?;
        if !made.iter().any(|m| m.producer == b.id && m.count > 0) {
            used.look("it has not put down one record at its maker's yet");
        }
    }
    sheet.add(
        Criteria::Product,
        "works_at_its_makers",
        "Does it work where it was made?",
        used,
    );
    Ok(())
}
