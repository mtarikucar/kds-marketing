//! Materials: a stored file with its olay or genel, its origin, its share permission and its tags
//! (spec §4.2, §5.3, D2–D6, D8, D17).
use super::{
    check_people, conflict, decider, invalid, nullable, open, person, person_required, refused,
};
use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{
        TenantRepos,
        files::StoredFile,
        materials::{
            Binding, ContentType, Depicts, Door, HumanMark, Material, MaterialId, Olay, OlayId,
            Origin, ProductGroup, Quality, ShareDecision, SharePermission, Subject, Tags, UseRole,
        },
    },
    usecases::{
        Deps, copies, ledger_entry,
        materials::files::{decode, encode, key},
        studio::control::human_required,
    },
};
use jt_capability::CapabilityId;
use jt_studio::{
    BRAND_LOGO_RULE, FileId, MaterialUsage, PieceId, PublicationId, SlotId, SlotNeed, SlotState,
    TagKey, istanbul_day, olay_suggestions, rank_materials,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use time::OffsetDateTime;
use url::Url;
use uuid::Uuid;

/// `studio.material_add`'s input.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialAddInput {
    pub request_key: String,
    /// A file stored by `studio.file_upload`; one material per file.
    pub file_id: FileId,
    /// The olay it comes from, or none with `genel`.
    #[serde(default)]
    pub olay_id: Option<OlayId>,
    /// Evergreen, bound to no olay. A real genel material is freed by the human adding it.
    #[serde(default)]
    pub genel: bool,
    pub origin: Origin,
    #[serde(default)]
    pub title: String,
    /// Business-specific labels; legacy taxonomy fields remain readable for existing libraries.
    #[serde(default)]
    pub labels: BTreeSet<String>,
    #[serde(default)]
    pub product_groups: BTreeSet<ProductGroup>,
    #[serde(default)]
    pub doors: BTreeSet<Door>,
    #[serde(default)]
    pub content_types: BTreeSet<ContentType>,
    #[serde(default)]
    pub quality: Option<Quality>,
    /// What it shows that needs a human's permission; mandatory (possibly empty) for an AI image.
    #[serde(default)]
    pub depicts: Option<BTreeSet<Depicts>>,
    /// The inbox persons it shows.
    #[serde(default)]
    pub people: BTreeSet<Uuid>,
    /// The share permission: mandatory from an owner or manager; an agent gives one only for an
    /// AI image that depicts nothing and names no person.
    #[serde(default)]
    pub share: Option<SharePermission>,
    /// When it was taken, if the file's bytes do not say.
    #[serde(default, with = "jt_studio::time_compat::option")]
    pub captured_at: Option<OffsetDateTime>,
}

/// `studio.material_add`'s answer: the material and the olays its capture day suggests.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MaterialAddOut {
    pub material: Material,
    pub olay_suggestions: Vec<Olay>,
}

/// What `studio.material_add`'s request key keeps (D40): the material's id and its suggested
/// olays', never the records, which name people and hold the owner's words. A replay reads them as
/// they are now: after an erasure, the redacted material.
#[derive(Serialize, Deserialize)]
struct AddReceipt {
    material_id: MaterialId,
    olay_suggestions: Vec<OlayId>,
}

impl AddReceipt {
    fn of(out: &MaterialAddOut) -> Self {
        Self {
            material_id: out.material.id,
            olay_suggestions: out.olay_suggestions.iter().map(|o| o.id).collect(),
        }
    }

    /// The answer the receipt names, read again.
    async fn read(r: &mut dyn TenantRepos, receipt: Value) -> Result<MaterialAddOut, AppError> {
        let AddReceipt {
            material_id,
            olay_suggestions,
        } = decode(receipt)?;
        let material = load(r, material_id).await?;
        let mut olays = Vec::new();
        for id in olay_suggestions {
            if let Some(o) = r.studio_materials().get_olay(id).await? {
                olays.push(o);
            }
        }
        Ok(MaterialAddOut {
            material,
            olay_suggestions: olays,
        })
    }
}

/// `studio.material_tag`'s input: each field given replaces that set (`[]` empties it; `null`
/// clears the quality).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialTagInput {
    pub material_id: MaterialId,
    pub expected_revision: u64,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub labels: Option<BTreeSet<String>>,
    /// Absent leaves the date unchanged; null explicitly clears it.
    #[serde(default, deserialize_with = "nullable_capture_time")]
    pub captured_at: Option<Option<OffsetDateTime>>,
    #[serde(default)]
    pub product_groups: Option<BTreeSet<ProductGroup>>,
    #[serde(default)]
    pub doors: Option<BTreeSet<Door>>,
    #[serde(default)]
    pub content_types: Option<BTreeSet<ContentType>>,
    #[serde(default, deserialize_with = "nullable")]
    pub quality: Option<Option<Quality>>,
    #[serde(default)]
    pub depicts: Option<BTreeSet<Depicts>>,
    #[serde(default)]
    pub people: Option<BTreeSet<Uuid>>,
    /// The product or character the picture is the fixed example of ([`Material::reference`]);
    /// null: of none any more.
    #[serde(default, deserialize_with = "nullable")]
    pub reference: Option<Option<String>>,
    /// The only calendar it may go out in ([`Material::kept_for`]); null: any.
    #[serde(default, deserialize_with = "nullable")]
    pub kept_for: Option<Option<String>>,
}

fn nullable_capture_time<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Option<OffsetDateTime>>, D::Error> {
    jt_studio::time_compat::option::deserialize(d).map(Some)
}

/// One material, by id.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialIdInput {
    pub material_id: MaterialId,
}

/// Which materials `studio.materials_list` answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialState {
    /// Not erased.
    #[default]
    Live,
    Erased,
    /// Live, and waiting for a person: no share permission, an AI image that depicts something or
    /// names a person and whose permission an agent set, no quality, or tags no person reviewed.
    NeedsReview,
    /// Live, and the fixed example of a product or character ([`Material::reference`]).
    Reference,
    /// Live, and nobody has said yet where it may be shown.
    Unshared,
    /// Live, and allowed to be shown to someone.
    Shared,
    /// Ready for a post as it stands: shared, filed, and good enough to publish.
    Postable,
    All,
}

/// `studio.materials_list`'s filter.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialsQuery {
    #[serde(default)]
    pub olay_id: Option<OlayId>,
    /// Only those in genel, which belong to no olay. Not with `olay_id`.
    #[serde(default)]
    pub genel: bool,
    #[serde(default)]
    pub state: MaterialState,
    /// Words to find in its name, labels, collection, description, speech or shoot request.
    #[serde(default)]
    pub q: Option<String>,
    /// Only files of these media types, apart by commas (`image/jpeg,image/png`).
    #[serde(default)]
    pub mime: Option<String>,
    /// How many to answer: 1..=[`MAX_MATERIALS_PAGE`], [`MATERIALS_PAGE`] unless said.
    #[serde(default)]
    pub limit: Option<usize>,
    /// The previous page's `next_after`, with the same filters.
    #[serde(default)]
    pub after: Option<MaterialId>,
    /// Whether the answer names where a small copy of each picture is read (`small_urls`).
    #[serde(default)]
    pub small: bool,
    /// Only those that may go out in this calendar: the calendar module or a copy of it.
    #[serde(default)]
    pub module_id: Option<String>,
}

/// How many materials a page holds unless said.
pub const MATERIALS_PAGE: usize = 40;
pub const MAX_MATERIALS_PAGE: usize = 100;

/// A page of the library.
#[derive(Clone, Debug, Serialize)]
pub struct MaterialsOut {
    pub materials: Vec<Material>,
    /// How many fit the filters, on every page together.
    pub total: usize,
    /// While more follow: the next page's `after`.
    pub next_after: Option<MaterialId>,
    /// Asked with `small`: a short-lived address of a small copy of each picture on this page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub small_urls: Option<std::collections::BTreeMap<MaterialId, String>>,
}

/// `studio.material_permission`'s input.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialPermissionInput {
    pub material_id: MaterialId,
    pub expected_revision: u64,
    pub permission: SharePermission,
    /// Who among the people shown said yes, and how.
    #[serde(default)]
    pub consent: Option<String>,
}

/// `studio.material_free`'s input.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialFreeInput {
    pub material_id: MaterialId,
    pub expected_revision: u64,
    pub free: bool,
}

/// `studio.material_bind`'s input.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialBindInput {
    pub material_id: MaterialId,
    pub expected_revision: u64,
    pub binding: Binding,
}

/// `studio.material_delete`'s input.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialDeleteInput {
    pub material_id: MaterialId,
    pub expected_revision: u64,
    #[serde(default)]
    pub confirm: bool,
}

/// A publication that showed a material.
#[derive(Clone, Debug, Serialize)]
pub struct PublishedIn {
    pub publication_id: PublicationId,
    pub capability_id: CapabilityId,
    pub external_id: String,
    pub url: Option<Url>,
    #[serde(with = "jt_studio::time_compat")]
    pub published_at: OffsetDateTime,
}

/// A piece revision that showed a material, its slot and what it was published as. Posts stay on
/// their provider when a material is deleted (spec §9.3): this names them.
#[derive(Clone, Debug, Serialize)]
pub struct UsedIn {
    pub slot_id: SlotId,
    pub piece_id: PieceId,
    pub revision: u64,
    pub role: UseRole,
    pub slot_state: Option<SlotState>,
    #[serde(with = "jt_studio::time_compat::option")]
    pub scheduled_at: Option<OffsetDateTime>,
    pub publications: Vec<PublishedIn>,
}

/// A material with where it was used.
#[derive(Clone, Debug, Serialize)]
pub struct MaterialDetail {
    pub material: Material,
    pub used_in: Vec<UsedIn>,
    /// Where the paper behind its permission opens, for a few minutes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rights_document_url: Option<String>,
}

/// One material a slot's piece may show (`studio.slot_materials`).
#[derive(Clone, Debug, Serialize)]
pub struct SlotCandidate {
    pub material_id: MaterialId,
    pub file_id: FileId,
    pub mime: String,
    pub subject: Subject,
    pub role: UseRole,
    pub matches_need: bool,
}

/// A material a slot's piece may not show, with why.
#[derive(Clone, Debug, Serialize)]
pub struct SlotRefusal {
    pub material_id: MaterialId,
    pub code: &'static str,
}

/// `studio.slot_materials`'s answer.
#[derive(Clone, Debug, Serialize)]
pub struct SlotMaterialsOut {
    pub slot_id: SlotId,
    #[serde(with = "jt_studio::time_compat")]
    pub scheduled_at: OffsetDateTime,
    /// The tags the slot's anchor needs, from its hypothesis's segment and its content type.
    pub need: SlotNeed,
    /// Best first: the anchors that match the need, the other anchors, the supporting visuals.
    pub candidates: Vec<SlotCandidate>,
    pub refused: Vec<SlotRefusal>,
}

/// The slot of the path, for `studio.slot_materials`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlotMaterialsInput {
    pub slot_id: SlotId,
}

fn keys<T: TagKey>(set: &BTreeSet<T>) -> Vec<&'static str> {
    set.iter().map(|t| t.key()).collect()
}

/// The ledger payload of a material: ids, binding and origin kinds, permission and tag keys.
fn summary(m: &Material) -> Value {
    json!({
        "file_id": m.file_id,
        "binding": match m.binding { Binding::Olay { .. } => "olay", Binding::Genel => "genel", Binding::Unfiled => "unfiled" },
        "olay_id": m.olay_id(),
        "origin": match &m.origin { Origin::Real => "real", Origin::AiGenerated { .. } => "ai_generated" },
        "generator": match &m.origin { Origin::Real => None, Origin::AiGenerated { generator } => Some(generator) },
        "share": m.share.as_ref().map(|s| s.permission),
        "share_by_human": m.share.as_ref().map(|s| s.by.is_some()),
        "freed": m.freed.is_some(),
        "product_groups": keys(&m.tags.product_groups),
        "doors": keys(&m.tags.doors),
        "content_types": keys(&m.tags.content_types),
        "label_count": m.tags.labels.len(),
        "quality": m.tags.quality.map(Quality::key),
        "depicts": keys(&m.tags.depicts),
        "people": m.people.len(),
        "revision": m.revision,
    })
}

pub(super) async fn append(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    action: &str,
    m: &Material,
    extra: Value,
) -> Result<(), AppError> {
    let mut payload = summary(m);
    if let (Some(p), Value::Object(more)) = (payload.as_object_mut(), extra) {
        p.extend(more);
    }
    r.ledger()
        .append(ledger_entry(ctx, action, "studio_material", m.id, payload)?)
        .await?;
    Ok(())
}

/// The material of `id`, `NOT_FOUND` when there is none.
pub(super) async fn load(r: &mut dyn TenantRepos, id: MaterialId) -> Result<Material, AppError> {
    r.studio_materials()
        .get_material(id)
        .await?
        .ok_or_else(|| AppError::not_found("material"))
}

/// The live material of `id` at `expected_revision`, for a change.
pub(super) async fn live(
    r: &mut dyn TenantRepos,
    id: MaterialId,
    expected_revision: u64,
) -> Result<Material, AppError> {
    let m = load(r, id).await?;
    if m.erased_at.is_some() {
        return Err(conflict("material_erased"));
    }
    if m.revision != expected_revision {
        return Err(AppError::conflict("material revision changed"));
    }
    Ok(m)
}

/// `m` at its next revision.
pub(super) fn next(mut m: Material) -> Result<Material, AppError> {
    m.revision = m
        .revision
        .checked_add(1)
        .ok_or_else(|| AppError::conflict("revision overflow"))?;
    Ok(m)
}

/// Where material `m` was used: each piece revision that showed it, its slot and publications.
pub(crate) async fn detail(
    r: &mut dyn TenantRepos,
    material: Material,
) -> Result<MaterialDetail, AppError> {
    let uses = r.studio_materials().uses_of(material.id).await?;
    let shown_in: Vec<_> = uses.iter().map(|u| u.slot_id).collect();
    let publications = r.studio().publications_of(&shown_in).await?;
    let mut used_in = Vec::new();
    for u in uses {
        let slot = r.studio().get_slot(u.slot_id).await?;
        used_in.push(UsedIn {
            slot_id: u.slot_id,
            piece_id: u.piece_id,
            revision: u.revision,
            role: u.role,
            slot_state: slot.as_ref().map(|s| s.state),
            scheduled_at: slot.as_ref().map(|s| s.scheduled_at),
            publications: publications
                .iter()
                .filter(|p| p.piece_id == u.piece_id)
                .map(|p| PublishedIn {
                    publication_id: p.id,
                    capability_id: p.capability_id,
                    external_id: p.external_id.clone(),
                    url: p.url.clone(),
                    published_at: p.published_at,
                })
                .collect(),
        });
    }
    Ok(MaterialDetail {
        material,
        used_in,
        rights_document_url: None,
    })
}

/// Whether a person still has to look at `m` (`MaterialState::NeedsReview`).
fn needs_review(m: &Material) -> bool {
    m.erased_at.is_none()
        && !m.brand_logo
        && (m.share.is_none()
            || (m.needs_human_permission() && m.share.as_ref().is_some_and(|s| s.by.is_none()))
            || m.tags.quality.is_none()
            || m.tags_reviewed_by.is_none())
}

/// Whether `m` is one of `state`'s.
fn in_state(m: &Material, state: MaterialState) -> bool {
    let live = m.erased_at.is_none();
    let shared = m
        .share
        .as_ref()
        .is_some_and(|s| s.permission != SharePermission::NotShareable);
    match state {
        MaterialState::Live => live,
        MaterialState::Erased => !live,
        MaterialState::NeedsReview => needs_review(m),
        MaterialState::Reference => live && m.reference.is_some(),
        MaterialState::Unshared => live && m.share.is_none(),
        MaterialState::Shared => live && shared,
        MaterialState::Postable => {
            live && shared
                && !matches!(m.binding, Binding::Unfiled)
                && m.tags.quality == Some(Quality::Publishable)
        }
        MaterialState::All => true,
    }
}

/// A page of the workspace's materials, newest first: `state` (live unless said), `olay_id` and
/// `genel` filter, `q` searches (the closest first). A page starts after a material's place in
/// that order, so a file added, or one that left a filter, in between repeats and hides none. In a
/// search that place is its closeness: once `after` itself fits no more, the search starts again.
pub async fn materials_list(
    d: &Deps,
    ctx: &Ctx,
    q: MaterialsQuery,
) -> Result<MaterialsOut, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.materials_list",
    ))?;
    let limit = q.limit.unwrap_or(MATERIALS_PAGE);
    if !(1..=MAX_MATERIALS_PAGE).contains(&limit) {
        return Err(AppError::validation(
            "limit is 1..=100",
            json!({"field":"limit"}),
        ));
    }
    if q.genel && q.olay_id.is_some() {
        return Err(AppError::validation(
            "give genel or olay_id, not both",
            json!({"field":"genel"}),
        ));
    }
    let terms = super::search::terms(q.q.as_deref().unwrap_or(""));
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    // Refuses a calendar that is not here.
    copies::Scope::read(r.as_mut(), q.module_id.as_deref()).await?;
    let keeping = match q.module_id {
        Some(_) => Some(copies::Keeping::load(r.as_mut()).await?),
        None => None,
    };
    let all = r.studio_materials().list_materials().await?;
    let score = scorer(r.as_mut(), &terms).await?;
    // The closest first, then the newest.
    let place = |near: u32, m: &Material| std::cmp::Reverse((near, m.created_at, m.id));
    let after = match q.after {
        Some(id) => {
            let last = all.iter().find(|m| m.id == id).ok_or_else(|| {
                AppError::validation(
                    "after is the previous page's next_after",
                    json!({"field":"after"}),
                )
            })?;
            let near = score(last).ok_or_else(|| {
                AppError::validation(
                    "after no longer fits q: read again from the first page, without after",
                    json!({"field":"after"}),
                )
            })?;
            Some(place(near, last))
        }
        None => None,
    };
    let mut found: Vec<_> = all
        .into_iter()
        .filter(|m| q.olay_id.is_none_or(|o| m.olay_id() == Some(o)))
        .filter(|m| !q.genel || matches!(m.binding, Binding::Genel))
        .filter(|m| in_state(m, q.state))
        .filter(|m| match (&keeping, &q.module_id) {
            (Some(k), Some(id)) => k.fits(m.id, id),
            _ => true,
        })
        .filter(|m| {
            q.mime
                .as_ref()
                .is_none_or(|t| t.split(',').any(|t| t.trim() == m.mime))
        })
        .filter_map(|m| Some((place(score(&m)?, &m), m)))
        .collect();
    found.sort_by_key(|(place, _)| *place);
    let total = found.len();
    let mut rest = found
        .into_iter()
        .filter(|(place, _)| after.is_none_or(|a| *place > a))
        .map(|(_, m)| m);
    let materials: Vec<Material> = rest.by_ref().take(limit).collect();
    let next_after = rest.next().and(materials.last()).map(|m| m.id);
    let small_urls = if q.small {
        let mut urls = std::collections::BTreeMap::new();
        for m in &materials {
            if let Some(url) = super::intelligence::small_url(d, ctx, m).await? {
                urls.insert(m.id, url);
            }
        }
        Some(urls)
    } else {
        None
    };
    Ok(MaterialsOut {
        materials,
        total,
        next_after,
        small_urls,
    })
}

/// How well a material fits `terms`: `None` when it does not, the same for all without terms.
async fn scorer(
    r: &mut dyn TenantRepos,
    terms: &[String],
) -> Result<impl Fn(&Material) -> Option<u32>, AppError> {
    let mut seen = std::collections::HashMap::new();
    let mut asked = std::collections::HashMap::new();
    if !terms.is_empty() {
        for row in r.studio_materials().list_intelligence().await? {
            seen.insert(row.material_id, row.intelligence);
        }
        for s in r.studio_materials().list_shoot_requests().await? {
            asked.insert(s.id, s.text);
        }
    }
    let terms = terms.to_vec();
    Ok(move |m: &Material| {
        if terms.is_empty() {
            return Some(0);
        }
        let shoot = m.upload_for.as_ref().and_then(|u| u.shoot_request_id);
        let text = shoot.and_then(|id| asked.get(&id)).map(String::as_str);
        super::search::fit(&terms, m, seen.get(&m.id), text)
    })
}

/// One material with where it was used.
pub async fn material_get(
    d: &Deps,
    ctx: &Ctx,
    i: MaterialIdInput,
) -> Result<MaterialDetail, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.material_get",
    ))?;
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    let m = load(r.as_mut(), i.material_id).await?;
    let document = m
        .rights
        .as_ref()
        .and_then(|x| x.document)
        .filter(|_| m.erased_at.is_none());
    let mut out = detail(r.as_mut(), m).await?;
    drop(r);
    if let Some(file) = document {
        let until = ctx.now + time::Duration::minutes(15);
        out.rights_document_url = Some(
            d.files
                .device_url(ctx.workspace_id, file, until)
                .await?
                .to_string(),
        );
    }
    Ok(out)
}

/// The file `file` names, a live Studio file of the workspace (`NOT_FOUND`).
pub(super) async fn stored_file(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    file: FileId,
) -> Result<StoredFile, AppError> {
    r.studio()
        .get_file(file)
        .await?
        .filter(|f| f.workspace_id == ctx.workspace_id && f.deleted_at.is_none())
        .ok_or_else(|| AppError::not_found("file"))
}

/// What `material_add` checks before and after reading the file's bytes: the file is stored and no
/// material's yet, its bytes are no material's (D36), and the olay exists.
async fn add_checks(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    i: &MaterialAddInput,
) -> Result<StoredFile, AppError> {
    let file = stored_file(r, ctx, i.file_id).await?;
    // A PDF is stored for the knowledge base only (design 2026-11-19 D17): it is never posted.
    if !crate::usecases::materials::files::is_media(&file.mime) {
        return Err(AppError::validation(
            "a material is an image or an MP4 video; a PDF stays knowledge",
            json!({"field":"file_id","reason":"file_not_media"}),
        ));
    }
    if let Some(m) = r.studio_materials().material_by_file(i.file_id).await? {
        return Err(AppError {
            details: json!({"reason":"file_has_material","material_id":m.id}),
            ..conflict("file_has_material")
        });
    }
    // The same bytes under a new file id: a photo once refused, deleted or erased with its person
    // never comes back as another material, real or "AI" (D36, D37).
    if let Some(m) = r
        .studio_materials()
        .material_by_sha256(&file.sha256)
        .await?
    {
        return Err(AppError {
            details: json!({"reason":"duplicate_material_file","material_id":m.id}),
            ..conflict("duplicate_material_file")
        });
    }
    if let Some(o) = i.olay_id
        && r.studio_materials().get_olay(o).await?.is_none()
    {
        return Err(AppError::not_found("olay"));
    }
    Ok(file)
}

/// Puts a file new in the library on the map, for whoever takes materials.
pub(crate) async fn put_material_record(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    material: &Material,
) -> Result<(), AppError> {
    // A file shot for an idea is made from that idea.
    let mut made_from = Vec::new();
    if let Some(shoot) = material
        .upload_for
        .as_ref()
        .and_then(|u| u.shoot_request_id)
    {
        made_from.extend(super::shoots::idea_of(r, shoot).await?);
    }
    crate::usecases::flow::put_builtin(
        r,
        ctx,
        "materials",
        crate::usecases::flow::kind::MATERIAL,
        &format!("material:{}", material.id),
        if material.title.trim().is_empty() {
            "New material"
        } else {
            &material.title
        },
        &material.mime,
        Some("/materials".into()),
        json!({"material_id": material.id, "mime": material.mime}),
        &made_from,
    )
    .await
}

/// Keeps the stored image `file_id` as the business's own logo and answers its material: genel,
/// shared by [`BRAND_LOGO_RULE`] and never analysed, so neither the logo nor a post drawn with it
/// waits for a person. A file that already is the logo is answered as it is. The caller holds the
/// control lock.
pub(crate) async fn keep_brand_logo(
    d: &Deps,
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    file_id: FileId,
    origin: &Origin,
) -> Result<MaterialId, AppError> {
    let file = stored_file(r, ctx, file_id).await?;
    let held = match r.studio_materials().material_by_file(file_id).await? {
        Some(m) => Some(m),
        None => {
            r.studio_materials()
                .material_by_sha256(&file.sha256)
                .await?
        }
    };
    if let Some(m) = held {
        if m.brand_logo && m.erased_at.is_none() {
            return Ok(m.id);
        }
        return Err(AppError {
            message: "the file is a material of the library already: name it as \
                      tokens.logo_material_id"
                .into(),
            details: json!({"reason":"file_has_material","material_id":m.id}),
            ..conflict("file_has_material")
        });
    }
    let material = Material {
        id: MaterialId(d.ids.uuid()),
        workspace_id: ctx.workspace_id,
        file_id,
        mime: file.mime,
        title: "Logo".into(),
        origin: declared_origin(r, origin).await?,
        binding: Binding::Genel,
        freed: None,
        share: Some(ShareDecision {
            permission: SharePermission::Shareable,
            by: None,
            at: ctx.now,
            rule: Some(BRAND_LOGO_RULE.into()),
            consent: None,
        }),
        tags: Tags::default(),
        tags_reviewed_by: person(ctx),
        people: BTreeSet::new(),
        captured_at: None,
        created_by: ctx.actor.clone(),
        revision: 1,
        created_at: ctx.now,
        erased_at: None,
        upload_for: None,
        composition: None,
        rights: None,
        reference: None,
        brand_logo: true,
        kept_for: None,
        unknown: Default::default(),
    };
    material.validate().map_err(invalid)?;
    r.studio_materials()
        .insert_material(material.clone())
        .await?;
    r.studio_materials()
        .save_intelligence(super::intelligence::logo_record(&material, ctx.now))
        .await?;
    append(
        r,
        ctx,
        "studio.material.added",
        &material,
        json!({"brand_logo": true}),
    )
    .await?;
    Ok(material.id)
}

/// The generator name as one model, however it was spelled: the same letters and digits, `-`,
/// `.` and `_` alike, ignoring case.
fn same_model(a: &str, b: &str) -> bool {
    let bare = |s: &str| -> String {
        s.chars()
            .filter(|c| !matches!(c, '-' | '.' | '_'))
            .flat_map(char::to_lowercase)
            .collect()
    };
    bare(a) == bare(b)
}

/// An AI material's origin, its generator named as the model an agent declared
/// (`content.models_declare`) when one is spelled the same way ([`same_model`]), so that one
/// model is one name whoever adds its images; a generator no model matches stays as written.
async fn declared_origin(r: &mut dyn TenantRepos, origin: &Origin) -> Result<Origin, AppError> {
    let Origin::AiGenerated { generator } = origin else {
        return Ok(origin.clone());
    };
    let models = r.studio_models().models().await?;
    let named = models
        .iter()
        .filter(|m| m.status == crate::ports::studio_models::ModelStatus::Live)
        .chain(models.iter())
        .map(|m| m.key.to_lowercase())
        .find(|k| same_model(k, generator) && jt_studio::valid_generator(k));
    Ok(Origin::AiGenerated {
        generator: named.unwrap_or_else(|| generator.clone()),
    })
}

/// What a new material is given by who adds it.
struct Decided {
    binding: Binding,
    depicts: BTreeSet<Depicts>,
    freed: Option<HumanMark>,
    share: Option<ShareDecision>,
}

/// Who decides what of a new material (D4, D5, D8, D17): its binding, its `depicts`, a real genel
/// material's freeing and its share permission, or the refusal.
fn decide(ctx: &Ctx, i: &MaterialAddInput) -> Result<Decided, AppError> {
    let ai = matches!(i.origin, Origin::AiGenerated { .. });
    let binding = match (i.olay_id, i.genel) {
        (Some(olay_id), false) => Binding::Olay { olay_id },
        (None, true) => Binding::Genel,
        // A person dropping a file with no form (design 2026-11-18 §3): it waits, unfiled, in the
        // analysis queue. An agent names the olay (or genel) of what it adds, as before.
        (None, false) if person(ctx).is_some() => Binding::Unfiled,
        _ => {
            return Err(refused(
                "olay_id",
                "olay_or_genel",
                "a material names its olay, or is genel",
            ));
        }
    };
    let depicts = match (&i.depicts, ai) {
        (Some(d), _) => d.clone(),
        (None, false) => BTreeSet::new(),
        (None, true) => {
            return Err(refused(
                "depicts",
                "depicts_required",
                "an AI image names what it depicts (an empty list when nothing)",
            ));
        }
    };
    let by = decider(ctx);
    let freed = match (&binding, ai, by) {
        (Binding::Genel, false, Some(by)) => Some(HumanMark { by, at: ctx.now }),
        (Binding::Genel, false, None) => return Err(human_required()),
        _ => None,
    };
    let share = match (i.share, by) {
        (Some(permission), Some(by)) => Some(ShareDecision {
            permission,
            by: Some(by),
            at: ctx.now,
            rule: None,
            consent: None,
        }),
        // An unfiled upload carries no form: its permission is given later, by the analysis's
        // rule or a person, and until then nothing may use it anyway.
        (None, Some(_)) if binding == Binding::Unfiled => None,
        (None, Some(_)) => {
            return Err(refused(
                "share",
                "share_required",
                "the share permission is the adding person's decision",
            ));
        }
        // A named person counts as a `depicts` flag (D38).
        (Some(permission), None) if ai && depicts.is_empty() && i.people.is_empty() => {
            Some(ShareDecision {
                permission,
                by: None,
                at: ctx.now,
                rule: None,
                consent: None,
            })
        }
        (Some(_), None) => return Err(human_required()),
        (None, None) => None,
    };
    Ok(Decided {
        binding,
        depicts,
        freed,
        share,
    })
}

/// The quality a new material starts with. Whoever makes a visual does not grade it in the same
/// breath: an agent's `publishable` for an AI visual is left out, so nothing publishes it until its
/// analysis looked at the file and gave its verdict.
fn first_quality(ctx: &Ctx, i: &MaterialAddInput) -> Option<jt_studio::Quality> {
    i.quality.filter(|q| {
        person(ctx).is_some() || *q != jt_studio::Quality::Publishable || i.origin == Origin::Real
    })
}

/// Adds a stored file to the library as a material (spec §5.3). Its capture time is read from its
/// bytes (outside any transaction, a JPEG's first part or a video's boxes up to `mvhd`, never the
/// whole file, D41), else taken from the input; the answer names the olays whose dates contain its
/// Istanbul day. Nothing is bound by that suggestion.
///
/// The rules of who decides what (D4, D5, D17): an owner or manager in person gives the share
/// permission (mandatory) and may add a real genel material, which that frees; an agent (or
/// another person) adds a real material with no permission, and an AI image with a permission only
/// while it depicts nothing and names no person (D38). An AI image names its `depicts` (possibly
/// empty). Replayed by `request_key`, answering the material and the suggested olays as they are
/// now (D40). A PDF is `VALIDATION` `file_not_media`: it is stored for the knowledge base only
/// (design 2026-11-19 D17).
pub async fn material_add(
    d: &Deps,
    ctx: &Ctx,
    i: MaterialAddInput,
) -> Result<MaterialAddOut, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.material_add",
    ))?;
    key(&i.request_key)?;
    let payload = json!(crate::usecases::hash_token(&encode(&i)?.to_string()));
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    if let Some(v) = r
        .studio()
        .request_replay("studio.material_add", &i.request_key, &payload)
        .await?
    {
        return AddReceipt::read(r.as_mut(), v).await;
    }
    let Decided {
        binding,
        depicts,
        freed,
        share,
    } = decide(ctx, &i)?;
    let file = add_checks(r.as_mut(), ctx, &i).await?;
    let origin = declared_origin(r.as_mut(), &i.origin).await?;
    drop(r);
    // The capture time, from what the stored bytes say of themselves, read under no transaction
    // and without holding the file (D41).
    let embedded_capture = super::capture::capture_time_of(d, &file).await?;
    let captured_at = embedded_capture.or(i.captured_at);
    // An owner's or manager's own upload with no form needs no permission of its own: the analysis
    // shares it by the person-upload rule when it shows no person and no mark. Anything it finds,
    // and any other person's upload, waits for `İzin ver`.
    let upload_for = decider(ctx)
        .filter(|_| binding == Binding::Unfiled && share.is_none() && origin == Origin::Real)
        .map(|by| crate::usecases::content::pending::upload_for(by, ctx.now));
    let material = Material {
        id: MaterialId(d.ids.uuid()),
        workspace_id: ctx.workspace_id,
        file_id: file.id,
        mime: file.mime.clone(),
        title: i.title.clone(),
        origin,
        binding,
        freed,
        share,
        tags: Tags {
            labels: jt_studio::normalize_material_labels(
                &i.labels.iter().cloned().collect::<Vec<_>>(),
            )
            .map_err(invalid)?,
            product_groups: i.product_groups.clone(),
            doors: i.doors.clone(),
            content_types: i.content_types.clone(),
            quality: first_quality(ctx, &i),
            depicts,
        },
        tags_reviewed_by: person(ctx),
        people: i.people.clone(),
        captured_at,
        created_by: ctx.actor.clone(),
        revision: 1,
        created_at: ctx.now,
        erased_at: None,
        upload_for,
        composition: None,
        rights: None,
        reference: None,
        brand_logo: false,
        kept_for: None,
        unknown: Default::default(),
    };
    material.validate().map_err(invalid)?;
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    if !material.people.is_empty() {
        r.people().lock_workspace().await?;
    }
    if let Some(v) = r
        .studio()
        .request_replay("studio.material_add", &i.request_key, &payload)
        .await?
    {
        return AddReceipt::read(r.as_mut(), v).await;
    }
    r.studio_control().lock_control().await?;
    add_checks(r.as_mut(), ctx, &i).await?;
    check_people(r.as_mut(), material.people.iter().copied()).await?;
    r.studio_materials()
        .insert_material(material.clone())
        .await?;
    super::intelligence::enqueue_material_analysis(
        r.as_mut(),
        &material,
        ctx.now,
        if embedded_capture.is_some() {
            crate::ports::materials::DateSource::Exif
        } else if i.captured_at.is_some() {
            crate::ports::materials::DateSource::Manual
        } else {
            crate::ports::materials::DateSource::Unknown
        },
    )
    .await?;
    if person(ctx).is_some() {
        let mut manual_fields = Vec::new();
        if !i.labels.is_empty() {
            manual_fields.push("labels");
        }
        if i.quality.is_some() {
            manual_fields.push("quality");
        }
        if !manual_fields.is_empty() {
            super::intelligence::mark_material_intelligence_manual(
                r.as_mut(),
                &material,
                &manual_fields,
                ctx.now,
            )
            .await?;
        }
    }
    append(
        r.as_mut(),
        ctx,
        "studio.material.added",
        &material,
        json!({}),
    )
    .await?;
    put_material_record(r.as_mut(), ctx, &material).await?;
    let olays = r.studio_materials().list_olays().await?;
    let out = MaterialAddOut {
        olay_suggestions: material
            .captured_at
            .map(|at| {
                olay_suggestions(&olays, istanbul_day(at))
                    .into_iter()
                    .cloned()
                    .collect()
            })
            .unwrap_or_default(),
        material,
    };
    r.studio()
        .request_receipt(
            "studio.material_add",
            &i.request_key,
            &payload,
            &encode(&AddReceipt::of(&out))?,
        )
        .await?;
    // A person's upload waits for its analysis: the agent that analyses is woken for it.
    crate::usecases::wake::request(
        r.as_mut(),
        ctx,
        &[crate::usecases::wake::MATERIALS],
        crate::usecases::wake::WakeReason::MaterialUploaded,
    )
    .await?;
    r.commit().await?;
    Ok(out)
}

/// Changes a material's tags, quality, depicts and people at its expected revision. A person's
/// edit marks the tags reviewed by them; an agent's is a suggestion again (no reviewer), and an
/// agent never removes a `depicts` flag or a person (privacy markers only a person corrects). A
/// new `depicts` flag or a new person clears the material's share permission, whether an agent or
/// a human gave it: an owner or manager decides again, and meanwhile it is listed as needing
/// review (D5, D17, D38, D45). Removing a marker keeps the permission.
pub async fn material_tag(d: &Deps, ctx: &Ctx, i: MaterialTagInput) -> Result<Material, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.material_tag",
    ))?;
    let given = [
        ("title", i.title.is_some()),
        ("labels", i.labels.is_some()),
        ("captured_at", i.captured_at.is_some()),
        ("product_groups", i.product_groups.is_some()),
        ("doors", i.doors.is_some()),
        ("content_types", i.content_types.is_some()),
        ("quality", i.quality.is_some()),
        ("depicts", i.depicts.is_some()),
        ("people", i.people.is_some()),
        ("reference", i.reference.is_some()),
        ("kept_for", i.kept_for.is_some()),
    ];
    let fields: Vec<&str> = given.iter().filter(|(_, g)| *g).map(|(f, _)| *f).collect();
    if fields.is_empty() {
        return Err(crate::usecases::nothing_to_change(&given.map(|(f, _)| f)));
    }
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    if i.people.as_ref().is_some_and(|p| !p.is_empty()) {
        r.people().lock_workspace().await?;
    }
    r.studio_control().lock_control().await?;
    let current = live(r.as_mut(), i.material_id, i.expected_revision).await?;
    let reviewer = person(ctx);
    if reviewer.is_none() {
        if i.depicts
            .as_ref()
            .is_some_and(|d| !current.tags.depicts.is_subset(d))
        {
            return Err(person_required("depicts"));
        }
        if i.people
            .as_ref()
            .is_some_and(|p| !current.people.is_subset(p))
        {
            return Err(person_required("people"));
        }
    }
    let mut m = next(current.clone())?;
    if let Some(v) = i.title {
        m.title = v.trim().to_owned();
    }
    if let Some(v) = i.labels {
        m.tags.labels = jt_studio::normalize_material_labels(&v.into_iter().collect::<Vec<_>>())
            .map_err(invalid)?;
    }
    if let Some(v) = i.captured_at {
        m.captured_at = v;
    }
    if let Some(v) = i.product_groups {
        m.tags.product_groups = v;
    }
    if let Some(v) = i.doors {
        m.tags.doors = v;
    }
    if let Some(v) = i.content_types {
        m.tags.content_types = v;
    }
    if let Some(v) = i.quality {
        m.tags.quality = v;
    }
    if let Some(v) = i.depicts {
        m.tags.depicts = v;
    }
    if let Some(v) = i.people {
        m.people = v;
    }
    if let Some(v) = i.reference {
        m.reference = v.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    }
    if let Some(v) = i.kept_for {
        m.kept_for = copies::keepable(r.as_mut(), &current, v).await?;
    }
    if super::is_agent(ctx) {
        let metadata = super::intelligence::record(r.as_mut(), &current, ctx.now).await?;
        let changed: Vec<_> = [
            ("title", m.title != current.title),
            ("labels", m.tags.labels != current.tags.labels),
            ("captured_at", m.captured_at != current.captured_at),
            ("quality", m.tags.quality != current.tags.quality),
        ]
        .into_iter()
        .filter(|(field, changed)| *changed && metadata.intelligence.manual_fields.contains(*field))
        .map(|(field, _)| field)
        .collect();
        // Only a look at the file grades an AI visual publishable (`first_quality`).
        if current.is_ai()
            && current.composition.is_none()
            && current.tags.quality.is_none()
            && m.tags.quality == Some(jt_studio::Quality::Publishable)
            && metadata.intelligence.status != crate::ports::materials::AnalysisStatus::Completed
        {
            return Err(conflict("analysis_required"));
        }
        if !changed.is_empty() {
            return Err(AppError {
                details: json!({"reason":"material_manual_field_locked","fields":changed}),
                ..conflict("material_manual_field_locked")
            });
        }
    }
    m.tags_reviewed_by = reviewer;
    // A new privacy marker reopens the permission, whoever gave it: it was given for what the
    // material was known to show (D45). An agent's own permission never covers a marker (D38).
    let marked =
        !m.tags.depicts.is_subset(&current.tags.depicts) || !m.people.is_subset(&current.people);
    let share_cleared = m
        .share
        .as_ref()
        .is_some_and(|s| marked || (s.by.is_none() && m.is_ai() && m.needs_human_permission()));
    if share_cleared {
        m.share = None;
    }
    m.validate().map_err(invalid)?;
    let added: Vec<Uuid> = m.people.difference(&current.people).copied().collect();
    check_people(r.as_mut(), added).await?;
    r.studio_materials()
        .update_material(m.clone(), i.expected_revision)
        .await?;
    // A marker added after a render reaches the slides and stories drawn from this material.
    if marked || m.tags.quality != current.tags.quality {
        super::propagate_markers(r.as_mut(), &m).await?;
    }
    if reviewer.is_some() {
        let manual_fields: Vec<_> = fields
            .iter()
            .copied()
            .filter(|field| ["title", "labels", "captured_at", "quality"].contains(field))
            .collect();
        super::intelligence::mark_material_intelligence_manual(
            r.as_mut(),
            &m,
            &manual_fields,
            ctx.now,
        )
        .await?;
    }
    if share_cleared {
        super::invalidate_material_productions(r.as_mut(), m.id, ctx.now, false).await?;
        // A person's file for a post waits for `İzin ver` again where it is still used (§3.4.4).
        crate::usecases::content::pending::reopened(r.as_mut(), ctx, &m).await?;
    }
    append(
        r.as_mut(),
        ctx,
        "studio.material.tagged",
        &m,
        json!({"fields": fields, "share_cleared": share_cleared}),
    )
    .await?;
    r.commit().await?;
    Ok(m)
}

/// An owner or manager sets a material's share permission in person (D4); revoking is
/// `not_shareable`.
pub async fn material_permission(
    d: &Deps,
    ctx: &Ctx,
    i: MaterialPermissionInput,
) -> Result<Material, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.material_permission",
    ))?;
    let by = crate::usecases::studio::control::human_approver(ctx)?;
    let consent = i
        .consent
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty());
    if consent.is_some_and(|c| c.chars().count() > jt_studio::MAX_CONSENT_CHARS) {
        return Err(refused("consent", "too_long", "at most 500 characters"));
    }
    // A person's own file for a node of a delivered content: its posts are taken back at their
    // platforms before the share stands the redo (design 2026-11-29 §7.7).
    if matches!(
        i.permission,
        SharePermission::Shareable | SharePermission::ProductOnly
    ) {
        crate::usecases::content::pending::before_share(d, ctx, i.material_id).await?;
    }
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    r.studio_control().lock_control().await?;
    let mut m = next(live(r.as_mut(), i.material_id, i.expected_revision).await?)?;
    m.share = Some(ShareDecision {
        permission: i.permission,
        by: Some(by),
        at: ctx.now,
        rule: None,
        consent: consent.map(str::to_owned),
    });
    m.validate().map_err(invalid)?;
    r.studio_materials()
        .update_material(m.clone(), i.expected_revision)
        .await?;
    append(
        r.as_mut(),
        ctx,
        "studio.material.permission_set",
        &m,
        json!({}),
    )
    .await?;
    if m.share
        .as_ref()
        .is_none_or(|s| s.permission != SharePermission::Shareable)
    {
        super::invalidate_material_productions(r.as_mut(), m.id, ctx.now, false).await?;
    }
    // A person's file for a post got its share: the work waiting for it goes on (§3.4.4).
    crate::usecases::content::pending::left(
        d,
        r.as_mut(),
        ctx,
        &m,
        crate::usecases::content::pending::Left::Shared,
    )
    .await?;
    r.commit().await?;
    Ok(m)
}

/// An owner or manager frees a real material for generic content ("genel kullanılabilir", D8), or
/// takes that back. A real genel material stays freed: it is genel because a human freed it.
pub async fn material_free(
    d: &Deps,
    ctx: &Ctx,
    i: MaterialFreeInput,
) -> Result<Material, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.material_free",
    ))?;
    let by = crate::usecases::studio::control::human_approver(ctx)?;
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    r.studio_control().lock_control().await?;
    let mut m = next(live(r.as_mut(), i.material_id, i.expected_revision).await?)?;
    if m.is_ai() {
        return Err(refused(
            "material_id",
            "ai_material",
            "only a real material is freed",
        ));
    }
    if !i.free && m.binding == Binding::Genel {
        return Err(refused(
            "free",
            "genel_stays_freed",
            "a real genel material stays freed; bind it to an olay first",
        ));
    }
    m.freed = i.free.then_some(HumanMark { by, at: ctx.now });
    m.validate().map_err(invalid)?;
    r.studio_materials()
        .update_material(m.clone(), i.expected_revision)
        .await?;
    append(
        r.as_mut(),
        ctx,
        "studio.material.freed",
        &m,
        json!({"free": i.free}),
    )
    .await?;
    r.commit().await?;
    Ok(m)
}

/// An owner or manager binds a material to another olay, or makes it genel (D4); a real material
/// made genel is freed by that decision (D8). An unfiled material is filed the same way (design
/// 2026-11-18 §3); nothing is bound back to unfiled.
pub async fn material_bind(
    d: &Deps,
    ctx: &Ctx,
    i: MaterialBindInput,
) -> Result<Material, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.material_bind",
    ))?;
    let by = crate::usecases::studio::control::human_approver(ctx)?;
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    r.studio_control().lock_control().await?;
    if i.binding == Binding::Unfiled {
        return Err(refused(
            "binding",
            "unfiled_is_not_a_binding",
            "a material is filed into an olay or genel",
        ));
    }
    let mut m = next(live(r.as_mut(), i.material_id, i.expected_revision).await?)?;
    if let Binding::Olay { olay_id } = i.binding
        && r.studio_materials().get_olay(olay_id).await?.is_none()
    {
        return Err(AppError::not_found("olay"));
    }
    let filed = m.is_unfiled();
    m.binding = i.binding;
    if m.binding == Binding::Genel && !m.is_ai() && m.freed.is_none() {
        m.freed = Some(HumanMark { by, at: ctx.now });
    }
    m.validate().map_err(invalid)?;
    r.studio_materials()
        .update_material(m.clone(), i.expected_revision)
        .await?;
    append(
        r.as_mut(),
        ctx,
        "studio.material.bound",
        &m,
        json!({"was_unfiled": filed}),
    )
    .await?;
    r.commit().await?;
    Ok(m)
}

/// An owner or manager deletes a material (`confirm: true`): it is redacted, keeping its id, file
/// id, origin and binding for what it was used in (spec §9.3). Its bytes go at the next
/// `StudioFilesCleanup` run once no publish attempt in flight (queued, sending, unknown) shows it
/// (D43): a provider may still be reading them. Posts already published stay on their provider:
/// `studio.material_get` names them.
pub async fn material_delete(
    d: &Deps,
    ctx: &Ctx,
    i: MaterialDeleteInput,
) -> Result<Material, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.material_delete",
    ))?;
    crate::usecases::studio::control::human_approver(ctx)?;
    if !i.confirm {
        return Err(crate::usecases::invalid(
            "confirm",
            "confirm must be true to delete a material",
        ));
    }
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    r.studio_control().lock_control().await?;
    let current = load(r.as_mut(), i.material_id).await?;
    let m = if current.erased_at.is_some() {
        drop(r);
        current
    } else {
        if current.revision != i.expected_revision {
            return Err(AppError::conflict("material revision changed"));
        }
        let m = current.redacted(ctx.now);
        r.studio_materials()
            .update_material(m.clone(), i.expected_revision)
            .await?;
        r.studio_materials().delete_intelligence(m.id).await?;
        super::invalidate_material_productions(r.as_mut(), m.id, ctx.now, true).await?;
        // No live content keeps a deleted file as a source or waits for it (§3.10.4): a
        // content whose pending files empty goes to its agent again.
        crate::usecases::content::pending::left(
            d,
            r.as_mut(),
            ctx,
            &m,
            crate::usecases::content::pending::Left::Deleted,
        )
        .await?;
        append(r.as_mut(), ctx, "studio.material.deleted", &m, json!({})).await?;
        r.commit().await?;
        m
    };
    Ok(m)
}

/// When each material was shown: the publications of the pieces that showed it.
pub(crate) async fn usage(r: &mut dyn TenantRepos) -> Result<Vec<MaterialUsage>, AppError> {
    let publications = r.studio().list_publications().await?;
    let mut out = Vec::new();
    for m in r.studio_materials().list_materials().await? {
        for u in r.studio_materials().uses_of(m.id).await? {
            out.extend(
                publications
                    .iter()
                    .filter(|p| p.piece_id == u.piece_id)
                    .map(|p| MaterialUsage {
                        material_id: m.id,
                        at: p.published_at,
                    }),
            );
        }
    }
    Ok(out)
}

/// What the slot's piece may show at the slot's time (spec §8): its need, the eligible materials
/// best first, each with the subject it takes and its role, and the refusals of the others.
pub async fn slot_materials(
    d: &Deps,
    ctx: &Ctx,
    i: SlotMaterialsInput,
) -> Result<SlotMaterialsOut, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.slot_materials",
    ))?;
    let mut r = open(d, ctx, jt_tenancy::Permission::MaterialsWork).await?;
    let slot = r
        .studio()
        .get_slot(i.slot_id)
        .await?
        .ok_or_else(|| AppError::not_found("slot"))?;
    let arm = r
        .studio()
        .get_arm(slot.chain.arm_id)
        .await?
        .ok_or_else(|| AppError::not_found("arm"))?;
    let segment = r
        .hypotheses()
        .list(slot.chain.born_version_id)
        .await?
        .into_iter()
        .find(|h| h.id == slot.chain.hypothesis_id)
        .map(|h| h.segment_key)
        .unwrap_or_default();
    let need = SlotNeed::from_keys(&arm.key.content_type, &segment);
    let policy = r.studio_materials().material_policy().await?;
    let materials = r.studio_materials().list_materials().await?;
    let usage = usage(r.as_mut()).await?;
    let blocked = super::blocked_derivatives(r.as_mut()).await?;
    let keeping = copies::Keeping::load(r.as_mut()).await?;
    let elsewhere: BTreeSet<MaterialId> = materials
        .iter()
        .map(|m| m.id)
        .filter(|id| !blocked.contains(id))
        .filter(|id| keeping.elsewhere([*id], slot.capability_id).is_some())
        .collect();
    let out = |id: &MaterialId| blocked.contains(id) || elsewhere.contains(id);
    let lib = crate::usecases::materials::gate::library(r.as_mut(), slot.scheduled_at).await?;
    let (ranked, refusals) = rank_materials(
        &need,
        &materials,
        &usage,
        &policy,
        &lib.context(slot.scheduled_at),
    );
    let of = |id: MaterialId| materials.iter().find(|m| m.id == id);
    Ok(SlotMaterialsOut {
        slot_id: slot.id,
        scheduled_at: slot.scheduled_at,
        need,
        candidates: ranked
            .into_iter()
            .filter(|c| !out(&c.material_id))
            .filter_map(|c| {
                of(c.material_id).map(|m| SlotCandidate {
                    material_id: c.material_id,
                    file_id: m.file_id,
                    mime: m.mime.clone(),
                    subject: c.subject,
                    role: c.role,
                    matches_need: c.matches_need,
                })
            })
            .collect(),
        refused: refusals
            .into_iter()
            .filter(|(material_id, _)| !out(material_id))
            .map(|(material_id, r)| SlotRefusal {
                material_id,
                code: r.code(),
            })
            .chain(blocked.iter().copied().map(|material_id| SlotRefusal {
                material_id,
                code: "source_material_restricted",
            }))
            .chain(elsewhere.iter().copied().map(|material_id| SlotRefusal {
                material_id,
                code: copies::KEPT_ELSEWHERE,
            }))
            .collect(),
    })
}
