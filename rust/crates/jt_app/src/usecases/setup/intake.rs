//! The welcome form: `/tanisma/<token>`, filled in by whoever knows the business, on their phone,
//! without an account.
//!
//! An owner or manager opens the link and sends it. What comes back is kept as it was written
//! ([`Intake`]) and goes to the knowledge base as a note, on the opener's authority, for the
//! agents to file into cards: the business tells, the agent writes it up. The link ends when it is
//! closed or renewed and with the opener's role. Its token is the workspace's id and a MAC of the
//! link's nonce, as a report's is (`results::share`); one that cannot be used is answered alike
//! whatever is wrong with it.

use std::collections::BTreeMap;

use hmac::{Hmac, KeyInit, Mac};
use jt_ledger::Actor;
use jt_tenancy::{MembershipStatus, Permission, WorkspaceId, WorkspaceStatus};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::Sha256;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{add_note, record};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::ports::TenantRepos;
use crate::ports::setup::Intake;
use crate::usecases::mcp_oauth::ct_eq;
use crate::usecases::{Deps, invalid};

/// The form's address, before its token.
pub const PAGE_PATH: &str = "/tanisma/";
const PURPOSE: &str = "setup.intake_link";
const MAC_BYTES: usize = 16;
/// The longest an answer may be, in characters.
const MAX_ANSWER: usize = 1_500;
/// How many times one form may be sent.
const MAX_SENDS: u32 = 20;

/// The questions, each with the heading its answer gets in the note.
pub const QUESTIONS: &[(&str, &str)] = &[
    ("business", "Ne yapıyoruz"),
    ("products", "Ürünler, hizmetler ve fiyatlar"),
    ("customers", "Müşterilerimiz"),
    ("why_us", "Neden bizi seçiyorlar"),
    ("area", "Teslimat, bölge ve çalışma saatleri"),
    ("voice", "Nasıl konuşuruz"),
    ("never", "Asla söylenmeyecek ve gösterilmeyecekler"),
    ("rivals", "Rakipler ve beğendiğimiz hesaplar"),
    ("goal", "Üç ayda ne olsun istiyoruz"),
    ("dates", "Bizim için önemli günler"),
    ("people", "Kim çeker, kim onaylar"),
];

/// What the page shows: whose form it is and what was sent before.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct IntakePageOut {
    pub business: String,
    pub questions: Vec<&'static str>,
    pub sent: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntakeSendInput {
    /// Who fills it in.
    pub name: String,
    pub answers: BTreeMap<String, String>,
}

fn gone() -> AppError {
    AppError::not_found("no such form (closed, replaced or mistyped)")
}

fn mac(d: &Deps, ws: WorkspaceId, nonce: Uuid) -> Result<[u8; MAC_BYTES], AppError> {
    let key = d.seal.hmac_key(ws, PURPOSE)?;
    let mut m = Hmac::<Sha256>::new_from_slice(key.as_ref())
        .map_err(|_| AppError::internal("link key unavailable"))?;
    m.update(nonce.as_bytes());
    let mut out = [0; MAC_BYTES];
    out.copy_from_slice(&m.finalize().into_bytes()[..MAC_BYTES]);
    Ok(out)
}

pub(super) fn path(d: &Deps, ws: WorkspaceId, nonce: Uuid) -> Result<String, AppError> {
    let mac = Uuid::from_bytes(mac(d, ws, nonce)?);
    Ok(format!("{PAGE_PATH}{}{}", ws.0.simple(), mac.simple()))
}

/// The workspace behind `token`, and the context of the person who opened the link.
async fn opened(
    d: &Deps,
    token: &str,
    now: OffsetDateTime,
) -> Result<(Box<dyn TenantRepos>, Ctx, String), AppError> {
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(gone());
    }
    let part = |n: usize| Uuid::try_parse(&token[n * 32..(n + 1) * 32]).map_err(|_| gone());
    let (ws, given) = (WorkspaceId(part(0)?), part(1)?);
    let mut r = d.uow.tenant(ws).await?;
    // An unknown workspace reads as one that wrote nothing yet.
    let state = r.workspace().setup().await?;
    let (Some(nonce), Some(by)) = (state.link, state.link_by) else {
        return Err(gone());
    };
    if !ct_eq(&mac(d, ws, nonce)?, given.as_bytes()) {
        return Err(gone());
    }
    let workspace = r.workspace().get().await?;
    if workspace.status == WorkspaceStatus::Suspended {
        return Err(gone());
    }
    let member = r
        .memberships()
        .find_by_user(by)
        .await?
        .filter(|m| m.status == MembershipStatus::Active)
        .ok_or_else(gone)?;
    let role = r.roles().find(member.role_id).await?.ok_or_else(gone)?;
    let ctx = Ctx {
        workspace_id: ws,
        actor: Actor::Human { user_id: by },
        permissions: role.permissions,
        role_key: Some(role.key),
        now,
        agent_connection_id: None,
    };
    ctx.require(Permission::TeamManage).map_err(|_| gone())?;
    Ok((r, ctx, workspace.name))
}

fn page(business: String, sent: bool) -> IntakePageOut {
    IntakePageOut {
        business,
        questions: QUESTIONS.iter().map(|(key, _)| *key).collect(),
        sent,
    }
}

/// `workspace.intake`: the form behind `token`. Only whether it was sent is shown, never what
/// was: the link may have been passed on.
pub async fn intake_page(
    d: &Deps,
    token: &str,
    now: OffsetDateTime,
) -> Result<IntakePageOut, AppError> {
    let (mut r, _, business) = opened(d, token, now).await?;
    let sent = r.workspace().setup().await?.intake.is_some();
    Ok(page(business, sent))
}

/// `workspace.intake_send`: what the business tells about itself. Sent again, it adds to what was
/// told: an answer left empty keeps the one before.
pub async fn intake_send(
    d: &Deps,
    token: &str,
    input: IntakeSendInput,
    now: OffsetDateTime,
) -> Result<IntakePageOut, AppError> {
    let name = input.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(invalid("name", "1 to 120 characters"));
    }
    let mut told: BTreeMap<String, String> = BTreeMap::new();
    for (key, answer) in input.answers {
        if !QUESTIONS.iter().any(|(k, _)| *k == key) {
            return Err(invalid("answers", "an unknown question"));
        }
        let answer = answer.trim().to_owned();
        if answer.chars().count() > MAX_ANSWER {
            return Err(invalid(&key, "at most 1500 characters"));
        }
        if !answer.is_empty() {
            told.insert(key, answer);
        }
    }
    if told.is_empty() {
        return Err(invalid("answers", "answer at least one question"));
    }
    let (r, ctx, business) = opened(d, token, now).await?;
    drop(r);
    let mut text = format!("{name} tanışma formunda yazdı:\n");
    let mut new = false;
    {
        let mut r = d.uow.tenant(ctx.workspace_id).await?;
        r.workspace().lock().await?;
        let mut s = r.workspace().setup().await?;
        if s.intakes >= MAX_SENDS {
            return Err(AppError::conflict_with(
                "the form was sent too many times",
                json!({ "reason": "form_full" }),
            ));
        }
        let mut answers = s.intake.take().map(|i| i.answers).unwrap_or_default();
        for (key, heading) in QUESTIONS {
            if let Some(answer) = told.get(*key)
                && answers.get(*key) != Some(answer)
            {
                text.push_str(&format!("\n{heading}:\n{answer}\n"));
                new = true;
            }
        }
        answers.extend(told);
        s.intakes += 1;
        s.intake = Some(Intake {
            at: now,
            name,
            answers,
        });
        r.workspace().save_setup(&s).await?;
        record(
            r.as_mut(),
            &ctx,
            "workspace.intake_received",
            json!({ "times": s.intakes }),
        )
        .await?;
        r.commit().await?;
    }
    if new {
        add_note(d, &ctx, &format!("setup-intake:{}", d.ids.uuid()), text).await?;
    }
    Ok(page(business, true))
}
