//! A message sent from the workspace's own phone ([`send`]): the bridge between "approved in
//! Jeeta" and a chat app whose platform lets no program start a conversation (WhatsApp without an
//! approved template, Instagram at all). The phone already holds the business's signed-in app;
//! Jeeta opens the chat with the person on it and presses send there, through the same commands an
//! agent queues ([`super::agent::act`]), so every step is on the phone's log and the ledger.
//!
//! Owner, 2026-12-15: "telefonda açıksa burdan basınca telefondan direk göndersin, biz
//! basmayalım, zaten onayı veriyoruz burdan". One message at a time, each one a person's press:
//! there is no queue of sends and no bulk path.
//!
//! The steps ([`plan`]):
//!
//! - **WhatsApp**: the chat is opened with the text already in its field (`wa.me/<number>?text=`)
//!   in WhatsApp Business (`com.whatsapp.w4b`), else in WhatsApp (`com.whatsapp`) when the
//!   business app is not on the phone; then its send button (`<package>:id/send`) is pressed.
//! - **Instagram**: the chat is opened (`ig.me/m/<handle>`) in the Instagram app; its message
//!   field is focused, the text typed (text outside ASCII needs the phone's `text.unicode`,
//!   ADBKeyBoard), and its send button pressed.
//!
//! A step that looks for something on screen is tried again for a while
//! ([`FIND_ATTEMPTS`] times, [`FIND_PAUSE`] apart) while it is not on screen or the screen could
//! not be read (`screen_busy`): the app takes a moment to open the chat. A
//! failure answers which step failed and why, and nothing after it runs; the caller falls back to
//! opening the chat for the person.
//!
//! A number with no WhatsApp account makes WhatsApp show a dialog ("The phone number … isn't on
//! WhatsApp.", Cancel / Invite to WhatsApp) instead of the chat. When the send button is not found,
//! the screen is read once ([`whatsapp_has_no_account`]); on that dialog Jeeta presses Cancel and
//! answers `not_on_whatsapp` at once, instead of looking for a send button that will never come.

use std::time::Duration as StdDuration;

use jt_capability::CapabilityId;
use jt_devices::{CommandStatus, DeviceCommand, DeviceKey, ElementTarget, FailReason};
use jt_tenancy::Permission;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::agent::{self, ActInput, CommandOut, PhoneOut};
use crate::ctx::Ctx;
use crate::error::AppError;
use crate::usecases::Deps;

/// How many times a step that looks for something on screen is tried.
pub const FIND_ATTEMPTS: u32 = 6;
/// The pause between two tries of such a step.
pub const FIND_PAUSE: StdDuration = StdDuration::from_millis(1500);
/// How long one step waits for the phone, in seconds.
const STEP_WAIT_S: u32 = 20;
/// The longest message sent this way, in characters (WhatsApp's text limit).
pub const MAX_TEXT_CHARS: usize = 4096;

/// WhatsApp Business, tried first: a business's number lives there.
pub const WHATSAPP_BUSINESS: &str = "com.whatsapp.w4b";
/// WhatsApp, when the business app is not on the phone.
pub const WHATSAPP: &str = "com.whatsapp";
/// The Instagram app.
pub const INSTAGRAM: &str = "com.instagram.android";

/// The chat app a message goes through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatApp {
    Whatsapp,
    Instagram,
}

/// `devices.chat_send`: whom, through which app, what; and the phone, when the workspace has more
/// than one online.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatSendInput {
    pub app: ChatApp,
    /// A phone number (WhatsApp, any formatting) or an Instagram handle or profile address.
    pub to: String,
    pub text: String,
    #[serde(default)]
    pub phone: Option<CapabilityId>,
}

/// What [`send`] did: the phone, and each command it ran.
#[derive(Clone, Debug, Serialize)]
pub struct ChatSendOut {
    pub phone: CapabilityId,
    pub app: ChatApp,
    pub steps: Vec<StepOut>,
}

/// One step as it ended.
#[derive(Clone, Debug, Serialize)]
pub struct StepOut {
    pub step: &'static str,
    pub command_id: uuid::Uuid,
    pub status: CommandStatus,
    pub attempts: u32,
}

/// One thing the phone does.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// Its name in an answer or a refusal.
    pub name: &'static str,
    /// The commands that may do it, tried in order until one is done (another app's package, a
    /// second label).
    pub commands: Vec<DeviceCommand>,
    /// Whether it looks for something on screen, and so is tried again while it is not there.
    pub finds: bool,
    /// Whether its failure stops the send (a wake-up is best effort).
    pub required: bool,
}

/// The digits of a phone number as WhatsApp's link takes them: a Turkish number written the local
/// way (`0532…`, `532…`) gets its country code, `+` and separators go. `None` when too few
/// digits are left to be a number.
pub fn whatsapp_number(raw: &str) -> Option<String> {
    let mut digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    if let Some(rest) = digits.strip_prefix("00") {
        digits = rest.to_owned();
    }
    if digits.len() == 11 && digits.starts_with('0') {
        digits = format!("90{}", &digits[1..]);
    } else if digits.len() == 10 && digits.starts_with('5') {
        digits = format!("90{digits}");
    }
    (8..=15).contains(&digits.len()).then_some(digits)
}

/// An Instagram handle from a handle (`@name`, `name`) or a profile address. `None` when nothing
/// that can be a handle is left.
pub fn instagram_handle(raw: &str) -> Option<String> {
    let mut s = raw.trim();
    for prefix in ["https://", "http://"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest;
        }
    }
    for prefix in ["www.", "m."] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest;
        }
    }
    if let Some(rest) = s.strip_prefix("instagram.com/") {
        s = rest;
    }
    let s = s.trim_start_matches('@');
    let handle: String = s
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .to_owned();
    let valid = !handle.is_empty()
        && handle.len() <= 30
        && handle
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_');
    valid.then_some(handle)
}

/// Percent-encoding of `text` for a URL's query value.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Opens `url` in app `package` (an Android `VIEW` intent bound to the package, so no chooser
/// asks which app).
fn open_in(package: &str, url: &str) -> DeviceCommand {
    DeviceCommand::Shell {
        argv: [
            "am",
            "start",
            "-W",
            "-a",
            "android.intent.action.VIEW",
            "-d",
            url,
            "-p",
            package,
        ]
        .map(str::to_owned)
        .to_vec(),
    }
}

fn tap_id(id: String) -> DeviceCommand {
    DeviceCommand::TapOn {
        target: ElementTarget::Id(id),
        exact: true,
    }
}

fn tap_desc(desc: &str) -> DeviceCommand {
    DeviceCommand::TapOn {
        target: ElementTarget::Desc(desc.to_owned()),
        exact: true,
    }
}

fn tap_text(text: &str) -> DeviceCommand {
    DeviceCommand::TapOn {
        target: ElementTarget::Text(text.to_owned()),
        exact: true,
    }
}

/// The steps that send `text` to `to` through `app` (see the module docs), or the field that
/// cannot be used.
pub fn plan(app: ChatApp, to: &str, text: &str, wakeup: bool) -> Result<Vec<Step>, AppError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(AppError::validation(
            "nothing to send",
            json!({"field": "text", "reason": "empty"}),
        ));
    }
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(AppError::validation(
            "the message is too long",
            json!({"field": "text", "reason": "too_long"}),
        ));
    }
    let mut steps = Vec::new();
    if wakeup {
        steps.push(Step {
            name: "wake",
            commands: vec![DeviceCommand::Key {
                key: DeviceKey::Wakeup,
            }],
            finds: false,
            required: false,
        });
    }
    match app {
        ChatApp::Whatsapp => {
            let number = whatsapp_number(to).ok_or_else(|| {
                AppError::validation(
                    "not a phone number",
                    json!({"field": "to", "reason": "not_a_number"}),
                )
            })?;
            let url = format!("https://wa.me/{number}?text={}", encode(text));
            steps.push(Step {
                name: "open_chat",
                commands: vec![open_in(WHATSAPP_BUSINESS, &url), open_in(WHATSAPP, &url)],
                finds: false,
                required: true,
            });
            steps.push(Step {
                name: "press_send",
                commands: vec![
                    tap_id(format!("{WHATSAPP_BUSINESS}:id/send")),
                    tap_id(format!("{WHATSAPP}:id/send")),
                    tap_desc("Gönder"),
                    tap_desc("Send"),
                ],
                finds: true,
                required: true,
            });
        }
        ChatApp::Instagram => {
            let handle = instagram_handle(to).ok_or_else(|| {
                AppError::validation(
                    "not an Instagram account",
                    json!({"field": "to", "reason": "not_a_handle"}),
                )
            })?;
            steps.push(Step {
                name: "open_chat",
                commands: vec![open_in(INSTAGRAM, &format!("https://ig.me/m/{handle}"))],
                finds: false,
                required: true,
            });
            steps.push(Step {
                name: "focus_field",
                commands: vec![
                    tap_id(format!("{INSTAGRAM}:id/row_thread_composer_edittext")),
                    tap_text("Mesaj..."),
                    tap_text("Message..."),
                ],
                finds: true,
                required: true,
            });
            steps.push(Step {
                name: "type_text",
                commands: vec![DeviceCommand::Text {
                    value: text.to_owned(),
                }],
                finds: false,
                required: true,
            });
            steps.push(Step {
                name: "press_send",
                commands: vec![
                    tap_id(format!(
                        "{INSTAGRAM}:id/row_thread_composer_send_button_container"
                    )),
                    tap_id(format!("{INSTAGRAM}:id/row_thread_composer_button_send")),
                    tap_text("Gönder"),
                    tap_text("Send"),
                    tap_desc("Gönder"),
                    tap_desc("Send"),
                ],
                finds: true,
                required: true,
            });
        }
    }
    Ok(steps)
}

/// The phone a send goes through: the one named, else the workspace's single online phone.
fn choose(phones: &[PhoneOut], named: Option<CapabilityId>) -> Result<PhoneOut, AppError> {
    let online: Vec<&PhoneOut> = phones.iter().filter(|p| p.online).collect();
    let phone = match named {
        Some(id) => online.into_iter().find(|p| p.capability_id == id),
        None if online.len() > 1 => {
            return Err(AppError::conflict_with(
                "more than one phone is online: name one",
                json!({"field": "phone", "reason": "phone_ambiguous"}),
            ));
        }
        None => online.into_iter().next(),
    };
    phone.cloned().ok_or_else(|| {
        AppError::conflict_with("no phone is online", json!({"reason": "device_offline"}))
    })
}

/// A step's failure as the answer names it.
fn step_failed(step: &'static str, last: Option<&CommandOut>) -> AppError {
    let reason = match last {
        Some(c) if c.status == CommandStatus::Failed => c
            .reason
            .map_or_else(|| "failed".to_owned(), |r| r.key().to_owned()),
        Some(c) => c.status.key().to_owned(),
        None => "not_run".to_owned(),
    };
    AppError::conflict_with(
        "the phone could not send the message",
        json!({"reason": "phone_send_failed", "step": step, "phone_reason": reason}),
    )
}

/// Whether an observation (`devices.observe`'s result) shows WhatsApp's "this number isn't on
/// WhatsApp" dialog: an Android alert whose message and positive button ("Invite to WhatsApp",
/// "WhatsApp'a davet et") both name WhatsApp. The brand name is the same in every language.
pub fn whatsapp_has_no_account(observation: &serde_json::Value) -> bool {
    let Some(elements) = observation.get("elements").and_then(|e| e.as_array()) else {
        return false;
    };
    let names_whatsapp = |id: &str| {
        elements.iter().any(|e| {
            e.get("id").and_then(|v| v.as_str()) == Some(id)
                && e.get("text")
                    .and_then(|v| v.as_str())
                    .is_some_and(|t| t.contains("WhatsApp"))
        })
    };
    names_whatsapp("android:id/message") && names_whatsapp("android:id/button1")
}

/// The dialog's Cancel button.
const DIALOG_CANCEL: &str = "android:id/button2";

/// Reads the phone's screen once; on WhatsApp's no-account dialog presses Cancel and answers
/// `not_on_whatsapp`. Anything else (another screen, an unreadable one) answers `Ok`: the send
/// button is looked for again.
async fn refuse_if_no_account(deps: &Deps, ctx: &Ctx, phone: CapabilityId) -> Result<(), AppError> {
    let seen = agent::act(
        deps,
        ctx,
        phone,
        ActInput {
            command: DeviceCommand::Observe { screenshot: false },
            wait_s: Some(STEP_WAIT_S),
            private: false,
        },
    )
    .await?;
    let no_account = seen.status == CommandStatus::Done
        && seen.result.as_ref().is_some_and(whatsapp_has_no_account);
    if !no_account {
        return Ok(());
    }
    // Best effort: the dialog is closed so the phone is ready for the next send.
    let _ = agent::act(
        deps,
        ctx,
        phone,
        ActInput {
            command: tap_id(DIALOG_CANCEL.to_owned()),
            wait_s: Some(STEP_WAIT_S),
            private: false,
        },
    )
    .await;
    Err(AppError::conflict_with(
        "this number has no WhatsApp account",
        json!({"reason": "not_on_whatsapp", "field": "to", "step": "press_send"}),
    ))
}

/// Whether a shell step's program reported that it could not open the address (no such app).
fn shell_refused(c: &CommandOut) -> bool {
    let Some(result) = &c.result else {
        return false;
    };
    let code = result
        .get("exit_code")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let out = format!(
        "{} {}",
        result.get("stdout").and_then(|v| v.as_str()).unwrap_or(""),
        result.get("stderr").and_then(|v| v.as_str()).unwrap_or("")
    );
    code != 0 || out.contains("Error") || out.contains("unable to resolve")
}

/// `devices.chat_send`: sends `input.text` to `input.to` through `input.app` on the workspace's
/// phone (see the module docs). Needs `devices.work` and `inbox.work`. Refused before anything
/// runs: the text or the address (`VALIDATION`), no phone online or more than one with none named
/// (`CONFLICT`), Instagram text outside ASCII on a phone without `text.unicode` (`VALIDATION`,
/// `unicode_unsupported`). A step that fails is `CONFLICT` with `reason: phone_send_failed`, the
/// `step` and the phone's `phone_reason`; the steps before it ran.
pub async fn send(deps: &Deps, ctx: &Ctx, input: ChatSendInput) -> Result<ChatSendOut, AppError> {
    ctx.require(Permission::DevicesWork)?;
    ctx.require(Permission::InboxWork)?;
    let phones = agent::list(deps, ctx).await?;
    let phone = choose(&phones, input.phone)?;
    let wakeup = phone.features.iter().any(|f| f == jt_devices::KEY_WAKEUP);
    let steps = plan(input.app, &input.to, &input.text, wakeup)?;
    if input.app == ChatApp::Instagram && !input.text.is_ascii() && !phone.unicode {
        return Err(AppError::validation(
            agent::UNICODE_HINT,
            json!({"field": "text", "reason": "unicode_unsupported"}),
        ));
    }
    let mut done = Vec::new();
    for step in steps {
        let mut last: Option<CommandOut> = None;
        let tries = if step.finds { FIND_ATTEMPTS } else { 1 };
        'tries: for attempt in 0..tries {
            if attempt > 0 {
                tokio::time::sleep(FIND_PAUSE).await;
            }
            for command in &step.commands {
                let out = agent::act(
                    deps,
                    ctx,
                    phone.capability_id,
                    ActInput {
                        command: command.clone(),
                        wait_s: Some(STEP_WAIT_S),
                        private: false,
                    },
                )
                .await?;
                let ok = out.status == CommandStatus::Done
                    && !(matches!(command, DeviceCommand::Shell { .. }) && shell_refused(&out));
                // Not on screen yet, or the screen could not be read this time (the phone's
                // `uiautomator` sometimes writes no screen while the app is still drawing): both
                // are tried again.
                let missing = out.status == CommandStatus::Failed
                    && matches!(
                        out.reason,
                        Some(FailReason::ElementNotFound | FailReason::ScreenBusy)
                    );
                last = Some(out);
                if ok {
                    break 'tries;
                }
                // Anything else (or an app that is not there) ends the step's tries.
                if !missing && !matches!(command, DeviceCommand::Shell { .. }) {
                    break 'tries;
                }
            }
            // WhatsApp's send button was not there: a number with no account shows a dialog
            // instead of the chat, and no later try finds the button.
            if input.app == ChatApp::Whatsapp && step.name == "press_send" {
                refuse_if_no_account(deps, ctx, phone.capability_id).await?;
            }
        }
        let ended = last.as_ref().is_some_and(|c| {
            c.status == CommandStatus::Done
                && !(matches!(c.command, DeviceCommand::Shell { .. }) && shell_refused(c))
        });
        if !ended {
            if step.required {
                return Err(step_failed(step.name, last.as_ref()));
            }
            continue;
        }
        let c = last.expect("an ended step ran a command");
        done.push(StepOut {
            step: step.name,
            command_id: c.command_id,
            status: c.status,
            attempts: c.attempts,
        });
    }
    tracing::info!(
        capability_id = %phone.capability_id,
        app = ?input.app,
        steps = done.len(),
        "chat message sent from the phone"
    );
    Ok(ChatSendOut {
        phone: phone.capability_id,
        app: input.app,
        steps: done,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_as_whatsapp_takes_them() {
        assert_eq!(
            whatsapp_number("0532 123 45 67").as_deref(),
            Some("905321234567")
        );
        assert_eq!(
            whatsapp_number("532-123-4567").as_deref(),
            Some("905321234567")
        );
        assert_eq!(
            whatsapp_number("+90 (532) 123 45 67").as_deref(),
            Some("905321234567")
        );
        assert_eq!(
            whatsapp_number("0090 532 123 45 67").as_deref(),
            Some("905321234567")
        );
        assert_eq!(
            whatsapp_number("+44 20 7946 0958").as_deref(),
            Some("442079460958")
        );
        assert_eq!(whatsapp_number("12"), None);
    }

    #[test]
    fn handles_come_from_handles_and_profile_addresses() {
        for raw in [
            "@figurunica",
            "figurunica",
            "https://www.instagram.com/figurunica/",
            "instagram.com/figurunica?igsh=abc",
        ] {
            assert_eq!(
                instagram_handle(raw).as_deref(),
                Some("figurunica"),
                "{raw}"
            );
        }
        assert_eq!(instagram_handle("https://instagram.com/"), None);
        assert_eq!(instagram_handle("bad handle!"), None);
    }

    #[test]
    fn whatsapp_opens_the_chat_with_the_text_and_presses_send() {
        let steps = plan(
            ChatApp::Whatsapp,
            "0532 123 45 67",
            " Merhaba, nasılsınız? ",
            true,
        )
        .unwrap();
        let names: Vec<_> = steps.iter().map(|s| s.name).collect();
        assert_eq!(names, ["wake", "open_chat", "press_send"]);
        let DeviceCommand::Shell { argv } = &steps[1].commands[0] else {
            panic!("the chat opens through an intent");
        };
        assert!(argv.contains(&WHATSAPP_BUSINESS.to_owned()));
        let url = argv
            .iter()
            .find(|a| a.starts_with("https://wa.me/"))
            .unwrap();
        assert_eq!(
            url,
            "https://wa.me/905321234567?text=Merhaba%2C%20nas%C4%B1ls%C4%B1n%C4%B1z%3F"
        );
        assert!(steps[2].finds && steps[2].required);
        assert!(!steps[0].required, "waking the screen is best effort");
        for step in &steps {
            for command in &step.commands {
                command.validate().unwrap();
            }
        }
    }

    #[test]
    fn instagram_opens_the_chat_types_and_presses_send() {
        let steps = plan(ChatApp::Instagram, "@figurunica", "Merhaba", false).unwrap();
        let names: Vec<_> = steps.iter().map(|s| s.name).collect();
        assert_eq!(
            names,
            ["open_chat", "focus_field", "type_text", "press_send"]
        );
        for step in &steps {
            for command in &step.commands {
                command.validate().unwrap();
            }
        }
    }

    #[test]
    fn whatsapps_no_account_dialog_is_recognised() {
        // As the Galaxy S7's WhatsApp Business showed it on 2026-12-16.
        let dialog = json!({"kind": "observation", "elements": [
            {"id": "android:id/message", "text": "The phone number +90 332 502 10 22 isn't on WhatsApp."},
            {"id": "android:id/button2", "text": "Cancel"},
            {"id": "android:id/button1", "text": "Invite to WhatsApp"},
        ]});
        assert!(whatsapp_has_no_account(&dialog));
        let turkish = json!({"elements": [
            {"id": "android:id/message", "text": "+90 332 502 10 22 telefon numarası WhatsApp'ta değil."},
            {"id": "android:id/button1", "text": "WhatsApp'a davet et"},
        ]});
        assert!(whatsapp_has_no_account(&turkish));
        let chat = json!({"elements": [
            {"id": "com.whatsapp.w4b:id/entry", "text": "Merhaba"},
            {"id": "android:id/message", "text": "Messages are end-to-end encrypted"},
        ]});
        assert!(!whatsapp_has_no_account(&chat));
        assert!(!whatsapp_has_no_account(&json!({"kind": "done"})));
    }

    #[test]
    fn an_empty_or_unaddressed_message_is_refused_before_anything_runs() {
        assert!(plan(ChatApp::Whatsapp, "0532 123 45 67", "  ", false).is_err());
        assert!(plan(ChatApp::Whatsapp, "abc", "Merhaba", false).is_err());
        assert!(plan(ChatApp::Instagram, "", "Merhaba", false).is_err());
    }
}
