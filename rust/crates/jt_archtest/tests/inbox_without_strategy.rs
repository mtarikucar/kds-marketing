//! The inbox outside the strategy gate (owner decision of 2026-11-03), behavioural half, on
//! both surfaces as `jeeta serve` merges them: in an active workspace with no approved strategy
//! a person reads and answers a customer's conversation in the panel and an agent does over MCP,
//! while the Growth Studio and the one inbox row that starts commercial contact (`inbox.send`)
//! still answer `STRATEGY_REQUIRED`. In-memory ports and a scripted provider; no database.

#[path = "support/productisation_mcp.rs"]
mod mcp;

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use axum::response::Response;
use jt_app::gate::NoStrategyYet;
use jt_app::ports::connectors::SendReceipt;
use jt_app::usecases::Deps;
use jt_app::usecases::auth::{self, RegisterInput};
use jt_capability::{Capability, CapabilityId, NewCapability, StoredStatus};
use jt_connector::{Credential, Provider};
use jt_inbox::{ConvState, Conversation, ConversationId, Executor, PersonId};
use jt_mcp::McpState;
use jt_panel_http::AppState;
use jt_tenancy::WorkspaceId;
use jt_testkit::fakes::{InMemoryUow, ScriptedConnector, ScriptedRegistry};
use serde_json::{Value, json};
use tower::ServiceExt;

async fn send(app: &Router, req: Request<Body>) -> Response {
    app.clone().oneshot(req).await.unwrap()
}

/// The status and the JSON body of `resp`.
async fn answer(resp: Response) -> (StatusCode, Value) {
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// A panel request with the session `cookie`, and a JSON `body` when given.
fn panel(method: Method, path: &str, cookie: &str, body: Option<Value>) -> Request<Body> {
    let req = Request::builder()
        .method(method)
        .uri(path)
        .header("x-requested-with", "jeeta-panel")
        .header(header::COOKIE, cookie);
    match body {
        Some(body) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
        None => req.body(Body::empty()).unwrap(),
    }
}

/// A verified WhatsApp line with its sealed credential, and a conversation of `person` on it
/// that the customer has just written into.
async fn conversation(
    deps: &Deps,
    ws: WorkspaceId,
    cap: CapabilityId,
    person: PersonId,
) -> ConversationId {
    let now = deps.clock.now();
    let id = ConversationId::new_v7();
    let mut r = deps.uow.tenant(ws).await.unwrap();
    if r.capabilities().find(cap).await.unwrap().is_none() {
        let mut line = Capability::new(
            cap,
            ws,
            NewCapability {
                kind_key: "whatsapp_cloud".into(),
                name: "Support".into(),
                ..Default::default()
            },
            now,
        )
        .unwrap();
        line.status = StoredStatus::Verified;
        line.last_verified_at = Some(now);
        let credential = Credential::WhatsAppCloud {
            phone_number_id: "line".into(),
            token: "private-token".into(),
            waba_id: None,
            expires_at: None,
        };
        let sealed = deps
            .seal
            .seal(ws, &serde_json::to_vec(&credential).unwrap())
            .unwrap();
        r.capabilities().insert(line, Some(sealed)).await.unwrap();
    }
    r.conversations()
        .upsert_on_inbound(Conversation {
            id,
            workspace_id: ws,
            person_id: person,
            capability_id: cap,
            kind_key: "whatsapp_cloud".into(),
            state: ConvState::Ours,
            executor: Executor::Agent,
            executor_generation: 0,
            last_inbound_at: Some(now),
            last_outbound_at: None,
            created_at: now,
            updated_at: now,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    id
}

fn person_of(created: &Value) -> PersonId {
    serde_json::from_value(created["person"]["id"].clone()).unwrap()
}

fn accepted() -> Result<SendReceipt, jt_connector::ConnectorError> {
    Ok(SendReceipt {
        provider_id: "provider-1".into(),
        cost_minor: None,
    })
}

/// An active workspace with no strategy, served by the panel and MCP merged as `jeeta serve`
/// merges them, with the owner's session and an MCP session of an owner's key.
struct Served {
    uow: InMemoryUow,
    deps: Deps,
    ws: WorkspaceId,
    cookie: String,
    app: Router,
    key: String,
    session: String,
}

async fn served(connectors: ScriptedRegistry) -> Served {
    let uow = InMemoryUow::new();
    let mut deps = jt_testkit::fakes::deps(Arc::new(uow.clone()));
    deps.connectors = Arc::new(connectors);
    let registered = auth::register(
        &deps,
        RegisterInput {
            email: "owner@inbox.test".into(),
            password: "correct horse battery".into(),
            display_name: "Owner".into(),
            workspace_name: "Inbox".into(),
        },
    )
    .await
    .unwrap();
    let ws = registered.me.current_workspace.unwrap();
    jt_testkit::flows::activate_workspace(&deps, ws).await;
    let cookie = format!("jt_session={}", registered.token);
    let gate = Arc::new(NoStrategyYet);
    let app = jt_panel_http::router(AppState {
        deps: deps.clone(),
        gate: gate.clone(),
        cookie_secure: false,
        panel_dir: None,
    })
    .merge(jt_mcp::http_service(McpState::new(deps.clone(), gate)));
    let (status, key) = answer(
        send(
            &app,
            panel(
                Method::POST,
                "/api/api-keys",
                &cookie,
                Some(json!({"name":"agent"})),
            ),
        )
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{key}");
    let key = key["plaintext"].as_str().unwrap().to_owned();
    let session = mcp::mcp_session(&app, &key).await;
    Served {
        uow,
        deps,
        ws,
        cookie,
        app,
        key,
        session,
    }
}

#[tokio::test]
async fn a_workspace_without_a_strategy_reads_and_answers_its_customers_on_both_surfaces() {
    let connector = Arc::new(ScriptedConnector::new(Provider::Meta));
    let s = served(ScriptedRegistry::new().with_connector(connector.clone())).await;
    let (deps, ws, app) = (&s.deps, s.ws, &s.app);
    let (cookie, key, session) = (s.cookie.as_str(), s.key.as_str(), s.session.as_str());
    let line = CapabilityId::new_v7();

    // The person writes: create a customer, read the conversation and its messages, answer it.
    let (status, created) = answer(
        send(
            app,
            panel(
                Method::POST,
                "/api/inbox/people",
                cookie,
                Some(json!({"display_name":"Ada","identities":[{"channel":"phone","value":"05321234567"}],"source":"form"})),
            ),
        )
        .await,
    )
    .await;
    assert!(status.is_success(), "{status}: {created}");
    let ada = person_of(&created);
    let theirs = conversation(deps, ws, line, ada).await;
    let (status, listed) = answer(
        send(
            app,
            panel(
                Method::GET,
                "/api/inbox/conversations?queue=all",
                cookie,
                None,
            ),
        )
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert!(listed.to_string().contains(&theirs.to_string()), "{listed}");
    let path = format!("/api/inbox/conversations/{theirs}/messages");
    let (status, messages) = answer(send(app, panel(Method::GET, &path, cookie, None)).await).await;
    assert_eq!(status, StatusCode::OK, "{messages}");
    connector.push_send_text(accepted());
    let path = format!("/api/inbox/conversations/{theirs}/reply");
    let (status, replied) = answer(
        send(
            app,
            panel(
                Method::POST,
                &path,
                cookie,
                Some(json!({"text":"Hello Ada","intent":"reply"})),
            ),
        )
        .await,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{replied}");
    assert_eq!(replied["state"], "sent");

    // The agent does the same over MCP.
    let created = mcp::call_tool(
        app,
        key,
        session,
        "jeeta_inbox_people_create",
        json!({"display_name":"Bo","identities":[{"channel":"phone","value":"05327654321"}],"source":"form"}),
    )
    .await;
    let bo = person_of(&created);
    let ours = conversation(deps, ws, line, bo).await;
    let listed = mcp::call_tool(
        app,
        key,
        session,
        "jeeta_inbox_conversations_list",
        json!({"queue":"all"}),
    )
    .await;
    assert!(listed.to_string().contains(&ours.to_string()), "{listed}");
    mcp::call_tool(
        app,
        key,
        session,
        "jeeta_inbox_messages_list",
        json!({"conversation_id":ours}),
    )
    .await;
    connector.push_send_text(accepted());
    let replied = mcp::call_tool(
        app,
        key,
        session,
        "jeeta_inbox_reply",
        json!({"conversation_id":ours,"text":"Hello Bo","intent":"reply"}),
    )
    .await;
    assert_eq!(replied["state"], "sent");
    assert_eq!(connector.calls().len(), 2);

    // Growth work still waits for the strategy, and so does starting commercial contact.
    let (status, refused) = answer(
        send(
            app,
            panel(
                Method::GET,
                "/api/studio/overview?from=2020-01-01T00:00:00Z&until=2099-01-01T00:00:00Z",
                cookie,
                None,
            ),
        )
        .await,
    )
    .await;
    assert_eq!(
        (status, &refused["code"]),
        (StatusCode::CONFLICT, &json!("STRATEGY_REQUIRED"))
    );
    let refused = mcp::tool_result(
        app,
        key,
        session,
        "jeeta_studio_overview",
        json!({"from":"2020-01-01T00:00:00Z","until":"2099-01-01T00:00:00Z"}),
    )
    .await;
    assert_eq!(refused["structuredContent"]["code"], "STRATEGY_REQUIRED");
    let outreach = json!({"channel":"whats_app","text":"An offer","intent":"commercial"});
    let path = format!("/api/inbox/people/{ada}/send");
    let (status, refused) = answer(
        send(
            app,
            panel(Method::POST, &path, cookie, Some(outreach.clone())),
        )
        .await,
    )
    .await;
    assert_eq!(
        (status, &refused["code"]),
        (StatusCode::CONFLICT, &json!("STRATEGY_REQUIRED"))
    );
    let mut arguments = outreach;
    arguments["person_id"] = json!(bo);
    let refused = mcp::tool_result(app, key, session, "jeeta_inbox_send", arguments).await;
    assert_eq!(refused["structuredContent"]["code"], "STRATEGY_REQUIRED");
    assert_eq!(connector.calls().len(), 2, "nothing more was sent");
}

/// A verified mailbox with its sealed credential, and no conversation on it.
async fn mailbox(deps: &Deps, ws: WorkspaceId) {
    let now = deps.clock.now();
    let mut line = Capability::new(
        CapabilityId::new_v7(),
        ws,
        NewCapability {
            kind_key: "mailbox".into(),
            name: "Mail".into(),
            ..Default::default()
        },
        now,
    )
    .unwrap();
    line.status = StoredStatus::Verified;
    line.last_verified_at = Some(now);
    let credential = Credential::Mailbox {
        smtp_host: "smtp.example.com".into(),
        smtp_port: 465,
        imap_host: "imap.example.com".into(),
        imap_port: 993,
        username: "sales@example.com".into(),
        password: "private-mail".into(),
        from_address: "sales@example.com".into(),
        tls: jt_connector::MailTls::Implicit,
        oauth: None,
    };
    let sealed = deps
        .seal
        .seal(ws, &serde_json::to_vec(&credential).unwrap())
        .unwrap();
    let mut r = deps.uow.tenant(ws).await.unwrap();
    r.capabilities().insert(line, Some(sealed)).await.unwrap();
    r.commit().await.unwrap();
}

/// Every link of the chain is exempt (a person, their consent, their journey), but a quote or an
/// appointment mailed to a customer who never wrote opens a conversation nobody asked for:
/// outreach, which still waits for a strategy on both surfaces, and nothing is sent or opened.
#[tokio::test]
async fn a_quote_or_appointment_that_opens_a_conversation_still_needs_a_strategy() {
    let connector = Arc::new(ScriptedConnector::new(Provider::Mail));
    let s = served(ScriptedRegistry::new().with_connector(connector.clone())).await;
    let (app, cookie) = (&s.app, s.cookie.as_str());
    mailbox(&s.deps, s.ws).await;
    let mut journeys = Vec::new();
    for (name, address) in [("Cem", "cem@example.com"), ("Defne", "defne@example.com")] {
        let (status, created) = answer(
            send(
                app,
                panel(
                    Method::POST,
                    "/api/inbox/people",
                    cookie,
                    Some(json!({"display_name":name,"identities":[{"channel":"email","value":address}],"source":"form"})),
                ),
            )
            .await,
        )
        .await;
        assert!(status.is_success(), "{status}: {created}");
        let person = person_of(&created);
        let path = format!("/api/inbox/people/{person}/consents");
        let consent = json!({"channel":"email","kind":"explicit","source":"customer","at":"2026-01-01T00:00:00Z"});
        let (status, body) =
            answer(send(app, panel(Method::POST, &path, cookie, Some(consent))).await).await;
        assert!(status.is_success(), "{status}: {body}");
        let path = format!("/api/inbox/people/{person}");
        let (status, read) = answer(send(app, panel(Method::GET, &path, cookie, None)).await).await;
        assert_eq!(status, StatusCode::OK, "{read}");
        journeys.push(read["open_journey"]["id"].as_str().unwrap().to_owned());
    }
    let quote = json!({"amount_minor":12300,"currency":"TRY","valid_until":"2099-01-01T00:00:00Z","channel":"email","text":"Your quote","intent":"commercial"});
    let path = format!("/api/inbox/journeys/{}/quotes", journeys[0]);
    let (status, refused) =
        answer(send(app, panel(Method::POST, &path, cookie, Some(quote.clone()))).await).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(refused["details"]["reason"], "strategy_required");
    let mut arguments = quote;
    arguments["journey_id"] = json!(journeys[1]);
    let refused = mcp::tool_result(
        app,
        &s.key,
        &s.session,
        "jeeta_inbox_quotes_send",
        arguments,
    )
    .await;
    assert_eq!(
        refused["structuredContent"]["details"]["reason"], "strategy_required",
        "{refused}"
    );
    // The booking itself is internal and is kept; its confirmation mail is refused.
    let booking = json!({"starts_at":"2099-01-01T10:00:00Z","ends_at":"2099-01-01T11:00:00Z","location":"Office","intent":"commercial"});
    let path = format!("/api/inbox/journeys/{}/appointments", journeys[0]);
    let (status, booked) =
        answer(send(app, panel(Method::POST, &path, cookie, Some(booking))).await).await;
    assert!(status.is_success(), "{status}: {booked}");
    assert_eq!(booked["notification"]["state"], "refused");
    assert!(connector.calls().is_empty());
    let state = s.uow.snapshot();
    assert!(
        state.inbox.conversations.is_empty(),
        "no conversation was opened"
    );
    assert!(state.inbox.outbox.is_empty());
    assert!(state.inbox.quotes.is_empty());
}

/// The story a message is about is opened in the panel only (`inbox.message_story`): its bytes
/// inline, of the type they are, never cached and framed by nothing, the address it was read from
/// in neither the body nor a header; a story no longer there is a structured `CONFLICT`. MCP has
/// no such tool.
#[tokio::test]
async fn a_story_is_opened_in_the_panel_as_its_bytes_and_never_offered_to_an_agent() {
    use jt_app::ports::connectors::Media;
    use jt_connector::{EventKind, InboundEvent, InboundEventId};
    let connector = Arc::new(ScriptedConnector::new(Provider::Meta));
    let s = served(ScriptedRegistry::new().with_connector(connector.clone())).await;
    let (deps, ws, app, cookie) = (&s.deps, s.ws, &s.app, s.cookie.as_str());
    let now = deps.clock.now();
    let mut dm = Capability::new(
        CapabilityId::new_v7(),
        ws,
        NewCapability {
            kind_key: "instagram_dm".into(),
            name: "Instagram".into(),
            ..Default::default()
        },
        now,
    )
    .unwrap();
    dm.external_id = Some("17841400000000001".into());
    dm.status = StoredStatus::Verified;
    dm.last_verified_at = Some(now);
    let sealed = deps
        .seal
        .seal(
            ws,
            &serde_json::to_vec(&Credential::OAuth {
                access_token: "private-token".into(),
                refresh_token: None,
                expires_at: None,
                scopes: vec![],
            })
            .unwrap(),
        )
        .unwrap();
    let address = "https://lookaside.fbsbx.com/ig_messaging_cdn/?asset_id=5&signature=INVENTED";
    let mut r = deps.uow.tenant(ws).await.unwrap();
    let cap = dm.id;
    r.capabilities().insert(dm, Some(sealed)).await.unwrap();
    r.inbound_events()
        .insert_if_new(
            InboundEvent {
                id: InboundEventId::new_v7(),
                workspace_id: ws,
                capability_id: Some(cap),
                provider: Provider::Meta,
                external_id: "aWdfc3Rvcnk=".into(),
                kind: EventKind::Message,
                payload: json!({"messaging": {
                    "sender": {"id": "3000000000000001"},
                    "recipient": {"id": "17841400000000001"},
                    "timestamp": 1790000040000u64,
                    "message": {"mid": "aWdfc3Rvcnk=", "attachments": [
                        {"type": "story_mention", "payload": {"url": address}}
                    ]}
                }}),
                received_at: now,
                processed_at: None,
            },
            None,
        )
        .await
        .unwrap();
    r.commit().await.unwrap();
    let report = jt_app::usecases::jobs::run_inbox_consume(deps, now).await;
    assert_eq!(report.failed, 0, "{report:?}");
    let message = s
        .uow
        .snapshot()
        .inbox
        .messages
        .into_iter()
        .find(|m| m.body == "[story mention]")
        .expect("the story mention is filed");

    let jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 4, b'J', b'F'];
    connector.push_story(Ok(Some(Media {
        mime: "image/jpeg".into(),
        data: jpeg.clone(),
    })));
    let path = format!("/api/inbox/messages/{}/story", message.id);
    let resp = send(app, panel(Method::GET, &path, cookie, None)).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let headers = resp.headers().clone();
    assert_eq!(headers[header::CONTENT_TYPE], "image/jpeg");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store, private");
    let policy = headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
    assert!(
        policy.contains("sandbox") && policy.contains("frame-ancestors 'none'"),
        "{policy}"
    );
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert!(
        headers
            .values()
            .all(|v| !v.to_str().unwrap_or_default().contains("lookaside")),
        "{headers:?}"
    );
    let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    assert_eq!(body.as_ref(), jpeg.as_slice());
    assert_eq!(connector.story_calls()[0].1, address);

    connector.push_story(Err(jt_connector::ConnectorError::permanent(
        "the media file is no longer served",
    )));
    let (status, gone) = answer(send(app, panel(Method::GET, &path, cookie, None)).await).await;
    assert_eq!(status, StatusCode::CONFLICT, "{gone}");
    assert_eq!(gone["details"]["reason"], "story_unavailable");
    assert!(!gone.to_string().contains("lookaside"), "{gone}");
    assert!(
        jt_mcp::registry()
            .iter()
            .all(|tool| tool.use_case != "inbox.message_story")
    );
}

/// What an agent's `jeeta_inbox_conversations_list` previews (owner request 2026-12-04), end to
/// end over MCP: a conversation whose newest message is a reply held for approval previews the
/// message before it (the held reply never left; the row counts it in `held_replies`), and an
/// erased person's row carries no preview at all.
#[tokio::test]
async fn the_agents_list_previews_only_what_arrived_or_left_and_nothing_of_an_erased_person() {
    use jt_inbox::{Author, Direction, Message, MessageId, MsgStatus};
    let connector = Arc::new(ScriptedConnector::new(Provider::Meta));
    let s = served(ScriptedRegistry::new().with_connector(connector.clone())).await;
    let (deps, ws, app) = (&s.deps, s.ws, &s.app);
    let (key, session) = (s.key.as_str(), s.session.as_str());
    let line = CapabilityId::new_v7();
    let person = |name: &str, phone: &str| {
        mcp::call_tool(
            app,
            key,
            session,
            "jeeta_inbox_people_create",
            json!({"display_name":name,"identities":[{"channel":"phone","value":phone}],"source":"form"}),
        )
    };
    let ada = person_of(&person("Ada", "05321234567").await);
    let bo = person_of(&person("Bo", "05327654321").await);
    let held = conversation(deps, ws, line, ada).await;
    let erased = conversation(deps, ws, line, bo).await;
    // Each customer has written; Ada's conversation then holds an automatic reply for a person's
    // approval, stored as the held path stores one (a queued message, its outbox row `held`).
    let mut r = deps.uow.tenant(ws).await.unwrap();
    let now = deps.clock.now();
    let message = |conversation, direction, author, body: &str, status, at| Message {
        id: MessageId::new_v7(),
        workspace_id: ws,
        conversation_id: conversation,
        direction,
        author,
        body: body.into(),
        external_id: None,
        status,
        cost_minor: None,
        at,
    };
    for (conversation, body) in [(held, "Fiyat nedir?"), (erased, "Beni silin")] {
        r.messages()
            .insert_if_new(message(
                conversation,
                Direction::Inbound,
                Author::Customer,
                body,
                MsgStatus::Received,
                now,
            ))
            .await
            .unwrap();
    }
    let reply = message(
        held,
        Direction::Outbound,
        Author::Agent,
        "Merhaba, fiyat 900 TL",
        MsgStatus::Queued,
        now + time::Duration::minutes(1),
    );
    r.messages().insert_if_new(reply.clone()).await.unwrap();
    r.outbox()
        .insert(jt_app::ports::inbox::OutboxRow {
            id: deps.ids.uuid(),
            workspace_id: ws,
            conversation_id: held,
            message_id: reply.id,
            capability_id: line,
            intent: json!({"intent": "reply", "text": reply.body, "auto_reply": {}}),
            expected_generation: 0,
            fence_snapshot: None,
            conversation_merged: false,
            state: "held".into(),
            attempts: 0,
            last_error: None,
            created_at: reply.at,
            updated_at: reply.at,
        })
        .await
        .unwrap();
    r.commit().await.unwrap();
    let erasure = mcp::tool_result(
        app,
        key,
        session,
        "jeeta_inbox_people_erase",
        json!({"person_id":bo,"confirm":true}),
    )
    .await;
    assert_ne!(erasure["isError"], true, "{erasure}");

    let listed = mcp::call_tool(
        app,
        key,
        session,
        "jeeta_inbox_conversations_list",
        json!({"queue":"all","order":"latest"}),
    )
    .await;
    let row = |id: ConversationId| {
        listed["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == json!(id))
            .cloned()
            .unwrap_or_else(|| panic!("{listed}"))
    };
    let shown = row(held);
    assert_eq!(shown["held_replies"], 1, "{shown}");
    assert_eq!(shown["preview"]["direction"], "inbound", "{shown}");
    assert_eq!(shown["preview"]["text"], "Fiyat nedir?", "{shown}");
    assert!(!listed.to_string().contains("900 TL"), "{listed}");
    let gone = row(erased);
    assert!(gone.get("preview").is_none(), "{gone}");
    assert!(!listed.to_string().contains("Beni silin"), "{listed}");
}
