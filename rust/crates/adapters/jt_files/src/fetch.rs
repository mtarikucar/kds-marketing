use async_trait::async_trait;
use jt_app::{
    error::AppError,
    ports::{connectors::MediaUpload, files::MediaFetcher},
    usecases::studio::files::{limit, validate_upload},
};
use jt_outbound::{Egress, EgressError, EgressScope, Method, Url};
use jt_tenancy::WorkspaceId;
use serde_json::json;
use std::sync::Arc;
/// Fetches a file by its address: from a host the workspace declared, or from any public host name
/// over `https` ([`EgressScope::PublicDocument`]: no IP literal, no port of its own, no address the
/// DNS guard drops). Redirects are refused by the shared client. Every refusal names its reason, so
/// the caller knows whether another address would do.
pub struct CheckedMediaFetcher(pub Arc<Egress>);
#[async_trait]
impl MediaFetcher for CheckedMediaFetcher {
    async fn fetch(
        &self,
        ws: WorkspaceId,
        url: &Url,
        mime: &str,
        filename: &str,
    ) -> Result<MediaUpload, AppError> {
        let max = limit(mime)?;
        if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
            return Err(refused("address_not_public_https"));
        }
        let get = |scope| self.0.prepare(Method::GET, url.clone()).send(scope);
        let mut answer = get(EgressScope::Tenant(ws)).await;
        if matches!(answer, Err(EgressError::HostNotAllowed { .. })) {
            answer = get(EgressScope::PublicDocument).await;
        }
        let mut response = answer.map_err(|e| match e {
            EgressError::Transport(_) | EgressError::Socket => unavailable(),
            EgressError::HostNotAllowed { .. }
            | EgressError::NotPublic { .. }
            | EgressError::Build(_) => refused("address_not_public_https"),
        })?;
        let status = response.status();
        if status.is_server_error() || matches!(status.as_u16(), 408 | 429) {
            return Err(unavailable());
        }
        if status.is_redirection() {
            return Err(refused("address_redirects"));
        }
        if !status.is_success() {
            return Err(refused("address_gives_no_file"));
        }
        if response.content_length().is_some_and(|n| n > max) {
            return Err(refused("file_too_large"));
        }
        let mut bytes = vec![];
        while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
            if bytes.len() as u64 + chunk.len() as u64 > max {
                return Err(refused("file_too_large"));
            }
            bytes.extend_from_slice(&chunk);
        }
        let u = MediaUpload {
            bytes,
            mime: mime.into(),
            filename: filename.into(),
        };
        validate_upload(&u).map_err(|_| refused("file_does_not_match_mime"))?;
        Ok(u)
    }
}

/// The address, or what it answered, cannot be taken: `reason` says which, never the address.
fn refused(reason: &'static str) -> AppError {
    AppError::validation("invalid media", json!({"field": "media", "reason": reason}))
}
// Fetch diagnostics can include URL credentials or response bytes; retain only a closed reason.
fn unavailable() -> AppError {
    AppError::upstream_unavailable("media", "media temporarily unavailable", None)
}
