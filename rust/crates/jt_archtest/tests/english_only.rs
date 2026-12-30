//! Jeeta speaks English only (owner, 29 December 2026): no page, message, mail or tool of its own
//! is written in Turkish. The panel's half of the rule is `rust/panel/src/i18n/english.test.ts`.
//!
//! What is listed below is not Jeeta speaking: words read from or written to a business's own
//! customers in their language, letters folded for a search, and names of outside services.

use std::path::{Path, PathBuf};

use jt_archtest::{shipped_literals_in, workspace_dir};

/// Files, or folders ending in `/`, whose Turkish is not Jeeta's own voice.
const NOT_JEETA_SPEAKING: &[&str] = &[
    // Written to a business's customers, or read from what they wrote.
    "crates/domain/jt_calls/src/opening.rs",
    "crates/domain/jt_calls/src/phrases.rs",
    "crates/domain/jt_inbox/src/autoreply.rs",
    "crates/domain/jt_inbox/src/order.rs",
    "crates/domain/jt_inbox/src/text.rs",
    "crates/domain/jt_outreach/src/footer.rs",
    "crates/adapters/jt_webhook/src/links.rs",
    "crates/jt_app/src/usecases/inbox/autoreply.rs",
    "crates/jt_app/src/usecases/inbox/autoreply/orders.rs",
    "bridge/voice/src/",
    // The letters a search folds and a list is put in order by.
    "crates/domain/jt_prospects/src/keys.rs",
    // What a post claims, and what a caller asks of the line.
    "crates/domain/jt_studio/src/claims.rs",
    "crates/jt_app/src/usecases/board.rs",
    "crates/jt_app/src/usecases/calls/line.rs",
    // Buttons pressed in another app, and the answers of Turkish phone companies.
    "crates/jt_app/src/usecases/devices/chat_send.rs",
    "crates/adapters/jt_netgsm/src/",
    "crates/adapters/jt_verimor/src/",
];

/// Names with no English form.
const NAMES: &[&str] = &["İYS", "Türkiye", "Curaçao", "A.Ş.", "Ltd. Şti."];

/// Words that Turkish has and English does not, for a sentence with none of its letters.
const WORDS: &[&str] = &["bir", "ve", "ile", "bu", "icin", "yeniden", "olarak"];

fn is_turkish(text: &str) -> bool {
    let text = NAMES
        .iter()
        .fold(text.to_owned(), |text, name| text.replace(name, ""));
    let words: Vec<&str> = text.split_whitespace().collect();
    text.contains(|c: char| "çğıöşüÇĞİÖŞÜ".contains(c))
        || (words.len() > 2 && words.iter().any(|w| WORDS.contains(w)))
}

/// The folders of the workspace whose program or guides run in the product.
fn shipped_dirs() -> Vec<PathBuf> {
    let root = workspace_dir();
    [
        "crates",
        "crates/domain",
        "crates/adapters",
        "bin",
        "bridge",
    ]
    .iter()
    .flat_map(|dir| std::fs::read_dir(root.join(dir)).expect("a folder of the workspace"))
    .map(|entry| entry.expect("a folder of the workspace").path())
    .filter(|dir| dir.join("src").is_dir())
    .filter(|dir| !dir.ends_with("jt_testkit") && !dir.ends_with("jt_archtest"))
    .collect()
}

fn relative(path: &Path) -> String {
    let root = workspace_dir();
    path.strip_prefix(&root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn allowed(path: &str) -> bool {
    NOT_JEETA_SPEAKING
        .iter()
        .any(|a| path == *a || (a.ends_with('/') && path.starts_with(a)))
}

#[test]
fn the_server_speaks_english_only() {
    let mut read = 0;
    let mut turkish = Vec::new();
    for dir in shipped_dirs() {
        for (path, line, text) in shipped_literals_in(&dir) {
            read += 1;
            let path = relative(&path);
            if !allowed(&path) && is_turkish(&text) {
                let start: String = text.chars().take(80).collect();
                turkish.push(format!("{path}:{line}: {start}"));
            }
        }
        // The guides agents read are files of their own.
        for (path, text) in guides(&dir.join("src")) {
            for (i, line) in text.lines().enumerate() {
                if is_turkish(line) {
                    turkish.push(format!("{}:{}: {line}", relative(&path), i + 1));
                }
            }
        }
    }
    assert!(read > 10_000, "the sources are found ({read} literals)");
    assert!(
        turkish.is_empty(),
        "Jeeta speaks English only:\n{}",
        turkish.join("\n")
    );
}

fn guides(dir: &Path) -> Vec<(PathBuf, String)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .flat_map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                return guides(&path);
            }
            if path.extension().is_none_or(|e| e != "md") {
                return Vec::new();
            }
            let text = std::fs::read_to_string(&path).expect("a guide");
            vec![(path, text)]
        })
        .collect()
}

#[test]
fn every_exception_still_has_turkish_in_it() {
    let texts: Vec<(String, String)> = shipped_dirs()
        .iter()
        .flat_map(|dir| shipped_literals_in(dir))
        .map(|(path, _, text)| (relative(&path), text))
        .collect();
    for exception in NOT_JEETA_SPEAKING {
        assert!(
            texts.iter().any(|(path, text)| {
                (path == exception || (exception.ends_with('/') && path.starts_with(exception)))
                    && is_turkish(text)
            }),
            "{exception} has no Turkish any more: take it off the list"
        );
    }
}

#[test]
fn turkish_is_told_from_english_and_from_names() {
    for turkish in ["Şu an yapılamadı", "yeniden dene ve bitir"] {
        assert!(is_turkish(turkish), "{turkish}");
    }
    for english in ["İYS is not connected", "Not possible right now", "bu", "ve"] {
        assert!(!is_turkish(english), "{english}");
    }
}
