//! Arguments of an agent whose tool list is older than this release. Such a client does not know
//! the type of a parameter added since and sends its value as JSON text; read back by the tool's
//! own schema, a new parameter works without the agent connecting again.

use serde_json::{Map, Value, json};

/// `arguments` with each top-level text whose parameter cannot be text, by `schema`, replaced by
/// the JSON it holds when that is of a type the parameter takes. Everything else is left
/// for the tool to judge.
pub(crate) fn typed(mut arguments: Value, schema: &Value) -> Value {
    let Some(map) = arguments.as_object_mut() else {
        return arguments;
    };
    let read: Vec<(String, Value)> = map
        .iter()
        .filter_map(|(key, v)| {
            let json: Value = serde_json::from_str(v.as_str()?).ok()?;
            (!json.is_string()).then(|| (key.clone(), json))
        })
        .collect();
    for (key, json) in read {
        let Some(property) = schema.get("properties").and_then(|p| p.get(&key)) else {
            continue;
        };
        if takes(schema, property, "string", 0) == Some(false)
            && takes(schema, property, kind(&json), 0) == Some(true)
        {
            map.insert(key, json);
        }
    }
    arguments
}

/// At most this many mismatches are named.
const MOST_MISMATCHES: usize = 30;

/// Where `arguments` do not fit the tool's `schema`: fields it has not, required ones left out,
/// values of another type or outside a closed list, each as `{"field", "problem"}`. What the
/// schema leaves open (several shapes for one value) is not judged.
pub(crate) fn mismatches(arguments: &Value, schema: &Value) -> Vec<Value> {
    let mut found = Vec::new();
    compare(schema, schema, arguments, "", 0, &mut found);
    found
}

fn compare(root: &Value, schema: &Value, v: &Value, at: &str, depth: u8, found: &mut Vec<Value>) {
    if depth > 12 || found.len() >= MOST_MISMATCHES {
        return;
    }
    if let Some(path) = schema.get("$ref").and_then(Value::as_str) {
        if let Some(named) = path.strip_prefix('#').and_then(|p| root.pointer(p)) {
            compare(root, named, v, at, depth + 1, found);
        }
        return;
    }
    let mut say = |field: &str, problem: String| {
        if found.len() < MOST_MISMATCHES {
            found.push(json!({"field": field, "problem": problem}));
        }
    };
    if takes(root, schema, kind(v), 0) == Some(false) {
        say(at, format!("cannot be {}", kind(v)));
        return;
    }
    if let Some(options) = schema.get("oneOf").or_else(|| schema.get("anyOf")) {
        // `null` or one shape: that shape. Several shapes are the tool's to judge.
        let mut shapes = options.as_array().into_iter().flatten();
        let real = |o: &&Value| o.get("type").and_then(Value::as_str) != Some("null");
        if !v.is_null()
            && let (Some(only), None) = (shapes.by_ref().find(real), shapes.find(real))
        {
            compare(root, only, v, at, depth + 1, found);
        }
        return;
    }
    if let Some(closed) = schema.get("enum").and_then(Value::as_array)
        && !closed.contains(v)
    {
        say(at, format!("is one of {}", Value::from(closed.clone())));
        return;
    }
    let format = schema.get("format").and_then(Value::as_str);
    match v {
        Value::String(text) if format == Some("uuid") && uuid::Uuid::parse_str(text).is_err() => {
            say(at, "is an id (a UUID)".into());
        }
        Value::Number(n)
            if schema.get("type").and_then(Value::as_str) == Some("integer") && n.is_f64() =>
        {
            say(at, "is a whole number".into());
        }
        Value::Object(fields) => {
            let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
                return;
            };
            let under = |name: &str| match at {
                "" => name.to_owned(),
                at => format!("{at}.{name}"),
            };
            for name in schema
                .get("required")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|name| !fields.contains_key(*name))
            {
                say(&under(name), "is required".into());
            }
            if schema.get("additionalProperties") == Some(&Value::Bool(false)) {
                let known: Vec<&str> = properties.keys().map(String::as_str).collect();
                for name in fields.keys().filter(|n| !properties.contains_key(*n)) {
                    let name: String = name.chars().take(80).collect();
                    let known = known.join(", ");
                    say(
                        &under(&name),
                        format!("there is no such field; there are: {known}"),
                    );
                }
            }
            for (name, value) in fields {
                if let Some(schema) = properties.get(name) {
                    compare(root, schema, value, &under(name), depth + 1, found);
                }
            }
        }
        Value::Array(items) => {
            if let Some(schema) = schema.get("items").filter(|s| s.is_object()) {
                for (n, item) in items.iter().enumerate() {
                    compare(root, schema, item, &format!("{at}[{n}]"), depth + 1, found);
                }
            }
        }
        _ => {}
    }
}

fn kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// Whether `schema` (a part of `root`) takes a value of `kind`; `None` when it does not say.
fn takes(root: &Value, schema: &Value, wanted: &str, depth: u8) -> Option<bool> {
    let schema: &Map<String, Value> = schema.as_object()?;
    if depth > 8 {
        return None;
    }
    let named = |t: &Value| match t.as_str() {
        Some("integer") => wanted == "number",
        Some(t) => t == wanted,
        None => false,
    };
    if let Some(t) = schema.get("type") {
        return Some(match t {
            Value::Array(types) => types.iter().any(named),
            one => named(one),
        });
    }
    if let Some(c) = schema.get("const") {
        return Some(kind(c) == wanted);
    }
    if let Some(values) = schema.get("enum").and_then(Value::as_array) {
        return Some(values.iter().any(|v| kind(v) == wanted));
    }
    if let Some(path) = schema.get("$ref").and_then(Value::as_str) {
        return takes(
            root,
            root.pointer(path.strip_prefix('#')?)?,
            wanted,
            depth + 1,
        );
    }
    let options = schema
        .get("oneOf")
        .or_else(|| schema.get("anyOf"))?
        .as_array()?;
    let mut unsaid = false;
    for option in options {
        match takes(root, option, wanted, depth + 1) {
            Some(true) => return Some(true),
            Some(false) => {}
            None => unsaid = true,
        }
    }
    (!unsaid).then_some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schema() -> Value {
        json!({
            "$defs": {"Logo": {"type": "object"}},
            "properties": {
                "logo": {"$ref": "#/$defs/Logo"},
                "maybe": {"anyOf": [{"$ref": "#/$defs/Logo"}, {"type": "null"}]},
                "ids": {"type": ["array", "null"]},
                "count": {"type": "integer"},
                "on": {"type": "boolean"},
                "text": {"type": "string"},
                "either": {"oneOf": [{"type": "string"}, {"type": "object"}]},
                "any": {"description": "says no type"},
            },
        })
    }

    #[test]
    fn a_value_sent_as_text_is_read_as_the_parameter_takes_it() {
        let sent = json!({"logo": "{\"a\":1}", "maybe": "{\"a\":1}", "ids": "[1]",
            "count": "3", "on": "true"});
        assert_eq!(
            typed(sent, &schema()),
            json!({"logo": {"a": 1}, "maybe": {"a": 1}, "ids": [1], "count": 3, "on": true})
        );
    }

    #[test]
    fn everything_that_does_not_fit_is_named_at_once() {
        let schema = json!({
            "$defs": {"Version": {"type": "object", "additionalProperties": false,
                "required": ["text", "format"],
                "properties": {"text": {"type": "string"},
                    "format": {"enum": ["reel", "story"]},
                    "title": {"type": ["string", "null"]}}}},
            "type": "object", "additionalProperties": false, "required": ["id", "key", "versions"],
            "properties": {"id": {"type": "string", "format": "uuid"},
                "count": {"type": "integer"}, "note": {"type": "string"},
                "one": {"anyOf": [{"$ref": "#/$defs/Version"}, {"type": "null"}]},
                "either": {"oneOf": [{"type": "string"}, {"type": "object"}]},
                "versions": {"type": "array", "items": {"$ref": "#/$defs/Version"}}},
        });
        let sent = json!({"note": 3, "count": 1.5, "id": "x", "either": {"x": 1}, "one": {"text": "t", "format": "reel"},
            "versions": [{"caption": "x", "format": "post", "title": null}]});
        let fields: Vec<_> = mismatches(&sent, &schema)
            .iter()
            .map(|m| m["field"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            fields,
            [
                "key",
                "count",
                "id",
                "note",
                "versions[0].text",
                "versions[0].caption",
                "versions[0].format"
            ]
        );
        let fits = json!({"id": "01a2d0f0-0000-7000-8000-000000000000", "count": 2, "one": null, "versions": [{"text": "t", "format": "story"}]});
        assert_eq!(
            mismatches(&fits, &schema).len(),
            1,
            "only the key is left out"
        );
    }

    #[test]
    fn text_stays_text_wherever_it_may_be_text_or_does_not_fit() {
        let sent = json!({"text": "{\"a\":1}", "either": "{\"a\":1}", "any": "[1]",
            "unknown": "[1]", "logo": "[1]", "count": "{\"a\":1}", "on": "yes",
            "ids": "[1"});
        assert_eq!(typed(sent.clone(), &schema()), sent);
    }
}
