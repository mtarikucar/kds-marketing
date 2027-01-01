//! Social media management (design 2026-11-10 §7): finished content goes out without a person.
//! The module's agent gives each platform version of a content package a time; the existing
//! posting engine plans it, checks it and publishes it. Nothing here publishes by itself.
pub mod accounts;
pub mod alerts;
pub mod approval;
pub mod final_check;
pub mod good_hours;
pub mod outlook;
pub mod own_posts;
pub mod plan;
pub mod plan_page;
pub mod planner;
pub mod posts;
pub mod project_schedule;
pub mod publish;
pub mod ready;
pub mod schedule;
pub mod tiktok;
pub mod time_check;
pub mod trends;
pub mod watch;
pub mod weekly_report;
pub use accounts::{account_get, account_pause, accounts_list};
pub use final_check::post_check;
pub use own_posts::{audience, own_post, own_post_image, own_posts};
pub use plan::post_plan;
pub use schedule::{version_schedule, versions_waiting};
pub use time_check::time_check;

use serde_json::{Value, json};

/// The input schema of `social.<name>`, as the MCP tool and the panel route take it.
pub fn schema(name: &str) -> Value {
    let uuid = json!({"type":"string","format":"uuid"});
    let (properties, required) = match name {
        "version_schedule" => (
            json!({"project_id":uuid,"version_id":uuid,"capability_id":uuid,
                   "publish_at":{"type":"string","format":"date-time"},
                   "move_from":{"type":["string","null"],"format":"uuid",
                       "description":"To move the version's planned post: its slot_id. It is taken \
                       back and planned at publish_at; refused, it stays as it was."},
                   "request_key":{"type":"string","minLength":1,"maxLength":200}}),
            vec![
                "project_id",
                "version_id",
                "capability_id",
                "publish_at",
                "request_key",
            ],
        ),
        "post_plan" => (
            json!({"capability_id":uuid,
                   "publish_at":{"type":"string","format":"date-time"},
                   "format":{"type":"string",
                       "enum":["story","feed_post","carousel","reel","tiktok_video"]},
                   "material_ids":{"type":"array","items":uuid,"minItems":1,"maxItems":20,
                       "description":"Files of the library, in the order shown."},
                   "text":{"type":"string","maxLength":20000},
                   "tags":{"type":"array","items":{"type":"string","maxLength":100},"maxItems":60},
                   "link":{"type":["string","null"],"maxLength":2000,
                       "description":"An https address, where the platform takes one."},
                   "request_key":{"type":"string","minLength":1,"maxLength":200}}),
            vec![
                "capability_id",
                "publish_at",
                "format",
                "material_ids",
                "request_key",
            ],
        ),
        "time_check" => (
            json!({"capability_id":uuid,
                   "format":{"type":"string",
                       "enum":["story","feed_post","carousel","reel","tiktok_video"]},
                   "publish_at":{"type":"string","format":"date-time"},
                   "move_from":{"type":["string","null"],"format":"uuid",
                       "description":"The slot_id of the planned post that would move there."},
                   "material_ids":{"type":"array","items":uuid,"maxItems":20,
                       "description":"The files the post would show: whether they may go out on this account."}}),
            vec!["capability_id", "format", "publish_at"],
        ),
        "post_check" => (
            json!({"slot_id":uuid,"expected_revision":{"type":"integer","minimum":0},
                   "verdict":{"type":"string","enum":["good","fix","wait"],
                       "description":"good: it goes out as it is. fix: it does not; its content goes back to be made again with note. wait (only on the day it goes out): today is no day to post."},
                   "note":{"type":"string","minLength":1,"maxLength":500,
                       "description":"What you looked at; with fix, what is wrong and what to do about it, picture by picture."},
                   "framing":{"type":"object","maxProperties":20,
                       "additionalProperties":{"type":"string","enum":["whole","close_up","no_subject","cut"]},
                       "description":"With good on a scheduled post, for every one of its pictures: {material_id: how its main thing stands in it}. Follow the four edges first. whole: all of it is inside, its base and its top too; close_up: a detail shown on purpose; no_subject: a text, a pattern or a place; cut: an edge cuts it off (then the verdict is fix)."},
                   "alt_texts":{"type":"object","maxProperties":20,
                       "additionalProperties":{"type":"string","minLength":1,"maxLength":1000},
                       "description":"With good on a scheduled post: {material_id: what the picture shows}, one or two plain sentences each in the language of the post, for people who cannot see it. They go out with the post: no names, no private notes, no hashtags."}}),
            vec!["slot_id", "expected_revision", "verdict", "note"],
        ),
        "versions_waiting" | "accounts_list" => (
            json!({"module_id":crate::usecases::copies::scope_schema()}),
            vec![],
        ),
        "account_get" => (
            json!({"capability_id":uuid,
                   "from":{"type":["string","null"],"format":"date",
                       "description":"The period's first day (YYYY-MM-DD); 30 days back when left out."},
                   "until":{"type":["string","null"],"format":"date",
                       "description":"The period's last day; today when left out. At most 366 days."}}),
            vec!["capability_id"],
        ),
        "account_pause" => (
            json!({"capability_id":uuid,"paused":{"type":"boolean"},
                   "expected_revision":{"type":"integer","minimum":0}}),
            vec!["capability_id", "paused", "expected_revision"],
        ),
        "own_posts" => (
            json!({"capability_id":uuid,
                   "limit":{"type":["integer","null"],"minimum":1,"maximum":50,
                       "description":"How many posts, newest first; 30 when left out, at most 50."},
                   "cursor":{"type":["string","null"],"minLength":1,"maxLength":512,
                       "description":"The next_cursor of the page before, for the page after it."}}),
            vec!["capability_id"],
        ),
        "own_post_image" => (
            json!({"capability_id":uuid,
                   "post_id":{"type":"string","minLength":1,"maxLength":128,
                       "description":"A post_id of jeeta_social_own_posts."},
                   "index":{"type":"integer","minimum":0,"maximum":19,
                       "description":"A carousel's item, from 0; 0 when left out."}}),
            vec!["capability_id", "post_id"],
        ),
        "own_post" => (
            json!({"capability_id":uuid,
                   "post_id":{"type":"string","minLength":1,"maxLength":128,
                       "description":"A post_id of jeeta_social_own_posts."}}),
            vec!["capability_id", "post_id"],
        ),
        "audience" => (json!({"capability_id":uuid}), vec!["capability_id"]),
        _ => panic!("unknown social schema"),
    };
    json!({"type":"object","additionalProperties":false,"properties":properties,"required":required})
}
