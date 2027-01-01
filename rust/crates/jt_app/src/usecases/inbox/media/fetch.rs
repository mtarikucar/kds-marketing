//! The job that brings waiting files from their provider, and lets old ones go.

use super::*;

/// What one workspace's turn of the job did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaRun {
    /// Files tried.
    pub fetched: u64,
    /// Files stored.
    pub stored: u64,
    /// Files refused or given up on (`failed`).
    pub refused: u64,
    /// Fetches that failed and wait to be tried again.
    pub retried: u64,
    /// Files past their retention let go of.
    pub purged: u64,
}

pub(super) fn warn(ws: WorkspaceId, code: &str) {
    tracing::warn!(job = "inbox_media", workspace_id = %ws, code, "a chat file failed");
}

/// Workspace `ws`'s turn of the `inbox_media` job at `now`, until `deadline`: the customers'
/// files past [`RETENTION`] go first, then at most [`RUN_PER_WORKSPACE`] due files are fetched,
/// one after the other.
pub async fn run_workspace(
    deps: &Deps,
    ws: WorkspaceId,
    now: OffsetDateTime,
    deadline: std::time::Instant,
) -> Result<MediaRun, AppError> {
    let mut run = MediaRun {
        purged: purge(deps, ws, now).await?,
        ..MediaRun::default()
    };
    let due = {
        let mut r = deps.uow.tenant(ws).await?;
        r.message_media().due(now, RUN_PER_WORKSPACE).await?
    };
    for id in due {
        if std::time::Instant::now() >= deadline {
            break;
        }
        match fetch_one(deps, ws, id, now).await {
            Ok(Fetched::Stored) => {
                run.fetched += 1;
                run.stored += 1;
            }
            Ok(Fetched::Refused) => {
                run.fetched += 1;
                run.refused += 1;
            }
            Ok(Fetched::Retry) => {
                run.fetched += 1;
                run.retried += 1;
            }
            Ok(Fetched::NotDue) => {}
            Err(e) => {
                run.retried += 1;
                warn(ws, e.code.as_str());
            }
        }
    }
    Ok(run)
}

/// Lets go of the customers' files stored before `now - RETENTION`: marked `deleted`
/// (`retention`) in one transaction, their bytes deleted once it is committed (best effort: the
/// store's sweep deletes what is left). How many.
pub(super) async fn purge(
    deps: &Deps,
    ws: WorkspaceId,
    now: OffsetDateTime,
) -> Result<u64, AppError> {
    let mut r = deps.uow.tenant(ws).await?;
    let due = r
        .message_media()
        .due_for_purge(now - RETENTION, PURGE_PER_WORKSPACE)
        .await?;
    if due.is_empty() {
        return Ok(0);
    }
    let mut gone = Vec::with_capacity(due.len());
    for mut row in due {
        if let Some(file) = row.file_id.filter(|_| row.owns_bytes()) {
            gone.push(file);
        }
        row.state = MediaState::Deleted;
        row.reason = Some(MediaReason::Retention);
        row.deleted_at = Some(now);
        row.file_id = None;
        row.provider_media_id = None;
        row.filename = String::new();
        r.message_media().save(&row).await?;
    }
    r.commit().await?;
    let purged = gone.len() as u64;
    for file in gone {
        if deps.files.delete(ws, file).await.is_err() {
            warn(ws, "purge_delete_failed");
        }
    }
    Ok(purged)
}

pub(super) enum Fetched {
    Stored,
    Refused,
    Retry,
    NotDue,
}

/// When a file that failed its `attempts`th fetch is tried again: `None` once they are spent.
pub(super) fn next_attempt(attempts: u32, now: OffsetDateTime) -> Option<OffsetDateTime> {
    if attempts >= MAX_ATTEMPTS {
        return None;
    }
    let wait = BACKOFF_MINUTES[(attempts.max(1) as usize - 1).min(BACKOFF_MINUTES.len() - 1)];
    Some(now + Duration::minutes(wait))
}

/// What a failed fetch makes of a file: `Ok(reason)` to give up with, `Err(())` to try again.
pub(super) fn classify(e: &ConnectorError) -> Result<MediaReason, ()> {
    match e {
        ConnectorError::Permanent { reason, .. } if reason.contains("too large") => {
            Ok(MediaReason::TooLarge)
        }
        // The file's host is not one this server may reach (TikTok's download host before the
        // operator allows it): unavailable, not expired.
        ConnectorError::Permanent {
            cause: Some(jt_connector::Cause::MediaUnfetched),
            ..
        } => Ok(MediaReason::Unavailable),
        ConnectorError::Permanent { .. } => Ok(MediaReason::Expired),
        _ => Err(()),
    }
}

/// Fetches pending file `id`: the attempt is counted (and the next one timed) before the provider
/// is called, so a crash never turns into a fetch loop; the fetch runs outside any transaction;
/// what it brought is checked, stored, and recorded under the row's lock.
pub(super) async fn fetch_one(
    deps: &Deps,
    ws: WorkspaceId,
    id: Uuid,
    now: OffsetDateTime,
) -> Result<Fetched, AppError> {
    let (row, access, target) = {
        let mut r = deps.uow.tenant(ws).await?;
        let Some(mut row) = r.message_media().lock(id).await? else {
            return Ok(Fetched::NotDue);
        };
        if row.state != MediaState::Pending || row.next_attempt_at.is_some_and(|at| at > now) {
            return Ok(Fetched::NotDue);
        }
        // Its attempts spent and still pending: the last one failed past the point where it is
        // settled (the store refused the bytes, the record could not be written, the process
        // stopped). Given up, never fetched again.
        if row.attempts >= MAX_ATTEMPTS {
            give_up(&mut row, MediaReason::Unavailable);
            r.message_media().save(&row).await?;
            r.commit().await?;
            return Ok(Fetched::Refused);
        }
        if r.message_media()
            .provider_bytes_since(now - Duration::hours(24))
            .await?
            >= MAX_DAILY_BYTES
        {
            // Past the day's bytes: the file waits (its media id kept, no attempt counted) and is
            // fetched once the day's window lets it, while the provider still serves it.
            row.next_attempt_at = Some(now + DAILY_LIMIT_WAIT);
            r.message_media().save(&row).await?;
            r.commit().await?;
            return Ok(Fetched::Retry);
        }
        let capability = r.capabilities().find(row.capability_id).await?;
        let access = match capability.filter(|c| c.status != StoredStatus::Retired) {
            Some(c) => r
                .capabilities()
                .read_sealed(c.id)
                .await?
                .and_then(|sealed| open_credential(deps, ws, &sealed).ok())
                .map(|credential| (credential, c)),
            None => None,
        };
        let target = match target(r.as_mut(), &row).await? {
            Some(target) => target,
            None => {
                // Nothing names the file any more (its event erased or gone): given up at once.
                give_up(&mut row, MediaReason::Expired);
                r.message_media().save(&row).await?;
                r.commit().await?;
                return Ok(Fetched::Refused);
            }
        };
        row.attempts += 1;
        row.next_attempt_at = next_attempt(row.attempts, now);
        if access.is_none() {
            // No credential to fetch with (yet): tried again after the backoff, then given up.
            if row.next_attempt_at.is_none() {
                give_up(&mut row, MediaReason::Unavailable);
                r.message_media().save(&row).await?;
                r.commit().await?;
                return Ok(Fetched::Refused);
            }
            r.message_media().save(&row).await?;
            r.commit().await?;
            warn(ws, "no_credential");
            return Ok(Fetched::Retry);
        }
        r.message_media().save(&row).await?;
        r.commit().await?;
        (row, access, target)
    };
    let Some((credential, capability)) = access else {
        return Ok(Fetched::Retry);
    };
    let fetched = fetch(deps, &capability, &credential, row.kind, &target).await;
    // A file found by its event's address was named no type: the download's is taken as its
    // declared one (never trusted either).
    let declared = match fetched.as_ref() {
        Ok(media) if row.declared_mime == OCTET_STREAM && !media.mime.trim().is_empty() => {
            super::super::attachments::record_mime(&media.mime)
        }
        _ => row.declared_mime.clone(),
    };
    let outcome = match fetched {
        Ok(media) => match check(row.kind, &declared, &media.data) {
            Ok(checked) => Ok((media.data, checked)),
            Err(reason) => Err(Some(reason)),
        },
        Err(e) => match classify(&e) {
            Ok(reason) => Err(Some(reason)),
            Err(()) => Err(None),
        },
    };
    let (bytes, checked) = match outcome {
        Ok(found) => found,
        Err(reason) => {
            let mut r = deps.uow.tenant(ws).await?;
            let Some(mut current) = r.message_media().lock(id).await? else {
                return Ok(Fetched::NotDue);
            };
            if current.state != MediaState::Pending {
                return Ok(Fetched::NotDue);
            }
            let reason = reason.or_else(|| {
                current
                    .next_attempt_at
                    .is_none()
                    .then_some(MediaReason::Unavailable)
            });
            let fetched = match reason {
                Some(reason) => {
                    give_up(&mut current, reason);
                    Fetched::Refused
                }
                None => Fetched::Retry,
            };
            r.message_media().save(&current).await?;
            r.commit().await?;
            if matches!(fetched, Fetched::Retry) {
                warn(ws, "fetch_failed");
            }
            return Ok(fetched);
        }
    };
    let file = FileId(deps.ids.uuid());
    let (mime, name) = match row.kind {
        MediaKind::Image | MediaKind::Audio | MediaKind::Video => {
            (checked.mime.clone(), stored_name(&checked.mime))
        }
        MediaKind::Document => (
            OCTET_STREAM.to_owned(),
            super::super::attachments::store_name(&row.filename),
        ),
    };
    let size = bytes.len() as u64;
    let kept = deps
        .files
        .put(
            ws,
            file,
            MediaUpload {
                bytes,
                mime,
                filename: name,
            },
        )
        .await?;
    let saved = async {
        let mut r = deps.uow.tenant(ws).await?;
        let Some(mut current) = r.message_media().lock(id).await? else {
            return Ok(false);
        };
        // Erased (or settled) while it was fetched: the bytes are not kept.
        if current.state != MediaState::Pending {
            return Ok(false);
        }
        current.state = MediaState::Stored;
        current.declared_mime = declared;
        current.file_id = Some(file);
        current.provider_media_id = None;
        current.mime = Some(checked.mime.clone());
        current.size_bytes = Some(size);
        current.sha256 = Some(kept.sha256.clone());
        current.width = checked.width;
        current.height = checked.height;
        current.next_attempt_at = None;
        current.stored_at = Some(now);
        r.message_media().save(&current).await?;
        r.commit().await?;
        Ok::<bool, AppError>(true)
    }
    .await;
    match saved {
        Ok(true) => Ok(Fetched::Stored),
        other => {
            let _ = deps.files.delete(ws, file).await;
            other.map(|_| Fetched::NotDue)
        }
    }
}

/// The name a stored image, audio or video of type `mime` is kept under (the store takes a name;
/// never a customer's).
pub(crate) fn stored_name(mime: &str) -> String {
    match mime {
        "image/png" => "image.png",
        "image/webp" => "image.webp",
        "image/gif" => "image.gif",
        "audio/ogg" => "audio.ogg",
        "audio/mpeg" => "audio.mp3",
        "audio/mp4" => "audio.m4a",
        "audio/aac" => "audio.aac",
        "audio/amr" => "audio.amr",
        "audio/wav" => "audio.wav",
        "video/mp4" => "video.mp4",
        "video/quicktime" => "video.mov",
        "video/3gpp" => "video.3gp",
        "video/webm" => "video.webm",
        _ => "image.jpg",
    }
    .into()
}

/// A file given up on with `reason`: `failed`, its media id gone, nothing left to try.
pub(super) fn give_up(row: &mut MessageMediaRow, reason: MediaReason) {
    row.state = MediaState::Failed;
    row.reason = Some(reason);
    row.provider_media_id = None;
    row.next_attempt_at = None;
}

/// What a pending file is fetched by: its media id, the address its event names (with the
/// message's provider id, for a fresh one), or the conversation, message and media ids its event
/// names (TikTok).
pub(super) enum Target {
    MediaId(String),
    Address(WebhookMedia),
    Conversation(crate::ports::connectors::ConversationMedia),
}

/// What pending `row` is fetched by: its media id; or, for a file found by its event's address,
/// that address as the message's stored event names it (empty once the event no longer names
/// it: the adapter may still ask for a fresh one by the message's id). `None` when nothing names
/// it any more: no media id, no message's id, no stored event, or an event masked because its
/// sender was erased (`consumer::masked_by_erasure`).
pub(super) async fn target(
    r: &mut dyn TenantRepos,
    row: &MessageMediaRow,
) -> Result<Option<Target>, AppError> {
    if row.locator == MediaLocator::MediaId {
        return Ok(row.provider_media_id.clone().map(Target::MediaId));
    }
    let Some(external) = r
        .messages()
        .get(row.message_id)
        .await?
        .and_then(|m| m.external_id)
    else {
        return Ok(None);
    };
    let Some(event) = r
        .inbound_events()
        .find_external(jt_connector::Provider::Meta, &external)
        .await?
    else {
        // A TikTok message's file: its event is TikTok's, keyed by the message's id.
        let Some(event) = r
            .inbound_events()
            .find_external(
                jt_connector::Provider::Tiktok,
                &format!("{}{external}", super::super::tiktok::DM_EVENT_PREFIX),
            )
            .await?
        else {
            return Ok(None);
        };
        return Ok(
            super::super::tiktok::conversation_media(&event.payload, &external, row.kind)
                .map(Target::Conversation),
        );
    };
    if super::super::consumer::masked_by_erasure(&event.payload) {
        return Ok(None);
    }
    Ok(Some(Target::Address(webhook_media(
        &event.payload,
        external,
        row.position,
        row.kind,
    ))))
}

/// The file at `position` (of `kind`) of message `external` as its stored event `payload` names
/// it, for `MessagingSender::fetch_webhook_media`: its address (empty when the event no longer
/// names one), and how many attachments the event names, so a fresh address is taken only for
/// the very file the row is.
pub(crate) fn webhook_media(
    payload: &Value,
    external: String,
    position: u8,
    kind: MediaKind,
) -> WebhookMedia {
    let attachments = payload["messaging"]["message"]["attachments"]
        .as_array()
        .map_or(0, |all| u8::try_from(all.len()).unwrap_or(u8::MAX));
    WebhookMedia {
        url: event_address(payload, position).unwrap_or_default(),
        message_id: external,
        index: position,
        kind,
        attachments,
    }
}

/// Fetches a file of `kind` from capability `capability`'s provider by `target`, within
/// [`FETCH_TIMEOUT`] and its kind's size limit ([`max_bytes`]). A provider that gives no media is
/// a permanent refusal (`expired`).
pub(super) async fn fetch(
    deps: &Deps,
    capability: &Capability,
    credential: &jt_connector::Credential,
    kind: MediaKind,
    target: &Target,
) -> Result<crate::ports::connectors::Media, ConnectorError> {
    let provider = jt_connector::provider_for_kind(&capability.kind_key)
        .ok_or_else(|| ConnectorError::permanent("the capability has no provider"))?;
    let sender = deps
        .connectors
        .messaging(provider)
        .ok_or_else(|| ConnectorError::transient("no messaging adapter"))?;
    let limit = max_bytes(kind) as usize;
    let public = adapter_public(capability);
    let fetched = match target {
        Target::MediaId(media_id) => {
            tokio::time::timeout(
                FETCH_TIMEOUT,
                sender.fetch_media(credential, &public, media_id, limit),
            )
            .await
        }
        Target::Address(file) => {
            tokio::time::timeout(
                FETCH_TIMEOUT,
                sender.fetch_webhook_media(credential, &public, file, limit),
            )
            .await
        }
        Target::Conversation(file) => {
            tokio::time::timeout(
                FETCH_TIMEOUT,
                sender.fetch_conversation_media(credential, &public, file, limit),
            )
            .await
        }
    };
    match fetched {
        Ok(Ok(Some(media))) => Ok(media),
        Ok(Ok(None)) => Err(ConnectorError::permanent("the provider gives no media")),
        Ok(Err(e)) => Err(e),
        Err(_) => Err(ConnectorError::transient("the media fetch timed out")),
    }
}
