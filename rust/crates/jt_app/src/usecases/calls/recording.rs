//! A call's stored recording. The line that recorded a call hands the file over once the call is
//! done ([`store`], the voice bridge's key only); it is kept for the call policy's
//! `recording_days` and then deleted ([`purge`], run with the calls' hourly clean-up). A person
//! who manages calls listens to it through a short-lived address ([`get`], `calls.recording`) or
//! deletes it early ([`delete`], `calls.recording_delete`); every listen and every delete is
//! written to the ledger. An erased person's recordings go with them (`ports::erasure`), and a
//! call whose recording reference was emptied takes no file.

use jt_calls::{CallId, RecordingState};
use jt_tenancy::Permission;
use serde::Serialize;
use serde_json::json;
use time::{Duration, OffsetDateTime};
use url::Url;

use super::ledger;
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::calls::{CallRecording, MAX_CALL_PAGE};
use crate::ports::connectors::MediaUpload;
use crate::ports::files::ByteSource;
use crate::ports::studio::FileId;
use crate::usecases::files::CHAT_LIMIT;
use crate::usecases::{Deps, invalid};

/// The type a recording is handed over as.
pub const RECORDING_MIME: &str = "audio/wav";
/// The largest recording kept, in bytes (the file store's limit for an audio file).
pub const RECORDING_LIMIT: u64 = CHAT_LIMIT;
/// How long an address to listen through is good for.
pub const LISTEN_FOR: Duration = Duration::minutes(15);

/// What the bridge is told once its file is kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StoredOut {
    pub call_id: CallId,
    pub size_bytes: u64,
}

/// `calls.recording`: where to listen, and until when the recording is kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RecordingOut {
    pub call_id: CallId,
    pub url: Url,
    #[serde(with = "time::serde::rfc3339")]
    pub url_expires_at: OffsetDateTime,
    pub mime: String,
    pub size_bytes: u64,
    #[serde(with = "time::serde::rfc3339")]
    pub recorded_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub kept_until: OffsetDateTime,
}

/// `calls.recording_delete`: whether there was a recording to delete.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct DeletedOut {
    pub deleted: bool,
}

fn conflict(reason: &str, message: &str) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: message.to_owned(),
        details: json!({ "reason": reason }),
    }
}

fn too_large() -> AppError {
    invalid(
        "body",
        &format!("a recording is at most {RECORDING_LIMIT} bytes"),
    )
}

/// `Ok` when the call the bridge knows as `bridge_call_id` may take a recording now: it is
/// recorded (else `CONFLICT` `not_recorded`: it never was, or its person was erased) and has no
/// stored recording yet (`already_stored`). Its id and the days the policy keeps a recording.
async fn takes(
    deps: &Deps,
    ctx: &Ctx,
    bridge_call_id: &str,
) -> Result<(Box<dyn crate::ports::TenantRepos>, CallId, u16), AppError> {
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let session = r
        .calls()
        .lock_by_bridge_id(bridge_call_id)
        .await?
        .ok_or_else(|| AppError::not_found("no such call"))?;
    if !matches!(session.recording, RecordingState::Recording { .. }) {
        return Err(conflict("not_recorded", "the call is not recorded"));
    }
    if r.calls().recording(session.id).await?.is_some() {
        return Err(conflict(
            "already_stored",
            "the call's recording is already stored",
        ));
    }
    let days = r.calls().policy().await?.recording_days;
    Ok((r, session.id, days))
}

/// Keeps the recording of the call the bridge knows as `bridge_call_id`: the request's whole
/// body, a WAV file (`content_type` `audio/wav`, else `VALIDATION` naming `content_type`) of at
/// most [`RECORDING_LIMIT`] bytes (`declared_len` over it is refused before anything is read; a
/// body that grows past it, or is not a WAV file, is `VALIDATION` naming `body`). Refused for a
/// call that is unknown (`NOT_FOUND`), not recorded (`not_recorded`) or already has its recording
/// (`already_stored`). Kept for the policy's `recording_days`. Writes `calls.recording_stored`.
/// Only the bridge's key.
pub async fn store(
    deps: &Deps,
    ctx: &Ctx,
    bridge_call_id: &str,
    content_type: Option<&str>,
    declared_len: Option<u64>,
    source: &mut dyn ByteSource,
) -> Result<StoredOut, AppError> {
    super::bridge::authorize(ctx)?;
    let mime = content_type
        .and_then(|c| c.split(';').next())
        .map(|c| c.trim().to_ascii_lowercase());
    if !matches!(
        mime.as_deref(),
        Some(RECORDING_MIME | "audio/x-wav" | "audio/wave")
    ) {
        return Err(invalid("content_type", "a recording is audio/wav"));
    }
    if declared_len.is_some_and(|len| len > RECORDING_LIMIT) {
        return Err(too_large());
    }
    // Asked before the body is read, so a file nobody takes is not carried; asked again, under
    // the call's lock, when it is recorded.
    drop(takes(deps, ctx, bridge_call_id).await?);
    let mut bytes = Vec::new();
    while let Some(chunk) = source.next_chunk().await? {
        if (bytes.len() + chunk.len()) as u64 > RECORDING_LIMIT {
            return Err(too_large());
        }
        bytes.extend_from_slice(&chunk);
    }
    let ws = ctx.workspace_id;
    let file = FileId(deps.ids.uuid());
    let upload = MediaUpload {
        bytes,
        mime: RECORDING_MIME.to_owned(),
        filename: format!("{}.wav", file.0),
    };
    let stored = deps.files.put(ws, file, upload).await.map_err(|e| {
        if e.code == ErrorCode::Validation {
            invalid("body", "a recording is a WAV file")
        } else {
            e
        }
    })?;
    let size_bytes = stored.size_bytes;
    let recorded = async {
        let (mut r, call, days) = takes(deps, ctx, bridge_call_id).await?;
        let recording = CallRecording {
            call,
            file,
            mime: RECORDING_MIME.to_owned(),
            size_bytes,
            sha256: stored.sha256,
            created_at: ctx.now,
            expires_at: ctx.now + Duration::days(i64::from(days)),
        };
        r.calls().recording_put(recording).await?;
        let payload = json!({ "call_id": call, "size_bytes": size_bytes, "days": days });
        ledger(r.as_mut(), ctx, "calls.recording_stored", call, payload).await?;
        r.commit().await?;
        Ok::<_, AppError>(call)
    };
    match recorded.await {
        Ok(call_id) => Ok(StoredOut {
            call_id,
            size_bytes,
        }),
        Err(e) => {
            let _ = deps.files.delete(ws, file).await;
            Err(e)
        }
    }
}

/// Where to listen to call `id`'s recording: an address good for [`LISTEN_FOR`], and how long the
/// recording is kept. `NOT_FOUND` for a call that is unknown or has no stored recording. Writes
/// `calls.recording_played`. Needs `calls.manage`.
pub async fn get(deps: &Deps, ctx: &Ctx, id: CallId) -> Result<RecordingOut, AppError> {
    ctx.require(Permission::CallsManage)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let recording = r
        .calls()
        .recording(id)
        .await?
        .ok_or_else(|| AppError::not_found("the call has no stored recording"))?;
    let url_expires_at = ctx.now + LISTEN_FOR;
    // A person listens in the panel (the store's preview pool answers a player's byte ranges);
    // an agent fetches the file as it fetches any other it is shown.
    let url = if ctx.agent_connection_id.is_some() {
        deps.files
            .device_url(ctx.workspace_id, recording.file, url_expires_at)
            .await?
    } else {
        deps.files
            .preview_url(ctx.workspace_id, recording.file, url_expires_at)
            .await?
    };
    ledger(
        r.as_mut(),
        ctx,
        "calls.recording_played",
        id,
        json!({ "call_id": id }),
    )
    .await?;
    r.commit().await?;
    Ok(RecordingOut {
        call_id: id,
        url,
        url_expires_at,
        mime: recording.mime,
        size_bytes: recording.size_bytes,
        recorded_at: recording.created_at,
        kept_until: recording.expires_at,
    })
}

/// Deletes call `id`'s stored recording before its retention ends: the record, then the bytes.
/// `NOT_FOUND` for an unknown call; a call without one answers `deleted: false`. Writes
/// `calls.recording_deleted`. Needs `calls.manage`.
pub async fn delete(deps: &Deps, ctx: &Ctx, id: CallId) -> Result<DeletedOut, AppError> {
    ctx.require(Permission::CallsManage)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    r.calls()
        .lock(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such call"))?;
    let Some(recording) = r.calls().recording(id).await? else {
        return Ok(DeletedOut { deleted: false });
    };
    r.calls().recording_delete(id).await?;
    ledger(
        r.as_mut(),
        ctx,
        "calls.recording_deleted",
        id,
        json!({ "call_id": id, "by": "person" }),
    )
    .await?;
    r.commit().await?;
    // The record is gone: bytes that stay now are nobody's, and the file clean-up takes them.
    let _ = deps.files.delete(ctx.workspace_id, recording.file).await;
    Ok(DeletedOut { deleted: true })
}

/// Deletes the workspace's recordings whose retention ended at or before `now`, bytes then
/// record; how many. A file that cannot be deleted keeps its record and is tried again next time.
pub(crate) async fn purge(deps: &Deps, ctx: &Ctx, now: OffsetDateTime) -> Result<u64, AppError> {
    let ws = ctx.workspace_id;
    let due = {
        let mut r = deps.uow.tenant(ws).await?;
        r.calls().recordings_due(now, MAX_CALL_PAGE).await?
    };
    let mut purged = 0;
    for recording in due {
        match deps.files.delete(ws, recording.file).await {
            Ok(()) => {}
            Err(e) if e.code == ErrorCode::NotFound => {}
            Err(e) => {
                tracing::warn!(workspace_id = %ws, code = e.code.as_str(), "a call recording stays");
                continue;
            }
        }
        let mut r = deps.uow.tenant(ws).await?;
        if r.calls().recording_delete(recording.call).await? {
            let payload = json!({ "call_id": recording.call, "by": "retention" });
            ledger(
                r.as_mut(),
                ctx,
                "calls.recording_deleted",
                recording.call,
                payload,
            )
            .await?;
            r.commit().await?;
            purged += 1;
        }
    }
    Ok(purged)
}
