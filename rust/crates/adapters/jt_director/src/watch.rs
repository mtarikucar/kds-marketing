//! What is worth the director's thought, found by counting and without a model: errors that come
//! back, the same thing done by hand again and again, two steps that always follow each other.

use std::collections::BTreeMap;

use jt_app::ports::{LedgerRow, TOOL_CALL_ACTION};
use jt_ledger::Actor;
use time::Duration;

const REPEAT: usize = 5;
const CHAIN: usize = 3;
const CHAIN_WITHIN: Duration = Duration::minutes(10);
/// Actions that say nothing about how the work is done.
const QUIET: &[&str] = &[
    "auth.",
    "session.",
    "agent.",
    "agents.",
    "team.",
    "billing.",
    "modules.",
    "flow.",
    "api_keys.",
    "oauth.",
    "mcp.",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub key: String,
    pub kind: &'static str,
    pub title: String,
    pub detail: String,
    pub count: usize,
    /// The newest ledger entry behind it: seen once, it is found again only with a newer one.
    pub last: i64,
}

struct Group<'a> {
    kind: &'static str,
    title: String,
    rows: Vec<(&'a LedgerRow, String)>,
}

/// `rows` in any order; findings are the patterns that hold in them.
pub fn look(rows: &[LedgerRow]) -> Vec<Found> {
    let mut rows: Vec<&LedgerRow> = rows.iter().collect();
    rows.sort_by_key(|r| r.id);
    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    let mut add = |key: String, kind, title: String, row, line: String| {
        groups
            .entry(key)
            .or_insert_with(|| Group {
                kind,
                title,
                rows: Vec::new(),
            })
            .rows
            .push((row, line));
    };
    let mut people = Vec::new();
    for row in &rows {
        let e = &row.entry;
        let action = e.action.as_str();
        let said = |k: &str| {
            e.payload
                .get(k)
                .and_then(|v| v.as_str())
                .unwrap_or("?")
                .to_owned()
        };
        if action == TOOL_CALL_ACTION {
            if e.payload.get("ok").and_then(|v| v.as_bool()) == Some(false) {
                let (tool, code) = (said("tool"), said("error_code"));
                add(
                    format!("hata:{tool}:{code}"),
                    "hata",
                    format!("Ajanlar {tool} aracında hep aynı engele takılıyor: {code}"),
                    *row,
                    code,
                );
            }
            continue;
        }
        if action.ends_with(".failed") {
            add(
                format!("hata:{action}"),
                "hata",
                format!("Hata tekrarlıyor: {action}"),
                *row,
                e.payload.to_string(),
            );
        }
        if matches!(e.actor, Actor::Human { .. }) && !QUIET.iter().any(|q| action.starts_with(q)) {
            add(
                format!("tekrar:{action}"),
                "tekrar",
                format!("İnsanlar bunu hep elle yapıyor: {action}"),
                *row,
                e.payload.to_string(),
            );
            people.push(*row);
        }
    }
    for (i, a) in people.iter().enumerate() {
        let next = people[i + 1..].iter().take(5).find(|b| {
            b.entry.actor == a.entry.actor
                && b.entry.action != a.entry.action
                && b.entry.at - a.entry.at < CHAIN_WITHIN
        });
        if let Some(b) = next {
            let (from, to) = (a.entry.action.as_str(), b.entry.action.as_str());
            add(
                format!("zincir:{from}>{to}"),
                "zincir",
                format!("Birinin arkasından hep öteki elle yapılıyor: {from}, sonra {to}"),
                *b,
                b.entry.payload.to_string(),
            );
        }
    }
    groups
        .into_iter()
        .filter(|(_, g)| {
            g.rows.len()
                >= match g.kind {
                    "tekrar" => REPEAT,
                    "zincir" => CHAIN,
                    _ => 2,
                }
        })
        .map(|(key, g)| Found {
            key,
            kind: g.kind,
            title: g.title,
            count: g.rows.len(),
            last: g.rows.iter().map(|r| r.0.id).max().unwrap_or(0),
            detail: g
                .rows
                .iter()
                .rev()
                .take(4)
                .map(|(r, line)| {
                    format!(
                        "{}: {}",
                        r.entry.at.date(),
                        line.chars().take(300).collect::<String>()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
        })
        .collect()
}
