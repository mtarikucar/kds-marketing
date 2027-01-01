//! Content creation (design 2026-11-10 §6): a production area is worked by an agent from its
//! start time to a checked content package. The server runs no model and produces nothing: it
//! hands the area out, keeps the agent's place, and checks what is delivered.
pub mod areas;
pub mod compose;
pub mod delivery;
pub mod own;
pub mod owner_request;
pub(crate) mod pending;
pub mod pieces;
pub mod pipeline;
pub mod posts;
pub mod projects;
pub mod render;
pub mod studio;
pub mod views;
pub use areas::{area_claim, area_progress, area_redo, area_release, open_by_system};
pub use compose::{files_add, post_dismiss, post_request, special_day_skip, version_cancel};
pub use delivery::{area_deliver, delivery_accept};
pub use posts::{post_get, posts};
pub use views::{analysis_queue, areas, olay_view, tree};

use crate::ports::production_projects::{
    MAX_CONTENT_TYPE_CHARS, MAX_GOAL_CHARS, MAX_LINK_CHARS, MAX_STEP_MATERIALS,
    MAX_STEP_OUTPUT_CHARS, MAX_STEP_TEXT_CHARS, MAX_TAG_CHARS, MAX_TAGS, MAX_VERSION_TEXT_CHARS,
    MAX_VERSION_TITLE_CHARS, MAX_VERSIONS,
};
use serde_json::{Value, json};

/// The input schema of `content.<name>`, as the MCP tool and the panel route take it.
pub fn schema(name: &str) -> Value {
    let uuid = json!({"type":"string","format":"uuid"});
    let note = json!({"type":"string","minLength":1,"maxLength":MAX_GOAL_CHARS});
    let token = json!({"type":"string","minLength":1,"maxLength":200});
    let revision = json!({"type":"integer","minimum":1});
    let (mut properties, mut required) = match name {
        "area_claim" => (
            json!({"expected_revision":revision}),
            vec!["expected_revision"],
        ),
        "delivery_accept" => (
            json!({"expected_revision":revision}),
            vec!["expected_revision"],
        ),
        "area_redo" => (
            json!({"package_revision":{"type":["integer","null"],"minimum":1},"note":note}),
            vec!["note"],
        ),
        "area_progress" => (
            json!({"claim_token":token,"step":{"type":"integer","minimum":1,"maximum":14},"note":note,
                "output":{"type":["string","null"],"minLength":1,"maxLength":MAX_STEP_OUTPUT_CHARS,
                    "description":"The step's result in one line, shown under its stage: step 3 the platform and format (e.g. Instagram, Reels), 6 the main message, 7 the headline. Leave out when the step has no one-line result."},
                "material_ids":{"type":"array","maxItems":MAX_STEP_MATERIALS,"uniqueItems":true,
                    "items":{"type":"string","format":"uuid"},
                    "description":"Steps 9 and 10: the materials you chose (material ids), in display order."},
                "text":{"type":["string","null"],"minLength":1,"maxLength":MAX_STEP_TEXT_CHARS,
                    "description":"Steps 7, 8 and 12: the step's text (the opening, the script, the caption), in the workspace's language."},
                "kind":{"type":["string","null"],"enum":["video","photo",null],
                    "description":"Step 3: what the production makes. Leave out when the person chose it."},
                "aspects":{"type":["array","null"],"minItems":1,"maxItems":4,"uniqueItems":true,
                    "items":{"enum":["9x16","16x9","1x1","4x5"]},
                    "description":"Step 3: the formats it is made in. Leave out when the person chose them."}}),
            vec!["claim_token", "step", "note"],
        ),
        "area_release" => (
            json!({"claim_token":token,"reason":note}),
            vec!["claim_token", "reason"],
        ),
        "area_deliver" => {
            let version = json!({"type":"object","additionalProperties":false,"properties":{
                "format":{"enum":["story","feed_post","carousel","reel","tiktok_video"],
                    "description":"What kind of post this version is."},
                "capability_id":{"type":["string","null"],"format":"uuid",
                    "description":"The connected social account it is made for; leave out when none is connected or any account may take it."},
                "text":{"type":"string","maxLength":MAX_VERSION_TEXT_CHARS,
                    "description":"The caption as it goes out, without the tags, asking the reader for one thing only (VALIDATION several_calls). When jeeta_strategy_knowledge_get gives writing.search_words, one of them stands in the first two lines as it is written there (search_word_missing); no more emoji than its writing.rules allow (too_many_emoji); two kinds of account never get the same text (same_text). A discount or an environmental benefit only as the knowledge cards state it (VALIDATION discount_not_in_cards, green_claim_not_in_cards), nor a price or a stock running out (price_not_in_cards, stock_not_in_cards); a post that shows a picture AI made says so in its text (ai_not_said); an advertisement or a paid collaboration is marked on the first line (ad_mark_not_first). A story's text never goes out."},
                "title":{"type":["string","null"],"maxLength":MAX_VERSION_TITLE_CHARS,
                    "description":"A headline for the owner's preview and for ads; not part of a post's text."},
                "tags":{"type":"array","maxItems":MAX_TAGS,"items":{"type":"string","minLength":1,"maxLength":MAX_TAG_CHARS},
                    "description":"Hashtags without '#', each word of a several-word tag with a capital (LocallyMade), so a screen reader reads it (VALIDATION tag_not_readable); appended to the text on a line of their own when the post goes out."},
                "link":{"type":["string","null"],"format":"uri","maxLength":MAX_LINK_CHARS,
                    "description":"A public http(s) address the post links to, on platforms that take one."},
                "material_ids":{"type":"array","minItems":1,"maxItems":jt_studio::MAX_POST_MATERIALS,"uniqueItems":true,"items":uuid,
                    "description":"The area's materials this version shows, in display order (material ids, not file ids)."},
                "hypothesis_id":{"type":"string","format":"uuid",
                    "description":"The topic this content is about: a topic id of jeeta_strategy_knowledge_get frame.topics. Required for an area an agent or the system opened. For an area a person asked for (requested_by) leave it out: the post is the owner's request and is measured on its own; name a topic only when the request is plainly that topic. Never the owner's request's id."},
                "content_type":{"type":["string","null"],"maxLength":MAX_CONTENT_TYPE_CHARS,
                    "description":"One of the hypothesis's organic content types, when it names any; otherwise leave out."},
                "looked":{"type":["boolean","null"],
                    "description":"True once you have looked at every picture of this version as it goes out: no face or product covered by the text or cut at an edge, the text readable, the pictures one series. Required true when the version shows a rendered slide or frame (VALIDATION look_required)."},
                "first_comment":{"type":["string","null"],"maxLength":jt_studio::MAX_FIRST_COMMENT_CHARS,
                    "description":"The account's own first comment under the post, only when it adds something: a question that opens the talk, or a detail that would crowd the text. It goes out where the platform and the connection take one. Not for a story."},
                "tagged":{"type":"array","maxItems":jt_studio::MAX_TAGGED,"items":{"type":"string","minLength":1,"maxLength":31},
                    "description":"Usernames to tag on the post (Instagram): only accounts really in it or behind it, and never a customer who has not agreed."},
                "collaborators":{"type":"array","maxItems":jt_studio::MAX_COLLABORATORS,"items":{"type":"string","minLength":1,"maxLength":31},
                    "description":"Usernames invited to share the post as theirs too (Instagram; not a story): only a partner the owner's cards or brief name."},
                "trial":{"type":"boolean",
                    "description":"An Instagram reel only: Instagram tries it on people who do not follow the account, and shows it to the followers by itself when it does well. For a new kind of opening or subject you are not sure of. The account needs at least 200 followers (finding trial_not_available)."}
            },"required":["format","text","material_ids"]});
            (
                json!({"claim_token":token,
                       "request_key":{"type":"string","minLength":1,"maxLength":200,
                           "description":"Your own key for this delivery: the same key with the same content replays its answer; a corrected delivery takes a new key."},
                       "summary":{"type":"string","minLength":1,"maxLength":MAX_GOAL_CHARS,
                           "description":"A few sentences for the owner on what you made and why, in English."},
                       "versions":{"type":"array","minItems":1,"maxItems":MAX_VERSIONS,"items":version},
                       "check_only":{"type":"boolean",
                           "description":"True: run every check and answer check.ready and check.problems; nothing is stored or counted. Send it so first, and leave it out once check.ready is true."}}),
                vec!["claim_token", "request_key", "summary", "versions"],
            )
        }
        _ => panic!("unknown content schema"),
    };
    properties["project_id"] = uuid;
    required.insert(0, "project_id");
    json!({"type":"object","additionalProperties":false,"properties":properties,"required":required})
}
