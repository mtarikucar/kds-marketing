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

### Task 1: The monitor package, its env schema, and the dead-letter publish of the bus (03-A1)

Spec §6.1 (one package per service, hexagonal layout), §7.6, §11 (pins), §13.1 (unit and contract lanes); contracts §6.6(a) (`MonitorEnvSchema` verbatim), §3.3 (`MessageBus`), §9.3 (the `services/<svc>` layout), D48, D106. Contract addition 03-A1.

**Files:**
- Create: `v2/services/monitor/package.json`, `tsconfig.json`, `tsconfig.build.json`, `jest.config.cjs`, `jest.contract.config.cjs`
- Create: `v2/services/monitor/src/composition/config.ts`
- Modify: `v2/tsconfig.json`, `v2/tsconfig.build.json` (references)
- Modify only when plan 01b did not add it (Step 6): `v2/libs/bus/src/message-bus.ts`, `v2/libs/bus/src/in-memory-bus.ts`, `v2/libs/bus-nats/src/bus.ts`, `docs/v2/contracts.md` §3.3
- Test: `v2/services/monitor/src/composition/config.spec.ts`, `v2/libs/bus/src/publish-dead-letter.spec.ts`

**Interfaces:**
- Consumes: `BaseEnvSchema`, `DatabaseEnvSchema` from `@jeeta/platform` (plan 01b, `v2/libs/platform/src/index.ts`, contracts §3.5); `jest.base.cjs` and `tsconfig.base.json` of the workspace (plan 01a); `MessageBus`, `InMemoryBus` (private members `connected`, `service`, `dlqRecords`, `append(subject, body, msgId): PublishAck`), `consumeDeadLetters(handler: DeadLetterHandler, opts?: { gate?: () => boolean }): Promise<ConsumerSubscription>` from `@jeeta/bus` (plan 01b, `v2/libs/bus/src/message-bus.ts`, `in-memory-bus.ts`); `NatsBus` of `@jeeta/bus-nats` (plan 01b, `v2/libs/bus-nats/src/bus.ts`, members `js: JetStreamClient | null`, `connected: boolean`, `o: NatsBusOptions`); `DlqRecordSchema`, `dlqSubject(service)`, `type DlqRecord` from `@jeeta/contracts`.
- Produces: package `@jeeta/monitor`; `MonitorEnvSchema`, `type MonitorEnv` (`v2/services/monitor/src/composition/config.ts`); `MessageBus.publishDeadLetter(record: DlqRecord): Promise<PublishAck>` (03-A1) on `InMemoryBus` and the NATS bus.

- [ ] **Step 1: Branch, check the foundation, create the package**

```bash
git switch main && git pull --ff-only && git switch -c feat/v2-03-monitor-service
test -f libs/platform/src/index.ts && test -f libs/persistence-pg/src/index.ts && test -f libs/test-kit/src/index.ts && echo foundation-ok
test -f deploy/postgres/init/010-monitor.sql && echo monitor-db-ok
grep -c "consumeDeadLetters" libs/bus/src/message-bus.ts
grep -c "publishDeadLetter" libs/bus/src/message-bus.ts
```

Expected: `foundation-ok`, `monitor-db-ok`, then `1` or more for `consumeDeadLetters` (plan 01b's B2). If either `test` fails, or `consumeDeadLetters` counts `0`, plans 01a–01c are not finished (the monitor cannot consume `V2_DLQ` without B2): stop and finish them first. The last count decides Step 6: `0` → apply 03-A1 there; `1` or more → plan 01b already ships it, and Step 6 only runs its test.

`v2/services/monitor/package.json`:

```json
{
  "name": "@jeeta/monitor",
  "version": "0.0.0",
  "private": true,
  "main": "./dist/composition/main.js",
  "files": ["dist", "prisma", "prisma.config.ts"],
  "scripts": {
    "start": "node dist/composition/main.js",
    "test": "jest --config jest.config.cjs",
    "test:contract": "jest --config jest.contract.config.cjs --runInBand",
    "prisma:generate": "prisma generate --config prisma.config.ts",
    "migrate:up": "prisma migrate deploy --config prisma.config.ts",
    "migrate:down": "jeeta-migrate-down --migrations prisma/migrations --url-env DATABASE_URL"
  },
  "dependencies": {
    "@jeeta/bus": "workspace:*",
    "@jeeta/bus-nats": "workspace:*",
    "@jeeta/contracts": "workspace:*",
    "@jeeta/crypto": "workspace:*",
    "@jeeta/kernel": "workspace:*",
    "@jeeta/persistence": "workspace:*",
    "@jeeta/persistence-pg": "workspace:*",
    "@jeeta/platform": "workspace:*",
    "@nestjs/common": "catalog:",
    "@nestjs/core": "catalog:",
    "@nestjs/platform-express": "catalog:",
    "@prisma/adapter-pg": "catalog:",
    "@prisma/client": "catalog:",
    "nodemailer": "catalog:",
    "pg": "catalog:",
    "reflect-metadata": "catalog:",
    "rxjs": "catalog:",
    "zod": "catalog:"
  },
  "devDependencies": {
    "@jeeta/test-kit": "workspace:*",
    "@nestjs/testing": "catalog:",
    "@types/nodemailer": "catalog:",
    "@types/pg": "catalog:",
    "prisma": "catalog:"
  }
}
```

`v2/services/monitor/tsconfig.json` (type-check: sources, tests, `prisma.config.ts`):

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/monitor.tsbuildinfo",
    "types": ["node", "jest"],
    "experimentalDecorators": true,
    "emitDecoratorMetadata": true
  },
  "include": ["src/**/*.ts", "test/**/*.ts", "prisma.config.ts"],
  "references": [
    { "path": "../../libs/kernel/tsconfig.build.json" },
    { "path": "../../libs/contracts/tsconfig.build.json" },
    { "path": "../../libs/bus/tsconfig.build.json" },
    { "path": "../../libs/bus-nats/tsconfig.build.json" },
    { "path": "../../libs/persistence/tsconfig.build.json" },
    { "path": "../../libs/persistence-pg/tsconfig.build.json" },
    { "path": "../../libs/platform/tsconfig.build.json" },
    { "path": "../../libs/crypto/tsconfig.build.json" },
    { "path": "../../libs/test-kit/tsconfig.build.json" }
  ]
}
```

`v2/services/monitor/tsconfig.build.json` (emit; tests excluded; the test-only library is not referenced):

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "rootDir": "src",
    "outDir": "dist",
    "tsBuildInfoFile": "dist/.tsbuildinfo",
    "types": ["node"],
    "experimentalDecorators": true,
    "emitDecoratorMetadata": true
  },
  "include": ["src/**/*.ts"],
  "exclude": ["src/**/*.spec.ts"],
  "references": [
    { "path": "../../libs/kernel/tsconfig.build.json" },
    { "path": "../../libs/contracts/tsconfig.build.json" },
    { "path": "../../libs/bus/tsconfig.build.json" },
    { "path": "../../libs/bus-nats/tsconfig.build.json" },
    { "path": "../../libs/persistence/tsconfig.build.json" },
    { "path": "../../libs/persistence-pg/tsconfig.build.json" },
    { "path": "../../libs/platform/tsconfig.build.json" },
    { "path": "../../libs/crypto/tsconfig.build.json" }
  ]
}
```

`v2/services/monitor/jest.config.cjs`:

```js
/** Unit lane (domain, application with in-memory fakes, adapters against local fakes, the architecture test): no
 *  Docker. The adapter specs open loopback sockets and temporary directories only. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'monitor:unit',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts', '<rootDir>/test/**/*.memory.spec.ts', '<rootDir>/test/arch/**/*.spec.ts'],
};
```

`v2/services/monitor/jest.contract.config.cjs`:

```js
/** Contract lane: real PostgreSQL, NATS and GreenMail through @jeeta/test-kit. Fails (never skips) when they are missing. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'monitor:contract',
  rootDir: __dirname,
  testMatch: ['<rootDir>/test/**/*.contract.spec.ts', '<rootDir>/test/component/**/*.spec.ts'],
  testTimeout: 60_000,
};
```

In `v2/tsconfig.json` add `{ "path": "services/monitor" }` to `references`; in `v2/tsconfig.build.json` add `{ "path": "services/monitor/tsconfig.build.json" }`. Then:

```bash
pnpm install
pnpm check:catalog
```

Expected: install exits 0 and adds no package to the lock file that was not there (every dependency is `catalog:` or `workspace:*`; nodemailer, `@types/nodemailer`, Prisma, NestJS and pg are already in the catalog); `catalog check OK (… package.json files)`.

- [ ] **Step 2: Write the failing test**

`v2/services/monitor/src/composition/config.spec.ts`:

```ts
import { MonitorEnvSchema } from './config';

const required = {
  NATS_URL: 'nats://nats:4222', NATS_NKEY_SEED_FILE: '/run/secrets/nats_seed', DATABASE_URL_FILE: '/run/secrets/database_url',
  MONITOR_SECRET_KEYS_FILE: '/run/secrets/secret_keys', MONITOR_CONSOLE_URL: 'https://console.example.com',
  MONITOR_PROBE_EMAIL_PROVIDER_CLASS: 'workspace', MONITOR_PROBE_EMAIL_DAILY_SEND_LIMIT: '2000',
};

describe('MonitorEnvSchema (contracts §6.6(a))', () => {
  it('fills the contract defaults', () => {
    expect(MonitorEnvSchema.parse(required)).toMatchObject({
      HTTP_PORT: 4160, MONITOR_STATE_DIR: '/var/lib/jeeta-monitor', MONITOR_NATS_MONITOR_URL: 'http://nats:8222',
      MONITOR_NETWORK_TARGETS: '1.1.1.1:53,8.8.8.8:53', MONITOR_JOBS_DIR: '/run/jeeta/jobs', MONITOR_DIGEST_HOUR: 9,
      MONITOR_TIMEZONE: 'Europe/Istanbul', MONITOR_SNAPSHOT_STREAM_MAX_CLIENTS: 4, MONITOR_PROBE_EMAIL_DAILY_SEND_LIMIT: 2000,
    });
  });
  it.each([
    ['an http console origin (the only link an alert may carry must be https)', { MONITOR_CONSOLE_URL: 'http://console.example.com' }],
    ['no provider class (the installer decides, no default)', { MONITOR_PROBE_EMAIL_PROVIDER_CLASS: undefined }],
    ['a send limit below 100', { MONITOR_PROBE_EMAIL_DAILY_SEND_LIMIT: '50' }],
    ['a malformed network target list', { MONITOR_NETWORK_TARGETS: '1.1.1.1' }],
  ])('refuses %s', (_why, patch) => {
    expect(MonitorEnvSchema.safeParse({ ...required, ...patch }).success).toBe(false);
  });
});
```

- [ ] **Step 3: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/composition/config.spec.ts`   Expected: FAIL with `Cannot find module './config' from 'src/composition/config.spec.ts'`.

- [ ] **Step 4: Implement — copy the env schema**

`v2/services/monitor/src/composition/config.ts` is the `ts` block of contracts.md §6.6(a) whose first line is `// v2/services/monitor/src/composition/config.ts`, copied verbatim:

```ts
// v2/services/monitor/src/composition/config.ts
import { z } from 'zod';
import { BaseEnvSchema, DatabaseEnvSchema } from '@jeeta/platform';

export const MonitorEnvSchema = z.object({
  ...BaseEnvSchema.shape,
  ...DatabaseEnvSchema.shape,
  HTTP_PORT: z.coerce.number().int().default(4160),
  /** Key ring (D40) of the monitor's SecretBox: seals alert_channels.sealed and probe_secrets.sealed (and the same
   *  sealed strings inside the local state file). */
  MONITOR_SECRET_KEYS_FILE: z.string().min(1),
  /** Host bind mount on the shared disk, owned by the monitor's user: state.json, starts.json, spool.ndjson (§(b)). */
  MONITOR_STATE_DIR: z.string().min(1).default('/var/lib/jeeta-monitor'),
  /** Console origin. The only link an alert may carry (spec §9.4). */
  MONITOR_CONSOLE_URL: z.url({ protocol: /^https$/ }),
  /** NATS monitoring endpoint on the compose network (spec §5.3: 8222). */
  MONITOR_NATS_MONITOR_URL: z.url().default('http://nats:8222'),
  /** `monitor.host-network` is up while any of these accepts a TCP connect (comma list host:port). */
  MONITOR_NETWORK_TARGETS: z.string().regex(/^[^,:\s]+:\d{1,5}(,[^,:\s]+:\d{1,5})*$/).default('1.1.1.1:53,8.8.8.8:53'),
  /** Comma list of paths whose filesystem usage `monitor.disk` reports; they must live on the shared disk. */
  MONITOR_DISK_PATHS: z.string().min(1).default('/var/lib/jeeta-monitor'),
  /** Optional read-only bind of the host's time-sync flag (systemd-timesyncd: /run/systemd/timesync/synchronized). */
  MONITOR_TIMESYNC_FLAG_FILE: z.string().min(1).optional(),
  /** Read-only bind of the host jobs' status files (§9.4): one `<job>.json` per HOST_JOBS entry. */
  MONITOR_JOBS_DIR: z.string().min(1).default('/run/jeeta/jobs'),
  /** Spec §9.1: 'workspace' (Google Workspace, Microsoft 365) → e-mail transport probe every 20 min;
   *  'small' (trial account, Yandex, cPanel, personal account) → every 60 min. No default: the installer decides. */
  MONITOR_PROBE_EMAIL_PROVIDER_CLASS: z.enum(['workspace', 'small']),
  /** The BUSINESS mailbox's documented daily send limit; probe traffic stays ≤ 5 % of it (spec §9.1). No default. */
  MONITOR_PROBE_EMAIL_DAILY_SEND_LIMIT: z.coerce.number().int().min(100).max(100_000),
  /** Local hour (MONITOR_TIMEZONE) of the daily P3 digest (spec §9.4). */
  MONITOR_DIGEST_HOUR: z.coerce.number().int().min(0).max(23).default(9),
  MONITOR_TIMEZONE: z.string().min(1).default('Europe/Istanbul'),
  /** GET /snapshot/stream clients at once (gateway + update.sh + spare); more → 503. */
  MONITOR_SNAPSHOT_STREAM_MAX_CLIENTS: z.coerce.number().int().min(1).max(16).default(4),
});
export type MonitorEnv = z.output<typeof MonitorEnvSchema>;
```

- [ ] **Step 5: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/composition/config.spec.ts`   Expected: PASS, 5 tests.

- [ ] **Step 6: The dead-letter publish of the bus (03-A1)**

`v2/libs/bus/src/publish-dead-letter.spec.ts`:

```ts
// Contract addition 03-A1 (plan 03): the monitor's advisory copies on v2.sys.dlq.monitor.
import { FakeClock } from '@jeeta/kernel';
import type { DlqRecord } from '@jeeta/contracts';
import { InMemoryBus, InMemoryBusNetwork } from './in-memory-bus';

const T = '01900000-0000-7000-8000-000000000001';
const record: DlqRecord = {
  source: 'advisory', service: 'conversation', consumer: 'conversation--mail', stream: 'V2_MAIL', seq: 42, subject: null,
  errorCode: 'MAX_DELIVERIES', detailCode: null, deliveryCount: 20, failedAt: '2026-10-02T00:00:00.000Z',
};

describe('MessageBus.publishDeadLetter (03-A1)', () => {
  it('reaches the monitor--dlq consumer once; the same <consumer>:<seq> is a duplicate; disconnected rejects', async () => {
    const clock = new FakeClock();
    const monitor = new InMemoryBus({ service: 'monitor', tenantId: T, clock, scheduler: clock, network: new InMemoryBusNetwork() });
    const got: DlqRecord[] = [];
    await monitor.consumeDeadLetters((r) => { got.push(r); return Promise.resolve(); });
    expect(await monitor.publishDeadLetter(record)).toMatchObject({ stream: 'V2_DLQ', duplicate: false });
    expect(await monitor.publishDeadLetter(record)).toMatchObject({ stream: 'V2_DLQ', duplicate: true });
    await monitor.settle();
    expect(got).toEqual([record]);
    expect(monitor.dlq()).toContainEqual(record);
    await expect(monitor.publishDeadLetter({ ...record, errorCode: 'NOT_A_CODE' } as unknown as DlqRecord)).rejects.toThrow();
    monitor.setConnected(false);
    await expect(monitor.publishDeadLetter({ ...record, seq: 43 })).rejects.toThrow(/disconnected/);
  });
});
```

Run: `pnpm --filter @jeeta/bus exec jest src/publish-dead-letter.spec.ts`. When Step 1 counted `publishDeadLetter` ≥ 1 it is expected to PASS (1 test): go to Step 7. Otherwise it FAILS with `TypeError: monitor.publishDeadLetter is not a function`; then apply the three edits below.

In `v2/libs/bus/src/message-bus.ts`, interface `MessageBus`, insert directly after the `consumeDeadLetters(…): Promise<ConsumerSubscription>;` member:

```ts
  /** 03-A1 (plan 03), monitor only (D106 advisory copies): validates `record` with DlqRecordSchema and publishes it with
   *  JetStream on v2.sys.dlq.<own service> with Nats-Msg-Id "<record.consumer>:<record.seq>" (the runner's id for the same
   *  message, so the duplicate window absorbs a race); resolves with the PubAck; rejects while disconnected. */
  publishDeadLetter(record: DlqRecord): Promise<PublishAck>;
```

In `v2/libs/bus/src/in-memory-bus.ts`, class `InMemoryBus`, insert directly after the `consumeDeadLetters` method (the file already imports `DlqRecordSchema` and `dlqSubject` for the runner's records):

```ts
  /** 03-A1 (plan 03): the monitor's advisory copies (D106), stored and delivered exactly like a runner-written record. */
  async publishDeadLetter(record: DlqRecord): Promise<PublishAck> {
    if (!this.connected) throw new Error('bus not available: disconnected');
    const parsed = DlqRecordSchema.parse(record);
    const ack = this.append(dlqSubject(this.service), JSON.stringify(parsed), `${parsed.consumer}:${parsed.seq}`);
    if (!ack.duplicate) this.dlqRecords.push(parsed);
    return ack;
  }
```

In `v2/libs/bus-nats/src/bus.ts`, add `DlqRecordSchema` to the value imports from `@jeeta/contracts` (next to `DlqRedriveRequestSchema`), and insert into class `NatsBus` directly after the `consumeDeadLetters` method:

```ts
  /** 03-A1 (plan 03): the monitor's advisory copies (D106) on v2.sys.dlq.<own service>, with the runner's Nats-Msg-Id. */
  async publishDeadLetter(record: DlqRecord): Promise<PublishAck> {
    const js = this.js;
    if (js === null || !this.connected) throw new Error('bus not available: disconnected');
    const parsed = DlqRecordSchema.parse(record);
    const ack = await js.publish(dlqSubject(this.o.service), JSON.stringify(parsed), { msgID: `${parsed.consumer}:${parsed.seq}` });
    return { stream: ack.stream as StreamName, seq: ack.seq, duplicate: ack.duplicate };
  }
```

In `docs/v2/contracts.md` §3.3, in the `interface MessageBus` block, insert the same `publishDeadLetter` member with its comment after `consumeDeadLetters`. Then:

```bash
pnpm --filter @jeeta/bus exec jest
pnpm --filter @jeeta/bus-nats exec tsc -p tsconfig.json --noEmit
pnpm --filter @jeeta/monitor exec tsc -p tsconfig.json --noEmit
```

Expected: every `@jeeta/bus` test passes (the new one included); both type-checks exit 0. The NATS path is proven end to end by Task 29 (`publishDeadLetter` over a real NATS reaches the monitor's `monitor--dlq` consumer).

- [ ] **Step 7: Commit**

```bash
git add services/monitor/package.json services/monitor/tsconfig.json services/monitor/tsconfig.build.json services/monitor/jest.config.cjs services/monitor/jest.contract.config.cjs services/monitor/src/composition tsconfig.json tsconfig.build.json pnpm-lock.yaml
git commit -m "feat(v2-monitor): monitor package skeleton and its env schema"
```

and, only when Step 6 applied the edits:

```bash
git add libs/bus/src libs/bus-nats/src ../docs/v2/contracts.md
git commit -m "feat(v2-bus): publishDeadLetter for the monitor's advisory copies (plan 03 contract addition 03-A1)"
```

---

### Task 2: The `v2_monitor` schema — Prisma model, reversible baseline, client factory, architecture test

Spec §7.6 "Sahip olduğu veri", §11.1 (tenant on every row, real foreign keys inside the service), §11.2 (reversible pairs, idempotent, three CI gates), §13.2 (fitness rules 1–7, 10); contracts §6.6(b) (the models, the raw SQL Prisma cannot express, one CHECK per enum column), §3.4.1 (the shared tables of the monitor's role: `consumed_events`, `processed_commands`, `audit_log` — no `outbox`, no `jobs`), §9.2, D2, D46, D82 (the client factory `createPrismaClient(connectionString, { max, schema? })`: the schema is passed to `new PrismaPg`, never parsed from the URL). Proven in scratch on 2026-10-02 against `postgres:16.15-alpine`: `migration.sql` applied twice gives an identical catalog snapshot (222 lines); `down.sql` → empty schema, `down.sql` again → still empty, re-up → identical; `prisma migrate diff --from-migrations … --to-schema … --exit-code` prints `No difference detected.` and exits 0; the contract test below passed 8/8.

**Files:**
- Create: `v2/services/monitor/prisma/schema.prisma`, `v2/services/monitor/prisma.config.ts`, `v2/services/monitor/prisma/migrations/migration_lock.toml`
- Create: `v2/services/monitor/prisma/migrations/20261002000000_baseline/migration.sql`, `down.sql`
- Create: `v2/services/monitor/src/adapters/outbound/persistence/prisma-client.ts`
- Create: `v2/deploy/env/monitor.env.example`
- Test: `v2/services/monitor/test/contracts/schema.pg.contract.spec.ts`, `v2/services/monitor/test/arch/monitor-architecture.spec.ts`

**Interfaces:**
- Consumes (plan 01c, `@jeeta/test-kit`, contracts §3.8): `requireDocker(): Promise<void>`, `startPostgres(): Promise<PgContainer>`, `createTestSchema(pg, { service: 'monitor', serviceDir }): Promise<TestSchema>` (runs `prisma migrate deploy` with `migrateUrl`; `runtimeUrl` carries `options=-c search_path=<schema>`); the CLIs `jeeta-migrate-down`, `jeeta-migration-roundtrip` of `@jeeta/persistence-pg` (plan 01b); `MonitorEnvSchema` (Task 1).
- Produces: `createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient` (contracts §9.2, D82: tests pass `{ max, schema: schema.schema }`, production `{ max: config.DB_POOL_MAX }` and no schema; nothing is parsed from the URL, so a plain `postgresql://…/<db>` URL binds to `public`), `export type { PrismaClient }` (`src/adapters/outbound/persistence/prisma-client.ts`); the service's Prisma CLI `services/monitor/node_modules/.bin/prisma migrate deploy --config prisma.config.ts` (`migrate:up`), which reads `DATABASE_URL` or the file named by `DATABASE_URL_FILE` (plan 04's console e2e migrates `e2e_monitor` in `public` with it); the generated client at `src/adapters/outbound/persistence/generated/` (git-ignored, contracts §11 b.10); tables `check_state`, `check_transitions`, `incidents`, `alerts`, `probe_runs`, `probe_steps`, `rollups_1m`, `maintenance_windows`, `alert_channels`, `probe_secrets`, `consumed_events`, `processed_commands`, `audit_log`.

- [ ] **Step 1: The Prisma schema, its config and the client factory**

`v2/services/monitor/prisma/schema.prisma` consists of exactly three parts, in this order, with nothing else:
1. the `generator client { … }` and `datasource db { … }` blocks of contracts §9.2 (the `prisma` code block that starts with `generator client {`), verbatim;
2. the `prisma` code block of contracts §6.6(b) (models `CheckState`, `CheckTransition`, `Incident`, `Alert`, `ProbeRun`, `ProbeStep`, `Rollup1m`, `MaintenanceWindow`, `AlertChannel`, `ProbeSecret`), verbatim;
3. from the `prisma` code block of contracts §3.4.1, the models `ConsumedEvent`, `ProcessedCommand` and `AuditLog`, verbatim (not `OutboxEvent`, not `Job`: the monitor has neither, §6.6(d)).

`v2/services/monitor/prisma.config.ts` (the same file as every service's, plan 02 Task 6):

```ts
import { readFileSync } from 'node:fs';
import { defineConfig } from 'prisma/config';

// Prisma 7 does not load .env files. DATABASE_URL, or the file named by DATABASE_URL_FILE (secrets are files,
// contracts D61, §9.2), is needed by migrate deploy / migrate diff --to-config-datasource; SHADOW_DATABASE_URL only
// for authoring and the parity gate. Both optional here so `prisma generate` runs without a database (§11 e.9).
const fromFile = (name: string): string | undefined => {
  const file = process.env[`${name}_FILE`];
  return file ? readFileSync(file, 'utf8').trim() : undefined;
};
const url = process.env['DATABASE_URL'] ?? fromFile('DATABASE_URL');
const shadowDatabaseUrl = process.env['SHADOW_DATABASE_URL'];

export default defineConfig({
  schema: 'prisma/schema.prisma',
  // PRISMA_MIGRATIONS_PATH lets jeeta-migration-roundtrip deploy one migration at a time from a staging dir.
  migrations: { path: process.env['PRISMA_MIGRATIONS_PATH'] ?? 'prisma/migrations' },
  ...(url ? { datasource: { url, ...(shadowDatabaseUrl ? { shadowDatabaseUrl } : {}) } } : {}),
});
```

`v2/services/monitor/src/adapters/outbound/persistence/prisma-client.ts`:

```ts
import { PrismaPg } from '@prisma/adapter-pg';
import { PrismaClient } from './generated/client';

export type { PrismaClient } from './generated/client';

/**
 * Prisma 7: the driver adapter is mandatory; the URL is passed in, never read from env here (contracts §11 b.6, §9.2).
 * `schema` is the second argument of `new PrismaPg` (contracts §9.2, D82): Prisma 7.10.0 qualifies model queries with
 * the adapter's schema (default `public`), and the `search_path` of a test URL reaches raw SQL only. Tests pass
 * `{ max, schema: schema.schema }`; production passes no schema. Nothing is parsed from the URL. The monitor's pool is
 * small (`DB_POOL_MAX`, 2): history writes are batched and every read is bounded (contracts §6.6(e)).
 */
export function createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient {
  return new PrismaClient({
    adapter: new PrismaPg({ connectionString, max: opts.max }, opts.schema === undefined ? undefined : { schema: opts.schema }),
  });
}
```

`v2/services/monitor/prisma/migrations/migration_lock.toml`:

```toml
# Please do not edit this file manually
# It should be added in your version-control system (e.g., Git)
provider = "postgresql"
```

```bash
pnpm --filter @jeeta/monitor run prisma:generate
cd services/monitor && pnpm exec prisma validate --config prisma.config.ts && cd ../..
```

Expected: `✔ Generated Prisma Client (7.10.0) to ./src/adapters/outbound/persistence/generated`; `The schema at prisma/schema.prisma is valid 🚀`.

- [ ] **Step 2: Write the failing tests**

`v2/services/monitor/test/contracts/schema.pg.contract.spec.ts`:

```ts
// Database rules the store ports cannot show (contracts §6.6(b), §3.4.1, D2): one CHECK per enum column, the
// maintenance window bound, the three partial unique indexes and the append-only audit_log.
import { resolve } from 'node:path';
import { createTestSchema, requireDocker, startPostgres, type PgContainer, type TestSchema } from '@jeeta/test-kit';
import { createPrismaClient, type PrismaClient } from '../../src/adapters/outbound/persistence/prisma-client';

jest.setTimeout(120_000);
const T = '01900000-0000-7000-8000-000000000001';
let pg: PgContainer;
let schema: TestSchema;
let db: PrismaClient;

beforeAll(async () => {
  await requireDocker();
  pg = await startPostgres();
  schema = await createTestSchema(pg, { service: 'monitor', serviceDir: resolve(__dirname, '../..') });
  db = createPrismaClient(schema.runtimeUrl, { max: 2, schema: schema.schema });
});
afterAll(async () => {
  await db?.$disconnect();
  await schema?.drop();
  await pg?.stop();
});

const exec = (sql: string, ...values: unknown[]): Promise<number> => db.$executeRawUnsafe(sql, ...values);
const incident = (id: string, ref: string, state: string): Promise<number> => exec(
  `INSERT INTO "incidents" ("id","tenantId","shortRef","rootCheckId","reasonCode","severity","state","openedAt","updatedAt")
   VALUES ($1, $2, $3, 'monitor.nats', 'DOWN', 'P1', $4, now(), now())`, id, T, ref, state);
const run = (id: string, state: string): Promise<number> => exec(
  `INSERT INTO "probe_runs" ("id","tenantId","kind","depth","trigger","turns","state","requestedBy","startedAt")
   VALUES ($1, $2, 'EMAIL', 'transport', 'SCHEDULE', 1, $3, '{"kind":"system","id":"monitor:test"}', now())`, id, T, state);

describe('monitor schema (baseline migration)', () => {
  it.each([
    [`INSERT INTO "check_state" ("tenantId","checkId","reporter","tier","state","since","updatedAt") VALUES ('${T}', 'x', 'monitor', 'K1', 'green', now(), now())`, 'check_state_state_check'],
    [`INSERT INTO "incidents" ("id","tenantId","shortRef","rootCheckId","reasonCode","severity","state","openedAt","updatedAt") VALUES ('i9', '${T}', 'R9', 'x', 'DOWN', 'P4', 'OPEN', now(), now())`, 'incidents_severity_check'],
    [`INSERT INTO "alert_channels" ("id","tenantId","kind","enabled","sealed","masked","updatedBy","updatedAt") VALUES ('c9', '${T}', 'SLACK', true, 's', 'm', '{}', now())`, 'alert_channels_kind_check'],
    [`INSERT INTO "audit_log" ("id","tenantId","at","actorKind","actorId","action","targetKind") VALUES ('a9', '${T}', now(), 'system', 'monitor:x', 'NOT_AN_ACTION', 'incident')`, 'audit_log_action_check'],
  ])('a value outside its vocabulary is refused: %#', async (sql, constraint) => {
    await expect(exec(sql)).rejects.toThrow(new RegExp(constraint));
  });

  it('a maintenance window lists at least one check and lasts at most 2 hours', async () => {
    const ins = (checks: string, hours: number): Promise<number> => exec(
      `INSERT INTO "maintenance_windows" ("id","tenantId","checkIds","startsAt","endsAt","reason","createdBy","createdAt")
       VALUES (gen_random_uuid()::text, $1, $2::text[], now(), now() + make_interval(hours => $3::int), 'r', '{}', now())`, T, checks, hours);
    await expect(ins('{mail.folder-sync}', 2)).resolves.toBe(1);
    await expect(ins('{mail.folder-sync}', 3)).rejects.toThrow(/maintenance_windows_duration_check/);
    await expect(ins('{}', 1)).rejects.toThrow(/maintenance_windows_duration_check/);
  });

  it('one unresolved incident per (root, reason) and per short ref; resolved ones do not count', async () => {
    await incident('i1', 'R1', 'OPEN');
    await expect(incident('i2', 'R2', 'ACKED')).rejects.toThrow(/incidents_one_unresolved/);
    await exec(`UPDATE "incidents" SET "state" = 'RESOLVED' WHERE "tenantId" = $1 AND "id" = 'i1'`, T);
    await expect(incident('i3', 'R1', 'OPEN')).resolves.toBe(1);
  });

  it('one RUNNING probe run per kind', async () => {
    await run('p1', 'RUNNING');
    await expect(run('p2', 'RUNNING')).rejects.toThrow(/probe_runs_one_running/);
    await expect(run('p3', 'PASSED')).resolves.toBe(1);
  });

  it('audit_log is append-only', async () => {
    await exec(`INSERT INTO "audit_log" ("id","tenantId","at","actorKind","actorId","action","targetKind") VALUES ('a1', $1, now(), 'system', 'monitor:x', 'INCIDENT_ACKED', 'incident')`, T);
    await expect(exec(`UPDATE "audit_log" SET "action" = 'ALERT_TESTED' WHERE "tenantId" = $1`, T)).rejects.toThrow(/append-only/);
  });
});
```

`v2/services/monitor/test/arch/monitor-architecture.spec.ts` (PLAN-RULES 3; Task 14 appends one more case):

```ts
// The architecture-fitness test of the monitor service (PLAN-RULES 3; spec §6.1, §13.2 rules 1, 2, 3, 4, 5, 6, 7, 10).
// Self-contained: it scans the sources with node:fs, so it does not depend on how the shared detectors walk services.
import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative, resolve, sep } from 'node:path';
import { MonitorEnvSchema } from '../../src/composition/config';

const ROOT = resolve(__dirname, '../..');                  // v2/services/monitor
const V2 = resolve(ROOT, '../..');                         // v2
const SRC = join(ROOT, 'src');

function walk(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) return ['generated', 'node_modules', 'dist'].includes(name) ? [] : walk(p);
    return p.endsWith('.ts') ? [p] : [];
  });
}
const rel = (p: string): string => relative(ROOT, p).split(sep).join('/');
const stripComments = (s: string): string => s.replace(/\/\*[\s\S]*?\*\//g, '').replace(/(^|[^:])\/\/.*$/gm, '$1');
const specifiers = (file: string): string[] => {
  const src = stripComments(readFileSync(file, 'utf8'));
  return [...src.matchAll(/(?:import|export)\s[^'"]*?from\s+['"]([^'"]+)['"]|import\s+['"]([^'"]+)['"]|import\(\s*['"]([^'"]+)['"]\s*\)|require\(\s*['"]([^'"]+)['"]\s*\)/g)]
    .map((m) => m[1] ?? m[2] ?? m[3] ?? m[4] ?? '');
};
const sources = walk(SRC).filter((f) => !f.endsWith('.spec.ts'));
const inLayer = (layer: string) => sources.filter((f) => rel(f).startsWith(`src/${layer}/`));

describe('monitor architecture (spec §6.1, §13.2)', () => {
  it('rule 1: domain/ and application/ import only their own layers, kernel, contracts (root) and the port packages', () => {
    const allowed = /^(\.{1,2}\/|@jeeta\/(kernel|contracts|bus|persistence)$)/;
    const bad = [...inLayer('domain'), ...inLayer('application')].flatMap((f) =>
      specifiers(f).filter((s) => !allowed.test(s)).map((s) => `${rel(f)} → ${s}`));
    expect(bad).toEqual([]);
    const domainToApplication = inLayer('domain').flatMap((f) => specifiers(f).filter((s) => s.includes('application/')).map((s) => `${rel(f)} → ${s}`));
    expect(domainToApplication).toEqual([]);
    const escapes = [...inLayer('domain'), ...inLayer('application')].flatMap((f) =>
      specifiers(f).filter((s) => s.startsWith('.') && (s.includes('/adapters/') || s.includes('/composition/'))).map((s) => `${rel(f)} → ${s}`));
    expect(escapes).toEqual([]);
  });

  it('rule 1 (fakes): no InMemory* fake, Recording* double or Buffer in domain/ and application/', () => {
    const bad = [...inLayer('domain'), ...inLayer('application')].filter((f) =>
      /\b(InMemory[A-Z]\w*|Recording[A-Z]\w*|Buffer)\b/.test(stripComments(readFileSync(f, 'utf8'))));
    expect(bad.map(rel)).toEqual([]);
  });

  it('rule 2: no clock, environment or timer in domain/ and application/', () => {
    // a global timer, not the kernel Scheduler port (`scheduler.setTimeout(...)` is how application code defers work)
    const banned = [/\bprocess\./, /\bDate\.now\(/, /new Date\(\s*\)/, /(?<![.\w])setTimeout\(/, /(?<![.\w])setInterval\(/, /\bperformance\./];
    const bad = [...inLayer('domain'), ...inLayer('application')].flatMap((f) => {
      const src = stripComments(readFileSync(f, 'utf8'));
      return banned.filter((re) => re.test(src)).map((re) => `${rel(f)}: ${re.source}`);
    });
    expect(bad).toEqual([]);
  });

  it('rules 3 and 4: no import of another service or of v1', () => {
    const bad = [...walk(SRC), ...walk(join(ROOT, 'test'))].flatMap((f) => specifiers(f)
      .filter((s) => /services\/(?!monitor\/)/.test(s) || /(^|\/)(backend|frontend|desktop)\//.test(s)).map((s) => `${rel(f)} → ${s}`));
    expect(bad).toEqual([]);
  });

  it('rule 5: each risky package has one import site', () => {
    const sites: Record<string, RegExp> = {
      nodemailer: /^src\/adapters\/outbound\/mail-client\//,
      '@jeeta/crypto': /^src\/(adapters\/outbound\/crypto\/|composition\/)/,
      '@jeeta/bus-nats': /^src\/composition\//,
      '@jeeta/persistence-pg': /^src\/(adapters\/outbound\/persistence\/|composition\/)/,
      '@jeeta/platform': /^src\/composition\//,
      '@prisma/adapter-pg': /^src\/adapters\/outbound\/persistence\/prisma-client\.ts$/,
      '@nestjs/common': /^src\/(adapters\/inbound\/http\/|composition\/)/,
      '@jeeta/contracts/probe-marker': /^$/,
      'node:child_process': /^$/,
    };
    const bad = sources.flatMap((f) => specifiers(f).filter((s) => sites[s] !== undefined && !sites[s].test(rel(f))).map((s) => `${rel(f)} → ${s}`));
    const generatedClient = sources.filter((f) => specifiers(f).some((s) => s.endsWith('/generated/client')) && !rel(f).startsWith('src/adapters/outbound/persistence/'));
    expect(bad).toEqual([]);
    expect(generatedClient.map(rel)).toEqual([]);
  });

  it('rule 6: every SQL statement on a monitor table names the tenant', () => {
    const tables = /"(check_state|check_transitions|incidents|alerts|probe_runs|probe_steps|rollups_1m|maintenance_windows|alert_channels|probe_secrets|audit_log|consumed_events|processed_commands)"/;
    const bad = walk(join(SRC, 'adapters/outbound/persistence')).flatMap((f) => {
      const src = stripComments(readFileSync(f, 'utf8'));
      return [...src.matchAll(/`([^`]*)`/g)].map((m) => m[1] ?? '')
        .filter((sql) => /\b(SELECT|UPDATE|DELETE|INSERT)\b/.test(sql) && tables.test(sql) && !sql.includes('"tenantId"'))
        .map((sql) => `${rel(f)}: ${sql.slice(0, 60)}`);
    });
    expect(bad).toEqual([]);
  });

  it('rule 7: every migration directory has migration.sql and down.sql', () => {
    const dir = join(ROOT, 'prisma/migrations');
    const missing = readdirSync(dir).filter((d) => statSync(join(dir, d)).isDirectory())
      .filter((d) => !existsSync(join(dir, d, 'migration.sql')) || !existsSync(join(dir, d, 'down.sql')));
    expect(missing).toEqual([]);
  });

  it('rule 10: deploy/env/monitor.env.example lists exactly the MonitorEnvSchema keys minus the *_FILE keys compose sets', () => {
    const composeSet = new Set(['NATS_NKEY_SEED_FILE', 'DATABASE_URL_FILE', 'MONITOR_SECRET_KEYS_FILE']);
    const template = readFileSync(join(V2, 'deploy/env/monitor.env.example'), 'utf8').split('\n')
      .map((l) => l.trim()).filter((l) => l !== '' && !l.startsWith('#')).map((l) => l.split('=')[0] ?? '');
    expect([...template].sort()).toEqual(Object.keys(MonitorEnvSchema.shape).filter((k) => !composeSet.has(k)).sort());
  });

  it('process.env is read only in composition/ (spec §6.1)', () => {
    const bad = sources.filter((f) => /\bprocess\.env\b/.test(stripComments(readFileSync(f, 'utf8'))) && !rel(f).startsWith('src/composition/'));
    expect(bad.map(rel)).toEqual([]);
  });

});
```

`v2/deploy/env/monitor.env.example` (fitness rule 10: the `MonitorEnvSchema` keys minus the three `*_FILE` keys compose sets in `environment:`, Task 27):

```text
# v2/deploy/env/monitor.env.example — the keys of MonitorEnvSchema (contracts §6.6(a)) minus the three *_FILE keys compose
# sets in `environment:` (NATS_NKEY_SEED_FILE, DATABASE_URL_FILE, MONITOR_SECRET_KEYS_FILE; contracts §9.5).
# Copy to deploy/env/monitor.env on the machine and set the three values marked INSTALL. No secret ever goes in this
# file (spec T18). Every key has a value: compose passes an empty `KEY=` as an empty string, which the schema refuses.
NODE_ENV=production
LOG_LEVEL=info
APP_VERSION=0.0.0-dev
SERVICE_INSTANCE=monitor-1
TENANT_ID=01900000-0000-7000-8000-000000000001
HTTP_HOST=0.0.0.0
HTTP_PORT=4160
NATS_URL=nats://nats:4222
DB_POOL_MAX=2
MONITOR_STATE_DIR=/var/lib/jeeta-monitor
# INSTALL: the console's public origin (the only link an alert carries, spec §9.4)
MONITOR_CONSOLE_URL=https://console.example.com
MONITOR_NATS_MONITOR_URL=http://nats:8222
MONITOR_NETWORK_TARGETS=1.1.1.1:53,8.8.8.8:53
MONITOR_DISK_PATHS=/var/lib/jeeta-monitor
MONITOR_TIMESYNC_FLAG_FILE=/run/host-timesync/synchronized
MONITOR_JOBS_DIR=/run/jeeta/jobs
# INSTALL: workspace (Google Workspace, Microsoft 365) or small (trial, Yandex, cPanel, personal), spec §9.1
MONITOR_PROBE_EMAIL_PROVIDER_CLASS=workspace
# INSTALL: the BUSINESS mailbox's documented daily send limit (probe traffic stays at 5 % of it)
MONITOR_PROBE_EMAIL_DAILY_SEND_LIMIT=2000
MONITOR_DIGEST_HOUR=9
MONITOR_TIMEZONE=Europe/Istanbul
MONITOR_SNAPSHOT_STREAM_MAX_CLIENTS=4
```

- [ ] **Step 3: Run them and see them fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.contract.config.cjs --runInBand test/contracts/schema.pg.contract.spec.ts`   Expected: FAIL, 8 tests, every one with `relation "check_state" does not exist` or the same message for its table (`prisma migrate deploy` found no migration to apply).

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs test/arch`   Expected: PASS, 9 tests — the package has no domain or adapter code yet; the suite is written now so that it guards every later task (its negative control is in Task 14).

- [ ] **Step 4: Implement the baseline pair**

The baseline is the DDL of `prisma migrate diff --from-empty --to-schema prisma/schema.prisma --script`, made re-runnable by hand (`CREATE TABLE/INDEX IF NOT EXISTS`; every foreign key and CHECK as `ALTER TABLE … DROP CONSTRAINT IF EXISTS` + `ADD CONSTRAINT`; no `CREATE SCHEMA`), preceded by the shared tables of §3.4.1 and followed by the raw SQL of §6.6(b) and one CHECK per enum column (D2; the values are the §8 vocabularies of `@jeeta/contracts`).

`v2/services/monitor/prisma/migrations/20261002000000_baseline/migration.sql`:

```sql
-- Baseline of v2_monitor (plan 03). Idempotent: every statement can run twice. Reverted exactly by down.sql.
-- First the shared tables of the monitor role (contracts §3.4.1: consumed_events, processed_commands, audit_log; no outbox, no jobs).

-- shared table consumed_events (@jeeta/persistence-pg) — contracts §3.4.1
CREATE TABLE IF NOT EXISTS "consumed_events" (
    "tenantId" TEXT NOT NULL,
    "consumer" TEXT NOT NULL,
    "eventId" TEXT NOT NULL,
    "eventType" TEXT NOT NULL,
    "consumedAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT "consumed_events_pkey" PRIMARY KEY ("tenantId", "consumer", "eventId")
);
CREATE INDEX IF NOT EXISTS "consumed_events_tenantId_consumedAt_idx" ON "consumed_events"("tenantId", "consumedAt");

-- shared table processed_commands (@jeeta/persistence-pg) — contracts §3.4.1
CREATE TABLE IF NOT EXISTS "processed_commands" (
    "tenantId" TEXT NOT NULL,
    "subject" TEXT NOT NULL,
    "idempotencyKey" TEXT NOT NULL,
    "requestHash" TEXT NOT NULL,
    "response" JSONB NOT NULL,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT "processed_commands_pkey" PRIMARY KEY ("tenantId", "subject", "idempotencyKey")
);
CREATE INDEX IF NOT EXISTS "processed_commands_tenantId_createdAt_idx" ON "processed_commands"("tenantId", "createdAt");

-- shared table audit_log (@jeeta/persistence-pg) — contracts §3.4.1
CREATE TABLE IF NOT EXISTS "audit_log" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "at" TIMESTAMPTZ(3) NOT NULL,
    "actorKind" TEXT NOT NULL,
    "actorId" TEXT NOT NULL,
    "action" TEXT NOT NULL,
    "targetKind" TEXT NOT NULL,
    "targetId" TEXT,
    "correlationId" TEXT,
    "detail" JSONB,
    CONSTRAINT "audit_log_pkey" PRIMARY KEY ("id"),
    CONSTRAINT "audit_log_actorKind_check" CHECK ("actorKind" IN ('operator', 'service', 'system', 'probe'))
);
CREATE INDEX IF NOT EXISTS "audit_log_tenantId_at_idx" ON "audit_log"("tenantId", "at");
CREATE INDEX IF NOT EXISTS "audit_log_tenantId_targetKind_targetId_idx" ON "audit_log"("tenantId", "targetKind", "targetId");
-- Append-only (spec §10.1): no UPDATE; DELETE only by the retention job (AuditLog.prune, rows older than 3 years).
CREATE OR REPLACE FUNCTION "audit_log_no_update"() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN RAISE EXCEPTION 'audit_log is append-only'; END $$;
DROP TRIGGER IF EXISTS "audit_log_no_update" ON "audit_log";
CREATE TRIGGER "audit_log_no_update" BEFORE UPDATE ON "audit_log" FOR EACH ROW EXECUTE FUNCTION "audit_log_no_update"();

-- The monitor tables (contracts §6.6(b)): the DDL of prisma migrate diff --from-empty --to-schema, made idempotent.
-- CreateTable
CREATE TABLE IF NOT EXISTS "check_state" (
    "tenantId" TEXT NOT NULL,
    "checkId" TEXT NOT NULL,
    "reporter" TEXT NOT NULL,
    "tier" TEXT NOT NULL,
    "state" TEXT NOT NULL,
    "since" TIMESTAMPTZ(3) NOT NULL,
    "observedAt" TIMESTAMPTZ(3),
    "detail" TEXT,
    "metrics" JSONB NOT NULL DEFAULT '{}',
    "ref" JSONB,
    "badStreak" INTEGER NOT NULL DEFAULT 0,
    "goodStreak" INTEGER NOT NULL DEFAULT 0,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,

    CONSTRAINT "check_state_pkey" PRIMARY KEY ("tenantId","checkId")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "check_transitions" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "checkId" TEXT NOT NULL,
    "fromState" TEXT NOT NULL,
    "toState" TEXT NOT NULL,
    "at" TIMESTAMPTZ(3) NOT NULL,
    "detail" TEXT,
    "incidentId" TEXT,

    CONSTRAINT "check_transitions_pkey" PRIMARY KEY ("id")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "incidents" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "shortRef" TEXT NOT NULL,
    "rootCheckId" TEXT NOT NULL,
    "reasonCode" TEXT NOT NULL,
    "severity" TEXT NOT NULL,
    "state" TEXT NOT NULL,
    "memberCheckIds" TEXT[] DEFAULT ARRAY[]::TEXT[],
    "cause" JSONB,
    "openedAt" TIMESTAMPTZ(3) NOT NULL,
    "alertedAt" TIMESTAMPTZ(3),
    "ackedAt" TIMESTAMPTZ(3),
    "ackedBy" JSONB,
    "ackSource" TEXT,
    "ackNote" TEXT,
    "resolvedAt" TIMESTAMPTZ(3),
    "escalationStep" INTEGER NOT NULL DEFAULT 0,
    "lastNotifiedAt" TIMESTAMPTZ(3),
    "reminderCount" INTEGER NOT NULL DEFAULT 0,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,

    CONSTRAINT "incidents_pkey" PRIMARY KEY ("id")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "alerts" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "incidentId" TEXT,
    "conversationId" TEXT,
    "kind" TEXT NOT NULL,
    "channel" TEXT NOT NULL,
    "severity" TEXT,
    "status" TEXT NOT NULL,
    "suppressedReason" TEXT,
    "reasonCode" TEXT NOT NULL,
    "providerMessageId" TEXT,
    "errorCode" TEXT,
    "durationMs" INTEGER,
    "createdAt" TIMESTAMPTZ(3) NOT NULL,

    CONSTRAINT "alerts_pkey" PRIMARY KEY ("id")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "probe_runs" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "kind" TEXT NOT NULL,
    "depth" TEXT NOT NULL,
    "trigger" TEXT NOT NULL,
    "turns" INTEGER NOT NULL,
    "state" TEXT NOT NULL,
    "failureClass" TEXT,
    "failureCode" TEXT,
    "failureTurn" INTEGER,
    "retryOfRunId" TEXT,
    "retryNo" INTEGER NOT NULL DEFAULT 0,
    "requestedBy" JSONB NOT NULL,
    "startedAt" TIMESTAMPTZ(3) NOT NULL,
    "finishedAt" TIMESTAMPTZ(3),
    "totalMs" INTEGER,

    CONSTRAINT "probe_runs_pkey" PRIMARY KEY ("id")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "probe_steps" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "runId" TEXT NOT NULL,
    "turn" INTEGER NOT NULL,
    "seq" INTEGER NOT NULL,
    "step" TEXT NOT NULL,
    "state" TEXT NOT NULL,
    "at" TIMESTAMPTZ(3) NOT NULL,
    "durationMs" INTEGER,
    "detail" TEXT,

    CONSTRAINT "probe_steps_pkey" PRIMARY KEY ("id")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "rollups_1m" (
    "tenantId" TEXT NOT NULL,
    "seriesKey" TEXT NOT NULL,
    "minute" TIMESTAMPTZ(3) NOT NULL,
    "samples" INTEGER NOT NULL,
    "upCount" INTEGER NOT NULL DEFAULT 0,
    "downCount" INTEGER NOT NULL DEFAULT 0,
    "unknownCount" INTEGER NOT NULL DEFAULT 0,
    "minMs" INTEGER,
    "maxMs" INTEGER,
    "sumMs" BIGINT,
    "p95Ms" INTEGER,

    CONSTRAINT "rollups_1m_pkey" PRIMARY KEY ("tenantId","seriesKey","minute")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "maintenance_windows" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "checkIds" TEXT[],
    "startsAt" TIMESTAMPTZ(3) NOT NULL,
    "endsAt" TIMESTAMPTZ(3) NOT NULL,
    "reason" TEXT NOT NULL,
    "createdBy" JSONB NOT NULL,
    "cancelledAt" TIMESTAMPTZ(3),
    "createdAt" TIMESTAMPTZ(3) NOT NULL,

    CONSTRAINT "maintenance_windows_pkey" PRIMARY KEY ("id")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "alert_channels" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "kind" TEXT NOT NULL,
    "enabled" BOOLEAN NOT NULL,
    "sealed" TEXT NOT NULL,
    "masked" TEXT NOT NULL,
    "verifiedAt" TIMESTAMPTZ(3),
    "lastOkAt" TIMESTAMPTZ(3),
    "lastCheckedAt" TIMESTAMPTZ(3),
    "lastErrorCode" TEXT,
    "updatedBy" JSONB NOT NULL,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,

    CONSTRAINT "alert_channels_pkey" PRIMARY KEY ("id")
);

-- CreateTable
CREATE TABLE IF NOT EXISTS "probe_secrets" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "kind" TEXT NOT NULL,
    "sealed" TEXT NOT NULL,
    "masked" TEXT NOT NULL,
    "verifiedAt" TIMESTAMPTZ(3),
    "lastErrorCode" TEXT,
    "deliveredToMailAt" TIMESTAMPTZ(3),
    "updatedBy" JSONB NOT NULL,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,

    CONSTRAINT "probe_secrets_pkey" PRIMARY KEY ("id")
);

-- CreateIndex
CREATE INDEX IF NOT EXISTS "check_transitions_tenantId_checkId_at_idx" ON "check_transitions"("tenantId", "checkId", "at");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "check_transitions_tenantId_at_idx" ON "check_transitions"("tenantId", "at");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "incidents_tenantId_state_openedAt_idx" ON "incidents"("tenantId", "state", "openedAt");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "incidents_tenantId_rootCheckId_openedAt_idx" ON "incidents"("tenantId", "rootCheckId", "openedAt");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "alerts_tenantId_createdAt_idx" ON "alerts"("tenantId", "createdAt");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "alerts_tenantId_incidentId_idx" ON "alerts"("tenantId", "incidentId");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "probe_runs_tenantId_kind_depth_startedAt_idx" ON "probe_runs"("tenantId", "kind", "depth", "startedAt");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "probe_runs_tenantId_state_idx" ON "probe_runs"("tenantId", "state");

-- CreateIndex
CREATE UNIQUE INDEX IF NOT EXISTS "probe_steps_tenantId_runId_seq_key" ON "probe_steps"("tenantId", "runId", "seq");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "rollups_1m_tenantId_minute_idx" ON "rollups_1m"("tenantId", "minute");

-- CreateIndex
CREATE INDEX IF NOT EXISTS "maintenance_windows_tenantId_endsAt_idx" ON "maintenance_windows"("tenantId", "endsAt");

-- CreateIndex
CREATE UNIQUE INDEX IF NOT EXISTS "alert_channels_tenantId_kind_key" ON "alert_channels"("tenantId", "kind");

-- CreateIndex
CREATE UNIQUE INDEX IF NOT EXISTS "probe_secrets_tenantId_kind_key" ON "probe_secrets"("tenantId", "kind");

-- AddForeignKey
ALTER TABLE "check_transitions" DROP CONSTRAINT IF EXISTS "check_transitions_incidentId_fkey";
ALTER TABLE "check_transitions" ADD CONSTRAINT "check_transitions_incidentId_fkey" FOREIGN KEY ("incidentId") REFERENCES "incidents"("id") ON DELETE SET NULL ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "alerts" DROP CONSTRAINT IF EXISTS "alerts_incidentId_fkey";
ALTER TABLE "alerts" ADD CONSTRAINT "alerts_incidentId_fkey" FOREIGN KEY ("incidentId") REFERENCES "incidents"("id") ON DELETE SET NULL ON UPDATE CASCADE;

-- AddForeignKey
ALTER TABLE "probe_steps" DROP CONSTRAINT IF EXISTS "probe_steps_runId_fkey";
ALTER TABLE "probe_steps" ADD CONSTRAINT "probe_steps_runId_fkey" FOREIGN KEY ("runId") REFERENCES "probe_runs"("id") ON DELETE CASCADE ON UPDATE CASCADE;

-- Raw SQL Prisma cannot express (contracts §6.6(b))
CREATE UNIQUE INDEX IF NOT EXISTS "incidents_one_unresolved"
  ON "incidents"("tenantId", "rootCheckId", "reasonCode") WHERE "state" IN ('OPEN', 'ACKED');
CREATE UNIQUE INDEX IF NOT EXISTS "incidents_short_ref_unresolved"
  ON "incidents"("tenantId", "shortRef") WHERE "state" IN ('OPEN', 'ACKED');
CREATE UNIQUE INDEX IF NOT EXISTS "probe_runs_one_running"
  ON "probe_runs"("tenantId", "kind") WHERE "state" = 'RUNNING';
ALTER TABLE "maintenance_windows" DROP CONSTRAINT IF EXISTS "maintenance_windows_duration_check";
ALTER TABLE "maintenance_windows" ADD CONSTRAINT "maintenance_windows_duration_check"
  CHECK ("endsAt" > "startsAt" AND "endsAt" - "startsAt" <= INTERVAL '2 hours' AND cardinality("checkIds") >= 1);

-- One CHECK per enum column (D2); the values are the §8 vocabularies of @jeeta/contracts.
ALTER TABLE "check_state" DROP CONSTRAINT IF EXISTS "check_state_reporter_check";
ALTER TABLE "check_state" ADD CONSTRAINT "check_state_reporter_check" CHECK ("reporter" IN ('auth', 'mail', 'conversation', 'agent', 'phone', 'monitor', 'gateway'));
ALTER TABLE "check_state" DROP CONSTRAINT IF EXISTS "check_state_tier_check";
ALTER TABLE "check_state" ADD CONSTRAINT "check_state_tier_check" CHECK ("tier" IN ('K1', 'K2', 'K3'));
ALTER TABLE "check_state" DROP CONSTRAINT IF EXISTS "check_state_state_check";
ALTER TABLE "check_state" ADD CONSTRAINT "check_state_state_check" CHECK ("state" IN ('up', 'down', 'unknown'));
ALTER TABLE "check_transitions" DROP CONSTRAINT IF EXISTS "check_transitions_fromState_check";
ALTER TABLE "check_transitions" ADD CONSTRAINT "check_transitions_fromState_check" CHECK ("fromState" IN ('up', 'down', 'unknown'));
ALTER TABLE "check_transitions" DROP CONSTRAINT IF EXISTS "check_transitions_toState_check";
ALTER TABLE "check_transitions" ADD CONSTRAINT "check_transitions_toState_check" CHECK ("toState" IN ('up', 'down', 'unknown'));
ALTER TABLE "incidents" DROP CONSTRAINT IF EXISTS "incidents_reasonCode_check";
ALTER TABLE "incidents" ADD CONSTRAINT "incidents_reasonCode_check" CHECK ("reasonCode" IN ('DOWN', 'NO_EVIDENCE'));
ALTER TABLE "incidents" DROP CONSTRAINT IF EXISTS "incidents_severity_check";
ALTER TABLE "incidents" ADD CONSTRAINT "incidents_severity_check" CHECK ("severity" IN ('P1', 'P2', 'P3'));
ALTER TABLE "incidents" DROP CONSTRAINT IF EXISTS "incidents_state_check";
ALTER TABLE "incidents" ADD CONSTRAINT "incidents_state_check" CHECK ("state" IN ('OPEN', 'ACKED', 'RESOLVED'));
ALTER TABLE "incidents" DROP CONSTRAINT IF EXISTS "incidents_ackSource_check";
ALTER TABLE "incidents" ADD CONSTRAINT "incidents_ackSource_check" CHECK ("ackSource" IN ('CONSOLE', 'TELEGRAM'));
ALTER TABLE "alerts" DROP CONSTRAINT IF EXISTS "alerts_kind_check";
ALTER TABLE "alerts" ADD CONSTRAINT "alerts_kind_check" CHECK ("kind" IN ('INCIDENT_OPENED', 'SEVERITY_RAISED', 'INCIDENT_ESCALATED', 'INCIDENT_REMINDER', 'INCIDENT_RESOLVED', 'ATTENTION', 'ATTENTION_SUMMARY', 'DAILY_DIGEST', 'TEST'));
ALTER TABLE "alerts" DROP CONSTRAINT IF EXISTS "alerts_channel_check";
ALTER TABLE "alerts" ADD CONSTRAINT "alerts_channel_check" CHECK ("channel" IN ('TELEGRAM', 'NTFY', 'EMAIL'));
ALTER TABLE "alerts" DROP CONSTRAINT IF EXISTS "alerts_severity_check";
ALTER TABLE "alerts" ADD CONSTRAINT "alerts_severity_check" CHECK ("severity" IN ('P1', 'P2', 'P3'));
ALTER TABLE "alerts" DROP CONSTRAINT IF EXISTS "alerts_status_check";
ALTER TABLE "alerts" ADD CONSTRAINT "alerts_status_check" CHECK ("status" IN ('SENT', 'FAILED', 'SUPPRESSED'));
ALTER TABLE "alerts" DROP CONSTRAINT IF EXISTS "alerts_suppressedReason_check";
ALTER TABLE "alerts" ADD CONSTRAINT "alerts_suppressedReason_check" CHECK ("suppressedReason" IN ('WARMUP', 'MAINTENANCE', 'NOT_CONFIGURED', 'DISABLED'));
ALTER TABLE "probe_runs" DROP CONSTRAINT IF EXISTS "probe_runs_kind_check";
ALTER TABLE "probe_runs" ADD CONSTRAINT "probe_runs_kind_check" CHECK ("kind" IN ('EMAIL', 'WHATSAPP', 'INSTAGRAM'));
ALTER TABLE "probe_runs" DROP CONSTRAINT IF EXISTS "probe_runs_depth_check";
ALTER TABLE "probe_runs" ADD CONSTRAINT "probe_runs_depth_check" CHECK ("depth" IN ('transport', 'full'));
ALTER TABLE "probe_runs" DROP CONSTRAINT IF EXISTS "probe_runs_trigger_check";
ALTER TABLE "probe_runs" ADD CONSTRAINT "probe_runs_trigger_check" CHECK ("trigger" IN ('SCHEDULE', 'RETRY', 'OPERATOR', 'CANARY'));
ALTER TABLE "probe_runs" DROP CONSTRAINT IF EXISTS "probe_runs_state_check";
ALTER TABLE "probe_runs" ADD CONSTRAINT "probe_runs_state_check" CHECK ("state" IN ('RUNNING', 'PASSED', 'FAILED', 'DEFERRED', 'ABORTED'));
ALTER TABLE "probe_runs" DROP CONSTRAINT IF EXISTS "probe_runs_failureClass_check";
ALTER TABLE "probe_runs" ADD CONSTRAINT "probe_runs_failureClass_check" CHECK ("failureClass" IN ('PROBE_SIDE', 'SYSTEM_SIDE', 'MARKER_LOST', 'AMBIGUOUS'));
ALTER TABLE "probe_runs" DROP CONSTRAINT IF EXISTS "probe_runs_failureCode_check";
ALTER TABLE "probe_runs" ADD CONSTRAINT "probe_runs_failureCode_check" CHECK ("failureCode" IN ('PROBE_SEND_FAILED', 'PROBE_MAILBOX_UNREADABLE', 'PROBE_ACCOUNT_UNAVAILABLE', 'PROBE_INTERNAL', 'INBOUND_NOT_SEEN', 'NO_REPLY', 'WRONG_THREAD', 'WRONG_CONTENT', 'THREAD_NOT_GROWN', 'DEVICE_UNAVAILABLE', 'MARKER_MISSING'));
ALTER TABLE "probe_steps" DROP CONSTRAINT IF EXISTS "probe_steps_step_check";
ALTER TABLE "probe_steps" ADD CONSTRAINT "probe_steps_step_check" CHECK ("step" IN ('mail.inbound-announced', 'mail.inbound-received', 'phone.im-inbound-observed', 'conversation.turn-ingested', 'agent.attempt-started', 'agent.decided', 'conversation.send-requested', 'mail.permit-granted', 'mail.smtp-accepted', 'phone.permit-granted', 'phone.tap-done', 'phone.send-verified', 'conversation.turn-settled', 'monitor.probe-sent', 'monitor.probe-reply-seen', 'monitor.probe-reply-verified'));
ALTER TABLE "probe_steps" DROP CONSTRAINT IF EXISTS "probe_steps_state_check";
ALTER TABLE "probe_steps" ADD CONSTRAINT "probe_steps_state_check" CHECK ("state" IN ('OK', 'FAILED', 'MISSING'));
ALTER TABLE "alert_channels" DROP CONSTRAINT IF EXISTS "alert_channels_kind_check";
ALTER TABLE "alert_channels" ADD CONSTRAINT "alert_channels_kind_check" CHECK ("kind" IN ('TELEGRAM', 'NTFY', 'EMAIL', 'DEADMAN'));
ALTER TABLE "probe_secrets" DROP CONSTRAINT IF EXISTS "probe_secrets_kind_check";
ALTER TABLE "probe_secrets" ADD CONSTRAINT "probe_secrets_kind_check" CHECK ("kind" IN ('PROBE_MAILBOX', 'PROBE_MARKER_KEY'));
ALTER TABLE "audit_log" DROP CONSTRAINT IF EXISTS "audit_log_action_check";
ALTER TABLE "audit_log" ADD CONSTRAINT "audit_log_action_check" CHECK ("action" IN ('INCIDENT_ACKED', 'MAINTENANCE_SET', 'MAINTENANCE_CANCELLED', 'PROBE_REQUESTED', 'ALERT_TESTED', 'ALERT_CHANNEL_SET', 'PROBE_MAILBOX_SET', 'PROBE_MARKER_KEY_CREATED', 'DLQ_REDRIVEN', 'RECOVERY_REQUESTED', 'SECRETS_REWRAPPED'));
```

`v2/services/monitor/prisma/migrations/20261002000000_baseline/down.sql`:

```sql
-- Reverts 20261002000000_baseline exactly. Idempotent, and a no-op when already reverted.
ALTER TABLE IF EXISTS "audit_log" DROP CONSTRAINT IF EXISTS "audit_log_action_check";
ALTER TABLE IF EXISTS "probe_secrets" DROP CONSTRAINT IF EXISTS "probe_secrets_kind_check";
ALTER TABLE IF EXISTS "alert_channels" DROP CONSTRAINT IF EXISTS "alert_channels_kind_check";
ALTER TABLE IF EXISTS "probe_steps" DROP CONSTRAINT IF EXISTS "probe_steps_state_check";
ALTER TABLE IF EXISTS "probe_steps" DROP CONSTRAINT IF EXISTS "probe_steps_step_check";
ALTER TABLE IF EXISTS "probe_runs" DROP CONSTRAINT IF EXISTS "probe_runs_failureCode_check";
ALTER TABLE IF EXISTS "probe_runs" DROP CONSTRAINT IF EXISTS "probe_runs_failureClass_check";
ALTER TABLE IF EXISTS "probe_runs" DROP CONSTRAINT IF EXISTS "probe_runs_state_check";
ALTER TABLE IF EXISTS "probe_runs" DROP CONSTRAINT IF EXISTS "probe_runs_trigger_check";
ALTER TABLE IF EXISTS "probe_runs" DROP CONSTRAINT IF EXISTS "probe_runs_depth_check";
ALTER TABLE IF EXISTS "probe_runs" DROP CONSTRAINT IF EXISTS "probe_runs_kind_check";
ALTER TABLE IF EXISTS "alerts" DROP CONSTRAINT IF EXISTS "alerts_suppressedReason_check";
ALTER TABLE IF EXISTS "alerts" DROP CONSTRAINT IF EXISTS "alerts_status_check";
ALTER TABLE IF EXISTS "alerts" DROP CONSTRAINT IF EXISTS "alerts_severity_check";
ALTER TABLE IF EXISTS "alerts" DROP CONSTRAINT IF EXISTS "alerts_channel_check";
ALTER TABLE IF EXISTS "alerts" DROP CONSTRAINT IF EXISTS "alerts_kind_check";
ALTER TABLE IF EXISTS "incidents" DROP CONSTRAINT IF EXISTS "incidents_ackSource_check";
ALTER TABLE IF EXISTS "incidents" DROP CONSTRAINT IF EXISTS "incidents_state_check";
ALTER TABLE IF EXISTS "incidents" DROP CONSTRAINT IF EXISTS "incidents_severity_check";
ALTER TABLE IF EXISTS "incidents" DROP CONSTRAINT IF EXISTS "incidents_reasonCode_check";
ALTER TABLE IF EXISTS "check_transitions" DROP CONSTRAINT IF EXISTS "check_transitions_toState_check";
ALTER TABLE IF EXISTS "check_transitions" DROP CONSTRAINT IF EXISTS "check_transitions_fromState_check";
ALTER TABLE IF EXISTS "check_state" DROP CONSTRAINT IF EXISTS "check_state_state_check";
ALTER TABLE IF EXISTS "check_state" DROP CONSTRAINT IF EXISTS "check_state_tier_check";
ALTER TABLE IF EXISTS "check_state" DROP CONSTRAINT IF EXISTS "check_state_reporter_check";
ALTER TABLE IF EXISTS "maintenance_windows" DROP CONSTRAINT IF EXISTS "maintenance_windows_duration_check";
DROP INDEX IF EXISTS "probe_runs_one_running";
DROP INDEX IF EXISTS "incidents_short_ref_unresolved";
DROP INDEX IF EXISTS "incidents_one_unresolved";
DROP TABLE IF EXISTS "probe_steps";
DROP TABLE IF EXISTS "probe_runs";
DROP TABLE IF EXISTS "alerts";
DROP TABLE IF EXISTS "check_transitions";
DROP TABLE IF EXISTS "incidents";
DROP TABLE IF EXISTS "check_state";
DROP TABLE IF EXISTS "rollups_1m";
DROP TABLE IF EXISTS "maintenance_windows";
DROP TABLE IF EXISTS "alert_channels";
DROP TABLE IF EXISTS "probe_secrets";
-- shared tables (@jeeta/persistence-pg) — contracts §3.4.1, the monitor's role
DROP TRIGGER IF EXISTS "audit_log_no_update" ON "audit_log";
DROP FUNCTION IF EXISTS "audit_log_no_update"();
DROP TABLE IF EXISTS "audit_log";
DROP TABLE IF EXISTS "processed_commands";
DROP TABLE IF EXISTS "consumed_events";
```

- [ ] **Step 5: Run them and see them pass, then prove the round trip and the parity gate**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.contract.config.cjs --runInBand test/contracts/schema.pg.contract.spec.ts`   Expected: PASS, 8 tests.

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs test/arch`   Expected: PASS, 9 tests.

Spec §11.2 gates 1 and 2 and the owner's up → down → up rule, on a throw-away PostgreSQL 16:

```bash
docker run -d --name jeeta-v2-monitor-rt --label jeeta-v2-test=1 -e POSTGRES_PASSWORD=rt -p 127.0.0.1::5432 \
  --health-cmd 'pg_isready -U postgres -d postgres' --health-interval 1s --health-timeout 2s --health-retries 30 \
  postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea
until [ "$(docker inspect -f '{{.State.Health.Status}}' jeeta-v2-monitor-rt)" = healthy ]; do sleep 1; done
PGPORT=$(docker port jeeta-v2-monitor-rt 5432/tcp | cut -d: -f2)
export ADMIN_DATABASE_URL="postgresql://postgres:rt@127.0.0.1:$PGPORT/postgres"
pnpm --filter @jeeta/monitor exec jeeta-migration-roundtrip --service-dir . --url-env DATABASE_URL
```

Expected: the baseline goes up, down twice (the second a no-op), the whole chain down again (no-op) and up again with an identical catalog; the last line is `round trip OK for monitor`.

```bash
docker exec jeeta-v2-monitor-rt psql -U postgres -c 'CREATE DATABASE monitor_dev' -c 'CREATE DATABASE monitor_shadow'
cd services/monitor
export DATABASE_URL="postgresql://postgres:rt@127.0.0.1:$PGPORT/monitor_dev" SHADOW_DATABASE_URL="postgresql://postgres:rt@127.0.0.1:$PGPORT/monitor_shadow"
pnpm run migrate:up && pnpm run migrate:down --all && pnpm run migrate:up
docker exec jeeta-v2-monitor-rt psql -U postgres -d monitor_dev -Atc "SELECT count(*) FROM pg_tables WHERE schemaname = 'public' AND tablename <> '_prisma_migrations'"
pnpm exec prisma migrate diff --config prisma.config.ts --from-migrations prisma/migrations --to-schema prisma/schema.prisma --exit-code
cd ../.. && docker rm -f jeeta-v2-monitor-rt && unset DATABASE_URL SHADOW_DATABASE_URL ADMIN_DATABASE_URL
```

Expected: both `migrate:up` runs end with `All migrations have been successfully applied.`; `migrate:down --all` reverts `20261002000000_baseline`; the count prints `13`; the parity gate (spec §11.2 gate 3) prints `No difference detected.` and exits 0 (exit 2 = drift: fix `schema.prisma` or the baseline, never the gate).

- [ ] **Step 6: Commit**

```bash
git add services/monitor/prisma services/monitor/prisma.config.ts services/monitor/src/adapters/outbound/persistence/prisma-client.ts services/monitor/test/contracts/schema.pg.contract.spec.ts services/monitor/test/arch deploy/env/monitor.env.example
git commit -m "feat(v2-monitor): v2_monitor baseline as a reversible migration pair, the client factory and the architecture test"
```

---

### Task 3: The per-check state machine (K1, K2, condition, heartbeat, single-sample, staleness)

Spec §9.1 (tiers, cadence, timeout < cadence), §9.2, §9.3 ("Durum makinesi", the window rule, single-sample exceptions, `unknown` never condemns), §6.4 (clock-step suppression); contracts §6.6(h) "State machine", §8.11 `CHECK_CATALOG` / `checkCatalogEntry` (an exact-id row wins over its pattern), D214, 03-A6 (`unknown` keeps streaks and window; an unknown id gets a P3 K1 fallback row). Review Focus 3: a stuck sampler must go grey at 2c and a flapping port must turn red by the window rule.

**Files:**
- Create: `v2/services/monitor/src/domain/checks/check-id.ts`, `v2/services/monitor/src/domain/checks/state-machine.ts`
- Test: `v2/services/monitor/src/domain/checks/state-machine.spec.ts`

**Interfaces:**
- Consumes: from `@jeeta/contracts` (plan 01a, generated from contracts §8.11, §6.6(h)): `checkCatalogEntry(checkId: string): CheckCatalogEntry | null`, `type CheckCatalogEntry`, `STATE_MACHINE`, `SINGLE_SAMPLE_DOWN`, `SAMPLE_STALE_FACTOR`, the types `CheckState`, `CheckTier`, `CheckRule`, `Severity`, `Metrics`, `CauseRef`, `ServiceName`.
- Produces: `patternOf(checkId: string): string`, `subjectOf(checkId: string): string | null`, `matchesPattern(checkId: string, pattern: string): boolean`, `catalogRow(checkId: string, reporter: ServiceName): CheckCatalogEntry`, `isKnownPattern(pattern: string): boolean` (`check-id.ts`); `interface CheckSample { state; observedAtMs; detail; metrics; ref }`, `interface CheckEntry` (checkId, reporter, tier, rule, severity, cadenceMs, state, sinceMs, observedAtMs, detail, metrics, ref, badStreak, goodStreak, window, unknownSinceMono, notUpSinceMono, lastSampleMono), `interface Transition { checkId; from; to; atMs; detail }`, `newEntry(checkId, reporter, row, nowMono, nowMs): CheckEntry`, `isSingleSampleDown(checkId: string, metrics: Metrics): boolean`, `applySample(e: CheckEntry, s: CheckSample, nowMono: number, nowMs: number): Transition | null`, `applyStaleness(e: CheckEntry, nowMono: number, nowMs: number, clockStepSuppressed: boolean): Transition | null` (`state-machine.ts`).

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/domain/checks/state-machine.spec.ts`:

```ts
import { checkCatalogEntry } from '@jeeta/contracts';
import { catalogRow, matchesPattern, patternOf, subjectOf } from './check-id';
import { applySample, applyStaleness, newEntry, type CheckEntry, type CheckSample } from './state-machine';

const T0 = Date.parse('2026-10-02T00:00:00.000Z');

function entry(checkId: string, reporter: Parameters<typeof newEntry>[1] = 'monitor'): CheckEntry {
  return newEntry(checkId, reporter, catalogRow(checkId, reporter), 0, T0);
}
/** Feeds `states` one per second (monotonic s = index + 1) and returns the state after each. */
function feed(e: CheckEntry, states: Array<'up' | 'down' | 'unknown'>, metrics: CheckSample['metrics'] = {}): string[] {
  const out: string[] = [];
  let i = (e.lastSampleMono ?? 0) / 1000;
  for (const state of states) {
    i += 1;
    applySample(e, { state, observedAtMs: T0 + i * 1000, detail: null, metrics, ref: null }, i * 1000, T0 + i * 1000);
    out.push(e.state);
  }
  return out;
}

describe('check ids', () => {
  it('splits pattern and subject and matches exact ids before patterns', () => {
    expect(patternOf('mail.imap-session:0192')).toBe('mail.imap-session');
    expect(subjectOf('monitor.nats')).toBeNull();
    expect(matchesPattern('monitor.tcp:postgres', 'monitor.tcp')).toBe(true);
    expect(matchesPattern('monitor.tcp:postgres', 'monitor.tcp:nats-client')).toBe(false);
    expect(catalogRow('monitor.tcp:postgres', 'monitor').severity).toBe('P1');
    expect(catalogRow('monitor.tcp:auth-http', 'monitor').severity).toBe('P2');
  });
  it('shows an id the catalog does not know as P3 so it never pages', () => {
    expect(checkCatalogEntry('mail.no-such-check')).toBeNull();
    expect(catalogRow('mail.no-such-check', 'mail')).toMatchObject({ severity: 'P3', rule: 'K1', reportedBy: 'mail' });
  });
});

describe('K1 rule (spec §9.3)', () => {
  it('starts unknown, goes up on the first good sample, down only on the 5th consecutive bad sample', () => {
    const e = entry('monitor.tcp:auth-http');
    expect(e.state).toBe('unknown');
    expect(feed(e, ['up'])).toEqual(['up']);
    expect(feed(e, ['down', 'down', 'down', 'down'])).toEqual(['up', 'up', 'up', 'up']);
    expect(e.badStreak).toBe(4);
    expect(feed(e, ['down'])).toEqual(['down']);
  });
  it('needs 30 consecutive good samples to come back up', () => {
    const e = entry('monitor.tcp:auth-http');
    feed(e, ['up', 'down', 'down', 'down', 'down', 'down']);
    const back = feed(e, Array<'up'>(30).fill('up'));
    expect(back.slice(0, 29).every((s) => s === 'down')).toBe(true);
    expect(back[29]).toBe('up');
  });
  it('goes down when more than half of the last 60 s were bad, once the window holds 10 samples', () => {
    const e = entry('monitor.tcp:auth-http');
    // alternating 3 bad / 1 good never reaches 5 in a row, but 75 % bad
    const flapping = Array.from({ length: 12 }, (_, i) => (i % 4 === 3 ? 'up' : 'down') as 'up' | 'down');
    const states = feed(e, ['up', ...flapping]);
    expect(states.includes('down')).toBe(true);
    expect(states.indexOf('down')).toBeGreaterThanOrEqual(9); // not before 10 samples are in the window
  });
  it('an unknown sample makes the check unknown at once and keeps the streak', () => {
    const e = entry('monitor.tcp:auth-http');
    feed(e, ['up', 'down', 'down', 'down']);
    expect(feed(e, ['unknown'])).toEqual(['unknown']);
    expect(e.badStreak).toBe(3);
    expect(feed(e, ['down', 'down'])).toEqual(['unknown', 'down']);
  });
  it('ignores a sample whose observedAt did not grow (the same reading twice)', () => {
    const e = entry('monitor.tcp:auth-http');
    const s: CheckSample = { state: 'down', observedAtMs: T0 + 5000, detail: null, metrics: {}, ref: null };
    for (let i = 0; i < 10; i += 1) applySample(e, s, 5000 + i, T0 + 5000 + i);
    expect(e.badStreak).toBe(1);
  });
});

describe('K2 and condition rules', () => {
  it('K2 goes down on 2 bad and up on 2 good', () => {
    const e = entry('mail.smtp-reachable:0192', 'mail');
    expect(feed(e, ['up', 'down', 'down', 'up', 'up'])).toEqual(['up', 'up', 'down', 'down', 'up']);
  });
  it('a condition check takes the evaluated state as it is', () => {
    const e = entry('monitor.crash-loop:mail');
    expect(feed(e, ['up', 'down', 'up'])).toEqual(['up', 'down', 'up']);
  });
});

describe('single-sample exceptions', () => {
  it('one failed IMAP NOOP is down at once', () => {
    const e = entry('mail.imap-session:0192', 'mail');
    expect(feed(e, ['up', 'down'])).toEqual(['up', 'down']);
  });
  it('phone.device is down at once only for absent | unauthorized | offline', () => {
    const lost = entry('phone.device:d1', 'phone');
    expect(feed(lost, ['up', 'down'], { 'device.state': 'absent' })).toEqual(['up', 'down']);
    const other = entry('phone.device:d1', 'phone');
    expect(feed(other, ['up', 'down'], { 'device.state': 'online' })).toEqual(['up', 'up']);
  });
});

describe('staleness (spec §9.1: a stuck sampler never stays green)', () => {
  it('turns a check unknown when its newest sample is older than 2c, except while the clock step is suppressed', () => {
    const e = entry('monitor.tcp:auth-http');
    feed(e, ['up']);
    expect(applyStaleness(e, 2_500, T0 + 3_000, false)).toBeNull();          // 2 s old: fine (2c = 2 s)
    expect(applyStaleness(e, 3_500, T0 + 3_500, true)).toBeNull();           // suppressed
    expect(applyStaleness(e, 3_500, T0 + 3_500, false)).toMatchObject({ from: 'up', to: 'unknown' });
    expect(e.detail).toBe('STALE_SAMPLE');
    expect(e.unknownSinceMono).toBe(3_500);
  });
  it('never applies to checks the monitor computes every tick', () => {
    const e = entry('monitor.heartbeat:mail');
    feed(e, ['up']);
    expect(applyStaleness(e, 99_000, T0 + 99_000, false)).toBeNull();
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/checks/state-machine.spec.ts`   Expected: FAIL with `Cannot find module './check-id' from 'src/domain/checks/state-machine.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/domain/checks/check-id.ts`:

```ts
import { checkCatalogEntry, type CheckCatalogEntry, type ServiceName } from '@jeeta/contracts';

/** "<service>.<check>" of a check id (the id without ":<subject>"). */
export function patternOf(checkId: string): string {
  const i = checkId.indexOf(':');
  return i < 0 ? checkId : checkId.slice(0, i);
}

/** The ":<subject>" part of a check id, or null. */
export function subjectOf(checkId: string): string | null {
  const i = checkId.indexOf(':');
  return i < 0 ? null : checkId.slice(i + 1);
}

/** A pattern containing ':' is an exact id (contracts §8.11); otherwise it matches every subject of the pattern. */
export function matchesPattern(checkId: string, pattern: string): boolean {
  return pattern.includes(':') ? checkId === pattern : patternOf(checkId) === pattern;
}

/**
 * The catalog row of a check (exact id first, then the pattern). A check id the catalog does not know is a defect of
 * the reporter; it is still shown, as a K1 row of severity P3, so it can never page anybody.
 */
export function catalogRow(checkId: string, reporter: ServiceName): CheckCatalogEntry {
  return (
    checkCatalogEntry(checkId) ?? {
      pattern: patternOf(checkId), reportedBy: reporter, tier: 'K1', rule: 'K1', severity: 'P3', cadenceMs: 1_000,
      hasSubject: subjectOf(checkId) !== null,
    }
  );
}

/** True when the catalog has a row for the pattern or exact id (maintenance windows may list only known checks). */
export function isKnownPattern(pattern: string): boolean {
  return checkCatalogEntry(pattern) !== null;
}
```

`v2/services/monitor/src/domain/checks/state-machine.ts`:

```ts
import {
  SAMPLE_STALE_FACTOR, SINGLE_SAMPLE_DOWN, STATE_MACHINE,
  type CauseRef, type CheckCatalogEntry, type CheckRule, type CheckState, type CheckTier, type Metrics, type ServiceName, type Severity,
} from '@jeeta/contracts';
import { matchesPattern } from './check-id';

/** One reading of a check as its reporter evaluated it (a heartbeat `checks[]` entry, or a monitor-computed one). */
export interface CheckSample {
  state: CheckState;
  /** Reporter's wall clock (ms) when the signal was measured; a sample is new only when this grows. */
  observedAtMs: number;
  detail: string | null;
  metrics: Metrics;
  ref: CauseRef | null;
}

/** The monitor's view of one check (spec §9.3). Times ending in Mono are Clock.monotonicMs(); ...Ms are wall ms. */
export interface CheckEntry {
  readonly checkId: string;
  reporter: ServiceName;
  readonly tier: CheckTier;
  readonly rule: CheckRule;
  readonly severity: Severity;
  readonly cadenceMs: number;
  state: CheckState;
  sinceMs: number;
  observedAtMs: number | null;
  detail: string | null;
  metrics: Metrics;
  ref: CauseRef | null;
  badStreak: number;
  goodStreak: number;
  /** K1 only: the samples of the last STATE_MACHINE.K1.downWindowMs (unknown samples are not kept). */
  window: Array<{ atMono: number; bad: boolean }>;
  /** Start of the current `unknown` spell (the NO_EVIDENCE timer), null while up or down. */
  unknownSinceMono: number | null;
  /** Start of the current spell of "not up" (probe windows: businessInboxHealthy), null while up. */
  notUpSinceMono: number | null;
  /** When the last new sample arrived (CheckView.ageMs). */
  lastSampleMono: number | null;
}

export interface Transition { checkId: string; from: CheckState; to: CheckState; atMs: number; detail: string | null }

export function newEntry(checkId: string, reporter: ServiceName, row: CheckCatalogEntry, nowMono: number, nowMs: number): CheckEntry {
  return {
    checkId, reporter, tier: row.tier, rule: row.rule, severity: row.severity, cadenceMs: row.cadenceMs,
    state: 'unknown', sinceMs: nowMs, observedAtMs: null, detail: null, metrics: {}, ref: null,
    badStreak: 0, goodStreak: 0, window: [], unknownSinceMono: nowMono, notUpSinceMono: nowMono, lastSampleMono: null,
  };
}

/** Spec §9.3: one bad sample of these is `down` at once. */
export function isSingleSampleDown(checkId: string, metrics: Metrics): boolean {
  return SINGLE_SAMPLE_DOWN.some((r) => {
    if (!matchesPattern(checkId, r.pattern)) return false;
    if (r.metric === null || r.values === null) return true;
    const v = metrics[r.metric];
    return typeof v === 'string' && r.values.includes(v);
  });
}

function windowSaysDown(e: CheckEntry): boolean {
  const k1 = STATE_MACHINE.K1;
  if (e.window.length < k1.downWindowMinSamples) return false;
  const bad = e.window.filter((w) => w.bad).length;
  return bad / e.window.length > k1.downWindowBadFraction;
}

function setState(e: CheckEntry, next: CheckState, nowMono: number, nowMs: number): Transition | null {
  if (next === e.state) return null;
  const t: Transition = { checkId: e.checkId, from: e.state, to: next, atMs: nowMs, detail: e.detail };
  if (next === 'unknown') e.unknownSinceMono = nowMono;
  else e.unknownSinceMono = null;
  if (next === 'up') e.notUpSinceMono = null;
  else if (e.state === 'up') e.notUpSinceMono = nowMono;
  e.state = next;
  e.sinceMs = nowMs;
  return t;
}

/**
 * Applies one sample under the check's rule (spec §9.2, §9.3; contracts §6.6(h) "State machine"):
 *  - `unknown` sample → state `unknown` at once; streaks and window untouched ("never counts, never resets");
 *  - 'heartbeat' and 'condition' → the sample's state is the state;
 *  - K1: down on 5 consecutive bad, or > ½ bad in the last 60 s once ≥ 10 samples; up on 30 consecutive good;
 *  - K2: down on 2 consecutive bad; up on 2 consecutive good;
 *  - from `unknown`: one good sample → up; the tier's down rule → down;
 *  - SINGLE_SAMPLE_DOWN: one bad sample → down.
 * A sample whose observedAt is not newer than the last one is ignored (it is the same reading).
 */
export function applySample(e: CheckEntry, s: CheckSample, nowMono: number, nowMs: number): Transition | null {
  if (e.observedAtMs !== null && s.observedAtMs <= e.observedAtMs) return null;
  e.observedAtMs = s.observedAtMs;
  e.detail = s.detail;
  e.metrics = s.metrics;
  e.ref = s.ref;
  e.lastSampleMono = nowMono;
  if (s.state === 'unknown') return setState(e, 'unknown', nowMono, nowMs);
  const bad = s.state === 'down';
  if (bad) { e.badStreak += 1; e.goodStreak = 0; } else { e.goodStreak += 1; e.badStreak = 0; }
  if (e.rule === 'K1') {
    e.window = e.window.filter((w) => nowMono - w.atMono < STATE_MACHINE.K1.downWindowMs);
    e.window.push({ atMono: nowMono, bad });
  }
  if (e.rule === 'heartbeat' || e.rule === 'condition') return setState(e, s.state, nowMono, nowMs);
  if (bad) {
    if (e.state === 'down') return null;
    if (isSingleSampleDown(e.checkId, s.metrics)) return setState(e, 'down', nowMono, nowMs);
    const down = e.rule === 'K1'
      ? e.badStreak >= STATE_MACHINE.K1.downConsecutive || windowSaysDown(e)
      : e.badStreak >= STATE_MACHINE.K2.downConsecutive;
    return down ? setState(e, 'down', nowMono, nowMs) : null;
  }
  if (e.state === 'unknown' && e.goodStreak >= STATE_MACHINE.fromUnknownUpConsecutive) return setState(e, 'up', nowMono, nowMs);
  if (e.state === 'down') {
    const need = e.rule === 'K1' ? STATE_MACHINE.K1.upConsecutive : STATE_MACHINE.K2.upConsecutive;
    if (e.goodStreak >= need) return setState(e, 'up', nowMono, nowMs);
  }
  return null;
}

/**
 * Spec §9.1: a sample older than 2c makes the check `unknown` (so a stuck NOOP or dumpsys never stays green). The age
 * compares the reporter's observedAt with the monitor's wall clock (one machine, one clock); while the monitor's own
 * clock-step suppression is on, age-based changes are skipped (spec §6.4). Checks the monitor computes every tick
 * ('condition', 'heartbeat') are never stale.
 */
export function applyStaleness(e: CheckEntry, nowMono: number, nowMs: number, clockStepSuppressed: boolean): Transition | null {
  if (e.rule === 'condition' || e.rule === 'heartbeat' || clockStepSuppressed) return null;
  if (e.observedAtMs === null || e.state === 'unknown') return null;
  if (nowMs - e.observedAtMs <= SAMPLE_STALE_FACTOR * e.cadenceMs) return null;
  e.detail = 'STALE_SAMPLE';
  return setState(e, 'unknown', nowMono, nowMs);
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/checks/state-machine.spec.ts`   Expected: PASS, 13 tests. Then `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs test/arch` stays green (rules 1 and 2 now scan this code).

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/domain/checks/check-id.ts services/monitor/src/domain/checks/state-machine.ts services/monitor/src/domain/checks/state-machine.spec.ts
git commit -m "feat(v2-monitor): per-check state machine with the window rule, single-sample checks and staleness"
```

---

### Task 4: Heartbeats and restart counting

Spec §9.2 ("Kalp atışı": stale 3 s, down 5 s, up after 3 consecutive beats), §9.3 (restart counting, a service restart opens no warm-up), §9.4 ("bir servis 60 saniyeden uzun düşük" P1); contracts §6.6(h) "Restart counting", D60, D227, D240 (`monitor.service-down:<svc>`), 03-A5 (the six watched services).

**Files:**
- Create: `v2/services/monitor/src/domain/checks/heartbeats.ts`
- Test: `v2/services/monitor/src/domain/checks/heartbeats.spec.ts`

**Interfaces:**
- Consumes: from `@jeeta/contracts`: `HB_STALE_MS`, `HB_DOWN_MS`, `HB_UP_BEATS`, `RESTARTS`, `SERVICE_DOWN_P1_AFTER_MS`, `type Heartbeat`, `type Metrics`, `type CheckState`, `type ServiceName`.
- Produces: `WATCHED_SERVICES` (`['auth', 'mail', 'conversation', 'agent', 'phone', 'gateway'] as const`), `interface BeatState`, `interface BeatEvaluation { state: CheckState; stale: boolean; ageMs: number | null; downForMs: number | null; metrics: Metrics }`, `class BeatBoard { constructor(services: readonly ServiceName[]); restore(service, last: { instance: string | null; startedAt: string | null }): void; record(hb: Heartbeat, nowMono: number): { restarted: boolean }; evaluate(service, nowMono: number, warmingUp: boolean): BeatEvaluation; get(service): BeatState | undefined; services(): ServiceName[] }`, `serviceDownState(beat: BeatEvaluation): CheckState`, `RESTART_SUBJECTS`, `type RestartSubject`, `class RestartLog { constructor(initial?: Readonly<Record<string, readonly number[]>>); record(subject: RestartSubject, atMs: number): void; count(subject, nowMs: number, windowMs: number): number; evaluate(subject, nowMs: number): { restarts: CheckState; crashLoop: CheckState; metrics: Metrics }; toJSON(): Record<string, number[]> }`, `systemdRestartIncrements(previous: Metrics | undefined, current: Metrics, key: 'systemdRestarts.adb' | 'systemdRestarts.appium'): number`.

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/domain/checks/heartbeats.spec.ts`:

```ts
import type { Heartbeat } from '@jeeta/contracts';
import { BeatBoard, RestartLog, WATCHED_SERVICES, serviceDownState, systemdRestartIncrements } from './heartbeats';

const START = '2026-10-02T00:00:00.000Z';
const hb = (seq: number, startedAt = START, instance = 'box:1'): Heartbeat => ({
  service: 'mail', instance, version: '0.1.0', startedAt, seq, at: START, checks: [],
});

describe('BeatBoard (spec §9.2)', () => {
  it('is unknown during warm-up and down after it when a service was never heard', () => {
    const b = new BeatBoard(WATCHED_SERVICES);
    expect(b.evaluate('mail', 1_000, true).state).toBe('unknown');
    expect(b.evaluate('mail', 61_000, false).state).toBe('down');
  });
  it('first contact is up at once, stale (yellow, still up) after 3 s, down after 5 s', () => {
    const b = new BeatBoard(WATCHED_SERVICES);
    b.record(hb(0), 1_000);
    expect(b.evaluate('mail', 1_000, false)).toMatchObject({ state: 'up', stale: false });
    expect(b.evaluate('mail', 4_500, false)).toMatchObject({ state: 'up', stale: true });
    expect(b.evaluate('mail', 6_001, false)).toMatchObject({ state: 'down', stale: false });
  });
  it('needs 3 consecutive beats to be up again after down', () => {
    const b = new BeatBoard(WATCHED_SERVICES);
    b.record(hb(0), 0);
    expect(b.evaluate('mail', 6_000, false).state).toBe('down');
    b.record(hb(1), 7_000);
    expect(b.evaluate('mail', 7_000, false).state).toBe('down');
    b.record(hb(2), 8_000);
    expect(b.evaluate('mail', 8_000, false).state).toBe('down');
    b.record(hb(3), 9_000);
    expect(b.evaluate('mail', 9_000, false).state).toBe('up');
  });
  it('a gap longer than 3 s restarts the count', () => {
    const b = new BeatBoard(WATCHED_SERVICES);
    b.record(hb(0), 0);
    b.evaluate('mail', 6_000, false);
    b.record(hb(1), 7_000);
    b.record(hb(2), 8_000);
    b.record(hb(3), 11_500); // 3.5 s after the previous one
    expect(b.evaluate('mail', 11_500, false).state).toBe('down');
  });
  it('reports a restart when startedAt or instance changes, also against the values restored after a monitor restart', () => {
    const b = new BeatBoard(WATCHED_SERVICES);
    b.restore('mail', { instance: 'box:1', startedAt: START });
    expect(b.record(hb(0, '2026-10-02T00:05:00.000Z'), 0).restarted).toBe(true);
    expect(b.record(hb(1, '2026-10-02T00:05:00.000Z'), 1_000).restarted).toBe(false);
    expect(b.record(hb(2, '2026-10-02T00:05:00.000Z', 'box2:1'), 2_000).restarted).toBe(true);
  });
  it('monitor.service-down turns down once the heartbeat has been down for more than 60 s (D240)', () => {
    const b = new BeatBoard(WATCHED_SERVICES);
    b.record(hb(0), 0);
    expect(serviceDownState(b.evaluate('mail', 6_000, false))).toBe('up');
    expect(serviceDownState(b.evaluate('mail', 66_000, false))).toBe('up');
    expect(serviceDownState(b.evaluate('mail', 66_001, false))).toBe('down');
  });
});

describe('RestartLog (spec §9.3 crash loop)', () => {
  const T = Date.parse(START);
  it('more than 1 restart in 5 min is a warning; 3 or more in 10 min a crash loop', () => {
    const log = new RestartLog();
    log.record('mail', T);
    expect(log.evaluate('mail', T)).toMatchObject({ restarts: 'up', crashLoop: 'up' });
    log.record('mail', T + 60_000);
    expect(log.evaluate('mail', T + 60_000)).toMatchObject({ restarts: 'down', crashLoop: 'up' });
    log.record('mail', T + 400_000);
    expect(log.evaluate('mail', T + 400_000)).toMatchObject({ restarts: 'up', crashLoop: 'down', metrics: { restarts10m: 3 } });
    expect(log.evaluate('mail', T + 1_300_000).crashLoop).toBe('up');
  });
  it('keeps the last 20 per subject and survives a JSON round trip', () => {
    const log = new RestartLog();
    for (let i = 0; i < 25; i += 1) log.record('adb', T + i);
    const again = new RestartLog(JSON.parse(JSON.stringify(log.toJSON())) as Record<string, number[]>);
    expect(again.count('adb', T + 30, 1_000)).toBe(20);
  });
  it('counts every increase of a systemd restart counter', () => {
    expect(systemdRestartIncrements({ 'systemdRestarts.adb': 3 }, { 'systemdRestarts.adb': 5 }, 'systemdRestarts.adb')).toBe(2);
    expect(systemdRestartIncrements(undefined, { 'systemdRestarts.adb': 5 }, 'systemdRestarts.adb')).toBe(0);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/checks/heartbeats.spec.ts`   Expected: FAIL with `Cannot find module './heartbeats' from 'src/domain/checks/heartbeats.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/domain/checks/heartbeats.ts`:

```ts
import {
  HB_DOWN_MS, HB_STALE_MS, HB_UP_BEATS, RESTARTS, SERVICE_DOWN_P1_AFTER_MS,
  type CheckState, type Heartbeat, type Metrics, type ServiceName,
} from '@jeeta/contracts';

/** What the monitor knows about one service's beat (spec §9.2; D60: ages on the monitor's monotonic clock at receipt). */
export interface BeatState {
  readonly service: ServiceName;
  instance: string | null;
  version: string | null;
  startedAt: string | null;
  lastSeq: number | null;
  lastBeatMono: number | null;
  /** Consecutive beats of one startedAt, seq increasing, each ≤ HB_STALE_MS after the previous counted one. */
  counted: number;
  state: CheckState;
  /** Monotonic start of the current down spell (monitor.service-down: down for more than 60 s → P1). */
  downSinceMono: number | null;
}

export interface BeatEvaluation { state: CheckState; stale: boolean; ageMs: number | null; downForMs: number | null; metrics: Metrics }

/** Every service whose heartbeat the monitor watches: all of SERVICE_NAMES except itself (its own checks are in-process). */
export const WATCHED_SERVICES = ['auth', 'mail', 'conversation', 'agent', 'phone', 'gateway'] as const satisfies readonly ServiceName[];

export class BeatBoard {
  private readonly beats = new Map<ServiceName, BeatState>();

  constructor(services: readonly ServiceName[]) {
    for (const service of services) {
      this.beats.set(service, {
        service, instance: null, version: null, startedAt: null, lastSeq: null, lastBeatMono: null, counted: 0,
        state: 'unknown', downSinceMono: null,
      });
    }
  }

  /** After a monitor restart: the last instance and startedAt seen (kept in check_state metrics of monitor.heartbeat:<svc>). */
  restore(service: ServiceName, last: { instance: string | null; startedAt: string | null }): void {
    const b = this.beats.get(service);
    if (b) { b.instance = last.instance; b.startedAt = last.startedAt; }
  }

  /** Records a beat; returns true when it reveals a restart (spec §9.3: a change of instance or startedAt). */
  record(hb: Heartbeat, nowMono: number): { restarted: boolean } {
    const b = this.beats.get(hb.service);
    if (!b) return { restarted: false };
    const restarted = b.startedAt !== null && (hb.startedAt !== b.startedAt || hb.instance !== b.instance);
    const continues = !restarted && b.startedAt === hb.startedAt && b.lastSeq !== null && hb.seq > b.lastSeq
      && b.lastBeatMono !== null && nowMono - b.lastBeatMono <= HB_STALE_MS;
    b.counted = continues ? b.counted + 1 : 1;
    b.instance = hb.instance;
    b.version = hb.version;
    b.startedAt = hb.startedAt;
    b.lastSeq = hb.seq;
    b.lastBeatMono = nowMono;
    return { restarted };
  }

  /**
   * Spec §9.2: older than 3 s → stale (still `up`, yellow); older than 5 s → `down`; `up` again after 3 consecutive
   * beats. Never heard: `unknown` during the monitor's warm-up, `down` after it. First contact (from `unknown`): the
   * first beat is enough (D214: from unknown one good sample).
   */
  evaluate(service: ServiceName, nowMono: number, warmingUp: boolean): BeatEvaluation {
    const b = this.beats.get(service);
    if (!b || b.lastBeatMono === null) {
      const state: CheckState = warmingUp ? 'unknown' : 'down';
      if (b) this.enter(b, state, nowMono);
      return { state, stale: false, ageMs: null, downForMs: this.downFor(b, nowMono), metrics: this.metrics(b, null, false) };
    }
    const age = nowMono - b.lastBeatMono;
    if (age > HB_DOWN_MS) { this.enter(b, 'down', nowMono); b.counted = 0; }
    else if (b.state === 'down') { if (b.counted >= HB_UP_BEATS) this.enter(b, 'up', nowMono); }
    else if (b.state === 'unknown') this.enter(b, 'up', nowMono);
    const stale = b.state === 'up' && age > HB_STALE_MS;
    return { state: b.state, stale, ageMs: age, downForMs: this.downFor(b, nowMono), metrics: this.metrics(b, age, stale) };
  }

  get(service: ServiceName): BeatState | undefined {
    return this.beats.get(service);
  }

  services(): ServiceName[] {
    return [...this.beats.keys()];
  }

  private enter(b: BeatState, state: CheckState, nowMono: number): void {
    if (state === 'down' && b.state !== 'down') b.downSinceMono = nowMono;
    if (state !== 'down') b.downSinceMono = null;
    b.state = state;
  }

  private downFor(b: BeatState | undefined, nowMono: number): number | null {
    return b?.downSinceMono == null ? null : nowMono - b.downSinceMono;
  }

  private metrics(b: BeatState | undefined, age: number | null, stale: boolean): Metrics {
    return {
      lastBeatAgeMs: age, stale, instance: b?.instance ?? null, startedAt: b?.startedAt ?? null, version: b?.version ?? null,
      seq: b?.lastSeq ?? null,
    };
  }
}

/** Spec §9.4 / D240: `monitor.service-down:<svc>` is down once the heartbeat has been down for more than 60 s. */
export function serviceDownState(beat: BeatEvaluation): CheckState {
  if (beat.state === 'unknown') return 'unknown';
  return beat.downForMs !== null && beat.downForMs > SERVICE_DOWN_P1_AFTER_MS ? 'down' : 'up';
}

/** Restart subjects (spec §9.3; D227): the services, plus the phone host's adb and appium units. */
export const RESTART_SUBJECTS = ['auth', 'mail', 'conversation', 'agent', 'phone', 'monitor', 'gateway', 'adb', 'appium'] as const;
export type RestartSubject = (typeof RESTART_SUBJECTS)[number];
const KEEP = 20;

/** The last 20 restart times per subject (wall ms; kept in state.json, so a monitor restart loses none). */
export class RestartLog {
  private readonly log = new Map<string, number[]>();

  constructor(initial: Readonly<Record<string, readonly number[]>> = {}) {
    for (const [subject, times] of Object.entries(initial)) this.log.set(subject, [...times].sort((a, b) => a - b).slice(-KEEP));
  }

  record(subject: RestartSubject, atMs: number): void {
    const times = this.log.get(subject) ?? [];
    times.push(atMs);
    this.log.set(subject, times.slice(-KEEP));
  }

  count(subject: RestartSubject, nowMs: number, windowMs: number): number {
    return (this.log.get(subject) ?? []).filter((t) => nowMs - t <= windowMs).length;
  }

  /** monitor.restarts:<subject> (> 1 in 5 min → down, P2) and monitor.crash-loop:<subject> (≥ 3 in 10 min → down, P1). */
  evaluate(subject: RestartSubject, nowMs: number): { restarts: CheckState; crashLoop: CheckState; metrics: Metrics } {
    const in5 = this.count(subject, nowMs, RESTARTS.warnWindowMs);
    const in10 = this.count(subject, nowMs, RESTARTS.crashLoopWindowMs);
    return {
      restarts: in5 > RESTARTS.warnMoreThan ? 'down' : 'up',
      crashLoop: in10 >= RESTARTS.crashLoopAtLeast ? 'down' : 'up',
      metrics: { restarts5m: in5, restarts10m: in10 },
    };
  }

  toJSON(): Record<string, number[]> {
    return Object.fromEntries(this.log);
  }
}

/** The phone heartbeat's systemd restart counters (contracts §10.2: phone.adb-server / phone.appium-server metrics). */
export function systemdRestartIncrements(previous: Metrics | undefined, current: Metrics, key: 'systemdRestarts.adb' | 'systemdRestarts.appium'): number {
  const before = previous?.[key];
  const now = current[key];
  if (typeof now !== 'number' || typeof before !== 'number') return 0;
  return now > before ? now - before : 0;
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/checks/heartbeats.spec.ts`   Expected: PASS, 9 tests. Then `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs test/arch` stays green (rules 1 and 2 now scan this code).

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/domain/checks/heartbeats.ts services/monitor/src/domain/checks/heartbeats.spec.ts
git commit -m "feat(v2-monitor): heartbeat board, service-down and the restart log"
```

---

### Task 5: The dependency graph and the derived checks (03-A7, 03-A9, 03-A11)

Spec §9.3 ("Bağımlılık grafiği": NATS down → the seven services do not alert one by one; a dead service's checks join its heartbeat; `<servis>.db` → every check sampled from that service's own database, so a Postgres outage raises no separate "kanıt yok" alarm), §9.1 (derived checks from another service's metrics), §10.5 (the USB-loss count pauses, at most 180 s, while the recovery ladder itself power-cycles or reboots the phone); contracts §6.6(h) `DEPENDENCY_GRAPH` and its link kinds (`any`, `same-subject`, `port-owner-heartbeat`, `reporter-heartbeat`, `device-of-app`, `business-app-of-channel`, `business-mailbox`, and `db-backed` of 03-A9), `DB_SAMPLED_CHECKS` (03-A9), `DERIVED_CHECKS`, `TCP_PORTS`; plan 14 contract addition C14-4 (the `recovery.activeRung` and `recovery.activeRungAgeMs` metrics of `phone.device:<dev>`, consumed by 03-A11). Review Focus 2.

**Files:**
- Create: `v2/services/monitor/src/domain/incidents/dependency.ts`, `v2/services/monitor/src/domain/checks/derived.ts`
- Test: `v2/services/monitor/src/domain/incidents/dependency.spec.ts`

**Interfaces:**
- Consumes: from `@jeeta/contracts`: `DEPENDENCY_GRAPH`, `type DependencyEdge`, `DB_SAMPLED_CHECKS` (03-A9, added in Step 3), `TCP_PORTS`, `DERIVED_CHECKS`, `type DerivedCheckDef`; `catalogRow`, `patternOf`, `subjectOf`, `matchesPattern` (Task 3), `newEntry`, `applySample`, `type CheckEntry` (Task 3); from plan 14 (`2026-10-02-jeeta-v2-14-hardening.md`, contract addition C14-4): the metrics `recovery.activeRung` (`'RESTART_ADB_SERVER' | 'USB_REAUTHORIZE' | 'USB_POWER_CYCLE' | 'REBOOT_DEVICE' | null`) and `recovery.activeRungAgeMs` (`number | null`: milliseconds since that rung started, on the phone's monotonic clock) of `phone.device:<dev>`, produced by plan 14 Task 5 `RecoveryLadder.metrics()` and merged into `phone.device` by its Task 6 — absent until plan 14, which pauses nothing.
- Produces: `interface LinkFacts { reporterOf(checkId: string): ServiceName | null; deviceOfApp(appAccountId: string): string | null; businessAppOf(channel: 'WHATSAPP' | 'INSTAGRAM'): string | null; businessMailboxId(): string | null }`, `parentsOf(checkId: string, facts: LinkFacts, graph: readonly DependencyEdge[] = DEPENDENCY_GRAPH): string[]`, `ancestorsOf(checkId: string, facts: LinkFacts, graph: readonly DependencyEdge[] = DEPENDENCY_GRAPH): string[]` (nearest first, no cycles) (`dependency.ts`); `interface DerivedEvaluation { checkId: string; sourceId: string; state: CheckState; detail: string | null; metrics: Metrics }`, `interface DerivedPause { check: string; metric: string; ageMetric: string; windows: Readonly<Record<string, number>>; maxMs: number }`, `DERIVED_PAUSES: readonly DerivedPause[]` (03-A11), `class DerivedChecks { constructor(defs: readonly DerivedCheckDef[] = DERIVED_CHECKS, pauses: readonly DerivedPause[] = DERIVED_PAUSES); evaluate(entries: Iterable<CheckEntry>, nowMono: number): DerivedEvaluation[] }` (`derived.ts`).

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/domain/incidents/dependency.spec.ts`:

```ts
import { catalogRow } from '../checks/check-id';
import { DerivedChecks } from '../checks/derived';
import { applySample, newEntry } from '../checks/state-machine';
import { ancestorsOf, parentsOf as rawParents, type LinkFacts } from './dependency';

const parentsOf = (id: string, f: LinkFacts): string[] => rawParents(id, f).sort();

const facts: LinkFacts = {
  reporterOf: (id) => (id.startsWith('mail.') ? 'mail' : id.startsWith('phone.') ? 'phone' : id.startsWith('monitor.') ? 'monitor' : null),
  deviceOfApp: (acct) => (acct === 'app-wab' ? 'dev-1' : null),
  businessAppOf: (ch) => (ch === 'WHATSAPP' ? 'app-wab' : null),
  businessMailboxId: () => 'mbx-1',
};

describe('dependency graph (spec §9.3)', () => {
  it('NATS down reaches every heartbeat and through it every check that heartbeat carries', () => {
    expect(parentsOf('monitor.heartbeat:mail', facts)).toEqual(['monitor.nats']);
    expect(parentsOf('monitor.bus', facts)).toEqual(['monitor.nats']);   // 03-A7: the monitor's own bus check
    expect(ancestorsOf('mail.outbound:mbx-1', facts)).toEqual(['monitor.heartbeat:mail', 'mail.db', 'monitor.nats', 'monitor.tcp:postgres', 'monitor.tcp:nats-client']);
  });
  it('03-A7: the NATS monitoring port and the consumer checks join NATS; a readiness that fails on its database joins that database', () => {
    expect(parentsOf('monitor.js-consumer:monitor--mail', facts)).toEqual(['monitor.nats']);
    expect(parentsOf('monitor.tcp:nats-monitor', facts)).toEqual(['monitor.tcp:nats-client']);
    expect(parentsOf('monitor.http-ready:mail', facts)).toEqual(['mail.db', 'monitor.heartbeat:mail']);
    expect(ancestorsOf('monitor.http-ready:mail', facts)).toEqual(expect.arrayContaining(['mail.db', 'monitor.tcp:postgres', 'monitor.heartbeat:mail']));
  });
  it("a dead service's TCP port, readiness and P1 child join its heartbeat", () => {
    expect(parentsOf('monitor.tcp:mail-http', facts)).toEqual(['monitor.heartbeat:mail']);
    expect(parentsOf('monitor.tcp:postgres', facts)).toEqual([]);
    expect(parentsOf('monitor.http-ready:gateway', facts)).toEqual(['monitor.heartbeat:gateway']);
    expect(parentsOf('monitor.service-down:mail', facts)).toEqual(['monitor.heartbeat:mail']);
  });
  it('postgres down is the parent of every service database check', () => {
    expect(parentsOf('mail.db', facts)).toEqual(['monitor.heartbeat:mail', 'monitor.tcp:postgres']);
    expect(parentsOf('monitor.db', facts)).toEqual(['monitor.tcp:postgres']);
  });
  it("03-A9: a check a service samples from its own database has that database as a parent, so a Postgres outage reaches it", () => {
    expect(parentsOf('mail.outbound:mbx-1', facts)).toEqual(['mail.db', 'monitor.heartbeat:mail']);
    expect(parentsOf('mail.inbound-forward', facts)).toEqual(['mail.db', 'monitor.heartbeat:mail']);
    expect(ancestorsOf('mail.inbound-forward', facts)).toContain('monitor.tcp:postgres');
    expect(parentsOf('mail.imap-session:mbx-1', facts)).not.toContain('mail.db');   // read from the IMAP server, not the database
    expect(parentsOf('mail.db', facts)).not.toContain('mail.db');
  });
  it('adb server → device → app → phone probes; IMAP session → e-mail probe; host network → mailbox checks', () => {
    expect(parentsOf('phone.device:dev-1', facts)).toEqual(['monitor.heartbeat:phone', 'phone.adb-server']);
    expect(parentsOf('phone.app:app-wab', facts)).toEqual(['monitor.heartbeat:phone', 'phone.device:dev-1']);
    expect(parentsOf('monitor.probe:WHATSAPP-transport', facts)).toEqual(['phone.app:app-wab']);
    expect(parentsOf('monitor.probe-class:WHATSAPP', facts)).toEqual(['phone.app:app-wab']);
    expect(parentsOf('monitor.probe-overdue:EMAIL-full', facts)).toEqual(['mail.imap-session:mbx-1']);
    expect(parentsOf('mail.imap-session:mbx-1', facts)).toEqual(['monitor.heartbeat:mail', 'monitor.host-network']);
    expect(parentsOf('monitor.probe:INSTAGRAM-full', facts)).toEqual([]); // no business app known yet: no parent
  });
  it("the agent heartbeat is the parent of the B5 grading, and so is its source's database (conversation.inbound, 03-A9)", () => {
    expect(parentsOf('monitor.b5-overdue', facts)).toEqual(['conversation.db', 'monitor.heartbeat:agent']);
  });
});

describe('derived checks (D234, D235)', () => {
  const T0 = Date.parse('2026-10-02T00:00:00.000Z');
  it('monitor.device-lost needs absent/offline for 30 s; unauthorized is immediate', () => {
    const device = newEntry('phone.device:dev-1', 'phone', catalogRow('phone.device:dev-1', 'phone'), 0, T0);
    applySample(device, { state: 'down', observedAtMs: T0 + 1, detail: null, metrics: { 'device.state': 'absent' }, ref: null }, 1_000, T0 + 1);
    const d = new DerivedChecks();
    const at = (mono: number) => d.evaluate([device], mono).find((x) => x.checkId === 'monitor.device-lost:dev-1')?.state;
    expect(at(1_000)).toBe('up');
    expect(at(30_999)).toBe('up');
    expect(at(31_000)).toBe('down');
    device.metrics = { 'device.state': 'unauthorized' };
    expect(d.evaluate([device], 32_000).find((x) => x.checkId === 'monitor.device-unauthorized:dev-1')?.state).toBe('down');
    expect(d.evaluate([device], 32_000).find((x) => x.checkId === 'monitor.device-lost:dev-1')?.state).toBe('up');
  });
  it('device-lost pauses its 30 s count, at most 180 s, while the ladder reboots the phone; then it pages (spec §10.5, 03-A11)', () => {
    const device = newEntry('phone.device:dev-1', 'phone', catalogRow('phone.device:dev-1', 'phone'), 0, T0);
    applySample(device, { state: 'down', observedAtMs: T0 + 1, detail: null, metrics: { 'device.state': 'absent', 'recovery.activeRung': 'REBOOT_DEVICE', 'recovery.activeRungAgeMs': 0 }, ref: null }, 1_000, T0 + 1);
    const d = new DerivedChecks();
    const lost = (mono: number) => d.evaluate([device], mono).find((x) => x.checkId === 'monitor.device-lost:dev-1')?.state;
    for (let t = 1_000; t <= 210_000; t += 1_000) expect([t, lost(t)]).toEqual([t, 'up']);   // 180 s paused, then 29 s counted
    expect(lost(211_000)).toBe('down');                                                        // the recovery failed: P1 still goes
  });
  it("a power cycle's quiet window pauses only while it lasts; a rung that leaves the phone attached pauses nothing", () => {
    const device = newEntry('phone.device:dev-1', 'phone', catalogRow('phone.device:dev-1', 'phone'), 0, T0);
    applySample(device, { state: 'down', observedAtMs: T0 + 1, detail: null, metrics: { 'device.state': 'absent', 'recovery.activeRung': 'USB_POWER_CYCLE', 'recovery.activeRungAgeMs': 0 }, ref: null }, 1_000, T0 + 1);
    const d = new DerivedChecks();
    const lost = (mono: number) => d.evaluate([device], mono).find((x) => x.checkId === 'monitor.device-lost:dev-1')?.state;
    for (let t = 1_000; t <= 61_000; t += 1_000) expect(lost(t)).toBe('up');
    device.metrics = { 'device.state': 'absent', 'recovery.activeRung': null, 'recovery.activeRungAgeMs': null };   // the quiet window is over
    expect(lost(90_999)).toBe('up');
    expect(lost(91_000)).toBe('down');
    const adb = new DerivedChecks();
    device.metrics = { 'device.state': 'absent', 'recovery.activeRung': 'RESTART_ADB_SERVER', 'recovery.activeRungAgeMs': 0 };
    expect(adb.evaluate([device], 1_000).find((x) => x.checkId === 'monitor.device-lost:dev-1')?.state).toBe('up');
    expect(adb.evaluate([device], 31_000).find((x) => x.checkId === 'monitor.device-lost:dev-1')?.state).toBe('down');
  });
  it("the pause is the rung's own quiet window, counted from when the ladder started it (recovery.activeRungAgeMs), not from when the monitor first saw it", () => {
    // the monitor (re)starts 150 s into a reboot: 30 s of the 180 s window are left, then the 30 s count runs
    const late = newEntry('phone.device:dev-1', 'phone', catalogRow('phone.device:dev-1', 'phone'), 0, T0);
    applySample(late, { state: 'down', observedAtMs: T0 + 1, detail: null, metrics: { 'device.state': 'absent', 'recovery.activeRung': 'REBOOT_DEVICE', 'recovery.activeRungAgeMs': 150_000 }, ref: null }, 1_000, T0 + 1);
    const d = new DerivedChecks();
    const lost = (mono: number) => d.evaluate([late], mono).find((x) => x.checkId === 'monitor.device-lost:dev-1');
    for (let t = 1_000; t <= 60_000; t += 1_000) expect([t, lost(t)?.state]).toEqual([t, 'up']);
    expect(lost(61_000)).toMatchObject({ state: 'down', metrics: { heldMs: 30_000, pausedMs: 30_000 } });
    // a sample that still names the power cycle after its 60 s window pauses nothing more
    const stuck = newEntry('phone.device:dev-1', 'phone', catalogRow('phone.device:dev-1', 'phone'), 0, T0);
    applySample(stuck, { state: 'down', observedAtMs: T0 + 1, detail: null, metrics: { 'device.state': 'absent', 'recovery.activeRung': 'USB_POWER_CYCLE', 'recovery.activeRungAgeMs': 0 }, ref: null }, 1_000, T0 + 1);
    const p = new DerivedChecks();
    const stuckLost = (mono: number) => p.evaluate([stuck], mono).find((x) => x.checkId === 'monitor.device-lost:dev-1')?.state;
    for (let t = 1_000; t <= 90_000; t += 1_000) expect([t, stuckLost(t)]).toEqual([t, 'up']);   // 60 s paused, then 29 s counted
    expect(stuckLost(91_000)).toBe('down');
  });
  it('a stale source gives unknown, never a green derived check', () => {
    const inbound = newEntry('conversation.inbound', 'conversation', catalogRow('conversation.inbound', 'conversation'), 0, T0);
    expect(new DerivedChecks().evaluate([inbound], 0).map((x) => [x.checkId, x.state])).toEqual([
      ['monitor.b5-unexplained', 'unknown'], ['monitor.b5-overdue', 'unknown'], ['monitor.first-contact-cap', 'unknown'],
    ]);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/incidents/dependency.spec.ts`   Expected: FAIL with `Cannot find module '../checks/derived' from 'src/domain/incidents/dependency.spec.ts'`.

- [ ] **Step 3: Contract additions 03-A7 and 03-A9 — what NATS and Postgres take down joins their incident**

The dependency test asks `parentsOf('monitor.bus') → ['monitor.nats']`, `parentsOf('monitor.js-consumer:<c>') → ['monitor.nats']`, `parentsOf('monitor.tcp:nats-monitor') → ['monitor.tcp:nats-client']` and `monitor.http-ready:<svc>` → `<svc>.db` as well as its heartbeat. Without these edges a stopped NATS container opens, beside the NATS P1, one P2 per JetStream consumer (twelve, every `/jsz` read fails) and one for port 8222, and a Postgres outage opens one P2 per service readiness (`<svc>.db` is a readiness check of every service with a database, contracts §3.5 `registerStandardChecks`) — the alarm storm spec §9.3 forbids. Task 14 proves both cases end to end. `@jeeta/contracts` does not have these edges yet. `v2/libs/contracts/src/**` is generated from the document (plan 01a): change the document, regenerate, never edit the package by hand. In `docs/v2/contracts.md` §6.6(h), in the `ts` block that defines `DEPENDENCY_GRAPH`, insert directly after the line

```ts
  { parent: 'monitor.nats', child: 'monitor.heartbeat', link: 'any' },                  // nats → every heartbeat
```

these lines:

```ts
  { parent: 'monitor.nats', child: 'monitor.bus', link: 'any' },                        // the monitor's own bus check joins the NATS incident (03-A7)
  { parent: 'monitor.nats', child: 'monitor.js-consumer', link: 'any' },                // /jsz is NATS's own endpoint: its consumer checks join the NATS incident (03-A7)
  { parent: 'monitor.tcp:nats-client', child: 'monitor.tcp:nats-monitor', link: 'any' }, // 4222 and 8222 are one NATS process (03-A7)
  ...(['auth', 'mail', 'conversation', 'agent'] as const)
    .map((s): DependencyEdge => ({ parent: `${s}.db`, child: `monitor.http-ready:${s}`, link: 'any' })),     // <svc>.db is a readiness check: a database outage fails /health/ready (03-A7)
```

(If the document already has them — its owner merged 03-A7 — skip the edit.)

Then 03-A9 (spec §9.3: `<svc>.db` → every check sampled from that service's own database; the dependency test asks `parentsOf('mail.outbound:<mbx>')` → `mail.db` and `parentsOf('monitor.b5-overdue')` → `conversation.db`). In the same section, in the `ts` block that defines `DependencyLink`, replace the line

```ts
  | 'business-mailbox';         // monitor.probe*:EMAIL… → mail.imap-session:<BUSINESS mailbox id>
```

with

```ts
  | 'business-mailbox'          // monitor.probe*:EMAIL… → mail.imap-session:<BUSINESS mailbox id>
  | 'db-backed';                // child '*': a check whose pattern is in DB_SAMPLED_CHECKS — or a derived check whose source is — → <service of that pattern>.<parent> (parent 'db')
```

directly after the line `export interface DependencyEdge { parent: string; child: string; link: DependencyLink }` insert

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

and in `DEPENDENCY_GRAPH`, directly after the line

```ts
  ...DB_SERVICE_NAMES.map((s): DependencyEdge => ({ parent: 'monitor.tcp:postgres', child: `${s}.db`, link: 'any' })),
```

insert

```ts
  { parent: 'db', child: '*', link: 'db-backed' },                                      // <svc>.db → every check sampled from that service's own database (03-A9)
```

(If the document already has `DB_SAMPLED_CHECKS`, skip this edit.) Then:

```bash
pnpm contracts:extract
pnpm contracts:check
pnpm --filter @jeeta/contracts test
```

Expected: `contracts:check` prints `contracts in sync with docs/v2/contracts.md (<n> files)` and exits 0; the contracts tests pass. Commit this step on its own:

```bash
git add ../docs/v2/contracts.md libs/contracts/src
git commit -m "chore(v2-contracts): what NATS and Postgres take down joins their incident (plan 03 contract additions 03-A7, 03-A9)"
```

- [ ] **Step 4: Implement**

`v2/services/monitor/src/domain/incidents/dependency.ts`:

```ts
import { DB_SAMPLED_CHECKS, DEPENDENCY_GRAPH, DERIVED_CHECKS, TCP_PORTS, type DependencyEdge, type ServiceName } from '@jeeta/contracts';
import { matchesPattern, patternOf, subjectOf } from '../checks/check-id';

/** What the graph's indirect links need to know about the world (refreshed from ProbeTargets every 60 s). */
export interface LinkFacts {
  /** The service whose heartbeat carries the check (the CheckEntry's reporter). */
  reporterOf(checkId: string): ServiceName | null;
  deviceOfApp(appAccountId: string): string | null;
  businessAppOf(channel: 'WHATSAPP' | 'INSTAGRAM'): string | null;
  businessMailboxId(): string | null;
}

const PROBE_PATTERNS = ['monitor.probe', 'monitor.probe-evidence', 'monitor.probe-overdue', 'monitor.probe-class'];

/** monitor.probe:EMAIL-transport → 'EMAIL'; monitor.probe-class:WHATSAPP → 'WHATSAPP'. */
function probeKindOf(checkId: string): string | null {
  if (!PROBE_PATTERNS.includes(patternOf(checkId))) return null;
  const subject = subjectOf(checkId);
  return subject === null ? null : (subject.split('-')[0] ?? null);
}

function parentVia(edge: DependencyEdge, checkId: string, facts: LinkFacts): string | null {
  const subject = subjectOf(checkId);
  switch (edge.link) {
    case 'any':
      return matchesPattern(checkId, edge.child) && checkId !== edge.parent ? edge.parent : null;
    case 'same-subject':
      return matchesPattern(checkId, edge.child) && subject !== null ? `${edge.parent}:${subject}` : null;
    case 'port-owner-heartbeat': {
      if (!matchesPattern(checkId, edge.child) || subject === null) return null;
      const owner = TCP_PORTS.find((p) => p.name === subject)?.owner;
      const services: readonly string[] = ['auth', 'mail', 'conversation', 'agent', 'phone', 'gateway'];
      return owner !== undefined && services.includes(owner) ? `${edge.parent}:${owner}` : null;
    }
    case 'reporter-heartbeat': {
      const reporter = facts.reporterOf(checkId);
      return reporter !== null && reporter !== 'monitor' ? `${edge.parent}:${reporter}` : null;
    }
    case 'device-of-app': {
      if (!matchesPattern(checkId, edge.child) || subject === null) return null;
      const device = facts.deviceOfApp(subject);
      return device === null ? null : `${edge.parent}:${device}`;
    }
    case 'business-app-of-channel': {
      if (!matchesPattern(checkId, edge.child)) return null;
      const kind = probeKindOf(checkId);
      if (kind !== 'WHATSAPP' && kind !== 'INSTAGRAM') return null;
      const app = facts.businessAppOf(kind);
      return app === null ? null : `${edge.parent}:${app}`;
    }
    case 'business-mailbox': {
      if (!matchesPattern(checkId, edge.child) || probeKindOf(checkId) !== 'EMAIL') return null;
      const mailbox = facts.businessMailboxId();
      return mailbox === null ? null : `${edge.parent}:${mailbox}`;
    }
    case 'db-backed': {
      // 03-A9: sampled from the reporting service's own database (a derived check: from its source's) → `<svc>.db`
      const pattern = patternOf(checkId);
      const source = DERIVED_CHECKS.find((d) => d.check === pattern)?.source ?? pattern;
      return DB_SAMPLED_CHECKS.includes(source) ? `${source.slice(0, source.indexOf('.'))}.${edge.parent}` : null;
    }
  }
}

/** Direct parents of a check (spec §9.3 "Bağımlılık grafiği"; contracts §6.6(h) DEPENDENCY_GRAPH). */
export function parentsOf(checkId: string, facts: LinkFacts, graph: readonly DependencyEdge[] = DEPENDENCY_GRAPH): string[] {
  const out: string[] = [];
  for (const edge of graph) {
    const p = parentVia(edge, checkId, facts);
    if (p !== null && p !== checkId && !out.includes(p)) out.push(p);
  }
  return out;
}

/** Every ancestor, nearest first (breadth first; a cycle in the data cannot loop). */
export function ancestorsOf(checkId: string, facts: LinkFacts, graph: readonly DependencyEdge[] = DEPENDENCY_GRAPH): string[] {
  const seen = new Set<string>([checkId]);
  const out: string[] = [];
  let frontier = [checkId];
  while (frontier.length > 0) {
    const next: string[] = [];
    for (const id of frontier) {
      for (const p of parentsOf(id, facts, graph)) {
        if (seen.has(p)) continue;
        seen.add(p);
        out.push(p);
        next.push(p);
      }
    }
    frontier = next;
  }
  return out;
}
```

`v2/services/monitor/src/domain/checks/derived.ts`:

```ts
import { DERIVED_CHECKS, type CheckState, type DerivedCheckDef, type Metrics } from '@jeeta/contracts';
import { patternOf, subjectOf } from './check-id';
import type { CheckEntry } from './state-machine';

export interface DerivedEvaluation { checkId: string; sourceId: string; state: CheckState; detail: string | null; metrics: Metrics }

/** A derived check whose count stops while its source reports in `metric` a rung that has a quiet window in `windows`,
 *  for the part of that window that is still open (the rung started `ageMetric` ms before the sample), and for at most
 *  `maxMs` in one spell of the condition. */
export interface DerivedPause { check: string; metric: string; ageMetric: string; windows: Readonly<Record<string, number>>; maxMs: number }

/**
 * Spec §10.5 (03-A11): "Kurtarma merdiveninin kendi başlattığı USB güç döngüsü ve cihaz yeniden başlatması sırasında bu
 * sayaç en çok 180 saniye duraklar; kurtarma başarısızsa P1 yine gider." The rung and its age are plan 14's C14-4
 * metrics `recovery.activeRung` / `recovery.activeRungAgeMs` of phone.device:<dev> (Task 5 `RecoveryLadder.metrics()`);
 * the windows are the rungs' quiet windows (USB_POWER_CYCLE 60 s, REBOOT_DEVICE 180 s). While the metric is absent
 * nothing pauses.
 */
export const DERIVED_PAUSES: readonly DerivedPause[] = [
  {
    check: 'monitor.device-lost', metric: 'recovery.activeRung', ageMetric: 'recovery.activeRungAgeMs',
    windows: { USB_POWER_CYCLE: 60_000, REBOOT_DEVICE: 180_000 }, maxMs: 180_000,
  },
];

type Cond = DerivedCheckDef['when'][number];

function holds(c: Cond, metrics: Metrics): boolean {
  const v = metrics[c.metric];
  if (c.op === 'in') return typeof v === 'string' && c.value.includes(v);
  if (c.op === 'eq') return v === c.value;
  if (typeof v !== 'number' || typeof c.value !== 'number') return false;
  if (c.op === '>') return v > c.value;
  if (c.op === '>=') return v >= c.value;
  return v <= c.value;
}

/**
 * Monitor checks computed from another service's metrics (contracts §6.6(h) DERIVED_CHECKS; D234, D235): any condition
 * true on the newest source sample is a bad sample, and it must have held `forMs` first; the derived id copies the
 * source's subject. A source that is `unknown` (stale or never sampled) gives `unknown`. A DERIVED_PAUSES row stops the
 * count while the quiet window of the rung its source reports is open, at most `maxMs` per spell (03-A11).
 */
export class DerivedChecks {
  /** derived check id → monotonic time the condition started holding */
  private readonly holdingSince = new Map<string, number>();
  /** derived check id → the paused part of the current spell and the time of the last evaluation */
  private readonly paused = new Map<string, { usedMs: number; lastMono: number }>();

  constructor(private readonly defs: readonly DerivedCheckDef[] = DERIVED_CHECKS, private readonly pauses: readonly DerivedPause[] = DERIVED_PAUSES) {}

  evaluate(entries: Iterable<CheckEntry>, nowMono: number): DerivedEvaluation[] {
    const out: DerivedEvaluation[] = [];
    for (const e of entries) {
      for (const def of this.defs) {
        if (patternOf(e.checkId) !== def.source) continue;
        const subject = subjectOf(e.checkId);
        const checkId = subject === null ? def.check : `${def.check}:${subject}`;
        if (e.state === 'unknown') {
          this.forget(checkId);
          out.push({ checkId, sourceId: e.checkId, state: 'unknown', detail: 'SOURCE_UNKNOWN', metrics: {} });
          continue;
        }
        const firing = def.when.find((c) => holds(c, e.metrics));
        if (firing === undefined) {
          this.forget(checkId);
          out.push({ checkId, sourceId: e.checkId, state: 'up', detail: null, metrics: {} });
          continue;
        }
        const since = this.holdingSince.get(checkId) ?? nowMono;
        this.holdingSince.set(checkId, since);
        const pausedMs = this.pausedMs(checkId, def.check, e, nowMono);
        const heldMs = nowMono - since - pausedMs;
        out.push({
          checkId, sourceId: e.checkId, state: heldMs >= def.forMs ? 'down' : 'up', detail: firing.metric,
          metrics: { [firing.metric]: e.metrics[firing.metric] ?? null, heldMs, ...(pausedMs > 0 ? { pausedMs } : {}) },
        });
      }
    }
    return out;
  }

  private forget(checkId: string): void {
    this.holdingSince.delete(checkId);
    this.paused.delete(checkId);
  }

  /** The paused part of the current spell: the time since the last evaluation counts while it lies inside the quiet
   *  window of the rung the source reports, up to the row's maxMs (spec §10.5: "en çok 180 saniye"). The window opens
   *  `ageMetric` ms before the sample arrived (the phone's monotonic clock; a duration, so it carries over), so a monitor
   *  that first sees the rung late, or a sample that still names it after its window, pauses only what is left of it. */
  private pausedMs(checkId: string, check: string, e: CheckEntry, nowMono: number): number {
    const p = this.pauses.find((x) => x.check === check);
    if (p === undefined) return 0;
    const spell = this.paused.get(checkId) ?? { usedMs: 0, lastMono: nowMono };
    const rung = e.metrics[p.metric];
    const windowMs = typeof rung === 'string' && Object.hasOwn(p.windows, rung) ? p.windows[rung] : undefined;
    if (windowMs !== undefined && e.lastSampleMono !== null) {
      const age = e.metrics[p.ageMetric];
      const opensAt = e.lastSampleMono - (typeof age === 'number' && age > 0 ? age : 0);
      const counted = Math.min(nowMono, opensAt + windowMs) - Math.max(spell.lastMono, opensAt);
      if (counted > 0) spell.usedMs = Math.min(p.maxMs, spell.usedMs + counted);
    }
    spell.lastMono = nowMono;
    this.paused.set(checkId, spell);
    return spell.usedMs;
  }
}
```

- [ ] **Step 5: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/incidents/dependency.spec.ts`   Expected: PASS, 12 tests. Then `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs test/arch` stays green (rules 1 and 2 now scan this code).

- [ ] **Step 6: Commit**

```bash
git add services/monitor/src/domain/incidents/dependency.ts services/monitor/src/domain/checks/derived.ts services/monitor/src/domain/incidents/dependency.spec.ts
git commit -m "feat(v2-monitor): dependency graph resolution and the derived checks"
```

---

### Task 6: The incident book

Spec §9.3 ("Olaylar": one unresolved incident per (root, reason); join a down ancestor, wait `JOIN_GRACE_MS` for a troubled one, split a member still down 2 min after the root recovered, `unknown` never resolves; warm-up; NO_EVIDENCE — a P1 check `unknown` under a down ancestor joins that ancestor's incident instead, 03-A9), §9.4 (severity raise alert; a P2 raised to P1 starts the ladder again and drops a prior ack, 03-A10); contracts §6.6(h) "Incidents", `JOIN_GRACE_MS`, `CHILD_SPLIT_AFTER_MS`, `NO_EVIDENCE_FACTOR`, 03-A6 (severity never drops). Review Focus 2 and 3.

**Files:**
- Create: `v2/services/monitor/src/domain/incidents/incident-book.ts`
- Test: `v2/services/monitor/src/domain/incidents/incident-book.spec.ts`

**Interfaces:**
- Consumes: from `@jeeta/contracts`: `JOIN_GRACE_MS`, `CHILD_SPLIT_AFTER_MS`, `NO_EVIDENCE_FACTOR`, the types `Severity`, `IncidentReason`, `IncidentState`, `AckSource`, `Actor`, `CauseRef`; `type CheckEntry`, `catalogRow`, `newEntry` (Task 3).
- Produces: `interface IncidentData` (the `IncidentRecord` shape of contracts §6.6(e)), `interface IncidentRecovery { at: Date; action: string; outcome: 'ACCEPTED' | 'REJECTED' | 'RATE_LIMITED' | 'UNAVAILABLE'; errorCode: string | null }`, `type IncidentEffect = { kind: 'OPENED'; incident } | { kind: 'RAISED'; incident; from: Severity } | { kind: 'RESOLVED'; incident } | { kind: 'CHANGED'; incident }`, `interface IncidentStepInput { nowMono: number; now: Date; warmingUp: boolean; checks: ReadonlyMap<string, CheckEntry>; ancestors(checkId: string): string[] }`, `maxSeverity(a: Severity, b: Severity): Severity`, `class IncidentBook { constructor(deps: { nextId: () => string; refOf: (incidentId: string) => string }); load(records: readonly IncidentData[]): void; unresolved(): IncidentData[]; known(): IncidentData[]; get(id): IncidentData | undefined; byShortRef(shortRef): IncidentData | undefined; incidentOf(checkId): { incident: IncidentData; role: 'root' | 'member' } | null; recoveriesOf(id): readonly IncidentRecovery[]; addRecovery(id, r: IncidentRecovery): void; patch(id, fields: Partial<Pick<IncidentData, 'alertedAt' | 'escalationStep' | 'lastNotifiedAt' | 'reminderCount'>>, now: Date): IncidentData | null; ack(id, by: Actor, source: AckSource, note: string | null, now: Date): { ok: true; incident: IncidentData } | { ok: false; code: 'MONITOR_INCIDENT_NOT_FOUND' | 'MONITOR_INCIDENT_ALREADY_RESOLVED' }; step(input: IncidentStepInput): IncidentEffect[] }`.

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/domain/incidents/incident-book.spec.ts`:

```ts
import { catalogRow } from '../checks/check-id';
import { newEntry, type CheckEntry } from '../checks/state-machine';
import { IncidentBook, type IncidentEffect } from './incident-book';

const T0 = Date.parse('2026-10-02T00:00:00.000Z');
let n = 0;
const book = () => new IncidentBook({ nextId: () => `0192d000-0000-7000-8000-${String(++n).padStart(12, '0')}`, refOf: (id) => id.slice(-6).toUpperCase() });

function board(spec: Record<string, { state: 'up' | 'down' | 'unknown'; reporter?: 'monitor' | 'mail'; badStreak?: number; unknownSinceMono?: number }>) {
  const m = new Map<string, CheckEntry>();
  for (const [id, s] of Object.entries(spec)) {
    const reporter = s.reporter ?? 'monitor';
    const e = newEntry(id, reporter, catalogRow(id, reporter), 0, T0);
    e.state = s.state;
    e.badStreak = s.badStreak ?? 0;
    e.unknownSinceMono = s.state === 'unknown' ? (s.unknownSinceMono ?? 0) : null;
    m.set(id, e);
  }
  return m;
}
const tree: Record<string, string[]> = {
  'monitor.heartbeat:mail': ['monitor.nats'],
  'mail.outbound:mbx': ['monitor.heartbeat:mail', 'monitor.nats'],
  'monitor.service-down:mail': ['monitor.heartbeat:mail', 'monitor.nats'],
  'monitor.heartbeat:agent': ['monitor.nats'],
  'mail.db': ['monitor.heartbeat:mail', 'monitor.tcp:postgres'],
  'mail.inbound-forward': ['mail.db', 'monitor.heartbeat:mail', 'monitor.tcp:postgres', 'monitor.nats'],
};
const ancestors = (id: string) => tree[id] ?? [];
const kinds = (fx: IncidentEffect[]) => fx.map((f) => `${f.kind}:${f.incident.rootCheckId}`);
const step = (b: IncidentBook, checks: Map<string, CheckEntry>, nowMono: number, warmingUp = false) =>
  b.step({ nowMono, now: new Date(T0 + nowMono), warmingUp, checks, ancestors });

describe('IncidentBook (spec §9.3)', () => {
  it('opens nothing during warm-up and opens what is down when it ends', () => {
    const b = book();
    const checks = board({ 'monitor.heartbeat:mail': { state: 'down' } });
    expect(step(b, checks, 1_000, true)).toEqual([]);
    expect(kinds(step(b, checks, 61_000))).toEqual(['OPENED:monitor.heartbeat:mail']);
  });
  it('NATS down: every heartbeat joins the one NATS incident instead of alerting on its own', () => {
    const b = book();
    const checks = board({ 'monitor.nats': { state: 'down' }, 'monitor.heartbeat:mail': { state: 'down' }, 'monitor.heartbeat:agent': { state: 'down' } });
    const fx = step(b, checks, 1_000);
    expect(kinds(fx)).toEqual(['OPENED:monitor.nats', 'CHANGED:monitor.nats', 'CHANGED:monitor.nats']);
    expect(b.unresolved()).toHaveLength(1);
    expect(b.unresolved()[0]?.memberCheckIds.sort()).toEqual(['monitor.heartbeat:agent', 'monitor.heartbeat:mail']);
  });
  it('a P1 child raises the P2 heartbeat incident (D240) and severity never drops while it is open', () => {
    const b = book();
    const checks = board({ 'monitor.heartbeat:mail': { state: 'down' } });
    step(b, checks, 1_000);
    checks.set('monitor.service-down:mail', board({ 'monitor.service-down:mail': { state: 'down' } }).get('monitor.service-down:mail')!);
    const fx = step(b, checks, 62_000);
    expect(fx.map((f) => f.kind)).toEqual(['RAISED']);
    expect(b.unresolved()[0]?.severity).toBe('P1');
    checks.get('monitor.service-down:mail')!.state = 'up';
    step(b, checks, 63_000);
    expect(b.unresolved()[0]).toMatchObject({ severity: 'P1', memberCheckIds: [] });
  });
  it('a P2 raised to P1 drops a prior ack and starts the ladder again (spec §9.4, 03-A10)', () => {
    const b = book();
    const checks = board({ 'monitor.heartbeat:mail': { state: 'down' } });
    const [opened] = step(b, checks, 1_000);
    const id = opened?.incident.id ?? '';
    b.ack(id, { kind: 'operator', id: '0192d000-0000-7000-8000-00000000aaaa', stepUpAt: 0 }, 'CONSOLE', 'looking', new Date(T0 + 2_000));
    b.patch(id, { reminderCount: 2 }, new Date(T0 + 3_000));
    checks.set('monitor.service-down:mail', board({ 'monitor.service-down:mail': { state: 'down' } }).get('monitor.service-down:mail')!);
    expect(step(b, checks, 62_000).map((f) => f.kind)).toEqual(['RAISED']);
    expect(b.get(id)).toMatchObject({ severity: 'P1', state: 'OPEN', ackedAt: null, ackedBy: null, ackSource: null, ackNote: null, escalationStep: 0, reminderCount: 0 });
  });
  it('a child of a troubled parent waits up to 10 s to join before alerting alone', () => {
    const b = book();
    const checks = board({ 'monitor.heartbeat:mail': { state: 'up', badStreak: 3 }, 'mail.outbound:mbx': { state: 'down', reporter: 'mail' } });
    expect(step(b, checks, 1_000)).toEqual([]);
    expect(step(b, checks, 10_999)).toEqual([]);
    expect(kinds(step(b, checks, 11_000))).toEqual(['OPENED:mail.outbound:mbx']);
  });
  it('resolves only when the root and every member are up; unknown resolves nothing', () => {
    const b = book();
    const checks = board({ 'monitor.heartbeat:mail': { state: 'down' }, 'mail.outbound:mbx': { state: 'down', reporter: 'mail' } });
    step(b, checks, 1_000);
    checks.get('monitor.heartbeat:mail')!.state = 'unknown';
    expect(step(b, checks, 2_000)).toEqual([]);
    checks.get('monitor.heartbeat:mail')!.state = 'up';
    checks.get('mail.outbound:mbx')!.state = 'up';
    expect(kinds(step(b, checks, 3_000))).toEqual(['RESOLVED:monitor.heartbeat:mail']);
  });
  it('a member still down 2 min after its root recovered opens its own incident', () => {
    const b = book();
    const checks = board({ 'monitor.heartbeat:mail': { state: 'down' }, 'mail.outbound:mbx': { state: 'down', reporter: 'mail' } });
    step(b, checks, 1_000);
    checks.get('monitor.heartbeat:mail')!.state = 'up';
    expect(kinds(step(b, checks, 2_000))).toEqual([]);
    expect(kinds(step(b, checks, 121_999))).toEqual([]);
    expect(kinds(step(b, checks, 122_000))).toEqual(['RESOLVED:monitor.heartbeat:mail', 'OPENED:mail.outbound:mbx']);
  });
  it('a P1 check unknown for more than 10c opens a P2 NO_EVIDENCE incident unless an ancestor is down; K3 never', () => {
    const b = book();
    const checks = board({ 'monitor.tcp:postgres': { state: 'unknown', unknownSinceMono: 0 }, 'monitor.probe:EMAIL-transport': { state: 'unknown', unknownSinceMono: 0 } });
    expect(step(b, checks, 10_000)).toEqual([]);
    const fx = step(b, checks, 10_001);
    expect(fx.map((f) => [f.kind, f.incident.reasonCode, f.incident.severity, f.incident.rootCheckId])).toEqual([['OPENED', 'NO_EVIDENCE', 'P2', 'monitor.tcp:postgres']]);
    checks.get('monitor.tcp:postgres')!.state = 'up';
    expect(kinds(step(b, checks, 11_000))).toEqual(['RESOLVED:monitor.tcp:postgres']);
  });
  it('a P1 check unknown because its database is down joins the Postgres incident instead of opening NO_EVIDENCE (03-A9)', () => {
    const b = book();
    const checks = board({
      'monitor.tcp:postgres': { state: 'down' }, 'mail.db': { state: 'down', reporter: 'mail' },
      'mail.inbound-forward': { state: 'unknown', reporter: 'mail', unknownSinceMono: 0 },
    });
    expect(kinds(step(b, checks, 1_000))).toEqual(['OPENED:monitor.tcp:postgres', 'CHANGED:monitor.tcp:postgres']);
    expect(step(b, checks, 10_000)).toEqual([]);
    expect(kinds(step(b, checks, 10_001))).toEqual(['CHANGED:monitor.tcp:postgres']);
    expect(b.unresolved().map((i) => [i.rootCheckId, i.reasonCode, i.severity, [...i.memberCheckIds].sort()]))
      .toEqual([['monitor.tcp:postgres', 'DOWN', 'P1', ['mail.db', 'mail.inbound-forward']]]);
    expect(step(b, checks, 20_000)).toEqual([]);                                   // joined once, no NO_EVIDENCE later
  });
  it('acks once and knows a resolved incident from an unknown one', () => {
    const b = book();
    const checks = board({ 'monitor.nats': { state: 'down' } });
    const [opened] = step(b, checks, 1_000);
    const id = opened!.incident.id;
    expect(b.ack(id, { kind: 'system', id: 'monitor:telegram-ack' }, 'TELEGRAM', null, new Date(T0 + 2_000))).toMatchObject({ ok: true, incident: { state: 'ACKED', ackSource: 'TELEGRAM' } });
    expect(b.byShortRef(id.slice(-6).toLowerCase())?.id).toBe(id);
    checks.get('monitor.nats')!.state = 'up';
    step(b, checks, 3_000);
    expect(b.ack(id, { kind: 'system', id: 'monitor:telegram-ack' }, 'CONSOLE', null, new Date(T0 + 4_000))).toEqual({ ok: false, code: 'MONITOR_INCIDENT_ALREADY_RESOLVED' });
    expect(b.ack('0192d000-0000-7000-8000-ffffffffffff', { kind: 'system', id: 'monitor:telegram-ack' }, 'CONSOLE', null, new Date(T0))).toEqual({ ok: false, code: 'MONITOR_INCIDENT_NOT_FOUND' });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/incidents/incident-book.spec.ts`   Expected: FAIL with `Cannot find module './incident-book' from 'src/domain/incidents/incident-book.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/domain/incidents/incident-book.ts`:

```ts
import {
  CHILD_SPLIT_AFTER_MS, JOIN_GRACE_MS, NO_EVIDENCE_FACTOR,
  type AckSource, type Actor, type CauseRef, type IncidentReason, type IncidentState, type Severity,
} from '@jeeta/contracts';
import type { CheckEntry } from '../checks/state-machine';

/** The incident fields of contracts §6.6(e) IncidentRecord (application/ports/records.ts has the same shape). */
export interface IncidentData {
  id: string; shortRef: string; rootCheckId: string; reasonCode: IncidentReason; severity: Severity; state: IncidentState;
  memberCheckIds: string[]; cause: CauseRef | null; openedAt: Date; alertedAt: Date | null; ackedAt: Date | null;
  ackedBy: Actor | null; ackSource: AckSource | null; ackNote: string | null; resolvedAt: Date | null;
  escalationStep: number; lastNotifiedAt: Date | null; reminderCount: number; updatedAt: Date;
}

export interface IncidentRecovery {
  at: Date; action: string; outcome: 'ACCEPTED' | 'REJECTED' | 'RATE_LIMITED' | 'UNAVAILABLE'; errorCode: string | null;
}

export type IncidentEffect =
  | { kind: 'OPENED'; incident: IncidentData }
  | { kind: 'RAISED'; incident: IncidentData; from: Severity }
  | { kind: 'RESOLVED'; incident: IncidentData }
  | { kind: 'CHANGED'; incident: IncidentData };

export interface IncidentStepInput {
  nowMono: number;
  now: Date;
  /** Spec §9.3: during the monitor's own warm-up nothing opens or closes. */
  warmingUp: boolean;
  checks: ReadonlyMap<string, CheckEntry>;
  /** Nearest first (incidents/dependency.ts ancestorsOf with the current link facts). */
  ancestors: (checkId: string) => readonly string[];
}

const RANK: Readonly<Record<Severity, number>> = { P1: 3, P2: 2, P3: 1 };
export const maxSeverity = (a: Severity, b: Severity): Severity => (RANK[a] >= RANK[b] ? a : b);

interface Extra { rootRecoveredAtMono: number | null; recoveries: IncidentRecovery[] }
const RESOLVED_MEMORY = 500;

/**
 * Spec §9.3 incidents, in memory (memory first, spec §7.6): open / join / wait to join / raise / split after 2 min /
 * resolve, plus the NO_EVIDENCE incident of a P1 check that stays unknown for more than 10c. One unresolved incident
 * per (rootCheckId, reasonCode). Severity is the highest of root and members ever seen while unresolved (it never
 * drops, so an escalation already sent is never contradicted).
 */
export class IncidentBook {
  private readonly open = new Map<string, IncidentData>();
  private readonly extra = new Map<string, Extra>();
  private readonly resolved = new Map<string, IncidentData>();
  private readonly pendingJoin = new Map<string, number>();

  constructor(private readonly deps: { nextId: () => string; refOf: (incidentId: string) => string }) {}

  load(records: readonly IncidentData[]): void {
    for (const r of records) {
      if (r.state === 'RESOLVED') continue;
      this.open.set(r.id, { ...r, memberCheckIds: [...r.memberCheckIds] });
      this.extra.set(r.id, { rootRecoveredAtMono: null, recoveries: [] });
    }
  }

  unresolved(): IncidentData[] {
    return [...this.open.values()];
  }

  /** Unresolved and recently resolved incidents (the last 500 resolved stay in memory: digest, ack answers). */
  known(): IncidentData[] {
    return [...this.open.values(), ...this.resolved.values()];
  }

  get(id: string): IncidentData | undefined {
    return this.open.get(id) ?? this.resolved.get(id);
  }

  byShortRef(shortRef: string): IncidentData | undefined {
    const ref = shortRef.toUpperCase();
    return [...this.open.values()].find((i) => i.shortRef === ref);
  }

  /** The unresolved DOWN incident a check is the root or a member of. */
  incidentOf(checkId: string): { incident: IncidentData; role: 'root' | 'member' } | null {
    for (const i of this.open.values()) {
      if (i.reasonCode !== 'DOWN') continue;
      if (i.rootCheckId === checkId) return { incident: i, role: 'root' };
      if (i.memberCheckIds.includes(checkId)) return { incident: i, role: 'member' };
    }
    return null;
  }

  recoveriesOf(id: string): readonly IncidentRecovery[] {
    return this.extra.get(id)?.recoveries ?? [];
  }

  addRecovery(id: string, r: IncidentRecovery): void {
    this.extra.get(id)?.recoveries.push(r);
  }

  /** Router bookkeeping (alertedAt, escalationStep, lastNotifiedAt, reminderCount). */
  patch(id: string, fields: Partial<Pick<IncidentData, 'alertedAt' | 'escalationStep' | 'lastNotifiedAt' | 'reminderCount'>>, now: Date): IncidentData | null {
    const i = this.open.get(id) ?? this.resolved.get(id);
    if (!i) return null;
    Object.assign(i, fields, { updatedAt: now });
    return i;
  }

  ack(id: string, by: Actor, source: AckSource, note: string | null, now: Date):
    { ok: true; incident: IncidentData } | { ok: false; code: 'MONITOR_INCIDENT_NOT_FOUND' | 'MONITOR_INCIDENT_ALREADY_RESOLVED' } {
    if (this.resolved.has(id)) return { ok: false, code: 'MONITOR_INCIDENT_ALREADY_RESOLVED' };
    const i = this.open.get(id);
    if (!i) return { ok: false, code: 'MONITOR_INCIDENT_NOT_FOUND' };
    if (i.state === 'ACKED') return { ok: true, incident: i };
    Object.assign(i, { state: 'ACKED', ackedAt: now, ackedBy: by, ackSource: source, ackNote: note, updatedAt: now });
    return { ok: true, incident: i };
  }

  step(input: IncidentStepInput): IncidentEffect[] {
    if (input.warmingUp) return [];
    const effects: IncidentEffect[] = [];
    this.maintainOpen(input, effects);
    this.openOrJoin(input, effects);
    this.openNoEvidence(input, effects);
    for (const id of [...this.pendingJoin.keys()]) if (input.checks.get(id)?.state !== 'down') this.pendingJoin.delete(id);
    return effects;
  }

  private maintainOpen(input: IncidentStepInput, effects: IncidentEffect[]): void {
    const state = (id: string) => input.checks.get(id)?.state;
    for (const i of [...this.open.values()]) {
      const x = this.extra.get(i.id) ?? { rootRecoveredAtMono: null, recoveries: [] };
      this.extra.set(i.id, x);
      if (i.reasonCode === 'NO_EVIDENCE') {
        const s = state(i.rootCheckId);
        if (s !== undefined && s !== 'unknown') this.resolve(i, input.now, effects);
        continue;
      }
      let changed = false;
      const before = i.memberCheckIds.length;
      i.memberCheckIds = i.memberCheckIds.filter((m) => state(m) !== 'up');
      if (i.memberCheckIds.length !== before) changed = true;
      const root = state(i.rootCheckId);
      if (root === 'up') x.rootRecoveredAtMono ??= input.nowMono;
      else if (root === 'down') x.rootRecoveredAtMono = null;
      if (x.rootRecoveredAtMono !== null) {
        if (input.nowMono - x.rootRecoveredAtMono >= CHILD_SPLIT_AFTER_MS && i.memberCheckIds.length > 0) {
          i.memberCheckIds = [];               // still-down members leave and open their own incident below
          changed = true;
        }
        if (i.memberCheckIds.length === 0) { this.resolve(i, input.now, effects); continue; }
      }
      if (changed) { i.updatedAt = input.now; effects.push({ kind: 'CHANGED', incident: i }); }
    }
  }

  private openOrJoin(input: IncidentStepInput, effects: IncidentEffect[]): void {
    const candidates = [...input.checks.values()]
      .filter((e) => e.state === 'down' && this.incidentOf(e.checkId) === null)
      .map((e) => ({ e, anc: input.ancestors(e.checkId) }))
      .sort((a, b) => a.anc.length - b.anc.length || a.e.checkId.localeCompare(b.e.checkId));
    for (const { e, anc } of candidates) {
      const host = anc.map((a) => (input.checks.get(a)?.state === 'down' ? this.incidentOf(a) : null)).find((x) => x !== null);
      if (host) { this.join(host.incident, e, input.now, effects); continue; }
      const parentTroubled = anc.some((a) => {
        const p = input.checks.get(a);
        return p !== undefined && (p.state === 'down' || p.badStreak > 0);
      });
      if (parentTroubled) {
        const since = this.pendingJoin.get(e.checkId) ?? input.nowMono;
        this.pendingJoin.set(e.checkId, since);
        if (input.nowMono - since < JOIN_GRACE_MS) continue;
      }
      this.pendingJoin.delete(e.checkId);
      effects.push({ kind: 'OPENED', incident: this.create(e.checkId, 'DOWN', e.severity, e.ref, input.now) });
    }
  }

  private openNoEvidence(input: IncidentStepInput, effects: IncidentEffect[]): void {
    for (const e of input.checks.values()) {
      if (e.severity !== 'P1' || e.tier === 'K3' || e.state !== 'unknown' || e.unknownSinceMono === null) continue;
      if (input.nowMono - e.unknownSinceMono <= NO_EVIDENCE_FACTOR * e.cadenceMs) continue;
      const downAncestors = input.ancestors(e.checkId).filter((a) => input.checks.get(a)?.state === 'down');
      if (downAncestors.length > 0) {
        // spec §9.3: a child of a down parent joins its incident — e.g. a check sampled from a database that is down
        // (03-A9) — and raises no NO_EVIDENCE of its own; an unknown member never changes the severity
        const host = downAncestors.map((a) => this.incidentOf(a)).find((x) => x !== null);
        if (host && this.incidentOf(e.checkId) === null) {
          host.incident.memberCheckIds.push(e.checkId);
          host.incident.updatedAt = input.now;
          effects.push({ kind: 'CHANGED', incident: host.incident });
        }
        continue;
      }
      if ([...this.open.values()].some((i) => i.rootCheckId === e.checkId && i.reasonCode === 'NO_EVIDENCE')) continue;
      effects.push({ kind: 'OPENED', incident: this.create(e.checkId, 'NO_EVIDENCE', 'P2', e.ref, input.now) });
    }
  }

  private join(i: IncidentData, e: CheckEntry, now: Date, effects: IncidentEffect[]): void {
    this.pendingJoin.delete(e.checkId);
    i.memberCheckIds.push(e.checkId);
    i.updatedAt = now;
    const from = i.severity;
    i.severity = maxSeverity(i.severity, e.severity);
    if (i.severity === 'P1' && from !== 'P1') {
      // spec §9.4 (03-A10): a raise to P1 starts the ladder again from the raise and a prior ack falls away; the router
      // sets alertedAt, the ladder's anchor, to the raise time
      Object.assign(i, { state: 'OPEN', ackedAt: null, ackedBy: null, ackSource: null, ackNote: null, escalationStep: 0, reminderCount: 0 });
    }
    effects.push(i.severity !== from ? { kind: 'RAISED', incident: i, from } : { kind: 'CHANGED', incident: i });
  }

  private create(rootCheckId: string, reasonCode: IncidentReason, severity: Severity, cause: CauseRef | null, now: Date): IncidentData {
    const id = this.deps.nextId();
    const i: IncidentData = {
      id, shortRef: this.deps.refOf(id), rootCheckId, reasonCode, severity, state: 'OPEN', memberCheckIds: [], cause,
      openedAt: now, alertedAt: null, ackedAt: null, ackedBy: null, ackSource: null, ackNote: null, resolvedAt: null,
      escalationStep: 0, lastNotifiedAt: null, reminderCount: 0, updatedAt: now,
    };
    this.open.set(id, i);
    this.extra.set(id, { rootRecoveredAtMono: null, recoveries: [] });
    return i;
  }

  private resolve(i: IncidentData, now: Date, effects: IncidentEffect[]): void {
    Object.assign(i, { state: 'RESOLVED', resolvedAt: now, updatedAt: now });
    this.open.delete(i.id);
    this.resolved.set(i.id, i);
    if (this.resolved.size > RESOLVED_MEMORY) this.resolved.delete(this.resolved.keys().next().value as string);
    effects.push({ kind: 'RESOLVED', incident: i });
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/incidents/incident-book.spec.ts`   Expected: PASS, 10 tests. Then `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs test/arch` stays green (rules 1 and 2 now scan this code).

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/domain/incidents/incident-book.ts services/monitor/src/domain/incidents/incident-book.spec.ts
git commit -m "feat(v2-monitor): incident book with join, wait, raise, split, resolve and NO_EVIDENCE"
```

---

### Task 7: Escalation, maintenance windows and the attention limiter

Spec §9.4 (P1 Telegram → ntfy +10 min → e-mail +30 min until acked, reminder every 30 min until resolved, never silenced; a P2 raised to P1 starts the ladder from the raise; P2 Telegram, reminder every 4 h until acked; non-2xx or > 10 s fails over at once; "insan bekliyor" ≤ 1 per conversation and ≤ 20 per hour), §9.4 maintenance (listed checks, P2/P3 only, ≤ 2 h, > 1 h step-up; the one P1 exception: planned phone work may silence `monitor.service-down:phone` and `phone.*`), §6.4 (the escalation and reminder times are persisted wall-clock timers, by design); contracts §6.6(h) `ESCALATION`, `MAINTENANCE`, `ATTENTION_LIMITS`, D215, D217, D218, 03-A6 (`lastNotifiedAt`, suppressed rows), 03-A10 (the P1 ladder counts from `alertedAt`; planned phone work).

**Files:**
- Create: `v2/services/monitor/src/domain/alerts/escalation.ts`, `v2/services/monitor/src/domain/alerts/maintenance.ts`, `v2/services/monitor/src/domain/alerts/attention-limiter.ts`
- Test: `v2/services/monitor/src/domain/alerts/alert-policy.spec.ts`

**Interfaces:**
- Consumes: from `@jeeta/contracts`: `ESCALATION`, `MAINTENANCE`, `ATTENTION_LIMITS`, `checkCatalogEntry`, the types `AlertDeliveryChannel`, `AlertKind`, `AlertSuppressionReason`, `Severity`; `type IncidentData` (Task 6).
- Produces: `CHANNEL_ORDER` (`TELEGRAM`, `NTFY`, `EMAIL`), `type DeliveryPlan = 'chain' | 'fan-out' | 'single'`, `interface Notice { kind: AlertKind; severity: Severity | null; incidentId: string | null; conversationId: string | null; reasonCode: string; plan: DeliveryPlan; suppressed: AlertSuppressionReason | null }`, `reached(escalationStep: number): AlertDeliveryChannel[]`, `openingNotice(i: IncidentData, kind: 'INCIDENT_OPENED' | 'SEVERITY_RAISED', silenced: boolean): Notice | null` (`silenced` = `silencedByMaintenance(…)`), `resolvedNotice(i: IncidentData): Notice | null`, `interface EscalationOutcome { notices: Notice[]; patch: Partial<Pick<IncidentData, 'alertedAt' | 'escalationStep' | 'reminderCount'>> }`, `dueEscalation(i: IncidentData, nowMs: number, opts: { silencedByMaintenance: boolean; openingDeferred: boolean }): EscalationOutcome` (the P1 ladder counts from `alertedAt`), `failoverOrder(first: AlertDeliveryChannel, alreadyReached: ReadonlySet<AlertDeliveryChannel>): AlertDeliveryChannel[]` (`escalation.ts`); `interface WindowLike { id: string; checkIds: readonly string[]; startsAt: Date; endsAt: Date; cancelledAt: Date | null }`, `type WindowRefusal = 'NO_CHECKS' | 'UNKNOWN_CHECK' | 'P1_CHECK' | 'START_OUT_OF_RANGE' | 'END_NOT_AFTER_START' | 'TOO_LONG'`, `validateWindow(req: { checkIds; startsAt: Date; endsAt: Date }, nowMs: number): WindowRefusal | null`, `needsStepUp(req: { startsAt: Date; endsAt: Date }): boolean`, `isActive(w: WindowLike, nowMs: number): boolean`, `isPlannedPhoneWork(checkIdOrPattern: string): boolean`, `silencedByMaintenance(windows: readonly WindowLike[], rootCheckId: string, severity: Severity, nowMs: number, memberCheckIds?: readonly string[]): boolean`, `currentWindows<W extends WindowLike>(windows: readonly W[], nowMs: number): W[]` (`maintenance.ts`); `class AttentionLimiter { offer(conversationId: string, nowMs: number): 'SEND' | 'EXCESS'; dueSummary(nowMs: number): number | null }` (`attention-limiter.ts`).

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/domain/alerts/alert-policy.spec.ts`:

```ts
import type { IncidentData } from '../incidents/incident-book';
import { AttentionLimiter } from './attention-limiter';
import { dueEscalation, failoverOrder, openingNotice, resolvedNotice } from './escalation';
import { isPlannedPhoneWork, needsStepUp, silencedByMaintenance, validateWindow, type WindowLike } from './maintenance';

const T0 = Date.parse('2026-10-02T00:00:00.000Z');
const MIN = 60_000;
function incident(over: Partial<IncidentData> = {}): IncidentData {
  return {
    id: '0192d000-0000-7000-8000-000000000001', shortRef: 'A1B2C3', rootCheckId: 'monitor.nats', reasonCode: 'DOWN', severity: 'P1',
    state: 'OPEN', memberCheckIds: [], cause: null, openedAt: new Date(T0), alertedAt: new Date(T0), ackedAt: null, ackedBy: null,
    ackSource: null, ackNote: null, resolvedAt: null, escalationStep: 0, lastNotifiedAt: new Date(T0), reminderCount: 0,
    updatedAt: new Date(T0), ...over,
  };
}
const kinds = (i: IncidentData, at: number, silenced = false) =>
  dueEscalation(i, T0 + at, { silencedByMaintenance: silenced, openingDeferred: false }).notices.map((n) => [n.kind, n.plan]);

describe('escalation (spec §9.4, D215)', () => {
  it('P1: Telegram first, ntfy at +10 min, e-mail at +30 min while not acked', () => {
    expect(openingNotice(incident(), 'INCIDENT_OPENED', true)?.plan).toEqual({ mode: 'chain', channels: ['TELEGRAM', 'NTFY', 'EMAIL'] });
    expect(kinds(incident(), 9 * MIN)).toEqual([]);
    expect(kinds(incident(), 10 * MIN)).toEqual([['INCIDENT_ESCALATED', { mode: 'chain', channels: ['NTFY', 'EMAIL'] }]]);
    expect(kinds(incident({ escalationStep: 1, lastNotifiedAt: new Date(T0 + 10 * MIN) }), 30 * MIN))
      .toEqual([['INCIDENT_ESCALATED', { mode: 'chain', channels: ['EMAIL'] }]]);
  });
  it('P1 is never silenced by maintenance and is reminded every 30 min on every channel reached, acked or not', () => {
    const nats: WindowLike = { id: 'w', checkIds: ['monitor.nats'], startsAt: new Date(T0), endsAt: new Date(T0 + 30 * MIN), cancelledAt: null };
    expect(silencedByMaintenance([nats], 'monitor.nats', 'P1', T0 + MIN)).toBe(false);
    const acked = incident({ ackedAt: new Date(T0 + MIN), escalationStep: 2, lastNotifiedAt: new Date(T0 + 30 * MIN) });
    expect(kinds(acked, 59 * MIN)).toEqual([]);
    expect(kinds(acked, 60 * MIN)).toEqual([['INCIDENT_REMINDER', { mode: 'fan-out', channels: ['TELEGRAM', 'NTFY', 'EMAIL'] }]]);
  });
  it('a P2 raised to P1: the ladder counts from the raise (alertedAt), not from the opening (spec §9.4, 03-A10)', () => {
    const raised = incident({ alertedAt: new Date(T0 + 120 * MIN), lastNotifiedAt: new Date(T0 + 120 * MIN) });   // opened at T0
    expect(kinds(raised, 129 * MIN)).toEqual([]);
    expect(kinds(raised, 130 * MIN)).toEqual([['INCIDENT_ESCALATED', { mode: 'chain', channels: ['NTFY', 'EMAIL'] }]]);
  });
  it('planned phone work: a silenced P1 sends nothing; the held-back first notice goes out when the window ends and restarts the ladder', () => {
    const phone = incident({ rootCheckId: 'monitor.heartbeat:phone', memberCheckIds: ['monitor.service-down:phone'] });
    expect(openingNotice(phone, 'SEVERITY_RAISED', true)?.suppressed).toBe('MAINTENANCE');
    expect(kinds(phone, 45 * MIN, true)).toEqual([]);
    const out = dueEscalation(phone, T0 + 90 * MIN, { silencedByMaintenance: false, openingDeferred: true });
    expect(out.notices.map((n) => [n.kind, n.plan])).toEqual([['INCIDENT_OPENED', { mode: 'chain', channels: ['TELEGRAM', 'NTFY', 'EMAIL'] }]]);
    expect(out.patch).toEqual({ alertedAt: new Date(T0 + 90 * MIN), escalationStep: 0 });
  });
  it('P2: Telegram, reminded every 4 h until acked; maintenance suppresses it; P3 sends nothing', () => {
    const p2 = incident({ severity: 'P2' });
    expect(openingNotice(p2, 'INCIDENT_OPENED', true)?.suppressed).toBe('MAINTENANCE');
    expect(kinds(p2, 239 * MIN)).toEqual([]);
    expect(kinds(p2, 240 * MIN)).toEqual([['INCIDENT_REMINDER', { mode: 'chain', channels: ['TELEGRAM', 'NTFY', 'EMAIL'] }]]);
    expect(kinds(p2, 240 * MIN, true)).toEqual([]);
    expect(kinds(incident({ severity: 'P2', ackedAt: new Date(T0) }), 480 * MIN)).toEqual([]);
    expect(openingNotice(incident({ severity: 'P3' }), 'INCIDENT_OPENED', false)).toBeNull();
    expect(dueEscalation(p2, T0 + MIN, { silencedByMaintenance: false, openingDeferred: true }).notices.map((n) => n.kind)).toEqual(['INCIDENT_OPENED']);
  });
  it('"düzeldi" goes to the channels that carried it, and nowhere when nobody was told', () => {
    expect(resolvedNotice(incident({ escalationStep: 1 }))?.plan).toEqual({ mode: 'fan-out', channels: ['TELEGRAM', 'NTFY'] });
    expect(resolvedNotice(incident({ lastNotifiedAt: null }))).toBeNull();
  });
  it('a failed delivery fails over to the next channels the notice has not reached', () => {
    expect(failoverOrder('TELEGRAM', new Set())).toEqual(['TELEGRAM', 'NTFY', 'EMAIL']);
    expect(failoverOrder('TELEGRAM', new Set(['NTFY']))).toEqual(['TELEGRAM', 'EMAIL']);
  });
});

describe('maintenance windows (spec §9.4, D218)', () => {
  const now = T0;
  const w = (checkIds: string[], startMin: number, endMin: number) => ({ checkIds, startsAt: new Date(now + startMin * MIN), endsAt: new Date(now + endMin * MIN) });
  it('refuses empty lists, unknown or P1 checks, starts out of range and windows over 2 h', () => {
    expect(validateWindow(w([], 0, 10), now)).toBe('NO_CHECKS');
    expect(validateWindow(w(['mail.nope'], 0, 10), now)).toBe('UNKNOWN_CHECK');
    expect(validateWindow(w(['mail.imap-session'], 0, 10), now)).toBe('P1_CHECK');
    expect(validateWindow(w(['mail.folder-sync'], -2, 10), now)).toBe('START_OUT_OF_RANGE');
    expect(validateWindow(w(['mail.folder-sync'], 0, 121), now)).toBe('TOO_LONG');
    expect(validateWindow(w(['mail.folder-sync'], 0, 120), now)).toBeNull();
    expect(needsStepUp(w(['mail.folder-sync'], 0, 61))).toBe(true);
    expect(needsStepUp(w(['mail.folder-sync'], 0, 60))).toBe(false);
  });
  it('planned phone work is the one P1 exception: monitor.service-down:phone and phone.* only (spec §9.4, 03-A10)', () => {
    expect(validateWindow(w(['monitor.heartbeat:phone', 'monitor.service-down:phone', 'phone.ui-automation'], 0, 120), now)).toBeNull();
    expect(validateWindow(w(['monitor.service-down:mail'], 0, 10), now)).toBe('P1_CHECK');
    expect(validateWindow(w(['monitor.device-lost'], 0, 10), now)).toBe('P1_CHECK');
    expect([isPlannedPhoneWork('phone.app'), isPlannedPhoneWork('monitor.service-down:phone'), isPlannedPhoneWork('monitor.service-down')]).toEqual([true, true, false]);
    const work: WindowLike = { id: 'p', cancelledAt: null, ...w(['monitor.heartbeat:phone', 'monitor.service-down:phone'], 0, 120) };
    expect(silencedByMaintenance([work], 'monitor.heartbeat:phone', 'P1', now + MIN, ['monitor.service-down:phone'])).toBe(true);
    expect(silencedByMaintenance([work], 'monitor.heartbeat:phone', 'P1', now + MIN, ['monitor.service-down:phone', 'monitor.tcp:postgres'])).toBe(false);
    expect(silencedByMaintenance([work], 'monitor.heartbeat:phone', 'P1', now + MIN)).toBe(false);            // its P1 is not phone work
    const ui: WindowLike = { id: 'u', cancelledAt: null, ...w(['phone.ui-automation'], 0, 30) };
    expect(silencedByMaintenance([ui], 'phone.ui-automation:dev-1', 'P1', now + MIN)).toBe(true);
  });
  it('silences only P2/P3 incidents whose root it lists, only while active', () => {
    const win: WindowLike = { id: 'w', cancelledAt: null, ...w(['mail.folder-sync'], 0, 30) };
    expect(silencedByMaintenance([win], 'mail.folder-sync:mbx', 'P2', now + MIN)).toBe(true);
    expect(silencedByMaintenance([win], 'mail.folder-sync:mbx', 'P1', now + MIN)).toBe(false);
    expect(silencedByMaintenance([win], 'mail.outbound:mbx', 'P2', now + MIN)).toBe(false);
    expect(silencedByMaintenance([win], 'mail.folder-sync:mbx', 'P2', now + 30 * MIN)).toBe(false);
  });
});

describe('AttentionLimiter (spec §9.4, D217)', () => {
  it('1 per conversation and 20 overall per rolling hour; one summary when the excess hour has closed', () => {
    const l = new AttentionLimiter();
    expect(l.offer('c-1', T0)).toBe('SEND');
    expect(l.offer('c-1', T0 + MIN)).toBe('EXCESS');
    for (let i = 2; i <= 20; i += 1) expect(l.offer(`c-${i}`, T0 + i)).toBe('SEND');
    expect(l.offer('c-21', T0 + 100)).toBe('EXCESS');
    expect(l.dueSummary(T0 + 59 * MIN)).toBeNull();
    expect(l.dueSummary(T0 + 61 * MIN)).toBe(2);
    expect(l.dueSummary(T0 + 62 * MIN)).toBeNull();
    expect(l.offer('c-1', T0 + 61 * MIN)).toBe('SEND');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/alerts/alert-policy.spec.ts`   Expected: FAIL with `Cannot find module './attention-limiter' from 'src/domain/alerts/alert-policy.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/domain/alerts/escalation.ts`:

```ts
import { ESCALATION, type AlertDeliveryChannel, type AlertKind, type AlertSuppressionReason, type Severity } from '@jeeta/contracts';
import type { IncidentData } from '../incidents/incident-book';

/** Spec §9.4 / T13: Telegram, then ntfy, then e-mail from an independent provider. */
export const CHANNEL_ORDER: readonly AlertDeliveryChannel[] = ['TELEGRAM', 'NTFY', 'EMAIL'];

/**
 * How a notice is delivered. 'chain': the first channel that succeeds ends it (a failed delivery — non-2xx or 10 s —
 * moves to the next at once, D215). 'fan-out': each listed channel gets it, each with its own failover to the channels
 * after it that the notice did not already reach. 'single': only that channel (test-alert).
 */
export type DeliveryPlan =
  | { mode: 'chain'; channels: readonly AlertDeliveryChannel[] }
  | { mode: 'fan-out'; channels: readonly AlertDeliveryChannel[] }
  | { mode: 'single'; channel: AlertDeliveryChannel };

export interface Notice {
  kind: AlertKind;
  severity: Severity | null;
  incidentId: string | null;
  conversationId: string | null;
  reasonCode: string;
  plan: DeliveryPlan;
  /** Set when the decision is "do not send" (an Alert row SUPPRESSED is still written). */
  suppressed: AlertSuppressionReason | null;
}

const chainFrom = (first: AlertDeliveryChannel): DeliveryPlan => ({ mode: 'chain', channels: CHANNEL_ORDER.slice(CHANNEL_ORDER.indexOf(first)) });
export const reached = (escalationStep: number): AlertDeliveryChannel[] => CHANNEL_ORDER.slice(0, Math.min(escalationStep, 2) + 1);

function notice(i: IncidentData, kind: AlertKind, plan: DeliveryPlan, suppressed: AlertSuppressionReason | null = null): Notice {
  return { kind, severity: i.severity, incidentId: i.id, conversationId: null, reasonCode: i.reasonCode, plan, suppressed };
}

/** The first notice of a new incident, or the notice of a raise. P3 sends nothing (daily digest only). `silenced` is
 *  silencedByMaintenance's answer, which never silences a P1 but for planned phone work (spec §9.4 "P1 hiçbir zaman
 *  susturulmaz; tek istisna planlı telefon çalışmasıdır", 03-A10). */
export function openingNotice(i: IncidentData, kind: 'INCIDENT_OPENED' | 'SEVERITY_RAISED', silenced: boolean): Notice | null {
  if (i.severity === 'P3') return null;
  if (silenced) return notice(i, kind, chainFrom('TELEGRAM'), 'MAINTENANCE');
  return notice(i, kind, chainFrom('TELEGRAM'));
}

/** "Düzeldi" goes to every channel that carried the incident; nothing when the operator was never told. */
export function resolvedNotice(i: IncidentData): Notice | null {
  if (i.lastNotifiedAt === null || i.severity === 'P3') return null;
  return { ...notice(i, 'INCIDENT_RESOLVED', { mode: 'fan-out', channels: reached(i.escalationStep) }), reasonCode: 'RESOLVED' };
}

export interface EscalationOutcome {
  notices: Notice[];
  patch: Partial<Pick<IncidentData, 'alertedAt' | 'escalationStep' | 'reminderCount'>>;
}

/**
 * Spec §9.4 / D215, evaluated every tick for an unresolved incident whose first notice was decided (alertedAt set):
 *  P1 — not acked: ntfy (priority 5) at alertedAt + 10 min, e-mail at + 30 min; reminder every 30 min until resolved on
 *       every channel reached, acked or not. alertedAt is the opening — or the raise to P1, or the end of the window
 *       that held the first notice back — so a raised incident's ladder starts at the raise (03-A10).
 *  P2 — reminder every 4 h until acked or resolved.
 *  A maintenance window that silences the incident (P2; a P1 only as planned phone work) holds everything back; when it
 *  ends with the first notice still held back, that notice goes out then, and a P1's ladder starts from it.
 * alertedAt and lastNotifiedAt are stored wall-clock times: persisted timers that survive a restart (spec §6.4 names
 * "monitörün yükseltme ve hatırlatma saatleri" as the wall-clock exception).
 */
export function dueEscalation(i: IncidentData, nowMs: number, opts: { silencedByMaintenance: boolean; openingDeferred: boolean }): EscalationOutcome {
  const out: EscalationOutcome = { notices: [], patch: {} };
  if (i.alertedAt === null || i.state === 'RESOLVED' || i.severity === 'P3' || opts.silencedByMaintenance) return out;
  if (opts.openingDeferred) {
    out.notices.push(notice(i, 'INCIDENT_OPENED', chainFrom('TELEGRAM')));
    if (i.severity === 'P1') {
      out.patch.alertedAt = new Date(nowMs);
      out.patch.escalationStep = 0;
    }
    return out;
  }
  const lastTold = (i.lastNotifiedAt ?? i.alertedAt).getTime();
  if (i.severity === 'P1') {
    const sinceLadder = nowMs - i.alertedAt.getTime();
    if (i.ackedAt === null && i.escalationStep === 0 && sinceLadder >= ESCALATION.ntfyAfterMs) {
      out.notices.push(notice(i, 'INCIDENT_ESCALATED', chainFrom('NTFY')));
      out.patch.escalationStep = 1;
    } else if (i.ackedAt === null && i.escalationStep === 1 && sinceLadder >= ESCALATION.emailAfterMs) {
      out.notices.push(notice(i, 'INCIDENT_ESCALATED', chainFrom('EMAIL')));
      out.patch.escalationStep = 2;
    } else if (nowMs - lastTold >= ESCALATION.p1ReminderMs) {
      out.notices.push(notice(i, 'INCIDENT_REMINDER', { mode: 'fan-out', channels: reached(i.escalationStep) }));
      out.patch.reminderCount = i.reminderCount + 1;
    }
    return out;
  }
  if (i.ackedAt === null && nowMs - lastTold >= ESCALATION.p2ReminderMs) {
    out.notices.push(notice(i, 'INCIDENT_REMINDER', chainFrom('TELEGRAM')));
    out.patch.reminderCount = i.reminderCount + 1;
  }
  return out;
}

/** The order a delivery tries channels in: a chain from its first channel, skipping those already reached. */
export function failoverOrder(first: AlertDeliveryChannel, alreadyReached: ReadonlySet<AlertDeliveryChannel>): AlertDeliveryChannel[] {
  return CHANNEL_ORDER.slice(CHANNEL_ORDER.indexOf(first)).filter((c) => c === first || !alreadyReached.has(c));
}
```

`v2/services/monitor/src/domain/alerts/maintenance.ts`:

```ts
import { MAINTENANCE, checkCatalogEntry, type Severity } from '@jeeta/contracts';
import { matchesPattern } from '../checks/check-id';

export interface WindowLike { id: string; checkIds: readonly string[]; startsAt: Date; endsAt: Date; cancelledAt: Date | null }

export type WindowRefusal = 'NO_CHECKS' | 'UNKNOWN_CHECK' | 'P1_CHECK' | 'START_OUT_OF_RANGE' | 'END_NOT_AFTER_START' | 'TOO_LONG';

const START_PAST_MS = 60_000;          // contracts §6.6(h): start within [now − 1 min, now + 24 h]
const START_AHEAD_MS = 86_400_000;

/**
 * Spec §9.4 "Bakım modu": the one P1 exception is planned phone work — a recording session or a drill on the real app
 * while the phone service is stopped (one UiAutomation client) — which may silence `monitor.service-down:phone` and
 * `phone.*`, still for at most 2 h (03-A10). Nothing else P1 is ever silenced.
 */
export function isPlannedPhoneWork(checkIdOrPattern: string): boolean {
  return checkIdOrPattern === 'monitor.service-down:phone' || checkIdOrPattern.startsWith('phone.');
}

/** Spec §9.4 "Bakım modu" (D218): listed checks only (exact ids or patterns), P2/P3 only — a P1 only as planned phone
 *  work — mandatory end ≤ 2 h. */
export function validateWindow(req: { checkIds: readonly string[]; startsAt: Date; endsAt: Date }, nowMs: number): WindowRefusal | null {
  if (req.checkIds.length === 0) return 'NO_CHECKS';
  for (const id of req.checkIds) {
    const row = checkCatalogEntry(id);
    if (row === null) return 'UNKNOWN_CHECK';
    if (row.severity === 'P1' && !isPlannedPhoneWork(id)) return 'P1_CHECK';
  }
  const start = req.startsAt.getTime();
  const end = req.endsAt.getTime();
  if (start < nowMs - START_PAST_MS || start > nowMs + START_AHEAD_MS) return 'START_OUT_OF_RANGE';
  if (end <= start) return 'END_NOT_AFTER_START';
  if (end - start > MAINTENANCE.maxDurationMs) return 'TOO_LONG';
  return null;
}

export const needsStepUp = (req: { startsAt: Date; endsAt: Date }): boolean =>
  req.endsAt.getTime() - req.startsAt.getTime() > MAINTENANCE.stepUpAboveMs;

export function isActive(w: WindowLike, nowMs: number): boolean {
  return w.cancelledAt === null && w.startsAt.getTime() <= nowMs && nowMs < w.endsAt.getTime();
}

const listed = (windows: readonly WindowLike[], checkId: string, nowMs: number): boolean =>
  windows.some((w) => isActive(w, nowMs) && w.checkIds.some((p) => matchesPattern(checkId, p)));

/**
 * True when an active window silences the incident (spec §9.4). P2/P3: a window lists its root check. P1: only planned
 * phone work (03-A10) — every check of the incident (root and members) is listed, every P1 check among them is planned
 * phone work, and at least one is; any other P1 is never silenced.
 */
export function silencedByMaintenance(windows: readonly WindowLike[], rootCheckId: string, severity: Severity, nowMs: number, memberCheckIds: readonly string[] = []): boolean {
  if (severity !== 'P1') return listed(windows, rootCheckId, nowMs);
  const ids = [rootCheckId, ...memberCheckIds];
  return ids.some(isPlannedPhoneWork)
    && ids.every((id) => listed(windows, id, nowMs) && (checkCatalogEntry(id)?.severity !== 'P1' || isPlannedPhoneWork(id)));
}

/** Windows still worth keeping in memory (active or future, not cancelled). */
export function currentWindows<W extends WindowLike>(windows: readonly W[], nowMs: number): W[] {
  return windows.filter((w) => w.cancelledAt === null && w.endsAt.getTime() > nowMs);
}
```

`v2/services/monitor/src/domain/alerts/attention-limiter.ts`:

```ts
import { ATTENTION_LIMITS } from '@jeeta/contracts';

const HOUR_MS = 3_600_000;

/**
 * Spec §9.4 operator notifications ("insan bekliyor"): at most 1 per conversation and 20 overall in a rolling hour;
 * each excess event is counted and one ATTENTION_SUMMARY goes out when the hour window that had excess closes (D217).
 */
export class AttentionLimiter {
  private readonly lastByConversation = new Map<string, number>();
  private sent: number[] = [];
  private excess = 0;
  private excessSince: number | null = null;

  offer(conversationId: string, nowMs: number): 'SEND' | 'EXCESS' {
    this.sent = this.sent.filter((t) => nowMs - t < HOUR_MS);
    for (const [id, t] of this.lastByConversation) if (nowMs - t >= HOUR_MS) this.lastByConversation.delete(id);
    const recentForConversation = this.lastByConversation.has(conversationId);
    if (recentForConversation || this.sent.length >= ATTENTION_LIMITS.totalPerHour) {
      this.excess += 1;
      this.excessSince ??= nowMs;
      return 'EXCESS';
    }
    this.lastByConversation.set(conversationId, nowMs);
    this.sent.push(nowMs);
    return 'SEND';
  }

  /** The number of excess events to summarise, once their hour has passed; null when nothing is due. */
  dueSummary(nowMs: number): number | null {
    if (this.excess === 0 || this.excessSince === null || nowMs - this.excessSince < HOUR_MS) return null;
    const n = this.excess;
    this.excess = 0;
    this.excessSince = null;
    return n;
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/alerts/alert-policy.spec.ts`   Expected: PASS, 11 tests. Then `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs test/arch` stays green (rules 1 and 2 now scan this code).

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/domain/alerts/escalation.ts services/monitor/src/domain/alerts/maintenance.ts services/monitor/src/domain/alerts/attention-limiter.ts services/monitor/src/domain/alerts/alert-policy.spec.ts
git commit -m "feat(v2-monitor): escalation and failover, maintenance windows, the attention limiter"
```

---

### Task 8: Alert text — codes and ids only, the console link only

Spec §9.4 ("Alarm metni": Turkish titles, the reference to ack with, no customer data), §10.4 (alarm channels carry no customer data), §10.6; contracts §6.6(h) "Alert payload" (the text forms, the attention form `C-<first 6 hex of sha256(conversationId)>`, "a unit test renders every kind with fixture ids and asserts: no `@`, no digit run longer than 8 outside ids, no link other than the console origin"), D216 (`/ack <shortRef>`), 03-A6 (first lines and Telegram replies). Review Focus 4. Telegram gets plain text: there is no `parse_mode`, so nothing in a text is interpreted.

**Files:**
- Create: `v2/services/monitor/src/domain/alerts/alert-text.ts`
- Test: `v2/services/monitor/src/domain/alerts/alert-text.spec.ts`

**Interfaces:**
- Consumes: from `@jeeta/contracts`: `CHECK_CATALOG`, `ALERT_KINDS`, the types `AlertKind`, `AlertDeliveryChannel`, `AttentionKind`, `ChannelKind`, `CheckState`, `DisplayTone`, `Severity`; `patternOf`, `subjectOf` (Task 3); `type IncidentData` (Task 6).
- Produces: `interface AlertText { kind: string; severity: Severity | null; reasonCode: string; ref: string; text: string; subject: string; url: string }` (the `AlertMessage` of the channel port), `interface AlertTextContext { consoleUrl: string; channelOfAppAccount: (appAccountId: string) => 'WHATSAPP' | 'INSTAGRAM' | null; hex6: (value: string) => string }` (hex6 = first 6 hex of sha256, injected: the domain has no crypto), `titleOf(checkId: string, detail: string | null): string`, `channelOfRoot(checkId, ctx): string`, `renderIncidentAlert(kind: AlertKind, i: IncidentData, rootDetail: string | null, ctx, nowMs: number): AlertText`, `renderAttentionAlert(a: { conversationId; kind: AttentionKind; code: string | null; channel: ChannelKind }, ctx): AlertText`, `renderAttentionSummary(count: number, ctx): AlertText`, `interface DigestCounts { openedP1; openedP2; openedP3; openNow; probesPassed; probesFailed }` (numbers), `renderDigest(d: DigestCounts, ctx): AlertText`, `renderTest(channel: AlertDeliveryChannel, ctx): AlertText`, `telegramAckReply(found: boolean, ref: string): string`, `toneOf(state: CheckState, stale: boolean, badStreak: number): DisplayTone`, `worstTone(tones: Iterable<DisplayTone>): DisplayTone`.

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/domain/alerts/alert-text.spec.ts`:

```ts
import { ALERT_KINDS, CHECK_CATALOG, type AlertKind } from '@jeeta/contracts';
import type { IncidentData } from '../incidents/incident-book';
import {
  renderAttentionAlert, renderAttentionSummary, renderDigest, renderIncidentAlert, renderTest, telegramAckReply, titleOf, toneOf,
  worstTone, type AlertText, type AlertTextContext,
} from './alert-text';

const CONSOLE = 'https://console.example.org/';
const ctx: AlertTextContext = { consoleUrl: CONSOLE, channelOfAppAccount: () => 'WHATSAPP', hex6: () => 'abc123' };
const T0 = Date.parse('2026-10-02T00:00:00.000Z');
const incident: IncidentData = {
  id: '0192d000-0000-7000-8000-00000000abcd', shortRef: 'F00D42', rootCheckId: 'mail.imap-session:0192d000-0000-7000-8000-000000000011',
  reasonCode: 'DOWN', severity: 'P1', state: 'OPEN', memberCheckIds: [], cause: null, openedAt: new Date(T0), alertedAt: null,
  ackedAt: null, ackedBy: null, ackSource: null, ackNote: null, resolvedAt: new Date(T0 + 7 * 60_000), escalationStep: 0,
  lastNotifiedAt: null, reminderCount: 0, updatedAt: new Date(T0),
};
const IDS = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g;

/** Spec §9.4 / §10.4: an alert carries no customer data and no link but the console's. */
function assertClean(a: AlertText): void {
  for (const s of [a.text, a.subject]) {
    expect(s).not.toContain('@');
    expect(s.replace(IDS, '')).not.toMatch(/\d{9,}/);
    for (const link of s.match(/https?:\/\/\S+/g) ?? []) expect(link.startsWith('https://console.example.org/')).toBe(true);
  }
}

describe('alert text (contracts §6.6(h) "Alert payload")', () => {
  it('renders the fixed incident lines with the short reference and the console link only', () => {
    const a = renderIncidentAlert('INCIDENT_OPENED', incident, null, ctx, T0);
    expect(a.text.split('\n')).toEqual([
      '[P1] Posta alınamıyor (IMAP oturumu) · F00D42',
      'Kanal: EMAIL',
      'Neden: DOWN (mail.imap-session:0192d000-0000-7000-8000-000000000011)',
      'https://console.example.org/monitor/incidents/0192d000-0000-7000-8000-00000000abcd',
      'Onay: /ack F00D42',
    ]);
    expect(a.subject).toBe('[Jeeta v2][P1] Posta alınamıyor (IMAP oturumu) F00D42');
  });
  it('every alert kind renders clean text', () => {
    const incidentKinds: AlertKind[] = ['INCIDENT_OPENED', 'SEVERITY_RAISED', 'INCIDENT_ESCALATED', 'INCIDENT_REMINDER', 'INCIDENT_RESOLVED'];
    for (const k of incidentKinds) assertClean(renderIncidentAlert(k, incident, null, ctx, T0));
    assertClean(renderAttentionAlert({ conversationId: '0192d000-0000-7000-8000-000000000099', kind: 'HANDOFF', code: 'MODEL_HANDOFF', channel: 'WHATSAPP' }, ctx));
    assertClean(renderAttentionSummary(7, ctx));
    assertClean(renderDigest({ openedP1: 1, openedP2: 2, openedP3: 3, openNow: 1, probesPassed: 70, probesFailed: 2 }, ctx));
    assertClean(renderTest('NTFY', ctx));
    const rendered = new Set([...incidentKinds, 'ATTENTION', 'ATTENTION_SUMMARY', 'DAILY_DIGEST', 'TEST']);
    expect(ALERT_KINDS.every((k) => rendered.has(k))).toBe(true);
  });
  it('the resolved notice says how long it lasted', () => {
    expect(renderIncidentAlert('INCIDENT_RESOLVED', incident, null, ctx, T0).text.split('\n').slice(0, 2)).toEqual(['[DÜZELDİ] Posta alınamıyor (IMAP oturumu) · F00D42', 'Süre: 7 dk']);
  });
  it('has a Turkish title for every catalog pattern and a class title for the probe-class check', () => {
    for (const row of CHECK_CATALOG) expect(titleOf(row.pattern, null)).not.toBe('Denetim kırmızı');
    expect(titleOf('monitor.probe-class:EMAIL', 'MARKER_LOST')).toBe('İşaret yolda silindi');
    expect(titleOf('mail.db', null)).toBe('Veritabanına ulaşılamıyor (mail)');
  });
  it('answers Telegram acks in plain text', () => {
    expect(telegramAckReply(true, 'f00d42')).toBe('Onaylandı: F00D42');
    expect(telegramAckReply(false, 'f00d42')).toBe('Açık olay bulunamadı: F00D42');
  });
});

describe('tones (spec §7.8)', () => {
  it('green, yellow when stale or with a bad streak, red when down, grey when unknown; overall is the worst', () => {
    expect(toneOf('up', false, 0)).toBe('green');
    expect(toneOf('up', true, 0)).toBe('yellow');
    expect(toneOf('up', false, 2)).toBe('yellow');
    expect(toneOf('down', false, 0)).toBe('red');
    expect(toneOf('unknown', false, 0)).toBe('grey');
    expect(worstTone(['green', 'grey', 'yellow'])).toBe('yellow');
    expect(worstTone([])).toBe('green');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/alerts/alert-text.spec.ts`   Expected: FAIL with `Cannot find module './alert-text' from 'src/domain/alerts/alert-text.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/domain/alerts/alert-text.ts`:

```ts
import type { AlertDeliveryChannel, AlertKind, AttentionKind, ChannelKind, CheckState, DisplayTone, Severity } from '@jeeta/contracts';
import { patternOf, subjectOf } from '../checks/check-id';
import type { IncidentData } from '../incidents/incident-book';

/** What an alert channel adapter sends (the AlertMessage of contracts §6.6(e)). */
export interface AlertText { kind: string; severity: Severity | null; reasonCode: string; ref: string; text: string; subject: string; url: string }

export interface AlertTextContext {
  /** MONITOR_CONSOLE_URL: the only link an alert may carry (spec §9.4). */
  consoleUrl: string;
  channelOfAppAccount: (appAccountId: string) => 'WHATSAPP' | 'INSTAGRAM' | null;
  /** First 6 hex of sha256 (the conversation short reference "C-…"); injected because the domain has no crypto. */
  hex6: (value: string) => string;
}

const BY_SUFFIX: ReadonlyArray<[string, string]> = [
  ['.db', 'Veritabanına ulaşılamıyor'], ['.bus', 'NATS bağlantısı yok'], ['.clock-step', 'Saat atladı'],
  ['.outbox', 'Olay kuyruğu birikti'], ['.jobs', 'İş kuyruğu birikti'], ['.retention', 'Saklama işi çalışmıyor'],
];
/** Fixed Turkish titles per check pattern (contracts §6.6(h) "Alert payload"). */
const TITLES: Readonly<Record<string, string>> = {
  'auth.signing': 'Jeton imzalama denetimi bozuk', 'auth.sessions': 'Oturum sayaçları',
  'mail.imap-session': 'Posta alınamıyor (IMAP oturumu)', 'mail.smtp-reachable': 'SMTP sunucusuna ulaşılamıyor',
  'mail.smtp-auth': 'SMTP girişi reddedildi, gönderim durdu', 'mail.outbound': 'Posta gönderilemiyor',
  'mail.mailbox': 'Posta kutusu durumu', 'mail.folder-sync': 'Posta klasörü yeniden eşitlendi',
  'mail.inbound-forward': 'Gelen posta konuşmaya iletilemedi',
  'conversation.control': 'Denetim anahtarları', 'conversation.outbound': 'Giden turlar bekliyor',
  'conversation.inbound': 'Gelen turlar', 'conversation.consumers': 'Konuşma servisi olay birikimi',
  'conversation.erasure': 'Silme onayı gecikti',
  'agent.control': 'AI kipi', 'agent.llm': 'AI sağlayıcısına ulaşılamıyor', 'agent.attempts': 'AI yanıt denemeleri birikti',
  'agent.reconcile': 'AI uzlaştırıcısı çalışmıyor',
  'phone.control': 'Telefon denetim anahtarları', 'phone.adb-server': 'adb sunucusu düştü', 'phone.appium-server': 'Appium düştü',
  'phone.device': 'Telefon bağlantısı koptu', 'phone.battery': 'Telefon pili', 'phone.charging': 'Telefon şarjı',
  'phone.ui-automation': 'Telefon arayüz sürücüsü düştü', 'phone.ui-roundtrip': 'Telefon ekranı okunamıyor',
  'phone.notif-poll': 'Telefon bildirimleri okunamıyor', 'phone.lease': 'Telefon kirası takıldı',
  'phone.intents': 'Telefon gönderimleri bekliyor', 'phone.inbound-forward': 'Telefon mesajı konuşmaya iletilemedi',
  'phone.security-dialog': 'Telefonda onay isteyen güvenlik diyaloğu', 'phone.evidence-store': 'Kanıt deposu doldu',
  'phone.device-settings': 'Telefon ayarları sapmış', 'phone.app': 'Uygulama oturumu kapandı ya da kısıtlandı',
  'phone.app-version': 'Doğrulanmamış uygulama sürümü', 'phone.unknown-dialog': 'Telefonda bilinmeyen diyalog',
  'phone.probe-marker': 'Prob hesabından işaretsiz mesaj', 'phone.channel': 'Telefon kanalı',
  'gateway.sse': 'Konsol akışı', 'gateway.revocation': 'Oturum iptal listesi eski', 'gateway.jwks': 'Gateway anahtarları yüklenemedi',
  'gateway.access': 'Cloudflare Access denetimi eksik',
  'monitor.heartbeat': 'Servis düştü', 'monitor.service-down': 'Servis 60 saniyeden uzun düşük', 'monitor.tcp': 'TCP portu kapalı',
  'monitor.tcp:postgres': 'PostgreSQL düşük', 'monitor.tcp:nats-client': 'NATS düşük', 'monitor.http-ready': 'Servis hazır değil',
  'monitor.nats': 'NATS düşük', 'monitor.js-consumer': 'Olay tüketicisi takıldı', 'monitor.dlq': 'Ölü mektup',
  'monitor.dlq-critical': 'Ölü mektupta mesaj ya da gönderim sonucu', 'monitor.disk': 'Disk %80 dolu', 'monitor.disk-critical': 'Disk %90 dolu',
  'monitor.memory': 'Bellek dolu', 'monitor.host-temp': 'Makine ısındı', 'monitor.host-network': 'Makinenin internet bağlantısı yok',
  'monitor.time-sync': 'Saat eşitlemesi yok', 'monitor.restarts': 'Servis yeniden başladı', 'monitor.crash-loop': 'Çökme döngüsü',
  'monitor.hop-latency': 'Gecikme hedefi aşıldı', 'monitor.probe': 'Uçtan uca döngü bozuldu',
  'monitor.probe-evidence': 'Prob kanıtı bayatlıyor', 'monitor.probe-overdue': 'Prob kanıtı çok eski',
  'monitor.probe-class': 'Gözetim kör: prob hesabı', 'monitor.probe-imap': 'Prob posta kutusu okunamıyor',
  'monitor.alert-channel': 'Alarm kanalı bozuk', 'monitor.alerting': 'Hiçbir alarm kanalı çalışmıyor',
  'monitor.b5-unexplained': 'Nedensiz yanıtsız tur var', 'monitor.b5-overdue': 'Nedensiz yanıtsız tur 15 dakikadan eski',
  'monitor.battery-low': 'Telefon pili %30 ya da altında', 'monitor.battery-hot': 'Telefon ısındı',
  'monitor.not-charging': 'Telefon şarj olmuyor', 'monitor.device-lost': 'Telefon 30 saniyedir yok',
  'monitor.device-unauthorized': 'Telefon USB yetkisini kaybetti', 'monitor.first-contact-cap': 'İlk-temas sınırı doldu',
  'monitor.login-failures': 'Çok sayıda başarısız giriş', 'monitor.tick': 'Gözetmen tıkı gecikiyor',
  'monitor.deadman': 'Dış nabız gönderilemiyor', 'monitor.write-behind': 'Gözetmen kayıt tamponu doluyor',
  'monitor.retention': 'Gözetmen saklama işi çalışmıyor', 'monitor.host-job': 'Makine işi başarısız ya da gecikmiş',
};
const PROBE_CLASS_TITLES: Readonly<Record<string, string>> = {
  PROBE_SIDE: 'Gözetim kör: prob hesabı', MARKER_LOST: 'İşaret yolda silindi',
  CHECK_JUNK_OR_MX: "Prob ulaşmadı: gereksiz klasörünü / MX'i denetle",
};
const ATTENTION_TITLES: Readonly<Record<AttentionKind, string>> = {
  HANDOFF: 'AI devretti', SUPPRESSED_INBOUND: 'Otomatik yanıt verilmedi', SEND_FAILED: 'Gönderilemedi',
  UNCONFIRMED: 'Gitti mi bilinmiyor', DELIVERY_FAILED: 'Ulaşmadı', LOOP_SUSPECTED: 'Döngü şüphesi',
  EXTERNAL_REPLY: 'Telefondan elle yanıtlandı', WEAK_IDENTITY: 'Kişinin numarası doğrulanmadı',
  MEDIA_ONLY: 'Yalnız medya geldi', MESSAGE_REQUEST: 'Mesaj isteği', PAUSED_INBOUND: 'Devralınan konuşmaya mesaj',
  RATE_LIMITED: 'AI gönderim sınırı doldu',
};

export function titleOf(checkId: string, detail: string | null): string {
  const pattern = patternOf(checkId);
  const byClass = pattern === 'monitor.probe-class' && detail !== null ? PROBE_CLASS_TITLES[detail] : undefined;
  if (byClass !== undefined) return byClass;
  const exact = TITLES[checkId] ?? TITLES[pattern];
  if (exact) return exact;
  const [service] = pattern.split('.');
  const bySuffix = BY_SUFFIX.find(([s]) => pattern.endsWith(s));
  return bySuffix ? `${bySuffix[1]} (${service})` : 'Denetim kırmızı';
}

/** "Kanal" of contracts §6.6(h): mail.* and e-mail probes → EMAIL; phone app/channel and phone probes → their channel. */
export function channelOfRoot(checkId: string, ctx: AlertTextContext): string {
  const pattern = patternOf(checkId);
  const subject = subjectOf(checkId) ?? '';
  if (pattern.startsWith('mail.')) return 'EMAIL';
  if (pattern.startsWith('monitor.probe')) {
    const kind = subject.split('-')[0] ?? '';
    return ['EMAIL', 'WHATSAPP', 'INSTAGRAM'].includes(kind) ? kind : '-';
  }
  if (pattern === 'phone.app' || pattern === 'phone.channel') return ctx.channelOfAppAccount(subject) ?? '-';
  return '-';
}

const base = (ctx: AlertTextContext): string => ctx.consoleUrl.replace(/\/+$/, '');
const MARK: Partial<Record<AlertKind, string>> = {
  SEVERITY_RAISED: ' (yükseltildi)', INCIDENT_ESCALATED: ' (onaylanmadı)', INCIDENT_REMINDER: ' (hatırlatma)',
};

/** Incident notices (OPENED, RAISED, ESCALATED, REMINDER, RESOLVED). Codes and ids only: no customer data. */
export function renderIncidentAlert(kind: AlertKind, i: IncidentData, rootDetail: string | null, ctx: AlertTextContext, nowMs: number): AlertText {
  const title = titleOf(i.rootCheckId, rootDetail);
  const url = `${base(ctx)}/monitor/incidents/${i.id}`;
  if (kind === 'INCIDENT_RESOLVED') {
    const minutes = Math.max(0, Math.round(((i.resolvedAt?.getTime() ?? nowMs) - i.openedAt.getTime()) / 60_000));
    return {
      kind, severity: i.severity, reasonCode: 'RESOLVED', ref: i.shortRef, url,
      subject: `[Jeeta v2][DÜZELDİ] ${title} ${i.shortRef}`,
      text: [`[DÜZELDİ] ${title} · ${i.shortRef}`, `Süre: ${minutes} dk`, url].join('\n'),
    };
  }
  return {
    kind, severity: i.severity, reasonCode: i.reasonCode, ref: i.shortRef, url,
    subject: `[Jeeta v2][${i.severity}] ${title} ${i.shortRef}`,
    text: [
      `[${i.severity}] ${title} · ${i.shortRef}${MARK[kind] ?? ''}`,
      `Kanal: ${channelOfRoot(i.rootCheckId, ctx)}`,
      `Neden: ${i.reasonCode} (${i.rootCheckId})`,
      url,
      `Onay: /ack ${i.shortRef}`,
    ].join('\n'),
  };
}

export function renderAttentionAlert(a: { conversationId: string; kind: AttentionKind; code: string | null; channel: ChannelKind }, ctx: AlertTextContext): AlertText {
  const ref = `C-${ctx.hex6(a.conversationId)}`;
  const url = `${base(ctx)}/conversations/${a.conversationId}`;
  const title = ATTENTION_TITLES[a.kind];
  return {
    kind: 'ATTENTION', severity: null, reasonCode: a.code ?? a.kind, ref, url, subject: `[Jeeta v2][İnsan bekliyor] ${title} ${ref}`,
    text: [`[İnsan bekliyor] ${title} · ${ref}`, `Kanal: ${a.channel}`, `Neden: ${a.code ?? a.kind}`, url].join('\n'),
  };
}

export function renderAttentionSummary(count: number, ctx: AlertTextContext): AlertText {
  const url = `${base(ctx)}/conversations?attention=1`;
  return {
    kind: 'ATTENTION_SUMMARY', severity: null, reasonCode: 'ATTENTION_SUMMARY', ref: '-', url,
    subject: '[Jeeta v2][İnsan bekliyor] Özet', text: [`[İnsan bekliyor] Son 1 saatte ${count} konuşma daha`, url].join('\n'),
  };
}

export interface DigestCounts { openedP1: number; openedP2: number; openedP3: number; openNow: number; probesPassed: number; probesFailed: number }
export function renderDigest(d: DigestCounts, ctx: AlertTextContext): AlertText {
  const url = `${base(ctx)}/monitor`;
  return {
    kind: 'DAILY_DIGEST', severity: 'P3', reasonCode: 'DAILY_DIGEST', ref: '-', url, subject: '[Jeeta v2][Günlük özet]',
    text: [
      '[Günlük özet] Son 24 saat',
      `Olaylar: P1 ${d.openedP1} · P2 ${d.openedP2} · P3 ${d.openedP3} · açık ${d.openNow}`,
      `Problar: başarılı ${d.probesPassed} · başarısız ${d.probesFailed}`,
      url,
    ].join('\n'),
  };
}

export function renderTest(channel: AlertDeliveryChannel, ctx: AlertTextContext): AlertText {
  const url = `${base(ctx)}/monitor`;
  return { kind: 'TEST', severity: null, reasonCode: 'TEST', ref: '-', url, subject: '[Jeeta v2][Deneme] Alarm kanalı', text: [`[Deneme] Jeeta v2 alarm kanalı: ${channel}`, url].join('\n') };
}

export const telegramAckReply = (found: boolean, ref: string): string =>
  found ? `Onaylandı: ${ref.toUpperCase()}` : `Açık olay bulunamadı: ${ref.toUpperCase()}`;

/** Console tones (spec §7.8; contracts §6.6(h) tone.ts): the monitor computes them, the console only draws. */
export function toneOf(state: CheckState, stale: boolean, badStreak: number): DisplayTone {
  if (state === 'down') return 'red';
  if (state === 'unknown') return 'grey';
  return stale || badStreak > 0 ? 'yellow' : 'green';
}
const TONE_RANK: Readonly<Record<DisplayTone, number>> = { green: 0, grey: 1, yellow: 2, red: 3 };
export function worstTone(tones: Iterable<DisplayTone>): DisplayTone {
  let worst: DisplayTone = 'green';
  for (const t of tones) if (TONE_RANK[t] > TONE_RANK[worst]) worst = t;
  return worst;
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/alerts/alert-text.spec.ts`   Expected: PASS, 6 tests. Then `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs test/arch` stays green (rules 1 and 2 now scan this code).

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/domain/alerts/alert-text.ts services/monitor/src/domain/alerts/alert-text.spec.ts
git commit -m "feat(v2-monitor): alert texts from codes and ids, with the console link only"
```

---

### Task 9: Supervision signals — the tick, the channels, the dead-man rule, the digest hour

Spec §7.6 ("Saniyelik tık"), §9.4 ("alarm kanalı çalışmıyor" P1, the dead-man ALIVE rule: last 30 ticks ran, every watched heartbeat decided, alerting up; `/fail` on ≥ 3 starts in 10 min; the P3 daily digest), B6; contracts §6.6(f) `monitor.tick` (`tickLagMs > 2000`), `monitor.alerting`, `monitor.deadman`, `DEADMAN`, `MONITOR_TICK_MS`.

**Files:**
- Create: `v2/services/monitor/src/domain/alerts/supervision-signals.ts`
- Test: `v2/services/monitor/src/domain/alerts/supervision-signals.spec.ts`

**Interfaces:**
- Consumes: from `@jeeta/contracts`: `DEADMAN`, `MONITOR_TICK_MS`, the types `AlertDeliveryChannel`, `CheckState`, `Metrics`.
- Produces: `class ChannelHealth { record(channel: AlertDeliveryChannel, ok: boolean, atMs: number, errorCode: string | null): void; lastOf(channel): { ok: boolean; atMs: number; errorCode: string | null } | null; sample(channel, enabled: boolean, nowMs: number): CheckSample }`, `alertingState(channels: ReadonlyArray<{ enabled: boolean; state: CheckState }>): CheckState`, `class TickHistory { record(nowMono: number): void; lagMs(): number; okAmongLast(count: number): number; lastTicksRan(count = DEADMAN.aliveRequiresTicks): boolean; overrunsLastMinute(nowMono: number): number; evaluate(nowMono: number): { state: CheckState; metrics: Metrics } }`, `aliveDecision(i: { lastTicksRan: boolean; heartbeatStates: readonly CheckState[]; alertingUp: boolean; startsLast10m: number }): 'ok' | 'fail' | null`, `deadmanState(i: { configured: boolean; lastAliveAgeMs: number | null; lastAliveOk: boolean | null; failReported: boolean }): { state: CheckState; metrics: Metrics }`, `localDayAndHour(nowMs: number, timeZone: string): { day: string; hour: number }`, `digestDue(nowMs: number, timeZone: string, digestHour: number, lastSentDay: string | null): string | null`.

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/domain/alerts/supervision-signals.spec.ts`:

```ts
import { ChannelHealth, TickHistory, aliveDecision, alertingState, deadmanState, digestDue, localDayAndHour } from './supervision-signals';

const T0 = Date.parse('2026-10-02T00:00:00.000Z');

describe('alert channel health', () => {
  it('is unknown when not configured, then follows the last self-check or delivery', () => {
    const h = new ChannelHealth();
    expect(h.sample('TELEGRAM', false, T0)).toMatchObject({ state: 'unknown', detail: 'NOT_CONFIGURED' });
    expect(h.sample('TELEGRAM', true, T0)).toMatchObject({ state: 'unknown', detail: 'NOT_CHECKED' });
    h.record('TELEGRAM', false, T0 + 1, 'HTTP_401');
    expect(h.sample('TELEGRAM', true, T0 + 5)).toMatchObject({ state: 'down', detail: 'HTTP_401', observedAtMs: T0 + 1 });
  });
  it('alerting is down when no enabled channel is up (none configured counts)', () => {
    expect(alertingState([])).toBe('down');
    expect(alertingState([{ enabled: false, state: 'up' }, { enabled: true, state: 'down' }])).toBe('down');
    expect(alertingState([{ enabled: true, state: 'up' }])).toBe('up');
  });
});

describe('tick history and the dead-man switch (spec §9.4)', () => {
  it('needs 30 ticks without a gap over 2 s before ALIVE may be sent', () => {
    const t = new TickHistory();
    for (let i = 0; i <= 30; i += 1) t.record(i * 1_000);
    expect(t.lastTicksRan()).toBe(true);
    t.record(30_000 + 2_500);
    expect(t.lastTicksRan()).toBe(false);
    expect(t.evaluate(32_500)).toMatchObject({ state: 'up', metrics: { tickLagMs: 1_500 } });
    t.record(32_500 + 3_100);
    expect(t.evaluate(35_600).state).toBe('down');
  });
  it('pings ok only with every heartbeat decided and alerting up; fails on 3 starts in 10 min or no working channel', () => {
    const base = { lastTicksRan: true, heartbeatStates: ['up', 'down'] as const, alertingUp: true, startsLast10m: 1 };
    expect(aliveDecision(base)).toBe('ok');
    expect(aliveDecision({ ...base, heartbeatStates: ['up', 'unknown'] })).toBeNull();
    expect(aliveDecision({ ...base, lastTicksRan: false })).toBeNull();
    expect(aliveDecision({ ...base, startsLast10m: 3 })).toBe('fail');
    expect(aliveDecision({ ...base, alertingUp: false })).toBe('fail');
  });
  it('monitor.deadman is down when the last ALIVE failed or is older than 90 s; unknown when not configured', () => {
    expect(deadmanState({ configured: false, lastAliveAgeMs: null, lastAliveOk: null, failReported: false }).state).toBe('unknown');
    expect(deadmanState({ configured: true, lastAliveAgeMs: 30_000, lastAliveOk: true, failReported: false }).state).toBe('up');
    expect(deadmanState({ configured: true, lastAliveAgeMs: 90_001, lastAliveOk: true, failReported: false }).state).toBe('down');
    expect(deadmanState({ configured: true, lastAliveAgeMs: 1_000, lastAliveOk: false, failReported: true }).state).toBe('down');
  });
});

describe('daily digest timing', () => {
  it('fires once in the configured local hour', () => {
    const at0906 = Date.parse('2026-10-02T06:06:00.000Z'); // 09:06 in Europe/Istanbul (UTC+3)
    expect(localDayAndHour(at0906, 'Europe/Istanbul')).toEqual({ day: '2026-10-02', hour: 9 });
    expect(digestDue(at0906, 'Europe/Istanbul', 9, null)).toBe('2026-10-02');
    expect(digestDue(at0906, 'Europe/Istanbul', 9, '2026-10-02')).toBeNull();
    expect(digestDue(at0906, 'Europe/Istanbul', 10, null)).toBeNull();
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/alerts/supervision-signals.spec.ts`   Expected: FAIL with `Cannot find module './supervision-signals' from 'src/domain/alerts/supervision-signals.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/domain/alerts/supervision-signals.ts`:

```ts
import { DEADMAN, MONITOR_TICK_MS, type AlertDeliveryChannel, type CheckState, type Metrics } from '@jeeta/contracts';
import type { CheckSample } from '../checks/state-machine';

/** monitor.alert-channel:<kind> (K2, ALERT_CHANNEL_CHECK_MS): a self-check or a real delivery is a sample. */
export class ChannelHealth {
  private readonly last = new Map<AlertDeliveryChannel, { ok: boolean; atMs: number; errorCode: string | null }>();

  record(channel: AlertDeliveryChannel, ok: boolean, atMs: number, errorCode: string | null): void {
    this.last.set(channel, { ok, atMs, errorCode });
  }

  lastOf(channel: AlertDeliveryChannel): { ok: boolean; atMs: number; errorCode: string | null } | null {
    return this.last.get(channel) ?? null;
  }

  /** `unknown` when the channel is not configured or disabled (contracts §6.6(h) samplers table). */
  sample(channel: AlertDeliveryChannel, enabled: boolean, nowMs: number): CheckSample {
    const l = this.last.get(channel);
    if (!enabled) return { state: 'unknown', observedAtMs: nowMs, detail: 'NOT_CONFIGURED', metrics: {}, ref: null };
    if (!l) return { state: 'unknown', observedAtMs: nowMs, detail: 'NOT_CHECKED', metrics: {}, ref: null };
    return { state: l.ok ? 'up' : 'down', observedAtMs: l.atMs, detail: l.errorCode, metrics: { lastCheckAgeMs: nowMs - l.atMs }, ref: null };
  }
}

/** monitor.alerting (P1): up while at least one enabled TELEGRAM/NTFY/EMAIL channel is up; none configured counts as down. */
export function alertingState(channels: ReadonlyArray<{ enabled: boolean; state: CheckState }>): CheckState {
  return channels.some((c) => c.enabled && c.state === 'up') ? 'up' : 'down';
}

/** The last ticks of the 1 s loop (monitor.tick and the dead-man rule "the last 30 ticks ran, no gap > 2 s"). */
export class TickHistory {
  private readonly ticks: number[] = [];

  record(nowMono: number): void {
    this.ticks.push(nowMono);
    while (this.ticks.length > 61) this.ticks.shift();
  }

  lagMs(): number {
    const n = this.ticks.length;
    if (n < 2) return 0;
    return Math.max(0, (this.ticks[n - 1] ?? 0) - (this.ticks[n - 2] ?? 0) - MONITOR_TICK_MS);
  }

  /** Ticks among the last `count` whose gap to the previous one was at most 2 s. */
  okAmongLast(count: number): number {
    let ok = 0;
    for (let i = Math.max(1, this.ticks.length - count); i < this.ticks.length; i += 1) {
      if ((this.ticks[i] ?? 0) - (this.ticks[i - 1] ?? 0) <= 2 * MONITOR_TICK_MS) ok += 1;
    }
    return ok;
  }

  lastTicksRan(count = DEADMAN.aliveRequiresTicks): boolean {
    return this.ticks.length > count && this.okAmongLast(count) === count;
  }

  overrunsLastMinute(nowMono: number): number {
    let n = 0;
    for (let i = 1; i < this.ticks.length; i += 1) {
      const t = this.ticks[i] ?? 0;
      if (nowMono - t <= 60_000 && t - (this.ticks[i - 1] ?? 0) > 2 * MONITOR_TICK_MS) n += 1;
    }
    return n;
  }

  /** monitor.tick: down when tickLagMs > 2000 (contracts §6.6(f)). */
  evaluate(nowMono: number): { state: CheckState; metrics: Metrics } {
    const lag = this.lagMs();
    return { state: lag > 2_000 ? 'down' : 'up', metrics: { tickLagMs: lag, overruns1m: this.overrunsLastMinute(nowMono), ticksOk30: this.okAmongLast(30) } };
  }
}

/**
 * Spec §9.4 "Ölü adam anahtarı" ALIVE: 'ok' only when the last 30 ticks ran, every service heartbeat is up or down
 * (none unknown) and the alerting is up; 'fail' when the monitor started 3 times in 10 min or every channel is broken;
 * null = send nothing (the silence is the alarm). The 30 s spacing is the caller's.
 */
export function aliveDecision(i: { lastTicksRan: boolean; heartbeatStates: readonly CheckState[]; alertingUp: boolean; startsLast10m: number }): 'ok' | 'fail' | null {
  if (i.startsLast10m >= DEADMAN.failOnRestarts.atLeast || !i.alertingUp) return 'fail';
  if (i.lastTicksRan && i.heartbeatStates.every((s) => s !== 'unknown')) return 'ok';
  return null;
}

/** monitor.deadman (contracts §6.6(f)): down when configured and the last ALIVE ping failed or is older than 90 s. */
export function deadmanState(i: { configured: boolean; lastAliveAgeMs: number | null; lastAliveOk: boolean | null; failReported: boolean }): { state: CheckState; metrics: Metrics } {
  const metrics: Metrics = { configured: i.configured, lastAlivePingAgeMs: i.lastAliveAgeMs, lastAlivePingOk: i.lastAliveOk, failReported: i.failReported };
  if (!i.configured) return { state: 'unknown', metrics };
  const down = i.lastAliveOk === false || i.lastAliveAgeMs === null || i.lastAliveAgeMs > 90_000;
  return { state: down ? 'down' : 'up', metrics };
}

/** "YYYY-MM-DD" and the hour of `nowMs` in `timeZone` (the daily P3 digest at MONITOR_DIGEST_HOUR, spec §9.4). */
export function localDayAndHour(nowMs: number, timeZone: string): { day: string; hour: number } {
  const parts = new Intl.DateTimeFormat('en-CA', { timeZone, year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', hourCycle: 'h23' })
    .formatToParts(new Date(nowMs));
  const get = (t: string): string => parts.find((p) => p.type === t)?.value ?? '00';
  return { day: `${get('year')}-${get('month')}-${get('day')}`, hour: Number(get('hour')) };
}

/** The day key to send the digest for now, or null (already sent today, or not the digest hour). */
export function digestDue(nowMs: number, timeZone: string, digestHour: number, lastSentDay: string | null): string | null {
  const { day, hour } = localDayAndHour(nowMs, timeZone);
  return hour === digestHour && day !== lastSentDay ? day : null;
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/alerts/supervision-signals.spec.ts`   Expected: PASS, 6 tests. Then `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs test/arch` stays green (rules 1 and 2 now scan this code).

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/domain/alerts/supervision-signals.ts services/monitor/src/domain/alerts/supervision-signals.spec.ts
git commit -m "feat(v2-monitor): tick, channel, dead-man and digest signals"
```

---

### Task 10: The dead-letter index and the hop window

Spec §6.3 ("Ölü mektup": metadata only, P1 for dead inbound-message, foreign-echo and send-result events, P2 otherwise; redrive is re-processing), §8.1 (hop segments and targets), §8.4 (the timeline), §9.1 (`monitor.hop-latency`); contracts §5.4 (`DlqRecord`, `dlqSeverity`), §6.6(h) `HOP_SEGMENTS`, `RETENTION`, `DLQ_INDEX_MAX`, D237 (the index in memory and `state.json`, 72 h, newest 1,000), D59 (a clock step drops a hop duration), D32.

**Files:**
- Create: `v2/services/monitor/src/domain/dlq/dlq-index.ts`, `v2/services/monitor/src/domain/hops/hop-index.ts`
- Test: `v2/services/monitor/src/domain/dlq/dlq-and-hops.spec.ts`

**Interfaces:**
- Consumes: from `@jeeta/contracts`: `CONSUMERS`, `DLQ_INDEX_MAX`, `dlqSeverity(record): 'P1' | 'P2'`, `HOP_SEGMENTS`, `RETENTION`, the types `DlqRecord`, `DlqRedriveResponse`, `HopMark`, `HopName`, `CheckState`, `Metrics`, `ServiceName`.
- Produces: `type RedriveOutcome`, `interface DeadLetterEntry { record: DlqRecord; redrive: { at: Date; outcome: RedriveOutcome } | null }`, `DLQ_RETAIN_MS` (72 h), `DLQ_SERVICES`, `dlqKey(r: Pick<DlqRecord, 'consumer' | 'stream' | 'seq'>): string` (`<consumer>|<stream>|<seq>`), `isRedrivable(consumer: string): boolean`, `isCleared(e: DeadLetterEntry): boolean`, `class DlqIndex { constructor(initial: readonly DeadLetterEntry[] = []); add(record: DlqRecord, nowMs: number): boolean; find(key: string): DeadLetterEntry | undefined; setRedrive(key, outcome: RedriveOutcome, at: Date): void; prune(nowMs: number): number; list(opts: { service: ServiceName | null; includeRedriven: boolean; limit: number }): DeadLetterEntry[]; all(): DeadLetterEntry[]; counts(): { unredriven: number; unredrivenP1: number }; evaluate(): Array<{ checkId: string; state: CheckState; metrics: Metrics }> }` (`dlq-index.ts`); `interface TimelineHop`, `interface SegmentDuration`, `type ClockStepProbe = (service: ServiceName, fromMs: number, toMs: number) => boolean`, `class HopIndex { constructor(clockStep: ClockStepProbe = () => false); add(m: HopMark, nowMono: number): SegmentDuration[]; prune(nowMono: number, nowMs: number): void; marksOf(correlationId: string); timeline(correlationId: string): TimelineHop[] | null; segments(): Array<{ id; targetMs; count15m; p50Ms; p95Ms; overTarget15m }>; latencyChecks(): Array<{ checkId: string; state: CheckState; metrics: Metrics }> }` (`hop-index.ts`).

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/domain/dlq/dlq-and-hops.spec.ts`:

```ts
import type { DlqRecord, HopMark } from '@jeeta/contracts';
import { HopIndex } from '../hops/hop-index';
import { DlqIndex, dlqKey, isRedrivable } from './dlq-index';

const T0 = Date.parse('2026-10-02T00:00:00.000Z');
const rec = (over: Partial<DlqRecord> = {}): DlqRecord => ({
  source: 'runner', service: 'conversation', consumer: 'conversation--mail', stream: 'V2_MAIL', seq: 7,
  subject: 'v2.mail.evt.inbound-received.v1', errorCode: 'PERMANENT', detailCode: 'CONV_ACCOUNT_NOT_FOUND', deliveryCount: 1,
  failedAt: new Date(T0).toISOString(), ...over,
});

describe('DlqIndex (D237, spec §6.3)', () => {
  it('indexes one record per (consumer, stream, seq): the runner copy and the advisory copy are one message', () => {
    const ix = new DlqIndex();
    expect(ix.add(rec(), T0)).toBe(true);
    expect(ix.add(rec({ source: 'advisory', subject: null, errorCode: 'MAX_DELIVERIES' }), T0)).toBe(false);
    expect(ix.counts()).toEqual({ unredriven: 1, unredrivenP1: 1 });
  });
  it('a dead inbound message is P1 on monitor.dlq-critical, anything else P2 on monitor.dlq, one check per service', () => {
    const ix = new DlqIndex();
    ix.add(rec(), T0);
    ix.add(rec({ seq: 8, subject: 'v2.mail.evt.mailbox-registered.v1' }), T0);
    const states = Object.fromEntries(ix.evaluate().map((c) => [c.checkId, c.state]));
    expect(states['monitor.dlq-critical:conversation']).toBe('down');
    expect(states['monitor.dlq:conversation']).toBe('down');
    expect(states['monitor.dlq:agent']).toBe('up');
  });
  it('REDRIVEN clears a record; FAILED keeps it; older than 72 h leaves; a state-file round trip keeps both', () => {
    const ix = new DlqIndex();
    ix.add(rec(), T0);
    ix.setRedrive(dlqKey(rec()), 'FAILED', new Date(T0 + 1));
    expect(ix.counts().unredriven).toBe(1);
    ix.setRedrive(dlqKey(rec()), 'REDRIVEN', new Date(T0 + 2));
    expect(ix.counts().unredriven).toBe(0);
    const again = new DlqIndex(JSON.parse(JSON.stringify(ix.all())) as never);
    expect(again.find(dlqKey(rec()))?.redrive?.outcome).toBe('REDRIVEN');
    expect(again.prune(T0 + 72 * 3_600_000 + 1)).toBe(1);
  });
  it('knows which consumers can be redriven', () => {
    expect(isRedrivable('conversation--mail')).toBe(true);
    expect(isRedrivable('monitor--dlq')).toBe(false);
  });
});

describe('HopIndex (D32, D59, D223)', () => {
  const mark = (hop: HopMark['hop'], service: HopMark['service'], atOffset: number, correlationId = '0192d000-0000-7000-8000-000000000001'): HopMark => ({
    correlationId, hop, service, at: new Date(T0 + atOffset).toISOString(), turnId: null, probeRunId: null, probeTurn: null, sourceAt: null,
  });
  it('measures segment durations from consecutive marks and builds the timeline', () => {
    const ix = new HopIndex();
    expect(ix.add(mark('mail.inbound-announced', 'mail', 0), 0)).toEqual([]);
    expect(ix.add(mark('mail.inbound-received', 'mail', 1_200), 1)).toEqual([{ segment: 'mail-intake', ms: 1_200, atMs: T0 + 1_200 }]);
    expect(ix.timeline('0192d000-0000-7000-8000-000000000001')?.map((h) => [h.hop, h.sinceStartMs, h.sincePrevMs])).toEqual([
      ['mail.inbound-announced', 0, 0], ['mail.inbound-received', 1_200, 1_200],
    ]);
    expect(ix.timeline('0192d000-0000-7000-8000-0000000000ff')).toBeNull();
  });
  it('drops a duration that spans a reported clock step', () => {
    const ix = new HopIndex((service) => service === 'mail');
    ix.add(mark('mail.inbound-announced', 'mail', 0), 0);
    expect(ix.add(mark('mail.inbound-received', 'mail', 900), 1)).toEqual([]);
  });
  it('turns monitor.hop-latency down when 3 of the last 5 exceed the target', () => {
    const ix = new HopIndex();
    [1_000, 6_000, 7_000, 2_000, 8_000].forEach((ms, i) => {
      const id = `0192d000-0000-7000-8000-00000000000${i}`;
      ix.add(mark('mail.inbound-announced', 'mail', 0, id), i);
      ix.add(mark('mail.inbound-received', 'mail', ms, id), i);
    });
    expect(ix.latencyChecks().find((c) => c.checkId === 'monitor.hop-latency:mail-intake')).toMatchObject({ state: 'down', metrics: { overTarget: 3 } });
    expect(ix.segments().find((s) => s.id === 'mail-intake')).toMatchObject({ count15m: 5, overTarget15m: 3, p50Ms: 6_000 });
  });
  it('forgets marks after 15 minutes', () => {
    const ix = new HopIndex();
    ix.add(mark('mail.inbound-announced', 'mail', 0), 0);
    ix.prune(900_001, T0 + 900_001);
    expect(ix.timeline('0192d000-0000-7000-8000-000000000001')).toBeNull();
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/dlq/dlq-and-hops.spec.ts`   Expected: FAIL with `Cannot find module '../hops/hop-index' from 'src/domain/dlq/dlq-and-hops.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/domain/dlq/dlq-index.ts`:

```ts
import {
  CONSUMERS, DLQ_INDEX_MAX, dlqSeverity,
  type CheckState, type DlqRecord, type DlqRedriveResponse, type Metrics, type ServiceName,
} from '@jeeta/contracts';

export type RedriveOutcome = DlqRedriveResponse['outcome'];
export interface DeadLetterEntry { record: DlqRecord; redrive: { at: Date; outcome: RedriveOutcome } | null }

/** V2_DLQ max_age (contracts §5.2): an entry older than this leaves the index. */
export const DLQ_RETAIN_MS = 72 * 3_600_000;
/** Services that own a consumer: each has monitor.dlq:<service> and monitor.dlq-critical:<service>. */
export const DLQ_SERVICES: readonly ServiceName[] = [...new Set(CONSUMERS.map((c) => c.service))];

export const dlqKey = (r: Pick<DlqRecord, 'consumer' | 'stream' | 'seq'>): string => `${r.consumer}|${r.stream}|${r.seq}`;
export const isRedrivable = (consumer: string): boolean => CONSUMERS.find((c) => c.name === consumer)?.redrivable === true;
/** REDRIVEN / ALREADY_PROCESSED / EXPIRED clear a record from the unredriven count; FAILED and NO_CONSUMER keep it. */
export const isCleared = (e: DeadLetterEntry): boolean =>
  e.redrive !== null && (e.redrive.outcome === 'REDRIVEN' || e.redrive.outcome === 'ALREADY_PROCESSED' || e.redrive.outcome === 'EXPIRED');

/**
 * The monitor's dead-letter index (D237): metadata-only records younger than 72 h, the newest DLQ_INDEX_MAX, each with its
 * last redrive. Kept in memory and in state.json; never rebuilt from V2_DLQ (the monitor reads no stream by sequence).
 */
export class DlqIndex {
  private readonly entries = new Map<string, DeadLetterEntry>();

  constructor(initial: readonly DeadLetterEntry[] = []) {
    for (const e of [...initial].sort((a, b) => Date.parse(a.record.failedAt) - Date.parse(b.record.failedAt))) {
      this.entries.set(dlqKey(e.record), { record: e.record, redrive: e.redrive });
    }
    this.trim();
  }

  /** False when the record was already indexed (the runner's and the advisory's copy of one message, or a redelivery). */
  add(record: DlqRecord, nowMs: number): boolean {
    const key = dlqKey(record);
    if (this.entries.has(key)) return false;
    if (nowMs - Date.parse(record.failedAt) > DLQ_RETAIN_MS) return false;
    this.entries.set(key, { record, redrive: null });
    this.trim();
    return true;
  }

  find(key: string): DeadLetterEntry | undefined {
    return this.entries.get(key);
  }

  setRedrive(key: string, outcome: RedriveOutcome, at: Date): void {
    const e = this.entries.get(key);
    if (e) e.redrive = { at, outcome };
  }

  prune(nowMs: number): number {
    let n = 0;
    for (const [key, e] of this.entries) {
      if (nowMs - Date.parse(e.record.failedAt) > DLQ_RETAIN_MS) { this.entries.delete(key); n += 1; }
    }
    return n;
  }

  /** Newest first (q.dlq: last 72 h). */
  list(opts: { service: ServiceName | null; includeRedriven: boolean; limit: number }): DeadLetterEntry[] {
    return [...this.entries.values()]
      .filter((e) => (opts.service === null || e.record.service === opts.service) && (opts.includeRedriven || !isCleared(e)))
      .sort((a, b) => Date.parse(b.record.failedAt) - Date.parse(a.record.failedAt))
      .slice(0, opts.limit);
  }

  all(): DeadLetterEntry[] {
    return [...this.entries.values()];
  }

  counts(): { unredriven: number; unredrivenP1: number } {
    const open = [...this.entries.values()].filter((e) => !isCleared(e));
    return { unredriven: open.length, unredrivenP1: open.filter((e) => dlqSeverity(e.record) === 'P1').length };
  }

  /** monitor.dlq:<service> (P2) and monitor.dlq-critical:<service> (P1): one check per service and severity (D222). */
  evaluate(): Array<{ checkId: string; state: CheckState; metrics: Metrics }> {
    const out: Array<{ checkId: string; state: CheckState; metrics: Metrics }> = [];
    for (const service of DLQ_SERVICES) {
      const open = [...this.entries.values()].filter((e) => e.record.service === service && !isCleared(e));
      const p1 = open.filter((e) => dlqSeverity(e.record) === 'P1').length;
      const p2 = open.length - p1;
      out.push({ checkId: `monitor.dlq:${service}`, state: p2 > 0 ? 'down' : 'up', metrics: { unredriven: p2 } });
      out.push({ checkId: `monitor.dlq-critical:${service}`, state: p1 > 0 ? 'down' : 'up', metrics: { unredriven: p1 } });
    }
    return out;
  }

  private trim(): void {
    while (this.entries.size > DLQ_INDEX_MAX) {
      const oldest = [...this.entries.entries()].sort((a, b) => Date.parse(a[1].record.failedAt) - Date.parse(b[1].record.failedAt))[0];
      if (!oldest) break;
      this.entries.delete(oldest[0]);
    }
  }
}
```

`v2/services/monitor/src/domain/hops/hop-index.ts`:

```ts
import { HOP_SEGMENTS, RETENTION, type CheckState, type HopMark, type HopName, type Metrics, type ServiceName } from '@jeeta/contracts';

interface StoredMark { hop: HopName; service: ServiceName; atMs: number; turnId: string | null; probeRunId: string | null; probeTurn: number | null; receivedMono: number }
export interface TimelineHop { hop: HopName; service: ServiceName; at: string; turnId: string | null; sinceStartMs: number; sincePrevMs: number }
export interface SegmentDuration { segment: string; ms: number; atMs: number }
/** True when a clock step reported by `service` (its <svc>.clock-step lastStepAt) lies inside [fromMs, toMs] (D59). */
export type ClockStepProbe = (service: ServiceName, fromMs: number, toMs: number) => boolean;

const MAX_IDS = 10_000;
const KEEP_DURATIONS = 500;

/**
 * Hop marks of the last 15 minutes (spec §6.3 "Hop işaretleri", §9.7; D32, D59, D223): at most 10,000 correlation ids,
 * oldest evicted. A duration is the difference of the wall `at` of consecutive marks of one correlationId; one whose
 * window holds a reported clock step is dropped. A lost mark is a gap, never a failure.
 */
export class HopIndex {
  private readonly byId = new Map<string, StoredMark[]>();
  private readonly durations = new Map<string, SegmentDuration[]>();

  constructor(private readonly clockStep: ClockStepProbe = () => false) {}

  /** Stores the mark; returns the segment durations it completes (for rollups and monitor.hop-latency). */
  add(m: HopMark, nowMono: number): SegmentDuration[] {
    const atMs = Date.parse(m.at);
    const list = this.byId.get(m.correlationId) ?? [];
    if (!this.byId.has(m.correlationId)) {
      this.byId.set(m.correlationId, list);
      if (this.byId.size > MAX_IDS) this.byId.delete(this.byId.keys().next().value as string);
    }
    const stored: StoredMark = { hop: m.hop, service: m.service, atMs, turnId: m.turnId, probeRunId: m.probeRunId, probeTurn: m.probeTurn, receivedMono: nowMono };
    list.push(stored);
    const done: SegmentDuration[] = [];
    for (const seg of HOP_SEGMENTS) {
      if (seg.to !== m.hop) continue;
      const from = list.filter((x) => x.hop === seg.from && x.atMs <= atMs && (x.probeTurn ?? 0) === (m.probeTurn ?? 0)).pop();
      if (!from) continue;
      if (this.clockStep(from.service, from.atMs, atMs) || this.clockStep(m.service, from.atMs, atMs)) continue;
      const d: SegmentDuration = { segment: seg.id, ms: atMs - from.atMs, atMs };
      const ds = this.durations.get(seg.id) ?? [];
      ds.push(d);
      this.durations.set(seg.id, ds.slice(-KEEP_DURATIONS));
      done.push(d);
    }
    return done;
  }

  prune(nowMono: number, nowMs: number): void {
    for (const [id, list] of this.byId) {
      const kept = list.filter((x) => nowMono - x.receivedMono <= RETENTION.memoryWindowMs);
      if (kept.length === 0) this.byId.delete(id); else this.byId.set(id, kept);
    }
    for (const [seg, ds] of this.durations) this.durations.set(seg, ds.filter((d) => nowMs - d.atMs <= RETENTION.memoryWindowMs));
  }

  marksOf(correlationId: string): ReadonlyArray<Omit<StoredMark, 'receivedMono'>> {
    return [...(this.byId.get(correlationId) ?? [])].sort((a, b) => a.atMs - b.atMs);
  }

  /** q.timeline from memory; null when no mark of that id is held (contracts §6.6(c) TimelineView). */
  timeline(correlationId: string): TimelineHop[] | null {
    const marks = this.marksOf(correlationId);
    if (marks.length === 0) return null;
    const start = marks[0]?.atMs ?? 0;
    return marks.map((m, i) => ({
      hop: m.hop, service: m.service, at: new Date(m.atMs).toISOString(), turnId: m.turnId,
      sinceStartMs: Math.max(0, m.atMs - start), sincePrevMs: i === 0 ? 0 : Math.max(0, m.atMs - (marks[i - 1]?.atMs ?? m.atMs)),
    }));
  }

  /** HopSegmentView of the snapshot (spec B3: every hop's duration visible). */
  segments(): Array<{ id: string; targetMs: number | null; count15m: number; p50Ms: number | null; p95Ms: number | null; overTarget15m: number }> {
    return HOP_SEGMENTS.map((seg) => {
      const ms = (this.durations.get(seg.id) ?? []).map((d) => d.ms).sort((a, b) => a - b);
      const pct = (p: number): number | null => (ms.length === 0 ? null : ms[Math.min(ms.length - 1, Math.ceil(p * ms.length) - 1)] ?? null);
      return {
        id: seg.id, targetMs: seg.targetMs, count15m: ms.length, p50Ms: pct(0.5), p95Ms: pct(0.95),
        overTarget15m: seg.targetMs === null ? 0 : ms.filter((x) => x > (seg.targetMs ?? 0)).length,
      };
    });
  }

  /** monitor.hop-latency:<segment>: down when ≥ 3 of the last 5 measured hops exceed the target (D223, P2). */
  latencyChecks(): Array<{ checkId: string; state: CheckState; metrics: Metrics }> {
    return HOP_SEGMENTS.filter((s) => s.targetMs !== null).map((seg) => {
      const last5 = (this.durations.get(seg.id) ?? []).slice(-5);
      const over = last5.filter((d) => d.ms > (seg.targetMs ?? 0)).length;
      return { checkId: `monitor.hop-latency:${seg.id}`, state: over >= 3 ? 'down' : 'up', metrics: { measured: last5.length, overTarget: over, targetMs: seg.targetMs } };
    });
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/dlq/dlq-and-hops.spec.ts`   Expected: PASS, 8 tests. Then `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs test/arch` stays green (rules 1 and 2 now scan this code).

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/domain/dlq/dlq-index.ts services/monitor/src/domain/hops/hop-index.ts services/monitor/src/domain/dlq/dlq-and-hops.spec.ts
git commit -m "feat(v2-monitor): dead-letter index and the 15-minute hop window"
```

---

### Task 11: Probe rules — schedule, pauses, retries, evidence, failure classes

Spec §7.6 ("Durdurulmuşken prob çalışmaz"; e-mail probe traffic ≤ 5 % of the business mailbox's daily limit), §9.1 (cadences, K3, "kanıt bayatlıyor" > 2 × cadence P2, "prob kanıtı kadansın 4 katından eski" P1), §9.6 (failure classes: SYSTEM_SIDE pages, PROBE_SIDE / MARKER_LOST / AMBIGUOUS do not); contracts §6.6(h) "Probes" (`PROBE_CADENCE_MS`, `PROBE_RETRY`: retry once at once, then every 5 min, at most 12; one run per kind at a time; pause reasons and their order), "Failure classes", §8.12, D210, D213. Review Focus 5: no run while sends are halted or AI is off, and no P1 for the evidence age while a pause holds or just after it ends.

**Files:**
- Create: `v2/services/monitor/src/domain/probes/probe-schedule.ts`, `v2/services/monitor/src/domain/probes/probe-evidence.ts`, `v2/services/monitor/src/domain/probes/failure-class.ts`
- Test: `v2/services/monitor/src/domain/probes/probes.spec.ts`

**Interfaces:**
- Consumes: from `@jeeta/contracts`: `probeCadenceMs(kind, depth, providerClass): number`, `PROBE_RETRY`, `PROBE_FULL_TURNS`, `PROBE_EMAIL_BUDGET_FRACTION`, `PROBE_EVIDENCE`, `K3_DOWN_FAILED_RUNS`, the types `ProbeKind`, `ProbeDepth`, `ProbeTrigger`, `ProbePauseReason`, `ProbeFailureClass`, `ProbeFailureCode`, `CheckState`, `Metrics`.
- Produces: `interface ProbeSlot { readonly kind: ProbeKind; readonly depth: ProbeDepth; lastFinishedAtMs: number | null; retry: { ofRunId: string; nextNo: number; dueAtMs: number } | null; deferredUntilMs: number | null }`, `DEFER_MS` (5 min), `interface PauseFacts { warmingUp; dbUp; controlKnown; sendsHalted; aiModeOn; metaRiskAccepted; scenarioReady; accountsConfigured; businessAiEnabled; budgetOk }` (all boolean), `pauseReasonOf(kind: ProbeKind, f: PauseFacts): ProbePauseReason | null` (first match of WARMUP, MONITOR_DB_DOWN, CONTROL_UNKNOWN, SENDS_HALTED, AI_OFF, META_RISK_NOT_ACCEPTED (phone kinds), NOT_CONFIGURED, ACCOUNT_AI_OFF, BUDGET (EMAIL)), `plannedTurns(kind: ProbeKind, depth: ProbeDepth): number`, `emailBudgetOk(turnsLast24h: number, planned: number, dailySendLimit: number): boolean`, `nextDueAtMs(slot: ProbeSlot, cadenceMs: number, firstDueAtMs: number): number`, `pickDue(slots: readonly ProbeSlot[], nowMs: number, cadenceOf: (s: ProbeSlot) => number, firstDueAtMs: number): { slot: ProbeSlot; trigger: 'SCHEDULE' | 'RETRY' } | null` (full first), `afterFinish(slot: ProbeSlot, run: { state: 'PASSED' | 'FAILED' | 'DEFERRED' | 'ABORTED'; id: string; retryOfRunId: string | null; retryNo: number }, nowMs: number): ProbeSlot` (`probe-schedule.ts`); `interface Evidence`, `interface ProbeCheck`, `class ProbeEvidenceBook { constructor(kinds: readonly ProbeKind[], initial = []); get(kind, depth): Evidence; all(): Evidence[]; onFinished(kind, depth, result: { state: 'PASSED' } | { state: 'FAILED'; failureClass: ProbeFailureClass }, atMs: number): void; setPaused(kind, depth, reason: ProbePauseReason | null, nowMs: number): void; checks(kind, depth, cadenceMs: number, nowMs: number): ProbeCheck[]; classCheck(kind): ProbeCheck }` (`probe-evidence.ts`); `interface ProbeFailureFacts`, `classifyProbeFailure(f: ProbeFailureFacts): { failureClass: ProbeFailureClass; failureCode: ProbeFailureCode }` (`failure-class.ts`).

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/domain/probes/probes.spec.ts`:

```ts
import { probeCadenceMs } from '@jeeta/contracts';
import { classifyProbeFailure, type ProbeFailureFacts } from './failure-class';
import { ProbeEvidenceBook } from './probe-evidence';
import { afterFinish, emailBudgetOk, nextDueAtMs, pauseReasonOf, pickDue, plannedTurns, type PauseFacts, type ProbeSlot } from './probe-schedule';

const T0 = Date.parse('2026-10-02T00:00:00.000Z');
const MIN = 60_000;
const ok: PauseFacts = {
  warmingUp: false, dbUp: true, controlKnown: true, sendsHalted: false, aiModeOn: true, metaRiskAccepted: true,
  scenarioReady: true, accountsConfigured: true, businessAiEnabled: true, budgetOk: true,
};
const slot = (depth: 'transport' | 'full', over: Partial<ProbeSlot> = {}): ProbeSlot => ({ kind: 'EMAIL', depth, lastFinishedAtMs: null, retry: null, deferredUntilMs: null, ...over });

describe('probe pauses (spec §7.6, D213)', () => {
  it('no probe while halted, AI off, control unread, unconfigured or over budget — in this order', () => {
    expect(pauseReasonOf('EMAIL', ok)).toBeNull();
    expect(pauseReasonOf('EMAIL', { ...ok, warmingUp: true, sendsHalted: true })).toBe('WARMUP');
    expect(pauseReasonOf('EMAIL', { ...ok, controlKnown: false, sendsHalted: true })).toBe('CONTROL_UNKNOWN');
    expect(pauseReasonOf('EMAIL', { ...ok, sendsHalted: true, aiModeOn: false })).toBe('SENDS_HALTED');
    expect(pauseReasonOf('EMAIL', { ...ok, aiModeOn: false })).toBe('AI_OFF');
    expect(pauseReasonOf('EMAIL', { ...ok, metaRiskAccepted: false })).toBeNull();
    expect(pauseReasonOf('WHATSAPP', { ...ok, metaRiskAccepted: false })).toBe('META_RISK_NOT_ACCEPTED');
    expect(pauseReasonOf('EMAIL', { ...ok, scenarioReady: false })).toBe('NOT_CONFIGURED');
    expect(pauseReasonOf('EMAIL', { ...ok, businessAiEnabled: false })).toBe('ACCOUNT_AI_OFF');
    expect(pauseReasonOf('EMAIL', { ...ok, budgetOk: false })).toBe('BUDGET');
    expect(pauseReasonOf('INSTAGRAM', { ...ok, budgetOk: false })).toBeNull();
  });
  it('keeps e-mail probe traffic within 5 % of the daily send limit (Workspace 2,000 → 100)', () => {
    expect(plannedTurns('EMAIL', 'full')).toBe(3);
    expect(emailBudgetOk(97, 3, 2_000)).toBe(true);
    expect(emailBudgetOk(98, 3, 2_000)).toBe(false);
  });
});

describe('schedule and retries (spec §9.1)', () => {
  const cadence = (s: ProbeSlot) => probeCadenceMs(s.kind, s.depth, 'workspace');
  it('first due at the end of warm-up, then last finish + cadence; full goes first when both are due', () => {
    expect(nextDueAtMs(slot('transport'), 20 * MIN, T0)).toBe(T0);
    expect(nextDueAtMs(slot('transport', { lastFinishedAtMs: T0 }), 20 * MIN, T0)).toBe(T0 + 20 * MIN);
    expect(pickDue([slot('transport'), slot('full')], T0, cadence, T0)?.slot.depth).toBe('full');
    expect(pickDue([slot('transport', { lastFinishedAtMs: T0 })], T0 + 19 * MIN, cadence, T0)).toBeNull();
  });
  it('retries once at once, then every 5 min, 12 retries at most, and a pass ends the series', () => {
    let s = afterFinish(slot('transport'), { state: 'FAILED', id: 'r0', retryOfRunId: null, retryNo: 0 }, T0);
    expect(s.retry).toEqual({ ofRunId: 'r0', nextNo: 1, dueAtMs: T0 });
    expect(pickDue([s], T0, cadence, T0)?.trigger).toBe('RETRY');
    s = afterFinish(s, { state: 'FAILED', id: 'r1', retryOfRunId: 'r0', retryNo: 1 }, T0 + MIN);
    expect(s.retry).toEqual({ ofRunId: 'r0', nextNo: 2, dueAtMs: T0 + 6 * MIN });
    s = afterFinish(s, { state: 'FAILED', id: 'r12', retryOfRunId: 'r0', retryNo: 12 }, T0 + 100 * MIN);
    expect(s.retry).toBeNull();
    expect(nextDueAtMs(s, 20 * MIN, T0)).toBe(T0 + 120 * MIN);
    s = afterFinish(slot('transport', { retry: { ofRunId: 'r0', nextNo: 3, dueAtMs: T0 } }), { state: 'PASSED', id: 'r2', retryOfRunId: 'r0', retryNo: 2 }, T0);
    expect(s.retry).toBeNull();
  });
  it('a DEFERRED run (no device lease) tries again 5 min later without evidence', () => {
    const s = afterFinish(slot('transport'), { state: 'DEFERRED', id: 'r0', retryOfRunId: null, retryNo: 0 }, T0);
    expect(nextDueAtMs(s, 30 * MIN, T0)).toBe(T0 + 5 * MIN);
  });
});

describe('probe evidence and K3 (spec §9.1 exceptions, §9.6, D210, D212)', () => {
  const cad = 20 * MIN;
  const state = (b: ProbeEvidenceBook, at: number) => Object.fromEntries(b.checks('EMAIL', 'transport', cad, at).map((c) => [c.checkId.split(':')[0], c.state]));
  it('K3 is down after 2 consecutive SYSTEM_SIDE runs and up after one pass; PROBE_SIDE never makes it down', () => {
    const b = new ProbeEvidenceBook(['EMAIL']);
    b.setPaused('EMAIL', 'transport', 'WARMUP', T0);
    b.setPaused('EMAIL', 'transport', null, T0);
    b.onFinished('EMAIL', 'transport', { state: 'FAILED', failureClass: 'SYSTEM_SIDE' }, T0 + MIN);
    expect(state(b, T0 + MIN)['monitor.probe']).toBe('unknown');
    b.onFinished('EMAIL', 'transport', { state: 'FAILED', failureClass: 'SYSTEM_SIDE' }, T0 + 2 * MIN);
    expect(state(b, T0 + 2 * MIN)['monitor.probe']).toBe('down');
    b.onFinished('EMAIL', 'transport', { state: 'PASSED' }, T0 + 3 * MIN);
    expect(state(b, T0 + 3 * MIN)['monitor.probe']).toBe('up');
    b.onFinished('EMAIL', 'transport', { state: 'FAILED', failureClass: 'PROBE_SIDE' }, T0 + 4 * MIN);
    b.onFinished('EMAIL', 'transport', { state: 'FAILED', failureClass: 'PROBE_SIDE' }, T0 + 5 * MIN);
    expect(state(b, T0 + 5 * MIN)['monitor.probe']).toBe('unknown');
    expect(b.classCheck('EMAIL')).toMatchObject({ state: 'down', detail: 'PROBE_SIDE' });
  });
  it('evidence P2 after 2 × cadence, P1 after 4 ×; the P1 stays unknown while every failure is PROBE_SIDE', () => {
    const b = new ProbeEvidenceBook(['EMAIL']);
    b.onFinished('EMAIL', 'transport', { state: 'PASSED' }, T0);
    expect(state(b, T0 + 2 * cad)).toMatchObject({ 'monitor.probe-evidence': 'up', 'monitor.probe-overdue': 'up' });
    expect(state(b, T0 + 2 * cad + 1)).toMatchObject({ 'monitor.probe-evidence': 'down', 'monitor.probe-overdue': 'up' });
    expect(state(b, T0 + 4 * cad + 1)).toMatchObject({ 'monitor.probe-overdue': 'down' });
    b.onFinished('EMAIL', 'transport', { state: 'FAILED', failureClass: 'PROBE_SIDE' }, T0 + 4 * cad);
    expect(state(b, T0 + 4 * cad + 1)).toMatchObject({ 'monitor.probe-evidence': 'down', 'monitor.probe-overdue': 'unknown' });
  });
  it('a pause makes every K3 check unknown, and lifting it restarts the evidence clock (no spurious P1)', () => {
    const b = new ProbeEvidenceBook(['EMAIL']);
    b.onFinished('EMAIL', 'transport', { state: 'PASSED' }, T0);
    b.setPaused('EMAIL', 'transport', 'SENDS_HALTED', T0 + MIN);
    expect(Object.values(state(b, T0 + 10 * cad))).toEqual(['unknown', 'unknown', 'unknown']);
    b.setPaused('EMAIL', 'transport', null, T0 + 10 * cad);
    expect(state(b, T0 + 10 * cad + MIN)).toMatchObject({ 'monitor.probe-evidence': 'up', 'monitor.probe-overdue': 'up' });
  });
  it('AMBIGUOUS gives the junk/MX hint on monitor.probe-class', () => {
    const b = new ProbeEvidenceBook(['EMAIL']);
    b.onFinished('EMAIL', 'full', { state: 'FAILED', failureClass: 'AMBIGUOUS' }, T0);
    expect(b.classCheck('EMAIL')).toMatchObject({ state: 'down', detail: 'CHECK_JUNK_OR_MX' });
    expect(b.classCheck('WHATSAPP' as never)).toBeDefined();
  });
});

describe('failure classes (spec §9.6, D211)', () => {
  const f = (over: Partial<ProbeFailureFacts>): ProbeFailureFacts => ({
    kind: 'EMAIL', probeSide: null, markerMissing: false, deviceUnavailable: false, inboundSeen: true, businessInboxHealthy: false, laterHop: null, ...over,
  });
  it('classes by the furthest hop reached', () => {
    expect(classifyProbeFailure(f({ probeSide: 'PROBE_MAILBOX_UNREADABLE' }))).toEqual({ failureClass: 'PROBE_SIDE', failureCode: 'PROBE_MAILBOX_UNREADABLE' });
    expect(classifyProbeFailure(f({ markerMissing: true, inboundSeen: false }))).toEqual({ failureClass: 'MARKER_LOST', failureCode: 'MARKER_MISSING' });
    expect(classifyProbeFailure(f({ inboundSeen: false, businessInboxHealthy: true }))).toEqual({ failureClass: 'AMBIGUOUS', failureCode: 'INBOUND_NOT_SEEN' });
    expect(classifyProbeFailure(f({ inboundSeen: false }))).toEqual({ failureClass: 'SYSTEM_SIDE', failureCode: 'INBOUND_NOT_SEEN' });
    expect(classifyProbeFailure(f({ kind: 'WHATSAPP', inboundSeen: false, businessInboxHealthy: true }))).toEqual({ failureClass: 'SYSTEM_SIDE', failureCode: 'INBOUND_NOT_SEEN' });
    expect(classifyProbeFailure(f({ laterHop: 'WRONG_THREAD' }))).toEqual({ failureClass: 'SYSTEM_SIDE', failureCode: 'WRONG_THREAD' });
    expect(classifyProbeFailure(f({ kind: 'WHATSAPP', deviceUnavailable: true }))).toEqual({ failureClass: 'SYSTEM_SIDE', failureCode: 'DEVICE_UNAVAILABLE' });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/probes/probes.spec.ts`   Expected: FAIL with `Cannot find module './failure-class' from 'src/domain/probes/probes.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/domain/probes/probe-schedule.ts`:

```ts
import {
  PROBE_EMAIL_BUDGET_FRACTION, PROBE_FULL_TURNS, PROBE_RETRY,
  type ProbeDepth, type ProbeKind, type ProbePauseReason, type ProbeTrigger,
} from '@jeeta/contracts';

/** Scheduling state of one (kind, depth) (contracts §6.6(h) "Probes"). Times are wall ms (they survive restarts). */
export interface ProbeSlot {
  readonly kind: ProbeKind;
  readonly depth: ProbeDepth;
  lastFinishedAtMs: number | null;
  /** The failed series being retried: the run it follows, the number the next retry gets, when it is due. */
  retry: { ofRunId: string; nextNo: number; dueAtMs: number } | null;
  /** A run that never got the device lease ends DEFERRED; the next try is 5 min later (spec §9.1). */
  deferredUntilMs: number | null;
}

export const DEFER_MS = 300_000;

export interface PauseFacts {
  warmingUp: boolean;
  dbUp: boolean;
  /** Both v2-control keys (sendsHalted, aiMode) read and confirmed within the last 10 s. */
  controlKnown: boolean;
  sendsHalted: boolean;
  aiModeOn: boolean;
  metaRiskAccepted: boolean;
  /** A scenario is registered for the kind and its readiness() is READY. */
  scenarioReady: boolean;
  /** EMAIL: the BUSINESS mailbox exists; phone: the BUSINESS and the PROBE app accounts exist. */
  accountsConfigured: boolean;
  businessAiEnabled: boolean;
  /** EMAIL only: the next run fits the 5 % budget. */
  budgetOk: boolean;
}

/** Why no run of this kind may start now (spec §7.6 "Durdurulmuşken prob çalışmaz", D213), or null. */
export function pauseReasonOf(kind: ProbeKind, f: PauseFacts): ProbePauseReason | null {
  if (f.warmingUp) return 'WARMUP';
  if (!f.dbUp) return 'MONITOR_DB_DOWN';
  if (!f.controlKnown) return 'CONTROL_UNKNOWN';
  if (f.sendsHalted) return 'SENDS_HALTED';
  if (!f.aiModeOn) return 'AI_OFF';
  if (kind !== 'EMAIL' && !f.metaRiskAccepted) return 'META_RISK_NOT_ACCEPTED';
  if (!f.scenarioReady || !f.accountsConfigured) return 'NOT_CONFIGURED';
  if (!f.businessAiEnabled) return 'ACCOUNT_AI_OFF';
  if (kind === 'EMAIL' && !f.budgetOk) return 'BUDGET';
  return null;
}

export const plannedTurns = (kind: ProbeKind, depth: ProbeDepth): number => (kind === 'EMAIL' && depth === 'full' ? PROBE_FULL_TURNS : 1);

/** Spec §9.1: probe traffic ≤ 5 % of the business mailbox's documented daily send limit (Workspace 2,000 → 100). */
export function emailBudgetOk(turnsLast24h: number, planned: number, dailySendLimit: number): boolean {
  return turnsLast24h + planned <= Math.floor(dailySendLimit * PROBE_EMAIL_BUDGET_FRACTION);
}

/** When the slot is next due: a retry first, else last finish + cadence; a slot that never ran is due at firstDueAtMs. */
export function nextDueAtMs(slot: ProbeSlot, cadenceMs: number, firstDueAtMs: number): number {
  const base = slot.retry !== null ? slot.retry.dueAtMs : slot.lastFinishedAtMs === null ? firstDueAtMs : slot.lastFinishedAtMs + cadenceMs;
  return slot.deferredUntilMs !== null ? Math.max(base, slot.deferredUntilMs) : base;
}

/** The slot of one kind to start now, `full` first when both are due (one run per kind at a time). */
export function pickDue(slots: readonly ProbeSlot[], nowMs: number, cadenceOf: (s: ProbeSlot) => number, firstDueAtMs: number):
  { slot: ProbeSlot; trigger: Extract<ProbeTrigger, 'SCHEDULE' | 'RETRY'> } | null {
  const due = slots.filter((s) => nextDueAtMs(s, cadenceOf(s), firstDueAtMs) <= nowMs)
    .sort((a, b) => (a.depth === b.depth ? 0 : a.depth === 'full' ? -1 : 1));
  const slot = due[0];
  return slot ? { slot, trigger: slot.retry !== null ? 'RETRY' : 'SCHEDULE' } : null;
}

/**
 * Spec §9.1 retries: after a FAILED run one retry at once, then one every 5 min, at most 12 in total; a PASSED run
 * ends the series; after the 12th the normal cadence resumes. DEFERRED tries again in 5 min; ABORTED as DEFERRED.
 */
export function afterFinish(slot: ProbeSlot, run: { state: 'PASSED' | 'FAILED' | 'DEFERRED' | 'ABORTED'; id: string; retryOfRunId: string | null; retryNo: number }, nowMs: number): ProbeSlot {
  if (run.state === 'DEFERRED' || run.state === 'ABORTED') return { ...slot, deferredUntilMs: nowMs + DEFER_MS };
  if (run.state === 'PASSED') return { ...slot, lastFinishedAtMs: nowMs, retry: null, deferredUntilMs: null };
  const nextNo = run.retryNo + 1;
  if (nextNo > PROBE_RETRY.max) return { ...slot, lastFinishedAtMs: nowMs, retry: null, deferredUntilMs: null };
  const dueAtMs = nextNo <= PROBE_RETRY.immediate ? nowMs : nowMs + PROBE_RETRY.everyMs;
  return { ...slot, lastFinishedAtMs: nowMs, retry: { ofRunId: run.retryOfRunId ?? run.id, nextNo, dueAtMs }, deferredUntilMs: null };
}
```

`v2/services/monitor/src/domain/probes/probe-evidence.ts`:

```ts
import {
  K3_DOWN_FAILED_RUNS, PROBE_EVIDENCE,
  type CheckState, type Metrics, type ProbeDepth, type ProbeFailureClass, type ProbeKind, type ProbePauseReason,
} from '@jeeta/contracts';

/** The ProbeEvidenceRecord of contracts §6.6(e) in wall ms, plus the in-memory SYSTEM_SIDE streak. */
export interface Evidence {
  readonly kind: ProbeKind;
  readonly depth: ProbeDepth;
  lastSuccessAtMs: number | null;
  lastFinishedAtMs: number | null;
  lastClass: ProbeFailureClass | null;
  failedSinceSuccess: number;
  probeSideSinceSuccess: number;
  lastPauseEndedAtMs: number | null;
  /** Consecutive SYSTEM_SIDE runs (K3 down at 2). Not persisted: restored as 1 when the last class was SYSTEM_SIDE. */
  systemSideStreak: number;
  pausedReason: ProbePauseReason | null;
  lastState: 'PASSED' | 'FAILED' | null;
}

export interface ProbeCheck { checkId: string; state: CheckState; detail: string | null; metrics: Metrics }

const key = (kind: ProbeKind, depth: ProbeDepth): string => `${kind}-${depth}`;

/** Probe evidence and the K3 checks (spec §9.1, §9.3, §9.6; D210, D212). */
export class ProbeEvidenceBook {
  private readonly ev = new Map<string, Evidence>();
  private readonly lastOfKind = new Map<ProbeKind, { atMs: number; cls: ProbeFailureClass | null }>();

  constructor(kinds: readonly ProbeKind[], initial: ReadonlyArray<Omit<Evidence, 'systemSideStreak' | 'pausedReason' | 'lastState'>> = []) {
    for (const kind of kinds) for (const depth of ['transport', 'full'] as const) {
      this.ev.set(key(kind, depth), {
        kind, depth, lastSuccessAtMs: null, lastFinishedAtMs: null, lastClass: null, failedSinceSuccess: 0, probeSideSinceSuccess: 0,
        lastPauseEndedAtMs: null, systemSideStreak: 0, pausedReason: null, lastState: null,
      });
    }
    for (const r of initial) {
      const e = this.ev.get(key(r.kind, r.depth));
      if (!e) continue;
      Object.assign(e, r, {
        systemSideStreak: r.lastClass === 'SYSTEM_SIDE' ? 1 : 0,
        lastState: r.lastFinishedAtMs === null ? null : r.lastClass === null ? 'PASSED' : 'FAILED',
      });
      if (r.lastFinishedAtMs !== null) this.noteKind(r.kind, r.lastFinishedAtMs, r.lastClass);
    }
  }

  get(kind: ProbeKind, depth: ProbeDepth): Evidence {
    const e = this.ev.get(key(kind, depth));
    if (!e) throw new Error(`no evidence slot ${key(kind, depth)}`);
    return e;
  }

  all(): Evidence[] {
    return [...this.ev.values()];
  }

  onFinished(kind: ProbeKind, depth: ProbeDepth, result: { state: 'PASSED' } | { state: 'FAILED'; failureClass: ProbeFailureClass }, atMs: number): void {
    const e = this.get(kind, depth);
    e.lastFinishedAtMs = atMs;
    if (result.state === 'PASSED') {
      Object.assign(e, { lastSuccessAtMs: atMs, lastClass: null, failedSinceSuccess: 0, probeSideSinceSuccess: 0, systemSideStreak: 0, lastState: 'PASSED' });
      this.noteKind(kind, atMs, null);
      return;
    }
    e.lastState = 'FAILED';
    e.lastClass = result.failureClass;
    e.failedSinceSuccess += 1;
    if (result.failureClass === 'PROBE_SIDE') e.probeSideSinceSuccess += 1;
    e.systemSideStreak = result.failureClass === 'SYSTEM_SIDE' ? e.systemSideStreak + 1 : 0;
    this.noteKind(kind, atMs, result.failureClass);
  }

  /** A pause that ends restarts the evidence clock (D212: age counts from max(last success, end of the last pause)). */
  setPaused(kind: ProbeKind, depth: ProbeDepth, reason: ProbePauseReason | null, nowMs: number): void {
    const e = this.get(kind, depth);
    if (e.pausedReason !== null && reason === null) e.lastPauseEndedAtMs = nowMs;
    e.pausedReason = reason;
  }

  /** monitor.probe / monitor.probe-evidence / monitor.probe-overdue for one (kind, depth). */
  checks(kind: ProbeKind, depth: ProbeDepth, cadenceMs: number, nowMs: number): ProbeCheck[] {
    const e = this.get(kind, depth);
    const subject = key(kind, depth);
    const ids = { probe: `monitor.probe:${subject}`, evidence: `monitor.probe-evidence:${subject}`, overdue: `monitor.probe-overdue:${subject}` };
    if (e.pausedReason !== null) {
      return [ids.probe, ids.evidence, ids.overdue].map((checkId) => ({ checkId, state: 'unknown' as const, detail: e.pausedReason, metrics: {} }));
    }
    const k3: CheckState = e.systemSideStreak >= K3_DOWN_FAILED_RUNS ? 'down' : e.lastState === 'PASSED' ? 'up' : 'unknown';
    const from = Math.max(e.lastSuccessAtMs ?? -Infinity, e.lastPauseEndedAtMs ?? -Infinity);
    const ageMs = Number.isFinite(from) ? nowMs - from : null;
    const metrics: Metrics = { evidenceAgeMs: ageMs, cadenceMs, failedSinceSuccess: e.failedSinceSuccess, lastClass: e.lastClass };
    const blindOnly = e.failedSinceSuccess > 0 && e.probeSideSinceSuccess === e.failedSinceSuccess;
    const graded = (factor: number): CheckState => (ageMs === null ? 'unknown' : ageMs > factor * cadenceMs ? 'down' : 'up');
    return [
      { checkId: ids.probe, state: k3, detail: e.lastClass, metrics },
      { checkId: ids.evidence, state: graded(PROBE_EVIDENCE.p2AfterCadences), detail: null, metrics },
      { checkId: ids.overdue, state: blindOnly ? 'unknown' : graded(PROBE_EVIDENCE.p1AfterCadences), detail: blindOnly ? 'PROBE_SIDE' : null, metrics },
    ];
  }

  /** monitor.probe-class:<KIND> (P2): down while the kind's latest run failed PROBE_SIDE, MARKER_LOST or AMBIGUOUS. */
  classCheck(kind: ProbeKind): ProbeCheck {
    const last = this.lastOfKind.get(kind);
    const checkId = `monitor.probe-class:${kind}`;
    if (!last) return { checkId, state: 'unknown', detail: null, metrics: {} };
    if (last.cls === 'PROBE_SIDE' || last.cls === 'MARKER_LOST') return { checkId, state: 'down', detail: last.cls, metrics: {} };
    if (last.cls === 'AMBIGUOUS') return { checkId, state: 'down', detail: 'CHECK_JUNK_OR_MX', metrics: {} };
    return { checkId, state: 'up', detail: null, metrics: {} };
  }

  private noteKind(kind: ProbeKind, atMs: number, cls: ProbeFailureClass | null): void {
    const last = this.lastOfKind.get(kind);
    if (!last || last.atMs <= atMs) this.lastOfKind.set(kind, { atMs, cls });
  }
}
```

`v2/services/monitor/src/domain/probes/failure-class.ts`:

```ts
import type { ProbeFailureClass, ProbeFailureCode, ProbeKind } from '@jeeta/contracts';

/** What a scenario learned about a failed run, hop by hop (spec §9.6: classed by the furthest hop reached). */
export interface ProbeFailureFacts {
  kind: ProbeKind;
  /** The probe's own side failed (its SMTP submission, its IMAP read, the phone's probe-send for a non-device reason). */
  probeSide: 'PROBE_SEND_FAILED' | 'PROBE_MAILBOX_UNREADABLE' | 'PROBE_ACCOUNT_UNAVAILABLE' | 'PROBE_INTERNAL' | null;
  /** A mail.probe-marker-missing for the probe address arrived in the run's window (its runId equal or null). */
  markerMissing: boolean;
  /** The phone could not reach the device for the probe (a device code, not a probe-side one). */
  deviceUnavailable: boolean;
  /** The business side saw the probe message (inbound-received / im-inbound-observed hop, or the mail ledger). */
  inboundSeen: boolean;
  /** EMAIL: mail.imap-session:<business> was up for the whole window. */
  businessInboxHealthy: boolean;
  /** The first later hop that failed, when the inbound was seen. */
  laterHop: 'NO_REPLY' | 'WRONG_THREAD' | 'WRONG_CONTENT' | 'THREAD_NOT_GROWN' | null;
}

/** Spec §9.6 / D211: PROBE_SIDE → P2 "gözetim kör"; SYSTEM_SIDE → counts toward K3 down; MARKER_LOST and AMBIGUOUS → P2. */
export function classifyProbeFailure(f: ProbeFailureFacts): { failureClass: ProbeFailureClass; failureCode: ProbeFailureCode } {
  if (f.probeSide !== null) return { failureClass: 'PROBE_SIDE', failureCode: f.probeSide };
  if (f.markerMissing) return { failureClass: 'MARKER_LOST', failureCode: 'MARKER_MISSING' };
  if (f.deviceUnavailable) return { failureClass: 'SYSTEM_SIDE', failureCode: 'DEVICE_UNAVAILABLE' };
  if (!f.inboundSeen) {
    return f.kind === 'EMAIL' && f.businessInboxHealthy
      ? { failureClass: 'AMBIGUOUS', failureCode: 'INBOUND_NOT_SEEN' }
      : { failureClass: 'SYSTEM_SIDE', failureCode: 'INBOUND_NOT_SEEN' };
  }
  return { failureClass: 'SYSTEM_SIDE', failureCode: f.laterHop ?? 'NO_REPLY' };
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/probes/probes.spec.ts`   Expected: PASS, 10 tests. Then `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs test/arch` stays green (rules 1 and 2 now scan this code).

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/domain/probes/probe-schedule.ts services/monitor/src/domain/probes/probe-evidence.ts services/monitor/src/domain/probes/failure-class.ts services/monitor/src/domain/probes/probes.spec.ts
git commit -m "feat(v2-monitor): probe schedule, pauses, retries, evidence and failure classes"
```

---

### Task 12: Sampler evaluators and the one-minute rollups

Spec §9.1 ("Örnekleyici / değerlendirici": a sampler does IO under its own timeout, the evaluator only reads memory), §9.7 (rollups 1 min, 90 days); contracts §6.6(h) "Samplers and their checks" (bad sample per check: connect fails, not 200, `numPending ≥ 1000` or an unchanged ack floor for 60 s, disk ≥ 80 / 90 %, memory ≥ 95 %, ≥ 85 °C, all network targets fail, time not synchronised, the host-job rules of §9.4 `HOST_JOB_RULES`), D224. The evaluators are pure: their input is the platform's `SampleOutcome` shape, declared here structurally because the domain cannot import `@jeeta/platform`.

**Files:**
- Create: `v2/services/monitor/src/domain/checks/sampler-evaluators.ts`, `v2/services/monitor/src/domain/history/rollup.ts`
- Test: `v2/services/monitor/src/domain/checks/sampler-evaluators.spec.ts`

**Interfaces:**
- Consumes: from `@jeeta/contracts`: `HOST_JOB_RULES`, the types `HostJobName`, `CheckState`, `CauseRef`, `Metrics`.
- Produces: `interface Evaluation { state; detail; metrics; ref }`, `type Outcome<V> = { ok: true; value: V } | { ok: false; error: string }`, `interface Reach { ok; latencyMs; errorCode }`, `evalReach(o: Outcome<Reach>): Evaluation`, `evalHttpReady(o: Outcome<Reach & { status: number | null }>): Evaluation`, `evalDisk(o, thresholdPct: 80 | 90)`, `evalMemory(o)`, `evalHostTemp(o: Outcome<number | null>)`, `evalHostNetwork(o: Outcome<Reach[]>)`, `evalTimeSync(o: Outcome<boolean | null>)`, `interface HostJobReading`, `evalHostJob(job: HostJobName, reading: HostJobReading | 'invalid' | null, nowMs, monitorStartMs): Evaluation`, `interface ConsumerRow`, `interface ConsumerReading`, `class ConsumerProgress { observe(rows: readonly ConsumerRow[], nowMono): Map<string, ConsumerReading> }`, `evalJsConsumer(o: Outcome<ConsumerReading | null>): Evaluation` (`sampler-evaluators.ts`); `interface Rollup` (the `RollupRecord` shape), `minuteOf(ms: number): number`, `class RollupAccumulator { addState(seriesKey, state, latencyMs: number | null, atMs); addDuration(seriesKey, ms, atMs); drainBefore(minuteMs): Rollup[] }` (`rollup.ts`).

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/domain/checks/sampler-evaluators.spec.ts`:

```ts
import { RollupAccumulator } from '../history/rollup';
import {
  ConsumerProgress, evalDisk, evalHostJob, evalHostNetwork, evalHostTemp, evalHttpReady, evalJsConsumer, evalMemory, evalReach, evalTimeSync,
} from './sampler-evaluators';

const T0 = Date.parse('2026-10-02T00:00:00.000Z');
const HOUR = 3_600_000;

describe('sampler evaluators (contracts §6.6(h) samplers table, D224)', () => {
  it('a failed or timed-out sample is a bad sample, never a missing one', () => {
    expect(evalReach({ ok: false, error: 'TIMEOUT' })).toMatchObject({ state: 'down', detail: 'TIMEOUT' });
    expect(evalReach({ ok: true, value: { ok: true, latencyMs: 2, errorCode: null } })).toMatchObject({ state: 'up', metrics: { latencyMs: 2 } });
    expect(evalHttpReady({ ok: true, value: { ok: true, latencyMs: 3, errorCode: null, status: 503 } })).toMatchObject({ state: 'down', detail: 'HTTP_503' });
    expect(evalHttpReady({ ok: true, value: { ok: true, latencyMs: 3, errorCode: null, status: 200 } }).state).toBe('up');
  });
  it('disk 80 / 90 %, memory 95 %, temperature 85 °C, network all-fail, time sync flag', () => {
    const disk = { ok: true as const, value: { usedPct: 85, freeBytes: 1 } };
    expect([evalDisk(disk, 80).state, evalDisk(disk, 90).state]).toEqual(['down', 'up']);
    expect(evalMemory({ ok: true, value: { usedPct: 95 } }).state).toBe('down');
    expect(evalHostTemp({ ok: true, value: null })).toMatchObject({ state: 'unknown', detail: 'NO_SENSOR' });
    expect(evalHostTemp({ ok: true, value: 86 }).state).toBe('down');
    const miss = { ok: false, latencyMs: null, errorCode: 'ECONNREFUSED' };
    expect(evalHostNetwork({ ok: true, value: [miss, { ok: true, latencyMs: 9, errorCode: null }] }).state).toBe('up');
    expect(evalHostNetwork({ ok: true, value: [miss, miss] }).state).toBe('down');
    expect(evalTimeSync({ ok: true, value: null }).state).toBe('unknown');
    expect(evalTimeSync({ ok: true, value: false }).state).toBe('down');
  });
  it('host jobs: invalid file, failed last run and a stale periodic job are down; a one-shot never run is unknown', () => {
    const reading = (over: object) => ({ lastStartAt: null, lastFinishAt: null, lastOkAt: new Date(T0), lastErrorCode: null, counts: {}, ...over });
    expect(evalHostJob('backup-physical', 'invalid', T0, T0).state).toBe('down');
    expect(evalHostJob('backup-physical', reading({ lastErrorCode: 'PG_BASEBACKUP_FAILED' }), T0, T0)).toMatchObject({ state: 'down', detail: 'PG_BASEBACKUP_FAILED' });
    expect(evalHostJob('backup-physical', reading({}), T0 + 2 * HOUR, T0).state).toBe('up');
    expect(evalHostJob('backup-physical', reading({}), T0 + 2 * HOUR + 1, T0)).toMatchObject({ state: 'down', detail: 'STALE' });
    expect(evalHostJob('migrate-mail', null, T0, T0).state).toBe('unknown');
    expect(evalHostJob('backup-physical', null, T0 + 2 * HOUR + 1, T0)).toMatchObject({ state: 'down', detail: 'NO_STATUS_FILE' });
  });
  it('a consumer is stuck when pending > 0 and its ack floor has not moved for 60 s, or pending ≥ 1000', () => {
    const p = new ConsumerProgress();
    const row = (floor: number, pending: number) => [{ stream: 'V2_MAIL', consumer: 'monitor--mail', numPending: pending, numAckPending: 0, numRedelivered: 0, ackFloorStreamSeq: floor }];
    p.observe(row(10, 3), 0);
    expect(evalJsConsumer({ ok: true, value: p.observe(row(10, 3), 59_999).get('monitor--mail') ?? null }).state).toBe('up');
    expect(evalJsConsumer({ ok: true, value: p.observe(row(10, 3), 60_000).get('monitor--mail') ?? null })).toMatchObject({ state: 'down', detail: 'STUCK' });
    expect(evalJsConsumer({ ok: true, value: p.observe(row(11, 3), 61_000).get('monitor--mail') ?? null }).state).toBe('up');
    expect(evalJsConsumer({ ok: true, value: p.observe(row(12, 1_000), 62_000).get('monitor--mail') ?? null }).detail).toBe('BACKLOG');
    expect(evalJsConsumer({ ok: true, value: null })).toMatchObject({ state: 'down', detail: 'CONSUMER_MISSING' });
  });
});

describe('RollupAccumulator (spec §9.7)', () => {
  it('aggregates per series and minute, with latency percentiles, and drains only finished minutes', () => {
    const r = new RollupAccumulator();
    for (let i = 0; i < 20; i += 1) r.addState('monitor.tcp:postgres', i < 18 ? 'up' : 'down', i + 1, T0 + i * 1_000);
    r.addDuration('hop:mail-intake', 1_200, T0 + 61_000);
    expect(r.drainBefore(T0)).toEqual([]);
    const [row] = r.drainBefore(T0 + 60_000);
    expect(row).toMatchObject({ seriesKey: 'monitor.tcp:postgres', samples: 20, upCount: 18, downCount: 2, minMs: 1, maxMs: 20, sumMs: 210, p95Ms: 19 });
    expect(r.drainBefore(T0 + 120_000)).toHaveLength(1);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/checks/sampler-evaluators.spec.ts`   Expected: FAIL with `Cannot find module '../history/rollup' from 'src/domain/checks/sampler-evaluators.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/domain/checks/sampler-evaluators.ts`:

```ts
import { HOST_JOB_RULES, type CauseRef, type CheckState, type HostJobName, type Metrics } from '@jeeta/contracts';

/** Structurally the Evaluation and SampleOutcome of @jeeta/platform (contracts §3.5): the domain cannot import it. */
export interface Evaluation { state: CheckState; detail: string | null; metrics: Metrics; ref: CauseRef | null }
export type Outcome<V> = { ok: true; value: V } | { ok: false; error: string };
/** The ProbeOutcome of contracts §6.6(e). */
export interface Reach { ok: boolean; latencyMs: number | null; errorCode: string | null }

const ev = (state: CheckState, detail: string | null, metrics: Metrics = {}): Evaluation => ({ state, detail, metrics, ref: null });
const failed = (error: string): Evaluation => ev('down', error);

/** monitor.tcp:<name>, monitor.nats: connect (or /healthz) fails → bad sample. */
export function evalReach(o: Outcome<Reach>): Evaluation {
  if (!o.ok) return failed(o.error);
  return o.value.ok ? ev('up', null, { latencyMs: o.value.latencyMs }) : ev('down', o.value.errorCode, { latencyMs: o.value.latencyMs });
}

/** monitor.http-ready:<service>: anything but 200 is bad. */
export function evalHttpReady(o: Outcome<Reach & { status: number | null }>): Evaluation {
  if (!o.ok) return failed(o.error);
  const metrics: Metrics = { latencyMs: o.value.latencyMs, status: o.value.status };
  return o.value.status === 200 ? ev('up', null, metrics) : ev('down', o.value.errorCode ?? `HTTP_${o.value.status ?? 0}`, metrics);
}

/** monitor.disk (≥ 80 %) and monitor.disk-critical (≥ 90 %): the worst of MONITOR_DISK_PATHS. */
export function evalDisk(o: Outcome<{ usedPct: number; freeBytes: number }>, thresholdPct: 80 | 90): Evaluation {
  if (!o.ok) return failed(o.error);
  const metrics: Metrics = { usedPct: o.value.usedPct, freeBytes: o.value.freeBytes };
  return ev(o.value.usedPct >= thresholdPct ? 'down' : 'up', null, metrics);
}

/** monitor.memory: ≥ 95 % used (D224). */
export function evalMemory(o: Outcome<{ usedPct: number }>): Evaluation {
  if (!o.ok) return failed(o.error);
  return ev(o.value.usedPct >= 95 ? 'down' : 'up', null, { usedPct: o.value.usedPct });
}

/** monitor.host-temp: ≥ 85 °C; `unknown` without a sensor (D224). */
export function evalHostTemp(o: Outcome<number | null>): Evaluation {
  if (!o.ok) return failed(o.error);
  if (o.value === null) return ev('unknown', 'NO_SENSOR');
  return ev(o.value >= 85 ? 'down' : 'up', null, { tempC: o.value });
}

/** monitor.host-network: down only when every target fails (D224). */
export function evalHostNetwork(o: Outcome<Reach[]>): Evaluation {
  if (!o.ok) return failed(o.error);
  const reached = o.value.filter((r) => r.ok).length;
  return ev(reached > 0 ? 'up' : 'down', reached > 0 ? null : 'ALL_TARGETS_FAILED', { reached, targets: o.value.length });
}

/** monitor.time-sync: the host's timesync flag file; `unknown` when not configured. */
export function evalTimeSync(o: Outcome<boolean | null>): Evaluation {
  if (!o.ok) return failed(o.error);
  if (o.value === null) return ev('unknown', 'NOT_CONFIGURED');
  return ev(o.value ? 'up' : 'down', o.value ? null : 'NOT_SYNCHRONIZED');
}

export interface HostJobReading { lastStartAt: Date | null; lastFinishAt: Date | null; lastOkAt: Date | null; lastErrorCode: string | null; counts: Record<string, number> }

/**
 * monitor.host-job:<job> (contracts §9.4): down when the file is invalid, when the last finished run failed, or — for a
 * periodic job — when lastOkAt (or, before any file, the monitor's start) is older than staleAfterMs; `unknown` when a
 * one-shot job's file is missing (never run). The expectation is HOST_JOB_RULES, never the file.
 */
export function evalHostJob(job: HostJobName, reading: HostJobReading | 'invalid' | null, nowMs: number, monitorStartMs: number): Evaluation {
  const rule = HOST_JOB_RULES[job];
  if (reading === 'invalid') return ev('down', 'INVALID_STATUS_FILE', { expectedEveryMs: rule.everyMs });
  if (reading === null) {
    if (rule.everyMs === null || rule.staleAfterMs === null) return ev('unknown', 'NEVER_RAN', { expectedEveryMs: rule.everyMs });
    const ageMs = nowMs - monitorStartMs;
    return ev(ageMs > rule.staleAfterMs ? 'down' : 'up', ageMs > rule.staleAfterMs ? 'NO_STATUS_FILE' : null, { lastOkAgeMs: null, expectedEveryMs: rule.everyMs });
  }
  const lastOkAgeMs = reading.lastOkAt === null ? null : nowMs - reading.lastOkAt.getTime();
  const metrics: Metrics = { lastOkAgeMs, lastErrorCode: reading.lastErrorCode, expectedEveryMs: rule.everyMs };
  if (reading.lastErrorCode !== null) return ev('down', reading.lastErrorCode, metrics);
  if (rule.staleAfterMs !== null) {
    const base = reading.lastOkAt?.getTime() ?? monitorStartMs;
    if (nowMs - base > rule.staleAfterMs) return ev('down', 'STALE', metrics);
  }
  return ev('up', null, metrics);
}

export interface ConsumerRow { stream: string; consumer: string; numPending: number; numAckPending: number; numRedelivered: number; ackFloorStreamSeq: number }
export interface ConsumerReading { numPending: number; numAckPending: number; numRedelivered: number; stuckForMs: number }

/** Tracks each durable's ack floor between /jsz samples: "stuck" = pending > 0 with an unchanged ack floor (D224). */
export class ConsumerProgress {
  private readonly last = new Map<string, { floor: number; sinceMono: number }>();

  observe(rows: readonly ConsumerRow[], nowMono: number): Map<string, ConsumerReading> {
    const out = new Map<string, ConsumerReading>();
    for (const r of rows) {
      const prev = this.last.get(r.consumer);
      const moved = prev === undefined || prev.floor !== r.ackFloorStreamSeq || r.numPending === 0;
      const since = moved ? nowMono : prev.sinceMono;
      this.last.set(r.consumer, { floor: r.ackFloorStreamSeq, sinceMono: since });
      out.set(r.consumer, { numPending: r.numPending, numAckPending: r.numAckPending, numRedelivered: r.numRedelivered, stuckForMs: r.numPending > 0 ? nowMono - since : 0 });
    }
    return out;
  }
}

/** monitor.js-consumer:<consumer>: pending ≥ 1000, or pending > 0 with the ack floor unchanged for 60 s. */
export function evalJsConsumer(o: Outcome<ConsumerReading | null>): Evaluation {
  if (!o.ok) return failed(o.error);
  if (o.value === null) return ev('down', 'CONSUMER_MISSING');
  const v = o.value;
  const metrics: Metrics = { numPending: v.numPending, numAckPending: v.numAckPending, numRedelivered: v.numRedelivered, stuckForMs: v.stuckForMs };
  if (v.numPending >= 1_000) return ev('down', 'BACKLOG', metrics);
  if (v.numPending > 0 && v.stuckForMs >= 60_000) return ev('down', 'STUCK', metrics);
  return ev('up', null, metrics);
}
```

`v2/services/monitor/src/domain/history/rollup.ts`:

```ts
import type { CheckState } from '@jeeta/contracts';

/** One row of rollups_1m (the RollupRecord of contracts §6.6(e)). */
export interface Rollup {
  seriesKey: string; minute: Date; samples: number; upCount: number; downCount: number; unknownCount: number;
  minMs: number | null; maxMs: number | null; sumMs: number | null; p95Ms: number | null;
}

interface Bucket { seriesKey: string; minuteMs: number; samples: number; up: number; down: number; unknown: number; values: number[] }
const MAX_VALUES = 1_000;
export const minuteOf = (ms: number): number => ms - (ms % 60_000);

/** Spec §9.7: raw per-second samples are never written; 1-minute aggregates of every check and hop segment are. */
export class RollupAccumulator {
  private readonly buckets = new Map<string, Bucket>();

  private bucket(seriesKey: string, atMs: number): Bucket {
    const minuteMs = minuteOf(atMs);
    const k = `${seriesKey}|${minuteMs}`;
    let b = this.buckets.get(k);
    if (!b) { b = { seriesKey, minuteMs, samples: 0, up: 0, down: 0, unknown: 0, values: [] }; this.buckets.set(k, b); }
    return b;
  }

  /** One evaluation of a check (its state and, when it has one, its latencyMs metric). */
  addState(seriesKey: string, state: CheckState, latencyMs: number | null, atMs: number): void {
    const b = this.bucket(seriesKey, atMs);
    b.samples += 1;
    if (state === 'up') b.up += 1; else if (state === 'down') b.down += 1; else b.unknown += 1;
    if (latencyMs !== null && b.values.length < MAX_VALUES) b.values.push(latencyMs);
  }

  /** One measured hop duration ("hop:<segment>" series). */
  addDuration(seriesKey: string, ms: number, atMs: number): void {
    const b = this.bucket(seriesKey, atMs);
    b.samples += 1;
    if (b.values.length < MAX_VALUES) b.values.push(ms);
  }

  /** Every bucket of a minute before `minuteMs`, removed from memory. */
  drainBefore(minuteMs: number): Rollup[] {
    const out: Rollup[] = [];
    for (const [k, b] of this.buckets) {
      if (b.minuteMs >= minuteMs) continue;
      this.buckets.delete(k);
      const v = [...b.values].sort((x, y) => x - y);
      out.push({
        seriesKey: b.seriesKey, minute: new Date(b.minuteMs), samples: b.samples, upCount: b.up, downCount: b.down, unknownCount: b.unknown,
        minMs: v[0] ?? null, maxMs: v[v.length - 1] ?? null, sumMs: v.length ? v.reduce((a, x) => a + x, 0) : null,
        p95Ms: v.length ? v[Math.min(v.length - 1, Math.ceil(0.95 * v.length) - 1)] ?? null : null,
      });
    }
    return out;
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/domain/checks/sampler-evaluators.spec.ts`   Expected: PASS, 5 tests. Then `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs test/arch` stays green (rules 1 and 2 now scan this code).

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/domain/checks/sampler-evaluators.ts services/monitor/src/domain/history/rollup.ts services/monitor/src/domain/checks/sampler-evaluators.spec.ts
git commit -m "feat(v2-monitor): sampler evaluators and the one-minute rollups"
```
