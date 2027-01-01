//! Declarative workspace modules; bindings do not expand API-key permissions.
use super::{NoArgs, ToolDef, args, to_json};
use crate::registry::{ToolFuture, schema_for};
use jt_app::{
    ctx::Ctx,
    error::AppError,
    usecases::{Deps, copies, guide, modules, own_fields, quality, records, releases},
};
use jt_capability::CapabilityId;
use jt_tenancy::{AgentConnectionId, Permission, UserId};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;
pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            use_case: "modules.list",
            description: "List workspace blueprints, briefs, assigned agents and capability bindings, and each module's goal (text, measure, target: the person's words), owner (the user_id of the member who answers for its work; names in jeeta_team_list) and links (documents that say how the job is done here). pinned: the modules in the panel's menu, in order (jeeta_modules_pin). shelf: Jeeta's own modules few businesses need and this one has not added; any of them is added with jeeta_modules_install. One more installation of a module, closed off from it: jeeta_modules_copy_save; those there are: jeeta_modules_copies. Assignments do not grant permissions. [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<NoArgs>,
            run: list,
        },
        ToolDef {
            use_case: "modules.install",
            description: "Install an existing or bounded custom declarative blueprint. A custom blueprint may declare consumes and produces (record kinds: knowledge, trend, idea, olay, material, content_package, post, result, engagement, lead, person, sale, order, design, learning, brief, reply): the module graph then connects it to every installed module that produces what it consumes or consumes what it produces (jeeta_flow_graph). Returns the module as it stands and its availability; every module: jeeta_modules_list. Does not execute code or grant permissions. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<InstallArgs>,
            run: install,
        },
        ToolDef {
            use_case: "modules.guide",
            description: "Read how far each installed module is on its way to its first result: its first steps in order with done (proved by the module's own records), next (the step to take now, null once the module is in use), closed (a person chose to work without them) and yours (whether your permissions cover the steps). Doing a step's work with the module's own tools completes it; there is nothing to tick. [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<NoArgs>,
            run: read_guide,
        },
        ToolDef {
            use_case: "modules.quality",
            description: "How a module answers the 22 questions every module answers: does it scale, stay up alone, get taken back alone, let its records out, succeed at the first try and so on. Each answer has question, asks, state (met, partly, missing, unproven: built but not seen in real use, or null: its maker has not answered), why, by (jeeta, or maker: the business that made it) and proof (the test or page that shows a met). Without module_id every installed module, without the reasons; with it one module in full, installed or not. What a maker answers is given with jeeta_showcase_offer, or in the blueprint of jeeta_modules_install. An offer's answers are in jeeta_showcase_get. [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<QualityArgs>,
            run: quality,
        },
        ToolDef {
            use_case: "modules.update",
            description: "Update a module brief and existing agent/capability bindings at its revision. Optionally also its goal ({text, measure, target}: what it must achieve here, the number it is judged by, the value aimed at; all empty clears it), owner_user_id (an active member who answers for the module's work, from jeeta_team_list; an empty string clears it) and links (at most 20 documents {title, url}, the whole list; an empty list clears it). Leave any of the three out to keep it as it is. Does not grant permissions. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<UpdateArgs>,
            run: update,
        },
        ToolDef {
            use_case: "modules.pin",
            description: "Set which installed modules stand in the panel's menu for everybody in the workspace, as the whole list in order (jeeta_modules_list: pinned). The others stay one tap away; an empty list leaves none in it. Pinning changes nothing about what a module does. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<PinArgs>,
            run: pin,
        },
        ToolDef {
            use_case: "modules.remove",
            description: "Remove an optional module from navigation, preserving its data and ongoing jobs. Inbox and the knowledge base cannot be removed. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<IdArgs>,
            run: remove,
        },
        ToolDef {
            use_case: "modules.copy_save",
            description: "Open one more installation of an installed module, as often as the business wants: a copy. Each copy starts empty and is closed off from the module and from every other copy: its own records, customers, connected accounts, knowledge base, rules, rhythm and history. Nothing is seen or reached from one in another. The business's team, keys and agents work in all of them with what they may do. With copy_id: change that copy's name or business_name. A module made here with code of its own cannot be copied yet. Returns the copy: work in it with jeeta_modules_copy_do, or connect an agent to its address alone (the business's MCP address followed by address). [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<CopySaveArgs>,
            run: copy_save,
        },
        ToolDef {
            use_case: "modules.copies",
            description: "The copies of a module (module_id), or of all, oldest first, 50 at a time: each with copy_id, name, module_id, address (what follows the business's MCP address to reach it alone) and workspace_id. One taken away has closed_at and kept_until, until when jeeta_modules_copy_restore puts it back. next: give it as after to read on. [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<CopiesArgs>,
            run: copies_list,
        },
        ToolDef {
            use_case: "modules.copy_do",
            description: "Use a tool inside one copy of a module, as on that copy's own MCP address: its module's tools, the shared ones, and those that set it up (strategy, connector, capability, budget, modules_update, snapshots, versions, panel steps). tool is the tool's name and arguments what it takes. Without this every tool acts in the module itself, never in a copy. The inner tool's own permission and risk hold. [risk: DESTRUCTIVE]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<CopyDoArgs>,
            run: |_, _, _| Box::pin(async { Err(copies::at_home()) }),
        },
        ToolDef {
            use_case: "modules.snapshots",
            description: "What of one of Jeeta's own modules can go back to an earlier state, alone. tables: each with how (back: missing records come back and changed ones go back to what they were; add: missing ones come back; out: what was sent, paid, planned or said, read out only). snapshots: the module as it stood at a moment, newest first, each with snapshot id, cause (nightly, asked, or before_put_back), taken_at, rows and expires_at; one is taken every day something changed. Next: jeeta_modules_snapshot_check. [risk: READ]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<IdArgs>,
            run: snapshots,
        },
        ToolDef {
            use_case: "modules.snapshot_take",
            description: "Keep a module as it stands now, for 30 days: take one before changing many of its records. Nothing changed since the newest snapshot: that one is answered. Returns the snapshot. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<IdArgs>,
            run: snapshot_take,
        },
        ToolDef {
            use_case: "modules.snapshot_check",
            description: "What putting a snapshot back would do, without doing it: per table how many records come back (added), go back to what they were (changed), are the same and are left, and for the left ones their name and why (went_on: a production was opened, an agent holds or took the work further, a post was planned or is out; decided: somebody chose, confirmed or switched it since; in_use; erased: it was erased since; needs_another: it names a record that is gone or was erased; place_taken; no_room; refused); gone names fields Jeeta no longer has. What was added since stays. A person decides to do it: the step modules.put_back with jeeta_panel_do. [risk: READ]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<SnapshotArgs>,
            run: snapshot_check,
        },
        ToolDef {
            use_case: "modules.fields",
            description: "The fields this business added to the main record of one of Jeeta's modules (record: what that record is, such as person, order, file, idea), in order: key, name, type (text, number, date, yes_no, choice with its choices, link). taken_off: fields that were taken off, their values kept. With record_ids (at most 100, ids as the module's own tools give them) also records: what each of them says, by key. [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<FieldsArgs>,
            run: fields,
        },
        ToolDef {
            use_case: "modules.fields_save",
            description: "Add, rename, order or take off the fields of a module's main record: fields is the whole list as it shall be, at most 20. One with a key is that field (jeeta_modules_fields), renamed or moved, and one that was taken off comes back with what the records said in it. One without a key is new and needs name and type; the type never changes later. A field left out of the list is taken off: it is hidden and its values are kept. Everything to put right is told at once (details.problems). Returns the fields. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<FieldsSaveArgs>,
            run: fields_save,
        },
        ToolDef {
            use_case: "modules.field_values_save",
            description: "Write what one record of a module says in the fields the business added (jeeta_modules_fields): values by the field's key; a field left out stays as it is and null empties it. text at most 2000 characters, number, date as 2027-01-31, yes_no true or false, choice one of its choices, link an http or https address. Needs the permission to work in that module. Everything to put right is told at once (details.problems). Returns the record as it stands. [risk: WRITE]",
            permissions: own_fields::ANY_WORK,
            schema: schema_for::<FieldValuesArgs>,
            run: field_values_save,
        },
        ToolDef {
            use_case: "modules.versions",
            description: "The versions of one of Jeeta's own modules: what each changed (versions, newest first; version 1 is the module before them), which one is in force here (version), the lowest it can go back to, the one this business chose to stay at (chosen; null: it follows the newest) and, when Jeeta holds it back, at which one and why (held). A module goes back alone, without the others: a person decides it, the step modules.version_set with jeeta_panel_do. [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<IdArgs>,
            run: versions,
        },
        ToolDef {
            use_case: "modules.copy_remove",
            description: "Take a copy of a module away. From now on nothing runs in it: what was planned in it does not go out and its accounts are not read. Its records are kept for 30 days, and jeeta_modules_copy_restore puts it back with everything in it. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<CopyIdArgs>,
            run: copy_remove,
        },
        ToolDef {
            use_case: "modules.copy_restore",
            description: "Put a copy that was taken away back, with everything in it, within 30 days (kept_until). What was planned for a time that has passed is not sent late. name: needed only when another copy has its name by now. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<CopyRestoreArgs>,
            run: copy_restore,
        },
    ]
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct IdArgs {
    module_id: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FieldsArgs {
    module_id: String,
    /// The records whose values are read, at most 100.
    #[serde(default)]
    record_ids: Vec<Uuid>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FieldsSaveArgs {
    module_id: String,
    /// The whole list, in order.
    fields: Vec<OwnFieldArgs>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
struct OwnFieldArgs {
    /// A field that is there or was taken off; left out: a new one.
    #[serde(default)]
    key: Option<String>,
    /// 1 to 60 characters, unlike any other field's.
    name: String,
    /// Needed for a new field.
    #[serde(default, rename = "type")]
    kind: Option<OwnFieldTypeArg>,
    /// What a field of type choice offers, 1 to 50; left out: as it is.
    #[serde(default)]
    choices: Option<Vec<String>>,
}
#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
enum OwnFieldTypeArg {
    Text,
    Number,
    Date,
    YesNo,
    Choice,
    Link,
}
impl From<OwnFieldArgs> for own_fields::FieldInput {
    fn from(f: OwnFieldArgs) -> Self {
        use own_fields::FieldType as T;
        let kind = |k| match k {
            OwnFieldTypeArg::Text => T::Text,
            OwnFieldTypeArg::Number => T::Number,
            OwnFieldTypeArg::Date => T::Date,
            OwnFieldTypeArg::YesNo => T::YesNo,
            OwnFieldTypeArg::Choice => T::Choice,
            OwnFieldTypeArg::Link => T::Link,
        };
        Self {
            key: f.key,
            name: f.name,
            kind: f.kind.map(kind),
            choices: f.choices,
        }
    }
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FieldValuesArgs {
    module_id: String,
    /// The record, by the id the module's own tools give it.
    record_id: Uuid,
    /// By the field's key.
    values: serde_json::Map<String, Value>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SnapshotArgs {
    /// From jeeta_modules_snapshots.
    snapshot_id: Uuid,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CopyIdArgs {
    copy_id: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CopySaveArgs {
    /// The installed module (jeeta_modules_list).
    module_id: String,
    /// The copy to rename; left out: a new one.
    #[serde(default)]
    copy_id: Option<String>,
    /// What the business calls it, 1 to 60 characters, unlike any other copy of the module.
    name: String,
    /// The name its customers know the business by: what its calls and pages say. Left out: the
    /// business's own, or for a copy that stands, what it says now.
    #[serde(default)]
    business_name: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CopiesArgs {
    /// Only this module's.
    #[serde(default)]
    module_id: Option<String>,
    /// The last page's next.
    #[serde(default)]
    after: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CopyRestoreArgs {
    copy_id: String,
    #[serde(default)]
    name: Option<String>,
}
/// The tool that reaches into a copy; the handler lands the call there.
pub(crate) const COPY_DO: &str = "jeeta_modules_copy_do";
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CopyDoArgs {
    /// From jeeta_modules_copies.
    pub copy_id: String,
    /// The tool to use there, by its name.
    pub tool: String,
    /// What that tool takes.
    #[serde(default)]
    pub arguments: serde_json::Map<String, Value>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct QualityArgs {
    /// One module, with the reason for every answer.
    #[serde(default)]
    module_id: Option<String>,
}
/// One answer to a question every module answers.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub(super) struct AnswerArgs {
    state: StateArg,
    /// How it was tried, or what is missing: 1 to 300 characters.
    why: String,
}
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
enum StateArg {
    Met,
    Partly,
    Missing,
    /// Built, but nobody has seen it in real use.
    Unproven,
}
pub(super) fn answers(given: BTreeMap<String, AnswerArgs>) -> quality::Answers {
    use quality::State as S;
    let one = |a: AnswerArgs| quality::Answer {
        state: match a.state {
            StateArg::Met => S::Met,
            StateArg::Partly => S::Partly,
            StateArg::Missing => S::Missing,
            StateArg::Unproven => S::Unproven,
        },
        why: a.why,
    };
    given.into_iter().map(|(q, a)| (q, one(a))).collect()
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PinArgs {
    /// Ids of installed modules, each once, in the order they stand in the menu.
    module_ids: Vec<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
struct BlueprintArgs {
    id: String,
    name: String,
    description: String,
    version: String,
    requirements: Vec<String>,
    workflow: Vec<String>,
    #[serde(default)]
    builtin: bool,
    /// Record kinds the module takes in (see jeeta_flow_graph's kinds).
    #[serde(default)]
    consumes: Vec<String>,
    /// Record kinds the module puts out.
    #[serde(default)]
    produces: Vec<String>,
    /// The format of each kind it brings that is not one of Jeeta's (Jeeta's own have theirs, see
    /// jeeta_flow_graph's kinds[].fields): the fields a record of it carries. Records that do not
    /// fit are refused; a kind with no format is free.
    #[serde(default)]
    formats: Vec<FormatArgs>,
    /// What you answer for a module you made, by question (jeeta_modules_quality): usability,
    /// accessibility, maintainability, testability, reliability, performance.
    #[serde(default)]
    answers: BTreeMap<String, AnswerArgs>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
struct FormatArgs {
    kind: String,
    fields: Vec<FieldArgs>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
struct FieldArgs {
    /// lowercase letters, digits and _
    name: String,
    #[serde(rename = "type")]
    ty: FieldTypeArg,
    /// A record of the kind must carry it.
    #[serde(default)]
    required: bool,
    #[serde(default)]
    about: String,
}
#[derive(Deserialize, JsonSchema, Clone, Copy)]
#[schemars(inline)]
#[serde(rename_all = "snake_case")]
enum FieldTypeArg {
    Text,
    Number,
    Boolean,
    /// A day (2026-12-18) or an RFC 3339 moment.
    Date,
    List,
    Object,
    Any,
}
impl From<FieldTypeArg> for jt_app::usecases::formats::FieldType {
    fn from(t: FieldTypeArg) -> Self {
        use jt_app::usecases::formats::FieldType as T;
        match t {
            FieldTypeArg::Text => T::Text,
            FieldTypeArg::Number => T::Number,
            FieldTypeArg::Boolean => T::Boolean,
            FieldTypeArg::Date => T::Date,
            FieldTypeArg::List => T::List,
            FieldTypeArg::Object => T::Object,
            FieldTypeArg::Any => T::Any,
        }
    }
}
impl From<BlueprintArgs> for modules::Blueprint {
    fn from(b: BlueprintArgs) -> Self {
        Self {
            id: b.id,
            name: b.name,
            description: b.description,
            version: b.version,
            requirements: b.requirements,
            workflow: b.workflow,
            builtin: b.builtin,
            consumes: b.consumes,
            produces: b.produces,
            formats: b
                .formats
                .into_iter()
                .map(|f| jt_app::usecases::formats::Format {
                    kind: f.kind,
                    fields: f
                        .fields
                        .into_iter()
                        .map(|x| jt_app::usecases::formats::Field {
                            name: x.name,
                            ty: x.ty.into(),
                            required: x.required,
                            about: x.about,
                        })
                        .collect(),
                })
                .collect(),
            answers: answers(b.answers),
        }
    }
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct InstallArgs {
    module_id: String,
    blueprint: Option<BlueprintArgs>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
struct ConfigArgs {
    brief: String,
    agent_ids: Vec<Uuid>,
    capability_ids: Vec<Uuid>,
    /// What the module must achieve here and the number it is judged by. Left out: kept.
    #[serde(default)]
    goal: Option<GoalArgs>,
    /// The member who answers for the module's work (a user_id of jeeta_team_list); an empty
    /// string names nobody. Left out: kept.
    #[serde(default)]
    owner_user_id: Option<String>,
    /// The documents that say how the job is done here, the whole list. Left out: kept.
    #[serde(default)]
    links: Option<Vec<LinkArgs>>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
struct GoalArgs {
    /// What the module must achieve, one sentence, at most 300 characters.
    #[serde(default)]
    text: String,
    /// The number it is judged by, at most 120 characters.
    #[serde(default)]
    measure: String,
    /// The value aimed at, at most 60 characters.
    #[serde(default)]
    target: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
struct LinkArgs {
    /// At most 120 characters.
    title: String,
    /// An http or https address.
    url: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UpdateArgs {
    module_id: String,
    config: ConfigArgs,
    revision: u32,
}
fn list<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(v)?;
        to_json(&modules::list(d, c).await?)
    })
}
fn read_guide<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(v)?;
        to_json(&guide::guide(d, c).await?)
    })
}
fn install<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: InstallArgs = args(v)?;
        let mut out = modules::install(
            d,
            c,
            &a.module_id,
            modules::InstallInput {
                blueprint: a.blueprint.map(Into::into),
            },
        )
        .await?;
        // The module just added; the whole registry is `modules.list`'s.
        out.modules.retain(|m| m.blueprint.id == a.module_id);
        to_json(&serde_json::json!({
            "module": out.modules.pop(),
            "availability": out.availability.remove(&a.module_id),
        }))
    })
}
fn update<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: UpdateArgs = args(v)?;
        let (config, keep) = config_of(a.config)?;
        let revision = a.revision;
        let input = modules::UpdateInput { config, revision };
        to_json(&modules::update_keeping(d, c, &a.module_id, input, keep).await?)
    })
}
/// The configuration an agent gives, and which of its parts it left out to keep.
fn config_of(a: ConfigArgs) -> Result<(modules::ModuleConfig, modules::Keep), AppError> {
    let keep = modules::Keep {
        goal: a.goal.is_none(),
        owner: a.owner_user_id.is_none(),
        links: a.links.is_none(),
    };
    let owner = match a.owner_user_id.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(id) => Some(UserId(Uuid::parse_str(id).map_err(|_| {
            AppError::validation(
                "owner_user_id is a member's user_id",
                json!({"field":"owner_user_id"}),
            )
        })?)),
    };
    let links = a.links.unwrap_or_default().into_iter();
    let config = modules::ModuleConfig {
        brief: a.brief,
        agent_ids: a.agent_ids.into_iter().map(AgentConnectionId).collect(),
        capability_ids: a.capability_ids.into_iter().map(CapabilityId).collect(),
        seat: Vec::new(),
        goal: a.goal.map(|g| modules::Goal {
            text: g.text,
            measure: g.measure,
            target: g.target,
        }),
        owner,
        links: links
            .map(|l| modules::DocLink {
                title: l.title,
                url: l.url,
            })
            .collect(),
        rules: Default::default(),
    };
    Ok((config, keep))
}
fn copy_save<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let CopySaveArgs {
            module_id,
            copy_id,
            name,
            business_name,
        } = args(v)?;
        let input = copies::SaveInput {
            copy_id,
            name,
            business_name,
        };
        to_json(&copies::save(d, c, &module_id, input).await?)
    })
}
fn copies_list<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let CopiesArgs { module_id, after } = args(v)?;
        to_json(&copies::list(d, c, copies::ListInput { module_id, after }).await?)
    })
}
fn copy_restore<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let CopyRestoreArgs { copy_id, name } = args(v)?;
        to_json(&copies::restore(d, c, &copy_id, copies::RestoreInput { name }).await?)
    })
}
fn snapshots<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let IdArgs { module_id } = args(v)?;
        to_json(&records::snapshots(d, c, &module_id).await?)
    })
}
fn snapshot_take<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let IdArgs { module_id } = args(v)?;
        to_json(&records::snapshot_take(d, c, &module_id).await?)
    })
}
fn snapshot_check<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let SnapshotArgs { snapshot_id } = args(v)?;
        to_json(&records::snapshot_check(d, c, snapshot_id).await?)
    })
}
fn fields<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let FieldsArgs {
            module_id,
            record_ids,
        } = args(v)?;
        let input = own_fields::FieldsInput { record_ids };
        to_json(&own_fields::read(d, c, &module_id, input).await?)
    })
}
fn fields_save<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let FieldsSaveArgs { module_id, fields } = args(v)?;
        let fields = fields.into_iter().map(Into::into).collect();
        let input = own_fields::FieldsSaveInput { fields };
        to_json(&own_fields::save(d, c, &module_id, input).await?)
    })
}
fn field_values_save<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: FieldValuesArgs = args(v)?;
        let input = own_fields::ValuesSaveInput { values: a.values };
        to_json(&own_fields::save_values(d, c, &a.module_id, a.record_id, input).await?)
    })
}
fn versions<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let IdArgs { module_id } = args(v)?;
        to_json(&releases::versions(d, c, &module_id).await?)
    })
}
fn copy_remove<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let CopyIdArgs { copy_id } = args(v)?;
        to_json(&copies::remove(d, c, &copy_id).await?)
    })
}
fn pin<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let PinArgs { module_ids } = args(v)?;
        let out = modules::pin(d, c, modules::PinInput { module_ids }).await?;
        to_json(&serde_json::json!({ "pinned": out.pinned }))
    })
}
fn remove<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: IdArgs = args(v)?;
        to_json(&modules::remove(d, c, &a.module_id).await?)
    })
}
fn quality<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: QualityArgs = args(v)?;
        let found = quality::read(d, c, a.module_id.as_deref()).await?;
        if a.module_id.is_some() {
            return to_json(&found);
        }
        // Every module's reasons at once are more than an agent reads: the states alone.
        let rows = found.into_iter().map(|m| {
            let states: serde_json::Map<String, Value> = m
                .answers
                .iter()
                .map(|a| (a.question.to_owned(), json!(a.state)))
                .collect();
            json!({"module_id":m.module_id,"name":m.name,"met":m.met,"answers":states})
        });
        to_json(&rows.collect::<Vec<_>>())
    })
}
