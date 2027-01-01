//! The same behavioral contracts run against PostgreSQL and the transactional fake.
use crate::fakes::FIXED_NOW;
use jt_app::{
    error::ErrorCode,
    ports::{UnitOfWork, UserRow, studio::*},
};
use jt_capability::{Capability, CapabilityId, NewCapability};
use jt_ledger::Actor;
use jt_strategy::{
    Hypothesis, HypothesisId, HypothesisState, LaneKind, Sections, StrategyVersion,
    StrategyVersionId, VersionStatus,
};
use jt_tenancy::{Email, UserId, WorkspaceId, WorkspaceStatus};
use time::{Duration, OffsetDateTime};

pub struct Fixture {
    pub ws: WorkspaceId,
    pub arm: Arm,
    pub slot: Slot,
    pub piece: Piece,
}
/// Installs every builtin module in workspace `ws`, as in a workspace from before the module
/// registry, unless the test already stored a registry for it. A module that is not installed
/// stops its lane (`StudioControl::removed`) and the gate refuses its use cases (design
/// 2026-11-10 S25), which is not what a Studio fixture is about.
pub async fn install_all_modules(uow: &dyn UnitOfWork, ws: WorkspaceId) {
    let mut tx = uow.tenant(ws).await.unwrap();
    if tx.workspace().module_registry().await.unwrap().is_none() {
        tx.workspace()
            .save_module_registry(serde_json::json!({"legacy": true, "modules": []}))
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
}
pub async fn fixture(uow: &dyn UnitOfWork) -> Fixture {
    let ws = WorkspaceId::new_v7();
    let user = UserId::new_v7();
    let mut tx = uow.user().await.unwrap();
    tx.users()
        .insert(UserRow {
            id: user,
            email: Email::parse(&format!("{user}@studio.test")).unwrap(),
            password_hash: "test".into(),
            display_name: "test".into(),
            created_at: FIXED_NOW,
        })
        .await
        .unwrap();
    tx.workspaces_create(
        ws,
        "studio",
        &ws.to_string(),
        WorkspaceStatus::Active,
        FIXED_NOW,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    fixture_in(uow, ws, user).await
}
/// [`fixture`]'s approved strategy (approved by `user`), hypothesis, X capability, arm, slot and
/// piece in the existing, active workspace `ws`; the arm, slot and piece are not stored.
pub async fn fixture_in(uow: &dyn UnitOfWork, ws: WorkspaceId, user: UserId) -> Fixture {
    install_all_modules(uow, ws).await;
    let v = StrategyVersion {
        id: StrategyVersionId::new_v7(),
        workspace_id: ws,
        number: 1,
        status: VersionStatus::Approved,
        sections: Sections {
            budget_frame: jt_strategy::BudgetFrame {
                lanes: vec![jt_strategy::Lane {
                    lane: LaneKind::Organic,
                    period: jt_strategy::Period::Monthly,
                    cap_minor: 100,
                    currency: "TRY".into(),
                }],
            },
            ..Sections::default()
        },
        created_at: FIXED_NOW,
        created_by: Actor::Human { user_id: user },
        submitted_at: None,
        approved_at: Some(FIXED_NOW),
        approved_by: Some(user),
        archived_at: None,
    };
    let h = Hypothesis {
        id: HypothesisId::new_v7(),
        title: "test".into(),
        segment_key: "all".into(),
        angle: "help".into(),
        channel: "x".into(),
        metric: "reply".into(),
        prior_confidence: 0.7,
        derived_confidence: None,
        cadence: Default::default(),
        state: HypothesisState::Kept,
    };
    let cap = Capability::new(
        CapabilityId::new_v7(),
        ws,
        NewCapability {
            kind_key: "x".into(),
            key_detail: None,
            name: "studio x".into(),
            description: String::new(),
            external_id: Some("account".into()),
            connector_public: serde_json::json!({}),
            policy: Default::default(),
        },
        FIXED_NOW,
    )
    .unwrap();
    let arm = Arm::new(
        ArmId::new_v7(),
        ws,
        ArmKey {
            hypothesis_id: h.id,
            content_type: "text".into(),
            channel: "x".into(),
            lane: LaneKind::Organic,
        },
    )
    .unwrap();
    let slot = Slot {
        id: SlotId::new_v7(),
        chain: Chain {
            workspace_id: ws,
            born_version_id: v.id,
            hypothesis_id: h.id,
            arm_id: arm.id,
        },
        capability_id: cap.id,
        scheduled_at: FIXED_NOW,
        state: SlotState::Planned,
        revision: 0,
    };
    let piece = Piece {
        id: PieceId::new_v7(),
        chain: slot.chain.clone(),
        revision: 1,
        text: "hello".into(),
        media: vec![],
        adaptations: Default::default(),
    };
    let mut tx = uow.tenant(ws).await.unwrap();
    tx.strategy().insert(v.clone()).await.unwrap();
    tx.hypotheses().upsert(v.id, h).await.unwrap();
    tx.capabilities().insert(cap, None).await.unwrap();
    tx.commit().await.unwrap();
    Fixture {
        ws,
        arm,
        slot,
        piece,
    }
}
pub async fn seed(uow: &dyn UnitOfWork) -> Fixture {
    seeded(uow, fixture(uow).await).await
}
/// Stores `f`'s arm and its slot, Planned.
async fn seeded(uow: &dyn UnitOfWork, f: Fixture) -> Fixture {
    let mut tx = uow.tenant(f.ws).await.unwrap();
    tx.studio().insert_arm(f.arm.clone()).await.unwrap();
    tx.studio()
        .insert_slots("hypothesis/organic/2030-01-07", vec![f.slot.clone()])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    f
}
pub async fn ready(uow: &dyn UnitOfWork) -> Fixture {
    readied(uow, seed(uow).await).await
}
/// [`ready`] in the existing, active workspace `ws`, whose strategy `user` approved: its slot is
/// Ready at revision 1, its piece showing a seeded material.
pub async fn ready_in(uow: &dyn UnitOfWork, ws: WorkspaceId, user: UserId) -> Fixture {
    readied(uow, seeded(uow, fixture_in(uow, ws, user).await).await).await
}
/// Stores `f`'s piece for its stored slot, and the material it shows.
async fn readied(uow: &dyn UnitOfWork, f: Fixture) -> Fixture {
    let mut tx = uow.tenant(f.ws).await.unwrap();
    tx.studio()
        .save_piece(f.slot.id, 0, f.piece.clone(), "piece-1")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let material = seed_material(uow, f.ws).await;
    record_material(uow, f.ws, f.slot.id, &f.piece, &material).await;
    f
}

/// A confirmed workshop olay starting on [`FIXED_NOW`]'s day, as a human creates it.
pub fn confirmed_olay(ws: WorkspaceId) -> jt_studio::Olay {
    let by = UserId::new_v7();
    jt_studio::Olay {
        id: jt_studio::OlayId::new_v7(),
        workspace_id: ws,
        kind: jt_studio::OlayKind::Workshop,
        title: "Atölye".into(),
        starts_on: FIXED_NOW.date(),
        ends_on: FIXED_NOW.date(),
        place: None,
        client: None,
        notes: String::new(),
        occasion: None,
        status: jt_studio::OlayStatus::Confirmed,
        confirmed: Some(jt_studio::HumanMark { by, at: FIXED_NOW }),
        revision: 1,
        created_at: FIXED_NOW,
    }
}

/// A real, shareable, publishable material of `olay` for the Studio file `file`, as a human
/// uploads it.
pub fn eligible_material(olay: &jt_studio::Olay, file: FileId) -> jt_studio::Material {
    let by = UserId::new_v7();
    jt_studio::Material {
        id: jt_studio::MaterialId::new_v7(),
        workspace_id: olay.workspace_id,
        file_id: file,
        mime: "image/png".into(),
        title: String::new(),
        origin: jt_studio::Origin::Real,
        binding: jt_studio::Binding::Olay { olay_id: olay.id },
        freed: None,
        share: Some(jt_studio::ShareDecision {
            permission: jt_studio::SharePermission::Shareable,
            by: Some(by),
            at: FIXED_NOW,
            rule: None,
            consent: None,
        }),
        tags: jt_studio::Tags {
            quality: Some(jt_studio::Quality::Publishable),
            ..Default::default()
        },
        tags_reviewed_by: None,
        people: Default::default(),
        captured_at: None,
        created_by: Actor::Human { user_id: by },
        revision: 1,
        created_at: FIXED_NOW,
        erased_at: None,
        upload_for: None,
        composition: None,
        rights: None,
        reference: None,
        brand_logo: false,
        unknown: Default::default(),
    }
}

/// Stores a confirmed olay and an eligible material of it for a fresh Studio file record (no bytes
/// are stored): what the material gate needs before a piece may be published.
pub async fn seed_material(uow: &dyn UnitOfWork, ws: WorkspaceId) -> jt_studio::Material {
    let olay = confirmed_olay(ws);
    let file = jt_app::ports::files::StoredFile {
        id: FileId::new_v7(),
        workspace_id: ws,
        mime: "image/png".into(),
        filename: "material.png".into(),
        sha256: "0".repeat(64),
        created_at: FIXED_NOW,
        cleanup_due_at: None,
        deleted_at: None,
        size_bytes: 1,
    };
    let material = eligible_material(&olay, file.id);
    let mut tx = uow.tenant(ws).await.unwrap();
    tx.studio().save_file(file).await.unwrap();
    tx.studio_materials().insert_olay(olay).await.unwrap();
    tx.studio_materials()
        .insert_material(material.clone())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    material
}

/// Records that `piece`, stored for `slot`, shows `material` as its anchor about the material's
/// olay, as `studio.piece_submit` records it.
pub async fn record_material(
    uow: &dyn UnitOfWork,
    ws: WorkspaceId,
    slot: SlotId,
    piece: &Piece,
    material: &jt_studio::Material,
) {
    let olay_id = material.olay_id().expect("a bound material");
    let mut tx = uow.tenant(ws).await.unwrap();
    tx.studio_materials()
        .record_piece_materials(
            jt_studio::Subject::Olay { olay_id },
            vec![jt_studio::PieceMaterial {
                piece_id: piece.id,
                slot_id: slot,
                revision: piece.revision,
                material_id: material.id,
                role: jt_studio::UseRole::Anchor,
            }],
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
}
/// A material erased by whichever way (a person's erasure, a deletion, the retention rule) says
/// nothing more in the business's own fields; another keeps what it says, and so does one that is
/// only changed.
pub async fn an_erased_material_forgets_its_own_fields(uow: &dyn UnitOfWork) {
    let f = seed(uow).await;
    let mut gone = seed_material(uow, f.ws).await;
    let mut stays = seed_material(uow, f.ws).await;
    let says = serde_json::Map::from_iter([("shelf".to_owned(), serde_json::json!("B4"))]);
    let mut tx = uow.tenant(f.ws).await.unwrap();
    for m in [&gone, &stays] {
        tx.own_fields()
            .save_values("materials", m.id.as_uuid(), &says, FIXED_NOW)
            .await
            .unwrap();
    }
    gone.erased_at = Some(FIXED_NOW);
    gone.share = None;
    stays.title = "Another name".into();
    for m in [&mut gone, &mut stays] {
        m.revision = 2;
        tx.studio_materials()
            .update_material(m.clone(), 1)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let ids = [gone.id.as_uuid(), stays.id.as_uuid()];
    let left = tx.own_fields().values("materials", &ids).await.unwrap();
    assert_eq!(left, vec![(stays.id.as_uuid(), says)]);
}
pub async fn request_key_payload_mismatch_conflicts(uow: &dyn UnitOfWork) {
    let f = seed(uow).await;
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let first = tx
        .studio()
        .save_piece(f.slot.id, 0, f.piece.clone(), "piece-1")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        tx.studio()
            .save_piece(f.slot.id, 0, f.piece.clone(), "piece-1")
            .await
            .unwrap(),
        first
    );
    tx.commit().await.unwrap();
    let mut changed = f.piece;
    changed.text = "different".into();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        tx.studio()
            .save_piece(f.slot.id, 0, changed, "piece-1")
            .await
            .unwrap_err()
            .code,
        ErrorCode::Conflict
    );
}
pub async fn studio_transaction_rollback_preserves_unstarted_claim(uow: &dyn UnitOfWork) {
    let f = ready(uow).await;
    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert!(
        tx.studio()
            .claim_publication(FIXED_NOW)
            .await
            .unwrap()
            .is_some()
    );
    drop(tx);
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let attempt = tx
        .studio()
        .claim_publication(FIXED_NOW)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(attempt.slot_id(), f.slot.id);
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert!(
        tx.studio()
            .claim_publication(FIXED_NOW + Duration::days(30))
            .await
            .unwrap()
            .is_none()
    );
}
pub async fn arm_identity_survives_version_change(uow: &dyn UnitOfWork) {
    let f = seed(uow).await;
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let mut next = tx
        .strategy()
        .find(f.slot.chain.born_version_id)
        .await
        .unwrap()
        .unwrap();
    let hypothesis = tx.hypotheses().list(next.id).await.unwrap().remove(0);
    tx.strategy()
        .set_status(next.id, VersionStatus::Archived, FIXED_NOW, None)
        .await
        .unwrap();
    next.id = StrategyVersionId::new_v7();
    next.number = 2;
    tx.strategy().insert(next.clone()).await.unwrap();
    tx.hypotheses().upsert(next.id, hypothesis).await.unwrap();
    let mut again = f.arm.clone();
    again.id = ArmId::new_v7();
    assert_eq!(tx.studio().insert_arm(again).await.unwrap(), f.arm);
    let rows = tx
        .studio()
        .list_slots(SlotQuery {
            from: FIXED_NOW,
            until: FIXED_NOW + Duration::seconds(1),
            hypothesis_id: Some(f.arm.key.hypothesis_id),
            lane: Some(LaneKind::Organic),
        })
        .await
        .unwrap();
    assert_eq!(rows, vec![f.slot.clone()]);
    assert!(
        tx.studio()
            .list_slots(SlotQuery {
                from: OffsetDateTime::UNIX_EPOCH,
                until: FIXED_NOW,
                hypothesis_id: None,
                lane: None
            })
            .await
            .unwrap()
            .is_empty()
    );
}
pub async fn concurrent_claim_has_one_owner(uow: &dyn UnitOfWork) {
    let f = ready(uow).await;
    let claim = || async {
        let mut tx = uow.tenant(f.ws).await.unwrap();
        let a = tx.studio().claim_publication(FIXED_NOW).await.unwrap();
        tx.commit().await.unwrap();
        a
    };
    let (a, b) = tokio::join!(claim(), claim());
    assert_eq!(usize::from(a.is_some()) + usize::from(b.is_some()), 1);
}
pub async fn measurement_and_learning_dedupe(uow: &dyn UnitOfWork) {
    let f = seed(uow).await;
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let binding = AdSetBinding {
        verified_at: None,
        verification_evidence: None,
        id: AdSetBindingId::new_v7(),
        chain: f.slot.chain.clone(),
        capability_id: f.slot.capability_id,
        account_id: "external-account".into(),
        adset_id: "external-set".into(),
        campaign_id: Some("shared-campaign".into()),
    };
    tx.studio()
        .bind_adset(binding.clone(), "binding")
        .await
        .unwrap();
    assert_eq!(
        tx.studio()
            .bind_adset(binding.clone(), "binding")
            .await
            .unwrap(),
        binding
    );
    let mut m = Measurement {
        id: MeasurementId::new_v7(),
        chain: f.slot.chain.clone(),
        evidence_key: "set/day/rev1".into(),
        publication_id: None,
        binding_id: Some(binding.id),
        window: MeasurementWindow::Hours24,
        evidence_revision: 0,
        scheduled_at: None,
        account_timezone: None,
        minor_unit_exponent: None,
        measured_at: FIXED_NOW,
        source: "meta".into(),
        raw_metrics: Default::default(),
        metric_scope: "adset".into(),
        date: Some(FIXED_NOW.date()),
        currency: Some("TRY".into()),
        status: MeasurementStatus::Failed,
        failure: None,
        rule_version: "1".into(),
    };
    assert!(tx.studio().record_measurement(m.clone()).await.unwrap());
    tx.commit().await.unwrap();
    let u = LearningUpdate {
        chain: f.slot.chain.clone(),
        evidence_key: m.evidence_key.clone(),
        alpha_delta: 0.5,
        beta_delta: 0.5,
        weight_delta: 0.1,
        derived_confidence: 0.6,
    };
    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        tx.studio()
            .apply_learning(u.clone())
            .await
            .unwrap_err()
            .code,
        ErrorCode::Conflict
    );
    drop(tx);
    m.status = MeasurementStatus::Complete;
    m.raw_metrics.insert("clicks".into(), Some(2));
    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert!(tx.studio().record_measurement(m.clone()).await.unwrap());
    assert!(!tx.studio().record_measurement(m.clone()).await.unwrap());
    assert!(tx.studio().apply_learning(u.clone()).await.unwrap());
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert!(!tx.studio().apply_learning(u).await.unwrap());
    let arm = tx.studio().insert_arm(f.arm.clone()).await.unwrap();
    assert_eq!((arm.alpha, arm.beta, arm.weight), (1.5, 1.5, 0.6));
    let h = tx
        .hypotheses()
        .list(f.slot.chain.born_version_id)
        .await
        .unwrap();
    assert_eq!(h[0].derived_confidence, Some(0.6));
    assert_eq!(h[0].prior_confidence, 0.7);
}
pub async fn files_trends_moves_and_retirement_round_trip(uow: &dyn UnitOfWork) {
    let f = seed(uow).await;
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let file = jt_app::ports::files::StoredFile {
        id: FileId::new_v7(),
        workspace_id: f.ws,
        mime: "image/png".into(),
        filename: "asset.png".into(),
        sha256: "a".repeat(64),
        created_at: FIXED_NOW,
        cleanup_due_at: None,
        deleted_at: None,
        size_bytes: 4,
    };
    tx.studio().save_file(file.clone()).await.unwrap();
    assert_eq!(
        tx.studio().get_file(file.id).await.unwrap(),
        Some(file.clone())
    );
    let trend = TrendSignal {
        id: TrendSignalId::new_v7(),
        workspace_id: f.ws,
        born_version_id: f.slot.chain.born_version_id,
        hypothesis_id: f.slot.chain.hypothesis_id,
        channel: "x".into(),
        summary: "agent observation".into(),
        source_url: None,
        observed_at: FIXED_NOW,
        actor: Actor::System {
            component: "test".into(),
        },
    };
    assert_eq!(
        tx.studio()
            .save_trend(trend.clone(), "trend")
            .await
            .unwrap(),
        trend
    );
    assert_eq!(
        tx.studio()
            .save_trend(trend.clone(), "trend")
            .await
            .unwrap(),
        trend
    );
    let b = AdSetBinding {
        verified_at: None,
        verification_evidence: None,
        id: AdSetBindingId::new_v7(),
        chain: f.slot.chain.clone(),
        capability_id: f.slot.capability_id,
        account_id: "account".into(),
        adset_id: "set".into(),
        campaign_id: None,
    };
    tx.studio().bind_adset(b.clone(), "binding").await.unwrap();
    let m = BudgetMove {
        binding_verified_at: None,
        binding_verification_evidence: None,
        id: BudgetMoveId::new_v7(),
        chain: f.slot.chain.clone(),
        binding_id: b.id,
        revision: 1,
        daily_budget_minor: 50,
        currency: "TRY".into(),
        state: jt_studio::BudgetMoveState::Queued,
        approval: None,
        reservation_id: None,
        executed_version_id: None,
    };
    assert_eq!(
        tx.studio()
            .save_budget_move(m.clone(), "move")
            .await
            .unwrap(),
        m
    );
    assert_eq!(
        tx.studio()
            .save_budget_move(m.clone(), "move")
            .await
            .unwrap(),
        m
    );
    let retired = tx
        .studio()
        .retire_slot(f.slot.id, 0, "cancelled")
        .await
        .unwrap();
    assert_eq!(retired.state, SlotState::Retired);
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert_eq!(tx.studio().get_file(file.id).await.unwrap(), Some(file));
    assert!(
        tx.studio()
            .claim_publication(FIXED_NOW)
            .await
            .unwrap()
            .is_none()
    );
}
pub async fn accepted_publish_response_lost_never_blindly_retries(uow: &dyn UnitOfWork) {
    let f = ready(uow).await;
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let a = tx
        .studio()
        .claim_publication(FIXED_NOW)
        .await
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    tx.studio()
        .finish_publication(
            a.id(),
            PublishOutcome::Unknown(jt_app::error::AppError::internal(
                "secret-token provider diagnostic",
            )),
            FIXED_NOW,
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert!(
        tx.studio()
            .claim_publication(FIXED_NOW + Duration::days(1))
            .await
            .unwrap()
            .is_none()
    );
    let receipt = jt_app::ports::connectors::PublishReceipt {
        external_id: "post".into(),
        url: None,
    };
    tx.studio()
        .finish_publication(
            a.id(),
            PublishOutcome::Succeeded(receipt.clone()),
            FIXED_NOW,
        )
        .await
        .unwrap();
    tx.studio()
        .finish_publication(a.id(), PublishOutcome::Succeeded(receipt), FIXED_NOW)
        .await
        .unwrap();
    assert_eq!(
        tx.studio()
            .get_slot(f.slot.id)
            .await
            .unwrap()
            .unwrap()
            .state,
        SlotState::Published
    );
    tx.commit().await.unwrap();
}
pub async fn budget_price_and_hypothesis_fields_round_trip(uow: &dyn UnitOfWork) {
    let f = fixture(uow).await;
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let mut h = tx
        .hypotheses()
        .list(f.slot.chain.born_version_id)
        .await
        .unwrap()
        .remove(0);
    h.cadence=serde_json::from_value(serde_json::json!({"organic":{"slots_per_week":7,"content_types":[{"key":"text","min_bps":0,"max_bps":10000}]}})).unwrap();
    tx.hypotheses()
        .upsert(f.slot.chain.born_version_id, h.clone())
        .await
        .unwrap();
    let mut b = jt_capability::BudgetItem {
        general: false,
        id: jt_capability::BudgetItemId::new_v7(),
        workspace_id: f.ws,
        name: "priced".into(),
        kind: jt_capability::BudgetKind::SmsBudget,
        unit: jt_capability::Unit::Currency("TRY".into()),
        cap: 100,
        unit_cost_minor: Some(3),
        period: jt_capability::Period::Monthly,
        strategy_version_id: Some(f.slot.chain.born_version_id.0),
        created_at: FIXED_NOW,
        retired_at: None,
    };
    tx.budget().insert_item(b.clone()).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert_eq!(tx.budget().find_item(b.id).await.unwrap(), Some(b.clone()));
    assert_eq!(
        tx.hypotheses()
            .list(f.slot.chain.born_version_id)
            .await
            .unwrap(),
        vec![h]
    );
    b.unit_cost_minor = None;
    tx.budget().update_item(b.clone()).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        tx.budget()
            .find_item(b.id)
            .await
            .unwrap()
            .unwrap()
            .unit_cost_minor,
        None
    );
}
pub async fn preopened_claim_uses_current_strategy(uow: &dyn UnitOfWork) {
    let f = ready(uow).await;
    let mut stale = uow.tenant(f.ws).await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let mut v = tx
        .strategy()
        .find(f.slot.chain.born_version_id)
        .await
        .unwrap()
        .unwrap();
    let h = tx.hypotheses().list(v.id).await.unwrap().remove(0);
    tx.strategy()
        .set_status(v.id, VersionStatus::Archived, FIXED_NOW, None)
        .await
        .unwrap();
    v.id = StrategyVersionId::new_v7();
    v.number = 2;
    tx.strategy().insert(v.clone()).await.unwrap();
    tx.hypotheses().upsert(v.id, h).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        stale
            .studio()
            .claim_publication(FIXED_NOW)
            .await
            .unwrap()
            .unwrap()
            .executed_version_id(),
        v.id
    );
}
pub async fn budget_fixture(
    uow: &dyn UnitOfWork,
) -> (Fixture, jt_capability::BudgetItem, ReserveSpend) {
    let f = fixture(uow).await;
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let b = jt_capability::BudgetItem {
        general: false,
        id: jt_capability::BudgetItemId::new_v7(),
        workspace_id: f.ws,
        name: "cap".into(),
        kind: jt_capability::BudgetKind::Cash,
        unit: jt_capability::Unit::Currency("TRY".into()),
        cap: 100,
        unit_cost_minor: Some(1),
        period: jt_capability::Period::Monthly,
        strategy_version_id: Some(f.slot.chain.born_version_id.0),
        created_at: FIXED_NOW,
        retired_at: None,
    };
    tx.budget().insert_item(b.clone()).await.unwrap();
    tx.budget().link(f.slot.capability_id, b.id).await.unwrap();
    tx.commit().await.unwrap();
    let r = ReserveSpend {
        module: None,
        campaign_id: None,
        binding_id: None,
        chain: None,
        replaces: None,
        daily_budget_minor: None,
        workspace_id: f.ws,
        capability_id: f.slot.capability_id,
        budget_item_ids: vec![b.id],
        lane: LaneKind::Organic,
        executed_version_id: f.slot.chain.born_version_id,
        amount_minor: 60,
        currency: "TRY".into(),
        evidence_key: "reserve1".into(),
        at: FIXED_NOW,
    };
    (f, b, r)
}
pub async fn reservations_are_atomic_and_settlement_is_idempotent(uow: &dyn UnitOfWork) {
    let (f, _, r) = budget_fixture(uow).await;
    let reserve = |key: &str| {
        let mut r = r.clone();
        r.evidence_key = key.into();
        async move {
            let mut tx = uow.tenant(f.ws).await.unwrap();
            let result = tx.studio_budget().reserve(r).await;
            if result.is_ok() {
                tx.commit().await.unwrap();
            }
            result
        }
    };
    let (a, b) = tokio::join!(reserve("a"), reserve("b"));
    let (saved, err) = match (a, b) {
        (Ok(saved), Err(err)) | (Err(err), Ok(saved)) => (saved, err),
        other => panic!("exactly one reservation must succeed: {other:?}"),
    };
    assert_eq!(err.code, ErrorCode::BudgetCap);
    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        tx.studio_budget()
            .reserve(saved.request.clone())
            .await
            .unwrap(),
        saved
    );
    tx.studio_budget()
        .settle(saved.id, SpendOutcome::Unknown)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let outcome = SpendOutcome::Settled {
        actual_minor: 30,
        evidence_key: "actual1".into(),
    };
    tx.studio_budget()
        .settle(saved.id, outcome.clone())
        .await
        .unwrap();
    tx.studio_budget().settle(saved.id, outcome).await.unwrap();
    tx.commit().await.unwrap();
    let mut next = r;
    next.amount_minor = 70;
    next.evidence_key = "remaining".into();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    tx.studio_budget().reserve(next).await.unwrap();
    tx.commit().await.unwrap();
}
pub async fn preopened_reservation_reads_current_cap(uow: &dyn UnitOfWork) {
    let (f, mut b, r) = budget_fixture(uow).await;
    let mut stale = uow.tenant(f.ws).await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    b.cap = 20;
    tx.budget().update_item(b).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        stale.studio_budget().reserve(r).await.unwrap_err().code,
        ErrorCode::BudgetCap
    );
}
pub async fn agent_inherits_issuer_scope_rep_has_no_studio_grants(
    uow: std::sync::Arc<dyn UnitOfWork>,
) {
    use jt_app::usecases::{api_keys, auth};
    use jt_tenancy::{Permission, SystemRole};
    let deps = crate::fakes::deps(uow.clone());
    let session = auth::register(
        &deps,
        auth::RegisterInput {
            email: "studio-owner@example.test".into(),
            password: "test password long".into(),
            display_name: "Owner".into(),
            workspace_name: "Studio".into(),
        },
    )
    .await
    .unwrap();
    let principal = auth::resolve_session(&deps, &session.token).await.unwrap();
    let ws = principal.current_workspace.unwrap();
    crate::flows::activate_workspace(&deps, ws).await;
    let ctx = jt_app::ctx::Ctx {
        workspace_id: ws,
        actor: Actor::Human {
            user_id: principal.user_id,
        },
        permissions: SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: FIXED_NOW,
        agent_connection_id: None,
    };
    let key = api_keys::create(
        &deps,
        &ctx,
        api_keys::CreateKey {
            name: "studio agent".into(),
            scopes: vec![
                "content.work".into(),
                "social.work".into(),
                "ads.work".into(),
                "materials.work".into(),
                "content.manage".into(),
                "social.manage".into(),
                "ads.manage".into(),
            ],
        },
    )
    .await
    .unwrap();
    let p = api_keys::authenticate(&deps, &key.plaintext).await.unwrap();
    assert_eq!(
        p.permissions,
        std::collections::BTreeSet::from([
            Permission::ContentWork,
            Permission::SocialWork,
            Permission::AdsWork,
            Permission::MaterialsWork,
            Permission::ContentManage,
            Permission::SocialManage,
            Permission::AdsManage
        ])
    );
    let mut tx = uow.tenant(ws).await.unwrap();
    let rep = tx.roles().find_by_key("rep").await.unwrap().unwrap();
    assert!(!rep.permissions.contains(&Permission::MaterialsWork));
    assert!(!rep.permissions.contains(&Permission::SocialManage));
    let member = tx
        .memberships()
        .find_by_user(principal.user_id)
        .await
        .unwrap()
        .unwrap();
    tx.memberships().set_role(member.id, rep.id).await.unwrap();
    tx.commit().await.unwrap();
    let p = api_keys::authenticate(&deps, &key.plaintext).await.unwrap();
    assert!(p.permissions.is_empty());
}

/// T3 metadata and lifecycle contracts run against the real RLS adapter and the fake.
pub async fn controls_approval_and_transition_are_atomic(uow: &dyn UnitOfWork) {
    let f = ready(uow).await;
    let mut r = uow.tenant(f.ws).await.unwrap();
    let v = r.strategy().lock_execution_frame().await.unwrap().unwrap();
    let approval = ApprovalReceipt {
        revision: 1,
        by: v.approved_by.unwrap(),
        at: FIXED_NOW,
        tiktok: None,
    };
    r.studio()
        .approve_target(ApprovalTarget::Slot(f.slot.id), approval.clone())
        .await
        .unwrap();
    assert_eq!(
        r.studio()
            .get_approval(ApprovalTarget::Slot(f.slot.id), 1)
            .await
            .unwrap(),
        Some(approval.clone())
    );
    // The TikTok posting screen's choice rides on the approval, and a later approval of the
    // same revision (the screen passed again) replaces it whole.
    let posted = ApprovalReceipt {
        tiktok: Some(jt_studio::TiktokPost {
            mode: jt_studio::TiktokPostMode::DirectPost,
            title: "Bugünün menüsü #yemek".into(),
            privacy_level: "MUTUAL_FOLLOW_FRIENDS".into(),
            allow_comment: true,
            allow_duet: false,
            allow_stitch: false,
            disclose_commercial: true,
            your_brand: false,
            branded_content: true,
        }),
        ..approval.clone()
    };
    r.studio()
        .approve_target(ApprovalTarget::Slot(f.slot.id), posted.clone())
        .await
        .unwrap();
    assert_eq!(
        r.studio()
            .get_approval(ApprovalTarget::Slot(f.slot.id), 1)
            .await
            .unwrap(),
        Some(posted)
    );
    r.studio()
        .approve_target(ApprovalTarget::Slot(f.slot.id), approval.clone())
        .await
        .unwrap();
    r.commit().await.unwrap();
    let b = AdSetBinding {
        verified_at: None,
        verification_evidence: None,
        id: AdSetBindingId::new_v7(),
        chain: f.slot.chain.clone(),
        capability_id: f.slot.capability_id,
        account_id: "account".into(),
        adset_id: "set".into(),
        campaign_id: None,
    };
    let m = BudgetMove {
        binding_verified_at: None,
        binding_verification_evidence: None,
        id: BudgetMoveId::new_v7(),
        chain: b.chain.clone(),
        binding_id: b.id,
        revision: 1,
        daily_budget_minor: 1,
        currency: "TRY".into(),
        state: jt_studio::BudgetMoveState::Queued,
        approval: None,
        reservation_id: None,
        executed_version_id: None,
    };
    let mut r = uow.tenant(f.ws).await.unwrap();
    r.studio()
        .bind_adset(b.clone(), "control-binding")
        .await
        .unwrap();
    r.studio()
        .save_budget_move(m.clone(), "control-move")
        .await
        .unwrap();
    r.studio()
        .approve_target(ApprovalTarget::BudgetMove(m.id), approval.clone())
        .await
        .unwrap();
    let control = BindingControl {
        resume_operation_id: None,
        binding_id: b.id,
        chain: b.chain.clone(),
        desired: jt_studio::AdStatus::Paused,
        observed: None,
        paused_by_brake: true,
        outcome: Some(jt_studio::BindingStatusOutcome::Unknown),
        at: FIXED_NOW,
    };
    r.studio_control()
        .save_binding_control(control.clone())
        .await
        .unwrap();
    r.commit().await.unwrap();
    let mut r = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        r.studio_control().binding_control(b.id).await.unwrap(),
        Some(control)
    );
    assert_eq!(r.studio().get_binding(b.id).await.unwrap(), Some(b.clone()));
    assert_eq!(r.studio().list_bindings().await.unwrap(), vec![b]);
    assert_eq!(
        r.studio()
            .get_budget_move(m.id)
            .await
            .unwrap()
            .unwrap()
            .approval,
        Some(approval)
    );
    let change = StrategyChange {
        previous: Some(v.id),
        current: None,
        kept: vec![],
        retired: vec![f.slot.chain.hypothesis_id],
        added: vec![],
        at: FIXED_NOW,
    };
    r.strategy().lock_execution_frame().await.unwrap();
    r.studio().apply_transition(&change).await.unwrap();
    drop(r); // rollback
    let mut r = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        r.studio().get_slot(f.slot.id).await.unwrap().unwrap().state,
        SlotState::Ready
    );
    r.strategy().lock_execution_frame().await.unwrap();
    r.studio().apply_transition(&change).await.unwrap();
    r.commit().await.unwrap();
    let mut r = uow.tenant(f.ws).await.unwrap();
    let retired = r.studio().get_slot(f.slot.id).await.unwrap().unwrap();
    assert_eq!(retired.state, SlotState::Retired);
    assert_eq!(
        r.studio()
            .get_budget_move(m.id)
            .await
            .unwrap()
            .unwrap()
            .state,
        jt_studio::BudgetMoveState::Cancelled
    );
    r.studio().apply_transition(&change).await.unwrap();
    assert_eq!(r.studio().get_slot(f.slot.id).await.unwrap(), Some(retired));
    assert_eq!(r.studio().get_arm(f.arm.id).await.unwrap(), Some(f.arm));
    r.commit().await.unwrap();
}

pub async fn reservation_replay_after_archive(uow: &dyn UnitOfWork) {
    let (f, _, request) = budget_fixture(uow).await;
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let saved = tx.studio_budget().reserve(request.clone()).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    tx.strategy()
        .set_status(
            request.executed_version_id,
            jt_strategy::VersionStatus::Archived,
            FIXED_NOW,
            None,
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        tx.studio_budget().reserve(request.clone()).await.unwrap(),
        saved
    );
    let mut changed = request.clone();
    changed.amount_minor += 1;
    assert_eq!(
        tx.studio_budget().reserve(changed).await.unwrap_err().code,
        ErrorCode::Conflict
    );
    drop(tx);
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let mut fresh = request;
    fresh.evidence_key = "new-after-archive".into();
    assert_eq!(
        tx.studio_budget().reserve(fresh).await.unwrap_err().code,
        ErrorCode::StrategyRequired
    );
}

pub async fn outcome_categories_survive_redaction(uow: &dyn UnitOfWork) {
    use jt_app::error::AppError;
    for (error, category) in [
        (AppError::unauthenticated("secret"), "auth"),
        (AppError::forbidden("secret"), "permission"),
        (
            AppError::upstream_unavailable("x", "secret", Some(2)),
            "throttle",
        ),
        (
            AppError::upstream_unavailable("x", "secret", None),
            "transient",
        ),
        (
            AppError::validation("secret", serde_json::json!({})),
            "permanent",
        ),
        (AppError::internal("secret"), "unknown"),
    ] {
        let f = ready(uow).await;
        let mut tx = uow.tenant(f.ws).await.unwrap();
        let a = tx
            .studio()
            .claim_publication(FIXED_NOW)
            .await
            .unwrap()
            .unwrap();
        tx.studio()
            .finish_publication(a.id(), PublishOutcome::Failed(error.clone()), FIXED_NOW)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let mut tx = uow.tenant(f.ws).await.unwrap();
        let (attempts, _) = tx.studio().slot_evidence(f.slot.id).await.unwrap();
        let evidence = serde_json::to_value(attempts[0].outcome()).unwrap();
        assert_eq!(evidence["evidence"], category);
        assert!(!evidence.to_string().contains("secret"));
        tx.studio()
            .finish_publication(a.id(), PublishOutcome::Failed(error), FIXED_NOW)
            .await
            .unwrap();
        let different = if category == "auth" {
            AppError::forbidden("other")
        } else {
            AppError::unauthenticated("other")
        };
        assert!(
            tx.studio()
                .finish_publication(a.id(), PublishOutcome::Failed(different), FIXED_NOW)
                .await
                .is_err()
        );
    }
}

/// A failed attempt keeps the provider's failure line for the owner beside its closed category;
/// the line is never part of the outcome evidence, and a replay without one keeps it.
pub async fn failure_reason_is_kept_beside_the_category(uow: &dyn UnitOfWork) {
    use jt_app::error::AppError;
    let f = ready(uow).await;
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let a = tx
        .studio()
        .claim_publication(FIXED_NOW)
        .await
        .unwrap()
        .unwrap();
    let line = "permanent: x: HTTP 402 CreditsDepleted: no credits";
    let error = AppError::validation(
        "publication failed",
        serde_json::json!({"provider_error":"permanent","provider_reason":line}),
    );
    tx.studio()
        .finish_publication(a.id(), PublishOutcome::Failed(error), FIXED_NOW)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let (attempts, _) = tx.studio().slot_evidence(f.slot.id).await.unwrap();
    assert_eq!(attempts[0].failure_reason(), Some(line));
    let evidence = serde_json::to_value(attempts[0].outcome()).unwrap();
    assert_eq!(evidence["evidence"], "permanent");
    assert!(!evidence.to_string().contains("CreditsDepleted"));
    assert_eq!(
        serde_json::to_value(&attempts[0]).unwrap()["failure_reason"],
        line
    );
    // A replay of the same category without a line keeps the one recorded.
    tx.studio()
        .finish_publication(
            a.id(),
            PublishOutcome::Failed(AppError::validation(
                "publication failed",
                serde_json::json!({"provider_error":"permanent"}),
            )),
            FIXED_NOW,
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let (attempts, _) = tx.studio().slot_evidence(f.slot.id).await.unwrap();
    assert_eq!(attempts[0].failure_reason(), Some(line));
}

pub async fn completion_time_differs_from_claim_time(uow: &dyn UnitOfWork) -> WorkspaceId {
    let f = ready(uow).await;
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let a = tx
        .studio()
        .claim_publication(FIXED_NOW)
        .await
        .unwrap()
        .unwrap();
    tx.studio()
        .finish_publication(
            a.id(),
            PublishOutcome::Unknown(jt_app::error::AppError::internal("lost")),
            FIXED_NOW + Duration::hours(1),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    tx.studio()
        .finish_publication(
            a.id(),
            PublishOutcome::Succeeded(jt_app::ports::connectors::PublishReceipt {
                external_id: "delayed".into(),
                url: None,
            }),
            FIXED_NOW + Duration::hours(2),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    tx.studio()
        .finish_publication(
            a.id(),
            PublishOutcome::Succeeded(jt_app::ports::connectors::PublishReceipt {
                external_id: "delayed".into(),
                url: None,
            }),
            FIXED_NOW + Duration::hours(3),
        )
        .await
        .unwrap();
    let entries = tx
        .ledger()
        .list(jt_app::ports::LedgerFilter {
            action_prefix: Some("studio.publish.finished".into()),
            actor_kind: None,
            agent_connection_id: None,
            limit: 10,
            before_id: None,
        })
        .await
        .unwrap();
    assert_eq!(entries[0].entry.at, FIXED_NOW + Duration::hours(2));
    let (attempts, _) = tx.studio().slot_evidence(f.slot.id).await.unwrap();
    assert_eq!(attempts[0].claimed_at(), FIXED_NOW);
    assert_eq!(
        attempts[0].observed_at(),
        Some(FIXED_NOW + Duration::hours(2))
    );
    f.ws
}

pub async fn liability_uses_each_item_period(uow: &dyn UnitOfWork) {
    use jt_capability::{BudgetItemId, Period};
    let (f, item, mut request) = budget_fixture(uow).await;
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let mut version = tx.strategy().current_approved().await.unwrap().unwrap();
    let mut hypothesis = tx.hypotheses().list(version.id).await.unwrap().remove(0);
    tx.strategy()
        .set_status(version.id, VersionStatus::Archived, FIXED_NOW, None)
        .await
        .unwrap();
    version.id = StrategyVersionId::new_v7();
    version.number += 1;
    version.sections.paid_enabled = true;
    version.sections.channels = vec![jt_strategy::ChannelChoice {
        channel: "meta_ads".into(),
        rationale: "paid contract".into(),
        group_id: None,
    }];
    version.sections.budget_frame.lanes[0].lane = LaneKind::Paid;
    hypothesis.channel = "meta_ads".into();
    hypothesis.cadence.insert(
        LaneKind::Paid,
        jt_strategy::HypothesisCadence {
            slots_per_week: 7,
            exploration_bps: 0,
            content_types: vec![jt_strategy::ContentTypeShare {
                key: "text".into(),
                min_bps: 0,
                max_bps: 10000,
            }],
        },
    );
    tx.strategy().insert(version.clone()).await.unwrap();
    tx.hypotheses()
        .upsert(version.id, hypothesis.clone())
        .await
        .unwrap();
    let mut capability=Capability::new(CapabilityId::new_v7(),f.ws,NewCapability{kind_key:"meta_ads".into(),name:"paid".into(),external_id:Some("act_contract".into()),connector_public:serde_json::json!({"access":{"scopes":["ads_read","ads_management"]}}),..Default::default()},FIXED_NOW).unwrap();
    capability.status = jt_capability::StoredStatus::Verified;
    capability.last_verified_at = Some(FIXED_NOW);
    tx.capabilities()
        .insert(capability.clone(), Some(vec![1]))
        .await
        .unwrap();
    tx.budget().link(capability.id, item.id).await.unwrap();
    let arm = Arm::new(
        ArmId::new_v7(),
        f.ws,
        ArmKey {
            hypothesis_id: hypothesis.id,
            content_type: "text".into(),
            channel: "meta_ads".into(),
            lane: LaneKind::Paid,
        },
    )
    .unwrap();
    tx.studio().insert_arm(arm.clone()).await.unwrap();
    let chain = Chain {
        workspace_id: f.ws,
        born_version_id: version.id,
        hypothesis_id: hypothesis.id,
        arm_id: arm.id,
    };
    let binding = AdSetBinding {
        id: AdSetBindingId::new_v7(),
        chain: chain.clone(),
        capability_id: capability.id,
        account_id: "act_contract".into(),
        adset_id: "set_contract".into(),
        campaign_id: None,
        verified_at: Some(FIXED_NOW),
        verification_evidence: None,
    };
    tx.studio()
        .bind_adset(binding.clone(), "paid-liability")
        .await
        .unwrap();
    request.binding_id = Some(binding.id);
    request.chain = Some(chain);
    request.capability_id = capability.id;
    request.lane = LaneKind::Paid;
    request.executed_version_id = version.id;
    let mut daily = item.clone();
    daily.id = BudgetItemId::new_v7();
    daily.period = Period::Daily;
    daily.cap = 10;
    let mut total = item.clone();
    total.id = BudgetItemId::new_v7();
    total.period = Period::Total;
    for b in [&daily, &total] {
        tx.budget().insert_item(b.clone()).await.unwrap();
        tx.budget().link(request.capability_id, b.id).await.unwrap();
        request.budget_item_ids.push(b.id);
    }
    request.daily_budget_minor = Some(10);
    request.amount_minor = 100; // Oct 22 through Oct 31 inclusive.
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let saved = tx.studio_budget().reserve(request.clone()).await.unwrap();
    assert_eq!(saved.item_amounts[&daily.id], 10);
    assert_eq!(saved.item_amounts[&item.id], 100);
    assert_eq!(saved.item_amounts[&total.id], 100);
    tx.studio_budget()
        .settle(saved.id, SpendOutcome::Unknown)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        tx.studio_budget().reserve(request.clone()).await.unwrap(),
        saved
    );
    request.evidence_key = "second-liability".into();
    assert_eq!(
        tx.studio_budget()
            .reserve(request.clone())
            .await
            .unwrap_err()
            .code,
        ErrorCode::BudgetCap
    );
    drop(tx);
    let mut tx = uow.tenant(f.ws).await.unwrap();
    tx.studio_budget()
        .settle(saved.id, SpendOutcome::Refused)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    tx.studio_budget().reserve(request).await.unwrap();
}

pub async fn binding_refresh_invalidates_old_intents(uow: &dyn UnitOfWork) {
    let f = ready(uow).await;
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let mut c = tx
        .capabilities()
        .find(f.slot.capability_id)
        .await
        .unwrap()
        .unwrap();
    c.external_id = Some("account".into());
    c.last_verified_at = Some(FIXED_NOW);
    tx.capabilities().update(c.clone()).await.unwrap();
    let b = AdSetBinding {
        id: AdSetBindingId::new_v7(),
        chain: f.slot.chain.clone(),
        capability_id: c.id,
        account_id: "account".into(),
        adset_id: "set".into(),
        campaign_id: None,
        verified_at: None,
        verification_evidence: None,
    };
    let original = tx
        .studio()
        .bind_adset(b.clone(), "original-binding")
        .await
        .unwrap();
    let m = BudgetMove {
        binding_verified_at: None,
        binding_verification_evidence: None,
        id: BudgetMoveId::new_v7(),
        chain: b.chain.clone(),
        binding_id: b.id,
        revision: 1,
        daily_budget_minor: 10,
        currency: "TRY".into(),
        state: jt_studio::BudgetMoveState::Queued,
        approval: None,
        reservation_id: None,
        executed_version_id: None,
    };
    tx.studio()
        .save_budget_move(m.clone(), "old-move")
        .await
        .unwrap();
    let v = tx.strategy().lock_execution_frame().await.unwrap().unwrap();
    tx.studio()
        .approve_target(
            ApprovalTarget::BudgetMove(m.id),
            ApprovalReceipt {
                revision: 1,
                by: v.approved_by.unwrap(),
                at: FIXED_NOW,
                tiktok: None,
            },
        )
        .await
        .unwrap();
    tx.studio_control()
        .save_binding_control(BindingControl {
            binding_id: b.id,
            chain: b.chain.clone(),
            desired: jt_studio::AdStatus::Active,
            observed: None,
            paused_by_brake: true,
            outcome: Some(jt_studio::BindingStatusOutcome::Unknown),
            at: FIXED_NOW,
            resume_operation_id: Some(ReservationId::new_v7()),
        })
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    c.last_verified_at = Some(FIXED_NOW + Duration::hours(1));
    tx.capabilities().update(c).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let rebound = tx
        .studio()
        .bind_adset(b.clone(), "explicit-rebind")
        .await
        .unwrap();
    assert_eq!(rebound.verified_at, Some(FIXED_NOW + Duration::hours(1)));
    let old_move = tx.studio().get_budget_move(m.id).await.unwrap().unwrap();
    assert!(old_move.matches_binding_generation(&original));
    assert!(!old_move.matches_binding_generation(&rebound));
    assert!(
        tx.studio()
            .get_approval(ApprovalTarget::BudgetMove(m.id), 1)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        tx.studio_control()
            .binding_control(b.id)
            .await
            .unwrap()
            .is_none()
    );
    let mut changed_identity = rebound.clone();
    changed_identity.account_id = "different-account".into();
    assert!(
        tx.studio()
            .bind_adset(changed_identity, "wrong-identity")
            .await
            .is_err()
    );
    assert_eq!(
        tx.studio()
            .get_budget_move(m.id)
            .await
            .unwrap()
            .unwrap()
            .state,
        jt_studio::BudgetMoveState::Cancelled
    );
    assert_eq!(
        tx.studio()
            .bind_adset(b.clone(), "original-binding")
            .await
            .unwrap(),
        original
    );
    assert_eq!(
        tx.studio().bind_adset(b, "explicit-rebind").await.unwrap(),
        rebound
    );
    assert_eq!(
        tx.studio().get_binding(rebound.id).await.unwrap(),
        Some(rebound)
    );
    tx.commit().await.unwrap();
}

/// A post settled under a provisional receipt (no page: TikTok's publish id) takes its public
/// receipt once (`upgrade_receipt`): the attempt's evidence and its publication's id and page
/// change together, `studio.publish.public_id` is written, the same receipt again changes
/// nothing; `attempt_by_receipt` finds the attempt by its observed receipt, then by its settled
/// one, and never another capability's.
pub async fn receipt_upgrade_and_lookup(uow: &dyn UnitOfWork) {
    use jt_app::ports::connectors::PublishReceipt;
    let f = ready(uow).await;
    let cap = f.slot.capability_id;
    let provisional = PublishReceipt {
        external_id: "v_pub_file~v2-1.7".into(),
        url: None,
    };
    let public = PublishReceipt {
        external_id: "7300000000000000001".into(),
        url: Some(
            "https://www.tiktok.com/@jeeta_test/video/7300000000000000001"
                .parse()
                .unwrap(),
        ),
    };
    let mut tx = uow.tenant(f.ws).await.unwrap();
    let a = tx
        .studio()
        .claim_publication(FIXED_NOW)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        tx.studio()
            .attempt_by_receipt(cap, &provisional.external_id)
            .await
            .unwrap(),
        None
    );
    tx.studio()
        .finish_publication(
            a.id(),
            PublishOutcome::Observed(provisional.clone()),
            FIXED_NOW,
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = uow.tenant(f.ws).await.unwrap();
    let observed = tx
        .studio()
        .attempt_by_receipt(cap, &provisional.external_id)
        .await
        .unwrap()
        .expect("found by its observed receipt");
    assert_eq!(observed.id(), a.id());
    assert_eq!(
        tx.studio()
            .attempt_by_receipt(CapabilityId::new_v7(), &provisional.external_id)
            .await
            .unwrap(),
        None
    );
    tx.studio()
        .finish_publication(
            a.id(),
            PublishOutcome::Succeeded(provisional.clone()),
            FIXED_NOW + Duration::minutes(15),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        tx.studio()
            .attempt_by_receipt(cap, &provisional.external_id)
            .await
            .unwrap()
            .map(|a| a.id()),
        Some(a.id())
    );
    let at = FIXED_NOW + Duration::minutes(40);
    assert!(
        tx.studio()
            .upgrade_receipt(a.id(), public.clone(), at)
            .await
            .unwrap()
    );
    tx.commit().await.unwrap();

    let mut tx = uow.tenant(f.ws).await.unwrap();
    let (attempts, _) = tx.studio().slot_evidence(f.slot.id).await.unwrap();
    assert_eq!(
        attempts[0].outcome(),
        Some(&jt_studio::PublishOutcome::Succeeded(public.clone()))
    );
    let publications = tx.studio().list_publications().await.unwrap();
    assert_eq!(publications.len(), 1);
    assert_eq!(publications[0].external_id, public.external_id);
    assert_eq!(publications[0].url, public.url);
    assert_eq!(publications[0].attempt_id, a.id());
    assert_eq!(
        tx.studio()
            .attempt_by_receipt(cap, &public.external_id)
            .await
            .unwrap()
            .map(|a| a.id()),
        Some(a.id())
    );
    assert_eq!(
        tx.studio()
            .attempt_by_receipt(cap, &provisional.external_id)
            .await
            .unwrap(),
        None
    );
    let upgrades = tx
        .ledger()
        .list(jt_app::ports::LedgerFilter {
            action_prefix: Some("studio.publish.public_id".into()),
            actor_kind: None,
            agent_connection_id: None,
            limit: 10,
            before_id: None,
        })
        .await
        .unwrap();
    assert_eq!(upgrades.len(), 1);
    assert_eq!(upgrades[0].entry.at, at);
    // The same receipt again: nothing changes, nothing is written; another one is refused.
    assert!(
        !tx.studio()
            .upgrade_receipt(a.id(), public.clone(), at + Duration::hours(1))
            .await
            .unwrap()
    );
    let other = PublishReceipt {
        external_id: "7300000000000000002".into(),
        url: None,
    };
    assert!(
        tx.studio()
            .upgrade_receipt(a.id(), other, at)
            .await
            .is_err()
    );
    drop(tx);
    batch_reads_agree(uow, f.ws, &[f.slot.id, jt_studio::SlotId::new_v7()]).await;
}

/// The content page's reads of a set of planned posts, one read per kind, answer what the
/// one-slot reads answer: the slots, their approvals at their revisions, their attempts and
/// measurements, their publications and their posts (a slot not stored is in none).
pub async fn batch_reads_agree(uow: &dyn UnitOfWork, ws: WorkspaceId, slots: &[SlotId]) {
    let mut tx = uow.tenant(ws).await.unwrap();
    let (mut stored, mut approvals, mut attempts, mut measurements, mut posts) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for id in slots {
        if let Some(s) = tx.studio().get_slot(*id).await.unwrap() {
            if let Some(a) = tx
                .studio()
                .get_approval(ApprovalTarget::Slot(s.id), s.revision)
                .await
                .unwrap()
            {
                approvals.push((s.id, a));
            }
            stored.push(s);
        }
        let (a, m) = tx.studio().slot_evidence(*id).await.unwrap();
        attempts.extend(a);
        measurements.extend(m);
        if let Some(p) = tx.studio_posts().get_post(*id).await.unwrap() {
            posts.push(p);
        }
    }
    stored.sort_by_key(|s| s.id);
    approvals.sort_by_key(|(id, _)| *id);
    attempts.sort_by_key(|a| a.id());
    measurements.sort_by_key(|m| m.id);
    posts.sort_by_key(|p| p.slot_id);
    assert!(!stored.is_empty(), "the check reads a stored slot");
    assert_eq!(tx.studio().get_slots(slots).await.unwrap(), stored);
    let revisions: Vec<(SlotId, u64)> = stored.iter().map(|s| (s.id, s.revision)).collect();
    assert_eq!(
        tx.studio().slot_approvals(&revisions).await.unwrap(),
        approvals
    );
    assert_eq!(
        tx.studio().slots_evidence(slots).await.unwrap(),
        (attempts, measurements)
    );
    let mut publications: Vec<Publication> = tx
        .studio()
        .list_publications()
        .await
        .unwrap()
        .into_iter()
        .filter(|p| slots.contains(&p.slot_id))
        .collect();
    publications.sort_by_key(|p| p.id);
    assert_eq!(
        tx.studio().publications_of(slots).await.unwrap(),
        publications
    );
    let ids: Vec<_> = publications.iter().map(|p| p.id).collect();
    assert_eq!(
        tx.studio().get_publications(&ids).await.unwrap(),
        publications
    );
    assert_eq!(tx.studio_posts().get_posts(slots).await.unwrap(), posts);
    assert!(tx.studio().get_slots(&[]).await.unwrap().is_empty());
}

/// [`seed_material`] with its bytes stored in `files` (a small PNG), so that a piece may show it
/// through `studio.piece_submit`, which checks the bytes against the file's record.
pub async fn stored_material(
    uow: &dyn UnitOfWork,
    files: &dyn jt_app::ports::files::FileStore,
    ws: WorkspaceId,
) -> jt_studio::Material {
    let olay = confirmed_olay(ws);
    let file = files
        .put(
            ws,
            FileId::new_v7(),
            jt_studio::MediaUpload {
                bytes: b"\x89PNG\r\n\x1a\nmaterial".to_vec(),
                mime: "image/png".into(),
                filename: "material.png".into(),
            },
        )
        .await
        .unwrap();
    let material = eligible_material(&olay, file.id);
    let mut tx = uow.tenant(ws).await.unwrap();
    tx.studio().save_file(file).await.unwrap();
    tx.studio_materials().insert_olay(olay).await.unwrap();
    tx.studio_materials()
        .insert_material(material.clone())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    material
}

/// Makes `f`'s workspace (from [`ready`] or [`ready_in`]) able to take planned posts (spec
/// 2026-11-03 §14): a second strategy version, now in force, chooses the X channel and keeps the
/// hypothesis, which posts organic `text` on any channel; the X capability is verified at
/// `verified_at` with a write credential sealed by `seal`. Answers the version in force. The
/// caller's connector registry needs an X publisher for the channel to take posts.
pub async fn make_postable(
    uow: &dyn UnitOfWork,
    f: &Fixture,
    seal: &dyn jt_app::ports::SecretBox,
    verified_at: OffsetDateTime,
) -> StrategyVersionId {
    let mut r = uow.tenant(f.ws).await.unwrap();
    let mut v = r
        .strategy()
        .find(f.slot.chain.born_version_id)
        .await
        .unwrap()
        .unwrap();
    let user = v.approved_by.unwrap();
    let mut h = r.hypotheses().list(v.id).await.unwrap().remove(0);
    r.strategy()
        .set_status(v.id, VersionStatus::Archived, FIXED_NOW, Some(user))
        .await
        .unwrap();
    v.id = StrategyVersionId::new_v7();
    v.number = 2;
    v.sections.channels = vec![jt_strategy::ChannelChoice {
        channel: "x".into(),
        rationale: "test".into(),
        group_id: None,
    }];
    h.channel = "any".into();
    h.cadence.insert(
        LaneKind::Organic,
        jt_strategy::HypothesisCadence {
            slots_per_week: 7,
            exploration_bps: 0,
            content_types: vec![jt_strategy::ContentTypeShare {
                key: "text".into(),
                min_bps: 0,
                max_bps: 10000,
            }],
        },
    );
    r.strategy().insert(v.clone()).await.unwrap();
    r.hypotheses().upsert(v.id, h).await.unwrap();
    let mut c = r
        .capabilities()
        .find(f.slot.capability_id)
        .await
        .unwrap()
        .unwrap();
    c.status = jt_capability::StoredStatus::Verified;
    c.last_verified_at = Some(verified_at);
    c.connector_public =
        serde_json::json!({"access":{"scopes":["tweet.read","tweet.write"],"expires_at":null}});
    r.capabilities().update(c.clone()).await.unwrap();
    let credential = jt_connector::Credential::OAuth {
        access_token: "test".into(),
        refresh_token: None,
        expires_at: None,
        scopes: vec!["tweet.read".into(), "tweet.write".into()],
    };
    let sealed = seal
        .seal(f.ws, &serde_json::to_vec(&credential).unwrap())
        .unwrap();
    r.capabilities()
        .set_sealed(c.id, Some(sealed), verified_at)
        .await
        .unwrap();
    r.commit().await.unwrap();
    v.id
}

/// Gives `f`'s stored slot a planned post (spec 2026-11-03 D20), as an answered package would: a
/// feed post at the slot's time on its channel, about nothing specific, showing the workspace's
/// first material, from an answered floor request. The planner then leaves the slot to its post's
/// grace instead of retiring it as one of the weekly quotas' (D34).
pub async fn attach_post(uow: &dyn UnitOfWork, f: &Fixture) -> jt_studio::PlannedPost {
    let mut r = uow.tenant(f.ws).await.unwrap();
    let material = r.studio_materials().list_materials().await.unwrap()[0].id;
    let request = jt_studio::PackageRequest {
        id: jt_studio::PackageRequestId::new_v7(),
        workspace_id: f.ws,
        key: jt_studio::floor_package_key(f.slot.capability_id, f.slot.scheduled_at.date()),
        trigger: jt_studio::PackageTrigger::Floor,
        status: jt_studio::PackageStatus::Answered,
        olay_id: None,
        occasion: None,
        year: None,
        capability_id: Some(f.slot.capability_id),
        material_ids: vec![material],
        best_formats: Vec::new(),
        hints: jt_studio::PackageHints {
            max_posts: Some(1),
            ..Default::default()
        },
        created_at: FIXED_NOW,
        answered_at: Some(FIXED_NOW),
        closed_at: None,
    };
    assert!(
        r.studio_posts()
            .insert_package_request(request.clone())
            .await
            .unwrap()
    );
    let post = jt_studio::PlannedPost {
        slot_id: f.slot.id,
        workspace_id: f.ws,
        format: jt_studio::PostFormat::FeedPost,
        capability_id: f.slot.capability_id,
        publish_at: f.slot.scheduled_at,
        prep_start_at: f.slot.scheduled_at - Duration::hours(24),
        grace_until: f.slot.scheduled_at + Duration::hours(6),
        olay_id: None,
        package_request_id: request.id,
        material_ids: vec![material],
        subject: jt_studio::Subject::Generic,
        hypothesis_id: f.slot.chain.hypothesis_id,
        content_type: "text".into(),
        retired: None,
        created_at: FIXED_NOW,
        acknowledged: None,
    };
    r.studio_posts().insert_post(post.clone()).await.unwrap();
    r.commit().await.unwrap();
    post
}
