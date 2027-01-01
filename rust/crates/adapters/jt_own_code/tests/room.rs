//! A change from an agent's hand to the owner's yes and back, over real files and the real closed
//! box (`own-box`).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use jt_app::ports::own_code::{
    Alone, Change, Code, Origin, PageFrom, Person, Proposal, Ran, Status,
};
use jt_own_code::closed::Closed;
use jt_own_code::room::{For, Room};
use jt_own_code::{Kind, Res};
use serde_json::{Value, json};

const NOW: &str = "2026-12-27T10:00:00Z";

struct Temp(PathBuf);
impl Temp {
    fn new() -> Temp {
        Temp(std::env::temp_dir().join(format!("jt-own-code-{}", uuid::Uuid::new_v4())))
    }
    fn room(&self) -> Room {
        let cage = Closed {
            program: env!("CARGO_BIN_EXE_own-box").into(),
            args: vec![],
        };
        Room::open(&self.0, cage.into(), NOW.into(), "1".into()).unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn person(permissions: &[&'static str]) -> Person {
    Person {
        id: None,
        name: "Deneme".into(),
        role: Some("owner".into()),
        permissions: permissions.to_vec(),
        agent: false,
    }
}
fn orders(tool: &str, _: Value) -> Result<Value, String> {
    Ok(json!({ "from": tool, "orders": [1, 2, 3] }))
}
fn by(person: &Person) -> For<'_> {
    For {
        person,
        ask: &orders,
    }
}
fn change(code: Option<&str>, tests: &str) -> Change {
    Change {
        key: "kalip".into(),
        code: code.map(str::to_owned),
        tests: tests.into(),
        from: None,
    }
}
fn propose(room: &Room, code: &str, tests: &str) -> Proposal {
    let me = person(&["inbox.work"]);
    room.propose(change(Some(code), tests), "neden", None, by(&me))
        .unwrap()
}
/// Proposes and says yes.
fn live(room: &Room, code: &str, tests: &str) -> i64 {
    let p = propose(room, code, tests);
    assert_eq!(p.status, Status::Waiting, "{:#?}", p.report.steps);
    let me = person(&["inbox.work"]);
    let (p, moved) = room.accept(p.id, by(&me)).unwrap();
    assert_eq!(p.status, Status::Live, "{:#?}", p.report.steps);
    moved.unwrap().n
}
/// The one step that did not hold, in its own words.
fn refused(room: &Room, code: &str, tests: &str) -> String {
    let p = propose(room, code, tests);
    assert_eq!(p.status, Status::Failed, "it should not hold");
    p.report.steps.last().unwrap().detail.clone()
}
fn run(room: &Room, name: &str, input: Value, who: &Person) -> Res<Ran> {
    room.run("kalip", name, &input, by(who))
}
fn totals(room: &Room) -> Value {
    run(room, "ozet", json!({}), &person(&[])).unwrap().result
}

const CODE: &str = r#"export default {
  title: "Kalıp takibi", about: "Kalıpların kullanımı", place: null, uses: ["jeeta_sales_orders_list", "jeeta_inbox_notes_add"],
  migrations: [{ id: "kalip-1", sql: "create table kalip_kullanim(id integer primary key, kalip text not null, adet integer not null)" }],
  functions: {
    yaz: { about: "Kullanımı yaz", write: true, needs: ["inbox.work"],
      input: { properties: { kalip: { type: "string", minLength: 1 }, adet: { type: "integer", minimum: 1 } }, required: ["kalip", "adet"] },
      run(ctx, g) {
        const no = ctx.insert("insert into kalip_kullanim(kalip,adet) values(?,?)", g.kalip, g.adet);
        if (g.adet > 50) throw new Error("bu kadar olmaz");
        ctx.jeeta.write("jeeta_inbox_notes_add", { text: g.kalip }, { module: "kalip", fn: "yazildi", with: { no } });
        return { no };
      } },
    yazildi: { internal: true, write: true, input: {}, run(ctx, g) { if (!g.ok) ctx.run("delete from kalip_kullanim where id=?", g.no); } },
    ozet: { about: "Toplam", run: (ctx) => ctx.all("select kalip, sum(adet) adet from kalip_kullanim group by kalip") },
    siparis: { about: "Sipariş sayısı", run: (ctx) => ctx.jeeta.read("jeeta_sales_orders_list").orders.length },
    gizli_yazan: { about: "Yazdığını söylemeyen", run(ctx) { ctx.insert("insert into kalip_kullanim(kalip,adet) values('x',1)"); return 1; } },
  },
  screens: { liste: { title: "Kalıplar", html: "<b>merhaba</b>" } },
  watch: { cok: { run: (ctx) => ctx.all("select kalip, sum(adet) n from kalip_kullanim group by kalip having n>5").map((k) => ({ key: k.kalip, title: k.kalip + " yıprandı", detail: String(k.n) })) } },
};"#;
const TESTS: &str = r#"
export function toplanir(t) {
  t.call("kalip", "yaz", { kalip: "A", adet: 2 }); t.call("kalip", "yaz", { kalip: "A", adet: 3 });
  t.equal(t.call("kalip", "ozet"), [{ kalip: "A", adet: 5 }]);
  t.equal(t.effects.writes[0].tool, "jeeta_inbox_notes_add");
}
export function siparisler(t) { t.fake("jeeta_sales_orders_list", { orders: [1] }); t.equal(t.call("kalip", "siparis"), 1); }
export function cok_fazla(t) { t.throws(() => t.call("kalip", "yaz", { kalip: "A", adet: 51 }), "olmaz"); }
"#;

#[test]
fn a_change_is_tried_goes_live_and_runs() {
    let temp = Temp::new();
    let room = temp.room();
    let me = person(&["inbox.work"]);
    let p = propose(&room, CODE, TESTS);
    assert_eq!(p.status, Status::Waiting, "{:#?}", p.report.steps);
    assert_eq!(p.report.reads, ["jeeta_sales_orders_list"]);
    assert_eq!(p.report.writes, ["jeeta_inbox_notes_add"]);
    assert_eq!(room.live().unwrap().n, 0, "trying changes nothing");
    assert!(run(&room, "ozet", json!({}), &me).is_err());

    let moved = room.accept(p.id, by(&me)).unwrap().1.unwrap();
    assert_eq!((moved.n, moved.before.len(), moved.after.len()), (1, 0, 1));
    assert!(room.accept(p.id, by(&me)).is_err(), "answered once");

    let ran = run(&room, "yaz", json!({"kalip": "A", "adet": 2}), &me).unwrap();
    assert_eq!(
        ran.writes[0].then.as_ref().unwrap().with["no"],
        ran.result["no"]
    );
    assert_eq!(totals(&room), json!([{"kalip": "A", "adet": 2}]));
    assert_eq!(run(&room, "siparis", json!({}), &me).unwrap().result, 3);

    for (name, input, who, says) in [
        (
            "yaz",
            json!({"kalip": "A", "adet": 2}),
            person(&[]),
            "You do not have permission",
        ),
        ("yaz", json!({"kalip": "A"}), me.clone(), "adet: required"),
        (
            "yaz",
            json!({"kalip": "A", "adet": 60}),
            me.clone(),
            "bu kadar olmaz",
        ),
        ("yazildi", json!({}), me.clone(), "No such action"),
    ] {
        let e = run(&room, name, input, &who).unwrap_err();
        assert!(e.message.contains(says), "{name}: {e}");
    }
    run(&room, "gizli_yazan", json!({}), &me).unwrap();
    assert_eq!(
        totals(&room),
        json!([{"kalip": "A", "adet": 2}]),
        "nothing of a failed run or of one that hides its writing is kept"
    );
    let failed = json!({"ok": false, "no": 1});
    room.follow("kalip", "yazildi", &failed, 1, by(&me))
        .unwrap();
    assert_eq!(totals(&room), json!([]));
}

#[test]
fn undoing_goes_back_step_by_step_and_keeps_the_records() {
    let temp = Temp::new();
    let room = temp.room();
    let me = person(&["inbox.work"]);
    live(&room, CODE, TESTS);
    let more = CODE
        .replace(
            "migrations: [",
            "migrations: [{ id: \"kalip-0\", sql: \"create table kalip_not(id integer primary key)\" }, ",
        )
        .replace("Toplam\"", "Toplamlar\"");
    live(&room, &more, TESTS);
    run(&room, "yaz", json!({"kalip": "B", "adet": 9}), &me).unwrap();

    let about = || {
        let live = room.live().unwrap();
        live.info("kalip")
            .ok()
            .map(|m| m.function("ozet").unwrap().about.clone())
    };
    assert_eq!(about().unwrap(), "Toplamlar");
    assert!(room.undo(1, "a").is_err(), "only the one that runs now");
    assert_eq!(room.undo(2, "a").unwrap().n, 3);
    assert_eq!(about().unwrap(), "Toplam");
    assert_eq!(totals(&room), json!([{"kalip": "B", "adet": 9}]));

    // Once more goes further back, not to what was just undone.
    room.undo(3, "a").unwrap();
    assert_eq!(about(), None);
    assert_eq!(
        room.closed().unwrap().into_iter().collect::<Vec<_>>(),
        ["kalip"]
    );
    assert!(room.undo(4, "a").is_err(), "there is nothing before it");

    // Its records wait for it.
    live(&room, &more, TESTS);
    assert_eq!(totals(&room), json!([{"kalip": "B", "adet": 9}]));
    assert!(room.closed().unwrap().is_empty());
}

#[test]
fn a_yes_holds_only_for_what_was_proposed() {
    let temp = Temp::new();
    let room = temp.room();
    let me = person(&["inbox.work"]);
    let first = propose(&room, CODE, TESTS);
    let second = room
        .propose(
            change(Some(&CODE.replace("Toplam\"", "Toplamlar\"")), TESTS),
            "neden",
            Some(first.id),
            by(&me),
        )
        .unwrap();
    let was = |id: i64| {
        let all = room.proposals().unwrap();
        all.into_iter().find(|p| p.id == id).unwrap().status
    };
    assert_eq!(was(first.id), Status::TakenBack);

    // One that does not hold leaves the one it would correct where it is.
    let bad = change(Some("export default {"), TESTS);
    let bad = room
        .propose(bad, "neden", Some(second.id), by(&me))
        .unwrap();
    assert_eq!(
        (bad.status, was(second.id)),
        (Status::Failed, Status::Waiting)
    );

    let other = propose(&room, CODE, TESTS);
    room.accept(second.id, by(&me)).unwrap().1.unwrap();
    let (late, moved) = room.accept(other.id, by(&me)).unwrap();
    assert_eq!((late.status, moved), (Status::Stale, None));

    let no = propose(&room, CODE, TESTS);
    let no = room
        .settle(no.id, Status::Refused, "Owner", "gerek yok")
        .unwrap();
    assert_eq!(no.note.as_deref(), Some("gerek yok"));
    assert!(room.accept(no.id, by(&me)).is_err());

    for _ in 0..5 {
        propose(&room, CODE, TESTS);
    }
    let sixth = room.propose(change(Some(CODE), TESTS), "neden", None, by(&me));
    assert!(sixth.unwrap_err().message.contains("wait"));
}

#[test]
fn what_it_watches_stands_as_long_as_it_is_so() {
    let temp = Temp::new();
    let mut room = temp.room();
    let me = person(&["inbox.work"]);
    live(&room, CODE, TESTS);
    run(&room, "yaz", json!({"kalip": "B", "adet": 9}), &me).unwrap();
    room.watch("kalip", by(&me)).unwrap();
    room.now = "2026-12-28T10:00:00Z".into();
    room.watch("kalip", by(&me)).unwrap();
    let alerts = room.held().unwrap().alerts;
    assert_eq!(alerts.len(), 1);
    assert_eq!(
        (alerts[0].title.as_str(), alerts[0].at.as_str()),
        ("B yıprandı", NOW),
        "since when, however often it is seen"
    );
    let close = room
        .propose(change(None, ""), "neden", None, by(&me))
        .unwrap();
    room.accept(close.id, by(&me)).unwrap().1.unwrap();
    assert!(room.held().unwrap().alerts.is_empty());
}

#[test]
fn what_it_will_look_out_for_is_seen_before_the_yes() {
    let temp = Temp::new();
    let room = temp.room();
    let me = person(&["inbox.work"]);
    let tests = r#"export function haber_verir(t) {
      t.equal(t.watch("kalip", "cok"), []);
      t.call("kalip", "yaz", { kalip: "A", adet: 9 });
      t.equal(t.watch("kalip", "cok").map((x) => x.title), ["A yıprandı"]);
    }"#;
    let p = propose(&room, CODE, tests);
    let told = |p: &Proposal| {
        let mut steps = p.report.steps.iter();
        let step = steps.find(|s| s.step == "What it would tell you");
        step.unwrap().detail.clone()
    };
    assert_eq!(told(&p), "It has nothing to tell you today");
    let look = |name, input| room.try_run(p.id, "kalip", name, &input, by(&me));
    assert_eq!(look("cok", json!({})).unwrap().result, json!([]));
    look("yaz", json!({"kalip": "B", "adet": 9})).unwrap();
    let seen = look("cok", json!({})).unwrap().result;
    assert_eq!(seen[0]["title"], "B yıprandı");
    assert_eq!(look("yok", json!({})).unwrap_err().kind, Kind::Missing);
    // It is counted as it will be: after what the module does by itself.
    let fills = CODE.replace(
        "watch: {",
        "does: { yaz: { about: \"Yazar\", run: (ctx) => ctx.insert(\"insert into kalip_kullanim(kalip,adet) values('C',9)\") } }, watch: {",
    );
    assert_eq!(
        told(&propose(&room, &fills, TESTS)),
        "It would tell you 1 thing today"
    );
}

const BY_ITSELF: &str = r#"export default {
  title: "Haber", about: "Geciken işi haber verir", place: null, uses: ["jeeta_sales_orders_list", "jeeta_inbox_notes_add"],
  migrations: [{ id: "kalip-1", sql: "create table haber(no integer primary key, zaman text not null)" }],
  functions: { liste: { about: "Verilenler", run: (ctx) => ctx.all("select no from haber order by no") } },
  does: { haber_ver: { about: "Geciken işi not eder", run(ctx) {
    if (ctx.now < "2026-12-01") return;
    for (const no of ctx.jeeta.read("jeeta_sales_orders_list").orders) {
      if (ctx.one("select 1 from haber where no=?", no)) continue;
      ctx.jeeta.write("jeeta_inbox_notes_add", { no });
      ctx.insert("insert into haber values(?,?)", no, ctx.now);
    }
  } } },
};"#;

#[test]
fn a_module_does_its_work_by_itself_and_never_the_same_thing_twice() {
    let temp = Temp::new();
    let room = temp.room();
    let me = person(&[]);
    let tests = r#"export function bir_kez(t) {
      t.fake("jeeta_sales_orders_list", { orders: [7] });
      t.time("2026-11-01T00:00:00Z"); t.does("kalip", "haber_ver"); t.equal(t.effects.writes.length, 0);
      t.time("2027-01-01T00:00:00Z"); t.does("kalip", "haber_ver"); t.does("kalip", "haber_ver");
      t.equal(t.effects.writes, [{ module: "kalip", tool: "jeeta_inbox_notes_add", args: { no: 7 }, then: null }]);
    }"#;
    let p = propose(&room, BY_ITSELF, tests);
    assert_eq!(p.status, Status::Waiting, "{:#?}", p.report.steps);
    assert_eq!(p.report.does, ["Geciken işi not eder"]);
    let says = "Geciken işi not eder: would start 3 actions in Jeeta today";
    assert!(p.report.steps.iter().any(|s| s.detail == says));

    // Before the yes it is only told what would be asked.
    for _ in 0..2 {
        let look = |name| {
            room.try_run(p.id, "kalip", name, &json!({}), by(&me))
                .unwrap()
        };
        assert_eq!(look("haber_ver").writes.len(), 3);
        // Its screens are tried as it would leave them.
        let list = json!([{"no": 1}, {"no": 2}, {"no": 3}]);
        assert_eq!(look("liste").result, list);
    }

    room.accept(p.id, by(&me)).unwrap().1.unwrap();
    let does = Alone::Does("haber_ver".into());
    let run = || room.alone("kalip", &does, by(&me)).unwrap().writes.len();
    assert_eq!((run(), run()), (3, 0));

    // What it could not do stands there until it can.
    let broken = |_: &str, _: Value| Err::<Value, String>("Jeeta cevap vermedi".into());
    let who = For {
        person: &me,
        ask: &broken,
    };
    for _ in 0..2 {
        assert!(room.alone("kalip", &does, who).is_err());
    }
    let faults = room.faults().unwrap();
    assert_eq!((faults.len(), faults[0].times), (1, 2));
    assert!(faults[0].error.contains("cevap vermedi"));
    run();
    assert!(room.faults().unwrap().is_empty());

    // One that forgets what it asked for would ask every few minutes.
    let forgets = BY_ITSELF.replace(
        r#"ctx.insert("insert into haber values(?,?)", no, ctx.now);"#,
        "",
    );
    let calm = "export function bos(t) { t.ok(true); }";
    let why = refused(&Temp::new().room(), &forgets, calm);
    assert!(why.contains("asked for the same work again"), "{why}");
    // One that would write to a customer with nobody there.
    let writes = BY_ITSELF.replace("jeeta_inbox_notes_add", "jeeta_inbox_reply");
    let why = refused(&Temp::new().room(), &writes, calm);
    assert!(why.contains("that can reach a customer"), "{why}");
}

#[test]
fn a_waiting_change_is_looked_at_without_touching_anything() {
    let temp = Temp::new();
    let room = temp.room();
    let me = person(&["inbox.work"]);
    let id = propose(&room, CODE, TESTS).id;
    let screen = || room.screen(Some(id), "kalip", "liste", &me);
    assert_eq!(screen().unwrap().html, "<b>merhaba</b>");
    let look = |name, input| room.try_run(id, "kalip", name, &input, by(&me)).unwrap();
    let ran = look("yaz", json!({"kalip": "A", "adet": 2}));
    assert_eq!(ran.writes.len(), 1);
    let seen = look("ozet", json!({})).result;
    assert_eq!(seen, json!([{"kalip": "A", "adet": 2}]));
    assert_eq!(room.live().unwrap().n, 0);
    // An agent that tries it, too, does so on a copy of its own.
    let agent = Person {
        agent: true,
        ..me.clone()
    };
    let seen = room.try_run(id, "kalip", "ozet", &json!({}), by(&agent));
    assert_eq!(seen.unwrap().result, json!([]));
    let copy = temp.0.join(format!("try-{id}--.sqlite"));
    assert!(copy.exists() && !temp.0.join("data.sqlite").exists());
    room.settle(id, Status::Refused, "a", "").unwrap();
    assert!(screen().is_err() && !copy.exists());
}

#[test]
fn a_change_that_would_hurt_is_refused() {
    let temp = Temp::new();
    let room = temp.room();
    let me = person(&["inbox.work"]);
    live(&room, CODE, TESTS);
    run(&room, "yaz", json!({"kalip": "A", "adet": 2}), &me).unwrap();

    let step = |sql: &str| {
        CODE.replace(
            "migrations: [",
            &format!("migrations: [{{ id: \"kalip-9\", sql: \"{sql}\" }}, "),
        )
    };
    let later = |sql: &str| {
        CODE.replace(
            "adet integer not null)\" }",
            &format!("adet integer not null)\" }}, {{ id: \"kalip-9\", sql: \"{sql}\" }}"),
        )
    };
    for (code, tests, says) in [
        (CODE.to_owned(), "", "at least one test"),
        (
            CODE.to_owned(),
            "export function a(t) { t.ok(false, 'tutmadı'); }",
            "tutmadı",
        ),
        (
            CODE.replace("\"jeeta_inbox_notes_add\"]", "\"jeeta_ads_plan_submit\"]"),
            TESTS,
            "cannot be used here",
        ),
        (
            CODE.replace("place: null", "place: \"yok\""),
            TESTS,
            "unknown place",
        ),
        (
            CODE.replace("inbox.work", "her.sey"),
            TESTS,
            "unknown permission",
        ),
        (
            CODE.replace("uses: [\"jeeta_sales_orders_list\", ", "uses: ["),
            TESTS,
            "did not say that it uses",
        ),
        (later("drop table kalip_kullanim"), TESTS, "no such table"),
        (
            later("delete from kalip_kullanim"),
            TESTS,
            "records are lost",
        ),
        (
            later("update kalip_kullanim set adet=adet+1"),
            TESTS,
            "1 old records change",
        ),
        (
            later(
                "create trigger s after insert on kalip_kullanim begin delete from kalip_kullanim; end",
            ),
            TESTS,
            "not authorized",
        ),
        (
            later("create view _gizli as select 1"),
            TESTS,
            "not authorized",
        ),
        (
            CODE.replace(
                "watch: {",
                &format!(
                    "watch: {{ {} ",
                    "x@: { run: () => [] }, "
                        .repeat(10)
                        .split('@')
                        .enumerate()
                        .map(|(i, p)| if i == 0 {
                            p.to_owned()
                        } else {
                            format!("{i}{p}")
                        })
                        .collect::<String>()
                ),
            ),
            TESTS,
            "watch: at most 10",
        ),
        (
            CODE.replace("place: null", "place: \"inbox\", gives: [\"kalip\"]"),
            TESTS,
            "cannot have gives",
        ),
        (step("create table baska.x(a)"), TESTS, "kalip-9"),
        (later("drop table _migrations"), TESTS, "not authorized"),
        (
            later("attach database '/tmp/x' as y"),
            TESTS,
            "not authorized",
        ),
        (later("commit"), TESTS, "not authorized"),
        (later("pragma user_version=3"), TESTS, "not authorized"),
        (
            CODE.replace("adet integer not null)", "adet integer)"),
            TESTS,
            "cannot be changed",
        ),
        ("export default {".into(), TESTS, "box:module0"),
    ] {
        let e = refused(&room, &code, tests);
        assert!(e.contains(says), "{says}: {e}");
    }
    assert_eq!(room.live().unwrap().n, 1);
    assert_eq!(totals(&room), json!([{"kalip": "A", "adet": 2}]));
}

#[test]
fn a_module_of_another_business_keeps_its_name_and_its_seller() {
    let temp = Temp::new();
    let room = temp.room();
    let me = person(&["inbox.work"]);
    let from = |offer: &str, version| Origin {
        offer: offer.into(),
        version,
        seller: "Satan".into(),
        health_records: false,
    };
    let bring = |offer: &str, version| {
        let bought = Change {
            from: Some(from(offer, version)),
            ..change(Some(CODE), TESTS)
        };
        room.propose(bought, "neden", None, by(&me))
    };
    let p = bring("o1", 1).unwrap();
    assert_eq!(p.from, Some(from("o1", 1)));
    room.accept(p.id, by(&me)).unwrap().1.unwrap();
    assert_eq!(
        room.source("kalip", None).unwrap().from,
        Some(from("o1", 1))
    );
    assert!(
        bring("o2", 1)
            .unwrap_err()
            .message
            .contains("another module")
    );
    let newer = bring("o1", 2).unwrap();
    room.accept(newer.id, by(&me)).unwrap().1.unwrap();

    // Changed by the business's own agent, it is the business's own.
    live(&room, &CODE.replace("Toplam\"", "Toplamlar\""), TESTS);
    assert_eq!(room.source("kalip", None).unwrap().from, None);
    assert!(bring("o1", 3).is_err());

    let code = |code: &str| Code {
        key: "kalip".into(),
        code: code.into(),
        tests: TESTS.into(),
        from: None,
        apart: None,
        base: None,
        stays: false,
    };
    let info = room.examine(&code(CODE)).unwrap();
    assert_eq!(info.title, "Kalıp takibi");
    let broken = code(&CODE.replace("g.adet > 50", "g.adet > 500"));
    assert!(
        room.examine(&broken)
            .unwrap_err()
            .message
            .contains("cok_fazla")
    );
}

#[test]
fn a_part_that_no_test_misses_is_named_and_so_is_what_the_tests_asked_of_jeeta() {
    let code = r#"export default {
  title: "Notes", about: "Keeps notes", place: null, uses: ["jeeta_inbox_people_get", "jeeta_inbox_notes_add"],
  migrations: [{ id: "notes-1", sql: "create table notes(id integer primary key, text text not null)" }],
  functions: {
    add: { about: "Add a note", write: true, input: { properties: { text: { type: "string" } }, required: ["text"] },
      run(ctx, g) { ctx.insert("insert into notes(text) values(?)", g.text); } },
    list: { about: "The notes", run: (ctx) => ctx.all("select text from notes order by id") },
    who: { about: "Who it is", run: (ctx) => ctx.jeeta.read("jeeta_inbox_people_get", {}).name },
    count: { about: "How many", run: (ctx) => ctx.one("select count(*) n from notes").n },
  },
  on: { sale(ctx, d) { if (!this.sale) throw new Error("no this"); ctx.insert("insert into notes(text) values(?)", d.title); } },
  does: { tidy: { about: "Empties old notes", run(ctx) { ctx.run("delete from notes"); } } },
  watch: { many: { run: (ctx) => ctx.one("select count(*) n from notes").n > 1 ? [{ key: "many", title: "Many" }] : [] } },
};"#;
    let tests = r#"
export function keeps_a_note(t) { t.call("notes", "add", { text: "a" }); t.equal(t.call("notes", "list"), [{ text: "a" }]); }
export function hears_a_sale(t) { t.event("notes", "sale", { title: "b" }); t.equal(t.call("notes", "list"), [{ text: "b" }]); }
export function names_them(t) { t.fake("jeeta_inbox_people_get", { name: "Ada" }); t.equal(t.call("notes", "who"), "Ada"); }
export function is_quiet(t) { t.call("notes", "count"); t.does("notes", "tidy"); t.equal(t.watch("notes", "many"), []); }
"#;
    let temp = Temp::new();
    let code = Code {
        key: "notes".into(),
        code: code.into(),
        tests: tests.into(),
        from: None,
        apart: None,
        base: None,
        stays: false,
    };
    let weighed = temp.room().weigh(&code).unwrap();
    assert_eq!(
        weighed.tests,
        ["hears_a_sale", "is_quiet", "keeps_a_note", "names_them"]
    );
    assert_eq!(
        weighed.unnoticed,
        ["functions.count", "does.tidy", "watch.many"]
    );
    assert_eq!(weighed.asked, ["jeeta_inbox_people_get"]);
    assert!(weighed.untried.is_empty());
}

/// A module that keeps notes in a table of the name every module here uses, and tries to reach
/// the module beside it.
fn notes(other: &str) -> String {
    r#"export default {
  title: "Notlar", about: "Not tutar", place: null, uses: ["jeeta_inbox_notes_add"],
  migrations: [{ id: "KEY-1", sql: "create table if not exists notlar(id integer primary key, metin text not null)" }],
  functions: {
    yaz: { about: "Not yaz", write: true, input: { properties: { metin: { type: "string" } }, required: ["metin"] },
      run(ctx, g) { ctx.insert("insert into notlar(metin) values(?)", g.metin); ctx.emit("OTHER.yazildi", { metin: g.metin }); } },
    oku: { about: "Notlar", run: (ctx) => ctx.all("select metin from notlar order by id").map((n) => n.metin) },
    tablolar: { about: "Tablolar", run: (ctx) => ctx.all("select name from sqlite_master where name='kalip_kullanim'").length },
    komsu: { about: "Yandaki modülün notları", input: { properties: { sor: { type: "boolean" } }, required: ["sor"] }, run: (ctx) => ctx.call("OTHER", "oku") },
    komsuya: { about: "Yandakine haber", write: true, input: { properties: { sor: { type: "boolean" } }, required: ["sor"] },
      run(ctx) { ctx.jeeta.write("jeeta_inbox_notes_add", {}, { module: "OTHER", fn: "yaz", with: { metin: "sızdı" } }); } },
  },
};"#
    .replace("OTHER", other)
}
const NOTED: &str = r#"export function yazar(t) { t.call("KEY", "yaz", { metin: "a" }); t.equal(t.call("KEY", "oku"), ["a"]); }"#;

#[test]
fn a_module_of_another_business_has_records_and_a_box_of_its_own() {
    let temp = Temp::new();
    let room = temp.room();
    let me = person(&[]);
    let put = |key: &str, offer: Option<&str>, code: &str| {
        let from = offer.map(|offer| Origin {
            offer: offer.into(),
            version: 1,
            seller: "Satan".into(),
            health_records: false,
        });
        let change = Change {
            key: key.into(),
            code: Some(code.replace("KEY", key)),
            tests: NOTED.replace("KEY", key),
            from,
        };
        let p = room.propose(change, "neden", None, by(&me)).unwrap();
        assert_eq!(p.status, Status::Waiting, "{:#?}", p.report.steps);
        // Looked at before the yes, it stands alone as well.
        let seen = room.try_run(p.id, key, "tablolar", &json!({}), by(&me));
        assert_eq!(seen.unwrap().result, i32::from(!key.starts_with("alinan")));
        if offer.is_some() {
            // Nor does its trial open the records of the modules beside it.
            let beside = room.try_run(p.id, "bizim", "oku", &json!({}), by(&me));
            assert!(beside.unwrap_err().message.contains("No such module"));
        }
        room.accept(p.id, by(&me)).unwrap().1.unwrap().n
    };
    let close = |key: &str| {
        let change = Change {
            key: key.into(),
            code: None,
            tests: String::new(),
            from: None,
        };
        let p = room.propose(change, "neden", None, by(&me)).unwrap();
        assert_eq!(p.status, Status::Waiting, "{:#?}", p.report.steps);
        room.accept(p.id, by(&me)).unwrap().1.unwrap().n
    };
    let ask = |key: &str, name: &str, input: Value| room.run(key, name, &input, by(&me));
    let noted = |key: &str| ask(key, "oku", json!({})).unwrap().result;
    let write = |key: &str, text: &str| ask(key, "yaz", json!({ "metin": text })).unwrap();

    live(&room, CODE, TESTS);
    put("bizim", None, &notes("alinan"));
    put("ikinci", None, &notes("bizim"));
    put("alinan", Some("o1"), &notes("bizim"));
    write("bizim", "bizden");
    write("alinan", "satandan");

    // The business's own share their records and call each other.
    assert_eq!(noted("ikinci"), json!(["bizden"]));
    let next_door = json!({ "sor": true });
    assert_eq!(
        ask("ikinci", "komsu", next_door.clone()).unwrap().result,
        json!(["bizden"])
    );
    let told = ask("ikinci", "komsuya", next_door.clone()).unwrap();
    assert_eq!(told.writes[0].then.as_ref().unwrap().module, "bizim");
    // The bought one sees none of it, and is not seen.
    assert_eq!(noted("alinan"), json!(["satandan"]));
    assert_eq!(ask("alinan", "tablolar", json!({})).unwrap().result, 0);
    for (key, name) in [
        ("alinan", "komsu"),
        ("bizim", "komsu"),
        ("alinan", "komsuya"),
    ] {
        let e = ask(key, name, next_door.clone()).unwrap_err().message;
        assert!(e.contains("No such module"), "{key}.{name}: {e}");
    }

    // Changed here, it stays where its code came from, with what it kept.
    let n = put(
        "alinan",
        None,
        &notes("bizim").replace("Not tutar", "Notları tutar"),
    );
    assert_eq!(noted("alinan"), json!(["satandan"]));
    room.undo(n, "Deneme").unwrap();
    assert_eq!(noted("alinan"), json!(["satandan"]));

    // Another seller's module under the same name finds nothing of the first; the first, back
    // again, finds its own.
    close("alinan");
    put("alinan", Some("o2"), &notes("bizim"));
    assert_eq!(noted("alinan"), json!([]));
    close("alinan");
    put("alinan", Some("o1"), &notes("bizim"));
    assert_eq!(noted("alinan"), json!(["satandan"]));
    assert_eq!(noted("bizim"), json!(["bizden"]));

    let up = Change {
        key: "disari".into(),
        code: Some(notes("bizim").replace("KEY", "disari")),
        tests: NOTED.replace("KEY", "disari"),
        from: Some(Origin {
            offer: "../data".into(),
            version: 1,
            seller: "Satan".into(),
            health_records: false,
        }),
    };
    assert!(room.propose(up, "neden", None, by(&me)).is_err());
}

fn with(body: &str) -> String {
    CODE.replace(
        "run: (ctx) => ctx.jeeta.read(\"jeeta_sales_orders_list\").orders.length",
        &format!("run(ctx) {{ {body} }}"),
    )
}

#[test]
fn the_box_stays_closed_and_ends() {
    let calm = "export function a(t) { t.ok(true); }";
    let cases = [
        ("while (true) {}", "did not finish in"),
        (
            "ctx.all(\"with recursive s(n) as (select 1 union all select n+1 from s) select count(*) from s\")",
            "did not finish in",
        ),
        (
            "const a = []; while (true) a.push('x'.repeat(100000) + a.length)",
            "memory",
        ),
        ("return (function f() { return f() + 1; })()", "stack"),
        ("throw null", "memory"),
        ("return fetch('https://example.com')", "fetch"),
        ("return process.env", "process"),
        (
            "return ctx.all('select sql from _migrations').length",
            "prohibited",
        ),
        ("return ctx.all('pragma database_list')", "not authorized"),
        ("ctx.run('rollback')", "not authorized"),
        (
            "return ctx.jeeta.read('jeeta_inbox_notes_add')",
            "is not a reading tool",
        ),
        (
            "return ctx.jeeta.read('jeeta_inbox_people_search')",
            "did not say that it uses",
        ),
        (
            "for (let i = 0; i < 100; i++) ctx.jeeta.read('jeeta_sales_orders_list')",
            "at most 60",
        ),
        ("return 'x'.repeat(5000000)", "too large"),
    ];
    std::thread::scope(|s| {
        for (body, says) in cases {
            s.spawn(move || {
                let temp = Temp::new();
                let begun = Instant::now();
                let e = refused(&temp.room(), &with(body), calm);
                assert!(e.contains(says), "{body}: {e}");
                assert!(begun.elapsed() < Duration::from_secs(20), "{body}");
            });
        }
    });
}

#[test]
fn the_records_have_an_end() {
    let temp = Temp::new();
    let room = temp.room();
    let me = person(&["inbox.work"]);
    let fills = CODE.replace(
        "if (g.adet > 50) throw",
        "if (g.kalip === \"DOLU\") for (let i = 0; i < 400; i++) ctx.insert(\"insert into kalip_kullanim(kalip,adet) values(?,1)\", \"x\".repeat(100000)); if (g.adet > 50) throw",
    );
    live(&room, &fills, TESTS);
    run(&room, "yaz", json!({"kalip": "A", "adet": 1}), &me).unwrap();
    let e = run(&room, "yaz", json!({"kalip": "DOLU", "adet": 1}), &me).unwrap_err();
    let e = e.message;
    assert!(e.contains("full") || e.contains("memory"), "{e}");
    assert_eq!(totals(&room), json!([{"kalip": "A", "adet": 1}]));
}

/// A program in the box's place that says what it likes is not believed and not waited for.
#[test]
fn a_box_gone_wrong_does_not_hold_the_server() {
    for (script, says) in [
        ("exit 0", "unexpectedly"),
        ("head -c 9 > /dev/null; echo nonsense", "unexpectedly"),
        (
            "echo '{\"done\":{\"out\":{\"Ok\":1},\"data\":99999999999}}'; sleep 60",
            "unexpectedly",
        ),
        ("exec sleep 60", "did not finish in time"),
    ] {
        let temp = Temp::new();
        let cage = Closed {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
        };
        let room = Room::open(&temp.0, cage.into(), NOW.into(), "1".into()).unwrap();
        let begun = Instant::now();
        let e = refused(&room, CODE, TESTS);
        assert!(e.contains(says), "{script}: {e}");
        assert!(begun.elapsed() < Duration::from_secs(15), "{script}");
    }
}

#[test]
fn an_error_says_what_kind_it_is() {
    let temp = Temp::new();
    let room = temp.room();
    let me = person(&["inbox.work"]);
    live(&room, CODE, TESTS);
    let kind = |name: &str, input, who: &Person| run(&room, name, input, who).unwrap_err().kind;
    let fits = json!({"kalip": "A", "adet": 2});
    assert_eq!(kind("yaz", fits.clone(), &person(&[])), Kind::Forbidden);
    assert_eq!(kind("yok", json!({}), &me), Kind::Missing);
    assert_eq!(kind("yaz", json!({}), &me), Kind::Refused);
    assert_eq!(room.undo(7, "a").unwrap_err().kind, Kind::Clash);
}

/// A server that stops between a run and what it asked of Jeeta forgets neither.
#[test]
fn what_was_asked_of_jeeta_is_kept_until_it_is_ended() {
    let temp = Temp::new();
    let room = temp.room();
    let me = person(&["inbox.work"]);
    live(&room, CODE, TESTS);
    let press = || {
        let ran = run(&room, "yaz", json!({"kalip": "A", "adet": 2}), &me).unwrap();
        ran.writes[0].id
    };
    let (ended, begun, waits) = (press(), press(), press());
    room.ended(ended).unwrap();
    room.began(begun).unwrap();
    assert!(room.left().unwrap().writes.is_empty(), "still being done");
    assert!(room.left().unwrap().moved.is_none());

    let cage = Closed {
        program: env!("CARGO_BIN_EXE_own-box").into(),
        args: vec![],
    };
    let next = Room::open(&temp.0, cage.into(), NOW.into(), "2".into()).unwrap();
    let left = next.left().unwrap();
    let found: Vec<_> = left.writes.iter().map(|(w, b)| (w.id, *b)).collect();
    assert_eq!(found, [(begun, true), (waits, false)]);
    assert_eq!(left.writes[0].0.tool, "jeeta_inbox_notes_add");
    let moved = left.moved.unwrap();
    assert_eq!((moved.n, moved.after.len()), (1, 1));
    next.moved(1).unwrap();
    assert!(next.left().unwrap().moved.is_none());

    // It may ask for no more than is left of one press; then nothing of it is kept.
    let input = json!({"ok": true});
    room.follow("kalip", "yazildi", &input, 0, by(&me)).unwrap();
    let greedy = CODE.replace(
        "return { no };",
        "for (let i = 0; i < 20; i++) ctx.jeeta.write(\"jeeta_inbox_notes_add\", {}); return { no };",
    );
    live(&room, &greedy, "export function a(t) { t.ok(true); }");
    let before = totals(&room);
    let e = run(&room, "yaz", json!({"kalip": "A", "adet": 2}), &me).unwrap_err();
    assert!(e.message.contains("At most 20"), "{e}");
    assert_eq!(totals(&room), before);
}

#[test]
fn the_owner_reads_what_a_change_does_by_itself() {
    let temp = Temp::new();
    let room = temp.room();
    live(&room, CODE, TESTS);
    let changes = |code: &str| propose(&room, code, TESTS).report.changes;
    let on = CODE.replace("watch: {", "on: { sale: (ctx) => {} }, watch: {");
    assert_eq!(
        changes(&on),
        [
            "New record type it handles by itself: sale",
            "Besides these, how it works inside changes too"
        ]
    );
    let later = CODE.replace("having n>5", "having n>9");
    assert_eq!(changes(&later), ["The things it tells you are changing"]);
    let inner = format!("const x = 1;\n{}", CODE.replace("Toplam\"", "Toplamlar\""));
    assert_eq!(
        changes(&inner),
        ["Nothing you see changes, only how it works inside"]
    );
}

#[test]
fn a_module_of_another_business_runs_so_much_a_day() {
    let temp = Temp::new();
    let room = temp.room();
    let me = person(&[]);
    let put = |key: &str, code: Option<String>, offer: Option<&str>| {
        let change = Change {
            key: key.into(),
            tests: code
                .as_ref()
                .map_or(String::new(), |_| NOTED.replace("KEY", key)),
            code,
            from: offer.map(|offer| Origin {
                offer: offer.into(),
                version: 3,
                seller: "Satan".into(),
                health_records: false,
            }),
        };
        let p = room.propose(change, "neden", None, by(&me)).unwrap();
        assert_eq!(p.status, Status::Waiting, "{:#?}", p.report.steps);
        room.accept(p.id, by(&me)).unwrap();
    };
    put("bizim", Some(notes("alinan").replace("KEY", "bizim")), None);
    put(
        "alinan",
        Some(notes("bizim").replace("KEY", "alinan")),
        Some("o1"),
    );
    let ask = |room: &Room, key: &str| room.run(key, "oku", &json!({}), by(&me));

    assert!(room.used("2026-01-01").unwrap().is_empty());
    assert!(ask(&room, "alinan").is_ok() && ask(&room, "bizim").is_ok());
    let after = room.used("2026-01-01").unwrap();
    // The business's own is not counted.
    assert_eq!(
        (after.len(), after[0].offer.as_str(), after[0].version),
        (1, "o1", 3)
    );
    assert_eq!(after[0].runs, 1);

    let state = rusqlite::Connection::open(temp.0.join("state.sqlite")).unwrap();
    state.execute("update used set runs=20000", []).unwrap();
    let e = ask(&room, "alinan").unwrap_err().message;
    assert!(e.contains("runs again tomorrow"), "{e}");
    assert!(ask(&room, "bizim").is_ok());
    assert!(room.rests("alinan").unwrap() && !room.rests("bizim").unwrap());
    let mut tomorrow = temp.room();
    tomorrow.now = tomorrow_of(NOW);
    assert!(ask(&tomorrow, "alinan").is_ok());
    // Changed here, it is still what was taken; it can be changed and closed all the same.
    let changed = notes("bizim").replace("KEY", "alinan");
    put(
        "alinan",
        Some(changed.replace("Not tutar", "Notları tutar")),
        None,
    );
    let source = room.source("alinan", None).unwrap();
    assert_eq!((source.from.is_none(), source.base), (true, Some(3)));
    // Its trials do not count.
    let runs = |room: &Room| room.used("2026-01-01").unwrap()[0].runs;
    assert_eq!(runs(&room), 20_000);
    state.execute("update used set runs=20000", []).unwrap();
    put("alinan", None, None);
}

fn tomorrow_of(now: &str) -> String {
    let format = &time::format_description::well_known::Rfc3339;
    let day = time::OffsetDateTime::parse(now, format).unwrap() + time::Duration::DAY;
    day.format(format).unwrap()
}

#[test]
fn what_a_module_from_the_store_kept_is_deleted_and_the_business_keeps_its_own() {
    let temp = Temp::new();
    let room = temp.room();
    let me = person(&["inbox.work"]);
    live(&room, CODE, TESTS);
    run(&room, "yaz", json!({"kalip": "A", "adet": 2}), &me).unwrap();
    let code = r#"export default { title: "Kasa", about: "Kasa", place: null,
  migrations: [{ id: "kasa-1", sql: "create table kasa_not(ad text, iz blob)" }],
  functions: { yaz: { about: "Yaz", write: true, input: {}, run(ctx) { ctx.insert("insert into kasa_not values('a',x'0aff')"); return 1; } } } };"#;
    let change = Change {
        key: "kasa".into(),
        code: Some(code.into()),
        tests: r#"export function yazar(t) { t.equal(t.call("kasa", "yaz"), 1); }"#.into(),
        from: Some(Origin {
            offer: "o-1".into(),
            version: 1,
            seller: "Satıcı".into(),
            health_records: false,
        }),
    };
    let p = room.propose(change, "neden", None, by(&me)).unwrap();
    assert_eq!(p.status, Status::Waiting, "{:#?}", p.report.steps);
    room.accept(p.id, by(&me)).unwrap();
    room.run("kasa", "yaz", &json!({}), by(&me)).unwrap();
    let from = PageFrom {
        table: "kasa_not".into(),
        after: 0,
        limit: 10,
    };
    let page = room.records_page("o-1", Some(&from)).unwrap();
    assert_eq!(page.rows, [json!({"ad": "a", "iz": "0AFF"})]);
    // As the release before kept the copies: without noting whose they are.
    let state = rusqlite::Connection::open(temp.0.join("state.sqlite")).unwrap();
    let noted = state.execute("delete from kv where key like 'copy:%'", []);
    assert_eq!(noted.unwrap(), 2);

    room.erase("o-1", "Jeeta", "bitti").unwrap();
    assert_eq!(room.with_records().unwrap(), Vec::<String>::new());
    let kept = std::fs::read_dir(temp.0.join("kept")).unwrap().flatten();
    let kept: Vec<_> = kept.map(|f| f.file_name()).collect();
    assert_eq!(kept, ["1.sqlite"], "the copy of the business's own stays");
    assert_eq!(totals(&room), json!([{"kalip": "A", "adet": 2}]));
}
