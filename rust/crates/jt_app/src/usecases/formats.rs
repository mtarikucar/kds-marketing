//! What moves between modules has a format (owner 2026-12-18: "the point is not which module is
//! linked to which, but the format of what they exchange; whatever gives in a module's format can
//! connect there"). A record kind's format names its `data` fields: their type and whether the
//! record must carry them. Jeeta's own kinds have theirs here, written after what the modules'
//! code really puts down; a kind a workspace names gets its format from the module that brings it
//! ([`super::modules::Blueprint::formats`]). A kind no one gave a format to is free: any object.
//!
//! The gate follows from a format: a record is put down only when its `data` fits its kind's
//! format ([`check`]); one that does not is refused with every field that is wrong. What may
//! connect does not: any module may listen to any topic (`usecases::topics`), and turns the
//! types it knows into its own work.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::flow::kind;
use super::modules::Registry;

/// At most this many fields in one format.
pub const MAX_FIELDS: usize = 40;

/// What a field holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    /// A string, an identifier included.
    Text,
    Number,
    Boolean,
    /// A day (`2026-12-18`) or a moment (RFC 3339).
    Date,
    List,
    Object,
    /// Anything.
    Any,
}

impl FieldType {
    fn holds(self, v: &Value) -> bool {
        match self {
            Self::Text => v.is_string(),
            Self::Number => v.is_number(),
            Self::Boolean => v.is_boolean(),
            Self::Date => v.as_str().is_some_and(date_ok),
            Self::List => v.is_array(),
            Self::Object => v.is_object(),
            Self::Any => true,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Number => "number",
            Self::Boolean => "boolean",
            Self::Date => "date",
            Self::List => "list",
            Self::Object => "object",
            Self::Any => "any",
        }
    }
}

fn date_ok(s: &str) -> bool {
    use time::format_description::well_known::Rfc3339;
    time::OffsetDateTime::parse(s, &Rfc3339).is_ok()
        || time::Date::parse(s, time::macros::format_description!("[year]-[month]-[day]")).is_ok()
}

/// One field of a format.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: FieldType,
    /// A record of the kind must carry it (not null).
    #[serde(default)]
    pub required: bool,
    /// What it is, for whoever gives or takes it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
}

/// The format a module declares for a kind it brings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Format {
    pub kind: String,
    pub fields: Vec<Field>,
}

fn f(name: &str, ty: FieldType, required: bool, about: &str) -> Field {
    Field {
        name: name.to_owned(),
        ty,
        required,
        about: about.to_owned(),
    }
}

/// The format of one of Jeeta's own kinds, after what the modules' code puts down.
pub fn builtin(key: &str) -> Option<Vec<Field>> {
    use FieldType::*;
    let r = true;
    let o = false;
    Some(match key {
        kind::KNOWLEDGE => vec![
            f("frame", Number, r, "the knowledge base's version"),
            f("topics", Number, o, "how many topics it holds"),
        ],
        kind::TREND => vec![
            f("topic", Text, r, "what is rising"),
            f("channel", Text, o, "where"),
            f("url", Text, o, "where it was seen"),
            f("source_url", Text, o, "the older name of url"),
            f("strength", Number, o, "how strongly, 0 to 1"),
            f("observed_at", Date, o, "when"),
        ],
        kind::IDEA => vec![
            f("scheduled_at", Date, o, "when it should go out"),
            f("channel", Text, o, "where"),
            f("lane", Text, o, "organic or paid"),
            f("angle", Text, o, "what it says"),
            f("audience", Text, o, "for whom"),
            f("slot_id", Text, o, "the planned slot"),
            f("hypothesis_id", Text, o, "the idea it tests"),
            f("metric", Text, o, "what decides it worked"),
            f("idea_id", Text, o, "the idea's own record"),
            f(
                "status",
                Text,
                o,
                "new, accepted, in_production, parked or rejected",
            ),
            f("format", Text, o, "the format it is meant for"),
            f("project_id", Text, o, "the content opened from it"),
            f("area_id", Text, o, "the older name of project_id"),
            f("shoot", Text, o, "what has to be filmed or uploaded for it"),
            f("hook", Text, o, "its opening line"),
            f("hook_pattern", Text, o, "the kind of opening it is"),
            f("hook_score", Number, o, "how strong the opening was judged"),
            f("capability_id", Text, o, "the account it is meant for"),
            f("material_ids", List, o, "the files it uses"),
            f("subject", Object, o, "the event it speaks about, or none"),
        ],
        kind::OLAY => vec![
            f("olay_id", Text, r, "the event"),
            f("starts_on", Date, r, "first day"),
            f("ends_on", Date, r, "last day"),
            f("place", Text, o, "where"),
        ],
        kind::MATERIAL => vec![
            f("material_id", Text, r, "the file in the library"),
            f("mime", Text, r, "its type, e.g. image/jpeg"),
            f("tags", List, o, "its tags"),
        ],
        kind::CONTENT_PACKAGE => vec![
            f("project_id", Text, r, "the content"),
            f("versions", Number, r, "how many platform versions it has"),
            f("revision", Number, o, "its revision"),
            f("olay_id", Text, o, "the event it is made from"),
        ],
        kind::POST_DRAFT => vec![
            f(
                "format",
                Text,
                r,
                "feed_post, carousel, reel, story or another format of the calendar",
            ),
            f("text", Text, r, "the words under the post"),
            f(
                "material_ids",
                List,
                r,
                "the library's files it shows, in order",
            ),
            f("capability_id", Text, o, "the account it is made for"),
            f("title", Text, o, "its title, where the platform has one"),
            f("tags", List, o, "its tags"),
            f("link", Text, o, "the address it leads to"),
            f("hypothesis_id", Text, o, "the strategy's topic it is about"),
            f("idea_id", Text, o, "Jeeta's idea it is made from"),
            f(
                "looked",
                Boolean,
                o,
                "true: you looked at every picture as it goes out; needed for one Jeeta drew",
            ),
        ],
        kind::POST => vec![
            f("external_id", Text, r, "the post on the platform"),
            f("url", Text, o, "its address"),
            f("slot_id", Text, o, "the slot it filled"),
            f("capability_id", Text, o, "the account it went out on"),
            f("channel", Text, o, "where it went out"),
            f("published_at", Date, o, "when it went out"),
        ],
        kind::RESULT => vec![
            f(
                "metrics",
                Object,
                r,
                "what was measured: spent_minor and currency, impressions or reach, clicks, results",
            ),
            f(
                "scope",
                Text,
                o,
                "what the numbers cover: post, ad, adset or campaign",
            ),
            f(
                "window",
                Text,
                o,
                "over which time: hours24, hours72 or days7 after the post, day, or whole_run",
            ),
            f("from", Date, o, "the first day the numbers cover"),
            f("to", Date, o, "the last day the numbers cover"),
            f("publication_id", Text, o, "the post measured"),
            f("post_id", Text, o, "another name of publication_id"),
            f("binding_id", Text, o, "the campaign measured"),
            f("arm_id", Text, o, "the arm it counts for"),
            f("campaign_id", Text, o, "the ad campaign measured"),
            f("ad_id", Text, o, "the platform's ad measured"),
            f("ad_index", Number, o, "which of the campaign's ads, from 0"),
            f("hypothesis_id", Text, o, "the hypothesis the ad tests"),
            f("counts", Text, o, "what counts as the campaign's result"),
            f(
                "channel",
                Text,
                o,
                "the channel measured, when it is no single ad or post",
            ),
            f("measured_at", Date, o, "when"),
        ],
        kind::ENGAGEMENT => vec![
            f("type", Text, r, "message, comment, review or call"),
            f("person_id", Text, o, "who"),
            f("conversation_id", Text, o, "the conversation"),
            f("message_id", Text, o, "the message"),
            f("channel", Text, o, "where it was said"),
            f("kind_key", Text, o, "an older name of channel"),
            f("external_id", Text, o, "the platform's id"),
            f("call_id", Text, o, "the call"),
            f("outcome", Text, o, "how a call ended"),
            f(
                "result",
                Text,
                o,
                "a call's result in the business's own words",
            ),
            f("topic", Text, o, "what a call was about"),
            f("scenario", Text, o, "the scenario a call followed"),
            f("duration_s", Number, o, "a call's length"),
            f("text", Text, o, "what was said"),
            f("author", Text, o, "who said it, as it reads there"),
            f("platform", Text, o, "an older name of channel"),
            f("url", Text, o, "its address"),
        ],
        kind::REPLY => vec![
            f("person_id", Text, o, "to whom"),
            f("conversation_id", Text, r, "the conversation"),
            f("message_id", Text, r, "the message"),
            f("channel", Text, o, "where it was sent"),
            f(
                "by",
                Text,
                o,
                "who wrote it: person, agent, automatic, campaign, or business when it is not known who",
            ),
            f("campaign_id", Text, o, "the campaign it belongs to"),
        ],
        kind::LEAD => vec![
            f("name", Text, r, "who: a business or a person"),
            f("sector", Text, o, "its line of business"),
            f("city", Text, o, "where"),
            f("score", Number, o, "how good a fit, 0 to 100"),
            f("contact", Text, o, "how to reach them"),
            f("phone", Text, o, "their phone number"),
            f("email", Text, o, "their email address"),
            f("website", Text, o, "their website"),
            f("instagram", Text, o, "their Instagram account"),
            f("reason", Text, o, "why they are a lead"),
            f("prospect_id", Text, o, "the prospect"),
            f("person_id", Text, o, "the person"),
            f("journey_id", Text, o, "the conversation's journey"),
        ],
        kind::PERSON => vec![
            f("person_id", Text, r, "the person"),
            f("name", Text, o, "their name"),
            f("contact", Text, o, "how to reach them"),
        ],
        kind::SALE => vec![
            f(
                "amount_minor",
                Number,
                r,
                "how much, in the currency's smallest unit",
            ),
            f("currency", Text, r, "e.g. TRY"),
            f("product", Text, o, "what"),
            f("code", Text, o, "the discount code it was bought with"),
            f("journey_id", Text, o, "the conversation's journey"),
            f("person_id", Text, o, "who bought"),
            f(
                "order_key",
                Text,
                o,
                "written by Jeeta: the order this sale came with",
            ),
            f(
                "name",
                Text,
                o,
                "the customer's name, when they are not a person here yet",
            ),
            f("phone", Text, o, "the customer's phone number"),
            f("email", Text, o, "the customer's email address"),
            f(
                "first_touch",
                Object,
                o,
                "what brought the customer: channel, kind, ad_id, post_id, headline",
            ),
            f(
                "channel",
                Text,
                o,
                "where the customer came from, when there is no first_touch: instagram, a \
                 fair, a referral",
            ),
        ],
        kind::ORDER => vec![
            f("order_id", Text, r, "the order"),
            f("stage", Text, r, "its stage's key"),
            f("event", Text, r, "opened, stage:<key>, paid:…, cancelled"),
            f(
                "amount_minor",
                Number,
                o,
                "how much, in the currency's smallest unit",
            ),
            f("currency", Text, o, "e.g. TRY"),
            f("paid_minor", Number, o, "paid so far"),
            f("product", Text, o, "what"),
            f("journey_id", Text, o, "the conversation's journey"),
            f("closed", Boolean, o, "at its last stage or cancelled"),
            f("cancelled", Boolean, o, "cancelled"),
            f(
                "heard_from",
                Text,
                o,
                "where the customer heard of the business",
            ),
        ],
        kind::DESIGN_KIND => vec![
            f("key", Text, r, "the design"),
            f("version", Number, o, "its version"),
            f("number", Text, o, "the order's number"),
            f("quantity", Number, o, "how many"),
            f("material", Text, o, "what it is made of"),
        ],
        kind::LEARNING => vec![
            f("channel", Text, r, "where it was learned"),
            f("metrics", Object, r, "the numbers it was learned from"),
            f("statement", Text, o, "what was learned, in a sentence"),
            f("sources", List, o, "the sources it was learned from"),
            f(
                "min_sample",
                Number,
                o,
                "how many results a source needs to count",
            ),
            f("format", Text, o, "the post's format"),
            f("content_type", Text, o, "the content type"),
            f(
                "format_mean_before",
                Number,
                o,
                "the format's mean result before",
            ),
            f("format_mean_after", Number, o, "and after"),
            f(
                "format_posts",
                Number,
                o,
                "how many measured posts of the format",
            ),
            f("lane", Text, o, "organic or paid"),
            f("hypothesis_id", Text, o, "the idea tested"),
            f("weight_before", Number, o, "how much it was trusted before"),
            f("weight_after", Number, o, "and after"),
            f("measurement_id", Text, o, "the measurement"),
        ],
        kind::BRIEF => vec![
            f("day", Date, r, "the day"),
            f("points", List, r, "what is worth knowing"),
            f("note_id", Text, o, "the note that asks for a post"),
            f("file_ids", List, o, "the files of that note"),
        ],
        _ => return None,
    })
}

/// The names one thing has in a type of Jeeta's, the one to use first. A type changes only by
/// addition, so an older name stays: whoever writes any of them, every one is filled ([`same`])
/// and whoever reads any of them finds it.
const NAMES: &[(&str, &[&str])] = &[
    (kind::TREND, &["url", "source_url"]),
    (kind::IDEA, &["project_id", "area_id"]),
    (kind::ENGAGEMENT, &["channel", "kind_key", "platform"]),
    (kind::RESULT, &["publication_id", "post_id"]),
];

/// Fills every name of the same thing in a record of type `type_key` from the first one it
/// carries; a name that has its own value keeps it.
pub(crate) fn same(type_key: &str, data: &mut Value) {
    let Some(d) = data.as_object_mut() else {
        return;
    };
    for (_, names) in NAMES.iter().filter(|(k, _)| *k == type_key) {
        let Some(v) = names
            .iter()
            .filter_map(|n| d.get(*n))
            .find(|v| !v.is_null())
            .cloned()
        else {
            continue;
        };
        for n in *names {
            if d.get(*n).is_none_or(Value::is_null) {
                d.insert((*n).to_owned(), v.clone());
            }
        }
    }
}

/// A moment as a type's `date` field holds it.
pub(crate) fn moment(at: time::OffsetDateTime) -> Option<String> {
    at.format(&time::format_description::well_known::Rfc3339)
        .ok()
}

/// The fields of `data` its type does not name.
pub(crate) fn unnamed(fields: &[Field], data: &Value) -> Vec<String> {
    data.as_object()
        .into_iter()
        .flat_map(|d| d.keys())
        .filter(|k| !fields.iter().any(|f| f.name == **k))
        .cloned()
        .collect()
}

/// A record of Jeeta's own as its type takes it: an optional field of the wrong type is left
/// out. `None` when a required one is missing or wrong: such a record is not written.
pub(crate) fn fitting(fields: &[Field], mut data: Value) -> Option<Value> {
    if let Some(d) = data.as_object_mut() {
        d.retain(|k, v| {
            v.is_null()
                || fields
                    .iter()
                    .find(|f| f.name == *k)
                    .is_none_or(|f| f.required || f.ty.holds(v))
        });
    }
    check(fields, &data).is_empty().then_some(data)
}

/// The format of what is written to topic `key` in a workspace, that of the topic's type
/// (`usecases::topics`): Jeeta's own, else the one the workspace defined, else the one the first
/// installed module that brings it declared; `None` when the type is free.
pub(crate) fn of(r: &Registry, key: &str) -> Option<Vec<Field>> {
    let key = super::topics::type_of(r, key);
    builtin(key)
        .or_else(|| {
            r.types
                .iter()
                .find(|t| t.key == key)
                .map(|t| t.fields.clone())
        })
        .or_else(|| {
            r.modules
                .iter()
                .filter(|m| m.installed)
                .flat_map(|m| &m.blueprint.formats)
                .find(|f| f.kind == key)
                .map(|f| f.fields.clone())
        })
}

/// What is wrong with `data` as a record of a kind of `fields`: a required field missing or
/// null, a field of the wrong type. Fields the format does not name pass.
pub fn check(fields: &[Field], data: &Value) -> Vec<String> {
    let mut wrong = Vec::new();
    for field in fields {
        match data.get(&field.name) {
            None | Some(Value::Null) if field.required => {
                wrong.push(format!("{}: required", field.name));
            }
            None | Some(Value::Null) => {}
            Some(v) if !field.ty.holds(v) => {
                wrong.push(format!("{}: must be {}", field.name, field.ty.key()));
            }
            Some(_) => {}
        }
    }
    wrong
}

/// Whether a type whose fields are `now` may become `next`: every field it has stays with its
/// type and whether it is required, and what is new is optional. What breaks it is named.
pub fn widens(now: &[Field], next: &[Field]) -> Result<(), Vec<String>> {
    let mut broken = Vec::new();
    for f in now {
        match next.iter().find(|n| n.name == f.name) {
            None => broken.push(format!("{}: may not be removed", f.name)),
            Some(n) if n.ty != f.ty => {
                broken.push(format!("{}: stays {}", f.name, f.ty.key()));
            }
            Some(n) if n.required != f.required => broken.push(format!(
                "{}: stays {}",
                f.name,
                if f.required { "required" } else { "optional" }
            )),
            Some(_) => {}
        }
    }
    broken.extend(
        next.iter()
            .filter(|n| n.required && !now.iter().any(|f| f.name == n.name))
            .map(|n| format!("{}: a new field is optional", n.name)),
    );
    if broken.is_empty() {
        Ok(())
    } else {
        Err(broken)
    }
}

/// Whether a declared format is well formed: names like a kind's, no field twice, bounded text.
pub(crate) fn valid(format: &Format) -> Result<(), String> {
    if format.fields.is_empty() || format.fields.len() > MAX_FIELDS {
        return Err(format!("{}: 1 to {MAX_FIELDS} fields", format.kind));
    }
    let mut seen = std::collections::BTreeSet::new();
    for field in &format.fields {
        let ok = field.name.len() <= 40
            && field
                .name
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_lowercase)
            && field
                .name
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_');
        if !ok {
            return Err(format!(
                "{}.{}: a field name in lowercase letters, digits and _",
                format.kind, field.name
            ));
        }
        if !seen.insert(&field.name) {
            return Err(format!("{}.{}: named twice", format.kind, field.name));
        }
        if field.about.chars().count() > 200 || field.about.chars().any(|c| c.is_control()) {
            return Err(format!(
                "{}.{}: about is at most 200 characters",
                format.kind, field.name
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_kind_of_jeeta_has_a_well_formed_format() {
        for k in super::super::flow::KINDS {
            let fields = builtin(k.key).unwrap_or_else(|| panic!("{} has no format", k.key));
            valid(&Format {
                kind: k.key.into(),
                fields,
            })
            .unwrap();
        }
    }

    /// A reader of a type must be able to tell what a field holds.
    #[test]
    fn no_field_of_a_type_of_jeeta_is_left_open() {
        for k in super::super::flow::KINDS {
            for field in builtin(k.key).unwrap() {
                assert_ne!(field.ty, FieldType::Any, "{}.{}", k.key, field.name);
                assert!(!field.about.is_empty(), "{}.{}", k.key, field.name);
            }
            assert!(
                !k.description.contains("data:"),
                "{}: its fields are said by the type alone",
                k.key
            );
        }
    }

    #[test]
    fn one_thing_is_found_under_each_of_its_names() {
        let mut old = json!({"type": "comment", "platform": "Trustpilot"});
        same(kind::ENGAGEMENT, &mut old);
        assert_eq!(old["channel"], "Trustpilot");
        assert_eq!(old["kind_key"], "Trustpilot");
        let mut new = json!({"topic": "x", "url": "https://a.example", "source_url": null});
        same(kind::TREND, &mut new);
        assert_eq!(new["source_url"], "https://a.example");
        for (k, names) in NAMES {
            let fields = builtin(k).unwrap();
            for n in *names {
                assert!(fields.iter().any(|f| f.name == *n), "{k}.{n}");
            }
        }
    }

    #[test]
    fn a_record_of_jeeta_is_written_only_as_its_type() {
        let fields = builtin(kind::MATERIAL).unwrap();
        assert_eq!(
            fitting(
                &fields,
                json!({"material_id": "m", "mime": "image/png", "tags": 3})
            ),
            Some(json!({"material_id": "m", "mime": "image/png"}))
        );
        assert_eq!(fitting(&fields, json!({"mime": "image/png"})), None);
    }

    #[test]
    fn the_gate_names_every_wrong_field() {
        let fields = builtin(kind::MATERIAL).unwrap();
        assert!(check(&fields, &json!({"material_id": "m1", "mime": "image/jpeg"})).is_empty());
        assert_eq!(
            check(&fields, &json!({"mime": 3, "tags": "x"})),
            vec![
                "material_id: required",
                "mime: must be text",
                "tags: must be list"
            ]
        );
        let brief = builtin(kind::BRIEF).unwrap();
        assert!(check(&brief, &json!({"day": "2026-12-18", "points": []})).is_empty());
        assert_eq!(
            check(&brief, &json!({"day": "dün", "points": []})),
            vec!["day: must be date"]
        );
    }

    #[test]
    fn a_type_changes_only_by_optional_addition() {
        let now = [f("name", FieldType::Text, true, "")];
        let more = |ty, required| [now[0].clone(), f("size", ty, required, "")];
        assert!(widens(&now, &more(FieldType::Number, false)).is_ok());
        assert_eq!(
            widens(&now, &more(FieldType::Number, true)),
            Err(vec!["size: a new field is optional".into()])
        );
        assert_eq!(
            widens(&now, &[]),
            Err(vec!["name: may not be removed".into()])
        );
    }
}
