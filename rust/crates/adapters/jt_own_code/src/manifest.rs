//! What a module may say about itself, and what a new version of it changes.

use jt_app::ports::flow::{kind_key_valid, module_id_valid};
use jt_app::ports::own_code::ModuleInfo;
use jt_app::usecases::modules;
use jt_app::usecases::own_code::reach;
use jt_tenancy::Permission;

use crate::rules;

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
        return Err("Modül adı küçük harf, rakam, tire ve alt çizgiden oluşmalı".into());
    }
    if modules::catalog().iter().any(|b| b.id == key) {
        return Err(format!(
            "\"{key}\" Jeeta'nın kendi modülü. Onu özelleştirmek için başka bir ad ver ve place: \"{key}\" yaz"
        ));
    }
    Ok(())
}

/// Refuses a module that names what it may not have.
pub fn check(m: &ModuleInfo) -> Result<(), String> {
    let here = |e: String| format!("{}: {e}", m.key);
    key_ok(&m.key)?;
    for (what, text, most) in [("title", &m.title, 60), ("about", &m.about, 400)] {
        if text.trim().is_empty() || text.chars().count() > most {
            return Err(here(format!("{what} 1 ile {most} harf arasında olmalı")));
        }
    }
    if let Some(place) = &m.place
        && !modules::catalog().iter().any(|b| &b.id == place)
    {
        return Err(here(format!("place bilinmiyor: {place}")));
    }
    for tool in &m.uses {
        if reach(tool).is_none() {
            return Err(here(format!(
                "\"{tool}\" aracı burada kullanılamaz (yok, para harcıyor ya da geri alınamıyor)"
            )));
        }
    }
    if let Some(kind) = m.gives.iter().find(|k| !kind_key_valid(k)) {
        return Err(here(format!("kayıt türü adı geçersiz: {kind}")));
    }
    for f in &m.functions {
        let at = |e: String| here(format!("{}: {e}", f.name));
        if !name_ok(&f.name) {
            return Err(at("işlev adı küçük harf, rakam ve alt çizgi olmalı".into()));
        }
        if f.about.trim().is_empty() && !f.internal {
            return Err(at("about gerekli".into()));
        }
        rules::valid(&f.input, "girdi").map_err(at)?;
    }
    if let Some(d) = m
        .does
        .iter()
        .find(|d| !name_ok(&d.name) || !(1..=120).contains(&d.about.trim().chars().count()))
    {
        return Err(here(format!(
            "does.{}: adı küçük harf, rakam ve alt çizgi, about 1-120 harf olmalı",
            d.name
        )));
    }
    if let Some(s) = m.screens.iter().find(|s| !name_ok(&s.name)) {
        return Err(here(format!("ekran adı geçersiz: {}", s.name)));
    }
    let needs = m.functions.iter().flat_map(|f| &f.needs);
    for need in needs.chain(m.screens.iter().flat_map(|s| &s.needs)) {
        if !Permission::all().iter().any(|p| p.key() == need) {
            return Err(here(format!("izin bilinmiyor: {need}")));
        }
    }
    Ok(())
}

/// What a new version of the module changes, in the owner's words.
pub fn changes(old: Option<&ModuleInfo>, new: Option<&ModuleInfo>) -> Vec<String> {
    let (Some(new), old) = (new, old) else {
        return vec!["Bu bölüm kapanıyor; kayıtları saklanıyor".into()];
    };
    let mut out = Vec::new();
    for s in &new.screens {
        match old.and_then(|o| o.screens.iter().find(|x| x.name == s.name)) {
            None => out.push(format!("Yeni ekran: {}", s.title)),
            Some(o) if o.mark != s.mark => out.push(format!("Değişen ekran: {}", s.title)),
            Some(_) => {}
        }
    }
    for f in new.functions.iter().filter(|f| !f.internal) {
        match old.and_then(|o| o.function(&f.name)) {
            None => out.push(format!("Yeni iş: {}", f.about)),
            Some(o) if (&o.mark, &o.input) != (&f.mark, &f.input) => {
                out.push(format!("Değişen iş: {}", f.about));
            }
            Some(_) => {}
        }
    }
    for d in &new.does {
        match old.and_then(|o| o.does.iter().find(|x| x.name == d.name)) {
            None => out.push(format!("Yeni, kendiliğinden: {}", d.about)),
            Some(o) if o.mark != d.mark => {
                out.push(format!("Değişen, kendiliğinden: {}", d.about));
            }
            Some(_) => {}
        }
    }
    for o in old.into_iter() {
        for s in o
            .screens
            .iter()
            .filter(|s| !new.screens.iter().any(|n| n.name == s.name))
        {
            out.push(format!("Kalkan ekran: {}", s.title));
        }
        for f in o
            .functions
            .iter()
            .filter(|f| !f.internal && new.function(&f.name).is_none())
        {
            out.push(format!("Kalkan iş: {}", f.about));
        }
        for d in o
            .does
            .iter()
            .filter(|d| !new.does.iter().any(|n| n.name == d.name))
        {
            out.push(format!("Kalkan, kendiliğinden: {}", d.about));
        }
    }
    if out.is_empty() {
        out.push("Görünen bir şey değişmiyor, yalnız iç işleyişi değişiyor".into());
    }
    out
}
