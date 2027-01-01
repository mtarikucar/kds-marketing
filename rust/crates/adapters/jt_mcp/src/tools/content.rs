use super::{ToolDef, args, to_json};
use crate::registry::ToolFuture;
use jt_app::{
    ctx::Ctx,
    usecases::{Deps, content},
};
use jt_tenancy::Permission;
use schemars::Schema;
use serde_json::Value;
pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            use_case: "content.olay_view",
            description: "Read one olay (olay_id, or genel for the materials bound genel and the contents of no olay) as the owner's content page shows it: the olay; its flow (files, analysed, in_queue, contents, in_production, awaiting_time, awaiting_approval, published, problems); its contents, each production area with its pipeline of eight stages (hazirlik steps 1-3, fikir 4-6, metin 7-8, gorsel 9-10, paket 11-14, onay, yayin, sonuc), each stage's state (done, current, waiting_person, problem, todo) and what the finished ones produced (the reported steps, the package, approvals, publications, results), and unscheduled: the versions of its finished package with no planned post yet, each with the accounts that could take it, or blocked with the reason none can (give each a time with jeeta_social_version_schedule; a blocked one is a problem for the owner); its files with their analysis and the areas that use them; and its needs (\"Eksikler\": the shoot list's requests and the captures agents asked for, each naming the content that asked). contents needs content.work or content.manage and files materials.work: each is null without it. Without materials.work the olay is its identity only (id, kind, title, dates, occasion, status; no place, client, notes or confirmation) and needs lists no shoot list requests. Needs no frame. [risk: READ]",
            permissions: content::views::PAGE_PERMISSIONS,
            schema: || {
                Schema::try_from(content::views::schema("olay_view")).expect("content schema")
            },
            run: olay_view,
        },
        ToolDef {
            use_case: "content.area_claim",
            description: "Take a production area whose start time has come and that no agent is working (a content_area item at check-in), at its expected_revision. Returns the claim_token for progress, release and delivery, once, and studio: the production as jeeta_content_studio_get reads it, without the runs, and inputs: the trends recorded in the last 14 days and the records other modules sent to content (trends, ideas, events, materials); build on what fits and mark each record with jeeta_flow_ack. The claim lasts 30 minutes from your last progress report; while you hold it the area is not in your check-in. [risk: WRITE]",
            permissions: &[Permission::ContentWork],
            schema: || Schema::try_from(content::schema("area_claim")).expect("content schema"),
            run: area_claim,
        },
        ToolDef {
            use_case: "content.area_progress",
            description: "Say which of the content workflow's 14 steps you are at, with a note the owner sees on the area's page (write it in English), and, when the step has one, its result in one line as output (at most 240 characters), shown under the step's stage of the production line: step 1 the goal, 2 the audience, 3 the platform and format (e.g. \"Instagram, Reels\"), 4 the research in a phrase, 5 the idea, 6 the main message, 7 the headline, 8 the text's first line, 10 what you edited, 11 the versions (e.g. \"Instagram Reels, Instagram Story\"), 12 the posting details, 13 the checks' result; at steps 9 and 10 also give material_ids, the materials you chose, in display order (filed, live materials of the workspace). Both are optional: a report without them is kept as before. The area keeps one report per step for the attempt that leads to its next package: a report of a step replaces your earlier report of it and drops the reports of every later step (going back to a step means redoing what follows), so report in order. A person's redo (send back with a note) starts a new attempt with no reports; the delivered package keeps the reports that made it. Each report renews the 30-minute claim and moves the area's revision. Steps 7, 8 and 12 take text (the opening, the script, the caption, at most 5000 characters); step 3 takes kind (video or photo) and aspects (9x16, 16x9, 1x1, 4x5) unless the person chose them (then the answer's locked names them). A step the person edited is locked: your report keeps their text and yours is shown as a proposal (locked: [step]). In guided mode the report that completes a step ends your claim (released): give the area back and wait for the person. A standing request on an earlier node must be answered first (request_unanswered); the answer lists the standing requests. [risk: WRITE]",
            permissions: &[Permission::ContentWork],
            schema: || Schema::try_from(content::schema("area_progress")).expect("content schema"),
            run: area_progress,
        },
        ToolDef {
            use_case: "content.area_release",
            description: "Give a claimed area back, saying why: you stop, or you wait for a capture you asked for. It returns to check-in at once, or once the capture is supplied; given back three times without a further step, it is held for a person, who reads your reason: write what stopped you, in their language. [risk: WRITE]",
            permissions: &[Permission::ContentWork],
            schema: || Schema::try_from(content::schema("area_release")).expect("content schema"),
            run: area_release,
        },
        ToolDef {
            use_case: "content.area_deliver",
            description: "Deliver the area's platform versions as one package. Send it with check_only true first: every check runs, check.problems lists all there is to put right (code, message, details.field or details.versions), check.ready says it would be accepted, and nothing is stored or counted; fix, check again until ready, then send the same without check_only. Every version passes the material check (its materials are the area's, shareable and publishable) and the text check (its text, title and tags name no recorded event, place or client its materials do not come from), or nothing is stored: a refusal (CONFLICT, reason package_refused) lists what holds each version by index; fix that and deliver again with a new request_key. Three refusals in a row hold the area for a person. A malformed request (VALIDATION) is not a refusal. Whatever has to be put right is said in one answer: when there is more than one thing, details.problems lists them all; fix every one, then deliver again. A version that shows a rendered slide or frame needs looked true (VALIDATION look_required): look at each picture as it goes out and render again any where the text covers a face or the product, or an edge cuts it. hypothesis_id: on an area a person asked for (requested_by) leave it out, the post is the owner's request; otherwise name a topic of jeeta_strategy_knowledge_get frame.topics. An accepted delivery means every check passed: the area is done and its versions wait for a time; when a person asked for it, the social agent is woken for its time. For a production with a studio edit, each version shows the fresh render of its format, and the studio refuses at once, naming what to fix and counting no refusal: render_missing, render_stale, aspect_not_for_format (story, reel and tiktok_video take 9x16; feed_post and carousel 1x1, 4x5 or 16x9), edit_conflict_open, caption_locked (the person's caption is every version's text), proxy_not_postable, request_unanswered and node_awaits_person; a reel or tiktok_video you cut is also refused captions_missing (somebody speaks and no caption shows the words), opening_empty (no text on the screen in the first 3 seconds), cover_missing, music_unlicensed (music without rights and licence) and source_watermarked (a source carries another app's mark: ask for the original); the text check also reads the render's captions, overlays and narration. [risk: WRITE]",
            permissions: &[Permission::ContentWork],
            schema: || Schema::try_from(content::schema("area_deliver")).expect("content schema"),
            run: area_deliver,
        },
        ToolDef {
            use_case: "content.studio_get",
            description: "Read a production as the studio holds it: its kind (video, photo or undecided) and who decided it, its mode (auto, or guided: the person approves each step), its formats (aspects: 9x16, 16x9, 1x1, 4x5; aspects_by_person when the person chose them), the node the server expects next (next: {node, aspect?, because: request, first_incomplete, kind_undecided (report the kind at step 3), stale, render_due or deliver}), the person's standing requests (each naming a node), every node's state (todo, running, done, skipped; approved, stale, locked, awaits_person), the edit document (edit: edit_id, revision, base_number, the merged view, the person's locked fields as overrides, proposals, conflicts, renders and whether each is fresh, the fingerprint of each render key, proxies and the sources' lengths), the effective model per job kind and the last 50 runs. Read it after every claim and whenever an answer says stale, request_unanswered or node_awaits_person. See docs/operations/studio.md. [risk: READ]",
            permissions: content::studio::READ_PERMISSIONS,
            schema: || {
                Schema::try_from(content::studio::schema("studio_get")).expect("content schema")
            },
            run: studio_get,
        },
        ToolDef {
            use_case: "content.edit_plan",
            description: "Write your edit of the production as a new base: the clips in order with their source in and out in integer milliseconds, a stable id per shot (keep the id when it is the same shot: the person's changes are keyed by it; ids are never erased, so never put a person's name in one), per-format crops in permille, captions, overlays, the narration text and a music marker; for photos the items' candidates, pick and crops. expected_base is the base number you replace (edit.base_number; 0 for the first plan). Fields the person changed are locked: your value is kept aside and listed in locked_hits; propose a change with jeeta_content_edit_command op propose. A person's change whose clip or line your plan no longer has, or whose clip your plan shortens under it, becomes a conflict the person resolves. Renders of the formats whose result changed become stale (stale_aspects). Needs your claim_token. [risk: WRITE]",
            permissions: &[Permission::ContentWork],
            schema: || {
                Schema::try_from(content::studio::schema("edit_plan")).expect("content schema")
            },
            run: edit_plan,
        },
        ToolDef {
            use_case: "content.edit_command",
            description: "Change single fields of the edit (edit_id, expected_revision: the revision you read, claim_token): trim, move, remove, replace, caption_edit, frame_set, cover_set, or propose a value for a field the person locked (with a reason in English). Up to 20 commands, applied together or not at all. A locked field is refused (field_locked, with the person's value): propose instead. When the document moved since you read it, a command whose expect no longer holds is refused edit_changed with the current merged view. Only a person locks, unlocks, restores, accepts or dismisses. [risk: WRITE]",
            permissions: &[Permission::ContentWork],
            schema: || {
                Schema::try_from(content::studio::schema("edit_command")).expect("content schema")
            },
            run: edit_command,
        },
        ToolDef {
            use_case: "content.render_add",
            description: "Register a file you rendered and stored with jeeta_studio_file_upload (the site refuses a request over 100 MB, so a base64 upload carries at most about 70 MB of file: keep renders under that or upload with a source_url): a cut (one MP4 per format of the edit revision you rendered: H.264, fast start, the format's aspect, short side at least 720 px, the merged duration), a still (one image per photo item and format), a cover image, or a low-resolution proxy of a source for the person's preview. The server reads the file's head and refuses a mismatch by cause (render_mismatch: type, aspect, resolution, duration, not_fast_start); a revision whose render key changed since is refused render_stale: render the current one. The material's origin, permission and people come from its sources; any generation model your runs declared makes it AI-generated. Deliver only fresh cuts and stills. [risk: WRITE]",
            permissions: &[Permission::ContentWork],
            schema: || {
                Schema::try_from(content::studio::schema("render_add")).expect("content schema")
            },
            run: render_add,
        },
        ToolDef {
            use_case: "content.run_record",
            description: "Record work you did at a node, for the person's 'how it was made': the tool, the model (one your key declared), the cost you paid as declared or estimated in minor units and its currency, inputs, outputs and a one-line summary in English. Send running when a long job starts, then the same run_id with done, failed or skipped (a new request_key); what the finish leaves out is kept from the start. Name job_kind when the model does several. A done or skipped run completes edit, voice, cover and image; only a done run answers the person's request; a done run of a stale node, its summary saying why it still fits, confirms it. Never send a key or a credential. [risk: WRITE]",
            permissions: &[Permission::ContentWork],
            schema: || {
                Schema::try_from(content::studio::schema("run_record")).expect("content schema")
            },
            run: run_record,
        },
        ToolDef {
            use_case: "content.models_declare",
            description: "Declare the generation models you can call yourself, each with your own key for it, a label, its provider, its job kinds (text, transcription, video_gen, image_gen, image_edit, voice, music) and, when known, its price per unit in minor units. It replaces your list; one you leave out is retired. Send an empty list when you have none. Never send an API key or an address. [risk: WRITE]",
            permissions: &[Permission::ContentWork],
            schema: || {
                Schema::try_from(content::studio::schema("models_declare")).expect("content schema")
            },
            run: models_declare,
        },
        ToolDef {
            use_case: "content.models_list",
            description: "Read the models agents declared (live and retired; unavailable when retired or its key revoked) and the workspace's default per job kind. [risk: READ]",
            permissions: content::studio::READ_PERMISSIONS,
            schema: || {
                Schema::try_from(content::studio::schema("models_list")).expect("content schema")
            },
            run: models_list,
        },
    ]
}
fn olay_view<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&content::olay_view(d, c, args(v)?).await?) })
}
fn area_claim<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&content::area_claim(d, c, args(v)?).await?) })
}
fn area_progress<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&content::area_progress(d, c, args(v)?).await?) })
}
fn area_release<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&content::area_release(d, c, args(v)?).await?) })
}
fn area_deliver<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&content::area_deliver(d, c, args(v)?).await?) })
}
fn studio_get<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&content::studio::studio_get(d, c, args(v)?).await?) })
}
fn edit_plan<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&content::studio::edit_plan(d, c, args(v)?).await?) })
}
fn edit_command<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&content::studio::edit_command(d, c, args(v)?).await?) })
}
fn render_add<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&content::studio::render_add(d, c, args(v)?).await?) })
}
fn run_record<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&content::studio::run_record(d, c, args(v)?).await?) })
}
fn models_declare<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&content::studio::models_declare(d, c, args(v)?).await?) })
}
fn models_list<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&content::studio::models_list(d, c, args(v)?).await?) })
}
