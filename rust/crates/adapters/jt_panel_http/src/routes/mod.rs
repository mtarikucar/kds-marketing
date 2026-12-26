//! The route table: [`ROUTES`] lists every method and path the router serves, and the router
//! registers exactly the entries of [`api_routes`] and [`root_routes`], whose methods and paths
//! must equal it (pinned by `router_matches_routes_table`).
//!
//! Every API route names the catalog use case behind it. The router resolves each name in the
//! catalog when it is built, panicking on a name the catalog does not know or whose catalog
//! route differs, and wraps the route in the gate layer of the resolved [`UseCase`]
//! ([`crate::gate`]).

pub mod ads;
pub mod agents;
pub mod api_keys;
pub mod auth;
pub mod billing;
pub mod budget;
pub mod calls;
pub mod capabilities;
pub mod connector;
pub mod content;
pub mod design;
pub mod device_bridge;
pub mod devices;
pub mod distribution;
pub mod events;
pub mod flow;
pub mod groups;
pub mod ideas;
pub mod inbox;
pub mod knowledge;
pub mod ledger;
mod modules;
pub mod oauth_callback;
pub mod oauth_consent;
pub mod ops;
pub mod outreach;
pub mod platform;
pub mod platform_payments;
pub mod prospects;
pub mod research;
pub mod results;
pub mod roles;
pub mod sales;
pub mod shoot;
pub mod social;
pub mod strategy;
pub mod studio;
pub mod team;
pub mod voice_bridge;
pub mod work;
pub mod workspace;

use axum::Json;
use axum::handler::Handler;
use axum::http::Method;
use axum::routing::{MethodFilter, MethodRouter, on};
use jt_app::catalog::UseCase;
use serde_json::{Value, json};

use crate::API_PREFIX;
use crate::state::AppState;

/// Every route the panel HTTP adapter serves, as (method, path), in axum's path syntax as
/// `CATALOG.panel_route` writes it. The twin-rule test compares it with the catalog.
pub const ROUTES: &[(&str, &str)] = &[
    ("GET", "/api/studio/overview"),
    ("GET", "/api/studio/ledger"),
    ("POST", "/api/studio/ledger/export"),
    ("GET", "/api/studio/adsets"),
    ("POST", "/api/studio/adsets/bind"),
    ("POST", "/api/studio/budget-moves"),
    ("GET", "/api/studio/learned"),
    ("POST", "/api/studio/judgments"),
    ("POST", "/api/studio/files"),
    ("POST", "/api/studio/files/stream"),
    ("DELETE", "/api/studio/files/stream"),
    ("POST", "/api/studio/slots/{slot_id}/piece"),
    ("GET", "/api/studio/pending"),
    ("GET", "/api/studio/slots/{slot_id}"),
    ("POST", "/api/studio/slots/{slot_id}/cancel"),
    ("POST", "/api/studio/trends"),
    ("POST", "/api/studio/hypotheses/proposals"),
    ("POST", "/api/studio/brake"),
    ("POST", "/api/studio/approvals"),
    ("GET", "/api/studio/slots/{slot_id}/tiktok"),
    ("POST", "/api/studio/slots/{slot_id}/tiktok"),
    ("GET", "/api/studio/slots/{slot_id}/tiktok/metrics"),
    ("GET", "/api/content/tree"),
    ("GET", "/api/content/analysis-queue"),
    ("GET", "/api/content/areas"),
    ("GET", "/api/content/olays/{olay_id}"),
    ("POST", "/api/content/areas/{project_id}/claim"),
    ("POST", "/api/content/areas/{project_id}/progress"),
    ("POST", "/api/content/areas/{project_id}/release"),
    ("POST", "/api/content/areas/{project_id}/delivery"),
    ("POST", "/api/content/areas/{project_id}/redo"),
    ("POST", "/api/content/areas/{project_id}/delivery/accept"),
    ("GET", "/api/content/areas/{project_id}/studio/state"),
    ("POST", "/api/content/edits/{edit_id}/commands"),
    ("GET", "/api/content/models"),
    ("GET", "/api/content/areas/{project_id}/studio"),
    (
        "GET",
        "/api/content/areas/{project_id}/studio/nodes/{node_id}",
    ),
    ("PUT", "/api/content/areas/{project_id}/studio"),
    ("PUT", "/api/content/areas/{project_id}/steps/{step}"),
    (
        "POST",
        "/api/content/areas/{project_id}/studio/nodes/{node_id}/approve",
    ),
    ("PUT", "/api/content/models/defaults"),
    ("GET", "/api/content/posts"),
    ("GET", "/api/content/posts/{row_id}"),
    ("POST", "/api/content/post-requests"),
    ("POST", "/api/content/own"),
    ("POST", "/api/content/files"),
    ("POST", "/api/content/special-days/{key}/{year}/skip"),
    (
        "POST",
        "/api/content/areas/{project_id}/versions/{version_id}/cancel",
    ),
    ("POST", "/api/content/posts/{row_id}/dismiss"),
    ("POST", "/api/social/versions/schedule"),
    ("POST", "/api/social/posts"),
    ("GET", "/api/social/packages"),
    ("GET", "/api/social/accounts"),
    ("GET", "/api/social/accounts/{capability_id}"),
    ("POST", "/api/social/accounts/{capability_id}/pause"),
    ("GET", "/api/ads/campaigns"),
    ("POST", "/api/ads/campaigns"),
    ("GET", "/api/ads/campaigns/{campaign_id}"),
    ("PATCH", "/api/ads/campaigns/{campaign_id}"),
    ("POST", "/api/ads/campaigns/{campaign_id}/approve"),
    ("POST", "/api/ads/campaigns/{campaign_id}/decline"),
    ("POST", "/api/ads/campaigns/{campaign_id}/claim"),
    ("POST", "/api/ads/campaigns/{campaign_id}/release"),
    ("POST", "/api/ads/campaigns/{campaign_id}/plan"),
    ("POST", "/api/ads/campaigns/{campaign_id}/moves"),
    ("POST", "/api/ads/campaigns/{campaign_id}/pause"),
    ("POST", "/api/ads/campaigns/{campaign_id}/resume"),
    ("POST", "/api/ads/campaigns/{campaign_id}/end"),
    (
        "GET",
        "/api/ads/campaigns/{campaign_id}/ads/{index}/preview",
    ),
    ("GET", "/api/studio/projects"),
    ("POST", "/api/studio/projects"),
    ("GET", "/api/studio/projects/{project_id}"),
    ("PATCH", "/api/studio/projects/{project_id}"),
    ("POST", "/api/studio/projects/{project_id}/materials"),
    ("POST", "/api/studio/projects/{project_id}/requests"),
    (
        "PATCH",
        "/api/studio/projects/{project_id}/requests/{request_id}",
    ),
    ("POST", "/api/studio/projects/{project_id}/productions"),
    ("POST", "/api/studio/projects/{project_id}/publications"),
    (
        "POST",
        "/api/studio/projects/{project_id}/outputs/{output_id}/schedule",
    ),
    ("GET", "/api/studio/olays"),
    ("GET", "/api/studio/olays/{olay_id}"),
    ("POST", "/api/studio/olays"),
    ("PATCH", "/api/studio/olays/{olay_id}"),
    ("GET", "/api/studio/materials"),
    ("GET", "/api/studio/materials/{material_id}"),
    ("GET", "/api/studio/material-intelligence"),
    ("GET", "/api/studio/material-productions"),
    ("POST", "/api/studio/material-productions"),
    ("GET", "/api/studio/materials/{material_id}/intelligence"),
    ("PATCH", "/api/studio/materials/{material_id}/intelligence"),
    ("GET", "/api/studio/materials/{material_id}/preview"),
    ("POST", "/api/studio/materials/{material_id}/analysis/retry"),
    ("POST", "/api/studio/materials"),
    ("PATCH", "/api/studio/materials/{material_id}/tags"),
    ("GET", "/api/studio/slots/{slot_id}/materials"),
    ("GET", "/api/studio/calendar"),
    ("GET", "/api/studio/shoot-requests"),
    ("POST", "/api/studio/shoot-requests"),
    ("POST", "/api/studio/shoot-requests/{request_id}/resolve"),
    ("GET", "/api/studio/shoot-link"),
    ("POST", "/api/studio/shoot-link"),
    ("DELETE", "/api/studio/shoot-link"),
    ("GET", "/api/shoot/{token}"),
    ("POST", "/api/shoot/{token}/files"),
    ("DELETE", "/api/shoot/{token}/files"),
    ("POST", "/api/shoot/{token}/requests/{request_id}"),
    ("POST", "/api/studio/olays/{olay_id}/confirm"),
    ("PUT", "/api/studio/materials/{material_id}/permission"),
    ("POST", "/api/studio/materials/{material_id}/free"),
    ("POST", "/api/studio/materials/{material_id}/bind"),
    ("POST", "/api/studio/materials/{material_id}/delete"),
    ("PUT", "/api/studio/calendar/{key}/{year}"),
    ("PUT", "/api/studio/materials/policy"),
    ("POST", "/api/studio/slots/{slot_id}/material-check/release"),
    ("GET", "/api/studio/post-requests"),
    ("POST", "/api/studio/post-requests/{request_id}/proposal"),
    ("GET", "/api/studio/posts"),
    ("GET", "/api/studio/summary"),
    ("PUT", "/api/studio/posting-policy"),
    ("GET", "/api/inbox/pending"),
    ("POST", "/api/inbox/people/{person_id}/consents"),
    ("GET", "/api/inbox/people/{person_id}/consents"),
    ("POST", "/api/inbox/people/{person_id}/suppressions"),
    (
        "DELETE",
        "/api/inbox/people/{person_id}/suppressions/{channel}/{reason}",
    ),
    ("POST", "/api/inbox/people/{person_id}/send"),
    ("GET", "/api/inbox/email-settings"),
    ("PUT", "/api/inbox/email-settings"),
    ("POST", "/api/inbox/journeys/{journey_id}/quotes"),
    ("POST", "/api/inbox/quotes/{id}/accept"),
    ("GET", "/api/inbox/journeys/{journey_id}/quotes"),
    ("POST", "/api/inbox/journeys/{journey_id}/appointments"),
    ("POST", "/api/inbox/appointments/{id}/cancel"),
    ("POST", "/api/inbox/appointments/{id}/held"),
    ("POST", "/api/inbox/items/labels"),
    ("GET", "/api/inbox/comment-rules"),
    ("PUT", "/api/inbox/comment-rules"),
    ("GET", "/api/inbox/community"),
    ("PUT", "/api/inbox/community"),
    ("POST", "/api/inbox/community/records"),
    ("POST", "/api/inbox/community/records/{id}"),
    ("GET", "/api/inbox/community/report"),
    ("POST", "/api/inbox/items/{item_id}/hide"),
    ("POST", "/api/inbox/items/{item_id}/delete"),
    ("POST", "/api/inbox/items/handled"),
    ("POST", "/api/inbox/replies/{outbox_id}/approve"),
    ("POST", "/api/inbox/replies/{outbox_id}/discard"),
    ("GET", "/api/inbox/conversations/{conversation_id}/context"),
    ("POST", "/api/inbox/people/{person_id}/erase"),
    ("POST", "/api/inbox/people/{person_id}/kind"),
    ("GET", "/api/inbox/conversations"),
    ("GET", "/api/inbox/platforms"),
    ("GET", "/api/inbox/conversations/{conversation_id}"),
    ("GET", "/api/inbox/conversations/{conversation_id}/messages"),
    ("GET", "/api/inbox/messages/{message_id}/media"),
    ("GET", "/api/inbox/messages/{message_id}/original"),
    ("GET", "/api/inbox/messages/{message_id}/story"),
    (
        "POST",
        "/api/inbox/conversations/{conversation_id}/take-over",
    ),
    (
        "POST",
        "/api/inbox/conversations/{conversation_id}/hand-to-agent",
    ),
    ("POST", "/api/inbox/conversations/{conversation_id}/snooze"),
    (
        "POST",
        "/api/inbox/conversations/{conversation_id}/unsnooze",
    ),
    ("POST", "/api/inbox/conversations/{conversation_id}/close"),
    ("POST", "/api/inbox/conversations/{conversation_id}/reply"),
    ("GET", "/api/inbox/merges"),
    ("POST", "/api/inbox/merges/{merge_id}/apply"),
    ("POST", "/api/inbox/merges/{merge_id}/undo"),
    ("POST", "/api/inbox/merges/{merge_id}/refuse"),
    ("POST", "/api/inbox/journeys/{journey_id}/tasks"),
    ("POST", "/api/inbox/tasks/{task_id}/complete"),
    ("GET", "/api/inbox/tasks"),
    ("POST", "/api/inbox/journeys/{journey_id}/notes"),
    ("PUT", "/api/inbox/status-labels"),
    ("GET", "/api/inbox/people"),
    ("GET", "/api/inbox/people/{person_id}"),
    ("POST", "/api/inbox/people"),
    ("POST", "/api/inbox/people/{person_id}/identities"),
    ("POST", "/api/inbox/people/{person_id}/journeys"),
    ("POST", "/api/inbox/journeys/{journey_id}/events"),
    ("GET", "/api/inbox/lost-reasons"),
    ("PUT", "/api/inbox/lost-reasons"),
    ("GET", "/api/inbox/journeys/{journey_id}"),
    ("POST", "/api/inbox/journeys/{journey_id}/owner"),
    ("POST", "/api/auth/register"),
    ("POST", "/api/auth/login"),
    ("POST", "/api/auth/logout"),
    ("GET", "/api/auth/me"),
    ("POST", "/api/auth/forgot-password"),
    ("POST", "/api/auth/reset-password"),
    ("POST", "/api/auth/verify-email"),
    ("POST", "/api/auth/resend-verification"),
    ("GET", "/api/oauth/requests/{handle}"),
    ("POST", "/api/oauth/requests/{handle}/decision"),
    ("POST", "/api/auth/switch-workspace"),
    ("GET", "/api/billing"),
    ("POST", "/api/billing/activate"),
    ("POST", "/api/billing/payments"),
    ("GET", "/api/workspace"),
    ("GET", "/api/workspace/modules"),
    ("PUT", "/api/workspace/modules/{module_id}"),
    ("GET", "/api/workspace/guide"),
    ("PUT", "/api/workspace/guide/{module_id}"),
    ("PATCH", "/api/workspace/modules/{module_id}"),
    ("DELETE", "/api/workspace/modules/{module_id}"),
    ("GET", "/api/team"),
    ("POST", "/api/team/invites"),
    ("POST", "/api/team/invites/accept"),
    ("PATCH", "/api/team/{membership_id}/role"),
    ("DELETE", "/api/team/{membership_id}"),
    ("GET", "/api/roles"),
    ("POST", "/api/roles"),
    ("PATCH", "/api/roles/{role_id}"),
    ("DELETE", "/api/roles/{role_id}"),
    ("POST", "/api/api-keys"),
    ("GET", "/api/api-keys"),
    ("DELETE", "/api/api-keys/{key_id}"),
    ("GET", "/api/agents"),
    ("GET", "/api/agents/wakes"),
    ("PUT", "/api/agents/{api_key_id}/wake"),
    ("DELETE", "/api/agents/{api_key_id}/wake"),
    ("POST", "/api/agents/{api_key_id}/wake/run"),
    ("GET", "/api/whoami"),
    ("GET", "/api/ledger"),
    ("GET", "/api/strategy"),
    ("GET", "/api/strategy/versions"),
    ("GET", "/api/strategy/versions/{version_id}/consultation"),
    ("GET", "/api/knowledge"),
    ("POST", "/api/knowledge/cards"),
    ("PATCH", "/api/knowledge/cards/{card_id}"),
    ("POST", "/api/knowledge/cards/{card_id}/archive"),
    ("GET", "/api/knowledge/cards/{card_id}/history"),
    ("PUT", "/api/knowledge/rules"),
    ("PUT", "/api/knowledge/goals"),
    ("POST", "/api/knowledge/post-approval"),
    ("POST", "/api/knowledge/notes"),
    ("POST", "/api/knowledge/notes/{note_id}/withdraw"),
    ("POST", "/api/knowledge/proposals/{proposal_id}/accept"),
    ("POST", "/api/knowledge/proposals/{proposal_id}/skip"),
    ("GET", "/api/capabilities"),
    ("GET", "/api/capabilities/{capability_id}"),
    ("POST", "/api/capabilities"),
    ("PATCH", "/api/capabilities/{capability_id}"),
    ("POST", "/api/capabilities/{capability_id}/verify"),
    ("POST", "/api/capabilities/{capability_id}/unreachable"),
    ("PUT", "/api/capabilities/{capability_id}/policy"),
    ("POST", "/api/capabilities/{capability_id}/retire"),
    ("POST", "/api/capabilities/{capability_id}/budget-links"),
    (
        "DELETE",
        "/api/capabilities/{capability_id}/budget-links/{budget_item_id}",
    ),
    ("GET", "/api/capability-groups"),
    ("POST", "/api/capability-groups"),
    ("PATCH", "/api/capability-groups/{group_id}"),
    ("DELETE", "/api/capability-groups/{group_id}"),
    ("POST", "/api/capability-groups/{group_id}/members"),
    (
        "DELETE",
        "/api/capability-groups/{group_id}/members/{capability_id}",
    ),
    ("GET", "/api/budget/items"),
    ("POST", "/api/budget/items"),
    ("PATCH", "/api/budget/items/{budget_item_id}"),
    ("POST", "/api/budget/items/{budget_item_id}/retire"),
    ("POST", "/api/budget/items/{budget_item_id}/spend"),
    ("GET", "/api/budget/items/{budget_item_id}/spend"),
    ("GET", "/api/budget/breakdown"),
    ("POST", "/api/budget/stop"),
    ("POST", "/api/connectors/oauth/start"),
    ("GET", "/api/connectors/oauth/callback/{provider}"),
    ("POST", "/api/connectors/oauth/{pending_id}/confirm"),
    ("POST", "/api/connectors/credentials"),
    ("POST", "/api/connectors/{capability_id}/probe"),
    ("GET", "/api/connectors/health"),
    ("POST", "/api/connectors/{capability_id}/reconnect"),
    ("GET", "/api/connectors/hooks"),
    ("GET", "/api/connectors/sign-ins"),
    ("PUT", "/api/connectors/{capability_id}/pbx-policy"),
    ("PUT", "/api/connectors/{capability_id}/shop-order"),
    ("GET", "/api/calls/policy"),
    ("PUT", "/api/calls/policy"),
    ("PUT", "/api/calls/outcomes"),
    ("PUT", "/api/calls/scenarios"),
    ("PUT", "/api/calls/scorecard"),
    ("PUT", "/api/calls/queues"),
    ("POST", "/api/calls/queue-items"),
    ("GET", "/api/calls/queue-items"),
    ("POST", "/api/calls/next"),
    ("POST", "/api/calls/queue-items/{item_id}/release"),
    ("PUT", "/api/calls/worker"),
    ("GET", "/api/calls/workers"),
    ("GET", "/api/calls/line"),
    ("PUT", "/api/calls/line"),
    ("POST", "/api/calls/line/test"),
    ("POST", "/api/calls/line/confirm"),
    ("GET", "/api/calls/board"),
    ("GET", "/api/calls/measures"),
    ("PUT", "/api/calls/inbound"),
    ("POST", "/api/calls/inbound/route"),
    ("GET", "/api/calls/inbound"),
    ("POST", "/api/calls"),
    ("GET", "/api/calls/{call_id}"),
    ("GET", "/api/calls"),
    ("POST", "/api/calls/{call_id}/end"),
    ("GET", "/api/calls/{call_id}/events"),
    ("POST", "/api/calls/{call_id}/say"),
    ("POST", "/api/calls/{call_id}/transfer"),
    ("POST", "/api/calls/{call_id}/consult"),
    ("POST", "/api/calls/{call_id}/join"),
    ("POST", "/api/calls/{call_id}/keys"),
    ("POST", "/api/calls/{call_id}/monitor"),
    ("POST", "/api/calls/{call_id}/whisper"),
    ("POST", "/api/calls/{call_id}/hold"),
    ("GET", "/api/calls/{call_id}/recording"),
    ("DELETE", "/api/calls/{call_id}/recording"),
    ("POST", "/api/calls/{call_id}/review"),
    ("POST", "/api/calls/{call_id}/recording"),
    ("POST", "/api/calls/{call_id}/csat"),
    ("PUT", "/api/calls/{call_id}/transcript"),
    ("POST", "/api/calls/{call_id}/approval"),
    ("POST", "/api/voice/bridge/register"),
    ("GET", "/api/voice/bridge/commands"),
    ("POST", "/api/voice/bridge/events"),
    ("POST", "/api/voice/bridge/recordings"),
    ("POST", "/api/devices/bridge/register"),
    ("GET", "/api/devices/bridge/commands"),
    ("POST", "/api/devices/bridge/results"),
    ("POST", "/api/devices/bridge/files"),
    ("POST", "/api/devices/pair/start"),
    ("POST", "/api/devices/pair/status"),
    ("GET", "/api/devices"),
    ("POST", "/api/devices/{capability_id}/observe"),
    ("POST", "/api/devices/{capability_id}/act"),
    ("GET", "/api/devices/commands/{command_id}"),
    ("GET", "/api/devices/{capability_id}/commands"),
    ("POST", "/api/devices/chat-send"),
    ("POST", "/api/devices/pair/approve"),
    ("GET", "/api/prospects/playbook"),
    ("POST", "/api/prospects/check"),
    ("POST", "/api/prospects"),
    ("PATCH", "/api/prospects/{prospect_id}"),
    ("GET", "/api/prospects"),
    ("GET", "/api/prospects/{prospect_id}"),
    ("POST", "/api/prospects/{prospect_id}/scores"),
    ("POST", "/api/prospects/{prospect_id}/decision"),
    ("POST", "/api/prospects/{prospect_id}/draft"),
    ("POST", "/api/prospects/do-not-contact"),
    ("POST", "/api/prospects/do-not-contact/lift"),
    ("POST", "/api/prospects/{prospect_id}/erase"),
    ("GET", "/api/prospects/settings"),
    ("PUT", "/api/prospects/settings"),
    ("POST", "/api/prospects/promote"),
    ("GET", "/api/prospects/report"),
    ("GET", "/api/outreach/templates"),
    ("POST", "/api/outreach/templates"),
    ("POST", "/api/outreach/templates/{template_id}/archive"),
    ("GET", "/api/outreach/campaigns"),
    ("GET", "/api/outreach/campaigns/{campaign_id}"),
    ("POST", "/api/outreach/campaigns"),
    ("POST", "/api/outreach/audience-preview"),
    ("POST", "/api/outreach/campaigns/{campaign_id}/launch"),
    ("POST", "/api/outreach/campaigns/{campaign_id}/approve"),
    ("POST", "/api/outreach/campaigns/{campaign_id}/control"),
    ("POST", "/api/outreach/campaigns/{campaign_id}/enrollments"),
    ("GET", "/api/outreach/campaigns/{campaign_id}/enrollments"),
    ("POST", "/api/outreach/enrollments/{enrollment_id}/stop"),
    ("POST", "/api/outreach/enrollments/personalization"),
    ("POST", "/api/outreach/campaigns/{campaign_id}/test"),
    ("GET", "/api/outreach/report"),
    ("GET", "/api/outreach/settings"),
    ("PUT", "/api/outreach/settings"),
    ("GET", "/api/research/tasks"),
    ("GET", "/api/research/tasks/{task_id}"),
    ("POST", "/api/research/tasks"),
    ("POST", "/api/research/tasks/{task_id}/claim"),
    ("POST", "/api/research/tasks/{task_id}/close"),
    ("GET", "/api/designs"),
    ("GET", "/api/designs/{key}"),
    ("POST", "/api/designs/{key}/versions"),
    ("POST", "/api/designs/{key}/recheck"),
    ("POST", "/api/designs/{key}/files"),
    ("GET", "/api/design-files/{file_id}"),
    ("POST", "/api/designs/{key}/send"),
    ("GET", "/api/sales/stages"),
    ("PUT", "/api/sales/stages"),
    ("GET", "/api/sales/orders"),
    ("GET", "/api/sales/orders/{order_id}"),
    ("POST", "/api/sales/orders"),
    ("POST", "/api/sales/orders/{order_id}/move"),
    ("POST", "/api/sales/orders/{order_id}/payments"),
    ("POST", "/api/sales/orders/{order_id}/cancel"),
    ("POST", "/api/approvals"),
    ("POST", "/api/approvals/{approval_id}/answer"),
    ("GET", "/api/approvals"),
    ("GET", "/api/ideas"),
    ("GET", "/api/ideas/{idea_id}"),
    ("POST", "/api/ideas"),
    ("POST", "/api/ideas/{idea_id}/decide"),
    ("POST", "/api/ideas/{idea_id}/plan"),
    ("POST", "/api/ideas/{idea_id}/start"),
    ("GET", "/api/results/goal"),
    ("PUT", "/api/results/goal"),
    ("GET", "/api/results/pending"),
    ("GET", "/api/results/compare"),
    ("POST", "/api/results/insights"),
    ("GET", "/api/results/reviews"),
    ("GET", "/api/results/reviews/{review_id}"),
    ("PUT", "/api/results/reviews/{review_id}/answer"),
    ("PUT", "/api/results/reviews/{review_id}/link"),
    ("GET", "/api/report/{token}"),
    ("GET", "/api/flow"),
    ("GET", "/api/flow/modules/{module_id}/records"),
    ("POST", "/api/flow/records"),
    ("POST", "/api/flow/inbox"),
    ("POST", "/api/flow/receipts"),
    ("POST", "/api/flow/runners"),
    ("POST", "/api/flow/wires"),
    ("PUT", "/api/flow/canvas"),
    ("GET", "/api/flow/modules/{module_id}/seat"),
    ("GET", "/api/distribution"),
    ("PUT", "/api/distribution/rules"),
    ("PUT", "/api/distribution/reps/{user_id}"),
    ("GET", "/api/distribution/assignments"),
    ("POST", "/api/distribution/backfill"),
    ("GET", "/api/events/pending"),
    ("POST", "/api/events/ack"),
    ("GET", "/api/events"),
    ("GET", "/api/work/pending"),
    ("PUT", "/api/work/checkin-interval"),
    (
        "POST",
        "/api/platform/operators/{operator_id}/reset-password",
    ),
    ("GET", "/api/platform/health"),
    ("POST", "/api/platform/login"),
    ("GET", "/api/platform/workspaces"),
    ("GET", "/api/platform/payments"),
    (
        "POST",
        "/api/platform/workspaces/{workspace_id}/payments/{payment_id}/confirm",
    ),
    (
        "POST",
        "/api/platform/workspaces/{workspace_id}/payments/{payment_id}/reissue",
    ),
    (
        "POST",
        "/api/platform/workspaces/{workspace_id}/revoke-activation",
    ),
    ("POST", "/api/platform/workspaces/{workspace_id}/suspend"),
    ("POST", "/api/platform/workspaces/{workspace_id}/resume"),
    ("GET", "/healthz"),
];

/// A JSON API route: its method, its path relative to [`API_PREFIX`], the catalog id of its use
/// case and its handler. A `GET` route also answers `HEAD`, with the same use case.
pub struct ApiRoute {
    pub method: &'static str,
    pub path: &'static str,
    pub use_case: &'static str,
    pub handler: MethodRouter<AppState>,
}

/// A route outside the API, which no use case stands behind (e.g. `/healthz`).
pub struct RootRoute {
    pub method: &'static str,
    pub path: &'static str,
    pub handler: MethodRouter<AppState>,
}

/// A method router answering only `method` (a standard method name; `GET` includes `HEAD`).
fn only<H, T>(method: &'static str, handler: H) -> MethodRouter<AppState>
where
    H: Handler<T, AppState>,
    T: 'static,
{
    let filter = Method::from_bytes(method.as_bytes())
        .ok()
        .and_then(|m| MethodFilter::try_from(m).ok())
        .unwrap_or_else(|| panic!("route method {method} is not a standard method"));
    on(filter, handler)
}

/// An API route for use case `use_case`.
pub fn api_route<H, T>(
    method: &'static str,
    path: &'static str,
    use_case: &'static str,
    handler: H,
) -> ApiRoute
where
    H: Handler<T, AppState>,
    T: 'static,
{
    ApiRoute {
        method,
        path,
        use_case,
        handler: only(method, handler),
    }
}

fn root_route<H, T>(method: &'static str, path: &'static str, handler: H) -> RootRoute
where
    H: Handler<T, AppState>,
    T: 'static,
{
    RootRoute {
        method,
        path,
        handler: only(method, handler),
    }
}

/// The JSON API's routes.
pub fn api_routes() -> Vec<ApiRoute> {
    vec![
        api_route(
            "GET",
            "/studio/overview",
            "studio.overview",
            studio::overview,
        ),
        api_route("GET", "/studio/ledger", "studio.ledger", studio::ledger),
        api_route(
            "POST",
            "/studio/ledger/export",
            "studio.ledger_export",
            studio::ledger_export,
        ),
        api_route(
            "GET",
            "/studio/adsets",
            "studio.adsets_list",
            studio::adsets_list,
        ),
        api_route(
            "POST",
            "/studio/adsets/bind",
            "studio.adset_bind",
            studio::adset_bind,
        ),
        api_route(
            "POST",
            "/studio/budget-moves",
            "studio.budget_move",
            studio::budget_move,
        ),
        api_route("GET", "/studio/learned", "studio.learned", studio::learned),
        api_route(
            "POST",
            "/studio/judgments",
            "studio.judgment_record",
            studio::judgment_record,
        ),
        api_route(
            "POST",
            "/studio/files",
            "studio.file_upload",
            studio::file_upload,
        ),
        api_route(
            "POST",
            "/studio/files/stream",
            "studio.file_stream",
            studio::file_stream,
        ),
        api_route(
            "DELETE",
            "/studio/files/stream",
            "studio.file_stream_abort",
            studio::file_stream_abort,
        ),
        api_route(
            "POST",
            "/studio/slots/{slot_id}/piece",
            "studio.piece_submit",
            studio::piece_submit,
        ),
        api_route("GET", "/studio/pending", "studio.pending", studio::pending),
        api_route(
            "GET",
            "/studio/slots/{slot_id}",
            "studio.slot_get",
            studio::slot_get,
        ),
        api_route(
            "POST",
            "/studio/slots/{slot_id}/cancel",
            "studio.slot_cancel",
            studio::slot_cancel,
        ),
        api_route(
            "POST",
            "/studio/trends",
            "studio.trend_record",
            studio::trend_record,
        ),
        api_route(
            "POST",
            "/studio/hypotheses/proposals",
            "studio.hypothesis_propose",
            studio::hypothesis_propose,
        ),
        api_route("POST", "/studio/brake", "studio.brake", studio::brake),
        api_route(
            "POST",
            "/studio/approvals",
            "studio.approve",
            studio::approve,
        ),
        api_route(
            "GET",
            "/studio/slots/{slot_id}/tiktok",
            "studio.tiktok_posting",
            studio::tiktok_posting,
        ),
        api_route(
            "POST",
            "/studio/slots/{slot_id}/tiktok",
            "studio.tiktok_post",
            studio::tiktok_post,
        ),
        api_route(
            "GET",
            "/studio/slots/{slot_id}/tiktok/metrics",
            "studio.tiktok_metrics",
            studio::tiktok_metrics,
        ),
        api_route("GET", "/content/tree", "content.tree", content::tree),
        api_route(
            "GET",
            "/content/analysis-queue",
            "content.analysis_queue",
            content::analysis_queue,
        ),
        api_route("GET", "/content/areas", "content.areas", content::areas),
        api_route(
            "GET",
            "/content/olays/{olay_id}",
            "content.olay_view",
            content::olay_view,
        ),
        api_route(
            "POST",
            "/content/areas/{project_id}/claim",
            "content.area_claim",
            content::area_claim,
        ),
        api_route(
            "POST",
            "/content/areas/{project_id}/progress",
            "content.area_progress",
            content::area_progress,
        ),
        api_route(
            "POST",
            "/content/areas/{project_id}/release",
            "content.area_release",
            content::area_release,
        ),
        api_route(
            "POST",
            "/content/areas/{project_id}/delivery",
            "content.area_deliver",
            content::area_deliver,
        ),
        api_route(
            "POST",
            "/content/areas/{project_id}/redo",
            "content.area_redo",
            content::area_redo,
        ),
        api_route(
            "POST",
            "/content/areas/{project_id}/delivery/accept",
            "content.delivery_accept",
            content::delivery_accept,
        ),
        api_route(
            "GET",
            "/content/areas/{project_id}/studio/state",
            "content.studio_get",
            content::studio_get,
        ),
        api_route(
            "POST",
            "/content/edits/{edit_id}/commands",
            "content.edit_command",
            content::edit_command,
        ),
        api_route(
            "GET",
            "/content/models",
            "content.models_list",
            content::models_list,
        ),
        api_route(
            "GET",
            "/content/areas/{project_id}/studio",
            "content.studio_graph",
            content::studio_graph,
        ),
        api_route(
            "GET",
            "/content/areas/{project_id}/studio/nodes/{node_id}",
            "content.studio_node",
            content::studio_node,
        ),
        api_route(
            "PUT",
            "/content/areas/{project_id}/studio",
            "content.studio_set",
            content::studio_set,
        ),
        api_route(
            "PUT",
            "/content/areas/{project_id}/steps/{step}",
            "content.step_edit",
            content::step_edit,
        ),
        api_route(
            "POST",
            "/content/areas/{project_id}/studio/nodes/{node_id}/approve",
            "content.step_approve",
            content::step_approve,
        ),
        api_route(
            "PUT",
            "/content/models/defaults",
            "content.models_default_set",
            content::models_default_set,
        ),
        api_route("GET", "/content/posts", "content.posts", content::posts),
        api_route(
            "GET",
            "/content/posts/{row_id}",
            "content.post_get",
            content::post_get,
        ),
        api_route(
            "POST",
            "/content/post-requests",
            "content.post_request",
            content::post_request,
        ),
        api_route(
            "POST",
            "/content/own",
            "content.own_make",
            content::own_make,
        ),
        api_route(
            "POST",
            "/content/files",
            "content.files_add",
            content::files_add,
        ),
        api_route(
            "POST",
            "/content/special-days/{key}/{year}/skip",
            "content.special_day_skip",
            content::special_day_skip,
        ),
        api_route(
            "POST",
            "/content/areas/{project_id}/versions/{version_id}/cancel",
            "content.version_cancel",
            content::version_cancel,
        ),
        api_route(
            "POST",
            "/content/posts/{row_id}/dismiss",
            "content.post_dismiss",
            content::post_dismiss,
        ),
        api_route(
            "POST",
            "/social/versions/schedule",
            "social.version_schedule",
            social::version_schedule,
        ),
        api_route(
            "POST",
            "/social/posts",
            "social.post_plan",
            social::post_plan,
        ),
        api_route(
            "GET",
            "/social/packages",
            "social.versions_waiting",
            social::versions_waiting,
        ),
        api_route(
            "GET",
            "/social/accounts",
            "social.accounts_list",
            social::accounts_list,
        ),
        api_route(
            "GET",
            "/social/accounts/{capability_id}",
            "social.account_get",
            social::account_get,
        ),
        api_route(
            "POST",
            "/social/accounts/{capability_id}/pause",
            "social.account_pause",
            social::account_pause,
        ),
        api_route(
            "GET",
            "/ads/campaigns",
            "ads.campaigns_list",
            ads::campaigns_list,
        ),
        api_route(
            "POST",
            "/ads/campaigns",
            "ads.campaign_open",
            ads::campaign_open,
        ),
        api_route(
            "GET",
            "/ads/campaigns/{campaign_id}",
            "ads.campaign_get",
            ads::campaign_get,
        ),
        api_route(
            "PATCH",
            "/ads/campaigns/{campaign_id}",
            "ads.campaign_update",
            ads::campaign_update,
        ),
        api_route(
            "POST",
            "/ads/campaigns/{campaign_id}/approve",
            "ads.campaign_approve",
            ads::campaign_approve,
        ),
        api_route(
            "POST",
            "/ads/campaigns/{campaign_id}/decline",
            "ads.campaign_decline",
            ads::campaign_decline,
        ),
        api_route(
            "POST",
            "/ads/campaigns/{campaign_id}/claim",
            "ads.campaign_claim",
            ads::campaign_claim,
        ),
        api_route(
            "POST",
            "/ads/campaigns/{campaign_id}/release",
            "ads.campaign_release",
            ads::campaign_release,
        ),
        api_route(
            "POST",
            "/ads/campaigns/{campaign_id}/plan",
            "ads.plan_submit",
            ads::plan_submit,
        ),
        api_route(
            "POST",
            "/ads/campaigns/{campaign_id}/moves",
            "ads.campaign_move",
            ads::campaign_move,
        ),
        api_route(
            "POST",
            "/ads/campaigns/{campaign_id}/pause",
            "ads.campaign_pause",
            ads::campaign_pause,
        ),
        api_route(
            "POST",
            "/ads/campaigns/{campaign_id}/resume",
            "ads.campaign_resume",
            ads::campaign_resume,
        ),
        api_route(
            "POST",
            "/ads/campaigns/{campaign_id}/end",
            "ads.campaign_end",
            ads::campaign_end,
        ),
        api_route(
            "GET",
            "/ads/campaigns/{campaign_id}/ads/{index}/preview",
            "ads.ad_preview",
            ads::ad_preview,
        ),
        api_route(
            "GET",
            "/studio/projects",
            "studio.project_list",
            studio::project_list,
        ),
        api_route(
            "POST",
            "/studio/projects",
            "studio.project_create",
            studio::project_create,
        ),
        api_route(
            "GET",
            "/studio/projects/{project_id}",
            "studio.project_get",
            studio::project_get,
        ),
        api_route(
            "PATCH",
            "/studio/projects/{project_id}",
            "studio.project_update",
            studio::project_update,
        ),
        api_route(
            "POST",
            "/studio/projects/{project_id}/materials",
            "studio.project_materials",
            studio::project_materials,
        ),
        api_route(
            "POST",
            "/studio/projects/{project_id}/requests",
            "studio.project_request",
            studio::project_request,
        ),
        api_route(
            "PATCH",
            "/studio/projects/{project_id}/requests/{request_id}",
            "studio.project_request_update",
            studio::project_request_update,
        ),
        api_route(
            "POST",
            "/studio/projects/{project_id}/productions",
            "studio.project_production",
            studio::project_production,
        ),
        api_route(
            "POST",
            "/studio/projects/{project_id}/publications",
            "studio.project_publication",
            studio::project_publication,
        ),
        api_route(
            "POST",
            "/studio/projects/{project_id}/outputs/{output_id}/schedule",
            "studio.project_schedule",
            studio::project_schedule,
        ),
        api_route(
            "GET",
            "/studio/olays",
            "studio.olays_list",
            studio::olays_list,
        ),
        api_route(
            "GET",
            "/studio/olays/{olay_id}",
            "studio.olay_get",
            studio::olay_get,
        ),
        api_route(
            "POST",
            "/studio/olays",
            "studio.olay_create",
            studio::olay_create,
        ),
        api_route(
            "PATCH",
            "/studio/olays/{olay_id}",
            "studio.olay_update",
            studio::olay_update,
        ),
        api_route(
            "GET",
            "/studio/materials",
            "studio.materials_list",
            studio::materials_list,
        ),
        api_route(
            "GET",
            "/studio/materials/{material_id}",
            "studio.material_get",
            studio::material_get,
        ),
        api_route(
            "GET",
            "/studio/material-intelligence",
            "studio.material_intelligence_list",
            studio::material_intelligence_list,
        ),
        api_route(
            "GET",
            "/studio/material-productions",
            "studio.material_production_list",
            studio::material_production_list,
        ),
        api_route(
            "POST",
            "/studio/material-productions",
            "studio.material_production_request",
            studio::material_production_request,
        ),
        api_route(
            "GET",
            "/studio/materials/{material_id}/intelligence",
            "studio.material_intelligence_get",
            studio::material_intelligence_get,
        ),
        api_route(
            "PATCH",
            "/studio/materials/{material_id}/intelligence",
            "studio.material_intelligence_update",
            studio::material_intelligence_update,
        ),
        api_route(
            "GET",
            "/studio/materials/{material_id}/preview",
            "studio.material_preview",
            studio::material_preview,
        ),
        api_route(
            "POST",
            "/studio/materials/{material_id}/analysis/retry",
            "studio.material_analysis_retry",
            studio::material_analysis_retry,
        ),
        api_route(
            "POST",
            "/studio/materials",
            "studio.material_add",
            studio::material_add,
        ),
        api_route(
            "PATCH",
            "/studio/materials/{material_id}/tags",
            "studio.material_tag",
            studio::material_tag,
        ),
        api_route(
            "GET",
            "/studio/slots/{slot_id}/materials",
            "studio.slot_materials",
            studio::slot_materials,
        ),
        api_route(
            "GET",
            "/studio/calendar",
            "studio.calendar_list",
            studio::calendar_list,
        ),
        api_route(
            "GET",
            "/studio/shoot-requests",
            "studio.shoot_list",
            studio::shoot_list,
        ),
        api_route(
            "POST",
            "/studio/shoot-requests",
            "studio.shoot_request",
            studio::shoot_request,
        ),
        api_route(
            "POST",
            "/studio/shoot-requests/{request_id}/resolve",
            "studio.shoot_resolve",
            studio::shoot_resolve,
        ),
        api_route(
            "GET",
            "/studio/shoot-link",
            "studio.shoot_link_get",
            studio::shoot_link_get,
        ),
        api_route(
            "POST",
            "/studio/shoot-link",
            "studio.shoot_link_open",
            studio::shoot_link_open,
        ),
        api_route(
            "DELETE",
            "/studio/shoot-link",
            "studio.shoot_link_close",
            studio::shoot_link_close,
        ),
        api_route("GET", "/shoot/{token}", "shoot.page", shoot::page),
        api_route("POST", "/shoot/{token}/files", "shoot.file", shoot::file),
        api_route(
            "DELETE",
            "/shoot/{token}/files",
            "shoot.file_abort",
            shoot::file_abort,
        ),
        api_route(
            "POST",
            "/shoot/{token}/requests/{request_id}",
            "shoot.send",
            shoot::send,
        ),
        api_route(
            "POST",
            "/studio/olays/{olay_id}/confirm",
            "studio.olay_confirm",
            studio::olay_confirm,
        ),
        api_route(
            "PUT",
            "/studio/materials/{material_id}/permission",
            "studio.material_permission",
            studio::material_permission,
        ),
        api_route(
            "POST",
            "/studio/materials/{material_id}/free",
            "studio.material_free",
            studio::material_free,
        ),
        api_route(
            "POST",
            "/studio/materials/{material_id}/bind",
            "studio.material_bind",
            studio::material_bind,
        ),
        api_route(
            "POST",
            "/studio/materials/{material_id}/delete",
            "studio.material_delete",
            studio::material_delete,
        ),
        api_route(
            "PUT",
            "/studio/calendar/{key}/{year}",
            "studio.calendar_set",
            studio::calendar_set,
        ),
        api_route(
            "PUT",
            "/studio/materials/policy",
            "studio.material_policy_set",
            studio::material_policy_set,
        ),
        api_route(
            "POST",
            "/studio/slots/{slot_id}/material-check/release",
            "studio.material_check_release",
            studio::material_check_release,
        ),
        api_route(
            "GET",
            "/studio/post-requests",
            "studio.post_requests",
            studio::post_requests,
        ),
        api_route(
            "POST",
            "/studio/post-requests/{request_id}/proposal",
            "studio.posts_propose",
            studio::posts_propose,
        ),
        api_route(
            "GET",
            "/studio/posts",
            "studio.posts_list",
            studio::posts_list,
        ),
        api_route(
            "GET",
            "/studio/summary",
            "studio.weekly_summary",
            studio::weekly_summary,
        ),
        api_route(
            "PUT",
            "/studio/posting-policy",
            "studio.posting_policy_set",
            studio::posting_policy_set,
        ),
        api_route("GET", "/inbox/pending", "inbox.pending", inbox::pending),
        api_route(
            "POST",
            "/inbox/people/{person_id}/consents",
            "inbox.consent.record",
            inbox::consent_record,
        ),
        api_route(
            "GET",
            "/inbox/people/{person_id}/consents",
            "inbox.consent.list",
            inbox::consent_list,
        ),
        api_route(
            "POST",
            "/inbox/people/{person_id}/suppressions",
            "inbox.suppressions.add",
            inbox::suppressions_add,
        ),
        api_route(
            "DELETE",
            "/inbox/people/{person_id}/suppressions/{channel}/{reason}",
            "inbox.suppressions.remove",
            inbox::suppressions_remove,
        ),
        api_route(
            "POST",
            "/inbox/people/{person_id}/send",
            "inbox.send",
            inbox::send,
        ),
        api_route(
            "GET",
            "/inbox/email-settings",
            "inbox.email_settings_get",
            inbox::email_settings_get,
        ),
        api_route(
            "PUT",
            "/inbox/email-settings",
            "inbox.email_settings_set",
            inbox::email_settings_set,
        ),
        api_route(
            "POST",
            "/inbox/journeys/{journey_id}/quotes",
            "inbox.quotes.send",
            inbox::quotes_send,
        ),
        api_route(
            "POST",
            "/inbox/quotes/{id}/accept",
            "inbox.quotes.accept",
            inbox::quotes_accept,
        ),
        api_route(
            "GET",
            "/inbox/journeys/{journey_id}/quotes",
            "inbox.quotes.list",
            inbox::quotes_list,
        ),
        api_route(
            "POST",
            "/inbox/journeys/{journey_id}/appointments",
            "inbox.appointments.book",
            inbox::appointments_book,
        ),
        api_route(
            "POST",
            "/inbox/appointments/{id}/cancel",
            "inbox.appointments.cancel",
            inbox::appointments_cancel,
        ),
        api_route(
            "POST",
            "/inbox/appointments/{id}/held",
            "inbox.appointments.held",
            inbox::appointments_held,
        ),
        api_route(
            "POST",
            "/inbox/items/labels",
            "inbox.public.label",
            inbox::public_label,
        ),
        api_route(
            "GET",
            "/inbox/comment-rules",
            "inbox.comment_rules.list",
            inbox::comment_rules_list,
        ),
        api_route(
            "PUT",
            "/inbox/comment-rules",
            "inbox.comment_rules.set",
            inbox::comment_rules_set,
        ),
        api_route(
            "GET",
            "/inbox/community",
            "inbox.community.get",
            inbox::community_get,
        ),
        api_route(
            "PUT",
            "/inbox/community",
            "inbox.community.set",
            inbox::community_set,
        ),
        api_route(
            "POST",
            "/inbox/community/records",
            "inbox.community.open",
            inbox::community_open,
        ),
        api_route(
            "POST",
            "/inbox/community/records/{id}",
            "inbox.community.update",
            inbox::community_update,
        ),
        api_route(
            "GET",
            "/inbox/community/report",
            "inbox.community.report",
            inbox::community_report,
        ),
        api_route(
            "POST",
            "/inbox/items/{item_id}/hide",
            "inbox.public.hide",
            inbox::public_hide,
        ),
        api_route(
            "POST",
            "/inbox/items/{item_id}/delete",
            "inbox.public.delete",
            inbox::public_delete,
        ),
        api_route(
            "POST",
            "/inbox/items/handled",
            "inbox.public.mark_handled",
            inbox::public_mark_handled,
        ),
        api_route(
            "POST",
            "/inbox/replies/{outbox_id}/approve",
            "inbox.public.approve",
            inbox::public_approve,
        ),
        api_route(
            "POST",
            "/inbox/replies/{outbox_id}/discard",
            "inbox.public.discard",
            inbox::public_discard,
        ),
        api_route(
            "GET",
            "/inbox/conversations/{conversation_id}/context",
            "inbox.context",
            inbox::context,
        ),
        api_route(
            "POST",
            "/inbox/people/{person_id}/erase",
            "inbox.people.erase",
            inbox::people_erase,
        ),
        api_route(
            "POST",
            "/inbox/people/{person_id}/kind",
            "inbox.people.set_kind",
            inbox::people_set_kind,
        ),
        api_route(
            "GET",
            "/inbox/conversations",
            "inbox.conversations.list",
            inbox::conversations_list,
        ),
        api_route(
            "GET",
            "/inbox/platforms",
            "inbox.platforms",
            inbox::platforms,
        ),
        api_route(
            "GET",
            "/inbox/conversations/{conversation_id}",
            "inbox.conversations.get",
            inbox::conversations_get,
        ),
        api_route(
            "GET",
            "/inbox/conversations/{conversation_id}/messages",
            "inbox.messages.list",
            inbox::messages_list,
        ),
        api_route(
            "GET",
            "/inbox/messages/{message_id}/media",
            "inbox.message_media",
            inbox::message_media,
        ),
        api_route(
            "GET",
            "/inbox/messages/{message_id}/original",
            "inbox.message_original",
            inbox::message_original,
        ),
        api_route(
            "GET",
            "/inbox/messages/{message_id}/story",
            "inbox.message_story",
            inbox::message_story,
        ),
        api_route(
            "POST",
            "/inbox/conversations/{conversation_id}/take-over",
            "inbox.take_over",
            inbox::take_over,
        ),
        api_route(
            "POST",
            "/inbox/conversations/{conversation_id}/hand-to-agent",
            "inbox.hand_to_agent",
            inbox::hand_to_agent,
        ),
        api_route(
            "POST",
            "/inbox/conversations/{conversation_id}/snooze",
            "inbox.snooze",
            inbox::snooze,
        ),
        api_route(
            "POST",
            "/inbox/conversations/{conversation_id}/unsnooze",
            "inbox.unsnooze",
            inbox::unsnooze,
        ),
        api_route(
            "POST",
            "/inbox/conversations/{conversation_id}/close",
            "inbox.close",
            inbox::close,
        ),
        api_route(
            "POST",
            "/inbox/conversations/{conversation_id}/reply",
            "inbox.reply",
            inbox::reply,
        ),
        api_route(
            "GET",
            "/inbox/merges",
            "inbox.merges.list",
            inbox::merges_list,
        ),
        api_route(
            "POST",
            "/inbox/merges/{merge_id}/apply",
            "inbox.merges.apply",
            inbox::merges_apply,
        ),
        api_route(
            "POST",
            "/inbox/merges/{merge_id}/undo",
            "inbox.merges.undo",
            inbox::merges_undo,
        ),
        api_route(
            "POST",
            "/inbox/merges/{merge_id}/refuse",
            "inbox.merges.refuse",
            inbox::merges_refuse,
        ),
        api_route(
            "POST",
            "/inbox/journeys/{journey_id}/tasks",
            "inbox.tasks.create",
            inbox::tasks_create,
        ),
        api_route(
            "POST",
            "/inbox/tasks/{task_id}/complete",
            "inbox.tasks.complete",
            inbox::tasks_complete,
        ),
        api_route("GET", "/inbox/tasks", "inbox.tasks.list", inbox::tasks_list),
        api_route(
            "POST",
            "/inbox/journeys/{journey_id}/notes",
            "inbox.notes.add",
            inbox::notes_add,
        ),
        api_route(
            "PUT",
            "/inbox/status-labels",
            "inbox.status_labels.set",
            inbox::status_labels_set,
        ),
        api_route(
            "GET",
            "/inbox/people",
            "inbox.people.search",
            inbox::people_search,
        ),
        api_route(
            "GET",
            "/inbox/people/{person_id}",
            "inbox.people.get",
            inbox::people_get,
        ),
        api_route(
            "POST",
            "/inbox/people",
            "inbox.people.create",
            inbox::people_create,
        ),
        api_route(
            "POST",
            "/inbox/people/{person_id}/identities",
            "inbox.identities.add",
            inbox::identities_add,
        ),
        api_route(
            "POST",
            "/inbox/people/{person_id}/journeys",
            "inbox.journeys.open",
            inbox::journeys_open,
        ),
        api_route(
            "POST",
            "/inbox/journeys/{journey_id}/events",
            "inbox.events.report",
            inbox::events_report,
        ),
        api_route(
            "GET",
            "/inbox/lost-reasons",
            "inbox.lost_reasons.list",
            inbox::lost_reasons_list,
        ),
        api_route(
            "PUT",
            "/inbox/lost-reasons",
            "inbox.lost_reasons.set",
            inbox::lost_reasons_set,
        ),
        api_route(
            "GET",
            "/inbox/journeys/{journey_id}",
            "inbox.journeys.get",
            inbox::journeys_get,
        ),
        api_route(
            "POST",
            "/inbox/journeys/{journey_id}/owner",
            "inbox.journeys.assign_owner",
            inbox::journeys_assign_owner,
        ),
        api_route("POST", "/auth/register", "auth.register", auth::register),
        api_route("POST", "/auth/login", "auth.login", auth::login),
        api_route("POST", "/auth/logout", "auth.logout", auth::logout),
        api_route("GET", "/auth/me", "auth.me", auth::me),
        api_route(
            "POST",
            "/auth/forgot-password",
            "auth.forgot_password",
            auth::forgot_password,
        ),
        api_route(
            "POST",
            "/auth/reset-password",
            "auth.reset_password",
            auth::reset_password,
        ),
        api_route(
            "POST",
            "/auth/verify-email",
            "auth.verify_email",
            auth::verify_email,
        ),
        api_route(
            "POST",
            "/auth/resend-verification",
            "auth.resend_verification",
            auth::resend_verification,
        ),
        api_route(
            "GET",
            "/oauth/requests/{handle}",
            "auth.oauth_request",
            oauth_consent::view,
        ),
        api_route(
            "POST",
            "/oauth/requests/{handle}/decision",
            "auth.oauth_decide",
            oauth_consent::decide,
        ),
        api_route(
            "POST",
            "/auth/switch-workspace",
            "workspace.switch",
            auth::switch_workspace,
        ),
        api_route("GET", "/billing", "billing.status", billing::status),
        api_route(
            "POST",
            "/billing/activate",
            "billing.activate",
            billing::activate,
        ),
        api_route(
            "POST",
            "/billing/payments",
            "billing.report_payment",
            billing::report_payment,
        ),
        api_route("GET", "/workspace", "workspace.info", workspace::info),
        api_route("GET", "/workspace/modules", "modules.list", modules::list),
        api_route(
            "PUT",
            "/workspace/modules/{module_id}",
            "modules.install",
            modules::install,
        ),
        api_route("GET", "/workspace/guide", "modules.guide", modules::guide),
        api_route(
            "PUT",
            "/workspace/guide/{module_id}",
            "modules.guide_close",
            modules::guide_close,
        ),
        api_route(
            "PATCH",
            "/workspace/modules/{module_id}",
            "modules.update",
            modules::update,
        ),
        api_route(
            "DELETE",
            "/workspace/modules/{module_id}",
            "modules.remove",
            modules::remove,
        ),
        api_route("GET", "/team", "team.list", team::list),
        api_route("POST", "/team/invites", "team.invite", team::invite),
        api_route(
            "POST",
            "/team/invites/accept",
            "team.accept_invite",
            team::accept,
        ),
        api_route(
            "PATCH",
            "/team/{membership_id}/role",
            "team.set_role",
            team::set_role,
        ),
        api_route(
            "DELETE",
            "/team/{membership_id}",
            "team.remove",
            team::remove,
        ),
        api_route("GET", "/roles", "roles.list", roles::list),
        api_route("POST", "/roles", "roles.create", roles::create),
        api_route("PATCH", "/roles/{role_id}", "roles.update", roles::update),
        api_route("DELETE", "/roles/{role_id}", "roles.delete", roles::delete),
        api_route("POST", "/api-keys", "api_keys.create", api_keys::create),
        api_route("GET", "/api-keys", "api_keys.list", api_keys::list),
        api_route(
            "DELETE",
            "/api-keys/{key_id}",
            "api_keys.revoke",
            api_keys::revoke,
        ),
        api_route("GET", "/agents", "agents.list", agents::list),
        api_route("GET", "/agents/wakes", "agents.wakes", agents::wakes),
        api_route(
            "PUT",
            "/agents/{api_key_id}/wake",
            "agents.wake_set",
            agents::wake_set,
        ),
        api_route(
            "DELETE",
            "/agents/{api_key_id}/wake",
            "agents.wake_remove",
            agents::wake_remove,
        ),
        api_route(
            "POST",
            "/agents/{api_key_id}/wake/run",
            "agents.wake_now",
            agents::wake_now,
        ),
        api_route("GET", "/whoami", "agents.whoami", agents::whoami),
        api_route("GET", "/ledger", "ledger.list", ledger::list),
        api_route("GET", "/strategy", "strategy.get", strategy::get),
        api_route(
            "GET",
            "/strategy/versions",
            "strategy.list_versions",
            strategy::list_versions,
        ),
        api_route(
            "GET",
            "/strategy/versions/{version_id}/consultation",
            "strategy.consultation",
            strategy::consultation,
        ),
        api_route(
            "GET",
            "/knowledge",
            "strategy.knowledge_get",
            knowledge::get,
        ),
        api_route(
            "POST",
            "/knowledge/cards",
            "strategy.card_create",
            knowledge::card_create,
        ),
        api_route(
            "PATCH",
            "/knowledge/cards/{card_id}",
            "strategy.card_update",
            knowledge::card_update,
        ),
        api_route(
            "POST",
            "/knowledge/cards/{card_id}/archive",
            "strategy.card_archive",
            knowledge::card_archive,
        ),
        api_route(
            "GET",
            "/knowledge/cards/{card_id}/history",
            "strategy.card_history",
            knowledge::card_history,
        ),
        api_route(
            "PUT",
            "/knowledge/rules",
            "strategy.rules_save",
            knowledge::rules_save,
        ),
        api_route(
            "PUT",
            "/knowledge/goals",
            "strategy.goals_save",
            knowledge::goals_save,
        ),
        api_route(
            "POST",
            "/knowledge/post-approval",
            "strategy.post_approval_set",
            knowledge::post_approval_set,
        ),
        api_route(
            "POST",
            "/knowledge/notes",
            "strategy.note_add",
            knowledge::note_add,
        ),
        api_route(
            "POST",
            "/knowledge/notes/{note_id}/withdraw",
            "strategy.note_withdraw",
            knowledge::note_withdraw,
        ),
        api_route(
            "POST",
            "/knowledge/proposals/{proposal_id}/accept",
            "strategy.proposal_accept",
            knowledge::proposal_accept,
        ),
        api_route(
            "POST",
            "/knowledge/proposals/{proposal_id}/skip",
            "strategy.proposal_skip",
            knowledge::proposal_skip,
        ),
        api_route(
            "GET",
            "/capabilities",
            "capability.list",
            capabilities::list,
        ),
        api_route(
            "GET",
            "/capabilities/{capability_id}",
            "capability.get",
            capabilities::get,
        ),
        api_route(
            "POST",
            "/capabilities",
            "capability.declare",
            capabilities::declare,
        ),
        api_route(
            "PATCH",
            "/capabilities/{capability_id}",
            "capability.update",
            capabilities::update,
        ),
        api_route(
            "POST",
            "/capabilities/{capability_id}/verify",
            "capability.verify",
            capabilities::verify,
        ),
        api_route(
            "POST",
            "/capabilities/{capability_id}/unreachable",
            "capability.mark_unreachable",
            capabilities::mark_unreachable,
        ),
        api_route(
            "PUT",
            "/capabilities/{capability_id}/policy",
            "capability.set_policy",
            capabilities::set_policy,
        ),
        api_route(
            "POST",
            "/capabilities/{capability_id}/retire",
            "capability.retire",
            capabilities::retire,
        ),
        api_route(
            "POST",
            "/capabilities/{capability_id}/budget-links",
            "capability.link_budget",
            capabilities::link_budget,
        ),
        api_route(
            "DELETE",
            "/capabilities/{capability_id}/budget-links/{budget_item_id}",
            "capability.unlink_budget",
            capabilities::unlink_budget,
        ),
        api_route(
            "GET",
            "/capability-groups",
            "capability.groups.list",
            groups::list,
        ),
        api_route(
            "POST",
            "/capability-groups",
            "capability.groups.create",
            groups::create,
        ),
        api_route(
            "PATCH",
            "/capability-groups/{group_id}",
            "capability.groups.rename",
            groups::rename,
        ),
        api_route(
            "DELETE",
            "/capability-groups/{group_id}",
            "capability.groups.delete",
            groups::delete,
        ),
        api_route(
            "POST",
            "/capability-groups/{group_id}/members",
            "capability.groups.add_member",
            groups::add_member,
        ),
        api_route(
            "DELETE",
            "/capability-groups/{group_id}/members/{capability_id}",
            "capability.groups.remove_member",
            groups::remove_member,
        ),
        api_route(
            "GET",
            "/budget/items",
            "budget.items.list",
            budget::list_items,
        ),
        api_route(
            "POST",
            "/budget/items",
            "budget.items.create",
            budget::create_item,
        ),
        api_route(
            "PATCH",
            "/budget/items/{budget_item_id}",
            "budget.items.update",
            budget::update_item,
        ),
        api_route(
            "POST",
            "/budget/items/{budget_item_id}/retire",
            "budget.items.retire",
            budget::retire_item,
        ),
        api_route(
            "POST",
            "/budget/items/{budget_item_id}/spend",
            "budget.spend.record",
            budget::record_spend,
        ),
        api_route(
            "GET",
            "/budget/items/{budget_item_id}/spend",
            "budget.spend.list",
            budget::spend,
        ),
        api_route(
            "GET",
            "/budget/breakdown",
            "budget.breakdown",
            budget::breakdown,
        ),
        api_route("POST", "/budget/stop", "budget.stop", budget::stop),
        api_route(
            "POST",
            "/connectors/oauth/start",
            "connector.start_oauth",
            connector::start_oauth,
        ),
        api_route(
            "GET",
            "/connectors/oauth/callback/{provider}",
            "connector.complete_oauth",
            oauth_callback::callback,
        ),
        api_route(
            "POST",
            "/connectors/oauth/{pending_id}/confirm",
            "connector.confirm_assets",
            connector::confirm_assets,
        ),
        api_route(
            "POST",
            "/connectors/credentials",
            "connector.set_credentials",
            connector::set_credentials,
        ),
        api_route(
            "POST",
            "/connectors/{capability_id}/probe",
            "connector.probe",
            connector::probe,
        ),
        api_route(
            "GET",
            "/connectors/health",
            "connector.health",
            connector::health,
        ),
        api_route(
            "POST",
            "/connectors/{capability_id}/reconnect",
            "connector.reconnect",
            connector::reconnect,
        ),
        api_route(
            "GET",
            "/connectors/hooks",
            "connector.hooks",
            connector::hooks,
        ),
        api_route(
            "GET",
            "/connectors/sign-ins",
            "connector.sign_ins",
            connector::sign_ins,
        ),
        api_route(
            "PUT",
            "/connectors/{capability_id}/pbx-policy",
            "connector.set_pbx_policy",
            connector::set_pbx_policy,
        ),
        api_route(
            "PUT",
            "/connectors/{capability_id}/shop-order",
            "connector.set_shop_order",
            connector::set_shop_order,
        ),
        api_route(
            "GET",
            "/calls/policy",
            "calls.policy_get",
            calls::policy_get,
        ),
        api_route(
            "PUT",
            "/calls/policy",
            "calls.policy_set",
            calls::policy_set,
        ),
        api_route(
            "PUT",
            "/calls/outcomes",
            "calls.outcomes_set",
            calls::outcomes_set,
        ),
        api_route(
            "PUT",
            "/calls/scenarios",
            "calls.scenario_set",
            calls::scenario_set,
        ),
        api_route(
            "PUT",
            "/calls/scorecard",
            "calls.scorecard_set",
            calls::scorecard_set,
        ),
        api_route("PUT", "/calls/queues", "calls.queue_set", calls::queue_set),
        api_route(
            "POST",
            "/calls/queue-items",
            "calls.queue_add",
            calls::queue_add,
        ),
        api_route(
            "GET",
            "/calls/queue-items",
            "calls.queue_items",
            calls::queue_items,
        ),
        api_route("POST", "/calls/next", "calls.next", calls::next),
        api_route(
            "POST",
            "/calls/queue-items/{item_id}/release",
            "calls.item_release",
            calls::item_release,
        ),
        api_route(
            "PUT",
            "/calls/worker",
            "calls.worker_set",
            calls::worker_set,
        ),
        api_route(
            "GET",
            "/calls/workers",
            "calls.workers_list",
            calls::workers_list,
        ),
        api_route("GET", "/calls/line", "calls.line_get", calls::line_get),
        api_route("PUT", "/calls/line", "calls.line_setup", calls::line_setup),
        api_route(
            "POST",
            "/calls/line/test",
            "calls.line_test",
            calls::line_test,
        ),
        api_route(
            "POST",
            "/calls/line/confirm",
            "calls.line_confirm",
            calls::line_confirm,
        ),
        api_route("GET", "/calls/board", "calls.board", calls::board),
        api_route("GET", "/calls/measures", "calls.measures", calls::measures),
        api_route(
            "PUT",
            "/calls/inbound",
            "calls.inbound_set",
            calls::inbound_set,
        ),
        api_route(
            "POST",
            "/calls/inbound/route",
            "calls.inbound_route",
            calls::inbound_route,
        ),
        api_route(
            "GET",
            "/calls/inbound",
            "calls.inbound_list",
            calls::inbound_list,
        ),
        api_route("POST", "/calls", "calls.place", calls::place),
        api_route("GET", "/calls/{call_id}", "calls.get", calls::get),
        api_route("GET", "/calls", "calls.list", calls::list),
        api_route("POST", "/calls/{call_id}/end", "calls.end", calls::end),
        api_route(
            "GET",
            "/calls/{call_id}/events",
            "calls.listen",
            calls::listen,
        ),
        api_route("POST", "/calls/{call_id}/say", "calls.say", calls::say),
        api_route(
            "POST",
            "/calls/{call_id}/transfer",
            "calls.transfer",
            calls::transfer,
        ),
        api_route(
            "POST",
            "/calls/{call_id}/consult",
            "calls.consult",
            calls::consult,
        ),
        api_route("POST", "/calls/{call_id}/join", "calls.join", calls::join),
        api_route("POST", "/calls/{call_id}/keys", "calls.keys", calls::keys),
        api_route(
            "POST",
            "/calls/{call_id}/monitor",
            "calls.monitor",
            calls::monitor,
        ),
        api_route(
            "POST",
            "/calls/{call_id}/whisper",
            "calls.whisper",
            calls::whisper,
        ),
        api_route("POST", "/calls/{call_id}/hold", "calls.hold", calls::hold),
        api_route(
            "GET",
            "/calls/{call_id}/recording",
            "calls.recording",
            calls::recording,
        ),
        api_route(
            "DELETE",
            "/calls/{call_id}/recording",
            "calls.recording_delete",
            calls::recording_delete,
        ),
        api_route(
            "POST",
            "/calls/{call_id}/review",
            "calls.review",
            calls::review,
        ),
        api_route(
            "POST",
            "/calls/{call_id}/recording",
            "calls.record",
            calls::record,
        ),
        api_route("POST", "/calls/{call_id}/csat", "calls.csat", calls::csat),
        api_route(
            "PUT",
            "/calls/{call_id}/transcript",
            "calls.transcript_set",
            calls::transcript_set,
        ),
        api_route(
            "POST",
            "/calls/{call_id}/approval",
            "calls.approve",
            calls::approve,
        ),
        api_route(
            "POST",
            "/voice/bridge/register",
            "calls.bridge.register",
            voice_bridge::register,
        ),
        api_route(
            "GET",
            "/voice/bridge/commands",
            "calls.bridge.commands",
            voice_bridge::commands,
        ),
        api_route(
            "POST",
            "/voice/bridge/events",
            "calls.bridge.events",
            voice_bridge::events,
        ),
        api_route(
            "POST",
            "/voice/bridge/recordings",
            "calls.bridge.recording",
            voice_bridge::recording,
        ),
        api_route(
            "POST",
            "/devices/bridge/register",
            "devices.bridge.register",
            device_bridge::register,
        ),
        api_route(
            "GET",
            "/devices/bridge/commands",
            "devices.bridge.commands",
            device_bridge::commands,
        ),
        api_route(
            "POST",
            "/devices/bridge/results",
            "devices.bridge.results",
            device_bridge::results,
        ),
        api_route(
            "POST",
            "/devices/bridge/files",
            "devices.bridge.files",
            device_bridge::files,
        ),
        api_route(
            "POST",
            "/devices/pair/start",
            "devices.pair.start",
            devices::pair_start,
        ),
        api_route(
            "POST",
            "/devices/pair/status",
            "devices.pair.status",
            devices::pair_status,
        ),
        api_route("GET", "/devices", "devices.list", devices::list),
        api_route(
            "POST",
            "/devices/{capability_id}/observe",
            "devices.observe",
            devices::observe,
        ),
        api_route(
            "POST",
            "/devices/{capability_id}/act",
            "devices.act",
            devices::act,
        ),
        api_route(
            "GET",
            "/devices/commands/{command_id}",
            "devices.command_get",
            devices::command_get,
        ),
        api_route(
            "GET",
            "/devices/{capability_id}/commands",
            "devices.commands",
            devices::commands,
        ),
        api_route(
            "POST",
            "/devices/chat-send",
            "devices.chat_send",
            devices::chat_send,
        ),
        api_route(
            "POST",
            "/devices/pair/approve",
            "devices.pair_approve",
            devices::pair_approve,
        ),
        api_route(
            "GET",
            "/prospects/playbook",
            "prospects.playbook",
            prospects::playbook,
        ),
        api_route(
            "POST",
            "/prospects/check",
            "prospects.check",
            prospects::check,
        ),
        api_route("POST", "/prospects", "prospects.create", prospects::create),
        api_route(
            "PATCH",
            "/prospects/{prospect_id}",
            "prospects.update",
            prospects::update,
        ),
        api_route("GET", "/prospects", "prospects.list", prospects::list),
        api_route(
            "GET",
            "/prospects/{prospect_id}",
            "prospects.get",
            prospects::get,
        ),
        api_route(
            "POST",
            "/prospects/{prospect_id}/scores",
            "prospects.score",
            prospects::score,
        ),
        api_route(
            "POST",
            "/prospects/{prospect_id}/decision",
            "prospects.decide",
            prospects::decide,
        ),
        api_route(
            "POST",
            "/prospects/{prospect_id}/draft",
            "prospects.message_draft",
            prospects::message_draft,
        ),
        api_route(
            "POST",
            "/prospects/do-not-contact",
            "prospects.do_not_contact",
            prospects::do_not_contact,
        ),
        api_route(
            "POST",
            "/prospects/do-not-contact/lift",
            "prospects.dnc_lift",
            prospects::dnc_lift,
        ),
        api_route(
            "POST",
            "/prospects/{prospect_id}/erase",
            "prospects.erase",
            prospects::erase,
        ),
        api_route(
            "GET",
            "/prospects/settings",
            "prospects.settings_get",
            prospects::settings_get,
        ),
        api_route(
            "PUT",
            "/prospects/settings",
            "prospects.settings_set",
            prospects::settings_set,
        ),
        api_route(
            "POST",
            "/prospects/promote",
            "prospects.promote",
            prospects::promote,
        ),
        api_route(
            "GET",
            "/prospects/report",
            "prospects.report",
            prospects::report,
        ),
        api_route(
            "GET",
            "/outreach/templates",
            "outreach.templates_list",
            outreach::templates_list,
        ),
        api_route(
            "POST",
            "/outreach/templates",
            "outreach.templates_save",
            outreach::templates_save,
        ),
        api_route(
            "POST",
            "/outreach/templates/{template_id}/archive",
            "outreach.templates_archive",
            outreach::templates_archive,
        ),
        api_route(
            "GET",
            "/outreach/campaigns",
            "outreach.campaigns_list",
            outreach::campaigns_list,
        ),
        api_route(
            "GET",
            "/outreach/campaigns/{campaign_id}",
            "outreach.campaigns_get",
            outreach::campaigns_get,
        ),
        api_route(
            "POST",
            "/outreach/campaigns",
            "outreach.campaigns_save",
            outreach::campaigns_save,
        ),
        api_route(
            "POST",
            "/outreach/audience-preview",
            "outreach.audience_preview",
            outreach::audience_preview,
        ),
        api_route(
            "POST",
            "/outreach/campaigns/{campaign_id}/launch",
            "outreach.campaigns_launch",
            outreach::campaigns_launch,
        ),
        api_route(
            "POST",
            "/outreach/campaigns/{campaign_id}/approve",
            "outreach.campaigns_approve",
            outreach::campaigns_approve,
        ),
        api_route(
            "POST",
            "/outreach/campaigns/{campaign_id}/control",
            "outreach.campaigns_control",
            outreach::campaigns_control,
        ),
        api_route(
            "POST",
            "/outreach/campaigns/{campaign_id}/enrollments",
            "outreach.enroll",
            outreach::enroll,
        ),
        api_route(
            "GET",
            "/outreach/campaigns/{campaign_id}/enrollments",
            "outreach.enrollments_list",
            outreach::enrollments_list,
        ),
        api_route(
            "POST",
            "/outreach/enrollments/{enrollment_id}/stop",
            "outreach.enrollments_stop",
            outreach::enrollments_stop,
        ),
        api_route(
            "POST",
            "/outreach/enrollments/personalization",
            "outreach.personalize",
            outreach::personalize,
        ),
        api_route(
            "POST",
            "/outreach/campaigns/{campaign_id}/test",
            "outreach.test_send",
            outreach::test_send,
        ),
        api_route(
            "GET",
            "/outreach/report",
            "outreach.report",
            outreach::report,
        ),
        api_route(
            "GET",
            "/outreach/settings",
            "outreach.settings_get",
            outreach::settings_get,
        ),
        api_route(
            "PUT",
            "/outreach/settings",
            "outreach.settings_set",
            outreach::settings_set,
        ),
        api_route(
            "GET",
            "/research/tasks",
            "research.tasks_list",
            research::list,
        ),
        api_route(
            "GET",
            "/research/tasks/{task_id}",
            "research.tasks_get",
            research::get,
        ),
        api_route(
            "POST",
            "/research/tasks",
            "research.tasks_create",
            research::create,
        ),
        api_route(
            "POST",
            "/research/tasks/{task_id}/claim",
            "research.tasks_claim",
            research::claim,
        ),
        api_route(
            "POST",
            "/research/tasks/{task_id}/close",
            "research.tasks_close",
            research::close,
        ),
        api_route("GET", "/designs", "design.list", design::list),
        api_route("GET", "/designs/{key}", "design.get", design::get),
        api_route(
            "POST",
            "/designs/{key}/versions",
            "design.version_save",
            design::version_save,
        ),
        api_route(
            "POST",
            "/designs/{key}/recheck",
            "design.recheck",
            design::recheck,
        ),
        api_route(
            "POST",
            "/designs/{key}/files",
            "design.file_upload",
            design::file_upload,
        ),
        api_route(
            "GET",
            "/design-files/{file_id}",
            "design.file",
            design::file,
        ),
        api_route("POST", "/designs/{key}/send", "design.send", design::send),
        api_route(
            "GET",
            "/sales/stages",
            "sales.stages_get",
            sales::stages_get,
        ),
        api_route(
            "PUT",
            "/sales/stages",
            "sales.stages_set",
            sales::stages_set,
        ),
        api_route(
            "GET",
            "/sales/orders",
            "sales.orders_list",
            sales::orders_list,
        ),
        api_route(
            "GET",
            "/sales/orders/{order_id}",
            "sales.order_get",
            sales::order_get,
        ),
        api_route(
            "POST",
            "/sales/orders",
            "sales.order_open",
            sales::order_open,
        ),
        api_route(
            "POST",
            "/sales/orders/{order_id}/move",
            "sales.order_move",
            sales::order_move,
        ),
        api_route(
            "POST",
            "/sales/orders/{order_id}/payments",
            "sales.order_pay",
            sales::order_pay,
        ),
        api_route(
            "POST",
            "/sales/orders/{order_id}/cancel",
            "sales.order_cancel",
            sales::order_cancel,
        ),
        api_route("POST", "/approvals", "approvals.ask", sales::approval_ask),
        api_route(
            "POST",
            "/approvals/{approval_id}/answer",
            "approvals.answer",
            sales::approval_answer,
        ),
        api_route("GET", "/approvals", "approvals.list", sales::approvals_list),
        api_route("GET", "/ideas", "ideas.list", ideas::list),
        api_route("GET", "/ideas/{idea_id}", "ideas.get", ideas::get),
        api_route("POST", "/ideas", "ideas.propose", ideas::propose),
        api_route(
            "POST",
            "/ideas/{idea_id}/decide",
            "ideas.decide",
            ideas::decide,
        ),
        api_route("POST", "/ideas/{idea_id}/plan", "ideas.plan", ideas::plan),
        api_route(
            "POST",
            "/ideas/{idea_id}/start",
            "ideas.start",
            ideas::start,
        ),
        api_route(
            "GET",
            "/results/goal",
            "results.goal_get",
            results::goal_get,
        ),
        api_route(
            "PUT",
            "/results/goal",
            "results.goal_set",
            results::goal_set,
        ),
        api_route(
            "GET",
            "/results/pending",
            "results.pending",
            results::pending,
        ),
        api_route(
            "GET",
            "/results/compare",
            "results.compare",
            results::compare,
        ),
        api_route(
            "POST",
            "/results/insights",
            "results.insight_write",
            results::insight_write,
        ),
        api_route(
            "GET",
            "/results/reviews",
            "results.reviews",
            results::reviews,
        ),
        api_route(
            "GET",
            "/results/reviews/{review_id}",
            "results.review_get",
            results::review_get,
        ),
        api_route(
            "PUT",
            "/results/reviews/{review_id}/answer",
            "results.review_answer",
            results::review_answer,
        ),
        api_route(
            "PUT",
            "/results/reviews/{review_id}/link",
            "results.report_link",
            results::report_link,
        ),
        api_route(
            "GET",
            "/report/{token}",
            "report.page",
            results::report_page,
        ),
        api_route("GET", "/flow", "flow.graph", flow::graph),
        api_route(
            "GET",
            "/flow/modules/{module_id}/records",
            "flow.records",
            flow::records,
        ),
        api_route("POST", "/flow/records", "flow.emit", flow::emit),
        api_route("POST", "/flow/inbox", "flow.give", flow::give),
        api_route("POST", "/flow/receipts", "flow.ack", flow::ack),
        api_route("POST", "/flow/runners", "flow.runner_set", flow::runner_set),
        api_route("POST", "/flow/wires", "flow.wire", flow::wire),
        api_route("PUT", "/flow/canvas", "flow.canvas_set", flow::canvas_set),
        api_route(
            "GET",
            "/flow/modules/{module_id}/seat",
            "flow.module_seat",
            flow::module_seat,
        ),
        api_route(
            "GET",
            "/distribution",
            "distribution.get",
            distribution::get,
        ),
        api_route(
            "PUT",
            "/distribution/rules",
            "distribution.rules_set",
            distribution::rules_set,
        ),
        api_route(
            "PUT",
            "/distribution/reps/{user_id}",
            "distribution.rep_set",
            distribution::rep_set,
        ),
        api_route(
            "GET",
            "/distribution/assignments",
            "distribution.assignments_list",
            distribution::assignments_list,
        ),
        api_route(
            "POST",
            "/distribution/backfill",
            "distribution.backfill",
            distribution::backfill,
        ),
        api_route("GET", "/events/pending", "events.pending", events::pending),
        api_route("POST", "/events/ack", "events.ack", events::ack),
        api_route("GET", "/events", "events.list", events::list),
        api_route("GET", "/work/pending", "work.pending", work::pending),
        api_route(
            "PUT",
            "/work/checkin-interval",
            "work.set_checkin_interval",
            work::set_checkin_interval,
        ),
        api_route(
            "POST",
            "/platform/operators/{operator_id}/reset-password",
            "platform.operators.reset_password",
            platform::reset_password,
        ),
        api_route("GET", "/platform/health", "ops.health", ops::health),
        api_route("POST", "/platform/login", "platform.login", platform::login),
        api_route(
            "GET",
            "/platform/workspaces",
            "platform.workspaces.list",
            platform::list_workspaces,
        ),
        api_route(
            "GET",
            "/platform/payments",
            "platform.payments.list",
            platform_payments::list,
        ),
        api_route(
            "POST",
            "/platform/workspaces/{workspace_id}/payments/{payment_id}/confirm",
            "platform.billing.confirm",
            platform_payments::confirm,
        ),
        api_route(
            "POST",
            "/platform/workspaces/{workspace_id}/payments/{payment_id}/reissue",
            "platform.billing.reissue",
            platform_payments::reissue,
        ),
        api_route(
            "POST",
            "/platform/workspaces/{workspace_id}/revoke-activation",
            "platform.billing.revoke_activation",
            platform_payments::revoke_activation,
        ),
        api_route(
            "POST",
            "/platform/workspaces/{workspace_id}/suspend",
            "platform.workspaces.suspend",
            platform::suspend,
        ),
        api_route(
            "POST",
            "/platform/workspaces/{workspace_id}/resume",
            "platform.workspaces.resume",
            platform::resume,
        ),
    ]
}

/// The routes outside the API.
pub fn root_routes() -> Vec<RootRoute> {
    vec![root_route("GET", "/healthz", healthz)]
}

/// The catalog entry of `route`'s use case.
///
/// # Panics
///
/// When `catalog` has no use case with the route's id, or that use case's panel route is not
/// the route's method and full path, so a route the catalog does not describe stops the server
/// at startup instead of failing its requests.
pub fn resolve(route: &ApiRoute, catalog: &[UseCase]) -> UseCase {
    let (method, path, id) = (
        route.method,
        format!("{API_PREFIX}{}", route.path),
        route.use_case,
    );
    let Some(use_case) = catalog.iter().find(|uc| uc.id == id) else {
        panic!("route {method} {path} names use case `{id}`, which is not in the catalog");
    };
    if use_case.panel_route != Some((method, path.as_str())) {
        panic!(
            "route {method} {path} names use case `{id}`, whose catalog panel route is {:?}",
            use_case.panel_route
        );
    }
    *use_case
}

/// `200 {"ok":true}` while the process serves requests.
async fn healthz() -> Json<Value> {
    Json(json!({ "ok": true }))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use jt_app::gate::NoStrategyYet;
    use jt_app::usecases::Deps;
    use jt_app::usecases::strategy::{NoChannelsYet, NoopArchivedHook};
    use jt_testkit::fakes::{
        FakeAppConfig, FixedClock, FixedTokenGen, InMemoryUow, PlainHasher, PlainSecretBox,
        RecordingTenantHosts, ScriptedRegistry, SeqIdGen,
    };
    use time::macros::datetime;
    use tower::ServiceExt;

    use super::*;
    use crate::router;

    fn registered() -> Vec<(&'static str, String)> {
        let api = api_routes()
            .into_iter()
            .map(|r| (r.method, format!("{API_PREFIX}{}", r.path)));
        let root = root_routes()
            .into_iter()
            .map(|r| (r.method, r.path.to_owned()));
        api.chain(root).collect()
    }

    #[tokio::test]
    async fn router_matches_routes_table() {
        // The router registers exactly the table's entries, each once.
        let table: Vec<(&str, String)> =
            ROUTES.iter().map(|(m, p)| (*m, (*p).to_owned())).collect();
        assert_eq!(registered(), table);
        let unique: BTreeSet<_> = table.iter().collect();
        assert_eq!(unique.len(), table.len(), "no route is listed twice");

        // And each entry is really served with its method (a `GET` also with `HEAD`): no 404
        // or 405 from the fallbacks. Building the router also resolves every API route's use
        // case in the catalog.
        let state = AppState {
            deps: Deps {
                uow: Arc::new(InMemoryUow::new()),
                clock: Arc::new(FixedClock(datetime!(2026-10-22 09:00 UTC))),
                ids: Arc::new(SeqIdGen::new()),
                tokens: Arc::new(FixedTokenGen::new(["t1", "t2", "t3"])),
                hasher: Arc::new(PlainHasher),
                seal: Arc::new(PlainSecretBox),
                channels: Arc::new(NoChannelsYet),
                file_maintenance: Arc::new(jt_app::ports::files::NoFileMaintenance),
                media_fetch: Arc::new(jt_app::ports::files::UnavailableMediaFetcher),
                files: Arc::new(jt_app::ports::files::UnavailableFileStore),
                transition_hook: Arc::new(jt_app::ports::studio::NoStrategyTransition),
                archived_hook: Arc::new(NoopArchivedHook),
                hosts: Arc::new(RecordingTenantHosts::new()),
                apps: Arc::new(FakeAppConfig::default()),
                connectors: Arc::new(ScriptedRegistry::new()),
                ops: std::sync::Arc::new(jt_app::ports::ops::UnknownOps),
                ops_signals: std::sync::Arc::new(jt_app::ports::ops::OpsSignals::default()),
                device_uploads: std::sync::Arc::new(
                    jt_app::usecases::devices::uploads::UploadTurns::default(),
                ),
                bridge_signals: std::sync::Arc::new(
                    jt_app::std_impls::LocalBridgeSignals::default(),
                ),
                billing: jt_app::usecases::billing::BillingConfig {
                    price_minor: 123,
                    price_currency: "TRY".into(),
                    bank_instructions: "Synthetic bank instructions".into(),
                },
                job_lock: Arc::new(jt_testkit::fakes::FakeJobLock::new()),
                compositor: Arc::new(jt_app::ports::compose::UnavailableCompositor),
                documents: Arc::new(jt_app::ports::documents::UnavailableDocumentReader),
            },
            gate: Arc::new(NoStrategyYet),
            cookie_secure: false,
            panel_dir: None,
        };
        let app = router(state);
        let with_head = ROUTES.iter().flat_map(|&(method, path)| {
            let head = (method == "GET").then_some(("HEAD", path));
            std::iter::once((method, path)).chain(head)
        });
        for (method, path) in with_head {
            let req = Request::builder()
                .method(method)
                .uri(path)
                .header("x-requested-with", "jeeta-panel")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap();
            let response = app.clone().oneshot(req).await.unwrap();
            let status = response.status();
            // The pages opened by a link answer any token but an open link's as one not found: one
            // was reached when the answer is its own.
            if ["/api/shoot/", "/api/report/"]
                .iter()
                .any(|p| path.starts_with(p))
                && status == StatusCode::NOT_FOUND
            {
                let body = axum::body::to_bytes(response.into_body(), 4096)
                    .await
                    .unwrap();
                assert!(
                    method == "HEAD"
                        || ["no such shoot link", "no such report"]
                            .iter()
                            .any(|own| String::from_utf8_lossy(&body).contains(own)),
                    "{method} {path}"
                );
                continue;
            }
            assert!(
                status != StatusCode::NOT_FOUND && status != StatusCode::METHOD_NOT_ALLOWED,
                "{method} {path} answered {status}"
            );
        }
    }
}
