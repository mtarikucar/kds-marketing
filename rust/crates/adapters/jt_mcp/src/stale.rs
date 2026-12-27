//! Arguments of an agent whose tool list is older than this release. Such a client does not know
//! the type of a parameter added since and sends its value as JSON text; read back by the tool's
//! own schema, a new parameter works without the agent connecting again.

use serde_json::{Map, Value};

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
    use serde_json::json;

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
    fn text_stays_text_wherever_it_may_be_text_or_does_not_fit() {
        let sent = json!({"text": "{\"a\":1}", "either": "{\"a\":1}", "any": "[1]",
            "unknown": "[1]", "logo": "[1]", "count": "{\"a\":1}", "on": "yes",
            "ids": "[1"});
        assert_eq!(typed(sent.clone(), &schema()), sent);
    }
}
