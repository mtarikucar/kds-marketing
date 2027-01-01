//! A business's own modules: code its agent wrote, run in a closed box beside Jeeta
//! (ADR 0004). `jt_own_code` keeps and runs them ([`OwnCode`]); `usecases::own_code` says who may
//! do what, and does in Jeeta what a run asked for ([`JeetaTools`]).
use std::sync::Arc;

use async_trait::async_trait;
use jt_tenancy::{Permission, WorkspaceId};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use time::OffsetDateTime;

use crate::ctx::Ctx;
use crate::error::AppError;

/// What a line of an error that only the module's author needs begins with: a tool, a place in
/// the code. The panel leaves such lines out.
pub const AT: &str = "\nat ";

/// What a module may do with one of Jeeta's tools. Those that spend money, cannot be undone or run
/// the account itself are neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    Read,
    /// Something changes in Jeeta, also when nobody pressed anything.
    Write,
    /// A customer may hear of it, or it decides something only a person decides: refused to what
    /// runs by itself.
    Contact,
}

/// Jeeta's own tools as a module's code reaches them: as the caller, through the gate and the
/// permission any agent's call goes through.
#[async_trait]
pub trait JeetaTools: Send + Sync {
    /// Any one of these lets a caller use `tool`; `None` when there is no such tool.
    fn permissions(&self, tool: &str) -> Option<&'static [Permission]>;
    async fn call(&self, ctx: &Ctx, tool: &str, args: Value) -> Result<Value, AppError>;
}

/// No tool at all, for a program that serves none.
pub struct NoTools;

#[async_trait]
impl JeetaTools for NoTools {
    fn permissions(&self, _: &str) -> Option<&'static [Permission]> {
        None
    }
    async fn call(&self, _: &Ctx, _: &str, _: Value) -> Result<Value, AppError> {
        Err(AppError::not_found("no such tool"))
    }
}

/// Where a module came from when another business offered it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    pub offer: String,
    pub version: i64,
    /// The name the owner sees.
    pub seller: String,
    /// The seller says it keeps records of people's health ([`Code::stays`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub health_records: bool,
}

/// A module's code and its tests, as the agent wrote them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Code {
    pub key: String,
    pub code: String,
    #[serde(default)]
    pub tests: String,
    /// `None`: the business's own; also once its agent changed one that came from another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Origin>,
    /// The offer whose code this is or was: it runs and keeps its records apart from every other
    /// module, also after a change here. `None`: together with the business's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apart: Option<String>,
    /// The version of that offer it is, or was made from here.
    #[serde(default)]
    pub base: Option<i64>,
    /// It keeps records of people's health, which may not leave Jeeta's own server: neither it nor
    /// any version that follows it runs anywhere else.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stays: bool,
}

/// One change to a module's tables. A step that ran never runs again and never changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub id: String,
    pub sql: String,
}

/// What a module says about itself, read out of its code.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModuleInfo {
    pub key: String,
    pub title: String,
    pub about: String,
    /// The built-in module it specialises (its screens open inside that module's page), or `None`
    /// for a module that stands by itself.
    pub place: Option<String>,
    /// The Jeeta tools its code may ask for. The owner's yes covers these and no other.
    pub uses: Vec<String>,
    /// The record kinds it puts on the flow.
    pub gives: Vec<String>,
    pub migrations: Vec<Step>,
    pub functions: Vec<FunctionInfo>,
    pub screens: Vec<ScreenInfo>,
    /// The record kinds and the other modules' events it acts on by itself.
    pub on: Vec<String>,
    /// What it looks out for, for the owner to see.
    pub watch: Vec<String>,
    /// Changes when the code of what it acts on or looks out for changes, by name.
    #[serde(default)]
    pub marks: std::collections::BTreeMap<String, String>,
    /// Changes when code outside every named part changes.
    #[serde(default)]
    pub rest: String,
    /// The work it does by itself, every few minutes, whether or not anybody looks.
    pub does: Vec<DoesInfo>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DoesInfo {
    pub name: String,
    pub about: String,
    pub mark: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FunctionInfo {
    pub name: String,
    pub about: String,
    pub write: bool,
    /// Called by code only, never by a person or an agent.
    pub internal: bool,
    /// The permission keys a caller must hold.
    pub needs: Vec<String>,
    pub input: Value,
    /// Changes when the code of it changes.
    pub mark: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScreenInfo {
    pub name: String,
    pub title: String,
    pub needs: Vec<String>,
    pub mark: String,
}

impl ModuleInfo {
    pub fn function(&self, name: &str) -> Option<&FunctionInfo> {
        self.functions.iter().find(|f| f.name == name)
    }
    /// The record kinds of the flow it acts on; the others are events of the workspace's own modules.
    pub fn takes(&self) -> Vec<String> {
        let kinds = self.on.iter().filter(|k| !k.contains('.'));
        kinds.cloned().collect()
    }
}

/// Who a module's code sees as its caller.
#[derive(Clone, Debug, Serialize)]
pub struct Person {
    pub id: Option<String>,
    pub name: String,
    pub role: Option<String>,
    #[serde(skip)]
    pub permissions: Vec<&'static str>,
    /// Whether an agent asks for them.
    #[serde(skip)]
    pub agent: bool,
}

impl Person {
    /// Whether they may open or run something that needs `needs`.
    pub fn may(&self, needs: &[String]) -> bool {
        needs.iter().all(|n| self.permissions.contains(&n.as_str()))
    }
}

/// How many things one press may set off in Jeeta, follow-ups included.
pub const WRITES: usize = 20;

/// What a run asked of Jeeta, done once its records are kept.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JeetaWrite {
    /// Its place among what is kept until it was done ([`OwnCode::began`]).
    #[serde(default)]
    pub id: i64,
    /// The module whose code asked.
    pub module: String,
    pub tool: String,
    pub args: Value,
    /// The function told the outcome.
    #[serde(default)]
    pub then: Option<Then>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Then {
    pub module: String,
    #[serde(rename = "fn")]
    pub function: String,
    #[serde(default)]
    pub with: Map<String, Value>,
}

/// Why something a module asked of Jeeta was not done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Undone {
    /// An [`crate::error::ErrorCode`], or one of the names here.
    pub code: String,
    pub message: String,
}

impl Undone {
    /// It was begun and nobody knows whether it was done: asking again may do it twice.
    pub const UNKNOWN: &str = "UNKNOWN_OUTCOME";
    /// The server stopped before it was begun: it may be asked again.
    pub const NOT_BEGUN: &str = "NOT_BEGUN";
}

impl From<AppError> for Undone {
    fn from(e: AppError) -> Undone {
        let unknown = e.details["reason"] == "outcome unknown";
        Undone {
            code: if unknown {
                Undone::UNKNOWN.into()
            } else {
                e.code.as_str().into()
            },
            message: e.message,
        }
    }
}

impl Then {
    /// What that function is told: how it went, beside what the module wanted to remember.
    pub fn told(&self, out: Result<Value, Undone>) -> Value {
        let mut input = self.with.clone();
        let (result, undone) = match out {
            Ok(result) => (result, None),
            Err(undone) => (Value::Null, Some(undone)),
        };
        input.insert("ok".into(), json!(undone.is_none()));
        input.insert("error".into(), json!(undone.as_ref().map(|u| &u.message)));
        input.insert("code".into(), json!(undone.as_ref().map(|u| &u.code)));
        input.insert("result".into(), result);
        Value::Object(input)
    }
}

/// What a server that stopped left unfinished.
#[derive(Clone, Debug, Default)]
pub struct Left {
    /// What Jeeta's own list of modules has not followed yet.
    pub moved: Option<Moved>,
    /// What was asked of Jeeta, and whether it was begun.
    pub writes: Vec<(JeetaWrite, bool)>,
}

/// What a run answered and what it wants done.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ran {
    pub result: Value,
    #[serde(default)]
    pub writes: Vec<JeetaWrite>,
}

/// A module an agent asks to add, change or (`code` empty) close.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub key: String,
    pub code: Option<String>,
    #[serde(default)]
    pub tests: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Origin>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrialStep {
    pub step: String,
    pub ok: bool,
    pub detail: String,
}

/// What a trial on a copy found.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub ok: bool,
    pub title: String,
    pub place: Option<String>,
    pub steps: Vec<TrialStep>,
    pub changes: Vec<String>,
    pub warnings: Vec<String>,
    /// The Jeeta tools it reads with and the ones it changes something with.
    pub reads: Vec<String>,
    pub writes: Vec<String>,
    pub screens: Vec<ScreenName>,
    /// What it does by itself, in the owner's words.
    pub does: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenName {
    pub name: String,
    pub title: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// It holds and waits for the owner.
    Waiting,
    /// A step of its trial did not hold.
    Failed,
    /// The owner said yes and it runs.
    Live,
    Refused,
    /// The agent took it back, or a corrected one took its place.
    TakenBack,
    /// The module changed after it was written.
    Stale,
}

/// How many proposals may wait for the owner of a workspace at once.
pub const WAITING: usize = 5;

/// A change put before the owner, without its code.
#[derive(Clone, Debug, Serialize)]
pub struct Proposal {
    pub id: i64,
    pub at: String,
    pub by: String,
    pub module: String,
    /// Whether it closes the module.
    pub closes: bool,
    pub from: Option<Origin>,
    pub title: String,
    pub reason: String,
    pub report: Report,
    pub status: Status,
    pub decided_at: Option<String>,
    pub decided_by: Option<String>,
    pub note: Option<String>,
}

/// One change that went live, or was undone.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Version {
    pub n: i64,
    pub at: String,
    pub by: String,
    pub title: String,
    pub reason: String,
}

/// Something a module looks out for that is so right now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Alert {
    pub module: String,
    pub watch: String,
    pub key: String,
    pub title: String,
    pub detail: String,
    /// The page of Jeeta it leads to.
    pub open: Option<String>,
    /// Since when.
    pub at: String,
}

/// Something a module could not do by itself; gone once it could.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Fault {
    pub module: String,
    pub what: String,
    pub error: String,
    pub times: i64,
    pub at: String,
}

/// What a module's tests are worth ([`OwnCode::weigh`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Weighed {
    /// The name of every test.
    pub tests: Vec<String>,
    /// The parts (`functions.add`, `watch.late`) no test notices the loss of.
    pub unnoticed: Vec<String>,
    /// The parts there was no time left for.
    pub untried: Vec<String>,
    /// The Jeeta tools the tests made its code ask for.
    pub asked: Vec<String>,
    pub slowest_ms: u64,
}

/// What a workspace has of its own.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Held {
    /// The version that runs now; 0 before the first.
    pub version: i64,
    pub modules: Vec<ModuleInfo>,
    pub alerts: Vec<Alert>,
    /// The modules that ran once and were closed.
    pub closed: Vec<String>,
}

/// What is said of a module from another business that ran as much as it may in one day.
pub const RESTS: &str = "This module ran as much as a module from the store may in one day. It runs again tomorrow (UTC)";

/// How much a version of another business's module ran in one workspace on one day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Used {
    pub workspace_id: WorkspaceId,
    pub offer: String,
    /// `None`: nobody knows; it was changed in that workspace before this was kept.
    pub version: Option<i64>,
    /// `2026-12-30`, UTC.
    pub day: String,
    pub runs: i64,
    /// How long it ran, with what it waited for Jeeta.
    pub ms: i64,
}

/// What came before [`Held`] and what waits, for whoever changes it.
#[derive(Clone, Debug, Default, Serialize)]
pub struct History {
    pub proposals: Vec<Proposal>,
    pub versions: Vec<Version>,
    pub faults: Vec<Fault>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Source {
    pub module: String,
    pub code: Option<String>,
    pub tests: String,
    pub from: Option<Origin>,
    /// The offer it is or was from ([`Code::apart`]), and which version of it ([`Code::base`]).
    pub apart: Option<String>,
    pub base: Option<i64>,
    /// The version it runs in, or the proposal that brings it.
    pub version: Option<i64>,
    pub proposal: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Screen {
    pub title: String,
    pub html: String,
}

/// What went live and what stood before it, for Jeeta's own list of modules to follow.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Moved {
    pub n: i64,
    /// When, as RFC 3339.
    pub at: String,
    pub before: Vec<ModuleInfo>,
    pub after: Vec<ModuleInfo>,
}

/// Asks Jeeta one thing on the running code's behalf: a tool the workspace's owner approved, that
/// only reads. What went wrong comes back in words the code can show.
pub type Ask = Arc<
    dyn Fn(String, Value) -> std::pin::Pin<Box<dyn Future<Output = Result<Value, String>> + Send>>
        + Send
        + Sync,
>;

/// One call into the box: for whom, when, and how it reads Jeeta.
#[derive(Clone)]
pub struct Caller {
    pub workspace_id: WorkspaceId,
    pub now: OffsetDateTime,
    pub person: Person,
    pub ask: Ask,
}

/// What by itself is done in a module.
#[derive(Clone, Debug)]
pub enum Alone {
    /// Its `does` of this name.
    Does(String),
    /// Its `on` for this record kind, given one record.
    On(String, Value),
}

/// Where a page of records begins: the table, how many of its rows come before, and how many rows
/// it has at most.
#[derive(Clone, Debug, Serialize)]
pub struct PageFrom {
    pub table: String,
    pub after: u64,
    pub limit: u64,
}

/// In place of an offer: the modules a business wrote itself, which share their records.
pub const OWN: &str = "own";

/// A page of the records of a module a business wrote or took from the store.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Records {
    /// Every table, with how many rows it has.
    pub tables: Vec<Table>,
    pub rows: Vec<Value>,
    /// The `after` of the next page; `None` at the end.
    pub next: Option<u64>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Table {
    pub name: String,
    pub rows: u64,
}

/// Where the modules' code and records are kept, and the closed box they run in. Every method acts
/// in one workspace, one at a time there.
#[async_trait]
pub trait OwnCode: Send + Sync {
    /// How a module is written.
    fn guide(&self) -> &'static str;
    async fn held(&self, ws: WorkspaceId) -> Result<Held, AppError>;
    async fn history(&self, ws: WorkspaceId) -> Result<History, AppError>;
    /// A module's code: as it runs, or as `proposal` would bring it.
    async fn source(
        &self,
        ws: WorkspaceId,
        module: &str,
        proposal: Option<i64>,
    ) -> Result<Source, AppError>;
    /// Opens a module by itself, with no records and no Jeeta, and runs its tests: what it says of
    /// itself, or why it does not hold. For one that comes from elsewhere.
    async fn examine(&self, code: &Code) -> Result<ModuleInfo, AppError>;
    /// What the module's tests are worth, on Jeeta's own server: each part of it is left out in turn,
    /// and a test has to notice.
    async fn weigh(&self, code: &Code) -> Result<Weighed, AppError>;
    /// Tries a change on a copy; when it holds it waits for the owner, and `replaces` is taken back.
    async fn propose(
        &self,
        caller: &Caller,
        change: Change,
        reason: &str,
        replaces: Option<i64>,
    ) -> Result<Proposal, AppError>;
    /// Ends a waiting proposal without its going live.
    async fn settle(
        &self,
        caller: &Caller,
        id: i64,
        status: Status,
        note: &str,
    ) -> Result<Proposal, AppError>;
    /// Tries a waiting proposal once more, on today's records, and puts it live when it holds.
    /// Without [`Moved`] it did not go live and the proposal says why.
    async fn accept(&self, caller: &Caller, id: i64)
    -> Result<(Proposal, Option<Moved>), AppError>;
    /// The version before `n`, live again; `n` is the one that runs now. Records stay.
    async fn undo(&self, caller: &Caller, n: i64) -> Result<Moved, AppError>;
    /// Takes out for good what `offer` brought, whatever its code says to it, and what of it still
    /// waits: no [`OwnCode::undo`] brings it back. `None` when nothing of it ran. Records stay, for
    /// the same offer.
    async fn withdraw(
        &self,
        caller: &Caller,
        offer: &str,
        why: &str,
    ) -> Result<Option<Moved>, AppError>;
    /// The offers whose records are kept here, in use or not.
    async fn with_records(&self, ws: WorkspaceId) -> Result<Vec<String>, AppError>;
    /// A page of the records `offer`, or [`OWN`], keeps here; the tables alone without `from`.
    async fn records(
        &self,
        ws: WorkspaceId,
        offer: &str,
        from: Option<PageFrom>,
    ) -> Result<Records, AppError>;
    /// [`OwnCode::withdraw`], and deletes the records and every copy of them. Refused while
    /// `offer` is only about to come: its first version waits for the owner.
    async fn erase(
        &self,
        caller: &Caller,
        offer: &str,
        why: &str,
    ) -> Result<Option<Moved>, AppError>;
    async fn screen(
        &self,
        caller: &Caller,
        proposal: Option<i64>,
        module: &str,
        name: &str,
    ) -> Result<Screen, AppError>;
    /// Runs a function a person or an agent may call. With `proposal`, over that proposal's own
    /// copy of the records; there one of its `does` may be named as well.
    async fn run(
        &self,
        caller: &Caller,
        proposal: Option<i64>,
        module: &str,
        name: &str,
        input: Value,
    ) -> Result<Ran, AppError>;
    /// Tells a module's own function how something it asked of Jeeta went. It may ask for `most`
    /// things more.
    async fn follow(
        &self,
        caller: &Caller,
        then: &Then,
        input: Value,
        most: usize,
    ) -> Result<Ran, AppError>;
    /// Something a module does with nobody there. A failure is also kept as a [`Fault`].
    async fn alone(&self, caller: &Caller, module: &str, what: Alone) -> Result<Ran, AppError>;
    /// Keeps a [`Fault`]: what a module asked of Jeeta by itself and did not get.
    async fn fault(
        &self,
        caller: &Caller,
        module: &str,
        what: &str,
        error: &str,
    ) -> Result<(), AppError>;
    /// Looks through a module's watches and keeps what they see.
    async fn watch(&self, caller: &Caller, module: &str) -> Result<(), AppError>;
    /// Whether `every` has passed since the last time this was asked for `what`; if so the time
    /// starts anew.
    async fn due(
        &self,
        ws: WorkspaceId,
        what: &str,
        now: OffsetDateTime,
        every: time::Duration,
    ) -> Result<bool, AppError>;
    /// Notes that something a run asked for ([`JeetaWrite::id`]) begins now, so that a server that
    /// stops meanwhile does not take it for something never done.
    async fn began(&self, ws: WorkspaceId, write: i64) -> Result<(), AppError>;
    /// Forgets it: it was done or refused, and the module knows.
    async fn ended(&self, ws: WorkspaceId, write: i64) -> Result<(), AppError>;
    /// What stands unfinished: a change Jeeta's list did not follow within a minute, and what an
    /// earlier run of this server was asked for and did not end.
    async fn left(&self, ws: WorkspaceId, now: OffsetDateTime) -> Result<Left, AppError>;
    /// Jeeta's own list of modules followed version `n`.
    async fn moved(&self, ws: WorkspaceId, n: i64) -> Result<(), AppError>;
    /// Whether a module from another business ran as much as it may today: what it does by itself
    /// waits until tomorrow.
    async fn rests(
        &self,
        ws: WorkspaceId,
        module: &str,
        now: OffsetDateTime,
    ) -> Result<bool, AppError>;
    /// How much what came from other businesses ran since the day of `since`, in every workspace.
    async fn used(&self, since: OffsetDateTime) -> Result<Vec<Used>, AppError>;
    /// The workspaces that have something here.
    async fn workspaces(&self) -> Result<Vec<WorkspaceId>, AppError>;
}

/// Where no code runs: a program that serves nobody, or a server that could not close the box.
pub struct NoOwnCode;

fn closed<T>() -> Result<T, AppError> {
    Err(AppError::upstream_unavailable(
        "own_code",
        "this server cannot run a business's own code",
        None,
    ))
}

#[async_trait]
impl OwnCode for NoOwnCode {
    fn guide(&self) -> &'static str {
        ""
    }
    async fn held(&self, _: WorkspaceId) -> Result<Held, AppError> {
        Ok(Held::default())
    }
    async fn history(&self, _: WorkspaceId) -> Result<History, AppError> {
        Ok(History::default())
    }
    async fn source(&self, _: WorkspaceId, _: &str, _: Option<i64>) -> Result<Source, AppError> {
        closed()
    }
    async fn examine(&self, _: &Code) -> Result<ModuleInfo, AppError> {
        closed()
    }
    async fn weigh(&self, _: &Code) -> Result<Weighed, AppError> {
        closed()
    }
    async fn propose(
        &self,
        _: &Caller,
        _: Change,
        _: &str,
        _: Option<i64>,
    ) -> Result<Proposal, AppError> {
        closed()
    }
    async fn settle(&self, _: &Caller, _: i64, _: Status, _: &str) -> Result<Proposal, AppError> {
        closed()
    }
    async fn accept(&self, _: &Caller, _: i64) -> Result<(Proposal, Option<Moved>), AppError> {
        closed()
    }
    async fn undo(&self, _: &Caller, _: i64) -> Result<Moved, AppError> {
        closed()
    }
    async fn withdraw(&self, _: &Caller, _: &str, _: &str) -> Result<Option<Moved>, AppError> {
        Ok(None)
    }
    async fn with_records(&self, _: WorkspaceId) -> Result<Vec<String>, AppError> {
        Ok(vec![])
    }
    async fn records(
        &self,
        _: WorkspaceId,
        _: &str,
        _: Option<PageFrom>,
    ) -> Result<Records, AppError> {
        closed()
    }
    async fn erase(&self, _: &Caller, _: &str, _: &str) -> Result<Option<Moved>, AppError> {
        closed()
    }
    async fn screen(
        &self,
        _: &Caller,
        _: Option<i64>,
        _: &str,
        _: &str,
    ) -> Result<Screen, AppError> {
        closed()
    }
    async fn run(
        &self,
        _: &Caller,
        _: Option<i64>,
        _: &str,
        _: &str,
        _: Value,
    ) -> Result<Ran, AppError> {
        closed()
    }
    async fn follow(&self, _: &Caller, _: &Then, _: Value, _: usize) -> Result<Ran, AppError> {
        closed()
    }
    async fn alone(&self, _: &Caller, _: &str, _: Alone) -> Result<Ran, AppError> {
        closed()
    }
    async fn fault(&self, _: &Caller, _: &str, _: &str, _: &str) -> Result<(), AppError> {
        Ok(())
    }
    async fn watch(&self, _: &Caller, _: &str) -> Result<(), AppError> {
        Ok(())
    }
    async fn due(
        &self,
        _: WorkspaceId,
        _: &str,
        _: OffsetDateTime,
        _: time::Duration,
    ) -> Result<bool, AppError> {
        Ok(false)
    }
    async fn began(&self, _: WorkspaceId, _: i64) -> Result<(), AppError> {
        Ok(())
    }
    async fn ended(&self, _: WorkspaceId, _: i64) -> Result<(), AppError> {
        Ok(())
    }
    async fn left(&self, _: WorkspaceId, _: OffsetDateTime) -> Result<Left, AppError> {
        Ok(Left::default())
    }
    async fn moved(&self, _: WorkspaceId, _: i64) -> Result<(), AppError> {
        Ok(())
    }
    async fn rests(&self, _: WorkspaceId, _: &str, _: OffsetDateTime) -> Result<bool, AppError> {
        Ok(false)
    }
    async fn used(&self, _: OffsetDateTime) -> Result<Vec<Used>, AppError> {
        Ok(vec![])
    }
    async fn workspaces(&self) -> Result<Vec<WorkspaceId>, AppError> {
        Ok(vec![])
    }
}
