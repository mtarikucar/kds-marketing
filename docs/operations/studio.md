# The content studio: the agent's side

For a content agent that carries a production area (a content of the content module) through the
studio: the edit of a video or a photo set, the renders, the record of what was done, the models.
The design is `docs/superpowers/specs/2026-11-29-icerik-studyosu-design.md`; this page is what an
agent does with it. Code: `rust/crates/jt_app/src/usecases/content/studio/` (the use cases),
`rust/crates/domain/jt_studio/src/edit.rs` (the edit document and its rules),
`rust/crates/domain/jt_studio/src/media_head.rs` (the file-head reader), migration
`0058_content_studio`.

## 1. What Jeeta does and does not do

Jeeta keeps the sources, the edit document, the renders, the runs and the person's locks. The
agent downloads, analyses, decides, renders and pays: Jeeta runs no model, cuts no video and draws
no frame. No key, password, provider address or credential is ever sent to Jeeta; no tool takes
one.

## 2. The flow at a glance

1. `jeeta_content_area_claim` (its answer carries `studio`, as `jeeta_content_studio_get` without
   the runs), then `jeeta_content_studio_get` whenever an answer says `stale`,
   `request_unanswered` or `node_awaits_person`.
2. Work the node the server names in `next` (`{node, aspect?, because}`): `request` (a person's
   standing request names that node), `first_incomplete`, `kind_undecided` (the kind is not
   known yet: report it at step 3), `stale`, `render_due` (a format's
   render is missing or stale) or `deliver`.
3. Report the 14 steps as before with `jeeta_content_area_progress`; at step 3 send `kind`
   (`video` or `photo`) and `aspects` (`9x16`, `16x9`, `1x1`, `4x5`) unless the person chose them
   (`aspects_by_person`, `kind_by: person`). Once you wrote a plan, its formats hold: change them
   with a new plan (a step 3 naming others is kept aside, `locked: ["aspects"]`). Until the kind
   is known the production stops at `idea` and `next` stays there: report it at step 3.
4. Video: write the edit with `jeeta_content_edit_plan`; photos: the same tool with candidates,
   picks and crops. Fix single fields with `jeeta_content_edit_command`.
5. Render each format yourself, store the file with `jeeta_studio_file_upload` and register it
   with `jeeta_content_render_add` for the edit revision you rendered.
6. Record each piece of work with `jeeta_content_run_record`.
7. Deliver with `jeeta_content_area_deliver`, each version showing the fresh render of its
   format.

Nodes, in order. Video: `source`, `idea` (steps 1-6), `script` (7-8), `material` (9), `edit`,
`voice`, `cover` (the three share step 10), `versions:{aspect}` (11-14). Photo: `source`, `idea`,
`material`, `image` (10-11), `text` (7, 8 and 12), `versions:{aspect}` (13-14). `edit`, `voice`,
`cover` and `image` complete by a `done` (or, for `voice` and `cover`, `skipped`) run of the node
recorded at or after your last change of its fields; a format's branch completes by a fresh
render.

## 3. Downloading sources

`jeeta_studio_material_preview` gives a signed address for one material: a whole-file `GET`, up to
200 MB. Keep the files on your side by material id and never upload a source again: the edit names
sources by their material id, and the server checks every clip against its source's length.

## 4. Looking at footage cheaply

Turn each clip into one compact text inventory and look at images only where a decision needs
them:

- shot boundaries: PySceneDetect (BSD-3-Clause);
- a word-timed transcript: faster-whisper or whisper.cpp (MIT);
- silence: Silero VAD (MIT);
- faces, for framing: MediaPipe (Apache-2.0);
- beats: librosa (ISC) or beat_this (MIT).

Do not use: ultralytics YOLO (AGPL-3.0), InsightFace models (non-commercial), madmom models
(CC BY-NC-SA), aubio (GPL-3.0), Essentia (AGPL-3.0), Remotion (paid licence).

## 5. Writing the edit

`jeeta_content_edit_plan {project_id, claim_token, request_key, expected_base, kind, aspects,
items, captions?, overlays?, voice?, music?, cover?, run_id?}` writes your whole edit as a new
base:

- `expected_base` is `edit.base_number` of the last read (0 for the first plan): a plan over a
  base that moved is refused `edit_base_changed`.
- Integer milliseconds everywhere: `in_ms` and `out_ms` are positions in the source; `start_ms`,
  `end_ms` and `at_ms` positions in the output. A clip lasts at least 100 ms, inside its source.
- Keep each item's `id` (`[a-z0-9_-]{1,32}`) the same for the same shot, and each caption's and
  overlay's for the same line: the person's changes are keyed by them, and a renamed id turns
  them into conflicts the person must resolve. Ids are never erased: never put a person's name,
  or anything else about a person, in one (`c1`, `k2`, `intro` are fine).
- Crops are per format, in permille of the source frame (`{x, y, w, h}`, `w` and `h` at least
  50), from the face track.
- Captions come from the transcript: at most 200 characters and one line break each, in the
  workspace's language, never naming an event, place or client the materials do not come from;
  the delivery's text check reads captions, overlays and the narration as it reads a post's
  text.

```text
jeeta_content_edit_plan {
  "project_id": "...", "claim_token": "...", "request_key": "plan-1",
  "expected_base": 0, "kind": "video", "aspects": ["9x16", "16x9"],
  "items": [
    {"id": "c1", "material_id": "...", "in_ms": 0, "out_ms": 4000, "label": "Opening",
     "frames": {"9x16": {"x": 280, "y": 0, "w": 440, "h": 1000}}},
    {"id": "c2", "material_id": "...", "in_ms": 1200, "out_ms": 6200, "label": "Detail"}
  ],
  "captions": [{"id": "k1", "start_ms": 0, "end_ms": 1800, "text": "First line"}],
  "cover": {"item": "c1", "at_ms": 500}
}
```

The answer is `{edit, conflicts, locked_hits, stale_aspects, locked?}`: the document as it now
stands (its merged view, the person's locks, proposals, conflicts, renders and the fingerprint of
each render key), the person's changes your plan turned into conflicts, your values for fields
the person locked (kept aside), and the formats whose render the plan made stale.

`jeeta_content_edit_command {edit_id, expected_revision, claim_token, request_key?, commands}`
changes single fields: `trim`, `move`, `remove`, `replace`, `caption_edit`, `frame_set`,
`cover_set`, and `propose` for a field the person locked. Up to 20 commands, applied together or
not at all.

### What a finished reel needs

`jeeta_content_area_deliver` refuses a video version until its edit has all of these; fix the edit,
render again, deliver again.

| Refusal | What is missing |
|---|---|
| `opening_empty` | an overlay or a caption that starts in the first 3 seconds: the hook, in words |
| `captions_missing` | captions, when a clip's transcript or the narration speaks |
| `cover_missing` | `cover` on the edit, or a registered `cover` render of the format |
| `music_unlicensed` | `music.rights` with where the licence comes from, or no music |
| `source_watermarked` | another source: this one carries another platform's mark. Ask for the original |

- **Script.** Write the scenes with their seconds before cutting: 0-3 s what stops the thumb, then
  one thing per scene, then how it ends. 15 to 30 seconds is usual.
- **Transcript.** Complete a video's analysis with `transcript` (`{language, segments: [{start_ms,
  end_ms, text}]}`), `length_ms` and `watermark`. Captions are cut from it, and
  `jeeta_studio_materials_list {q}` finds a file by what is said in it.
- **Voice.** Nobody speaks in the footage: narrate it (`voice.text`, mixed in at render, and
  captioned), or let overlays carry the story.
- **Safe area.** On 9:16 keep words and faces out of the top 14 %, the bottom 35 % and the outer
  6 %: 1080 x 1920 leaves x 65-1015, y 270-1248. In ASS: `PlayResX 1080`, `PlayResY 1920`,
  `Alignment 2`, `MarginV 690`, `MarginL 65`, `MarginR 65`.
- **Cover.** The profile cuts it to 3:4: keep the subject and the title in the middle 1080 x 1440.
- **Shorts from a long video.** A source of a minute or more: read its transcript, pick 3 to 5
  passages that stand alone, and make each its own production with its own hook and day.
- **Trial.** A version may carry `trial: true` on an Instagram reel: shown first to people who do
  not follow the account, for an opening or a subject you are not sure of. The account needs 200 followers
  (`trial_not_available`).
- **No footage.** Good real photos make a reel: each held 2 to 3 seconds with a slow move.

```text
ffmpeg -loop 1 -t 3 -i p1.jpg -vf "scale=2160:3840:force_original_aspect_ratio=increase,\
crop=2160:3840,zoompan=z='1+0.0008*on':x='iw/2-(iw/zoom/2)':y='ih/2-(ih/zoom/2)':d=90:s=1080x1920:fps=30" \
  -frames:v 90 -c:v libx264 -pix_fmt yuv420p p1.mp4
```

## 6. Rendering with ffmpeg

The agent's ffmpeg build and its licence are the operator's; H.264 is fine. One file per format of
one edit revision: H.264 High, `yuv420p`, AAC 128 kb/s, `-movflags +faststart`, 1080 x 1920
(9:16), 1920 x 1080 (16:9), 1080 x 1080 (1:1), 1080 x 1350 (4:5), at most 200 MB stored, and
in practice at most about 70 MB (see section 7). Burn the
captions from an ASS file made from the cues, with the workspace's brand fonts (Bricolage
Grotesque and Figtree, OFL; `jeeta_studio_brand_get`); mix the voice and the music in.

Trim, join, crop and scale two clips into a 9:16 cut:

```text
ffmpeg -i c1.mp4 -i c2.mp4 -filter_complex \
  "[0:v]trim=start=0:end=4,setpts=PTS-STARTPTS,crop=iw*0.44:ih:iw*0.28:0,scale=1080:1920[v0]; \
   [0:a]atrim=start=0:end=4,asetpts=PTS-STARTPTS[a0]; \
   [1:v]trim=start=1.2:end=6.2,setpts=PTS-STARTPTS,crop=ih*9/16:ih,scale=1080:1920[v1]; \
   [1:a]atrim=start=1.2:end=6.2,asetpts=PTS-STARTPTS[a1]; \
   [v0][a0][v1][a1]concat=n=2:v=1:a=1[v][a]; [v]subtitles=captions.ass[vs]" \
  -map "[vs]" -map "[a]" -c:v libx264 -profile:v high -pix_fmt yuv420p -c:a aac -b:a 128k \
  -movflags +faststart cut-9x16.mp4
```

A proxy for the person's preview: H.264/AAC, fast start, short side at most 540 px, at most
25 MiB per minute of its length, the source's length (within 100 ms):

```text
ffmpeg -i source.mov -vf "scale=-2:540" -c:v libx264 -crf 28 -c:a aac -b:a 96k \
  -movflags +faststart proxy.mp4
```

## 7. Registering

Store the file with `jeeta_studio_file_upload`, then register it. The site sits behind a proxy
that refuses any request body over 100 MB, so a base64 upload (`content.kind: bytes_base64`,
the file a third larger as text) works up to about 70 MB of file: keep renders under that (a
lower bitrate, `-crf 23` or above, for long cuts), or put the file at a public address of your
own and send it as `content: {"kind": "source_url", "url": "https://..."}`, which Jeeta fetches
itself (up to 200 MB):

```text
jeeta_content_render_add {"project_id": "...", "claim_token": "...", "request_key": "cut-9x16-7",
  "kind": "cut", "aspect": "9x16", "edit_revision": 7, "file_id": "...", "run_id": "..."}
```

`kind` is `cut` (needs `aspect`, `edit_revision`), `still` (`aspect`, `item`, `edit_revision`),
`cover` (`aspect`) or `proxy` (`source_material_id`). The server reads the file's head and
refuses, `CONFLICT render_mismatch` with a `cause`:

| `cause` | Meaning and fix |
|---|---|
| `type` | a cut or proxy is `video/mp4`; a still or cover `image/jpeg` or `image/png` |
| `aspect` | width over height is not within 1 % of the format's, rotation applied, or the head names no size: render at the sizes of section 6 |
| `resolution` | the short side is under 720 px (a proxy's over 540 px), or a proxy's head names no size |
| `duration` | a cut's length is off its revision's by more than 250 ms or 1 % (a proxy's off its source's by more than 100 ms) |
| `size` | a proxy is over 25 MiB per minute of its length: encode it smaller (`-crf 28`) |
| `not_fast_start` | the `moov` box comes after `mdat`: add `-movflags +faststart` |

Also refused: `render_revision_unknown` (no such revision), `aspect_not_in_production`,
`item_unknown`, `render_locked` (the person's own file holds that format: propose in the history
instead), `render_stale` (the revision's render key is not the edit's any more: render the
current revision). The same request key replays; the same bytes again answer the same material
(`reused`).

The material is a composition of the edit's materials: its origin, binding, share permission and
people come from them. It is AI-generated when anything it shows was generated: a source that is
AI or is among the outputs of a generation run (done or running, any attempt), or a generation
run at `edit`, `voice`, `cover` or `image` of this attempt that names no outputs while that part
of the edit still has a value (a narration you voiced stays AI after you fix a caption). When in
doubt it is AI. Erasing a source takes the render with it. A cover image
(`cover`) may be registered while the edit chooses no cover: it stands for the cut; a stale one is
never a reason to render the cut again (`stale_aspects` names formats only).

## 8. Recording runs and costs

One run per piece of work: `jeeta_content_run_record {project_id, claim_token, request_key,
run_id?, node, aspect?, step?, status, tool, model_key?, job_kind?, cost?, inputs?, outputs?,
prompt?, params?, summary?, error_code?}`.

- `tool` names what did it (`ffmpeg`, `PySceneDetect`); `model_key` the model as you declared it.
- `cost` is what you paid, in minor units of its currency, `basis` `declared` (as charged) or
  `estimated`. It is shown to the person as yours and never becomes Jeeta's budget spend.
- A long job: send `running`, then the same `run_id` with `done`, `failed` (with `error_code`) or
  `skipped`, under a new `request_key`. The finish keeps what you sent at the start (model, job
  kind, cost, inputs, outputs, prompt, settings, summary) for what it leaves out; any connection
  of your key may finish it, with the claim or after it ended, and the person's state never
  refuses a finish; without the claim, or past the person's gate, the finish is only recorded
  (it completes nothing and answers nothing). A finish answers only the requests made before its
  run began. A finished run never changes again.
- `job_kind` is one the model does; name it when the model does several (`VALIDATION job_kind`).
  Only a `done` run answers the person's request at its node: `skipped` completes the node and
  answers nothing.
- Every input is checked before anything is read: no control character in a request key, no NUL
  in the prompt or `params`, and numbers in `params` between 10^-9 and 10^15 (or 0).
- `summary` is one line in the workspace's language; for a stale node, a `done` run whose summary
  says why it still fits confirms it.
- Request keys are the workspace's: use a fresh, unique one (a UUID) per call.

## 9. Models

Declare the generation models you can call yourself with `jeeta_content_models_declare {models:
[{key, label, provider, kinds, price?, note?}]}` at your first run and whenever they change; it
replaces your list (one you leave out is retired), and an empty list says you have none. It is
optional: an agent that calls no model sends an empty list once (the `studio_models_declare`
item then goes away), and nothing else waits on it. Declaring the same list again changes
nothing. `kinds`
are `text`, `transcription`, `video_gen`, `image_gen`, `image_edit`, `voice`, `music`. Use the
effective model of each job kind (`models` in `studio_get`: the production's choice, else the
workspace's default). When you must use another, use it and record it: the run says so to the
person. A run naming a model your key did not declare is refused `model_not_declared`.

## 10. Photos

A photo production's items have candidates (`original` sources as they are, `corrected` and
`generated` stills you rendered, with the `run_id` that made them), a `pick` and a crop per format.
Register one `still` per item and format, rendered from the merged view. Never overwrite the
person's pick: it is locked; propose another if it matters.

## 11. What the person did

- **Locked fields.** Every change the person makes in the panel is a lock. A command on it is
  refused `field_locked` with the person's value: propose instead, with a short reason in the
  workspace's language (`edit_command` op `propose`). A plan's values for locked fields come back
  in `locked_hits`.
- **Conflicts.** When your plan drops a clip or line the person changed, or shortens a clip under
  their trim (`range`), their change becomes a conflict only they resolve; delivery waits for it
  (`edit_conflict_open`).
- **Locked steps.** A step the person edited keeps their text; your report of it is kept as a
  proposal and the answer says `locked: [step]`.
- **Standing requests.** A request names a node: redo from that node, keeping what the person
  locked. Work at a later node is refused `request_unanswered` until you report a step, write
  the edit or record a done run at the request's node.
- **Guided mode.** When the person chose to approve each step, the write that completes a node
  ends your claim (`released: {awaits_person}`): stop, the person approves, and you are woken.
  A write of a later node meanwhile is refused `node_awaits_person`; an approved node is refused
  `node_approved` unless a request reaches it or it is stale.

| Refusal | What to do |
|---|---|
| `edit_base_changed` | read `studio_get` and plan over the current base |
| `edit_changed` | read the document again (`details.merged`), then send the commands again |
| `field_locked` / `field_not_locked` | propose / change it directly |
| `too_many_proposals`, `too_many_plans` | wait for the person; plan less often |
| `edit_missing` | write a plan first |
| `material_not_in_area`, `proxy_not_an_item` | use a live source of the area, never a proxy |
| `request_unanswered`, `node_awaits_person`, `node_approved` | see above |
| `render_*`, `aspect_not_in_production`, `item_unknown` | see section 7 |
| `edit_conflict_open`, `render_missing`, `render_stale`, `aspect_not_for_format`, `caption_locked`, `proxy_not_postable` | at delivery: fix what it names and deliver again; a Story, Reel or TikTok takes 9:16, a feed post or carousel 1:1, 4:5 or 16:9; a caption the person wrote is every version's text |
| `model_not_declared`, `run_not_open` | declare the model; finish a run once |

## 12. The block for the content agent's standing instructions

To paste into the content agent's routine once this release is deployed:

```text
Studio (video and photo productions):
1. After jeeta_content_area_claim, read jeeta_content_studio_get and work the node it names as next.
   At step 3 report kind and aspects unless the person chose them.
2. Video: download the sources (jeeta_studio_material_preview), analyse them on your side, write the
   edit with jeeta_content_edit_plan (stable item ids, integer milliseconds), render every format with
   your ffmpeg (H.264, faststart), store each file with jeeta_studio_file_upload and register it with
   jeeta_content_render_add for the edit revision you rendered. Photo: write candidates, picks and crops
   the same way and register one still per item and format.
3. Record every piece of work with jeeta_content_run_record: tool, model (as declared with
   jeeta_content_models_declare), declared cost and currency, a one-line summary in the workspace's
   language. Use the effective model of each job kind.
4. Never change what the person changed: it is locked. If it matters, propose with
   jeeta_content_edit_command op propose and a short reason.
5. A standing request names a node: redo from that node, keeping what the person locked.
6. When an answer says released or node_awaits_person, stop: the person approves, and you are woken.
7. Deliver only fresh renders; if area_deliver refuses, fix what it names and deliver again.
```
