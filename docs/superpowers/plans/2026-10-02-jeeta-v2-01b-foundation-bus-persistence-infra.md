# Jeeta v2 Foundation (01b): bus, persistence, platform, infrastructure and the service template Implementation Plan (part 1 of 3)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the libraries every v2 service stands on — the `MessageBus` port and its NATS adapter, the persistence ports and their Postgres adapters with reversible-migration tools, the platform (configuration, JSON logging, three-valued health, metrics, graceful shutdown, the process watchdog) — plus the NATS and PostgreSQL infrastructure, and prove them end to end on a template service that every service plan copies.

**Architecture:** Framework-free ports (`@jeeta/bus`, `@jeeta/persistence`) with in-memory fakes that share the real runner and the same contract suites as their adapters (`@jeeta/bus-nats` over `@nats-io/*` 3.4.0, `@jeeta/persistence-pg` over Prisma 7.10.0 with `@prisma/adapter-pg`); `@jeeta/platform` is used only by composition and adapters. NATS runs with the configuration and permissions generated from the publisher table and a topology created only by a one-shot provisioning job; PostgreSQL holds one database and one role per service. The template `services/hello` (bound to the registered `agent` identity) proves a 1 Hz heartbeat, outbox → JetStream → consumer exactly once across a SIGKILL, a metadata-only dead letter and its redrive, an idempotent step-up command, three-valued health and a clean shutdown, as a process and in Docker Compose.

**Tech Stack:** Node 24.21.0, pnpm 12.8.1 (corepack), TypeScript 6.0.3 (`strict`, `module: node20`, CommonJS), zod 4.6.5, Jest 30.5.2 + @swc/jest 0.2.39, ESLint 10.11.0 + typescript-eslint 8.71.0, dependency-cruiser 18.5.0, Prisma 7.10.0 + @prisma/client 7.10.0 + @prisma/adapter-pg 7.10.0, pg 8.23.1, @nats-io/transport-node / jetstream / kv 3.4.0, @nats-io/nkeys 2.0.3, NestJS 11.2.7 (common, core, platform-express, testing), reflect-metadata 0.2.2, rxjs 7.8.2, **new pin** @prometheus-io/client 0.16.1; Docker images `postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea`, `nats:2.15.0-alpine@sha256:ac8f88a6494bffc2c2a5289a0ca61cb28a9145c11ba5677cf24265d07f46d8d4`, `node:24.21.0-bookworm-slim@sha256:0e0ff40c39bc087845bfb27465a0df4ea419520094bc35842ff83dd8cbe6f9b6`; Docker Compose v2 (proven with Docker Engine 29.4.3, Compose v5.1.3).

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §4.2 T3–T6; §5.3; §6.1; §6.3; §6.4; §9.1, §9.2; §10.1, §10.2; §11.1, §11.2; §12.1 Compose row; §13.1, §13.2 rules 1 and 5; Ek A rows `@jeeta/bus`, `@jeeta/bus-nats`, `@jeeta/persistence`, `@jeeta/persistence-pg`, `@jeeta/platform`) and
`docs/v2/contracts.md` (§1.3, §1.6; §2; §3.3, §3.4, §3.4.1, §3.5, §3.8 `startNats` / `createTestSchema`; §3.9; §5 all; §9 all; §11 Toolchain incl. §11.6 "To be proven by plan 01b")

**Depends on:** `2026-10-02-jeeta-v2-01a-foundation-workspace-libs.md` (merged to `main` before this branch is cut). Plan `2026-10-02-jeeta-v2-01c-foundation-arch-testkit-ci.md` is written in parallel and runs after this one: its CI lanes `migration` and `compose-smoke` run this plan's gates and the template's `test:smoke`.

This plan is split in three files (PLAN-RULES 18), executed in order on the same branch: **part 1** (`2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md`) holds the global sections, Contract additions, the file map and Tasks 1–6; **part 2** (`2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra-part-2.md`) Tasks 7–12; **part 3** (`2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra-part-3.md`) Tasks 13–19, ending with the verification.

## Global Constraints

- Branch `feat/v2-01b-foundation-bus-persistence-infra`, cut from `main` after plan 01a is merged; never commit on `main`. Commits are plain conventional commits with scope `v2-bus`, `v2-bus-nats`, `v2-persistence`, `v2-persistence-pg`, `v2-platform`, `v2-deploy`, `v2-hello`, `v2-test-kit` or `v2-arch`, and carry **no** AI/Claude trailer, footer or marker.
- v1 is read-only: nothing under `backend/`, `frontend/`, `desktop/`, `.github/` or `docker-compose*.yml` changes (spec §5.2). A lift is a `cp` of the v1 file followed by its replacement content; nothing of v1 is imported.
- Every command runs from `v2/` unless the step names another directory; commits run from the repository root (`cd ..` first, `cd v2` after).
- Node **24.21.0** and pnpm **12.8.1** exactly as plan 01a Task 1 Step 0 set them up. Behind a TLS-inspecting proxy only: `export NODE_EXTRA_CA_CERTS=/etc/ssl/certs/ca-certificates.crt` and `docker build --secret id=extra_ca,src=$NODE_EXTRA_CA_CERTS …` (contracts §11 e.1; `deploy/dev/stack.sh` passes it by itself).
- Every third-party version is pinned exactly in the catalog of `v2/pnpm-workspace.yaml`; every dependency is `"catalog:"` or `"workspace:*"`; never `latest`, never a caret (PLAN-RULES 14, D48). New pin of this plan: `@prometheus-io/client: 0.16.1`. Docker images only by digest.
- TypeScript `strict` + `noUncheckedIndexedAccess` for sources and tests; `pnpm typecheck`, `pnpm lint` and `pnpm arch` stay green after every task.
- Hexagonal (spec §6.1, contracts §3.9): `services/*/src/{domain,application}/**` import only their own layers, `@jeeta/kernel`, the `@jeeta/contracts` root entry and the ports `@jeeta/bus`, `@jeeta/persistence` — never NestJS, Prisma, the NATS client, `node:*`, `process.env`, `Date.now()`, `new Date()` or timers; `@nats-io/*` only in `libs/bus-nats/**` (and the contract tests that drive the server below the bus API); a service imports `@jeeta/bus-nats` only in `src/composition/**`; the generated Prisma client only in `src/adapters/outbound/persistence/**`.
- Time and identity (contracts §1.1, §1.2): ages, timeouts and timers use `monotonicMs()`; the wall clock is for display and stored timestamps; ids are UUIDv7; the tenant is `TENANT_ID` (default `01900000-0000-7000-8000-000000000001`) and every key of a tenant-owned table starts with `tenantId` (contracts §1.3).
- Every schema migration and every seed is a reversible pair (`migration.sql` + `down.sql`), idempotent both ways; a `down.sql` removes exactly what its up added, guards data statements with `to_regclass`, never touches operator data; each pair is proven up → down → up against a real PostgreSQL (spec §11.2). The database bootstrap is an `init` + `teardown` pair under the same rule.
- Secrets are files of the reading uid with mode 0400 (`/run/secrets/<name>` in containers); never an environment value, never logged, never inside a Docker build context (spec §10.2, T18, D61).
- Infrastructure missing → a test **fails, never skips** (spec §13.1). Every container a test starts carries `jeeta-v2-test=1` and the run label, publishes only on `127.0.0.1` random ports and is removed by its suite.
- The repository is public (spec §10.6): test data is synthetic (addresses under `example.com`, phone numbers `+90 500 000 00 0X`); passwords in tests are generated at run time or plainly fake; no screenshot, no customer text.
- Supervision is part of done (PLAN-RULES 7): the template publishes its heartbeat every 1 000 ms with every standard check, serves `/health/live` and `/health/ready`, and reports a failure per outbound port (Task 16).
- NATS (spec §6.3): no service creates or edits topology; KV is read by direct get only (never `watch()` or `keys()`); a service connects with `inboxPrefix: '_INBOX.<service>'` and unlimited reconnects.

## Review Focus

1. **An event or a redrive applied twice** — a SIGKILL between the commit and the ack, a JetStream redelivery, a redrive after success: `services/hello/test/hello.e2e.contract.spec.ts` "exactly once across a SIGKILL between the commit and the ack" (Task 16), `tests/libs-contract/test/persistence.cases.ts` "claims an event once" on the fake (Task 6) and on PostgreSQL (Task 8), `bus.contract.spec.ts` `REDRIVEN` then `ALREADY_PROCESSED` (Task 9).
2. **A command whose reply was lost executed twice, or a reused key answered with another request's result** — `libs/bus-nats/src/clients.spec.ts` (one envelope id and key across three attempts, Task 10), the `replayed-command` / `idempotency-mismatch` cases of `persistence.cases.ts` (Tasks 6, 8), the same-key replay and the stale step-up refusal in `hello.e2e.contract.spec.ts` (Task 16).
3. **A poison, foreign or deterministic-failure event that loops or leaks its payload into the dead-letter queue** — `libs/bus/src/process-delivery.spec.ts` (`SCHEMA_INVALID`, `UNKNOWN_TYPE`, `TENANT_MISMATCH`, `PERMANENT`, `MAX_DELIVER`; records parse with `DlqRecordSchema`, no payload; Task 4), the DLQ cases of `bus.contract.spec.ts` (Task 9), `TEMPLATE_HOLD` dead-lettered and redriven in `hello.e2e.contract.spec.ts` (Task 16).
4. **A dead or stuck service reported healthy, or a healthy one killed for a dependency that is down** — `libs/platform/src/health.spec.ts` and `nest.spec.ts` (`TIMEOUT`, `STALE_SAMPLE`, `unknown` never failing readiness, 503 with the same body; Task 11), `lifecycle.spec.ts` + `watchdog.contract.spec.ts` (blocked loop SIGKILLed, stuck client vs. a really absent server, shutdown deadline; Task 3), `bus-connection.contract.spec.ts` (start without NATS, reconnect; Task 9), readiness following the database in `hello.e2e.contract.spec.ts` (Task 16).
5. **A credential or permission broader than the publisher table** — a stream message read by a service without a redrivable consumer on it, a KV key read or written by a user the table does not name, topology created by a service, a secret readable by another uid: `tests/libs-contract/test/nats-permissions.contract.spec.ts` (Task 1), `compose-wiring.contract.spec.ts` (Task 2), `libs/platform/src/config.spec.ts` (0400 rule, Task 11), `services/hello/test/compose.smoke.spec.ts` (Task 17).

## Contract additions

Each entry is in the form it takes in `docs/v2/contracts.md`; none renames or removes anything there.

**B1 — §3.3 `@jeeta/bus`: the shared runner steps.** Append to the `v2/libs/bus/src/index.ts — complete public API` block:

```ts
/** The error code a failed handler leaves in DlqRecord.detailCode: the class's code, COMMON_VALIDATION_FAILED for a
 *  zod error, else null. */
export declare function eventErrorCode(err: unknown): string | null;
export type DeliveryOutcome =
  | { kind: 'ack'; skipped: boolean }
  | { kind: 'nak'; delayMs: number; detailCode: string | null }
  | { kind: 'dead-letter'; record: DlqRecord };
export interface ProcessDeliveryInput {
  body: Uint8Array | string; meta: DeliveryMeta; service: ServiceName; tenantId: string; handler: EventHandler;
  scheduler: Scheduler; wallNowIso: () => string; classify?: (err: unknown) => FailureClass;
  onWorking?: () => void;                                     // NATS: msg.working(), every WORKING_EVERY_MS
  wrap?: <T>(event: EventEnvelope<EventType>, fn: () => Promise<T>) => Promise<T>;
}
/** Steps 3–6 of the pull-consumer runner, written once and used by createNatsBus, InMemoryBus and both redrive
 *  responders, so they cannot drift. */
export declare function processDelivery(input: ProcessDeliveryInput): Promise<DeliveryOutcome>;
/** The monitor--dlq variant: an unparsable record is acked and dropped (a dead letter is never dead-lettered); a
 *  thrown handler naks with NAK_DELAYS_MS. */
export declare function processDeadLetterDelivery(input: { body: Uint8Array | string; meta: DeliveryMeta; handler: DeadLetterHandler }):
  Promise<{ kind: 'ack'; dropped: boolean } | { kind: 'nak'; delayMs: number }>;
```

**B2 — §3.3 `MessageBus`: the monitor's dead-letter consumer.** `monitor--dlq` (§5.3) carries `DlqRecord`s, not event envelopes, so `consume()` cannot serve it. Add to the block:

```ts
/** The monitor's dead-letter handler: resolve = ack, throw = nak with NAK_DELAYS_MS. */
export type DeadLetterHandler = (record: DlqRecord, meta: DeliveryMeta) => Promise<void>;
// in interface MessageBus (and InMemoryBus):
  /** The monitor's durable `monitor--dlq` (§5.3): records parsed with DlqRecordSchema. consume('monitor--dlq', handler)
   *  throws synchronously and names this method. */
  consumeDeadLetters(handler: DeadLetterHandler, opts?: { gate?: () => boolean }): Promise<ConsumerSubscription>;
```

**B3 — §3.4 `@jeeta/persistence`.** Add to the `v2/libs/persistence/src/index.ts` block:

```ts
/** The AuditEntry.detail rule (spec §10.1), applied by InMemoryAuditLog and PgAuditLog: only strings, numbers,
 *  booleans and null; no string longer than 120 characters; no '@'. Throws a TypeError naming the key, never the value. */
export declare function assertAuditDetail(detail: AuditEntry['detail']): void;
/** Registers an undo on an in-memory transaction (a no-op for any other handle): a service's in-memory fake of its own
 *  port calls it on every write so that InMemoryUnitOfWork's rollback removes it too. */
export declare function onRollback(tx: TxHandle, undo: () => void): void;
// InMemoryExclusiveLock gains a constructor: the timeoutMs abort runs on the given scheduler (default: none, no abort)
export declare class InMemoryExclusiveLock implements ExclusiveLock { constructor(deps?: { scheduler?: Scheduler }) }
```

**B4 — §5.5 Key-value buckets: how they are created.** Replace the first sentence of §5.5 with: "Created by the provisioner with `Kvm.create` (history 1, file storage, one replica, `allow_direct: true`, `max_value_size` 64 KiB, no `max_age`: keys never expire), then the KV stream is updated with `deny_delete: true`. `deny_purge` is not set: nats-server 2.15.0 refuses it on a KV stream (`roll-ups require the purge permission`), and the event streams' `max_age` of 72 h does not apply to KV." (The sentence it replaces says "`STREAM_SETTINGS` except `allowDirect`", which would give KV the event streams' 72 h `max_age` against its own "no TTL".)

**B5 — §3.3 `@jeeta/bus-nats`: public key of a seed.** Add `export declare function nkeyPublicKey(seed: Uint8Array): string; // throws on a seed that is not a user seed` — used by `deploy/nats/keygen.ts` (operator tooling never imports `@nats-io/*`).

**B6 — §9.2 / §3.8: the Prisma client and a test schema.** Add to §9.2 after the `DB_POOL_MAX` sentence: "Every service's `src/adapters/outbound/persistence/prisma-client.ts` exports `createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient`, passing `{ schema }` as the second argument of `new PrismaPg(…)`. Prisma 7.10.0 qualifies **model** queries with the adapter's schema (default `public`); the `search_path` of `TestSchema.runtimeUrl` reaches raw queries only, so a test binds its client with `createPrismaClient(schema.runtimeUrl, { max: 5, schema: schema.schema })`. Production passes no schema." (D82 assumed the `search_path` was enough.)

**B7 — §3.3 `BusCommandClient`:** `constructor(bus: MessageBus, deps: { tenantId: string; ids: IdGenerator; clock: Clock; sleeper: Sleeper; random?: () => number })` — `random` (default `Math.random`) draws the ±20 % jitter, so a test can fix the schedule.

**B8 — §9.3 file conventions and §3.9 single import sites: two private workspace packages.** Add the rows:

| What | Path (relative to `v2/`) | Naming |
|---|---|---|
| Library contract suites (infrastructure) | `tests/libs-contract/**` (`@jeeta/libs-contract-tests`, private; its shared-tables Prisma client in `src/generated/`, never committed) | `*.contract.spec.ts` (contract lane), `*.memory.spec.ts` (unit lane) — `@jeeta/test-kit` depends on `@jeeta/bus-nats` and `@jeeta/persistence-pg`, so their suites cannot live in those packages without a cycle |
| NATS deploy tools | `deploy/nats/**` (`@jeeta/nats-deploy`, private) | `keygen.ts`, `render-config.ts`, `provision.ts`, `permissions.ts`, generated `permissions.json`, `Dockerfile` (image `jeeta-v2-nats-provision`) |

and in §3.9's single-import-site table, row `@nats-io/*`: "`libs/bus-nats/**` only (and nowhere in a service); **the contract tests under `tests/libs-contract/test/**` that drive the server below the bus API**; a service imports `@jeeta/bus-nats` only in `src/composition/**`". `pnpm-workspace.yaml` gains the package globs `tests/*` and `deploy/nats`; `tools/check-catalog.cjs` scans both.

**P1 — §3.5 `MetricsRegistry`:** `constructor(service: ServiceName, opts?: { processMetrics?: boolean })` — default true (process metrics on); tests pass `false`.

**P2 — §3.5 dependency line, §11.2 (a) npm table, §11.6 "Pinning": `@prometheus-io/client` 0.16.1 instead of `prom-client`.** Add the row

| Package | Version | Used by | npm dist-tag trap on 2026-10-02 |
|---|---|---|---|
| @prometheus-io/client | **0.16.1** | `@jeeta/platform` (`MetricsRegistry`) | `prom-client` 15.1.3 (v1's version) is deprecated: "prom-client has been replaced by @prometheus-io/client"; same API, published 2026-08-27, engines `^22 \|\| ^24 \|\| >=26` |

and in §3.5 read "`@prometheus-io/client` (pinned by plan 01b)" for "`prom-client` (pinned by plan 01b)".

**P3 — §3.5 `createSystemdNotifier`:** `export declare function createSystemdNotifier(env?: NodeJS.ProcessEnv): SystemdNotifier | null;` — `env` (default `process.env`) is read for `NOTIFY_SOCKET` / `WATCHDOG_USEC` and is the environment `systemd-notify` runs with.

**P4 — §3.5 `ProcessWatchdog`:** add to its duties: "While `shutdown.shuttingDown` is true, duties 2 and 3 are suspended: the shutdown phases stop the loops on purpose, so they are neither rebuilt nor judged; duty 1 (the main loop) stays."

**H1 — §6 / §9: the service template `services/hello` (development and tests only).** Add a note after §9.5: "The template of plan 01b is `services/hello` (`@jeeta/hello`). The registries are closed, so it binds the registered **`agent`** identity: consumer `agent--conversation` (it handles `conversation.contact-erased` and skips the other subjects), event `agent.erasure-completed`, commands `v2.agent.cmd.delete-knowledge-doc` (archives a greeting) and `v2.agent.cmd.dlq-redrive`, checks `agent.db`, `agent.bus`, `agent.outbox`, `agent.clock-step`, the agent's nkey. Its own values: database and role `v2_hello` (`deploy/postgres/{init,teardown}/010-hello.sql`), tables `greetings` and `erasure_holds`, HTTP port **4199** (not in `TCP_PORTS`, never probed), uid **10199**, env `HelloEnvSchema` = `BaseEnvSchema` + `DatabaseEnvSchema` + `HTTP_PORT` (default 4199) + `HELLO_TEST_ACK_DELAY_MS` (0–20 000, default 0: holds a handled event between commit and ack so a test can SIGKILL in that window), template `deploy/env/hello.env.example`, compose overlay `deploy/compose/compose.template.yaml` (services `hello`, `hello-migrate`), dead-letter detail code `TEMPLATE_HOLD`. It never runs beside the real agent and is never deployed to the production machine."

**D1 — §9.5 / §9.2: compose variables and the bootstrap.** Add to §9.5: "`compose.yaml` reads host paths from `JEETA_ETC` (default `/etc/jeeta`: secrets `${JEETA_ETC}/secrets/<svc>/<name>`, `${JEETA_ETC}/secrets/postgres/password` for `POSTGRES_PASSWORD_FILE` (uid 70, 0400), `${JEETA_ETC}/nats/nats.conf`, the provisioner seed `${JEETA_ETC}/nats/provisioner.nk` (uid 10200, 0400)), the network name from `JEETA_NETWORK` (default `jeeta-v2`), host ports from `JEETA_PG_PORT` (5440), `JEETA_NATS_PORT` (4222), `JEETA_NATS_MONITOR_PORT` (8222) and `JEETA_<SVC>_PORT` (default the service's §9.1 port), images: an application service and its migrate step keep the literal placeholder `ghcr.io/<owner>/jeeta-v2-<svc>[-migrate]@sha256:<digest>`, which plan 10's `images.yaml` (on the machine) and plan 09's compose override (in its end-to-end harness) replace; only `nats-provision` (`${JEETA_IMAGE_NATS_PROVISION:?…}`) and the development-only template overlay (`${JEETA_IMAGE_HELLO:?…}`, `${JEETA_IMAGE_HELLO_MIGRATE:?…}`) read a required variable `JEETA_IMAGE_<NAME>` (a digest in production; `deploy/dev/stack.sh` sets every one it does not build to a dummy value and starts only `hello`), the env files from `JEETA_ENV_DIR` (default `../env`, i.e. `env_file: ${JEETA_ENV_DIR:-../env}/<svc>.env`); `postgres` mounts `deploy/postgres` read-only at `/bootstrap`, and its healthcheck is `pg_isready -h 127.0.0.1 -U postgres -d postgres` — over the socket `pg_isready` already answers while the image's init server (which has no TCP listener) runs, before the real server restarts, so a dependent step could connect into the restart." (The same command is the test kit's `startPostgres` health check.) Add to §9.2: "The bootstrap runs `psql -U postgres -d postgres -v ON_ERROR_STOP=1` inside the `postgres` container with the password given on standard input (`\set v2_<svc>_password <password>` then `\i /bootstrap/init/010-<svc>.sql`), never on a command line. No `v2_<svc>_shadow` database exists on the machine: a shadow database is created only where authoring or parity commands run." (§11 b.7's `hello_svc` role and shadow database are the spike's names; §9.2's `v2_<svc>` wins.)

**D2 — §9.3 row "NATS config / provisioning": the CLIs.** `node dist/keygen.js --dir <dir>` (one 0400 seed `<user>.nk` per `NATS_USER_NAMES` entry, existing seeds kept, `public-keys.json` written); `node dist/render-config.js --keys <public-keys.json> --out <nats.conf>`, `--permissions <file>` (write), `--check-permissions <file>` (exit 1 when stale); `node dist/provision.js` with `NATS_URL` and `NATS_NKEY_SEED_FILE`.

**D3 — §3.4 `migrateUp`:** "rejects at once with `no Prisma CLI at <serviceDir>/node_modules/.bin/prisma: …` when the service has no Prisma CLI; `serviceDir` is resolved against the working directory." `createTestSchema` (§3.8) runs it by default (plan 01a's refusal is removed).

**D4 — §9.2 / §11 b.7: the bootstrap's down.** Add to §9.2 after the bootstrap sentence: "The down of the pair is `deploy/postgres/teardown/010-<svc>.sql` (psql with `ON_ERROR_STOP=1`; it uses `\gset`, `\if`, `\connect`). It removes only what init added — an **empty** `v2_<svc>` and its role: while the database holds any relation other than `_prisma_migrations` it raises `teardown refused: database v2_<svc> still holds tables; …` (psql exit 3) and drops nothing. The service's migrations are reverted first (`jeeta-migrate-down --all`), so a teardown never deletes operator or runtime data."

**B9 — §3.3 `NatsBusOptions.onClosed`:** read "Called when the client reaches `closed`, **or when the first connect is refused for good** (with `waitOnFirstConnect` the client retries an absent server forever; `connect()` rejects only on a permanent refusal such as `Authorization Violation`, a seed the server does not know). Default: log at error and `process.exit(1)` (spec §6.4)." And for `ConsumerSubscription.pending()`: "null only when the bus is down — also answered before the runner's first fetch (a closed gate)".

---

## File map

| File | Responsibility |
|---|---|
| `v2/pnpm-workspace.yaml`, `v2/tools/check-catalog.cjs` | workspace globs `tests/*`, `deploy/nats`; catalog pin `@prometheus-io/client` (Tasks 1, 11, 13) |
| `v2/tsconfig.json`, `v2/tsconfig.build.json` | project references of every new package (Tasks 1, 3, 4, 6, 7, 13, 14, 15) |
| `v2/package.json` | root scripts `test:smoke` (Task 17) and `arch` over `libs services tools` (Task 18) |
| `v2/.gitignore`, `v2/.dockerignore` | generated clients of `tests/*`, the development stack state and env files (Tasks 7, 13, 17) |
| `v2/.dependency-cruiser.cjs` | `LIB_EXTERNAL` rows of the new libraries, scoped `npm()`, `core-allowed-imports` + `domain-not-to-application` (Task 18) |
| `v2/libs/bus-nats/src/topology.ts` | nkeys, `renderNatsConfig`, `provisionNats` (Task 1) |
| `v2/libs/bus-nats/src/bus.ts` | `createNatsBus`: connection rules, request/reply, the pull-consumer runner, dead letters, redrive, KV, core subjects (Task 9) |
| `v2/libs/bus-nats/src/heartbeat-publisher.ts` | 1 Hz heartbeat on a fixed monotonic grid (Task 9) |
| `v2/libs/bus-nats/src/command-client.ts`, `outbox-relay.ts`, `breakglass.ts` | same-key command retries, the outbox relay, `jeeta stop-all` (Task 10) |
| `v2/libs/bus-nats/src/index.ts`, `package.json`, `tsconfig*.json`, `jest.config.cjs` | package of the NATS adapter (Tasks 1, 9, 10) |
| `v2/libs/bus/src/message-bus.ts` | the `MessageBus` / `CommandBus` ports and their types (Task 4) |
| `v2/libs/bus/src/delivery.ts`, `process-delivery.ts` | nak schedule, event-error classes, the shared runner steps (Task 4) |
| `v2/libs/bus/src/in-memory-bus.ts` | `InMemoryBus` / `InMemoryBusNetwork` (Task 5) |
| `v2/libs/bus/test/fixtures.ts` | valid envelopes for the bus specs (Task 4) |
| `v2/libs/persistence/src/{tx,retention,ports,fakes,index}.ts` | persistence ports, retention constants, the in-memory fakes (Task 6) |
| `v2/libs/persistence-pg/src/prisma-like.ts` | the structural Prisma shape, the transaction handle, unique-violation detection (Task 7) |
| `v2/libs/persistence-pg/src/migrations/{migrations,roundtrip}.ts`, `src/cli/{env-url,migrate-down,roundtrip}.ts` | migrate up, the down runner, catalog snapshots, the round trip, the two CLIs (Task 7) |
| `v2/libs/persistence-pg/src/{unit-of-work,outbox-store,jobs,exclusive-lock,liveness}.ts` | the Postgres adapters, the job runner, `pgPing`, `probeFreshPg` (Task 8) |
| `v2/libs/platform/src/{logger,lifecycle}.ts` | JSON logger and context; graceful shutdown, watchdog, tickers, systemd notifier (Task 3) |
| `v2/libs/platform/src/{config,health,metrics,nest}.ts` | env and secret files; health registry and standard checks; metrics; `/health/*`, `/metrics`, `bootstrapService` (Task 11) |
| `v2/libs/test-kit/src/{nats,postgres,index}.ts`, `test/postgres.contract.spec.ts` | `startNats()`; `createTestSchema` migrating; re-exports of the fakes (Tasks 1, 7, 10) |
| `v2/tests/libs-contract/**` | the library contract suites and the shared-tables Prisma project (Tasks 1–3, 6–12) |
| `v2/deploy/postgres/{init,teardown}/010-<svc>.sql` (7 pairs) | one database and one role per service, reversible (Task 12) |
| `v2/deploy/nats/**` | `keygen`, `render-config`, `provision`, generated `permissions.json`, the `nats-provision` image (Task 13) |
| `v2/services/hello/{package.json,tsconfig*.json,jest*.cjs,prisma.config.ts}` | the template package (Tasks 14, 17) |
| `v2/services/hello/prisma/**` | schema and the two reversible migration pairs (Task 14) |
| `v2/services/hello/src/domain/**`, `src/application/**` | the greeting entity, the two use cases, the repository port (Task 15) |
| `v2/services/hello/src/adapters/**` | Postgres adapter and Prisma client (Task 15); bus consumer and command handler (Task 16) |
| `v2/services/hello/src/composition/**` | config, wiring in the §3.5 order, Nest module, `main.ts` (Task 16) |
| `v2/services/hello/test/**` | fake, repository port suite, migration gates, end-to-end proof, compose smoke (Tasks 14–17) |
| `v2/services/hello/Dockerfile` | images `runtime` and `migrate` (Task 17) |
| `v2/deploy/compose/compose.yaml`, `compose.template.yaml` | infrastructure compose file and the template overlay (Task 17) |
| `v2/deploy/env/hello.env.example`, `v2/deploy/dev/stack.sh` | env template; the development stack (Task 17) |

---

### Task 1: NATS topology tools and the permission contract test (the unproven NATS items first)

Contracts §5 intro and §11.6 list what no earlier work proved and every later plan relies on: the inbox prefix `_INBOX.<service>`, `sync_interval: always`, reading one stream message by sequence for a redrive (`$JS.API.STREAM.MSG.GET.<stream>`) without any `$JS.API.INFO` / `STREAM.INFO` grant, the KV grants (direct get, per-key put, compare-and-set) for least-privilege users, the `MAX_DELIVERIES` advisory for the monitor, the breakglass user and an nkey provisioner with `$JS.API.>`. This task builds the two `@jeeta/bus-nats` tools that produce the server side — `renderNatsConfig` (nats.conf from `buildNatsUsers(rpcRoutes())`, contracts §5.1, §5.7) and `provisionNats` (streams, consumers and KV buckets from `STREAMS`, `CONSUMERS`, `KV_BUCKETS`, D21) — plus `startNats()` of `@jeeta/test-kit` (contracts §3.8), and proves every item against a real NATS 2.15.0 with a contract test that drives the server **below** the bus API, so that a refusal is what is proven.

Design decisions this task fixes (recorded in Contract additions B4, B5): `provisionNats` creates each KV bucket through `Kvm.create` (history 1, file storage, direct get, `max_value_size` 64 KiB) and then sets only `deny_delete` on its stream: nats-server 2.15.0 refuses `deny_purge` on a KV stream ("roll-ups require the purge permission"), and KV keys never expire (no `max_age`, unlike the event streams). `nkeyPublicKey(seed)` lets the operator tooling of Task 13 derive public keys from seeds. The private workspace package `v2/tests/libs-contract` holds every infrastructure contract suite of this plan's libraries: `@jeeta/test-kit` depends on `@jeeta/bus-nats` and `@jeeta/persistence-pg`, so those libraries' own packages cannot depend on the test kit without a dependency cycle (Contract addition B8).

**Files:**
- Modify: `v2/pnpm-workspace.yaml` (workspace package glob `tests/*`)
- Modify: `v2/tools/check-catalog.cjs` (scan `tests/*`)
- Modify: `v2/tsconfig.json`, `v2/tsconfig.build.json` (project references)
- Create: `v2/libs/bus-nats/{package.json,tsconfig.json,tsconfig.build.json,jest.config.cjs}`
- Create: `v2/libs/bus-nats/src/topology.ts`, `v2/libs/bus-nats/src/index.ts`
- Test: `v2/libs/bus-nats/src/topology.spec.ts`
- Modify: `v2/libs/test-kit/package.json`, `tsconfig.json`, `tsconfig.build.json`, `src/nats.ts`, `src/index.ts`
- Create: `v2/tests/libs-contract/{package.json,tsconfig.json,jest.contract.config.cjs}`
- Test: `v2/tests/libs-contract/test/nats-permissions.contract.spec.ts`

**Interfaces:**
- Consumes: plan 01a — `v2/libs/contracts/src/topology.ts`: `STREAMS`, `STREAM_SETTINGS`, `CONSUMERS`, `CONSUMER_SETTINGS`, `KV_BUCKETS`, `KV_MAX_VALUE_BYTES`, `buildNatsUsers(routes): NatsUserDef[]`; `v2/libs/contracts/src/rpc/registry.ts`: `rpcRoutes()`; `v2/libs/contracts/src/naming.ts`: `NATS_USER_NAMES`, `inboxPrefix(name)`, types `NatsUserName`, `ServiceName`.
- Consumes: plan 01a — `v2/libs/test-kit/src/nats.ts`: `startNatsServer(opts: { config: string }): Promise<NatsServerContainer>`; `v2/libs/test-kit/src/docker.ts`: `requireDocker()`, `removeTestContainers()`.
- Produces: `@jeeta/bus-nats`: `interface BusLogger { debug; info; warn; error(msg: string, fields?: Record<string, unknown>): void }`, `interface NatsPrincipalKey { principal: ServiceName | 'breakglass' | 'provisioner'; publicNkey: string }`, `generateNkeyPair(): { seed: Uint8Array; publicKey: string }`, `nkeyPublicKey(seed: Uint8Array): string`, `renderNatsConfig(opts: { serverName: string; principals: ReadonlyArray<NatsPrincipalKey>; jetstream: { maxMemoryStore: string; maxFileStore: string } }): string`, `provisionNats(opts: { servers: string; nkeySeed: Uint8Array; logger: BusLogger }): Promise<void>`.
- Produces: `@jeeta/test-kit`: `interface NatsContainer { url: string; monitorUrl: string; seeds: Readonly<Record<NatsUserName, Uint8Array>>; reload(): Promise<void>; stop(): Promise<void> }`, `startNats(opts?: { provision?: boolean }): Promise<NatsContainer>` (contracts §3.8).
- Produces: `v2/tests/libs-contract` (`@jeeta/libs-contract-tests`, private): the contract lane of this plan's libraries (`pnpm --filter @jeeta/libs-contract-tests test:contract`).

- [ ] **Step 1: Cut the branch and check the toolchain**

From the repository root, with `main` carrying plan 01a:

Run (from the repository root): `git switch main && git pull --ff-only && git switch -c feat/v2-01b-foundation-bus-persistence-infra && cd v2 && node --version && pnpm --version`

Expected: `Switched to a new branch 'feat/v2-01b-foundation-bus-persistence-infra'`, then `v24.21.0` and `12.8.1` (plan 01a Task 1 Step 0 set them up; behind a TLS-inspecting proxy also `export NODE_EXTRA_CA_CERTS=/etc/ssl/certs/ca-certificates.crt`, contracts §11 e.1). Every later command runs from `v2/` unless a step says otherwise.

- [ ] **Step 2: Register the new workspace directories**

In `v2/pnpm-workspace.yaml`, replace

```yaml
  - tools/*

# `pnpm add`
```

with

```yaml
  - tools/*
  - tests/*

# `pnpm add`
```

In `v2/tools/check-catalog.cjs`, replace

```js
const dirs = ['.', ...['libs', 'services', 'tools'].flatMap((d) =>
```

with

```js
const dirs = ['.', ...['libs', 'services', 'tools', 'tests'].flatMap((d) =>
```

In `v2/tsconfig.json`, replace

```json
    { "path": "tools/browser-smoke" }
  ]
```

with

```json
    { "path": "tools/browser-smoke" },
    { "path": "libs/bus-nats" },
    { "path": "tests/libs-contract" }
  ]
```

In `v2/tsconfig.build.json`, replace

```json
    { "path": "tools/contracts-extract/tsconfig.build.json" }
  ]
```

with

```json
    { "path": "tools/contracts-extract/tsconfig.build.json" },
    { "path": "libs/bus-nats/tsconfig.build.json" }
  ]
```

- [ ] **Step 3: Write the failing unit test of the renderer (with the package scaffold it runs in)**

`v2/libs/bus-nats/package.json`:

```json
{
  "name": "@jeeta/bus-nats",
  "version": "0.0.0",
  "private": true,
  "main": "./dist/index.js",
  "types": "./dist/index.d.ts",
  "exports": {
    ".": {
      "@jeeta/source": "./src/index.ts",
      "types": "./dist/index.d.ts",
      "default": "./dist/index.js"
    }
  },
  "files": [
    "dist"
  ],
  "scripts": {
    "test": "jest --config jest.config.cjs"
  },
  "dependencies": {
    "@jeeta/contracts": "workspace:*",
    "@nats-io/jetstream": "catalog:",
    "@nats-io/kv": "catalog:",
    "@nats-io/nkeys": "catalog:",
    "@nats-io/transport-node": "catalog:"
  }
}
```

`v2/libs/bus-nats/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/bus-nats.tsbuildinfo",
    "types": ["node", "jest"]
  },
  "include": ["src/**/*.ts", "test/**/*.ts"],
  "references": [
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" }
  ]
}
```

`v2/libs/bus-nats/tsconfig.build.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "rootDir": "src",
    "outDir": "dist",
    "tsBuildInfoFile": "dist/.tsbuildinfo",
    "types": ["node"]
  },
  "include": ["src/**/*.ts"],
  "exclude": ["src/**/*.spec.ts"],
  "references": [
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" }
  ]
}
```

`v2/libs/bus-nats/jest.config.cjs`:

```js
/** Unit layer of @jeeta/bus-nats (no server). The NATS contract suites live in tests/libs-contract. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'bus-nats',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts'],
};
```

`v2/libs/bus-nats/src/topology.spec.ts`:

```ts
import { NATS_USER_NAMES } from '@jeeta/contracts';
import { generateNkeyPair, nkeyPublicKey, renderNatsConfig } from './topology';

describe('nats.conf rendering (contracts §5.1, §5.7)', () => {
  const principals = NATS_USER_NAMES.map((principal) => ({ principal, publicNkey: generateNkeyPair().publicKey }));
  it('renders the server block and one nkey user per principal with the generated allow-lists', () => {
    const conf = renderNatsConfig({ serverName: 'jeeta-v2', principals, jetstream: { maxMemoryStore: '64MB', maxFileStore: '5GB' } });
    expect(conf).toContain('jetstream { store_dir: /data, max_memory_store: 64MB, max_file_store: 5GB, sync_interval: always }');
    expect(conf).toContain('max_payload: 1MB');
    for (const p of principals) expect(conf).toContain(`{ nkey: ${p.publicNkey}, permissions: {`);
    expect(conf).toContain('"v2.conversation.cmd.global-stop"');
    expect(conf).not.toMatch(/\bpassword:/);                       // nkey users only (D22), no password user
    expect(conf.match(/allow_responses: true/g)).toHaveLength(6);     // the six responders; gateway, breakglass, provisioner: false
  });
  it('refuses a missing principal or a key that is not a user nkey', () => {
    expect(() => renderNatsConfig({ serverName: 'x', principals: principals.slice(1), jetstream: { maxMemoryStore: '1MB', maxFileStore: '1GB' } })).toThrow('no public nkey for auth');
    expect(() => renderNatsConfig({ serverName: 'x', principals: [...principals.slice(1), { principal: 'auth', publicNkey: 'SUAX' }], jetstream: { maxMemoryStore: '1MB', maxFileStore: '1GB' } })).toThrow('no valid user nkey');
  });
  it('generates user seeds and public keys', () => {
    const kp = generateNkeyPair();
    expect(new TextDecoder().decode(kp.seed)).toMatch(/^SU[A-Z2-7]+$/);
    expect(kp.publicKey).toMatch(/^U[A-Z2-7]{55}$/);
    expect(nkeyPublicKey(kp.seed)).toBe(kp.publicKey);
    expect(() => nkeyPublicKey(new TextEncoder().encode('SUAX'))).toThrow();
  });
});
```

Run: `pnpm install && pnpm --filter @jeeta/bus-nats test`

Expected: FAIL with `Cannot find module './topology' from 'src/topology.spec.ts'`.

- [ ] **Step 4: Implement the renderer, the key helpers and the provisioner**

`v2/libs/bus-nats/src/topology.ts`:

```ts
// nkeys, nats.conf rendering and topology provisioning (docs/v2/contracts.md §3.3, §5.1–§5.5, §5.7; D21, D22, D78,
// D107, D109). The only place besides bus.ts that imports @nats-io/* (spec §13.2 rule 5).
import { createUser, fromSeed } from '@nats-io/nkeys';
import { connect, nanos, nkeyAuthenticator } from '@nats-io/transport-node';
import { AckPolicy, DeliverPolicy, DiscardPolicy, ReplayPolicy, RetentionPolicy, StorageType, jetstream, jetstreamManager } from '@nats-io/jetstream';
import { Kvm } from '@nats-io/kv';
import {
  CONSUMERS, CONSUMER_SETTINGS, KV_BUCKETS, KV_MAX_VALUE_BYTES, NATS_USER_NAMES, STREAMS, STREAM_SETTINGS, buildNatsUsers,
  inboxPrefix, rpcRoutes, type NatsUserDef, type NatsUserName, type ServiceName,
} from '@jeeta/contracts';

export interface BusLogger {
  debug(msg: string, fields?: Record<string, unknown>): void;
  info(msg: string, fields?: Record<string, unknown>): void;
  warn(msg: string, fields?: Record<string, unknown>): void;
  error(msg: string, fields?: Record<string, unknown>): void;
}

export interface NatsPrincipalKey { principal: ServiceName | 'breakglass' | 'provisioner'; publicNkey: string }

/** A fresh user nkey pair: the seed goes into the principal's 0400 seed file, the public key into renderNatsConfig. */
export function generateNkeyPair(): { seed: Uint8Array; publicKey: string } {
  const kp = createUser();
  return { seed: kp.getSeed(), publicKey: kp.getPublicKey() };
}

/** The public user nkey of a seed (Contract addition B5): the renderer needs only public keys, the operator holds seeds.
 *  Throws on a seed that is not a user seed. */
export function nkeyPublicKey(seed: Uint8Array): string {
  const publicKey = fromSeed(seed).getPublicKey();
  if (!publicKey.startsWith('U')) throw new Error('not a user nkey seed');
  return publicKey;
}

/** NATS_USERS: the only source of nats.conf permissions (spec §6.3). */
export const natsUsers = (): NatsUserDef[] => buildNatsUsers(rpcRoutes());

const list = (subjects: readonly string[]): string => subjects.map((s) => JSON.stringify(s)).join(', ');

/** Renders nats.conf (§5.1): listen 0.0.0.0:4222, http 0.0.0.0:8222, max_payload 1MB, JetStream with
 *  sync_interval: always, and one nkey user per principal with the allow-lists of NATS_USERS. */
export function renderNatsConfig(opts: {
  serverName: string; principals: ReadonlyArray<NatsPrincipalKey>;
  jetstream: { maxMemoryStore: string; maxFileStore: string };
}): string {
  const keys = new Map<NatsUserName, string>(opts.principals.map((p) => [p.principal, p.publicNkey]));
  const missing = NATS_USER_NAMES.filter((n) => !keys.has(n));
  if (missing.length > 0) throw new Error(`renderNatsConfig: no public nkey for ${missing.join(', ')}`);
  for (const [name, key] of keys) if (!/^U[A-Z2-7]{55}$/.test(key)) throw new Error(`renderNatsConfig: ${name} has no valid user nkey`);
  const users = natsUsers().map((u) => [
    `    # ${u.user}`,
    `    { nkey: ${keys.get(u.user) ?? ''}, permissions: {`,
    `        publish:   { allow: [ ${list(u.publish)} ] }`,
    `        subscribe: { allow: [ ${list(u.subscribe)} ] }`,
    `        allow_responses: ${u.allowResponses}`,
    '      } }',
  ].join('\n'));
  return [
    '# v2/deploy/nats/nats.conf — rendered by v2/deploy/nats/render-config.ts; never edited by hand',
    `server_name: ${opts.serverName}`,
    'listen: 0.0.0.0:4222',
    'http: 0.0.0.0:8222',
    'max_payload: 1MB',
    `jetstream { store_dir: /data, max_memory_store: ${opts.jetstream.maxMemoryStore}, max_file_store: ${opts.jetstream.maxFileStore}, sync_interval: always }`,
    'authorization {',
    '  users: [',
    users.join('\n'),
    '  ]',
    '}',
    '',
  ].join('\n');
}

/** Idempotently creates or updates STREAMS, CONSUMERS and KV_BUCKETS (§5) as the provisioner (D21, D22). */
export async function provisionNats(opts: { servers: string; nkeySeed: Uint8Array; logger: BusLogger }): Promise<void> {
  const nc = await connect({
    servers: opts.servers, name: 'provisioner', inboxPrefix: inboxPrefix('provisioner'),
    authenticator: nkeyAuthenticator(opts.nkeySeed), maxReconnectAttempts: 0, timeout: 10_000,
  });
  try {
    const jsm = await jetstreamManager(nc, { checkAPI: false });
    const exists = async (fn: () => Promise<unknown>): Promise<boolean> => fn().then(() => true, () => false);
    for (const s of STREAMS) {
      const config = {
        name: s.name, subjects: [...s.subjects], storage: StorageType.File, retention: RetentionPolicy.Limits,
        discard: DiscardPolicy.Old, num_replicas: STREAM_SETTINGS.numReplicas, max_age: nanos(STREAM_SETTINGS.maxAgeMs),
        duplicate_window: nanos(STREAM_SETTINGS.duplicateWindowMs), max_msg_size: STREAM_SETTINGS.maxMsgSize,
        max_bytes: s.maxBytes, allow_direct: STREAM_SETTINGS.allowDirect, deny_delete: STREAM_SETTINGS.denyDelete,
        deny_purge: STREAM_SETTINGS.denyPurge,
      };
      if (await exists(() => jsm.streams.info(s.name))) {
        await jsm.streams.update(s.name, config);
        opts.logger.info(`stream ${s.name}: updated`);
      } else {
        await jsm.streams.add(config);
        opts.logger.info(`stream ${s.name}: created`);
      }
    }
    for (const c of CONSUMERS) {
      const config = {
        durable_name: c.name, ack_policy: AckPolicy.Explicit,
        deliver_policy: c.deliverPolicy === 'all' ? DeliverPolicy.All : DeliverPolicy.New,
        replay_policy: ReplayPolicy.Instant, ack_wait: nanos(CONSUMER_SETTINGS.ackWaitMs),
        max_deliver: CONSUMER_SETTINGS.maxDeliver, max_ack_pending: CONSUMER_SETTINGS.maxAckPending,
        filter_subjects: [...c.filterSubjects],
      };
      if (await exists(() => jsm.consumers.info(c.stream, c.name))) {
        await jsm.consumers.update(c.stream, c.name, {
          ack_wait: config.ack_wait, max_deliver: config.max_deliver, max_ack_pending: config.max_ack_pending,
          filter_subjects: config.filter_subjects,
        });
        opts.logger.info(`consumer ${c.stream}/${c.name}: updated`);
      } else {
        await jsm.consumers.add(c.stream, config);
        opts.logger.info(`consumer ${c.stream}/${c.name}: created`);
      }
    }
    const kvm = new Kvm(jetstream(nc, { checkAPI: false }));
    for (const bucket of KV_BUCKETS) {
      await kvm.create(bucket, { history: 1, storage: StorageType.File, replicas: 1, allow_direct: true, maxValueSize: KV_MAX_VALUE_BYTES });
      // D107: deny_delete on the backing stream too. deny_purge is refused for KV streams by nats-server 2.15
      // ("roll-ups require the purge permission": a KV put is a roll-up), so it stays off there.
      const stream = `KV_${bucket}`;
      const info = await jsm.streams.info(stream);
      if (info.config.deny_delete !== true) await jsm.streams.update(stream, { ...info.config, deny_delete: true });
      opts.logger.info(`kv ${bucket}: ready`);
    }
  } finally {
    await nc.close();
  }
}
```

`v2/libs/bus-nats/src/index.ts`:

```ts
// @jeeta/bus-nats — the NATS adapter of @jeeta/bus and the NATS server config / topology tools (docs/v2/contracts.md §3.3).
// The only package that imports @nats-io/* (spec §13.2 rule 5); in a service only src/composition/** imports it.
export type { BusLogger, NatsPrincipalKey } from './topology';
export { generateNkeyPair, nkeyPublicKey, renderNatsConfig, provisionNats } from './topology';
```

Run: `pnpm --filter @jeeta/bus-nats test`

Expected: `Tests: 3 passed, 3 total`.

- [ ] **Step 5: Write the failing permission contract test**

The test package first (it is private and only ever runs tests):

`v2/tests/libs-contract/package.json`:

```json
{
  "name": "@jeeta/libs-contract-tests",
  "version": "0.0.0",
  "private": true,
  "scripts": {
    "test:contract": "jest --config jest.contract.config.cjs --runInBand"
  },
  "devDependencies": {
    "@jeeta/contracts": "workspace:*",
    "@jeeta/test-kit": "workspace:*",
    "@nats-io/jetstream": "catalog:",
    "@nats-io/kv": "catalog:",
    "@nats-io/transport-node": "catalog:"
  }
}
```

`v2/tests/libs-contract/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/libs-contract.tsbuildinfo",
    "types": ["node", "jest"]
  },
  "include": ["src/**/*.ts", "test/**/*.ts", "prisma.config.ts"],
  "references": [
    { "path": "../../libs/kernel/tsconfig.build.json" },
    { "path": "../../libs/contracts/tsconfig.build.json" },
    { "path": "../../libs/test-kit/tsconfig.build.json" }
  ]
}
```

`v2/tests/libs-contract/jest.contract.config.cjs`:

```js
/** Contract lane: real PostgreSQL 16 and NATS 2.15 in Docker. Fails (never skips) when they are missing (spec §13.1). */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'libs-contract',
  rootDir: __dirname,
  testMatch: ['<rootDir>/test/**/*.contract.spec.ts'],
  testTimeout: 180_000,
};
```

`v2/tests/libs-contract/test/nats-permissions.contract.spec.ts`:

```ts
// The NATS permission contract test of plan 01 (contracts §5.7 "each is a check in the permission contract test"):
// the server runs the config renderNatsConfig generates from the publisher table, the topology provisionNats creates,
// and every user connects with its own nkey and inbox prefix. Drives the server below the bus API on purpose: the
// refusals are what is proven (contracts §11.6 items: _INBOX.<service>, STREAM.MSG.GET, KV grants, the MAX_DELIVERIES
// advisory, breakglass, the nkey provisioner, sync_interval: always).
import { connect, nkeyAuthenticator, PermissionViolationError, RequestError, type NatsConnection } from '@nats-io/transport-node';
import { AckPolicy, jetstream, jetstreamManager } from '@nats-io/jetstream';
import { Kvm } from '@nats-io/kv';
import type { NatsUserName } from '@jeeta/contracts';
import { removeTestContainers, requireDocker, startNats, type NatsContainer } from '@jeeta/test-kit';

let nats: NatsContainer;
const conns = new Map<NatsUserName, NatsConnection>();
const errors = new Map<NatsConnection, Error[]>();
const as = async (user: NatsUserName): Promise<NatsConnection> => {
  const existing = conns.get(user);
  if (existing !== undefined) return existing;
  const nc = await connect({ servers: nats.url, name: user, inboxPrefix: `_INBOX.${user}`, authenticator: nkeyAuthenticator(nats.seeds[user]), maxReconnectAttempts: 0 });
  const list: Error[] = [];
  errors.set(nc, list);
  void (async () => { for await (const s of nc.status()) if (s.type === 'error') list.push(s.error); })();
  conns.set(user, nc);
  return nc;
};
const denied = async (p: Promise<unknown>): Promise<string> => p.then(() => 'allowed', (e: unknown) => (e instanceof Error && /Permissions Violation/.test(e.message) ? 'denied' : `failed: ${e instanceof Error ? e.message : 'unknown'}`));
const kv = async (user: NatsUserName, bucket: string) => new Kvm(jetstream(await as(user), { checkAPI: false })).open(bucket, { allow_direct: true });
const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));

beforeAll(async () => {
  await requireDocker();
  nats = await startNats();
});
afterAll(async () => {
  for (const nc of conns.values()) await nc.close().catch(() => undefined);
  await removeTestContainers();
});

describe('server settings (contracts §5.1)', () => {
  it('runs JetStream with sync_interval: always and the 1 MB payload limit', async () => {
    // /varz shows `sync_always: true` only when the config says `sync_interval: always`; without it the field is absent
    // and `sync_interval` still reads 120000000000 (the 2 min default), so only the flag proves the setting.
    const varz = (await (await fetch(`${nats.monitorUrl}/varz`)).json()) as { max_payload: number; jetstream?: { config?: { sync_always?: boolean } } };
    expect(varz.max_payload).toBe(1024 * 1024);
    expect(varz.jetstream?.config?.sync_always).toBe(true);
  });
  it('measures what sync_interval: always costs a publish (contracts §11.6): median PubAck under 100 ms', async () => {
    const js = jetstream(await as('monitor'), { checkAPI: false });
    const took: number[] = [];
    for (let i = 0; i < 50; i += 1) {
      const t0 = performance.now();
      await js.publish('v2.monitor.evt.latency-probe.v1', '{"n":1}', { msgID: `latency-${i}` });
      took.push(performance.now() - t0);
    }
    took.sort((a, b) => a - b);
    const median = took[25] ?? Number.POSITIVE_INFINITY;
    process.stdout.write(`sync_interval always: publish median ${median.toFixed(1)} ms, p95 ${(took[47] ?? 0).toFixed(1)} ms\n`);
    expect(median).toBeLessThan(100);
  });
  it('the provisioner (an nkey user with $JS.API.>) created every stream and the KV buckets', async () => {
    const jsm = await jetstreamManager(await as('provisioner'), { checkAPI: false });
    const names: string[] = [];
    for await (const s of jsm.streams.list()) names.push(s.config.name);
    expect(names.sort()).toEqual(['KV_v2-auth-jwks', 'KV_v2-control', 'V2_AGENT', 'V2_AUTH', 'V2_CONVERSATION', 'V2_DLQ', 'V2_MAIL', 'V2_MONITOR', 'V2_PHONE']);
    const control = await jsm.streams.info('KV_v2-control');
    expect([control.config.allow_direct, control.config.deny_delete, control.config.max_msg_size]).toEqual([true, true, 65536]);
  });
});

describe('requests follow the publisher table, replies the own inbox', () => {
  it('agent may ask conversation for history and receives the reply on _INBOX.agent', async () => {
    const conv = await as('conversation');
    const sub = conv.subscribe('v2.conversation.q.history', { queue: 'conversation', callback: (_e, m) => { m.respond('{"ok":true}'); } });
    await conv.flush();
    expect((await (await as('agent')).request('v2.conversation.q.history', '{}', { timeout: 2000 })).string()).toBe('{"ok":true}');
    sub.unsubscribe();
  });
  it('agent may not publish another publisher\'s command, nor subscribe to another inbox', async () => {
    expect(await denied((await as('agent')).request('v2.mail.cmd.send', '{}', { timeout: 1500 }))).toBe('denied');
    const sub = (await as('agent')).subscribe('_INBOX.mail.>');
    expect(await Promise.race([sub.closed, pause(1500).then(() => 'open')])).toBeInstanceOf(PermissionViolationError);
  });
  it('breakglass may publish global-stop and nothing else of the conversation', async () => {
    const bg = await as('breakglass');
    const stop = await bg.request('v2.conversation.cmd.global-stop', '{}', { timeout: 1500 }).then(() => 'replied', (e: unknown) => (e instanceof RequestError && e.isNoResponders() ? 'no responders (publish allowed)' : 'other'));
    expect(stop).toBe('no responders (publish allowed)');
    expect(await denied(bg.request('v2.conversation.cmd.global-resume', '{}', { timeout: 1500 }))).toBe('denied');
  });
});

describe('streams, consumers and read-by-sequence', () => {
  let seq = 0;
  it('a service publishes its own events and gets the PubAck', async () => {
    const pa = await jetstream(await as('conversation'), { checkAPI: false }).publish('v2.conversation.evt.contact-erased.v1', '{"n":1}', { msgID: 'perm-1' });
    seq = pa.seq;
    expect(pa.stream).toBe('V2_CONVERSATION');
    expect(await denied(jetstream(await as('agent'), { checkAPI: false }).publish('v2.conversation.evt.contact-erased.v1', '{}', { msgID: 'perm-2', timeout: 1500 }))).toBe('denied');
  });
  it('a redrivable consumer\'s service reads one message by sequence; the monitor and other streams are refused', async () => {
    const agent = await jetstreamManager(await as('agent'), { checkAPI: false });
    expect((await agent.streams.getMessage('V2_CONVERSATION', { seq }))?.seq).toBe(seq);
    expect(await denied(agent.streams.getMessage('V2_MAIL', { seq: 1 }))).toBe('denied');
    expect(await denied((await jetstreamManager(await as('monitor'), { checkAPI: false })).streams.getMessage('V2_CONVERSATION', { seq }))).toBe('denied');
    expect(await denied((await jetstreamManager(await as('monitor'), { checkAPI: false })).streams.getMessage('V2_DLQ', { seq: 1 }))).toBe('denied');
  });
  it('a service pulls and acks only its own durable, and creates nothing', async () => {
    const ajs = jetstream(await as('agent'), { checkAPI: false });
    const c = await ajs.consumers.get('V2_CONVERSATION', 'agent--conversation');
    const batch = await c.fetch({ max_messages: 1, expires: 3000 });
    let acked = false;
    for await (const m of batch) { m.working(); acked = await m.ackAck(); }
    expect(acked).toBe(true);
    expect(await denied(ajs.consumers.get('V2_CONVERSATION', 'mail--conversation'))).toBe('denied');
    const ajsm = await jetstreamManager(await as('agent'), { checkAPI: false });
    expect(await denied(ajsm.consumers.add('V2_CONVERSATION', { durable_name: 'rogue', ack_policy: AckPolicy.Explicit }))).toBe('denied');
    expect(await denied(ajsm.streams.info('V2_CONVERSATION'))).toBe('denied');
  });
  it('the monitor receives the MAX_DELIVERIES advisory of a consumer that never acks', async () => {
    const advisories: Array<Record<string, unknown>> = [];
    const monitor = await as('monitor');
    monitor.subscribe('$JS.EVENT.ADVISORY.CONSUMER.MAX_DELIVERIES.>', { callback: (_e, m) => { advisories.push(m.json()); } });
    await monitor.flush();
    const pa = await jetstream(await as('agent'), { checkAPI: false }).publish('v2.agent.evt.erasure-completed.v1', '{}', { msgID: 'poison-1' });
    const c = await jetstream(await as('conversation'), { checkAPI: false }).consumers.get('V2_AGENT', 'conversation--agent');
    for (let i = 0; i < 25 && advisories.length === 0; i += 1) {
      const batch = await c.fetch({ max_messages: 1, expires: 1000 });
      for await (const m of batch) m.nak();
    }
    for (let i = 0; i < 30 && advisories.length === 0; i += 1) await pause(100);
    expect(advisories[0]).toMatchObject({ stream: 'V2_AGENT', consumer: 'conversation--agent', stream_seq: pa.seq, deliveries: 20 });
  });
});

describe('KV grants per bucket and per key (contracts §5.5)', () => {
  it('only auth writes and only the gateway reads v2-auth-jwks', async () => {
    expect(await (await kv('auth', 'v2-auth-jwks')).put('jwks', '{"keys":[]}')).toBeGreaterThan(0);
    expect((await (await kv('gateway', 'v2-auth-jwks')).get('jwks'))?.string()).toBe('{"keys":[]}');
    for (const user of ['auth', 'mail', 'conversation', 'agent', 'phone', 'monitor', 'breakglass'] as const) {
      expect([user, await denied((await kv(user, 'v2-auth-jwks')).get('jwks'))]).toEqual([user, 'denied']);   // D102
    }
  });
  it('v2-control keys are written by their owners only and read by everyone', async () => {
    expect(await (await kv('conversation', 'v2-control')).put('sendsHalted', '{"halted":false}')).toBeGreaterThan(0);
    expect(await (await kv('conversation', 'v2-control')).put('aiMode', '{"mode":"OFF"}', { previousSeq: 0 })).toBeGreaterThan(0);
    await expect((await kv('conversation', 'v2-control')).put('aiMode', '{"mode":"ON"}', { previousSeq: 0 })).rejects.toThrow(/wrong last sequence/);
    expect(await denied((await kv('conversation', 'v2-control')).put('metaRiskAccepted', '{}', { timeout: 1500 }))).toBe('denied');
    expect(await (await kv('auth', 'v2-control')).put('metaRiskAccepted', '{"accepted":true}')).toBeGreaterThan(0);
    expect(await (await kv('breakglass', 'v2-control')).put('sendsHalted', '{"halted":true}')).toBeGreaterThan(0);
    expect(await denied((await kv('breakglass', 'v2-control')).put('aiMode', '{}', { timeout: 1500 }))).toBe('denied');
    for (const reader of ['agent', 'monitor', 'phone', 'mail', 'gateway', 'breakglass'] as const) {
      expect((await (await kv(reader, 'v2-control')).get('sendsHalted'))?.string()).toBe('{"halted":true}');
    }
  });
});

describe('core subjects', () => {
  it('a service publishes only its own heartbeat and only the monitor subscribes to all of them', async () => {
    const agent = await as('agent');
    agent.publish('v2.sys.hb.mail', '{}');
    await agent.flush();
    await pause(300);
    expect(errors.get(agent)?.some((e) => e instanceof PermissionViolationError && e.subject === 'v2.sys.hb.mail')).toBe(true);
    const sub = agent.subscribe('v2.sys.hb.>');
    expect(await Promise.race([sub.closed, pause(1500).then(() => 'open')])).toBeInstanceOf(PermissionViolationError);
    const seen: string[] = [];
    (await as('monitor')).subscribe('v2.sys.hb.>', { callback: (_e, m) => { seen.push(m.subject); } });
    await (await as('monitor')).flush();
    agent.publish('v2.sys.hb.agent', '{}');
    await agent.flush();
    await pause(300);
    expect(seen).toEqual(['v2.sys.hb.agent']);
  });
});
```

The test kit gains its dependency on `@jeeta/bus-nats` now; `startNats` does not exist yet:

In `v2/libs/test-kit/package.json`, replace

```json
  "dependencies": {
    "@jeeta/contracts": "workspace:*",
```

with

```json
  "dependencies": {
    "@jeeta/bus-nats": "workspace:*",
    "@jeeta/contracts": "workspace:*",
```

In `v2/libs/test-kit/tsconfig.json`, replace

```json
  "references": [{ "path": "../kernel/tsconfig.build.json" }, { "path": "../contracts/tsconfig.build.json" }]
```

with

```json
  "references": [
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" },
    { "path": "../bus-nats/tsconfig.build.json" }
  ]
```

In `v2/libs/test-kit/tsconfig.build.json`, replace

```json
  "references": [{ "path": "../kernel/tsconfig.build.json" }, { "path": "../contracts/tsconfig.build.json" }]
```

with

```json
  "references": [
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" },
    { "path": "../bus-nats/tsconfig.build.json" }
  ]
```

Run: `pnpm install && pnpm --filter @jeeta/libs-contract-tests test:contract`

Expected: FAIL in `beforeAll` with `TypeError: (0 , _testkit.startNats) is not a function` (every test of the file reports it).

- [ ] **Step 6: Implement `startNats()` in the test kit**

In `v2/libs/test-kit/src/nats.ts`, replace

```ts
// A NATS JetStream server for contract tests, with a caller-supplied nats.conf (contracts §11 b.11, b.13).
// startNats() of contracts §3.8 (rendered nkey config + provisioned topology) is built on this by plan 01b, which
// owns renderNatsConfig and provisionNats (@jeeta/bus-nats: the only package that imports @nats-io/*).
import { chmodSync, mkdtempSync, writeFileSync } from 'node:fs';
```

with

```ts
// A NATS JetStream server for contract tests, with a caller-supplied nats.conf (contracts §11 b.11, b.13), and
// startNats() of contracts §3.8: the production config rendered from the publisher table with a fresh nkey per
// principal, and the topology provisioned as the provisioner (@jeeta/bus-nats owns both; it is the only package that
// imports @nats-io/*).
import { chmodSync, mkdtempSync, writeFileSync } from 'node:fs';
import { NATS_USER_NAMES, type NatsUserName } from '@jeeta/contracts';
import { generateNkeyPair, provisionNats, renderNatsConfig } from '@jeeta/bus-nats';
```

In `v2/libs/test-kit/src/nats.ts`, replace

```ts
  'jetstream { store_dir: /data, max_memory_store: 64MB, max_file_store: 256MB }',
  '',
].join('\n');
```

with

```ts
  'jetstream { store_dir: /data, max_memory_store: 64MB, max_file_store: 256MB }',
  '',
].join('\n');

export interface NatsContainer {
  url: string;
  monitorUrl: string;
  /** One nkey seed per principal; the server config holds their public keys (renderNatsConfig). */
  seeds: Readonly<Record<NatsUserName, Uint8Array>>;
  /** docker kill -s HUP (the same rendered config). */
  reload(): Promise<void>;
  stop(): Promise<void>;
}

const quiet = { debug: () => undefined, info: () => undefined, warn: () => undefined, error: () => undefined };

/** TEST_IMAGES.nats with the production config rendered by renderNatsConfig (every NATS user, generated permissions)
 *  and — unless provision: false — STREAMS, CONSUMERS and KV_BUCKETS created by provisionNats as the provisioner. */
export async function startNats(opts: { provision?: boolean } = {}): Promise<NatsContainer> {
  const pairs = Object.fromEntries(NATS_USER_NAMES.map((n) => [n, generateNkeyPair()])) as Record<NatsUserName, { seed: Uint8Array; publicKey: string }>;
  const config = renderNatsConfig({
    serverName: 'jeeta-v2-test',
    principals: NATS_USER_NAMES.map((principal) => ({ principal, publicNkey: pairs[principal].publicKey })),
    // the production limits (contracts §5.1): the streams reserve 3.1 GiB of max_file_store, so a smaller limit refuses them
    jetstream: { maxMemoryStore: '64MB', maxFileStore: '5GB' },
  });
  const server = await startNatsServer({ config });
  if (opts.provision !== false) await provisionNats({ servers: server.url, nkeySeed: pairs.provisioner.seed, logger: quiet });
  return {
    url: server.url,
    monitorUrl: server.monitorUrl,
    seeds: Object.fromEntries(NATS_USER_NAMES.map((n) => [n, pairs[n].seed])) as Record<NatsUserName, Uint8Array>,
    reload: () => server.reload(),
    stop: () => server.stop(),
  };
}
```

In `v2/libs/test-kit/src/index.ts`, replace

```ts
export type { NatsServerContainer } from './nats';
export { startNatsServer, OPEN_TEST_NATS_CONFIG } from './nats';
```

with

```ts
export type { NatsServerContainer, NatsContainer } from './nats';
export { startNatsServer, startNats, OPEN_TEST_NATS_CONFIG } from './nats';
```

Run: `pnpm --filter @jeeta/libs-contract-tests test:contract`

Expected: `Tests: 13 passed, 13 total` (about 20 s; the first run pulls `nats:2.15.0-alpine` by digest) and one line `sync_interval always: publish median <n> ms, p95 <n> ms` (about 9 ms on an NVMe disk against 0.3 ms without the setting — the price of an acknowledged event surviving a power cut; the outbox relay publishes a batch row by row, so it moves about 100 events/s, far above this system's load). The test proves, user by user: `_INBOX.<service>` replies; publish allow/deny per the publisher table; `STREAM.MSG.GET` granted only on a stream the user has a redrivable consumer on and refused to the monitor (also on `V2_DLQ`, D105); `STREAM.INFO` and `CONSUMER.CREATE` refused; KV direct get of `v2-auth-jwks` for the gateway only — every other user, `breakglass` included, is refused (D102) — per-key put and compare-and-set (a stale `previousSeq` is refused with `wrong last sequence`); the `MAX_DELIVERIES` advisory reaching the monitor with `stream`, `consumer`, `stream_seq`, `deliveries: 20`; breakglass may publish `global-stop` and is refused `global-resume`; the provisioner is an nkey user with `$JS.API.>`; `max_payload` 1 MiB and `sync_always: true` on the server (`/varz`).

Run: `pnpm check:catalog && pnpm build && pnpm typecheck && pnpm lint && pnpm arch && docker ps -aq --filter label=jeeta-v2-test=1`

Expected: `catalog check OK (…)`; `tsc -b` twice and `eslint .` silent; `✔ no dependency violations found (…)`; no container id (the suite removed its containers).

- [ ] **Step 7: Commit**

```bash
cd ..
git add v2/pnpm-workspace.yaml v2/pnpm-lock.yaml v2/tools/check-catalog.cjs v2/tsconfig.json v2/tsconfig.build.json v2/libs/bus-nats v2/libs/test-kit v2/tests/libs-contract
git commit -m "feat(v2-bus-nats): render nats.conf from the publisher table, provision the topology, prove the permissions"
cd v2
```

---

### Task 2: Compose wiring proof with stock images (secrets as uid-owned 0400 files, one-shot gating, restart, init)

Contracts §11.6 "Compose" and "Secret owned by uid 1000 with mode 0400": the spike ran only `docker run`, so nothing proved that the §9.5 template (D232) behaves as written — `depends_on: service_completed_successfully` behind healthchecks, compose file secrets bind-mounted with the host file's owner and mode (readable by the service's uid, refused to every other uid), `POSTGRES_PASSWORD_FILE` from such a file, `read_only: true` with a `/tmp` tmpfs, `init: true`, `restart: unless-stopped` after a crash, `stop_grace_period` with SIGTERM delivered through the init process, and the `json-file` 5 × 20 MB log limit (spec §9.7). This task proves all of it with stock images (`node:24.21.0-bookworm-slim` and `postgres:16.15-alpine`, both by digest) before any v2 image exists, so a Docker that behaves differently stops the plan here rather than in Task 17.

It builds no product code: the test is the proof. It also records the one fact the spec states differently — with `init: true` the service is **not** PID 1 (tini, shown as `docker-init`, is PID 1 and the node process is its child, PID 7 on Docker Engine 29.4.3 — the test asserts only "not 1", the exact number is the runtime's); spec §6.4 says "node PID 1". The template keeps `init: true` (contracts §9.5, D232): SIGTERM still reaches node (proven below) and tini reaps zombies. Recorded under spec problems.

**Files:**
- Test: `v2/tests/libs-contract/test/compose-wiring.contract.spec.ts`

**Interfaces:**
- Consumes: plan 01a — `v2/libs/test-kit/src/docker.ts`: `TEST_IMAGES`, `TEST_LABEL`, `RUN_LABEL`, `labelArgs()`, `docker(args, opts?)`, `requireDocker()`.
- Produces: Proof only: the compose behaviours Tasks 13 and 17 rely on (no exported API).

- [ ] **Step 1: Write the proof**

`v2/tests/libs-contract/test/compose-wiring.contract.spec.ts`:

```ts
// The compose features the §9.5 template relies on, proven with stock images before any service image exists
// (contracts §11.6 "Compose" and "Secret owned by uid 1000 with mode 0400"; D232): one-shot steps gated by
// service_completed_successfully behind healthchecks, a secret file owned by the reading uid with mode 0400 (and
// refused to every other uid), POSTGRES_PASSWORD_FILE from such a file, a read-only root with a /tmp tmpfs, `init`
// (tini as PID 1 forwarding SIGTERM), `restart: unless-stopped` after a crash, and the json-file 5 × 20 MB limit.
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { RUN_LABEL, TEST_IMAGES, TEST_LABEL, docker, labelArgs, requireDocker } from '@jeeta/test-kit';

const NODE_IMAGE = 'node:24.21.0-bookworm-slim@sha256:0e0ff40c39bc087845bfb27465a0df4ea419520094bc35842ff83dd8cbe6f9b6';
const PROJECT = `jeeta-v2-wiring-${process.pid}`;
const DIR = mkdtempSync(path.join(tmpdir(), 'jeeta-v2-wiring-'));
const until = async (what: string, cond: () => Promise<boolean>, ms: number): Promise<void> => {
  const end = Date.now() + ms;
  while (!(await cond())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 500));
  }
};
const [labelKey, labelValue] = TEST_LABEL.split('=') as [string, string];
const [runKey, runValue] = RUN_LABEL.split('=') as [string, string];
const labels = `    labels: { ${labelKey}: "${labelValue}", ${runKey}: "${runValue}" }\n`;
const SERVER = "const fs=require('fs');const s=fs.statSync('/run/secrets/token');console.log(JSON.stringify({uid:process.getuid(),pid:process.pid,mode:(s.mode&0o777).toString(8),owner:s.uid,token:fs.readFileSync('/run/secrets/token','utf8')}));let rootfs='writable';try{fs.writeFileSync('/probe','x')}catch(e){rootfs=e.code}fs.writeFileSync('/tmp/ok','x');console.log(JSON.stringify({rootfs}));require('http').createServer((q,r)=>r.end('ok')).listen(4199,'0.0.0.0');process.on('SIGTERM',()=>{console.log('SIGTERM');process.exit(0)})";
const COMPOSE = [
  `name: ${PROJECT}`,
  'secrets:',
  `  token: { file: "${DIR}/secrets/token" }`,
  `  pg_password: { file: "${DIR}/secrets/pg_password" }`,
  'services:',
  '  postgres:',
  `    image: ${TEST_IMAGES.postgres}`,
  '    environment: { POSTGRES_PASSWORD_FILE: /run/secrets/pg_password }',
  '    secrets: [pg_password]',
  '    healthcheck: { test: ["CMD", "pg_isready", "-h", "127.0.0.1", "-U", "postgres", "-d", "postgres"], interval: 1s, timeout: 3s, retries: 60 }',
  labels,
  '  step:',
  `    image: ${NODE_IMAGE}`,
  '    user: "10199:10199"',
  '    read_only: true',
  '    restart: "no"',
  `    command: ["node", "-e", "console.log('step read', require('fs').readFileSync('/run/secrets/token','utf8').length, 'bytes')"]`,
  '    secrets: [token]',
  '    depends_on: { postgres: { condition: service_healthy } }',
  labels,
  '  server:',
  `    image: ${NODE_IMAGE}`,
  '    user: "10199:10199"',
  '    read_only: true',
  '    init: true',
  '    restart: unless-stopped',
  '    stop_grace_period: 25s',
  '    tmpfs: ["/tmp:size=64m,mode=1777"]',
  `    command: ["node", "-e", ${JSON.stringify(SERVER)}]`,
  '    secrets: [token]',
  '    logging: { driver: json-file, options: { max-size: 20m, max-file: "5" } }',
  `    healthcheck: { test: ["CMD", "node", "-e", "fetch('http://127.0.0.1:4199/').then(r=>process.exit(r.ok?0:1),()=>process.exit(1))"], interval: 1s, timeout: 3s, retries: 3, start_period: 10s }`,
  '    depends_on: { step: { condition: service_completed_successfully } }',
  labels,
  '  stranger:',
  `    image: ${NODE_IMAGE}`,
  '    user: "10140:10140"',
  '    restart: "no"',
  `    command: ["node", "-e", "try{require('fs').readFileSync('/run/secrets/token');console.log('READ')}catch(e){console.log(e.code)}"]`,
  '    secrets: [token]',
  labels,
].join('\n');
const compose = (...args: string[]): Promise<string> => docker(['compose', '-p', PROJECT, '-f', path.join(DIR, 'compose.yaml'), ...args], { timeoutMs: 600_000 });
const inspect = (service: string, format: string): Promise<string> => docker(['inspect', '-f', format, `${PROJECT}-${service}-1`]);
const logs = (service: string): Promise<string> => docker(['logs', `${PROJECT}-${service}-1`]);

beforeAll(async () => {
  await requireDocker();
  mkdirSync(path.join(DIR, 'secrets'));
  writeFileSync(path.join(DIR, 'secrets', 'token'), 'not-a-real-secret-0123456789');
  writeFileSync(path.join(DIR, 'secrets', 'pg_password'), 'not-a-real-password-0123456789');
  writeFileSync(path.join(DIR, 'compose.yaml'), COMPOSE);
  // a root container hands each file to the uid that reads it, mode 0400 (what deploy/dev/stack.sh does)
  await docker(['run', '--rm', ...labelArgs(), '-v', `${DIR}/secrets:/s`, '--entrypoint', 'sh', TEST_IMAGES.postgres, '-c',
    'chown 10199:10199 /s/token && chmod 0400 /s/token && chown 70:70 /s/pg_password && chmod 0400 /s/pg_password']);
  await compose('up', '-d', 'postgres', 'step', 'server');
  await until('server healthy', async () => (await inspect('server', '{{.State.Health.Status}}').catch(() => '')) === 'healthy', 180_000);
});
afterAll(async () => {
  await compose('down', '-v', '--remove-orphans');
  // the secrets now belong to other uids: a root container removes them
  await docker(['run', '--rm', ...labelArgs(), '-v', `${DIR}:/d`, '--entrypoint', 'sh', TEST_IMAGES.postgres, '-c', 'rm -rf /d/secrets']);
});

it('runs the one-shot step after postgres is healthy and the server after the step exited 0', async () => {
  expect(await inspect('step', '{{.State.Status}} {{.State.ExitCode}}')).toBe('exited 0');
  expect(await logs('step')).toBe('step read 28 bytes');
  const started = async (s: string): Promise<number> => Date.parse(await inspect(s, '{{.State.StartedAt}}'));
  const stepFinished = Date.parse(await inspect('step', '{{.State.FinishedAt}}'));
  expect(await started('server')).toBeGreaterThanOrEqual(stepFinished);
  expect(await inspect('postgres', '{{.State.Health.Status}}')).toBe('healthy');   // POSTGRES_PASSWORD_FILE read as uid 70
});

it('the server reads its 0400 secret as its own uid, on a read-only root, behind tini, with the log limit', async () => {
  const [first, second] = (await logs('server')).split('\n').map((l) => JSON.parse(l) as Record<string, unknown>);
  expect(first).toEqual({ uid: 10199, pid: expect.any(Number) as unknown, mode: '400', owner: 10199, token: 'not-a-real-secret-0123456789' });
  expect(first?.['pid']).not.toBe(1);                                          // tini (init: true) is PID 1, node its child
  expect(second).toEqual({ rootfs: 'EROFS' });
  expect(await docker(['exec', `${PROJECT}-server-1`, 'cat', '/proc/1/comm'])).toBe('docker-init');
  expect(await inspect('server', '{{.HostConfig.LogConfig.Type}} {{index .HostConfig.LogConfig.Config "max-size"}} {{index .HostConfig.LogConfig.Config "max-file"}}')).toBe('json-file 20m 5');
});

it('another uid cannot read the secret', async () => {
  await compose('up', '--no-deps', 'stranger');
  expect(await logs('stranger')).toBe('EACCES');
});

it('restart: unless-stopped brings a crashed process back; docker stop delivers SIGTERM through tini and the exit is 0', async () => {
  await docker(['exec', `${PROJECT}-server-1`, 'sh', '-c', 'kill -9 $(cat /proc/1/task/1/children)']);
  await until('the restart', async () => (await inspect('server', '{{.RestartCount}}')) === '1', 30_000);
  await until('healthy again', async () => (await inspect('server', '{{.State.Health.Status}}')) === 'healthy', 60_000);
  await docker(['stop', `${PROJECT}-server-1`], { timeoutMs: 60_000 });
  expect(await inspect('server', '{{.State.ExitCode}}')).toBe('0');
  expect((await logs('server')).split('\n')).toContain('SIGTERM');
});
```

A root container hands each secret file to the uid that reads it (`chown`, mode 0400): the same move `deploy/dev/stack.sh` makes in Task 17, and the one an operator makes on the production host for `/etc/jeeta/secrets/<svc>/<name>` (contracts §9.5). The file is never readable by the test process afterwards, so the clean-up also runs in a root container.

- [ ] **Step 2: Run it**

Run: `pnpm --filter @jeeta/libs-contract-tests test:contract test/compose-wiring.contract.spec.ts`

Expected: `Tests: 4 passed, 4 total` (about 30 s; the first run pulls the node image). There is no failing run first: this task changes no code, the assertions are the platform facts. If one fails on your Docker (Docker Engine 29.4.3 and Compose v5.1.3 were used), stop and record which: contracts §9.5 cannot be implemented as written there.

Run: `docker ps -aq --filter label=jeeta-v2-test=1 && pnpm typecheck && pnpm lint`

Expected: no container id; `tsc -b` and `eslint .` silent.

- [ ] **Step 3: Commit**

```bash
cd ..
git add v2/tests/libs-contract/test/compose-wiring.contract.spec.ts
git commit -m "test(v2-deploy): prove the compose features the service template relies on"
cd v2
```

---

### Task 3: `@jeeta/platform` logger and lifecycle — graceful shutdown with its deadline, the process watchdog, tickers, the systemd notifier

Spec §6.4 "Kapanış" (stop intake → drain → close inside the service's budget; at the budget log what is in flight, write the journal, exit 1) and "Süreç bekçisi" (a main loop silent for 10 s ends the process; a worker loop with work but no progress for 3 × its cadence is rebuilt, and ends the process when it stalls again; **a dependency that is down is not an exit reason** — after 120 s disconnected a *fresh* connection is tried, every 60 s, and only when the fresh one connects is the long-lived client declared stuck), contracts §3.5 and D72, D80. Contracts §11.6 lists the deadline path and the watchdog as unproven; this task proves the deadline on a real timer, the fresh-connection rule and the loop rule on the fake clock, and the main-loop rule on a real process whose event loop is blocked (the worker thread SIGKILLs it).

The logger comes first because every lifecycle message goes through it. Lift: v1 `backend/src/common/logging/json-logger.ts` lines 80-135 (one JSON object per line, never throws into its caller, BigInt-safe) and `request-context.ts` lines 18-33 (AsyncLocalStorage). v2 changes the shape enough that the file is rewritten after the copy: plain `Logger` instead of Nest's `ConsoleLogger` subclass, always JSON to stdout, the fixed `service` / `version` fields, and the bus context (`correlationId`, `causationId`, `tenantId`, `actor`) instead of a bare request id. The shutdown handler follows the spike's `main.ts`: own SIGTERM/SIGINT handling and exit 0 after a clean close — never `app.enableShutdownHooks()`, which re-raises the signal and exits 143 (contracts §11 e.30). The watchdog's worker writes its last words with `fs.writeSync(2, …)`: a worker's `process.stderr` is relayed through the main thread, which is the stuck one (found while proving this task). `createSystemdNotifier(env)` runs `systemd-notify` with the environment it was created with (Contract addition P3), which is also what makes it testable.

**Files:**
- Copy: `backend/src/common/logging/json-logger.ts` → `v2/libs/platform/src/logger.ts` (then replace its content, Step 2)
- Create: `v2/libs/platform/{package.json,tsconfig.json,tsconfig.build.json,jest.config.cjs}`, `v2/libs/platform/src/lifecycle.ts`, `v2/libs/platform/src/index.ts`
- Test: `v2/libs/platform/src/logger.spec.ts`, `v2/libs/platform/src/lifecycle.spec.ts`, `v2/tests/libs-contract/test/watchdog.contract.spec.ts`
- Modify: `v2/tsconfig.json`, `v2/tsconfig.build.json`, `v2/tests/libs-contract/{package.json,tsconfig.json}`

**Interfaces:**
- Consumes: plan 01a — `@jeeta/kernel`: `Clock { wallNow(); wallNowIso(); monotonicMs() }`, `Scheduler { setTimeout(fn, ms): TimerHandle }`, `TimerHandle { cancel() }`, `FakeClock` (`advance(ms)`, `sleep(ms)`, `stepWall(ms)`), `SystemClock`, `RealScheduler`.
- Consumes: plan 01a — `@jeeta/contracts` (`v2/libs/contracts/src/process-rules.ts`): `SHUTDOWN_BUDGET_MS`, `WATCHDOG_MAIN_LOOP_STALL_MS` (10 000), `WATCHDOG_LOOP_STALL_FACTOR` (3), `WATCHDOG_FRESH_PROBE_AFTER_MS` (120 000), `WATCHDOG_FRESH_PROBE_EVERY_MS` (60 000), `WATCHDOG_FRESH_PROBE_TIMEOUT_MS`; types `Actor`, `ServiceName`.
- Produces: `@jeeta/platform` (contracts §3.5): `type LogLevel`, `interface Logger { debug; info; warn; error(msg, fields?); child(fields): Logger }`, `interface ContextValues { correlationId; causationId; tenantId; actor; requestId? }`, `createLogger(opts: { service: ServiceName; version: string; level: LogLevel; sink?: (line: string) => void }): Logger`, `runWithContext<T>(ctx, fn: () => T): T`, `currentContext(): ContextValues | undefined`.
- Produces: `type ShutdownPhase = 'stop-intake' | 'drain' | 'close'`, `interface ShutdownStep { name; phase; run(): Promise<void>; inFlight?(): string[]; onDeadline?(): Promise<void> }`, `class GracefulShutdown { constructor(o: { service; logger; budgetMs?; exit?: (code: number) => never }); register(step); install(); shutdown(reason: string, exitCode?: 0 | 1): Promise<void>; get shuttingDown(): boolean }`.
- Produces: `class ProcessWatchdog { constructor(opts: { logger; clock; scheduler; shutdown; mainLoopStallMs?; freshProbeAfterMs?; freshProbeEveryMs?; freshProbeTimeoutMs?; onBeat? }); start(); stop(); registerLoop(loop: { name; cadenceMs; lastProgressMs(): number; hasPendingWork(): boolean; rebuild(): Promise<void> }); registerDependency(dep: { name: 'nats' | 'postgres'; connected(): boolean; probeFresh(timeoutMs): Promise<boolean> }); lastBeatAgeMs(): number }`.
- Produces: `startTicker(opts: { name; intervalMs; run(signal): Promise<void>; scheduler; clock; logger; runImmediately? }): Ticker` with `Ticker { stop(); lastRunAt(); lastOkAt(); overruns(); lastProgressMs() }`; `createSystemdNotifier(env?: NodeJS.ProcessEnv): SystemdNotifier | null` with `SystemdNotifier { ready(); watchdog(); stopping() }`.

- [ ] **Step 1: Write the failing tests (with the package scaffold)**

`v2/libs/platform/package.json`:

```json
{
  "name": "@jeeta/platform",
  "version": "0.0.0",
  "private": true,
  "main": "./dist/index.js",
  "types": "./dist/index.d.ts",
  "exports": {
    ".": {
      "@jeeta/source": "./src/index.ts",
      "types": "./dist/index.d.ts",
      "default": "./dist/index.js"
    }
  },
  "files": [
    "dist"
  ],
  "scripts": {
    "test": "jest --config jest.config.cjs"
  },
  "dependencies": {
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*"
  }
}
```

`v2/libs/platform/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/platform.tsbuildinfo",
    "types": ["node", "jest"],
    "experimentalDecorators": true,
    "emitDecoratorMetadata": true
  },
  "include": ["src/**/*.ts", "test/**/*.ts"],
  "references": [{ "path": "../kernel/tsconfig.build.json" }, { "path": "../contracts/tsconfig.build.json" }]
}
```

`v2/libs/platform/tsconfig.build.json`:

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
  "references": [{ "path": "../kernel/tsconfig.build.json" }, { "path": "../contracts/tsconfig.build.json" }]
}
```

`v2/libs/platform/jest.config.cjs`:

```js
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'platform',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts'],
};
```

`v2/libs/platform/src/logger.spec.ts`:

```ts
import { createLogger, currentContext, runWithContext } from './logger';

describe('createLogger', () => {
  it('writes one JSON object per line with service, version and the async context', async () => {
    const lines: string[] = [];
    const log = createLogger({ service: 'mail', version: '1.2.3', level: 'info', sink: (l) => lines.push(l) });
    log.debug('hidden');
    await runWithContext({ correlationId: 'c-1', causationId: 'e-1', tenantId: 't-1', actor: { kind: 'service', id: 'mail' } }, async () => {
      await Promise.resolve();
      expect(currentContext()?.correlationId).toBe('c-1');
      log.child({ mailboxId: 'm-1' }).error('send failed', { err: new Error('boom'), n: 10n });
    });
    expect(lines).toHaveLength(1);
    const line = JSON.parse(lines[0] ?? '{}') as Record<string, unknown>;
    expect(line).toMatchObject({ level: 'error', service: 'mail', version: '1.2.3', msg: 'send failed', correlationId: 'c-1', causationId: 'e-1', mailboxId: 'm-1', n: '10', err: { name: 'Error', message: 'boom' } });
  });
});
```

`v2/libs/platform/src/lifecycle.spec.ts`:

```ts
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { FakeClock } from '@jeeta/kernel';
import { GracefulShutdown, ProcessWatchdog, createSystemdNotifier, startTicker } from './lifecycle';
import { createLogger } from './logger';

const lines: string[] = [];
const logger = createLogger({ service: 'agent', version: 't', level: 'debug', sink: (l) => lines.push(l) });
class Exit extends Error { constructor(readonly code: number) { super(`exit ${code}`); } }

describe('GracefulShutdown (spec §6.4 "Kapanış")', () => {
  it('runs stop-intake, drain and close in that order and exits 0', async () => {
    const order: string[] = [];
    const codes: number[] = [];
    const s = new GracefulShutdown({ service: 'agent', logger, budgetMs: 2000, exit: (c) => { codes.push(c); return undefined as never; } });
    s.register({ name: 'db', phase: 'close', run: () => { order.push('close'); return Promise.resolve(); } });
    s.register({ name: 'relay', phase: 'drain', run: () => { order.push('drain'); return Promise.resolve(); } });
    s.register({ name: 'bus', phase: 'stop-intake', run: () => { order.push('stop-intake'); return Promise.resolve(); } });
    await s.shutdown('SIGTERM');
    expect(order).toEqual(['stop-intake', 'drain', 'close']);
    expect(codes).toEqual([0]);
    expect(s.shuttingDown).toBe(true);
  });

  it('at the budget logs what is in flight, runs onDeadline and exits 1', async () => {
    const codes: number[] = [];
    const s = new GracefulShutdown({ service: 'agent', logger, budgetMs: 100, exit: (c) => { codes.push(c); return undefined as never; } });
    const wrote: string[] = [];
    s.register({ name: 'phone-flow', phase: 'drain', run: () => new Promise(() => undefined), inFlight: () => ['intent 0192 at TAP_INTENDED'], onDeadline: () => { wrote.push('journal'); return Promise.resolve(); } });
    void s.shutdown('SIGTERM');
    await new Promise((r) => setTimeout(r, 300));
    expect(codes).toEqual([1]);
    expect(wrote).toEqual(['journal']);
    expect(lines.some((l) => l.includes('shutdown budget exceeded') && l.includes('phone-flow: intent 0192 at TAP_INTENDED'))).toBe(true);
  });

  it('a second request exits 1 at once', async () => {
    const codes: number[] = [];
    const s = new GracefulShutdown({ service: 'agent', logger, budgetMs: 5000, exit: (c) => { codes.push(c); throw new Exit(c); } });
    s.register({ name: 'slow', phase: 'drain', run: () => new Promise((r) => setTimeout(r, 200)) });
    const first = s.shutdown('SIGTERM').catch(() => undefined);
    await expect(s.shutdown('SIGTERM')).rejects.toThrow('exit 1');
    await first;
    expect(codes[0]).toBe(1);
  });
});

describe('ProcessWatchdog (spec §6.4 "Süreç bekçisi", D72)', () => {
  const make = (clock: FakeClock, calls: string[]) => {
    const shutdown = { shutdown: (reason: string, code?: 0 | 1) => { calls.push(`${reason}:${code ?? 0}`); return Promise.resolve(); } } as unknown as GracefulShutdown;
    return new ProcessWatchdog({ logger, clock, scheduler: clock, shutdown });
  };

  it('a dependency that is really down is waited for; a stuck client (fresh connection works) ends the process', async () => {
    const clock = new FakeClock();
    const calls: string[] = [];
    const w = make(clock, calls);
    let fresh = false;
    const probes: number[] = [];
    w.registerDependency({ name: 'nats', connected: () => false, probeFresh: () => { probes.push(clock.monotonicMs()); return Promise.resolve(fresh); } });
    w.start();
    await clock.advance(119_000);
    expect(probes).toEqual([]);                            // nothing before 120 s
    await clock.advance(2_000);
    expect(probes).toHaveLength(1);
    expect(calls).toEqual([]);                             // the server is down: wait
    await clock.advance(30_000);
    expect(probes).toHaveLength(1);                        // repeated every 60 s only
    fresh = true;
    await clock.advance(31_000);
    expect(probes).toHaveLength(2);
    expect(calls).toEqual(['stuck nats client:1']);
    w.stop();
  });

  it('rebuilds a stalled loop that has work, and ends the process when it stalls again without progress', async () => {
    const clock = new FakeClock();
    const calls: string[] = [];
    const w = make(clock, calls);
    let rebuilds = 0;
    w.registerLoop({ name: 'outbox-relay', cadenceMs: 1000, lastProgressMs: () => 0, hasPendingWork: () => true, rebuild: () => { rebuilds += 1; return Promise.resolve(); } });
    w.registerLoop({ name: 'idle', cadenceMs: 1000, lastProgressMs: () => 0, hasPendingWork: () => false, rebuild: () => Promise.reject(new Error('never')) });
    w.start();
    await clock.advance(4_000);
    expect(rebuilds).toBe(1);
    await clock.advance(1_000);
    expect(calls).toEqual(['stalled loop outbox-relay:1']);
    w.stop();
  });
});

describe('ProcessWatchdog during shutdown', () => {
  it('leaves the loops alone once shutdown has begun (a relay stopped by the drain phase is not rebuilt)', async () => {
    const clock = new FakeClock();
    const exits: number[] = [];
    const shutdown = new GracefulShutdown({ service: 'agent', logger, budgetMs: 60_000, exit: (c) => { exits.push(c); return undefined as never; } });
    shutdown.register({ name: 'slow-drain', phase: 'drain', run: () => clock.sleep(10_000) });
    const w = new ProcessWatchdog({ logger, clock, scheduler: clock, shutdown });
    let rebuilds = 0;
    w.registerLoop({ name: 'outbox-relay', cadenceMs: 1000, lastProgressMs: () => 0, hasPendingWork: () => true, rebuild: () => { rebuilds += 1; return Promise.resolve(); } });
    w.start();
    const done = shutdown.shutdown('SIGTERM');
    await clock.advance(10_000);
    await done;
    w.stop();
    expect([rebuilds, exits]).toEqual([0, [0]]);
  });
});

describe('startTicker', () => {
  it('runs on the monotonic grid, counts an overrun and stops', async () => {
    const clock = new FakeClock();
    const runs: number[] = [];
    const t = startTicker({ name: 'agent.reconcile', intervalMs: 1000, scheduler: clock, clock, logger, runImmediately: true,
      run: async () => { runs.push(clock.monotonicMs()); if (runs.length === 2) await clock.sleep(1500); } });
    await clock.advance(0);
    await clock.advance(1000);
    await clock.advance(1500);
    await clock.advance(1000);
    expect(runs).toEqual([0, 1000, 2500, 3500]);
    expect(t.overruns()).toBe(1);
    await t.stop();
    expect(t.lastOkAt()).not.toBeNull();
  });
});

describe('createSystemdNotifier (spec §12.1 WatchdogSec, D80)', () => {
  it('is null without NOTIFY_SOCKET; runs systemd-notify --pid=<pid> <state>, WATCHDOG=1 at most once per WATCHDOG_USEC / 2', async () => {
    expect(createSystemdNotifier({})).toBeNull();
    const dir = mkdtempSync(path.join(tmpdir(), 'jeeta-notify-'));
    const calls = path.join(dir, 'calls');
    writeFileSync(path.join(dir, 'systemd-notify'), `#!/bin/sh\necho "$@" >> ${calls}\n`, { mode: 0o755 });
    const notifier = createSystemdNotifier({ NOTIFY_SOCKET: '/run/systemd/notify', WATCHDOG_USEC: '20000000', PATH: `${dir}:${process.env['PATH'] ?? ''}` });
    notifier?.ready();
    notifier?.watchdog();
    notifier?.watchdog();                                     // inside 10 s of the first: not sent
    notifier?.stopping();
    const read = (): string[] => { try { return readFileSync(calls, 'utf8').trim().split('\n').sort(); } catch { return []; } };
    for (let i = 0; i < 60 && read().length < 3; i += 1) await new Promise((r) => setTimeout(r, 50));
    await new Promise((r) => setTimeout(r, 300));
    expect(read()).toEqual([`--pid=${process.pid} READY=1`, `--pid=${process.pid} STOPPING=1`, `--pid=${process.pid} WATCHDOG=1`]);
  });
});
```

In `v2/tsconfig.json`, replace

```json
    { "path": "tests/libs-contract" }
  ]
```

with

```json
    { "path": "tests/libs-contract" },
    { "path": "libs/platform" }
  ]
```

In `v2/tsconfig.build.json`, replace

```json
    { "path": "libs/bus-nats/tsconfig.build.json" }
  ]
```

with

```json
    { "path": "libs/bus-nats/tsconfig.build.json" },
    { "path": "libs/platform/tsconfig.build.json" }
  ]
```

(The decorator options in the two tsconfig files serve the Nest edge of Task 11; they are inert until then.)

Run: `pnpm install && pnpm --filter @jeeta/platform test`

Expected: FAIL: `Cannot find module './lifecycle' from 'src/lifecycle.spec.ts'` and `Cannot find module './logger' from 'src/logger.spec.ts'`.

- [ ] **Step 2: Implement the logger (copy of the v1 file, content replaced) and the lifecycle**

Run: `cp ../backend/src/common/logging/json-logger.ts libs/platform/src/logger.ts`

Expected: no output. Then replace the whole content of the copy with the file below (v1 keeps its own copy; the header comment names what was kept and what changed).

`v2/libs/platform/src/logger.ts`:

```ts
// JSON logger and the async context (docs/v2/contracts.md §3.5). Lifted from v1
// backend/src/common/logging/json-logger.ts:80-135 (one JSON object per line, a logger that never
// throws, BigInt-safe) and request-context.ts:18-33 (AsyncLocalStorage), changed: every line to stdout, a plain Logger instead of Nest's
// ConsoleLogger subclass, always JSON (no pretty mode), the fixed `service` and `version` fields, and the bus context
// (correlationId, causationId, tenantId, actor) instead of a bare requestId.
import { AsyncLocalStorage } from 'node:async_hooks';
import type { Actor, ServiceName } from '@jeeta/contracts';

export type LogLevel = 'debug' | 'info' | 'warn' | 'error';
export interface Logger {
  debug(msg: string, fields?: Record<string, unknown>): void;
  info(msg: string, fields?: Record<string, unknown>): void;
  warn(msg: string, fields?: Record<string, unknown>): void;
  error(msg: string, fields?: Record<string, unknown> & { err?: unknown }): void;
  child(fields: Record<string, unknown>): Logger;
}
export interface ContextValues { correlationId: string; causationId: string | null; tenantId: string; actor: Actor; requestId?: string }

const storage = new AsyncLocalStorage<ContextValues>();
export function runWithContext<T>(ctx: ContextValues, fn: () => T): T {
  return storage.run(ctx, fn);
}
export function currentContext(): ContextValues | undefined {
  return storage.getStore();
}

const ORDER: Record<LogLevel, number> = { debug: 10, info: 20, warn: 30, error: 40 };
const replacer = (_key: string, value: unknown): unknown => {
  if (typeof value === 'bigint') return value.toString();
  if (value instanceof Error) return { name: value.name, message: value.message, stack: value.stack };
  return value;
};

/** One JSON object per line: { ts, level, service, version, msg, correlationId?, causationId?, tenantId?, actor?, ...fields }. */
export function createLogger(opts: { service: ServiceName; version: string; level: LogLevel; sink?: (line: string) => void }): Logger {
  const write = opts.sink ?? ((line: string) => { process.stdout.write(`${line}\n`); });
  const make = (bound: Record<string, unknown>): Logger => {
    const emit = (level: LogLevel, msg: string, fields?: Record<string, unknown>): void => {
      if (ORDER[level] < ORDER[opts.level]) return;
      const ctx = currentContext();
      const line: Record<string, unknown> = {
        ts: new Date().toISOString(), level, service: opts.service, version: opts.version, msg,
        ...(ctx ? { correlationId: ctx.correlationId, causationId: ctx.causationId, tenantId: ctx.tenantId, actor: ctx.actor, ...(ctx.requestId ? { requestId: ctx.requestId } : {}) } : {}),
        ...bound, ...fields,
      };
      let text: string;
      try {
        text = JSON.stringify(line, replacer);
      } catch {
        text = JSON.stringify({ ts: line['ts'], level, service: opts.service, version: opts.version, msg, note: 'unserializable fields dropped' });
      }
      try { write(text); } catch { /* a logger must never throw into its caller */ }
    };
    return {
      debug: (m, f) => emit('debug', m, f),
      info: (m, f) => emit('info', m, f),
      warn: (m, f) => emit('warn', m, f),
      error: (m, f) => emit('error', m, f),
      child: (f) => make({ ...bound, ...f }),
    };
  };
  return make({});
}
```

`v2/libs/platform/src/lifecycle.ts`:

```ts
// Graceful shutdown, the process watchdog, tickers and the systemd notifier (spec §6.4 "Kapanış", "Süreç bekçisi",
// §9.5 L2, §12.1; docs/v2/contracts.md §3.5, D72, D80). The shutdown handler follows the proven spike
// services/hello/src/composition/main.ts (own signal handling, exit 0 after a clean close, never
// app.enableShutdownHooks(), which re-raises the signal: exit 143, contracts §11 e.30).
import { spawn } from 'node:child_process';
import { Worker } from 'node:worker_threads';
import {
  SHUTDOWN_BUDGET_MS, WATCHDOG_FRESH_PROBE_AFTER_MS, WATCHDOG_FRESH_PROBE_EVERY_MS, WATCHDOG_FRESH_PROBE_TIMEOUT_MS,
  WATCHDOG_LOOP_STALL_FACTOR, WATCHDOG_MAIN_LOOP_STALL_MS, type ServiceName,
} from '@jeeta/contracts';
import type { Clock, Scheduler, TimerHandle } from '@jeeta/kernel';
import type { Logger } from './logger';

export type ShutdownPhase = 'stop-intake' | 'drain' | 'close';
export interface ShutdownStep {
  name: string;
  phase: ShutdownPhase;
  run: () => Promise<void>;
  inFlight?: () => string[];
  onDeadline?: () => Promise<void>;
}
const PHASES: readonly ShutdownPhase[] = ['stop-intake', 'drain', 'close'];

export class GracefulShutdown {
  private readonly steps: ShutdownStep[] = [];
  private readonly budgetMs: number;
  private readonly exit: (code: number) => never;
  private running = false;
  constructor(private readonly o: { service: ServiceName; logger: Logger; budgetMs?: number; exit?: (code: number) => never }) {
    this.budgetMs = o.budgetMs ?? SHUTDOWN_BUDGET_MS[o.service];
    this.exit = o.exit ?? ((code: number): never => process.exit(code));
  }
  get shuttingDown(): boolean { return this.running; }
  register(step: ShutdownStep): void { this.steps.push(step); }
  install(): void {
    const onSignal = (signal: NodeJS.Signals): void => { void this.shutdown(signal, 0); };
    process.on('SIGTERM', onSignal);
    process.on('SIGINT', onSignal);
  }
  /** stop-intake → drain → close, each phase's steps in parallel; exit(exitCode) when done; at budgetMs log what is
   *  still in flight, run onDeadline (≤ 2000 ms) and exit(1). A second call (a second signal) exits 1 at once. */
  async shutdown(reason: string, exitCode: 0 | 1 = 0): Promise<void> {
    if (this.running) {
      this.o.logger.warn('second shutdown request: exiting now', { reason });
      this.exit(1);
    }
    this.running = true;
    this.o.logger.info('shutting down', { reason, budgetMs: this.budgetMs });
    const pending = new Set<ShutdownStep>();
    const deadline = setTimeout(() => { void this.onDeadline(pending); }, this.budgetMs);
    try {
      for (const phase of PHASES) {
        const steps = this.steps.filter((s) => s.phase === phase);
        for (const s of steps) pending.add(s);
        await Promise.all(steps.map(async (s) => {
          try { await s.run(); } catch (e) { this.o.logger.error('shutdown step failed', { step: s.name, err: e }); }
          pending.delete(s);
        }));
        this.o.logger.info(`shutdown phase ${phase} done`);
      }
    } finally {
      clearTimeout(deadline);
    }
    this.o.logger.info('shutdown complete', { exitCode });
    this.exit(exitCode);
  }
  private async onDeadline(pending: ReadonlySet<ShutdownStep>): Promise<void> {
    const inFlight = [...pending].flatMap((s) => (s.inFlight ? s.inFlight().map((w) => `${s.name}: ${w}`) : [s.name]));
    this.o.logger.error('shutdown budget exceeded: exiting with work in flight', { budgetMs: this.budgetMs, inFlight });
    let bound: NodeJS.Timeout | undefined;
    await Promise.race([
      Promise.allSettled([...pending].map((s) => s.onDeadline?.() ?? Promise.resolve())),
      new Promise((r) => { bound = setTimeout(r, 2000); }),
    ]);
    clearTimeout(bound);
    this.exit(1);
  }
}

/** The main-loop stall guard: a worker thread SIGKILLs the process when the main thread stops stamping (D72). */
const WORKER_SOURCE = `
const { workerData } = require('node:worker_threads');
const { writeSync } = require('node:fs');
const stamp = new BigInt64Array(workerData.sab);
const stallMs = BigInt(workerData.stallMs);
setInterval(() => {
  const now = BigInt(Math.round(performance.timeOrigin + performance.now()));
  const last = Atomics.load(stamp, 0);
  if (last > 0n && now - last > stallMs) {
    // fd 2 directly: a worker's process.stderr is relayed through the main thread, which is the one that is stuck
    writeSync(2, '{"level":"error","msg":"main loop stalled: SIGKILL (spec §6.4)","stalledMs":' + String(now - last) + '}\\n');
    process.kill(process.pid, 'SIGKILL');
  }
}, 1000);
`;

interface Loop { name: string; cadenceMs: number; lastProgressMs: () => number; hasPendingWork: () => boolean; rebuild: () => Promise<void>; rebuiltAt: number | null; rebuilding: boolean }
interface Dependency { name: 'nats' | 'postgres'; connected: () => boolean; probeFresh: (timeoutMs: number) => Promise<boolean>; downSince: number | null; lastProbe: number | null; probing: boolean }

export class ProcessWatchdog {
  private readonly loops: Loop[] = [];
  private readonly deps: Dependency[] = [];
  private readonly o: Required<Omit<ConstructorParameters<typeof ProcessWatchdog>[0], 'onBeat'>> & { onBeat?: () => void };
  private interval: NodeJS.Timeout | null = null;
  private worker: Worker | null = null;
  private checkTimer: TimerHandle | null = null;
  private stamp = new BigInt64Array(new SharedArrayBuffer(8));
  private lastBeatMono: number;
  constructor(opts: {
    logger: Logger; clock: Clock; scheduler: Scheduler; shutdown: GracefulShutdown;
    mainLoopStallMs?: number; freshProbeAfterMs?: number; freshProbeEveryMs?: number; freshProbeTimeoutMs?: number;
    onBeat?: () => void;
  }) {
    this.o = {
      mainLoopStallMs: WATCHDOG_MAIN_LOOP_STALL_MS, freshProbeAfterMs: WATCHDOG_FRESH_PROBE_AFTER_MS,
      freshProbeEveryMs: WATCHDOG_FRESH_PROBE_EVERY_MS, freshProbeTimeoutMs: WATCHDOG_FRESH_PROBE_TIMEOUT_MS, ...opts,
    };
    this.lastBeatMono = opts.clock.monotonicMs();
  }

  start(): void {
    if (this.interval !== null) return;
    const beat = (): void => {
      Atomics.store(this.stamp, 0, BigInt(Math.round(performance.timeOrigin + performance.now())));
      this.lastBeatMono = this.o.clock.monotonicMs();
      try { this.o.onBeat?.(); } catch { /* a notifier failure must not stop the beat */ }
    };
    beat();
    this.interval = setInterval(beat, 1000);
    this.interval.unref();
    this.worker = new Worker(WORKER_SOURCE, { eval: true, workerData: { sab: this.stamp.buffer, stallMs: this.o.mainLoopStallMs } });
    this.worker.unref();
    const check = (): void => {
      // once shutdown has begun, its phases stop the loops on purpose: neither rebuild them nor judge dependencies
      if (!this.o.shutdown.shuttingDown) {
        void this.checkLoops();
        void this.checkDependencies();
      }
      this.checkTimer = this.o.scheduler.setTimeout(check, 1000);
    };
    this.checkTimer = this.o.scheduler.setTimeout(check, 1000);
  }
  stop(): void {
    if (this.interval !== null) clearInterval(this.interval);
    this.interval = null;
    this.checkTimer?.cancel();
    this.checkTimer = null;
    void this.worker?.terminate();
    this.worker = null;
  }
  registerLoop(loop: { name: string; cadenceMs: number; lastProgressMs: () => number; hasPendingWork: () => boolean; rebuild: () => Promise<void> }): void {
    this.loops.push({ ...loop, rebuiltAt: null, rebuilding: false });
  }
  registerDependency(dep: { name: 'nats' | 'postgres'; connected: () => boolean; probeFresh: (timeoutMs: number) => Promise<boolean> }): void {
    this.deps.push({ ...dep, downSince: null, lastProbe: null, probing: false });
  }
  lastBeatAgeMs(): number { return Math.max(this.o.clock.monotonicMs() - this.lastBeatMono, 0); }

  /** A loop with pending work and no progress for 3 × cadence is rebuilt; a failed rebuild, or a loop that has made no
   *  progress since its rebuild when it stalls again (3 × cadence later), ends the process with exit 1. */
  private async checkLoops(): Promise<void> {
    const now = this.o.clock.monotonicMs();
    for (const loop of this.loops) {
      if (loop.rebuilding || !loop.hasPendingWork()) continue;
      const window = WATCHDOG_LOOP_STALL_FACTOR * loop.cadenceMs;
      if (now - loop.lastProgressMs() <= window) continue;
      if (loop.rebuiltAt !== null && loop.lastProgressMs() <= loop.rebuiltAt) {
        this.o.logger.error('worker loop stalled again after a rebuild: exiting', { loop: loop.name });
        void this.o.shutdown.shutdown(`stalled loop ${loop.name}`, 1);
        return;
      }
      this.o.logger.warn('worker loop stalled: rebuilding', { loop: loop.name, stalledMs: now - loop.lastProgressMs() });
      loop.rebuilding = true;
      try {
        await loop.rebuild();
        loop.rebuiltAt = this.o.clock.monotonicMs();
      } catch (e) {
        this.o.logger.error('worker loop rebuild failed: exiting', { loop: loop.name, err: e });
        void this.o.shutdown.shutdown(`rebuild of ${loop.name} failed`, 1);
      } finally {
        loop.rebuilding = false;
      }
    }
  }

  /** Absence of a dependency is not an exit reason (spec §6.4): after 120 s disconnected a FRESH connection is tried
   *  (then every 60 s); when it connects, the long-lived client is the stuck one and the process exits 1. */
  private async checkDependencies(): Promise<void> {
    const now = this.o.clock.monotonicMs();
    for (const dep of this.deps) {
      if (dep.connected()) { dep.downSince = null; dep.lastProbe = null; continue; }
      dep.downSince ??= now;
      if (dep.probing || now - dep.downSince < this.o.freshProbeAfterMs) continue;
      if (dep.lastProbe !== null && now - dep.lastProbe < this.o.freshProbeEveryMs) continue;
      dep.probing = true;
      dep.lastProbe = now;
      try {
        if (await dep.probeFresh(this.o.freshProbeTimeoutMs)) {
          this.o.logger.error(`a fresh ${dep.name} connection works while the client does not: exiting`, { dependency: dep.name });
          void this.o.shutdown.shutdown(`stuck ${dep.name} client`, 1);
        } else {
          this.o.logger.warn(`${dep.name} is really down: waiting (reported on /health/ready)`, { dependency: dep.name });
        }
      } finally {
        dep.probing = false;
      }
    }
  }
}

export interface Ticker {
  stop(): Promise<void>;
  lastRunAt(): string | null;
  lastOkAt(): string | null;
  overruns(): number;
  lastProgressMs(): number;
}
/** Self-rescheduling interval on the monotonic clock with an overlap guard (never @Cron, spec §7.6). Next run = start of
 *  the previous + intervalMs, or immediately after it when it overran (counted in overruns()). */
export function startTicker(opts: {
  name: string; intervalMs: number; run: (signal: AbortSignal) => Promise<void>;
  scheduler: Scheduler; clock: Clock; logger: Logger; runImmediately?: boolean;
}): Ticker {
  let stopped = false;
  let timer: TimerHandle | null = null;
  let running: Promise<void> | null = null;
  let lastRunAt: string | null = null;
  let lastOkAt: string | null = null;
  let overruns = 0;
  let lastProgress = opts.clock.monotonicMs();
  const abort = new AbortController();
  const tick = (): void => {
    if (stopped) return;
    const start = opts.clock.monotonicMs();
    lastRunAt = opts.clock.wallNowIso();
    running = opts.run(abort.signal).then(
      () => { lastOkAt = opts.clock.wallNowIso(); },
      (e: unknown) => { opts.logger.error('ticker run failed', { ticker: opts.name, err: e }); },
    ).finally(() => {
      running = null;
      lastProgress = opts.clock.monotonicMs();
      if (stopped) return;
      const wait = start + opts.intervalMs - opts.clock.monotonicMs();
      if (wait < 0) overruns += 1;
      timer = opts.scheduler.setTimeout(tick, Math.max(wait, 0));
    });
  };
  timer = opts.scheduler.setTimeout(tick, opts.runImmediately === true ? 0 : opts.intervalMs);
  return {
    stop: async () => {
      stopped = true;
      timer?.cancel();
      abort.abort();
      await running;
    },
    lastRunAt: () => lastRunAt,
    lastOkAt: () => lastOkAt,
    overruns: () => overruns,
    lastProgressMs: () => lastProgress,
  };
}

export interface SystemdNotifier { ready(): void; watchdog(): void; stopping(): void }
/** systemd sd_notify for the phone units (spec §12.1 WatchdogSec, D80). null when NOTIFY_SOCKET is unset. `env` (default
 *  process.env, Contract addition P3) is read for NOTIFY_SOCKET / WATCHDOG_USEC and is the environment systemd-notify
 *  runs with. */
export function createSystemdNotifier(env: NodeJS.ProcessEnv = process.env): SystemdNotifier | null {
  if (env['NOTIFY_SOCKET'] === undefined || env['NOTIFY_SOCKET'] === '') return null;
  const usec = Number(env['WATCHDOG_USEC'] ?? '0');
  const minGapMs = usec > 0 ? usec / 2000 : 0;
  let lastWatchdog = Number.NEGATIVE_INFINITY;
  const send = (state: string): void => {
    const child = spawn('systemd-notify', [`--pid=${process.pid}`, state], { stdio: 'ignore', env });
    child.on('error', () => undefined);
    child.unref();
  };
  return {
    ready: () => send('READY=1'),
    stopping: () => send('STOPPING=1'),
    watchdog: () => {
      const now = performance.now();
      if (now - lastWatchdog < minGapMs) return;
      lastWatchdog = now;
      send('WATCHDOG=1');
    },
  };
}
```

`v2/libs/platform/src/index.ts`:

```ts
// @jeeta/platform — service bootstrap, used from src/composition/** and src/adapters/** only (docs/v2/contracts.md §3.5).
export type { LogLevel, Logger, ContextValues } from './logger';
export { createLogger, runWithContext, currentContext } from './logger';
export type { ShutdownPhase, ShutdownStep, Ticker, SystemdNotifier } from './lifecycle';
export { GracefulShutdown, ProcessWatchdog, startTicker, createSystemdNotifier } from './lifecycle';
```

Run: `pnpm --filter @jeeta/platform test`

Expected: `Tests: 9 passed, 9 total` — among them the deadline path on a real 100 ms timer (`shutdown budget exceeded` naming `phone-flow: intent 0192 at TAP_INTENDED`, the journal written, exit 1), a second signal exiting 1 at once, a dependency that is really down being waited for while a stuck client (fresh connection works) ends the process, a stalled loop rebuilt once and then ending the process, the loops left alone once shutdown has begun (the drain phase stops them on purpose), and `systemd-notify` called with `--pid=<pid>` and at most one `WATCHDOG=1` per `WATCHDOG_USEC / 2`.

- [ ] **Step 3: Prove the main-loop rule on a real process**

`v2/tests/libs-contract/package.json`:

```json
{
  "name": "@jeeta/libs-contract-tests",
  "version": "0.0.0",
  "private": true,
  "scripts": {
    "test:contract": "jest --config jest.contract.config.cjs --runInBand"
  },
  "devDependencies": {
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*",
    "@jeeta/platform": "workspace:*",
    "@jeeta/test-kit": "workspace:*",
    "@nats-io/jetstream": "catalog:",
    "@nats-io/kv": "catalog:",
    "@nats-io/transport-node": "catalog:"
  }
}
```

`v2/tests/libs-contract/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/libs-contract.tsbuildinfo",
    "types": ["node", "jest"]
  },
  "include": ["src/**/*.ts", "test/**/*.ts", "prisma.config.ts"],
  "references": [
    { "path": "../../libs/kernel/tsconfig.build.json" },
    { "path": "../../libs/contracts/tsconfig.build.json" },
    { "path": "../../libs/platform/tsconfig.build.json" },
    { "path": "../../libs/test-kit/tsconfig.build.json" }
  ]
}
```

`v2/tests/libs-contract/test/watchdog.contract.spec.ts`:

```ts
// The process watchdog's main-loop rule (spec §6.4 "Ana döngü 10 saniye tık atamazsa süreç çıkar", D72), proven on a
// real process: the worker thread SIGKILLs a process whose main thread stops ticking. Runs the BUILT platform
// (`pnpm build` first), because the stall must block a real event loop.
import { spawn } from 'node:child_process';
import path from 'node:path';

const CHILD = `
const { ProcessWatchdog, GracefulShutdown, createLogger } = require('@jeeta/platform');
const { RealScheduler, SystemClock } = require('@jeeta/kernel');
const logger = createLogger({ service: 'agent', version: 'test', level: 'info' });
const shutdown = new GracefulShutdown({ service: 'agent', logger });
new ProcessWatchdog({ logger, clock: new SystemClock(), scheduler: new RealScheduler(), shutdown, mainLoopStallMs: 2000 }).start();
setTimeout(() => { process.stdout.write('blocking\\n'); const end = Date.now() + 60000; while (Date.now() < end) { /* stalled */ } }, 500);
setInterval(() => undefined, 1000);
`;

describe('ProcessWatchdog main-loop guard (real process)', () => {
  it('SIGKILLs a process whose main loop stops ticking', async () => {
    const started = Date.now();
    const child = spawn(process.execPath, ['-e', CHILD], { cwd: path.join(__dirname, '..'), stdio: ['ignore', 'pipe', 'pipe'] });
    let stderr = '';
    child.stderr.on('data', (b: Buffer) => { stderr += b.toString(); });
    const exit = await new Promise<{ code: number | null; signal: NodeJS.Signals | null }>((resolve) => child.on('exit', (code, signal) => resolve({ code, signal })));
    expect(exit.signal).toBe('SIGKILL');
    expect(Date.now() - started).toBeLessThan(10_000);
    expect(stderr).toContain('main loop stalled');
  });
});
```

Run: `pnpm install && pnpm build && pnpm --filter @jeeta/libs-contract-tests test:contract test/watchdog.contract.spec.ts`

Expected: `Tests: 1 passed, 1 total`: the child prints `blocking`, blocks its event loop, and is killed with `SIGKILL` within 10 s with `main loop stalled` on stderr (the test runs the BUILT platform, because only a real blocked loop proves the worker thread).

Run: `pnpm typecheck && pnpm lint && pnpm arch`

Expected: `tsc -b` and `eslint .` silent; `✔ no dependency violations found (…)`.

- [ ] **Step 4: Prove the notifier on a real systemd (by hand: it needs a systemd user session, which CI containers do not have)**

Run on any Linux desktop or server with a user manager (`systemctl --user is-system-running` prints `running`), from `v2/`, after the build above. The first unit is fed by `watchdog()` every second and must stay up; the second never pings and must be killed by `WatchdogSec` — the behaviour the phone units rely on (spec §12.1, D80).

Run:

```bash
systemd-run --user --unit=jeeta-v2-notify-check --property=Type=notify --property=NotifyAccess=all --property=WatchdogSec=4 --working-directory="$PWD" "$(command -v node)" -e "const {createSystemdNotifier}=require('./libs/platform/dist/index.js'); const n=createSystemdNotifier(); n.ready(); setInterval(()=>n.watchdog(),1000);"
sleep 9 && systemctl --user show jeeta-v2-notify-check -p ActiveState -p Result && systemctl --user stop jeeta-v2-notify-check
systemd-run --user --unit=jeeta-v2-notify-check2 --property=Type=notify --property=NotifyAccess=all --property=WatchdogSec=3 --working-directory="$PWD" "$(command -v node)" -e "const {createSystemdNotifier}=require('./libs/platform/dist/index.js'); createSystemdNotifier().ready(); setInterval(()=>undefined,1000);"
sleep 8 && systemctl --user show jeeta-v2-notify-check2 -p Result && journalctl --user -u jeeta-v2-notify-check2 --no-pager -n 3 && systemctl --user reset-failed jeeta-v2-notify-check2
```

Expected: each `systemd-run` returns `Running as unit: …` only after `READY=1` arrived (`Type=notify`); the first unit then shows `ActiveState=active`, `Result=success`; the second `Result=watchdog`, and the journal says `Watchdog timeout (limit 3s)!`. (Proven while writing this plan on a systemd user manager.)

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/tsconfig.json v2/tsconfig.build.json v2/pnpm-lock.yaml v2/libs/platform v2/tests/libs-contract
git commit -m "feat(v2-platform): JSON logger, graceful shutdown with its deadline, the process watchdog and tickers"
cd v2
```

---

### Task 4: `@jeeta/bus` — the MessageBus port, the event-error classes and the shared runner steps

Spec §6.3 "Tüketici" and contracts §3.3: the port every service's application layer talks to, framework-free (it imports `@jeeta/kernel` and `@jeeta/contracts` only — no zod import of its own: a zod error is recognised by shape). Beside the declared types this task writes **once** the steps 3–6 of the pull-consumer runner — parse with `parseEvent`, refuse another tenant, run the handler with `working()` every 10 s and a 60 s timeout, classify the failure, choose ack / nak with `NAK_DELAYS_MS` / dead letter with a metadata-only `DlqRecord` — as `processDelivery()`, and the monitor's dead-letter variant as `processDeadLetterDelivery()`. Both `MessageBus` implementations (the in-memory fake of Task 5 and `createNatsBus` of Task 9) and both redrive responders call them, so the fake and the real bus cannot drift (Contract addition B1). `MessageBus.consumeDeadLetters()` serves the monitor's durable `monitor--dlq`, whose messages are `DlqRecord`s, not event envelopes (Contract addition B2).

**Files:**
- Create: `v2/libs/bus/{package.json,tsconfig.json,tsconfig.build.json,jest.config.cjs}`
- Create: `v2/libs/bus/src/message-bus.ts`, `delivery.ts`, `process-delivery.ts`, `index.ts`
- Test: `v2/libs/bus/src/delivery.spec.ts`, `v2/libs/bus/src/process-delivery.spec.ts`, fixtures `v2/libs/bus/test/fixtures.ts`
- Modify: `v2/tsconfig.json`, `v2/tsconfig.build.json`

**Interfaces:**
- Consumes: plan 01a — `@jeeta/contracts`: `parseEvent(body: unknown)`, `DlqRecordSchema`, `DlqRecord`, `EventEnvelope`, `EventType`, `ServiceName`, `ConsumerName`, `StreamName`, `RpcSubject`, `RpcRequest`, `RpcResponse`, `RequestEnvelope`, `AppError`, `CommandCall`, `Heartbeat`, `HopMark`, `MonitorSnapshot`, `MaxDeliveriesAdvisory`, `KvBucketName`, `makeEvent`, `makeRequest`, `DEFAULT_TENANT_ID`; `@jeeta/kernel`: `Result`, `Scheduler`, `TimerHandle`, `FakeClock`, `SequenceIdGenerator`.
- Produces: `@jeeta/bus` (contracts §3.3): the types `BusSubscription`, `ConsumerSubscription`, `DeliveryMeta`, `FailureClass`, `EventHandler`, `ConsumeOptions`, `RpcCall`, `RpcHandler<S>`, `PublishAck`, `KvEntry`, `StreamMessage`, `BusStatus`, `MessageBus`, `CallContext`, `CommandBus`; constants `NAK_DELAYS_MS`, `MAX_DELIVER` (20), `WORKING_EVERY_MS` (10 000), `HANDLER_TIMEOUT_MS` (60 000), `nakDelayMs(deliveryCount)`; `class RetriableEventError(code, message, options?)`, `class PermanentEventError(code, message, options?)` (`code` matches `/^[A-Z][A-Z0-9_]+$/`), `classifyEventError(err): FailureClass`.
- Produces: Contract additions B1/B2: `eventErrorCode(err): string | null`; `type DeliveryOutcome = { kind: 'ack'; skipped } | { kind: 'nak'; delayMs; detailCode } | { kind: 'dead-letter'; record: DlqRecord }`; `processDelivery(input: ProcessDeliveryInput): Promise<DeliveryOutcome>`; `processDeadLetterDelivery(input: { body; meta; handler: DeadLetterHandler }): Promise<{ kind: 'ack'; dropped: boolean } | { kind: 'nak'; delayMs }>`; `type DeadLetterHandler = (record: DlqRecord, meta: DeliveryMeta) => Promise<void>`; `MessageBus.consumeDeadLetters(handler, opts?: { gate? }): Promise<ConsumerSubscription>`.

- [ ] **Step 1: Write the failing tests (with the package scaffold)**

`v2/libs/bus/package.json`:

```json
{
  "name": "@jeeta/bus",
  "version": "0.0.0",
  "private": true,
  "main": "./dist/index.js",
  "types": "./dist/index.d.ts",
  "exports": {
    ".": {
      "@jeeta/source": "./src/index.ts",
      "types": "./dist/index.d.ts",
      "default": "./dist/index.js"
    }
  },
  "files": [
    "dist"
  ],
  "scripts": {
    "test": "jest --config jest.config.cjs"
  },
  "dependencies": {
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*"
  },
  "devDependencies": {
    "zod": "catalog:"
  }
}
```

`v2/libs/bus/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/bus.tsbuildinfo",
    "lib": ["es2023", "dom"],
    "types": ["jest"]
  },
  "include": ["src/**/*.ts", "test/**/*.ts"],
  "references": [{ "path": "../kernel/tsconfig.build.json" }, { "path": "../contracts/tsconfig.build.json" }]
}
```

`v2/libs/bus/tsconfig.build.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "rootDir": "src",
    "outDir": "dist",
    "tsBuildInfoFile": "dist/.tsbuildinfo",
    "lib": ["es2023", "dom"],
    "types": []
  },
  "include": ["src/**/*.ts"],
  "exclude": ["src/**/*.spec.ts"],
  "references": [{ "path": "../kernel/tsconfig.build.json" }, { "path": "../contracts/tsconfig.build.json" }]
}
```

`v2/libs/bus/jest.config.cjs`:

```js
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'bus',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts'],
};
```

(`lib: ["es2023", "dom"]` and `types: []` keep Node globals out of the port package, like `@jeeta/kernel` in plan 01a; `zod` is a devDependency for the one test that builds a zod error.)

`v2/libs/bus/test/fixtures.ts`:

```ts
// Test fixtures shared by the specs of @jeeta/bus: valid envelopes built with the contracts' own builders.
import { SequenceIdGenerator, type FakeClock } from '@jeeta/kernel';
import {
  DEFAULT_TENANT_ID, makeEvent, makeRequest,
  type Actor, type EventEnvelope, type RequestEnvelope, type RpcRequest, type RpcSubject,
} from '@jeeta/contracts';

export const TENANT = DEFAULT_TENANT_ID;

export function fixtures(clock: FakeClock): {
  ids: SequenceIdGenerator;
  contactErased: (conversationIds?: string[]) => EventEnvelope<'conversation.contact-erased'>;
  agentErasureCompleted: () => EventEnvelope<'agent.erasure-completed'>;
  request: <S extends RpcSubject>(subject: S, data: RpcRequest<S>, actor: Actor, opts?: { key?: string | null; deadlineMs?: number }) => RequestEnvelope<RpcRequest<S>>;
  operator: (stepUpAgoSec?: number) => Actor;
} {
  const ids = new SequenceIdGenerator(clock);
  const meta = (actor: Actor) => ({ id: ids.next(), occurredAt: clock.wallNowIso(), tenantId: TENANT, correlationId: ids.next(), causationId: null, actor });
  return {
    ids,
    contactErased: (conversationIds = []) => makeEvent('conversation.contact-erased', {
      erasureId: ids.next(), contactId: ids.next(), channelAccountId: ids.next(), channel: 'EMAIL', mergedContactIds: [],
      conversationIds, inboundLedgerRefs: [], requestedAt: clock.wallNowIso(), reapplied: false,
    }, meta({ kind: 'service', id: 'conversation' })),
    agentErasureCompleted: () => makeEvent('agent.erasure-completed', { erasureId: ids.next(), service: 'agent', deletedAttempts: 0 }, meta({ kind: 'service', id: 'agent' })),
    request: (subject, data, actor, opts = {}) => makeRequest(subject, data, {
      ...meta(actor),
      idempotencyKey: opts.key === undefined ? (subject.includes('.cmd.') ? ids.next() : null) : opts.key,
      deadlineAt: new Date(clock.wallNow().getTime() + (opts.deadlineMs ?? 5000)).toISOString(),
    }),
    operator: (stepUpAgoSec = 10) => ({ kind: 'operator', id: '01900000-0000-7000-8000-0000000000aa', stepUpAt: Math.floor(clock.wallNow().getTime() / 1000) - stepUpAgoSec }),
  };
}
```

`v2/libs/bus/src/delivery.spec.ts`:

```ts
import { z } from 'zod';
import { MAX_DELIVER, NAK_DELAYS_MS, PermanentEventError, RetriableEventError, classifyEventError, eventErrorCode, nakDelayMs } from './delivery';

describe('delivery constants', () => {
  it('naks with the spec list and repeats the last value (spec §6.3)', () => {
    expect([1, 2, 3, 4, 5, 6, 19].map(nakDelayMs)).toEqual([1000, 5000, 30000, 120000, 600000, 600000, 600000]);
    expect(nakDelayMs(0)).toBe(1000);
    expect(NAK_DELAYS_MS).toEqual([1000, 5000, 30000, 120000, 600000]);
    expect(MAX_DELIVER).toBe(20);
  });
});

describe('event errors', () => {
  it('only upper-snake codes are accepted', () => {
    expect(() => new RetriableEventError('db down', 'x')).toThrow(TypeError);
    expect(new PermanentEventError('AGENT_ATTEMPT_NOT_FOUND', 'gone').code).toBe('AGENT_ATTEMPT_NOT_FOUND');
  });

  it('classifies permanent and zod errors as permanent, everything else as transient', () => {
    const zodError = (() => { try { z.object({ a: z.string() }).parse({}); } catch (e) { return e; } return null; })();
    expect(classifyEventError(new PermanentEventError('X_Y', 'p'))).toBe('permanent');
    expect(classifyEventError(zodError)).toBe('permanent');
    expect(classifyEventError(new RetriableEventError('DB_DOWN', 'r'))).toBe('transient');
    expect(classifyEventError(new Error('P2010 raw query failed'))).toBe('transient');
    expect(classifyEventError('a string')).toBe('transient');
    expect(eventErrorCode(zodError)).toBe('COMMON_VALIDATION_FAILED');
    expect(eventErrorCode(new Error('x'))).toBeNull();
  });
});
```

`v2/libs/bus/src/process-delivery.spec.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { DlqRecordSchema } from '@jeeta/contracts';
import { PermanentEventError, RetriableEventError } from './delivery';
import type { DeliveryMeta, EventHandler } from './message-bus';
import { processDeadLetterDelivery, processDelivery } from './process-delivery';
import { TENANT, fixtures } from '../test/fixtures';

const meta = (deliveryCount: number): DeliveryMeta => ({
  consumer: 'agent--conversation', stream: 'V2_CONVERSATION', streamSeq: 7, subject: 'v2.conversation.evt.contact-erased.v1', deliveryCount, redrive: false,
});

describe('processDelivery (runner steps 3–6)', () => {
  let clock: FakeClock;
  let body: string;
  beforeEach(() => {
    clock = new FakeClock();
    body = JSON.stringify(fixtures(clock).contactErased());
  });
  const run = (handler: EventHandler, deliveryCount = 1, override?: Partial<{ body: string; tenantId: string; onWorking: () => void }>) =>
    processDelivery({
      body: override?.body ?? body, meta: meta(deliveryCount), service: 'agent', tenantId: override?.tenantId ?? TENANT, handler,
      scheduler: clock, wallNowIso: () => clock.wallNowIso(), ...(override?.onWorking ? { onWorking: override.onWorking } : {}),
    });

  it('acks a handled event and marks a skipped one', async () => {
    expect(await run(() => Promise.resolve())).toEqual({ kind: 'ack', skipped: false });
    expect(await run(() => Promise.resolve('skip' as const))).toEqual({ kind: 'ack', skipped: true });
  });

  it('dead-letters unparsable, unknown and foreign-tenant events without calling the handler', async () => {
    const handler = jest.fn(() => Promise.resolve());
    const unknown = JSON.stringify({ ...JSON.parse(body) as Record<string, unknown>, type: 'conversation.no-such-event' });
    for (const [b, tenant, code] of [['{not json', TENANT, 'SCHEMA_INVALID'], [unknown, TENANT, 'UNKNOWN_TYPE'], [body, '01900000-0000-7000-8000-0000000000ff', 'TENANT_MISMATCH']] as const) {
      const out = await run(handler, 1, { body: b, tenantId: tenant });
      expect(out.kind === 'dead-letter' && out.record.errorCode).toBe(code);
    }
    expect(handler).not.toHaveBeenCalled();
  });

  it('dead-letters a permanent failure with metadata only', async () => {
    const out = await run(() => Promise.reject(new PermanentEventError('AGENT_ATTEMPT_NOT_FOUND', 'customer text must not leak')));
    expect(out.kind).toBe('dead-letter');
    if (out.kind !== 'dead-letter') return;
    expect(DlqRecordSchema.parse(out.record)).toEqual({
      source: 'runner', service: 'agent', consumer: 'agent--conversation', stream: 'V2_CONVERSATION', seq: 7,
      subject: 'v2.conversation.evt.contact-erased.v1', errorCode: 'PERMANENT', detailCode: 'AGENT_ATTEMPT_NOT_FOUND',
      deliveryCount: 1, failedAt: clock.wallNowIso(),
    });
    expect(JSON.stringify(out.record)).not.toContain('customer text');
  });

  it('naks a transient failure with the schedule and dead-letters it on delivery 20', async () => {
    const fail = (): Promise<void> => Promise.reject(new RetriableEventError('DB_DOWN', 'x'));
    expect(await run(fail, 1)).toEqual({ kind: 'nak', delayMs: 1000, detailCode: 'DB_DOWN' });
    expect(await run(fail, 3)).toEqual({ kind: 'nak', delayMs: 30000, detailCode: 'DB_DOWN' });
    const last = await run(fail, 20);
    expect(last.kind === 'dead-letter' && [last.record.errorCode, last.record.detailCode]).toEqual(['MAX_DELIVER', 'DB_DOWN']);
  });

  it('calls working() every 10 s and gives up as HANDLER_TIMEOUT after 60 s', async () => {
    const working = jest.fn();
    const pending = run(() => new Promise<void>(() => undefined), 2, { onWorking: working });
    await clock.advance(60_000);
    expect(await pending).toEqual({ kind: 'nak', delayMs: 5000, detailCode: 'HANDLER_TIMEOUT' });
    expect(working).toHaveBeenCalledTimes(5);
    expect(clock.pendingTimers()).toBe(0);
  });
});

describe('processDeadLetterDelivery', () => {
  const record = {
    source: 'runner', service: 'agent', consumer: 'agent--conversation', stream: 'V2_CONVERSATION', seq: 3,
    subject: 'v2.conversation.evt.contact-erased.v1', errorCode: 'PERMANENT', detailCode: null, deliveryCount: 1, failedAt: '2026-10-02T00:00:00.000Z',
  };
  const m = { ...meta(1), consumer: 'monitor--dlq' as const, stream: 'V2_DLQ' as const, subject: 'v2.sys.dlq.agent' };
  it('hands a valid record over, drops an invalid one and naks a failing handler', async () => {
    const seen: unknown[] = [];
    expect(await processDeadLetterDelivery({ body: JSON.stringify(record), meta: m, handler: (r) => { seen.push(r); return Promise.resolve(); } })).toEqual({ kind: 'ack', dropped: false });
    expect(seen).toEqual([record]);
    expect(await processDeadLetterDelivery({ body: '{"source":"x"}', meta: m, handler: () => Promise.resolve() })).toEqual({ kind: 'ack', dropped: true });
    expect(await processDeadLetterDelivery({ body: JSON.stringify(record), meta: m, handler: () => Promise.reject(new Error('state file not written')) })).toEqual({ kind: 'nak', delayMs: 1000 });
  });
});
```

In `v2/tsconfig.json`, replace

```json
    { "path": "libs/platform" }
  ]
```

with

```json
    { "path": "libs/platform" },
    { "path": "libs/bus" }
  ]
```

In `v2/tsconfig.build.json`, replace

```json
    { "path": "libs/platform/tsconfig.build.json" }
  ]
```

with

```json
    { "path": "libs/platform/tsconfig.build.json" },
    { "path": "libs/bus/tsconfig.build.json" }
  ]
```

Run: `pnpm install && pnpm --filter @jeeta/bus test`

Expected: FAIL: `Cannot find module './delivery' from 'src/delivery.spec.ts'` (and the same from `src/process-delivery.spec.ts`).

- [ ] **Step 2: Implement the port, the delivery rules and the shared runner steps**

`v2/libs/bus/src/message-bus.ts`:

```ts
// The MessageBus and CommandBus ports (docs/v2/contracts.md §3.3). Framework-free: types only.
import type { Result } from '@jeeta/kernel';
import type {
  Actor, AppError, CommandCall, ConsumerName, DlqRecord, EventEnvelope, EventType, Heartbeat, HopMark, KvBucketName,
  MaxDeliveriesAdvisory, MonitorSnapshot, RequestEnvelope, RpcRequest, RpcResponse, RpcSubject, StreamName,
} from '@jeeta/contracts';

export interface BusSubscription { readonly name: string; stop(): Promise<void> }
/** What consume() returns: the runner's own liveness (the gateway's revocation check, spec §7.7) and the durable's
 *  backlog ($JS.API.CONSUMER.INFO num_pending; the conversation's consumerLag, spec §7.3). */
export interface ConsumerSubscription extends BusSubscription {
  lastPullOkAt(): string | null;
  pending(): Promise<number | null>;
}

export interface DeliveryMeta {
  consumer: ConsumerName;
  stream: StreamName;
  streamSeq: number;
  subject: string;
  deliveryCount: number;          // 1 on first delivery; 0 for a redrive
  redrive: boolean;               // true when run by v2.<service>.cmd.dlq-redrive
}
export type FailureClass = 'transient' | 'permanent';
/** Resolve = ack. 'skip' = ack without work (logged at info). Throw = classified (see ConsumeOptions). */
export type EventHandler = (event: EventEnvelope<EventType>, meta: DeliveryMeta) => Promise<void | 'skip'>;
/** The monitor's dead-letter handler (Contract addition B2): resolve = ack, throw = nak with NAK_DELAYS_MS. */
export type DeadLetterHandler = (record: DlqRecord, meta: DeliveryMeta) => Promise<void>;
export interface ConsumeOptions {
  /** Messages handled at once (one fetch batch). Default 1, max 16 (= max_ack_pending, §5.3). */
  concurrency?: number;
  /** Pull only while this returns true (spec §6.3). Wire to registerStandardChecks().dbUp. */
  gate?: () => boolean;
  classify?: (err: unknown) => FailureClass;
}

export interface RpcCall {
  command: CommandCall | null;    // non-null for cmd subjects: pass to UnitOfWork.run({ command }) (§3.4)
  stepUpAt: number | null;        // see AdmittedRequest.stepUpAt (§3.2)
}
export type RpcHandler<S extends RpcSubject> =
  (request: RequestEnvelope<RpcRequest<S>>, call: RpcCall) => Promise<Result<RpcResponse<S>, AppError>>;

export interface PublishAck { stream: StreamName; seq: number; duplicate: boolean }
export interface KvEntry { key: string; value: string; revision: number; createdAt: string }
export interface StreamMessage { stream: StreamName; seq: number; subject: string; publishedAt: string; body: Uint8Array }
export interface BusStatus {
  connected: boolean;
  since: string;
  disconnectedSinceMs: number | null;
  reconnects: number;
  lastError: string | null;
  server: string | null;
}

export interface MessageBus {
  request<S extends RpcSubject>(subject: S, envelope: RequestEnvelope<RpcRequest<S>>, opts?: { timeoutMs?: number }): Promise<Result<RpcResponse<S>, AppError>>;
  handle<S extends RpcSubject>(subject: S, handler: RpcHandler<S>, opts?: { concurrency?: number }): Promise<BusSubscription>;
  serveDlqRedrive(): Promise<BusSubscription>;
  publishEvent(event: EventEnvelope, opts?: { msgId?: string }): Promise<PublishAck>;
  consume(consumer: ConsumerName, handler: EventHandler, opts?: ConsumeOptions): Promise<ConsumerSubscription>;
  /** The monitor's durable `monitor--dlq` (§5.3, B2): metadata-only DlqRecords parsed with DlqRecordSchema. An
   *  unparsable record is acked and dropped (a dead letter is never dead-lettered); a thrown handler naks. */
  consumeDeadLetters(handler: DeadLetterHandler, opts?: { gate?: () => boolean }): Promise<ConsumerSubscription>;
  readStreamMessage(stream: StreamName, seq: number): Promise<StreamMessage | null>;
  publishHeartbeat(heartbeat: Heartbeat): void;
  subscribeHeartbeats(handler: (heartbeat: Heartbeat) => void): Promise<BusSubscription>;
  publishHop(mark: HopMark): void;
  subscribeHops(handler: (mark: HopMark) => void): Promise<BusSubscription>;
  publishLive(snapshot: MonitorSnapshot): void;
  subscribeLive(handler: (snapshot: MonitorSnapshot) => void): Promise<BusSubscription>;
  subscribeMaxDeliveries(handler: (advisory: MaxDeliveriesAdvisory) => void): Promise<BusSubscription>;
  kvGet(bucket: KvBucketName, key: string): Promise<KvEntry | null>;
  kvPut(bucket: KvBucketName, key: string, value: string, opts?: { previousRevision?: number }): Promise<{ revision: number }>;
  kvPoll(bucket: KvBucketName, key: string, everyMs: number, handler: (entry: KvEntry | null) => void): Promise<BusSubscription>;
  status(): BusStatus;
  close(): Promise<void>;
}

/** Application-facing port (framework-free). Implemented by BusCommandClient (@jeeta/bus-nats). */
export interface CallContext {
  correlationId: string;
  causationId: string | null;
  actor: Actor;
  /** Required for cmd subjects. A retry ALWAYS reuses the same key (spec §6.3). */
  idempotencyKey: string | null;
  timeoutMs?: number;
  budgetMs?: number;
}
export interface CommandBus {
  send<S extends RpcSubject>(subject: S, data: RpcRequest<S>, ctx: CallContext): Promise<Result<RpcResponse<S>, AppError>>;
}

```

`v2/libs/bus/src/delivery.ts`:

```ts
// Delivery constants and the two event-error classes (docs/v2/contracts.md §3.3, D18, D67).
import type { FailureClass } from './message-bus';

/** Nak delay schedule: delay = NAK_DELAYS_MS[min(deliveryCount, 5) - 1]; the last value repeats (spec §6.3). */
export const NAK_DELAYS_MS = [1000, 5000, 30000, 120000, 600000] as const;
/** A transient failure on delivery MAX_DELIVER is not nak'ed: it is dead-lettered (spec §6.3 "maxDeliver 20"). */
export const MAX_DELIVER = 20 as const;
/** While a handler runs longer than this, the runner calls working() so ack_wait (30 s) does not expire. */
export const WORKING_EVERY_MS = 10000 as const;
/** A handler still pending after this counts as a transient failure (errorCode HANDLER_TIMEOUT). */
export const HANDLER_TIMEOUT_MS = 60000 as const;

export function nakDelayMs(deliveryCount: number): number {
  const index = Math.min(Math.max(Math.trunc(deliveryCount), 1), NAK_DELAYS_MS.length) - 1;
  return NAK_DELAYS_MS[index] ?? NAK_DELAYS_MS[4];
}

const CODE_RE = /^[A-Z][A-Z0-9_]+$/;
function checkedCode(code: string): string {
  if (!CODE_RE.test(code)) throw new TypeError(`event error code must match ${String(CODE_RE)}: ${code}`);
  return code;
}

/** Throw for an infrastructure failure (database, bus, timeout): nak with NAK_DELAYS_MS. */
export class RetriableEventError extends Error {
  readonly code: string;
  constructor(code: string, message: string, options?: { cause?: unknown }) {
    super(message, options);
    this.name = 'RetriableEventError';
    this.code = checkedCode(code);
  }
}

/** Throw for a deterministic failure (schema, deterministic domain error): dead-lettered at once, then term(). */
export class PermanentEventError extends Error {
  readonly code: string;
  constructor(code: string, message: string, options?: { cause?: unknown }) {
    super(message, options);
    this.name = 'PermanentEventError';
    this.code = checkedCode(code);
  }
}

/** A zod error, recognised by shape: @jeeta/bus imports no zod (contracts §3 dependency graph). */
const isZodError = (err: unknown): boolean =>
  typeof err === 'object' && err !== null && (err as { name?: unknown }).name === 'ZodError' &&
  Array.isArray((err as { issues?: unknown }).issues);

/** Default classifier: PermanentEventError and a zod error → 'permanent'; anything else → 'transient'. */
export function classifyEventError(err: unknown): FailureClass {
  if (err instanceof PermanentEventError || isZodError(err)) return 'permanent';
  return 'transient';
}

/** The error code a failed handler leaves in DlqRecord.detailCode: the class's code, or null. */
export function eventErrorCode(err: unknown): string | null {
  if (err instanceof PermanentEventError || err instanceof RetriableEventError) return err.code;
  if (isZodError(err)) return 'COMMON_VALIDATION_FAILED';
  return null;
}
```

`v2/libs/bus/src/process-delivery.ts`:

```ts
// Steps 3–6 of the pull-consumer runner (docs/v2/contracts.md §3.3), written once and used by both MessageBus
// implementations (createNatsBus and InMemoryBus) and by both redrive responders, so they cannot drift.
import type { Scheduler, TimerHandle } from '@jeeta/kernel';
import { DlqRecordSchema, parseEvent, type DlqRecord, type EventEnvelope, type EventType, type ServiceName } from '@jeeta/contracts';
import { HANDLER_TIMEOUT_MS, MAX_DELIVER, WORKING_EVERY_MS, classifyEventError, eventErrorCode, nakDelayMs } from './delivery';
import type { DeadLetterHandler, DeliveryMeta, EventHandler, FailureClass } from './message-bus';

export type DeliveryOutcome =
  | { kind: 'ack'; skipped: boolean }
  | { kind: 'nak'; delayMs: number; detailCode: string | null }
  | { kind: 'dead-letter'; record: DlqRecord };

export interface ProcessDeliveryInput {
  /** The message body as received (the JSON of the whole envelope). */
  body: Uint8Array | string;
  meta: DeliveryMeta;
  service: ServiceName;        // the consuming service (DlqRecord.service)
  tenantId: string;            // configured TENANT_ID
  handler: EventHandler;
  scheduler: Scheduler;
  wallNowIso: () => string;
  classify?: (err: unknown) => FailureClass;
  /** Called every WORKING_EVERY_MS while the handler is pending (NATS: msg.working()). */
  onWorking?: () => void;
  /** Wraps the handler call (logging / metrics context); default: call it directly. */
  wrap?: <T>(event: EventEnvelope<EventType>, fn: () => Promise<T>) => Promise<T>;
}

class HandlerTimeout extends Error {
  constructor() {
    super(`event handler still pending after ${HANDLER_TIMEOUT_MS} ms`);
    this.name = 'HandlerTimeout';
  }
}

const decode = (body: Uint8Array | string): string => (typeof body === 'string' ? body : new TextDecoder().decode(body));

export async function processDelivery(input: ProcessDeliveryInput): Promise<DeliveryOutcome> {
  const { meta } = input;
  const deadLetter = (
    errorCode: DlqRecord['errorCode'],
    detailCode: string | null,
  ): DeliveryOutcome => ({
    kind: 'dead-letter',
    record: {
      source: 'runner', service: input.service, consumer: meta.consumer, stream: meta.stream, seq: meta.streamSeq,
      subject: meta.subject, errorCode, detailCode, deliveryCount: Math.max(meta.deliveryCount, 1), failedAt: input.wallNowIso(),
    },
  });

  // 3. parse: the whole envelope, then data against EVENTS[type]; then the tenant.
  let raw: unknown;
  try {
    raw = JSON.parse(decode(input.body));
  } catch {
    return deadLetter('SCHEMA_INVALID', null);
  }
  const parsed = parseEvent(raw);
  if (!parsed.ok) {
    const reason = (parsed.error.details as { reason?: unknown } | undefined)?.reason;
    return deadLetter(reason === 'UNKNOWN_TYPE' ? 'UNKNOWN_TYPE' : 'SCHEMA_INVALID', null);
  }
  const event = parsed.value;
  if (event.tenantId !== input.tenantId) return deadLetter('TENANT_MISMATCH', null);

  // 4. the handler, with working() every 10 s and a 60 s ceiling.
  const timers: TimerHandle[] = [];
  const arm = (): void => {
    if (input.onWorking === undefined) return;
    timers.push(input.scheduler.setTimeout(() => {
      input.onWorking?.();
      arm();
    }, WORKING_EVERY_MS));
  };
  arm();
  const timeout = new Promise<never>((_resolve, reject) => {
    timers.push(input.scheduler.setTimeout(() => reject(new HandlerTimeout()), HANDLER_TIMEOUT_MS));
  });
  const run = (): Promise<void | 'skip'> => input.handler(event, meta);
  try {
    const result = await Promise.race([input.wrap ? input.wrap(event, run) : run(), timeout]);
    return { kind: 'ack', skipped: result === 'skip' };            // 5. resolved → ack
  } catch (err) {
    // 6. classified failure
    if (err instanceof HandlerTimeout) return failTransient('HANDLER_TIMEOUT');
    const cls = (input.classify ?? classifyEventError)(err);
    const detail = eventErrorCode(err);
    if (cls === 'permanent') return deadLetter('PERMANENT', detail);
    return failTransient(detail);
  } finally {
    for (const t of timers) t.cancel();
  }

  function failTransient(detailCode: string | null): DeliveryOutcome {
    if (meta.deliveryCount >= MAX_DELIVER) return deadLetter('MAX_DELIVER', detailCode);
    return { kind: 'nak', delayMs: nakDelayMs(meta.deliveryCount), detailCode };
  }
}

/** The monitor--dlq delivery (B2): parse the record; ack it when unparsable (logged by the caller) or handled; nak
 *  with the normal schedule when the handler throws. Returns 'dropped' for an unparsable record. */
export async function processDeadLetterDelivery(input: {
  body: Uint8Array | string; meta: DeliveryMeta; handler: DeadLetterHandler;
}): Promise<{ kind: 'ack'; dropped: boolean } | { kind: 'nak'; delayMs: number }> {
  let record: DlqRecord;
  try {
    record = DlqRecordSchema.parse(JSON.parse(decode(input.body)));
  } catch {
    return { kind: 'ack', dropped: true };
  }
  try {
    await input.handler(record, input.meta);
    return { kind: 'ack', dropped: false };
  } catch {
    return { kind: 'nak', delayMs: nakDelayMs(input.meta.deliveryCount) };
  }
}
```

`v2/libs/bus/src/index.ts`:

```ts
// @jeeta/bus — the MessageBus / CommandBus ports, their types, the event-error classes, the delivery constants, the
// shared runner steps and the in-memory fake (docs/v2/contracts.md §3.3 with Contract addition B1 of plan 01b).
export type {
  BusSubscription, ConsumerSubscription, DeliveryMeta, FailureClass, EventHandler, ConsumeOptions, RpcCall, RpcHandler,
  PublishAck, KvEntry, StreamMessage, BusStatus, MessageBus, CallContext, CommandBus, DeadLetterHandler,
} from './message-bus';
export {
  NAK_DELAYS_MS, MAX_DELIVER, WORKING_EVERY_MS, HANDLER_TIMEOUT_MS, nakDelayMs, RetriableEventError, PermanentEventError,
  classifyEventError, eventErrorCode,
} from './delivery';
export type { DeliveryOutcome, ProcessDeliveryInput } from './process-delivery';
export { processDelivery, processDeadLetterDelivery } from './process-delivery';
```

Run: `pnpm --filter @jeeta/bus test`

Expected: `Tests: 9 passed, 9 total` — the nak schedule (1 s, 5 s, 30 s, 120 s, 600 s, repeating), a transient failure on delivery 20 dead-lettered as `MAX_DELIVER`, `SCHEMA_INVALID` / `UNKNOWN_TYPE` / `TENANT_MISMATCH` / `PERMANENT` records that parse with `DlqRecordSchema` and carry no payload, `HANDLER_TIMEOUT` at 60 s with `working()` every 10 s, `'skip'` acked as skipped, and an unparsable dead-letter record dropped rather than dead-lettered again.

Run: `pnpm build && pnpm typecheck && pnpm lint && pnpm arch`

Expected: silent gates; `✔ no dependency violations found (…)`.

- [ ] **Step 3: Commit**

```bash
cd ..
git add v2/tsconfig.json v2/tsconfig.build.json v2/pnpm-lock.yaml v2/libs/bus
git commit -m "feat(v2-bus): the MessageBus port, event-error classes and the shared runner steps"
cd v2
```

---

### Task 5: `InMemoryBus` — the in-memory MessageBus with the real admission, consumer and redrive semantics

Contracts §3.3 `InMemoryBus` / `InMemoryBusNetwork`: application and component tests of every later plan run on it, so it must refuse what the real bus refuses. Requests pass the one admission function `admitRequest` (§3.2) and the caller check of `RPC[subject].callers`; replies go through a JSON round trip and `replyEnvelopeSchema`; timeouts run on the given scheduler. `publishEvent` finds the stream of the subject (`STREAMS`), deduplicates by message id for two minutes (the JetStream duplicate window) and delivers to every consumer whose `CONSUMERS` filter matches; consumers run `processDelivery` of Task 4 with the gate re-checked every 1 000 ms, concurrency, the nak schedule on the scheduler and dead letters on `v2.sys.dlq.<service>`. The permission rules of the publisher table are applied too: core subjects (heartbeats, hops, the MAX_DELIVERIES advisory) are the monitor's to read, `v2.monitor.live` the gateway's, `readStreamMessage` only on a stream with a redrivable consumer of this service, and KV reads and writes follow `KV_READERS` / `KV_KEYS` with compare-and-set. Test helpers: `published()`, `hops()`, `dlq()`, `settle()`, `setConnected()`.

**Files:**
- Create: `v2/libs/bus/src/in-memory-bus.ts`
- Modify: `v2/libs/bus/src/index.ts`
- Test: `v2/libs/bus/src/in-memory-bus.spec.ts`

**Interfaces:**
- Consumes: Task 4 — `processDelivery`, `processDeadLetterDelivery`, `nakDelayMs`, the `MessageBus` types.
- Consumes: plan 01a — `@jeeta/contracts`: `admitRequest(subject, raw, ctx)`, `RPC`, `replyEnvelopeSchema(responseSchema)`, `STREAMS`, `CONSUMERS`, `KV_READERS`, `KV_KEYS`, `eventSubject`, `dlqSubject`, `heartbeatSubject`, `hopSubject`, `DlqRedriveRequestSchema`.
- Produces: `@jeeta/bus`: `class InMemoryBusNetwork { constructor() }`, `class InMemoryBus implements MessageBus { constructor(opts: { service: ServiceName; tenantId: string; clock: Clock; scheduler: Scheduler; network?: InMemoryBusNetwork }); published(); hops(); dlq(); settle(): Promise<void>; setConnected(connected: boolean): void }` (contracts §3.3).

- [ ] **Step 1: Write the failing test**

`v2/libs/bus/src/in-memory-bus.spec.ts`:

```ts
import { FakeClock, ok } from '@jeeta/kernel';
import type { DlqRecord, Heartbeat } from '@jeeta/contracts';
import { PermanentEventError, RetriableEventError } from './delivery';
import { InMemoryBus, InMemoryBusNetwork } from './in-memory-bus';
import type { RpcCall, RpcHandler } from './message-bus';
import { TENANT, fixtures } from '../test/fixtures';

describe('InMemoryBus', () => {
  let clock: FakeClock;
  let net: InMemoryBusNetwork;
  let bus: (service: 'agent' | 'conversation' | 'gateway' | 'monitor') => InMemoryBus;
  let f: ReturnType<typeof fixtures>;
  beforeEach(() => {
    clock = new FakeClock();
    net = new InMemoryBusNetwork();
    bus = (service) => new InMemoryBus({ service, tenantId: TENANT, clock, scheduler: clock, network: net });
    f = fixtures(clock);
  });

  describe('request / reply', () => {
    it('admits, runs the handler and validates the reply', async () => {
      const agent = bus('agent');
      const gateway = bus('gateway');
      await agent.handle('v2.agent.q.knowledge', () => Promise.resolve(ok({ docs: [] })));
      const reply = await gateway.request('v2.agent.q.knowledge', f.request('v2.agent.q.knowledge', { includeArchived: false }, f.operator()));
      expect(reply).toEqual({ ok: true, value: { docs: [] } });
    });

    it('refuses before the handler: stale step-up, a forged operator on a service subject, a passed deadline', async () => {
      const agent = bus('agent');
      const calls: RpcCall[] = [];
      const handler: RpcHandler<'v2.agent.cmd.delete-knowledge-doc'> = (_request, call) => {
        calls.push(call);
        return Promise.resolve(ok({ deleted: true as const }));
      };
      await agent.handle('v2.agent.cmd.delete-knowledge-doc', handler);
      const gateway = bus('gateway');
      const stale = await gateway.request('v2.agent.cmd.delete-knowledge-doc', f.request('v2.agent.cmd.delete-knowledge-doc', { docId: f.ids.next() }, f.operator(400)));
      expect(!stale.ok && stale.error.code).toBe('STEP_UP_REQUIRED');
      const late = await gateway.request('v2.agent.cmd.delete-knowledge-doc', f.request('v2.agent.cmd.delete-knowledge-doc', { docId: f.ids.next() }, f.operator(), { deadlineMs: -1 }));
      expect(!late.ok && late.error.code).toBe('COMMON_DEADLINE_PASSED');
      expect(calls).toHaveLength(0);
      const fresh = await gateway.request('v2.agent.cmd.delete-knowledge-doc', f.request('v2.agent.cmd.delete-knowledge-doc', { docId: f.ids.next() }, f.operator()));
      expect(fresh).toEqual({ ok: true, value: { deleted: true } });
      expect(calls[0]).toMatchObject({ stepUpAt: expect.any(Number) as number, command: { subject: 'v2.agent.cmd.delete-knowledge-doc' } });
    });

    it('answers BUS_UNAVAILABLE without a responder or a connection, COMMON_TIMEOUT when the responder is silent', async () => {
      const gateway = bus('gateway');
      const env = (): ReturnType<typeof f.request<'v2.agent.q.knowledge'>> => f.request('v2.agent.q.knowledge', { includeArchived: false }, f.operator());
      const none = await gateway.request('v2.agent.q.knowledge', env());
      expect(!none.ok && none.error.code).toBe('BUS_UNAVAILABLE');
      await bus('agent').handle('v2.agent.q.knowledge', () => new Promise(() => undefined));
      const slow = gateway.request('v2.agent.q.knowledge', env(), { timeoutMs: 500 });
      await clock.advance(500);
      const timedOut = await slow;
      expect(!timedOut.ok && timedOut.error.code).toBe('COMMON_TIMEOUT');
      gateway.setConnected(false);
      const down = await gateway.request('v2.agent.q.knowledge', env());
      expect(!down.ok && down.error.code).toBe('BUS_UNAVAILABLE');
    });

    it('refuses to serve another service\'s subject, synchronously', () => {
      expect(() => bus('agent').handle('v2.conversation.q.history', () => Promise.resolve(ok({} as never)))).toThrow('cannot serve');
    });
  });

  describe('consumers', () => {
    it('delivers, naks a transient failure on the schedule and redelivers', async () => {
      const agent = bus('agent');
      const seen: number[] = [];
      await agent.consume('agent--conversation', (_e, m) => {
        seen.push(m.deliveryCount);
        return m.deliveryCount === 1 ? Promise.reject(new RetriableEventError('DB_DOWN', 'x')) : Promise.resolve();
      });
      await bus('conversation').publishEvent(f.contactErased());
      await agent.settle();
      expect(seen).toEqual([1]);
      await clock.advance(999);
      expect(seen).toEqual([1]);
      await clock.advance(1);
      await agent.settle();
      expect(seen).toEqual([1, 2]);
    });

    it('stops pulling while the gate is closed (spec §6.3) and resumes when it opens', async () => {
      const agent = bus('agent');
      let dbUp = false;
      const handler = jest.fn(() => Promise.resolve());
      await agent.consume('agent--conversation', handler, { gate: () => dbUp });
      await bus('conversation').publishEvent(f.contactErased());
      await clock.advance(5000);
      expect(handler).not.toHaveBeenCalled();
      dbUp = true;
      await clock.advance(1000);
      await agent.settle();
      expect(handler).toHaveBeenCalledTimes(1);
    });

    it('dead-letters a permanent failure, shows it to the monitor and redrives it by sequence', async () => {
      const agent = bus('agent');
      const monitor = bus('monitor');
      let poisoned = true;
      const handled: string[] = [];
      await agent.consume('agent--conversation', (e) => {
        if (poisoned) return Promise.reject(new PermanentEventError('AGENT_ATTEMPT_NOT_FOUND', 'x'));
        if (handled.includes(e.id)) return Promise.resolve('skip' as const);
        handled.push(e.id);
        return Promise.resolve();
      });
      await agent.serveDlqRedrive();
      const records: DlqRecord[] = [];
      await monitor.consumeDeadLetters((r) => { records.push(r); return Promise.resolve(); });
      const ack = await bus('conversation').publishEvent(f.contactErased());
      await agent.settle();
      await monitor.settle();
      expect(records).toEqual([expect.objectContaining({ consumer: 'agent--conversation', stream: 'V2_CONVERSATION', seq: ack.seq, errorCode: 'PERMANENT' })]);
      expect(agent.dlq()).toHaveLength(1);
      poisoned = false;
      const redrive = (seq: number) => monitor.request('v2.agent.cmd.dlq-redrive', f.request('v2.agent.cmd.dlq-redrive', { stream: 'V2_CONVERSATION', seq }, { kind: 'system', id: 'monitor:dlq' }));
      expect(await redrive(ack.seq)).toEqual({ ok: true, value: { outcome: 'REDRIVEN', errorCode: null, detailCode: null } });
      expect(await redrive(ack.seq)).toEqual({ ok: true, value: { outcome: 'ALREADY_PROCESSED', errorCode: null, detailCode: null } });
      expect(await redrive(ack.seq + 99)).toEqual({ ok: true, value: { outcome: 'EXPIRED', errorCode: null, detailCode: null } });
      const noConsumer = await monitor.request('v2.agent.cmd.dlq-redrive', f.request('v2.agent.cmd.dlq-redrive', { stream: 'V2_MAIL', seq: 1 }, { kind: 'system', id: 'monitor:dlq' }));
      expect(noConsumer).toEqual({ ok: true, value: { outcome: 'NO_CONSUMER', errorCode: null, detailCode: null } });
    });

    it('deduplicates a republish with the same Nats-Msg-Id inside the 2-minute window', async () => {
      const conversation = bus('conversation');
      const event = f.contactErased();
      const first = await conversation.publishEvent(event);
      expect(await conversation.publishEvent(event)).toEqual({ ...first, duplicate: true });
      expect((await conversation.publishEvent(event, { msgId: `${event.id}:r1` })).duplicate).toBe(false);
    });
  });

  describe('KV and core subjects follow the generated permissions', () => {
    it('lets each key be written only by its writers and compares revisions', async () => {
      const conversation = bus('conversation');
      const agent = bus('agent');
      await expect(agent.kvPut('v2-control', 'aiMode', '{}')).rejects.toThrow('permission denied');
      const { revision } = await conversation.kvPut('v2-control', 'aiMode', '{"mode":"OFF"}', { previousRevision: 0 });
      await expect(conversation.kvPut('v2-control', 'aiMode', '{"mode":"ON"}', { previousRevision: revision + 5 })).rejects.toThrow('wrong last sequence');
      expect((await agent.kvGet('v2-control', 'aiMode'))?.value).toBe('{"mode":"OFF"}');
      await expect(agent.kvGet('v2-auth-jwks', 'jwks')).rejects.toThrow('permission denied');
      const polled: Array<string | null> = [];
      await agent.kvPoll('v2-control', 'aiMode', 1000, (e) => polled.push(e?.value ?? null));
      await conversation.kvPut('v2-control', 'aiMode', '{"mode":"ON"}');
      await clock.advance(1000);
      expect(polled).toEqual(['{"mode":"OFF"}', '{"mode":"ON"}']);
    });

    it('lets only the monitor see heartbeats, and a service publish only its own', async () => {
      await expect(bus('agent').subscribeHeartbeats(() => undefined)).rejects.toThrow('permission denied');
      const beats: Heartbeat[] = [];
      await bus('monitor').subscribeHeartbeats((h) => beats.push(h));
      const hb: Heartbeat = { service: 'agent', instance: 'h:1', version: '0', startedAt: clock.wallNowIso(), seq: 0, at: clock.wallNowIso(), checks: [] };
      bus('agent').publishHeartbeat(hb);
      bus('conversation').publishHeartbeat(hb);
      expect(beats).toEqual([hb]);
    });
  });
});
```

Run: `pnpm --filter @jeeta/bus test`

Expected: FAIL: `Cannot find module './in-memory-bus' from 'src/in-memory-bus.spec.ts'`.

- [ ] **Step 2: Implement it**

`v2/libs/bus/src/in-memory-bus.ts`:

```ts
// In-memory MessageBus for application and component tests (docs/v2/contracts.md §3.3). Same admission
// (admitRequest), same runner steps (processDelivery), the same NAK_DELAYS_MS on the given scheduler, the same DLQ
// records and redrive, the same KV grants and core-subject permissions as the generated NATS users (§5.7).
import { domainError, err, ok, type Clock, type Result, type Scheduler, type TimerHandle } from '@jeeta/kernel';
import {
  CONSUMERS, DlqRecordSchema, DlqRedriveRequestSchema, KV_KEYS, KV_READERS, RPC, STREAMS, STREAM_SETTINGS,
  admitRequest, dlqSubject, eventSubject, replyEnvelopeSchema,
  type AppError, type ConsumerDef, type ConsumerName, type DlqRecord, type DlqRedriveResponse, type EventEnvelope,
  type Heartbeat, type HopMark, type KvBucketName, type MaxDeliveriesAdvisory, type MonitorSnapshot, type RequestEnvelope,
  type RpcDef, type RpcRequest, type RpcResponse, type RpcSubject, type ServiceName, type StreamName,
} from '@jeeta/contracts';
import { processDeadLetterDelivery, processDelivery } from './process-delivery';
import type {
  BusStatus, BusSubscription, ConsumeOptions, ConsumerSubscription, DeadLetterHandler, DeliveryMeta, EventHandler, KvEntry, MessageBus,
  PublishAck, RpcHandler, StreamMessage,
} from './message-bus';

type RawReply = { ok: true; data: unknown } | { ok: false; error: AppError };
type Responder = (raw: unknown) => Promise<RawReply>;
interface StoredMsg { seq: number; subject: string; body: string; publishedAtMs: number; publishedAt: string }
interface Pending { seq: number; deliveryCount: number; dueAtMs: number; inFlight: boolean }
interface ConsumerState {
  def: ConsumerDef; queue: Pending[]; owner: InMemoryBus | null; handler: EventHandler | null; dlqHandler: DeadLetterHandler | null; opts: ConsumeOptions;
  timer: TimerHandle | null; lastPullOkAt: string | null;
}
interface KvValue { value: string; revision: number; createdAt: string }

/** Lets several InMemoryBus instances (one per service under test) share subjects, streams and KV. */
export class InMemoryBusNetwork {
  /** @internal */ readonly responders = new Map<string, Responder>();
  /** @internal */ readonly streams = new Map<StreamName, StoredMsg[]>();
  /** @internal */ readonly msgIds = new Map<string, { seq: number; atMs: number }>();
  /** @internal */ readonly consumers = new Map<ConsumerName, ConsumerState>(
    CONSUMERS.map((def) => [def.name, { def, queue: [], owner: null, handler: null, dlqHandler: null, opts: {}, timer: null, lastPullOkAt: null }]),
  );
  /** @internal */ readonly kv = new Map<string, KvValue>();
  /** @internal */ kvRevision = 0;
  /** @internal */ readonly heartbeatSubs = new Set<(h: Heartbeat) => void>();
  /** @internal */ readonly hopSubs = new Set<(m: HopMark) => void>();
  /** @internal */ readonly liveSubs = new Set<(s: MonitorSnapshot) => void>();
  /** @internal */ readonly advisorySubs = new Set<(a: MaxDeliveriesAdvisory) => void>();
  constructor() {
    for (const s of STREAMS) this.streams.set(s.name, []);
  }
}

const unavailable = (what: string): AppError => domainError('BUS_UNAVAILABLE', `bus not available: ${what}`, { retriable: true });
const streamOfSubject = (subject: string): StreamName | null => {
  for (const s of STREAMS) {
    for (const pattern of s.subjects) {
      const prefix = pattern.endsWith('.>') ? pattern.slice(0, -1) : pattern;
      if (pattern.endsWith('.>') ? subject.startsWith(prefix) : subject === pattern) return s.name;
    }
  }
  return null;
};

export class InMemoryBus implements MessageBus {
  private readonly service: ServiceName;
  private readonly tenantId: string;
  private readonly clock: Clock;
  private readonly scheduler: Scheduler;
  private readonly network: InMemoryBusNetwork;
  private connected = true;
  private since: string;
  private disconnectedSinceMs: number | null = null;
  private reconnects = 0;
  private readonly inFlight = new Set<Promise<unknown>>();
  private readonly publishedEvents: EventEnvelope[] = [];
  private readonly hopMarks: HopMark[] = [];
  private readonly dlqRecords: DlqRecord[] = [];
  private readonly mine = new Set<ConsumerName>();
  private closed = false;

  constructor(opts: { service: ServiceName; tenantId: string; clock: Clock; scheduler: Scheduler; network?: InMemoryBusNetwork }) {
    this.service = opts.service;
    this.tenantId = opts.tenantId;
    this.clock = opts.clock;
    this.scheduler = opts.scheduler;
    this.network = opts.network ?? new InMemoryBusNetwork();
    this.since = this.clock.wallNowIso();
  }

  // ── request / reply ────────────────────────────────────────────────────────────────────
  async request<S extends RpcSubject>(subject: S, envelope: RequestEnvelope<RpcRequest<S>>, opts?: { timeoutMs?: number }): Promise<Result<RpcResponse<S>, AppError>> {
    const def = (RPC as Readonly<Record<string, RpcDef>>)[subject];
    if (def === undefined) return err(domainError('COMMON_VALIDATION_FAILED', `unknown subject ${subject}`));
    if (!def.callers.includes(this.service)) return err(unavailable(`${this.service} may not publish ${subject}`));
    const checked = def.request.safeParse(envelope.data);
    if (!checked.success) return err(domainError('COMMON_VALIDATION_FAILED', 'request data failed its schema', { details: { issues: checked.error.issues } }));
    if (!this.connected) return err(unavailable('disconnected'));
    const responder = this.network.responders.get(subject);
    if (responder === undefined) return err(unavailable(`no responder for ${subject}`));
    const wire: unknown = JSON.parse(JSON.stringify(envelope));
    let timer: TimerHandle | null = null;
    const timeout = new Promise<'timeout'>((resolve) => {
      timer = this.scheduler.setTimeout(() => resolve('timeout'), opts?.timeoutMs ?? def.timeoutMs);
    });
    const reply = await this.track(Promise.race([responder(wire), timeout]));
    (timer as TimerHandle | null)?.cancel();
    if (reply === 'timeout') return err(domainError('COMMON_TIMEOUT', `no reply to ${subject} before the deadline`, { retriable: true }));
    if (!reply.ok) return err(reply.error);
    const data = def.response.safeParse(JSON.parse(JSON.stringify(reply.data)));
    if (!data.success) return err(domainError('COMMON_INTERNAL', `unparsable reply to ${subject}`, { retriable: true }));
    return ok(data.data as RpcResponse<S>);
  }

  handle<S extends RpcSubject>(subject: S, handler: RpcHandler<S>): Promise<BusSubscription> {
    const def = (RPC as Readonly<Record<string, RpcDef>>)[subject];
    if (def === undefined || def.service !== this.service) throw new Error(`${this.service} cannot serve ${subject}`);
    const responder: Responder = async (raw) => {
      const admitted = await admitRequest(subject, raw, { service: this.service, tenantId: this.tenantId, wallNowMs: this.clock.wallNow().getTime() });
      if (!admitted.ok) return { ok: false, error: admitted.error };
      let result: Result<RpcResponse<S>, AppError>;
      try {
        result = await handler(admitted.value.envelope, { command: admitted.value.command, stepUpAt: admitted.value.stepUpAt });
      } catch {
        return { ok: false, error: domainError('COMMON_INTERNAL', 'the handler failed', { retriable: true }) };
      }
      if (!result.ok) return { ok: false, error: result.error };
      const checked = replyEnvelopeSchema(def.response).safeParse({
        ok: true, requestId: admitted.value.envelope.id, service: this.service, repliedAt: this.clock.wallNowIso(), data: result.value,
      });
      if (!checked.success) return { ok: false, error: domainError('COMMON_INTERNAL', 'the reply failed its schema', { retriable: true }) };
      return { ok: true, data: result.value };
    };
    this.network.responders.set(subject, responder);
    return Promise.resolve(this.subscription(`handle:${subject}`, () => { this.network.responders.delete(subject); }));
  }

  serveDlqRedrive(): Promise<BusSubscription> {
    const subject = `v2.${this.service}.cmd.dlq-redrive` as RpcSubject;
    const def = (RPC as Readonly<Record<string, RpcDef>>)[subject];
    if (def === undefined) throw new Error(`${this.service} serves no dlq-redrive (it runs no redrivable consumer)`);
    const responder: Responder = async (raw) => {
      const admitted = await admitRequest(subject, raw, { service: this.service, tenantId: this.tenantId, wallNowMs: this.clock.wallNow().getTime() });
      if (!admitted.ok) return { ok: false, error: admitted.error };
      const req = DlqRedriveRequestSchema.parse(admitted.value.envelope.data);
      return { ok: true, data: await this.redrive(req.stream, req.seq) };
    };
    this.network.responders.set(subject, responder);
    return Promise.resolve(this.subscription(`dlq-redrive:${this.service}`, () => { this.network.responders.delete(subject); }));
  }

  private async redrive(stream: StreamName, seq: number): Promise<DlqRedriveResponse> {
    const state = [...this.mine].map((n) => this.network.consumers.get(n)).find((c) => c?.def.stream === stream);
    if (state === undefined || state.handler === null) return { outcome: 'NO_CONSUMER', errorCode: null, detailCode: null };
    const msg = await this.readStreamMessage(stream, seq);
    if (msg === null) return { outcome: 'EXPIRED', errorCode: null, detailCode: null };
    const meta: DeliveryMeta = { consumer: state.def.name, stream, streamSeq: seq, subject: msg.subject, deliveryCount: 0, redrive: true };
    const outcome = await processDelivery({
      body: msg.body, meta, service: this.service, tenantId: this.tenantId, handler: state.handler,
      scheduler: this.scheduler, wallNowIso: () => this.clock.wallNowIso(), classify: state.opts.classify,
    });
    if (outcome.kind === 'ack') return { outcome: outcome.skipped ? 'ALREADY_PROCESSED' : 'REDRIVEN', errorCode: null, detailCode: null };
    if (outcome.kind === 'nak') return { outcome: 'FAILED', errorCode: null, detailCode: outcome.detailCode };
    return { outcome: 'FAILED', errorCode: outcome.record.errorCode, detailCode: outcome.record.detailCode };
  }

  // ── events ─────────────────────────────────────────────────────────────────────────────
  publishEvent(event: EventEnvelope, opts?: { msgId?: string }): Promise<PublishAck> {
    if (!this.connected) return Promise.reject(new Error('bus not available: disconnected'));
    const subject = eventSubject(event.type, event.version);
    if (!subject.startsWith(`v2.${this.service}.evt.`)) return Promise.reject(new Error(`${this.service} may not publish ${subject}`));
    const ack = this.append(subject, JSON.stringify(event), opts?.msgId ?? event.id);
    if (!ack.duplicate) this.publishedEvents.push(event);
    return Promise.resolve(ack);
  }

  private append(subject: string, body: string, msgId: string): PublishAck {
    const stream = streamOfSubject(subject);
    if (stream === null) throw new Error(`no stream captures ${subject}`);
    const now = this.clock.monotonicMs();
    const seen = this.network.msgIds.get(`${stream}/${msgId}`);
    if (seen !== undefined && now - seen.atMs < STREAM_SETTINGS.duplicateWindowMs) return { stream, seq: seen.seq, duplicate: true };
    const messages = this.network.streams.get(stream) ?? [];
    const seq = messages.length + 1;
    messages.push({ seq, subject, body, publishedAtMs: now, publishedAt: this.clock.wallNowIso() });
    this.network.streams.set(stream, messages);
    this.network.msgIds.set(`${stream}/${msgId}`, { seq, atMs: now });
    for (const state of this.network.consumers.values()) {
      if (state.def.stream !== stream || !state.def.filterSubjects.some((f) => f === subject || (f.endsWith('.>') && subject.startsWith(f.slice(0, -1))))) continue;
      state.queue.push({ seq, deliveryCount: 0, dueAtMs: now, inFlight: false });
      state.owner?.pump(state);
    }
    return { stream, seq, duplicate: false };
  }

  consume(consumer: ConsumerName, handler: EventHandler, opts: ConsumeOptions = {}): Promise<ConsumerSubscription> {
    if (consumer === 'monitor--dlq') throw new Error('monitor--dlq carries DlqRecords: use consumeDeadLetters()');
    return this.attach(consumer, opts, (state) => { state.handler = handler; });
  }

  consumeDeadLetters(handler: DeadLetterHandler, opts: { gate?: () => boolean } = {}): Promise<ConsumerSubscription> {
    return this.attach('monitor--dlq', opts, (state) => { state.dlqHandler = handler; });
  }

  private attach(consumer: ConsumerName, opts: ConsumeOptions, bind: (state: ConsumerState) => void): Promise<ConsumerSubscription> {
    const state = this.network.consumers.get(consumer);
    if (state === undefined || state.def.service !== this.service) throw new Error(`${this.service} cannot consume ${consumer}`);
    state.owner = this;
    bind(state);
    state.opts = opts;
    this.mine.add(consumer);
    const sub: ConsumerSubscription = {
      name: `consume:${consumer}`,
      stop: () => {
        state.owner = null;
        state.handler = null;
        state.dlqHandler = null;
        state.timer?.cancel();
        this.mine.delete(consumer);
        return Promise.resolve();
      },
      lastPullOkAt: () => state.lastPullOkAt,
      pending: () => Promise.resolve(this.connected ? state.queue.filter((p) => !p.inFlight).length : null),
    };
    this.pump(state);
    return Promise.resolve(sub);
  }

  /** @internal Runs due deliveries of one consumer (gate, concurrency, nak schedule). */
  pump(state: ConsumerState): void {
    if (state.owner !== this || (state.handler === null && state.dlqHandler === null) || this.closed) return;
    if (!this.connected || (state.opts.gate !== undefined && !state.opts.gate())) {
      this.recheck(state, 1000);
      return;
    }
    state.lastPullOkAt = this.clock.wallNowIso();
    const now = this.clock.monotonicMs();
    const limit = Math.min(Math.max(state.opts.concurrency ?? 1, 1), 16);
    const running = state.queue.filter((p) => p.inFlight).length;
    const due = state.queue.filter((p) => !p.inFlight && p.dueAtMs <= now).slice(0, Math.max(limit - running, 0));
    for (const p of due) this.deliver(state, p);
    const next = state.queue.filter((p) => !p.inFlight && p.dueAtMs > now).map((p) => p.dueAtMs - now);
    if (next.length > 0) this.recheck(state, Math.min(...next));
  }

  private recheck(state: ConsumerState, ms: number): void {
    state.timer?.cancel();
    state.timer = this.scheduler.setTimeout(() => {
      state.timer = null;
      this.pump(state);
    }, ms);
  }

  private deliver(state: ConsumerState, p: Pending): void {
    const msg = this.network.streams.get(state.def.stream)?.[p.seq - 1];
    if (msg === undefined) return;
    p.inFlight = true;
    p.deliveryCount += 1;
    const meta: DeliveryMeta = { consumer: state.def.name, stream: state.def.stream, streamSeq: p.seq, subject: msg.subject, deliveryCount: p.deliveryCount, redrive: false };
    const settle = (outcome: { kind: 'ack' | 'nak' | 'dead-letter'; delayMs?: number; record?: DlqRecord }): void => {
      p.inFlight = false;
      if (outcome.kind === 'nak') {
        p.dueAtMs = this.clock.monotonicMs() + (outcome.delayMs ?? 0);
      } else {
        state.queue.splice(state.queue.indexOf(p), 1);
        if (outcome.kind === 'dead-letter' && outcome.record !== undefined) {
          const record = DlqRecordSchema.parse(outcome.record);
          this.dlqRecords.push(record);
          this.append(dlqSubject(this.service), JSON.stringify(record), `${state.def.name}:${p.seq}`);
        }
      }
      this.pump(state);
    };
    if (state.dlqHandler !== null) {
      void this.track(processDeadLetterDelivery({ body: msg.body, meta, handler: state.dlqHandler }).then(settle));
      return;
    }
    if (state.handler === null) return;
    void this.track(processDelivery({
      body: msg.body, meta, service: this.service, tenantId: this.tenantId, handler: state.handler, scheduler: this.scheduler,
      wallNowIso: () => this.clock.wallNowIso(), classify: state.opts.classify,
    }).then(settle));
  }

  readStreamMessage(stream: StreamName, seq: number): Promise<StreamMessage | null> {
    const granted = CONSUMERS.some((c) => c.service === this.service && c.stream === stream && c.redrivable);
    if (!granted) return Promise.reject(new Error(`permission denied: ${this.service} may not read ${stream} by sequence`));
    if (!this.connected) return Promise.reject(new Error('bus not available: disconnected'));
    const msg = this.network.streams.get(stream)?.[seq - 1];
    if (msg === undefined || this.clock.monotonicMs() - msg.publishedAtMs > STREAM_SETTINGS.maxAgeMs) return Promise.resolve(null);
    return Promise.resolve({ stream, seq, subject: msg.subject, publishedAt: msg.publishedAt, body: new TextEncoder().encode(msg.body) });
  }

  // ── core subjects ──────────────────────────────────────────────────────────────────────
  publishHeartbeat(heartbeat: Heartbeat): void {
    if (!this.connected || heartbeat.service !== this.service) return;
    for (const h of this.network.heartbeatSubs) h(heartbeat);
  }
  subscribeHeartbeats(handler: (heartbeat: Heartbeat) => void): Promise<BusSubscription> {
    return this.coreSub('monitor', 'heartbeats', this.network.heartbeatSubs, handler);
  }
  publishHop(mark: HopMark): void {
    if (mark.service !== this.service) return;
    this.hopMarks.push(mark);
    if (!this.connected) return;
    for (const h of this.network.hopSubs) h(mark);
  }
  subscribeHops(handler: (mark: HopMark) => void): Promise<BusSubscription> {
    return this.coreSub('monitor', 'hops', this.network.hopSubs, handler);
  }
  publishLive(snapshot: MonitorSnapshot): void {
    if (this.service !== 'monitor' || !this.connected) return;
    for (const h of this.network.liveSubs) h(snapshot);
  }
  subscribeLive(handler: (snapshot: MonitorSnapshot) => void): Promise<BusSubscription> {
    return this.coreSub('gateway', 'live', this.network.liveSubs, handler);
  }
  subscribeMaxDeliveries(handler: (advisory: MaxDeliveriesAdvisory) => void): Promise<BusSubscription> {
    return this.coreSub('monitor', 'max-deliveries', this.network.advisorySubs, handler);
  }
  private coreSub<T>(only: ServiceName, what: string, set: Set<(v: T) => void>, handler: (v: T) => void): Promise<BusSubscription> {
    if (this.service !== only) return Promise.reject(new Error(`permission denied: only ${only} subscribes to ${what}`));
    set.add(handler);
    return Promise.resolve(this.subscription(`${what}:${this.service}`, () => { set.delete(handler); }));
  }

  // ── KV ─────────────────────────────────────────────────────────────────────────────────
  kvGet(bucket: KvBucketName, key: string): Promise<KvEntry | null> {
    if (!(KV_READERS[bucket] as readonly string[]).includes(this.service)) return Promise.reject(new Error(`permission denied: ${this.service} may not read ${bucket}`));
    if (!this.connected) return Promise.reject(new Error('bus not available: disconnected'));
    const v = this.network.kv.get(`${bucket}/${key}`);
    return Promise.resolve(v === undefined ? null : { key, value: v.value, revision: v.revision, createdAt: v.createdAt });
  }
  kvPut(bucket: KvBucketName, key: string, value: string, opts?: { previousRevision?: number }): Promise<{ revision: number }> {
    const def = KV_KEYS.find((k) => k.bucket === bucket && k.key === key);
    if (def === undefined || !(def.writers as readonly string[]).includes(this.service)) return Promise.reject(new Error(`permission denied: ${this.service} may not write ${bucket}.${key}`));
    if (!this.connected) return Promise.reject(new Error('bus not available: disconnected'));
    const current = this.network.kv.get(`${bucket}/${key}`);
    if (opts?.previousRevision !== undefined && (current?.revision ?? 0) !== opts.previousRevision) {
      return Promise.reject(new Error(`wrong last sequence: ${current?.revision ?? 0}`));
    }
    this.network.kvRevision += 1;
    const revision = this.network.kvRevision;
    this.network.kv.set(`${bucket}/${key}`, { value, revision, createdAt: this.clock.wallNowIso() });
    return Promise.resolve({ revision });
  }
  async kvPoll(bucket: KvBucketName, key: string, everyMs: number, handler: (entry: KvEntry | null) => void): Promise<BusSubscription> {
    let last: number | null = -1;
    let stopped = false;
    let timer: TimerHandle | null = null;
    const tick = async (): Promise<void> => {
      try {
        const entry = await this.kvGet(bucket, key);
        const revision = entry?.revision ?? null;
        if (revision !== last) {
          last = revision;
          handler(entry);
        }
      } catch {
        // a failed read keeps the last value; retried at the next tick
      }
      if (!stopped) timer = this.scheduler.setTimeout(() => { void tick(); }, everyMs);
    };
    await tick();
    return this.subscription(`kv:${bucket}.${key}`, () => {
      stopped = true;
      timer?.cancel();
    });
  }

  // ── status and lifecycle ───────────────────────────────────────────────────────────────
  status(): BusStatus {
    return {
      connected: this.connected, since: this.since, disconnectedSinceMs: this.disconnectedSinceMs,
      reconnects: this.reconnects, lastError: null, server: 'memory',
    };
  }
  async close(): Promise<void> {
    this.closed = true;
    for (const name of this.mine) {
      const state = this.network.consumers.get(name);
      if (state !== undefined) {
        state.owner = null;
        state.handler = null;
        state.dlqHandler = null;
        state.timer?.cancel();
      }
    }
    this.mine.clear();
    await this.settle();
  }

  // ── test helpers ───────────────────────────────────────────────────────────────────────
  published(): ReadonlyArray<EventEnvelope> { return this.publishedEvents; }
  hops(): ReadonlyArray<HopMark> { return this.hopMarks; }
  dlq(): ReadonlyArray<DlqRecord> { return this.dlqRecords; }
  /** Resolves when every queued delivery that is due now (including naks already due) has been handled. */
  async settle(): Promise<void> {
    for (let i = 0; i < 1000; i += 1) {
      if (this.inFlight.size === 0) {
        await Promise.resolve();
        if (this.inFlight.size === 0) return;
      }
      await Promise.allSettled([...this.inFlight]);
    }
    throw new Error('InMemoryBus.settle: deliveries keep arriving');
  }
  /** false → request() answers BUS_UNAVAILABLE, publishEvent/kvGet reject, status().connected = false. */
  setConnected(connected: boolean): void {
    if (connected === this.connected) return;
    this.connected = connected;
    this.since = this.clock.wallNowIso();
    this.disconnectedSinceMs = connected ? null : this.clock.monotonicMs();
    if (connected) {
      this.reconnects += 1;
      for (const name of this.mine) {
        const state = this.network.consumers.get(name);
        if (state !== undefined) this.pump(state);
      }
    }
  }

  private track<T>(p: Promise<T>): Promise<T> {
    this.inFlight.add(p);
    void p.finally(() => this.inFlight.delete(p)).catch(() => undefined);
    return p;
  }
  private subscription(name: string, stop: () => void): BusSubscription {
    return { name, stop: () => { stop(); return Promise.resolve(); } };
  }
}
```

In `v2/libs/bus/src/index.ts`, replace

```ts
export { processDelivery, processDeadLetterDelivery } from './process-delivery';
```

with

```ts
export { processDelivery, processDeadLetterDelivery } from './process-delivery';
export { InMemoryBus, InMemoryBusNetwork } from './in-memory-bus';
```

Run: `pnpm --filter @jeeta/bus test`

Expected: `Tests: 19 passed, 19 total`.

Run: `pnpm build && pnpm typecheck && pnpm lint && pnpm arch`

Expected: silent gates; `✔ no dependency violations found (…)`.

- [ ] **Step 3: Commit**

```bash
cd ..
git add v2/libs/bus
git commit -m "feat(v2-bus): in-memory bus with the real admission, consumer and redrive rules"
cd v2
```

---

### Task 6: `@jeeta/persistence` — the ports, their in-memory fakes and ONE contract suite per port

Spec §6.3 ("Outbox", "Inbox", "Komut kaydı"), §10.1 (audit log: append-only, ids only), §11.3 (retention), §13.1 ("her depo portunun tek bir sözleşme süiti vardır; bellek içi sahte ve Postgres bağdaştırıcısı aynı süiti geçer") and contracts §3.4. The ports are framework-free interfaces; the fakes have the Postgres adapters' semantics, including rollback: every fake write registers its undo on the in-memory transaction, and `onRollback(tx, undo)` lets a service's own fake of its own port take part in the same rollback (Contract addition B3; Task 15 uses it). `assertAuditDetail` is the one implementation of the audit-detail rule (no string over 120 characters, no `@`), used by both audit logs.

The port contract suites are written here, once, as functions of a subject (`persistence.cases.ts`): this task runs them against the fakes; Task 8 runs the very same functions against Postgres. They live in `v2/tests/libs-contract` (Contract addition B8).

**Files:**
- Create: `v2/libs/persistence/{package.json,tsconfig.json,tsconfig.build.json,jest.config.cjs}`
- Create: `v2/libs/persistence/src/tx.ts`, `retention.ts`, `ports.ts`, `fakes.ts`, `index.ts`
- Test: `v2/libs/persistence/src/ports.spec.ts`
- Test: `v2/tests/libs-contract/test/persistence.cases.ts`, `memory-subject.ts`, `persistence.memory.spec.ts`; `v2/tests/libs-contract/jest.config.cjs`
- Modify: `v2/tests/libs-contract/{package.json,tsconfig.json}`, `v2/tsconfig.json`, `v2/tsconfig.build.json`

**Interfaces:**
- Consumes: plan 01a — `@jeeta/kernel`: `Clock`, `IdGenerator`, `Scheduler`, `DomainError`, `domainError`, `FakeClock`, `SystemClock`, `UuidV7Generator`, `RealScheduler`; `@jeeta/contracts`: `Actor`, `CommandCall`, `EventEnvelope`, `EventType`, `parseEvent`, `eventSubjectOf`, `makeEvent`, `DEFAULT_TENANT_ID`; `@jeeta/test-kit`: `describeRepositoryContract(name, factories, cases)`.
- Produces: `@jeeta/persistence` (contracts §3.4): `type TxHandle`; `DedupeKey`, `CommandKey`, `UowOutcome<T>`, `UnitOfWork`, `class AbortUnitOfWork(error: DomainError)`, `ConsumedEvents`, `StoredCommand`, `ProcessedCommands`, `OutboxRow`, `OutboxStats`, `RelayPublishResult`, `RequeueResult`, `OutboxStore`, `EventSink`, `NewJob`, `JobQueue`, `JobRecord`, `JobResult`, `JobHandler`, `JobStats`, `ExclusiveLock`, `AuditEntry`, `AuditLog`; the five `*_RETENTION_MS` constants.
- Produces: The fakes: `InMemoryUnitOfWork(deps?: { consumed?; processed?; clock? })` (+ `consumed()`), `InMemoryConsumedEvents`, `InMemoryProcessedCommands`, `InMemoryOutboxStore` (+ `rows()`), `InMemoryJobQueue(deps: { ids })` (+ `pending(kind?)`), `InMemoryExclusiveLock(deps?: { scheduler? })`, `InMemoryAuditLog` (+ `entries()`), `RecordingEventSink` (+ `events()`, `ofType()`, `clear()`).
- Produces: Contract addition B3: `assertAuditDetail(detail): void`, `onRollback(tx: TxHandle, undo: () => void): void`, the optional `scheduler` of `InMemoryExclusiveLock` (its `timeoutMs` abort runs on it).
- Produces: `v2/tests/libs-contract/test/persistence.cases.ts`: `interface PersistenceSubject { uow; consumed; processed; outbox; sink; jobs; lock; audit; pendingJobs(kind); auditCount() }` and `unitOfWorkCases`, `outboxCases`, `jobQueueCases`, `exclusiveLockCases`, `auditLogCases` (each `(s: () => PersistenceSubject) => void`).

- [ ] **Step 1: Write the failing tests (with the package scaffold)**

`v2/libs/persistence/package.json`:

```json
{
  "name": "@jeeta/persistence",
  "version": "0.0.0",
  "private": true,
  "main": "./dist/index.js",
  "types": "./dist/index.d.ts",
  "exports": {
    ".": {
      "@jeeta/source": "./src/index.ts",
      "types": "./dist/index.d.ts",
      "default": "./dist/index.js"
    }
  },
  "files": [
    "dist"
  ],
  "scripts": {
    "test": "jest --config jest.config.cjs"
  },
  "dependencies": {
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*"
  }
}
```

`v2/libs/persistence/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/persistence.tsbuildinfo",
    "lib": ["es2023", "dom"],
    "types": ["jest"]
  },
  "include": ["src/**/*.ts", "test/**/*.ts"],
  "references": [{ "path": "../kernel/tsconfig.build.json" }, { "path": "../contracts/tsconfig.build.json" }]
}
```

`v2/libs/persistence/tsconfig.build.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "rootDir": "src",
    "outDir": "dist",
    "tsBuildInfoFile": "dist/.tsbuildinfo",
    "lib": ["es2023", "dom"],
    "types": []
  },
  "include": ["src/**/*.ts"],
  "exclude": ["src/**/*.spec.ts"],
  "references": [{ "path": "../kernel/tsconfig.build.json" }, { "path": "../contracts/tsconfig.build.json" }]
}
```

`v2/libs/persistence/jest.config.cjs`:

```js
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'persistence',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts'],
};
```

`v2/libs/persistence/src/ports.spec.ts`:

```ts
import { domainError } from '@jeeta/kernel';
import { AbortUnitOfWork, assertAuditDetail } from './ports';
import { newMemoryTx, onRollback, type TxHandle } from './tx';

describe('assertAuditDetail (spec §10.1: ids, codes, counts and booleans only)', () => {
  it('accepts codes, counts, booleans and null, and refuses long text or an address without echoing the value', () => {
    expect(() => assertAuditDetail({ code: 'ERASURE_APPLIED', deleted: 3, stepUp: true, note: null })).not.toThrow();
    expect(() => assertAuditDetail(null)).not.toThrow();
    expect(() => assertAuditDetail({ text: 'x'.repeat(121) })).toThrow('audit detail text: string longer than 120 characters');
    expect(() => assertAuditDetail({ who: 'someone@example.com' })).toThrow(/^audit detail who: looks like an address$/);
  });
});

describe('AbortUnitOfWork and onRollback', () => {
  it('carries the domain error; onRollback registers on an in-memory transaction and ignores any other handle', () => {
    const e = new AbortUnitOfWork(domainError('AGENT_KNOWLEDGE_DOC_NOT_FOUND', 'gone'));
    expect([e.name, e.message, e.domainError.code]).toEqual(['AbortUnitOfWork', 'gone', 'AGENT_KNOWLEDGE_DOC_NOT_FOUND']);
    const tx = newMemoryTx();
    const undone: string[] = [];
    onRollback(tx, () => undone.push('a'));
    for (const undo of tx.undo.reverse()) undo();
    expect(undone).toEqual(['a']);
    expect(() => onRollback({ sql: {} } as unknown as TxHandle, () => undone.push('b'))).not.toThrow();
    expect(undone).toEqual(['a']);
  });
});
```

The port suites, as functions of a subject, and their in-memory run:

`v2/tests/libs-contract/test/persistence.cases.ts`:

```ts
// ONE contract suite per persistence port (spec §13.1), run against the in-memory fakes (persistence.memory.spec.ts)
// and the Postgres adapters (persistence.pg.contract.spec.ts).
import { SystemClock, UuidV7Generator, domainError } from '@jeeta/kernel';
import { DEFAULT_TENANT_ID, makeEvent, type EventEnvelope } from '@jeeta/contracts';
import {
  AbortUnitOfWork,
  type AuditLog, type ConsumedEvents, type EventSink, type ExclusiveLock, type JobQueue, type OutboxRow, type OutboxStore,
  type ProcessedCommands, type UnitOfWork,
} from '@jeeta/persistence';

export interface PersistenceSubject {
  uow: UnitOfWork; consumed: ConsumedEvents; processed: ProcessedCommands; outbox: OutboxStore; sink: EventSink;
  jobs: JobQueue; lock: ExclusiveLock; audit: AuditLog;
  /** Test-only reads the ports do not offer. */
  pendingJobs(kind: string): Promise<Array<{ id: string; payload: Record<string, unknown>; runAt: Date }>>;
  auditCount(): Promise<number>;
}

const TENANT = DEFAULT_TENANT_ID;
const ids = new UuidV7Generator(new SystemClock());
const event = (): EventEnvelope<'agent.erasure-completed'> => makeEvent('agent.erasure-completed', { erasureId: ids.next(), service: 'agent', deletedAttempts: 1 }, {
  id: ids.next(), occurredAt: new Date().toISOString(), tenantId: TENANT, correlationId: ids.next(), causationId: null, actor: { kind: 'service', id: 'agent' },
});
const dedupe = () => ({ tenantId: TENANT, consumer: 'agent--conversation', eventId: ids.next(), eventType: 'conversation.contact-erased' });
const command = (requestHash = 'h1') => ({ tenantId: TENANT, subject: 'v2.agent.cmd.delete-knowledge-doc', idempotencyKey: ids.next(), requestHash });
const ok = (): Promise<{ streamSeq: number }> => Promise.resolve({ streamSeq: 1 });

export function unitOfWorkCases(s: () => PersistenceSubject): void {
  it('claims an event once: the second delivery is a duplicate and fn does not run', async () => {
    const key = dedupe();
    expect(await s().uow.run(() => Promise.resolve(1), { dedupe: key })).toEqual({ kind: 'ran', value: 1 });
    const fn = jest.fn(() => Promise.resolve(2));
    expect(await s().uow.run(fn, { dedupe: key })).toEqual({ kind: 'duplicate-event' });
    expect(fn).not.toHaveBeenCalled();
  });

  it('rolls the claim and every write back when fn throws', async () => {
    const key = dedupe();
    await expect(s().uow.run(async (tx) => {
      await s().sink.emit(tx, [event()]);
      throw new Error('handler failed');
    }, { dedupe: key })).rejects.toThrow('handler failed');
    expect((await s().outbox.stats(new Date())).pending).toBe(0);
    expect((await s().uow.run(() => Promise.resolve('again'), { dedupe: key })).kind).toBe('ran');
  });

  it('records a command with its effect, replays it for the same hash and refuses another hash', async () => {
    const key = command('h1');
    const first = await s().uow.run(async (tx) => {
      await s().sink.emit(tx, [event()]);
      return { deleted: true };
    }, { command: { ...key, responseOf: (v) => v } });
    expect(first).toEqual({ kind: 'ran', value: { deleted: true } });
    const again = await s().uow.run(() => Promise.resolve({ deleted: false }), { command: { ...key, responseOf: (v) => v } });
    expect(again.kind === 'replayed-command' && again.response).toEqual({ deleted: true });
    expect((await s().uow.run(() => Promise.resolve(0), { command: { ...key, requestHash: 'h2', responseOf: (v) => v } })).kind).toBe('idempotency-mismatch');
    expect((await s().outbox.stats(new Date())).pending).toBe(1);
  });

  it('a business refusal (AbortUnitOfWork) records nothing, so a repeat is evaluated again', async () => {
    const key = command();
    const refused = await s().uow.run(async (tx) => {
      await s().sink.emit(tx, [event()]);
      throw new AbortUnitOfWork(domainError('AGENT_KNOWLEDGE_DOC_NOT_FOUND', 'no such doc'));
    }, { command: { ...key, responseOf: () => null } });
    expect(refused.kind === 'aborted' && refused.error.code).toBe('AGENT_KNOWLEDGE_DOC_NOT_FOUND');
    expect((await s().outbox.stats(new Date())).pending).toBe(0);
    expect((await s().uow.run(() => Promise.resolve('ran'), { command: { ...key, responseOf: (v) => v } })).kind).toBe('ran');
  });

  it('two concurrent runs of one new command key: one runs, the other replays it', async () => {
    const key = command();
    const outcomes = await Promise.all([1, 2].map((n) => s().uow.run(() => Promise.resolve(n), { command: { ...key, responseOf: (v) => v } })));
    expect(outcomes.map((o) => o.kind).sort()).toEqual(['ran', 'replayed-command']);
  });

  it('prunes claims and command records older than the cut-off, per tenant', async () => {
    await s().uow.run(() => Promise.resolve(0), { dedupe: dedupe(), command: { ...command(), responseOf: () => 0 } });
    const future = new Date(Date.now() + 60_000);
    expect(await s().consumed.prune(TENANT, future)).toBeGreaterThanOrEqual(1);
    expect(await s().processed.prune(TENANT, future)).toBeGreaterThanOrEqual(1);
    expect(await s().consumed.prune('01900000-0000-7000-8000-0000000000ff', future)).toBe(0);
  });
}

export function outboxCases(s: () => PersistenceSubject): void {
  const append = (events: EventEnvelope<'agent.erasure-completed'>[], keys?: Array<string | null>) =>
    s().uow.run((tx) => s().outbox.append(tx, events, keys ? { idempotencyKeys: keys } : undefined));

  it('appends once per (tenant, idempotencyKey) and refuses an invalid envelope', async () => {
    await append([event(), event()], ['k-1', 'k-1']);
    expect((await s().outbox.stats(new Date())).pending).toBe(1);
    const bad = { ...event(), data: { erasureId: 'not-a-uuid' } } as unknown as EventEnvelope<'agent.erasure-completed'>;
    await expect(append([bad])).rejects.toThrow();
  });

  it('relays due rows in id order and marks them dispatched', async () => {
    const [a, b] = [event(), event()];
    await append([a, b]);
    const seen: string[] = [];
    const r = await s().outbox.relayBatch(10, new Date(Date.now() + 1000), (row) => { seen.push(row.id); return ok().then((x) => ({ ok: true as const, ...x })); }, () => 1000);
    expect(r).toEqual({ published: 2, failed: 0 });
    expect(seen).toEqual([a.id, b.id].sort());
    expect((await s().outbox.stats(new Date())).pending).toBe(0);
  });

  it('stops at the first failed publish and backs that row off', async () => {
    await append([event(), event()]);
    const now = new Date(Date.now() + 1000);
    expect(await s().outbox.relayBatch(10, now, () => Promise.resolve({ ok: false, error: 'bus down' }), (n) => n * 60_000)).toEqual({ published: 0, failed: 1 });
    const later = await s().outbox.relayBatch(10, new Date(now.getTime() + 1000), (row) => Promise.resolve({ ok: true, streamSeq: row.attempts }), () => 0);
    expect(later.published).toBe(1);                      // the failed row waits for its back-off (60 s)
    const rows: OutboxRow[] = [];
    await s().outbox.relayBatch(10, new Date(now.getTime() + 61_000), (row) => { rows.push(row); return Promise.resolve({ ok: true, streamSeq: 9 }); }, () => 0);
    expect(rows.map((r) => [r.attempts, r.lastError])).toEqual([[1, 'bus down']]);
  });

  it('requeues a dispatched row for a source-ledger republish', async () => {
    const e = event();
    await append([e]);
    expect(await s().outbox.requeue(null, TENANT, e.id, new Date())).toEqual({ result: 'still-queued' });
    await s().outbox.relayBatch(10, new Date(Date.now() + 1000), () => Promise.resolve({ ok: true, streamSeq: 1 }), () => 0);
    expect(await s().outbox.requeue(null, TENANT, e.id, new Date())).toEqual({ result: 'requeued', republishNo: 1 });
    const republished: OutboxRow[] = [];
    await s().outbox.relayBatch(10, new Date(Date.now() + 1000), (row) => { republished.push(row); return Promise.resolve({ ok: true, streamSeq: 2 }); }, () => 0);
    expect(republished.map((r) => [r.id, r.republishNo, r.envelope.id])).toEqual([[e.id, 1, e.id]]);
    expect(await s().outbox.requeue(null, TENANT, ids.next(), new Date())).toEqual({ result: 'missing' });
  });

  it('prunes dispatched rows and reports the oldest pending age', async () => {
    await append([event()]);
    const stats = await s().outbox.stats(new Date(Date.now() + 5000));
    expect(stats.pending).toBe(1);
    expect(stats.oldestPendingAgeMs).toBeGreaterThanOrEqual(4000);
    await s().outbox.relayBatch(10, new Date(Date.now() + 1000), () => Promise.resolve({ ok: true, streamSeq: 1 }), () => 0);
    expect(await s().outbox.prune(new Date(Date.now() + 60_000))).toBe(1);
  });

  it('two relays at once never publish the same row twice (SKIP LOCKED)', async () => {
    await append([event(), event(), event()]);
    const published: string[] = [];
    const slow = (row: OutboxRow) => new Promise<{ ok: true; streamSeq: number }>((resolve) => { published.push(row.id); setTimeout(() => resolve({ ok: true, streamSeq: 1 }), 50); });
    const now = new Date(Date.now() + 1000);
    await Promise.all([s().outbox.relayBatch(10, now, slow, () => 0), s().outbox.relayBatch(10, now, slow, () => 0)]);
    expect(new Set(published).size).toBe(published.length);
    expect(published).toHaveLength(3);
  });
}

export function jobQueueCases(s: () => PersistenceSubject): void {
  const job = (dedupKey?: string, onDuplicate?: 'keep' | 'replace', payload: Record<string, unknown> = { n: 1 }) => ({
    tenantId: TENANT, kind: 'agent.run-attempt', runAt: new Date(Date.now() + 60_000), payload, ...(dedupKey ? { dedupKey } : {}), ...(onDuplicate ? { onDuplicate } : {}),
  });
  it('collapses a pending job with the same dedup key, keeping or replacing it', async () => {
    const first = await s().jobs.enqueue(null, job('d-1'));
    expect(first.deduplicated).toBe(false);
    expect(await s().jobs.enqueue(null, job('d-1', 'keep', { n: 2 }))).toEqual({ id: first.id, deduplicated: true });
    expect((await s().pendingJobs('agent.run-attempt')).map((j) => j.payload)).toEqual([{ n: 1 }]);
    expect(await s().jobs.enqueue(null, job('d-1', 'replace', { n: 3 }))).toEqual({ id: first.id, deduplicated: true });
    expect((await s().pendingJobs('agent.run-attempt')).map((j) => j.payload)).toEqual([{ n: 3 }]);
    expect((await s().jobs.enqueue(null, job())).deduplicated).toBe(false);
  });
  it('cancels the pending job of a dedup key, after which the key is free again', async () => {
    await s().jobs.enqueue(null, job('d-2'));
    expect(await s().jobs.cancel(null, TENANT, 'agent.run-attempt', 'd-2')).toBe(1);
    expect((await s().jobs.enqueue(null, job('d-2'))).deduplicated).toBe(false);
  });
  it('refuses a kind outside JOB_KIND_RE and an enqueue rolled back with its transaction', async () => {
    await expect(s().jobs.enqueue(null, { ...job(), kind: 'gateway.nope' })).rejects.toThrow('JOB_KIND_RE');
    await expect(s().uow.run(async (tx) => { await s().jobs.enqueue(tx, job('d-3')); throw new Error('rollback'); })).rejects.toThrow('rollback');
    expect((await s().pendingJobs('agent.run-attempt')).length).toBe(0);
  });
}

export function exclusiveLockCases(s: () => PersistenceSubject): void {
  it('lets one holder run and skips the others', async () => {
    let release: () => void = () => undefined;
    const holding = s().lock.runExclusive('agent.reconcile', () => new Promise<void>((r) => { release = r; }));
    await new Promise((r) => setTimeout(r, 100));
    expect(await s().lock.runExclusive('agent.reconcile', () => Promise.resolve())).toBe('skipped');
    expect(await s().lock.runExclusive('agent.other', () => Promise.resolve())).toBe('ran');
    release();
    expect(await holding).toBe('ran');
    expect(await s().lock.runExclusive('agent.reconcile', () => Promise.resolve())).toBe('ran');
  });
  it('aborts the body\'s signal at timeoutMs', async () => {
    let aborted = false;
    await s().lock.runExclusive('agent.slow', (signal) => new Promise<void>((resolve) => {
      signal.addEventListener('abort', () => { aborted = true; resolve(); });
    }), { timeoutMs: 200 });
    expect(aborted).toBe(true);
  });
}

export function auditLogCases(s: () => PersistenceSubject): void {
  const entry = (detail: Record<string, string | number | boolean | null> | null) => ({
    id: ids.next(), tenantId: TENANT, at: new Date(), actor: { kind: 'operator' as const, id: ids.next(), stepUpAt: 1 },
    action: 'KNOWLEDGE_DOC_DELETED', targetKind: 'knowledge_doc', targetId: ids.next(), correlationId: ids.next(), detail,
  });
  it('appends ids, codes and counts, and refuses text or an address in detail', async () => {
    await s().uow.run((tx) => s().audit.append(tx, entry({ stepUpAt: 1_790_000_000, code: 'OK', ok: true })));
    expect(await s().auditCount()).toBe(1);
    await expect(s().uow.run((tx) => s().audit.append(tx, entry({ to: 'someone@example.com' })))).rejects.toThrow('address');
    await expect(s().uow.run((tx) => s().audit.append(tx, entry({ text: 'x'.repeat(121) })))).rejects.toThrow('120');
    expect(await s().auditCount()).toBe(1);
  });
  it('prunes only rows older than the cut-off', async () => {
    await s().uow.run((tx) => s().audit.append(tx, entry(null)));
    expect(await s().audit.prune(TENANT, new Date(Date.now() - 60_000))).toBe(0);
    expect(await s().audit.prune(TENANT, new Date(Date.now() + 60_000))).toBe(1);
  });
}
```

`v2/tests/libs-contract/test/memory-subject.ts`:

```ts
// The in-memory subject of the persistence port suites (persistence.cases.ts): the fakes of @jeeta/persistence.
import { RealScheduler, SystemClock, UuidV7Generator } from '@jeeta/kernel';
import {
  InMemoryAuditLog, InMemoryConsumedEvents, InMemoryExclusiveLock, InMemoryJobQueue, InMemoryOutboxStore,
  InMemoryProcessedCommands, InMemoryUnitOfWork,
} from '@jeeta/persistence';
import type { PersistenceSubject } from './persistence.cases';

export const memorySubject = (): Promise<PersistenceSubject> => {
  const clock = new SystemClock();
  const consumed = new InMemoryConsumedEvents();
  const processed = new InMemoryProcessedCommands();
  const outbox = new InMemoryOutboxStore();
  const jobs = new InMemoryJobQueue({ ids: new UuidV7Generator(clock) });
  const audit = new InMemoryAuditLog();
  return Promise.resolve({
    uow: new InMemoryUnitOfWork({ consumed, processed, clock }), consumed, processed, outbox,
    sink: { emit: (tx, events, opts) => outbox.append(tx, events, opts) }, jobs,
    lock: new InMemoryExclusiveLock({ scheduler: new RealScheduler() }), audit,
    pendingJobs: (kind) => Promise.resolve(jobs.pending(kind).map((j) => ({ id: j.id, payload: j.payload, runAt: j.runAt }))),
    auditCount: () => Promise.resolve(audit.entries().length),
  });
};
```

`v2/tests/libs-contract/test/persistence.memory.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { auditLogCases, exclusiveLockCases, jobQueueCases, outboxCases, unitOfWorkCases } from './persistence.cases';
import { memorySubject as memory } from './memory-subject';

describeRepositoryContract('UnitOfWork + ConsumedEvents + ProcessedCommands', { memory }, unitOfWorkCases);
describeRepositoryContract('OutboxStore', { memory }, outboxCases);
describeRepositoryContract('JobQueue', { memory }, jobQueueCases);
describeRepositoryContract('ExclusiveLock', { memory }, exclusiveLockCases);
describeRepositoryContract('AuditLog', { memory }, auditLogCases);
```

`v2/tests/libs-contract/jest.config.cjs`:

```js
/** Unit lane: the port contract suites against the in-memory fakes (no infrastructure). */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'libs-contract:memory',
  rootDir: __dirname,
  testMatch: ['<rootDir>/test/**/*.memory.spec.ts'],
};
```

`v2/tests/libs-contract/package.json`:

```json
{
  "name": "@jeeta/libs-contract-tests",
  "version": "0.0.0",
  "private": true,
  "scripts": {
    "test": "jest --config jest.config.cjs",
    "test:contract": "jest --config jest.contract.config.cjs --runInBand"
  },
  "devDependencies": {
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*",
    "@jeeta/persistence": "workspace:*",
    "@jeeta/platform": "workspace:*",
    "@jeeta/test-kit": "workspace:*",
    "@nats-io/jetstream": "catalog:",
    "@nats-io/kv": "catalog:",
    "@nats-io/transport-node": "catalog:"
  }
}
```

`v2/tests/libs-contract/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/libs-contract.tsbuildinfo",
    "types": ["node", "jest"]
  },
  "include": ["src/**/*.ts", "test/**/*.ts", "prisma.config.ts"],
  "references": [
    { "path": "../../libs/kernel/tsconfig.build.json" },
    { "path": "../../libs/contracts/tsconfig.build.json" },
    { "path": "../../libs/persistence/tsconfig.build.json" },
    { "path": "../../libs/platform/tsconfig.build.json" },
    { "path": "../../libs/test-kit/tsconfig.build.json" }
  ]
}
```

In `v2/tsconfig.json`, replace

```json
    { "path": "libs/bus" }
  ]
```

with

```json
    { "path": "libs/bus" },
    { "path": "libs/persistence" }
  ]
```

In `v2/tsconfig.build.json`, replace

```json
    { "path": "libs/bus/tsconfig.build.json" }
  ]
```

with

```json
    { "path": "libs/bus/tsconfig.build.json" },
    { "path": "libs/persistence/tsconfig.build.json" }
  ]
```

Run: `pnpm install && pnpm --filter @jeeta/persistence test`

Expected: FAIL: `Cannot find module './ports' from 'src/ports.spec.ts'`.

- [ ] **Step 2: Implement the ports and the fakes**

`v2/libs/persistence/src/tx.ts`:

```ts
// The opaque transaction handle (docs/v2/contracts.md §3.4). Adapters open it with txOf() of @jeeta/persistence-pg;
// the in-memory fakes of this package use the undo list below so that a rolled-back run leaves no trace.
declare const TX_BRAND: unique symbol;
export type TxHandle = { readonly [TX_BRAND]: true };

/** @internal The in-memory transaction: every fake write registers how to undo itself. */
export interface MemoryTx { undo: Array<() => void> }
/** @internal */
export const memoryTx = (handle: TxHandle): MemoryTx | null => {
  const t = handle as unknown as Partial<MemoryTx>;
  return Array.isArray(t.undo) ? (t as MemoryTx) : null;
};
/** Records an undo action when the handle is an in-memory transaction (a no-op for any other handle): a service's
 *  in-memory fake of its own port calls it on every write so that InMemoryUnitOfWork's rollback undoes it too
 *  (Contract addition B3). */
export const onRollback = (handle: TxHandle, undo: () => void): void => {
  memoryTx(handle)?.undo.push(undo);
};
/** @internal A fresh in-memory transaction handle. */
export const newMemoryTx = (): TxHandle & MemoryTx => ({ undo: [] }) as unknown as TxHandle & MemoryTx;
```

`v2/libs/persistence/src/retention.ts`:

```ts
// Shared-table retention (spec §11.3 for the outbox, consumed_events, processed_commands and audit_log; D75 for
// finished jobs).
export const OUTBOX_DISPATCHED_RETENTION_MS = 86_400_000 as const;   // 24 h
export const CONSUMED_EVENTS_RETENTION_MS = 604_800_000 as const;    // 7 d (> the 72 h stream max_age)
export const PROCESSED_COMMANDS_RETENTION_MS = 2_592_000_000 as const; // 30 d
export const JOBS_FINISHED_RETENTION_MS = 604_800_000 as const;      // 7 d after completedAt (DONE, FAILED, CANCELLED)
export const AUDIT_LOG_RETENTION_MS = 94_608_000_000 as const;       // 3 × 365 d (spec §10.1)
```

`v2/libs/persistence/src/ports.ts`:

```ts
// The persistence ports (docs/v2/contracts.md §3.4): framework-free interfaces every service's application layer
// uses, and every adapter of @jeeta/persistence-pg implements.
import type { DomainError } from '@jeeta/kernel';
import type { Actor, CommandCall, EventEnvelope, EventType } from '@jeeta/contracts';
import type { TxHandle } from './tx';

// ── unit of work ───────────────────────────────────────────────────────────────────────
export interface DedupeKey { tenantId: string; consumer: string; eventId: string; eventType: string }
export interface CommandKey extends CommandCall { tenantId: string }
export type UowOutcome<T> =
  | { kind: 'ran'; value: T }
  | { kind: 'duplicate-event' }
  | { kind: 'replayed-command'; response: unknown; storedAt: Date }
  | { kind: 'idempotency-mismatch' }
  | { kind: 'aborted'; error: DomainError };
export interface UnitOfWork {
  /** Commits when fn resolves; rolls back and rethrows when it rejects (except AbortUnitOfWork → 'aborted').
   *  `dedupe`: first claims (consumer, eventId) in consumed_events inside the same transaction (spec §6.3 "Inbox").
   *  `command`: first looks up processed_commands; after fn resolves, records
   *  (tenantId, subject, idempotencyKey, requestHash, responseOf(value)) in the SAME transaction. */
  run<T>(fn: (tx: TxHandle) => Promise<T>, opts?: {
    dedupe?: DedupeKey;
    command?: CommandKey & { responseOf: (value: T) => unknown };
  }): Promise<UowOutcome<T>>;
}
/** Thrown by a use case inside UnitOfWork.run to roll back and record nothing (a business refusal). */
export class AbortUnitOfWork extends Error {
  readonly domainError: DomainError;
  constructor(error: DomainError) {
    super(error.message);
    this.name = 'AbortUnitOfWork';
    this.domainError = error;
  }
}

// ── inbox and command record ───────────────────────────────────────────────────────────
export interface ConsumedEvents {
  claim(tx: TxHandle, key: DedupeKey, at: Date): Promise<'new' | 'duplicate'>;
  prune(tenantId: string, before: Date): Promise<number>;
}
export interface StoredCommand { requestHash: string; response: unknown; createdAt: Date }
export interface ProcessedCommands {
  find(tx: TxHandle, key: { tenantId: string; subject: string; idempotencyKey: string }): Promise<StoredCommand | null>;
  record(tx: TxHandle, key: CommandKey, response: unknown, at: Date): Promise<void>;
  prune(tenantId: string, before: Date): Promise<number>;
}

// ── outbox ─────────────────────────────────────────────────────────────────────────────
export interface OutboxRow {
  id: string; tenantId: string; type: string; version: number; subject: string;
  envelope: EventEnvelope; idempotencyKey: string; correlationId: string;
  status: 'queued' | 'dispatched';
  attempts: number; lastError: string | null; nextAttemptAt: Date;
  dispatchedAt: Date | null; streamSeq: bigint | null; republishNo: number; createdAt: Date;
}
export interface OutboxStats { pending: number; oldestPendingAgeMs: number | null; sampledAt: string }
export type RelayPublishResult = { ok: true; streamSeq: number } | { ok: false; error: string };
export type RequeueResult =
  | { result: 'requeued'; republishNo: number }
  | { result: 'still-queued' }
  | { result: 'missing' };
export interface OutboxStore {
  append(tx: TxHandle, events: ReadonlyArray<EventEnvelope<EventType>>, opts?: { idempotencyKeys?: ReadonlyArray<string | null> }): Promise<void>;
  relayBatch(limit: number, now: Date, publish: (row: OutboxRow) => Promise<RelayPublishResult>, backoffMs: (attempts: number) => number): Promise<{ published: number; failed: number }>;
  requeue(tx: TxHandle | null, tenantId: string, eventId: string, at: Date): Promise<RequeueResult>;
  prune(dispatchedBefore: Date): Promise<number>;
  stats(now: Date): Promise<OutboxStats>;
}
/** Application-facing: appends to this service's outbox inside the caller's transaction. */
export interface EventSink {
  emit(tx: TxHandle, events: ReadonlyArray<EventEnvelope<EventType>>, opts?: { idempotencyKeys?: ReadonlyArray<string | null> }): Promise<void>;
}

// ── jobs ───────────────────────────────────────────────────────────────────────────────
export interface NewJob {
  tenantId: string;
  kind: string;
  runAt: Date;
  payload: Record<string, unknown>;
  dedupKey?: string;
  onDuplicate?: 'keep' | 'replace';
  maxAttempts?: number;
  correlationId?: string;
}
export interface JobQueue {
  enqueue(tx: TxHandle | null, job: NewJob): Promise<{ id: string; deduplicated: boolean }>;
  cancel(tx: TxHandle | null, tenantId: string, kind: string, dedupKey: string): Promise<number>;
}
export interface JobRecord {
  id: string; tenantId: string; kind: string; runAt: Date; payload: Record<string, unknown>;
  dedupKey: string | null; attempts: number; maxAttempts: number; correlationId: string | null; createdAt: Date;
}
export type JobResult =
  | { kind: 'done' }
  | { kind: 'retry'; error: string; delayMs?: number }
  | { kind: 'fail'; error: string }
  | { kind: 'reschedule'; runAt: Date; payload?: Record<string, unknown> };
export type JobHandler = (job: JobRecord, signal: AbortSignal) => Promise<JobResult>;
export interface JobStats { pending: number; due: number; running: number; oldestDueAgeMs: number | null; failedLastHour: number; sampledAt: string }

// ── exclusive lock ─────────────────────────────────────────────────────────────────────
export interface ExclusiveLock {
  runExclusive(name: string, fn: (signal: AbortSignal) => Promise<void>, opts?: { timeoutMs?: number }): Promise<'ran' | 'skipped'>;
}

// ── audit log (spec §10.1: append-only, ids only, kept 3 years) ───────────────────────
export interface AuditEntry {
  id: string; tenantId: string; at: Date; actor: Actor;
  action: string;
  targetKind: string;
  targetId: string | null;
  correlationId: string | null;
  /** Codes, ids, counts and booleans only — no string longer than 120 characters, no '@'. */
  detail: Readonly<Record<string, string | number | boolean | null>> | null;
}
export interface AuditLog {
  append(tx: TxHandle, entry: AuditEntry): Promise<void>;
  prune(tenantId: string, before: Date): Promise<number>;
}

/** The AuditEntry.detail rule (spec §10.1), applied by InMemoryAuditLog and PgAuditLog (Contract addition B3).
 *  Throws a TypeError naming the offending key; never echoes the value. */
export function assertAuditDetail(detail: AuditEntry['detail']): void {
  if (detail === null) return;
  for (const [key, value] of Object.entries(detail)) {
    if (value === null || typeof value === 'number' || typeof value === 'boolean') continue;
    if (typeof value !== 'string') throw new TypeError(`audit detail ${key}: only strings, numbers, booleans and null`);
    if (value.length > 120) throw new TypeError(`audit detail ${key}: string longer than 120 characters`);
    if (value.includes('@')) throw new TypeError(`audit detail ${key}: looks like an address`);
  }
}
```

`v2/libs/persistence/src/fakes.ts`:

```ts
// In-memory implementations of the persistence ports with the same semantics as @jeeta/persistence-pg (spec §13.1:
// one contract suite per port runs against these AND the Postgres adapters). A rolled-back run undoes its writes.
import { FakeClock, type Clock, type IdGenerator, type Scheduler } from '@jeeta/kernel';
import { JOB_KIND_RE, eventSubjectOf, parseEvent, type EventEnvelope, type EventType } from '@jeeta/contracts';
import { newMemoryTx, onRollback, type TxHandle } from './tx';
import {
  AbortUnitOfWork, assertAuditDetail,
  type AuditEntry, type AuditLog, type CommandKey, type ConsumedEvents, type DedupeKey, type EventSink, type ExclusiveLock,
  type JobQueue, type NewJob, type OutboxRow, type OutboxStats, type OutboxStore, type ProcessedCommands,
  type RelayPublishResult, type RequeueResult, type StoredCommand, type UnitOfWork, type UowOutcome,
} from './ports';

const cmdKey = (k: { tenantId: string; subject: string; idempotencyKey: string }): string => `${k.tenantId}|${k.subject}|${k.idempotencyKey}`;

export class InMemoryConsumedEvents implements ConsumedEvents {
  private readonly rows = new Map<string, { tenantId: string; at: Date }>();
  claim(tx: TxHandle, key: DedupeKey, at: Date): Promise<'new' | 'duplicate'> {
    const k = `${key.tenantId}|${key.consumer}|${key.eventId}`;
    if (this.rows.has(k)) return Promise.resolve('duplicate');
    this.rows.set(k, { tenantId: key.tenantId, at });
    onRollback(tx, () => this.rows.delete(k));
    return Promise.resolve('new');
  }
  prune(tenantId: string, before: Date): Promise<number> {
    let n = 0;
    for (const [k, v] of this.rows) if (v.tenantId === tenantId && v.at < before) { this.rows.delete(k); n += 1; }
    return Promise.resolve(n);
  }
}

export class InMemoryProcessedCommands implements ProcessedCommands {
  private readonly rows = new Map<string, StoredCommand & { tenantId: string }>();
  find(_tx: TxHandle, key: { tenantId: string; subject: string; idempotencyKey: string }): Promise<StoredCommand | null> {
    const row = this.rows.get(cmdKey(key));
    return Promise.resolve(row === undefined ? null : { requestHash: row.requestHash, response: row.response, createdAt: row.createdAt });
  }
  record(tx: TxHandle, key: CommandKey, response: unknown, at: Date): Promise<void> {
    const k = cmdKey(key);
    if (this.rows.has(k)) return Promise.reject(new Error(`duplicate key processed_commands_pkey (${key.subject})`));
    this.rows.set(k, { tenantId: key.tenantId, requestHash: key.requestHash, response: JSON.parse(JSON.stringify(response)) as unknown, createdAt: at });
    onRollback(tx, () => this.rows.delete(k));
    return Promise.resolve();
  }
  prune(tenantId: string, before: Date): Promise<number> {
    let n = 0;
    for (const [k, v] of this.rows) if (v.tenantId === tenantId && v.createdAt < before) { this.rows.delete(k); n += 1; }
    return Promise.resolve(n);
  }
}

/** Runs one unit at a time (the database serialises conflicting keys; the fake serialises everything). */
export class InMemoryUnitOfWork implements UnitOfWork {
  private readonly consumedEvents: InMemoryConsumedEvents;
  private readonly processed: InMemoryProcessedCommands;
  private readonly clock: Clock;
  private readonly claimed: DedupeKey[] = [];
  private queue: Promise<unknown> = Promise.resolve();
  constructor(deps: { consumed?: InMemoryConsumedEvents; processed?: InMemoryProcessedCommands; clock?: Clock } = {}) {
    this.consumedEvents = deps.consumed ?? new InMemoryConsumedEvents();
    this.processed = deps.processed ?? new InMemoryProcessedCommands();
    this.clock = deps.clock ?? new FakeClock();
  }
  run<T>(fn: (tx: TxHandle) => Promise<T>, opts: { dedupe?: DedupeKey; command?: CommandKey & { responseOf: (value: T) => unknown } } = {}): Promise<UowOutcome<T>> {
    const next = this.queue.then(() => this.runNow(fn, opts));
    this.queue = next.catch(() => undefined);
    return next;
  }
  private async runNow<T>(fn: (tx: TxHandle) => Promise<T>, opts: { dedupe?: DedupeKey; command?: CommandKey & { responseOf: (value: T) => unknown } }): Promise<UowOutcome<T>> {
    const tx = newMemoryTx();
    const rollback = (): void => { for (const undo of tx.undo.reverse()) undo(); };
    try {
      const now = this.clock.wallNow();
      if (opts.dedupe !== undefined) {
        if ((await this.consumedEvents.claim(tx, opts.dedupe, now)) === 'duplicate') { rollback(); return { kind: 'duplicate-event' }; }
      }
      if (opts.command !== undefined) {
        const stored = await this.processed.find(tx, opts.command);
        if (stored !== null) {
          rollback();
          return stored.requestHash === opts.command.requestHash
            ? { kind: 'replayed-command', response: stored.response, storedAt: stored.createdAt }
            : { kind: 'idempotency-mismatch' };
        }
      }
      const value = await fn(tx);
      if (opts.command !== undefined) await this.processed.record(tx, opts.command, opts.command.responseOf(value), now);
      if (opts.dedupe !== undefined) this.claimed.push(opts.dedupe);
      return { kind: 'ran', value };
    } catch (e) {
      rollback();
      if (e instanceof AbortUnitOfWork) return { kind: 'aborted', error: e.domainError };
      throw e;
    }
  }
  /** The dedupe keys of committed runs, in order. */
  consumed(): ReadonlyArray<DedupeKey> { return this.claimed; }
}

const validated = (events: ReadonlyArray<EventEnvelope<EventType>>): void => {
  for (const event of events) {
    const parsed = parseEvent(event);
    if (!parsed.ok) throw new TypeError(`event ${event.type} failed its schema: ${parsed.error.message}`);
  }
};

export class InMemoryOutboxStore implements OutboxStore {
  private readonly table: OutboxRow[] = [];
  private relaying = false;
  append(tx: TxHandle, events: ReadonlyArray<EventEnvelope<EventType>>, opts?: { idempotencyKeys?: ReadonlyArray<string | null> }): Promise<void> {
    return new Promise((resolve) => {
      validated(events);                                    // a throw here rejects the promise
      events.forEach((event, i) => {
        const idempotencyKey = opts?.idempotencyKeys?.[i] ?? event.id;
        if (this.table.some((r) => r.tenantId === event.tenantId && r.idempotencyKey === idempotencyKey)) return;
        const row: OutboxRow = {
          id: event.id, tenantId: event.tenantId, type: event.type, version: event.version, subject: eventSubjectOf(event.type),
          envelope: JSON.parse(JSON.stringify(event)) as EventEnvelope, idempotencyKey, correlationId: event.correlationId,
          status: 'queued', attempts: 0, lastError: null, nextAttemptAt: new Date(event.occurredAt), dispatchedAt: null,
          streamSeq: null, republishNo: 0, createdAt: new Date(event.occurredAt),
        };
        this.table.push(row);
        onRollback(tx, () => { this.table.splice(this.table.indexOf(row), 1); });
      });
      resolve();
    });
  }
  async relayBatch(limit: number, now: Date, publish: (row: OutboxRow) => Promise<RelayPublishResult>, backoffMs: (attempts: number) => number): Promise<{ published: number; failed: number }> {
    if (this.relaying) return { published: 0, failed: 0 };          // FOR UPDATE SKIP LOCKED: a second relay sees nothing
    this.relaying = true;
    try {
      const due = this.table.filter((r) => r.status === 'queued' && r.nextAttemptAt <= now).sort((a, b) => (a.id < b.id ? -1 : 1)).slice(0, limit);
      let published = 0;
      for (const row of due) {
        let result: RelayPublishResult;
        try { result = await publish({ ...row }); } catch (e) { result = { ok: false, error: e instanceof Error ? e.message : 'publish failed' }; }
        if (!result.ok) {
          row.attempts += 1;
          row.lastError = result.error.slice(0, 500);
          row.nextAttemptAt = new Date(now.getTime() + backoffMs(row.attempts));
          return { published, failed: 1 };
        }
        row.status = 'dispatched';
        row.dispatchedAt = now;
        row.streamSeq = BigInt(result.streamSeq);
        row.lastError = null;
        published += 1;
      }
      return { published, failed: 0 };
    } finally {
      this.relaying = false;
    }
  }
  requeue(_tx: TxHandle | null, tenantId: string, eventId: string, at: Date): Promise<RequeueResult> {
    const row = this.table.find((r) => r.tenantId === tenantId && r.id === eventId);
    if (row === undefined) return Promise.resolve({ result: 'missing' });
    if (row.status === 'queued') return Promise.resolve({ result: 'still-queued' });
    Object.assign(row, { status: 'queued', republishNo: row.republishNo + 1, nextAttemptAt: at, attempts: 0, lastError: null, dispatchedAt: null, streamSeq: null });
    return Promise.resolve({ result: 'requeued', republishNo: row.republishNo });
  }
  prune(dispatchedBefore: Date): Promise<number> {
    const before = this.table.length;
    for (let i = this.table.length - 1; i >= 0; i -= 1) {
      const r = this.table[i];
      if (r !== undefined && r.status === 'dispatched' && r.dispatchedAt !== null && r.dispatchedAt < dispatchedBefore) this.table.splice(i, 1);
    }
    return Promise.resolve(before - this.table.length);
  }
  stats(now: Date): Promise<OutboxStats> {
    const queued = this.table.filter((r) => r.status === 'queued');
    const oldest = queued.reduce<number | null>((m, r) => (m === null || r.createdAt.getTime() < m ? r.createdAt.getTime() : m), null);
    return Promise.resolve({ pending: queued.length, oldestPendingAgeMs: oldest === null ? null : Math.max(now.getTime() - oldest, 0), sampledAt: now.toISOString() });
  }
  rows(): ReadonlyArray<OutboxRow> { return this.table; }
}

export class InMemoryJobQueue implements JobQueue {
  private readonly ids: IdGenerator;
  private readonly jobs: Array<NewJob & { id: string; status: 'PENDING' | 'CANCELLED' }> = [];
  constructor(deps: { ids: IdGenerator }) { this.ids = deps.ids; }
  enqueue(tx: TxHandle | null, job: NewJob): Promise<{ id: string; deduplicated: boolean }> {
    if (!JOB_KIND_RE.test(job.kind)) return Promise.reject(new TypeError(`job kind ${job.kind} does not match JOB_KIND_RE`));
    if (job.dedupKey !== undefined) {
      const existing = this.jobs.find((j) => j.status === 'PENDING' && j.tenantId === job.tenantId && j.kind === job.kind && j.dedupKey === job.dedupKey);
      if (existing !== undefined) {
        if ((job.onDuplicate ?? 'keep') === 'replace') {
          const previous = { payload: existing.payload, runAt: existing.runAt };
          existing.payload = job.payload;
          existing.runAt = job.runAt;
          if (tx !== null) onRollback(tx, () => Object.assign(existing, previous));
        }
        return Promise.resolve({ id: existing.id, deduplicated: true });
      }
    }
    const row = { ...job, id: this.ids.next(), status: 'PENDING' as const };
    this.jobs.push(row);
    if (tx !== null) onRollback(tx, () => { this.jobs.splice(this.jobs.indexOf(row), 1); });
    return Promise.resolve({ id: row.id, deduplicated: false });
  }
  cancel(tx: TxHandle | null, tenantId: string, kind: string, dedupKey: string): Promise<number> {
    const hits = this.jobs.filter((j) => j.status === 'PENDING' && j.tenantId === tenantId && j.kind === kind && j.dedupKey === dedupKey);
    for (const j of hits) {
      j.status = 'CANCELLED';
      if (tx !== null) onRollback(tx, () => { j.status = 'PENDING'; });
    }
    return Promise.resolve(hits.length);
  }
  pending(kind?: string): ReadonlyArray<NewJob & { id: string }> {
    return this.jobs.filter((j) => j.status === 'PENDING' && (kind === undefined || j.kind === kind));
  }
}

/** One holder per name. With a scheduler (Contract addition B3), fn's signal aborts at timeoutMs (default 300000). */
export class InMemoryExclusiveLock implements ExclusiveLock {
  private readonly held = new Set<string>();
  private readonly scheduler: Scheduler | undefined;
  constructor(deps: { scheduler?: Scheduler } = {}) { this.scheduler = deps.scheduler; }
  async runExclusive(name: string, fn: (signal: AbortSignal) => Promise<void>, opts?: { timeoutMs?: number }): Promise<'ran' | 'skipped'> {
    if (this.held.has(name)) return 'skipped';
    this.held.add(name);
    const controller = new AbortController();
    const timer = this.scheduler?.setTimeout(() => controller.abort(), opts?.timeoutMs ?? 300_000);
    try {
      await fn(controller.signal);
      return 'ran';
    } finally {
      timer?.cancel();
      this.held.delete(name);
    }
  }
}

export class InMemoryAuditLog implements AuditLog {
  private readonly rows: AuditEntry[] = [];
  append(tx: TxHandle, entry: AuditEntry): Promise<void> {
    return new Promise((resolve) => {
      assertAuditDetail(entry.detail);                      // a throw here rejects the promise
      const row = { ...entry };
      this.rows.push(row);
      onRollback(tx, () => { this.rows.splice(this.rows.indexOf(row), 1); });
      resolve();
    });
  }
  prune(tenantId: string, before: Date): Promise<number> {
    const n = this.rows.length;
    for (let i = this.rows.length - 1; i >= 0; i -= 1) {
      const r = this.rows[i];
      if (r !== undefined && r.tenantId === tenantId && r.at < before) this.rows.splice(i, 1);
    }
    return Promise.resolve(n - this.rows.length);
  }
  entries(): ReadonlyArray<AuditEntry> { return this.rows; }
}

export class RecordingEventSink implements EventSink {
  private recorded: Array<EventEnvelope<EventType>> = [];
  emit(tx: TxHandle, events: ReadonlyArray<EventEnvelope<EventType>>): Promise<void> {
    return new Promise((resolve) => {
      validated(events);                                    // a throw here rejects the promise
      const added = [...events];
      this.recorded.push(...added);
      onRollback(tx, () => { this.recorded = this.recorded.filter((e) => !added.includes(e)); });
      resolve();
    });
  }
  events(): ReadonlyArray<EventEnvelope<EventType>> { return this.recorded; }
  ofType<T extends EventType>(type: T): ReadonlyArray<EventEnvelope<T>> {
    return this.recorded.filter((e): e is EventEnvelope<T> => e.type === type);
  }
  clear(): void { this.recorded = []; }
}
```

`v2/libs/persistence/src/index.ts`:

```ts
// @jeeta/persistence — the persistence ports and their in-memory fakes (docs/v2/contracts.md §3.4, with Contract
// addition B3 of plan 01b: assertAuditDetail, onRollback, the optional scheduler of InMemoryExclusiveLock).
export type { TxHandle } from './tx';
export { onRollback } from './tx';
export {
  OUTBOX_DISPATCHED_RETENTION_MS, CONSUMED_EVENTS_RETENTION_MS, PROCESSED_COMMANDS_RETENTION_MS, JOBS_FINISHED_RETENTION_MS,
  AUDIT_LOG_RETENTION_MS,
} from './retention';
export type {
  DedupeKey, CommandKey, UowOutcome, UnitOfWork, ConsumedEvents, StoredCommand, ProcessedCommands, OutboxRow, OutboxStats,
  RelayPublishResult, RequeueResult, OutboxStore, EventSink, NewJob, JobQueue, JobRecord, JobResult, JobHandler, JobStats,
  ExclusiveLock, AuditEntry, AuditLog,
} from './ports';
export { AbortUnitOfWork, assertAuditDetail } from './ports';
export {
  InMemoryUnitOfWork, InMemoryConsumedEvents, InMemoryProcessedCommands, InMemoryOutboxStore, InMemoryJobQueue,
  InMemoryExclusiveLock, InMemoryAuditLog, RecordingEventSink,
} from './fakes';
```

Run: `pnpm --filter @jeeta/persistence test && pnpm --filter @jeeta/libs-contract-tests test`

Expected: `Tests: 2 passed, 2 total`, then `Tests: 19 passed, 19 total` — the five port suites on the fakes: an event claimed once and the second delivery a duplicate whose function does not run; a rollback removing the claim and every write; a command replayed with its stored response and refused with another request hash; outbox append validating with `parseEvent`, one row per idempotency key, `relayBatch` skipping rows another relay holds, backoff on a failed publish, `requeue` raising `republishNo`; jobs deduplicated by `dedupKey` (`keep` / `replace`) and cancelled; the exclusive lock skipping a second holder and aborting its body at `timeoutMs`; audit details refused when they carry text or an address.

Run: `pnpm build && pnpm typecheck && pnpm lint && pnpm arch`

Expected: silent gates; `✔ no dependency violations found (…)`.

- [ ] **Step 3: Commit**

```bash
cd ..
git add v2/tsconfig.json v2/tsconfig.build.json v2/pnpm-lock.yaml v2/libs/persistence v2/tests/libs-contract
git commit -m "feat(v2-persistence): persistence ports, in-memory fakes and one contract suite per port"
cd v2
```

---

Continue with Task 7 in part 2 (`2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra-part-2.md`).
