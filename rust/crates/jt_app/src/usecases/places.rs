//! What stands on a module's topics besides other modules (owner 2026-12-30): "whatever a module
//! needs is placed on that topic, not wired straight to the module".
//!
//! A connected thing has one [`Role`] for a module, by what it does there and never by a list of
//! kinds:
//!
//! - a **connection** is an account the module acts through, both ways: it brings what its
//!   people write or do and carries what the module sends ([`carried`] names the two topics);
//! - a **source** only feeds one topic the module takes, or takes one it gives ([`Place`]);
//! - a **worker** does the module's work: it sits in its place or runs its waiting records.
//!
//! One source stands on one topic of a module; linking it again with another topic moves it. One
//! linked without naming a topic stands where the module's own needs put it ([`usual`]).

use jt_capability::{CapabilityId, CapabilityKind, KindGroup, Requirement};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::flow::{Side, kind};
use super::modules::{self, Blueprint, Registry, WorkspaceModule};
use crate::error::AppError;

/// The topic of a module a linked source stands on (`flow.wire` from `src:<id>` with a `kind`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub source: CapabilityId,
    pub module: String,
    pub topic: String,
    pub side: Side,
}

/// What a connected thing is to a module.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Connection,
    Source,
    Worker,
}

/// Where a connected thing stands in one module.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Stand {
    pub module: String,
    pub role: Role,
    /// The topic it stands on; `None` for a connection (its module's `connection` names both)
    /// and a worker.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    /// `input`: it feeds the topic; `output`: it takes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side: Option<Side>,
}

/// A topic between a module and its accounts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Carried {
    pub kind: String,
    /// How many went along it in the last 7 days; `None`: not counted.
    pub moved: Option<u64>,
}

/// What a module's accounts bring it and carry for it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Connection {
    pub brings: Vec<Carried>,
    pub carries: Vec<Carried>,
}

/// The topics the accounts of `b` bring and carry. A builtin module's are what its own code does
/// with them; any other module's follow from the accounts it asks for.
pub(crate) fn carried(b: &Blueprint) -> (Vec<&'static str>, Vec<&'static str>) {
    let (mut brings, mut carries) = (Vec::new(), Vec::new());
    let mut add = |(b, c): (&[&'static str], &[&'static str])| {
        for (to, from) in [(&mut brings, b), (&mut carries, c)] {
            for k in from {
                if !to.contains(k) {
                    to.push(*k);
                }
            }
        }
    };
    if b.builtin {
        add(match b.id.as_str() {
            // Comments and messages, answered through the account they came from.
            modules::INBOX => (&[kind::ENGAGEMENT], &[kind::REPLY]),
            modules::SOCIAL => (&[kind::RESULT], &[kind::POST]),
            modules::ADS => (&[kind::RESULT, kind::LEAD], &[]),
            // The answers to a campaign come to the inbox.
            "outreach" => (&[], &[kind::REPLY]),
            "calls" => (&[kind::ENGAGEMENT], &[]),
            _ => (&[], &[]),
        });
        return (brings, carries);
    }
    for key in needs(b).flat_map(|r| r.kind_keys()) {
        add(match CapabilityKind::parse(key).map(|k| k.group) {
            Some(KindGroup::SocialAccount) => (&[kind::RESULT], &[kind::POST]),
            Some(KindGroup::Messaging | KindGroup::Community) => {
                (&[kind::ENGAGEMENT], &[kind::REPLY])
            }
            Some(KindGroup::Telephony) => (&[kind::ENGAGEMENT], &[]),
            Some(KindGroup::Ads) => (&[kind::RESULT], &[]),
            Some(KindGroup::Commerce) => (&[kind::ORDER], &[]),
            _ => (&[], &[]),
        });
    }
    // What its accounts could do and the module never said it takes or gives is not its topic.
    let its = |k: &&str| b.consumes.iter().chain(&b.produces).any(|own| own == k);
    brings.retain(its);
    carries.retain(its);
    (brings, carries)
}

fn needs(b: &Blueprint) -> impl Iterator<Item = Requirement> + '_ {
    b.requirements
        .iter()
        .filter_map(|line| Requirement::parse(line))
}

/// Whether module `b` uses a connected thing of kind `kind_key` with nobody linking it: its own
/// requirement admits it, or it is the shop the automatic replies take orders through.
pub(crate) fn asks_for(b: &Blueprint, kind_key: &str) -> bool {
    needs(b).any(|r| r.admits_kind(kind_key)) || (b.id == modules::INBOX && kind_key == "shop_mcp")
}

/// Whether what `b` asks for is an account it acts through, and not a tool that only feeds it.
pub(crate) fn acts_through(b: &Blueprint, kind_key: &str) -> bool {
    asks_for(b, kind_key)
        && !matches!(
            CapabilityKind::parse(kind_key).map(|k| k.group),
            None | Some(
                KindGroup::ThirdParty
                    | KindGroup::Tool
                    | KindGroup::AgentConnection
                    | KindGroup::ComputerAccess
            )
        )
}

/// The topics a source may stand on, by side. A module that takes nothing (the knowledge base) is
/// fed with what it gives.
fn slots(b: &Blueprint, side: Side) -> &[String] {
    match side {
        Side::Input if b.consumes.is_empty() => &b.produces,
        Side::Input => &b.consumes,
        Side::Output => &b.produces,
    }
}

/// Where a source linked without a topic stands: the need that is the module's alone. The
/// knowledge base's cards come last, as every module takes them.
fn usual(b: &Blueprint) -> Option<&String> {
    let own = slots(b, Side::Input);
    own.iter()
        .find(|k| *k == super::topics::RAW_LEAD)
        .or_else(|| own.iter().find(|k| *k != kind::KNOWLEDGE))
        .or_else(|| own.first())
}

/// The topic linked source `id` stands on in `m`.
pub(crate) fn place_of(r: &Registry, m: &WorkspaceModule, id: CapabilityId) -> Option<Place> {
    let b = &m.blueprint;
    r.places
        .iter()
        .find(|p| p.source == id && p.module == b.id && slots(b, p.side).contains(&p.topic))
        .cloned()
        .or_else(|| {
            usual(b).map(|topic| Place {
                source: id,
                module: b.id.clone(),
                topic: topic.clone(),
                side: Side::Input,
            })
        })
}

/// Puts source `id` on `topic` of the module at `m`; whether that changed anything. Refused for a
/// topic the module does not have on that side.
pub(crate) fn put(
    r: &mut Registry,
    m: usize,
    id: CapabilityId,
    topic: &str,
    side: Side,
) -> Result<bool, AppError> {
    let b = &r.modules[m].blueprint;
    if !slots(b, side).iter().any(|k| k == topic) {
        return Err(AppError::validation(
            "the module has no such topic on that side: name one it takes or gives, or add it \
             with flow.port_set",
            json!({"field": "kind", "reason": "not_its_topic", "topics": slots(b, side)}),
        ));
    }
    if place_of(r, &r.modules[m], id).is_some_and(|p| p.topic == topic && p.side == side)
        && r.modules[m].config.capability_ids.contains(&id)
    {
        return Ok(false);
    }
    let module = r.modules[m].blueprint.id.clone();
    leave(r, &module, id);
    r.places.push(Place {
        source: id,
        module,
        topic: topic.to_owned(),
        side,
    });
    Ok(true)
}

/// Takes source `id` off every topic of `module`.
pub(crate) fn leave(r: &mut Registry, module: &str, id: CapabilityId) {
    r.places.retain(|p| !(p.source == id && p.module == module));
}
