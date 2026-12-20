//! Declarative workspace modules; bindings do not expand API-key permissions.
use super::{NoArgs, ToolDef, args, to_json};
use crate::registry::{ToolFuture, schema_for};
use jt_app::{
    ctx::Ctx,
    usecases::{Deps, modules},
};
use jt_capability::CapabilityId;
use jt_tenancy::{AgentConnectionId, Permission};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;
pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            use_case: "modules.list",
            description: "List workspace blueprints, briefs, assigned agents and capability bindings. Assignments do not grant permissions. [risk: READ]",
            permissions: &[Permission::WorkspaceRead],
            schema: schema_for::<NoArgs>,
            run: list,
        },
        ToolDef {
            use_case: "modules.install",
            description: "Install an existing or bounded custom declarative blueprint. A custom blueprint may declare consumes and produces (record kinds: knowledge, trend, idea, olay, material, content_package, post, result, engagement, lead, person, sale, design, learning, brief): the module graph then connects it to every installed module that produces what it consumes or consumes what it produces (jeeta_flow_graph). Does not execute code or grant permissions. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<InstallArgs>,
            run: install,
        },
        ToolDef {
            use_case: "modules.update",
            description: "Update a module brief and existing agent/capability bindings at its revision. Does not grant permissions. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<UpdateArgs>,
            run: update,
        },
        ToolDef {
            use_case: "modules.remove",
            description: "Remove an optional module from navigation, preserving its data and ongoing jobs. Inbox and the knowledge base cannot be removed. [risk: WRITE]",
            permissions: &[Permission::CapabilitiesManage],
            schema: schema_for::<IdArgs>,
            run: remove,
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
fn install<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: InstallArgs = args(v)?;
        to_json(
            &modules::install(
                d,
                c,
                &a.module_id,
                modules::InstallInput {
                    blueprint: a.blueprint.map(Into::into),
                },
            )
            .await?,
        )
    })
}
fn update<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: UpdateArgs = args(v)?;
        to_json(
            &modules::update(
                d,
                c,
                &a.module_id,
                modules::UpdateInput {
                    config: modules::ModuleConfig {
                        brief: a.config.brief,
                        agent_ids: a
                            .config
                            .agent_ids
                            .into_iter()
                            .map(AgentConnectionId)
                            .collect(),
                        capability_ids: a
                            .config
                            .capability_ids
                            .into_iter()
                            .map(CapabilityId)
                            .collect(),
                        seat: Vec::new(),
                        rules: Default::default(),
                    },
                    revision: a.revision,
                },
            )
            .await?,
        )
    })
}
fn remove<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let a: IdArgs = args(v)?;
        to_json(&modules::remove(d, c, &a.module_id).await?)
    })
}
