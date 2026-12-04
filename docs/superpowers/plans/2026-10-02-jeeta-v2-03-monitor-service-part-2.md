# Jeeta v2 monitor service (03) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build `v2/services/monitor`, the always-on supervisor that knows every link's state each second, turns breakage into one incident instead of an alarm storm, alerts the operator memory-first through Telegram → ntfy → independent e-mail (and an external dead-man switch) even while Postgres and NATS are down, watches dead letters and hop durations, runs the synthetic-probe framework, and serves the live board as `v2.monitor.live`, `GET /snapshot` and its SSE stream.

**Architecture:** A hexagonal NestJS-edge service. `src/domain/` holds pure, fake-clock-tested rules: the per-check state machine (K1 5 bad / ½ of 60 s / 30 good, K2 2 / 2, condition, single-sample, staleness), heartbeats and restart counting, the dependency graph, the incident book (join / wait / raise / split / resolve / NO_EVIDENCE), escalation, maintenance, the attention limiter, alert text, the dead-letter and hop indexes, probe schedule / evidence / failure classes and the 1-minute rollups. `src/application/` keeps the whole model in memory (`MonitorState`) and runs the 1 s `EvaluateTickUseCase`, the `AlertRouter`, the write-behind buffer (Postgres when up, a bounded spool file when not), the local state file and every command and query of contracts §6.6(c) through ports; adapters implement those ports (Postgres, files, Telegram, ntfy, SMTP, healthchecks.io, TCP/HTTP/NATS-monitoring/host samplers, the bus) and the composition root wires them with `@jeeta/platform` and `@jeeta/bus-nats`.

**Tech Stack:** Node 24.21.0, pnpm 12.8.1, TypeScript 6.0.3 (`strict`, `module: node20`, CommonJS output), zod 4.6.5, NestJS 11.2.7 (edge only), Prisma 7.10.0 + `@prisma/adapter-pg` 7.10.0 + pg 8.23.1, `@nats-io/*` 3.4.0 (only through `@jeeta/bus-nats`), nodemailer + `@types/nodemailer` at the versions plan 01b pins in the catalog (contracts §11.6 "Pinning"), Jest 30.5.2 + @swc/jest 0.2.39, PostgreSQL `postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea`, NATS `nats:2.15.0-alpine@sha256:ac8f88a6494bffc2c2a5289a0ca61cb28a9145c11ba5677cf24265d07f46d8d4`.

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §3 B2, B3, B6; §5.3; §6.1–§6.4; §7.6; §8.4; §9 (all); §10.1, §10.2, §10.4 (alarm channels carry no customer data), §10.6; §11.1–§11.3; §12.1, §12.5, §12.6 (status files); §13.1, §13.2) and
`docs/v2/contracts.md` (§0 D23–D25, D32, D33, D60, D65, D74, D103–D106, D206–D237, D240; §1; §2; §3.2–§3.6, §3.8, §3.9; §5.3–§5.9; §6.0; §6.6 (all); §7.5; §8 (monitor part), §8.11, §8.12; §9.1, §9.3–§9.5; §10.2; §11 Toolchain)

**Depends on:** `2026-10-02-jeeta-v2-01a-foundation-workspace-libs.md`, `2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md`, `2026-10-02-jeeta-v2-01c-foundation-arch-testkit-ci.md` (all three finished: the workspace and `jest.base.cjs`, `@jeeta/kernel`, the generated `@jeeta/contracts` with `pnpm contracts:extract` / `contracts:check`, `@jeeta/crypto`, `@jeeta/bus` with plan 01b's `consumeDeadLetters` (its B2), `@jeeta/bus-nats`, `@jeeta/persistence` + `@jeeta/persistence-pg` with the `jeeta-migrate-down` / `jeeta-migration-roundtrip` CLIs, `@jeeta/platform`, `@jeeta/test-kit` with `startPostgres`, `createTestSchema`, `startNats`, `startGreenMail`, `readMailbox`, `describeRepositoryContract`; `v2/deploy/compose/compose.yaml` with `postgres`, `nats`, `nats-provision`; the role and database `v2_monitor` from `v2/deploy/postgres/init/010-monitor.sql`; the nodemailer pin of the catalog).

**Plan parts (PLAN-RULES 18):** this plan is about 13,000 lines, so it is split in three files with this same header: `2026-10-02-jeeta-v2-03-monitor-service.md` (part 1: Tasks 1–12, the package, the schema and the pure domain), `2026-10-02-jeeta-v2-03-monitor-service-part-2.md` (Tasks 13–19: ports, the in-memory model, every use case, the Postgres adapters) and `2026-10-02-jeeta-v2-03-monitor-service-part-3.md` (Tasks 20–30: the remaining adapters, the composition root, the images, the component and end-to-end tests, verification). Execute them in order.

## Global Constraints

- Branch `feat/v2-03-monitor-service`; never commit on `main`. Commits are plain conventional commits, scope `v2-monitor` (e.g. `feat(v2-monitor): …`; one `feat(v2-bus)` in Task 1 when 03-A1 is applied, one `chore(v2-contracts)` in Task 5), with **no** AI/Claude trailer, footer, co-author or marker of any kind.
- v1 is read-only: nothing under `backend/`, `frontend/`, `desktop/`, `.github/workflows/{ci,deploy,cutover,release-desktop}.yml` or `docker-compose*.yml` changes. This plan lifts no v1 file (see "Deliberately not in this plan").
- Every command runs from `v2/` unless the step names another directory. Behind a TLS-inspecting proxy only: `export NODE_EXTRA_CA_CERTS=/etc/ssl/certs/ca-certificates.crt` (contracts §11 e.1).
- Versions: only `catalog:` / `workspace:*` dependencies; never `latest`, never a caret (D48). This plan adds no new catalog entry.
- Hexagonal: `src/domain/**` and `src/application/**` import only their own layers, `@jeeta/kernel`, `@jeeta/contracts` (root entry), `@jeeta/bus`, `@jeeta/persistence`; no NestJS, Prisma, NATS, nodemailer, `node:*`, `Buffer`, `zod`, `process`, `Date.now()`, `new Date()` without arguments, `setTimeout`, `setInterval`. Time comes from `Clock`, ids from `IdGenerator`, timers from `Scheduler` (spec §6.1, §13.2 rules 1–2).
- Ages, timeouts and the tick use `Clock.monotonicMs()`; the wall clock only for display, stored timestamps, persisted schedules and cross-process comparisons (reporter `observedAt`, hop `at`) (spec §6.4, contracts §1.2, C15). An incident's escalation and reminder times are such persisted schedules: they must survive a restart, so they compare its stored `alertedAt` / `lastNotifiedAt` with the wall clock — the exception spec §6.4 names ("monitörün yükseltme ve hatırlatma saatleri"), not a defect.
- The tick is 1 s (`MONITOR_TICK_MS`), self-rescheduling and overlap-guarded through `startTicker` — never `@Cron` (spec §7.6). Warm-up is 60 s (`MONITOR_WARMUP_MS`) after the monitor's own start only; a service restart opens no warm-up (spec §9.3).
- Heartbeats: stale after 3 s (`HB_STALE_MS`, yellow), down after 5 s (`HB_DOWN_MS`), up again after 3 consecutive beats (`HB_UP_BEATS`, D60); `monitor.service-down:<svc>` (P1) once the heartbeat is down > 60 s (`SERVICE_DOWN_P1_AFTER_MS`, D240). Watched services: `auth`, `mail`, `conversation`, `agent`, `phone`, `gateway`.
- State machine (`STATE_MACHINE`): K1 down on 5 consecutive bad or > ½ bad of the last 60 s (≥ 10 samples), up on 30 good; K2 2 / 2; from `unknown` one good → up; `SINGLE_SAMPLE_DOWN` (`mail.imap-session`, `monitor.probe-imap`, `phone.device` absent/unauthorized/offline); a sample older than 2c → `unknown` (`SAMPLE_STALE_FACTOR`); `unknown` never condemns and never resolves; a P1 check `unknown` > 10c → P2 `NO_EVIDENCE` (K3 exempt) (spec §9.1, §9.3, D214).
- Restarts: > 1 in 5 min → P2, ≥ 3 in 10 min → P1 (`RESTARTS`); subjects = the seven services + `adb` + `appium` (D227).
- Incidents: one unresolved per (root, reason); children of a down ancestor join it (no alert of their own), a child of a troubled ancestor waits `JOIN_GRACE_MS` (10 s), a member still down `CHILD_SPLIT_AFTER_MS` (2 min) after its root recovered opens its own (spec §9.3).
- Alerts are sent **before** anything is persisted (spec §7.6). P1: Telegram → ntfy (+10 min) → e-mail (+30 min) until acked, counted from `alertedAt`; reminder every 30 min until resolved; never silenced but for planned phone work (below); a P2 raised to P1 starts the ladder again from the raise and drops a prior ack (spec §9.4, 03-A10). P2: Telegram, reminder every 4 h until acked. P3: daily digest at `MONITOR_DIGEST_HOUR`. A delivery that is non-2xx or exceeds 10 s fails over at once (`ESCALATION`, D215).
- Alert text carries codes and ids only — no customer data, no address, no link but `MONITOR_CONSOLE_URL` (spec §9.4, §10.4). Telegram messages have no `parse_mode`.
- Operator notifications from `conversation.attention-requested`: ≤ 1 per conversation and ≤ 20 per rolling hour, the excess summarised once (`ATTENTION_LIMITS`, D217).
- Maintenance: listed checks only, P2/P3 only, start within [now − 1 min, now + 24 h], end ≤ 2 h after start, > 1 h needs step-up (`MAINTENANCE`, D218). The one P1 exception is planned phone work: a window may also list and silence `monitor.service-down:phone` and `phone.*` (spec §9.4, 03-A10); nothing else P1.
- Dead-man (healthchecks.io): ALIVE from the end of the tick at most every 30 s, only when the last 30 ticks ran, every watched heartbeat is up or down and `monitor.alerting` is up; `/fail` on ≥ 3 starts in 10 min or no working channel; EMAIL / WHATSAPP / INSTAGRAM pinged after every PASSED run of the kind (`DEADMAN`, spec §9.4, B6).
- Probes: cadences `PROBE_CADENCE_MS`; one run per kind at a time; retry once at once then every 5 min, at most 12 (`PROBE_RETRY`); e-mail traffic ≤ 5 % of `MONITOR_PROBE_EMAIL_DAILY_SEND_LIMIT`; no run while `sendsHalted`, `aiMode ≠ ON`, control unknown, unconfigured or the account's AI is off — K3 then `unknown` and the evidence age raises nothing (spec §7.6, §9.1, D213).
- Memory first: transitions, incidents, alerts, probe runs, rollups and audit rows go to the write-behind buffer → `v2_monitor` while Postgres is up, the spool file (≤ `SPOOL_MAX_BYTES` = 50 MiB) while it is not; `state.json` atomically ≤ 1/s and at once on transitions, incident and channel changes and new dead letters; at disk ≥ 95 % spool appends and rollups stop (spec §7.6, §9.7, D221).
- The monitor has no `outbox` and no `jobs` table; its five events are published best-effort after the alert, from a bounded in-memory queue (1,000 events, retried every 5 s) (contracts §6.6(d)).
- The monitor reads no customer text: it consumes only `conversation.attention-requested`, `mail.probe-marker-missing`, the metadata-only DLQ records, heartbeats and hop marks; it holds no read-by-sequence grant and no Docker socket (spec §6.3, §9.5, D105).
- HTTP on 4160: `/health/live`, `/health/ready` (readiness = `monitor.tick` only), `/metrics`, `GET /snapshot`, `GET /snapshot/stream` (SSE, `retry: 2000`, last state wins, ≤ `MONITOR_SNAPSHOT_STREAM_MAX_CLIENTS`) (contracts §6.6(g)).
- Secrets only as 0400 files (`*_FILE`), sealed with the `MONITOR_SECRET_KEYS_FILE` ring, AAD `{tenantId, 'monitor', <table>, 'sealed', <row id>}` (spec §10.2, D40).
- Retention (ticker `monitor.prune`, hourly, only while `monitor.db` is up): transitions, rollups and alerts 90 days, probe runs 30 days, incidents never, `consumed_events` 7 days, `processed_commands` 30 days, `audit_log` 3 years (spec §9.7, §11.3).
- Tests that need Docker, Postgres, NATS or GreenMail **fail, never skip** when the infrastructure is missing (spec §13.1). Every test container is labelled `jeeta-v2-test=1` and publishes on `127.0.0.1` only.
- The repository is public: test data is synthetic only — addresses under `example.com` / `example.org` / `example.net`, no real token, chat id, phone number, screenshot or customer text (spec §10.6).

## Review Focus

1. **Postgres and NATS down together** — a P1 must still reach the first alert channel within 10 s (memory first), nothing may be lost, and a restart must not alert the same incident twice: `test/component/memory-first.component.spec.ts` (Task 28), `src/application/use-cases/snapshot-and-restore.use-case.spec.ts` "spools while Postgres is down …" and "Postgres back but behind …" (Task 18), `test/contracts/monitor-store.contract.ts` "a row the database refuses" (Task 13, Task 19).
2. **Alarm storm instead of one incident** — NATS down must give one incident that every heartbeat, both NATS ports, `/jsz`'s consumer checks and every check below them join; Postgres down one incident that every `<svc>.db`, every readiness failing on it and every check a service samples from its own database join, with no `NO_EVIDENCE` P2 for the latter (03-A9); a dead service's ports, readiness and P1 child join its heartbeat: `src/domain/incidents/incident-book.spec.ts`, `dependency.spec.ts` (Tasks 5, 6) and `src/application/use-cases/evaluate-tick.use-case.spec.ts` (Task 14).
3. **A false green** — a stuck sampler must go `unknown` (grey) at 2c, a flapping port must turn red by the window rule, `unknown` must never resolve an incident: `src/domain/checks/state-machine.spec.ts` (Task 3), `incident-book.spec.ts` (Task 6).
4. **Customer data or a foreign link in an alert** — every alert kind is rendered and checked for `@`, long digit runs and any link outside the console origin; attention notices carry ids and codes only: `src/domain/alerts/alert-text.spec.ts` (Task 8), `src/application/use-cases/commands.use-case.spec.ts` (Task 16), `test/component/monitor.e2e.spec.ts` (Task 29).
5. **A probe while sends are halted or AI is off, or a spurious P1 after the halt is lifted** — `src/domain/probes/probes.spec.ts` (Task 11) and `src/application/use-cases/probes.use-case.spec.ts` (Task 17).

## Contract additions

These are changes to `docs/v2/contracts.md` this plan needs, in the document's own form. 03-A1 completes plan 01b's bus (Task 1 applies it only where plan 01b did not); 03-A7 and 03-A9 change the generated `@jeeta/contracts` package, so Task 5 applies them to the document and regenerates; the others describe the monitor's own files and are implemented by the tasks named, and Task 30 lists them again for the document's owner.

**03-A1 — §3.3 `@jeeta/bus` / `@jeeta/bus-nats`: dead-letter I/O for the monitor.** `MessageBus.consume()` parses every body as an event envelope, but `V2_DLQ` carries metadata-only `DlqRecord`s (§5.4), and no `MessageBus` method publishes on `v2.sys.dlq.monitor` (the advisory copies of D106). Plan 01b already adds the first method (its contract addition B2); the second is new:

```ts
// v2/libs/bus/src/message-bus.ts — interface MessageBus (and class InMemoryBus, createNatsBus)
/** Plan 01b B2: the monitor's durable `monitor--dlq` (§5.3); bodies parsed with DlqRecordSchema — not parseEvent; an
 *  unparsable record is acked and dropped (a dead letter is never dead-lettered); a thrown handler naks. */
consumeDeadLetters(handler: DeadLetterHandler, opts?: { gate?: () => boolean }): Promise<ConsumerSubscription>;
/** 03-A1, monitor only (D106 advisory copies): validates `record` with DlqRecordSchema and publishes it with JetStream on
 *  v2.sys.dlq.<own service> with Nats-Msg-Id "<record.consumer>:<record.seq>" (the runner's id for the same message, so
 *  the duplicate window absorbs a race); resolves with the PubAck; rejects while disconnected or on a failed publish. */
publishDeadLetter(record: DlqRecord): Promise<PublishAck>;
```

`InMemoryBus.publishDeadLetter` appends the record to `dlq()` and to `V2_DLQ` exactly like a runner-written record, so the `monitor--dlq` consumer of the same `InMemoryBusNetwork` receives it once.

**03-A2 — §6.6(e): building alert channels from their sealed configuration, and the Telegram ack feed** (`v2/services/monitor/src/application/ports/alert-channel.port.ts`, appended after `AlertChannel`; `DeadmanPinger` moves to `deadman.port.ts`):

```ts
type SetChannel = RpcRequest<'v2.monitor.cmd.set-alert-channel'>;
/** The `config` of MonSetAlertChannelRequest for one kind (the plaintext of alert_channels.sealed). */
export type AlertChannelConfig<K extends SetChannel['kind']> = Extract<SetChannel, { kind: K }>['config'];
export interface TelegramUpdate { updateId: number; chatId: string; text: string | null }
/** Spec §9.4: acks come from Telegram by long poll (outbound only, no tunnel). */
export interface TelegramAckSource {
  getUpdates(offset: number | null, timeoutSec: number, signal: AbortSignal): Promise<Result<TelegramUpdate[], AppError>>;
  reply(chatId: string, text: string): Promise<Result<void, AppError>>;
}
export interface AlertChannelFactory {
  telegram(cfg: AlertChannelConfig<'TELEGRAM'>): AlertChannel & TelegramAckSource;
  ntfy(cfg: AlertChannelConfig<'NTFY'>): AlertChannel;
  /** verifyLogin: SMTP connect + EHLO + STARTTLS + AUTH + QUIT, no message (set-alert-channel's check). */
  email(cfg: AlertChannelConfig<'EMAIL'>): AlertChannel & { verifyLogin(): Promise<Result<void, AppError>> };
  deadman(cfg: AlertChannelConfig<'DEADMAN'>): DeadmanPinger;
}
```

Wire formats (contracts §6.6(h) "Alert payload"): Telegram `sendMessage` `{ chat_id, text, disable_notification: false, disable_web_page_preview: true }` with no `parse_mode` (every alert and operator notification rings; only the plain-text ack replies are sent with `disable_notification: true`). ntfy is published as JSON to `<serverUrl>` — `{ topic, title, message, priority, click, tags }` — instead of `POST <serverUrl>/<topic>` with `Title` / `Priority` / `Click` headers, because the Turkish title (`ı`, `ş`, `ğ`) is not a valid HTTP header value (Node's `fetch` refuses it and ntfy would need RFC 2047); `priority` is 5 for P1 and 4 otherwise, `click` is the console link. A failed delivery or check returns `COMMON_TIMEOUT` (no answer in 10 s) or `COMMON_INTERNAL`, both with `details.errorCode` = `'HTTP_<status>' | 'TIMEOUT' | 'SMTP_<code>' | 'NETWORK' | 'BAD_RESPONSE'` (`BAD_RESPONSE`: a 2xx answer that is not the provider's success shape, e.g. Telegram `ok: false`) and `details.durationMs` — the value written to `alerts.errorCode`; no new error code. The comment "bounded by ALERT_DELIVERY_TIMEOUT_MS" of §6.6(e) means `ESCALATION.deliveryTimeoutMs` (that constant does not exist).

**03-A3 — §6.6(e) `MonitorHistoryStore` and `Spool`: the write outcome, and no row may wedge the spool.**

```ts
// history-store.port.ts — changed and added members
/** orphans: rows that lost a missing parent (inserted with the reference null, or a probe step skipped). rejected: rows
 *  the database refused (SQLSTATE class 22 or 23), left out of the batch. */
export interface WriteOutcome { orphans: number; rejected: number }
/** Idempotent (the spool replays through it); rejects only when the database cannot be reached, never for one bad row.
 *  Memory is the authority: an unresolved incident resolves a stale unresolved twin of the same (root, reason) and a
 *  RUNNING probe run aborts a left-over RUNNING run of its kind, so the partial unique indexes never block a batch. */
writeBatch(records: ReadonlyArray<HistoryRecord>): Promise<WriteOutcome>;
/** Every probe run a crashed process left RUNNING becomes ABORTED (finishedAt = at). Called by the restore step. */
abortRunningProbeRuns(tenantId: string, at: Date): Promise<number>;
// local-state.port.ts — Spool.drain's writer reports its outcome
drain(write: (batch: ReadonlyArray<HistoryRecord>) => Promise<WriteOutcome>): Promise<{ replayed: number } & WriteOutcome>;
```

§6.6(f) `monitor.write-behind` gains the metric `rejectedTotal`, and is also `down` when `rejectedTotal` grew in the last 60 s (a refused row is a bug and pages like a dropped one). A spool line that fails its row schema on replay counts as rejected.

**03-A4 — §6.6(e) `ProbeScenario`: a readiness hook.** `readiness(): Promise<'READY' | 'NOT_CONFIGURED'>`. The scheduler pauses a kind with `NOT_CONFIGURED` while no scenario is registered for it or its scenario is not ready (the e-mail scenario of plan 09 is ready only with a verified probe mailbox, the PROBE mailbox registered in mail and the marker key delivered).

**03-A5 — §6.6(f): where the monitor's checks are evaluated.** The `HealthRegistry` holds the standard checks (`monitor.db`, `monitor.bus`, `monitor.clock-step`), `monitor.tick` (the readiness check) and the IO samplers (`monitor.tcp`, `monitor.http-ready`, `monitor.nats`, `monitor.js-consumer`, `monitor.disk`, `monitor.disk-critical`, `monitor.memory`, `monitor.host-temp`, `monitor.host-network`, `monitor.time-sync`, `monitor.host-job`). Every other check of §6.6(h) — heartbeat, service-down, restarts, crash-loop, dlq, dlq-critical, hop-latency, alert-channel, alerting, the derived checks, the K3 probe checks, deadman, write-behind, retention — is computed each tick by `EvaluateTickUseCase` from the in-memory model (`application/computed-checks.ts`). Both sets are samples of reporter `monitor` and are published together on `v2.sys.hb.monitor` as the monitor's view (state-machine states). The watched heartbeats are the six services other than the monitor ("(7, not monitor)" in the samplers table means six).

**03-A6 — §6.6(h): behaviours this plan decides.**

| Point | Decision |
|---|---|
| Incident severity | the highest of root and members ever seen while unresolved; it never drops (a sent escalation is never contradicted) |
| `unknown` sample | makes the check `unknown` at once and keeps both streaks and the window |
| Monitor's own restarts | every start in `starts.json` except the oldest is a restart of subject `monitor` |
| DLQ checks | `monitor.dlq:<s>` and `monitor.dlq-critical:<s>` exist for every service that owns a consumer (conversation, agent, mail, phone, monitor, gateway) |
| Suppressed decision without an attempt | an `alerts` row on channel `TELEGRAM`, status `SUPPRESSED`, reason `MAINTENANCE` |
| `lastNotifiedAt` | the time the last notice was decided (set before delivery so the next tick never repeats it); "Düzeldi" goes to the channels `0..escalationStep` |
| Attention of a probe conversation | `isProbe: true` sends no operator notification (the probe run reports its own failure) |
| `CONTROL_UNKNOWN` | a `v2-control` key never answered by `kvPoll`, or the bus disconnected for more than 10 s |
| Text first lines | OPENED `[Pn] <title> · <REF>`; RAISED / ESCALATED / REMINDER the same + ` (yükseltildi)` / ` (onaylanmadı)` / ` (hatırlatma)`; RESOLVED `[DÜZELDİ] <title> · <REF>` + `Süre: <n> dk`; DAILY_DIGEST `[Günlük özet] Son 24 saat`; TEST `[Deneme] Jeeta v2 alarm kanalı: <channel>` |
| Telegram ack replies | `Onaylandı: <REF>` / `Açık olay bulunamadı: <REF>` |
| Unknown check id from a reporter | shown with a fallback K1 row of severity P3 (never pages) |
| Daily digest after a restart | the last-sent day is memory only; a restart inside the digest hour may send it twice |
| `v2.monitor.cmd.set-probe-mailbox`, the probe marker key | plan 09 (with the e-mail probe scenario); until then that subject has no responder (`BUS_UNAVAILABLE`) and `q.alert-channels` reports `probeMailbox.configured: false` |
| Event payloads | the five events carry the views of §(c) (`IncidentView`, `ProbeRunView`, `AlertView`), validated with `parseEvent` before they are queued; an invalid one is dropped and counted |
| Recovery and redrive keys | L1 recovery commands carry `heal:<checkId>:<action>:<incidentId \| none>:<n>` as the idempotency key; the downstream redrive carries the operator command's key |
| Event envelopes | actor `{kind: 'system', id: 'monitor:supervisor'}`, `monitor:probe` for `monitor.probe-run-finished` (§(d)); `correlationId` = the run id for probe events, else the event's own (new UUIDv7) id |
| First snapshot | `start()` builds one snapshot from the restored state before any subject is served or the HTTP port listens, so `q.snapshot` and `GET /snapshot` always answer; a `503` of `GET /snapshot` (no body contract) can only come before that; the stream's `503` over `MONITOR_SNAPSHOT_STREAM_MAX_CLIENTS` has an empty body |
| Restore while Postgres is behind | when Postgres answers at start but the spool is not empty, checks, unresolved incidents and probe evidence come from `state.json` (Postgres has not seen the newest history); alert channels and maintenance windows still come from Postgres; the spool is replayed by the first flush, not by the restore |
| Attention limiter and redelivery | the limiter is consulted only after the `consumed_events` claim committed, so a failed commit (the event comes again) does not spend the conversation's one notice of the hour |

**03-A7 — §6.6(h) `DEPENDENCY_GRAPH`: what NATS and Postgres take down joins their incident.** Without these edges a stopped NATS container opens, beside the NATS P1, a P2 for the monitor's own `monitor.bus`, one P2 per JetStream consumer (`monitor.js-consumer:<c>`, twelve: every `/jsz` read fails) and one for `monitor.tcp:nats-monitor`; and a Postgres outage opens one P2 per `monitor.http-ready:<svc>`, because `<svc>.db` is a readiness check of every service with a database (§3.5 `registerStandardChecks`) — the storm spec §9.3 forbids ("NATS düştüyse yedi servis ayrı ayrı alarm üretmez"). Insert after the line `  { parent: 'monitor.nats', child: 'monitor.heartbeat', link: 'any' },                  // nats → every heartbeat`:

```ts
  { parent: 'monitor.nats', child: 'monitor.bus', link: 'any' },                        // the monitor's own bus check joins the NATS incident (03-A7)
  { parent: 'monitor.nats', child: 'monitor.js-consumer', link: 'any' },                // /jsz is NATS's own endpoint: its consumer checks join the NATS incident (03-A7)
  { parent: 'monitor.tcp:nats-client', child: 'monitor.tcp:nats-monitor', link: 'any' }, // 4222 and 8222 are one NATS process (03-A7)
  ...(['auth', 'mail', 'conversation', 'agent'] as const)
    .map((s): DependencyEdge => ({ parent: `${s}.db`, child: `monitor.http-ready:${s}`, link: 'any' })),     // <svc>.db is a readiness check: a database outage fails /health/ready (03-A7)
```

**03-A8 — §9.5 compose template: the monitor does not wait for its migrate step or for `nats-provision`.** The template gates every application container on `<svc>-migrate` (`service_completed_successfully`) and `nats-provision`. For the monitor that would mean no alert at all while Postgres or NATS is broken — exactly when it is needed (spec §6.4, §7.6: the monitor must run without either). The `monitor` service therefore has `depends_on: { monitor-migrate: { condition: service_started } }` only (ordering, no gate). Until its schema exists the monitor's writes fail as "database not reachable" (SQLSTATE 42P01 is not a row refusal), so they spool and replay later, and the restore falls back to `state.json`.

**03-A9 — §6.6(h) `DEPENDENCY_GRAPH`: a service's database → every check sampled from it (spec §9.3 "`<servis>.db` → o servisin kendi veritabanından örneklenen her denetim (Postgres düşerken bu denetimler ayrı "kanıt yok" alarmı üretmez)").** Without it a Postgres outage turns every P1 check a service samples from its own database (`mail.outbound`, `mail.inbound-forward`, `phone.inbound-forward`, and through `conversation.inbound` the B5 grading `monitor.b5-overdue`) `unknown`, and each opens a `NO_EVIDENCE` P2 ten cadences later, because the exemption looks only at down ancestors and no edge led from those checks to Postgres. In the `ts` block that defines `DependencyLink`, after the line `  | 'business-mailbox';         // monitor.probe*:EMAIL… → mail.imap-session:<BUSINESS mailbox id>` the union gains one member (that line's `;` moves to the new last line):

```ts
  | 'db-backed';                // child '*': a check whose pattern is in DB_SAMPLED_CHECKS — or a derived check whose source is — → <service of that pattern>.<parent> (parent 'db')
```

after the `DependencyEdge` interface:

```ts
/** Checks a service samples from its own database (spec §9.3; plan 03 03-A9): when that database is down they are
 *  `unknown` and join its incident instead of opening NO_EVIDENCE. Patterns; the service is the part before the first
 *  '.'. Each service plan confirms its own rows (a sampler that reads the service's database). */
export const DB_SAMPLED_CHECKS: ReadonlyArray<string> = [
  'mail.outbound', 'mail.inbound-forward',
  'conversation.control', 'conversation.outbound', 'conversation.inbound', 'conversation.erasure',
  'agent.attempts',
  'phone.intents', 'phone.inbound-forward',
];
```

and in `DEPENDENCY_GRAPH`, directly after the line `  ...DB_SERVICE_NAMES.map((s): DependencyEdge => ({ parent: 'monitor.tcp:postgres', child: `${s}.db`, link: 'any' })),`:

```ts
  { parent: 'db', child: '*', link: 'db-backed' },                                      // <svc>.db → every check sampled from that service's own database (03-A9)
```

The NO_EVIDENCE rule of §(h) "Incidents" gains: a `P1` check `unknown` longer than 10c whose ancestor is `down` joins that ancestor's incident as a member (no severity change) and opens no `NO_EVIDENCE` incident (spec §9.3 "üst düğüm düşükken alt düğümler onun olayına eklenir").

**03-A10 — §6.6(h) "Maintenance" and "Alerts": planned phone work, a raise to P1, and what the P1 ladder counts from (spec §9.4).** The sentence "`P1` is never silenced" becomes: "`P1` is never silenced, with one exception — planned phone work (a recording session or a drill on the real app, while the phone service is stopped): a window may list `monitor.service-down:phone` and `phone.*` checks (any other `P1` check is `MONITOR_INVALID_WINDOW` `{ reason: 'P1_CHECK' }`); a `P1` incident is then silenced only while every check of it (root and members) is listed by an active window, every `P1` check among them is one of those, and at least one is." "Alerts" gains: "A `P2` incident raised to `P1` starts the ladder again from the raise and a prior ack falls away: the raise sets the state `OPEN`, clears `ackedAt` / `ackedBy` / `ackSource` / `ackNote`, sets `escalationStep` and `reminderCount` to 0, and the router sets `alertedAt` to the raise time. The P1 ladder (ntfy at `alertedAt` + 10 min, e-mail at + 30 min) counts from `alertedAt`; a first notice a maintenance window held back sets it again when it goes out. `alertedAt` stays non-null once set, so a restart never alerts the incident again." The escalation and reminder times are wall-clock comparisons of stored times on purpose: they are the persisted timers spec §6.4 names ("monitörün yükseltme ve hatırlatma saatleri"), subject to clock-step protection.

**03-A11 — §6.6(h) `DERIVED_CHECKS`: `monitor.device-lost` pauses while the recovery ladder itself takes the phone away (spec §10.5 "Kurtarma merdiveninin kendi başlattığı USB güç döngüsü ve cihaz yeniden başlatması sırasında bu sayaç en çok 180 saniye duraklar; kurtarma başarısızsa P1 yine gider").** The monitor reads plan 14's C14-4 metrics `recovery.activeRung` (a rung or null) and `recovery.activeRungAgeMs` (a number or null: milliseconds since that rung started, on the phone's monotonic clock) on `phone.device:<dev>` (plan 14 Task 5 `RecoveryLadder.metrics()`, merged into `phone.device` by its Task 6). While the rung is `USB_POWER_CYCLE` or `REBOOT_DEVICE` and its quiet window — 60 s for `USB_POWER_CYCLE`, 180 s for `REBOOT_DEVICE`, opened `recovery.activeRungAgeMs` before the sample — is still open, the 30 s count of `monitor.device-lost:<dev>` stops — for at most 180 s in one spell of the condition — and then goes on, so a failed recovery still pages P1; a monitor that first sees the rung late (a restart mid-reboot), or a sample that still names it after its window, pauses only what is left of the window. The rule is data of the domain (`DERIVED_PAUSES` in `domain/checks/derived.ts`): `{ check: 'monitor.device-lost', metric: 'recovery.activeRung', ageMetric: 'recovery.activeRungAgeMs', windows: { USB_POWER_CYCLE: 60_000, REBOOT_DEVICE: 180_000 }, maxMs: 180_000 }`. Until plan 14 publishes the metrics they are absent and nothing pauses.

**03-A12 — §6.6(c) `set-alert-channel`: the independence check when the business mailbox is not known (spec §9.4 "iş posta kutusundan farklı bir sağlayıcıdan e-posta").** When the monitor has not read the business mailbox from mail yet (`ProbeTargets.email()` never answered), an `EMAIL` channel is stored with `verified: false` and `verifyErrorCode` / `lastErrorCode` `INDEPENDENCE_UNCHECKED` (a failed SMTP login's own code wins), and `monitor.alert-channel:EMAIL` is `unknown` with detail `INDEPENDENCE_UNCHECKED`: the check never passes unchecked. It runs again once at start and after every `monitor.targets` refresh (`TARGETS_REFRESH_MS`, 60 s): a business mailbox on another provider (or none) hands the check back to the channel's own health, sampled at once with a self-check (EHLO + STARTTLS + QUIT) when the answer has just become independent; one that shares the alert e-mail's SMTP host or a `from` / `to` domain makes `monitor.alert-channel:EMAIL` `down` with detail `MONITOR_NOT_INDEPENDENT` (P2). The monitor does not consume `mail.mailbox-registered` for this: `monitor--mail` filters `mail.probe-marker-missing` only (§5.3), and the targets refresh reads the same registration through `v2.mail.q.mailboxes` within 60 s.

---

## File map

All paths are under `v2/` unless they start with `docs/`. `S` = `services/monitor`.

| File | Responsibility |
|---|---|
| `docs/v2/contracts.md` | 03-A7 applied (Task 5); 03-A1 text added to §3.3 when plan 01b did not (Task 1) |
| `libs/contracts/src/monitor/supervision.ts` | regenerated by `pnpm contracts:extract` (Task 5) |
| `libs/bus/src/message-bus.ts`, `libs/bus/src/in-memory-bus.ts`, `libs/bus-nats/src/bus.ts`, `libs/bus/src/publish-dead-letter.spec.ts` | 03-A1 `publishDeadLetter`, only when plan 01b did not add it (Task 1) |
| `tsconfig.json`, `tsconfig.build.json` | references to `services/monitor` |
| `S/package.json`, `S/tsconfig.json`, `S/tsconfig.build.json`, `S/jest.config.cjs`, `S/jest.contract.config.cjs` | the package, its type-check/build pair, the unit and contract lanes |
| `S/src/composition/config.ts` | `MonitorEnvSchema` — contracts §6.6(a) verbatim |
| `deploy/env/monitor.env.example` | the env template (fitness rule 10) |
| `S/prisma.config.ts`, `S/prisma/schema.prisma`, `S/prisma/migrations/migration_lock.toml` | Prisma 7 config and the models of §6.6(b) + the shared `ConsumedEvent`, `ProcessedCommand`, `AuditLog` |
| `S/prisma/migrations/20261002000000_baseline/{migration.sql,down.sql}` | the reversible baseline (D46): tables, partial unique indexes, the window CHECK, one CHECK per enum column, the append-only trigger |
| `S/src/adapters/outbound/persistence/prisma-client.ts` | `createPrismaClient(connectionString, { max, schema? })` of contracts §9.2 / D82 (the only import site of the generated client) |
| `S/test/contracts/schema.pg.contract.spec.ts` | database rules on a real PostgreSQL 16 |
| `S/test/arch/monitor-architecture.spec.ts` | the service's architecture-fitness test |
| `S/src/domain/checks/{check-id,state-machine,heartbeats,derived,sampler-evaluators}.ts` | catalog lookup, the per-check state machine and staleness, heartbeats and restart counting, derived checks, the sampler evaluators |
| `S/src/domain/incidents/{dependency,incident-book}.ts` | the dependency graph resolution and the incident book (join, wait, raise, split, resolve, NO_EVIDENCE) |
| `S/src/domain/alerts/{escalation,maintenance,attention-limiter,alert-text,supervision-signals,independence}.ts` | escalation and failover, maintenance windows (with the planned-phone-work exception), the attention limits, the Turkish alert text, tick / channel / dead-man / digest signals, the alert e-mail's independence |
| `S/src/domain/dlq/dlq-index.ts`, `S/src/domain/hops/hop-index.ts`, `S/src/domain/history/rollup.ts` | the dead-letter index (D237), the 15-minute hop window, the 1-minute rollups |
| `S/src/domain/probes/{probe-schedule,probe-evidence,failure-class}.ts` | the probe scheduler rules, the evidence book and the failure classes |
| `S/src/application/ports/*.ts` | the ports of §6.6(e) (one file each) with 03-A2, 03-A3, 03-A4; `records.ts` verbatim |
| `S/src/application/{monitor-state,computed-checks,state-mapping,views,use-case-context,write-behind,alert-channel-registry,monitor-queries}.ts` | the in-memory model, the tick-computed checks (03-A5), record ↔ memory mapping, the §(c) views, the command / event transaction helpers, the write-behind buffer, the built alert channels, the six query use cases the handlers serve |
| `S/src/application/use-cases/*.use-case.ts` | every use case of §6.6(e), one class per file (contracts §9.3, D293) |
| `S/test/fakes/{history,world,alert-channels,probe-scenario}.fake.ts`, `S/test/fakes/monitor-harness.ts`, `S/test/fakes/fake-http-server.ts` | in-memory fakes of every port, the fake-clock harness, a loopback HTTP fake |
| `S/test/contracts/monitor-store.contract.ts`, `…memory.spec.ts`, `…pg.contract.spec.ts` | ONE store contract suite against the fakes and Postgres (spec §13.1) |
| `S/src/adapters/outbound/persistence/{history-store,config-store}.pg.ts` | raw-SQL Postgres adapters of the two store ports |
| `S/src/adapters/outbound/fs/{local-files.schema,atomic-file,file-rows,local-state.file,starts.file,spool.file}.ts` | `state.json`, `starts.json`, `spool.ndjson` (§6.6(b) "Local files") |
| `S/src/adapters/outbound/{http/bounded-fetch,telegram/telegram.adapter,ntfy/ntfy.adapter,healthchecks/deadman.adapter,mail-client/alert-email.adapter,alert-channel.factory}.ts` | the three alert channels, the dead-man switch, the factory (03-A2) |
| `S/src/adapters/outbound/crypto/secret-sealer.adapter.ts` | `SecretBoxSealer` (AAD of D40) |
| `S/src/adapters/outbound/samplers/{tcp-prober,http-prober,nats-monitor.client,host-metrics.reader,host-jobs.reader}.ts` | the IO of the K1/K2 samplers |
| `S/src/adapters/outbound/bus/{command-ports,bus-publishers}.adapter.ts` | recovery, redrive and target queries over the CommandBus; the advisory copies, `v2.monitor.live`, the best-effort events |
| `S/src/adapters/inbound/bus/{monitor-handlers,monitor-subscriptions}.ts` | the twelve subjects of §6.6(c) served here, the core subscriptions, the three durables, the `v2-control` poll |
| `S/src/adapters/inbound/telegram/ack.poller.ts` | the Telegram long-poll loop |
| `S/src/adapters/inbound/http/{snapshot-hub,snapshot.controller}.ts` | `GET /snapshot` and the SSE stream (§6.6(g)) |
| `S/src/composition/{monitor-checks,wiring,app.module,main}.ts` | the HealthRegistry checks (03-A5), the composition root `configureMonitorApp`, the Nest module, the process entry |
| `S/test/contracts/alert-email.contract.spec.ts` | the alert e-mail against GreenMail |
| `S/test/support/monitor-rig.ts`, `S/test/component/memory-first.component.spec.ts`, `S/test/component/monitor.e2e.spec.ts` | the component rig, Review Focus 1 (and Postgres alone: one incident, no `NO_EVIDENCE`, 03-A9), the end-to-end proof |
| `S/Dockerfile`, `deploy/compose/compose.yaml` | the `runtime` and `migrate` images; the `monitor` and `monitor-migrate` services (03-A8) |

---

### Task 13: The ports, the in-memory fakes and ONE store contract suite

Spec §6.1 (ports are interfaces in `application/ports/`), §13.1 ("Her depo portunun tek bir sözleşme test takımı vardır ve hem bellek içi sahteye hem Postgres adaptörüne karşı çalışır"); contracts §6.6(e) (the ports and `records.ts` verbatim, one file each), §3.8 `describeRepositoryContract`; contract additions 03-A2, 03-A3, 03-A4. The fakes keep the Postgres adapter's semantics exactly — newest `updatedAt` wins, a finished probe run is final, orphans are stored without the reference, a refused row is left out and counted, memory is the authority over a stale unresolved twin and a left-over RUNNING run — so the use-case tests of Tasks 14–18 prove the real behaviour and Task 19 runs the same suite against PostgreSQL.

**Files:**
- Create: `v2/services/monitor/src/application/ports/records.ts` (contracts §6.6(e) block whose first line is `// v2/services/monitor/src/application/ports/records.ts`, verbatim)
- Create: `v2/services/monitor/src/application/ports/{history-store,config-store,local-state,secret-sealer,samplers,host-jobs,probe-targets,probe-scenario,recovery,dlq,alert-channel,deadman,best-effort-events}.port.ts`, `v2/services/monitor/src/application/ports/index.ts`
- Create: `v2/services/monitor/test/fakes/history.fake.ts`, `v2/services/monitor/test/fakes/world.fake.ts`, `v2/services/monitor/test/fakes/probe-scenario.fake.ts`
- Test: `v2/services/monitor/test/contracts/monitor-store.contract.ts`, `v2/services/monitor/test/contracts/monitor-store.memory.spec.ts`

**Interfaces:**
- Consumes: `type TxHandle` from `@jeeta/persistence` (plan 01b, contracts §3.4); `describeRepositoryContract<P>(name, { memory: () => Promise<P>; postgres?: () => Promise<{ subject: P; dispose(): Promise<void> }> }, cases: (subject: () => P) => void): void` from `@jeeta/test-kit` (plan 01a/01c, contracts §3.8); `ok`, `err`, `domainError`, `type Result` from `@jeeta/kernel`; `ALERT_STATUSES`, `EVENTS`, every record vocabulary type from `@jeeta/contracts`; `classifyProbeFailure` (Task 11).
- Produces: the record types of contracts §6.6(e) (`CheckStateRecord`, `TransitionRecord`, `IncidentRecord`, `AlertRecord`, `ProbeRunRecord`, `ProbeStepRecord`, `RollupRecord`, `MaintenanceRecord`, `AlertChannelRecord`, `ProbeSecretRecord`, `AuditRecord`, `HistoryRecord`, `ProbeEvidenceRecord`, `DeadLetterRecord`, `LocalStateSnapshot`); the ports `MonitorHistoryStore` (with `interface WriteOutcome { orphans: number; rejected: number }`, 03-A3), `MonitorConfigStore`, `LocalStateFile`, `StartsFile`, `Spool`, `SecretSealer`, `TcpProber`, `HttpProber`, `NatsMonitorClient`, `HostMetricsReader`, `ProbeOutcome`, `HostJobsReader`, `ProbeTargets`, `ProbeScenario` (with `readiness()`, 03-A4), `ProbeRunIo`, `ProbeScenarioResult`, `RecoveryCommands`, `DlqRedriver`, `DlqPublisher`, `AlertMessage`, `AlertChannel`, `AlertChannelConfig<K>`, `TelegramUpdate`, `TelegramAckSource`, `AlertChannelFactory` (03-A2), `DeadmanPinger`, `LivePublisher`, `BestEffortEvents`; the fakes `InMemoryMonitorHistoryStore` (`down`, `rejectWhen`, maps `checkStates`, `transitions`, `incidents`, `alerts`, `runs`, `steps`, `rollups`, `audit`), `InMemoryMonitorConfigStore`, `InMemoryLocalStateFile`, `InMemoryStartsFile`, `InMemorySpool` (`lines`, `capacity`), `RecordingEvents` (validates every `data` with its `EVENTS` schema), `RecordingLive`, `FakeProbeTargets`, `FakeRecoveryCommands`, `FakeDlqRedriver`, `FakeDlqPublisher`, `FakeSealer`, `FakeProbeScenario`; `monitorStoreCases(stores: () => MonitorStores): void`, `memoryStores(): MonitorStores`, `STORE_TENANT`, `interface MonitorStores { history; config; inTx }`.

- [ ] **Step 1: Write the failing contract suite**

`v2/services/monitor/test/contracts/monitor-store.contract.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type { MonitorConfigStore } from '../../src/application/ports/config-store.port';
import type { MonitorHistoryStore } from '../../src/application/ports/history-store.port';
import type { AlertChannelRecord, AlertRecord, HistoryRecord, IncidentRecord, ProbeRunRecord } from '../../src/application/ports/records';
import { InMemoryMonitorConfigStore, InMemoryMonitorHistoryStore } from '../fakes/history.fake';

export const STORE_TENANT = '01900000-0000-7000-8000-000000000001';
export interface MonitorStores { history: MonitorHistoryStore; config: MonitorConfigStore; inTx: <T>(fn: (tx: TxHandle) => Promise<T>) => Promise<T> }
export const memoryStores = (): MonitorStores => ({
  history: new InMemoryMonitorHistoryStore(), config: new InMemoryMonitorConfigStore(), inTx: (fn) => fn({} as TxHandle),
});

const T0 = new Date('2026-10-02T00:00:00.000Z');
const at = (ms: number): Date => new Date(T0.getTime() + ms);
const id = (n: number): string => `0192d000-0000-7000-8000-${n.toString(16).padStart(12, '0')}`;
const SYS = { kind: 'system' as const, id: 'monitor:test' };
const incident = (n: number, over: Partial<IncidentRecord> = {}): IncidentRecord => ({
  id: id(n), shortRef: `A0000${n}`.slice(-6), rootCheckId: `monitor.tcp:x${n}`, reasonCode: 'DOWN', severity: 'P2', state: 'OPEN', memberCheckIds: ['mail.db'],
  cause: null, openedAt: at(n * 1000), alertedAt: at(n * 1000), ackedAt: null, ackedBy: null, ackSource: null, ackNote: null, resolvedAt: null,
  escalationStep: 0, lastNotifiedAt: null, reminderCount: 0, updatedAt: at(n * 1000), ...over,
});
const run = (n: number, over: Partial<ProbeRunRecord> = {}): ProbeRunRecord => ({
  id: id(1000 + n), kind: 'EMAIL', depth: 'transport', trigger: 'SCHEDULE', turns: 1, state: 'RUNNING', failureClass: null, failureCode: null,
  failureTurn: null, retryOfRunId: null, retryNo: 0, requestedBy: SYS, startedAt: at(n * 1000), finishedAt: null, totalMs: null, ...over,
});

/** One suite for MonitorHistoryStore + MonitorConfigStore, run against the in-memory fakes and against Postgres (spec §13.1). */
export function monitorStoreCases(stores: () => MonitorStores): void {
  it('writeBatch is idempotent and keeps the newest check_state', async () => {
    const { history } = stores();
    const cs = (state: 'up' | 'down', ms: number): HistoryRecord => ({ k: 'check-state', row: { checkId: 'monitor.nats', reporter: 'monitor', tier: 'K1', state, since: at(ms), observedAt: at(ms), detail: null, metrics: { latencyMs: 2 }, ref: null, badStreak: 0, goodStreak: 1, updatedAt: at(ms) } });
    await history.writeBatch([cs('down', 2000), { k: 'incident', row: incident(1) }]);
    await history.writeBatch([cs('down', 2000), { k: 'incident', row: incident(1) }, cs('up', 1000)]);
    const states = await history.loadCheckStates(STORE_TENANT);
    expect(states.map((s) => [s.checkId, s.state, s.metrics])).toEqual([['monitor.nats', 'down', { latencyMs: 2 }]]);
    expect(await history.loadUnresolvedIncidents(STORE_TENANT)).toEqual([incident(1)]);
  });
  it('a row whose parent is missing is stored without the reference (or a step skipped) and counted', async () => {
    const { history } = stores();
    const r = await history.writeBatch([
      { k: 'transition', row: { id: id(50), checkId: 'monitor.nats', fromState: 'up', toState: 'down', at: at(1), detail: null, incidentId: id(999) } },
      { k: 'probe-step', row: { id: id(51), runId: id(998), turn: 1, seq: 1, step: 'monitor.probe-sent', state: 'OK', at: at(1), durationMs: null, detail: null } },
      { k: 'alert', row: { id: id(52), incidentId: id(997), conversationId: null, kind: 'INCIDENT_OPENED', channel: 'TELEGRAM', severity: 'P1', status: 'SENT', suppressedReason: null, reasonCode: 'DOWN', providerMessageId: null, errorCode: null, durationMs: 3, createdAt: at(1) } },
      { k: 'rollup', row: { seriesKey: 'monitor.nats', minute: T0, samples: 60, upCount: 60, downCount: 0, unknownCount: 0, minMs: 1, maxMs: 9, sumMs: 120, p95Ms: 8 } },
      { k: 'audit', row: { id: id(53), at: at(1), actor: SYS, action: 'INCIDENT_ACKED', targetKind: 'incident', targetId: id(1), correlationId: null, detail: { source: 'TELEGRAM' } } },
    ]);
    expect(r).toEqual({ orphans: 3, rejected: 0 });
  });
  it('memory is the authority: a newer unresolved incident resolves a stale twin, a new RUNNING run aborts a left-over one', async () => {
    const { history } = stores();
    await history.writeBatch([{ k: 'incident', row: incident(1, { rootCheckId: 'monitor.nats' }) }, { k: 'probe-run', row: run(1) }]);
    const r = await history.writeBatch([{ k: 'incident', row: incident(2, { rootCheckId: 'monitor.nats' }) }, { k: 'probe-run', row: run(2) }]);
    expect(r).toEqual({ orphans: 0, rejected: 0 });
    expect((await history.loadUnresolvedIncidents(STORE_TENANT)).map((i) => i.id)).toEqual([id(2)]);
    const runs = await history.listProbeRuns({ tenantId: STORE_TENANT, kind: null, ids: null, cursor: null, limit: 10 });
    expect(runs.rows.map((x) => [x.id, x.state, x.finishedAt])).toEqual([[id(1002), 'RUNNING', null], [id(1001), 'ABORTED', at(2000)]]);
  });
  it('a row the database refuses is left out and counted; the rest of the batch is stored', async () => {
    const { history } = stores();
    const bad = { id: id(54), incidentId: null, conversationId: null, kind: 'INCIDENT_OPENED', channel: 'TELEGRAM', severity: 'P1', status: 'LOST', suppressedReason: null, reasonCode: 'DOWN', providerMessageId: null, errorCode: null, durationMs: null, createdAt: at(1) };
    const r = await history.writeBatch([
      { k: 'alert', row: bad as unknown as AlertRecord },                                // 'LOST' is no ALERT_STATUSES value
      { k: 'incident', row: incident(4) },
    ]);
    expect(r).toEqual({ orphans: 0, rejected: 1 });
    expect((await history.loadUnresolvedIncidents(STORE_TENANT)).map((i) => i.id)).toEqual([id(4)]);
  });
  it('lists incidents newest first with a cursor and a state filter', async () => {
    const { history } = stores();
    await history.writeBatch([1, 2, 3].map((n) => ({ k: 'incident' as const, row: incident(n, n === 2 ? { state: 'RESOLVED', resolvedAt: at(5000) } : {}) })));
    const page1 = await history.listIncidents({ tenantId: STORE_TENANT, state: null, cursor: null, limit: 2 });
    expect(page1.rows.map((i) => i.id)).toEqual([id(3), id(2)]);
    const page2 = await history.listIncidents({ tenantId: STORE_TENANT, state: null, cursor: page1.nextCursor, limit: 2 });
    expect([page2.rows.map((i) => i.id), page2.nextCursor]).toEqual([[id(1)], null]);
    expect((await history.listIncidents({ tenantId: STORE_TENANT, state: 'RESOLVED', cursor: null, limit: 10 })).rows.map((i) => i.id)).toEqual([id(2)]);
    expect((await history.loadUnresolvedIncidents(STORE_TENANT)).map((i) => i.id)).toEqual([id(1), id(3)]);
  });
  it('probe runs: a finished run is final, RUNNING ones abort at restart, evidence and the e-mail budget are derived', async () => {
    const { history } = stores();
    await history.writeBatch([
      { k: 'probe-run', row: run(1, { state: 'PASSED', finishedAt: at(1500), totalMs: 500 }) },
      { k: 'probe-run', row: run(1) },                                                 // a late RUNNING copy must not undo the result
      { k: 'probe-step', row: { id: id(60), runId: id(1001), turn: 1, seq: 1, step: 'monitor.probe-sent', state: 'OK', at: at(1100), durationMs: null, detail: null } },
      { k: 'probe-run', row: run(2, { state: 'FAILED', failureClass: 'PROBE_SIDE', failureCode: 'PROBE_SEND_FAILED', failureTurn: 1, finishedAt: at(2500) }) },
      { k: 'probe-run', row: run(3, { depth: 'full', turns: 3 }) },
    ]);
    expect(await history.abortRunningProbeRuns(STORE_TENANT, at(9000))).toBe(1);
    const runs = await history.listProbeRuns({ tenantId: STORE_TENANT, kind: 'EMAIL', ids: null, cursor: null, limit: 10 });
    expect(runs.rows.map((r) => [r.id, r.state, r.steps.length])).toEqual([[id(1003), 'ABORTED', 0], [id(1002), 'FAILED', 0], [id(1001), 'PASSED', 1]]);
    expect(await history.probeEvidence(STORE_TENANT)).toEqual([{
      kind: 'EMAIL', depth: 'transport', lastSuccessAt: at(1500), lastFinishedAt: at(2500), lastClass: 'PROBE_SIDE', failedSinceSuccess: 1, probeSideSinceSuccess: 1, lastPauseEndedAt: null,
    }]);
    expect(await history.emailProbeTurnsSince(STORE_TENANT, at(1500))).toBe(4);
  });
  it('prune drops transitions older than 90 days and probe runs older than 30, never incidents', async () => {
    const { history } = stores();
    const old = at(-100 * 86_400_000);
    await history.writeBatch([
      { k: 'incident', row: incident(7, { openedAt: old, updatedAt: old }) },
      { k: 'transition', row: { id: id(70), checkId: 'monitor.nats', fromState: 'up', toState: 'down', at: old, detail: null, incidentId: id(7) } },
      { k: 'probe-run', row: run(7, { startedAt: at(-31 * 86_400_000), state: 'PASSED', finishedAt: at(-31 * 86_400_000) }) },
    ]);
    expect(await history.prune(STORE_TENANT, T0)).toMatchObject({ transitions: 1, probeRuns: 1 });
    expect((await history.loadUnresolvedIncidents(STORE_TENANT)).map((i) => i.id)).toEqual([id(7)]);
  });
  it('config: maintenance windows, one alert channel row per kind, check results, probe secrets', async () => {
    const { config, inTx } = stores();
    await inTx((tx) => config.createMaintenance(tx, STORE_TENANT, { id: id(80), checkIds: ['mail.folder-sync'], startsAt: T0, endsAt: at(3_600_000), reason: 'upgrade', createdBy: SYS, cancelledAt: null, createdAt: T0 }));
    expect((await config.maintenance(STORE_TENANT, T0)).map((w) => [w.id, w.checkIds])).toEqual([[id(80), ['mail.folder-sync']]]);
    expect(await inTx((tx) => config.cancelMaintenance(tx, STORE_TENANT, id(80), at(1)))).toBe(true);
    expect(await inTx((tx) => config.cancelMaintenance(tx, STORE_TENANT, id(80), at(2)))).toBe(false);
    expect(await config.maintenance(STORE_TENANT, T0)).toEqual([]);
    const ch = (sealed: string, n: number): AlertChannelRecord => ({ id: id(n), kind: 'TELEGRAM', enabled: true, sealed, masked: 'bot …', verifiedAt: null, lastOkAt: null, lastCheckedAt: null, lastErrorCode: null, updatedBy: SYS, updatedAt: at(n) });
    await inTx((tx) => config.putAlertChannel(tx, STORE_TENANT, ch('s1.a', 81)));
    await inTx((tx) => config.putAlertChannel(tx, STORE_TENANT, ch('s1.b', 82)));
    await config.markAlertChannelChecked(STORE_TENANT, 'TELEGRAM', at(90), false, 'HTTP_401');
    expect((await config.alertChannels(STORE_TENANT)).map((c) => [c.id, c.sealed, c.lastErrorCode])).toEqual([[id(81), 's1.b', 'HTTP_401']]);
    await config.putProbeSecret(null, STORE_TENANT, { id: id(83), kind: 'PROBE_MARKER_KEY', sealed: 's1.k', masked: 'pmk-20261002-abcdef', verifiedAt: null, lastErrorCode: null, deliveredToMailAt: null, updatedBy: SYS, updatedAt: T0 });
    expect((await config.probeSecret(STORE_TENANT, 'PROBE_MARKER_KEY'))?.masked).toBe('pmk-20261002-abcdef');
    expect(await config.probeSecret(STORE_TENANT, 'PROBE_MAILBOX')).toBeNull();
  });
}
```

`v2/services/monitor/test/contracts/monitor-store.memory.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { memoryStores, monitorStoreCases, type MonitorStores } from './monitor-store.contract';

describeRepositoryContract<MonitorStores>('monitor stores', { memory: () => Promise.resolve(memoryStores()) }, monitorStoreCases);
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs test/contracts/monitor-store.memory.spec.ts`   Expected: FAIL with `Cannot find module '../fakes/history.fake' from 'test/contracts/monitor-store.contract.ts'`.

- [ ] **Step 3: Implement the ports and the fakes**

`v2/services/monitor/src/application/ports/records.ts` is the contracts §6.6(e) block named above, verbatim:

```ts
// v2/services/monitor/src/application/ports/records.ts — repository records (Dates; files and spool store them as ISO)
import type {
  AckSource, Actor, AlertChannelKind, AlertDeliveryChannel, AlertKind, AlertStatus, AlertSuppressionReason, CauseRef,
  CheckState, CheckTier, DlqRecord, DlqRedriveResponse, IncidentReason, IncidentState, Metrics, MonitorAuditAction,
  ProbeDepth, ProbeFailureClass, ProbeFailureCode, ProbeKind, ProbeRunState, ProbeSecretKind, ProbeStepName,
  ProbeStepState, ProbeTrigger, ServiceName, Severity,
} from '@jeeta/contracts';

export interface CheckStateRecord {
  checkId: string; reporter: ServiceName; tier: CheckTier; state: CheckState; since: Date; observedAt: Date | null;
  detail: string | null; metrics: Metrics; ref: CauseRef | null; badStreak: number; goodStreak: number; updatedAt: Date;
}
export interface TransitionRecord { id: string; checkId: string; fromState: CheckState; toState: CheckState; at: Date; detail: string | null; incidentId: string | null }
export interface IncidentRecord {
  id: string; shortRef: string; rootCheckId: string; reasonCode: IncidentReason; severity: Severity; state: IncidentState;
  memberCheckIds: string[]; cause: CauseRef | null; openedAt: Date; alertedAt: Date | null; ackedAt: Date | null;
  ackedBy: Actor | null; ackSource: AckSource | null; ackNote: string | null; resolvedAt: Date | null;
  escalationStep: number; lastNotifiedAt: Date | null; reminderCount: number; updatedAt: Date;
}
export interface AlertRecord {
  id: string; incidentId: string | null; conversationId: string | null; kind: AlertKind; channel: AlertDeliveryChannel;
  severity: Severity | null; status: AlertStatus; suppressedReason: AlertSuppressionReason | null; reasonCode: string;
  providerMessageId: string | null; errorCode: string | null; durationMs: number | null; createdAt: Date;
}
export interface ProbeRunRecord {
  id: string; kind: ProbeKind; depth: ProbeDepth; trigger: ProbeTrigger; turns: number; state: ProbeRunState;
  failureClass: ProbeFailureClass | null; failureCode: ProbeFailureCode | null; failureTurn: number | null;
  retryOfRunId: string | null; retryNo: number; requestedBy: Actor; startedAt: Date; finishedAt: Date | null; totalMs: number | null;
}
export interface ProbeStepRecord {
  id: string; runId: string; turn: number; seq: number; step: ProbeStepName; state: ProbeStepState; at: Date;
  durationMs: number | null; detail: string | null;
}
export interface RollupRecord {
  seriesKey: string; minute: Date; samples: number; upCount: number; downCount: number; unknownCount: number;
  minMs: number | null; maxMs: number | null; sumMs: number | null; p95Ms: number | null;
}
export interface MaintenanceRecord { id: string; checkIds: string[]; startsAt: Date; endsAt: Date; reason: string; createdBy: Actor; cancelledAt: Date | null; createdAt: Date }
export interface AlertChannelRecord {
  id: string; kind: AlertChannelKind; enabled: boolean; sealed: string; masked: string; verifiedAt: Date | null;
  lastOkAt: Date | null; lastCheckedAt: Date | null; lastErrorCode: string | null; updatedBy: Actor; updatedAt: Date;
}
export interface ProbeSecretRecord {
  id: string; kind: ProbeSecretKind; sealed: string; masked: string; verifiedAt: Date | null;
  lastErrorCode: string | null; deliveredToMailAt: Date | null; updatedBy: Actor; updatedAt: Date;
}
export interface AuditRecord {
  id: string; at: Date; actor: Actor; action: MonitorAuditAction; targetKind: string; targetId: string | null;
  correlationId: string | null; detail: Readonly<Record<string, string | number | boolean | null>> | null;
}
/** One write-behind record (spec §7.6 "arkadan-yazma tamponu"); `k` = the spool line kind (§(b)). */
export type HistoryRecord =
  | { k: 'check-state'; row: CheckStateRecord } | { k: 'transition'; row: TransitionRecord } | { k: 'incident'; row: IncidentRecord }
  | { k: 'alert'; row: AlertRecord } | { k: 'probe-run'; row: ProbeRunRecord } | { k: 'probe-step'; row: ProbeStepRecord }
  | { k: 'rollup'; row: RollupRecord } | { k: 'audit'; row: AuditRecord };

export interface ProbeEvidenceRecord {
  kind: ProbeKind; depth: ProbeDepth; lastSuccessAt: Date | null; lastFinishedAt: Date | null;
  lastClass: ProbeFailureClass | null; failedSinceSuccess: number; probeSideSinceSuccess: number;
  /** End of the last pause (spec §7.6: halted / AI off); the evidence age counts from max(lastSuccessAt, this). */
  lastPauseEndedAt: Date | null;
}
/** One entry of the dead-letter index (D237): the metadata-only record and the last redrive of it. */
export interface DeadLetterRecord {
  record: DlqRecord;
  redrive: { at: Date; outcome: DlqRedriveResponse['outcome'] } | null;
}
/** The content of state.json (§(b) "Local files"); the fs adapter maps it field for field, Dates ↔ ISO. */
export interface LocalStateSnapshot {
  writtenAt: Date; bootId: string;
  checks: CheckStateRecord[]; unresolvedIncidents: IncidentRecord[]; alertChannels: AlertChannelRecord[];
  probeEvidence: ProbeEvidenceRecord[];
  restarts: Record<string, Date[]>;                 // subject → the last 20 restart times
  telegramUpdateOffset: number | null;
  /** The dead-letter index, records younger than 72 h, newest DLQ_INDEX_MAX (D237). */
  deadLetters: DeadLetterRecord[];
}
```

The other ports are the §6.6(e) interfaces, one per file, with 03-A2 (alert channels), 03-A3 (history store, spool) and 03-A4 (scenario readiness) applied:


`v2/services/monitor/src/application/ports/history-store.port.ts`:

```ts
import type { ProbeKind } from '@jeeta/contracts';
import type { CheckStateRecord, HistoryRecord, IncidentRecord, ProbeEvidenceRecord, ProbeRunRecord, ProbeStepRecord } from './records';

/** Contract addition 03-A3. orphans: rows that lost a missing parent (inserted with the reference null, or a probe step
 *  skipped). rejected: rows the database refused (SQLSTATE class 22 or 23) and that were left out of the batch. */
export interface WriteOutcome { orphans: number; rejected: number }

/** history-store.port.ts (Postgres). writeBatch is idempotent (the spool replays through it); it rejects only when the
 *  database cannot be reached, never for one bad row. The in-memory model is the authority (spec §7.6). */
export interface MonitorHistoryStore {
  writeBatch(records: ReadonlyArray<HistoryRecord>): Promise<WriteOutcome>;
  loadCheckStates(tenantId: string): Promise<CheckStateRecord[]>;
  loadUnresolvedIncidents(tenantId: string): Promise<IncidentRecord[]>;
  listIncidents(q: { tenantId: string; state: IncidentRecord['state'] | null; cursor: string | null; limit: number }): Promise<{ rows: IncidentRecord[]; nextCursor: string | null }>;
  listProbeRuns(q: { tenantId: string; kind: ProbeKind | null; ids: string[] | null; cursor: string | null; limit: number }): Promise<{ rows: Array<ProbeRunRecord & { steps: ProbeStepRecord[] }>; nextCursor: string | null }>;
  /** Per (kind, depth): the evidence after a restart (lastPauseEndedAt is null from the database). */
  probeEvidence(tenantId: string): Promise<ProbeEvidenceRecord[]>;
  /** Turns of EMAIL runs started since `since` (the 5 % budget). */
  emailProbeTurnsSince(tenantId: string, since: Date): Promise<number>;
  prune(tenantId: string, now: Date): Promise<{ transitions: number; rollups: number; probeRuns: number; alerts: number }>;
  /** Contract addition 03-A3: every probe run a crashed process left RUNNING becomes ABORTED (finishedAt = at), so the
   *  partial unique index probe_runs_one_running never blocks the next run. Returns the count. */
  abortRunningProbeRuns(tenantId: string, at: Date): Promise<number>;
}
```

`v2/services/monitor/src/application/ports/config-store.port.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type { AlertChannelRecord, MaintenanceRecord, ProbeSecretRecord } from './records';

/** config-store.port.ts (Postgres; commands write inside the UnitOfWork transaction). */
export interface MonitorConfigStore {
  maintenance(tenantId: string, at: Date): Promise<MaintenanceRecord[]>;                 // active or future, not cancelled
  createMaintenance(tx: TxHandle, tenantId: string, w: MaintenanceRecord): Promise<void>;
  cancelMaintenance(tx: TxHandle, tenantId: string, id: string, at: Date): Promise<boolean>;
  alertChannels(tenantId: string): Promise<AlertChannelRecord[]>;
  putAlertChannel(tx: TxHandle, tenantId: string, c: AlertChannelRecord): Promise<void>;  // upsert on (tenantId, kind)
  markAlertChannelChecked(tenantId: string, kind: AlertChannelRecord['kind'], at: Date, ok: boolean, errorCode: string | null): Promise<void>;
  probeSecret(tenantId: string, kind: ProbeSecretRecord['kind']): Promise<ProbeSecretRecord | null>;
  putProbeSecret(tx: TxHandle | null, tenantId: string, s: ProbeSecretRecord): Promise<void>; // upsert on (tenantId, kind)
}
```

`v2/services/monitor/src/application/ports/local-state.port.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import type { WriteOutcome } from './history-store.port';
import type { HistoryRecord, LocalStateSnapshot } from './records';

/** local-state.port.ts (fs). Formats in §(b) "Local files". null = no file yet; an unparsable file is an error (the
 *  monitor then starts empty and logs it). */
export interface LocalStateFile {
  load(): Promise<Result<LocalStateSnapshot | null, AppError>>;
  /** Atomic replace; coalesced to at most one write per second unless `urgent` (transitions, incidents, channel changes). */
  save(state: LocalStateSnapshot, opts?: { urgent?: boolean }): Promise<void>;
}
export interface StartsFile { recordStart(at: Date): Promise<Date[]> }                    // returns the last 20 starts, newest last
export interface Spool {
  append(records: ReadonlyArray<HistoryRecord>): Promise<{ appended: number; dropped: number }>;
  /** Replays in file order through `write`; truncates when every batch succeeded (03-A3: `write` reports its outcome). */
  drain(write: (batch: ReadonlyArray<HistoryRecord>) => Promise<WriteOutcome>): Promise<{ replayed: number } & WriteOutcome>;
  sizeBytes(): number;
}
```

`v2/services/monitor/src/application/ports/secret-sealer.port.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';

export interface SecretSealer {
  seal(plain: string, aad: { tenantId: string; table: 'alert_channels' | 'probe_secrets'; rowId: string }): string;
  open(sealed: string, aad: { tenantId: string; table: 'alert_channels' | 'probe_secrets'; rowId: string }): Result<string, AppError>;
}
```

`v2/services/monitor/src/application/ports/samplers.port.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';

// samplers (IO; each run under its own timeout < cadence)
export interface ProbeOutcome { ok: boolean; latencyMs: number | null; errorCode: string | null }
export interface TcpProber { connect(host: string, port: number, timeoutMs: number, signal: AbortSignal): Promise<ProbeOutcome> }
export interface HttpProber { get(url: string, timeoutMs: number, signal: AbortSignal): Promise<ProbeOutcome & { status: number | null; body: unknown }> }
export interface NatsMonitorClient {
  healthz(timeoutMs: number, signal: AbortSignal): Promise<ProbeOutcome>;
  /** GET /jsz?consumers=true */
  consumers(timeoutMs: number, signal: AbortSignal): Promise<Result<Array<{ stream: string; consumer: string; numPending: number; numAckPending: number; numRedelivered: number; ackFloorStreamSeq: number }>, AppError>>;
}
export interface HostMetricsReader {
  disk(path: string): Promise<Result<{ usedPct: number; freeBytes: number }, AppError>>;
  memory(): Promise<Result<{ usedPct: number }, AppError>>;                             // /proc/meminfo: 1 − MemAvailable/MemTotal
  temperatureC(): Promise<Result<number | null, AppError>>;                             // highest /sys/class/thermal zone; null = no sensor
  timeSynced(): Promise<Result<boolean | null, AppError>>;                              // MONITOR_TIMESYNC_FLAG_FILE exists; null = not configured
}
```

`v2/services/monitor/src/application/ports/host-jobs.port.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';

/** host-jobs.port.ts — reads MONITOR_JOBS_DIR (§9.4); a file that fails HostJobStatusSchema is `invalid`. */
export interface HostJobsReader {
  read(): Promise<Result<Array<{ job: string; status: { lastStartAt: Date | null; lastFinishAt: Date | null; lastOkAt: Date | null; lastErrorCode: string | null; counts: Record<string, number> } | 'invalid' }>, AppError>>;
}
```

`v2/services/monitor/src/application/ports/probe-targets.port.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';

/** probe-targets.port.ts — over CommandBus: v2.mail.q.mailboxes, v2.phone.q.accounts, v2.conversation.q.accounts;
 *  refreshed every TARGETS_REFRESH_MS and on demand. */
export interface ProbeTargets {
  email(): Promise<Result<{ business: { mailboxId: string; address: string; smtpHost: string | null; aiEnabled: boolean } | null; probeAddress: string | null }, AppError>>;
  phone(channel: 'WHATSAPP' | 'INSTAGRAM'): Promise<Result<{ business: { appAccountId: string; deviceId: string; identity: string; aiEnabled: boolean } | null; probe: { appAccountId: string; identity: string } | null }, AppError>>;
}
```

`v2/services/monitor/src/application/ports/probe-scenario.port.ts`:

```ts
import type { HopMark, ProbeFailureClass, ProbeFailureCode, ProbeKind } from '@jeeta/contracts';
import type { ProbeRunRecord, ProbeStepRecord } from './records';

/** Spec §8.4 / §13.1 layer 6: one scenario per probe kind; the same use case runs against fakes and real adapters. */
export interface ProbeScenario {
  readonly kind: ProbeKind;
  /** Contract addition 03-A4: READY when everything the scenario needs is configured (e-mail: a verified probe mailbox,
   *  the PROBE mailbox registered in mail, the marker key delivered — plan 09); otherwise the kind pauses NOT_CONFIGURED. */
  readiness(): Promise<'READY' | 'NOT_CONFIGURED'>;
  run(input: { run: ProbeRunRecord; deadlineMs: number }, io: ProbeRunIo, signal: AbortSignal): Promise<ProbeScenarioResult>;
}
export interface ProbeRunIo {
  step(s: Omit<ProbeStepRecord, 'id' | 'runId' | 'seq'>): void;               // seq and durationMs filled by the recorder
  hopsOf(runId: string): ReadonlyArray<HopMark>;                              // marks with correlationId = runId seen so far
  /** sinceMonoMs = Clock.monotonicMs() at the window's start. */
  markerMissingSince(sinceMonoMs: number, runId: string): boolean;            // a mail.probe-marker-missing (its runId = runId or null) arrived
  businessInboxHealthy(sinceMonoMs: number): boolean;                         // mail.imap-session:<business> up for the whole window
}
export type ProbeScenarioResult =
  | { state: 'PASSED' }
  | { state: 'FAILED'; failureClass: ProbeFailureClass; failureCode: ProbeFailureCode; failureTurn: number }
  | { state: 'DEFERRED' };                                                    // the phone never got the device lease (spec §9.1)
```

`v2/services/monitor/src/application/ports/recovery.port.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';

/** recovery.port.ts — L1 of spec §9.5 over CommandBus (v2.mail.cmd.recover-mailbox, v2.phone.cmd.device-recover). */
export interface RecoveryCommands {
  recoverMailbox(input: { mailboxId: string; action: 'RESTART_WATCHER'; reason: string; key: string }): Promise<Result<void, AppError>>;
  recoverDevice(input: { deviceId: string; rung: 'RECONNECT_ADB' | 'WAKE_SCREEN' | 'RESTART_UI_AUTOMATION' | 'RESTART_APP'; appAccountId: string | null; reason: string; key: string }): Promise<Result<void, AppError>>;
}
```

`v2/services/monitor/src/application/ports/dlq.port.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AppError, DlqRecord, DlqRedriveResponse } from '@jeeta/contracts';

/** dlq.port.ts — the monitor reads no stream by sequence (spec §6.3, D105); its index lives in state.json (D237). */
export interface DlqRedriver { redrive(service: 'mail' | 'conversation' | 'agent' | 'phone', req: { stream: string; seq: number }, key: string): Promise<Result<DlqRedriveResponse, AppError>> }
export interface DlqPublisher { publish(record: DlqRecord): Promise<Result<void, AppError>> }           // v2.sys.dlq.monitor (advisory copies)
```

`v2/services/monitor/src/application/ports/alert-channel.port.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AlertDeliveryChannel, AppError, RpcRequest, Severity } from '@jeeta/contracts';
import type { DeadmanPinger } from './deadman.port';

/** alert-channel.port.ts — Telegram, ntfy, e-mail adapters; each call bounded by ESCALATION.deliveryTimeoutMs (10 s). */
export interface AlertMessage { kind: string; severity: Severity | null; reasonCode: string; ref: string; text: string; subject: string; url: string }
export interface AlertChannel {
  readonly channel: AlertDeliveryChannel;
  configured(): boolean;
  send(msg: AlertMessage, opts: { priority: 'urgent' | 'high' | 'normal' }): Promise<Result<{ providerMessageId: string | null; durationMs: number }, AppError>>;
  /** K2 self-check every ALERT_CHANNEL_CHECK_MS without sending a message (getMe; /v1/health; EHLO + STARTTLS + QUIT). */
  selfCheck(): Promise<Result<void, AppError>>;
}
// ── Contract addition 03-A2: building channels from the sealed configuration, and the Telegram ack feed ───────────
type SetChannel = RpcRequest<'v2.monitor.cmd.set-alert-channel'>;
/** The `config` of MonSetAlertChannelRequest for one kind (the plaintext of alert_channels.sealed). */
export type AlertChannelConfig<K extends SetChannel['kind']> = Extract<SetChannel, { kind: K }>['config'];
export interface TelegramUpdate { updateId: number; chatId: string; text: string | null }
/** Spec §9.4: acks come from Telegram by long poll (outbound only, no tunnel). */
export interface TelegramAckSource {
  getUpdates(offset: number | null, timeoutSec: number, signal: AbortSignal): Promise<Result<TelegramUpdate[], AppError>>;
  reply(chatId: string, text: string): Promise<Result<void, AppError>>;
}
export interface AlertChannelFactory {
  telegram(cfg: AlertChannelConfig<'TELEGRAM'>): AlertChannel & TelegramAckSource;
  ntfy(cfg: AlertChannelConfig<'NTFY'>): AlertChannel;
  /** verifyLogin: SMTP connect + EHLO + STARTTLS + AUTH + QUIT, no message (set-alert-channel's check). */
  email(cfg: AlertChannelConfig<'EMAIL'>): AlertChannel & { verifyLogin(): Promise<Result<void, AppError>> };
  deadman(cfg: AlertChannelConfig<'DEADMAN'>): DeadmanPinger;
}
```

`v2/services/monitor/src/application/ports/deadman.port.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';

/** deadman.port.ts — healthchecks.io: GET <url> (ok) or GET <url>/fail; 10 s timeout. */
export interface DeadmanPinger { ping(check: 'ALIVE' | 'EMAIL' | 'WHATSAPP' | 'INSTAGRAM', outcome: 'ok' | 'fail'): Promise<Result<void, AppError>> }
```

`v2/services/monitor/src/application/ports/best-effort-events.port.ts`:

```ts
import type { MonitorSnapshot } from '@jeeta/contracts';

export interface LivePublisher { publish(snapshot: MonitorSnapshot): void }                              // core NATS v2.monitor.live
/** best-effort-events.port.ts — §(d); never throws, never blocks the tick. */
export interface BestEffortEvents { publish(type: 'monitor.check-state-changed' | 'monitor.incident-opened' | 'monitor.incident-closed' | 'monitor.probe-run-finished' | 'monitor.alert-sent', data: unknown, correlationId: string | null): void }
```

`v2/services/monitor/src/application/ports/index.ts`:

```ts
export type * from './records';
export type * from './history-store.port';
export type * from './config-store.port';
export type * from './local-state.port';
export type * from './secret-sealer.port';
export type * from './samplers.port';
export type * from './probe-targets.port';
export type * from './probe-scenario.port';
export type * from './recovery.port';
export type * from './dlq.port';
export type * from './alert-channel.port';
export type * from './best-effort-events.port';
export type * from './host-jobs.port';
export type * from './deadman.port';
```

The fakes (test code only — the architecture test keeps them out of `domain/` and `application/`):

`v2/services/monitor/test/fakes/history.fake.ts`:

```ts
import { ALERT_STATUSES, type ProbeKind } from '@jeeta/contracts';
import type { MonitorConfigStore } from '../../src/application/ports/config-store.port';
import type { MonitorHistoryStore, WriteOutcome } from '../../src/application/ports/history-store.port';
import type { LocalStateFile, Spool, StartsFile } from '../../src/application/ports/local-state.port';
import { ok, type Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import type {
  AlertChannelRecord, AlertRecord, AuditRecord, CheckStateRecord, HistoryRecord, IncidentRecord, LocalStateSnapshot, MaintenanceRecord,
  ProbeEvidenceRecord, ProbeRunRecord, ProbeSecretRecord, ProbeStepRecord, RollupRecord, TransitionRecord,
} from '../../src/application/ports/records';
import type { TxHandle } from '@jeeta/persistence';

/** In-memory MonitorHistoryStore with the Postgres adapter's semantics (one contract suite runs against both). */
export class InMemoryMonitorHistoryStore implements MonitorHistoryStore {
  readonly checkStates = new Map<string, CheckStateRecord>();
  readonly transitions = new Map<string, TransitionRecord>();
  readonly incidents = new Map<string, IncidentRecord>();
  readonly alerts = new Map<string, AlertRecord>();
  readonly runs = new Map<string, ProbeRunRecord>();
  readonly steps = new Map<string, ProbeStepRecord>();
  readonly rollups = new Map<string, RollupRecord>();
  readonly audit = new Map<string, AuditRecord>();
  down = false;
  private guard(): void { if (this.down) throw new Error('database down'); }
  /** Rows refused like a CHECK / unique violation would refuse them (contract test of 03-A3). */
  rejectWhen: (r: HistoryRecord) => boolean = (r) => r.k === 'alert' && !(ALERT_STATUSES as readonly string[]).includes(r.row.status);
  writeBatch(records: ReadonlyArray<HistoryRecord>): Promise<WriteOutcome> {
    this.guard();
    let orphans = 0;
    let rejected = 0;
    for (const r of records) {
      if (this.rejectWhen(r)) { rejected += 1; continue; }
      if (r.k === 'check-state') { const old = this.checkStates.get(r.row.checkId); if (!old || old.updatedAt <= r.row.updatedAt) this.checkStates.set(r.row.checkId, r.row); }
      else if (r.k === 'transition') {
        if (this.transitions.has(r.row.id)) continue;
        const missing = r.row.incidentId !== null && !this.incidents.has(r.row.incidentId);
        if (missing) orphans += 1;
        this.transitions.set(r.row.id, missing ? { ...r.row, incidentId: null } : r.row);
      }
      else if (r.k === 'incident') {
        const old = this.incidents.get(r.row.id);
        if (old && old.updatedAt > r.row.updatedAt) continue;
        if (r.row.state !== 'RESOLVED') {                                     // memory is the authority: a stale unresolved twin resolves
          for (const o of this.incidents.values()) {
            if (o.id !== r.row.id && o.state !== 'RESOLVED' && o.rootCheckId === r.row.rootCheckId && o.reasonCode === r.row.reasonCode) this.incidents.set(o.id, { ...o, state: 'RESOLVED', resolvedAt: r.row.openedAt });
          }
        }
        this.incidents.set(r.row.id, r.row);
      }
      else if (r.k === 'alert') {
        if (this.alerts.has(r.row.id)) continue;
        const missing = r.row.incidentId !== null && !this.incidents.has(r.row.incidentId);
        if (missing) orphans += 1;
        this.alerts.set(r.row.id, missing ? { ...r.row, incidentId: null } : r.row);
      }
      else if (r.k === 'probe-run') {
        const old = this.runs.get(r.row.id);
        if (old && old.finishedAt !== null) continue;                         // a finished run is final
        if (r.row.state === 'RUNNING') {                                      // a left-over RUNNING run of the kind is aborted
          for (const o of this.runs.values()) if (o.id !== r.row.id && o.kind === r.row.kind && o.state === 'RUNNING') this.runs.set(o.id, { ...o, state: 'ABORTED', finishedAt: r.row.startedAt });
        }
        this.runs.set(r.row.id, r.row);
      }
      else if (r.k === 'probe-step') { if (!this.runs.has(r.row.runId)) { orphans += 1; continue; } if (!this.steps.has(r.row.id)) this.steps.set(r.row.id, r.row); }
      else if (r.k === 'rollup') { this.rollups.set(`${r.row.seriesKey}|${r.row.minute.toISOString()}`, r.row); }
      else if (!this.audit.has(r.row.id)) this.audit.set(r.row.id, r.row);
    }
    return Promise.resolve({ orphans, rejected });
  }
  loadCheckStates(): Promise<CheckStateRecord[]> { this.guard(); return Promise.resolve([...this.checkStates.values()]); }
  loadUnresolvedIncidents(): Promise<IncidentRecord[]> { this.guard(); return Promise.resolve([...this.incidents.values()].filter((i) => i.state !== 'RESOLVED')); }
  listIncidents(q: { state: IncidentRecord['state'] | null; cursor: string | null; limit: number }): Promise<{ rows: IncidentRecord[]; nextCursor: string | null }> {
    this.guard();
    const all = [...this.incidents.values()].filter((i) => q.state === null || i.state === q.state).sort((a, b) => b.openedAt.getTime() - a.openedAt.getTime() || b.id.localeCompare(a.id));
    const start = q.cursor === null ? 0 : all.findIndex((i) => i.id === q.cursor) + 1;
    const rows = all.slice(start, start + q.limit);
    return Promise.resolve({ rows, nextCursor: start + q.limit < all.length ? rows[rows.length - 1]?.id ?? null : null });
  }
  listProbeRuns(q: { kind: ProbeKind | null; ids: string[] | null; cursor: string | null; limit: number }): Promise<{ rows: Array<ProbeRunRecord & { steps: ProbeStepRecord[] }>; nextCursor: string | null }> {
    this.guard();
    const all = [...this.runs.values()].filter((r) => (q.kind === null || r.kind === q.kind) && (q.ids === null || q.ids.includes(r.id)))
      .sort((a, b) => b.startedAt.getTime() - a.startedAt.getTime() || b.id.localeCompare(a.id));
    const start = q.cursor === null ? 0 : all.findIndex((r) => r.id === q.cursor) + 1;
    const rows = all.slice(start, start + q.limit).map((r) => ({ ...r, steps: [...this.steps.values()].filter((s) => s.runId === r.id).sort((a, b) => a.seq - b.seq) }));
    return Promise.resolve({ rows, nextCursor: start + q.limit < all.length ? rows[rows.length - 1]?.id ?? null : null });
  }
  probeEvidence(): Promise<ProbeEvidenceRecord[]> {
    this.guard();
    const out: ProbeEvidenceRecord[] = [];
    for (const r of this.runs.values()) {
      if (r.finishedAt === null || (r.state !== 'PASSED' && r.state !== 'FAILED')) continue;   // ABORTED is no evidence
      let e = out.find((x) => x.kind === r.kind && x.depth === r.depth);
      if (!e) { e = { kind: r.kind, depth: r.depth, lastSuccessAt: null, lastFinishedAt: null, lastClass: null, failedSinceSuccess: 0, probeSideSinceSuccess: 0, lastPauseEndedAt: null }; out.push(e); }
      if (!e.lastFinishedAt || e.lastFinishedAt < r.finishedAt) { e.lastFinishedAt = r.finishedAt; e.lastClass = r.state === 'PASSED' ? null : r.failureClass; }
      if (r.state === 'PASSED' && (!e.lastSuccessAt || e.lastSuccessAt < r.finishedAt)) e.lastSuccessAt = r.finishedAt;
    }
    for (const e of out) {
      const failed = [...this.runs.values()].filter((r) => r.kind === e.kind && r.depth === e.depth && r.state === 'FAILED' && r.finishedAt !== null && (!e.lastSuccessAt || r.finishedAt > e.lastSuccessAt));
      e.failedSinceSuccess = failed.length;
      e.probeSideSinceSuccess = failed.filter((r) => r.failureClass === 'PROBE_SIDE').length;
    }
    return Promise.resolve(out);
  }
  emailProbeTurnsSince(_tenantId: string, since: Date): Promise<number> {
    this.guard();
    return Promise.resolve([...this.runs.values()].filter((r) => r.kind === 'EMAIL' && r.startedAt >= since).reduce((n, r) => n + r.turns, 0));
  }
  prune(_tenantId: string, now: Date): Promise<{ transitions: number; rollups: number; probeRuns: number; alerts: number }> {
    this.guard();
    const del = <V>(m: Map<string, V>, old: (v: V) => boolean): number => { let n = 0; for (const [k, v] of m) if (old(v)) { m.delete(k); n += 1; } return n; };
    const days = (d: number): number => now.getTime() - d * 86_400_000;
    const probeRuns = del(this.runs, (r) => r.startedAt.getTime() < days(30));
    del(this.steps, (s) => !this.runs.has(s.runId));
    return Promise.resolve({
      transitions: del(this.transitions, (t) => t.at.getTime() < days(90)), rollups: del(this.rollups, (r) => r.minute.getTime() < days(90)),
      probeRuns, alerts: del(this.alerts, (a) => a.createdAt.getTime() < days(90)),
    });
  }
  abortRunningProbeRuns(_tenantId: string, at: Date): Promise<number> {
    this.guard();
    let n = 0;
    for (const r of this.runs.values()) if (r.state === 'RUNNING') { this.runs.set(r.id, { ...r, state: 'ABORTED', finishedAt: at }); n += 1; }
    return Promise.resolve(n);
  }
}

export class InMemoryMonitorConfigStore implements MonitorConfigStore {
  readonly windows = new Map<string, MaintenanceRecord>();
  readonly channels = new Map<string, AlertChannelRecord>();
  readonly secrets = new Map<string, ProbeSecretRecord>();
  maintenance(_t: string, at: Date): Promise<MaintenanceRecord[]> { return Promise.resolve([...this.windows.values()].filter((w) => w.cancelledAt === null && w.endsAt > at)); }
  createMaintenance(_tx: TxHandle, _t: string, w: MaintenanceRecord): Promise<void> { this.windows.set(w.id, w); return Promise.resolve(); }
  cancelMaintenance(_tx: TxHandle, _t: string, id: string, at: Date): Promise<boolean> {
    const w = this.windows.get(id);
    if (!w || w.cancelledAt !== null) return Promise.resolve(false);
    this.windows.set(id, { ...w, cancelledAt: at });
    return Promise.resolve(true);
  }
  alertChannels(): Promise<AlertChannelRecord[]> { return Promise.resolve([...this.channels.values()]); }
  putAlertChannel(_tx: TxHandle, _t: string, c: AlertChannelRecord): Promise<void> {
    const old = [...this.channels.values()].find((x) => x.kind === c.kind);
    this.channels.set(c.kind, { ...c, id: old?.id ?? c.id });
    return Promise.resolve();
  }
  markAlertChannelChecked(_t: string, kind: AlertChannelRecord['kind'], at: Date, okNow: boolean, errorCode: string | null): Promise<void> {
    const c = this.channels.get(kind);
    if (c) this.channels.set(kind, { ...c, lastCheckedAt: at, lastOkAt: okNow ? at : c.lastOkAt, lastErrorCode: okNow ? null : errorCode });
    return Promise.resolve();
  }
  probeSecret(_t: string, kind: ProbeSecretRecord['kind']): Promise<ProbeSecretRecord | null> { return Promise.resolve(this.secrets.get(kind) ?? null); }
  putProbeSecret(_tx: TxHandle | null, _t: string, s: ProbeSecretRecord): Promise<void> { this.secrets.set(s.kind, s); return Promise.resolve(); }
}

export class InMemoryLocalStateFile implements LocalStateFile {
  saved: LocalStateSnapshot | null = null;
  saves = 0;
  urgentSaves = 0;
  load(): Promise<Result<LocalStateSnapshot | null, AppError>> { return Promise.resolve(ok(this.saved)); }
  save(state: LocalStateSnapshot, opts?: { urgent?: boolean }): Promise<void> {
    this.saved = structuredClone(state);
    this.saves += 1;
    if (opts?.urgent) this.urgentSaves += 1;
    return Promise.resolve();
  }
}

export class InMemoryStartsFile implements StartsFile {
  starts: Date[] = [];
  recordStart(at: Date): Promise<Date[]> { this.starts = [...this.starts, at].slice(-20); return Promise.resolve([...this.starts]); }
}

export class InMemorySpool implements Spool {
  lines: HistoryRecord[] = [];
  capacity = Number.POSITIVE_INFINITY;
  append(records: ReadonlyArray<HistoryRecord>): Promise<{ appended: number; dropped: number }> {
    const room = Math.max(0, this.capacity - this.lines.length);
    this.lines.push(...records.slice(0, room));
    return Promise.resolve({ appended: Math.min(room, records.length), dropped: Math.max(0, records.length - room) });
  }
  async drain(write: (batch: ReadonlyArray<HistoryRecord>) => Promise<WriteOutcome>): Promise<{ replayed: number } & WriteOutcome> {
    const batch = this.lines;
    const r = await write(batch);
    this.lines = [];
    return { replayed: batch.length, ...r };
  }
  sizeBytes(): number { return this.lines.length * 100; }
}
```

`v2/services/monitor/test/fakes/world.fake.ts`:

```ts
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import { EVENTS, type AppError, type DlqRecord, type DlqRedriveResponse, type MonitorSnapshot } from '@jeeta/contracts';
import type { BestEffortEvents } from '../../src/application/ports/best-effort-events.port';
import type { LivePublisher } from '../../src/application/ports/best-effort-events.port';
import type { DlqPublisher, DlqRedriver } from '../../src/application/ports/dlq.port';
import type { ProbeTargets } from '../../src/application/ports/probe-targets.port';
import type { RecoveryCommands } from '../../src/application/ports/recovery.port';
import type { SecretSealer } from '../../src/application/ports/secret-sealer.port';

/** Records the best-effort events; each `data` must pass its EVENTS schema (the adapter would drop it otherwise). */
export class RecordingEvents implements BestEffortEvents {
  readonly published: Array<{ type: string; data: unknown; correlationId: string | null }> = [];
  publish(type: Parameters<BestEffortEvents['publish']>[0], data: unknown, correlationId: string | null): void {
    EVENTS[type].data.parse(data);
    this.published.push({ type, data, correlationId });
  }
  ofType(type: string): unknown[] { return this.published.filter((p) => p.type === type).map((p) => p.data); }
}

export class RecordingLive implements LivePublisher {
  readonly snapshots: MonitorSnapshot[] = [];
  publish(snapshot: MonitorSnapshot): void { this.snapshots.push(snapshot); }
}

type EmailTargets = Awaited<ReturnType<ProbeTargets['email']>>;
type PhoneTargets = Awaited<ReturnType<ProbeTargets['phone']>>;
export class FakeProbeTargets implements ProbeTargets {
  emailResult: EmailTargets = ok({ business: { mailboxId: '0192d000-0000-7000-8000-0000000000b1', address: 'business@example.com', smtpHost: 'smtp.example.com', aiEnabled: true }, probeAddress: 'probe@example.org' });
  phoneResult: Record<'WHATSAPP' | 'INSTAGRAM', PhoneTargets> = {
    WHATSAPP: ok({ business: { appAccountId: '0192d000-0000-7000-8000-0000000000c1', deviceId: '0192d000-0000-7000-8000-0000000000d1', identity: '+905000000001', aiEnabled: true }, probe: { appAccountId: '0192d000-0000-7000-8000-0000000000c2', identity: '+905000000002' } }),
    INSTAGRAM: ok({ business: null, probe: null }),
  };
  email(): Promise<EmailTargets> { return Promise.resolve(this.emailResult); }
  phone(channel: 'WHATSAPP' | 'INSTAGRAM'): Promise<PhoneTargets> { return Promise.resolve(this.phoneResult[channel]); }
}

export class FakeRecoveryCommands implements RecoveryCommands {
  readonly calls: Array<{ kind: 'mailbox' | 'device'; target: string; action: string; key: string }> = [];
  recoverMailbox(i: { mailboxId: string; action: 'RESTART_WATCHER'; reason: string; key: string }): Promise<Result<void, AppError>> {
    this.calls.push({ kind: 'mailbox', target: i.mailboxId, action: i.action, key: i.key });
    return Promise.resolve(ok(undefined));
  }
  recoverDevice(i: { deviceId: string; rung: 'RECONNECT_ADB' | 'WAKE_SCREEN' | 'RESTART_UI_AUTOMATION' | 'RESTART_APP'; appAccountId: string | null; reason: string; key: string }): Promise<Result<void, AppError>> {
    this.calls.push({ kind: 'device', target: i.deviceId, action: i.rung, key: i.key });
    return Promise.resolve(ok(undefined));
  }
}

export class FakeDlqRedriver implements DlqRedriver {
  readonly calls: Array<{ service: string; stream: string; seq: number; key: string }> = [];
  answer: Result<DlqRedriveResponse, AppError> = ok({ outcome: 'REDRIVEN', errorCode: null, detailCode: null });
  redrive(service: 'mail' | 'conversation' | 'agent' | 'phone', req: { stream: string; seq: number }, key: string): Promise<Result<DlqRedriveResponse, AppError>> {
    this.calls.push({ service, stream: req.stream, seq: req.seq, key });
    return Promise.resolve(this.answer);
  }
}

export class FakeDlqPublisher implements DlqPublisher {
  readonly published: DlqRecord[] = [];
  down = false;
  publish(record: DlqRecord): Promise<Result<void, AppError>> {
    if (this.down) return Promise.resolve(err(domainError('BUS_UNAVAILABLE', 'bus down', { retriable: true })));
    this.published.push(record);
    return Promise.resolve(ok(undefined));
  }
}

/** Reversible stand-in for the secret box: tests check that the plaintext never reaches a record. */
export class FakeSealer implements SecretSealer {
  seal(plain: string, aad: { tenantId: string; table: string; rowId: string }): string {
    return `s1.test.${aad.table}.${aad.rowId}.${Array.from(new TextEncoder().encode(plain), (b) => b.toString(16).padStart(2, '0')).join('')}`;
  }
  open(sealed: string, aad: { tenantId: string; table: string; rowId: string }): Result<string, AppError> {
    const prefix = `s1.test.${aad.table}.${aad.rowId}.`;
    if (!sealed.startsWith(prefix)) return err(domainError('COMMON_INTERNAL', 'bad aad'));
    const hex = sealed.slice(prefix.length);
    const bytes = new Uint8Array((hex.match(/../g) ?? []).map((h) => parseInt(h, 16)));
    return ok(new TextDecoder().decode(bytes));
  }
}
```

`v2/services/monitor/test/fakes/probe-scenario.fake.ts`:

```ts
import type { ProbeKind } from '@jeeta/contracts';
import { classifyProbeFailure, type ProbeFailureFacts } from '../../src/domain/probes/failure-class';
import type { ProbeRunIo, ProbeScenario, ProbeScenarioResult } from '../../src/application/ports/probe-scenario.port';
import type { ProbeRunRecord } from '../../src/application/ports/records';

/**
 * Scripted scenario (the probe framework is proven with it; the real e-mail and phone scenarios are plans 09, 12, 13).
 * Each run takes the next script entry: a result, or failure facts the framework's failure-class rules turn into one.
 */
export class FakeProbeScenario implements ProbeScenario {
  readonly runs: ProbeRunRecord[] = [];
  ready: 'READY' | 'NOT_CONFIGURED' = 'READY';
  constructor(readonly kind: ProbeKind, private readonly script: Array<ProbeScenarioResult | Omit<ProbeFailureFacts, 'kind'>> = []) {}
  push(...steps: Array<ProbeScenarioResult | Omit<ProbeFailureFacts, 'kind'>>): void { this.script.push(...steps); }
  readiness(): Promise<'READY' | 'NOT_CONFIGURED'> { return Promise.resolve(this.ready); }
  run(input: { run: ProbeRunRecord; deadlineMs: number }, io: ProbeRunIo): Promise<ProbeScenarioResult> {
    this.runs.push(input.run);
    io.step({ turn: 1, step: 'monitor.probe-sent', state: 'OK', at: input.run.startedAt, durationMs: null, detail: null });
    const next = this.script.shift() ?? { state: 'PASSED' };
    if ('state' in next) return Promise.resolve(next);
    const c = classifyProbeFailure({ kind: this.kind, ...next });
    return Promise.resolve({ state: 'FAILED', failureClass: c.failureClass, failureCode: c.failureCode, failureTurn: 1 });
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs test/contracts/monitor-store.memory.spec.ts`   Expected: PASS, 8 tests (`monitor stores [memory]`). Then `pnpm --filter @jeeta/monitor exec tsc -p tsconfig.json --noEmit` exits 0.

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/application/ports services/monitor/test/fakes services/monitor/test/contracts/monitor-store.contract.ts services/monitor/test/contracts/monitor-store.memory.spec.ts
git commit -m "feat(v2-monitor): monitor ports, in-memory fakes and the store contract suite"
```


---

### Task 14: The in-memory model and the 1-second tick — one incident, alerted before anything is persisted

Spec §7.6 ("Saniyelik tık", "Bellekte önce, veritabanına sonra"), §9.2–§9.4; contracts §6.6(f) (the computed checks, 03-A5), §6.6(h) (incidents, alerts, escalation), D33 (every `check_state` row at most every 10 s besides transitions), D221. Review Focus 2: NATS down gives ONE P1 incident that every heartbeat, `monitor.bus`, both NATS ports and every `monitor.js-consumer` join, and Postgres down ONE P1 incident that every `<svc>.db`, every readiness failing on it and every check sampled from a service's database join, with no `NO_EVIDENCE` P2 (03-A7, 03-A9); a dead service's checks join its heartbeat and `monitor.service-down` raises it after 60 s; a crash loop is P1; nothing alerts during warm-up. The tick never awaits IO: it hands the alert router its effects, the router delivers in the background, and the write-behind buffer persists afterwards.

**Files:**
- Create: `v2/services/monitor/src/application/monitor-state.ts`, `computed-checks.ts`, `state-mapping.ts`, `views.ts`, `write-behind.ts`
- Create: `v2/services/monitor/src/application/use-cases/route-alerts.use-case.ts`, `ingest-heartbeat.use-case.ts`, `evaluate-tick.use-case.ts`
- Create: `v2/services/monitor/test/fakes/alert-channels.fake.ts`, `v2/services/monitor/test/fakes/monitor-harness.ts`
- Modify: `v2/services/monitor/test/arch/monitor-architecture.spec.ts` (one more case)
- Test: `v2/services/monitor/src/application/use-cases/evaluate-tick.use-case.spec.ts`

**Interfaces:**
- Consumes: every domain module of Tasks 3–12; the ports and fakes of Task 13; `type Clock`, `type IdGenerator`, `FakeClock`, `SequenceIdGenerator` from `@jeeta/kernel`; `MONITOR_WARMUP_MS`, `SPOOL_MAX_BYTES`, `PROBE_KINDS`, `probeCadenceMs`, `type HeartbeatCheck`, `type MonitorSnapshot` and the view types of §6.6(c) from `@jeeta/contracts`.
- Produces: `class MonitorState` (`constructor(bootId: string, startedAt: Date, startedMono: number, deps: { nextId: () => string; refOf: (id: string) => string; clockStep?: ClockStepProbe })`; fields `checks`, `pendingTransitions`, `beats`, `restarts`, `incidents`, `dlq`, `hops`, `evidence`, `slots`, `derived`, `channelHealth`, `attention`, `ticks`, `rollups`, `control`, `alertChannels`, `maintenance`, `targets`, `runs`, `markerMissing`, `deadman`, `starts`, `telegramOffset`, `lastSnapshot`, `ackCache`, `emailBudget`, `probeMailbox`, …; `warmingUp(nowMono)`, `stateOf(checkId)`, `dbUp()`, `linkFacts()`, `ancestors(checkId)`, `feed(reporter, checks, nowMono, nowMs): Transition[]`, `feedComputed(checks, nowMono, nowMs): Transition[]`), `interface ComputedCheck`, `interface RunMemory`, `interface ControlState`; `interface WriteBehindStats`, `computeMonitorChecks(state, input): ComputedCheck[]`; `toCheckStateRecord`, `fromCheckStateRecord`, `toEvidenceRecord`, `fromEvidenceRecord`, `toLocalSnapshot(state, now): LocalStateSnapshot`, `ownHeartbeatChecks(state): HeartbeatCheck[]`; `toIncidentView`, `toProbeRunView`, `toAlertView`, `toDlqView`, `toMaintenanceView`, `toAlertChannelView`; `class WriteBehind { constructor(deps: { history: MonitorHistoryStore; spool: Spool; clock: Clock }); enqueue(records); pending(): number; flush(opts: { dbUp: boolean; diskCritical: boolean }): Promise<void>; stats(): WriteBehindStats }`; `interface ChannelSet`, `interface AlertRouterDeps`, `class AlertRouter { onEffects(effects); onTick(); attention(a): Promise<AlertRecord[]>; digest(c: DigestCounts): Promise<AlertRecord[]>; test(channel): Promise<AlertRecord>; whenIdle(): Promise<void> }`; `class IngestHeartbeatUseCase { execute(hb: Heartbeat): void }`; `interface EvaluateTickDeps`, `class EvaluateTickUseCase { execute(): void }`; the test helpers `FakeAlertChannel`, `FakeChannelSet`, `FakeDeadman`, `FakeChannelFactory`, `makeHarness()` (`clock`, `ids`, `state`, `history`, `spool`, `writeBehind`, `channels`, `events`, `router`, `tick`, `ingest`, `beat(service, checks?)`, `setOwn(fn)`, `restart(service)`, `seconds(n, live?, each?)`), `TEST_TENANT`, `SERVICES`, `check(name, state, at, metrics?)`, `channelRow(kind, at)`.

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/application/use-cases/evaluate-tick.use-case.spec.ts`:

```ts
import { SERVICES, check, makeHarness } from '../../../test/fakes/monitor-harness';

describe('EvaluateTickUseCase (spec §9.2, §9.3, B2)', () => {
  it('a service whose heartbeat stops is red within 6 s and opens one P2 incident with a Telegram notice', async () => {
    const h = makeHarness();
    await h.seconds(61);                                   // past the 60 s warm-up, everything beating
    expect(h.state.stateOf('monitor.heartbeat:mail')).toBe('up');
    expect(h.channels.byChannel.TELEGRAM.sent).toHaveLength(0);
    const alive = SERVICES.filter((s) => s !== 'mail');
    await h.seconds(5, alive);
    expect(h.state.stateOf('monitor.heartbeat:mail')).toBe('up');      // 5 s: stale (yellow), not yet down
    expect(h.state.checks.get('monitor.heartbeat:mail')?.metrics['stale']).toBe(true);
    await h.seconds(1, alive);
    expect(h.state.stateOf('monitor.heartbeat:mail')).toBe('down');    // 6 s after the last beat
    const [incident] = h.state.incidents.unresolved();
    expect(incident).toMatchObject({ rootCheckId: 'monitor.heartbeat:mail', severity: 'P2' });
    expect(h.channels.byChannel.TELEGRAM.texts()[0]).toMatch(/^\[P2\] Servis düştü · [0-9A-F]{6}/);
  });

  it('after 60 s down the P1 child raises the same incident (D240); three beats bring it back and close it', async () => {
    const h = makeHarness();
    await h.seconds(61);
    const alive = SERVICES.filter((s) => s !== 'mail');
    await h.seconds(67, alive);
    expect(h.state.incidents.unresolved()).toHaveLength(1);
    expect(h.state.incidents.unresolved()[0]).toMatchObject({ severity: 'P1', memberCheckIds: ['monitor.service-down:mail'] });
    expect(h.channels.byChannel.TELEGRAM.texts().some((t) => t.includes('(yükseltildi)'))).toBe(true);
    await h.seconds(3);
    expect(h.state.stateOf('monitor.heartbeat:mail')).toBe('up');
    expect(h.state.incidents.unresolved()).toHaveLength(0);
    expect(h.channels.byChannel.TELEGRAM.texts().some((t) => t.startsWith('[DÜZELDİ]'))).toBe(true);
  });

  it('NATS down: one P1 incident that every heartbeat joins, and one Telegram notice (no alarm storm)', async () => {
    const h = makeHarness();
    await h.seconds(61);
    h.setOwn((at) => [check('monitor.db', 'up', at), check('monitor.bus', 'down', at), check('monitor.nats', 'down', at), check('monitor.tick', 'up', at)]);
    await h.seconds(20, []);                               // NATS gone: no heartbeat reaches the monitor
    const open = h.state.incidents.unresolved();
    expect(open).toHaveLength(1);
    expect(open[0]).toMatchObject({ rootCheckId: 'monitor.nats', severity: 'P1' });
    expect([...(open[0]?.memberCheckIds ?? [])].sort()).toEqual(['monitor.bus', ...SERVICES.map((s) => `monitor.heartbeat:${s}`)].sort());
    expect(h.channels.byChannel.TELEGRAM.sent.map((s) => s.msg.kind)).toEqual(['INCIDENT_OPENED']);
  });

  it('the NATS container stopped: both of its ports, /healthz, /jsz and every heartbeat make ONE incident (03-A7)', async () => {
    const h = makeHarness();
    const natsChecks = (at: string, s: 'up' | 'down') => [
      check('monitor.tcp:nats-client', s, at), check('monitor.tcp:nats-monitor', s, at), check('monitor.nats', s, at), check('monitor.bus', s, at),
      check('monitor.js-consumer:monitor--mail', s, at), check('monitor.js-consumer:conversation--mail', s, at),
    ];
    h.setOwn((at) => [check('monitor.db', 'up', at), check('monitor.tick', 'up', at), ...natsChecks(at, 'up')]);
    await h.seconds(61);
    h.setOwn((at) => [check('monitor.db', 'up', at), check('monitor.tick', 'up', at), ...natsChecks(at, 'down')]);
    await h.seconds(20, []);
    const open = h.state.incidents.unresolved();
    expect(open.map((i) => [i.rootCheckId, i.severity])).toEqual([['monitor.tcp:nats-client', 'P1']]);
    expect(open[0]?.memberCheckIds).toEqual(expect.arrayContaining(['monitor.tcp:nats-monitor', 'monitor.nats', 'monitor.js-consumer:monitor--mail', 'monitor.heartbeat:mail']));
    expect(h.channels.byChannel.TELEGRAM.sent.map((s) => s.msg.kind)).toEqual(['INCIDENT_OPENED']);
  });

  it('Postgres down: every <svc>.db, every readiness that fails on it and every check sampled from a database join the Postgres incident (03-A7, 03-A9)', async () => {
    const h = makeHarness();
    const dbServices = ['auth', 'mail', 'conversation', 'agent'] as const;
    const own = (at: string, s: 'up' | 'down') => [check('monitor.db', s, at), check('monitor.bus', 'up', at), check('monitor.nats', 'up', at), check('monitor.tick', 'up', at),
      check('monitor.tcp:postgres', s, at), ...dbServices.map((svc) => check(`monitor.http-ready:${svc}`, s, at))];
    // mail.outbound (P1) is sampled from mail's own database: with Postgres gone mail reports it unknown (03-A9)
    const dbBeats = (s: 'up' | 'down') => () => {
      for (const svc of dbServices) {
        const at = h.clock.wallNowIso();
        h.beat(svc, [check(`${svc}.db`, s, at), ...(svc === 'mail' ? [check('mail.outbound:mbx', s === 'up' ? 'up' : 'unknown', at)] : [])]);
      }
    };
    h.setOwn((at) => own(at, 'up'));
    await h.seconds(61, SERVICES, dbBeats('up'));
    h.setOwn((at) => own(at, 'down'));
    await h.seconds(20, SERVICES, dbBeats('down'));                    // 20 s: past the 10 s (10c) of NO_EVIDENCE
    const open = h.state.incidents.unresolved();
    expect(open.map((i) => [i.rootCheckId, i.severity, i.reasonCode])).toEqual([['monitor.tcp:postgres', 'P1', 'DOWN']]);
    expect(open[0]?.memberCheckIds).toEqual(expect.arrayContaining(['monitor.db', 'mail.db', 'monitor.http-ready:mail', 'monitor.http-ready:agent', 'mail.outbound:mbx']));
    expect(h.channels.byChannel.TELEGRAM.sent.map((s) => s.msg.kind)).toEqual(['INCIDENT_OPENED']);
  });

  it('three restarts within 10 min page P1 as a crash loop even though the service looks up between them', async () => {
    const h = makeHarness();
    await h.seconds(61);
    for (let i = 0; i < 3; i += 1) { h.restart('mail'); await h.seconds(60); }
    expect(h.state.stateOf('monitor.heartbeat:mail')).toBe('up');
    expect(h.state.stateOf('monitor.crash-loop:mail')).toBe('down');
    expect(h.state.incidents.unresolved().find((i) => i.rootCheckId === 'monitor.crash-loop:mail')?.severity).toBe('P1');
    expect(h.channels.byChannel.TELEGRAM.texts().some((t) => t.startsWith('[P1] Çökme döngüsü'))).toBe(true);
  });

  it('a K1 port check reported by a service goes red after 5 bad samples; its transitions reach the write-behind buffer', async () => {
    const h = makeHarness();
    await h.seconds(61);
    await h.seconds(5, SERVICES, () => h.beat('mail', [check('mail.outbound:mbx', 'down', h.clock.wallNowIso())]));
    expect(h.state.stateOf('mail.outbound:0192d000-0000-7000-8000-0000000000b1')).toBe('unknown');
    expect(h.state.stateOf('mail.outbound:mbx')).toBe('down');
    await h.writeBehind.flush({ dbUp: true, diskCritical: false });
    expect([...h.history.transitions.values()].some((t) => t.checkId === 'mail.outbound:mbx' && t.toState === 'down')).toBe(true);
    expect(h.history.incidents.size).toBeGreaterThan(0);
    expect(h.events.ofType('monitor.check-state-changed').length).toBeGreaterThan(0);
  });

  it('opens nothing and sends nothing during warm-up, even with everything down', async () => {
    const h = makeHarness();
    await h.seconds(59, []);
    expect(h.state.incidents.unresolved()).toHaveLength(0);
    expect(h.channels.byChannel.TELEGRAM.sent).toHaveLength(0);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/application/use-cases/evaluate-tick.use-case.spec.ts`   Expected: FAIL with `Cannot find module '../../../test/fakes/monitor-harness' from 'src/application/use-cases/evaluate-tick.use-case.spec.ts'`.

- [ ] **Step 3: Implement**


`v2/services/monitor/src/application/monitor-state.ts`:

```ts
import {
  MONITOR_WARMUP_MS, PROBE_DEPTHS, PROBE_KINDS,
  type Actor, type AiModeValue, type CheckState, type HeartbeatCheck, type MetaRiskAcceptedValue, type MonitorSnapshot, type ServiceName,
  type SendsHaltedValue,
} from '@jeeta/contracts';
import { catalogRow } from '../domain/checks/check-id';
import { DerivedChecks } from '../domain/checks/derived';
import { BeatBoard, RestartLog, WATCHED_SERVICES } from '../domain/checks/heartbeats';
import { applySample, newEntry, type CheckEntry, type Transition } from '../domain/checks/state-machine';
import { AttentionLimiter } from '../domain/alerts/attention-limiter';
import { ChannelHealth, TickHistory } from '../domain/alerts/supervision-signals';
import { DlqIndex } from '../domain/dlq/dlq-index';
import { RollupAccumulator } from '../domain/history/rollup';
import { HopIndex, type ClockStepProbe } from '../domain/hops/hop-index';
import { ancestorsOf, type LinkFacts } from '../domain/incidents/dependency';
import { IncidentBook } from '../domain/incidents/incident-book';
import { ProbeEvidenceBook } from '../domain/probes/probe-evidence';
import type { ProbeSlot } from '../domain/probes/probe-schedule';
import type { AlertChannelRecord, MaintenanceRecord, ProbeRunRecord, ProbeStepRecord } from './ports/records';

export interface ControlState {
  sendsHalted: SendsHaltedValue | null;
  aiMode: AiModeValue | null;
  metaRiskAccepted: MetaRiskAcceptedValue | null;
  /** A key counts as read once kvPoll has answered for it (with a value or with "absent"). */
  read: { sendsHalted: boolean; aiMode: boolean; metaRiskAccepted: boolean };
  /** Monotonic time the control view was last known current: both keys read and the bus connected. */
  confirmedMono: number | null;
}

export interface PhoneTargets {
  business: { appAccountId: string; deviceId: string; identity: string; aiEnabled: boolean } | null;
  probe: { appAccountId: string; identity: string } | null;
}
export interface TargetsView {
  email: { business: { mailboxId: string; address: string; smtpHost: string | null; aiEnabled: boolean } | null; probeAddress: string | null } | null;
  phone: { WHATSAPP: PhoneTargets | null; INSTAGRAM: PhoneTargets | null };
  /** app account id → device id and channel (dependency links "device-of-app", alert text "Kanal"). */
  apps: Map<string, { deviceId: string; channel: 'WHATSAPP' | 'INSTAGRAM' }>;
}

export interface RunMemory { run: ProbeRunRecord; steps: ProbeStepRecord[]; startedMono: number; finishedMono: number | null }

/** A check computed by the monitor itself in the tick (contract addition 03-A5). */
export interface ComputedCheck { name: string; state: CheckState; detail: string | null; metrics: HeartbeatCheck['metrics']; observedAtMs?: number }

/**
 * The monitor's whole in-memory model (spec §7.6 "Bellekte önce"): every structure the tick, the alert router and the
 * queries read. Nothing here does IO; the write-behind buffer and the local state file persist it.
 */
export class MonitorState {
  readonly checks = new Map<string, CheckEntry>();
  pendingTransitions: Transition[] = [];
  readonly beats = new BeatBoard(WATCHED_SERVICES);
  restarts = new RestartLog();
  readonly incidents: IncidentBook;
  dlq = new DlqIndex();
  readonly hops: HopIndex;
  evidence = new ProbeEvidenceBook(PROBE_KINDS);
  slots: ProbeSlot[] = PROBE_KINDS.flatMap((kind) => PROBE_DEPTHS.map((depth) => ({ kind, depth, lastFinishedAtMs: null, retry: null, deferredUntilMs: null })));
  readonly derived = new DerivedChecks();
  readonly channelHealth = new ChannelHealth();
  readonly attention = new AttentionLimiter();
  readonly ticks = new TickHistory();
  readonly rollups = new RollupAccumulator();
  control: ControlState = { sendsHalted: null, aiMode: null, metaRiskAccepted: null, read: { sendsHalted: false, aiMode: false, metaRiskAccepted: false }, confirmedMono: null };
  alertChannels: AlertChannelRecord[] = [];
  maintenance: MaintenanceRecord[] = [];
  targets: TargetsView = { email: null, phone: { WHATSAPP: null, INSTAGRAM: null }, apps: new Map() };
  readonly runs = new Map<string, RunMemory>();
  markerMissing: Array<{ runId: string | null; receivedMono: number }> = [];
  readonly deadman = { lastAliveMono: null as number | null, lastAliveOk: null as boolean | null, failReported: false, inFlight: false, lastAttemptMono: null as number | null };
  /** Wall ms of the operator's run-probe requests (OPERATOR_PROBE_MAX_PER_HOUR). */
  operatorProbes: number[] = [];
  /** A run-probe series with count > 1 (CANARY, CANARY_SPACING_MS apart): started by the scheduler when due. */
  canaryQueue: Array<{ kind: 'WHATSAPP' | 'INSTAGRAM'; depth: 'transport' | 'full'; runId: string; dueAtMs: number; requestedBy: Actor }> = [];
  starts: Date[] = [];
  telegramOffset: number | null = null;
  snapshotSeq = 0;
  lastSnapshot: MonitorSnapshot | null = null;
  digestLastDay: string | null = null;
  pruneLastOkMono: number | null = null;
  /** Incidents whose first notice a maintenance window suppressed (sent when the window ends). */
  readonly deferredOpenings = new Set<string>();
  /** `${checkId}|${action}` → wall ms of the L1 recovery commands sent (3 per hour). */
  readonly recoveryLog = new Map<string, number[]>();
  /** ack-incident's in-memory idempotency (D65): key → stored reply, kept 24 h. */
  readonly ackCache = new Map<string, { atMono: number; response: unknown }>();
  /** The 5 % e-mail budget as the scheduler last computed it (MonitorSnapshot.probeEmailBudget). */
  emailBudget = { usedLast24h: 0, limit: 0 };
  /** ProbeMailboxView of q.alert-channels; plan 09 (set-probe-mailbox, the marker key) keeps it current. */
  probeMailbox = { configured: false, masked: null as string | null, verifiedAt: null as string | null, lastErrorCode: null as string | null, markerKeyDeliveredAt: null as string | null };
  /** Monotonic time every check_state row was last written (D33: at most every 10 s besides transitions). */
  checkStateWrittenMono = 0;

  constructor(
    readonly bootId: string,
    readonly startedAt: Date,
    readonly startedMono: number,
    deps: { nextId: () => string; refOf: (id: string) => string; clockStep?: ClockStepProbe },
  ) {
    this.incidents = new IncidentBook(deps);
    this.hops = new HopIndex(deps.clockStep ?? ((service, fromMs, toMs) => this.clockStepWithin(service, fromMs, toMs)));
  }

  warmingUp(nowMono: number): boolean {
    return nowMono - this.startedMono < MONITOR_WARMUP_MS;
  }

  stateOf(checkId: string): CheckState {
    return this.checks.get(checkId)?.state ?? 'unknown';
  }

  dbUp(): boolean {
    return this.stateOf('monitor.db') === 'up';
  }

  linkFacts(): LinkFacts {
    return {
      reporterOf: (id) => this.checks.get(id)?.reporter ?? null,
      deviceOfApp: (acct) => this.targets.apps.get(acct)?.deviceId ?? null,
      businessAppOf: (ch) => this.targets.phone[ch]?.business?.appAccountId ?? null,
      businessMailboxId: () => this.targets.email?.business?.mailboxId ?? null,
    };
  }

  ancestors(checkId: string): string[] {
    return ancestorsOf(checkId, this.linkFacts());
  }

  /** Feeds a reporter's checks as samples of the state machine (spec §9.3); returns the transitions they caused. */
  feed(reporter: ServiceName, checks: ReadonlyArray<Pick<HeartbeatCheck, 'name' | 'state' | 'observedAt' | 'detail' | 'metrics' | 'ref'>>, nowMono: number, nowMs: number): Transition[] {
    const out: Transition[] = [];
    for (const c of checks) {
      let e = this.checks.get(c.name);
      if (!e) {
        e = newEntry(c.name, reporter, catalogRow(c.name, reporter), nowMono, nowMs);
        this.checks.set(c.name, e);
      }
      e.reporter = reporter;
      const t = applySample(e, { state: c.state, observedAtMs: Date.parse(c.observedAt), detail: c.detail, metrics: c.metrics, ref: c.ref }, nowMono, nowMs);
      if (t) out.push(t);
    }
    return out;
  }

  feedComputed(checks: readonly ComputedCheck[], nowMono: number, nowMs: number): Transition[] {
    return this.feed('monitor', checks.map((c) => ({
      name: c.name, state: c.state, observedAt: new Date(c.observedAtMs ?? nowMs).toISOString(), detail: c.detail, metrics: c.metrics, ref: null,
    })), nowMono, nowMs);
  }

  /** D59: a clock step reported on <svc>.clock-step (metric lastStepAt) inside the window drops a hop duration. */
  private clockStepWithin(service: ServiceName, fromMs: number, toMs: number): boolean {
    const at = this.checks.get(`${service}.clock-step`)?.metrics['lastStepAt'];
    if (typeof at !== 'string') return false;
    const t = Date.parse(at);
    return t >= fromMs && t <= toMs;
  }
}
```

`v2/services/monitor/src/application/computed-checks.ts`:

```ts
import { ALERT_DELIVERY_CHANNELS, PROBE_KINDS, SPOOL_MAX_BYTES, type ProbeDepth, type ProbeKind } from '@jeeta/contracts';
import { RESTART_SUBJECTS, WATCHED_SERVICES, serviceDownState } from '../domain/checks/heartbeats';
import { alertingState, deadmanState } from '../domain/alerts/supervision-signals';
import type { ComputedCheck, MonitorState } from './monitor-state';

export interface WriteBehindStats {
  pendingRecords: number; lastFlushAgeMs: number | null; spoolBytes: number; spoolDroppedTotal: number; spoolOrphansTotal: number;
  /** 03-A3: rows the database refused; growing means a bug, so it pages like a drop. */
  rejectedTotal: number; droppedGrewLastMinute: boolean;
}

export interface ComputeInput {
  nowMono: number;
  nowMs: number;
  cadenceOf: (kind: ProbeKind, depth: ProbeDepth) => number;
  writeBehind: WriteBehindStats;
  /** True when an enabled DEADMAN row with an aliveUrl exists. */
  deadmanConfigured: boolean;
}

const RETENTION_DUE_MS = 7_200_000; // monitor.retention: the hourly prune not ok for 2 h (contracts §6.6(f))

/**
 * Every check the monitor computes from its in-memory model each tick (contract addition 03-A5): heartbeats and the P1
 * service-down child, restarts and crash loops, dead letters, hop latency, alert channels and alerting, the derived
 * checks, the K3 probe checks, the dead-man switch, the write-behind buffer and the retention job.
 */
export function computeMonitorChecks(state: MonitorState, i: ComputeInput): ComputedCheck[] {
  const out: ComputedCheck[] = [];
  const warm = state.warmingUp(i.nowMono);
  for (const service of WATCHED_SERVICES) {
    const beat = state.beats.evaluate(service, i.nowMono, warm);
    out.push({ name: `monitor.heartbeat:${service}`, state: beat.state, detail: beat.stale ? 'STALE' : null, metrics: beat.metrics });
    out.push({ name: `monitor.service-down:${service}`, state: serviceDownState(beat), detail: null, metrics: { downForMs: beat.downForMs } });
  }
  for (const subject of RESTART_SUBJECTS) {
    const r = state.restarts.evaluate(subject, i.nowMs);
    out.push({ name: `monitor.restarts:${subject}`, state: r.restarts, detail: null, metrics: r.metrics });
    out.push({ name: `monitor.crash-loop:${subject}`, state: r.crashLoop, detail: null, metrics: r.metrics });
  }
  for (const c of state.dlq.evaluate()) out.push({ name: c.checkId, state: c.state, detail: null, metrics: c.metrics });
  for (const c of state.hops.latencyChecks()) out.push({ name: c.checkId, state: c.state, detail: null, metrics: c.metrics });
  const channels: Array<{ enabled: boolean; state: ComputedCheck['state'] }> = [];
  for (const channel of ALERT_DELIVERY_CHANNELS) {
    const enabled = state.alertChannels.some((r) => r.kind === channel && r.enabled);
    const s = state.channelHealth.sample(channel, enabled, i.nowMs);
    out.push({ name: `monitor.alert-channel:${channel}`, state: s.state, detail: s.detail, metrics: s.metrics, observedAtMs: s.observedAtMs });
    channels.push({ enabled, state: state.stateOf(`monitor.alert-channel:${channel}`) });
  }
  out.push({ name: 'monitor.alerting', state: alertingState(channels), detail: null, metrics: { enabledChannels: channels.filter((c) => c.enabled).length } });
  for (const d of state.derived.evaluate([...state.checks.values()], i.nowMono)) out.push({ name: d.checkId, state: d.state, detail: d.detail, metrics: d.metrics });
  for (const kind of PROBE_KINDS) {
    for (const depth of ['transport', 'full'] as const) {
      for (const c of state.evidence.checks(kind, depth, i.cadenceOf(kind, depth), i.nowMs)) out.push({ name: c.checkId, state: c.state, detail: c.detail, metrics: c.metrics });
    }
    const cls = state.evidence.classCheck(kind);
    out.push({ name: cls.checkId, state: cls.state, detail: cls.detail, metrics: cls.metrics });
  }
  const dm = deadmanState({
    configured: i.deadmanConfigured,
    lastAliveAgeMs: state.deadman.lastAliveMono === null ? null : i.nowMono - state.deadman.lastAliveMono,
    lastAliveOk: state.deadman.lastAliveOk,
    failReported: state.deadman.failReported,
  });
  out.push({ name: 'monitor.deadman', state: dm.state, detail: null, metrics: dm.metrics });
  const wb = i.writeBehind;
  const wbDown = wb.spoolBytes >= 0.9 * SPOOL_MAX_BYTES || wb.droppedGrewLastMinute;
  out.push({
    name: 'monitor.write-behind', state: wbDown ? 'down' : 'up', detail: wbDown ? 'SPOOL_FULL' : null,
    metrics: { pendingRecords: wb.pendingRecords, lastFlushAgeMs: wb.lastFlushAgeMs, spoolBytes: wb.spoolBytes, spoolDroppedTotal: wb.spoolDroppedTotal, spoolOrphansTotal: wb.spoolOrphansTotal, rejectedTotal: wb.rejectedTotal },
  });
  const lastOkAgeMs = i.nowMono - (state.pruneLastOkMono ?? state.startedMono);
  out.push({
    name: 'monitor.retention', state: !state.dbUp() ? 'unknown' : lastOkAgeMs > RETENTION_DUE_MS ? 'down' : 'up',
    detail: state.dbUp() ? null : 'DB_DOWN', metrics: { lastOkAgeMs },
  });
  return out;
}
```

`v2/services/monitor/src/application/state-mapping.ts`:

```ts
import type { HeartbeatCheck } from '@jeeta/contracts';
import { catalogRow } from '../domain/checks/check-id';
import { newEntry, type CheckEntry } from '../domain/checks/state-machine';
import type { Evidence } from '../domain/probes/probe-evidence';
import type { MonitorState } from './monitor-state';
import type { CheckStateRecord, LocalStateSnapshot, ProbeEvidenceRecord } from './ports/records';

export function toCheckStateRecord(e: CheckEntry, now: Date): CheckStateRecord {
  return {
    checkId: e.checkId, reporter: e.reporter, tier: e.tier, state: e.state, since: new Date(e.sinceMs),
    observedAt: e.observedAtMs === null ? null : new Date(e.observedAtMs), detail: e.detail, metrics: e.metrics, ref: e.ref,
    badStreak: e.badStreak, goodStreak: e.goodStreak, updatedAt: now,
  };
}

/** A check restored after a restart: its state and streaks come back; its sample age starts again (stale after 2c). */
export function fromCheckStateRecord(r: CheckStateRecord, nowMono: number): CheckEntry {
  const e = newEntry(r.checkId, r.reporter, catalogRow(r.checkId, r.reporter), nowMono, r.since.getTime());
  Object.assign(e, {
    state: r.state, observedAtMs: r.observedAt?.getTime() ?? null, detail: r.detail, metrics: r.metrics, ref: r.ref,
    badStreak: r.badStreak, goodStreak: r.goodStreak, unknownSinceMono: r.state === 'unknown' ? nowMono : null,
    notUpSinceMono: r.state === 'up' ? null : nowMono,
  });
  return e;
}

export function toEvidenceRecord(e: Evidence): ProbeEvidenceRecord {
  const d = (ms: number | null): Date | null => (ms === null ? null : new Date(ms));
  return {
    kind: e.kind, depth: e.depth, lastSuccessAt: d(e.lastSuccessAtMs), lastFinishedAt: d(e.lastFinishedAtMs), lastClass: e.lastClass,
    failedSinceSuccess: e.failedSinceSuccess, probeSideSinceSuccess: e.probeSideSinceSuccess, lastPauseEndedAt: d(e.lastPauseEndedAtMs),
  };
}

export function fromEvidenceRecord(r: ProbeEvidenceRecord): Omit<Evidence, 'systemSideStreak' | 'pausedReason' | 'lastState'> {
  const ms = (x: Date | null): number | null => (x === null ? null : x.getTime());
  return {
    kind: r.kind, depth: r.depth, lastSuccessAtMs: ms(r.lastSuccessAt), lastFinishedAtMs: ms(r.lastFinishedAt), lastClass: r.lastClass,
    failedSinceSuccess: r.failedSinceSuccess, probeSideSinceSuccess: r.probeSideSinceSuccess, lastPauseEndedAtMs: ms(r.lastPauseEndedAt),
  };
}

/** The content of state.json (contracts §6.6(b) "Local files"; D221, D237). */
export function toLocalSnapshot(state: MonitorState, now: Date): LocalStateSnapshot {
  const restarts: Record<string, Date[]> = {};
  for (const [subject, times] of Object.entries(state.restarts.toJSON())) restarts[subject] = times.map((t) => new Date(t));
  return {
    writtenAt: now, bootId: state.bootId,
    checks: [...state.checks.values()].map((e) => toCheckStateRecord(e, now)),
    unresolvedIncidents: state.incidents.unresolved().map((i) => ({ ...i, memberCheckIds: [...i.memberCheckIds] })),
    alertChannels: state.alertChannels.map((c) => ({ ...c })),
    probeEvidence: state.evidence.all().map(toEvidenceRecord),
    restarts,
    telegramUpdateOffset: state.telegramOffset,
    deadLetters: state.dlq.all().map((d) => ({ record: d.record, redrive: d.redrive })),
  };
}

/** The monitor's view of its own checks, published on v2.sys.hb.monitor (03-A5). */
export function ownHeartbeatChecks(state: MonitorState): HeartbeatCheck[] {
  return [...state.checks.values()].filter((e) => e.reporter === 'monitor').map((e) => ({
    name: e.checkId, state: e.state, since: new Date(e.sinceMs).toISOString(),
    observedAt: new Date(e.observedAtMs ?? e.sinceMs).toISOString(), detail: e.detail, metrics: e.metrics, ref: e.ref,
  }));
}
```

`v2/services/monitor/src/application/views.ts`:

```ts
import { checkCatalogEntry, dlqSeverity, type AlertChannelKind, type RpcResponse } from '@jeeta/contracts';
import { isRedrivable, type DeadLetterEntry } from '../domain/dlq/dlq-index';
import type { IncidentData, IncidentRecovery } from '../domain/incidents/incident-book';
import type { AlertChannelRecord, AlertRecord, MaintenanceRecord, ProbeRunRecord, ProbeStepRecord } from './ports/records';

type IncidentView = RpcResponse<'v2.monitor.cmd.ack-incident'>;
type ProbeRunView = RpcResponse<'v2.monitor.q.probe-runs'>['runs'][number];
type AlertView = RpcResponse<'v2.monitor.cmd.test-alert'>;
type DlqView = RpcResponse<'v2.monitor.q.dlq'>['records'][number];
type MaintenanceView = RpcResponse<'v2.monitor.cmd.set-maintenance'>['window'];
type AlertChannelView = RpcResponse<'v2.monitor.q.alert-channels'>['channels'][number];

const iso = (d: Date | null): string | null => (d === null ? null : d.toISOString());

export function toIncidentView(i: IncidentData, recoveries: readonly IncidentRecovery[]): IncidentView {
  return {
    id: i.id, shortRef: i.shortRef, rootCheckId: i.rootCheckId, reasonCode: i.reasonCode, severity: i.severity, state: i.state,
    memberCheckIds: [...i.memberCheckIds], cause: i.cause, openedAt: i.openedAt.toISOString(), alertedAt: iso(i.alertedAt),
    ackedAt: iso(i.ackedAt), ackedBy: i.ackedBy, ackSource: i.ackSource, resolvedAt: iso(i.resolvedAt), escalationStep: i.escalationStep,
    lastNotifiedAt: iso(i.lastNotifiedAt),
    recoveries: recoveries.map((r) => ({ at: r.at.toISOString(), action: r.action, outcome: r.outcome, errorCode: r.errorCode })),
  };
}

export function toProbeRunView(r: ProbeRunRecord, steps: readonly ProbeStepRecord[]): ProbeRunView {
  return {
    id: r.id, kind: r.kind, depth: r.depth, trigger: r.trigger, turns: r.turns, state: r.state, failureClass: r.failureClass,
    failureCode: r.failureCode, failureTurn: r.failureTurn, retryOfRunId: r.retryOfRunId, retryNo: r.retryNo, requestedBy: r.requestedBy,
    startedAt: r.startedAt.toISOString(), finishedAt: iso(r.finishedAt), totalMs: r.totalMs,
    steps: steps.map((s) => ({ turn: s.turn, seq: s.seq, step: s.step, state: s.state, at: s.at.toISOString(), durationMs: s.durationMs, detail: s.detail })),
  };
}

export function toAlertView(a: AlertRecord): AlertView {
  return {
    id: a.id, incidentId: a.incidentId, conversationId: a.conversationId, kind: a.kind, channel: a.channel, severity: a.severity,
    status: a.status, suppressedReason: a.suppressedReason, reasonCode: a.reasonCode, errorCode: a.errorCode, durationMs: a.durationMs,
    createdAt: a.createdAt.toISOString(),
  };
}

export function toDlqView(e: DeadLetterEntry): DlqView {
  const r = e.record;
  return {
    source: r.source, service: r.service, consumer: r.consumer, stream: r.stream, seq: r.seq, subject: r.subject, errorCode: r.errorCode,
    detailCode: r.detailCode, deliveryCount: r.deliveryCount, failedAt: r.failedAt, severity: dlqSeverity(r), redrivable: isRedrivable(r.consumer),
    redrive: e.redrive === null ? null : { at: e.redrive.at.toISOString(), outcome: e.redrive.outcome },
  };
}

export function toMaintenanceView(w: MaintenanceRecord): MaintenanceView {
  return {
    id: w.id, checkIds: [...w.checkIds], startsAt: w.startsAt.toISOString(), endsAt: w.endsAt.toISOString(), reason: w.reason,
    createdBy: w.createdBy, cancelledAt: iso(w.cancelledAt),
  };
}

export function toAlertChannelView(kind: AlertChannelKind, row: AlertChannelRecord | undefined): AlertChannelView {
  if (!row) return { kind, configured: false, enabled: false, masked: null, verifiedAt: null, lastOkAt: null, lastCheckedAt: null, lastErrorCode: null, updatedAt: null };
  return {
    kind, configured: true, enabled: row.enabled, masked: row.masked, verifiedAt: iso(row.verifiedAt), lastOkAt: iso(row.lastOkAt),
    lastCheckedAt: iso(row.lastCheckedAt), lastErrorCode: row.lastErrorCode, updatedAt: row.updatedAt.toISOString(),
  };
}

/** True for a catalog check id or pattern (maintenance windows and dependency facts use it). */
export const knownCheck = (id: string): boolean => checkCatalogEntry(id) !== null;
```

`v2/services/monitor/src/application/write-behind.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import type { WriteBehindStats } from './computed-checks';
import type { MonitorHistoryStore, WriteOutcome } from './ports/history-store.port';
import type { Spool } from './ports/local-state.port';
import type { HistoryRecord } from './ports/records';

/** Records waiting in memory while neither Postgres nor the spool takes them (disk ≥ 95 %): the oldest go first. */
const MAX_QUEUED = 20_000;

/**
 * Spec §7.6 "Bellekte önce, veritabanına sonra": every transition, incident, alert, probe run, rollup and audit row
 * goes here first; `flush()` (ticker monitor.flush, 1 s) writes it to v2_monitor while Postgres is up — the spool file
 * first, in file order — and to the bounded spool file while it is not. At disk ≥ 95 % spool appends stop (spec §9.7);
 * the records then wait in memory, bounded.
 */
export class WriteBehind {
  private queue: HistoryRecord[] = [];
  private lastFlushMono: number | null = null;
  private dropped = 0;
  private orphans = 0;
  private rejected = 0;
  private readonly dropTimes: number[] = [];

  constructor(private readonly deps: { history: MonitorHistoryStore; spool: Spool; clock: Clock }) {}

  enqueue(records: ReadonlyArray<HistoryRecord>): void {
    this.queue.push(...records);
    if (this.queue.length > MAX_QUEUED) this.drop(this.queue.splice(0, this.queue.length - MAX_QUEUED).length);
  }

  pending(): number {
    return this.queue.length;
  }

  async flush(opts: { dbUp: boolean; diskCritical: boolean }): Promise<void> {
    if (this.queue.length === 0 && this.deps.spool.sizeBytes() === 0) { this.lastFlushMono = this.deps.clock.monotonicMs(); return; }
    const batch = this.queue.splice(0);
    if (opts.dbUp) {
      try {
        if (this.deps.spool.sizeBytes() > 0) this.count(await this.deps.spool.drain((b) => this.deps.history.writeBatch(b)));
        if (batch.length > 0) this.count(await this.deps.history.writeBatch(batch));
        this.lastFlushMono = this.deps.clock.monotonicMs();
        return;
      } catch {
        // Postgres went away mid-flush: writeBatch is idempotent, so the batch goes to the spool and is replayed later.
      }
    }
    if (opts.diskCritical) { this.queue.unshift(...batch); this.enqueue([]); return; }
    try {
      const r = await this.deps.spool.append(batch);
      this.drop(r.dropped);
      this.lastFlushMono = this.deps.clock.monotonicMs();
    } catch {
      this.queue.unshift(...batch);
      this.enqueue([]);
    }
  }

  stats(): WriteBehindStats {
    const now = this.deps.clock.monotonicMs();
    while (this.dropTimes.length > 0 && now - (this.dropTimes[0] ?? 0) > 60_000) this.dropTimes.shift();
    return {
      pendingRecords: this.queue.length, lastFlushAgeMs: this.lastFlushMono === null ? null : now - this.lastFlushMono,
      spoolBytes: this.deps.spool.sizeBytes(), spoolDroppedTotal: this.dropped, spoolOrphansTotal: this.orphans, rejectedTotal: this.rejected,
      droppedGrewLastMinute: this.dropTimes.length > 0,
    };
  }

  private count(o: WriteOutcome): void {
    this.orphans += o.orphans;
    if (o.rejected > 0) { this.rejected += o.rejected; this.dropTimes.push(this.deps.clock.monotonicMs()); }
  }

  private drop(n: number): void {
    if (n <= 0) return;
    this.dropped += n;
    this.dropTimes.push(this.deps.clock.monotonicMs());
  }
}
```

`v2/services/monitor/src/application/use-cases/route-alerts.use-case.ts`:

```ts
import type { Clock, IdGenerator } from '@jeeta/kernel';
import type { AlertDeliveryChannel, AlertSuppressionReason, AttentionKind, ChannelKind, Severity } from '@jeeta/contracts';
import {
  renderAttentionAlert, renderAttentionSummary, renderDigest, renderIncidentAlert, renderTest,
  type AlertText, type AlertTextContext, type DigestCounts,
} from '../../domain/alerts/alert-text';
import { dueEscalation, failoverOrder, openingNotice, resolvedNotice, type Notice } from '../../domain/alerts/escalation';
import { silencedByMaintenance } from '../../domain/alerts/maintenance';
import type { IncidentData, IncidentEffect } from '../../domain/incidents/incident-book';
import type { MonitorState } from '../monitor-state';
import type { AlertChannel } from '../ports/alert-channel.port';
import type { BestEffortEvents } from '../ports/best-effort-events.port';
import type { AlertRecord, HistoryRecord } from '../ports/records';
import { toAlertView, toIncidentView } from '../views';

/** The channels built from the alert_channels rows (rebuilt by the composition when a row changes). */
export interface ChannelSet { get(channel: AlertDeliveryChannel): { channel: AlertChannel | null; enabled: boolean } }

export interface AlertRouterDeps {
  state: MonitorState; clock: Clock; ids: IdGenerator;
  channels: ChannelSet; text: AlertTextContext;
  writeBehind: { enqueue(records: ReadonlyArray<HistoryRecord>): void };
  events: BestEffortEvents;
  /** Called after every delivery decision that changed an incident (the composition saves state.json urgently). */
  onIncidentChanged?: () => void;
}

const PRIORITY = (s: Severity | null): 'urgent' | 'high' | 'normal' => (s === 'P1' ? 'urgent' : s === 'P2' ? 'high' : 'normal');

/**
 * Spec §9.4 alert routing, memory first (spec §7.6): every decision is taken on the in-memory incident and sent at once;
 * the alerts rows and the incident's new notification fields reach Postgres later through the write-behind buffer. A
 * delivery never blocks the tick (each attempt is bounded at 10 s by the adapter); a failed delivery moves on to the
 * next channel at once. The best-effort events go out after the alert.
 */
export class AlertRouter {
  private readonly inFlight = new Set<Promise<unknown>>();

  constructor(private readonly d: AlertRouterDeps) {}

  /** Opening, raising and resolving notices for the incident effects of one tick. */
  onEffects(effects: readonly IncidentEffect[]): void {
    const now = this.d.clock.wallNow();
    for (const f of effects) {
      if (f.kind === 'CHANGED') continue;
      const i = f.incident;
      if (f.kind === 'RESOLVED') {
        this.d.state.deferredOpenings.delete(i.id);
        const n = resolvedNotice(i);
        this.track(this.dispatch(n, i, now).then(() => this.d.events.publish('monitor.incident-closed', { incident: this.view(i) }, null)));
        continue;
      }
      const silenced = silencedByMaintenance(this.d.state.maintenance, i.rootCheckId, i.severity, now.getTime(), i.memberCheckIds);
      const n = openingNotice(i, f.kind === 'OPENED' ? 'INCIDENT_OPENED' : 'SEVERITY_RAISED', silenced);
      const patch: Partial<IncidentData> = {};
      // alertedAt anchors the P1 ladder: a raise to P1 starts it again from the raise (spec §9.4, 03-A10)
      if (f.kind === 'OPENED' || i.alertedAt === null || (f.kind === 'RAISED' && i.severity === 'P1')) patch.alertedAt = now;
      if (n !== null && n.suppressed === null) patch.lastNotifiedAt = now;
      // a notice a window held back (an opening, or a raise during planned phone work) goes out when the window ends
      if (n !== null && n.suppressed === 'MAINTENANCE') this.d.state.deferredOpenings.add(i.id);
      this.patch(i, patch, now);
      const done = this.dispatch(n, i, now);
      if (f.kind === 'OPENED') this.track(done.then(() => this.d.events.publish('monitor.incident-opened', { incident: this.view(i) }, null)));
    }
  }

  /** Escalations, reminders, notices deferred by maintenance, and the attention summary (spec §9.4). The escalation and
   *  reminder times are the incident's stored wall-clock times (persisted timers, spec §6.4; escalation.ts). */
  onTick(): void {
    const now = this.d.clock.wallNow();
    const nowMs = now.getTime();
    for (const i of this.d.state.incidents.unresolved()) {
      const silenced = silencedByMaintenance(this.d.state.maintenance, i.rootCheckId, i.severity, nowMs, i.memberCheckIds);
      const deferred = !silenced && this.d.state.deferredOpenings.has(i.id);
      const out = dueEscalation(i, nowMs, { silencedByMaintenance: silenced, openingDeferred: deferred });
      if (deferred) this.d.state.deferredOpenings.delete(i.id);
      if (out.notices.length === 0) continue;
      this.patch(i, { ...out.patch, lastNotifiedAt: now }, now);
      for (const n of out.notices) this.track(this.dispatch(n, i, now));
    }
    const summary = this.d.state.attention.dueSummary(nowMs);
    if (summary !== null) this.track(this.send(chain('ATTENTION_SUMMARY', 'ATTENTION_SUMMARY'), renderAttentionSummary(summary, this.d.text), now));
  }

  /** One operator notification (the limiter has already admitted it). */
  attention(a: { conversationId: string; kind: AttentionKind; code: string | null; channel: ChannelKind }): Promise<AlertRecord[]> {
    const n: Notice = { ...chain('ATTENTION', a.code ?? a.kind), conversationId: a.conversationId };
    return this.track(this.send(n, renderAttentionAlert(a, this.d.text), this.d.clock.wallNow()));
  }

  digest(counts: DigestCounts): Promise<AlertRecord[]> {
    return this.track(this.send({ ...chain('DAILY_DIGEST', 'DAILY_DIGEST'), severity: 'P3' }, renderDigest(counts, this.d.text), this.d.clock.wallNow()));
  }

  /** v2.monitor.cmd.test-alert: that channel only; FAILED is a result, not an error. */
  async test(channel: AlertDeliveryChannel): Promise<AlertRecord> {
    const n: Notice = { kind: 'TEST', severity: null, incidentId: null, conversationId: null, reasonCode: 'TEST', plan: { mode: 'single', channel }, suppressed: null };
    const rows = await this.track(this.send(n, renderTest(channel, this.d.text), this.d.clock.wallNow()));
    const row = rows[0];
    if (!row) throw new Error('test-alert produced no row');
    return row;
  }

  /** Resolves when every delivery started so far has finished (tests, graceful shutdown). */
  async whenIdle(): Promise<void> {
    while (this.inFlight.size > 0) await Promise.allSettled([...this.inFlight]);
  }

  private dispatch(n: Notice | null, i: IncidentData, now: Date): Promise<AlertRecord[]> {
    if (n === null) return Promise.resolve([]);
    const rootDetail = this.d.state.checks.get(i.rootCheckId)?.detail ?? null;
    return this.track(this.send(n, renderIncidentAlert(n.kind, i, rootDetail, this.d.text, now.getTime()), now));
  }

  private async send(n: Notice, text: AlertText, now: Date): Promise<AlertRecord[]> {
    const rows: AlertRecord[] = [];
    if (n.suppressed !== null) {
      rows.push(this.row(n, 'TELEGRAM', 'SUPPRESSED', n.suppressed, null, null, null, now));
    } else if (n.plan.mode === 'single') {
      rows.push(await this.attempt(n.plan.channel, n, text));
    } else if (n.plan.mode === 'chain') {
      for (const c of n.plan.channels) {
        const r = await this.attempt(c, n, text);
        rows.push(r);
        if (r.status === 'SENT') break;
      }
    } else {
      const reached = new Set<AlertDeliveryChannel>();
      for (const first of n.plan.channels) {
        if (reached.has(first)) continue;
        for (const c of failoverOrder(first, reached)) {
          const r = await this.attempt(c, n, text);
          rows.push(r);
          if (r.status === 'SENT') { reached.add(c); break; }
        }
      }
    }
    this.d.writeBehind.enqueue(rows.map((row) => ({ k: 'alert' as const, row })));
    for (const row of rows) this.d.events.publish('monitor.alert-sent', { alert: toAlertView(row) }, null);
    return rows;
  }

  /** The IncidentView of monitor.incident-opened / -closed, read when the event is published (after the alert). */
  private view(i: IncidentData) {
    const now = this.d.state.incidents.get(i.id) ?? i;
    return toIncidentView(now, this.d.state.incidents.recoveriesOf(i.id));
  }

  private async attempt(c: AlertDeliveryChannel, n: Notice, text: AlertText): Promise<AlertRecord> {
    const built = this.d.channels.get(c);
    const started = this.d.clock.monotonicMs();
    const at = this.d.clock.wallNow();
    if (built.channel === null || !built.channel.configured()) return this.row(n, c, 'SUPPRESSED', 'NOT_CONFIGURED', null, null, null, at);
    if (!built.enabled) return this.row(n, c, 'SUPPRESSED', 'DISABLED', null, null, null, at);
    const r = await built.channel.send(text, { priority: PRIORITY(n.severity) });
    const doneAt = this.d.clock.wallNow();
    const durationMs = Math.round(this.d.clock.monotonicMs() - started);
    if (r.ok) {
      this.d.state.channelHealth.record(c, true, doneAt.getTime(), null);
      return this.row(n, c, 'SENT', null, r.value.providerMessageId, null, durationMs, at);
    }
    const code = typeof r.error.details?.['errorCode'] === 'string' ? (r.error.details['errorCode'] as string) : r.error.code;
    this.d.state.channelHealth.record(c, false, doneAt.getTime(), code);
    return this.row(n, c, 'FAILED', null, null, code, durationMs, at);
  }

  private row(n: Notice, channel: AlertDeliveryChannel, status: AlertRecord['status'], suppressedReason: AlertSuppressionReason | null,
    providerMessageId: string | null, errorCode: string | null, durationMs: number | null, at: Date): AlertRecord {
    return {
      id: this.d.ids.next(), incidentId: n.incidentId, conversationId: n.conversationId, kind: n.kind, channel, severity: n.severity,
      status, suppressedReason, reasonCode: n.reasonCode, providerMessageId, errorCode, durationMs, createdAt: at,
    };
  }

  private patch(i: IncidentData, fields: Partial<IncidentData>, now: Date): void {
    const updated = this.d.state.incidents.patch(i.id, fields, now);
    if (updated) {
      this.d.writeBehind.enqueue([{ k: 'incident', row: { ...updated, memberCheckIds: [...updated.memberCheckIds] } }]);
      this.d.onIncidentChanged?.();
    }
  }

  private track<T>(p: Promise<T>): Promise<T> {
    this.inFlight.add(p);
    void p.finally(() => this.inFlight.delete(p)).catch(() => undefined);
    return p;
  }
}

function chain(kind: Notice['kind'], reasonCode: string): Notice {
  return { kind, severity: null, incidentId: null, conversationId: null, reasonCode, plan: { mode: 'chain', channels: ['TELEGRAM', 'NTFY', 'EMAIL'] }, suppressed: null };
}
```

`v2/services/monitor/src/application/use-cases/ingest-heartbeat.use-case.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import type { Heartbeat } from '@jeeta/contracts';
import { systemdRestartIncrements } from '../../domain/checks/heartbeats';
import type { MonitorState } from '../monitor-state';

/**
 * One `v2.sys.hb.<service>` beat (spec §9.2): its receipt time on the monitor's monotonic clock (D60), a restart when
 * instance or startedAt changed, the phone's systemd restart counters (D227), and every check it carries as a sample.
 * The monitor's own beat is ignored here: its checks are fed in-process by the tick (03-A5).
 */
export class IngestHeartbeatUseCase {
  constructor(private readonly d: { state: MonitorState; clock: Clock }) {}

  execute(hb: Heartbeat): void {
    if (hb.service === 'monitor') return;
    const { state, clock } = this.d;
    const nowMono = clock.monotonicMs();
    const nowMs = clock.wallNow().getTime();
    if (state.beats.record(hb, nowMono).restarted) state.restarts.record(hb.service, nowMs);
    if (hb.service === 'phone') {
      for (const [check, key, subject] of [['phone.adb-server', 'systemdRestarts.adb', 'adb'], ['phone.appium-server', 'systemdRestarts.appium', 'appium']] as const) {
        const now = hb.checks.find((c) => c.name === check);
        if (!now) continue;
        const n = systemdRestartIncrements(state.checks.get(check)?.metrics, now.metrics, key);
        for (let i = 0; i < n; i += 1) state.restarts.record(subject, nowMs);
      }
    }
    state.pendingTransitions.push(...state.feed(hb.service, hb.checks, nowMono, nowMs));
  }
}
```

`v2/services/monitor/src/application/use-cases/evaluate-tick.use-case.ts`:

```ts
import type { Clock, IdGenerator } from '@jeeta/kernel';
import type { HeartbeatCheck, ProbeDepth, ProbeKind } from '@jeeta/contracts';
import { applyStaleness, type Transition } from '../../domain/checks/state-machine';
import type { IncidentEffect } from '../../domain/incidents/incident-book';
import { computeMonitorChecks, type WriteBehindStats } from '../computed-checks';
import type { MonitorState } from '../monitor-state';
import type { BestEffortEvents } from '../ports/best-effort-events.port';
import type { HistoryRecord } from '../ports/records';
import { toCheckStateRecord } from '../state-mapping';

const CHECK_STATE_FLUSH_MS = 10_000;   // D33: every row at most every 10 s besides transitions

export interface EvaluateTickDeps {
  state: MonitorState;
  clock: Clock;
  ids: IdGenerator;
  /** The monitor's own HealthRegistry.evaluateAll(): standard checks, monitor.tick and the IO samplers (03-A5). */
  ownChecks: () => HeartbeatCheck[];
  clockStepSuppressed: () => boolean;
  busConnected: () => boolean;
  cadenceOf: (kind: ProbeKind, depth: ProbeDepth) => number;
  deadmanConfigured: () => boolean;
  writeBehind: { enqueue(records: ReadonlyArray<HistoryRecord>): void; stats(): WriteBehindStats };
  router: { onEffects(effects: readonly IncidentEffect[]): void; onTick(): void };
  events: BestEffortEvents;
  /** Everything the tick hands on, in order, each non-blocking: dead-man, self-healing, snapshot + live tick, state.json. */
  after: { deadman(): void; recovery(): void; snapshot(): void; saveLocalState(urgent: boolean): void };
}

/**
 * The 1 s step of spec §7.6 / §9 (`monitor.tick`): own checks and the computed checks become samples, stale samples
 * turn unknown, the incident book decides, the router alerts (before anything is persisted), then the write-behind
 * records, the best-effort events, the rollups, the dead-man ping, self-healing, the snapshot and state.json follow.
 * It never awaits IO.
 */
export class EvaluateTickUseCase {
  constructor(private readonly d: EvaluateTickDeps) {}

  execute(): void {
    const { state, clock } = this.d;
    const nowMono = clock.monotonicMs();
    const now = clock.wallNow();
    const nowMs = now.getTime();
    state.ticks.record(nowMono);
    const transitions: Transition[] = state.pendingTransitions;
    state.pendingTransitions = [];
    transitions.push(...state.feed('monitor', this.d.ownChecks(), nowMono, nowMs));
    if (this.d.busConnected() && state.control.read.sendsHalted && state.control.read.aiMode) state.control.confirmedMono = nowMono;
    transitions.push(...state.feedComputed(computeMonitorChecks(state, {
      nowMono, nowMs, cadenceOf: this.d.cadenceOf, writeBehind: this.d.writeBehind.stats(), deadmanConfigured: this.d.deadmanConfigured(),
    }), nowMono, nowMs));
    const suppressed = this.d.clockStepSuppressed();
    for (const e of state.checks.values()) {
      const t = applyStaleness(e, nowMono, nowMs, suppressed);
      if (t) transitions.push(t);
    }

    const effects = state.incidents.step({ nowMono, now, warmingUp: state.warmingUp(nowMono), checks: state.checks, ancestors: (id) => state.ancestors(id) });
    this.d.router.onEffects(effects);
    this.d.router.onTick();

    const records: HistoryRecord[] = [];
    const changed = new Set<string>();
    for (const t of transitions) {
      changed.add(t.checkId);
      const incidentId = state.incidents.incidentOf(t.checkId)?.incident.id ?? null;
      records.push({ k: 'transition', row: { id: this.d.ids.next(), checkId: t.checkId, fromState: t.from, toState: t.to, at: new Date(t.atMs), detail: t.detail, incidentId } });
      const e = state.checks.get(t.checkId);
      if (e) {
        this.d.events.publish('monitor.check-state-changed', {
          checkId: t.checkId, reporter: e.reporter, tier: e.tier, severity: e.severity, from: t.from, to: t.to, at: new Date(t.atMs).toISOString(),
          detail: t.detail, incidentId,
        }, null);
      }
    }
    const flushAll = nowMono - state.checkStateWrittenMono >= CHECK_STATE_FLUSH_MS;
    if (flushAll) state.checkStateWrittenMono = nowMono;
    for (const e of state.checks.values()) {
      if (flushAll || changed.has(e.checkId)) records.push({ k: 'check-state', row: toCheckStateRecord(e, now) });
      const latency = e.metrics['latencyMs'];
      state.rollups.addState(e.checkId, e.state, typeof latency === 'number' ? latency : null, nowMs);
    }
    for (const f of effects) records.push({ k: 'incident', row: { ...f.incident, memberCheckIds: [...f.incident.memberCheckIds] } });
    this.d.writeBehind.enqueue(records);

    this.d.after.deadman();
    this.d.after.recovery();
    this.d.after.snapshot();
    this.d.after.saveLocalState(transitions.length > 0 || effects.length > 0);
  }
}
```

`v2/services/monitor/test/fakes/alert-channels.fake.ts`:

```ts
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { AlertDeliveryChannel, AppError } from '@jeeta/contracts';
import type { AlertChannel, AlertChannelConfig, AlertChannelFactory, AlertMessage, TelegramAckSource, TelegramUpdate } from '../../src/application/ports/alert-channel.port';
import type { DeadmanPinger } from '../../src/application/ports/deadman.port';
import type { ChannelSet } from '../../src/application/use-cases/route-alerts.use-case';

const failure = (errorCode: string): AppError => domainError('COMMON_INTERNAL', 'delivery failed', { retriable: true, details: { errorCode } });

/** In-memory alert channel: records every message; `failing` makes send and selfCheck fail with HTTP_502. */
export class FakeAlertChannel implements AlertChannel, TelegramAckSource {
  readonly sent: Array<{ msg: AlertMessage; priority: string }> = [];
  readonly replies: Array<{ chatId: string; text: string }> = [];
  failing = false;
  isConfigured = true;
  private updates: TelegramUpdate[] = [];
  constructor(readonly channel: AlertDeliveryChannel) {}
  configured(): boolean { return this.isConfigured; }
  send(msg: AlertMessage, opts: { priority: 'urgent' | 'high' | 'normal' }): Promise<Result<{ providerMessageId: string | null; durationMs: number }, AppError>> {
    if (this.failing) return Promise.resolve(err(failure('HTTP_502')));
    this.sent.push({ msg, priority: opts.priority });
    return Promise.resolve(ok({ providerMessageId: `${this.channel}-${this.sent.length}`, durationMs: 1 }));
  }
  selfCheck(): Promise<Result<void, AppError>> { return Promise.resolve(this.failing ? err(failure('HTTP_502')) : ok(undefined)); }
  verifyLogin(): Promise<Result<void, AppError>> { return this.selfCheck(); }
  pushUpdate(u: TelegramUpdate): void { this.updates.push(u); }
  getUpdates(offset: number | null): Promise<Result<TelegramUpdate[], AppError>> {
    return Promise.resolve(ok(this.updates.filter((u) => offset === null || u.updateId >= offset)));
  }
  reply(chatId: string, text: string): Promise<Result<void, AppError>> { this.replies.push({ chatId, text }); return Promise.resolve(ok(undefined)); }
  texts(): string[] { return this.sent.map((s) => s.msg.text); }
}

/** The three delivery channels, each enabled unless switched off. */
export class FakeChannelSet implements ChannelSet {
  readonly byChannel = { TELEGRAM: new FakeAlertChannel('TELEGRAM'), NTFY: new FakeAlertChannel('NTFY'), EMAIL: new FakeAlertChannel('EMAIL') };
  readonly enabled: Record<AlertDeliveryChannel, boolean> = { TELEGRAM: true, NTFY: true, EMAIL: true };
  get(channel: AlertDeliveryChannel): { channel: AlertChannel | null; enabled: boolean } {
    return { channel: this.byChannel[channel], enabled: this.enabled[channel] };
  }
}

export class FakeDeadman implements DeadmanPinger {
  readonly pings: Array<{ check: string; outcome: string }> = [];
  failing = false;
  ping(check: 'ALIVE' | 'EMAIL' | 'WHATSAPP' | 'INSTAGRAM', outcome: 'ok' | 'fail'): Promise<Result<void, AppError>> {
    this.pings.push({ check, outcome });
    return Promise.resolve(this.failing ? err(failure('HTTP_500')) : ok(undefined));
  }
}

/** Builds fake channels from configurations and remembers the last one built per kind. */
export class FakeChannelFactory implements AlertChannelFactory {
  readonly built: { TELEGRAM?: FakeAlertChannel; NTFY?: FakeAlertChannel; EMAIL?: FakeAlertChannel; DEADMAN?: FakeDeadman } = {};
  failVerify = false;
  telegram(_cfg: AlertChannelConfig<'TELEGRAM'>): FakeAlertChannel { return this.make('TELEGRAM'); }
  ntfy(_cfg: AlertChannelConfig<'NTFY'>): FakeAlertChannel { return this.make('NTFY'); }
  email(_cfg: AlertChannelConfig<'EMAIL'>): FakeAlertChannel { return this.make('EMAIL'); }
  deadman(_cfg: AlertChannelConfig<'DEADMAN'>): FakeDeadman { const d = new FakeDeadman(); this.built.DEADMAN = d; return d; }
  private make(kind: AlertDeliveryChannel): FakeAlertChannel {
    const c = new FakeAlertChannel(kind);
    c.failing = this.failVerify;
    this.built[kind] = c;
    return c;
  }
}
```

`v2/services/monitor/test/fakes/monitor-harness.ts`:

```ts
import { FakeClock, SequenceIdGenerator } from '@jeeta/kernel';
import { probeCadenceMs, type Heartbeat, type HeartbeatCheck, type ServiceName } from '@jeeta/contracts';
import { MonitorState } from '../../src/application/monitor-state';
import type { AlertChannelRecord } from '../../src/application/ports/records';
import { EvaluateTickUseCase } from '../../src/application/use-cases/evaluate-tick.use-case';
import { IngestHeartbeatUseCase } from '../../src/application/use-cases/ingest-heartbeat.use-case';
import { AlertRouter } from '../../src/application/use-cases/route-alerts.use-case';
import { WriteBehind } from '../../src/application/write-behind';
import { FakeChannelSet } from './alert-channels.fake';
import { InMemoryMonitorHistoryStore, InMemorySpool } from './history.fake';
import { RecordingEvents } from './world.fake';

export const TEST_TENANT = '01900000-0000-7000-8000-000000000001';
export const SERVICES: ServiceName[] = ['auth', 'mail', 'conversation', 'agent', 'phone', 'gateway'];

export const check = (name: string, state: HeartbeatCheck['state'], at: string, metrics: HeartbeatCheck['metrics'] = {}): HeartbeatCheck =>
  ({ name, state, since: at, observedAt: at, detail: null, metrics, ref: null });

export function channelRow(kind: AlertChannelRecord['kind'], at: Date): AlertChannelRecord {
  return { id: `0192d000-0000-7000-8000-00000000f0${kind.length}${kind.charCodeAt(0) % 10}`, kind, enabled: true, sealed: 's1.test', masked: '…', verifiedAt: at, lastOkAt: at, lastCheckedAt: at, lastErrorCode: null, updatedBy: { kind: 'system', id: 'monitor:test' }, updatedAt: at };
}

/** The application wired with in-memory adapters and a fake clock (no NATS, no Postgres, no timers). */
export function makeHarness() {
  const clock = new FakeClock();
  const ids = new SequenceIdGenerator(clock);
  const state = new MonitorState(ids.next(), clock.wallNow(), clock.monotonicMs(), {
    nextId: () => ids.next(), refOf: (id) => id.replace(/-/g, '').slice(-6).toUpperCase(),
  });
  const history = new InMemoryMonitorHistoryStore();
  const spool = new InMemorySpool();
  const writeBehind = new WriteBehind({ history, spool, clock });
  const channels = new FakeChannelSet();
  const events = new RecordingEvents();
  const router = new AlertRouter({
    state, clock, ids, channels, events, writeBehind,
    text: { consoleUrl: 'https://console.example.org', channelOfAppAccount: () => null, hex6: (v) => v.replace(/-/g, '').slice(0, 6) },
  });
  let own: (at: string) => HeartbeatCheck[] = (at) => [check('monitor.db', 'up', at), check('monitor.bus', 'up', at), check('monitor.nats', 'up', at), check('monitor.tick', 'up', at)];
  const tick = new EvaluateTickUseCase({
    state, clock, ids, ownChecks: () => own(clock.wallNowIso()), clockStepSuppressed: () => false, busConnected: () => true,
    cadenceOf: (k, d) => probeCadenceMs(k, d, 'workspace'), deadmanConfigured: () => false, writeBehind, router, events,
    after: { deadman: () => undefined, recovery: () => undefined, snapshot: () => undefined, saveLocalState: () => undefined },
  });
  const ingest = new IngestHeartbeatUseCase({ state, clock });
  for (const c of ['TELEGRAM', 'NTFY', 'EMAIL'] as const) {
    state.alertChannels.push(channelRow(c, clock.wallNow()));
    state.channelHealth.record(c, true, clock.wallNow().getTime(), null);
  }
  const seq = new Map<ServiceName, number>();
  const startedAt = new Map<ServiceName, string>(SERVICES.map((s) => [s, clock.wallNowIso()]));
  const beat = (service: ServiceName, checks: HeartbeatCheck[] = []): void => {
    const n = (seq.get(service) ?? -1) + 1;
    seq.set(service, n);
    const hb: Heartbeat = { service, instance: `${service}:1`, version: '0.1.0', startedAt: startedAt.get(service) ?? clock.wallNowIso(), seq: n, at: clock.wallNowIso(), checks };
    ingest.execute(hb);
  };
  return {
    clock, ids, state, history, spool, writeBehind, channels, events, router, tick, ingest, beat,
    setOwn(fn: (at: string) => HeartbeatCheck[]): void { own = fn; },
    restart(service: ServiceName): void { startedAt.set(service, clock.wallNowIso()); seq.set(service, -1); },
    /** n seconds: advance 1 s, let `live` services beat, run the tick. */
    async seconds(n: number, live: readonly ServiceName[] = SERVICES, each?: () => void): Promise<void> {
      for (let i = 0; i < n; i += 1) {
        await clock.advance(1_000);
        for (const s of live) beat(s);
        each?.();
        tick.execute();
      }
      await router.whenIdle();
    },
  };
}
```

In `v2/services/monitor/test/arch/monitor-architecture.spec.ts`, append this case inside the `describe` block, after the `process.env` case:

```ts
  it('memory first (spec §7.6): no use case awaits the history store before it alerts — the router never sees it', () => {
    const router = readFileSync(join(SRC, 'application/use-cases/route-alerts.use-case.ts'), 'utf8');
    expect(/history|MonitorHistoryStore|UnitOfWork/.test(stripComments(router))).toBe(false);
  });
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/application/use-cases/evaluate-tick.use-case.spec.ts`   Expected: PASS, 8 tests.

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs test/arch`   Expected: PASS, 10 tests. Negative control (run it once, then revert): append `export const leak = Date.now();` to `src/application/computed-checks.ts` and run the architecture test — expected FAIL in `rule 2` naming `src/application/computed-checks.ts: \bDate\.now\(`; `git checkout services/monitor/src/application/computed-checks.ts` and it passes again.

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/application services/monitor/test/fakes services/monitor/test/arch
git commit -m "feat(v2-monitor): in-memory model, computed checks, write-behind and the 1 s tick with memory-first alerting"
```


---

### Task 15: Alert routing, acks from the console and from Telegram

Spec §9.4 (failover on a non-2xx answer or 10 s; P1 escalation ntfy +10 min, e-mail +30 min, reminder every 30 min, never silenced but for planned phone work; a P2 raised to P1 starts the ladder from the raise and drops a prior ack (03-A10); P2 reminder every 4 h until acked; a maintenance window defers a P2 opening; "Düzeldi" to every channel that carried the incident; ack by `/ack <REF>` from the configured chat by long poll, outbound only), §7.6 (ack works without Postgres); contracts §6.6(c) `v2.monitor.cmd.ack-incident` (memory idempotency, 24 h key cache, D65), D215, D216, 03-A6 (Telegram replies, suppressed rows).

**Files:**
- Create: `v2/services/monitor/src/application/use-cases/ack-incident.use-case.ts`, `v2/services/monitor/src/application/use-cases/poll-telegram-acks.use-case.ts`
- Test: `v2/services/monitor/src/application/use-cases/route-alerts.use-case.spec.ts`

**Interfaces:**
- Consumes: `AlertRouter`, `makeHarness`, `FakeChannelSet` (Task 14); `IncidentBook.ack`, `byShortRef` (Task 6); `telegramAckReply` (Task 8); `TELEGRAM_ACK_RE` from `@jeeta/contracts`; `TelegramAckSource` (Task 13).
- Produces: `interface AckDeps { state; clock; ids; writeBehind: { enqueue(r): void }; saveUrgent: () => void }`, `persistAck(d: AckDeps, incidentId, actor, source: 'CONSOLE' | 'TELEGRAM', correlationId: string | null): void`, `class AckIncidentUseCase { execute(req: { incidentId: string; note: string | null }, ctx: { actor: Actor; idempotencyKey: string; correlationId: string }): Result<IncidentView, AppError> }`; `class PollTelegramAcksUseCase { constructor(d: AckDeps & { source: () => { ack: TelegramAckSource; chatId: string } | null }); execute(signal: AbortSignal): Promise<void> }`.

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/application/use-cases/route-alerts.use-case.spec.ts`:

```ts
import type { IncidentData } from '../../domain/incidents/incident-book';
import { SERVICES, makeHarness } from '../../../test/fakes/monitor-harness';
import { AckIncidentUseCase } from './ack-incident.use-case';
import { PollTelegramAcksUseCase } from './poll-telegram-acks.use-case';

const MIN = 60_000;
function load(h: ReturnType<typeof makeHarness>, over: Partial<IncidentData> = {}): IncidentData {
  const now = h.clock.wallNow();
  const i: IncidentData = {
    id: '0192d000-0000-7000-8000-0000000000e1', shortRef: 'E1E1E1', rootCheckId: 'monitor.tcp:postgres', reasonCode: 'DOWN', severity: 'P1',
    state: 'OPEN', memberCheckIds: [], cause: null, openedAt: now, alertedAt: null, ackedAt: null, ackedBy: null, ackSource: null,
    ackNote: null, resolvedAt: null, escalationStep: 0, lastNotifiedAt: null, reminderCount: 0, updatedAt: now, ...over,
  };
  h.state.incidents.load([i]);
  return h.state.incidents.get(i.id)!;
}

describe('AlertRouter (spec §9.4, D215)', () => {
  it('a failed Telegram delivery moves to ntfy at once; both attempts are alert rows; the failure feeds channel health', async () => {
    const h = makeHarness();
    h.channels.byChannel.TELEGRAM.failing = true;
    const i = load(h);
    h.router.onEffects([{ kind: 'OPENED', incident: i }]);
    await h.router.whenIdle();
    expect(h.channels.byChannel.NTFY.sent.map((s) => [s.msg.kind, s.priority])).toEqual([['INCIDENT_OPENED', 'urgent']]);
    await h.writeBehind.flush({ dbUp: true, diskCritical: false });
    expect([...h.history.alerts.values()].map((a) => [a.channel, a.status, a.errorCode])).toEqual([['TELEGRAM', 'FAILED', 'HTTP_502'], ['NTFY', 'SENT', null]]);
    expect(h.state.channelHealth.lastOf('TELEGRAM')).toMatchObject({ ok: false, errorCode: 'HTTP_502' });
    expect(i.alertedAt).not.toBeNull();
  });
  it('a channel that is not configured or disabled is a SUPPRESSED row and the chain goes on', async () => {
    const h = makeHarness();
    h.channels.byChannel.TELEGRAM.isConfigured = false;
    h.channels.enabled.NTFY = false;
    h.router.onEffects([{ kind: 'OPENED', incident: load(h) }]);
    await h.router.whenIdle();
    await h.writeBehind.flush({ dbUp: true, diskCritical: false });
    expect([...h.history.alerts.values()].map((a) => [a.channel, a.status, a.suppressedReason])).toEqual([
      ['TELEGRAM', 'SUPPRESSED', 'NOT_CONFIGURED'], ['NTFY', 'SUPPRESSED', 'DISABLED'], ['EMAIL', 'SENT', null],
    ]);
  });
  it('P1 not acked: ntfy at +10 min, e-mail at +30 min, then a reminder 30 min after the last notice; an ack stops escalation', async () => {
    const h = makeHarness();
    const i = load(h);
    h.router.onEffects([{ kind: 'OPENED', incident: i }]);
    await h.clock.advance(10 * MIN);
    h.router.onTick();
    await h.clock.advance(20 * MIN);
    h.router.onTick();
    await h.router.whenIdle();
    expect(h.channels.byChannel.NTFY.texts()[0]).toContain('(onaylanmadı)');
    expect(h.channels.byChannel.EMAIL.sent).toHaveLength(1);
    expect(i.escalationStep).toBe(2);
    await h.clock.advance(30 * MIN);
    h.router.onTick();
    await h.router.whenIdle();
    expect(h.channels.byChannel.TELEGRAM.texts().filter((t) => t.includes('(hatırlatma)'))).toHaveLength(1);
    const j = load(h, { id: '0192d000-0000-7000-8000-0000000000e2', shortRef: 'E2E2E2', alertedAt: h.clock.wallNow(), lastNotifiedAt: h.clock.wallNow(), ackedAt: h.clock.wallNow() });
    await h.clock.advance(10 * MIN);
    h.router.onTick();
    expect(j.escalationStep).toBe(0);
  });
  it('maintenance suppresses a P2 incident of a listed check; when the window ends the first notice goes out', async () => {
    const h = makeHarness();
    const start = h.clock.wallNow();
    h.state.maintenance = [{ id: '0192d000-0000-7000-8000-0000000000a9', checkIds: ['mail.folder-sync'], startsAt: start, endsAt: new Date(start.getTime() + 10 * MIN), reason: 'test', createdBy: { kind: 'system', id: 'monitor:test' }, cancelledAt: null, createdAt: start }];
    const i = load(h, { rootCheckId: 'mail.folder-sync:mbx', severity: 'P2' });
    h.router.onEffects([{ kind: 'OPENED', incident: i }]);
    await h.router.whenIdle();
    expect(h.channels.byChannel.TELEGRAM.sent).toHaveLength(0);
    await h.clock.advance(10 * MIN);
    h.router.onTick();
    await h.router.whenIdle();
    expect(h.channels.byChannel.TELEGRAM.sent.map((s) => s.msg.kind)).toEqual(['INCIDENT_OPENED']);
  });
  it('never silences a P1 by maintenance', async () => {
    const h = makeHarness();
    const start = h.clock.wallNow();
    h.state.maintenance = [{ id: '0192d000-0000-7000-8000-0000000000a8', checkIds: ['monitor.tcp'], startsAt: start, endsAt: new Date(start.getTime() + 10 * MIN), reason: 'test', createdBy: { kind: 'system', id: 'monitor:test' }, cancelledAt: null, createdAt: start }];
    h.router.onEffects([{ kind: 'OPENED', incident: load(h) }]);
    await h.router.whenIdle();
    expect(h.channels.byChannel.TELEGRAM.sent).toHaveLength(1);
  });
  it('a P2 raised to P1 drops the ack and starts the ladder from the raise: ntfy 10 min after the raise, not after the opening (03-A10)', async () => {
    const h = makeHarness();
    await h.seconds(61);
    const alive = SERVICES.filter((x) => x !== 'mail');
    await h.seconds(7, alive);                                                  // mail's heartbeat is down: the P2 incident
    const id = h.state.incidents.unresolved()[0]?.id ?? '';
    h.state.incidents.ack(id, { kind: 'operator', id: '0192d000-0000-7000-8000-00000000aaaa', stepUpAt: 0 }, 'CONSOLE', null, h.clock.wallNow());
    await h.seconds(60, alive);                                                 // monitor.service-down:mail raises it
    const raised = h.state.incidents.get(id);
    expect(raised).toMatchObject({ severity: 'P1', state: 'OPEN', ackedAt: null, escalationStep: 0 });
    expect(h.channels.byChannel.TELEGRAM.texts().some((t) => t.includes('(yükseltildi)'))).toBe(true);
    const raisedAt = raised?.alertedAt?.getTime() ?? 0;
    expect(raisedAt).toBeGreaterThan(raised?.openedAt.getTime() ?? 0);
    const ntfy = () => h.channels.byChannel.NTFY.sent.filter((x) => x.msg.ref === raised?.shortRef);
    while (h.clock.wallNow().getTime() - raisedAt < 9.5 * MIN) await h.seconds(1, alive);
    expect(ntfy()).toHaveLength(0);                                             // counted from the opening it would be out by now
    while (h.clock.wallNow().getTime() - raisedAt < 10 * MIN) await h.seconds(1, alive);
    expect(ntfy().map((x) => [x.msg.kind, x.priority])).toEqual([['INCIDENT_ESCALATED', 'urgent']]);
  });
  it('planned phone work: a window over the phone heartbeat and its service-down holds the P1 back; its end sends the first notice and starts the ladder (spec §9.4, 03-A10)', async () => {
    const h = makeHarness();
    await h.seconds(61);
    const start = h.clock.wallNow();
    h.state.maintenance = [{ id: '0192d000-0000-7000-8000-0000000000a7', checkIds: ['monitor.heartbeat:phone', 'monitor.service-down:phone'], startsAt: start, endsAt: new Date(start.getTime() + 10 * MIN), reason: 'recording session', createdBy: { kind: 'system', id: 'monitor:test' }, cancelledAt: null, createdAt: start }];
    const alive = SERVICES.filter((x) => x !== 'phone');
    await h.seconds(2 * 60, alive);                                            // down at 6 s, raised to P1 by service-down at ~66 s
    const phone = h.state.incidents.unresolved().find((i) => i.rootCheckId === 'monitor.heartbeat:phone');
    expect(phone).toMatchObject({ severity: 'P1', memberCheckIds: ['monitor.service-down:phone'] });
    // (the harness runs no monitor.alert-channel-check ticker: other incidents may come and go; only the phone's counts)
    const told = (c: 'TELEGRAM' | 'NTFY') => h.channels.byChannel[c].sent.filter((x) => x.msg.ref === phone?.shortRef).map((x) => x.msg.kind);
    expect(told('TELEGRAM')).toEqual([]);
    while (h.clock.wallNow().getTime() <= start.getTime() + 10 * MIN) await h.seconds(1, alive);
    expect(told('TELEGRAM')).toEqual(['INCIDENT_OPENED']);
    expect(told('NTFY')).toEqual([]);                                           // the ladder starts at the window's end
    expect(phone?.alertedAt?.getTime()).toBeGreaterThan(start.getTime() + 10 * MIN - 1);
  });
});

describe('acks (spec §9.4; D65, D216)', () => {
  const deps = (h: ReturnType<typeof makeHarness>) => ({ state: h.state, clock: h.clock, ids: h.ids, writeBehind: h.writeBehind, saveUrgent: () => undefined });
  it('ack-incident works in memory, is idempotent per key, and knows a missing incident', async () => {
    const h = makeHarness();
    const i = load(h);
    const ack = new AckIncidentUseCase(deps(h));
    const ctx = { actor: { kind: 'operator' as const, id: '0192d000-0000-7000-8000-00000000aaaa', stepUpAt: 0 }, idempotencyKey: 'k-1', correlationId: '0192d000-0000-7000-8000-00000000cccc' };
    const first = ack.execute({ incidentId: i.id, note: null }, ctx);
    expect(first).toMatchObject({ ok: true, value: { state: 'ACKED', ackSource: 'CONSOLE' } });
    expect(ack.execute({ incidentId: i.id, note: null }, ctx)).toEqual(first);
    expect(ack.execute({ incidentId: '0192d000-0000-7000-8000-0000000000ff', note: null }, { ...ctx, idempotencyKey: 'k-2' })).toMatchObject({ ok: false, error: { code: 'MONITOR_INCIDENT_NOT_FOUND' } });
    await h.writeBehind.flush({ dbUp: true, diskCritical: false });
    expect([...h.history.audit.values()].map((a) => a.action)).toEqual(['INCIDENT_ACKED']);
  });
  it('a Telegram "/ack <ref>" from the configured chat acks the incident and answers in plain text; other chats are ignored', async () => {
    const h = makeHarness();
    const i = load(h);
    const tg = h.channels.byChannel.TELEGRAM;
    tg.pushUpdate({ updateId: 10, chatId: '-999', text: `/ack ${i.shortRef}` });
    tg.pushUpdate({ updateId: 11, chatId: '-100', text: `/ack ${i.shortRef.toLowerCase()}` });
    tg.pushUpdate({ updateId: 12, chatId: '-100', text: '/ack 000000' });
    await new PollTelegramAcksUseCase({ ...deps(h), source: () => ({ ack: tg, chatId: '-100' }) }).execute(new AbortController().signal);
    expect(i).toMatchObject({ state: 'ACKED', ackSource: 'TELEGRAM', ackedBy: { kind: 'system', id: 'monitor:telegram-ack' } });
    expect(tg.replies.map((r) => r.text)).toEqual([`Onaylandı: ${i.shortRef}`, 'Açık olay bulunamadı: 000000']);
    expect(h.state.telegramOffset).toBe(13);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/application/use-cases/route-alerts.use-case.spec.ts`   Expected: FAIL with `Cannot find module './ack-incident.use-case' from 'src/application/use-cases/route-alerts.use-case.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/application/use-cases/ack-incident.use-case.ts`:

```ts
import { domainError, err, ok, type Clock, type IdGenerator, type Result } from '@jeeta/kernel';
import type { Actor, AppError, RpcResponse } from '@jeeta/contracts';
import type { MonitorState } from '../monitor-state';
import type { HistoryRecord } from '../ports/records';
import { toIncidentView } from '../views';

type IncidentView = RpcResponse<'v2.monitor.cmd.ack-incident'>;
const KEY_TTL_MS = 86_400_000;   // D65: the ack's idempotency key cache lives 24 h

export interface AckDeps { state: MonitorState; clock: Clock; ids: IdGenerator; writeBehind: { enqueue(r: ReadonlyArray<HistoryRecord>): void }; saveUrgent: () => void }

export function persistAck(d: AckDeps, incidentId: string, actor: Actor, source: 'CONSOLE' | 'TELEGRAM', correlationId: string | null): void {
  const i = d.state.incidents.get(incidentId);
  if (!i) return;
  d.writeBehind.enqueue([
    { k: 'incident', row: { ...i, memberCheckIds: [...i.memberCheckIds] } },
    { k: 'audit', row: { id: d.ids.next(), at: d.clock.wallNow(), actor, action: 'INCIDENT_ACKED', targetKind: 'incident', targetId: incidentId, correlationId, detail: { source } } },
  ]);
  d.saveUrgent();
}

/**
 * v2.monitor.cmd.ack-incident (contracts §6.6(c)): works without the database — applied in memory, idempotent through
 * an in-memory 24 h key cache (D65), persisted by write-behind. An ack stops escalation (P1) or reminders (P2).
 */
export class AckIncidentUseCase {
  constructor(private readonly d: AckDeps) {}

  execute(req: { incidentId: string; note: string | null }, ctx: { actor: Actor; idempotencyKey: string; correlationId: string }): Result<IncidentView, AppError> {
    const { state, clock } = this.d;
    const nowMono = clock.monotonicMs();
    for (const [k, v] of state.ackCache) if (nowMono - v.atMono > KEY_TTL_MS) state.ackCache.delete(k);
    const stored = state.ackCache.get(ctx.idempotencyKey);
    if (stored) return ok(stored.response as IncidentView);
    const r = state.incidents.ack(req.incidentId, ctx.actor, 'CONSOLE', req.note, clock.wallNow());
    if (!r.ok) return err(domainError(r.code, r.code === 'MONITOR_INCIDENT_NOT_FOUND' ? 'no such incident' : 'incident already resolved'));
    persistAck(this.d, r.incident.id, ctx.actor, 'CONSOLE', ctx.correlationId);
    const view = toIncidentView(r.incident, state.incidents.recoveriesOf(r.incident.id));
    state.ackCache.set(ctx.idempotencyKey, { atMono: nowMono, response: view });
    return ok(view);
  }
}
```

`v2/services/monitor/src/application/use-cases/poll-telegram-acks.use-case.ts`:

```ts
import { TELEGRAM_ACK_RE, type Actor } from '@jeeta/contracts';
import { telegramAckReply } from '../../domain/alerts/alert-text';
import type { TelegramAckSource } from '../ports/alert-channel.port';
import { persistAck, type AckDeps } from './ack-incident.use-case';

/**
 * Spec §9.4: acks from Telegram by long poll (`getUpdates`, 50 s, outbound only). Only messages from the configured
 * chat that match TELEGRAM_ACK_RE ack the unresolved incident with that short reference; the answer is plain text.
 * The update offset is kept in state.json.
 */
export class PollTelegramAcksUseCase {
  constructor(private readonly d: AckDeps & { source: () => { ack: TelegramAckSource; chatId: string } | null }) {}

  async execute(signal: AbortSignal): Promise<void> {
    const src = this.d.source();
    if (src === null) return;
    const r = await src.ack.getUpdates(this.d.state.telegramOffset, 50, signal);
    if (!r.ok) return;
    const actor: Actor = { kind: 'system', id: 'monitor:telegram-ack' };
    for (const u of r.value) {
      this.d.state.telegramOffset = Math.max(this.d.state.telegramOffset ?? 0, u.updateId + 1);
      if (u.chatId !== src.chatId) continue;
      const m = TELEGRAM_ACK_RE.exec(u.text ?? '');
      const ref = m?.[1];
      if (ref === undefined) continue;
      const incident = this.d.state.incidents.byShortRef(ref);
      if (incident) {
        this.d.state.incidents.ack(incident.id, actor, 'TELEGRAM', null, this.d.clock.wallNow());
        persistAck(this.d, incident.id, actor, 'TELEGRAM', null);
      }
      await src.ack.reply(src.chatId, telegramAckReply(incident !== undefined, ref));
    }
    if (r.value.length > 0) this.d.saveUrgent();
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/application/use-cases/route-alerts.use-case.spec.ts`   Expected: PASS, 9 tests.

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/application/use-cases/ack-incident.use-case.ts services/monitor/src/application/use-cases/poll-telegram-acks.use-case.ts services/monitor/src/application/use-cases/route-alerts.use-case.spec.ts
git commit -m "feat(v2-monitor): incident acks from the console and from Telegram, failover and escalation proven"
```


---

### Task 16: Commands and signals — dead letters, attention, marker loss, control, alert channels, maintenance, self-healing

Spec §6.1 ("use-cases/ — her kullanım senaryosu tek dosya": one class per file, contracts §9.3, D293), §6.3 (dead letters: metadata only, redrive is re-processing by the owning service), §7.6 ("Durdurulmuşken prob çalışmaz": the `v2-control` keys), §9.4 (operator notifications, the alert channels and their verification — the alert e-mail from a provider other than the business mailbox's, never passed unchecked and re-checked when that mailbox becomes known (03-A12) — maintenance), §9.5 L1 (self-healing commands, 3 attempts per hour), §10.2 (sealed channel configuration); contracts §6.6(c) (`dlq-redrive`, `test-alert`, `set-alert-channel`, `set-maintenance` with their errors and "Without DB"), §6.6(d) (the three durables, the advisory copy), D106, D217, D218, D226, D237, 03-A6. Review Focus 4: an attention notice carries the kind, the code and the channel — never a customer value.

**Files:**
- Create: `v2/services/monitor/src/application/use-case-context.ts`, `v2/services/monitor/src/application/alert-channel-registry.ts`, `v2/services/monitor/src/domain/alerts/independence.ts`
- Create (one use-case class per file, D293): `v2/services/monitor/src/application/use-cases/index-dlq-record.use-case.ts`, `copy-max-deliveries-advisory.use-case.ts`, `redrive-dlq.use-case.ts`, `notify-attention.use-case.ts`, `record-marker-missing.use-case.ts`, `watch-control.use-case.ts`, `check-alert-channels.use-case.ts`, `test-alert.use-case.ts`, `set-alert-channel.use-case.ts`, `recheck-alert-independence.use-case.ts`, `set-maintenance.use-case.ts`, `attempt-recovery.use-case.ts`
- Modify: `v2/services/monitor/src/application/monitor-state.ts`, `v2/services/monitor/src/application/computed-checks.ts` (Task 14; the alert e-mail's independence, 03-A12 — see Step 3)
- Test: `v2/services/monitor/src/application/use-cases/commands.use-case.spec.ts`

**Interfaces:**
- Consumes: `type UnitOfWork`, `type TxHandle`, `type DedupeKey`, `type AuditLog`, `InMemoryUnitOfWork`, `InMemoryAuditLog` (tests) from `@jeeta/persistence` (plan 01b, contracts §3.4: `UnitOfWork.run(fn, { dedupe?, command? }): Promise<UowOutcome<T>>`); `CONSUMERS`, `ALERT_DELIVERY_CHANNELS`, `SendsHaltedValueSchema`, `AiModeValueSchema`, `MetaRiskAcceptedValueSchema` from `@jeeta/contracts`; the model, router and harness of Task 14; the fakes of Task 13.
- Produces: `interface UseCaseContext`, `interface CommandContext extends UseCaseContext { idempotencyKey: string; command: CommandCall | null; stepUpAt: number | null }`, `inCommandTx<T>(uow, ctx, fn): Promise<Result<T, AppError>>` (a database that does not answer is `COMMON_DB_UNAVAILABLE`), `inEventTx(uow, dedupe, fn): Promise<boolean>`; one class per `use-cases/<kebab>.use-case.ts` file (contracts §9.3, D293): `IndexDlqRecordUseCase` (`index-dlq-record`), `CopyMaxDeliveriesAdvisoryUseCase` (`copy-max-deliveries-advisory`), `RedriveDlqUseCase` (`redrive-dlq`); `NotifyAttentionUseCase` (`notify-attention`; `'SENT' | 'EXCESS' | 'PROBE' | 'DUPLICATE'`), `RecordMarkerMissingUseCase` (`record-marker-missing`), `WatchControlUseCase { apply(key: 'sendsHalted' | 'aiMode' | 'metaRiskAccepted', raw: string | null): void }` (`watch-control`); `CheckAlertChannelsUseCase` (`check-alert-channels`), `TestAlertUseCase` (`test-alert`), `maskConfig(r)` and `SetAlertChannelUseCase` (`set-alert-channel`), `RecheckAlertIndependenceUseCase { constructor(d: { state; clock; sealer; registry: AlertChannelRegistry; tenantId; warn }); execute(): Promise<Independence | null> }` (`recheck-alert-independence`); `SetMaintenanceUseCase` (`set-maintenance`); `AttemptRecoveryUseCase { onTick(): void }` (`attempt-recovery`); `class AlertChannelRegistry { rebuild(); get(channel); deadmanPinger(); telegramAcks() }` (`application/alert-channel-registry.ts` — the router's `ChannelSet`, not a use case); `type Independence = 'INDEPENDENT' | 'NOT_INDEPENDENT' | 'UNCHECKED'`, `emailIndependence(alert: { smtpHost: string; from: string; to: string }, business: { address: string; smtpHost: string | null } | null | undefined): Independence` (`domain/alerts/independence.ts`); `MonitorState.emailIndependence: Independence | null`.

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/application/use-cases/commands.use-case.spec.ts`:

```ts
import { InMemoryAuditLog, InMemoryUnitOfWork, type TxHandle, type UnitOfWork } from '@jeeta/persistence';
import type { DlqRecord, EventData, EventEnvelope } from '@jeeta/contracts';
import { FakeChannelFactory } from '../../../test/fakes/alert-channels.fake';
import { InMemoryMonitorConfigStore } from '../../../test/fakes/history.fake';
import { TEST_TENANT, check, makeHarness } from '../../../test/fakes/monitor-harness';
import { FakeDlqPublisher, FakeDlqRedriver, FakeRecoveryCommands, FakeSealer } from '../../../test/fakes/world.fake';
import { AlertChannelRegistry } from '../alert-channel-registry';
import type { CommandContext } from '../use-case-context';
import { AttemptRecoveryUseCase } from './attempt-recovery.use-case';
import { CopyMaxDeliveriesAdvisoryUseCase } from './copy-max-deliveries-advisory.use-case';
import { IndexDlqRecordUseCase } from './index-dlq-record.use-case';
import { NotifyAttentionUseCase } from './notify-attention.use-case';
import { RecheckAlertIndependenceUseCase } from './recheck-alert-independence.use-case';
import { RecordMarkerMissingUseCase } from './record-marker-missing.use-case';
import { RedriveDlqUseCase } from './redrive-dlq.use-case';
import { SetAlertChannelUseCase } from './set-alert-channel.use-case';
import { SetMaintenanceUseCase } from './set-maintenance.use-case';
import { TestAlertUseCase } from './test-alert.use-case';
import { WatchControlUseCase } from './watch-control.use-case';

const MIN = 60_000;
const OPERATOR = { kind: 'operator' as const, id: '0192d000-0000-7000-8000-00000000aaaa', stepUpAt: 0 };
let n = 0;
const ctx = (subject: string): CommandContext => {
  n += 1;
  return { tenantId: TEST_TENANT, actor: OPERATOR, correlationId: '0192d000-0000-7000-8000-00000000cccc', causationId: null, idempotencyKey: `k-${n}`, command: { subject, idempotencyKey: `k-${n}`, requestHash: `h-${n}` }, stepUpAt: 1_790_000_000 };
};
const record = (over: Partial<DlqRecord> = {}): DlqRecord => ({
  source: 'runner', service: 'conversation', consumer: 'conversation--mail', stream: 'V2_MAIL', seq: 7, subject: 'v2.mail.evt.inbound-received.v1',
  errorCode: 'PERMANENT', detailCode: 'CONV_ACCOUNT_NOT_FOUND', deliveryCount: 1, failedAt: '2026-10-02T00:00:00.000Z', ...over,
});

describe('dead letters (spec §6.3, D237, D106)', () => {
  it('a new record is saved to state.json before the consumer acks; the advisory copy is published and is the same index entry', async () => {
    const h = makeHarness();
    let saves = 0;
    const index = new IndexDlqRecordUseCase({ state: h.state, clock: h.clock, saveNow: () => { saves += 1; return Promise.resolve(); } });
    await index.execute(record());
    expect(saves).toBe(1);
    const publisher = new FakeDlqPublisher();
    const copy = new CopyMaxDeliveriesAdvisoryUseCase({ clock: h.clock, publisher, index });
    const r = await copy.execute({ stream: 'V2_MAIL', consumer: 'conversation--mail', stream_seq: 7, deliveries: 20, timestamp: '2026-10-02T00:00:00Z' });
    expect(r).toMatchObject({ source: 'advisory', subject: null, errorCode: 'MAX_DELIVERIES', service: 'conversation' });
    expect(publisher.published).toHaveLength(1);
    expect(saves).toBe(1);                                         // same (consumer, stream, seq): not indexed twice
    expect(await copy.execute({ stream: 'V2_MAIL', consumer: 'nobody', stream_seq: 1, deliveries: 20, timestamp: 'x' })).toBeNull();
  });
  it('redrive goes to the consuming service with the operator key, is audited, and clears the record', async () => {
    const h = makeHarness();
    await h.seconds(1);
    await new IndexDlqRecordUseCase({ state: h.state, clock: h.clock, saveNow: () => Promise.resolve() }).execute(record());
    const redriver = new FakeDlqRedriver();
    const audit = new InMemoryAuditLog();
    const uc = new RedriveDlqUseCase({ state: h.state, clock: h.clock, ids: h.ids, uow: new InMemoryUnitOfWork(), audit, redriver, saveNow: () => Promise.resolve() });
    const c = ctx('v2.monitor.cmd.dlq-redrive');
    expect(await uc.execute({ consumer: 'conversation--mail', stream: 'V2_MAIL', seq: 7 }, c)).toEqual({ ok: true, value: { outcome: 'REDRIVEN', errorCode: null, detailCode: null } });
    expect(redriver.calls).toEqual([{ service: 'conversation', stream: 'V2_MAIL', seq: 7, key: c.idempotencyKey }]);
    expect(h.state.dlq.counts().unredriven).toBe(0);
    expect(audit.entries()).toMatchObject([{ action: 'DLQ_REDRIVEN', targetId: 'V2_MAIL:7', detail: { outcome: 'REDRIVEN' } }]);
    expect(await uc.execute({ consumer: 'conversation--mail', stream: 'V2_MAIL', seq: 8 }, ctx('v2.monitor.cmd.dlq-redrive'))).toMatchObject({ ok: false, error: { code: 'MONITOR_DLQ_RECORD_NOT_FOUND' } });
  });
  it('refuses a consumer that cannot be redriven, and answers COMMON_DB_UNAVAILABLE without the database', async () => {
    const h = makeHarness();
    await h.seconds(1);
    const index = new IndexDlqRecordUseCase({ state: h.state, clock: h.clock, saveNow: () => Promise.resolve() });
    await index.execute(record({ service: 'monitor', consumer: 'monitor--mail', subject: 'v2.mail.evt.probe-marker-missing.v1' }));
    const uc = new RedriveDlqUseCase({ state: h.state, clock: h.clock, ids: h.ids, uow: new InMemoryUnitOfWork(), audit: new InMemoryAuditLog(), redriver: new FakeDlqRedriver(), saveNow: () => Promise.resolve() });
    expect(await uc.execute({ consumer: 'monitor--mail', stream: 'V2_MAIL', seq: 7 }, ctx('v2.monitor.cmd.dlq-redrive'))).toMatchObject({ ok: false, error: { code: 'MONITOR_DLQ_NOT_REDRIVABLE' } });
    h.setOwn((at) => [check('monitor.db', 'down', at)]);
    for (let i = 0; i < 5; i += 1) await h.seconds(1);
    expect(await uc.execute({ consumer: 'monitor--mail', stream: 'V2_MAIL', seq: 7 }, ctx('v2.monitor.cmd.dlq-redrive'))).toMatchObject({ ok: false, error: { code: 'COMMON_DB_UNAVAILABLE' } });
  });
});

describe('operator notifications (spec §9.4; no customer text)', () => {
  const event = (id: string, data: Partial<EventData<'conversation.attention-requested'>> = {}): EventEnvelope<'conversation.attention-requested', EventData<'conversation.attention-requested'>> => ({
    id, type: 'conversation.attention-requested', version: 1, occurredAt: '2026-10-02T00:00:00.000Z', tenantId: TEST_TENANT,
    correlationId: id, causationId: null, actor: { kind: 'service', id: 'conversation' },
    data: { conversationId: '0192d000-0000-7000-8000-000000000c01', channelAccountId: '0192d000-0000-7000-8000-000000000c02', channel: 'EMAIL', kind: 'HANDOFF', code: 'MODEL_HANDOFF', since: '2026-10-02T00:00:00.000Z', isProbe: false, ...data },
  });
  it('sends one notice per conversation per hour, never for a probe conversation, and once per event id', async () => {
    const h = makeHarness();
    const sent: string[] = [];
    const uc = new NotifyAttentionUseCase({ state: h.state, clock: h.clock, tenantId: TEST_TENANT, uow: new InMemoryUnitOfWork(), notify: (a) => sent.push(a.conversationId) });
    expect(await uc.execute(event('0192d000-0000-7000-8000-000000000e01'))).toBe('SENT');
    expect(await uc.execute(event('0192d000-0000-7000-8000-000000000e01'))).toBe('DUPLICATE');
    expect(await uc.execute(event('0192d000-0000-7000-8000-000000000e02'))).toBe('EXCESS');
    expect(await uc.execute(event('0192d000-0000-7000-8000-000000000e03', { conversationId: '0192d000-0000-7000-8000-000000000c09', isProbe: true }))).toBe('PROBE');
    expect(sent).toEqual(['0192d000-0000-7000-8000-000000000c01']);
  });
  it('a claim that fails to commit spends nothing: the redelivered event is still SENT, not EXCESS', async () => {
    const h = makeHarness();
    const sent: string[] = [];
    const real = new InMemoryUnitOfWork();
    let failures = 1;
    // the work runs, then the commit fails (Postgres rolls the consumed_events claim back): the event is delivered again
    const flaky: UnitOfWork = { run: (fn, opts) => (failures-- > 0 ? fn({} as TxHandle).then(() => Promise.reject(new Error('connection terminated'))) : real.run(fn, opts)) };
    const uc = new NotifyAttentionUseCase({ state: h.state, clock: h.clock, tenantId: TEST_TENANT, uow: flaky, notify: (a) => sent.push(a.conversationId) });
    await expect(uc.execute(event('0192d000-0000-7000-8000-000000000e01'))).rejects.toThrow('connection terminated');
    expect(await uc.execute(event('0192d000-0000-7000-8000-000000000e01'))).toBe('SENT');
    expect(sent).toEqual(['0192d000-0000-7000-8000-000000000c01']);
  });
  it('the attention notice carries the kind, code and channel only', async () => {
    const h = makeHarness();
    await h.router.attention({ conversationId: '0192d000-0000-7000-8000-000000000c01', kind: 'SEND_FAILED', code: 'SMTP_550', channel: 'EMAIL' });
    expect(h.channels.byChannel.TELEGRAM.texts()[0]?.split('\n')).toEqual([
      '[İnsan bekliyor] Gönderilemedi · C-0192d0', 'Kanal: EMAIL', 'Neden: SMTP_550', 'https://console.example.org/conversations/0192d000-0000-7000-8000-000000000c01',
    ]);
  });
  it('records mail.probe-marker-missing once per event for the probe run that is waiting for it', async () => {
    const h = makeHarness();
    const uc = new RecordMarkerMissingUseCase({ state: h.state, clock: h.clock, tenantId: TEST_TENANT, uow: new InMemoryUnitOfWork() });
    const e: EventEnvelope<'mail.probe-marker-missing', EventData<'mail.probe-marker-missing'>> = {
      id: '0192d000-0000-7000-8000-000000000e09', type: 'mail.probe-marker-missing', version: 1, occurredAt: '2026-10-02T00:00:00.000Z', tenantId: TEST_TENANT,
      correlationId: '0192d000-0000-7000-8000-000000000e09', causationId: null, actor: { kind: 'service', id: 'mail' },
      data: { mailboxId: '0192d000-0000-7000-8000-0000000000b1', inboundItemId: '0192d000-0000-7000-8000-0000000000b9', reason: 'ABSENT', runId: null, turn: null, receivedAt: '2026-10-02T00:00:00.000Z' },
    };
    expect(await uc.execute(e)).toBe(true);
    expect(await uc.execute(e)).toBe(false);
    expect(h.state.markerMissing).toEqual([{ runId: null, receivedMono: 0 }]);
  });
  it('reads v2-control values with their schemas; an invalid value counts as absent', () => {
    const h = makeHarness();
    const w = new WatchControlUseCase({ state: h.state });
    w.apply('sendsHalted', '{"halted":"yes"}');
    w.apply('aiMode', null);
    expect(h.state.control).toMatchObject({ sendsHalted: null, aiMode: null, read: { sendsHalted: true, aiMode: true, metaRiskAccepted: false } });
  });
});

describe('alert channel configuration (spec §9.4, §7.6; step-up commands)', () => {
  function setup() {
    const h = makeHarness();
    h.state.alertChannels = [];
    const factory = new FakeChannelFactory();
    const config = new InMemoryMonitorConfigStore();
    const sealer = new FakeSealer();
    const registry = new AlertChannelRegistry({ state: h.state, factory, sealer, tenantId: TEST_TENANT, warn: () => undefined });
    const audit = new InMemoryAuditLog();
    let saves = 0;
    const set = new SetAlertChannelUseCase({ state: h.state, clock: h.clock, ids: h.ids, uow: new InMemoryUnitOfWork(), audit, config, factory, sealer, registry, saveNow: () => { saves += 1; return Promise.resolve(); } });
    return { h, factory, config, registry, set, audit, sealer, saves: () => saves };
  }
  const telegram = { kind: 'TELEGRAM' as const, enabled: true, config: { botToken: `12345:${'a'.repeat(35)}`, chatId: '-100' } };
  it('stores the channel sealed even when verification fails, with the error code, and rebuilds the channels', async () => {
    const s = setup();
    s.factory.failVerify = true;
    const r = await s.set.execute(telegram, ctx('v2.monitor.cmd.set-alert-channel'));
    expect(r).toMatchObject({ ok: true, value: { verified: false, verifyErrorCode: 'HTTP_502', channel: { kind: 'TELEGRAM', configured: true, masked: 'bot …aaaa · chat …' } } });
    const row = [...s.config.channels.values()][0]!;
    expect(row.sealed).not.toContain('aaaaaaaa');
    expect(JSON.stringify(s.audit.entries())).not.toContain('aaaaaaaa');
    expect(s.audit.entries()).toMatchObject([{ action: 'ALERT_CHANNEL_SET', detail: { kind: 'TELEGRAM', verified: false, stepUpAt: 1_790_000_000 } }]);
    expect(s.registry.get('TELEGRAM').channel).not.toBeNull();
    expect(s.saves()).toBe(1);
  });
  it('refuses an alert e-mail on the business mailbox provider (independence)', async () => {
    const s = setup();
    s.h.state.targets.email = { business: { mailboxId: '0192d000-0000-7000-8000-0000000000b1', address: 'owner@example.com', smtpHost: 'smtp.example.com', aiEnabled: true }, probeAddress: null };
    const mail = (host: string, to: string) => ({ kind: 'EMAIL' as const, enabled: true, config: { smtp: { host, port: 587, secure: false, user: 'alerts', password: 'pw' }, from: 'alerts@example.net', to } });
    expect(await s.set.execute(mail('smtp.example.com', 'me@example.org'), ctx('v2.monitor.cmd.set-alert-channel'))).toMatchObject({ ok: false, error: { code: 'MONITOR_NOT_INDEPENDENT' } });
    expect(await s.set.execute(mail('smtp.example.net', 'owner@example.com'), ctx('v2.monitor.cmd.set-alert-channel'))).toMatchObject({ ok: false, error: { code: 'MONITOR_NOT_INDEPENDENT' } });
    expect(await s.set.execute(mail('smtp.example.net', 'me@example.org'), ctx('v2.monitor.cmd.set-alert-channel'))).toMatchObject({ ok: true });
  });
  const alertMail = { kind: 'EMAIL' as const, enabled: true, config: { smtp: { host: 'smtp.example.net', port: 587, secure: false, user: 'alerts', password: 'pw' }, from: 'alerts@example.net', to: 'me@example.org' } };
  const businessOn = (smtpHost: string) => ({ business: { mailboxId: '0192d000-0000-7000-8000-0000000000b1', address: 'owner@example.com', smtpHost, aiEnabled: true }, probeAddress: null });
  it('stores an alert e-mail UNCHECKED while the business mailbox is unknown; registered later on another provider, the channel decides again (03-A12)', async () => {
    const s = setup();
    s.h.state.targets.email = null;                                                   // mail has not answered q.mailboxes
    expect(await s.set.execute(alertMail, ctx('v2.monitor.cmd.set-alert-channel'))).toMatchObject({
      ok: true, value: { verified: false, verifyErrorCode: 'INDEPENDENCE_UNCHECKED', channel: { kind: 'EMAIL', configured: true, lastErrorCode: 'INDEPENDENCE_UNCHECKED' } },
    });
    await s.h.seconds(1);
    expect(s.h.state.checks.get('monitor.alert-channel:EMAIL')).toMatchObject({ state: 'unknown', detail: 'INDEPENDENCE_UNCHECKED' });
    const recheck = new RecheckAlertIndependenceUseCase({ state: s.h.state, clock: s.h.clock, sealer: s.sealer, registry: s.registry, tenantId: TEST_TENANT, warn: () => undefined });
    expect(await recheck.execute()).toBe('UNCHECKED');                                // still unknown: still never green
    await s.h.clock.advance(500);                                                     // the targets ticker runs between two ticks
    s.h.state.targets.email = businessOn('smtp.example.com');                         // and reads the business mailbox late
    expect(await recheck.execute()).toBe('INDEPENDENT');                              // the channel is sampled at once
    await s.h.seconds(1);
    expect(s.h.state.stateOf('monitor.alert-channel:EMAIL')).toBe('up');
  });
  it("a business mailbox registered later on the alert e-mail's provider turns monitor.alert-channel:EMAIL down with MONITOR_NOT_INDEPENDENT (03-A12)", async () => {
    const s = setup();
    s.h.state.targets.email = null;
    await s.set.execute(alertMail, ctx('v2.monitor.cmd.set-alert-channel'));
    const recheck = new RecheckAlertIndependenceUseCase({ state: s.h.state, clock: s.h.clock, sealer: s.sealer, registry: s.registry, tenantId: TEST_TENANT, warn: () => undefined });
    s.h.state.targets.email = businessOn('smtp.example.net');                         // the alert e-mail's own SMTP host
    expect(await recheck.execute()).toBe('NOT_INDEPENDENT');
    await s.h.seconds(2);                                                             // K2: two bad samples
    expect(s.h.state.checks.get('monitor.alert-channel:EMAIL')).toMatchObject({ state: 'down', detail: 'MONITOR_NOT_INDEPENDENT' });
    s.h.state.alertChannels = [];
    expect(await recheck.execute()).toBeNull();                                       // no EMAIL channel, nothing to check
  });
  it('test-alert sends a TEST through that channel only, refuses an unconfigured one, and sends nothing without the database', async () => {
    const s = setup();
    const audit = new InMemoryAuditLog();
    const test = new TestAlertUseCase({ state: s.h.state, clock: s.h.clock, ids: s.h.ids, uow: new InMemoryUnitOfWork(), audit, router: s.h.router });
    expect(await test.execute({ channel: 'TELEGRAM' }, ctx('v2.monitor.cmd.test-alert'))).toMatchObject({ ok: false, error: { code: 'COMMON_DB_UNAVAILABLE' } });
    expect(s.h.channels.byChannel.TELEGRAM.sent).toHaveLength(0);
    await s.h.seconds(1);                                                    // monitor.db up
    expect(await test.execute({ channel: 'NTFY' }, ctx('v2.monitor.cmd.test-alert'))).toMatchObject({ ok: false, error: { code: 'MONITOR_ALERT_CHANNEL_NOT_CONFIGURED' } });
    await s.set.execute(telegram, ctx('v2.monitor.cmd.set-alert-channel'));
    const r = await test.execute({ channel: 'TELEGRAM' }, ctx('v2.monitor.cmd.test-alert'));
    expect(r).toMatchObject({ ok: true, value: { kind: 'TEST', channel: 'TELEGRAM', status: 'SENT' } });
    expect(s.h.channels.byChannel.TELEGRAM.texts()).toEqual(['[Deneme] Jeeta v2 alarm kanalı: TELEGRAM\nhttps://console.example.org/monitor']);
  });
});

describe('maintenance windows and self-healing', () => {
  it('creates and cancels a window, refusing a P1 check or one over 2 h', async () => {
    const h = makeHarness();
    await h.seconds(1);
    const uc = new SetMaintenanceUseCase({ state: h.state, clock: h.clock, ids: h.ids, uow: new InMemoryUnitOfWork(), audit: new InMemoryAuditLog(), config: new InMemoryMonitorConfigStore() });
    const at = (m: number) => new Date(h.clock.wallNow().getTime() + m * MIN).toISOString();
    expect(await uc.execute({ action: 'create', checkIds: ['monitor.tcp:postgres'], startsAt: at(0), endsAt: at(30), reason: 'upgrade' }, ctx('v2.monitor.cmd.set-maintenance'))).toMatchObject({ ok: false, error: { code: 'MONITOR_INVALID_WINDOW', details: { reason: 'P1_CHECK' } } });
    const created = await uc.execute({ action: 'create', checkIds: ['mail.folder-sync'], startsAt: at(0), endsAt: at(30), reason: 'upgrade' }, ctx('v2.monitor.cmd.set-maintenance'));
    expect(created.ok).toBe(true);
    expect(h.state.maintenance).toHaveLength(1);
    const id = created.ok ? created.value.window.id : '';
    expect(await uc.execute({ action: 'cancel', windowId: id }, ctx('v2.monitor.cmd.set-maintenance'))).toMatchObject({ ok: true, value: { window: { id } } });
    expect(h.state.maintenance).toHaveLength(0);
  });
  it('restarts a mailbox watcher once its IMAP session has been down 60 s — at most 3 times an hour — and records it on the incident', async () => {
    const h = makeHarness();
    await h.seconds(61);
    const commands = new FakeRecoveryCommands();
    const recovery = new AttemptRecoveryUseCase({ state: h.state, clock: h.clock, ids: h.ids, commands, writeBehind: h.writeBehind });
    const mbx = 'mail.imap-session:0192d000-0000-7000-8000-0000000000b1';
    for (let i = 0; i < 59; i += 1) { await h.seconds(1, undefined, () => h.beat('mail', [check(mbx, 'down', h.clock.wallNowIso())])); recovery.onTick(); }
    expect(commands.calls).toHaveLength(0);
    for (let i = 0; i < 3_600; i += 120) { await h.seconds(1, undefined, () => h.beat('mail', [check(mbx, 'down', h.clock.wallNowIso())])); recovery.onTick(); await h.clock.advance(119_000); }
    await new Promise((r) => setImmediate(r));
    expect(commands.calls.length).toBe(3);
    const incidentId = h.state.incidents.incidentOf(mbx)?.incident.id;
    expect(commands.calls[0]).toMatchObject({ kind: 'mailbox', target: '0192d000-0000-7000-8000-0000000000b1', action: 'RESTART_WATCHER', key: `heal:${mbx}:RESTART_WATCHER:${incidentId}:1` });
    expect(h.state.incidents.recoveriesOf(incidentId ?? '').map((r) => r.outcome)).toEqual(['ACCEPTED', 'ACCEPTED', 'ACCEPTED']);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/application/use-cases/commands.use-case.spec.ts`   Expected: FAIL with `Cannot find module '../alert-channel-registry' from 'src/application/use-cases/commands.use-case.spec.ts'`.

- [ ] **Step 3: Implement**


`v2/services/monitor/src/application/use-case-context.ts`:

```ts
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { Actor, AppError, CommandCall } from '@jeeta/contracts';
import type { DedupeKey, TxHandle, UnitOfWork } from '@jeeta/persistence';

/** contracts §9.3 use-case context. */
export interface UseCaseContext { tenantId: string; actor: Actor; correlationId: string; causationId: string | null; dedupe?: DedupeKey }
/** A command's context as the inbound bus adapter hands it over (RpcCall of contracts §3.3). */
export interface CommandContext extends UseCaseContext { idempotencyKey: string; command: CommandCall | null; stepUpAt: number | null }

/**
 * Runs `fn` in one transaction with the command's processed_commands record (spec §6.3 "Komutlar"; contracts §3.4 "How
 * every cmd handler uses it"). Every monitor command replays its stored reply ('stored'). A database that does not
 * answer is COMMON_DB_UNAVAILABLE (D228): the operator retries with the same key.
 */
export async function inCommandTx<T>(uow: UnitOfWork, ctx: CommandContext, fn: (tx: TxHandle) => Promise<T>): Promise<Result<T, AppError>> {
  try {
    const outcome = await uow.run(fn, ctx.command ? { command: { ...ctx.command, tenantId: ctx.tenantId, responseOf: (v: T) => v } } : {});
    switch (outcome.kind) {
      case 'ran': return ok(outcome.value);
      case 'replayed-command': return ok(outcome.response as T);
      case 'idempotency-mismatch': return err(domainError('COMMON_IDEMPOTENCY_MISMATCH', 'same key, different request'));
      case 'aborted': return err(outcome.error as AppError);
      case 'duplicate-event': return err(domainError('COMMON_INTERNAL', 'unexpected duplicate-event outcome', { retriable: true }));
    }
  } catch {
    return err(domainError('COMMON_DB_UNAVAILABLE', 'monitor database unavailable', { retriable: true }));
  }
}

/** Runs an event consumer's work with its consumed_events claim (spec §6.3 "Inbox"); true when it ran, false for a duplicate. */
export async function inEventTx(uow: UnitOfWork, dedupe: DedupeKey, fn: (tx: TxHandle) => Promise<void>): Promise<boolean> {
  const outcome = await uow.run(fn, { dedupe });
  return outcome.kind === 'ran';
}
```

`v2/services/monitor/src/domain/alerts/independence.ts`:

```ts
/** Spec §9.4: the alert e-mail must come from a provider other than the business mailbox's (03-A12). */
export type Independence = 'INDEPENDENT' | 'NOT_INDEPENDENT' | 'UNCHECKED';

const domainOf = (address: string): string => address.slice(address.lastIndexOf('@') + 1).toLowerCase();

/**
 * The alert e-mail's SMTP host and its `from` / `to` domains against the BUSINESS mailbox (contracts §6.6(c)
 * MONITOR_NOT_INDEPENDENT). `business` undefined: mail has not answered yet (the targets were never read), so nothing can
 * be compared — UNCHECKED, never a pass. null: mail answered and there is no business mailbox (yet).
 */
export function emailIndependence(
  alert: { smtpHost: string; from: string; to: string },
  business: { address: string; smtpHost: string | null } | null | undefined,
): Independence {
  if (business === undefined) return 'UNCHECKED';
  if (business === null) return 'INDEPENDENT';
  const businessDomain = domainOf(business.address);
  const sameHost = business.smtpHost !== null && business.smtpHost.toLowerCase() === alert.smtpHost.toLowerCase();
  return sameHost || domainOf(alert.from) === businessDomain || domainOf(alert.to) === businessDomain ? 'NOT_INDEPENDENT' : 'INDEPENDENT';
}
```

`v2/services/monitor/src/application/use-cases/index-dlq-record.use-case.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import type { DlqRecord } from '@jeeta/contracts';
import type { MonitorState } from '../monitor-state';

/**
 * One record of the `monitor--dlq` consumer (D237): into the index; a new one is written to state.json at once and the
 * message is acked only after that save (a failed save throws → nak → delivered again).
 */
export class IndexDlqRecordUseCase {
  constructor(private readonly d: { state: MonitorState; clock: Clock; saveNow: () => Promise<void> }) {}

  async execute(record: DlqRecord): Promise<void> {
    if (this.d.state.dlq.add(record, this.d.clock.wallNow().getTime())) await this.d.saveNow();
  }
}
```

`v2/services/monitor/src/application/use-cases/copy-max-deliveries-advisory.use-case.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import { CONSUMERS, type DlqRecord, type MaxDeliveriesAdvisory } from '@jeeta/contracts';
import type { DlqPublisher } from '../ports/dlq.port';
import type { IndexDlqRecordUseCase } from './index-dlq-record.use-case';

/**
 * A `$JS.EVENT.ADVISORY.CONSUMER.MAX_DELIVERIES` advisory (spec §6.3: a process that dies on every delivery never writes
 * its own record): made into a DlqRecord (source 'advisory', subject null, errorCode MAX_DELIVERIES), published on
 * v2.sys.dlq.monitor (best effort; Nats-Msg-Id "<consumer>:<seq>" lets JetStream absorb a race with the runner's copy)
 * and indexed like any other record.
 */
export class CopyMaxDeliveriesAdvisoryUseCase {
  constructor(private readonly d: { clock: Clock; publisher: DlqPublisher; index: IndexDlqRecordUseCase }) {}

  async execute(a: MaxDeliveriesAdvisory): Promise<DlqRecord | null> {
    const consumer = CONSUMERS.find((c) => c.name === a.consumer && c.stream === a.stream);
    if (!consumer) return null;
    const record: DlqRecord = {
      source: 'advisory', service: consumer.service, consumer: consumer.name, stream: consumer.stream, seq: a.stream_seq, subject: null,
      errorCode: 'MAX_DELIVERIES', detailCode: null, deliveryCount: a.deliveries, failedAt: this.d.clock.wallNowIso(),
    };
    await this.d.publisher.publish(record);
    await this.d.index.execute(record);
    return record;
  }
}
```

`v2/services/monitor/src/application/use-cases/redrive-dlq.use-case.ts`:

```ts
import { domainError, err, type Clock, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import type { AuditLog, UnitOfWork } from '@jeeta/persistence';
import { dlqKey, isRedrivable } from '../../domain/dlq/dlq-index';
import type { MonitorState } from '../monitor-state';
import type { DlqRedriver } from '../ports/dlq.port';
import { inCommandTx, type CommandContext } from '../use-case-context';

type RedriveRequest = RpcRequest<'v2.monitor.cmd.dlq-redrive'>;
type RedriveResponse = RpcResponse<'v2.monitor.cmd.dlq-redrive'>;

/**
 * v2.monitor.cmd.dlq-redrive (spec §6.3: re-processing, not re-publishing): the consuming service gets
 * v2.<service>.cmd.dlq-redrive {stream, seq} with the operator command's idempotency key; the outcome is recorded on the
 * index entry and in audit_log (DLQ_REDRIVEN). The remote call runs outside the transaction (it may take 30 s); a repeat
 * of the same key returns the stored reply, and the consumer's inbox makes the repeated remote call harmless.
 */
export class RedriveDlqUseCase {
  constructor(private readonly d: { state: MonitorState; clock: Clock; ids: { next(): string }; uow: UnitOfWork; audit: AuditLog; redriver: DlqRedriver; saveNow: () => Promise<void> }) {}

  async execute(req: RedriveRequest, ctx: CommandContext): Promise<Result<RedriveResponse, AppError>> {
    if (!this.d.state.dbUp()) return err(domainError('COMMON_DB_UNAVAILABLE', 'monitor database unavailable', { retriable: true }));
    const key = dlqKey(req);
    const entry = this.d.state.dlq.find(key);
    if (!entry) return err(domainError('MONITOR_DLQ_RECORD_NOT_FOUND', 'no such dead letter'));
    if (!isRedrivable(req.consumer)) return err(domainError('MONITOR_DLQ_NOT_REDRIVABLE', 'this consumer cannot be redriven'));
    const service = entry.record.service;
    if (service !== 'mail' && service !== 'conversation' && service !== 'agent' && service !== 'phone') return err(domainError('MONITOR_DLQ_NOT_REDRIVABLE', 'no redrive responder'));
    const remote = await this.d.redriver.redrive(service, { stream: req.stream, seq: req.seq }, ctx.idempotencyKey);
    if (!remote.ok) return err(remote.error);
    const result = await inCommandTx(this.d.uow, ctx, async (tx) => {
      await this.d.audit.append(tx, {
        id: this.d.ids.next(), tenantId: ctx.tenantId, at: this.d.clock.wallNow(), actor: ctx.actor, action: 'DLQ_REDRIVEN',
        targetKind: 'dlq_record', targetId: `${req.stream}:${req.seq}`, correlationId: ctx.correlationId,
        detail: { consumer: req.consumer, outcome: remote.value.outcome },
      });
      return { outcome: remote.value.outcome, errorCode: remote.value.errorCode, detailCode: remote.value.detailCode };
    });
    if (result.ok) {
      this.d.state.dlq.setRedrive(key, result.value.outcome, this.d.clock.wallNow());
      await this.d.saveNow();
    }
    return result;
  }
}
```

`v2/services/monitor/src/application/use-cases/notify-attention.use-case.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import type { EventData, EventEnvelope } from '@jeeta/contracts';
import type { UnitOfWork } from '@jeeta/persistence';
import type { MonitorState } from '../monitor-state';
import { inEventTx } from '../use-case-context';

const CONSUMER_ATTENTION = 'monitor--conversation';

/**
 * conversation.attention-requested → one rate-limited operator notification (spec §9.4 "insan bekliyor"; D217). The
 * event carries ids and codes only; consumed_events dedupes; a probe conversation pages nobody (03-A6). The limiter is
 * asked only after the consumed_events claim committed: a transaction that fails (the event is delivered again) must
 * not spend the conversation's one notice of the hour and turn the redelivery into an EXCESS.
 */
export class NotifyAttentionUseCase {
  constructor(private readonly d: {
    state: MonitorState; clock: Clock; tenantId: string; uow: UnitOfWork;
    notify: (a: { conversationId: string; kind: EventData<'conversation.attention-requested'>['kind']; code: string | null; channel: EventData<'conversation.attention-requested'>['channel'] }) => void;
  }) {}

  async execute(event: EventEnvelope<'conversation.attention-requested', EventData<'conversation.attention-requested'>>): Promise<'SENT' | 'EXCESS' | 'PROBE' | 'DUPLICATE'> {
    const ran = await inEventTx(this.d.uow, { tenantId: this.d.tenantId, consumer: CONSUMER_ATTENTION, eventId: event.id, eventType: event.type }, () => Promise.resolve());
    if (!ran) return 'DUPLICATE';
    const a = event.data;
    if (a.isProbe) return 'PROBE';
    if (this.d.state.attention.offer(a.conversationId, this.d.clock.wallNow().getTime()) !== 'SEND') return 'EXCESS';
    this.d.notify({ conversationId: a.conversationId, kind: a.kind, code: a.code, channel: a.channel });
    return 'SENT';
  }
}
```

`v2/services/monitor/src/application/use-cases/record-marker-missing.use-case.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import type { EventData, EventEnvelope } from '@jeeta/contracts';
import type { UnitOfWork } from '@jeeta/persistence';
import type { MonitorState } from '../monitor-state';
import { inEventTx } from '../use-case-context';

const CONSUMER_MAIL = 'monitor--mail';
const MARKER_WINDOW_MS = 3_600_000;

/** mail.probe-marker-missing → the MARKER_LOST signal a running e-mail probe reads through ProbeRunIo (spec §9.6). */
export class RecordMarkerMissingUseCase {
  constructor(private readonly d: { state: MonitorState; clock: Clock; tenantId: string; uow: UnitOfWork }) {}

  async execute(event: EventEnvelope<'mail.probe-marker-missing', EventData<'mail.probe-marker-missing'>>): Promise<boolean> {
    return inEventTx(this.d.uow, { tenantId: this.d.tenantId, consumer: CONSUMER_MAIL, eventId: event.id, eventType: event.type }, () => {
      const nowMono = this.d.clock.monotonicMs();
      this.d.state.markerMissing = this.d.state.markerMissing.filter((m) => nowMono - m.receivedMono < MARKER_WINDOW_MS);
      this.d.state.markerMissing.push({ runId: event.data.runId, receivedMono: nowMono });
      return Promise.resolve();
    });
  }
}
```

`v2/services/monitor/src/application/use-cases/watch-control.use-case.ts`:

```ts
import { AiModeValueSchema, MetaRiskAcceptedValueSchema, SendsHaltedValueSchema } from '@jeeta/contracts';
import type { MonitorState } from '../monitor-state';

/**
 * v2-control watcher (spec §7.6 "Durdurulmuşken prob çalışmaz"; §5.5): the kvPoll callback of each key, every 1 s. An
 * invalid value counts as absent (§5.5 "readers validate too"); a key counts as read once it answered at all.
 */
export class WatchControlUseCase {
  constructor(private readonly d: { state: MonitorState }) {}

  apply(key: 'sendsHalted' | 'aiMode' | 'metaRiskAccepted', raw: string | null): void {
    const c = this.d.state.control;
    const json = (): unknown => { try { return raw === null ? null : JSON.parse(raw); } catch { return null; } };
    if (key === 'sendsHalted') { const p = SendsHaltedValueSchema.safeParse(json()); c.sendsHalted = p.success ? p.data : null; }
    if (key === 'aiMode') { const p = AiModeValueSchema.safeParse(json()); c.aiMode = p.success ? p.data : null; }
    if (key === 'metaRiskAccepted') { const p = MetaRiskAcceptedValueSchema.safeParse(json()); c.metaRiskAccepted = p.success ? p.data : null; }
    c.read[key] = true;
  }
}
```

`v2/services/monitor/src/application/alert-channel-registry.ts`:

```ts
import type { AlertDeliveryChannel } from '@jeeta/contracts';
import type { MonitorState } from './monitor-state';
import type { AlertChannelConfig, AlertChannelFactory } from './ports/alert-channel.port';
import type { SecretSealer } from './ports/secret-sealer.port';

/** The built channels, rebuilt from the sealed rows whenever a row changes (and at start): the router's ChannelSet and
 *  the source of the dead-man pinger and the Telegram ack feed. Not a use case (contracts §9.3). */
export class AlertChannelRegistry {
  private built = new Map<AlertDeliveryChannel, ReturnType<AlertChannelFactory['telegram']> | ReturnType<AlertChannelFactory['ntfy']>>();
  private deadman: ReturnType<AlertChannelFactory['deadman']> | null = null;
  private telegramChat: string | null = null;
  private telegram: ReturnType<AlertChannelFactory['telegram']> | null = null;

  constructor(private readonly d: { state: MonitorState; factory: AlertChannelFactory; sealer: SecretSealer; tenantId: string; warn: (msg: string, f?: Record<string, unknown>) => void }) {}

  rebuild(): void {
    this.built = new Map();
    this.deadman = null;
    this.telegram = null;
    this.telegramChat = null;
    for (const row of this.d.state.alertChannels) {
      const plain = this.d.sealer.open(row.sealed, { tenantId: this.d.tenantId, table: 'alert_channels', rowId: row.id });
      if (!plain.ok) { this.d.warn('alert channel cannot be opened with the key ring', { kind: row.kind }); continue; }
      const cfg: unknown = JSON.parse(plain.value);
      if (row.kind === 'TELEGRAM') {
        const t = this.d.factory.telegram(cfg as AlertChannelConfig<'TELEGRAM'>);
        this.built.set('TELEGRAM', t);
        this.telegram = t;
        this.telegramChat = (cfg as AlertChannelConfig<'TELEGRAM'>).chatId;
      } else if (row.kind === 'NTFY') this.built.set('NTFY', this.d.factory.ntfy(cfg as AlertChannelConfig<'NTFY'>));
      else if (row.kind === 'EMAIL') this.built.set('EMAIL', this.d.factory.email(cfg as AlertChannelConfig<'EMAIL'>));
      else if (row.enabled) this.deadman = this.d.factory.deadman(cfg as AlertChannelConfig<'DEADMAN'>);
    }
  }

  get(channel: AlertDeliveryChannel): { channel: ReturnType<AlertChannelFactory['ntfy']> | null; enabled: boolean } {
    return { channel: this.built.get(channel) ?? null, enabled: this.d.state.alertChannels.some((r) => r.kind === channel && r.enabled) };
  }

  deadmanPinger(): ReturnType<AlertChannelFactory['deadman']> | null { return this.deadman; }

  telegramAcks(): { ack: ReturnType<AlertChannelFactory['telegram']>; chatId: string } | null {
    return this.telegram !== null && this.telegramChat !== null && this.get('TELEGRAM').enabled ? { ack: this.telegram, chatId: this.telegramChat } : null;
  }
}
```

`v2/services/monitor/src/application/use-cases/check-alert-channels.use-case.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import { ALERT_DELIVERY_CHANNELS } from '@jeeta/contracts';
import type { AlertChannelRegistry } from '../alert-channel-registry';
import type { MonitorState } from '../monitor-state';
import type { MonitorConfigStore } from '../ports/config-store.port';

/** Ticker monitor.alert-channel-check (ALERT_CHANNEL_CHECK_MS, K2): selfCheck of every enabled delivery channel. */
export class CheckAlertChannelsUseCase {
  constructor(private readonly d: { state: MonitorState; clock: Clock; registry: AlertChannelRegistry; config: MonitorConfigStore; tenantId: string }) {}

  async execute(): Promise<void> {
    for (const channel of ALERT_DELIVERY_CHANNELS) {
      const built = this.d.registry.get(channel);
      if (built.channel === null || !built.enabled) continue;
      const r = await built.channel.selfCheck();
      const at = this.d.clock.wallNow();
      const code = r.ok ? null : (typeof r.error.details?.['errorCode'] === 'string' ? (r.error.details['errorCode'] as string) : r.error.code);
      this.d.state.channelHealth.record(channel, r.ok, at.getTime(), code);
      if (this.d.state.dbUp()) await this.d.config.markAlertChannelChecked(this.d.tenantId, channel, at, r.ok, code).catch(() => undefined);
    }
  }
}
```

`v2/services/monitor/src/application/use-cases/test-alert.use-case.ts`:

```ts
import { domainError, err, type Clock, type IdGenerator, type Result } from '@jeeta/kernel';
import type { AlertDeliveryChannel, AppError, RpcResponse } from '@jeeta/contracts';
import type { AuditLog, UnitOfWork } from '@jeeta/persistence';
import type { MonitorState } from '../monitor-state';
import { inCommandTx, type CommandContext } from '../use-case-context';
import { toAlertView } from '../views';
import type { AlertRouter } from './route-alerts.use-case';

type AlertView = RpcResponse<'v2.monitor.cmd.test-alert'>;

/** v2.monitor.cmd.test-alert: one TEST message through that channel (status FAILED is a result). Without the database it
 *  is COMMON_DB_UNAVAILABLE before anything is sent (contracts §6.6(c) "Without DB"): the reply could not be stored, so a
 *  retry with the same key would send a second test. */
export class TestAlertUseCase {
  constructor(private readonly d: { state: MonitorState; clock: Clock; ids: IdGenerator; uow: UnitOfWork; audit: AuditLog; router: AlertRouter }) {}

  async execute(req: { channel: AlertDeliveryChannel }, ctx: CommandContext): Promise<Result<AlertView, AppError>> {
    if (!this.d.state.dbUp()) return err(domainError('COMMON_DB_UNAVAILABLE', 'monitor database unavailable', { retriable: true }));
    if (!this.d.state.alertChannels.some((r) => r.kind === req.channel)) return err(domainError('MONITOR_ALERT_CHANNEL_NOT_CONFIGURED', 'channel not configured'));
    const row = await this.d.router.test(req.channel);
    return inCommandTx(this.d.uow, ctx, async (tx) => {
      await this.d.audit.append(tx, {
        id: this.d.ids.next(), tenantId: ctx.tenantId, at: this.d.clock.wallNow(), actor: ctx.actor, action: 'ALERT_TESTED', targetKind: 'alert',
        targetId: row.id, correlationId: ctx.correlationId, detail: { channel: req.channel, status: row.status },
      });
      return toAlertView(row);
    });
  }
}
```

`v2/services/monitor/src/application/use-cases/set-alert-channel.use-case.ts`:

```ts
import { domainError, err, type Clock, type IdGenerator, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import type { AuditLog, UnitOfWork } from '@jeeta/persistence';
import { emailIndependence, type Independence } from '../../domain/alerts/independence';
import type { AlertChannelRegistry } from '../alert-channel-registry';
import type { MonitorState } from '../monitor-state';
import type { AlertChannelFactory } from '../ports/alert-channel.port';
import type { MonitorConfigStore } from '../ports/config-store.port';
import type { AlertChannelRecord } from '../ports/records';
import type { SecretSealer } from '../ports/secret-sealer.port';
import { inCommandTx, type CommandContext } from '../use-case-context';
import { toAlertChannelView } from '../views';

type SetRequest = RpcRequest<'v2.monitor.cmd.set-alert-channel'>;
type SetResponse = RpcResponse<'v2.monitor.cmd.set-alert-channel'>;

const tail = (v: string, n = 4): string => (v.length <= n ? '…' : `…${v.slice(-n)}`);
const domainOf = (address: string): string => address.slice(address.lastIndexOf('@') + 1).toLowerCase();

/** Display-only text of a configuration: never a secret (contracts §6.6(b) alert_channels.masked). */
export function maskConfig(r: SetRequest): string {
  switch (r.kind) {
    case 'TELEGRAM': return `bot ${tail(r.config.botToken)} · chat ${tail(r.config.chatId)}`;
    case 'NTFY': return `${new URL(r.config.serverUrl).host} · ${tail(r.config.topic)}`;
    case 'EMAIL': return `${r.config.smtp.host} · ${domainOf(r.config.to)}`;
    case 'DEADMAN': return `${new URL(r.config.aliveUrl).host} · ${[r.config.emailUrl, r.config.whatsappUrl, r.config.instagramUrl].filter((u) => u !== null).length + 1} checks`;
  }
}

/**
 * v2.monitor.cmd.set-alert-channel (step-up, contracts §6.6(c)): independence first (an e-mail channel on the business
 * mailbox's provider is refused, spec §9.4; with the business mailbox not known yet the channel is stored but never as
 * verified — INDEPENDENCE_UNCHECKED — and RecheckAlertIndependenceUseCase decides later, 03-A12), then verify (Telegram
 * getMe, ntfy /v1/health, SMTP login without a message, dead-man syntax only), then seal and store either way —
 * verifiedAt / lastErrorCode say what the check found — and rewrite state.json at once.
 */
export class SetAlertChannelUseCase {
  constructor(private readonly d: {
    state: MonitorState; clock: Clock; ids: IdGenerator; uow: UnitOfWork; audit: AuditLog; config: MonitorConfigStore;
    factory: AlertChannelFactory; sealer: SecretSealer; registry: AlertChannelRegistry; saveNow: () => Promise<void>;
  }) {}

  async execute(req: SetRequest, ctx: CommandContext): Promise<Result<SetResponse, AppError>> {
    const now = this.d.clock.wallNow();
    let independence: Independence | null = null;
    if (req.kind === 'EMAIL') {
      const known = this.d.state.targets.email;
      independence = emailIndependence({ smtpHost: req.config.smtp.host, from: req.config.from, to: req.config.to }, known === null ? undefined : known.business);
      if (independence === 'NOT_INDEPENDENT') return err(domainError('MONITOR_NOT_INDEPENDENT', 'the alert e-mail must not use the business mailbox provider'));
    }
    const loginError = await this.verify(req);
    // 03-A12: never verified while independence is unchecked; a failed login's own code wins
    const verify = loginError ?? (independence === 'UNCHECKED' ? 'INDEPENDENCE_UNCHECKED' : null);
    const existing = this.d.state.alertChannels.find((r) => r.kind === req.kind);
    const id = existing?.id ?? this.d.ids.next();
    const row: AlertChannelRecord = {
      id, kind: req.kind, enabled: req.enabled,
      sealed: this.d.sealer.seal(JSON.stringify(req.config), { tenantId: ctx.tenantId, table: 'alert_channels', rowId: id }),
      masked: maskConfig(req), verifiedAt: verify === null ? now : null, lastOkAt: verify === null ? now : existing?.lastOkAt ?? null,
      lastCheckedAt: now, lastErrorCode: verify, updatedBy: ctx.actor, updatedAt: now,
    };
    const result = await inCommandTx(this.d.uow, ctx, async (tx) => {
      await this.d.config.putAlertChannel(tx, ctx.tenantId, row);
      await this.d.audit.append(tx, {
        id: this.d.ids.next(), tenantId: ctx.tenantId, at: now, actor: ctx.actor, action: 'ALERT_CHANNEL_SET', targetKind: 'alert_channel',
        targetId: id, correlationId: ctx.correlationId, detail: { kind: req.kind, enabled: req.enabled, verified: verify === null, stepUpAt: ctx.stepUpAt },
      });
      return { channel: toAlertChannelView(req.kind, row), verified: verify === null, verifyErrorCode: verify };
    });
    if (result.ok && result.value.channel.updatedAt === now.toISOString()) {
      this.d.state.alertChannels = [...this.d.state.alertChannels.filter((r) => r.kind !== req.kind), row];
      if (req.kind !== 'DEADMAN') this.d.state.channelHealth.record(req.kind, loginError === null, now.getTime(), loginError);
      if (req.kind === 'EMAIL') this.d.state.emailIndependence = independence;
      this.d.registry.rebuild();
      await this.d.saveNow();
    }
    return result;
  }

  private async verify(req: SetRequest): Promise<string | null> {
    if (req.kind === 'DEADMAN') return null;                       // syntax only: the schema already checked the URLs
    const r = req.kind === 'TELEGRAM' ? await this.d.factory.telegram(req.config).selfCheck()
      : req.kind === 'NTFY' ? await this.d.factory.ntfy(req.config).selfCheck()
        : await this.d.factory.email(req.config).verifyLogin();
    if (r.ok) return null;
    return typeof r.error.details?.['errorCode'] === 'string' ? (r.error.details['errorCode'] as string) : r.error.code;
  }
}
```

`v2/services/monitor/src/application/use-cases/recheck-alert-independence.use-case.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import { emailIndependence, type Independence } from '../../domain/alerts/independence';
import type { AlertChannelRegistry } from '../alert-channel-registry';
import type { MonitorState } from '../monitor-state';
import type { AlertChannelConfig } from '../ports/alert-channel.port';
import type { SecretSealer } from '../ports/secret-sealer.port';

/**
 * 03-A12 (spec §9.4): the stored alert e-mail against the business mailbox, again — once at start and after every
 * monitor.targets refresh (TARGETS_REFRESH_MS), because that mailbox may become known, or move, after the channel was
 * set. The answer drives monitor.alert-channel:EMAIL (computed-checks.ts): UNCHECKED → unknown INDEPENDENCE_UNCHECKED,
 * NOT_INDEPENDENT → down MONITOR_NOT_INDEPENDENT (P2), INDEPENDENT → the channel's own health, sampled at once with a
 * self-check when the answer has just become INDEPENDENT (the last stored sample is older than the override's).
 */
export class RecheckAlertIndependenceUseCase {
  constructor(private readonly d: {
    state: MonitorState; clock: Clock; sealer: SecretSealer; registry: AlertChannelRegistry; tenantId: string;
    warn: (msg: string, f?: Record<string, unknown>) => void;
  }) {}

  async execute(): Promise<Independence | null> {
    const { state } = this.d;
    const row = state.alertChannels.find((r) => r.kind === 'EMAIL');
    if (row === undefined) {
      state.emailIndependence = null;
      return null;
    }
    const plain = this.d.sealer.open(row.sealed, { tenantId: this.d.tenantId, table: 'alert_channels', rowId: row.id });
    if (!plain.ok) {
      this.d.warn('alert e-mail channel cannot be opened with the key ring', { kind: 'EMAIL' });
      return state.emailIndependence;
    }
    const cfg = JSON.parse(plain.value) as AlertChannelConfig<'EMAIL'>;
    const known = state.targets.email;
    const next = emailIndependence({ smtpHost: cfg.smtp.host, from: cfg.from, to: cfg.to }, known === null ? undefined : known.business);
    const previous = state.emailIndependence;
    if (next === 'NOT_INDEPENDENT' && previous !== 'NOT_INDEPENDENT') this.d.warn('the alert e-mail shares the business mailbox provider', { code: 'MONITOR_NOT_INDEPENDENT' });
    state.emailIndependence = next;
    if (next === 'INDEPENDENT' && previous !== null && previous !== 'INDEPENDENT') await this.sampleChannel();
    return next;
  }

  /** One self-check of the EMAIL channel (EHLO + STARTTLS + QUIT, no message), recorded like the K2 ticker's. */
  private async sampleChannel(): Promise<void> {
    const built = this.d.registry.get('EMAIL');
    if (built.channel === null || !built.enabled) return;
    const r = await built.channel.selfCheck();
    const code = r.ok ? null : (typeof r.error.details?.['errorCode'] === 'string' ? (r.error.details['errorCode'] as string) : r.error.code);
    this.d.state.channelHealth.record('EMAIL', r.ok, this.d.clock.wallNow().getTime(), code);
  }
}
```

`v2/services/monitor/src/application/monitor-state.ts` (Task 14) — two edits (03-A12):

1. After the line `import { ChannelHealth, TickHistory } from '../domain/alerts/supervision-signals';` add
   `import type { Independence } from '../domain/alerts/independence';`.
2. Directly before the line `  /** Monotonic time every check_state row was last written (D33: at most every 10 s besides transitions). */` insert:

```ts
  /** 03-A12: the stored EMAIL alert channel against the business mailbox (spec §9.4); null = no EMAIL channel. Set by
   *  set-alert-channel, re-checked at start and after every targets refresh (RecheckAlertIndependenceUseCase). */
  emailIndependence: Independence | null = null;
```

`v2/services/monitor/src/application/computed-checks.ts` (Task 14) — replace the line

```ts
    const s = state.channelHealth.sample(channel, enabled, i.nowMs);
```

with

```ts
    // 03-A12: an alert e-mail is never green while its independence from the business mailbox is unchecked or broken
    const independence = channel === 'EMAIL' && enabled ? state.emailIndependence : null;
    const s = independence === 'UNCHECKED' ? { state: 'unknown' as const, detail: 'INDEPENDENCE_UNCHECKED', metrics: {}, observedAtMs: i.nowMs }
      : independence === 'NOT_INDEPENDENT' ? { state: 'down' as const, detail: 'MONITOR_NOT_INDEPENDENT', metrics: {}, observedAtMs: i.nowMs }
        : state.channelHealth.sample(channel, enabled, i.nowMs);
```

`v2/services/monitor/src/application/use-cases/set-maintenance.use-case.ts`:

```ts
import { domainError, err, type Clock, type IdGenerator, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import type { AuditLog, UnitOfWork } from '@jeeta/persistence';
import { currentWindows, needsStepUp, validateWindow } from '../../domain/alerts/maintenance';
import type { MonitorState } from '../monitor-state';
import type { MonitorConfigStore } from '../ports/config-store.port';
import type { MaintenanceRecord } from '../ports/records';
import { inCommandTx, type CommandContext } from '../use-case-context';
import { toMaintenanceView } from '../views';

type Req = RpcRequest<'v2.monitor.cmd.set-maintenance'>;
type Res = RpcResponse<'v2.monitor.cmd.set-maintenance'>;

/** v2.monitor.cmd.set-maintenance (spec §9.4 "Bakım modu"; D218): create or cancel; > 1 h needs step-up (admission). */
export class SetMaintenanceUseCase {
  constructor(private readonly d: { state: MonitorState; clock: Clock; ids: IdGenerator; uow: UnitOfWork; audit: AuditLog; config: MonitorConfigStore }) {}

  async execute(req: Req, ctx: CommandContext): Promise<Result<Res, AppError>> {
    const { state, clock } = this.d;
    const now = clock.wallNow();
    if (!state.dbUp()) return err(domainError('COMMON_DB_UNAVAILABLE', 'monitor database unavailable', { retriable: true }));
    if (req.action === 'cancel') {
      const w = state.maintenance.find((x) => x.id === req.windowId);
      if (!w) return err(domainError('MONITOR_MAINTENANCE_NOT_FOUND', 'no such window'));
      const result = await inCommandTx(this.d.uow, ctx, async (tx) => {
        await this.d.config.cancelMaintenance(tx, ctx.tenantId, w.id, now);
        await this.audit(tx, ctx, 'MAINTENANCE_CANCELLED', w.id, {});
        return { window: toMaintenanceView({ ...w, cancelledAt: now }) };
      });
      if (result.ok) state.maintenance = currentWindows(state.maintenance.map((x) => (x.id === w.id ? { ...x, cancelledAt: now } : x)), now.getTime());
      return result;
    }
    const startsAt = new Date(req.startsAt);
    const endsAt = new Date(req.endsAt);
    const refusal = validateWindow({ checkIds: req.checkIds, startsAt, endsAt }, now.getTime());
    if (refusal !== null) return err(domainError('MONITOR_INVALID_WINDOW', 'invalid maintenance window', { details: { reason: refusal } }));
    const w: MaintenanceRecord = { id: this.d.ids.next(), checkIds: [...req.checkIds], startsAt, endsAt, reason: req.reason, createdBy: ctx.actor, cancelledAt: null, createdAt: now };
    const result = await inCommandTx(this.d.uow, ctx, async (tx) => {
      await this.d.config.createMaintenance(tx, ctx.tenantId, w);
      await this.audit(tx, ctx, 'MAINTENANCE_SET', w.id, { checks: w.checkIds.length, minutes: Math.round((endsAt.getTime() - startsAt.getTime()) / 60_000), stepUpAt: needsStepUp(w) ? ctx.stepUpAt : null });
      return { window: toMaintenanceView(w) };
    });
    if (result.ok && result.value.window.id === w.id) state.maintenance = currentWindows([...state.maintenance, w], now.getTime());
    return result;
  }

  private audit(tx: Parameters<AuditLog['append']>[0], ctx: CommandContext, action: 'MAINTENANCE_SET' | 'MAINTENANCE_CANCELLED', id: string, detail: Record<string, string | number | boolean | null>): Promise<void> {
    return this.d.audit.append(tx, { id: this.d.ids.next(), tenantId: ctx.tenantId, at: this.d.clock.wallNow(), actor: ctx.actor, action, targetKind: 'maintenance_window', targetId: id, correlationId: ctx.correlationId, detail });
  }
}
```

`v2/services/monitor/src/application/use-cases/attempt-recovery.use-case.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import type { Metrics } from '@jeeta/contracts';
import { patternOf, subjectOf } from '../../domain/checks/check-id';
import type { MonitorState } from '../monitor-state';
import type { HistoryRecord } from '../ports/records';
import type { RecoveryCommands } from '../ports/recovery.port';

type Action = 'RESTART_WATCHER' | 'RECONNECT_ADB' | 'WAKE_SCREEN' | 'RESTART_UI_AUTOMATION' | 'RESTART_APP';
interface Trigger { checkId: string; action: Action; forMs: number }
const PER_HOUR = 3;

/**
 * Spec §9.5 L1 (D226): best-effort commands to the service that owns a check, never the only step (L0 and the watchdog's
 * L2 run regardless). At most 3 per (check, action) per hour; never for an unauthorized device, a hot phone or a battery
 * ≤ 20 % (straight to the human). Each attempt is an audit row and appears in IncidentView.recoveries.
 */
export class AttemptRecoveryUseCase {
  private readonly inFlight = new Set<string>();
  private readonly screenOffSince = new Map<string, number>();

  constructor(private readonly d: { state: MonitorState; clock: Clock; ids: { next(): string }; commands: RecoveryCommands; writeBehind: { enqueue(r: ReadonlyArray<HistoryRecord>): void } }) {}

  onTick(): void {
    const { state, clock } = this.d;
    const nowMono = clock.monotonicMs();
    for (const t of this.triggers(nowMono)) {
      const key = `${t.checkId}|${t.action}`;
      const nowMs = clock.wallNow().getTime();
      const recent = (state.recoveryLog.get(key) ?? []).filter((x) => nowMs - x < 3_600_000);
      if (recent.length >= PER_HOUR || this.inFlight.has(key)) continue;
      const incidentId = state.incidents.incidentOf(t.checkId)?.incident.id ?? null;
      state.recoveryLog.set(key, [...recent, nowMs]);
      this.inFlight.add(key);
      void this.send(t, incidentId, recent.length + 1).finally(() => this.inFlight.delete(key));
    }
  }

  private triggers(nowMono: number): Trigger[] {
    const { state } = this.d;
    const downFor = (id: string): number => {
      const e = state.checks.get(id);
      return e && e.state === 'down' && e.notUpSinceMono !== null ? nowMono - e.notUpSinceMono : -1;
    };
    const out: Trigger[] = [];
    const battery = (dev: string): Metrics => state.checks.get(`phone.battery:${dev}`)?.metrics ?? {};
    const blockedDevice = (dev: string): boolean => {
      const pct = battery(dev)['battery.pct'];
      return state.checks.get(`phone.device:${dev}`)?.metrics['device.state'] === 'unauthorized'
        || state.stateOf(`monitor.battery-hot:${dev}`) === 'down' || (typeof pct === 'number' && pct <= 20);
    };
    for (const e of state.checks.values()) {
      const p = patternOf(e.checkId);
      const subject = subjectOf(e.checkId) ?? '';
      if (p === 'mail.imap-session' && downFor(e.checkId) >= 60_000) out.push({ checkId: e.checkId, action: 'RESTART_WATCHER', forMs: 60_000 });
      if (p === 'phone.device' && !blockedDevice(subject)) {
        if (e.metrics['device.state'] === 'offline' && downFor(e.checkId) >= 30_000) out.push({ checkId: e.checkId, action: 'RECONNECT_ADB', forMs: 30_000 });
        const queued = state.checks.get('phone.intents')?.metrics['intents.queued'];
        if (e.metrics['screenOn'] === false && typeof queued === 'number' && queued > 0) {
          const since = this.screenOffSince.get(subject) ?? nowMono;
          this.screenOffSince.set(subject, since);
          if (nowMono - since >= 60_000) out.push({ checkId: e.checkId, action: 'WAKE_SCREEN', forMs: 60_000 });
        } else this.screenOffSince.delete(subject);
      }
      if (p === 'phone.ui-automation' && downFor(e.checkId) >= 60_000 && !blockedDevice(subject)) out.push({ checkId: e.checkId, action: 'RESTART_UI_AUTOMATION', forMs: 60_000 });
      if (p === 'phone.app' && downFor(e.checkId) >= 120_000 && e.metrics['installed'] === true && e.metrics['loggedIn'] === true) {
        const dev = state.targets.apps.get(subject)?.deviceId;
        const isBusiness = [state.targets.phone.WHATSAPP, state.targets.phone.INSTAGRAM].some((t) => t?.business?.appAccountId === subject);
        if (dev !== undefined && isBusiness && !blockedDevice(dev)) out.push({ checkId: e.checkId, action: 'RESTART_APP', forMs: 120_000 });
      }
    }
    return out;
  }

  private async send(t: Trigger, incidentId: string | null, n: number): Promise<void> {
    const { state, clock } = this.d;
    const key = `heal:${t.checkId}:${t.action}:${incidentId ?? 'none'}:${n}`;
    const reason = `${t.checkId} ${t.action}`;
    const subject = subjectOf(t.checkId) ?? '';
    const r = t.action === 'RESTART_WATCHER'
      ? await this.d.commands.recoverMailbox({ mailboxId: subject, action: 'RESTART_WATCHER', reason, key })
      : t.action === 'RESTART_APP'
        ? await this.d.commands.recoverDevice({ deviceId: state.targets.apps.get(subject)?.deviceId ?? '', rung: 'RESTART_APP', appAccountId: subject, reason, key })
        : await this.d.commands.recoverDevice({ deviceId: subject, rung: t.action, appAccountId: null, reason, key });
    const at = clock.wallNow();
    const outcome = r.ok ? 'ACCEPTED' : r.error.code === 'PHONE_RECOVERY_RATE_LIMITED' ? 'RATE_LIMITED' : r.error.code === 'PHONE_RECOVERY_UNAVAILABLE' ? 'UNAVAILABLE' : 'REJECTED';
    if (incidentId !== null) state.incidents.addRecovery(incidentId, { at, action: t.action, outcome, errorCode: r.ok ? null : r.error.code });
    this.d.writeBehind.enqueue([{ k: 'audit', row: { id: this.d.ids.next(), at, actor: { kind: 'system', id: 'monitor:recovery' }, action: 'RECOVERY_REQUESTED', targetKind: 'incident', targetId: incidentId, correlationId: null, detail: { checkId: t.checkId, action: t.action, outcome } } }]);
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/application/use-cases/commands.use-case.spec.ts`   Expected: PASS, 15 tests (among them: a consumed_events claim whose commit fails spends nothing of the conversation's one notice per hour, so the redelivered event is still `SENT`; an alert e-mail set while the business mailbox is unknown is `INDEPENDENCE_UNCHECKED` and re-checked in both outcomes).

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/application/use-case-context.ts services/monitor/src/application/alert-channel-registry.ts \
  services/monitor/src/application/monitor-state.ts services/monitor/src/application/computed-checks.ts \
  services/monitor/src/domain/alerts/independence.ts services/monitor/src/application/use-cases
git commit -m "feat(v2-monitor): dead letters, attention, control, alert channels and their independence, maintenance and self-healing use cases"
```


---

### Task 17: The probe framework — scheduler, runs, retries, the dead-man ping

Spec §7.6 ("Durdurulmuşken prob çalışmaz"; probe e-mail traffic ≤ 5 %), §8.4 (one run per kind, its steps, the timeline), §9.1 (cadences, K3), §9.4 (dead-man EMAIL / WHATSAPP / INSTAGRAM after every PASSED run; ALIVE from the tick), §9.6 (failure classes); contracts §6.6(c) `v2.monitor.cmd.run-probe` (errors `MONITOR_PROBE_NOT_CONFIGURED`, `…_PAUSED`, `…_BUSY`, `…_RATE_LIMITED`, `…_SERIES_NOT_ALLOWED`), §6.6(h) "Probes", 03-A4. The scenarios themselves are other plans' (e-mail plan 09, phone plans 12 and 13); here the framework is proven with `FakeProbeScenario`. Review Focus 5.

**Files:**
- Create (one use-case class per file, D293): `v2/services/monitor/src/application/use-cases/run-probe.use-case.ts`, `schedule-probes.use-case.ts`, `request-probe-run.use-case.ts`, `ping-deadman.use-case.ts`
- Test: `v2/services/monitor/src/application/use-cases/probes.use-case.spec.ts`

**Interfaces:**
- Consumes: the probe rules of Task 11; `WatchControlUseCase` (`watch-control.use-case.ts`), `inCommandTx`, `CommandContext` (Task 16); `FakeProbeScenario`, `FakeDeadman`, `makeHarness` (Tasks 13–14); `PROBE_KINDS`, `PROBE_TURN_TIMEOUT_MS`, `PROBE_TURN_GAP_MS`, `OPERATOR_PROBE_MAX_PER_HOUR`, `DEADMAN` from `@jeeta/contracts`; `type Scheduler` from `@jeeta/kernel`.
- Produces: `interface ProbeDeps { state; clock; ids; scheduler; scenarios: ReadonlyMap<ProbeKind, ProbeScenario>; writeBehind; events; onPassed: (kind) => void }` and `class RunProbeUseCase { constructor(d: ProbeDeps); running(kind: ProbeKind): boolean; start(i: { kind; depth; trigger: ProbeRunRecord['trigger']; requestedBy: Actor; retryOfRunId: string | null; retryNo: number; runId?: string }): ProbeRunRecord | null; whenIdle(): Promise<void>; prune(): void }` (`run-probe.use-case.ts`), `class ScheduleProbesUseCase { constructor(d: ProbeDeps & { run; history; tenantId; emailDailyLimit; cadenceOf }); execute(): Promise<void> }` (`schedule-probes.use-case.ts`), `class RequestProbeRunUseCase { execute(req: RpcRequest<'v2.monitor.cmd.run-probe'>, ctx: CommandContext): Promise<Result<RpcResponse<'v2.monitor.cmd.run-probe'>, AppError>> }` (`request-probe-run.use-case.ts`); `class PingDeadmanUseCase { constructor(d: { state; clock; pinger: () => DeadmanPinger | null }); onTick(): void; probePassed(kind: ProbeKind): void }` (`ping-deadman.use-case.ts`).

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/application/use-cases/probes.use-case.spec.ts`:

```ts
import { InMemoryAuditLog, InMemoryUnitOfWork } from '@jeeta/persistence';
import { probeCadenceMs, type ProbeDepth, type ProbeKind } from '@jeeta/contracts';
import { FakeDeadman } from '../../../test/fakes/alert-channels.fake';
import { TEST_TENANT, makeHarness } from '../../../test/fakes/monitor-harness';
import { FakeProbeScenario } from '../../../test/fakes/probe-scenario.fake';
import type { CommandContext } from '../use-case-context';
import { PingDeadmanUseCase } from './ping-deadman.use-case';
import { RequestProbeRunUseCase } from './request-probe-run.use-case';
import { RunProbeUseCase } from './run-probe.use-case';
import { ScheduleProbesUseCase } from './schedule-probes.use-case';
import { WatchControlUseCase } from './watch-control.use-case';

const MIN = 60_000;
const cadenceOf = (k: ProbeKind, d: ProbeDepth) => probeCadenceMs(k, d, 'workspace');
const systemSide = { probeSide: null, markerMissing: false, deviceUnavailable: false, inboundSeen: false, businessInboxHealthy: false, laterHop: null };

function setup() {
  const h = makeHarness();
  const scenario = new FakeProbeScenario('EMAIL');
  const scenarios = new Map<ProbeKind, FakeProbeScenario>([['EMAIL', scenario]]);
  const deadman = new FakeDeadman();
  const ping = new PingDeadmanUseCase({ state: h.state, clock: h.clock, pinger: () => deadman });
  const base = { state: h.state, clock: h.clock, ids: h.ids, scheduler: h.clock, scenarios, writeBehind: h.writeBehind, events: h.events, onPassed: (k: ProbeKind) => ping.probePassed(k) };
  const run = new RunProbeUseCase(base);
  const sched = new ScheduleProbesUseCase({ ...base, run, history: h.history, tenantId: TEST_TENANT, emailDailyLimit: 2_000, cadenceOf });
  const watch = new WatchControlUseCase({ state: h.state });
  const by = { kind: 'service' as const, id: 'conversation' as const };
  const control = (halted: boolean, mode: 'ON' | 'OFF') => {
    const at = h.clock.wallNowIso();
    watch.apply('sendsHalted', JSON.stringify({ halted, at, by, reason: null }));
    watch.apply('aiMode', JSON.stringify({ mode, at, by, reason: null }));
  };
  h.state.targets.email = { business: { mailboxId: '0192d000-0000-7000-8000-0000000000b1', address: 'business@example.com', smtpHost: 'smtp.example.com', aiEnabled: true }, probeAddress: 'probe@example.org' };
  const seconds = async (n: number) => {
    for (let i = 0; i < n; i += 1) {
      await h.seconds(1);
      await sched.execute();
      await run.whenIdle();
    }
  };
  return { h, scenario, deadman, run, sched, control, seconds, ping };
}
const probeIncidents = (h: ReturnType<typeof makeHarness>) => h.state.incidents.unresolved().filter((i) => i.rootCheckId.startsWith('monitor.probe'));

describe('probe scheduler (spec §7.6, §9.1, D213)', () => {
  it('runs no probe while sends are halted: K3 stays unknown and the paused evidence raises nothing', async () => {
    const { h, scenario, control, seconds } = setup();
    control(true, 'ON');
    await seconds(61);
    await h.clock.advance(90 * MIN);
    await seconds(5);
    expect(scenario.runs).toHaveLength(0);
    expect(h.state.stateOf('monitor.probe-overdue:EMAIL-transport')).toBe('unknown');
    expect(h.state.checks.get('monitor.probe:EMAIL-transport')?.detail).toBe('SENDS_HALTED');
    expect(probeIncidents(h)).toHaveLength(0);
  });
  it('runs nothing while AI is off or the control keys were never read', async () => {
    const { h, scenario, control, seconds } = setup();
    await seconds(65);
    expect(h.state.checks.get('monitor.probe:EMAIL-transport')?.detail).toBe('CONTROL_UNKNOWN');
    control(false, 'OFF');
    await seconds(2);
    expect(h.state.checks.get('monitor.probe:EMAIL-transport')?.detail).toBe('AI_OFF');
    expect(scenario.runs).toHaveLength(0);
  });
  it('lifting a long halt starts the probes and raises no spurious P1 (D212)', async () => {
    const { h, scenario, control, seconds, deadman } = setup();
    control(true, 'ON');
    await seconds(61);
    await h.clock.advance(120 * MIN);
    control(false, 'ON');
    await seconds(3);
    expect(scenario.runs.map((r) => [r.depth, r.trigger])).toEqual([['full', 'SCHEDULE'], ['transport', 'SCHEDULE']]);
    expect(h.state.stateOf('monitor.probe:EMAIL-transport')).toBe('up');
    expect(probeIncidents(h)).toHaveLength(0);
    expect(deadman.pings.filter((p) => p.check === 'EMAIL')).toHaveLength(2);
  });
  it('two SYSTEM_SIDE runs in a row (the run and its immediate retry) page P1 "uçtan uca döngü bozuldu"', async () => {
    const { h, scenario, control, seconds } = setup();
    control(false, 'ON');
    scenario.push({ state: 'PASSED' }, systemSide, systemSide);
    await seconds(61);
    await seconds(3);
    expect(scenario.runs.map((r) => [r.depth, r.trigger, r.retryNo])).toEqual([['full', 'SCHEDULE', 0], ['transport', 'SCHEDULE', 0], ['transport', 'RETRY', 1]]);
    expect(h.state.stateOf('monitor.probe:EMAIL-transport')).toBe('down');
    const [incident] = probeIncidents(h);
    expect(incident).toMatchObject({ rootCheckId: 'monitor.probe:EMAIL-transport', severity: 'P1' });
    expect(h.channels.byChannel.TELEGRAM.texts().some((t) => t.startsWith('[P1] Uçtan uca döngü bozuldu'))).toBe(true);
  });
  it('a PROBE_SIDE failure is the P2 "gözetim kör" and never K3 down', async () => {
    const { h, scenario, control, seconds } = setup();
    control(false, 'ON');
    scenario.push({ state: 'PASSED' }, { ...systemSide, probeSide: 'PROBE_MAILBOX_UNREADABLE' }, { ...systemSide, probeSide: 'PROBE_MAILBOX_UNREADABLE' });
    await seconds(64);
    expect(h.state.stateOf('monitor.probe:EMAIL-transport')).toBe('unknown');
    expect(h.state.stateOf('monitor.probe-class:EMAIL')).toBe('down');
    expect(probeIncidents(h).map((i) => [i.rootCheckId, i.severity])).toEqual([['monitor.probe-class:EMAIL', 'P2']]);
    expect(h.channels.byChannel.TELEGRAM.texts().some((t) => t.startsWith('[P2] Gözetim kör: prob hesabı'))).toBe(true);
  });
  it('a kind without a ready scenario is NOT_CONFIGURED', async () => {
    const { h, scenario, control, seconds } = setup();
    scenario.ready = 'NOT_CONFIGURED';
    control(false, 'ON');
    await seconds(62);
    expect(h.state.checks.get('monitor.probe:EMAIL-full')?.detail).toBe('NOT_CONFIGURED');
    expect(h.state.checks.get('monitor.probe:WHATSAPP-full')?.detail).toBe('META_RISK_NOT_ACCEPTED');
  });
});

describe('run-probe command (contracts §6.6(c), D219)', () => {
  const ctx = (n: number): CommandContext => ({
    tenantId: TEST_TENANT, actor: { kind: 'operator', id: '0192d000-0000-7000-8000-00000000aaaa', stepUpAt: 0 }, correlationId: '0192d000-0000-7000-8000-00000000cccc',
    causationId: null, idempotencyKey: `k-${n}`, command: { subject: 'v2.monitor.cmd.run-probe', idempotencyKey: `k-${n}`, requestHash: `h-${n}` }, stepUpAt: null,
  });
  it('starts an OPERATOR run, refuses an e-mail series, a busy kind, a paused kind and a seventh request in the hour', async () => {
    const { h, scenario, run, control, seconds } = setup();
    control(false, 'ON');
    await seconds(61);
    const audit = new InMemoryAuditLog();
    const req = new RequestProbeRunUseCase({ state: h.state, clock: h.clock, ids: h.ids, uow: new InMemoryUnitOfWork(), audit, run, scenarios: new Map([['EMAIL', scenario]]) });
    expect(await req.execute({ kind: 'EMAIL', depth: 'transport', count: 2 }, ctx(0))).toMatchObject({ ok: false, error: { code: 'MONITOR_PROBE_SERIES_NOT_ALLOWED' } });
    const first = await req.execute({ kind: 'EMAIL', depth: 'transport', count: 1 }, ctx(1));
    expect(first.ok).toBe(true);
    await run.whenIdle();
    expect(scenario.runs.at(-1)?.trigger).toBe('OPERATOR');
    expect(await req.execute({ kind: 'EMAIL', depth: 'transport', count: 1 }, ctx(1))).toEqual(first);   // same key: the stored reply
    for (let i = 2; i <= 6; i += 1) { await req.execute({ kind: 'EMAIL', depth: 'transport', count: 1 }, ctx(i)); await run.whenIdle(); }
    expect(await req.execute({ kind: 'EMAIL', depth: 'transport', count: 1 }, ctx(7))).toMatchObject({ ok: false, error: { code: 'MONITOR_PROBE_RATE_LIMITED' } });
    expect(audit.entries().map((e) => (e as { action: string }).action).every((a) => a === 'PROBE_REQUESTED')).toBe(true);
    control(true, 'ON');
    await seconds(1);
    expect(await req.execute({ kind: 'EMAIL', depth: 'full', count: 1 }, ctx(8))).toMatchObject({ ok: false, error: { code: 'MONITOR_PROBE_PAUSED', details: { reason: 'SENDS_HALTED' } } });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/application/use-cases/probes.use-case.spec.ts`   Expected: FAIL with `Cannot find module './ping-deadman.use-case' from 'src/application/use-cases/probes.use-case.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/application/use-cases/run-probe.use-case.ts`:

```ts
import type { Clock, IdGenerator, Scheduler } from '@jeeta/kernel';
import { PROBE_TURN_GAP_MS, PROBE_TURN_TIMEOUT_MS, type Actor, type HopMark, type ProbeDepth, type ProbeKind } from '@jeeta/contracts';
import { afterFinish, plannedTurns } from '../../domain/probes/probe-schedule';
import type { MonitorState, RunMemory } from '../monitor-state';
import type { BestEffortEvents } from '../ports/best-effort-events.port';
import type { ProbeRunIo, ProbeScenario, ProbeScenarioResult } from '../ports/probe-scenario.port';
import type { HistoryRecord, ProbeRunRecord } from '../ports/records';
import { toProbeRunView } from '../views';

const RUN_MEMORY_MS = 900_000;      // q.probe-runs without the database: the last 15 min (contracts §6.6(c))

export interface ProbeDeps {
  state: MonitorState; clock: Clock; ids: IdGenerator; scheduler: Scheduler;
  scenarios: ReadonlyMap<ProbeKind, ProbeScenario>;
  writeBehind: { enqueue(r: ReadonlyArray<HistoryRecord>): void };
  events: BestEffortEvents;
  onPassed: (kind: ProbeKind) => void;
}

/** Drives one ProbeScenario run (spec §8.4): the run row, its steps, the evidence, the retry series, the dead-man ping. */
export class RunProbeUseCase {
  private readonly inFlight = new Set<Promise<void>>();

  constructor(private readonly d: ProbeDeps) {}

  running(kind: ProbeKind): boolean {
    return [...this.d.state.runs.values()].some((r) => r.run.kind === kind && r.finishedMono === null);
  }

  start(i: { kind: ProbeKind; depth: ProbeDepth; trigger: ProbeRunRecord['trigger']; requestedBy: Actor; retryOfRunId: string | null; retryNo: number; runId?: string }): ProbeRunRecord | null {
    const scenario = this.d.scenarios.get(i.kind);
    if (!scenario || this.running(i.kind)) return null;
    const run: ProbeRunRecord = {
      id: i.runId ?? this.d.ids.next(), kind: i.kind, depth: i.depth, trigger: i.trigger, turns: plannedTurns(i.kind, i.depth), state: 'RUNNING',
      failureClass: null, failureCode: null, failureTurn: null, retryOfRunId: i.retryOfRunId, retryNo: i.retryNo, requestedBy: i.requestedBy,
      startedAt: this.d.clock.wallNow(), finishedAt: null, totalMs: null,
    };
    const mem: RunMemory = { run, steps: [], startedMono: this.d.clock.monotonicMs(), finishedMono: null };
    this.d.state.runs.set(run.id, mem);
    this.d.writeBehind.enqueue([{ k: 'probe-run', row: { ...run } }]);
    const p = this.drive(mem, scenario);
    this.inFlight.add(p);
    void p.finally(() => this.inFlight.delete(p));
    return run;
  }

  async whenIdle(): Promise<void> {
    while (this.inFlight.size > 0) await Promise.allSettled([...this.inFlight]);
  }

  prune(): void {
    const now = this.d.clock.monotonicMs();
    for (const [id, r] of this.d.state.runs) if (r.finishedMono !== null && now - r.finishedMono > RUN_MEMORY_MS) this.d.state.runs.delete(id);
  }

  private async drive(mem: RunMemory, scenario: ProbeScenario): Promise<void> {
    const { state, clock } = this.d;
    const turnTimeout = mem.run.kind === 'EMAIL' ? PROBE_TURN_TIMEOUT_MS.EMAIL : PROBE_TURN_TIMEOUT_MS.PHONE;
    const deadlineMs = mem.run.turns * turnTimeout + (mem.run.turns - 1) * PROBE_TURN_GAP_MS;
    const ac = new AbortController();
    const timer = this.d.scheduler.setTimeout(() => ac.abort(), deadlineMs);
    const wallAt = (mono: number): number => clock.wallNow().getTime() - (clock.monotonicMs() - mono);
    const io: ProbeRunIo = {
      step: (s) => {
        const prev = mem.steps[mem.steps.length - 1];
        const row = { ...s, id: this.d.ids.next(), runId: mem.run.id, seq: mem.steps.length + 1, durationMs: prev ? Math.max(0, s.at.getTime() - prev.at.getTime()) : null };
        mem.steps.push(row);
        this.d.writeBehind.enqueue([{ k: 'probe-step', row }]);
      },
      hopsOf: (runId) => state.hops.marksOf(runId).map((m): HopMark => ({
        correlationId: runId, hop: m.hop, service: m.service, at: new Date(m.atMs).toISOString(), turnId: m.turnId,
        probeRunId: m.probeRunId, probeTurn: m.probeTurn, sourceAt: null,
      })),
      markerMissingSince: (sinceMono, runId) => state.markerMissing.some((m) => m.receivedMono >= sinceMono && (m.runId === null || m.runId === runId)),
      businessInboxHealthy: (sinceMono) => {
        const id = state.targets.email?.business?.mailboxId;
        const e = id === undefined ? undefined : state.checks.get(`mail.imap-session:${id}`);
        return e !== undefined && e.state === 'up' && e.sinceMs <= wallAt(sinceMono);
      },
    };
    let result: ProbeScenarioResult | { state: 'ABORTED' };
    try {
      result = await scenario.run({ run: mem.run, deadlineMs }, io, ac.signal);
    } catch {
      result = ac.signal.aborted ? { state: 'ABORTED' } : { state: 'FAILED', failureClass: 'PROBE_SIDE', failureCode: 'PROBE_INTERNAL', failureTurn: 1 };
    } finally {
      timer.cancel();
    }
    this.finish(mem, result);
  }

  private finish(mem: RunMemory, result: ProbeScenarioResult | { state: 'ABORTED' }): void {
    const { state, clock } = this.d;
    const now = clock.wallNow();
    const run = mem.run;
    run.state = result.state;
    run.finishedAt = now;
    run.totalMs = Math.round(clock.monotonicMs() - mem.startedMono);
    if (result.state === 'FAILED') Object.assign(run, { failureClass: result.failureClass, failureCode: result.failureCode, failureTurn: result.failureTurn });
    mem.finishedMono = clock.monotonicMs();
    if (result.state === 'PASSED') state.evidence.onFinished(run.kind, run.depth, { state: 'PASSED' }, now.getTime());
    if (result.state === 'FAILED') state.evidence.onFinished(run.kind, run.depth, { state: 'FAILED', failureClass: result.failureClass }, now.getTime());
    state.slots = state.slots.map((s) => (s.kind === run.kind && s.depth === run.depth && run.trigger !== 'CANARY'
      ? afterFinish(s, { state: result.state, id: run.id, retryOfRunId: run.retryOfRunId, retryNo: run.retryNo }, now.getTime()) : s));
    this.d.writeBehind.enqueue([{ k: 'probe-run', row: { ...run } }]);
    if (result.state === 'PASSED') this.d.onPassed(run.kind);
    this.d.events.publish('monitor.probe-run-finished', { run: toProbeRunView(run, mem.steps) }, run.id);
  }
}
```

`v2/services/monitor/src/application/use-cases/schedule-probes.use-case.ts`:

```ts
import { MONITOR_WARMUP_MS, PROBE_KINDS, type ProbeDepth, type ProbeKind } from '@jeeta/contracts';
import { emailBudgetOk, pauseReasonOf, pickDue, plannedTurns } from '../../domain/probes/probe-schedule';
import type { MonitorHistoryStore } from '../ports/history-store.port';
import type { ProbeDeps, RunProbeUseCase } from './run-probe.use-case';

const CONTROL_FRESH_MS = 10_000;    // D213 CONTROL_UNKNOWN: a v2-control key unread (or the bus away) for > 10 s
const READINESS_CACHE_MS = 10_000;

/** Ticker monitor.probe-scheduler (1 s): pauses, due runs, retries, the e-mail budget, queued canary runs (spec §9.1). */
export class ScheduleProbesUseCase {
  private readonly readiness = new Map<ProbeKind, { ready: boolean; atMono: number }>();

  constructor(private readonly d: ProbeDeps & { run: RunProbeUseCase; history: MonitorHistoryStore; tenantId: string; emailDailyLimit: number; cadenceOf: (k: ProbeKind, d: ProbeDepth) => number }) {}

  async execute(): Promise<void> {
    const { state, clock } = this.d;
    const nowMono = clock.monotonicMs();
    const nowMs = clock.wallNow().getTime();
    const c = state.control;
    for (const kind of PROBE_KINDS) {
      const scenarioReady = await this.ready(kind, nowMono);
      const targets = kind === 'EMAIL' ? state.targets.email : state.targets.phone[kind];
      const business = targets?.business ?? null;
      const accountsConfigured = kind === 'EMAIL' ? business !== null : business !== null && (state.targets.phone[kind]?.probe ?? null) !== null;
      const reason = pauseReasonOf(kind, {
        warmingUp: state.warmingUp(nowMono), dbUp: state.dbUp(),
        controlKnown: c.confirmedMono !== null && nowMono - c.confirmedMono <= CONTROL_FRESH_MS,
        sendsHalted: c.sendsHalted?.halted ?? true, aiModeOn: c.aiMode?.mode === 'ON', metaRiskAccepted: c.metaRiskAccepted !== null,
        scenarioReady, accountsConfigured, businessAiEnabled: business?.aiEnabled === true, budgetOk: true,
      });
      for (const depth of ['transport', 'full'] as const) state.evidence.setPaused(kind, depth, reason, nowMs);
      if (reason !== null || this.d.run.running(kind)) continue;
      const canary = state.canaryQueue.find((q) => q.kind === kind && q.dueAtMs <= nowMs);
      if (canary) {
        state.canaryQueue = state.canaryQueue.filter((q) => q !== canary);
        this.d.run.start({ kind, depth: canary.depth, trigger: 'CANARY', requestedBy: canary.requestedBy, retryOfRunId: null, retryNo: 0, runId: canary.runId });
        continue;
      }
      const due = pickDue(state.slots.filter((s) => s.kind === kind), nowMs, (s) => this.d.cadenceOf(s.kind, s.depth), state.startedAt.getTime() + MONITOR_WARMUP_MS);
      if (!due) continue;
      if (kind === 'EMAIL') {
        const used = await this.d.history.emailProbeTurnsSince(this.d.tenantId, new Date(nowMs - 86_400_000));
        state.emailBudget = { usedLast24h: used, limit: Math.floor(this.d.emailDailyLimit * 0.05) };
        if (!emailBudgetOk(used, plannedTurns(kind, due.slot.depth), this.d.emailDailyLimit)) {
          for (const depth of ['transport', 'full'] as const) state.evidence.setPaused(kind, depth, 'BUDGET', nowMs);
          continue;
        }
      }
      this.d.run.start({
        kind, depth: due.slot.depth, trigger: due.trigger, requestedBy: { kind: 'system', id: 'monitor:probe-scheduler' },
        retryOfRunId: due.slot.retry?.ofRunId ?? null, retryNo: due.slot.retry?.nextNo ?? 0,
      });
    }
    this.d.run.prune();
  }

  private async ready(kind: ProbeKind, nowMono: number): Promise<boolean> {
    const s = this.d.scenarios.get(kind);
    if (!s) return false;
    const cached = this.readiness.get(kind);
    if (cached && nowMono - cached.atMono < READINESS_CACHE_MS) return cached.ready;
    const ready = (await s.readiness()) === 'READY';
    this.readiness.set(kind, { ready, atMono: nowMono });
    return ready;
  }
}
```

`v2/services/monitor/src/application/use-cases/request-probe-run.use-case.ts`:

```ts
import { domainError, err, type Clock, type IdGenerator, type Result } from '@jeeta/kernel';
import { CANARY_SPACING_MS, OPERATOR_PROBE_MAX_PER_HOUR, type AppError, type ProbeKind, type RpcRequest, type RpcResponse } from '@jeeta/contracts';
import type { AuditLog, UnitOfWork } from '@jeeta/persistence';
import type { MonitorState } from '../monitor-state';
import type { ProbeScenario } from '../ports/probe-scenario.port';
import { inCommandTx, type CommandContext } from '../use-case-context';
import type { RunProbeUseCase } from './run-probe.use-case';

type RunProbeRequest = RpcRequest<'v2.monitor.cmd.run-probe'>;
type RunProbeResponse = RpcResponse<'v2.monitor.cmd.run-probe'>;

/** v2.monitor.cmd.run-probe (contracts §6.6(c); D219): an operator run now, or a CANARY series 3 min apart (phone only). */
export class RequestProbeRunUseCase {
  constructor(private readonly d: { state: MonitorState; clock: Clock; ids: IdGenerator; uow: UnitOfWork; audit: AuditLog; run: RunProbeUseCase; scenarios: ReadonlyMap<ProbeKind, ProbeScenario> }) {}

  async execute(req: RunProbeRequest, ctx: CommandContext): Promise<Result<RunProbeResponse, AppError>> {
    const { state, clock } = this.d;
    const now = clock.wallNow();
    const nowMs = now.getTime();
    if (req.kind === 'EMAIL' && req.count > 1) return err(domainError('MONITOR_PROBE_SERIES_NOT_ALLOWED', 'an e-mail probe is one run'));
    const scenario = this.d.scenarios.get(req.kind);
    if (!scenario || (await scenario.readiness()) !== 'READY') return err(domainError('MONITOR_PROBE_NOT_CONFIGURED', 'probe not configured'));
    const paused = state.evidence.get(req.kind, req.depth).pausedReason;
    if (paused !== null) return err(domainError('MONITOR_PROBE_PAUSED', 'probes are paused', { details: { reason: paused } }));
    if (req.count === 1 && this.d.run.running(req.kind)) return err(domainError('MONITOR_PROBE_BUSY', 'a run of this kind is in flight', { retriable: true }));
    state.operatorProbes = state.operatorProbes.filter((t) => nowMs - t < 3_600_000);
    if (state.operatorProbes.length >= OPERATOR_PROBE_MAX_PER_HOUR) return err(domainError('MONITOR_PROBE_RATE_LIMITED', 'too many operator probes this hour'));
    const runIds = Array.from({ length: req.count }, () => this.d.ids.next());
    const result = await inCommandTx(this.d.uow, ctx, async (tx) => {
      await this.d.audit.append(tx, {
        id: this.d.ids.next(), tenantId: ctx.tenantId, at: now, actor: ctx.actor, action: 'PROBE_REQUESTED', targetKind: 'probe_run',
        targetId: runIds[0] ?? null, correlationId: ctx.correlationId, detail: { kind: req.kind, depth: req.depth, count: req.count },
      });
      return { runIds, firstStartsAt: now.toISOString() };
    });
    if (!result.ok || result.value.runIds[0] !== runIds[0]) return result;   // a replay: nothing to start again
    state.operatorProbes.push(nowMs);
    if (req.count === 1) {
      this.d.run.start({ kind: req.kind, depth: req.depth, trigger: 'OPERATOR', requestedBy: ctx.actor, retryOfRunId: null, retryNo: 0, runId: runIds[0] });
    } else if (req.kind !== 'EMAIL') {
      const phoneKind = req.kind;
      runIds.forEach((runId, n) => state.canaryQueue.push({ kind: phoneKind, depth: req.depth, runId, dueAtMs: nowMs + n * CANARY_SPACING_MS, requestedBy: ctx.actor }));
    }
    return result;
  }
}
```

`v2/services/monitor/src/application/use-cases/ping-deadman.use-case.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import { DEADMAN, type ProbeKind } from '@jeeta/contracts';
import { WATCHED_SERVICES } from '../../domain/checks/heartbeats';
import { aliveDecision } from '../../domain/alerts/supervision-signals';
import type { MonitorState } from '../monitor-state';
import type { DeadmanPinger } from '../ports/deadman.port';

/**
 * Spec §9.4 "Ölü adam anahtarı" (healthchecks.io, four checks; B6): ALIVE from the end of the tick, at most every 30 s,
 * only while the monitor can vouch for itself; `/fail` when it crash-loops or no alert channel works; the channel checks
 * after every PASSED probe of that kind. A ping never blocks the tick.
 */
export class PingDeadmanUseCase {
  constructor(private readonly d: { state: MonitorState; clock: Clock; pinger: () => DeadmanPinger | null }) {}

  onTick(): void {
    const { state, clock } = this.d;
    const pinger = this.d.pinger();
    if (pinger === null || state.deadman.inFlight) return;
    const nowMono = clock.monotonicMs();
    if (state.deadman.lastAttemptMono !== null && nowMono - state.deadman.lastAttemptMono < DEADMAN.aliveMinIntervalMs) return;
    const nowMs = clock.wallNow().getTime();
    const decision = aliveDecision({
      lastTicksRan: state.ticks.lastTicksRan(),
      heartbeatStates: WATCHED_SERVICES.map((s) => state.stateOf(`monitor.heartbeat:${s}`)),
      alertingUp: state.stateOf('monitor.alerting') === 'up',
      startsLast10m: state.starts.filter((t) => nowMs - t.getTime() <= DEADMAN.failOnRestarts.windowMs).length,
    });
    if (decision === null) return;
    state.deadman.inFlight = true;
    state.deadman.lastAttemptMono = nowMono;
    void pinger.ping('ALIVE', decision).then((r) => {
      state.deadman.failReported = decision === 'fail';
      state.deadman.lastAliveOk = r.ok && decision === 'ok';
      if (r.ok && decision === 'ok') state.deadman.lastAliveMono = nowMono;
    }).finally(() => { state.deadman.inFlight = false; });
  }

  probePassed(kind: ProbeKind): void {
    const pinger = this.d.pinger();
    if (pinger !== null) void pinger.ping(kind, 'ok');
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/application/use-cases/probes.use-case.spec.ts`   Expected: PASS, 7 tests.

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/application/use-cases/run-probe.use-case.ts services/monitor/src/application/use-cases/schedule-probes.use-case.ts \
  services/monitor/src/application/use-cases/request-probe-run.use-case.ts services/monitor/src/application/use-cases/ping-deadman.use-case.ts \
  services/monitor/src/application/use-cases/probes.use-case.spec.ts
git commit -m "feat(v2-monitor): probe scheduler, runs, retries and the dead-man pings"
```


---

### Task 18: Snapshot, queries, restore, hop collection and housekeeping

Spec §7.6 ("Yeniden başlangıç": starts first, then Postgres or — when it does not answer — `state.json`; an incident with `alertedAt` is never alerted again), §7.8 / §12.5 (the snapshot, `green` per service), §8.4 (the timeline), §9.4 (daily digest), §9.7 / §11.3 (retention, rollups); contracts §6.6(c) ("Without DB" column), §6.6(g), D25, D32, D221, D237, 03-A6. Review Focus 1: Postgres down → the history spools and replays first when it is back; a restart without the database comes back from the file; a restart while Postgres is back but behind (the spool not replayed yet) also takes the checks and the unresolved incidents from the file, so an incident alerted while Postgres was down is not alerted a second time (spec §7.6 "daha önce alarmı verilmiş olayı yeniden alarmlamaz"). The restore never replays the spool itself: that would hold back every alert for as long as the replay takes; the first `monitor.flush` replays it before anything newer.

**Files:**
- Create (one use-case class per file, D293): `v2/services/monitor/src/application/use-cases/build-snapshot.use-case.ts`, `get-snapshot.use-case.ts`, `get-incidents.use-case.ts`, `get-probe-runs.use-case.ts`, `get-timeline.use-case.ts`, `get-dlq.use-case.ts`, `get-alert-channels.use-case.ts`, `restore-state.use-case.ts`, `send-daily-digest.use-case.ts`, `prune-history.use-case.ts`, `flush-rollups.use-case.ts`, `refresh-targets.use-case.ts`, `save-local-state.use-case.ts`, `collect-hop.use-case.ts`
- Create: `v2/services/monitor/src/application/monitor-queries.ts` (the six query use cases the bus handlers serve, built together)
- Test: `v2/services/monitor/src/application/use-cases/snapshot-and-restore.use-case.spec.ts`

**Interfaces:**
- Consumes: Tasks 13–17; `MonitorSnapshotSchema`, `TCP_PORTS`, `PROBE_KINDS`, `type RpcRequest`, `type RpcResponse` from `@jeeta/contracts`; `withTimeout`, `type Sleeper` from `@jeeta/kernel`; `type ConsumedEvents`, `type ProcessedCommands`, `CONSUMED_EVENTS_RETENTION_MS`, `PROCESSED_COMMANDS_RETENTION_MS`, `AUDIT_LOG_RETENTION_MS` from `@jeeta/persistence`.
- Produces: `class BuildSnapshotUseCase { constructor(d: { state; clock; busConnected; cadenceOf; scenarios; live: LivePublisher }); execute(): MonitorSnapshot }`; the query use cases, each `execute(…)` answering `Result<RpcResponse<subject>, AppError>` (a Promise for the three that may read Postgres): `GetSnapshotUseCase { execute() }`, `GetIncidentsUseCase { execute(q) }`, `GetProbeRunsUseCase { execute(q) }`, `GetTimelineUseCase { execute(q) }`, `GetDlqUseCase { execute(q) }`, `GetAlertChannelsUseCase { execute() }` (`get-<name>.use-case.ts`); `interface MonitorQueries { snapshot: GetSnapshotUseCase; incidents: GetIncidentsUseCase; probeRuns: GetProbeRunsUseCase; timeline: GetTimelineUseCase; dlq: GetDlqUseCase; alertChannels: GetAlertChannelsUseCase }`, `interface MonitorQueryDeps { state; history; tenantId; cadenceOf }`, `createMonitorQueries(d: MonitorQueryDeps): MonitorQueries` (`application/monitor-queries.ts`); `interface RestoreStateDeps`, `class RestoreStateUseCase { execute(): Promise<{ source: 'database' | 'file' | 'empty' }> }`; `SendDailyDigestUseCase { execute(): Promise<boolean> }` (`send-daily-digest`), `PruneHistoryUseCase { execute(): Promise<void> }` (`prune-history`), `FlushRollupsUseCase { execute(): number }` (`flush-rollups`), `RefreshTargetsUseCase { execute(): Promise<void> }` (`refresh-targets`), `SaveLocalStateUseCase { execute(urgent: boolean): Promise<void> }` (`save-local-state`); `class CollectHopUseCase { execute(mark: HopMark): void }`.

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/application/use-cases/snapshot-and-restore.use-case.spec.ts`:

```ts
import { MonitorSnapshotSchema, probeCadenceMs, type ProbeDepth, type ProbeKind } from '@jeeta/contracts';
import { FakeDeadman } from '../../../test/fakes/alert-channels.fake';
import { InMemoryLocalStateFile, InMemoryMonitorConfigStore, InMemoryStartsFile } from '../../../test/fakes/history.fake';
import { SERVICES, TEST_TENANT, check, makeHarness } from '../../../test/fakes/monitor-harness';
import { RecordingLive } from '../../../test/fakes/world.fake';
import { createMonitorQueries } from '../monitor-queries';
import { MonitorState } from '../monitor-state';
import { BuildSnapshotUseCase } from './build-snapshot.use-case';
import { CollectHopUseCase } from './collect-hop.use-case';
import { PingDeadmanUseCase } from './ping-deadman.use-case';
import { RestoreStateUseCase } from './restore-state.use-case';
import { SaveLocalStateUseCase } from './save-local-state.use-case';

const cadenceOf = (k: ProbeKind, d: ProbeDepth) => probeCadenceMs(k, d, 'workspace');

describe('snapshot (D25, spec §7.8, §12.5)', () => {
  it('is a valid MonitorSnapshot; a service is green only with its heartbeat up and no K1 check of it down', async () => {
    const h = makeHarness();
    const live = new RecordingLive();
    const snap = new BuildSnapshotUseCase({ state: h.state, clock: h.clock, busConnected: () => true, cadenceOf, scenarios: new Map(), live });
    await h.seconds(61, SERVICES, () => h.beat('auth', [check('auth.signing', 'down', h.clock.wallNowIso())]));
    const s = snap.execute();
    expect(MonitorSnapshotSchema.parse(s)).toBeTruthy();
    expect(live.snapshots).toHaveLength(1);
    const svc = Object.fromEntries(s.services.map((x) => [x.service, x]));
    expect(svc['mail']).toMatchObject({ heartbeat: 'up', green: true });
    expect(svc['auth']).toMatchObject({ heartbeat: 'up', green: false });
    expect(s.overall).toBe('red');
    expect(s.checks.find((c) => c.id === 'auth.signing')).toMatchObject({ tone: 'red', reporter: 'auth' });
  });
  it('shows the phone-owned ports unknown "PHONE_SERVICE_DOWN" while the phone heartbeat is down, and joined checks as DEPENDENCY', async () => {
    const h = makeHarness();
    const snap = new BuildSnapshotUseCase({ state: h.state, clock: h.clock, busConnected: () => true, cadenceOf, scenarios: new Map(), live: new RecordingLive() });
    await h.seconds(61, SERVICES, () => h.beat('phone', [check('phone.adb-server', 'up', h.clock.wallNowIso())]));
    await h.seconds(8, SERVICES.filter((x) => x !== 'phone'));
    const s = snap.execute();
    expect(s.ports.find((p) => p.name === 'adb-server')).toMatchObject({ state: 'unknown', detail: 'PHONE_SERVICE_DOWN' });
    expect(s.checks.find((c) => c.id === 'monitor.tcp:mail-http')).toBeUndefined();
    expect(s.ports.find((p) => p.name === 'monitor-http')).toMatchObject({ state: 'up', watchedBy: 'self' });
  });
  it("carries the agent's agent.llm by id with its own state — the console board's AI pill reads it (plan 04) — and leaves it out until the agent reports it", async () => {
    const h = makeHarness();
    const snap = new BuildSnapshotUseCase({ state: h.state, clock: h.clock, busConnected: () => true, cadenceOf, scenarios: new Map(), live: new RecordingLive() });
    const llm = (state: 'up' | 'down' | 'unknown') => () => h.beat('agent', [check('agent.llm', state, h.clock.wallNowIso())]);
    const view = () => snap.execute().checks.find((c) => c.id === 'agent.llm');
    await h.seconds(61);
    expect(view()).toBeUndefined();                                                // the board says "AI durumu bilinmiyor"
    await h.seconds(2, SERVICES, llm('unknown'));
    expect(view()).toMatchObject({ reporter: 'agent', state: 'unknown', tone: 'grey' });
    await h.seconds(2, SERVICES, llm('up'));
    expect(view()).toMatchObject({ reporter: 'agent', state: 'up', tone: 'green' });   // only now "AI açık" (with aiMode ON)
    await h.seconds(2, SERVICES, llm('down'));
    expect(view()).toMatchObject({ reporter: 'agent', state: 'down', tone: 'red' });
  });
});

describe('queries without the database (contracts §6.6(c) "Without DB")', () => {
  it('incidents from memory, timeline from the hop window, dlq from the index', async () => {
    const h = makeHarness();
    h.setOwn((at) => [check('monitor.db', 'down', at), check('monitor.nats', 'up', at)]);
    await h.seconds(61);
    const q = createMonitorQueries({ state: h.state, history: h.history, tenantId: TEST_TENANT, cadenceOf });
    h.history.down = true;
    const inc = await q.incidents.execute({ state: null, cursor: null, limit: 50 });
    expect(inc).toMatchObject({ ok: true, value: { nextCursor: null } });
    expect(inc.ok && inc.value.incidents.some((i) => i.rootCheckId === 'monitor.db')).toBe(true);
    expect(await q.timeline.execute({ correlationId: '0192d000-0000-7000-8000-0000000000f1' })).toEqual({ ok: true, value: { correlationId: '0192d000-0000-7000-8000-0000000000f1', source: 'none', hops: [] } });
    expect(q.alertChannels.execute()).toMatchObject({ ok: true, value: { channels: [{ kind: 'TELEGRAM', configured: true }, { kind: 'NTFY' }, { kind: 'EMAIL' }, { kind: 'DEADMAN', configured: false }], deadmanSettings: [{ check: 'ALIVE', periodSec: 60, graceSec: 60 }, { check: 'EMAIL', periodSec: 1200, graceSec: 600 }, { check: 'WHATSAPP', periodSec: 1800, graceSec: 900 }, { check: 'INSTAGRAM', periodSec: 3600, graceSec: 1800 }] } });
  });
});

describe('hop marks (spec §6.3 "Hop işaretleri", §8.4)', () => {
  it('a segment feeds the timeline from memory and the hop rollup; a mark without a probe run writes no probe step', async () => {
    const h = makeHarness();
    const q = createMonitorQueries({ state: h.state, history: h.history, tenantId: TEST_TENANT, cadenceOf });
    const hops = new CollectHopUseCase({ state: h.state, clock: h.clock, ids: h.ids, tenantId: TEST_TENANT, writeBehind: h.writeBehind });
    const corr = '0192d000-0000-7000-8000-0000000000e1';
    const mark = (hop: 'mail.inbound-announced' | 'mail.inbound-received', at: string) => ({ correlationId: corr, hop, service: 'mail' as const, at, turnId: null, probeRunId: null, probeTurn: null, sourceAt: null });
    hops.execute(mark('mail.inbound-announced', '2026-10-02T00:00:00.000Z'));
    await h.clock.advance(1_200);
    hops.execute(mark('mail.inbound-received', '2026-10-02T00:00:01.200Z'));
    const t = await q.timeline.execute({ correlationId: corr });
    expect(t).toMatchObject({ ok: true, value: { source: 'memory', hops: [{ hop: 'mail.inbound-announced', sinceStartMs: 0 }, { hop: 'mail.inbound-received', sincePrevMs: 1_200 }] } });
    expect(h.state.rollups.drainBefore(Date.parse('2026-10-02T00:01:00.000Z')).map((r) => [r.seriesKey, r.samples, r.maxMs])).toEqual([['hop:mail-intake', 1, 1_200]]);
    expect(h.writeBehind.pending()).toBe(0);
  });
});

describe('write-behind and restart (spec §7.6 "Bellekte önce", "Yeniden başlangıç")', () => {
  it('spools while Postgres is down and replays the spool first when it is back', async () => {
    const h = makeHarness();
    await h.seconds(61);
    h.history.down = true;
    await h.seconds(3, SERVICES.filter((s) => s !== 'mail'));
    await h.writeBehind.flush({ dbUp: false, diskCritical: false });
    expect(h.spool.lines.length).toBeGreaterThan(0);
    expect(h.history.transitions.size).toBe(0);
    h.history.down = false;
    await h.writeBehind.flush({ dbUp: true, diskCritical: false });
    expect(h.spool.lines).toHaveLength(0);
    expect(h.history.checkStates.size).toBeGreaterThan(0);
  });
  it('a monitor restarted without its database comes back from state.json: unresolved incident (not re-alerted), dead letters, restarts', async () => {
    const h = makeHarness();
    await h.seconds(61);
    await h.seconds(7, SERVICES.filter((s) => s !== 'mail'));
    expect(h.channels.byChannel.TELEGRAM.sent).toHaveLength(1);
    const file = new InMemoryLocalStateFile();
    await new SaveLocalStateUseCase({ state: h.state, clock: h.clock, file }).execute(true);
    const next = new MonitorState(h.ids.next(), h.clock.wallNow(), h.clock.monotonicMs(), { nextId: () => h.ids.next(), refOf: (id) => id.slice(-6).toUpperCase() });
    const starts = new InMemoryStartsFile();
    h.history.down = true;
    const r = await new RestoreStateUseCase({ state: next, clock: h.clock, sleeper: h.clock, tenantId: TEST_TENANT, history: h.history, config: new InMemoryMonitorConfigStore(), localState: file, starts, spool: h.spool, warn: () => undefined }).execute();
    expect(r.source).toBe('file');
    expect(next.incidents.unresolved().map((i) => [i.rootCheckId, i.alertedAt !== null])).toEqual([['monitor.heartbeat:mail', true]]);
    expect(next.checks.get('monitor.heartbeat:mail')?.state).toBe('down');
    expect(next.alertChannels).toHaveLength(3);
    expect(starts.starts).toHaveLength(1);
  });
  it('Postgres back but behind (the spool not replayed yet): the alerted incident comes from state.json, so it is not alerted twice', async () => {
    const h = makeHarness();
    await h.seconds(61);
    await h.writeBehind.flush({ dbUp: true, diskCritical: false });
    h.history.down = true;
    await h.seconds(7, SERVICES.filter((s) => s !== 'mail'));
    await h.writeBehind.flush({ dbUp: false, diskCritical: false });
    expect(h.spool.lines.some((l) => l.k === 'incident')).toBe(true);
    const file = new InMemoryLocalStateFile();
    await new SaveLocalStateUseCase({ state: h.state, clock: h.clock, file }).execute(true);
    h.history.down = false;                                      // Postgres answers again, without the incident
    expect([...h.history.incidents.values()]).toEqual([]);
    const next = new MonitorState(h.ids.next(), h.clock.wallNow(), h.clock.monotonicMs(), { nextId: () => h.ids.next(), refOf: (id) => id.slice(-6).toUpperCase() });
    const r = await new RestoreStateUseCase({ state: next, clock: h.clock, sleeper: h.clock, tenantId: TEST_TENANT, history: h.history, config: new InMemoryMonitorConfigStore(), localState: file, starts: new InMemoryStartsFile(), spool: h.spool, warn: () => undefined }).execute();
    expect(r.source).toBe('file');
    expect(next.incidents.unresolved().map((i) => [i.rootCheckId, i.alertedAt !== null])).toEqual([['monitor.heartbeat:mail', true]]);
  });
});

describe('dead-man ALIVE (spec §9.4)', () => {
  it('pings ok at most every 30 s once 30 ticks ran with every heartbeat decided; fails on the third start in 10 min', async () => {
    const h = makeHarness();
    const deadman = new FakeDeadman();
    const ping = new PingDeadmanUseCase({ state: h.state, clock: h.clock, pinger: () => deadman });
    h.state.starts = [h.clock.wallNow()];
    for (let i = 0; i < 95; i += 1) { await h.seconds(1); ping.onTick(); await Promise.resolve(); }
    expect(deadman.pings.filter((p) => p.outcome === 'ok').map(() => 1)).toEqual([1, 1, 1]);   // at 31 s (30 ticks ran), 61 s and 91 s
    h.state.starts = [h.clock.wallNow(), h.clock.wallNow(), h.clock.wallNow()];
    await h.clock.advance(30_000);
    ping.onTick();
    await Promise.resolve();
    expect(deadman.pings.at(-1)).toEqual({ check: 'ALIVE', outcome: 'fail' });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/application/use-cases/snapshot-and-restore.use-case.spec.ts`   Expected: FAIL with `Cannot find module '../monitor-queries' from 'src/application/use-cases/snapshot-and-restore.use-case.spec.ts'`.

- [ ] **Step 3: Implement**


`v2/services/monitor/src/application/use-cases/build-snapshot.use-case.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import {
  MONITOR_WARMUP_MS, PROBE_EVIDENCE, PROBE_KINDS, SERVICE_NAMES, TCP_PORTS,
  type MonitorSnapshot, type ProbeDepth, type ProbeKind,
} from '@jeeta/contracts';
import { currentWindows, silencedByMaintenance } from '../../domain/alerts/maintenance';
import { toneOf, worstTone } from '../../domain/alerts/alert-text';
import { nextDueAtMs } from '../../domain/probes/probe-schedule';
import type { MonitorState } from '../monitor-state';
import type { LivePublisher } from '../ports/best-effort-events.port';
import type { ProbeScenario } from '../ports/probe-scenario.port';
import { toDlqView, toIncidentView, toMaintenanceView, toProbeRunView } from '../views';

type CheckView = MonitorSnapshot['checks'][number];

/**
 * The whole live state, once per tick (D25): on v2.monitor.live, GET /snapshot(/stream) and q.snapshot. The monitor
 * computes every age and tone; the console only draws (spec §7.8). `services[s].green` is update.sh's "green" (spec §12.5).
 */
export class BuildSnapshotUseCase {
  constructor(private readonly d: {
    state: MonitorState; clock: Clock; busConnected: () => boolean; cadenceOf: (k: ProbeKind, d: ProbeDepth) => number;
    scenarios: ReadonlyMap<ProbeKind, ProbeScenario>; live: LivePublisher;
  }) {}

  execute(): MonitorSnapshot {
    const { state, clock } = this.d;
    const nowMono = clock.monotonicMs();
    const now = clock.wallNow();
    const nowMs = now.getTime();
    const warming = state.warmingUp(nowMono);
    const checks: CheckView[] = [...state.checks.values()].map((e) => {
      const joined = state.incidents.incidentOf(e.checkId);
      const suppressedBy = joined?.role === 'member' ? 'DEPENDENCY' as const
        : e.state === 'down' && warming ? 'WARMUP' as const
          : e.state === 'down' && silencedByMaintenance(state.maintenance, e.checkId, e.severity, nowMs) ? 'MAINTENANCE' as const : null;
      return {
        id: e.checkId, reporter: e.reporter, tier: e.tier, rule: e.rule, severity: e.severity, state: e.state,
        tone: toneOf(e.state, e.metrics['stale'] === true, e.badStreak), since: new Date(e.sinceMs).toISOString(),
        observedAt: e.observedAtMs === null ? null : new Date(e.observedAtMs).toISOString(),
        ageMs: e.lastSampleMono === null ? null : Math.max(0, Math.round(nowMono - e.lastSampleMono)),
        detail: e.detail, metrics: e.metrics, ref: e.ref, badStreak: e.badStreak, suppressedBy,
        parentCheckId: joined?.role === 'member' ? joined.incident.rootCheckId : null, incidentId: joined?.incident.id ?? null,
      };
    });
    const services = SERVICE_NAMES.map((service) => {
      const k1Down = [...state.checks.values()].some((e) => e.reporter === service && e.tier === 'K1' && e.state === 'down' && e.checkId !== `monitor.heartbeat:${service}`);
      if (service === 'monitor') {
        return { service, instance: null, version: null, startedAt: state.startedAt.toISOString(), lastBeatAgeMs: 0, heartbeat: 'up' as const, stale: false, restarts5m: state.restarts.count('monitor', nowMs, 300_000), restarts10m: state.restarts.count('monitor', nowMs, 600_000), green: !k1Down };
      }
      const beat = state.beats.get(service);
      const hb = state.checks.get(`monitor.heartbeat:${service}`);
      const age = hb?.metrics['lastBeatAgeMs'];
      return {
        service, instance: beat?.instance ?? null, version: beat?.version ?? null, startedAt: beat?.startedAt ?? null,
        lastBeatAgeMs: typeof age === 'number' ? Math.round(age) : null, heartbeat: hb?.state ?? 'unknown', stale: hb?.metrics['stale'] === true,
        restarts5m: state.restarts.count(service, nowMs, 300_000), restarts10m: state.restarts.count(service, nowMs, 600_000),
        green: hb?.state === 'up' && !k1Down,
      };
    });
    const phoneDown = state.stateOf('monitor.heartbeat:phone') !== 'up';
    const ports = TCP_PORTS.map((p) => {
      const viaPhone = p.watchedBy === 'phone-heartbeat';
      const id = p.watchedBy === 'monitor' ? `monitor.tcp:${p.name}` : p.name === 'adb-server' ? 'phone.adb-server' : p.name === 'appium' ? 'phone.appium-server' : 'monitor.heartbeat:phone';
      const e = state.checks.get(id);
      const latency = e?.metrics['latencyMs'];
      return {
        name: p.name, owner: p.owner, hostPort: p.hostPort, watchedBy: p.watchedBy,
        state: p.watchedBy === 'self' ? 'up' as const : viaPhone && phoneDown ? 'unknown' as const : e?.state ?? 'unknown',
        latencyMs: typeof latency === 'number' ? Math.round(latency) : null,
        detail: viaPhone && phoneDown ? 'PHONE_SERVICE_DOWN' : e?.detail ?? null,
        checkedAt: e?.observedAtMs ? new Date(e.observedAtMs).toISOString() : null,
      };
    });
    const firstDue = state.startedAt.getTime() + MONITOR_WARMUP_MS;
    const probes = PROBE_KINDS.flatMap((kind) => (['transport', 'full'] as const).map((depth) => {
      const ev = state.evidence.get(kind, depth);
      const cadenceMs = this.d.cadenceOf(kind, depth);
      const last = [...state.runs.values()].filter((r) => r.run.kind === kind && r.run.depth === depth).sort((a, b) => b.run.startedAt.getTime() - a.run.startedAt.getTime())[0];
      const slot = state.slots.find((s) => s.kind === kind && s.depth === depth);
      const age = state.checks.get(`monitor.probe-evidence:${kind}-${depth}`)?.metrics['evidenceAgeMs'];
      return {
        kind, depth, configured: this.d.scenarios.has(kind) && ev.pausedReason !== 'NOT_CONFIGURED', cadenceMs, pausedReason: ev.pausedReason,
        state: state.stateOf(`monitor.probe:${kind}-${depth}`), lastRun: last ? toProbeRunView(last.run, last.steps) : null,
        lastSuccessAt: ev.lastSuccessAtMs === null ? null : new Date(ev.lastSuccessAtMs).toISOString(),
        evidenceAgeMs: typeof age === 'number' ? Math.max(0, Math.round(age)) : null,
        evidenceP2AfterMs: PROBE_EVIDENCE.p2AfterCadences * cadenceMs, evidenceP1AfterMs: PROBE_EVIDENCE.p1AfterCadences * cadenceMs,
        nextDueAt: slot === undefined || ev.pausedReason !== null ? null : new Date(nextDueAtMs(slot, cadenceMs, firstDue)).toISOString(),
        retryNo: slot?.retry?.nextNo ?? 0,
      };
    }));
    const c = state.control;
    const counts = state.dlq.counts();
    const snapshot: MonitorSnapshot = {
      bootId: state.bootId, seq: state.snapshotSeq++, at: now.toISOString(), startedAt: state.startedAt.toISOString(), warmingUp: warming,
      overall: worstTone(checks.map((x) => x.tone)), bus: { connected: this.d.busConnected() }, db: { up: state.dbUp() },
      control: {
        sendsHalted: c.read.sendsHalted ? (c.sendsHalted?.halted ?? null) : null, aiMode: c.read.aiMode ? (c.aiMode?.mode ?? null) : null,
        metaRiskAccepted: c.read.metaRiskAccepted ? c.metaRiskAccepted !== null : null,
        readAgeMs: c.confirmedMono === null ? null : Math.max(0, Math.round(nowMono - c.confirmedMono)),
      },
      services, checks, ports,
      incidents: state.incidents.unresolved().map((i) => toIncidentView(i, state.incidents.recoveriesOf(i.id))),
      probes, hops: state.hops.segments(),
      maintenance: currentWindows(state.maintenance, nowMs).map(toMaintenanceView),
      dlq: { unredriven: counts.unredriven, unredrivenP1: counts.unredrivenP1, recent: state.dlq.list({ service: null, includeRedriven: true, limit: 50 }).map(toDlqView) },
      probeEmailBudget: state.emailBudget,
    };
    state.lastSnapshot = snapshot;
    this.d.live.publish(snapshot);
    return snapshot;
  }
}
```

`v2/services/monitor/src/application/use-cases/get-snapshot.use-case.ts`:

```ts
import { ok, type Result } from '@jeeta/kernel';
import type { AppError, RpcResponse } from '@jeeta/contracts';
import type { MonitorState } from '../monitor-state';

/** v2.monitor.q.snapshot (contracts §6.6(c)): the snapshot the last tick built (D25); memory only. */
export class GetSnapshotUseCase {
  constructor(private readonly d: { state: MonitorState }) {}

  execute(): Result<RpcResponse<'v2.monitor.q.snapshot'>, AppError> {
    const s = this.d.state.lastSnapshot;
    // start() builds the first snapshot before the subjects are served, so this is a wiring defect (→ COMMON_INTERNAL)
    if (s === null) throw new Error('no snapshot yet: start() has not built the first one');
    return ok(s);
  }
}
```

`v2/services/monitor/src/application/use-cases/get-incidents.use-case.ts`:

```ts
import { ok, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import type { MonitorState } from '../monitor-state';
import type { MonitorHistoryStore } from '../ports/history-store.port';
import { toIncidentView } from '../views';

/** v2.monitor.q.incidents (contracts §6.6(c)): Postgres while it is up (an unresolved row is shown from memory, which is
 *  newer); without it the unresolved incidents in memory ("Without DB"). */
export class GetIncidentsUseCase {
  constructor(private readonly d: { state: MonitorState; history: MonitorHistoryStore; tenantId: string }) {}

  async execute(q: RpcRequest<'v2.monitor.q.incidents'>): Promise<Result<RpcResponse<'v2.monitor.q.incidents'>, AppError>> {
    const { state } = this.d;
    const view = (i: Parameters<typeof toIncidentView>[0]) => toIncidentView(i, state.incidents.recoveriesOf(i.id));
    if (state.dbUp()) {
      try {
        const page = await this.d.history.listIncidents({ tenantId: this.d.tenantId, state: q.state, cursor: q.cursor, limit: q.limit });
        const live = new Map(state.incidents.unresolved().map((i) => [i.id, i]));
        return ok({ incidents: page.rows.map((r) => view(live.get(r.id) ?? r)), nextCursor: page.nextCursor });
      } catch { /* fall back to memory */ }
    }
    const rows = state.incidents.unresolved().filter((i) => q.state === null || i.state === q.state).slice(0, q.limit);
    return ok({ incidents: rows.map(view), nextCursor: null });
  }
}
```

`v2/services/monitor/src/application/use-cases/get-probe-runs.use-case.ts`:

```ts
import { ok, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import type { MonitorState } from '../monitor-state';
import type { MonitorHistoryStore } from '../ports/history-store.port';
import { toProbeRunView } from '../views';

/** v2.monitor.q.probe-runs (contracts §6.6(c)): Postgres while it is up; without it the runs of the last 15 min. */
export class GetProbeRunsUseCase {
  constructor(private readonly d: { state: MonitorState; history: MonitorHistoryStore; tenantId: string }) {}

  async execute(q: RpcRequest<'v2.monitor.q.probe-runs'>): Promise<Result<RpcResponse<'v2.monitor.q.probe-runs'>, AppError>> {
    const { state } = this.d;
    if (state.dbUp()) {
      try {
        const page = await this.d.history.listProbeRuns({ tenantId: this.d.tenantId, kind: q.kind, ids: q.ids, cursor: q.cursor, limit: q.limit });
        return ok({ runs: page.rows.map((r) => toProbeRunView(state.runs.get(r.id)?.run ?? r, state.runs.get(r.id)?.steps ?? r.steps)), nextCursor: page.nextCursor });
      } catch { /* fall back to memory */ }
    }
    const runs = [...state.runs.values()].filter((r) => (q.kind === null || r.run.kind === q.kind) && (q.ids === null || q.ids.includes(r.run.id)))
      .sort((a, b) => b.run.startedAt.getTime() - a.run.startedAt.getTime()).slice(0, q.limit);
    return ok({ runs: runs.map((r) => toProbeRunView(r.run, r.steps)), nextCursor: null });
  }
}
```

`v2/services/monitor/src/application/use-cases/get-timeline.use-case.ts`:

```ts
import { ok, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import type { MonitorState } from '../monitor-state';
import type { MonitorHistoryStore } from '../ports/history-store.port';

/** v2.monitor.q.timeline (contracts §6.6(c), §8.4): never an error — 'memory' (the 15-min hop window), else
 *  'probe-steps' for a probe run, else 'none' (D32). */
export class GetTimelineUseCase {
  constructor(private readonly d: { state: MonitorState; history: MonitorHistoryStore; tenantId: string }) {}

  async execute(q: RpcRequest<'v2.monitor.q.timeline'>): Promise<Result<RpcResponse<'v2.monitor.q.timeline'>, AppError>> {
    const hops = this.d.state.hops.timeline(q.correlationId);
    if (hops !== null) return ok({ correlationId: q.correlationId, source: 'memory', hops });
    if (this.d.state.dbUp()) {
      try {
        const [run] = (await this.d.history.listProbeRuns({ tenantId: this.d.tenantId, kind: null, ids: [q.correlationId], cursor: null, limit: 1 })).rows;
        if (run && run.steps.length > 0) {
          const start = run.steps[0]?.at.getTime() ?? 0;
          return ok({
            correlationId: q.correlationId, source: 'probe-steps',
            hops: run.steps.map((s, i) => ({
              hop: s.step, service: (s.step.split('.')[0] ?? 'monitor') as RpcResponse<'v2.monitor.q.timeline'>['hops'][number]['service'],
              at: s.at.toISOString(), turnId: null, sinceStartMs: Math.max(0, s.at.getTime() - start),
              sincePrevMs: i === 0 ? 0 : Math.max(0, s.at.getTime() - (run.steps[i - 1]?.at.getTime() ?? s.at.getTime())),
            })),
          });
        }
      } catch { /* none */ }
    }
    return ok({ correlationId: q.correlationId, source: 'none', hops: [] });
  }
}
```

`v2/services/monitor/src/application/use-cases/get-dlq.use-case.ts`:

```ts
import { ok, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import type { MonitorState } from '../monitor-state';
import { toDlqView } from '../views';

/** v2.monitor.q.dlq (contracts §6.6(c); D237): the dead-letter index in memory, with or without the database. */
export class GetDlqUseCase {
  constructor(private readonly d: { state: MonitorState }) {}

  execute(q: RpcRequest<'v2.monitor.q.dlq'>): Result<RpcResponse<'v2.monitor.q.dlq'>, AppError> {
    return ok({ records: this.d.state.dlq.list({ service: q.service, includeRedriven: q.includeRedriven, limit: q.limit }).map(toDlqView) });
  }
}
```

`v2/services/monitor/src/application/use-cases/get-alert-channels.use-case.ts`:

```ts
import { ok, type Result } from '@jeeta/kernel';
import { ALERT_CHANNEL_KINDS, type AppError, type ProbeDepth, type ProbeKind, type RpcResponse } from '@jeeta/contracts';
import type { MonitorState } from '../monitor-state';
import { toAlertChannelView } from '../views';

type ChannelsResponse = RpcResponse<'v2.monitor.q.alert-channels'>;

/** v2.monitor.q.alert-channels: the four rows (configured or not), the probe mailbox, the healthchecks.io settings. */
export class GetAlertChannelsUseCase {
  constructor(private readonly d: { state: MonitorState; cadenceOf: (k: ProbeKind, d: ProbeDepth) => number }) {}

  execute(): Result<ChannelsResponse, AppError> {
    const { state } = this.d;
    const transport = (kind: 'EMAIL' | 'WHATSAPP' | 'INSTAGRAM'): number => this.d.cadenceOf(kind, 'transport');
    const view: ChannelsResponse = {
      channels: ALERT_CHANNEL_KINDS.map((k) => toAlertChannelView(k, state.alertChannels.find((r) => r.kind === k))),
      probeMailbox: state.probeMailbox,
      deadmanSettings: [
        { check: 'ALIVE', periodSec: 60, graceSec: 60 },
        ...(['EMAIL', 'WHATSAPP', 'INSTAGRAM'] as const).map((check) => ({ check, periodSec: Math.round(transport(check) / 1000), graceSec: Math.round(transport(check) / 2000) })),
      ],
    };
    return ok(view);
  }
}
```

`v2/services/monitor/src/application/monitor-queries.ts`:

```ts
import type { ProbeDepth, ProbeKind } from '@jeeta/contracts';
import type { MonitorState } from './monitor-state';
import type { MonitorHistoryStore } from './ports/history-store.port';
import { GetAlertChannelsUseCase } from './use-cases/get-alert-channels.use-case';
import { GetDlqUseCase } from './use-cases/get-dlq.use-case';
import { GetIncidentsUseCase } from './use-cases/get-incidents.use-case';
import { GetProbeRunsUseCase } from './use-cases/get-probe-runs.use-case';
import { GetSnapshotUseCase } from './use-cases/get-snapshot.use-case';
import { GetTimelineUseCase } from './use-cases/get-timeline.use-case';

/**
 * The read side of contracts §6.6(c) — one query use case per file (contracts §9.3, D293) — built together, because
 * the bus handlers serve all six: memory first; Postgres for history when it is up ("Without DB" column: unresolved
 * incidents only, runs of the last 15 min, the dead-letter index, the timeline from the hop window).
 */
export interface MonitorQueries {
  snapshot: GetSnapshotUseCase;
  incidents: GetIncidentsUseCase;
  probeRuns: GetProbeRunsUseCase;
  timeline: GetTimelineUseCase;
  dlq: GetDlqUseCase;
  alertChannels: GetAlertChannelsUseCase;
}

export interface MonitorQueryDeps {
  state: MonitorState;
  history: MonitorHistoryStore;
  tenantId: string;
  cadenceOf: (k: ProbeKind, d: ProbeDepth) => number;
}

export function createMonitorQueries(d: MonitorQueryDeps): MonitorQueries {
  return {
    snapshot: new GetSnapshotUseCase(d), incidents: new GetIncidentsUseCase(d), probeRuns: new GetProbeRunsUseCase(d),
    timeline: new GetTimelineUseCase(d), dlq: new GetDlqUseCase(d), alertChannels: new GetAlertChannelsUseCase(d),
  };
}
```

`v2/services/monitor/src/application/use-cases/restore-state.use-case.ts`:

```ts
import { withTimeout, type Clock, type Sleeper } from '@jeeta/kernel';
import { PROBE_KINDS, type ServiceName } from '@jeeta/contracts';
import { RestartLog, WATCHED_SERVICES } from '../../domain/checks/heartbeats';
import { DlqIndex } from '../../domain/dlq/dlq-index';
import { ProbeEvidenceBook } from '../../domain/probes/probe-evidence';
import type { MonitorState } from '../monitor-state';
import type { MonitorConfigStore } from '../ports/config-store.port';
import type { MonitorHistoryStore } from '../ports/history-store.port';
import type { LocalStateFile, Spool, StartsFile } from '../ports/local-state.port';
import type { AlertChannelRecord, CheckStateRecord, IncidentRecord, MaintenanceRecord, ProbeEvidenceRecord } from '../ports/records';
import { fromCheckStateRecord, fromEvidenceRecord } from '../state-mapping';

const DB_LOAD_TIMEOUT_MS = 5_000;

export interface RestoreStateDeps {
  state: MonitorState; clock: Clock; sleeper: Sleeper; tenantId: string;
  history: MonitorHistoryStore; config: MonitorConfigStore; localState: LocalStateFile; starts: StartsFile;
  /** A non-empty spool means Postgres has not seen the newest history (it was down when the monitor stopped). */
  spool: Pick<Spool, 'sizeBytes'>;
  warn: (msg: string, fields?: Record<string, unknown>) => void;
}

/**
 * Spec §7.6 "Yeniden başlangıç": record this start first (starts.json), then load check_state, the unresolved
 * incidents, the probe evidence and the alert channels from Postgres — or, when it does not answer, from state.json.
 * The dead-letter index, the restart log and the Telegram offset always come from state.json (D237). Probe runs a
 * crashed process left RUNNING are aborted (03-A3). An incident already alerted is never alerted again (alertedAt).
 * When the spool still holds records, Postgres is behind state.json (an incident opened and alerted while it was down
 * is not in it yet): checks, unresolved incidents and probe evidence then come from state.json — the first flush
 * replays the spool before anything newer — while the alert channels and maintenance windows (written by commands
 * straight into Postgres) still come from the database. Replaying the spool here would hold back every alert for as
 * long as the replay takes.
 */
export class RestoreStateUseCase {
  constructor(private readonly d: RestoreStateDeps) {}

  async execute(): Promise<{ source: 'database' | 'file' | 'empty' }> {
    const { state, clock, tenantId } = this.d;
    const now = clock.wallNow();
    const nowMono = clock.monotonicMs();
    state.starts = await this.d.starts.recordStart(now);
    const loaded = await this.d.localState.load();
    if (!loaded.ok) this.d.warn('state.json unreadable: starting without it', { code: loaded.error.code });
    const file = loaded.ok ? loaded.value : null;

    const restarts: Record<string, number[]> = {};
    for (const [subject, times] of Object.entries(file?.restarts ?? {})) if (subject !== 'monitor') restarts[subject] = times.map((t) => t.getTime());
    restarts['monitor'] = state.starts.slice(1).map((t) => t.getTime());   // 03-A6: every start but the oldest is a restart
    state.restarts = new RestartLog(restarts);
    state.dlq = new DlqIndex(file?.deadLetters ?? []);
    state.dlq.prune(now.getTime());
    state.telegramOffset = file?.telegramUpdateOffset ?? null;

    let source: 'database' | 'file' | 'empty' = file ? 'file' : 'empty';
    let checks: CheckStateRecord[] = file?.checks ?? [];
    let incidents: IncidentRecord[] = file?.unresolvedIncidents ?? [];
    let evidence: ProbeEvidenceRecord[] = file?.probeEvidence ?? [];
    let channels: AlertChannelRecord[] = file?.alertChannels ?? [];
    let maintenance: MaintenanceRecord[] = [];
    try {
      const fromDb = await withTimeout(Promise.all([
        this.d.history.loadCheckStates(tenantId), this.d.history.loadUnresolvedIncidents(tenantId), this.d.history.probeEvidence(tenantId),
        this.d.config.alertChannels(tenantId), this.d.config.maintenance(tenantId, now), this.d.history.abortRunningProbeRuns(tenantId, now),
      ]), DB_LOAD_TIMEOUT_MS, { sleeper: this.d.sleeper, label: 'restore-state' });
      const dbBehind = file !== null && this.d.spool.sizeBytes() > 0;
      if (dbBehind) {
        this.d.warn('the spool holds history Postgres has not seen yet: checks and incidents come from state.json', { spoolBytes: this.d.spool.sizeBytes() });
      } else {
        [checks, incidents] = [fromDb[0], fromDb[1]];
        const pauseEnds = new Map((file?.probeEvidence ?? []).map((e) => [`${e.kind}-${e.depth}`, e.lastPauseEndedAt]));
        evidence = fromDb[2].map((e) => ({ ...e, lastPauseEndedAt: pauseEnds.get(`${e.kind}-${e.depth}`) ?? e.lastPauseEndedAt }));
        source = 'database';
      }
      [channels, maintenance] = [fromDb[3], fromDb[4]];
    } catch (e) {
      this.d.warn('database not available at start: restoring from state.json', { reason: e instanceof Error ? e.message : 'unknown' });
    }

    for (const r of checks) state.checks.set(r.checkId, fromCheckStateRecord(r, nowMono));
    for (const service of WATCHED_SERVICES) {
      const m = state.checks.get(`monitor.heartbeat:${service}`)?.metrics;
      if (m) state.beats.restore(service as ServiceName, { instance: typeof m['instance'] === 'string' ? m['instance'] : null, startedAt: typeof m['startedAt'] === 'string' ? m['startedAt'] : null });
    }
    state.incidents.load(incidents);
    state.evidence = new ProbeEvidenceBook(PROBE_KINDS, evidence.map(fromEvidenceRecord));
    state.slots = state.slots.map((s) => ({ ...s, lastFinishedAtMs: state.evidence.get(s.kind, s.depth).lastFinishedAtMs }));
    state.alertChannels = channels;
    state.maintenance = maintenance;
    return { source };
  }
}
```

`v2/services/monitor/src/application/use-cases/send-daily-digest.use-case.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import type { DigestCounts } from '../../domain/alerts/alert-text';
import { digestDue } from '../../domain/alerts/supervision-signals';
import type { MonitorState } from '../monitor-state';
import type { MonitorHistoryStore } from '../ports/history-store.port';

const DAY_MS = 86_400_000;

/** Ticker monitor.digest (60 s): the P3 daily digest once per local day at MONITOR_DIGEST_HOUR (spec §9.4). */
export class SendDailyDigestUseCase {
  constructor(private readonly d: { state: MonitorState; clock: Clock; history: MonitorHistoryStore; tenantId: string; timeZone: string; hour: number; send: (c: DigestCounts) => unknown }) {}

  async execute(): Promise<boolean> {
    const nowMs = this.d.clock.wallNow().getTime();
    const day = digestDue(nowMs, this.d.timeZone, this.d.hour, this.d.state.digestLastDay);
    if (day === null) return false;
    this.d.state.digestLastDay = day;
    const since = nowMs - DAY_MS;
    const opened = this.d.state.incidents.known().filter((i) => i.openedAt.getTime() >= since);
    let passed = 0;
    let failed = 0;
    try {
      if (this.d.state.dbUp()) {
        const runs = (await this.d.history.listProbeRuns({ tenantId: this.d.tenantId, kind: null, ids: null, cursor: null, limit: 200 })).rows.filter((r) => r.startedAt.getTime() >= since);
        passed = runs.filter((r) => r.state === 'PASSED').length;
        failed = runs.filter((r) => r.state === 'FAILED').length;
      }
    } catch { /* counts stay 0 */ }
    this.d.send({
      openedP1: opened.filter((i) => i.severity === 'P1').length, openedP2: opened.filter((i) => i.severity === 'P2').length,
      openedP3: opened.filter((i) => i.severity === 'P3').length, openNow: this.d.state.incidents.unresolved().length, probesPassed: passed, probesFailed: failed,
    });
    return true;
  }
}
```

`v2/services/monitor/src/application/use-cases/prune-history.use-case.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import { CONSUMED_EVENTS_RETENTION_MS, PROCESSED_COMMANDS_RETENTION_MS, AUDIT_LOG_RETENTION_MS, type AuditLog, type ConsumedEvents, type ProcessedCommands } from '@jeeta/persistence';
import type { MonitorState } from '../monitor-state';
import type { MonitorHistoryStore } from '../ports/history-store.port';

/** Ticker monitor.prune (hourly, only while monitor.db is up; spec §9.7, §11.3). Feeds monitor.retention. */
export class PruneHistoryUseCase {
  constructor(private readonly d: { state: MonitorState; clock: Clock; tenantId: string; history: MonitorHistoryStore; consumed: ConsumedEvents; processed: ProcessedCommands; audit: AuditLog }) {}

  async execute(): Promise<void> {
    if (!this.d.state.dbUp()) return;
    const now = this.d.clock.wallNow();
    await this.d.history.prune(this.d.tenantId, now);
    await this.d.consumed.prune(this.d.tenantId, new Date(now.getTime() - CONSUMED_EVENTS_RETENTION_MS));
    await this.d.processed.prune(this.d.tenantId, new Date(now.getTime() - PROCESSED_COMMANDS_RETENTION_MS));
    await this.d.audit.prune(this.d.tenantId, new Date(now.getTime() - AUDIT_LOG_RETENTION_MS));
    this.d.state.pruneLastOkMono = this.d.clock.monotonicMs();
  }
}
```

`v2/services/monitor/src/application/use-cases/flush-rollups.use-case.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import { minuteOf } from '../../domain/history/rollup';
import type { MonitorState } from '../monitor-state';
import type { HistoryRecord } from '../ports/records';

/** Ticker monitor.rollup (60 s): finished minutes into rollups_1m; none at disk ≥ 95 % (spec §9.7). */
export class FlushRollupsUseCase {
  constructor(private readonly d: { state: MonitorState; clock: Clock; writeBehind: { enqueue(r: ReadonlyArray<HistoryRecord>): void }; diskCritical: () => boolean }) {}

  execute(): number {
    const rows = this.d.state.rollups.drainBefore(minuteOf(this.d.clock.wallNow().getTime()));
    if (this.d.diskCritical()) return 0;
    this.d.writeBehind.enqueue(rows.map((row) => ({ k: 'rollup' as const, row })));
    return rows.length;
  }
}
```

`v2/services/monitor/src/application/use-cases/refresh-targets.use-case.ts`:

```ts
import type { MonitorState } from '../monitor-state';
import type { ProbeTargets } from '../ports/probe-targets.port';

/** Ticker monitor.targets (TARGETS_REFRESH_MS): the accounts the probes, the dependency links and the alert text need. */
export class RefreshTargetsUseCase {
  constructor(private readonly d: { state: MonitorState; targets: ProbeTargets }) {}

  async execute(): Promise<void> {
    const t = this.d.state.targets;
    const email = await this.d.targets.email();
    if (email.ok) t.email = email.value;
    for (const channel of ['WHATSAPP', 'INSTAGRAM'] as const) {
      const r = await this.d.targets.phone(channel);
      if (!r.ok) continue;
      t.phone[channel] = r.value;
      const b = r.value.business;
      if (b !== null) t.apps.set(b.appAccountId, { deviceId: b.deviceId, channel });
      if (r.value.probe !== null && b !== null) t.apps.set(r.value.probe.appAccountId, { deviceId: b.deviceId, channel });
    }
  }
}
```

`v2/services/monitor/src/application/use-cases/save-local-state.use-case.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import type { MonitorState } from '../monitor-state';
import type { LocalStateFile } from '../ports/local-state.port';
import { toLocalSnapshot } from '../state-mapping';

/** state.json from the in-memory model (the adapter coalesces to ≤ 1 write/s unless urgent; spec §7.6, D221). */
export class SaveLocalStateUseCase {
  constructor(private readonly d: { state: MonitorState; clock: Clock; file: LocalStateFile }) {}

  execute(urgent: boolean): Promise<void> {
    return this.d.file.save(toLocalSnapshot(this.d.state, this.d.clock.wallNow()), { urgent });
  }
}
```

`v2/services/monitor/src/application/use-cases/collect-hop.use-case.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import type { HopMark } from '@jeeta/contracts';
import type { MonitorState } from '../monitor-state';
import type { HistoryRecord } from '../ports/records';

/**
 * One `v2.sys.hop.<service>` mark (spec §6.3 "Hop işaretleri"): into the 15-minute hop index; a completed segment
 * feeds the rollups; a mark of a probe run becomes a probe_steps row of that run's current turn (spec §8.4 step 7).
 */
export class CollectHopUseCase {
  constructor(private readonly d: { state: MonitorState; clock: Clock; ids: { next(): string }; tenantId: string; writeBehind: { enqueue(r: ReadonlyArray<HistoryRecord>): void } }) {}

  execute(mark: HopMark): void {
    const { state } = this.d;
    for (const seg of state.hops.add(mark, this.d.clock.monotonicMs())) state.rollups.addDuration(`hop:${seg.segment}`, seg.ms, seg.atMs);
    if (mark.probeRunId === null) return;
    const run = state.runs.get(mark.probeRunId);
    if (!run || run.finishedMono !== null) return;
    const at = new Date(mark.at);
    const prev = run.steps[run.steps.length - 1];
    const step = {
      id: this.d.ids.next(), runId: run.run.id, turn: mark.probeTurn ?? 1, seq: run.steps.length + 1, step: mark.hop, state: 'OK' as const, at,
      durationMs: prev ? Math.max(0, at.getTime() - prev.at.getTime()) : null, detail: null,
    };
    run.steps.push(step);
    this.d.writeBehind.enqueue([{ k: 'probe-step', row: step }]);
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/application/use-cases/snapshot-and-restore.use-case.spec.ts`   Expected: PASS, 9 tests. Then the whole unit lane: `pnpm --filter @jeeta/monitor test`   Expected: every suite passes.

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/application/monitor-queries.ts services/monitor/src/application/use-cases
git commit -m "feat(v2-monitor): snapshot, queries without the database, restore from state.json, hop collection, housekeeping"
```


---

### Task 19: The Postgres adapters of the two store ports

Spec §11.1 ("Depo erişimi yalnız `adapters/outbound/` içindedir"; every query names the tenant), §13.1 (the same suite against Postgres), §13.2 rules 5 and 6; contracts §6.6(e), §3.4 (`txOf`), §6.6(b) "Spool rules" (upsert where the stored `updatedAt` / `finishedAt` is older, insert `ON CONFLICT DO NOTHING`, orphans), 03-A3. Raw SQL only; every parameter is sent as text with an explicit cast, and every row runs under its own `SAVEPOINT`. Measured on 2026-10-02 with Prisma 7.10.0 + `@prisma/adapter-pg` on PostgreSQL 16.15: a failed statement inside an interactive transaction can be rolled back to a savepoint and the transaction goes on; the SQLSTATE of a failed raw statement is at `meta.driverAdapterError.cause.code`; the suite below passed 16/16 (8 memory, 8 postgres).

**Files:**
- Create: `v2/services/monitor/src/adapters/outbound/persistence/history-store.pg.ts`, `v2/services/monitor/src/adapters/outbound/persistence/config-store.pg.ts`
- Test: `v2/services/monitor/test/contracts/monitor-store.pg.contract.spec.ts`

**Interfaces:**
- Consumes: `txOf<TTx>(handle: TxHandle): TTx`, `type PrismaLike`, `type SqlClient` from `@jeeta/persistence-pg` (plan 01b, `v2/libs/persistence-pg/src/index.ts`); `createPrismaClient(connectionString, { max, schema? })` (Task 2); `monitorStoreCases`, `memoryStores`, `STORE_TENANT`, `MonitorStores` (Task 13); `startPostgres`, `createTestSchema`, `requireDocker`, `describeRepositoryContract`, `type PgContainer` from `@jeeta/test-kit`.
- Produces: `class PgMonitorHistoryStore implements MonitorHistoryStore { constructor(db: PrismaLike, tenantId: string) }`, `sqlStateOf(e: unknown): string | null`; `class PgMonitorConfigStore implements MonitorConfigStore { constructor(db: PrismaLike) }`.

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/test/contracts/monitor-store.pg.contract.spec.ts`:

```ts
import { resolve } from 'node:path';
import type { TxHandle } from '@jeeta/persistence';
import { createTestSchema, describeRepositoryContract, requireDocker, startPostgres, type PgContainer } from '@jeeta/test-kit';
import { PgMonitorConfigStore } from '../../src/adapters/outbound/persistence/config-store.pg';
import { PgMonitorHistoryStore } from '../../src/adapters/outbound/persistence/history-store.pg';
import { createPrismaClient } from '../../src/adapters/outbound/persistence/prisma-client';
import { memoryStores, monitorStoreCases, STORE_TENANT, type MonitorStores } from './monitor-store.contract';

jest.setTimeout(120_000);
let pg: PgContainer | undefined;
afterAll(async () => { await pg?.stop(); });

describeRepositoryContract<MonitorStores>('monitor stores', {
  memory: () => Promise.resolve(memoryStores()),
  postgres: async () => {
    await requireDocker();
    pg ??= await startPostgres();                                   // one container per file, one schema per test (D82)
    const schema = await createTestSchema(pg, { service: 'monitor', serviceDir: resolve(__dirname, '../..') });
    const prisma = createPrismaClient(schema.runtimeUrl, { max: 2, schema: schema.schema });
    const subject: MonitorStores = {
      history: new PgMonitorHistoryStore(prisma, STORE_TENANT), config: new PgMonitorConfigStore(prisma),
      inTx: (fn) => prisma.$transaction((t) => fn(t as unknown as TxHandle)),
    };
    return { subject, dispose: async () => { await prisma.$disconnect(); await schema.drop(); } };
  },
}, monitorStoreCases);
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.contract.config.cjs --runInBand test/contracts/monitor-store.pg.contract.spec.ts`   Expected: FAIL with `Cannot find module '../../src/adapters/outbound/persistence/config-store.pg' from 'test/contracts/monitor-store.pg.contract.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/adapters/outbound/persistence/history-store.pg.ts`:

```ts
import type { PrismaLike, SqlClient } from '@jeeta/persistence-pg';
import type { ProbeKind } from '@jeeta/contracts';
import type { MonitorHistoryStore, WriteOutcome } from '../../../application/ports/history-store.port';
import type {
  CheckStateRecord, HistoryRecord, IncidentRecord, ProbeEvidenceRecord, ProbeRunRecord, ProbeStepRecord,
} from '../../../application/ports/records';

type Row = Record<string, unknown>;
const ORDER: Readonly<Record<HistoryRecord['k'], number>> = { 'check-state': 0, incident: 1, 'probe-run': 2, transition: 3, alert: 4, 'probe-step': 5, rollup: 6, audit: 7 };
const iso = (d: Date | null): string | null => (d === null ? null : d.toISOString());
const json = (v: unknown): string | null => (v === null || v === undefined ? null : JSON.stringify(v));
const date = (v: unknown): Date | null => (v === null || v === undefined ? null : v instanceof Date ? v : new Date(String(v)));
const num = (v: unknown): number | null => (v === null || v === undefined ? null : Number(v));
const obj = <T>(v: unknown): T => (typeof v === 'string' ? JSON.parse(v) : v) as T;
const DAY = 86_400_000;

/** SQLSTATE of a failed statement: Prisma 7 + adapter-pg puts it at meta.driverAdapterError.cause.code (measured
 *  2026-10-02), pg at .code. */
export function sqlStateOf(e: unknown): string | null {
  const err = e as { code?: unknown; meta?: { driverAdapterError?: { cause?: { code?: unknown } } } };
  const fromAdapter = err?.meta?.driverAdapterError?.cause?.code;
  if (typeof fromAdapter === 'string') return fromAdapter;
  return typeof err?.code === 'string' && /^[0-9A-Z]{5}$/.test(err.code) ? err.code : null;
}
/** Class 22 (data exception) and 23 (integrity constraint violation): the row is wrong, not the database. */
const isRowRefusal = (e: unknown): boolean => /^2[23]/.test(sqlStateOf(e) ?? '');

/**
 * MonitorHistoryStore over the monitor's own Prisma client, raw SQL only (contracts §6.6(e)). writeBatch is idempotent
 * (the spool replays through it): upserts keep the newest `updatedAt` / `finishedAt`, inserts are ON CONFLICT DO NOTHING,
 * and a row whose parent incident or run is missing is inserted with the reference null (or a step skipped) and counted.
 * Memory is the authority (spec §7.6): an unresolved incident resolves a stale unresolved twin of the same
 * (root, reason), a RUNNING probe run aborts a left-over RUNNING run of its kind, so the partial unique indexes never
 * block a batch. Each row runs under its own SAVEPOINT: a row the database refuses (SQLSTATE 22xxx / 23xxx) is left
 * out and counted, so one bad row can never wedge the spool; any other error rejects the batch (it is retried whole).
 * Parameters are passed as text with explicit casts, so the same statements run on Prisma's pg adapter and on `pg`.
 */
export class PgMonitorHistoryStore implements MonitorHistoryStore {
  constructor(private readonly db: PrismaLike, private readonly tenantId: string) {}

  async writeBatch(records: ReadonlyArray<HistoryRecord>): Promise<WriteOutcome> {
    const sorted = [...records].sort((a, b) => ORDER[a.k] - ORDER[b.k]);       // stable: file order inside a kind
    return this.db.$transaction(async (tx) => {
      let orphans = 0;
      let rejected = 0;
      for (const r of sorted) {
        await tx.$executeRawUnsafe('SAVEPOINT "monitor_row"');
        try {
          orphans += await this.write(tx, r);
        } catch (e) {
          if (!isRowRefusal(e)) throw e;
          await tx.$executeRawUnsafe('ROLLBACK TO SAVEPOINT "monitor_row"');
          rejected += 1;
        }
        await tx.$executeRawUnsafe('RELEASE SAVEPOINT "monitor_row"');
      }
      return { orphans, rejected };
    }, { timeout: 30_000 });
  }

  private async exists(tx: SqlClient, table: 'incidents' | 'probe_runs', id: string): Promise<boolean> {
    const rows = await tx.$queryRawUnsafe<Row[]>(`SELECT 1 FROM "${table}" WHERE "tenantId" = $1 AND "id" = $2`, this.tenantId, id);
    return rows.length > 0;
  }

  private async write(tx: SqlClient, r: HistoryRecord): Promise<number> {
    const t = this.tenantId;
    switch (r.k) {
      case 'check-state': {
        const c = r.row;
        await tx.$executeRawUnsafe(
          `INSERT INTO "check_state" ("tenantId","checkId","reporter","tier","state","since","observedAt","detail","metrics","ref","badStreak","goodStreak","updatedAt")
           VALUES ($1,$2,$3,$4,$5,$6::timestamptz,$7::timestamptz,$8,$9::jsonb,$10::jsonb,$11,$12,$13::timestamptz)
           ON CONFLICT ("tenantId","checkId") DO UPDATE SET "reporter"=EXCLUDED."reporter","tier"=EXCLUDED."tier","state"=EXCLUDED."state",
             "since"=EXCLUDED."since","observedAt"=EXCLUDED."observedAt","detail"=EXCLUDED."detail","metrics"=EXCLUDED."metrics","ref"=EXCLUDED."ref",
             "badStreak"=EXCLUDED."badStreak","goodStreak"=EXCLUDED."goodStreak","updatedAt"=EXCLUDED."updatedAt"
           WHERE "check_state"."updatedAt" <= EXCLUDED."updatedAt"`,
          t, c.checkId, c.reporter, c.tier, c.state, iso(c.since), iso(c.observedAt), c.detail, json(c.metrics) ?? '{}', json(c.ref), c.badStreak, c.goodStreak, iso(c.updatedAt));
        return 0;
      }
      case 'incident': {
        const i = r.row;
        if (i.state !== 'RESOLVED') {
          await tx.$executeRawUnsafe(
            `UPDATE "incidents" SET "state" = 'RESOLVED', "resolvedAt" = $5::timestamptz, "updatedAt" = $5::timestamptz
             WHERE "tenantId" = $1 AND "rootCheckId" = $2 AND "reasonCode" = $3 AND "id" <> $4 AND "state" IN ('OPEN', 'ACKED')`,
            t, i.rootCheckId, i.reasonCode, i.id, iso(i.openedAt));
        }
        await tx.$executeRawUnsafe(
          `INSERT INTO "incidents" ("id","tenantId","shortRef","rootCheckId","reasonCode","severity","state","memberCheckIds","cause","openedAt","alertedAt",
             "ackedAt","ackedBy","ackSource","ackNote","resolvedAt","escalationStep","lastNotifiedAt","reminderCount","updatedAt")
           VALUES ($1,$2,$3,$4,$5,$6,$7,ARRAY(SELECT jsonb_array_elements_text($8::jsonb)),$9::jsonb,$10::timestamptz,$11::timestamptz,$12::timestamptz,$13::jsonb,
             $14,$15,$16::timestamptz,$17,$18::timestamptz,$19,$20::timestamptz)
           ON CONFLICT ("id") DO UPDATE SET "severity"=EXCLUDED."severity","state"=EXCLUDED."state","memberCheckIds"=EXCLUDED."memberCheckIds",
             "alertedAt"=EXCLUDED."alertedAt","ackedAt"=EXCLUDED."ackedAt","ackedBy"=EXCLUDED."ackedBy","ackSource"=EXCLUDED."ackSource",
             "ackNote"=EXCLUDED."ackNote","resolvedAt"=EXCLUDED."resolvedAt","escalationStep"=EXCLUDED."escalationStep",
             "lastNotifiedAt"=EXCLUDED."lastNotifiedAt","reminderCount"=EXCLUDED."reminderCount","updatedAt"=EXCLUDED."updatedAt"
           WHERE "incidents"."updatedAt" <= EXCLUDED."updatedAt"`,
          i.id, t, i.shortRef, i.rootCheckId, i.reasonCode, i.severity, i.state, JSON.stringify(i.memberCheckIds), json(i.cause), iso(i.openedAt),
          iso(i.alertedAt), iso(i.ackedAt), json(i.ackedBy), i.ackSource, i.ackNote, iso(i.resolvedAt), i.escalationStep, iso(i.lastNotifiedAt),
          i.reminderCount, iso(i.updatedAt));
        return 0;
      }
      case 'probe-run': {
        const p = r.row;
        if (p.state === 'RUNNING') {
          await tx.$executeRawUnsafe(
            `UPDATE "probe_runs" SET "state" = 'ABORTED', "finishedAt" = $4::timestamptz
             WHERE "tenantId" = $1 AND "kind" = $2 AND "id" <> $3 AND "state" = 'RUNNING'`,
            t, p.kind, p.id, iso(p.startedAt));
        }
        await tx.$executeRawUnsafe(
          `INSERT INTO "probe_runs" ("id","tenantId","kind","depth","trigger","turns","state","failureClass","failureCode","failureTurn","retryOfRunId",
             "retryNo","requestedBy","startedAt","finishedAt","totalMs")
           VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13::jsonb,$14::timestamptz,$15::timestamptz,$16)
           ON CONFLICT ("id") DO UPDATE SET "state"=EXCLUDED."state","failureClass"=EXCLUDED."failureClass","failureCode"=EXCLUDED."failureCode",
             "failureTurn"=EXCLUDED."failureTurn","finishedAt"=EXCLUDED."finishedAt","totalMs"=EXCLUDED."totalMs"
           WHERE "probe_runs"."finishedAt" IS NULL`,
          p.id, t, p.kind, p.depth, p.trigger, p.turns, p.state, p.failureClass, p.failureCode, p.failureTurn, p.retryOfRunId, p.retryNo,
          JSON.stringify(p.requestedBy), iso(p.startedAt), iso(p.finishedAt), p.totalMs);
        return 0;
      }
      case 'transition': {
        const x = r.row;
        const orphan = x.incidentId !== null && !(await this.exists(tx, 'incidents', x.incidentId));
        await tx.$executeRawUnsafe(
          `INSERT INTO "check_transitions" ("id","tenantId","checkId","fromState","toState","at","detail","incidentId")
           VALUES ($1,$2,$3,$4,$5,$6::timestamptz,$7,$8) ON CONFLICT ("id") DO NOTHING`,
          x.id, t, x.checkId, x.fromState, x.toState, iso(x.at), x.detail, orphan ? null : x.incidentId);
        return orphan ? 1 : 0;
      }
      case 'alert': {
        const a = r.row;
        const orphan = a.incidentId !== null && !(await this.exists(tx, 'incidents', a.incidentId));
        await tx.$executeRawUnsafe(
          `INSERT INTO "alerts" ("id","tenantId","incidentId","conversationId","kind","channel","severity","status","suppressedReason","reasonCode",
             "providerMessageId","errorCode","durationMs","createdAt")
           VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14::timestamptz) ON CONFLICT ("id") DO NOTHING`,
          a.id, t, orphan ? null : a.incidentId, a.conversationId, a.kind, a.channel, a.severity, a.status, a.suppressedReason, a.reasonCode,
          a.providerMessageId, a.errorCode, a.durationMs, iso(a.createdAt));
        return orphan ? 1 : 0;
      }
      case 'probe-step': {
        const s = r.row;
        if (!(await this.exists(tx, 'probe_runs', s.runId))) return 1;
        await tx.$executeRawUnsafe(
          `INSERT INTO "probe_steps" ("id","tenantId","runId","turn","seq","step","state","at","durationMs","detail")
           VALUES ($1,$2,$3,$4,$5,$6,$7,$8::timestamptz,$9,$10) ON CONFLICT DO NOTHING`,
          s.id, t, s.runId, s.turn, s.seq, s.step, s.state, iso(s.at), s.durationMs, s.detail);
        return 0;
      }
      case 'rollup': {
        const u = r.row;
        await tx.$executeRawUnsafe(
          `INSERT INTO "rollups_1m" ("tenantId","seriesKey","minute","samples","upCount","downCount","unknownCount","minMs","maxMs","sumMs","p95Ms")
           VALUES ($1,$2,$3::timestamptz,$4,$5,$6,$7,$8,$9,$10::bigint,$11)
           ON CONFLICT ("tenantId","seriesKey","minute") DO UPDATE SET "samples"=EXCLUDED."samples","upCount"=EXCLUDED."upCount",
             "downCount"=EXCLUDED."downCount","unknownCount"=EXCLUDED."unknownCount","minMs"=EXCLUDED."minMs","maxMs"=EXCLUDED."maxMs",
             "sumMs"=EXCLUDED."sumMs","p95Ms"=EXCLUDED."p95Ms"`,
          t, u.seriesKey, iso(u.minute), u.samples, u.upCount, u.downCount, u.unknownCount, u.minMs, u.maxMs, u.sumMs === null ? null : String(u.sumMs), u.p95Ms);
        return 0;
      }
      case 'audit': {
        const a = r.row;
        await tx.$executeRawUnsafe(
          `INSERT INTO "audit_log" ("id","tenantId","at","actorKind","actorId","action","targetKind","targetId","correlationId","detail")
           VALUES ($1,$2,$3::timestamptz,$4,$5,$6,$7,$8,$9,$10::jsonb) ON CONFLICT ("id") DO NOTHING`,
          a.id, t, iso(a.at), a.actor.kind, a.actor.id, a.action, a.targetKind, a.targetId, a.correlationId, json(a.detail));
        return 0;
      }
    }
  }

  async loadCheckStates(tenantId: string): Promise<CheckStateRecord[]> {
    const rows = await this.db.$queryRawUnsafe<Row[]>(`SELECT * FROM "check_state" WHERE "tenantId" = $1`, tenantId);
    return rows.map((r) => ({
      checkId: String(r['checkId']), reporter: r['reporter'] as CheckStateRecord['reporter'], tier: r['tier'] as CheckStateRecord['tier'],
      state: r['state'] as CheckStateRecord['state'], since: date(r['since']) ?? new Date(0), observedAt: date(r['observedAt']),
      detail: (r['detail'] as string | null) ?? null, metrics: obj(r['metrics']), ref: r['ref'] === null ? null : obj(r['ref']),
      badStreak: Number(r['badStreak']), goodStreak: Number(r['goodStreak']), updatedAt: date(r['updatedAt']) ?? new Date(0),
    }));
  }

  private incident(r: Row): IncidentRecord {
    return {
      id: String(r['id']), shortRef: String(r['shortRef']), rootCheckId: String(r['rootCheckId']), reasonCode: r['reasonCode'] as IncidentRecord['reasonCode'],
      severity: r['severity'] as IncidentRecord['severity'], state: r['state'] as IncidentRecord['state'], memberCheckIds: (r['memberCheckIds'] as string[] | null) ?? [],
      cause: r['cause'] === null ? null : obj(r['cause']), openedAt: date(r['openedAt']) ?? new Date(0), alertedAt: date(r['alertedAt']),
      ackedAt: date(r['ackedAt']), ackedBy: r['ackedBy'] === null ? null : obj(r['ackedBy']), ackSource: (r['ackSource'] as IncidentRecord['ackSource']) ?? null,
      ackNote: (r['ackNote'] as string | null) ?? null, resolvedAt: date(r['resolvedAt']), escalationStep: Number(r['escalationStep']),
      lastNotifiedAt: date(r['lastNotifiedAt']), reminderCount: Number(r['reminderCount']), updatedAt: date(r['updatedAt']) ?? new Date(0),
    };
  }

  async loadUnresolvedIncidents(tenantId: string): Promise<IncidentRecord[]> {
    const rows = await this.db.$queryRawUnsafe<Row[]>(`SELECT * FROM "incidents" WHERE "tenantId" = $1 AND "state" IN ('OPEN','ACKED') ORDER BY "openedAt"`, tenantId);
    return rows.map((r) => this.incident(r));
  }

  async listIncidents(q: { tenantId: string; state: IncidentRecord['state'] | null; cursor: string | null; limit: number }): Promise<{ rows: IncidentRecord[]; nextCursor: string | null }> {
    const rows = await this.db.$queryRawUnsafe<Row[]>(
      `SELECT * FROM "incidents" WHERE "tenantId" = $1 AND ($2::text IS NULL OR "state" = $2)
         AND ($3::text IS NULL OR ("openedAt", "id") < (SELECT "openedAt", "id" FROM "incidents" WHERE "tenantId" = $1 AND "id" = $3))
       ORDER BY "openedAt" DESC, "id" DESC LIMIT $4`,
      q.tenantId, q.state, q.cursor, q.limit + 1);
    const page = rows.slice(0, q.limit).map((r) => this.incident(r));
    return { rows: page, nextCursor: rows.length > q.limit ? page[page.length - 1]?.id ?? null : null };
  }

  async listProbeRuns(q: { tenantId: string; kind: ProbeKind | null; ids: string[] | null; cursor: string | null; limit: number }): Promise<{ rows: Array<ProbeRunRecord & { steps: ProbeStepRecord[] }>; nextCursor: string | null }> {
    const rows = await this.db.$queryRawUnsafe<Row[]>(
      `SELECT * FROM "probe_runs" WHERE "tenantId" = $1 AND ($2::text IS NULL OR "kind" = $2)
         AND ($3::jsonb IS NULL OR "id" IN (SELECT jsonb_array_elements_text($3::jsonb)))
         AND ($4::text IS NULL OR ("startedAt", "id") < (SELECT "startedAt", "id" FROM "probe_runs" WHERE "tenantId" = $1 AND "id" = $4))
       ORDER BY "startedAt" DESC, "id" DESC LIMIT $5`,
      q.tenantId, q.kind, q.ids === null ? null : JSON.stringify(q.ids), q.cursor, q.limit + 1);
    const page = rows.slice(0, q.limit);
    const ids = page.map((r) => String(r['id']));
    const steps = ids.length === 0 ? [] : await this.db.$queryRawUnsafe<Row[]>(
      `SELECT * FROM "probe_steps" WHERE "tenantId" = $1 AND "runId" IN (SELECT jsonb_array_elements_text($2::jsonb)) ORDER BY "runId", "seq"`,
      q.tenantId, JSON.stringify(ids));
    const out = page.map((r) => ({
      id: String(r['id']), kind: r['kind'] as ProbeRunRecord['kind'], depth: r['depth'] as ProbeRunRecord['depth'], trigger: r['trigger'] as ProbeRunRecord['trigger'],
      turns: Number(r['turns']), state: r['state'] as ProbeRunRecord['state'], failureClass: (r['failureClass'] as ProbeRunRecord['failureClass']) ?? null,
      failureCode: (r['failureCode'] as ProbeRunRecord['failureCode']) ?? null, failureTurn: num(r['failureTurn']), retryOfRunId: (r['retryOfRunId'] as string | null) ?? null,
      retryNo: Number(r['retryNo']), requestedBy: obj<ProbeRunRecord['requestedBy']>(r['requestedBy']), startedAt: date(r['startedAt']) ?? new Date(0),
      finishedAt: date(r['finishedAt']), totalMs: num(r['totalMs']),
      steps: steps.filter((s) => s['runId'] === r['id']).map((s) => ({
        id: String(s['id']), runId: String(s['runId']), turn: Number(s['turn']), seq: Number(s['seq']), step: s['step'] as ProbeStepRecord['step'],
        state: s['state'] as ProbeStepRecord['state'], at: date(s['at']) ?? new Date(0), durationMs: num(s['durationMs']), detail: (s['detail'] as string | null) ?? null,
      })),
    }));
    return { rows: out, nextCursor: rows.length > q.limit ? out[out.length - 1]?.id ?? null : null };
  }

  async probeEvidence(tenantId: string): Promise<ProbeEvidenceRecord[]> {
    const rows = await this.db.$queryRawUnsafe<Row[]>(
      `WITH f AS (SELECT "kind", "depth", "state", "failureClass", "finishedAt" FROM "probe_runs"
                  WHERE "tenantId" = $1 AND "finishedAt" IS NOT NULL AND "state" IN ('PASSED', 'FAILED')),
            s AS (SELECT "kind", "depth", max("finishedAt") AS "ok" FROM f WHERE "state" = 'PASSED' GROUP BY "kind", "depth"),
            l AS (SELECT DISTINCT ON ("kind", "depth") "kind", "depth", "finishedAt", "state", "failureClass" FROM f ORDER BY "kind", "depth", "finishedAt" DESC)
       SELECT l."kind", l."depth", s."ok" AS "lastSuccessAt", l."finishedAt" AS "lastFinishedAt",
              CASE WHEN l."state" = 'PASSED' THEN NULL ELSE l."failureClass" END AS "lastClass",
              (SELECT count(*) FROM f WHERE f."kind" = l."kind" AND f."depth" = l."depth" AND f."state" = 'FAILED' AND (s."ok" IS NULL OR f."finishedAt" > s."ok"))::int AS "failedSinceSuccess",
              (SELECT count(*) FROM f WHERE f."kind" = l."kind" AND f."depth" = l."depth" AND f."state" = 'FAILED' AND f."failureClass" = 'PROBE_SIDE' AND (s."ok" IS NULL OR f."finishedAt" > s."ok"))::int AS "probeSideSinceSuccess"
       FROM l LEFT JOIN s ON s."kind" = l."kind" AND s."depth" = l."depth"`,
      tenantId);
    return rows.map((r) => ({
      kind: r['kind'] as ProbeEvidenceRecord['kind'], depth: r['depth'] as ProbeEvidenceRecord['depth'], lastSuccessAt: date(r['lastSuccessAt']),
      lastFinishedAt: date(r['lastFinishedAt']), lastClass: (r['lastClass'] as ProbeEvidenceRecord['lastClass']) ?? null,
      failedSinceSuccess: Number(r['failedSinceSuccess']), probeSideSinceSuccess: Number(r['probeSideSinceSuccess']), lastPauseEndedAt: null,
    }));
  }

  async emailProbeTurnsSince(tenantId: string, since: Date): Promise<number> {
    const rows = await this.db.$queryRawUnsafe<Row[]>(
      `SELECT coalesce(sum("turns"), 0)::int AS "n" FROM "probe_runs" WHERE "tenantId" = $1 AND "kind" = 'EMAIL' AND "startedAt" >= $2::timestamptz`, tenantId, since.toISOString());
    return Number(rows[0]?.['n'] ?? 0);
  }

  async prune(tenantId: string, now: Date): Promise<{ transitions: number; rollups: number; probeRuns: number; alerts: number }> {
    const before = (days: number): string => new Date(now.getTime() - days * DAY).toISOString();
    const transitions = await this.db.$executeRawUnsafe(`DELETE FROM "check_transitions" WHERE "tenantId" = $1 AND "at" < $2::timestamptz`, tenantId, before(90));
    const rollups = await this.db.$executeRawUnsafe(`DELETE FROM "rollups_1m" WHERE "tenantId" = $1 AND "minute" < $2::timestamptz`, tenantId, before(90));
    const probeRuns = await this.db.$executeRawUnsafe(`DELETE FROM "probe_runs" WHERE "tenantId" = $1 AND "startedAt" < $2::timestamptz`, tenantId, before(30));
    const alerts = await this.db.$executeRawUnsafe(`DELETE FROM "alerts" WHERE "tenantId" = $1 AND "createdAt" < $2::timestamptz`, tenantId, before(90));
    return { transitions, rollups, probeRuns, alerts };
  }

  abortRunningProbeRuns(tenantId: string, at: Date): Promise<number> {
    return this.db.$executeRawUnsafe(`UPDATE "probe_runs" SET "state" = 'ABORTED', "finishedAt" = $2::timestamptz WHERE "tenantId" = $1 AND "state" = 'RUNNING'`, tenantId, at.toISOString());
  }
}
```

`v2/services/monitor/src/adapters/outbound/persistence/config-store.pg.ts`:

```ts
import { txOf, type PrismaLike, type SqlClient } from '@jeeta/persistence-pg';
import type { TxHandle } from '@jeeta/persistence';
import type { MonitorConfigStore } from '../../../application/ports/config-store.port';
import type { AlertChannelRecord, MaintenanceRecord, ProbeSecretRecord } from '../../../application/ports/records';

type Row = Record<string, unknown>;
const iso = (d: Date | null): string | null => (d === null ? null : d.toISOString());
const date = (v: unknown): Date | null => (v === null || v === undefined ? null : v instanceof Date ? v : new Date(String(v)));
const obj = <T>(v: unknown): T => (typeof v === 'string' ? JSON.parse(v) : v) as T;

/** MonitorConfigStore (maintenance_windows, alert_channels, probe_secrets) over raw SQL; commands write inside the UoW tx. */
export class PgMonitorConfigStore implements MonitorConfigStore {
  constructor(private readonly db: PrismaLike) {}

  async maintenance(tenantId: string, at: Date): Promise<MaintenanceRecord[]> {
    const rows = await this.db.$queryRawUnsafe<Row[]>(
      `SELECT * FROM "maintenance_windows" WHERE "tenantId" = $1 AND "cancelledAt" IS NULL AND "endsAt" > $2::timestamptz ORDER BY "startsAt"`, tenantId, at.toISOString());
    return rows.map((r) => ({
      id: String(r['id']), checkIds: (r['checkIds'] as string[] | null) ?? [], startsAt: date(r['startsAt']) ?? new Date(0), endsAt: date(r['endsAt']) ?? new Date(0),
      reason: String(r['reason']), createdBy: obj(r['createdBy']), cancelledAt: date(r['cancelledAt']), createdAt: date(r['createdAt']) ?? new Date(0),
    }));
  }

  async createMaintenance(tx: TxHandle, tenantId: string, w: MaintenanceRecord): Promise<void> {
    await txOf<SqlClient>(tx).$executeRawUnsafe(
      `INSERT INTO "maintenance_windows" ("id","tenantId","checkIds","startsAt","endsAt","reason","createdBy","cancelledAt","createdAt")
       VALUES ($1,$2,ARRAY(SELECT jsonb_array_elements_text($3::jsonb)),$4::timestamptz,$5::timestamptz,$6,$7::jsonb,$8::timestamptz,$9::timestamptz)`,
      w.id, tenantId, JSON.stringify(w.checkIds), iso(w.startsAt), iso(w.endsAt), w.reason, JSON.stringify(w.createdBy), iso(w.cancelledAt), iso(w.createdAt));
  }

  async cancelMaintenance(tx: TxHandle, tenantId: string, id: string, at: Date): Promise<boolean> {
    const n = await txOf<SqlClient>(tx).$executeRawUnsafe(
      `UPDATE "maintenance_windows" SET "cancelledAt" = $3::timestamptz WHERE "tenantId" = $1 AND "id" = $2 AND "cancelledAt" IS NULL`, tenantId, id, at.toISOString());
    return n > 0;
  }

  private channel(r: Row): AlertChannelRecord {
    return {
      id: String(r['id']), kind: r['kind'] as AlertChannelRecord['kind'], enabled: Boolean(r['enabled']), sealed: String(r['sealed']), masked: String(r['masked']),
      verifiedAt: date(r['verifiedAt']), lastOkAt: date(r['lastOkAt']), lastCheckedAt: date(r['lastCheckedAt']), lastErrorCode: (r['lastErrorCode'] as string | null) ?? null,
      updatedBy: obj(r['updatedBy']), updatedAt: date(r['updatedAt']) ?? new Date(0),
    };
  }

  async alertChannels(tenantId: string): Promise<AlertChannelRecord[]> {
    const rows = await this.db.$queryRawUnsafe<Row[]>(`SELECT * FROM "alert_channels" WHERE "tenantId" = $1`, tenantId);
    return rows.map((r) => this.channel(r));
  }

  async putAlertChannel(tx: TxHandle, tenantId: string, c: AlertChannelRecord): Promise<void> {
    await txOf<SqlClient>(tx).$executeRawUnsafe(
      `INSERT INTO "alert_channels" ("id","tenantId","kind","enabled","sealed","masked","verifiedAt","lastOkAt","lastCheckedAt","lastErrorCode","updatedBy","updatedAt")
       VALUES ($1,$2,$3,$4,$5,$6,$7::timestamptz,$8::timestamptz,$9::timestamptz,$10,$11::jsonb,$12::timestamptz)
       ON CONFLICT ("tenantId","kind") DO UPDATE SET "enabled"=EXCLUDED."enabled","sealed"=EXCLUDED."sealed","masked"=EXCLUDED."masked",
         "verifiedAt"=EXCLUDED."verifiedAt","lastOkAt"=EXCLUDED."lastOkAt","lastCheckedAt"=EXCLUDED."lastCheckedAt","lastErrorCode"=EXCLUDED."lastErrorCode",
         "updatedBy"=EXCLUDED."updatedBy","updatedAt"=EXCLUDED."updatedAt"`,
      c.id, tenantId, c.kind, c.enabled, c.sealed, c.masked, iso(c.verifiedAt), iso(c.lastOkAt), iso(c.lastCheckedAt), c.lastErrorCode, JSON.stringify(c.updatedBy), iso(c.updatedAt));
  }

  async markAlertChannelChecked(tenantId: string, kind: AlertChannelRecord['kind'], at: Date, ok: boolean, errorCode: string | null): Promise<void> {
    await this.db.$executeRawUnsafe(
      `UPDATE "alert_channels" SET "lastCheckedAt" = $3::timestamptz, "lastOkAt" = CASE WHEN $4::boolean THEN $3::timestamptz ELSE "lastOkAt" END,
         "lastErrorCode" = CASE WHEN $4::boolean THEN NULL ELSE $5 END WHERE "tenantId" = $1 AND "kind" = $2`,
      tenantId, kind, at.toISOString(), ok, errorCode);
  }

  async probeSecret(tenantId: string, kind: ProbeSecretRecord['kind']): Promise<ProbeSecretRecord | null> {
    const [r] = await this.db.$queryRawUnsafe<Row[]>(`SELECT * FROM "probe_secrets" WHERE "tenantId" = $1 AND "kind" = $2`, tenantId, kind);
    if (!r) return null;
    return {
      id: String(r['id']), kind: r['kind'] as ProbeSecretRecord['kind'], sealed: String(r['sealed']), masked: String(r['masked']), verifiedAt: date(r['verifiedAt']),
      lastErrorCode: (r['lastErrorCode'] as string | null) ?? null, deliveredToMailAt: date(r['deliveredToMailAt']), updatedBy: obj(r['updatedBy']),
      updatedAt: date(r['updatedAt']) ?? new Date(0),
    };
  }

  async putProbeSecret(tx: TxHandle | null, tenantId: string, s: ProbeSecretRecord): Promise<void> {
    const db: SqlClient = tx === null ? this.db : txOf<SqlClient>(tx);
    await db.$executeRawUnsafe(
      `INSERT INTO "probe_secrets" ("id","tenantId","kind","sealed","masked","verifiedAt","lastErrorCode","deliveredToMailAt","updatedBy","updatedAt")
       VALUES ($1,$2,$3,$4,$5,$6::timestamptz,$7,$8::timestamptz,$9::jsonb,$10::timestamptz)
       ON CONFLICT ("tenantId","kind") DO UPDATE SET "sealed"=EXCLUDED."sealed","masked"=EXCLUDED."masked","verifiedAt"=EXCLUDED."verifiedAt",
         "lastErrorCode"=EXCLUDED."lastErrorCode","deliveredToMailAt"=EXCLUDED."deliveredToMailAt","updatedBy"=EXCLUDED."updatedBy","updatedAt"=EXCLUDED."updatedAt"`,
      s.id, tenantId, s.kind, s.sealed, s.masked, iso(s.verifiedAt), s.lastErrorCode, iso(s.deliveredToMailAt), JSON.stringify(s.updatedBy), iso(s.updatedAt));
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.contract.config.cjs --runInBand test/contracts/monitor-store.pg.contract.spec.ts`   Expected: PASS, 16 tests (`monitor stores [memory]` 8, `monitor stores [postgres]` 8). Then `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs test/arch` stays green (rule 6 now scans these statements: each names `"tenantId"`).

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/adapters/outbound/persistence services/monitor/test/contracts/monitor-store.pg.contract.spec.ts
git commit -m "feat(v2-monitor): Postgres adapters of the history and config stores, one bad row never wedges the spool"
```
