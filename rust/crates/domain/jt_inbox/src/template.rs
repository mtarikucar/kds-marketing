//! WhatsApp message templates: the texts Meta approves beforehand and delivers at any time, also
//! when the customer last wrote more than 24 hours ago. Pure rules: a template's variables, what
//! a new one must hold to before it is sent for approval, and its text with the variables filled.
//!
//! Meta's rules (<https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/overview>):
//! a name in lowercase letters, digits and underscores; variables `{{first_name}}` or `{{1}}`,
//! each with an example; a body that neither starts nor ends with one.

use std::collections::BTreeMap;

/// The longest name of a template.
pub const MAX_TEMPLATE_NAME: usize = 512;
/// The longest body of a template, in characters.
pub const MAX_TEMPLATE_BODY: usize = 1024;
/// The longest footer of a template, in characters.
pub const MAX_TEMPLATE_FOOTER: usize = 60;

/// A template's body and what stands beside it is not one Meta takes: the field, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TemplateFault {
    pub field: &'static str,
    pub reason: &'static str,
}

const fn fault(field: &'static str, reason: &'static str) -> TemplateFault {
    TemplateFault { field, reason }
}

/// One piece of a body: text as it is, or a variable.
enum Piece<'a> {
    Text(&'a str),
    Variable(&'a str),
}

/// `body` in pieces; braces that open or close no variable stay text.
fn pieces(body: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(open) = rest.find("{{") {
        let Some(len) = rest[open + 2..].find("}}") else {
            break;
        };
        if open > 0 {
            out.push(Piece::Text(&rest[..open]));
        }
        out.push(Piece::Variable(rest[open + 2..open + 2 + len].trim()));
        rest = &rest[open + 2 + len + 2..];
    }
    if !rest.is_empty() {
        out.push(Piece::Text(rest));
    }
    out
}

/// The variables of `body`, each once: numbered ones by number, named ones as they first come.
pub fn template_variables(body: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for piece in pieces(body) {
        if let Piece::Variable(name) = piece
            && !out.iter().any(|known| known == name)
        {
            out.push(name.to_owned());
        }
    }
    if !named_variables(&out) {
        out.sort_by_key(|n| n.parse::<u32>().unwrap_or(u32::MAX));
    }
    out
}

/// Whether `variables` are named (`first_name`) rather than numbered (`1`).
pub fn named_variables(variables: &[String]) -> bool {
    variables
        .iter()
        .any(|v| !v.bytes().all(|b| b.is_ascii_digit()))
}

/// `body` with every variable replaced by its value of `values`; one without a value stays.
pub fn fill_template(body: &str, values: &BTreeMap<String, String>) -> String {
    pieces(body)
        .into_iter()
        .map(|piece| match piece {
            Piece::Text(text) => text.to_owned(),
            Piece::Variable(name) => values
                .get(name)
                .cloned()
                .unwrap_or_else(|| format!("{{{{{name}}}}}")),
        })
        .collect()
}

/// A variable's value as WhatsApp takes it: on one line, single spaces.
pub fn template_value(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether a new template may be sent for approval: its name, its language code, its body, its
/// footer and an example for every variable.
pub fn check_template(
    name: &str,
    language: &str,
    body: &str,
    footer: Option<&str>,
    examples: &BTreeMap<String, String>,
) -> Result<(), TemplateFault> {
    if name.is_empty()
        || name.len() > MAX_TEMPLATE_NAME
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err(fault("name", "template_name_invalid"));
    }
    let (tongue, region) = match language.split_once('_') {
        Some((tongue, region)) => (tongue, Some(region)),
        None => (language, None),
    };
    if !(2..=3).contains(&tongue.len())
        || !tongue.bytes().all(|b| b.is_ascii_lowercase())
        || region.is_some_and(|r| {
            !(2..=3).contains(&r.len()) || !r.bytes().all(|b| b.is_ascii_uppercase())
        })
    {
        return Err(fault("language", "template_language_invalid"));
    }
    if body.trim().is_empty() || body.chars().count() > MAX_TEMPLATE_BODY {
        return Err(fault("body", "template_body_length"));
    }
    if footer.is_some_and(|f| f.chars().count() > MAX_TEMPLATE_FOOTER || f.contains("{{")) {
        return Err(fault("footer", "template_footer_invalid"));
    }
    let pieces = pieces(body);
    if pieces
        .iter()
        .any(|p| matches!(p, Piece::Text(t) if t.contains("{{") || t.contains("}}")))
    {
        return Err(fault("body", "template_variable_invalid"));
    }
    let blank = |p: Option<&Piece<'_>>| match p {
        Some(Piece::Text(t)) => t.trim().is_empty(),
        _ => true,
    };
    let variables = template_variables(body);
    if !variables.is_empty() && (blank(pieces.first()) || blank(pieces.last())) {
        return Err(fault("body", "template_variable_at_edge"));
    }
    if named_variables(&variables) {
        if variables.iter().any(|v| {
            !v.starts_with(|c: char| c.is_ascii_lowercase())
                || !v
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        }) {
            return Err(fault("body", "template_variable_invalid"));
        }
    } else if variables
        .iter()
        .zip(1u32..)
        .any(|(v, n)| *v != n.to_string())
    {
        return Err(fault("body", "template_variable_invalid"));
    }
    if variables
        .iter()
        .any(|v| examples.get(v).is_none_or(|e| e.trim().is_empty()))
    {
        return Err(fault("examples", "template_example_missing"));
    }
    if examples.keys().any(|k| !variables.contains(k)) {
        return Err(fault("examples", "template_variable_unknown"));
    }
    Ok(())
}
