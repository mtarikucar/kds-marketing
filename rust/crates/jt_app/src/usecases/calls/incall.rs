//! What is done on a call while it runs and right after it: `calls.hold` puts the caller on hold
//! and takes them off it, `calls.record` pauses and resumes the recording, `calls.csat` asks for
//! or records the caller's rating, and `calls.transcript_set` writes the transcript of a rep's
//! call; `calls.consult` brings a rep onto the call while the caller waits and `calls.join` makes
//! it a three-way call. The line says what it can do: a voice bridge that did not register a
//! feature (`hold`, `record`, `consult`, `monitor`, `keys`) is not asked for it, and the tool is refused
//! (`line_cannot`). A supervisor works on a live call here too: `calls.monitor` lets them listen
//! in on their own phone and `calls.whisper` hands the agent a note the caller never hears;
//! taking the call over is `calls.transfer` to their extension.

use jt_calls::{CallError, CallId, CallSession, CsatBy, SpokenLine, Step};
use jt_tenancy::Permission;
use serde::Deserialize;
use serde_json::json;

use super::session::Pending;
use super::{CallOut, ledger, policy_of, reveals, signal_key, view};
use crate::ctx::Ctx;
use crate::error::{AppError, ErrorCode};
use crate::ports::TenantRepos;
use crate::ports::calls::MAX_CALL_PAGE;
use crate::usecases::{Deps, invalid};

/// `calls.hold` and `calls.record`: the state asked for.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SwitchInput {
    pub on: bool,
}

/// `calls.csat`: `ask` plays the policy's question on a live call (the next key from 1 to 5 is
/// the score), or `score` records a rating given another way (`by`: `said` on the call, `form`
/// for a message or a form after it), with a remark.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CsatInput {
    #[serde(default)]
    pub ask: bool,
    #[serde(default)]
    pub score: Option<u8>,
    #[serde(default)]
    pub by: Option<CsatBy>,
    #[serde(default)]
    pub comment: Option<String>,
}

/// `calls.transcript_set`: the lines, in the order they were said.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TranscriptInput {
    pub lines: Vec<SpokenLine>,
}

fn conflict(reason: &str, message: String) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message,
        details: json!({ "reason": reason }),
    }
}

/// The error of a refused action: `CONFLICT` with a stable `details.reason`; a value out of
/// bounds is `VALIDATION` naming its field.
fn refused(e: CallError) -> AppError {
    let reason = match e {
        CallError::NotLive => "not_live",
        CallError::NotAgentCall => "not_agent_call",
        CallError::OnHold => "on_hold",
        CallError::NotRecorded => "not_recorded",
        CallError::NoQuestion => "no_csat_question",
        CallError::AgentCall => "agent_call",
        CallError::NotEnded => "not_ended",
        CallError::BadScore => return invalid("score", &e.to_string()),
        CallError::CommentTooLong => return invalid("comment", &e.to_string()),
        CallError::BadTranscript => return invalid("lines", &e.to_string()),
        CallError::Consulting => "consulting",
        CallError::NoConsult => "no_consult",
        CallError::RepNotAnswered => "rep_not_answered",
        CallError::Monitored => "already_monitored",
        CallError::BadKeys => return invalid("keys", &e.to_string()),
        CallError::EmptyText | CallError::TextTooLong => return invalid("text", &e.to_string()),
    };
    conflict(reason, e.to_string())
}

/// Refuses unless the call's line registered `feature` (`CONFLICT`, `details.reason =
/// "line_cannot"`, `details.feature`).
async fn line_can(
    r: &mut dyn TenantRepos,
    session: &CallSession,
    feature: &str,
) -> Result<(), AppError> {
    let can = r
        .capabilities()
        .find(session.capability_id)
        .await?
        .is_some_and(|c| {
            c.connector_public["bridge"]["features"]
                .as_array()
                .is_some_and(|list| list.iter().any(|f| f.as_str() == Some(feature)))
        });
    if can {
        return Ok(());
    }
    Err(AppError {
        code: ErrorCode::Conflict,
        message: format!("the call's line cannot {feature}"),
        details: json!({ "reason": "line_cannot", "feature": feature }),
    })
}

async fn locked(r: &mut dyn TenantRepos, id: CallId) -> Result<CallSession, AppError> {
    r.calls()
        .lock(id)
        .await?
        .ok_or_else(|| AppError::not_found("no such call"))
}

/// Stores what `step` yielded and the session, commits, wakes the bridge, and shows the call.
async fn stored(
    deps: &Deps,
    ctx: &Ctx,
    mut r: Box<dyn TenantRepos>,
    session: CallSession,
    step: Step,
) -> Result<CallOut, AppError> {
    let id = session.id;
    let mut pending = Pending::default();
    pending.add(step);
    pending.store(deps, r.as_mut(), id, ctx.now).await?;
    r.calls().update(session.clone(), ctx.now).await?;
    let turns = r.calls().turns(id, None, MAX_CALL_PAGE).await?;
    r.commit().await?;
    deps.bridge_signals.notify(signal_key(ctx.workspace_id));
    Ok(CallOut {
        call: view(&session, reveals(ctx)),
        turns,
        dial: None,
    })
}

/// Puts the caller of live agent call `id` on hold, or takes them off it (`jt_calls::hold`): on
/// hold the caller hears the line's music, nothing they say is heard, and `calls.say` is refused
/// (`on_hold`). Refused while the call is not live (`not_live`), on a rep's call
/// (`not_agent_call`) and on a line that cannot hold (`line_cannot`). Writes `calls.hold`.
/// Needs `calls.work`.
pub async fn hold(
    deps: &Deps,
    ctx: &Ctx,
    id: CallId,
    input: SwitchInput,
) -> Result<CallOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut session = locked(r.as_mut(), id).await?;
    line_can(r.as_mut(), &session, "hold").await?;
    let step = jt_calls::hold(&mut session, input.on, ctx.now).map_err(refused)?;
    if !step.turns.is_empty() {
        let payload = json!({ "call_id": id, "on": input.on });
        ledger(r.as_mut(), ctx, "calls.hold", id, payload).await?;
    }
    stored(deps, ctx, r, session, step).await
}

/// `calls.consult`: the rep's PBX extension (the policy's `handoff_extension` when left out), or
/// `end` to send the rep away.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConsultInput {
    #[serde(default)]
    pub to_extension: Option<String>,
    #[serde(default)]
    pub end: bool,
}

/// Brings a rep onto live agent call `id` (`jt_calls::consult`): the caller waits with music while
/// the rep's extension rings, and once the rep answers (the log's `consult_answered`) the agent
/// talks with them alone. From there `calls.join` brings the caller back (the three talk),
/// `calls.transfer` leaves the caller with the rep, and `end` here sends the rep away; a rep who
/// does not answer or hangs up ends it too (`consult_ended`), and the caller is back with the
/// agent. Refused while a rep is already on the call (`consulting`), the caller is on hold
/// (`on_hold`), on a line that cannot (`line_cannot`). Writes `calls.consult`. Needs `calls.work`.
pub async fn consult(
    deps: &Deps,
    ctx: &Ctx,
    id: CallId,
    input: ConsultInput,
) -> Result<CallOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    if let Some(ext) = &input.to_extension
        && !super::extension_is_valid(ext)
    {
        return Err(invalid("to_extension", "an extension is 1 to 16 digits"));
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut session = locked(r.as_mut(), id).await?;
    line_can(r.as_mut(), &session, "consult").await?;
    let step = if input.end {
        jt_calls::consult_end(&mut session, ctx.now).map_err(refused)?
    } else {
        let to = match input.to_extension {
            Some(ext) => ext,
            None => r.calls().policy().await?.handoff_extension.ok_or_else(|| {
                invalid(
                    "to_extension",
                    "name to_extension: the call policy has no handoff_extension",
                )
            })?,
        };
        let step = jt_calls::consult(&mut session, &to, ctx.now).map_err(refused)?;
        let payload = json!({ "call_id": id, "to_extension": to });
        ledger(r.as_mut(), ctx, "calls.consult", id, payload).await?;
        step
    };
    stored(deps, ctx, r, session, step).await
}

/// Brings the caller of live agent call `id` back while the rep stays (`jt_calls::join`): the
/// three of them talk. Refused without a rep on the call (`no_consult`) and before the rep
/// answered (`rep_not_answered`). Needs `calls.work`.
pub async fn join(deps: &Deps, ctx: &Ctx, id: CallId) -> Result<CallOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut session = locked(r.as_mut(), id).await?;
    let step = jt_calls::join(&mut session, ctx.now).map_err(refused)?;
    stored(deps, ctx, r, session, step).await
}

/// `calls.monitor`: the supervisor's PBX extension (their own worker record's when left out), or
/// `end` to stop listening.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MonitorInput {
    #[serde(default)]
    pub to_extension: Option<String>,
    #[serde(default)]
    pub end: bool,
}

/// `calls.whisper`: the note, 1 to 600 characters.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WhisperInput {
    pub text: String,
}

/// `calls.keys`: what to press.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeysInput {
    pub keys: String,
}

/// Presses `input.keys` on live agent call `id` (`jt_calls::keys`), as on a phone's keypad: for a
/// menu that answered the call. Refused while the call is not live (`not_live`), on a rep's call
/// (`not_agent_call`) and on a line that cannot (`line_cannot`); keys that are none are
/// `VALIDATION` naming `keys`. The log says keys were pressed, never which. Needs `calls.work`.
pub async fn keys(
    deps: &Deps,
    ctx: &Ctx,
    id: CallId,
    input: KeysInput,
) -> Result<CallOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut session = locked(r.as_mut(), id).await?;
    line_can(r.as_mut(), &session, "keys").await?;
    let step = jt_calls::keys(&mut session, &input.keys, ctx.now).map_err(refused)?;
    stored(deps, ctx, r, session, step).await
}

/// Lets a supervisor hear live agent call `id` on their own phone (`jt_calls::monitor`): the
/// extension rings, and from the answer on they hear both sides, and nobody hears them
/// (`incall.monitor`, `listening` once they answered). `end` hangs their phone up; so does the
/// call's end. One listens at a time (`already_monitored`); a line that cannot is `line_cannot`,
/// a rep's call `not_agent_call`. Writes `calls.monitored` (the extension). Needs `calls.manage`.
pub async fn monitor(
    deps: &Deps,
    ctx: &Ctx,
    id: CallId,
    input: MonitorInput,
) -> Result<CallOut, AppError> {
    ctx.require(Permission::CallsManage)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut session = locked(r.as_mut(), id).await?;
    line_can(r.as_mut(), &session, "monitor").await?;
    let step = if input.end {
        jt_calls::monitor(&mut session, None).map_err(refused)?
    } else {
        let to = super::queue::extension_or_own(r.as_mut(), ctx, input.to_extension).await?;
        let step = jt_calls::monitor(&mut session, Some(&to)).map_err(refused)?;
        let payload = json!({ "call_id": id, "to_extension": to });
        ledger(r.as_mut(), ctx, "calls.monitored", id, payload).await?;
        step
    };
    stored(deps, ctx, r, session, step).await
}

/// Hands the agent on live call `id` a note (`jt_calls::whisper`): it is in the call's log as
/// `whisper` and wakes the agent's `calls.listen`; the caller never hears it. Refused while the
/// call is not live (`not_live`) and on a rep's call (`not_agent_call`). Writes `calls.whispered`
/// (never the note). Needs `calls.manage`.
pub async fn whisper(
    deps: &Deps,
    ctx: &Ctx,
    id: CallId,
    input: WhisperInput,
) -> Result<CallOut, AppError> {
    ctx.require(Permission::CallsManage)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut session = locked(r.as_mut(), id).await?;
    let step = jt_calls::whisper(&mut session, &input.text, ctx.now).map_err(refused)?;
    ledger(
        r.as_mut(),
        ctx,
        "calls.whispered",
        id,
        json!({ "call_id": id }),
    )
    .await?;
    stored(deps, ctx, r, session, step).await
}

/// Pauses (`on = false`) or resumes the recording of live agent call `id` (`jt_calls::record`):
/// what is said while it is paused is not kept. Refused on a call that is not recorded
/// (`not_recorded`), not live, a rep's, or on a line that cannot (`line_cannot`). Writes
/// `calls.recording` (`on`). Needs `calls.work`.
pub async fn record(
    deps: &Deps,
    ctx: &Ctx,
    id: CallId,
    input: SwitchInput,
) -> Result<CallOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut session = locked(r.as_mut(), id).await?;
    line_can(r.as_mut(), &session, "record").await?;
    let step = jt_calls::record(&mut session, input.on, ctx.now).map_err(refused)?;
    if !step.turns.is_empty() {
        let payload = json!({ "call_id": id, "on": input.on });
        ledger(r.as_mut(), ctx, "calls.recording", id, payload).await?;
    }
    stored(deps, ctx, r, session, step).await
}

/// The caller's rating of call `id`. With `ask`, the policy's `csat_question` is played on the
/// live agent call and the next key from 1 to 5 the caller presses is its score (refused without
/// a question: `no_csat_question`). With `score` (1 to 5), a rating given another way is recorded
/// on any call, a rep's and an ended one included; a later one replaces it. Exactly one of the two
/// (`VALIDATION` naming `score`). Writes `calls.csat` (the score and how it was given, never the
/// remark). Needs `calls.work`.
pub async fn csat(
    deps: &Deps,
    ctx: &Ctx,
    id: CallId,
    input: CsatInput,
) -> Result<CallOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    if input.ask == input.score.is_some() {
        return Err(invalid("score", "give ask or a score, one of the two"));
    }
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut session = locked(r.as_mut(), id).await?;
    let step = match input.score {
        None => {
            let question = policy_of(r.as_mut()).await?.csat_question;
            jt_calls::ask_csat(&mut session, &question, ctx.now).map_err(refused)?
        }
        Some(score) => {
            let by = input.by.unwrap_or(CsatBy::Said);
            jt_calls::rate(&mut session, score, by, input.comment, ctx.now).map_err(refused)?;
            let payload = json!({ "call_id": id, "score": score, "by": by });
            ledger(r.as_mut(), ctx, "calls.csat", id, payload).await?;
            Step::default()
        }
    };
    stored(deps, ctx, r, session, step).await
}

/// Writes the transcript of rep call `id`, by whoever transcribed its recording: each line a turn
/// of the call's log (`jt_calls::transcribe`). Refused for an agent's call (`agent_call`: its log
/// is written as it is spoken), before the call ended (`not_ended`), and when the call already
/// has a transcript (`already_transcribed`). Writes `calls.transcribed` (the number of lines).
/// Needs `calls.work`.
pub async fn transcript_set(
    deps: &Deps,
    ctx: &Ctx,
    id: CallId,
    input: TranscriptInput,
) -> Result<CallOut, AppError> {
    ctx.require(Permission::CallsWork)?;
    let mut r = deps.uow.tenant(ctx.workspace_id).await?;
    let mut session = locked(r.as_mut(), id).await?;
    let turns = jt_calls::transcribe(&mut session, &input.lines).map_err(refused)?;
    let before = r.calls().turns(id, None, MAX_CALL_PAGE).await?;
    if before.iter().any(|t| {
        matches!(
            t.kind,
            jt_calls::TurnKind::Utterance | jt_calls::TurnKind::Say { .. }
        )
    }) {
        return Err(conflict(
            "already_transcribed",
            "the call already has a transcript".into(),
        ));
    }
    let payload = json!({ "call_id": id, "lines": turns.len() });
    ledger(r.as_mut(), ctx, "calls.transcribed", id, payload).await?;
    let step = Step {
        turns,
        ..Step::default()
    };
    stored(deps, ctx, r, session, step).await
}
