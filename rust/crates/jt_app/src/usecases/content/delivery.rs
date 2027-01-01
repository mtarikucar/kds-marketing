//! Checked delivery of an area's content package (design 2026-11-10 §5.4, §6.5): every platform
//! version passes the material gate and the truth check, or nothing is stored. Nobody approves a
//! package; a refusal goes back to the agent with what to fix, and the third in a row holds the
//! area for a person.
use super::areas::{self, AreaOut};
use super::studio;
use crate::usecases::{content, social};
use crate::{
    ctx::Ctx,
    error::{AppError, ErrorCode},
    ports::{TenantRepos, production_projects::*},
    usecases::{
        Deps, board,
        content::projects,
        hash_token,
        knowledge::read::Live,
        materials::{files, gate, library},
        modules, releases,
        studio::work,
    },
};
use jt_capability::CapabilityId;
use jt_strategy::HypothesisId;
use jt_studio::{Binding, ClaimRefusal, MaterialId, PostFormat, Subject};
use jt_studio::{MAX_COLLABORATORS, MAX_FIRST_COMMENT_CHARS, MAX_TAGGED};
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use uuid::Uuid;

/// A tag this long is taken to be several words.
const LONG_TAG_CHARS: usize = 12;

/// One platform version as the agent delivers it; the server gives it its id.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionInput {
    pub format: PostFormat,
    /// The account it is made for, when the agent chose one.
    #[serde(default)]
    pub capability_id: Option<CapabilityId>,
    pub text: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub link: Option<String>,
    /// The area's materials it shows, in display order.
    pub material_ids: Vec<MaterialId>,
    /// The topic of the frame the version is about. Optional only for an area a person asked for
    /// (design 2026-11-19 §3.5, D11): left out, the post is the owner's request and is measured on
    /// its own.
    #[serde(default)]
    pub hypothesis_id: Option<HypothesisId>,
    #[serde(default)]
    pub content_type: Option<String>,
    /// The agent looked at every picture of the version as it goes out. Required (`true`) when the
    /// version shows a composed one: its text sits where nobody has seen it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub looked: Option<bool>,
    /// The account's own first comment under the post.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_comment: Option<String>,
    /// The usernames tagged on the post.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tagged: Vec<String>,
    /// The usernames invited to share the post as theirs too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collaborators: Vec<String>,
    /// An Instagram reel tried on people who do not follow the account first; Instagram shows it
    /// to the followers by itself when it does well.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub trial: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeliverInput {
    pub project_id: Uuid,
    pub claim_token: String,
    pub request_key: String,
    pub summary: String,
    pub versions: Vec<VersionInput>,
    /// Every check runs and all there is to put right is answered, but nothing is stored, counted
    /// or refused.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub check_only: bool,
}

fn invalid(field: &str, message: &str) -> AppError {
    AppError::validation(message, json!({"field":field}))
}

/// One version's shape, before anything is read. A malformed version is the caller's mistake
/// (`VALIDATION` naming `versions[n].field`) and does not count as a refused delivery.
pub(super) fn shaped(index: usize, v: VersionInput) -> Result<VersionInput, AppError> {
    let mut problems = Vec::new();
    let v = shape(index, v, &mut problems)?;
    AppError::all_of(problems)?;
    Ok(v)
}

/// [`shaped`] with what is malformed put aside in `problems`; such a field stays as it was sent, cut
/// to its limit, so the checks after this one still say what they find.
fn shape(
    index: usize,
    mut v: VersionInput,
    problems: &mut Vec<AppError>,
) -> Result<VersionInput, AppError> {
    let field = |name: &str| format!("versions[{index}].{name}");
    // Line ends as a platform shows them, whatever the agent's tools wrote.
    v.text = v.text.replace("\r\n", "\n");
    let text = projects::text(&v.text, &field("text"), MAX_VERSION_TEXT_CHARS, false);
    if let Some(text) = AppError::aside(problems, text)? {
        v.text = text;
    } else {
        v.text = cut(&v.text, MAX_VERSION_TEXT_CHARS);
    }
    for (name, value, most) in [
        ("title", &mut v.title, MAX_VERSION_TITLE_CHARS),
        (
            "first_comment",
            &mut v.first_comment,
            MAX_FIRST_COMMENT_CHARS,
        ),
        ("content_type", &mut v.content_type, MAX_CONTENT_TYPE_CHARS),
    ] {
        if let Some(sent) = value {
            let read = projects::text(sent, &field(name), most, true);
            *sent = AppError::aside(problems, read)?.unwrap_or_else(|| cut(sent, most));
        }
    }
    if v.tags.len() > MAX_TAGS {
        problems.push(invalid(&field("tags"), "a version takes at most 30 tags"));
        v.tags.truncate(MAX_TAGS);
    }
    for tag in &mut v.tags {
        let read = projects::text(tag, &field("tags"), MAX_TAG_CHARS, true);
        *tag = AppError::aside(problems, read)?.unwrap_or_else(|| cut(tag, MAX_TAG_CHARS));
        if run_together(tag) {
            problems.push(AppError::validation(
                "a screen reader reads a tag of several words only when each word has a capital: LocallyMade",
                json!({"field": field("tags"), "reason": "tag_not_readable", "tag": tag}),
            ));
        }
    }
    for (name, names, most) in [
        ("tagged", &mut v.tagged, MAX_TAGGED),
        ("collaborators", &mut v.collaborators, MAX_COLLABORATORS),
    ] {
        let read = usernames(names, most, &field(name));
        if let Some(read) = AppError::aside(problems, read)? {
            *names = read;
        }
    }
    if let Some(link) = &mut v.link {
        let read = public_link(link, &field("link"));
        if let Some(read) = AppError::aside(problems, read)? {
            *link = read;
        }
    }
    let distinct: BTreeSet<_> = v.material_ids.iter().collect();
    if v.material_ids.is_empty()
        || v.material_ids.len() > jt_studio::MAX_POST_MATERIALS
        || distinct.len() != v.material_ids.len()
    {
        problems.push(invalid(
            &field("material_ids"),
            "a version shows 1 to 10 distinct materials",
        ));
        v.material_ids.truncate(jt_studio::MAX_POST_MATERIALS);
    }
    Ok(v)
}

/// The first `most` characters of a text refused as malformed: enough for the checks after it.
fn cut(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

/// Whether tag `t` is long enough to be several words and has no capital that parts them.
fn run_together(t: &str) -> bool {
    t.chars().count() >= LONG_TAG_CHARS && t == t.to_lowercase() && t != t.to_uppercase()
}

/// `names` as usernames, each once, at most `most`.
fn usernames(names: &[String], most: usize, field: &str) -> Result<Vec<String>, AppError> {
    let mut out: Vec<String> = Vec::new();
    for name in names {
        let name = jt_studio::username(name)
            .ok_or_else(|| invalid(field, "name an account by its username, without spaces"))?;
        if !out.contains(&name) {
            out.push(name);
        }
    }
    if out.len() > most {
        return Err(invalid(field, "too many accounts"));
    }
    Ok(out)
}

/// A public web address: http or https, a host, no credentials.
fn public_link(link: &str, field: &str) -> Result<String, AppError> {
    let link = link.trim();
    let ok = link.chars().count() <= MAX_LINK_CHARS
        && url::Url::parse(link).is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.host_str().is_some()
                && u.username().is_empty()
                && u.password().is_none()
        });
    if ok {
        Ok(link.to_owned())
    } else {
        Err(invalid(field, "link must be a public http(s) address"))
    }
}

/// What a version speaks about. It names no subject of its own: it speaks about the one olay its
/// materials come from, and about nothing specific when they come from none or from several.
/// The same rule gives the subject of the planned post made of it.
pub(crate) fn subject_of(materials: &[jt_studio::Material]) -> Subject {
    let olays: BTreeSet<_> = materials
        .iter()
        .filter_map(|m| match m.binding {
            Binding::Olay { olay_id } => Some(olay_id),
            Binding::Genel | Binding::Unfiled => None,
        })
        .collect();
    match olays.first() {
        Some(olay_id) if olays.len() == 1 => Subject::Olay { olay_id: *olay_id },
        _ => Subject::Generic,
    }
}

/// What holds each of `versions` in area `p`, as `[{"index": n, "findings": [...]}]`; empty:
/// every version passes. A finding is `{"code", ...}`; one of the material gate carries
/// `"kind":"material"`, one of the truth check `"kind":"text"` (the only kind a person may
/// release, spec 2026-11-03 D19).
///
/// `assigned[n]` says the server gave version `n` the owner's request as its hypothesis (a
/// person's content delivered without a topic, §3.5): that is never refused as reserved.
pub(super) async fn held_versions(
    d: &Deps,
    r: &mut dyn crate::ports::TenantRepos,
    ctx: &Ctx,
    strategy: jt_strategy::StrategyVersionId,
    loaded: &studio::Loaded,
    versions: &[PackageVersion],
    assigned: &[bool],
) -> Result<Vec<Value>, AppError> {
    let available = &loaded.available;
    let hypotheses = r.hypotheses().list(strategy).await?;
    // The words a studio render carries go out inside it (design 2026-11-29 D38).
    let words = studio::deliver::texts(loaded);
    let mut held = Vec::new();
    for (index, v) in versions.iter().enumerate() {
        let mut findings: Vec<Value> = Vec::new();
        if assigned.get(index).copied().unwrap_or(false) {
            // The owner's request, settled when the version gets its time (`owner_request::ensure`).
        } else if content::owner_request::is(ctx.workspace_id, v.hypothesis_id) {
            // The owner's request is settled when the version gets its time, never named.
            findings.push(json!({"code":"hypothesis_reserved"}));
        } else if !hypotheses.iter().any(|h| h.id == v.hypothesis_id) {
            findings.push(json!({"code":"hypothesis_not_in_approved_strategy"}));
        }
        let mut channel = None;
        if let Some(id) = v.capability_id {
            match projects::validate_account(d, r, ctx, id, Some(v.format)).await {
                Ok(()) => channel = r.capabilities().find(id).await?.map(|c| c.kind_key),
                Err(e) if e.code == ErrorCode::Validation => {
                    findings.push(json!({"code":"account_refused","message":e.message}));
                }
                Err(e) => return Err(e),
            }
        }
        if v.trial && !trial_ok(r, v, channel.as_deref()).await? {
            findings.push(json!({"code":"trial_not_available",
                "min_followers":TRIAL_MIN_FOLLOWERS}));
        }
        if !jt_studio::media_count_ok(v.format, v.material_ids.len()) {
            findings.push(json!({"code":"media_count"}));
        }
        let mut shown = Vec::new();
        for id in &v.material_ids {
            if !available.contains(id) {
                let mut finding = json!({"code":"material_not_in_area","material_id":id});
                if let Some(c) = r
                    .studio_materials()
                    .get_material(*id)
                    .await?
                    .and_then(|m| m.composition)
                {
                    // A rendered slide is the area's when every photo it was drawn from is (the
                    // brand logo aside, which is never the area's).
                    let logo = projects::brand_logo(r).await?;
                    finding["composed"] = json!(true);
                    finding["missing_sources"] = json!(projects::missing_from_area(
                        &c.content_sources(logo),
                        available
                    ));
                    finding["hint"] = json!(concat!(
                        "render it from the area's own materials (jeeta_studio_post_render with ",
                        "project_id), or add the missing sources to the area first ",
                        "(jeeta_studio_project_materials {project_id, expected_revision, add: [ids]})"
                    ));
                }
                findings.push(finding);
                continue;
            }
            match r.studio_materials().get_material(*id).await? {
                None => findings.push(json!({"code":"material_not_found","material_id":id})),
                Some(m) => shown.push(m),
            }
        }
        // A production's source only (a phone's QuickTime video) is never what a post shows,
        // whatever the account: the agent renders an MP4 from it (design 2026-11-29 §5.6.6).
        let unpostable: Vec<MaterialId> = shown
            .iter()
            .filter(|m| files::source_only(&m.mime))
            .map(|m| m.id)
            .collect();
        for id in &unpostable {
            findings.push(json!({"code":files::MEDIA_NOT_POSTABLE,"material_id":id}));
        }
        // The media type is judged on what is shown; a missing material is its own finding, and
        // so is one no post shows.
        if let Some(kind) = channel
            .clone()
            .filter(|_| shown.len() == v.material_ids.len() && unpostable.is_empty())
        {
            let mimes: Vec<_> = shown.iter().map(|m| m.mime.as_str()).collect();
            if !jt_studio::media_types_ok(v.format, &kind, &mimes) {
                findings.push(json!({"code":"media_type"}));
            }
        }
        // A platform's hashtag cap, on the account the version is made for (a story's text never
        // goes out).
        if let Some(kind) = channel.as_deref()
            && v.format != PostFormat::Story
            && !jt_studio::hashtags_ok(kind, &v.text, &v.tags)
        {
            findings.push(json!({"code":"too_many_hashtags",
                "max":jt_studio::max_hashtags(kind),
                "count":jt_studio::hashtag_count(&v.text, &v.tags)}));
        }
        let subject = subject_of(&shown);
        // What is checked is what goes out. A story's text never does (Instagram takes no
        // caption for one), as the publisher's own check has it.
        let mut texts = Vec::new();
        if v.format != PostFormat::Story {
            texts.push(v.text.as_str());
            texts.extend(v.title.as_deref());
            texts.extend(v.tags.iter().map(String::as_str));
        }
        if let Some((edit_id, words)) = &words
            && shown
                .iter()
                .any(|m| studio::renders::render_of(m).is_some_and(|s| s.edit_id == *edit_id))
        {
            texts.extend(words.iter().map(String::as_str));
        }
        let (hard, truth) = gate::check_content(r, &shown, &subject, &texts, ctx.now).await?;
        findings.extend(
            hard.into_iter()
                .map(|f| json!({"kind":"material","code":f.code,"material_id":f.material_id})),
        );
        findings.extend(truth.into_iter().map(|f| {
            json!({"kind":"text","code":f.code.code(),"material_id":f.material_id,
                   "olay_id":f.olay_id,"matched":f.matched})
        }));
        if !findings.is_empty() {
            held.push(json!({"index":index,"findings":findings}));
        }
    }
    Ok(held)
}

/// The followers a professional Instagram account needs for a trial reel
/// (help.instagram.com/1013292530224018, read 26 Dec 2026).
const TRIAL_MIN_FOLLOWERS: i64 = 200;

/// Whether `v` may go out as a trial reel: a reel for a named Instagram account whose last known
/// follower count reaches [`TRIAL_MIN_FOLLOWERS`].
async fn trial_ok(
    r: &mut dyn crate::ports::TenantRepos,
    v: &PackageVersion,
    channel: Option<&str>,
) -> Result<bool, AppError> {
    if v.format != PostFormat::Reel || channel != Some("instagram") {
        return Ok(false);
    }
    Ok(r.studio_posts()
        .latest_account_days()
        .await?
        .iter()
        .find(|day| Some(day.capability_id) == v.capability_id)
        .and_then(|day| day.numbers.followers)
        .is_some_and(|n| n >= TRIAL_MIN_FOLLOWERS))
}

/// A version that shows a picture `studio.post_render` drew is delivered only by an agent that says
/// it looked at it: what the server drew over a photo (a text card on a face, a crop through the subject) is
/// seen by nobody else before it goes out. `VALIDATION` `look_required`, naming the pictures;
/// not a refused delivery.
async fn unseen(
    r: &mut dyn crate::ports::TenantRepos,
    versions: &[(Vec<MaterialId>, bool)],
) -> Result<Vec<AppError>, AppError> {
    let mut problems = Vec::new();
    for (index, (material_ids, looked)) in versions.iter().enumerate() {
        if *looked {
            continue;
        }
        let mut composed = Vec::new();
        for id in material_ids {
            if r.studio_materials()
                .get_material(*id)
                .await?
                .and_then(|m| m.composition)
                .is_some_and(|c| c.studio.is_none())
            {
                composed.push(*id);
            }
        }
        if !composed.is_empty() {
            problems.push(AppError::validation(
                LOOK_FIRST,
                json!({"field": format!("versions[{index}].looked"),
                       "reason": "look_required", "material_ids": composed}),
            ));
        }
    }
    Ok(problems)
}

/// A post that shows a picture AI made says so in its text: a reader must not take it for a
/// photo of the business's work. A story has no text; Instagram's own label marks it.
async fn ai_unsaid(
    r: &mut dyn crate::ports::TenantRepos,
    versions: &[PackageVersion],
) -> Result<Vec<AppError>, AppError> {
    let mut problems = Vec::new();
    for (index, v) in versions.iter().enumerate() {
        if v.format == PostFormat::Story || jt_studio::says_ai_made(&v.text, &v.tags) {
            continue;
        }
        for id in &v.material_ids {
            if r.studio_materials()
                .get_material(*id)
                .await?
                .is_some_and(|m| m.is_ai())
            {
                problems.push(AppError::validation(
                    "AI made a picture of this version: say so in the text (\"Image made with AI\"), or show a real photo",
                    json!({"field": format!("versions[{index}].text"), "reason": "ai_not_said",
                           "material_id": id}),
                ));
                break;
            }
        }
    }
    Ok(problems)
}

/// What an agent is told when it has not looked at what it delivers.
const LOOK_FIRST: &str = concat!(
    "look at every picture of this version first (jeeta_studio_material_preview shows it): no ",
    "face or product covered by the text or cut at an edge, the text readable, the pictures one ",
    "series; render again what is not right, then deliver with looked true"
);

/// What an agent writes for the public claims no discount and no environmental benefit the business
/// did not write itself, and carries an advertisement mark on its first line
/// ([`jt_studio::check_claims`]). What the business wrote is its live knowledge cards and `asked`.
/// `VALIDATION` with the reason and the words; not a refused delivery: the writer rewrites.
pub async fn claims_backed(
    r: &mut dyn crate::ports::TenantRepos,
    now: time::OffsetDateTime,
    asked: &str,
    posts: &[(&str, &[String])],
) -> Result<(), AppError> {
    AppError::all_of(claim_problems(r, now, asked, "text", posts).await?)
}

/// Everything [`claims_backed`] refuses in `posts`, each the version's `field`.
async fn claim_problems(
    r: &mut dyn crate::ports::TenantRepos,
    now: time::OffsetDateTime,
    asked: &str,
    field: &str,
    posts: &[(&str, &[String])],
) -> Result<Vec<AppError>, AppError> {
    let mut problems = Vec::new();
    let live = Live::read(r).await?;
    let cards = live.as_ref().map(Live::card_texts).unwrap_or_default();
    let mut avoided = live.as_ref().map(Live::ruled_out).unwrap_or_default();
    avoided.extend(board::avoided(r).await?);
    let offers = board::offers_in_force(r, now).await?;
    let backing = format!("{cards}\n{offers}\n{asked}");
    for (index, (text, tags)) in posts.iter().enumerate() {
        let mut found = jt_studio::check_claims(text, tags, &backing);
        found.extend(jt_studio::check_words(text, tags, &avoided));
        for claim in found {
            let message = match claim {
                ClaimRefusal::Discount(_) => {
                    "the text promises a discount the business did not write in its knowledge cards: write it without the discount, or as the card states it"
                }
                ClaimRefusal::Green(_) => {
                    "the text claims an environmental benefit the business did not write in its knowledge cards: it has to be provable, so leave it out"
                }
                ClaimRefusal::Price(_) => {
                    "the text states a price the business did not write in its knowledge cards: write it without the price, or as the card states it"
                }
                ClaimRefusal::Stock(_) => {
                    "the text says the stock runs out and the business did not write so: leave it out"
                }
                ClaimRefusal::Contest(_) => {
                    "the text announces a prize draw the business did not write in its knowledge cards: a draw needs a permit, so leave it out"
                }
                ClaimRefusal::Review(_) => {
                    "the text says what customers think and no knowledge card holds such a review: leave it out"
                }
                ClaimRefusal::Avoided(_) => {
                    "the business rules this word out in its knowledge base: say it another way"
                }
                ClaimRefusal::AdMarkLate(_) => {
                    "an advertisement or a paid collaboration is marked on the first line of the text, before anything else, not among the hashtags"
                }
            };
            problems.push(AppError::validation(
                message,
                json!({"field": format!("versions[{index}].{field}"), "reason": claim.code(),
                       "matched": claim.matched()}),
            ));
        }
    }
    Ok(problems)
}

/// The words of `versions` as they would go out: no claim the business did not write (`asked`
/// is what a person asked for or wrote themselves), and, unless a person wrote the caption, the
/// writing rules.
async fn word_problems(
    r: &mut dyn crate::ports::TenantRepos,
    ctx: &Ctx,
    asked: &str,
    versions: &[PackageVersion],
    by_person: bool,
) -> Result<Vec<AppError>, AppError> {
    let posts: Vec<_> = versions
        .iter()
        // A story's text never goes out.
        .map(|v| match v.format {
            PostFormat::Story => ("", &[][..]),
            _ => (v.text.as_str(), v.tags.as_slice()),
        })
        .collect();
    let mut problems = claim_problems(r, ctx.now, asked, "text", &posts).await?;
    let comments: Vec<_> = versions
        .iter()
        .map(|v| {
            (
                v.extras.first_comment.as_deref().unwrap_or_default(),
                &[][..],
            )
        })
        .collect();
    problems.extend(claim_problems(r, ctx.now, asked, "first_comment", &comments).await?);
    // A caption a person wrote or edited goes out as they left it.
    if !by_person {
        let mut kinds = Vec::with_capacity(versions.len());
        for v in versions {
            kinds.push(match v.capability_id {
                Some(id) => r.capabilities().find(id).await?.map(|c| c.kind_key),
                None => None,
            });
        }
        let copy: Vec<_> = versions
            .iter()
            .zip(&kinds)
            .map(|(v, kind)| board::Copy {
                format: v.format,
                channel: kind.as_deref(),
                text: &v.text,
            })
            .collect();
        problems.extend(board::copy_problems(r, &copy).await?);
    }
    Ok(problems)
}

/// The key of the area opened for a draft that came to the calendar on a topic.
fn draft_key(record: Uuid) -> String {
    format!("{DRAFT}{record}")
}
pub(crate) const DRAFT: &str = "draft:";

/// The id of the area [`take_draft`] opens for `record`.
pub(crate) fn draft_id(ctx: &Ctx, record: Uuid) -> Uuid {
    social::planner::stable_id(ctx.workspace_id, &draft_key(record))
}

/// Whether `p` holds a draft that came to the calendar on a topic, not the studio's own work.
pub(crate) fn is_draft(p: &ProductionProject) -> bool {
    matches!(&p.opened_by, OpenedBy::System { key, .. } if key.starts_with(DRAFT))
}

/// A finished post that came to the calendar on a topic (`usecases::intake`), whoever made it:
/// kept as a package of one version that waits for its time, once per `record`. It passes what
/// every delivery passes: the claims and writing rules, the material gate and the truth check;
/// refused, nothing is kept and the first finding is the reason. `idea` is Jeeta's own idea it is
/// made from: it is in production from now on. Nothing goes out here.
pub(crate) async fn take_draft(
    d: &Deps,
    ctx: &Ctx,
    record: Uuid,
    goal: &str,
    idea: Option<jt_studio::IdeaId>,
    version: VersionInput,
) -> Result<Uuid, AppError> {
    let looked = version.looked.unwrap_or(false);
    let v = shaped(0, version)?;
    let mut r = library::open(d, ctx, Permission::ContentWork).await?;
    let frame = work::gated(r.as_mut(), ctx, &[Permission::ContentWork]).await?;
    let (mut p, created) = areas::open_by_system(
        r.as_mut(),
        ctx,
        AreaTrigger::Plan,
        &draft_key(record),
        goal,
        &v.material_ids,
        ctx.now,
        AreaHints {
            formats: vec![v.format],
            capability_ids: v.capability_id.into_iter().collect(),
            ..AreaHints::default()
        },
        None,
        idea,
    )
    .await?;
    if !created {
        return Ok(p.id);
    }
    AppError::all_of(unseen(r.as_mut(), &[(v.material_ids.clone(), looked)]).await?)?;
    // Left out, the topic is the strategy's first live one; the time's own rule settles the
    // account's (`social::schedule`).
    let hypothesis_id = match v.hypothesis_id {
        Some(h) => h,
        None => r
            .hypotheses()
            .list(frame.id)
            .await?
            .into_iter()
            .find(|h| h.state.is_live() && !content::owner_request::is(ctx.workspace_id, h.id))
            .map(|h| h.id)
            .ok_or_else(|| {
                AppError::conflict_with(
                    "the strategy has no topic in force",
                    json!({"reason": "no_topic"}),
                )
            })?,
    };
    let versions = vec![PackageVersion {
        id: d.ids.uuid(),
        format: v.format,
        capability_id: v.capability_id,
        text: v.text,
        title: v.title,
        tags: v.tags,
        link: v.link,
        material_ids: v.material_ids,
        hypothesis_id,
        content_type: v.content_type,
        trial: v.trial,
        slot_id: None,
        cancelled: None,
        unknown: Default::default(),
        extras: Default::default(),
    }];
    let loaded = studio::load(r.as_mut(), &p).await?;
    let mut problems = word_problems(r.as_mut(), ctx, "", &versions, false).await?;
    problems.extend(ai_unsaid(r.as_mut(), &versions).await?);
    AppError::all_of(problems)?;
    let held = held_versions(d, r.as_mut(), ctx, frame.id, &loaded, &versions, &[false]).await?;
    if let Some(code) = held.first().map(|h| h["findings"][0]["code"].clone()) {
        return Err(AppError::conflict_with(
            "the draft does not pass what every delivery passes",
            json!({"reason": code, "versions": held}),
        ));
    }
    let package = ContentPackage {
        revision: next_revision(&p)?,
        delivered_at: projects::whole_micros(ctx.now),
        by: None,
        summary: p.title.clone(),
        versions,
        released: None,
        steps: vec![],
    };
    accept(&mut p, package);
    let project = projects::save(r.as_mut(), ctx, p, "content.package.delivered").await?;
    r.commit().await?;
    Ok(project.id)
}

/// The next package of `p`, appended; the document keeps the newest [`MAX_PACKAGES`] (the ledger
/// keeps every delivery). The area is finished with it: no claim, no refusal, nothing counted.
pub(super) fn accept(p: &mut ProductionProject, mut package: ContentPackage) {
    // The package keeps the steps of the attempt that made it (design 2026-11-18 §4).
    package.steps = p.steps.clone();
    p.packages.push(package);
    if p.packages.len() > MAX_PACKAGES {
        let extra = p.packages.len() - MAX_PACKAGES;
        p.packages.drain(..extra);
    }
    p.claim = None;
    p.refused = 0;
    p.refusal = None;
    p.given_back = None;
}

fn next_revision(p: &ProductionProject) -> Result<u32, AppError> {
    p.packages
        .last()
        .map_or(Some(1), |last| last.revision.checked_add(1))
        .ok_or_else(|| AppError::conflict("package revision overflow"))
}

/// `content.area_deliver`: the claim's agent delivers the area's platform versions.
///
/// Every version's materials are the area's (a source, or something produced in it), live and
/// eligible to be shared; its texts pass the truth check against them; its hypothesis is one of
/// the strategy in force; a named account is a live social account that takes the format. All
/// versions pass or none becomes a package: a refusal answers `CONFLICT` with
/// `details: {"reason":"package_refused","versions":[{"index","findings"}]}`, counts in
/// `refused`, and is kept as the area's `refusal` for the person who may have to look. An
/// accepted package ends the claim; it also answers a redo the agent saw when it took the area,
/// and leaves a later one standing. Replayed by `request_key`, refusals included, as they were said
/// then. With `check_only` the same checks answer what they found and nothing else happens.
/// Everything to put right is in one answer since the module's version 2 (`releases`).
pub async fn area_deliver(d: &Deps, ctx: &Ctx, i: DeliverInput) -> Result<AreaOut, AppError> {
    ctx.require(Permission::ContentWork)?;
    let by = areas::agent(ctx)?;
    files::key(&i.request_key)?;
    if i.versions.is_empty() || i.versions.len() > MAX_VERSIONS {
        return Err(invalid("versions", "a package takes 1 to 12 versions"));
    }
    let payload = json!(hash_token(&files::encode(&i)?.to_string()));
    // Everything the agent has to put right is said in one answer, whichever check finds it.
    let mut problems = Vec::new();
    let summary = projects::text(&i.summary, "summary", MAX_GOAL_CHARS, true);
    let summary = AppError::aside(&mut problems, summary)?.unwrap_or_default();
    let versions = i
        .versions
        .into_iter()
        .enumerate()
        .map(|(index, v)| shape(index, v, &mut problems))
        .collect::<Result<Vec<_>, _>>()?;
    let mut r = library::open(d, ctx, Permission::ContentWork).await?;
    let frame = work::gated(r.as_mut(), ctx, &[Permission::ContentWork]).await?;
    r.studio_control().lock_control().await?;
    // The agent is part of the replay identity: another agent cannot replay this one's request.
    let action = format!("content.area_deliver:{by}");
    let receipt = if i.check_only {
        None
    } else {
        r.studio()
            .request_replay(&action, &i.request_key, &payload)
            .await?
    };
    if let Some(receipt) = receipt {
        if let Some(details) = receipt.get("refusal") {
            return Err(refusal(details.clone()));
        }
        let id: Uuid = files::decode(receipt)?;
        let p = projects::load(r.as_mut(), id, None, false).await?;
        return Ok(AreaOut {
            project: p.present(ctx.now),
            check: None,
        });
    }
    let mut p = projects::load(r.as_mut(), i.project_id, None, true).await?;
    let seen = areas::claim(&p, ctx, &i.claim_token)?.redo_seen.clone();
    // A topic is required on an area an agent or the system opened; on a person's area, left out,
    // the version is the owner's request (design 2026-11-19 §3.5, D11).
    let owner = content::owner_request::id(ctx.workspace_id);
    let mut assigned = Vec::with_capacity(versions.len());
    for (index, v) in versions.iter().enumerate() {
        if v.hypothesis_id.is_none() && p.requested_by.is_none() {
            problems.push(invalid(
                &format!("versions[{index}].hypothesis_id"),
                "hypothesis_id is required: name a topic of the frame (jeeta_strategy_knowledge_get frame.topics)",
            ));
        }
        assigned.push(v.hypothesis_id.is_none());
    }
    let seen_pictures: Vec<(Vec<MaterialId>, bool)> = versions
        .iter()
        .map(|v| (v.material_ids.clone(), v.looked == Some(true)))
        .collect();
    let versions: Vec<PackageVersion> = versions
        .into_iter()
        .map(|v| PackageVersion {
            id: d.ids.uuid(),
            format: v.format,
            capability_id: v.capability_id,
            text: v.text,
            title: v.title,
            tags: v.tags,
            link: v.link,
            material_ids: v.material_ids,
            hypothesis_id: v.hypothesis_id.unwrap_or(owner),
            content_type: v.content_type,
            trial: v.trial,
            slot_id: None,
            cancelled: None,
            unknown: Default::default(),
            extras: jt_studio::PostExtras {
                first_comment: v.first_comment,
                tagged: v.tagged,
                collaborators: v.collaborators,
            },
        })
        .collect();
    // The studio's refusals (design 2026-11-29 §10.3): each names what to fix, and none counts
    // as a refused delivery.
    let loaded = studio::load(r.as_mut(), &p).await?;
    problems.extend(studio::deliver::check(r.as_mut(), &p, &loaded, &versions, ctx.now).await?);
    problems.extend(unseen(r.as_mut(), &seen_pictures).await?);
    // What a person asked for or wrote themselves is the business's own word.
    let mut asked = String::new();
    if p.requested_by.is_some() {
        asked.push_str(&p.brief);
    }
    let edited = p.steps.iter().find(|s| s.step == 12 && s.edited.is_some());
    let by_person = edited.is_some();
    if let Some(caption) = edited {
        asked.push('\n');
        asked.push_str(caption.text.as_deref().unwrap_or_default());
    }
    problems.extend(word_problems(r.as_mut(), ctx, &asked, &versions, by_person).await?);
    let held = held_versions(d, r.as_mut(), ctx, frame.id, &loaded, &versions, &assigned).await?;
    let unsaid = ai_unsaid(r.as_mut(), &versions).await?;
    if i.check_only {
        problems.extend(unsaid);
        if !held.is_empty() {
            problems.push(refusal(json!({"reason":"package_refused","versions":held})));
        }
        return Ok(AreaOut {
            project: p.present(ctx.now),
            check: Some(areas::DeliveryCheck {
                ready: problems.is_empty(),
                problems,
            }),
        });
    }
    let passes = problems.is_empty() && held.is_empty() && unsaid.is_empty();
    let all_at_once = passes || releases::on(r.as_mut(), modules::CONTENT, 2).await?;
    let say = |e: AppError| if all_at_once { e } else { e.first_alone() };
    if !problems.is_empty() {
        problems.extend(unsaid.iter().cloned());
        // Not counted as a refused delivery: what the package itself is held for is told with the
        // rest.
        if !held.is_empty() {
            problems.push(refusal(json!({"reason":"package_refused","versions":held})));
        }
        AppError::all_of(problems).map_err(say)?;
    } else if !held.is_empty() {
        p.refused = p.refused.saturating_add(1);
        p.refusal = Some(RefusedDelivery {
            at: ctx.now,
            by,
            summary,
            versions,
            findings: json!(held),
            assigned,
        });
        projects::save(r.as_mut(), ctx, p, "content.package.refused").await?;
        let mut details = json!({"reason":"package_refused","versions":held});
        if all_at_once && !unsaid.is_empty() {
            let mut all = vec![refusal(details.clone())];
            all.extend(unsaid);
            details["problems"] = json!(all);
        }
        r.studio()
            .request_receipt(
                &action,
                &i.request_key,
                &payload,
                &json!({"refusal":details}),
            )
            .await?;
        r.commit().await?;
        return Err(refusal(details));
    }
    AppError::all_of(unsaid).map_err(say)?;
    let package = ContentPackage {
        revision: next_revision(&p)?,
        delivered_at: projects::whole_micros(ctx.now),
        by: Some(by),
        summary,
        versions,
        released: None,
        steps: vec![],
    };
    accept(&mut p, package);
    // The redo it answers is the one its agent saw, whatever requests it answered on the way.
    if studio::gates::same_redo(&p.redo, &seen) {
        p.redo = None;
    }
    let requested_by = p.requested_by;
    let project = projects::save(r.as_mut(), ctx, p, "content.package.delivered").await?;
    r.studio()
        .request_receipt(&action, &i.request_key, &payload, &json!(project.id))
        .await?;
    // The package flows on to the workspace's own modules that consume packages
    // (`usecases::flow`); posting takes it by its own path.
    if let Some(pkg) = project.packages.last() {
        let made_from = origins(r.as_mut(), &project).await?;
        crate::usecases::flow::put_builtin(
            r.as_mut(),
            ctx,
            crate::usecases::modules::CONTENT,
            crate::usecases::flow::kind::CONTENT_PACKAGE,
            &format!("project:{}:package:{}", project.id, pkg.revision),
            &project.title,
            &pkg.summary,
            Some("/content".into()),
            json!({
                "project_id": project.id,
                "revision": pkg.revision,
                "olay_id": project.olay_id,
                "versions": pkg.versions.len(),
            }),
            &made_from,
        )
        .await?;
    }
    // A content a person asked for is ready for its time: the social agent is woken on their
    // behalf (design 2026-11-19 §3.6, P3). Agent-made and system-made contents wake nobody.
    if let Some(person) = requested_by {
        crate::usecases::wake::request_for(
            r.as_mut(),
            ctx,
            &[crate::usecases::wake::SOCIAL],
            crate::usecases::wake::WakeReason::ContentDelivered,
            person,
        )
        .await?;
    }
    r.commit().await?;
    Ok(AreaOut {
        project,
        check: None,
    })
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseInput {
    pub project_id: Uuid,
    pub expected_revision: u64,
}

/// `content.delivery_accept`: a person accepts the delivery that holds an area (design B9).
/// Panel-only and a person's in person, for an area held after three refusals. The checks run
/// again on the kept delivery: what the truth check alone holds is released and becomes the
/// area's package, recorded with who released it; anything else (a material that may not be
/// shared, an account that does not take the format, a hypothesis no longer in the strategy) is
/// never released and answers `CONFLICT` `not_releasable` with what holds it.
pub async fn delivery_accept(
    d: &Deps,
    ctx: &Ctx,
    i: ReleaseInput,
) -> Result<projects::ProjectDetail, AppError> {
    ctx.require(Permission::ContentManage)?;
    let by =
        library::person(ctx).ok_or_else(|| AppError::forbidden("a release requires a human"))?;
    let mut r = library::open(d, ctx, Permission::ContentManage).await?;
    let frame = work::gated(r.as_mut(), ctx, &[Permission::ContentManage]).await?;
    r.studio_control().lock_control().await?;
    let mut p = projects::load(r.as_mut(), i.project_id, Some(i.expected_revision), true).await?;
    let Some(kept) = p
        .refusal
        .clone()
        .filter(|_| p.state(ctx.now) == AreaState::Held)
    else {
        return Err(AppError::conflict("the area holds no delivery to release"));
    };
    // The owner's request is the hypothesis only of the versions the server gave it, as the
    // delivery recorded them (§3.5): one whose agent named it stays refused `hypothesis_reserved`.
    let loaded = studio::load(r.as_mut(), &p).await?;
    let held = held_versions(
        d,
        r.as_mut(),
        ctx,
        frame.id,
        &loaded,
        &kept.versions,
        &kept.assigned,
    )
    .await?;
    let blocking = blocking(&held);
    if !blocking.is_empty() {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "the delivery is held by more than its text".into(),
            details: json!({"reason":"not_releasable","versions":blocking}),
        });
    }
    let package = ContentPackage {
        revision: next_revision(&p)?,
        delivered_at: projects::whole_micros(ctx.now),
        by: Some(kept.by),
        summary: kept.summary,
        versions: kept.versions,
        released: Some(PackageRelease {
            by,
            at: ctx.now,
            findings: json!(held),
        }),
        steps: vec![],
    };
    accept(&mut p, package);
    // The person decided the content stands as it is: a note asking for a change is answered.
    p.redo = None;
    let p = projects::save(r.as_mut(), ctx, p, "content.package.released").await?;
    // Its versions now wait for a time: the agent that plans posts is woken for them.
    crate::usecases::wake::request(
        r.as_mut(),
        ctx,
        &[crate::usecases::wake::SOCIAL],
        crate::usecases::wake::WakeReason::DeliveryAccepted,
    )
    .await?;
    let out = projects::detail(r.as_mut(), p).await?;
    r.commit().await?;
    Ok(out)
}

/// What in `held` (`[{"index", "findings"}]`, as [`held_versions`] gives it) a person may not
/// release: each version's findings other than the truth check's (`"kind":"text"`).
pub(super) fn blocking(held: &[Value]) -> Vec<Value> {
    held.iter()
        .filter_map(|v| {
            let rest: Vec<&Value> = v["findings"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|f| f["kind"] != "text")
                .collect();
            (!rest.is_empty()).then(|| json!({"index":v["index"],"findings":rest}))
        })
        .collect()
}

/// Whether a kept delivery refused with `findings` is one a person may release
/// (`content.delivery_accept`'s check, made pure for the read): something holds it, and only the
/// truth check does.
pub(crate) fn releasable(findings: &Value) -> bool {
    findings
        .as_array()
        .is_some_and(|held| !held.is_empty() && blocking(held).is_empty())
}

pub(super) fn refusal(details: Value) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: "content package refused".into(),
        details,
    }
}

/// What the current package of `p` was made from: the record that opened the area, its idea, its
/// olay, the files it shows and the package before it.
pub(super) async fn origins(
    r: &mut dyn TenantRepos,
    p: &ProductionProject,
) -> Result<Vec<crate::usecases::flow::Origin>, AppError> {
    use crate::usecases::flow::{Origin, kind};
    let mut from = vec![
        Origin::about(kind::CONTENT_PACKAGE, "project_id", p.id),
        Origin::about(kind::IDEA, "area_id", p.id),
        Origin::about(kind::OLAY, "olay_id", p.olay_id.map(|o| o.0)),
    ];
    from.extend(crate::usecases::intake::opened_by(p).map(Origin::Record));
    let mut files: BTreeSet<MaterialId> = p
        .packages
        .last()
        .into_iter()
        .flat_map(|k| &k.versions)
        .flat_map(|v| v.material_ids.iter().copied())
        .collect();
    // A picture drawn here has no record of its own: what it was drawn from has.
    for id in files.clone() {
        if let Some(c) = r
            .studio_materials()
            .get_material(id)
            .await?
            .and_then(|m| m.composition)
        {
            files.extend(c.content_sources(None));
        }
    }
    from.extend(
        files
            .into_iter()
            .map(|m| Origin::about(kind::MATERIAL, "material_id", m.0)),
    );
    Ok(from)
}
