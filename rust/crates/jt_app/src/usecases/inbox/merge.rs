//! Explicit, transactional merges with private restoration snapshots and guarded undo.
use super::record;
use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{
        TenantRepos,
        inbox::{MERGE_SNAPSHOT_VERSION, MergeRow, MergeSnapshot},
    },
    usecases::{Deps, invalid},
};
use jt_inbox::*;
use jt_ledger::Actor;
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::Duration;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplyInput {
    pub keep: PersonId,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UndoInput {
    #[serde(default)]
    pub confirm: bool,
}
fn conflict(reason: &str) -> AppError {
    AppError {
        code: crate::error::ErrorCode::Conflict,
        message: reason.replace('_', " "),
        details: json!({"reason":reason}),
    }
}
async fn locked(r: &mut dyn TenantRepos, id: MergeId) -> Result<MergeRow, AppError> {
    // Workspace lock precedes this row and both person locks on every public path.
    r.merges()
        .lock(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such merge"))
}
async fn people(r: &mut dyn TenantRepos, row: &MergeRow) -> Result<(Person, Person), AppError> {
    let mut ids = [row.source_id, row.target_id];
    ids.sort();
    let a = r
        .people()
        .lock(ids[0])
        .await?
        .ok_or_else(|| AppError::not_found("no such person"))?;
    let b = r
        .people()
        .lock(ids[1])
        .await?
        .ok_or_else(|| AppError::not_found("no such person"))?;
    Ok((a, b))
}
/// A merge as the list shows it: with the reason its next step would be refused with now.
#[derive(Clone, Debug, Serialize)]
pub struct MergeOut {
    #[serde(flatten)]
    pub row: MergeRow,
    /// Why applying a suggested merge, or undoing an applied one, would be refused now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<&'static str>,
}
pub async fn list(deps: &Deps, ctx: &Ctx) -> Result<Vec<MergeOut>, AppError> {
    ctx.require(Permission::InboxManage)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut out = Vec::new();
    for row in r.merges().list_all().await? {
        let blocked = match row.status.as_str() {
            "suggested" | "applied" => {
                let a = r.people().get(row.source_id).await?;
                let b = r.people().get(row.target_id).await?;
                match (a, b) {
                    (Some(a), Some(b)) if row.status == "suggested" => {
                        apply_refusal(r.as_mut(), &a, &b).await?
                    }
                    (Some(a), Some(b)) => undo_refusal(r.as_mut(), ctx, &row, &a, &b).await?,
                    _ => Some("person_unavailable"),
                }
            }
            _ => None,
        };
        out.push(MergeOut { row, blocked });
    }
    Ok(out)
}
/// Why the merge of `a` and `b` cannot be applied now.
async fn apply_refusal(
    r: &mut dyn TenantRepos,
    a: &Person,
    b: &Person,
) -> Result<Option<&'static str>, AppError> {
    if a.merged_into.is_some()
        || b.merged_into.is_some()
        || a.erased_at.is_some()
        || b.erased_at.is_some()
    {
        return Ok(Some("person_unavailable"));
    }
    let both_open = r.journeys().open_for(a.id).await?.is_some()
        && r.journeys().open_for(b.id).await?.is_some();
    Ok(both_open.then_some("two_open_journeys"))
}
/// Why applied merge `row` of `source` into `target` cannot be undone now.
async fn undo_refusal(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    row: &MergeRow,
    source: &Person,
    target: &Person,
) -> Result<Option<&'static str>, AppError> {
    if ctx.now > row.at + Duration::days(30) {
        return Ok(Some("undo_expired"));
    }
    if source.erased_at.is_some() || target.erased_at.is_some() {
        return Ok(Some("person_unavailable"));
    }
    if source.merged_into != Some(row.target_id)
        || target.merged_into.is_some()
        || r.merges().edited_since(row.target_id, row.at).await?
    {
        return Ok(Some("edited_after_merge"));
    }
    Ok(None)
}
pub async fn apply(
    deps: &Deps,
    ctx: &Ctx,
    id: MergeId,
    input: ApplyInput,
) -> Result<MergeRow, AppError> {
    ctx.require(Permission::InboxManage)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.people().lock_workspace().await?;
    r.people().set_write_time(ctx.now).await?;
    let mut row = locked(r.as_mut(), id).await?;
    if row.status != "suggested" {
        return Err(conflict("merge_not_suggested"));
    }
    if input.keep != row.source_id && input.keep != row.target_id {
        return Err(invalid("keep", "keeper must be one of the merge people"));
    }
    let (a, b) = people(r.as_mut(), &row).await?;
    if let Some(reason) = apply_refusal(r.as_mut(), &a, &b).await? {
        return Err(conflict(reason));
    }
    let snapshot = r.merges().snapshot(a.id, b.id).await?;
    let at = ctx
        .now
        .max(snapshot.latest_write_at + Duration::microseconds(1));
    let targets = snapshot.conversation_targets();
    let mut invalidated = Vec::new();
    for parent in &snapshot.outbox {
        if targets[&parent.conversation_id] != parent.conversation_id {
            let outbox = r
                .outbox()
                .lock(parent.id)
                .await?
                .ok_or_else(|| AppError::not_found("no such outbox entry"))?;
            // A reply waiting for approval is refused like a queued one (the repository does).
            if matches!(outbox.state.as_str(), "queued" | "held") {
                invalidated.push(parent.id);
            }
        }
    }
    // The public items move with their conversations: each survivor's state follows its items
    // (settled before the merge's writes: see `settle_for_merge`).
    super::public::settle_for_merge(r.as_mut(), &snapshot).await?;
    r.merges().apply_snapshot(&snapshot, input.keep, at).await?;
    for id in invalidated {
        let refused = r
            .outbox()
            .get(id)
            .await?
            .ok_or_else(|| AppError::not_found("no such outbox entry"))?;
        // Complete request-key responses and ledger the irreversible refusal in this transaction.
        super::replies::save_result(r.as_mut(), ctx, &refused).await?;
    }
    let source = if a.id == input.keep { b.id } else { a.id };
    r.people().mark_merged(source, Some(input.keep), at).await?;
    // The merged person's outreach sequence stops; an undo does not restart it.
    crate::usecases::outreach::hooks::on_merged(r.as_mut(), ctx, source).await?;
    row.source_id = source;
    row.target_id = input.keep;
    row.status = "applied".into();
    row.at = at;
    row.applied_by = match ctx.actor {
        Actor::Human { user_id } => Some(user_id),
        _ => None,
    };
    row.moved_snapshot = serde_json::to_value(snapshot)?;
    r.merges().save(row.clone()).await?;
    record(
        r.as_mut(),
        ctx,
        "inbox.merge.applied",
        "merge",
        id,
        json!({"source_id":source,"target_id":input.keep}),
    )
    .await?;
    r.commit().await?;
    Ok(row)
}
pub async fn undo(
    deps: &Deps,
    ctx: &Ctx,
    id: MergeId,
    input: UndoInput,
) -> Result<MergeRow, AppError> {
    ctx.require(Permission::InboxManage)?;
    if !input.confirm {
        return Err(invalid("confirm", "confirm must be true to undo a merge"));
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.people().lock_workspace().await?;
    r.people().set_write_time(ctx.now).await?;
    let mut row = locked(r.as_mut(), id).await?;
    if row.status != "applied" {
        return Err(conflict("merge_not_applied"));
    }
    let (a, b) = people(r.as_mut(), &row).await?;
    let (source, target) = if a.id == row.source_id {
        (&a, &b)
    } else {
        (&b, &a)
    };
    // Lock child aggregates before reading the guard and restoring their graph.
    let current = r.merges().snapshot(row.source_id, row.target_id).await?;
    if let Some(reason) = undo_refusal(r.as_mut(), ctx, &row, source, target).await? {
        return Err(conflict(reason));
    }
    let snapshot: MergeSnapshot = serde_json::from_value(row.moved_snapshot.clone())
        .map_err(|_| AppError::internal("invalid merge snapshot"))?;
    if !(1..=MERGE_SNAPSHOT_VERSION).contains(&snapshot.version) {
        return Err(AppError::internal("unsupported merge snapshot"));
    }
    let at = ctx
        .now
        .max(current.latest_write_at + Duration::microseconds(1));
    r.merges().restore_snapshot(&snapshot, at).await?;
    // The public items went back to their conversations, which got their states back with
    // them; a state that does not follow its items is settled (nothing written otherwise).
    let targets = snapshot.conversation_targets();
    super::public::settle_states(
        r.as_mut(),
        snapshot.public_items.iter().flat_map(|p| {
            [
                p.conversation_id,
                targets
                    .get(&p.conversation_id)
                    .copied()
                    .unwrap_or(p.conversation_id),
            ]
        }),
    )
    .await?;
    r.people().mark_merged(row.source_id, None, at).await?;
    r.merges().mark_undone(id, at).await?;
    row.status = "undone".into();
    row.undone_at = Some(at);
    record(
        r.as_mut(),
        ctx,
        "inbox.merge.undone",
        "merge",
        id,
        json!({"source_id":row.source_id,"target_id":row.target_id}),
    )
    .await?;
    r.commit().await?;
    Ok(row)
}
pub async fn refuse(deps: &Deps, ctx: &Ctx, id: MergeId) -> Result<MergeRow, AppError> {
    ctx.require(Permission::InboxManage)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.people().lock_workspace().await?;
    let mut row = locked(r.as_mut(), id).await?;
    if row.status != "suggested" {
        return Err(conflict("merge_not_suggested"));
    }
    row.status = "refused".into();
    r.merges().save(row.clone()).await?;
    record(
        r.as_mut(),
        ctx,
        "inbox.merge.refused",
        "merge",
        id,
        json!({}),
    )
    .await?;
    r.commit().await?;
    Ok(row)
}
