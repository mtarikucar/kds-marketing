use std::collections::BTreeSet;

use jt_archtest::{direct_deps, mentions_word, metadata, workspace_dir, workspace_packages};

// What every domain crate may depend on: serialisation, ids, time, error derives, and the two
// foundational domain crates. `jt_ledger` uses the ids of `jt_tenancy`, `jt_strategy` uses both
// (the ids, and `Actor` for who wrote what), and `jt_capability` uses both (the ids, and the
// ledger's list of secret key names).
const DOMAIN_ALLOW: &[&str] = &[
    "serde",
    "serde_json",
    "uuid",
    "time",
    "thiserror",
    "jt_tenancy",
    "jt_ledger",
];

// The connector domain also uses `jt_capability` (capability ids, kinds, statuses and the
// secret-key predicate), and it computes webhook signatures, the OAuth state's MAC and the PKCE
// challenge itself (pure functions over bytes, no I/O). HMAC, base64 and constant-time
// comparison stay connector-only; inbox also uses SHA-256 below. No cipher: sealing stays behind `SecretBox`
// port.
const CONNECTOR_EXTRA_ALLOW: &[&str] = &["jt_capability", "hmac", "sha2", "base64", "subtle"];

// Inbox records refer to capabilities and may speak connector domain types. SHA-256 produces
// pure erasure replay keys; no I/O. The shared domain/application allowlists remain unchanged.
// The automatic replies' money rules normalise a text (NFKC) before they read it.
const INBOX_EXTRA_ALLOW: &[&str] = &[
    "jt_capability",
    "jt_connector",
    "sha2",
    "unicode-normalization",
];

/// Every domain crate, with what it may depend on beyond [`DOMAIN_ALLOW`].
const DOMAIN_CRATES: &[(&str, &[&str])] = &[
    ("jt_tenancy", &[]),
    ("jt_ledger", &[]),
    ("jt_strategy", &[]),
    ("jt_capability", &[]),
    ("jt_connector", CONNECTOR_EXTRA_ALLOW),
    ("jt_inbox", INBOX_EXTRA_ALLOW),
    // The studio fingerprints its edit documents (design 2026-11-29 §3.4, §5.3): SHA-256 over
    // canonical JSON, pure.
    (
        "jt_studio",
        &["jt_strategy", "jt_capability", "url", "sha2"],
    ),
    // Calls fence on inbox consent and journeys, and name the capability they use.
    ("jt_calls", &["jt_capability", "jt_inbox"]),
    // Device commands are a platform-neutral vocabulary: nothing beyond the shared allowlist.
    ("jt_devices", &[]),
    // The wire between the server and a device bridge speaks the device vocabulary.
    ("jt_device_protocol", &["jt_devices"]),
    // The prospect pool: phones and emails normalise through `jt_inbox::normalise` and a
    // promotion names the inbox person and journey; `url` parses websites and does IDNA; the
    // rubric and the research areas are the strategy's types.
    ("jt_prospects", &["jt_inbox", "jt_strategy", "url"]),
    // Outreach: audiences name inbox people, journey stages, source and recipient kinds, and
    // the policy's business-basis channels (`jt_inbox`); a campaign's sending window is a
    // capability's working hours, validated by its rules (`jt_capability::Hours`); a prospect
    // filter names research tasks (`jt_prospects`); `url` checks template and privacy links.
    (
        "jt_outreach",
        &["jt_inbox", "jt_capability", "jt_prospects", "url"],
    ),
    // The knowledge base: its seed mapping reads the strategy's sections, and its attachments
    // and notes name studio files (`jt_studio::FileId`).
    ("jt_knowledge", &["jt_strategy", "jt_studio"]),
];

#[test]
fn domain_crates_depend_only_on_pure_crates() {
    for (c, extra) in DOMAIN_CRATES {
        for d in direct_deps(c) {
            assert!(
                DOMAIN_ALLOW.contains(&d.as_str()) || extra.contains(&d.as_str()),
                "{c} depends on {d}, which is not on its allowlist"
            );
        }
    }
}

/// The device vocabulary is shared with a separate bridge program, so it names no workspace crate
/// at all, not even the two foundational domain crates the shared allowlist would let through.
#[test]
fn devices_depend_on_no_workspace_crate() {
    let deps = direct_deps("jt_devices");
    for d in &deps {
        assert!(
            ["serde", "serde_json", "uuid", "time", "thiserror"].contains(&d.as_str()),
            "jt_devices depends on {d}, which is not a plain serialisation, id, time or error crate"
        );
    }
    assert!(
        deps.contains("serde"),
        "jt_devices lost its serde dependency"
    );
}

/// The device wire protocol is compiled into the bridge program, which also builds on a machine
/// without the server, so it names `jt_devices` and plain serialisation, id, time and error
/// crates, and no other workspace crate: not even the two foundational domain crates the shared
/// allowlist would let through. `serde_json` is a normal dependency because the protocol reads a
/// poll's commands one at a time (`CommandsOut::decode_lenient`).
#[test]
fn device_protocol_depends_only_on_devices_and_plain_crates() {
    let deps = direct_deps("jt_device_protocol");
    for d in &deps {
        assert!(
            [
                "jt_devices",
                "serde",
                "serde_json",
                "time",
                "uuid",
                "thiserror"
            ]
            .contains(&d.as_str()),
            "jt_device_protocol depends on {d}, which is neither jt_devices nor a plain serialisation, id, time or error crate"
        );
    }
    for needed in ["jt_devices", "serde", "serde_json", "time", "uuid"] {
        assert!(
            deps.contains(needed),
            "jt_device_protocol lost its {needed} dependency"
        );
    }
}

/// The device bridge (`bridge/device`) is a program of its own, on the computer a phone is
/// plugged into: it reaches the server over HTTP only, and it builds and tests on Windows, where
/// `jt_pg` does not build. So no section of its manifest, tests included, names a workspace crate
/// but the device vocabulary and its wire protocol: not `jt_pg`, not `jt_app`, no adapter.
#[test]
fn device_bridge_depends_on_no_server_crate() {
    const BRIDGE: &str = "jeeta-device-bridge";
    let metadata = metadata();
    let bridge = metadata["packages"]
        .as_array()
        .expect("`cargo metadata` has no `packages` array")
        .iter()
        .find(|p| p["name"] == BRIDGE)
        .expect("jeeta-device-bridge is a workspace package");
    let workspace = workspace_packages();
    // Every kind: normal, dev and build dependencies.
    let named: BTreeSet<&str> = bridge["dependencies"]
        .as_array()
        .expect("package has no `dependencies` array")
        .iter()
        .map(|d| d["name"].as_str().expect("dependency has no `name`"))
        .collect();
    for d in &named {
        assert!(
            !workspace.contains(*d) || ["jt_devices", "jt_device_protocol"].contains(d),
            "{BRIDGE} depends on {d}: the bridge names no server crate"
        );
        assert_ne!(*d, "sqlx", "{BRIDGE} depends on sqlx");
    }
    for server in ["jt_pg", "jt_app", "jt_outbound", "jt_panel_http"] {
        assert!(!named.contains(server), "{BRIDGE} depends on {server}");
    }
    // Not vacuous: it speaks the protocol, over its own HTTP client.
    let deps = direct_deps(BRIDGE);
    for needed in ["jt_device_protocol", "jt_devices", "reqwest"] {
        assert!(
            deps.contains(needed),
            "{BRIDGE} lost its {needed} dependency"
        );
    }
}

/// The voice bridge (`bridge/voice`) is a program of its own beside the server, on the same host:
/// it reaches Jeeta, Asterisk and the speech services over loopback only, and builds and tests on
/// Windows. So no section of its manifest names a workspace crate but the calls domain (`jt_calls`,
/// pure, whose wire it speaks): not `jt_pg`, not `jt_app`, no adapter.
#[test]
fn voice_bridge_depends_on_no_server_crate() {
    const BRIDGE: &str = "jeeta-voice-bridge";
    let metadata = metadata();
    let bridge = metadata["packages"]
        .as_array()
        .expect("`cargo metadata` has no `packages` array")
        .iter()
        .find(|p| p["name"] == BRIDGE)
        .expect("jeeta-voice-bridge is a workspace package");
    let workspace = workspace_packages();
    // Every kind: normal, dev and build dependencies.
    let named: BTreeSet<&str> = bridge["dependencies"]
        .as_array()
        .expect("package has no `dependencies` array")
        .iter()
        .map(|d| d["name"].as_str().expect("dependency has no `name`"))
        .collect();
    for d in &named {
        assert!(
            !workspace.contains(*d) || *d == "jt_calls",
            "{BRIDGE} depends on {d}: the bridge names no server crate"
        );
        assert_ne!(*d, "sqlx", "{BRIDGE} depends on sqlx");
    }
    // Not vacuous: it speaks the calls wire, over its own HTTP and WebSocket clients.
    let deps = direct_deps(BRIDGE);
    for needed in ["jt_calls", "reqwest", "tokio-tungstenite"] {
        assert!(
            deps.contains(needed),
            "{BRIDGE} lost its {needed} dependency"
        );
    }
    // And it alone names the WebSocket client (`deny.toml` bans it elsewhere in the normal graph).
    let users: BTreeSet<String> = workspace_packages()
        .into_iter()
        .filter(|p| direct_deps(p).contains("tokio-tungstenite"))
        .collect();
    assert_eq!(
        users,
        BTreeSet::from([BRIDGE.to_owned()]),
        "direct users of tokio-tungstenite"
    );
}

/// Exact dependency sets: connector, inbox, studio, calls and outreach use capability types;
/// only connector, inbox and studio hash bytes, while the other crypto crates remain
/// connector-only (non-vacuous).
#[test]
fn domain_capability_and_crypto_dependencies_match_explicit_sets() {
    for krate in CONNECTOR_EXTRA_ALLOW {
        let users: BTreeSet<&str> = DOMAIN_CRATES
            .iter()
            .map(|(c, _)| *c)
            .filter(|c| direct_deps(c).contains(*krate))
            .collect();
        let expected = if *krate == "jt_capability" {
            BTreeSet::from([
                "jt_connector",
                "jt_inbox",
                "jt_studio",
                "jt_calls",
                "jt_outreach",
            ])
        } else if *krate == "sha2" {
            BTreeSet::from(["jt_connector", "jt_inbox", "jt_studio"])
        } else {
            BTreeSet::from(["jt_connector"])
        };
        assert_eq!(users, expected, "the domain crates depending on {krate}");
    }
}

// The application core: the domain crates, serialisation and time, and the pure-Rust crates
// behind `jt_app::std_impls` and token hashing, plus `tokio` only so `Argon2Hasher` can move its
// CPU-bound work onto a blocking thread, the `probe_all` job can bound its concurrent probes
// (a semaphore over a task set) and a long-poll can wait between its reads (a timer; no I/O of
// its own), `zeroize` for the plaintext the `SecretBox`
// port hands back, and `url` (a parser, no I/O) for the addresses the connector ports carry. No
// adapter, database, HTTP or cipher crate.
const APP_ALLOW: &[&str] = &[
    "jt_tenancy",
    "jt_ledger",
    "jt_strategy",
    "jt_capability",
    "jt_connector",
    "jt_inbox",
    "jt_studio",
    "jt_calls",
    "jt_devices",
    "jt_device_protocol",
    "jt_prospects",
    "jt_outreach",
    "jt_knowledge",
    "serde",
    "serde_json",
    "uuid",
    "time",
    "chrono",
    "chrono-tz",
    "thiserror",
    "async-trait",
    "argon2",
    "rand",
    // `sha1` is what an authenticator app counts with (RFC 6238), `crc32fast` what a ZIP is
    // checked with.
    "sha1",
    "crc32fast",
    "sha2",
    "hmac",
    "base64",
    "tracing",
    "tokio",
    "zeroize",
    "url",
];

#[test]
fn app_depends_on_no_adapter() {
    for d in direct_deps("jt_app") {
        assert!(
            APP_ALLOW.contains(&d.as_str()),
            "jt_app depends on {d}, which is not on its allowlist"
        );
    }
}

/// The bridge kernel is every bridge's, none's own: the kernel (`jt_app::usecases::bridges`) and
/// the bridges' signals (`jt_app::ports::bridges`) name no path of the voice bridge's calls
/// (`calls::…`, `…::calls`, nor `calls` in a `use`), outside comments, so the next bridge builds
/// on the kernel without them.
#[test]
fn the_bridge_kernel_names_no_calls() {
    let app = workspace_dir().join("crates/jt_app/src");
    let mut files = rust_files_under(&app.join("usecases/bridges"));
    files.push(app.join("ports/bridges.rs"));
    files.sort();
    assert!(files.len() >= 3, "the kernel's files moved: {files:?}");
    for file in files {
        let text = std::fs::read_to_string(&file).expect("a readable file");
        let code: Vec<&str> = text
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect();
        for line in &code {
            assert!(
                !line.contains("calls::") && !line.contains("::calls"),
                "{} names a path of the calls: {line}",
                file.display()
            );
        }
        // A grouped import (`use crate::usecases::{calls, …}`) may span lines: read it whole.
        for statement in code.join("\n").split(';') {
            let import: Vec<&str> = statement
                .lines()
                .skip_while(|line| {
                    let line = line.trim_start();
                    !["use ", "pub use ", "pub(crate) use "]
                        .iter()
                        .any(|start| line.starts_with(start))
                })
                .collect();
            let import = import.join("\n");
            assert!(
                !mentions_word(&import, "calls"),
                "{} imports the calls: {import}",
                file.display()
            );
        }
    }
}

#[test]
fn only_outbound_uses_reqwest_and_only_pg_uses_sqlx() {
    for c in [
        "jt_tenancy",
        "jt_ledger",
        "jt_strategy",
        "jt_capability",
        "jt_connector",
        "jt_inbox",
        "jt_studio",
        "jt_calls",
        "jt_devices",
        "jt_device_protocol",
        "jt_app",
        "jt_panel_http",
        "jt_mcp",
        "jt_seal",
        "jt_meta",
        "jt_netgsm",
        "jt_x",
        "jt_tiktok",
        "jt_telegram",
        "jt_verimor",
        "jt_paytr",
        "jt_own_box",
        "jt_own_code",
        "jt_linkedin",
        "jt_google",
        "jt_wake",
        "jt_claude",
        "jt_mcp_client",
        "jt_webhook",
        "jt_testkit",
        "jeeta",
    ] {
        let deps = direct_deps(c);
        assert!(!deps.contains("reqwest"), "{c} must not depend on reqwest");
        if c != "jt_testkit" && c != "jeeta" {
            assert!(!deps.contains("sqlx"), "{c} must not depend on sqlx");
        }
    }
}

/// The `[dependencies]`-like sections of a manifest (everything but `[dev-dependencies]` and its
/// target-specific forms), and the `[dev-dependencies]` ones, as text.
fn manifest_sections(manifest: &str) -> (String, String) {
    let (mut normal, mut dev) = (String::new(), String::new());
    let mut in_dev = false;
    for line in manifest.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_dev = trimmed
                .trim_matches(|c| c == '[' || c == ']')
                .ends_with("dev-dependencies");
        }
        let into = if in_dev { &mut dev } else { &mut normal };
        into.push_str(line);
        into.push('\n');
    }
    (normal, dev)
}

/// Every `.rs` file under `dir`, recursively (`target` directories skipped).
fn rust_files_under(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&next) else {
            continue;
        };
        for entry in entries {
            let path = entry.expect("a directory entry").path();
            if path.is_dir() {
                if path
                    .file_name()
                    .is_some_and(|n| n != "target" && n != "node_modules")
                {
                    pending.push(path);
                }
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }
    files
}

/// `reqwest` lives in `jt_outbound` alone (spec §4.3): no other workspace package, the binary
/// included, depends on it or names it in its manifest's dependency sections or in any of its
/// Rust sources (library, tests, everything). Two exceptions, both outside what ships: the
/// architecture tests themselves, which name what they forbid; and `jt_mcp`'s
/// `[dev-dependencies]`, whose MCP test client is rmcp's HTTP client transport (its feature is
/// named after reqwest; dev-dependencies never enter the binary, and `cargo deny` bans reqwest
/// outside `jt_outbound` in the normal graph).
///
/// And one program that is not the server: the device bridge (`jeeta-device-bridge`, spec
/// `2026-10-28-device-bridge-design.md` §2), which runs on the computer a phone is plugged into
/// and calls Jeeta's bridge routes and the signed download addresses Jeeta hands it. The server's
/// egress rules (provider hosts, connector scopes) are not its rules; it has its own HTTP client,
/// as `deny.toml` allows. And the voice bridge (`jeeta-voice-bridge`, design addendum
/// 2026-10-29), whose HTTP peers are Jeeta's and Asterisk's loopback addresses.
#[test]
fn no_crate_but_outbound_names_reqwest() {
    /// The packages with an HTTP client of their own.
    const OWN_CLIENT: &[&str] = &["jt_outbound", "jeeta-device-bridge", "jeeta-voice-bridge"];
    let metadata = metadata();
    let packages = metadata["packages"]
        .as_array()
        .expect("`cargo metadata` has no `packages` array");
    let mut checked = 0;
    for package in packages {
        let name = package["name"].as_str().expect("a package name");
        if OWN_CLIENT.contains(&name) || name == "jt_archtest" {
            continue;
        }
        assert!(
            !direct_deps(name).contains("reqwest"),
            "{name} depends on reqwest: only jt_outbound may"
        );
        let manifest_path =
            std::path::PathBuf::from(package["manifest_path"].as_str().expect("a manifest path"));
        let manifest = std::fs::read_to_string(&manifest_path).expect("a readable manifest");
        let (normal, dev) = manifest_sections(&manifest);
        assert!(
            !mentions_word(&normal, "reqwest"),
            "{} names reqwest outside [dev-dependencies]",
            manifest_path.display()
        );
        if mentions_word(&dev, "reqwest") {
            let only_the_mcp_test_client = name == "jt_mcp"
                && !mentions_word(
                    &dev.replace("transport-streamable-http-client-reqwest", ""),
                    "reqwest",
                );
            assert!(
                only_the_mcp_test_client,
                "{} names reqwest in [dev-dependencies]: only jt_mcp's MCP test client may",
                manifest_path.display()
            );
        }
        let dir = manifest_path.parent().expect("a package directory");
        let sources = rust_files_under(dir);
        assert!(!sources.is_empty(), "{name} has no Rust sources");
        for file in sources {
            let text = std::fs::read_to_string(&file).expect("a readable file");
            assert!(
                !mentions_word(&text, "reqwest"),
                "{} names reqwest: only jt_outbound may",
                file.display()
            );
        }
        checked += 1;
    }
    // Every crate but the four: not vacuous.
    assert_eq!(checked, workspace_packages().len() - 4);
    assert!(checked >= 15, "only {checked} packages checked");
    // And the three do use it: the rule is about where, not whether.
    for name in OWN_CLIENT {
        assert!(direct_deps(name).contains("reqwest"), "{name}");
    }
}

// A provider adapter: the application core (its ports) and the domain crates it speaks, the
// egress client (its only way out), serialisation, time, ids and URLs, logging, async traits and
// error derives, the HMAC crates (Meta's `appsecret_proof`) and `tokio` (for timers: the pause
// between polls). No HTTP client of its own, no database, no web framework: every call goes
// through `jt_outbound::Egress` under the connector's scope. NetGSM uses `uuid` for the
// correlation id of the calls it places and `sha2` for the fallback ids of callback items.
// (A test-only mock server may use a web framework as a dev-dependency.)
const CONNECTOR_ADAPTER_ALLOW: &[&str] = &[
    "jt_app",
    "jt_connector",
    "jt_capability",
    "jt_tenancy",
    "jt_ledger",
    "jt_outbound",
    "serde",
    "serde_json",
    "time",
    "uuid",
    "url",
    "tracing",
    "async-trait",
    "thiserror",
    "hmac",
    "sha2",
    "base64",
    "tokio",
];

const MAIL_ADAPTER_EXTRA_ALLOW: &[&str] = &[
    "lettre",
    "async-imap",
    "tokio-rustls",
    "mailparse",
    "html5gum",
    "webpki-roots",
    "futures-util",
    "log",
    "nom",
];

/// The provider adapter crates.
const CONNECTOR_ADAPTERS: &[&str] = &[
    "jt_meta",
    "jt_netgsm",
    "jt_x",
    "jt_tiktok",
    "jt_telegram",
    "jt_verimor",
    "jt_paytr",
    "jt_linkedin",
    "jt_google",
    "jt_mail",
    "jt_wake",
    "jt_claude",
    "jt_mcp_client",
];

#[test]
fn connector_adapters_reach_out_only_through_the_egress_client() {
    for c in CONNECTOR_ADAPTERS {
        let deps = direct_deps(c);
        for d in &deps {
            assert!(
                CONNECTOR_ADAPTER_ALLOW.contains(&d.as_str())
                    || (*c == "jt_mail" && MAIL_ADAPTER_EXTRA_ALLOW.contains(&d.as_str()))
                    // X measures visible emoji clusters before publishing.
                    || (*c == "jt_x" && d == "unicode-segmentation")
                    // Google takes a campaign's days in the ad account's own time zone.
                    || (*c == "jt_google" && matches!(d.as_str(), "chrono" | "chrono-tz"))
                    // TikTok checks an uploaded ad image against its MD5.
                    || (*c == "jt_tiktok" && d == "md-5")
                    // The platform's Claude API key wipes itself from memory.
                    || (*c == "jt_claude" && d == "zeroize"),
                "{c} depends on {d}, which is not on its allowlist"
            );
        }
        // Not vacuous: the egress client is how it reaches its provider.
        assert!(
            deps.contains("jt_outbound"),
            "{c} must call out through jt_outbound"
        );
    }
}

/// A provider adapter neither lists nor names an HTTP client crate, in its manifest or in any of
/// its sources (tests included), and its library sources open no socket of their own: no
/// `reqwest` type, and no `tokio::net` or `std::net` socket, can reach around the egress client.
#[test]
fn connector_adapters_never_name_an_http_client() {
    for c in CONNECTOR_ADAPTERS {
        let dir = workspace_dir().join("crates/adapters").join(c);
        let mut files = vec![dir.join("Cargo.toml")];
        let mut pending = vec![dir.join("src"), dir.join("tests")];
        while let Some(next) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(&next) else {
                continue;
            };
            for entry in entries {
                let path = entry.expect("a directory entry").path();
                if path.is_dir() {
                    pending.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    files.push(path);
                }
            }
        }
        assert!(files.len() > 1, "{c} has no sources to check");
        let src = dir.join("src");
        for file in files {
            let text = std::fs::read_to_string(&file).expect("a readable file");
            for client in ["reqwest", "hyper", "ureq", "isahc", "surf"] {
                assert!(
                    !mentions_word(&text, client),
                    "{} names {client}: an adapter reaches out only through jt_outbound",
                    file.display()
                );
            }
            // Nor a socket of its own (its tests may run a mock server on one).
            if file.starts_with(&src) {
                for socket in [
                    "tokio::net",
                    "std::net",
                    "TcpStream",
                    "UdpSocket",
                    "TcpListener",
                ] {
                    assert!(
                        !mentions_word(&text, socket)
                            || (*c == "jt_mail" && matches!(socket, "TcpStream" | "std::net")),
                        "{} names {socket}: an adapter reaches out only through jt_outbound",
                        file.display()
                    );
                }
            }
        }
    }
}

// The webhook gate: an inbound HTTP adapter like the panel's, so axum (and `http-body-util`, to
// tell a body over its limit) is allowed here; the application core and the domain crates it
// speaks; the provider adapters for their pure body parsers (Meta's, NetGSM's, TikTok's); `url` for the query of Meta's
// verification; `serde_json` to identify signed entries discarded by the parser; logging.
// No HTTP client, no database crate: it stores through `jt_app`'s use
// cases only.
const WEBHOOK_ALLOW: &[&str] = &[
    "serde_json",
    "jt_app",
    "jt_connector",
    "jt_tenancy",
    "jt_meta",
    "jt_netgsm",
    "jt_tiktok",
    "jt_telegram",
    "jt_verimor",
    "axum",
    "http-body-util",
    "url",
    "uuid",
    "tracing",
];

#[test]
fn the_webhook_gate_depends_on_its_allowlist_and_names_no_http_client() {
    let deps = direct_deps("jt_webhook");
    for d in &deps {
        assert!(
            WEBHOOK_ALLOW.contains(&d.as_str()),
            "jt_webhook depends on {d}, which is not on its allowlist"
        );
    }
    // Not vacuous: it is an axum adapter over the use cases.
    assert!(deps.contains("axum") && deps.contains("jt_app"));
    let dir = workspace_dir().join("crates/adapters/jt_webhook");
    let mut files = vec![dir.join("Cargo.toml")];
    let mut pending = vec![dir.join("src")];
    while let Some(next) = pending.pop() {
        for entry in std::fs::read_dir(&next).expect("a readable directory") {
            let path = entry.expect("a directory entry").path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }
    assert!(files.len() > 1, "jt_webhook has no sources to check");
    for file in files {
        let text = std::fs::read_to_string(&file).expect("a readable file");
        for name in ["reqwest", "hyper", "ureq", "isahc", "surf", "sqlx"] {
            assert!(
                !mentions_word(&text, name),
                "{} names {name}: the webhook gate neither calls out nor queries the database",
                file.display()
            );
        }
    }
}

/// The cipher and key-derivation crates live behind the `SecretBox` port: `jt_seal` is the one
/// crate that lists them, and it does list them (the rule is not vacuous).
#[test]
fn only_seal_uses_aes_gcm_and_hkdf() {
    for krate in ["aes-gcm", "hkdf"] {
        let users: BTreeSet<String> = workspace_packages()
            .into_iter()
            .filter(|p| direct_deps(p).contains(krate))
            .collect();
        assert_eq!(
            users,
            BTreeSet::from(["jt_seal".to_owned()]),
            "the crates depending on {krate}"
        );
    }
}

/// `jt_outbound`'s `test-loopback` feature lets plain http reach loopback literals and adds test
/// hosts to the fixed tier: for the tests of other crates only. So `bin/jeeta` never enables it, in
/// any section of its manifest, and elsewhere only a `[dev-dependencies]` entry may (a normal or
/// build dependency, and a crate feature forwarding to it, would reach a production build). Read
/// from `cargo metadata`, which resolves workspace-inherited dependencies.
#[test]
fn test_loopback_feature_is_dev_only() {
    const FEATURE: &str = "test-loopback";
    let metadata = metadata();
    let packages = metadata["packages"]
        .as_array()
        .expect("`cargo metadata` has no `packages` array");
    let outbound = packages
        .iter()
        .find(|p| p["name"] == "jt_outbound")
        .expect("jt_outbound is a workspace package");
    // The feature exists, so the rule is not vacuous, and no default turns it on.
    assert!(
        outbound["features"].get(FEATURE).is_some(),
        "jt_outbound no longer declares `{FEATURE}`; update this rule"
    );
    let defaults = outbound["features"]["default"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        !defaults.iter().any(|f| f == FEATURE),
        "jt_outbound must not enable `{FEATURE}` by default"
    );

    for package in packages {
        let name = package["name"].as_str().expect("package has no `name`");
        let deps = package["dependencies"]
            .as_array()
            .expect("package has no `dependencies` array");
        // The keys under which this package names jt_outbound (its name, or a rename).
        let mut keys = BTreeSet::new();
        for dep in deps.iter().filter(|d| d["name"] == "jt_outbound") {
            keys.insert(dep["rename"].as_str().unwrap_or("jt_outbound").to_owned());
            let enables = dep["features"]
                .as_array()
                .is_some_and(|features| features.iter().any(|f| f == FEATURE));
            if !enables {
                continue;
            }
            assert_ne!(
                name, "jeeta",
                "bin/jeeta must never enable jt_outbound's `{FEATURE}`"
            );
            assert_eq!(
                dep["kind"], "dev",
                "{name} enables jt_outbound's `{FEATURE}` outside [dev-dependencies]"
            );
        }
        let features = package["features"]
            .as_object()
            .expect("package has no `features` object");
        for (feature, enables) in features {
            for entry in enables.as_array().into_iter().flatten() {
                let entry = entry.as_str().unwrap_or_default();
                let forwards = keys.iter().any(|key| {
                    entry == format!("{key}/{FEATURE}") || entry == format!("{key}?/{FEATURE}")
                });
                assert!(
                    !forwards,
                    "feature `{feature}` of {name} turns on jt_outbound's `{FEATURE}`"
                );
            }
        }
    }

    // And the binary's manifest does not name the feature at all.
    let manifest = std::fs::read_to_string(workspace_dir().join("bin/jeeta/Cargo.toml"))
        .expect("bin/jeeta/Cargo.toml is readable");
    assert!(
        !manifest.contains(FEATURE),
        "bin/jeeta/Cargo.toml mentions `{FEATURE}`"
    );
}

/// Mail protocol libraries are named only by the mail adapter; other adapters may not grow a
/// second path around the outbound registry. The transport crates already used transitively
/// by HTTP are still not direct dependencies of any other workspace package.
#[test]
fn only_mail_names_mail_protocol_libraries() {
    for library in ["lettre", "async-imap", "tokio-rustls", "mailparse"] {
        let users: BTreeSet<_> = workspace_packages()
            .into_iter()
            .filter(|p| direct_deps(p).contains(library))
            .collect();
        assert_eq!(
            users,
            BTreeSet::from(["jt_mail".to_owned()]),
            "direct users of {library}"
        );
        for package in metadata()["packages"].as_array().unwrap() {
            let name = package["name"].as_str().unwrap();
            if ["jt_mail", "jt_archtest"].contains(&name) {
                continue;
            }
            let manifest = std::path::PathBuf::from(package["manifest_path"].as_str().unwrap());
            let mut files = rust_files_under(manifest.parent().unwrap());
            files.push(manifest);
            for file in files {
                let source = std::fs::read_to_string(&file).unwrap();
                assert!(
                    !mentions_word(&source, library)
                        && !mentions_word(&source, &library.replace('-', "_")),
                    "{} names {library}",
                    file.display()
                );
            }
        }
    }
}

#[test]
fn mail_opens_sockets_only_through_authorized_egress() {
    let dir = workspace_dir().join("crates/adapters/jt_mail/src");
    let files = rust_files_under(&dir);
    assert!(files.len() >= 6);
    let mut guarded = false;
    for file in files {
        let source = std::fs::read_to_string(&file).unwrap();
        let compact: String = source.chars().filter(|c| !c.is_whitespace()).collect();
        for forbidden in [
            "lookup_host",
            "ToSocketAddrs",
            "TcpStream::connect",
            "TcpSocket",
            "UdpSocket",
            "Socket::",
            "connect_tokio1",
            "SmtpTransport",
            "dangerous_accept_invalid",
            "with_custom_certificate_verifier",
        ] {
            assert!(
                !compact.contains(forbidden),
                "{} bypasses egress/TLS: {forbidden}",
                file.display()
            );
        }
        guarded |= compact.contains(".connect_public(");
    }
    assert!(guarded, "mail must use the authorized opener");
}

/// The crates no server code may pull, at any depth (design 2026-11-29 "İçerik üretim
/// stüdyosu" P1, G6): Jeeta keeps the record of a production and reads what a file's head says
/// (`jt_studio::media_head`, pure), but never renders, transcodes or analyses video and never
/// calls a generation model; the agent does all of it on its side. Video and codec bindings,
/// computer vision, and the model SDKs `deny.toml` also bans.
const NEVER_ON_THE_SERVER: &[&str] = &[
    "ffmpeg-next",
    "ffmpeg-sys-next",
    "ffmpeg-sys",
    "ffmpeg-the-third",
    "ffmpeg-sidecar",
    "rsmpeg",
    "video-rs",
    "gstreamer",
    "gstreamer-video",
    "opencv",
    "openh264",
    "x264",
    "rav1e",
    "dav1d",
    "async-openai",
    "openai",
    "anthropic",
    "anthropic-sdk",
    "whisper-rs",
    "candle-core",
    "ort",
    "llama-cpp-2",
    "mistralrs",
    "elevenlabs",
    "replicate-rs",
];

#[test]
fn no_crate_renders_video_or_calls_a_model() {
    let lock = std::fs::read_to_string(workspace_dir().join("Cargo.lock"))
        .expect("cannot read Cargo.lock");
    let packages: BTreeSet<&str> = lock
        .lines()
        .filter_map(|l| l.strip_prefix("name = \""))
        .filter_map(|l| l.strip_suffix('"'))
        .collect();
    // Non-vacuous: the lock file lists the workspace's own crates and their dependencies.
    assert!(packages.contains("jt_studio") && packages.contains("serde"));
    for krate in NEVER_ON_THE_SERVER {
        assert!(
            !packages.contains(krate),
            "{krate} is in Cargo.lock: the server renders and generates nothing (G6)"
        );
    }
    let deny =
        std::fs::read_to_string(workspace_dir().join("deny.toml")).expect("cannot read deny.toml");
    for krate in NEVER_ON_THE_SERVER {
        assert!(
            deny.contains(&format!("{{ crate = \"{krate}\" }}")),
            "deny.toml does not ban {krate}"
        );
    }
}
