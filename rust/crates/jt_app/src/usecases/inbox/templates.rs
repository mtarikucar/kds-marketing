//! WhatsApp message templates (`inbox.whatsapp_templates.*`): texts Meta approves beforehand and
//! delivers at any time, also when the customer last wrote more than 24 hours ago.
//!
//! Meta holds the templates; Jeeta keeps no copy. [`list`] reads them from every connected
//! WhatsApp number's account, [`create`] sends a new one for Meta's approval and [`delete`] takes
//! one away. A reply names a template ([`TemplateInput`]); [`resolve`] reads it from Meta once
//! more before anything is queued, so one that is not approved, or whose text changed, never
//! goes out on an old copy. When it may go to a person is the reply's own fence (`super::replies`).

use std::collections::BTreeMap;
use std::sync::Arc;

use jt_capability::{Capability, CapabilityId, EffectiveStatus, effective_status};
use jt_connector::{Credential, provider_for_kind};
use jt_inbox::{check_template, fill_template, template_value, template_variables};
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::record;
use super::replies::Target;
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::connectors::{MessageTemplate, MessagingSender, OutboundTemplate, TemplateDraft};
use crate::ports::{CapabilityFilter, TenantRepos};
use crate::usecases::Deps;
use crate::usecases::connector::{adapter_public, open_credential, provider_error};

/// The one kind that has templates.
pub(crate) const KIND: &str = "whatsapp_cloud";

fn refused(field: &str, reason: &str) -> AppError {
    refused_naming(field, reason, &[])
}

/// [`refused`], naming what is missing or meant (`names`), and saying what to do next.
fn refused_naming(field: &str, reason: &str, names: &[String]) -> AppError {
    let next = match reason {
        "template_not_found" => "no such template at Meta: read the list of templates again",
        "template_not_approved" => {
            "Meta has not approved this template, or has stopped it: pick one that is usable"
        }
        "template_not_plain" => {
            "this template takes a picture, a code or a link's variable: send it from WhatsApp \
             Manager, or pick one that is usable"
        }
        "template_only_on_whatsapp" => "a template goes in a WhatsApp Business conversation only",
        "template_value_missing" => "give a value for every variable of the template",
        "template_variable_unknown" => "the template has no such variable: leave it out",
        "several_whatsapp_numbers" => "several WhatsApp numbers are connected: name one",
        "no_whatsapp_number" => "connect a WhatsApp Business number first",
        "template_name_invalid" => "a name takes small letters, digits and _ only",
        "template_language_invalid" => "name the language as Meta does: tr, en, en_US",
        "template_body_length" => "write a text within the length Meta takes",
        "template_footer_invalid" => "write a shorter footer, with no variable in it",
        "template_variable_invalid" => {
            "write variables as {{customer_name}}, or all as {{1}}, {{2}} in order"
        }
        "template_variable_at_edge" => "put words before the first and after the last variable",
        "template_example_missing" => "give an example for every variable",
        other => other,
    };
    let mut details = json!({ "field": field, "reason": reason });
    if !names.is_empty() {
        details["names"] = json!(names);
    }
    AppError::validation(next, details)
}

/// A connected WhatsApp number and what a call to its account needs.
struct Account {
    capability: Capability,
    credential: Credential,
}

impl Account {
    async fn open(
        deps: &Deps,
        r: &mut dyn TenantRepos,
        capability: Capability,
    ) -> Result<Account, AppError> {
        let sealed = r
            .capabilities()
            .read_sealed(capability.id)
            .await?
            .ok_or_else(|| AppError::conflict("capability_down"))?;
        Ok(Account {
            credential: open_credential(deps, capability.workspace_id, &sealed)?,
            capability,
        })
    }

    fn sender(deps: &Deps) -> Result<Arc<dyn MessagingSender>, AppError> {
        provider_for_kind(KIND)
            .and_then(|provider| deps.connectors.messaging(provider))
            .ok_or_else(|| AppError::conflict("connector_unavailable"))
    }

    async fn templates(
        &self,
        deps: &Deps,
        name: Option<&str>,
    ) -> Result<Vec<MessageTemplate>, AppError> {
        Account::sender(deps)?
            .templates(&self.credential, &adapter_public(&self.capability), name)
            .await
            .map(Option::unwrap_or_default)
            .map_err(failed)
    }

    /// The template called `name` in `language`, as Meta holds it now.
    async fn template(
        &self,
        deps: &Deps,
        name: &str,
        language: &str,
    ) -> Result<MessageTemplate, AppError> {
        self.templates(deps, Some(name))
            .await?
            .into_iter()
            .find(|t| t.language == language)
            .ok_or_else(|| refused("template", "template_not_found"))
    }
}

fn failed(e: jt_connector::ConnectorError) -> AppError {
    provider_error(jt_connector::Provider::Meta, e)
}

/// The connected WhatsApp numbers, or the one `only` names.
async fn numbers(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    only: Option<CapabilityId>,
) -> Result<Vec<Capability>, AppError> {
    Ok(r.capabilities()
        .list(CapabilityFilter {
            kind: Some(KIND),
            ..Default::default()
        })
        .await?
        .into_iter()
        .filter(|c| {
            effective_status(c, ctx.now) == EffectiveStatus::Verified
                && c.has_sealed_config
                && only.is_none_or(|id| c.id == id)
        })
        .collect())
}

/// The number a new or a deleted template is for: the one named, or the only one.
async fn one(deps: &Deps, ctx: &Ctx, named: Option<CapabilityId>) -> Result<Account, AppError> {
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut found = numbers(r.as_mut(), ctx, named).await?;
    if found.len() > 1 {
        let names: Vec<String> = found
            .iter()
            .map(|c| format!("{} ({})", c.name, c.id))
            .collect();
        return Err(refused_naming(
            "capability_id",
            "several_whatsapp_numbers",
            &names,
        ));
    }
    let number = found
        .pop()
        .ok_or_else(|| refused("capability_id", "no_whatsapp_number"))?;
    Account::open(deps, r.as_mut(), number).await
}

/// Why a template cannot be sent, whoever it is for; `None` when it can.
fn unusable(t: &MessageTemplate) -> Option<&'static str> {
    if t.status != "approved" {
        Some("template_not_approved")
    } else if t.plain {
        None
    } else {
        Some("template_not_plain")
    }
}

/// A template as it is listed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TemplateOut {
    #[serde(flatten)]
    pub template: MessageTemplate,
    /// Whether it can be sent now.
    pub usable: bool,
    /// Why not: `template_not_approved`, or `template_not_plain` (it needs a picture, a link's
    /// variable or a code, which Jeeta does not fill).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
}

/// One WhatsApp number's templates, or why they could not be read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AccountOut {
    pub capability_id: CapabilityId,
    pub name: String,
    pub templates: Vec<TemplateOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ListOut {
    pub accounts: Vec<AccountOut>,
}

/// The templates of every connected WhatsApp number, read from Meta now. A number whose account
/// does not answer says why and hides no other.
pub async fn list(deps: &Deps, ctx: &Ctx) -> Result<ListOut, AppError> {
    ctx.require(Permission::InboxWork)?;
    let mut open = Vec::new();
    {
        let mut r = deps.uow.tenant(ctx.workspace_id).await?;
        for number in numbers(r.as_mut(), ctx, None).await? {
            let (id, name) = (number.id, number.name.clone());
            open.push((id, name, Account::open(deps, r.as_mut(), number).await));
        }
    }
    let mut accounts = Vec::with_capacity(open.len());
    for (capability_id, name, account) in open {
        let read = match account {
            Ok(account) => account.templates(deps, None).await,
            Err(e) => Err(e),
        };
        let (templates, error) = match read {
            Ok(templates) => (templates, None),
            Err(e) => {
                let why = e.details["reason"].as_str().unwrap_or(&e.message);
                (Vec::new(), Some(why.to_owned()))
            }
        };
        accounts.push(AccountOut {
            capability_id,
            name,
            templates: templates
                .into_iter()
                .map(|template| {
                    let reason = unusable(&template);
                    TemplateOut {
                        usable: reason.is_none(),
                        reason,
                        template,
                    }
                })
                .collect(),
            error,
        });
    }
    Ok(ListOut { accounts })
}

/// What a template is for, in Meta's words. Meta reads the text itself and may file a utility
/// template as marketing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    /// About an order, a booking or a request of the customer's own.
    Utility,
    /// An offer or news.
    Marketing,
}

impl Category {
    const fn key(self) -> &'static str {
        match self {
            Category::Utility => "utility",
            Category::Marketing => "marketing",
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateInput {
    /// The WhatsApp number; may be left out when only one is connected.
    #[serde(default)]
    pub capability_id: Option<CapabilityId>,
    pub name: String,
    pub language: String,
    pub category: Category,
    pub body: String,
    #[serde(default)]
    pub footer: Option<String>,
    /// An example of every variable in the body, which Meta's reviewers read.
    #[serde(default)]
    pub examples: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CreatedOut {
    pub id: String,
    pub name: String,
    pub language: String,
    /// `pending` while Meta reviews it.
    pub status: String,
}

/// Sends a new template for Meta's approval, once: an answer that was lost is not asked again.
pub async fn create(deps: &Deps, ctx: &Ctx, input: CreateInput) -> Result<CreatedOut, AppError> {
    ctx.require(Permission::InboxManage)?;
    let body = input.body.trim().to_owned();
    let footer = input
        .footer
        .map(|f| f.trim().to_owned())
        .filter(|f| !f.is_empty());
    check_template(
        &input.name,
        &input.language,
        &body,
        footer.as_deref(),
        &input.examples,
    )
    .map_err(|fault| refused(fault.field, fault.reason))?;
    let account = one(deps, ctx, input.capability_id).await?;
    let examples = template_variables(&body)
        .into_iter()
        .map(|name| {
            let example = template_value(&input.examples[&name]);
            (name, example)
        })
        .collect();
    let draft = TemplateDraft {
        name: input.name,
        language: input.language,
        category: input.category.key().to_owned(),
        body,
        footer,
        examples,
    };
    let (id, status) = Account::sender(deps)?
        .create_template(
            &account.credential,
            &adapter_public(&account.capability),
            &draft,
        )
        .await
        .map_err(failed)?;
    written(
        deps,
        ctx,
        "inbox.whatsapp_template.created",
        &account,
        json!({
            "template_id": id,
            "name": draft.name,
            "language": draft.language,
            "category": draft.category,
        }),
    )
    .await?;
    Ok(CreatedOut {
        id,
        name: draft.name,
        language: draft.language,
        status,
    })
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteInput {
    #[serde(default)]
    pub capability_id: Option<CapabilityId>,
    pub name: String,
    pub language: String,
}

/// Deletes the template `name` in `language` at Meta; its other languages stay.
pub async fn delete(deps: &Deps, ctx: &Ctx, input: DeleteInput) -> Result<Value, AppError> {
    ctx.require(Permission::InboxManage)?;
    let account = one(deps, ctx, input.capability_id).await?;
    let template = account.template(deps, &input.name, &input.language).await?;
    Account::sender(deps)?
        .delete_template(
            &account.credential,
            &adapter_public(&account.capability),
            &template.id,
            &template.name,
        )
        .await
        .map_err(failed)?;
    written(
        deps,
        ctx,
        "inbox.whatsapp_template.deleted",
        &account,
        json!({
            "template_id": template.id,
            "name": template.name,
            "language": template.language,
        }),
    )
    .await?;
    Ok(json!({ "deleted": true }))
}

async fn written(
    deps: &Deps,
    ctx: &Ctx,
    action: &str,
    account: &Account,
    payload: Value,
) -> Result<(), AppError> {
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let id = account.capability.id;
    record(r.as_mut(), ctx, action, "capability", id, payload).await?;
    r.commit().await
}

/// The template a reply goes as, and what its variables say.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateInput {
    pub name: String,
    pub language: String,
    #[serde(default)]
    pub values: BTreeMap<String, String>,
    /// Filled by [`resolve`] only.
    #[serde(skip)]
    pub(crate) resolved: Option<Resolved>,
}

/// A template read from Meta and filled: what goes out and how the conversation shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Resolved {
    pub name: String,
    pub language: String,
    pub category: String,
    pub values: Vec<(String, String)>,
    /// Header, body and footer with the values in: the message's text in the conversation.
    #[serde(skip)]
    pub text: String,
}

impl Resolved {
    /// The template queued send `intent` carries.
    pub(crate) fn of_intent(intent: &Value) -> Result<Option<Resolved>, AppError> {
        intent
            .get("template")
            .map(|t| serde_json::from_value(t.clone()).map_err(AppError::from))
            .transpose()
    }

    pub(crate) fn outbound(self) -> OutboundTemplate {
        OutboundTemplate {
            name: self.name,
            language: self.language,
            values: self.values,
        }
    }
}

/// Reads the template `input` names from the account `target` is written from, and fills it.
pub(crate) async fn resolve(
    deps: &Deps,
    ctx: &Ctx,
    target: &Target,
    input: &TemplateInput,
) -> Result<Resolved, AppError> {
    let account = {
        let mut r = deps.uow.tenant(ctx.workspace_id).await?;
        let capability = match target {
            Target::Conversation(id) => {
                let c = r
                    .conversations()
                    .get(*id)
                    .await?
                    .ok_or_else(|| AppError::not_found("no such conversation"))?;
                if c.kind_key != KIND {
                    return Err(refused("template", "template_only_on_whatsapp"));
                }
                numbers(r.as_mut(), ctx, Some(c.capability_id)).await?.pop()
            }
            Target::Person(_, jt_inbox::Channel::WhatsApp) => {
                numbers(r.as_mut(), ctx, None).await?.pop()
            }
            Target::Person(..) | Target::PersonVia(..) => {
                return Err(refused("template", "template_only_on_whatsapp"));
            }
        };
        let capability = capability.ok_or_else(|| super::replies::refused("capability_down"))?;
        Account::open(deps, r.as_mut(), capability).await?
    };
    let template = account
        .template(deps, input.name.trim(), input.language.trim())
        .await?;
    if let Some(reason) = unusable(&template) {
        return Err(refused("template", reason));
    }
    let values: BTreeMap<String, String> = input
        .values
        .iter()
        .map(|(name, value)| (name.clone(), template_value(value)))
        .filter(|(_, value)| !value.is_empty())
        .collect();
    let missing: Vec<String> = template
        .variables
        .iter()
        .filter(|v| !values.contains_key(*v))
        .cloned()
        .collect();
    if !missing.is_empty() {
        return Err(refused_naming(
            "template",
            "template_value_missing",
            &missing,
        ));
    }
    let unknown: Vec<String> = values
        .keys()
        .filter(|v| !template.variables.contains(v))
        .cloned()
        .collect();
    if !unknown.is_empty() {
        return Err(refused_naming(
            "template",
            "template_variable_unknown",
            &unknown,
        ));
    }
    let body = fill_template(&template.body, &values);
    let text = [template.header, Some(body), template.footer]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n\n");
    Ok(Resolved {
        values: template
            .variables
            .iter()
            .map(|v| (v.clone(), values[v].clone()))
            .collect(),
        name: template.name,
        language: template.language,
        category: template.category,
        text,
    })
}
