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

### Task 20: The local files — `state.json`, `starts.json`, `spool.ndjson`

Spec §7.6 ("Bellekte önce": the spool while Postgres is down; "Yeniden başlangıç": `starts.json` first, then `state.json`), §9.7 (disk ≥ 95 % stops spool appends); contracts §6.6(b) "Local files" (the schemas verbatim; atomic replace ≤ 1/s and at once on changes; the spool's capacity, compaction, replay in file order, re-validation, truncation), D221, D237, 03-A3. The files live on the host bind mount `MONITOR_STATE_DIR` (0700 directory, 0600 files: `state.json` holds the sealed channel rows).

**Files:**
- Create: `v2/services/monitor/src/adapters/outbound/fs/local-files.schema.ts` (the contracts §6.6(b) block whose first line is `// v2/services/monitor/src/adapters/outbound/fs/local-files.schema.ts`, verbatim)
- Create: `v2/services/monitor/src/adapters/outbound/fs/atomic-file.ts`, `file-rows.ts`, `local-state.file.ts`, `starts.file.ts`, `spool.file.ts`
- Test: `v2/services/monitor/src/adapters/outbound/fs/fs-adapters.spec.ts`

**Interfaces:**
- Consumes: `LocalStateFile`, `StartsFile`, `Spool`, `WriteOutcome`, the records (Task 13); `SPOOL_MAX_BYTES`, `DLQ_INDEX_MAX`, `IsoTimeSchema`, `CheckIdSchema`, `ActorSchema`, `CauseRefSchema`, `MetricsSchema`, `ServiceNameSchema`, `CheckTierSchema`, `CheckStateSchema`, `SeveritySchema`, `IncidentReasonSchema`, `IncidentStateSchema`, `AckSourceSchema`, `AlertChannelKindSchema`, `AlertKindSchema`, `AlertDeliveryChannelSchema`, `AlertStatusSchema`, `AlertSuppressionReasonSchema`, `ProbeKindSchema`, `ProbeDepthSchema`, `ProbeTriggerSchema`, `ProbeRunStateSchema`, `ProbeFailureClassSchema`, `ProbeFailureCodeSchema`, `ProbeStepNameSchema`, `ProbeStepStateSchema`, `MonitorAuditActionSchema`, `DlqRecordSchema`, `DlqRedriveResponseSchema` from `@jeeta/contracts`; `domainError`, `ok`, `err`, `type Clock`, `FakeClock` from `@jeeta/kernel`.
- Produces: `MonitorLocalStateSchema`, `MonitorStartsFileSchema`, `SpoolLineSchema`, `SPOOL_KINDS` (`local-files.schema.ts`); `writeFileAtomic(path, data): Promise<void>`, `readFileIfExists(path): Promise<string | null>`; `SPOOL_ROW_SCHEMAS`, `encodeSpoolLine(r: HistoryRecord): string`, `decodeSpoolLine(line: string): HistoryRecord | null`, `fromStateFile(f): LocalStateSnapshot`, `toStateFileText(s): string`; `class FsLocalStateFile implements LocalStateFile { constructor(path: string, clock: Clock) }`; `class FsStartsFile implements StartsFile { constructor(path: string) }`; `class FsSpool implements Spool { static open(path: string, maxBytes?: number): Promise<FsSpool> }`.

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/adapters/outbound/fs/fs-adapters.spec.ts`:

```ts
import { mkdtemp, readFile, readdir, rm, stat, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { FakeClock } from '@jeeta/kernel';
import type { HistoryRecord, LocalStateSnapshot } from '../../../application/ports/records';
import { FsLocalStateFile } from './local-state.file';
import { FsSpool } from './spool.file';
import { FsStartsFile } from './starts.file';

const T0 = new Date('2026-10-02T00:00:00.000Z');
const at = (ms: number): Date => new Date(T0.getTime() + ms);
const id = (n: number): string => `0192d000-0000-7000-8000-${n.toString(16).padStart(12, '0')}`;
const SYS = { kind: 'system' as const, id: 'monitor:test' };
let dir: string;
beforeEach(async () => { dir = await mkdtemp(join(tmpdir(), 'monitor-fs-')); });
afterEach(async () => { await rm(dir, { recursive: true, force: true }); });

const snapshot = (): LocalStateSnapshot => ({
  writtenAt: at(5), bootId: id(1),
  checks: [{ checkId: 'monitor.nats', reporter: 'monitor', tier: 'K1', state: 'down', since: at(1), observedAt: at(2), detail: 'CONNECT_REFUSED', metrics: { latencyMs: null }, ref: null, badStreak: 5, goodStreak: 0, updatedAt: at(2) }],
  unresolvedIncidents: [{
    id: id(2), shortRef: '00000A', rootCheckId: 'monitor.nats', reasonCode: 'DOWN', severity: 'P1', state: 'OPEN', memberCheckIds: ['monitor.bus'], cause: null,
    openedAt: at(1), alertedAt: at(1), ackedAt: null, ackedBy: null, ackSource: null, ackNote: null, resolvedAt: null, escalationStep: 0, lastNotifiedAt: at(1), reminderCount: 0, updatedAt: at(1),
  }],
  alertChannels: [{ id: id(3), kind: 'TELEGRAM', enabled: true, sealed: 's1.abc', masked: 'bot …', verifiedAt: at(0), lastOkAt: null, lastCheckedAt: null, lastErrorCode: null, updatedBy: SYS, updatedAt: at(0) }],
  probeEvidence: [{ kind: 'EMAIL', depth: 'transport', lastSuccessAt: at(0), lastFinishedAt: at(0), lastClass: null, failedSinceSuccess: 0, probeSideSinceSuccess: 0, lastPauseEndedAt: null }],
  restarts: { mail: [at(3)] },
  telegramUpdateOffset: 41,
  deadLetters: [{ record: { source: 'runner', service: 'conversation', consumer: 'conversation--mail', stream: 'V2_MAIL', seq: 7, subject: 'v2.mail.evt.inbound-received.v1', errorCode: 'PERMANENT', detailCode: 'MAIL_PARSE_FAILED', deliveryCount: 5, failedAt: at(4).toISOString() }, redrive: null }],
});

describe('state.json (contracts §6.6(b))', () => {
  it('round-trips the snapshot with Dates, 0600, nothing left behind', async () => {
    const f = new FsLocalStateFile(join(dir, 'state.json'), new FakeClock());
    expect(await f.load()).toEqual({ ok: true, value: null });
    await f.save(snapshot(), { urgent: true });
    expect(await f.load()).toEqual({ ok: true, value: snapshot() });
    expect((await stat(join(dir, 'state.json'))).mode & 0o777).toBe(0o600);
    expect(await readdir(dir)).toEqual(['state.json']);
  });
  it('writes at most once a second unless urgent', async () => {
    const clock = new FakeClock();
    const f = new FsLocalStateFile(join(dir, 'state.json'), clock);
    await f.save(snapshot());
    await f.save({ ...snapshot(), telegramUpdateOffset: 42 });
    expect(await f.load()).toMatchObject({ value: { telegramUpdateOffset: 41 } });
    await f.save({ ...snapshot(), telegramUpdateOffset: 43 }, { urgent: true });
    expect(await f.load()).toMatchObject({ value: { telegramUpdateOffset: 43 } });
    await clock.advance(1_000);
    await f.save({ ...snapshot(), telegramUpdateOffset: 44 });
    expect(await f.load()).toMatchObject({ value: { telegramUpdateOffset: 44 } });
  });
  it('a corrupt or foreign file is an error, never a half-loaded state', async () => {
    await writeFile(join(dir, 'state.json'), '{"version":1');
    const f = new FsLocalStateFile(join(dir, 'state.json'), new FakeClock());
    expect(await f.load()).toMatchObject({ ok: false, error: { code: 'COMMON_INTERNAL', details: { errorCode: 'NOT_JSON' } } });
    await writeFile(join(dir, 'state.json'), JSON.stringify({ version: 2 }));
    expect(await f.load()).toMatchObject({ ok: false, error: { details: { errorCode: 'SCHEMA' } } });
  });
});

describe('starts.json', () => {
  it('appends, keeps the last 20, survives a corrupt file', async () => {
    const f = new FsStartsFile(join(dir, 'starts.json'));
    for (let i = 0; i < 22; i += 1) await f.recordStart(at(i));
    const last = await f.recordStart(at(22));
    expect(last).toHaveLength(20);
    expect(last.at(-1)).toEqual(at(22));
    await writeFile(join(dir, 'starts.json'), 'garbage');
    expect(await f.recordStart(at(30))).toEqual([at(30)]);
  });
});

describe('spool.ndjson (contracts §6.6(b) "Spool rules")', () => {
  const cs = (n: number, state: 'up' | 'down'): HistoryRecord => ({ k: 'check-state', row: { checkId: 'monitor.nats', reporter: 'monitor', tier: 'K1', state, since: at(n), observedAt: at(n), detail: null, metrics: {}, ref: null, badStreak: 0, goodStreak: 0, updatedAt: at(n) } });
  const rollup = (n: number): HistoryRecord => ({ k: 'rollup', row: { seriesKey: `s${n}`, minute: at(n * 60_000), samples: 60, upCount: 60, downCount: 0, unknownCount: 0, minMs: 1, maxMs: 2, sumMs: 90, p95Ms: 2 } });
  const tr = (n: number): HistoryRecord => ({ k: 'transition', row: { id: id(100 + n), checkId: 'monitor.nats', fromState: 'up', toState: 'down', at: at(n), detail: null, incidentId: null } });

  it('replays in file order with Dates restored, then truncates', async () => {
    const s = await FsSpool.open(join(dir, 'spool.ndjson'));
    expect(await s.append([cs(1, 'down'), tr(1), rollup(1)])).toEqual({ appended: 3, dropped: 0 });
    expect(s.sizeBytes()).toBeGreaterThan(0);
    const seen: HistoryRecord[] = [];
    const r = await s.drain(async (b) => { seen.push(...b); return { orphans: 0, rejected: 0 }; });
    expect(r).toEqual({ replayed: 3, orphans: 0, rejected: 0 });
    expect(seen).toEqual([cs(1, 'down'), tr(1), rollup(1)]);
    expect(s.sizeBytes()).toBe(0);
    expect(await readFile(join(dir, 'spool.ndjson'), 'utf8')).toBe('');
  });
  it('a failed replay keeps the file; an invalid line counts as rejected', async () => {
    const s = await FsSpool.open(join(dir, 'spool.ndjson'));
    await s.append([tr(1)]);
    await expect(s.drain(() => Promise.reject(new Error('database down')))).rejects.toThrow('database down');
    expect(s.sizeBytes()).toBeGreaterThan(0);
    await writeFile(join(dir, 'spool.ndjson'), `${await readFile(join(dir, 'spool.ndjson'), 'utf8')}{"v":1,"k":"alert","row":{}}\nnot json\n`);
    const reopened = await FsSpool.open(join(dir, 'spool.ndjson'));
    expect(await reopened.drain(() => Promise.resolve({ orphans: 0, rejected: 0 }))).toEqual({ replayed: 1, orphans: 0, rejected: 2 });
  });
  it('when full it compacts (newest per check / incident / run, no rollups), then drops what still does not fit', async () => {
    const one = Buffer.byteLength(`${JSON.stringify({ v: 1, k: 'check-state', row: cs(1, 'down').row })}\n`);
    const s = await FsSpool.open(join(dir, 'spool.ndjson'), one * 3 + 10);
    await s.append([cs(1, 'down'), cs(2, 'up'), rollup(1)]);
    const r = await s.append([cs(3, 'down'), tr(1), tr(2), tr(3)]);
    expect(r.appended + r.dropped).toBe(4);
    expect(r.dropped).toBeGreaterThan(0);
    const seen: HistoryRecord[] = [];
    await s.drain(async (b) => { seen.push(...b); return { orphans: 0, rejected: 0 }; });
    expect(seen.filter((x) => x.k === 'rollup')).toEqual([]);
    expect(seen.filter((x) => x.k === 'check-state').map((x) => x.row.since)).toEqual([at(2), at(3)]);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/adapters/outbound/fs/fs-adapters.spec.ts`   Expected: FAIL with `Cannot find module './local-state.file' from 'src/adapters/outbound/fs/fs-adapters.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/adapters/outbound/fs/local-files.schema.ts` (verbatim from contracts §6.6(b)):

```ts
// v2/services/monitor/src/adapters/outbound/fs/local-files.schema.ts
import { z } from 'zod';
import {
  ActorSchema, CauseRefSchema, CheckIdSchema, CheckStateSchema, CheckTierSchema, IsoTimeSchema, MetricsSchema, ServiceNameSchema,
  AckSourceSchema, AlertChannelKindSchema, IncidentReasonSchema, IncidentStateSchema, ProbeDepthSchema, ProbeFailureClassSchema,
  ProbeKindSchema, SeveritySchema, DlqRecordSchema, DlqRedriveResponseSchema, DLQ_INDEX_MAX,
} from '@jeeta/contracts';

/** Spool line kinds = the write-behind record kinds. */
export const SPOOL_KINDS = ['check-state', 'transition', 'incident', 'alert', 'probe-run', 'probe-step', 'rollup', 'audit'] as const;

/** Field for field the records of §(e) (`LocalStateSnapshot`), with every Date as an ISO string. */
export const CheckStateFileRowSchema = z.object({
  checkId: CheckIdSchema, reporter: ServiceNameSchema, tier: CheckTierSchema, state: CheckStateSchema,
  since: IsoTimeSchema, observedAt: IsoTimeSchema.nullable(), detail: z.string().max(500).nullable(),
  metrics: MetricsSchema, ref: CauseRefSchema.nullable(), badStreak: z.number().int().nonnegative(),
  goodStreak: z.number().int().nonnegative(), updatedAt: IsoTimeSchema,
});
export const IncidentFileRowSchema = z.object({
  id: z.uuidv7(), shortRef: z.string().regex(/^[0-9A-F]{6}$/), rootCheckId: CheckIdSchema, reasonCode: IncidentReasonSchema,
  severity: SeveritySchema, state: IncidentStateSchema, memberCheckIds: z.array(CheckIdSchema), cause: CauseRefSchema.nullable(),
  openedAt: IsoTimeSchema, alertedAt: IsoTimeSchema.nullable(), ackedAt: IsoTimeSchema.nullable(), ackedBy: ActorSchema.nullable(),
  ackSource: AckSourceSchema.nullable(), ackNote: z.string().max(500).nullable(), resolvedAt: IsoTimeSchema.nullable(),
  escalationStep: z.number().int().min(0).max(2), lastNotifiedAt: IsoTimeSchema.nullable(),
  reminderCount: z.number().int().nonnegative(), updatedAt: IsoTimeSchema,
});
/** The rows of alert_channels exactly as stored (sealed strings unchanged, same AAD): alerts work without a database. */
export const AlertChannelFileRowSchema = z.object({
  id: z.uuidv7(), kind: AlertChannelKindSchema, enabled: z.boolean(), sealed: z.string().startsWith('s1.'), masked: z.string(),
  verifiedAt: IsoTimeSchema.nullable(), lastOkAt: IsoTimeSchema.nullable(), lastCheckedAt: IsoTimeSchema.nullable(),
  lastErrorCode: z.string().nullable(), updatedBy: ActorSchema, updatedAt: IsoTimeSchema,
});
export const ProbeEvidenceFileRowSchema = z.object({
  kind: ProbeKindSchema, depth: ProbeDepthSchema, lastSuccessAt: IsoTimeSchema.nullable(), lastFinishedAt: IsoTimeSchema.nullable(),
  lastClass: ProbeFailureClassSchema.nullable(), failedSinceSuccess: z.number().int().nonnegative(),
  probeSideSinceSuccess: z.number().int().nonnegative(), lastPauseEndedAt: IsoTimeSchema.nullable(),
});
/** One dead-letter index entry (D237): the metadata-only DlqRecord exactly as received, and its last redrive. */
export const DeadLetterFileRowSchema = z.object({
  record: DlqRecordSchema,
  redrive: z.object({ at: IsoTimeSchema, outcome: DlqRedriveResponseSchema.shape.outcome }).nullable(),
});

/** state.json — rewritten atomically (write state.json.tmp, fsync, rename) at most once per second, and at once on
 *  every transition, incident change, alert-channel change and new dead letter. The monitor starts from it when the
 *  database is down, and always takes its dead-letter index from it (no stream is read by sequence, D237). */
export const MonitorLocalStateSchema = z.object({
  version: z.literal(1),
  writtenAt: IsoTimeSchema,
  bootId: z.uuidv7(),
  checks: z.array(CheckStateFileRowSchema),
  unresolvedIncidents: z.array(IncidentFileRowSchema),
  alertChannels: z.array(AlertChannelFileRowSchema),
  probeEvidence: z.array(ProbeEvidenceFileRowSchema),
  /** Restart log per subject (service name, 'adb', 'appium') — §(h) "Restart counting". Last 20 per subject. */
  restarts: z.record(z.string(), z.array(IsoTimeSchema).max(20)),
  telegramUpdateOffset: z.number().int().nullable(),
  /** Dead letters younger than 72 h (the V2_DLQ max_age), newest DLQ_INDEX_MAX kept (D237). */
  deadLetters: z.array(DeadLetterFileRowSchema).max(DLQ_INDEX_MAX),
});
export type MonitorLocalStateFile = z.output<typeof MonitorLocalStateSchema>;

/** starts.json — the monitor's own start times (spec §7.6 "Kendi başlangıç zamanlarını yerel bir dosyada tutar").
 *  Appended before anything else at start; last 20 kept. */
export const MonitorStartsFileSchema = z.object({ version: z.literal(1), starts: z.array(IsoTimeSchema).max(20) });

/** spool.ndjson — one line per write-behind record while Postgres is down. `row` is the `HistoryRecord.row` of §(e)
 *  with Dates as ISO strings (and `sumMs` as a number); the adapter re-validates each kind's row on replay. */
export const SpoolLineSchema = z.object({ v: z.literal(1), k: z.enum(SPOOL_KINDS), row: z.record(z.string(), z.unknown()) });
```


`v2/services/monitor/src/adapters/outbound/fs/atomic-file.ts`:

```ts
import { mkdir, open, readFile, rename } from 'node:fs/promises';
import { dirname } from 'node:path';

/** Write `<path>.tmp`, fsync it, rename over `path`, fsync the directory (contracts §6.6(b) "rewritten atomically").
 *  Files are 0600 in a 0700 directory: they hold sealed channel configuration (spec §10.2). */
export async function writeFileAtomic(path: string, data: string): Promise<void> {
  await mkdir(dirname(path), { recursive: true, mode: 0o700 });
  const tmp = `${path}.tmp`;
  const fh = await open(tmp, 'w', 0o600);
  try {
    await fh.writeFile(data, 'utf8');
    await fh.sync();
  } finally {
    await fh.close();
  }
  await rename(tmp, path);
  const dir = await open(dirname(path), 'r');
  try {
    await dir.sync();
  } finally {
    await dir.close();
  }
}

/** The file's text, or null when it does not exist; any other error is thrown. */
export async function readFileIfExists(path: string): Promise<string | null> {
  try {
    return await readFile(path, 'utf8');
  } catch (e) {
    if ((e as { code?: unknown }).code === 'ENOENT') return null;
    throw e;
  }
}
```

`v2/services/monitor/src/adapters/outbound/fs/file-rows.ts`:

```ts
// The one home of the Date ↔ ISO mapping of the monitor's local files (state.json, spool.ndjson): contracts §6.6(b)
// "Field for field the records of §(e), with every Date as an ISO string".
import { z } from 'zod';
import {
  ActorSchema, AlertDeliveryChannelSchema, AlertKindSchema, AlertStatusSchema, AlertSuppressionReasonSchema, CheckIdSchema,
  CheckStateSchema, IsoTimeSchema, MonitorAuditActionSchema, ProbeDepthSchema, ProbeFailureClassSchema, ProbeFailureCodeSchema,
  ProbeKindSchema, ProbeRunStateSchema, ProbeStepNameSchema, ProbeStepStateSchema, ProbeTriggerSchema, SeveritySchema,
} from '@jeeta/contracts';
import type { HistoryRecord, LocalStateSnapshot } from '../../../application/ports/records';
import {
  CheckStateFileRowSchema, IncidentFileRowSchema, SPOOL_KINDS, type MonitorLocalStateFile,
} from './local-files.schema';

const D = IsoTimeSchema.transform((s) => new Date(s));
const DN = IsoTimeSchema.nullable().transform((s) => (s === null ? null : new Date(s)));
const ID = z.uuidv7();
const INT = z.number().int().nonnegative();

/** Per spool kind: the row as written by JSON.stringify (Dates → ISO), parsed back to its §(e) record. */
export const SPOOL_ROW_SCHEMAS = {
  'check-state': CheckStateFileRowSchema.extend({ since: D, observedAt: DN, updatedAt: D }),
  transition: z.object({
    id: ID, checkId: CheckIdSchema, fromState: CheckStateSchema, toState: CheckStateSchema, at: D,
    detail: z.string().max(500).nullable(), incidentId: ID.nullable(),
  }),
  incident: IncidentFileRowSchema.extend({ openedAt: D, alertedAt: DN, ackedAt: DN, resolvedAt: DN, lastNotifiedAt: DN, updatedAt: D }),
  alert: z.object({
    id: ID, incidentId: ID.nullable(), conversationId: ID.nullable(), kind: AlertKindSchema, channel: AlertDeliveryChannelSchema,
    severity: SeveritySchema.nullable(), status: AlertStatusSchema, suppressedReason: AlertSuppressionReasonSchema.nullable(),
    reasonCode: z.string().min(1).max(80), providerMessageId: z.string().max(200).nullable(), errorCode: z.string().max(80).nullable(),
    durationMs: INT.nullable(), createdAt: D,
  }),
  'probe-run': z.object({
    id: ID, kind: ProbeKindSchema, depth: ProbeDepthSchema, trigger: ProbeTriggerSchema, turns: z.number().int().positive(),
    state: ProbeRunStateSchema, failureClass: ProbeFailureClassSchema.nullable(), failureCode: ProbeFailureCodeSchema.nullable(),
    failureTurn: z.number().int().positive().nullable(), retryOfRunId: ID.nullable(), retryNo: INT, requestedBy: ActorSchema,
    startedAt: D, finishedAt: DN, totalMs: INT.nullable(),
  }),
  'probe-step': z.object({
    id: ID, runId: ID, turn: z.number().int().positive(), seq: z.number().int().positive(), step: ProbeStepNameSchema,
    state: ProbeStepStateSchema, at: D, durationMs: INT.nullable(), detail: z.string().max(500).nullable(),
  }),
  rollup: z.object({
    seriesKey: z.string().min(1).max(200), minute: D, samples: INT, upCount: INT, downCount: INT, unknownCount: INT,
    minMs: z.number().nonnegative().nullable(), maxMs: z.number().nonnegative().nullable(), sumMs: z.number().nonnegative().nullable(),
    p95Ms: z.number().nonnegative().nullable(),
  }),
  audit: z.object({
    id: ID, at: D, actor: ActorSchema, action: MonitorAuditActionSchema, targetKind: z.string().min(1).max(64),
    targetId: z.string().max(200).nullable(), correlationId: z.string().max(200).nullable(),
    detail: z.record(z.string(), z.union([z.string(), z.number(), z.boolean(), z.null()])).nullable(),
  }),
} as const satisfies Record<(typeof SPOOL_KINDS)[number], z.ZodType>;

/** One spool line (contracts §6.6(b) SpoolLineSchema) for a record. */
export function encodeSpoolLine(r: HistoryRecord): string {
  return JSON.stringify({ v: 1, k: r.k, row: r.row });
}

/** A spool line back to its record; null when it is not valid JSON, not a SpoolLine or its row is invalid. */
export function decodeSpoolLine(line: string): HistoryRecord | null {
  let raw: unknown;
  try {
    raw = JSON.parse(line);
  } catch {
    return null;
  }
  const head = z.object({ v: z.literal(1), k: z.enum(SPOOL_KINDS), row: z.record(z.string(), z.unknown()) }).safeParse(raw);
  if (!head.success) return null;
  const row = SPOOL_ROW_SCHEMAS[head.data.k].safeParse(head.data.row);
  return row.success ? ({ k: head.data.k, row: row.data } as HistoryRecord) : null;
}

const date = (s: string): Date => new Date(s);
const dateN = (s: string | null): Date | null => (s === null ? null : new Date(s));

/** state.json content → the §(e) snapshot. */
export function fromStateFile(f: MonitorLocalStateFile): LocalStateSnapshot {
  return {
    writtenAt: date(f.writtenAt), bootId: f.bootId,
    checks: f.checks.map((c) => ({ ...c, since: date(c.since), observedAt: dateN(c.observedAt), updatedAt: date(c.updatedAt) })),
    unresolvedIncidents: f.unresolvedIncidents.map((i) => ({
      ...i, openedAt: date(i.openedAt), alertedAt: dateN(i.alertedAt), ackedAt: dateN(i.ackedAt), resolvedAt: dateN(i.resolvedAt),
      lastNotifiedAt: dateN(i.lastNotifiedAt), updatedAt: date(i.updatedAt),
    })),
    alertChannels: f.alertChannels.map((c) => ({
      ...c, verifiedAt: dateN(c.verifiedAt), lastOkAt: dateN(c.lastOkAt), lastCheckedAt: dateN(c.lastCheckedAt), updatedAt: date(c.updatedAt),
    })),
    probeEvidence: f.probeEvidence.map((e) => ({
      ...e, lastSuccessAt: dateN(e.lastSuccessAt), lastFinishedAt: dateN(e.lastFinishedAt), lastPauseEndedAt: dateN(e.lastPauseEndedAt),
    })),
    restarts: Object.fromEntries(Object.entries(f.restarts).map(([k, v]) => [k, v.map(date)])),
    telegramUpdateOffset: f.telegramUpdateOffset,
    deadLetters: f.deadLetters.map((d) => ({ record: d.record, redrive: d.redrive === null ? null : { at: date(d.redrive.at), outcome: d.redrive.outcome } })),
  };
}

/** The §(e) snapshot → state.json text (Dates become ISO through Date.prototype.toJSON). */
export function toStateFileText(s: LocalStateSnapshot): string {
  return JSON.stringify({ version: 1, ...s });
}
```

`v2/services/monitor/src/adapters/outbound/fs/local-state.file.ts`:

```ts
import { domainError, err, ok, type Clock, type Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import type { LocalStateFile } from '../../../application/ports/local-state.port';
import type { LocalStateSnapshot } from '../../../application/ports/records';
import { readFileIfExists, writeFileAtomic } from './atomic-file';
import { fromStateFile, toStateFileText } from './file-rows';
import { MonitorLocalStateSchema } from './local-files.schema';

const MIN_GAP_MS = 1_000;

/** state.json (contracts §6.6(b)): atomic replace, at most one write per second unless `urgent`; one write at a time,
 *  the newest snapshot wins while one is in flight. */
export class FsLocalStateFile implements LocalStateFile {
  private lastWriteMono: number | null = null;
  private inFlight: Promise<void> | null = null;
  private next: LocalStateSnapshot | null = null;

  constructor(private readonly path: string, private readonly clock: Clock) {}

  async load(): Promise<Result<LocalStateSnapshot | null, AppError>> {
    let text: string | null;
    try {
      text = await readFileIfExists(this.path);
    } catch (e) {
      return err(domainError('COMMON_INTERNAL', 'state.json is unreadable', { details: { errorCode: String((e as { code?: unknown }).code ?? 'IO') } }));
    }
    if (text === null) return ok(null);
    let json: unknown;
    try {
      json = JSON.parse(text);
    } catch {
      return err(domainError('COMMON_INTERNAL', 'state.json is not JSON', { details: { errorCode: 'NOT_JSON' } }));
    }
    const parsed = MonitorLocalStateSchema.safeParse(json);
    if (!parsed.success) return err(domainError('COMMON_INTERNAL', 'state.json does not match its schema', { details: { errorCode: 'SCHEMA', issues: parsed.error.issues.length } }));
    return ok(fromStateFile(parsed.data));
  }

  save(state: LocalStateSnapshot, opts?: { urgent?: boolean }): Promise<void> {
    const now = this.clock.monotonicMs();
    if (opts?.urgent !== true && this.lastWriteMono !== null && now - this.lastWriteMono < MIN_GAP_MS) return Promise.resolve();
    this.next = state;
    if (this.inFlight !== null) return this.inFlight;
    this.inFlight = this.drain().finally(() => { this.inFlight = null; });
    return this.inFlight;
  }

  private async drain(): Promise<void> {
    while (this.next !== null) {
      const s = this.next;
      this.next = null;
      this.lastWriteMono = this.clock.monotonicMs();
      await writeFileAtomic(this.path, toStateFileText(s));
    }
  }
}
```

`v2/services/monitor/src/adapters/outbound/fs/starts.file.ts`:

```ts
import type { StartsFile } from '../../../application/ports/local-state.port';
import { readFileIfExists, writeFileAtomic } from './atomic-file';
import { MonitorStartsFileSchema } from './local-files.schema';

const KEEP = 20;

/** starts.json (contracts §6.6(b)): appended before anything else at start, last 20 kept. An unreadable or invalid
 *  file counts as empty (the start itself must never fail on it). */
export class FsStartsFile implements StartsFile {
  constructor(private readonly path: string) {}

  async recordStart(at: Date): Promise<Date[]> {
    let starts: string[] = [];
    try {
      const text = await readFileIfExists(this.path);
      const parsed = text === null ? null : MonitorStartsFileSchema.safeParse(JSON.parse(text));
      if (parsed?.success) starts = parsed.data.starts;
    } catch {
      starts = [];
    }
    const next = [...starts, at.toISOString()].slice(-KEEP);
    await writeFileAtomic(this.path, JSON.stringify({ version: 1, starts: next }));
    return next.map((s) => new Date(s));
  }
}
```

`v2/services/monitor/src/adapters/outbound/fs/spool.file.ts`:

```ts
import { open, stat, truncate } from 'node:fs/promises';
import { SPOOL_MAX_BYTES } from '@jeeta/contracts';
import type { WriteOutcome } from '../../../application/ports/history-store.port';
import type { Spool } from '../../../application/ports/local-state.port';
import type { HistoryRecord } from '../../../application/ports/records';
import { readFileIfExists, writeFileAtomic } from './atomic-file';
import { decodeSpoolLine, encodeSpoolLine } from './file-rows';

const REPLAY_BATCH = 500;
const keyOf = (r: HistoryRecord): string | null =>
  r.k === 'check-state' ? `c:${r.row.checkId}` : r.k === 'incident' ? `i:${r.row.id}` : r.k === 'probe-run' ? `p:${r.row.id}` : null;

/**
 * spool.ndjson (contracts §6.6(b) "Spool rules"): one line per write-behind record while Postgres is down, bounded by
 * `maxBytes` (SPOOL_MAX_BYTES). An append that would exceed it first compacts the file (newest line per check-state
 * checkId and per incident / probe-run id kept, rollups dropped); a line that still does not fit is dropped and counted.
 * Replay is in file order, re-validating every line (an invalid line counts as rejected), then the file is truncated.
 */
export class FsSpool implements Spool {
  private bytes = 0;

  private constructor(private readonly path: string, private readonly maxBytes: number) {}

  static async open(path: string, maxBytes: number = SPOOL_MAX_BYTES): Promise<FsSpool> {
    const s = new FsSpool(path, maxBytes);
    try {
      s.bytes = (await stat(path)).size;
    } catch {
      s.bytes = 0;
    }
    return s;
  }

  sizeBytes(): number {
    return this.bytes;
  }

  async append(records: ReadonlyArray<HistoryRecord>): Promise<{ appended: number; dropped: number }> {
    if (records.length === 0) return { appended: 0, dropped: 0 };
    let lines = records.map((r) => `${encodeSpoolLine(r)}\n`);
    const need = lines.reduce((n, l) => n + Buffer.byteLength(l), 0);
    if (this.bytes + need > this.maxBytes) await this.compact();
    let dropped = 0;
    let room = this.maxBytes - this.bytes;
    const fitting: string[] = [];
    for (const l of lines) {
      const size = Buffer.byteLength(l);
      if (size <= room) { fitting.push(l); room -= size; } else dropped += 1;
    }
    lines = fitting;
    if (lines.length > 0) {
      const fh = await open(this.path, 'a', 0o600);
      try {
        const text = lines.join('');
        await fh.writeFile(text, 'utf8');
        await fh.sync();
        this.bytes += Buffer.byteLength(text);
      } finally {
        await fh.close();
      }
    }
    return { appended: lines.length, dropped };
  }

  async drain(write: (batch: ReadonlyArray<HistoryRecord>) => Promise<WriteOutcome>): Promise<{ replayed: number } & WriteOutcome> {
    const text = await readFileIfExists(this.path);
    const out = { replayed: 0, orphans: 0, rejected: 0 };
    if (text === null) { this.bytes = 0; return out; }
    let batch: HistoryRecord[] = [];
    const flush = async (): Promise<void> => {
      if (batch.length === 0) return;
      const r = await write(batch);                       // throws → the file stays; writeBatch is idempotent
      out.replayed += batch.length;
      out.orphans += r.orphans;
      out.rejected += r.rejected;
      batch = [];
    };
    for (const line of text.split('\n')) {
      if (line.length === 0) continue;
      const rec = decodeSpoolLine(line);
      if (rec === null) { out.rejected += 1; continue; }
      batch.push(rec);
      if (batch.length >= REPLAY_BATCH) await flush();
    }
    await flush();
    await truncate(this.path, 0);
    this.bytes = 0;
    return out;
  }

  private async compact(): Promise<void> {
    const text = await readFileIfExists(this.path);
    if (text === null) { this.bytes = 0; return; }
    const lines = text.split('\n').filter((l) => l.length > 0);
    const lastIndexOf = new Map<string, number>();
    const decoded = lines.map((l) => decodeSpoolLine(l));
    decoded.forEach((r, i) => { const k = r === null ? null : keyOf(r); if (k !== null) lastIndexOf.set(k, i); });
    const kept = lines.filter((_, i) => {
      const r = decoded[i];
      if (r === null || r === undefined || r.k === 'rollup') return false;
      const k = keyOf(r);
      return k === null || lastIndexOf.get(k) === i;
    });
    const out = kept.length === 0 ? '' : `${kept.join('\n')}\n`;
    await writeFileAtomic(this.path, out);
    this.bytes = Buffer.byteLength(out);
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/adapters/outbound/fs/fs-adapters.spec.ts`   Expected: PASS, 7 tests.

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/adapters/outbound/fs
git commit -m "feat(v2-monitor): state.json, starts.json and the bounded spool file"
```


---

### Task 21: The alert channels — Telegram, ntfy, independent e-mail, the dead-man switch, the sealer

Spec §9.4 (the three channels in order, each with its own check; Telegram long-poll acks; ntfy priority; the e-mail of a separate, independent provider; healthchecks.io with four checks), §10.2 (sealed configuration, AAD of D40), §10.4 (no customer data); contracts §6.6(e), 03-A2 (the factory, the ack feed, the error mapping), §3.9 rule 5 (nodemailer only under `adapters/outbound/mail-client/`). Each call is bounded by `ESCALATION.deliveryTimeoutMs` (10 s). The bot token travels only in the request URL and never appears in an error.

Honesty (PLAN-RULES 12): the tests use a loopback fake for Telegram, ntfy and healthchecks.io and a real SMTP server (GreenMail). Real accounts cannot be exercised without credentials; Task 30 gives the owner's manual check with the real channels.

**Files:**
- Create: `v2/services/monitor/src/adapters/outbound/http/bounded-fetch.ts`, `v2/services/monitor/src/adapters/outbound/telegram/telegram.adapter.ts`, `v2/services/monitor/src/adapters/outbound/ntfy/ntfy.adapter.ts`, `v2/services/monitor/src/adapters/outbound/healthchecks/deadman.adapter.ts`, `v2/services/monitor/src/adapters/outbound/mail-client/alert-email.adapter.ts`, `v2/services/monitor/src/adapters/outbound/alert-channel.factory.ts`, `v2/services/monitor/src/adapters/outbound/crypto/secret-sealer.adapter.ts`
- Create: `v2/services/monitor/test/fakes/fake-http-server.ts`
- Test: `v2/services/monitor/src/adapters/outbound/alert-channels.adapter.spec.ts`, `v2/services/monitor/src/adapters/outbound/crypto/secret-sealer.adapter.spec.ts`, `v2/services/monitor/test/contracts/alert-email.contract.spec.ts`

**Interfaces:**
- Consumes: `AlertChannel`, `AlertChannelFactory`, `AlertChannelConfig<K>`, `TelegramAckSource`, `TelegramUpdate`, `DeadmanPinger`, `SecretSealer` (Task 13); `ESCALATION` from `@jeeta/contracts`; `createTransport` and `SMTPTransport.Options` from `nodemailer` (catalog pin of plan 01b); `createSecretBox(ring)`, `parseKeyRing(spec)`, `SecretBoxError`, `type SecretBox` from `@jeeta/crypto` (plan 01a, contracts §3.6); `startGreenMail(): Promise<GreenMail>`, `readMailbox(gm, { user, password, folder? }): Promise<FetchedMail[]>`, `headerOf(mail, name): string | null`, `requireDocker` from `@jeeta/test-kit` (plan 01c).
- Produces: `boundedFetch(url, init, timeoutMs, clock, signal?): Promise<Result<{ status; text; durationMs }, AppError>>`, `parseJson(text): unknown`, `badAnswer(durationMs): AppError`; `class TelegramChannel implements AlertChannel, TelegramAckSource`, `class NtfyChannel implements AlertChannel`, `class HealthchecksDeadman implements DeadmanPinger`, `class SmtpAlertEmail implements AlertChannel { verifyLogin(): Promise<Result<void, AppError>> }`, `smtpError(e, durationMs): AppError`; `TELEGRAM_API_BASE`, `class HttpAlertChannelFactory implements AlertChannelFactory { constructor(o: { clock: Clock; telegramApiBase?: string; smtpRequireTls?: boolean; timeoutMs?: number }) }`; `class SecretBoxSealer implements SecretSealer { constructor(box: SecretBox) }`; `class FakeHttpServer { requests; route; start(): Promise<string>; stop(): Promise<void> }`.

- [ ] **Step 1: Write the failing tests**

`v2/services/monitor/test/fakes/fake-http-server.ts`:

```ts
import { createServer, type IncomingMessage, type Server, type ServerResponse } from 'node:http';
import type { AddressInfo } from 'node:net';

export interface RecordedRequest { method: string; path: string; headers: IncomingMessage['headers']; body: string }
export type Route = (req: RecordedRequest) => { status: number; body: string; delayMs?: number };

/** A loopback HTTP server standing in for Telegram, ntfy and healthchecks.io in adapter and component tests. */
export class FakeHttpServer {
  readonly requests: RecordedRequest[] = [];
  route: Route = () => ({ status: 200, body: '{}' });
  private server: Server | null = null;

  async start(): Promise<string> {
    this.server = createServer((req: IncomingMessage, res: ServerResponse) => {
      const chunks: Buffer[] = [];
      req.on('data', (c: Buffer) => chunks.push(c));
      req.on('end', () => {
        const rec: RecordedRequest = { method: req.method ?? 'GET', path: req.url ?? '/', headers: req.headers, body: Buffer.concat(chunks).toString('utf8') };
        this.requests.push(rec);
        const out = this.route(rec);
        const reply = (): void => { res.writeHead(out.status, { 'content-type': 'application/json' }); res.end(out.body); };
        if (out.delayMs === undefined) reply(); else setTimeout(reply, out.delayMs);
      });
    });
    await new Promise<void>((resolve) => this.server?.listen(0, '127.0.0.1', resolve));
    return `http://127.0.0.1:${(this.server.address() as AddressInfo).port}`;
  }

  async stop(): Promise<void> {
    const s = this.server;
    this.server = null;
    if (s === null) return;
    s.closeAllConnections();
    await new Promise<void>((resolve) => s.close(() => resolve()));
  }
}
```

`v2/services/monitor/src/adapters/outbound/alert-channels.adapter.spec.ts`:

```ts
import { SystemClock } from '@jeeta/kernel';
import { FakeHttpServer } from '../../../test/fakes/fake-http-server';
import { HttpAlertChannelFactory } from './alert-channel.factory';

const TOKEN = '123456:ABCDEFGHIJKLMNOPQRSTUVWXYZabcdef0123';   // synthetic, the shape of a bot token
const MSG = { kind: 'INCIDENT_OPENED', severity: 'P1' as const, reasonCode: 'DOWN', ref: '00000A', text: '[P1] NATS kapalı · 00000A', subject: '[P1] NATS kapalı', url: 'https://console.example.com/monitor/incidents/x' };
let http: FakeHttpServer;
let base: string;
beforeEach(async () => { http = new FakeHttpServer(); base = await http.start(); });
afterEach(async () => { await http.stop(); });
const factory = (timeoutMs = 10_000): HttpAlertChannelFactory => new HttpAlertChannelFactory({ clock: new SystemClock(), telegramApiBase: base, timeoutMs });

describe('Telegram (spec §9.4)', () => {
  it('sends plain text to the configured chat, no parse_mode, link previews off, never silent', async () => {
    http.route = () => ({ status: 200, body: JSON.stringify({ ok: true, result: { message_id: 77 } }) });
    const r = await factory().telegram({ botToken: TOKEN, chatId: '-1001' }).send(MSG, { priority: 'urgent' });
    expect(r).toMatchObject({ ok: true, value: { providerMessageId: '77' } });
    const req = http.requests[0];
    expect([req?.method, req?.path]).toEqual(['POST', `/bot${TOKEN}/sendMessage`]);
    const body = JSON.parse(req?.body ?? '{}') as Record<string, unknown>;
    expect(body).toEqual({ chat_id: '-1001', text: MSG.text, disable_notification: false, disable_web_page_preview: true });
    expect(body).not.toHaveProperty('parse_mode');
    await factory().telegram({ botToken: TOKEN, chatId: '-1001' }).send({ ...MSG, kind: 'ATTENTION', severity: null }, { priority: 'normal' });
    expect((JSON.parse(http.requests[1]?.body ?? '{}') as { disable_notification: boolean }).disable_notification).toBe(false);
  });
  it('maps non-2xx to HTTP_<status>, a slow answer to TIMEOUT, and never puts the token in the error', async () => {
    http.route = () => ({ status: 401, body: '{"ok":false}' });
    const r1 = await factory().telegram({ botToken: TOKEN, chatId: '-1001' }).send(MSG, { priority: 'high' });
    expect(r1).toMatchObject({ ok: false, error: { code: 'COMMON_INTERNAL', details: { errorCode: 'HTTP_401' } } });
    http.route = () => ({ status: 200, body: '{"ok":true,"result":{}}', delayMs: 500 });
    const r2 = await factory(100).telegram({ botToken: TOKEN, chatId: '-1001' }).selfCheck();
    expect(r2).toMatchObject({ ok: false, error: { code: 'COMMON_TIMEOUT', details: { errorCode: 'TIMEOUT' } } });
    expect(JSON.stringify([r1, r2])).not.toContain(TOKEN);
  });
  it('getUpdates long-polls with the offset; text only from the configured chat; reply only to it', async () => {
    http.route = (req) => req.path.includes('getUpdates')
      ? { status: 200, body: JSON.stringify({ ok: true, result: [
        { update_id: 10, message: { chat: { id: -1001 }, text: '/ack 00000A' } },
        { update_id: 11, message: { chat: { id: 555 }, text: '/ack 00000A' } },
      ] }) }
      : { status: 200, body: '{"ok":true,"result":{"message_id":1}}' };
    const t = factory().telegram({ botToken: TOKEN, chatId: '-1001' });
    const r = await t.getUpdates(9, 50, new AbortController().signal);
    expect(r).toEqual({ ok: true, value: [{ updateId: 10, chatId: '-1001', text: '/ack 00000A' }, { updateId: 11, chatId: '555', text: null }] });
    expect(http.requests[0]?.path).toContain('offset=9');
    expect(http.requests[0]?.path).toContain('timeout=50');
    await t.reply('555', 'x');
    await t.reply('-1001', 'Onaylandı: 00000A');
    expect(http.requests.filter((q) => q.path.endsWith('/sendMessage')).map((q) => (JSON.parse(q.body) as { chat_id: string }).chat_id)).toEqual(['-1001']);
  });
});

describe('ntfy and the dead-man switch', () => {
  it('ntfy publishes JSON with priority 5 for P1 and 4 otherwise and the bearer token; health is /v1/health', async () => {
    http.route = (req) => req.path === '/v1/health' ? { status: 200, body: '{"healthy":true}' } : { status: 200, body: '{"id":"abc"}' };
    const n = factory().ntfy({ serverUrl: `${base}/`, topic: 'jeeta-alerts', accessToken: 'tk_synthetic' });
    expect(await n.send(MSG, { priority: 'urgent' })).toMatchObject({ ok: true, value: { providerMessageId: 'abc' } });
    expect(await n.send(MSG, { priority: 'normal' })).toMatchObject({ ok: true });
    expect(http.requests.map((q) => (JSON.parse(q.body) as { priority: number }).priority)).toEqual([5, 4]);
    expect(JSON.parse(http.requests[0]?.body ?? '{}')).toMatchObject({ topic: 'jeeta-alerts', title: MSG.subject, message: MSG.text, click: MSG.url });
    expect(http.requests[0]?.headers['authorization']).toBe('Bearer tk_synthetic');
    expect(await n.selfCheck()).toEqual({ ok: true, value: undefined });
  });
  it('dead-man: GET <url> for ok, <url>/fail for fail, nothing for an unset check', async () => {
    http.route = () => ({ status: 200, body: 'OK' });
    const d = factory().deadman({ aliveUrl: `${base}/ping/alive`, emailUrl: null, whatsappUrl: `${base}/ping/wa`, instagramUrl: null });
    await d.ping('ALIVE', 'ok');
    await d.ping('ALIVE', 'fail');
    await d.ping('EMAIL', 'ok');
    await d.ping('WHATSAPP', 'ok');
    expect(http.requests.map((q) => `${q.method} ${q.path}`)).toEqual(['GET /ping/alive', 'GET /ping/alive/fail', 'GET /ping/wa']);
  });
});
```

`v2/services/monitor/src/adapters/outbound/crypto/secret-sealer.adapter.spec.ts`:

```ts
import { createSecretBox, parseKeyRing } from '@jeeta/crypto';
import { SecretBoxSealer } from './secret-sealer.adapter';

const KEY = Buffer.alloc(32, 7).toString('base64');               // synthetic test key
const T = '01900000-0000-7000-8000-000000000001';

describe('SecretBoxSealer (spec §10.2, D40)', () => {
  const sealer = new SecretBoxSealer(createSecretBox(parseKeyRing(`k1:${KEY}`)));
  it('round-trips and is bound to its row and table', () => {
    const aad = { tenantId: T, table: 'alert_channels' as const, rowId: 'r1' };
    const sealed = sealer.seal('{"botToken":"x"}', aad);
    expect(sealed.startsWith('s1.k1.')).toBe(true);
    expect(sealer.open(sealed, aad)).toEqual({ ok: true, value: '{"botToken":"x"}' });
    expect(sealer.open(sealed, { ...aad, rowId: 'r2' })).toMatchObject({ ok: false, error: { code: 'COMMON_INTERNAL', details: { table: 'alert_channels', reason: 'AUTH_FAILED' } } });
    expect(sealer.open(sealed, { ...aad, table: 'probe_secrets' })).toMatchObject({ ok: false });
    expect(sealer.open('plain', aad)).toMatchObject({ ok: false, error: { details: { reason: 'FORMAT' } } });
  });
});
```

`v2/services/monitor/test/contracts/alert-email.contract.spec.ts`:

```ts
// The independent alert e-mail against a real SMTP server (GreenMail, contracts §3.8): plain text, Auto-Submitted,
// self-check without a login, verifyLogin with one, an unreachable server mapped to NETWORK within the bound.
import { SystemClock } from '@jeeta/kernel';
import { headerOf, readMailbox, requireDocker, startGreenMail, type GreenMail } from '@jeeta/test-kit';
import { HttpAlertChannelFactory } from '../../src/adapters/outbound/alert-channel.factory';

jest.setTimeout(120_000);
const MSG = { kind: 'INCIDENT_OPENED', severity: 'P1' as const, reasonCode: 'DOWN', ref: '00000A', text: '[P1] NATS kapalı · 00000A\nOnay: /ack 00000A', subject: '[P1] NATS kapalı · 00000A', url: 'https://console.example.com/monitor/incidents/x' };
let gm: GreenMail;
beforeAll(async () => { await requireDocker(); gm = await startGreenMail(); });
afterAll(async () => { await gm?.stop(); });

// GreenMail's plain SMTP port offers no STARTTLS: the factory's smtpRequireTls stays true in production (composition).
const factory = (timeoutMs = 10_000): HttpAlertChannelFactory => new HttpAlertChannelFactory({ clock: new SystemClock(), smtpRequireTls: false, timeoutMs });
const cfg = (port: number) => ({ smtp: { host: '127.0.0.1', port, secure: false, user: 'alerts@example.com', password: 'synthetic-password' }, from: 'alerts@example.com', to: 'operator@example.org' });

describe('SmtpAlertEmail (spec §9.4 third channel)', () => {
  it('self-checks, verifies the login and delivers plain text marked Auto-Submitted', async () => {
    const mail = factory().email(cfg(gm.smtpPort));
    expect(await mail.selfCheck()).toEqual({ ok: true, value: undefined });
    expect(await mail.verifyLogin()).toEqual({ ok: true, value: undefined });
    const sent = await mail.send(MSG, { priority: 'urgent' });
    expect(sent).toMatchObject({ ok: true, value: { providerMessageId: expect.stringMatching(/^<.+>$/) } });
    const box = await readMailbox(gm, { user: 'operator@example.org', password: 'synthetic-password' });
    expect(box).toHaveLength(1);
    expect(headerOf(box[0]!, 'Auto-Submitted')).toBe('auto-generated');
    expect(headerOf(box[0]!, 'Content-Type')).toMatch(/^text\/plain/);
  });
  it('an unreachable server is NETWORK and returns within the bound', async () => {
    const started = Date.now();
    const r = await factory(2_000).email(cfg(1)).selfCheck();
    expect(r).toMatchObject({ ok: false, error: { details: { errorCode: 'NETWORK' } } });
    expect(Date.now() - started).toBeLessThan(2_500);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/adapters/outbound/alert-channels.adapter.spec.ts src/adapters/outbound/crypto`   Expected: FAIL with `Cannot find module './alert-channel.factory' from 'src/adapters/outbound/alert-channels.adapter.spec.ts'` and `Cannot find module './secret-sealer.adapter' from 'src/adapters/outbound/crypto/secret-sealer.adapter.spec.ts'`.

- [ ] **Step 3: Implement**


`v2/services/monitor/src/adapters/outbound/http/bounded-fetch.ts`:

```ts
import { domainError, err, ok, type Clock, type Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';

export interface FetchedText { status: number; text: string; durationMs: number }

/** One HTTP call bounded by `timeoutMs` (03-A2 error mapping): no answer in time → COMMON_TIMEOUT `TIMEOUT`, a refused or
 *  broken connection → COMMON_INTERNAL `NETWORK`, a non-2xx answer → COMMON_INTERNAL `HTTP_<status>`. The URL is never
 *  put into an error (a Telegram URL carries the bot token). An outer `signal` (shutdown) aborts like a timeout. */
export async function boundedFetch(url: string, init: RequestInit, timeoutMs: number, clock: Clock, signal?: AbortSignal): Promise<Result<FetchedText, AppError>> {
  const started = clock.monotonicMs();
  const timeout = AbortSignal.timeout(timeoutMs);
  const combined = signal === undefined ? timeout : AbortSignal.any([timeout, signal]);
  try {
    const res = await fetch(url, { ...init, signal: combined, redirect: 'error' });
    const text = await res.text();
    const durationMs = Math.round(clock.monotonicMs() - started);
    if (res.status < 200 || res.status > 299) {
      return err(domainError('COMMON_INTERNAL', 'delivery refused', { retriable: true, details: { errorCode: `HTTP_${res.status}`, durationMs } }));
    }
    return ok({ status: res.status, text, durationMs });
  } catch {
    const durationMs = Math.round(clock.monotonicMs() - started);
    if (combined.aborted) return err(domainError('COMMON_TIMEOUT', 'no answer in time', { retriable: true, details: { errorCode: 'TIMEOUT', durationMs } }));
    return err(domainError('COMMON_INTERNAL', 'network error', { retriable: true, details: { errorCode: 'NETWORK', durationMs } }));
  }
}

/** JSON.parse that never throws. */
export function parseJson(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch {
    return null;
  }
}

export const badAnswer = (durationMs: number): AppError =>
  domainError('COMMON_INTERNAL', 'unexpected answer', { retriable: true, details: { errorCode: 'BAD_RESPONSE', durationMs } });
```

`v2/services/monitor/src/adapters/outbound/telegram/telegram.adapter.ts`:

```ts
import { err, ok, type Clock, type Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import type { AlertChannel, AlertChannelConfig, AlertMessage, TelegramAckSource, TelegramUpdate } from '../../../application/ports/alert-channel.port';
import { badAnswer, boundedFetch, parseJson } from '../http/bounded-fetch';

interface Options { apiBase: string; clock: Clock; timeoutMs: number }
interface TgResponse { ok?: unknown; result?: unknown }

/**
 * Telegram Bot API (spec §9.4): sendMessage without parse_mode (the text is plain; nothing in it is interpreted),
 * `disable_web_page_preview: true` (contracts §6.6(h) "Alert payload"); every alert and operator notification rings
 * (only the ack replies are silent); selfCheck = getMe; acks by getUpdates long poll (outbound only, no webhook). Only updates from
 * the configured chat are returned. The bot token appears only in the request URL, never in a log or an error.
 */
export class TelegramChannel implements AlertChannel, TelegramAckSource {
  readonly channel = 'TELEGRAM' as const;

  constructor(private readonly cfg: AlertChannelConfig<'TELEGRAM'>, private readonly o: Options) {}

  configured(): boolean {
    return true;
  }

  private url(method: string, query?: Record<string, string>): string {
    const q = query === undefined ? '' : `?${new URLSearchParams(query).toString()}`;
    return `${this.o.apiBase}/bot${this.cfg.botToken}/${method}${q}`;
  }

  private async call(method: string, body: Record<string, unknown> | null, timeoutMs: number, signal?: AbortSignal): Promise<Result<{ result: unknown; durationMs: number }, AppError>> {
    const init: RequestInit = body === null ? { method: 'GET' } : { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) };
    const r = await boundedFetch(this.url(method), init, timeoutMs, this.o.clock, signal);
    if (!r.ok) return r;
    const parsed = parseJson(r.value.text) as TgResponse | null;
    if (parsed === null || parsed.ok !== true) return err(badAnswer(r.value.durationMs));
    return ok({ result: parsed.result, durationMs: r.value.durationMs });
  }

  private async sendText(chatId: string, text: string, silent: boolean): Promise<Result<{ providerMessageId: string | null; durationMs: number }, AppError>> {
    const r = await this.call('sendMessage', { chat_id: chatId, text, disable_notification: silent, disable_web_page_preview: true }, this.o.timeoutMs);
    if (!r.ok) return r;
    const id = (r.value.result as { message_id?: unknown } | null)?.message_id;
    return ok({ providerMessageId: typeof id === 'number' ? String(id) : null, durationMs: r.value.durationMs });
  }

  /** Never silent: an "insan bekliyor" notice (no severity → priority 'normal') must ring like an incident does. */
  send(msg: AlertMessage, _opts: { priority: 'urgent' | 'high' | 'normal' }): Promise<Result<{ providerMessageId: string | null; durationMs: number }, AppError>> {
    return this.sendText(this.cfg.chatId, msg.text, false);
  }

  async selfCheck(): Promise<Result<void, AppError>> {
    const r = await this.call('getMe', null, this.o.timeoutMs);
    return r.ok ? ok(undefined) : r;
  }

  async getUpdates(offset: number | null, timeoutSec: number, signal: AbortSignal): Promise<Result<TelegramUpdate[], AppError>> {
    const query: Record<string, string> = { timeout: String(timeoutSec), allowed_updates: JSON.stringify(['message']) };
    if (offset !== null) query['offset'] = String(offset);
    const r = await boundedFetch(this.url('getUpdates', query), { method: 'GET' }, timeoutSec * 1_000 + this.o.timeoutMs, this.o.clock, signal);
    if (!r.ok) return r;
    const parsed = parseJson(r.value.text) as TgResponse | null;
    if (parsed === null || parsed.ok !== true || !Array.isArray(parsed.result)) return err(badAnswer(r.value.durationMs));
    const out: TelegramUpdate[] = [];
    for (const u of parsed.result as Array<{ update_id?: unknown; message?: { chat?: { id?: unknown }; text?: unknown } }>) {
      if (typeof u.update_id !== 'number') continue;
      const chatId = u.message?.chat?.id;
      const text = typeof u.message?.text === 'string' ? u.message.text : null;
      // every update moves the offset; only the configured chat may ack
      out.push({ updateId: u.update_id, chatId: chatId === undefined ? '' : String(chatId), text: String(chatId) === this.cfg.chatId ? text : null });
    }
    return ok(out);
  }

  async reply(chatId: string, text: string): Promise<Result<void, AppError>> {
    if (chatId !== this.cfg.chatId) return ok(undefined);              // never answer a stranger
    const r = await this.sendText(chatId, text, true);
    return r.ok ? ok(undefined) : r;
  }
}
```

`v2/services/monitor/src/adapters/outbound/ntfy/ntfy.adapter.ts`:

```ts
import { err, ok, type Clock, type Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import type { AlertChannel, AlertChannelConfig, AlertMessage } from '../../../application/ports/alert-channel.port';
import { badAnswer, boundedFetch, parseJson } from '../http/bounded-fetch';

/** Contracts §6.6(h) "Alert payload": 5 for P1, 4 otherwise. */
const PRIORITY = { urgent: 5, high: 4, normal: 4 } as const;

/**
 * ntfy (spec §9.4 second channel): JSON publish to the server root (a header would need RFC 2047 for the Turkish
 * title; contract addition 03-A2), priority 5 for P1 and 4 otherwise, an optional bearer access token, the console
 * link as the click action.
 * selfCheck = GET /v1/health → {"healthy":true}.
 */
export class NtfyChannel implements AlertChannel {
  readonly channel = 'NTFY' as const;

  constructor(private readonly cfg: AlertChannelConfig<'NTFY'>, private readonly o: { clock: Clock; timeoutMs: number }) {}

  configured(): boolean {
    return true;
  }

  private headers(json: boolean): Record<string, string> {
    const h: Record<string, string> = json ? { 'content-type': 'application/json' } : {};
    if (this.cfg.accessToken !== null) h['authorization'] = `Bearer ${this.cfg.accessToken}`;
    return h;
  }

  async send(msg: AlertMessage, opts: { priority: 'urgent' | 'high' | 'normal' }): Promise<Result<{ providerMessageId: string | null; durationMs: number }, AppError>> {
    const body = { topic: this.cfg.topic, title: msg.subject, message: msg.text, priority: PRIORITY[opts.priority], click: msg.url, tags: [msg.kind.toLowerCase()] };
    const r = await boundedFetch(this.cfg.serverUrl.replace(/\/+$/, ''), { method: 'POST', headers: this.headers(true), body: JSON.stringify(body) }, this.o.timeoutMs, this.o.clock);
    if (!r.ok) return r;
    const id = (parseJson(r.value.text) as { id?: unknown } | null)?.id;
    return ok({ providerMessageId: typeof id === 'string' ? id : null, durationMs: r.value.durationMs });
  }

  async selfCheck(): Promise<Result<void, AppError>> {
    const r = await boundedFetch(`${this.cfg.serverUrl.replace(/\/+$/, '')}/v1/health`, { method: 'GET', headers: this.headers(false) }, this.o.timeoutMs, this.o.clock);
    if (!r.ok) return r;
    return (parseJson(r.value.text) as { healthy?: unknown } | null)?.healthy === true ? ok(undefined) : err(badAnswer(r.value.durationMs));
  }
}
```

`v2/services/monitor/src/adapters/outbound/healthchecks/deadman.adapter.ts`:

```ts
import { ok, type Clock, type Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import type { AlertChannelConfig } from '../../../application/ports/alert-channel.port';
import type { DeadmanPinger } from '../../../application/ports/deadman.port';
import { boundedFetch } from '../http/bounded-fetch';

/** healthchecks.io (spec §9.4, B6): GET <url> for ok, GET <url>/fail for fail, 10 s bound. A check without a URL
 *  (EMAIL / WHATSAPP / INSTAGRAM not set up) is a no-op. */
export class HealthchecksDeadman implements DeadmanPinger {
  constructor(private readonly cfg: AlertChannelConfig<'DEADMAN'>, private readonly o: { clock: Clock; timeoutMs: number }) {}

  async ping(check: 'ALIVE' | 'EMAIL' | 'WHATSAPP' | 'INSTAGRAM', outcome: 'ok' | 'fail'): Promise<Result<void, AppError>> {
    const base = { ALIVE: this.cfg.aliveUrl, EMAIL: this.cfg.emailUrl, WHATSAPP: this.cfg.whatsappUrl, INSTAGRAM: this.cfg.instagramUrl }[check];
    if (base === null) return ok(undefined);
    const url = outcome === 'ok' ? base : `${base.replace(/\/+$/, '')}/fail`;
    const r = await boundedFetch(url, { method: 'GET' }, this.o.timeoutMs, this.o.clock);
    return r.ok ? ok(undefined) : r;
  }
}
```

`v2/services/monitor/src/adapters/outbound/mail-client/alert-email.adapter.ts`:

```ts
import { createTransport, type Transporter } from 'nodemailer';
import type SMTPTransport from 'nodemailer/lib/smtp-transport';
import { domainError, err, ok, type Clock, type Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import type { AlertChannel, AlertChannelConfig, AlertMessage } from '../../../application/ports/alert-channel.port';

interface Options { clock: Clock; timeoutMs: number; requireTls: boolean }

/** 03-A2 mapping of a nodemailer failure: an SMTP reply code → SMTP_<code>; a timeout → TIMEOUT; anything else NETWORK. */
export function smtpError(e: unknown, durationMs: number): AppError {
  const x = e as { responseCode?: unknown; code?: unknown };
  if (typeof x.responseCode === 'number') return domainError('COMMON_INTERNAL', 'smtp refused', { retriable: true, details: { errorCode: `SMTP_${x.responseCode}`, durationMs } });
  if (x.code === 'ETIMEDOUT' || x.code === 'TIMEOUT') return domainError('COMMON_TIMEOUT', 'no answer in time', { retriable: true, details: { errorCode: 'TIMEOUT', durationMs } });
  return domainError('COMMON_INTERNAL', 'network error', { retriable: true, details: { errorCode: 'NETWORK', durationMs } });
}

/**
 * The independent alert e-mail (spec §9.4 third channel): its own SMTP account, never the mail service. Plain text,
 * `Auto-Submitted: auto-generated`. selfCheck = connect + EHLO + STARTTLS + QUIT with no login (nodemailer verify()
 * without auth); verifyLogin adds AUTH (set-alert-channel). Every call is bounded by `timeoutMs`.
 */
export class SmtpAlertEmail implements AlertChannel {
  readonly channel = 'EMAIL' as const;

  constructor(private readonly cfg: AlertChannelConfig<'EMAIL'>, private readonly o: Options) {}

  configured(): boolean {
    return true;
  }

  private transport(withAuth: boolean): Transporter<SMTPTransport.SentMessageInfo> {
    const t = this.o.timeoutMs;
    const options: SMTPTransport.Options = {
      host: this.cfg.smtp.host, port: this.cfg.smtp.port, secure: this.cfg.smtp.secure, requireTLS: !this.cfg.smtp.secure && this.o.requireTls,
      connectionTimeout: t, greetingTimeout: t, socketTimeout: t, dnsTimeout: t, logger: false, debug: false,
    };
    if (withAuth) options.auth = { user: this.cfg.smtp.user, pass: this.cfg.smtp.password };
    return createTransport(options);
  }

  private async bounded<T>(fn: (t: Transporter<SMTPTransport.SentMessageInfo>) => Promise<T>, withAuth: boolean): Promise<Result<{ value: T; durationMs: number }, AppError>> {
    const started = this.o.clock.monotonicMs();
    const t = this.transport(withAuth);
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      const timeout = new Promise<never>((_, reject) => { timer = setTimeout(() => reject(Object.assign(new Error('timeout'), { code: 'TIMEOUT' })), this.o.timeoutMs); });
      const value = await Promise.race([fn(t), timeout]);
      return ok({ value, durationMs: Math.round(this.o.clock.monotonicMs() - started) });
    } catch (e) {
      return err(smtpError(e, Math.round(this.o.clock.monotonicMs() - started)));
    } finally {
      if (timer !== undefined) clearTimeout(timer);
      t.close();
    }
  }

  /** E-mail has no priority of its own; the subject carries the severity. */
  async send(msg: AlertMessage, _opts: { priority: 'urgent' | 'high' | 'normal' }): Promise<Result<{ providerMessageId: string | null; durationMs: number }, AppError>> {
    const r = await this.bounded((t) => t.sendMail({
      from: this.cfg.from, to: this.cfg.to, subject: msg.subject, text: `${msg.text}\n`, headers: { 'Auto-Submitted': 'auto-generated' },
    }), true);
    if (!r.ok) return r;
    const id = r.value.value.messageId;
    return ok({ providerMessageId: typeof id === 'string' ? id : null, durationMs: r.value.durationMs });
  }

  async selfCheck(): Promise<Result<void, AppError>> {
    const r = await this.bounded((t) => t.verify(), false);
    return r.ok ? ok(undefined) : r;
  }

  async verifyLogin(): Promise<Result<void, AppError>> {
    const r = await this.bounded((t) => t.verify(), true);
    return r.ok ? ok(undefined) : r;
  }
}
```

`v2/services/monitor/src/adapters/outbound/alert-channel.factory.ts`:

```ts
import { ESCALATION } from '@jeeta/contracts';
import type { Clock } from '@jeeta/kernel';
import type { AlertChannelConfig, AlertChannelFactory } from '../../application/ports/alert-channel.port';
import { HealthchecksDeadman } from './healthchecks/deadman.adapter';
import { SmtpAlertEmail } from './mail-client/alert-email.adapter';
import { NtfyChannel } from './ntfy/ntfy.adapter';
import { TelegramChannel } from './telegram/telegram.adapter';

export const TELEGRAM_API_BASE = 'https://api.telegram.org';

/** 03-A2: builds the channels from their opened configuration. Every call is bounded by ESCALATION.deliveryTimeoutMs.
 *  `telegramApiBase` and `smtpRequireTls` exist for the component tests (a local fake and GreenMail's plain port). */
export class HttpAlertChannelFactory implements AlertChannelFactory {
  private readonly timeoutMs: number;
  constructor(private readonly o: { clock: Clock; telegramApiBase?: string; smtpRequireTls?: boolean; timeoutMs?: number }) {
    this.timeoutMs = o.timeoutMs ?? ESCALATION.deliveryTimeoutMs;
  }
  telegram(cfg: AlertChannelConfig<'TELEGRAM'>): TelegramChannel {
    return new TelegramChannel(cfg, { apiBase: this.o.telegramApiBase ?? TELEGRAM_API_BASE, clock: this.o.clock, timeoutMs: this.timeoutMs });
  }
  ntfy(cfg: AlertChannelConfig<'NTFY'>): NtfyChannel {
    return new NtfyChannel(cfg, { clock: this.o.clock, timeoutMs: this.timeoutMs });
  }
  email(cfg: AlertChannelConfig<'EMAIL'>): SmtpAlertEmail {
    return new SmtpAlertEmail(cfg, { clock: this.o.clock, timeoutMs: this.timeoutMs, requireTls: this.o.smtpRequireTls ?? true });
  }
  deadman(cfg: AlertChannelConfig<'DEADMAN'>): HealthchecksDeadman {
    return new HealthchecksDeadman(cfg, { clock: this.o.clock, timeoutMs: this.timeoutMs });
  }
}
```

`v2/services/monitor/src/adapters/outbound/crypto/secret-sealer.adapter.ts`:

```ts
import { SecretBoxError, type SecretBox } from '@jeeta/crypto';
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import type { SecretSealer } from '../../../application/ports/secret-sealer.port';

type Aad = { tenantId: string; table: 'alert_channels' | 'probe_secrets'; rowId: string };

/** AES-256-GCM through @jeeta/crypto (spec §10.2, D40): AAD tenant|monitor|<table>|sealed|<row id>|<kid>, so a sealed
 *  value moved to another row, table or tenant does not open. An unopenable value → COMMON_INTERNAL, never plaintext. */
export class SecretBoxSealer implements SecretSealer {
  constructor(private readonly box: SecretBox) {}

  private aad(a: Aad) {
    return { tenantId: a.tenantId, service: 'monitor' as const, table: a.table, column: 'sealed', rowId: a.rowId };
  }

  seal(plain: string, aad: Aad): string {
    return this.box.seal(plain, this.aad(aad));
  }

  open(sealed: string, aad: Aad): Result<string, AppError> {
    try {
      return ok(this.box.open(sealed, this.aad(aad)));
    } catch (e) {
      const reason = e instanceof SecretBoxError ? e.reason : 'FORMAT';
      return err(domainError('COMMON_INTERNAL', 'a sealed value cannot be opened', { details: { table: aad.table, column: 'sealed', reason } }));
    }
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/adapters/outbound/alert-channels.adapter.spec.ts src/adapters/outbound/crypto`   Expected: PASS, 6 tests (adapters 5, sealer 1).

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.contract.config.cjs --runInBand test/contracts/alert-email.contract.spec.ts`   Expected: PASS, 2 tests (GreenMail started by the test kit; Docker missing → FAIL in `requireDocker`, never a skip).

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/adapters/outbound/http services/monitor/src/adapters/outbound/telegram services/monitor/src/adapters/outbound/ntfy services/monitor/src/adapters/outbound/healthchecks services/monitor/src/adapters/outbound/mail-client services/monitor/src/adapters/outbound/alert-channel.factory.ts services/monitor/src/adapters/outbound/crypto services/monitor/src/adapters/outbound/alert-channels.adapter.spec.ts services/monitor/test/fakes/fake-http-server.ts services/monitor/test/contracts/alert-email.contract.spec.ts
git commit -m "feat(v2-monitor): Telegram, ntfy, independent e-mail and dead-man adapters, the secret sealer"
```


---

### Task 22: The sampler adapters — TCP, HTTP, NATS monitoring, host readings, host jobs

Spec §9.1 (K1: ports, readiness, NATS, JetStream consumer lag, disk, memory, temperature, time sync; K2 host jobs), §9.4 / contracts §9.4 (host-job status files, read-only bind, `HostJobStatusSchema`, expectations from `HOST_JOB_RULES` only), §5.3 (NATS monitoring on 8222), D224, D230. The NATS monitoring shapes were measured on 2026-10-02 against `nats:2.15.0-alpine`: `/healthz?js-enabled-only=true` answers `{"status":"ok"}`; `/jsz?consumers=true` lists `account_details[].stream_detail[].consumer_detail[]` with `name`, `stream_name`, `num_pending`, `num_ack_pending`, `num_redelivered`, `ack_floor.stream_seq`.

**Files:**
- Create: `v2/services/monitor/src/adapters/outbound/samplers/tcp-prober.ts`, `http-prober.ts`, `nats-monitor.client.ts`, `host-metrics.reader.ts`, `host-jobs.reader.ts`
- Test: `v2/services/monitor/src/adapters/outbound/samplers/samplers.adapter.spec.ts`

**Interfaces:**
- Consumes: `TcpProber`, `HttpProber`, `ProbeOutcome`, `NatsMonitorClient`, `HostMetricsReader`, `HostJobsReader` (Task 13); `type HostJobReading` (Task 12); `HOST_JOBS`, `HostJobStatusSchema` from `@jeeta/contracts`; `FakeHttpServer` (Task 21).
- Produces: `class NetTcpProber implements TcpProber { constructor(clock: Clock) }` (`CONNECT_REFUSED`, `DNS_FAILED`, `UNREACHABLE`, `CONNECT_FAILED`, `TIMEOUT`); `class FetchHttpProber implements HttpProber { constructor(clock: Clock) }`; `class HttpNatsMonitorClient implements NatsMonitorClient { constructor(baseUrl: string, http: HttpProber) }`; `class ProcHostMetricsReader implements HostMetricsReader { constructor(o: { procRoot: string; sysRoot: string; timesyncFlagFile: string | null }) }`; `class DirHostJobsReader implements HostJobsReader { constructor(dir: string) }`.

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/adapters/outbound/samplers/samplers.adapter.spec.ts`:

```ts
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { createServer, type Server } from 'node:net';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { SystemClock } from '@jeeta/kernel';
import { FakeHttpServer } from '../../../../test/fakes/fake-http-server';
import { DirHostJobsReader } from './host-jobs.reader';
import { ProcHostMetricsReader } from './host-metrics.reader';
import { FetchHttpProber } from './http-prober';
import { HttpNatsMonitorClient } from './nats-monitor.client';
import { NetTcpProber } from './tcp-prober';

const clock = new SystemClock();
const live = (): AbortSignal => new AbortController().signal;
let dir: string;
beforeEach(async () => { dir = await mkdtemp(join(tmpdir(), 'monitor-samplers-')); });
afterEach(async () => { await rm(dir, { recursive: true, force: true }); });

describe('NetTcpProber', () => {
  it('connects and closes; a closed port is CONNECT_REFUSED; an aborted run is TIMEOUT', async () => {
    const server: Server = createServer((s) => s.destroy());
    await new Promise<void>((r) => server.listen(0, '127.0.0.1', r));
    const port = (server.address() as AddressInfo).port;
    const p = new NetTcpProber(clock);
    expect(await p.connect('127.0.0.1', port, 500, live())).toMatchObject({ ok: true, errorCode: null });
    await new Promise<void>((r) => server.close(() => r()));
    expect(await p.connect('127.0.0.1', port, 500, live())).toEqual({ ok: false, latencyMs: null, errorCode: 'CONNECT_REFUSED' });
    const aborted = new AbortController();
    aborted.abort();
    expect(await p.connect('127.0.0.1', port, 500, aborted.signal)).toEqual({ ok: false, latencyMs: null, errorCode: 'TIMEOUT' });
  });
});

describe('NATS monitoring (shapes of nats:2.15.0)', () => {
  let http: FakeHttpServer;
  let base: string;
  beforeEach(async () => { http = new FakeHttpServer(); base = await http.start(); });
  afterEach(async () => { await http.stop(); });
  const jsz = { account_details: [{ name: '$G', stream_detail: [{ name: 'V2_MAIL', consumer_detail: [
    { stream_name: 'V2_MAIL', name: 'monitor--mail', num_pending: 2, num_ack_pending: 0, num_redelivered: 0, ack_floor: { consumer_seq: 1, stream_seq: 1 } },
  ] }] }] };

  it('healthz is ok only for {"status":"ok"}; jsz rows carry pending, ack-pending, redelivered and the ack floor', async () => {
    http.route = (req) => req.path.startsWith('/healthz') ? { status: 200, body: '{"status":"ok"}' } : { status: 200, body: JSON.stringify(jsz) };
    const nats = new HttpNatsMonitorClient(`${base}/`, new FetchHttpProber(clock));
    expect(await nats.healthz(800, live())).toMatchObject({ ok: true });
    expect(http.requests[0]?.path).toBe('/healthz?js-enabled-only=true');
    expect(await nats.consumers(800, live())).toEqual({ ok: true, value: [{ stream: 'V2_MAIL', consumer: 'monitor--mail', numPending: 2, numAckPending: 0, numRedelivered: 0, ackFloorStreamSeq: 1 }] });
    http.route = () => ({ status: 503, body: '{"status":"unavailable"}' });
    expect(await nats.healthz(800, live())).toMatchObject({ ok: false, errorCode: 'HTTP_503' });
    http.route = () => ({ status: 200, body: '{}', delayMs: 300 });
    expect(await nats.consumers(50, live())).toMatchObject({ ok: false, error: { code: 'COMMON_TIMEOUT', details: { errorCode: 'TIMEOUT' } } });
  });
});

describe('host readings', () => {
  it('memory from meminfo, the hottest thermal zone, the time-sync flag, statfs of a path', async () => {
    await mkdir(join(dir, 'proc'));
    await writeFile(join(dir, 'proc', 'meminfo'), 'MemTotal:       8000000 kB\nMemFree:         100000 kB\nMemAvailable:    400000 kB\n');
    await mkdir(join(dir, 'sys', 'class', 'thermal', 'thermal_zone0'), { recursive: true });
    await mkdir(join(dir, 'sys', 'class', 'thermal', 'thermal_zone1'), { recursive: true });
    await writeFile(join(dir, 'sys', 'class', 'thermal', 'thermal_zone0', 'temp'), '41000\n');
    await writeFile(join(dir, 'sys', 'class', 'thermal', 'thermal_zone1', 'temp'), '86500\n');
    const flag = join(dir, 'synchronized');
    const r = new ProcHostMetricsReader({ procRoot: join(dir, 'proc'), sysRoot: join(dir, 'sys'), timesyncFlagFile: flag });
    expect(await r.memory()).toEqual({ ok: true, value: { usedPct: 95 } });
    expect(await r.temperatureC()).toEqual({ ok: true, value: 86.5 });
    expect(await r.timeSynced()).toEqual({ ok: true, value: false });
    await writeFile(flag, '');
    expect(await r.timeSynced()).toEqual({ ok: true, value: true });
    const disk = await r.disk(dir);
    expect(disk.ok && disk.value.usedPct >= 0 && disk.value.usedPct <= 100 && disk.value.freeBytes > 0).toBe(true);
    const bare = new ProcHostMetricsReader({ procRoot: join(dir, 'none'), sysRoot: join(dir, 'none'), timesyncFlagFile: null });
    expect(await bare.temperatureC()).toEqual({ ok: true, value: null });
    expect(await bare.timeSynced()).toEqual({ ok: true, value: null });
    expect(await bare.memory()).toMatchObject({ ok: false, error: { details: { errorCode: 'ENOENT' } } });
  });
  it('host job files: valid, invalid, another job\'s file, missing', async () => {
    await writeFile(join(dir, 'backup-physical.json'), JSON.stringify({ v: 1, job: 'backup-physical', lastStartAt: '2026-10-02T00:00:00.000Z', lastFinishAt: '2026-10-02T00:01:00.000Z', lastOkAt: '2026-10-02T00:01:00.000Z', lastErrorCode: null, counts: { bytes: 10 } }));
    await writeFile(join(dir, 'backup-logical.json'), '{not json');
    await writeFile(join(dir, 'restore-drill.json'), JSON.stringify({ v: 1, job: 'backup-offsite', lastStartAt: null, lastFinishAt: null, lastOkAt: null, lastErrorCode: null, counts: {} }));
    const r = await new DirHostJobsReader(dir).read();
    expect(r).toEqual({ ok: true, value: [
      { job: 'backup-physical', status: { lastStartAt: new Date('2026-10-02T00:00:00.000Z'), lastFinishAt: new Date('2026-10-02T00:01:00.000Z'), lastOkAt: new Date('2026-10-02T00:01:00.000Z'), lastErrorCode: null, counts: { bytes: 10 } } },
      { job: 'backup-logical', status: 'invalid' },
      { job: 'restore-drill', status: 'invalid' },
    ] });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/adapters/outbound/samplers`   Expected: FAIL with `Cannot find module './host-jobs.reader' from 'src/adapters/outbound/samplers/samplers.adapter.spec.ts'`.

- [ ] **Step 3: Implement**


`v2/services/monitor/src/adapters/outbound/samplers/tcp-prober.ts`:

```ts
import { connect } from 'node:net';
import type { Clock } from '@jeeta/kernel';
import type { ProbeOutcome, TcpProber } from '../../../application/ports/samplers.port';

const codeOf = (e: unknown): string => {
  const c = (e as { code?: unknown }).code;
  if (c === 'ECONNREFUSED') return 'CONNECT_REFUSED';
  if (c === 'ENOTFOUND' || c === 'EAI_AGAIN') return 'DNS_FAILED';
  if (c === 'EHOSTUNREACH' || c === 'ENETUNREACH') return 'UNREACHABLE';
  return 'CONNECT_FAILED';
};

/** monitor.tcp:<name> and monitor.host-network (contracts §6.6(h) "Samplers"): connect + close, nothing sent. */
export class NetTcpProber implements TcpProber {
  constructor(private readonly clock: Clock) {}

  connect(host: string, port: number, timeoutMs: number, signal: AbortSignal): Promise<ProbeOutcome> {
    const started = this.clock.monotonicMs();
    if (signal.aborted) return Promise.resolve({ ok: false, latencyMs: null, errorCode: 'TIMEOUT' });
    return new Promise<ProbeOutcome>((resolve) => {
      let settled = false;
      const socket = connect({ host, port });
      const finish = (o: ProbeOutcome): void => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        signal.removeEventListener('abort', onAbort);
        socket.destroy();
        resolve(o);
      };
      const onAbort = (): void => finish({ ok: false, latencyMs: null, errorCode: 'TIMEOUT' });
      const timer = setTimeout(onAbort, timeoutMs);
      signal.addEventListener('abort', onAbort, { once: true });
      socket.once('connect', () => finish({ ok: true, latencyMs: Math.round(this.clock.monotonicMs() - started), errorCode: null }));
      socket.once('error', (e) => finish({ ok: false, latencyMs: null, errorCode: codeOf(e) }));
    });
  }
}
```

`v2/services/monitor/src/adapters/outbound/samplers/http-prober.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import type { HttpProber, ProbeOutcome } from '../../../application/ports/samplers.port';

const MAX_BODY = 4 * 1024 * 1024;   // /jsz?consumers=true of a small topology is ~20 KiB

/** monitor.http-ready:<service>, monitor.nats and the NATS monitoring reads: GET with a timeout; the body is parsed
 *  as JSON when it is JSON (null otherwise). ok = status 200. */
export class FetchHttpProber implements HttpProber {
  constructor(private readonly clock: Clock) {}

  async get(url: string, timeoutMs: number, signal: AbortSignal): Promise<ProbeOutcome & { status: number | null; body: unknown }> {
    const started = this.clock.monotonicMs();
    const bound = AbortSignal.any([signal, AbortSignal.timeout(timeoutMs)]);
    try {
      const res = await fetch(url, { method: 'GET', signal: bound, redirect: 'error', headers: { accept: 'application/json' } });
      const text = await res.text();
      const latencyMs = Math.round(this.clock.monotonicMs() - started);
      let body: unknown = null;
      if (text.length <= MAX_BODY) {
        try { body = JSON.parse(text); } catch { body = null; }
      }
      return { ok: res.status === 200, latencyMs, errorCode: res.status === 200 ? null : `HTTP_${res.status}`, status: res.status, body };
    } catch (e) {
      const errorCode = bound.aborted ? 'TIMEOUT' : ((e as { cause?: { code?: unknown } }).cause?.code === 'ECONNREFUSED' ? 'CONNECT_REFUSED' : 'CONNECT_FAILED');
      return { ok: false, latencyMs: null, errorCode, status: null, body: null };
    }
  }
}
```

`v2/services/monitor/src/adapters/outbound/samplers/nats-monitor.client.ts`:

```ts
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import type { HttpProber, NatsMonitorClient, ProbeOutcome } from '../../../application/ports/samplers.port';

type Row = { stream: string; consumer: string; numPending: number; numAckPending: number; numRedelivered: number; ackFloorStreamSeq: number };
interface JszConsumer { name?: unknown; stream_name?: unknown; num_pending?: unknown; num_ack_pending?: unknown; num_redelivered?: unknown; ack_floor?: { stream_seq?: unknown } }
interface Jsz { account_details?: Array<{ stream_detail?: Array<{ name?: unknown; consumer_detail?: JszConsumer[] }> }> }
const n = (v: unknown): number => (typeof v === 'number' && Number.isFinite(v) ? v : 0);

/** The NATS monitoring port (MONITOR_NATS_MONITOR_URL, spec §5.3 8222). Shapes measured against nats:2.15.0 on
 *  2026-10-02: /healthz?js-enabled-only=true → {"status":"ok"}; /jsz?consumers=true → account_details[].stream_detail[]
 *  .consumer_detail[] with name, stream_name, num_pending, num_ack_pending, num_redelivered, ack_floor.stream_seq. */
export class HttpNatsMonitorClient implements NatsMonitorClient {
  constructor(private readonly baseUrl: string, private readonly http: HttpProber) {}

  async healthz(timeoutMs: number, signal: AbortSignal): Promise<ProbeOutcome> {
    const r = await this.http.get(`${this.baseUrl.replace(/\/+$/, '')}/healthz?js-enabled-only=true`, timeoutMs, signal);
    if (!r.ok) return { ok: false, latencyMs: r.latencyMs, errorCode: r.errorCode };
    const status = (r.body as { status?: unknown } | null)?.status;
    return status === 'ok' ? { ok: true, latencyMs: r.latencyMs, errorCode: null } : { ok: false, latencyMs: r.latencyMs, errorCode: 'NOT_HEALTHY' };
  }

  async consumers(timeoutMs: number, signal: AbortSignal): Promise<Result<Row[], AppError>> {
    const r = await this.http.get(`${this.baseUrl.replace(/\/+$/, '')}/jsz?consumers=true`, timeoutMs, signal);
    if (!r.ok) return err(domainError(r.errorCode === 'TIMEOUT' ? 'COMMON_TIMEOUT' : 'COMMON_INTERNAL', 'jsz not readable', { retriable: true, details: { errorCode: r.errorCode } }));
    const jsz = r.body as Jsz | null;
    if (jsz === null || typeof jsz !== 'object') return err(domainError('COMMON_INTERNAL', 'jsz not JSON', { retriable: true, details: { errorCode: 'BAD_RESPONSE' } }));
    const rows: Row[] = [];
    for (const acc of jsz.account_details ?? []) {
      for (const st of acc.stream_detail ?? []) {
        for (const c of st.consumer_detail ?? []) {
          if (typeof c.name !== 'string') continue;
          rows.push({
            stream: typeof c.stream_name === 'string' ? c.stream_name : String(st.name ?? ''), consumer: c.name, numPending: n(c.num_pending),
            numAckPending: n(c.num_ack_pending), numRedelivered: n(c.num_redelivered), ackFloorStreamSeq: n(c.ack_floor?.stream_seq),
          });
        }
      }
    }
    return ok(rows);
  }
}
```

`v2/services/monitor/src/adapters/outbound/samplers/host-metrics.reader.ts`:

```ts
import { access, readFile, readdir, statfs } from 'node:fs/promises';
import { join } from 'node:path';
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import type { HostMetricsReader } from '../../../application/ports/samplers.port';

const ioError = (what: string, e: unknown): AppError =>
  domainError('COMMON_INTERNAL', `${what} not readable`, { retriable: true, details: { errorCode: String((e as { code?: unknown }).code ?? 'IO') } });

/**
 * Host readings from inside the monitor's container (spec §9.1 K1 "disk, bellek, sıcaklık, saat"): statfs of a path
 * (df's used %: used / (used + available)), /proc/meminfo (1 − MemAvailable / MemTotal), the hottest
 * /sys/class/thermal zone (null = no sensor), and the host's time-sync flag file (null = not configured).
 */
export class ProcHostMetricsReader implements HostMetricsReader {
  constructor(private readonly o: { procRoot: string; sysRoot: string; timesyncFlagFile: string | null }) {}

  async disk(path: string): Promise<Result<{ usedPct: number; freeBytes: number }, AppError>> {
    try {
      const s = await statfs(path);
      const used = s.blocks - s.bfree;
      const usable = used + s.bavail;
      return ok({ usedPct: usable === 0 ? 0 : Math.round((used / usable) * 1000) / 10, freeBytes: s.bavail * s.bsize });
    } catch (e) {
      return err(ioError('disk', e));
    }
  }

  async memory(): Promise<Result<{ usedPct: number }, AppError>> {
    try {
      const text = await readFile(join(this.o.procRoot, 'meminfo'), 'utf8');
      const kb = (key: string): number | null => {
        const m = new RegExp(`^${key}:\\s+(\\d+) kB$`, 'm').exec(text);
        return m === null ? null : Number(m[1]);
      };
      const total = kb('MemTotal');
      const available = kb('MemAvailable');
      if (total === null || available === null || total === 0) return err(domainError('COMMON_INTERNAL', 'meminfo incomplete', { retriable: true, details: { errorCode: 'BAD_MEMINFO' } }));
      return ok({ usedPct: Math.round((1 - available / total) * 1000) / 10 });
    } catch (e) {
      return err(ioError('meminfo', e));
    }
  }

  async temperatureC(): Promise<Result<number | null, AppError>> {
    const dir = join(this.o.sysRoot, 'class', 'thermal');
    let zones: string[];
    try {
      zones = (await readdir(dir)).filter((z) => z.startsWith('thermal_zone'));
    } catch {
      return ok(null);
    }
    let max: number | null = null;
    for (const z of zones) {
      try {
        const milli = Number((await readFile(join(dir, z, 'temp'), 'utf8')).trim());
        if (Number.isFinite(milli)) max = Math.max(max ?? Number.NEGATIVE_INFINITY, milli / 1000);
      } catch {
        // a zone that cannot be read is skipped
      }
    }
    return ok(max);
  }

  async timeSynced(): Promise<Result<boolean | null, AppError>> {
    if (this.o.timesyncFlagFile === null) return ok(null);
    try {
      await access(this.o.timesyncFlagFile);
      return ok(true);
    } catch {
      return ok(false);
    }
  }
}
```

`v2/services/monitor/src/adapters/outbound/samplers/host-jobs.reader.ts`:

```ts
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { HOST_JOBS, HostJobStatusSchema, type AppError, type HostJobName } from '@jeeta/contracts';
import { ok, type Result } from '@jeeta/kernel';
import type { HostJobsReader } from '../../../application/ports/host-jobs.port';
import type { HostJobReading } from '../../../domain/checks/sampler-evaluators';

type Entry = { job: HostJobName; status: HostJobReading | 'invalid' };
const date = (s: string | null): Date | null => (s === null ? null : new Date(s));

/** MONITOR_JOBS_DIR/<job>.json (contracts §9.4): one entry per HOST_JOBS file present; a file that is not JSON, fails
 *  HostJobStatusSchema or names another job is `invalid`; a missing file is no entry (the evaluator decides). */
export class DirHostJobsReader implements HostJobsReader {
  constructor(private readonly dir: string) {}

  async read(): Promise<Result<Entry[], AppError>> {
    const out: Entry[] = [];
    for (const job of HOST_JOBS) {
      let text: string;
      try {
        text = await readFile(join(this.dir, `${job}.json`), 'utf8');
      } catch {
        continue;
      }
      let json: unknown;
      try { json = JSON.parse(text); } catch { out.push({ job, status: 'invalid' }); continue; }
      const p = HostJobStatusSchema.safeParse(json);
      if (!p.success || p.data.job !== job) { out.push({ job, status: 'invalid' }); continue; }
      out.push({ job, status: { lastStartAt: date(p.data.lastStartAt), lastFinishAt: date(p.data.lastFinishAt), lastOkAt: date(p.data.lastOkAt), lastErrorCode: p.data.lastErrorCode, counts: p.data.counts } });
    }
    return ok(out);
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/adapters/outbound/samplers`   Expected: PASS, 4 tests.

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/adapters/outbound/samplers
git commit -m "feat(v2-monitor): TCP, HTTP, NATS-monitoring, host and host-job sampler adapters"
```


---

### Task 23: Bus outbound adapters — recovery, redrive, probe targets, advisory copies, the live board, the events

Spec §9.5 L1 (recovery commands over the bus), §6.3 (redrive is re-processing; nobody publishes on another service's subject), §7.6 (best-effort events after the alert), §7.8 (`v2.monitor.live`); contracts §5.8 (the monitor's callers rights on `v2.mail.cmd.recover-mailbox`, `v2.phone.cmd.device-recover`, every `…cmd.dlq-redrive`, `v2.mail.q.mailboxes`, `v2.phone.q.accounts`, `v2.conversation.q.accounts`), §6.6(d) (five events, bounded queue 1,000, retried every 5 s, no outbox), D106, 03-A1, 03-A6 (event payloads are the views).

**Files:**
- Create: `v2/services/monitor/src/adapters/outbound/bus/command-ports.adapter.ts`, `v2/services/monitor/src/adapters/outbound/bus/bus-publishers.adapter.ts`
- Test: `v2/services/monitor/src/adapters/outbound/bus/bus-adapters.spec.ts`

**Interfaces:**
- Consumes: `type CommandBus`, `type CallContext`, `type MessageBus`, `InMemoryBus`, `InMemoryBusNetwork` from `@jeeta/bus` (plan 01b; `MessageBus.publishDeadLetter` of Task 1); `BusCommandClient` from `@jeeta/bus-nats` (plan 01b: `constructor(bus: MessageBus, deps: { tenantId; ids; clock; sleeper })`, `send(subject, data, ctx)`); `makeEvent`, `parseEvent`, `type EventData` from `@jeeta/contracts`; `RecoveryCommands`, `DlqRedriver`, `DlqPublisher`, `ProbeTargets`, `LivePublisher`, `BestEffortEvents` (Task 13).
- Produces: `class BusRecoveryCommands implements RecoveryCommands`, `class BusDlqRedriver implements DlqRedriver`, `class BusProbeTargets implements ProbeTargets` (each `constructor(bus: CommandBus, ids: IdGenerator)`), `busUnavailable(why): AppError`, `failed<T>(why): Result<T, AppError>`; `class BusDlqPublisher implements DlqPublisher { constructor(bus: MessageBus) }`, `class BusLivePublisher implements LivePublisher { constructor(bus: MessageBus) }`, `EVENT_QUEUE_MAX` (1000), `EVENT_RETRY_MS` (5000), `class QueuedEventPublisher implements BestEffortEvents { constructor(d: { bus; clock; ids; scheduler; tenantId; warn }); stats(): { queued; droppedTotal; invalidTotal }; drain(): Promise<void>; stop(): void }`.

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/adapters/outbound/bus/bus-adapters.spec.ts`:

```ts
import { InMemoryBus, InMemoryBusNetwork } from '@jeeta/bus';
import { BusCommandClient } from '@jeeta/bus-nats';
import { FakeClock, SequenceIdGenerator, ok } from '@jeeta/kernel';
import type { DlqRecord } from '@jeeta/contracts';
import { BusDlqPublisher, EVENT_QUEUE_MAX, QueuedEventPublisher } from './bus-publishers.adapter';
import { BusDlqRedriver, BusProbeTargets, BusRecoveryCommands } from './command-ports.adapter';

const T = '01900000-0000-7000-8000-000000000001';
const world = () => {
  const clock = new FakeClock();
  const ids = new SequenceIdGenerator(clock);
  const network = new InMemoryBusNetwork();
  const bus = (service: 'monitor' | 'mail' | 'phone' | 'conversation') => new InMemoryBus({ service, tenantId: T, clock, scheduler: clock, network });
  const monitor = bus('monitor');
  const commands = new BusCommandClient(monitor, { tenantId: T, ids, clock, sleeper: clock });
  return { clock, ids, network, bus, monitor, commands };
};
const changed = (n: number) => ({
  checkId: 'monitor.nats', reporter: 'monitor' as const, tier: 'K1' as const, severity: 'P1' as const, from: 'up' as const, to: 'down' as const,
  at: `2026-10-02T00:00:0${n}.000Z`, detail: 'CONNECT_REFUSED', incidentId: null,
});

describe('QueuedEventPublisher (contracts §6.6(d): best effort, bounded, retried)', () => {
  it('publishes in order; an invalid event is dropped; a refused publish is retried after 5 s', async () => {
    const w = world();
    const events = new QueuedEventPublisher({ bus: w.monitor, clock: w.clock, ids: w.ids, scheduler: w.clock, tenantId: T, warn: () => undefined });
    events.publish('monitor.check-state-changed', changed(1), null);
    events.publish('monitor.check-state-changed', { checkId: 'monitor.nats' }, null);
    await events.drain();
    expect(w.monitor.published().map((e) => [e.type, (e.data as { at: string }).at, e.actor])).toEqual([['monitor.check-state-changed', '2026-10-02T00:00:01.000Z', { kind: 'system', id: 'monitor:supervisor' }]]);
    expect(events.stats()).toEqual({ queued: 0, droppedTotal: 0, invalidTotal: 1 });
    w.monitor.setConnected(false);
    events.publish('monitor.check-state-changed', changed(2), null);
    await events.drain();
    expect(events.stats().queued).toBe(1);
    w.monitor.setConnected(true);
    await w.clock.advance(5_000);
    await events.drain();
    expect(w.monitor.published()).toHaveLength(2);
    events.stop();
  });
  it('holds at most EVENT_QUEUE_MAX events, the oldest dropped first', async () => {
    const w = world();
    w.monitor.setConnected(false);
    const events = new QueuedEventPublisher({ bus: w.monitor, clock: w.clock, ids: w.ids, scheduler: w.clock, tenantId: T, warn: () => undefined });
    for (let i = 0; i < EVENT_QUEUE_MAX + 3; i += 1) events.publish('monitor.check-state-changed', changed(1), null);
    await events.drain();
    expect(events.stats()).toMatchObject({ queued: EVENT_QUEUE_MAX, droppedTotal: 3 });
    events.stop();
  });
});

describe('dead letters (D106, 03-A1)', () => {
  it('an advisory copy published on v2.sys.dlq.monitor reaches the monitor--dlq consumer once', async () => {
    const w = world();
    const got: DlqRecord[] = [];
    await w.monitor.consumeDeadLetters((r) => { got.push(r); return Promise.resolve(); });
    const record: DlqRecord = { source: 'advisory', service: 'conversation', consumer: 'conversation--mail', stream: 'V2_MAIL', seq: 42, subject: null, errorCode: 'MAX_DELIVERIES', detailCode: null, deliveryCount: 20, failedAt: '2026-10-02T00:00:00.000Z' };
    const publisher = new BusDlqPublisher(w.monitor);
    expect(await publisher.publish(record)).toEqual({ ok: true, value: undefined });
    expect(await publisher.publish(record)).toEqual({ ok: true, value: undefined });                  // same Nats-Msg-Id: deduplicated
    await w.monitor.settle();
    expect(got).toEqual([record]);
    w.monitor.setConnected(false);
    expect(await publisher.publish({ ...record, seq: 43 })).toMatchObject({ ok: false, error: { code: 'BUS_UNAVAILABLE' } });
  });
});

describe('commands and targets over the CommandBus', () => {
  it('recovery and redrive carry the use case key as the idempotency key; targets read three services', async () => {
    const w = world();
    const mail = w.bus('mail');
    const phone = w.bus('phone');
    const conversation = w.bus('conversation');
    const seen: Array<{ subject: string; key: string | null; data: unknown }> = [];
    await mail.handle('v2.mail.cmd.recover-mailbox', (req) => { seen.push({ subject: 'recover-mailbox', key: req.idempotencyKey, data: req.data }); return Promise.resolve(ok({ mailboxId: req.data.mailboxId, action: req.data.action, result: 'RESTARTED' as const, skippedReason: null, at: w.clock.wallNowIso() })); });
    await mail.handle('v2.mail.cmd.dlq-redrive', (req) => { seen.push({ subject: 'dlq-redrive', key: req.idempotencyKey, data: req.data }); return Promise.resolve(ok({ outcome: 'REDRIVEN' as const, errorCode: null, detailCode: null })); });
    const mailboxId = w.ids.next();
    expect(await new BusRecoveryCommands(w.commands, w.ids).recoverMailbox({ mailboxId, action: 'RESTART_WATCHER', reason: 'IMAP_SESSION_DOWN', key: `heal:mail.imap-session:${mailboxId}:RESTART_WATCHER:none:1` })).toEqual({ ok: true, value: undefined });
    expect(await new BusDlqRedriver(w.commands, w.ids).redrive('mail', { stream: 'V2_MAIL', seq: 7 }, 'op-key-1')).toEqual({ ok: true, value: { outcome: 'REDRIVEN', errorCode: null, detailCode: null } });
    expect(seen).toEqual([
      { subject: 'recover-mailbox', key: `heal:mail.imap-session:${mailboxId}:RESTART_WATCHER:none:1`, data: { mailboxId, action: 'RESTART_WATCHER', reason: 'IMAP_SESSION_DOWN' } },
      { subject: 'dlq-redrive', key: 'op-key-1', data: { stream: 'V2_MAIL', seq: 7 } },
    ]);

    const business = w.ids.next();
    await mail.handle('v2.mail.q.mailboxes', () => Promise.resolve(ok({ mailboxes: [{
      id: business, role: 'BUSINESS' as const, address: 'shop@example.com', displayName: 'Shop', status: 'ACTIVE' as const, probesMailboxId: null,
      probeCounterpartAddress: 'probe@example.org', smtp: { host: 'smtp.example.com', port: 587, secure: false, user: 'shop@example.com' },
      imap: { host: 'imap.example.com', port: 993, secure: true, user: 'shop@example.com' }, inboundPolicy: 'ALL_SENDERS' as const, paused: null,
      verifiedAt: null, authResultsPresent: null, hasCredentials: true, createdAt: w.clock.wallNowIso(), updatedAt: w.clock.wallNowIso(),
    }] })));
    await conversation.handle('v2.conversation.q.accounts', () => Promise.resolve(ok({ accounts: [] })));
    await phone.handle('v2.phone.q.accounts', () => Promise.resolve(ok({ accounts: [], registrations: [], versions: [] })));
    const targets = new BusProbeTargets(w.commands, w.ids);
    expect(await targets.email()).toEqual({ ok: true, value: { business: { mailboxId: business, address: 'shop@example.com', smtpHost: 'smtp.example.com', aiEnabled: false }, probeAddress: 'probe@example.org' } });
    expect(await targets.phone('WHATSAPP')).toEqual({ ok: true, value: { business: null, probe: null } });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/adapters/outbound/bus`   Expected: FAIL with `Cannot find module './bus-publishers.adapter' from 'src/adapters/outbound/bus/bus-adapters.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/adapters/outbound/bus/command-ports.adapter.ts`:

```ts
import type { CallContext, CommandBus } from '@jeeta/bus';
import { domainError, err, ok, type IdGenerator, type Result } from '@jeeta/kernel';
import type { Actor, AppError, DlqRedriveResponse, StreamName } from '@jeeta/contracts';
import type { DlqRedriver } from '../../../application/ports/dlq.port';
import type { ProbeTargets } from '../../../application/ports/probe-targets.port';
import type { RecoveryCommands } from '../../../application/ports/recovery.port';

const HEAL: Actor = { kind: 'system', id: 'monitor:heal' };
const TARGETS: Actor = { kind: 'system', id: 'monitor:targets' };
const REDRIVE: Actor = { kind: 'system', id: 'monitor:dlq' };
const ctx = (ids: IdGenerator, actor: Actor, idempotencyKey: string | null): CallContext => ({ correlationId: ids.next(), causationId: null, actor, idempotencyKey });

/** L1 recovery of spec §9.5 over the CommandBus (v2.mail.cmd.recover-mailbox, v2.phone.cmd.device-recover). The key is
 *  the use case's `heal:<checkId>:<action>:<incident>:<n>`, so a retried attempt is answered from the stored reply. */
export class BusRecoveryCommands implements RecoveryCommands {
  constructor(private readonly bus: CommandBus, private readonly ids: IdGenerator) {}

  async recoverMailbox(input: { mailboxId: string; action: 'RESTART_WATCHER'; reason: string; key: string }): Promise<Result<void, AppError>> {
    const r = await this.bus.send('v2.mail.cmd.recover-mailbox', { mailboxId: input.mailboxId, action: input.action, reason: input.reason }, ctx(this.ids, HEAL, input.key));
    return r.ok ? ok(undefined) : r;
  }

  async recoverDevice(input: { deviceId: string; rung: 'RECONNECT_ADB' | 'WAKE_SCREEN' | 'RESTART_UI_AUTOMATION' | 'RESTART_APP'; appAccountId: string | null; reason: string; key: string }): Promise<Result<void, AppError>> {
    const r = await this.bus.send('v2.phone.cmd.device-recover', { deviceId: input.deviceId, rung: input.rung, appAccountId: input.appAccountId, reason: input.reason }, ctx(this.ids, HEAL, input.key));
    return r.ok ? ok(undefined) : r;
  }
}

/** v2.<service>.cmd.dlq-redrive (§5.4): the monitor reads no stream itself (D105); the owning service redrives. */
export class BusDlqRedriver implements DlqRedriver {
  constructor(private readonly bus: CommandBus, private readonly ids: IdGenerator) {}

  redrive(service: 'mail' | 'conversation' | 'agent' | 'phone', req: { stream: string; seq: number }, key: string): Promise<Result<DlqRedriveResponse, AppError>> {
    const data = { stream: req.stream as StreamName, seq: req.seq };
    const c = ctx(this.ids, REDRIVE, key);
    switch (service) {
      case 'mail': return this.bus.send('v2.mail.cmd.dlq-redrive', data, c);
      case 'conversation': return this.bus.send('v2.conversation.cmd.dlq-redrive', data, c);
      case 'agent': return this.bus.send('v2.agent.cmd.dlq-redrive', data, c);
      case 'phone': return this.bus.send('v2.phone.cmd.dlq-redrive', data, c);
    }
  }
}

/**
 * Probe targets (contracts §6.6(e) probe-targets.port.ts) from v2.mail.q.mailboxes, v2.phone.q.accounts and
 * v2.conversation.q.accounts. The BUSINESS account of a channel is the ACTIVE one of role BUSINESS; its AI switch is the
 * conversation's channel account with the same kind, role and address; the probe is the counterpart of role PROBE.
 */
export class BusProbeTargets implements ProbeTargets {
  constructor(private readonly bus: CommandBus, private readonly ids: IdGenerator) {}

  private async aiEnabled(kind: 'EMAIL' | 'WHATSAPP' | 'INSTAGRAM', address: string): Promise<Result<boolean, AppError>> {
    const r = await this.bus.send('v2.conversation.q.accounts', {}, ctx(this.ids, TARGETS, null));
    if (!r.ok) return r;
    const a = r.value.accounts.find((x) => x.kind === kind && x.role === 'BUSINESS' && x.status === 'ACTIVE' && x.address.value.toLowerCase() === address.toLowerCase());
    return ok(a?.aiEnabled ?? false);
  }

  async email(): Promise<Result<{ business: { mailboxId: string; address: string; smtpHost: string | null; aiEnabled: boolean } | null; probeAddress: string | null }, AppError>> {
    const r = await this.bus.send('v2.mail.q.mailboxes', { role: null, includeRemoved: false }, ctx(this.ids, TARGETS, null));
    if (!r.ok) return r;
    const b = r.value.mailboxes.find((m) => m.role === 'BUSINESS' && m.status === 'ACTIVE');
    if (b === undefined) return ok({ business: null, probeAddress: null });
    const ai = await this.aiEnabled('EMAIL', b.address);
    if (!ai.ok) return ai;
    return ok({ business: { mailboxId: b.id, address: b.address, smtpHost: b.smtp?.host ?? null, aiEnabled: ai.value }, probeAddress: b.probeCounterpartAddress });
  }

  async phone(channel: 'WHATSAPP' | 'INSTAGRAM'): Promise<Result<{ business: { appAccountId: string; deviceId: string; identity: string; aiEnabled: boolean } | null; probe: { appAccountId: string; identity: string } | null }, AppError>> {
    const r = await this.bus.send('v2.phone.q.accounts', { includeRemoved: false }, ctx(this.ids, TARGETS, null));
    if (!r.ok) return r;
    const live = r.value.accounts.filter((a) => a.channel === channel && a.removedAt === null);
    const b = live.find((a) => a.role === 'BUSINESS');
    const p = live.find((a) => a.role === 'PROBE' && (b === undefined || a.id === b.probeCounterpartId || a.probeCounterpartId === b.id));
    if (b === undefined) return ok({ business: null, probe: p === undefined ? null : { appAccountId: p.id, identity: p.identity.value } });
    const ai = await this.aiEnabled(channel, b.identity.value);
    if (!ai.ok) return ai;
    return ok({
      business: { appAccountId: b.id, deviceId: b.deviceId, identity: b.identity.value, aiEnabled: ai.value },
      probe: p === undefined ? null : { appAccountId: p.id, identity: p.identity.value },
    });
  }
}

export const busUnavailable = (why: string): AppError => domainError('BUS_UNAVAILABLE', `bus not available: ${why}`, { retriable: true });
export const failed = <T>(why: string): Result<T, AppError> => err(busUnavailable(why));
```

`v2/services/monitor/src/adapters/outbound/bus/bus-publishers.adapter.ts`:

```ts
import type { MessageBus } from '@jeeta/bus';
import { ok, type Clock, type IdGenerator, type Result, type Scheduler, type TimerHandle } from '@jeeta/kernel';
import { makeEvent, parseEvent, type AppError, type DlqRecord, type EventData, type MonitorSnapshot } from '@jeeta/contracts';
import type { BestEffortEvents, LivePublisher } from '../../../application/ports/best-effort-events.port';
import type { DlqPublisher } from '../../../application/ports/dlq.port';
import { failed } from './command-ports.adapter';

/** The advisory copies of D106 on v2.sys.dlq.monitor (03-A1 publishDeadLetter; Nats-Msg-Id "<consumer>:<seq>"). */
export class BusDlqPublisher implements DlqPublisher {
  constructor(private readonly bus: MessageBus) {}

  async publish(record: DlqRecord): Promise<Result<void, AppError>> {
    try {
      await this.bus.publishDeadLetter(record);
      return ok(undefined);
    } catch {
      return failed('dead-letter publish failed');
    }
  }
}

/** v2.monitor.live (core NATS, last state wins; contracts §6.6(g)). Never throws, never blocks the tick. */
export class BusLivePublisher implements LivePublisher {
  constructor(private readonly bus: MessageBus) {}

  publish(snapshot: MonitorSnapshot): void {
    try {
      this.bus.publishLive(snapshot);
    } catch {
      // the next tick publishes a newer snapshot
    }
  }
}

type MonitorEvent = 'monitor.check-state-changed' | 'monitor.incident-opened' | 'monitor.incident-closed' | 'monitor.probe-run-finished' | 'monitor.alert-sent';
export const EVENT_QUEUE_MAX = 1_000;
export const EVENT_RETRY_MS = 5_000;

/**
 * The monitor's five events (contracts §6.6(d)): no outbox — published best-effort after the alert, from a bounded
 * in-memory queue (EVENT_QUEUE_MAX, the oldest dropped first), in order, retried every EVENT_RETRY_MS while the bus
 * refuses. An event whose data fails its EVENTS schema is dropped and counted (a bug, never sent half-formed).
 */
export class QueuedEventPublisher implements BestEffortEvents {
  private readonly queue: Array<ReturnType<typeof makeEvent>> = [];
  private draining = false;
  private retryTimer: TimerHandle | null = null;
  private droppedTotal = 0;
  private invalidTotal = 0;

  constructor(private readonly d: { bus: MessageBus; clock: Clock; ids: IdGenerator; scheduler: Scheduler; tenantId: string; warn: (msg: string, f?: Record<string, unknown>) => void }) {}

  publish(type: MonitorEvent, data: unknown, correlationId: string | null): void {
    const id = this.d.ids.next();
    const event = makeEvent(type, data as EventData<MonitorEvent>, {
      id, occurredAt: this.d.clock.wallNowIso(), tenantId: this.d.tenantId, correlationId: correlationId ?? id, causationId: null,
      actor: { kind: 'system', id: type === 'monitor.probe-run-finished' ? 'monitor:probe' : 'monitor:supervisor' },   // contracts §6.6(d)
    });
    if (!parseEvent(JSON.parse(JSON.stringify(event))).ok) {
      this.invalidTotal += 1;
      this.d.warn('monitor event failed its schema; dropped', { type });
      return;
    }
    this.queue.push(event);
    if (this.queue.length > EVENT_QUEUE_MAX) { this.queue.shift(); this.droppedTotal += 1; }
    void this.drain();
  }

  stats(): { queued: number; droppedTotal: number; invalidTotal: number } {
    return { queued: this.queue.length, droppedTotal: this.droppedTotal, invalidTotal: this.invalidTotal };
  }

  /** Resolves when the queue is empty or the bus refused (the retry is then scheduled). */
  async drain(): Promise<void> {
    if (this.draining) return;
    this.draining = true;
    try {
      while (this.queue.length > 0) {
        const head = this.queue[0];
        if (head === undefined) break;
        try {
          await this.d.bus.publishEvent(head, { msgId: head.id });
        } catch {
          this.scheduleRetry();
          return;
        }
        this.queue.shift();
      }
    } finally {
      this.draining = false;
    }
  }

  stop(): void {
    this.retryTimer?.cancel();
    this.retryTimer = null;
  }

  private scheduleRetry(): void {
    if (this.retryTimer !== null) return;
    this.retryTimer = this.d.scheduler.setTimeout(() => { this.retryTimer = null; void this.drain(); }, EVENT_RETRY_MS);
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/adapters/outbound/bus`   Expected: PASS, 4 tests (over plan 01b's real `InMemoryBus`, whose admission validates every request and reply against its schema).

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/adapters/outbound/bus
git commit -m "feat(v2-monitor): bus adapters for recovery, redrive, targets, advisory copies, the live board and events"
```


---

### Task 24: Inbound adapters — the monitor's subjects, subscriptions, durables, the control poll, the Telegram poll

Spec §7.6 ("Bus yüzeyi"), §9.4 (Telegram acks by long poll); contracts §6.6(c) (twelve subjects here; `set-probe-mailbox` is plan 09's, 03-A6), §6.6(d) (core subscriptions `v2.sys.hb.>`, `v2.sys.hop.>`, the MAX_DELIVERIES advisory; durables `monitor--conversation` and `monitor--mail` gated by `monitor.db`, `monitor--dlq` not gated; `v2-control` keys polled every 1 s), 03-A5 (the monitor's own heartbeat is fed in-process). The handlers only map: the bus has already validated the request, the tenant, the deadline and the step-up flag.

**Files:**
- Create: `v2/services/monitor/src/adapters/inbound/bus/monitor-handlers.ts`, `v2/services/monitor/src/adapters/inbound/bus/monitor-subscriptions.ts`, `v2/services/monitor/src/adapters/inbound/telegram/ack.poller.ts`
- Test: `v2/services/monitor/src/adapters/inbound/bus/monitor-inbound.spec.ts`, `v2/services/monitor/src/adapters/inbound/telegram/ack.poller.spec.ts`

**Interfaces:**
- Consumes: `MessageBus.handle`, `consume`, `consumeDeadLetters`, `subscribeHeartbeats`, `subscribeHops`, `subscribeMaxDeliveries`, `kvPoll`, `type RpcCall`, `type BusSubscription`, `type ConsumerSubscription` from `@jeeta/bus` (plan 01b, contracts §3.3); every use case of Tasks 14–18 (one class per `use-cases/<kebab>.use-case.ts` file), `AlertChannelRegistry` (`application/alert-channel-registry.ts`), `type MonitorQueries` and `createMonitorQueries` (`application/monitor-queries.ts`, Task 18); `type Sleeper` from `@jeeta/kernel`.
- Produces: `commandContext(req: RequestEnvelope<unknown>, call: RpcCall): CommandContext`, `interface MonitorHandlerDeps { bus; ack; maintenance; runProbe; testAlert; setChannel; redrive; queries: MonitorQueries }` (the query handlers call `d.queries.<name>.execute(…)`), `registerMonitorHandlers(d: MonitorHandlerDeps): Promise<BusSubscription[]>`; `interface SubscriptionDeps`, `interface MonitorSubscriptions { core: BusSubscription[]; consumers: ConsumerSubscription[] }`, `CONTROL_POLL_MS` (1000), `subscribeMonitor(d: SubscriptionDeps): Promise<MonitorSubscriptions>`; `class TelegramAckPoller { constructor(d: { poll: PollTelegramAcksUseCase; sleeper: Sleeper; monotonicMs: () => number; idleMs?: number }); start(); lastProgressMs(): number; stop(): Promise<void> }`.

- [ ] **Step 1: Write the failing tests**

`v2/services/monitor/src/adapters/inbound/bus/monitor-inbound.spec.ts`:

```ts
import { InMemoryBus, InMemoryBusNetwork } from '@jeeta/bus';
import { BusCommandClient } from '@jeeta/bus-nats';
import { probeCadenceMs, type DlqRecord, type ProbeDepth, type ProbeKind } from '@jeeta/contracts';
import { InMemoryAuditLog, InMemoryUnitOfWork } from '@jeeta/persistence';
import { FakeChannelFactory } from '../../../../test/fakes/alert-channels.fake';
import { InMemoryMonitorConfigStore } from '../../../../test/fakes/history.fake';
import { SERVICES, TEST_TENANT, check, makeHarness } from '../../../../test/fakes/monitor-harness';
import { FakeDlqPublisher, FakeDlqRedriver, FakeSealer, RecordingLive } from '../../../../test/fakes/world.fake';
import { AlertChannelRegistry } from '../../../application/alert-channel-registry';
import { createMonitorQueries } from '../../../application/monitor-queries';
import { AckIncidentUseCase } from '../../../application/use-cases/ack-incident.use-case';
import { BuildSnapshotUseCase } from '../../../application/use-cases/build-snapshot.use-case';
import { CollectHopUseCase } from '../../../application/use-cases/collect-hop.use-case';
import { CopyMaxDeliveriesAdvisoryUseCase } from '../../../application/use-cases/copy-max-deliveries-advisory.use-case';
import { IndexDlqRecordUseCase } from '../../../application/use-cases/index-dlq-record.use-case';
import { NotifyAttentionUseCase } from '../../../application/use-cases/notify-attention.use-case';
import { RecordMarkerMissingUseCase } from '../../../application/use-cases/record-marker-missing.use-case';
import { RedriveDlqUseCase } from '../../../application/use-cases/redrive-dlq.use-case';
import { RequestProbeRunUseCase } from '../../../application/use-cases/request-probe-run.use-case';
import { RunProbeUseCase } from '../../../application/use-cases/run-probe.use-case';
import { SetAlertChannelUseCase } from '../../../application/use-cases/set-alert-channel.use-case';
import { SetMaintenanceUseCase } from '../../../application/use-cases/set-maintenance.use-case';
import { TestAlertUseCase } from '../../../application/use-cases/test-alert.use-case';
import { WatchControlUseCase } from '../../../application/use-cases/watch-control.use-case';
import { registerMonitorHandlers } from './monitor-handlers';
import { subscribeMonitor } from './monitor-subscriptions';

const cadenceOf = (k: ProbeKind, d: ProbeDepth) => probeCadenceMs(k, d, 'workspace');
const OPERATOR = { kind: 'operator' as const, id: '0192d000-0000-7000-8000-00000000aaaa', stepUpAt: 0 };

async function wire() {
  const h = makeHarness();
  const network = new InMemoryBusNetwork();
  const bus = (service: 'monitor' | 'gateway' | 'mail') => new InMemoryBus({ service, tenantId: TEST_TENANT, clock: h.clock, scheduler: h.clock, network });
  const monitor = bus('monitor');
  const uow = new InMemoryUnitOfWork();
  const audit = new InMemoryAuditLog();
  const config = new InMemoryMonitorConfigStore();
  const factory = new FakeChannelFactory();
  const sealer = new FakeSealer();
  const registry = new AlertChannelRegistry({ state: h.state, factory, sealer, tenantId: TEST_TENANT, warn: () => undefined });
  const scenarios = new Map();
  const run = new RunProbeUseCase({ state: h.state, clock: h.clock, ids: h.ids, scheduler: h.clock, scenarios, writeBehind: h.writeBehind, events: h.events, onPassed: () => undefined });
  const ackDeps = { state: h.state, clock: h.clock, ids: h.ids, writeBehind: h.writeBehind, saveUrgent: () => undefined };
  const index = new IndexDlqRecordUseCase({ state: h.state, clock: h.clock, saveNow: () => Promise.resolve() });
  await registerMonitorHandlers({
    bus: monitor, queries: createMonitorQueries({ state: h.state, history: h.history, tenantId: TEST_TENANT, cadenceOf }),
    ack: new AckIncidentUseCase(ackDeps), maintenance: new SetMaintenanceUseCase({ state: h.state, clock: h.clock, ids: h.ids, uow, audit, config }),
    runProbe: new RequestProbeRunUseCase({ state: h.state, clock: h.clock, ids: h.ids, uow, audit, run, scenarios }),
    testAlert: new TestAlertUseCase({ state: h.state, clock: h.clock, ids: h.ids, uow, audit, router: h.router }),
    setChannel: new SetAlertChannelUseCase({ state: h.state, clock: h.clock, ids: h.ids, uow, audit, config, factory, sealer, registry, saveNow: () => Promise.resolve() }),
    redrive: new RedriveDlqUseCase({ state: h.state, clock: h.clock, ids: h.ids, uow, audit, redriver: new FakeDlqRedriver(), saveNow: () => Promise.resolve() }),
  });
  await subscribeMonitor({
    bus: monitor, dbUp: () => true, warn: () => undefined, ingest: h.ingest, hops: new CollectHopUseCase({ state: h.state, clock: h.clock, ids: h.ids, tenantId: TEST_TENANT, writeBehind: h.writeBehind }),
    advisory: new CopyMaxDeliveriesAdvisoryUseCase({ clock: h.clock, publisher: new FakeDlqPublisher(), index }), dlq: index,
    attention: new NotifyAttentionUseCase({ state: h.state, clock: h.clock, tenantId: TEST_TENANT, uow, notify: () => undefined }),
    marker: new RecordMarkerMissingUseCase({ state: h.state, clock: h.clock, tenantId: TEST_TENANT, uow }), control: new WatchControlUseCase({ state: h.state }),
  });
  const gateway = new BusCommandClient(bus('gateway'), { tenantId: TEST_TENANT, ids: h.ids, clock: h.clock, sleeper: h.clock });
  const call = { correlationId: h.ids.next(), causationId: null, actor: OPERATOR };
  return { h, monitor, bus, gateway, call, snapshot: new BuildSnapshotUseCase({ state: h.state, clock: h.clock, busConnected: () => true, cadenceOf, scenarios, live: new RecordingLive() }) };
}

describe('inbound bus adapters (contracts §6.6(c), (d))', () => {
  it('the gateway reads the snapshot and acks an incident over the bus; a repeat of the key answers the same', async () => {
    const w = await wire();
    await w.h.seconds(61);
    await w.h.seconds(7, SERVICES.filter((s) => s !== 'mail'));
    w.snapshot.execute();
    const snap = await w.gateway.send('v2.monitor.q.snapshot', {}, { ...w.call, idempotencyKey: null });
    expect(snap.ok && snap.value.incidents.map((i) => i.rootCheckId)).toEqual(['monitor.heartbeat:mail']);
    const id = w.h.state.incidents.unresolved()[0]?.id ?? '';
    const ack = (key: string) => w.gateway.send('v2.monitor.cmd.ack-incident', { incidentId: id, note: null }, { ...w.call, idempotencyKey: key });
    const first = await ack('op-ack-1');
    expect(first).toMatchObject({ ok: true, value: { state: 'ACKED', ackSource: 'CONSOLE' } });
    expect(await ack('op-ack-1')).toEqual(first);
    expect(await w.gateway.send('v2.monitor.cmd.ack-incident', { incidentId: w.h.ids.next(), note: null }, { ...w.call, idempotencyKey: 'op-ack-2' }))
      .toMatchObject({ ok: false, error: { code: 'MONITOR_INCIDENT_NOT_FOUND' } });
  });
  it('heartbeats of other services are ingested, the monitor\'s own copy is ignored; dead letters reach the index', async () => {
    const w = await wire();
    const mail = w.bus('mail');
    mail.publishHeartbeat({ service: 'mail', instance: 'mail:9', version: '0.1.0', startedAt: w.h.clock.wallNowIso(), seq: 0, at: w.h.clock.wallNowIso(), checks: [check('mail.db', 'up', w.h.clock.wallNowIso())] });
    expect(w.h.state.beats.get('mail')?.instance).toBe('mail:9');
    w.monitor.publishHeartbeat({ service: 'monitor', instance: 'monitor:1', version: '0.1.0', startedAt: w.h.clock.wallNowIso(), seq: 0, at: w.h.clock.wallNowIso(), checks: [check('monitor.db', 'down', w.h.clock.wallNowIso())] });
    expect(w.h.state.checks.get('monitor.db')).toBeUndefined();
    const record: DlqRecord = { source: 'advisory', service: 'conversation', consumer: 'conversation--mail', stream: 'V2_MAIL', seq: 3, subject: null, errorCode: 'MAX_DELIVERIES', detailCode: null, deliveryCount: 20, failedAt: w.h.clock.wallNowIso() };
    await w.monitor.publishDeadLetter(record);
    await w.monitor.settle();
    expect(w.h.state.dlq.counts().unredriven).toBe(1);
  });
});
```

`v2/services/monitor/src/adapters/inbound/telegram/ack.poller.spec.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import type { PollTelegramAcksUseCase } from '../../../application/use-cases/poll-telegram-acks.use-case';
import { TelegramAckPoller } from './ack.poller';

describe('TelegramAckPoller (spec §9.4: long poll, outbound only)', () => {
  it('polls again at once after a long poll, waits idleMs after a quick one, stops on stop()', async () => {
    const clock = new FakeClock();
    const calls: number[] = [];
    let slow = true;
    const poll = { execute: async () => { calls.push(clock.monotonicMs()); if (slow) await clock.sleep(2_000); } } as unknown as PollTelegramAcksUseCase;
    const poller = new TelegramAckPoller({ poll, sleeper: clock, monotonicMs: () => clock.monotonicMs(), idleMs: 5_000 });
    poller.start();
    await clock.advance(2_000);
    await clock.advance(2_000);
    expect(calls).toEqual([0, 2_000, 4_000]);
    slow = false;
    await clock.advance(2_000);                                       // the third (slow) poll ends at 6 000; the fourth is quick
    await clock.advance(4_999);
    expect(calls).toEqual([0, 2_000, 4_000, 6_000]);
    await clock.advance(1);
    expect(calls).toEqual([0, 2_000, 4_000, 6_000, 11_000]);
    expect(poller.lastProgressMs()).toBe(11_000);
    const stopped = poller.stop();
    await clock.advance(5_000);
    await stopped;
    expect(calls).toHaveLength(5);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/adapters/inbound/bus src/adapters/inbound/telegram`   Expected: FAIL with `Cannot find module './monitor-handlers' from 'src/adapters/inbound/bus/monitor-inbound.spec.ts'` and `Cannot find module './ack.poller' from 'src/adapters/inbound/telegram/ack.poller.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/adapters/inbound/bus/monitor-handlers.ts`:

```ts
import type { BusSubscription, MessageBus, RpcCall } from '@jeeta/bus';
import type { RequestEnvelope } from '@jeeta/contracts';
import type { MonitorQueries } from '../../../application/monitor-queries';
import type { CommandContext } from '../../../application/use-case-context';
import type { AckIncidentUseCase } from '../../../application/use-cases/ack-incident.use-case';
import type { RedriveDlqUseCase } from '../../../application/use-cases/redrive-dlq.use-case';
import type { RequestProbeRunUseCase } from '../../../application/use-cases/request-probe-run.use-case';
import type { SetAlertChannelUseCase } from '../../../application/use-cases/set-alert-channel.use-case';
import type { SetMaintenanceUseCase } from '../../../application/use-cases/set-maintenance.use-case';
import type { TestAlertUseCase } from '../../../application/use-cases/test-alert.use-case';

export interface MonitorHandlerDeps {
  bus: MessageBus;
  ack: AckIncidentUseCase; maintenance: SetMaintenanceUseCase; runProbe: RequestProbeRunUseCase; testAlert: TestAlertUseCase;
  setChannel: SetAlertChannelUseCase; redrive: RedriveDlqUseCase; queries: MonitorQueries;
}

/** The admitted request as a command context (contracts §3.3 RpcCall; §9.3). The bus has already checked the schema,
 *  the tenant, the deadline and the step-up flag (requiresStepUp) before the handler runs. */
export function commandContext(req: RequestEnvelope<unknown>, call: RpcCall): CommandContext {
  return {
    tenantId: req.tenantId, actor: req.actor, correlationId: req.correlationId, causationId: req.causationId,
    idempotencyKey: req.idempotencyKey ?? req.id, command: call.command, stepUpAt: call.stepUpAt,
  };
}

/**
 * The monitor's subjects of contracts §6.6(c) — every one but v2.monitor.cmd.set-probe-mailbox, which plan 09 adds with
 * the e-mail probe (03-A6). A handler only maps: the use case decides, the bus validates the reply.
 */
export function registerMonitorHandlers(d: MonitorHandlerDeps): Promise<BusSubscription[]> {
  const { bus } = d;
  return Promise.all([
    bus.handle('v2.monitor.cmd.ack-incident', (req) => Promise.resolve(d.ack.execute(req.data, { actor: req.actor, idempotencyKey: req.idempotencyKey ?? req.id, correlationId: req.correlationId }))),
    bus.handle('v2.monitor.cmd.set-maintenance', (req, call) => d.maintenance.execute(req.data, commandContext(req, call))),
    bus.handle('v2.monitor.cmd.run-probe', (req, call) => d.runProbe.execute(req.data, commandContext(req, call))),
    bus.handle('v2.monitor.cmd.test-alert', (req, call) => d.testAlert.execute(req.data, commandContext(req, call))),
    bus.handle('v2.monitor.cmd.set-alert-channel', (req, call) => d.setChannel.execute(req.data, commandContext(req, call))),
    bus.handle('v2.monitor.cmd.dlq-redrive', (req, call) => d.redrive.execute(req.data, commandContext(req, call))),
    bus.handle('v2.monitor.q.snapshot', () => Promise.resolve(d.queries.snapshot.execute())),
    bus.handle('v2.monitor.q.incidents', (req) => d.queries.incidents.execute(req.data)),
    bus.handle('v2.monitor.q.probe-runs', (req) => d.queries.probeRuns.execute(req.data)),
    bus.handle('v2.monitor.q.timeline', (req) => d.queries.timeline.execute(req.data)),
    bus.handle('v2.monitor.q.dlq', (req) => Promise.resolve(d.queries.dlq.execute(req.data))),
    bus.handle('v2.monitor.q.alert-channels', () => Promise.resolve(d.queries.alertChannels.execute())),
  ]);
}
```

`v2/services/monitor/src/adapters/inbound/bus/monitor-subscriptions.ts`:

```ts
import type { BusSubscription, ConsumerSubscription, MessageBus } from '@jeeta/bus';
import type { EventData, EventEnvelope } from '@jeeta/contracts';
import type { CollectHopUseCase } from '../../../application/use-cases/collect-hop.use-case';
import type { CopyMaxDeliveriesAdvisoryUseCase } from '../../../application/use-cases/copy-max-deliveries-advisory.use-case';
import type { IndexDlqRecordUseCase } from '../../../application/use-cases/index-dlq-record.use-case';
import type { IngestHeartbeatUseCase } from '../../../application/use-cases/ingest-heartbeat.use-case';
import type { NotifyAttentionUseCase } from '../../../application/use-cases/notify-attention.use-case';
import type { RecordMarkerMissingUseCase } from '../../../application/use-cases/record-marker-missing.use-case';
import type { WatchControlUseCase } from '../../../application/use-cases/watch-control.use-case';

export interface SubscriptionDeps {
  bus: MessageBus; dbUp: () => boolean;
  ingest: IngestHeartbeatUseCase; hops: CollectHopUseCase; advisory: CopyMaxDeliveriesAdvisoryUseCase; dlq: IndexDlqRecordUseCase;
  attention: NotifyAttentionUseCase; marker: RecordMarkerMissingUseCase; control: WatchControlUseCase;
  warn: (msg: string, f?: Record<string, unknown>) => void;
}
export interface MonitorSubscriptions { core: BusSubscription[]; consumers: ConsumerSubscription[] }

const CONTROL_KEYS = ['sendsHalted', 'aiMode', 'metaRiskAccepted'] as const;
export const CONTROL_POLL_MS = 1_000;

/**
 * Contracts §6.6(d) inbound: the core subscriptions (v2.sys.hb.>, v2.sys.hop.>, the MAX_DELIVERIES advisory), the three
 * durables and the v2-control poll. The monitor's own heartbeat is fed in-process by the tick (03-A5), so a copy of it
 * from NATS is ignored. monitor--conversation and monitor--mail pull only while monitor.db is up (consumed_events);
 * monitor--dlq is not gated (D237: memory + state.json, acked after the save).
 */
export async function subscribeMonitor(d: SubscriptionDeps): Promise<MonitorSubscriptions> {
  const core = await Promise.all([
    d.bus.subscribeHeartbeats((hb) => { if (hb.service !== 'monitor') d.ingest.execute(hb); }),
    d.bus.subscribeHops((mark) => d.hops.execute(mark)),
    d.bus.subscribeMaxDeliveries((a) => { void d.advisory.execute(a).catch(() => d.warn('advisory copy failed', { consumer: a.consumer })); }),
    ...CONTROL_KEYS.map((key) => d.bus.kvPoll('v2-control', key, CONTROL_POLL_MS, (entry) => d.control.apply(key, entry === null ? null : entry.value))),
  ]);
  const consumers = await Promise.all([
    d.bus.consume('monitor--conversation', async (event) => {
      if (event.type !== 'conversation.attention-requested') return 'skip';
      await d.attention.execute(event as EventEnvelope<'conversation.attention-requested', EventData<'conversation.attention-requested'>>);
      return undefined;
    }, { gate: d.dbUp }),
    d.bus.consume('monitor--mail', async (event) => {
      if (event.type !== 'mail.probe-marker-missing') return 'skip';
      await d.marker.execute(event as EventEnvelope<'mail.probe-marker-missing', EventData<'mail.probe-marker-missing'>>);
      return undefined;
    }, { gate: d.dbUp }),
    d.bus.consumeDeadLetters((record) => d.dlq.execute(record)),
  ]);
  return { core, consumers };
}
```

`v2/services/monitor/src/adapters/inbound/telegram/ack.poller.ts`:

```ts
import type { Sleeper } from '@jeeta/kernel';
import type { PollTelegramAcksUseCase } from '../../../application/use-cases/poll-telegram-acks.use-case';

/**
 * Spec §9.4 acks without a tunnel: one getUpdates long poll (50 s) after another, outbound only. A failed or empty
 * poll waits `idleMs` before the next (no hot loop while Telegram is unreachable or not configured).
 */
export class TelegramAckPoller {
  private readonly ac = new AbortController();
  private loop: Promise<void> | null = null;
  private lastProgress = 0;

  constructor(private readonly d: { poll: PollTelegramAcksUseCase; sleeper: Sleeper; monotonicMs: () => number; idleMs?: number }) {}

  start(): void {
    if (this.loop !== null) return;
    this.loop = this.run();
  }

  lastProgressMs(): number {
    return this.lastProgress;
  }

  async stop(): Promise<void> {
    this.ac.abort();
    await this.loop?.catch(() => undefined);
    this.loop = null;
  }

  private async run(): Promise<void> {
    while (!this.ac.signal.aborted) {
      const started = this.d.monotonicMs();
      try {
        await this.d.poll.execute(this.ac.signal);
      } catch {
        // the use case never throws by contract; a programming error must not end the loop
      }
      this.lastProgress = this.d.monotonicMs();
      if (this.d.monotonicMs() - started < 1_000) {
        try { await this.d.sleeper.sleep(this.d.idleMs ?? 5_000, this.ac.signal); } catch { return; }
      }
    }
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/adapters/inbound/bus src/adapters/inbound/telegram`   Expected: PASS, 3 tests.

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/adapters/inbound/bus services/monitor/src/adapters/inbound/telegram
git commit -m "feat(v2-monitor): bus handlers, subscriptions, durables, the control poll and the Telegram long poll"
```


---

### Task 25: `GET /snapshot` and the SSE stream

Spec §7.7 (the gateway reads the snapshot over HTTP while its bus is down), §12.5 (`update.sh` waits for `green`); contracts §6.6(g) (no auth, compose network and host loopback only; `Cache-Control: no-store`; `retry: 2000` first, then one frame per tick `id: <bootId>-<seq>` / `event: snapshot` / `data: <MonitorSnapshot>`, the current state at once on connect, `Last-Event-ID` ignored, last state wins for a slow client, more than `MONITOR_SNAPSHOT_STREAM_MAX_CLIENTS` → 503). NestJS appears only here and in the composition root (spec §6.1).

**Files:**
- Create: `v2/services/monitor/src/adapters/inbound/http/snapshot-hub.ts`, `v2/services/monitor/src/adapters/inbound/http/snapshot.controller.ts`
- Test: `v2/services/monitor/src/adapters/inbound/http/snapshot.controller.spec.ts`

**Interfaces:**
- Consumes: `Controller`, `Get`, `Header`, `Inject`, `Res`, `ServiceUnavailableException` from `@nestjs/common` 11.2.7; `Test` from `@nestjs/testing` 11.2.7; `type MonitorSnapshot` from `@jeeta/contracts`; `LivePublisher` (Task 13).
- Produces: `frameOf(s: MonitorSnapshot): string`, `class SnapshotHub implements LivePublisher { constructor(maxClients: number); publish(s); current(): MonitorSnapshot | null; clientCount(): number; attach(res: ServerResponse): boolean; closeAll(): void }`, `class FanOutLivePublisher implements LivePublisher { constructor(targets: readonly LivePublisher[]) }`; `SNAPSHOT_HUB` (injection token), `class SnapshotController` (`GET /snapshot`, `GET /snapshot/stream`).

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/adapters/inbound/http/snapshot.controller.spec.ts`:

```ts
import 'reflect-metadata';
import { Test } from '@nestjs/testing';
import type { INestApplication } from '@nestjs/common';
import type { MonitorSnapshot } from '@jeeta/contracts';
import { SNAPSHOT_HUB, SnapshotController } from './snapshot.controller';
import { SnapshotHub } from './snapshot-hub';

const snap = (seq: number): MonitorSnapshot => ({ bootId: '0192d000-0000-7000-8000-000000000001', seq } as unknown as MonitorSnapshot);
let app: INestApplication;
let base: string;
let hub: SnapshotHub;

beforeEach(async () => {
  hub = new SnapshotHub(2);
  const mod = await Test.createTestingModule({ controllers: [SnapshotController], providers: [{ provide: SNAPSHOT_HUB, useValue: hub }] }).compile();
  app = mod.createNestApplication();
  await app.listen(0, '127.0.0.1');
  base = await app.getUrl();
});
afterEach(async () => { hub.closeAll(); await app.close(); });

async function readUntil(reader: ReadableStreamDefaultReader<Uint8Array>, needle: string): Promise<string> {
  let text = '';
  const decoder = new TextDecoder();
  while (!text.includes(needle)) {
    const { value, done } = await reader.read();
    if (done) break;
    text += decoder.decode(value);
  }
  return text;
}

describe('GET /snapshot and /snapshot/stream (contracts §6.6(g))', () => {
  it('serves the latest snapshot with no-store; 503 before the first tick', async () => {
    expect((await fetch(`${base}/snapshot`)).status).toBe(503);
    hub.publish(snap(1));
    const res = await fetch(`${base}/snapshot`);
    expect([res.status, res.headers.get('cache-control')]).toEqual([200, 'no-store']);
    expect(await res.json()).toEqual(snap(1));
  });
  it('streams retry: 2000, the current state at once, then each new state; the client over the limit gets 503', async () => {
    hub.publish(snap(1));
    const ac = new AbortController();
    const res = await fetch(`${base}/snapshot/stream`, { signal: ac.signal });
    expect(res.headers.get('content-type')).toBe('text/event-stream');
    const reader = (res.body as ReadableStream<Uint8Array>).getReader();
    const first = await readUntil(reader, '"seq":1');
    expect(first.startsWith('retry: 2000\n\n')).toBe(true);
    expect(first).toContain('id: 0192d000-0000-7000-8000-000000000001-1\nevent: snapshot\ndata: ');
    hub.publish(snap(2));
    expect(await readUntil(reader, '"seq":2')).toContain('-2\nevent: snapshot');
    const second = await fetch(`${base}/snapshot/stream`, { signal: ac.signal });
    expect(second.status).toBe(200);
    const third = await fetch(`${base}/snapshot/stream`);
    expect(third.status).toBe(503);
    expect(hub.clientCount()).toBe(2);
    ac.abort();
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/adapters/inbound/http`   Expected: FAIL with `Cannot find module './snapshot.controller' from 'src/adapters/inbound/http/snapshot.controller.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/adapters/inbound/http/snapshot-hub.ts`:

```ts
import type { ServerResponse } from 'node:http';
import type { MonitorSnapshot } from '@jeeta/contracts';
import type { LivePublisher } from '../../../application/ports/best-effort-events.port';

/** One SSE frame (contracts §6.6(g)): every frame is the whole state, so Last-Event-ID is ignored. */
export function frameOf(s: MonitorSnapshot): string {
  return `id: ${s.bootId}-${s.seq}\nevent: snapshot\ndata: ${JSON.stringify(s)}\n\n`;
}

/** A slow client never queues: while a write waits for 'drain', the newest frame replaces an unsent one. */
class StreamClient {
  private pending: string | null = null;
  private waiting = false;

  constructor(private readonly res: ServerResponse) {}

  offer(frame: string): void {
    if (this.waiting) { this.pending = frame; return; }
    if (this.res.write(frame)) return;
    this.waiting = true;
    this.res.once('drain', () => {
      this.waiting = false;
      const next = this.pending;
      this.pending = null;
      if (next !== null) this.offer(next);
    });
  }

  end(): void {
    this.res.end();
  }
}

/**
 * The HTTP side of the live board (contracts §6.6(g)): the latest snapshot for GET /snapshot and the SSE fan-out of
 * GET /snapshot/stream, bounded by MONITOR_SNAPSHOT_STREAM_MAX_CLIENTS. Fed by the tick as a LivePublisher.
 */
export class SnapshotHub implements LivePublisher {
  private latest: MonitorSnapshot | null = null;
  private readonly clients = new Set<StreamClient>();

  constructor(private readonly maxClients: number) {}

  publish(snapshot: MonitorSnapshot): void {
    this.latest = snapshot;
    const frame = frameOf(snapshot);
    for (const c of this.clients) c.offer(frame);
  }

  current(): MonitorSnapshot | null {
    return this.latest;
  }

  clientCount(): number {
    return this.clients.size;
  }

  /** false = full (the controller answers 503). Writes `retry: 2000` and the current snapshot at once. */
  attach(res: ServerResponse): boolean {
    if (this.clients.size >= this.maxClients) return false;
    res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-store', connection: 'keep-alive', 'x-accel-buffering': 'no' });
    res.write('retry: 2000\n\n');
    const client = new StreamClient(res);
    this.clients.add(client);
    res.on('close', () => { this.clients.delete(client); });
    if (this.latest !== null) client.offer(frameOf(this.latest));
    return true;
  }

  closeAll(): void {
    for (const c of this.clients) c.end();
    this.clients.clear();
  }
}

/** The tick publishes once; the bus (v2.monitor.live) and the HTTP hub both get it. */
export class FanOutLivePublisher implements LivePublisher {
  constructor(private readonly targets: readonly LivePublisher[]) {}
  publish(snapshot: MonitorSnapshot): void {
    for (const t of this.targets) t.publish(snapshot);
  }
}
```

`v2/services/monitor/src/adapters/inbound/http/snapshot.controller.ts`:

```ts
import type { ServerResponse } from 'node:http';
import { Controller, Get, Header, Inject, Res, ServiceUnavailableException } from '@nestjs/common';
import type { MonitorSnapshot } from '@jeeta/contracts';
import { SnapshotHub } from './snapshot-hub';

export const SNAPSHOT_HUB = Symbol('SNAPSHOT_HUB');

/** GET /snapshot and GET /snapshot/stream (contracts §6.6(g)): read-only, no auth (compose network and host loopback
 *  only). The only NestJS code of the monitor besides the platform module (spec §6.1: NestJS at the edge). */
@Controller()
export class SnapshotController {
  constructor(@Inject(SNAPSHOT_HUB) private readonly hub: SnapshotHub) {}

  @Get('snapshot')
  @Header('Cache-Control', 'no-store')
  snapshot(): MonitorSnapshot {
    const s = this.hub.current();
    if (s === null) throw new ServiceUnavailableException();   // only before start() built the first snapshot (03-A6)
    return s;
  }

  @Get('snapshot/stream')
  stream(@Res() res: ServerResponse): void {
    if (this.hub.attach(res)) return;
    res.writeHead(503, { 'cache-control': 'no-store' });          // contracts §6.6(g): over MONITOR_SNAPSHOT_STREAM_MAX_CLIENTS
    res.end();
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/adapters/inbound/http`   Expected: PASS, 2 tests (a real Nest 11 app on a loopback port).

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/adapters/inbound/http
git commit -m "feat(v2-monitor): GET /snapshot and the last-state-wins SSE stream"
```


---

### Task 26: The composition root — the HealthRegistry checks, the wiring, the Nest module, the process entry

Spec §6.1 (the composition root is the only place that binds ports to adapters; `process.env` only in `composition/config.ts`), §6.4 (watchdog, shutdown budget, a client that never closes), §7.6 (start and alert without Postgres and NATS; tickers, never `@Cron`), §9.2 (the 1 s heartbeat on `v2.sys.hb.monitor`: its own view, 03-A5); contracts §3.5 "Composition order", §6.6(e) (tickers: `monitor.tick` 1 s, `monitor.probe-scheduler` 1 s, `monitor.flush` 1 s, `monitor.rollup` 60 s, `monitor.alert-channel-check` `ALERT_CHANNEL_CHECK_MS`, `monitor.targets` `TARGETS_REFRESH_MS`, `monitor.digest` 60 s, `monitor.prune` hourly), §6.6(f), (h) "Samplers" (cadence / timeout per check), §9.3 (`configureMonitorApp(config, overrides?)`), D216 (`shortRef` = first 6 hex of sha256(id), upper case).

**Files:**
- Create: `v2/services/monitor/src/composition/monitor-checks.ts`, `v2/services/monitor/src/composition/wiring.ts`, `v2/services/monitor/src/composition/app.module.ts`, `v2/services/monitor/src/composition/main.ts`
- Test: `v2/services/monitor/src/composition/monitor-checks.spec.ts`

**Interfaces:**
- Consumes: from `@jeeta/platform` (plan 01b, contracts §3.5): `HealthRegistry` (`define<V>(spec: CheckSpec<V>)`, `start()`, `stop()`, `evaluateAll(): HeartbeatCheck[]`, `stateOf(name)`), `type CheckSpec`, `type SampleOutcome`, `type Evaluation`, `registerStandardChecks(opts): { dbUp: () => boolean }`, `ClockStepDetector`, `GracefulShutdown`, `ProcessWatchdog`, `PlatformModule.forRoot(opts)`, `MetricsRegistry`, `startTicker(opts): Ticker`, `createLogger`, `readSecretFile`, `readSecretFileBytes`, `loadConfig`, `bootstrapService`; from `@jeeta/bus-nats`: `createNatsBus(opts): NatsMessageBus`, `HeartbeatPublisher`, `BusCommandClient`; from `@jeeta/persistence-pg`: `PrismaUnitOfWork`, `PgConsumedEvents`, `PgProcessedCommands`, `PgAuditLog`, `pgPing`, `probeFreshPg`; from `@jeeta/crypto`: `createSecretBox`, `parseKeyRing`, `sha256Hex`; from `@jeeta/kernel`: `SystemClock`, `RealScheduler`, `RealSleeper`, `UuidV7Generator`; `CONSUMERS`, `HOST_JOBS`, `TCP_PORTS`, `checkCatalogEntry`, `probeCadenceMs`, `MONITOR_TICK_MS`, `ALERT_CHANNEL_CHECK_MS`, `TARGETS_REFRESH_MS`, `HEARTBEAT_INTERVAL_MS` from `@jeeta/contracts`; `createPrismaClient(connectionString, { max, schema? })` (Task 2; contracts §9.2, D82); every adapter and use case of Tasks 13–25 (one class per use-case file), `AlertChannelRegistry`, `createMonitorQueries`, `RecheckAlertIndependenceUseCase` (03-A12).
- Produces: `HTTP_READY_SERVICES`, `MONITORED_PORTS`, `interface CheckTargets { port(p: TcpPortDef): { host; port }; readyUrl(service): string }`, `composeTargets`, `class SharedRead<V>`, `fromResult(r): Outcome<V>`, `interface MonitorCheckDeps`, `defineMonitorChecks(d: MonitorCheckDeps): void`, `parseTargets(list: string)` (`monitor-checks.ts`); `interface MonitorAppOverrides { clock?; scheduler?; sleeper?; ids?; bus?; logger?; channelFactory?; targets?; prismaSchema?: string; scenarios? }`, `interface MonitorApp { config; logger; registry; state; bus; prisma; hub; shutdown; watchdog; appModule; start(): Promise<void>; stop(): Promise<void> }`, `configureMonitorApp(config: MonitorEnv, overrides?: MonitorAppOverrides): Promise<MonitorApp>` (`wiring.ts`); `monitorAppModule(platform: DynamicModule, hub: SnapshotHub): Type<unknown>` (`app.module.ts`); `dist/composition/main.js` (no `prismaSchema`: it binds Prisma to `public` with `createPrismaClient(url, { max: DB_POOL_MAX })` and parses no `search_path` from the URL in `DATABASE_URL_FILE`, so plan 04's console e2e runs it against a plain `postgresql://…/e2e_monitor` URL).

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/composition/monitor-checks.spec.ts`:

```ts
import { CONSUMERS, HOST_JOBS, checkCatalogEntry } from '@jeeta/contracts';
import { FakeClock, ok } from '@jeeta/kernel';
import type { CheckSpec, HealthRegistry, SampleOutcome } from '@jeeta/platform';
import { MonitorState } from '../application/monitor-state';
import type { HostJobsReader } from '../application/ports/host-jobs.port';
import type { HostMetricsReader, HttpProber, NatsMonitorClient, TcpProber } from '../application/ports/samplers.port';
import { HTTP_READY_SERVICES, MONITORED_PORTS, SharedRead, composeTargets, defineMonitorChecks, parseTargets } from './monitor-checks';

/** Captures define() calls; the real HealthRegistry (plan 01b) runs the samplers and applies staleness. */
class CapturingRegistry {
  readonly specs = new Map<string, CheckSpec<unknown>>();
  define<V>(spec: CheckSpec<V>) { this.specs.set(spec.name, spec as CheckSpec<unknown>); return { record: () => undefined, remove: () => undefined }; }
}
const signal = new AbortController().signal;

function setup() {
  const clock = new FakeClock();
  const state = new MonitorState('0192d000-0000-7000-8000-000000000001', clock.wallNow(), 0, { nextId: () => '0192d000-0000-7000-8000-000000000002', refOf: () => 'ABCDEF' });
  const registry = new CapturingRegistry();
  const tcp: TcpProber = { connect: (host, port) => Promise.resolve(port === 5432 ? { ok: true, latencyMs: 1, errorCode: null } : { ok: false, latencyMs: null, errorCode: 'CONNECT_REFUSED' }) };
  const http: HttpProber = { get: () => Promise.resolve({ ok: true, latencyMs: 2, errorCode: null, status: 200, body: null }) };
  let jszCalls = 0;
  const nats: NatsMonitorClient = {
    healthz: () => Promise.resolve({ ok: true, latencyMs: 1, errorCode: null }),
    consumers: () => { jszCalls += 1; return Promise.resolve(ok([{ stream: 'V2_MAIL', consumer: 'monitor--mail', numPending: 1500, numAckPending: 0, numRedelivered: 0, ackFloorStreamSeq: 3 }])); },
  };
  const host: HostMetricsReader = {
    disk: (p) => Promise.resolve(ok({ usedPct: p === '/a' ? 70 : 91, freeBytes: 1 })), memory: () => Promise.resolve(ok({ usedPct: 50 })),
    temperatureC: () => Promise.resolve(ok(null)), timeSynced: () => Promise.resolve(ok(true)),
  };
  const jobs: HostJobsReader = { read: () => Promise.resolve(ok([{ job: 'backup-logical', status: 'invalid' as const }])) };
  defineMonitorChecks({
    registry: registry as unknown as HealthRegistry, state, clock, startedMs: clock.wallNow().getTime(), targets: composeTargets,
    tcp, http, nats, host, jobs, diskPaths: ['/a', '/b'], networkTargets: parseTargets('1.1.1.1:53,8.8.8.8:53'),
  });
  return { registry, clock, jszCalls: () => jszCalls };
}
const run = async (spec: CheckSpec<unknown> | undefined): Promise<ReturnType<CheckSpec<unknown>['evaluate']>> => {
  if (spec === undefined) throw new Error('check not defined');
  const src = spec.source;
  if (src.kind === 'push') throw new Error('no push sources here');
  const value = src.kind === 'sampler' ? await src.sample(signal) : src.read();
  return spec.evaluate({ ok: true, value } as SampleOutcome<unknown>, { sampleAgeMs: 0, cadenceMs: spec.cadenceMs, clockStepSuppressed: false });
};

describe('the monitor HealthRegistry checks (contracts §6.6(f), (h) "Samplers"; 03-A5)', () => {
  it('defines every sampler check with its catalog cadence; only monitor.tick counts for readiness', () => {
    const { registry } = setup();
    const names = [...registry.specs.keys()];
    expect(names).toEqual(expect.arrayContaining([
      'monitor.tick', 'monitor.nats', 'monitor.disk', 'monitor.disk-critical', 'monitor.memory', 'monitor.host-temp', 'monitor.host-network', 'monitor.time-sync',
      ...MONITORED_PORTS.map((p) => `monitor.tcp:${p.name}`), ...HTTP_READY_SERVICES.map((s) => `monitor.http-ready:${s}`),
      ...CONSUMERS.map((c) => `monitor.js-consumer:${c.name}`), ...HOST_JOBS.map((j) => `monitor.host-job:${j}`),
    ]));
    expect(MONITORED_PORTS.map((p) => p.name).sort()).toEqual(['agent-http', 'auth-http', 'conversation-http', 'gateway-http', 'mail-http', 'nats-client', 'nats-monitor', 'postgres']);
    for (const spec of registry.specs.values()) expect([spec.name, spec.cadenceMs, spec.tier]).toEqual([spec.name, checkCatalogEntry(spec.name)?.cadenceMs, checkCatalogEntry(spec.name)?.tier]);
    expect([...registry.specs.values()].filter((s) => s.readiness).map((s) => s.name)).toEqual(['monitor.tick']);
  });
  it('evaluates through the domain functions: refused port down, worst disk path, consumer backlog, invalid job file', async () => {
    const { registry, jszCalls } = setup();
    expect(await run(registry.specs.get('monitor.tcp:postgres'))).toMatchObject({ state: 'up' });
    expect(await run(registry.specs.get('monitor.tcp:nats-client'))).toMatchObject({ state: 'down', detail: 'CONNECT_REFUSED' });
    expect(await run(registry.specs.get('monitor.disk'))).toMatchObject({ state: 'down', metrics: { usedPct: 91 } });
    expect(await run(registry.specs.get('monitor.disk-critical'))).toMatchObject({ state: 'down' });
    expect(await run(registry.specs.get('monitor.js-consumer:monitor--mail'))).toMatchObject({ state: 'down', detail: 'BACKLOG' });
    expect(await run(registry.specs.get('monitor.js-consumer:monitor--conversation'))).toMatchObject({ state: 'down', detail: 'CONSUMER_MISSING' });
    expect(jszCalls()).toBe(1);                                                     // one /jsz for every consumer check
    expect(await run(registry.specs.get('monitor.host-temp'))).toMatchObject({ state: 'unknown', detail: 'NO_SENSOR' });
    expect(await run(registry.specs.get('monitor.host-job:backup-logical'))).toMatchObject({ state: 'down', detail: 'INVALID_STATUS_FILE' });
    expect(await run(registry.specs.get('monitor.host-network'))).toMatchObject({ state: 'down', detail: 'ALL_TARGETS_FAILED' });
  });
  it('SharedRead hands one in-flight read to every caller inside its window', async () => {
    let t = 0;
    let reads = 0;
    const s = new SharedRead(() => { reads += 1; return Promise.resolve(reads); }, 500, () => t);
    expect([await s.get(signal), await s.get(signal)]).toEqual([1, 1]);
    t = 500;
    expect(await s.get(signal)).toBe(2);
  });
  it('the compose targets are the network host and container port of the ports table', () => {
    const mail = MONITORED_PORTS.find((p) => p.name === 'mail-http');
    expect(mail && composeTargets.port(mail)).toEqual({ host: 'mail', port: 4120 });
    expect(composeTargets.readyUrl('gateway')).toBe('http://gateway:4100/health/ready');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/composition/monitor-checks.spec.ts`   Expected: FAIL with `Cannot find module './monitor-checks' from 'src/composition/monitor-checks.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/composition/monitor-checks.ts`:

```ts
import { CONSUMERS, HOST_JOBS, TCP_PORTS, type AppError, type HostJobName, type TcpPortDef } from '@jeeta/contracts';
import type { Clock, Result } from '@jeeta/kernel';
import type { Evaluation as PlatformEvaluation, HealthRegistry, SampleOutcome } from '@jeeta/platform';
import type { MonitorState } from '../application/monitor-state';
import type { HostJobsReader } from '../application/ports/host-jobs.port';
import type { HostMetricsReader, HttpProber, NatsMonitorClient, ProbeOutcome, TcpProber } from '../application/ports/samplers.port';
import {
  ConsumerProgress, evalDisk, evalHostJob, evalHostNetwork, evalHostTemp, evalHttpReady, evalJsConsumer, evalMemory, evalReach,
  evalTimeSync, type ConsumerReading, type Evaluation, type HostJobReading, type Outcome,
} from '../domain/checks/sampler-evaluators';

/** Contracts §6.6(h) "Samplers": the services whose /health/ready the monitor reads. */
export const HTTP_READY_SERVICES = ['gateway', 'auth', 'mail', 'conversation', 'agent'] as const;
/** The ports the monitor probes itself: watchedBy 'monitor' on the compose network (phone-owned ports are not probed). */
export const MONITORED_PORTS: readonly TcpPortDef[] = TCP_PORTS.filter((p) => p.watchedBy === 'monitor' && p.networkHost !== null && p.containerPort !== null);

export interface CheckTargets {
  /** Where `monitor.tcp:<name>` connects; default `<networkHost>:<containerPort>` (tests point it at loopback ports). */
  port(p: TcpPortDef): { host: string; port: number };
  /** `monitor.http-ready:<service>`; default `http://<networkHost>:<containerPort>/health/ready`. */
  readyUrl(service: (typeof HTTP_READY_SERVICES)[number]): string;
}
export const composeTargets: CheckTargets = {
  port: (p) => ({ host: p.networkHost ?? '127.0.0.1', port: p.containerPort ?? p.hostPort }),
  readyUrl: (service) => {
    const p = TCP_PORTS.find((x) => x.owner === service && x.probe === 'http');
    return `http://${p?.networkHost ?? service}:${p?.containerPort ?? 0}${p?.httpPath ?? '/health/ready'}`;
  },
};

/** One IO read shared by the checks of one cadence (12 js-consumer checks share one /jsz; disk + disk-critical; the
 *  host jobs): within `maxAgeMs` of the last start every caller gets the same promise. */
export class SharedRead<V> {
  private last: { atMono: number; value: Promise<V> } | null = null;
  constructor(private readonly read: (signal: AbortSignal) => Promise<V>, private readonly maxAgeMs: number, private readonly now: () => number) {}
  get(signal: AbortSignal): Promise<V> {
    const t = this.now();
    if (this.last !== null && t - this.last.atMono < this.maxAgeMs) return this.last.value;
    const value = this.read(signal);
    this.last = { atMono: t, value };
    return value;
  }
}

const errorCodeOf = (e: AppError): string => (typeof e.details?.['errorCode'] === 'string' ? (e.details['errorCode'] as string) : e.code);
export const fromResult = <V>(r: Result<V, AppError>): Outcome<V> => (r.ok ? { ok: true, value: r.value } : { ok: false, error: errorCodeOf(r.error) });
/** A sampler that returns an Outcome never throws; a registry-level failure (TIMEOUT) and an inner failure look the same. */
const flat = <V>(o: SampleOutcome<Outcome<V>>): Outcome<V> => (o.ok ? o.value : o);
const asPlatform = (e: Evaluation): PlatformEvaluation => e;

export interface MonitorCheckDeps {
  registry: HealthRegistry; state: MonitorState; clock: Clock; startedMs: number; targets: CheckTargets;
  tcp: TcpProber; http: HttpProber; nats: NatsMonitorClient; host: HostMetricsReader; jobs: HostJobsReader;
  diskPaths: readonly string[]; networkTargets: ReadonlyArray<{ host: string; port: number }>;
}

/**
 * Contract addition 03-A5: the monitor's HealthRegistry checks — monitor.tick (readiness, memory) and every IO sampler
 * of contracts §6.6(h) with its cadence / timeout. Each evaluator is the pure domain function of
 * sampler-evaluators.ts. (monitor.db, monitor.bus, monitor.clock-step come from registerStandardChecks.)
 */
export function defineMonitorChecks(d: MonitorCheckDeps): void {
  const { registry: r, clock } = d;
  const mono = (): number => clock.monotonicMs();

  r.define({
    name: 'monitor.tick', tier: 'K1', readiness: true, cadenceMs: 1_000,
    source: { kind: 'memory', read: () => d.state.ticks.evaluate(mono()) },
    evaluate: (o) => (o.ok
      ? { state: o.value.state, detail: o.value.state === 'down' ? 'TICK_LAG' : null, metrics: o.value.metrics, ref: null }
      : { state: 'unknown', detail: o.error, metrics: {}, ref: null }),
  });

  for (const p of MONITORED_PORTS) {
    const t = d.targets.port(p);
    r.define<ProbeOutcome>({
      name: `monitor.tcp:${p.name}`, tier: 'K1', readiness: false, cadenceMs: 1_000,
      source: { kind: 'sampler', timeoutMs: 500, sample: (signal) => d.tcp.connect(t.host, t.port, 500, signal) },
      evaluate: (o) => asPlatform(evalReach(o)),
    });
  }

  for (const service of HTTP_READY_SERVICES) {
    const url = d.targets.readyUrl(service);
    r.define({
      name: `monitor.http-ready:${service}`, tier: 'K1', readiness: false, cadenceMs: 1_000,
      source: { kind: 'sampler', timeoutMs: 800, sample: (signal: AbortSignal) => d.http.get(url, 800, signal) },
      evaluate: (o) => asPlatform(evalHttpReady(o)),
    });
  }

  r.define<ProbeOutcome>({
    name: 'monitor.nats', tier: 'K1', readiness: false, cadenceMs: 1_000,
    source: { kind: 'sampler', timeoutMs: 800, sample: (signal) => d.nats.healthz(800, signal) },
    evaluate: (o) => asPlatform(evalReach(o)),
  });

  const progress = new ConsumerProgress();
  const jsz = new SharedRead<Outcome<Map<string, ConsumerReading>>>(async (signal) => {
    const rows = fromResult(await d.nats.consumers(800, signal));
    return rows.ok ? { ok: true, value: progress.observe(rows.value, mono()) } : rows;
  }, 500, mono);
  for (const c of CONSUMERS) {
    r.define<Outcome<ConsumerReading | null>>({
      name: `monitor.js-consumer:${c.name}`, tier: 'K1', readiness: false, cadenceMs: 1_000,
      source: { kind: 'sampler', timeoutMs: 800, sample: async (signal) => { const o = await jsz.get(signal); return o.ok ? { ok: true, value: o.value.get(c.name) ?? null } : o; } },
      evaluate: (o) => asPlatform(evalJsConsumer(flat(o))),
    });
  }

  const disk = new SharedRead<Outcome<{ usedPct: number; freeBytes: number }>>(async () => {
    let worst: { usedPct: number; freeBytes: number } | null = null;
    for (const path of d.diskPaths) {
      const one = fromResult(await d.host.disk(path));
      if (!one.ok) return one;
      if (worst === null || one.value.usedPct > worst.usedPct) worst = one.value;
    }
    return worst === null ? { ok: false, error: 'NO_DISK_PATHS' } : { ok: true, value: worst };
  }, 500, mono);
  for (const [name, threshold] of [['monitor.disk', 80], ['monitor.disk-critical', 90]] as const) {
    r.define<Outcome<{ usedPct: number; freeBytes: number }>>({
      name, tier: 'K1', readiness: false, cadenceMs: 1_000,
      source: { kind: 'sampler', timeoutMs: 800, sample: (signal) => disk.get(signal) },
      evaluate: (o) => asPlatform(evalDisk(flat(o), threshold)),
    });
  }

  r.define<Outcome<{ usedPct: number }>>({
    name: 'monitor.memory', tier: 'K1', readiness: false, cadenceMs: 1_000,
    source: { kind: 'sampler', timeoutMs: 800, sample: async () => fromResult(await d.host.memory()) },
    evaluate: (o) => asPlatform(evalMemory(flat(o))),
  });
  r.define<Outcome<number | null>>({
    name: 'monitor.host-temp', tier: 'K1', readiness: false, cadenceMs: 1_000,
    source: { kind: 'sampler', timeoutMs: 800, sample: async () => fromResult(await d.host.temperatureC()) },
    evaluate: (o) => asPlatform(evalHostTemp(flat(o))),
  });
  r.define<Outcome<ProbeOutcome[]>>({
    name: 'monitor.host-network', tier: 'K1', readiness: false, cadenceMs: 5_000,
    source: { kind: 'sampler', timeoutMs: 2_000, sample: async (signal) => ({ ok: true, value: await Promise.all(d.networkTargets.map((t) => d.tcp.connect(t.host, t.port, 2_000, signal))) }) },
    evaluate: (o) => asPlatform(evalHostNetwork(flat(o))),
  });
  r.define<Outcome<boolean | null>>({
    name: 'monitor.time-sync', tier: 'K1', readiness: false, cadenceMs: 1_000,
    source: { kind: 'sampler', timeoutMs: 500, sample: async () => fromResult(await d.host.timeSynced()) },
    evaluate: (o) => asPlatform(evalTimeSync(flat(o))),
  });

  type JobRead = Outcome<{ atMs: number; byJob: Map<HostJobName, HostJobReading | 'invalid'> }>;
  const jobs = new SharedRead<JobRead>(async () => {
    const all = fromResult(await d.jobs.read());
    if (!all.ok) return all;
    return { ok: true, value: { atMs: clock.wallNow().getTime(), byJob: new Map(all.value.map((e) => [e.job as HostJobName, e.status])) } };
  }, 30_000, mono);
  for (const job of HOST_JOBS) {
    r.define<JobRead>({
      name: `monitor.host-job:${job}`, tier: 'K2', readiness: false, cadenceMs: 60_000,
      source: { kind: 'sampler', timeoutMs: 5_000, sample: (signal) => jobs.get(signal) },
      evaluate: (o) => {
        const v = flat(o);
        if (!v.ok) return { state: 'down', detail: v.error, metrics: {}, ref: null };
        return asPlatform(evalHostJob(job, v.value.byJob.get(job) ?? null, v.value.atMs, d.startedMs));
      },
    });
  }
}

/** "host:port,host:port" (MONITOR_NETWORK_TARGETS, already validated by the env schema). */
export function parseTargets(list: string): Array<{ host: string; port: number }> {
  return list.split(',').map((t) => {
    const i = t.lastIndexOf(':');
    return { host: t.slice(0, i), port: Number(t.slice(i + 1)) };
  });
}
```

`v2/services/monitor/src/composition/wiring.ts`:

```ts
import { hostname } from 'node:os';
import { join } from 'node:path';
import type { Type } from '@nestjs/common';
import {
  RealScheduler, RealSleeper, SystemClock, UuidV7Generator, type Clock, type IdGenerator, type Scheduler, type Sleeper,
} from '@jeeta/kernel';
import { ALERT_CHANNEL_CHECK_MS, HEARTBEAT_INTERVAL_MS, MONITOR_TICK_MS, TARGETS_REFRESH_MS, probeCadenceMs, type ProbeDepth, type ProbeKind } from '@jeeta/contracts';
import type { BusSubscription, ConsumerSubscription, MessageBus } from '@jeeta/bus';
import { BusCommandClient, HeartbeatPublisher, createNatsBus, type NatsMessageBus } from '@jeeta/bus-nats';
import { PgAuditLog, PgConsumedEvents, PgProcessedCommands, PrismaUnitOfWork, pgPing, probeFreshPg } from '@jeeta/persistence-pg';
import {
  ClockStepDetector, GracefulShutdown, HealthRegistry, MetricsRegistry, PlatformModule, ProcessWatchdog, createLogger, readSecretFile,
  readSecretFileBytes, registerStandardChecks, startTicker, type Logger, type Ticker,
} from '@jeeta/platform';
import { createSecretBox, parseKeyRing, sha256Hex } from '@jeeta/crypto';
import { MonitorState } from '../application/monitor-state';
import type { AlertChannelFactory } from '../application/ports/alert-channel.port';
import type { ProbeScenario } from '../application/ports/probe-scenario.port';
import { ownHeartbeatChecks } from '../application/state-mapping';
import { AlertChannelRegistry } from '../application/alert-channel-registry';
import { createMonitorQueries } from '../application/monitor-queries';
import { AckIncidentUseCase, type AckDeps } from '../application/use-cases/ack-incident.use-case';
import { AttemptRecoveryUseCase } from '../application/use-cases/attempt-recovery.use-case';
import { BuildSnapshotUseCase } from '../application/use-cases/build-snapshot.use-case';
import { CheckAlertChannelsUseCase } from '../application/use-cases/check-alert-channels.use-case';
import { CollectHopUseCase } from '../application/use-cases/collect-hop.use-case';
import { CopyMaxDeliveriesAdvisoryUseCase } from '../application/use-cases/copy-max-deliveries-advisory.use-case';
import { EvaluateTickUseCase } from '../application/use-cases/evaluate-tick.use-case';
import { FlushRollupsUseCase } from '../application/use-cases/flush-rollups.use-case';
import { IndexDlqRecordUseCase } from '../application/use-cases/index-dlq-record.use-case';
import { IngestHeartbeatUseCase } from '../application/use-cases/ingest-heartbeat.use-case';
import { NotifyAttentionUseCase } from '../application/use-cases/notify-attention.use-case';
import { PingDeadmanUseCase } from '../application/use-cases/ping-deadman.use-case';
import { PollTelegramAcksUseCase } from '../application/use-cases/poll-telegram-acks.use-case';
import { PruneHistoryUseCase } from '../application/use-cases/prune-history.use-case';
import { RecheckAlertIndependenceUseCase } from '../application/use-cases/recheck-alert-independence.use-case';
import { RecordMarkerMissingUseCase } from '../application/use-cases/record-marker-missing.use-case';
import { RedriveDlqUseCase } from '../application/use-cases/redrive-dlq.use-case';
import { RefreshTargetsUseCase } from '../application/use-cases/refresh-targets.use-case';
import { RequestProbeRunUseCase } from '../application/use-cases/request-probe-run.use-case';
import { RestoreStateUseCase } from '../application/use-cases/restore-state.use-case';
import { AlertRouter } from '../application/use-cases/route-alerts.use-case';
import { RunProbeUseCase } from '../application/use-cases/run-probe.use-case';
import { SaveLocalStateUseCase } from '../application/use-cases/save-local-state.use-case';
import { ScheduleProbesUseCase } from '../application/use-cases/schedule-probes.use-case';
import { SendDailyDigestUseCase } from '../application/use-cases/send-daily-digest.use-case';
import { SetAlertChannelUseCase } from '../application/use-cases/set-alert-channel.use-case';
import { SetMaintenanceUseCase } from '../application/use-cases/set-maintenance.use-case';
import { TestAlertUseCase } from '../application/use-cases/test-alert.use-case';
import { WatchControlUseCase } from '../application/use-cases/watch-control.use-case';
import { WriteBehind } from '../application/write-behind';
import { registerMonitorHandlers } from '../adapters/inbound/bus/monitor-handlers';
import { subscribeMonitor, type MonitorSubscriptions } from '../adapters/inbound/bus/monitor-subscriptions';
import { FanOutLivePublisher, SnapshotHub } from '../adapters/inbound/http/snapshot-hub';
import { TelegramAckPoller } from '../adapters/inbound/telegram/ack.poller';
import { HttpAlertChannelFactory } from '../adapters/outbound/alert-channel.factory';
import { BusDlqPublisher, BusLivePublisher, QueuedEventPublisher } from '../adapters/outbound/bus/bus-publishers.adapter';
import { BusDlqRedriver, BusProbeTargets, BusRecoveryCommands } from '../adapters/outbound/bus/command-ports.adapter';
import { SecretBoxSealer } from '../adapters/outbound/crypto/secret-sealer.adapter';
import { FsLocalStateFile } from '../adapters/outbound/fs/local-state.file';
import { FsSpool } from '../adapters/outbound/fs/spool.file';
import { FsStartsFile } from '../adapters/outbound/fs/starts.file';
import { PgMonitorConfigStore } from '../adapters/outbound/persistence/config-store.pg';
import { PgMonitorHistoryStore } from '../adapters/outbound/persistence/history-store.pg';
import { createPrismaClient, type PrismaClient } from '../adapters/outbound/persistence/prisma-client';
import { DirHostJobsReader } from '../adapters/outbound/samplers/host-jobs.reader';
import { ProcHostMetricsReader } from '../adapters/outbound/samplers/host-metrics.reader';
import { FetchHttpProber } from '../adapters/outbound/samplers/http-prober';
import { HttpNatsMonitorClient } from '../adapters/outbound/samplers/nats-monitor.client';
import { NetTcpProber } from '../adapters/outbound/samplers/tcp-prober';
import { monitorAppModule } from './app.module';
import type { MonitorEnv } from './config';
import { composeTargets, defineMonitorChecks, parseTargets, type CheckTargets } from './monitor-checks';

export interface MonitorAppOverrides {
  clock?: Clock;
  scheduler?: Scheduler;
  sleeper?: Sleeper;
  ids?: IdGenerator;
  /** An InMemoryBus (tests without NATS); default createNatsBus. */
  bus?: MessageBus;
  logger?: Logger;
  /** The component tests' fake Telegram / GreenMail; default HttpAlertChannelFactory. */
  channelFactory?: AlertChannelFactory;
  /** Where the samplers look (component tests use loopback ports); default the compose network. */
  targets?: CheckTargets;
  /** Component tests only: the per-suite schema the Prisma client is bound to (contracts §9.2, D82); production passes none. */
  prismaSchema?: string;
  /** Probe scenarios by kind: none in this plan (plan 09 adds EMAIL, plans 12 and 13 the phone kinds). */
  scenarios?: ReadonlyMap<ProbeKind, ProbeScenario>;
}

export interface MonitorApp {
  readonly config: MonitorEnv;
  readonly logger: Logger;
  readonly registry: HealthRegistry;
  readonly state: MonitorState;
  readonly bus: MessageBus;
  readonly prisma: PrismaClient;
  readonly hub: SnapshotHub;
  readonly shutdown: GracefulShutdown;
  readonly watchdog: ProcessWatchdog;
  /** The Nest module of the HTTP edge: /health/*, /metrics (PlatformModule) and /snapshot, /snapshot/stream. */
  readonly appModule: Type<unknown>;
  /** Restores the model, then serves the subjects and starts the samplers, the tickers, the Telegram poll and the heartbeat. */
  start(): Promise<void>;
  /** Stops everything start() started and closes the bus and the database (tests; main uses GracefulShutdown). */
  stop(): Promise<void>;
}

/**
 * The composition root of the monitor (spec §6.1, §7.6; contracts §3.5 "Composition order", §9.3): the only place that
 * binds ports to adapters. The monitor starts and alerts without Postgres and without NATS: nothing here awaits either.
 */
export async function configureMonitorApp(config: MonitorEnv, overrides: MonitorAppOverrides = {}): Promise<MonitorApp> {
  const logger = overrides.logger ?? createLogger({ service: 'monitor', version: config.APP_VERSION, level: config.LOG_LEVEL });
  const warn = (msg: string, f?: Record<string, unknown>): void => logger.warn(msg, f);
  const clock = overrides.clock ?? new SystemClock();
  const scheduler = overrides.scheduler ?? new RealScheduler();
  const sleeper = overrides.sleeper ?? new RealSleeper(scheduler);
  const ids = overrides.ids ?? new UuidV7Generator(clock);
  const instance = config.SERVICE_INSTANCE ?? `${hostname()}:${process.pid}`;
  const tenantId = config.TENANT_ID;
  const scenarios = overrides.scenarios ?? new Map<ProbeKind, ProbeScenario>();
  const shutdown = new GracefulShutdown({ service: 'monitor', logger });
  const clockStep = new ClockStepDetector({ clock, scheduler });
  const registry = new HealthRegistry({ service: 'monitor', clock, scheduler, clockStep });

  // ── outbound adapters ──────────────────────────────────────────────────────────────────
  const databaseUrl = readSecretFile(config.DATABASE_URL_FILE);
  const prisma = createPrismaClient(databaseUrl, { max: config.DB_POOL_MAX, ...(overrides.prismaSchema === undefined ? {} : { schema: overrides.prismaSchema }) });
  let nats: NatsMessageBus | null = null;
  if (!overrides.bus) {
    nats = createNatsBus({ service: 'monitor', instance, servers: config.NATS_URL, nkeySeed: readSecretFileBytes(config.NATS_NKEY_SEED_FILE), tenantId, clock, ids, scheduler, logger });
    nats.start();                                                               // never awaited: the monitor runs without NATS
  }
  const bus: MessageBus = overrides.bus ?? (nats as NatsMessageBus);
  const commands = new BusCommandClient(bus, { tenantId, ids, clock, sleeper });
  const history = new PgMonitorHistoryStore(prisma, tenantId);
  const configStore = new PgMonitorConfigStore(prisma);
  const consumed = new PgConsumedEvents(prisma);
  const processed = new PgProcessedCommands(prisma);
  const audit = new PgAuditLog(prisma);
  const uow = new PrismaUnitOfWork(prisma, { consumed, processed, clock });
  const sealer = new SecretBoxSealer(createSecretBox(parseKeyRing(readSecretFile(config.MONITOR_SECRET_KEYS_FILE))));
  const localState = new FsLocalStateFile(join(config.MONITOR_STATE_DIR, 'state.json'), clock);
  const starts = new FsStartsFile(join(config.MONITOR_STATE_DIR, 'starts.json'));
  const spool = await FsSpool.open(join(config.MONITOR_STATE_DIR, 'spool.ndjson'));
  const factory = overrides.channelFactory ?? new HttpAlertChannelFactory({ clock });
  const http = new FetchHttpProber(clock);

  // ── the in-memory model and the use cases ──────────────────────────────────────────────
  const state = new MonitorState(ids.next(), clock.wallNow(), clock.monotonicMs(), {
    nextId: () => ids.next(), refOf: (id) => sha256Hex(id).slice(0, 6).toUpperCase(),            // D216
  });
  const { dbUp } = registerStandardChecks({ service: 'monitor', registry, clockStep, bus, db: { ping: (t) => pgPing(prisma, t) } });
  defineMonitorChecks({
    registry, state, clock, startedMs: clock.wallNow().getTime(), targets: overrides.targets ?? composeTargets,
    tcp: new NetTcpProber(clock), http, nats: new HttpNatsMonitorClient(config.MONITOR_NATS_MONITOR_URL, http),
    host: new ProcHostMetricsReader({ procRoot: '/proc', sysRoot: '/sys', timesyncFlagFile: config.MONITOR_TIMESYNC_FLAG_FILE ?? null }),
    jobs: new DirHostJobsReader(config.MONITOR_JOBS_DIR),
    diskPaths: config.MONITOR_DISK_PATHS.split(','), networkTargets: parseTargets(config.MONITOR_NETWORK_TARGETS),
  });
  const cadenceOf = (k: ProbeKind, d: ProbeDepth): number => probeCadenceMs(k, d, config.MONITOR_PROBE_EMAIL_PROVIDER_CLASS);
  const busConnected = (): boolean => bus.status().connected;
  const writeBehind = new WriteBehind({ history, spool, clock });
  const channels = new AlertChannelRegistry({ state, factory, sealer, tenantId, warn });
  const independence = new RecheckAlertIndependenceUseCase({ state, clock, sealer, registry: channels, tenantId, warn });   // 03-A12
  const events = new QueuedEventPublisher({ bus, clock, ids, scheduler, tenantId, warn });
  const saveLocal = new SaveLocalStateUseCase({ state, clock, file: localState });
  const saveNow = (): Promise<void> => saveLocal.execute(true);
  const saveSoon = (urgent: boolean): void => { void saveLocal.execute(urgent).catch(() => warn('state.json not written')); };
  const router = new AlertRouter({
    state, clock, ids, channels, events, writeBehind, onIncidentChanged: () => saveSoon(true),
    text: { consoleUrl: config.MONITOR_CONSOLE_URL, channelOfAppAccount: (id) => state.targets.apps.get(id)?.channel ?? null, hex6: (v) => sha256Hex(v).slice(0, 6) },
  });
  const hub = new SnapshotHub(config.MONITOR_SNAPSHOT_STREAM_MAX_CLIENTS);
  const snapshot = new BuildSnapshotUseCase({ state, clock, busConnected, cadenceOf, scenarios, live: new FanOutLivePublisher([new BusLivePublisher(bus), hub]) });
  const deadman = new PingDeadmanUseCase({ state, clock, pinger: () => channels.deadmanPinger() });
  const recovery = new AttemptRecoveryUseCase({ state, clock, ids, commands: new BusRecoveryCommands(commands, ids), writeBehind });
  const tick = new EvaluateTickUseCase({
    state, clock, ids, ownChecks: () => registry.evaluateAll(), clockStepSuppressed: () => clockStep.suppressing(), busConnected, cadenceOf,
    deadmanConfigured: () => channels.deadmanPinger() !== null, writeBehind, router, events,
    after: { deadman: () => deadman.onTick(), recovery: () => recovery.onTick(), snapshot: () => { snapshot.execute(); }, saveLocalState: saveSoon },
  });
  const ackDeps: AckDeps = { state, clock, ids, writeBehind, saveUrgent: () => saveSoon(true) };
  const runProbe = new RunProbeUseCase({ state, clock, ids, scheduler, scenarios, writeBehind, events, onPassed: (kind) => deadman.probePassed(kind) });
  const scheduleProbes = new ScheduleProbesUseCase({
    state, clock, ids, scheduler, scenarios, writeBehind, events, onPassed: (kind) => deadman.probePassed(kind),
    run: runProbe, history, tenantId, emailDailyLimit: config.MONITOR_PROBE_EMAIL_DAILY_SEND_LIMIT, cadenceOf,
  });
  const indexDlq = new IndexDlqRecordUseCase({ state, clock, saveNow });
  const restore = new RestoreStateUseCase({ state, clock, sleeper, tenantId, history, config: configStore, localState, starts, spool, warn });
  const housekeeping = {
    digest: new SendDailyDigestUseCase({ state, clock, history, tenantId, timeZone: config.MONITOR_TIMEZONE, hour: config.MONITOR_DIGEST_HOUR, send: (c) => router.digest(c) }),
    prune: new PruneHistoryUseCase({ state, clock, tenantId, history, consumed, processed, audit }),
    rollups: new FlushRollupsUseCase({ state, clock, writeBehind, diskCritical: () => state.stateOf('monitor.disk-critical') === 'down' }),
    targets: new RefreshTargetsUseCase({ state, targets: new BusProbeTargets(commands, ids) }),
    channelCheck: new CheckAlertChannelsUseCase({ state, clock, registry: channels, config: configStore, tenantId }),
  };
  const poller = new TelegramAckPoller({ poll: new PollTelegramAcksUseCase({ ...ackDeps, source: () => channels.telegramAcks() }), sleeper, monotonicMs: () => clock.monotonicMs() });

  // ── supervision ────────────────────────────────────────────────────────────────────────
  const watchdog = new ProcessWatchdog({ logger, clock, scheduler, shutdown });
  if (nats) {
    const natsBus = nats;
    watchdog.registerDependency({ name: 'nats', connected: () => natsBus.status().connected, probeFresh: (t) => natsBus.probeFreshConnection(t) });
  }
  watchdog.registerDependency({ name: 'postgres', connected: () => registry.stateOf('monitor.db') === 'up', probeFresh: (t) => probeFreshPg(databaseUrl, t) });
  const startedAt = clock.wallNow();
  const heartbeat = new HeartbeatPublisher({ bus, checks: () => ownHeartbeatChecks(state), service: 'monitor', instance, version: config.APP_VERSION, startedAt, clock, scheduler });
  watchdog.registerLoop({ name: 'heartbeat', cadenceMs: HEARTBEAT_INTERVAL_MS, lastProgressMs: () => heartbeat.lastProgressMs(), hasPendingWork: () => true, rebuild: () => heartbeat.restart() });

  const platform = PlatformModule.forRoot({ service: 'monitor', version: config.APP_VERSION, startedAt, registry, metrics: new MetricsRegistry('monitor'), watchdog });

  let handlers: BusSubscription[] = [];
  let subs: MonitorSubscriptions = { core: [], consumers: [] };
  let tickers: Array<{ stop(): Promise<void> }> = [];
  /** One supervised ticker (spec §6.4): the watchdog rebuilds a stalled one in place, the registration follows it. */
  const every = (name: string, intervalMs: number, run: () => Promise<unknown> | unknown, runImmediately = false): { stop(): Promise<void> } => {
    const begin = (): Ticker => startTicker({ name, intervalMs, scheduler, clock, logger, runImmediately, run: async () => { await run(); } });
    const holder = { t: begin() };
    watchdog.registerLoop({
      name, cadenceMs: intervalMs, lastProgressMs: () => holder.t.lastProgressMs(), hasPendingWork: () => true,
      rebuild: async () => { await holder.t.stop(); holder.t = begin(); },
    });
    return { stop: () => holder.t.stop() };
  };
  let intakeStopped = false;
  const stopIntake = async (): Promise<void> => {
    if (intakeStopped) return;
    intakeStopped = true;
    await Promise.all([...handlers, ...subs.core, ...subs.consumers].map((s: BusSubscription | ConsumerSubscription) => s.stop()));
  };
  const stopAll = async (): Promise<void> => {
    await stopIntake();
    heartbeat.stop();
    await poller.stop();
    await Promise.all(tickers.map((t) => t.stop()));
    events.stop();
    await router.whenIdle();
    await writeBehind.flush({ dbUp: dbUp(), diskCritical: state.stateOf('monitor.disk-critical') === 'down' });
    await saveNow();
    await registry.stop();
    clockStep.stop();
    hub.closeAll();
  };
  const start = async (): Promise<void> => {
    const restored = await restore.execute();
    logger.info('monitor state restored', { source: restored.source, incidents: state.incidents.unresolved().length });
    channels.rebuild();
    await independence.execute();             // 03-A12: the alert e-mail against the business mailbox (UNCHECKED until mail answers)
    snapshot.execute();                       // the restored state is on GET /snapshot and q.snapshot before anything listens
    clockStep.start();
    registry.start();
    handlers = await registerMonitorHandlers({
      bus, queries: createMonitorQueries({ state, history, tenantId, cadenceOf }),
      ack: new AckIncidentUseCase(ackDeps),
      maintenance: new SetMaintenanceUseCase({ state, clock, ids, uow, audit, config: configStore }),
      runProbe: new RequestProbeRunUseCase({ state, clock, ids, uow, audit, run: runProbe, scenarios }),
      testAlert: new TestAlertUseCase({ state, clock, ids, uow, audit, router }),
      setChannel: new SetAlertChannelUseCase({ state, clock, ids, uow, audit, config: configStore, factory, sealer, registry: channels, saveNow }),
      redrive: new RedriveDlqUseCase({ state, clock, ids, uow, audit, redriver: new BusDlqRedriver(commands, ids), saveNow }),
    });
    subs = await subscribeMonitor({
      bus, dbUp, warn, ingest: new IngestHeartbeatUseCase({ state, clock }), hops: new CollectHopUseCase({ state, clock, ids, tenantId, writeBehind }),
      advisory: new CopyMaxDeliveriesAdvisoryUseCase({ clock, publisher: new BusDlqPublisher(bus), index: indexDlq }), dlq: indexDlq,
      attention: new NotifyAttentionUseCase({ state, clock, tenantId, uow, notify: (a) => { void router.attention(a); } }),
      marker: new RecordMarkerMissingUseCase({ state, clock, tenantId, uow }), control: new WatchControlUseCase({ state }),
    });
    tickers = [
      every('monitor.tick', MONITOR_TICK_MS, () => tick.execute(), true),
      every('monitor.probe-scheduler', 1_000, () => scheduleProbes.execute()),
      every('monitor.flush', 1_000, () => writeBehind.flush({ dbUp: dbUp(), diskCritical: state.stateOf('monitor.disk-critical') === 'down' })),
      every('monitor.rollup', 60_000, () => housekeeping.rollups.execute()),
      every('monitor.alert-channel-check', ALERT_CHANNEL_CHECK_MS, () => housekeeping.channelCheck.execute()),
      every('monitor.targets', TARGETS_REFRESH_MS, async () => { await housekeeping.targets.execute(); await independence.execute(); }, true),
      every('monitor.digest', 60_000, () => housekeeping.digest.execute()),
      every('monitor.prune', 3_600_000, () => housekeeping.prune.execute()),
    ];
    poller.start();
    heartbeat.start();
    shutdown.register({ name: 'bus-intake', phase: 'stop-intake', run: stopIntake });
    shutdown.register({ name: 'monitor', phase: 'drain', run: stopAll });
    shutdown.register({ name: 'connections', phase: 'close', run: async () => { await bus.close(); await prisma.$disconnect(); } });
  };
  const stop = async (): Promise<void> => {
    await stopAll();
    await bus.close();
    await prisma.$disconnect();
  };
  return { config, logger, registry, state, bus, prisma, hub, shutdown, watchdog, appModule: monitorAppModule(platform, hub), start, stop };
}
```

`v2/services/monitor/src/composition/app.module.ts`:

```ts
import { Module, type DynamicModule, type Type } from '@nestjs/common';
import { SNAPSHOT_HUB, SnapshotController } from '../adapters/inbound/http/snapshot.controller';
import type { SnapshotHub } from '../adapters/inbound/http/snapshot-hub';

/** The HTTP edge of the monitor (contracts §6.6(g)): PlatformModule's /health/live, /health/ready, /metrics and the
 *  snapshot routes. Built per process because the hub and the platform module hold runtime objects. */
export function monitorAppModule(platform: DynamicModule, hub: SnapshotHub): Type<unknown> {
  @Module({ imports: [platform], controllers: [SnapshotController], providers: [{ provide: SNAPSHOT_HUB, useValue: hub }] })
  class MonitorAppModule {}
  return MonitorAppModule;
}
```

`v2/services/monitor/src/composition/main.ts`:

```ts
import 'reflect-metadata';
import { bootstrapService, loadConfig } from '@jeeta/platform';
import { MonitorEnvSchema } from './config';
import { configureMonitorApp } from './wiring';

/** The monitor's process entry (spec §7.6). Migrations are NOT run here: they are the one-shot monitor-migrate step
 *  (spec §11.2). The monitor starts without Postgres and without NATS (restore from state.json, alerts from memory).
 *  SIGTERM → GracefulShutdown with the 20 s budget (spec §6.4): intake stops, the write-behind is flushed or spooled,
 *  state.json is written, then the bus and the database close. */
async function main(): Promise<void> {
  const config = loadConfig(MonitorEnvSchema);
  const app = await configureMonitorApp(config);
  await app.start();
  await bootstrapService({ service: 'monitor', appModule: app.appModule, host: config.HTTP_HOST, port: config.HTTP_PORT,
    logger: app.logger, shutdown: app.shutdown, watchdog: app.watchdog });
}

main().catch((e: unknown) => {
  console.error(e instanceof Error ? `${e.name}: ${e.message}` : 'monitor failed to start');
  process.exit(1);
});
```

- [ ] **Step 4: Run it and see it pass; build; prove the process refuses a missing configuration**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/composition/monitor-checks.spec.ts`   Expected: PASS, 4 tests — every defined check has its `CHECK_CATALOG` cadence and tier (the real `HealthRegistry.define` would throw otherwise), only `monitor.tick` counts for readiness.

```bash
pnpm --filter @jeeta/monitor exec tsc -p tsconfig.json --noEmit
pnpm exec tsc -b services/monitor/tsconfig.build.json
node services/monitor/dist/composition/main.js; echo "exit=$?"
pnpm --filter @jeeta/monitor test
```

Expected: both compilations exit 0; the process prints one line starting `ConfigError:` that names `NATS_URL` (and no value), then `exit=1`; the whole unit lane passes (27 suites).

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/composition
git commit -m "feat(v2-monitor): the composition root with the sampler checks, tickers, heartbeat, watchdog and HTTP edge"
```


---

### Task 27: Images and the compose entries (03-A8)

Spec §12.1 (one compose project; one-shot migrate steps), §11.2 (migrations are a separate step, never at process start), §6.4 (stop budget), §9.7 (5 × 20 MB logs), §10.2 and T18 (secrets are 0400 files owned by the service user); contracts §9.5 (the template with the monitor's row: uid 10160, port 4160, `stop_grace_period` 25 s = `SHUTDOWN_BUDGET_MS.monitor` 20 s + `STOP_GRACE_EXTRA_MS` 5 s; writable `/var/lib/jeeta-monitor`, read-only `/var/lib/jeeta/jobs` → `/run/jeeta/jobs` and `/run/systemd/timesync` → `/run/host-timesync`), §9.6 (images by digest), §11 b.10, 03-A8 (no gate on `monitor-migrate` or `nats-provision`). The `image:` lines keep the template's `ghcr.io/<owner>/jeeta-v2-<svc>@sha256:<digest>` form: plan 10's release job and `update.sh` own the real owner and digests (§9.6), and `docker compose config` accepts the line as it is. Validated in scratch on 2026-10-02: the entries below pass `docker compose config --quiet`.

**Files:**
- Create: `v2/services/monitor/Dockerfile`
- Modify: `v2/deploy/compose/compose.yaml` (plan 01b's file: the `monitor` and `monitor-migrate` services, three secrets)

**Interfaces:**
- Consumes: the workspace's `pnpm deploy` set-up and `.dockerignore` (plans 01a–01c); `services/monitor/package.json` `files` (Task 1); the `postgres` service of `compose.yaml` (plan 01b); `deploy/env/monitor.env.example` (Task 2).
- Produces: image targets `runtime` (`node dist/composition/main.js`, port 4160) and `migrate` (`prisma migrate deploy`); compose services `monitor` and `monitor-migrate`; secrets `monitor_nats_seed`, `monitor_database_url`, `monitor_secret_keys` (host files under `/etc/jeeta/secrets/monitor/`, owned by uid 10160, mode 0400); the host directory `/var/lib/jeeta-monitor` (owned by uid 10160, mode 0700, created by plan 10's installer).

- [ ] **Step 1: Run the build and see it fail**

Run (from `v2/`): `docker build -f services/monitor/Dockerfile --target runtime -t jeeta-v2/monitor:local .`   Expected: exit 1, the error names `services/monitor/Dockerfile: no such file or directory`.

- [ ] **Step 2: Write the Dockerfile**

```dockerfile
# syntax=docker/dockerfile:1
# Build from the v2 root:
#   docker build -f services/monitor/Dockerfile --target runtime -t jeeta-v2/monitor:local .
#   docker build -f services/monitor/Dockerfile --target migrate -t jeeta-v2/monitor-migrate:local .
# The shape of plan 02's auth image (contracts §11 b.10): base pinned by digest, the whole workspace copied before the
# frozen install, only the monitor and its libraries built.
ARG NODE_IMAGE=node:24.21.0-bookworm-slim@sha256:0e0ff40c39bc087845bfb27465a0df4ea419520094bc35842ff83dd8cbe6f9b6

FROM ${NODE_IMAGE} AS build
ENV COREPACK_ENABLE_DOWNLOAD_PROMPT=0 CHECKPOINT_DISABLE=1
# bookworm-slim has no libssl: without it Prisma's postinstall picks the openssl-1.1.x schema engine (§11 e.14)
RUN apt-get update && apt-get install -y --no-install-recommends openssl && rm -rf /var/lib/apt/lists/*
WORKDIR /w
COPY . .
# Optional build secret for networks behind a TLS-inspecting proxy:
#   docker build --secret id=extra_ca,src=/etc/ssl/certs/ca-certificates.crt ...
RUN --mount=type=secret,id=extra_ca,required=false \
    if [ -f /run/secrets/extra_ca ]; then export NODE_EXTRA_CA_CERTS=/run/secrets/extra_ca; fi \
 && corepack enable pnpm \
 && pnpm install --frozen-lockfile \
 && pnpm --filter @jeeta/monitor exec prisma generate --config prisma.config.ts \
 && pnpm exec tsc -b services/monitor/tsconfig.build.json \
 && pnpm --filter @jeeta/monitor --prod deploy /out \
 && pnpm --filter @jeeta/monitor deploy /out-migrate

FROM ${NODE_IMAGE} AS runtime
ENV NODE_ENV=production
WORKDIR /app
COPY --from=build --chown=node:node /out ./
USER node
EXPOSE 4160
# exec form: node is PID 1 and receives SIGTERM itself (GracefulShutdown exits 0, spec §6.4)
CMD ["node", "dist/composition/main.js"]

# One-shot step (compose: monitor-migrate). The monitor itself does not wait for it to succeed (contract addition 03-A8).
FROM ${NODE_IMAGE} AS migrate
RUN apt-get update && apt-get install -y --no-install-recommends openssl && rm -rf /var/lib/apt/lists/*
ENV CHECKPOINT_DISABLE=1
WORKDIR /app
COPY --from=build --chown=node:node /out-migrate ./
USER node
CMD ["node_modules/.bin/prisma", "migrate", "deploy", "--config", "prisma.config.ts"]
```

- [ ] **Step 3: Add the compose entries**

In `v2/deploy/compose/compose.yaml`, append these two services at the end of the `services:` map (two-space indent, after the last service already there):

```yaml
  # ── monitor (spec §7.6; contracts §9.5 template, uid 10160, port 4160, budget 20 s + 5 s; 03-A8 depends_on) ─────────
  monitor:
    image: ghcr.io/<owner>/jeeta-v2-monitor@sha256:<digest>       # §9.6; never a bare tag
    user: "10160:10160"
    read_only: true
    init: true
    restart: unless-stopped
    stop_grace_period: 25s                                        # SHUTDOWN_BUDGET_MS.monitor + STOP_GRACE_EXTRA_MS
    env_file: ../env/monitor.env                                  # keys = MonitorEnvSchema minus the three below (fitness rule 10)
    environment:
      NATS_NKEY_SEED_FILE: /run/secrets/nats_seed
      DATABASE_URL_FILE: /run/secrets/database_url
      MONITOR_SECRET_KEYS_FILE: /run/secrets/secret_keys
    secrets:
      - { source: monitor_nats_seed, target: nats_seed }
      - { source: monitor_database_url, target: database_url }
      - { source: monitor_secret_keys, target: secret_keys }
    tmpfs: ["/tmp:size=64m,mode=1777"]
    volumes:
      - /var/lib/jeeta-monitor:/var/lib/jeeta-monitor             # MONITOR_STATE_DIR, MONITOR_DISK_PATHS (owned by 10160)
      - /var/lib/jeeta/jobs:/run/jeeta/jobs:ro                    # MONITOR_JOBS_DIR (contracts §9.4)
      - /run/systemd/timesync:/run/host-timesync:ro               # MONITOR_TIMESYNC_FLAG_FILE
    networks: [jeeta-v2]
    ports: ["127.0.0.1:4160:4160"]
    logging: { driver: json-file, options: { max-size: 20m, max-file: "5" } }   # spec §9.7: 5 × 20 MB per service
    healthcheck:
      test: ["CMD", "node", "-e", "fetch('http://127.0.0.1:4160/health/live').then(r=>process.exit(r.ok?0:1),()=>process.exit(1))"]
      interval: 5s
      timeout: 3s
      retries: 3
      start_period: 30s
    depends_on:
      monitor-migrate: { condition: service_started }             # 03-A8: order only — the monitor must run with Postgres down
  monitor-migrate:
    image: ghcr.io/<owner>/jeeta-v2-monitor-migrate@sha256:<digest>  # the `migrate` target
    user: "10160:10160"
    read_only: true
    restart: "no"
    environment: { DATABASE_URL_FILE: /run/secrets/database_url }
    secrets: [{ source: monitor_database_url, target: database_url }]
    networks: [jeeta-v2]
    logging: { driver: json-file, options: { max-size: 20m, max-file: "5" } }
    depends_on: { postgres: { condition: service_healthy } }
```

and append these three entries at the end of the top-level `secrets:` map (if the file has no top-level `secrets:` key, add the line `secrets:` at the end of the file first):

```yaml
  # monitor (contracts §9.5: host files owned by uid 10160, mode 0400)
  monitor_nats_seed: { file: /etc/jeeta/secrets/monitor/nats_seed }
  monitor_database_url: { file: /etc/jeeta/secrets/monitor/database_url }
  monitor_secret_keys: { file: /etc/jeeta/secrets/monitor/secret_keys }
```

- [ ] **Step 4: Build, validate and smoke-test**

```bash
docker build -f services/monitor/Dockerfile --target runtime -t jeeta-v2/monitor:local .
docker build -f services/monitor/Dockerfile --target migrate -t jeeta-v2/monitor-migrate:local .
docker run --rm jeeta-v2/monitor:local; echo "exit=$?"
```

Expected: both builds end with `naming to docker.io/jeeta-v2/monitor:local` / `naming to docker.io/jeeta-v2/monitor-migrate:local` and `done`; the run prints one line starting `ConfigError:` that names `NATS_URL`, then `exit=1` (the runtime image loads its whole module graph — Prisma client, nodemailer, NestJS, every `@jeeta/*` library — before refusing the missing configuration).

The migrate image applies the baseline, and a second run changes nothing:

```bash
docker network create --label jeeta-v2-test=1 jeeta-v2-monitor-smoke
docker run -d --name jeeta-v2-monitor-smoke-db --label jeeta-v2-test=1 --network jeeta-v2-monitor-smoke \
  -e POSTGRES_PASSWORD=smoke -e POSTGRES_DB=v2_monitor \
  --health-cmd 'pg_isready -U postgres -d v2_monitor' --health-interval 1s --health-timeout 2s --health-retries 30 \
  postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea
until [ "$(docker inspect -f '{{.State.Health.Status}}' jeeta-v2-monitor-smoke-db)" = healthy ]; do sleep 1; done
SMOKE=$(mktemp -d)
printf 'postgresql://postgres:smoke@jeeta-v2-monitor-smoke-db:5432/v2_monitor' > "$SMOKE/database_url"
chmod 0400 "$SMOKE/database_url"
for run in 1 2; do
  docker run --rm --network jeeta-v2-monitor-smoke --user "$(id -u):$(id -g)" -e HOME=/tmp -v "$SMOKE:/run/secrets:ro" \
    -e DATABASE_URL_FILE=/run/secrets/database_url jeeta-v2/monitor-migrate:local; echo "exit=$?"
done
docker exec jeeta-v2-monitor-smoke-db psql -U postgres -d v2_monitor -Atc "SELECT count(*) FROM pg_tables WHERE schemaname = 'public' AND tablename <> '_prisma_migrations'"
docker rm -f jeeta-v2-monitor-smoke-db && docker network rm jeeta-v2-monitor-smoke && rm -rf "$SMOKE"
```

Expected: run 1 prints `All migrations have been successfully applied.` then `exit=0`; run 2 prints `No pending migrations to apply.` then `exit=0`; the count prints `13`.

The compose file validates with the monitor entries (an `env_file` must exist for `config`, so the missing ones are copied from their templates and removed again):

```bash
CREATED=$(mktemp)
for f in deploy/env/*.env.example; do t="${f%.example}"; [ -e "$t" ] || { cp "$f" "$t"; echo "$t" >> "$CREATED"; }; done
docker compose -f deploy/compose/compose.yaml config --quiet && echo compose-ok
docker compose -f deploy/compose/compose.yaml config monitor monitor-migrate | grep -E '^ +(stop_grace_period|user|read_only|condition):'
xargs rm -f < "$CREATED"; rm -f "$CREATED"
```

Expected: `compose-ok`; the second command lists `condition: service_started` (under `monitor`) and `condition: service_healthy` (under `monitor-migrate`), `read_only: true` four times (two containers, two read-only mounts), `stop_grace_period: 25s` and `user: 10160:10160` (twice). Then `pnpm arch:test` passes: plan 01c's rule 10 finds the `monitor` service in exactly one compose file and its three `environment:` keys complete `monitor.env.example`.

- [ ] **Step 5: Commit**

```bash
git add services/monitor/Dockerfile deploy/compose/compose.yaml
git commit -m "feat(v2-monitor): runtime and migrate images, monitor and monitor-migrate compose services"
```


---

### Task 28: Review Focus 1 — Postgres and NATS down together, a P1 still arrives in 10 s; Postgres alone, one incident

Spec §7.6 ("Bellekte önce, veritabanına sonra": the alert is sent before anything is persisted; the monitor works without Postgres and NATS), §9.4 ("NATS ya da Postgres düşük" P1), §13.1 (component tests with real infrastructure, fail never skip). The rig starts a real PostgreSQL and a real, provisioned NATS (`@jeeta/test-kit`), a loopback Telegram fake and always-up stand-ins for the other services' ports and readiness, seeds the TELEGRAM channel sealed exactly as `set-alert-channel` stores it, and runs the real `configureMonitorApp` with the real clock. After the 60 s warm-up both containers are stopped at once. A second rig proves spec §9.3 for a Postgres outage alone (03-A9, Review Focus 2): a mail service that samples `mail.outbound` (P1) from its own database beats over the real NATS, Postgres is stopped for 60 s, and exactly one P1 incident (Postgres) pages — no `NO_EVIDENCE` P2 for the check that went `unknown` with the database.

**Files:**
- Create: `v2/services/monitor/test/support/monitor-rig.ts`
- Test: `v2/services/monitor/test/component/memory-first.component.spec.ts`

**Interfaces:**
- Consumes: `configureMonitorApp`, `MonitorAppOverrides` (with `prismaSchema`), `CheckTargets` (Task 26); `HttpAlertChannelFactory`, `SecretBoxSealer`, `FakeHttpServer` (Task 21); `PgMonitorConfigStore`, `createPrismaClient(connectionString, { max, schema? })` (Tasks 2, 19); `createNatsBus`, `HeartbeatPublisher` from `@jeeta/bus-nats` (plan 01b); `MonitorEnvSchema` (Task 1); `requireDocker`, `startPostgres`, `createTestSchema`, `startNats(): Promise<NatsContainer>` (`url`, `monitorUrl`, `seeds[service]`, `stop()`) from `@jeeta/test-kit` (plans 01a–01c, contracts §3.8); `MONITOR_WARMUP_MS` from `@jeeta/contracts`.
- Produces: `startRig(): Promise<Rig>`, `interface Rig { pg; schema; nats; telegram; services; anyPort; dir; config; overrides (its `prismaSchema` is the suite's schema); sent(): string[]; pushUpdate(text: string): void; dispose(): Promise<void> }`, `waitFor<T>(probe, ms, label): Promise<T>`, `RIG_TENANT`, `BOT_TOKEN`, `CHAT_ID`.

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/test/support/monitor-rig.ts`:

```ts
// The shared rig of the component and end-to-end tests: real PostgreSQL and NATS (@jeeta/test-kit), a fake Telegram,
// always-up stand-ins for the other services' ports, and a MonitorEnv pointing at all of them.
import { chmod, mkdir, mkdtemp, writeFile } from 'node:fs/promises';
import { createServer, type Server } from 'node:net';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createSecretBox, parseKeyRing } from '@jeeta/crypto';
import { SystemClock, UuidV7Generator } from '@jeeta/kernel';
import type { TxHandle } from '@jeeta/persistence';
import { createTestSchema, requireDocker, startNats, startPostgres, type NatsContainer, type PgContainer, type TestSchema } from '@jeeta/test-kit';
import { HttpAlertChannelFactory } from '../../src/adapters/outbound/alert-channel.factory';
import { SecretBoxSealer } from '../../src/adapters/outbound/crypto/secret-sealer.adapter';
import { PgMonitorConfigStore } from '../../src/adapters/outbound/persistence/config-store.pg';
import { createPrismaClient } from '../../src/adapters/outbound/persistence/prisma-client';
import { MonitorEnvSchema, type MonitorEnv } from '../../src/composition/config';
import type { CheckTargets } from '../../src/composition/monitor-checks';
import type { MonitorAppOverrides } from '../../src/composition/wiring';
import { FakeHttpServer, type RecordedRequest } from '../fakes/fake-http-server';

export const RIG_TENANT = '01900000-0000-7000-8000-000000000001';
export const BOT_TOKEN = '123456:ABCDEFGHIJKLMNOPQRSTUVWXYZabcdef0123';   // synthetic, the shape of a bot token
export const CHAT_ID = '-1001';
const KEY_RING = `k1:${Buffer.alloc(32, 9).toString('base64')}`;         // synthetic test key

export interface Rig {
  pg: PgContainer; schema: TestSchema; nats: NatsContainer; telegram: FakeHttpServer; services: FakeHttpServer; anyPort: Server;
  dir: string; config: MonitorEnv; overrides: MonitorAppOverrides;
  /** Telegram messages sent so far (text, in order). */
  sent(): string[];
  /** The next getUpdates answers these updates once. */
  pushUpdate(text: string): void;
  dispose(): Promise<void>;
}

const secret = async (dir: string, name: string, value: string | Uint8Array): Promise<string> => {
  const p = join(dir, name);
  await writeFile(p, value, { mode: 0o400 });
  await chmod(p, 0o400);
  return p;
};

export async function startRig(): Promise<Rig> {
  await requireDocker();
  const pg = await startPostgres();
  const schema = await createTestSchema(pg, { service: 'monitor', serviceDir: resolve(__dirname, '../..') });
  const nats = await startNats();
  const dir = await mkdtemp(join(tmpdir(), 'monitor-rig-'));
  await mkdir(join(dir, 'state'), { mode: 0o700 });
  await mkdir(join(dir, 'jobs'));

  const telegram = new FakeHttpServer();
  const telegramBase = await telegram.start();
  let updates: string[] = [];
  let updateId = 100;
  telegram.route = (req: RecordedRequest) => {
    if (req.path.endsWith('/getMe')) return { status: 200, body: '{"ok":true,"result":{"id":1,"is_bot":true}}' };
    if (req.path.endsWith('/sendMessage')) return { status: 200, body: JSON.stringify({ ok: true, result: { message_id: telegram.requests.length } }) };
    if (req.path.includes('/getUpdates')) {
      const result = updates.map((text) => ({ update_id: updateId++, message: { chat: { id: Number(CHAT_ID) }, text } }));
      updates = [];
      return { status: 200, body: JSON.stringify({ ok: true, result }), delayMs: result.length > 0 ? 0 : 1_000 };
    }
    return { status: 404, body: '{"ok":false}' };
  };
  const services = new FakeHttpServer();                                  // every other service's /health/ready
  const servicesBase = new URL(await services.start());
  services.route = () => ({ status: 200, body: '{"status":"ready"}' });
  const anyPort = createServer((s) => s.destroy());                       // every other service's TCP port
  await new Promise<void>((r) => anyPort.listen(0, '127.0.0.1', r));
  const anyPortNo = (anyPort.address() as AddressInfo).port;
  const natsUrl = new URL(nats.url.replace('nats://', 'http://'));
  const natsMonitor = new URL(nats.monitorUrl);

  const config = MonitorEnvSchema.parse({
    NODE_ENV: 'test', LOG_LEVEL: 'warn', APP_VERSION: '0.0.0-test', SERVICE_INSTANCE: 'monitor-test', TENANT_ID: RIG_TENANT,
    HTTP_HOST: '127.0.0.1', HTTP_PORT: '0', NATS_URL: nats.url,
    NATS_NKEY_SEED_FILE: await secret(dir, 'nats_seed', nats.seeds.monitor),
    DATABASE_URL_FILE: await secret(dir, 'database_url', schema.runtimeUrl), DB_POOL_MAX: '2',
    MONITOR_SECRET_KEYS_FILE: await secret(dir, 'secret_keys', KEY_RING),
    MONITOR_STATE_DIR: join(dir, 'state'), MONITOR_CONSOLE_URL: 'https://console.example.com', MONITOR_NATS_MONITOR_URL: nats.monitorUrl,
    MONITOR_NETWORK_TARGETS: `127.0.0.1:${anyPortNo}`, MONITOR_DISK_PATHS: join(dir, 'state'), MONITOR_JOBS_DIR: join(dir, 'jobs'),
    MONITOR_PROBE_EMAIL_PROVIDER_CLASS: 'workspace', MONITOR_PROBE_EMAIL_DAILY_SEND_LIMIT: '2000',
  });

  // The TELEGRAM channel, sealed exactly as set-alert-channel stores it (contracts §6.6(b) alert_channels).
  const clock = new SystemClock();
  const ids = new UuidV7Generator(clock);
  const sealer = new SecretBoxSealer(createSecretBox(parseKeyRing(KEY_RING)));
  const prisma = createPrismaClient(schema.runtimeUrl, { max: 1, schema: schema.schema });
  const rowId = ids.next();
  await prisma.$transaction((tx) => new PgMonitorConfigStore(prisma).putAlertChannel(tx as unknown as TxHandle, RIG_TENANT, {
    id: rowId, kind: 'TELEGRAM', enabled: true, sealed: sealer.seal(JSON.stringify({ botToken: BOT_TOKEN, chatId: CHAT_ID }), { tenantId: RIG_TENANT, table: 'alert_channels', rowId }),
    masked: 'bot 1234…', verifiedAt: clock.wallNow(), lastOkAt: null, lastCheckedAt: null, lastErrorCode: null, updatedBy: { kind: 'system', id: 'monitor:test' }, updatedAt: clock.wallNow(),
  }));
  await prisma.$disconnect();

  const targets: CheckTargets = {
    port: (p) => p.name === 'postgres' ? { host: '127.0.0.1', port: pg.port }
      : p.name === 'nats-client' ? { host: '127.0.0.1', port: Number(natsUrl.port) }
        : p.name === 'nats-monitor' ? { host: '127.0.0.1', port: Number(natsMonitor.port) }
          : { host: '127.0.0.1', port: anyPortNo },
    readyUrl: () => `${servicesBase.origin}/health/ready`,
  };
  const overrides: MonitorAppOverrides = { channelFactory: new HttpAlertChannelFactory({ clock, telegramApiBase: telegramBase }), targets, prismaSchema: schema.schema };
  return {
    pg, schema, nats, telegram, services, anyPort, dir, config, overrides,
    sent: () => telegram.requests.filter((r) => r.path.endsWith('/sendMessage')).map((r) => (JSON.parse(r.body) as { text: string }).text),
    pushUpdate: (text) => { updates.push(text); },
    dispose: async () => {
      await telegram.stop();
      await services.stop();
      await new Promise<void>((r) => anyPort.close(() => r()));
      await nats.stop().catch(() => undefined);
      await pg.stop().catch(() => undefined);
    },
  };
}

/** Polls `probe` every 250 ms until it returns a value or `ms` passes (real time: these tests run real tickers). */
type Maybe<T> = T | null | undefined | false;
export async function waitFor<T>(probe: () => Maybe<T> | Promise<Maybe<T>>, ms: number, label: string): Promise<T> {
  const deadline = Date.now() + ms;
  for (;;) {
    const v = await probe();
    if (v !== null && v !== undefined && v !== false) return v;
    if (Date.now() > deadline) throw new Error(`timed out after ${ms} ms waiting for ${label}`);
    await new Promise((r) => setTimeout(r, 250));
  }
}
```

`v2/services/monitor/test/component/memory-first.component.spec.ts`:

```ts
// Review Focus 1 (spec §7.6 "Bellekte önce, veritabanına sonra"; §9.4): with Postgres AND NATS stopped together, a P1
// still reaches the first alert channel within 10 s, the model keeps it, and the write-behind spools instead of losing it.
// Review Focus 2 (spec §9.3; 03-A9): Postgres alone stopped gives one P1 incident and no NO_EVIDENCE storm.
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { HeartbeatPublisher, createNatsBus, type NatsMessageBus } from '@jeeta/bus-nats';
import { MONITOR_WARMUP_MS } from '@jeeta/contracts';
import { RealScheduler, SystemClock, UuidV7Generator } from '@jeeta/kernel';
import { configureMonitorApp, type MonitorApp } from '../../src/composition/wiring';
import { RIG_TENANT, startRig, waitFor, type Rig } from '../support/monitor-rig';

jest.setTimeout(240_000);

describe('memory first (component: real PostgreSQL + NATS, fake Telegram)', () => {
  let rig: Rig;
  let app: MonitorApp;
  beforeAll(async () => {
    rig = await startRig();
    app = await configureMonitorApp(rig.config, rig.overrides);
    await app.start();
  });
  afterAll(async () => {
    await app?.stop();
    await rig?.dispose();
  });

  it('Postgres and NATS stopped together → a P1 on Telegram within 10 s; incident in memory and state.json; history spooled; no P2 storm', async () => {
    await new Promise((r) => setTimeout(r, MONITOR_WARMUP_MS + 2_000));       // warm-up: nothing alerts before it ends
    await waitFor(() => app.state.stateOf('monitor.nats') === 'up' && app.state.stateOf('monitor.db') === 'up', 10_000, 'nats and db up');
    const before = rig.sent().length;

    const stoppedAt = Date.now();
    await Promise.all([rig.pg.stop(), rig.nats.stop()]);
    // the opening alert of the P1 incident rooted at the NATS or the Postgres port (spec §9.4 "NATS ya da Postgres düşük")
    const p1 = await waitFor(() => {
      const refs = app.state.incidents.unresolved()
        .filter((i) => i.severity === 'P1' && (i.rootCheckId === 'monitor.tcp:nats-client' || i.rootCheckId === 'monitor.tcp:postgres'))
        .map((i) => i.shortRef);
      return rig.sent().slice(before).find((t) => t.startsWith('[P1] ') && refs.some((ref) => t.split('\n')[0]?.endsWith(`· ${ref}`)));
    }, 10_000, 'the NATS / Postgres P1 on Telegram');
    expect(Date.now() - stoppedAt).toBeLessThanOrEqual(10_000);
    expect(p1).toMatch(/^\[P1\] .+ · [0-9A-F]{6}\n/);
    expect(app.hub.current()?.overall).toBe('red');
    const read = (name: string): Promise<string | null> => readFile(join(rig.config.MONITOR_STATE_DIR, name), 'utf8').catch(() => null);
    const saved = await waitFor(async () => {
      const text = await read('state.json');
      const f = text === null ? null : (JSON.parse(text) as { unresolvedIncidents: Array<{ severity: string }> });
      return f !== null && f.unresolvedIncidents.some((i) => i.severity === 'P1') ? f : null;
    }, 5_000, 'the P1 in state.json');
    expect(saved.unresolvedIncidents.length).toBeGreaterThan(0);
    const spooled = await waitFor(async () => ((await read('spool.ndjson')) ?? '').split('\n').some((l) => l.includes('"k":"incident"')), 5_000, 'an incident line in the spool');
    expect(spooled).toBe(true);
    // 03-A7: port 8222 and the twelve /jsz consumer checks failed with NATS; they joined its incident instead of paging
    await new Promise((r) => setTimeout(r, 5_000));
    expect(rig.sent().slice(before).filter((t) => t.startsWith('[P2] '))).toEqual([]);
  });
});

describe('Postgres alone stopped (component: one incident, no NO_EVIDENCE; spec §9.3, 03-A9)', () => {
  const clock = new SystemClock();
  const scheduler = new RealScheduler();
  const ids = new UuidV7Generator(clock);
  const quiet = { debug: () => undefined, info: () => undefined, warn: () => undefined, error: () => undefined };
  const OUTBOUND = 'mail.outbound:0192d000-0000-7000-8000-0000000000b1';
  let rig: Rig;
  let app: MonitorApp;
  let mail: NatsMessageBus;
  let beat: HeartbeatPublisher;
  let pgUp = true;
  beforeAll(async () => {
    rig = await startRig();
    mail = createNatsBus({ service: 'mail', instance: 'mail-test', servers: rig.nats.url, nkeySeed: rig.nats.seeds.mail, tenantId: RIG_TENANT, clock, ids, scheduler, logger: quiet, onClosed: () => undefined });
    mail.start();
    await mail.firstConnect();
    // a mail service that samples mail.outbound (P1) from its own database: unknown while that database is gone
    beat = new HeartbeatPublisher({
      bus: mail, service: 'mail', instance: 'mail-1', version: '0.0.0-test', startedAt: clock.wallNow(), clock, scheduler,
      checks: () => {
        const at = clock.wallNowIso();
        const detail = pgUp ? null : 'DB_UNREACHABLE';
        return [
          { name: 'mail.db', state: pgUp ? 'up' : 'down', since: at, observedAt: at, detail, metrics: {}, ref: null },
          { name: OUTBOUND, state: pgUp ? 'up' : 'unknown', since: at, observedAt: at, detail, metrics: {}, ref: null },
        ];
      },
    });
    beat.start();
    app = await configureMonitorApp(rig.config, rig.overrides);
    await app.start();
  });
  afterAll(async () => {
    beat?.stop();
    await app?.stop();
    await mail?.close();
    await rig?.dispose();
  });

  it('Postgres stopped for 60 s → one new P1 incident (Postgres) that mail.db and mail.outbound join, and no NO_EVIDENCE alert', async () => {
    await new Promise((r) => setTimeout(r, MONITOR_WARMUP_MS + 2_000));
    await waitFor(() => app.state.stateOf('monitor.tcp:postgres') === 'up' && app.state.stateOf(OUTBOUND) === 'up', 10_000, 'postgres and mail.outbound up');
    const before = rig.sent().length;
    const stoppedAt = Date.now();
    pgUp = false;
    await rig.pg.stop();
    await new Promise((r) => setTimeout(r, 60_000));                       // 60 s: six times the 10 s (10c) of NO_EVIDENCE
    // the services this rig does not run have their own heartbeat incidents from the warm-up; only what opened since counts
    const fresh = app.state.incidents.unresolved().filter((i) => i.openedAt.getTime() >= stoppedAt);
    expect(fresh.map((i) => [i.rootCheckId, i.reasonCode, i.severity])).toEqual([['monitor.tcp:postgres', 'DOWN', 'P1']]);
    expect(fresh[0]?.memberCheckIds).toEqual(expect.arrayContaining(['monitor.db', 'mail.db', OUTBOUND]));
    expect(app.state.incidents.unresolved().filter((i) => i.reasonCode === 'NO_EVIDENCE')).toEqual([]);
    const told = rig.sent().slice(before);
    expect(told.filter((t) => t.startsWith('[P1] '))).toHaveLength(1);
    expect(told.filter((t) => t.startsWith('[P2] '))).toEqual([]);
  });
});
```

- [ ] **Step 2: Run it and see it pass — then prove it can fail**

The production code exists (Tasks 14–26), so these tests are expected to pass on their first run; their value is the guarantee they keep. Run: `pnpm --filter @jeeta/monitor exec jest --config jest.contract.config.cjs --runInBand test/component/memory-first.component.spec.ts`   Expected: PASS, 2 tests, in about 4 minutes (each test starts its own rig and waits out its own 60 s warm-up; the first then waits 5 s to prove no P2 storm follows the two P1s, the second 60 s with Postgres stopped). With Docker stopped the suite FAILS in `requireDocker` (spec §13.1), it never skips.

Negative control (run once, then revert): in `src/application/use-cases/evaluate-tick.use-case.ts` replace the line `this.d.router.onEffects(effects);` with `if (state.dbUp()) this.d.router.onEffects(effects);` (alerting only once the history could be written — the regression this test exists for). Run it again — expected FAIL with `timed out after 10000 ms waiting for the NATS / Postgres P1 on Telegram`. `git checkout services/monitor/src/application/use-cases/evaluate-tick.use-case.ts` and the test passes again. Second negative control (run once, then revert): in `src/domain/incidents/dependency.ts` make the `case 'db-backed':` branch `return null;` (03-A9 gone). Run it again — expected FAIL in the second test: `mail.outbound:…` opens a `NO_EVIDENCE` incident and a `[P2]` arrives on Telegram. `git checkout services/monitor/src/domain/incidents/dependency.ts` and it passes again.

- [ ] **Step 3: Commit**

```bash
git add services/monitor/test/support services/monitor/test/component/memory-first.component.spec.ts
git commit -m "test(v2-monitor): a P1 within 10 s with Postgres and NATS stopped together; Postgres alone gives one incident"
```


---

### Task 29: The end-to-end proof — a dead service, one incident, an ack from Telegram, recovery

Spec §7.6, §9.2–§9.4, §9.3 (one incident, restart counting), §12.5 (`green` per service in the snapshot); contracts §6.6(c) (`v2.monitor.q.incidents`, `v2.monitor.q.dlq` called by the gateway over NATS), 03-A1 (`publishDeadLetter` over a real NATS). Six services beat through real NATS clients (`createNatsBus` + `HeartbeatPublisher` with each service's own nkey from the test kit); the mail service stops; the operator acks from Telegram; mail comes back as a new instance.

**Files:**
- Test: `v2/services/monitor/test/component/monitor.e2e.spec.ts`

**Interfaces:**
- Consumes: the rig of Task 28; `createNatsBus`, `HeartbeatPublisher`, `BusCommandClient` from `@jeeta/bus-nats` (plan 01b); `configureMonitorApp` (Task 26).
- Produces: nothing new — this is the plan's proof.

- [ ] **Step 1: Write the test**

`v2/services/monitor/test/component/monitor.e2e.spec.ts`:

```ts
// The plan's end-to-end proof (spec §7.6, §9.2–§9.4; contracts §6.6): six services beat on real NATS; the mail service
// dies → one P2 incident on Telegram within 10 s; "/ack <REF>" from the chat acks it (reply "Onaylandı"); the gateway
// sees it through v2.monitor.q.incidents; mail comes back as a new instance → "[DÜZELDİ]" and one restart counted; the
// incident row reaches v2_monitor through the write-behind.
import { BusCommandClient, HeartbeatPublisher, createNatsBus, type NatsMessageBus } from '@jeeta/bus-nats';
import { MONITOR_WARMUP_MS, type ServiceName } from '@jeeta/contracts';
import { RealScheduler, RealSleeper, SystemClock, UuidV7Generator } from '@jeeta/kernel';
import { createPrismaClient } from '../../src/adapters/outbound/persistence/prisma-client';
import { configureMonitorApp, type MonitorApp } from '../../src/composition/wiring';
import { RIG_TENANT, startRig, waitFor, type Rig } from '../support/monitor-rig';

jest.setTimeout(300_000);
const SERVICES: ServiceName[] = ['auth', 'mail', 'conversation', 'agent', 'phone', 'gateway'];
const clock = new SystemClock();
const scheduler = new RealScheduler();
const ids = new UuidV7Generator(clock);
const quiet = { debug: () => undefined, info: () => undefined, warn: () => undefined, error: () => undefined };
let rig: Rig;
let app: MonitorApp;
const buses = new Map<ServiceName, NatsMessageBus>();
const beats = new Map<ServiceName, HeartbeatPublisher>();

function beat(service: ServiceName, instance: string): void {
  const bus = buses.get(service);
  if (bus === undefined) throw new Error(`no bus for ${service}`);
  const at = (): string => clock.wallNowIso();
  const hb = new HeartbeatPublisher({
    bus, service, instance, version: '0.0.0-test', startedAt: clock.wallNow(), clock, scheduler,
    checks: () => [{ name: `${service}.bus`, state: 'up', since: at(), observedAt: at(), detail: null, metrics: {}, ref: null }],
  });
  hb.start();
  beats.set(service, hb);
}

beforeAll(async () => {
  rig = await startRig();
  for (const service of SERVICES) {
    const bus = createNatsBus({ service, instance: `${service}-test`, servers: rig.nats.url, nkeySeed: rig.nats.seeds[service], tenantId: RIG_TENANT, clock, ids, scheduler, logger: quiet, onClosed: () => undefined });
    bus.start();
    await bus.firstConnect();
    buses.set(service, bus);
    beat(service, `${service}-1`);
  }
  app = await configureMonitorApp(rig.config, rig.overrides);
  await app.start();
});
afterAll(async () => {
  for (const hb of beats.values()) hb.stop();
  await app?.stop();
  for (const bus of buses.values()) await bus.close();
  await rig?.dispose();
});

describe('monitor end to end (real PostgreSQL + NATS, fake Telegram)', () => {
  it('a dead service → one P2 on Telegram in 10 s → ack from Telegram → seen by the gateway → recovery closes it', async () => {
    await new Promise((r) => setTimeout(r, MONITOR_WARMUP_MS + 2_000));
    const snap = app.hub.current();
    // the six watched services (the monitor's own row is green or not with the test host's disk, memory and temperature)
    expect(snap?.services.filter((s) => s.service !== 'monitor' && s.green).map((s) => s.service).sort()).toEqual([...SERVICES].sort());
    const quietBefore = rig.sent().length;

    beats.get('mail')?.stop();
    const stoppedAt = Date.now();
    const opened = await waitFor(() => rig.sent().slice(quietBefore).find((t) => t.startsWith('[P2] ')), 10_000, 'the P2 for mail');
    expect(Date.now() - stoppedAt).toBeLessThanOrEqual(10_000);
    const ref = /· ([0-9A-F]{6})\n/.exec(opened)?.[1] ?? '';
    const incident = app.state.incidents.byShortRef(ref);
    expect(incident).toMatchObject({ rootCheckId: 'monitor.heartbeat:mail', severity: 'P2', state: 'OPEN' });
    expect(opened).toContain('Onay: /ack ' + ref);
    expect(opened).not.toMatch(/@|https?:\/\/(?!console\.example\.com)/);
    expect(rig.sent().slice(quietBefore).filter((t) => t.startsWith('[P'))).toHaveLength(1);       // one incident, no storm

    rig.pushUpdate(`/ack ${ref}`);
    await waitFor(() => rig.sent().includes(`Onaylandı: ${ref}`), 10_000, 'the ack reply');
    const gateway = new BusCommandClient(buses.get('gateway') as NatsMessageBus, { tenantId: RIG_TENANT, ids, clock, sleeper: new RealSleeper(scheduler) });
    const operator = { kind: 'operator' as const, id: ids.next(), stepUpAt: 0 };
    const listed = await gateway.send('v2.monitor.q.incidents', { state: null, cursor: null, limit: 50 }, { correlationId: ids.next(), causationId: null, actor: operator, idempotencyKey: null });
    expect(listed.ok && listed.value.incidents.find((i) => i.shortRef === ref)).toMatchObject({ state: 'ACKED', ackSource: 'TELEGRAM' });
    expect(rig.telegram.requests.filter((r) => r.path.endsWith('/sendMessage')).every((r) => !('parse_mode' in (JSON.parse(r.body) as object)))).toBe(true);

    beat('mail', 'mail-2');                                                        // a new instance: one restart
    const resolved = await waitFor(() => rig.sent().find((t) => t.startsWith('[DÜZELDİ] ') && t.split('\n')[0]?.endsWith(`· ${ref}`)), 20_000, 'the resolved notice');
    expect(resolved).toMatch(/Süre: \d+ dk/);
    expect(app.state.stateOf('monitor.restarts:mail')).toBe('up');                 // > 1 restart in 5 min pages; one does not

    // 03-A1 over real NATS: an advisory copy published on v2.sys.dlq.monitor reaches monitor--dlq and the index (D106, D237)
    await app.bus.publishDeadLetter({ source: 'advisory', service: 'conversation', consumer: 'conversation--mail', stream: 'V2_MAIL', seq: 9, subject: null, errorCode: 'MAX_DELIVERIES', detailCode: null, deliveryCount: 20, failedAt: clock.wallNowIso() });
    await waitFor(() => app.state.dlq.counts().unredriven === 1, 10_000, 'the dead letter in the index');
    const dlq = await gateway.send('v2.monitor.q.dlq', { service: null, includeRedriven: false, limit: 50 }, { correlationId: ids.next(), causationId: null, actor: operator, idempotencyKey: null });
    expect(dlq.ok && dlq.value.records.map((r) => [r.consumer, r.seq, r.severity])).toEqual([['conversation--mail', 9, 'P1']]);

    const prisma = createPrismaClient(rig.schema.runtimeUrl, { max: 1, schema: rig.schema.schema });
    try {
      const rows = await waitFor(async () => {
        const r = await prisma.$queryRawUnsafe<Array<{ state: string; ackSource: string | null }>>(`SELECT "state", "ackSource" FROM "incidents" WHERE "tenantId" = $1 AND "shortRef" = $2`, RIG_TENANT, ref);
        return r[0]?.state === 'RESOLVED' ? r : null;
      }, 10_000, 'the RESOLVED row in v2_monitor');
      expect(rows[0]).toEqual({ state: 'RESOLVED', ackSource: 'TELEGRAM' });
    } finally {
      await prisma.$disconnect();
    }
  });
});
```

- [ ] **Step 2: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.contract.config.cjs --runInBand test/component/monitor.e2e.spec.ts`   Expected: PASS, 1 test, in about 2 minutes. It proves, in order: every service green after the warm-up; exactly one `[P2]` alert within 10 s of the mail heartbeat stopping, carrying `Onay: /ack <REF>`, no `@`, no foreign link; `/ack <REF>` from the configured chat answered `Onaylandı: <REF>` and seen by the gateway as `ACKED` / `TELEGRAM`; no `parse_mode` on any Telegram request; a new mail instance resolves the incident with `[DÜZELDİ] … · <REF>` and `Süre: <n> dk`, one restart that does not page; an advisory copy published over NATS indexed as a P1 dead letter and listed by `v2.monitor.q.dlq`; the incident row `RESOLVED` with `ackSource` `TELEGRAM` in `v2_monitor` through the write-behind.

- [ ] **Step 3: Commit**

```bash
git add services/monitor/test/component/monitor.e2e.spec.ts
git commit -m "test(v2-monitor): end to end — dead service, one incident, Telegram ack, recovery, dead letter"
```


---

### Task 30: Verification, the contract additions for the document's owner, and what this plan deliberately leaves out

**Files:** none created; this task runs the gates and records what is left.

- [ ] **Step 1: Every gate, from a clean checkout of the branch**

```bash
pnpm install --frozen-lockfile
pnpm check:catalog
pnpm contracts:check
pnpm --filter @jeeta/monitor run prisma:generate
pnpm --filter @jeeta/monitor exec tsc -p tsconfig.json --noEmit
pnpm exec tsc -b services/monitor/tsconfig.build.json
pnpm --filter @jeeta/monitor test
pnpm --filter @jeeta/monitor run test:contract
pnpm lint
pnpm arch
pnpm arch:test
```

Expected: `catalog check OK`; `contracts in sync with docs/v2/contracts.md`; both compilations exit 0; the unit lane passes — 27 suites, 189 tests; the contract lane passes — 5 suites, 29 tests (`schema.pg` 8, `monitor-store.pg` 16, `alert-email` 2, `memory-first.component` 2, `monitor.e2e` 1); `pnpm lint` exits 0; `pnpm arch` ends with `no dependency violations found`; `pnpm arch:test` passes. Then the migration gates once more (Task 2 Step 5: `round trip OK for monitor`, `No difference detected.`) and the image smoke of Task 27 Step 4.

- [ ] **Step 2: The owner's manual check with the real channels (PLAN-RULES 12)**

These need real accounts and cannot run in CI. On the machine, with the stack up (`docker compose -f deploy/compose/compose.yaml up -d`), from the console (plan 04) or with the gateway's bus client:
1. `v2.monitor.cmd.set-alert-channel` TELEGRAM with the real bot token and chat id (step-up required) → the reply has `verified: true`; `v2.monitor.cmd.test-alert` `{ channel: 'TELEGRAM' }` → the phone shows `[Deneme] Jeeta v2 alarm kanalı: TELEGRAM`.
2. The same for NTFY (the ntfy app subscribed to the topic shows the test with priority 4 — 5 is for P1 only) and EMAIL (the independent mailbox receives the test; `MONITOR_NOT_INDEPENDENT` when the SMTP host or a domain equals the business mailbox's; set while mail is down, the reply is `verified: false`, `verifyErrorCode: 'INDEPENDENCE_UNCHECKED'` and the board shows `monitor.alert-channel:EMAIL` grey until mail answers — then green within 60 s, 03-A12).
3. DEADMAN with the four healthchecks.io URLs; at healthchecks.io set the periods and graces that `v2.monitor.q.alert-channels` returns in `deadmanSettings`; within 60 s the ALIVE check turns green there.
4. `docker compose stop nats` → within 10 s a `[P1]` on Telegram; nothing for the seven services one by one; `docker compose start nats` → `[DÜZELDİ]` for the same reference.
5. Send `/ack <REF>` from the chat while an incident is open → the reply `Onaylandı: <REF>` and no further escalation to ntfy or e-mail.
6. `docker compose stop monitor` → within the ALIVE period plus grace healthchecks.io alerts the operator by its own channel.
7. Crash loop (spec §14 M1: "bir süreç 10 dakikada 3 kez öldürülünce ≤ 60 sn'de Telegram P1"): kill the auth process from the host three times within 10 minutes, so Docker sees a crash and its restart policy brings the container back each time — `sudo kill -9 "$(docker inspect -f '{{.State.Pid}}' jeeta-v2-auth-1)"`, then wait until `docker inspect -f '{{.State.Running}} {{.RestartCount}}' jeeta-v2-auth-1` prints `true` with a count one higher before the next kill. Within 60 s of the third start a `[P1] Çökme döngüsü · <REF>` for auth arrives on Telegram, and the board (or `curl -s http://127.0.0.1:4160/snapshot`) shows `restarts10m: 3` for `auth`.

- [ ] **Step 3: Hand the contract additions to the document's owner**

03-A1 (applied in Task 1 when plan 01b had not), 03-A7 and 03-A9 (applied in Task 5) are already in `docs/v2/contracts.md`. 03-A2, 03-A3, 03-A4, 03-A5, 03-A6, 03-A8, 03-A10 (planned phone work, the raise to P1, the ladder's anchor), 03-A11 (the device-lost pause) and 03-A12 (the alert e-mail's independence when the business mailbox is unknown) describe this plan's exact shapes and decisions; copy their text from this plan's header into the document's §6.6 (c), (e), (f), (h) and §9.5 in one `chore(v2-contracts)` commit, or leave them to the owner — the code does not depend on the document saying it. The use-case files are one class per file as the document already says (§9.3, D293); there is no grouping to hand over.

**What this plan deliberately does not do:**
- The e-mail probe scenario (`application/probes/email-probe.scenario.ts`, the probe mailbox client, `monitor.probe-imap`), `v2.monitor.cmd.set-probe-mailbox` and the probe marker key → plan **09**. Until then `ProbeScenario` is registered for no kind, every probe kind is paused `NOT_CONFIGURED`, and the K3 checks stay `unknown` without raising anything.
- The phone probe scenarios (WhatsApp, Instagram), their L1 device recovery triggers in practice, the `META_RISK_NOT_ACCEPTED` pause in practice → plans **12** and **13** (the framework and the triggers are here and tested with fakes).
- The console's monitor screens, the live board and the SSE consumption → plan **04** (this plan serves `v2.monitor.live`, `GET /snapshot` and the stream).
- `node dist/composition/cli.js rewrap-secrets` for `alert_channels.sealed`, `probe_secrets.sealed` and the copies in `state.json` → the key-rotation work of plan **14** (contracts §9.6 "Key rotation").
- The host side: the systemd units that write `/var/lib/jeeta/jobs/<job>.json`, `update.sh`, the creation of `/var/lib/jeeta-monitor` (uid 10160, 0700) and of the secret files under `/etc/jeeta/secrets/monitor/`, the release job, cosign, the real `<owner>` and digests in `compose.yaml` → plan **10**.
- No v1 code is lifted, although contracts §6.6 names two lifts: (1) the probe mail harness `deliver()` + `readMailbox()` of `backend/test/e2e/email-live-loop.realdb.e2e-spec.ts:248-333` belongs to the e-mail probe's own mail client → plan **09**; (2) the "pure alert rules" of `backend/src/modules/marketing/channels/ops/mail-ops.service.ts:291-389` are `sweepHeartbeatError` and `MAIL_ALERT_THRESHOLDS` / `breaches()` (send-failure, bounce and complaint rates over ≥ 50 sends, receive down for 2 h, quarantined inbound): no check of contracts §8.11 or `DERIVED_CHECKS` grades those rates and the mail heartbeat of §6.2(f) carries none of them, so lifting them would add an alarm nobody can feed — the monitor's equivalents are the per-check state machine, `mail.outbound` (`failureStreak`) and `mail.imap-session` (recorded as a contracts problem for the document's owner). Nothing under `backend/`, `frontend/` or `desktop/` is changed.
