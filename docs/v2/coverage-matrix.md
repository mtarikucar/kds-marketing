# Jeeta v2 — spec coverage matrix

Spec: `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (read in full). Plans: the sixteen files in `S/plans/` (01a, 01b, 01c, 02–14), plus the roadmap `…-00-roadmap.md` where it records a gate. Evidence: the writers' coverage lists and the reviewers' open defects (`COVERAGE-LISTS.md`), the task titles (`TASK-TITLES.md`), `PLAN-BRIEFS.md`, and greps of the plans where a list was vague or silent.

Status: **covered**: a task builds and tests it. **partial**: a task exists, but part of the rule is missing or a reviewer's open defect leaves it unmet. **missing**: no task owns it. **deferred**: the spec itself defers it (§16, T20, R15, a conditional), and a plan records the deferral.

Notation: `07 T9` = plan 07, Task 9. "contracts" = `docs/v2/contracts.md`, which plan 01a extracts into `@jeeta/contracts`.

---

## §1–§2 Owner's request and decisions

| Ref | Requirement | Owner (plan · task) | Status |
|---|---|---|---|
| §2.1(a) | Phone is the channel: WA/IG read and answered from the apps, no Meta API | 11 (core), 12, 13 | covered |
| §2.1(b) | Probe accounts prove the loop 24/7 | 03 T11/T17 (framework), 09 T5 (e-mail), 12 T16–17, 13 T11–12 | covered |
| §2.2 | All services + USB phone on one always-on Linux machine | 01b T17, 05 T19, 10 T19 | covered |
| §2.3 | Server AI answers by itself; a human can take over at any time | 07 T9, 08 T11, 09 T11 | covered |
| §2.4 | v1 fully separate (own DBs, users); v1 untouched | every plan's verification task (01a T12 … 14 T26); roadmap rule 1 | covered |

## §3 Success criteria

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| B1 | AI reply in the same thread (`In-Reply-To`, `References`) | 06 T2/T7/T14, 09 T19 | covered |
| B1 | One-click takeover; no AI send afterwards (deciding, queued, retry wait) | 07 T9/T17 (3 races × 100), 09 T19 (compose, 3 races × 100) | covered |
| B2 | Service dead / local TCP port closed: red ≤ 6 s monitor, ≤ 8 s console | 03 T4/T14/T22, 04 T23 (auth SIGKILL → red ≤ 8 s) | covered |
| B2 | USB/adb loss: ≤ 3 s monitor, ≤ 6 s console | 05 T9/T12/T15, owner check 05 runbook §8 | covered |
| B2 | IMAP lost (incl. half-open): ≤ 45 s | 06 T16 (NOOP 30 s/10 s, single-sample down), 09 T20 owner check 4 | covered |
| B2 | SMTP unreachable: ≤ 2.5 min | 06 T14/T17 (EHLO+STARTTLS 60 s, K2 2 bad) | covered |
| B2 | App session closed: seconds via notification, else ≤ 35 min | 11 T29 (framework), 12 T10 (IG), 13 T7/T10 (WA) | **partial** — WhatsApp: plan 13 records no logged-out notice text and no LOGIN screen rule, so detection rests on the probe (≥ 2 failed 30-min runs) |
| B2 | E2E loop broken: 2 consecutive failed probe runs | 03 T3/T11 (K3 2 bad) | covered |
| B2 | P1 alarm ≤ 60 s after red | 03 T7/T14/T15 (memory-first, Telegram at once) | covered |
| B3 | E-mail probe proves the loop every 20/60 min; last-success age and hop durations visible | 03 T11/T18, 09 T5/T6, 04 T21 (board) | covered |
| B4 | IG/WA inbound detected, median ≤ 5 s | 11 T23, 12 T24 (runbook check 1), 13 T22 | covered |
| B4 | Reply from the app with screen evidence | 11 T21/T34 | covered |
| B4 | Never twice, never to the wrong person | 11 T21/T22/T40, 12 T24, 13 T21 (canary: zero wrong sends) | covered |
| B5 | Every inbound turn > 5 min: answered / `noReplyReason` / `pendingReason`; waiting bounded by the max reply delay (4 h e-mail, 1 h IM), then handed to a human | 07 T5–T8/T10/T14 (counter), 08 T4/T11/T12 (`HANDOFF{LLM_UNAVAILABLE}`, `AGENT_BACKLOG`), 03 T5 (`monitor.b5-*`) | covered |
| B6 | Machine/power/internet lost → external heartbeat alarm in 2 min | 03 T9/T17/T21 (dead-man), 14 T17/T25 | covered |
| B7 | 72 h soak with no manual intervention | 14 T16/T25 | covered |
| B8 | No v1 file changes; v1 CI and deploy unaffected | 01c T15 (separate workflow, path filter, tag trap), every verification task | covered |

## §4.2 Technical decisions T1–T20

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| T1 | TS strict, Node 24, NestJS 11 only at the edge, Jest, exact pins | 01a T1, 01c T11 (core imports) | covered |
| T2 | `v2/` pnpm workspace, own lock file, strict catalog | 01a T1 | covered |
| T3 | NATS JetStream | 01b T1/T9/T13 | covered |
| T4 | One PG16 instance, DB + role per service, Prisma 7 pinned | 01b T12, 01a T1 | covered |
| T5 | EdDSA JWT 10 min + rotating opaque refresh, both httpOnly cookies, JWKS in KV | 02 T5/T13/T16, 04 T3/T12 | covered |
| T6 | Per-service nkey + subject permissions; only gateway asserts operator identity | 01a T6, 01b T13, 04 | covered |
| T7 | Appium 3 + UiAutomator2 + WebdriverIO; raw adb + ADBKeyboard fallback | 11 T15/T16/T20 | covered |
| T8 | 1/s notification dump + screen reconciliation + observation ledger | 11 T6/T18/T23/T25 | covered |
| T9 | Probe apps: WA Business + WA; Instagram + Instagram Lite | 12 T9, 13 T9, 05 T28 / 12 T26 (work-profile contingency) | covered |
| T10 | Password SMTP + IMAP mailboxes | 06 T10/T14/T15 | covered |
| T11 | Compose for infra/stateless; phone stack as host systemd; monitor has no Docker socket/phone | 01b T17, 05 T19, 10 T2 (resolved-compose check) | covered |
| T12 | Monitor owns state; `/metrics` per service; no Prometheus/Grafana | 01b T11, 03 | covered |
| T13 | Telegram → ntfy → independent e-mail; healthchecks.io dead-man | 03 T7/T9/T15/T21 | covered |
| T14 | Separate workflow; `jeeta2-*` tags; signed, digest-pinned images | 01c T15, 10 T1/T9/T20 | covered |
| T15 | Anthropic API; model id from config; one tool at launch | 08 T1/T3/T10 | covered |
| T16 | Console: separate package, copied v1 design system, Turkish only | 04 T17 | covered |
| T17 | Cloudflare Tunnel + Access; Tailscale for admin | 04 T12/T16, 10 T6/T22 | covered |
| T18 | Secrets only as files on the machine, never in the repo; per-service secret-box keys; offline-recipient bundle | 10 T3/T10/T16, 01b T11 (`readSecretFile` 0400) | covered |
| T19 | Hourly cluster-consistent `pg_basebackup` + daily dump; restic; monthly restore drill | 10 T4/T10/T11/T19 | covered |
| T20 | No external e-mail reply at launch; e-mail takeover via console | 09 T11 (console text "E-postada işletmenin kendi posta istemcisinden yazdığı yanıtı v2 görmez…"), roadmap "Deliberately not planned"; runbook 14 T20 | deferred (recorded) |

## §5 Architecture overview

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §5.1 | Seven services (auth, mail, conversation, agent, phone, monitor, gateway), DB per stateful service | 02, 06, 07, 08, 05/11, 03, 04 | covered |
| §5.2 | Repository layout `v2/{libs,services,console,deploy,tools/arch,docs}`, `docs/v2/` | 01a T1, 01b, 01c T11, 04 T17, 10 | covered |
| §5.2 | v1 directories and workflows unchanged | verification tasks of every plan | covered |
| §5.3 | Compose bridge network; ports published only on `127.0.0.1` | 01b T2/T17, 10 T2 | covered |
| §5.3 | adb/Appium/phone on host loopback; containers cannot reach host loopback | 05 T19/T20 (firewall by user), 10 T2/T6 | covered |
| §5.3 | Ports 5037/4723/4130 reported by phone heartbeat; board says "telefon servisi düştü — adb/Appium durumu bilinmiyor" | 05 T15, 04 T21 (`PHONE_SERVICE_DOWN` sentence) | covered |
| §5.3 | Port table as data in contracts; monitor port checks generated from it | 01a T5/T6, 03 T22 | covered |
| §5.3 | Postgres host port 5440 | 01b T2/T17 | covered |

## §6 Common rules

### §6.1 Hexagonal layout

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §6.1 | Directory layout `domain / application/{ports,use-cases} / adapters/{inbound,outbound} / composition`; prisma migrations with `down.sql` | 01b T14–T16 (template), each service plan's first task | covered |
| §6.1 rule | Core imports only own code, kernel, contracts, port-only packages; no Nest/Prisma/NATS/nodemailer/… | 01a T11, 01c T11 (rule 1) | covered |
| §6.1 rule | No `Date.now()`/`new Date()`/`setTimeout`/`process.env` in core; Clock/IdGenerator/Sleeper ports | 01a T11, 01c T11 (rule 2) | covered |
| §6.1 rule | Port = TS interface in `application/ports/`; binding only in `composition/` | 01b T18 (template) only | **partial** — no repository-wide detector (01c open defect) |
| §6.1 rule | No cross-service imports; no v1 imports; v1 code copied | 01a T1, 01c T11 (rules 3, 4) | covered |
| §6.1 rule | `process.env` read only in `composition/config.ts`, validated once with zod | 02 T19, 03 T2, 07 T16 (service-level tests); 01c none | **partial** — no repository-wide detector; plans 04, 05, 06, 08, 09, 11 have no check (01c open defect) |
| §6.1 rule | TS strict, test files type-checked | 01a T1 | covered |
| §6.1 | "Every rule is checked automatically (§13.2)" | 01c T11–T14 | partial (see the two rows above) |

### §6.2 Shared libraries

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §6.2 | `@jeeta/kernel` (Result, DomainError, Clock wall/monotonic, IdGenerator, Sleeper, fakes, retry, withTimeout, normalisation) | 01a T1–T3 | covered |
| §6.2 | `@jeeta/contracts` (envelope, payloads, heartbeat, error codes, subjects, port table, dependency graph, publisher table, step-up flags, channel types) | 01a T4–T6 | covered |
| §6.2 | `@jeeta/bus` port + fake; `@jeeta/bus-nats` adapter, relay, runner, DLQ, heartbeat publisher | 01b T4/T5/T9/T10 | covered |
| §6.2 | `@jeeta/persistence` ports + fakes; `@jeeta/persistence-pg` adapters + migration runner with down | 01b T6–T8 | covered |
| §6.2 | `@jeeta/platform` (env loader, JSON logger, health registry, sampler/evaluator, metrics, shutdown, watchdog) | 01b T3/T11 | covered |
| §6.2 | `@jeeta/crypto` (AES-256-GCM secret box, key id + AAD, HMAC, constant-time) | 01a T8 | covered |
| §6.2 | `@jeeta/auth-client` (jose EdDSA verifier, JWKS port) | 01a T9 | covered |
| §6.2 | `@jeeta/test-kit` (docker, PG per suite, GreenMail, fake clock, scripted LLM, scripted device, arch helpers, channel-gateway contract suite) | 01a T10, 01c T2–T9 | covered |

### §6.3 Inter-service communication

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §6.3 | Only gateway exposes HTTP; others only `/health/live`, `/health/ready`, `/metrics`; monitor snapshot exception | 01b T11, 03 T25, 04 | covered |
| §6.3 | Subject naming `v2.<svc>.cmd/q/evt.<name>.v1`, `v2.sys.hb/hop`, `v2.monitor.live` | 01a T5 | covered |
| §6.3 | Command `idempotencyKey`; `(command,key)→reply` in `processed_commands` in the effect's transaction | 01b T8/T9/T16 | covered |
| §6.3 | Timeout = unknown; caller retries only with the same key and back-off, then hands to reconciler | 01b T10 (`BusCommandClient`) | covered |
| §6.3 | Two-step long sends (`cmd.send` → `evt.send-settled`) | 06 T7, 11 T26 | covered |
| §6.3 | Two keys for sends: `turnId` (row) + `<turnId>:<attemptNo>` (command) | 06 T7, 07 T8, 11 T26 | covered |
| §6.3 | Outbox in the same transaction; `Nats-Msg-Id` = event id; sent rows kept 24 h | 01b T8/T10 (`OUTBOX_DISPATCHED_RETENTION_MS`) | covered |
| §6.3 | Pull consumer; stops pulling while own DB is unreachable; transient NAK schedule 1 s/5 s/30 s/2 min/10 min, `maxDeliver` 20; permanent → metadata-only `V2_DLQ`, `term()` | 01b T4/T5/T9 | covered |
| §6.3 | Inbox `consumed_events(consumer, event_id)` in the same transaction | 01b T6/T8 | covered |
| §6.3 | DLQ visible; `MAX_DELIVERIES` advisory; monitor P1 for inbound/echo/send-result, P2 otherwise | 01b T1/T9, 03 T10/T16/T24 | covered |
| §6.3 | Redrive = re-processing through the owner (`v2.<svc>.cmd.dlq-redrive`), 72 h, else `EXPIRED`; nobody publishes on another's event subject | 01b T9/T16, 03 T16/T23, each service's inbound adapters | covered |
| §6.3 | Streams: file storage, `sync_interval: always`, `max_age` 72 h, dup window 2 min, discard old | 01b T1/T13 | covered |
| §6.3 | Source-ledger reconcilers: no `turn-ingested` in 2 min → re-publish same id with `:r<n>`; ≤ 5 times (2 min…2 h) → `FORWARD_FAILED` + one P1 | 06 T9 (mail), 11 T24 (phone) | covered |
| §6.3 | Agent pulls `q.unanswered` at start and every 60 s | 08 T12 | covered |
| §6.3 | No model call in the event loop (consumer only enqueues a job) | 08 T11/T15 | covered |
| §6.3 | Same envelope for every message (UUIDv7 id, type, version, occurredAt, tenantId, correlation/causation, actor incl. `stepUpAt`, data) | 01a T5/T6 | covered |
| §6.3 | Hop marks, metadata only, on `v2.sys.hop.<svc>` | 06 T13, 07 T7/T8, 08 T11/T14, 11 T14/T37; collector 03 T10 | **partial** — 07 open defect: the `conversation.turn-settled` mark is published only on the `send-settled` path, not when the reconciler, `cancel-pending-ai` or a dispatch reply settles a turn |
| §6.3 | Schemas in one package; validate before publish and before handling; field removal = `.v2` | 01a T5, 01b T9 | covered |
| §6.3 identity | Own nkey, own `_INBOX.<svc>.>`, own hb/hop/dlq subjects only; only monitor publishes `v2.monitor.live` | 01a T6, 01b T1/T13 | covered |
| §6.3 identity | Streams/consumers/KV created only by the set-up user; no `$JS.API.>` for services; single-message read for redrive; monitor without it | 01b T1/T13 | covered |
| §6.3 identity | `v2-auth-jwks`: auth writes, gateway reads; `v2-control` per-key writers (conversation, auth, breakglass) | 01a T6, 01b T1/T13 | covered |
| §6.3 identity | Publisher table rows (propose-reply/mark-waiting/unanswered: agent; merge-contact: phone; send-permit: mail, phone; channel sends: conversation; probe-send/set-probe-marker-keys/dlq-redrive: monitor; recover-mailbox/device-recover: monitor + gateway, no step-up; global-stop: gateway + breakglass; rest: gateway) | 01a T6 (`assertSpecPublishers`), 01b T13 | covered |
| §6.3 breakglass | `jeeta stop-all` with root-only key; only `global-stop` and `sendsHalted`; no resume | 01a T6, 01b T10 (`breakglassStop`), 07 T15 | covered |
| §6.3 | Gateway fills `actor` (incl. `stepUpAt`); target trusts it | 04 T8, 01b T9 (responder) | covered |

### §6.4 Errors, time, process

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §6.4 | Use cases return `Result`; codes from the contract list; console shows sentences | 01a T1/T5, 04 T18, 09 T9 | covered |
| §6.4 | Three-valued health; `unknown` never condemns | 01b T11, 03 T3 | covered |
| §6.4 | Ages, timeouts, tick schedule, in-memory leases on the monotonic clock | 01a T2, 01b T3/T11 | **partial** — plan 03's escalation, reminder and maintenance timing use wall clock (03 open defect) |
| §6.4 | DB leases on the DB clock + epoch | 08 T8 | covered |
| §6.4 | Wall step > 1 s → `clock-step`, age transitions suppressed 5 s, P2 | 01b T11 (`ClockStepDetector`), 03 T3 | covered |
| §6.4 | SIGTERM drain: mail 50 s, phone 60 s, others 20 s; node PID 1 | 01b T3/T17, 06 T19, 11 T37, every service composition task | covered |
| §6.4 | NATS client: unlimited reconnect, wait first connect, jitter, exit on `closed` | 01b T9 | covered |
| §6.4 | Watchdog: worker loops stalled 3× cadence rebuild or exit; main loop 10 s; 120 s fresh-connection rule | 01b T3 | covered (01b open defect: a truly stuck long-lived client not staged in CI — minor) |

## §7.1 auth

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §7.1 | Excludes membership, roles, SSO, SMS OTP, OAuth server, e-mail reset, synthetic login probe | 02 T22 ("deliberately not") | covered |
| §7.1 data | `tenants, operators, sessions, refresh_tokens, signing_keys, two_factor_challenges, risk_acceptances, audit_log, outbox, processed_commands` | 02 T6 | covered |
| §7.1 | E-mail + password (bcrypt 12) then mandatory TOTP; lockout resets the counter; uniform error until the password is verified; e-mail lower-cased | 02 T1/T4/T10 | covered |
| §7.1 | Two-step intermediate = opaque single-use 5-min server record | 02 T10 | covered |
| §7.1 | First set-up: no session until TOTP enrol + enable over the challenge; re-enrol/disable from a session need step-up | 02 T12, 04 T20 | covered |
| §7.1 | Access JWT Ed25519, 10 min, all claims mandatory incl. `stepUpAt`; gateway accepts only `typ: operator` | 02 T1/T5, 01a T9 | covered |
| §7.1 | Refresh: opaque, SHA-256 at rest, rotating, family revoke on reuse, atomic rotation, 10 s tolerance with sealed successor | 02 T1/T8/T13 | covered |
| §7.1 | Session absolute life 30 days; logout/password/TOTP change revoke in one transaction + `session-revoked`; lockout never drops an open session | 02 T11/T13/T14 | covered |
| §7.1 | Token-bearing replies stored sealed ≤ 10 s, then refused | 02 T9/T17 | covered |
| §7.1 | Step-up list (TOTP ops, password, mailbox, alert channel, maintenance > 1 h, version validation, knowledge write/delete, device mode, manual input, Meta risk, probe mailbox, global resume, enable AI) as per-command flags; TOTP step consumed atomically | 01a T6, 02 T11/T14 | covered |
| §7.1 | Gateway refuses stale `stepUpAt` (300 s); target re-checks and audits | 04 T8, 01b T9 | covered |
| §7.1 | JWKS in `v2-auth-jwks`; gateway memory + file cache; old key kept ttl + 1 h | 02 T16, 04 T12 | covered |
| §7.1 | TOTP lifted from v1 without the silent fallback branch; backup codes; machine `seed` reset procedure | 02 T3/T12/T17 | covered |
| §7.1 | Repeatable env-driven first-operator seed with an undo half; seed failure stops start-up | 02 T17 | covered |
| §7.1 | In-memory per-principal rate limit | 02 T9 | covered |
| §7.1 | Meta risk record: `record-risk-acceptance` (step-up) → `v2-control.metaRiskAccepted` | 02 T15, 04 T22 | covered |
| §7.1 bus | Commands, queries (`me`, `revoked-sessions`), events | 02 T15/T18 | covered |
| §7.1 hb | `db, keysLoaded, activeKid, signVerifySelfTestAgeMs, activeSessions, failedLogins5m` | 02 T19 | covered |

## §7.2 mail

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §7.2 | One conversation send lane with the gateway guarantees | 06 T7 | covered |
| §7.2 data | `mailboxes (BUSINESS/PROBE), mailbox_secrets, mailbox_cursors, mailbox_health, outbound_mail, inbound_items, suppressions, probe_runs_seen, erasure_tombstones, …`; no shared JSON column | 06 T1 | covered |
| §7.2 | PROBE row holds only the address; never connected (rule 12) | 06 T10/T22, 01c T12 | covered |
| §7.2 out 1 | One recipient, no CR/LF/NUL in headers; checked twice | 06 T2/T7/T14 | covered |
| §7.2 out 2 | Gates in order; refusal before spending → `REFUSED`; rate limit 10/min, 120/h → `FAILED{retriable, RATE_LIMITED, retryAfterMs}` | 06 T2/T7 | covered |
| §7.2 out 3 | Ledger row before send, unique per `turnId`; re-attempt reuses the row | 06 T7 | covered |
| §7.2 out 4 | Deterministic Message-ID `<rowId@domain>` | 06 T2 | covered |
| §7.2 out 5 | Thread headers built by mail from `inbound_items` (References ≤ 20, `Re:`); `Auto-Submitted: auto-replied` for AI; text/plain only | 06 T2/T14 | covered |
| §7.2 out 6 | Two-step transport `prepare()`/`dispatch()`; permit after prepare; re-ask after 5 s; deny/timeout → nothing sent; `notAfter` → `EXPIRED` | 06 T7/T13/T14 | covered |
| §7.2 out 7 | `QUEUED → DISPATCHING → SETTLED`; crash in DISPATCHING → `UNCONFIRMED` at restart, never resent | 06 T7 (`RecoverDispatching`) | covered |
| §7.2 out 8 | Typed transport result; 45 s cap; `outcome-unknown` → `UNCONFIRMED`, promoted to SENT by a later reference; `systemic` → lane halt + P1; recipient-unknown codes → suppression; no self-retry | 06 T2/T7/T8/T14/T17 | covered |
| §7.2 out 9 | `send-settled` on every final state; SMTP connection reused | 06 T7/T14 | covered |
| §7.2 in | Watcher state machine published every second | 06 T16/T17 | **partial** — 06 open defect: `mailbox-state-changed` is not emitted for LANE_DOWN, LANE_UP or VERIFY_FAILED |
| §7.2 in | `EXAMINE` + `BODY.PEEK`; `\Seen` unchanged; cursor only in `mailbox_cursors` | 06 T15, 01c T2 | covered |
| §7.2 in | One held connection for IDLE + fetch; 60 s sweep; NOOP 30 s / 10 s → dropped and rebuilt; drain on every (re)connect | 06 T15/T16 | covered |
| §7.2 in | Login ladder 1 min → 60 min (6 h cap) vs network ladder 1 s → 5 min; ≤ 12 IMAP logins/h; SMTP idle 10 min; both counts on heartbeat | 06 T5/T16/T17 | covered |
| §7.2 in | `SyncFolder` with single-flight lock: FIRST_CONNECT 24 h, CONTINUE batches of 50, UIDVALIDITY_RESET from last drain − 1 h + P2; only deterministic item errors count, 4th → quarantine | 06 T4/T8/T9 | covered |
| §7.2 in | `ExamineMessage` order; v1 pure modules copied with listed edits; strict fixes | 06 T3/T4/T8 | covered |
| §7.2 in | Dedup key (Message-ID or `syn:` digest), `(tenant, mailbox, key)` unique; `DUPLICATE_OF` | 06 T4/T8 | covered |
| §7.2 in | Conversation key `(mailbox, From)`; `relatedConversationId` only, never in AI history | 06 T8, 07 T1, 09 T10 | covered |
| §7.2 in | Authenticated-address rule (pass / fail / unknown + first contact / own-address / no `Authentication-Results` warning) | 06 T4/T8, 09 T14/T19 | covered |
| §7.2 in | Inbound policy default `ALL_SENDERS` | 06 T1 | covered |
| §7.2 in | Bounces suppress only for proven sends (30 days, ≤ 10 per report, permanent/complaint); `bounce-recorded` with `turnId` | 06 T4/T8 | covered |
| §7.2 probe | Signed `X-Jeeta-Probe`; checked before classification; all five conditions; marker-less probe mail → `probe-marker-missing`; key from monitor via `set-probe-marker-keys`, sealed both sides | 06 T8/T10/T13, 09 T3/T4 | covered |
| §7.2 | Password SMTP+IMAP; verify forces SMTP login; "verified" cleared only on credential rejection | 06 T10 | covered |
| §7.2 | XOAUTH2 IMAP later; if the business mailbox is on Microsoft 365 the phase must come forward | — | **partial** — XOAUTH2 deferral recorded (09 T20, roadmap); the M365 warning is in no runbook or Kurulum hint |
| §7.2 | Shared-mailbox ban with v1: connect screen asks, runbook says so | 09 T14, runbook (14 T20) | covered |
| §7.2 bus | Commands, queries, events incl. `mailbox-removed` only on probe change | 06 T10/T18 | covered |
| §7.2 hb | Per-mailbox fields (`idle.state`, `imapProofAgeMs`, …, `authResultsPresent`) | 06 T17 | covered |

## §7.3 conversation

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §7.3 | No CRM; operator never starts a conversation | 07 T19 | covered |
| §7.3 data | `channel_accounts` (projection from registered events + start-up queries), `contacts`, `conversations`, `turns`, `reply_proposals`, `settings`, `erasure_log`, … | 07 T1/T2/T7/T12 | covered |
| §7.3 inv | One open conversation per contact+account (partial unique index); 1:1 only | 07 T2 | covered |
| §7.3 inv | `externalMessageId` unique per `(tenant, account)` | 07 T2 | covered |
| §7.3 inv | Direction INBOUND/OUTBOUND/ECHO; outbound states incl. `DELIVERY_FAILED`; retry wait stays PENDING | 07 T1/T8 | covered |
| §7.3 inv | "Answered" definition | 07 T4/T6 | covered |
| §7.3 inv | B5 explainability + `inboundWithoutReason` counter | 07 T5–T8/T14 | covered |
| §7.3 inv | Max reply delay per channel (4 h / 1 h, configurable), three uses | 07 T1 (`CONV_MAX_REPLY_DELAY_*`), T8, T9 | covered |
| §7.3 inv | `noReplyReason` vocabulary, written only while unanswered | 07 T2/T6 (S7) | covered |
| §7.3 inv | One live AI turn per trigger (partial unique index) | 07 T2 | covered |
| §7.3 inv | Per-hop timestamps on the turn | 07 T1/T7/T8 | covered |
| §7.3 in | `IngestInboundTurn` order; `turn-received` (ids only) + `turn-ingested` in one transaction | 07 T7/T13 | covered |
| §7.3 in | Automation decision + attention (incl. `PAUSED_INBOUND`) | 07 T4/T7 | covered |
| §7.3 in | First-contact cap 10/h per account → `FIRST_CONTACT_CAP` + P2 | 07 T4/T7/T14, 03 (catalog) | covered |
| §7.3 in | Opt-out (v1 `detectOptOut`, whole-message words, every channel, one fixed ack, operator-only clear) | 07 T3/T7/T10/T17 | covered |
| §7.3 in | `LoopGuard` (a) all channels; (b) e-mail time rules and auto-reply prefixes; IM loops by (a) + hourly cap | 07 T7/T8 | covered |
| §7.3 out 1 | One transaction under `SELECT … FOR UPDATE` on conversation + account; pause/opt-out/close take the same lock | 07 T6/T8 | covered |
| §7.3 out 2 | `ReplyPolicy` (halt, open, AI triple, STALE/TOO_LATE, opt-out, reply-first 24 h incl. operator, hard caps 6/30 · 40/300 under the lock, LoopGuard, text length WA 4,096 / IG 1,000 / e-mail 20,000 incl. appendix, normalisation) | 07 T4/T6/T8 | covered |
| §7.3 out 3 | Channel command with `turnId`, `attemptNo`, key, `notAfter` (2 min / 5 min) | 07 T8/T12 | covered |
| §7.3 out 4 | Settlement mapping (three-valued); UNCONFIRMED never retried, shown as unknown, attention | 07 T8 | covered |
| §7.3 out 5 | Conversation-owned retry: ≤ 3, `max(30 s/2 min/10 min, retryAfterMs)`, policy re-run each time | 07 T8/T17 | covered |
| §7.3 out 6 | `turn-settled` only when final; SEND_FAILED/DELIVERY_FAILED/CANCELLED on trigger + attention | 07 T8 | covered |
| §7.3 out 7 | Reconciler never decides: `send-status` after channel budget; unseen → `cancel-send` then `NEVER_ARRIVED` | 07 T8/T13 | covered |
| §7.3 fence | `send-permit` allow/deny codes; 2 s → `PERMIT_TIMEOUT` | 07 T6/T9, 06 T13, 11 T14 | covered |
| §7.3 fence | Cancel on pause-ai, opt-out, close, set-account-ai, disable-ai, global-stop; pause reply lists turns past the point of no return | 07 T9/T10 | covered |
| §7.3 fence | In every channel gateway's contract suite (cancel first → zero sends; deny → zero sends) | 01c T5, 06 T21, 11 T39 | covered |
| §7.3 takeover | `pausedBy/At/Reason` + audit; operator reply pauses first; foreign echo pauses (`EXTERNAL_REPLY`); e-mail echo invisible (T20) | 07 T7/T9, 09 T11 | covered |
| §7.3 retrigger | `aiGeneration`; resume-ai / global-resume / enable-ai retrigger only the newest young turn whose reason is the lifted obstacle; RESTORE_HOLD never | 07 T4/T9 | covered |
| §7.3 AI mode | `ON/OFF/RESTORE_HOLD`, owned by conversation, mirrored to `v2-control.aiMode`; enable needs step-up | 07 T9, 09 T15 | covered |
| §7.3 stop | `global-stop` writes `sendsHalted`, cancels pending AI turns; resume needs step-up; `jeeta stop-all` fallback, without NATS stops the mail container and phone unit | 07 T9/T15/T17/T18 | covered |
| §7.3 notice | Notice + privacy link appended once by conversation (first AI reply, after 24 h silence, after human→AI); operator-first → link only; `set-notice-settings`; `maxReplyLength` in `history` | 07 T7/T10, 09 T15 | covered |
| §7.3 attention | `attention {kind, code, since}` + `attention-requested` (ids only); dismissed by reply/close/"gördüm"; kinds list | 07 T7/T10, 03 T7/T16 | covered |
| §7.3 merge | `merge-contact` (phone only): upgrade in place or move turns + `mergedInto` | 07 T11, 11 T24, 13 T9/T10 | **partial** — 07 open defect: `erase-contact` on an already merged weak contact deletes only the weak row and does not follow `mergedInto` |
| §7.3 channel contract | Registry keyed by `(kind, transport)`; capabilities drive the core; gateway never throws; shared contract suite | 01a T5, 01c T5/T13 (rule 9), 07 T12/T16, 06 T21, 11 T39 | covered |
| §7.3 erasure | `erase-contact` → delete, content-free `erasure_log`, `contact-erased` | 07 T11 | covered |
| §7.3 bus | Commands, queries, events | 07 T13 | covered |
| §7.3 hb | `db, aiMode, sendsHalted, …, inboundWithoutReason, pausedConversations, attentionOpen, consumerLag` | 07 T14 | covered |

## §7.4 agent

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §7.4 data | `agent_profiles, brand_profile, knowledge_docs (FTS trigger), reply_attempts, llm_usage, …` | 08 T7 | covered |
| §7.4 lifts | Prompt builder (14 parts, never invent), history builder (12 turns), decline codes, keyword handoff gate, brand block, FTS ranked OR, breaker — as pure functions; CRM/credit/MCP/tools not taken | 08 T2/T3/T9/T10 | covered |
| §7.4 attempt | Unique `(conversationId, triggerTurnId, aiGeneration)`; one running per conversation, second queued | 08 T5/T8 | covered |
| §7.4 attempt | States QUEUED → RUNNING ⇄ WAITING_LLM → PROPOSED → ACCEPTED → CLOSED{…} | 08 T4/T5/T8 | covered |
| §7.4 lease | 150 s lease + epoch, renewed every 40 s incl. PROPOSED/ACCEPTED; failed renewal aborts the call; model timeout 60 s, 1 SDK retry | 08 T5/T8/T10/T12 | covered |
| §7.4 decision | `propose-reply` with `REPLY/DECLINE/HANDOFF`, key = attemptId + epoch; verdict stored in `reply_proposals`; DECLINE/HANDOFF effects | 07 T8, 08 T11 | covered |
| §7.4 decision | Never give up until a verdict: 2 s back-off for 120 s, then reconciler re-proposes PROPOSED > 60 s | 08 T11/T12/T14 | covered |
| §7.4 lease | Held until the proposed turn is final; history counts PENDING/UNCONFIRMED as sent | 08 T3/T11 | covered |
| §7.4 audit | Attempt row = audit trail (prompt version, model, tools, decision, latency, tokens) | 08 T9/T11/T13 | covered |
| §7.4 silence | Every non-reply closes with DECLINE/HANDOFF; keyword handoff; STALE without a model call | 08 T4/T11 | covered |
| §7.4 waiting | `mark-waiting` (`AWAITING_LLM`, `AGENT_BACKLOG`) if no decision in 60 s | 08 T11/T12 | covered |
| §7.4 outage | WAITING_LLM with back-off under the breaker; backlog drains **oldest first**; past max delay → `HANDOFF{LLM_UNAVAILABLE}` | 08 T4/T11/T12 | **partial** — oldest-first drain not implemented (08 open defect) |
| §7.4 outage | Breaker open → minimal model call every 2 min; board says "AI devre dışı" even when the transport probe is green | 08 T10/T12; board 04 T21 shows "AI devre dışı" only for `aiMode = OFF` | **partial** — the board indicator ignores `agent.llm` / breaker state |
| §7.4 | Agent watches `v2-control.aiMode`; no attempt unless ON | 08 T12/T14 | covered |
| §7.4 reconciler | Three duties (lost event → new attempt / closed → re-send decision; PROPOSED re-propose; ACCEPTED settle) | 08 T12 | covered |
| §7.4 model | Request ends with a user turn; `stop_reason` read; model id from config; current id/price checked with `claude-api` skill | 08 T1/T10 | covered |
| §7.4 | Single tool `request_human_handoff` → `HANDOFF{MODEL_HANDOFF}` | 08 T3/T19 | covered |
| §7.4 | Prompt injection: customer text as data; output reduced to reply/handoff/silence; agent picks no address | 08 T3/T4 | covered |
| §7.4 content | On topic, no promotion/campaign, no invention, no notice/link of its own | 08 T3/T4/T18 | covered |
| §7.4 probe | `transport` deterministic `PROBE-ACK <run>`; `full` real model with seeded knowledge sentence; probe from account role | 08 T4/T7/T18 | covered |
| §7.4 bus | `update-profile`, `upsert/delete-knowledge-doc`, queries, `reply-decided`, `erasure-completed` | 08 T11/T13/T15 | covered |
| §7.4 hb | `db, aiMode, llm.*, attempts*, oldestUnansweredAgeMs, declines5m, reconcileLastOkAgeMs` | 08 T16 | covered |
| §7.4 | Reply-quality evaluation suite | 08 T18 | covered |

## §7.5 phone

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §7.5 | v1 queue/bridge/Electron removed; validation and execution in the phone service | 05, 11 | covered |
| §7.5 lifts | `device-commands.ts`, `ui-dump.ts` (full ids, bounds, flags, untruncated text), `adb.ts` (as adapter, with the quoting rule) | 11 T2/T3, 05 T8 | covered |
| §7.5 data | `devices, app_accounts, threads, thread_tombstones, observed_messages, intents, action_journal, evidence, validated_app_versions, …` | 05 T2, 11 T1/T12 | covered |
| §7.5 risk gate | Without `metaRiskAccepted` only liveness; no channel, no turns, no Meta flow incl. experiments | 05 T4/T10/T15/T22, 11 T27 | covered |
| §7.5 adb | Text commands via `exec-out` with raw argv; `shell` banned for text; byte-identical metacharacter test | 05 T3/T8/T17/T18, 11 T41 | covered |
| §7.5 adb | No exit codes; positive success markers; broken dump = "unreadable" | 05 T3, 11 T6/T23 | covered |
| §7.5 stack | Appium primary, raw adb fallback, notification dump, reconciliation, send paths | 11 T15–T17/T20/T23/T25, 12 T8, 13 T9 | covered |
| §7.5 switch | One UiAutomation client; force-stop Appium packages before fallback; mid-flow rule around `TAP_INTENDED`; ADBKeyboard only in fallback, `ime reset`; return with hysteresis; notification poll outside the lease | 11 T20/T21/T22/T23 | covered |
| §7.5 inbound fallback | Listener app (option 1), else 15 s chat-list poll with B4 relaxed to ≤ 20 s; branch from plan 05 experiments | 05 T26, 11 T43/T44 | covered |
| §7.5 inbound | Notification is authoritative; exact `(package, user)` routing; unmatched records dropped and counted; no lease, no chat open | 11 T6/T23 | covered |
| §7.5 reconcile | Triggers (1,024 chars, media, 25-entry gap, vanished notification, weak identity, 5-min sweep, end of every flow); read receipt logged; sweep by preview diff | 11 T5/T25, 13 T10 | covered |
| §7.5 losses | Chat open → re-read and return home; deleted between polls → sweep; group summary ignored | 11 T21/T25 | covered |
| §7.5 losses | **Muted business chat is an alarm state** | 11 T29 (app-level switch), 13 T6/T10 (WhatsApp per chat) | **partial** — Instagram per-chat mute not built (12 open defect; runbook check 5 says no alarm) |
| §7.5 kinds | `TEXT / MEDIA / EDIT / DELETE / REACTION / CALL / SYSTEM` handling; uncaptioned media → operator | 11 T4/T18, 12 T6, 13 T7 | covered |
| §7.5 groups | Group conversations never automated; broadcast/community/channel/status ignored | 11 T6/T9, 13 T7 | covered |
| §7.5 ledger | Stable conversation key, anchor-relative order, ±1 min window, prefix compare for truncated text, watermark, ledger kept as long as turns | 11 T4/T18 | covered |
| §7.5 ledger | FIRST_SYNC suppression on first read / reinstall / re-login; restore re-observation → RESTORE_HOLD | 11 T18, 07 T9 | covered |
| §7.5 echo | Own sends written before the tap; unmatched outgoing = foreign echo → pause; WA Business auto-messages off (doctor) or `APP_AUTOMATION`; second reconciliation right after own tap | 11 T18/T24, 05 T7 | covered |
| §7.5 identity | WhatsApp only to E.164; contact-info number on weak identity; recipient proof; title re-read; display name never proof | 13 T6/T9 | covered |
| §7.5 identity | Instagram reply in the chat opened from the inbound row; `ig.me` only with verified username; message request = separate screen, operator approval, `MESSAGE_REQUEST` attention | 12 T5/T8/T9/T14 | covered |
| §7.5 identity | Weak → strong via `merge-contact`; two strong identities with the same name never merged | 11 T24, 13 T9/T22 | covered |
| §7.5 probe | Probe = strong identity of the probe account **and** unused monitor token; phone keeps no key; unmarked probe message ignored + alarm | 11 T9/T26 (`phone.probe-marker`) | covered |
| §7.5 intent | Intent per `turnId`, states, 5-min expiry only in QUEUED, re-attempt only from `FAILED{retriable:true}`, cancel only QUEUED; phone alone settles phone turns | 11 T26/T27 | covered |
| §7.5 lease | One fenced device lease with priorities and hold limits | 11 T13/T27 | covered |
| §7.5 lease | Adapter checks the fencing token on every mutating call; flows under an expiry abort signal | 11 T13/T15/T16, 01c T13 (rule 8) | covered |
| §7.5 flow | Steps 1–10 (wake + version, open + recipient, read + STALE, WA text check, fence, `TAP_INTENDED`, IG type after the fence, tap, verify bubble/tick, evidence + home); model only gives text | 11 T21, 12 T8, 13 T9 | covered |
| §7.5 | At most once after `TAP_INTENDED`; recovery counts a bubble only below the anchor; v1 re-queue not taken | 11 T21/T22 | covered |
| §7.5 | Text fidelity: never altered, else `FAILED{retriable:false}` | 11 T9, 12 T6, 13 T9 | covered |
| §7.5 | Independent ceiling 60/h, 400/day per app incl. probes | 11 T9 | covered |
| §7.3/§7.5 | WhatsApp text limit 4,096 through the `wa.me?text=` link verified on the device | 05 T25 (experiment 5 measured `setValue`), 13 T19 contingency | **partial** — 13 open defect: a maximum-length, URL-encoded body through `am start -d wa.me` was never tested |
| §7.5 evidence | Screenshot cropped to chat pane + page source; 30 days, 10 GB, private dir, never off-machine; `q.evidence` ≤ 400 KB, every read audited | 11 T34 | covered |
| §7.5 drivers | Screen classifier, selector chains (resource-id → desc → text → structural) as data, conversation-queue parser, flows | 11 T7/T8/T19, 12 T2–T13/T21, 13 T3–T9/T14 | covered |
| §7.5 drivers | Classifier and restriction detector look only at frame nodes; proven against bubble text | 11 T8, 12 T21, 13 T6 | covered |
| §7.5 dialogs | Dialog policy per app version; unknown → one BACK, then human-only + P2 with screenshot; no tap on unclassified dialogs; security dialog → P1, no touch | 11 T8/T29 | covered |
| §7.5 | No taps on settings/linked-devices/account screens; manual input only on allowed classes | 11 T3/T8/T30 | covered |
| §7.5 restriction | Channel halted ≥ 24 h + P1; lifted only by `set-mode` with a reason; no auto retry/appeal; passive logout detection; active check only after 30 idle min | 11 T29/T32, 12 T10, 13 T7/T10 | covered (WA logout: see B2 row) |
| §7.5 version | Language pinned to English; auto-update off; version read every 60 s and at every flow start | 05 T7, 11 T7/T29 | covered |
| §7.5 version | Canary mode: only probe↔business; customer and console operator sends refused; observe-only reconciliation | 11 T7/T9/T31 | covered |
| §7.5 version | Validation: 100 probe turns ≥ 3 min apart first install, 20 per update, ≥ 99 %, zero wrong sends | 11 T31, 12 T18/T24, 13 T21 | covered |
| §7.5 version | Probe app version change → only that probe `unknown`, 20 turns to revalidate | 11 T31, 13 T21 | covered |
| §7.5 version | Updates in a supervised weekly window | 14 T20 (app update window runbook) | covered |
| §7.5 accounts | Probe accounts table; `jeeta-phone account add|remove` on the machine; no in-app account switching | 11 T35, 12 T9, 13 T9 | covered |
| §7.5 experiments | Experiments 1–6 and 9 in plan 05 (2–6 after the risk record, else moved to plan 11); 7 = canary in 12/13; 8 = fallback drill in 11 (emulator) then 12/13 | 05 T22–T28, 11 T1/T42, 12 T23/T24, 13 T20/T21 | covered |
| §7.5 bus | 9 commands, 7 queries, 9 events | 05 T14, 11 T26/T30–T36 | covered |
| §7.5 hb | `db, metaRiskAccepted, adbServer, appiumServer, device.state, …, per app {installed, versionName, validated, mode, loggedIn, muted}, per channel ages` | 05 T5/T15, 11 T37 | covered |

## §7.6 monitor

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §7.6 data | `check_state, check_transitions, incidents, alerts, probe_runs, probe_steps, rollups_1m, maintenance_windows, alert_channels (sealed), probe_secrets (sealed), …`; no outbox | 03 T2 | covered |
| §7.6 inside | 1 s self-rescheduling tick (not `@Cron`); collectors, samplers, state machine, router, probes, dead-man, hop collector, DLQ watcher, attention router, control watcher, host-job reader | 03 T9/T14/T18/T22/T24 | covered |
| §7.6 | Memory first: alert before persisting; write-behind to DB or 50 MB spool; sealed local state file; start without DB; best-effort events | 03 T14/T18/T20/T23 | covered |
| §7.6 | Contract test: PG + NATS down together → P1 to Telegram fake in 10 s | 03 T28 | covered |
| §7.6 | Restart: load state (DB or file), no re-alarm, close recovered after warm-up; own start times on disk | 03 T18/T20 | covered |
| §7.6 | Independence: e-mail probe plays the customer with its own SMTP/IMAP client | 09 T2/T5 | covered |
| §7.6 | No probe while halted / AI not ON / account AI off; K3 `unknown` with code; no external pulse meanwhile | 03 T11/T16 | covered |
| §7.6 | `GET /snapshot` + SSE; gateway reads it only when the bus is down | 03 T25, 04 T12 | covered |
| §7.6 bus | Queries, commands (`set-alert-channel`, `set-probe-mailbox` with step-up), consumed events, events, `v2.monitor.live` | 03 T16/T23/T24, 09 T4 | covered |

## §7.7 gateway

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §7.7 | Only HTTP entry; REST → bus; no DB, no secret | 04 T1/T8 | covered |
| §7.7 | Cookies `__Host-` access / `__Secure-` refresh (`Path=/api/auth`), httpOnly, Secure, SameSite=Strict; console on its own domain | 04 T3/T16 | covered |
| §7.7 | CSRF triple (header, Origin, Sec-Fetch-Site) | 04 T3 | covered |
| §7.7 | Local JWT verification (KV + file); Cloudflare Access assertion checked, fail closed | 04 T12 | covered |
| §7.7 | Step-up enforcement (300 s) | 04 T8 | covered |
| §7.7 | Revocation set (start query 75 min, durable consumer, every request and stream; degraded ≤ 10 min) | 04 T4/T9 | covered |
| §7.7 | One multiplexed SSE stream with its contract (ids, snapshot first, 500-frame ring, Last-Event-ID / `?lastEventId`, retry 2000, state frames, close on expiry/revocation, last state wins) | 04 T5/T10/T11/T13 | covered |
| §7.7 | Bus down: board from monitor HTTP; read-only session up to 60 min | 04 T6/T8 | covered |
| §7.7 | CSP + nosniff headers | 04 T3/T13 | covered |
| §7.7 | Gateway heartbeat (SSE clients, bus, last frame age, revocation set age) | 04 T14 | covered |

## §7.8 console

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §7.8 | Canlı pano: rings with green/yellow/red/grey, age, last change, restarts; port table; phone; probes + hop durations; incidents; DLQ; halted and AI-off indicators | 04 T21 | covered |
| §7.8 | Canlı pano actions: ack, maintenance, run probe, test alert, redrive, **global stop** | 04 T21, 09 T13 | covered |
| §7.8 | Konuşmalar: list with channel badge, "insan bekliyor", turn flow and states, `noReplyReason`/`pendingReason`, hop timeline, related conversation link | 09 T9–T12 | covered |
| §7.8 | Konuşmalar actions: take over, release, operator send, "gördüm", close, clear opt-out, accept message request, erase contact | 09 T11, 12 T14 | covered |
| §7.8 | Telefon screen (device, foreground app, battery, last screenshot, journal with evidence, accounts, version and mode; pause/recovery/validate/manual input) | 11 T38 | covered |
| §7.8 | Kurulum: mailboxes (business/probe), AI profile + knowledge docs, notice + privacy link, AI mode, alert channels, 2FA, Meta risk | 04 T22, 09 T14/T15 | covered |
| §7.8 rule | Tick not produced by the browser; stale banner and fading on disconnect | 04 T19/T20/T21 | covered |
| §7.8 rule | "Online" ≠ "working"; unreported = unknown | 04 T20/T21 | covered |
| §7.8 rule | FAILED never looks sent; draft kept on failure; draft id = idempotency key | 09 T10/T11 | covered |
| §7.8 rule | Reason codes as sentences | 04 T18, 09 T9, 11 T38 | covered |
| §7.8 rule | Confirmation before autonomous phone behaviour; pause is a stop | 11 T32/T38, 09 T15 | covered |
| §7.8 rule | A set-up step is "done" only after the first successful probe | 09 T14 (mailboxes) | covered |
| §7.8 rule | Customer content only as text nodes; e-mail HTML never shown; `SafeLink` + allow-list; no raw `href`, no `dangerouslySetInnerHTML` | 04 T17, 09 T10, 01c T13 (rule 11) | covered |
| §7.8 build | Separate package; v1 tokens, 37 components (+4 edits), theme; pinned v1 versions; ThreadPane rebuilt from `47fcb8af`; new stream client; unknown/stale pill; single-clock age label; self-hosted fonts | 04 T17/T19/T20, 09 T11 | covered |

## §8 Flows

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §8.1 | Inbound e-mail → AI reply sequence | 06, 07, 08; proven 09 T19 | covered |
| §8.1 | Hop targets (≤ 5 s, ≤ 30 s, ≤ 15 s) monitored and alarm thresholds | 03 T10 (`HOP_SEGMENTS`, `monitor.hop-latency`) | covered |
| §8.2 | Phone inbound → AI reply sequence; chat opened only for replies and reconciliation | 11 T21/T23/T40 | covered |
| §8.3 | Takeover semantics in three states; operator turn through the same lane; release retrigger; WA/IG echo auto-pause; none on e-mail | 07 T9, 09 T11/T19 | covered |
| §8.3 | Acceptance: held transport, three races, 100 runs each, zero AI messages | 07 T17, 09 T19 | covered |
| §8.4 | E-mail probe steps 1–7 (human-looking mail, Sent copy / ledger Message-ID, marker before classification, probe recognised by role, transport/full, real send lane with echo header, own IMAP read, References growth, `probe_steps`, class) | 09 T2–T7 | covered |
| §8.4 | Phone probes: token in text, probe verifies from its own notification | 12 T15–T17, 13 T11–T12 | covered |
| §8.5 | Global stop end to end ≤ 1 s; receiving continues with `SENDS_HALTED`; resume step-up from console only; newest young turns retriggered | 07 T9/T17, 09 T13/T19 | covered |

## §9 Supervision model

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §9.1 | Sampler (IO, own cadence, timeout < c, no overlap) + pure evaluator on the tick; sample older than 2c → unknown; P1 check unknown > 10c → P2 "no evidence" (K3 excepted) | 01b T11, 03 T3/T6/T12 | covered (03 open defect: possible NO_EVIDENCE flood during a Postgres outage — see §9.3 row) |
| §9.1 K1 | 1 s, local and unauthenticated only: heartbeats, TCP ports, own-DB `SELECT 1` via heartbeat, NATS monitoring, consumer lag, DLQ count, adb device state, IMAP session + NOOP age, queue depths, notification lag, disk/memory/temperature, battery, clock | 03 T12/T22, 05 T12, 06 T17, 11 T37 | covered |
| §9.1 K2 | IMAP NOOP 30 s; EHLO+STARTTLS 60 s; SMTP auth 15 min only without a real send; phone functional read 60 s (lease busy → unknown); app version 60 s; app session passive; alert channels 5 min; LLM passive / 2 min active when open | 06 T14/T17, 11 T29/T33, 03 T21, 08 T12 | covered |
| §9.1 K3 | Probe cadences (e-mail 20/60 min + full 6 h ×3; WA 30 min + full 2/day; IG 60 min + full 2/day) | 03 T11 (catalog), 09 T6, 12 T17, 13 T12 | covered |
| §9.1 | E-mail probe traffic ≤ 5 % of the daily limit | 03 T11/T17 (`PROBE_EMAIL_BUDGET_FRACTION`) | covered |
| §9.1 | Retry once at once, then every 5 min, ≤ 12 | 03 T11 (`PROBE_RETRY`) | covered |
| §9.1 | Evidence age 2× → P2, 4× → P1; all-PROBE_SIDE stays P2; no alarm while halted/AI off | 03 T11 | covered |
| §9.1 | Probe takes the device lease at lower priority than replies | 11 T13 (PROBE last), 12 T16, 13 T12 | covered |
| §9.2 | 1 Hz heartbeat with fields and `checks[]`; no IO on the tick | 01b T9, every service | covered |
| §9.2 | Stale > 3 s, down > 5 s, up after 3 beats | 03 T4/T14 | covered |
| §9.3 | K1 down: 5 bad or > ½ of 60 s; up: 30 good; single-sample exceptions (IMAP NOOP, device event); K2 2/2; K3 2 failed / 1 passed | 03 T3 | covered |
| §9.3 | Warm-up only for the monitor's own start (60 s); restarts > 1 in 5 min P2, ≥ 3 in 10 min P1 | 03 T4/T14/T18 | covered |
| §9.3 | Dependency graph as data; children join the parent's incident; open their own 2 min after parent recovery | 01a (contracts), 03 T5/T6 | **partial** — 03 open defect: P1 checks a service samples from its own DB report `unknown` during a Postgres outage and each opens a NO_EVIDENCE P2 instead of joining the Postgres incident |
| §9.3 | Transitions persisted; every warning links to the row that caused it | 03 T6/T18/T19 | covered |
| §9.4 | Channels independent of the watched channels | 03 T16/T21 (`MONITOR_NOT_INDEPENDENT`) | **partial** — 03 open defect: the independence check is skipped (fails open) while the business mailbox is unknown |
| §9.4 | Severity table per check id (P1/P2/P3 rows) | 01a (catalog), 03 T5/T8 | covered |
| §9.4 | Escalation Telegram → ntfy 10 min → e-mail 30 min; failover on non-2xx/10 s; Telegram long-poll ack + console ack; transitions only; resolved notice; P1 every 30 min, P2 every 4 h | 03 T7/T15 | covered (wall-clock timing: see §6.4 row) |
| §9.4 | Alert content: no customer data, plain text, console link only; operator notices ≤ 1 per conversation/h, ≤ 20/h, summary | 03 T7/T8 | covered |
| §9.4 | Dead-man: 4 checks; ALIVE from the end of the evaluation tick, ≤ 30 s, conditions; `/fail` on 3 starts/10 min or all channels broken | 03 T9/T17/T21 | covered |
| §9.4 | Maintenance: listed checks, P2/P3 only, ≤ 2 h; P1 never silenced; board never silenced | 03 T7/T16 | covered |
| §9.5 L0 | Service reconnects with back-off; rebuilds stalled loops | 01b T3, 05 T9, 06 T16 | covered |
| §9.5 L1 | Monitor → `recover-mailbox` / `device-recover` (best effort) | 03 T16/T23, 06 T10, 11 T33 | covered |
| §9.5 L2 | Watchdog exit; Docker/systemd restart; monitor has no Docker socket | 01b T3, 05 T19, 10 T2 | covered |
| §9.5 L3 | adb server restart, USB re-authorisation, USB port power cycle, device reboot ≤ 3/day | 14 T2–T7 | covered |
| §9.5 L4 | Human alarm; board shows what was tried | 14 T6 (`recovery.*` on the ring), 03 | covered |
| §9.5 | Each automatic step logged, ≤ 3/h per step; recovery takes the device lease; unauthorized / thermal / battery ≤ 20 % go straight to a human | 14 T3/T4/T5, 11 T13 | covered |
| §9.6 | Failure classes `PROBE_SIDE / SYSTEM_SIDE / MARKER_LOST / AMBIGUOUS` with their severities | 03 T11, 09 T5, 12 T16, 13 T12 | covered |
| §9.6 | Probe legs' own K2: monitor's probe IMAP NOOP; phone heartbeat probe-app session and version | 09 T6 (`monitor.probe-imap`), 11 T29/T37, 13 T7 | covered |
| §9.7 | Raw samples not persisted; 15 min in memory; retention 90 d transitions/rollups, 30 d probe runs, incidents forever | 03 T12/T18/T19 | covered |
| §9.7 | Disk budget (logs 5 × 20 MB, JetStream 5 GB, evidence 10 GB, staging deleted); ≥ 80 % P2, ≥ 90 % P1, ≥ 95 % non-essential writers stop | 10 T4/T12/T19, 11 T34, 03 T12 | covered |
| §9.7 | `/metrics` per service; no collector at launch | 01b T11 | covered |

## §10 Security and compliance

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §10.1 | One operator, password + TOTP, rotating session, step-up; console only behind Access and the gateway checks Access too | 02, 04 T12/T16 | covered |
| §10.1 | Service identity from the publisher table, least privilege, no shared secret | 01a T6, 01b T13 | covered |
| §10.1 | Gateway holds no DB/secret and no evidence access | 04 T1, 10 T2 | covered |
| §10.1 | Per-service append-only `audit_log` (ids only), the listed events, 3-year retention | 01b T8, each service plan's schema + retention task | covered |
| §10.2 | Sealed secrets (AES-256-GCM); per-service keys incl. conversation and phone HMAC; AAD `tenant|service|table|column|row|kid` | 01a T8, 10 T3, 02 T4, 06 T13, 03 T21 | covered |
| §10.2 | Secrets only on the machine; owned by the reading user, 0400 | 10 T3/T12, 01b T2/T11 | covered |
| §10.2 | Secret package age-encrypted to an offline recipient, off-site with the backup | 10 T3/T10/T16 | covered |
| §10.2 | Quarterly clean-machine drill; key rotation re-seals and records counts | 14 T9–T14/T18/T25 | covered |
| §10.2 | `adbkey` in the secret package | 10 T3/T16 | covered |
| §10.3 | Written Meta-risk acceptance before phone channels; record in auth; phone refuses without it, experiments included | 02 T15, 04 T22, 05 T4/T22, 11 T27 | covered |
| §10.3 rails | Reply-first 24 h (incl. human) | 07 T8 | covered |
| §10.3 rails | Hard caps (conversation 6/30, account 40/300) + phone ceiling 60/400 | 07 T8, 11 T9 | covered |
| §10.3 rails | Opt-out | 07 T3/T7 | covered |
| §10.3 rails | Takeover and send fence | 07 T9, 06 T7, 11 T21 | covered |
| §10.3 rails | No groups | 11 T6/T9 | covered |
| §10.3 rails | Loop guard | 07 T7 | covered |
| §10.3 rails | AI disclosure | 07 T7/T10 | covered |
| §10.3 rails | No promotion | 08 T3/T4 | covered |
| §10.3 rails | Restriction screen: stop ≥ 24 h, alarm, human only | 11 T29/T32 | covered |
| §10.3 rails | Version gate | 11 T7/T31 | covered |
| §10.3 rails | Global stop ≤ 1 s, also from the machine | 07 T9/T15, 06 T13, 11 T14 | covered |
| §10.3 rails | Full audit trail with evidence | 11 T34, 07 | covered |
| §10.3 | No detection-evasion features (random delays, fingerprint hiding, spoofing, real accounts on emulators) | 07 T8 ("no random delay, ever"), 11 T41 (fixture app only), roadmap | covered |
| §10.3 | Official API migration = proposal only, not in any plan; runbook | 14 T20 (`official-api-migration.md`), roadmap | deferred (recorded) |
| §10.4 | 6563/İYS: no promotion in AI replies; no marketing messages | 08 T3/T4, §16 | covered |
| §10.4 (a) | KVKK privacy link in the first reply (AI or operator) | 07 T7/T10, 09 T15/T20 | covered |
| §10.4 (b) | **KVKK cross-border transfer: standard contract with the model provider + Board notification within 5 business days, before the first real customer message (also e-mail)** | roadmap "Decision gates" only | **missing** — no task in 09 or 10 carries or checks it; M2's owner checks (09 T20) and the go-live runbook (10 T22) are silent |
| §10.4 (b) | No customer data to alert channels | 03 T8 | covered |
| §10.4 (c) | User knows they talk to an AI | 07 T7 | covered |
| §10.4 (d) | Screenshots/dumps: never off-machine, cropped, deleted after 30 days, every read audited; heads-up notifications off | 11 T34, 05 T7 (`heads-up-off`) | covered |
| §10.4 erase | `erase-contact` → mail/phone/agent delete their copies + `erasure-completed`; three confirmations tracked; 10 min → P2 | 07 T11, 06 T11, 11 T28, 08 T11, 03 (catalog) | covered |
| §10.4 erase | Tombstones: mail dedup-key HMAC; phone per-thread watermark tombstone; re-writing person = new contact | 06 T8/T11, 11 T18/T28 | covered |
| §10.4 erase | Runbook asks to delete the chat in the app and the mail in the mailbox too | 11 T42 runbook check 2 (phone only) | **partial** — no e-mail-side erasure runbook step |
| §10.4 erase | `erasure_log` also in an append-only file shipped off-site on every change on its own path; re-applied after restore with `contact-erased` re-published | 07 T11/T12/T14, 10 T4/T10/T19 | covered |
| §10.4 erase | Streams empty in 72 h; backup copies expire (≤ 12 months, stated in the privacy notice); audit keeps only the erasure itself | 01b T13, 10 T4 (retention 48/30/12) | **partial** — the "state the 12-month backup retention in the privacy notice" duty is in no task |
| §10.5 | No lock screen; machine and phone kept locked away | 05 T21 runbook | covered |
| §10.5 | Doctor-checked items: WA two-step PIN, IG 2FA off-phone, SIM-swap lock, Find My Device, LUKS + TPM | 05 T7 (attestations), 10 T6 | covered |
| §10.5 | adb only on localhost, never `-a`; three units as `jeeta-phone`; firewall by user | 05 T19/T20 | covered |
| §10.5 | Unit sandboxing (`ProtectSystem=strict`, `NoNewPrivileges`, writes only to evidence and state dirs); own user per container | 05 T19, 01b T17 | **partial** — 05 open defect: the units have no `StateDirectoryMode=`, so systemd creates the state dirs 0755 instead of 0700 |
| §10.5 | `unauthorized` and USB loss > 30 s → P1 | 03 T5 (`monitor.device-lost`, `monitor.device-unauthorized`) | covered |
| §10.6 | No real screenshots/dumps/numbers/customer text in test data or CI artefacts; sanitiser + pre-commit scan in plan 01's CI | 01c T9/T14/T15, 12 T11, 13 T2 | covered |
| §10.6 | Plans and spec never describe v1's live weaknesses in exploit detail | all plans (global constraint) | covered |

## §11 Data and migrations

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §11.1 | One PG16, DB + role per service; a service connects only to its own DB | 01b T12 | covered |
| §11.1 | Cross-service references only by id; real FKs inside a service | each service schema task (02 T6, 03 T2, 05 T2, 06 T1, 07 T2, 08 T7, 11 T1) | covered |
| §11.1 | Own `schema.prisma`, `prisma.config.ts`, generated client; repository access only in `adapters/outbound` | each service; 01c T12 (rule 5) | covered |
| §11.1 | `tenantId` in every row and every composite unique key; tenant-scope arch test per service | each service; 01c T7/T12 (rule 6) | **partial** — 01c's `RAW_SQL_RE` misses `$queryRawUnsafe<T>(` (type argument), so rule 6 is blind to most typed raw SQL (07 reviewer's cross-plan defect) |
| §11.1 | Shared tables by role (outbox, consumed_events, processed_commands, jobs, audit_log) | 01b T8, each service | covered |
| §11.1 | No cross-service transactions; consistency by outbox/inbox, idempotent commands, fence, reconcilers, DLQ | 01b, 06 T9, 07 T8, 08 T12, 11 T24 | covered |
| §11.2 | Every migration and seed as `migration.sql` + `down.sql`; idempotent up, scoped idempotent down | every plan with a schema (01b T12/T14, 02 T6/T17, 03 T2, 05 T2, 06 T1, 07 T2, 08 T7, 11 T1) | covered |
| §11.2 | Script seed (first operator) has a paired undo command | 02 T17 | covered |
| §11.2 | Rollback runner in `persistence-pg` deletes `_prisma_migrations` rows | 01b T7 | covered |
| §11.2 | Expand/contract rule; update script runs the just-applied `down.sql` before rolling back the image | 10 T5/T8/T22 | covered (rule documented, not machine-checked) |
| §11.2 | Three CI gates per service (both files; whole chain up → down ×2 → up with catalog snapshots; Prisma parity) | 01b T7/T14, 01c T15 | covered |
| §11.2 | Migration as a separate one-shot step that the monitor sees | 10 T8 (`migrate-<svc>` host jobs), 03 T22 | covered |
| §11.3 | Retention: turns/ledger forever; mail ledgers and phone intents 180 d; tombstones and erasure log forever; journal/evidence 30 d; attempts 90 d; audit 3 y; streams 72 h; outbox sent 24 h; consumed_events 7 d; processed_commands 30 d; monitor as §9.7; supervised retention jobs per service | 02 T17, 03 T18, 05 T13, 06 T11, 07 T10, 08 T12, 11 T34, 01b T8 | covered |

## §12 Deployment and operations

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §12.1 | Compose row: restart policy, healthcheck, init, stop grace, non-root, read-only root, bounded logs, digest pins | 01b T2/T17, every service image task, 10 T2 | covered |
| §12.1 | systemd row: `jeeta-adb` (pinned platform-tools, fixed HOME), `jeeta-appium`, `jeeta-phone` (`Restart=always`, `RestartSec=2`, no start limit, `WatchdogSec`, waits for first connection); pinned host Node 24 | 05 T19/T20, 10 T19 | covered |
| §12.1 | polkit rule (restart only jeeta-adb/jeeta-appium); udev rules for USB authorisation and hub power | 05 T19, 14 T7 | covered |
| §12.1 | Phone single build line from the CI image; update extracts and keeps the previous release | 10 T16/T18 | covered |
| §12.1 | Containerising the phone stack only after a 20/20 USB test in a container | — | deferred (spec condition; nothing builds it) |
| §12.1 | No container reaches the Docker socket, evidence dir or host loopback | 10 T2/T6 | covered |
| §12.2 | Owner hardware (machine with TPM, UPS incl. hub, Pixel 8a+ with 80 % cap verified 72 h, switchable hub, two numbers, three mailboxes) | roadmap owner list, 05 T23 (72 h cap), 14 T25 | covered |
| §12.3 | One-time phone set-up steps; `jeeta-phone doctor` + `--fix`; attestations re-asked every 90 days; readable settings checked continuously in K2 | 05 T7/T13/T21 | covered |
| §12.3 | Battery/thermal thresholds (not charging > 5 min P2; ≤ 30 % / ≥ 40 °C / severe P1); "telefon kapalı — elle açılmalı" | 05 T5/T12/T27, 03 | covered |
| §12.4 | No inbound port; Access + tunnel; Tailscale for SSH; outbound IMAP/adb only | 04 T16, 10 T6/T22 | covered |
| §12.5 | CI builds, tags and keyless-signs images; only v2 workflow + protected `jeeta2-*` tags valid | 10 T9/T15/T20/T23 | covered |
| §12.5 | No self-hosted runner on the machine | 10 T6 (audit A11) | covered |
| §12.5 | `update.sh`: operator-run only; tag → digests → verify → pull → one-shot migrations → ordered restart → ≤ 180 s green → else `down.sql` + previous images | 10 T5/T8/T19 | covered |
| §12.5 | Tags never start with `v` | 10 T1, 01c T15 | covered |
| §12.6 | Hourly `pg_basebackup` + daily `pg_dump`; restic 48/30/12; erasure log on its own path | 10 T4/T10/T19 | covered |
| §12.6 | Monthly automatic restore drill; quarterly clean-machine drill | 10 T11/T19, 14 T18 | covered |
| §12.6 | Restore order (cluster, RESTORE_HOLD before start, services close the gap, erasure re-applied, operator enables AI with step-up) | 10 T11/T17, 07 T9/T11/T14 | covered |
| §12.6 | Backup and drill as supervised host jobs with status files the monitor reads | 10 T4/T13, 03 T22 | covered |
| §12.6 | NATS streams and evidence never backed up | 10 T4 | covered |
| §12.7 | Power back → every service healthy and phone probe ready in 3 min, no human; verified by plan 14's drill | 14 T17/T19/T25 | covered |
| §12.8 | Runbooks: machine, phone, mailbox, daily, incident per ring, DLQ, app update window, migration rollback, restore, key rotation, 2FA recovery, global stop, account restriction + chat export, official API | 14 T20 (index + honesty test), 10 T22, 05 T21, 07 T15, 02 T17, 04 T16 | covered |

## §13 Test strategy

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §13.1 L0 | Architecture fitness every push | 01c T11–T15 | covered |
| §13.1 L1 | Domain unit tests with fake clock | every plan | covered |
| §13.1 L2 | Use cases with scripted fakes per port | every plan | covered |
| §13.1 L3 | Adapter contracts vs PG, NATS, GreenMail, emulator (fake messaging screen; mandatory when `services/phone/**` changes) | 01b, 01c T2, 05 T18, 11 T41 | covered |
| §13.1 L4 | Service component test | each service plan | covered |
| §13.1 L5 | Compose smoke: mail in → … → correct thread headers; IDLE; takeover races; global stop | 09 T16–T19 | covered |
| §13.1 L6 | Live probes in production | 09, 12, 13 | covered |
| §13.1 rule | One contract suite per repository port, against fake and PG | 01a T10, 01b T6/T8, every service | covered |
| §13.1 rule | One contract suite per channel gateway | 01c T5, 06 T21, 11 T39 | covered |
| §13.1 rule | Contract and smoke lanes fail, never skip, without infrastructure | 01a T10, 01c T10/T14/T15 | covered |
| §13.1 rule | Clock, ids, timers are ports from the first commit; 1 s tick tested by advancing a fake clock | 01a T2, 03 T14 | covered |
| §13.1 rule | Mail adapters take explicit connection config; GreenMail on a random loopback port; Dovecot if needed | 01c T2, 06 T14/T15 | covered (Dovecot judged unnecessary; STARTTLS via a scripted TLS server) |
| §13.1 rule | v1's 13 live-loop and 25 inbound scenarios ported; 47-item invariant list mapped item by item in plan 06 | 06 T22 (M-01…M-47 map) | **partial** — the 13 + 25 v1 scenarios are not individually mapped (06 coverage list) |
| §13.1 rule | First smoke = AI e-mail conversation end to end | 09 T19 | covered |
| §13.1 rule | WA/IG automation: unit tests on sanitised dumps, adapter on emulator, real only in production probes; no real account on the emulator | 11 T41, 12 T21, 13 T14 | covered |
| §13.2 1–4 | Imports, no clock/env/timer in core, no cross-service, no v1 | 01a T11, 01c T11 | covered |
| §13.2 5 | Single import site per service for SDKs (systemd notify exception) | 01c T12 (+ `mailparser` row, FIX-01c F2) | covered |
| §13.2 6 | Every tenant query carries `tenantId` | 01c T7/T12 | **partial** — see §11.1 row (regex blind to typed raw SQL) |
| §13.2 7 | Both migration halves present | 01c T7/T12 | covered |
| §13.2 8 | One Send-tap file; every device-mutating call takes a lease token | 01c T13, 11 T17 | covered |
| §13.2 9 | Core never branches on transport | 01c T13, 07 T16 | covered |
| §13.2 10 | Env schema ↔ compose/systemd template | 01c T8/T14 | **partial** — 01c open defect: a service in `SERVICE_NAMES` without `composition/config.ts` is skipped silently |
| §13.2 11 | No raw `href` from turn data; no `dangerouslySetInnerHTML` | 01c T13, 04 T17 | covered |
| §13.2 12 | No IMAP session for a PROBE mailbox in mail | 01c T12, 06 T20/T22 | covered |
| §13.2 13 | No real personal data in test data | 01c T9/T14 | covered |
| §13.2 | Detector test per rule; exemptions counted, list starts empty | 01c T6/T12/T14 | covered |
| §13.3 | `.github/workflows/v2-ci.yml`, `v2/**` filter, Node 24; lanes type-check+lint, arch, unit, contract, migration, compose smoke, console + Playwright, emulator; release job on `jeeta2-*` | 01c T15, 04 T24, 05 T18 / 11 T41 (emulator job per ADAPTATIONS-2), 09 T19, 10 T20 | covered |
| §13.3 | Tag trap: no `v*` tag | 01c T15, 10 T1 | covered |

## §14 Roadmap and milestones

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §14 | Contracts reconciled before plans; plan 01 as 01a/01b/01c; roadmap file | roadmap, 01a T4–T6 | covered |
| §14 rows 01–14 | Each row's deliverables | see the sections above; every row has a plan | covered |
| §14 M1 | Every ring and the phone visible each second | 04 T21/T23, 05 T15 | covered |
| §14 M1 | Container stopped (not restarted) → red in console ≤ 8 s | 04 T23 (auth SIGKILL) | covered |
| §14 M1 | Process killed 3 times in 10 min → Telegram P1 ≤ 60 s | 03 T4/T14 (unit and component only) | **partial** — no end-to-end or owner check on the real stack (03 T29/T30, 04 T23 silent) |
| §14 M1 | USB pulled → red ≤ 6 s | 05 runbook §8 check 1 | covered |
| §14 M1 | Machine powered off → dead-man alarm | 03 T30 owner check 6 (monitor stopped), 14 T17/T25 | covered |
| §14 M2 | Customer writes, AI replies in thread, takeover 0/100 in three races, probe proves the loop, backup restored | 09 T19/T20, 10 T21/T23 | covered |
| §14 M2 | At least one knowledge document uploaded from the console | 09 T15 (UI built) | **partial** — no owner check in 09 T20 Step 5 records it |
| §14 M2 | Before real traffic: KVKK transfer items | roadmap gate only | **missing** (see §10.4 (b)) |
| §14 M3 | Instagram DM; risk record before plan 05's experiments 2–6 | 12 T24/T32, 02 T15, 05 T22 | covered |
| §14 M4 | WhatsApp | 13 T21–T23 | covered (B2 logout row partial) |
| §14 M5 | Recovery ladder, power-loss drill, clean-machine drill, alert tuning, 72 h soak, key rotation, all runbooks | 14 | covered |
| §14 notes | Plans 12/13 may swap if Instagram Lite cannot be driven | roadmap decision gate, 05 T26 | covered |
| §14 notes | Each service plan builds its own retention job and its erasure half (06, 07, 08, 11) | 06 T11, 07 T10/T11, 08 T11/T12, 11 T28/T34 | covered |
| §14 notes | Selectors of 12/13 derived from recorded, sanitised dumps; plans describe the procedure | 12 T11–T13/T20–T21, 13 T2–T8/T13–T14 | covered |

## §15 Risks and experiments

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §15.1 R1–R18 | Each mitigation | R1 §10.3 rows + 14 T20; R2 11 T31; R3 11 T21; R4 03/14; R5 05/14 T20 (monthly look); R6 06 T5/T16; R7 03 T11; R8 06 T8/08 T3; R9 08 T18; R10 10/14; R11 08 T10; R12 09 T14 + runbook; R13 01c T9; R14 KVKK (missing, see §10.4); R15 T20 (deferred); R16 roadmap; R17 01a/01b; R18 05 T7/T21 | **partial** — R14 (KVKK) has no task; see §10.4 (b) |
| §15.2 Telefon | Notification text + stable id; `wa.me` in Business app + exact Turkish; `setValue` enables Send; IG Lite drivable | 05 T24/T25/T26 | covered |
| §15.2 Cihaz 7/24 | adb auth across reboot and 8 days; charge cap; apps start after lock-less reboot; USB power cycle recovers | 05 T23, 14 T16/T21–T25 | covered |
| §15.2 Platform | Least-privilege NATS users; exactly once after relay kill; SSE through the tunnel; 3-min power-loss recovery | 01b T1/T16, 04 T16 runbook owner checks, 14 T17 | covered |
| §15.2 E-posta | 45 s red + once-only catch-up; NOOP/EHLO tolerated; probe not in Junk; relays keep the header | 09 T20 owner checks 3–5 | covered |
| §15.2 Uyum | 0/100 takeover races; opt-out single ack; global stop 1 s | 07 T17, 09 T19/T20 | covered |
| §15.3 | Owner provisions and decisions (machine, phone, alert accounts, domain, backup repo, API key, mailboxes, **KVKK**, probe SIM/IG, Meta risk, official-API decision) | roadmap owner list; Meta risk 02/04/05; KVKK — no task | **partial** — KVKK item has no task; see §10.4 (b) |

## §16 Deliberately not done, extension points

| Ref | Requirement | Owner | Status |
|---|---|---|---|
| §16 | Multi-tenant, operator-started conversations, CRM/campaigns/ads/social/telephony/billing/sites/courses/MCP, v1 data migration, Meta official adapters, XOAUTH2, Sent-folder sync, marketing, groups, media sending, Kubernetes, Redis, metrics stack, iOS, evasion | roadmap "Deliberately not planned"; plan-level "deliberately not" lists (09 T20, 07 T19, …) | deferred (recorded) |
| §16 ext | Channel registry keyed by `(kind, transport)` | 01a T5, 07 T12 | covered |
| §16 ext | `NotificationSource` port (listener app) | 11 T10/T17/T43 | covered |
| §16 ext | `MailTransport` / `MailboxReader` ports; `SyncFolder` parameterised by folder | 06 T6/T9 | covered |
| §16 ext | `LlmPort` | 08 T10 | covered |
| §16 ext | Device registry supports several devices | 05 T2/T9 (per-device checks), 11 | covered |
| §16 ext | New service builds its projection from the owner's query interface | 07 (start-up queries pattern) | covered |

## Ek A — v1 lift map

| Target | Owner | Status |
|---|---|---|
| kernel, crypto | 01a T3/T8 | covered |
| persistence-pg, platform | 01b T3/T7/T8/T11 | covered |
| test-kit | 01a T10, 01c T2/T6 | covered |
| auth | 02 T3/T4/T13/T17 | covered |
| mail (outbound, inbound) | 06 T2–T5/T14 | covered |
| conversation | 07 T3/T8 | covered |
| agent | 08 T2/T3/T10 | covered |
| phone | 05 T8, 11 T2/T3 | covered |
| console | 04 T17/T18, 09 T11/T14 | covered |

---

## Counts

| Status | Rows |
|---|---|
| covered | 433 |
| partial | 26 |
| missing | 2 |
| deferred (recorded) | 4 |
| **total** | 465 |

The two **missing** rows are one requirement: the KVKK cross-border transfer (§10.4 (b)), which also appears in M2's acceptance (§14). Two partial rows (§15.1 R14, §15.3) point to the same item. Every partial and missing row is listed, with the task that should take it, in the return value's `gaps`.
