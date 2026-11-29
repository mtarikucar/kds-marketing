# İçerik üretim stüdyosu — design

Date: 2026-11-29. Status: design for review; the owner's decisions **P1–P10** (given with the task,
restated in §1.1) are binding; every point they left open is decided here and listed in §16
(**D1–D48**). Base: `origin/design/jeeta-refinement` at `e3db95ef`, schema 57. Builds on: the
materials library (`2026-11-03-studio-materials-design.md`, "spec 2026-11-03", its D-numbers cited
as **M-D***n*), the content module (`2026-11-10-uc-modul-ve-panel-iskeleti-design.md`, "design
2026-11-10", the 14 steps of its §6.2), the olay root (`2026-11-18-icerik-olay-koku-design.md`,
**O1–O17**), Paylaşımlar (`2026-11-19-paylasimlar-ve-bilgi-bankasi-design.md`, "design 2026-11-19",
its D-numbers cited as **K-D***n*), composed posts (`docs/operations/composed-posts.md`) and the
agent wake (`usecases/wake.rs`). Visual reference: the owner's mockups `Hat.dc.html` (the pipeline
canvas, the primary view), `Main.dc.html` (a video step's detail), `Fotograf.dc.html` (a photo
step's detail), `KimNeYapar.dc.html` (who does what). Component and licence research: the owner's
report "Jeeta içerik stüdyosu hazır repolar" (its server-side rendering and server-side model calls
are rejected by P1 and not used). Open PR #454 (photo reels rendered on the server) is out of scope
and nothing here builds on it. Every fact about today's code is checked at `e3db95ef`; Appendix A
lists them with their places, and anything not checked is marked *(assumption)*.

## 0. In one page

- The studio is **a view of one production (a content area) inside Paylaşımlar**:
  `/posts?studio={area_id}` draws the production as a pipeline canvas (nodes, edges, pan/zoom,
  one branch per output format, the generation models as small sub-nodes under the stage that uses
  them). A node opens its detail in a side panel (a bottom sheet on a phone).
- **Nothing runs on the server.** Jeeta keeps the records and gives tools; the agent analyses
  footage, edits, renders with its own ffmpeg and calls its own models, then reports through MCP
  (P1). The server computes every node's status and refuses out-of-order moves by name (P10).
- **The 14 steps stay as they are.** A new *node layer* maps the studio's stages onto the steps,
  the area's sources, a new **edit document** and the package's versions and posts (§2). Every
  existing production opens in the studio with the nodes its data supports.
- **The edit document** (`studio_edits`, one per production) is Jeeta's: integer milliseconds,
  stable item ids, per-format framing, captions, overlays, a voice text and a music marker. The
  agent writes base revisions; the person's hand changes are overrides keyed by item and field,
  locked against the agent, re-applied over every new base; an override that lost its target is a
  visible conflict, never dropped. One command list serves the panel and agents (§4).
- **Renders** are uploaded by the agent per (edit revision, format) and stored as compositions
  (the existing `Material::composition` record), so every cascade of composed posts applies to
  them; a change of the merged document makes the affected renders stale and wakes the agent. The
  browser previews the merged clip list from the sources at once (§5). File serving gains Range
  for a new `preview` purpose (§5.6).
- **Three ways at every node** (P3): leave it; say it ("Ne değişsin?" is `content.area_redo` with a
  `node`, the one standing-request record of the content); do it by hand (edit commands, a step's
  text, or one's own file through `content.files_add`). Hand work is locked. **Otomatik / Ben
  yöneteyim** per production: in the second the server ends the agent's claim after each node and
  the person's approval wakes it (§7).
- **Provenance** (`studio_runs`): per node who did it, with which tool or model, the declared cost,
  inputs, outputs, revision; a total per production (§8). Declared costs do not feed Bütçe (D27).
- **Models** are declared by agents in a small registry (`studio_models`), not as capabilities;
  the person picks a default per job kind for the workspace and may override it for a production;
  the agent reads the effective choice (§9).
- Five PRs (§15): store; agent surface; preview and files; person surface; panel. Three deploys.

## 1. Owner's decisions, goals, non-goals, words

### 1.1 Binding decisions (P1–P10, owner, 2026-11-28/29)

| # | Decision (abridged) |
|---|---|
| P1 | Jeeta keeps the record and gives tools; agents do the work in their own environment through MCP: footage analysis, editing decisions, rendering (ffmpeg), every generation-model call. No ffmpeg and no generation provider call on the server; provider keys never stored in or seen by Jeeta. The server template compositor (`studio.post_render`) stays as it is. |
| P2 | The studio lives inside Paylaşımlar; its primary view of one production is an n8n-style canvas (nodes, edges, pan/zoom, one branch per output format, models as sub-nodes). A node's detail opens in a side panel: preview, clip list or candidates, the agent's suggestion, "Ne değişsin?", upload-your-own, approve, "Nasıl üretildi". |
| P3 | Automatic by default; the person may step in at any step: leave it, say it (wakes the agent at once), do it by hand. Hand work is kept, locked; the agent may only propose. Per production "Otomatik / Ben yöneteyim": in the second the agent stops after each step and waits. |
| P4 | Formats 9:16, 16:9, 1:1, 4:5, several per production. Photo content (single image, carousel, story) too, with a shorter pipeline. |
| P5 | The person sees how each piece was produced: per step who, with which model or tool, the declared cost, inputs and outputs, revision; a total per production. Costs are what the agent declares. |
| P6 | Generation models are connected on the agent side; the agent declares them; the person chooses the default per job kind for the workspace and may override it per production; the agent reads the effective choice. A new model needs no Jeeta release. |
| P7 | No tab bars, no big forms, very little text; a step opens in place with its actions; work the person starts begins at once (wake), and a wait says for what and until when; nothing unrelated to the business. Mobile works (the canvas pans; the detail is a sheet). |
| P8 | H.264 output is fine; it is produced on the agent side. |
| P9 | Existing behaviour is preserved: olay root, production line and step outputs, post approval gate, face/name share permission, brake, quiet hours and caps, composite rules, AI flags, TikTok posting screen, auto-reply. Existing productions open in the studio. Extend the step/area/version model: no second pipeline, no second way to do the same job. |
| P10 | Decisions move from the agent's prompt into the server: `work.pending` lists studio work precisely, tools refuse out-of-order moves with a named reason, tool descriptions teach the flow. |

### 1.2 Goals

| # | Goal | Measured by |
|---|---|---|
| G1 | One production reads as one canvas whose every node says what it is, who did it and what it waits for. | `content.studio_graph` gives every node a status and a reason computed by the server (§3); the panel has no status logic. |
| G2 | A person's hand change is never lost. | Overrides survive every agent plan; a vanished target is a conflict that blocks delivery until the person decides (§4.4, D42). |
| G3 | A change the person makes or asks for starts work at once. | Every person write that gives the agent work records a wake in its transaction (§10.4). |
| G4 | The agent cannot skip what the server knows. | Named refusals for every out-of-order move (§10.3); `work.pending` carries the next node (§10.2). |
| G5 | Every existing production opens. | Legacy productions build a graph from their steps, versions and posts (§2.3); journey test (§14.2). |
| G6 | The server renders and generates nothing. | No new dependency on ffmpeg or a model SDK in any crate; archtest (§14.4). |

### 1.3 Non-goals

- No full editor (NLE): manual editing is the clip list: reorder, trim head and tail, remove,
  restore, replace, caption text (owner). No keyframes, transitions, speed or audio mixing by hand.
- No change to how a post is approved, scheduled, sent, measured or learned; the publish nodes
  show the existing post rows with their existing actions.
- No audio files stored in Jeeta in this work (voice and music live in the agent's renders, D15).
- No platform cover parameters, no YouTube publisher, no source files above 200 MB (§15.4).
- No new permission and no new module (D39, D40).

### 1.4 Words

The owner reads only the left column (design 2026-11-19 G6 and its render test stay in force).

| Owner (panel) | Internal |
|---|---|
| Stüdyo | the studio view of a production area |
| Adım | a node of the studio graph (a stage over one or more of the 14 steps) |
| Ham çekim / Fotoğraflar | the area's sources (`ProductionProject::sources`), captures and pending files |
| Kurgu | the edit document's items (clips) |
| Biçim, Dikey 9:16, Yatay 16:9, Kare 1:1, Dikey 4:5 | aspect (`Aspect`) |
| Biçimler | the `versions` nodes, one per aspect |
| Paylaşım | a planned post, or a version waiting for one (as on the table) |
| Aday | a photo item's candidate |
| Öneri | an agent's proposal against a locked field |
| Model | a declared generation model |
| (never shown) | node, override, base, revision, fingerprint, composition, run, package, sürüm |

"Sürüm" stays forbidden on these pages (design 2026-11-19 §8.5): the mockup's "Sürümler" reads
`Biçimler`, "Kurgu sürüm 3" reads `Kurgu · 3. kez` (D35).

## 2. The pipeline on the existing records

### 2.1 Video (`kind = video`)

| Node id | Panel label | Existing records it reads | New records | Complete when |
|---|---|---|---|---|
| `source` | Ham çekim | `sources`, `requests` (captures), `pending_files` of the area; the materials' `created_by` | — | at least one source, no open capture, `pending_files` empty; `skipped` when the area has no source and no capture (a text-only request) |
| `idea` | Fikir | steps 1–6 (`AreaStep`) | `AreaStep.text`, `.edited`, `.proposal` (§7.3) | step 6 reported in the current attempt, or set by the person |
| `script` | Senaryo | steps 7–8 | same | step 8 |
| `material` | Malzeme | step 9 (`material_ids`), the area's materials | runs (`node = material`) | step 9 |
| `edit` | Kurgu | step 10 (its note and output) | edit document items and framing; runs | a done run of `edit` at or after the agent's last change of the edit fields, the document has at least one live item and no open conflict |
| `voice` | Ses ve altyazı | — | edit document `captions`, `voice`, `music`; runs | a done or skipped run of `voice` at or after the agent's last change of those fields |
| `cover` | Kapak | — | edit document `cover`; runs; a `cover` still | a done or skipped run of `cover` at or after the agent's last change of `cover` |
| `versions:{aspect}` | Dikey 9:16 … | steps 11–14 (their notes; step 12's text is shown here) | the render of the aspect (§5) | a fresh render of the aspect (the agent's or the person's) |
| `publish:{aspect}` (before delivery), `publish:{row_id}` (after) | Paylaşım / the account | the current package's versions, their slots, approvals, attempts, publications, measurements (`content.posts` rows, design 2026-11-19 §3.2) | — | the post row's own status (§3.3) |
| `model:{node}:{job_kind}` | the model's label | — | runs and the effective choice (§9.5) | never "complete"; a sub-node only |

Steps 1–14 keep their numbers, meanings, limits and the report rule "a report of step *n*
replaces *n* and drops every later step" (O9), with one change: a step a person set or edited is
locked and is never dropped (D21, §7.3). The voice and cover nodes have no step of their own:
step 10 ("Düzenleme ve tasarım") spans the three post-production nodes, and each of them completes
by the agent's run record for it (D1). Edges: `source → idea → script → material → edit → voice →
cover`, then `cover → versions:{a}` for each aspect *a*, then `versions:{a} → publish:*` of that
aspect; each model sub-node has a dashed edge to its stage.

### 2.2 Photo (`kind = photo`)

| Node id | Label | Existing records | New | Complete when |
|---|---|---|---|---|
| `source` | Fotoğraflar | as video | — | as video |
| `idea` | Fikir | steps 1–6 | as video | step 6 |
| `material` | Malzeme | step 9 | runs | step 9 |
| `image` | Görsel | steps 10–11 | edit document items (candidates, pick, per-aspect crop); runs | a done run of `image` at or after the agent's last change of the items, every item has a pick |
| `text` | Metin | steps 7, 8 and 12 (12's `text` is the caption) | as video | step 12 |
| `versions:{aspect}` | Kare 1:1 … | steps 13–14 | the stills of the aspect (one per item) | a fresh still of every live item for the aspect |
| `publish:*`, `model:*` | as video | as video | as video | as video |

Edges: `source → idea → material → image → text → versions:{a} → publish:*`. Steps 7–8 are reported
before step 9 by the workflow; in a photo production they are the caption's early drafts and show
in the `text` node's history, which completes at step 12. A single image, a carousel (2–10 items)
and a story (one 9:16 item) are the same pipeline; the item count and the formats differ.

### 2.3 Existing productions

An area with no studio record and no edit document is **legacy** (`StudioGraph.legacy = true`).
Its kind is inferred (§2.4); its graph has the nodes whose data exists: `source`, the step nodes
with their reports, `edit` (video) or `image` (photo) with step 10's output and materials only (no
clip list), one `versions:{format}` branch per distinct `PostFormat` of the current package's
versions (keyed by format, since its aspects are unknown), and the publish nodes of its post rows.
`voice` and `cover` are absent. "Ne değişsin?" (a node-scoped redo), approval and the publish
actions work on a legacy production; the edit commands answer `CONFLICT edit_missing` until an
agent writes the first plan, after which the production is a studio production.

**Composed productions** (PR 4): a production with a studio record and no edit document is the
normal case for this product's photo posts. The agent reports `kind` and `aspects` at step 3,
composes the slides with `studio.post_render` as before, records its work with `run_record` at
`image` (tool `jeeta.studio.post_render`), and delivers the composed images without writing a
plan (a base would make the delivery demand stills). Its nodes read as a legacy production's do:
a document node (`edit`, `voice`, `cover`, `image`) completes by step 10's report or by a done run
of the node (a skipped one for `voice` and `cover`; no revision is asked); a format's branch
completes by its last step's report (14) or by the delivery, and shows the current package's
versions of a format the aspect takes (the composed materials); its line is the run's summary,
else the step's output. So `next` reaches `deliver`, and a delivered composed production reads
done on every node, nothing stale, nothing waiting.

### 2.4 Kind and formats

- **Kind**, first that holds: the person's (`AreaHints.kind`, `content.studio_set`); the agent's
  (`AreaStudio.kind`, given with step 3, §10.1); inferred: `video` when a hint format is `reel` or
  `tiktok_video` or a source is a video, `photo` when every source is an image or a hint format is
  `feed_post`, `carousel` or `story` with image sources; otherwise `undecided`, drawn as `source →
  idea → ?` where `?` is a node `waiting` with the reason `kind_undecided` (D45).
- **Aspects** (`Aspect`: `9x16`, `16x9`, `1x1`, `4x5`; panel `Dikey 9:16`, `Yatay 16:9`, `Kare 1:1`,
  `Dikey 4:5`): the person's (`AreaHints.aspects`) when set, else the agent's: its plan's (the
  base's) once it wrote one, else those given with step 3 (`AreaStudio.aspects`); one to four,
  distinct. A person's choice is the agent's to follow: a plan or step 3 report naming others keeps
  the person's and answers `locked: ["aspects"]`; so does a step 3 naming others than the plan's.
- **Format and aspect** (checked at delivery, D43): `story`, `reel`, `tiktok_video` take `9x16`;
  `feed_post` and `carousel` take `1x1`, `4x5`, `16x9`. Where an aspect has no connected account that
  publishes a format it fits (`jt_studio::supported_formats`), its publish node is `blocked`
  (`no_account_for_aspect`); YouTube has no publisher today, so a 16:9 video goes out only on a
  Facebook Page or LinkedIn (`media_types_ok`), D44.

### 2.5 Node ids

`source`, `idea`, `script`, `material`, `edit`, `voice`, `cover`, `image`, `text`,
`versions:{aspect}` (legacy: `versions:{format}`), `publish:{aspect}` before a package, then
`publish:{row_id}` with the post row's id (`slot:{uuid}` or `version:{uuid}`, design 2026-11-19 §3.2),
`model:{node}:{job_kind}`. They are the node ids of every route, tool and address. A request,
approval or run names a node id; the server refuses one the production's graph has not
(`VALIDATION node_unknown`).

## 3. Node status: the server's rules

### 3.1 What the graph read gives per node

```rust
pub struct StudioNode {
    pub id: String,                    // §2.5
    pub key: NodeKey,                  // source | idea | script | material | edit | voice | cover | image | text | versions | publish | model
    pub aspect: Option<Aspect>,
    pub column: u8,                    // logical grid (§11.3); the panel only places
    pub lane: i8,                      // half-steps: 0 the main line, ±1 … the branches; a model sub-node its stage's lane + 2
    pub status: NodeStatus,            // §3.2
    pub why: Option<Why>,              // {code, facts, until: Option<OffsetDateTime>} for waiting, blocked, person_turn, stale
    pub by: Vec<Who>,                  // who made its current output: {kind: agent|person|system, name}
    pub locked: bool,                  // the current output holds a person's hand work
    pub approved: Option<ApprovalOut>, // {by_name, at}
    pub line: Option<String>,          // its one-line output (a step's output, a run's summary), the maker's words
    pub counts: Option<NodeCounts>,    // {items, candidates, duration_ms, sources}
    pub cost: Vec<Money>,              // declared, per currency (§8.3)
    pub actions: NodeActions,          // §3.6: only what this viewer may do now, with the preconditions each carries
    pub row_id: Option<String>,        // publish nodes after delivery: the post row the existing panel opens
}
pub enum NodeStatus { DoneAgent, DonePerson, PersonTurn, AgentWorking, Waiting, Stale, Blocked, Skipped }
```

### 3.2 Status, first rule that holds

| # | Status | Pill (tr) | When |
|---|---|---|---|
| 1 | `blocked` | `Takıldı` | something only a person can clear stops it and it is not a decision of this node: `delivery_held` (three refusals), `no_agent` (no active key takes the `content` need), `files_analysing` / `files_permission` / `files_quality` (§3.4.4 of design 2026-11-19, on `source` and on a node's own upload), `no_account_for_aspect` (publish), the publish row's blocking waits (`no_account`, `account_unavailable`, `account_paused`, `media`, `material_removed`, `failed`), `braked` (publish nodes, `Durduruldu`) |
| 2 | `person_turn` | `Sıra sende` | the person decides here: a guided gate (§7.5: the node is complete, unapproved, in `guided` mode), an open edit conflict on its fields (`edit_conflict`), an open capture request (`capture`, `source`), a publish row waiting for approval or the TikTok screen or a person's time (`approval`, `posting_screen`, `pick_time`) |
| 3 | `stale` | `Güncel değil` | its output exists and an input changed since (§3.4): a render whose fingerprint is not the aspect's current one; a node whose recorded basis differs from an upstream node's current fingerprint |
| 4 | `agent_working` | `Ajan çalışıyor` | the area's claim is live and either a `running` run of this node is under two hours old, or the agent's current step lies in this node's span (for step 10, the first of `edit`, `voice`, `cover` that is not complete) |
| 5 | `done_person` | `Sen yaptın · kilitli` / `Sen düzelttin · kilitli` | complete and its current output holds the person's hand work (a set or edited step, an override on its fields, the person's own file, the person's pick) |
| 6 | `done_agent` | `Ajan · bitti` | complete, the agent's |
| 7 | `skipped` | `Gerek yok` | the agent recorded a `skipped` run for it (voice, cover), or `source` with nothing in it |
| 8 | `waiting` | `Bekliyor` | not complete and nobody is on it (§3.5) |

An open **proposal** on a locked field is not a status: the node keeps its status and shows the
proposal box (D42: a proposal blocks nothing).

### 3.3 Publish nodes

Before the first package: one `publish:{aspect}` per aspect, listing the postable accounts
(`schedule::postable`) whose platform publishes a format of that aspect, each with
`requires_human_approval` from the effective post gate (design 2026-11-19 §3.10.1); status
`waiting` (`why: previous`), or `blocked` with `no_account_for_aspect`. After it: one node per
version of the current package (and per earlier published post, as the table keeps them, O11),
each the `content.posts` row of that version or slot: its status maps `failed`→`blocked`,
`waiting_you`→`person_turn` (or `blocked` for the codes in rule 1), `paused`→`blocked` (`braked`),
`scheduling`, `scheduled`, `revising`, `preparing`→`waiting`, `published`, `tiktok_draft`→`done_agent`
with the row's pill words. The node's panel is the existing post panel (`DetailPanel` over
`content.post_get`), so Onayla, TikTok ekranında onayla, Zaman seç, İptal and the failed post's
actions stay exactly where and what they are (P9).

### 3.4 Fingerprints, basis and staleness

- **Fingerprint** of a node: the first 16 hex digits of SHA-256 over the canonical JSON of its
  current output: a step node's reports in its span (`step`, `at`, `output`, `text`,
  `material_ids`, `edited`); `source` the sorted source ids; `edit` the merged items with their
  framing (labels left out: they are not rendered); `voice` the merged captions, overlays, voice
  and music; `cover` the merged cover; `image` the merged items' picks and crops (and the
  overlays); `versions:{a}` the render (or stills) material ids of *a*.
- **Basis**: when a node completes (the agent's completing write, or the person's hand change),
  the server records in `AreaStudio.nodes[id].basis` the current fingerprints of every node before it
  in the pipeline. A node is **stale** while some upstream fingerprint differs from its basis.
  Legacy nodes have no basis and are never stale. A node whose output is only the person's own
  files (an own cover for every format, an own cut or every still of a branch, §7.4) is never
  stale and is done whatever the document did since: those files are always fresh, `next` passes
  them by and the delivery takes them; the agent cannot replace them (`render_locked`), so they are
  never its work. The person sees what changed upstream on the node that changed.
- **Render freshness** is exact (§5.3): a render is fresh while its fingerprint equals the merged
  document's current fingerprint for its aspect. Delivery refuses a stale render (§10.3); the
  other staleness is advice: the agent redoes the node, or confirms it with a `done` run whose
  summary says why it still fits, which re-records the basis (§10.2).

### 3.5 Why a node waits, and until when

`why.code` for `waiting`, in order: `previous` (`{Adım} bitince başlar.`), `kind_undecided`
(`Ajan biçimi seçince devamı görünür.`), `starts_at` (`{gün ay saat} başlar.`, the area's start),
`agent_now` (`Ajan şimdi başlıyor.`: the area needs an agent, a key takes `content` and has a usable
wake address), `agent_settle` (`Ajan {saat} çağrılır.`: a pending wake, `until` = its send time,
`WaitingFor::Settle` or the rate limits), `agent_next` (`Ajan bir sonraki çalışmasında başlar
({saat}).`: no wake address, `until` = the next expected check-in, `wake::interval_of`),
`agent_late` (`Ajan {saat} bekleniyordu, gecikti.`, with `Şimdi çalıştır` → `agents.wake_now`),
`awaits_person_elsewhere` (`{Adım} adımı senin onayını bekliyor.`: a guided gate before it). Every
`until` comes from `agents.wakes` and the area's own times; nothing is guessed.

### 3.6 Actions a node offers

| Action | On | Precondition carried | Permission |
|---|---|---|---|
| `ask` ("Ne değişsin?") | every node but `publish:*` and `model:*` | `package_revision` | `content.manage`, a person |
| `upload` (own result) | `source`, `material`, `image`, `cover`, `versions:{a}` (video: "Kendi kurgumu yükle") | — | `materials.work` and `content.manage`, owner or manager (`library::decider`) |
| `approve` | a node that waits for the person (a guided completion, locked or not), and a complete node whose output is not the person's and not approved yet; never `source` or a skipped node | the node's fingerprint | `content.manage`, a person |
| `edit_text` | step nodes (`idea`, `script`, `text`): the step's `output` and `text` | the step's `at` | `content.manage`, a person |
| `commands` | `edit`, `voice`, `cover`, `image` (the edit document) | `edit_id`, `expected_revision`, field values (§4.7) | `content.manage`, a person |
| `model` | `model:*` | area `revision` | `content.manage`, a person |
| the post row's `actions` | `publish:{row_id}` | as design 2026-11-19 §3.2.3 | as there |

## 4. The edit document ("kurgu belgesi")

### 4.1 One document per production

`studio_edits` holds one document per area (`unique (workspace_id, project_id)`), created by the
first write that needs it: the agent's first `content.edit_plan`, or a person's own photo for the
`image` node (§6.3). It outlives redos, attempts and packages, so a person's hand work survives a
"Düzenleme iste" of the whole content (P3, D5). An archived area's document is read-only
(`CONFLICT area_archived`).

### 4.2 Shape

All times are **integer milliseconds** (D4): `in_ms`, `out_ms` are positions in the source;
`start_ms`, `end_ms`, `at_ms` positions in the output timeline. Crops are permille of the source
frame (0–1000). The document is stored whole in `data` (JSON) with its revision mirrored in a
column, as areas are (0031).

```rust
pub struct EditDocument {
    pub schema: u8,                          // 1
    pub kind: StudioKind,                    // video | photo
    pub base: Option<EditBase>,              // the agent's latest base; None before the first plan
    pub overrides: Vec<Override>,            // the person's layer (§4.3), oldest first
    pub proposals: Vec<Proposal>,            // §4.5
    pub renders: BTreeMap<String, RenderRef>,// "9x16" (cut) | "9x16:{item}" (still) | "cover:9x16" → {material_id, edit_revision, fingerprint, by: agent|person}
    pub proxies: BTreeMap<MaterialId, MaterialId>, // source → its preview proxy (§5.5)
    pub sources: BTreeMap<MaterialId, SourceFacts>, // {duration_ms?, width?, height?}, read once from the file's head (§5.4)
    pub changed: BTreeMap<String, u64>,      // per node id: the revision of the agent's last change of its fields
    pub plans: u32,                          // how many plans it took (≤ 200, §4.7); base.number also counts agent commands
    pub revision: u64,                       // every command moves it
    #[serde(flatten)] pub unknown: BTreeMap<String, Value>,
}
pub struct EditBase {
    pub number: u32,                         // 1, 2, …: plans and agent commands move it
    pub by: AgentConnectionId, pub at: OffsetDateTime, pub run_id: Option<Uuid>,
    pub aspects: Vec<Aspect>,                // the agent's (the person's in hints win, §2.4)
    pub items: Vec<Item>,                    // in output order
    pub captions: Vec<Cue>,                  // video
    pub overlays: Vec<Overlay>,
    pub voice: Option<Voice>,                // {text ≤ 5000, model_key?}: the narration's words; the audio is in the render
    pub music: Option<Music>,                // {label ≤ 80, start_ms, end_ms?, source: library|generated|none, licence ≤ 200, model_key?}: a marker
    pub cover: Option<CoverRef>,             // {item, at_ms} (a frame of an item) | {material_id} (a still)
}
pub struct Item {
    pub id: ItemId,                          // [a-z0-9_-]{1,32}, the agent's, stable for the same shot (§4.8)
    pub material_id: Option<MaterialId>,     // video: the clip's source; photo: none (the pick names it)
    pub in_ms: u32, pub out_ms: u32,         // video (an image item: 0 and its display length)
    pub label: String,                       // ≤ 80, what the panel's clip row says ("Açılış: masa")
    pub frames: BTreeMap<Aspect, Crop>,      // {x, y, w, h} permille, w and h ≥ 50
    pub candidates: Vec<Candidate>,          // photo: {id, material_id, kind: original|corrected|generated|person, run_id?}, ≤ 8
    pub pick: Option<CandidateId>,           // photo
}
pub struct Cue { pub id: CueId, pub start_ms: u32, pub end_ms: u32, pub text: String }          // ≤ 200 chars, at most one line break
pub struct Overlay { pub id: CueId, pub start_ms: u32, pub end_ms: u32, pub text: String,     // ≤ 120
                     pub place: Place /* top | center | bottom */, pub aspects: Vec<Aspect> /* empty: all */ }
```

### 4.3 Two layers and the merged view

- **Base** (the agent's): replaced whole by `content.edit_plan`, changed in place by the agent's
  commands (§4.6); every change moves `base.number`.
- **Overrides** (the person's): `{id, target, field, value, snapshot, by: UserId, at, on_base,
  state: applied | conflict}`; `target` is `{item}`, `{cue}`, `{overlay}`, `{voice}`, `{cover}`;
  `field` is one of `in_ms`, `out_ms`, `after` (position: the item it follows, `null` first),
  `removed`, `material` (`{material_id, in_ms, out_ms}`, video), `pick` (photo), `frame.{aspect}`,
  `text` (cue, overlay, voice), `cover`, `insert` (a whole item kept from a conflict, §4.4).
  `snapshot` is the target as the merged view had it when the override was made. One override
  per (target, field): a new one replaces the old. Every override is a **lock**: the agent cannot
  change that field (§4.6). On the wire a target is `{"kind": "item", "id": "c2"}` (`cue`,
  `overlay`; `{"kind": "voice"}`, `{"kind": "cover"}`) and a field its key (`frame.9x16`); an
  override's id is `o{revision}.{n}` (the revision that made it, its command's place in the call;
  a trim of both ends writes `o{revision}.{n}` and `o{revision}.{n}.1`), so a replayed log gives
  the same document. `removed` and `insert` are written by their own
  commands and cannot be locked or proposed.
- **Merged view**, deterministic: start from `base.items` in order; add `insert` overrides after
  their recorded neighbour (else last; an `insert` whose id the base also holds stands in that
  item's place); apply `material`, `in_ms`, `out_ms`, `pick`, `frame.*`; apply `after` in override
  order; set the `removed` aside (listed, in order, for `restore`); apply cue, overlay and voice
  `text`; apply `cover` (a frame of a clip that is not live shows no cover; a time past its clip's
  end, a trim having shortened it since, shows the clip's last frame). An item whose material is
  erased is dropped from the merged view and listed under `missing`. A person's `replace` of a
  clip's source drops that clip's `in_ms` and `out_ms` overrides (they were of the clip it
  replaces). Every live clip of the merged view holds: at least 100 ms, inside its source's known
  length (§4.4 says what happens when a write would break that).
  The merged view, its duration and one fingerprint per aspect (§5.3) are recomputed on every write
  and stored with the revision's log row (§4.9).

### 4.4 Re-plans and conflicts

A plan replaces the base; the overrides are re-applied. An override whose target is not in the new
base (an item, cue or overlay id gone) or whose `after` anchor is gone turns `conflict`: it is shown
under `conflicts` with its snapshot, ignored by the merged view, and never dropped by the server.
So does a clip's `in_ms`, `out_ms`, `material` or `insert` whose clip no longer holds over the new
base (shorter than 100 ms, or past its source's known length: cause `range`); a source's length
learned after the person's change does the same, on the next write or read (every read and every
write of the document settles the overrides' states first, `EditDocument::settle`: a render's or
a head's bookkeeping, `studio_get`, and PR 4's graph and node reads through `studio::load`). A clip
the person removed that the new base drops too is no conflict: it is gone as they wanted, and its
overrides wait, unshown, for a base that brings it back (removed again); `restore` ends that wait,
the waiting overrides then shown as conflicts to drop. An agent's command is never the cause: one
that would break the person's change is refused `field_locked` on the person's field it would
break. A person's own command that would break another of their changes is refused `CONFLICT
override_would_conflict {index, overrides}` naming them (it happens: the person put a clip on a
source whose length was unknown; once learned shorter, that replacement is a `range` conflict and
the clip shows its base; a trim of the base clip, valid as it shows, would bring the replacement
back out of range), except a resolution (`conflict_drop`,
`conflict_keep`, `unlock`, `restore`): what leaned on what it drops or unlocks becomes a shown
conflict to resolve in turn (dropping a kept clip leaves its trims, crops and the clips placed
after it as conflicts).
The `edit` (or `voice`, `image`) node is `person_turn` (`edit_conflict`) and **delivery is refused
while any conflict is open** (`CONFLICT edit_conflict_open`, D42): the person decides with
`conflict_keep` (the item comes back as an `insert` override, the cue as an inserted cue, the
position at the end, a clip cut at its source's known end; a kept clip in a `range` conflict
(its source learned shorter) is kept again, cut at the source's end; a lost candidate picks the
snapshot's image again; a cover whose clip is gone, a trim or source in a `range` conflict, or a
clip whose source ends before its in, cannot be kept, `VALIDATION not_keepable`: the person drops
it or sets another) or
`conflict_drop`. A conflict whose target a later plan brings back holds again by itself. A conflict also counts as a wait on the content's row in
Paylaşımlar (§10.6). The plan's answer lists the conflicts it caused and `locked_hits`: the base
values it gave for locked fields, with the person's value, so the agent sees what it cannot change.

### 4.5 Proposals

The agent may propose a value for a **locked** field only (`propose {target, field, value,
reason}`, reason ≤ 240 characters; on an unlocked field `CONFLICT field_not_locked`: change it
instead). At most 20 open proposals per document (`CONFLICT too_many_proposals`). The person
applies it (`proposal_accept`: the override takes the proposal's value, still the person's and
locked; it is applied as the person's own command of that value would be now, with every check of
that command, so a clip the person trimmed since, a material that left the area or a cover time
past a shortened clip refuses it) or leaves it (`proposal_dismiss`). A proposal whose override is unlocked or dropped closes
as `superseded`. One open proposal per (target, field): a new one replaces it. Only open proposals
stay in the document (`p{revision}.{n}`); how each closed is the log's (§4.9). A step's locked
text has its own proposal slot (§7.3).

### 4.6 The command list

One input, `content.edit_command {edit_id, expected_revision, claim_token?, request_key?,
commands: [Command] (1–20)}`, applied atomically as one revision, from the panel
(`POST /api/content/edits/{edit_id}/commands`) and from agents (`jeeta.content.edit_command`). The
actor decides the layer (D7): a **person's** command writes an override (a lock); an **agent's**
changes the base (a new `base.number`) and is refused on a locked field.

| `op` | Input | Person | Agent |
|---|---|---|---|
| `trim` | `item`, `in_ms?`, `out_ms?` | overrides `in_ms` / `out_ms` | base |
| `move` | `item`, `after: item \| null` | overrides `after` | base order |
| `remove` | `item` | override `removed` | base removal |
| `restore` | `item` | deletes its `removed` override | `FORBIDDEN human_required` |
| `replace` | `item`, `material_id`, `in_ms?`, `out_ms?` (video); `item`, `candidate` or `material_id` (photo pick) | overrides `material` / `pick` | base |
| `caption_edit` | `target` (a cue, an overlay or the voice), `text` | overrides `text` | base |
| `frame_set` | `item`, `aspect`, `crop` | overrides `frame.{aspect}` | base |
| `cover_set` | `{item, at_ms}` or `{material_id}` | overrides `cover` | base |
| `lock` | `target`, `field`, `expect` | an override with the merged value | `FORBIDDEN human_required` |
| `unlock` | `target`, `field` | deletes the override: the base value returns | `FORBIDDEN human_required` |
| `propose` | `target`, `field`, `value`, `reason` | `FORBIDDEN agent_required` | a proposal (§4.5) |
| `proposal_accept`, `proposal_dismiss` | `proposal` | closes it | `FORBIDDEN human_required` |
| `conflict_keep`, `conflict_drop` | `override` | resolves it | `FORBIDDEN human_required` |

An agent's command needs the area's live claim (`claim_token`, as `content.area_progress`); a
person's needs none (a person may edit while the agent works). An agent's `remove` of a clip the
person changed (any override on it) is refused `field_locked`; an agent's command on an item only
the person's `insert` holds is refused `field_locked` (`insert`); an agent's `trim` of a clip whose
source the person replaced is refused `field_locked` (`material`: the person's source holds the
clip's in and out). An agent's photo `replace` with a `material_id` no candidate shows adds the
candidate `agent` (`agent2`, …) of kind `generated` when the material is AI-generated, else
`original`, never one labelled the person's. A call
that only proposes moves
no base number. Every command call appends one row
to `studio_edit_log` and one ledger entry `content.edit.changed {edit_id, revision, actor kind,
ops: [op], targets}` (no texts). The person's hand change also records the node's approval and
basis (§3.4, §7.6) and, on a delivered production, stands a redo (§7.7).

### 4.7 Validation, limits, concurrency

- Limits: items ≤ 200 (video) or 1–10 (photo); candidates ≤ 8 per item; cues ≤ 1000; overlays ≤ 30;
  overrides ≤ 500; open proposals ≤ 20; aspects 1–4 distinct; merged video duration 1 ms–600 000 ms;
  an item at least 100 ms; label ≤ 80, cue ≤ 200, overlay ≤ 120, voice ≤ 5000 characters, no control
  characters but one line feed in a cue; the canonical JSON of the base ≤ 128 KiB and of the
  person's layer ≤ 128 KiB (`VALIDATION edit_too_large`, below); plans per document ≤ 200 (`CONFLICT too_many_plans`, counted by
  `plans`, so the agent's single-field commands do not use them up). A photo production takes no
  captions, narration, music or cover (`VALIDATION not_for_kind`), and its items are never trimmed.
  The merged video's length counts a clip whose material is gone (at its length as the merged
  view places it), so an erasure never makes an unrelated write fail. Every refusal names its
  field and, for an item, its index (`VALIDATION {field, index}`).
- **Who a limit holds.** A plan's base is held to every limit on its own (its items, length,
  captions, overlays, candidates and 128 KiB); what the person's kept work adds over it (kept clips
  and captions, their trims, their own photo, their overrides' snapshots) never refuses a plan
  (D9). The sizes are two: the base's canonical JSON at most 128 KiB (`MAX_EDIT_BYTES`), the
  person's layer (overrides with their snapshots) at most 128 KiB (`MAX_PERSON_BYTES`), the whole
  document at most 320 KiB (`MAX_STORED_EDIT_BYTES`, room for both and the proposals, renders and
  sources; 0059 sizes the column to it). A command call may not take the merged view past a limit,
  or further past one the person's kept work already passed (the person's layer included); it may
  always take it back under; a call that only resolves (`conflict_keep`, `conflict_drop`, `unlock`,
  `restore`) is held to none of these, since what comes back is the person's work. No write makes
  a live clip break (§4.3); one a source's length learned since broke is the next plan's to mend.
- A document a later release wrote (`schema` newer than this build's) is read and never written:
  `CONFLICT edit_from_later_release`.
- An item's material is a live, filed material of the area (its sources, or the area's by
  derivation, `projects::available_material_ids`): `CONFLICT material_not_in_area {index}`; a video
  item's material is a video or an image; `out_ms` within the source's known duration
  (`VALIDATION clip_out_of_range`); a proxy is never an item (`CONFLICT proxy_not_an_item`).
- **Concurrency.** A plan names `expected_base` (the base number it replaces; 0 for the first):
  `CONFLICT edit_base_changed` otherwise; person overrides made meanwhile never refuse a plan, they
  are re-applied. A command names `expected_revision`; on a mismatch the server checks each
  command's own precondition (`expect`: the merged value the caller saw for that field, required
  on person commands) and applies the call when all still hold, else answers `CONFLICT edit_changed`
  with the current merged view. So an agent planning in the background never makes the person's
  trim fail, and two people never overwrite each other unseen. `expect` is the merged value of the
  field the command writes: `trim` `{in_ms, out_ms}`, `move` the item it follows (`null` first),
  `remove` `false`, `replace` the clip's `material` or the photo item's `pick`, `caption_edit` the
  text, `frame_set` the aspect's crop, `cover_set` the cover, `lock` the field's value (a lock
  holds what the person saw, never a value the agent wrote since); `null` where there is none (an
  explicit `null` is kept). The commands that name an override, a proposal or a removed item carry
  none: what they name existing is their precondition.

### 4.8 What agents must keep

Item, cue and overlay ids are the agent's and must stay the same for the same shot or line across
plans: a renamed id turns every person override on it into a conflict. The plan's description and
`docs/operations/studio.md` say so; the conflicts make a mistake visible rather than silent.

### 4.9 The log

`studio_edit_log` is append-only (a trigger refuses update and delete, as `knowledge_revisions`):
one row per revision with the actor, the commands (a plan's whole base), the base number and the
per-aspect fingerprints after it. It is the document's history (the node panel's "Nasıl
üretildi" reads it: the ledger has no subject filter, `LedgerFilter`) and the way to tell which
revision a render was made of (§5.3). Rows are bounded by the document limits (≤ 200 plans of
≤ 128 KiB, 500 overrides).

**Erasure.** The commands keep what people and agents wrote (captions, overlays, narration,
labels, a proposal's reason), and a finished run keeps its prompt and summary. A person's erasure
takes them out, once, in the pattern `studio_materials_fixed` lets a redaction through: the log's
trigger lets one update through per row, its commands' texts emptied
(`jt_studio::edit::redact_commands`: ops, ids, times, crops and materials stay, so the history still
reads) and `redacted_at` stamped, every other column unchanged
(`StudioEditRepo::redact_edit_log`); the runs' trigger lets a finished run's prompt, `params` and
summary be cleared once, `redacted_at` stamped (`StudioRunRepo::redact_runs`). Everything else
stays refused, and nothing is deleted. 0059 tightens both: a redacted run keeps no prompt,
`params` or summary (a table check), its redaction is never undone, and a run redacted while it
ran is finished without them (the repositories drop the agent's three fields); the log's
redaction changes the texts and nothing else: the trigger lets it through only when the new
commands are exactly `studio_log_redacted(old)`, the database's own copy of `redact_commands`
(every string at a key `text`, `label`, `licence` or `reason` emptied, and a text command's
string `value` and `expect`), so no time, material, crop, id or field moves with it.

`studio_log_redacted` is the database's copy of `redact_commands`: a release that changes what
`redact_commands` takes out ships, in the same release, a migration that changes
`studio_log_redacted` to match (else the trigger refuses every redaction it then writes).

The live document: `EditDocument::redact` takes every text out of it (the base's labels, licence
and music label emptied; captions', overlays' and narration's texts replaced by `…`, so it stays
valid; the same in the overrides' values and snapshots and in the proposals' values and reasons),
and the next save stores it as an ordinary revision. Item, cue and overlay ids are the agent's free
text and are never redacted: the tool descriptions and `docs/operations/studio.md` tell agents
never to put a person's name in one. A redacted log row no longer replays (an empty text is no
valid command): replay is a property of unredacted rows only. No use case calls any of it yet:
today's erasure (`erase_person`) reaches materials that show the person and the olays naming them,
not a content's texts (steps, packages, documents). The use case that first erases a production's
texts must, for its area, in one transaction: `redact` the document and save it at its next
revision with a log row `[{"op": "redact"}]`, `redact_edit_log`, `redact_runs`, and the steps'
and packages' texts as that use case defines. Staged uploads (§5.6.5) are a member's bytes, never
a customer's, so `erase_person` has nothing in them to reach; there is no erasure of a member
today (`team.remove` only ends a membership): the use case that first erases one must discard
their staged uploads (`FileStore::stages`, by `by`, then `stage_discard`), which otherwise go
within 48 hours of their last part.

## 5. Renders, proxies and preview

### 5.1 What the agent uploads

The agent stores the file with `jeeta.studio.file_upload` (unchanged: base64 or a public
`source_url`, up to 200 MB for MP4, the MCP request up to 280 MB) and registers it with
`jeeta.content.render_add {project_id, claim_token, request_key, kind, aspect?, item?,
edit_revision?, source_material_id?, file_id, run_id?}`:

| `kind` | What | Needs | Becomes |
|---|---|---|---|
| `cut` | the video of one aspect | `aspect`, `edit_revision` | `renders["{aspect}"]` |
| `still` | a photo item's image for one aspect | `aspect`, `item`, `edit_revision` | `renders["{aspect}:{item}"]` |
| `cover` | a cover image for one aspect | `aspect` | `renders["cover:{aspect}"]` (the panel's thumbnail, §5.7) |
| `proxy` | a low-resolution preview of one source | `source_material_id` | `proxies[source]` (§5.5) |

### 5.2 A render is a composition

The material is created by the server, as `studio.post_render` creates a composed one (D11):
`composition = {renderer: "agent", role: "studio_cut" | "studio_still" | "studio_cover" |
"studio_proxy", variant: <aspect key or "proxy">, frame: <aspect key or "proxy">, sources: [every
material of the merged view of that revision for that aspect (items, picks, a cover still)],
studio: {edit_id, edit_revision?, aspect?, item?, fingerprint?}}` (`Composition::studio`, typed in
PR 1; every field but `edit_id` optional, so a proxy, which has no revision or aspect, reads, and an
aspect a later release adds is kept as it was). Role and frame are values today's
`Role` and `Frame` do not know, so they read as `Known::Unknown` in this build and every earlier
one, and therefore: the source cascades apply (`invalidate_material_productions`: a source erased
redacts the render, a source's permission revoked clears the render's, `propagate_markers`: a face
or a person added to a source reaches the render); it is never an analysis item and an analysis
claim refuses it (`composed_material`); it is never a new material of its olay (the triggers pass
it over); area membership follows its sources; `post_render` never draws from it. `Composition`
already keeps unknown fields (`#[serde(flatten)] unknown`), so `studio` survives a rollback. From
the sources, as a composition: binding (one olay, or genel), people, `depicts`, the most
restrictive share permission (none when a source has none, for a person to decide).

- **Origin**, the server's (M-D6): a render is `ai_generated` when anything it shows was
  generated; when in doubt, it is. Precisely: (1) any of its sources (its clips, picks, a still
  cover) is a material filed as AI, or is among the outputs of a generation run (job kind
  `video_gen`, `image_gen`, `image_edit`, `voice` or `music`), done or running, of any attempt; or
  (2) a generation run at a document node the render shows (`edit`, `voice`, `cover` for a cut;
  `image` for a still; `cover`, `edit`, `image` for a cover image), done or running, of the current
  attempt (begun after the production's last delivery), that names no outputs, while that node's
  part of the merged document still has a value (items; a narration or a music track; a cover): a
  narration taken out of the document no longer makes the cut AI; a run at `voice` counts whatever
  outputs it names (the narration or track it made is never one of the cut's sources), the
  "names no outputs" condition holding for `edit`, `image` and `cover` only, where an output can be
  a source; or (3) the document itself says a cut carries generated sound, no run needed: its
  narration names a model (`voice.model_key`), or its music is `generated` or names a model. No
  revision condition: the
  agent's own later fix of a caption keeps the narration it voiced. The generator is the model key
  of the first such run, else the narration's or music's own, reduced to `[a-z0-9_.-]{1,40}`, else
  `agent-render` (D12). Otherwise
  `real`. The panel's AI box and every AI rule follow the flag. A proxy takes its source's origin
  alone.
- The server reads the file's head (`FileStore::read_range`, §5.4) and refuses what does not
  match, `CONFLICT render_mismatch {cause}`: `type` (a cut is `video/mp4`, a still or cover
  `image/jpeg` or `image/png`), `aspect` (width ÷ height within 1 % of the aspect, rotation applied),
  `resolution` (short side under 720 px), `duration` (a cut's duration off the merged duration of
  its revision by more than 250 ms or 1 %), `not_fast_start` (a cut's `moov` after its `mdat`; the
  preview and Instagram stories need fast start, M-D60). Also `render_revision_unknown` (no log row),
  `aspect_not_in_production`, `item_unknown`, `render_locked` (the person's own file holds the aspect,
  §7.4), `edit_missing` (no document yet: a proxy too waits for the first plan), and
  `render_stale {aspect, edit_revision, current_revision}`: a cut or still whose revision's key is
  no longer the merged view's current one is refused, not stored (it could never be delivered,
  and its sources are read from the current merged view, which then shows exactly what it shows).
  A head that names no size refuses `aspect`, one that names no length `duration`. The same
  request key replays; byte-identical bytes already a render of this production answer that
  material (`reused: true`), other bytes already a material refuse `duplicate_material_file`, as
  `post_render` does. The binding, people and share come from the sources as `post_render` derives
  them (so sources of two olays, or a real genel source never freed, refuse as they do there). A
  run names its job kind whenever its model does several, and one its model does (§8.1), so no
  generation run is missed for want of one.

### 5.3 Freshness

A render's fingerprint is that of its render key at its `edit_revision` (read from the log row,
which keeps one fingerprint per key, `Merged::fingerprints`). The keys are the `renders` keys: a
video's `{aspect}` (the cut) hashes the merged items with that aspect's crop, the captions, the
overlays of the aspect, the voice text, the music marker and the cover; its `cover:{aspect}` (every
video format has one, a cover chosen or not: a cover image registered while none is chosen
stands for the cut and is fresh until one is; a stale cover image never makes its format's cut
due, so `stale_aspects` leaves cover keys out) the
cover and, for a frame, that clip's source, in, out and crop; a photo's `{aspect}:{item}` (a
still) the item's picked image, its crop for the aspect and the aspect's overlays, and its
`{aspect}` the whole set in order. The render is **fresh** while the two are equal: a trim stales
every aspect, a 16:9 crop only the 16:9 render (and a photo's only that item's still), a lock (no
value change) none, a label none. A render of an older revision whose key did not change since is
fresh. `content.area_deliver` refuses a version whose material is a stale or missing render
(`CONFLICT render_stale {index, aspect, edit_revision, current_revision}`, `render_missing`).

### 5.4 Reading a file's head

`jt_studio::media_head` (new, pure, no dependency; extends `mp4.rs`): an MP4's `moov/trak/tkhd`
width, height and matrix (90/270° rotation swaps them; the first `vide` track, else the first with
both sides), `mvhd` duration (existing), whether `moov` comes before `mdat`; a JPEG's SOF (its EXIF
orientation 5–8, a quarter turn, swapping the sides, as the MP4 matrix does: "rotation applied",
§5.2), a PNG's IHDR and a WebP's VP8/VP8L/VP8X dimensions. `mp4_moov` reads a `moov` payload alone,
for the reader that walks a file a box header at a time. Read
through `read_range` (the head only, M-D41's rule), once per material; the document caches what it
read in `sources`.

### 5.5 Proxies

For a source the browser may not play well (HEVC, a large or not fast-start file), the agent may
upload a proxy: H.264/AAC MP4, fast start, short side at most 540 px, at most 25 MiB per minute of
its length (both checked from its head and size: `render_mismatch` `resolution`, `size`), the same duration
as its source (± 100 ms). A proxy is a composition of its one source (`studio_proxy`) and is never a
post medium: delivery, `studio.posts_propose` and `studio.piece_submit` refuse it
(`CONFLICT proxy_not_postable`; an earlier build cannot tell, and an agent has no reason to deliver
one). The preview plays a source's proxy when there is one.

### 5.6 Serving files to the preview (what is added)

Today the signed retrieval route (`GET /files/{id}`, `jt_files::serve`) answers the whole file
with `200`, `Content-Length`, `Cache-Control: private, no-store`, no `Accept-Ranges`, for three
purposes (provider, `device`, `attachment`), with turns of 3 per file, 8 per workspace pool and 96
in all; the panel's covers and the agents' looks are `device` addresses signed for 30 minutes.
Browsers seek a `<video>` with byte ranges, and Safari plays nothing from a server without them.
Added (PR 3):

1. **Purpose `preview`**: `FileStore::preview_url(ws, id, expires_at)` (default `device_url`),
   signed with the purpose; turns of its own at every level: its own pool per workspace
   (`Use::Preview`, 12 turns, `ReadLimits::previews_per_workspace`), its own turns per file (3
   previews of a file, apart from the file's other reads) and its own ceiling (96 across
   workspaces, `MAX_CONCURRENT_PREVIEWS`, `ReadLimits::previews_global`), so a person's previews
   never wait on, or hold up, a provider fetching media to publish, not even of the same file.
2. **Range**, for `preview` only: one `bytes=a-b`, `a-` or `-n` range answers `206` with
   `Content-Range` and the part's length, read with a new `FileStore::read_range_stream(ws, id,
   ByteRange) -> StreamedPart {mime, filename, size_bytes, part: Option<(start, len)>, bytes}` (the
   disk store checks the header, seeks and reads a chunk at a time; the default streams and skips);
   a range that names no byte of the file (it starts at or past the end, `-0`, any range of an empty
   file), `416` with `Content-Range: bytes */{size}`; every `preview` answer (`200`, `206`, `416`)
   says `Accept-Ranges: bytes`. As RFC 9110 lets a server, several ranges (browsers send none for
   media), a `Range` the route does not read (another unit, a malformed or backwards range) and any
   `Range` under `If-Range` (the route gives no validator) are ignored: the whole file, `200`. A part cannot be checked against the
   file's hash: spec 2026-11-03 M-D41 ("a part is never served") is amended to "never served to a
   provider and never published; a person's preview may be served a part" (D16). Providers, devices
   and attachments keep whole, checked answers and ignore `Range` as before.
3. **Caching**: `preview` answers `200` and `206` with `Cache-Control: private, max-age=` the
   address's remaining life, at most 3600, since a file id's bytes never change; a `416` is `private,
   no-store`.
4. **Life**: preview addresses are signed for 60 minutes; every read that carries them says
   `preview_expires_at`, and the panel re-reads before they lapse and resumes at the same time.
   The studio's node read signs them with `FileStore::preview_url` for `graph::PREVIEW_LIFE`
   (60 minutes) and says that time: one lifetime, here and in the code.
5. **Upload**: a streaming panel route `studio.file_stream` (`POST /api/studio/files/stream`, the raw
   bytes as the body, `Content-Type` the file's type, `X-Jeeta-Filename` URL-encoded as
   `encodeURIComponent` writes it, `X-Jeeta-Request-Key`), written by `FileStore::put_stream` and
   checked as `studio.file_upload` checks; the composer, Dosyalar and the studio upload through it
   instead of a base64 JSON body (a phone holding a 200 MB file as text fails). The 200 MB video limit
   stays (§15.4). As PR 3 built it: a person in person (`FORBIDDEN human_required` otherwise) with
   `materials.work`; the types of `studio.file_upload` (images, MP4, PDF) and `video/quicktime`;
   the disk store streams every one of them (each is told by its first 4 KiB, `HEAD_BYTES`: a video
   whose `ftyp` box does not fit in them is refused), holding a chunk at a time; a declared length
   over the type's limit is refused before the body is read, a body that grows past it as it comes
   (`VALIDATION {field: media, reason: too_large, max_bytes}`), one that sends nothing for 60 s
   (`STREAM_IDLE`, `{field: body, reason: idle}`), comes slower than 16 KiB/s on average once its
   first two minutes are past (`STREAM_RATE_FLOOR`, `STREAM_RATE_GRACE`, `{field: body, reason:
   too_slow, min_bytes_per_second}`) or runs past 30 minutes however steadily it sends
   (`STREAM_DEADLINE`, `{field: body, reason: deadline}`, telling the client to send smaller parts)
   too. The floor sits under what the deadline itself asks of a part (a 50 MB part needs about
   27 KiB/s to land within 30 minutes, the panel's 32 MB parts about 17.4 KiB/s; a slow home uplink
   of 256 kbit/s sends about 31 KiB/s), so it never refuses a part that could land; it cuts off a
   body that only trickles to hold a turn within about three minutes instead of thirty. While its
   body is read a request takes one of its workspace's 4 stream turns (32 across workspaces,
   `UploadKind::Stream` of the device bridge's `UploadTurns`), of which one person holds at most 2
   (`STREAM_TURNS_PER_PERSON`, `UploadTurns::take_stream`); none within 10 s is `UPSTREAM_UNAVAILABLE
   upload_turns_taken`, as the bridge's uploads answer. The answer is the stored file, the same `StoredFile` JSON
   `POST /api/studio/files` answers (`{id, workspace_id, mime, filename, sha256, created_at,
   cleanup_due_at, deleted_at, size_bytes}`). Replayed by `X-Jeeta-Request-Key` (its own namespace,
   `studio.file_stream`), the replay's payload being the name, the type and the person: a retry by
   the same person answers the file stored the first time without reading the body; another name,
   type or person under the key is `CONFLICT`, never another person's file. The ledger records it as `studio.file_upload` with `via: stream` (the same event, which
   the home feed already words). A missing or undecodable header is `VALIDATION` naming `filename` or
   `request_key`. The body is not bound by the 2 MiB JSON limit, but the site is behind Cloudflare,
   which refuses a request body over 100 MB with a `413` of its own before the server sees it
   (verified 2026-11-29: a 105 MB POST to `/api/studio/files/stream` on jeetagrowth.com). So a file
   over what one body may carry goes **in parts** (below); a whole file in one request, with no
   `Content-Range`, works as above and is what a small file uses.

   **Parts.** Each part is its own `POST /api/studio/files/stream` with the same headers and
   `Content-Range: bytes {a}-{b}/{total}` (the part is bytes `a..=b`, `a <= b < total`, the body
   exactly those bytes); the panel sends parts of about 32 MB, a part is at most `PART_LIMIT`
   (50,000,000 bytes). `Content-Range: bytes */{total}` with no body asks how much is held. One
   upload is the person's under the request key in the workspace (its id `upload_id(ws, person,
   key)`, a name-based UUID: another person or workspace never reaches it). Checked before a byte is
   kept: the total within the type's limit (`VALIDATION {field: media, reason: too_large,
   max_bytes}`), the part within `PART_LIMIT` (`{field: body, reason: part_too_large, max_bytes}`), a
   `Content-Length` that is the part's (`{field: body, reason: part_length, expected}`), a well-formed
   range (`{field: content_range}`); and a first part that holds the file's first 4 KiB
   (`HEAD_BYTES`; every part the panel sends does) is refused by them as invalid media when they are
   not of the type named, so nothing of a file of another type is staged (the last part checks the
   whole file again). A part must start exactly where the held bytes end, of the file the first part
   named; else `CONFLICT` with `details {reason, received, total}`: `upload_offset` (`received` the
   bytes held, where the next part must start: a gap, an overlap, a part sent again whose answer was
   lost, a part of an upload that holds nothing), `upload_changed` (another total, type or name than
   the first part's, `received` the bytes held; also `mime` and `filename`), `upload_busy` (another
   request is writing a part of it now, or promoting it; `received` is where this request's own part
   starts, not what is held, since the other request's bytes may yet land or be taken back). Every
   conflict the store reports reaches the client in this shape. A part that fails is taken back: a
   body longer or shorter than its range is `part_length`, one that sends nothing for 60 s
   `{field: body, reason: idle}`, one past 30 minutes `{field: body, reason: deadline}`, and the held
   bytes are as they were; only if the server itself stops in the middle of a part may some of its
   bytes stay held, which the next question reports. A first part that fails leaves nothing staged.
   A first part beyond 5 open uploads of the person or 10 of the workspace is `CONFLICT
   too_many_uploads {per: person | workspace, open, max}`, counted under a lock of the workspace
   (`UploadTurns::begin`; the server is one process) held until the new upload is staged, holding no
   bytes (`FileStore::stage_begin`), so the caps hold however many first parts come at once. A part
   takes a stream turn as a whole file does; a question takes none. Each part but the last answers
   `200 {received, total}`; the last promotes the file, checked as a whole one is (its type by its
   bytes, its size, its hash), recorded with the same ledger entry and answered with the same
   `StoredFile`; a type its bytes are not is refused as invalid media and the staged bytes go. The
   last step can be repeated: the file's id is derived from the upload's (`promoted_id`), and any
   request under the key, a question or a part, that finds the upload holding all its bytes, or its
   file promoted but not recorded (the record failed, or the server stopped in between), finishes it
   without reading a byte, when that file is the one the request names (its type, name and length;
   else `upload_changed` naming the file the key holds, which is left to the orphan sweep, so a
   promoted file is never bound to another file's name); a promoted file is never deleted because
   its record failed (one never recorded goes with the orphan sweep), and never promoted over
   another file of its id (the store refuses `CONFLICT file_exists` and keeps the staged upload). After it the request key answers that file to that person,
   whatever part or question comes.

   **The client's rule.** After any part that fails (a refusal, a `5xx`, a timeout, a dropped
   connection), the client asks (`bytes */total`) before it sends anything again, and goes on from
   the `received` that answer says. It never relies on a refusal's body having arrived: a refusal
   the server sends before it has read the body may reach the client behind Cloudflare as a reset or
   as Cloudflare's own `5xx` *(unverified through Cloudflare)*. `upload_busy` means wait a few
   seconds, then ask.

   **Giving up.** `DELETE /api/studio/files/stream` with `X-Jeeta-Request-Key`
   (`studio.file_stream_abort`, panel only, `materials.work`, a person in person) discards the
   person's staged upload under the key: `200 {discarded: true}`, or `{discarded: false}` when
   nothing is staged (a file the key finished stays); `CONFLICT upload_busy` while a part of it is
   being written. The panel sends it when a person cancels an upload or leaves one half sent, so
   abandoned uploads do not hold the caps.

   The staged bytes live apart from the files (`FileStore::stage_append`, the disk store's
   `.{upload}.part` in the tenant's directory, which nothing reads, signs or lists as a file); the
   last part writes the file's header into the staged file's reserved head and links it as the
   file, so a 200 MB video is never copied. An upload nothing came for in 24 hours (`STAGE_TTL`)
   goes at the next first part or at the file cleanup job, which runs daily: so within 24 to 48
   hours. The cleanup's sweep of staged uploads is best effort: one that cannot go now stays for the
   next run, and never stops the job's retention work.
6. **QuickTime sources**: `video/quicktime` (`ftyp` brand `qt  `, major or compatible) is accepted for
   a person's upload to a production's `source` node only (`upload_for.area_id` set, §7.4), up to
   200 MB, never a post medium (`media_not_postable` at delivery, proposal and piece); the agent
   renders MP4. Phones record MOV by default; M-D60 ("Studio stores no MOV") is amended for sources
   (D17). PR 3 builds what stands without the `node` target: the store keeps and serves the type
   (`limit`, the streamed check), only `studio.file_stream` takes it (`studio.file_upload`, base64 or
   URL, still refuses it), `is_media` stays false for it (so `studio.material_add`, `content.files_add`'s
   `capture`, `need` and `special_day` targets and the composer refuse it as `file_not_media`, as
   today), and `source_only(mime)` names it for the refusals, which land in each call's own refusal
   shape: a delivery's version finding `{code: media_not_postable, material_id}` in `CONFLICT
   package_refused` (the version's `index`; it replaces the channel's `media_type` finding for that
   version), a proposal's item `{index, reason: media_not_postable}` in `VALIDATION package_refused`,
   and a piece's `VALIDATION {field: media, reason: media_not_postable, index, file_id}`, checked for
   every piece whoever brings it (`store_piece`, before the file is read) and before the planned post's
   type check. PR 4 adds the `source` node target that takes it (`is_media(m) || source_only(m)`).

No CORS is needed: the panel and `/files` share the origin *(assumption: one public base URL for
both, as `provider_url` builds today)*.

### 5.7 The preview in the browser

The node panel's player (§11.5) previews the **merged view of one aspect** without any render:
two stacked `<video>` elements play the items in order, each from its `in_ms` to its `out_ms` (the
next one loaded and seeked while the current plays), cropped by the aspect's frame with CSS
(`object-fit` and a transform from the source's width and height), the captions and overlays drawn
as DOM text at their times. A trim or a move shows at once, before the agent renders. The sources'
own sound plays; voice and music are heard in the render only (D15), which the panel plays instead
whenever a fresh one exists (`Son hâli`), and otherwise labels the preview `Taslak önizleme`.

## 6. Photo flow

### 6.1 Candidates

A photo item's candidates are written by the agent's plan: `original` (a source as it is),
`corrected` and `generated` (stills the agent rendered, `render_add kind still` with a `run_id`; the
run's model decides the AI flag, §5.2), and `person` (a person's own photo, §6.3). The `image` node's
panel shows them side by side with their maker (`Senin fotoğrafın · Ham`, `Ajan`, `Ajan · {model}`)
and the AI box on AI candidates.

### 6.2 Pick and crops

The base names a `pick` per item; a person's `replace` (pick) is an override: locked, kept over
every re-plan, the agent may propose another. Per aspect, the base gives a crop on the picked image
(`frames`); a person's `frame_set` overrides it. The panel shows each aspect's crop over the pick at
once (CSS); the agent renders the stills (`still` per aspect and item) from the merged view; a
changed crop stales that aspect's still only. Carousel order is the item order (`move`), removal
`remove`, as for clips.

### 6.3 The person's own photo

`content.files_add` with `target {kind: "node", project_id, node_id: "image", item?}` (§7.4) adds the
file as a material for the area and, once its share is set (by rule or by `İzin ver`, design
2026-11-19 §3.4.4), as a `person` candidate and the item's pick, locked. With no document yet it
creates one (`kind = photo`, an `insert` override holding the item). Without `item` it becomes a new
last item.

## 7. The person's three ways

### 7.1 Leave it

Nothing to do: in `auto` mode the agent carries every node (as today).

### 7.2 Say it: "Ne değişsin?" is the content's one standing request

`content.area_redo {project_id, package_revision, note, node?}` (existing, panel only, a person in
person, `content.manage`) gains `node` (§2.5; absent: the whole content, as today, D19):

- The redo record (`RedoRequest`) keeps `note` (the latest), `by`, `at`, `withdrawn`, and gains
  `node` (the earliest node any standing request reaches; absent: the whole content) and `items`:
  every standing request, oldest first, `{id, node?, kind: note | edited, note?, by, at,
  answered_at?}`. "Düzenleme iste" and "Tekrar hazırlat" on the post panel are the same call
  without `node`; the studio's "Ne değişsin?" is the call with the node it is typed on.
- What it changes, as today and scoped: the current package's unsent posts are withdrawn when
  there is a package (the consequence line of design 2026-11-19 §2.7.1 is shown in the box); the
  steps from the node's first step on are dropped, except locked ones (D21); approvals of the node
  and of every later node are cleared; earlier steps stay. For a document node the document stays:
  the agent re-plans from it.
- The request is **answered** in the current attempt when the agent reports a step in the node's
  span, writes a plan or a command touching the node's fields, or records a done run of the node,
  after the request's `at`. Until then the agent's writes that belong to a later node are refused
  `CONFLICT request_unanswered {request_id, node}` (§10.3). A delivery answers every standing
  request it follows (today's rule), and the area's redo is cleared as today: the redo the
  claim's agent saw is compared without the answers stamped on its items since. A request without
  a node (the whole content, "Düzenleme iste") holds no write: the delivery answers it, as before.
  PR 2 stamps `answered_at` and leaves the redo's `node` to PR 4.
- Wake: `content_revision` (existing reason) for the `CONTENT` need, in person, when the area needs
  an agent afterwards. An agent still holding the claim learns it from its next write's answer
  (`requests`) and from the refusal.
- On a publish node there is no ask box: its panel is the post panel, whose "Düzenleme iste" is the
  whole-content call.

### 7.3 Do it: a step's text by hand

`content.step_edit {project_id, step, expected_at?, output?, text?, proposal?: accept | dismiss,
unlock?: bool}` (panel only, `content.manage`, a person in person) sets or edits a step of the
current attempt. New tolerant fields on `AreaStep`: `text` (≤ 5000 characters: step 7 the opening,
8 the script, 12 the caption), `edited: {by, at}` (a person set it: locked), `proposal: {output?,
text?, by, at}` (the agent's differing report of a locked step).

- `expected_at` is the step's report time the person saw (absent: not reported yet), checked
  instead of the area's revision, which every agent report moves (D24): `CONFLICT step_changed`.
- A locked step is kept when the agent reports it again: the server keeps the person's `output` and
  `text`, stores the agent's as `proposal`, records the agent's note, and answers `locked: [step]`.
  A report of an earlier step drops later steps but not locked ones, which turn `stale` (§3.4).
- `proposal: accept` takes the proposal's values (still the person's); `dismiss` clears it;
  `unlock` gives the step back to the agent (its text stays until the agent reports it again).
- At delivery, a person-edited caption (step 12 `text`) is the text of every version:
  `CONFLICT caption_locked {index, text}` otherwise (D37).

### 7.4 Do it: one's own file for a node

`content.files_add` (existing, the one way a person's files enter work) gains the target
`{kind: "node", project_id, node_id, item?}` for `source` (raw footage or photos: they join the
sources, `pending_files`, as a capture answer does), `material` (they join the sources, listed on the
node as `Sen ekledin`), `image` (§6.3), `cover` (a cover still for every aspect) and
`versions:{aspect}` (the person's final video or image for that aspect; on a video production its
node panel says "Kendi kurgumu yükle"). Each file follows the person-upload rule of design 2026-11-19
§3.4.4 (analysed, shared by rule unless a face, a name, a child or a mark is found) and becomes the
node's output once shared: a run `{actor: person, tool: "upload"}` (§8.1), the node `done_person`
and locked. A person's file for an aspect is that aspect's render: always fresh, never replaced by
the agent (`render_add` refuses `render_locked`), the agent may propose in the history only.
`video/quicktime` is taken for `source` only (§5.6). Permission: `materials.work` and
`content.manage`, owner or manager in person.

As built (PR 4 after #468): the files are attached as a capture's (bound to the content's olay,
else genel freed; `upload_for.area_id` the area). Only `source` and `material` files join the
area's sources; the document nodes' files are the area's own files (`AreaStudio.own_files`),
which count as the area's materials (`available_material_ids`: a version may show one, a pick may
name one) but never enter the `source` node's fingerprint, so nothing upstream goes stale. Every
node's files wait in `pending_files` while unshared: the agent is held, and a version showing one
is held by the material gate, until its share is set. Then, by node: `image` takes the file as the
named item's pick through a `replace` of the person's (one file; `item` required); `cover`
registers it as `renders["cover:{a}"]` for every aspect of the merged view, and `versions:{a}` as
`renders[a]` (a video's cut) or `renders["{a}:{item}"]` (a photo's still, `item` required), each
`{by: person}` at the document's revision (one file each); `source` and `material` take one to ten.
A run `{actor: person, tool: "upload", node, aspect}` records it (`file` in the node's history;
the agent's runs alone end a production's legacy), and it is a hand change: once the node is
complete it is the person's; on a delivered production the file's share is what changes the
content: a file shared already takes the posts back at upload (before any write) and stands an
`edited` redo from the node; an unshared one does both when its share is set (`İzin ver`, or the
analysis's rule: the posts are taken back at their platforms before that write, and the share's
write stands the redo and wakes the agent, `content_edited`). The answer is the
area's row. Refusals, all before a post is taken back: `VALIDATION node_id node_unknown |
not_uploadable`, `CONFLICT edit_missing {node}` (`image`, `cover` or a branch with no document),
`VALIDATION file_ids one_file | not_for_node | source_only` (a QuickTime video anywhere but
`source`), `VALIDATION item required | not_for_node | item_unknown`, `CONFLICT area_archived`.

### 7.5 Otomatik / Ben yöneteyim

`AreaStudio.mode`: `auto` (default) or `guided`, set by `content.studio_set` (§10.1).

- In `guided`, a node completed by the agent waits for the person (`person_turn`, `step_approval`).
  The **write that completes it ends the agent's claim** in the same transaction (its answer says
  `released: {awaits_person: node}`; the token stops working), so no agent discipline is needed
  (D22). While a completed node before the next one is unapproved, the area does not need an agent
  (`needs_agent` is false) and is not offered at check-in; a write of a later node by a claim holder
  is refused `CONFLICT node_awaits_person {node}`.
- The completing writes: the report of a step node's completion step (6, 8, 9, 12), a done or
  skipped run of a document node, the render or still that leaves every aspect of `versions` fresh.
  `source`, a node the person did and a `skipped` node never wait. Each completing write records on
  `AreaStudio.nodes[id]` its basis and, in guided mode only, `done: {by, at, fingerprint}` (a
  tolerant field PR 2 adds; switching to guided later holds what comes next, never what was done
  in auto mode); the node waits while `done` is the agent's and no approval holds its
  fingerprint, which is what `needs_agent` reads (`AreaStudio::gate`). A production with no studio record and no document
  (legacy) records nothing; the agent's first studio write (a step-3 kind, a plan, a run, a render)
  gives it a studio record, and it is no longer legacy. PR 4: a redo or an unlock that makes a
  waiting node incomplete again clears its `done` with the approvals (§7.2), else the area keeps
  waiting.
- `content.step_approve` (or switching to `auto`) lets the work go on: the area needs an agent again
  and the `CONTENT` agents are woken, reason `step_approved` (new), in person.

### 7.6 Approve

`content.step_approve {project_id, node_id, fingerprint}` records `{by, at, fingerprint}` on
`AreaStudio.nodes[node_id].approved` (`CONFLICT node_changed` when the node's fingerprint is no
longer the one the person saw, `CONFLICT node_not_complete`). An approval covers the node while its
fingerprint is unchanged. In both modes it **pins** the node: the agent's writes to an approved node
are refused `CONFLICT node_approved {node}` unless a standing request reaches it or it is stale
(D23). A person's hand change records the node's approval at its new fingerprint: what the person
did needs no approval of theirs.

### 7.7 After delivery

A person's hand change to a delivered production (an edit command that changes the merged view, a
step edit, a node file once shared, a change of kind or aspects) **stands a redo** of kind `edited`
from that node (`note` for the agent: "The person changed this content by hand from {node} on; redo
what follows and keep what they changed."), withdrawing the current package's unsent posts as a
"Düzenleme iste" does, so nothing goes out that the person changed after it was made. The panel
says it before the first such change, with the same consequence line (§11.4). Published posts stay.

## 8. Provenance: "Nasıl üretildi"

### 8.1 Runs

`studio_runs`: one row per piece of work at a node: `{id, project_id, node, aspect?, step?
(1–14), actor: agent | person, agent_connection_id?, api_key_id?, user_id?, tool (1–60, "ffmpeg",
"PySceneDetect", "upload"), model_id?, model_key?, job_kind?, status: running | done | failed |
skipped, cost? {amount_minor 0–10^12, currency ISO 4217, basis: declared | estimated} (the cap
keeps a production's sum per currency inside a bigint whatever the number of its runs; a model's
price takes the same cap), deviation: bool,
inputs {material_ids ≤ 50, file_ids ≤ 20, edit_revision?}, outputs {material_ids ≤ 50,
edit_revision?}, prompt? (≤ 2000), params? (an object ≤ 4 KiB: seed, duration, resolution),
summary? (≤ 240, the maker's words), error_code?, request_key, started_at, finished_at?, revision}`.
The agent writes them with `jeeta.content.run_record` (§10.1): once with `status: running` (the node
reads `agent_working`, the sub-node lights) and once more with the same `run_id` to finish it, or
once already finished. A finish keeps what the start recorded and the finish leaves out (model, job
kind, cost, inputs, outputs, prompt, `params`, summary); it is the work of the agent's key, so a
later connection of the same key (a new client version) finishes it, with the area's claim or
without it (a guided release ends the claim while a run may be open); and it only records how work
already begun ended, so the person's state (§10.3) never refuses it, as it refuses a new run. A
finish without the live claim, or of a node the person's state holds (a guided gate before it, a
standing request before it, its approval), is a record only: it answers no request and completes
no node. Otherwise a done finish answers only the requests made before its run began. A
finished run never changes again (a trigger refuses it). The input is checked whole before
anything is read (`VALIDATION`, never a store's refusal): a request key with a control character,
a revision past 2^63, a NUL in the prompt or `params`, a number in `params` the database would
print long (beyond 10^15 or under 10^-9). A model named must
be one the caller's key declared (`CONFLICT model_not_declared`), and the run's job kind one the
model does, named when it does several (`VALIDATION job_kind` `not_of_model`, `required`); a model
other than the effective choice is recorded with `deviation: true` and said in the history (`Ajan
başka bir model kullandı`), never refused (D30). Only a `done` run answers a request (§7.2): a
`skipped` one completes its node and answers nothing.

### 8.2 The node's history

The node panel's "Nasıl üretildi" lists, newest first, from records that already exist or are added
here: the step reports in the node's span (agent · note · output), the runs (agent · summary ·
model · cost), the document log rows touching the node's fields (person · `2. klibi kırptın`; agent ·
`Kurgu 3. kez yazıldı · 0:27`), the standing and answered requests (person · the note), approvals,
the person's files, proposals and how they closed. Each item is `{at, who: {kind, name}, code,
facts, model?, cost?}`; the panel words it from the code (no server prose besides the maker's own
notes and summaries).

### 8.3 Totals

A node's cost and the production's total are the sums of the declared costs of its runs, per
currency (no conversion; two currencies show as two amounts); a sum including an `estimated` cost
says `yaklaşık`. The total spans every attempt of the production.

### 8.4 The ledger

Every run write appends `content.run.recorded` or `content.run.finished` `{run_id, project_id,
node, status, model_key?, cost?}` (no prompt). The ledger stays the audit; `studio_runs` and
`studio_edit_log` are the read model (D10).

### 8.5 Not the budget

Declared costs are not written as `budget_spend` rows (D27): the spend happened in the agent's
account where Jeeta cannot hold it back (budget items cap Jeeta's own platform writes before they
happen), the amounts are the agent's word in any currency, an agent that already records its usage
with `jeeta.budget.spend_record` against an `agent_quota` item would be counted twice, and
`SPEND_MODULES` would mix declarations with what connectors report. An owner who wants a cap keeps
using an `agent_quota` item through the existing tool; the studio shows what was declared.

## 9. Models

### 9.1 Job kinds

A closed list (a new kind is a release; a new model never is, P6, D29): `text` (ideas, script, edit
suggestions), `transcription`, `video_gen`, `image_gen`, `image_edit`, `voice`, `music`. Panel words:
`Metin`, `Döküm`, `Video üretimi`, `Görsel üretimi`, `Görsel düzeltme`, `Seslendirme`, `Müzik`.

| Node | Its job kinds (its sub-nodes) |
|---|---|
| `idea`, `script`, `text` | `text` |
| `material` | `video_gen`, `image_gen` |
| `edit` | `text`, `transcription` |
| `voice` | `voice`, `transcription`, `music` |
| `cover` | `image_gen` |
| `image` | `image_gen`, `image_edit` |

### 9.2 The registry

`studio_models` (§13.1): per API key (the agent's identity; a connection changes with every client
version), `{id, api_key_id, key (the agent's own id of the model, [A-Za-z0-9._:/@+-]{1,80}), label
(≤ 60), provider (≤ 40), kinds (1–7 job kinds), price? {amount_minor, currency, unit: second | image |
request | minute | 1k_chars | 1m_tokens}, note (≤ 200), status: live | retired, declared_at,
updated_at}`. `jeeta.content.models_declare {models: [...] (≤ 50)}` replaces the caller key's list
(a model left out is retired, never deleted: runs keep naming it); an empty list is a valid answer
("I have none") and is remembered (`studio_model_settings.data.declared[api_key_id] = at`); a
declaration that changes nothing (the same models as they stand, by a key that declared before)
writes nothing, so the settings' `revision`, which `content.models_default_set` names, moves only
when something moved. A
revoked key's models read as unavailable. No credential, address or provider key is taken: the
schema has no field for one and the description says never to send one (P1).

Why not the capability registry (D28): `capability.declare` needs `capabilities.manage`, a scope a
content agent should not hold (it declares, retires and sets policies of every account); capability
kinds are a closed list; an agent-reached capability asks to be verified again every 30 days
(`VerifyCapability` items) and shows on the accounts and connections pages; a model is something the
agent acts through and Jeeta never touches, has no policy, health or budget link of Jeeta's, and is
read by job kind.

### 9.3 Workspace defaults

`studio_model_settings` (one row per workspace): `{defaults: {job_kind: model_id}, declared:
{api_key_id: at}}`, `revision`. `content.models_default_set {expected_revision, defaults}` (panel
only, `content.manage`, owner or manager in person: the choice spends the business's money in the
agent's account). Panel: Ayarlar › `Modeller` (§11.6).

### 9.4 Per production

`AreaStudio.models: {job_kind: model_id}`, set with `content.studio_set` from a model sub-node's
panel (`Bu içerik için`).

### 9.5 The effective choice

Per job kind: the production's, else the workspace's default, else none (the agent chooses). A
choice whose model is retired or whose key is revoked is ignored and said (`unavailable: true`).
`studio_get`, `area_claim`'s answer and the `content_area` item carry it (`models: {job_kind:
{model_id, key, label, by: production | workspace}}`); the hints say to use it and to record the
model actually used.

### 9.6 Sub-nodes

For each node and each of its job kinds: the models of the node's runs in the current attempt
(actual: solid border, the label, `· {kind word}`), else the effective choice (planned: dashed
border), else no sub-node. A sub-node's panel shows the model, its declared price, `Bu içerik için:
[seçim]` and `Varsayılan: {label}` with a link to Ayarlar › Modeller; under the list, `Modeller
ajana bağlıdır.` A missing model never blocks a node: Jeeta cannot know whether the agent needs one.

## 10. Server surface

### 10.1 Use cases (catalog rows)

All `Exempt` from the knowledge gate (preparation, as the content steps), status exemption
`Never`, gated by the `content` module (`gating_module`), except `studio.file_stream` and
`studio.file_stream_abort` (materials, `studio_module`). "Person" means a person in person (`library::person`); "agent" an agent connection.

| Use case | Surface | Route / tool | Risk | Permission |
|---|---|---|---|---|
| `content.studio_graph` | panel only | `GET /api/content/areas/{project_id}/studio` | Read | `content.work` or `content.manage` (signed previews only with `materials.work`) |
| `content.studio_node` | panel only | `GET /api/content/areas/{project_id}/studio/nodes/{node_id}` | Read | same |
| `content.studio_get` | twin | `GET /api/content/areas/{project_id}/studio/state`, `jeeta.content.studio_get` | Read | same |
| `content.studio_set` | panel only | `PUT /api/content/areas/{project_id}/studio` | Write | `content.manage`, person |
| `content.step_edit` | panel only | `PUT /api/content/areas/{project_id}/steps/{step}` | Write | `content.manage`, person |
| `content.step_approve` | panel only | `POST /api/content/areas/{project_id}/studio/nodes/{node_id}/approve` | Write | `content.manage`, person |
| `content.edit_plan` | MCP only | `jeeta.content.edit_plan` | Write | `content.work`, agent, live claim |
| `content.edit_command` | twin | `POST /api/content/edits/{edit_id}/commands`, `jeeta.content.edit_command` | Write | agent: `content.work` + claim; person: `content.manage` |
| `content.render_add` | MCP only | `jeeta.content.render_add` | Write | `content.work`, agent, live claim |
| `content.run_record` | MCP only | `jeeta.content.run_record` | Write | `content.work`, agent, live claim |
| `content.models_declare` | MCP only | `jeeta.content.models_declare` | Write | `content.work`, agent |
| `content.models_list` | twin | `GET /api/content/models`, `jeeta.content.models_list` | Read | `content.work` or `content.manage` |
| `content.models_default_set` | panel only | `PUT /api/content/models/defaults` | Write | `content.manage`, owner or manager, person |
| `studio.file_stream` | panel only | `POST /api/studio/files/stream` | Write | `materials.work`, person |
| `studio.file_stream_abort` | panel only | `DELETE /api/studio/files/stream` | Write | `materials.work`, person |

Changed rows: `content.area_redo` (`node`), `content.files_add` (target `node`), `content.area_progress`,
`content.area_claim`, `content.area_deliver` (§10.3). Counts: catalog 337 → 352, MCP tools 260 → 267
(PR 2 adds the seven rows with a tool: catalog 344, tools 267, three panel routes; PR 3 adds
`studio.file_stream` and `studio.file_stream_abort`: catalog 346; PR 4 the six panel-only rows).

Inputs of the panel-only writes not given above: `content.studio_set {project_id,
expected_revision, mode?, kind?, aspects?, models?: {job_kind: model_id | null}}` (kind and aspects go
to `AreaHints`, the rest to `AreaStudio`; on a delivered production a kind or aspects change stands
a redo, §7.7).

### 10.2 MCP tools and their descriptions (gist; ASCII; each ends with its risk tag)

| Tool | Input → answer | Description (gist) |
|---|---|---|
| `jeeta.content.studio_get` | `{project_id}` → `{revision, kind, kind_by, mode, aspects, next, requests, nodes: [{id, state, approved, stale, locked}], edit: {edit_id, revision, base_number, merged, overrides (locks), proposals, conflicts, renders: {key: {material_id, fresh}}, fingerprints, missing}, models, runs (last 50)}` | "Read a production as the studio holds it: its kind, mode (auto, or guided: the person approves each step), formats (aspects), the next node the server expects (next), standing requests, every node's state, the edit document (merged view, the person's locked fields, proposals, conflicts, renders and whether each is fresh) and the effective model per job kind. Read it after every claim and whenever an answer says stale, request_unanswered or node_awaits_person. [risk: READ]" |
| `jeeta.content.edit_plan` | `{project_id, claim_token, request_key, expected_base, kind, aspects, items, captions?, overlays?, voice?, music?, cover?, run_id?}` → `{edit, conflicts, locked_hits, stale_aspects, released?}` | "Write your edit of the production as a new base: the clips in order with their source in and out in integer milliseconds, a stable id per shot (keep the id when it is the same shot: the person's changes are keyed by it), per-format crops, captions, overlays, the narration text and a music marker. Fields the person changed are locked: your value is kept aside and listed in locked_hits; propose a change with jeeta.content.edit_command op propose. A person's change whose clip or line your plan no longer has becomes a conflict the person resolves. Renders of the formats whose result changed become stale. [risk: WRITE]" |
| `jeeta.content.edit_command` | `{edit_id, claim_token, expected_revision, commands}` → `{edit, applied, stale_aspects}` | "Change single fields of the edit: trim, move, remove, replace, caption_edit, frame_set, cover_set, or propose a value for a field the person locked (with a reason in the workspace's language). A locked field is refused (field_locked): propose instead. Only a person locks, unlocks, restores, accepts or dismisses. [risk: WRITE]" |
| `jeeta.content.render_add` | `{project_id, claim_token, request_key, kind: cut\|still\|cover\|proxy, aspect?, item?, edit_revision?, source_material_id?, file_id, run_id?}` → `{material, fresh, fingerprint, stale_aspects, released?}` | "Register a file you rendered and stored with jeeta.studio.file_upload: a cut (one MP4 per format of the edit revision you rendered: H.264, fast start, the format's aspect, short side at least 720 px, the merged duration), a still (one image per photo item and format), a cover image, or a low-resolution proxy of a source for the person's preview. The server reads the file's head and refuses a mismatch by cause. The material's origin, permission and people come from its sources; any generation model your runs declared makes it AI-generated. Deliver only fresh cuts and stills. [risk: WRITE]" |
| `jeeta.content.run_record` | `{project_id, claim_token, request_key, run_id?, node, aspect?, step?, status, tool, model_key?, job_kind?, cost?, inputs?, outputs?, prompt?, params?, summary?, error_code?}` → `{run, node_state, released?}` | "Record work you did at a node, for the person's 'how it was made': the tool, the model (one your key declared), the cost you paid as declared or estimated in minor units and its currency, inputs, outputs and a one-line summary in the workspace's language. Send running when a long job starts, then the same run_id with done, failed or skipped. A done or skipped run completes edit, voice, cover and image. Never send a key or a credential. [risk: WRITE]" |
| `jeeta.content.models_declare` | `{models}` → `{models, defaults, kinds_without_default}` | "Declare the generation models you can call yourself, each with your own key for it, a label, its provider, its job kinds and, when known, its price per unit. It replaces your list; one you leave out is retired. Send an empty list when you have none. Never send an API key or an address. [risk: WRITE]" |
| `jeeta.content.models_list` | `{}` → `{kinds, declared, defaults, revision}` | "Read the models agents declared and the workspace's default per job kind. [risk: READ]" |

Changed tools: `jeeta.content.area_progress` gains `text` (steps 7, 8, 12), `kind` and `aspects`
(step 3 only) and answers `{locked, requests, released?}`; its description adds: "A step the person
edited is locked: your report keeps their text and yours is shown as a proposal. In guided mode the
report that completes a step ends your claim (released): give the area back and wait for the person.
A standing request on an earlier node must be answered first (request_unanswered)."
`jeeta.content.area_claim` answers `studio` (as `studio_get` without runs).
`jeeta.content.area_deliver` describes the new refusals (§10.3). `jeeta.work.pending`'s description
names the `studio` field and the new kind.

### 10.3 Refusals (named reasons)

`CONFLICT` with `details.reason`:

| Reason | Where | Details |
|---|---|---|
| `node_awaits_person` | progress, plan, agent command, render, run, deliver | `node` |
| `node_approved` | same, on an approved node with no request reaching it and not stale | `node` |
| `request_unanswered` | same, for a node after a standing request's node; deliver | `request_id`, `node` |
| `edit_base_changed` | plan | `base_number` |
| `edit_changed` | command | `revision`, `merged` |
| `field_locked` | agent command | `target`, `field`, `value` (the person's) |
| `field_not_locked` | propose | `target`, `field` |
| `override_would_conflict` | person's command | `index`, `overrides` (the person's changes it would break) |
| `too_many_proposals`, `too_many_plans`, `edit_missing`, `area_archived`, `edit_from_later_release` | — | — |
| `edit_conflict_open` | deliver | `count` |
| `render_stale`, `render_missing` | deliver | `index`, `aspect`, `edit_revision`, `current_revision` |
| `render_mismatch` | render | `cause` (`type`, `aspect`, `resolution`, `duration`, `not_fast_start`) |
| `render_revision_unknown`, `aspect_not_in_production`, `item_unknown`, `render_locked` | render | — |
| `render_stale` | render (a revision whose key moved since) | `aspect`, `edit_revision`, `current_revision` |
| `duplicate_material_file` | render (bytes already another material) | `material_id` |
| `aspect_not_for_format` | deliver | `index`, `format`, `aspect` |
| `caption_locked` | deliver | `index`, `text` |
| `proxy_not_postable`, `media_not_postable` | deliver, proposal, piece | `index` (each in its call's own refusal shape: a delivery's version finding, a proposal's item reason, a piece's `VALIDATION` reason with `file_id`; §5.6.6) |
| `proxy_not_an_item`, `material_not_in_area` | plan, command | `index` |
| `model_not_declared` | run | `model_key` |
| `run_not_open` | run (finish) | `run_id` |
| `step_changed`, `node_changed`, `node_not_complete` | step edit, approve | — |

`FORBIDDEN human_required` (a person's command from an agent), `FORBIDDEN agent_required` (`propose`
from a person). `VALIDATION {field, index?}` for every limit of §4.7 and `node_unknown`.

As PR 2 builds them:

- **Delivery.** The studio's refusals are answered at once, before the material and truth checks,
  and are not counted as refused deliveries (the agent fixes them as a malformed request):
  `proxy_not_postable` for every production; `request_unanswered` (the earliest standing request
  with a node), `node_awaits_person` and `caption_locked` on the person's state; and, for a
  production whose document has a base, `edit_conflict_open`, then per version
  `render_missing` (it shows no render of the document and no person's own file; `aspect` is the
  first of the production's that its format takes, `edit_revision` null), `aspect_not_for_format`
  and `render_stale` (the render is not the one registered at its key, or its fingerprint is not
  the current one). A cover image is never a version's render. A production without a document
  delivers as before.
- **Kind.** A plan of another kind than the person's (`hints.kind`) or the document's is refused
  `VALIDATION {field: kind, reason: kind_fixed}`; a step-3 report naming another is kept aside and
  answered `locked: ["kind"]`. The agent's own step-3 kind follows its first plan.
- **The person's formats** win in a plan too: the base takes `hints.aspects`, and the answer says
  `locked: ["aspects"]`. **A plan's formats** win over step 3 after it: the renders are keyed by
  the base's formats, so a step-3 report naming others once a base exists is kept aside and
  answered `locked: ["aspects"]` (the agent changes its formats with a plan); the formats read
  are the person's, else the base's, else step 3's.
- **Steps and nodes.** A step's report is judged by, and answers the requests at, real node ids:
  steps 11–14 of a video (13–14 of a photo) are every format's branch (`versions:{aspect}`), the
  first of them judged by the gates; a step past a legacy production's nodes is its last node's.
- **Runs.** A run's `request_key` is kept on the row, unique in the workspace (a key another
  agent used is `CONFLICT`): use a fresh one per call; the finish takes one of its own. A finish
  names the run's node and aspect (`VALIDATION node not_the_run`). `aspect` is given exactly for
  `versions`. A model's job kind is the one sent, else its only one; a model of several kinds
  needs it (`VALIDATION job_kind required`), one it does not do is `not_of_model`. A finish is
  the key's, needs no live claim, keeps what the start recorded, is never refused by the gates,
  and past one is a record only (§8.1).
- **Archived.** A plan, a render or a run of an archived area is `CONFLICT area_archived`, as a
  command is.
- **Replays.** Every studio tool's key is checked again once the workspace's studio lock is held:
  of two calls racing with one key, the second answers the first's answer. A plan checks its key
  and its claim before it reads any file, and reads the heads of the area's own videos only.
- **Answers.** `edit_command` answers the whole `edit` view (as `studio_get`'s), so `{edit_id,
  revision, base_number}` are in it; `area_progress` answers `{project, locked?, requests?,
  released?}` (each left out when empty); `area_claim` adds `studio`.

### 10.4 Wakes

`WakeReason` gains `content_edited` ("A person changed a content by hand; what follows it may need
redoing.") and `step_approved` ("A person let a content go on to its next step."); stored lists already
drop an unknown code on read (`known_reasons`), so a rollback reads them. Sites (all `CONTENT`, in
person, only when the area needs an agent afterwards; listed in `wake.rs`'s module docs and
`jt_archtest/tests/wake_triggers.rs`):

| Site | Reason |
|---|---|
| `content.area_redo` with a node | `content_revision` |
| `content.edit_command` by a person changing the merged view; `content.step_edit` by a person; a node file of `content.files_add` once shared; `content.studio_set` changing kind or aspects | `content_edited` |
| `content.step_approve` releasing a guided gate; `content.studio_set` to `auto` while a gate stood | `step_approved` |

The settle (45 s), gap (3 min) and hourly cap stay (D46); the waiting node says until when (§3.5).

### 10.5 `work.pending`

- `content_area` gains `studio: {kind, mode, next: {node, aspect?, because: request | first_incomplete
  | kind_undecided | stale | render_due | deliver}, requests: [{id, node?, kind, note?}], stale: [node ids],
  renders_due: [aspect], edit: {edit_id, revision, base_number}?, models}` (present for every area once
  PR 2 is deployed; `kind: undecided` before step 3). `next` is the first that holds: the earliest
  unanswered request's node; the first incomplete node the person did not do; `idea` while the kind
  is undecided (`kind_undecided`: what follows it is not drawn yet, so nothing is delivered); the first stale node;
  an aspect whose render is missing or stale; `deliver`. The list reads what the summaries share
  once per call (the material listing, the brand, the models and their settings); a production no
  studio write touched (no studio record) is summarised with no read at all, a studio one reads
  its document and runs; the summaries read in a bundle of their own, so a summary that cannot be
  made, even by a failed query, leaves `studio` out of its item, never the item or the list
  (§14.1). The claim and the step reports of such a production read its sources only (one
  material each), never the library; the claim reads the workspace's model settings for the
  effective models.
- New agent item `studio_models_declare` (priority 3, cleared by `content.models_declare`): for an
  agent key holding `content.work` while the content module is installed and the key never declared,
  hint "Optional, once: if you call generation models (video, image, voice, music), list them with
  jeeta.content.models_declare so the person can choose defaults; if you call none, send an empty
  list. Nothing else waits on it." Nothing else waits on it indeed: no use case refuses a key that
  never declared (only a run naming a model needs that model declared).
- New person items (priority 2, a person holding `content.manage`, cleared by the panel's own
  writes): `content_step_approval {project_id, node}` and `content_edit_conflict {project_id,
  edit_id}`. Home links them to `/posts?studio={area}&node={node}`.
- `CONTENT_AREA_HINT` gains, before step (5): "(4b) Studio. Read jeeta.content.studio_get. Report
  kind and aspects at step 3 unless the person chose them. For video: write the edit with
  jeeta.content.edit_plan (stable ids, integer milliseconds), record each piece of work with
  jeeta.content.run_record (model and declared cost), render each format yourself and register it with
  jeeta.content.render_add, and deliver only fresh renders. Never change what the person locked:
  propose. Answer standing requests from their node on. In guided mode the server ends your claim
  after each step: give the area back and wait. Use the effective model of each job kind; see
  docs/operations/studio.md." The content module's workflow text (`modules.rs`) gains the same in
  Turkish under step 10.

### 10.6 Paylaşımlar changes

- `PostRow.actions` gains `studio: Option<{project_id}>` (any row of an area, for a viewer holding
  `content.work` or `content.manage`); the panel shows `Stüdyoda aç`.
- New row waits (design 2026-11-19 §2.6), counted in `Seni bekleyen`: `step_approval`
  (`Onayını bekliyor` · `{Adım} adımı onayını bekliyor.` · `Stüdyoda aç`) and `edit_conflict`
  (`Kararını bekliyor` · `Ajan kurguyu yeniden yazdı; senin bir değişikliğin yerini bulamadı.` ·
  `Stüdyoda aç`). Proposals are not waits (D42).
- The mini progress and the stage chips stay as they are (the eight stages).
- As PR 4 builds them: `step_approval` facts `{node}` (since: the completion's time);
  `edit_conflict` facts `{edit_id, count}`; both on the area's `content` row.

### 10.7 The person's side as PR 4 builds it

- **The graph** (`content.studio_graph`): `{project_id, title, revision (the area's: what
  studio_set names), kind (video | photo | undecided), mode, aspects, legacy, delivered, archived,
  nodes, total: [Money], consequence: {unsent: [{row_id, channel, publish_at, status}], published}
  | null (before delivery), actions: {set}, previews}`. A node is `{id, key, aspect, column, lane,
  status, why: {code, facts, until} | null, by: [{kind: agent | person | system, name, you}], locked,
  approved: {by_name, at} | null, line, counts: {items, candidates, duration_ms, sources} | null,
  cost: [Money], actions, row_id, accounts?}`; `Money` is `{amount_minor, currency, estimated}`.
  The undecided production's `?` node has the id and key `undecided` (`why: kind_undecided`).
  Columns: one per stage on lane 0, the format branches in the next column on lanes spread around
  0 (0; -1, 1; -2, 0, 2; …), the publish nodes after them in their branch's lane (a production
  that draws no branch, legacy, puts them one per lane, spread as the branches are, after its last
  stage), a model sub-node in its stage's column on the stage's lane + 2 (+ 1 for each further job
  kind). The publish nodes after delivery and `consequence` are the current package's versions and
  their posts only; an earlier package's are history.
- **Reasons** (§3.5), as the server gives them: blocked `delivery_held` on the format branches
  (facts the first finding); while a file of a file node waits for its share (at `source` its
  sources, elsewhere the person's own files for the node), `files_analysing {material_ids}` while
  one is being analysed, then `files_permission {found, material_ids}` (the person's permission)
  or `files_quality {finding, material_ids}`, each naming that node's files only (a file shared by
  rule leaves the wait, and the node is done); `no_agent` on the node the agent does next, the publish nodes' `no_account_for_aspect
  {aspect}`, a row's blocking wait, `braked`; person's turn `step_approval {node}`, `edit_conflict
  {edit_id, count}`, `capture {request, request_id}`, a row's other waits; stale `upstream_changed
  {node}` (the first node before it whose fingerprint left its basis) or `render_stale {aspect}`;
  waiting `previous {node}` (the first node before it not complete; on a node past the agent's
  next, that next node; a publish node before delivery names its branch, or the last stage when
  the production draws none; `previous` always names a node: the agent's next node itself, while
  no agent is due, waits with `why: null`), `awaits_person_elsewhere {node}`, `kind_undecided`, `starts_at` (`until`
  the area's start), `agent_settle` (`until` the soonest pending wake's send time of an agent that
  takes the content need), `agent_now`, `agent_next` and `agent_late` (`until` the soonest expected
  check-in). `agent_working` is a live claim with the node running, or the node the server expects
  next and not complete.
- **Actions** (§3.6), for a person holding `content.manage` on an area not archived: `ask
  {package_revision}` on every stage and branch; `approve {fingerprint}` whenever the node waits
  for the person (a guided completion, whether the person's changes lock it or not) and on a
  complete node not the person's and not approved, never on `source` or a skipped node;
  `edit_text {steps}` on `idea`, `script`, `text`;
  `commands {edit_id, expected_revision}` on `edit`, `voice`, `cover`, `image` only once there is a
  document (never on a composed production, §2.3); `model {expected_revision}` on a model sub-node; `upload {project_id, node_id}`
  (the `content.files_add` target `node`, §7.4) on `source` and `material`, and on `image`,
  `cover` and `versions:{aspect}` once there is a document, for a viewer who also holds
  `materials.work` and is an owner or a manager in person.
- **Who** (`by`, `history[].who`): `{kind, name, you}`, `you` true when the person is the viewer
  (from the session's user; no member's id is said). A node a person's own file made (an own cut
  or still at a branch, an own cover) names the person of its upload run; a `cover` node or a
  branch every render of which is the person's own file names only the person (a person's change
  of a field of the agent's cover, its image still the agent's, names both). A file the store
  cannot sign now (gone from it, as after a restore whose database is newer than its files)
  shows with `url: null`: the posts list, the graph and a node's files still read. An own cover holds the
  `cover` node as the person's (locked), and a node's `files` list each file once.
- **The node** (`content.studio_node`): `{node, steps: [{step, at | null, note, output, text,
  edited: {by_name, at} | null, proposal: {output, text, at} | null}] (every step of the node's
  span, reported or not), edit: {edit_id, revision, base_number, aspects, items: [{id,
  material_id, in_ms, out_ms, label, frames, candidates: [{id, material_id, kind, model}], pick,
  removed, missing, locked: [field]}] (the removed after the live item before them in the base),
  captions: [{…, locked}], overlays: [{…, place, aspects, locked}], voice: {text, locked} | null,
  music: {label, start_ms, end_ms, source} | null, cover: {item, at_ms | material_id, locked} |
  null, duration_ms, proposals (as stored: {id, target, field, value, reason, by, at}), conflicts:
  [{id, target, field, snapshot, at, cause}], renders} | null (document nodes and branches),
  media: {material_id: {material_id, mime, title, url, width, height, duration_ms, ai_generated,
  by}} (a source shows through its live proxy, with the proxy's `mime`; `url` is `null` when the
  viewer lacks `materials.work` or the file cannot be signed now, and the read stands), files,
  choices (the area's video sources: never a proxy or one of the studio's renders), history: [{at, who, code, facts, model, cost}], total, requests: [{id,
  kind, note, by_name, at, answered_at}], model: {job_kind, stage, used: {key, label, provider,
  deviation} | null, choice, production} | null, preview_expires_at}` (`preview_expires_at`: when
  the addresses end, `null` when none was signed; one lifetime, §5.6). The node read reads the
  document's log only for a document node's history. A graph or node read builds this area's rows
  only (no list of the workspace's areas), so its cost does not grow with their number. Targets are the server's
  `{kind, id}` (§4.3). `VALIDATION node_unknown` for an id the graph has not.
- **The writes' answers and refusals**: `studio_set` → `{revision, dropped: {requests: [{id,
  node, note}], nodes: [id]}}` (`VALIDATION aspects invalid`, `kind kind_fixed`, `models
  model_unknown`, `CONFLICT studio_changed {revision, settings: [mode | kind | aspects |
  models]}`): its precondition is the settings it touches, not the area's every revision; a
  setting another write changed after `expected_revision` (`AreaStudio.changed` keeps the
  revision each last changed at) refuses it by name with the area's current revision, and an
  agent's report that changes none of them (every step but a kind or formats at step 3, and a
  plan's formats) never does. A change of kind or formats by the person drops the person's
  standing requests at a node the production no longer draws and those nodes' records
  (approvals, guided completions), and says what it dropped for the panel to tell the person;
  the agent's writes (a plan, a step-3 report) and a source added or taken away (an inferred
  kind) drop the records only (`gates::settle`): the person's requests stay, hold nothing while
  their node is gone and hold again if it comes back. Every gate, standing request and the
  delivery ignore a node id the pipeline lacks, and the stored records the readers without a
  pipeline judge (the guided gate, `needs_agent`, the work items, the rows' waits) never name
  one;
  `step_edit` → `{revision, step, redo}` (`CONFLICT step_changed {step, at}`, `VALIDATION step
  one_action | invalid`, `text not_for_step`, `proposal none`, `unlock not_locked`). Every write of
  the person's (`studio_set`, `step_edit`, a person's `edit_command`) runs all its checks before it
  takes posts back, and takes them back only when it really changes the delivered content: a value
  equal to the stored one writes nothing (the same revision, `redo: false`), a proposal equal to
  it is only closed. A hand change approves its node only once the node is complete, and a step
  node only once every step of its span is reported (the person may write a completing step
  first: a photo's caption before steps 7 and 8, step 6 before 3 to 5): a step or field set
  before then is locked as the person's, and the agent still finishes the node. `edit_changed`
  carries the current `merged` view on every path (the person's command is checked before any
  post is taken back, as the agent's under the lock);
  `step_approve` → `{revision, released}` (`CONFLICT node_changed {node, fingerprint}`,
  `node_not_complete {node}`, `VALIDATION node_id node_unknown`; the approval covers the node as
  the person saw it, which is the guided completion it lets go on; the nodes one write completed
  wait as one: approving one approves the others that write completed and that still wait, so a
  production with no document, whose step 10 completes `edit`, `voice` and `cover`, asks once); `models_default_set` → as
  `content.models_list` (`CONFLICT settings_changed {revision}`, `VALIDATION defaults
  model_unknown`; a kind left out keeps its default, `null` takes it away).
- **Requests** (§7.2): `area_redo` with `node` (one of the graph's: `VALIDATION node
  node_unknown`) stands an item `{id, node, kind: note, note, by, at}`; without one, an item with
  no node. Either drops the steps from the node's first step on (step 1 without a node) but the
  person's, and clears the approvals and guided completions of that node and every later one. The
  redo's `node` is the earliest a standing item reaches (none when one is for the whole content),
  kept current as the agent answers them. A hand change of a delivered production stands an item
  `{kind: edited, node, note: null}`: the cause is data, and the redo's `note` stays the person's
  own latest words (empty when they wrote none; `redo_note` is then left out of the agent's item).
- **Legacy** (§2.3): a person's own settings (mode, models, approvals, requests) leave a production
  legacy; only the agent's studio writes (a kind or formats at step 3, a plan, a run) end it. A
  legacy production's graph draws no `versions:{format}` branches yet.
- **Guided mode on every open production**: a legacy or a composed production records the agent's
  completions as a documented one does (a legacy one without a basis) and waits at each. A
  production with no edit document gives its document nodes the steps they share (step 10 to each
  of a video's, 10 and 11 to a photo's `image`; a legacy production, which draws no branch, gives
  its one document node every step from 10 on) and completes them by the last of those steps, a
  done run or the delivery while its package stands, so a guided completion never stops the agent
  inside a node it still reports; its format branches complete at step 14, or by the delivery
  while no redo stands. Every node a report completes waits, one approval each.

## 11. Panel

### 11.1 Addresses

`/posts?studio={area_id}[&node={node_id}]`: Paylaşımlar draws the studio in place of the table
(the header, agent line and drawers stay), with a back control `‹ Paylaşımlar` to
`/posts?content={area_id}`. `location.ts` gains `studio` and `node` (`closedPlace` keeps them); a node
selection is a new history entry. Home items, the new waits and the post panel's `Stüdyoda aç` link
here. Ayarlar gains `section=models`.

### 11.2 Anatomy (desk ≥ 1024 px, as `Main.dc.html` and `Hat.dc.html`)

1. A header line: `Paylaşımlar › Stüdyo`, the title (the area's), a segmented control `Otomatik` /
   `Ben yöneteyim`, the kind word (`Video` / `Fotoğraf`) and the aspect chips (`Dikey 9:16 · Yatay
   16:9`), which open a small popover to change them (person with `content.manage`); the
   production's total (`Toplam {tutar}`).
2. The canvas (full width), the side panel (360–420 px) beside it when a node is selected.
3. Nothing else: no tabs, no legend text (the pill words are the legend).

### 11.3 The canvas: `@xyflow/react`

Decision (D33): **`@xyflow/react` 12 (React Flow, MIT)** over a hand-rolled layout. Reasons: the
owner's reference is n8n's canvas, whose behaviour (drag to pan, wheel and pinch to zoom, fit to
view, keyboard focus of nodes, touch) React Flow gives tested and maintained; the panel has none of it
today (no pointer or gesture code beyond Radix). Cost, and how it is contained:

- Size: about 55 KB gzipped with its dependencies *(assumption: to be measured with `vite build` in
  PR 5)*; the panel's main chunk is already 1.3 MB minified and nothing is lazy today. The studio is
  loaded with `React.lazy` and `vite.config.ts`'s `manualChunks` gains `canvas` for `@xyflow`, `d3-*`,
  `zustand` and `classcat`, so the table page never loads it.
- Tests: jsdom has a no-op `ResizeObserver` (`src/test/setup.ts`), under which React Flow cannot
  measure nodes; the server's layout gives every node a fixed size, passed as the node's `width` and
  `height`, so nodes render measured and visible in tests, and edges are checked on the pure layout
  function. A `DOMMatrixReadOnly` stub is added to `setup.ts` for its transforms.
- Use: read only (`nodesDraggable={false}`, `nodesConnectable={false}`, `elementsSelectable`), three
  custom node types (`stage`, `model`, `publish`), straight edges with arrows, dashed for models,
  `fitView` on load, `minZoom` 0.4, `maxZoom` 1.5, no minimap. Positions: `x = column × 240`, `y = lane
  × 80` on a desk; on a phone (< 640 px) the grid is transposed (columns become rows, branches sit
  side by side) so the page scrolls downward (D32).
- Accessibility: each node is a focusable button, `aria-label="{Adım}: {durum}"`, Enter opens it; a
  visually hidden ordered list mirrors the nodes for screen readers.
- Licences recorded (§11.9).

### 11.4 The node panel

Top to bottom, only what the node has (owner's mockups):

1. Title (`Kurgu`), the status pill and, for a waiting or blocked node, its sentence with its one
   action (§3.5).
2. Preview: the player (§11.5) for `edit`, `voice`, `cover`, `versions:*`; the pick with the aspect's
   crop for `image`; the step's text for step nodes (editable in place: `content.step_edit`).
3. The node's own list: clips (`ClipList`, §11.5), candidates (`Candidates`), per-aspect crops
   (`CropEditor`), captions (inline text rows).
4. The agent's proposal, one box: `Ajan öneriyor: {…}` with `Uygula` and `Bırak`; a conflict box:
   `Bu değişikliğin artık yerini bulamıyor` with `Koru` and `Bırak`.
5. `Ne değişsin?`: one input (1–2000 characters), `Gönder`; after sending, the node shows the request
   under the input (`İsteğin ajana iletildi · {wait sentence}`). On a delivered production the
   consequence line of design 2026-11-19 §2.7.1 sits above the input, and above the first hand change.
6. Two quiet buttons in one row: `Kendi kurgumu yükle` / `Kendi fotoğrafımı yükle` / `Dosya ekle`
   (by node) and `Bu adımı onayla` (only when `actions.approve`).
7. `Nasıl üretildi`: the history (§8.2), the node's cost and, at the bottom, the production's total.
8. On a `publish:{row_id}` node: the existing post panel (`DetailPanel`) instead of all of the above.
9. On a `model:*` node: the model panel (§9.6).

### 11.5 Clip list and player: own components

Decision (D34): **plain own components, no `@xzdarcy/react-timeline-editor`**. The manual editing the
owner asked for is list-level; a timeline editor brings a time-scaled multi-track drag model the
studio does not use, a single maintainer, its own pointer handling to make accessible and phone-ready,
and a second dependency. The panel already has what the list needs (Radix Slider, buttons, inputs).

- `ClipList.tsx`: one row per merged item: the poster frame, the label, `0:04–0:11`, the maker badge
  (`Ajan`, `Sen kırptın`, `Sen taşıdın`, `Sen değiştirdin`), a two-thumb slider for head and tail
  (Radix Slider over the source's duration, 100 ms steps, arrow keys), move up and down buttons and a
  drag handle (pointer), `Kaldır` (×) with `Geri al` on removed rows, `Değiştir` (opens Dosyalar to pick
  an area material), and the lock state with `Kilidi aç` in the row's menu. Every change calls
  `content.edit_command` with `expect` values and updates optimistically; a conflict answer re-reads.
- `EditPreview.tsx`: the two-element sequential player of §5.7, with play/pause, a scrubber over the
  merged duration and the aspect switch (one chip per aspect).
- `CropEditor.tsx`: a draggable, resizable rectangle locked to the aspect over the picked image,
  keyboard-movable, `frame_set` on release.
- `Candidates.tsx`: the candidates side by side, `Sen seçtin` / `Ajan seçti`, a click picks (`replace`).

### 11.6 Models in Ayarlar

`SettingsSheet` gains a fourth section `Modeller` (`section=models`): one line per job kind with a
select of the live declared models (label · provider · price) and `Ajan seçsin` (none). Read with
`content.models_list`, written with `content.models_default_set`. A workspace whose agents declared
nothing reads `Ajanların henüz model bildirmedi.` and nothing else.

### 11.7 States

| State | Shows |
|---|---|
| Loading | grey nodes in the production's kind's shape; the panel's skeleton |
| Error | `Stüdyo yüklenemedi.` with `Yeniden dene` |
| A new production | `source` and `idea`, the rest `Bekliyor`; the agent line (`Ajan şimdi başlıyor.` or when) |
| Kind undecided | `source → idea → ?` with `Ajan biçimi seçince devamı görünür.` |
| Waiting | the node's sentence with its time (§3.5) |
| Blocked | red ring, its sentence and one action |
| Legacy production | the data-backed nodes; the clip list absent; no notice text |
| Archived or gone | `Bu içerik artık listede değil.` with `Kapat` |
| 640–1023 px | the canvas full width, the node panel a right sheet (≤ 420 px) |
| < 640 px | the transposed canvas full screen; the node panel a bottom sheet (90 % height) with `‹ Stüdyo` |

Polling: the graph is read again every 5 s while a node is `agent_working` or a wake is pending,
every 30 s otherwise, never while the tab is hidden (TanStack Query `refetchInterval`); signed preview
addresses are refreshed 5 minutes before `preview_expires_at` (§5.6).

### 11.8 Permissions in the panel

As design 2026-11-19 §2.10: the server's `actions` decide; a content member without `content.manage`
sees the studio and no input; without `materials.work` there are no previews (the format icon) and no
upload buttons; a viewer with only `social.*` has no `Stüdyoda aç`.

### 11.9 Files, i18n, licences

- New: `rust/panel/src/api/postsStudio.ts`; `src/pages/posts/studio/{StudioView, StudioCanvas, nodes,
  layout, NodePanel, ClipList, EditPreview, CropEditor, Candidates, History, AskBox, ModelPanel,
  queries, words}.tsx|ts` with tests; `src/test/postsStudio.ts` fixtures (fictional). Changed:
  `PostsPage.tsx` (lazy `StudioView` when `place.studio`), `posts/location.ts`, `posts/DetailPanel.tsx`
  (`Stüdyoda aç`), `posts/SettingsSheet.tsx` (Modeller), `posts/words.ts` (the two waits),
  `lib/workItems.ts`, `vite.config.ts`, `src/test/setup.ts`.
- i18n: a namespace `postsStudio` in `tr.json` and `en.json` (the panel's two locales, parity test):
  `title` (`Stüdyo`), `back`, `mode.auto` (`Otomatik`), `mode.guided` (`Ben yöneteyim`), `kind.video`,
  `kind.photo`, `aspect.9x16` (`Dikey 9:16`), `aspect.16x9` (`Yatay 16:9`), `aspect.1x1` (`Kare 1:1`),
  `aspect.4x5` (`Dikey 4:5`), `node.*` (`Ham çekim`, `Fotoğraflar`, `Fikir`, `Senaryo`, `Malzeme`,
  `Kurgu`, `Ses ve altyazı`, `Kapak`, `Görsel`, `Metin`, `Paylaşım`), `status.*` (§3.2), `why.*`
  (§3.5), `ask.*` (`Ne değişsin?`, `Gönder`, `İsteğin ajana iletildi`), `upload.*` (`Kendi kurgumu
  yükle`, `Kendi fotoğrafımı yükle`, `Dosya ekle`), `approve` (`Bu adımı onayla`), `proposal.*`
  (`Ajan öneriyor:`, `Uygula`, `Bırak`), `conflict.*` (`Koru`, `Bırak`), `clip.*` (`Ajan`, `Sen kırptın`,
  `Sen taşıdın`, `Sen değiştirdin`, `Kaldır`, `Geri al`, `Değiştir`, `Kilidi aç`), `preview.*` (`Son
  hâli`, `Taslak önizleme`), `history.*` (`Nasıl üretildi`, `Toplam`, `yaklaşık`, one key per history
  code), `models.*` (`Modeller`, `Modeller ajana bağlıdır.`, `Bu içerik için`, `Varsayılan`, `Ajan
  seçsin`, `Ajanların henüz model bildirmedi.`, the seven job kind words), `empty.*`, `error`, `gone`;
  `postsPage.waits.step_approval` and `.edit_conflict`; `postsPage.actions.studio` (`Stüdyoda aç`). The
  render test `ownerWords.test.tsx` mounts the studio over fixtures holding every node, status, wait,
  history code and refusal, and fails on the forbidden words (`sürüm` included).
- Licences: `docs/operations/licenses/` gains the full licence texts of what the panel bundles anew,
  named as the existing ones (`<package>-<licence>.txt`, copyright header then the text, copied from the
  pinned package): `xyflow-react-MIT.txt`, `xyflow-system-MIT.txt`, `zustand-MIT.txt`,
  `classcat-MIT.txt`, and one `d3-<name>-ISC.txt` per d3 package in the lockfile (`d3-drag`,
  `d3-selection`, `d3-zoom`, `d3-interpolate`, `d3-color`, `d3-dispatch`, `d3-ease`, `d3-timer`,
  `d3-transition` *(assumption: the exact set is read from `pnpm-lock.yaml` in PR 5)*). No server crate
  is added.

## 12. The agent's side: `docs/operations/studio.md` (outline)

Written in PR 2, for a content agent; ASCII command examples; every tool named is permissive-licence.

1. **What Jeeta does and does not do**: Jeeta keeps the sources, the edit document, the renders, the
   runs and the person's locks; the agent downloads, analyses, decides, renders and pays. No key is
   ever sent to Jeeta.
2. **The flow at a glance**: claim → `studio_get` → nodes in order (`next`) → report steps → plan →
   render → register → record runs → deliver; guided mode; requests; locks and proposals.
3. **Downloading sources**: `jeeta.studio.material_preview` (a signed address, whole-file `GET`, up to
   200 MB); keep files per material id; never re-upload a source.
4. **Looking at footage cheaply**: shot boundaries with PySceneDetect (BSD-3-Clause), a word-timed
   transcript with faster-whisper or whisper.cpp (MIT), silence with Silero VAD (MIT), faces for
   framing with MediaPipe (Apache-2.0), beats with librosa (ISC) or beat_this (MIT); one compact text
   inventory per clip, images only at decision points. Not to use: ultralytics YOLO (AGPL-3.0),
   InsightFace models (non-commercial), madmom models (CC BY-NC-SA), aubio (GPL-3.0), Essentia
   (AGPL-3.0), Remotion (paid licence).
5. **Writing the edit**: item ids stable per shot; integer milliseconds; crops per format from the
   face track; captions from the transcript (≤ 200 characters, at most two lines), in the workspace's
   language, never naming an event, place or client the materials do not come from (the delivery's
   text check reads them).
6. **Rendering with ffmpeg** (the agent's build and its licence are the operator's; H.264 is fine,
   P8): H.264 High, yuv420p, AAC 128 kb/s, `-movflags +faststart`, 1080 × 1920 (9:16), 1920 × 1080
   (16:9), 1080 × 1080 (1:1), 1080 × 1350 (4:5), ≤ 200 MB; captions burned from an ASS file made from
   the cues with the workspace's brand fonts (Bricolage Grotesque, Figtree: OFL, `jeeta.studio.brand_get`);
   voice and music mixed in; one file per format of one edit revision; an example `filter_complex`
   for trim, concat, crop and scale; proxies at 540 px.
7. **Registering**: `jeeta.studio.file_upload` then `jeeta.content.render_add`; what each
   `render_mismatch` cause means and how to fix it.
8. **Recording runs and costs**: one run per piece of work, the model key as declared, the cost in
   minor units as charged or estimated (say which); `running` then `done` for long jobs.
9. **Models**: declare with `jeeta.content.models_declare` at the first run and when they change; use
   the effective choice; when you must use another, record it (the person sees it).
10. **Photos**: candidates, picks, crops, stills; never overwrite the person's pick.
11. **What the person did**: locked fields, proposals, conflicts, standing requests, guided mode;
    every refusal of §10.3 with what to do.
12. **The block for the content agent's standing instructions** (to paste after deploy 2, and again
    after deploy 3 when guided mode exists):

```text
Studio (video and photo productions):
1. After jeeta.content.area_claim, read jeeta.content.studio_get and work the node it names as next.
   At step 3 report kind and aspects unless the person chose them.
2. Video: download the sources (jeeta.studio.material_preview), analyse them on your side, write the
   edit with jeeta.content.edit_plan (stable item ids, integer milliseconds), render every format with
   your ffmpeg (H.264, faststart), store each file with jeeta.studio.file_upload and register it with
   jeeta.content.render_add for the edit revision you rendered. Photo: write candidates, picks and crops
   the same way and register one still per item and format.
3. Record every piece of work with jeeta.content.run_record: tool, model (as declared with
   jeeta.content.models_declare), declared cost and currency, a one-line summary in the workspace's
   language. Use the effective model of each job kind.
4. Never change what the person changed: it is locked. If it matters, propose with
   jeeta.content.edit_command op propose and a short reason.
5. A standing request names a node: redo from that node, keeping what the person locked.
6. When an answer says released or node_awaits_person, stop: the person approves, and you are woken.
7. Deliver only fresh renders; if area_deliver refuses, fix what it names and deliver again.
```

## 13. Migration, gating, rollback

### 13.1 Migration `0058_content_studio`

Additive; nothing an existing row holds is read or changed; every statement guarded; forced RLS
with the tenant policy on every table (as 0053); `workspace_id` in every key.

| Table | Columns and rules |
|---|---|
| `studio_edits` | `workspace_id`, `id`, `project_id`, `kind` (`video`/`photo`), `revision > 0`, `base_number >= 0`, `data jsonb` (object, `octet_length(data::text) <= 262144`, `data->>'revision'` = `revision`, `data->>'kind'` = `kind`), `created_at`, `updated_at`; PK `(workspace_id, id)`; unique `(workspace_id, project_id)`; FK `(workspace_id, project_id)` → `studio_production_projects (workspace_id, id)` |
| `studio_edit_log` | `workspace_id`, `edit_id`, `revision`, `actor jsonb`, `commands jsonb` (array, 1–20), `base_number`, `fingerprints jsonb` (object, by render key), `duration_ms` (the merged length after the revision, which a cut of it must match, §5.2), `at`, `redacted_at`; PK `(workspace_id, edit_id, revision)`; FK to `studio_edits`; trigger `studio_edit_log_append_only` refusing every update but one redaction per row (§4.9) and every delete |
| `studio_runs` | as §8.1 with checks: `node` and `job_kind` in their lists, `aspect` in the four keys, `step` 1–14, `status` in four, `cost_minor` (0–10^12) and `currency` (`^[A-Z]{3}$`) and `cost_basis` all null or all set, `redacted_at`, `finished_at` set exactly when the status is not `running`, an agent's run names its connection and a person's its user alone, text lengths; PK `(workspace_id, id)`; FK `(workspace_id, project_id)` → areas; unique `(workspace_id, request_key)`; index `(workspace_id, project_id, started_at)`; trigger `studio_runs_finished_fixed` refusing any change to a finished row but one redaction (its prompt, `params` and summary cleared, §4.9) |
| `studio_models` | as §9.2; `api_key_id` → `api_keys (id)`; `kinds text[]` non-empty, every element in the list; `price_*` all null or all set, `price_minor` 0–10^12; unique `(workspace_id, api_key_id, key)` |
| `studio_model_settings` | `workspace_id` PK → `workspaces`, `data jsonb` (object), `revision > 0`, `updated_at` |

Pins that move: `MIGRATIONS = 58`, `TABLES_AFTER_ALL = 121` (`jt_pg/tests/migrations.rs`), archtest
`all_tables = 124` (`studio_rules.rs`), `sql_scoping` and `check_rls` see the five tables, the
newest-first down list starts with 0058 (run twice); `project_tables_down` gains the two tables that
reference areas.

Keys and locks: every foreign key is `NO ACTION`, as the studio's neighbours
(`studio_production_projects`, `studio_materials`) are, so a workspace, area or API key that has
studio rows cannot be deleted while they stand (nothing deletes those today; a purge would erase
the studio's rows first, in the keys' order, the log's and runs' triggers letting their redaction
through, never a delete). `studio_models.api_key_id` references `api_keys (id)` alone, since
`api_keys` has no `(workspace_id, id)` key and this migration changes no existing table: the row's
own `workspace_id` with forced RLS, and the repository's check that the key is the workspace's,
keep it in its tenant. No `lock_timeout` is set, as 0055 sets none: the `share row exclusive`
locks the foreign keys take on `workspaces`, `api_keys` and `studio_production_projects` last the
migration's transaction only.

Down (`0058_content_studio.down.sql`): refuses, before anything changes and under `app.platform`,
while anything a person did is in the tables: an edit document holding an override or a person's
own render (`renders.*.by = "person"`), a run with a person actor, or the workspace's default
models (the owner's choice); it says to export first. Otherwise it drops the triggers, indexes and
the five tables. It is never a rollback step for binaries (§13.4).

Migration `0059_content_studio_redaction` (PR 2, 0058 being deployed and frozen; the tables are
still empty): the check `studio_runs_redacted_rule` (`redacted_at is null or` prompt, `params` and
summary all null); `studio_runs_finished_fixed` refusing a redaction undone on any row;
`studio_edit_log_immutable` letting the redaction through only when the new commands equal
`studio_log_redacted(old)`, the database's copy of `jt_studio::edit::redact_commands` (two
functions, `studio_log_redacted` and `studio_log_redacted_value`, which the down drops); and
`studio_edits_data_rule` at `octet_length(data::text) <= 786432`, the text of a base of 128 KiB and
a person's layer of 128 KiB of canonical JSON with the rest (`MAX_STORED_EDIT_BYTES` 320 KiB in the
domain, 384 KiB at the port). Its down refuses while a stored document is past 0058's bound and
otherwise puts 0058's rules back. Pins: `MIGRATIONS = 59`, the down list starts with 0059; deploy
2 expects schema 59.

### 13.2 New tolerant fields on existing documents (no migration)

`ProductionProject.studio: Option<AreaStudio>` (§2–§9), `AreaHints.kind`, `AreaHints.aspects`,
`AreaStep.text`, `.edited`, `.proposal`, `RedoRequest.node`, `.items`, `Composition.studio`; and, in PR 1,
`#[serde(flatten)] unknown: BTreeMap<String, Value>` on `ProductionProject`, `AreaStep`, `RedoRequest`,
`AreaHints` and `PackageVersion` (and on the new `AreaStudio`, `EditDocument` and `ModelSettings`), so
a binary rolled back past a later PR writes the fields it does not know back unchanged (the pattern of
`Material::unknown`, D47). The new enums (`StudioKind`, `Aspect`, `StudioMode`, `JobKind`, `RedoKind`)
are closed: a later PR that adds a value must make its readers tolerate it before writing it.
`ProjectSource` reads tolerantly (a field a later release adds is passed over instead of making
the area unreadable); `content.area_redo` keeps the standing `items` and the redo's unknown fields
when a note is written again. `ContentPackage`, `AreaClaim`, `AreaProgress` and the types inside
the edit document (`EditBase`, `Item`, `Override`, `StudioRender`) drop a field they do not know:
PR 2–4 add none to them, and a release that does adds the type's `unknown` map first; a document
of a newer `schema` is never written by an older build (§4.7). **The rule:** a release that adds a
field to one of these types (or to `Cue`, `Overlay`, `Voice`, `Music`, `Candidate`, `Proposal`, the
other inner types of the edit document) either makes that type tolerant first (its own `unknown`
map, in a release before the one that writes the field) or bumps `EditDocument.schema` (for the
document's inner types), so an older build reads such a document and never writes it. PR 2 adds
one field, `StudioNodeRecord.done`, a type of the area document that a rollback to PR 1 drops on
its next write of the area: the cost is a guided gate forgotten, which errs towards letting the
agent go on (PR 1 enforces no gate anyway); PR 2 gives `StudioNodeRecord` its `unknown` map, so
what PR 4 adds there survives a rollback to PR 2 or 3. The repositories keep times to the
microsecond, and the fakes do the same.

### 13.3 Module gating and permissions

Every new `content.*` use case is the `content` module's (`gating_module`'s `content` arm; none joins
`SHARED_PAGE_USE_CASES`: the studio is production, which needs the content module);
`studio.file_stream` and `studio.file_stream_abort` join `studio_module`'s materials list. No new permission (as K-D16): agents use
`content.work`, persons `content.manage` (+ `materials.work` for files and previews), model defaults
owner or manager. No `CAPABILITY_EXEMPT` entry.

### 13.4 Rollback limits

| After | Rollback by | What stays or is lost |
|---|---|---|
| PR 1 | 0058's down first, then revert: the binary before PR 1 (`e3db95ef`) refuses to start on a database with migration 58 applied, so reverting the binary alone leaves it down; the down only while PR 2 never ran (it refuses once a person's work is in the tables) | nothing reachable used the tables |
| PR 2 + PR 3 | stop and fence the release; in one transaction run `0059_content_studio_redaction.down.sql` and delete migration 59's row from `_sqlx_migrations` (0058 stays); then start PR 1's binaries (`docs/operations/deployment.md`, "Content studio 0059"). PR 1's migrator refuses a database with a migration it does not know (`VersionMissing`), so with 0059 applied PR 1 does not start: the down first. The down refuses while a stored document is larger than 0058's bound (262144 bytes of text): export `studio_edits` and decide with the owner first | edit documents, runs and models stay, unread; renders stay compositions (unknown role) and keep every cascade; the new wake reasons are dropped on read; PR 3 makes no QuickTime material (only PR 4's `source` target takes the type): its `video/quicktime` files stay as stored files the older build can neither read nor serve (its `limit` refuses the type) and nothing references; files promoted from parts keep a header padded to 4096 bytes, which the older build reads (it refuses only a longer one); staged uploads (`.{upload}.part` in each tenant's directory) are never removed by the older build (its repair takes only `.tmp`, its orphan sweep only file ids): remove them by hand, `find <files dir>/<workspace> -name '.*.part' -delete`; a guided completion's `done` is dropped by PR 1's next write of the area, which lets the agent go on |
| PR 4 + PR 5 | revert to PR 3's binaries | the area fields are kept by PR 1's `unknown` maps; guided gates and locks are not enforced by the older binary (it reads them as unknown); standing node requests read as whole-content redos (`note`), which errs safe |
| PR 5 alone | revert (panel only) | none; the server answers as before |

- **Rolling PR 4 back to the PR 2 release (d2abdc4f)**: the areas keep what the person wrote
  (`hints`, the studio's mode, models and records, the redo's items with their `node` and the
  steps' `edited` and `proposal`), which the older release reads tolerantly, but it no longer
  honours them: its `content.area_redo` clears every step of the current attempt, the person's
  edited steps included, and its step reports replace a step the person set instead of keeping
  the report as a proposal. A person's hand changes made before the rollback are therefore lost at
  the next redo or report after it. Nothing else is lost: the documents, runs and renders are the
  PR 2 schema's.
- **Rolling back past #470 (PR 4)**: the stored areas keep `own_files` and `changed`; the older
  release reads them as unknown fields and writes them back unchanged, so nothing is lost. It does
  not count a person's own files as the area's, though: a delivery that shows a person's own cut,
  cover or photo is refused `material_not_in_area` until the release is rolled forward again.
- **The schema stays at 59**: #470 and the panel (PR 5) add no migration (`rust/migrations` ends
  at `0059_content_studio_redaction`), so either rolls back without a down.

## 14. Test plan

### 14.1 Server

Pure (`jt_studio/tests/edit.rs`, `media_head.rs`): every limit and strict parsing; the merge
(table-driven: each override field over a base, order, `insert`, removal and restore, an erased
material); re-plan re-applies every override; each conflict cause (item, cue, overlay, anchor) and
keep/drop; proposals only on locked fields, accept and dismiss, superseded; agent versus person layer
for every op; field-level preconditions; fingerprints per aspect (a trim stales all, a crop one, a lock
none); determinism (the same log replayed gives the same merged view and fingerprints); the head
readers over fixtures (rotation 90/270, fragmented MP4, `moov` after `mdat`, JPEG with EXIF, PNG, WebP
VP8L/VP8X, truncated files read as unknown).

Repos (`jt_pg/tests/studio_edit_repos.rs` and the fakes' contract in `jt_testkit/tests`): RLS scoping,
the append-only log and the fixed finished run (triggers), the area FK, unique per area, the size
check, model uniqueness per key, migration up/down twice, the down's refusal with an override and with
a person's run.

Use cases (`jt_app/tests/studio_graph.rs`, `studio_edit.rs`, `studio_renders.rs`, `studio_runs.rs`,
`studio_models.rs`, `studio_person.rs`; one test per rule):

- graph: every node of each kind and each status of §3.2 from facts (table-driven); `why` codes with
  their `until` from wake rows; publish nodes before and after delivery map the post rows' statuses;
  legacy productions (video and photo) build without a document; one read per kind (the fake counts
  reads: no N+1 over nodes, slots or materials).
- edit: plan, re-plan, commands per actor, `field_locked`, claim required for agents, none for persons,
  `edit_base_changed`, `edit_changed` only when a precondition fails, ledger and log rows per call.
- renders: each kind; every `render_mismatch` cause; the composition's sources, binding, people,
  `depicts`, share and origin (an AI clip source, a run with `voice`, none); `reused`; **erasing a source
  redacts the render; revoking a source's permission clears the render's; a face added to a source
  reaches the render** (the cascades of composed posts, through `invalidate_material_productions` and
  `propagate_markers`); the render is never an analysis item; proxies refused as post media.
- freshness and delivery: `render_stale`, `render_missing`, `aspect_not_for_format`, `caption_locked`,
  `edit_conflict_open`, `request_unanswered`, `node_awaits_person`; a production without a document
  delivers as today.
- requests and gates: `area_redo` with a node keeps earlier steps and locked steps, clears later
  approvals, withdraws unsent posts, wakes only when the area needs an agent; answering by step, plan,
  command and run; guided mode ends the claim on each completing write and refuses the next node; an
  approval wakes `step_approved`; switching to auto wakes; approval pins in auto mode and a request
  unpins; person edits count as approved; a hand change after delivery stands an `edited` redo and
  withdraws.
- steps: a locked step survives the agent's report (proposal kept), survives an earlier report's drop,
  `step_changed`, accept/dismiss/unlock.
- files: the `node` target per node, the person-upload rule (shared by rule; a face waits for `İzin
  ver`), the person's render locks the aspect (`render_locked`), `video/quicktime` only for `source`.
- runs: running then done, `run_not_open`, `model_not_declared`, deviation, totals per currency.
- models: declare replaces and retires, an empty list clears the item, defaults only by owner or
  manager, the effective choice order, a revoked key's model unavailable.
- work.pending: the `studio` field's `next` for each case of §10.5; `studio_models_declare`; the two
  person items listed only to persons.

Files (`jt_files/tests/serve.rs`): `preview` answers `206` for each range form, `416` past the
end, `200` for several ranges, `Accept-Ranges`, the cache header within the address's life, the
preview pool apart from providers' (a full preview pool never delays a provider read), a preview and
a provider read of the same file each with turns of their own, providers and devices still get whole,
checked `200`s, an expired or wrongly signed address `404`; the disk store (`jt_files/tests/
studio_files.rs`) streams a 200 MB video holding at most a chunk in memory (what came before is on
disk while the next chunk is asked for), refuses 200 MB + 1 and a mismatched type; `studio.file_stream`
itself (`jt_app/tests/studio_files.rs`, `jt_panel_http/tests/studio_http.rs`): its checks, replay,
permission and person, the raw body over HTTP; and in parts: two and three parts, a gap, an overlap
and a repeated part, a changed total, type or name, a part too large, the limit by declared total
and by real bytes, a replay after finishing (the person's alone), another person's part, the caps
(also under twelve first parts at once) and the stale uploads' cleanup (best effort: a staged upload
that cannot go never stops retention); a complete upload finished by its next request, a promoted
file whose record failed adopted on retry, `upload_busy` from the part's start, two first parts of a
key at once never mixed, giving an upload up, the stream turns, the idle and deadline bounds (a paused
clock), an MP4 whose major brand is QuickTime's, a first part of another type refused before a byte
is kept; the disk store begins an upload before its parts, stages apart from the files, one writer
at a time, refuses a part of another file, repeats its last step, and promotes without a copy (the
staged file's inode is the stored one's); and the route over the disk store with chunked bodies that
say no length (`bin/jeeta/tests/studio_stream_disk.rs`).

### 14.2 Journeys (`jt_app/tests/journeys.rs`)

| Journey | Walks |
|---|---|
| `raw_footage_becomes_two_formats_and_keeps_the_persons_trim` | person uploads 3 clips to `source` → shared by rule → agent claims, steps 1–9, plan (9:16 and 16:9), runs with a model and cost → person trims clip `c2` (override) → agent re-plans keeping the id `c2` → the trim is re-applied → renders of both aspects → deliver → posts on Instagram (9:16) and a Facebook Page (16:9) → published |
| `a_renamed_clip_is_a_conflict_not_a_loss` | person trims `c2` → agent re-plans without `c2` → conflict, delivery refused → `Koru` → the clip is back with the trim → render → deliver |
| `guided_mode_stops_after_each_step` | `Ben yöneteyim` → step 6 report ends the claim → not in check-in → approve → woken (`step_approved`) → … → versions fresh → approve → deliver |
| `a_request_at_the_cover_redoes_only_the_cover` | delivered → "Ne değişsin?" on `cover` → unsent posts withdrawn, earlier steps and the edit kept → agent's progress at step 11 refused `request_unanswered` → cover run → re-render → deliver |
| `a_manual_trim_after_delivery_takes_the_posts_back` | delivered and scheduled → trim → redo `edited` → posts withdrawn → renders stale → agent woken (`content_edited`) → re-render → deliver |
| `a_photo_carousel_with_the_persons_own_pick` | photo production → agent candidates → person uploads own photo for item 2 → picked and locked → agent re-plans (pick kept, proposal left) → stills per aspect → deliver as carousel |
| `an_old_production_opens_in_the_studio` | a package delivered before PR 2 → graph with steps, versions by format, posts; "Ne değişsin?" on `script` works |
| `a_source_erased_takes_its_render_with_it` | a person erasure of a person in a source → the render redacted → the version blocked `material_removed` |

### 14.3 MCP and panel HTTP

`jt_mcp/tests/studio_mcp.rs`: each tool over MCP, descriptions ASCII with risk tags, refusals carry
their `reason`; `jt_panel_http/tests/studio_http.rs`: each route, the person/agent split (an agent's
key on a panel-only route is refused), the twin parity of `studio_get`, `edit_command` and
`models_list` (`jt_archtest/tests/twin_parity.rs` gains them).

### 14.4 Architecture and pins

| Pin | Change |
|---|---|
| `jt_app/tests/catalog.rs` | 337 → 351 |
| `jt_mcp/tests/registry.rs` | `TOOLS.len()` 260 → 267; `content.*` permissions; ASCII and risk tags |
| `jt_archtest/tests/twin_rule.rs`, `m4_productisation.rs` + `fixtures/m3_surface.json` | the 14 rows (`POST_M4_ADDED`, `POST_M4_PANEL_ONLY`) |
| `jt_archtest/tests/gate_rule.rs` | `EXEMPT_IDS` gains the 14 ids |
| `jt_archtest/tests/wake_triggers.rs` | the sites of §10.4 |
| `jt_archtest/tests/dependency_boundaries.rs` | no crate depends on an ffmpeg, video or model-provider crate (G6) |
| `jt_pg/tests/migrations.rs`, `studio_rules.rs` | §13.1 |
| `jt_mcp/tests/work_mcp.rs`, `jt_panel_http/tests/work_http.rs` | the `studio` field and the three kinds |

### 14.5 Panel (Vitest + Testing Library)

- `StudioView.test.tsx`: the header (mode switch calling `studio_set`, aspects popover), the canvas from
  a fixture of each kind (nodes visible with their pill words, edges from the layout), click → address
  `node=`, desk side panel / tablet sheet / phone bottom sheet (`matchMedia`), loading, error, gone,
  legacy, kind undecided, polling intervals.
- `layout.test.ts`: logical grid → pixels, the phone transposition, branches and sub-nodes.
- `NodePanel.test.tsx`: each node kind's sections; the ask box (`area_redo` with `node`, the consequence
  line on a delivered production); upload per node (`files_add` target `node`); approve with the
  fingerprint; proposal and conflict boxes; the publish node mounts `DetailPanel`; the model panel.
- `ClipList.test.tsx`: trim with the slider and keys, move by buttons and keys, remove and `Geri al`,
  replace, caption edit, unlock; each sends `expect`; an `edit_changed` answer re-reads.
- `EditPreview.test.tsx`: sequential play over a stubbed `HTMLMediaElement` (in and out points honoured,
  next element preloaded), crop transform, captions at their times, render preferred when fresh.
- `CropEditor.test.tsx`, `Candidates.test.tsx`, `SettingsSheet` Modeller, `PostsPage` waits and
  `Stüdyoda aç`.
- `i18n/parity.test.ts` and `ownerWords.test.tsx` over the studio fixtures.

## 15. Pull requests

### 15.1 In order

| PR | Branch | Scope | Depends on | Ships alone because |
|---|---|---|---|---|
| 1 | `feat/studio-store` | 0058 and its down; the `unknown` maps of §13.2 and the new tolerant fields (types only, nothing writes them); `jt_studio::edit` (document, limits, merge, commands, fingerprints) and `jt_studio::media_head`; ports `studio_edits`, `studio_runs`, `studio_models` (+ settings) with pg repos, fakes and contract tests; `WakeReason::{ContentEdited, StepApproved}` (produced nowhere yet). Files: `rust/migrations/0058_*`, `crates/domain/jt_studio/src/{edit,media_head}.rs`, `crates/jt_app/src/ports/{studio_edits,studio_runs,studio_models,production_projects,wake}.rs`, `crates/adapters/jt_pg/src/repos/studio/{edits,runs,models}.rs`, `crates/jt_testkit/src/fakes/studio_*.rs`, `crates/jt_testkit/src/studio_edit_contract.rs` | — | no catalog row, route or tool reaches the tables; the tolerant fields change no behaviour and make every later rollback keep the studio's data |
| 2 | `feat/studio-agent` | `content.studio_get`, `edit_plan`, `edit_command` (both actors), `render_add` (compositions, origin, head checks, proxies), `run_record`, `models_declare`, `models_list`; `area_progress` (`text`, `kind`, `aspects`, locked steps, request answering, guided gates), `area_claim` answer, `area_deliver` checks and the text check over captions, overlays and voice; `work.pending` `studio` and `studio_models_declare`; hints, tool descriptions, the workflow text; `docs/operations/studio.md`. Files: `crates/jt_app/src/usecases/content/studio/{mod,nodes,deliver,edit,renders,runs,models,gates}.rs`, `content/{areas,delivery,mod}.rs`, `usecases/{work,modules}.rs`, `catalog.rs`, `crates/adapters/jt_mcp/src/tools/content.rs`, `jt_panel_http/src/routes/content.rs` (the twin routes) | 1 | additive for agents: every input is optional, and the gates and locks fire only on state a person sets (PR 4); a production without a document delivers as before |
| 3 | `feat/studio-preview-files` | `FileStore::preview_url` and `read_range_stream` (port, disk store, default); `serve.rs` purpose `preview` with Range, its pool and cache header; `studio.file_stream`; `video/quicktime` for sources with `media_not_postable`; M-D41 and M-D60 amended in the 2026-11-03 spec. Files: `crates/adapters/jt_files/src/{lib,serve}.rs`, `crates/jt_app/src/ports/files.rs`, `usecases/studio/files.rs`, `jt_panel_http/src/{lib.rs,routes/studio.rs,routes/mod.rs}` | 1 (none in code; ordered for the pins) | nothing signs a preview address before PR 4; the streaming route is unused until PR 5 |
| 4 | `feat/studio-person` | `content.studio_graph`, `studio_node` (previews signed `preview`), `studio_set`, `step_edit`, `step_approve`, `models_default_set`; `area_redo` `node` and `RedoRequest.items`; `files_add` target `node`; the hand-change-after-delivery redo; the wake sites of §10.4; `PostRow.actions.studio` and the two waits; the person work items. Files: `content/studio/{graph,person}.rs`, `content/{areas,compose,posts}.rs`, `usecases/{wake,work}.rs`, `jt_panel_http/src/routes/content.rs` | 2, 3 | **paired with PR 5** (one deploy): the two new row waits point at `Stüdyoda aç`, which PR 5 draws |
| 5 | `feat/studio-panel` | §11 whole: the studio view, canvas (`@xyflow/react`, lazy `canvas` chunk), node panel, clip list, preview, crops, candidates, Modeller, the post panel's `Stüdyoda aç`, home links, i18n tr/en, licence files, tests | 4 (API); can be built against the fixtures of §10–§11 alongside PR 4 | paired with PR 4 |

### 15.2 Deploys and what can run in parallel

Deploy 1: PR 1. Deploy 2: PR 2 + PR 3; then the content routine's studio block (§12) is pasted, so
agents start writing documents, runs and renders and declare their models (the owner sees renders as
the table's covers and nothing else changes). Deploy 3: PR 4 + PR 5: the owner gets the studio; the
routine block is re-pasted with the guided-mode lines. PR 2 and PR 3 are built in parallel after PR 1;
PR 5 starts once the read shapes of §3.1, §10.2 and §11 are fixed, alongside PR 4. No feature flag (as
K-D25): each server PR is inert until the next one uses it, and the panel switches in one step.

### 15.3 Verifying on production

| After | Check (owner key over MCP, and the panel) |
|---|---|
| Deploy 1 | `tools/list` and the catalog unchanged; areas read and save as before (a round trip keeps an unknown field) |
| Deploy 2 | `jeeta.content.models_declare` then `models_list`; on a test production: `edit_plan`, `render_add` of a cut (a wrong aspect refused by cause), `run_record`; `studio_get.next` moves; `area_deliver` refuses a stale render and takes a fresh one; the post goes out as before; a provider address asked with `Range: bytes=0-1023` still answers `200` with the whole file; a part of about 32 MB refused through Cloudflare (a gap, `upload_offset`) arrives as the server's `409`, or the client's rule (§5.6.5) is what the panel relies on |
| Deploy 3 | a `206` for a preview address with `Range: bytes=0-1023` (PR 4 signs the first ones); `/posts?studio=` draws the test production; a trim previews at once, wakes the agent within a minute (`agents.wakes`), the render turns stale and is replaced; `Ben yöneteyim` stops after Fikir; a legacy production opens; the phone layout scrolls and the sheet opens |

### 15.4 Deliberately left out

| Left out | Why |
|---|---|
| Platform cover parameters (Instagram `thumb_offset`, TikTok cover timestamp) | the publishers send none today; touching them is publisher work with its own review (TikTok's audited app); the cover is kept as a timeline offset, ready for it |
| A YouTube publisher | none exists; the 16:9 branch says where it can go (D44) |
| Source files above 200 MB | the store, the 30-minute read deadline and the disk are sized for 200 MB; raising it is its own decision with a disk quota |
| HEIC photos | the library refuses them today; the agent can convert a person's HEIC only once it can be stored |
| Audio files in Jeeta (voice, music) | P1 puts mixing on the agent; previews of voice come with the render (D15) |
| A manual voice re-take, keyframes, transitions, speed | not asked; the clip list is the manual surface |
| OTIO / FCPXML export | no reader asked for it; the document is plain JSON an exporter can read later |
| Server-side crop of a person's photo | P1: stills are the agent's; the browser shows the crop at once |
| Declared costs into Bütçe | D27 |
| A person's own photo with no document or as a new last item (§6.3: "with no document yet it creates one", "without `item` it becomes a new last item") | there is no person's `insert` command yet: the document takes a person's item only back from a conflict (`conflict_keep`). PR 4 takes a person's photo as the pick of a named item of an existing document; making a document, or a new item, is its own domain change |
| A person's own file for a branch or the cover of a production with no document | the composed and legacy productions have no document whose renders could hold it; their branches show the package (§2.3). The file can go to `source` or `material` |
| A person starting an edit document on a composed production (a pick or a crop on slides `studio.post_render` made) | the composed images are not renders: a base would make the delivery demand stills (`render_missing`) and stale what was delivered. On a production with no document the person's freedom is the step texts, approvals and requests; the graph offers no `commands` there (§10.7) |

## 16. Decisions taken here

| # | Decision | Why |
|---|---|---|
| D1 | The studio is a node layer over the unchanged 14 steps; voice and cover share step 10 and complete by runs. | P9 forbids a second pipeline; renumbering steps would break agents, stored areas and the eight-stage dots. |
| D2 | Closed node keys per kind; node ids with aspect or row suffixes; legacy areas show data-backed nodes only. | One id grammar for routes, requests and the canvas; P9's "whatever nodes their data supports". |
| D3 | Aspect is its own dimension beside `PostFormat`; the person's choice sits in `AreaHints` and wins. | Formats and aspects are different questions (a Reel is 9:16, a feed post may be 1:1 or 4:5); hints already hold the person's choices. |
| D4 | Integer milliseconds. | Below a frame at 60 fps, the unit of captions and of the existing MP4 reader; no float drift between preview and render. |
| D5 | One edit document per production, living across redos. | Hand work must outlive "Düzenleme iste" (P3). |
| D6 | Base plus overrides keyed by target and field; conflicts kept until the person decides. | "Never silently dropped"; the merge stays deterministic and testable. |
| D7 | One command list; the actor decides the layer; agents are refused on locked fields. | One way for both (P3, P9); agents can fix one field without a re-plan. |
| D8 | Proposals only on locked fields. | On a free field the agent just changes it; proposals are for what the person owns. |
| D9 | Field-level preconditions for commands; plans compare base numbers only. | The agent's background work never fails a person's trim; two editors never overwrite unseen. |
| D10 | A studio log table is the history; the ledger stays the audit. | `LedgerFilter` has no subject filter; the history needs per-node reads. |
| D11 | Renders are compositions with roles unknown to `Role`. | Every cascade of composed posts (erasure, permission, markers, area membership, no analysis) applies at once, in this build and every rollback target. |
| D12 | A render is AI-generated when a source is or a declared generation run fed it. | M-D6 makes origin the server's; the runs are the only record of generation (P5). |
| D13 | Renders take their sources' permission and markers and are not analysed again. | As compositions; the server cannot see inside the file either way (the trust of M-D37); faces are caught on the sources and generated clips. |
| D14 | Render freshness by per-aspect fingerprints; other staleness is advice. | Exact where the bytes matter (what is posted), cheap elsewhere; the agent may confirm a node still fits. |
| D15 | The browser previews from sources; voice and music only in renders; no audio stored. | A manual change shows at once without a render; storing audio would add a media type, retention and a mixer. |
| D16 | Range only for a new `preview` purpose with its own pool and 60-minute addresses; M-D41 amended. | Seeking needs ranges; providers keep checked whole files; previews never slow a publish. |
| D17 | A streaming upload route; 200 MB kept; MOV taken for sources only. | Base64 JSON of large files fails on phones; phones record MOV; posts keep the published-media rules. |
| D18 | Photo uses the same document (items with candidates, pick, crops); stills are the agent's. | One model and one command list for both kinds; P1 rules out server crops. |
| D19 | "Ne değişsin?" is `content.area_redo` with a node; the redo record holds every standing request. | One standing-request record for the post panel and the studio (P9). |
| D20 | A request is answered by work at its node; later work is refused until then. | P10: the server, not the prompt, keeps the order. |
| D21 | A person-set step is locked, survives the agent's reports and the drop of later steps. | P3; the drop rule would otherwise erase the person's script. |
| D22 | In guided mode the completing write ends the claim. | Gates that need agent discipline fail silently; a released area is not offered until approved. |
| D23 | Approval pins a node in both modes; the person's own work counts as approved. | "A post a person approved stays as it is unless a person asked" extended to steps; no self-approval clicks. |
| D24 | Person writes on an area check node-level preconditions, not the area revision. | Every agent report moves the revision; a person would conflict every few seconds. |
| D25 | Own files for a node go through `content.files_add` (target `node`) with the person-upload rule. | One way for a person's files into work, and the face/name rule stays where it is. |
| D26 | Runs: running then finished once; declared model required; deviation recorded, not refused. | P5's record must be true; refusing a model the agent really used would hide it. |
| D27 | Declared costs do not feed Bütçe. | Unenforceable after the fact, the agent's word in any currency, double counting with `spend_record`, connector totals stay clean. |
| D28 | A dedicated model registry per API key, not capabilities. | `capability.declare` needs `capabilities.manage`; verification nags; closed kinds; models are not things Jeeta acts through. |
| D29 | Seven closed job kinds, open models. | Nodes need to know where a kind attaches; a new model must need no release (P6). |
| D30 | Effective model: production, then workspace, then the agent's. | P6's two levels; "none" leaves the agent free. |
| D31 | Sub-nodes from runs, else the effective choice; a missing model blocks nothing. | Shows what was used, or what will be; Jeeta cannot know a model is needed. |
| D32 | The server gives status and a logical grid; the panel places and transposes on phones. | "The server computes status; the panel only draws"; a vertical flow scrolls naturally on a phone. |
| D33 | `@xyflow/react` for the canvas, lazily loaded, fixed node sizes. | Pan, zoom, pinch and focus done and maintained; isolated chunk; testable in jsdom without measuring. |
| D34 | Own clip-list components, no timeline-editor package. | The manual edit is list-level; smallest thing, existing Radix parts, accessible and phone-ready. |
| D35 | No "sürüm" on screen: `Biçimler`, `3. kez`. | The owner-words rule of design 2026-11-19 beats the mockup's word. |
| D36 | The cover is a timeline offset plus an optional still; not sent to platforms yet. | Publishers send no cover today (§15.4). |
| D37 | A person-edited caption (step 12) is enforced at delivery; titles are not. | The caption is what goes out; the title is a preview line. |
| D38 | Delivery's text check reads captions, overlays and the voice text. | They are words that go out inside the video; P9 keeps the truth check. |
| D39 | No new permission; model defaults need owner or manager. | New scopes need new keys (K-D16); the choice spends the business's money. |
| D40 | Every studio use case is the `content` module's; `file_stream` the library's. | Production needs the content module; uploads are the library's. |
| D41 | No feature flag; inert server PRs; PR 4 and PR 5 deploy together. | The waits PR 4 adds point at a view PR 5 draws. |
| D42 | Edit conflicts block delivery and are a row wait; proposals block nothing. | A conflict is the person's work at risk; a proposal is an offer. |
| D43 | Story, Reel and TikTok take 9:16; feed and carousel take 1:1, 4:5, 16:9. | The platforms' displays; refusing early beats a post that crops badly. |
| D44 | A 16:9 branch posts only where a publisher takes it; the graph says when none does. | YouTube has no publisher; X takes images only. |
| D45 | Kind: the person's, the agent's at step 3, then inferred from hints and sources. | The graph needs a shape before step 3 without guessing silently. |
| D46 | The wake's settle, gap and cap stay. | They protect the routine's limits; the page says the time. |
| D47 | PR 1 adds unknown-field maps to the area documents before any studio field is written. | `ProductionProject` drops unknown fields today; a rollback would erase the person's locked text. |
| D48 | Polling every 5 s while an agent works, 30 s otherwise. | The page must show the agent's progress without a push channel the panel does not have. |
| D49 | The merged view always holds: a plan that breaks the person's clip turns their change a `range` conflict; a command that would is refused; an accepted proposal is checked as the person's own command. | D9 forbids refusing a plan for the person's work, and a render of a clip that runs backwards cannot exist. |
| D50 | The log and a finished run take one redaction each (texts out, stamped); nothing is ever deleted. | A person named in a caption or a prompt can be erased without dropping the triggers that keep the history true. |

## Appendix A. Facts checked in the code (`e3db95ef`)

| Fact | Where |
|---|---|
| 14 steps, 240-character step output, one claim per area with a 30-minute lease | `jt_app/src/ports/production_projects.rs:61-69`, `usecases/content/areas.rs:98-124` |
| A report of step *n* drops every later step | `ports/production_projects.rs:401-411` |
| `ProductionProject` keeps no unknown field; `Material` and `Composition` do | `ports/production_projects.rs:272-342`; `jt_studio/src/material.rs:271-275`; `jt_studio/src/compose.rs:810-829` |
| `Known<T>` reads an unknown role or frame without failing | `jt_studio/src/compose.rs:740-797` |
| Composition cascades: erasure, permission, markers | `usecases/studio/library/productions.rs:483-560, 644-662` |
| A composed material is never analysed | `usecases/studio/library/intelligence.rs:340-344`; `usecases/work.rs:611-613` |
| `area_redo` clears all steps, withdraws unsent posts, wakes only when the area needs an agent | `usecases/content/areas.rs:213-300` |
| A material production's output must be AI-generated | `usecases/studio/library/productions.rs:382-390` |
| The signed route serves whole files only (`200`, `no-store`), three purposes, turns 3/8/96 | `adapters/jt_files/src/serve.rs:26-78, 230-313` |
| A file part is read unchecked and "never served" | `ports/files.rs:78-107`; spec 2026-11-03 M-D41 |
| Covers and agents' looks are `device` addresses, 30 minutes | `usecases/content/posts.rs:2102-2108`; `library/intelligence.rs:409-418` |
| Media types and limits: JPEG, PNG, WebP, GIF 25 MB; MP4 200 MB; PDF; no MOV | `usecases/studio/files.rs:16-49`; spec 2026-11-03 M-D60 |
| Panel upload body 280 MB (base64 JSON); MCP request body 280 MB | `jt_panel_http/src/lib.rs:88-90`; `jt_mcp/src/http.rs:23` |
| The MP4 reader knows duration and creation time only | `jt_studio/src/mp4.rs:1-50` |
| YouTube, Pinterest, Google have no formats; X feed images only | `jt_studio/src/posts.rs:255-271, 312-329` |
| No publisher sends a cover | no `thumb_offset`, `cover_url` or cover timestamp in `jt_meta`, `jt_tiktok` sources |
| `capability.declare` needs `capabilities.manage`; closed capability kinds | `jt_app/tests/capabilities.rs:76`; `jt_capability/src/kind.rs:188-254` |
| Spend modules | `jt_capability/src/budget.rs:300-301` |
| The ledger lists by action, actor and connection, not by subject | `ports/mod.rs:477-489` |
| Wake settle 45 s, gap 3 min, 20 an hour; unknown reasons dropped on read | `ports/wake.rs:23-31, 469` |
| `work.pending`'s content item carries `redo_note` | `usecases/work.rs:200-205, 663` |
| Module gating and the shared page list | `jt_app/src/gate.rs:59-172` |
| Pins: catalog 337, MCP tools 260, migrations 57, tables 116, archtest tables 119 | `jt_app/tests/catalog.rs:528`; `jt_mcp/tests/registry.rs:279`; `jt_pg/tests/migrations.rs:48,57`; `jt_archtest/tests/studio_rules.rs:240` |
| Panel: no lazy route, vendor chunking, no-op `ResizeObserver`, locales tr and en, Radix Slider present | `rust/panel/src/App.tsx`, `vite.config.ts`, `src/test/setup.ts`, `src/i18n/languages.ts`, `package.json` |
| Paylaşımlar keeps its whole place in the address | `rust/panel/src/pages/posts/location.ts` |
