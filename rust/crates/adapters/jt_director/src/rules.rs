//! What a function's input may be: the small part of JSON Schema an agent may write. Jeeta checks
//! it before the code runs, so the code does not have to.

use regex::Regex;
use serde_json::{Map, Value};

const KEYS: &[&str] = &[
    "type",
    "enum",
    "minimum",
    "maximum",
    "minLength",
    "maxLength",
    "pattern",
    "properties",
    "required",
    "items",
    "description",
];
const TYPES: &[&str] = &["string", "number", "integer", "boolean", "array", "object"];
/// The longest text a field takes unless its rule says otherwise.
const TEXT: u64 = 5_000;

/// Whether `rule` is one this file can check.
pub fn valid(rule: &Value, at: &str) -> Result<(), String> {
    let rule = rule
        .as_object()
        .ok_or_else(|| format!("{at}: kural nesne olmalı"))?;
    if let Some(key) = rule.keys().find(|k| !KEYS.contains(&k.as_str())) {
        return Err(format!("{at}: \"{key}\" desteklenmiyor"));
    }
    if let Some(t) = rule.get("type")
        && !t.as_str().is_some_and(|t| TYPES.contains(&t))
    {
        return Err(format!(
            "{at}: type şunlardan biri olmalı: {}",
            TYPES.join(", ")
        ));
    }
    if let Some(p) = rule.get("pattern") {
        Regex::new(p.as_str().unwrap_or("(")).map_err(|_| format!("{at}: pattern geçersiz"))?;
    }
    for (name, r) in fields(rule) {
        valid(r, &format!("{at}.{name}"))?;
    }
    rule.get("items")
        .map_or(Ok(()), |r| valid(r, &format!("{at}[]")))
}

fn fields(rule: &Map<String, Value>) -> impl Iterator<Item = (&String, &Value)> {
    rule.get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
}

/// Checks a whole input against its rule; an input is always an object.
pub fn check_input(value: &Value, rule: &Value) -> Result<(), String> {
    if !value.is_object() {
        return Err("girdi: object olmalı".into());
    }
    let mut rule = rule.as_object().cloned().unwrap_or_default();
    rule.insert("type".into(), "object".into());
    check(value, &Value::Object(rule), "girdi")
}

fn check(value: &Value, rule: &Value, at: &str) -> Result<(), String> {
    let empty = Map::new();
    let rule = rule.as_object().unwrap_or(&empty);
    let number = |key: &str| rule.get(key).and_then(Value::as_f64);
    let length = |key: &str| rule.get(key).and_then(Value::as_u64);
    let object = rule.contains_key("properties").then_some("object");
    if let Some(t) = rule.get("type").and_then(Value::as_str).or(object) {
        let fits = match t {
            "string" => value.is_string(),
            "number" => value.is_number(),
            "integer" => value.is_i64() || value.as_f64().is_some_and(|n| n.fract() == 0.0),
            "boolean" => value.is_boolean(),
            "array" => value.is_array(),
            _ => value.is_object(),
        };
        if !fits {
            return Err(format!("{at}: {t} olmalı"));
        }
    }
    if let Some(any) = rule.get("enum").and_then(Value::as_array)
        && !any.contains(value)
    {
        let any: Vec<String> = any
            .iter()
            .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned))
            .collect();
        return Err(format!("{at}: şunlardan biri olmalı: {}", any.join(", ")));
    }
    match value {
        Value::Number(_) => {
            let n = value.as_f64().unwrap_or(f64::NAN);
            if let Some(least) = number("minimum").filter(|m| n < *m) {
                return Err(format!("{at}: en az {least} olmalı"));
            }
            if let Some(most) = number("maximum").filter(|m| n > *m) {
                return Err(format!("{at}: en çok {most} olmalı"));
            }
        }
        Value::String(s) => {
            if length("minLength").is_some_and(|m| (s.trim().chars().count() as u64) < m) {
                return Err(format!("{at}: çok kısa ya da boş"));
            }
            if s.chars().count() as u64 > length("maxLength").unwrap_or(TEXT) {
                return Err(format!("{at}: çok uzun"));
            }
            if let Some(p) = rule.get("pattern").and_then(Value::as_str)
                && !Regex::new(p).is_ok_and(|p| p.is_match(s))
            {
                return Err(format!("{at}: biçimi yanlış"));
            }
        }
        Value::Array(items) => {
            if let Some(r) = rule.get("items") {
                for (i, v) in items.iter().enumerate() {
                    check(v, r, &format!("{at}[{i}]"))?;
                }
            }
        }
        Value::Object(given) if rule.contains_key("properties") || rule.contains_key("type") => {
            for name in rule
                .get("required")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let name = name.as_str().unwrap_or_default();
                if given.get(name).is_none_or(Value::is_null) {
                    return Err(format!("{at}.{name}: gerekli"));
                }
            }
            for (name, v) in given {
                let r = fields(rule)
                    .find(|(n, _)| *n == name)
                    .ok_or_else(|| format!("{at}.{name}: böyle bir alan yok"))?;
                if !v.is_null() {
                    check(v, r.1, &format!("{at}.{name}"))?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_input_is_held_to_its_rule() {
        let rule = json!({"properties": {
            "ad": {"type": "string", "minLength": 1},
            "adet": {"type": "integer", "minimum": 1, "maximum": 10},
            "tür": {"enum": ["a", "b"]},
            "liste": {"type": "array", "items": {"type": "string", "pattern": "^x"}},
        }, "required": ["ad"]});
        valid(&rule, "girdi").unwrap();
        for good in [
            json!({"ad": "x"}),
            json!({"ad": "x", "adet": 3, "tür": "b", "liste": ["x1"]}),
            json!({"ad": "x", "adet": null}),
        ] {
            check_input(&good, &rule).unwrap();
        }
        for (bad, says) in [
            (json!([]), "object"),
            (json!({}), "ad: gerekli"),
            (json!({"ad": "  "}), "çok kısa"),
            (json!({"ad": "x", "adet": 1.5}), "integer"),
            (json!({"ad": "x", "adet": 11}), "en çok 10"),
            (json!({"ad": "x", "tür": "c"}), "a, b"),
            (json!({"ad": "x", "liste": ["y"]}), "liste[0]: biçimi"),
            (json!({"ad": "x", "başka": 1}), "böyle bir alan yok"),
        ] {
            let e = check_input(&bad, &rule).unwrap_err();
            assert!(e.contains(says), "{bad}: {e}");
        }
        assert!(
            check_input(&json!({"a": 1}), &json!({})).is_err(),
            "no rule takes no field"
        );
        assert!(valid(&json!({"oneOf": []}), "girdi").is_err());
        assert!(valid(&json!({"properties": {"a": {"pattern": "("}}}), "girdi").is_err());
    }
}
