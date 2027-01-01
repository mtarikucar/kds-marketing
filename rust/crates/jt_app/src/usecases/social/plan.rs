//! A post planned straight from what is ready at hand (owner 2026-12-22: every module works without
//! another): files of the library, a text, an account and a time, with no content of the studio
//! behind it. It is planned under every rule a content's version is ([`super::version_schedule`]):
//! the channel and its formats, lead, horizon, quiet hours, daily caps, spacing, the material gate,
//! and the account's approval; and it is one transaction, so the post is planned with its piece or
//! nothing is stored.
use super::schedule::caption_of;
use crate::{
    ctx::Ctx,
    error::AppError,
    usecases::{
        Deps, content,
        content::{
            owner_request,
            pieces::{PieceContent, store_piece},
            projects,
        },
        hash_token,
        materials::files::{decode, encode, key},
        social::{
            planner::stable_id,
            posts::{
                PackageProposalInput, PostOut, ProposedPost, content_types, post_out,
                posts_propose_locked,
            },
        },
        studio::{chain, work::gated},
    },
};
use jt_capability::CapabilityId;
use jt_ledger::Actor;
use jt_studio::{
    ChannelContent, MaterialId, MediaAsset, PackageHints, PackageRequest, PackageRequestId,
    PackageStatus, PackageTrigger, PostFormat, SlotId,
};
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use time::OffsetDateTime;

const ACTION: &str = "social.post_plan";

/// The longest text a post takes here; the account's own limit is checked when it is stored.
const MAX_TEXT_CHARS: usize = 20_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostPlanInput {
    /// The account it goes out on.
    pub capability_id: CapabilityId,
    #[serde(with = "time::serde::rfc3339")]
    pub publish_at: OffsetDateTime,
    pub format: PostFormat,
    /// The library's files it shows, in order.
    pub material_ids: Vec<MaterialId>,
    #[serde(default)]
    pub text: String,
    /// Written after the text as hashtags.
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub link: Option<String>,
    pub request_key: String,
}

fn invalid(field: &str, reason: &str) -> AppError {
    AppError::validation(reason, json!({"field":field,"reason":reason}))
}

/// `social.post_plan`: plans a post on an account at a time from the library's files and a text,
/// ready to go out at once or waiting for the person its account waits for. A person's post is the
/// owner's request; an agent's goes out under the first live topic that posts on the account's
/// kind (`hypothesis_not_postable` when none does). A refusal of the engine answers as
/// `studio.posts_propose` answers it, and stores nothing. The same call replays by `request_key`.
pub async fn post_plan(d: &Deps, ctx: &Ctx, i: PostPlanInput) -> Result<PostOut, AppError> {
    ctx.require(Permission::SocialWork)?;
    key(&i.request_key)?;
    if i.text.chars().count() > MAX_TEXT_CHARS {
        return Err(invalid("text", "text_too_long"));
    }
    let link = i
        .link
        .as_deref()
        .map(|l| url::Url::parse(l).ok().filter(|u| u.scheme() == "https"))
        .map(|u| u.ok_or_else(|| invalid("link", "invalid_link")))
        .transpose()?;
    let payload = json!(hash_token(&encode(&i)?.to_string()));
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let frame = gated(r.as_mut(), ctx, &[Permission::SocialWork]).await?;
    r.studio_control().lock_control().await?;
    if let Some(saved) = r
        .studio()
        .request_replay(ACTION, &i.request_key, &payload)
        .await?
    {
        let slot: SlotId = decode(saved)?;
        let post = r.studio_posts().get_post(slot).await?;
        let slot = r.studio().get_slot(slot).await?;
        let (Some(post), Some(slot)) = (post, slot) else {
            return Err(AppError::not_found("planned post"));
        };
        return Ok(post_out(post, slot, ctx.now));
    }
    let account = r
        .capabilities()
        .find(i.capability_id)
        .await?
        .ok_or_else(|| AppError::not_found("account"))?;
    if i.format != PostFormat::Story && !jt_studio::hashtags_ok(&account.kind_key, &i.text, &i.tags)
    {
        return Err(chain::refuse("too_many_hashtags"));
    }
    if !matches!(ctx.actor, Actor::Human { .. }) && i.format != PostFormat::Story {
        content::delivery::claims_backed(r.as_mut(), ctx.now, "", &[(&i.text, &i.tags)]).await?;
        let copy = crate::usecases::board::Copy {
            format: i.format,
            channel: Some(&account.kind_key),
            text: &i.text,
        };
        crate::usecases::board::copy_ok(r.as_mut(), &[copy]).await?;
    }
    let mut shown = Vec::new();
    for id in &i.material_ids {
        shown.push(projects::material(r.as_mut(), *id).await?);
    }
    let subject = content::delivery::subject_of(&shown);
    let hypothesis_id = if matches!(ctx.actor, Actor::Human { .. }) {
        owner_request::ensure(r.as_mut(), ctx.workspace_id, frame.id, false).await?;
        owner_request::id(ctx.workspace_id)
    } else {
        r.hypotheses()
            .list(frame.id)
            .await?
            .iter()
            .find(|h| {
                h.state.is_live()
                    && !owner_request::is(ctx.workspace_id, h.id)
                    && !content_types(h, &account.kind_key).is_empty()
            })
            .map(|h| h.id)
            .ok_or_else(|| chain::refuse("hypothesis_not_postable"))?
    };
    let package_key = format!("project:post:{}", hash_token(&i.request_key));
    let request = PackageRequest {
        id: PackageRequestId(stable_id(ctx.workspace_id, &package_key)),
        workspace_id: ctx.workspace_id,
        key: package_key.clone(),
        trigger: PackageTrigger::Project,
        status: PackageStatus::Open,
        olay_id: None,
        occasion: None,
        year: None,
        capability_id: Some(i.capability_id),
        material_ids: i.material_ids.clone(),
        best_formats: vec![],
        hints: PackageHints {
            max_posts: Some(1),
            subject: Some(subject),
            hypothesis_id: Some(hypothesis_id),
            ..Default::default()
        },
        created_at: ctx.now,
        answered_at: None,
        closed_at: None,
    };
    request
        .validate()
        .map_err(|e| invalid("material_ids", &e.to_string()))?;
    if !r
        .studio_posts()
        .insert_package_request(request.clone())
        .await?
    {
        return Err(AppError::conflict("request key payload mismatch"));
    }
    let planned = posts_propose_locked(
        d,
        ctx,
        r.as_mut(),
        &frame,
        PackageProposalInput {
            request_id: request.id,
            request_key: package_key.clone(),
            posts: vec![ProposedPost {
                format: i.format,
                capability_id: i.capability_id,
                publish_at: i.publish_at,
                material_ids: i.material_ids.clone(),
                subject,
                hypothesis_id,
                content_type: None,
            }],
        },
    )
    .await?
    .posts
    .into_iter()
    .next()
    .ok_or_else(|| AppError::internal("planning returned no post"))?;
    let text = caption_of(&i.text, &i.tags);
    let media: Vec<MediaAsset> = shown
        .iter()
        .map(|m| MediaAsset::File { id: m.file_id })
        .collect();
    let mut adaptations = BTreeMap::new();
    if link.is_some() {
        let id = account
            .external_id
            .ok_or_else(|| invalid("capability_id", "account_has_no_provider_id"))?;
        adaptations.insert(
            id,
            ChannelContent {
                text: text.clone(),
                media: media.clone(),
                link,
                privacy: None,
            },
        );
    }
    let slot = planned.slot;
    store_piece(
        d,
        ctx,
        r.as_mut(),
        &frame,
        &slot,
        slot.revision,
        subject,
        PieceContent {
            text,
            media,
            adaptations,
        },
        &package_key,
    )
    .await?;
    r.studio()
        .request_receipt(ACTION, &i.request_key, &payload, &json!(slot.id))
        .await?;
    let post = r
        .studio_posts()
        .get_post(slot.id)
        .await?
        .ok_or_else(|| AppError::internal("the post just planned"))?;
    let slot = r
        .studio()
        .get_slot(slot.id)
        .await?
        .ok_or_else(|| AppError::internal("the slot just planned"))?;
    let out = post_out(post, slot, ctx.now);
    r.commit().await?;
    Ok(out)
}
