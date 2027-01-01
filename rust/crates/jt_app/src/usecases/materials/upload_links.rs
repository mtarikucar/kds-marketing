//! Agents' upload links (`studio.file_upload_link`): how any MCP agent hands Jeeta a file that is
//! on its own machine (a photo its own image tool generated) without the bytes passing through
//! the model, the same way for every agent.
//!
//! **The flow.** The agent asks for a link naming the file ([`file_upload_link`]: `request_key`,
//! `filename`, `mime`, as `studio.file_upload` takes them) and gets an address on the public origin
//! of the MCP endpoint, `PUT /mcp/upload/<token>` ([`UPLOAD_ROUTE`]), with a ready-to-run `curl`
//! line. Its own shell sends the file there as the request's whole body; no `Authorization`
//! header: the unguessable token is the capability. The answer is the stored file exactly as
//! `jeeta_studio_file_upload` answers it ([`upload_link_put`]), and the agent goes on with
//! `jeeta_studio_material_add`.
//!
//! **One upload, as `file_upload`'s.** The body goes through `studio.file_upload`'s own path
//! (`files::store_upload`): its type's rules (`files::upload_rules`), checked by its bytes against
//! the type the link names, written under a fresh id, read back and compared, recorded with a
//! ledger entry `studio.file_upload` (`via: link`) whose actor is the agent connection that asked
//! for the link, and kept as the receipt of `request_key`: a link asked for again under the same
//! key, sent the same file, answers the file stored the first time. Before the body is read, the
//! issuing key is resolved again as an MCP request resolves it (`api_keys::principal_of_key`: the
//! key still active, its OAuth grant not revoked, its issuer still an active member, with the
//! permissions their role still grants), and the workspace's status and module are checked as
//! for the tool call (`gate::check_gate`).
//!
//! **Bounds.** A link lives [`LINK_TTL`] and is taken by its first request, whatever its outcome.
//! The body is at most its type's limit and never more than [`LINK_LIMIT`] (what passes
//! Cloudflare's edge); a declared length over it is refused before the body is read, and the body
//! is read as a streamed upload is (idle, rate and deadline bounds), holding one of the
//! workspace's stream turns. An unknown, used or expired token is answered alike, `NOT_FOUND`
//! ([`gone`]), and so is a link whose key no longer resolves: nothing tells one from the other.
//!
//! **Nothing accumulates.** A link is deleted when it is used; expired ones go whenever any link is
//! issued or used; and one key holds at most [`MAX_LIVE_LINKS_PER_KEY`] live links.
//!
//! **Secrets.** The token is random ([`TOKEN_BYTES`] bytes) and stored only as its hash; it never
//! enters a ledger entry, a log line or an error.

use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};

use super::files::{
    Staging, decode, invalid, key, read_whole, store_upload, too_large, upload_rules,
};
use crate::catalog;
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::gate::{StrategyGate, check_gate};
use crate::ports::files::{ByteSource, StoredFile, UploadLinkRow};
use crate::usecases::api_keys::{ctx_for_agent, principal_of_key};
use crate::usecases::{Deps, hash_token};

/// The route of an upload link, on the MCP endpoint's public origin (and under its path, so a
/// proxy that passes `/mcp` passes it with the same body ceiling).
pub const UPLOAD_ROUTE: &str = "/mcp/upload/{token}";
/// What an upload link's path starts with, before its token.
pub const UPLOAD_PATH_PREFIX: &str = "/mcp/upload/";
/// What every upload link's token starts with.
pub const LINK_PREFIX: &str = "jt_upl_";
/// Random bytes in every token.
pub const TOKEN_BYTES: usize = 32;
/// The longest token taken from a path; a longer one is not looked up.
const TOKEN_MAX: usize = 128;
/// How long a link may be used.
pub const LINK_TTL: Duration = Duration::minutes(15);
/// The most live links one key holds: an agent asks for one per file, right before sending it.
pub const MAX_LIVE_LINKS_PER_KEY: u64 = 20;
/// The largest body a link takes, whatever its type's limit: 95 MiB, as a device bridge's file
/// (`usecases::files::DEVICE_FILE_LIMIT`), since Cloudflare refuses a request body over 100 MB at
/// the edge on the Free and Pro plans. A larger video goes by `source_url`.
pub const LINK_LIMIT: u64 = crate::usecases::files::DEVICE_FILE_LIMIT;

/// `studio.file_upload_link`'s request: the file the link takes, as `studio.file_upload` names
/// one.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileUploadLinkInput {
    pub request_key: String,
    pub filename: String,
    pub mime: String,
}

/// `studio.file_upload_link`'s answer: where and how to send the file, until when, and how big it
/// may be; `example` is a `curl` line that sends it once `<path>` is replaced.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UploadLinkOut {
    pub upload_url: String,
    pub method: &'static str,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
    pub max_bytes: u64,
    pub request_key: String,
    pub filename: String,
    pub mime: String,
    pub example: String,
}

/// The answer to a token that cannot be used: unknown, used, expired, or whose key no longer
/// resolves, alike.
pub fn gone() -> AppError {
    AppError::not_found(
        "no such upload link (unknown, used or expired): ask jeeta_studio_file_upload_link for a \
         new one",
    )
}

/// Whether `token` has the shape of an upload link's token: [`LINK_PREFIX`] then base64url, at
/// most `TOKEN_MAX` (128) characters. Anything else is never looked up.
pub fn token_shaped(token: &str) -> bool {
    token.len() <= TOKEN_MAX
        && token.strip_prefix(LINK_PREFIX).is_some_and(|rest| {
            !rest.is_empty()
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

/// The upload URL of `token` under the public base URL `base` (its path kept, without a trailing
/// slash; no query, no fragment).
pub fn upload_url(mut base: url::Url, token: &str) -> url::Url {
    let path = base.path().trim_end_matches('/').to_owned();
    base.set_path(&format!("{path}{UPLOAD_PATH_PREFIX}{token}"));
    base.set_query(None);
    base.set_fragment(None);
    base
}

/// The `curl` line that sends a file of type `mime` to `url`, once `<path>` is replaced.
pub fn example(url: &str, mime: &str) -> String {
    format!("curl -sS -T '<path>' -H 'Content-Type: {mime}' '{url}'")
}

/// `studio.file_upload_link` (agent only; `studio.file_upload`'s permissions): a link the agent's
/// own shell sends the file named by `i` to (`PUT`, the file as the whole body), as
/// `studio.file_upload` would store it ([`upload_link_put`]). Checked now as that upload would
/// be: the request key, a type it takes (and not a QuickTime video), a name the store takes, an
/// active workspace. Needs the caller's agent connection (`FORBIDDEN` `agent_only` without one)
/// and a public base URL (`CONFLICT` `public_base_url_not_configured`). A key holding
/// [`MAX_LIVE_LINKS_PER_KEY`] live links is `CONFLICT` `too_many_upload_links`; expired links go
/// first.
pub async fn file_upload_link(
    d: &Deps,
    ctx: &Ctx,
    i: FileUploadLinkInput,
) -> Result<UploadLinkOut, AppError> {
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.file_upload_link",
    ))?;
    key(&i.request_key)?;
    let (_, type_max) = upload_rules(&i.mime)?;
    if !crate::usecases::files::filename_ok(&i.filename) {
        return Err(invalid());
    }
    // An inactive workspace refuses first, as every Studio write does.
    let mut r = d.uow.tenant(ctx.workspace_id).await?;
    crate::usecases::studio::chain::active(r.as_mut()).await?;
    let Some(connection_id) = ctx.agent_connection_id else {
        return Err(AppError::forbidden_with(
            "an upload link is an agent's: ask for it over MCP",
            json!({"reason":"agent_only"}),
        ));
    };
    let base = d.apps.public_base_url().ok_or_else(|| AppError {
        code: ErrorCode::Conflict,
        message: "public base url not configured".into(),
        details: json!({"reason":"public_base_url_not_configured"}),
    })?;
    let api_key_id = {
        r.agent_connections()
            .find(connection_id)
            .await?
            .ok_or_else(|| AppError::forbidden("unknown agent connection"))?
            .api_key_id
    };
    drop(r);
    let token = format!("{LINK_PREFIX}{}", d.tokens.token(TOKEN_BYTES));
    let expires_at = ctx.now + LINK_TTL;
    let mut p = d.uow.platform().await?;
    p.upload_links_purge(ctx.now).await?;
    let open = p.upload_links_live(api_key_id, ctx.now).await?;
    if open >= MAX_LIVE_LINKS_PER_KEY {
        return Err(AppError::conflict_with(
            format!(
                "at most {MAX_LIVE_LINKS_PER_KEY} upload links are open at once: use one, or \
                 wait until one expires"
            ),
            json!({"reason":"too_many_upload_links","open":open,"max":MAX_LIVE_LINKS_PER_KEY}),
        ));
    }
    p.upload_link_insert(UploadLinkRow {
        id: d.ids.uuid(),
        workspace_id: ctx.workspace_id,
        token_hash: hash_token(&token),
        api_key_id,
        connection_id,
        request_key: i.request_key.clone(),
        filename: i.filename.clone(),
        mime: i.mime.clone(),
        created_at: ctx.now,
        expires_at,
    })
    .await?;
    p.commit().await?;
    let url = upload_url(base, &token).to_string();
    Ok(UploadLinkOut {
        example: example(&url, &i.mime),
        upload_url: url,
        method: "PUT",
        expires_at,
        max_bytes: type_max.min(LINK_LIMIT),
        request_key: i.request_key,
        filename: i.filename,
        mime: i.mime,
    })
}

/// `PUT /mcp/upload/<token>`: stores the file `source` yields (the request's whole body,
/// `declared_len` its `Content-Length` when sent) under the link `token` names, as
/// `studio.file_upload` stores one, and answers it as that tool does. The link is taken first,
/// whatever follows; then, as the module's rules say: its key resolved again, the gate of
/// `studio.file_upload` (`gate` answers the strategy and module questions), the permission, the
/// size, the replay of its request key, the bytes. The `Content-Type` a client sends is not read:
/// the link's type is the file's.
pub async fn upload_link_put(
    d: &Deps,
    gate: &dyn StrategyGate,
    token: &str,
    declared_len: Option<u64>,
    source: &mut dyn ByteSource,
) -> Result<StoredFile, AppError> {
    if !token_shaped(token) {
        return Err(gone());
    }
    let now = d.clock.now();
    let link = {
        let mut p = d.uow.platform().await?;
        let link = p.upload_link_take(&hash_token(token)).await?;
        p.upload_links_purge(now).await?;
        p.commit().await?;
        link
    }
    .filter(|l| l.expires_at > now)
    .ok_or_else(gone)?;
    let ws = link.workspace_id;
    let (principal, status) = {
        let mut r = d.uow.tenant(ws).await?;
        let key = r
            .api_keys()
            .find(link.api_key_id)
            .await?
            .filter(|k| k.workspace_id == ws)
            .ok_or_else(gone)?;
        if r.mcp_oauth()
            .grant_by_key(key.id)
            .await?
            .is_some_and(|g| g.revoked_at.is_some())
        {
            return Err(gone());
        }
        let principal = principal_of_key(r.as_mut(), &key, now).await.map_err(|e| {
            if e.code == ErrorCode::Unauthenticated {
                gone()
            } else {
                e
            }
        })?;
        r.agent_connections()
            .find(link.connection_id)
            .await?
            .filter(|c| c.api_key_id == key.id)
            .ok_or_else(gone)?;
        let status = r.workspace().get().await?.status;
        r.commit().await?;
        (principal, status)
    };
    let use_case = catalog::find("studio.file_upload")
        .ok_or_else(|| AppError::internal("studio.file_upload is not in the catalog"))?;
    check_gate(use_case, status, gate, ws).await?;
    let ctx = ctx_for_agent(&principal, link.connection_id, now);
    ctx.require_any(crate::usecases::studio::permissions::for_use_case(
        "studio.file_upload",
    ))?;
    let (send_only, type_max) = upload_rules(&link.mime)?;
    let max = type_max.min(LINK_LIMIT);
    if declared_len.is_some_and(|len| len > max) {
        return Err(too_large(max));
    }
    let bytes = {
        let _turn = d
            .device_uploads
            .take_stream(ws, principal.issued_by)
            .await?;
        read_whole(source, max).await?
    };
    let sha256: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    // What a replay must match: the same file, sent through a link, under the same name and type.
    let payload = json!(hash_token(
        &json!({"filename":link.filename,"mime":link.mime,"sha256":sha256,"via":"link"})
            .to_string()
    ));
    {
        let mut r = d.uow.tenant(ws).await?;
        crate::usecases::studio::chain::active(r.as_mut()).await?;
        if let Some(v) = r
            .studio()
            .request_replay("studio.file_upload", &link.request_key, &payload)
            .await?
        {
            return decode(v);
        }
    }
    let upload = crate::ports::connectors::MediaUpload {
        bytes,
        mime: link.mime,
        filename: link.filename,
    };
    let mut stage = Staging::new();
    let result = store_upload(
        d,
        &ctx,
        &link.request_key,
        &payload,
        upload,
        send_only,
        Some("link"),
        &mut stage,
    )
    .await;
    stage.compensate(d, ws).await;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_link_shaped_token_is_looked_up() {
        assert!(token_shaped("jt_upl_abcDEF0123-_"));
        for bad in [
            "",
            "jt_upl_",
            "jt_live_abc",
            "jt_upl_abc/def",
            "jt_upl_abc.def",
            "jt_upl_abc%2F",
            "JT_UPL_abc",
        ] {
            assert!(!token_shaped(bad), "{bad:?}");
        }
        assert!(!token_shaped(&format!("jt_upl_{}", "a".repeat(200))));
    }

    #[test]
    fn the_upload_url_keeps_the_base_path_and_drops_query_and_fragment() {
        let base = url::Url::parse("https://example.test/base/?x=1#y").unwrap();
        assert_eq!(
            upload_url(base, "jt_upl_t").as_str(),
            "https://example.test/base/mcp/upload/jt_upl_t"
        );
        let bare = url::Url::parse("https://example.test").unwrap();
        assert_eq!(
            upload_url(bare, "jt_upl_t").as_str(),
            "https://example.test/mcp/upload/jt_upl_t"
        );
        assert_eq!(
            example("https://example.test/mcp/upload/jt_upl_t", "image/png"),
            "curl -sS -T '<path>' -H 'Content-Type: image/png' \
             'https://example.test/mcp/upload/jt_upl_t'"
        );
    }

    #[test]
    fn a_link_never_promises_more_than_the_edge_passes() {
        assert_eq!(LINK_LIMIT, 99_614_720);
        let (_, video) = upload_rules("video/mp4").unwrap();
        assert!(video > LINK_LIMIT);
        let (_, image) = upload_rules("image/png").unwrap();
        assert_eq!(image.min(LINK_LIMIT), image);
        assert!(upload_rules("video/quicktime").is_err());
        assert!(upload_rules("application/x-unknown").is_err());
    }
}
