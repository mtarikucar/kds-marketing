//! External-agent generation must preserve source identity, revision and consent boundaries.
#[path = "support/studio_acceptance.rs"]
mod acceptance;
use acceptance::{publishing_world, world::World};
use base64::{Engine, engine::general_purpose::STANDARD};
use jt_app::{
    ctx::Ctx,
    error::ErrorCode,
    ports::material_productions::ProductionStatus,
    usecases::materials::{files, library},
};
use jt_ledger::Actor;
use jt_studio::{Depicts, Material, SharePermission};
use jt_tenancy::AgentConnectionId;
use serde_json::{Value, json};
fn input<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}
fn agent(w: &World) -> Ctx {
    let connection_id = AgentConnectionId::new_v7();
    let Actor::Human { user_id } = w.ctx.actor else {
        panic!()
    };
    Ctx {
        actor: Actor::Agent {
            connection_id,
            user_id,
        },
        agent_connection_id: Some(connection_id),
        ..w.ctx.clone()
    }
}
async fn material(w: &World, name: &str, ai: bool) -> Material {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(name.as_bytes());
    let file=files::file_upload(&w.d,&w.ctx,input(json!({"request_key":format!("file-{name}"),"filename":"source.png","mime":"image/png","content":{"kind":"bytes_base64","data":STANDARD.encode(bytes)}}))).await.unwrap();
    library::material_add(&w.d,&w.ctx,input(json!({"request_key":name,"file_id":file.id,"origin":if ai{json!({"kind":"ai_generated","generator":"external-agent"})}else{json!({"kind":"real"})},"genel":true,"share":"shareable","quality":"publishable","depicts":if ai{json!([])}else{json!(["face"])}}))).await.unwrap().material
}
async fn request(
    w: &World,
    m: &Material,
) -> jt_app::ports::material_productions::MaterialProduction {
    library::material_production_request(&w.d,&w.ctx,input(json!({"request_key":"derivative","kind":"poster","instructions":"Make an event poster from this photo","sources":[{"material_id":m.id,"expected_revision":m.revision}]}))).await.unwrap()
}
#[tokio::test]
async fn generation_keeps_originals_and_requires_new_output_approval() {
    let (w, _) = publishing_world().await;
    let source = material(&w, "source", false).await;
    let p = request(&w, &source).await;
    assert_eq!(
        request(&w, &source).await.id,
        p.id,
        "request replay returns same task"
    );
    let a = agent(&w);
    let claim = library::material_production_claim(
        &w.d,
        &a,
        input(json!({"production_id":p.id,"expected_revision":p.revision})),
    )
    .await
    .unwrap();
    let output = material(&w, "output", true).await;
    let other = agent(&w);
    let err=library::material_production_complete(&w.d,&other,input(json!({"production_id":p.id,"expected_revision":claim.production.revision,"claim_token":claim.claim_token,"output_material_id":output.id}))).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Conflict, "claim bound to owning agent");
    let done=library::material_production_complete(&w.d,&a,input(json!({"production_id":p.id,"expected_revision":claim.production.revision,"claim_token":claim.claim_token,"output_material_id":output.id}))).await.unwrap();
    assert_eq!(done.status, ProductionStatus::Completed);
    let mut r = w.d.uow.tenant(w.ctx.workspace_id).await.unwrap();
    assert_eq!(
        r.studio_materials()
            .get_material(source.id)
            .await
            .unwrap()
            .unwrap(),
        source
    );
    let derived = r
        .studio_materials()
        .get_material(output.id)
        .await
        .unwrap()
        .unwrap();
    assert!(derived.share.is_none());
    assert!(derived.tags_reviewed_by.is_none());
    assert!(derived.tags.depicts.contains(&Depicts::Face));
    assert!(derived.captured_at.is_none());
}
/// The picture a product is always made from reaches the agent with the claim, until it is taken
/// back or its file goes; a video is no example.
#[tokio::test]
async fn a_claim_names_the_fixed_picture_of_each_product() {
    let (w, _) = publishing_world().await;
    let source = material(&w, "source", false).await;
    let tag = async |m: &Material, reference: Value| {
        library::material_tag(
            &w.d,
            &w.ctx,
            input(json!({"material_id":m.id,"expected_revision":m.revision,"reference":reference})),
        )
        .await
    };
    let kept = tag(&source, json!("  Çift figürü ")).await.unwrap();
    assert_eq!(kept.reference.as_deref(), Some("Çift figürü"));
    assert!(tag(&kept, json!("x".repeat(81))).await.is_err());
    let p = request(&w, &kept).await;
    let claim = library::material_production_claim(
        &w.d,
        &agent(&w),
        input(json!({"production_id":p.id,"expected_revision":p.revision})),
    )
    .await
    .unwrap();
    let named: Vec<_> = claim
        .references
        .iter()
        .map(|x| (x.name.as_str(), x.material_id))
        .collect();
    assert_eq!(named, [("Çift figürü", source.id)]);
    let list = async || {
        library::materials_list(&w.d, &w.ctx, input(json!({"state":"reference"})))
            .await
            .unwrap()
            .total
    };
    assert_eq!(list().await, 1);
    let none = tag(&kept, Value::Null).await.unwrap();
    assert_eq!(none.reference, None);
    assert_eq!(list().await, 0);
}
#[tokio::test]
async fn stale_sources_and_human_claims_are_refused() {
    let (w, _) = publishing_world().await;
    let source = material(&w, "source", false).await;
    let p = request(&w, &source).await;
    assert_eq!(
        library::material_production_claim(
            &w.d,
            &w.ctx,
            input(json!({"production_id":p.id,"expected_revision":p.revision}))
        )
        .await
        .unwrap_err()
        .code,
        ErrorCode::Forbidden
    );
    library::material_permission(&w.d,&w.ctx,input(json!({"material_id":source.id,"expected_revision":source.revision,"permission":"not_shareable"}))).await.unwrap();
    assert_eq!(
        library::material_production_claim(
            &w.d,
            &agent(&w),
            input(json!({"production_id":p.id,"expected_revision":p.revision}))
        )
        .await
        .unwrap_err()
        .code,
        ErrorCode::Conflict
    );
}
#[tokio::test]
async fn revoked_source_blocks_even_reapproved_output_and_erasure_redacts_requests() {
    let (w, _) = publishing_world().await;
    let source = material(&w, "source", false).await;
    let p = request(&w, &source).await;
    let a = agent(&w);
    let claim = library::material_production_claim(
        &w.d,
        &a,
        input(json!({"production_id":p.id,"expected_revision":p.revision})),
    )
    .await
    .unwrap();
    let output = material(&w, "output", true).await;
    library::material_production_complete(&w.d,&a,input(json!({"production_id":p.id,"expected_revision":claim.production.revision,"claim_token":claim.claim_token,"output_material_id":output.id}))).await.unwrap();
    let mut r = w.d.uow.tenant(w.ctx.workspace_id).await.unwrap();
    r.studio_control().lock_control().await.unwrap();
    let mut changed = source.clone();
    changed.share.as_mut().unwrap().permission = SharePermission::NotShareable;
    changed.revision += 1;
    r.studio_materials()
        .update_material(changed, source.revision)
        .await
        .unwrap();
    assert!(
        library::blocked_derivatives(r.as_mut())
            .await
            .unwrap()
            .contains(&output.id)
    );
    library::invalidate_material_productions(r.as_mut(), source.id, w.ctx.now, true)
        .await
        .unwrap();
    let stored = r
        .studio_productions()
        .get_production(p.id)
        .await
        .unwrap()
        .unwrap();
    assert!(stored.production.instructions.is_empty());
    assert!(stored.lease.is_none());
    assert!(
        r.studio_materials()
            .get_material(output.id)
            .await
            .unwrap()
            .unwrap()
            .share
            .is_none()
    );
    r.commit().await.unwrap();
}
#[tokio::test]
async fn agents_cannot_request_and_duplicate_sources_are_rejected() {
    let (w, _) = publishing_world().await;
    let m = material(&w, "source", false).await;
    let v = json!({"request_key":"x","kind":"crop","instructions":"crop to square","sources":[{"material_id":m.id,"expected_revision":m.revision}]});
    assert_eq!(
        library::material_production_request(&w.d, &agent(&w), input(v.clone()))
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );
    let mut duplicated = v;
    duplicated["sources"]
        .as_array_mut()
        .unwrap()
        .push(json!({"material_id":m.id,"expected_revision":m.revision}));
    assert_eq!(
        library::material_production_request(&w.d, &w.ctx, input(duplicated))
            .await
            .unwrap_err()
            .code,
        ErrorCode::Validation
    );
}

#[tokio::test]
async fn source_analysis_revision_change_ends_the_task_instead_of_polling_forever() {
    let (w, _) = publishing_world().await;
    let source = material(&w, "source", false).await;
    let p = request(&w, &source).await;
    let mut r = w.d.uow.tenant(w.ctx.workspace_id).await.unwrap();
    r.studio_control().lock_control().await.unwrap();
    let mut changed = source.clone();
    changed.title = "analyzed title".into();
    changed.revision += 1;
    r.studio_materials()
        .update_material(changed, source.revision)
        .await
        .unwrap();
    r.commit().await.unwrap();
    let error = library::material_production_claim(
        &w.d,
        &agent(&w),
        input(json!({"production_id":p.id,"expected_revision":p.revision})),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    let mut r = w.d.uow.tenant(w.ctx.workspace_id).await.unwrap();
    let row = r
        .studio_productions()
        .get_production(p.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.production.status, ProductionStatus::Failed);
    assert_eq!(
        row.production.last_error_code.as_deref(),
        Some("source_changed")
    );
    assert!(!row.claimable(w.ctx.now));
}

#[tokio::test]
async fn setting_a_derivative_permission_does_not_rewrite_its_own_result() {
    let (w, _) = publishing_world().await;
    let source = material(&w, "source", false).await;
    let p = request(&w, &source).await;
    let a = agent(&w);
    let claim = library::material_production_claim(
        &w.d,
        &a,
        input(json!({"production_id":p.id,"expected_revision":p.revision})),
    )
    .await
    .unwrap();
    let output = material(&w, "output", true).await;
    library::material_production_complete(&w.d, &a, input(json!({"production_id":p.id,"expected_revision":claim.production.revision,"claim_token":claim.claim_token,"output_material_id":output.id}))).await.unwrap();
    let changed = library::material_permission(&w.d, &w.ctx, input(json!({"material_id":output.id,"expected_revision":output.revision+1,"permission":"not_shareable"}))).await.unwrap();
    let mut r = w.d.uow.tenant(w.ctx.workspace_id).await.unwrap();
    let stored = r
        .studio_materials()
        .get_material(output.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        changed, stored,
        "returned material must reflect exact stored revision and permission"
    );
    assert_eq!(
        stored.share.unwrap().permission,
        SharePermission::NotShareable
    );
}

#[tokio::test]
async fn linking_derivative_resets_old_analysis_and_cancels_downstream_requests() {
    use jt_app::ports::materials::{AnalysisStatus, DateSource};
    let (w, _) = publishing_world().await;
    let source = material(&w, "source", false).await;
    let p = request(&w, &source).await;
    let a = agent(&w);
    let claim = library::material_production_claim(
        &w.d,
        &a,
        input(json!({"production_id":p.id,"expected_revision":p.revision})),
    )
    .await
    .unwrap();
    let output = material(&w, "output", true).await;
    let output = library::material_tag(&w.d, &w.ctx, input(json!({"material_id":output.id,"expected_revision":output.revision,"captured_at":"2026-10-10T12:00:00Z"}))).await.unwrap();
    let downstream = library::material_production_request(&w.d, &w.ctx, input(json!({"request_key":"downstream","kind":"crop","instructions":"crop output","sources":[{"material_id":output.id,"expected_revision":output.revision}]}))).await.unwrap();
    let old_claim = library::material_analysis_claim(
        &w.d,
        &a,
        input(json!({"material_id":output.id,"expected_revision":output.revision})),
    )
    .await
    .unwrap();
    let mut r = w.d.uow.tenant(w.ctx.workspace_id).await.unwrap();
    let mut meta = r
        .studio_materials()
        .get_intelligence(output.id)
        .await
        .unwrap()
        .unwrap();
    meta.intelligence.description = "Owner correction".into();
    meta.intelligence.group_name = Some("Campaign".into());
    meta.intelligence
        .manual_fields
        .extend(["description".into(), "group_name".into()]);
    r.studio_materials().save_intelligence(meta).await.unwrap();
    r.commit().await.unwrap();
    library::material_production_complete(&w.d, &a, input(json!({"production_id":p.id,"expected_revision":claim.production.revision,"claim_token":claim.claim_token,"output_material_id":output.id}))).await.unwrap();
    let updated =
        library::material_intelligence_get(&w.d, &w.ctx, input(json!({"material_id":output.id})))
            .await
            .unwrap();
    assert_eq!(updated.intelligence.status, AnalysisStatus::Pending);
    assert_eq!(updated.intelligence.date_source, DateSource::Unknown);
    assert!(updated.material.captured_at.is_none());
    assert!(updated.intelligence.analyzed_revision.is_none());
    assert!(updated.intelligence.analyzed_at.is_none());
    assert_eq!(updated.intelligence.description, "Owner correction");
    assert_eq!(updated.intelligence.group_name.as_deref(), Some("Campaign"));
    assert!(updated.intelligence.manual_fields.contains("captured_at"));
    let stale = library::material_analysis_complete(&w.d, &a, input(json!({"material_id":output.id,"expected_revision":updated.material.revision,"claim_token":old_claim.claim_token,"description":"stale","labels":[],"date_source":"unknown"}))).await.unwrap_err();
    assert_eq!(stale.code, ErrorCode::Conflict);
    let mut r = w.d.uow.tenant(w.ctx.workspace_id).await.unwrap();
    assert_eq!(
        r.studio_productions()
            .get_production(downstream.id)
            .await
            .unwrap()
            .unwrap()
            .production
            .status,
        ProductionStatus::Cancelled
    );
    drop(r);
    let new_claim = library::material_analysis_claim(
        &w.d,
        &a,
        input(json!({"material_id":output.id,"expected_revision":updated.material.revision})),
    )
    .await
    .unwrap();
    let analyzed = library::material_analysis_complete(&w.d, &a, input(json!({"material_id":output.id,"expected_revision":updated.material.revision,"claim_token":new_claim.claim_token,"description":"fresh","labels":[],"captured_at":"2026-10-10T12:00:00Z","date_source":"agent_inferred"}))).await.unwrap();
    assert!(analyzed.material.captured_at.is_none());
    assert_eq!(analyzed.intelligence.date_source, DateSource::Unknown);
    assert_eq!(analyzed.intelligence.description, "Owner correction");
}

/// Review fix 7: a material nobody filed is no derivative's source: a request naming it is
/// refused, and a derivative of a source that is unfiled is blocked.
#[tokio::test]
async fn an_unfiled_material_is_no_derivatives_source() {
    let (w, _) = publishing_world().await;
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(b"unfiled");
    let file = files::file_upload(
        &w.d,
        &w.ctx,
        input(
            json!({"request_key":"file-unfiled","filename":"u.png","mime":"image/png",
            "content":{"kind":"bytes_base64","data":STANDARD.encode(bytes)}}),
        ),
    )
    .await
    .unwrap();
    let dropped = library::material_add(
        &w.d,
        &w.ctx,
        input(json!({"request_key":"unfiled","file_id":file.id,"origin":{"kind":"real"}})),
    )
    .await
    .unwrap()
    .material;
    assert!(dropped.is_unfiled());
    // Even with a share permission a person gave it, it is filed first.
    let shared = library::material_permission(
        &w.d,
        &w.ctx,
        input(
            json!({"material_id":dropped.id,"expected_revision":dropped.revision,
            "permission":"shareable"}),
        ),
    )
    .await
    .unwrap();
    let e = library::material_production_request(
        &w.d,
        &w.ctx,
        input(json!({"request_key":"from-unfiled","kind":"poster",
            "instructions":"Make a poster","sources":[{"material_id":shared.id,
            "expected_revision":shared.revision}]})),
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
    assert_eq!(e.details["reason"], "material_unfiled");
    // A derivative whose source is unfiled (stored so before this rule) is blocked.
    let source = material(&w, "source", false).await;
    let p = request(&w, &source).await;
    let a = agent(&w);
    let claim = library::material_production_claim(
        &w.d,
        &a,
        input(json!({"production_id":p.id,"expected_revision":p.revision})),
    )
    .await
    .unwrap();
    let output = material(&w, "output", true).await;
    library::material_production_complete(&w.d,&a,input(json!({"production_id":p.id,"expected_revision":claim.production.revision,"claim_token":claim.claim_token,"output_material_id":output.id}))).await.unwrap();
    let mut r = w.d.uow.tenant(w.ctx.workspace_id).await.unwrap();
    r.studio_control().lock_control().await.unwrap();
    assert!(
        !library::blocked_derivatives(r.as_mut())
            .await
            .unwrap()
            .contains(&output.id)
    );
    let mut unfiled = r
        .studio_materials()
        .get_material(source.id)
        .await
        .unwrap()
        .unwrap();
    let revision = unfiled.revision;
    unfiled.binding = jt_studio::Binding::Unfiled;
    unfiled.freed = None;
    unfiled.revision += 1;
    r.studio_materials()
        .update_material(unfiled, revision)
        .await
        .unwrap();
    assert!(
        library::blocked_derivatives(r.as_mut())
            .await
            .unwrap()
            .contains(&output.id)
    );
}

/// Called off from the list of jobs: the agent that ran it delivers nothing more.
#[tokio::test]
async fn a_production_called_off_takes_the_claim_away() {
    use jt_app::usecases::services::{self, CancelInput, JobSource, JobState, JobsInput};
    let (w, _) = publishing_world().await;
    let source = material(&w, "source", false).await;
    let p = request(&w, &source).await;
    let a = agent(&w);
    let claim = library::material_production_claim(
        &w.d,
        &a,
        input(json!({"production_id":p.id,"expected_revision":p.revision})),
    )
    .await
    .unwrap();
    let listed = services::jobs(&w.d, &w.ctx, JobsInput::default())
        .await
        .unwrap();
    let job = listed.jobs.iter().find(|j| j.id == p.id).unwrap();
    assert_eq!(
        (job.source, job.state, job.can_cancel),
        (JobSource::Production, JobState::Accepted, true)
    );
    let off = || CancelInput {
        id: p.id,
        source: Some(JobSource::Production),
    };
    let out = services::job_cancel(&w.d, &w.ctx, off()).await.unwrap();
    assert_eq!(out.jobs[0].state, JobState::Cancelled);
    let e = library::material_production_fail(
        &w.d,
        &a,
        input(json!({"production_id":p.id,"expected_revision":p.revision + 2,"claim_token":claim.claim_token,"error_code":"late"})),
    )
    .await
    .unwrap_err();
    assert_eq!(e.details["reason"], "production_claim_invalid");
    let e = services::job_cancel(&w.d, &w.ctx, off()).await.unwrap_err();
    assert_eq!(e.details["reason"], "closed");

    // Until the agent says it stopped it spends nothing at a connected source.
    let spend = || jt_app::usecases::flow_context::SourceCallInput {
        module_id: "materials".into(),
        capability_id: jt_capability::CapabilityId::new_v7(),
        tool: "paid".into(),
        arguments: None,
    };
    let e = jt_app::usecases::flow_context::source_call(&w.d, &a, spend())
        .await
        .unwrap_err();
    assert_eq!(e.details["reason"], "called_off");
    services::job_cancel(&w.d, &a, off()).await.unwrap();
    let e = jt_app::usecases::flow_context::source_call(&w.d, &a, spend())
        .await
        .unwrap_err();
    assert_ne!(e.details["reason"], "called_off");
}
