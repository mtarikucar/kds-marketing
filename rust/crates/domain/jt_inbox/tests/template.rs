use jt_inbox::{check_template, fill_template, template_value, template_variables};
use std::collections::BTreeMap;

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

#[test]
fn a_templates_variables_are_read_and_filled() {
    let body = "Hello {{first_name}}, order {{ order_no }} is ready, {{first_name}}.";
    assert_eq!(template_variables(body), ["first_name", "order_no"]);
    assert_eq!(
        fill_template(body, &map(&[("first_name", "Ada"), ("order_no", "{{42}}")])),
        "Hello Ada, order {{42}} is ready, Ada."
    );
    // Numbered variables go by number, whatever comes first in the text.
    assert_eq!(template_variables("a {{10}} b {{2}} c"), ["2", "10"]);
    assert_eq!(
        template_value(" two\n lines\tand   gaps "),
        "two lines and gaps"
    );
}

#[test]
fn a_template_meta_would_refuse_is_refused_before_it_is_sent() {
    let ada = map(&[("name", "Ada")]);
    let check = |name: &str, lang: &str, body: &str, ex: &BTreeMap<String, String>| {
        check_template(name, lang, body, None, ex).map_err(|f| f.reason)
    };
    let ok = "Hello {{name}}, your order is ready.";
    assert_eq!(check("order_ready", "tr", ok, &ada), Ok(()));
    assert_eq!(check("order_ready", "en_US", "Hello.", &map(&[])), Ok(()));
    for (name, lang, body, ex, reason) in [
        ("Order ready", "tr", ok, &ada, "template_name_invalid"),
        (
            "order_ready",
            "Turkish",
            ok,
            &ada,
            "template_language_invalid",
        ),
        ("order_ready", "tr", " ", &ada, "template_body_length"),
        (
            "order_ready",
            "tr",
            "{{name}}, hello.",
            &ada,
            "template_variable_at_edge",
        ),
        (
            "order_ready",
            "tr",
            "Hello {{name}}",
            &ada,
            "template_variable_at_edge",
        ),
        (
            "order_ready",
            "tr",
            "Hello {{name}, hi.",
            &ada,
            "template_variable_invalid",
        ),
        (
            "order_ready",
            "tr",
            "Hello {{Your Name}}, hi.",
            &ada,
            "template_variable_invalid",
        ),
        (
            "order_ready",
            "tr",
            "Hello {{2}}, hi.",
            &ada,
            "template_variable_invalid",
        ),
        (
            "order_ready",
            "tr",
            ok,
            &map(&[]),
            "template_example_missing",
        ),
        (
            "order_ready",
            "tr",
            "Hello.",
            &ada,
            "template_variable_unknown",
        ),
    ] {
        assert_eq!(
            check(name, lang, body, ex),
            Err(reason),
            "{name} {lang} {body}"
        );
    }
    assert_eq!(
        check_template("a", "tr", "Hello.", Some("Bye {{name}}"), &map(&[])).map_err(|f| f.field),
        Err("footer")
    );
}
