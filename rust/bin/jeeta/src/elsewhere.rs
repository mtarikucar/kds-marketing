//! The business's other systems, as a local copy's director and its modules read them
//! ([`crate::config::DIRECTOR_READS`]). They have an egress of their own that knows only these
//! hosts: the copy itself still reaches nothing outside.

use std::sync::Arc;
use std::time::{Duration, Instant};

use jt_app::error::AppError;
use jt_app::ports::shop::{ShopCall, ShopClient, ShopError};
use jt_connector::Credential;
use jt_mcp_client::McpClient;
use jt_outbound::Egress;
use jt_tenancy::WorkspaceId;
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::config::System;

/// How long a system's list of tools is taken as known.
const KNOWN: Duration = Duration::from_secs(10 * 60);

pub struct Elsewhere {
    systems: Vec<System>,
    /// Names never called, as a tool or anywhere in its arguments.
    never: Vec<String>,
    egress: Arc<Egress>,
    client: McpClient,
    tools: Mutex<Option<(Instant, Vec<Value>)>>,
}

impl Elsewhere {
    pub fn new(systems: Vec<System>, never: Vec<String>) -> Elsewhere {
        let egress = Arc::new(Egress::new(&[]));
        Elsewhere {
            systems,
            never,
            client: McpClient::new(egress.clone()),
            egress,
            tools: Mutex::default(),
        }
    }

    pub fn names(&self) -> Vec<String> {
        self.systems.iter().map(|s| s.name.clone()).collect()
    }

    /// The system and the tool that `<name>:<tool>` means.
    pub fn of<'a>(&self, tool: &'a str) -> Option<(&System, &'a str)> {
        let (name, tool) = tool.split_once(':')?;
        let system = self.systems.iter().find(|s| s.name == name)?;
        Some((system, tool))
    }

    fn closed(&self, tool: &str, arguments: &Value) -> Option<&String> {
        fn says(v: &Value, name: &str) -> bool {
            match v {
                Value::String(s) => s.trim() == name,
                Value::Array(a) => a.iter().any(|v| says(v, name)),
                Value::Object(o) => o.values().any(|v| says(v, name)),
                _ => false,
            }
        }
        let mut never = self.never.iter();
        never.find(|name| *name == tool || says(arguments, name))
    }

    /// The key is read each time, so that a new one needs no restart.
    fn key(&self, ws: WorkspaceId, s: &System) -> Result<Credential, AppError> {
        let host = s.url.host_str().unwrap_or_default();
        self.egress.allow_tenant_host(ws, host);
        let token = std::fs::read_to_string(&s.key_file)
            .map_err(|_| refused(format!("{} sisteminin anahtarı okunamadı", s.name)))?;
        Ok(Credential::Bearer {
            token: token.trim().to_owned(),
        })
    }

    /// Each system with its tools; one that does not answer says so and is asked again next time.
    pub async fn list(&self, ws: WorkspaceId) -> Vec<Value> {
        let mut known = self.tools.lock().await;
        if let Some((at, tools)) = &*known
            && at.elapsed() < KNOWN
        {
            return tools.clone();
        }
        let (mut out, mut whole) = (vec![], true);
        for s in &self.systems {
            let tools = match self.key(ws, s) {
                Ok(key) => self
                    .client
                    .describe_tools(ws, &s.url, &key)
                    .await
                    .map_err(|e| said(s, &e)),
                Err(e) => Err(e),
            };
            out.push(match tools {
                Ok(tools) => json!({"name": s.name, "tools": tools.iter().map(|t| json!({"name": t["name"], "description": t["description"], "input": t["inputSchema"]})).collect::<Vec<_>>()}),
                Err(e) => {
                    whole = false;
                    json!({"name": s.name, "tools": [], "error": e.message})
                }
            });
        }
        if whole {
            *known = Some((Instant::now(), out.clone()));
        }
        out
    }

    pub async fn call(
        &self,
        ws: WorkspaceId,
        s: &System,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, AppError> {
        if let Some(name) = self.closed(tool, &arguments) {
            return Err(refused(format!("{}: {name} direktöre kapalı", s.name)));
        }
        let key = self.key(ws, s)?;
        let call = ShopCall {
            tool: tool.to_owned(),
            arguments,
        };
        let answer = self
            .client
            .call_tool(ws, &s.url, &key, &call)
            .await
            .map_err(|e| said(s, &e))?;
        read(&answer).map_err(|why| refused(format!("{}: {why}", s.name)))
    }
}

/// What a tool's result says: its structured form, or its text, as JSON where it is JSON.
fn read(answer: &Value) -> Result<Value, String> {
    let text = answer["content"][0]["text"].as_str().unwrap_or_default();
    if answer["isError"] == true {
        return Err(text.chars().take(500).collect());
    }
    if answer["structuredContent"].is_object() {
        return Ok(answer["structuredContent"].clone());
    }
    Ok(serde_json::from_str(text).unwrap_or_else(|_| json!(text)))
}

fn refused(why: String) -> AppError {
    AppError::validation(why, json!({ "director": true }))
}
fn said(s: &System, e: &ShopError) -> AppError {
    refused(format!("{} okunamadı ({})", s.name, e.key()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_is_read_from_its_structure_or_its_text() {
        let text = |t: &str| json!({"content": [{"type": "text", "text": t}]});
        assert_eq!(read(&text("{\"a\":1}")).unwrap(), json!({"a": 1}));
        assert_eq!(read(&text("yok")).unwrap(), json!("yok"));
        assert_eq!(
            read(&json!({"structuredContent": {"b": 2}})).unwrap(),
            json!({"b": 2})
        );
        let mut failed = text("olmaz");
        failed["isError"] = json!(true);
        assert_eq!(read(&failed).unwrap_err(), "olmaz");
    }

    #[test]
    fn only_a_named_system_is_meant() {
        let all = Elsewhere::new(
            vec![System {
                name: "dukkan".into(),
                url: "https://dukkan.example/mcp".parse().unwrap(),
                key_file: "/yok".into(),
            }],
            vec!["kartlar".into()],
        );
        assert_eq!(all.of("dukkan:siparisler").unwrap().1, "siparisler");
        assert!(all.closed("kartlar", &json!({})).is_some());
        assert!(all.closed("cagir", &json!({"id": "kartlar"})).is_some());
        assert!(all.closed("cagir", &json!({"id": "siparisler"})).is_none());
        assert!(all.of("baska:siparisler").is_none() && all.of("siparisler").is_none());
    }
}
