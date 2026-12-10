mod support;
use jt_app::{
    error::ErrorCode,
    ports::UnitOfWork,
    usecases::inbox::{conversations, people},
};
use jt_inbox::*;
use serde_json::json;
use support::*;
use time::Duration;
async fn setup() -> (World, ConversationId) {
    let w = world().await;
    let p=people::create(&w.deps,&w.owner_ctx,serde_json::from_value(json!({"display_name":"Ada","identities":[{"channel":"phone","value":"05321234567"}],"source":"form"})).unwrap()).await.unwrap();
    let cap = w.declare("sms_line", "SMS").await;
    let id = ConversationId::new_v7();
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.conversations()
        .upsert_on_inbound(Conversation {
            id,
            workspace_id: w.ws,
            person_id: p.person.id,
            capability_id: cap.capability.id,
            kind_key: "sms_line".into(),
            state: ConvState::Ours,
            executor: Executor::Agent,
            executor_generation: 0,
            last_inbound_at: Some(w.owner_ctx.now),
            last_outbound_at: None,
            created_at: w.owner_ctx.now,
            updated_at: w.owner_ctx.now,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    (w, id)
}
#[tokio::test]
async fn handovers_increment_generation_and_agent_takeover_is_rejected() {
    let (w, id) = setup().await;
    let row = conversations::take_over(&w.deps, &w.owner_ctx, id)
        .await
        .unwrap();
    assert_eq!(
        row.executor,
        Executor::Human {
            user_id: Some(w.owner)
        }
    );
    assert_eq!(row.executor_generation, 1);
    assert_eq!(
        conversations::hand_to_agent(&w.deps, &w.owner_ctx, id)
            .await
            .unwrap()
            .executor_generation,
        2
    );
    let agent = w.agent(&["inbox.work"]).await;
    let e = conversations::take_over(&w.deps, &agent, id)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(e.message, "executor must be a person");
}
#[tokio::test]
async fn unsnooze_and_close_clear_snooze() {
    let (w, id) = setup().await;
    let until = w.owner_ctx.now + Duration::hours(2);
    assert_eq!(
        conversations::snooze(
            &w.deps,
            &w.owner_ctx,
            id,
            conversations::SnoozeInput { until }
        )
        .await
        .unwrap()
        .state,
        ConvState::Snoozed { until }
    );
    assert_eq!(
        conversations::unsnooze(&w.deps, &w.owner_ctx, id)
            .await
            .unwrap()
            .state,
        ConvState::Ours
    );
    assert_eq!(
        conversations::close(&w.deps, &w.owner_ctx, id)
            .await
            .unwrap()
            .state,
        ConvState::Closed
    );
}
#[tokio::test]
async fn reads_are_tenant_scoped_and_invalid_cursor_is_validation() {
    let (w, id) = setup().await;
    let mut ctx = w.owner_ctx.clone();
    ctx.workspace_id = jt_tenancy::WorkspaceId::new_v7();
    assert_eq!(
        conversations::get(&w.deps, &ctx, id)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    let input = serde_json::from_value(json!({"cursor":"invalid"})).unwrap();
    assert_eq!(
        conversations::list(&w.deps, &w.owner_ctx, input)
            .await
            .unwrap_err()
            .code,
        ErrorCode::Validation
    );
}
#[tokio::test]
async fn pagination_filters_before_limit_and_handles_equal_timestamps() {
    let (w, id) = setup().await;
    let original = conversations::get(&w.deps, &w.owner_ctx, id).await.unwrap();
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    for i in 0..3 {
        r.messages()
            .insert_if_new(Message {
                id: MessageId::new_v7(),
                workspace_id: w.ws,
                conversation_id: id,
                direction: Direction::Inbound,
                author: Author::Customer,
                body: format!("{i}"),
                external_id: None,
                status: MsgStatus::Received,
                cost_minor: None,
                at: w.owner_ctx.now,
            })
            .await
            .unwrap();
    }
    r.commit().await.unwrap();
    let mut seen = vec![];
    let mut cursor = None;
    loop {
        let page = conversations::messages(
            &w.deps,
            &w.owner_ctx,
            id,
            conversations::MessagesInput {
                cursor,
                limit: Some(1),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        seen.extend(page.items.into_iter().map(|m| m.message.id));
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(seen.len(), 3);
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 3);
    // More than one conversation with the same creation timestamp, and a snoozed filter.
    for i in 0..3 {
        let cap = w.declare("sms_line", &format!("SMS {i}")).await;
        let mut c = original.clone();
        c.id = ConversationId::new_v7();
        c.capability_id = cap.capability.id;
        let mut r = w.uow.tenant(w.ws).await.unwrap();
        let row = r.conversations().upsert_on_inbound(c).await.unwrap();
        r.commit().await.unwrap();
        if i == 2 {
            conversations::snooze(
                &w.deps,
                &w.owner_ctx,
                row.id,
                conversations::SnoozeInput {
                    until: w.owner_ctx.now + Duration::hours(1),
                },
            )
            .await
            .unwrap();
        }
    }
    let mut seen = vec![];
    let mut cursor = None;
    loop {
        let page = conversations::list(
            &w.deps,
            &w.owner_ctx,
            conversations::ListInput {
                queue: jt_app::ports::inbox::ConversationQueue::All,
                cursor,
                limit: Some(1),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        seen.extend(page.items.into_iter().map(|c| c.id));
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(seen.len(), 4);
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 4);
    let page = conversations::list(
        &w.deps,
        &w.owner_ctx,
        serde_json::from_value(json!({"queue":"snoozed","limit":1})).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(page.items.len(), 1);
    assert!(page.next_cursor.is_none());
    assert!(matches!(page.items[0].state, ConvState::Snoozed { .. }));
}

/// The panel's inbox (owner request 2026-12-04): one platform's conversations, newest inbound
/// message first, each with its latest message's preview on one line (a marker line kept for the
/// panel to word, a person's words only, nothing for an erased person); a newest-first cursor is
/// not read in the creation order, an unknown platform is refused, and without `order` the page
/// stays oldest first as agents have always read it.
#[tokio::test]
async fn a_platform_lists_newest_first_with_a_preview_of_the_latest_message() {
    let w = world().await;
    let whatsapp = w.declare("whatsapp_cloud", "WhatsApp").await;
    let sms = w.declare("sms_line", "SMS").await;
    let mut ids = vec![];
    for (i, (cap, kind, minutes)) in [
        (&whatsapp, "whatsapp_cloud", 10),
        (&sms, "sms_line", 30),
        (&whatsapp, "whatsapp_cloud", 20),
    ]
    .into_iter()
    .enumerate()
    {
        let p = people::create(
            &w.deps,
            &w.owner_ctx,
            serde_json::from_value(json!({"display_name":format!("Kişi {i}"),"identities":[{"channel":"phone","value":format!("0532123456{i}")}],"source":"form"}))
                .unwrap(),
        )
        .await
        .unwrap();
        let mut r = w.uow.tenant(w.ws).await.unwrap();
        r.people()
            .set_write_time(w.owner_ctx.now + Duration::minutes(i as i64))
            .await
            .unwrap();
        let c = r
            .conversations()
            .upsert_on_inbound(Conversation {
                id: ConversationId::new_v7(),
                workspace_id: w.ws,
                person_id: p.person.id,
                capability_id: cap.capability.id,
                kind_key: kind.into(),
                state: ConvState::Ours,
                executor: Executor::Agent,
                executor_generation: 0,
                last_inbound_at: Some(w.owner_ctx.now + Duration::minutes(minutes)),
                last_outbound_at: None,
                created_at: w.owner_ctx.now,
                updated_at: w.owner_ctx.now,
            })
            .await
            .unwrap();
        r.commit().await.unwrap();
        ids.push((c.id, p.person.id));
    }
    let body = format!("[image]\n  Kırmızı   olanı\n{}", "çok ".repeat(60));
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    for (id, text) in [(ids[0].0, body.as_str()), (ids[2].0, "Merhaba")] {
        r.messages()
            .insert_if_new(Message {
                id: MessageId::new_v7(),
                workspace_id: w.ws,
                conversation_id: id,
                direction: Direction::Inbound,
                author: Author::Customer,
                body: text.into(),
                external_id: None,
                status: MsgStatus::Received,
                cost_minor: None,
                at: w.owner_ctx.now,
            })
            .await
            .unwrap();
    }
    r.commit().await.unwrap();

    let list = |input: serde_json::Value| {
        let w = &w;
        async move {
            conversations::list(
                &w.deps,
                &w.owner_ctx,
                serde_json::from_value(input).unwrap(),
            )
            .await
        }
    };
    let first = list(json!({"queue":"all","platform":"whats_app","order":"latest","limit":1}))
        .await
        .unwrap();
    assert_eq!(first.items.len(), 1);
    assert_eq!(first.items[0].id, ids[2].0);
    let cursor = first.next_cursor.clone().unwrap();
    assert!(cursor.starts_with('l'), "{cursor}");
    let second =
        list(json!({"queue":"all","platform":"whats_app","order":"latest","cursor":cursor}))
            .await
            .unwrap();
    assert_eq!(second.items.len(), 1);
    assert_eq!(second.items[0].id, ids[0].0);
    assert!(second.next_cursor.is_none());
    let preview = serde_json::to_value(&second.items[0]).unwrap()["preview"].clone();
    assert_eq!(preview["direction"], "inbound");
    assert_eq!(preview["marker"], "[image]");
    let text = preview["text"].as_str().unwrap();
    assert!(text.starts_with("Kırmızı olanı çok çok"), "{text}");
    assert!(!text.contains('\n'));
    assert_eq!(text.chars().count(), conversations::PREVIEW_CHARS);
    assert!(text.ends_with('…'));
    let plain = serde_json::to_value(&first.items[0]).unwrap()["preview"].clone();
    assert_eq!(plain["text"], "Merhaba");
    assert!(plain.get("marker").is_none());
    // A newest-first cursor is not a creation-order one, nor the other way round.
    for (order, cursor) in [
        ("created", first.next_cursor.clone().unwrap()),
        (
            "latest",
            "1/00000000-0000-0000-0000-000000000000".to_owned(),
        ),
    ] {
        let e = list(json!({"queue":"all","order":order,"cursor":cursor}))
            .await
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation, "{order}");
    }
    let e = list(json!({"platform":"tiktok"})).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Validation);
    // Without an order: oldest conversation first, as always.
    let all = list(json!({"queue":"all"})).await.unwrap();
    assert_eq!(
        all.items.iter().map(|c| c.id).collect::<Vec<_>>(),
        ids.iter().map(|(id, _)| *id).collect::<Vec<_>>()
    );
    // The comments are a platform of their own: none here.
    assert!(
        list(json!({"queue":"all","platform":"comments"}))
            .await
            .unwrap()
            .items
            .is_empty()
    );
    // An erased person's row previews nothing.
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.people()
        .set_erased(ids[0].1, w.owner_ctx.now)
        .await
        .unwrap();
    r.commit().await.unwrap();
    let after = list(json!({"queue":"all","platform":"whats_app","order":"latest"}))
        .await
        .unwrap();
    let erased = after.items.iter().find(|c| c.id == ids[0].0).unwrap();
    assert!(
        serde_json::to_value(erased)
            .unwrap()
            .get("preview")
            .is_none()
    );
}

/// A capability of `kind` in `status`, its grant holding `scopes` (a Meta login's, for the
/// comments), inserted as the connect flow leaves it.
async fn capability_in(
    w: &World,
    kind: &str,
    status: jt_capability::StoredStatus,
    scopes: &[&str],
) {
    let mut cap = jt_capability::Capability::new(
        jt_capability::CapabilityId::new_v7(),
        w.ws,
        jt_capability::NewCapability {
            kind_key: kind.into(),
            name: kind.into(),
            external_id: Some(format!("{kind}-account")),
            connector_public: json!({"provider": "meta", "access": {"kind": "oauth", "app": "meta", "scopes": scopes}}),
            ..Default::default()
        },
        w.owner_ctx.now,
    )
    .unwrap();
    cap.status = status;
    let mut r = w.uow.tenant(w.ws).await.unwrap();
    r.capabilities().insert(cap, None).await.unwrap();
    r.commit().await.unwrap();
}

/// `inbox.platforms` names the platforms the workspace has, in the inbox's order: connected (a
/// capability verified, so that messages can arrive there now; for the comments, also with the
/// comments taken, `public::comments_enabled`) or with a conversation, the comments as one
/// platform. Declared only, unreachable or retired is not connected; a platform with a
/// conversation shows either way.
#[tokio::test]
async fn the_platforms_are_those_connected_or_with_a_conversation() {
    use jt_capability::StoredStatus::*;
    let (mut w, _) = setup().await; // a declared SMS line with a conversation
    let mut apps = jt_testkit::fakes::FakeAppConfig::with_all_apps();
    apps.meta.as_mut().unwrap().comment_scopes = false;
    w.deps.apps = std::sync::Arc::new(apps);
    const IG: &[&str] = &[
        "instagram_basic",
        "instagram_manage_comments",
        "instagram_manage_messages",
    ];
    capability_in(&w, "whatsapp_cloud", Verified, &[]).await;
    capability_in(&w, "messenger", Declared, &[]).await;
    capability_in(&w, "mailbox", Unreachable, &[]).await;
    capability_in(&w, "netgsm_pbx", Retired, &[]).await;
    capability_in(&w, "instagram_dm", Verified, IG).await;
    capability_in(&w, "instagram", Verified, IG).await;
    let rows = |w: &World| {
        let deps = w.deps.clone();
        let ctx = w.owner_ctx.clone();
        async move {
            jt_app::usecases::inbox::platforms::list(&deps, &ctx)
                .await
                .unwrap()
                .items
                .iter()
                .map(|p| (p.platform.clone(), p.connected, p.conversations))
                .collect::<Vec<(String, bool, u64)>>()
        }
    };
    // The comments' flag is off: Instagram's messages arrive, its comments do not.
    assert_eq!(
        rows(&w).await,
        [
            ("whats_app".to_owned(), true, 0),
            ("instagram_dm".to_owned(), true, 0),
            ("sms".to_owned(), false, 1),
        ]
    );
    // Every key the list takes, the public channels' own included, for the panel to check a link.
    let out = jt_app::usecases::inbox::platforms::list(&w.deps, &w.owner_ctx)
        .await
        .unwrap();
    assert_eq!(out.keys, jt_app::usecases::inbox::platforms::keys());
    for key in [
        "whats_app",
        "comments",
        "webchat",
        "instagram_comment",
        "facebook_comment",
    ] {
        assert!(out.keys.iter().any(|k| k == key), "{key}");
    }
    // Taken: the comments are connected.
    let mut apps = jt_testkit::fakes::FakeAppConfig::with_all_apps();
    apps.meta.as_mut().unwrap().comment_scopes = true;
    w.deps.apps = std::sync::Arc::new(apps);
    assert_eq!(
        rows(&w).await,
        [
            ("whats_app".to_owned(), true, 0),
            ("instagram_dm".to_owned(), true, 0),
            ("sms".to_owned(), false, 1),
            ("comments".to_owned(), true, 0),
        ]
    );
    let agent = w.agent(&["calls.work"]).await;
    assert_eq!(
        jt_app::usecases::inbox::platforms::list(&w.deps, &agent)
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );
}
