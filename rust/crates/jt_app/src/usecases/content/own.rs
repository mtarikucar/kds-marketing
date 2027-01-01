//! A content a person makes themselves (owner 2026-12-25: the Studio asks "you or an agent"): their
//! words and the library's files, finished at once, with no agent in between. It passes the same
//! checks an agent's delivery does; what only the text check holds is the person's to release, and
//! giving the content is releasing it.
use super::delivery;
use crate::{
    ctx::Ctx,
    error::AppError,
    ports::production_projects::*,
    usecases::{
        Deps,
        content::{owner_request, projects},
        flow, hash_token,
        materials::{
            files::{decode, encode, key},
            library,
        },
        modules,
        studio::work,
        wake,
    },
};
use jt_studio::{MaterialId, PostFormat};
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

const ACTION: &str = "content.own_make";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnMakeInput {
    /// 1..=128; a replay answers the same content.
    pub request_key: String,
    /// What goes out under the files.
    pub text: String,
    /// The library's files it shows, in order: 1 to 10.
    pub material_ids: Vec<MaterialId>,
}

/// The format files of these types go out in when nobody says: a video, one picture or several.
fn format_of(mimes: &[String]) -> PostFormat {
    match mimes {
        [one] if one.starts_with("video/") => PostFormat::Reel,
        [_] => PostFormat::FeedPost,
        _ => PostFormat::Carousel,
    }
}

/// `content.own_make` (panel; `content.manage`, a person in person): opens a content and finishes
/// it in one go. Replayed by `request_key`.
pub async fn own_make(
    d: &Deps,
    ctx: &Ctx,
    i: OwnMakeInput,
) -> Result<projects::ProjectDetail, AppError> {
    ctx.require(Permission::ContentManage)?;
    let by = library::person(ctx).ok_or_else(|| library::person_required("text"))?;
    key(&i.request_key)?;
    let text = projects::text(&i.text, "text", MAX_VERSION_TEXT_CHARS, true)?;
    let payload = json!(hash_token(&encode(&i)?.to_string()));
    let mut r = library::open(d, ctx, Permission::ContentManage).await?;
    let frame = work::gated(r.as_mut(), ctx, &[Permission::ContentManage]).await?;
    r.studio_control().lock_control().await?;
    if let Some(v) = r
        .studio()
        .request_replay(ACTION, &i.request_key, &payload)
        .await?
    {
        let id: Uuid = decode(v)?;
        let p = projects::load(r.as_mut(), id, None, false).await?;
        return projects::detail(r.as_mut(), p).await;
    }
    let mut sources = Vec::new();
    let mut mimes = Vec::new();
    for id in &i.material_ids {
        let m = projects::material(r.as_mut(), *id).await?;
        mimes.push(m.mime.clone());
        sources.push(ProjectSource {
            material_id: m.id,
            revision: m.revision,
        });
    }
    let version = delivery::VersionInput {
        format: format_of(&mimes),
        capability_id: None,
        text: text.clone(),
        title: None,
        tags: vec![],
        link: None,
        material_ids: i.material_ids.clone(),
        hypothesis_id: None,
        content_type: None,
        first_comment: None,
        tagged: Vec::new(),
        collaborators: Vec::new(),
        trial: false,
        looked: None,
    };
    let version = delivery::shaped(0, version)?;
    let now = projects::whole_micros(ctx.now);
    let brief: String = text.chars().take(MAX_GOAL_CHARS).collect();
    let p = ProductionProject {
        id: d.ids.uuid(),
        workspace_id: ctx.workspace_id,
        title: projects::goal_title(brief.lines().next().unwrap_or(&brief)),
        brief,
        revision: 1,
        archived: false,
        sources,
        requests: vec![],
        outputs: vec![],
        production_ids: vec![],
        invalidated_production_ids: vec![],
        pending_files: vec![],
        olay_id: None,
        steps: vec![],
        start_at: Some(now),
        opened_by: Default::default(),
        requested_by: Some(by),
        hints: AreaHints::default(),
        claim: None,
        progress: None,
        packages: vec![],
        redo: None,
        refused: 0,
        refusal: None,
        given_back: None,
        state: None,
        created_at: ctx.now,
        updated_at: ctx.now,
        studio: None,
        unknown: Default::default(),
    };
    r.studio_projects().save_project(p.clone(), None).await?;
    let mut p = projects::load(r.as_mut(), p.id, None, true).await?;
    crate::usecases::ideas::for_new_area(
        r.as_mut(),
        ctx,
        &p,
        None,
        jt_studio::IdeaId(d.ids.uuid()),
    )
    .await?;
    let versions = vec![PackageVersion {
        id: d.ids.uuid(),
        format: version.format,
        capability_id: None,
        text: version.text,
        title: None,
        tags: vec![],
        link: None,
        material_ids: version.material_ids,
        hypothesis_id: owner_request::id(ctx.workspace_id),
        content_type: None,
        trial: false,
        slot_id: None,
        cancelled: None,
        unknown: Default::default(),
        extras: Default::default(),
    }];
    let loaded = super::studio::load(r.as_mut(), &p).await?;
    let held =
        delivery::held_versions(d, r.as_mut(), ctx, frame.id, &loaded, &versions, &[true]).await?;
    let blocking = delivery::blocking(&held);
    if !blocking.is_empty() {
        return Err(delivery::refusal(
            json!({"reason":"package_refused","versions":blocking}),
        ));
    }
    let package = ContentPackage {
        revision: 1,
        delivered_at: now,
        by: None,
        summary: p.title.clone(),
        versions,
        released: (!held.is_empty()).then(|| PackageRelease {
            by,
            at: ctx.now,
            findings: json!(held),
        }),
        steps: vec![],
    };
    delivery::accept(&mut p, package);
    let p = projects::save(r.as_mut(), ctx, p, "content.own_made").await?;
    r.studio()
        .request_receipt(ACTION, &i.request_key, &payload, &json!(p.id))
        .await?;
    let made_from = delivery::origins(r.as_mut(), &p).await?;
    flow::put_builtin(
        r.as_mut(),
        ctx,
        modules::CONTENT,
        flow::kind::CONTENT_PACKAGE,
        &format!("project:{}:package:1", p.id),
        &p.title,
        &p.title,
        Some("/content".into()),
        json!({"project_id": p.id, "revision": 1, "olay_id": null, "versions": 1}),
        &made_from,
    )
    .await?;
    // It waits for its time now, as a delivered one does.
    wake::request(
        r.as_mut(),
        ctx,
        &[wake::SOCIAL],
        wake::WakeReason::ContentDelivered,
    )
    .await?;
    let out = projects::detail(r.as_mut(), p).await?;
    r.commit().await?;
    Ok(out)
}
