//! Durable analysis claimed by an external agent. No model invocation, inferred event creation,
//! permission grant, or agent wake-up happens in these use cases.
use super::{
    MaterialIdInput, conflict, invalid, is_agent, nullable, open, person, person_required,
};
use crate::ports::files::{SMALL_PICTURE_TYPES, StoredFile};
use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{TenantRepos, materials::*},
    usecases::{Deps, hash_token, ledger_entry},
};
use base64::Engine;
use jt_ledger::Actor;
use jt_tenancy::AgentConnectionId;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeSet;
use time::{Duration, OffsetDateTime};

const LEASE_MINUTES: i64 = 10;

#[derive(Clone, Debug, Serialize)]
pub struct MaterialIntelligenceOut {
    pub material: Material,
    pub intelligence: MaterialIntelligence,
}
#[derive(Clone, Debug, Serialize)]
pub struct MaterialPreview {
    pub url: String,
    #[serde(with = "jt_studio::time_compat")]
    pub expires_at: OffsetDateTime,
    /// A small copy of a picture, for a list; `None` for what has none.
    pub small_url: Option<String>,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialAnalysisClaimInput {
    pub material_id: MaterialId,
    pub expected_revision: u64,
}
#[derive(Clone, Debug, Serialize)]
pub struct MaterialAnalysisClaimOut {
    pub material: Material,
    pub intelligence: MaterialIntelligence,
    pub claim_token: String,
    pub expected_revision: u64,
    #[serde(with = "jt_studio::time_compat")]
    pub lease_expires_at: OffsetDateTime,
    pub preview: MaterialPreview,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialAnalysisCompleteInput {
    pub material_id: MaterialId,
    pub claim_token: String,
    pub expected_revision: u64,
    #[serde(default)]
    pub title: Option<String>,
    pub description: String,
    pub labels: Vec<String>,
    #[serde(default)]
    pub group_name: Option<String>,
    #[serde(default, with = "jt_studio::time_compat::option")]
    pub captured_at: Option<OffsetDateTime>,
    pub date_source: DateSource,
    #[serde(default)]
    pub quality: Option<Quality>,
    #[serde(default)]
    pub depicts: Option<BTreeSet<Depicts>>,
    /// Where an unfiled material goes (design 2026-11-18 §3); absent: it stays unfiled and a
    /// person files it.
    #[serde(default)]
    pub filing: Option<MaterialFiling>,
    /// The agent looked for every face, name, child, client logo and corporate reference and
    /// marked each in `depicts` (design 2026-11-19 "Paylaşımlar and Bilgi bankası" §3.4.4, §5.1):
    /// only then does a file a person attached to a post become shareable by rule.
    #[serde(default)]
    pub sensitive_checked: bool,
    /// What is said in a video; no segments: nobody speaks. Absent: not listened to.
    #[serde(default)]
    pub transcript: Option<Transcript>,
    /// The app or platform whose mark is burnt into the picture, when there is one.
    #[serde(default)]
    pub watermark: Option<String>,
    /// How long the video is, in milliseconds.
    #[serde(default)]
    pub length_ms: Option<u32>,
}

/// The agent's filing decision for an unfiled material: exactly one of an existing olay, a new
/// olay, or genel.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialFiling {
    #[serde(default)]
    pub olay_id: Option<OlayId>,
    #[serde(default)]
    pub new_olay: Option<NewOlay>,
    #[serde(default)]
    pub genel: bool,
}

/// The olay a filing opens: what the agent can tell from the files. It names no client: linking
/// a person is a person's decision.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewOlay {
    pub kind: OlayKind,
    pub title: String,
    #[serde(with = "jt_studio::time_compat::date")]
    pub starts_on: time::Date,
    #[serde(with = "jt_studio::time_compat::date")]
    pub ends_on: time::Date,
    #[serde(default)]
    pub place: Option<String>,
    #[serde(default)]
    pub occasion: Option<String>,
    #[serde(default)]
    pub notes: String,
}

/// `studio.material_analysis_complete`'s answer: the material, its analysis, the olay the
/// filing named (the new one, the one it reused, or the existing one), if any, and how the
/// filing placed it.
#[derive(Clone, Debug, Serialize)]
pub struct MaterialAnalysisCompleteOut {
    pub material: Material,
    pub intelligence: MaterialIntelligence,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub olay: Option<Olay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filed: Option<Filed>,
    /// The fields a person had set, which kept theirs: what the analysis sent for them was not
    /// taken.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
}

/// How a filing placed the material.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Filed {
    /// Into the existing olay the filing named (`olay_id`).
    Existing,
    /// Into the olay the filing's `new_olay` opened.
    Opened,
    /// Into an olay of the workspace that is plainly the one `new_olay` described (the same
    /// kind, days, and occasion or title): no olay was opened, its confirmation is as it was.
    Reused,
    /// Genel.
    Genel,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialAnalysisFailInput {
    pub material_id: MaterialId,
    pub claim_token: String,
    pub expected_revision: u64,
    /// A bounded machine code, never model output, customer text or a provider error body.
    pub error_code: String,
}

fn agent(ctx: &Ctx) -> Result<AgentConnectionId, AppError> {
    if is_agent(ctx) {
        if let Some(id) = ctx.agent_connection_id {
            return Ok(id);
        }
        if let Actor::Agent { connection_id, .. } = ctx.actor {
            return Ok(connection_id);
        }
    }
    Err(AppError::forbidden(
        "material analysis requires an agent connection",
    ))
}

fn bounded(value: &str, max: usize, empty: bool, field: &str) -> Result<String, AppError> {
    let text = value.trim();
    if (!empty && text.is_empty())
        || text.chars().count() > max
        || text
            .chars()
            .any(|c| c.is_control() && !(field == "description" && matches!(c, '\n' | '\t')))
    {
        return Err(AppError::validation(
            "invalid analysis field",
            json!({"field":field}),
        ));
    }
    Ok(text.to_owned())
}

async fn live(
    r: &mut dyn TenantRepos,
    id: MaterialId,
    revision: Option<u64>,
) -> Result<Material, AppError> {
    let material = r
        .studio_materials()
        .get_material(id)
        .await?
        .ok_or_else(|| AppError::not_found("material"))?;
    if material.erased_at.is_some() {
        return Err(conflict("material_erased"));
    }
    if revision.is_some_and(|revision| revision != material.revision) {
        return Err(conflict("material_revision_changed"));
    }
    Ok(material)
}
/// Older materials have no provenance record. Preserve populated fields as existing intent,
/// without falsely labelling an unknown historical capture source as manual or EXIF.
fn legacy_record(material: &Material, now: OffsetDateTime) -> MaterialAnalysisRecord {
    let mut row = MaterialAnalysisRecord::pending(material.id, now, DateSource::Unknown);
    for (field, populated) in [
        ("title", !material.title.trim().is_empty()),
        ("labels", !material.tags.labels.is_empty()),
        ("quality", material.tags.quality.is_some()),
        ("captured_at", material.captured_at.is_some()),
    ] {
        if populated {
            row.intelligence.manual_fields.insert(field.into());
        }
    }
    row
}

/// The fields a composed material's analysis keeps as its own: nothing an analysis would write
/// may replace what it took from its sources.
const COMPOSED_FIELDS: [&str; 6] = [
    "title",
    "labels",
    "quality",
    "captured_at",
    "description",
    "group_name",
];

/// The analysis of a composed material (a slide or story the server drew), complete when it is
/// created: its tags, people, `depicts` and permission are its sources' (each analysed, see
/// `studio.post_render`), so no agent analyses it again and no analysis can widen it. Its group
/// is its sources' when they all share one.
pub(crate) fn composed_record(
    material: &Material,
    sources: &[Option<MaterialAnalysisRecord>],
    now: OffsetDateTime,
) -> MaterialAnalysisRecord {
    let groups: BTreeSet<Option<String>> = sources
        .iter()
        .map(|r| r.as_ref().and_then(|r| r.intelligence.group_name.clone()))
        .collect();
    let group_name = match groups.into_iter().collect::<Vec<_>>().as_slice() {
        [Some(only)] => Some(only.clone()),
        _ => None,
    };
    let mut row = MaterialAnalysisRecord::pending(material.id, now, DateSource::Unknown);
    row.intelligence.status = AnalysisStatus::Completed;
    row.intelligence.description = format!(
        "Composed by the server from {} source material(s).",
        sources.len()
    );
    row.intelligence.group_name = group_name;
    row.intelligence.analyzed_revision = Some(material.revision);
    row.intelligence.analyzed_at = Some(now);
    row.intelligence.manual_fields = COMPOSED_FIELDS.iter().map(|f| (*f).to_owned()).collect();
    row
}

/// The complete record of the business's own logo: there is nobody in it to look for.
pub(crate) fn logo_record(material: &Material, now: OffsetDateTime) -> MaterialAnalysisRecord {
    let mut row = composed_record(material, &[], now);
    row.intelligence.description = "The business's own logo.".into();
    row
}

/// Whether `material` has been analysed (its record is complete; a material from before the
/// analysis records reads as pending).
pub(crate) fn is_analysed(
    material: &Material,
    row: Option<&MaterialAnalysisRecord>,
    now: OffsetDateTime,
) -> bool {
    intelligence_of(material, row, now).status == AnalysisStatus::Completed
}

/// The first material behind `material` whose analysis is not complete, if any: the material
/// itself, or for a composed material every material it was drawn from, and theirs in turn (a
/// composed material's own record never stands in for its sources'). A source that is gone
/// counts as not analysed. Cycles are visited once.
pub(crate) async fn unanalysed_behind(
    r: &mut dyn TenantRepos,
    material: &Material,
    now: OffsetDateTime,
) -> Result<Option<MaterialId>, AppError> {
    let mut stack = vec![material.clone()];
    let mut seen = BTreeSet::new();
    while let Some(m) = stack.pop() {
        if !seen.insert(m.id) {
            continue;
        }
        match &m.composition {
            Some(c) => {
                for id in &c.sources {
                    match r.studio_materials().get_material(*id).await? {
                        Some(source) if source.erased_at.is_none() => stack.push(source),
                        _ => return Ok(Some(*id)),
                    }
                }
            }
            None => {
                let row = r.studio_materials().get_intelligence(m.id).await?;
                if !is_analysed(&m, row.as_ref(), now) {
                    return Ok(Some(m.id));
                }
            }
        }
    }
    Ok(None)
}

/// Completes the analysis of each live composed material drawn (directly or through other
/// composed materials) from `source` whose record is not complete yet, once nothing behind it is
/// unanalysed: a composed material made before its sources were analysed becomes usable when
/// they are. Called where an analysis completes.
pub(crate) async fn complete_composites(
    r: &mut dyn TenantRepos,
    source: MaterialId,
    now: OffsetDateTime,
) -> Result<(), AppError> {
    let mut queue = vec![source];
    let mut seen = BTreeSet::new();
    while let Some(id) = queue.pop() {
        if !seen.insert(id) {
            continue;
        }
        for m in r.studio_materials().list_materials().await? {
            let drawn_from = m
                .composition
                .as_ref()
                .is_some_and(|c| c.sources.contains(&id));
            if !drawn_from || m.id == id || m.erased_at.is_some() {
                continue;
            }
            queue.push(m.id);
            let row = r.studio_materials().get_intelligence(m.id).await?;
            if is_analysed(&m, row.as_ref(), now) || unanalysed_behind(r, &m, now).await?.is_some()
            {
                continue;
            }
            let c = m.composition.as_ref().expect("drawn from a source");
            let mut rows = Vec::new();
            for s in &c.sources {
                rows.push(r.studio_materials().get_intelligence(*s).await?);
            }
            r.studio_materials()
                .save_intelligence(composed_record(&m, &rows, now))
                .await?;
        }
    }
    Ok(())
}

/// `CONFLICT` `composed_material`: a composed material is never analysed by an agent.
fn composed(material: &Material) -> Result<(), AppError> {
    if material.composition.is_some() {
        return Err(conflict("composed_material"));
    }
    Ok(())
}

/// The public analysis of `material`: its record's, or what a material from before the analysis
/// records reads as (pending, its filled fields kept as a person's).
pub(crate) fn intelligence_of(
    material: &Material,
    row: Option<&MaterialAnalysisRecord>,
    now: OffsetDateTime,
) -> MaterialIntelligence {
    row.map(|r| r.intelligence.clone())
        .unwrap_or_else(|| legacy_record(material, now).intelligence)
}

pub(crate) async fn record(
    r: &mut dyn TenantRepos,
    material: &Material,
    now: OffsetDateTime,
) -> Result<MaterialAnalysisRecord, AppError> {
    Ok(r.studio_materials()
        .get_intelligence(material.id)
        .await?
        .unwrap_or_else(|| legacy_record(material, now)))
}

/// Called by material_add in its transaction after insert, under the Studio control lock.
/// Request replay must not call this again or reset an already completed analysis.
pub async fn enqueue_material_analysis(
    r: &mut dyn TenantRepos,
    material: &Material,
    now: OffsetDateTime,
    date_source: DateSource,
) -> Result<(), AppError> {
    if r.studio_materials()
        .get_intelligence(material.id)
        .await?
        .is_none()
    {
        let mut row = MaterialAnalysisRecord::pending(material.id, now, date_source);
        if date_source == DateSource::Manual {
            row.intelligence.manual_fields.insert("captured_at".into());
        }
        r.studio_materials().save_intelligence(row).await?;
    }
    Ok(())
}

pub async fn material_intelligence_get(
    d: &Deps,
    ctx: &Ctx,
    i: MaterialIdInput,
) -> Result<MaterialIntelligenceOut, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.material_intelligence_get",
    ))?;
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    let material = live(r.as_mut(), i.material_id, None).await?;
    let row = record(r.as_mut(), &material, ctx.now).await?;
    Ok(MaterialIntelligenceOut {
        material,
        intelligence: row.intelligence,
    })
}

async fn preview(d: &Deps, ctx: &Ctx, material: &Material) -> Result<MaterialPreview, AppError> {
    let expires_at = ctx.now + Duration::minutes(LEASE_MINUTES);
    let url = d
        .files
        .device_url(ctx.workspace_id, material.file_id, expires_at)
        .await?;
    Ok(MaterialPreview {
        url: url.to_string(),
        expires_at,
        small_url: small_url(d, ctx, material).await?,
    })
}

/// The address of `material`'s small copy, signed for at least an hour; `None` for what has none.
/// It ends on a whole hour, so the same address comes back within one and a browser that has the
/// picture does not fetch it again.
pub(crate) async fn small_url(
    d: &Deps,
    ctx: &Ctx,
    material: &Material,
) -> Result<Option<String>, AppError> {
    if material.erased_at.is_some() || !SMALL_PICTURE_TYPES.contains(&material.mime.as_str()) {
        return Ok(None);
    }
    let now = ctx.now.unix_timestamp();
    let life = Duration::seconds(2 * 3600 - now.rem_euclid(3600));
    let ends = ctx.now + life;
    let url = d
        .files
        .small_url(ctx.workspace_id, material.file_id, ends)
        .await?;
    Ok(Some(url.to_string()))
}
async fn check_file(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    material: &Material,
) -> Result<(), AppError> {
    r.studio()
        .get_file(material.file_id)
        .await?
        .filter(|f| f.workspace_id == ctx.workspace_id && f.deleted_at.is_none())
        .ok_or_else(|| AppError::not_found("file"))?;
    Ok(())
}
pub async fn material_preview(
    d: &Deps,
    ctx: &Ctx,
    i: MaterialIdInput,
) -> Result<MaterialPreview, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.material_preview",
    ))?;
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    let material = live(r.as_mut(), i.material_id, None).await?;
    check_file(r.as_mut(), ctx, &material).await?;
    drop(r);
    preview(d, ctx, &material).await
}

/// The largest image a preview shows in the answer itself.
const PREVIEW_IMAGE_MAX_BYTES: u64 = 5 * 1024 * 1024;

/// A material's picture as an agent sees it in the answer: base64 and its type.
pub struct PreviewImage {
    pub data: String,
    pub mime_type: String,
}

/// The picture of a live image material of at most `PREVIEW_IMAGE_MAX_BYTES`, for an agent whose
/// own network cannot open the preview address; `None` for a video or a larger file.
pub async fn material_preview_image(
    d: &Deps,
    ctx: &Ctx,
    i: MaterialIdInput,
) -> Result<Option<PreviewImage>, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.material_preview",
    ))?;
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    let material = live(r.as_mut(), i.material_id, None).await?;
    let file = r
        .studio()
        .get_file(material.file_id)
        .await?
        .filter(|f| f.workspace_id == ctx.workspace_id && f.deleted_at.is_none())
        .ok_or_else(|| AppError::not_found("file"))?;
    drop(r);
    shown_image(d, ctx, &file).await
}

/// `file`'s picture as an agent sees it in an answer; `None` for a video or a larger file.
pub(in crate::usecases::studio) async fn shown_image(
    d: &Deps,
    ctx: &Ctx,
    file: &StoredFile,
) -> Result<Option<PreviewImage>, AppError> {
    if !file.mime.starts_with("image/") || file.size_bytes > PREVIEW_IMAGE_MAX_BYTES {
        return Ok(None);
    }
    let upload = d.files.read(ctx.workspace_id, file.id).await?;
    Ok(Some(PreviewImage {
        data: base64::engine::general_purpose::STANDARD.encode(&upload.bytes),
        mime_type: file.mime.clone(),
    }))
}

pub async fn material_analysis_claim(
    d: &Deps,
    ctx: &Ctx,
    i: MaterialAnalysisClaimInput,
) -> Result<MaterialAnalysisClaimOut, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.material_analysis_claim",
    ))?;
    let owner = agent(ctx)?;
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    r.studio_control().lock_control().await?;
    let material = live(r.as_mut(), i.material_id, Some(i.expected_revision)).await?;
    composed(&material)?;
    let mut row = record(r.as_mut(), &material, ctx.now).await?;
    if !row.claimable(ctx.now) {
        return Err(conflict("analysis_not_pending"));
    }
    check_file(r.as_mut(), ctx, &material).await?;
    let preview = preview(d, ctx, &material).await?;
    let token = d.tokens.token(32);
    let expires_at = ctx.now + Duration::minutes(LEASE_MINUTES);
    row.lease = Some(MaterialAnalysisLease {
        token_hash: hash_token(&token),
        owner,
        material_revision: material.revision,
        expires_at,
    });
    row.intelligence.status = AnalysisStatus::Running;
    row.intelligence.attempts = row.intelligence.attempts.saturating_add(1);
    row.intelligence.updated_at = ctx.now;
    row.intelligence.last_error_code = None;
    r.studio_materials().save_intelligence(row.clone()).await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "studio.material.analysis_claimed",
            "studio_material",
            material.id,
            json!({"revision":material.revision,"attempt":row.intelligence.attempts}),
        )?)
        .await?;
    r.commit().await?;
    Ok(MaterialAnalysisClaimOut {
        expected_revision: material.revision,
        material,
        intelligence: row.intelligence,
        claim_token: token,
        lease_expires_at: expires_at,
        preview,
    })
}

fn owns(
    row: &MaterialAnalysisRecord,
    ctx: &Ctx,
    token: &str,
    revision: u64,
) -> Result<(), AppError> {
    let owner = agent(ctx)?;
    let lease = row
        .lease
        .as_ref()
        .ok_or_else(|| conflict("analysis_claim_invalid"))?;
    if row.intelligence.status != AnalysisStatus::Running
        || lease.owner != owner
        || token.len() > 200
        || lease.token_hash != hash_token(token)
        || lease.material_revision != revision
    {
        return Err(conflict("analysis_claim_invalid"));
    }
    if lease.expires_at <= ctx.now {
        return Err(conflict("analysis_claim_expired"));
    }
    Ok(())
}

/// Where a filing puts the material, before anything is read: one of the three, or `VALIDATION`.
enum Filing {
    Olay(OlayId),
    New(NewOlay),
    Genel,
}

fn filing(f: MaterialFiling) -> Result<Filing, AppError> {
    match (f.olay_id, f.new_olay, f.genel) {
        (Some(id), None, false) => Ok(Filing::Olay(id)),
        (None, Some(o), false) => Ok(Filing::New(o)),
        (None, None, true) => Ok(Filing::Genel),
        _ => Err(AppError::validation(
            "a filing names exactly one of olay_id, new_olay or genel",
            json!({"field":"filing","reason":"one_filing"}),
        )),
    }
}

/// `title` compared as a person reads it: its words, lower case, one space between them. The
/// Turkish i's are one letter here (`I`, `İ`, `ı` and `i` alike), so "KASIM" is "Kasım".
fn plain_title(title: &str) -> String {
    title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
        .chars()
        .filter(|c| *c != '\u{307}')
        .map(|c| if c == 'ı' { 'i' } else { c })
        .collect()
}

/// Whether olay `o` is plainly the one `n` describes: the same kind, the same first and last
/// day, and the same occasion or the same title (case and spacing aside).
fn same_olay(o: &Olay, n: &NewOlay) -> bool {
    o.kind == n.kind
        && o.starts_on == n.starts_on
        && o.ends_on == n.ends_on
        && ((o.occasion.is_some() && o.occasion == n.occasion)
            || plain_title(&o.title) == plain_title(&n.title))
}

/// Whether `user` could confirm an olay in person now (`studio.olay_confirm`, D3): an active
/// member of the workspace whose role is the owner's or a manager's and holds `materials.work`.
async fn may_confirm_olays(
    r: &mut dyn TenantRepos,
    user: jt_tenancy::UserId,
) -> Result<bool, AppError> {
    let Some(m) = r
        .memberships()
        .find_by_user(user)
        .await?
        .filter(|m| m.status == jt_tenancy::MembershipStatus::Active)
    else {
        return Ok(false);
    };
    let Some(role) = r.roles().find(m.role_id).await? else {
        return Ok(false);
    };
    Ok((role.key == jt_tenancy::SystemRole::Owner.key()
        || role.key == jt_tenancy::SystemRole::Manager.key())
        && role
            .permissions
            .contains(&jt_tenancy::Permission::MaterialsWork))
}

/// Files the unfiled `material` as `f` says, in the caller's transaction, under the Studio
/// control lock the caller holds, which serialises every completion (design 2026-11-18 §3).
///
/// A `new_olay` that is plainly an olay the workspace has ([`same_olay`]; the oldest, if several
/// are) files the material into that olay and opens none: its confirmation is left exactly as it
/// is, never upgraded. Ten photos of one workshop analysed one by one make one olay.
///
/// Otherwise the olay is opened, confirmed by the owner's rule when the material is a real one a
/// person uploaded ([`Material::upload_confirms_olay`]) and that person could confirm an olay
/// themselves at the time of filing (an owner or manager, [`may_confirm_olays`]): its
/// confirmation names that person, and the ledger says it was the rule, from that upload, not a
/// click. Any other olay is proposed, as an agent's olay always is, and the ledger says why the
/// rule did not apply when a person uploaded the files. Filing into an existing olay never
/// confirms it; a real material goes genel only by a person, who frees it (spec 2026-11-03 D8).
async fn file(
    d: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    material: &mut Material,
    f: Filing,
) -> Result<(Option<Olay>, Filed), AppError> {
    if !material.is_unfiled() {
        return Err(conflict("material_already_filed"));
    }
    let (binding, olay, filed) = match f {
        Filing::Olay(id) => {
            let o = r
                .studio_materials()
                .get_olay(id)
                .await?
                .ok_or_else(|| AppError::not_found("olay"))?;
            (Binding::Olay { olay_id: id }, Some(o), Filed::Existing)
        }
        Filing::Genel if material.is_ai() => (Binding::Genel, None, Filed::Genel),
        Filing::Genel => return Err(person_required("filing")),
        Filing::New(n) => {
            let mut same: Vec<Olay> = r
                .studio_materials()
                .list_olays()
                .await?
                .into_iter()
                .filter(|o| o.workspace_id == ctx.workspace_id && same_olay(o, &n))
                .collect();
            same.sort_by_key(|o| (o.created_at, o.id));
            if let Some(o) = same.into_iter().next() {
                material.binding = Binding::Olay { olay_id: o.id };
                return Ok((Some(o), Filed::Reused));
            }
            let uploader = material.upload_confirms_olay();
            let by = match uploader {
                Some(user) if may_confirm_olays(r, user).await? => Some(user),
                _ => None,
            };
            let o = Olay {
                id: OlayId(d.ids.uuid()),
                workspace_id: ctx.workspace_id,
                kind: n.kind,
                title: n.title,
                starts_on: n.starts_on,
                ends_on: n.ends_on,
                place: n.place,
                client: None,
                notes: n.notes,
                occasion: n.occasion,
                status: if by.is_some() {
                    OlayStatus::Confirmed
                } else {
                    OlayStatus::Proposed
                },
                confirmed: by.map(|by| HumanMark { by, at: ctx.now }),
                revision: 1,
                created_at: ctx.now,
            };
            o.validate().map_err(invalid)?;
            r.studio_materials().insert_olay(o.clone()).await?;
            let mut payload = super::olays::summary(&o);
            payload["opened_by"] = json!("material_filing");
            payload["material_id"] = json!(material.id);
            // Truthfully: confirmed by the rule, because this person uploaded the files and may
            // confirm an olay; or proposed, and, for a person's upload, why the rule did not apply.
            payload["confirmed_by_rule"] = match by {
                Some(user) => json!({"rule":"person_upload","uploaded_by":user}),
                None => serde_json::Value::Null,
            };
            if let (None, Some(user)) = (by, uploader) {
                payload["rule_not_applied"] = json!({"rule":"person_upload","uploaded_by":user,
                    "reason":"uploader_may_not_confirm"});
            }
            r.ledger()
                .append(ledger_entry(
                    ctx,
                    "studio.olay.created",
                    "studio_olay",
                    o.id,
                    payload,
                )?)
                .await?;
            (Binding::Olay { olay_id: o.id }, Some(o), Filed::Opened)
        }
    };
    material.binding = binding;
    Ok((olay, filed))
}

pub async fn material_analysis_complete(
    d: &Deps,
    ctx: &Ctx,
    i: MaterialAnalysisCompleteInput,
) -> Result<MaterialAnalysisCompleteOut, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.material_analysis_complete",
    ))?;
    agent(ctx)?;
    let description = bounded(&i.description, 4000, false, "description")?;
    let title = i
        .title
        .as_deref()
        .map(|v| bounded(v, 120, true, "title"))
        .transpose()?;
    let group_name = i
        .group_name
        .as_deref()
        .map(|v| bounded(v, 120, false, "group_name"))
        .transpose()?;
    let watermark = i
        .watermark
        .as_deref()
        .map(|v| bounded(v, 40, false, "watermark"))
        .transpose()?;
    if i.transcript.as_ref().is_some_and(|t| !t.valid()) {
        return Err(AppError::validation(
            "transcript segments are {start_ms, end_ms, text}, in order, at most 600 of 300 characters",
            json!({"field":"transcript"}),
        ));
    }
    let labels = jt_studio::normalize_material_labels(&i.labels).map_err(invalid)?;
    let filing_decision = i.filing.clone().map(filing).transpose()?;
    if i.date_source == DateSource::Manual
        || (i.captured_at.is_some() && i.date_source == DateSource::Unknown)
        || i.captured_at
            .is_some_and(|at| !(1970..=2100).contains(&at.year()))
    {
        return Err(AppError::validation(
            "invalid analysis date source",
            json!({"field":"date_source"}),
        ));
    }
    // A person's own file for a node of a delivered content may be shared by rule here: its posts
    // are taken back at their platforms first (design 2026-11-29 §7.7).
    crate::usecases::content::pending::before_share(d, ctx, i.material_id).await?;
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    r.studio_control().lock_control().await?;
    let mut material = live(r.as_mut(), i.material_id, Some(i.expected_revision)).await?;
    let mut row = record(r.as_mut(), &material, ctx.now).await?;
    owns(&row, ctx, &i.claim_token, i.expected_revision)?;
    let locked = row.intelligence.manual_fields.clone();
    let kept = [
        (
            "title",
            title.as_ref().is_some_and(|t| *t != material.title),
        ),
        ("labels", labels != material.tags.labels),
        (
            "quality",
            i.quality.is_some() && i.quality != material.tags.quality,
        ),
        (
            "captured_at",
            i.captured_at.is_some() && i.captured_at != material.captured_at,
        ),
        ("description", description != row.intelligence.description),
        ("group_name", group_name != row.intelligence.group_name),
    ]
    .into_iter()
    .filter(|(field, differs)| *differs && locked.contains(*field))
    .map(|(field, _)| field.to_owned())
    .collect();
    if !locked.contains("title")
        && let Some(title) = title
    {
        material.title = title;
    }
    if !locked.contains("labels") {
        material.tags.labels = labels;
    }
    let quality_before = material.tags.quality;
    if !locked.contains("quality")
        && let Some(quality) = i.quality
    {
        material.tags.quality = Some(quality);
    }
    if material.is_ai() && material.tags.quality.is_none() {
        return Err(AppError::validation(
            "an AI visual needs its quality verdict: publishable, needs_crop or unusable",
            json!({"field":"quality","reason":"quality_required"}),
        ));
    }
    let mut share_cleared = false;
    let mut marked = false;
    if let Some(depicts) = i.depicts {
        // An agent may add privacy findings, never erase a person's corrections/markers.
        if !depicts.is_subset(&material.tags.depicts) {
            marked = true;
            share_cleared = material.share.is_some();
            material.share = None;
        }
        material.tags.depicts.extend(depicts);
    }
    // Existing authoritative capture dates are never replaced by a model inference.
    if let Some(at) = i.captured_at.filter(|_| !locked.contains("captured_at")) {
        if matches!(
            row.intelligence.date_source,
            DateSource::Exif | DateSource::Manual
        ) && material.captured_at != Some(at)
        {
            return Err(conflict("analysis_date_authoritative"));
        }
        material.captured_at = Some(at);
        if !matches!(
            row.intelligence.date_source,
            DateSource::Exif | DateSource::Manual
        ) {
            row.intelligence.date_source = i.date_source;
        }
    }
    material.tags_reviewed_by = None;
    let filed = match filing_decision {
        Some(f) => Some(file(d, r.as_mut(), ctx, &mut material, f).await?),
        None => None,
    };
    // A person's file for a post, checked and showing no one: shared by rule (§3.4.4, D5).
    let by_rule = crate::usecases::content::pending::rule_applies(&material, i.sensitive_checked);
    if by_rule {
        material.share = Some(crate::usecases::content::pending::share_by_rule(ctx.now));
    }
    material.revision = material
        .revision
        .checked_add(1)
        .ok_or_else(|| conflict("revision_overflow"))?;
    material.validate().map_err(invalid)?;
    row.intelligence.status = AnalysisStatus::Completed;
    if !locked.contains("description") {
        row.intelligence.description = description;
    }
    if !locked.contains("group_name") {
        row.intelligence.group_name = group_name;
    }
    if i.transcript.is_some() {
        row.intelligence.transcript = i.transcript;
    }
    row.intelligence.watermark = watermark;
    row.intelligence.length_ms = i.length_ms.or(row.intelligence.length_ms);
    row.intelligence.analyzed_at = Some(ctx.now);
    row.intelligence.analyzed_revision = Some(material.revision);
    row.intelligence.updated_at = ctx.now;
    row.intelligence.last_error_code = None;
    row.lease = None;
    r.studio_materials()
        .update_material(material.clone(), i.expected_revision)
        .await?;
    r.studio_materials().save_intelligence(row.clone()).await?;
    if marked || material.tags.quality != quality_before {
        super::propagate_markers(r.as_mut(), &material).await?;
    }
    // Compositions drawn from it before it was analysed may be usable now.
    complete_composites(r.as_mut(), material.id, ctx.now).await?;
    if share_cleared {
        super::invalidate_material_productions(r.as_mut(), material.id, ctx.now, false).await?;
        // A person's file for a post waits for `İzin ver` again where it is still used (§3.4.4).
        crate::usecases::content::pending::reopened(r.as_mut(), ctx, &material).await?;
    }
    r.ledger()
        .append(ledger_entry(
            ctx,
            "studio.material.analyzed",
            "studio_material",
            material.id,
            json!({"revision":material.revision,"labels_count":material.tags.labels.len()}),
        )?)
        .await?;
    if by_rule {
        crate::usecases::content::pending::ledger_shared_by_rule(r.as_mut(), ctx, &material)
            .await?;
        crate::usecases::content::pending::left(
            d,
            r.as_mut(),
            ctx,
            &material,
            crate::usecases::content::pending::Left::Shared,
        )
        .await?;
    }
    if let Some((_, how)) = &filed {
        r.ledger()
            .append(ledger_entry(
                ctx,
                "studio.material.filed",
                "studio_material",
                material.id,
                json!({"revision":material.revision,
                       "binding": if material.olay_id().is_some() { "olay" } else { "genel" },
                       "olay_id": material.olay_id(),
                       "filed": how,
                       "by":"analysis"}),
            )?)
            .await?;
    }
    r.commit().await?;
    Ok(MaterialAnalysisCompleteOut {
        material,
        intelligence: row.intelligence,
        filed: filed.as_ref().map(|(_, how)| *how),
        olay: filed.and_then(|(o, _)| o),
        kept,
    })
}

pub async fn material_analysis_fail(
    d: &Deps,
    ctx: &Ctx,
    i: MaterialAnalysisFailInput,
) -> Result<MaterialIntelligenceOut, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.material_analysis_fail",
    ))?;
    agent(ctx)?;
    if i.error_code.is_empty()
        || i.error_code.len() > 64
        || !i
            .error_code
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err(AppError::validation(
            "invalid failure code",
            json!({"field":"error_code"}),
        ));
    }
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    r.studio_control().lock_control().await?;
    let material = live(r.as_mut(), i.material_id, Some(i.expected_revision)).await?;
    let mut row = record(r.as_mut(), &material, ctx.now).await?;
    owns(&row, ctx, &i.claim_token, i.expected_revision)?;
    row.intelligence.status = AnalysisStatus::Failed;
    row.intelligence.last_error_code = Some(i.error_code.clone());
    row.intelligence.updated_at = ctx.now;
    row.lease = None;
    r.studio_materials().save_intelligence(row.clone()).await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "studio.material.analysis_failed",
            "studio_material",
            material.id,
            json!({"code":i.error_code}),
        )?)
        .await?;
    r.commit().await?;
    Ok(MaterialIntelligenceOut {
        material,
        intelligence: row.intelligence,
    })
}

pub async fn material_analysis_retry(
    d: &Deps,
    ctx: &Ctx,
    i: MaterialAnalysisClaimInput,
) -> Result<MaterialIntelligenceOut, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.material_analysis_retry",
    ))?;
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    r.studio_control().lock_control().await?;
    let material = live(r.as_mut(), i.material_id, Some(i.expected_revision)).await?;
    composed(&material)?;
    let mut row = record(r.as_mut(), &material, ctx.now).await?;
    if row
        .lease
        .as_ref()
        .is_some_and(|lease| lease.expires_at > ctx.now)
    {
        return Err(conflict("analysis_in_progress"));
    }
    row.intelligence.status = AnalysisStatus::Pending;
    row.intelligence.last_error_code = None;
    row.intelligence.updated_at = ctx.now;
    row.lease = None;
    r.studio_materials().save_intelligence(row.clone()).await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "studio.material.analysis_requested",
            "studio_material",
            material.id,
            json!({"revision":material.revision}),
        )?)
        .await?;
    crate::usecases::wake::request(
        r.as_mut(),
        ctx,
        &[crate::usecases::wake::MATERIALS],
        crate::usecases::wake::WakeReason::AnalysisRetried,
    )
    .await?;
    r.commit().await?;
    Ok(MaterialIntelligenceOut {
        material,
        intelligence: row.intelligence,
    })
}

/// Mark explicit human corrections in the caller's existing material-write transaction.
/// The revision change revokes an in-flight claim and makes it claimable again immediately.
pub async fn mark_material_intelligence_manual(
    r: &mut dyn TenantRepos,
    material: &Material,
    fields: &[&str],
    now: OffsetDateTime,
) -> Result<(), AppError> {
    let mut row = record(r, material, now).await?;
    for field in fields {
        if ![
            "title",
            "description",
            "group_name",
            "captured_at",
            "labels",
            "quality",
        ]
        .contains(field)
        {
            return Err(AppError::internal("unknown manual intelligence field"));
        }
        row.intelligence.manual_fields.insert((*field).into());
        if *field == "captured_at" {
            row.intelligence.date_source = DateSource::Manual;
        }
    }
    if row.intelligence.status == AnalysisStatus::Running {
        row.intelligence.status = AnalysisStatus::Pending;
        row.lease = None;
    }
    row.intelligence.updated_at = now;
    r.studio_materials().save_intelligence(row).await
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialIntelligenceUpdateInput {
    pub material_id: MaterialId,
    pub expected_revision: u64,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub group_name: Option<Option<String>>,
}

pub async fn material_intelligence_update(
    d: &Deps,
    ctx: &Ctx,
    i: MaterialIntelligenceUpdateInput,
) -> Result<MaterialIntelligenceOut, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.material_intelligence_update",
    ))?;
    if person(ctx).is_none() {
        return Err(super::person_required("intelligence"));
    }
    if i.description.is_none() && i.group_name.is_none() {
        return Err(AppError::validation(
            "no fields supplied",
            json!({"field":"input"}),
        ));
    }
    let description = i
        .description
        .as_deref()
        .map(|v| bounded(v, 4000, true, "description"))
        .transpose()?;
    let group_name = i
        .group_name
        .map(|group| {
            group
                .as_deref()
                .map(|v| bounded(v, 120, false, "group_name"))
                .transpose()
        })
        .transpose()?;
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    r.studio_control().lock_control().await?;
    let mut material = live(r.as_mut(), i.material_id, Some(i.expected_revision)).await?;
    let mut row = record(r.as_mut(), &material, ctx.now).await?;
    let mut fields = Vec::new();
    if let Some(value) = description {
        row.intelligence.description = value;
        fields.push("description");
    }
    if let Some(value) = group_name {
        row.intelligence.group_name = value;
        fields.push("group_name");
    }
    material.revision = material
        .revision
        .checked_add(1)
        .ok_or_else(|| conflict("revision_overflow"))?;
    r.studio_materials()
        .update_material(material.clone(), i.expected_revision)
        .await?;
    r.studio_materials().save_intelligence(row).await?;
    mark_material_intelligence_manual(r.as_mut(), &material, &fields, ctx.now).await?;
    let row = record(r.as_mut(), &material, ctx.now).await?;
    r.ledger()
        .append(ledger_entry(
            ctx,
            "studio.material.intelligence_updated",
            "studio_material",
            material.id,
            json!({"revision":material.revision,"fields":fields}),
        )?)
        .await?;
    r.commit().await?;
    Ok(MaterialIntelligenceOut {
        material,
        intelligence: row.intelligence,
    })
}

/// Batch read for library grouping, without one network request per material.
pub async fn material_intelligence_list(
    d: &Deps,
    ctx: &Ctx,
) -> Result<Vec<MaterialIntelligenceOut>, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.material_intelligence_list",
    ))?;
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    let materials = r.studio_materials().list_materials().await?;
    let rows = r.studio_materials().list_intelligence().await?;
    Ok(materials
        .into_iter()
        .filter(|m| m.erased_at.is_none())
        .map(|material| {
            let mut intelligence = rows
                .iter()
                .find(|row| row.material_id == material.id)
                .map(|row| row.intelligence.clone())
                .unwrap_or_else(|| legacy_record(&material, ctx.now).intelligence);
            // Spoken words are long: one material's own read carries them, the list finds them
            // by search (`materials_list` with `q`).
            intelligence.transcript = None;
            MaterialIntelligenceOut {
                material,
                intelligence,
            }
        })
        .collect())
}
