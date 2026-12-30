//! WhatsApp message templates on the WhatsApp Business account (WABA) of a `whatsapp_cloud`
//! number: read (`GET /{waba}/message_templates`), sent for Meta's approval (`POST` there),
//! deleted (`DELETE` there, by `hsm_id` and `name`, one language only), and sent to a person
//! (`POST /{phone_number_id}/messages` with `type: template`)
//! (<https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/overview>,
//! <https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/template-management/>).
//!
//! Named parameters are newer than the oldest Graph version the Meta app may name, so the calls
//! go out on the version the ads calls use ([`MetaConnector::ads_app`]).

use jt_app::ports::connectors::{
    MessageTemplate, OutboundTemplate, SendReceipt, TemplateDraft, named_variables,
    template_variables,
};
use jt_connector::{ConnectorError, Credential};
use jt_outbound::Method;
use serde_json::{Value, json};

use crate::MetaConnector;
use crate::credential::{MetaCred, kind_of};
use crate::graph::{Body, missing, node, text};
use crate::messaging::whatsapp_address;

const FIELDS: &str = "id,name,language,category,status,rejected_reason,components";

/// The number, its token and its account; `None` for a kind that has no templates.
struct Account<'a> {
    phone_number_id: &'a str,
    token: &'a str,
    waba_id: Option<&'a str>,
}

impl<'a> Account<'a> {
    fn of(cred: &'a Credential, public: &Value) -> Result<Option<Account<'a>>, ConnectorError> {
        if kind_of(public)? != "whatsapp_cloud" {
            return Ok(None);
        }
        match MetaCred::of(cred, "use message templates")? {
            MetaCred::WhatsApp {
                phone_number_id,
                token,
                waba_id,
            } => Ok(Some(Account {
                phone_number_id,
                token,
                waba_id,
            })),
            _ => Ok(None),
        }
    }

    fn need(cred: &'a Credential, public: &Value) -> Result<Account<'a>, ConnectorError> {
        Account::of(cred, public)?
            .ok_or_else(|| ConnectorError::permanent("only a WhatsApp number has templates"))
    }

    fn waba(&self) -> Result<&'a str, ConnectorError> {
        node(self.waba_id.ok_or_else(|| {
            ConnectorError::permanent(
                "the WhatsApp Business account of this number is not known: connect the number again by signing in with Meta, not with a pasted token",
            )
        })?)
    }
}

/// The account's templates, those called exactly `name` when given; `None` for another kind.
pub(crate) async fn list(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    name: Option<&str>,
) -> Result<Option<Vec<MessageTemplate>>, ConnectorError> {
    let Some(account) = Account::of(cred, public)? else {
        return Ok(None);
    };
    let app = connector.ads_app()?;
    let mut query = vec![("fields", FIELDS), ("limit", "100")];
    query.extend(name.map(|n| ("name", n)));
    let rows = connector
        .graph_pages(
            &app,
            account.token,
            &[account.waba()?, "message_templates"],
            &query,
        )
        .await?;
    // Meta's `name` filter also answers names that only contain it.
    Ok(Some(
        rows.iter()
            .filter_map(read)
            .filter(|t| name.is_none_or(|n| t.name == n))
            .collect(),
    ))
}

/// A template of Meta's list; `None` for a row without an id, a name or a language.
fn read(row: &Value) -> Option<MessageTemplate> {
    let word = |key: &str| text(&row[key]).map(|w| w.to_lowercase());
    let category = word("category").unwrap_or_default();
    let mut out = MessageTemplate {
        id: text(&row["id"])?,
        name: text(&row["name"])?,
        language: text(&row["language"])?,
        plain: category != "authentication",
        category,
        status: word("status").unwrap_or_default(),
        // Meta says `NONE` for one it did not reject.
        rejected_reason: word("rejected_reason").filter(|r| r != "none"),
        header: None,
        body: String::new(),
        footer: None,
        variables: Vec::new(),
    };
    for part in row["components"].as_array().into_iter().flatten() {
        let words = part["text"].as_str().map(str::to_owned);
        match part["type"]
            .as_str()
            .map(str::to_ascii_uppercase)
            .as_deref()
        {
            Some("BODY") => out.body = words.unwrap_or_default(),
            Some("FOOTER") => out.footer = words,
            Some("HEADER") => {
                let plain = part["format"]
                    .as_str()
                    .is_some_and(|f| f.eq_ignore_ascii_case("text"))
                    && words.as_deref().is_some_and(|w| !w.contains("{{"));
                out.plain &= plain;
                out.header = words;
            }
            Some("BUTTONS") => {
                out.plain &= part["buttons"].as_array().is_some_and(|buttons| {
                    buttons.iter().all(|b| {
                        let kind = b["type"].as_str().unwrap_or_default();
                        ["QUICK_REPLY", "PHONE_NUMBER"]
                            .iter()
                            .any(|k| kind.eq_ignore_ascii_case(k))
                            || (kind.eq_ignore_ascii_case("URL")
                                && b["url"].as_str().is_some_and(|u| !u.contains("{{")))
                    })
                });
            }
            _ => out.plain = false,
        }
    }
    out.plain &= !out.body.is_empty();
    out.variables = template_variables(&out.body);
    Some(out)
}

/// Sends `draft` for approval; its id and its status, in lowercase.
pub(crate) async fn create(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    draft: &TemplateDraft,
) -> Result<(String, String), ConnectorError> {
    let account = Account::need(cred, public)?;
    let names: Vec<String> = draft.examples.iter().map(|(k, _)| k.clone()).collect();
    let named = named_variables(&names);
    let mut body = json!({ "type": "BODY", "text": draft.body });
    if named {
        body["example"] = json!({ "body_text_named_params": draft
            .examples
            .iter()
            .map(|(k, v)| json!({ "param_name": k, "example": v }))
            .collect::<Vec<_>>() });
    } else if !names.is_empty() {
        let row: Vec<&String> = draft.examples.iter().map(|(_, v)| v).collect();
        body["example"] = json!({ "body_text": [row] });
    }
    let mut components = vec![body];
    if let Some(footer) = &draft.footer {
        components.push(json!({ "type": "FOOTER", "text": footer }));
    }
    let app = connector.ads_app()?;
    let answer = connector
        .graph_post_once(
            &app,
            account.token,
            &[account.waba()?, "message_templates"],
            &[],
            json!({
                "name": draft.name,
                "language": draft.language,
                "category": draft.category.to_uppercase(),
                "parameter_format": if named { "NAMED" } else { "POSITIONAL" },
                "components": components,
            }),
        )
        .await?;
    Ok((
        text(&answer["id"]).ok_or_else(|| missing("template id"))?,
        text(&answer["status"]).map_or_else(|| "pending".into(), |s| s.to_lowercase()),
    ))
}

pub(crate) async fn delete(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    id: &str,
    name: &str,
) -> Result<(), ConnectorError> {
    let account = Account::need(cred, public)?;
    let app = connector.ads_app()?;
    let url = connector.graph_url(
        &app.version,
        &[account.waba()?, "message_templates"],
        &[("hsm_id", node(id)?), ("name", name)],
    );
    let answer = connector
        .call(Method::DELETE, url, app.auth(account.token), Body::Empty)
        .await?;
    if answer["success"] == false {
        return Err(ConnectorError::permanent(
            "Meta did not delete the template",
        ));
    }
    Ok(())
}

pub(crate) async fn send(
    connector: &MetaConnector,
    cred: &Credential,
    public: &Value,
    recipient: &str,
    template: &OutboundTemplate,
) -> Result<SendReceipt, ConnectorError> {
    let account = Account::need(cred, public)?;
    if recipient.trim().is_empty() {
        return Err(ConnectorError::permanent("no recipient"));
    }
    let names: Vec<String> = template.values.iter().map(|(k, _)| k.clone()).collect();
    let named = named_variables(&names);
    let mut words = json!({
        "name": template.name,
        "language": { "code": template.language },
    });
    if !template.values.is_empty() {
        let parameters: Vec<Value> = template
            .values
            .iter()
            .map(|(name, value)| {
                let mut one = json!({ "type": "text", "text": value });
                if named {
                    one["parameter_name"] = json!(name);
                }
                one
            })
            .collect();
        words["components"] = json!([{ "type": "body", "parameters": parameters }]);
    }
    let mut message = json!({
        "messaging_product": "whatsapp",
        "recipient_type": "individual",
        "type": "template",
        "template": words,
    });
    message[whatsapp_address(recipient)] = json!(recipient);
    let app = connector.ads_app()?;
    let answer = connector
        // Each delivery is paid and read by a customer: an answer that says neither yes nor
        // no is unknown, never a failure to repeat.
        .graph_post_once(
            &app,
            account.token,
            &[node(account.phone_number_id)?, "messages"],
            &[],
            message,
        )
        .await?;
    let id = answer["messages"]
        .as_array()
        .and_then(|m| m.first())
        .and_then(|m| text(&m["id"]))
        .ok_or_else(|| missing("message id"))?;
    Ok(SendReceipt {
        provider_id: id,
        cost_minor: None,
    })
}
