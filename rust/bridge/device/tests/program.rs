//! The program itself (`CARGO_BIN_EXE_jeeta-device-bridge`): how it exits, and that it registers.
//!
//! On Unix a running bridge is stopped with `SIGTERM` and must exit cleanly. On Windows its stop
//! events (Ctrl+Break and the like) can only be sent through `GenerateConsoleCtrlEvent`, an
//! `unsafe` call the workspace forbids (`unsafe_code = "forbid"`), so there the running bridge is
//! only shown to register, then killed.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde_json::json;
use uuid::Uuid;

const KEY: &str = "jdb_PROGRAM-K3Y-never-printed";
const PROGRAM: &str = env!("CARGO_BIN_EXE_jeeta-device-bridge");

/// A configuration file in the temp directory, removed when dropped.
struct ConfigFile(PathBuf);

impl ConfigFile {
    fn new(text: &str) -> ConfigFile {
        let path = std::env::temp_dir().join(format!("jdb-program-{}.toml", Uuid::now_v7()));
        std::fs::write(&path, text).unwrap();
        ConfigFile(path)
    }
}

impl Drop for ConfigFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn program(config: &ConfigFile) -> Command {
    let mut command = Command::new(PROGRAM);
    command
        .arg(&config.0)
        .env_remove("JEETA_DEVICE_BRIDGE_KEY")
        .env("JEETA_DEVICE_BRIDGE_LOG", "debug");
    command
}

#[test]
fn a_configuration_that_cannot_be_used_exits_2_without_the_key() {
    // Plain http to another computer would send the key in the clear: refused.
    let config = ConfigFile::new(&format!(
        "base_url = \"http://jeeta.example\"\nkey = \"{KEY}\"\n"
    ));
    let out = program(&config).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let printed = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(printed.contains("base_url"), "{printed}");
    assert!(!printed.contains(KEY), "{printed}");
}

/// The registers a minimal Jeeta was sent, each with whether it carried the key and the
/// request header.
type Registers = Arc<Mutex<Vec<bool>>>;

async fn register(State(seen): State<Registers>, headers: HeaderMap) -> Response {
    let carried = |name: &str, value: &str| {
        headers
            .get(name)
            .is_some_and(|v| v.as_bytes() == value.as_bytes())
    };
    let proper = carried("authorization", &format!("Bearer {KEY}"))
        && carried("x-requested-with", "jeeta-panel");
    seen.lock().unwrap().push(proper);
    if !proper {
        return StatusCode::FORBIDDEN.into_response();
    }
    axum::Json(json!({
        "phones": [], "refused": [], "heartbeat_s": 15, "max_wait_s": 25, "protocol": 1,
    }))
    .into_response()
}

#[tokio::test]
async fn the_program_registers_and_stops_cleanly() {
    let seen = Registers::default();
    let app = Router::new()
        .route("/api/devices/bridge/register", post(register))
        .route(
            "/api/devices/pair/status",
            post(|| async { axum::Json(json!({ "status": "paired" })) }),
        )
        .with_state(seen.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    // An `adb` that is not there: the program lists no phone and runs no real `adb` (a computer
    // with the Android SDK would otherwise read the phones attached to it).
    let adb = std::env::temp_dir()
        .join(format!("jdb-no-adb-{}", Uuid::now_v7()))
        .join("adb");
    let config = ConfigFile::new(&format!(
        "base_url = \"http://{addr}\"\nkey = \"{KEY}\"\nbridge_id = \"program-test\"\nadb = '{}'\n",
        adb.display()
    ));
    let mut child = program(&config)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(20);
    while seen.lock().unwrap().is_empty() {
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("the program never registered");
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        seen.lock().unwrap()[0],
        "with the key and the request header"
    );

    #[cfg(unix)]
    {
        let sent = Command::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .status()
            .unwrap();
        assert!(sent.success());
        let deadline = Instant::now() + Duration::from_secs(20);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            assert!(
                Instant::now() < deadline,
                "the program did not stop on SIGTERM"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        assert!(status.success(), "{status:?}");
    }
    #[cfg(not(unix))]
    {
        child.kill().unwrap();
        let _ = child.wait();
    }
}

/// What a minimal Jeeta saw of a bridge pairing: the starts (bridge, key hash, prefix) and
/// whether it has been approved.
#[derive(Default)]
struct Pairing {
    starts: Vec<(String, String, String)>,
    approved: bool,
    statuses: usize,
}

#[tokio::test]
async fn a_bridge_without_a_key_makes_one_and_pairs_with_a_code() {
    let pairing: Arc<Mutex<Pairing>> = Arc::default();
    let p_status = pairing.clone();
    let p_start = pairing.clone();
    let app = Router::new()
        .route(
            "/api/devices/pair/status",
            post(move || {
                let p = p_status.clone();
                async move {
                    let mut p = p.lock().unwrap();
                    p.statuses += 1;
                    // Approved once the code was shown and asked about twice.
                    if !p.starts.is_empty() && p.statuses >= 3 {
                        p.approved = true;
                    }
                    let status = if p.approved {
                        "paired"
                    } else if p.starts.is_empty() {
                        "unknown"
                    } else {
                        "pending"
                    };
                    axum::Json(json!({ "status": status, "poll_s": 1, "expires_at": "2026-12-15T22:00:00Z" }))
                }
            }),
        )
        .route(
            "/api/devices/pair/start",
            post(move |body: axum::Json<serde_json::Value>| {
                let p = p_start.clone();
                async move {
                    let field = |k: &str| body[k].as_str().unwrap_or_default().to_owned();
                    p.lock()
                        .unwrap()
                        .starts
                        .push((field("bridge_id"), field("key_hash"), field("key_prefix")));
                    axum::Json(json!({
                        "status": "pending", "code": "K7QP-3MX2", "poll_s": 1,
                        "expires_at": "2026-12-15T22:00:00Z",
                    }))
                }
            }),
        )
        .route(
            "/api/devices/bridge/register",
            post(|| async {
                axum::Json(json!({
                    "phones": [], "refused": [], "heartbeat_s": 15, "max_wait_s": 25, "protocol": 1,
                }))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let adb = std::env::temp_dir()
        .join(format!("jdb-no-adb-{}", Uuid::now_v7()))
        .join("adb");
    let config = ConfigFile::new(&format!(
        "base_url = \"http://{addr}\"\nbridge_id = \"pair-test\"\nadb = '{}'\n",
        adb.display()
    ));
    let mut child = program(&config)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let code_file = config.0.parent().unwrap().join("jeeta-pairing-code.txt");

    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if pairing.lock().unwrap().approved {
            break;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("the program never paired");
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let _ = child.kill();
    let _ = child.wait();

    // The key the bridge made is in its file, and only its hash and prefix went to Jeeta.
    let text = std::fs::read_to_string(&config.0).unwrap();
    let table: toml::Table = toml::from_str(&text).unwrap();
    let key = table["key"].as_str().unwrap();
    assert!(key.starts_with("jt_live_"));
    let starts = &pairing.lock().unwrap().starts;
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0].0, "pair-test");
    assert_eq!(starts[0].1, jeeta_device_bridge::pairing::key_hash(key));
    assert_eq!(starts[0].2, key.chars().take(12).collect::<String>());
    assert_ne!(starts[0].1, key);
    let _ = std::fs::remove_file(code_file);
}
