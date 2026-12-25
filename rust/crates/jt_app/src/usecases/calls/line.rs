//! The phone line's setup: whether a call can be made right now and, when not, the one next thing
//! to do ([`get`], the same answer for the screen, the call button and an agent), the way to a line
//! the workspace is on ([`setup`]), and the proof that a line rings the caller's own phone
//! ([`test()`], [`confirm`]).
//!
//! None of it needs the calls module's capability (`gate::SETUP`): it is how the module gets one.

use jt_calls::line::{
    LineRecipe, LineSetup, LineTest, NETGSM_PBX, NETSIPP_PBX, OWN_PHONE, RECIPES, REP_LINES,
    SetupStage, TEST_GAP_S, VERIMOR_PBX, recipe,
};
use jt_capability::{
    Capability, CapabilityId, EffectiveStatus, Evidence, NewCapability, Policy, StoredStatus,
    effective_status,
};
use jt_connector::provider_for_kind;
use jt_ledger::Actor;
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};

use super::bridge::VOICE_BRIDGE_KIND;
use super::{extension_is_valid, ledger, line_capability, queue};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::{CapabilityFilter, TenantRepos};
use crate::usecases::capabilities::{append, version_in_force};
use crate::usecases::connector::{adapter_public, open_credential, reconnect_required};
use crate::usecases::failure::failure_reason;
use crate::usecases::readiness::{Check, CheckState, ready};
use crate::usecases::{Deps, invalid};

/// A phone line as the setup shows it.
#[derive(Clone, Debug, Serialize)]
pub struct LineView {
    pub capability_id: CapabilityId,
    pub kind: String,
    pub name: String,
    /// The number the person called sees, when the line has one of its own.
    pub number: Option<String>,
    /// Whether a call can go out through it now.
    pub ready: bool,
    pub checks: Vec<Check>,
    /// When its account was last asked.
    #[serde(with = "time::serde::rfc3339::option")]
    pub checked_at: Option<OffsetDateTime>,
}

/// The caller's own phone.
#[derive(Clone, Debug, Default, Serialize)]
pub struct MyPhone {
    /// The phone or extension a line rings first.
    pub phone: Option<String>,
    pub tested: Option<LineTest>,
}

/// Whether the caller can make a call, and what stands in the way.
#[derive(Clone, Debug, Serialize)]
pub struct LineOut {
    pub ready: bool,
    /// The line a call goes through when none is named.
    pub line: Option<CapabilityId>,
    /// What the caller and the workspace need besides a line.
    pub checks: Vec<Check>,
    pub lines: Vec<LineView>,
    pub me: MyPhone,
    /// The way to a line the workspace is on, while it has not arrived.
    pub setup: Option<LineSetup>,
    pub recipes: &'static [LineRecipe],
}

/// `calls.line_setup`: the way chosen, or nothing to leave it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupInput {
    /// The kind of one of the recipes. `own_phone` is a line at once.
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub stage: SetupStage,
}

/// `calls.line_test`: ring my own phone.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestInput {
    #[serde(default)]
    pub capability_id: Option<CapabilityId>,
    /// The phone (or extension) to ring; the caller's stored one when left out.
    #[serde(default)]
    pub phone: Option<String>,
}

/// What the line said about a test.
#[derive(Clone, Debug, Serialize)]
pub struct TestOut {
    /// The line said the phone was picked up.
    pub picked_up: bool,
    /// Why nothing rang (the failure line), when the line refused.
    pub failure: Option<String>,
    pub line: LineOut,
}

/// `calls.line_confirm`: what the person heard.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfirmInput {
    pub rang: bool,
}

/// The number the person called sees: the line's own, as its connection names it. `None` for a
/// line without one, and for one whose number was not given.
pub(crate) fn line_number(line: &Capability) -> Option<String> {
    let access = &line.connector_public["access"];
    let number = |key: &str| {
        let digits: String = access[key]
            .as_str()?
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        (digits.len() >= 7).then_some(digits)
    };
    match line.kind_key.as_str() {
        NETGSM_PBX => number("trunk").or_else(|| number("pbxnum")),
        // Its line is held by a name, which is most often the number itself.
        NETSIPP_PBX => number("trunk").or_else(|| number("service")),
        VERIMOR_PBX => number("number"),
        _ => None,
    }
}

/// The one of `lines` the event `payload` tells of: the only one there is; of several, the one whose
/// outside line, or whose number, the event names (`None` when none or more than one fits).
pub(crate) fn line_told(lines: &[Capability], payload: &Value) -> Option<CapabilityId> {
    if let [only] = lines {
        return Some(only.id);
    }
    let raw = &payload["raw"];
    let one = |fits: &dyn Fn(&Capability) -> bool| {
        let mut found = lines.iter().filter(|l| fits(l));
        found.next().filter(|_| found.next().is_none())
    };
    let named = raw["trunk"].as_str().map(str::trim).unwrap_or_default();
    let by_name = one(&|line| {
        !named.is_empty() && line.connector_public["access"]["trunk"].as_str() == Some(named)
    });
    let by_number = || {
        ["trunk", "incoming_number", "pbx_num"]
            .iter()
            .find_map(|key| {
                let told = raw[*key].as_str()?;
                one(&|line| line_number(line).is_some_and(|own| same_number(&own, told)))
            })
    };
    by_name.or_else(by_number).map(|l| l.id)
}

/// How the line calls out, as people read it: its number, a Netsipp line by its name there.
fn line_label(line: &Capability) -> Option<String> {
    let held = if line.kind_key == NETSIPP_PBX {
        line.connector_public["access"]["trunk"]
            .as_str()
            .map(str::to_owned)
    } else {
        line_number(line)
    };
    held.map(|l| spoken(&l))
}

/// Whether two numbers are one, however each is written (`0850…`, `90850…`, `850…`).
pub(crate) fn same_number(a: &str, b: &str) -> bool {
    let tail = |n: &str| {
        let digits: Vec<char> = n.chars().filter(char::is_ascii_digit).collect();
        (digits.len() >= 10).then(|| digits[digits.len() - 10..].to_vec())
    };
    tail(a).is_some_and(|a| tail(b) == Some(a))
}

/// A Turkish amount (`1.234,56`) or a plain one (`12.5`) as a number.
fn amount(text: &str) -> Option<f64> {
    let kept: String = text
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, ',' | '.' | '-'))
        .collect();
    let plain = if kept.contains(',') {
        kept.replace('.', "").replace(',', ".")
    } else {
        kept
    };
    plain.parse().ok()
}

/// Whether a package of the account is talk time. The list also names app seats (`Netsipp+
/// Mobil`) and message packages, and neither pays for a call.
fn talk_time(name: &str) -> bool {
    // `İ` lowers to an `i` and a dot of its own.
    name.to_lowercase()
        .replace('\u{307}', "")
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| {
            matches!(word, "dk" | "ses" | "heryöne")
                || word.starts_with("dakika")
                || word.starts_with("konuşma")
        })
}

/// What the line's account has left to call with, from its last successful probe: its credit,
/// else a package of talk time.
fn balance(facts: &Value) -> (CheckState, Option<String>) {
    let found = &facts["balance"];
    if !found.is_object() {
        // `no_package`: the credentials work and the account holds nothing at all.
        return if facts["balance_note"] == json!("no_package") {
            (CheckState::Missing, None)
        } else {
            (CheckState::Unknown, None)
        };
    }
    let credit = found["credit"].as_str();
    if let Some(text) = credit
        && amount(text).is_some_and(|a| a > 0.0)
    {
        return (CheckState::Ok, Some(format!("{} TL", text.trim())));
    }
    let package = found["packages"].as_array().and_then(|all| {
        all.iter().find_map(|p| {
            let left = p["remaining"].as_str()?;
            let name = p["name"].as_str().unwrap_or_default().trim();
            (talk_time(name) && amount(left)? > 0.0).then(|| {
                format!("{} {name}", left.trim()).trim().to_owned()
            })
        })
    });
    match (package, credit) {
        (Some(package), _) => (CheckState::Ok, Some(package)),
        (None, Some(_)) => (CheckState::Missing, Some("0 TL".to_owned())),
        (None, None) => (CheckState::Missing, None),
    }
}

/// Whether `line` tells Jeeta of the calls that come in: it was heard to; else what its
/// connection says of the address its events go to, when the adapter writes it (`events_address`:
/// `taken` when the business gave the PBX's only one to another system).
fn inbound(line: &Capability, heard: bool) -> CheckState {
    let public = &line.connector_public;
    if heard {
        CheckState::Ok
    } else if public["events_address"] == "taken" {
        CheckState::Missing
    } else {
        CheckState::Unknown
    }
}

/// The checks of `line`: its account answers, it has something to call with (when the provider
/// tells its balance), it has a number, and it tells Jeeta of the calls that come in (which stops
/// nobody from calling out).
fn checks(line: &Capability, heard: Option<OffsetDateTime>, now: OffsetDateTime) -> Vec<Check> {
    let public = &line.connector_public;
    let verified = effective_status(line, now) == EffectiveStatus::Verified;
    if line.kind_key == OWN_PHONE || line.kind_key == VOICE_BRIDGE_KIND {
        let state = if verified {
            CheckState::Ok
        } else {
            CheckState::Failing
        };
        return vec![Check::new("account", state, true).fix("open_connection", None)];
    }
    let page = recipe(&line.kind_key);
    let account = if verified && !reconnect_required(line) {
        CheckState::Ok
    } else if public["health"].is_object() {
        CheckState::Failing
    } else {
        CheckState::Missing
    };
    let (money, left) = balance(&public["facts"]);
    let number = line_label(line);
    let mut checks = vec![Check::new("account", account, true).fix("open_connection", None)];
    // A plan paid by the month tells no balance.
    if line.kind_key == NETGSM_PBX {
        checks.push(
            Check::new("balance", money, true)
                .value(left)
                .fix("top_up", page.and_then(|r| r.topup_url)),
        );
    }
    checks.extend([
        Check::new(
            "number",
            if number.is_some() {
                CheckState::Ok
            } else {
                CheckState::Missing
            },
            true,
        )
        .value(number)
        .fix("open_connection", None),
        Check::new("inbound", inbound(line, heard.is_some()), false)
            .fix("inbound_address", page.and_then(|r| r.account_url)),
    ]);
    checks
}

/// A line's number as people write it: a Turkish one `0850 840 73 03`, another as it is.
fn spoken(number: &str) -> String {
    let national = match number.len() {
        12 => number.strip_prefix("90"),
        11 => number.strip_prefix('0'),
        10 => Some(number),
        _ => None,
    };
    let digits = |n: &&str| n.bytes().all(|b| b.is_ascii_digit());
    national.filter(digits).map_or_else(
        || number.to_owned(),
        |n| format!("0{} {} {} {}", &n[..3], &n[3..6], &n[6..8], &n[8..]),
    )
}

/// The rep's lines among `lines` a call can go out through at `now`, the preferred kind first.
pub(super) fn usable(lines: Vec<Capability>, now: OffsetDateTime) -> Vec<Capability> {
    let mut usable: Vec<Capability> = lines
        .into_iter()
        .filter(|c| effective_status(c, now) == EffectiveStatus::Verified)
        .collect();
    usable.sort_by_key(|c| REP_LINES.iter().position(|k| *k == c.kind_key));
    usable
}

/// Whether the caller can make a call and what stands in the way (see [`LineOut`]). Needs
/// `calls.work`.
pub async fn get(deps: &Deps, ctx: &Ctx) -> Result<LineOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    read(r.as_mut(), ctx).await
}

async fn read(r: &mut dyn TenantRepos, ctx: &Ctx) -> Result<LineOut, AppError> {
    let person = matches!(ctx.actor, Actor::Human { .. });
    let mut held: Vec<Capability> = r
        .capabilities()
        .list(CapabilityFilter::default())
        .await?
        .into_iter()
        .filter(|c| c.status != StoredStatus::Retired)
        .filter(|c| REP_LINES.contains(&c.kind_key.as_str()) || c.kind_key == VOICE_BRIDGE_KIND)
        .collect();
    held.sort_by_key(|c| {
        REP_LINES
            .iter()
            .position(|k| *k == c.kind_key)
            .unwrap_or(REP_LINES.len())
    });
    let mut lines = Vec::with_capacity(held.len());
    for c in &held {
        let heard = if provider_for_kind(&c.kind_key).is_some() {
            r.inbound_events().call_pushed_at(c.id).await?
        } else {
            None
        };
        let checks = checks(c, heard, ctx.now);
        lines.push(LineView {
            capability_id: c.id,
            kind: c.kind_key.clone(),
            name: c.name.clone(),
            number: line_label(c),
            ready: ready(&checks),
            checks,
            checked_at: c.connector_public["health"]["at"].as_str().and_then(|at| {
                OffsetDateTime::parse(at, &time::format_description::well_known::Rfc3339).ok()
            }),
        });
    }
    let worker = match queue::worker_key(&ctx.actor) {
        Some((key, _)) => r.calls().worker(&key).await?,
        None => None,
    };
    let me = worker.map_or_else(MyPhone::default, |w| MyPhone {
        tested: w.tested.filter(|t| Some(&t.phone) == w.extension.as_ref()),
        phone: w.extension,
    });
    // What the caller may use: a person any line but the agents' bridge, an agent any but a
    // person's own phone.
    let mine = |l: &&LineView| {
        if person {
            l.kind != VOICE_BRIDGE_KIND
        } else {
            l.kind != OWN_PHONE
        }
    };
    let line = lines
        .iter()
        .filter(mine)
        .find(|l| l.ready)
        .or_else(|| lines.iter().find(mine));
    let mut needs = Vec::new();
    let strategy = r.strategy().current_approved().await?.is_some();
    needs.push(
        Check::new(
            "strategy",
            if strategy {
                CheckState::Ok
            } else {
                CheckState::Missing
            },
            true,
        )
        .fix("open_strategy", None),
    );
    // One's own phone as the line is the phone: there is nothing to ring first.
    if person && let Some(line) = line.filter(|l| l.kind != OWN_PHONE) {
        let rang = me
            .tested
            .as_ref()
            .filter(|t| t.line == line.capability_id)
            .and_then(|t| t.rang);
        let state = match (&me.phone, rang) {
            (None, _) => CheckState::Missing,
            (Some(_), Some(true)) => CheckState::Ok,
            // A phone that did not ring is for the person to look at, not for a gate: their next
            // call says more than their last test.
            (Some(_), Some(false)) => CheckState::Failing,
            (Some(_), None) => CheckState::Unknown,
        };
        needs.push(
            Check::new("phone", state, me.phone.is_none())
                .value(me.phone.clone())
                .fix("test_call", None),
        );
    }
    let setup = r
        .calls()
        .policy()
        .await?
        .desk
        .setup
        .filter(|s| !lines.iter().any(|l| l.kind == s.kind && l.ready));
    Ok(LineOut {
        ready: line.is_some_and(|l| l.ready) && ready(&needs),
        line: line.map(|l| l.capability_id),
        checks: needs,
        lines,
        me,
        setup,
        recipes: RECIPES,
    })
}

/// Takes the workspace on a way to a line, or off it. `own_phone` is a line at once: it is added
/// (or found) and stands. Any other way is remembered with its stage, so that the person comes
/// back to where they left. A kind without a recipe is `VALIDATION`. Writes `calls.line_setup`.
/// Returns [`LineOut`]. Needs `capabilities.manage`.
pub async fn setup(deps: &Deps, ctx: &Ctx, input: SetupInput) -> Result<LineOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    ctx.require(Permission::CapabilitiesManage)?;
    if let Some(kind) = &input.kind
        && recipe(kind).is_none()
    {
        return Err(invalid("kind", "no such way to a phone line"));
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    if input.kind.as_deref() == Some(OWN_PHONE) {
        own_phone(deps, ctx, r.as_mut()).await?;
    }
    let mut policy = r.calls().policy().await?;
    policy.desk.setup = input
        .kind
        .clone()
        .filter(|k| k != OWN_PHONE)
        .map(|kind| LineSetup {
            kind,
            stage: input.stage,
            at: ctx.now,
        });
    r.calls().set_policy(policy, ctx.now).await?;
    ledger(
        r.as_mut(),
        ctx,
        "calls.line_setup",
        ctx.workspace_id,
        json!({ "kind": input.kind, "stage": input.stage }),
    )
    .await?;
    let out = read(r.as_mut(), ctx).await?;
    r.commit().await?;
    Ok(out)
}

/// The workspace's own-phone line, added when it has none.
async fn own_phone(deps: &Deps, ctx: &Ctx, r: &mut dyn TenantRepos) -> Result<(), AppError> {
    let held = r
        .capabilities()
        .list(CapabilityFilter {
            kind: Some(OWN_PHONE),
            ..CapabilityFilter::default()
        })
        .await?
        .into_iter()
        .any(|c| c.status != StoredStatus::Retired);
    if held {
        return Ok(());
    }
    let mut line = Capability::new(
        CapabilityId(deps.ids.uuid()),
        ctx.workspace_id,
        NewCapability {
            kind_key: OWN_PHONE.to_owned(),
            name: "Kendi telefonum".to_owned(),
            // Nothing to ask again: the phone is in the person's hand.
            policy: Policy {
                verify_max_age_days: 0,
                ..Policy::default()
            },
            ..NewCapability::default()
        },
        ctx.now,
    )
    .map_err(|e| AppError::internal(e.to_string()))?;
    line.status = StoredStatus::Verified;
    line.last_verified_at = Some(ctx.now);
    line.evidence = Some(Evidence {
        text: "own phone".to_owned(),
        refs: vec![],
    });
    line.declared_by_connection = ctx.agent_connection_id;
    let in_force = version_in_force(r).await?;
    line.strategy_version_id = in_force.map(|v| v.as_uuid());
    let id = line.id;
    r.capabilities().insert(line, None).await?;
    append(
        r,
        ctx,
        "capability.declare",
        "capability",
        id,
        in_force,
        json!({ "kind_key": OWN_PHONE }),
    )
    .await
}

fn conflict(reason: &str, message: &str) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: message.to_owned(),
        details: json!({ "reason": reason }),
    }
}

/// Rings the caller's own phone through a line and, once picked up, connects it to the line's own
/// number: nobody else is called, no session is made, nothing is recorded. The phone is kept as
/// the caller's. Only a person rings their own phone. Refused with `CONFLICT` and
/// `details.reason`: `no_line`, `own_phone` (nothing to test), `number_missing`, `just_tested`
/// (within [`TEST_GAP_S`]). Writes `calls.line_tested`. Needs `calls.work`; the call is billed by
/// the provider.
pub async fn test(deps: &Deps, ctx: &Ctx, input: TestInput) -> Result<TestOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    if !matches!(ctx.actor, Actor::Human { .. }) {
        return Err(AppError::forbidden("a person rings their own phone"));
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    crate::usecases::spending::refuse_if_stopped(r.as_mut(), "calls").await?;
    let line = line_capability(r.as_mut(), REP_LINES, input.capability_id, ctx.now)
        .await?
        .ok_or_else(|| conflict("no_line", "no phone line is connected"))?;
    if line.kind_key == OWN_PHONE {
        return Err(conflict("own_phone", "one's own phone needs no test"));
    }
    if effective_status(&line, ctx.now) != EffectiveStatus::Verified {
        return Err(conflict("no_line", "the phone line is not verified"));
    }
    let number = line_number(&line)
        .ok_or_else(|| conflict("number_missing", "the line's own number is not set"))?;
    let mut worker = queue::own_worker(r.as_mut(), ctx).await?;
    let phone = input
        .phone
        .map(|p| p.trim().to_owned())
        .or_else(|| worker.extension.clone())
        .filter(|p| extension_is_valid(p))
        .ok_or_else(|| invalid("phone", "a phone number or an extension, digits only"))?;
    if same_number(&phone, &number) {
        return Err(invalid("phone", "that is the line's own number"));
    }
    if worker
        .tested
        .as_ref()
        .is_some_and(|t| t.at + Duration::seconds(TEST_GAP_S) > ctx.now)
    {
        return Err(conflict("just_tested", "a test is still on the line"));
    }
    worker.extension = Some(phone.clone());
    worker.tested = Some(LineTest {
        line: line.id,
        phone: phone.clone(),
        at: ctx.now,
        rang: None,
    });
    r.calls().worker_put(worker, ctx.now).await?;
    let sealed = r
        .capabilities()
        .read_sealed(line.id)
        .await?
        .ok_or_else(|| AppError::conflict("the line has no credentials"))?;
    ledger(
        r.as_mut(),
        ctx,
        "calls.line_tested",
        ctx.workspace_id,
        json!({ "capability_id": line.id }),
    )
    .await?;
    r.commit().await?;

    let provider = provider_for_kind(&line.kind_key)
        .ok_or_else(|| AppError::internal("a phone line without a provider"))?;
    let telephony = deps
        .connectors
        .telephony(provider)
        .ok_or_else(|| AppError::conflict("no telephony adapter is configured"))?;
    let mut public = adapter_public(&line);
    public["recording_allowed"] = json!(false);
    let credential = open_credential(deps, ctx.workspace_id, &sealed)?;
    let answer = telephony
        .click_to_call(&credential, &public, &phone, &number)
        .await;
    drop(credential);

    let (picked_up, failure) = match answer {
        Ok(receipt) => (receipt.call_id.is_some(), None),
        Err(e) => (false, Some(failure_reason(Some(provider), &e))),
    };
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    if failure.is_some() {
        let mut worker = queue::own_worker(r.as_mut(), ctx).await?;
        if let Some(test) = worker.tested.as_mut() {
            test.rang = Some(false);
        }
        r.calls().worker_put(worker, ctx.now).await?;
    }
    let line = read(r.as_mut(), ctx).await?;
    r.commit().await?;
    Ok(TestOut {
        picked_up,
        failure,
        line,
    })
}

/// Keeps what the caller heard of their last test. Without one it is `CONFLICT` `not_tested`.
/// Writes `calls.line_confirmed`. Returns [`LineOut`]. Needs `calls.work`; only a person hears.
pub async fn confirm(deps: &Deps, ctx: &Ctx, input: ConfirmInput) -> Result<LineOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    if !matches!(ctx.actor, Actor::Human { .. }) {
        return Err(AppError::forbidden("a person hears their own phone"));
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut worker = queue::own_worker(r.as_mut(), ctx).await?;
    let test = worker
        .tested
        .as_mut()
        .ok_or_else(|| conflict("not_tested", "no test was made"))?;
    test.rang = Some(input.rang);
    r.calls().worker_put(worker, ctx.now).await?;
    ledger(
        r.as_mut(),
        ctx,
        "calls.line_confirmed",
        ctx.workspace_id,
        json!({ "rang": input.rang }),
    )
    .await?;
    let out = read(r.as_mut(), ctx).await?;
    r.commit().await?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_balance_reads_what_is_left() {
        let of = |v: Value| balance(&json!({ "balance": v }));
        assert_eq!(
            of(json!({"credit":"0,000","packages":[]})),
            (CheckState::Missing, Some("0 TL".into()))
        );
        assert_eq!(
            of(json!({"credit":"1.050,25","packages":[]})),
            (CheckState::Ok, Some("1.050,25 TL".into()))
        );
        assert_eq!(
            of(json!({"credit":"0","packages":[{"name":"HER YÖNE DAKİKA","remaining":"500"}]})),
            (CheckState::Ok, Some("500 HER YÖNE DAKİKA".into()))
        );
        // App seats and messages left do not pay for a call.
        assert_eq!(
            of(json!({"credit":"0,000","packages":[
                {"name":"Netsipp+ Mobil","remaining":"1"},
                {"name":"Netsipp+ Desktop","remaining":"1"},
                {"name":"Adet SMS","remaining":"643"},
                {"name":"Kredi Bakiye","remaining":"0,000"}
            ]})),
            (CheckState::Missing, Some("0 TL".into()))
        );
        assert_eq!(
            balance(&json!({"balance_note":"no_package"})).0,
            CheckState::Missing
        );
        assert_eq!(
            balance(&json!({"balance_note":"permission: x"})).0,
            CheckState::Unknown
        );
    }

    #[test]
    fn numbers_are_compared_and_written_as_people_do() {
        assert!(same_number("08508407303", "908508407303"));
        assert!(!same_number("101", "101"));
        assert_eq!(spoken("8508407303"), "0850 840 73 03");
        assert_eq!(spoken("4440000"), "4440000");
    }
}
