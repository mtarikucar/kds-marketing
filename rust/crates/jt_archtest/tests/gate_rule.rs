//! The gate rule, structural half (spec §5, B1): only the use cases the Global Constraints list
//! may be `Exempt` from the strategy gate; every other use case is `Gated`. The inbox rows that
//! read or answer customers are listed one by one ([`EXEMPT_INBOX`]), so a new inbox row is
//! `Gated` until someone decides it answers customers. Separately, only
//! `auth.*`, `workspace.*` and `platform.*` use cases and the objections (a business's
//! do-not-contact and erasure), plus the read-only module registry, run whatever the workspace's status, and
//! `strategy.*` and `work.*` ones also while it awaits payment (never while it is suspended).
//! The behavioural half (a gated use case answers `STRATEGY_REQUIRED` / `WORKSPACE_INACTIVE`)
//! lives in the adapters' tests.

use jt_app::catalog::{CATALOG, GateMode, StatusExemption};

/// Id prefixes whose use cases may be exempt: identity, workspace and team administration, keys
/// and agents, the platform console, the strategy itself (it is what opens the gate), the
/// capabilities and budget items (the consultation needs to know what the workspace has, spec
/// §5), the pending work (an agent asks what is pending before any strategy exists), connecting
/// accounts (part of the consultation's prerequisites, M1b), the inbound events (observation,
/// not planned work, M1b) and the design module (a part is built and checked against the
/// workshop whatever the marketing strategy says: the gate keeps marketing work behind an
/// approved strategy, and this is none; what its use cases wait for is the module's
/// installation, `jt_app::gate::gating_module`), and so is the sales and order module with its
/// approvals (a sale is recorded and delivered whatever the marketing strategy says).
const EXEMPT_PREFIXES: &[&str] = &[
    "auth.",
    "workspace.",
    "team.",
    "roles.",
    "api_keys.",
    "agents.",
    "platform.",
    "strategy.",
    "capability.",
    "budget.",
    "work.",
    "connector.",
    "events.",
    "design.",
    "sales.",
    "showcase.",
    "approvals.",
    "ideas.",
    "results.",
    "flow.",
];

/// The inbox rows that read or answer the workspace's own customers, which never waits for a
/// marketing strategy (owner decision of 2026-11-03). Listed one by one, never as a prefix: a
/// new inbox row stays `Gated` until it is added here. The one inbox row left out starts contact
/// nobody asked for: `inbox.send` writes to a person, not in a conversation, with commercial
/// intent only, and may open a conversation no customer started.
const EXEMPT_INBOX: &[&str] = &[
    "inbox.pending",
    "inbox.context",
    "inbox.conversations.list",
    "inbox.platforms",
    "inbox.conversations.get",
    "inbox.messages.list",
    "inbox.message_media",
    "inbox.message_original",
    "inbox.message_story",
    "inbox.take_over",
    "inbox.hand_to_agent",
    "inbox.snooze",
    "inbox.unsnooze",
    "inbox.close",
    "inbox.reply",
    "inbox.people.search",
    "inbox.people.get",
    "inbox.people.erase",
    "inbox.people.create",
    "inbox.people.set_kind",
    "inbox.identities.add",
    "inbox.journeys.open",
    "inbox.events.report",
    "inbox.lost_reasons.list",
    "inbox.lost_reasons.set",
    "inbox.journeys.get",
    "inbox.journeys.assign_owner",
    "inbox.status_labels.set",
    "inbox.merges.list",
    "inbox.merges.apply",
    "inbox.merges.undo",
    "inbox.merges.refuse",
    "inbox.tasks.create",
    "inbox.tasks.complete",
    "inbox.tasks.list",
    "inbox.notes.add",
    "inbox.consent.record",
    "inbox.consent.list",
    "inbox.suppressions.add",
    "inbox.suppressions.remove",
    "inbox.quotes.send",
    "inbox.quotes.accept",
    "inbox.quotes.list",
    "inbox.appointments.book",
    "inbox.appointments.cancel",
    "inbox.appointments.held",
    // The email facts a reply or a quote by email needs as much as a first email does.
    "inbox.email_settings_get",
    "inbox.email_settings_set",
    // Comments: moderating, marking handled, and approving or discarding a held answer are
    // answering customers too.
    "inbox.public.hide",
    "inbox.public.delete",
    "inbox.public.mark_handled",
    "inbox.public.approve",
    "inbox.public.discard",
    // Comment rules answer a comment its author wrote: a reply, never outreach.
    "inbox.comment_rules.list",
    "inbox.comment_rules.set",
    "inbox.comment_rules.due",
    "inbox.whatsapp_templates.list",
    "inbox.whatsapp_templates.create",
    "inbox.whatsapp_templates.delete",
    // The public side: complaints, crises and ready answers are about people who wrote first.
    "inbox.public.label",
    "inbox.community.get",
    "inbox.community.set",
    "inbox.community.open",
    "inbox.community.update",
    "inbox.community.report",
    "inbox.community.check",
    "inbox.ad_share.record",
];

/// Single use cases that may be exempt outside those prefixes. Of the ledger, only reading it is.
const EXEMPT_IDS: &[&str] = &[
    // The panel's steps for an agent: each runs behind the gate of its own route.
    "panel.steps",
    "panel.read",
    "panel.do",
    "content.posts",
    "content.post_get",
    "content.post_request",
    "content.files_add",
    "content.special_day_skip",
    "content.version_cancel",
    "content.post_dismiss",
    "content.tree",
    "content.analysis_queue",
    "content.areas",
    "content.olay_view",
    "content.area_claim",
    "content.area_progress",
    "content.area_release",
    "content.area_redo",
    // The content studio's agent surface (design 2026-11-29 §10.1): preparation, as the steps.
    "content.studio_get",
    "content.edit_plan",
    "content.edit_command",
    "content.render_add",
    "content.run_record",
    "content.models_declare",
    "content.models_list",
    // Its person side (PR 4).
    "content.studio_graph",
    "content.studio_node",
    "content.studio_set",
    "content.step_edit",
    "content.step_approve",
    "content.models_default_set",
    "social.versions_waiting",
    "social.accounts_list",
    "social.account_get",
    "social.account_pause",
    // The plan page's link is an owner's to give away; the page is for whoever holds it.
    "social.plan_link_get",
    "social.plan_link_open",
    "social.plan_link_close",
    "plan.page",
    "plan.post",
    "plan.approve",
    "plan.change",
    "social.own_posts",
    "social.own_post_image",
    "social.own_post",
    "social.audience",
    // Reading a campaign, a person's own decisions that need no strategy, the agent's hold and
    // a stop are exempt; whatever commits or spends is gated.
    "ads.campaigns_list",
    "ads.campaign_get",
    "ads.campaign_open",
    "ads.campaign_decline",
    "ads.campaign_claim",
    "ads.campaign_release",
    "ads.campaign_pause",
    "ads.campaign_end",
    "ads.ad_preview",
    "ads.breakdown",
    "ads.placement_check",
    "ads.placement_controls_get",
    "ads.placement_controls_set",
    "ads.audiences_list",
    "ads.audience_create",
    "ads.book_get",
    "ads.invoice_save",
    "ads.tax_set",
    "ads.signals_check",
    "ads.test_set",
    "ads.test_read",
    "ads.test_close",
    // Modules describe the work area and its assignments; configuration precedes strategy.
    // Explicit identities keep any future executable module action gated by default.
    // A business's own modules: the tools they use keep their own gate.
    "code.list",
    "code.state",
    "code.guide",
    "code.records",
    "code.read",
    "code.propose",
    "code.take_back",
    "code.decide",
    "code.undo",
    "code.screen",
    "code.run",
    "modules.list",
    "modules.guide",
    "modules.guide_close",
    "modules.quality",
    "modules.install",
    "modules.update",
    "modules.pin",
    "modules.remove",
    "modules.copy_save",
    "modules.copy_remove",
    "modules.copies",
    "modules.copy_restore",
    // The tool it names meets its own gate, in the copy.
    "modules.copy_do",
    "modules.snapshots",
    "modules.snapshot_take",
    "modules.snapshot_check",
    "modules.fields",
    "modules.fields_save",
    "modules.field_values_save",
    "modules.versions",
    "modules.version_set",
    "modules.version_hold",
    "modules.put_back",
    "modules.records_read",
    "ops.health",
    "billing.status",
    "billing.activate",
    "billing.report_payment",
    "ledger.list",
    "studio.brake",
    // Stopping what runs never waits for the gate (design 2026-11-19 D12); the posting policy
    // is not the strategy. A campaign's resume still needs a frame (checked in the use case).
    "studio.posting_policy_set",
    "calls.end",
    "calls.transfer",
    "outreach.campaigns_control",
    "outreach.enrollments_stop",
    "studio.ledger",
    "studio.ledger_export",
    // The materials library: the owner gathers materials before and while the strategy is
    // worked out (spec 2026-11-03 D35), uploads included.
    "studio.project_list",
    "studio.project_create",
    "studio.project_get",
    "studio.project_update",
    "studio.project_materials",
    "studio.project_request",
    "studio.project_request_update",
    "studio.project_production",
    "studio.project_publication",
    "studio.file_upload",
    "studio.file_stream",
    "studio.file_stream_abort",
    // An agent's link to send a library file to, as `file_upload` takes one.
    "studio.file_upload_link",
    "studio.olays_list",
    "studio.olay_get",
    "studio.olay_create",
    "studio.olay_update",
    "studio.olay_confirm",
    "studio.materials_list",
    "studio.material_get",
    "studio.material_add",
    "studio.material_tag",
    "studio.material_rights",
    // Preparing and organising the library also precedes strategy approval. These rows only
    // analyse or produce library assets; scheduling and publishing still require the gate.
    "studio.material_intelligence_list",
    "studio.material_intelligence_get",
    "studio.material_intelligence_update",
    "studio.material_preview",
    "studio.material_analysis_retry",
    "studio.material_analysis_claim",
    "studio.material_analysis_complete",
    "studio.material_analysis_fail",
    "studio.material_production_request",
    "studio.material_production_list",
    "studio.material_production_claim",
    "studio.material_production_complete",
    "studio.material_production_fail",
    "studio.material_permission",
    "studio.material_free",
    "studio.material_bind",
    "studio.material_delete",
    "studio.slot_materials",
    "studio.calendar_list",
    "studio.calendar_set",
    "studio.material_policy_set",
    // Composed posts render the library's photos; they publish nothing.
    "studio.post_templates",
    "studio.post_render",
    "studio.brand_get",
    "studio.brand_set",
    "studio.shoot_list",
    "studio.shoot_request",
    "studio.shoot_resolve",
    "studio.shoot_plan",
    // The shoot page and its link: footage needs no strategy.
    "studio.shoot_link_get",
    "studio.shoot_link_open",
    "studio.shoot_link_close",
    "shoot.page",
    "shoot.file",
    "shoot.file_abort",
    "shoot.send",
    // A report opened by its link.
    "report.page",
    "calls.policy_get",
    // How the module gets its line, and whether it has one.
    "calls.line_get",
    "calls.line_setup",
    "calls.line_test",
    "calls.line_confirm",
    // The voice bridge's line is set up before any strategy.
    "calls.bridge.register",
    "calls.bridge.commands",
    "calls.bridge.events",
    "calls.bridge.recording",
    // So are the phones the device bridge drives, and what an agent does with them.
    "devices.bridge.register",
    "devices.bridge.commands",
    "devices.bridge.results",
    "devices.bridge.files",
    "devices.list",
    "devices.observe",
    "devices.act",
    "devices.command_get",
    "devices.commands",
    "devices.chat_send",
    "devices.pair.start",
    "devices.pair.status",
    "devices.pair_approve",
    // A business's objection and an erasure must always be recordable (leads spec D29).
    "prospects.do_not_contact",
    "prospects.erase",
];

fn may_be_exempt(id: &str) -> bool {
    EXEMPT_PREFIXES.iter().any(|p| id.starts_with(p))
        || EXEMPT_IDS.contains(&id)
        || EXEMPT_INBOX.contains(&id)
}

#[test]
fn only_listed_use_cases_are_exempt() {
    let offenders: Vec<&str> = CATALOG
        .iter()
        .filter(|uc| uc.gate == GateMode::Exempt && !may_be_exempt(uc.id))
        .map(|uc| uc.id)
        .collect();
    assert!(
        offenders.is_empty(),
        "use cases exempt from the gate without being on the exempt list (make them Gated): \
         {offenders:?}"
    );
}

/// Id prefixes whose use cases run whatever the workspace's status, as the Global Constraints
/// list them; written out here rather than read from `jt_app`, so a change there fails this test.
const STATUS_EXEMPT_PREFIXES: &[&str] = &["auth.", "workspace.", "platform."];

/// Id prefixes whose use cases also run while the workspace awaits payment (the strategy may be
/// worked out before payment, and an agent may ask what is pending meanwhile), but not while it
/// is suspended.
const PENDING_PAYMENT_EXEMPT_PREFIXES: &[&str] = &["strategy.", "work."];

#[test]
fn only_auth_workspace_and_platform_run_while_suspended_and_strategy_and_work_while_unpaid() {
    let expected = |id: &str| {
        if matches!(
            id,
            "billing.status"
                | "ops.health"
                | "modules.list"
                | "prospects.do_not_contact"
                | "prospects.erase"
                | "devices.pair.start"
                | "devices.pair.status"
                | "panel.steps"
                | "panel.read"
                | "panel.do"
        ) || STATUS_EXEMPT_PREFIXES.iter().any(|p| id.starts_with(p))
        {
            StatusExemption::Always
        } else if id == "billing.activate"
            || id == "billing.report_payment"
            || PENDING_PAYMENT_EXEMPT_PREFIXES
                .iter()
                .any(|p| id.starts_with(p))
        {
            StatusExemption::PendingPayment
        } else {
            StatusExemption::Never
        }
    };
    let wrong: Vec<(&str, StatusExemption)> = CATALOG
        .iter()
        .filter(|uc| uc.status_exemption != expected(uc.id))
        .map(|uc| (uc.id, uc.status_exemption))
        .collect();
    assert!(
        wrong.is_empty(),
        "status_exemption must match the explicit status allowlist (including modules.list); \
         module mutations require an active workspace: {wrong:?}"
    );
    assert_eq!(
        jt_app::catalog::STATUS_EXEMPT_PREFIXES,
        STATUS_EXEMPT_PREFIXES
    );
    assert_eq!(
        jt_app::catalog::PENDING_PAYMENT_EXEMPT_PREFIXES,
        PENDING_PAYMENT_EXEMPT_PREFIXES
    );
}

/// Connecting accounts and reading the inbound events (M1b) are part of the consultation's
/// prerequisites and observation, not planned work: every `connector.*` and `events.*` use case
/// is exempt from the strategy gate, and none is exempt from the workspace-status check (a
/// workspace awaiting payment or suspended connects nothing and acknowledges nothing).
#[test]
fn connection_and_event_use_cases_are_strategy_exempt_but_status_checked() {
    let rows: Vec<_> = CATALOG
        .iter()
        .filter(|uc| uc.id.starts_with("connector.") || uc.id.starts_with("events."))
        .collect();
    // Nine connection use cases (eight tools and the panel's OAuth callback) and three event
    // ones: not vacuous.
    let ids: Vec<&str> = rows.iter().map(|uc| uc.id).collect();
    assert_eq!(
        ids,
        [
            "connector.start_oauth",
            "connector.complete_oauth",
            "connector.confirm_assets",
            "connector.set_credentials",
            "connector.probe",
            "connector.health",
            "connector.reconnect",
            "connector.hooks",
            "connector.sign_ins",
            "connector.set_pbx_policy",
            "connector.set_shop_order",
            "events.pending",
            "events.ack",
            "events.list",
        ]
    );
    for uc in rows {
        assert_eq!(uc.gate, GateMode::Exempt, "{} is strategy-exempt", uc.id);
        assert_eq!(
            uc.status_exemption,
            StatusExemption::Never,
            "{} is subject to the workspace-status check",
            uc.id
        );
    }
}

#[test]
fn the_exempt_list_rejects_other_use_cases() {
    assert!(may_be_exempt("team.invite"));
    assert!(may_be_exempt("ledger.list"));
    assert!(may_be_exempt("strategy.knowledge_get"));
    assert!(may_be_exempt("capability.groups.create"));
    assert!(may_be_exempt("budget.spend.record"));
    assert!(may_be_exempt("work.pending"));
    assert!(may_be_exempt("connector.probe"));
    assert!(may_be_exempt("events.ack"));
    assert!(may_be_exempt("inbox.reply"));
    // An inbox row is exempt only by name: a new one, and outreach, are not.
    assert!(!may_be_exempt("inbox.send"));
    assert!(!may_be_exempt("inbox.broadcast"));
    assert!(!may_be_exempt("inboxes.list"));
    assert!(!may_be_exempt("connectors.list"));
    assert!(!may_be_exempt("event.list"));
    assert!(!may_be_exempt("strategies.list"));
    assert!(!may_be_exempt("capabilities.list"));
    assert!(!may_be_exempt("budgets.list"));
    assert!(!may_be_exempt("ledger.export"));
    assert!(!may_be_exempt("mail.send"));
    assert!(!may_be_exempt("teams.list"));
    assert!(!may_be_exempt("works.list"));
}

/// `segment(.segment)+`, each segment `[a-z][a-z0-9_]*`.
fn is_dotted_lowercase(id: &str) -> bool {
    let segments: Vec<&str> = id.split('.').collect();
    segments.len() >= 2
        && segments.iter().all(|s| {
            let mut chars = s.chars();
            chars.next().is_some_and(|c| c.is_ascii_lowercase())
                && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        })
}

#[test]
fn catalog_ids_are_dotted_lowercase() {
    assert!(is_dotted_lowercase("platform.workspaces.suspend"));
    assert!(!is_dotted_lowercase("team"));
    assert!(!is_dotted_lowercase("Team.list"));
    assert!(!is_dotted_lowercase("team..list"));
    assert!(!is_dotted_lowercase("team.list-all"));
    assert!(!is_dotted_lowercase("team.1list"));

    for uc in CATALOG {
        assert!(
            is_dotted_lowercase(uc.id),
            "use case id `{}` is not dotted lowercase",
            uc.id
        );
    }
}

#[test]
fn the_inbox_answers_customers_without_a_strategy_but_outreach_stays_gated() {
    let rows: Vec<_> = CATALOG
        .iter()
        .filter(|uc| uc.id.starts_with("inbox."))
        .collect();
    assert_eq!(rows.len(), 68);
    for row in rows {
        // Exempt exactly when listed; a row nobody listed is gated.
        assert_eq!(
            row.gate,
            if EXEMPT_INBOX.contains(&row.id) {
                GateMode::Exempt
            } else {
                GateMode::Gated
            },
            "{}",
            row.id
        );
        // Only the strategy part changed: every inbox row, erasure and suppressions among them,
        // still answers WORKSPACE_INACTIVE unless the workspace is active.
        assert_eq!(row.status_exemption, StatusExemption::Never, "{}", row.id);
    }
    assert_eq!(
        jt_app::catalog::find("inbox.send").map(|uc| uc.gate),
        Some(GateMode::Gated)
    );
    for id in EXEMPT_INBOX {
        assert!(jt_app::catalog::find(id).is_some(), "{id} is a catalog row");
    }
}
