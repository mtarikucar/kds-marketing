use async_trait::async_trait;
use jt_app::{
    error::AppError,
    ports::{
        connectors::MediaUpload,
        files::{MediaFetcher, PageLook},
    },
    usecases::materials::files::{limit, validate_upload},
};
use jt_outbound::{Egress, EgressError, EgressScope, Method, Url};
use jt_tenancy::WorkspaceId;
use serde_json::json;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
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
            EgressError::Transport(_) | EgressError::Socket | EgressError::Resting { .. } => {
                unavailable()
            }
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
    async fn look(&self, ws: WorkspaceId, url: &Url) -> Result<PageLook, AppError> {
        let started = Instant::now();
        let mut url = url.clone();
        for _ in 0..=MAX_HOPS {
            url.set_fragment(None);
            if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
                return Err(refused("address_not_public_https"));
            }
            let get = |scope| {
                self.0
                    .prepare(Method::GET, url.clone())
                    .timeout(LOOK_FOR)
                    .send(scope)
            };
            let mut answer = get(EgressScope::Tenant(ws)).await;
            if matches!(answer, Err(EgressError::HostNotAllowed { .. })) {
                answer = get(EgressScope::PublicDocument).await;
            }
            let mut response = answer.map_err(|_| unavailable())?;
            let status = response.status();
            if status.is_redirection() {
                // Each address is asked for anew under the same rules, so a redirect leads
                // nowhere a visitor's own address could not.
                url = response
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|to| url.join(to).ok())
                    .ok_or_else(|| refused("address_redirects"))?;
                continue;
            }
            let mut page = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
                page.extend_from_slice(&chunk);
                if page.len() > MAX_PAGE {
                    break;
                }
            }
            return Ok(PageLook {
                status: status.as_u16(),
                millis: u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX),
                title: title(&String::from_utf8_lossy(&page)),
            });
        }
        Err(refused("address_redirects"))
    }
}

/// How many redirects a page is followed over, how long each address may take, and how much of a
/// page is read.
const MAX_HOPS: usize = 5;
const LOOK_FOR: Duration = Duration::from_secs(15);
const MAX_PAGE: usize = 3 * 1024 * 1024;

/// What `page` calls itself.
fn title(page: &str) -> Option<String> {
    let lower = page.to_ascii_lowercase();
    let open = lower.find("<title")?;
    let start = open + lower[open..].find('>')? + 1;
    let end = start + lower[start..].find("</title")?;
    let title = page[start..end].split_whitespace().collect::<Vec<_>>();
    let title: String = title.join(" ").chars().take(200).collect();
    (!title.is_empty()).then_some(title)
}

/// The address, or what it answered, cannot be taken: `reason` says which, never the address.
fn refused(reason: &'static str) -> AppError {
    AppError::validation("invalid media", json!({"field": "media", "reason": reason}))
}
// Fetch diagnostics can include URL credentials or response bytes; retain only a closed reason.
fn unavailable() -> AppError {
    AppError::upstream_unavailable("media", "media temporarily unavailable", None)
}

#[cfg(test)]
mod tests {
    use super::title;

    #[test]
    fn a_page_is_named_by_its_title() {
        assert_eq!(
            title("<html><TITLE lang=tr>\n  Kişiye özel \n figür</title>").as_deref(),
            Some("Kişiye özel figür")
        );
        assert_eq!(title("<title></title>"), None);
        assert_eq!(title("yok"), None);
    }
}
