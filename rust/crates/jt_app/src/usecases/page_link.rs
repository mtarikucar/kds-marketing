//! The address of a page opened by its link alone, with no session: the shoot page
//! (`materials::shoot_page`) and the plan page (`social::plan_page`).
//!
//! A token is the workspace's id and a MAC of the link's nonce under the workspace's key for the
//! page's purpose, each 32 hex digits: the same link is shown again though its address is stored
//! nowhere, and a new nonce ends the old address. Whoever holds one acts as the person who opened
//! it, with what that person may do now ([`issuer`]).
use super::{Deps, mcp_oauth::ct_eq, studio::control::human_approver};
use crate::{ctx::Ctx, error::AppError, ports::TenantRepos};
use hmac::{Hmac, KeyInit, Mac};
use jt_ledger::Actor;
use jt_tenancy::{MembershipStatus, UserId, WorkspaceId};
use sha2::Sha256;
use time::OffsetDateTime;
use uuid::Uuid;

/// Bytes of the MAC a token carries.
const MAC_BYTES: usize = 16;

fn mac(d: &Deps, ws: WorkspaceId, purpose: &str, nonce: Uuid) -> Result<[u8; MAC_BYTES], AppError> {
    let key = d.seal.hmac_key(ws, purpose)?;
    let mut m = Hmac::<Sha256>::new_from_slice(key.as_ref())
        .map_err(|_| AppError::internal("link key unavailable"))?;
    m.update(nonce.as_bytes());
    let mut out = [0; MAC_BYTES];
    out.copy_from_slice(&m.finalize().into_bytes()[..MAC_BYTES]);
    Ok(out)
}

/// The token of the link of `nonce` to `purpose`'s page.
pub(super) fn token(
    d: &Deps,
    ws: WorkspaceId,
    purpose: &str,
    nonce: Uuid,
) -> Result<String, AppError> {
    let mac = Uuid::from_bytes(mac(d, ws, purpose, nonce)?);
    Ok(format!("{}{}", ws.0.simple(), mac.simple()))
}

/// The workspace and the MAC `token` carries; `None` when it has not the shape of one.
pub(super) fn read(token: &str) -> Option<(WorkspaceId, [u8; MAC_BYTES])> {
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let ws = Uuid::try_parse(&token[..32]).ok()?;
    let mac = Uuid::try_parse(&token[32..]).ok()?;
    Some((WorkspaceId(ws), *mac.as_bytes()))
}

/// Whether `given` is the MAC of the link of `nonce` to `purpose`'s page.
pub(super) fn opens(
    d: &Deps,
    ws: WorkspaceId,
    purpose: &str,
    nonce: Uuid,
    given: &[u8; MAC_BYTES],
) -> Result<bool, AppError> {
    Ok(ct_eq(&mac(d, ws, purpose, nonce)?, given))
}

/// The context of `by`, who opened a link, with what they may do now; `None` once they are no
/// longer an owner or manager of the workspace.
pub(super) async fn issuer(
    r: &mut dyn TenantRepos,
    ws: WorkspaceId,
    by: UserId,
    now: OffsetDateTime,
) -> Result<Option<Ctx>, AppError> {
    let Some(membership) = r
        .memberships()
        .find_by_user(by)
        .await?
        .filter(|m| m.status == MembershipStatus::Active)
    else {
        return Ok(None);
    };
    let role = r
        .roles()
        .find(membership.role_id)
        .await?
        .ok_or_else(|| AppError::internal("membership refers to a missing role"))?;
    let ctx = Ctx {
        workspace_id: ws,
        actor: Actor::Human { user_id: by },
        permissions: role.permissions,
        role_key: Some(role.key),
        now,
        agent_connection_id: None,
    };
    Ok(human_approver(&ctx).is_ok().then_some(ctx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_link_shaped_token_is_read() {
        let ws = Uuid::now_v7();
        let good = format!("{}{}", ws.simple(), Uuid::nil().simple());
        assert_eq!(read(&good), Some((WorkspaceId(ws), [0; MAC_BYTES])));
        for bad in [
            "",
            "abc",
            &good[1..],
            &format!("{good}0"),
            &good.replace('0', "g"),
        ] {
            assert_eq!(read(bad), None, "{bad}");
        }
    }
}
