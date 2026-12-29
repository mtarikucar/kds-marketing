//! A change from an agent's hand to the owner's yes and back, over real files.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use jt_director::Reach;
use jt_director::engine::Reader;
use jt_director::manifest::ModuleInfo;
use jt_director::room::{Change, Cover, Person, Room, Step, Tried, reader};
use serde_json::{Value, json};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Temp {
        Temp(std::env::temp_dir().join(format!("jt-director-{}", uuid::Uuid::new_v4())))
    }
    fn room(&self) -> Room {
        Room::open(&self.0, "2026-12-27T10:00:00Z".into()).unwrap()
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
    }
}
fn reach(tool: &str) -> Option<Reach> {
    match tool {
        "jeeta_orders" => Some(Reach::Read),
        "jeeta_note" => Some(Reach::Write),
        _ => None,
    }
}
fn jeeta(m: &ModuleInfo) -> Reader {
    reader(
        m.uses.clone(),
        Rc::new(|tool, _| Ok(json!({ "from": tool, "orders": [1, 2, 3] }))),
    )
}
fn change(room: &Room, code: Option<&str>, tests: &str) -> Change {
    let old = room.version(None).unwrap().code("kalip").cloned();
    Change {
        key: "kalip".into(),
        code: code.map(str::to_owned),
        tests: tests.into(),
        findings: vec![],
        step: None,
        old,
    }
}
fn attempt(room: &Room, code: &str, tests: &str) -> Tried {
    room.attempt(
        &change(room, Some(code), tests),
        &person(&["inbox.work"]),
        &reach,
        &jeeta,
    )
    .unwrap()
}
/// The one step that did not hold, in its own words.
fn refused(room: &Room, code: &str, tests: &str) -> String {
    let report = attempt(room, code, tests).report;
    assert!(!report.ok, "it should not hold");
    report.steps.last().unwrap().detail.clone()
}

const CODE: &str = r#"export default {
  title: "Kalıp takibi", about: "Kalıpların kullanımı", place: null, uses: ["jeeta_orders", "jeeta_note"],
  migrations: [{ id: "kalip-1", sql: "create table kalip_kullanim(id integer primary key, kalip text not null, adet integer not null)" }],
  functions: {
    yaz: { about: "Kullanımı yaz", write: true, needs: ["inbox.work"],
      input: { properties: { kalip: { type: "string", minLength: 1 }, adet: { type: "integer", minimum: 1 } }, required: ["kalip", "adet"] },
      run(ctx, g) {
        const no = ctx.insert("insert into kalip_kullanim(kalip,adet) values(?,?)", g.kalip, g.adet);
        if (g.adet > 50) throw new Error("bu kadar olmaz");
        ctx.jeeta.write("jeeta_note", { text: g.kalip }, { module: "kalip", fn: "yazildi", with: { no } });
        return { no };
      } },
    yazildi: { internal: true, write: true, input: {}, run(ctx, g) { if (!g.ok) ctx.run("delete from kalip_kullanim where id=?", g.no); } },
    ozet: { about: "Toplam", run: (ctx) => ctx.all("select kalip, sum(adet) adet from kalip_kullanim group by kalip") },
    siparis: { about: "Sipariş sayısı", run: (ctx) => ctx.jeeta.read("jeeta_orders").orders.length },
    gizli_yazan: { about: "Yazdığını söylemeyen", run(ctx) { ctx.insert("insert into kalip_kullanim(kalip,adet) values('x',1)"); return 1; } },
  },
  screens: { liste: { title: "Kalıplar", html: "<b>merhaba</b>" } },
  watch: { cok: { run: (ctx) => ctx.all("select kalip, sum(adet) n from kalip_kullanim group by kalip having n>5").map((k) => ({ key: k.kalip, title: k.kalip + " yıprandı", detail: String(k.n) })) } },
};"#;
const TESTS: &str = r#"
export function toplanir(t) {
  t.call("kalip", "yaz", { kalip: "A", adet: 2 }); t.call("kalip", "yaz", { kalip: "A", adet: 3 });
  t.equal(t.call("kalip", "ozet"), [{ kalip: "A", adet: 5 }]);
  t.equal(t.effects.writes[0].tool, "jeeta_note");
}
export function siparisler(t) { t.fake("jeeta_orders", { orders: [1] }); t.equal(t.call("kalip", "siparis"), 1); }
export function cok_fazla(t) { t.throws(() => t.call("kalip", "yaz", { kalip: "A", adet: 51 }), "olmaz"); }
"#;

#[test]
fn a_change_is_tried_goes_live_and_is_undone() {
    let temp = Temp::new();
    let room = temp.room();
    let me = person(&["inbox.work"]);
    let tried = attempt(&room, CODE, TESTS);
    assert!(tried.report.ok, "{:#?}", tried.report.steps);
    assert_eq!(
        (
            tried.report.reads.as_slice(),
            tried.report.writes.as_slice()
        ),
        (
            &["jeeta_orders".to_owned()][..],
            &["jeeta_note".to_owned()][..]
        )
    );
    assert_eq!(room.version(None).unwrap().n, 0, "trying changes nothing");
    assert_eq!(room.apply(&tried, "Deneme", "neden").unwrap(), 1);

    let m = room.version(None).unwrap().info("kalip").unwrap().clone();
    let run =
        |name: &str, input: Value, who: &Person| room.run("kalip", name, &input, who, &jeeta(&m));
    let ran = run("yaz", json!({"kalip": "A", "adet": 2}), &me).unwrap();
    assert_eq!(
        ran.writes[0].then.as_ref().unwrap().with["no"],
        ran.result["no"]
    );
    assert_eq!(
        run("ozet", json!({}), &me).unwrap().result,
        json!([{"kalip": "A", "adet": 2}])
    );
    assert_eq!(run("siparis", json!({}), &me).unwrap().result, 3);

    for (name, input, who, says) in [
        (
            "yaz",
            json!({"kalip": "A", "adet": 2}),
            person(&[]),
            "iznin yok",
        ),
        ("yaz", json!({"kalip": "A"}), me.clone(), "adet: gerekli"),
        (
            "yaz",
            json!({"kalip": "A", "adet": 60}),
            me.clone(),
            "bu kadar olmaz",
        ),
        ("yazildi", json!({}), me.clone(), "Böyle bir iş yok"),
    ] {
        let e = run(name, input, &who).unwrap_err();
        assert!(e.contains(says), "{name}: {e}");
    }
    run("gizli_yazan", json!({}), &me).unwrap();
    assert_eq!(
        run("ozet", json!({}), &me).unwrap().result,
        json!([{"kalip": "A", "adet": 2}]),
        "nothing of a failed run or of one that hides its writing is kept"
    );

    room.follow(
        "kalip",
        "yazildi",
        &json!({"ok": false, "no": 1}),
        &me,
        &jeeta(&m),
    )
    .unwrap();
    assert_eq!(run("ozet", json!({}), &me).unwrap().result, json!([]));

    // A second version with one more column; the first still works after it is undone.
    run("yaz", json!({"kalip": "B", "adet": 9}), &me).unwrap();
    let more = CODE.replace("migrations: [", "migrations: [{ id: \"kalip-0\", sql: \"create table kalip_not(id integer primary key)\" }, ").replace("Toplam\"", "Toplamlar\"");
    let tried = attempt(&room, &more, TESTS);
    assert!(tried.report.ok, "{:#?}", tried.report.steps);
    room.apply(&tried, "Deneme", "neden").unwrap();
    assert_eq!(room.undo("Deneme").unwrap(), 3);
    assert_eq!(
        room.version(None)
            .unwrap()
            .info("kalip")
            .unwrap()
            .function("ozet")
            .unwrap()
            .about,
        "Toplam"
    );
    assert_eq!(
        run("ozet", json!({}), &me).unwrap().result,
        json!([{"kalip": "B", "adet": 9}])
    );

    room.watch(&me, &jeeta).unwrap();
    room.watch(&me, &jeeta).unwrap();
    let found = room.findings("status='open'").unwrap();
    assert!(
        found
            .iter()
            .any(|f| f.kind == "izleme" && f.title == "B yıprandı"),
        "{found:?}"
    );
    // The owner sees it as long as it is so, whatever the director does with it.
    let alerts = || room.alerts().unwrap();
    assert_eq!(
        (
            alerts().len(),
            &alerts()[0]["title"],
            &alerts()[0]["module"]
        ),
        (1, &json!("B yıprandı"), &json!("kalip"))
    );
    let ids: Vec<i64> = found.iter().map(|f| f.id).collect();
    room.mark(&ids, "closed").unwrap();
    room.watch(&me, &jeeta).unwrap();
    assert!(
        room.findings("status='open'").unwrap().is_empty(),
        "a closed finding stays closed while nothing moved"
    );
    run("yaz", json!({"kalip": "B", "adet": 1}), &me).unwrap();
    room.watch(&me, &jeeta).unwrap();
    assert_eq!(room.findings("status='open'").unwrap().len(), 1);

    assert!(room.gone().unwrap().is_empty());
    let closing = room
        .attempt(&change(&room, None, ""), &me, &reach, &jeeta)
        .unwrap();
    room.apply(&closing, "Deneme", "neden").unwrap();
    assert_eq!(room.gone().unwrap(), ["kalip"]);
    assert_eq!(alerts().len(), 1);
    room.watch(&me, &jeeta).unwrap();
    assert!(alerts().is_empty());
}

const BY_ITSELF: &str = r#"export default {
  title: "Haber", about: "Geciken işi haber verir", place: null, uses: ["jeeta_orders", "jeeta_note"],
  migrations: [{ id: "kalip-1", sql: "create table haber(no integer primary key, zaman text not null)" }],
  functions: { liste: { about: "Verilenler", run: (ctx) => ctx.all("select no from haber order by no") } },
  does: { haber_ver: { about: "Geciken işi not eder", run(ctx) {
    if (ctx.now < "2026-12-27") return;
    for (const no of ctx.jeeta.read("jeeta_orders").orders) {
      if (ctx.one("select 1 from haber where no=?", no)) continue;
      ctx.jeeta.write("jeeta_note", { no });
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
      t.fake("jeeta_orders", { orders: [7] });
      t.time("2026-12-01T00:00:00Z"); t.does("kalip", "haber_ver"); t.equal(t.effects.writes.length, 0);
      t.time("2027-01-01T00:00:00Z"); t.does("kalip", "haber_ver"); t.does("kalip", "haber_ver");
      t.equal(t.effects.writes, [{ tool: "jeeta_note", args: { no: 7 }, then: null }]);
    }"#;
    let tried = attempt(&room, BY_ITSELF, tests);
    assert!(tried.report.ok, "{:?}", tried.report.steps);
    assert_eq!(tried.report.does, ["Geciken işi not eder"]);
    assert!(
        tried
            .report
            .steps
            .iter()
            .any(|s| s.detail == "Geciken işi not eder: bugün Jeeta'da 3 iş başlatırdı")
    );

    // Before the yes it is only told what would be asked.
    let c = change(&room, Some(BY_ITSELF), tests);
    let id = room
        .ask("a", "module", "t", "r", &json!(c), None, "waiting")
        .unwrap();
    for _ in 0..2 {
        let would = room
            .would_do(id, "kalip", "haber_ver", &me, &jeeta)
            .unwrap();
        assert_eq!(would.writes.len(), 3);
        // Its screens are tried as it would leave them.
        let list = room
            .preview_run("preview", id, "kalip", "liste", &json!({}), &me, &jeeta)
            .unwrap();
        assert_eq!(list.result, json!([{"no": 1}, {"no": 2}, {"no": 3}]));
    }

    room.apply(&tried, "Sahip", "r").unwrap();
    let info = room.version(None).unwrap().manifest[0].clone();
    let run = || {
        room.does("kalip", "haber_ver", &me, &jeeta(&info))
            .unwrap()
            .writes
            .len()
    };
    assert_eq!((run(), run()), (3, 0));

    // One that forgets what it asked for would ask every few minutes.
    let forgets = BY_ITSELF.replace(
        r#"ctx.insert("insert into haber values(?,?)", no, ctx.now);"#,
        "",
    );
    let fresh = Temp::new();
    let why = refused(
        &fresh.room(),
        &forgets,
        "export function bos(t) { t.ok(true); }",
    );
    assert!(why.contains("aynı işi bir daha istedi"), "{why}");
}

#[test]
fn a_proposal_and_what_corrects_it_are_looked_at_five_times_and_again_after_the_owner() {
    let temp = Temp::new();
    let room = temp.room();
    room.draw(
        &["adim-a", "adim-b"].map(|key| Step {
            key: key.into(),
            title: key.into(),
            how: "Jeeta".into(),
            state: Cover::Covered,
            count: None,
            gap: String::new(),
        }),
        &[],
        "",
    )
    .unwrap();
    let c = json!(change(&room, Some(CODE), TESTS));
    let put = || {
        room.ask("a", "module", "t", "r", &c, None, "waiting")
            .unwrap()
    };
    let lost = put();
    for _ in 0..4 {
        assert_eq!(room.duty("").unwrap().unwrap()["check"]["id"], lost);
        room.undone().unwrap();
    }
    room.settle(lost, "taken_back", "a", "", None).unwrap();
    for turn in 0..3 {
        let id = put();
        let check = room.duty("").unwrap().unwrap()["check"].clone();
        assert_eq!(
            (check["id"].clone(), check["module"].clone()),
            (json!(id), json!("kalip"))
        );
        // What the look found is corrected, before the last look by making it smaller; what the last
        // one found is the owner's to read.
        assert_eq!(room.duty("").unwrap(), None);
        room.looked(id, "yanlış sayıyor").unwrap();
        let fix = room.duty("").unwrap();
        assert_eq!(fix.is_some(), turn < 2);
        if let Some(fix) = fix {
            assert_eq!(
                (&fix["fix"]["id"], &fix["faults"], &fix["smaller"]),
                (&json!(id), &json!("yanlış sayıyor"), &json!(turn == 1))
            );
        }
        assert_eq!(room.duty("").unwrap(), None);
        room.settle(id, "taken_back", "a", "yanlış", None).unwrap();
    }
    let id = put();
    assert_eq!(room.duty("").unwrap(), None);
    room.settle(id, "refused", "Sahip", "", None).unwrap();
    put();
    assert!(room.duty("").unwrap().unwrap()["check"].is_object());
}

#[test]
fn a_waiting_change_is_looked_at_without_touching_anything() {
    let temp = Temp::new();
    let room = temp.room();
    let me = person(&["inbox.work"]);
    let c = change(&room, Some(CODE), TESTS);
    let id = room
        .ask("a", "module", "t", "r", &json!(c), None, "waiting")
        .unwrap();
    assert_eq!(
        room.preview_screen(id, "kalip", "liste", &me).unwrap()["html"],
        "<b>merhaba</b>"
    );
    let ran = room
        .preview_run(
            "preview",
            id,
            "kalip",
            "yaz",
            &json!({"kalip": "A", "adet": 2}),
            &me,
            &jeeta,
        )
        .unwrap();
    assert_eq!(ran.writes.len(), 1);
    assert_eq!(
        room.preview_run("preview", id, "kalip", "ozet", &json!({}), &me, &jeeta)
            .unwrap()
            .result,
        json!([{"kalip": "A", "adet": 2}])
    );
    assert_eq!(room.version(None).unwrap().n, 0);
    room.settle(id, "refused", "a", "", None).unwrap();
    assert!(room.preview_screen(id, "kalip", "liste", &me).is_err());
    assert!(!temp.0.join(format!("preview-{id}.sqlite")).exists());
}

#[test]
fn a_change_that_would_hurt_is_refused() {
    let temp = Temp::new();
    let room = temp.room();
    let tried = attempt(&room, CODE, TESTS);
    room.apply(&tried, "a", "b").unwrap();
    let m = room.version(None).unwrap().info("kalip").unwrap().clone();
    room.run(
        "kalip",
        "yaz",
        &json!({"kalip": "A", "adet": 2}),
        &person(&["inbox.work"]),
        &jeeta(&m),
    )
    .unwrap();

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
        (CODE.to_owned(), "", "en az bir testi"),
        (
            CODE.to_owned(),
            "export function a(t) { t.ok(false, 'tutmadı'); }",
            "tutmadı",
        ),
        (
            CODE.replace("\"jeeta_note\"]", "\"jeeta_ads_pay\"]"),
            TESTS,
            "burada kullanılamaz",
        ),
        (
            CODE.replace("place: null", "place: \"yok\""),
            TESTS,
            "place bilinmiyor",
        ),
        (
            CODE.replace("inbox.work", "her.sey"),
            TESTS,
            "izin bilinmiyor",
        ),
        (
            CODE.replace("uses: [\"jeeta_orders\", ", "uses: ["),
            TESTS,
            "kullanacağını söylemedi",
        ),
        (later("drop table kalip_kullanim"), TESTS, "no such table"),
        (
            later("delete from kalip_kullanim"),
            TESTS,
            "kayıt kayboluyor",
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
            "Çalışmış adım değiştirilemez",
        ),
        ("export default {".into(), TESTS, "box:module0"),
    ] {
        let e = refused(&room, &code, tests);
        assert!(e.contains(says), "{says}: {e}");
    }
    let v = room.version(None).unwrap();
    assert_eq!(v.n, 1);
    assert_eq!(
        room.run("kalip", "ozet", &json!({}), &person(&[]), &jeeta(&m))
            .unwrap()
            .result,
        json!([{"kalip": "A", "adet": 2}])
    );
}

#[test]
fn the_box_stays_closed_and_ends() {
    let temp = Temp::new();
    let room = temp.room();
    let with = |body: &str| {
        CODE.replace(
            "run: (ctx) => ctx.jeeta.read(\"jeeta_orders\").orders.length",
            &format!("run(ctx) {{ {body} }}"),
        )
    };
    let tests = "export function a(t) { t.ok(true); }";
    for (body, says) in [
        ("while (true) {}", "saniyede bitmedi"),
        (
            "ctx.all(\"with recursive s(n) as (select 1 union all select n+1 from s) select count(*) from s\")",
            "saniyede bitmedi",
        ),
        (
            "const a = []; while (true) a.push('x'.repeat(100000) + a.length)",
            "memory",
        ),
        ("return (function f() { return f() + 1; })()", "stack"),
        ("return fetch('https://example.com')", "fetch"),
        ("return process.env", "process"),
        (
            "return ctx.all('select sql from _migrations').length",
            "prohibited",
        ),
        (
            "return ctx.all('select * from sqlite_master').length + ctx.all('pragma database_list').length",
            "not authorized",
        ),
        ("ctx.run('rollback')", "not authorized"),
        ("return ctx.jeeta.read('jeeta_note')", "okuma"),
        (
            "for (let i = 0; i < 100; i++) ctx.jeeta.read('jeeta_orders')",
            "en çok 60",
        ),
    ] {
        let begun = Instant::now();
        let read_only = |m: &ModuleInfo| {
            reader(
                m.uses.clone(),
                Rc::new(|tool, _| {
                    if tool == "jeeta_note" {
                        Err("okuma aracı değil".into())
                    } else {
                        Ok(Value::Null)
                    }
                }),
            )
        };
        let c = change(&room, Some(&with(body)), tests);
        let report = room
            .attempt(&c, &person(&[]), &reach, &read_only)
            .unwrap()
            .report;
        assert!(!report.ok, "{body}");
        let e = &report.steps.last().unwrap().detail;
        assert!(e.contains(says), "{body}: {e}");
        assert!(begun.elapsed() < Duration::from_secs(12), "{body}");
    }
}

#[test]
fn what_is_said_waits_until_it_is_answered_and_a_thing_is_told_once() {
    let temp = Temp::new();
    let room = temp.room();
    let first = room.say("Sahip", false, "Bugün ne var?", None).unwrap();
    let second = room.say("Sahip", false, "Yarın?", None).unwrap();
    // Something it says unasked answers nothing.
    room.say("", true, "Bir sipariş açıldı", None).unwrap();
    assert_eq!(room.unanswered().unwrap().len(), 2);
    room.say("", true, "Üç teslim", Some(first)).unwrap();
    assert!(room.unread().unwrap() > 0);
    room.read_all().unwrap();
    assert_eq!(room.unread().unwrap(), 0);
    let left = room.unanswered().unwrap();
    assert_eq!((left.len(), left[0].id), (1, second));
    assert_eq!(room.talk(2).unwrap().last().unwrap().text, "Üç teslim");

    let keys = ["a".to_owned(), "b".to_owned()];
    room.tell(&keys[..1]).unwrap();
    assert_eq!(room.untold(&keys).unwrap(), [false, true]);
}

#[test]
fn it_owes_the_business_a_map_and_then_each_step_the_system_does_not_carry() {
    let temp = Temp::new();
    let room = temp.room();
    let step = |key: &str, state, gap: &str| Step {
        key: key.into(),
        title: key.into(),
        how: "Elle".into(),
        state,
        count: Some(2),
        gap: gap.into(),
    };
    let learn = room.duty("").unwrap().unwrap();
    assert_eq!(learn["learn"], true);
    assert_eq!(room.duty("").unwrap(), None);
    // Claude did not finish: the same is owed again.
    room.undone().unwrap();
    assert!(room.duty("").unwrap().is_some());

    let map = [
        step("adim-a", Cover::Covered, ""),
        step("adim-b", Cover::Missing, "Kaydı yok"),
        step("adim-c", Cover::Partial, "Yarısı kağıtta"),
    ];
    assert!(
        room.draw(&[step("adim-a", Cover::Missing, "")], &[], "")
            .is_err()
    );
    let order = |keys: &[&str]| keys.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>();
    // Every step that lacks something has its place in the order, and nothing else.
    assert!(room.draw(&map, &order(&["adim-c"]), "").is_err());
    assert!(
        room.draw(&map, &order(&["adim-c", "adim-b", "adim-a"]), "")
            .is_err()
    );
    room.draw(&map, &order(&["adim-c", "adim-b"]), "").unwrap();
    assert_eq!(room.map().unwrap(), map);
    // What hurts most comes first, wherever it stands in the work, and even when enough waits.
    let other = |n: i64| room.settle(n, "refused", "x", "", None).unwrap();
    let lesser: Vec<i64> = (0..3)
        .map(|_| {
            room.ask("x", "idea", "A", "", &json!({}), None, "waiting")
                .unwrap()
        })
        .collect();
    for id in &lesser {
        assert_eq!(room.duty("").unwrap().unwrap()["check"]["id"], *id);
    }
    assert_eq!(room.duty("").unwrap().unwrap()["close"]["key"], "adim-c");
    assert_eq!(room.duty("").unwrap(), None);
    lesser.into_iter().for_each(other);
    // What already waits for the owner is not taken up again.
    let waits = json!({"step": "adim-b"});
    room.ask("x", "idea", "C", "", &waits, None, "waiting")
        .unwrap();
    assert_eq!(room.duty("").unwrap().unwrap()["check"]["title"], "C");
    assert_eq!(room.duty("").unwrap(), None);
    // Corrected under another title it is still the same idea: it is not looked at for ever.
    let looked = |title: &str| {
        let waiting = room.requests("status='waiting'").unwrap();
        for q in waiting {
            room.settle(q.id, "taken_back", "x", "", None).unwrap();
        }
        room.ask("x", "idea", title, "", &waits, None, "waiting")
            .unwrap();
        room.duty("").unwrap().is_some()
    };
    assert_eq!(["D", "E", "F"].map(looked), [true, true, false]);
    let last = room.requests("status='waiting'").unwrap()[0].id;
    other(last);

    // Enough happened since: the map is held against the records.
    assert!(room.duty("").unwrap().unwrap()["close"].is_object());
    assert!(room.duty("").unwrap().unwrap()["open"].is_array());
    room.pass(49).unwrap();
    assert_eq!(room.duty("").unwrap(), None);
    room.pass(1).unwrap();
    assert_eq!(room.duty("").unwrap().unwrap()["passed"], 50);
    room.undone().unwrap();
    assert_eq!(room.duty("").unwrap().unwrap()["passed"], 50);
    assert_eq!(room.duty("").unwrap(), None);

    // It can see more now, so it looks at the whole again.
    let again = room.duty("dukkan").unwrap().unwrap();
    assert_eq!(
        (again["learn"].clone(), again["again"].clone()),
        (json!(true), json!(true))
    );
    room.draw(
        &[
            map[0].clone(),
            step("adim-b", Cover::Partial, "Dükkânda duruyor"),
        ],
        &order(&["adim-b"]),
        "dukkan",
    )
    .unwrap();
    // What it tried for the step and took back itself is where it goes on from, code and all; the
    // owner's no is not reopened.
    let tried = |status| {
        let code = json!({"key": "takip", "code": "kod", "tests": "", "step": "adim-b"});
        let id = room
            .ask("x", "module", "T", "", &code, None, "waiting")
            .unwrap();
        room.settle(id, status, "x", "geç kaldı", None).unwrap();
        id
    };
    let mine = tried("taken_back");
    tried("refused");
    let close = room.duty("dukkan").unwrap().unwrap();
    assert_eq!(close["close"]["key"], "adim-b");
    assert_eq!(
        close["before"],
        json!([{"id": mine, "step": "adim-b", "module": "takip", "title": "T", "why": "geç kaldı"}])
    );
    assert_eq!(room.read("takip", Some(mine)).unwrap()["code"], "kod");

    // Every step had its turn and one is still open: it looks at what holds them back together,
    // again when what came of it was taken back, but not for ever; a word of the owner opens it anew.
    let whole = || {
        let duty = room.duty("dukkan").unwrap()?;
        Some((duty["open"].clone(), duty["before"][0]["title"].clone()))
    };
    let open = json!([room.map().unwrap()[1]]);
    assert_eq!(whole(), Some((open, json!("T"))));
    assert_eq!(whole(), None);
    room.undone().unwrap();
    for _ in 0..3 {
        assert!(whole().is_some());
        assert_eq!(whole(), None);
        tried("taken_back");
    }
    assert_eq!(whole(), None);
    room.say("Sahip", false, "Şöyle yapıyoruz", None).unwrap();
    assert!(whole().is_some());
}

#[test]
fn a_round_begins_with_what_can_be_read_at_once() {
    let temp = Temp::new();
    let room = temp.room();
    for n in 0..100 {
        room.learn(&format!("konu {n}"), &"ş".repeat(400 + 20 * n))
            .unwrap();
        room.find(
            &format!("bulgu {n}"),
            "hata",
            &"b".repeat(300),
            &"a".repeat(2_000),
            1,
            n as i64,
        )
        .unwrap();
        room.say("", true, &"söz ".repeat(900), None).unwrap();
    }
    let stands = room.stands().unwrap();
    assert!(stands.to_string().chars().count() < 45_000);
    let learned = stands["learned"].as_array().unwrap();
    assert_eq!(learned.len(), 100);
    // The rest are there by name.
    assert!(learned[0]["text"].is_string() && learned[99]["text"].is_null());
    assert_eq!(learned[99]["topic"].as_str().unwrap().find("konu"), Some(0));

    let id = room
        .ask("x", "idea", "A", "", &json!({}), None, "waiting")
        .unwrap();
    assert_eq!(room.faults(id).unwrap(), None);
    room.looked(id, "").unwrap();
    assert_eq!(room.faults(id).unwrap().as_deref(), Some(""));
}

const THINKS: &str = r#"export default {
  title: "Yanıt", about: "Bekleyen işe yanıt hazırlar", place: null, uses: ["jeeta_orders", "claude"],
  migrations: [{ id: "kalip-1", sql: "create table yanit(no integer primary key, metin text)" }],
  functions: {
    hazir: { internal: true, write: true, run(ctx, g) { ctx.run("update yanit set metin=? where no=?", g.ok ? g.result : "olmadı", g.no); } },
    liste: { about: "Hazırlananlar", run: (ctx) => ctx.all("select no, metin from yanit order by no") },
  },
  does: { hazirla: { about: "Bekleyen işe yanıt hazırlatır", run(ctx) {
    for (const no of [...ctx.jeeta.read("jeeta_orders").orders, 4]) {
      if (ctx.one("select 1 from yanit where no=?", no)) continue;
      ctx.insert("insert into yanit(no) values(?)", no);
      ctx.jeeta.write("claude", { is: `${no} için yanıt yaz` }, { module: "kalip", fn: "hazir", with: { no } });
    }
  } } },
};"#;

#[test]
fn a_module_gives_claude_what_code_cannot_do_and_goes_on_with_the_answer() {
    let temp = Temp::new();
    let room = temp.room();
    let me = person(&[]);
    let reach = |tool: &str| match tool {
        "claude" => Some(Reach::Write),
        _ => reach(tool),
    };
    let c = change(&room, Some(THINKS), "export function a(t) { t.ok(true); }");
    let tried = room.attempt(&c, &me, &reach, &jeeta).unwrap();
    assert!(tried.report.ok, "{:?}", tried.report.steps);
    assert_eq!(tried.report.writes, ["claude"]);
    let id = room
        .ask("a", "module", "t", "r", &json!(c), None, "waiting")
        .unwrap();
    room.sample(id, "kalip", &me, &jeeta).unwrap();
    // It is looked at once its first three are answered, with the answers in it.
    let mut done = 0;
    while let Some(job) = room.thinks("true").unwrap() {
        assert_eq!(
            room.duty("").unwrap().map(|d| d["check"].clone()),
            (done == 0).then_some(Value::Null)
        );
        assert_eq!(job["task"], json!(format!("{} için yanıt yaz", done + 1)));
        done += 1;
        let answer = if done == 2 {
            Err("yok".to_owned())
        } else {
            Ok("Yarın".to_owned())
        };
        let told = room.thought(job["id"].as_i64().unwrap(), answer, &me, &jeeta);
        assert!(told.unwrap().is_none());
    }
    assert_eq!(done, 3);
    assert_eq!(room.duty("").unwrap().unwrap()["check"]["id"], id);
    let seen = |copy: &str| {
        let ran = room.preview_run(copy, id, "kalip", "liste", &json!({}), &me, &jeeta);
        ran.unwrap().result
    };
    let expected = json!([{"no": 1, "metin": "Yarın"}, {"no": 2, "metin": "olmadı"}, {"no": 3, "metin": "Yarın"}, {"no": 4, "metin": null}]);
    assert_eq!(
        (seen("look"), seen("preview")),
        (expected.clone(), expected)
    );

    // What a proposal no longer needs is not given, nor its number to anything else.
    room.sample(id, "kalip", &me, &jeeta).unwrap();
    let left = room.thinks("true").unwrap().unwrap()["id"].as_i64();

    // Live, it is given one at a time until it is answered, once.
    room.settle(id, "live", "Sahip", "", None).unwrap();
    room.apply(&tried, "Sahip", "r").unwrap();
    let info = room.version(None).unwrap().manifest[0].clone();
    let ran = room.does("kalip", "hazirla", &me, &jeeta(&info)).unwrap();
    assert_eq!(ran.writes.len(), 4);
    assert_eq!(room.thinks("true").unwrap(), None);
    room.think("Yanıt", &ran.writes[0], None).unwrap();
    let job = room.thinks("true").unwrap().unwrap()["id"]
        .as_i64()
        .unwrap();
    assert!(Some(job) > left);
    assert_eq!(room.thinks("true").unwrap().unwrap()["id"], job);
    let (module, _) = room
        .thought(job, Ok("Bugün".into()), &me, &jeeta)
        .unwrap()
        .unwrap();
    assert_eq!(module, "kalip");
    assert!(
        room.thought(job, Ok("Geç".into()), &me, &jeeta)
            .unwrap()
            .is_none()
    );
    let list = room
        .run("kalip", "liste", &json!({}), &me, &jeeta(&info))
        .unwrap();
    assert_eq!(list.result[0]["metin"], "Bugün");
    for _ in 1..60 {
        room.think("Yanıt", &ran.writes[1], None).unwrap();
    }
    assert!(
        room.think("Yanıt", &ran.writes[1], None)
            .unwrap_err()
            .contains("60")
    );
}
