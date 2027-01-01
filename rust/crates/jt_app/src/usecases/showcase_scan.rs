//! What a machine sees in the code of a module before the showcase's reviewer reads it: places worth
//! a second look, and what changed since a version they read. It refuses nothing; the closed box
//! keeps the code from what it may not do, whatever it says.

use serde::Serialize;

use crate::ports::showcase::PackedCode;

/// How many lines are told for one reason, so that many of a small one hide no other; and the most
/// characters of a line shown.
const MOST: usize = 10;
const SHOWN: usize = 200;
/// A line, or an unbroken run of letters and digits, longer than this hides what it says.
const LONG_LINE: usize = 1_000;
const LONG_WORD: usize = 200;
/// How many lines stand around a change.
const AROUND: usize = 3;
/// How many pairs of lines are compared; past it the middle counts as new altogether.
const PAIRS: usize = 4_000_000;

/// Why a line is worth a second look.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// It makes code out of text while it runs.
    MakesCode,
    /// It tries to reach something outside its box.
    ReachesOut,
    /// It turns numbers or coded text into words.
    Decodes,
    /// It holds characters that do not show.
    Unseen,
    /// It is too long to be read.
    Unreadable,
    /// It names an address on the web.
    Address,
    /// It asks for a password or a card.
    AsksSecret,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub why: Why,
    /// Whether it stands in the tests and not in the code.
    pub in_tests: bool,
    /// The line there, from 1.
    pub line: usize,
    pub text: String,
}

/// What gives a line away, in small letters and without spaces.
const SIGNS: [(Why, &[&str]); 5] = [
    (
        Why::MakesCode,
        &[
            "eval(",
            "eval)",
            "newfunction(",
            "function(\"",
            "function('",
            "function(`",
            "constructor(\"",
            "constructor('",
            "constructor.constructor",
            "settimeout(\"",
            "settimeout('",
        ],
    ),
    (
        Why::ReachesOut,
        &[
            "fetch(",
            "xmlhttprequest",
            "websocket",
            "eventsource",
            "sendbeacon",
            "import(",
            "require(",
            "document.cookie",
            "localstorage",
            "window.parent",
            "window.top",
            "window.open",
            "globalthis",
            "__proto__",
        ],
    ),
    (
        Why::Decodes,
        &[
            "\\x",
            "\\u",
            "fromcharcode",
            "fromcodepoint",
            "atob(",
            "unescape(",
            "decodeuri",
        ],
    ),
    (Why::Address, &["http://", "https://", "wss://"]),
    (
        Why::AsksSecret,
        &[
            "type=\"password\"",
            "type='password'",
            "type=password",
            "cc-number",
            "cc-csc",
        ],
    ),
];

/// The lines of the code and of its tests worth a second look, in their order; and how many more
/// there are, when one reason alone holds for many.
pub fn findings(code: &PackedCode) -> (Vec<Finding>, usize) {
    let (mut out, mut left_out) = (Vec::<Finding>::new(), 0);
    for (in_tests, text) in [(false, &code.code), (true, &code.tests)] {
        for (i, text) in text.lines().enumerate() {
            for why in whys(text) {
                if out.iter().filter(|f| f.why == why).count() == MOST {
                    left_out += 1;
                    continue;
                }
                let shown = text.trim().chars().filter(|c| !unseen(*c));
                out.push(Finding {
                    why,
                    in_tests,
                    line: i + 1,
                    text: shown.take(SHOWN).collect(),
                });
            }
        }
    }
    (out, left_out)
}

/// The reasons to look at one line twice.
fn whys(line: &str) -> Vec<Why> {
    let small: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    let small = small.to_lowercase();
    let signs = SIGNS
        .iter()
        .filter(|(_, words)| words.iter().any(|w| small.contains(w)));
    let mut whys: Vec<Why> = signs.map(|(why, _)| *why).collect();
    if line.chars().any(unseen) {
        whys.push(Why::Unseen);
    }
    let mut words = line.split(|c: char| !(c.is_ascii_alphanumeric() || "+/=_".contains(c)));
    if line.chars().count() > LONG_LINE || words.any(|w| w.len() > LONG_WORD) {
        whys.push(Why::Unreadable);
    }
    whys
}

/// Characters that show nothing or turn the direction of what follows.
pub(super) fn unseen(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{2028}' | '\u{2029}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
        || (c.is_control() && c != '\t')
}

/// The words and names of `text`.
pub(super) fn words_of(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
}

/// Where the tag that `rest` begins with ends: a `>` in quotes or of an arrow does not end it.
fn tag_end(rest: &str) -> usize {
    let (mut quote, mut last) = (None, ' ');
    for (i, c) in rest.char_indices() {
        match quote {
            Some(q) if q == c => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '>' && last != '=' => return i,
            None => {}
        }
        last = c;
    }
    rest.len()
}

/// What in the pages written in `code` leaves somebody out who hears a page instead of seeing it:
/// a picture without words, a field nobody named.
pub(super) fn mark_up(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (i, _) in code.match_indices('<') {
        let rest = &code[i + 1..];
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric());
        let (name, after) = rest.split_at(end.unwrap_or(rest.len()));
        // `i<input.length` and `i<input && x` compare; a tag goes on with a name, or ends.
        let goes_on = after.trim_start().chars().next();
        let tag_like = after.starts_with(|c: char| c.is_whitespace() || "/>".contains(c))
            && goes_on.is_some_and(|c| c.is_ascii_alphabetic() || "/>$".contains(c));
        if !tag_like {
            continue;
        }
        let tag = &rest[..tag_end(rest)];
        let says = |names: &[&str]| names.iter().any(|n| tag.contains(n));
        let line = code[..i].matches('\n').count() + 1;
        match name {
            "img" if !says(&["alt="]) => {
                out.push(format!(
                    "line {line}: a picture without alt, which says what it shows"
                ));
            }
            "input" | "select" | "textarea" => {
                let hidden = ["hidden", "submit", "button"];
                let hidden = hidden.iter().any(|t| {
                    says(&[
                        &format!("type=\"{t}\""),
                        &format!("type='{t}'"),
                        &format!("type={t}"),
                    ])
                });
                let before = &code[..i];
                let inside = before.rfind("<label") > before.rfind("</label");
                let id = tag
                    .split_once(" id=")
                    .map(|(_, id)| id.trim_start_matches(['"', '\'']));
                let id = id.and_then(|id| id.split(['"', '\'', ' ', '/']).next());
                let named = id.filter(|id| !id.is_empty()).is_some_and(|id| {
                    [
                        format!("for=\"{id}\""),
                        format!("for='{id}'"),
                        format!("for={id}"),
                    ]
                    .iter()
                    .any(|f| code.contains(f))
                });
                if !hidden && !inside && !named && !says(&["aria-label", "title="]) {
                    out.push(format!(
                        "line {line}: a field without a label or aria-label"
                    ));
                }
            }
            _ => {}
        }
    }
    out
}

/// The lines that differ between two texts, with `AROUND` lines around each change: `+` stands
/// before a new one, `-` before one that is gone, `…` where lines are left out.
pub fn changed_lines(old: &str, new: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let all = compared(&a, &b);
    let near = |i: usize| {
        let from = i.saturating_sub(AROUND);
        let to = (i + AROUND + 1).min(all.len());
        all[from..to].iter().any(|(mark, _)| *mark != ' ')
    };
    let (mut out, mut skipped) = (String::new(), false);
    for (i, (mark, line)) in all.iter().enumerate() {
        if !near(i) {
            skipped = true;
            continue;
        }
        if std::mem::take(&mut skipped) {
            out.push_str("…\n");
        }
        out.push(*mark);
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Every line of both with its mark: the longest run of lines they share stays.
fn compared<'a>(a: &[&'a str], b: &[&'a str]) -> Vec<(char, &'a str)> {
    let head = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let (a, b, start) = (&a[head..], &b[head..], &a[..head]);
    let tail = a.iter().rev().zip(b.iter().rev());
    let tail = tail.take_while(|(x, y)| x == y).count();
    let (a, end) = a.split_at(a.len() - tail);
    let b = &b[..b.len() - tail];
    let mut out: Vec<_> = start.iter().map(|l| (' ', *l)).collect();
    if a.len().saturating_mul(b.len()) > PAIRS {
        out.extend(a.iter().map(|l| ('-', *l)));
        out.extend(b.iter().map(|l| ('+', *l)));
    } else {
        // shared[i][j]: how many lines a[i..] and b[j..] share in order.
        let mut shared = vec![vec![0_u32; b.len() + 1]; a.len() + 1];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                shared[i][j] = if a[i] == b[j] {
                    shared[i + 1][j + 1] + 1
                } else {
                    shared[i + 1][j].max(shared[i][j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < a.len() || j < b.len() {
            if i < a.len() && j < b.len() && a[i] == b[j] {
                out.push((' ', a[i]));
                (i, j) = (i + 1, j + 1);
            } else if j == b.len() || (i < a.len() && shared[i + 1][j] >= shared[i][j + 1]) {
                out.push(('-', a[i]));
                i += 1;
            } else {
                out.push(('+', b[j]));
                j += 1;
            }
        }
    }
    out.extend(end.iter().map(|l| (' ', *l)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_without_a_name_is_told_from_a_comparison() {
        for fine in [
            "for (let i = 0; i<input.length; i++) {}",
            "if (i<input && ok) {}",
            r#"<input onclick="() => go()" aria-label="Phone">"#,
            r#"<label>Phone <input name="p"></label>"#,
            r#"<label for="p">Phone</label><input id="p">"#,
            r#"<label for="p">Phone</label><input data-id="x" id="p">"#,
            r#"<input type="hidden" name="k"><img src="a" alt="A cup">"#,
        ] {
            assert_eq!(mark_up(fine), Vec::<String>::new(), "{fine}");
        }
        for bad in [
            "<input>",
            "Phone<input name='p'>",
            "<img src='a>b'>",
            "<textarea rows=3>",
        ] {
            assert_eq!(mark_up(bad).len(), 1, "{bad}");
        }
    }

    fn seen(code: &str) -> Vec<(Why, usize)> {
        let code = PackedCode {
            code: code.into(),
            tests: String::new(),
            uses: vec![],
            does: vec![],
            screens: vec![],
            health_records: false,
        };
        findings(&code).0.iter().map(|f| (f.why, f.line)).collect()
    }

    #[test]
    fn what_hides_or_reaches_out_is_found_where_it_stands() {
        assert_eq!(seen("const a = 1;\nctx.all(\"select 1\");"), []);
        for makes in [
            "a\neval (x)",
            "\n(0, eval)(x)",
            "\nf = Function('return 1')",
        ] {
            assert_eq!(seen(makes), [(Why::MakesCode, 2)], "{makes}");
        }
        assert_eq!(
            seen("await fetch('https://a.example')"),
            [(Why::ReachesOut, 1), (Why::Address, 1)]
        );
        assert_eq!(seen("x = atob(y)"), [(Why::Decodes, 1)]);
        assert_eq!(seen(r#"x["\x65val"]"#), [(Why::Decodes, 1)]);
        assert_eq!(seen("run: function (ctx) { medieval(ctx) }").len(), 1);
        assert_eq!(seen("if (a\u{202e}b)"), [(Why::Unseen, 1)]);
        assert_eq!(
            seen(&format!("x = '{}'", "QUJD".repeat(60))),
            [(Why::Unreadable, 1)]
        );
        assert_eq!(seen("<input type=\"password\">"), [(Why::AsksSecret, 1)]);
    }

    #[test]
    fn many_of_one_reason_hide_no_other_and_the_tests_are_read_too() {
        let code = PackedCode {
            code: "// https://a.example\n".repeat(MOST + 3) + "atob(x)",
            tests: "eval(x)".into(),
            uses: vec![],
            does: vec![],
            screens: vec![],
            health_records: false,
        };
        let (found, left_out) = findings(&code);
        assert_eq!((found.len(), left_out), (MOST + 2, 3));
        assert!(found[MOST].why == Why::Decodes && !found[MOST].in_tests);
        assert!(found[MOST + 1].why == Why::MakesCode && found[MOST + 1].in_tests);
    }

    #[test]
    fn only_what_changed_is_shown_with_its_neighbours() {
        assert_eq!(changed_lines("a\nb", "a\nb"), "");
        let old = "1\n2\n3\n4\n5\n6\n7\n8\n9";
        let new = "1\n2\n3\n4\nfive\n6\n7\n8\n9\n10";
        assert_eq!(
            changed_lines(old, new),
            "…\n 2\n 3\n 4\n-5\n+five\n 6\n 7\n 8\n 9\n+10\n"
        );
        assert_eq!(changed_lines("a\nb\nc", "x\nb\ny"), "-a\n+x\n b\n-c\n+y\n");
    }
}
