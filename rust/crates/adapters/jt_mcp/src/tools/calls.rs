//! `jeeta_calls_*`: the workspace's phone calls (spec `2026-10-27-agent-voice-calls-design.md`
//! §7). An agent reads and sets the call policy, places a rep's call (the rep's PBX extension
//! rings first, then the person) or a call it talks on itself through the workspace's voice
//! bridge (`listen`, `say`, `transfer`, turn by turn), reads the call log and records how a call
//! went. Phone numbers are masked in every output of these tools.

use jt_app::ctx::Ctx;
use jt_app::ports::calls::CallId;
use jt_app::ports::calls::{Inbound, Queue, QueueItemId, Scenario};
use jt_app::usecases::Deps;
use jt_app::usecases::calls::board::{self as boards, MeasuresQuery};
use jt_app::usecases::calls::inbound::{self as inbound_calls, ListInput, RouteInput};
use jt_app::usecases::calls::incall;
use jt_app::usecases::calls::line::{self as phone_line, SetupInput};
use jt_app::usecases::calls::listen::{self, ListenQuery};
use jt_app::usecases::calls::queue::{
    self as queues, AddInput, ItemsQuery, NextInput, ReleaseInput, WorkerInput,
};
use jt_app::usecases::calls::say::{self, SayInput, TransferInput};
use jt_app::usecases::calls::{
    self, CheckInput, EndInput, ListQuery, OutcomesInput, PlaceInput, PolicyInput,
};
use jt_tenancy::Permission;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{NoArgs, ToolDef, args, listed, to_json};
use crate::registry::{ToolFuture, schema_for};

pub(super) fn definitions() -> Vec<ToolDef> {
    vec![
        ToolDef {
            use_case: "calls.policy_get",
            description: "Read the workspace's call policy: greeting_inbound, voicemail_text, \
                          recording_announcement, disclose_assistant and disclosure_sentence \
                          (the sentence every agent-driven opening must contain), \
                          holding_default, the timers (slow_agent_s, holding_again_s, \
                          fallback_after_s, caller_silence_s, caller_silence_close_s), \
                          max_duration_s, handoff_extension and estimated_minor_per_minute (the \
                          tariff per started minute, 0 when unknown), the rules of who is \
                          called when: attempt_cap (the most calls to one person inside \
                          attempt_days, 0 none), attempt_gap_minutes (the least time between \
                          two calls to one person), callee_from and callee_to (the calling \
                          hours where the person called is, by their number), languages (the \
                          languages an agent's call may be held in) and business_lines \
                          (whether a business's own line may be called commercially without \
                          prior consent where its country allows), and the texts only a \
                          person changes (you may read them): opening_outbound, \
                          transcript_notice, closing, phrases (the six lists of sentences the \
                          voice bridge plays on its own), disclosure_sentence and \
                          greeting_inbound, shown with the workspace's name filled into the \
                          approved templates the owner left unwritten. desk is the call desk: \
                          outcomes (the workspace's own outcome list: key, label, base, \
                          note_required, follow_up_required), topics, and scenarios (key, \
                          name, version, purpose, language, opening, goal, guide, closing, \
                          fields, outcomes, active): the scripts a call may follow and what it \
                          must bring back. [risk: READ]",
            permissions: &[Permission::CallsWork],
            schema: schema_for::<NoArgs>,
            run: policy_get,
        },
        ToolDef {
            use_case: "calls.policy_set",
            description: "Replace the workspace's call policy with the given one (every field \
                          as jeeta_calls_policy_get returns it; a field left out takes its \
                          default, except opening_outbound, transcript_notice, closing, \
                          phrases, disclosure_sentence and greeting_inbound, which only a \
                          person changes: left out or sent as read, they keep their stored \
                          values; a different value is FORBIDDEN, details.reason person_only \
                          naming the field). Only a person may turn disclose_assistant off \
                          or business_lines on (FORBIDDEN for you). attempt_cap 0 to 50, \
                          attempt_days 1 to 90, attempt_gap_minutes 0 to 10080, callee_from \
                          below callee_to (at most 24), languages 1 to 20 codes such as tr, en \
                          or pt-BR. desk is not changed here (jeeta_calls_outcomes_set, \
                          jeeta_calls_scenario_set). Returns the stored policy. [risk: WRITE]",
            permissions: &[Permission::CallsManage],
            schema: policy_schema,
            run: policy_set,
        },
        ToolDef {
            use_case: "calls.outcomes_set",
            description: "Replace the workspace's own list of call outcomes, its call topics, \
                          or both (the one left out stays). An outcome is {key (lower-case \
                          letters, digits, _), label, base (the built-in class it counts as: \
                          connected, no_answer, voicemail, refused_by_customer, appointment, \
                          callback_requested, other), note_required, follow_up_required}; at \
                          most 30 outcomes and 50 topics. Once the list has an outcome, every \
                          jeeta_calls_end must name one as result. An outcome a live scenario \
                          names cannot be dropped (VALIDATION, details.reason \
                          unknown_outcome). Returns the desk {outcomes, topics, scenarios}. \
                          [risk: WRITE]",
            permissions: &[Permission::CallsManage],
            schema: outcomes_schema,
            run: outcomes_set,
        },
        ToolDef {
            use_case: "calls.scenario_set",
            description: "Write one call scenario by its key: the script a call follows and \
                          the fields it must bring back. name, language, goal; optional \
                          purpose (the only purpose it may be used for), opening (played after \
                          the workspace's own opening on an agent's call), guide (at most 12 \
                          points to cover), closing, fields (at most 20: key, label, kind \
                          text, number, yes_no, choice with options, or date as YYYY-MM-DD, \
                          required), outcomes (the outcome keys a call by it may end with; \
                          all when empty) and active (false retires it: no new call is placed \
                          by it). The version is kept by Jeeta: 1 for a new key, one more each \
                          time the content changes, and every call keeps the version it was \
                          placed with. VALIDATION names details.field and details.reason. \
                          Returns the stored scenario. [risk: WRITE]",
            permissions: &[Permission::CallsManage],
            schema: scenario_schema,
            run: scenario_set,
        },
        ToolDef {
            use_case: "calls.scorecard_set",
            description: "Replace the workspace's quality card: the points every reviewed call \
                          is judged by (jeeta_calls_review). At most 20 points, each {key \
                          (lower-case letters, digits, _), label, weight (1 to 100, how much \
                          it counts beside the others), critical (a call that misses it scores \
                          0)}. Reviews written before keep the points they were judged by. The \
                          current card is desk.scorecard of jeeta_calls_policy_get. VALIDATION \
                          names details.field and details.reason. Returns {criteria}. \
                          [risk: WRITE]",
            permissions: &[Permission::CallsManage],
            schema: scorecard_schema,
            run: scorecard_set,
        },
        ToolDef {
            use_case: "calls.queue_set",
            description: "Write one call queue by its key: a list of people to call for one \
                          purpose (service, commercial or callback). name; optional scenario \
                          (the key of the scenario its calls follow), skill (only a worker \
                          holding it is handed its items), priority (0 to 9, the higher queue \
                          is served first), max_attempts (1 to 20, 3: unanswered calls before \
                          an item closes), retry_minutes (240: when an unanswered item is due \
                          again), active (false pauses it) and line (the capability id \
                          of the phone line its calls go over when a call names none). Jeeta keeps the list and its \
                          rules and never dials. VALIDATION names details.field and \
                          details.reason. Returns the queue. [risk: WRITE]",
            permissions: &[Permission::CallsManage],
            schema: queue_schema,
            run: queue_set,
        },
        ToolDef {
            use_case: "calls.queue_add",
            description: "Put people on a call queue: queue (its key), person_ids (1 to 200), \
                          optional due_at (RFC 3339: a callback's time; now when left out) and \
                          note (shown to whoever takes the item). A person who is unknown, \
                          erased, merged or already open on the queue is skipped and named \
                          with the reason. Whether a person may be called at all is decided \
                          when the call is placed. Returns {added, skipped}. [risk: WRITE]",
            permissions: &[Permission::CallsWork],
            schema: schema_for::<AddArgs>,
            run: queue_add,
        },
        ToolDef {
            use_case: "calls.queue_items",
            description: "Read the call queues: per queue how many items are due now, waiting \
                          for later, taken, done and dropped, and the items themselves (of one \
                          queue or state when named; limit 1 to 200, 50), the soonest due \
                          first. Returns {counts, items}. [risk: READ]",
            permissions: &[Permission::CallsWork],
            schema: schema_for::<ItemsArgs>,
            run: queue_items,
        },
        ToolDef {
            use_case: "calls.next",
            description: "Take the next due item of the live queues your skills fit (of queue \
                          alone when named): the highest priority first, then the soonest due. \
                          Returns {item, queue, scenario, person (the number masked), history \
                          (the person's last calls), coaching (what the reviews of \
                          your own latest calls told you; follow it)}; item is null when nothing is due. The \
                          item is yours for 15 minutes: place its call with jeeta_calls_place \
                          and queue_item (the item's id; the call takes the item's person and \
                          its queue's scenario), then record how it went with jeeta_calls_end, \
                          which settles the item by the queue's retry rule; or give it back \
                          with jeeta_calls_item_release. Nothing is dialled here. Asking \
                          puts an agent on duty for the calls that come in on the voice \
                          bridge: when one is yours the answer carries call (as \
                          jeeta_calls_get shows it) before any item; speak on it with \
                          jeeta_calls_listen and jeeta_calls_say and record it with \
                          jeeta_calls_end. wait_s (at most 25) waits that long for a call or \
                          an item. CONFLICT with details.reason worker_not_available (you \
                          are on a break or offline), queue_paused or skill_missing. \
                          [risk: WRITE]",
            permissions: &[Permission::CallsWork],
            schema: schema_for::<NextArgs>,
            run: next,
        },
        ToolDef {
            use_case: "calls.item_release",
            description: "Put a queue item back or close it without a call: item_id, action \
                          requeue (due at due_at, now when left out), drop (no call is \
                          owed), done (dealt with) or assign (only worker is handed it from \
                          now on; needs calls.manage), and an optional reason. For the worker holding \
                          the item; an item another worker holds needs calls.manage. A closed \
                          item is CONFLICT item_closed. Returns the item. [risk: WRITE]",
            permissions: &[Permission::CallsWork],
            schema: schema_for::<ReleaseArgs>,
            run: item_release,
        },
        ToolDef {
            use_case: "calls.worker_set",
            description: "Set a call worker's state (available, break or offline; on_call is \
                          set by the calls), PBX extension, skills or shift (hours: outside them \
                          the worker is handed nothing, CONFLICT outside_shift). Your own \
                          record when worker is left out; skills, hours and another worker's record (worker: its \
                          key, user:<id> or agent:<connection id>) need calls.manage, since \
                          skills decide which queues a worker is handed. A worker on a break \
                          or offline is handed no item. Returns the worker. [risk: WRITE]",
            permissions: &[Permission::CallsWork],
            schema: schema_for::<WorkerArgs>,
            run: worker_set,
        },
        ToolDef {
            use_case: "calls.workers_list",
            description: "List the workspace's call workers, people and agents: key, kind, \
                          state and since when, skills and extension. Returns {workers}. \
                          [risk: READ]",
            permissions: &[Permission::CallsWork],
            schema: schema_for::<NoArgs>,
            run: workers_list,
        },
        ToolDef {
            use_case: "calls.line_get",
            description: "Whether a phone call can be made right now and what stands in the \
                          way: ready, line (the capability a call goes through when none is \
                          named), checks (what the workspace needs besides a line: strategy; \
                          phone, a person's own), lines (each phone line with its number and \
                          its checks: account, balance, number, inbound), setup (the way to a \
                          line the workspace is on and its stage) and recipes (every way to a \
                          line: kind, brand, gives, price, apply_url, account_url, topup_url, \
                          papers, lines). A check has state (ok, missing, failing, unknown), \
                          blocks, value and fix (action, url). Read it before you place a \
                          call or when a person asks how to get a phone. [risk: READ]",
            permissions: &[Permission::CallsWork],
            schema: schema_for::<NoArgs>,
            run: line_get,
        },
        ToolDef {
            use_case: "calls.line_setup",
            description: "Take the workspace on a way to a phone line: kind is one of the \
                          recipes of jeeta_calls_line_get, stage chosen or applied (the \
                          application is with the provider). own_phone is a line at once: \
                          people then dial from their own mobile and write how it went. \
                          Leave kind out to leave the way. The account itself is opened by \
                          the person at the provider, and its keys go in with \
                          jeeta_connector_set_credentials. Returns what \
                          jeeta_calls_line_get returns. [risk: WRITE]",
            permissions: &[Permission::CallsWork, Permission::CapabilitiesManage],
            schema: schema_for::<LineSetupArgs>,
            run: line_setup,
        },
        ToolDef {
            use_case: "calls.board",
            description: "The calls as they stand right now: every queue with what is due, \
                          since when the longest waits (due_since), what waits for later and \
                          what is taken; the workers, people and agents, with their states \
                          and since when; and the calls on the line, the longest first, with \
                          the number masked, who holds them (worker: a worker's key), whether \
                          the caller is on hold and a rep consulted. Returns {at, queues, \
                          workers, live}. [risk: READ]",
            permissions: &[Permission::CallsWork],
            schema: schema_for::<NoArgs>,
            run: board,
        },
        ToolDef {
            use_case: "calls.measures",
            description: "How the last days went (days: 1 is today, 1 to 90, 7 when left \
                          out). placed: calls placed and the share that reached the person; \
                          came_in: offered, answered, abandoned, seconds to answer, service \
                          level; talk, wrap-up and handling seconds; first contact (the \
                          caller did not call again inside 7 days); csat; quality (the \
                          mean review score) and reviewed; cost and cost per \
                          person reached, in minor units; outcomes, topics; workers with \
                          their occupancy; lines with their answer rate beside the period \
                          before (falling: the number may be marked as spam); heat: calls by \
                          weekday (Monday first) and hour. A measure with nothing to measure \
                          is null. missed names the targets missed (the call policy's \
                          targets: service, abandoned, csat, quality). names gives the names of the \
                          workers and lines. [risk: READ]",
            permissions: &[Permission::CallsManage],
            schema: schema_for::<MeasuresArgs>,
            run: measures,
        },
        ToolDef {
            use_case: "calls.inbound_set",
            description: "Replace the workspace's rules for the calls that come in. active \
                          (false: a line that asks is told nothing); tz (IANA zone the hours \
                          are read in); hours (lists of days 1 Monday to 7 Sunday with from \
                          and to as HH:MM; always open when empty); holidays (date YYYY-MM-DD, \
                          name); blocked (numbers in E.164, or a beginning ending with *); \
                          menu (key 0-9, * or #, label, step); and the steps closed, otherwise \
                          (no key or one the menu lacks), known (a caller Jeeta already has, \
                          without the menu; optional) and overflow (no worker available). A \
                          step is {say, to}; to.kind is line (code: the line's own name for a \
                          route), number (to: E.164), worker (optional skill: the available \
                          worker waiting longest, by extension), voicemail, callback or \
                          hang_up. missed_queue: the key of the call queue a caller who \
                          reached nobody is put on. scenario: the key of the scenario an \
                          agent on duty answers with on the voice bridge (there every call \
                          in open hours is for an available agent, else the overflow step's \
                          sentence is said). Jeeta answers no call: the line asks \
                          jeeta_calls_inbound_route and carries the answer out. VALIDATION \
                          names details.field and details.reason. Returns the rules. \
                          [risk: WRITE]",
            permissions: &[Permission::CallsManage],
            schema: inbound_schema,
            run: inbound_set,
        },
        ToolDef {
            use_case: "calls.inbound_route",
            description: "Ask where a call that came in goes by the workspace's inbound rules: \
                          from (the caller's number), optional key (the key pressed) and \
                          call_ref (the line's id for the call; asking again with it replaces \
                          the earlier answer). A blocked number is hung up on; outside the \
                          hours or on a closed day the closed step answers; a known caller \
                          takes the known step; else the key's step or otherwise; a step for a \
                          worker with none available takes overflow. Returns {active, reason, \
                          say, to, worker, extension, code (the one word to act on), caller, \
                          queue_item}. The answer is recorded with the number masked, and a \
                          caller who reaches nobody is put on the missed-call queue. dry_run \
                          only asks (optional at: RFC 3339) and records nothing. [risk: WRITE]",
            permissions: &[Permission::CallsWork],
            schema: schema_for::<RouteArgs>,
            run: inbound_route,
        },
        ToolDef {
            use_case: "calls.inbound_list",
            description: "Read the calls that came in: the inbound rules, whether the \
                          workspace is open right now, and the calls the rules answered, the \
                          newest first (limit 1 to 200, 50): when, the caller (masked number, \
                          person), the key, why and where it was sent, whether somebody \
                          answered, and the missed-call queue item it left. Returns {rules, \
                          open_now, calls}. [risk: READ]",
            permissions: &[Permission::CallsWork],
            schema: schema_for::<InboundListArgs>,
            run: inbound_list,
        },
        ToolDef {
            use_case: "calls.check",
            description: "Read whether a call to a person (person_id, or phone: a number one of \
                          the workspace's people holds) would be placed now, before you place \
                          it: for each purpose, open, or the reason jeeta_calls_place would \
                          refuse with, and from, when the person may be called again. mode is \
                          who talks (human when left out, agent for your own call); a queue_item \
                          in place of the person asks for the item's own call. person_only: the \
                          line is a person's own phone, theirs to dial. Nobody is \
                          rung and nothing is written. Returns {person_id, purposes: \
                          [{purpose, open, reason, from}]}. [risk: READ]",
            permissions: &[Permission::CallsWork],
            schema: check_schema,
            run: check,
        },
        ToolDef {
            use_case: "calls.place",
            description: "Place a phone call to a person (person_id, or phone: a number one of \
                          the workspace's people holds) for a purpose: commercial (needs consent \
                          on the phone channel; a business's own line may rest on the call \
                          policy's business_lines where its country allows, a refusal always \
                          refusing), service (needs an existing \
                          relationship: a won journey, or an appointment or quote in the last \
                          180 days, or an open appointment) or callback (needs an inbound call \
                          in the last 7 days). mode human rings the rep first, on their \
                          PBX extension or their own phone number (rep_extension, digits), then the person, through the workspace's \
                          verified NetGSM PBX. mode agent: you talk to the person yourself \
                          through the workspace's voice bridge, with a plan written before you \
                          dial: opening (played right after the workspace's own opening and the \
                          transcript notice of the call policy, which already disclose the \
                          assistant, so yours only needs to greet the person, for example by \
                          asking whether you speak with them; the whole spoken opening must \
                          contain the policy's disclosure_sentence), goal (never played), \
                          holding (1 to 5 phrases played while you think when the bridge's own \
                          fillers did not cover it), fallback (0 to 3 lines played when you \
                          stay silent), closing (optional; played before the call is hung up; \
                          left out, the call policy's closing plays, the one \
                          jeeta_calls_policy_get shows), max_duration_s (1 to 900), language \
                          (one of the call policy's languages, tr when left out), hotwords (at most 19 names or product words the speech \
                          recognition should expect; the workspace's name is added); every \
                          sentence at most 600 characters. One live agent call per \
                          connection. jeeta_calls_check says beforehand whether the person can \
                          be called now. Then loop jeeta_calls_listen and jeeta_calls_say. Every \
                          gate is checked again right before dialing: a refusal is CONFLICT \
                          with details.reason one of workspace_inactive, strategy_required (the \
                          knowledge gate: the knowledge base has no card yet), \
                          bridge_offline, bridge_busy, person_erased, person_merged, \
                          no_phone_identity, suppressed, journey_lost, consent_missing, \
                          no_relationship, no_recent_inbound, outside_work_hours, \
                          daily_ops_cap, budget_exhausted, disclosure_missing, \
                          outside_callee_hours (outside the policy's calling hours where the \
                          person is), attempt_limit and attempt_gap (the person was called as \
                          often, or as recently, as the policy allows; a callback is exempt from \
                          these three), language_not_enabled. On a line that asks for a \
                          person's approval your call is returned with state planned and is \
                          not dialled until a person approves it (jeeta_panel_do, step calls.approve): read it again with \
                          jeeta_calls_get, and listen once it is dialing. scenario names one \
                          of the workspace's scenarios (jeeta_calls_policy_get, desk): the \
                          call keeps its key, version and fields, and in mode agent you may \
                          then leave plan out (the scenario's opening, goal, closing and \
                          language make it); VALIDATION details.reason unknown_scenario, \
                          scenario_retired or scenario_purpose. Returns {call, \
                          turns}; the number is masked. After the call, record its outcome \
                          with jeeta_calls_end. [risk: SPEND]",
            permissions: &[Permission::CallsWork],
            schema: place_schema,
            run: place,
        },
        ToolDef {
            use_case: "calls.listen",
            description: "Wait for what happens on your call: answers as soon as there are \
                          turns after after_seq (the person's words, a sentence played, a \
                          holding phrase, caller_silence, the hangup), or the call ended; \
                          otherwise after wait_s seconds (at most 25) with timed_out true, and \
                          you listen again with the same after_seq. Returns {call_id, state, \
                          events: [{seq, at, kind, text, meta}], timed_out}; pass the last \
                          event's seq as after_seq next time. After the person speaks, reply \
                          with jeeta_calls_say within 10 seconds: the bridge acknowledges and \
                          fills a wait on its own; after 4 s the caller hears a holding phrase \
                          if the bridge did not, after 20 s a fallback line from your plan, and \
                          the call ends by script once the fallback lines are spent. \
                          jeeta_calls_say with wait_reply_s returns the reply itself. \
                          [risk: READ]",
            permissions: &[Permission::CallsWork],
            schema: listen_schema,
            run: listen,
        },
        ToolDef {
            use_case: "calls.say",
            description: "Say one short sentence (text, at most 600 characters) to the person \
                          on your live call; the voice bridge speaks it as you wrote it. It \
                          returns as soon as the sentence is queued, so send the next sentence \
                          right away: the first one plays while you write the next. \
                          wait_reply_s (0 to 25): after queuing, wait for the person's reply \
                          (their words, a key, caller_silence or the hangup) and return \
                          {events, timed_out} as jeeta_calls_listen would, which saves you one \
                          listen per turn. expect_reply (default true): false when you will \
                          speak again before the person answers. allow_barge_in (default \
                          true): the person may cut it by speaking (the turn then records \
                          interrupted_at_char, the characters heard). Reply within 10 seconds \
                          of the person's words: the bridge acknowledges and fills a wait on \
                          its own; after 4 s the caller hears a holding phrase if the bridge \
                          did not, after 20 s a fallback line from your plan, and the call ends \
                          by script. CONFLICT not_live once the call ended. Returns {call_id, \
                          seq, state}, and events and timed_out with wait_reply_s. \
                          [risk: WRITE]",
            permissions: &[Permission::CallsWork],
            schema: say_schema,
            run: say,
        },
        ToolDef {
            use_case: "calls.transfer",
            description: "Hand the person on your live call over to a rep: to_extension (the \
                          rep's PBX extension; the policy's handoff_extension when left out), \
                          or to_me: true for the extension on your own worker record (a \
                          supervisor takes the call over). Your part of the call ends at once \
                          (transferred); the line goes on with the rep. A rep's call is handed \
                          over by the PBX (somebody else's needs calls.manage; CONFLICT \
                          line_refused when it will not). Returns {call, turns}. [risk: WRITE]",
            permissions: &[Permission::CallsWork],
            schema: transfer_schema,
            run: transfer,
        },
        ToolDef {
            use_case: "calls.consult",
            description: "Bring a rep onto your live call: to_extension (the rep's PBX \
                          extension; the policy's handoff_extension when left out). The person \
                          waits with music while the rep's phone rings; once the log shows \
                          consult_answered you talk with the rep alone (calls.say reaches the \
                          rep, calls.listen hears them). Then jeeta_calls_join brings the \
                          person back (the three of you talk), jeeta_calls_transfer leaves the \
                          person with the rep, or end: true here sends the rep away. A rep who \
                          does not answer or hangs up ends it (consult_ended) and the person \
                          is back with you. CONFLICT consulting, on_hold, line_cannot. Returns \
                          {call, turns}. [risk: WRITE]",
            permissions: &[Permission::CallsWork],
            schema: consult_schema,
            run: consult,
        },
        ToolDef {
            use_case: "calls.join",
            description: "Bring the person back onto your live call while the rep you \
                          consulted stays: the three of you talk. CONFLICT no_consult without \
                          a rep on the call, rep_not_answered before the rep answered. Returns \
                          {call, turns}. [risk: WRITE]",
            permissions: &[Permission::CallsWork],
            schema: call_only_schema,
            run: join,
        },
        ToolDef {
            use_case: "calls.keys",
            description: "Press keys on your live call as on a phone's keypad: keys, 1 to 32 of \
                          0 to 9, * and #. For a menu that answered instead of a person. The \
                          log says that keys were pressed (keys_pressed), never which. \
                          CONFLICT not_live, line_cannot. Returns {call, turns}. [risk: WRITE]",
            permissions: &[Permission::CallsWork],
            schema: keys_schema,
            run: keys,
        },
        ToolDef {
            use_case: "calls.monitor",
            description: "Let a supervisor hear an agent's live call on their own phone: \
                          to_extension (their PBX extension; the one on your own worker record \
                          when left out) rings, and once answered they hear both sides while \
                          nobody hears them. end: true stops it, and so does the call's end. \
                          CONFLICT already_monitored, line_cannot (the line cannot do it), \
                          not_agent_call (a rep's call), not_live. Returns {call, turns}; \
                          call.incall.monitor shows whether they listen. [risk: WRITE]",
            permissions: &[Permission::CallsManage],
            schema: consult_schema,
            run: monitor,
        },
        ToolDef {
            use_case: "calls.whisper",
            description: "Give the agent on a live call a note (1 to 600 characters) that the \
                          caller never hears: it appears in the call's log as the event \
                          whisper and wakes the agent's jeeta_calls_listen at once. Whoever \
                          holds the call follows it without reading it out. CONFLICT \
                          not_agent_call (a rep's call), not_live. Returns {call, turns}. \
                          [risk: WRITE]",
            permissions: &[Permission::CallsManage],
            schema: whisper_schema,
            run: whisper,
        },
        ToolDef {
            use_case: "calls.recording",
            description: "Where to listen to a call's stored recording: a file address good \
                          for 15 minutes, with its type, size, when it was recorded and until \
                          when it is kept (the call policy's recording_days). Every listen is \
                          written to the ledger. NOT_FOUND when the call has no stored \
                          recording: its line did not record, did not hand the file over, the \
                          retention ended or the person was erased. Returns {call_id, url, \
                          url_expires_at, mime, size_bytes, recorded_at, kept_until}. \
                          [risk: READ]",
            permissions: &[Permission::CallsManage],
            schema: call_only_schema,
            run: recording,
        },
        ToolDef {
            use_case: "calls.recording_delete",
            description: "Delete a call's stored recording before its retention ends. It \
                          cannot be brought back. Returns {deleted} (false when the call had \
                          none). [risk: WRITE]",
            permissions: &[Permission::CallsManage],
            schema: call_only_schema,
            run: recording_delete,
        },
        ToolDef {
            use_case: "calls.review",
            description: "Judge a finished call against the workspace's quality card, or judge \
                          it again. Read its turns first (jeeta_calls_get). marks holds one \
                          mark for every point of the card by its key: met, partly, missed or \
                          not_applicable; note is the coaching for whoever held the call and \
                          is required when a point was missed. The score (0 to 100) is counted \
                          by Jeeta. The worker gets the note with their next item \
                          (jeeta_calls_next, coaching). CONFLICT details.reason: \
                          call_not_ended, not_answered, person_erased, own_call (nobody \
                          reviews a call they held). VALIDATION details.reason: no_scorecard, \
                          unmarked, unknown_criterion, nothing_marked, note_required. Returns \
                          {call, turns}. [risk: WRITE]",
            permissions: &[Permission::CallsManage],
            schema: review_schema,
            run: review,
        },
        ToolDef {
            use_case: "calls.hold",
            description: "Put the person on your live call on hold (on: true) or take them off \
                          it (on: false). On hold they hear the line's music, nothing they say \
                          is heard, and calls.say is refused (CONFLICT on_hold). CONFLICT \
                          line_cannot when the call's line cannot hold. Returns {call, turns}. \
                          [risk: WRITE]",
            permissions: &[Permission::CallsWork],
            schema: switch_schema,
            run: hold,
        },
        ToolDef {
            use_case: "calls.record",
            description: "Pause (on: false) or resume (on: true) the recording of your live \
                          call: pause it before the person says a card number or a password, \
                          what is said meanwhile is not kept. CONFLICT not_recorded on a call \
                          that is not recorded, line_cannot when the line cannot. Returns \
                          {call, turns}. [risk: WRITE]",
            permissions: &[Permission::CallsWork],
            schema: switch_schema,
            run: record,
        },
        ToolDef {
            use_case: "calls.csat",
            description: "The person's rating of a call, 1 (worst) to 5 (best). ask: true plays \
                          the call policy's csat_question on your live call and the next key \
                          from 1 to 5 they press is the score (CONFLICT no_csat_question \
                          without one). Or score records a rating given another way on any \
                          call, a rep's and an ended one included: by said (in words, the \
                          default) or form (a message or a form after the call), with an \
                          optional comment. Give ask or score, not both. Returns {call, \
                          turns}; the rating is call.incall.csat. [risk: WRITE]",
            permissions: &[Permission::CallsWork],
            schema: csat_schema,
            run: csat,
        },
        ToolDef {
            use_case: "calls.transcript_set",
            description: "Write the transcript of a rep's ended call, by whoever transcribed \
                          its recording: lines in the order said, each {who: rep or caller, \
                          text, at_s?: seconds into the call}, 1 to 500 lines of at most 2000 \
                          characters. CONFLICT agent_call for an agent's call (its log is \
                          written as it is spoken), not_ended, already_transcribed. Returns \
                          {call, turns}. [risk: WRITE]",
            permissions: &[Permission::CallsWork],
            schema: transcript_schema,
            run: transcript_set,
        },
        ToolDef {
            use_case: "calls.get",
            description: "Read one call: its session (state, purpose, mode, times, end cause, \
                          outcome, duration, cost, recording) and its turns. The number is \
                          masked. [risk: READ]",
            permissions: &[Permission::CallsWork],
            schema: schema_for::<CallArgs>,
            run: get,
        },
        ToolDef {
            use_case: "calls.list",
            description: "List the workspace's calls, newest first, optionally only a person's \
                          (person_id), in a state, of a direction (inbound, outbound) or since \
                          a time; limit 1 to 200 (50); before (the call_id of the last one you \
                          read) answers the older ones after it. Numbers are masked. Returns \
                          {calls: [...]}. [risk: READ]",
            permissions: &[Permission::CallsWork],
            schema: schema_for::<ListArgs>,
            run: list,
        },
        ToolDef {
            use_case: "calls.end",
            description: "Record how a call went: outcome connected, no_answer, voicemail, \
                          refused_by_customer (the person asked not to be called: their phone \
                          is suppressed at once and no later call to them is placed), \
                          appointment, callback_requested or other; or result, the key of one \
                          of the workspace's own outcomes (owed once the workspace has a list; \
                          outcome is then its base and may be left out). topic is one of the \
                          workspace's topics. fields are the values the call's scenario asks \
                          for, by field key: a call that reached the person owes the required \
                          ones. A refusal is VALIDATION with details.field and details.reason \
                          (result_required, unknown_result, result_not_in_scenario, \
                          outcome_mismatch, outcome_required, note_required, \
                          follow_up_required, unknown_topic, unknown_field, wrong_kind, \
                          required) and leaves the call as it was. An \
                          optional summary (at most 2000 characters, kept as a journey note) \
                          and follow_up_task {title, due_at}. A call still on the line is \
                          ended (your call hears its plan's closing first). The person's \
                          journey gets the call; with a known duration and a tariff the spend \
                          is recorded on the line's budget item. Ending twice changes nothing. \
                          Returns {call, turns}. [risk: WRITE]",
            permissions: &[Permission::CallsWork],
            schema: end_schema,
            run: end,
        },
    ]
}

/// A call.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CallArgs {
    /// The call id, from jeeta_calls_list or jeeta_calls_place.
    call_id: Uuid,
}

fn queue_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "key": key_schema(),
            "name": { "type": "string", "minLength": 1, "maxLength": 60 },
            "purpose": { "type": "string", "enum": ["service", "commercial", "callback"] },
            "scenario": { "type": ["string", "null"], "pattern": "^[a-z][a-z0-9_]{0,39}$" },
            "skill": { "type": ["string", "null"], "minLength": 1, "maxLength": 40 },
            "priority": { "type": "integer", "minimum": 0, "maximum": 9 },
            "max_attempts": { "type": "integer", "minimum": 1, "maximum": 20 },
            "retry_minutes": { "type": "integer", "minimum": 1, "maximum": 43200 },
            "active": { "type": "boolean" },
            "line": { "type": ["string", "null"], "format": "uuid" },
        },
        "required": ["key", "name", "purpose"],
        "additionalProperties": false,
    })
}

/// The schema of `jeeta_calls_queue_add`; read as [`AddInput`].
#[derive(JsonSchema)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct AddArgs {
    /// The queue's key.
    queue: String,
    /// The people to put on it.
    #[schemars(length(min = 1, max = 200))]
    person_ids: Vec<Uuid>,
    /// RFC 3339: when the items are due; now when left out.
    due_at: Option<String>,
    /// A note for whoever takes the item (at most 300 characters).
    note: Option<String>,
}

/// The schema of `jeeta_calls_queue_items`; read as [`ItemsQuery`].
#[derive(JsonSchema)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct ItemsArgs {
    /// Only this queue's items.
    queue: Option<String>,
    /// waiting, taken, done or dropped.
    #[serde(default)]
    #[schemars(schema_with = "item_state_schema")]
    state: Option<String>,
    /// 1 to 200.
    #[schemars(range(min = 1, max = 200))]
    limit: Option<u32>,
}

fn item_state_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({ "type": ["string", "null"], "enum": ["waiting", "taken", "done", "dropped", null] })
}

/// The schema of `jeeta_calls_next`; read as [`NextInput`].
#[derive(JsonSchema)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct NextArgs {
    /// Only this queue; every queue your skills fit when left out.
    queue: Option<String>,
    /// How long to wait for a call or an item, in seconds (at most 25; answers at once when
    /// left out).
    #[schemars(range(min = 0, max = 25))]
    wait_s: Option<u32>,
}

/// The schema of `jeeta_calls_item_release`; the rest is read as [`ReleaseInput`].
#[derive(JsonSchema)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct ReleaseArgs {
    /// The item's id, from jeeta_calls_next or jeeta_calls_queue_items.
    item_id: Uuid,
    #[schemars(schema_with = "release_action_schema")]
    action: String,
    /// With assign: the worker's key, from jeeta_calls_workers_list.
    worker: Option<String>,
    /// RFC 3339: when a requeued or assigned item is due; now when left out.
    due_at: Option<String>,
    /// Why (at most 300 characters).
    reason: Option<String>,
}

fn release_action_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({ "type": "string", "enum": ["requeue", "drop", "done", "assign"] })
}

/// The schema of `jeeta_calls_measures`; read as [`MeasuresQuery`].
#[derive(JsonSchema)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct MeasuresArgs {
    /// The period in local days ending now: 1 is today; 7 when left out.
    #[schemars(range(min = 1, max = 90))]
    days: Option<u16>,
}

/// The schema of `jeeta_calls_line_setup`; read as [`SetupInput`].
#[derive(JsonSchema)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct LineSetupArgs {
    /// The kind of a recipe; left out, the way is left.
    kind: Option<String>,
    #[serde(default)]
    #[schemars(schema_with = "setup_stage_schema")]
    stage: String,
}

fn setup_stage_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({ "type": "string", "enum": ["chosen", "applied"], "default": "chosen" })
}

/// The schema of `jeeta_calls_worker_set`; read as [`WorkerInput`].
#[derive(JsonSchema)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct WorkerArgs {
    /// The worker's key; your own record when left out.
    worker: Option<String>,
    #[serde(default)]
    #[schemars(schema_with = "worker_state_schema")]
    state: Option<String>,
    /// At most 20 skills of 1 to 40 characters.
    #[schemars(length(max = 20))]
    skills: Option<Vec<String>>,
    /// The PBX extension: 1 to 16 digits.
    #[schemars(pattern(r"^[0-9]{1,16}$"))]
    extension: Option<String>,
    /// The shift in the desk's time zone; an empty list is always on duty.
    #[serde(default)]
    #[schemars(schema_with = "shift_schema")]
    hours: Option<Value>,
}

fn worker_state_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({ "type": ["string", "null"], "enum": ["available", "break", "offline", null] })
}

/// The schema of `jeeta_calls_list`; read as [`ListQuery`].
#[derive(JsonSchema)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct ListArgs {
    /// Only this person's calls.
    person_id: Option<Uuid>,
    /// planned, dialing, ringing, live, holding, ending or ended.
    #[serde(default)]
    #[schemars(schema_with = "state_schema")]
    state: Option<String>,
    /// inbound or outbound.
    #[serde(default)]
    #[schemars(schema_with = "direction_schema")]
    direction: Option<String>,
    /// RFC 3339: only calls started at or after it.
    since: Option<String>,
    /// 1 to 200.
    #[schemars(range(min = 1, max = 200))]
    limit: Option<u32>,
    /// The last call of the previous page: only older ones than it.
    before: Option<Uuid>,
}

fn state_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({ "type": ["string", "null"], "enum": ["planned", "dialing", "ringing", "live", "holding", "ending", "ended", null] })
}

fn direction_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({ "type": ["string", "null"], "enum": ["inbound", "outbound", null] })
}

fn text(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

fn seconds(description: &str) -> Value {
    json!({ "type": "integer", "minimum": 1, "description": description })
}

/// One of the call policy's six lists of bridge phrases: at most 5 sentences.
fn phrase_list() -> Value {
    json!({ "type": "array", "maxItems": 5, "items": { "type": "string", "minLength": 1, "maxLength": 600 } })
}

fn policy_schema() -> Schema {
    // Built apart: the schema has more fields than one macro call expands.
    let targets = serde_json::json!({
        "type": "object",
        "description": "What jeeta_calls_measures holds a period against.",
        "properties": {
            "answer_within_s": { "type": "integer", "minimum": 1, "maximum": 600, "description": "A call that came in is answered in time inside this many seconds." },
            "service_percent": { "type": "integer", "minimum": 1, "maximum": 100, "description": "The least share answered in time." },
            "abandoned_percent": { "type": "integer", "minimum": 0, "maximum": 100, "description": "The most given up before an answer." },
            "csat": { "type": "integer", "minimum": 1, "maximum": 5, "description": "The least mean rating." },
            "quality": { "type": "integer", "minimum": 0, "maximum": 100, "description": "The least mean score of the reviewed calls." },
        },
        "additionalProperties": false,
    });
    let machine = serde_json::json!({
        "type": "object",
        "description": "What a dialled agent call does when an answering machine picks up: told when the first thing heard after the answer has `words` words or more.",
        "properties": {
            "detect": { "type": "boolean" },
            "words": { "type": "integer", "minimum": 3, "maximum": 30 },
            "then": { "type": "string", "enum": ["hang_up", "leave_message"] },
            "message": text("Left on the machine when then is leave_message."),
        },
        "additionalProperties": false,
    });
    json_schema!({
        "type": "object",
        "properties": {
            "greeting_inbound": text("Played when an agent on duty answers an inbound call (empty: the approved greeting with the workspace's name). Person-only; agents may read."),
            "voicemail_text": text("Played before a voicemail is recorded."),
            "recording_announcement": text("Played before anything is recorded."),
            "disclose_assistant": { "type": "boolean" },
            "disclosure_sentence": text("The sentence an agent-driven opening must contain (empty: the approved one with the workspace's name). Person-only; agents may read."),
            "opening_outbound": { "type": ["string", "null"], "maxLength": 600,
                "description": "Played first when an outbound agent call is answered (null: the approved opening with the workspace's name; empty: none). Person-only; agents may read." },
            "transcript_notice": { "type": ["string", "null"], "maxLength": 600,
                "description": "Played after the opening on every agent call (null: the approved notice; empty: none). Person-only; agents may read." },
            "closing": { "type": ["string", "null"], "maxLength": 600,
                "description": "Played before an agent's call is hung up when its plan brings no closing (null: the approved closing). Person-only; agents may read." },
            "phrases": {
                "type": "object",
                "description": "The phrases the voice bridge plays on its own, six lists. Person-only; agents may read.",
                "properties": {
                    "acknowledgements": phrase_list(), "fillers": phrase_list(), "long_wait": phrase_list(),
                    "not_heard": phrase_list(), "still_there": phrase_list(), "fault": phrase_list(),
                },
                "additionalProperties": false,
            },
            "holding_default": { "type": "array", "maxItems": 5, "items": { "type": "string" } },
            "max_duration_s": { "type": "integer", "minimum": 1, "maximum": 900 },
            "slow_agent_s": seconds("Agent silence before the first holding phrase."),
            "holding_again_s": seconds("Agent silence before the second holding phrase."),
            "fallback_after_s": seconds("Agent silence before the next fallback line."),
            "caller_silence_s": seconds("Caller silence before you are told."),
            "caller_silence_close_s": seconds("Caller silence before the scripted closing."),
            "handoff_extension": { "type": ["string", "null"], "pattern": "^[0-9]{1,16}$" },
            "estimated_minor_per_minute": { "type": "integer", "minimum": 0 },
            "attempt_cap": { "type": "integer", "minimum": 0, "maximum": 50 },
            "attempt_days": { "type": "integer", "minimum": 1, "maximum": 90 },
            "attempt_gap_minutes": { "type": "integer", "minimum": 0, "maximum": 10080 },
            "callee_from": { "type": "integer", "minimum": 0, "maximum": 23 },
            "callee_to": { "type": "integer", "minimum": 1, "maximum": 24 },
            "languages": { "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 20 },
            "business_lines": { "type": "boolean" },
            "desk": { "type": "object", "description": "As read; not changed by this tool." },
            "recording_days": { "type": "integer", "minimum": 1, "maximum": 730, "description": "How many days a call's stored recording is kept before it is deleted." },
            "csat_question": text("Played by jeeta_calls_csat ask: asks the person to rate the call with a key from 1 to 5 (empty: nobody is asked by key)."),
            "machine": machine,
            "targets": targets,
        },
        "additionalProperties": false,
    })
}

fn check_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "person_id": { "type": "string", "format": "uuid" },
            "phone": text("A phone number one of the workspace's people holds."),
            "mode": { "type": "string", "enum": ["human", "agent"] },
            "capability_id": { "type": "string", "format": "uuid", "description": "The phone line (mode human) or voice_bridge (mode agent) capability; the only live one when left out." },
            "queue_item": { "type": "string", "format": "uuid", "description": "The queue item the call would be for: its person and its queue's line are taken." },
        },
        "additionalProperties": false
    })
}

fn place_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "person_id": { "type": "string", "format": "uuid" },
            "phone": text("A phone number one of the workspace's people holds."),
            "journey_id": { "type": "string", "format": "uuid" },
            "purpose": { "type": "string", "enum": ["service", "commercial", "callback"] },
            "mode": { "type": "string", "enum": ["human", "agent"] },
            "rep_extension": { "type": "string", "pattern": "^[0-9]{1,16}$", "description": "Mode human: what rings first, the rep's extension (such as 101) or their own phone number (10 digits or more)." },
            "capability_id": { "type": "string", "format": "uuid", "description": "The phone line (mode human) or voice_bridge (mode agent) capability; the only live one when left out." },
            "scenario": { "type": "string", "pattern": "^[a-z][a-z0-9_]{0,39}$", "description": "The key of the workspace's scenario the call follows." },
            "queue_item": { "type": "string", "format": "uuid", "description": "The queue item this call is for, from jeeta_calls_next: the call takes the item's person (leave person_id and phone out) and its queue's scenario." },
            "plan": {
                "type": "object",
                "description": "Mode agent only: the call's script, every sentence played as written.",
                "properties": {
                    "opening": text("Played after the workspace's opening and the transcript notice."),
                    "goal": text("What the call is for; never played."),
                    "holding": { "type": "array", "minItems": 1, "maxItems": 5, "items": { "type": "string", "maxLength": 600 } },
                    "fallback": { "type": "array", "maxItems": 3, "items": { "type": "string", "maxLength": 600 } },
                    "closing": text("Optional. Played before the call is hung up; left out, the call policy's closing plays."),
                    "max_duration_s": { "type": "integer", "minimum": 1, "maximum": 900 },
                    "language": { "type": "string", "pattern": "^[a-z]{2,3}(-[A-Z]{2})?$" },
                    "disclose_assistant": { "type": "boolean" },
                    "hotwords": {
                        "type": "array",
                        "maxItems": 19,
                        "items": { "type": "string", "minLength": 1, "maxLength": 40 },
                        "description": "Names and product words from your context the speech recognition should expect on this call (at most 19; the workspace's name is added)."
                    },
                },
                "required": ["opening", "goal", "holding", "max_duration_s"],
                "additionalProperties": false,
            },
        },
        "required": ["purpose", "mode"],
        "additionalProperties": false,
    })
}

/// The arguments of `jeeta_calls_inbound_route`.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct RouteArgs {
    /// The caller's number as the line has it.
    from: String,
    /// The key the caller pressed: 0-9, * or #.
    key: Option<String>,
    /// The line's own id for the call.
    call_ref: Option<String>,
    /// Only ask: nothing is recorded and nobody is queued.
    dry_run: Option<bool>,
    /// RFC 3339; the moment to ask about (a dry run only).
    at: Option<String>,
}

/// The arguments of `jeeta_calls_inbound_list`.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct InboundListArgs {
    /// 1 to 200; 50 when left out.
    limit: Option<u32>,
}

fn inbound_schema() -> Schema {
    let target = json!({
        "type": "object",
        "properties": {
            "kind": { "type": "string", "enum": ["line", "number", "worker", "voicemail", "callback", "hang_up"] },
            "code": { "type": "string", "minLength": 1, "maxLength": 40, "description": "kind line: the line's own name for the route." },
            "to": { "type": "string", "pattern": "^\\+[1-9][0-9]{6,14}$", "description": "kind number: E.164." },
            "skill": { "type": "string", "pattern": "^[a-z][a-z0-9_]{0,39}$", "description": "kind worker: only a worker holding it." },
        },
        "required": ["kind"],
        "additionalProperties": false,
    });
    let step = json!({
        "type": "object",
        "properties": {
            "say": { "type": "string", "maxLength": 300, "description": "Read to the caller first." },
            "to": target,
        },
        "required": ["to"],
        "additionalProperties": false,
    });
    json_schema!({
        "type": "object",
        "properties": {
            "active": { "type": "boolean" },
            "tz": { "type": "string", "description": "IANA time zone, e.g. Europe/Berlin." },
            "hours": hours_schema(),
            "holidays": {
                "type": "array",
                "maxItems": 60,
                "items": {
                    "type": "object",
                    "properties": {
                        "date": { "type": "string", "format": "date" },
                        "name": { "type": "string", "maxLength": 60 },
                    },
                    "required": ["date"],
                    "additionalProperties": false,
                },
            },
            "blocked": { "type": "array", "maxItems": 500, "items": { "type": "string" } },
            "closed": step,
            "menu": {
                "type": "array",
                "maxItems": 12,
                "items": {
                    "type": "object",
                    "properties": {
                        "key": { "type": "string", "pattern": "^[0-9*#]$" },
                        "label": { "type": "string", "minLength": 1, "maxLength": 60 },
                        "step": step,
                    },
                    "required": ["key", "label", "step"],
                    "additionalProperties": false,
                },
            },
            "otherwise": step,
            "known": step,
            "overflow": step,
            "missed_queue": { "type": "string", "pattern": "^[a-z][a-z0-9_]{0,39}$" },
            "scenario": { "type": "string", "pattern": "^[a-z][a-z0-9_]{0,39}$", "description": "The scenario an agent on duty answers with." },
        },
        "additionalProperties": false,
    })
}

fn listen_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "call_id": { "type": "string", "format": "uuid" },
            "after_seq": { "type": "integer", "minimum": 0, "description": "The last event's seq you saw; every turn when left out." },
            "wait_s": { "type": "integer", "minimum": 0, "maximum": 25, "description": "How long to wait for a turn (25 when left out)." },
        },
        "required": ["call_id"],
        "additionalProperties": false,
    })
}

fn say_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "call_id": { "type": "string", "format": "uuid" },
            "text": { "type": "string", "minLength": 1, "maxLength": 600 },
            "expect_reply": { "type": "boolean" },
            "allow_barge_in": { "type": "boolean" },
            "wait_reply_s": { "type": "integer", "minimum": 0, "maximum": 25, "description": "Wait this long (at most 25 s) for the person's reply and return it as events; without it the call answers at once." },
        },
        "required": ["call_id", "text"],
        "additionalProperties": false,
    })
}

fn transfer_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "call_id": { "type": "string", "format": "uuid" },
            "to_extension": { "type": "string", "pattern": "^[0-9]{1,16}$" },
            "to_me": { "type": "boolean" },
        },
        "required": ["call_id"],
        "additionalProperties": false,
    })
}

fn consult_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "call_id": { "type": "string", "format": "uuid" },
            "to_extension": { "type": "string", "pattern": "^[0-9]{1,16}$" },
            "end": { "type": "boolean" },
        },
        "required": ["call_id"],
        "additionalProperties": false,
    })
}

/// Hours on days of the week (`jt_calls::OpenHours`).
fn hours_schema() -> Schema {
    json_schema!({
        "type": "array",
        "maxItems": 14,
        "items": {
            "type": "object",
            "properties": {
                "days": { "type": "array", "minItems": 1, "items": { "type": "integer", "minimum": 1, "maximum": 7 } },
                "from": { "type": "string", "pattern": "^[0-9]{2}:[0-9]{2}$" },
                "to": { "type": "string", "pattern": "^[0-9]{2}:[0-9]{2}$" },
            },
            "required": ["days", "from", "to"],
            "additionalProperties": false,
        },
    })
}

fn shift_schema(_: &mut SchemaGenerator) -> Schema {
    let mut schema = hours_schema();
    schema.insert("type".into(), json!(["array", "null"]));
    schema
}

fn keys_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "call_id": { "type": "string", "format": "uuid" },
            "keys": { "type": "string", "pattern": "^[0-9*#]{1,32}$" },
        },
        "required": ["call_id", "keys"],
        "additionalProperties": false,
    })
}

fn whisper_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "call_id": { "type": "string", "format": "uuid" },
            "text": { "type": "string", "minLength": 1, "maxLength": 600 },
        },
        "required": ["call_id", "text"],
        "additionalProperties": false,
    })
}

fn call_only_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "call_id": { "type": "string", "format": "uuid" },
        },
        "required": ["call_id"],
        "additionalProperties": false,
    })
}

fn switch_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "call_id": { "type": "string", "format": "uuid" },
            "on": { "type": "boolean" },
        },
        "required": ["call_id", "on"],
        "additionalProperties": false,
    })
}

fn csat_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "call_id": { "type": "string", "format": "uuid" },
            "ask": { "type": "boolean" },
            "score": { "type": "integer", "minimum": 1, "maximum": 5 },
            "by": { "type": "string", "enum": ["key", "said", "form"] },
            "comment": { "type": "string", "maxLength": 500 },
        },
        "required": ["call_id"],
        "additionalProperties": false,
    })
}

fn transcript_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "call_id": { "type": "string", "format": "uuid" },
            "lines": {
                "type": "array",
                "minItems": 1,
                "maxItems": 500,
                "items": {
                    "type": "object",
                    "properties": {
                        "who": { "type": "string", "enum": ["rep", "caller"] },
                        "text": { "type": "string", "minLength": 1, "maxLength": 2000 },
                        "at_s": { "type": "integer", "minimum": 0 },
                    },
                    "required": ["who", "text"],
                    "additionalProperties": false,
                },
            },
        },
        "required": ["call_id", "lines"],
        "additionalProperties": false,
    })
}

fn end_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "call_id": { "type": "string", "format": "uuid" },
            "outcome": { "type": "string", "enum": ["connected", "no_answer", "voicemail", "refused_by_customer", "appointment", "callback_requested", "other"] },
            "result": { "type": "string", "pattern": "^[a-z][a-z0-9_]{0,39}$", "description": "The key of one of the workspace's own outcomes." },
            "topic": { "type": "string", "description": "One of the workspace's call topics." },
            "fields": { "type": "object", "description": "The values the call's scenario asks for, by field key.", "additionalProperties": { "type": ["string", "number", "boolean", "null"] } },
            "summary": { "type": "string", "maxLength": 2000 },
            "follow_up_task": {
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "due_at": { "type": "string", "format": "date-time" },
                },
                "required": ["title", "due_at"],
                "additionalProperties": false,
            },
        },
        "required": ["call_id"],
        "additionalProperties": false,
    })
}

fn key_schema() -> Value {
    json!({ "type": "string", "pattern": "^[a-z][a-z0-9_]{0,39}$" })
}

fn outcomes_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "outcomes": {
                "type": "array",
                "maxItems": 30,
                "items": {
                    "type": "object",
                    "properties": {
                        "key": key_schema(),
                        "label": { "type": "string", "minLength": 1, "maxLength": 60 },
                        "base": { "type": "string", "enum": ["connected", "no_answer", "voicemail", "refused_by_customer", "appointment", "callback_requested", "other"] },
                        "note_required": { "type": "boolean" },
                        "follow_up_required": { "type": "boolean" },
                    },
                    "required": ["key", "label", "base"],
                    "additionalProperties": false,
                },
            },
            "topics": { "type": "array", "maxItems": 50, "items": { "type": "string", "minLength": 1, "maxLength": 60 } },
        },
        "additionalProperties": false,
    })
}

fn scorecard_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "criteria": {
                "type": "array",
                "maxItems": 20,
                "items": {
                    "type": "object",
                    "properties": {
                        "key": key_schema(),
                        "label": { "type": "string", "minLength": 1, "maxLength": 120 },
                        "weight": { "type": "integer", "minimum": 1, "maximum": 100 },
                        "critical": { "type": "boolean" },
                    },
                    "required": ["key", "label", "weight"],
                    "additionalProperties": false,
                },
            },
        },
        "required": ["criteria"],
        "additionalProperties": false,
    })
}

fn review_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "call_id": { "type": "string", "format": "uuid" },
            "marks": {
                "type": "object",
                "description": "A mark for every point of the card, by its key.",
                "additionalProperties": { "type": "string", "enum": ["met", "partly", "missed", "not_applicable"] },
            },
            "note": { "type": "string", "maxLength": 2000 },
        },
        "required": ["call_id", "marks"],
        "additionalProperties": false,
    })
}

fn scenario_schema() -> Schema {
    json_schema!({
        "type": "object",
        "properties": {
            "key": key_schema(),
            "name": { "type": "string", "minLength": 1, "maxLength": 60 },
            "purpose": { "type": ["string", "null"], "enum": ["service", "commercial", "callback", null] },
            "language": { "type": "string", "pattern": "^[a-z]{2,3}(-[A-Z]{2})?$" },
            "opening": { "type": "string", "maxLength": 300 },
            "goal": { "type": "string", "minLength": 1, "maxLength": 300 },
            "guide": { "type": "array", "maxItems": 12, "items": { "type": "string", "minLength": 1, "maxLength": 300 } },
            "closing": { "type": "string", "maxLength": 300 },
            "fields": {
                "type": "array",
                "maxItems": 20,
                "items": {
                    "type": "object",
                    "properties": {
                        "key": key_schema(),
                        "label": { "type": "string", "minLength": 1, "maxLength": 60 },
                        "kind": { "type": "string", "enum": ["text", "number", "yes_no", "choice", "date"] },
                        "options": { "type": "array", "maxItems": 12, "items": { "type": "string", "minLength": 1, "maxLength": 60 } },
                        "required": { "type": "boolean" },
                    },
                    "required": ["key", "label", "kind"],
                    "additionalProperties": false,
                },
            },
            "outcomes": { "type": "array", "items": key_schema() },
            "active": { "type": "boolean" },
            "version": { "type": "integer", "description": "Ignored: Jeeta keeps the version." },
        },
        "required": ["key", "name", "language", "goal"],
        "additionalProperties": false,
    })
}

/// `raw` without its `call_id`, which names the call; the call id.
fn split_call(mut raw: Value) -> Result<(CallId, Value), jt_app::error::AppError> {
    let id = raw
        .as_object_mut()
        .and_then(|o| o.remove("call_id"))
        .unwrap_or(Value::Null);
    let id: Uuid = args(id)?;
    Ok((CallId(id), raw))
}

fn policy_get<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(raw)?;
        to_json(&calls::policy_get(deps, ctx).await?)
    })
}

fn policy_set<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let input: PolicyInput = args(raw)?;
        to_json(&calls::policy_set(deps, ctx, input).await?)
    })
}

fn outcomes_set<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let input: OutcomesInput = args(raw)?;
        to_json(&calls::outcomes_set(deps, ctx, input).await?)
    })
}

fn scenario_set<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let input: Scenario = args(raw)?;
        to_json(&calls::scenario_set(deps, ctx, input).await?)
    })
}

fn scorecard_set<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let input: jt_app::usecases::calls::review::ScorecardInput = args(raw)?;
        to_json(&jt_app::usecases::calls::review::scorecard_set(deps, ctx, input).await?)
    })
}

fn queue_set<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let input: Queue = args(raw)?;
        to_json(&queues::queue_set(deps, ctx, input).await?)
    })
}

fn queue_add<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let input: AddInput = args(raw)?;
        to_json(&queues::queue_add(deps, ctx, input).await?)
    })
}

fn queue_items<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let query: ItemsQuery = args(raw)?;
        to_json(&queues::queue_items(deps, ctx, query).await?)
    })
}

fn next<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let input: NextInput = args(raw)?;
        to_json(&queues::next(deps, ctx, input).await?)
    })
}

fn item_release<'a>(deps: &'a Deps, ctx: &'a Ctx, mut raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let id = raw
            .as_object_mut()
            .and_then(|o| o.remove("item_id"))
            .unwrap_or(Value::Null);
        let id: Uuid = args(id)?;
        let input: ReleaseInput = args(raw)?;
        to_json(&queues::item_release(deps, ctx, QueueItemId(id), input).await?)
    })
}

fn worker_set<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let input: WorkerInput = args(raw)?;
        to_json(&queues::worker_set(deps, ctx, input).await?)
    })
}

fn workers_list<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(raw)?;
        listed("workers", &queues::workers_list(deps, ctx).await?)
    })
}

fn line_get<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(raw)?;
        to_json(&phone_line::get(deps, ctx).await?)
    })
}

fn line_setup<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let input: SetupInput = args(raw)?;
        to_json(&phone_line::setup(deps, ctx, input).await?)
    })
}

fn board<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let NoArgs {} = args(raw)?;
        to_json(&boards::board(deps, ctx).await?)
    })
}

fn measures<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let query: MeasuresQuery = args(raw)?;
        to_json(&boards::measures(deps, ctx, query).await?)
    })
}

fn inbound_set<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let input: Inbound = args(raw)?;
        to_json(&inbound_calls::inbound_set(deps, ctx, input).await?)
    })
}

fn inbound_route<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let input: RouteInput = args(raw)?;
        to_json(&inbound_calls::inbound_route(deps, ctx, input).await?)
    })
}

fn inbound_list<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let input: ListInput = args(raw)?;
        to_json(&inbound_calls::inbound_list(deps, ctx, input).await?)
    })
}

fn check<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let input: CheckInput = args(raw)?;
        to_json(&calls::check(deps, ctx, input).await?)
    })
}

fn place<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let input: PlaceInput = args(raw)?;
        to_json(&calls::place(deps, ctx, input).await?)
    })
}

fn get<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let CallArgs { call_id } = args(raw)?;
        to_json(&calls::get(deps, ctx, CallId(call_id)).await?)
    })
}

fn list<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let query: ListQuery = args(raw)?;
        listed("calls", &calls::list(deps, ctx, query).await?)
    })
}

fn listen<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = split_call(raw)?;
        let query: ListenQuery = args(rest)?;
        to_json(&listen::listen(deps, ctx, id, query).await?)
    })
}

fn say<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = split_call(raw)?;
        let input: SayInput = args(rest)?;
        to_json(&say::say(deps, ctx, id, input).await?)
    })
}

fn transfer<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = split_call(raw)?;
        let input: TransferInput = args(rest)?;
        to_json(&say::transfer(deps, ctx, id, input).await?)
    })
}

fn consult<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = split_call(raw)?;
        let input: incall::ConsultInput = args(rest)?;
        to_json(&incall::consult(deps, ctx, id, input).await?)
    })
}

fn keys<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = split_call(raw)?;
        let input: incall::KeysInput = args(rest)?;
        to_json(&incall::keys(deps, ctx, id, input).await?)
    })
}

fn monitor<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = split_call(raw)?;
        let input: incall::MonitorInput = args(rest)?;
        to_json(&incall::monitor(deps, ctx, id, input).await?)
    })
}

fn whisper<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = split_call(raw)?;
        let input: incall::WhisperInput = args(rest)?;
        to_json(&incall::whisper(deps, ctx, id, input).await?)
    })
}

fn join<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = split_call(raw)?;
        let _: NoArgs = args(rest)?;
        to_json(&incall::join(deps, ctx, id).await?)
    })
}

fn recording<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = split_call(raw)?;
        let _: NoArgs = args(rest)?;
        to_json(&jt_app::usecases::calls::recording::get(deps, ctx, id).await?)
    })
}

fn recording_delete<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = split_call(raw)?;
        let _: NoArgs = args(rest)?;
        to_json(&jt_app::usecases::calls::recording::delete(deps, ctx, id).await?)
    })
}

fn hold<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = split_call(raw)?;
        let input: incall::SwitchInput = args(rest)?;
        to_json(&incall::hold(deps, ctx, id, input).await?)
    })
}

fn record<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = split_call(raw)?;
        let input: incall::SwitchInput = args(rest)?;
        to_json(&incall::record(deps, ctx, id, input).await?)
    })
}

fn review<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = split_call(raw)?;
        let input: jt_app::usecases::calls::review::ReviewInput = args(rest)?;
        to_json(&jt_app::usecases::calls::review::review(deps, ctx, id, input).await?)
    })
}

fn csat<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = split_call(raw)?;
        let input: incall::CsatInput = args(rest)?;
        to_json(&incall::csat(deps, ctx, id, input).await?)
    })
}

fn transcript_set<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = split_call(raw)?;
        let input: incall::TranscriptInput = args(rest)?;
        to_json(&incall::transcript_set(deps, ctx, id, input).await?)
    })
}

fn end<'a>(deps: &'a Deps, ctx: &'a Ctx, raw: Value) -> ToolFuture<'a> {
    Box::pin(async move {
        let (id, rest) = split_call(raw)?;
        let input: EndInput = args(rest)?;
        to_json(&calls::end(deps, ctx, id, input).await?)
    })
}
