//! The materials library's pure rules (spec 2026-11-03 §4): olays, materials, the calendar,
//! eligibility, selection and the çekim listesi.
use jt_ledger::Actor;
use jt_studio::*;
use jt_tenancy::{UserId, WorkspaceId};
use std::collections::BTreeSet;
use time::macros::{date, datetime};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

fn ws() -> WorkspaceId {
    WorkspaceId(Uuid::from_u128(1))
}
fn owner() -> UserId {
    UserId(Uuid::from_u128(2))
}
fn at(day: Date) -> OffsetDateTime {
    day.with_hms(12, 0, 0).unwrap().assume_utc()
}

fn olay(n: u128, kind: OlayKind, starts: Date, ends: Date) -> Olay {
    Olay {
        id: OlayId(Uuid::from_u128(100 + n)),
        workspace_id: ws(),
        kind,
        title: format!("Olay {n}"),
        starts_on: starts,
        ends_on: ends,
        place: None,
        client: None,
        notes: String::new(),
        occasion: kind.is_seasonal().then(|| "yilbasi".to_owned()),
        status: OlayStatus::Confirmed,
        confirmed: Some(HumanMark {
            by: owner(),
            at: datetime!(2025-01-01 0:00 UTC),
        }),
        revision: 1,
        created_at: datetime!(2025-01-01 0:00 UTC),
    }
}

fn material(n: u128, binding: Binding) -> Material {
    Material {
        id: MaterialId(Uuid::from_u128(200 + n)),
        workspace_id: ws(),
        file_id: FileId(Uuid::from_u128(300 + n)),
        mime: "image/jpeg".into(),
        title: String::new(),
        origin: Origin::Real,
        binding,
        freed: None,
        share: Some(ShareDecision {
            permission: SharePermission::Shareable,
            by: Some(owner()),
            at: datetime!(2025-01-01 0:00 UTC),
            rule: None,
            consent: None,
        }),
        tags: Tags {
            quality: Some(Quality::Publishable),
            ..Tags::default()
        },
        tags_reviewed_by: None,
        people: BTreeSet::new(),
        captured_at: None,
        created_by: Actor::Human { user_id: owner() },
        revision: 1,
        created_at: datetime!(2025-01-01 0:00 UTC),
        erased_at: None,
        upload_for: None,
        composition: None,
        rights: None,
        reference: None,
        brand_logo: false,
        kept_for: None,
        unknown: Default::default(),
    }
}

/// Every field a material serializes is a known name, so a kept unknown field cannot take one;
/// a material with no unknown field serializes exactly as before (no extra key); one with an
/// unknown field keeps it through a round trip, and a known field of the wrong type is refused.
#[test]
fn unknown_material_fields_are_kept_and_cannot_shadow_known_ones() {
    let m = material(1, Binding::Genel);
    let v = serde_json::to_value(&m).unwrap();
    let mut keys: BTreeSet<String> = v.as_object().unwrap().keys().cloned().collect();
    keys.extend(
        [
            "upload_for",
            "composition",
            "kept_for",
            "rights",
            "reference",
            "brand_logo",
        ]
        .map(str::to_owned),
    );
    let known: BTreeSet<String> = MATERIAL_FIELDS.iter().map(|k| (*k).to_owned()).collect();
    assert_eq!(keys, known);
    let mut later = v.clone();
    later["added_later"] = serde_json::json!({"kept": true});
    let read: Material = serde_json::from_value(later.clone()).unwrap();
    assert_eq!(
        read.unknown["added_later"],
        serde_json::json!({"kept": true})
    );
    assert_eq!(serde_json::to_value(&read).unwrap(), later);
    // Gone with erasure: whether it is personal is not known here.
    let erased = read.redacted(datetime!(2025-02-01 0:00 UTC));
    assert!(erased.unknown.is_empty());
    let mut wrong = v.clone();
    wrong["revision"] = serde_json::json!("one");
    assert!(serde_json::from_value::<Material>(wrong).is_err());
    let mut shadow = read.clone();
    shadow
        .unknown
        .insert("title".into(), serde_json::json!("x"));
    assert!(shadow.validate().is_err());
}

fn bound(o: &Olay) -> Binding {
    Binding::Olay { olay_id: o.id }
}

fn freed() -> Option<HumanMark> {
    Some(HumanMark {
        by: owner(),
        at: datetime!(2025-01-02 0:00 UTC),
    })
}

fn calendar() -> Calendar {
    Calendar::effective(2024..=2028, &[])
}

fn check(
    m: &Material,
    role: UseRole,
    s: Subject,
    olays: &[Olay],
    day: Date,
) -> Result<(), Refusal> {
    let cal = calendar();
    check_use(
        m,
        role,
        &s,
        &UseContext {
            at: at(day),
            olays,
            calendar: &cal,
            ai_standalone: false,
        },
    )
}

#[test]
fn an_olay_names_its_occasion_exactly_when_seasonal_and_is_confirmed_by_a_human() {
    let mut o = olay(
        1,
        OlayKind::Workshop,
        date!(2026 - 11 - 16),
        date!(2026 - 11 - 16),
    );
    o.validate().unwrap();
    o.occasion = Some("yilbasi".into());
    assert_eq!(o.validate(), Err(StudioError::InvalidMaterial("occasion")));
    let mut s = olay(
        2,
        OlayKind::Season,
        date!(2026 - 11 - 1),
        date!(2026 - 12 - 31),
    );
    s.validate().unwrap();
    s.occasion = None;
    assert_eq!(s.validate(), Err(StudioError::InvalidMaterial("occasion")));
    let mut p = olay(3, OlayKind::Other, date!(2026 - 1 - 1), date!(2026 - 1 - 1));
    p.status = OlayStatus::Proposed;
    assert_eq!(p.validate(), Err(StudioError::InvalidMaterial("status")));
    p.confirmed = None;
    p.validate().unwrap();
    let mut long = olay(4, OlayKind::Order, date!(2026 - 1 - 1), date!(2027 - 1 - 2));
    assert_eq!(long.validate(), Err(StudioError::InvalidMaterial("dates")));
    long.ends_on = date!(2025 - 12 - 31);
    assert_eq!(long.validate(), Err(StudioError::InvalidMaterial("dates")));
    let mut c = olay(5, OlayKind::Order, date!(2026 - 1 - 1), date!(2026 - 1 - 1));
    c.client = Some(OlayClient {
        person_id: None,
        organization: None,
    });
    assert_eq!(c.validate(), Err(StudioError::InvalidMaterial("client")));
}

#[test]
fn a_real_genel_material_is_freed_and_only_an_ai_image_takes_an_agents_permission() {
    let mut m = material(1, Binding::Genel);
    assert_eq!(m.validate(), Err(StudioError::InvalidMaterial("binding")));
    m.freed = freed();
    m.validate().unwrap();
    m.share.as_mut().unwrap().by = None;
    assert_eq!(m.validate(), Err(StudioError::InvalidMaterial("share")));
    let mut ai = material(2, Binding::Genel);
    ai.origin = Origin::AiGenerated {
        generator: "codex".into(),
    };
    ai.share.as_mut().unwrap().by = None;
    ai.validate().unwrap();
    ai.tags.depicts.insert(Depicts::ClientLogo);
    assert_eq!(ai.validate(), Err(StudioError::InvalidMaterial("share")));
    ai.origin = Origin::AiGenerated {
        generator: "Codex!".into(),
    };
    assert_eq!(
        ai.validate(),
        Err(StudioError::InvalidMaterial("generator"))
    );
}

#[test]
fn tag_keys_round_trip_through_their_serde_names() {
    for g in ProductGroup::ALL {
        assert_eq!(ProductGroup::parse(g.key()), Some(*g));
        assert_eq!(serde_json::to_value(g).unwrap(), g.key());
    }
    for d in Door::ALL {
        assert_eq!(Door::parse(d.key()), Some(*d));
    }
    for c in ContentType::ALL {
        assert_eq!(serde_json::to_value(c).unwrap(), c.key());
    }
    assert_eq!(ProductGroup::ALL.len(), 6);
    assert_eq!(Door::ALL.len(), 3);
    assert_eq!(ContentType::ALL.len(), 7);
}

#[test]
fn the_turkish_defaults_compute_their_days_and_date_a_bayram_only_as_published() {
    for (year, mothers, fathers) in [
        (2025, date!(2025 - 05 - 11), date!(2025 - 06 - 15)),
        (2026, date!(2026 - 05 - 10), date!(2026 - 06 - 21)),
        (2027, date!(2027 - 05 - 09), date!(2027 - 06 - 20)),
        (2028, date!(2028 - 05 - 14), date!(2028 - 06 - 18)),
    ] {
        let d = turkish_defaults(year);
        let find = |k: &str| d.iter().find(|e| e.key == k).unwrap();
        assert_eq!(find("anneler_gunu").window_end, Some(mothers));
        assert_eq!(find("babalar_gunu").window_end, Some(fathers));
        assert_eq!(
            find("sevgililer_gunu").window_end,
            Some(Date::from_calendar_date(year, time::Month::February, 14).unwrap())
        );
        let (ramazan, kurban) = match year {
            2026 => (Some(date!(2026 - 03 - 20)), Some(date!(2026 - 05 - 27))),
            2027 => (Some(date!(2027 - 03 - 09)), Some(date!(2027 - 05 - 16))),
            2028 => (Some(date!(2028 - 02 - 26)), Some(date!(2028 - 05 - 05))),
            _ => (None, None),
        };
        assert_eq!(find("ramazan_bayrami").window_end, ramazan, "{year}");
        assert_eq!(find("kurban_bayrami").window_end, kurban, "{year}");
        assert!(find("mezuniyet").window().is_some());
        assert!(find("kulup_sezon_basi").window().is_some());
        for e in &d {
            e.validate().unwrap();
        }
    }
}

#[test]
fn a_workspace_row_replaces_its_default_and_adds_its_own_keys() {
    let ramazan = CalendarEntry {
        key: "ramazan_bayrami".into(),
        year: 2027,
        name: "Ramadan Feast (Eid al-Fitr)".into(),
        kind: OccasionKind::SpecialDay,
        window_start: Some(date!(2027 - 02 - 25)),
        window_end: Some(date!(2027 - 03 - 11)),
        lead_days: Some(28),
        enabled: true,
    };
    let mut off = turkish_defaults(2027)
        .into_iter()
        .find(|e| e.key == "cadilar_bayrami")
        .unwrap();
    off.enabled = false;
    let cal = Calendar::effective(2027..=2027, &[ramazan.clone(), off]);
    assert_eq!(cal.entry("ramazan_bayrami", 2027), Some(&ramazan));
    assert_eq!(cal.windows("cadilar_bayrami").count(), 0);
    assert_eq!(
        cal.years_containing("ramazan_bayrami", date!(2027 - 03 - 01)),
        [2027]
    );
}

#[test]
fn an_olay_shot_before_its_window_belongs_to_that_windows_year() {
    let cal = calendar();
    assert_eq!(
        cal.season_year("yilbasi", date!(2025 - 11 - 10)),
        Some(2025)
    );
    assert_eq!(
        cal.season_year("yilbasi", date!(2025 - 12 - 20)),
        Some(2025)
    );
    assert_eq!(
        cal.season_year("yilbasi", date!(2026 - 01 - 05)),
        Some(2026)
    );
    assert_eq!(
        cal.season_year("ramazan_bayrami", date!(2026 - 01 - 05)),
        Some(2026)
    );
}

#[test]
fn every_refusal_code() {
    let a = olay(
        1,
        OlayKind::Workshop,
        date!(2026 - 11 - 16),
        date!(2026 - 11 - 16),
    );
    let b = olay(
        2,
        OlayKind::Workshop,
        date!(2026 - 11 - 30),
        date!(2026 - 11 - 30),
    );
    let season = olay(
        3,
        OlayKind::Season,
        date!(2025 - 11 - 10),
        date!(2025 - 12 - 31),
    );
    let mut proposed = olay(
        4,
        OlayKind::Workshop,
        date!(2026 - 12 - 5),
        date!(2026 - 12 - 5),
    );
    proposed.status = OlayStatus::Proposed;
    proposed.confirmed = None;
    let olays = [a.clone(), b.clone(), season.clone(), proposed.clone()];
    let day = date!(2026 - 11 - 20);
    let anchor = UseRole::Anchor;
    let of = |o: &Olay| Subject::Olay { olay_id: o.id };

    let m = material(1, bound(&a));
    assert_eq!(check(&m, anchor, of(&a), &olays, day), Ok(()));
    // Workshop A's footage never appears in workshop B's content.
    assert_eq!(
        check(&m, anchor, of(&b), &olays, day),
        Err(Refusal::OtherOlay)
    );
    assert_eq!(
        check(&m, anchor, Subject::Generic, &olays, day),
        Err(Refusal::NotFreed)
    );
    assert_eq!(
        check(&m, anchor, Subject::Archive { olay_id: a.id }, &olays, day),
        Err(Refusal::ArchiveNotSeason)
    );
    let mut erased = m.clone();
    erased.erased_at = Some(at(day));
    assert_eq!(
        check(&erased, anchor, of(&a), &olays, day),
        Err(Refusal::Erased)
    );
    let mut unset = m.clone();
    unset.share = None;
    assert_eq!(
        check(&unset, anchor, of(&a), &olays, day),
        Err(Refusal::ShareUnset)
    );
    let mut no = m.clone();
    no.share.as_mut().unwrap().permission = SharePermission::NotShareable;
    assert_eq!(
        check(&no, anchor, of(&a), &olays, day),
        Err(Refusal::NotShareable)
    );
    let mut crop = m.clone();
    crop.tags.quality = Some(Quality::NeedsCrop);
    assert_eq!(
        check(&crop, anchor, of(&a), &olays, day),
        Err(Refusal::Quality)
    );
    crop.tags.quality = None;
    assert_eq!(
        check(&crop, anchor, of(&a), &olays, day),
        Err(Refusal::Quality)
    );
    let gone = material(
        2,
        Binding::Olay {
            olay_id: OlayId(Uuid::from_u128(999)),
        },
    );
    assert_eq!(
        check(
            &gone,
            anchor,
            Subject::Olay {
                olay_id: OlayId(Uuid::from_u128(999))
            },
            &olays,
            day
        ),
        Err(Refusal::OlayMissing)
    );
    let p = material(3, bound(&proposed));
    assert_eq!(
        check(&p, anchor, of(&proposed), &olays, day),
        Err(Refusal::OlayUnconfirmed)
    );

    // Freed: generic only.
    let mut f = material(4, bound(&a));
    f.freed = freed();
    assert_eq!(check(&f, anchor, Subject::Generic, &olays, day), Ok(()));
    assert_eq!(
        check(&f, anchor, of(&b), &olays, day),
        Err(Refusal::OtherOlay)
    );
    let mut g = material(5, Binding::Genel);
    g.freed = freed();
    assert_eq!(check(&g, anchor, Subject::Generic, &olays, day), Ok(()));
    assert_eq!(
        check(&g, anchor, of(&a), &olays, day),
        Err(Refusal::GenelGenericOnly)
    );

    // Season: its own year inside the window; a later year only as archive; never out of season.
    let s = material(6, bound(&season));
    let sub = of(&season);
    let arch = Subject::Archive { olay_id: season.id };
    assert_eq!(
        check(&s, anchor, sub, &olays, date!(2025 - 12 - 15)),
        Ok(())
    );
    assert_eq!(
        check(&s, anchor, sub, &olays, date!(2026 - 03 - 01)),
        Err(Refusal::OutOfSeason)
    );
    assert_eq!(
        check(&s, anchor, sub, &olays, date!(2026 - 12 - 15)),
        Err(Refusal::UseArchive)
    );
    assert_eq!(
        check(&s, anchor, arch, &olays, date!(2026 - 12 - 15)),
        Ok(())
    );
    assert_eq!(
        check(&s, anchor, arch, &olays, date!(2025 - 12 - 15)),
        Err(Refusal::OutOfSeason)
    );
    assert_eq!(
        check(&s, anchor, arch, &olays, date!(2026 - 07 - 15)),
        Err(Refusal::OutOfSeason)
    );

    // Sensitive content with an agent's permission.
    let mut ai = material(7, Binding::Genel);
    ai.origin = Origin::AiGenerated {
        generator: "codex".into(),
    };
    ai.share.as_mut().unwrap().by = None;
    ai.tags.depicts.insert(Depicts::Face);
    assert_eq!(
        check(&ai, UseRole::Support, Subject::Generic, &olays, day),
        Err(Refusal::SensitiveNeedsHuman)
    );
    ai.tags.depicts.clear();
    assert_eq!(check(&ai, UseRole::Support, of(&a), &olays, day), Ok(()));
    assert_eq!(
        check(&ai, anchor, of(&a), &olays, day),
        Err(Refusal::AiNotAnchor)
    );

    // An AI poster announces its own olay until it ends, never a recap or another olay.
    let mut poster = ai.clone();
    poster.id = MaterialId(Uuid::from_u128(208));
    poster.binding = bound(&b);
    assert_eq!(check(&poster, anchor, of(&b), &olays, day), Ok(()));
    assert_eq!(
        check(&poster, anchor, of(&b), &olays, date!(2026 - 12 - 01)),
        Err(Refusal::AiOlayPast)
    );
    assert_eq!(
        check(&poster, anchor, of(&a), &olays, day),
        Err(Refusal::OtherOlay)
    );
}

/// Design 2026-11-10 B39: a visual an agent made, bound to no olay, is the main visual only
/// where the workspace lets it and only of content that speaks about nothing specific; a flag or
/// a named person still needs a human, and the setting changes nothing for a real material.
#[test]
fn an_agents_visual_stands_alone_only_under_the_setting_and_about_nothing_specific() {
    let a = olay(
        1,
        OlayKind::Workshop,
        date!(2026 - 11 - 16),
        date!(2026 - 11 - 16),
    );
    let olays = [a.clone()];
    let cal = calendar();
    let cx = |ai_standalone| UseContext {
        at: at(date!(2026 - 11 - 10)),
        olays: &olays,
        calendar: &cal,
        ai_standalone,
    };
    let mut ai = material(9, Binding::Genel);
    ai.origin = Origin::AiGenerated {
        generator: "codex".into(),
    };
    ai.share.as_mut().unwrap().by = None;
    let about_a = Subject::Olay { olay_id: a.id };

    assert_eq!(
        check_use(&ai, UseRole::Anchor, &Subject::Generic, &cx(true)),
        Ok(())
    );
    assert_eq!(
        piece_roles(&[&ai], &Subject::Generic, &cx(true)),
        Ok(vec![(ai.id, UseRole::Anchor)])
    );
    // About an olay it stays a supporting visual, whatever the setting.
    assert_eq!(
        check_use(&ai, UseRole::Anchor, &about_a, &cx(true)),
        Err(Refusal::AiNotAnchor)
    );
    assert_eq!(
        piece_roles(&[&ai], &about_a, &cx(true)),
        Err(PieceRefusal::NoAnchor)
    );
    // The setting off: as before, never alone.
    assert_eq!(
        check_use(&ai, UseRole::Anchor, &Subject::Generic, &cx(false)),
        Err(Refusal::AiNotAnchor)
    );
    assert_eq!(
        piece_roles(&[&ai], &Subject::Generic, &cx(false)),
        Err(PieceRefusal::NoAnchor)
    );
    // What needs a person's permission is not opened by the setting.
    let mut face = ai.clone();
    face.tags.depicts.insert(Depicts::Face);
    assert_eq!(
        check_use(&face, UseRole::Anchor, &Subject::Generic, &cx(true)),
        Err(Refusal::SensitiveNeedsHuman)
    );
    let mut ungraded = ai.clone();
    ungraded.tags.quality = None;
    assert_eq!(
        check_use(&ungraded, UseRole::Anchor, &Subject::Generic, &cx(true)),
        Err(Refusal::Quality)
    );
    // A real material bound to an olay still needs a human to free it for generic content.
    let real = material(10, bound(&a));
    assert_eq!(
        check_use(&real, UseRole::Anchor, &Subject::Generic, &cx(true)),
        Err(Refusal::NotFreed)
    );
    // The setting is on unless a workspace turns it off, and an older stored policy reads as on.
    assert!(MaterialPolicy::default().ai_standalone);
    let stored: MaterialPolicy =
        serde_json::from_str(r#"{"lead_days":21,"reuse_days":14,"recap_days":30}"#).unwrap();
    assert!(stored.ai_standalone);
}

/// A named person counts as a `depicts` flag (spec D38): an agent never gives such an image its
/// permission, and one it gave is not a human's.
#[test]
fn a_named_person_needs_a_humans_permission_as_a_depicts_flag_does() {
    let a = olay(
        1,
        OlayKind::Workshop,
        date!(2026 - 11 - 16),
        date!(2026 - 11 - 16),
    );
    let olays = [a.clone()];
    let day = date!(2026 - 11 - 10);
    let mut ai = material(1, bound(&a));
    ai.origin = Origin::AiGenerated {
        generator: "codex".into(),
    };
    ai.share.as_mut().unwrap().by = None;
    ai.validate().unwrap();
    assert!(!ai.needs_human_permission());
    ai.people.insert(Uuid::from_u128(77));
    assert!(ai.needs_human_permission());
    assert_eq!(ai.validate(), Err(StudioError::InvalidMaterial("share")));
    for role in [UseRole::Anchor, UseRole::Support] {
        assert_eq!(
            check(&ai, role, Subject::Olay { olay_id: a.id }, &olays, day),
            Err(Refusal::SensitiveNeedsHuman),
            "{role:?}"
        );
    }
    // A human's permission covers the person.
    ai.share.as_mut().unwrap().by = Some(owner());
    ai.validate().unwrap();
    assert_eq!(
        check(
            &ai,
            UseRole::Anchor,
            Subject::Olay { olay_id: a.id },
            &olays,
            day
        ),
        Ok(())
    );
}

/// `product_only` hides faces and names, which nothing does yet (spec D39): a `product_only`
/// material that shows a face, a name or a child, or names a person, is used in no role.
#[test]
fn a_product_only_material_that_shows_a_person_is_refused() {
    let a = olay(
        1,
        OlayKind::Workshop,
        date!(2026 - 11 - 16),
        date!(2026 - 11 - 16),
    );
    let olays = [a.clone()];
    let day = date!(2026 - 11 - 16);
    let sub = Subject::Olay { olay_id: a.id };
    let mut m = material(1, bound(&a));
    m.share.as_mut().unwrap().permission = SharePermission::ProductOnly;
    // Only the product: usable.
    assert_eq!(check(&m, UseRole::Anchor, sub, &olays, day), Ok(()));
    m.tags.depicts.insert(Depicts::ClientLogo);
    assert_eq!(check(&m, UseRole::Anchor, sub, &olays, day), Ok(()));
    for shows in [Depicts::Face, Depicts::Name, Depicts::Child] {
        let mut p = m.clone();
        p.tags.depicts.insert(shows);
        for role in [UseRole::Anchor, UseRole::Support] {
            assert_eq!(
                check(&p, role, sub, &olays, day),
                Err(Refusal::ProductOnlyShowsPerson),
                "{shows:?} {role:?}"
            );
        }
    }
    let mut named = m.clone();
    named.people.insert(Uuid::from_u128(77));
    assert_eq!(
        check(&named, UseRole::Support, sub, &olays, day),
        Err(Refusal::ProductOnlyShowsPerson)
    );
    assert_eq!(
        Refusal::ProductOnlyShowsPerson.code(),
        "product_only_shows_person"
    );
    // Shareable, a human's decision, covers the person.
    named.share.as_mut().unwrap().permission = SharePermission::Shareable;
    assert_eq!(check(&named, UseRole::Anchor, sub, &olays, day), Ok(()));
}

/// An AI poster of a season or special-day olay is used only inside the window of its occasion and
/// season year, as the olay's real materials are (spec D9, D42): nothing out of season.
#[test]
fn an_ai_poster_of_a_season_olay_waits_for_its_window() {
    // A yılbaşı collection from 20 November; the window is 1–31 December.
    let season = olay(
        1,
        OlayKind::Season,
        date!(2026 - 11 - 20),
        date!(2026 - 12 - 31),
    );
    let olays = [season.clone()];
    let sub = Subject::Olay { olay_id: season.id };
    let mut poster = material(1, bound(&season));
    poster.origin = Origin::AiGenerated {
        generator: "codex".into(),
    };
    poster.share.as_mut().unwrap().by = None;
    for role in [UseRole::Anchor, UseRole::Support] {
        assert_eq!(
            check(&poster, role, sub, &olays, date!(2026 - 11 - 25)),
            Err(Refusal::OutOfSeason),
            "{role:?} before the window"
        );
        assert_eq!(
            check(&poster, role, sub, &olays, date!(2026 - 12 - 10)),
            Ok(()),
            "{role:?} inside it"
        );
    }
    // Once the olay is over its announcement is too; a later year's window is not its own.
    assert_eq!(
        check(&poster, UseRole::Anchor, sub, &olays, date!(2027 - 01 - 02)),
        Err(Refusal::AiOlayPast)
    );
    assert_eq!(
        check(
            &poster,
            UseRole::Support,
            sub,
            &olays,
            date!(2027 - 12 - 10)
        ),
        Err(Refusal::OutOfSeason)
    );
}

#[test]
fn a_piece_needs_an_anchor_and_every_material_to_pass() {
    let a = olay(
        1,
        OlayKind::Workshop,
        date!(2026 - 11 - 16),
        date!(2026 - 11 - 16),
    );
    let olays = [a.clone()];
    let cal = calendar();
    let cx = UseContext {
        at: at(date!(2026 - 11 - 17)),
        olays: &olays,
        calendar: &cal,
        ai_standalone: false,
    };
    let subject = Subject::Olay { olay_id: a.id };
    let real = material(1, bound(&a));
    let mut ai = material(2, Binding::Genel);
    ai.origin = Origin::AiGenerated {
        generator: "codex".into(),
    };
    assert_eq!(
        piece_roles(&[&real, &ai], &subject, &cx),
        Ok(vec![(real.id, UseRole::Anchor), (ai.id, UseRole::Support)])
    );
    assert_eq!(
        piece_roles(&[&ai], &subject, &cx),
        Err(PieceRefusal::NoAnchor)
    );
    let mut unset = material(3, bound(&a));
    unset.share = None;
    assert_eq!(
        piece_roles(&[&real, &unset], &subject, &cx),
        Err(PieceRefusal::Refused(vec![(unset.id, Refusal::ShareUnset)]))
    );
    assert_eq!(piece_roles(&[], &subject, &cx), Err(PieceRefusal::NoAnchor));
}

#[test]
fn a_slot_need_reads_tag_keys_from_the_strategys_keys() {
    let need = SlotNeed::from_keys("figur.bitmis_urun", "toplu_siparis");
    assert_eq!(need.product_groups, BTreeSet::from([ProductGroup::Figur]));
    assert_eq!(
        need.content_types,
        BTreeSet::from([ContentType::BitmisUrun])
    );
    assert_eq!(need.doors, BTreeSet::from([Door::TopluSiparis]));
    assert!(SlotNeed::from_keys("reels_hook", "kulup_yoneticileri").is_empty());
    let mut tags = Tags::default();
    assert!(!need.matches(&tags));
    tags.product_groups.insert(ProductGroup::Figur);
    tags.content_types.insert(ContentType::BitmisUrun);
    tags.doors.insert(Door::TopluSiparis);
    tags.doors.insert(Door::KisiyeOzel);
    assert!(need.matches(&tags));
}

#[test]
fn selection_prefers_season_then_upcoming_then_recap_then_archive_then_generic() {
    let day = date!(2026 - 12 - 10);
    let season_now = {
        let mut o = olay(
            1,
            OlayKind::Season,
            date!(2026 - 11 - 20),
            date!(2026 - 12 - 31),
        );
        o.occasion = Some("yilbasi".into());
        o
    };
    let season_last = olay(
        2,
        OlayKind::Season,
        date!(2025 - 11 - 20),
        date!(2025 - 12 - 31),
    );
    let upcoming = olay(
        3,
        OlayKind::Workshop,
        date!(2026 - 12 - 20),
        date!(2026 - 12 - 20),
    );
    let recent = olay(
        4,
        OlayKind::Workshop,
        date!(2026 - 11 - 30),
        date!(2026 - 11 - 30),
    );
    let olays = [
        season_now.clone(),
        season_last.clone(),
        upcoming.clone(),
        recent.clone(),
    ];
    let cal = calendar();
    let cx = UseContext {
        at: at(day),
        olays: &olays,
        calendar: &cal,
        ai_standalone: false,
    };
    let policy = MaterialPolicy::default();
    let need = SlotNeed::default();
    let mut generic = material(5, Binding::Genel);
    generic.freed = freed();
    let mut all = vec![
        generic.clone(),
        material(4, bound(&season_last)),
        material(3, bound(&recent)),
        material(2, bound(&upcoming)),
        material(1, bound(&season_now)),
    ];
    let order = [
        (
            all[4].id,
            Subject::Olay {
                olay_id: season_now.id,
            },
        ),
        (
            all[3].id,
            Subject::Olay {
                olay_id: upcoming.id,
            },
        ),
        (all[2].id, Subject::Olay { olay_id: recent.id }),
        (
            all[1].id,
            Subject::Archive {
                olay_id: season_last.id,
            },
        ),
        (generic.id, Subject::Generic),
    ];
    for (id, subject) in order {
        let pick = select_anchor(&need, &all, &[], &policy, &cx).unwrap();
        assert_eq!(
            pick,
            Pick {
                material_id: id,
                subject
            }
        );
        all.retain(|m| m.id != id);
    }
    assert_eq!(select_anchor(&need, &all, &[], &policy, &cx), None);
}

#[test]
fn selection_avoids_recent_use_and_needs_the_tags() {
    let a = olay(
        1,
        OlayKind::Workshop,
        date!(2026 - 12 - 20),
        date!(2026 - 12 - 20),
    );
    let olays = [a.clone()];
    let cal = calendar();
    let now = at(date!(2026 - 12 - 10));
    let cx = UseContext {
        at: now,
        olays: &olays,
        calendar: &cal,
        ai_standalone: false,
    };
    let policy = MaterialPolicy::default();
    let one = material(1, bound(&a));
    let two = material(2, bound(&a));
    let used = [MaterialUsage {
        material_id: one.id,
        at: now - time::Duration::days(3),
    }];
    let need = SlotNeed::default();
    let pick = select_anchor(&need, &[one.clone(), two.clone()], &used, &policy, &cx).unwrap();
    assert_eq!(pick.material_id, two.id);
    // Only recently used ones left: still the least recently used, never none.
    let pick = select_anchor(&need, std::slice::from_ref(&one), &used, &policy, &cx).unwrap();
    assert_eq!(pick.material_id, one.id);
    let need = SlotNeed::from_keys("boyama", "");
    assert_eq!(select_anchor(&need, &[one, two], &[], &policy, &cx), None);
}

#[test]
fn shoot_request_keys_and_texts() {
    let h = jt_strategy::HypothesisId(Uuid::from_u128(9));
    assert_eq!(
        slot_request_key(h, "bitmis_urun", date!(2026 - 11 - 02)),
        format!("slot:{h}:bitmis_urun:2026-11-02")
    );
    assert_eq!(season_request_key("yilbasi", 2026), "season:yilbasi:2026");
    assert_eq!(day_words(date!(2026 - 11 - 16)), "16 November");
    assert_eq!(
        olay_request_text("atölyesi", date!(2026 - 11 - 16)),
        "Upload a poster or a preparation photo for atölyesi on 16 November."
    );
    assert!(season_request_text("New Year", date!(2026 - 12 - 01)).contains("1 December"));
}

/// An unfiled material (design 2026-11-18 §3) is refused before anything else, whatever its
/// permission, quality, origin, role or subject, and no selection ever picks or ranks it.
#[test]
fn an_unfiled_material_is_never_a_candidate() {
    let a = olay(
        1,
        OlayKind::Workshop,
        date!(2026 - 12 - 20),
        date!(2026 - 12 - 20),
    );
    let olays = [a.clone()];
    let day = date!(2026 - 12 - 10);
    let mut unfiled = material(1, Binding::Unfiled);
    unfiled.freed = freed();
    unfiled.validate().unwrap();
    let mut ai = material(2, Binding::Unfiled);
    ai.origin = Origin::AiGenerated {
        generator: "codex".into(),
    };
    ai.validate().unwrap();
    for m in [&unfiled, &ai] {
        assert_eq!(m.olay_id(), None);
        assert!(m.is_unfiled());
        for role in [UseRole::Anchor, UseRole::Support] {
            for s in [
                Subject::Generic,
                Subject::Olay { olay_id: a.id },
                Subject::Archive { olay_id: a.id },
            ] {
                assert_eq!(check(m, role, s, &olays, day), Err(Refusal::Unfiled));
            }
        }
    }
    assert_eq!(Refusal::Unfiled.code(), "unfiled");
    let cal = calendar();
    let cx = UseContext {
        at: at(day),
        olays: &olays,
        calendar: &cal,
        ai_standalone: true,
    };
    let policy = MaterialPolicy::default();
    let need = SlotNeed::default();
    let all = [unfiled.clone(), ai.clone()];
    assert_eq!(select_anchor(&need, &all, &[], &policy, &cx), None);
    let (ranked, refused) = rank_materials(&need, &all, &[], &policy, &cx);
    assert!(ranked.is_empty());
    assert_eq!(
        refused,
        vec![(unfiled.id, Refusal::Unfiled), (ai.id, Refusal::Unfiled)]
    );
    // A filed twin of the same material is a candidate: only the binding refuses it.
    let filed = material(3, bound(&a));
    assert!(select_anchor(&need, &[filed], &[], &policy, &cx).is_some());
}

/// The owner's rule (design 2026-11-18 §3): an olay opened while filing a real material a person
/// uploaded is confirmed by that person's upload; anything else leaves it proposed.
#[test]
fn only_a_persons_real_upload_confirms_the_olay_it_is_filed_into() {
    let uploaded = material(1, Binding::Unfiled);
    assert_eq!(uploaded.upload_confirms_olay(), Some(owner()));

    let mut ai = uploaded.clone();
    ai.origin = Origin::AiGenerated {
        generator: "codex".into(),
    };
    assert_eq!(ai.upload_confirms_olay(), None);

    let mut by_agent = uploaded.clone();
    by_agent.created_by = Actor::Agent {
        connection_id: jt_tenancy::AgentConnectionId(Uuid::from_u128(9)),
        user_id: owner(),
    };
    assert_eq!(by_agent.upload_confirms_olay(), None);

    let mut by_system = uploaded.clone();
    by_system.created_by = Actor::System {
        component: "import".into(),
    };
    assert_eq!(by_system.upload_confirms_olay(), None);

    let a = olay(
        1,
        OlayKind::Workshop,
        date!(2026 - 12 - 20),
        date!(2026 - 12 - 20),
    );
    let mut filed = uploaded.clone();
    filed.binding = bound(&a);
    assert_eq!(filed.upload_confirms_olay(), None);
    filed.binding = Binding::Genel;
    filed.freed = freed();
    assert_eq!(filed.upload_confirms_olay(), None);

    let erased = uploaded.redacted(at(date!(2026 - 12 - 1)));
    assert_eq!(erased.upload_confirms_olay(), None);
}
