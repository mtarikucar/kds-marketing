//! Pairing with a code (the server's `usecases::devices::pairing`): a bridge started with no key
//! makes its own, keeps it in its configuration file, and sends Jeeta only the key's SHA-256 and
//! display prefix. Jeeta answers with a short code, which the bridge logs and writes to
//! [`CODE_FILE`] beside the configuration; a person types it in the panel (Kabiliyetler → Cihazlar)
//! or their agent passes it. The bridge asks every few seconds where its key stands and starts
//! once it is paired. A code expires after 30 minutes: the bridge then shows a new one. A key that
//! was revoked is replaced by a new one, and pairing starts again.
//!
//! The key never leaves this computer: it is written to the configuration file only (mode 0600 on
//! Unix), and neither the log nor the code file ever carries it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::Url;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use tracing::{info, warn};

use crate::client::{REQUESTED_WITH_HEADER, REQUESTED_WITH_VALUE};
use crate::config::{Config, KEY_ENV};

/// What every Jeeta API key starts with.
pub const KEY_PREFIX: &str = "jt_live_";
/// Random bytes in a key the bridge makes, after [`KEY_PREFIX`] (as Jeeta's own keys).
pub const KEY_BYTES: usize = 32;
/// Characters of the key Jeeta keeps and shows as its prefix.
pub const DISPLAY_PREFIX_CHARS: usize = 12;
/// The file the waiting code is written to, beside the configuration file; removed once paired.
pub const CODE_FILE: &str = "jeeta-pairing-code.txt";
/// The server a configuration names when it names none.
pub const DEFAULT_BASE_URL: &str = "https://jeetagrowth.com";
/// The longest wait between two questions, whatever the server asks.
const MAX_POLL: Duration = Duration::from_secs(30);
/// The wait after a failed request (no answer, a server error).
const RETRY: Duration = Duration::from_secs(10);

/// How pairing ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paired {
    /// The key is a workspace's active key.
    Yes,
    /// The key was revoked: make a new one ([`replace_key`]) and pair again.
    Revoked,
}

/// Where the server says the key stands.
#[derive(Debug, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Standing {
    Paired,
    Revoked,
    Pending {
        code: Option<String>,
        poll_s: Option<u64>,
    },
    Unknown,
}

/// A new key: [`KEY_PREFIX`] and [`KEY_BYTES`] random bytes, base64url without padding.
pub fn new_key() -> String {
    let mut bytes = [0u8; KEY_BYTES];
    rand::fill(&mut bytes[..]);
    format!("{KEY_PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes))
}

/// The hex SHA-256 of `key`, as Jeeta stores it.
pub fn key_hash(key: &str) -> String {
    hex::encode(Sha256::digest(key.as_bytes()))
}

/// The file `path` without its `key` line, as written lines.
fn lines_without_key(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|line| {
            let line = line.trim_start();
            !(line.starts_with("key=") || line.starts_with("key ") || line.starts_with("key\t"))
        })
        .collect()
}

/// Writes `text` to `path`, readable by this user only on Unix.
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    std::fs::write(path, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// Makes sure the configuration at `path` has a key: creates the file naming
/// [`DEFAULT_BASE_URL`] when there is none, and adds a new key ([`new_key`]) when neither the
/// file nor [`KEY_ENV`] gives one. Answers whether it made a key.
pub fn ensure_key(path: &Path) -> std::io::Result<bool> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            format!("base_url = \"{DEFAULT_BASE_URL}\"\n")
        }
        Err(e) => return Err(e),
    };
    if std::env::var(KEY_ENV).is_ok_and(|k| !k.trim().is_empty()) {
        return Ok(false);
    }
    let has_key = toml::from_str::<toml::Table>(&text)
        .ok()
        .and_then(|t| t.get("key").and_then(|k| k.as_str().map(str::to_owned)))
        .is_some_and(|k| !k.trim().is_empty());
    if has_key {
        return Ok(false);
    }
    let mut out = lines_without_key(&text).join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(&format!("key = \"{}\"\n", new_key()));
    write_private(path, &out)?;
    Ok(true)
}

/// Replaces the key in the configuration at `path` by a new one, for a key that was revoked.
pub fn replace_key(path: &Path) -> std::io::Result<()> {
    let text = std::fs::read_to_string(path)?;
    let mut out = lines_without_key(&text).join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(&format!("key = \"{}\"\n", new_key()));
    write_private(path, &out)
}

/// The code file beside the configuration file `config_path`.
pub fn code_file(config_path: &Path) -> PathBuf {
    config_path
        .parent()
        .map(|dir| dir.join(CODE_FILE))
        .unwrap_or_else(|| PathBuf::from(CODE_FILE))
}

async fn ask(
    http: &reqwest::Client,
    url: Url,
    body: serde_json::Value,
) -> Result<Standing, String> {
    let response = http
        .post(url)
        .header(REQUESTED_WITH_HEADER, REQUESTED_WITH_VALUE)
        .json(&body)
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    let status = response.status();
    // A server that predates pairing has no such route: a key it knows simply works there.
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(Standing::Paired);
    }
    if !status.is_success() {
        return Err(format!("the server answered {status}"));
    }
    response
        .json::<Standing>()
        .await
        .map_err(|e| e.without_url().to_string())
}

/// Waits until the key of `config` is paired, starting a pairing (and showing its code) whenever
/// none waits. Answers [`Paired::Revoked`] for a key Jeeta revoked. Never gives up on a server
/// that does not answer: it asks again after [`RETRY`].
pub async fn wait_until_paired(config: &Config, code_path: &Path) -> Paired {
    let http = reqwest::Client::builder()
        .user_agent(concat!("jeeta-device-bridge/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("a plain HTTP client builds");
    let key = config.key().expose().to_owned();
    let hash = key_hash(&key);
    let prefix: String = key.chars().take(DISPLAY_PREFIX_CHARS).collect();
    let status_url = config
        .base_url()
        .join("api/devices/pair/status")
        .expect("a relative route joins the base");
    let start_url = config
        .base_url()
        .join("api/devices/pair/start")
        .expect("a relative route joins the base");
    let mut shown = false;
    loop {
        let wait = match ask(&http, status_url.clone(), json!({ "key_hash": hash })).await {
            Ok(Standing::Paired) => {
                let _ = std::fs::remove_file(code_path);
                if shown {
                    info!("paired with Jeeta: the bridge starts");
                }
                return Paired::Yes;
            }
            Ok(Standing::Revoked) => {
                warn!("this bridge's key was revoked in Jeeta: a new key is made and paired");
                let _ = std::fs::remove_file(code_path);
                return Paired::Revoked;
            }
            Ok(Standing::Pending { poll_s, .. }) if shown => {
                Duration::from_secs(poll_s.unwrap_or(3)).min(MAX_POLL)
            }
            // No pairing waits (never started, expired, or this run never showed its code).
            Ok(Standing::Pending { .. } | Standing::Unknown) => {
                let body = json!({
                    "bridge_id": config.bridge_id(),
                    "key_hash": hash,
                    "key_prefix": prefix,
                });
                match ask(&http, start_url.clone(), body).await {
                    Ok(Standing::Pending {
                        code: Some(code),
                        poll_s,
                    }) => {
                        info!(
                            code = %code,
                            "PAIRING CODE {code}: enter it in Jeeta (Kabiliyetler → Cihazlar → \
                             Köprü eşleştir); it is valid for 30 minutes"
                        );
                        if let Err(e) = std::fs::write(code_path, format!("{code}\n")) {
                            warn!(error = %e, "the pairing code could not be written to its file");
                        }
                        shown = true;
                        Duration::from_secs(poll_s.unwrap_or(3)).min(MAX_POLL)
                    }
                    Ok(Standing::Paired) => continue,
                    Ok(Standing::Revoked) => {
                        let _ = std::fs::remove_file(code_path);
                        return Paired::Revoked;
                    }
                    Ok(_) => RETRY,
                    Err(error) => {
                        warn!(%error, "starting a pairing with Jeeta failed; trying again");
                        RETRY
                    }
                }
            }
            Err(error) => {
                warn!(%error, "asking Jeeta about pairing failed; trying again");
                RETRY
            }
        };
        tokio::time::sleep(wait).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_key_looks_like_jeetas_own() {
        let key = new_key();
        assert!(key.starts_with(KEY_PREFIX));
        assert_eq!(key.len(), KEY_PREFIX.len() + 43);
        assert_ne!(key, new_key());
        assert_eq!(key_hash("abc").len(), 64);
        assert_eq!(
            key_hash("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn a_key_is_added_once_and_replaced_on_revocation() {
        let dir = std::env::temp_dir().join(format!("jeeta-pair-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bridge.toml");
        let _ = std::fs::remove_file(&path);
        // No file: one naming the default server, with a key.
        assert!(ensure_key(&path).unwrap());
        let first = std::fs::read_to_string(&path).unwrap();
        assert!(first.contains(DEFAULT_BASE_URL));
        let table: toml::Table = toml::from_str(&first).unwrap();
        let key = table["key"].as_str().unwrap().to_owned();
        assert!(key.starts_with(KEY_PREFIX));
        // A file with a key is left as it is.
        assert!(!ensure_key(&path).unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), first);
        // Revoked: a new key replaces the old one, the rest is kept.
        replace_key(&path).unwrap();
        let table: toml::Table = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_ne!(table["key"].as_str().unwrap(), key);
        assert_eq!(table["base_url"].as_str().unwrap(), DEFAULT_BASE_URL);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
