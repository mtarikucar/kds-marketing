//! The fields a business adds to the main record of a module, and what each record says in them
//! (issue #784).
//!
//! [`RECORDS`] names the one record of each of Jeeta's modules that takes fields, and who works
//! with it. Nothing else here is about any module. A new module of Jeeta's needs its line there, its
//! work in [`ANY_WORK`], the trigger of migration `0111` on its table (a test fails without it) and
//! a place on its screen; one whose records are erased rather than deleted forgets the values there.
//! The modules a business made itself give their records what they need.
//!
//! A field's type is chosen once. A field taken off is hidden and what the records say in it
//! stands, so that putting it back brings all of it back.

use jt_tenancy::Permission::{self, *};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Date, macros::format_description};
use url::Url;
use uuid::Uuid;

use super::modules::{
    self, ADS, CALLS, CONTENT, DESIGN, IDEAS, INBOX, MATERIALS, OUTREACH, PROSPECTS, RESULTS,
    SALES, SOCIAL, STRATEGY,
};
use super::{Deps, flow, ledger_entry};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;
pub use crate::ports::own_fields::{Field, FieldType, Values};

/// How many fields a record has at most, and how many with those taken off.
pub const MOST_FIELDS: usize = 20;
const MOST_KEPT: usize = 100;
const MOST_NAME: usize = 60;
const MOST_CHOICES: usize = 50;
pub const MOST_TEXT: usize = 2_000;
/// How many records are read at once.
pub const MOST_RECORDS: usize = 100;

/// The record of a module that takes fields.
pub struct Record {
    pub module: &'static str,
    /// What the business calls one.
    pub name: &'static str,
    /// Where it is; its key is `id`.
    pub table: &'static str,
    /// Who reads and fills the fields: who works in the module, with one of these.
    pub work: &'static [Permission],
}

const fn of(
    module: &'static str,
    name: &'static str,
    table: &'static str,
    work: &'static [Permission],
) -> Record {
    Record {
        module,
        name,
        table,
        work,
    }
}

#[rustfmt::skip]
pub const RECORDS: &[Record] = &[
    of(STRATEGY, "card", "knowledge_cards", &[TeamManage]),
    of(IDEAS, "idea", "ideas", &[ContentWork, ContentManage, SocialWork]),
    of(CONTENT, "production", "studio_production_projects", &[ContentWork, ContentManage]),
    of(SOCIAL, "planned post", "studio_slots", &[SocialWork, SocialManage]),
    of(MATERIALS, "file", "studio_materials", &[MaterialsWork]),
    of(DESIGN, "design", "designs", &[DesignWork]),
    of(ADS, "campaign", "ads_campaigns", &[AdsWork, AdsManage]),
    of(PROSPECTS, "prospect", "prospects", &[ProspectsWork]),
    of(OUTREACH, "campaign", "outreach_campaigns", &[OutreachWork, OutreachManage]),
    of(INBOX, "person", "people", &[InboxWork]),
    of(CALLS, "call", "call_sessions", &[CallsWork]),
    of(SALES, "order", "sales_orders", &[InboxWork]),
    of(RESULTS, "review", "results_reviews", &[FlowWork]),
];
/// Everyone who works with a record of [`RECORDS`].
pub const ANY_WORK: &[Permission] = &[
    TeamManage,
    ContentWork,
    ContentManage,
    SocialWork,
    SocialManage,
    MaterialsWork,
    DesignWork,
    AdsWork,
    AdsManage,
    ProspectsWork,
    OutreachWork,
    OutreachManage,
    InboxWork,
    CallsWork,
    FlowWork,
];

/// `modules.fields`'s input.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldsInput {
    /// The records whose values are read.
    #[serde(default)]
    pub record_ids: Vec<Uuid>,
}

/// A field as it shall be.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldInput {
    /// A field that is there, also one taken off; left out: a new one.
    #[serde(default)]
    pub key: Option<String>,
    pub name: String,
    /// Needed for a new one.
    #[serde(default, rename = "type")]
    pub kind: Option<FieldType>,
    #[serde(default)]
    pub choices: Option<Vec<String>>,
}

/// `modules.fields_save`'s input: the whole list in its order. One that is left out is taken off.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldsSaveInput {
    pub fields: Vec<FieldInput>,
}

/// `modules.field_values_save`'s input: what is given is written, and the rest stands.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValuesSaveInput {
    /// By the field's key; `null` or an empty text empties it.
    pub values: Values,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RecordValues {
    pub record_id: Uuid,
    pub values: Values,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FieldsOut {
    pub module_id: String,
    /// What the record is called that has the fields.
    pub record: &'static str,
    pub fields: Vec<Field>,
    /// Those taken off, which can be put back.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub taken_off: Vec<Field>,
    /// What each asked record says; one that says nothing has no values.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<RecordValues>,
}

fn wrong(field: &str, reason: &str, message: String) -> AppError {
    AppError::validation(message, json!({ "field": field, "reason": reason }))
}

fn record_of(module: &str) -> Result<&'static Record, AppError> {
    let id = modules::today(module.to_owned());
    RECORDS.iter().find(|r| r.module == id).ok_or_else(|| {
        AppError::not_found_with(
            "Only the records of Jeeta's own modules take fields here: the records of a module a \
             business made have the fields its maker gives them",
            json!({ "module_id": module, "reason": "not_built_in" }),
        )
    })
}

/// The module stands here, and the agent works in it.
async fn stands(r: &mut dyn TenantRepos, ctx: &Ctx, module: &str) -> Result<(), AppError> {
    let registry = modules::resolve(r.workspace().module_registry().await?)?;
    flow::assigned(r, registry.installed(module)?, ctx).await
}

fn out(record: &Record, all: Vec<Field>, held: Vec<(Uuid, Values)>, asked: &[Uuid]) -> FieldsOut {
    let (taken_off, fields): (Vec<_>, Vec<_>) = all.into_iter().partition(|f| f.off);
    let shown = |mut values: Values| {
        values.retain(|k, _| fields.iter().any(|f| f.key == *k));
        values
    };
    let says = |id: &Uuid| {
        let found = held.iter().find(|(held, _)| held == id);
        RecordValues {
            record_id: *id,
            values: found.map(|(_, v)| shown(v.clone())).unwrap_or_default(),
        }
    };
    FieldsOut {
        module_id: record.module.to_owned(),
        record: record.name,
        records: asked.iter().map(says).collect(),
        fields,
        taken_off,
    }
}

/// `modules.fields`: the fields the business added to module `id`'s record, and what the asked
/// records say in them.
pub async fn read(
    deps: &Deps,
    ctx: &Ctx,
    id: &str,
    input: FieldsInput,
) -> Result<FieldsOut, AppError> {
    ctx.require(WorkspaceRead)?;
    let record = record_of(id)?;
    let asked = input.record_ids;
    if asked.len() > MOST_RECORDS {
        let message = format!("record_ids: at most {MOST_RECORDS} at once");
        return Err(wrong("record_ids", "too_many", message));
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut held = vec![];
    if !asked.is_empty() {
        ctx.require_any(record.work)?;
        stands(r.as_mut(), ctx, record.module).await?;
        held = r.own_fields().values(record.module, &asked).await?;
    }
    let all = r.own_fields().fields(record.module, false).await?;
    Ok(out(record, all, held, &asked))
}

/// The fields of module `id` that are not taken off; none for a module that is not Jeeta's own.
pub(crate) async fn shown(r: &mut dyn TenantRepos, id: &str) -> Result<Vec<Field>, AppError> {
    let Ok(record) = record_of(id) else {
        return Ok(vec![]);
    };
    let mut all = r.own_fields().fields(record.module, false).await?;
    all.retain(|f| !f.off);
    Ok(all)
}

/// `modules.fields_save`: how the fields of module `id`'s record shall be, whole and in order.
pub async fn save(
    deps: &Deps,
    ctx: &Ctx,
    id: &str,
    input: FieldsSaveInput,
) -> Result<FieldsOut, AppError> {
    ctx.require(CapabilitiesManage)?;
    let record = record_of(id)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let registry = modules::resolve(r.workspace().module_registry().await?)?;
    registry.installed(record.module)?;
    let before = r.own_fields().fields(record.module, true).await?;
    let after = as_wanted(&before, input.fields)?;
    if after != before {
        r.own_fields()
            .save_fields(record.module, &after, ctx.now)
            .await?;
        let on = after.iter().filter(|f| !f.off).map(|f| &f.key);
        let what = json!({ "module_id": record.module, "fields": on.collect::<Vec<_>>() });
        let entry = ledger_entry(ctx, "modules.fields_saved", "module", record.module, what)?;
        r.ledger().append(entry).await?;
        r.commit().await?;
    }
    Ok(out(record, after, vec![], &[]))
}

fn as_wanted(before: &[Field], wanted: Vec<FieldInput>) -> Result<Vec<Field>, AppError> {
    let mut problems = vec![];
    if wanted.len() > MOST_FIELDS {
        let message = format!("fields: a record has at most {MOST_FIELDS} of them");
        problems.push(wrong("fields", "too_many_fields", message));
    }
    let mut after: Vec<Field> = vec![];
    for (n, w) in wanted.into_iter().enumerate() {
        let at = |what: &str| format!("fields[{n}].{what}");
        let mut say = |what: &str, reason: &str, message: String| {
            let field = at(what);
            problems.push(wrong(&field, reason, format!("{field}: {message}")));
        };
        let name = w.name.trim().to_owned();
        if name.is_empty() || name.chars().count() > MOST_NAME {
            say("name", "length", format!("1 to {MOST_NAME} characters"));
        } else if after.iter().any(|f| same(&f.name, &name)) {
            say("name", "twice", format!("another field is called {name}"));
        }
        let held = w.key.as_ref().map(|k| before.iter().find(|f| f.key == *k));
        let kind = match (held, w.kind) {
            (Some(None), _) => {
                say(
                    "key",
                    "no_such_field",
                    "no such field here; leave key out to add one".into(),
                );
                continue;
            }
            (Some(Some(f)), given) => {
                if given.is_some_and(|k| k != f.kind) {
                    let message = "a field's type stays; take it off and add another".to_owned();
                    say("type", "type_stays", message);
                }
                f.kind
            }
            (None, Some(kind)) => kind,
            (None, None) => {
                say("type", "needed", "a new field needs one".into());
                continue;
            }
        };
        let held = held.flatten();
        if held.is_some_and(|f| after.iter().any(|a| a.key == f.key)) {
            say("key", "twice", "this field is in the list already".into());
        }
        let given = w
            .choices
            .map(|c| c.iter().map(|c| c.trim().to_owned()).collect());
        let kept = || held.map(|f| f.choices.clone()).unwrap_or_default();
        let choices: Vec<String> = given.unwrap_or_else(kept);
        if kind == FieldType::Choice {
            let bad = |c: &String| c.is_empty() || c.chars().count() > MOST_NAME;
            let twice = |(i, c): (usize, &String)| choices[..i].contains(c);
            if choices.is_empty() || choices.len() > MOST_CHOICES || choices.iter().any(bad) {
                let message =
                    format!("1 to {MOST_CHOICES} of them, each 1 to {MOST_NAME} characters");
                say("choices", "length", message);
            } else if choices.iter().enumerate().any(twice) {
                say("choices", "twice", "each once".into());
            }
        } else if !choices.is_empty() {
            say(
                "choices",
                "not_a_choice",
                "only a field of type choice has them".into(),
            );
        }
        let key = match held {
            Some(f) => f.key.clone(),
            None => new_key(&name, before, &after),
        };
        after.push(Field {
            key,
            name,
            kind,
            choices,
            off: false,
        });
    }
    let gone = before
        .iter()
        .filter(|f| after.iter().all(|a| a.key != f.key));
    let gone: Vec<Field> = gone
        .map(|f| Field {
            off: true,
            ..f.clone()
        })
        .collect();
    after.extend(gone);
    if after.len() > MOST_KEPT {
        let message = format!(
            "fields: with those taken off a record has at most {MOST_KEPT}; put one back instead"
        );
        problems.push(wrong("fields", "too_many_taken_off", message));
    }
    AppError::all_of(problems)?;
    Ok(after)
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// A key out of a name: small letters, digits and `_`, unlike any that is or was there.
fn new_key(name: &str, before: &[Field], after: &[Field]) -> String {
    let plain = |c: char| match c {
        'ç' | 'Ç' => 'c',
        'ğ' | 'Ğ' => 'g',
        'ı' | 'İ' => 'i',
        'ö' | 'Ö' => 'o',
        'ş' | 'Ş' => 's',
        'ü' | 'Ü' => 'u',
        c if c.is_ascii_alphanumeric() => c.to_ascii_lowercase(),
        _ => ' ',
    };
    let words: String = name.chars().map(plain).collect();
    let key: String = words.split_whitespace().collect::<Vec<_>>().join("_");
    let key = match key.is_empty() {
        true => "field".to_owned(),
        false => key,
    };
    let free = |k: &String| before.iter().chain(after).all(|f| f.key != *k);
    let numbered = (2..).map(|n| format!("{key}_{n}"));
    let mut names = std::iter::once(key.clone()).chain(numbered);
    names.find(free).unwrap_or(key)
}

/// `modules.field_values_save`: what record `id` of module `module` says in the business's fields.
pub async fn save_values(
    deps: &Deps,
    ctx: &Ctx,
    module: &str,
    id: Uuid,
    input: ValuesSaveInput,
) -> Result<FieldsOut, AppError> {
    let record = record_of(module)?;
    ctx.require_any(record.work)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    stands(r.as_mut(), ctx, record.module).await?;
    // Held: two who fill the same record at once both keep what they wrote.
    let all = r.own_fields().fields(record.module, true).await?;
    let mut problems = vec![];
    let mut given = Values::new();
    for (key, value) in input.values {
        match all.iter().find(|f| f.key == key) {
            None => {
                let message = format!(
                    "values.{key}: no such field on a {} here; jeeta_modules_fields lists them",
                    record.name
                );
                problems.push(wrong(&key, "no_such_field", message));
            }
            Some(f) if f.off => {
                let message = format!(
                    "values.{key}: this field was taken off; put it back first (jeeta_modules_fields_save)"
                );
                problems.push(wrong(&key, "taken_off", message));
            }
            Some(f) => match read_as(f, value) {
                Ok(value) => drop(given.insert(key, value)),
                Err((reason, needs)) => {
                    problems.push(wrong(&key, reason, format!("values.{key}: {needs}")));
                }
            },
        }
    }
    if !r.own_fields().stands(record.table, id).await? {
        let message = format!(
            "no such {} here: read its id again, it may be deleted",
            record.name
        );
        let details = json!({ "module_id": record.module, "record_id": id, "reason": "no_record",
            "problems": problems });
        return Err(AppError::not_found_with(message, details));
    }
    AppError::all_of(problems)?;
    let held = r.own_fields().values(record.module, &[id]).await?;
    let before = held.into_iter().next().map(|(_, v)| v).unwrap_or_default();
    let mut after = before.clone();
    let keys: Vec<String> = given.keys().cloned().collect();
    for (key, value) in given {
        match value {
            Value::Null => drop(after.remove(&key)),
            value => drop(after.insert(key, value)),
        }
    }
    if after != before {
        r.own_fields()
            .save_values(record.module, id, &after, ctx.now)
            .await?;
        // What was written may be about a person: the line says which fields, never what.
        let what = json!({ "module_id": record.module, "record_id": id, "fields": keys });
        let entry = ledger_entry(ctx, "modules.field_values_saved", "record", id, what)?;
        r.ledger().append(entry).await?;
        r.commit().await?;
    }
    Ok(out(record, all, vec![(id, after)], &[id]))
}

/// `value` as `field` keeps it; `Null` empties it.
fn read_as(field: &Field, value: Value) -> Result<Value, (&'static str, String)> {
    let value = match value {
        Value::String(s) => match s.trim() {
            "" => Value::Null,
            s => Value::String(s.to_owned()),
        },
        value => value,
    };
    if value.is_null() {
        return Ok(value);
    }
    let text = value.as_str();
    let (fits, needs) = match field.kind {
        FieldType::Text => (
            text.is_some_and(|s| s.chars().count() <= MOST_TEXT),
            format!("a text of at most {MOST_TEXT} characters"),
        ),
        FieldType::Number => (value.is_number(), "a number, as 12.5".to_owned()),
        FieldType::YesNo => (value.is_boolean(), "true or false".to_owned()),
        FieldType::Date => {
            let day = format_description!("[year]-[month]-[day]");
            let fits = text.is_some_and(|s| Date::parse(s, day).is_ok());
            (fits, "a day, as 2027-01-31".to_owned())
        }
        FieldType::Choice => (
            text.is_some_and(|s| field.choices.iter().any(|c| c == s)),
            format!("one of: {}", field.choices.join(", ")),
        ),
        FieldType::Link => {
            let web = |s: &str| {
                let url = Url::parse(s).ok();
                url.is_some_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
            };
            let fits = text.is_some_and(|s| s.chars().count() <= MOST_TEXT && web(s));
            (fits, "an http or https address".to_owned())
        }
    };
    match fits {
        true => Ok(value),
        false => Err(("not_of_the_type", format!("needs {needs}"))),
    }
}

/// Deletes what record `id` of `module` says: it was erased.
pub(crate) async fn forget(
    r: &mut dyn TenantRepos,
    module: &str,
    id: Uuid,
) -> Result<(), AppError> {
    r.own_fields().forget(module, id).await
}
