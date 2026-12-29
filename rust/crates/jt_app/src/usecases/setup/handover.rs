//! What a business takes along when it leaves, or wants a copy of: its posts with their results,
//! its knowledge cards and reports as plain text, the welcome form, the Studio's ledger, and every
//! file of the materials library, in ZIP files any computer opens.
//!
//! The package is made while it is downloaded and never held whole or stored: an entry is the
//! file's own bytes (`STORED`; photos and videos do not shrink), its checksum follows it. A
//! library may be larger than one download survives, so it comes in parts of about
//! `PART_BYTES`; the first holds all the texts.

use std::collections::{BTreeSet, VecDeque};
use std::fmt::Write as _;
use std::sync::Arc;

use async_trait::async_trait;
use jt_studio::FileId;
use jt_tenancy::WorkspaceId;
use serde::Serialize;
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};

use super::{intake, record, runs_it};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::files::{ByteSource, FileStore};
use crate::usecases::results::{facts, reviews};
use crate::usecases::studio::views::{
    StudioLedgerExportInput, StudioLedgerQuery, csv_cell, ledger_export,
};
use crate::usecases::{Deps, invalid};

/// How many bytes of files one part holds. A ZIP without the 64-bit extension ends at 4 GB.
const PART_BYTES: u64 = 1_500_000_000;
/// The most files of one part: a plain ZIP counts to 65,535.
const PART_FILES: usize = 5_000;
/// The most reports in the package.
const MAX_REPORTS: u32 = 200;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HandoverPart {
    pub part: usize,
    pub files: usize,
    pub bytes: u64,
}

/// What the package holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HandoverOut {
    pub posts: usize,
    pub cards: usize,
    pub reports: usize,
    pub files: usize,
    pub bytes: u64,
    /// The downloads it comes in; one at least.
    pub parts: Vec<HandoverPart>,
}

/// One part, ready to be sent.
pub struct HandoverFile {
    pub filename: String,
    pub bytes: Box<dyn ByteSource>,
}

/// A file of the library and its name in the package.
struct LibraryFile {
    id: FileId,
    name: String,
    size: u64,
    at: OffsetDateTime,
}

/// `name` as a file may be called anywhere: letters, digits, spaces and `.-_()`.
fn safe(name: &str) -> String {
    let out: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " .-_()".contains(c) {
                c
            } else {
                '-'
            }
        })
        .take(100)
        .collect();
    let out = out.trim_matches(['.', ' ']).to_owned();
    if out.is_empty() { "dosya".into() } else { out }
}

/// `name`, or `name (2)` where the package already has one.
fn unique(names: &mut BTreeSet<String>, name: String) -> String {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && e.len() <= 5 => (s.to_owned(), format!(".{e}")),
        _ => (name.clone(), String::new()),
    };
    let mut out = name;
    let mut n = 1;
    while !names.insert(out.to_lowercase()) {
        n += 1;
        out = format!("{stem} ({n}){ext}");
    }
    out
}

async fn library(r: &mut dyn TenantRepos) -> Result<Vec<LibraryFile>, AppError> {
    let mut names = BTreeSet::new();
    let mut out = Vec::new();
    for m in r.studio_materials().list_materials().await? {
        if m.erased_at.is_some() {
            continue;
        }
        let Some(file) = r.studio().get_file(m.file_id).await? else {
            continue;
        };
        // One file larger than a ZIP can count is left for the library's own download.
        if file.deleted_at.is_some() || file.size_bytes >= u64::from(u32::MAX) / 2 {
            continue;
        }
        out.push(LibraryFile {
            id: file.id,
            name: unique(&mut names, format!("files/{}", safe(&file.filename))),
            size: file.size_bytes,
            at: file.created_at,
        });
    }
    Ok(out)
}

fn split(files: Vec<LibraryFile>) -> Vec<Vec<LibraryFile>> {
    let mut parts = vec![Vec::new()];
    let mut held = 0;
    for f in files {
        let last = parts.last_mut().filter(|p: &&mut Vec<LibraryFile>| {
            p.is_empty() || (held + f.size <= PART_BYTES && p.len() < PART_FILES)
        });
        match last {
            Some(p) => {
                held += f.size;
                p.push(f);
            }
            None => {
                held = f.size;
                parts.push(vec![f]);
            }
        }
    }
    parts
}

/// `workspace.handover`: what the package holds and in how many downloads. A person who runs the
/// workspace asks.
pub async fn handover(d: &Deps, ctx: &Ctx) -> Result<HandoverOut, AppError> {
    runs_it(ctx)?;
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    let posts = r.studio().list_publications().await?.len();
    let cards = r
        .knowledge()
        .cards()
        .await?
        .iter()
        .filter(|c| c.is_live() && !c.body.trim().is_empty())
        .count();
    let reports = r.results().reviews(MAX_REPORTS).await?.len();
    let parts: Vec<HandoverPart> = split(library(r.as_mut()).await?)
        .iter()
        .enumerate()
        .map(|(n, p)| HandoverPart {
            part: n + 1,
            files: p.len(),
            bytes: p.iter().map(|f| f.size).sum(),
        })
        .collect();
    Ok(HandoverOut {
        posts,
        cards,
        reports,
        files: parts.iter().map(|p| p.files).sum(),
        bytes: parts.iter().map(|p| p.bytes).sum(),
        parts,
    })
}

/// `workspace.handover_file`: part `part` (from 1) of the package, made as it is read.
pub async fn handover_file(d: &Deps, ctx: &Ctx, part: usize) -> Result<HandoverFile, AppError> {
    runs_it(ctx)?;
    let mut entries = VecDeque::new();
    let (slug, count) = {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        let workspace = r.workspace().get().await?;
        let parts = split(library(r.as_mut()).await?);
        let count = parts.len();
        let files = parts
            .into_iter()
            .nth(part.wrapping_sub(1))
            .ok_or_else(|| invalid("part", "no such part"))?;
        if part == 1 {
            for (name, text) in texts(r.as_mut(), ctx).await? {
                entries.push_back(Entry {
                    name,
                    at: ctx.now,
                    body: Body::Text(text),
                });
            }
        }
        entries.extend(files.into_iter().map(|f| Entry {
            name: f.name,
            at: f.at,
            body: Body::File(f.id),
        }));
        record(
            r.as_mut(),
            ctx,
            "workspace.handover_taken",
            json!({ "part": part, "of": count }),
        )
        .await?;
        r.commit().await?;
        (workspace.slug, count)
    };
    let all = StudioLedgerExportInput {
        filter: StudioLedgerQuery {
            hypothesis_id: None,
            lane: None,
            from: OffsetDateTime::UNIX_EPOCH,
            until: ctx.now + Duration::seconds(1),
            before: None,
            limit: 200,
        },
    };
    // The ledger is the Studio's to show; without it in reach the rest is still handed over.
    if part == 1
        && let Ok(l) = ledger_export(d, ctx, all).await
    {
        entries.push_front(Entry {
            name: "ledger.csv".into(),
            at: ctx.now,
            body: Body::Text(format!("\u{feff}{}", l.content)),
        });
    }
    let day = ctx.now.date();
    let filename = if count == 1 {
        format!("{slug}-handover-{day}.zip")
    } else {
        format!("{slug}-handover-{day}-{part}-{count}.zip")
    };
    Ok(HandoverFile {
        filename,
        bytes: Box::new(Zip::new(d.files.clone(), ctx.workspace_id, entries)),
    })
}

/// The package's texts, each with its name.
async fn texts(r: &mut dyn TenantRepos, ctx: &Ctx) -> Result<Vec<(String, String)>, AppError> {
    let mut out = Vec::new();
    let cell = |v: Option<String>| csv_cell(&v.unwrap_or_default());
    let n = |v: Option<i64>| v.map(|n| n.to_string());

    // The posts, oldest first, with the last numbers read of each.
    let published = r.studio().list_publications().await?;
    if let Some(first) = published.iter().map(|p| p.published_at).min() {
        let rows = facts::posts_between(r, first, ctx.now + Duration::seconds(1)).await?;
        let mut csv = String::from(
            "\u{feff}date,channel,format,title,address,reach,engagement,comments,saves,shares\r\n",
        );
        let mut sorted: Vec<_> = published.iter().collect();
        sorted.sort_by_key(|p| p.published_at);
        for p in sorted {
            let row = rows.iter().find(|x| x.source == format!("post:{}", p.id.0));
            let view = row.and_then(|x| x.post.as_ref());
            let cells = [
                cell(Some(p.published_at.date().to_string())),
                cell(view.map(|v| v.channel.clone())),
                cell(view.and_then(|v| v.format.clone())),
                cell(row.map(|x| x.label.clone())),
                cell(p.url.as_ref().map(ToString::to_string)),
                cell(n(row.and_then(|x| x.reach))),
                cell(n(row.and_then(|x| x.engagements))),
                cell(n(row.and_then(|x| x.comments))),
                cell(n(row.and_then(|x| x.saves))),
                cell(n(row.and_then(|x| x.shares))),
            ];
            csv.push_str(&cells.join(","));
            csv.push_str("\r\n");
        }
        out.push(("posts.csv".into(), csv));
    }

    let mut names = BTreeSet::new();
    for c in r.knowledge().cards().await? {
        if c.is_live() && !c.body.trim().is_empty() {
            let name = unique(&mut names, format!("knowledge-base/{}.md", safe(&c.title)));
            out.push((name, format!("# {}\n\n{}\n", c.title, c.body)));
        }
    }
    for row in r.results().reviews(MAX_REPORTS).await? {
        let name = unique(
            &mut names,
            format!(
                "reports/{} {}.md",
                row.to,
                safe(reviews::kind(&row.kind).map_or(&row.kind, |k| k.name))
            ),
        );
        out.push((name, report(&row)));
    }
    if let Some(i) = r.workspace().setup().await?.intake {
        let mut text = format!("# Introduction form\n\n{}, {}\n", i.name, i.at.date());
        for (key, heading) in intake::QUESTIONS {
            if let Some(answer) = i.answers.get(*key) {
                let _ = write!(text, "\n## {heading}\n\n{answer}\n");
            }
        }
        out.push(("introduction-form.md".into(), text));
    }
    Ok(out)
}

/// A review as text: its headings and what was written under each.
fn report(row: &crate::ports::results::ReviewRow) -> String {
    let kind = reviews::kind(&row.kind);
    let mut text = format!(
        "# {}\n\n{} - {}\n",
        kind.map_or(row.kind.as_str(), |k| k.name),
        row.from,
        row.to
    );
    for s in kind.map_or(&[][..], |k| k.sections) {
        let words = &row.words[s.key];
        let said = match words {
            Value::String(t) => t.clone(),
            Value::Array(rows) => rows
                .iter()
                .filter_map(|x| x["text"].as_str())
                .map(|t| format!("- {t}"))
                .collect::<Vec<_>>()
                .join("\n"),
            _ => continue,
        };
        if !said.is_empty() {
            let _ = write!(text, "\n## {}\n\n{said}\n", s.title);
        }
    }
    text
}

// ---------------------------------------------------------------------------------------------
// The ZIP
// ---------------------------------------------------------------------------------------------

enum Body {
    Text(String),
    File(FileId),
}

struct Entry {
    name: String,
    at: OffsetDateTime,
    body: Body,
}

/// An entry already written, for the directory at the end.
struct Written {
    name: String,
    stamp: (u16, u16),
    crc: u32,
    size: u32,
    offset: u32,
}

/// The entry being written.
struct Open {
    written: Written,
    crc: crc32fast::Hasher,
    size: u64,
    bytes: Box<dyn ByteSource>,
}

/// A ZIP made while it is read (APPNOTE 6.3.10): stored entries, the names in UTF-8, each
/// entry's checksum and size after its bytes.
struct Zip {
    files: Arc<dyn FileStore>,
    ws: WorkspaceId,
    left: VecDeque<Entry>,
    open: Option<Open>,
    written: Vec<Written>,
    at: u64,
    done: bool,
}

/// Bit 3: sizes and checksum follow the bytes. Bit 11: the name is UTF-8.
const FLAGS: u16 = 1 << 3 | 1 << 11;
const VERSION: u16 = 20;

struct Once(Option<Vec<u8>>);

#[async_trait]
impl ByteSource for Once {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, AppError> {
        Ok(self.0.take())
    }
}

/// The time and the day as MS-DOS wrote them.
fn dos(at: OffsetDateTime) -> (u16, u16) {
    let year = u16::try_from(at.year().clamp(1980, 2107) - 1980).unwrap_or(0);
    (
        u16::from(at.hour()) << 11 | u16::from(at.minute()) << 5 | u16::from(at.second() / 2),
        year << 9 | u16::from(u8::from(at.month())) << 5 | u16::from(at.day()),
    )
}

fn too_large() -> AppError {
    AppError::internal("the package outgrew its format")
}

impl Zip {
    fn new(files: Arc<dyn FileStore>, ws: WorkspaceId, left: VecDeque<Entry>) -> Self {
        Self {
            files,
            ws,
            left,
            open: None,
            written: Vec::new(),
            at: 0,
            done: false,
        }
    }

    /// Begins the next entry whose bytes can be read: a file gone meanwhile is left out rather
    /// than ending the whole download.
    async fn begin(&mut self) -> Result<Option<Vec<u8>>, AppError> {
        while let Some(e) = self.left.pop_front() {
            let bytes: Box<dyn ByteSource> = match e.body {
                Body::Text(t) => Box::new(Once(Some(t.into_bytes()))),
                Body::File(id) => match self.files.read_stream(self.ws, id).await {
                    Ok(f) => f.bytes,
                    Err(_) => continue,
                },
            };
            let stamp = dos(e.at);
            let mut b = b"PK\x03\x04".to_vec();
            for v in [VERSION, FLAGS, 0, stamp.0, stamp.1] {
                b.extend(v.to_le_bytes());
            }
            b.extend([0; 12]);
            b.extend(
                u16::try_from(e.name.len())
                    .map_err(|_| too_large())?
                    .to_le_bytes(),
            );
            b.extend(0u16.to_le_bytes());
            b.extend(e.name.as_bytes());
            self.open = Some(Open {
                written: Written {
                    name: e.name,
                    stamp,
                    crc: 0,
                    size: 0,
                    offset: u32::try_from(self.at).map_err(|_| too_large())?,
                },
                crc: crc32fast::Hasher::new(),
                size: 0,
                bytes,
            });
            return Ok(Some(b));
        }
        Ok(None)
    }

    fn end_entry(&mut self, open: Open) -> Result<Vec<u8>, AppError> {
        let mut w = open.written;
        w.crc = open.crc.finalize();
        w.size = u32::try_from(open.size).map_err(|_| too_large())?;
        let mut b = b"PK\x07\x08".to_vec();
        for v in [w.crc, w.size, w.size] {
            b.extend(v.to_le_bytes());
        }
        self.written.push(w);
        Ok(b)
    }

    fn directory(&self) -> Result<Vec<u8>, AppError> {
        let mut b = Vec::new();
        for w in &self.written {
            b.extend(b"PK\x01\x02");
            for v in [VERSION, VERSION, FLAGS, 0, w.stamp.0, w.stamp.1] {
                b.extend(v.to_le_bytes());
            }
            for v in [w.crc, w.size, w.size] {
                b.extend(v.to_le_bytes());
            }
            b.extend(
                u16::try_from(w.name.len())
                    .map_err(|_| too_large())?
                    .to_le_bytes(),
            );
            // No extra field, no comment, the first disk, no attributes.
            b.extend([0; 12]);
            b.extend(w.offset.to_le_bytes());
            b.extend(w.name.as_bytes());
        }
        let size = u32::try_from(b.len()).map_err(|_| too_large())?;
        let count = u16::try_from(self.written.len()).map_err(|_| too_large())?;
        let start = u32::try_from(self.at).map_err(|_| too_large())?;
        b.extend(b"PK\x05\x06");
        b.extend([0; 4]);
        b.extend(count.to_le_bytes());
        b.extend(count.to_le_bytes());
        b.extend(size.to_le_bytes());
        b.extend(start.to_le_bytes());
        b.extend([0; 2]);
        Ok(b)
    }
}

#[async_trait]
impl ByteSource for Zip {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, AppError> {
        if self.done {
            return Ok(None);
        }
        let chunk = if let Some(mut open) = self.open.take() {
            match open.bytes.next_chunk().await? {
                Some(chunk) => {
                    open.crc.update(&chunk);
                    open.size += chunk.len() as u64;
                    self.open = Some(open);
                    chunk
                }
                None => self.end_entry(open)?,
            }
        } else if let Some(head) = self.begin().await? {
            head
        } else {
            self.done = true;
            self.directory()?
        };
        self.at += chunk.len() as u64;
        Ok(Some(chunk))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_safe_and_there_is_one_of_each() {
        assert_eq!(safe("../a/b:c.jpg"), "-a-b-c.jpg");
        assert_eq!(safe("..."), "dosya");
        let mut names = BTreeSet::new();
        assert_eq!(unique(&mut names, "a.jpg".into()), "a.jpg");
        assert_eq!(unique(&mut names, "A.jpg".into()), "A (2).jpg");
        assert_eq!(unique(&mut names, "a.jpg".into()), "a (3).jpg");
    }

    #[test]
    fn a_large_library_comes_in_parts() {
        let file = |size| LibraryFile {
            id: FileId(uuid::Uuid::nil()),
            name: String::new(),
            size,
            at: OffsetDateTime::UNIX_EPOCH,
        };
        assert_eq!(split(Vec::new()).len(), 1);
        let parts = split(vec![
            file(1_000_000_000),
            file(400_000_000),
            file(200_000_000),
            file(1),
        ]);
        assert_eq!(parts.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2]);
    }
}
