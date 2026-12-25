//! What a Verimor PBX tells of its calls, as the inbox's call events: the form it posts when a
//! phone rings, is answered and hangs up ([`parse`]), and its call records ([`record`]).
//!
//! | Told | Scenario | When |
//! |---|---|---|
//! | `ringing`, `inbound` | `inbound_call` | `start_stamp` |
//! | `ringing`, `outbound` | `outbound_call` | `start_stamp` |
//! | `answer`, `inbound` | `answer` | `answer_stamp` |
//! | `hangup` | `hangup` | `end_stamp` |
//! | a finished call record | `cdr` | when it was answered, else when it began |
//!
//! Every event's `external_id` is `verimor-call:<call uuid>:<scenario>`, so a redelivery and a
//! record read twice are stored once. The payload is the one every PBX's events have:
//! `{scenario, unique_id, customer_num, internal_num, direction, status, duration_sec, answered,
//! source, destination, raw}`; `raw` keeps what was told without a phone number or a name.
//!
//! Dropped: calls between two extensions, `user_hangup` (one extension stopped ringing), and the
//! `answer` of a call going out, which may only mean that the rep picked up: whether the customer
//! did is said by the hangup and the record.

use jt_app::ports::connectors::InboundEventDraft;
use jt_connector::EventKind;
use serde_json::{Map, Value, json};
use time::macros::offset;
use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

/// Turkish local time, in which Verimor writes a time without its offset (UTC+3 all year).
const TR_OFFSET: UtcOffset = offset!(+3);

/// The fewest digits of a number of the telephone network; fewer is an extension.
const MIN_NUMBER_DIGITS: usize = 7;

/// The longest call id taken, in characters.
const MAX_CALL_ID_CHARS: usize = 64;

/// The fields of what was told that are kept in `raw`: none names a person or a number.
const KEPT: &[&str] = &[
    "event_type",
    "domain_id",
    "direction",
    "call_uuid",
    "start_stamp",
    "answer_stamp",
    "end_stamp",
    "duration",
    "talk_duration",
    "recording_present",
    "answered",
    "missed",
    "result",
    "queue",
    "queue_wait_duration",
    "queue_wait_seconds",
    "sip_hangup_disposition",
    "hangup_cause",
    "failure_status",
    "failure_phrase",
];

/// An event as read, with the PBX's own number the call went through when the event names it: the
/// workspace may hold several lines on one PBX.
#[derive(Clone, Debug, PartialEq)]
pub struct CallEvent {
    pub line: Option<String>,
    pub draft: InboundEventDraft,
}

/// Whether `raw` is the empty delivery Verimor tries an address with before it takes it: no body,
/// or an empty object.
pub fn is_test(raw: &[u8]) -> bool {
    let text = raw.trim_ascii();
    text.is_empty() || text == b"{}" || text == b"%7B%7D" || text == b"%7B%7D="
}

/// The call event a delivery's form `raw` tells; `None` for one the inbox does not take (see the
/// module docs) or that cannot be read.
pub fn parse(raw: &[u8]) -> Option<CallEvent> {
    let form: Map<String, Value> = url::form_urlencoded::parse(raw)
        .map(|(k, v)| (k.into_owned(), Value::String(v.into_owned())))
        .collect();
    let inbound = match text(&form, "direction")? {
        "inbound" => true,
        "outbound" => false,
        _ => return None,
    };
    let (scenario, stamp) = match (text(&form, "event_type")?, inbound) {
        ("ringing", true) => ("inbound_call", "start_stamp"),
        ("ringing", false) => ("outbound_call", "start_stamp"),
        ("answer", true) => ("answer", "answer_stamp"),
        ("hangup", _) => ("hangup", "end_stamp"),
        _ => return None,
    };
    let id = call_id(&form)?;
    let caller = text(&form, "caller_id_number");
    let called = text(&form, "destination_number");
    let outside = text(&form, "outbound_caller_id_number");
    let extension = ["connected_user", "dialed_user"]
        .iter()
        .find_map(|key| text(&form, key));
    let (customer, internal) = if inbound {
        (caller, extension.or(called))
    } else {
        (
            called,
            caller.filter(|c| digits(c).len() < MIN_NUMBER_DIGITS),
        )
    };
    let ended = scenario == "hangup";
    let line = if inbound { called } else { outside.or(caller) };
    Some(CallEvent {
        line: line.map(digits).filter(|n| n.len() >= MIN_NUMBER_DIGITS),
        draft: InboundEventDraft {
            external_id: format!("verimor-call:{id}:{scenario}"),
            kind: EventKind::CallEvent,
            occurred_at: text(&form, stamp).and_then(stamp_at),
            payload: json!({
                "scenario": scenario,
                "unique_id": id,
                "customer_num": customer,
                "internal_num": internal,
                "direction": if inbound { "inbound" } else { "outbound" },
                "status": ended.then(|| cause(text(&form, "hangup_cause").unwrap_or_default())),
                "duration_sec": text(&form, "duration").filter(|_| ended).and_then(seconds),
                "answered": ended.then(|| text(&form, "answered") == Some("true")),
                "source": null,
                "destination": null,
                "raw": kept(&form),
            }),
        },
    })
}

/// The call event of the finished call record `record`; `None` for a call still on, one between
/// two extensions, and one that came in to another of the PBX's numbers than `number`.
pub fn record(record: &Value, number: &str) -> Option<InboundEventDraft> {
    let fields = record.as_object()?;
    let told = text(fields, "direction")?;
    let inbound = match told {
        "Gelen" => true,
        d if d.starts_with("Giden") => false,
        _ => return None,
    };
    text(fields, "end_stamp")?;
    let id = call_id(fields)?;
    let caller = text(fields, "caller_id_number");
    let called = text(fields, "destination_number");
    if inbound
        && called.is_some_and(|c| {
            digits(c).len() >= 10 && turkish(&digits(c)) != turkish(&digits(number))
        })
    {
        return None;
    }
    let talked = text(fields, "talk_duration").and_then(seconds);
    let began = ["answer_stamp", "start_stamp"]
        .iter()
        .find_map(|key| text(fields, key).and_then(stamp_at));
    Some(InboundEventDraft {
        external_id: format!("verimor-call:{id}:cdr"),
        kind: EventKind::CallEvent,
        occurred_at: began,
        payload: json!({
            "scenario": "cdr",
            "unique_id": id,
            "source": caller,
            "destination": called,
            "direction": if inbound { "inbound" } else { "outbound" },
            "status": cause(text(fields, "result").unwrap_or_default()),
            "duration_sec": talked,
            "raw": kept(fields),
        }),
    })
}

/// A field that says something.
fn text<'a>(fields: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    fields
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

/// The call's id, when it reads as one.
fn call_id(fields: &Map<String, Value>) -> Option<&str> {
    text(fields, "call_uuid").filter(|id| call_id_ok(id))
}

/// Whether `id` reads as a Verimor call id: letters, digits and `-`.
pub(crate) fn call_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_CALL_ID_CHARS
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn kept(fields: &Map<String, Value>) -> Value {
    Value::Object(
        fields
            .iter()
            .filter(|(key, _)| KEPT.contains(&key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    )
}

pub(crate) fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

/// The ten national digits of a Turkish number, written with or without `90` or `0`.
pub(crate) fn turkish(digits: &str) -> Option<&str> {
    let national = match digits.len() {
        14 => digits.strip_prefix("0090")?,
        12 => digits.strip_prefix("90")?,
        11 => digits.strip_prefix('0')?,
        10 => digits,
        _ => return None,
    };
    (!national.starts_with('0')).then_some(national)
}

/// Verimor's word for how a call ended (a code in an event, Turkish text in a record) as the
/// call's session reads it: a wrong number, a refused or a broken connection is `failed`, and
/// `raw` keeps the word.
fn cause(word: &str) -> String {
    match word {
        "" | "NORMAL_CLEARING" | "NORMAL_UNSPECIFIED" | "ATTENDED_TRANSFER" | "Cevaplandı" => {
            "normal".to_owned()
        }
        "USER_BUSY" | "CALL_REJECTED" | "Meşgul" | "Meşgule atıldı" | "Reddedildi" => {
            "busy".to_owned()
        }
        "NO_ANSWER" | "ORIGINATOR_CANCEL" | "NO_USER_RESPONSE" | "ALLOTTED_TIMEOUT"
        | "Cevapsız" | "Vazgeçildi" | "Ulaşılamıyor" => "no_answer".to_owned(),
        _ => "failed".to_owned(),
    }
}

/// A length of time as Verimor writes it: seconds, or `hh:mm:ss`.
fn seconds(text: &str) -> Option<u64> {
    let mut total: u64 = 0;
    let parts: Vec<&str> = text.split(':').collect();
    if parts.len() > 3 {
        return None;
    }
    for part in parts {
        total = total.checked_mul(60)?.checked_add(part.parse().ok()?)?;
    }
    Some(total)
}

/// A time as Verimor writes it: `yyyy-MM-dd HH:mm:ss`, then its offset (`+0300`) or nothing, which
/// is Turkish local time.
fn stamp_at(text: &str) -> Option<OffsetDateTime> {
    let mut parts = text.split_whitespace();
    let (date, time, zone) = (parts.next()?, parts.next()?, parts.next());
    let numbers = |text: &str, by: char| -> Option<Vec<u16>> {
        text.split(by).map(|p| p.parse().ok()).collect()
    };
    let (date, time) = (numbers(date, '-')?, numbers(time, ':')?);
    let ([year, month, day], [hour, minute, second]) = (date.as_slice(), time.as_slice()) else {
        return None;
    };
    let offset = match zone {
        None => TR_OFFSET,
        Some("UTC" | "Z") => UtcOffset::UTC,
        Some(zone) => {
            let (sign, hhmm) = zone.split_at_checked(1)?;
            let hhmm: i32 = hhmm.replace(':', "").parse().ok()?;
            let seconds = (hhmm / 100) * 3600 + (hhmm % 100) * 60;
            UtcOffset::from_whole_seconds(match sign {
                "+" => seconds,
                "-" => -seconds,
                _ => return None,
            })
            .ok()?
        }
    };
    // Its own documentation shows a year cut short: a year is four digits or the time is not told.
    if *year < 2000 {
        return None;
    }
    let small = |n: u16| u8::try_from(n).ok();
    let date = Date::from_calendar_date(
        i32::from(*year),
        Month::try_from(small(*month)?).ok()?,
        small(*day)?,
    )
    .ok()?;
    let time = Time::from_hms(small(*hour)?, small(*minute)?, small(*second)?).ok()?;
    Some(
        PrimitiveDateTime::new(date, time)
            .assume_offset(offset)
            .to_offset(UtcOffset::UTC),
    )
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    #[test]
    fn a_call_coming_in_is_told_as_it_rings() {
        let e = parse(
            b"event_type=ringing&domain_id=101&direction=inbound&caller_id_number=05320000001\
              &outbound_caller_id_number=&destination_number=1001&dialed_user=1001\
              &call_uuid=1234&start_stamp=2026-01-01 00:00:00",
        )
        .unwrap();
        assert_eq!(e.line, None, "it names an extension, not the number called");
        assert_eq!(e.draft.external_id, "verimor-call:1234:inbound_call");
        assert_eq!(e.draft.occurred_at, Some(datetime!(2025-12-31 21:00 UTC)));
        let p = &e.draft.payload;
        assert_eq!(p["customer_num"], "05320000001");
        assert_eq!(p["internal_num"], "1001");
        assert_eq!(p["direction"], "inbound");
        assert!(!p["raw"].to_string().contains("0532"), "{}", p["raw"]);
    }

    #[test]
    fn a_hangup_says_whether_the_call_was_answered_and_how_it_ended() {
        let e = parse(
            b"event_type=hangup&direction=outbound&caller_id_number=1001\
              &outbound_caller_id_number=908500000001&destination_number=905320000001\
              &call_uuid=ab-1&end_stamp=2026-01-01 10:00:35&duration=35&answered=true\
              &hangup_cause=NORMAL_CLEARING",
        )
        .unwrap();
        assert_eq!(e.line.as_deref(), Some("908500000001"));
        let p = &e.draft.payload;
        assert_eq!(p["scenario"], "hangup");
        assert_eq!(p["customer_num"], "905320000001");
        assert_eq!(p["internal_num"], "1001");
        assert_eq!(
            (&p["answered"], &p["duration_sec"]),
            (&json!(true), &json!(35))
        );
        assert_eq!(p["status"], "normal");
        let missed = parse(
            b"event_type=hangup&direction=inbound&caller_id_number=05320000001&call_uuid=ab-2\
              &answered=false&hangup_cause=ORIGINATOR_CANCEL&duration=00:00:00",
        )
        .unwrap();
        assert_eq!(missed.draft.payload["answered"], false);
        assert_eq!(missed.draft.payload["status"], "no_answer");
        assert_eq!(missed.draft.payload["duration_sec"], 0);
    }

    #[test]
    fn what_says_nothing_of_a_customers_call_is_dropped() {
        for body in [
            &b""[..],
            b"{}",
            b"event_type=ringing&direction=internal&call_uuid=1",
            b"event_type=user_hangup&direction=inbound&call_uuid=1",
            // It may be the rep who picked up.
            b"event_type=answer&direction=outbound&call_uuid=1",
            b"event_type=ringing&direction=inbound",
            b"event_type=ringing&direction=inbound&call_uuid=a%20b",
        ] {
            assert_eq!(parse(body), None, "{}", String::from_utf8_lossy(body));
        }
        assert!(is_test(b"") && is_test(b" {}\n"));
        assert!(!is_test(b"event_type=ringing"));
    }

    #[test]
    fn a_record_is_read_when_the_call_is_over() {
        let row = json!({
            "start_stamp": "2026-08-03 12:30:32 +0300", "direction": "Giden (API)",
            "caller_id_number": "908500000001", "destination_number": "905320000001",
            "destination_name": "Ada Lovelace", "talk_duration": "00:01:05",
            "result": "Cevaplandı", "call_uuid": "ab-3",
            "answer_stamp": "2026-08-03 12:30:40 +0300", "end_stamp": "2026-08-03 12:31:45 +0300",
        });
        let e = record(&row, "908500000001").unwrap();
        assert_eq!(e.external_id, "verimor-call:ab-3:cdr");
        assert_eq!(e.occurred_at, Some(datetime!(2026-08-03 09:30:40 UTC)));
        assert_eq!(e.payload["duration_sec"], 65);
        assert_eq!(e.payload["direction"], "outbound");
        assert!(!e.payload["raw"].to_string().contains("Ada"));
        let with = |key: &str, value: Value| {
            let mut row = row.clone();
            row[key] = value;
            record(&row, "908500000001")
        };
        assert_eq!(with("end_stamp", Value::Null), None, "still on");
        assert_eq!(with("direction", json!("Santral içi")), None);
        let busy = with("result", json!("Meşgul")).unwrap();
        assert_eq!(busy.payload["status"], "busy");
    }

    #[test]
    fn a_call_to_another_of_the_pbxs_numbers_is_not_this_lines() {
        let row = |to: &str| {
            json!({
                "direction": "Gelen", "caller_id_number": "05320000001", "destination_number": to,
                "call_uuid": "ab-4", "end_stamp": "2026-08-03 12:31:45 +0300",
            })
        };
        assert!(record(&row("08500000001"), "908500000001").is_some());
        assert!(record(&row("1001"), "908500000001").is_some());
        assert!(record(&row("902120000009"), "908500000001").is_none());
    }

    #[test]
    fn times_and_lengths_read_as_written() {
        assert_eq!(
            stamp_at("2026-08-03 12:30:32 UTC"),
            Some(datetime!(2026-08-03 12:30:32 UTC))
        );
        for bad in [
            "",
            "017-08-03 12:30:52 +0300",
            "2026-08-03",
            "2026-13-01 00:00:00",
        ] {
            assert_eq!(stamp_at(bad), None, "{bad:?}");
        }
        assert_eq!(seconds("35"), Some(35));
        assert_eq!(seconds("01:00:05"), Some(3605));
        assert_eq!(seconds("x"), None);
    }
}
