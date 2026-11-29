//! The edit document (design 2026-11-29 "İçerik üretim stüdyosu" §4, §14.1): its limits and
//! strict parsing, the merge, re-plans and conflicts, proposals, the two layers per command,
//! field-level preconditions, fingerprints per render key and a replayed log.
use std::collections::BTreeMap;

use jt_studio::MaterialId;
use jt_studio::edit::*;
use jt_tenancy::{AgentConnectionId, UserId};
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::macros::datetime;
use uuid::Uuid;

const AT: OffsetDateTime = datetime!(2026-11-29 10:00 UTC);

fn m(n: u128) -> MaterialId {
    MaterialId(Uuid::from_u128(n))
}

fn agent() -> AgentConnectionId {
    AgentConnectionId(Uuid::from_u128(0xa1))
}

fn person() -> UserId {
    UserId(Uuid::from_u128(0xb1))
}

fn by_agent() -> EditActor {
    EditActor::Agent {
        connection_id: agent(),
    }
}

fn by_person() -> EditActor {
    EditActor::Person { user_id: person() }
}

fn id(s: &str) -> ItemId {
    ItemId::new(s)
}

/// Three videos (1–3), three images (10–12), a document (20); 4 is a proxy of 1.
fn area() -> AreaMaterials {
    AreaMaterials::new([
        (m(1), Medium::Video),
        (m(2), Medium::Video),
        (m(3), Medium::Video),
        (m(4), Medium::Video),
        (m(10), Medium::Image),
        (m(11), Medium::Image),
        (m(12), Medium::Image),
        (m(20), Medium::Other),
    ])
}

fn clip(i: &str, material: u128, in_ms: u32, out_ms: u32) -> Item {
    Item {
        id: id(i),
        material_id: Some(m(material)),
        in_ms,
        out_ms,
        label: format!("Clip {i}"),
        frames: BTreeMap::new(),
        candidates: vec![],
        pick: None,
    }
}

fn cue(i: &str, start: u32, end: u32, text: &str) -> Cue {
    Cue {
        id: id(i),
        start_ms: start,
        end_ms: end,
        text: text.into(),
    }
}

fn overlay(i: &str, text: &str) -> Overlay {
    Overlay {
        id: id(i),
        start_ms: 0,
        end_ms: 2000,
        text: text.into(),
        place: Place::Bottom,
        aspects: vec![],
    }
}

/// A video base of three clips (c1, c2, c3), two captions, one overlay and a narration, for
/// 9:16 and 16:9.
fn base() -> EditBase {
    EditBase {
        number: 0,
        by: agent(),
        at: AT,
        run_id: None,
        aspects: vec![Aspect::Tall, Aspect::Wide],
        items: vec![
            clip("c1", 1, 0, 4000),
            clip("c2", 2, 1000, 6000),
            clip("c3", 3, 0, 3000),
        ],
        captions: vec![
            cue("k1", 0, 1500, "First line"),
            cue("k2", 2000, 3500, "Second line"),
        ],
        overlays: vec![overlay("o1", "Opening")],
        voice: Some(Voice {
            text: "A short narration.".into(),
            model_key: Some("voice-model.v2".into()),
        }),
        music: None,
        cover: Some(CoverRef::Frame {
            item: id("c1"),
            at_ms: 500,
        }),
    }
}

/// A video document after its first plan.
fn video() -> EditDocument {
    let mut doc = EditDocument::new(StudioKind::Video);
    doc.plan(base(), 0, &area()).expect("the first plan");
    doc
}

fn live(doc: &EditDocument) -> Vec<String> {
    doc.merged(&area())
        .items
        .iter()
        .map(|i| i.id.0.clone())
        .collect()
}

/// `doc`'s merged view of `field` of `target`.
fn seen(doc: &EditDocument, target: &Target, field: Field) -> Value {
    doc.merged(&area()).value(target, field)
}

fn trim(doc: &EditDocument, item: &str, in_ms: Option<u32>, out_ms: Option<u32>) -> Command {
    let i = doc.merged(&area()).item(&id(item)).cloned().unwrap();
    Command::Trim {
        item: id(item),
        in_ms,
        out_ms,
        expect: Some(json!({"in_ms": i.in_ms, "out_ms": i.out_ms})),
    }
}

fn person_does(doc: &mut EditDocument, commands: Vec<Command>) -> Written {
    let rev = doc.revision;
    doc.apply(&by_person(), AT, rev, commands, &area())
        .expect("the person's commands")
}

fn person_trim(
    doc: &mut EditDocument,
    item: &str,
    in_ms: Option<u32>,
    out_ms: Option<u32>,
) -> Written {
    let c = trim(doc, item, in_ms, out_ms);
    person_does(doc, vec![c])
}
fn agent_does(doc: &mut EditDocument, commands: Vec<Command>) -> Result<Written, EditRefusal> {
    let rev = doc.revision;
    doc.apply(&by_agent(), AT, rev, commands, &area())
}

fn invalid(r: Result<Written, EditRefusal>) -> (String, Option<usize>, &'static str) {
    match r {
        Err(EditRefusal::Invalid {
            field,
            index,
            reason,
        }) => (field, index, reason),
        other => panic!("expected VALIDATION, got {other:?}"),
    }
}

fn conflict_reason(r: Result<Written, EditRefusal>) -> &'static str {
    match r {
        Err(EditRefusal::Conflict(c)) => c.reason(),
        other => panic!("expected CONFLICT, got {other:?}"),
    }
}

fn plan(doc: &mut EditDocument, b: EditBase) -> Result<Written, EditRefusal> {
    let n = doc.base_number();
    doc.plan(b, n, &area())
}

// ---------------------------------------------------------------------------------------------
// Vocabulary, parsing and limits
// ---------------------------------------------------------------------------------------------

#[test]
fn the_vocabulary_reads_and_writes_its_keys() {
    for a in Aspect::ALL {
        assert_eq!(Aspect::parse(a.key()), Some(*a));
        assert_eq!(serde_json::to_value(a).unwrap(), json!(a.key()));
    }
    assert_eq!(
        Aspect::ALL.iter().map(|a| a.key()).collect::<Vec<_>>(),
        ["9x16", "16x9", "1x1", "4x5"]
    );
    assert_eq!(Aspect::Portrait.ratio(), (4, 5));
    assert_eq!(JobKind::ALL.len(), 7);
    assert_eq!(StudioMode::default(), StudioMode::Auto);
    // Every job kind attaches to some node (§9.1); the model and publish nodes take none.
    for k in JobKind::ALL {
        assert!(
            NodeKey::ALL.iter().any(|n| n.job_kinds().contains(k)),
            "{k:?}"
        );
    }
    assert!(NodeKey::Model.job_kinds().is_empty());
    for f in [
        Field::InMs,
        Field::After,
        Field::Frame(Aspect::Wide),
        Field::Insert,
    ] {
        assert_eq!(Field::parse(&f.key()), Some(f));
    }
    assert_eq!(Field::Frame(Aspect::Wide).key(), "frame.16x9");
    assert!(Field::parse("frame.2x3").is_none());
    assert!(valid_model_key("org/model-name:v1.2@latest+fast"));
    assert!(!valid_model_key(""));
    assert!(!valid_model_key("a key"));
    assert!(!valid_model_key(&"k".repeat(81)));
    assert!(id("c-1_x").valid());
    for bad in ["", "C1", "c 1", &"c".repeat(33)] {
        assert!(!id(bad).valid(), "{bad}");
    }
    assert_eq!(
        serde_json::to_value(Target::Item(id("c2"))).unwrap(),
        json!({"kind": "item", "id": "c2"})
    );
    assert_eq!(
        serde_json::to_value(Target::Voice).unwrap(),
        json!({"kind": "voice"})
    );
}

/// Commands, which persons and agents write, refuse what they do not know.
#[test]
fn commands_parse_strictly() {
    let ok: Command =
        serde_json::from_value(json!({"op": "trim", "item": "c2", "in_ms": 1200})).unwrap();
    assert_eq!(ok.op(), "trim");
    for bad in [
        json!({"op": "trim", "item": "c2", "in_ms": 1200, "speed": 2}),
        json!({"op": "slow_down", "item": "c2"}),
        json!({"op": "trim", "item": "c2", "in_ms": -1}),
        json!({"op": "trim", "item": "c2", "in_ms": 4_294_967_296_u64}),
        json!({"op": "frame_set", "item": "c2", "aspect": "2x3",
               "crop": {"x": 0, "y": 0, "w": 500, "h": 500}}),
        json!({"op": "lock", "target": {"kind": "item", "id": "c2"}, "field": "speed"}),
        json!({"op": "lock", "target": {"kind": "scene", "id": "c2"}, "field": "in_ms"}),
        json!({"op": "lock", "target": {"kind": "item", "id": "c2", "x": 1}, "field": "in_ms"}),
        json!({"op": "trim", "item": 7}),
    ] {
        assert!(
            serde_json::from_value::<Command>(bad.clone()).is_err(),
            "{bad}"
        );
    }
    // `expect: null` is what the caller saw of a field with no value: kept, and written back.
    let first = json!({"op": "move", "item": "c1", "after": null, "expect": null});
    let mv: Command = serde_json::from_value(first.clone()).unwrap();
    assert_eq!(
        mv,
        Command::Move {
            item: id("c1"),
            after: None,
            expect: Some(Value::Null),
        }
    );
    assert_eq!(serde_json::to_value(&mv).unwrap(), first);
    let unsaid: Command = serde_json::from_value(json!({"op": "remove", "item": "c1"})).unwrap();
    assert_eq!(
        unsaid,
        Command::Remove {
            item: id("c1"),
            expect: None,
        }
    );
    // The conflict commands name their override as `override`.
    let keep: Command =
        serde_json::from_value(json!({"op": "conflict_keep", "override": "o3.0"})).unwrap();
    assert_eq!(
        keep,
        Command::ConflictKeep {
            override_id: "o3.0".into()
        }
    );
    // A plan is the log's, never a command of a call.
    let mut doc = video();
    let plan_op = Command::Plan {
        base: Box::new(base()),
    };
    assert_eq!(
        invalid(agent_does(&mut doc, vec![plan_op])),
        ("commands.op".into(), Some(0), "invalid")
    );
}

#[test]
fn a_plan_keeps_every_limit() {
    let refuse = |change: &dyn Fn(&mut EditBase)| {
        let mut b = base();
        change(&mut b);
        let mut doc = EditDocument::new(StudioKind::Video);
        doc.plan(b, 0, &area()).map(|_| ())
    };
    let v = |field: &str, index: Option<usize>, reason: &'static str| {
        Err(EditRefusal::Invalid {
            field: field.into(),
            index,
            reason,
        })
    };
    let c = |c: EditConflict| Err(EditRefusal::Conflict(c));
    type Change = Box<dyn Fn(&mut EditBase)>;
    let cases: Vec<(&str, Change, Result<(), EditRefusal>)> = vec![
        (
            "no aspect",
            Box::new(|b| b.aspects.clear()),
            v("aspects", None, "too_few"),
        ),
        (
            "five aspects",
            Box::new(|b| {
                b.aspects = vec![
                    Aspect::Tall,
                    Aspect::Wide,
                    Aspect::Square,
                    Aspect::Portrait,
                    Aspect::Tall,
                ]
            }),
            v("aspects", None, "too_many"),
        ),
        (
            "an aspect twice",
            Box::new(|b| b.aspects = vec![Aspect::Tall, Aspect::Tall]),
            v("aspects", Some(1), "duplicate"),
        ),
        (
            "201 clips",
            Box::new(|b| {
                b.items = (0..201)
                    .map(|n| clip(&format!("c{n}"), 1, 0, 1000))
                    .collect()
            }),
            v("items", None, "too_many"),
        ),
        (
            "an id twice",
            Box::new(|b| b.items[2].id = id("c1")),
            v("items.id", Some(2), "duplicate"),
        ),
        (
            "an id of capitals",
            Box::new(|b| b.items[1].id = id("C2")),
            v("items.id", Some(1), "invalid"),
        ),
        (
            "a label of 81",
            Box::new(|b| b.items[0].label = "x".repeat(81)),
            v("items.label", Some(0), "too_long"),
        ),
        (
            "a tab in a label",
            Box::new(|b| b.items[0].label = "a\tb".into()),
            v("items.label", Some(0), "control_character"),
        ),
        (
            "a clip of 99 ms",
            Box::new(|b| b.items[1].out_ms = b.items[1].in_ms + 99),
            v("items.out_ms", Some(1), "too_short"),
        ),
        (
            "a clip with no source",
            Box::new(|b| b.items[1].material_id = None),
            v("items.material_id", Some(1), "required"),
        ),
        (
            "a material not the area's",
            Box::new(|b| b.items[1].material_id = Some(m(99))),
            c(EditConflict::MaterialNotInArea { index: Some(1) }),
        ),
        (
            "a document as a clip",
            Box::new(|b| b.items[1].material_id = Some(m(20))),
            v("items.material_id", Some(1), "not_media"),
        ),
        (
            "a bad crop",
            Box::new(|b| {
                b.items[0].frames.insert(
                    Aspect::Tall,
                    Crop {
                        x: 980,
                        y: 0,
                        w: 49,
                        h: 1000,
                    },
                );
            }),
            v("items.frames", Some(0), "invalid"),
        ),
        (
            "a caption of two line feeds",
            Box::new(|b| b.captions[0].text = "a\nb\nc".into()),
            v("captions.text", Some(0), "control_character"),
        ),
        (
            "a caption of 201",
            Box::new(|b| b.captions[1].text = "x".repeat(201)),
            v("captions.text", Some(1), "too_long"),
        ),
        (
            "a caption that ends before it starts",
            Box::new(|b| b.captions[1].end_ms = 1000),
            v("captions.end_ms", Some(1), "invalid"),
        ),
        (
            "1001 captions",
            Box::new(|b| {
                b.captions = (0..1001)
                    .map(|n| cue(&format!("k{n}"), n, n + 1, "x"))
                    .collect()
            }),
            v("captions", None, "too_many"),
        ),
        (
            "an overlay of 121",
            Box::new(|b| b.overlays[0].text = "x".repeat(121)),
            v("overlays.text", Some(0), "too_long"),
        ),
        (
            "31 overlays",
            Box::new(|b| b.overlays = (0..31).map(|n| overlay(&format!("o{n}"), "x")).collect()),
            v("overlays", None, "too_many"),
        ),
        (
            "a narration of 5001",
            Box::new(|b| b.voice.as_mut().unwrap().text = "x".repeat(5001)),
            v("voice.text", None, "too_long"),
        ),
        (
            "a narration's bad model key",
            Box::new(|b| b.voice.as_mut().unwrap().model_key = Some("a key".into())),
            v("voice.model_key", None, "invalid"),
        ),
        (
            "a cover of a clip it has not",
            Box::new(|b| {
                b.cover = Some(CoverRef::Frame {
                    item: id("c9"),
                    at_ms: 0,
                })
            }),
            v("cover", None, "unknown"),
        ),
        (
            "over ten minutes",
            Box::new(|b| {
                b.items = (0..101)
                    .map(|n| clip(&format!("c{n}"), 1, 0, 6000))
                    .collect();
                b.cover = None;
            }),
            v("duration_ms", None, "out_of_range"),
        ),
        (
            "no clip at all",
            Box::new(|b| {
                b.items.clear();
                b.cover = None;
            }),
            v("duration_ms", None, "out_of_range"),
        ),
        (
            "past 128 KiB",
            Box::new(|b| {
                b.captions = (0..1000)
                    .map(|n| cue(&format!("k{n}"), n, n + 1, &"x".repeat(150)))
                    .collect()
            }),
            v("edit", None, "edit_too_large"),
        ),
    ];
    for (what, change, expected) in cases {
        assert_eq!(refuse(&*change), expected, "{what}");
    }
    // A proxy is never a clip; a clip past its source's known end is refused.
    let mut doc = EditDocument::new(StudioKind::Video);
    doc.proxies.insert(m(1), m(4));
    doc.sources.insert(
        m(2),
        SourceFacts {
            duration_ms: Some(5500),
            ..SourceFacts::default()
        },
    );
    let mut b = base();
    b.items[0].material_id = Some(m(4));
    assert_eq!(
        doc.plan(b, 0, &area()).map(|_| ()),
        c(EditConflict::ProxyNotAnItem { index: Some(0) })
    );
    assert_eq!(
        doc.plan(base(), 0, &area()).map(|_| ()),
        v("items.out_ms", Some(1), "clip_out_of_range")
    );
    // A photo production takes 1–10 images of 1–8 candidates, and no caption or narration.
    let photo = |change: &dyn Fn(&mut EditBase)| {
        let mut b = photo_base();
        change(&mut b);
        EditDocument::new(StudioKind::Photo)
            .plan(b, 0, &area())
            .map(|_| ())
    };
    assert_eq!(photo(&|_| {}), Ok(()));
    assert_eq!(
        photo(&|b| b.items = (0..11).map(|n| image(&format!("p{n}"), 10)).collect()),
        v("items", None, "too_many")
    );
    assert_eq!(
        photo(&|b| {
            b.items[0].candidates = (0..9)
                .map(|n| Candidate {
                    id: id(&format!("x{n}")),
                    material_id: m(10),
                    kind: CandidateKind::Original,
                    run_id: None,
                })
                .collect()
        }),
        v("items.candidates", Some(0), "too_many")
    );
    assert_eq!(
        photo(&|b| b.items[0].candidates[0].material_id = m(1)),
        v("items.candidates", Some(0), "not_media")
    );
    assert_eq!(
        photo(&|b| b.captions = vec![cue("k1", 0, 1, "x")]),
        v("captions", Some(0), "not_for_kind")
    );
    // Plans per document, and the base a plan replaces.
    let mut doc = video();
    assert_eq!(
        conflict_reason(doc.plan(base(), 0, &area())),
        "edit_base_changed"
    );
    doc.plans = MAX_PLANS;
    assert_eq!(conflict_reason(plan(&mut doc, base())), "too_many_plans");
}

fn image(i: &str, material: u128) -> Item {
    Item {
        id: id(i),
        material_id: None,
        in_ms: 0,
        out_ms: 0,
        label: String::new(),
        frames: BTreeMap::new(),
        candidates: vec![
            Candidate {
                id: id("orig"),
                material_id: m(material),
                kind: CandidateKind::Original,
                run_id: None,
            },
            Candidate {
                id: id("fix"),
                material_id: m(material + 1),
                kind: CandidateKind::Corrected,
                run_id: None,
            },
        ],
        pick: Some(id("orig")),
    }
}

/// A carousel of two images (p1, p2) for 1:1 and 4:5.
fn photo_base() -> EditBase {
    EditBase {
        number: 0,
        by: agent(),
        at: AT,
        run_id: None,
        aspects: vec![Aspect::Square, Aspect::Portrait],
        items: vec![image("p1", 10), image("p2", 11)],
        captions: vec![],
        overlays: vec![],
        voice: None,
        music: None,
        cover: None,
    }
}

fn photo() -> EditDocument {
    let mut doc = EditDocument::new(StudioKind::Photo);
    doc.plan(photo_base(), 0, &area()).expect("the photo plan");
    doc
}

/// The stored document reads tolerantly: a field a later release added is kept and written
/// back; one without serializes exactly its known fields; a kept field never shadows a known one.
#[test]
fn the_stored_document_keeps_what_it_does_not_know() {
    let doc = video();
    let v = serde_json::to_value(&doc).unwrap();
    let keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    let mut known = EDIT_FIELDS.to_vec();
    known.sort();
    assert_eq!(keys, known);
    let mut later = v.clone();
    later["added_later"] = json!({"kept": [1, 2]});
    later["base"]["added_in_base"] = json!(true);
    let read: EditDocument = serde_json::from_value(later.clone()).unwrap();
    assert_eq!(read.unknown["added_later"], json!({"kept": [1, 2]}));
    let back = serde_json::to_value(&read).unwrap();
    assert_eq!(back["added_later"], later["added_later"]);
    assert_eq!(read.merged(&area()), doc.merged(&area()));
    // Missing optional fields read as their defaults.
    let bare: EditDocument =
        serde_json::from_value(json!({"schema": 1, "kind": "photo", "revision": 0})).unwrap();
    assert_eq!(bare, EditDocument::new(StudioKind::Photo));
    let mut shadow = read.clone();
    shadow.unknown.insert("revision".into(), json!(9));
    assert!(shadow.validate(&area()).is_err());
    // A known field of the wrong type is refused.
    let mut wrong = v.clone();
    wrong["revision"] = json!("one");
    assert!(serde_json::from_value::<EditDocument>(wrong).is_err());
}

// ---------------------------------------------------------------------------------------------
// The merge
// ---------------------------------------------------------------------------------------------

/// Each override field over the base, one at a time (§4.3).
#[test]
fn each_override_field_merges_over_the_base() {
    let crop = Crop {
        x: 100,
        y: 0,
        w: 562,
        h: 1000,
    };
    type Check = Box<dyn Fn(&Merged)>;
    type Make = Box<dyn Fn(&EditDocument) -> Command>;
    let cases: Vec<(&str, Make, Check)> = vec![
        (
            "in_ms",
            Box::new(|d| trim(d, "c2", Some(2000), None)),
            Box::new(|v| assert_eq!(v.item(&id("c2")).unwrap().in_ms, 2000)),
        ),
        (
            "out_ms",
            Box::new(|d| trim(d, "c2", None, Some(4000))),
            Box::new(|v| {
                assert_eq!(v.item(&id("c2")).unwrap().out_ms, 4000);
                assert_eq!(v.duration_ms, 4000 + 3000 + 3000);
            }),
        ),
        (
            "after: first",
            Box::new(|d| Command::Move {
                item: id("c3"),
                after: None,
                expect: Some(seen(d, &Target::Item(id("c3")), Field::After)),
            }),
            Box::new(|v| {
                let order: Vec<&str> = v.items.iter().map(|i| i.id.as_str()).collect();
                assert_eq!(order, ["c3", "c1", "c2"]);
            }),
        ),
        (
            "after: another",
            Box::new(|_| Command::Move {
                item: id("c1"),
                after: Some(id("c2")),
                expect: Some(Value::Null),
            }),
            Box::new(|v| {
                let order: Vec<&str> = v.items.iter().map(|i| i.id.as_str()).collect();
                assert_eq!(order, ["c2", "c1", "c3"]);
            }),
        ),
        (
            "removed",
            Box::new(|_| Command::Remove {
                item: id("c2"),
                expect: Some(json!(false)),
            }),
            Box::new(|v| {
                assert!(v.item(&id("c2")).is_none());
                assert_eq!(v.removed.len(), 1);
                assert_eq!(v.duration_ms, 7000);
            }),
        ),
        (
            "material",
            Box::new(|d| Command::Replace {
                item: id("c2"),
                material_id: Some(m(3)),
                in_ms: Some(500),
                out_ms: None,
                candidate: None,
                expect: Some(seen(d, &Target::Item(id("c2")), Field::Material)),
            }),
            Box::new(|v| {
                let c2 = v.item(&id("c2")).unwrap();
                assert_eq!(
                    (c2.material_id, c2.in_ms, c2.out_ms),
                    (Some(m(3)), 500, 5500)
                );
            }),
        ),
        (
            "frame",
            Box::new(move |_| Command::FrameSet {
                item: id("c1"),
                aspect: Aspect::Tall,
                crop,
                expect: Some(Value::Null),
            }),
            Box::new(move |v| assert_eq!(v.item(&id("c1")).unwrap().frames[&Aspect::Tall], crop)),
        ),
        (
            "a caption's text",
            Box::new(|_| Command::CaptionEdit {
                target: Target::Cue(id("k2")),
                text: "Line two\nby hand".into(),
                expect: Some(json!("Second line")),
            }),
            Box::new(|v| assert_eq!(v.captions[1].text, "Line two\nby hand")),
        ),
        (
            "an overlay's text",
            Box::new(|_| Command::CaptionEdit {
                target: Target::Overlay(id("o1")),
                text: "Hello".into(),
                expect: Some(json!("Opening")),
            }),
            Box::new(|v| assert_eq!(v.overlays[0].text, "Hello")),
        ),
        (
            "the narration's text",
            Box::new(|_| Command::CaptionEdit {
                target: Target::Voice,
                text: "Another narration.".into(),
                expect: Some(json!("A short narration.")),
            }),
            Box::new(|v| {
                let voice = v.voice.as_ref().unwrap();
                assert_eq!(voice.text, "Another narration.");
                assert_eq!(voice.model_key.as_deref(), Some("voice-model.v2"));
            }),
        ),
        (
            "the cover",
            Box::new(|d| Command::CoverSet {
                cover: CoverRef::Still { material_id: m(10) },
                expect: Some(seen(d, &Target::Cover, Field::Cover)),
            }),
            Box::new(|v| assert_eq!(v.cover, Some(CoverRef::Still { material_id: m(10) }))),
        ),
    ];
    for (what, command, check) in cases {
        let mut doc = video();
        let c = command(&doc);
        let w = person_does(&mut doc, vec![c]);
        check(&w.merged);
        check(&doc.merged(&area()));
        assert_eq!(doc.overrides.len(), 1, "{what}");
        assert_eq!(doc.overrides[0].by, person(), "{what}");
        // The base is the agent's and stays as it was.
        assert_eq!(doc.base, video().base, "{what}");
    }
}

/// Removal and restore; an `insert` after its neighbour (else last); an erased material drops
/// its item into `missing`.
#[test]
fn removal_restore_insert_and_an_erased_material() {
    let mut doc = video();
    person_does(
        &mut doc,
        vec![Command::Remove {
            item: id("c2"),
            expect: Some(json!(false)),
        }],
    );
    assert_eq!(live(&doc), ["c1", "c3"]);
    person_does(&mut doc, vec![Command::Restore { item: id("c2") }]);
    assert_eq!(live(&doc), ["c1", "c2", "c3"]);
    assert!(doc.overrides.is_empty());
    assert_eq!(
        invalid(doc.apply(
            &by_person(),
            AT,
            doc.revision,
            vec![Command::Restore { item: id("c2") }],
            &area()
        )),
        ("commands.item".into(), Some(0), "not_removed")
    );
    // A kept clip comes back at the end; the area losing a source drops its clip as missing.
    person_trim(&mut doc, "c2", Some(1500), None);
    let mut b = base();
    b.items.remove(1);
    plan(&mut doc, b).unwrap();
    assert_eq!(live(&doc), ["c1", "c3"]);
    let (o, _) = doc.conflicts()[0];
    let keep = Command::ConflictKeep {
        override_id: o.id.clone(),
    };
    person_does(&mut doc, vec![keep]);
    assert_eq!(live(&doc), ["c1", "c3", "c2"]);
    assert_eq!(doc.merged(&area()).item(&id("c2")).unwrap().in_ms, 1500);
    let without_3 = AreaMaterials::new(area().media.into_iter().filter(|(k, _)| *k != m(3)));
    let merged = doc.merged(&without_3);
    assert_eq!(merged.missing, [id("c3")]);
    assert_eq!(
        merged
            .items
            .iter()
            .map(|i| i.id.as_str())
            .collect::<Vec<_>>(),
        ["c1", "c2"]
    );
    // A missing clip is not this write's: the person can still trim another.
    let rev = doc.revision;
    doc.apply(
        &by_person(),
        AT,
        rev,
        vec![trim(&doc, "c1", Some(100), None)],
        &without_3,
    )
    .expect("a write beside a missing clip");
}

/// A re-plan keeps every override: the person's values over the agent's new ones, listed as
/// locked hits.
#[test]
fn a_replan_reapplies_every_override() {
    let mut doc = video();
    let trim_c2 = trim(&doc, "c2", Some(2500), None);
    person_does(
        &mut doc,
        vec![
            trim_c2,
            Command::Move {
                item: id("c3"),
                after: None,
                expect: Some(json!("c2")),
            },
            Command::CaptionEdit {
                target: Target::Cue(id("k1")),
                text: "Mine".into(),
                expect: Some(json!("First line")),
            },
        ],
    );
    let before = doc.merged(&area());
    let mut b = base();
    b.items[1].in_ms = 1200;
    b.items[1].label = "A new label".into();
    b.captions[0].text = "The agent's".into();
    b.captions[1].text = "Changed by the agent".into();
    let w = plan(&mut doc, b).unwrap();
    assert!(w.conflicts.is_empty());
    let after = doc.merged(&area());
    assert_eq!(after.item(&id("c2")).unwrap().in_ms, 2500);
    assert_eq!(after.item(&id("c2")).unwrap().label, "A new label");
    assert_eq!(after.items[0].id, id("c3"));
    assert_eq!(after.captions[0].text, "Mine");
    assert_eq!(after.captions[1].text, "Changed by the agent");
    assert_ne!(before, after);
    let hits: Vec<(Target, Field, Value, Value)> = w
        .locked_hits
        .iter()
        .map(|h| (h.target.clone(), h.field, h.base.clone(), h.person.clone()))
        .collect();
    assert_eq!(
        hits,
        [
            (
                Target::Item(id("c2")),
                Field::InMs,
                json!(1200),
                json!(2500)
            ),
            (
                Target::Item(id("c3")),
                Field::After,
                json!("c2"),
                Value::Null
            ),
            (
                Target::Cue(id("k1")),
                Field::Text,
                json!("The agent's"),
                json!("Mine")
            ),
        ]
    );
    assert_eq!(doc.base_number(), 2);
    assert_eq!(doc.plans, 2);
}

// ---------------------------------------------------------------------------------------------
// Conflicts
// ---------------------------------------------------------------------------------------------

/// Each cause: a clip, a caption or an overlay the new base lacks, and a lost anchor. Each is
/// kept or dropped by the person, never dropped by the server, and ignored while it stands.
#[test]
fn each_conflict_cause_is_kept_or_dropped() {
    let mut doc = video();
    let trim_c2 = trim(&doc, "c2", None, Some(5000));
    person_does(
        &mut doc,
        vec![
            trim_c2,
            Command::CaptionEdit {
                target: Target::Cue(id("k2")),
                text: "Kept line".into(),
                expect: Some(json!("Second line")),
            },
            Command::CaptionEdit {
                target: Target::Overlay(id("o1")),
                text: "Kept overlay".into(),
                expect: Some(json!("Opening")),
            },
            Command::Move {
                item: id("c3"),
                after: Some(id("c1")),
                expect: Some(json!("c2")),
            },
        ],
    );
    assert_eq!(live(&doc), ["c1", "c3", "c2"]);
    let mut b = base();
    b.items.retain(|i| i.id != id("c2"));
    b.items.push(clip("c4", 1, 5000, 9000));
    b.captions.truncate(1);
    b.overlays.clear();
    // c3 placed after c1: drop c1 too, so c3's anchor is gone.
    b.items.retain(|i| i.id != id("c1"));
    b.cover = None;
    let w = plan(&mut doc, b).unwrap();
    let mut causes: Vec<ConflictCause> = w.conflicts.iter().map(|(_, c)| *c).collect();
    causes.sort();
    assert_eq!(
        causes,
        [
            ConflictCause::Item,
            ConflictCause::Cue,
            ConflictCause::Overlay,
            ConflictCause::Anchor
        ]
    );
    assert_eq!(doc.overrides.len(), 4, "the server never drops one");
    assert!(
        doc.overrides
            .iter()
            .all(|o| o.state == OverrideState::Conflict)
    );
    let merged = doc.merged(&area());
    assert_eq!(live(&doc), ["c3", "c4"]);
    assert!(merged.captions.iter().all(|c| c.text != "Kept line"));
    // The person keeps the clip, the caption and the anchor, and drops the overlay.
    let of = |cause: ConflictCause, doc: &EditDocument| {
        doc.conflicts()
            .into_iter()
            .find(|(_, c)| *c == cause)
            .map(|(o, _)| o.id.clone())
            .unwrap()
    };
    let keep = |cause, doc: &EditDocument| Command::ConflictKeep {
        override_id: of(cause, doc),
    };
    let commands = vec![
        keep(ConflictCause::Item, &doc),
        keep(ConflictCause::Cue, &doc),
        keep(ConflictCause::Anchor, &doc),
        Command::ConflictDrop {
            override_id: of(ConflictCause::Overlay, &doc),
        },
    ];
    person_does(&mut doc, commands);
    assert!(doc.conflicts().is_empty());
    let merged = doc.merged(&area());
    // The clip at the end with the person's trim; c3 at the end too (after the last there was).
    let c2 = merged.item(&id("c2")).unwrap();
    assert_eq!((c2.in_ms, c2.out_ms), (1000, 5000));
    assert!(merged.captions.iter().any(|c| c.text == "Kept line"));
    assert!(merged.overlays.is_empty());
    assert_eq!(live(&doc), ["c4", "c2", "c3"]);
    // Neither command is an agent's.
    let mut b = base();
    b.items.retain(|i| i.id == id("c3"));
    b.cover = None;
    plan(&mut doc, b).unwrap();
    for c in [
        Command::ConflictKeep {
            override_id: "o1.0".into(),
        },
        Command::ConflictDrop {
            override_id: "o1.0".into(),
        },
    ] {
        assert_eq!(
            agent_does(&mut doc, vec![c]),
            Err(EditRefusal::Forbidden("human_required"))
        );
    }
    // Keeping what holds is refused.
    let held = doc
        .overrides
        .iter()
        .find(|o| o.state == OverrideState::Applied)
        .map(|o| o.id.clone())
        .unwrap();
    assert_eq!(
        invalid(doc.apply(
            &by_person(),
            AT,
            doc.revision,
            vec![Command::ConflictKeep { override_id: held }],
            &area()
        )),
        ("commands.override".into(), Some(0), "not_in_conflict")
    );
}

/// Every override has its own id, a trim of both ends too, so the person can keep or drop each
/// conflict on its own.
#[test]
fn every_override_has_its_own_id() {
    let mut doc = video();
    person_trim(&mut doc, "c2", Some(1500), Some(5500));
    person_trim(&mut doc, "c3", Some(100), None);
    let ids: Vec<&str> = doc.overrides.iter().map(|o| o.id.as_str()).collect();
    assert_eq!(ids, ["o2.0", "o2.0.1", "o3.0"]);
    let mut b = base();
    b.items.remove(1);
    plan(&mut doc, b).unwrap();
    assert_eq!(doc.conflicts().len(), 2);
    let first = doc.conflicts()[0].0.id.clone();
    person_does(&mut doc, vec![Command::ConflictDrop { override_id: first }]);
    // The other end's conflict stands on its own until the person decides it.
    assert_eq!(doc.conflicts().len(), 1);
    assert_eq!(doc.conflicts()[0].0.field, Field::OutMs);
}

/// A conflict whose target comes back in a later plan holds again by itself.
#[test]
fn a_conflict_whose_target_returns_holds_again() {
    let mut doc = video();
    person_trim(&mut doc, "c2", Some(1800), None);
    let mut b = base();
    b.items.remove(1);
    plan(&mut doc, b).unwrap();
    assert_eq!(doc.conflicts().len(), 1);
    plan(&mut doc, base()).unwrap();
    assert!(doc.conflicts().is_empty());
    assert_eq!(doc.merged(&area()).item(&id("c2")).unwrap().in_ms, 1800);
}

// ---------------------------------------------------------------------------------------------
// Proposals
// ---------------------------------------------------------------------------------------------

#[test]
fn proposals_are_for_locked_fields_only() {
    let mut doc = video();
    let propose = |field: Field, value: Value| Command::Propose {
        target: Target::Item(id("c2")),
        field,
        value,
        reason: "The hand-off is smoother a beat later.".into(),
    };
    assert_eq!(
        conflict_reason(agent_does(
            &mut doc,
            vec![propose(Field::InMs, json!(1300))]
        )),
        "field_not_locked"
    );
    person_trim(&mut doc, "c2", Some(2000), None);
    let w = agent_does(&mut doc, vec![propose(Field::InMs, json!(1300))]).unwrap();
    assert_eq!(doc.proposals.len(), 1);
    // A proposal changes nothing the person sees, and moves no base number.
    assert_eq!(doc.merged(&area()).item(&id("c2")).unwrap().in_ms, 2000);
    assert!(w.moved.is_empty());
    assert_eq!(doc.base_number(), 1);
    // A value the field cannot hold is refused.
    assert_eq!(
        invalid(agent_does(
            &mut doc,
            vec![propose(Field::InMs, json!(5950))]
        )),
        ("commands.out_ms".into(), Some(0), "too_short")
    );
    // A person does not propose; an agent does not accept.
    assert_eq!(
        doc.apply(
            &by_person(),
            AT,
            doc.revision,
            vec![propose(Field::InMs, json!(1))],
            &area()
        ),
        Err(EditRefusal::Forbidden("agent_required"))
    );
    let p = doc.proposals[0].id.clone();
    assert_eq!(
        agent_does(
            &mut doc,
            vec![Command::ProposalAccept {
                proposal: p.clone()
            }]
        ),
        Err(EditRefusal::Forbidden("human_required"))
    );
    // Accepted: the override takes the proposal's value, still the person's and locked.
    person_does(&mut doc, vec![Command::ProposalAccept { proposal: p }]);
    assert!(doc.proposals.is_empty());
    let o = doc
        .locked(&Target::Item(id("c2")), Field::InMs)
        .unwrap()
        .clone();
    assert_eq!((o.value, o.by), (json!(1300), person()));
    // Dismissed.
    agent_does(&mut doc, vec![propose(Field::InMs, json!(1400))]).unwrap();
    let p = doc.proposals[0].id.clone();
    person_does(&mut doc, vec![Command::ProposalDismiss { proposal: p }]);
    assert!(doc.proposals.is_empty());
    assert_eq!(doc.merged(&area()).item(&id("c2")).unwrap().in_ms, 1300);
    // Superseded: its lock went.
    agent_does(&mut doc, vec![propose(Field::InMs, json!(1500))]).unwrap();
    let unlock = Command::Unlock {
        target: Target::Item(id("c2")),
        field: Field::InMs,
    };
    let w = person_does(&mut doc, vec![unlock]);
    assert_eq!(w.superseded.len(), 1);
    assert!(doc.proposals.is_empty());
    assert_eq!(doc.merged(&area()).item(&id("c2")).unwrap().in_ms, 1000);
}

#[test]
fn twenty_proposals_at_most_stay_open() {
    let mut doc = video();
    // Seventeen locks: in, out, place and source of the three clips, the two captions, the
    // overlay, the narration and the cover.
    let mut locks = Vec::new();
    for c in ["c1", "c2", "c3"] {
        for f in [Field::InMs, Field::OutMs, Field::After, Field::Material] {
            locks.push((Target::Item(id(c)), f));
        }
    }
    locks.push((Target::Cue(id("k1")), Field::Text));
    locks.push((Target::Cue(id("k2")), Field::Text));
    locks.push((Target::Overlay(id("o1")), Field::Text));
    locks.push((Target::Voice, Field::Text));
    locks.push((Target::Cover, Field::Cover));
    let shown = doc.merged(&area());
    let commands = locks
        .iter()
        .map(|(t, f)| Command::Lock {
            target: t.clone(),
            field: *f,
            expect: Some(shown.value(t, *f)),
        })
        .collect();
    let w = person_does(&mut doc, commands);
    assert_eq!(doc.overrides.len(), 17);
    assert!(w.moved.is_empty(), "a lock changes no value");
    let proposals: Vec<Command> = locks
        .iter()
        .map(|(t, f)| Command::Propose {
            target: t.clone(),
            field: *f,
            value: seen(&doc, t, *f),
            reason: "Again".into(),
        })
        .collect();
    agent_does(&mut doc, proposals).unwrap();
    assert_eq!(doc.proposals.len(), 17);
    // One per field: proposing again replaces it.
    let again = Command::Propose {
        target: Target::Voice,
        field: Field::Text,
        value: json!("Read it slower."),
        reason: "Pace".into(),
    };
    agent_does(&mut doc, vec![again]).unwrap();
    assert_eq!(doc.proposals.len(), 17);
    // Four more locks (crops), then the twenty-first open proposal is refused.
    let crop = |item: &str, aspect: Aspect| Command::FrameSet {
        item: id(item),
        aspect,
        crop: Crop {
            x: 0,
            y: 0,
            w: 600,
            h: 1000,
        },
        expect: Some(Value::Null),
    };
    person_does(
        &mut doc,
        vec![
            crop("c1", Aspect::Tall),
            crop("c1", Aspect::Wide),
            crop("c2", Aspect::Tall),
            crop("c2", Aspect::Wide),
        ],
    );
    let frame = |item: &str, a: Aspect| Command::Propose {
        target: Target::Item(id(item)),
        field: Field::Frame(a),
        value: json!({"x": 0, "y": 0, "w": 700, "h": 1000}),
        reason: "Wider".into(),
    };
    agent_does(
        &mut doc,
        vec![
            frame("c1", Aspect::Tall),
            frame("c1", Aspect::Wide),
            frame("c2", Aspect::Tall),
        ],
    )
    .unwrap();
    assert_eq!(doc.proposals.len(), MAX_OPEN_PROPOSALS);
    assert_eq!(
        conflict_reason(agent_does(&mut doc, vec![frame("c2", Aspect::Wide)])),
        "too_many_proposals"
    );
}

// ---------------------------------------------------------------------------------------------
// The two layers
// ---------------------------------------------------------------------------------------------

/// For every op: a person's writes an override (or is a person's alone); an agent's changes the
/// base, moving its number, or is refused.
#[test]
fn the_actor_decides_the_layer_for_every_op() {
    let crop = Crop {
        x: 0,
        y: 0,
        w: 562,
        h: 1000,
    };
    let ops: Vec<(Command, Option<&'static str>)> = vec![
        (
            Command::Trim {
                item: id("c2"),
                in_ms: Some(1500),
                out_ms: None,
                expect: Some(json!({"in_ms": 1000, "out_ms": 6000})),
            },
            None,
        ),
        (
            Command::Move {
                item: id("c1"),
                after: Some(id("c3")),
                expect: Some(Value::Null),
            },
            None,
        ),
        (
            Command::Remove {
                item: id("c3"),
                expect: Some(json!(false)),
            },
            None,
        ),
        (
            Command::Replace {
                item: id("c2"),
                material_id: Some(m(1)),
                in_ms: None,
                out_ms: None,
                candidate: None,
                expect: Some(json!({"material_id": m(2), "in_ms": 1000, "out_ms": 6000})),
            },
            None,
        ),
        (
            Command::CaptionEdit {
                target: Target::Cue(id("k1")),
                text: "Edited".into(),
                expect: Some(json!("First line")),
            },
            None,
        ),
        (
            Command::FrameSet {
                item: id("c1"),
                aspect: Aspect::Wide,
                crop,
                expect: Some(Value::Null),
            },
            None,
        ),
        (
            Command::CoverSet {
                cover: CoverRef::Frame {
                    item: id("c2"),
                    at_ms: 100,
                },
                expect: Some(json!({"item": "c1", "at_ms": 500})),
            },
            None,
        ),
        (
            Command::Lock {
                target: Target::Item(id("c1")),
                field: Field::OutMs,
                expect: Some(json!(2000)),
            },
            Some("human_required"),
        ),
        (
            Command::Unlock {
                target: Target::Item(id("c1")),
                field: Field::OutMs,
            },
            Some("human_required"),
        ),
        (Command::Restore { item: id("c1") }, Some("human_required")),
    ];
    for (op, agent_refusal) in ops {
        let name = op.op();
        let mut doc = video();
        match agent_refusal {
            None => {
                let w = agent_does(&mut doc, vec![op.clone()]).unwrap();
                assert!(doc.overrides.is_empty(), "{name}");
                assert_eq!(doc.base_number(), 2, "{name}: the base number moves");
                assert_eq!(w.base_number, 2, "{name}");
                assert_ne!(doc.base, video().base, "{name}: the base changed");
                let mut doc = video();
                person_does(&mut doc, vec![op]);
                assert_eq!(doc.base, video().base, "{name}: a person's keeps the base");
                assert!(!doc.overrides.is_empty(), "{name}");
            }
            Some(refusal) => {
                assert_eq!(
                    agent_does(&mut doc, vec![op]),
                    Err(EditRefusal::Forbidden(refusal)),
                    "{name}"
                );
            }
        }
    }
    // An agent's command on a field the person locked is refused with their value.
    let mut doc = video();
    person_trim(&mut doc, "c2", Some(2200), None);
    let r = agent_does(
        &mut doc,
        vec![Command::Trim {
            item: id("c2"),
            in_ms: Some(1100),
            out_ms: None,
            expect: None,
        }],
    );
    match r {
        Err(EditRefusal::Conflict(c)) => {
            assert_eq!(c.reason(), "field_locked");
            assert_eq!(
                c.details(),
                json!({"reason": "field_locked", "target": {"kind": "item", "id": "c2"},
                       "field": "in_ms", "value": 2200})
            );
        }
        other => panic!("{other:?}"),
    }
    // Its other field is free; removing a clip the person changed is refused.
    agent_does(
        &mut doc,
        vec![Command::Trim {
            item: id("c2"),
            in_ms: None,
            out_ms: Some(5800),
            expect: None,
        }],
    )
    .unwrap();
    assert_eq!(
        conflict_reason(agent_does(
            &mut doc,
            vec![Command::Remove {
                item: id("c2"),
                expect: None
            }]
        )),
        "field_locked"
    );
    // Before any plan an agent has nothing to change.
    let mut empty = EditDocument::new(StudioKind::Video);
    assert_eq!(
        conflict_reason(agent_does(
            &mut empty,
            vec![Command::Remove {
                item: id("c1"),
                expect: None
            }]
        )),
        "edit_missing"
    );
    // A call of commands is atomic: one refusal leaves the document as it was.
    let mut doc = video();
    let before = doc.clone();
    let r = doc.apply(
        &by_person(),
        AT,
        doc.revision,
        vec![
            trim(&doc, "c1", Some(200), None),
            Command::Trim {
                item: id("c9"),
                in_ms: Some(200),
                out_ms: None,
                expect: Some(Value::Null),
            },
        ],
        &area(),
    );
    assert!(r.is_err());
    assert_eq!(doc, before);
}

// ---------------------------------------------------------------------------------------------
// Preconditions
// ---------------------------------------------------------------------------------------------

/// The person's trim goes through a revision the agent moved meanwhile when what they saw of
/// the field still holds (D9); otherwise `edit_changed`.
#[test]
fn field_level_preconditions_decide_a_stale_revision() {
    let mut doc = video();
    let seen_rev = doc.revision;
    let trim_c2 = trim(&doc, "c2", Some(2000), None);
    // The agent works on another clip meanwhile.
    agent_does(
        &mut doc,
        vec![Command::Trim {
            item: id("c1"),
            in_ms: Some(300),
            out_ms: None,
            expect: None,
        }],
    )
    .unwrap();
    assert_ne!(doc.revision, seen_rev);
    doc.apply(&by_person(), AT, seen_rev, vec![trim_c2], &area())
        .expect("what the person saw of c2 still holds");
    // The agent changes c3; a person who saw c3 before is refused.
    let stale = trim(&doc, "c3", Some(100), None);
    let seen_rev = doc.revision;
    agent_does(
        &mut doc,
        vec![Command::Trim {
            item: id("c3"),
            in_ms: Some(200),
            out_ms: None,
            expect: None,
        }],
    )
    .unwrap();
    let r = doc.apply(&by_person(), AT, seen_rev, vec![stale], &area());
    match r {
        Err(EditRefusal::Conflict(EditConflict::Changed { revision })) => {
            assert_eq!(revision, doc.revision)
        }
        other => panic!("{other:?}"),
    }
    // A person's value command says what they saw.
    assert_eq!(
        invalid(doc.apply(
            &by_person(),
            AT,
            doc.revision,
            vec![Command::Trim {
                item: id("c1"),
                in_ms: Some(10),
                out_ms: None,
                expect: None
            }],
            &area()
        )),
        ("commands.expect".into(), Some(0), "required")
    );
    // An agent's without `expect` on a stale revision is refused; with what it saw, it goes.
    let agent_seen = doc.revision;
    person_trim(&mut doc, "c1", None, Some(3900));
    let agent_trim = |expect| Command::Trim {
        item: id("c3"),
        in_ms: Some(250),
        out_ms: None,
        expect,
    };
    assert_eq!(
        conflict_reason(doc.apply(&by_agent(), AT, agent_seen, vec![agent_trim(None)], &area())),
        "edit_changed"
    );
    doc.apply(
        &by_agent(),
        AT,
        agent_seen,
        vec![agent_trim(Some(json!({"in_ms": 200, "out_ms": 3000})))],
        &area(),
    )
    .expect("the agent's precondition holds");
}

// ---------------------------------------------------------------------------------------------
// Fingerprints
// ---------------------------------------------------------------------------------------------

#[test]
fn fingerprints_move_with_what_each_render_shows() {
    let mut doc = video();
    let keys: Vec<String> = doc.merged(&area()).fingerprints().into_keys().collect();
    assert_eq!(keys, ["16x9", "9x16", "cover:16x9", "cover:9x16"]);
    for f in doc.merged(&area()).fingerprints().values() {
        assert_eq!(f.len(), FINGERPRINT_HEX);
        assert!(f.bytes().all(|b| b.is_ascii_hexdigit()));
    }
    // A trim moves every aspect's.
    let w = person_trim(&mut doc, "c2", Some(1100), None);
    assert_eq!(w.moved, ["16x9", "9x16"]);
    assert_eq!(w.nodes, [NodeKey::Edit]);
    // A 16:9 crop of the cover's clip moves only 16:9's.
    let w = person_does(
        &mut doc,
        vec![Command::FrameSet {
            item: id("c1"),
            aspect: Aspect::Wide,
            crop: Crop {
                x: 0,
                y: 100,
                w: 1000,
                h: 800,
            },
            expect: Some(Value::Null),
        }],
    );
    assert_eq!(w.moved, ["16x9", "cover:16x9"]);
    // A lock changes no value: nothing moves.
    let seen = doc
        .merged(&area())
        .value(&Target::Item(id("c3")), Field::InMs);
    let w = person_does(
        &mut doc,
        vec![Command::Lock {
            target: Target::Item(id("c3")),
            field: Field::InMs,
            expect: Some(seen),
        }],
    );
    assert!(w.moved.is_empty());
    assert!(w.nodes.is_empty());
    // A label is not rendered; a caption is, and it is the voice node's.
    let mut b = doc.base.clone().unwrap();
    b.items[2].label = "Renamed".into();
    let w = plan(&mut doc, b.clone()).unwrap();
    assert!(w.moved.is_empty());
    b.captions[0].text = "New words".into();
    let w = plan(&mut doc, b).unwrap();
    assert_eq!(w.moved, ["16x9", "9x16"]);
    assert_eq!(w.nodes, [NodeKey::Voice]);
    assert_eq!(doc.changed["voice"], doc.revision);
    // The cover was last the agent's at its first plan.
    assert_eq!(doc.changed["cover"], 1);
    // A render is fresh while its key's fingerprint holds; a person's own file always is.
    let now = doc.merged(&area()).fingerprints();
    doc.renders.insert(
        "9x16".into(),
        RenderRef {
            material_id: m(50),
            edit_revision: doc.revision,
            fingerprint: now["9x16"].clone(),
            by: Maker::Agent,
        },
    );
    doc.renders.insert(
        "16x9".into(),
        RenderRef {
            material_id: m(51),
            edit_revision: 1,
            fingerprint: "0000000000000000".into(),
            by: Maker::Person,
        },
    );
    assert!(doc.stale_renders(&now).is_empty());
    person_trim(&mut doc, "c3", Some(50), None);
    let now = doc.merged(&area()).fingerprints();
    assert_eq!(doc.stale_renders(&now), ["9x16"]);
}

#[test]
fn a_photo_crop_moves_its_item_s_still_only() {
    let mut doc = photo();
    let keys: Vec<String> = doc.merged(&area()).fingerprints().into_keys().collect();
    assert_eq!(keys, ["1x1", "1x1:p1", "1x1:p2", "4x5", "4x5:p1", "4x5:p2"]);
    let w = person_does(
        &mut doc,
        vec![Command::FrameSet {
            item: id("p2"),
            aspect: Aspect::Portrait,
            crop: Crop {
                x: 0,
                y: 0,
                w: 800,
                h: 1000,
            },
            expect: Some(Value::Null),
        }],
    );
    assert_eq!(w.moved, ["4x5", "4x5:p2"]);
    assert_eq!(w.nodes, [NodeKey::Image]);
    // The person picks another candidate, then their own photo: a `person` candidate.
    let w = person_does(
        &mut doc,
        vec![Command::Replace {
            item: id("p1"),
            material_id: None,
            in_ms: None,
            out_ms: None,
            candidate: Some(id("fix")),
            expect: Some(json!({"candidate": "orig"})),
        }],
    );
    assert_eq!(w.moved, ["1x1", "1x1:p1", "4x5", "4x5:p1"]);
    person_does(
        &mut doc,
        vec![Command::Replace {
            item: id("p2"),
            material_id: Some(m(10)),
            in_ms: None,
            out_ms: None,
            candidate: None,
            expect: Some(json!({"candidate": "orig"})),
        }],
    );
    let p2 = doc.merged(&area()).item(&id("p2")).cloned().unwrap();
    assert_eq!(p2.shows(), Some(m(10)));
    assert_eq!(p2.picked().unwrap().kind, CandidateKind::Person);
    // The agent re-plans without the candidate the person picked: the pick is a conflict
    // (its anchor), which keep turns into the picture itself.
    let mut b = photo_base();
    b.items[0].candidates.retain(|c| c.id != id("fix"));
    let w = plan(&mut doc, b).unwrap();
    assert_eq!(w.conflicts.len(), 1);
    assert_eq!(w.conflicts[0].1, ConflictCause::Anchor);
    let keep = Command::ConflictKeep {
        override_id: w.conflicts[0].0.clone(),
    };
    person_does(&mut doc, vec![keep]);
    assert_eq!(
        doc.merged(&area()).item(&id("p1")).unwrap().shows(),
        Some(m(11))
    );
    // A photo item is not trimmed.
    assert_eq!(
        invalid(agent_does(
            &mut doc,
            vec![Command::Trim {
                item: id("p1"),
                in_ms: Some(1),
                out_ms: None,
                expect: None
            }]
        )),
        ("commands.op".into(), Some(0), "not_for_kind")
    );
}

// ---------------------------------------------------------------------------------------------
// Determinism
// ---------------------------------------------------------------------------------------------

/// The same log, read back from its JSON and replayed on a fresh document, gives the same
/// document, merged view and fingerprints.
#[test]
fn a_replayed_log_gives_the_same_document() {
    let mut doc = EditDocument::new(StudioKind::Video);
    let mut log: Vec<(EditActor, OffsetDateTime, Vec<Value>)> = Vec::new();
    let mut record = |w: Written| log.push((w.actor.clone(), w.at, w.log_commands()));
    record(doc.plan(base(), 0, &area()).unwrap());
    record(person_trim(&mut doc, "c2", Some(1700), None));
    record(
        agent_does(
            &mut doc,
            vec![Command::Propose {
                target: Target::Item(id("c2")),
                field: Field::InMs,
                value: json!(1200),
                reason: "Earlier".into(),
            }],
        )
        .unwrap(),
    );
    record(person_does(
        &mut doc,
        vec![
            Command::Move {
                item: id("c1"),
                after: Some(id("c3")),
                expect: Some(Value::Null),
            },
            Command::CaptionEdit {
                target: Target::Voice,
                text: "Narration by hand.".into(),
                expect: Some(json!("A short narration.")),
            },
        ],
    ));
    let mut b = base();
    b.items.remove(1);
    record(plan(&mut doc, b).unwrap());
    let keep = doc.conflicts()[0].0.id.clone();
    record(person_does(
        &mut doc,
        vec![Command::ConflictKeep { override_id: keep }],
    ));

    let mut again = EditDocument::new(StudioKind::Video);
    for (actor, at, commands) in &log {
        let commands: Vec<Command> = commands
            .iter()
            .map(|c| serde_json::from_value(c.clone()).unwrap())
            .collect();
        match commands.as_slice() {
            [Command::Plan { base }] => {
                let expected = base.number - 1;
                again.plan((**base).clone(), expected, &area()).unwrap();
            }
            _ => {
                let rev = again.revision;
                again.apply(actor, *at, rev, commands, &area()).unwrap();
            }
        }
    }
    assert_eq!(again, doc);
    assert_eq!(again.merged(&area()), doc.merged(&area()));
    assert_eq!(
        again.merged(&area()).fingerprints(),
        doc.merged(&area()).fingerprints()
    );
    assert_eq!(doc.revision, 6);
}

// ---------------------------------------------------------------------------------------------
// The merged view always holds (review of PR 1)
// ---------------------------------------------------------------------------------------------

fn field_locked(r: Result<Written, EditRefusal>) -> (Target, Field, Value) {
    match r {
        Err(EditRefusal::Conflict(EditConflict::FieldLocked {
            target,
            field,
            value,
        })) => (target, field, value),
        other => panic!("expected CONFLICT field_locked, got {other:?}"),
    }
}

/// An agent's trim never makes a clip of the person's run backwards: it is refused on the
/// person's field it would break.
#[test]
fn an_agent_command_never_breaks_the_person_s_clip() {
    let mut doc = video();
    person_trim(&mut doc, "c2", Some(5000), None);
    let (target, field, value) = field_locked(agent_does(
        &mut doc,
        vec![Command::Trim {
            item: id("c2"),
            in_ms: None,
            out_ms: Some(3000),
            expect: None,
        }],
    ));
    assert_eq!(
        (target, field, value),
        (Target::Item(id("c2")), Field::InMs, json!(5000))
    );
    // Under the person's source the agent's trim would change nothing: refused on `material`.
    let mut doc = video();
    let c = Command::Replace {
        item: id("c2"),
        material_id: Some(m(3)),
        in_ms: Some(0),
        out_ms: Some(2000),
        candidate: None,
        expect: Some(seen(&doc, &Target::Item(id("c2")), Field::Material)),
    };
    person_does(&mut doc, vec![c]);
    let t = trim(&doc, "c2", Some(1500), None);
    let (_, field, _) = field_locked(agent_does(&mut doc, vec![t]));
    assert_eq!(field, Field::Material);
}

/// A plan that shortens a clip under the person's trim is never refused (D9): the trim turns a
/// `range` conflict, the base's clip shows, and the person drops it (it cannot be kept).
#[test]
fn a_plan_that_breaks_the_person_s_clip_turns_it_a_range_conflict() {
    let mut doc = video();
    person_trim(&mut doc, "c2", Some(5000), None);
    let mut b = base();
    b.items[1] = clip("c2", 2, 1000, 3000);
    let w = plan(&mut doc, b).expect("the plan");
    assert_eq!(w.conflicts.len(), 1);
    assert_eq!(w.conflicts[0].1, ConflictCause::Range);
    let merged = doc.merged(&area());
    let c2 = merged.item(&id("c2")).unwrap();
    assert_eq!((c2.in_ms, c2.out_ms), (1000, 3000));
    let (o, cause) = doc.conflicts()[0];
    assert_eq!(cause, ConflictCause::Range);
    let keep = Command::ConflictKeep {
        override_id: o.id.clone(),
    };
    let drop = Command::ConflictDrop {
        override_id: o.id.clone(),
    };
    let rev = doc.revision;
    let (_, _, reason) = invalid(doc.apply(&by_person(), AT, rev, vec![keep], &area()));
    assert_eq!(reason, "not_keepable");
    person_does(&mut doc, vec![drop]);
    assert!(doc.conflicts().is_empty());
    // A later plan under which the trim would hold again: it is gone, nothing returns.
    plan(&mut doc, base()).unwrap();
    assert!(doc.overrides.is_empty());
}

/// A source's length learned after the person's change is no later command's doing: the change
/// turns a conflict, and the agent's unrelated command goes through.
#[test]
fn a_source_learned_shorter_conflicts_the_person_s_clip() {
    let mut doc = video();
    let c = Command::Replace {
        item: id("c2"),
        material_id: Some(m(3)),
        in_ms: Some(0),
        out_ms: Some(5000),
        candidate: None,
        expect: Some(seen(&doc, &Target::Item(id("c2")), Field::Material)),
    };
    person_does(&mut doc, vec![c]);
    doc.sources.insert(
        m(3),
        SourceFacts {
            duration_ms: Some(4000),
            ..SourceFacts::default()
        },
    );
    let w = agent_does(
        &mut doc,
        vec![Command::CaptionEdit {
            target: Target::Cue(id("k1")),
            text: "Changed".into(),
            expect: None,
        }],
    )
    .expect("an unrelated command");
    assert_eq!(w.conflicts[0].1, ConflictCause::Range);
    let merged = doc.merged(&area());
    assert_eq!(merged.item(&id("c2")).unwrap().material_id, Some(m(2)));
}

/// `proposal_accept` applies the value as the person's own command would now: a clip the
/// person moved since cannot take it.
#[test]
fn accepting_a_proposal_checks_it_as_it_stands() {
    let mut doc = video();
    person_trim(&mut doc, "c2", Some(1500), Some(2000));
    let propose = |v: u32| Command::Propose {
        target: Target::Item(id("c2")),
        field: Field::OutMs,
        value: json!(v),
        reason: "Shorter".into(),
    };
    agent_does(&mut doc, vec![propose(1700)]).unwrap();
    let p = doc.proposals[0].id.clone();
    person_trim(&mut doc, "c2", Some(1650), None);
    let rev = doc.revision;
    let (_, index, reason) = invalid(doc.apply(
        &by_person(),
        AT,
        rev,
        vec![Command::ProposalAccept { proposal: p }],
        &area(),
    ));
    assert_eq!((index, reason), (Some(0), "too_short"));
    // Accepted where it holds, as the person's override.
    agent_does(&mut doc, vec![propose(1900)]).unwrap();
    let p = doc.proposals[0].id.clone();
    person_does(&mut doc, vec![Command::ProposalAccept { proposal: p }]);
    let merged = doc.merged(&area());
    assert_eq!(merged.item(&id("c2")).unwrap().out_ms, 1900);
    assert!(doc.locked(&Target::Item(id("c2")), Field::OutMs).is_some());
}

/// The agent's pick of a material that is no candidate yet is labelled the agent's, never the
/// person's own photo.
#[test]
fn an_agent_s_pick_is_never_the_person_s_own_photo() {
    let mut doc = photo();
    agent_does(
        &mut doc,
        vec![Command::Replace {
            item: id("p1"),
            material_id: Some(m(12)),
            in_ms: None,
            out_ms: None,
            candidate: None,
            expect: None,
        }],
    )
    .unwrap();
    let merged = doc.merged(&area());
    let picked = merged.item(&id("p1")).unwrap().picked().unwrap().clone();
    assert_eq!(picked.id, id("agent"));
    assert_eq!(picked.kind, CandidateKind::Original);
    let c = Command::Replace {
        item: id("p2"),
        material_id: Some(m(10)),
        in_ms: None,
        out_ms: None,
        candidate: None,
        expect: Some(seen(&doc, &Target::Item(id("p2")), Field::Pick)),
    };
    person_does(&mut doc, vec![c]);
    let merged = doc.merged(&area());
    let picked = merged.item(&id("p2")).unwrap().picked().unwrap().clone();
    assert_eq!(
        (picked.id, picked.kind),
        (id("person"), CandidateKind::Person)
    );
}

/// The person's kept work never refuses a plan (D9); a later command may not take the merged
/// view further past a limit, only back under it.
#[test]
fn a_plan_is_never_refused_for_the_person_s_kept_work() {
    let mut doc = video();
    person_trim(&mut doc, "c3", None, Some(300_000));
    let mut b = base();
    b.items.push(clip("c4", 1, 0, 295_000));
    let w = plan(&mut doc, b).expect("the plan");
    assert!(w.merged.duration_ms > MAX_DURATION_MS);
    let longer = Command::Trim {
        item: id("c4"),
        in_ms: None,
        out_ms: Some(296_000),
        expect: None,
    };
    let (field, _, reason) = invalid(agent_does(&mut doc, vec![longer]));
    assert_eq!((field.as_str(), reason), ("duration_ms", "out_of_range"));
    let shorter = Command::Trim {
        item: id("c4"),
        in_ms: None,
        out_ms: Some(200_000),
        expect: None,
    };
    agent_does(&mut doc, vec![shorter]).expect("back under the limit");
    // A plan whose own base is too long is still refused.
    let mut b = base();
    b.items.push(clip("c4", 1, 0, 600_000));
    let (field, _, _) = invalid(plan(&mut doc, b));
    assert_eq!(field, "duration_ms");
}

/// A clip the person removed that a plan drops too is no conflict; a plan that brings it back
/// finds it removed again.
#[test]
fn a_dropped_clip_the_person_removed_is_no_conflict() {
    let mut doc = video();
    let c = Command::Remove {
        item: id("c3"),
        expect: Some(json!(false)),
    };
    person_does(&mut doc, vec![c]);
    person_trim(&mut doc, "c1", Some(100), None);
    let mut b = base();
    b.items.pop();
    let w = plan(&mut doc, b).expect("the plan");
    assert!(w.conflicts.is_empty());
    assert!(doc.conflicts().is_empty());
    plan(&mut doc, base()).unwrap();
    let merged = doc.merged(&area());
    assert_eq!(merged.removed.len(), 1);
    assert_eq!(merged.removed[0].id, id("c3"));
}

/// A frame cover follows its clip: past its end it shows the last frame, on a removed clip none.
#[test]
fn a_frame_cover_follows_its_clip() {
    let mut doc = video();
    agent_does(
        &mut doc,
        vec![Command::CoverSet {
            cover: CoverRef::Frame {
                item: id("c1"),
                at_ms: 3500,
            },
            expect: None,
        }],
    )
    .unwrap();
    person_trim(&mut doc, "c1", None, Some(2000));
    assert_eq!(
        doc.merged(&area()).cover,
        Some(CoverRef::Frame {
            item: id("c1"),
            at_ms: 2000
        })
    );
    let c = Command::Remove {
        item: id("c1"),
        expect: Some(json!(false)),
    };
    person_does(&mut doc, vec![c]);
    assert_eq!(doc.merged(&area()).cover, None);
}

/// A lock says what the person saw: when the agent changed it since, the lock is refused.
#[test]
fn a_lock_says_what_the_person_saw() {
    let mut doc = video();
    let read = doc.revision;
    let seen_out = seen(&doc, &Target::Item(id("c1")), Field::OutMs);
    let t = trim(&doc, "c1", None, Some(3000));
    agent_does(&mut doc, vec![t]).unwrap();
    let lock = Command::Lock {
        target: Target::Item(id("c1")),
        field: Field::OutMs,
        expect: Some(seen_out),
    };
    assert_eq!(
        conflict_reason(doc.apply(&by_person(), AT, read, vec![lock], &area())),
        "edit_changed"
    );
    let lock = Command::Lock {
        target: Target::Item(id("c1")),
        field: Field::OutMs,
        expect: None,
    };
    let (field, _, reason) = invalid(doc.apply(&by_person(), AT, read, vec![lock], &area()));
    assert_eq!((field.as_str(), reason), ("commands.expect", "required"));
}

/// A document a later release wrote is read, never written.
#[test]
fn a_document_of_a_later_release_is_not_written() {
    let mut doc = video();
    doc.schema = SCHEMA + 1;
    assert_eq!(
        conflict_reason(plan(&mut doc, base())),
        "edit_from_later_release"
    );
    let t = trim(&doc, "c1", Some(10), None);
    assert_eq!(
        conflict_reason(agent_does(&mut doc, vec![t])),
        "edit_from_later_release"
    );
}

/// An erasure takes every written text out of the log's commands and keeps what was done.
#[test]
fn redaction_takes_the_texts_out_of_the_log() {
    let commands = vec![
        serde_json::to_value(Command::Plan {
            base: Box::new(base()),
        })
        .unwrap(),
        json!({"op":"caption_edit","target":{"kind":"cue","id":"k1"},"text":"A name","expect":"Old"}),
        json!({"op":"propose","target":{"kind":"voice"},"field":"text","value":"A name","reason":"Why"}),
        json!({"op":"trim","item":"c1","in_ms":100,"expect":{"in_ms":0,"out_ms":4000}}),
    ];
    let out = redact_commands(&commands);
    let text = serde_json::to_string(&out).unwrap();
    for gone in [
        "First line",
        "Second line",
        "Opening",
        "A short narration.",
        "Clip c1",
        "A name",
        "Why",
        "Old",
    ] {
        assert!(!text.contains(gone), "{gone}");
    }
    assert_eq!(out[0]["op"], "plan");
    assert_eq!(out[0]["base"]["items"][1]["out_ms"], 6000);
    assert_eq!(out[3], commands[3]);
    assert_eq!(out.len(), commands.len());
}

// ---------------------------------------------------------------------------------------------
// The second review of PR 1, settled in PR 2
// ---------------------------------------------------------------------------------------------

/// The agent's pick of an AI-generated material of the area is a `generated` candidate.
#[test]
fn an_agent_s_pick_of_a_generated_material_says_so() {
    let mut doc = photo();
    let area = area().with_generated([m(12)]);
    let rev = doc.revision;
    doc.apply(
        &by_agent(),
        AT,
        rev,
        vec![Command::Replace {
            item: id("p1"),
            material_id: Some(m(12)),
            in_ms: None,
            out_ms: None,
            candidate: None,
            expect: None,
        }],
        &area,
    )
    .unwrap();
    let merged = doc.merged(&area);
    let picked = merged.item(&id("p1")).unwrap().picked().unwrap().clone();
    assert_eq!(
        (picked.id, picked.kind),
        (id("agent"), CandidateKind::Generated)
    );
}

/// The person keeps c2 from a conflict, so c2 is an insert of theirs; it is cropped and c3 is
/// placed after it.
fn kept_c2() -> EditDocument {
    let mut doc = video();
    person_trim(&mut doc, "c2", Some(1500), None);
    let mut b = base();
    b.items.remove(1);
    plan(&mut doc, b).unwrap();
    let keep = doc.conflicts()[0].0.id.clone();
    person_does(&mut doc, vec![Command::ConflictKeep { override_id: keep }]);
    let crop = Command::FrameSet {
        item: id("c2"),
        aspect: Aspect::Tall,
        crop: Crop {
            x: 100,
            y: 0,
            w: 500,
            h: 1000,
        },
        expect: Some(Value::Null),
    };
    let mv = Command::Move {
        item: id("c3"),
        after: Some(id("c2")),
        expect: Some(seen(&doc, &Target::Item(id("c3")), Field::After)),
    };
    person_does(&mut doc, vec![crop, mv]);
    assert!(doc.conflicts().is_empty());
    doc
}

fn learn(doc: &mut EditDocument, material: u128, ms: u64) {
    doc.sources.insert(
        m(material),
        SourceFacts {
            duration_ms: Some(ms),
            ..SourceFacts::default()
        },
    );
    doc.settle(&area());
}

/// A kept clip whose source turns out shorter is a `range` conflict, kept again cut at the
/// source's end.
#[test]
fn a_kept_clip_is_cut_at_its_source_s_end() {
    let mut doc = kept_c2();
    learn(&mut doc, 2, 4000);
    let (o, cause) = *doc
        .conflicts()
        .iter()
        .find(|(o, _)| o.field == Field::Insert)
        .unwrap();
    assert_eq!((o.field, cause), (Field::Insert, ConflictCause::Range));
    let again = o.id.clone();
    person_does(&mut doc, vec![Command::ConflictKeep { override_id: again }]);
    let merged = doc.merged(&area());
    let c2 = merged.item(&id("c2")).unwrap();
    assert_eq!((c2.in_ms, c2.out_ms), (1500, 4000));
    assert!(doc.conflicts().is_empty());
}

/// Dropping a change other changes lean on leaves them as shown conflicts to resolve, rather
/// than refusing the drop.
#[test]
fn what_leans_on_a_dropped_change_becomes_a_conflict() {
    let mut doc = kept_c2();
    // Too short to keep at all: the source ends before the clip's in.
    learn(&mut doc, 2, 1000);
    let insert = doc
        .conflicts()
        .iter()
        .find(|(o, _)| o.field == Field::Insert)
        .map(|(o, _)| o.id.clone())
        .unwrap();
    let rev = doc.revision;
    let (_, _, reason) = invalid(doc.apply(
        &by_person(),
        AT,
        rev,
        vec![Command::ConflictKeep {
            override_id: insert.clone(),
        }],
        &area(),
    ));
    assert_eq!(reason, "not_keepable");
    person_does(
        &mut doc,
        vec![Command::ConflictDrop {
            override_id: insert,
        }],
    );
    // The trim and the crop of c2 and c3's place after it are now the person's to resolve.
    let fields: Vec<Field> = doc.conflicts().iter().map(|(o, _)| o.field).collect();
    assert_eq!(fields.len(), 3, "{fields:?}");
    assert!(fields.contains(&Field::After));
}

/// An erasure takes every text out of the live document and leaves it valid.
#[test]
fn an_erased_document_keeps_no_text() {
    let mut doc = video();
    let c = Command::CaptionEdit {
        target: Target::Cue(id("k1")),
        text: "A name".into(),
        expect: Some(json!("First line")),
    };
    person_does(&mut doc, vec![c]);
    agent_does(
        &mut doc,
        vec![Command::Propose {
            target: Target::Cue(id("k1")),
            field: Field::Text,
            value: json!("Another name"),
            reason: "Because of a name".into(),
        }],
    )
    .unwrap();
    doc.redact();
    let text = serde_json::to_string(&doc).unwrap();
    for gone in [
        "A name",
        "Another name",
        "Because of a name",
        "First line",
        "Second line",
        "Opening",
        "A short narration.",
        "Clip c1",
    ] {
        assert!(!text.contains(gone), "{gone}");
    }
    doc.validate(&area()).unwrap();
    // The next write goes through as on any document.
    person_trim(&mut doc, "c1", Some(10), None);
}

/// The person's layer has its own bound (§4.7): calls of caption edits go through until the
/// person's changes alone would pass [`MAX_PERSON_BYTES`], with a base far under its own; a plan
/// over that layer is never refused for it (D9).
#[test]
fn the_person_s_layer_is_bounded_on_its_own() {
    let mut b = base();
    b.captions = (0..400u32)
        .map(|n| cue(&format!("k{n}"), n * 25, n * 25 + 20, "x"))
        .collect();
    let mut doc = EditDocument::new(StudioKind::Video);
    doc.plan(b.clone(), 0, &area()).expect("the first plan");
    assert!(serde_json::to_vec(&doc.base).unwrap().len() < MAX_EDIT_BYTES / 2);
    let long = "y".repeat(MAX_CUE_CHARS);
    let mut edited = 0u32;
    let refusal = loop {
        let commands: Vec<Command> = (edited..edited + 20)
            .map(|n| Command::CaptionEdit {
                target: Target::Cue(id(&format!("k{n}"))),
                text: long.clone(),
                expect: Some(json!("x")),
            })
            .collect();
        let rev = doc.revision;
        match doc.apply(&by_person(), AT, rev, commands, &area()) {
            Ok(_) => edited += 20,
            Err(e) => break e,
        }
        assert!(edited < 400, "the person's layer never met its bound");
    };
    match refusal {
        EditRefusal::Invalid { field, reason, .. } => {
            assert_eq!((field.as_str(), reason), ("edit", "edit_too_large"))
        }
        other => panic!("{other:?}"),
    }
    let person = serde_json::to_vec(&doc.overrides).unwrap().len();
    assert!(person <= MAX_PERSON_BYTES && person > MAX_PERSON_BYTES * 3 / 4);
    plan(&mut doc, b).expect("a plan over the person's layer");
}

/// Every video format has a cover key, a cover chosen or not: a cover image registered while
/// none is chosen is fresh until one is (§5.3).
#[test]
fn every_format_has_a_cover_key() {
    let mut b = base();
    b.cover = None;
    let mut doc = EditDocument::new(StudioKind::Video);
    doc.plan(b, 0, &area()).expect("the first plan");
    let before = doc.merged(&area()).fingerprints();
    assert!(before.contains_key("cover:9x16") && before.contains_key("cover:16x9"));
    let c = Command::CoverSet {
        cover: CoverRef::Frame {
            item: id("c2"),
            at_ms: 1500,
        },
        expect: Some(Value::Null),
    };
    person_does(&mut doc, vec![c]);
    let after = doc.merged(&area()).fingerprints();
    assert_ne!(before["cover:9x16"], after["cover:9x16"]);
}

/// A person's own command that would turn another of their changes into a conflict is refused
/// by name (§4.4): the person put c2 on a source whose length was unknown; once it is learned
/// shorter, that replacement is a `range` conflict and c2 shows its base clip; a trim of that
/// base clip, valid as it shows, would bring the replacement back out of range.
#[test]
fn a_person_s_command_names_the_changes_it_would_break() {
    let mut doc = video();
    let c = Command::Replace {
        item: id("c2"),
        material_id: Some(m(4)),
        in_ms: Some(0),
        out_ms: Some(6000),
        candidate: None,
        expect: Some(seen(&doc, &Target::Item(id("c2")), Field::Material)),
    };
    person_does(&mut doc, vec![c]);
    doc.sources.insert(
        m(4),
        SourceFacts {
            duration_ms: Some(5000),
            ..SourceFacts::default()
        },
    );
    let w = agent_does(
        &mut doc,
        vec![Command::CaptionEdit {
            target: Target::Cue(id("k1")),
            text: "Changed".into(),
            expect: None,
        }],
    )
    .expect("an unrelated command");
    assert_eq!(w.conflicts[0].1, ConflictCause::Range);
    assert_eq!(
        doc.merged(&area()).item(&id("c2")).unwrap().material_id,
        Some(m(2))
    );
    let trim = trim(&doc, "c2", None, Some(5800));
    let rev = doc.revision;
    match doc.apply(&by_person(), AT, rev, vec![trim], &area()) {
        Err(EditRefusal::Conflict(EditConflict::WouldConflict { index, overrides })) => {
            assert_eq!(index, 0);
            assert!(!overrides.is_empty());
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(doc.revision, rev);
}
