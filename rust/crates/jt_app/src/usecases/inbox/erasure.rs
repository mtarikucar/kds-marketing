//! Atomic person erasure. Financial references remain attached to an anonymous tombstone.
//!
//! **Raw webhook bodies.** A delivery's raw body is kept once, beside the first event it stored;
//! the erasure removes it from every event that holds a copy of a raw body one of the person's
//! events holds, from every event of a delivery one of the person's events came in (the same
//! provider and receive time), and from every event whose raw body contains one of the person's
//! identity values as stored ([`RAW_IDENTITY_MIN`] bytes at least; a phone number without its
//! `+`, as Meta writes it): the last finds a redelivered batch whose own event of the person was a
//! duplicate. What none of them finds (a raw body naming the person only in another form, such as
//! a number written another way) goes with the raw bodies' 30-day retention.
//!
//! **The module graph.** A record about the person (by their id, or their conversation's) keeps its
//! ids, its numbers and what it was ([`FLOW_WORDS_KEPT`]); its title, its words and what its
//! readers noted go.
use crate::{
    ctx::Ctx,
    error::AppError,
    ports::{TenantRepos, inbox::ErasureLog},
    usecases::{Deps, invalid},
};
use jt_inbox::{IdentityChannel, PersonId, identity_hash};
use jt_ledger::Actor;
use jt_tenancy::Permission;
use serde::Deserialize;
use serde_json::{Value, json};

/// The fewest bytes an identity value must have for the erasure to remove every raw body that
/// contains it: shorter ones would match unrelated bodies too often.
pub const RAW_IDENTITY_MIN: usize = 8;

/// The words a module graph's record about an erased person may keep: what it was, never who.
/// Its numbers, its yes or no fields and its ids (`*_id`) stay too; every other field goes.
pub const FLOW_WORDS_KEPT: [&str; 6] = ["type", "channel", "kind_key", "by", "currency", "status"];

/// The title of a module graph's record about an erased person.
pub const FLOW_ERASED_TITLE: &str = "deleted person";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EraseInput {
    #[serde(default)]
    pub confirm: bool,
}

pub async fn erase(
    deps: &Deps,
    ctx: &Ctx,
    person: PersonId,
    input: EraseInput,
) -> Result<Value, AppError> {
    ctx.require(Permission::InboxManage)?;
    if !input.confirm {
        return Err(invalid("confirm", "confirm must be true to erase a person"));
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.people().lock_workspace().await?;
    let p = r
        .people()
        .lock(person)
        .await?
        .ok_or_else(|| AppError::not_found("no such person"))?;
    if p.merged_into.is_some() {
        return Err(AppError::conflict("erase the surviving person"));
    }
    let conversations = r.conversations().lock_for_person(person).await?;
    // Nothing waits to answer the person automatically.
    for c in &conversations {
        r.auto_reply().queue_delete(c.id).await?;
        // What the owner was asked about them goes too; the tasks are cleared with the journey's.
        r.auto_reply().owner_items_delete(c.id).await?;
    }
    // An order's payment link goes; its reference and amount stay, as a financial record's do.
    // The shop's own copy of the order is the owner's to erase there.
    let ids: Vec<jt_inbox::ConversationId> = conversations.iter().map(|c| c.id).collect();
    r.auto_reply().orders_forget_links(&ids).await?;
    // The pool forgets the business too (spec 2026-10-30-leads-pool-outreach-design.md §3.6):
    // read the person's phone and email before the scrub removes them.
    let contact = contact_keys(r.as_mut(), person).await?;
    crate::usecases::prospects::blocklist::on_person_erased(
        deps,
        ctx,
        r.as_mut(),
        person,
        &contact,
    )
    .await?;
    // The person's outreach stops, their personalization goes (the rows and ids stay).
    crate::usecases::outreach::hooks::on_erased(r.as_mut(), ctx, person).await?;
    if p.erased_at.is_some() {
        r.erasure().scrub(person).await?;
    } else {
        r.erasure()
            .record(ErasureLog {
                workspace_id: ctx.workspace_id,
                person_id: person,
                requested_via: match ctx.actor {
                    Actor::Human { .. } => "panel",
                    Actor::Agent { .. } => "mcp",
                    Actor::System { .. } => "system",
                }
                .into(),
                at: ctx.now,
            })
            .await?;
        r.erasure().scrub(person).await?;
        r.people().set_erased(person, ctx.now).await?;
        super::record(
            r.as_mut(),
            ctx,
            "inbox.person.erased",
            "person",
            person,
            json!({"person_id":person}),
        )
        .await?;
    }
    // The materials that show the person, and the olays naming them (spec 2026-11-03 §9.2), in
    // the same transaction; the materials' bytes go once it is committed (best effort:
    // `StudioFilesCleanup` deletes an erased material's file too).
    let mut files =
        crate::usecases::studio::library::erase_person(deps, r.as_mut(), ctx, person).await?;
    // The files the person sent or was sent, by email (spec 2026-10-30 §3.15) and on chat
    // channels (`media`): their rows lose their names and become `deleted` here; their bytes go
    // once this is committed (best effort: the store's daily sweep deletes a file no row keeps).
    files.extend(r.mail_files().erase_person(person, ctx.now).await?);
    let chat = r.message_media().erase_person(person, ctx.now).await?;
    files.extend(chat.customer);
    // A file the team uploaded and sent only to this person goes with them: its studio record is
    // marked deleted and its bytes go. One that is a library material's stays under the
    // library's own rules (its share, its retention, its own erasure of who it shows), and so does
    // one anything else in the workspace still names: studio (a piece's medium, planned or
    // published, or a publish attempt's), the knowledge base (a note's file, a card's attachment
    // or one of its revisions') or a production's run (a file it worked from). Its chat row is
    // cleared either way; the bytes of one still named are left to the store's own rules
    // (`cleanup_files`), so a post never loses its medium, a note its file, and bytes stay while
    // a publication is queued, sending or uncertain. The Studio control lock (taken above) keeps
    // new references out meanwhile.
    if !chat.uploads.is_empty() {
        let named: std::collections::BTreeSet<_> = r
            .knowledge()
            .referenced_files(&chat.uploads)
            .await?
            .into_iter()
            .chain(r.studio_runs().referenced_files(&chat.uploads).await?)
            .collect();
        let library: std::collections::BTreeSet<_> = r
            .studio_materials()
            .list_materials()
            .await?
            .into_iter()
            .map(|m| m.file_id)
            .collect();
        let usage = r.studio().file_usage().await?;
        let in_use = |id: jt_studio::FileId| {
            usage
                .pieces
                .iter()
                .any(|(_, p)| crate::usecases::studio::files::uses(p, id))
                || usage
                    .attempts
                    .iter()
                    .any(|a| crate::usecases::studio::files::uses(a.piece(), id))
        };
        for id in chat
            .uploads
            .into_iter()
            .filter(|id| !library.contains(id) && !in_use(*id) && !named.contains(id))
        {
            if let Some(mut file) = r.studio().get_file(id).await?
                && file.deleted_at.is_none()
            {
                file.deleted_at = Some(ctx.now);
                r.studio().save_file(file).await?;
            }
            files.push(id);
        }
    }
    r.commit().await?;
    for file in files {
        let _ = deps.files.delete(ctx.workspace_id, file).await;
    }
    Ok(json!({"person_id":person,"erased":true}))
}

/// The person's active phone and email identities as the pool's keys.
async fn contact_keys(
    r: &mut dyn TenantRepos,
    person: PersonId,
) -> Result<Vec<jt_prospects::Key>, AppError> {
    Ok(r.identities()
        .list(person)
        .await?
        .into_iter()
        .filter_map(|i| {
            let kind = match i.channel {
                IdentityChannel::Phone => jt_prospects::KeyKind::Phone,
                IdentityChannel::Email => jt_prospects::KeyKind::Email,
                _ => return None,
            };
            Some(jt_prospects::Key {
                kind,
                value: i.value_normalized,
            })
        })
        .collect())
}

pub(crate) async fn check_identity(
    r: &mut dyn TenantRepos,
    channel: IdentityChannel,
    value: &str,
) -> Result<(), AppError> {
    if r.erasure()
        .is_erased_identity(channel, &identity_hash(channel, value))
        .await?
    {
        return Err(AppError {
            code: crate::error::ErrorCode::Forbidden,
            message: "identity was erased".into(),
            details: json!({"reason":"erased_identity"}),
        });
    }
    Ok(())
}

/// Mask recursively on copies only. Shared by both ledger adapters. As 0019's
/// `inbox_mask_personal`, a public item's envelope loses its `author` and `provider_item` whole,
/// the providers' names (`username`, `userName`, `customerName`) and a string-valued `message`
/// (Facebook's comment text; WhatsApp's `message` is an object, masked within).
/// The bare keys that name a WhatsApp customer inside a `system` message or a `context` object:
/// their new user id, their new number (older system messages), and Meta's customer and identity
/// fields.
const WHATSAPP_INNER: [&str; 4] = ["user_id", "new_wa_id", "customer", "identity"];

pub fn mask_personal(value: &mut Value) {
    match value {
        Value::Object(map) => {
            let cdr = map.get("scenario").and_then(Value::as_str) == Some("cdr");
            for (key, value) in map {
                if (cdr && key == "source")
                    || (key == "message" && value.is_string())
                    || matches!(
                        key.as_str(),
                        "name"
                            | "display_name"
                            | "company"
                            | "phone"
                            | "email"
                            | "body"
                            | "text"
                            | "product"
                            | "from"
                            | "to"
                            | "recipient"
                            | "sender"
                            | "contact"
                            | "subject"
                            | "attachments"
                            | "file_ref"
                            | "location"
                            | "customer_num"
                            | "customer_name"
                            | "note"
                            | "title"
                            | "address"
                            | "field_data"
                            | "recipient_id"
                            | "wa_id"
                            | "image"
                            | "audio"
                            | "video"
                            | "document"
                            | "sticker"
                            | "contacts"
                            | "url"
                            | "link"
                            | "raw"
                            | "row"
                            | "recording"
                            | "crm_id"
                            | "internal_num"
                            | "destination"
                            | "author"
                            | "provider_item"
                            | "username"
                            | "userName"
                            | "customerName"
                            | "thread"
                            | "phone_number"
                            | "full_name"
                            | "first_name"
                            // A WhatsApp customer's business-scoped user id and parent id
                            // (0060), by every name Meta gives them; a bare `user_id` is a
                            // member's in our own payloads (a contact's goes with `contact`,
                            // a system message's and a context's below).
                            | "from_user_id"
                            | "recipient_user_id"
                            | "previous_user_id"
                            | "to_user_id"
                            | "parent_user_id"
                            | "from_parent_user_id"
                            | "to_parent_user_id"
                            | "recipient_parent_user_id"
                            | "previous_parent_user_id"
                            | "recipient_participant_user_id"
                            // A WhatsApp form's answers and an order's items (0062).
                            | "response_json"
                            | "product_items"
                            // A TikTok direct message's conversation (0066): what reads the
                            // person's messages back from TikTok.
                            | "tiktok_conversation"
                    )
                {
                    *value = json!("");
                } else if matches!(key.as_str(), "system" | "context") && value.is_object() {
                    // A WhatsApp system message (a number or a user id changed) and a shared
                    // history message's context name the customer by bare keys (0060).
                    mask_personal(value);
                    if let Some(inner) = value.as_object_mut() {
                        for (k, v) in inner.iter_mut() {
                            if WHATSAPP_INNER.contains(&k.as_str()) {
                                *v = json!("");
                            }
                        }
                    }
                } else {
                    mask_personal(value);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                mask_personal(item);
            }
        }
        _ => {}
    }
}

/// Called under the workspace write lock before accepting personal journey data.
pub(crate) async fn check_person(
    r: &mut dyn TenantRepos,
    person: PersonId,
) -> Result<(), AppError> {
    let p = r
        .people()
        .get(person)
        .await?
        .ok_or_else(|| AppError::not_found("no such person"))?;
    if p.erased_at.is_some() {
        return Err(AppError {
            code: crate::error::ErrorCode::Conflict,
            message: "person was erased".into(),
            details: json!({"reason":"person_erased"}),
        });
    }
    Ok(())
}

/// Identity candidates in provider payloads, normalized in the capability's namespace.
/// Shared by intake and the in-memory erasure inventory. A public item's envelope names its
/// author at `public/author/id` (or, unnamed, as the one-off person of its item), in the
/// namespace of the item's surface (a comment routed to a direct-message sibling is its
/// surface's: `super::public::surface_kind`), scoped to the capability's account (spec §6.6).
pub fn event_identities(
    cap: Option<&jt_capability::Capability>,
    payload: &Value,
) -> Vec<(IdentityChannel, String)> {
    use jt_inbox::{Channel, channel_for_kind, normalise, scope_opaque};
    let namespace = cap.and_then(|c| match c.kind_key.as_str() {
        "facebook_page" => Some(IdentityChannel::Messenger),
        "instagram" => Some(IdentityChannel::InstagramDm),
        kind => channel_for_kind(kind).map(Channel::identity_channel),
    });
    let recipient_namespace = match payload["channel"].as_str() {
        Some("EPOSTA") => Some(IdentityChannel::Email),
        Some("MESAJ" | "ARAMA") => Some(IdentityChannel::Phone),
        _ => namespace,
    };
    let cdr = (payload["scenario"] == "cdr").then_some(IdentityChannel::Phone);
    let mut out = vec![];
    for (path, channel) in [
        ("/from", namespace),
        ("/to", namespace),
        ("/recipient", recipient_namespace),
        ("/source", cdr),
        ("/destination", cdr),
        ("/customer_num", Some(IdentityChannel::Phone)),
        ("/email", Some(IdentityChannel::Email)),
        ("/phone", Some(IdentityChannel::Phone)),
        ("/message/from", Some(IdentityChannel::Phone)),
        ("/messaging/sender/id", namespace),
        ("/messaging/recipient/id", namespace),
        ("/sender/id", namespace),
        ("/recipient/id", namespace),
        ("/status/recipient_id", Some(IdentityChannel::Phone)),
        // A WhatsApp customer's business-scoped user id, with or without their number (0060):
        // their message, its contact, a status, and beside the WhatsApp Business app what the
        // business wrote them, their history and the app's contact.
        ("/message/from_user_id", Some(IdentityChannel::WhatsAppUser)),
        ("/contact/user_id", Some(IdentityChannel::WhatsAppUser)),
        ("/echo/to_user_id", Some(IdentityChannel::WhatsAppUser)),
        (
            "/history_message/from_user_id",
            Some(IdentityChannel::WhatsAppUser),
        ),
        (
            "/history_message/to_user_id",
            Some(IdentityChannel::WhatsAppUser),
        ),
        (
            "/state_sync/contact/user_id",
            Some(IdentityChannel::WhatsAppUser),
        ),
        (
            "/status/recipient_user_id",
            Some(IdentityChannel::WhatsAppUser),
        ),
        // A number onboarded beside the WhatsApp Business app: its shared history (the thread is
        // the customer's number), what the business wrote from the app, and the app's contacts.
        ("/thread", Some(IdentityChannel::Phone)),
        ("/history_message/from", Some(IdentityChannel::Phone)),
        ("/history_message/to", Some(IdentityChannel::Phone)),
        ("/echo/to", Some(IdentityChannel::Phone)),
        (
            "/state_sync/contact/phone_number",
            Some(IdentityChannel::Phone),
        ),
    ] {
        let (Some(channel), Some(candidate)) =
            (channel, payload.pointer(path).and_then(Value::as_str))
        else {
            continue;
        };
        if channel == IdentityChannel::Email {
            for address in candidate.split(|c: char| c.is_whitespace() || "<>,;:\"".contains(c)) {
                if let Ok(v) = normalise(channel, address) {
                    out.push((channel, v));
                }
            }
        } else if let Ok(v) = normalise(channel, candidate) {
            let v = if channel.is_shared() {
                v
            } else {
                let Some(account) = cap.and_then(|c| c.external_id.as_deref()) else {
                    continue;
                };
                scope_opaque(account, &v)
            };
            out.push((channel, v));
        }
    }
    // An author the provider does not name is the one-off person of its item (as intake keys it).
    let author = payload
        .pointer("/public/author/id")
        .and_then(Value::as_str)
        .filter(|a| !a.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| {
            let id = payload.pointer("/public/external_id")?.as_str()?;
            match payload.pointer("/public/kind")?.as_str()? {
                "comment" => Some(format!("c:{id}")),
                _ => None,
            }
        });
    if let Some(cap) = cap
        && let Some(author) = author.as_deref()
        && let Some(channel) =
            jt_inbox::public_channel_for_kind(super::public::surface_kind(&cap.kind_key))
        && let Some(account) = cap.external_id.as_deref().filter(|a| !a.is_empty())
        && let Ok(v) = normalise(channel.identity_channel(), author)
    {
        out.push((channel.identity_channel(), scope_opaque(account, &v)));
    }
    out
}

/// Sanitize before persistence, while holding the workspace write lock shared with erasure.
/// The caller must discard raw for the entire delivery when any item is scrubbed.
pub async fn scrub_inbound(
    r: &mut dyn TenantRepos,
    capability: Option<jt_capability::CapabilityId>,
    payload: &mut Value,
) -> Result<bool, AppError> {
    let mut erased = payload["erased_identity"] == true;
    if let Some(person) = payload["person_id"]
        .as_str()
        .and_then(|s| s.parse::<PersonId>().ok())
    {
        erased |= r.erasure().get(person).await?.is_some();
    }
    let cap = match capability {
        Some(id) => r.capabilities().find(id).await?,
        None => None,
    };
    // A bounce is addressed by the mailer daemon; its original outbound Message-ID is
    // the customer reference. Unknown sends may not have an external message id yet.
    if let Some(cap) = cap.as_ref().filter(|c| c.kind_key == "mailbox")
        && let Some(mid) = payload["message_id"].as_str()
    {
        let mut conversation = r
            .messages()
            .find_by_external_id(cap.id, mid)
            .await?
            .filter(|m| m.direction == jt_inbox::Direction::Outbound)
            .map(|m| m.conversation_id);
        if conversation.is_none()
            && let Some(id) = mid
                .strip_prefix('<')
                .and_then(|s| s.split_once('@'))
                .and_then(|(id, _)| uuid::Uuid::parse_str(id).ok())
            && let Some(row) = r.outbox().get(id).await?
            && row.capability_id == cap.id
            && row.intent["mail"]["message_id"].as_str() == Some(mid)
        {
            conversation = Some(row.conversation_id);
        }
        if let Some(id) = conversation
            && let Some(c) = r.conversations().get(id).await?
            && r.erasure().get(c.person_id).await?.is_some()
        {
            payload["person_id"] = json!(c.person_id);
            erased = true;
        }
    }
    if !erased {
        for (channel, value) in event_identities(cap.as_ref(), payload) {
            if r.erasure()
                .is_erased_identity(channel, &identity_hash(channel, &value))
                .await?
            {
                erased = true;
                break;
            }
        }
    }
    if erased {
        mask_personal(payload);
        payload["erased_identity"] = json!(true);
    }
    Ok(erased)
}
