//! The same inbox contracts exercised by both adapters. Races are additionally tested on PostgreSQL.
use crate::fakes::{FIXED_NOW, deps};
use jt_app::usecases::auth::{self, RegisterInput};
use jt_app::{
    error::ErrorCode,
    ports::inbox::*,
    ports::{UnitOfWork, UserRow},
};
use jt_capability::{Capability, CapabilityId, NewCapability};
use jt_connector::{EventKind, InboundEvent, InboundEventId, Provider};
use jt_inbox::*;
use jt_tenancy::{Email, Permission, SystemRole, UserId, WorkspaceId, WorkspaceStatus};
use serde_json::json;
use std::sync::Arc;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

pub struct Fixture {
    pub uow: Arc<dyn UnitOfWork>,
    pub ws: WorkspaceId,
    pub other: WorkspaceId,
    pub user: UserId,
}
impl Fixture {
    pub async fn new(uow: Arc<dyn UnitOfWork>) -> Self {
        let (ws, other, user) = (
            WorkspaceId::new_v7(),
            WorkspaceId::new_v7(),
            UserId::new_v7(),
        );
        let mut t = uow.user().await.unwrap();
        t.users()
            .insert(UserRow {
                id: user,
                email: Email::parse(&format!("{}@example.test", user.as_uuid())).unwrap(),
                password_hash: "plain:test".into(),
                display_name: "Owner".into(),
                created_at: FIXED_NOW,
            })
            .await
            .unwrap();
        for id in [ws, other] {
            t.workspaces_create(
                id,
                "Contract",
                &id.to_string(),
                WorkspaceStatus::Active,
                FIXED_NOW,
            )
            .await
            .unwrap();
            t.lost_reasons_initialize(id).await.unwrap();
        }
        t.commit().await.unwrap();
        Self {
            uow,
            ws,
            other,
            user,
        }
    }
    pub fn person(&self, name: &str) -> Person {
        Person {
            id: PersonId::new_v7(),
            workspace_id: self.ws,
            display_name: name.into(),
            company: "Company".into(),
            recipient_kind: jt_inbox::RecipientKind::Unknown,
            first_touch: FirstTouch {
                source: Source::Import,
                capability_id: None,
                at: FIXED_NOW,
            },
            merged_into: None,
            erased_at: None,
            created_at: FIXED_NOW,
            updated_at: FIXED_NOW,
        }
    }
    pub async fn insert_person(&self, name: &str) -> Person {
        let p = self.person(name);
        let mut t = self.uow.tenant(self.ws).await.unwrap();
        t.people().insert(p.clone()).await.unwrap();
        t.commit().await.unwrap();
        p
    }
    pub async fn capability(&self) -> CapabilityId {
        self.capability_of("sms_line").await
    }
    /// A capability of kind `kind`, declared in the fixture's workspace.
    pub async fn capability_of(&self, kind: &str) -> CapabilityId {
        let c = Capability::new(
            CapabilityId::new_v7(),
            self.ws,
            NewCapability {
                kind_key: kind.into(),
                name: kind.into(),
                ..NewCapability::default()
            },
            FIXED_NOW,
        )
        .unwrap();
        let mut t = self.uow.tenant(self.ws).await.unwrap();
        t.capabilities().insert(c.clone(), None).await.unwrap();
        t.commit().await.unwrap();
        c.id
    }
    pub fn conversation(&self, p: PersonId, c: CapabilityId) -> Conversation {
        Conversation {
            created_at: FIXED_NOW,
            updated_at: FIXED_NOW,
            id: ConversationId::new_v7(),
            workspace_id: self.ws,
            person_id: p,
            capability_id: c,
            kind_key: "sms_line".into(),
            state: ConvState::Open,
            executor: Executor::Agent,
            executor_generation: 0,
            last_inbound_at: Some(FIXED_NOW),
            last_outbound_at: None,
        }
    }
    pub fn journey(&self, p: PersonId) -> Journey {
        Journey {
            id: JourneyId::new_v7(),
            workspace_id: self.ws,
            person_id: p,
            status: JourneyStatus::New,
            owner: Some(self.user),
            opened_at: FIXED_NOW,
            closed_at: None,
            lost_reason: None,
            unreachable_attempts: 0,
            source: Source::Import,
            updated_at: FIXED_NOW,
            reduce_input: ReduceInput::default(),
        }
    }
    /// Seed a valid new journey through the domain proof, then explicitly assign its owner.
    /// The complete initial-state assertion prevents fixtures from silently discarding a stage.
    pub async fn insert_journey(
        &self,
        repos: &mut dyn jt_app::ports::TenantRepos,
        row: &Journey,
    ) -> Result<(), jt_app::error::AppError> {
        let initial = begin_journey(
            row.id,
            row.workspace_id,
            row.person_id,
            row.source.clone(),
            row.opened_at,
        );
        let mut expected = row.clone();
        expected.owner = None;
        assert_eq!(
            initial.journey(),
            &expected,
            "fixture must be an initial journey"
        );
        repos.journeys().insert_initial(initial).await?;
        if row.owner.is_some() {
            repos.journeys().assign_owner(row.id, row.owner).await?;
        }
        Ok(())
    }
    pub fn event(&self, j: JourneyId, key: &str, kind: JourneyEventKind) -> JourneyEvent {
        JourneyEvent {
            id: JourneyEventId::new_v7(),
            workspace_id: self.ws,
            journey_id: j,
            source: EventSource::Human(self.user),
            idempotency_key: key.into(),
            kind,
            reason_label: Some("Price".into()),
            at: FIXED_NOW + Duration::minutes(1),
        }
    }
    pub fn message(&self, c: ConversationId) -> Message {
        Message {
            id: MessageId::new_v7(),
            workspace_id: self.ws,
            conversation_id: c,
            direction: Direction::Inbound,
            author: Author::Customer,
            body: "Hello".into(),
            external_id: Some("provider-1".into()),
            status: MsgStatus::Received,
            cost_minor: None,
            at: FIXED_NOW,
        }
    }
}

pub async fn request_keys_workspace_scope_and_24h_expiry(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let now = FIXED_NOW;
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert!(
        t.request_keys()
            .store("key", json!({"id":1}), now)
            .await
            .unwrap()
    );
    assert!(
        !t.request_keys()
            .store(
                "key",
                json!({"id":2}),
                now + Duration::hours(24) - Duration::nanoseconds(1)
            )
            .await
            .unwrap()
    );
    assert_eq!(
        t.request_keys()
            .get("key", now + Duration::hours(24) - Duration::nanoseconds(1))
            .await
            .unwrap(),
        Some(json!({"id":1}))
    );
    assert_eq!(
        t.request_keys()
            .get("key", now + Duration::hours(24))
            .await
            .unwrap(),
        None
    );
    assert!(
        t.request_keys()
            .store("key", json!({"id":2}), now + Duration::hours(24))
            .await
            .unwrap()
    );
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.other).await.unwrap();
    assert_eq!(t.request_keys().get("key", now).await.unwrap(), None);
    assert!(t.request_keys().store("key", json!(3), now).await.unwrap());
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.request_keys()
            .get("key", now + Duration::hours(25))
            .await
            .unwrap(),
        Some(json!({"id":2}))
    );
    assert!(
        t.request_keys()
            .store("rollback", json!(4), now)
            .await
            .unwrap()
    );
    drop(t);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(t.request_keys().get("rollback", now).await.unwrap(), None);
}

/// `purge_expired(before)` deletes the workspace's request keys stored at `before` or earlier
/// (expired once `before` is 24 hours before now), and only those, in its own workspace only:
/// how many went. A key that is still live still replays; the other workspace's old key stays.
pub async fn request_keys_purge_expired(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let now = FIXED_NOW;
    let cutoff = now - REQUEST_KEY_TTL;
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    for (key, at) in [
        ("old", now - Duration::days(3)),
        ("at-cutoff", cutoff),
        ("live", cutoff + Duration::nanoseconds(1_000)),
        ("new", now),
    ] {
        assert!(
            t.request_keys()
                .store(key, json!({"id": key}), at)
                .await
                .unwrap()
        );
    }
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.other).await.unwrap();
    assert!(
        t.request_keys()
            .store("old", json!({"id": "other"}), now - Duration::days(3))
            .await
            .unwrap()
    );
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(t.request_keys().purge_expired(cutoff).await.unwrap(), 2);
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    for (key, live) in [
        ("old", false),
        ("at-cutoff", false),
        ("live", true),
        ("new", true),
    ] {
        assert_eq!(
            t.request_keys().get(key, now).await.unwrap(),
            live.then(|| json!({"id": key})),
            "{key}"
        );
    }
    // A deleted key is free again at once.
    assert!(
        t.request_keys()
            .store("old", json!({"id": 2}), now)
            .await
            .unwrap()
    );
    assert_eq!(t.request_keys().purge_expired(cutoff).await.unwrap(), 0);
    drop(t);
    let mut t = f.uow.tenant(f.other).await.unwrap();
    assert_eq!(
        t.request_keys()
            .get("old", now - Duration::days(3))
            .await
            .unwrap(),
        Some(json!({"id": "other"})),
        "another workspace's key is not touched"
    );
}

pub async fn consumer_filters_before_limit_ignores_ack(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let mut ids = vec![];
    for i in 0..4 {
        let e = InboundEvent {
            id: InboundEventId::new_v7(),
            workspace_id: f.ws,
            provider: Provider::Meta,
            capability_id: None,
            external_id: format!("event-{i}"),
            kind: EventKind::Message,
            payload: json!({}),
            received_at: FIXED_NOW + Duration::seconds(i),
            processed_at: Some(FIXED_NOW),
        };
        ids.push(e.id);
        t.inbound_events().insert_if_new(e, None).await.unwrap();
    }
    for id in &ids[..2] {
        assert!(t.consumption().try_claim("inbox@1", *id).await.unwrap());
        t.consumption()
            .record(
                "inbox@1",
                *id,
                ConsumptionOutcome {
                    consumed_at: FIXED_NOW,
                    outcome: "deferred".into(),
                },
            )
            .await
            .unwrap();
    }
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.inbound_events()
            .list_for_consumer("inbox@1", None, 1)
            .await
            .unwrap()[0]
            .id,
        ids[2]
    );
    assert_eq!(
        t.inbound_events()
            .list_for_consumer(
                "inbox@1",
                Some((FIXED_NOW + Duration::seconds(2), ids[2])),
                1
            )
            .await
            .unwrap()[0]
            .id,
        ids[3]
    );
    assert_eq!(
        t.inbound_events()
            .list_for_consumer("inbox@2", None, 10)
            .await
            .unwrap()
            .len(),
        4
    );
    assert!(!t.consumption().try_claim("inbox@1", ids[0]).await.unwrap());
    assert!(t.consumption().try_claim("inbox@1", ids[2]).await.unwrap());
    let p = f.person("rolled back");
    t.people().insert(p.clone()).await.unwrap();
    t.consumption()
        .record(
            "inbox@1",
            ids[2],
            ConsumptionOutcome {
                consumed_at: FIXED_NOW,
                outcome: "completed".into(),
            },
        )
        .await
        .unwrap();
    drop(t);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert!(t.people().get(p.id).await.unwrap().is_none());
    assert!(t.consumption().try_claim("inbox@1", ids[2]).await.unwrap());
    t.people().insert(p.clone()).await.unwrap();
    t.consumption()
        .record(
            "inbox@1",
            ids[2],
            ConsumptionOutcome {
                consumed_at: FIXED_NOW,
                outcome: "completed".into(),
            },
        )
        .await
        .unwrap();
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(t.people().get(p.id).await.unwrap(), Some(p));
    assert_eq!(
        t.inbound_events()
            .list_for_consumer("inbox@1", None, 10)
            .await
            .unwrap()
            .len(),
        1
    );
    let mut t = f.uow.tenant(f.other).await.unwrap();
    assert!(
        t.inbound_events()
            .list_for_consumer("inbox@1", None, 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        t.consumption()
            .try_claim("inbox@1", ids[0])
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
}

pub async fn people_identities_and_tombstones(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let a = f.insert_person("Ada %").await;
    let b = f.insert_person("Bora").await;
    let identity = Identity {
        id: IdentityId::new_v7(),
        workspace_id: f.ws,
        person_id: a.id,
        channel: IdentityChannel::Phone,
        value_normalized: "+905550000000".into(),
        value_display: "0555 000 00 00".into(),
        active: true,
        first_seen_at: FIXED_NOW,
    };
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    t.identities().insert(identity.clone()).await.unwrap();
    let a = t.people().get(a.id).await.unwrap().unwrap();
    assert_eq!(t.people().lock(a.id).await.unwrap(), Some(a.clone()));
    assert_eq!(
        t.people()
            .find_by_identity(IdentityChannel::Phone, &identity.value_normalized)
            .await
            .unwrap(),
        Some(a.clone())
    );
    assert_eq!(
        t.people().search("%", 10, 0).await.unwrap(),
        vec![a.clone()]
    );
    // An empty query pages through every person in (created_at, id) order.
    let everyone = t.people().search("", 10, 0).await.unwrap();
    assert!(!everyone.is_empty());
    for (i, person) in everyone.iter().enumerate() {
        assert_eq!(
            t.people().search("", 1, i as u32).await.unwrap(),
            vec![person.clone()]
        );
    }
    assert!(
        t.people()
            .search("", 10, everyone.len() as u32)
            .await
            .unwrap()
            .is_empty()
    );
    t.commit().await.unwrap();
    // Names of several at once: only of those asked for, and only the workspace's own.
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let mut names = t.people().names(&[b.id, a.id]).await.unwrap();
    names.sort_by(|x, y| x.1.cmp(&y.1));
    assert_eq!(names, vec![(a.id, "Ada %".into()), (b.id, "Bora".into())]);
    assert!(t.people().names(&[]).await.unwrap().is_empty());
    drop(t);
    let mut t = f.uow.tenant(f.other).await.unwrap();
    assert!(t.people().names(&[a.id]).await.unwrap().is_empty());
    assert!(t.people().gone().await.unwrap().is_empty());
    drop(t);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let mut dup = identity.clone();
    dup.id = IdentityId::new_v7();
    dup.person_id = b.id;
    assert_eq!(
        t.identities().insert(dup.clone()).await.unwrap_err().code,
        ErrorCode::Conflict
    );
    drop(t);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    t.identities().deactivate_for(a.id).await.unwrap();
    t.identities().insert(dup.clone()).await.unwrap();
    t.identities().move_to(b.id, a.id).await.unwrap();
    assert!(t.identities().list(b.id).await.unwrap().is_empty());
    let live = t.identities().list(a.id).await.unwrap();
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].id, dup.id);
    assert!(t.people().gone().await.unwrap().is_empty());
    t.people()
        .mark_merged(a.id, Some(b.id), FIXED_NOW)
        .await
        .unwrap();
    assert_eq!(t.people().gone().await.unwrap(), [a.id].into());
    assert!(
        t.people()
            .find_by_identity(IdentityChannel::Phone, &identity.value_normalized)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        t.people().get(a.id).await.unwrap().unwrap().first_touch,
        a.first_touch
    );
    t.people().mark_merged(a.id, None, FIXED_NOW).await.unwrap();
    assert!(t.people().gone().await.unwrap().is_empty());
    t.people().set_erased(a.id, FIXED_NOW).await.unwrap();
    assert_eq!(t.people().gone().await.unwrap(), [a.id].into());
    assert!(
        t.people()
            .find_by_identity(IdentityChannel::Phone, &identity.value_normalized)
            .await
            .unwrap()
            .is_none()
    );
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.other).await.unwrap();
    assert!(t.people().get(a.id).await.unwrap().is_none());
    assert!(t.people().gone().await.unwrap().is_empty());
    assert!(t.identities().list(a.id).await.unwrap().is_empty());
    let mut wrong = dup;
    wrong.id = IdentityId::new_v7();
    wrong.workspace_id = f.other;
    assert_eq!(
        t.identities().insert(wrong).await.unwrap_err().code,
        ErrorCode::NotFound
    );
}

pub async fn conversations_and_message_dedupe(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let p = f.insert_person("Person").await;
    let cap = f.capability().await;
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let c = t
        .conversations()
        .upsert_on_inbound(f.conversation(p.id, cap))
        .await
        .unwrap();
    assert_eq!(c.state, ConvState::Ours);
    assert_eq!(
        t.conversations()
            .update_executor(
                c.id,
                Executor::Human {
                    user_id: Some(f.user)
                }
            )
            .await
            .unwrap(),
        1
    );
    t.conversations()
        .update_state(
            c.id,
            ConvState::Snoozed {
                until: FIXED_NOW + Duration::days(1),
            },
            None,
        )
        .await
        .unwrap();
    assert!(matches!(
        t.conversations().get(c.id).await.unwrap().unwrap().state,
        ConvState::Snoozed { .. }
    ));
    let reopened = t
        .conversations()
        .upsert_on_inbound(f.conversation(p.id, cap))
        .await
        .unwrap();
    assert_eq!(reopened.id, c.id);
    assert_eq!(reopened.executor_generation, 1);
    assert_eq!(
        reopened.executor,
        Executor::Human {
            user_id: Some(f.user)
        }
    );
    assert_eq!(reopened.state, ConvState::Ours);
    assert_eq!(
        t.conversations()
            .update_executor(c.id, Executor::Agent)
            .await
            .unwrap(),
        2
    );
    assert_eq!(
        t.conversations()
            .update_executor(c.id, Executor::Agent)
            .await
            .unwrap(),
        3
    );
    t.conversations()
        .update_state(c.id, ConvState::Theirs, Some(FIXED_NOW))
        .await
        .unwrap();
    assert_eq!(
        t.conversations()
            .lock(c.id)
            .await
            .unwrap()
            .unwrap()
            .last_outbound_at,
        Some(FIXED_NOW)
    );
    assert_eq!(
        t.conversations().list(Some(p.id), 10).await.unwrap().len(),
        1
    );
    let m = f.message(c.id);
    assert_eq!(
        t.messages().insert_if_new(m.clone()).await.unwrap(),
        Some(m.id)
    );
    let mut replay = m.clone();
    replay.id = MessageId::new_v7();
    assert_eq!(t.messages().insert_if_new(replay).await.unwrap(), None);
    for _ in 0..2 {
        let mut local = m.clone();
        local.id = MessageId::new_v7();
        local.external_id = None;
        assert!(t.messages().insert_if_new(local).await.unwrap().is_some());
    }
    t.messages()
        .set_status(
            m.id,
            MsgStatus::Refused {
                reason: "fence".into(),
            },
            None,
            Some(12),
        )
        .await
        .unwrap();
    let rows = t.messages().list(c.id, 10).await.unwrap();
    assert_eq!(rows.len(), 3);
    let stored = rows.iter().find(|r| r.id == m.id).unwrap();
    assert_eq!(stored.cost_minor, Some(12));
    assert_eq!(
        stored.status,
        MsgStatus::Refused {
            reason: "fence".into()
        }
    );
    assert_eq!(stored.external_id, m.external_id);
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.other).await.unwrap();
    assert!(t.conversations().get(c.id).await.unwrap().is_none());
    assert!(t.messages().list(c.id, 10).await.unwrap().is_empty());
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let mut collision = m;
    collision.external_id = None;
    assert_eq!(
        t.messages()
            .insert_if_new(collision)
            .await
            .unwrap_err()
            .code,
        ErrorCode::Conflict
    );
}

/// A customer's turn waits from its first message until the first answer that went out; a turn
/// that began outside the time, and a message that never left, count for nothing.
pub async fn reply_waits(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let p = f.insert_person("Waiting").await;
    let (one, two) = (f.capability().await, f.capability().await);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let mut talks = Vec::new();
    for cap in [one, two] {
        let c = t
            .conversations()
            .upsert_on_inbound(f.conversation(p.id, cap))
            .await
            .unwrap();
        talks.push(c.id);
    }
    let says = |talk: usize, minute: i64, ours: Option<MsgStatus>| {
        let mut m = f.message(talks[talk]);
        m.external_id = None;
        m.at = FIXED_NOW + Duration::minutes(minute);
        if let Some(status) = ours {
            m.direction = Direction::Outbound;
            m.author = Author::Human(f.user);
            m.status = status;
        }
        m
    };
    for m in [
        says(0, -60, None),
        says(0, -50, Some(MsgStatus::Sent)),
        says(0, 0, None),
        says(0, 5, None),
        says(
            0,
            7,
            Some(MsgStatus::Refused {
                reason: "no".into(),
            }),
        ),
        says(0, 30, Some(MsgStatus::Delivered)),
        says(0, 40, None),
        says(1, 10, None),
        says(1, 25, Some(MsgStatus::Sent)),
        says(1, 26, Some(MsgStatus::Sent)),
    ] {
        assert!(t.messages().insert_if_new(m).await.unwrap().is_some());
    }
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.messages()
            .reply_waits(FIXED_NOW, FIXED_NOW + Duration::hours(1))
            .await
            .unwrap(),
        [Some(30), Some(15), None]
    );
    let mut t = f.uow.tenant(f.other).await.unwrap();
    assert!(
        t.messages()
            .reply_waits(FIXED_NOW, FIXED_NOW + Duration::hours(1))
            .await
            .unwrap()
            .is_empty()
    );
}

/// Domain creation proofs preserve exact initial state, scope and uniqueness on both adapters.
pub async fn initial_journey_is_scoped_and_immutable(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let person = f.insert_person("Initial journey").await;
    let initial = begin_journey(
        JourneyId::new_v7(),
        f.ws,
        person.id,
        Source::Repeat,
        FIXED_NOW,
    );
    let expected = initial.journey().clone();
    let mut forged_copy = expected.clone();
    forged_copy.status = JourneyStatus::Won;
    forged_copy.closed_at = Some(FIXED_NOW);
    forged_copy.unreachable_attempts = 7;
    assert_ne!(&forged_copy, initial.journey());
    let mut r = f.uow.tenant(f.ws).await.unwrap();
    r.journeys().insert_initial(initial.clone()).await.unwrap();
    assert_eq!(
        r.journeys().get(expected.id).await.unwrap(),
        Some(expected.clone())
    );
    assert_eq!(r.journeys().reducer_revision(expected.id).await.unwrap(), 0);
    assert!(
        r.journeys()
            .events(expected.id, 10)
            .await
            .unwrap()
            .is_empty()
    );
    r.commit().await.unwrap();
    let mut r = f.uow.tenant(f.other).await.unwrap();
    assert!(r.journeys().get(expected.id).await.unwrap().is_none());
    assert_eq!(
        r.journeys()
            .insert_initial(initial.clone())
            .await
            .unwrap_err()
            .code,
        ErrorCode::Internal
    );
    drop(r);
    let mut r = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        r.journeys().insert_initial(initial).await.unwrap_err().code,
        ErrorCode::Conflict
    );
    drop(r);
    let mut r = f.uow.tenant(f.other).await.unwrap();
    let foreign_person = begin_journey(
        JourneyId::new_v7(),
        f.other,
        person.id,
        Source::Import,
        FIXED_NOW,
    );
    assert_eq!(
        r.journeys()
            .insert_initial(foreign_person)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    drop(r);
    let mut r = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(r.journeys().get(expected.id).await.unwrap(), Some(expected));
}

pub async fn reducer_patch_and_event_are_atomic(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let p = f.insert_person("Journey").await;
    let j = f.journey(p.id);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    f.insert_journey(t.as_mut(), &j).await.unwrap();
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        f.insert_journey(t.as_mut(), &f.journey(p.id))
            .await
            .unwrap_err()
            .code,
        ErrorCode::Conflict
    );
    drop(t);
    for i in 0..3 {
        let mut t = f.uow.tenant(f.ws).await.unwrap();
        let current = t.journeys().lock(j.id).await.unwrap().unwrap();
        let e = f.event(
            j.id,
            &format!("call-{i}"),
            JourneyEventKind::CallMade { connected: false },
        );
        let transition = reduce(&current, &e, &ReducePolicy::default()).unwrap();
        t.journeys()
            .apply_transition(j.id, transition, e)
            .await
            .unwrap();
        t.commit().await.unwrap();
    }
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let current = t.journeys().get(j.id).await.unwrap().unwrap();
    assert_eq!(current.status, JourneyStatus::Unreachable);
    assert_eq!(current.unreachable_attempts, 3);
    let lost = f.event(
        j.id,
        "lost",
        JourneyEventKind::Lost {
            reason_key: "fiyat".into(),
        },
    );
    let transition = reduce(&current, &lost, &ReducePolicy::default()).unwrap();
    t.journeys()
        .apply_transition(j.id, transition, lost.clone())
        .await
        .unwrap();
    assert!(t.journeys().open_for(p.id).await.unwrap().is_none());
    let mut current = t.journeys().latest_for(p.id).await.unwrap().unwrap();
    assert_eq!(current.lost_reason.as_ref().unwrap().reason_label, "Price");
    assert!(current.closed_at.is_some());
    current.reduce_input = ReduceInput::new([], true).unwrap();
    let reopen = f.event(j.id, "reopen", JourneyEventKind::Reopened);
    let transition = reduce(&current, &reopen, &ReducePolicy::default()).unwrap();
    t.journeys()
        .apply_transition(j.id, transition, reopen)
        .await
        .unwrap();
    let reopened = t.journeys().get(j.id).await.unwrap().unwrap();
    assert_eq!(reopened.status, JourneyStatus::Contacted);
    assert_eq!(reopened.unreachable_attempts, 0);
    assert!(reopened.closed_at.is_none() && reopened.lost_reason.is_none());
    assert_eq!(t.journeys().events(j.id, 500).await.unwrap().len(), 5);
    t.commit().await.unwrap();
    // Existing event key cannot produce another patch, even if the candidate event would win.
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let current = t.journeys().lock(j.id).await.unwrap().unwrap();
    let e = f.event(
        j.id,
        "reopen",
        JourneyEventKind::Won {
            product: "Product".into(),
            amount_minor: 1,
            currency: "TRY".into(),
        },
    );
    let transition = reduce(&current, &e, &ReducePolicy::default()).unwrap();
    assert_eq!(
        t.journeys()
            .apply_transition(j.id, transition, e)
            .await
            .unwrap_err()
            .code,
        ErrorCode::Conflict
    );
    drop(t);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(t.journeys().get(j.id).await.unwrap().unwrap(), reopened);
    assert_eq!(t.journeys().events(j.id, 500).await.unwrap().len(), 5);
    let mut t = f.uow.tenant(f.other).await.unwrap();
    assert!(t.journeys().get(j.id).await.unwrap().is_none());
    assert!(t.journeys().events(j.id, 500).await.unwrap().is_empty());
}

pub async fn tasks_notes_merges_and_outbox(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let p = f.insert_person("Keeper").await;
    let q = f.insert_person("Merged").await;
    let cap = f.capability().await;
    let j = f.journey(p.id);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    f.insert_journey(t.as_mut(), &j).await.unwrap();
    let c = t
        .conversations()
        .upsert_on_inbound(f.conversation(p.id, cap))
        .await
        .unwrap();
    let m = f.message(c.id);
    t.messages().insert_if_new(m.clone()).await.unwrap();
    let mut task = Task {
        id: TaskId::new_v7(),
        workspace_id: f.ws,
        journey_id: j.id,
        title: "Call".into(),
        due_at: FIXED_NOW,
        assignee: Some(f.user),
        status: TaskStatus::Open,
    };
    t.tasks().insert(task.clone()).await.unwrap();
    assert_eq!(t.tasks().list(j.id).await.unwrap(), vec![task.clone()]);
    t.tasks()
        .set_status(task.id, TaskStatus::Done)
        .await
        .unwrap();
    task.status = TaskStatus::Done;
    assert_eq!(t.tasks().list(j.id).await.unwrap(), vec![task]);
    let note = Note {
        id: NoteId::new_v7(),
        workspace_id: f.ws,
        journey_id: j.id,
        author: EventSource::Human(f.user),
        text: "Note".into(),
        at: FIXED_NOW,
    };
    t.notes().insert(note.clone()).await.unwrap();
    assert_eq!(t.notes().list(j.id).await.unwrap(), vec![note]);
    let mut merge = MergeRow {
        id: MergeId::new_v7(),
        workspace_id: f.ws,
        source_id: q.id,
        target_id: p.id,
        decision: MergeDecision::Auto {
            keep: p.id,
            merge: q.id,
        },
        conflicts: vec![],
        status: "applied".into(),
        moved_snapshot: json!({"identity_ids":[]}),
        at: FIXED_NOW,
        applied_by: Some(f.user),
        undone_at: None,
    };
    t.merges().insert(merge.clone()).await.unwrap();
    assert_eq!(
        t.merges().lock(merge.id).await.unwrap(),
        Some(merge.clone())
    );
    assert_eq!(t.merges().list(p.id).await.unwrap(), vec![merge.clone()]);
    t.merges().mark_undone(merge.id, FIXED_NOW).await.unwrap();
    merge.status = "undone".into();
    merge.undone_at = Some(FIXED_NOW);
    assert_eq!(t.merges().get(merge.id).await.unwrap(), Some(merge.clone()));
    let mut out = OutboxRow {
        id: Uuid::now_v7(),
        workspace_id: f.ws,
        conversation_id: c.id,
        message_id: m.id,
        capability_id: cap,
        intent: json!({"text":"hello"}),
        expected_generation: 0,
        fence_snapshot: None,
        conversation_merged: false,
        state: "queued".into(),
        attempts: 0,
        last_error: None,
        created_at: FIXED_NOW,
        updated_at: FIXED_NOW,
    };
    t.outbox().insert(out.clone()).await.unwrap();
    assert_eq!(t.outbox().lock(out.id).await.unwrap(), Some(out.clone()));
    assert_eq!(
        t.outbox()
            .list_pending("queued", FIXED_NOW + Duration::seconds(1), 10)
            .await
            .unwrap(),
        vec![out.clone()]
    );
    out.state = "unknown".into();
    out.attempts = 1;
    out.last_error = Some("uncertain".into());
    out.fence_snapshot = Some(json!({"generation":0}));
    t.outbox().update(out.clone()).await.unwrap();
    assert_eq!(t.outbox().get(out.id).await.unwrap(), Some(out.clone()));
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.other).await.unwrap();
    assert!(t.tasks().list(j.id).await.unwrap().is_empty());
    assert!(t.notes().list(j.id).await.unwrap().is_empty());
    assert!(t.merges().get(merge.id).await.unwrap().is_none());
    assert!(t.outbox().get(out.id).await.unwrap().is_none());
}

pub async fn lost_defaults_existing_and_new_workspaces(uow: Arc<dyn UnitOfWork>) {
    // Use the actual registration use case: initialization must not depend on first inbox use.
    let deps = deps(uow.clone());
    let registered = auth::register(
        &deps,
        RegisterInput {
            email: "register@example.test".into(),
            password: "correct horse battery".into(),
            display_name: "Owner".into(),
            workspace_name: "New workspace".into(),
        },
    )
    .await
    .unwrap();
    let ws = registered.me.current_workspace.unwrap();
    let mut t = uow.tenant(ws).await.unwrap();
    let rows = t.lost_reasons().list().await.unwrap();
    assert_eq!(rows.len(), 6);
    assert!(rows.iter().all(|r| r.active && r.seeded));
    for (key, label) in LOST_REASON_DEFAULTS {
        assert!(rows.iter().any(|r| r.key == *key && r.label == *label));
    }
    for role in [SystemRole::Owner, SystemRole::Manager, SystemRole::Rep] {
        let stored = t.roles().find_by_key(role.key()).await.unwrap().unwrap();
        assert_eq!(stored.permissions, role.permissions());
        assert!(stored.permissions.contains(&Permission::InboxWork));
        assert_eq!(
            stored.permissions.contains(&Permission::InboxManage),
            role != SystemRole::Rep
        );
    }
    let mut edited = rows[0].clone();
    edited.label = "Edited".into();
    edited.active = false;
    t.lost_reasons().set(edited.clone()).await.unwrap();
    t.lost_reasons().initialize().await.unwrap();
    assert!(t.lost_reasons().list().await.unwrap().contains(&edited));
    t.commit().await.unwrap();
}

/// User references have the same NOT_FOUND contract as tenancy repositories.
pub async fn missing_user_references_are_not_found(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let p = f.insert_person("Person").await;
    let q = f.insert_person("Other").await;
    let mut bad = f.journey(p.id);
    bad.owner = Some(UserId::new_v7());
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        f.insert_journey(t.as_mut(), &bad).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    drop(t);
    let j = f.journey(p.id);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    f.insert_journey(t.as_mut(), &j).await.unwrap();
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.tasks()
            .insert(Task {
                id: TaskId::new_v7(),
                workspace_id: f.ws,
                journey_id: j.id,
                title: "Call".into(),
                due_at: FIXED_NOW,
                assignee: Some(UserId::new_v7()),
                status: TaskStatus::Open
            })
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    drop(t);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.merges()
            .insert(MergeRow {
                id: MergeId::new_v7(),
                workspace_id: f.ws,
                source_id: q.id,
                target_id: p.id,
                decision: MergeDecision::Auto {
                    keep: p.id,
                    merge: q.id
                },
                conflicts: vec![],
                status: "applied".into(),
                moved_snapshot: json!({}),
                at: FIXED_NOW,
                applied_by: Some(UserId::new_v7()),
                undone_at: None
            })
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
}

/// The inbound upsert's conflict target is the person/capability pair; a proposed id only
/// identifies a newly inserted row, never replaces the id of an existing conversation.
pub async fn conversation_upsert_uses_the_natural_key(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let p = f.insert_person("One").await;
    let q = f.insert_person("Two").await;
    let cap = f.capability().await;
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let a = t
        .conversations()
        .upsert_on_inbound(f.conversation(p.id, cap))
        .await
        .unwrap();
    let b = t
        .conversations()
        .upsert_on_inbound(f.conversation(q.id, cap))
        .await
        .unwrap();
    let candidate = Conversation {
        created_at: FIXED_NOW,
        updated_at: FIXED_NOW,
        id: b.id,
        ..f.conversation(p.id, cap)
    };
    assert_eq!(
        t.conversations()
            .upsert_on_inbound(candidate)
            .await
            .unwrap()
            .id,
        a.id
    );
    t.commit().await.unwrap();
}

/// External-id lookup is tenant/account scoped; echo candidates preserve our outbound row.
pub async fn message_receipt_lookup_and_echo_binding(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let p = f.insert_person("Receipt").await;
    let cap = f.capability().await;
    let other_cap = f.capability().await;
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let c = t
        .conversations()
        .upsert_on_inbound(f.conversation(p.id, cap))
        .await
        .unwrap();
    let other = t
        .conversations()
        .upsert_on_inbound(f.conversation(p.id, other_cap))
        .await
        .unwrap();
    let mut m = f.message(c.id);
    m.direction = Direction::Outbound;
    m.author = Author::Human(f.user);
    m.status = MsgStatus::Sent;
    t.messages().insert_if_new(m.clone()).await.unwrap();
    let mut different_account = m.clone();
    different_account.id = MessageId::new_v7();
    different_account.conversation_id = other.id;
    t.messages()
        .insert_if_new(different_account.clone())
        .await
        .unwrap();
    assert_eq!(
        t.messages()
            .find_by_external_id(cap, "provider-1")
            .await
            .unwrap(),
        Some(m.clone())
    );
    assert_eq!(
        t.messages()
            .find_by_external_id(other_cap, "provider-1")
            .await
            .unwrap(),
        Some(different_account)
    );
    assert!(
        t.messages()
            .find_by_external_id(cap, "missing")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        t.messages()
            .find_by_external_id(CapabilityId::new_v7(), "provider-1")
            .await
            .unwrap()
            .is_none()
    );

    let mut pending = m.clone();
    pending.id = MessageId::new_v7();
    pending.external_id = None;
    pending.status = MsgStatus::Queued;
    t.messages().insert_if_new(pending.clone()).await.unwrap();
    let mut row = OutboxRow {
        id: Uuid::now_v7(),
        workspace_id: f.ws,
        conversation_id: c.id,
        message_id: pending.id,
        capability_id: cap,
        intent: json!({}),
        expected_generation: 0,
        fence_snapshot: None,
        conversation_merged: false,
        state: "queued".into(),
        attempts: 0,
        last_error: None,
        created_at: FIXED_NOW,
        updated_at: FIXED_NOW,
    };
    t.outbox().insert(row.clone()).await.unwrap();
    assert!(
        t.messages()
            .echo_candidates(c.id, &m.body, FIXED_NOW, false)
            .await
            .unwrap()
            .is_empty()
    );
    for state in ["sending", "sent"] {
        row.state = state.into();
        row.fence_snapshot = None;
        t.outbox().update(row.clone()).await.unwrap();
        assert!(
            t.messages()
                .echo_candidates(c.id, &m.body, FIXED_NOW, false)
                .await
                .unwrap()
                .is_empty()
        );
        // A manual echo arrived while our reply was only queued; send started later.
        row.fence_snapshot = Some(
            json!({"send_at": (FIXED_NOW + Duration::seconds(1)).unix_timestamp_nanos().to_string()}),
        );
        t.outbox().update(row.clone()).await.unwrap();
        assert!(
            t.messages()
                .echo_candidates(c.id, &m.body, FIXED_NOW, false)
                .await
                .unwrap()
                .is_empty()
        );
        row.fence_snapshot = Some(json!({"send_at": FIXED_NOW.unix_timestamp_nanos().to_string()}));
        t.outbox().update(row.clone()).await.unwrap();
        assert_eq!(
            t.messages()
                .echo_candidates(c.id, &m.body, FIXED_NOW, false)
                .await
                .unwrap(),
            vec![pending.clone()]
        );
        assert!(
            t.messages()
                .echo_candidates(other.id, &m.body, FIXED_NOW, false)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            t.messages()
                .echo_candidates(c.id, "different text", FIXED_NOW, false)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            t.messages()
                .echo_candidates(c.id, &m.body, FIXED_NOW - Duration::seconds(1), false)
                .await
                .unwrap()
                .is_empty()
        );
    }
    assert!(
        t.messages()
            .echo_candidates(c.id, &m.body, FIXED_NOW + Duration::minutes(6), false)
            .await
            .unwrap()
            .is_empty()
    );
    for state in ["unknown", "failed", "refused"] {
        row.state = state.into();
        t.outbox().update(row.clone()).await.unwrap();
        assert!(
            t.messages()
                .echo_candidates(c.id, &m.body, FIXED_NOW, false)
                .await
                .unwrap()
                .is_empty()
        );
    }
    // A public reply whose outcome is unknown is a candidate when asked for (its own comment
    // settles it); a failed or refused one never is.
    row.state = "unknown".into();
    t.outbox().update(row.clone()).await.unwrap();
    assert_eq!(
        t.messages()
            .echo_candidates(c.id, &m.body, FIXED_NOW, true)
            .await
            .unwrap(),
        vec![pending.clone()]
    );
    for state in ["failed", "refused"] {
        row.state = state.into();
        t.outbox().update(row.clone()).await.unwrap();
        assert!(
            t.messages()
                .echo_candidates(c.id, &m.body, FIXED_NOW, true)
                .await
                .unwrap()
                .is_empty()
        );
    }
    row.state = "sending".into();
    t.outbox().update(row.clone()).await.unwrap();
    let mut second = pending.clone();
    second.id = MessageId::new_v7();
    t.messages().insert_if_new(second.clone()).await.unwrap();
    let mut second_outbox = row.clone();
    second_outbox.id = Uuid::now_v7();
    second_outbox.message_id = second.id;
    t.outbox().insert(second_outbox.clone()).await.unwrap();
    assert_eq!(
        t.messages()
            .echo_candidates(c.id, &m.body, FIXED_NOW, false)
            .await
            .unwrap()
            .len(),
        2
    );
    second_outbox.state = "failed".into();
    t.outbox().update(second_outbox).await.unwrap();
    // Receipt may finalize after the echo arrived but before it is consumed.
    row.state = "sent".into();
    row.updated_at = FIXED_NOW + Duration::seconds(1);
    t.outbox().update(row).await.unwrap();
    assert_eq!(
        t.messages()
            .echo_candidates(c.id, &m.body, FIXED_NOW, false)
            .await
            .unwrap(),
        vec![pending.clone()]
    );
    // Echo binds the id; the later receipt repeats the same id and adds status/cost.
    t.messages()
        .set_status(pending.id, MsgStatus::Queued, Some("echo-id".into()), None)
        .await
        .unwrap();
    t.messages()
        .set_status(pending.id, MsgStatus::Sent, Some("echo-id".into()), Some(4))
        .await
        .unwrap();
    let sent = t
        .messages()
        .find_by_external_id(cap, "echo-id")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(sent.id, pending.id);
    assert_eq!(sent.author, pending.author);
    assert_eq!(sent.cost_minor, Some(4));
    assert!(
        t.messages()
            .echo_candidates(c.id, &m.body, FIXED_NOW, false)
            .await
            .unwrap()
            .is_empty()
    );
    t.commit().await.unwrap();
    let mut other = f.uow.tenant(f.other).await.unwrap();
    assert!(
        other
            .messages()
            .find_by_external_id(cap, "provider-1")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        other
            .messages()
            .echo_candidates(c.id, &m.body, FIXED_NOW, false)
            .await
            .unwrap()
            .is_empty()
    );
}

pub async fn call_events_are_scoped_bounded_ordered_and_uncapped(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let until = FIXED_NOW + Duration::seconds(1);
    let mut expected = Vec::new();
    for (ws, provider, kind, unique_id, at, count) in [
        (
            f.ws,
            Provider::Netgsm,
            EventKind::CallEvent,
            "target",
            FIXED_NOW,
            105,
        ),
        (
            f.ws,
            Provider::Netgsm,
            EventKind::CallEvent,
            "target",
            until,
            2,
        ),
        (
            f.ws,
            Provider::Netgsm,
            EventKind::CallEvent,
            "target",
            until + Duration::microseconds(1),
            1,
        ),
        (
            f.ws,
            Provider::Netgsm,
            EventKind::CallEvent,
            "unrelated",
            FIXED_NOW,
            1,
        ),
        (
            f.ws,
            Provider::Meta,
            EventKind::CallEvent,
            "target",
            FIXED_NOW,
            1,
        ),
        (
            f.ws,
            Provider::Netgsm,
            EventKind::Message,
            "target",
            FIXED_NOW,
            1,
        ),
        (
            f.other,
            Provider::Netgsm,
            EventKind::CallEvent,
            "target",
            FIXED_NOW,
            1,
        ),
    ] {
        let mut r = uow.tenant(ws).await.unwrap();
        for n in 0..count {
            let event = InboundEvent {
                id: InboundEventId::new_v7(),
                workspace_id: ws,
                capability_id: None,
                provider,
                kind: kind.clone(),
                external_id: Uuid::now_v7().to_string(),
                payload: json!({"unique_id": unique_id, "scenario":"answer"}),
                received_at: at,
                processed_at: (n % 2 == 0).then_some(until),
            };
            if count > 1 {
                expected.push(event.clone());
            }
            r.inbound_events().insert_if_new(event, None).await.unwrap();
        }
        r.commit().await.unwrap();
    }
    expected.sort_by_key(|e| (e.received_at, e.id));
    let mut r = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        r.inbound_events()
            .call_events("target", until)
            .await
            .unwrap(),
        expected
    );
    // The derived lookup key must not interfere with append-only processing metadata updates.
    let pending = expected
        .iter_mut()
        .find(|e| e.processed_at.is_none())
        .unwrap();
    assert!(
        r.inbound_events()
            .mark_processed(pending.id, until)
            .await
            .unwrap()
    );
    pending.processed_at = Some(until);
    assert_eq!(
        r.inbound_events()
            .call_events("target", until)
            .await
            .unwrap(),
        expected
    );
    assert!(
        r.inbound_events()
            .call_events("missing", until)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        r.inbound_events()
            .call_events("target", FIXED_NOW - Duration::microseconds(1))
            .await
            .unwrap()
            .is_empty()
    );
}

pub async fn mail_subject_is_the_newest_received_mail_of_the_capability(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let (mailbox, other) = (f.capability().await, f.capability().await);
    let later = FIXED_NOW + Duration::seconds(1);
    let mut r = uow.tenant(f.ws).await.unwrap();
    for (n, (capability, kind, message_id, subject, at)) in [
        (
            mailbox,
            EventKind::Message,
            "<a@example.com>",
            json!("Old"),
            FIXED_NOW,
        ),
        (
            mailbox,
            EventKind::Message,
            "<a@example.com>",
            json!("Help"),
            later,
        ),
        (
            mailbox,
            EventKind::Status,
            "<b@example.com>",
            json!("Sent copy"),
            FIXED_NOW,
        ),
        (
            other,
            EventKind::Message,
            "<c@example.com>",
            json!("Elsewhere"),
            FIXED_NOW,
        ),
        (
            mailbox,
            EventKind::Message,
            "<d@example.com>",
            serde_json::Value::Null,
            FIXED_NOW,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let event = InboundEvent {
            id: InboundEventId::new_v7(),
            workspace_id: f.ws,
            capability_id: Some(capability),
            provider: Provider::Mail,
            kind,
            external_id: format!("imap:account:INBOX:1:{n}"),
            payload: json!({"from":"ada@example.com", "message_id":message_id, "subject":subject}),
            received_at: at,
            processed_at: None,
        };
        r.inbound_events().insert_if_new(event, None).await.unwrap();
    }
    r.commit().await.unwrap();
    let mut r = uow.tenant(f.ws).await.unwrap();
    let events = r.inbound_events();
    assert_eq!(
        events
            .mail_subject(mailbox, "<a@example.com>")
            .await
            .unwrap()
            .as_deref(),
        Some("Help")
    );
    // A sent copy is not received mail, another capability's mail is not this one's, and a
    // mail without a subject or an unknown Message-ID has none.
    for id in [
        "<b@example.com>",
        "<c@example.com>",
        "<d@example.com>",
        "<z@example.com>",
    ] {
        assert_eq!(
            events.mail_subject(mailbox, id).await.unwrap(),
            None,
            "{id}"
        );
    }
    assert_eq!(
        events
            .mail_subject(other, "<c@example.com>")
            .await
            .unwrap()
            .as_deref(),
        Some("Elsewhere")
    );
    // The sent folder's copy of an email, and a report that one failed.
    for (external_id, status) in [("sent", "sent"), ("bounce", "failed")] {
        let event = InboundEvent {
            id: InboundEventId::new_v7(),
            workspace_id: f.ws,
            capability_id: Some(mailbox),
            provider: Provider::Mail,
            kind: EventKind::Status,
            external_id: external_id.into(),
            payload: json!({"message_id": "<s@example.com>", "status": status}),
            received_at: FIXED_NOW,
            processed_at: None,
        };
        events.insert_if_new(event, None).await.unwrap();
    }
    let sent = events
        .mail_events(mailbox, &["<s@example.com>".to_owned()])
        .await
        .unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].external_id, "sent");
    // The emails themselves: by Message-ID or by the event's own id, newest first, only this
    // capability's mail.
    let asked: Vec<String> = [
        "<a@example.com>",
        "<b@example.com>",
        "<c@example.com>",
        "imap:account:INBOX:1:4",
    ]
    .map(str::to_owned)
    .to_vec();
    let found = events.mail_events(mailbox, &asked).await.unwrap();
    let ids: Vec<&str> = found.iter().map(|e| e.external_id.as_str()).collect();
    assert_eq!(ids.first(), Some(&"imap:account:INBOX:1:1"));
    assert_eq!(ids.len(), 3);
    assert!(ids.contains(&"imap:account:INBOX:1:0") && ids.contains(&"imap:account:INBOX:1:4"));
    assert!(events.mail_events(mailbox, &[]).await.unwrap().is_empty());
    let mut o = uow.tenant(f.other).await.unwrap();
    assert_eq!(
        o.inbound_events()
            .mail_subject(mailbox, "<a@example.com>")
            .await
            .unwrap(),
        None
    );
}

/// The number a WhatsApp customer's business-scoped user id came with: the newest stored
/// message of the capability whose contact carries both. A contact without a number, a status,
/// another user id, another capability and another workspace say nothing.
pub async fn whatsapp_number_is_the_newest_number_stored_with_the_user_id(
    uow: Arc<dyn UnitOfWork>,
) {
    const USER: &str = "TR.1000000000000000001";
    const OTHER: &str = "TR.1000000000000000002";
    let f = Fixture::new(uow.clone()).await;
    let (number, other) = (f.capability().await, f.capability().await);
    let at = |s: i64| FIXED_NOW + Duration::seconds(s);
    let mut r = uow.tenant(f.ws).await.unwrap();
    for (n, (capability, kind, contact, received)) in [
        (
            number,
            EventKind::Message,
            json!({"user_id":USER,"wa_id":"905551110001"}),
            at(0),
        ),
        (
            number,
            EventKind::Message,
            json!({"user_id":USER,"wa_id":"905551110002"}),
            at(1),
        ),
        (number, EventKind::Message, json!({"user_id":USER}), at(2)),
        (
            number,
            EventKind::Message,
            json!({"user_id":USER,"wa_id":""}),
            at(3),
        ),
        (
            number,
            EventKind::Status,
            json!({"user_id":USER,"wa_id":"905551110003"}),
            at(4),
        ),
        (
            other,
            EventKind::Message,
            json!({"user_id":OTHER,"wa_id":"905551110004"}),
            at(0),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let event = InboundEvent {
            id: InboundEventId::new_v7(),
            workspace_id: f.ws,
            capability_id: Some(capability),
            provider: Provider::Meta,
            kind,
            external_id: format!("wamid.TEST-NUMBER-{n}"),
            payload: json!({"message":{"id":format!("wamid.TEST-NUMBER-{n}")},"contact":contact}),
            received_at: received,
            processed_at: None,
        };
        r.inbound_events().insert_if_new(event, None).await.unwrap();
    }
    r.commit().await.unwrap();
    let mut r = uow.tenant(f.ws).await.unwrap();
    let events = r.inbound_events();
    assert_eq!(
        events
            .whatsapp_number(number, USER)
            .await
            .unwrap()
            .as_deref(),
        Some("905551110002")
    );
    assert_eq!(events.whatsapp_number(number, OTHER).await.unwrap(), None);
    assert_eq!(events.whatsapp_number(other, USER).await.unwrap(), None);
    assert_eq!(
        events
            .whatsapp_number(other, OTHER)
            .await
            .unwrap()
            .as_deref(),
        Some("905551110004")
    );
    drop(r);
    let mut o = uow.tenant(f.other).await.unwrap();
    assert_eq!(
        o.inbound_events()
            .whatsapp_number(number, USER)
            .await
            .unwrap(),
        None
    );
}

// ---------------------------------------------------------------------------------------------
// Failing consumption (inbox@2): the schedule, the give-up, the startup release and what is
// listed and counted as unprocessed
// ---------------------------------------------------------------------------------------------

const FAILING_CONSUMER: &str = "inbox@2";

/// Stores a `kind` event of `ws` on `cap`, named `name`, received at `received`.
async fn failing_event(
    uow: &Arc<dyn UnitOfWork>,
    ws: WorkspaceId,
    cap: Option<CapabilityId>,
    name: &str,
    kind: EventKind,
    received: OffsetDateTime,
) -> InboundEventId {
    let e = InboundEvent {
        id: InboundEventId::new_v7(),
        workspace_id: ws,
        capability_id: cap,
        provider: Provider::Meta,
        kind,
        external_id: format!("test-failing-{name}"),
        payload: json!({"message": {"id": format!("test-failing-{name}")}}),
        received_at: received,
        processed_at: None,
    };
    let mut r = uow.tenant(ws).await.unwrap();
    r.inbound_events()
        .insert_if_new(e.clone(), None)
        .await
        .unwrap();
    r.commit().await.unwrap();
    e.id
}

/// Records that `consumer` failed to consume `id` at `at`.
async fn fail_at(
    uow: &Arc<dyn UnitOfWork>,
    ws: WorkspaceId,
    consumer: &str,
    id: InboundEventId,
    at: OffsetDateTime,
) {
    let mut r = uow.tenant(ws).await.unwrap();
    r.consumption()
        .record_failure(consumer, id, at)
        .await
        .unwrap();
    r.commit().await.unwrap();
}

/// Claims `id` for `consumer` and records `outcome` at `at`.
async fn settle_at(
    uow: &Arc<dyn UnitOfWork>,
    ws: WorkspaceId,
    consumer: &str,
    id: InboundEventId,
    outcome: &str,
    at: OffsetDateTime,
) {
    let mut r = uow.tenant(ws).await.unwrap();
    assert!(r.consumption().try_claim(consumer, id).await.unwrap());
    r.consumption()
        .record(
            consumer,
            id,
            ConsumptionOutcome {
                consumed_at: at,
                outcome: outcome.into(),
            },
        )
        .await
        .unwrap();
    r.commit().await.unwrap();
}

/// What `consumer` gives up on in `ws` when it releases what is due at `at`, by event id.
async fn given_up_at(
    uow: &Arc<dyn UnitOfWork>,
    ws: WorkspaceId,
    consumer: &str,
    at: OffsetDateTime,
) -> Vec<Abandoned> {
    let mut r = uow.tenant(ws).await.unwrap();
    let mut gone = r
        .consumption()
        .release_due_deferrals(consumer, at)
        .await
        .unwrap();
    r.commit().await.unwrap();
    gone.sort_by_key(|a| a.event_id);
    gone
}

/// The events `consumer` lists in `ws` at `at`, once what is due then is released.
async fn listed_at(
    uow: &Arc<dyn UnitOfWork>,
    ws: WorkspaceId,
    consumer: &str,
    at: OffsetDateTime,
) -> Vec<InboundEventId> {
    given_up_at(uow, ws, consumer, at).await;
    let mut r = uow.tenant(ws).await.unwrap();
    let ids = r
        .inbound_events()
        .list_for_consumer(consumer, None, 100)
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.id)
        .collect();
    r.commit().await.unwrap();
    ids
}

/// `id`, failing since `at`, is due again exactly `wait` later: not listed a millisecond before,
/// listed then.
async fn due_after(
    uow: &Arc<dyn UnitOfWork>,
    ws: WorkspaceId,
    id: InboundEventId,
    at: OffsetDateTime,
    wait: Duration,
    what: &str,
) {
    let before = at + wait - Duration::milliseconds(1);
    assert!(
        !listed_at(uow, ws, FAILING_CONSUMER, before)
            .await
            .contains(&id),
        "{what}: listed before it is due"
    );
    assert!(
        listed_at(uow, ws, FAILING_CONSUMER, at + wait)
            .await
            .contains(&id),
        "{what}: not listed once due"
    );
}

/// A failing event is due again by its age when it failed, never by how often it failed: under
/// 15 minutes (`RECONCILE_MAX_AGE`, the late path's own bound) five seconds later whatever the
/// count, from 15 minutes on an eighth of its age, at most 15 minutes (`failure_due`). Not listed
/// for consumption before then, listed from then.
pub async fn failing_consumption_is_due_again_by_its_age(uow: Arc<dyn UnitOfWork>) {
    use jt_app::ports::reply_model::RECONCILE_MAX_AGE;
    let f = Fixture::new(uow.clone()).await;
    let cap = Some(f.capability().await);
    let t0 = FIXED_NOW;
    assert_eq!(RECONCILE_MAX_AGE, Duration::minutes(15));
    // (what, its age when it fails, how long after that it is due again)
    let schedule = [
        ("new", Duration::ZERO, Duration::seconds(5)),
        (
            "just under 15 minutes old",
            Duration::minutes(15) - Duration::seconds(1),
            Duration::seconds(5),
        ),
        (
            "15 minutes old",
            Duration::minutes(15),
            Duration::milliseconds(112_500),
        ),
        (
            "an hour old",
            Duration::hours(1),
            Duration::milliseconds(450_000),
        ),
        ("2 hours old", Duration::hours(2), Duration::minutes(15)),
        ("3 days old", Duration::days(3), Duration::minutes(15)),
    ];
    for (n, (what, age, wait)) in schedule.into_iter().enumerate() {
        assert_eq!(failure_due(t0, t0 - age), t0 + wait, "{what}");
        let id = failing_event(
            &uow,
            f.ws,
            cap,
            &format!("age-{n}"),
            EventKind::Message,
            t0 - age,
        )
        .await;
        fail_at(&uow, f.ws, FAILING_CONSUMER, id, t0).await;
        due_after(&uow, f.ws, id, t0, wait, what).await;
    }
    // Under 15 minutes: five seconds whatever the count, six failures in a row.
    let young = failing_event(&uow, f.ws, cap, "young", EventKind::Message, t0).await;
    let mut at = t0;
    for attempt in 1..=6 {
        fail_at(&uow, f.ws, FAILING_CONSUMER, young, at).await;
        let what = format!("failure {attempt}");
        due_after(&uow, f.ws, young, at, Duration::seconds(5), &what).await;
        at += Duration::seconds(5);
    }
    // The same event once 20 minutes old: by its age, whatever the count.
    let at = t0 + Duration::minutes(20);
    fail_at(&uow, f.ws, FAILING_CONSUMER, young, at).await;
    let wait = Duration::milliseconds(150_000);
    due_after(&uow, f.ws, young, at, wait, "failure 7").await;
}

/// A failing event is given up on once it was received more than seven days ago and has failed
/// three times: one already that old when it first fails is not given up on at its first or
/// second failure and is at its third; one failing since its receipt is given up on seven days
/// after it. A deferred event keeps its own rule (its age alone). Each is answered once, as
/// failing and as a customer message when it is one, and never touched or listed again; a
/// failure never touches a settled event.
pub async fn failing_consumption_is_given_up_after_a_week_and_three_failures(
    uow: Arc<dyn UnitOfWork>,
) {
    const C: &str = FAILING_CONSUMER;
    let f = Fixture::new(uow.clone()).await;
    let cap = Some(f.capability().await);
    let t0 = FIXED_NOW;
    let week_ago = t0 - Duration::days(8);
    let old = failing_event(&uow, f.ws, cap, "old", EventKind::Message, week_ago).await;
    let deferred = failing_event(&uow, f.ws, cap, "deferred", EventKind::Message, week_ago).await;
    let young = failing_event(&uow, f.ws, cap, "young", EventKind::Message, t0).await;
    let status = failing_event(&uow, f.ws, cap, "status", EventKind::Status, t0).await;
    let settled = failing_event(&uow, f.ws, cap, "settled", EventKind::Message, t0).await;
    settle_at(&uow, f.ws, C, settled, "consumed", t0).await;
    settle_at(&uow, f.ws, C, deferred, "deferred", t0).await;
    let gone = |event_id: InboundEventId, failing: bool, message: bool| Abandoned {
        event_id,
        failing,
        message,
    };
    let sorted = |mut v: Vec<Abandoned>| {
        v.sort_by_key(|a| a.event_id);
        v
    };
    // Older than a week at its first failure: tried again at its first and second failures,
    // given up on at its third. The deferred one goes at once, on its age alone.
    fail_at(&uow, f.ws, C, old, t0).await;
    assert_eq!(
        given_up_at(&uow, f.ws, C, t0 + Duration::seconds(1)).await,
        [gone(deferred, false, true)]
    );
    let second = t0 + Duration::minutes(15);
    fail_at(&uow, f.ws, C, old, second).await;
    assert!(
        given_up_at(&uow, f.ws, C, second + Duration::seconds(1))
            .await
            .is_empty()
    );
    let third = t0 + Duration::minutes(30);
    fail_at(&uow, f.ws, C, old, third).await;
    assert_eq!(
        given_up_at(&uow, f.ws, C, third + Duration::seconds(1)).await,
        [gone(old, true, true)]
    );
    // Failing since its receipt: given up on seven days after it, not before.
    let mut at = t0 + Duration::minutes(1);
    for _ in 0..3 {
        fail_at(&uow, f.ws, C, young, at).await;
        fail_at(&uow, f.ws, C, status, at).await;
        at += Duration::seconds(5);
    }
    let almost = t0 + Duration::days(7) - Duration::seconds(1);
    assert!(given_up_at(&uow, f.ws, C, almost).await.is_empty());
    // Both were due, so tried again: failing again.
    fail_at(&uow, f.ws, C, young, almost).await;
    fail_at(&uow, f.ws, C, status, almost).await;
    let week = t0 + Duration::days(7) + Duration::seconds(1);
    assert_eq!(
        given_up_at(&uow, f.ws, C, week).await,
        sorted(vec![gone(young, true, true), gone(status, true, false)])
    );
    // Once: never again, never touched by a failure, never listed; the settled one neither.
    assert!(
        given_up_at(&uow, f.ws, C, week + Duration::days(1))
            .await
            .is_empty()
    );
    for id in [young, old, settled] {
        fail_at(&uow, f.ws, C, id, week).await;
    }
    let listed = listed_at(&uow, f.ws, C, week + Duration::days(2)).await;
    for id in [young, old, deferred, status, settled] {
        assert!(!listed.contains(&id));
    }
    assert!(
        given_up_at(&uow, f.ws, C, week + Duration::days(2))
            .await
            .is_empty()
    );
}

/// One event of `inbox@2` in each outcome, and two failing elsewhere ([`unprocessed_fixture`]).
struct Unprocessed {
    f: Fixture,
    t0: OffsetDateTime,
    /// A customer message received a day before `t0`, failing since `t0` (due 15 minutes on).
    failing: InboundEventId,
    /// A status received a day (less a second) before `t0`, failing since `t0`.
    failing_status: InboundEventId,
    /// A customer message received at `t0`, failing since `t0` (due five seconds on).
    recent: InboundEventId,
    /// A customer message received eight days before `t0`, deferred, given up on at `t0`.
    abandoned: InboundEventId,
    /// Deferred at `t0`: due an hour on.
    deferred: InboundEventId,
    /// Deferred two hours before `t0`, so made due again (`retry_due`) at `t0`.
    retry_due: InboundEventId,
    consumed: InboundEventId,
    /// No consumption row.
    untouched: InboundEventId,
    /// Failing since `t0` for another consumer only (due 15 minutes on).
    other_consumer: InboundEventId,
    /// Failing since `t0` in the other workspace (due 15 minutes on).
    other_workspace: InboundEventId,
}

const OTHER_CONSUMER: &str = "test-other@1";

async fn unprocessed_fixture(uow: &Arc<dyn UnitOfWork>) -> Unprocessed {
    const C: &str = FAILING_CONSUMER;
    let f = Fixture::new(uow.clone()).await;
    let cap = Some(f.capability().await);
    let t0 = FIXED_NOW;
    let day_ago = t0 - Duration::days(1);
    let message = EventKind::Message;
    let ev = async |name: &str, kind: EventKind, received: OffsetDateTime| {
        failing_event(uow, f.ws, cap, name, kind, received).await
    };
    let abandoned = ev("abandoned", message.clone(), t0 - Duration::days(8)).await;
    let failing = ev("failing", message.clone(), day_ago).await;
    let failing_status = ev(
        "failing-status",
        EventKind::Status,
        day_ago + Duration::seconds(1),
    )
    .await;
    let other_consumer = ev("other-consumer", message.clone(), day_ago).await;
    let recent = ev("recent", message.clone(), t0).await;
    let deferred = ev("deferred", message.clone(), t0).await;
    let retry_due = ev("retry-due", message.clone(), t0).await;
    let consumed = ev("consumed", message.clone(), t0).await;
    let untouched = ev("untouched", message.clone(), t0).await;
    let other_workspace =
        failing_event(uow, f.other, None, "other-workspace", message, day_ago).await;
    settle_at(uow, f.ws, C, consumed, "consumed", t0).await;
    settle_at(uow, f.ws, C, deferred, "deferred", t0).await;
    let two_hours_ago = t0 - Duration::hours(2);
    settle_at(uow, f.ws, C, retry_due, "deferred", two_hours_ago).await;
    settle_at(uow, f.ws, C, abandoned, "deferred", two_hours_ago).await;
    let gone = given_up_at(uow, f.ws, C, t0).await;
    assert_eq!(gone.len(), 1);
    for id in [failing, failing_status, recent] {
        fail_at(uow, f.ws, C, id, t0).await;
    }
    fail_at(uow, f.ws, OTHER_CONSUMER, other_consumer, t0).await;
    fail_at(uow, f.other, C, other_workspace, t0).await;
    Unprocessed {
        f,
        t0,
        failing,
        failing_status,
        recent,
        abandoned,
        deferred,
        retry_due,
        consumed,
        untouched,
        other_consumer,
        other_workspace,
    }
}

/// The release a new process makes (`release_failures`) makes due exactly the failing events of
/// its consumer in its workspace: deferred, due-again, settled and abandoned ones, another
/// consumer's and another workspace's are left as they were.
pub async fn releasing_failures_touches_only_failing_events(uow: Arc<dyn UnitOfWork>) {
    const C: &str = FAILING_CONSUMER;
    let u = unprocessed_fixture(&uow).await;
    let (ws, now) = (u.f.ws, u.t0 + Duration::minutes(1));
    // Not due yet without the release.
    let listed = listed_at(&uow, ws, C, u.t0 + Duration::seconds(4)).await;
    for id in [u.failing, u.failing_status, u.recent] {
        assert!(!listed.contains(&id));
    }
    let mut r = uow.tenant(ws).await.unwrap();
    assert_eq!(r.consumption().release_failures(C, now).await.unwrap(), 3);
    r.commit().await.unwrap();
    let listed = listed_at(&uow, ws, C, now).await;
    for id in [
        u.failing,
        u.failing_status,
        u.recent,
        u.retry_due,
        u.untouched,
    ] {
        assert!(listed.contains(&id));
    }
    for id in [u.deferred, u.consumed, u.abandoned] {
        assert!(!listed.contains(&id));
    }
    // Another consumer's failure and another workspace's keep their own time.
    assert!(
        !listed_at(&uow, ws, OTHER_CONSUMER, now)
            .await
            .contains(&u.other_consumer)
    );
    assert!(
        !listed_at(&uow, u.f.other, C, now)
            .await
            .contains(&u.other_workspace)
    );
    // The deferred one keeps its own time too.
    assert!(
        listed_at(&uow, ws, C, u.t0 + Duration::hours(1))
            .await
            .contains(&u.deferred)
    );
}

/// The events `inbox@2` could not process are its failing and abandoned ones, in their own
/// workspace only: `events.list`'s `unprocessed` filter lists exactly those, in either order and
/// with the other filters, and `unprocessed_messages` counts the customer messages among them,
/// a failing one once received more than 15 minutes ago and an abandoned one for 48 hours.
pub async fn unprocessed_events_are_the_failing_and_abandoned(uow: Arc<dyn UnitOfWork>) {
    use jt_app::ports::{EventOrder, EventQuery};
    const C: &str = FAILING_CONSUMER;
    let u = unprocessed_fixture(&uow).await;
    let list = async |ws: WorkspaceId, query: EventQuery| {
        let mut r = uow.tenant(ws).await.unwrap();
        let ids: Vec<InboundEventId> = r
            .inbound_events()
            .list(query)
            .await
            .unwrap()
            .into_iter()
            .map(|e| e.id)
            .collect();
        r.commit().await.unwrap();
        ids
    };
    let query = |order: EventOrder| EventQuery {
        pending_only: false,
        unprocessed: true,
        provider: None,
        kind: None,
        order,
        limit: 50,
    };
    let oldest = query(EventOrder::OldestFirst { after: None });
    let newest = query(EventOrder::NewestFirst { before: None });
    let expected = [u.abandoned, u.failing, u.failing_status, u.recent];
    assert_eq!(list(u.f.ws, oldest.clone()).await, expected);
    let mut reversed = expected;
    reversed.reverse();
    assert_eq!(list(u.f.ws, newest).await, reversed);
    assert_eq!(
        list(
            u.f.ws,
            EventQuery {
                kind: Some(EventKind::Status),
                pending_only: true,
                ..oldest.clone()
            }
        )
        .await,
        [u.failing_status]
    );
    assert!(
        list(
            u.f.ws,
            EventQuery {
                provider: Some(Provider::Netgsm),
                ..oldest.clone()
            }
        )
        .await
        .is_empty()
    );
    assert_eq!(list(u.f.other, oldest).await, [u.other_workspace]);
    // Counted: customer messages only, the recent one from 15 minutes after its receipt, the
    // abandoned one for 48 hours after it was given up on.
    let count = async |ws: WorkspaceId, now: OffsetDateTime| {
        let mut r = uow.tenant(ws).await.unwrap();
        r.consumption().unprocessed_messages(C, now).await.unwrap()
    };
    let t0 = u.t0;
    assert_eq!(count(u.f.ws, t0 + Duration::minutes(15)).await, 2);
    assert_eq!(count(u.f.ws, t0 + Duration::minutes(16)).await, 3);
    assert_eq!(count(u.f.ws, t0 + Duration::hours(48)).await, 2);
    assert_eq!(count(u.f.other, t0 + Duration::minutes(16)).await, 1);
}

// ---------------------------------------------------------------------------------------------
// Public items, subjects and cursors (migration 0019)
// ---------------------------------------------------------------------------------------------

impl Fixture {
    /// A capability of `kind_key` on the made-up provider account `external_id`.
    pub async fn account(&self, kind_key: &str, external_id: &str) -> CapabilityId {
        let c = Capability::new(
            CapabilityId::new_v7(),
            self.ws,
            NewCapability {
                kind_key: kind_key.into(),
                name: kind_key.into(),
                external_id: Some(external_id.into()),
                ..NewCapability::default()
            },
            FIXED_NOW,
        )
        .unwrap();
        let mut t = self.uow.tenant(self.ws).await.unwrap();
        t.capabilities().insert(c.clone(), None).await.unwrap();
        t.commit().await.unwrap();
        c.id
    }
    /// `p`'s conversation on the public surface `cap`, of that capability's kind, stored.
    pub async fn public_conversation(&self, p: PersonId, cap: CapabilityId) -> Conversation {
        let mut t = self.uow.tenant(self.ws).await.unwrap();
        let mut c = self.conversation(p, cap);
        c.kind_key = t
            .capabilities()
            .find(cap)
            .await
            .unwrap()
            .expect("the capability is stored")
            .kind_key;
        let c = t.conversations().upsert_on_inbound(c).await.unwrap();
        t.commit().await.unwrap();
        c
    }
    /// An inbound comment message of `c`, `minutes` after [`FIXED_NOW`], stored.
    pub async fn comment_message(
        &self,
        c: ConversationId,
        external_id: &str,
        minutes: i64,
    ) -> MessageId {
        let mut m = self.message(c);
        m.external_id = Some(format!("comment:{external_id}"));
        m.at = FIXED_NOW + Duration::minutes(minutes);
        let mut t = self.uow.tenant(self.ws).await.unwrap();
        t.messages().insert_if_new(m.clone()).await.unwrap();
        t.commit().await.unwrap();
        m.id
    }
    /// An owed, top-level comment `external_id` of `c` with its message, written `minutes` after
    /// [`FIXED_NOW`] (not stored).
    pub fn public_item(
        &self,
        c: &Conversation,
        message_id: MessageId,
        external_id: &str,
        minutes: i64,
    ) -> PublicItem {
        let at = FIXED_NOW + Duration::minutes(minutes);
        PublicItem {
            id: PublicItemId::new_v7(),
            workspace_id: self.ws,
            capability_id: c.capability_id,
            conversation_id: c.id,
            message_id,
            subject_id: None,
            kind: PublicKind::Comment,
            external_id: external_id.into(),
            parent_external_id: None,
            root_external_id: external_id.into(),
            created_at: at,
            taken_at: None,
            deadline: None,
            private_reply_until: Some(at + Duration::days(7)),
            answer: AnswerState::Awaiting,
            moderation: Moderation::Visible,
            private_reply_message_id: None,
            live: false,
            agent_answers: 0,
            label: None,
            topic: None,
            checked_at: None,
            updated_at: at,
        }
    }
    /// An outbound message of `c` and its outbox row in `state`, a public-item intent of
    /// `visibility` drafted by `drafted_by`, created `minutes` after [`FIXED_NOW`] (stored).
    pub async fn public_outbox(
        &self,
        c: &Conversation,
        state: &str,
        visibility: &str,
        drafted_by: &serde_json::Value,
        minutes: i64,
    ) -> Uuid {
        self.public_outbox_for(
            c,
            PublicItemId::new_v7(),
            state,
            visibility,
            drafted_by,
            minutes,
        )
        .await
        .0
    }
    /// [`Fixture::public_outbox`] for item `item`; the row's id and its message's.
    pub async fn public_outbox_for(
        &self,
        c: &Conversation,
        item: PublicItemId,
        state: &str,
        visibility: &str,
        drafted_by: &serde_json::Value,
        minutes: i64,
    ) -> (Uuid, MessageId) {
        let at = FIXED_NOW + Duration::minutes(minutes);
        let mut m = self.message(c.id);
        m.direction = Direction::Outbound;
        m.author = Author::Agent;
        m.external_id = None;
        m.status = MsgStatus::Queued;
        m.at = at;
        let id = Uuid::now_v7();
        let mut t = self.uow.tenant(self.ws).await.unwrap();
        t.messages().insert_if_new(m.clone()).await.unwrap();
        t.outbox()
            .insert(OutboxRow {
                id,
                workspace_id: self.ws,
                conversation_id: c.id,
                message_id: m.id,
                capability_id: c.capability_id,
                intent: json!({"kind": "reply", "public": {
                    "item_id": item, "visibility": visibility,
                    "drafted_by": drafted_by
                }}),
                expected_generation: c.executor_generation,
                fence_snapshot: None,
                conversation_merged: false,
                state: state.into(),
                attempts: 0,
                last_error: None,
                created_at: at,
                updated_at: at,
            })
            .await
            .unwrap();
        t.commit().await.unwrap();
        (id, m.id)
    }
}

/// The replies of an item not settled yet (held, queued, sending, unknown), by visibility, with
/// one row left out, in the item's own workspace only.
pub async fn public_replies_in_flight(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let cap = f.account("instagram", "ig-1").await;
    let p = f.insert_person("Commenter").await;
    let c = f.public_conversation(p.id, cap).await;
    let agent = json!({"kind": "agent", "connection_id": Uuid::now_v7(), "user_id": f.user});
    let (item, other) = (PublicItemId::new_v7(), PublicItemId::new_v7());
    let mut rows = Vec::new();
    for (n, (on, state, visibility)) in [
        (item, "held", "public"),
        (item, "queued", "public"),
        (item, "sending", "public"),
        (item, "unknown", "public"),
        (item, "sent", "public"),
        (item, "failed", "public"),
        (item, "refused", "public"),
        (item, "queued", "private"),
        (other, "queued", "public"),
    ]
    .into_iter()
    .enumerate()
    {
        rows.push(
            f.public_outbox_for(&c, on, state, visibility, &agent, n as i64)
                .await,
        );
    }
    let mut t = uow.tenant(f.ws).await.unwrap();
    let mut states = t
        .outbox()
        .public_replies_in_flight(item, Visibility::Public, None)
        .await
        .unwrap();
    states.sort();
    assert_eq!(states, ["held", "queued", "sending", "unknown"]);
    // The row being claimed is left out.
    let mut states = t
        .outbox()
        .public_replies_in_flight(item, Visibility::Public, Some(rows[1].0))
        .await
        .unwrap();
    states.sort();
    assert_eq!(states, ["held", "sending", "unknown"]);
    assert_eq!(
        t.outbox()
            .public_replies_in_flight(item, Visibility::Private, None)
            .await
            .unwrap(),
        ["queued"]
    );
    assert!(
        t.outbox()
            .public_replies_in_flight(PublicItemId::new_v7(), Visibility::Public, None)
            .await
            .unwrap()
            .is_empty()
    );
    drop(t);
    // Another workspace sees none of them.
    let mut other_ws = uow.tenant(f.other).await.unwrap();
    assert!(
        other_ws
            .outbox()
            .public_replies_in_flight(item, Visibility::Public, None)
            .await
            .unwrap()
            .is_empty()
    );
}

/// A held row is bound to a new executor generation (an approval after the conversation changed
/// hands), and nothing else of it changes; an unknown row is `NOT_FOUND`, as in another workspace.
pub async fn outbox_rebinds_its_generation(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let cap = f.account("instagram", "ig-1").await;
    let p = f.insert_person("Commenter").await;
    let c = f.public_conversation(p.id, cap).await;
    let agent = json!({"kind": "agent", "connection_id": Uuid::now_v7(), "user_id": f.user});
    let (row, _) = f
        .public_outbox_for(&c, PublicItemId::new_v7(), "held", "public", &agent, 0)
        .await;
    let mut t = uow.tenant(f.ws).await.unwrap();
    let before = t.outbox().get(row).await.unwrap().unwrap();
    t.outbox().set_expected_generation(row, 3).await.unwrap();
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    let after = t.outbox().get(row).await.unwrap().unwrap();
    assert_eq!(after.expected_generation, 3);
    assert_eq!(
        OutboxRow {
            expected_generation: before.expected_generation,
            ..after
        },
        before
    );
    let e = t
        .outbox()
        .set_expected_generation(Uuid::now_v7(), 1)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    drop(t);
    let mut other = uow.tenant(f.other).await.unwrap();
    let e = other
        .outbox()
        .set_expected_generation(row, 1)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
}

/// A capability's uncertain public replies: its own `unknown` rows naming a public item, newest
/// first, within the limit; not another capability's, not one naming no item, not another
/// state's, not another workspace's.
pub async fn outbox_lists_uncertain_public_replies(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let cap = f.account("instagram", "ig-1").await;
    let elsewhere = f.account("instagram", "ig-2").await;
    let p = f.insert_person("Commenter").await;
    let c = f.public_conversation(p.id, cap).await;
    let d = f.public_conversation(p.id, elsewhere).await;
    let agent = json!({"kind": "agent", "connection_id": Uuid::now_v7(), "user_id": f.user});
    let (old, _) = f
        .public_outbox_for(&c, PublicItemId::new_v7(), "unknown", "public", &agent, 1)
        .await;
    let (new, _) = f
        .public_outbox_for(&c, PublicItemId::new_v7(), "unknown", "private", &agent, 3)
        .await;
    f.public_outbox_for(&c, PublicItemId::new_v7(), "sent", "public", &agent, 2)
        .await;
    f.public_outbox_for(&d, PublicItemId::new_v7(), "unknown", "public", &agent, 4)
        .await;
    // An uncertain direct message of the same capability: it names no public item.
    let mut m = f.message(c.id);
    m.direction = Direction::Outbound;
    m.author = Author::Agent;
    m.external_id = None;
    m.status = MsgStatus::Unknown;
    let at = FIXED_NOW + Duration::minutes(5);
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.messages().insert_if_new(m.clone()).await.unwrap();
    t.outbox()
        .insert(OutboxRow {
            id: Uuid::now_v7(),
            workspace_id: f.ws,
            conversation_id: c.id,
            message_id: m.id,
            capability_id: cap,
            intent: json!({"kind": "reply"}),
            expected_generation: c.executor_generation,
            fence_snapshot: None,
            conversation_merged: false,
            state: "unknown".into(),
            attempts: 0,
            last_error: None,
            created_at: at,
            updated_at: at,
        })
        .await
        .unwrap();
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    let ids = |rows: Vec<OutboxRow>| rows.into_iter().map(|r| r.id).collect::<Vec<_>>();
    assert_eq!(
        ids(t.outbox().uncertain_public_replies(cap, 10).await.unwrap()),
        [new, old]
    );
    assert_eq!(
        ids(t.outbox().uncertain_public_replies(cap, 1).await.unwrap()),
        [new]
    );
    drop(t);
    let mut other = uow.tenant(f.other).await.unwrap();
    assert!(
        other
            .outbox()
            .uncertain_public_replies(cap, 10)
            .await
            .unwrap()
            .is_empty()
    );
}

/// The outbox row of an outbound message, in its own workspace only.
pub async fn outbox_row_of_a_message(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let cap = f.account("instagram", "ig-1").await;
    let p = f.insert_person("Commenter").await;
    let c = f.public_conversation(p.id, cap).await;
    let agent = json!({"kind": "agent", "connection_id": Uuid::now_v7(), "user_id": f.user});
    let (row, message) = f
        .public_outbox_for(&c, PublicItemId::new_v7(), "unknown", "public", &agent, 0)
        .await;
    let other = f
        .public_outbox_for(&c, PublicItemId::new_v7(), "sent", "public", &agent, 1)
        .await;
    let mut t = uow.tenant(f.ws).await.unwrap();
    let found = t.outbox().for_message(message).await.unwrap().unwrap();
    assert_eq!((found.id, found.state.as_str()), (row, "unknown"));
    assert_eq!(
        t.outbox().for_message(other.1).await.unwrap().map(|r| r.id),
        Some(other.0)
    );
    assert!(
        t.outbox()
            .for_message(MessageId::new_v7())
            .await
            .unwrap()
            .is_none()
    );
    drop(t);
    let mut other_ws = uow.tenant(f.other).await.unwrap();
    assert!(
        other_ws
            .outbox()
            .for_message(message)
            .await
            .unwrap()
            .is_none()
    );
}

/// Insert, replay, references (the item's conversation and subject on its own capability),
/// bounds, reads in order, updates, deadlines and the item a message is.
pub async fn public_items_contract(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let cap = f.account("instagram", "ig-1").await;
    let other_cap = f.account("instagram", "ig-2").await;
    let p = f.insert_person("Commenter").await;
    let c = f.public_conversation(p.id, cap).await;
    assert_eq!(c.kind_key, "instagram");
    let elsewhere = f.public_conversation(p.id, other_cap).await;
    let m1 = f.comment_message(c.id, "c1", 0).await;
    let m2 = f.comment_message(c.id, "c2", 1).await;
    let m3 = f.comment_message(c.id, "c3", 2).await;
    let first = f.public_item(&c, m1, "c1", 0);
    let mut reply = f.public_item(&c, m2, "c2", 1);
    reply.parent_external_id = Some("c1".into());
    reply.root_external_id = "c1".into();
    let mut other_thread = f.public_item(&c, m3, "c3", 2);
    other_thread.live = true;
    let mut t = uow.tenant(f.ws).await.unwrap();
    let foreign_subject = t
        .public_subjects()
        .upsert(PublicSubject {
            id: PublicSubjectId::new_v7(),
            workspace_id: f.ws,
            capability_id: other_cap,
            kind: SubjectKind::Post,
            external_id: "m-elsewhere".into(),
            title: String::new(),
            url: None,
            image_url: None,
            facts: json!({}),
            publication_id: None,
            first_seen_at: FIXED_NOW,
            updated_at: FIXED_NOW,
        })
        .await
        .unwrap();
    t.commit().await.unwrap();

    let mut t = uow.tenant(f.ws).await.unwrap();
    assert!(t.public_items().insert(first.clone()).await.unwrap());
    // A replay of the same comment is refused quietly, whatever its id.
    let mut replay = first.clone();
    replay.id = PublicItemId::new_v7();
    assert!(!t.public_items().insert(replay.clone()).await.unwrap());
    assert!(t.public_items().insert(reply.clone()).await.unwrap());
    assert!(t.public_items().insert(other_thread.clone()).await.unwrap());
    t.commit().await.unwrap();

    // References are the workspace's own.
    for (broken, code) in [
        (
            PublicItem {
                message_id: MessageId::new_v7(),
                external_id: "x1".into(),
                ..first.clone()
            },
            ErrorCode::NotFound,
        ),
        (
            PublicItem {
                conversation_id: ConversationId::new_v7(),
                external_id: "x2".into(),
                ..first.clone()
            },
            ErrorCode::NotFound,
        ),
        (
            PublicItem {
                subject_id: Some(PublicSubjectId::new_v7()),
                external_id: "x3".into(),
                ..first.clone()
            },
            ErrorCode::NotFound,
        ),
        (
            PublicItem {
                private_reply_message_id: Some(MessageId::new_v7()),
                external_id: "x4".into(),
                ..first.clone()
            },
            ErrorCode::NotFound,
        ),
        (
            PublicItem {
                workspace_id: f.other,
                external_id: "x5".into(),
                ..first.clone()
            },
            ErrorCode::Internal,
        ),
        // The conversation, or the subject, of another capability.
        (
            PublicItem {
                conversation_id: elsewhere.id,
                external_id: "x6".into(),
                ..first.clone()
            },
            ErrorCode::Internal,
        ),
        (
            PublicItem {
                subject_id: Some(foreign_subject.id),
                external_id: "x7".into(),
                ..first.clone()
            },
            ErrorCode::Internal,
        ),
        // An external id is 1 to 512 characters.
        (
            PublicItem {
                external_id: String::new(),
                ..first.clone()
            },
            ErrorCode::Internal,
        ),
        (
            PublicItem {
                external_id: "x".repeat(513),
                ..first.clone()
            },
            ErrorCode::Internal,
        ),
    ] {
        // A new item each time: PostgreSQL checks foreign keys after the primary key, so a
        // reused id would answer CONFLICT before the reference is looked at.
        let broken = PublicItem {
            id: PublicItemId::new_v7(),
            ..broken
        };
        let mut t = uow.tenant(f.ws).await.unwrap();
        let e = t.public_items().insert(broken.clone()).await.unwrap_err();
        assert_eq!(e.code, code, "{}", broken.external_id);
    }

    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.public_items().get(first.id).await.unwrap(),
        Some(first.clone())
    );
    assert_eq!(
        t.public_items().lock(reply.id).await.unwrap(),
        Some(reply.clone())
    );
    assert_eq!(t.public_items().get(replay.id).await.unwrap(), None);
    assert_eq!(
        t.public_items().find_by_external(cap, "c1").await.unwrap(),
        Some(first.clone())
    );
    assert_eq!(
        t.public_items()
            .find_by_external(cap, "nope")
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        t.public_items().for_conversation(c.id).await.unwrap(),
        vec![first.clone(), reply.clone(), other_thread.clone()]
    );
    assert_eq!(
        t.public_items().thread(cap, "c1", 10).await.unwrap(),
        vec![first.clone(), reply.clone()]
    );
    assert_eq!(
        t.public_items().thread(cap, "c1", 1).await.unwrap(),
        vec![first.clone()]
    );
    drop(t);
    // Another workspace sees none of it.
    let mut other = uow.tenant(f.other).await.unwrap();
    assert_eq!(other.public_items().get(first.id).await.unwrap(), None);
    assert!(
        other
            .public_items()
            .for_conversation(c.id)
            .await
            .unwrap()
            .is_empty()
    );
    drop(other);

    // An update writes the item's changing state; its identity and thread stay.
    let later = FIXED_NOW + Duration::minutes(10);
    let mut answered = first.clone();
    answered.answer = AnswerState::Answered {
        by: AnsweredBy::Us,
        message_id: Some(m3),
        at: later,
    };
    answered.moderation = Moderation::Hidden;
    answered.agent_answers = 1;
    answered.deadline = Some(later + Duration::hours(1));
    answered.updated_at = later;
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.public_items().update(answered.clone()).await.unwrap();
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.public_items().get(first.id).await.unwrap(),
        Some(answered.clone())
    );
    let e = t
        .public_items()
        .update(PublicItem {
            id: PublicItemId::new_v7(),
            ..answered.clone()
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    drop(t);
    let mut t = uow.tenant(f.ws).await.unwrap();
    let e = t
        .public_items()
        .update(PublicItem {
            subject_id: Some(foreign_subject.id),
            ..answered.clone()
        })
        .await
        .unwrap_err();
    assert_eq!(
        e.code,
        ErrorCode::Internal,
        "a subject of another capability"
    );
    drop(t);

    // Deadlines: owed items before the bound, soonest first.
    let mut t = uow.tenant(f.ws).await.unwrap();
    let mut due_soon = reply.clone();
    due_soon.answer = AnswerState::Rejected {
        reason: "refused in review".into(),
        message_id: Some(m3),
        at: FIXED_NOW,
    };
    due_soon.deadline = Some(FIXED_NOW + Duration::minutes(30));
    let mut due_later = other_thread.clone();
    due_later.deadline = Some(FIXED_NOW + Duration::minutes(50));
    for item in [&due_soon, &due_later] {
        t.public_items().update(item.clone()).await.unwrap();
    }
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.public_items()
            .due_before(FIXED_NOW + Duration::hours(3), 10)
            .await
            .unwrap(),
        vec![due_soon.clone(), due_later.clone()],
        "the answered item is not due"
    );
    assert_eq!(
        t.public_items()
            .due_before(FIXED_NOW + Duration::minutes(30), 10)
            .await
            .unwrap(),
        vec![],
        "strictly before the bound"
    );
    assert_eq!(
        t.public_items()
            .due_before(FIXED_NOW + Duration::hours(3), 1)
            .await
            .unwrap(),
        vec![due_soon.clone()]
    );
    // The items made since a time, newest first.
    let recent = t
        .public_items()
        .since(FIXED_NOW - Duration::days(30), 10)
        .await
        .unwrap();
    assert!(recent.len() >= 3);
    assert!(
        recent
            .windows(2)
            .all(|w| w[0].created_at >= w[1].created_at)
    );
    assert_eq!(
        t.public_items()
            .since(FIXED_NOW - Duration::days(30), 1)
            .await
            .unwrap(),
        recent[..1].to_vec()
    );
    assert!(
        t.public_items()
            .since(FIXED_NOW + Duration::days(30), 10)
            .await
            .unwrap()
            .is_empty()
    );
    drop(t);
    // An answer in the platform's review can never expire: it is not due (bug class "recovery
    // sweep window blindness": a take-N sweep must not fill up with what it cannot change).
    let mut t = uow.tenant(f.ws).await.unwrap();
    let mut in_review = due_soon.clone();
    in_review.answer = AnswerState::Pending { message_id: m3 };
    t.public_items().update(in_review).await.unwrap();
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.public_items()
            .due_before(FIXED_NOW + Duration::hours(3), 1)
            .await
            .unwrap(),
        vec![due_later.clone()],
        "an answer in review is not due"
    );

    // The item a message is.
    assert_eq!(
        t.public_items().item_for_message(m1).await.unwrap(),
        Some(answered.clone())
    );
    assert_eq!(
        t.public_items()
            .item_for_message(m2)
            .await
            .unwrap()
            .map(|i| i.id),
        Some(due_soon.id)
    );
    assert_eq!(
        t.public_items()
            .item_for_message(MessageId::new_v7())
            .await
            .unwrap(),
        None
    );
}

/// A subject is stored once per capability and external id; a refresh keeps its id and first
/// sighting.
pub async fn public_subjects_contract(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let cap = f.account("instagram", "ig-1").await;
    let first = PublicSubject {
        id: PublicSubjectId::new_v7(),
        workspace_id: f.ws,
        capability_id: cap,
        kind: SubjectKind::Post,
        external_id: "m1".into(),
        title: "Yeni sezon".into(),
        url: Some("https://example.com/p/1".into()),
        image_url: None,
        facts: json!({"media_product_type": "FEED"}),
        publication_id: None,
        first_seen_at: FIXED_NOW,
        updated_at: FIXED_NOW,
    };
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.public_subjects().upsert(first.clone()).await.unwrap(),
        first
    );
    t.commit().await.unwrap();
    let later = FIXED_NOW + Duration::days(1);
    let refresh = PublicSubject {
        id: PublicSubjectId::new_v7(),
        title: "Yeni sezon geldi".into(),
        image_url: Some("https://example.com/i/1.jpg".into()),
        facts: json!({"media_product_type": "REELS"}),
        first_seen_at: later,
        updated_at: later,
        ..first.clone()
    };
    let expected = PublicSubject {
        id: first.id,
        first_seen_at: FIXED_NOW,
        ..refresh.clone()
    };
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.public_subjects().upsert(refresh.clone()).await.unwrap(),
        expected
    );
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.public_subjects().get(first.id).await.unwrap(),
        Some(expected.clone())
    );
    assert_eq!(t.public_subjects().get(refresh.id).await.unwrap(), None);
    assert_eq!(
        t.public_subjects()
            .find_by_external(cap, "m1")
            .await
            .unwrap(),
        Some(expected.clone())
    );
    assert_eq!(
        t.public_subjects()
            .find_by_external(cap, "m2")
            .await
            .unwrap(),
        None
    );
    drop(t);

    // An item may name the stored subject.
    let p = f.insert_person("Commenter").await;
    let c = f.public_conversation(p.id, cap).await;
    let m = f.comment_message(c.id, "c1", 0).await;
    let mut item = f.public_item(&c, m, "c1", 0);
    item.subject_id = Some(first.id);
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert!(t.public_items().insert(item).await.unwrap());
    t.commit().await.unwrap();

    // References are the workspace's own.
    for (broken, code) in [
        (
            PublicSubject {
                capability_id: CapabilityId::new_v7(),
                external_id: "m3".into(),
                ..first.clone()
            },
            ErrorCode::NotFound,
        ),
        (
            PublicSubject {
                publication_id: Some(Uuid::now_v7()),
                external_id: "m4".into(),
                ..first.clone()
            },
            ErrorCode::NotFound,
        ),
        (
            PublicSubject {
                workspace_id: f.other,
                external_id: "m5".into(),
                ..first.clone()
            },
            ErrorCode::Internal,
        ),
        // 0019's bounds.
        (
            PublicSubject {
                title: "a".repeat(281),
                external_id: "m6".into(),
                ..first.clone()
            },
            ErrorCode::Internal,
        ),
        (
            PublicSubject {
                external_id: String::new(),
                ..first.clone()
            },
            ErrorCode::Internal,
        ),
        (
            PublicSubject {
                external_id: "m".repeat(513),
                ..first.clone()
            },
            ErrorCode::Internal,
        ),
        (
            PublicSubject {
                url: Some(format!("https://example.com/{}", "p".repeat(2_048))),
                external_id: "m7".into(),
                ..first.clone()
            },
            ErrorCode::Internal,
        ),
        (
            PublicSubject {
                image_url: Some(format!("https://example.com/{}", "i".repeat(4_096))),
                external_id: "m8".into(),
                ..first.clone()
            },
            ErrorCode::Internal,
        ),
        (
            PublicSubject {
                facts: json!(["not", "an", "object"]),
                external_id: "m9".into(),
                ..first.clone()
            },
            ErrorCode::Internal,
        ),
    ] {
        let mut t = uow.tenant(f.ws).await.unwrap();
        let e = t
            .public_subjects()
            .upsert(broken.clone())
            .await
            .unwrap_err();
        assert_eq!(e.code, code, "{}", broken.external_id);
    }
    let mut other = uow.tenant(f.other).await.unwrap();
    assert_eq!(other.public_subjects().get(first.id).await.unwrap(), None);
    assert_eq!(
        other
            .public_subjects()
            .find_by_external(cap, "m1")
            .await
            .unwrap(),
        None
    );
}

/// One cursor per capability, replaced on each store; an object only.
pub async fn public_cursors_contract(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let cap = f.account("instagram", "ig-1").await;
    let other_cap = f.account("facebook_page", "page-1").await;
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(t.public_cursors().get(cap).await.unwrap(), None);
    t.public_cursors()
        .store(cap, json!({"scanned_until_ms": 1}), FIXED_NOW)
        .await
        .unwrap();
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.public_cursors()
        .store(
            cap,
            json!({"scanned_until_ms": 2}),
            FIXED_NOW + Duration::minutes(5),
        )
        .await
        .unwrap();
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.public_cursors().get(cap).await.unwrap(),
        Some(json!({"scanned_until_ms": 2}))
    );
    assert_eq!(t.public_cursors().get(other_cap).await.unwrap(), None);
    drop(t);
    let mut t = uow.tenant(f.ws).await.unwrap();
    let e = t
        .public_cursors()
        .store(cap, json!([1]), FIXED_NOW)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::Internal);
    drop(t);
    let mut t = uow.tenant(f.ws).await.unwrap();
    let e = t
        .public_cursors()
        .store(CapabilityId::new_v7(), json!({}), FIXED_NOW)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotFound);
    drop(t);
    let mut other = uow.tenant(f.other).await.unwrap();
    assert_eq!(other.public_cursors().get(cap).await.unwrap(), None);
}

/// Reconciliation takes the least recently checked items first, so a sweep of N rotates through
/// every open item instead of pinning to the oldest N.
pub async fn reconcile_order_rotates(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let cap = f.account("instagram", "ig-1").await;
    let p = f.insert_person("Commenter").await;
    let c = f.public_conversation(p.id, cap).await;
    let mut items = Vec::new();
    for n in 0..5 {
        let external = format!("c{n}");
        let m = f.comment_message(c.id, &external, n).await;
        items.push(f.public_item(&c, m, &external, n));
    }
    // One settled item is never reconciled.
    let m = f.comment_message(c.id, "settled", 9).await;
    let mut settled = f.public_item(&c, m, "settled", 9);
    settled.answer = AnswerState::Handled {
        by: EventSource::Agent,
        reason: HandledReason::Spam,
        at: FIXED_NOW,
    };
    let mut t = uow.tenant(f.ws).await.unwrap();
    for item in items.iter().chain([&settled]) {
        assert!(t.public_items().insert(item.clone()).await.unwrap());
    }
    t.commit().await.unwrap();
    let mut by_id = items.clone();
    by_id.sort_by_key(|i| i.id);
    let ids = |rows: &[PublicItem]| rows.iter().map(|i| i.id).collect::<Vec<_>>();

    let mut seen = Vec::new();
    for round in 0..3 {
        let mut t = uow.tenant(f.ws).await.unwrap();
        let batch = t.public_items().to_reconcile(cap, 2).await.unwrap();
        assert_eq!(batch.len(), 2, "round {round}");
        assert!(batch.iter().all(|i| i.id != settled.id));
        let checked = ids(&batch);
        t.public_items()
            .mark_checked(&checked, FIXED_NOW + Duration::minutes(round))
            .await
            .unwrap();
        t.commit().await.unwrap();
        seen.push(checked);
    }
    // Never-checked items first, by id; then the least recently checked.
    assert_eq!(seen[0], ids(&by_id[0..2]));
    assert_eq!(seen[1], ids(&by_id[2..4]));
    assert_eq!(seen[2], vec![by_id[4].id, by_id[0].id]);
    // `checked_at` is set; the item's version (`updated_at`) is not.
    let mut t = uow.tenant(f.ws).await.unwrap();
    let first = t.public_items().get(by_id[0].id).await.unwrap().unwrap();
    assert_eq!(first.checked_at, Some(FIXED_NOW + Duration::minutes(2)));
    assert_eq!(first.updated_at, by_id[0].updated_at);
    // Another workspace's ids are ignored.
    let mut other = uow.tenant(f.other).await.unwrap();
    other
        .public_items()
        .mark_checked(&[by_id[1].id], FIXED_NOW + Duration::days(1))
        .await
        .unwrap();
    other.commit().await.unwrap();
    let again = t.public_items().get(by_id[1].id).await.unwrap().unwrap();
    assert_eq!(again.checked_at, Some(FIXED_NOW));
}

/// The agent's public replies on a capability since a time, as `daily_ops_cap` counts them: its
/// public-item outbox rows created since then, in any state but refused (held, queued and
/// uncertain ones included), never a human's, a private reply or another capability's.
pub async fn outbox_counts_agent_public_replies(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let cap = f.account("instagram", "ig-1").await;
    let other_cap = f.account("instagram", "ig-2").await;
    let p = f.insert_person("Commenter").await;
    let c = f.public_conversation(p.id, cap).await;
    let elsewhere = f.public_conversation(p.id, other_cap).await;
    let agent = json!({"kind": "agent", "connection_id": Uuid::now_v7(), "user_id": f.user});
    let human = json!({"kind": "human", "user_id": f.user});
    for (conversation, state, visibility, drafted_by, minutes) in [
        (&c, "queued", "public", &agent, 0),
        (&c, "held", "public", &agent, 1),
        (&c, "sending", "public", &agent, 2),
        (&c, "sent", "public", &agent, 3),
        (&c, "failed", "public", &agent, 4),
        (&c, "unknown", "public", &agent, 5),
        (&c, "refused", "public", &agent, 6),
        (&c, "sent", "private", &agent, 7),
        (&c, "sent", "public", &human, 8),
        (&elsewhere, "sent", "public", &agent, 9),
        (&c, "sent", "public", &agent, -10),
    ] {
        f.public_outbox(conversation, state, visibility, drafted_by, minutes)
            .await;
    }
    let mut t = uow.tenant(f.ws).await.unwrap();
    let count = |cap, minutes| {
        let since = FIXED_NOW + Duration::minutes(minutes);
        (cap, since)
    };
    for ((capability, since), expected) in [
        (count(cap, 0), 6),
        (count(cap, 3), 3),
        (count(cap, -60), 7),
        (count(cap, 60), 0),
        (count(other_cap, 0), 1),
    ] {
        assert_eq!(
            t.outbox()
                .agent_public_replies_since(capability, since)
                .await
                .unwrap(),
            expected,
            "since {since}"
        );
    }
    drop(t);
    let mut other = uow.tenant(f.other).await.unwrap();
    assert_eq!(
        other
            .outbox()
            .agent_public_replies_since(cap, FIXED_NOW - Duration::days(1))
            .await
            .unwrap(),
        0
    );
}

/// Erasing a person refuses their replies waiting for approval, as it refuses the queued ones.
pub async fn erasure_refuses_held_replies(uow: Arc<dyn UnitOfWork>) {
    use jt_app::usecases::inbox::erasure;
    let f = Fixture::new(uow.clone()).await;
    let cap = f.account("instagram", "ig-1").await;
    let p = f.insert_person("Commenter").await;
    let c = f.public_conversation(p.id, cap).await;
    let agent = json!({"kind": "agent", "connection_id": Uuid::now_v7(), "user_id": f.user});
    let held = f.public_outbox(&c, "held", "public", &agent, 0).await;
    let queued = f.public_outbox(&c, "queued", "public", &agent, 1).await;
    let sent = f.public_outbox(&c, "sent", "public", &agent, 2).await;
    let ctx = jt_app::ctx::Ctx {
        workspace_id: f.ws,
        actor: jt_ledger::Actor::Human { user_id: f.user },
        permissions: SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: FIXED_NOW + Duration::hours(1),
        agent_connection_id: None,
    };
    erasure::erase(
        &deps(uow.clone()),
        &ctx,
        p.id,
        erasure::EraseInput { confirm: true },
    )
    .await
    .unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    for (id, state) in [(held, "refused"), (queued, "refused"), (sent, "sent")] {
        assert_eq!(t.outbox().get(id).await.unwrap().unwrap().state, state);
    }
}

/// Erasing a person clears the module graph's records about them, by the person or by their
/// conversation, and what readers noted on them: the ids, the numbers and what each record was
/// stay. Somebody else's record is untouched.
pub async fn erasure_clears_the_graphs_records(uow: Arc<dyn UnitOfWork>) {
    use jt_app::ports::flow::{FlowReceiptRow, FlowRecordRow, ReceiptOutcome};
    use jt_app::usecases::inbox::erasure;
    let f = Fixture::new(uow.clone()).await;
    let cap = f.account("instagram", "ig-1").await;
    let p = f.insert_person("Ada Yıldız").await;
    let other = f.insert_person("Can Kaya").await;
    let c = f.public_conversation(p.id, cap).await;
    let actor = jt_ledger::Actor::Human { user_id: f.user };
    let record = |link: &str, data: serde_json::Value| {
        let id = Uuid::now_v7();
        FlowRecordRow {
            id,
            kind: "reply".into(),
            producer: "inbox".into(),
            title: "Reply: Ada Yıldız".into(),
            summary: "Merhaba Ada".into(),
            link: Some(link.into()),
            data,
            inputs: vec![],
            request_key: id.to_string(),
            created_by: actor.clone(),
            created_at: FIXED_NOW,
        }
    };
    let by_person = record(
        "https://example.invalid/ada",
        json!({
            "person_id": p.id, "channel": "instagram", "amount_minor": 1500, "name": "Ada",
            "instagram": "@ada", "tags": ["Ada"]
        }),
    );
    let by_conversation = record("/inbox/1", json!({"conversation_id": c.id, "text": "Ada"}));
    let kept = record("/inbox/2", json!({"person_id": other.id, "name": "Can"}));
    let mut t = uow.tenant(f.ws).await.unwrap();
    for r in [&by_person, &by_conversation, &kept] {
        t.flow().insert_record(r).await.unwrap();
        t.flow()
            .insert_receipt(&FlowReceiptRow {
                record_id: r.id,
                consumer: "content".into(),
                outcome: ReceiptOutcome::Used,
                note: "Ada ile konuşuldu".into(),
                acked_by: actor.clone(),
                acked_at: FIXED_NOW,
            })
            .await
            .unwrap();
    }
    t.commit().await.unwrap();
    let ctx = jt_app::ctx::Ctx {
        workspace_id: f.ws,
        actor: actor.clone(),
        permissions: SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: FIXED_NOW + Duration::hours(1),
        agent_connection_id: None,
    };
    erasure::erase(
        &deps(uow.clone()),
        &ctx,
        p.id,
        erasure::EraseInput { confirm: true },
    )
    .await
    .unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    for (row, link, data) in [
        (
            &by_person,
            None,
            json!({"person_id": p.id, "channel": "instagram", "amount_minor": 1500}),
        ),
        (
            &by_conversation,
            Some("/inbox/1"),
            json!({"conversation_id": c.id}),
        ),
    ] {
        let now = t.flow().find_record(row.id).await.unwrap().unwrap();
        assert_eq!(
            (now.title.as_str(), now.summary.as_str()),
            (erasure::FLOW_ERASED_TITLE, "")
        );
        assert_eq!((now.link.as_deref(), now.data), (link, data));
        assert_eq!(t.flow().receipts(row.id).await.unwrap()[0].note, "");
    }
    let now = t.flow().find_record(kept.id).await.unwrap().unwrap();
    assert_eq!((now.title, now.data), (kept.title, kept.data));
    let receipts = t.flow().receipts(kept.id).await.unwrap();
    assert_eq!(receipts[0].note, "Ada ile konuşuldu");
}

/// Erasing a person removes the raw body of the delivery their event came in, though the body is
/// kept beside the delivery's first event (another person's) and their own event, a sibling of
/// the same provider and receive time, holds none; the first event keeps its payload, and another
/// delivery keeps its raw body.
pub async fn erasure_removes_the_raw_body_a_sibling_event_shares(uow: Arc<dyn UnitOfWork>) {
    use jt_app::usecases::inbox::erasure;
    let f = Fixture::new(uow.clone()).await;
    let cap = f.capability().await;
    let p = f.insert_person("Customer").await;
    let event = |external: &str, payload: serde_json::Value, at| InboundEvent {
        id: InboundEventId::new_v7(),
        workspace_id: f.ws,
        provider: Provider::Meta,
        capability_id: Some(cap),
        external_id: external.into(),
        kind: EventKind::Message,
        payload,
        received_at: at,
        processed_at: Some(FIXED_NOW),
    };
    let first = event(
        "m_0",
        json!({"messaging": {"message": {"mid": "m_0", "text": "someone else"}}}),
        FIXED_NOW,
    );
    let theirs = event(
        "m_1",
        json!({"person_id": p.id, "messaging": {"message": {"mid": "m_1", "text": "Private"}}}),
        FIXED_NOW,
    );
    let apart = event(
        "m_2",
        json!({"messaging": {"message": {"mid": "m_2", "text": "another delivery"}}}),
        FIXED_NOW + Duration::seconds(5),
    );
    let mut t = uow.tenant(f.ws).await.unwrap();
    for (e, raw) in [
        (&first, Some(b"one delivery: Private".to_vec())),
        (&theirs, None),
        (&apart, Some(b"another delivery".to_vec())),
    ] {
        t.inbound_events()
            .insert_if_new(e.clone(), raw)
            .await
            .unwrap();
    }
    t.commit().await.unwrap();
    let ctx = jt_app::ctx::Ctx {
        workspace_id: f.ws,
        actor: jt_ledger::Actor::Human { user_id: f.user },
        permissions: SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: FIXED_NOW + Duration::hours(1),
        agent_connection_id: None,
    };
    erasure::erase(
        &deps(uow.clone()),
        &ctx,
        p.id,
        erasure::EraseInput { confirm: true },
    )
    .await
    .unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    // The first event keeps its payload: it is not the person's.
    assert_eq!(
        t.inbound_events()
            .find_external(Provider::Meta, "m_0")
            .await
            .unwrap()
            .unwrap(),
        first
    );
    // Only the other delivery's raw body is left to purge.
    assert_eq!(
        t.inbound_events()
            .purge_raw_before(FIXED_NOW + Duration::days(1))
            .await
            .unwrap(),
        1
    );
}

/// Erasing a person removes the raw body of a redelivered batch whose own event of the person was
/// a duplicate (not stored again) while someone else's new event of it keeps the body, which
/// still holds the person's number: a raw body that contains one of the person's identity values
/// as stored (the number without its `+`) goes; another body stays.
pub async fn erasure_removes_a_redelivered_batchs_raw_body_naming_the_person(
    uow: Arc<dyn UnitOfWork>,
) {
    use jt_app::usecases::inbox::erasure;
    let f = Fixture::new(uow.clone()).await;
    let cap = f.capability().await;
    let p = f.insert_person("Customer").await;
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.identities()
        .insert(Identity {
            id: IdentityId::new_v7(),
            workspace_id: f.ws,
            person_id: p.id,
            channel: IdentityChannel::Phone,
            value_normalized: "+905321234567".into(),
            value_display: "0532 123 45 67".into(),
            active: true,
            first_seen_at: FIXED_NOW,
        })
        .await
        .unwrap();
    t.commit().await.unwrap();
    let event = |external: &str, at| InboundEvent {
        id: InboundEventId::new_v7(),
        workspace_id: f.ws,
        provider: Provider::Meta,
        capability_id: Some(cap),
        external_id: external.into(),
        kind: EventKind::Message,
        payload: json!({"message": {"id": external, "from": "905559999999", "text": "x"}}),
        received_at: at,
        processed_at: Some(FIXED_NOW),
    };
    // The redelivery: the person's message again (a duplicate, not stored) beside a new one of
    // someone else, which keeps the whole body.
    let redelivered = event("wamid.other", FIXED_NOW + Duration::seconds(30));
    let unrelated = event("wamid.unrelated", FIXED_NOW + Duration::seconds(60));
    let mut t = uow.tenant(f.ws).await.unwrap();
    for (e, raw) in [
        (
            &redelivered,
            br#"{"messages":[{"from":"905321234567","text":"Private"},{"from":"905559999999"}]}"#
                .to_vec(),
        ),
        (
            &unrelated,
            br#"{"messages":[{"from":"905559999999"}]}"#.to_vec(),
        ),
    ] {
        t.inbound_events()
            .insert_if_new(e.clone(), Some(raw))
            .await
            .unwrap();
    }
    t.commit().await.unwrap();
    let ctx = jt_app::ctx::Ctx {
        workspace_id: f.ws,
        actor: jt_ledger::Actor::Human { user_id: f.user },
        permissions: SystemRole::Owner.permissions(),
        role_key: Some("owner".into()),
        now: FIXED_NOW + Duration::hours(1),
        agent_connection_id: None,
    };
    erasure::erase(
        &deps(uow.clone()),
        &ctx,
        p.id,
        erasure::EraseInput { confirm: true },
    )
    .await
    .unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    // Only the unrelated delivery's raw body is left to purge.
    assert_eq!(
        t.inbound_events()
            .purge_raw_before(FIXED_NOW + Duration::days(1))
            .await
            .unwrap(),
        1
    );
}

/// The automatic replies' rows (`0047_inbox_auto_reply`): one queue row per conversation, saved
/// over and removed; the takeable ones (due and free, or a lapsed lease) and the workspaces
/// holding one; the runs counted (sent ones
/// only, by conversation and capability) and their cost summed from a time on; another
/// workspace sees none of it.
pub async fn auto_reply_rows(uow: Arc<dyn UnitOfWork>) {
    use jt_app::ports::reply_model::{QueueRow, RunOutcome, RunRow, Usage};
    let f = Fixture::new(uow.clone()).await;
    let cap = f.capability().await;
    let p = f.insert_person("Customer").await;
    let mut t = uow.tenant(f.ws).await.unwrap();
    let c = t
        .conversations()
        .upsert_on_inbound(f.conversation(p.id, cap))
        .await
        .unwrap();
    t.commit().await.unwrap();
    let at = |s: i64| FIXED_NOW + Duration::seconds(s);
    let row = QueueRow {
        conversation_id: c.id,
        first_at: at(0),
        due_at: Some(at(12)),
        lease_until: None,
        attempts: 0,
        handed_back_at: Some(at(-5)),
        handled_at: Some(at(-1)),
        auto_handed_generation: None,
        auto_handed_at: None,
        told_at: None,
        told_reason: None,
        line_told_at: None,
    };
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.auto_reply().queue_save(&row).await.unwrap();
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.auto_reply().queue_get(c.id).await.unwrap(),
        Some(row.clone())
    );
    assert_eq!(
        t.auto_reply().queue_lock(c.id).await.unwrap(),
        Some(row.clone())
    );
    assert!(
        t.auto_reply()
            .queue_takeable(at(11), 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        t.auto_reply().queue_takeable(at(12), 10).await.unwrap(),
        vec![c.id]
    );
    // Leased: not takeable until the lease runs out.
    let leased = QueueRow {
        due_at: None,
        lease_until: Some(at(60)),
        attempts: 1,
        ..row.clone()
    };
    t.auto_reply().queue_save(&leased).await.unwrap();
    t.commit().await.unwrap();
    let mut platform = uow.platform().await.unwrap();
    assert!(
        platform
            .workspaces_with_due_auto_replies(at(59))
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        platform
            .workspaces_with_due_auto_replies(at(60))
            .await
            .unwrap(),
        vec![f.ws]
    );
    drop(platform);
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(t.auto_reply().queue_lock(c.id).await.unwrap(), Some(leased));
    assert_eq!(
        t.auto_reply().queue_takeable(at(60), 10).await.unwrap(),
        vec![c.id]
    );
    t.auto_reply().queue_delete(c.id).await.unwrap();
    assert_eq!(t.auto_reply().queue_lock(c.id).await.unwrap(), None);
    t.commit().await.unwrap();
    // Runs: only replies and quotes count as sent; the cost of every run is summed.
    let run = |outcome, s, cost| RunRow {
        id: Uuid::now_v7(),
        conversation_id: c.id,
        capability_id: cap,
        at: at(s),
        model: "test-model".into(),
        outcome,
        reason: None,
        usage: Usage {
            input_tokens: 10,
            output_tokens: 5,
            cache_write_tokens: 0,
            cache_read_tokens: 0,
            cost_micro_usd: cost,
        },
        outbox_id: None,
        quote_id: None,
    };
    let mut t = uow.tenant(f.ws).await.unwrap();
    for r in [
        run(RunOutcome::Replied, 0, 3),
        run(RunOutcome::Quoted, 10, 4),
        run(RunOutcome::HandedOver, 20, 5),
        run(RunOutcome::Replied, -100, 7),
    ] {
        t.auto_reply().run_insert(&r).await.unwrap();
    }
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    let ar = t.auto_reply();
    assert_eq!(ar.runs_since(None, at(0)).await.unwrap(), 3, "every call");
    assert_eq!(ar.runs_since(Some(c.id), at(-1000)).await.unwrap(), 4);
    assert_eq!(ar.runs_sent_since(None, None, at(0)).await.unwrap(), 2);
    assert_eq!(
        ar.runs_sent_since(Some(c.id), None, at(0)).await.unwrap(),
        2
    );
    assert_eq!(
        ar.runs_sent_since(Some(ConversationId::new_v7()), None, at(0))
            .await
            .unwrap(),
        0
    );
    assert_eq!(ar.runs_sent_since(None, Some(cap), at(5)).await.unwrap(), 1);
    assert_eq!(
        ar.runs_sent_since(None, Some(CapabilityId::new_v7()), at(0))
            .await
            .unwrap(),
        0
    );
    assert_eq!(ar.runs_spend_since(at(0)).await.unwrap(), 12);
    assert_eq!(ar.runs_spend_since(at(-1000)).await.unwrap(), 19);
    // A run's outcome is settled later, and a quote's run is found by its quote.
    let quote = Uuid::now_v7();
    let mut updated = run(RunOutcome::Failed, 30, 2);
    ar.run_insert(&updated).await.unwrap();
    updated.outcome = RunOutcome::Quoted;
    updated.quote_id = Some(quote);
    ar.run_update(&updated).await.unwrap();
    assert_eq!(ar.run_by_quote(quote).await.unwrap(), Some(updated.clone()));
    assert_eq!(ar.run_by_quote(Uuid::now_v7()).await.unwrap(), None);
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    let missing = run(RunOutcome::Replied, 0, 0);
    assert_eq!(
        t.auto_reply().run_update(&missing).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    drop(t);
    let mut other = uow.tenant(f.other).await.unwrap();
    assert_eq!(
        other
            .auto_reply()
            .runs_spend_since(at(-1000))
            .await
            .unwrap(),
        0
    );
    assert_eq!(other.auto_reply().queue_lock(c.id).await.unwrap(), None);
}

/// A conversation's messages since a time that arrived or left us (`MessageRepo::sent_since`):
/// inbound and sent or delivered outbound ones from that time on, chronological, the latest of
/// them within the limit; never a held, failed or uncertain reply, nor another workspace's. Its
/// outbound messages no provider id is bound to (`MessageRepo::unbound_since`): held, of unknown
/// outcome or failed, whatever their status. And a workspace's events by several provider ids at
/// once (`InboundEventRepo::find_externals`).
pub async fn sent_since_and_events_by_their_ids(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let cap = f.capability().await;
    let p = f.insert_person("Customer").await;
    let mut t = uow.tenant(f.ws).await.unwrap();
    let c = t
        .conversations()
        .upsert_on_inbound(f.conversation(p.id, cap))
        .await
        .unwrap();
    let at = |s: i64| FIXED_NOW + Duration::seconds(s);
    let message = |direction: Direction, status: MsgStatus, s: i64| Message {
        id: MessageId::new_v7(),
        direction,
        author: if direction == Direction::Inbound {
            Author::Customer
        } else {
            Author::Human(f.user)
        },
        body: format!("message {s}"),
        external_id: Some(format!("provider-{s}")),
        status,
        at: at(s),
        ..f.message(c.id)
    };
    let early = message(Direction::Inbound, MsgStatus::Received, 0);
    let asked = message(Direction::Inbound, MsgStatus::Received, 10);
    let sent = message(Direction::Outbound, MsgStatus::Sent, 11);
    let failed = message(Direction::Outbound, MsgStatus::Failed, 12);
    let delivered = message(Direction::Outbound, MsgStatus::Delivered, 13);
    let held = message(Direction::Outbound, MsgStatus::Queued, 14);
    let unbound = |status: MsgStatus, s: i64| Message {
        external_id: None,
        ..message(Direction::Outbound, status, s)
    };
    let uncertain = unbound(MsgStatus::Unknown, 15);
    let sending = unbound(MsgStatus::Queued, 16);
    let lost = unbound(MsgStatus::Failed, 17);
    let before = unbound(MsgStatus::Unknown, 5);
    for m in [
        &early, &asked, &sent, &failed, &delivered, &held, &uncertain, &sending, &lost, &before,
    ] {
        t.messages().insert_if_new(m.clone()).await.unwrap();
    }
    let ids = |found: Vec<Message>| found.into_iter().map(|m| m.id).collect::<Vec<_>>();
    assert_eq!(
        ids(t.messages().sent_since(c.id, at(10), 100).await.unwrap()),
        [asked.id, sent.id, delivered.id]
    );
    assert_eq!(
        ids(t.messages().sent_since(c.id, at(10), 2).await.unwrap()),
        [sent.id, delivered.id],
        "the latest within the limit"
    );
    assert!(
        t.messages()
            .sent_since(c.id, at(20), 100)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        ids(t.messages().unbound_since(c.id, at(10), 100).await.unwrap()),
        [uncertain.id, sending.id, lost.id],
        "whatever their status, none bound to a provider id"
    );
    assert_eq!(
        ids(t.messages().unbound_since(c.id, at(10), 1).await.unwrap()),
        [lost.id],
        "the latest within the limit"
    );
    for (i, provider) in [
        (0, Provider::Meta),
        (1, Provider::Meta),
        (2, Provider::Tiktok),
    ] {
        t.inbound_events()
            .insert_if_new(
                InboundEvent {
                    id: InboundEventId::new_v7(),
                    workspace_id: f.ws,
                    provider,
                    capability_id: None,
                    external_id: format!("mid-{i}"),
                    kind: EventKind::MessageEcho,
                    payload: json!({ "n": i }),
                    received_at: at(i),
                    processed_at: None,
                },
                None,
            )
            .await
            .unwrap();
    }
    let keys = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    let mut found: Vec<String> = t
        .inbound_events()
        .find_externals(Provider::Meta, &keys(&["mid-0", "mid-1", "mid-2", "none"]))
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.external_id)
        .collect();
    found.sort();
    assert_eq!(found, ["mid-0", "mid-1"], "of the provider asked, and held");
    assert!(
        t.inbound_events()
            .find_externals(Provider::Meta, &[])
            .await
            .unwrap()
            .is_empty()
    );
    t.commit().await.unwrap();
    let mut other = uow.tenant(f.other).await.unwrap();
    assert!(
        other
            .messages()
            .sent_since(c.id, at(0), 100)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        other
            .inbound_events()
            .find_externals(Provider::Meta, &keys(&["mid-0"]))
            .await
            .unwrap()
            .is_empty()
    );
}

/// A conversation's latest message of a person (`MessageRepo::person_last_at`): authored in the
/// panel or from the Business App, never an approved automatic reply however many of those
/// follow; and the outbox rows of a page of messages in one read (`OutboxRepo::for_messages`).
pub async fn person_last_message_and_page_outbox(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let cap = f.capability().await;
    let p = f.insert_person("Customer").await;
    let mut t = uow.tenant(f.ws).await.unwrap();
    let c = t
        .conversations()
        .upsert_on_inbound(f.conversation(p.id, cap))
        .await
        .unwrap();
    assert_eq!(t.messages().person_last_at(c.id).await.unwrap(), None);
    let at = |s: i64| FIXED_NOW + Duration::seconds(s);
    let outbound = |author: Author, s: i64| Message {
        id: MessageId::new_v7(),
        direction: Direction::Outbound,
        author,
        body: "Hello".into(),
        external_id: None,
        status: MsgStatus::Sent,
        at: at(s),
        ..f.message(c.id)
    };
    let person = outbound(Author::Human(f.user), 0);
    t.messages().insert_if_new(person.clone()).await.unwrap();
    // Seventy approved automatic replies after it: none counts.
    let mut automatic = Vec::new();
    for n in 1..=70 {
        let m = outbound(Author::Human(f.user), n);
        t.messages().insert_if_new(m.clone()).await.unwrap();
        let row = OutboxRow {
            id: Uuid::now_v7(),
            workspace_id: f.ws,
            conversation_id: c.id,
            message_id: m.id,
            capability_id: cap,
            intent: json!({"text": "Hello", "auto_reply": {"run_id": null}}),
            expected_generation: 0,
            fence_snapshot: None,
            conversation_merged: false,
            state: "sent".into(),
            attempts: 1,
            last_error: None,
            created_at: at(n),
            updated_at: at(n),
        };
        t.outbox().insert(row.clone()).await.unwrap();
        automatic.push(row);
    }
    // Neither the agent's nor the customer's messages count.
    t.messages()
        .insert_if_new(outbound(Author::Agent, 80))
        .await
        .unwrap();
    t.messages()
        .insert_if_new(Message {
            id: MessageId::new_v7(),
            external_id: Some("provider-2".into()),
            at: at(81),
            ..f.message(c.id)
        })
        .await
        .unwrap();
    assert_eq!(
        t.messages().person_last_at(c.id).await.unwrap(),
        Some(at(0))
    );
    // A message from the phone's Business App is a person's.
    t.messages()
        .insert_if_new(outbound(Author::BusinessApp, 90))
        .await
        .unwrap();
    assert_eq!(
        t.messages().person_last_at(c.id).await.unwrap(),
        Some(at(90))
    );

    // The page's outbox rows: one per message that has one, none for the others.
    let mut asked: Vec<MessageId> = automatic.iter().take(3).map(|r| r.message_id).collect();
    asked.push(person.id);
    let mut found = t.outbox().for_messages(&asked).await.unwrap();
    found.sort_by_key(|r| r.created_at);
    assert_eq!(found, automatic[..3].to_vec());
    assert!(t.outbox().for_messages(&[]).await.unwrap().is_empty());
    t.commit().await.unwrap();
    let mut other = uow.tenant(f.other).await.unwrap();
    assert!(
        other
            .outbox()
            .for_messages(&asked)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(other.messages().person_last_at(c.id).await.unwrap(), None);
}

/// A savepoint (`TenantRepos::savepoint`): rolling back to it undoes only what followed it, a
/// failed call included, and the transaction still commits what came before; one taken inside
/// another is rolled back and released on its own.
pub async fn savepoint_undoes_only_what_follows(uow: Arc<dyn UnitOfWork>) {
    use jt_app::ports::reply_model::QueueRow;
    let f = Fixture::new(uow.clone()).await;
    let cap = f.capability().await;
    let kept = ConversationId::new_v7();
    let undone = ConversationId::new_v7();
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.auto_reply()
        .queue_save(&QueueRow::idle(kept, FIXED_NOW))
        .await
        .unwrap();
    t.savepoint().await.unwrap();
    t.auto_reply()
        .queue_save(&QueueRow::idle(undone, FIXED_NOW))
        .await
        .unwrap();
    // A call that fails: an outbox row for a message and conversation that do not exist.
    let failed = t
        .outbox()
        .insert(OutboxRow {
            id: Uuid::now_v7(),
            workspace_id: f.ws,
            conversation_id: ConversationId::new_v7(),
            message_id: MessageId::new_v7(),
            capability_id: cap,
            intent: json!({}),
            expected_generation: 0,
            fence_snapshot: None,
            conversation_merged: false,
            state: "queued".into(),
            attempts: 0,
            last_error: None,
            created_at: FIXED_NOW,
            updated_at: FIXED_NOW,
        })
        .await;
    assert!(failed.is_err());
    t.rollback_to_savepoint().await.unwrap();
    t.release_savepoint().await.unwrap();
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert!(t.auto_reply().queue_get(kept).await.unwrap().is_some());
    assert!(t.auto_reply().queue_get(undone).await.unwrap().is_none());
    drop(t);
    // One inside another: rolling back the inner undoes only what followed it, and releasing it
    // leaves the outer one to release.
    let (outer, inner) = (ConversationId::new_v7(), ConversationId::new_v7());
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.savepoint().await.unwrap();
    t.auto_reply()
        .queue_save(&QueueRow::idle(outer, FIXED_NOW))
        .await
        .unwrap();
    t.savepoint().await.unwrap();
    t.auto_reply()
        .queue_save(&QueueRow::idle(inner, FIXED_NOW))
        .await
        .unwrap();
    t.rollback_to_savepoint().await.unwrap();
    t.release_savepoint().await.unwrap();
    t.release_savepoint().await.unwrap();
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert!(t.auto_reply().queue_get(outer).await.unwrap().is_some());
    assert!(t.auto_reply().queue_get(inner).await.unwrap().is_none());
}

/// An automatic hand-over's mark (`AutoReplyRepo::handover_mark`): made with its row when there
/// is none, kept by a later `queue_save`, its told time moved only when told.
pub async fn auto_reply_handover_mark(uow: Arc<dyn UnitOfWork>) {
    use jt_app::ports::reply_model::QueueRow;
    let f = Fixture::new(uow.clone()).await;
    let id = ConversationId::new_v7();
    let at = |s: i64| FIXED_NOW + Duration::seconds(s);
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.auto_reply()
        .handover_mark(id, Some(3), at(0), Some("complaint"))
        .await
        .unwrap();
    let row = t.auto_reply().queue_get(id).await.unwrap().unwrap();
    assert_eq!(
        (row.auto_handed_generation, row.auto_handed_at, row.told_at),
        (Some(3), Some(at(0)), Some(at(0)))
    );
    assert_eq!(row.told_reason.as_deref(), Some("complaint"));
    // A save of the row as read before keeps the mark.
    let mut stale = QueueRow::idle(id, at(5));
    stale.due_at = Some(at(10));
    t.auto_reply().queue_save(&stale).await.unwrap();
    t.auto_reply()
        .handover_mark(id, Some(5), at(20), None)
        .await
        .unwrap();
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    let row = t.auto_reply().queue_get(id).await.unwrap().unwrap();
    assert_eq!(row.due_at, Some(at(10)));
    assert_eq!(
        (row.auto_handed_generation, row.auto_handed_at, row.told_at),
        (Some(5), Some(at(20)), Some(at(0)))
    );
    assert_eq!(row.told_reason.as_deref(), Some("complaint"));
    // An order's hand-over leaves nothing to come back from; a hand-back forgets the told.
    t.auto_reply()
        .handover_mark(id, None, at(30), None)
        .await
        .unwrap();
    t.auto_reply().line_told(id, at(30)).await.unwrap();
    assert_eq!(
        t.auto_reply()
            .queue_get(id)
            .await
            .unwrap()
            .unwrap()
            .line_told_at,
        Some(at(30))
    );
    t.auto_reply().told_clear(id).await.unwrap();
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    let row = t.auto_reply().queue_get(id).await.unwrap().unwrap();
    assert_eq!(row.auto_handed_generation, None);
    assert_eq!((row.told_at, row.told_reason), (None, None));
    assert_eq!(row.line_told_at, None);
}

/// The tasks of the owner items whose task is open.
async fn open_tasks_of(t: &mut dyn jt_app::ports::TenantRepos) -> Vec<TaskId> {
    let open = t.auto_reply().owner_items_with_open_task().await.unwrap();
    open.into_iter().filter_map(|i| i.task_id).collect()
}

/// The owner items of the automatic replies (`0056_auto_reply_owner_items`): one per conversation
/// and reason, claimed (a second claim writes nothing), replaced only while it names the task the
/// caller saw, its line recorded; the open ones are those whose task is open or that have none;
/// they put a conversation the agent holds into the default queue (`ConversationQueue::Ours`)
/// while open, whatever the conversation's state but snoozed or closed; a page counts them in one
/// read; a person's act closes those without a task; erasure's delete removes them; another
/// workspace sees none of it.
pub async fn auto_reply_owner_items(uow: Arc<dyn UnitOfWork>) {
    use jt_app::ports::reply_model::OwnerItem;
    let f = Fixture::new(uow.clone()).await;
    let cap = f.capability().await;
    let p = f.insert_person("Customer").await;
    let q = f.insert_person("Other customer").await;
    let j = f.journey(p.id);
    let mut t = uow.tenant(f.ws).await.unwrap();
    f.insert_journey(t.as_mut(), &j).await.unwrap();
    let c = t
        .conversations()
        .upsert_on_inbound(f.conversation(p.id, cap))
        .await
        .unwrap();
    let d = t
        .conversations()
        .upsert_on_inbound(f.conversation(q.id, cap))
        .await
        .unwrap();
    // Answered: the customers owe the next word.
    for id in [c.id, d.id] {
        t.conversations()
            .update_state(id, ConvState::Theirs, Some(FIXED_NOW))
            .await
            .unwrap();
    }
    let task = |title: &str| Task {
        id: TaskId::new_v7(),
        workspace_id: f.ws,
        journey_id: j.id,
        title: title.into(),
        due_at: FIXED_NOW,
        assignee: None,
        status: TaskStatus::Open,
    };
    let (first, second, third) = (task("Ask"), task("Ask again"), task("Ask anew"));
    for x in [&first, &second, &third] {
        t.tasks().insert(x.clone()).await.unwrap();
    }
    t.commit().await.unwrap();
    let ws = f.ws;
    let ours = move |uow: Arc<dyn UnitOfWork>| async move {
        let mut t = uow.tenant(ws).await.unwrap();
        let mut ids = t
            .conversations()
            .page(
                &ConversationListing::queue(ConversationQueue::Ours),
                None,
                50,
            )
            .await
            .unwrap()
            .into_iter()
            .map(|c| c.id)
            .collect::<Vec<_>>();
        ids.sort();
        ids
    };
    assert!(ours(uow.clone()).await.is_empty(), "theirs, nothing asked");
    let item = OwnerItem {
        conversation_id: c.id,
        reason: "not_covered".into(),
        task_id: Some(first.id),
        created_at: FIXED_NOW,
        line_outbox_id: None,
    };
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.auto_reply()
            .owner_item(c.id, "not_covered")
            .await
            .unwrap(),
        None
    );
    assert!(t.auto_reply().owner_item_insert(&item).await.unwrap());
    // A second claim of the same conversation and reason writes nothing.
    let rival = OwnerItem {
        task_id: Some(second.id),
        ..item.clone()
    };
    assert!(!t.auto_reply().owner_item_insert(&rival).await.unwrap());
    let line = Uuid::now_v7();
    t.auto_reply()
        .owner_item_line(c.id, "not_covered", line)
        .await
        .unwrap();
    let item = OwnerItem {
        line_outbox_id: Some(line),
        ..item
    };
    let other_reason = OwnerItem {
        reason: "limit_spend".into(),
        task_id: Some(second.id),
        created_at: FIXED_NOW + Duration::seconds(1),
        line_outbox_id: None,
        ..item.clone()
    };
    assert!(
        t.auto_reply()
            .owner_item_insert(&other_reason)
            .await
            .unwrap()
    );
    // Without a journey: an item with no task, open until a person acts.
    let untasked = OwnerItem {
        conversation_id: d.id,
        reason: "failed".into(),
        task_id: None,
        created_at: FIXED_NOW,
        line_outbox_id: None,
    };
    assert!(t.auto_reply().owner_item_insert(&untasked).await.unwrap());
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.auto_reply()
            .owner_item(c.id, "not_covered")
            .await
            .unwrap(),
        Some(item.clone())
    );
    assert_eq!(
        t.auto_reply().owner_items_open(c.id).await.unwrap(),
        vec![item.clone(), other_reason.clone()]
    );
    assert_eq!(
        t.auto_reply().owner_items_open(d.id).await.unwrap(),
        vec![untasked.clone()]
    );
    let mut counts = t
        .auto_reply()
        .owner_items_open_counts(&[c.id, d.id, ConversationId::new_v7()])
        .await
        .unwrap();
    counts.sort();
    let mut expected = vec![(c.id, 2), (d.id, 1)];
    expected.sort();
    assert_eq!(counts, expected);
    assert!(
        t.auto_reply()
            .owner_items_open_counts(&[])
            .await
            .unwrap()
            .is_empty()
    );
    let mut open = open_tasks_of(t.as_mut()).await;
    open.sort();
    let mut both = vec![first.id, second.id];
    both.sort();
    assert_eq!(open, both, "only items with a task");
    t.commit().await.unwrap();
    let mut both = vec![c.id, d.id];
    both.sort();
    assert_eq!(
        ours(uow.clone()).await,
        both,
        "the agent's, with the owner asked"
    );
    // A person holds one: the executor's queues as before.
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.conversations()
        .update_executor(c.id, Executor::Human { user_id: None })
        .await
        .unwrap();
    t.commit().await.unwrap();
    assert_eq!(ours(uow.clone()).await, vec![d.id]);
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.conversations()
        .update_executor(c.id, Executor::Agent)
        .await
        .unwrap();
    // A person's act closes the item without a task only.
    t.auto_reply()
        .owner_items_close_untasked(d.id)
        .await
        .unwrap();
    t.auto_reply()
        .owner_items_close_untasked(c.id)
        .await
        .unwrap();
    // Done or cancelled: no longer open.
    t.tasks()
        .set_status(first.id, TaskStatus::Done)
        .await
        .unwrap();
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.auto_reply().owner_item(d.id, "failed").await.unwrap(),
        None
    );
    assert_eq!(
        t.auto_reply().owner_items_open(c.id).await.unwrap(),
        vec![other_reason.clone()]
    );
    assert_eq!(open_tasks_of(t.as_mut()).await, vec![second.id]);
    // Replaced only while it names the task the caller saw: a new point for the done one.
    let renewed = OwnerItem {
        task_id: Some(third.id),
        created_at: FIXED_NOW + Duration::minutes(5),
        line_outbox_id: None,
        ..item.clone()
    };
    assert!(
        !t.auto_reply()
            .owner_item_replace(&renewed, Some(second.id))
            .await
            .unwrap()
    );
    assert!(
        t.auto_reply()
            .owner_item_replace(&renewed, Some(first.id))
            .await
            .unwrap()
    );
    assert!(
        !t.auto_reply()
            .owner_item_replace(&renewed, Some(first.id))
            .await
            .unwrap(),
        "once"
    );
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.auto_reply()
            .owner_item(c.id, "not_covered")
            .await
            .unwrap(),
        Some(renewed.clone()),
        "its line cleared"
    );
    t.tasks()
        .set_status(second.id, TaskStatus::Cancelled)
        .await
        .unwrap();
    t.tasks()
        .set_status(third.id, TaskStatus::Done)
        .await
        .unwrap();
    t.commit().await.unwrap();
    assert!(ours(uow.clone()).await.is_empty());
    // Another workspace sees none of it; the delete removes the conversation's items.
    let mut other = uow.tenant(f.other).await.unwrap();
    assert_eq!(
        other
            .auto_reply()
            .owner_item(c.id, "not_covered")
            .await
            .unwrap(),
        None
    );
    assert!(
        other
            .auto_reply()
            .owner_items_open_counts(&[c.id, d.id])
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        other
            .auto_reply()
            .owner_items_with_open_task()
            .await
            .unwrap()
            .is_empty()
    );
    drop(other);
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.auto_reply().owner_items_delete(c.id).await.unwrap();
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.auto_reply()
            .owner_item(c.id, "not_covered")
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        t.auto_reply()
            .owner_item(c.id, "limit_spend")
            .await
            .unwrap(),
        None
    );
}

/// Two bundles claim the same conversation's owner item for one reason at once
/// (`AutoReplyRepo::owner_item_insert`): the second waits for the first and, once it committed,
/// writes nothing; the stored item is the first's.
pub async fn auto_reply_owner_item_claimed_once(uow: Arc<dyn UnitOfWork>) {
    use jt_app::ports::reply_model::OwnerItem;
    let f = Fixture::new(uow.clone()).await;
    let id = ConversationId::new_v7();
    let item = |task: TaskId| OwnerItem {
        conversation_id: id,
        reason: "not_covered".into(),
        task_id: Some(task),
        created_at: FIXED_NOW,
        line_outbox_id: None,
    };
    let (mine, theirs) = (TaskId::new_v7(), TaskId::new_v7());
    let mut first = uow.tenant(f.ws).await.unwrap();
    assert!(
        first
            .auto_reply()
            .owner_item_insert(&item(mine))
            .await
            .unwrap()
    );
    let (second_uow, ws, rival) = (uow.clone(), f.ws, item(theirs));
    let second = tokio::spawn(async move {
        let mut t = second_uow.tenant(ws).await.unwrap();
        let won = t.auto_reply().owner_item_insert(&rival).await.unwrap();
        t.commit().await.unwrap();
        won
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    first.commit().await.unwrap();
    assert!(!second.await.unwrap(), "the second claim writes nothing");
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.auto_reply()
            .owner_item(id, "not_covered")
            .await
            .unwrap()
            .and_then(|i| i.task_id),
        Some(mine)
    );
}

/// A message stored with no text (empty, or spaces only) takes a text once
/// (`MessageRepo::fill_blank_body`); one that has text, another workspace's, or an unknown one is
/// left as it is; the conversation's time does not move.
pub async fn blank_bodies_are_filled_once(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let cap = f.capability().await;
    let p = f.insert_person("Ornek").await;
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let c = t
        .conversations()
        .upsert_on_inbound(f.conversation(p.id, cap))
        .await
        .unwrap();
    let blank = Message {
        body: " \n".into(),
        external_id: Some("provider-blank".into()),
        ..f.message(c.id)
    };
    let text = f.message(c.id);
    t.messages().insert_if_new(blank.clone()).await.unwrap();
    t.messages().insert_if_new(text.clone()).await.unwrap();
    t.commit().await.unwrap();
    let updated = {
        let mut t = f.uow.tenant(f.ws).await.unwrap();
        t.conversations()
            .get(c.id)
            .await
            .unwrap()
            .unwrap()
            .updated_at
    };

    let mut t = f.uow.tenant(f.other).await.unwrap();
    assert!(
        !t.messages()
            .fill_blank_body(blank.id, "[image]")
            .await
            .unwrap()
    );
    drop(t);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert!(
        t.messages()
            .fill_blank_body(blank.id, "[image]")
            .await
            .unwrap()
    );
    assert!(
        !t.messages()
            .fill_blank_body(blank.id, "[audio]")
            .await
            .unwrap()
    );
    assert!(
        !t.messages()
            .fill_blank_body(text.id, "[audio]")
            .await
            .unwrap()
    );
    assert!(
        !t.messages()
            .fill_blank_body(MessageId::new_v7(), "[audio]")
            .await
            .unwrap()
    );
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.messages().get(blank.id).await.unwrap().unwrap().body,
        "[image]"
    );
    assert_eq!(
        t.messages().get(text.id).await.unwrap().unwrap().body,
        "Hello"
    );
    assert_eq!(
        t.conversations()
            .get(c.id)
            .await
            .unwrap()
            .unwrap()
            .updated_at,
        updated
    );
}

/// A message the provider knows takes a new body only from the body it has (`MessageRepo::
/// replace_body`), and the deleted mark whatever its body is (`MessageRepo::delete_body`): a body
/// changed meanwhile (for an edit), a message without a provider id, another workspace's or an
/// unknown one is left as it is; nothing else of the message changes and the conversation's time
/// does not move.
pub async fn bodies_are_replaced_only_from_what_they_were(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let cap = f.capability().await;
    let p = f.insert_person("Ornek").await;
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let c = t
        .conversations()
        .upsert_on_inbound(f.conversation(p.id, cap))
        .await
        .unwrap();
    let known = Message {
        external_id: Some("provider-known".into()),
        body: "Merhaba, 450 TL".into(),
        ..f.message(c.id)
    };
    let ours = Message {
        external_id: None,
        body: "Merhaba".into(),
        ..f.message(c.id)
    };
    t.messages().insert_if_new(known.clone()).await.unwrap();
    t.messages().insert_if_new(ours.clone()).await.unwrap();
    t.commit().await.unwrap();
    let updated = {
        let mut t = f.uow.tenant(f.ws).await.unwrap();
        t.conversations()
            .get(c.id)
            .await
            .unwrap()
            .unwrap()
            .updated_at
    };

    let mut t = f.uow.tenant(f.other).await.unwrap();
    assert!(
        !t.messages()
            .replace_body(known.id, "Merhaba, 450 TL", "[deleted]")
            .await
            .unwrap()
    );
    drop(t);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert!(
        !t.messages()
            .replace_body(known.id, "Merhaba", "[deleted]")
            .await
            .unwrap(),
        "not the body it has"
    );
    assert!(
        !t.messages()
            .replace_body(ours.id, "Merhaba", "[deleted]")
            .await
            .unwrap(),
        "no provider id"
    );
    assert!(
        !t.messages()
            .replace_body(MessageId::new_v7(), "x", "[deleted]")
            .await
            .unwrap()
    );
    assert!(
        t.messages()
            .replace_body(known.id, "Merhaba, 450 TL", "Merhaba, 500 TL")
            .await
            .unwrap()
    );
    assert!(
        t.messages()
            .replace_body(known.id, "Merhaba, 500 TL", "[deleted]")
            .await
            .unwrap()
    );
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.messages().get(known.id).await.unwrap().unwrap(),
        Message {
            body: "[deleted]".into(),
            ..known
        }
    );
    assert_eq!(t.messages().get(ours.id).await.unwrap().unwrap(), ours);
    assert_eq!(
        t.conversations()
            .get(c.id)
            .await
            .unwrap()
            .unwrap()
            .updated_at,
        updated
    );
    drop(t);

    // A deletion (`MessageRepo::delete_body`) marks a message whatever its body is now, once;
    // never one without a provider id, nor another workspace's.
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let shared = Message {
        external_id: Some("provider-shared".into()),
        body: "[shared post: Yeni sezon]".into(),
        ..f.message(c.id)
    };
    t.messages().insert_if_new(shared.clone()).await.unwrap();
    t.commit().await.unwrap();
    let updated = {
        let mut t = f.uow.tenant(f.ws).await.unwrap();
        t.conversations()
            .get(c.id)
            .await
            .unwrap()
            .unwrap()
            .updated_at
    };
    let mut t = f.uow.tenant(f.other).await.unwrap();
    assert!(
        !t.messages()
            .delete_body(shared.id, "[deleted]")
            .await
            .unwrap()
    );
    drop(t);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert!(
        !t.messages()
            .delete_body(ours.id, "[deleted]")
            .await
            .unwrap()
    );
    assert!(
        t.messages()
            .delete_body(shared.id, "[deleted]")
            .await
            .unwrap()
    );
    assert!(
        !t.messages()
            .delete_body(shared.id, "[deleted]")
            .await
            .unwrap()
    );
    assert!(
        !t.messages()
            .delete_body(known.id, "[deleted]")
            .await
            .unwrap()
    );
    t.commit().await.unwrap();
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.messages().get(shared.id).await.unwrap().unwrap(),
        Message {
            body: "[deleted]".into(),
            ..shared
        }
    );
    assert_eq!(t.messages().get(ours.id).await.unwrap().unwrap(), ours);
    assert_eq!(
        t.conversations()
            .get(c.id)
            .await
            .unwrap()
            .unwrap()
            .updated_at,
        updated
    );
}

/// The event of a message its sender deleted is masked once (`InboundEventRepo::mask_unsent`):
/// its payload as an erasure masks one, marked `unsent`, and its delivery's raw body gone, which
/// the delivery's first event holds (its siblings share its receive time); nothing else of it
/// changes, and another delivery keeps its raw body. Again, another workspace's, or an unknown
/// one: nothing.
pub async fn an_unsent_events_payload_is_masked_once(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let cap = f.capability().await;
    let payload = json!({"messaging": {
        "sender": {"id": "3000000000000001"},
        "recipient": {"id": "17841400000000001"},
        "timestamp": 1790000040000u64,
        "message": {"mid": "m_1", "text": "Bunun fiyatı 450 TL mi?",
            "attachments": [{"type": "image", "payload": {"url": "https://lookaside.fbsbx.com/x"}}]}
    }});
    let event = |external: &str, payload: serde_json::Value, at| InboundEvent {
        id: InboundEventId::new_v7(),
        workspace_id: f.ws,
        provider: Provider::Meta,
        capability_id: Some(cap),
        external_id: external.into(),
        kind: EventKind::Message,
        payload,
        received_at: at,
        processed_at: Some(FIXED_NOW),
    };
    let later = FIXED_NOW + Duration::seconds(5);
    // The delivery's raw body is kept beside its first event (`m_0`), not beside `m_1`.
    let first = event(
        "m_0",
        json!({"messaging": {"message": {"mid": "m_0", "text": "x"}}}),
        FIXED_NOW,
    );
    let deleted = event("m_1", payload.clone(), FIXED_NOW);
    let sibling = event(
        "m_2",
        json!({"messaging": {"message": {"mid": "m_2", "text": "x"}}}),
        FIXED_NOW,
    );
    let apart = event(
        "m_3",
        json!({"messaging": {"message": {"mid": "m_3", "text": "y"}}}),
        later,
    );
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    for (e, raw) in [
        (&first, Some(b"one delivery naming m_1".to_vec())),
        (&deleted, None),
        (&sibling, None),
        (&apart, Some(b"another delivery".to_vec())),
    ] {
        t.inbound_events()
            .insert_if_new(e.clone(), raw)
            .await
            .unwrap();
    }
    t.commit().await.unwrap();

    let mut t = f.uow.tenant(f.other).await.unwrap();
    assert!(!t.inbound_events().mask_unsent(deleted.id).await.unwrap());
    drop(t);
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    assert!(
        !t.inbound_events()
            .mask_unsent(InboundEventId::new_v7())
            .await
            .unwrap()
    );
    assert!(t.inbound_events().mask_unsent(deleted.id).await.unwrap());
    assert!(!t.inbound_events().mask_unsent(deleted.id).await.unwrap());
    t.commit().await.unwrap();

    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let masked = t
        .inbound_events()
        .find_external(Provider::Meta, "m_1")
        .await
        .unwrap()
        .unwrap();
    let mut expected = payload;
    jt_app::usecases::inbox::erasure::mask_personal(&mut expected);
    expected["unsent"] = json!(true);
    assert_eq!(
        masked,
        InboundEvent {
            payload: expected,
            ..deleted.clone()
        }
    );
    assert!(!masked.payload.to_string().contains("450"));
    assert!(!masked.payload.to_string().contains("lookaside"));
    // The others keep their payloads.
    assert_eq!(
        t.inbound_events()
            .find_external(Provider::Meta, "m_3")
            .await
            .unwrap()
            .unwrap(),
        apart
    );
    assert_eq!(
        t.inbound_events()
            .find_external(Provider::Meta, "m_2")
            .await
            .unwrap()
            .unwrap(),
        sibling
    );
    // No raw body of that delivery is left; another delivery's stays.
    assert_eq!(
        t.inbound_events()
            .purge_raw_before(FIXED_NOW + Duration::seconds(1))
            .await
            .unwrap(),
        0,
        "the delivery of m_1 keeps no raw body"
    );
    assert_eq!(
        t.inbound_events()
            .purge_raw_before(later + Duration::seconds(1))
            .await
            .unwrap(),
        1,
        "another delivery keeps its own"
    );
}

/// A conversation page by platform and newest first (`0065_inbox_latest_first`): ordered by
/// `Conversation::activity_at` descending with the id as the tie-breaker (the latest inbound
/// message, else the latest outbound one, else the creation), filtered by capability kind before
/// the limit, paged by that key without a repeat, even when a conversation moves to the top
/// between two pages; the creation order keeps its ascending pages with the same filter; the
/// counts by kind are the workspace's alone.
pub async fn conversation_pages_by_platform_and_latest_first(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let at = |minutes: i64| FIXED_NOW + Duration::minutes(minutes);
    let whatsapp = f.capability_of("whatsapp_cloud").await;
    let sms = f.capability_of("sms_line").await;
    let instagram = f.capability_of("instagram").await;
    let facebook = f.capability_of("facebook_page").await;
    // (capability, kind, created, latest inbound): one per person.
    let plan = [
        (whatsapp, "whatsapp_cloud", 0, 60),
        (sms, "sms_line", 10, 180),
        (instagram, "instagram", 20, 120),
        (facebook, "facebook_page", 30, 180),
        (whatsapp, "whatsapp_cloud", 40, 30),
    ];
    let mut ids = Vec::new();
    for (i, (cap, kind, created, inbound)) in plan.into_iter().enumerate() {
        let p = f.insert_person(&format!("Customer {i}")).await;
        let mut t = uow.tenant(f.ws).await.unwrap();
        t.people().set_write_time(at(created)).await.unwrap();
        let c = t
            .conversations()
            .upsert_on_inbound(Conversation {
                kind_key: kind.into(),
                last_inbound_at: Some(at(inbound)),
                ..f.conversation(p.id, cap)
            })
            .await
            .unwrap();
        t.commit().await.unwrap();
        ids.push(c.id);
    }
    // Written to, never by the customer: its latest outbound message orders it.
    let quiet = f.insert_person("Quiet").await;
    let mut t = uow.tenant(f.ws).await.unwrap();
    let outbound = Conversation {
        created_at: at(50),
        updated_at: at(50),
        last_inbound_at: None,
        ..f.conversation(quiet.id, sms)
    };
    t.conversations()
        .insert_for_send(outbound.clone())
        .await
        .unwrap();
    let revision = t
        .conversations()
        .send_state(outbound.id)
        .await
        .unwrap()
        .activity_revision;
    t.conversations()
        .record_outbound(outbound.id, revision, at(150))
        .await
        .unwrap();
    t.commit().await.unwrap();
    // Never written to at all: its creation orders it.
    let silent = f.insert_person("Silent").await;
    let mut t = uow.tenant(f.ws).await.unwrap();
    let created_only = Conversation {
        created_at: at(55),
        updated_at: at(55),
        kind_key: "whatsapp_cloud".into(),
        last_inbound_at: None,
        ..f.conversation(silent.id, whatsapp)
    };
    t.conversations()
        .insert_for_send(created_only.clone())
        .await
        .unwrap();
    t.commit().await.unwrap();

    let latest = |kinds: Option<Vec<&str>>| ConversationListing {
        queue: ConversationQueue::All,
        kinds: kinds.map(|k| k.into_iter().map(str::to_owned).collect()),
        order: ConversationOrder::Latest,
    };
    let ws = f.ws;
    let read = |listing: ConversationListing, after, limit| {
        let uow = uow.clone();
        async move {
            let mut t = uow.tenant(ws).await.unwrap();
            t.conversations()
                .page(&listing, after, limit)
                .await
                .unwrap()
        }
    };
    // The two at 180 minutes tie on the key: the greater id first.
    let (first, second) = if ids[1] > ids[3] {
        (ids[1], ids[3])
    } else {
        (ids[3], ids[1])
    };
    let expected = vec![
        first,
        second,
        outbound.id,
        ids[2],
        ids[0],
        created_only.id,
        ids[4],
    ];
    let all = read(latest(None), None, 50).await;
    assert_eq!(all.iter().map(|c| c.id).collect::<Vec<_>>(), expected);
    // Page by page, two at a time: the same rows, none twice.
    let mut paged = Vec::new();
    let mut after = None;
    loop {
        let page = read(latest(None), after, 2).await;
        after = page.last().map(|c| (c.activity_at(), c.id));
        paged.extend(page.iter().map(|c| c.id));
        if page.len() < 2 {
            break;
        }
    }
    assert_eq!(paged, expected);
    // The comments of both public channels, newest first; filtered before the limit.
    let comments = read(latest(Some(vec!["instagram", "facebook_page"])), None, 2).await;
    assert_eq!(
        comments.iter().map(|c| c.id).collect::<Vec<_>>(),
        [ids[3], ids[2]]
    );
    let whatsapp_only = read(latest(Some(vec!["whatsapp_cloud"])), None, 50).await;
    assert_eq!(
        whatsapp_only.iter().map(|c| c.id).collect::<Vec<_>>(),
        [ids[0], created_only.id, ids[4]]
    );
    assert!(read(latest(Some(vec![])), None, 50).await.is_empty());
    // The creation order keeps its ascending pages, with the same filter.
    let created = read(
        ConversationListing {
            kinds: Some(vec!["whatsapp_cloud".into()]),
            ..ConversationListing::queue(ConversationQueue::All)
        },
        Some((at(0), ids[0])),
        50,
    )
    .await;
    assert_eq!(
        created.iter().map(|c| c.id).collect::<Vec<_>>(),
        [ids[4], created_only.id]
    );

    // A new message moves the oldest to the top between two pages: the later page does not show
    // it again, nor repeat the first; the first page, read again, starts with it.
    let page = read(latest(None), None, 3).await;
    let cursor = page.last().map(|c| (c.activity_at(), c.id));
    let mut t = uow.tenant(f.ws).await.unwrap();
    let mover = t.conversations().get(ids[4]).await.unwrap().unwrap();
    t.conversations()
        .upsert_on_inbound(Conversation {
            kind_key: "whatsapp_cloud".into(),
            last_inbound_at: Some(at(300)),
            ..f.conversation(mover.person_id, whatsapp)
        })
        .await
        .unwrap();
    t.commit().await.unwrap();
    let rest = read(latest(None), cursor, 50).await;
    let rest: Vec<_> = rest.iter().map(|c| c.id).collect();
    assert_eq!(rest, [ids[2], ids[0], created_only.id]);
    assert!(page.iter().all(|c| !rest.contains(&c.id)));
    assert_eq!(read(latest(None), None, 1).await[0].id, ids[4]);

    // Counted by kind, in kind order; another workspace has none of them.
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        t.conversations().kind_counts().await.unwrap(),
        [
            ("facebook_page".to_owned(), 1),
            ("instagram".to_owned(), 1),
            ("sms_line".to_owned(), 2),
            ("whatsapp_cloud".to_owned(), 3),
        ]
    );
    drop(t);
    let mut other = uow.tenant(f.other).await.unwrap();
    assert!(
        other
            .conversations()
            .kind_counts()
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        other
            .conversations()
            .page(&latest(None), None, 50)
            .await
            .unwrap()
            .is_empty()
    );
}

/// The latest message of each of a page's conversations in one read (`0065_inbox_latest_first`):
/// the newest by `(at, id)` that arrived or left us (inbound, or outbound and sent or delivered:
/// never a reply held for approval, a refused or a failed one, nor one whose fate is unknown),
/// its body cut to `LATEST_BODY_CHARS` characters and marked `cut` when it was longer; nothing for
/// a conversation without such a message, for an erased person's, or for another workspace's.
pub async fn latest_messages_of_a_page(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let cap = f.capability().await;
    let p = f.insert_person("Talker").await;
    let q = f.insert_person("Erased").await;
    let r = f.insert_person("Silent").await;
    let mut unsent_people = Vec::new();
    for i in 0..4 {
        unsent_people.push(f.insert_person(&format!("Unsent {i}")).await);
    }
    let delivered_person = f.insert_person("Delivered").await;
    let bound_people = [
        f.insert_person("Bound 0").await,
        f.insert_person("Bound 1").await,
    ];
    let mut t = uow.tenant(f.ws).await.unwrap();
    let conversation = |person: PersonId| f.conversation(person, cap);
    let c = t
        .conversations()
        .upsert_on_inbound(conversation(p.id))
        .await
        .unwrap();
    let d = t
        .conversations()
        .upsert_on_inbound(conversation(q.id))
        .await
        .unwrap();
    let e = t
        .conversations()
        .upsert_on_inbound(conversation(r.id))
        .await
        .unwrap();
    let long = "ş".repeat(LATEST_BODY_CHARS + 50);
    let message = |conversation: ConversationId, minutes: i64, body: &str, direction| Message {
        id: MessageId::new_v7(),
        external_id: None,
        body: body.into(),
        direction,
        author: if direction == Direction::Inbound {
            Author::Customer
        } else {
            Author::Agent
        },
        status: if direction == Direction::Inbound {
            MsgStatus::Received
        } else {
            MsgStatus::Sent
        },
        at: FIXED_NOW + Duration::minutes(minutes),
        ..f.message(conversation)
    };
    let older = message(c.id, 1, "[image]\nCaption", Direction::Inbound);
    let newest = message(c.id, 5, &long, Direction::Outbound);
    let tied = message(c.id, 5, "tie", Direction::Inbound);
    let theirs = message(d.id, 2, "Erase me", Direction::Inbound);
    for m in [&older, &newest, &tied, &theirs] {
        t.messages().insert_if_new(m.clone()).await.unwrap();
    }
    // A conversation whose newest row never left: held for approval (queued), refused by a fence,
    // failed at the provider, or of unknown fate. Each previews the message before it.
    let mut unsent = Vec::new();
    for (person, status) in unsent_people.iter().zip([
        MsgStatus::Queued,
        MsgStatus::Refused {
            reason: "suppressed".into(),
        },
        MsgStatus::Failed,
        MsgStatus::Unknown,
    ]) {
        let conv = t
            .conversations()
            .upsert_on_inbound(conversation(person.id))
            .await
            .unwrap();
        let before = message(conv.id, 1, "Fiyat nedir?", Direction::Inbound);
        let sent = message(conv.id, 2, "Bakıyorum", Direction::Outbound);
        let never = Message {
            status,
            ..message(conv.id, 9, "Merhaba, fiyat 900 TL", Direction::Outbound)
        };
        for m in [&before, &sent, &never] {
            t.messages().insert_if_new(m.clone()).await.unwrap();
        }
        unsent.push((conv.id, sent));
    }
    // Delivered is a message that left us too.
    let delivered_conv = t
        .conversations()
        .upsert_on_inbound(conversation(delivered_person.id))
        .await
        .unwrap();
    let delivered = Message {
        status: MsgStatus::Delivered,
        ..message(delivered_conv.id, 3, "Shipped", Direction::Outbound)
    };
    t.messages().insert_if_new(delivered.clone()).await.unwrap();
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    t.people()
        .set_erased(q.id, FIXED_NOW + Duration::minutes(10))
        .await
        .unwrap();
    t.commit().await.unwrap();

    let mut t = uow.tenant(f.ws).await.unwrap();
    let ids: Vec<ConversationId> = unsent.iter().map(|(id, _)| *id).collect();
    let mut previews = t.messages().latest_for(&ids).await.unwrap();
    previews.sort_by_key(|m| ids.iter().position(|id| *id == m.conversation_id));
    assert_eq!(previews.len(), unsent.len(), "{previews:?}");
    for (latest, (id, sent)) in previews.iter().zip(&unsent) {
        assert_eq!(latest.conversation_id, *id);
        assert_eq!(
            latest.body, sent.body,
            "the message before the one that never left"
        );
        assert_eq!(latest.at, sent.at);
        assert!(!latest.cut);
    }
    let shown = t.messages().latest_for(&[delivered_conv.id]).await.unwrap();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].body, "Shipped");
    drop(t);

    let mut t = uow.tenant(f.ws).await.unwrap();
    let latest = t.messages().latest_for(&[c.id, d.id, e.id]).await.unwrap();
    let winner = if newest.id > tied.id { &newest } else { &tied };
    assert_eq!(latest.len(), 1, "{latest:?}");
    assert_eq!(latest[0].conversation_id, c.id);
    assert_eq!(latest[0].direction, winner.direction);
    assert_eq!(latest[0].at, winner.at);
    let expected: String = winner.body.chars().take(LATEST_BODY_CHARS).collect();
    assert_eq!(latest[0].body, expected);
    assert_eq!(
        latest[0].cut,
        winner.body.chars().count() > LATEST_BODY_CHARS
    );
    assert!(t.messages().latest_for(&[]).await.unwrap().is_empty());
    drop(t);
    let mut other = uow.tenant(f.other).await.unwrap();
    assert!(
        other
            .messages()
            .latest_for(&[c.id])
            .await
            .unwrap()
            .is_empty()
    );

    // `cut` says the read stopped short: a body of exactly the bound is whole, one more is cut.
    let mut t = uow.tenant(f.ws).await.unwrap();
    let mut bounded = Vec::new();
    for (person, extra) in bound_people.iter().zip([0, 1]) {
        let conv = t
            .conversations()
            .upsert_on_inbound(conversation(person.id))
            .await
            .unwrap();
        let body = format!("[document: {}", "a".repeat(LATEST_BODY_CHARS + extra));
        let body: String = body.chars().take(LATEST_BODY_CHARS + extra).collect();
        t.messages()
            .insert_if_new(message(conv.id, 1, &body, Direction::Inbound))
            .await
            .unwrap();
        bounded.push(conv.id);
    }
    let read = t.messages().latest_for(&bounded).await.unwrap();
    let of = |id: ConversationId| read.iter().find(|m| m.conversation_id == id).unwrap();
    assert!(!of(bounded[0]).cut);
    assert!(of(bounded[1]).cut);
    assert_eq!(of(bounded[1]).body.chars().count(), LATEST_BODY_CHARS);
}

/// Message pages both ways: `page` oldest first after its key, `page_before` newest first before
/// its key, ties on `at` broken by id, other conversations never mixed in.
pub async fn message_pages_read_both_ways(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow).await;
    let p = f.insert_person("Pages").await;
    let cap = f.capability().await;
    let other_cap = f.capability().await;
    let mut t = f.uow.tenant(f.ws).await.unwrap();
    let c = t
        .conversations()
        .upsert_on_inbound(f.conversation(p.id, cap))
        .await
        .unwrap();
    let mut rows = Vec::new();
    for n in 0..5i64 {
        let mut m = f.message(c.id);
        m.external_id = Some(format!("page-{n}"));
        // Two share a time: the id breaks the tie.
        m.at = FIXED_NOW + Duration::minutes(n.min(3));
        t.messages().insert_if_new(m.clone()).await.unwrap();
        rows.push(m);
    }
    rows.sort_by_key(|m| (m.at, m.id));
    let ids = |v: Vec<Message>| v.into_iter().map(|m| m.id).collect::<Vec<_>>();
    let all: Vec<_> = rows.iter().map(|m| m.id).collect();
    let newest = ids(t.messages().page_before(c.id, None, 2).await.unwrap());
    assert_eq!(newest, vec![all[4], all[3]]);
    let key = (rows[3].at, rows[3].id);
    let older = ids(t.messages().page_before(c.id, Some(key), 10).await.unwrap());
    assert_eq!(older, vec![all[2], all[1], all[0]]);
    let after = ids(t
        .messages()
        .page(c.id, Some((rows[1].at, rows[1].id)), 10)
        .await
        .unwrap());
    assert_eq!(after, vec![all[2], all[3], all[4]]);
    let other = t
        .conversations()
        .upsert_on_inbound(f.conversation(p.id, other_cap))
        .await
        .unwrap();
    assert!(
        t.messages()
            .page_before(other.id, None, 10)
            .await
            .unwrap()
            .is_empty()
    );
}

/// How a workspace was started is kept whole and apart from its neighbours', a person's second
/// step is theirs alone, and the people nobody dealt with for long are found.
pub async fn setup_two_step_and_idle_people(uow: Arc<dyn UnitOfWork>) {
    use jt_app::ports::setup::{DataRequest, RequestKind, SetupState, TwoStepRow};
    let f = Fixture::new(uow.clone()).await;
    let other = Fixture::new(uow.clone()).await;
    let quiet = f.insert_person("Quiet").await;
    let dealing = f.insert_person("Dealing").await;
    let written = SetupState {
        started_on: Some(FIXED_NOW.date()),
        link: Some(uuid::Uuid::from_u128(7)),
        link_by: Some(f.user),
        keep_months: Some(6),
        requests: vec![DataRequest {
            id: uuid::Uuid::from_u128(8),
            kind: RequestKind::Delete,
            person_id: Some(quiet.id),
            note: "wrote on Instagram".into(),
            at: FIXED_NOW,
            due: FIXED_NOW + Duration::days(30),
            closed_at: None,
            closed_by: None,
        }],
        ..SetupState::default()
    };
    let later = FIXED_NOW + Duration::days(1);
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(t.workspace().setup().await.unwrap(), SetupState::default());
    for months in [3, 6] {
        let s = SetupState {
            keep_months: Some(months),
            ..written.clone()
        };
        t.workspace().save_setup(&s).await.unwrap();
    }
    let journey = Journey {
        opened_at: later,
        updated_at: later,
        ..f.journey(dealing.id)
    };
    f.insert_journey(t.as_mut(), &journey).await.unwrap();
    t.commit().await.unwrap();
    let mut t = uow.tenant(f.ws).await.unwrap();
    assert_eq!(t.workspace().setup().await.unwrap(), written);
    let idle = t.workspace().idle_people(FIXED_NOW, 50).await.unwrap();
    assert!(idle.is_empty(), "came in that day");
    let idle = t.workspace().idle_people(later, 50).await.unwrap();
    assert_eq!(idle, [quiet.id]);
    drop(t);
    let mut t = uow.tenant(other.ws).await.unwrap();
    assert_eq!(t.workspace().setup().await.unwrap(), SetupState::default());
    assert!(
        t.workspace()
            .idle_people(later, 50)
            .await
            .unwrap()
            .is_empty()
    );
    drop(t);

    let row = TwoStepRow {
        user_id: f.user,
        secret: vec![1, 2, 3],
        confirmed_at: Some(FIXED_NOW),
        recovery: vec!["a".into(), "b".into()],
        last_step: 59_000_000,
        failed: 2,
        locked_until: Some(later),
    };
    let mut u = uow.user().await.unwrap();
    u.users()
        .save_two_step(&TwoStepRow {
            confirmed_at: None,
            ..row.clone()
        })
        .await
        .unwrap();
    u.users().save_two_step(&row).await.unwrap();
    u.commit().await.unwrap();
    let mut u = uow.user().await.unwrap();
    assert_eq!(u.users().two_step(f.user).await.unwrap(), Some(row));
    assert_eq!(u.users().two_step(other.user).await.unwrap(), None);
    u.users().delete_two_step(f.user).await.unwrap();
    assert_eq!(u.users().two_step(f.user).await.unwrap(), None);
}
