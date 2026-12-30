//! The sales module's repository contract (`jt_app::ports::sales`), run against the in-memory
//! fake and PostgreSQL: the stage list, an order's round trip and its request key, and an
//! approval's answer, each scoped to its workspace.

use std::sync::Arc;

use jt_app::ports::UnitOfWork;
use jt_app::ports::sales::{ApprovalAnswer, ApprovalRow, Approver, OrderRow, OrderStep, StageRow};
use jt_ledger::Actor;
use time::Duration;
use uuid::Uuid;

use crate::fakes::FIXED_NOW;
use crate::inbox_contract::Fixture;

fn stage(key: &str) -> StageRow {
    StageRow {
        key: key.into(),
        label: key.to_uppercase(),
        needs_approval: key == "proof",
        needs_payment: false,
        needs_full_payment: false,
    }
}

/// Stages, an order and an approval go in and come back as they were; a taken request key is
/// refused; nothing is seen from another workspace.
pub async fn stages_orders_and_approvals(uow: Arc<dyn UnitOfWork>) {
    let f = Fixture::new(uow.clone()).await;
    let person = f.insert_person("Ada").await;
    let journey = f.journey(person.id);
    let mut r = uow.tenant(f.ws).await.unwrap();
    f.insert_journey(r.as_mut(), &journey).await.unwrap();
    assert_eq!(r.sales().stages().await.unwrap(), None);
    let stages = vec![stage("deposit"), stage("proof"), stage("shipped")];
    r.sales().save_stages(&stages, FIXED_NOW).await.unwrap();
    r.sales().save_stages(&stages, FIXED_NOW).await.unwrap();
    let actor = Actor::Human { user_id: f.user };
    let mut order = OrderRow {
        id: Uuid::now_v7(),
        workspace_id: f.ws,
        journey_id: journey.id,
        request_key: "o-1".into(),
        product: "Figür".into(),
        amount_minor: 300_000,
        currency: "TRY".into(),
        paid_minor: 0,
        stage: "deposit".into(),
        history: vec![OrderStep {
            what: "opened".into(),
            from: None,
            to: Some("deposit".into()),
            amount_minor: None,
            note: "kapora bekleniyor".into(),
            by: actor.clone(),
            at: FIXED_NOW,
        }],
        created_at: FIXED_NOW,
        updated_at: FIXED_NOW,
        closed_at: None,
        cancelled: false,
        heard_from: None,
        code: None,
        thanks: None,
    };
    assert!(r.sales().insert_order(&order).await.unwrap());
    let twin = OrderRow {
        id: Uuid::now_v7(),
        ..order.clone()
    };
    assert!(!r.sales().insert_order(&twin).await.unwrap());
    let approval = ApprovalRow {
        id: Uuid::now_v7(),
        workspace_id: f.ws,
        subject_kind: "order".into(),
        subject_id: order.id.to_string(),
        version: "v1".into(),
        file_ref: Some("file:1".into()),
        question: "Önizleme uygun mu?".into(),
        asked_by: actor,
        asked_at: FIXED_NOW,
        answer: None,
        approver: None,
        note: String::new(),
        answered_at: None,
    };
    r.sales().insert_approval(&approval).await.unwrap();
    r.commit().await.unwrap();

    let mut r = uow.tenant(f.ws).await.unwrap();
    assert_eq!(r.sales().stages().await.unwrap(), Some(stages));
    assert_eq!(
        r.sales().order(order.id).await.unwrap(),
        Some(order.clone())
    );
    assert_eq!(
        r.sales().order_by_request("o-1").await.unwrap(),
        Some(order.clone())
    );
    order.paid_minor = 100_000;
    order.stage = "proof".into();
    order.updated_at = FIXED_NOW + Duration::hours(1);
    let mut locked = r.sales().lock_order(order.id).await.unwrap().unwrap();
    locked.paid_minor = order.paid_minor;
    locked.stage = order.stage.clone();
    locked.updated_at = order.updated_at;
    r.sales().save_order(&locked).await.unwrap();
    let mut answered = approval.clone();
    answered.answer = Some(ApprovalAnswer::Approved);
    answered.approver = Some(Approver::Customer { message_id: None });
    answered.note = "Harika".into();
    answered.answered_at = Some(FIXED_NOW + Duration::hours(2));
    r.sales().save_approval(&answered).await.unwrap();
    r.commit().await.unwrap();

    let mut r = uow.tenant(f.ws).await.unwrap();
    assert_eq!(
        r.sales().order(order.id).await.unwrap(),
        Some(order.clone())
    );
    assert_eq!(
        r.sales().orders(true, 10).await.unwrap(),
        vec![order.clone()]
    );
    // The page after the only order is empty; from a later place it is there again.
    let after = Some((order.updated_at, order.id));
    let next = r.sales().orders_after(true, 10, after).await.unwrap();
    assert!(next.is_empty());
    let after = Some((order.updated_at + time::Duration::SECOND, order.id));
    let next = r.sales().orders_after(true, 10, after).await.unwrap();
    assert_eq!(next, vec![order.clone()]);
    assert_eq!(
        r.sales().quietest_orders(10).await.unwrap(),
        vec![order.clone()]
    );
    assert_eq!(
        r.sales().orders_for_journey(journey.id).await.unwrap(),
        vec![order.clone()]
    );
    assert_eq!(
        r.sales()
            .approvals_for("order", &order.id.to_string())
            .await
            .unwrap(),
        vec![answered.clone()]
    );
    let subjects = ["another".to_owned(), order.id.to_string()];
    assert_eq!(
        r.sales().approvals_of("order", &subjects).await.unwrap(),
        vec![answered.clone()]
    );
    assert_eq!(
        r.sales().approval(answered.id).await.unwrap(),
        Some(answered)
    );
    drop(r);

    let mut other = uow.tenant(f.other).await.unwrap();
    assert_eq!(other.sales().stages().await.unwrap(), None);
    assert_eq!(other.sales().order(order.id).await.unwrap(), None);
    assert!(other.sales().orders(false, 10).await.unwrap().is_empty());
    assert_eq!(other.sales().approval(approval.id).await.unwrap(), None);
}
