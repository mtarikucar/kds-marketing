//! An error report says whose work broke: every `tracing::error!` that ships names a module
//! (`tags.module`), so one broken module is told from another.

use jt_archtest::{rust_sources_in, workspace_dir};

/// Logged when the process itself stops, not by any module.
const PROCESS_ONLY: &str = "\"jeeta stopped\"";

#[test]
fn every_error_that_ships_names_its_module() {
    let root = workspace_dir();
    let mut found = 0;
    let mut nameless = Vec::new();
    for dir in [
        "bin/jeeta",
        "crates/jt_app",
        "crates/adapters/jt_mcp",
        "crates/adapters/jt_own_code",
        "crates/adapters/jt_panel_http",
        "crates/adapters/jt_webhook",
    ] {
        for (path, source) in rust_sources_in(&root.join(dir)) {
            for (at, _) in source.match_indices("tracing::error!(") {
                found += 1;
                let rest = &source[at..];
                let report = &rest[..rest.find(");").unwrap_or(rest.len())];
                if !report.contains("tags.module") && !report.contains(PROCESS_ONLY) {
                    let line = source[..at].lines().count();
                    nameless.push(format!("{}:{line}", path.display()));
                }
            }
        }
    }
    assert!(found >= 20, "the error reports are found ({found})");
    assert!(nameless.is_empty(), "no `tags.module` in {nameless:#?}");
}
