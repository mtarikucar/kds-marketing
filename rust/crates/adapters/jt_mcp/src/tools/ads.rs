//! `jeeta_ads_*`: an agent's side of an ad campaign (design 2026-11-10 section 8). It reads the
//! campaigns, proposes one, takes one that waits for a plan, delivers the plan, changes the ads
//! of a running one and may stop it. Opening, approving, declining, letting go on, ending and
//! changing the budget are a person's, in the panel.
use super::{ToolDef, args, to_json};
use crate::registry::ToolFuture;
use jt_app::{
    ctx::Ctx,
    usecases::{Deps, ads},
};
use jt_tenancy::Permission;
use schemars::Schema;
use serde_json::Value;

macro_rules! tool {
    ($use_case:literal, $schema:literal, $run:ident, $description:literal) => {
        ToolDef {
            use_case: $use_case,
            description: $description,
            permissions: &[Permission::AdsWork],
            schema: || Schema::try_from(ads::schema($schema)).expect("ads schema"),
            run: $run,
        }
    };
}

pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        tool!(
            "ads.campaigns_list",
            "campaigns_list",
            campaigns_list,
            "The ad campaigns: scope open (the default; not over, by start time) or closed (ended, declined, expired; newest first, 50 a page with next_before). Each with its goal, budget (a total, minor units), state (proposed, queued, planning, building, in_review, live, paused, rejected, ended, held, expired, declined) and what it spent and brought so far; a number the provider does not give is null. Its whole plan, moves, reviews and daily numbers are in jeeta_ads_campaign_get. With the open ones, `room` says whether the budget lets a new campaign be opened now: open, or the reason (no_general_ad_budget, no_paid_lane, spend_stopped, above_general_budget, above_strategy_cap), and left, the most it may cost; read it before you propose one. [risk: READ]"
        ),
        tool!(
            "ads.campaign_get",
            "campaign_get",
            campaign_get,
            "One ad campaign: its plan, what was built at the provider (the platform, each ad's state and review feedback), the agent's moves with their reasons, the daily numbers per ad and the materials its ads show. For a proposal or a stopped campaign `room` says whether the budget lets it run now: open, or the reason approving or resuming it would be refused with, and what is left. `signs` of a running campaign name what asks for a look: learning (fewer than 50 results in 7 days; stuck when its first week is over), seen_too_often (the same people see it too often: a new audience or a new ad), ad_old (30 days: replace it), ad_tired (its click rate fell by a third), no_stop_rule, nobody_kept_out (existing customers are not excluded), list_old (a customer list of more than 90 days: make it again under its name), few_clicks, page_slow and page_broken (the page behind the ads; stop the campaign while it is broken). `platforms` says, for each ad platform (meta, google, linkedin, tiktok, x), what a plan on an ad account of that platform carries: which fields an ad takes, how long its texts may be, how long a campaign may run, and whether the platform itself stops at the campaign's total budget (hard_budget_cap; where it does not, Jeeta reads the campaign every watch_minutes and pauses it itself). [risk: READ]"
        ),
        tool!(
            "ads.campaign_propose",
            "campaign_propose",
            campaign_propose,
            "Propose an ad campaign: a goal, a total budget in minor units of the general ad budget's currency, a start time and why it is worth its budget. It spends nothing until a person approves it, and closes by itself after seven days. One proposal a week. [risk: WRITE]"
        ),
        tool!(
            "ads.campaign_claim",
            "campaign_claim",
            campaign_claim,
            "Take an ad campaign that waits for an agent (state queued or rejected, its start time come). Returns the campaign, a claim_token for jeeta_ads_plan_submit and inputs: the last 14 days' post, result and engagement records from whatever the map connects to advertising (results most engaging first) to build the plan from; the claim lasts 30 minutes. One live claim per campaign. [risk: WRITE]"
        ),
        tool!(
            "ads.campaign_release",
            "campaign_release",
            campaign_release,
            "Let a claimed ad campaign go, for another agent to take. [risk: WRITE]"
        ),
        tool!(
            "ads.plan_submit",
            "plan_submit",
            plan_submit,
            "Deliver the plan of the claimed ad campaign: the ad account (its kind is the campaign's platform), the result, the audience, the end time and one to six ads. What an ad carries is the platform's (see `platforms` of jeeta_ads_campaign_get): on Meta the Facebook Page it speaks as (and optionally its Instagram account) and a format: `image` (one image material, a primary text, a headline, a call to action), `video` (one MP4 video material, optional cover `thumbnail`, a primary text, optional headline), `carousel` (2 to 10 `cards`, each an image or video material with its own headline and optional link) or `existing_post` (`source_post`: a post or Reel the Instagram account or Page already published, by its id from jeeta_social_own_posts, run as it is: no texts, optional call to action). A Meta campaign's result is link_click (website), lead_form (form), conversions (website + pixel_id and event), reach, video_views (video or existing post only), post_engagement (website or destination none) or messages (destination messages: page and apps messenger/instagram/whatsapp; no call to action, the app is the button; instagram needs the ad's instagram account). Meta also takes placements with platforms (facebook, instagram, messenger, audience_network, threads), narrower positions (instagram_reels, instagram_story, facebook_feed, ...) and devices; richer audience (locales, places with a radius, zips, excluded regions and cities, behaviors, excluded interests, custom audiences and exclusions); a bid (lowest_cost, cost_cap or bid_cap with amount_minor), a weekly schedule of whole hours and, for reach, a frequency cap; on Google one of three campaign_types (no page, no age range; a website; the countries; at least 72 hours): `search` (a text ad of 3 to 15 headlines and 2 to 4 descriptions with the plan's keywords, no material; result link_click), `demand_gen` (no keywords; every ad has a business_name of at most 25 characters and a square logo material, and is `image` (1 to 20 images of 1.91:1, 1:1, 4:5 or 9:16, 1 to 5 headlines and descriptions), `video` (one video, sent to YouTube unlisted, 1 to 5 headlines, long_headlines and descriptions) or `carousel` (2 to 10 image cards with headlines, plus headline and description); results link_click or conversions (the ad account's own conversion goals, no pixel); placements youtube_in_stream, youtube_in_feed, youtube_shorts, discover, gmail, display, maps) or `performance_max` (Google shows one image ad everywhere: business_name, logo, 2 to 20 images with at least one 1.91:1 and one 1:1, 3 to 15 headlines, 1 to 5 long_headlines, 2 to 5 descriptions; result conversions only; automatic placements); campaign_type left out is search with keywords and demand_gen without; on LinkedIn one format per campaign: `image` (JPG, PNG or GIF), `video` (MP4, uploaded as its bytes, no cover), `carousel` (2 to 10 image cards, each with a headline of at most 45 characters and its own link) or `existing_post` (a post of a linkedin_page account, by its URN), each with a primary text, a headline and a call to action where it has a link; results link_click, reach (not a carousel), video_views and post_engagement; placements linkedin and linkedin_audience_network; the countries (no page: the ad speaks as the company page of its ad account; no description, no age range or gender: LinkedIn's targeting may not be used to discriminate by personal characteristics); on TikTok `image` (JPG or PNG, TikTok itself only; Jeeta adds the music it needs), `video` (MP4, MOV, MPEG or AVI, optional cover), `carousel` (2 to 35 images, no card texts) or `existing_post` (a Spark Ad of a video of a tiktok account), a primary text of at most 100 characters without emoji and a call to action (none with destination none); results link_click, reach, video_views and conversions (pixel_id and event); an age range and gender, placements tiktok, pangle and global_app_bundle, a bid (lowest_cost, or cost_cap/bid_cap with amount_minor), a weekly schedule and a reach frequency cap (no headline, no description, no page: the ad speaks as the TikTok account linked to its ad account); on X `image` (JPG or PNG), `video` (MP4, uploaded as its bytes), `carousel` (2 to 6 images or videos, no card texts) or `existing_post` (a post of an x account, promoted as it is, no texts), a primary text of at most 280 characters (the post) and a headline of at most 70 (the title of its website card) for every ad but an existing post, which alone may have destination none; results link_click, reach, video_views and post_engagement; the countries (no link written out in the primary text: the card carries the address; no call to action: a website card has no button; no description; no page: the ad is a post of the ads account's own X user; no age range). A field the platform does not take is refused naming the field and counts for nothing. Jeeta checks the plan whole, holds the campaign's whole budget against every limit and builds the campaign at the provider itself, paused first, with the budget as the provider's own total. X does not promise to stop at that total: Jeeta reads a running X campaign every fifteen minutes and pauses it itself once the budget is reached, so a little more than the budget can be spent there. A plan that breaks a rule is refused with every finding (plan_refused); after three in a row the campaign waits for a person. [risk: SPEND]"
        ),
        tool!(
            "ads.campaign_move",
            "campaign_move",
            campaign_move,
            "Change a built ad campaign's ads, with why: pause_ad, resume_ad, add_ad (six at most), fix_ad (replace the ad the provider turned down) or none (looked, changed nothing). A new ad is checked as a plan's ad is. The budget and the end date are a person's to change. [risk: WRITE]"
        ),
        tool!(
            "ads.campaign_pause",
            "campaign_pause",
            campaign_pause,
            "Stop an ad campaign, with why: it is paused at the provider at once. Only a person lets it go on. [risk: WRITE]"
        ),
        tool!(
            "ads.ad_preview",
            "ad_preview",
            ad_preview,
            "How the provider shows one ad of a built campaign in a placement (facebook_feed, instagram_feed, instagram_story, instagram_reels, facebook_story, facebook_reels, instagram_explore, facebook_marketplace, messenger_inbox, audience_network): the provider's own short-lived preview frame as html. Meta only: a campaign on another platform has none (no_preview_on_this_platform). [risk: READ]"
        ),
        tool!(
            "ads.breakdown",
            "breakdown",
            breakdown,
            "A built ad campaign's numbers cut one way, read from the provider now: by hour (the hour of the day on the ad account's clock, 0 to 23), placement (platform:position), age, gender, age_gender, country or device, over since..until (the campaign's start to today when left out; at most 90 days). Each row: key, spend_minor, impressions, clicks, results (what the campaign is for, counted as in the daily numbers), cost_per_result_minor and spend_share_bp (this share of the whole spend, hundredths of a percent); a number the provider does not give is null, never zero. Use it before the next plan: name the hours (hours), the placements and the people that brought results at the lowest cost, and say in the plan which rows you relied on; a row with few results proves nothing. A campaign not at the provider yet is CONFLICT not_built; a platform without this cut CONFLICT no_breakdown_on_this_platform. Nothing is stored. [risk: READ]"
        ),
        tool!(
            "ads.placement_check",
            "placement_check",
            placement_check,
            "Where a built campaign's plan asked its ads to be shown (asked) against where the provider says the ad set is shown now (applied), each {automatic, platforms, positions as platform:position}. kept is false when the provider dropped something the plan named (dropped) or shows the ads somewhere the plan did not name (added): a platform may widen named placements by itself for some campaign goals. When kept is false, tell the owner, and keep unwanted places out for the whole account with jeeta_ads_placement_controls_set where the platform offers them. CONFLICT not_built, no_placements_on_this_platform. [risk: READ]"
        ),
        tool!(
            "ads.placement_controls_get",
            "placement_controls_get",
            placement_controls_get,
            "The places an ad account never shows its ads, whatever a campaign asks: excluded, of options (every place the platform lets an account rule out). capability_id is the ad account. A platform without such a control is CONFLICT no_placement_controls_on_this_platform. [risk: READ]"
        ),
        tool!(
            "ads.placement_controls_set",
            "placement_controls_set",
            placement_controls_set,
            "Set the places an ad account never shows its ads: excluded is the whole list (it replaces the one that stands; empty rules nothing out), each one of the options jeeta_ads_placement_controls_get names. It holds for every campaign of the account, running ones included, and only ever narrows where the budget can go. Returns what stands at the provider after. Say why to the owner when you change it. [risk: WRITE]"
        ),
        tool!(
            "ads.audiences_list",
            "audiences_list",
            audiences_list,
            "An ad account's saved audiences at the provider: id, name, kind (custom, lookalike, engagement, website, app), people_min and people_max (about how many people, as the provider states it), usable (whether an ad set can use it now: a new or small one cannot yet) and state (the provider's own words). A plan aims at one, or keeps one out, by its id (audience.custom_audiences, audience.excluded_custom_audiences). CONFLICT no_audiences_on_this_platform. [risk: READ]"
        ),
        tool!(
            "ads.audience_create",
            "audience_create",
            audience_create,
            "Make a saved audience on an ad account. of.kind video_viewers: the people who watched at least watched (seconds3, seconds10, seconds15, percent25, percent50, percent75, percent95) of any of videos (the platform's video ids, 1 to 50; the provider says which of the account's videos it takes). of.kind lookalike: the percent (1 the most alike, to 10) of country's people (two capital letters) most like those of source_audience_id (an id of jeeta_ads_audiences_list; the provider needs at least 100 people in it). Both are made of what the platform itself knows of its users. of.kind site_visitors: whoever came to the site that carries pixel_id in the last days (1 to 180). of.kind message_writers: whoever wrote to the business's Page or Instagram profile (account, its connection) in the last days (1 to 365). of.kind customer_list: the workspace's own people whose standing ad-sharing decision is a yes (jeeta_inbox_ad_share_record) and no one else: a permission to be contacted is another purpose and sends no one. Each goes as the SHA-256 of an email or a phone, never the value; the answer adds people_sent and platform {received, invalid}. Refused with no_one_shares_with_ads when no such person has an email or a phone. Returns audience_id; an audience of the same name that already stands is answered with, not made twice, except a customer list, which is sent anew in place of the old one so that whoever withdrew leaves it (name_taken_by_another_audience when the name is another kind's): ask again after a withdrawal. It costs nothing and is not usable at once: read usable with jeeta_ads_audiences_list before a plan names it. Never make an audience from a list of people gathered elsewhere. [risk: WRITE]"
        ),
        tool!(
            "ads.signals_check",
            "signals_check",
            signals_check,
            "What an ad account's website signals (its pixels) received in the last seven days, asked of the platform now: for each pixel its events by name with how many came from the visitor's browser and how many from the business's server, and match_score (how well the server's events match people, in tenths; null when the platform did not say). missing names what a shop's website should tell and did not (ViewContent, AddToCart, Purchase); weak the events that match worse than 8 of 10. Check it before a conversions campaign and tell the owner what their website is missing: only whoever keeps the site can add it. capability_id is the ad account. CONFLICT no_signals_on_this_platform. [risk: READ]"
        ),
        tool!(
            "ads.book_get",
            "book_get",
            book_get,
            "What advertising really cost, month by month and platform by platform: spent_minor (what the platforms reported), paid_minor (with the tax the bills carry; null until a person said the tax), the month's invoice, and missing when the month is over and its bill is not saved; and the last look at each ad account's website signals. [risk: READ]"
        ),
        tool!(
            "ads.invoice_save",
            "invoice_save",
            invoice_save,
            "Save an ad platform's bill of a month (any day of the month): amount without tax and the tax, both in minor units, the currency, the bill's number and, when there is one, the https address where the bill is kept. Saved again for the same month, platform and currency it takes the earlier one's place. It is a record only and pays nothing: take every number from the bill itself. [risk: WRITE]"
        ),
        tool!(
            "ads.test_set",
            "test_set",
            test_set,
            "Write the test between a planned campaign's own ads (two or more), or change one still open: question (what is asked), variable (the one thing that differs between the ads: the image, the hook, the text; keep the rest the same), metric (results: the most results; cost_per_result: the lowest spend per result; click_rate: the most clicks per impression), min_sample (what each ad needs of what the metric counts before a winner is named: results, or clicks for click_rate; 20 when left out) and arms (the ads compared, by their place in the plan; all when left out). Refused with needs_two_ads or test_closed. Nothing changes at the provider. To compare sources that are not ads of one campaign use jeeta_results_compare. [risk: WRITE]"
        ),
        tool!(
            "ads.test_read",
            "test_read",
            test_read,
            "A campaign's test and where it stands, from the campaign's own daily numbers: arms, each {ad, name, spent_minor, impressions, clicks, results, spend_share_bp (its share of the test's spend: a platform does not split spend evenly between the ads of one ad set, so say so when it is uneven), value (the metric: results, spend per result in minor units, or clicks per 10,000 impressions), sample, enough}; ready (every ad reached the sample), leader (the ad the metric puts first, once ready) and tie. A closed test carries its outcome and the numbers it was decided on. CONFLICT no_test when none is set. [risk: READ]"
        ),
        tool!(
            "ads.test_close",
            "test_close",
            test_close,
            "End a campaign's test: winner (the winning ad's place in the plan) or null to end it without a winner (note required: why). A winner is refused with small_sample until every ad reached the sample (min_sample, samples), with tie when the first two are level, and with not_the_leader (leader) when the metric puts another ad first. Nothing changes at the provider: pausing the ads that lost is jeeta_ads_campaign_move, and what was learned is written with jeeta_results_insight_write. [risk: WRITE]"
        ),
    ]
}
fn campaigns_list<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::campaigns_list(d, c, args(v)?).await?) })
}
fn campaign_get<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::campaign_get(d, c, args(v)?).await?) })
}
fn campaign_propose<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::campaign_propose(d, c, args(v)?).await?) })
}
fn campaign_claim<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::campaign_claim(d, c, args(v)?).await?) })
}
fn campaign_release<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::campaign_release(d, c, args(v)?).await?) })
}
fn plan_submit<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::plan_submit(d, c, args(v)?).await?) })
}
fn campaign_move<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::campaign_move(d, c, args(v)?).await?) })
}
fn campaign_pause<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::campaign_pause(d, c, args(v)?).await?) })
}
fn ad_preview<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::ad_preview(d, c, args(v)?).await?) })
}
fn breakdown<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::breakdown(d, c, args(v)?).await?) })
}
fn placement_check<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::placement_check(d, c, args(v)?).await?) })
}
fn placement_controls_get<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::placement_controls_get(d, c, args(v)?).await?) })
}
fn placement_controls_set<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::placement_controls_set(d, c, args(v)?).await?) })
}
fn audiences_list<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::audiences_list(d, c, args(v)?).await?) })
}
fn signals_check<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::signals_check(d, c, args(v)?).await?) })
}
fn book_get<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        args::<super::NoArgs>(v)?;
        to_json(&ads::book_get(d, c).await?)
    })
}
fn invoice_save<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::invoice_save(d, c, args(v)?).await?) })
}
fn test_set<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::test_set(d, c, args(v)?).await?) })
}
fn test_read<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::test_read(d, c, args(v)?).await?) })
}
fn test_close<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::test_close(d, c, args(v)?).await?) })
}
fn audience_create<'a>(d: &'a Deps, c: &'a Ctx, v: Value) -> ToolFuture<'a> {
    Box::pin(async move { to_json(&ads::audience_create(d, c, args(v)?).await?) })
}
