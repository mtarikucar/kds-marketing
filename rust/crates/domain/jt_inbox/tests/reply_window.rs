//! When a channel takes a plain answer (`reply_window`).
use jt_inbox::{Channel, reply_window, reply_window_open};
use time::{Duration, macros::datetime};

#[test]
fn a_day_on_metas_channels_and_no_clock_on_email_and_telegram() {
    let last = datetime!(2026-12-01 10:00 UTC);
    let day = last + Duration::hours(24);
    for channel in [Channel::WhatsApp, Channel::InstagramDm, Channel::Messenger] {
        assert!(reply_window_open(channel, Some(last), day));
        assert!(!reply_window_open(
            channel,
            Some(last),
            day + Duration::nanoseconds(1)
        ));
    }
    for channel in [Channel::Email, Channel::Telegram, Channel::TiktokDm] {
        assert_eq!(reply_window(channel), None);
        assert!(reply_window_open(
            channel,
            Some(last),
            last + Duration::days(30)
        ));
    }
}

#[test]
fn nobody_who_never_wrote_is_answered_privately() {
    let now = datetime!(2026-12-01 10:00 UTC);
    for channel in Channel::ALL {
        assert_eq!(reply_window_open(channel, None, now), channel.is_public());
    }
}

/// A provider's clock may run a little ahead; a message further in the future is not here yet.
#[test]
fn a_message_from_the_future_opens_nothing() {
    let now = datetime!(2026-12-01 10:00 UTC);
    let open = |ahead| reply_window_open(Channel::Email, Some(now + ahead), now);
    assert!(open(Duration::minutes(5)));
    assert!(!open(Duration::minutes(6)));
}
