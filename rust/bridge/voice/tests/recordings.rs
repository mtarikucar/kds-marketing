//! A recorded call's file goes from Asterisk to the core once the call is over: read, posted with
//! the bridge's key as a WAV body, and deleted at Asterisk when the core has it or takes none;
//! a try that fails for now is made again, and a file the core refuses stays where it is.
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, get, post};
use jeeta_voice_bridge::ari::Ari;
use jeeta_voice_bridge::jeeta::JeetaClient;
use jeeta_voice_bridge::run_loop::hand_over;
use serde_json::json;
use tokio::sync::mpsc;

type Seen = Arc<Mutex<Vec<String>>>;

const WAITS: &[Duration] = &[
    Duration::from_millis(5),
    Duration::from_millis(5),
    Duration::from_millis(5),
];

#[derive(Clone)]
struct Fake {
    seen: Seen,
    /// The statuses the core answers its next uploads with; 200 once they ran out.
    core: Arc<Mutex<Vec<u16>>>,
    /// How many reads of the file Asterisk answers 404 before it has it.
    not_yet: Arc<Mutex<usize>>,
}

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

/// A fake Asterisk and a fake core, and the hand-over between them fed `calls`, run to its end.
async fn handed_over(core: &[u16], not_yet: usize, calls: &[&str]) -> Vec<String> {
    let fake = Fake {
        seen: Seen::default(),
        core: Arc::new(Mutex::new(core.to_vec())),
        not_yet: Arc::new(Mutex::new(not_yet)),
    };
    let asterisk = Router::new()
        .route(
            "/ari/recordings/stored/{name}/file",
            get(
                |State(f): State<Fake>, Path(name): Path<String>| async move {
                    let mut left = f.not_yet.lock().unwrap();
                    if *left > 0 {
                        *left -= 1;
                        return Err(StatusCode::NOT_FOUND);
                    }
                    f.seen.lock().unwrap().push(format!("read {name}"));
                    Ok(Bytes::from_static(b"RIFF....WAVEfmt "))
                },
            ),
        )
        .route(
            "/ari/recordings/stored/{name}",
            delete(
                |State(f): State<Fake>, Path(name): Path<String>| async move {
                    f.seen.lock().unwrap().push(format!("delete {name}"));
                    StatusCode::NO_CONTENT
                },
            ),
        )
        .with_state(fake.clone());
    let jeeta = Router::new()
        .route(
            "/api/voice/bridge/recordings",
            post(
                |State(f): State<Fake>,
                 Query(q): Query<Vec<(String, String)>>,
                 h: HeaderMap,
                 body: Bytes| async move {
                    let header = |name: &str| {
                        h.get(name)
                            .map_or("-".to_owned(), |v| v.to_str().unwrap().to_owned())
                    };
                    let status = {
                        let mut next = f.core.lock().unwrap();
                        if next.is_empty() { 200 } else { next.remove(0) }
                    };
                    f.seen.lock().unwrap().push(format!(
                        "post {q:?} {} {} {} {} -> {status}",
                        header("authorization"),
                        header("x-requested-with"),
                        header("content-type"),
                        body.len(),
                    ));
                    (
                        StatusCode::from_u16(status).unwrap(),
                        axum::Json(json!({ "call_id": "x", "size_bytes": body.len() })),
                    )
                },
            ),
        )
        .with_state(fake.clone());
    let ari = Arc::new(Ari::new(&serve(asterisk).await, "u", "p").unwrap());
    let client = Arc::new(JeetaClient::new(&serve(jeeta).await, "the-key").unwrap());
    let (tx, rx) = mpsc::unbounded_channel();
    for call in calls {
        tx.send((*call).to_owned()).unwrap();
    }
    drop(tx);
    tokio::time::timeout(Duration::from_secs(5), hand_over(ari, client, rx, WAITS))
        .await
        .expect("the hand-over ends once its calls are done");
    let seen = fake.seen.lock().unwrap().clone();
    seen
}

#[tokio::test]
async fn a_recording_is_read_posted_as_the_bridge_and_deleted_at_asterisk() {
    let seen = handed_over(&[], 0, &["c-1"]).await;
    assert_eq!(
        seen,
        [
            "read jeeta-c-1",
            "post [(\"call\", \"c-1\")] Bearer the-key jeeta-panel audio/wav 16 -> 200",
            "delete jeeta-c-1",
        ]
    );
}

#[tokio::test]
async fn a_file_not_written_yet_and_a_core_that_is_down_are_tried_again() {
    let seen = handed_over(&[503], 1, &["c-1"]).await;
    assert_eq!(seen.len(), 5, "{seen:?}");
    assert!(seen[1].ends_with("-> 503"), "{seen:?}");
    assert!(seen[3].ends_with("-> 200"), "{seen:?}");
    assert_eq!(seen[4], "delete jeeta-c-1");
}

#[tokio::test]
async fn a_call_the_core_takes_no_recording_of_loses_its_file_and_the_next_goes_on() {
    let seen = handed_over(&[409], 0, &["c-1", "c-2"]).await;
    assert_eq!(seen[2], "delete jeeta-c-1", "{seen:?}");
    assert_eq!(seen[5], "delete jeeta-c-2", "{seen:?}");
}

#[tokio::test]
async fn a_file_the_core_refuses_or_never_takes_stays_with_asterisk() {
    let refused = handed_over(&[422], 0, &["c-1"]).await;
    assert_eq!(refused.len(), 2, "{refused:?}");
    let down = handed_over(&[503, 503, 503], 0, &["c-1"]).await;
    assert!(
        down.iter().all(|line| !line.starts_with("delete")),
        "{down:?}"
    );
    assert_eq!(down.len(), 6, "{down:?}");
}
