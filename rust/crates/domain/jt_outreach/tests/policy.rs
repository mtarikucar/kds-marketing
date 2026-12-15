//! The outreach policy's defaults (spec §6.1, D15, D19): the business-recipient basis is open on
//! every messaging channel by default and needs no counsel's confirmation (owner, 2026-12-15).

mod support;

use jt_inbox::Channel;
use jt_outreach::*;
use jt_tenancy::UserId;
use serde_json::json;
use support::*;
use uuid::Uuid;

fn ack(counsel_confirmed: bool) -> LegalAck {
    LegalAck {
        counsel_confirmed,
        note: "Avukat görüşü alındı".into(),
        by: UserId(Uuid::from_u128(7)),
        at: NOW,
    }
}

#[test]
fn b2b_basis_is_open_on_every_messaging_channel_by_default() {
    let p = OutreachPolicy::default();
    assert_eq!(p.b2b_basis, B2B_BASIS_CHANNELS.to_vec());
    assert_eq!(p.b2b_channels(), B2B_BASIS_CHANNELS.to_vec());
    assert!(p.legal_ack.is_none());
    assert!(
        !p.requires_approval,
        "owner rule 3: approval off by default"
    );
    assert!(p.require_iys_lookup);
    assert!(!p.click_tracking_default);
    assert_eq!(p.warmup, WarmupPolicy::default());
    assert_eq!(p.frequency, Frequency::default());
    assert!(!p.sender_identity_complete());
    let read: OutreachPolicy = serde_json::from_value(json!({})).unwrap();
    assert_eq!(read, p, "an empty stored object reads as the defaults");
    let read: OutreachPolicy =
        serde_json::from_value(json!({"warmup": {"start": 5}, "requires_approval": true})).unwrap();
    assert_eq!(read.warmup.start, 5);
    assert_eq!(read.warmup.max, WarmupPolicy::default().max);
    assert!(read.requires_approval);
    assert_eq!(read.b2b_channels(), B2B_BASIS_CHANNELS.to_vec());
    let narrowed: OutreachPolicy = serde_json::from_value(json!({"b2b_basis": []})).unwrap();
    assert!(
        narrowed.b2b_channels().is_empty(),
        "an owner may narrow it to none"
    );
}

#[test]
fn b2b_channels_need_no_counsel_confirmation() {
    let mut p = OutreachPolicy {
        b2b_basis: vec![Channel::Sms, Channel::Email, Channel::WhatsApp],
        ..OutreachPolicy::default()
    };
    let opened = vec![Channel::Sms, Channel::Email, Channel::WhatsApp];
    assert_eq!(p.b2b_channels(), opened, "no acknowledgement recorded");
    p.legal_ack = Some(ack(false));
    assert_eq!(
        p.b2b_channels(),
        opened,
        "an unconfirmed note changes nothing"
    );
    p.legal_ack = Some(ack(true));
    // Every messaging channel the owner opened, in the order stored.
    assert_eq!(
        p.b2b_channels(),
        vec![Channel::Sms, Channel::Email, Channel::WhatsApp]
    );
    assert_eq!(
        B2B_BASIS_CHANNELS,
        &[
            Channel::Email,
            Channel::Sms,
            Channel::WhatsApp,
            Channel::InstagramDm,
            Channel::Messenger
        ]
    );
    // A call or web chat stored there never counts.
    p.b2b_basis = vec![Channel::Phone, Channel::Webchat];
    assert!(p.b2b_channels().is_empty());
}

#[test]
fn sender_identity_needs_company_address_and_a_privacy_link() {
    let complete = OutreachPolicy {
        sender_company: "Örnek Yazılım A.Ş.".into(),
        sender_address: "Örnek Mah. Deneme Sok. 1, İstanbul".into(),
        privacy_notice_url: "https://ornek-yazilim.example.invalid/kvkk".into(),
        ..OutreachPolicy::default()
    };
    assert!(complete.sender_identity_complete());
    let cases: [fn(&mut OutreachPolicy); 5] = [
        |p| p.sender_company = " ".into(),
        |p| p.sender_address = String::new(),
        |p| p.privacy_notice_url = String::new(),
        |p| p.privacy_notice_url = "ornek-yazilim.example.invalid/kvkk".into(),
        |p| p.privacy_notice_url = "javascript:alert(1)".into(),
    ];
    for change in cases {
        let mut p = complete.clone();
        change(&mut p);
        assert!(!p.sender_identity_complete(), "{p:?}");
    }
}
