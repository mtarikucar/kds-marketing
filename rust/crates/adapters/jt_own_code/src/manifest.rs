//! What a module may say about itself, and what a new version of it changes.

use std::collections::BTreeMap;

use jt_app::ports::flow::{kind_key_valid, module_id_valid};
use jt_app::ports::own_code::ModuleInfo;
use jt_app::usecases::modules;
use jt_app::usecases::own_code::reach;
use jt_tenancy::Permission;
use serde_json::json;

use crate::rules;

/// The most one module may have of each kind of part, and may say of itself, as JSON.
const PARTS: usize = 40;
const ALONE: usize = 10;
const SAID: usize = 100_000;

fn name_ok(name: &str) -> bool {
    (2..=48).contains(&name.len())
        && name.as_bytes()[0].is_ascii_lowercase()
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

/// Whether `key` may name a module: not one Jeeta brings, which is changed by `place`.
pub fn key_ok(key: &str) -> Result<(), String> {
    if !module_id_valid(key) {
        return Err(
            "A module's name takes lowercase letters, digits, hyphens and underscores".into(),
        );
    }
    if modules::catalog().iter().any(|b| b.id == key) {
        return Err(format!(
            "\"{key}\" is Jeeta's own module. To adapt it, give another name and write place: \"{key}\""
        ));
    }
    Ok(())
}

/// The id of an offer names a file.
pub fn offer_ok(offer: &str) -> Result<(), String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
    if (1..=64).contains(&offer.len()) && offer.chars().all(plain) {
        Ok(())
    } else {
        Err("The offer's id is not valid".into())
    }
}

/// Refuses a module that names what it may not have.
pub fn check(m: &ModuleInfo) -> Result<(), String> {
    let here = |e: String| format!("{}: {e}", m.key);
    key_ok(&m.key)?;
    for (what, n, most) in [
        ("uses", m.uses.len(), PARTS),
        ("gives", m.gives.len(), PARTS),
        ("migrations", m.migrations.len(), 200),
        ("functions", m.functions.len(), PARTS),
        ("screens", m.screens.len(), PARTS),
        ("on", m.on.len(), ALONE),
        ("does", m.does.len(), ALONE),
        ("watch", m.watch.len(), ALONE),
    ] {
        if n > most {
            return Err(here(format!("{what}: at most {most}")));
        }
    }
    if json!(m).to_string().len() > SAID {
        return Err(here(
            "the part that describes it (steps, inputs, descriptions) is too large".into(),
        ));
    }
    let mut patterns = 0;
    for (what, text, most) in [("title", &m.title, 60), ("about", &m.about, 400)] {
        if text.trim().is_empty() || text.chars().count() > most {
            return Err(here(format!("{what} must be 1 to {most} characters long")));
        }
    }
    if let Some(place) = &m.place
        && !modules::catalog().iter().any(|b| &b.id == place)
    {
        return Err(here(format!("unknown place: {place}")));
    }
    for tool in &m.uses {
        if reach(tool).is_none() {
            return Err(here(format!(
                "\"{tool}\" cannot be used here (it does not exist, spends money or cannot be undone)"
            )));
        }
    }
    if let Some(place) = m.place.as_ref().filter(|_| !m.gives.is_empty()) {
        return Err(here(format!(
            "\"{place}\" is the page this module joins, so it cannot have gives: it has no place of its own in Flow. \
             Give the record in the name of \"{place}\", or write place: null"
        )));
    }
    if let Some(kind) = m.gives.iter().find(|k| !kind_key_valid(k)) {
        return Err(here(format!("the record type's name is not valid: {kind}")));
    }
    for f in &m.functions {
        let at = |e: String| here(format!("{}: {e}", f.name));
        if !name_ok(&f.name) {
            return Err(at(
                "a function's name takes lowercase letters, digits and underscores".into(),
            ));
        }
        if f.about.trim().is_empty() && !f.internal {
            return Err(at("about is required".into()));
        }
        rules::valid(&f.input, "input", &mut patterns).map_err(at)?;
    }
    if let Some(d) = m
        .does
        .iter()
        .find(|d| !name_ok(&d.name) || !(1..=120).contains(&d.about.trim().chars().count()))
    {
        return Err(here(format!(
            "does.{}: the name takes lowercase letters, digits and underscores, and about 1 to 120 characters",
            d.name
        )));
    }
    if let Some(s) = m.screens.iter().find(|s| !name_ok(&s.name)) {
        return Err(here(format!("the screen's name is not valid: {}", s.name)));
    }
    let needs = m.functions.iter().flat_map(|f| &f.needs);
    for need in needs.chain(m.screens.iter().flat_map(|s| &s.needs)) {
        if !Permission::all().iter().any(|p| p.key() == need) {
            return Err(here(format!("unknown permission: {need}")));
        }
    }
    Ok(())
}

/// What a new version of the module changes, in the owner's words.
pub fn changes(old: Option<&ModuleInfo>, new: Option<&ModuleInfo>) -> Vec<String> {
    let (Some(new), old) = (new, old) else {
        return vec!["This module closes; its records are kept".into()];
    };
    let mut out = Vec::new();
    for s in &new.screens {
        match old.and_then(|o| o.screens.iter().find(|x| x.name == s.name)) {
            None => out.push(format!("New screen: {}", s.title)),
            Some(o) if o.mark != s.mark => out.push(format!("Changed screen: {}", s.title)),
            Some(_) => {}
        }
    }
    for f in new.functions.iter().filter(|f| !f.internal) {
        match old.and_then(|o| o.function(&f.name)) {
            None => out.push(format!("New action: {}", f.about)),
            Some(o) if (&o.mark, &o.input) != (&f.mark, &f.input) => {
                out.push(format!("Changed action: {}", f.about));
            }
            Some(_) => {}
        }
    }
    for d in &new.does {
        match old.and_then(|o| o.does.iter().find(|x| x.name == d.name)) {
            None => out.push(format!("New, by itself: {}", d.about)),
            Some(o) if o.mark != d.mark => {
                out.push(format!("Changed, by itself: {}", d.about));
            }
            Some(_) => {}
        }
    }
    let kinds = |m: &ModuleInfo| m.on.clone();
    let before = old.map(kinds).unwrap_or_default();
    for kind in &new.on {
        let mark = format!("on.{kind}");
        if !before.contains(kind) {
            out.push(format!("New record type it handles by itself: {kind}"));
        } else if old.is_some_and(|o| o.marks.get(&mark) != new.marks.get(&mark)) {
            out.push(format!(
                "Record type it now handles differently by itself: {kind}"
            ));
        }
    }
    for kind in before.iter().filter(|k| !new.on.contains(k)) {
        out.push(format!(
            "Record type it no longer handles by itself: {kind}"
        ));
    }
    let watches = |m: &ModuleInfo| -> BTreeMap<String, String> {
        let marks = m.marks.iter().filter(|(k, _)| k.starts_with("watch."));
        marks.map(|(k, v)| (k.clone(), v.clone())).collect()
    };
    let seen = old.map(watches).unwrap_or_default();
    if seen != watches(new) {
        out.push(
            match (seen.is_empty(), new.watch.is_empty()) {
                (true, _) => "New: tells you by itself what needs your attention",
                (_, true) => "No longer tells you anything by itself",
                _ => "The things it tells you are changing",
            }
            .into(),
        );
    }
    for o in old.into_iter() {
        for s in o
            .screens
            .iter()
            .filter(|s| !new.screens.iter().any(|n| n.name == s.name))
        {
            out.push(format!("Removed screen: {}", s.title));
        }
        for f in o
            .functions
            .iter()
            .filter(|f| !f.internal && new.function(&f.name).is_none())
        {
            out.push(format!("Removed action: {}", f.about));
        }
        for d in o
            .does
            .iter()
            .filter(|d| !new.does.iter().any(|n| n.name == d.name))
        {
            out.push(format!("Removed, by itself: {}", d.about));
        }
    }
    if out.is_empty() {
        out.push("Nothing you see changes, only how it works inside".into());
    } else if old.is_some_and(|o| o.rest != new.rest) {
        out.push("Besides these, how it works inside changes too".into());
    }
    out
}
