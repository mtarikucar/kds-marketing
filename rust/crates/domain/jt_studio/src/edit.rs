//! The edit document ("kurgu belgesi") of a production (design 2026-11-29 "İçerik üretim
//! stüdyosu" §4): Jeeta's own record of how a production's clips, or a photo production's images,
//! are ordered, cut, framed and captioned. Pure: no I/O, no clock, no randomness; every time and
//! every fact about a material is passed in, so the same writes give the same document.
//!
//! - Two layers (§4.3, D6): the agent's **base** ([`EditBase`]), replaced whole by a plan
//!   ([`EditDocument::plan`]) or changed in place by the agent's commands, and the person's
//!   **overrides** ([`Override`]), one per target and field, each a lock the agent cannot change.
//! - The **merged view** ([`Merged`], [`EditDocument::merged`]): the base with every applied
//!   override over it, in a fixed order.
//! - **Re-plans and conflicts** (§4.4): an override whose target or anchor a new base no longer
//!   has turns [`OverrideState::Conflict`]; it is kept, never dropped by the server, and ignored by
//!   the merged view until the person keeps or drops it.
//! - **Proposals** (§4.5, D8): the agent's offer of a value for a field the person locked.
//! - **Commands** (§4.6, D7): one list for both actors ([`Command`], [`EditDocument::apply`]); the
//!   actor decides the layer, and field-level preconditions (`expect`, D9) let a call through a
//!   revision that moved meanwhile.
//! - **Limits** (§4.7): checked on every write; a refusal names its field and, in a list, its
//!   index ([`EditRefusal`]).
//! - **Fingerprints** (§3.4, §5.3, D14): of the merged view per render key
//!   ([`Merged::fingerprints`]) and per node ([`Merged::node_fingerprints`]): the first 16 hex
//!   digits of SHA-256 over canonical JSON.
//!
//! It also holds the studio's small vocabulary the stores share: [`StudioKind`], [`Aspect`],
//! [`StudioMode`], [`JobKind`] and [`NodeKey`].
//!
//! The stored document reads tolerantly: an unknown top-level field is kept and written back
//! ([`EditDocument::unknown`]), a missing optional one reads as its default. [`Command`], which
//! persons and agents write, refuses unknown fields.
use std::collections::{BTreeMap, BTreeSet};

use jt_tenancy::{AgentConnectionId, UserId};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;

use crate::{MaterialId, StudioRunId};

/// The schema of the documents this build writes.
pub const SCHEMA: u8 = 1;
/// The most items of a video production's base, and of its merged view.
pub const MAX_VIDEO_ITEMS: usize = 200;
/// The most items of a photo production (a carousel holds 2–10, a single image or a story one).
pub const MAX_PHOTO_ITEMS: usize = 10;
/// The most candidates of one photo item.
pub const MAX_CANDIDATES: usize = 8;
pub const MAX_CUES: usize = 1000;
pub const MAX_OVERLAYS: usize = 30;
pub const MAX_OVERRIDES: usize = 500;
pub const MAX_OPEN_PROPOSALS: usize = 20;
/// The formats of one production, distinct.
pub const MAX_ASPECTS: usize = 4;
/// The longest merged video, in milliseconds (ten minutes).
pub const MAX_DURATION_MS: u64 = 600_000;
/// The shortest clip, in milliseconds.
pub const MIN_ITEM_MS: u32 = 100;
pub const MAX_LABEL_CHARS: usize = 80;
pub const MAX_CUE_CHARS: usize = 200;
pub const MAX_OVERLAY_CHARS: usize = 120;
pub const MAX_VOICE_CHARS: usize = 5000;
pub const MAX_MUSIC_LABEL_CHARS: usize = 80;
pub const MAX_LICENCE_CHARS: usize = 200;
/// The longest reason of a proposal.
pub const MAX_REASON_CHARS: usize = 240;
/// The largest canonical JSON of the agent's base (`VALIDATION edit_too_large`).
pub const MAX_EDIT_BYTES: usize = 128 * 1024;
/// The largest canonical JSON of the person's layer (its overrides and their snapshots): a
/// person's command may not take it past this, or further past it; resolving a conflict may.
pub const MAX_PERSON_BYTES: usize = 128 * 1024;
/// How large the canonical JSON of a document ever gets: a base within [`MAX_EDIT_BYTES`], the
/// person's layer within [`MAX_PERSON_BYTES`] (or a little past it, by a conflict kept), the
/// proposals, renders and sources' facts; so the person's work never makes a plan too large
/// (D9). The stored text, with its spaces, stays within the column's bound (0059: 768 KiB).
pub const MAX_STORED_EDIT_BYTES: usize = 320 * 1024;
/// What an erased text reads as in a live document ([`EditDocument::redact`]): one character, so
/// the document stays valid.
pub const REDACTED_TEXT: &str = "…";
/// The most plans one document takes (`CONFLICT too_many_plans`).
pub const MAX_PLANS: u32 = 200;
/// The most commands of one call.
pub const MAX_COMMANDS: usize = 20;
/// A crop's smallest width and height, in permille of the source frame.
pub const MIN_CROP: u16 = 50;
/// The whole source frame, in permille.
pub const PERMILLE: u16 = 1000;
/// The hex digits of a fingerprint.
pub const FINGERPRINT_HEX: usize = 16;

macro_rules! keyed {
    ($(#[$doc:meta])* $name:ident { $($(#[$vdoc:meta])* $variant:ident => $key:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        pub enum $name {
            $($(#[$vdoc])* #[serde(rename = $key)] $variant),+
        }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// Its stable key, its serde name.
            pub fn key(self) -> &'static str {
                match self {
                    $($name::$variant => $key),+
                }
            }

            pub fn parse(key: &str) -> Option<$name> {
                Self::ALL.iter().copied().find(|v| v.key() == key)
            }
        }
    };
}

keyed!(
    /// What a production makes (§2.1, §2.2): a video, or photos (a single image, a carousel or a
    /// story). A production whose kind is not known yet has no document.
    StudioKind {
        Video => "video",
        Photo => "photo",
    }
);

keyed!(
    /// An output format's shape (§2.4, D3), beside `PostFormat`: what the panel calls `Dikey
    /// 9:16`, `Yatay 16:9`, `Kare 1:1` and `Dikey 4:5`.
    Aspect {
        Tall => "9x16",
        Wide => "16x9",
        Square => "1x1",
        Portrait => "4x5",
    }
);

impl Aspect {
    /// Its width and height, in their smallest terms.
    pub fn ratio(self) -> (u32, u32) {
        match self {
            Aspect::Tall => (9, 16),
            Aspect::Wide => (16, 9),
            Aspect::Square => (1, 1),
            Aspect::Portrait => (4, 5),
        }
    }
}

keyed!(
    /// Who carries a production (§7.5): the agent node by node (`auto`, the default), or the
    /// agent stopping after each node for the person's approval (`guided`, "Ben yöneteyim").
    #[derive(Default)]
    StudioMode {
        #[default]
        Auto => "auto",
        Guided => "guided",
    }
);

keyed!(
    /// What a generation model is used for (§9.1, D29): a closed list, so a node knows where a
    /// kind attaches; the models themselves are open.
    JobKind {
        Text => "text",
        Transcription => "transcription",
        VideoGen => "video_gen",
        ImageGen => "image_gen",
        ImageEdit => "image_edit",
        Voice => "voice",
        Music => "music",
    }
);

keyed!(
    /// A node of the studio graph without its suffix (§2.5, D2): the stage over the 14 steps it
    /// stands for, a format's branch (`versions`), a post (`publish`) or a model sub-node
    /// (`model`).
    NodeKey {
        Source => "source",
        Idea => "idea",
        Script => "script",
        Material => "material",
        Edit => "edit",
        Voice => "voice",
        Cover => "cover",
        Image => "image",
        Text => "text",
        Versions => "versions",
        Publish => "publish",
        Model => "model",
    }
);

impl NodeKey {
    /// The job kinds a node's model sub-nodes stand for (§9.1); none for the nodes no model
    /// works at.
    pub fn job_kinds(self) -> &'static [JobKind] {
        match self {
            NodeKey::Idea | NodeKey::Script | NodeKey::Text => &[JobKind::Text],
            NodeKey::Material => &[JobKind::VideoGen, JobKind::ImageGen],
            NodeKey::Edit => &[JobKind::Text, JobKind::Transcription],
            NodeKey::Voice => &[JobKind::Voice, JobKind::Transcription, JobKind::Music],
            NodeKey::Cover => &[JobKind::ImageGen],
            NodeKey::Image => &[JobKind::ImageGen, JobKind::ImageEdit],
            NodeKey::Source | NodeKey::Versions | NodeKey::Publish | NodeKey::Model => &[],
        }
    }
}

/// A generation model's key as its agent names it (§9.2): 1–80 of `[A-Za-z0-9._:/@+-]`.
pub fn valid_model_key(key: &str) -> bool {
    (1..=80).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".:_/@+-".contains(&b))
}

/// An id the agent gives a clip, a caption line, an overlay or a candidate: 1–32 of
/// `[a-z0-9_-]`, kept the same for the same shot or line across plans (§4.8), since the person's
/// overrides are keyed by it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ItemId(pub String);

/// A caption's or an overlay's id (the grammar of [`ItemId`]).
pub type CueId = ItemId;
/// A photo item's candidate's id (the grammar of [`ItemId`]).
pub type CandidateId = ItemId;

impl ItemId {
    pub fn new(id: impl Into<String>) -> ItemId {
        ItemId(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether it keeps the grammar.
    pub fn valid(&self) -> bool {
        (1..=32).contains(&self.0.len())
            && self
                .0
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    }
}

impl std::fmt::Display for ItemId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The part of a source frame an aspect shows, in permille of its width and height (0–1000).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Crop {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}

impl Crop {
    /// The whole frame.
    pub const FULL: Crop = Crop {
        x: 0,
        y: 0,
        w: PERMILLE,
        h: PERMILLE,
    };

    /// Whether it lies inside the frame and is at least [`MIN_CROP`] wide and high.
    pub fn valid(&self) -> bool {
        self.w >= MIN_CROP
            && self.h >= MIN_CROP
            && u32::from(self.x) + u32::from(self.w) <= u32::from(PERMILLE)
            && u32::from(self.y) + u32::from(self.h) <= u32::from(PERMILLE)
    }
}

keyed!(
    /// Where a photo item's candidate comes from (§6.1).
    CandidateKind {
        /// A source as it is.
        Original => "original",
        /// A still the agent corrected (colour, light, a removed blemish).
        Corrected => "corrected",
        /// A still a generation model made.
        Generated => "generated",
        /// The person's own photo.
        Person => "person",
    }
);

/// One image a photo item may show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    pub id: CandidateId,
    pub material_id: MaterialId,
    pub kind: CandidateKind,
    /// The run that made it (a corrected or generated still).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<StudioRunId>,
}

/// One clip of a video's timeline, or one image of a photo production, in output order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: ItemId,
    /// A video's clip: its source. A photo item has none (its pick names the image).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_id: Option<MaterialId>,
    /// Where the clip starts and ends in its source (an image in a video: 0 and how long it
    /// shows; a photo item: 0 and 0).
    #[serde(default)]
    pub in_ms: u32,
    #[serde(default)]
    pub out_ms: u32,
    /// What the panel's clip row says ("Açılış: masa"), in the workspace's language.
    #[serde(default)]
    pub label: String,
    /// Per aspect, the part of the source frame it shows; an aspect without one shows the
    /// agent's choice at render.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub frames: BTreeMap<Aspect, Crop>,
    /// A photo item's candidates, at most [`MAX_CANDIDATES`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<Candidate>,
    /// A photo item's chosen candidate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<CandidateId>,
}

impl Item {
    /// How long it plays, in milliseconds.
    pub fn length_ms(&self) -> u32 {
        self.out_ms.saturating_sub(self.in_ms)
    }

    /// Its picked candidate.
    pub fn picked(&self) -> Option<&Candidate> {
        let pick = self.pick.as_ref()?;
        self.candidates.iter().find(|c| &c.id == pick)
    }

    /// The material it shows: a clip's source, a photo item's picked candidate.
    pub fn shows(&self) -> Option<MaterialId> {
        self.material_id
            .or_else(|| self.picked().map(|c| c.material_id))
    }
}

/// One caption line on the output timeline.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cue {
    pub id: CueId,
    pub start_ms: u32,
    pub end_ms: u32,
    /// At most [`MAX_CUE_CHARS`], at most one line break.
    pub text: String,
}

keyed!(
    /// Where an overlay sits on the frame.
    Place {
        Top => "top",
        Center => "center",
        Bottom => "bottom",
    }
);

/// A text drawn over the frame for a time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Overlay {
    pub id: CueId,
    pub start_ms: u32,
    pub end_ms: u32,
    /// At most [`MAX_OVERLAY_CHARS`].
    pub text: String,
    pub place: Place,
    /// The aspects it shows on; empty: all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aspects: Vec<Aspect>,
}

impl Overlay {
    /// Whether it shows on `aspect`.
    pub fn on(&self, aspect: Aspect) -> bool {
        self.aspects.is_empty() || self.aspects.contains(&aspect)
    }
}

/// The narration's words; the audio itself is in the agent's render (D15).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Voice {
    /// At most [`MAX_VOICE_CHARS`].
    pub text: String,
    /// The declared model that voices it, when the agent says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_key: Option<String>,
}

keyed!(
    /// Where a music marker's track comes from.
    MusicSource {
        Library => "library",
        Generated => "generated",
        /// No track.
        Absent => "none",
    }
);

keyed!(
    /// What lets the business use a track.
    MusicRights {
        /// A library whose tracks a business may use without a fee per use.
        RoyaltyFree => "royalty_free",
        /// Bought or licensed for this business.
        Purchased => "purchased",
        /// The business's own.
        Own => "own",
        /// Made by a tool whose terms allow commercial use.
        Generated => "generated",
    }
);

/// A marker of the music the render carries: Jeeta stores no audio (D15).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Music {
    /// At most [`MAX_MUSIC_LABEL_CHARS`].
    pub label: String,
    pub start_ms: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_ms: Option<u32>,
    pub source: MusicSource,
    /// The track's licence as the agent states it; at most [`MAX_LICENCE_CHARS`].
    #[serde(default)]
    pub licence: String,
    /// What lets the business use the track; a post carrying one without it is not delivered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rights: Option<MusicRights>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_key: Option<String>,
}

impl Music {
    /// Whether the track may go out: there is none, or its right and where it comes from are said.
    pub fn cleared(&self) -> bool {
        self.source == MusicSource::Absent
            || (self.rights.is_some() && !self.licence.trim().is_empty())
    }
}

/// The cover (D36): a frame of an item, at a time inside it, or a still.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CoverRef {
    Frame { item: ItemId, at_ms: u32 },
    Still { material_id: MaterialId },
}

/// The agent's layer (§4.3): replaced whole by a plan, changed in place by the agent's
/// commands. Every change moves `number`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditBase {
    /// 1, 2, …: plans and agent commands move it.
    pub number: u32,
    pub by: AgentConnectionId,
    #[serde(with = "crate::time_compat")]
    pub at: OffsetDateTime,
    /// The run whose work this base is, when the agent names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<StudioRunId>,
    /// The agent's formats; the person's choice in the area's hints wins (§2.4).
    pub aspects: Vec<Aspect>,
    /// In output order.
    pub items: Vec<Item>,
    /// A video's captions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub captions: Vec<Cue>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overlays: Vec<Overlay>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<Voice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub music: Option<Music>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<CoverRef>,
}

/// What an override or a proposal changes: an item, a caption, an overlay, the narration or the
/// cover. On the wire `{"kind": "item", "id": "c2"}`, `{"kind": "voice"}`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "id",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Target {
    Item(ItemId),
    Cue(CueId),
    Overlay(CueId),
    Voice,
    Cover,
}

/// Which field of its target an override holds (§4.3), on the wire its key: `in_ms`, `out_ms`,
/// `after` (the item it follows, `null` first), `removed`, `material` (`{material_id, in_ms,
/// out_ms}`, video), `pick` (`{candidate}` or `{material_id}`, photo), `frame.{aspect}` (a
/// [`Crop`]), `text` (a caption, an overlay or the narration), `cover` (a [`CoverRef`]) and
/// `insert` (a whole item, caption or overlay kept from a conflict, or the person's own photo).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    InMs,
    OutMs,
    After,
    Removed,
    Material,
    Pick,
    Frame(Aspect),
    Text,
    Cover,
    Insert,
}

impl Field {
    pub fn key(self) -> String {
        match self {
            Field::InMs => "in_ms".into(),
            Field::OutMs => "out_ms".into(),
            Field::After => "after".into(),
            Field::Removed => "removed".into(),
            Field::Material => "material".into(),
            Field::Pick => "pick".into(),
            Field::Frame(a) => format!("frame.{}", a.key()),
            Field::Text => "text".into(),
            Field::Cover => "cover".into(),
            Field::Insert => "insert".into(),
        }
    }

    pub fn parse(key: &str) -> Option<Field> {
        Some(match key {
            "in_ms" => Field::InMs,
            "out_ms" => Field::OutMs,
            "after" => Field::After,
            "removed" => Field::Removed,
            "material" => Field::Material,
            "pick" => Field::Pick,
            "text" => Field::Text,
            "cover" => Field::Cover,
            "insert" => Field::Insert,
            other => Field::Frame(Aspect::parse(other.strip_prefix("frame.")?)?),
        })
    }

    /// Whether `target` has this field.
    pub fn of(self, target: &Target) -> bool {
        match target {
            Target::Item(_) => !matches!(self, Field::Text | Field::Cover),
            Target::Cue(_) | Target::Overlay(_) => matches!(self, Field::Text | Field::Insert),
            Target::Voice => self == Field::Text,
            Target::Cover => self == Field::Cover,
        }
    }

    /// Whether a person may lock it, and an agent propose for it: every field but `removed`
    /// and `insert`, which only commands of their own write.
    pub fn lockable(self) -> bool {
        !matches!(self, Field::Removed | Field::Insert)
    }
}

impl Serialize for Field {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.key())
    }
}

impl<'de> Deserialize<'de> for Field {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let key = String::deserialize(d)?;
        Field::parse(&key).ok_or_else(|| serde::de::Error::custom(format!("unknown field `{key}`")))
    }
}

keyed!(
    /// Whether an override holds (§4.4).
    OverrideState {
        /// Its target is there: the merged view shows it.
        Applied => "applied",
        /// A plan took its target or its anchor away: kept, shown, ignored by the merged view
        /// until the person keeps or drops it.
        Conflict => "conflict",
    }
);

/// One of the person's changes (§4.3): a lock the agent cannot change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Override {
    /// `o{revision}.{n}`: the revision that made it and its command's place in the call (a
    /// second override of the same command, a trim of both ends, `o{revision}.{n}.1`).
    pub id: String,
    pub target: Target,
    pub field: Field,
    /// The field's value, as [`Field`] says it is written.
    pub value: Value,
    /// The target as the merged view had it once the change was made: what `conflict_keep`
    /// brings back.
    pub snapshot: Value,
    pub by: UserId,
    #[serde(with = "crate::time_compat")]
    pub at: OffsetDateTime,
    /// The base it was made over.
    pub on_base: u32,
    pub state: OverrideState,
}

/// The agent's offer of a value for a locked field (§4.5). Only open proposals stay in the
/// document: one accepted, dismissed or superseded leaves it (the log keeps its history).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    /// `p{revision}.{n}`.
    pub id: String,
    pub target: Target,
    pub field: Field,
    pub value: Value,
    /// Why, in the workspace's language; at most [`MAX_REASON_CHARS`].
    pub reason: String,
    pub by: AgentConnectionId,
    #[serde(with = "crate::time_compat")]
    pub at: OffsetDateTime,
}

impl Proposal {
    /// The person's command that writes its value: what `proposal_accept` applies, with every
    /// check that command has; `None` when its value is not one its field holds.
    fn as_command(&self) -> Option<Command> {
        let item = || match &self.target {
            Target::Item(id) => Some(id.clone()),
            _ => None,
        };
        Some(match self.field {
            Field::InMs | Field::OutMs => {
                let v: u32 = decode(&self.value)?;
                let (in_ms, out_ms) = if self.field == Field::InMs {
                    (Some(v), None)
                } else {
                    (None, Some(v))
                };
                Command::Trim {
                    item: item()?,
                    in_ms,
                    out_ms,
                    expect: None,
                }
            }
            Field::After => Command::Move {
                item: item()?,
                after: decode(&self.value)?,
                expect: None,
            },
            Field::Material => {
                let m: MaterialValue = decode(&self.value)?;
                Command::Replace {
                    item: item()?,
                    material_id: Some(m.material_id),
                    in_ms: Some(m.in_ms),
                    out_ms: Some(m.out_ms),
                    candidate: None,
                    expect: None,
                }
            }
            Field::Pick => {
                let (material_id, candidate) = match decode::<PickValue>(&self.value)? {
                    PickValue::Candidate { candidate } => (None, Some(candidate)),
                    PickValue::Material { material_id } => (Some(material_id), None),
                };
                Command::Replace {
                    item: item()?,
                    material_id,
                    in_ms: None,
                    out_ms: None,
                    candidate,
                    expect: None,
                }
            }
            Field::Frame(aspect) => Command::FrameSet {
                item: item()?,
                aspect,
                crop: decode(&self.value)?,
                expect: None,
            },
            Field::Text => Command::CaptionEdit {
                target: self.target.clone(),
                text: decode(&self.value)?,
                expect: None,
            },
            Field::Cover => Command::CoverSet {
                cover: decode(&self.value)?,
                expect: None,
            },
            Field::Removed | Field::Insert => return None,
        })
    }
}

keyed!(
    /// Who made a render (§5.1, §7.4).
    Maker {
        Agent => "agent",
        Person => "person",
    }
);

/// A registered render (§5.1): the material, the revision it was made of and that revision's
/// fingerprint for its key. A person's own file is always fresh.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderRef {
    pub material_id: MaterialId,
    pub edit_revision: u64,
    pub fingerprint: String,
    pub by: Maker,
}

/// What a source's head says of it (§5.4), read once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceFacts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

/// One production's edit document (§4.1, §4.2, D5): created by the first write that needs it,
/// it outlives redos, attempts and packages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditDocument {
    pub schema: u8,
    pub kind: StudioKind,
    /// The agent's latest base; `None` before the first plan.
    #[serde(default)]
    pub base: Option<EditBase>,
    /// The person's layer, oldest first.
    #[serde(default)]
    pub overrides: Vec<Override>,
    /// The open proposals, oldest first.
    #[serde(default)]
    pub proposals: Vec<Proposal>,
    /// By render key: `{aspect}` (a cut), `{aspect}:{item}` (a still), `cover:{aspect}`.
    #[serde(default)]
    pub renders: BTreeMap<String, RenderRef>,
    /// A source and its preview proxy (§5.5).
    #[serde(default)]
    pub proxies: BTreeMap<MaterialId, MaterialId>,
    /// What each source's head said (§5.4).
    #[serde(default)]
    pub sources: BTreeMap<MaterialId, SourceFacts>,
    /// Per node key (`edit`, `voice`, `cover`, `image`): the revision of the agent's last change
    /// of its fields.
    #[serde(default)]
    pub changed: BTreeMap<String, u64>,
    /// How many plans it took ([`MAX_PLANS`]).
    #[serde(default)]
    pub plans: u32,
    /// Every write moves it; 0 before the first.
    pub revision: u64,
    /// Fields a later release added that this build does not know, as they were read and
    /// written back unchanged; empty (and not serialized) for every document this build writes.
    #[serde(flatten)]
    pub unknown: BTreeMap<String, Value>,
}

/// The fields an [`EditDocument`] serializes (its `unknown` map aside): an unknown field may not
/// carry one of these names.
pub const EDIT_FIELDS: [&str; 11] = [
    "schema",
    "kind",
    "base",
    "overrides",
    "proposals",
    "renders",
    "proxies",
    "sources",
    "changed",
    "plans",
    "revision",
];

/// Who wrote a revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EditActor {
    Agent { connection_id: AgentConnectionId },
    Person { user_id: UserId },
}

/// One change of the document (§4.6). Persons and agents send the same list; the actor decides
/// the layer: a person's command writes an override, an agent's changes the base and is refused
/// on a locked field. `expect` is the merged value the caller saw for the field the command
/// writes (required on a person's command that writes a value): `trim` `{in_ms, out_ms}`, `move`
/// the item it follows (`null` first), `remove` `false`, `replace` the item's `material` (video)
/// or `pick` (photo), `caption_edit` the text, `frame_set` the aspect's crop, `cover_set` the
/// cover, `lock` the field's value, each `null` where there is none. [`Command::Plan`] is the log's record of a plan; no
/// command list takes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Trim {
        item: ItemId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        in_ms: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        out_ms: Option<u32>,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        expect: Option<Value>,
    },
    Move {
        item: ItemId,
        /// The item it follows; `null`: first.
        #[serde(default)]
        after: Option<ItemId>,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        expect: Option<Value>,
    },
    Remove {
        item: ItemId,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        expect: Option<Value>,
    },
    Restore {
        item: ItemId,
    },
    /// A clip's source (`material_id`, with `in_ms` and `out_ms`; by default from 0 for the
    /// clip's length), or a photo item's pick (`candidate`, or a `material_id` of the area).
    Replace {
        item: ItemId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        material_id: Option<MaterialId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        in_ms: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        out_ms: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        candidate: Option<CandidateId>,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        expect: Option<Value>,
    },
    /// A caption's, an overlay's or the narration's text.
    CaptionEdit {
        target: Target,
        text: String,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        expect: Option<Value>,
    },
    FrameSet {
        item: ItemId,
        aspect: Aspect,
        crop: Crop,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        expect: Option<Value>,
    },
    CoverSet {
        cover: CoverRef,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        expect: Option<Value>,
    },
    /// A person's lock of a field at its merged value, which `expect` says they saw.
    Lock {
        target: Target,
        field: Field,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        expect: Option<Value>,
    },
    /// A person's unlock: the override goes, the base value returns.
    Unlock {
        target: Target,
        field: Field,
    },
    /// An agent's proposal for a locked field.
    Propose {
        target: Target,
        field: Field,
        value: Value,
        reason: String,
    },
    ProposalAccept {
        proposal: String,
    },
    ProposalDismiss {
        proposal: String,
    },
    /// The person keeps a conflicted override: an item, caption or overlay comes back (as an
    /// `insert`), at the end; a lost anchor puts the item last.
    ConflictKeep {
        #[serde(rename = "override")]
        override_id: String,
    },
    ConflictDrop {
        #[serde(rename = "override")]
        override_id: String,
    },
    /// The log's record of a plan: the whole base it wrote.
    Plan {
        base: Box<EditBase>,
    },
}

/// An `expect` that was sent, `null` included (`null` is what the caller saw of a field that
/// has no value); absent reads as `None` (`#[serde(default)]`).
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

impl Command {
    /// Its `op`.
    pub fn op(&self) -> &'static str {
        match self {
            Command::Trim { .. } => "trim",
            Command::Move { .. } => "move",
            Command::Remove { .. } => "remove",
            Command::Restore { .. } => "restore",
            Command::Replace { .. } => "replace",
            Command::CaptionEdit { .. } => "caption_edit",
            Command::FrameSet { .. } => "frame_set",
            Command::CoverSet { .. } => "cover_set",
            Command::Lock { .. } => "lock",
            Command::Unlock { .. } => "unlock",
            Command::Propose { .. } => "propose",
            Command::ProposalAccept { .. } => "proposal_accept",
            Command::ProposalDismiss { .. } => "proposal_dismiss",
            Command::ConflictKeep { .. } => "conflict_keep",
            Command::ConflictDrop { .. } => "conflict_drop",
            Command::Plan { .. } => "plan",
        }
    }

    fn expect(&self) -> Option<&Value> {
        match self {
            Command::Trim { expect, .. }
            | Command::Move { expect, .. }
            | Command::Remove { expect, .. }
            | Command::Replace { expect, .. }
            | Command::CaptionEdit { expect, .. }
            | Command::FrameSet { expect, .. }
            | Command::CoverSet { expect, .. }
            | Command::Lock { expect, .. } => expect.as_ref(),
            _ => None,
        }
    }

    /// Whether it writes a value (a lock writes the value it holds), so that a person's must say
    /// what they saw (`expect`).
    fn writes_value(&self) -> bool {
        matches!(
            self,
            Command::Trim { .. }
                | Command::Move { .. }
                | Command::Remove { .. }
                | Command::Replace { .. }
                | Command::CaptionEdit { .. }
                | Command::FrameSet { .. }
                | Command::CoverSet { .. }
                | Command::Lock { .. }
        )
    }
}

/// Why a write was refused: `VALIDATION`, `CONFLICT` or `FORBIDDEN` to the caller (§10.3).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EditRefusal {
    /// `VALIDATION {field, index?}`: `field` names the input (`items.out_ms`, `commands.expect`),
    /// `index` its place in its list; `reason` a stable code (`too_long`, `too_many`,
    /// `duplicate`, `invalid`, `unknown`, `required`, `not_for_kind`, `clip_out_of_range`,
    /// `edit_too_large`, …).
    #[error("{field}: {reason}")]
    Invalid {
        field: String,
        index: Option<usize>,
        reason: &'static str,
    },
    /// `CONFLICT` with `details.reason`.
    #[error("{0}")]
    Conflict(EditConflict),
    /// `FORBIDDEN`: `human_required` (a person's command from an agent) or `agent_required`
    /// (`propose` from a person).
    #[error("forbidden: {0}")]
    Forbidden(&'static str),
}

/// The edit document's `CONFLICT`s (§10.3), each with its `details`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditConflict {
    /// A plan named a base that is no longer the current one.
    BaseChanged {
        base_number: u32,
    },
    /// A command's revision moved and one of its preconditions no longer holds.
    Changed {
        revision: u64,
    },
    /// An agent's command on a field the person locked: their value.
    FieldLocked {
        target: Target,
        field: Field,
        value: Value,
    },
    /// A proposal for a field nobody locked: change it instead.
    FieldNotLocked {
        target: Target,
        field: Field,
    },
    TooManyProposals,
    TooManyPlans,
    /// An agent's command before any plan.
    EditMissing,
    /// A material that is not a live, filed material of the area.
    MaterialNotInArea {
        index: Option<usize>,
    },
    /// A source's preview proxy named as an item.
    ProxyNotAnItem {
        index: Option<usize>,
    },
    /// The document was written by a later release (its `schema` is newer than [`SCHEMA`]):
    /// this build reads it and never writes it.
    SchemaNewer,
    /// A person's command (at `index`) would take their other changes `overrides` out of the
    /// merged view: drop or unlock those first, or change them.
    WouldConflict {
        index: usize,
        overrides: Vec<String>,
    },
}

impl EditConflict {
    /// Its `details.reason`.
    pub fn reason(&self) -> &'static str {
        match self {
            EditConflict::BaseChanged { .. } => "edit_base_changed",
            EditConflict::Changed { .. } => "edit_changed",
            EditConflict::FieldLocked { .. } => "field_locked",
            EditConflict::FieldNotLocked { .. } => "field_not_locked",
            EditConflict::TooManyProposals => "too_many_proposals",
            EditConflict::TooManyPlans => "too_many_plans",
            EditConflict::EditMissing => "edit_missing",
            EditConflict::MaterialNotInArea { .. } => "material_not_in_area",
            EditConflict::ProxyNotAnItem { .. } => "proxy_not_an_item",
            EditConflict::SchemaNewer => "edit_from_later_release",
            EditConflict::WouldConflict { .. } => "override_would_conflict",
        }
    }

    /// Its `details`, the reason included.
    pub fn details(&self) -> Value {
        let mut out = match self {
            EditConflict::BaseChanged { base_number } => json!({ "base_number": base_number }),
            EditConflict::Changed { revision } => json!({ "revision": revision }),
            EditConflict::FieldLocked {
                target,
                field,
                value,
            } => json!({ "target": target, "field": field, "value": value }),
            EditConflict::FieldNotLocked { target, field } => {
                json!({ "target": target, "field": field })
            }
            EditConflict::MaterialNotInArea { index } | EditConflict::ProxyNotAnItem { index } => {
                json!({ "index": index })
            }
            EditConflict::WouldConflict { index, overrides } => {
                json!({ "index": index, "overrides": overrides })
            }
            EditConflict::TooManyProposals
            | EditConflict::TooManyPlans
            | EditConflict::EditMissing
            | EditConflict::SchemaNewer => json!({}),
        };
        out["reason"] = json!(self.reason());
        out
    }
}

impl std::fmt::Display for EditConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.reason())
    }
}

/// What a material is, as far as the document cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medium {
    Video,
    Image,
    /// Anything else (a document): never an item.
    Other,
}

/// The area's live, filed materials the document may name (its sources, and the area's by
/// derivation) and what each is. One that is absent is gone or not the area's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AreaMaterials {
    pub media: BTreeMap<MaterialId, Medium>,
    /// The ones that are AI-generated (an agent's pick of one is a `generated` candidate).
    pub generated: BTreeSet<MaterialId>,
}

impl AreaMaterials {
    pub fn new(media: impl IntoIterator<Item = (MaterialId, Medium)>) -> AreaMaterials {
        AreaMaterials {
            media: media.into_iter().collect(),
            generated: BTreeSet::new(),
        }
    }

    /// The same, `generated` naming the AI-generated ones.
    pub fn with_generated(mut self, generated: impl IntoIterator<Item = MaterialId>) -> Self {
        self.generated = generated.into_iter().collect();
        self
    }

    pub fn medium(&self, id: MaterialId) -> Option<Medium> {
        self.media.get(&id).copied()
    }
}

/// The document as it shows (§4.3): the base with every applied override over it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Merged {
    pub kind: StudioKind,
    pub aspects: Vec<Aspect>,
    /// The live items, in output order.
    pub items: Vec<Item>,
    /// The items the person removed, in output order (`restore` brings each back).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<Item>,
    /// The items whose material is gone (erased, or no longer the area's).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<ItemId>,
    pub captions: Vec<Cue>,
    pub overlays: Vec<Overlay>,
    pub voice: Option<Voice>,
    pub music: Option<Music>,
    pub cover: Option<CoverRef>,
    /// A video's length, the live items' lengths summed; 0 for photos.
    pub duration_ms: u64,
}

/// Where a document stands against the limits the person's kept work can carry its merged view
/// past (§4.7, [`EditDocument::measure`]): a command call may not take one past its bound, or
/// further past it; a plan is held to them for its own base only (D9).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Measure {
    /// The merged view's items, the missing counted.
    pub items: usize,
    /// A video's length, the missing clips counted at theirs.
    pub duration_ms: u64,
    pub captions: usize,
    pub overlays: usize,
    /// The most candidates one photo item has.
    pub candidates: usize,
    /// The canonical JSON of the agent's base, and of the person's layer.
    pub base_bytes: usize,
    pub person_bytes: usize,
}

/// A base value a plan gave for a field the person locked, beside the person's (§4.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockedHit {
    pub target: Target,
    pub field: Field,
    /// The agent's value, kept aside.
    pub base: Value,
    /// The person's, which the merged view shows.
    pub person: Value,
}

keyed!(
    /// Why an override is in conflict (§4.4).
    ConflictCause {
        /// Its item is not in the base.
        Item => "item",
        /// Its caption is not in the base.
        Cue => "cue",
        /// Its overlay is not in the base.
        Overlay => "overlay",
        /// What it is placed after or points at (an item, a candidate) is gone.
        Anchor => "anchor",
        /// Over the new base its clip no longer holds: shorter than [`MIN_ITEM_MS`], or past
        /// its source's known length (a plan shortened the clip or gave it a shorter source).
        Range => "range",
    }
);

/// One accepted write: what the document's log row keeps (§4.9) and what its answer says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    /// The document's revision after it.
    pub revision: u64,
    pub actor: EditActor,
    pub at: OffsetDateTime,
    /// What it did, as the log keeps it ([`Command::Plan`] for a plan).
    pub commands: Vec<Command>,
    /// The base number after it (0 without a base).
    pub base_number: u32,
    pub merged: Merged,
    /// By render key, after it ([`Merged::fingerprints`]).
    pub fingerprints: BTreeMap<String, String>,
    /// The render keys whose fingerprint it moved (a key that appeared or went included).
    pub moved: Vec<String>,
    /// The nodes whose fields it changed ([`Merged::node_fingerprints`]).
    pub nodes: Vec<NodeKey>,
    /// The overrides it turned into conflicts, with why.
    pub conflicts: Vec<(String, ConflictCause)>,
    /// A plan's values for locked fields.
    pub locked_hits: Vec<LockedHit>,
    /// The proposals it closed as superseded (their override went).
    pub superseded: Vec<String>,
}

impl Written {
    /// The log row's `commands`, as JSON.
    pub fn log_commands(&self) -> Vec<Value> {
        self.commands
            .iter()
            .map(|c| serde_json::to_value(c).unwrap_or(Value::Null))
            .collect()
    }
}

/// A log row's `commands` with every text a person or an agent wrote taken out, for a person's
/// erasure (§4.9): caption, overlay and narration texts, labels, a music marker's label and
/// licence, a proposal's reason, and the value or `expect` of a command on a text field. Ops,
/// ids, times, crops and materials stay, so the history still reads ("2. klibi kırptın").
///
/// The database holds a copy (`studio_log_redacted`, migration 0059), which its log's trigger
/// lets through as the one redaction: a change here ships, in the same release, a migration that
/// changes that function to match.
pub fn redact_commands(commands: &[Value]) -> Vec<Value> {
    fn walk(v: &mut Value) {
        match v {
            Value::Object(map) => {
                for (k, v) in map.iter_mut() {
                    if matches!(k.as_str(), "text" | "label" | "licence" | "reason")
                        && v.is_string()
                    {
                        *v = json!("");
                    } else {
                        walk(v);
                    }
                }
            }
            Value::Array(items) => items.iter_mut().for_each(walk),
            _ => {}
        }
    }
    commands
        .iter()
        .map(|c| {
            let mut c = c.clone();
            let on_text = c["op"] == "caption_edit" || c["field"] == "text";
            if let Value::Object(map) = &mut c
                && on_text
            {
                for k in ["value", "expect"] {
                    if map.get(k).is_some_and(Value::is_string) {
                        map.insert(k.into(), json!(""));
                    }
                }
            }
            walk(&mut c);
            c
        })
        .collect()
}

fn invalid(field: &str, index: Option<usize>, reason: &'static str) -> EditRefusal {
    EditRefusal::Invalid {
        field: field.to_owned(),
        index,
        reason,
    }
}

fn conflict(c: EditConflict) -> EditRefusal {
    EditRefusal::Conflict(c)
}

/// `text` within `max` characters, with no control character but at most `line_feeds` line
/// feeds; `required`: not blank.
fn check_text(
    text: &str,
    max: usize,
    line_feeds: usize,
    required: bool,
) -> Result<(), &'static str> {
    if required && text.trim().is_empty() {
        return Err("empty");
    }
    if text.chars().count() > max {
        return Err("too_long");
    }
    if text.chars().any(|c| c.is_control() && c != '\n') || text.matches('\n').count() > line_feeds
    {
        return Err("control_character");
    }
    Ok(())
}

fn text_ok(
    text: &str,
    max: usize,
    line_feeds: usize,
    required: bool,
    field: &str,
    index: Option<usize>,
) -> Result<(), EditRefusal> {
    check_text(text, max, line_feeds, required).map_err(|r| invalid(field, index, r))
}

fn model_key_ok(key: &Option<String>, field: &str) -> Result<(), EditRefusal> {
    match key {
        Some(k) if !valid_model_key(k) => Err(invalid(field, None, "invalid")),
        _ => Ok(()),
    }
}

fn to_value<T: Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

fn decode<T: serde::de::DeserializeOwned>(v: &Value) -> Option<T> {
    serde_json::from_value(v.clone()).ok()
}

/// The first [`FINGERPRINT_HEX`] hex digits of SHA-256 over `v`'s canonical JSON (its object
/// keys sorted, no space).
pub fn fingerprint(v: &Value) -> String {
    let bytes = serde_json::to_vec(v).unwrap_or_default();
    let mut out = String::with_capacity(FINGERPRINT_HEX);
    for byte in Sha256::digest(&bytes).iter().take(FINGERPRINT_HEX / 2) {
        use std::fmt::Write;
        write!(out, "{byte:02x}").expect("writing to a String cannot fail");
    }
    out
}

/// An `insert` override's value on an item: the item and the one it followed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Inserted {
    item: Item,
    #[serde(default)]
    after: Option<ItemId>,
}

/// A `material` override's value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct MaterialValue {
    material_id: MaterialId,
    in_ms: u32,
    out_ms: u32,
}

/// A `pick` override's value: a candidate, or a material of the area (which joins the item as a
/// `person` candidate).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
enum PickValue {
    Candidate { candidate: CandidateId },
    Material { material_id: MaterialId },
}

impl Merged {
    /// The live item `id`.
    pub fn item(&self, id: &ItemId) -> Option<&Item> {
        self.items.iter().find(|i| &i.id == id)
    }

    fn any_item(&self, id: &ItemId) -> Option<&Item> {
        self.item(id)
            .or_else(|| self.removed.iter().find(|i| &i.id == id))
    }

    /// The live item `id` follows; `None` when it is first or not live.
    fn after(&self, id: &ItemId) -> Option<&ItemId> {
        let at = self.items.iter().position(|i| &i.id == id)?;
        at.checked_sub(1).map(|p| &self.items[p].id)
    }

    /// The merged value of `field` of `target`, as an override of it holds it; `null` where it
    /// has none.
    pub fn value(&self, target: &Target, field: Field) -> Value {
        match target {
            Target::Item(id) => {
                let Some(item) = self.any_item(id) else {
                    return Value::Null;
                };
                match field {
                    Field::InMs => json!(item.in_ms),
                    Field::OutMs => json!(item.out_ms),
                    Field::After => to_value(&self.after(id)),
                    Field::Removed => json!(self.item(id).is_none()),
                    Field::Material => item.material_id.map_or(Value::Null, |m| {
                        to_value(&MaterialValue {
                            material_id: m,
                            in_ms: item.in_ms,
                            out_ms: item.out_ms,
                        })
                    }),
                    Field::Pick => item.pick.as_ref().map_or(Value::Null, |c| {
                        to_value(&PickValue::Candidate {
                            candidate: c.clone(),
                        })
                    }),
                    Field::Frame(a) => item.frames.get(&a).map_or(Value::Null, to_value),
                    Field::Insert => to_value(&Inserted {
                        item: item.clone(),
                        after: self.after(id).cloned(),
                    }),
                    Field::Text | Field::Cover => Value::Null,
                }
            }
            Target::Cue(id) => {
                self.captions
                    .iter()
                    .find(|c| &c.id == id)
                    .map_or(Value::Null, |c| match field {
                        Field::Text => json!(c.text),
                        _ => to_value(c),
                    })
            }
            Target::Overlay(id) => {
                self.overlays
                    .iter()
                    .find(|o| &o.id == id)
                    .map_or(Value::Null, |o| match field {
                        Field::Text => json!(o.text),
                        _ => to_value(o),
                    })
            }
            Target::Voice => self.voice.as_ref().map_or(Value::Null, |v| json!(v.text)),
            Target::Cover => self.cover.as_ref().map_or(Value::Null, to_value),
        }
    }

    /// The target as a whole: what an override's snapshot keeps.
    fn snapshot(&self, target: &Target) -> Value {
        match target {
            Target::Item(id) => self.any_item(id).map_or(Value::Null, to_value),
            Target::Cue(id) => self
                .captions
                .iter()
                .find(|c| &c.id == id)
                .map_or(Value::Null, to_value),
            Target::Overlay(id) => self
                .overlays
                .iter()
                .find(|o| &o.id == id)
                .map_or(Value::Null, to_value),
            Target::Voice => self.voice.as_ref().map_or(Value::Null, to_value),
            Target::Cover => self.cover.as_ref().map_or(Value::Null, to_value),
        }
    }

    fn overlays_on(&self, aspect: Aspect) -> Vec<Value> {
        self.overlays
            .iter()
            .filter(|o| o.on(aspect))
            .map(|o| json!([o.start_ms, o.end_ms, o.text, o.place]))
            .collect()
    }

    /// One fingerprint per render key (§5.3, D14), each over what that render shows:
    /// - video, `{aspect}` (the cut): the live items (id, source, in, out, the aspect's crop),
    ///   the captions, the overlays on the aspect, the narration's text, the music marker and
    ///   the cover; `cover:{aspect}` when there is a cover: the cover and, for a frame of an
    ///   item, that item's source, in, out and crop;
    /// - photo, `{aspect}` (the whole set, in order) and `{aspect}:{item}` per live item (its
    ///   still): the picked material, the aspect's crop and the overlays on the aspect.
    ///
    /// So a trim moves every aspect's, a crop of one aspect only that aspect's (and, for a
    /// photo, only that item's still), a lock none. Labels move none: they are not rendered.
    pub fn fingerprints(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for &a in &self.aspects {
            let overlays = self.overlays_on(a);
            match self.kind {
                StudioKind::Video => {
                    let items: Vec<Value> = self
                        .items
                        .iter()
                        .map(|i| json!([i.id, i.material_id, i.in_ms, i.out_ms, i.frames.get(&a)]))
                        .collect();
                    let captions: Vec<Value> = self
                        .captions
                        .iter()
                        .map(|c| json!([c.start_ms, c.end_ms, c.text]))
                        .collect();
                    out.insert(
                        a.key().to_owned(),
                        fingerprint(&json!({
                            "items": items,
                            "captions": captions,
                            "overlays": overlays,
                            "voice": self.voice.as_ref().map(|v| &v.text),
                            // Its right is what is said about the track, never heard: naming it
                            // makes no render stale.
                            "music": self.music.clone().map(|m| Music { rights: None, ..m }),
                            "cover": self.cover,
                        })),
                    );
                    // Every format has a cover key, a cover chosen or not: a cover image
                    // registered while none is chosen stands for the cut, and is fresh until
                    // one is.
                    let frame = match &self.cover {
                        Some(CoverRef::Frame { item, .. }) => self
                            .item(item)
                            .map(|i| json!([i.material_id, i.in_ms, i.out_ms, i.frames.get(&a)])),
                        _ => None,
                    };
                    out.insert(
                        format!("cover:{}", a.key()),
                        fingerprint(&json!({ "cover": self.cover, "item": frame })),
                    );
                }
                StudioKind::Photo => {
                    let still = |i: &Item| json!([i.shows(), i.frames.get(&a), overlays]);
                    let set: Vec<Value> =
                        self.items.iter().map(|i| json!([i.id, still(i)])).collect();
                    out.insert(a.key().to_owned(), fingerprint(&json!(set)));
                    for i in &self.items {
                        out.insert(format!("{}:{}", a.key(), i.id), fingerprint(&still(i)));
                    }
                }
            }
        }
        out
    }

    /// One fingerprint per document node of its kind (§3.4): video `edit` (the live items with
    /// their framing), `voice` (captions, overlays, narration, music) and `cover`; photo
    /// `image` (the live items' picks and crops, and the overlays).
    pub fn node_fingerprints(&self) -> BTreeMap<NodeKey, String> {
        let mut out = BTreeMap::new();
        match self.kind {
            StudioKind::Video => {
                let items: Vec<Value> = self
                    .items
                    .iter()
                    .map(|i| json!([i.id, i.material_id, i.in_ms, i.out_ms, i.frames]))
                    .collect();
                out.insert(NodeKey::Edit, fingerprint(&json!(items)));
                out.insert(
                    NodeKey::Voice,
                    fingerprint(&json!({
                        "captions": self.captions,
                        "overlays": self.overlays,
                        "voice": self.voice,
                        "music": self.music,
                    })),
                );
                out.insert(NodeKey::Cover, fingerprint(&json!(self.cover)));
            }
            StudioKind::Photo => {
                let items: Vec<Value> = self
                    .items
                    .iter()
                    .map(|i| json!([i.id, i.shows(), i.frames]))
                    .collect();
                out.insert(
                    NodeKey::Image,
                    fingerprint(&json!({ "items": items, "overlays": self.overlays })),
                );
            }
        }
        out
    }
}

impl EditDocument {
    /// An empty document of `kind`, before its first write.
    pub fn new(kind: StudioKind) -> EditDocument {
        EditDocument {
            schema: SCHEMA,
            kind,
            base: None,
            overrides: Vec::new(),
            proposals: Vec::new(),
            renders: BTreeMap::new(),
            proxies: BTreeMap::new(),
            sources: BTreeMap::new(),
            changed: BTreeMap::new(),
            plans: 0,
            revision: 0,
            unknown: BTreeMap::new(),
        }
    }

    /// The base's number; 0 before the first plan.
    pub fn base_number(&self) -> u32 {
        self.base.as_ref().map_or(0, |b| b.number)
    }

    /// The override of `field` of `target`, whatever its state: a lock.
    pub fn locked(&self, target: &Target, field: Field) -> Option<&Override> {
        self.overrides
            .iter()
            .find(|o| &o.target == target && o.field == field)
    }

    fn applied(&self) -> impl Iterator<Item = &Override> {
        self.overrides
            .iter()
            .filter(|o| o.state == OverrideState::Applied)
    }

    /// The overrides in conflict, oldest first, each with why.
    pub fn conflicts(&self) -> Vec<(&Override, ConflictCause)> {
        let known = self.known();
        self.overrides
            .iter()
            .filter(|o| o.state == OverrideState::Conflict)
            .map(|o| (o, self.cause_of(o, &known)))
            .collect()
    }

    /// Why the conflicted `o` is: its target or anchor gone, else its clip's range (§4.4).
    fn cause_of(&self, o: &Override, known: &Known) -> ConflictCause {
        self.cause(o, known).unwrap_or(ConflictCause::Range)
    }

    /// The render keys whose render is stale against `current` (the merged view's
    /// fingerprints): an agent's render whose fingerprint differs, or whose key is gone. A
    /// person's own file is always fresh (§7.4).
    pub fn stale_renders(&self, current: &BTreeMap<String, String>) -> Vec<String> {
        self.renders
            .iter()
            .filter(|(k, r)| r.by == Maker::Agent && current.get(*k) != Some(&r.fingerprint))
            .map(|(k, _)| k.clone())
            .collect()
    }

    /// The merged view (§4.3): the base's items in order; `insert`s after their recorded
    /// neighbour (else last; one whose id the base holds stands in its place); each item's
    /// `material`, `in_ms`, `out_ms`, `pick` and `frame.*`; the `after`s in override order;
    /// removed items set aside; an item whose material `area` does not hold set aside as
    /// missing; the captions' and overlays' inserts and texts (by start); the narration's text;
    /// the cover (a frame of a clip no longer live shows none; a time past its clip's end, the
    /// clip's last frame).
    pub fn merged(&self, area: &AreaMaterials) -> Merged {
        let base = self.base.as_ref();
        let order = self.order();
        let removed_ids: BTreeSet<&ItemId> = self
            .applied()
            .filter(|o| o.field == Field::Removed && o.value == json!(true))
            .filter_map(|o| match &o.target {
                Target::Item(id) => Some(id),
                _ => None,
            })
            .collect();
        let (mut items, mut removed, mut missing) = (Vec::new(), Vec::new(), Vec::new());
        for item in order {
            if item.shows().is_some_and(|m| area.medium(m).is_none()) {
                missing.push(item.id);
            } else if removed_ids.contains(&item.id) {
                removed.push(item);
            } else {
                items.push(item);
            }
        }
        let captions = merge_lines(
            base.map(|b| b.captions.clone()).unwrap_or_default(),
            self.applied(),
            |id| Target::Cue(id.clone()),
            |c: &Cue| &c.id,
            |c, t| c.text = t,
            |c| c.start_ms,
        );
        let overlays = merge_lines(
            base.map(|b| b.overlays.clone()).unwrap_or_default(),
            self.applied(),
            |id| Target::Overlay(id.clone()),
            |o: &Overlay| &o.id,
            |o, t| o.text = t,
            |o| o.start_ms,
        );
        let mut voice = base.and_then(|b| b.voice.clone());
        if let Some(text) = self
            .applied()
            .find(|o| o.target == Target::Voice && o.field == Field::Text)
            .and_then(|o| decode::<String>(&o.value))
        {
            match &mut voice {
                Some(v) => v.text = text,
                None => {
                    voice = Some(Voice {
                        text,
                        model_key: None,
                    })
                }
            }
        }
        // A frame of a clip that is no longer live shows no cover; a time past the clip's end
        // (a trim shortened it since) shows its last frame.
        let cover = self
            .applied()
            .find(|o| o.target == Target::Cover && o.field == Field::Cover)
            .and_then(|o| decode::<CoverRef>(&o.value))
            .or_else(|| base.and_then(|b| b.cover.clone()))
            .and_then(|c| match c {
                CoverRef::Frame { item, at_ms } => {
                    let live = items.iter().find(|i| i.id == item)?;
                    Some(CoverRef::Frame {
                        at_ms: at_ms.min(live.length_ms()),
                        item,
                    })
                }
                still => Some(still),
            });
        let duration_ms = match self.kind {
            StudioKind::Video => items.iter().map(|i| u64::from(i.length_ms())).sum(),
            StudioKind::Photo => 0,
        };
        Merged {
            kind: self.kind,
            aspects: base.map(|b| b.aspects.clone()).unwrap_or_default(),
            items,
            removed,
            missing,
            captions,
            overlays,
            voice,
            music: base.and_then(|b| b.music.clone()),
            cover,
            duration_ms,
        }
    }

    /// Every item the merged view places, in output order, removed and missing ones included:
    /// the base's items; `insert`s after their recorded neighbour (else last; one whose id the
    /// base holds stands in its place); each item's overridden fields; the `after`s in override
    /// order.
    fn order(&self) -> Vec<Item> {
        let base = self.base.as_ref();
        let mut order: Vec<Item> = base.map(|b| b.items.clone()).unwrap_or_default();
        for o in self.applied().filter(|o| o.field == Field::Insert) {
            let Target::Item(id) = &o.target else {
                continue;
            };
            let Some(Inserted { mut item, after }) = decode::<Inserted>(&o.value) else {
                continue;
            };
            item.id = id.clone();
            if let Some(at) = order.iter().position(|i| &i.id == id) {
                order[at] = item;
            } else {
                let at = after
                    .and_then(|a| order.iter().position(|i| i.id == a))
                    .map_or(order.len(), |p| p + 1);
                order.insert(at, item);
            }
        }
        for item in order.iter_mut() {
            let target = Target::Item(item.id.clone());
            let field = |f: Field| {
                self.applied()
                    .find(|o| o.target == target && o.field == f)
                    .map(|o| &o.value)
            };
            if let Some(m) = field(Field::Material).and_then(decode::<MaterialValue>) {
                item.material_id = Some(m.material_id);
                item.in_ms = m.in_ms;
                item.out_ms = m.out_ms;
            }
            if let Some(v) = field(Field::InMs).and_then(decode::<u32>) {
                item.in_ms = v;
            }
            if let Some(v) = field(Field::OutMs).and_then(decode::<u32>) {
                item.out_ms = v;
            }
            match field(Field::Pick).and_then(decode::<PickValue>) {
                Some(PickValue::Candidate { candidate }) => item.pick = Some(candidate),
                Some(PickValue::Material { material_id }) => {
                    pick_material(item, material_id, Maker::Person, false)
                }
                None => {}
            }
            for o in self.applied().filter(|o| o.target == target) {
                if let (Field::Frame(a), Some(crop)) = (o.field, decode::<Crop>(&o.value)) {
                    item.frames.insert(a, crop);
                }
            }
        }
        for o in self.applied().filter(|o| o.field == Field::After) {
            let Target::Item(id) = &o.target else {
                continue;
            };
            let Some(after) = decode::<Option<ItemId>>(&o.value) else {
                continue;
            };
            let Some(from) = order.iter().position(|i| &i.id == id) else {
                continue;
            };
            let item = order.remove(from);
            let at = match &after {
                None => Some(0),
                Some(a) => order.iter().position(|i| &i.id == a).map(|p| p + 1),
            };
            order.insert(at.unwrap_or(from), item);
        }
        order
    }

    /// The ids an override's target may name: the base's items, captions and overlays, and the
    /// ones the person's `insert`s hold.
    fn known(&self) -> Known {
        let mut k = Known::default();
        if let Some(b) = &self.base {
            for i in &b.items {
                k.candidates.insert(
                    i.id.clone(),
                    i.candidates.iter().map(|c| c.id.clone()).collect(),
                );
                k.items.insert(i.id.clone());
            }
            k.cues.extend(b.captions.iter().map(|c| c.id.clone()));
            k.overlays.extend(b.overlays.iter().map(|o| o.id.clone()));
        }
        for o in self.overrides.iter().filter(|o| o.field == Field::Insert) {
            match &o.target {
                Target::Item(id) => {
                    if let Some(ins) = decode::<Inserted>(&o.value) {
                        k.candidates.insert(
                            id.clone(),
                            ins.item.candidates.iter().map(|c| c.id.clone()).collect(),
                        );
                    }
                    k.items.insert(id.clone());
                }
                Target::Cue(id) => {
                    k.cues.insert(id.clone());
                }
                Target::Overlay(id) => {
                    k.overlays.insert(id.clone());
                }
                Target::Voice | Target::Cover => {}
            }
        }
        k
    }

    /// Why `o` is in conflict against `known`; `None`: it holds.
    fn cause(&self, o: &Override, known: &Known) -> Option<ConflictCause> {
        if o.field == Field::Insert {
            return None;
        }
        match &o.target {
            // A clip the person removed that a plan dropped too is gone as they wanted: its
            // overrides wait, unshown, for a plan that brings it back.
            Target::Item(_) if self.removed_by_person(&o.target) => None,
            Target::Item(id) if !known.items.contains(id) => Some(ConflictCause::Item),
            Target::Item(id) => match o.field {
                Field::After => decode::<Option<ItemId>>(&o.value)
                    .flatten()
                    .filter(|a| !known.items.contains(a))
                    .map(|_| ConflictCause::Anchor),
                Field::Pick => match decode::<PickValue>(&o.value) {
                    Some(PickValue::Candidate { candidate }) => known
                        .candidates
                        .get(id)
                        .is_none_or(|c| !c.contains(&candidate))
                        .then_some(ConflictCause::Anchor),
                    _ => None,
                },
                _ => None,
            },
            Target::Cue(id) => (!known.cues.contains(id)).then_some(ConflictCause::Cue),
            Target::Overlay(id) => (!known.overlays.contains(id)).then_some(ConflictCause::Overlay),
            Target::Voice => None,
            Target::Cover => match decode::<CoverRef>(&o.value) {
                Some(CoverRef::Frame { item, .. }) if !known.items.contains(&item) => {
                    Some(ConflictCause::Anchor)
                }
                _ => None,
            },
        }
    }

    /// Whether the person removed the item `target`.
    fn removed_by_person(&self, target: &Target) -> bool {
        self.overrides
            .iter()
            .any(|o| &o.target == target && o.field == Field::Removed && o.value == json!(true))
    }

    /// The live clips of the merged view whose range does not hold (§4.7): shorter than
    /// [`MIN_ITEM_MS`], or past their source's known length. A photo has none.
    fn out_of_range(&self, area: &AreaMaterials) -> BTreeSet<ItemId> {
        if self.kind == StudioKind::Photo {
            return BTreeSet::new();
        }
        self.merged(area)
            .items
            .into_iter()
            .filter(|i| {
                i.out_ms < i.in_ms.saturating_add(MIN_ITEM_MS)
                    || i.material_id
                        .is_some_and(|m| self.beyond_source(m, i.out_ms))
            })
            .map(|i| i.id)
            .collect()
    }

    /// Sets every override's state from what the document now holds (§4.4): conflict when its
    /// target or anchor is gone, and a clip's `in_ms`, `out_ms`, `material` or `insert` when the
    /// clip it gives does not hold over the base (`range`), until it holds again. Answers the
    /// ones that turned conflict.
    fn refresh(&mut self, area: &AreaMaterials) -> Vec<(String, ConflictCause)> {
        let was: BTreeMap<String, OverrideState> = self
            .overrides
            .iter()
            .map(|o| (o.id.clone(), o.state))
            .collect();
        let known = self.known();
        let causes: Vec<Option<ConflictCause>> = self
            .overrides
            .iter()
            .map(|o| self.cause(o, &known))
            .collect();
        for (o, cause) in self.overrides.iter_mut().zip(causes) {
            o.state = if cause.is_some() {
                OverrideState::Conflict
            } else {
                OverrideState::Applied
            };
        }
        // Each pass takes at least one more override out of the merged view, so it ends.
        for _ in 0..=self.overrides.len() {
            let bad = self.out_of_range(area);
            let hit: Vec<usize> = self
                .overrides
                .iter()
                .enumerate()
                .filter(|(_, o)| {
                    o.state == OverrideState::Applied
                        && matches!(
                            o.field,
                            Field::InMs | Field::OutMs | Field::Material | Field::Insert
                        )
                        && matches!(&o.target, Target::Item(id) if bad.contains(id))
                })
                .map(|(n, _)| n)
                .collect();
            if hit.is_empty() {
                break;
            }
            for n in hit {
                self.overrides[n].state = OverrideState::Conflict;
            }
        }
        let known = self.known();
        self.overrides
            .iter()
            .filter(|o| {
                o.state == OverrideState::Conflict
                    && was.get(&o.id).is_none_or(|s| *s == OverrideState::Applied)
            })
            .map(|o| (o.id.clone(), self.cause_of(o, &known)))
            .collect()
    }

    /// Closes the proposals whose field nobody locks any more; answers their ids.
    fn supersede(&mut self) -> Vec<String> {
        let (keep, gone): (Vec<Proposal>, Vec<Proposal>) = std::mem::take(&mut self.proposals)
            .into_iter()
            .partition(|p| {
                self.overrides
                    .iter()
                    .any(|o| o.target == p.target && o.field == p.field)
            });
        self.proposals = keep;
        gone.into_iter().map(|p| p.id).collect()
    }

    /// The rules every stored document keeps, whatever wrote it (§4.7): at most
    /// [`MAX_OVERRIDES`] overrides and [`MAX_OPEN_PROPOSALS`] open proposals, no kept unknown
    /// field shadowing a known one, and its canonical JSON within [`MAX_STORED_EDIT_BYTES`]. The
    /// limits a person's kept work may carry the merged view past are
    /// [`EditDocument::measure`]'s, and the clips' ranges are held per write (§4.3, §4.4).
    pub fn validate(&self, _area: &AreaMaterials) -> Result<(), EditRefusal> {
        if self.overrides.len() > MAX_OVERRIDES {
            return Err(invalid("overrides", None, "too_many"));
        }
        if self.proposals.len() > MAX_OPEN_PROPOSALS {
            return Err(conflict(EditConflict::TooManyProposals));
        }
        if self
            .unknown
            .keys()
            .any(|k| EDIT_FIELDS.contains(&k.as_str()))
        {
            return Err(invalid("edit", None, "invalid"));
        }
        if serde_json::to_vec(self).map_or(usize::MAX, |b| b.len()) > MAX_STORED_EDIT_BYTES {
            return Err(invalid("edit", None, "edit_too_large"));
        }
        Ok(())
    }

    /// Where the document stands against the limits of §4.7 that the merged view can be carried
    /// past by the person's kept work (a re-plan never refuses that, D9).
    pub fn measure(&self, area: &AreaMaterials) -> Measure {
        let merged = self.merged(area);
        // A missing clip counts at its length as the merged view places it: what an erasure
        // took is not a later write's.
        let missing: u64 = self
            .order()
            .iter()
            .filter(|i| merged.missing.contains(&i.id))
            .map(|i| u64::from(i.length_ms()))
            .sum();
        Measure {
            items: merged.items.len() + merged.missing.len(),
            duration_ms: match self.kind {
                StudioKind::Video => merged.duration_ms + missing,
                StudioKind::Photo => 0,
            },
            captions: merged.captions.len(),
            overlays: merged.overlays.len(),
            candidates: merged
                .items
                .iter()
                .map(|i| i.candidates.len())
                .max()
                .unwrap_or(0),
            base_bytes: serde_json::to_vec(&self.base).map_or(usize::MAX, |b| b.len()),
            person_bytes: serde_json::to_vec(&self.overrides).map_or(usize::MAX, |b| b.len()),
        }
    }

    /// Refuses a command call (§4.7) that takes a limit past its bound or, where the person's
    /// kept work already did (`before`), further past it.
    fn check_measure(&self, now: &Measure, before: &Measure) -> Result<(), EditRefusal> {
        let over = |now: usize, before: usize, max: usize| now > max && now > before;
        let (max_items, min_items) = match self.kind {
            StudioKind::Video => (MAX_VIDEO_ITEMS, 0),
            StudioKind::Photo => (MAX_PHOTO_ITEMS, 1),
        };
        if over(now.items, before.items, max_items) {
            return Err(invalid("items", None, "too_many"));
        }
        if self.base.is_some() && now.items < min_items && before.items >= min_items {
            return Err(invalid("items", None, "too_few"));
        }
        if self.kind == StudioKind::Video && self.base.is_some() {
            let long = now.duration_ms > MAX_DURATION_MS && now.duration_ms > before.duration_ms;
            if long || (now.duration_ms == 0 && before.duration_ms > 0) {
                return Err(invalid("duration_ms", None, "out_of_range"));
            }
        }
        if over(now.captions, before.captions, MAX_CUES) {
            return Err(invalid("captions", None, "too_many"));
        }
        if over(now.overlays, before.overlays, MAX_OVERLAYS) {
            return Err(invalid("overlays", None, "too_many"));
        }
        if over(now.candidates, before.candidates, MAX_CANDIDATES) {
            return Err(invalid("items.candidates", None, "too_many"));
        }
        if over(now.base_bytes, before.base_bytes, MAX_EDIT_BYTES)
            || over(now.person_bytes, before.person_bytes, MAX_PERSON_BYTES)
        {
            return Err(invalid("edit", None, "edit_too_large"));
        }
        Ok(())
    }

    /// Brings every override's state up to what the document and the area's materials say now
    /// (§4.4): a source's length learned, a material gone, between two commands. A write that is
    /// no command (a render, a source's facts) and every read call it, so the stored states and
    /// the merged view are never stale. Answers the overrides it turned conflict.
    pub fn settle(&mut self, area: &AreaMaterials) -> Vec<(String, ConflictCause)> {
        self.refresh(area)
    }

    /// Takes every text a person or an agent wrote out of the live document, for a person's
    /// erasure (§4.9): the base's labels, licence and music label emptied, its captions',
    /// overlays' and narration's texts replaced by [`REDACTED_TEXT`]; the same in the overrides'
    /// values and snapshots and in the proposals' values and reasons. Ids, times, crops and
    /// materials stay; the document stays valid, its next write a new revision. The log keeps its
    /// own redaction ([`redact_commands`]); ids are the agent's free text and are not touched
    /// (agents are told never to put a name in one).
    pub fn redact(&mut self) {
        fn walk(v: &mut Value) {
            match v {
                Value::Object(map) => {
                    for (k, v) in map.iter_mut() {
                        match (k.as_str(), v.is_string()) {
                            ("text", true) => *v = json!(REDACTED_TEXT),
                            ("label" | "licence", true) => *v = json!(""),
                            _ => walk(v),
                        }
                    }
                }
                Value::Array(items) => items.iter_mut().for_each(walk),
                _ => {}
            }
        }
        if let Some(b) = self.base.as_mut() {
            for i in &mut b.items {
                i.label.clear();
            }
            for c in &mut b.captions {
                c.text = REDACTED_TEXT.into();
            }
            for o in &mut b.overlays {
                o.text = REDACTED_TEXT.into();
            }
            if let Some(v) = b.voice.as_mut() {
                v.text = REDACTED_TEXT.into();
            }
            if let Some(m) = b.music.as_mut() {
                m.label.clear();
                m.licence.clear();
            }
        }
        for o in &mut self.overrides {
            if o.field == Field::Text && o.value.is_string() {
                o.value = json!(REDACTED_TEXT);
            }
            walk(&mut o.value);
            walk(&mut o.snapshot);
        }
        for p in &mut self.proposals {
            if p.field == Field::Text && p.value.is_string() {
                p.value = json!(REDACTED_TEXT);
            }
            walk(&mut p.value);
            p.reason = REDACTED_TEXT.into();
        }
    }

    /// The checks of a material the write introduces at `index` of `field` (§4.7): the area's,
    /// not a proxy, a video or an image (a photo's: an image); within its known duration.
    fn check_material(
        &self,
        area: &AreaMaterials,
        id: MaterialId,
        out_ms: Option<u32>,
        field: &str,
        index: Option<usize>,
    ) -> Result<(), EditRefusal> {
        if self.proxies.values().any(|p| *p == id) {
            return Err(conflict(EditConflict::ProxyNotAnItem { index }));
        }
        let Some(medium) = area.medium(id) else {
            return Err(conflict(EditConflict::MaterialNotInArea { index }));
        };
        match (self.kind, medium) {
            (_, Medium::Other) | (StudioKind::Photo, Medium::Video) => {
                return Err(invalid(field, index, "not_media"));
            }
            _ => {}
        }
        if let (Some(out), Medium::Video) = (out_ms, medium)
            && self.beyond_source(id, out)
        {
            let prefix = field.split('.').next().unwrap_or(field);
            return Err(invalid(
                &format!("{prefix}.out_ms"),
                index,
                "clip_out_of_range",
            ));
        }
        Ok(())
    }

    /// Whether `out_ms` lies past the known duration of the source `id`.
    fn beyond_source(&self, id: MaterialId, out_ms: u32) -> bool {
        self.sources
            .get(&id)
            .and_then(|f| f.duration_ms)
            .is_some_and(|d| u64::from(out_ms) > d)
    }

    /// The checks of one item (§4.7), its fields named under `prefix` (`items` for a plan,
    /// `commands` for a command); `new_material`: the write names its material anew.
    fn check_item(
        &self,
        area: &AreaMaterials,
        item: &Item,
        prefix: &str,
        index: Option<usize>,
        new_material: bool,
    ) -> Result<(), EditRefusal> {
        let at = |f: &str| format!("{prefix}.{f}");
        if !item.id.valid() {
            return Err(invalid(&at("id"), index, "invalid"));
        }
        text_ok(&item.label, MAX_LABEL_CHARS, 0, false, &at("label"), index)?;
        if item.frames.values().any(|c| !c.valid()) {
            return Err(invalid(&at("frames"), index, "invalid"));
        }
        match self.kind {
            StudioKind::Video => {
                let Some(m) = item.material_id else {
                    return Err(invalid(&at("material_id"), index, "required"));
                };
                if !item.candidates.is_empty() || item.pick.is_some() {
                    return Err(invalid(&at("candidates"), index, "not_for_kind"));
                }
                if item.out_ms < item.in_ms.saturating_add(MIN_ITEM_MS) {
                    return Err(invalid(&at("out_ms"), index, "too_short"));
                }
                if new_material {
                    self.check_material(area, m, Some(item.out_ms), &at("material_id"), index)?;
                } else if self.beyond_source(m, item.out_ms) {
                    return Err(invalid(&at("out_ms"), index, "clip_out_of_range"));
                }
            }
            StudioKind::Photo => {
                if item.material_id.is_some() {
                    return Err(invalid(&at("material_id"), index, "not_for_kind"));
                }
                if item.in_ms > item.out_ms {
                    return Err(invalid(&at("out_ms"), index, "invalid"));
                }
                if item.candidates.is_empty() {
                    return Err(invalid(&at("candidates"), index, "too_few"));
                }
                if item.candidates.len() > MAX_CANDIDATES {
                    return Err(invalid(&at("candidates"), index, "too_many"));
                }
                let mut ids = BTreeSet::new();
                for c in &item.candidates {
                    if !c.id.valid() {
                        return Err(invalid(&at("candidates.id"), index, "invalid"));
                    }
                    if !ids.insert(&c.id) {
                        return Err(invalid(&at("candidates.id"), index, "duplicate"));
                    }
                    if new_material {
                        self.check_material(area, c.material_id, None, &at("candidates"), index)?;
                    }
                }
                if item.pick.as_ref().is_some_and(|p| !ids.contains(p)) {
                    return Err(invalid(&at("pick"), index, "unknown"));
                }
            }
        }
        Ok(())
    }

    fn check_cover(
        &self,
        area: &AreaMaterials,
        cover: &CoverRef,
        items: &[Item],
        field: &str,
        index: Option<usize>,
    ) -> Result<(), EditRefusal> {
        if self.kind == StudioKind::Photo {
            return Err(invalid(field, index, "not_for_kind"));
        }
        match cover {
            CoverRef::Frame { item, at_ms } => {
                let Some(i) = items.iter().find(|i| &i.id == item) else {
                    return Err(invalid(field, index, "unknown"));
                };
                if *at_ms > i.length_ms() {
                    return Err(invalid(field, index, "out_of_range"));
                }
            }
            CoverRef::Still { material_id } => {
                if self.proxies.values().any(|p| p == material_id) {
                    return Err(conflict(EditConflict::ProxyNotAnItem { index }));
                }
                match area.medium(*material_id) {
                    None => return Err(conflict(EditConflict::MaterialNotInArea { index })),
                    Some(Medium::Image) => {}
                    Some(_) => return Err(invalid(field, index, "not_media")),
                }
            }
        }
        Ok(())
    }

    fn check_cue(&self, c: &Cue, index: Option<usize>, field: &str) -> Result<(), EditRefusal> {
        if self.kind == StudioKind::Photo {
            return Err(invalid(field, index, "not_for_kind"));
        }
        if !c.id.valid() {
            return Err(invalid(&format!("{field}.id"), index, "invalid"));
        }
        if c.start_ms >= c.end_ms {
            return Err(invalid(&format!("{field}.end_ms"), index, "invalid"));
        }
        text_ok(
            &c.text,
            MAX_CUE_CHARS,
            1,
            true,
            &format!("{field}.text"),
            index,
        )
    }

    fn check_overlay(
        &self,
        o: &Overlay,
        index: Option<usize>,
        field: &str,
    ) -> Result<(), EditRefusal> {
        if !o.id.valid() {
            return Err(invalid(&format!("{field}.id"), index, "invalid"));
        }
        if o.start_ms >= o.end_ms {
            return Err(invalid(&format!("{field}.end_ms"), index, "invalid"));
        }
        if o.aspects.iter().collect::<BTreeSet<_>>().len() != o.aspects.len() {
            return Err(invalid(&format!("{field}.aspects"), index, "duplicate"));
        }
        text_ok(
            &o.text,
            MAX_OVERLAY_CHARS,
            0,
            true,
            &format!("{field}.text"),
            index,
        )
    }

    fn check_voice(&self, v: &Voice, field: &str) -> Result<(), EditRefusal> {
        if self.kind == StudioKind::Photo {
            return Err(invalid(field, None, "not_for_kind"));
        }
        text_ok(
            &v.text,
            MAX_VOICE_CHARS,
            0,
            true,
            &format!("{field}.text"),
            None,
        )?;
        model_key_ok(&v.model_key, &format!("{field}.model_key"))
    }

    /// Every check of a base a plan writes (§4.7).
    fn check_base(&self, area: &AreaMaterials, base: &EditBase) -> Result<(), EditRefusal> {
        if base.aspects.is_empty() {
            return Err(invalid("aspects", None, "too_few"));
        }
        if base.aspects.len() > MAX_ASPECTS {
            return Err(invalid("aspects", None, "too_many"));
        }
        let mut seen = BTreeSet::new();
        for (n, a) in base.aspects.iter().enumerate() {
            if !seen.insert(a) {
                return Err(invalid("aspects", Some(n), "duplicate"));
            }
        }
        let max = match self.kind {
            StudioKind::Video => MAX_VIDEO_ITEMS,
            StudioKind::Photo => MAX_PHOTO_ITEMS,
        };
        if base.items.len() > max {
            return Err(invalid("items", None, "too_many"));
        }
        if self.kind == StudioKind::Photo && base.items.is_empty() {
            return Err(invalid("items", None, "too_few"));
        }
        let mut ids = BTreeSet::new();
        for (n, item) in base.items.iter().enumerate() {
            self.check_item(area, item, "items", Some(n), true)?;
            if !ids.insert(&item.id) {
                return Err(invalid("items.id", Some(n), "duplicate"));
            }
        }
        if self.kind == StudioKind::Video {
            let total: u64 = base.items.iter().map(|i| u64::from(i.length_ms())).sum();
            if !(1..=MAX_DURATION_MS).contains(&total) {
                return Err(invalid("duration_ms", None, "out_of_range"));
            }
        }
        if serde_json::to_vec(base).map_or(usize::MAX, |b| b.len()) > MAX_EDIT_BYTES {
            return Err(invalid("edit", None, "edit_too_large"));
        }
        if base.captions.len() > MAX_CUES {
            return Err(invalid("captions", None, "too_many"));
        }
        let mut ids = BTreeSet::new();
        for (n, c) in base.captions.iter().enumerate() {
            self.check_cue(c, Some(n), "captions")?;
            if !ids.insert(&c.id) {
                return Err(invalid("captions.id", Some(n), "duplicate"));
            }
        }
        if base.overlays.len() > MAX_OVERLAYS {
            return Err(invalid("overlays", None, "too_many"));
        }
        let mut ids = BTreeSet::new();
        for (n, o) in base.overlays.iter().enumerate() {
            self.check_overlay(o, Some(n), "overlays")?;
            if !ids.insert(&o.id) {
                return Err(invalid("overlays.id", Some(n), "duplicate"));
            }
        }
        if let Some(v) = &base.voice {
            self.check_voice(v, "voice")?;
        }
        if let Some(m) = &base.music {
            if self.kind == StudioKind::Photo {
                return Err(invalid("music", None, "not_for_kind"));
            }
            text_ok(
                &m.label,
                MAX_MUSIC_LABEL_CHARS,
                0,
                false,
                "music.label",
                None,
            )?;
            text_ok(
                &m.licence,
                MAX_LICENCE_CHARS,
                0,
                false,
                "music.licence",
                None,
            )?;
            if m.end_ms.is_some_and(|e| e <= m.start_ms) {
                return Err(invalid("music.end_ms", None, "invalid"));
            }
            model_key_ok(&m.model_key, "music.model_key")?;
        }
        if let Some(c) = &base.cover {
            self.check_cover(area, c, &base.items, "cover", None)?;
        }
        Ok(())
    }

    /// Writes a plan (§4.4, `content.edit_plan`): `base` becomes the new base, numbered after
    /// `expected_base` (the base the agent replaces; 0 for the first), and every override is
    /// re-applied over it: one whose target or anchor the new base lacks turns conflict, one
    /// whose target came back holds again. Person overrides made meanwhile never refuse a plan
    /// (D9). The answer lists the conflicts it caused and its values for locked fields.
    pub fn plan(
        &mut self,
        mut base: EditBase,
        expected_base: u32,
        area: &AreaMaterials,
    ) -> Result<Written, EditRefusal> {
        if self.schema > SCHEMA {
            return Err(conflict(EditConflict::SchemaNewer));
        }
        let current = self.base_number();
        if expected_base != current {
            return Err(conflict(EditConflict::BaseChanged {
                base_number: current,
            }));
        }
        if self.plans >= MAX_PLANS {
            return Err(conflict(EditConflict::TooManyPlans));
        }
        base.number = current + 1;
        self.check_base(area, &base)?;
        let before = self.merged(area);
        let mut next = self.clone();
        next.base = Some(base.clone());
        next.plans += 1;
        next.revision += 1;
        let conflicts = next.refresh(area);
        let after = next.merged(area);
        let locked_hits = next.locked_hits(&base, area);
        let superseded = next.supersede();
        // The base was held to every limit; what the person's kept work adds over it never
        // refuses a plan (D9), up to the document's stored size.
        next.validate(area)?;
        let actor = EditActor::Agent {
            connection_id: base.by,
        };
        let at = base.at;
        let written = next.finish(
            &before,
            after,
            actor,
            at,
            vec![Command::Plan {
                base: Box::new(base),
            }],
            conflicts,
            locked_hits,
            superseded,
        );
        *self = next;
        Ok(written)
    }

    /// A plan's values for the fields the person locked that differ from theirs.
    fn locked_hits(&self, base: &EditBase, area: &AreaMaterials) -> Vec<LockedHit> {
        let plain = EditDocument {
            overrides: Vec::new(),
            base: Some(base.clone()),
            ..self.clone()
        }
        .merged(area);
        self.applied()
            .filter(|o| o.field != Field::Insert)
            .filter_map(|o| {
                let agent = plain.value(&o.target, o.field);
                let held = match (&o.target, o.field) {
                    (Target::Item(id), _) => plain.any_item(id).is_some(),
                    (Target::Cue(_) | Target::Overlay(_) | Target::Voice | Target::Cover, _) => {
                        !agent.is_null()
                    }
                };
                (held && agent != o.value).then(|| LockedHit {
                    target: o.target.clone(),
                    field: o.field,
                    base: agent,
                    person: o.value.clone(),
                })
            })
            .collect()
    }

    /// Moves the revision's bookkeeping: the agent's `changed` nodes, and the answer.
    #[allow(clippy::too_many_arguments)]
    fn finish(
        &mut self,
        before: &Merged,
        after: Merged,
        actor: EditActor,
        at: OffsetDateTime,
        commands: Vec<Command>,
        conflicts: Vec<(String, ConflictCause)>,
        locked_hits: Vec<LockedHit>,
        superseded: Vec<String>,
    ) -> Written {
        let (was, now) = (before.node_fingerprints(), after.node_fingerprints());
        let nodes: Vec<NodeKey> = now
            .iter()
            .filter(|(k, v)| was.get(*k) != Some(*v))
            .map(|(k, _)| *k)
            .collect();
        if matches!(actor, EditActor::Agent { .. }) {
            for n in &nodes {
                self.changed.insert(n.key().to_owned(), self.revision);
            }
        }
        let (was, fingerprints) = (before.fingerprints(), after.fingerprints());
        let moved: Vec<String> = was
            .keys()
            .chain(fingerprints.keys())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter(|k| was.get(*k) != fingerprints.get(*k))
            .cloned()
            .collect();
        Written {
            revision: self.revision,
            actor,
            at,
            commands,
            base_number: self.base_number(),
            merged: after,
            fingerprints,
            moved,
            nodes,
            conflicts,
            locked_hits,
            superseded,
        }
    }

    /// Applies one call of commands atomically, as one revision (§4.6, `content.edit_command`):
    /// all of them or none. A person's commands write overrides; an agent's change the base
    /// (a new base number) and are refused on a locked field. `expected_revision` is the
    /// revision the caller read; when the document moved since, each command's `expect` is
    /// checked against the merged view instead, and the call goes through when all still hold
    /// (`CONFLICT edit_changed` otherwise, D9).
    pub fn apply(
        &mut self,
        actor: &EditActor,
        at: OffsetDateTime,
        expected_revision: u64,
        commands: Vec<Command>,
        area: &AreaMaterials,
    ) -> Result<Written, EditRefusal> {
        if commands.is_empty() {
            return Err(invalid("commands", None, "too_few"));
        }
        if commands.len() > MAX_COMMANDS {
            return Err(invalid("commands", None, "too_many"));
        }
        if self.schema > SCHEMA {
            return Err(conflict(EditConflict::SchemaNewer));
        }
        let person = matches!(actor, EditActor::Person { .. });
        if !person && self.base.is_none() {
            return Err(conflict(EditConflict::EditMissing));
        }
        let before = self.merged(area);
        for (n, c) in commands.iter().enumerate() {
            if matches!(c, Command::Plan { .. }) {
                return Err(invalid("commands.op", Some(n), "invalid"));
            }
            if person && c.writes_value() && c.expect().is_none() {
                return Err(invalid("commands.expect", Some(n), "required"));
            }
        }
        if expected_revision != self.revision {
            let holds = commands.iter().all(|c| {
                !c.writes_value()
                    || c.expect()
                        .is_some_and(|e| *e == seen(c, &before, self.kind))
            });
            if !holds {
                return Err(conflict(EditConflict::Changed {
                    revision: self.revision,
                }));
            }
        }
        let mut next = self.clone();
        next.revision += 1;
        // What the area's materials did since the last write (a source's length learned, a
        // material gone) is no command's doing.
        let mut conflicts = next.refresh(area);
        let measured = next.measure(area);
        let broken = next.out_of_range(area);
        let mut superseded = Vec::new();
        for (n, c) in commands.iter().enumerate() {
            match actor {
                EditActor::Person { user_id } => next.person(*user_id, at, n, c, area)?,
                EditActor::Agent { connection_id } => next.agent(*connection_id, at, n, c, area)?,
            }
            let turned = next.refresh(area);
            // A person who drops, keeps, unlocks or restores may leave the changes that leaned on
            // it as shown conflicts to resolve in turn; no other command takes the person's change
            // out of the merged view: an agent's is refused on the field it would break, a
            // person's own names the changes it would break.
            let resolves = matches!(
                c,
                Command::ConflictDrop { .. }
                    | Command::ConflictKeep { .. }
                    | Command::Unlock { .. }
                    | Command::Restore { .. }
            );
            if let Some((id, _)) = turned.first()
                && !(person && resolves)
            {
                let o = next
                    .overrides
                    .iter()
                    .find(|o| &o.id == id)
                    .expect("a turned override is the document's");
                return Err(conflict(match actor {
                    EditActor::Agent { .. } => EditConflict::FieldLocked {
                        target: o.target.clone(),
                        field: o.field,
                        value: o.value.clone(),
                    },
                    EditActor::Person { .. } => EditConflict::WouldConflict {
                        index: n,
                        overrides: turned.iter().map(|(id, _)| id.clone()).collect(),
                    },
                }));
            }
            conflicts.extend(turned);
            superseded.extend(next.supersede());
        }
        if let (EditActor::Agent { connection_id }, Some(b)) = (actor, next.base.as_mut())
            && commands
                .iter()
                .any(|c| !matches!(c, Command::Propose { .. }))
        {
            b.number += 1;
            b.by = *connection_id;
            b.at = at;
        }
        next.validate(area)?;
        // Resolving the person's own conflicts is never held to the growth rule: what comes back
        // is their work (D9).
        let resolving = person
            && commands.iter().all(|c| {
                matches!(
                    c,
                    Command::ConflictDrop { .. }
                        | Command::ConflictKeep { .. }
                        | Command::Unlock { .. }
                        | Command::Restore { .. }
                )
            });
        if !resolving {
            next.check_measure(&next.measure(area), &measured)?;
        }
        // No write makes a clip of the merged view break (one a source's length learned since
        // broke is the next plan's to mend).
        let now_broken = next.out_of_range(area);
        if let Some(n) = next
            .merged(area)
            .items
            .iter()
            .position(|i| now_broken.contains(&i.id) && !broken.contains(&i.id))
        {
            return Err(invalid("items.out_ms", Some(n), "clip_out_of_range"));
        }
        let after = next.merged(area);
        let written = next.finish(
            &before,
            after,
            actor.clone(),
            at,
            commands,
            conflicts,
            Vec::new(),
            superseded,
        );
        *self = next;
        Ok(written)
    }

    /// Writes the person's override of `field` of `target` with `value` (one per target and
    /// field: a new one replaces the old), its snapshot taken once it applies.
    #[allow(clippy::too_many_arguments)]
    fn put(
        &mut self,
        by: UserId,
        at: OffsetDateTime,
        n: usize,
        target: Target,
        field: Field,
        value: Value,
        area: &AreaMaterials,
    ) {
        let on_base = self.base_number();
        self.overrides
            .retain(|o| !(o.target == target && o.field == field));
        // `o{revision}.{n}`; a second override of the same command (a trim of both ends) takes
        // `.1`, and so on: unique, and the same when the log is replayed.
        let first = format!("o{}.{n}", self.revision);
        let mut id = first.clone();
        let mut k = 1;
        while self.overrides.iter().any(|o| o.id == id) {
            id = format!("{first}.{k}");
            k += 1;
        }
        self.overrides.push(Override {
            id,
            target: target.clone(),
            field,
            value,
            snapshot: Value::Null,
            by,
            at,
            on_base,
            state: OverrideState::Applied,
        });
        let snapshot = self.merged(area).snapshot(&target);
        if let Some(o) = self.overrides.last_mut() {
            o.snapshot = snapshot;
        }
    }

    fn drop_override(&mut self, target: &Target, field: Field) -> bool {
        let n = self.overrides.len();
        self.overrides
            .retain(|o| !(&o.target == target && o.field == field));
        n != self.overrides.len()
    }

    /// A person's command: an override (§4.6, the "Person" column).
    fn person(
        &mut self,
        by: UserId,
        at: OffsetDateTime,
        n: usize,
        c: &Command,
        area: &AreaMaterials,
    ) -> Result<(), EditRefusal> {
        let merged = self.merged(area);
        let live = |id: &ItemId| -> Result<Item, EditRefusal> {
            merged
                .item(id)
                .cloned()
                .ok_or_else(|| invalid("commands.item", Some(n), "unknown"))
        };
        let index = Some(n);
        match c {
            Command::Trim {
                item,
                in_ms,
                out_ms,
                ..
            } => {
                self.video_only(n)?;
                let mut changed = live(item)?;
                if in_ms.is_none() && out_ms.is_none() {
                    return Err(invalid("commands", index, "empty"));
                }
                changed.in_ms = in_ms.unwrap_or(changed.in_ms);
                changed.out_ms = out_ms.unwrap_or(changed.out_ms);
                self.check_item(area, &changed, "commands", index, false)?;
                let target = Target::Item(item.clone());
                if let Some(v) = in_ms {
                    self.put(by, at, n, target.clone(), Field::InMs, json!(v), area);
                }
                if let Some(v) = out_ms {
                    self.put(by, at, n, target, Field::OutMs, json!(v), area);
                }
            }
            Command::Move { item, after, .. } => {
                live(item)?;
                if let Some(a) = after {
                    if a == item {
                        return Err(invalid("commands.after", index, "invalid"));
                    }
                    live(a).map_err(|_| invalid("commands.after", index, "unknown"))?;
                }
                let target = Target::Item(item.clone());
                self.put(by, at, n, target, Field::After, to_value(after), area);
            }
            Command::Remove { item, .. } => {
                live(item)?;
                let target = Target::Item(item.clone());
                self.put(by, at, n, target, Field::Removed, json!(true), area);
            }
            Command::Restore { item } => {
                if !self.drop_override(&Target::Item(item.clone()), Field::Removed) {
                    return Err(invalid("commands.item", index, "not_removed"));
                }
            }
            Command::Replace {
                item,
                material_id,
                in_ms,
                out_ms,
                candidate,
                ..
            } => {
                let current = live(item)?;
                let target = Target::Item(item.clone());
                let (field, value) =
                    self.replacement(&current, *material_id, *in_ms, *out_ms, candidate, n, area)?;
                if field == Field::Material {
                    // The trims were of the clip it replaces.
                    self.drop_override(&target, Field::InMs);
                    self.drop_override(&target, Field::OutMs);
                }
                self.put(by, at, n, target, field, value, area);
            }
            Command::CaptionEdit { target, text, .. } => {
                self.check_text_target(&merged, target, text, n)?;
                self.put(by, at, n, target.clone(), Field::Text, json!(text), area);
            }
            Command::FrameSet {
                item, aspect, crop, ..
            } => {
                live(item)?;
                if !crop.valid() {
                    return Err(invalid("commands.crop", index, "invalid"));
                }
                let target = Target::Item(item.clone());
                self.put(
                    by,
                    at,
                    n,
                    target,
                    Field::Frame(*aspect),
                    to_value(crop),
                    area,
                );
            }
            Command::CoverSet { cover, .. } => {
                self.check_cover(area, cover, &merged.items, "commands.cover", index)?;
                self.put(
                    by,
                    at,
                    n,
                    Target::Cover,
                    Field::Cover,
                    to_value(cover),
                    area,
                );
            }
            Command::Lock { target, field, .. } => {
                self.check_field(target, *field, n)?;
                if !field.lockable() {
                    return Err(invalid("commands.field", index, "not_lockable"));
                }
                if self.locked(target, *field).is_none() {
                    let value = merged.value(target, *field);
                    // `after: null` is a place (first), for a live item.
                    let first = match (target, field) {
                        (Target::Item(id), Field::After) => merged.item(id).is_some(),
                        _ => false,
                    };
                    if value.is_null() && !first {
                        return Err(invalid("commands.field", index, "nothing_to_lock"));
                    }
                    self.put(by, at, n, target.clone(), *field, value, area);
                }
            }
            Command::Unlock { target, field } => {
                if !self.drop_override(target, *field) {
                    return Err(invalid("commands.field", index, "not_locked"));
                }
            }
            Command::Propose { .. } => return Err(EditRefusal::Forbidden("agent_required")),
            Command::ProposalAccept { proposal } => {
                let Some(at_p) = self.proposals.iter().position(|p| &p.id == proposal) else {
                    return Err(invalid("commands.proposal", index, "unknown"));
                };
                // Applied as the person's own command of that value, checked as it would be now
                // (the clip, the area, the cover may have moved since the agent proposed it).
                let p = self.proposals.remove(at_p);
                let command = p
                    .as_command()
                    .ok_or_else(|| invalid("commands.proposal", index, "invalid"))?;
                self.person(by, at, n, &command, area)?;
            }
            Command::ProposalDismiss { proposal } => {
                let len = self.proposals.len();
                self.proposals.retain(|p| &p.id != proposal);
                if self.proposals.len() == len {
                    return Err(invalid("commands.proposal", index, "unknown"));
                }
            }
            Command::ConflictKeep { override_id } => self.keep(by, at, n, override_id, area)?,
            Command::ConflictDrop { override_id } => {
                let Some(at_o) = self
                    .overrides
                    .iter()
                    .position(|o| &o.id == override_id && o.state == OverrideState::Conflict)
                else {
                    return Err(invalid("commands.override", index, "not_in_conflict"));
                };
                self.overrides.remove(at_o);
            }
            Command::Plan { .. } => return Err(invalid("commands.op", index, "invalid")),
        }
        Ok(())
    }

    /// `conflict_keep` (§4.4): a lost item, caption or overlay comes back from the snapshot as
    /// an `insert`, at the end; a lost `after` anchor puts the item last; a lost candidate picks
    /// the snapshot's image again. A cover whose item is gone cannot be kept (set another).
    fn keep(
        &mut self,
        by: UserId,
        at: OffsetDateTime,
        n: usize,
        id: &str,
        area: &AreaMaterials,
    ) -> Result<(), EditRefusal> {
        let index = Some(n);
        let known = self.known();
        let Some((o, cause)) = self
            .overrides
            .iter()
            .find(|o| o.id == id && o.state == OverrideState::Conflict)
            .map(|o| (o.clone(), self.cause_of(o, &known)))
        else {
            return Err(invalid("commands.override", index, "not_in_conflict"));
        };
        let refused = || invalid("commands.override", index, "not_keepable");
        match (cause, &o.target) {
            (ConflictCause::Item, Target::Item(_)) => {
                let mut item: Item = decode(&o.snapshot).ok_or_else(refused)?;
                // Kept as it was, but never past its source's known end.
                if !self.fit_to_source(&mut item) {
                    return Err(refused());
                }
                let value = to_value(&Inserted { item, after: None });
                self.put(by, at, n, o.target.clone(), Field::Insert, value, area);
            }
            // A kept clip whose source turned out shorter: kept again, cut at the source's end.
            (ConflictCause::Range, Target::Item(_)) if o.field == Field::Insert => {
                let mut kept: Inserted = decode(&o.value).ok_or_else(refused)?;
                if !self.fit_to_source(&mut kept.item) {
                    return Err(refused());
                }
                self.put(
                    by,
                    at,
                    n,
                    o.target.clone(),
                    Field::Insert,
                    to_value(&kept),
                    area,
                );
            }
            (ConflictCause::Cue, Target::Cue(_)) => {
                let cue: Cue = decode(&o.snapshot).ok_or_else(refused)?;
                self.put(
                    by,
                    at,
                    n,
                    o.target.clone(),
                    Field::Insert,
                    to_value(&cue),
                    area,
                );
            }
            (ConflictCause::Overlay, Target::Overlay(_)) => {
                let overlay: Overlay = decode(&o.snapshot).ok_or_else(refused)?;
                let value = to_value(&overlay);
                self.put(by, at, n, o.target.clone(), Field::Insert, value, area);
            }
            (ConflictCause::Anchor, Target::Item(item)) if o.field == Field::After => {
                let merged = self.merged(area);
                let last = merged.items.iter().rev().find(|i| &i.id != item);
                let value = to_value(&last.map(|i| &i.id));
                self.put(by, at, n, o.target.clone(), Field::After, value, area);
            }
            (ConflictCause::Anchor, Target::Item(_)) if o.field == Field::Pick => {
                let snapshot: Item = decode(&o.snapshot).ok_or_else(refused)?;
                let material_id = snapshot.shows().ok_or_else(refused)?;
                let value = to_value(&PickValue::Material { material_id });
                self.put(by, at, n, o.target.clone(), Field::Pick, value, area);
            }
            _ => return Err(refused()),
        }
        Ok(())
    }

    /// Cuts `item` (a clip) at its source's known end; whether it still lasts [`MIN_ITEM_MS`].
    fn fit_to_source(&self, item: &mut Item) -> bool {
        if let Some(d) = item
            .material_id
            .and_then(|m| self.sources.get(&m))
            .and_then(|f| f.duration_ms)
        {
            item.out_ms = item.out_ms.min(u32::try_from(d).unwrap_or(u32::MAX));
        }
        self.kind == StudioKind::Photo || item.out_ms >= item.in_ms.saturating_add(MIN_ITEM_MS)
    }

    fn video_only(&self, n: usize) -> Result<(), EditRefusal> {
        if self.kind == StudioKind::Video {
            Ok(())
        } else {
            Err(invalid("commands.op", Some(n), "not_for_kind"))
        }
    }

    /// Whether `field` is one of `target` and of the document's kind.
    fn check_field(&self, target: &Target, field: Field, n: usize) -> Result<(), EditRefusal> {
        let for_kind = !matches!(
            (self.kind, field, target),
            (
                StudioKind::Photo,
                Field::InMs | Field::OutMs | Field::Material,
                _
            ) | (
                StudioKind::Photo,
                _,
                Target::Cue(_) | Target::Voice | Target::Cover
            ) | (StudioKind::Video, Field::Pick, _)
        );
        if !field.of(target) || !for_kind {
            return Err(invalid("commands.field", Some(n), "not_for_kind"));
        }
        Ok(())
    }

    fn check_text_target(
        &self,
        merged: &Merged,
        target: &Target,
        text: &str,
        n: usize,
    ) -> Result<(), EditRefusal> {
        let index = Some(n);
        self.check_field(target, Field::Text, n)?;
        let (max, line_feeds, exists) = match target {
            Target::Cue(id) => (
                MAX_CUE_CHARS,
                1,
                merged.captions.iter().any(|c| &c.id == id),
            ),
            Target::Overlay(id) => (
                MAX_OVERLAY_CHARS,
                0,
                merged.overlays.iter().any(|o| &o.id == id),
            ),
            _ => (MAX_VOICE_CHARS, 0, true),
        };
        if !exists {
            return Err(invalid("commands.target", index, "unknown"));
        }
        text_ok(text, max, line_feeds, true, "commands.text", index)
    }

    /// A `replace`'s field and value: a clip's `material` (by default from 0 for the clip's
    /// length, within the source's known duration), or a photo item's `pick`.
    #[allow(clippy::too_many_arguments)]
    fn replacement(
        &self,
        current: &Item,
        material_id: Option<MaterialId>,
        in_ms: Option<u32>,
        out_ms: Option<u32>,
        candidate: &Option<CandidateId>,
        n: usize,
        area: &AreaMaterials,
    ) -> Result<(Field, Value), EditRefusal> {
        let index = Some(n);
        match (self.kind, material_id, candidate) {
            (StudioKind::Video, Some(m), None) => {
                let start = in_ms.unwrap_or(0);
                let mut end = out_ms.unwrap_or(start.saturating_add(current.length_ms()));
                if out_ms.is_none()
                    && let Some(d) = self.sources.get(&m).and_then(|f| f.duration_ms)
                {
                    end = end.min(u32::try_from(d).unwrap_or(u32::MAX));
                }
                let changed = Item {
                    material_id: Some(m),
                    in_ms: start,
                    out_ms: end,
                    ..current.clone()
                };
                self.check_item(area, &changed, "commands", index, true)?;
                Ok((
                    Field::Material,
                    to_value(&MaterialValue {
                        material_id: m,
                        in_ms: start,
                        out_ms: end,
                    }),
                ))
            }
            (StudioKind::Photo, None, Some(c)) if in_ms.is_none() && out_ms.is_none() => {
                if !current.candidates.iter().any(|x| &x.id == c) {
                    return Err(invalid("commands.candidate", index, "unknown"));
                }
                Ok((
                    Field::Pick,
                    to_value(&PickValue::Candidate {
                        candidate: c.clone(),
                    }),
                ))
            }
            (StudioKind::Photo, Some(m), None) if in_ms.is_none() && out_ms.is_none() => {
                self.check_material(area, m, None, "commands.material_id", index)?;
                Ok((
                    Field::Pick,
                    to_value(&PickValue::Material { material_id: m }),
                ))
            }
            _ => Err(invalid("commands", index, "invalid")),
        }
    }

    /// An agent's command: a change of the base (§4.6, the "Agent" column), refused on a field
    /// the person locked.
    fn agent(
        &mut self,
        by: AgentConnectionId,
        at: OffsetDateTime,
        n: usize,
        c: &Command,
        area: &AreaMaterials,
    ) -> Result<(), EditRefusal> {
        let index = Some(n);
        let locked = |doc: &EditDocument, target: &Target, fields: &[Field]| {
            fields.iter().find_map(|f| {
                doc.locked(target, *f).map(|o| {
                    conflict(EditConflict::FieldLocked {
                        target: target.clone(),
                        field: *f,
                        value: o.value.clone(),
                    })
                })
            })
        };
        let at_item = |doc: &EditDocument, id: &ItemId| -> Result<usize, EditRefusal> {
            let target = Target::Item(id.clone());
            if let Some(e) = locked(doc, &target, &[Field::Insert]) {
                return Err(e);
            }
            doc.base
                .as_ref()
                .and_then(|b| b.items.iter().position(|i| &i.id == id))
                .ok_or_else(|| invalid("commands.item", index, "unknown"))
        };
        match c {
            Command::Trim {
                item,
                in_ms,
                out_ms,
                ..
            } => {
                self.video_only(n)?;
                if in_ms.is_none() && out_ms.is_none() {
                    return Err(invalid("commands", index, "empty"));
                }
                let p = at_item(self, item)?;
                let target = Target::Item(item.clone());
                // The person's `material` holds the clip's in and out with its source: a trim of
                // the base under it would change nothing the merged view shows.
                let mut fields = vec![Field::Material];
                if in_ms.is_some() {
                    fields.push(Field::InMs);
                }
                if out_ms.is_some() {
                    fields.push(Field::OutMs);
                }
                if let Some(e) = locked(self, &target, &fields) {
                    return Err(e);
                }
                let mut changed = self.base_items()[p].clone();
                changed.in_ms = in_ms.unwrap_or(changed.in_ms);
                changed.out_ms = out_ms.unwrap_or(changed.out_ms);
                self.check_item(area, &changed, "commands", index, false)?;
                self.base_items()[p] = changed;
            }
            Command::Move { item, after, .. } => {
                let p = at_item(self, item)?;
                if let Some(e) = locked(self, &Target::Item(item.clone()), &[Field::After]) {
                    return Err(e);
                }
                let moving = self.base_items().remove(p);
                let to = match after {
                    None => 0,
                    Some(a) if a == item => {
                        return Err(invalid("commands.after", index, "invalid"));
                    }
                    Some(a) => {
                        self.base_items()
                            .iter()
                            .position(|i| &i.id == a)
                            .ok_or_else(|| invalid("commands.after", index, "unknown"))?
                            + 1
                    }
                };
                self.base_items().insert(to, moving);
            }
            Command::Remove { item, .. } => {
                let p = at_item(self, item)?;
                let target = Target::Item(item.clone());
                if let Some(o) = self.overrides.iter().find(|o| o.target == target) {
                    return Err(conflict(EditConflict::FieldLocked {
                        target,
                        field: o.field,
                        value: o.value.clone(),
                    }));
                }
                self.base_items().remove(p);
            }
            Command::Replace {
                item,
                material_id,
                in_ms,
                out_ms,
                candidate,
                ..
            } => {
                let p = at_item(self, item)?;
                let target = Target::Item(item.clone());
                let fields: &[Field] = match self.kind {
                    StudioKind::Video => &[Field::Material, Field::InMs, Field::OutMs],
                    StudioKind::Photo => &[Field::Pick],
                };
                if let Some(e) = locked(self, &target, fields) {
                    return Err(e);
                }
                let current = self.base_items()[p].clone();
                let (_, value) =
                    self.replacement(&current, *material_id, *in_ms, *out_ms, candidate, n, area)?;
                let slot = &mut self.base_items()[p];
                if let Some(m) = decode::<MaterialValue>(&value) {
                    slot.material_id = Some(m.material_id);
                    slot.in_ms = m.in_ms;
                    slot.out_ms = m.out_ms;
                } else {
                    match decode::<PickValue>(&value) {
                        Some(PickValue::Candidate { candidate }) => slot.pick = Some(candidate),
                        Some(PickValue::Material { material_id }) => {
                            let ai = area.generated.contains(&material_id);
                            pick_material(slot, material_id, Maker::Agent, ai);
                            if slot.candidates.len() > MAX_CANDIDATES {
                                return Err(invalid("items.candidates", index, "too_many"));
                            }
                        }
                        None => {}
                    }
                }
            }
            Command::CaptionEdit { target, text, .. } => {
                let merged = self.merged(area);
                self.check_text_target(&merged, target, text, n)?;
                if let Some(e) = locked(self, target, &[Field::Text, Field::Insert]) {
                    return Err(e);
                }
                let base = self
                    .base
                    .as_mut()
                    .ok_or_else(|| conflict(EditConflict::EditMissing))?;
                match target {
                    Target::Cue(id) => match base.captions.iter_mut().find(|c| &c.id == id) {
                        Some(cue) => cue.text = text.clone(),
                        None => return Err(invalid("commands.target", index, "unknown")),
                    },
                    Target::Overlay(id) => match base.overlays.iter_mut().find(|o| &o.id == id) {
                        Some(o) => o.text = text.clone(),
                        None => return Err(invalid("commands.target", index, "unknown")),
                    },
                    _ => match &mut base.voice {
                        Some(v) => v.text = text.clone(),
                        None => {
                            base.voice = Some(Voice {
                                text: text.clone(),
                                model_key: None,
                            })
                        }
                    },
                }
            }
            Command::FrameSet {
                item, aspect, crop, ..
            } => {
                let p = at_item(self, item)?;
                if !crop.valid() {
                    return Err(invalid("commands.crop", index, "invalid"));
                }
                if let Some(e) = locked(self, &Target::Item(item.clone()), &[Field::Frame(*aspect)])
                {
                    return Err(e);
                }
                self.base_items()[p].frames.insert(*aspect, *crop);
            }
            Command::CoverSet { cover, .. } => {
                let items = self.base_items().clone();
                self.check_cover(area, cover, &items, "commands.cover", index)?;
                if let Some(e) = locked(self, &Target::Cover, &[Field::Cover]) {
                    return Err(e);
                }
                if let Some(b) = self.base.as_mut() {
                    b.cover = Some(cover.clone());
                }
            }
            Command::Propose {
                target,
                field,
                value,
                reason,
            } => self.propose(by, at, n, target, *field, value, reason, area)?,
            Command::Restore { .. }
            | Command::Lock { .. }
            | Command::Unlock { .. }
            | Command::ProposalAccept { .. }
            | Command::ProposalDismiss { .. }
            | Command::ConflictKeep { .. }
            | Command::ConflictDrop { .. } => return Err(EditRefusal::Forbidden("human_required")),
            Command::Plan { .. } => return Err(invalid("commands.op", index, "invalid")),
        }
        Ok(())
    }

    fn base_items(&mut self) -> &mut Vec<Item> {
        &mut self
            .base
            .as_mut()
            .expect("an agent's command runs on a base")
            .items
    }

    /// An agent's proposal (§4.5): for a locked field only, at most [`MAX_OPEN_PROPOSALS`] open,
    /// one per field (a new one replaces the last); its value is checked as the field's.
    #[allow(clippy::too_many_arguments)]
    fn propose(
        &mut self,
        by: AgentConnectionId,
        at: OffsetDateTime,
        n: usize,
        target: &Target,
        field: Field,
        value: &Value,
        reason: &str,
        area: &AreaMaterials,
    ) -> Result<(), EditRefusal> {
        let index = Some(n);
        self.check_field(target, field, n)?;
        if !field.lockable() || self.locked(target, field).is_none() {
            return Err(conflict(EditConflict::FieldNotLocked {
                target: target.clone(),
                field,
            }));
        }
        text_ok(reason, MAX_REASON_CHARS, 0, true, "commands.reason", index)?;
        self.check_value(target, field, value, n, area)?;
        self.proposals
            .retain(|p| !(&p.target == target && p.field == field));
        if self.proposals.len() >= MAX_OPEN_PROPOSALS {
            return Err(conflict(EditConflict::TooManyProposals));
        }
        self.proposals.push(Proposal {
            id: format!("p{}.{n}", self.revision),
            target: target.clone(),
            field,
            value: value.clone(),
            reason: reason.to_owned(),
            by,
            at,
        });
        Ok(())
    }

    /// Whether `value` is one `field` of `target` may hold.
    fn check_value(
        &self,
        target: &Target,
        field: Field,
        value: &Value,
        n: usize,
        area: &AreaMaterials,
    ) -> Result<(), EditRefusal> {
        let index = Some(n);
        let bad = || invalid("commands.value", index, "invalid");
        let merged = self.merged(area);
        let item = match target {
            Target::Item(id) => merged.any_item(id).cloned(),
            _ => None,
        };
        match field {
            Field::InMs | Field::OutMs => {
                let v: u32 = decode(value).ok_or_else(bad)?;
                let mut changed = item.ok_or_else(bad)?;
                if field == Field::InMs {
                    changed.in_ms = v;
                } else {
                    changed.out_ms = v;
                }
                self.check_item(area, &changed, "commands", index, false)
            }
            Field::After => {
                let after: Option<ItemId> = decode(value).ok_or_else(bad)?;
                match after {
                    Some(a) if merged.item(&a).is_none() => Err(bad()),
                    _ => Ok(()),
                }
            }
            Field::Material => {
                let m: MaterialValue = decode(value).ok_or_else(bad)?;
                let changed = Item {
                    material_id: Some(m.material_id),
                    in_ms: m.in_ms,
                    out_ms: m.out_ms,
                    ..item.ok_or_else(bad)?
                };
                self.check_item(area, &changed, "commands", index, true)
            }
            Field::Pick => match decode::<PickValue>(value).ok_or_else(bad)? {
                PickValue::Candidate { candidate } => item
                    .filter(|i| i.candidates.iter().any(|c| c.id == candidate))
                    .map(|_| ())
                    .ok_or_else(bad),
                PickValue::Material { material_id } => {
                    self.check_material(area, material_id, None, "commands.value", index)
                }
            },
            Field::Frame(_) => {
                let crop: Crop = decode(value).ok_or_else(bad)?;
                if crop.valid() { Ok(()) } else { Err(bad()) }
            }
            Field::Text => {
                let text: String = decode(value).ok_or_else(bad)?;
                self.check_text_target(&merged, target, &text, n)
            }
            Field::Cover => {
                let cover: CoverRef = decode(value).ok_or_else(bad)?;
                self.check_cover(area, &cover, &merged.items, "commands.value", index)
            }
            Field::Removed | Field::Insert => Err(bad()),
        }
    }
}

/// What the merged view's `expect` of `c` compares with (see [`Command`]).
fn seen(c: &Command, merged: &Merged, kind: StudioKind) -> Value {
    let item = |id: &ItemId| Target::Item(id.clone());
    match c {
        Command::Trim { item: id, .. } => match merged.any_item(id) {
            Some(i) => json!({ "in_ms": i.in_ms, "out_ms": i.out_ms }),
            None => Value::Null,
        },
        Command::Move { item: id, .. } => merged.value(&item(id), Field::After),
        Command::Remove { item: id, .. } => merged.value(&item(id), Field::Removed),
        Command::Replace { item: id, .. } => match kind {
            StudioKind::Video => merged.value(&item(id), Field::Material),
            StudioKind::Photo => merged.value(&item(id), Field::Pick),
        },
        Command::CaptionEdit { target, .. } => merged.value(target, Field::Text),
        Command::FrameSet {
            item: id, aspect, ..
        } => merged.value(&item(id), Field::Frame(*aspect)),
        Command::CoverSet { .. } => merged.value(&Target::Cover, Field::Cover),
        Command::Lock { target, field, .. } => merged.value(target, *field),
        _ => Value::Null,
    }
}

/// Picks `material` on `item`: its candidate showing it, or a new one of `by`: the person's own
/// (`person`, kind `person`), or a material of the area the agent picked (`agent`, kind
/// `generated` when it is AI-generated, `ai`, else `original`), never labelled the person's.
fn pick_material(item: &mut Item, material: MaterialId, by: Maker, ai: bool) {
    if let Some(c) = item.candidates.iter().find(|c| c.material_id == material) {
        item.pick = Some(c.id.clone());
        return;
    }
    let (stem, kind) = match (by, ai) {
        (Maker::Person, _) => ("person", CandidateKind::Person),
        (Maker::Agent, true) => ("agent", CandidateKind::Generated),
        (Maker::Agent, false) => ("agent", CandidateKind::Original),
    };
    let mut id = ItemId::new(stem);
    let mut n = 2;
    while item.candidates.iter().any(|c| c.id == id) {
        id = ItemId(format!("{stem}{n}"));
        n += 1;
    }
    item.candidates.push(Candidate {
        id: id.clone(),
        material_id: material,
        kind,
        run_id: None,
    });
    item.pick = Some(id);
}

/// The base's lines (captions or overlays) with the person's inserts (of ids the base lacks)
/// and texts over them, ordered by start (ties as they were).
fn merge_lines<'a, T: Clone + serde::de::DeserializeOwned>(
    mut lines: Vec<T>,
    overrides: impl Iterator<Item = &'a Override>,
    target: impl Fn(&ItemId) -> Target,
    id: impl Fn(&T) -> &ItemId,
    set_text: impl Fn(&mut T, String),
    start: impl Fn(&T) -> u32,
) -> Vec<T> {
    let overrides: Vec<&Override> = overrides.collect();
    for o in overrides.iter().filter(|o| o.field == Field::Insert) {
        if let Some(line) = decode::<T>(&o.value)
            && o.target == target(id(&line))
            && !lines.iter().any(|l| id(l) == id(&line))
        {
            lines.push(line);
        }
    }
    for line in lines.iter_mut() {
        let t = target(id(line));
        if let Some(text) = overrides
            .iter()
            .find(|o| o.target == t && o.field == Field::Text)
            .and_then(|o| decode::<String>(&o.value))
        {
            set_text(line, text);
        }
    }
    lines.sort_by_key(|l| start(l));
    lines
}

/// The ids the base and the person's inserts hold ([`EditDocument::known`]).
#[derive(Default)]
struct Known {
    items: BTreeSet<ItemId>,
    candidates: BTreeMap<ItemId, BTreeSet<CandidateId>>,
    cues: BTreeSet<CueId>,
    overlays: BTreeSet<CueId>,
}
