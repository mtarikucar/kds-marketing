//! Revision-bound, atomic agent content submission.
use crate::usecases::social;
use crate::usecases::{
    materials::files::{self, decode, encode},
    studio::work::{SlotOut, gated, slot_in},
};
use crate::{
    ctx::Ctx,
    error::AppError,
    ports::TenantRepos,
    usecases::{Deps, ledger_entry},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use jt_studio::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use url::Url;

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MediaInput {
    HostedUrl {
        url: Url,
        mime: String,
        size_bytes: u64,
    },
    File {
        id: FileId,
    },
    Bytes {
        data: String,
        mime: String,
        filename: String,
    },
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChannelInput {
    pub text: String,
    pub media: Vec<MediaInput>,
    pub link: Option<Url>,
    /// Who may see the post on this account (`jt_studio::PRIVACY_LEVELS`; TikTok's names), else
    /// public. A TikTok post takes the privacy a human chose on its posting screen instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub privacy: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WirePieceInput {
    pub slot_id: SlotId,
    pub expected_revision: u64,
    pub request_key: String,
    pub text: String,
    pub media: Vec<MediaInput>,
    pub adaptations: BTreeMap<String, ChannelInput>,
    /// What the piece speaks about (spec 2026-11-03 D7): an olay, an earlier season's olay as
    /// last year's, or nothing specific. Required: every medium is a material checked against it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<Subject>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(try_from = "WirePieceInput", into = "WirePieceInput")]
pub struct PieceInput {
    pub slot_id: SlotId,
    pub expected_revision: u64,
    pub request_key: String,
    pub text: String,
    pub media: Vec<MediaAsset>,
    pub adaptations: BTreeMap<String, ChannelContent>,
    pub subject: Option<Subject>,
}
impl TryFrom<MediaInput> for MediaAsset {
    type Error = AppError;
    fn try_from(i: MediaInput) -> Result<Self, AppError> {
        Ok(match i {
            MediaInput::File { id } => Self::File { id },
            MediaInput::HostedUrl {
                url,
                mime,
                size_bytes,
            } => Self::HostedUrl {
                url,
                mime,
                size_bytes,
            },
            MediaInput::Bytes {
                data,
                mime,
                filename,
            } => {
                if data.len() as u64 > 4 * files::media_limit(&mime)?.div_ceil(3) {
                    return Err(files::invalid());
                }
                Self::Bytes {
                    upload: MediaUpload {
                        bytes: STANDARD.decode(data).map_err(|_| files::invalid())?,
                        mime,
                        filename,
                    },
                }
            }
        })
    }
}
impl From<MediaAsset> for MediaInput {
    fn from(m: MediaAsset) -> Self {
        match m {
            MediaAsset::File { id } => Self::File { id },
            MediaAsset::HostedUrl {
                url,
                mime,
                size_bytes,
            } => Self::HostedUrl {
                url,
                mime,
                size_bytes,
            },
            MediaAsset::Bytes { upload } => Self::Bytes {
                data: STANDARD.encode(upload.bytes),
                mime: upload.mime,
                filename: upload.filename,
            },
        }
    }
}
impl TryFrom<WirePieceInput> for PieceInput {
    type Error = AppError;
    fn try_from(i: WirePieceInput) -> Result<Self, AppError> {
        let mut adaptations = BTreeMap::new();
        for (k, v) in i.adaptations {
            adaptations.insert(
                k,
                ChannelContent {
                    text: v.text,
                    media: v
                        .media
                        .into_iter()
                        .map(TryInto::try_into)
                        .collect::<Result<_, _>>()?,
                    link: v.link,
                    privacy: v.privacy,
                },
            );
        }
        Ok(Self {
            slot_id: i.slot_id,
            expected_revision: i.expected_revision,
            request_key: i.request_key,
            text: i.text,
            media: i
                .media
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            adaptations,
            subject: i.subject,
        })
    }
}
impl From<PieceInput> for WirePieceInput {
    fn from(i: PieceInput) -> Self {
        Self {
            slot_id: i.slot_id,
            expected_revision: i.expected_revision,
            request_key: i.request_key,
            text: i.text,
            media: i.media.into_iter().map(Into::into).collect(),
            adaptations: i
                .adaptations
                .into_iter()
                .map(|(k, v)| {
                    (
                        k,
                        ChannelInput {
                            text: v.text,
                            media: v.media.into_iter().map(Into::into).collect(),
                            link: v.link,
                            privacy: v.privacy,
                        },
                    )
                })
                .collect(),
            subject: i.subject,
        }
    }
}
async fn normalize(
    d: &Deps,
    ctx: &Ctx,
    media: Vec<MediaAsset>,
    stored: &mut files::Staging,
) -> Result<Vec<MediaAsset>, AppError> {
    let mut out = vec![];
    for m in media {
        out.push(match m {
            MediaAsset::File { id } => MediaAsset::File { id },
            MediaAsset::HostedUrl {
                url,
                mime,
                size_bytes,
            } => {
                if size_bytes == 0 || size_bytes > files::media_limit(&mime)? {
                    return Err(files::invalid());
                }
                let u = d
                    .media_fetch
                    .fetch(ctx.workspace_id, &url, &mime, "asset")
                    .await?;
                files::validate_intake(&u.mime, &u.filename, u.bytes.len() as u64, &u.bytes)?;
                if u.bytes.len() as u64 != size_bytes {
                    return Err(files::invalid());
                }
                MediaAsset::HostedUrl {
                    url,
                    mime,
                    size_bytes,
                }
            }
            MediaAsset::Bytes { upload: u } => {
                let f = stored.put(d, ctx.workspace_id, u).await?;
                let id = f.id;
                MediaAsset::File { id }
            }
        })
    }
    Ok(out)
}
/// Checks a submission under the control fence: the slot's chain, every medium a material, the
/// subject named (a planned post's own by default, and no other: spec 2026-11-03 D28), the
/// adaptations naming the slot's account, and for a planned post the media its format takes on
/// the channel's kind (`media_count`, `media_type`). Answers the slot, the strategy in force, the
/// subject and, for a story, its one medium's material (its file is checked by the caller).
async fn validate(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    i: &PieceInput,
) -> Result<
    (
        Slot,
        jt_strategy::StrategyVersion,
        Subject,
        Option<jt_studio::Material>,
    ),
    AppError,
> {
    let frame = gated(
        r,
        ctx,
        crate::usecases::studio::permissions::for_use_case("studio.piece_submit"),
    )
    .await?;
    r.studio_control().lock_control().await?;
    let s = r
        .studio()
        .get_slot(i.slot_id)
        .await?
        .ok_or_else(|| AppError::not_found("slot"))?;
    if s.revision != i.expected_revision
        || !matches!(s.state, SlotState::Planned | SlotState::Ready)
    {
        return Err(AppError::conflict("slot revision changed"));
    }
    // A frozen attempt cannot be replaced while a provider may still accept it.
    if r.studio()
        .slot_evidence(s.id)
        .await?
        .0
        .iter()
        .any(|a| matches!(a.state(), PublishState::Sending | PublishState::Unknown))
    {
        return Err(AppError::conflict("publication in flight"));
    }
    let arm = r
        .studio()
        .get_arm(s.chain.arm_id)
        .await?
        .ok_or_else(|| AppError::not_found("arm"))?;
    let c = r
        .capabilities()
        .find(s.capability_id)
        .await?
        .ok_or_else(|| AppError::not_found("capability"))?;
    let birth = r
        .strategy()
        .find(s.chain.born_version_id)
        .await?
        .ok_or_else(|| AppError::not_found("birth strategy"))?;
    let bh = r.hypotheses().list(birth.id).await?;
    let hs = r.hypotheses().list(frame.id).await?;
    let groups: Vec<_> = r
        .capability_groups()
        .list()
        .await?
        .into_iter()
        .filter(|(_, ids)| ids.contains(&c.id))
        .map(|(g, _)| g.id.0)
        .collect();
    validate_chain(
        &s.chain,
        &ChainContext {
            workspace_id: ctx.workspace_id,
            birth_version: &birth,
            birth_hypotheses: &bh,
            current_version: &frame,
            hypotheses: &hs,
            arm: &arm,
            target: &c,
            target_group_ids: &groups,
            supported_kinds: crate::usecases::studio::chain::ORGANIC_KINDS,
            lane: jt_strategy::LaneKind::Organic,
        },
    )
    .map_err(|_| AppError::conflict("invalid content chain"))?;
    // Every medium is a material (spec 2026-11-03 D2), and the piece names its subject.
    crate::usecases::materials::gate::only_files(&crate::usecases::materials::gate::media(
        &i.media,
        i.adaptations.values().map(|a| a.media.as_slice()),
    ))?;
    let post = r.studio_posts().get_post(s.id).await?;
    let subject = match (&post, i.subject) {
        (Some(p), None) => p.subject,
        (Some(p), Some(subject)) if subject != p.subject => {
            return Err(AppError::validation(
                "the piece speaks about its planned post's subject",
                json!({"field":"subject","reason":"subject_mismatch"}),
            ));
        }
        (_, Some(subject)) => subject,
        (None, None) => {
            return Err(AppError::validation(
                "the piece must name its subject",
                json!({"field":"subject","reason":"subject_required"}),
            ));
        }
    };
    for account in i.adaptations.keys() {
        if c.external_id.as_deref() != Some(account.as_str()) {
            return Err(AppError::validation(
                "adaptation must name the slot account",
                json!({"field":"adaptations"}),
            ));
        }
    }
    if let Some(p) = &post {
        // What goes out on the channel: the account's adaptation's media, else the piece's.
        let shown = c
            .external_id
            .as_deref()
            .and_then(|a| i.adaptations.get(a))
            .map_or(i.media.as_slice(), |a| a.media.as_slice());
        let files =
            crate::usecases::materials::gate::only_files(&shown.iter().collect::<Vec<_>>())?;
        let materials = crate::usecases::materials::gate::materials_of(r, &files).await?;
        let refused = |reason: &str, message: &str| {
            AppError::validation(
                message.to_owned(),
                json!({"field":"media","reason":reason,"format":p.format}),
            )
        };
        if files.len() != shown.len() || !media_count_ok(p.format, files.len()) {
            return Err(refused(
                "media_count",
                "the post's format takes another number of media",
            ));
        }
        if let Some(index) = materials.iter().position(|m| files::source_only(&m.mime)) {
            return Err(not_postable(index, materials[index].file_id));
        }
        let mimes: Vec<&str> = materials.iter().map(|m| m.mime.as_str()).collect();
        if !media_types_ok(p.format, &c.kind_key, &mimes) {
            return Err(refused(
                "media_type",
                "the post's format takes other media on this channel",
            ));
        }
        if p.format == PostFormat::Story {
            return Ok((s, frame, subject, materials.into_iter().next()));
        }
    }
    Ok((s, frame, subject, None))
}
/// `VALIDATION` `media_not_postable` for the piece's medium `index` (its media, then its
/// adaptations' in account order), file `file_id`: a production's source only, a phone's QuickTime
/// video, which no post shows (design 2026-11-29 §5.6.6).
fn not_postable(index: usize, file_id: FileId) -> AppError {
    AppError::validation(
        "a QuickTime video is a production's source only, never a post's medium: render an MP4 \
         from it and show that",
        json!({"field":"media","reason":files::MEDIA_NOT_POSTABLE,"index":index,"file_id":file_id}),
    )
}
/// What `studio.piece_submit`'s request key keeps (spec 2026-11-03 D40): the answer without its
/// piece and its material check, which hold the caption and what it matched (a client's name, an
/// olay's place). The piece is stored on its own; a replay reads both as they are now.
fn submission_receipt(out: &SlotOut) -> SlotOut {
    SlotOut {
        piece: None,
        material_check: None,
        content: None,
        ..out.clone()
    }
}
/// The answer a replayed `studio.piece_submit` gives at `now`: the receipt's slot with its piece
/// read again (a receipt kept before D40 holds it) and the material check as it is now.
async fn replayed(
    r: &mut dyn TenantRepos,
    receipt: serde_json::Value,
    now: time::OffsetDateTime,
) -> Result<SlotOut, AppError> {
    let mut out: SlotOut = decode(receipt)?;
    if out.piece.is_none() {
        out.piece = r.studio().get_piece(out.slot.id, out.slot.revision).await?;
    }
    if out.material_check.is_none()
        && let Some(p) = &out.piece
    {
        out.material_check = crate::usecases::materials::gate::material_check(
            r,
            out.slot.id,
            p,
            now.max(out.slot.scheduled_at),
        )
        .await?;
    }
    Ok(out)
}
pub async fn piece_submit(d: &Deps, ctx: &Ctx, i: PieceInput) -> Result<SlotOut, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.piece_submit",
    ))?;
    let mut stage = files::Staging::new();
    let result = submit(d, ctx, i, &mut stage).await;
    stage.compensate(d, ctx.workspace_id).await;
    result
}
async fn submit(
    d: &Deps,
    ctx: &Ctx,
    i: PieceInput,
    stored: &mut files::Staging,
) -> Result<SlotOut, AppError> {
    files::key(&i.request_key)?;
    let payload = json!(crate::usecases::hash_token(&encode(&i)?.to_string()));
    {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        gated(
            r.as_mut(),
            ctx,
            crate::usecases::studio::permissions::for_use_case("studio.piece_submit"),
        )
        .await?;
        if let Some(v) = r
            .studio()
            .request_replay("studio.piece_submit", &i.request_key, &payload)
            .await?
        {
            return replayed(r.as_mut(), v, ctx.now).await;
        }
        let (s, frame, subject, _) = validate(r.as_mut(), ctx, &i).await?;
        // A source's preview proxy is never a post medium (design 2026-11-29 §5.5).
        let files_of = |media: &[MediaAsset]| -> Vec<FileId> {
            media
                .iter()
                .filter_map(|m| match m {
                    MediaAsset::File { id } => Some(*id),
                    _ => None,
                })
                .collect()
        };
        for (index, id) in files_of(&i.media)
            .into_iter()
            .chain(i.adaptations.values().flat_map(|a| files_of(&a.media)))
            .enumerate()
        {
            super::studio::renders::refuse_proxy_files(r.as_mut(), [id], index).await?;
        }
        // Decided before any medium is fetched or stored: the same piece again, or one a person
        // keeps. Checked again under the second fence below.
        if unchanged(
            r.as_mut(),
            ctx,
            &s,
            subject,
            &i.text,
            &i.media,
            &i.adaptations,
        )
        .await?
        {
            return slot_in(r.as_mut(), s.id, &frame, ctx.now).await;
        }
    }
    let media = normalize(d, ctx, i.media.clone(), stored).await?;
    let mut adaptations = BTreeMap::new();
    for (key, a) in &i.adaptations {
        adaptations.insert(
            key.clone(),
            ChannelContent {
                text: a.text.clone(),
                media: normalize(d, ctx, a.media.clone(), stored).await?,
                link: a.link.clone(),
                privacy: a.privacy.clone(),
            },
        );
    }
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    gated(
        r.as_mut(),
        ctx,
        crate::usecases::studio::permissions::for_use_case("studio.piece_submit"),
    )
    .await?;
    if let Some(v) = r
        .studio()
        .request_replay("studio.piece_submit", &i.request_key, &payload)
        .await?
    {
        return replayed(r.as_mut(), v, ctx.now).await;
    }
    let (s, frame, subject, story) = validate(r.as_mut(), ctx, &i).await?;
    // Nothing is written for the same piece again: the slot, its approval, its posting screen's
    // choice and its material releases stay as they are (the stored media are given back).
    if unchanged(r.as_mut(), ctx, &s, subject, &i.text, &media, &adaptations).await? {
        return slot_in(r.as_mut(), s.id, &frame, ctx.now).await;
    }
    // A story's one medium: what Instagram takes (a JPEG up to 8 MB, an MP4 of 3 to 60 s), the
    // refusal saying what to fix.
    if let Some(m) = &story
        && let Some(refusal) = social::posts::story_refusal(d, r.as_mut(), m).await?
    {
        return Err(AppError::validation(
            "the story's medium is not one Instagram takes",
            json!({"field":"media","reason":refusal.code(),"format":PostFormat::Story}),
        ));
    }
    for f in &stored.files {
        r.studio().save_file(f.clone()).await?;
    }
    store_piece(
        d,
        ctx,
        r.as_mut(),
        &frame,
        &s,
        i.expected_revision,
        subject,
        PieceContent {
            text: i.text,
            media,
            adaptations,
        },
        &i.request_key,
    )
    .await?;
    let out = slot_in(r.as_mut(), s.id, &frame, ctx.now).await?;
    r.studio()
        .request_receipt(
            "studio.piece_submit",
            &i.request_key,
            &payload,
            &encode(&submission_receipt(&out))?,
        )
        .await?;
    stored.commit_started = true;
    r.commit().await?;
    Ok(out)
}

/// Whether a submission of `text`, `media` and `adaptations` about `subject` leaves the current
/// piece of slot `s` as it is (hotfix 2026-11-20):
/// - `true` when it is the current piece again (the same text, the same media in the same order,
///   the same adaptations, the same subject): nothing is written, no revision, no ledger entry,
///   and the approval, the posting screen's choice and the material releases stand;
/// - `CONFLICT` `approved_piece` when an agent (anyone but a person in person) would replace a
///   current piece a person approved or passed on TikTok's posting screen, unless a person asked
///   for a change ([`person_keeps`]);
/// - `false` otherwise: the submission replaces the piece, voiding its approval as before.
async fn unchanged(
    r: &mut dyn TenantRepos,
    ctx: &Ctx,
    s: &Slot,
    subject: Subject,
    text: &str,
    media: &[MediaAsset],
    adaptations: &BTreeMap<String, ChannelContent>,
) -> Result<bool, AppError> {
    let Some(current) = r.studio().get_piece(s.id, s.revision).await? else {
        return Ok(false);
    };
    let recorded = r
        .studio_materials()
        .piece_materials(s.id, s.revision)
        .await?
        .map(|m| m.subject);
    if current.text == text
        && current.media == media
        && current.adaptations == *adaptations
        && recorded == Some(subject)
    {
        return Ok(true);
    }
    if crate::usecases::materials::library::person(ctx).is_none() && person_keeps(r, s).await? {
        return Err(AppError {
            code: crate::error::ErrorCode::Conflict,
            message: "a person approved this piece as it is: leave it. Only a person's request for a change (Ask for a change) lets an agent replace it"
                .into(),
            details: json!({"reason":"approved_piece","slot_id":s.id,"revision":s.revision}),
        });
    }
    Ok(false)
}

/// Whether a person keeps the current piece of slot `s`: they approved its revision (on TikTok,
/// on its posting screen) and asked for no change since (no redo standing on the content it was
/// made of). An agent does not replace such a piece, and is not asked for one.
pub(crate) async fn person_keeps(r: &mut dyn TenantRepos, s: &Slot) -> Result<bool, AppError> {
    Ok(r.studio()
        .get_approval(crate::ports::studio::ApprovalTarget::Slot(s.id), s.revision)
        .await?
        .is_some()
        && !redo_standing(r, s.id).await?)
}

/// Whether a person asked for the content slot `slot` was made of to change (`content.area_redo`)
/// and no delivery answered it yet.
pub(crate) async fn redo_standing(r: &mut dyn TenantRepos, slot: SlotId) -> Result<bool, AppError> {
    let Some(area) = crate::usecases::social::schedule::area_of(r, slot).await? else {
        return Ok(false);
    };
    Ok(r.studio_projects()
        .get_project(area)
        .await?
        .is_some_and(|p| p.redo.is_some()))
}

/// What a piece says and shows: its text, its media, and what replaces them on one account.
pub(crate) struct PieceContent {
    pub text: String,
    pub media: Vec<MediaAsset>,
    pub adaptations: BTreeMap<String, ChannelContent>,
}

/// Stores `content` as the piece of slot `s` after revision `expected_revision`, inside the
/// caller's gated, Studio-locked transaction: every file is there, the materials pass the gate
/// about `subject` at the slot's time (spec 2026-11-03 D1), their roles are recorded and the slot
/// is Ready. `studio.piece_submit` and the scheduling of a content package's version both end
/// here, so a piece is stored under one set of rules whoever brings it.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn store_piece(
    d: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    frame: &jt_strategy::StrategyVersion,
    s: &Slot,
    expected_revision: u64,
    subject: Subject,
    content: PieceContent,
    request_key: &str,
) -> Result<Piece, AppError> {
    // A post waiting at its platform's scheduler goes out as it was left there (design
    // 2026-11-10 §7.3): its content is not replaced under it. Cancelling it, or "Olmamış" on its
    // content, takes it back first.
    if r.studio()
        .slot_evidence(s.id)
        .await?
        .0
        .iter()
        .any(jt_studio::PublishAttempt::is_held)
    {
        return Err(AppError {
            code: crate::error::ErrorCode::Conflict,
            message: "the post waits at its platform's scheduler".into(),
            details: json!({"reason":"held_at_provider","slot_id":s.id}),
        });
    }
    let p = Piece {
        id: PieceId(d.ids.uuid()),
        chain: s.chain.clone(),
        revision: expected_revision
            .checked_add(1)
            .ok_or_else(|| AppError::conflict("revision overflow"))?,
        text: content.text,
        media: content.media,
        adaptations: content.adaptations,
    };
    p.validate_persisted().map_err(|_| files::invalid())?;
    // Recheck physical availability while holding the same control fence as cleanup.
    // Metadata alone can be stale after delete succeeds and its marker transaction fails.
    for (index, m) in p
        .media
        .iter()
        .chain(p.adaptations.values().flat_map(|a| a.media.iter()))
        .enumerate()
    {
        if let MediaAsset::File { id } = m {
            let f = r
                .studio()
                .get_file(*id)
                .await?
                .ok_or_else(|| AppError::not_found("file"))?;
            if f.deleted_at.is_some() {
                return Err(AppError::not_found("file"));
            }
            // Whoever brings the piece (an agent, a content version scheduled), a production's
            // source only is never what a post shows.
            if files::source_only(&f.mime) {
                return Err(not_postable(index, f.id));
            }
            files::available(d, ctx.workspace_id, &f).await?;
        }
    }
    // The material gate (spec 2026-11-03 D1), at the slot's time, under the same fence.
    let files =
        crate::usecases::materials::gate::only_files(&crate::usecases::materials::gate::media(
            &p.media,
            p.adaptations.values().map(|a| a.media.as_slice()),
        ))?;
    let materials = crate::usecases::materials::gate::materials_of(r, &files).await?;
    let roles =
        crate::usecases::materials::gate::check_piece(r, &materials, &subject, s.scheduled_at)
            .await?;
    let shown = materials.iter().map(|m| m.id);
    let keeping = crate::usecases::copies::Keeping::load(r).await?;
    if let Some(e) = keeping.elsewhere(shown, s.capability_id) {
        return Err(e.error());
    }
    r.studio()
        .save_piece(s.id, expected_revision, p.clone(), request_key)
        .await?;
    r.studio_materials()
        .record_piece_materials(
            subject,
            roles
                .iter()
                .map(|(material_id, role)| PieceMaterial {
                    piece_id: p.id,
                    slot_id: s.id,
                    revision: p.revision,
                    material_id: *material_id,
                    role: *role,
                })
                .collect(),
        )
        .await?;
    r.ledger().append(ledger_entry(ctx,"studio.piece_submit","studio_slot",s.id,json!({"piece_id":p.id,"revision":p.revision,"born_version_id":p.chain.born_version_id,"executed_version_id":frame.id,"materials":roles.iter().map(|(id,_)|id).collect::<Vec<_>>(),"subject":subject}))?).await?;
    Ok(p)
}
