//! What came from another business runs away from this server, over the same protocol as
//! `cloud/modules/src/index.js`, whose place here is a Worker in this process that runs the real
//! box (`own-box`). The Worker itself is tested in `cloud/modules/test`.

use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use jt_app::ports::own_code::{Change, Origin, PageFrom, Person, Status};
use jt_outbound::{Egress, Url};
use jt_own_box::Module;
use jt_own_box::job::{Job, Work};
use jt_own_code::away::Away;
use jt_own_code::boxes::Boxes;
use jt_own_code::closed::Closed;
use jt_own_code::room::{For, Room};
use serde_json::{Value, json};
use tokio::runtime::Runtime;

const KEY: &str = "for-this-test-alone";
const PLACE: &str = "0123456789abcdef0123456789abcdef";
const LATE: Duration = Duration::from_secs(3);
const OWN_BOX: &str = env!("CARGO_BIN_EXE_own-box");

#[derive(Default)]
struct Worker {
    /// What each run brought so far.
    runs: Mutex<HashMap<String, Vec<u8>>>,
    /// The places called, one for each call.
    calls: Mutex<Vec<String>>,
    /// Forgets the run before its next call, so many times.
    forget: Mutex<usize>,
    /// Does not answer in time.
    hangs: Mutex<bool>,
}

type Said = (StatusCode, Vec<u8>);

async fn call(
    State(w): State<Arc<Worker>>,
    Path((place, run)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Said {
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
    };
    if header("authorization") != format!("Bearer {KEY}") {
        return (StatusCode::UNAUTHORIZED, vec![]);
    }
    w.calls.lock().unwrap().push(place);
    if *w.hangs.lock().unwrap() {
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
    let answers: usize = header("x-answers").parse().unwrap();
    let input = {
        let mut runs = w.runs.lock().unwrap();
        let mut forget = w.forget.lock().unwrap();
        if header("x-start") == "1" {
            runs.insert(run.clone(), body.to_vec());
        } else if *forget > 0 {
            *forget -= 1;
            runs.remove(&run);
        } else if let Some(input) = runs.get_mut(&run) {
            input.extend_from_slice(&body);
        }
        match runs.get(&run) {
            Some(input) => input.clone(),
            None => return (StatusCode::GONE, vec![]),
        }
    };
    let mut child = Command::new(OWN_BOX)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&input).unwrap();
    let mut said = child.wait_with_output().unwrap().stdout;
    for _ in 0..answers {
        let end = said.iter().position(|b| *b == b'\n').unwrap();
        said.drain(..=end);
    }
    if said.starts_with(b"{\"ask\"") {
        let end = said.iter().position(|b| *b == b'\n').unwrap();
        said.truncate(end + 1);
    }
    (StatusCode::OK, said)
}

struct Setting {
    worker: Arc<Worker>,
    boxes: Boxes,
    _rt: Runtime,
}

/// Both boxes, over a Worker that is opened with `key`.
fn setting(key: &str) -> Setting {
    let rt = Runtime::new().unwrap();
    let worker = Arc::new(Worker::default());
    let app = axum::Router::new()
        .route("/{place}/{run}", axum::routing::post(call))
        .with_state(worker.clone());
    let port = rt.block_on(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, app).await });
        port
    });
    let egress =
        Arc::new(Egress::new(jt_outbound::FIXED_HOSTS).with_test_hosts([("modules", "127.0.0.1")]));
    let base = Url::parse(&format!("http://127.0.0.1:{port}")).unwrap();
    let away = Away::at(egress, key.into(), rt.handle().clone(), base).within(LATE);
    let here = Closed {
        program: PathBuf::from(OWN_BOX),
        args: vec![],
    };
    Setting {
        worker,
        boxes: Boxes::new(here, Some(away)),
        _rt: rt,
    }
}

impl Setting {
    /// One call of a function whose body is `code`; Jeeta answers every question with its tool.
    fn run(&self, place: Option<&str>, code: &str) -> Result<Value, String> {
        let job = Job {
            data: 0,
            modules: vec![Module {
                key: "a".into(),
                code: format!(
                    "export default {{title:'A',about:'x',functions:{{f:{{about:'f',run(ctx,i){{{code}}}}}}}}}"
                ),
                tests: String::new(),
            }],
            work: Work::Op {
                op: "call".into(),
                args: json!({"module": "a", "fn": "f", "input": {}, "person": {}, "now": "2026-12-30T00:00:00Z"}),
                keep: false,
            },
        };
        let mut answer = |_: &str, tool: &str, _: Value| Ok(json!(tool));
        match self.boxes.run(place, job, &[], &mut answer) {
            Ok((out, _)) => Ok(out["result"].clone()),
            Err(e) => Err(e.message),
        }
    }
    fn calls(&self) -> Vec<String> {
        self.worker.calls.lock().unwrap().clone()
    }
}

const ASKS: &str = "return [ctx.jeeta.read('one', {}), ctx.jeeta.read('two', {})]";

#[test]
fn what_came_from_another_business_runs_away_in_its_own_place() {
    let s = setting(KEY);
    assert_eq!(s.run(Some(PLACE), ASKS), Ok(json!(["one", "two"])));
    assert_eq!(s.calls(), [PLACE; 3], "a call, and one for each answer");
}

#[test]
fn a_businesss_own_code_stays_here() {
    let s = setting(KEY);
    assert_eq!(s.run(None, ASKS), Ok(json!(["one", "two"])));
    assert!(s.calls().is_empty());
}

#[test]
fn a_run_its_place_forgot_starts_again() {
    let s = setting(KEY);
    *s.worker.forget.lock().unwrap() = 1;
    assert_eq!(s.run(Some(PLACE), ASKS), Ok(json!(["one", "two"])));
}

#[test]
fn a_fault_of_the_code_is_told_and_not_tried_here_again() {
    let s = setting(KEY);
    let e = s.run(Some(PLACE), "throw new Error('no')").unwrap_err();
    assert!(e.contains("no"), "{e}");
    assert_eq!(s.calls().len(), 1);
}

#[test]
fn code_that_is_late_is_stopped_and_never_brought_here() {
    let s = setting(KEY);
    *s.worker.hangs.lock().unwrap() = true;
    let e = s.run(Some(PLACE), "return 1").unwrap_err();
    assert!(e.contains("did not finish in time"), "{e}");
    *s.worker.hangs.lock().unwrap() = false;
    assert_eq!(s.run(Some(PLACE), "return 1"), Ok(json!(1)));
    assert_eq!(s.calls().len(), 2, "both ran away from here");
}

#[test]
fn a_place_that_does_not_answer_is_left_alone_and_the_module_still_runs() {
    let s = setting("another key");
    assert_eq!(s.run(Some(PLACE), ASKS), Ok(json!(["one", "two"])));
    assert_eq!(s.run(Some(PLACE), "return 1"), Ok(json!(1)));
    assert!(s.calls().is_empty());
}

fn owner() -> Person {
    Person {
        id: None,
        name: "Deneme".into(),
        role: Some("owner".into()),
        permissions: vec!["workspace.read"],
        agent: false,
    }
}

#[test]
fn records_of_health_never_leave_this_server() {
    let s = setting(KEY);
    let dir = std::env::temp_dir().join(format!("jt-stays-{}", uuid::Uuid::new_v4()));
    let now = "2026-12-30T10:00:00Z";
    let room = Room::open(&dir, s.boxes.clone(), now.into(), "1".into()).unwrap();
    let me = owner();
    let ask = |_: &str, _: Value| Err("nothing to ask".into());
    let by = || For {
        person: &me,
        ask: &ask,
    };
    let put = |offer: &str, version, health_records| {
        let code = r#"export default { title: "KEY", about: "Kayıt", place: null,
          migrations: [{ id: "KEY-1", sql: "create table KEY_not(ad text)" }],
          functions: { yaz: { about: "Yaz", write: true, input: {}, run(ctx) { ctx.insert("insert into KEY_not values('a')"); return VERSION; } } } };"#;
        let code = code.replace("KEY", offer);
        let tests = r#"export function yazar(t) { t.call("KEY", "yaz"); }"#;
        let change = Change {
            key: offer.into(),
            code: Some(code.replace("VERSION", &format!("{version}"))),
            tests: tests.replace("KEY", offer),
            from: Some(Origin {
                offer: offer.into(),
                version,
                seller: "Klinik".into(),
                health_records,
            }),
        };
        let p = room.propose(change, "neden", None, by()).unwrap();
        assert_eq!(p.status, Status::Waiting, "{:#?}", p.report.steps);
        room.try_run(p.id, offer, "yaz", &json!({}), by()).unwrap();
        room.accept(p.id, by()).unwrap();
        room.run(offer, "yaz", &json!({}), by()).unwrap();
    };
    put("hasta", 1, true);
    // What was written of people's health stays when a later version says it writes no more.
    put("hasta", 2, false);
    let from = PageFrom {
        table: "hasta_not".into(),
        after: 0,
        limit: 10,
    };
    let page = room.records_page("hasta", Some(&from)).unwrap();
    assert_eq!(page.rows.len(), 2);
    assert!(s.calls().is_empty());
    // Any other module of the store runs away from here.
    put("kargo", 1, false);
    assert!(!s.calls().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// One module at the business that wrote it and at two that took it, all three at work at once: what
/// each wrote, what its code left in memory and what Jeeta answered it stay with that one. `own`:
/// where the module of the business that wrote it runs; the other two run in the second.
fn the_same_module_at_three(own: &Boxes, taken_from_the_store: &Boxes) {
    let code = r#"export default { title: "Defter", about: "Not tutar", place: null, uses: ["jeeta_flow_records"],
      migrations: [{ id: "defter-1", sql: "create table defter_not(ad text)" }],
      functions: {
        yaz: { about: "Yaz", write: true, input: { properties: { ad: { type: "string" } }, required: ["ad"] }, run(ctx, g) {
          const found = [globalThis.left ?? null, [].left ?? null];
          globalThis.left = g.ad; Array.prototype.left = g.ad;
          const one = ctx.jeeta.read("jeeta_flow_records", { step: 1 });
          const two = ctx.jeeta.read("jeeta_flow_records", { step: 2, one });
          ctx.insert("insert into defter_not values(?)", g.ad);
          return { found, answers: [one, two], rows: ctx.all("select ad from defter_not").map((r) => r.ad) };
        } },
      } };"#;
    let tests = r#"export function yazar(t) { t.fake("jeeta_flow_records", [0]); t.call("defter", "yaz", { ad: "x" }); }"#;
    let me = owner();
    let nothing = |_: &str, _: Value| Err("nothing to ask".into());
    let opened = |boxes: &Boxes, from: Option<Origin>| {
        let dir = std::env::temp_dir().join(format!("jt-three-{}", uuid::Uuid::new_v4()));
        let now = "2026-12-30T10:00:00Z";
        let room = Room::open(&dir, boxes.clone(), now.into(), "1".into()).unwrap();
        let by = || For {
            person: &me,
            ask: &nothing,
        };
        let change = Change {
            key: "defter".into(),
            code: Some(code.into()),
            tests: tests.into(),
            from,
        };
        let p = room.propose(change, "neden", None, by()).unwrap();
        assert_eq!(p.status, Status::Waiting, "{:#?}", p.report.steps);
        room.accept(p.id, by()).unwrap();
        (dir, room)
    };
    let store = || {
        let from = Origin {
            offer: "o-1".into(),
            version: 1,
            seller: "Satan".into(),
            health_records: false,
        };
        opened(taken_from_the_store, Some(from))
    };
    let mut three = [
        ("satan", opened(own, None)),
        ("alan", store()),
        ("oteki", store()),
    ];
    let write = |name: &str, room: &Room, nth: usize| {
        let ask = |_: &str, args: Value| Ok(json!([name, args["step"], args["one"][0]]));
        let by = For {
            person: &me,
            ask: &ask,
        };
        let ran = room.run("defter", "yaz", &json!({ "ad": name }), by);
        let expected = json!({
            "found": [null, null],
            "answers": [[name, 1, null], [name, 2, name]],
            "rows": vec![name; nth],
        });
        assert_eq!(ran.unwrap().result, expected);
    };
    std::thread::scope(|s| {
        for (name, (_, room)) in &mut three {
            let write = &write;
            s.spawn(move || (1..=5).for_each(|nth| write(name, room, nth)));
        }
    });
    // Once more each, after all of them have finished.
    for (name, (dir, room)) in &three {
        write(name, room, 6);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn a_module_at_two_businesses_and_its_seller_shares_nothing() {
    let s = setting(KEY);
    the_same_module_at_three(&s.boxes, &s.boxes);
    let places: std::collections::BTreeSet<_> = s.calls().into_iter().collect();
    assert_eq!(
        places.len(),
        2,
        "one for each that took it, none for its seller"
    );
}

fn this_server() -> Boxes {
    let here = Closed {
        program: PathBuf::from(OWN_BOX),
        args: vec![],
    };
    Boxes::new(here, None)
}

#[test]
fn it_shares_nothing_in_the_box_on_this_server_either() {
    let here = this_server();
    the_same_module_at_three(&here, &here);
}

/// Against `cloud/modules/test/local.js`, the Worker itself in Cloudflare's runtime on this machine:
/// `JEETA_MODULES_WORKER` is its address.
/// The Worker, and no box here to fall back to.
fn worker_itself() -> Setting {
    let base = std::env::var("JEETA_MODULES_WORKER").expect("JEETA_MODULES_WORKER");
    let rt = Runtime::new().unwrap();
    let egress =
        Arc::new(Egress::new(jt_outbound::FIXED_HOSTS).with_test_hosts([("modules", "127.0.0.1")]));
    let base = Url::parse(&base).unwrap();
    let away = Away::at(egress, KEY.into(), rt.handle().clone(), base);
    let nowhere = Closed {
        program: PathBuf::from("/nowhere"),
        args: vec![],
    };
    Setting {
        worker: Arc::default(),
        boxes: Boxes::new(nowhere, Some(away)),
        _rt: rt,
    }
}

#[test]
#[ignore = "needs the Worker beside it; CI's modules job runs it"]
fn the_worker_itself_answers_alike() {
    let s = worker_itself();
    assert_eq!(s.run(Some(PLACE), ASKS), Ok(json!(["one", "two"])));
    assert!(s.run(Some(PLACE), "throw new Error('no')").is_err());
    let e = s.run(Some(PLACE), "for (;;);").unwrap_err();
    assert!(e.contains("did not finish in 5 seconds"), "{e}");
}

/// The seller's own runs in the box here; those of the two that took it in the Worker.
#[test]
#[ignore = "needs the Worker beside it; CI's modules job runs it"]
fn a_module_at_two_businesses_shares_nothing_in_the_worker_itself() {
    let s = worker_itself();
    the_same_module_at_three(&this_server(), &s.boxes);
}
