//! Pending work and slot context are projections of durable records, never another queue.
use super::chain::{active, capability_access};
use crate::usecases::{content, materials, social};
use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{
        TenantRepos,
        studio::{ApprovalTarget, SlotQuery},
    },
    usecases::{Deps, ledger_entry},
};
use jt_capability::CapabilityId;
use jt_strategy::{Hypothesis, Identity, StrategyVersion};
use jt_studio::*;
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Duration, OffsetDateTime};

/// What a post must keep to (design 2026-11-19 §4.12): once the knowledge base is seeded, the
/// identity the owner's cards give, the prohibitions, the voice card and the open notes (which
/// bind at once), all live; before, the frame's identity and prohibitions.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BrandRules {
    pub identity: Identity,
    pub prohibitions: Vec<String>,
    /// The voice card's text (the frame's voice before seeding).
    #[serde(default)]
    pub voice: String,
    /// What the owner told the agents and no agent has filed yet, newest first.
    #[serde(default)]
    pub notes: Vec<String>,
    /// The knowledge base's revision read; 0 before seeding.
    #[serde(default)]
    pub knowledge_revision: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlotOut {
    pub slot: Slot,
    pub piece: Option<Piece>,
    pub hypothesis: Hypothesis,
    pub brand_rules: BrandRules,
    pub learned: Arm,
    pub attempts: Vec<PublishAttempt>,
    pub measurements: Vec<Measurement>,
    /// The truth check of the piece shown (spec 2026-11-03 §5.5, §7): its caption findings, their
    /// digest, whether a human released them, and its hard findings. Absent when the piece
    /// records no materials.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_check: Option<materials::gate::MaterialCheck>,
    /// The planned post the slot carries (spec 2026-11-03 D20): its format, materials, subject,
    /// preparation start and grace. Absent for a slot of the weekly quotas or the paid lane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post: Option<jt_studio::PlannedPost>,
    /// The content the post was made of (design 2026-11-18, the social page's "Düzenleme iste"),
    /// in `studio.slot_get`'s answer to a reader of the production line (`content.work` or
    /// `content.manage`) only. Absent for a post of no content, and to anyone else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<crate::usecases::content::areas::SlotContent>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PendingSlot {
    pub slot: Slot,
    pub overdue: bool,
    /// The slot asks an agent for a piece (`studio.piece_submit`): it has none yet, a person
    /// asked for a change of the content it was made of, or the material gate holds its current
    /// piece and no person approved that piece. A slot whose piece is done is listed too (its
    /// approval, posting screen and blockers are here), without asking for content.
    #[serde(default)]
    pub needs_piece: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Blocker {
    pub target: ApprovalTarget,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_action: Option<String>,
    /// What holds it, for a `material_check_hold`: each finding's code (and material).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct PendingStudioOut {
    pub paid_alerts: Vec<serde_json::Value>,
    pub slots: Vec<PendingSlot>,
    pub approvals: Vec<ApprovalTarget>,
    pub budget_moves: Vec<BudgetMove>,
    pub blockers: Vec<Blocker>,
    /// The çekim listesi's open requests (spec 2026-11-03 §4.6): what to shoot or upload.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shoot_requests: Vec<jt_studio::ShootRequest>,
    /// The open package requests (spec 2026-11-03 D23): materials to plan posts from, answered
    /// with `studio.posts_propose`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub post_requests: Vec<jt_studio::PackageRequest>,
}
impl PendingStudioOut {
    /// Leaves out the posts on accounts `mine` does not take, with their approvals and blockers.
    pub(crate) fn keep(&mut self, mine: impl Fn(CapabilityId) -> bool) {
        self.slots.retain(|s| mine(s.slot.capability_id));
        self.post_requests
            .retain(|q| q.capability_id.is_none_or(&mine));
        let slots: std::collections::BTreeSet<SlotId> =
            self.slots.iter().map(|s| s.slot.id).collect();
        let kept = |t: &ApprovalTarget| match t {
            ApprovalTarget::Slot(id) => slots.contains(id),
            ApprovalTarget::BudgetMove(_) => true,
        };
        self.approvals.retain(&kept);
        self.blockers.retain(|b| kept(&b.target));
    }
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlotInput {
    pub slot_id: SlotId,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CancelSlotInput {
    pub slot_id: SlotId,
    pub expected_revision: u64,
    pub reason: String,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmptyInput {}

pub(crate) async fn gated(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    permissions: &[Permission],
) -> Result<StrategyVersion, AppError> {
    ctx.require_any(permissions)?;
    let frame = r
        .strategy()
        .lock_execution_frame()
        .await?
        .ok_or_else(AppError::strategy_required)?;
    active(r).await?;
    Ok(frame)
}
/// Every calendar's pending studio work.
pub async fn pending(d: &Deps, ctx: &Ctx) -> Result<PendingStudioOut, AppError> {
    pending_of(d, ctx, Default::default()).await
}
/// `studio.pending`: the pending studio work, or that of one calendar.
pub async fn pending_of(
    d: &Deps,
    ctx: &Ctx,
    i: crate::usecases::copies::ScopeInput,
) -> Result<PendingStudioOut, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.pending",
    ))?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    gated(
        r.as_mut(),
        ctx,
        crate::usecases::studio::permissions::for_use_case("studio.pending"),
    )
    .await?;
    let scope = crate::usecases::copies::Scope::read(r.as_mut(), i.module_id.as_deref()).await?;
    let mut out = pending_in(r.as_mut(), ctx).await?;
    out.keep(|a| scope.has(a));
    Ok(out)
}
pub(crate) async fn pending_in(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
) -> Result<PendingStudioOut, AppError> {
    let control = r.studio_control().read_control().await?;
    // A week ahead, or a planned post's longest preparation lead when it is longer: a post is
    // pending from its preparation start (spec 2026-11-03 D28).
    let policy = r.studio_posts().posting_settings().await?.policy;
    let lead = jt_studio::PostFormat::ALL
        .iter()
        .map(|f| policy.lead(*f))
        .max()
        .unwrap_or_default();
    let slots = r
        .studio()
        .list_slots(SlotQuery {
            from: time::Date::MIN.midnight().assume_utc(),
            until: ctx.now + Duration::days(7).max(lead),
            hypothesis_id: None,
            lane: None,
        })
        .await?;
    // A planned post enters the pending work at its preparation start (spec 2026-11-03 D28).
    let waiting: Vec<SlotId> = slots
        .iter()
        .filter(|s| matches!(s.state, SlotState::Planned | SlotState::Ready))
        .map(|s| s.id)
        .collect();
    let posts: std::collections::BTreeMap<SlotId, jt_studio::PlannedPost> = r
        .studio_posts()
        .get_posts(&waiting)
        .await?
        .into_iter()
        .map(|p| (p.slot_id, p))
        .collect();
    let knowledge = crate::usecases::social::approval::rules(r).await?;
    let mut out = PendingStudioOut::default();
    if control.is_braked(jt_strategy::LaneKind::Paid) {
        for binding in r.studio().list_bindings().await? {
            let status = r.studio_control().binding_control(binding.id).await?;
            out.paid_alerts.push(json!({"binding_id":binding.id,"reason":"paid_lane_braked","next_action":"review_budget_and_provider_status","residual_provider_exposure":status.as_ref().is_none_or(|s|!s.confirmed_paused())}));
        }
    }

    for s in slots {
        // Only unstarted work is pending. A published, measured or retired slot is never sent
        // (again), so its attempts are history in its detail, not blockers.
        if !matches!(s.state, SlotState::Planned | SlotState::Ready)
            || posts.get(&s.id).is_some_and(|p| ctx.now < p.prep_start_at)
        {
            continue;
        }
        let target = ApprovalTarget::Slot(s.id);
        let attempts = r.studio().slot_evidence(s.id).await?.0;
        let cap = r
            .capabilities()
            .find(s.capability_id)
            .await?
            .ok_or_else(|| AppError::not_found("capability"))?;
        let drafts = social::tiktok::drafts_granted(&cap);
        for a in &attempts {
            // It failed in passing and is sent again by itself: nothing for anyone to do.
            if a.retry_at().is_some() {
                out.blockers.push(Blocker {
                    details: None,
                    target,
                    reason: "publish_retrying".into(),
                    next_action: None,
                });
                continue;
            }
            let category = match a.outcome() {
                Some(
                    jt_studio::PublishOutcome::Failed(e)
                    | jt_studio::PublishOutcome::Unknown(e)
                    | jt_studio::PublishOutcome::Refused(e),
                ) => Some(*e),
                // Left with its platform's scheduler until its time (design 2026-11-10 §7.3):
                // nothing is stuck, it is where it should be.
                Some(jt_studio::PublishOutcome::Observed(_))
                    if a.held_until().is_some_and(|at| ctx.now < at) =>
                {
                    None
                }
                // The receipt is captured: the provider is still processing the post (TikTok
                // publishes in the background), or its bookkeeping is being finished. It is
                // asked about, never sent again: no duplicate to review.
                Some(jt_studio::PublishOutcome::Observed(_)) => {
                    out.blockers.push(Blocker {
                        details: None,
                        target,
                        reason: "publish_processing".into(),
                        next_action: None,
                    });
                    None
                }
                _ => None,
            };
            if let Some(e) = category {
                let e = crate::usecases::failure::publish_category(e, a.failure_reason());
                let reason = serde_json::to_value(e)?
                    .as_str()
                    .unwrap_or("unknown")
                    .to_owned();
                out.blockers.push(Blocker {
                    details: None,
                    target,
                    reason: format!("publish_{reason}"),
                    next_action: Some(publish_next_action(e, drafts).into()),
                });
            }
        }

        let arm = r
            .studio()
            .get_arm(s.chain.arm_id)
            .await?
            .ok_or_else(|| AppError::not_found("arm"))?;

        if control.is_braked(arm.key.lane) {
            out.blockers.push(Blocker {
                details: None,
                next_action: None,
                target,
                reason: "studio_braked".into(),
            });
        }
        if let Err(e) = capability_access(&cap, ctx.now, true) {
            out.blockers.push(Blocker {
                details: None,
                next_action: None,
                target,
                reason: e.message,
            });
        }
        // A TikTok piece waits for a human on its posting screen whatever the policies say,
        // and only an approval carrying the screen's choice releases it.
        let screen = jt_studio::requires_posting_screen(&cap.kind_key);
        // A post's approval is the knowledge base's (design 2026-11-19 §3.10.1, D1); a slot of
        // another lane keeps the account's stored flag.
        let required = screen
            || if arm.key.lane == jt_strategy::LaneKind::Organic {
                crate::usecases::social::approval::needs_approval(&cap, knowledge.as_ref())
            } else {
                cap.policy.requires_human_approval
            };
        // A slot with an attempt is never claimed again, whatever revision it reaches: no
        // approval can send it.
        if s.state == SlotState::Ready
            && attempts.is_empty()
            && required
            && r.studio()
                .get_approval(target, s.revision)
                .await?
                .is_none_or(|a| screen && a.tiktok.is_none())
        {
            out.approvals.push(target);
            out.blockers.push(Blocker {
                details: None,
                next_action: screen.then(|| "tiktok_posting_screen".into()),
                target,
                reason: "human_approval_required".into(),
            });
        }
        // A ready piece the material gate would hold when it publishes: now, or at the slot's
        // time when later (spec 2026-11-03 §5.6).
        let mut held = false;
        if s.state == SlotState::Ready
            && attempts.is_empty()
            && let Err(e) = materials::gate::publish_check(r, &s, ctx.now.max(s.scheduled_at)).await
        {
            if e.code == crate::error::ErrorCode::Internal {
                return Err(e);
            }
            held = true;
            let findings = e.details["findings"].clone();
            out.blockers.push(Blocker {
                next_action: Some(materials::gate::hold_next_action(&findings).into()),
                details: Some(findings),
                target,
                reason: materials::gate::MATERIAL_HOLD.into(),
            });
        }
        // A piece that is there is not asked for again (hotfix 2026-11-20): only a missing one,
        // a person's request for a change, or a held piece nobody approved.
        let needs_piece = match s.state {
            SlotState::Planned => true,
            _ if !attempts.is_empty() => false,
            _ if content::pieces::redo_standing(r, s.id).await? => true,
            _ => held && !content::pieces::person_keeps(r, &s).await?,
        };
        out.slots.push(PendingSlot {
            overdue: s.scheduled_at < ctx.now,
            needs_piece,
            slot: s,
        });
    }
    out.shoot_requests = r
        .studio_materials()
        .list_shoot_requests()
        .await?
        .into_iter()
        .filter(|q| q.status == jt_studio::ShootStatus::Open)
        .collect();
    out.post_requests = r
        .studio_posts()
        .list_package_requests()
        .await?
        .into_iter()
        .filter(|q| q.status == jt_studio::PackageStatus::Open)
        .collect();
    out.budget_moves = r
        .studio()
        .list_budget_moves()
        .await?
        .into_iter()
        .filter(|m| m.state == BudgetMoveState::Queued)
        .collect();
    for m in &out.budget_moves {
        let b = r
            .studio()
            .get_binding(m.binding_id)
            .await?
            .ok_or_else(|| AppError::not_found("binding"))?;
        let cap = r
            .capabilities()
            .find(b.capability_id)
            .await?
            .ok_or_else(|| AppError::not_found("capability"))?;
        let target = ApprovalTarget::BudgetMove(m.id);
        if super::chain::binding_current(&b, &cap).is_err() || !m.matches_binding_generation(&b) {
            out.blockers.push(Blocker {
                details: None,
                target,
                reason: "binding_stale".into(),
                next_action: Some("rebind_adset".into()),
            });
        }
        if control.is_braked(jt_strategy::LaneKind::Paid) {
            out.blockers.push(Blocker {
                details: None,
                next_action: None,
                target,
                reason: "studio_braked".into(),
            });
        }
        if let Err(e) = capability_access(&cap, ctx.now, true) {
            out.blockers.push(Blocker {
                details: None,
                next_action: None,
                target,
                reason: e.message,
            });
        }
        if cap.policy.requires_human_approval
            && r.studio().get_approval(target, m.revision).await?.is_none()
        {
            out.approvals.push(target);
            out.blockers.push(Blocker {
                details: None,
                next_action: None,
                target,
                reason: "human_approval_required".into(),
            });
        }
    }
    Ok(out)
}
pub async fn slot_get(d: &Deps, ctx: &Ctx, id: SlotId) -> Result<SlotOut, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.slot_get",
    ))?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let frame = gated(
        r.as_mut(),
        ctx,
        crate::usecases::studio::permissions::for_use_case("studio.slot_get"),
    )
    .await?;
    let mut out = slot_in(r.as_mut(), id, &frame, ctx.now).await?;
    // The production line is the content module's: a session that may not read it sees no area.
    if crate::usecases::content::views::AREA_PERMISSIONS
        .iter()
        .any(|p| ctx.permissions.contains(p))
    {
        out.content = crate::usecases::content::areas::slot_content(r.as_mut(), id).await?;
    }
    Ok(out)
}
/// The slot's detail at `now`: its piece shown with that piece's material check, at the time the
/// piece would publish (`now`, or the slot's time when later).
pub(crate) async fn slot_in(
    r: &mut dyn TenantRepos,
    id: SlotId,
    frame: &StrategyVersion,
    now: OffsetDateTime,
) -> Result<SlotOut, AppError> {
    let slot = r
        .studio()
        .get_slot(id)
        .await?
        .ok_or_else(|| AppError::not_found("slot"))?;
    let learned = r
        .studio()
        .get_arm(slot.chain.arm_id)
        .await?
        .ok_or_else(|| AppError::not_found("arm"))?;
    let hypothesis = match r
        .hypotheses()
        .list(frame.id)
        .await?
        .into_iter()
        .find(|h| h.id == slot.chain.hypothesis_id)
    {
        Some(h) => h,
        None => r
            .hypotheses()
            .list(slot.chain.born_version_id)
            .await?
            .into_iter()
            .find(|h| h.id == slot.chain.hypothesis_id)
            .ok_or_else(|| AppError::not_found("hypothesis"))?,
    };
    let (attempts, measurements) = r.studio().slot_evidence(id).await?;
    let mut piece = r.studio().get_piece(id, slot.revision).await?;
    if piece.is_none() && slot.revision > 0 {
        piece = r.studio().get_piece(id, slot.revision - 1).await?;
    }
    if piece.is_none()
        && let Some(a) = attempts.last()
    {
        piece = r.studio().get_piece(id, a.piece().revision).await?;
    }
    let material_check = match &piece {
        Some(p) => materials::gate::material_check(r, id, p, now.max(slot.scheduled_at)).await?,
        None => None,
    };
    let post = r.studio_posts().get_post(id).await?;
    let brand_rules = match crate::usecases::knowledge::read::Live::read(r).await? {
        Some(k) => BrandRules {
            identity: k.identity(Some(frame)),
            prohibitions: k.settings.prohibitions.clone(),
            voice: k.voice(),
            notes: k.notes(),
            knowledge_revision: k.settings.revision,
        },
        None => BrandRules {
            identity: frame.sections.identity.clone(),
            prohibitions: frame.sections.prohibitions.clone(),
            voice: frame.sections.identity.voice.clone(),
            notes: Vec::new(),
            knowledge_revision: 0,
        },
    };
    Ok(SlotOut {
        slot,
        piece,
        hypothesis,
        brand_rules,
        learned,
        attempts,
        measurements,
        material_check,
        post,
        content: None,
    })
}
/// Who may cancel a planned post (design 2026-11-19 "Paylaşımlar and Bilgi bankası" D13): a
/// person in person with `social.manage` or `content.manage` (the page offers `İptal` per post to
/// both); an agent (or a key used through a connection) with `social.work`, as before.
fn cancel_permissions(ctx: &Ctx) -> &'static [Permission] {
    if materials::library::person(ctx).is_some() {
        &[Permission::SocialManage, Permission::ContentManage]
    } else {
        crate::usecases::studio::permissions::for_use_case("studio.slot_cancel")
    }
}
pub async fn slot_cancel(d: &Deps, ctx: &Ctx, input: CancelSlotInput) -> Result<SlotOut, AppError> {
    ctx.require_any(cancel_permissions(ctx))?;
    if input.reason.trim().is_empty() || input.reason.len() > 2000 {
        return Err(AppError::validation(
            "cancellation reason required (max 2000 bytes)",
            json!({"field":"reason"}),
        ));
    }
    // A post waiting at its platform's scheduler is taken back there first (design 2026-11-10
    // §7.3): cancelled here and still going out there would be the worst of both.
    {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        gated(r.as_mut(), ctx, cancel_permissions(ctx)).await?;
        let s = r
            .studio()
            .get_slot(input.slot_id)
            .await?
            .ok_or_else(|| AppError::not_found("slot"))?;
        if s.revision != input.expected_revision {
            return Err(AppError::conflict("slot revision changed"));
        }
        drop(r);
        social::publish::withdraw_for_person(d, ctx.workspace_id, input.slot_id, "cancelled")
            .await?;
    }
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let frame = gated(r.as_mut(), ctx, cancel_permissions(ctx)).await?;
    r.studio_control().lock_control().await?;
    let s = r
        .studio()
        .retire_slot(input.slot_id, input.expected_revision, "cancelled")
        .await?;
    social::posts::retire_post_of(r.as_mut(), s.id, RetirementReason::Cancelled, ctx.now).await?;
    // An agent that cancels the planned post of a content version before anything was sent is
    // changing its time: the version waits for a time again (it has no other way to move it).
    // A person's cancel is a decision not to post it: the version is marked cancelled with the
    // reason and never planned again, and the content is archived once nothing of it is left to
    // go out. A post that was attempted, even with an unknown outcome, is never offered again.
    if ctx.agent_connection_id.is_some() {
        if r.studio().slot_evidence(s.id).await?.0.is_empty() {
            crate::usecases::social::schedule::free_version_of(r.as_mut(), ctx, s.id).await?;
        }
    } else if let Some(by) = materials::library::person(ctx) {
        crate::usecases::social::schedule::cancel_version_of(
            r.as_mut(),
            ctx,
            s.id,
            by,
            input.reason.trim(),
        )
        .await?;
    }
    let mut e = ledger_entry(
        ctx,
        "studio.slot_cancel",
        "studio_slot",
        s.id,
        json!({"reason":input.reason,"born_version_id":s.chain.born_version_id,"executed_version_id":frame.id,"revision":s.revision}),
    )?;
    e.strategy_version_id = Some(frame.id.0);
    r.ledger().append(e).await?;
    let out = slot_in(r.as_mut(), s.id, &frame, ctx.now).await?;
    r.commit().await?;
    Ok(out)
}

/// What a pending publish failure of category `e` asks for: a lost or narrowed connection is
/// reconnected; a post the provider refuses because it has not audited the platform's app goes to
/// the creator's TikTok drafts instead (reconnecting does not help, and a direct post fails the
/// same way until the audit passes); media the provider could not fetch is the file server's or
/// its URL verification's to check; anything else is reviewed for a duplicate before it is sent
/// again.
/// Without the draft grant (`drafts`, a connection made before drafts existed), an unaudited
/// refusal first asks for a reconnection that grants it.
pub(crate) fn publish_next_action(
    e: jt_studio::RedactedPublishError,
    drafts: bool,
) -> &'static str {
    use jt_studio::RedactedPublishError as E;
    match e {
        E::Auth | E::Permission => "reconnect_capability",
        E::AppNotAudited if drafts => "send_as_tiktok_draft",
        E::AppNotAudited => "reconnect_for_tiktok_drafts",
        E::MediaUnfetched => "check_media_url_verification",
        E::AccountRestricted => "open_platform_app",
        _ => "review_publication_duplicate_risk",
    }
}
