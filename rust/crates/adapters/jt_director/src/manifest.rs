//! What a module says about itself, read out of its code, and what it may say.

use jt_app::ports::flow::{kind_key_valid, module_id_valid};
use jt_app::usecases::modules;
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Reach;
use crate::engine::Step;
use crate::rules;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModuleInfo {
    pub key: String,
    pub title: String,
    pub about: String,
    /// The built-in module it specialises (its screens open inside that module's page), or `None`
    /// for a module of its own.
    pub place: Option<String>,
    /// The Jeeta tools its code may ask for. The owner's yes covers these and no other.
    pub uses: Vec<String>,
    /// The record kinds it puts on the flow.
    pub gives: Vec<String>,
    pub migrations: Vec<Step>,
    pub functions: Vec<FunctionInfo>,
    pub screens: Vec<ScreenInfo>,
    /// The record kinds and the other modules' events it acts on by itself.
    pub on: Vec<String>,
    pub watch: Vec<String>,
    /// The work it does by itself, every few minutes, whether or not anybody looks.
    #[serde(default)]
    pub does: Vec<DoesInfo>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DoesInfo {
    pub name: String,
    pub about: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FunctionInfo {
    pub name: String,
    pub about: String,
    pub write: bool,
    /// Called by code only, never by a person or an agent.
    pub internal: bool,
    /// The permission keys a caller must hold.
    pub needs: Vec<String>,
    pub input: Value,
    pub mark: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScreenInfo {
    pub name: String,
    pub title: String,
    pub needs: Vec<String>,
    pub mark: String,
}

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

impl ModuleInfo {
    pub fn function(&self, name: &str) -> Option<&FunctionInfo> {
        self.functions.iter().find(|f| f.name == name)
    }

    /// Whether it may give Claude something to think about.
    pub fn thinks(&self) -> bool {
        self.uses.iter().any(|t| t == crate::MIND)
    }

    /// Refuses a module that names what it may not have.
    pub fn check(&self, reach: &dyn Fn(&str) -> Option<Reach>) -> Result<(), String> {
        let here = |e: String| format!("{}: {e}", self.key);
        key_ok(&self.key)?;
        for (what, text, most) in [("title", &self.title, 60), ("about", &self.about, 400)] {
            if text.trim().is_empty() || text.chars().count() > most {
                return Err(here(format!("{what} 1 ile {most} harf arasında olmalı")));
            }
        }
        if let Some(place) = &self.place
            && !modules::catalog().iter().any(|b| &b.id == place)
        {
            return Err(here(format!("place bilinmiyor: {place}")));
        }
        for tool in &self.uses {
            if reach(tool).is_none() {
                return Err(here(format!(
                    "\"{tool}\" aracı burada kullanılamaz (yok, para harcıyor ya da geri alınamıyor)"
                )));
            }
        }
        if let Some(kind) = self.gives.iter().find(|k| !kind_key_valid(k)) {
            return Err(here(format!("kayıt türü adı geçersiz: {kind}")));
        }
        for f in &self.functions {
            let at = |e: String| here(format!("{}: {e}", f.name));
            if !name_ok(&f.name) {
                return Err(at("işlev adı küçük harf, rakam ve alt çizgi olmalı".into()));
            }
            if f.about.trim().is_empty() && !f.internal {
                return Err(at("about gerekli".into()));
            }
            rules::valid(&f.input, "girdi").map_err(at)?;
        }
        if let Some(d) = self
            .does
            .iter()
            .find(|d| !name_ok(&d.name) || !(1..=120).contains(&d.about.trim().chars().count()))
        {
            return Err(here(format!(
                "does.{}: adı küçük harf, rakam ve alt çizgi, about 1-120 harf olmalı",
                d.name
            )));
        }
        if let Some(s) = self.screens.iter().find(|s| !name_ok(&s.name)) {
            return Err(here(format!("ekran adı geçersiz: {}", s.name)));
        }
        let needs = self.functions.iter().flat_map(|f| &f.needs);
        for need in needs.chain(self.screens.iter().flat_map(|s| &s.needs)) {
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
        }
        out
    }
}
