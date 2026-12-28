//! The business's other systems, as a local copy's director and its modules read them
//! ([`crate::config::DIRECTOR_READS`]). They have an egress of their own that knows only these
//! hosts: the copy itself still reaches nothing outside.
//!
//! Such a system also serves its own customers and refuses whoever asks too much. So it is asked
//! one thing at a time in one session, the same question is not asked twice within [`FRESH`], and
//! one that does not answer is asked again after a while: only reading is done here.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use jt_app::error::AppError;
use jt_app::ports::shop::{ShopCall, ShopClient, ShopError};
use jt_connector::Credential;
use jt_mcp_client::{McpClient, Session};
use jt_outbound::Egress;
use jt_tenancy::WorkspaceId;
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::config::System;

/// How long a system's list of tools is taken as known.
const KNOWN: Duration = Duration::from_secs(10 * 60);

/// How long an answer holds for the same question.
const FRESH: Duration = Duration::from_secs(2 * 60);
/// The waits before a system that did not answer is asked again.
const AGAIN: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(6),
    Duration::from_secs(15),
];
/// How long one that still did not answer is left alone.
const REST: Duration = Duration::from_secs(20);

/// What is under way with one system; held while it is asked.
#[derive(Default)]
struct Line {
    session: Session,
    answers: HashMap<String, (Instant, Value)>,
    silent: Option<Instant>,
}

pub struct Elsewhere {
    systems: Vec<System>,
    lines: HashMap<String, Mutex<Line>>,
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
            lines: systems
                .iter()
                .map(|s| (s.name.clone(), Mutex::default()))
                .collect(),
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
        let question = format!("{ws} {tool} {arguments}");
        let key = self.key(ws, s)?;
        let call = ShopCall {
            tool: tool.to_owned(),
            arguments,
        };
        let mut line = self.lines[&s.name].lock().await;
        line.ask(s, question, |mut session| async {
            let answer = self
                .client
                .call_in(&mut session, ws, &s.url, &key, &call)
                .await;
            (session, answer)
        })
        .await
    }
}

impl Line {
    /// `call` is handed the session and gives it back.
    async fn ask<F: Future<Output = (Session, Result<Value, ShopError>)>>(
        &mut self,
        s: &System,
        question: String,
        mut call: impl FnMut(Session) -> F,
    ) -> Result<Value, AppError> {
        self.answers.retain(|_, (at, _)| at.elapsed() < FRESH);
        if let Some((_, answer)) = self.answers.get(&question) {
            return Ok(answer.clone());
        }
        if self.silent.is_some_and(|at| at.elapsed() < REST) {
            return Err(silent(s));
        }
        let mut waits = AGAIN.iter();
        let answer = loop {
            let (session, answer) = call(std::mem::take(&mut self.session)).await;
            self.session = session;
            match answer {
                Ok(answer) => break answer,
                Err(ShopError::Unavailable | ShopError::Unknown) => match waits.next() {
                    Some(wait) => tokio::time::sleep(*wait).await,
                    None => {
                        self.silent = Some(Instant::now());
                        return Err(silent(s));
                    }
                },
                Err(e) => return Err(said(s, &e)),
            }
        };
        let answer = read(&answer).map_err(|why| refused(format!("{}: {why}", s.name)))?;
        self.answers
            .insert(question, (Instant::now(), answer.clone()));
        Ok(answer)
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
fn silent(s: &System) -> AppError {
    refused(format!(
        "{} şu an cevap vermiyor; bir dakika sonra yeniden sorulabilir. Kaydın orada olmadığı anlamına gelmez",
        s.name
    ))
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

    #[tokio::test(start_paused = true)]
    async fn a_busy_system_is_asked_little_and_again() {
        let s = System {
            name: "dukkan".into(),
            url: "https://dukkan.example/mcp".parse().unwrap(),
            key_file: "/yok".into(),
        };
        let mut line = Line::default();
        // The first question is refused twice; the second time it is known.
        let mut calls = 0;
        for _ in 0..2 {
            let answer = line
                .ask(&s, "a".into(), |session| {
                    calls += 1;
                    let answer = if calls < 3 {
                        Err(ShopError::Unknown)
                    } else {
                        Ok(json!({"structuredContent": {"n": 1}}))
                    };
                    std::future::ready((session, answer))
                })
                .await;
            assert_eq!(answer.unwrap(), json!({"n": 1}));
        }
        assert_eq!(calls, 3);
        // One that stays silent is given up, and the next question does not wait for it.
        let mut calls = 0;
        for question in ["b", "c"] {
            let answer = line
                .ask(&s, question.into(), |session| {
                    calls += 1;
                    std::future::ready((session, Err(ShopError::Unavailable)))
                })
                .await;
            assert!(answer.unwrap_err().message.contains("cevap vermiyor"));
        }
        assert_eq!(calls, 4);
        // A refusal is not asked again.
        line.silent = None;
        let answer = line
            .ask(&s, "b".into(), |session| {
                std::future::ready((session, Err(ShopError::Auth)))
            })
            .await;
        assert!(answer.unwrap_err().message.contains("auth"));
    }
}
