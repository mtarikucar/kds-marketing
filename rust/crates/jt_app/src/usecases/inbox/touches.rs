//! Kaynak izi: where a customer came from. A message that arrived through an ad, a post or a
//! link names it (WhatsApp's `referral`; Messenger's and Instagram's `referral`, on the message
//! or beside it), and so does a lead form; each is kept once per journey event
//! ([`crate::ports::inbox::TouchRow`]), so a sale can be traced to what brought the customer.
//!
//! Only what the platform said is kept: its ids, its own link and headline, the click id a sale
//! reported back must carry. Never the customer's words.
use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{TenantRepos, inbox::TouchRow},
    usecases::Deps,
};
use jt_capability::Capability;
use jt_connector::{InboundEvent, Provider};
use jt_inbox::{Channel, ConversationId, JourneyId};
use serde_json::Value;

/// What a touch says, before it is tied to a journey.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    pub kind: String,
    pub ad_id: Option<String>,
    pub post_id: Option<String>,
    pub source_url: Option<String>,
    pub headline: Option<String>,
    pub click_id: Option<String>,
    pub reference: Option<String>,
}

fn text(v: &Value, key: &str, max: usize) -> Option<String> {
    let s = v.get(key)?;
    let s = match s {
        Value::String(s) => s.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    (!s.is_empty()).then(|| s.chars().filter(|c| !c.is_control()).take(max).collect())
}

/// The source a Meta message event names, if it names one.
pub fn seen_in(event: &InboundEvent, channel: Channel) -> Option<Seen> {
    if event.provider != Provider::Meta {
        return None;
    }
    match channel {
        // WhatsApp: `messages[].referral` {source_url, source_id, source_type, headline, ctwa_clid}.
        Channel::WhatsApp => {
            let r = event.payload["message"].get("referral")?;
            let kind = text(r, "source_type", 64).unwrap_or_else(|| "ad".into());
            let id = text(r, "source_id", 200);
            Some(Seen {
                ad_id: if kind == "post" { None } else { id.clone() },
                post_id: if kind == "post" { id } else { None },
                kind,
                source_url: text(r, "source_url", 2000)
                    .filter(|u| u.starts_with("https://") || u.starts_with("http://")),
                headline: text(r, "headline", 500),
                click_id: text(r, "ctwa_clid", 500),
                reference: None,
            })
        }
        // Messenger and Instagram: `messaging[].referral` or `messaging[].message.referral`
        // {ref, ad_id, source (ADS, SHORTLINK, …), type, ads_context_data {ad_title, post_id}}.
        Channel::Messenger | Channel::InstagramDm => {
            let m = &event.payload["messaging"];
            let r = m
                .get("referral")
                .or_else(|| m.get("message").and_then(|x| x.get("referral")))
                .or_else(|| m.get("postback").and_then(|x| x.get("referral")))?;
            let ad_id = text(r, "ad_id", 200);
            let context = r.get("ads_context_data").unwrap_or(&Value::Null);
            let source = text(r, "source", 64).map(|s| s.to_lowercase());
            let kind = if ad_id.is_some() || source.as_deref() == Some("ads") {
                "ad".to_owned()
            } else {
                source.unwrap_or_else(|| "link".into())
            };
            Some(Seen {
                kind,
                ad_id,
                post_id: text(context, "post_id", 200),
                source_url: None,
                headline: text(context, "ad_title", 500),
                click_id: None,
                reference: text(r, "ref", 500),
            })
        }
        _ => None,
    }
}

/// Keeps what `seen` says for `journey`, once per `event_key`. Answers whether it was new.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn keep(
    deps: &Deps,
    ctx: &Ctx,
    r: &mut dyn TenantRepos,
    journey: JourneyId,
    conversation: Option<ConversationId>,
    cap: Option<&Capability>,
    channel: &str,
    event_key: String,
    at: time::OffsetDateTime,
    seen: Seen,
) -> Result<bool, AppError> {
    r.touches()
        .insert_if_new(&TouchRow {
            id: deps.ids.uuid(),
            workspace_id: ctx.workspace_id,
            journey_id: journey,
            conversation_id: conversation,
            capability_id: cap.map(|c| c.id),
            channel: channel.chars().take(64).collect(),
            kind: seen.kind.chars().take(64).collect(),
            ad_id: seen.ad_id,
            post_id: seen.post_id,
            source_url: seen.source_url,
            headline: seen.headline,
            click_id: seen.click_id,
            reference: seen.reference,
            event_key,
            at,
        })
        .await
}

/// The first touch of `journey`: what brought the customer this time, if anything named it.
pub(crate) async fn first(
    r: &mut dyn TenantRepos,
    journey: JourneyId,
) -> Result<Option<TouchRow>, AppError> {
    Ok(r.touches()
        .for_journeys(&[journey])
        .await?
        .into_iter()
        .next())
}

/// A touch as the shared records carry it (lead, sale): the platform's ids and words, no click
/// id (that one stays inside Jeeta, for reporting a sale back).
pub fn as_record(t: &TouchRow) -> Value {
    serde_json::json!({
        "channel": t.channel,
        "kind": t.kind,
        "ad_id": t.ad_id,
        "post_id": t.post_id,
        "source_url": t.source_url,
        "headline": t.headline,
        "at": crate::usecases::formats::moment(t.at),
    })
}
