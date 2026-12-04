# Jeeta v2 Foundation (01b): bus, persistence, platform, infrastructure and the service template Implementation Plan (part 2 of 3)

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

## Contract additions and file map

In part 1 (`2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md`): B1–B8, P1–P4, H1, D1–D3, and the file map. Every task of the earlier part(s) is finished and committed before this part starts.

---

### Task 7: `@jeeta/persistence-pg` migration tools — up, the down runner, the round trip, the CLIs — and migrations in `createTestSchema`

Spec §11.2 (owner's rule: every schema migration and every seed is an up/down pair; Prisma never runs `down.sql`, the down runner of `@jeeta/persistence-pg` does and deletes the `_prisma_migrations` row; CI gates per service: (1) both files in every directory, (2) the **whole chain** up → down (reverse order, twice) → up on an empty database with equal catalog snapshots, (3) forward parity between the Prisma schema and the migrations) and contracts §3.4 "migrations", §11 c.9–c.12, D81. The tools are ports of the proven spike CLIs (contracts §11.7) to the contract's signatures; v1's `backend/test/e2e/migration-roundtrip.realdb.e2e-spec.ts` (opt-in, skipped by default, five pairs exercised out of 59) is the counter-example the gate replaces and is not lifted.

`migrateUp` resolves the service directory and refuses at once, by name, a directory without the Prisma CLI. `createTestSchema` of the test kit now migrates by default (plan 01a left the step to this plan). The private shared-tables project in `v2/tests/libs-contract` — the five tables of contracts §3.4.1 as one baseline pair — is what the library suites migrate; its Prisma client is generated into `src/generated` (ignored by git, like every service's). Its runtime client passes the suite's schema to `PrismaPg` (`{ schema }`): Prisma 7 qualifies model queries with the adapter's schema (default `public`), the `search_path` of the URL reaches raw queries only (found while proving this task; Contract addition B6).

**Files:**
- Create: `v2/libs/persistence-pg/{package.json,tsconfig.json,tsconfig.build.json,jest.config.cjs}`
- Create: `v2/libs/persistence-pg/src/prisma-like.ts`, `src/migrations/migrations.ts`, `src/migrations/roundtrip.ts`, `src/cli/env-url.ts`, `src/cli/migrate-down.ts`, `src/cli/roundtrip.ts`, `src/index.ts`
- Test: `v2/libs/persistence-pg/src/migrations/migrations.spec.ts`
- Create: `v2/tests/libs-contract/{prisma.config.ts,prisma/schema.prisma,prisma/migrations/migration_lock.toml,prisma/migrations/20261002000000_baseline/{migration.sql,down.sql},src/db.ts}`, `v2/tests/libs-contract/test/support.ts`
- Test: `v2/tests/libs-contract/test/migrations.contract.spec.ts`
- Modify: `v2/libs/test-kit/{package.json,tsconfig.json,tsconfig.build.json,src/postgres.ts,test/postgres.contract.spec.ts}`, `v2/tests/libs-contract/{package.json,tsconfig.json}`, `v2/.gitignore`, `v2/tsconfig.json`, `v2/tsconfig.build.json`

**Interfaces:**
- Consumes: plan 01a — `@jeeta/test-kit`: `startPostgres(): Promise<PgContainer>` (`adminUrl`), `createTestSchema(pg, opts: { service; serviceDir; migrate? }): Promise<TestSchema>` (`schema`, `migrateUrl` = `…/test_<service>?schema=<s>`, `runtimeUrl` = `…?options=-c search_path=<s>`, `drop()`), `removeTestContainers()`; `@jeeta/platform` is not used here.
- Consumes: Task 6 — `TxHandle` (`@jeeta/persistence`).
- Produces: `@jeeta/persistence-pg` (contracts §3.4): `SqlClient`, `PrismaLike`, `PgLogger`, `txOf<TTx>(handle): TTx`; `MigrationEntry`, `listMigrations(dir)`, `migrateUp(opts: { serviceDir; env })`, `DownMode`, `DownReport`, `migrateDown(opts: { migrationsDir; databaseUrl; mode?; logger? })`, `CatalogSnapshot`, `catalogSnapshot(url)`, `migrationRoundTrip(opts: { serviceDir; urlEnv; adminDatabaseUrl; logger? })`.
- Produces: The bins `jeeta-migrate-down --migrations prisma/migrations --url-env <NAME> [--steps N | --all | --replay <dir>]` and `jeeta-migration-roundtrip --service-dir . --url-env <NAME>` (needs `ADMIN_DATABASE_URL`; prints `round trip OK for <svc>`); `--url-env <NAME>` falls back to `<NAME>_FILE` (D81).
- Produces: `@jeeta/test-kit`: `createTestSchema(pg, { service, serviceDir })` migrates (`migrate: false` keeps the empty schema).
- Produces: `v2/tests/libs-contract/src/db.ts`: `sharedTablesClient(runtimeUrl: string, schema: string): PrismaClient`, `SHARED_TABLES_DIR`; `test/support.ts`: `silent` (a quiet logger), `startPostgres`.

- [ ] **Step 1: Write the failing unit test (with the package scaffold)**

`v2/libs/persistence-pg/package.json`:

```json
{
  "name": "@jeeta/persistence-pg",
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
  "bin": {
    "jeeta-migrate-down": "./dist/cli/migrate-down.js",
    "jeeta-migration-roundtrip": "./dist/cli/roundtrip.js"
  },
  "files": [
    "dist"
  ],
  "scripts": {
    "test": "jest --config jest.config.cjs"
  },
  "dependencies": {
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*",
    "@jeeta/persistence": "workspace:*",
    "pg": "catalog:"
  },
  "devDependencies": {
    "@types/pg": "catalog:"
  }
}
```

`v2/libs/persistence-pg/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/persistence-pg.tsbuildinfo",
    "types": ["node", "jest"]
  },
  "include": ["src/**/*.ts", "test/**/*.ts"],
  "references": [
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" },
    { "path": "../persistence/tsconfig.build.json" }
  ]
}
```

`v2/libs/persistence-pg/tsconfig.build.json`:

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
    { "path": "../contracts/tsconfig.build.json" },
    { "path": "../persistence/tsconfig.build.json" }
  ]
}
```

`v2/libs/persistence-pg/jest.config.cjs`:

```js
/** Unit layer of @jeeta/persistence-pg (no database). The Postgres contract suites live in tests/libs-contract. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'persistence-pg',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts'],
};
```

`v2/libs/persistence-pg/src/migrations/migrations.spec.ts`:

```ts
import { chmodSync, mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { urlFromEnv } from '../cli/env-url';
import { listMigrations } from './migrations';

describe('listMigrations and urlFromEnv', () => {
  it('lists migration directories oldest first and says which lack a down.sql', () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'jeeta-list-'));
    for (const name of ['20261002000100_seed_x', '20261002000000_baseline', 'not_a_migration']) mkdirSync(path.join(dir, name));
    writeFileSync(path.join(dir, '20261002000000_baseline', 'down.sql'), '');
    writeFileSync(path.join(dir, 'migration_lock.toml'), '');
    expect(listMigrations(dir).map((m) => [m.name, m.hasDown])).toEqual([['20261002000000_baseline', true], ['20261002000100_seed_x', false]]);
  });
  it('reads $NAME, else the trimmed file named by $NAME_FILE', () => {
    const file = path.join(mkdtempSync(path.join(tmpdir(), 'jeeta-url-')), 'database_url');
    writeFileSync(file, 'postgresql://a@b/c\n');
    chmodSync(file, 0o400);
    expect(urlFromEnv('DATABASE_URL', { DATABASE_URL: 'postgresql://direct' })).toBe('postgresql://direct');
    expect(urlFromEnv('DATABASE_URL', { DATABASE_URL_FILE: file })).toBe('postgresql://a@b/c');
    expect(() => urlFromEnv('DATABASE_URL', {})).toThrow('DATABASE_URL is not set');
  });
});
```

In `v2/tsconfig.json`, replace

```json
    { "path": "libs/persistence" }
  ]
```

with

```json
    { "path": "libs/persistence" },
    { "path": "libs/persistence-pg" }
  ]
```

In `v2/tsconfig.build.json`, replace

```json
    { "path": "libs/persistence/tsconfig.build.json" }
  ]
```

with

```json
    { "path": "libs/persistence/tsconfig.build.json" },
    { "path": "libs/persistence-pg/tsconfig.build.json" }
  ]
```

Run: `pnpm install && pnpm --filter @jeeta/persistence-pg test`

Expected: FAIL: `Cannot find module '../cli/env-url' from 'src/migrations/migrations.spec.ts'`.

- [ ] **Step 2: Implement the migration tools and the CLIs**

`prisma-like.ts` is the structural client shape both halves of the package share (its transaction helpers are exercised by Task 8's suites):

`v2/libs/persistence-pg/src/prisma-like.ts`:

```ts
// The structural Prisma shape the adapters run on (docs/v2/contracts.md §3.4) and the transaction handle they open.
import type { TxHandle } from '@jeeta/persistence';

export interface SqlClient {
  $queryRawUnsafe<T = unknown>(query: string, ...values: unknown[]): Promise<T>;
  $executeRawUnsafe(query: string, ...values: unknown[]): Promise<number>;
}
/** Structural subset of any generated PrismaClient (Prisma 7.10.0 with @prisma/adapter-pg). */
export interface PrismaLike extends SqlClient {
  $transaction<T>(fn: (tx: SqlClient) => Promise<T>, opts?: { maxWait?: number; timeout?: number; isolationLevel?: 'ReadCommitted' | 'RepeatableRead' | 'Serializable' }): Promise<T>;
}
export interface PgLogger {
  info(msg: string, fields?: Record<string, unknown>): void;
  warn(msg: string, fields?: Record<string, unknown>): void;
  error(msg: string, fields?: Record<string, unknown>): void;
}

/** What PrismaUnitOfWork hands to fn as the TxHandle: the transaction client plus its after-commit hooks. */
interface PgTx { readonly sql: SqlClient; readonly afterCommit: Array<() => void> }
const isPgTx = (handle: unknown): handle is PgTx =>
  typeof handle === 'object' && handle !== null && 'sql' in handle && Array.isArray((handle as { afterCommit?: unknown }).afterCommit);

/** @internal */
export const newPgTx = (sql: SqlClient): TxHandle & PgTx => ({ sql, afterCommit: [] }) as unknown as TxHandle & PgTx;

/** Opens the brand inside an adapter: `const tx = txOf<SqlClient>(handle)`. A handle that is not a PrismaUnitOfWork
 *  transaction (a test passing a raw client) is returned as it is. */
export function txOf<TTx>(handle: TxHandle): TTx {
  return (isPgTx(handle) ? handle.sql : handle) as unknown as TTx;
}

/** @internal Runs fn after the transaction of `handle` commits; at once when the handle is not a PrismaUnitOfWork one. */
export function afterCommit(handle: TxHandle | null, fn: () => void): void {
  if (handle !== null && isPgTx(handle)) handle.afterCommit.push(fn);
  else fn();
}

/** @internal A unique violation as pg (23505), Prisma's model API (P2002) or Prisma's raw API (P2010 wrapping 23505)
 *  reports it — proven with Prisma 7.10.0 + @prisma/adapter-pg: `code: 'P2010'`, `meta.driverAdapterError.cause.originalCode: '23505'`. */
export function isUniqueViolation(e: unknown): boolean {
  if (typeof e !== 'object' || e === null) return false;
  const x = e as { code?: unknown; meta?: { driverAdapterError?: { cause?: { originalCode?: unknown; kind?: unknown } } } };
  if (x.code === '23505' || x.code === 'P2002') return true;
  const cause = x.meta?.driverAdapterError?.cause;
  return x.code === 'P2010' && (cause?.originalCode === '23505' || cause?.kind === 'UniqueConstraintViolation');
}

/** @internal Rows of count(*)/bigint columns arrive as bigint from Prisma raw queries. */
export const toNumber = (v: unknown): number => (typeof v === 'bigint' ? Number(v) : typeof v === 'number' ? v : Number(v ?? 0));
```

`v2/libs/persistence-pg/src/migrations/migrations.ts`:

```ts
// Migration tools (spec §11.2; docs/v2/contracts.md §3.4). Ported from the proven toolchain spike
// (libs/pg/src/{migrations,migrate-down,snapshot}.ts, contracts §11.7) to the contract's signatures: listMigrations is
// synchronous and reports hasDown, migrateDown takes a URL and a DownMode, catalogSnapshot returns a structure.
import { spawn } from 'node:child_process';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { Client, type ClientBase } from 'pg';
import type { PgLogger } from '../prisma-like';

export interface MigrationEntry { name: string; dir: string; hasDown: boolean }
const NAME_RE = /^\d{14}_[a-z0-9_]+$/;

/** Every <YYYYMMDDHHMMSS>_<name> directory under migrationsDir, oldest first. */
export function listMigrations(migrationsDir: string): MigrationEntry[] {
  return readdirSync(migrationsDir, { withFileTypes: true })
    .filter((e) => e.isDirectory() && NAME_RE.test(e.name))
    .map((e) => e.name)
    .sort()
    .map((name) => {
      const dir = path.join(migrationsDir, name);
      return { name, dir, hasDown: existsSync(path.join(dir, 'down.sql')) };
    });
}

/** Spawns `prisma migrate deploy --config prisma.config.ts` in serviceDir with the given env added; rejects on a
 *  non-zero exit with the tail of the output, and at once when serviceDir has no Prisma CLI. */
export function migrateUp(opts: { serviceDir: string; env: Readonly<Record<string, string>> }): Promise<void> {
  const serviceDir = path.resolve(opts.serviceDir);
  const prisma = path.join(serviceDir, 'node_modules', '.bin', 'prisma');
  if (!existsSync(prisma)) return Promise.reject(new Error(`no Prisma CLI at ${prisma}: the service needs prisma as a devDependency (contracts §11 b.4)`));
  return new Promise((resolve, reject) => {
    const child = spawn(prisma, ['migrate', 'deploy', '--config', 'prisma.config.ts'], {
      cwd: serviceDir, env: { ...process.env, CHECKPOINT_DISABLE: '1', ...opts.env }, stdio: ['ignore', 'pipe', 'pipe'],
    });
    let out = '';
    child.stdout.on('data', (b: Buffer) => { out += b.toString(); });
    child.stderr.on('data', (b: Buffer) => { out += b.toString(); });
    child.on('error', reject);
    child.on('close', (code) => {
      if (code === 0) resolve();
      else reject(new Error(`prisma migrate deploy exited ${code ?? 'null'} in ${serviceDir}:\n${out.slice(-2000)}`));
    });
  });
}

async function hasPrismaTable(client: ClientBase): Promise<boolean> {
  const r = await client.query<{ t: string | null }>(`SELECT to_regclass('_prisma_migrations')::text AS t`);
  return r.rows[0]?.t != null;
}

/** @internal Names Prisma has applied successfully, oldest first; refuses while a failed migration is recorded. */
export async function appliedMigrations(client: ClientBase): Promise<string[]> {
  if (!(await hasPrismaTable(client))) return [];
  const failed = await client.query<{ migration_name: string }>(
    `SELECT migration_name FROM _prisma_migrations WHERE finished_at IS NULL AND rolled_back_at IS NULL ORDER BY migration_name`,
  );
  if (failed.rows.length > 0) {
    throw new Error(`failed migration(s) recorded: ${failed.rows.map((r) => r.migration_name).join(', ')}; resolve them with prisma migrate resolve first`);
  }
  const r = await client.query<{ migration_name: string }>(
    `SELECT migration_name FROM _prisma_migrations WHERE finished_at IS NOT NULL AND rolled_back_at IS NULL ORDER BY migration_name`,
  );
  return r.rows.map((row) => row.migration_name);
}

/** @internal One step: down.sql as ONE simple-query script and the bookkeeping row, in one transaction. */
export async function rollBackOne(client: ClientBase, m: MigrationEntry): Promise<void> {
  const file = path.join(m.dir, 'down.sql');
  if (!existsSync(file)) throw new Error(`MISSING down.sql in ${m.dir}`);
  const sql = readFileSync(file, 'utf8');
  await client.query('BEGIN');
  try {
    await client.query(sql);
    if (await hasPrismaTable(client)) await client.query(`DELETE FROM "_prisma_migrations" WHERE "migration_name" = $1`, [m.name]);
    await client.query('COMMIT');
  } catch (e) {
    await client.query('ROLLBACK');
    throw new Error(`down.sql of ${m.name} failed: ${e instanceof Error ? e.message : 'unknown error'}`, { cause: e });
  }
}

export type DownMode = { steps: number } | { all: true } | { replay: string };
export interface DownReport { reverted: string[] }

/** Applied migrations newest first. Per step, in ONE transaction: down.sql, then
 *  DELETE FROM "_prisma_migrations" WHERE "migration_name" = $1. A missing down.sql aborts before anything runs.
 *  `replay` runs one down.sql even if not recorded; refused if a newer migration is still applied. Default { steps: 1 }. */
export async function migrateDown(opts: { migrationsDir: string; databaseUrl: string; mode?: DownMode; logger?: PgLogger }): Promise<DownReport> {
  const entries = listMigrations(opts.migrationsDir);
  const byName = new Map(entries.map((e) => [e.name, e]));
  const mode = opts.mode ?? { steps: 1 };
  const client = new Client({ connectionString: opts.databaseUrl });
  await client.connect();
  try {
    const applied = await appliedMigrations(client);
    const entryOf = (name: string): MigrationEntry => {
      const e = byName.get(name);
      if (e === undefined) throw new Error(`migration ${name} is recorded in _prisma_migrations but has no directory`);
      return e;
    };
    let targets: MigrationEntry[];
    if ('replay' in mode) {
      const target = entryOf(mode.replay);
      const newest = applied.at(-1);
      if (applied.includes(mode.replay) && newest !== mode.replay) throw new Error(`refusing to roll back ${mode.replay}: ${newest ?? ''} is newer and still applied`);
      if (!applied.includes(mode.replay) && applied.some((n) => n > mode.replay)) throw new Error(`refusing to replay ${mode.replay}: a newer migration is still applied`);
      targets = [target];
    } else {
      const count = 'all' in mode ? applied.length : mode.steps;
      if (!Number.isInteger(count) || count < 0) throw new Error(`invalid step count ${String(count)}`);
      targets = applied.slice(Math.max(applied.length - count, 0)).reverse().map(entryOf);
    }
    const missing = targets.find((t) => !t.hasDown);
    if (missing !== undefined) throw new Error(`MISSING down.sql in ${missing.dir}`);
    for (const t of targets) {
      await rollBackOne(client, t);
      opts.logger?.info('migration rolled back', { migration: t.name });
    }
    return { reverted: targets.map((t) => t.name) };
  } finally {
    await client.end();
  }
}

export interface CatalogSnapshot {
  columns: string[]; constraints: string[]; indexes: string[]; sequences: string[]; views: string[];
  functions: string[]; triggers: string[]; types: string[]; extensions: string[]; tableRowsMd5: Record<string, string>;
}

const cell = (v: unknown): string => {
  if (v === null || v === undefined) return 'NULL';
  if (typeof v === 'string') return v;
  if (typeof v === 'number' || typeof v === 'boolean' || typeof v === 'bigint') return v.toString();
  if (v instanceof Date) return v.toISOString();
  return JSON.stringify(v);
};

/** @internal The snapshot through an open client (schema = current_schema(); `_prisma_migrations` excluded). */
export async function snapshotWith(client: ClientBase): Promise<CatalogSnapshot> {
  const lines = async (sql: string): Promise<string[]> => (await client.query<Record<string, unknown>>(sql)).rows.map((r) => Object.values(r).map(cell).join(' | '));
  const notPrisma = `<> '_prisma_migrations'`;
  const snapshot: CatalogSnapshot = {
    extensions: await lines(`SELECT extname, extversion FROM pg_extension ORDER BY 1`),
    columns: await lines(`SELECT table_name, column_name, ordinal_position, data_type, udt_name, is_nullable, column_default,
        character_maximum_length, numeric_precision, numeric_scale, datetime_precision
      FROM information_schema.columns WHERE table_schema = current_schema() AND table_name ${notPrisma} ORDER BY table_name, ordinal_position`),
    constraints: await lines(`SELECT conrelid::regclass::text AS tbl, conname, contype, pg_get_constraintdef(oid, true) AS def
      FROM pg_constraint WHERE connamespace = current_schema()::regnamespace AND conrelid::regclass::text ${notPrisma} ORDER BY 1, 2`),
    indexes: await lines(`SELECT tablename, indexname, indexdef FROM pg_indexes WHERE schemaname = current_schema() AND tablename ${notPrisma} ORDER BY 1, 2`),
    sequences: await lines(`SELECT sequence_name, data_type, start_value, increment FROM information_schema.sequences WHERE sequence_schema = current_schema() ORDER BY 1`),
    views: await lines(`SELECT table_name, md5(view_definition) FROM information_schema.views WHERE table_schema = current_schema() ORDER BY 1`),
    functions: await lines(`SELECT p.proname, pg_get_function_identity_arguments(p.oid), md5(pg_get_functiondef(p.oid))
      FROM pg_proc p WHERE p.pronamespace = current_schema()::regnamespace AND p.prokind IN ('f', 'p') ORDER BY 1, 2`),
    triggers: await lines(`SELECT c.relname, t.tgname, pg_get_triggerdef(t.oid, true) FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid
      WHERE NOT t.tgisinternal AND c.relnamespace = current_schema()::regnamespace ORDER BY 1, 2`),
    types: await lines(`SELECT t.typname, t.typtype, coalesce(string_agg(e.enumlabel, ',' ORDER BY e.enumsortorder), '')
      FROM pg_type t LEFT JOIN pg_enum e ON e.enumtypid = t.oid WHERE t.typnamespace = current_schema()::regnamespace AND t.typtype IN ('e', 'd') GROUP BY 1, 2 ORDER BY 1`),
    tableRowsMd5: {},
  };
  const tables = await client.query<{ tablename: string }>(`SELECT tablename FROM pg_tables WHERE schemaname = current_schema() AND tablename ${notPrisma} ORDER BY 1`);
  for (const { tablename } of tables.rows) {
    const r = await client.query<{ n: string; digest: string }>(
      `SELECT count(*)::text AS n, md5(coalesce(string_agg(t::text, E'\\n' ORDER BY t::text), '')) AS digest FROM "${tablename.replaceAll('"', '""')}" t`,
    );
    snapshot.tableRowsMd5[tablename] = `${r.rows[0]?.n ?? '0'}:${r.rows[0]?.digest ?? ''}`;
  }
  return snapshot;
}

/** `_prisma_migrations` excluded. */
export async function catalogSnapshot(databaseUrl: string): Promise<CatalogSnapshot> {
  const client = new Client({ connectionString: databaseUrl });
  await client.connect();
  try {
    return await snapshotWith(client);
  } finally {
    await client.end();
  }
}

/** @internal Lines present in only one of two snapshots, for error messages. */
export function diffSnapshots(expected: CatalogSnapshot, actual: CatalogSnapshot): string {
  const flat = (s: CatalogSnapshot): string[] => [
    ...(['extensions', 'columns', 'constraints', 'indexes', 'sequences', 'views', 'functions', 'triggers', 'types'] as const).flatMap((k) => s[k].map((l) => `${k}: ${l}`)),
    ...Object.entries(s.tableRowsMd5).map(([t, d]) => `rows: ${t} ${d}`),
  ];
  const a = new Set(flat(expected));
  const b = new Set(flat(actual));
  return [...[...a].filter((l) => !b.has(l)).map((l) => `- ${l}`), ...[...b].filter((l) => !a.has(l)).map((l) => `+ ${l}`)].join('\n');
}
```

`v2/libs/persistence-pg/src/migrations/roundtrip.ts`:

```ts
// Spec §11.2 gates 1 and 2 (docs/v2/contracts.md §3.4), ported from the proven spike CLI libs/pg/src/cli/roundtrip.ts:
// every directory holds both halves; up one migration at a time (prisma migrate deploy, staging dir via
// PRISMA_MIGRATIONS_PATH) with a snapshot after each; per step down → previous snapshot, down again → unchanged; the
// whole chain down a second time → empty; the whole chain up → the first full snapshot. Throws with a diff.
import { randomBytes } from 'node:crypto';
import { cp, mkdtemp, rm } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { Client } from 'pg';
import type { PgLogger } from '../prisma-like';
import { appliedMigrations, diffSnapshots, listMigrations, migrateUp, rollBackOne, snapshotWith, type CatalogSnapshot, type MigrationEntry } from './migrations';

export async function migrationRoundTrip(opts: { serviceDir: string; urlEnv: string; adminDatabaseUrl: string; logger?: PgLogger }): Promise<void> {
  const log = (msg: string): void => { if (opts.logger) opts.logger.info(msg); else console.log(msg); };
  const serviceDir = path.resolve(opts.serviceDir);
  const migrationsDir = path.join(serviceDir, 'prisma', 'migrations');
  const migrations = listMigrations(migrationsDir);
  if (migrations.length === 0) throw new Error(`no migrations in ${migrationsDir}`);
  const missing = migrations.find((m) => !m.hasDown);
  if (missing !== undefined) throw new Error(`MISSING down.sql in ${missing.dir}`);            // gate 1

  const service = path.basename(serviceDir).replace(/\W/g, '_');
  const dbName = `rt_${service}_${randomBytes(4).toString('hex')}`;
  const dbUrl = new URL(opts.adminDatabaseUrl);
  dbUrl.pathname = `/${dbName}`;
  dbUrl.search = '';
  const admin = new Client({ connectionString: opts.adminDatabaseUrl });
  await admin.connect();
  await admin.query(`CREATE DATABASE "${dbName}"`);
  const stage = await mkdtemp(path.join(os.tmpdir(), 'jeeta-rt-'));
  const db = new Client({ connectionString: dbUrl.toString() });
  try {
    await db.connect();
    const deploy = (migrationsPath: string): Promise<void> =>
      migrateUp({ serviceDir, env: { [opts.urlEnv]: dbUrl.toString(), PRISMA_MIGRATIONS_PATH: migrationsPath } });
    const expectSame = async (label: string, expected: CatalogSnapshot): Promise<void> => {
      const actual = await snapshotWith(db);
      const diff = diffSnapshots(expected, actual);
      if (diff !== '') throw new Error(`${label}\n${diff}`);
    };
    const expectApplied = async (names: readonly MigrationEntry[]): Promise<void> => {
      const applied = await appliedMigrations(db);
      if (applied.join() !== names.map((m) => m.name).join()) {
        throw new Error(`_prisma_migrations holds [${applied.join(', ')}], expected [${names.map((m) => m.name).join(', ')}]`);
      }
    };
    const snapshots: CatalogSnapshot[] = [await snapshotWith(db)];
    await cp(path.join(migrationsDir, 'migration_lock.toml'), path.join(stage, 'migration_lock.toml'));
    for (const [i, m] of migrations.entries()) {
      await cp(m.dir, path.join(stage, m.name), { recursive: true });
      await deploy(stage);
      await expectApplied(migrations.slice(0, i + 1));
      snapshots.push(await snapshotWith(db));
      log(`up      ${m.name}`);
    }
    for (let k = migrations.length; k >= 1; k -= 1) {
      const m = migrations[k - 1] as MigrationEntry;
      const before = snapshots[k - 1] as CatalogSnapshot;
      await rollBackOne(db, m);
      await expectSame(`down does not restore the state before ${m.name}:`, before);
      await rollBackOne(db, m);
      await expectSame(`down is not idempotent: ${m.name}`, before);
      await expectApplied(migrations.slice(0, k - 1));
      log(`down x2 ${m.name}`);
    }
    for (const m of [...migrations].reverse()) await rollBackOne(db, m);
    await expectSame('second full-chain down changed the empty database', snapshots[0] as CatalogSnapshot);
    log('down    whole chain again: no-op');
    await deploy(migrationsDir);
    await expectApplied(migrations);
    await expectSame('re-up of the whole chain differs from the first up', snapshots[migrations.length] as CatalogSnapshot);
    log(`up      whole chain again (${migrations.length} migrations): identical`);
    log(`round trip OK for ${path.basename(serviceDir)}`);
  } finally {
    await db.end().catch(() => undefined);
    await admin.query(`DROP DATABASE IF EXISTS "${dbName}" WITH (FORCE)`);
    await admin.end();
    await rm(stage, { recursive: true, force: true });
  }
}
```

`v2/libs/persistence-pg/src/cli/env-url.ts`:

```ts
// `--url-env <NAME>`: the URL is in $NAME, or — when unset and $NAME_FILE is set — in that file (secrets are files,
// spec T18, D61, D81).
import { readFileSync } from 'node:fs';

export function urlFromEnv(name: string, env: NodeJS.ProcessEnv = process.env): string {
  const direct = env[name];
  if (direct !== undefined && direct !== '') return direct;
  const file = env[`${name}_FILE`];
  if (file !== undefined && file !== '') {
    const value = readFileSync(file, 'utf8').trim();
    if (value !== '') return value;
    throw new Error(`${name}_FILE (${file}) is empty`);
  }
  throw new Error(`${name} is not set (nor ${name}_FILE)`);
}
```

`v2/libs/persistence-pg/src/cli/migrate-down.ts`:

```ts
#!/usr/bin/env node
// Usage (from a service directory):
//   jeeta-migrate-down --migrations prisma/migrations --url-env DATABASE_URL [--steps N | --all | --replay <name>]
import path from 'node:path';
import { parseArgs } from 'node:util';
import { migrateDown, type DownMode } from '../migrations/migrations';
import { urlFromEnv } from './env-url';

async function main(): Promise<void> {
  const { values } = parseArgs({
    options: {
      migrations: { type: 'string' },
      'url-env': { type: 'string', default: 'DATABASE_URL' },
      steps: { type: 'string' },
      all: { type: 'boolean', default: false },
      replay: { type: 'string' },
    },
    strict: true,
  });
  if (values.migrations === undefined) throw new Error('--migrations <dir> is required');
  const mode: DownMode = values.replay !== undefined ? { replay: values.replay } : values.all ? { all: true } : { steps: values.steps === undefined ? 1 : Number(values.steps) };
  const report = await migrateDown({ migrationsDir: path.resolve(values.migrations), databaseUrl: urlFromEnv(values['url-env']), mode });
  if (report.reverted.length === 0) console.log('nothing to roll back');
  for (const name of report.reverted) console.log(`rolled back ${name}`);
}

main().catch((e: unknown) => {
  console.error(`migrate-down: ${e instanceof Error ? e.message : 'failed'}`);
  process.exitCode = 1;
});
```

`v2/libs/persistence-pg/src/cli/roundtrip.ts`:

```ts
#!/usr/bin/env node
// Spec §11.2 gates 1 and 2 for one service, on a throw-away database created through ADMIN_DATABASE_URL.
// Usage (from a service directory): jeeta-migration-roundtrip --service-dir . --url-env DATABASE_URL
import { parseArgs } from 'node:util';
import { migrationRoundTrip } from '../migrations/roundtrip';
import { urlFromEnv } from './env-url';

async function main(): Promise<void> {
  const { values } = parseArgs({
    options: {
      'service-dir': { type: 'string', default: '.' },
      'url-env': { type: 'string', default: 'DATABASE_URL' },
      'admin-url-env': { type: 'string', default: 'ADMIN_DATABASE_URL' },
    },
    strict: true,
  });
  await migrationRoundTrip({ serviceDir: values['service-dir'], urlEnv: values['url-env'], adminDatabaseUrl: urlFromEnv(values['admin-url-env']) });
}

main().catch((e: unknown) => {
  console.error(`migration-roundtrip FAILED: ${e instanceof Error ? e.message : 'unknown error'}`);
  process.exitCode = 1;
});
```

`v2/libs/persistence-pg/src/index.ts`:

```ts
// @jeeta/persistence-pg — the Postgres adapters of the @jeeta/persistence ports, the job runner, the liveness inputs and
// the migration tools (docs/v2/contracts.md §3.4).
export type { SqlClient, PrismaLike, PgLogger } from './prisma-like';
export { txOf } from './prisma-like';
export type { MigrationEntry, DownMode, DownReport, CatalogSnapshot } from './migrations/migrations';
export { listMigrations, migrateUp, migrateDown, catalogSnapshot } from './migrations/migrations';
export { migrationRoundTrip } from './migrations/roundtrip';
```

Run: `pnpm --filter @jeeta/persistence-pg test`

Expected: `Tests: 2 passed, 2 total`.

- [ ] **Step 3: Add the shared-tables project the suites migrate**

The models are the `prisma` block of contracts §3.4.1 with the generator and datasource of §9.2 (output `../src/generated`); `migration.sql` is the five `sql` blocks of §3.4.1 (outbox, consumed_events, processed_commands, jobs, audit_log) and `down.sql` its down block — all written out here because the suites exercise exactly these bytes:

`v2/tests/libs-contract/prisma/schema.prisma`:

```prisma
// The five shared tables of docs/v2/contracts.md §3.4.1, for the Postgres contract suites of @jeeta/persistence-pg and
// @jeeta/bus-nats. Generator and datasource: contracts §9.2 (the URL is never in the schema).
generator client {
  provider               = "prisma-client"
  output                 = "../src/generated"
  moduleFormat           = "cjs"
  runtime                = "nodejs"
  generatedFileExtension = "ts"
  importFileExtension    = ""
}

datasource db {
  provider = "postgresql"
}

model OutboxEvent {
  id             String    @id
  tenantId       String
  type           String
  version        Int
  subject        String
  envelope       Json
  idempotencyKey String
  correlationId  String
  /// enum: queued | dispatched
  status         String    @default("queued")
  attempts       Int       @default(0)
  lastError      String?
  nextAttemptAt  DateTime  @default(now()) @db.Timestamptz(3)
  dispatchedAt   DateTime? @db.Timestamptz(3)
  streamSeq      BigInt?
  /// source-ledger republish counter: Nats-Msg-Id = id (0) or "<id>:r<n>"
  republishNo    Int       @default(0)
  createdAt      DateTime  @default(now()) @db.Timestamptz(3)

  @@unique([tenantId, idempotencyKey])
  @@index([status, nextAttemptAt])
  @@index([dispatchedAt])
  @@map("outbox")
}

model ConsumedEvent {
  tenantId   String
  consumer   String
  eventId    String
  eventType  String
  consumedAt DateTime @default(now()) @db.Timestamptz(3)

  @@id([tenantId, consumer, eventId])
  @@index([tenantId, consumedAt])
  @@map("consumed_events")
}

model ProcessedCommand {
  tenantId       String
  subject        String
  idempotencyKey String
  requestHash    String
  response       Json
  createdAt      DateTime @default(now()) @db.Timestamptz(3)

  @@id([tenantId, subject, idempotencyKey])
  @@index([tenantId, createdAt])
  @@map("processed_commands")
}

model Job {
  id            String    @id
  tenantId      String
  kind          String
  runAt         DateTime  @db.Timestamptz(3)
  payload       Json
  dedupKey      String?
  /// enum: PENDING | RUNNING | DONE | FAILED | CANCELLED
  status        String    @default("PENDING")
  attempts      Int       @default(0)
  maxAttempts   Int       @default(5)
  lastError     String?
  lockedAt      DateTime? @db.Timestamptz(3)
  lockedBy      String?
  completedAt   DateTime? @db.Timestamptz(3)
  correlationId String?
  createdAt     DateTime  @default(now()) @db.Timestamptz(3)
  updatedAt     DateTime  @updatedAt @db.Timestamptz(3)

  @@index([status, runAt])
  @@index([tenantId, kind])
  @@index([completedAt])
  @@map("jobs")
}

model AuditLog {
  id            String   @id
  tenantId      String
  at            DateTime @db.Timestamptz(3)
  /// enum: operator | service | system | probe
  actorKind     String
  actorId       String
  /// AUDIT_ACTIONS of the owning service (§8)
  action        String
  targetKind    String
  targetId      String?
  correlationId String?
  /// ids, codes, counts, booleans only — never message text or addresses
  detail        Json?

  @@index([tenantId, at])
  @@index([tenantId, targetKind, targetId])
  @@map("audit_log")
}
```

`v2/tests/libs-contract/prisma/migrations/20261002000000_baseline/migration.sql`:

```sql
-- shared table outbox (@jeeta/persistence-pg) — contracts §3.4.1
CREATE TABLE IF NOT EXISTS "outbox" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "type" TEXT NOT NULL,
    "version" INTEGER NOT NULL,
    "subject" TEXT NOT NULL,
    "envelope" JSONB NOT NULL,
    "idempotencyKey" TEXT NOT NULL,
    "correlationId" TEXT NOT NULL,
    "status" TEXT NOT NULL DEFAULT 'queued',
    "attempts" INTEGER NOT NULL DEFAULT 0,
    "lastError" TEXT,
    "nextAttemptAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "dispatchedAt" TIMESTAMPTZ(3),
    "streamSeq" BIGINT,
    "republishNo" INTEGER NOT NULL DEFAULT 0,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT "outbox_pkey" PRIMARY KEY ("id"),
    CONSTRAINT "outbox_status_check" CHECK ("status" IN ('queued', 'dispatched'))
);
CREATE UNIQUE INDEX IF NOT EXISTS "outbox_tenantId_idempotencyKey_key" ON "outbox"("tenantId", "idempotencyKey");
CREATE INDEX IF NOT EXISTS "outbox_status_nextAttemptAt_idx" ON "outbox"("status", "nextAttemptAt");
CREATE INDEX IF NOT EXISTS "outbox_dispatchedAt_idx" ON "outbox"("dispatchedAt");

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

-- shared table jobs (@jeeta/persistence-pg) — contracts §3.4.1
CREATE TABLE IF NOT EXISTS "jobs" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "kind" TEXT NOT NULL,
    "runAt" TIMESTAMPTZ(3) NOT NULL,
    "payload" JSONB NOT NULL,
    "dedupKey" TEXT,
    "status" TEXT NOT NULL DEFAULT 'PENDING',
    "attempts" INTEGER NOT NULL DEFAULT 0,
    "maxAttempts" INTEGER NOT NULL DEFAULT 5,
    "lastError" TEXT,
    "lockedAt" TIMESTAMPTZ(3),
    "lockedBy" TEXT,
    "completedAt" TIMESTAMPTZ(3),
    "correlationId" TEXT,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,
    CONSTRAINT "jobs_pkey" PRIMARY KEY ("id"),
    CONSTRAINT "jobs_status_check" CHECK ("status" IN ('PENDING', 'RUNNING', 'DONE', 'FAILED', 'CANCELLED'))
);
CREATE INDEX IF NOT EXISTS "jobs_status_runAt_idx" ON "jobs"("status", "runAt");
CREATE INDEX IF NOT EXISTS "jobs_tenantId_kind_idx" ON "jobs"("tenantId", "kind");
CREATE INDEX IF NOT EXISTS "jobs_completedAt_idx" ON "jobs"("completedAt");
-- Rescheduling collapses onto the same PENDING row (raw: Prisma cannot express WHERE).
CREATE UNIQUE INDEX IF NOT EXISTS "jobs_pending_dedup" ON "jobs"("tenantId", "kind", "dedupKey")
    WHERE "status" = 'PENDING' AND "dedupKey" IS NOT NULL;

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
```

`v2/tests/libs-contract/prisma/migrations/20261002000000_baseline/down.sql`:

```sql
-- shared tables (@jeeta/persistence-pg) — contracts §3.4.1
DROP TRIGGER IF EXISTS "audit_log_no_update" ON "audit_log";
DROP FUNCTION IF EXISTS "audit_log_no_update"();
DROP TABLE IF EXISTS "audit_log";
DROP TABLE IF EXISTS "jobs";
DROP TABLE IF EXISTS "processed_commands";
DROP TABLE IF EXISTS "consumed_events";
DROP TABLE IF EXISTS "outbox";
```

`v2/tests/libs-contract/prisma/migrations/migration_lock.toml`:

```toml
# Please do not edit this file manually
# It should be added in your version-control system (e.g., Git)
provider = "postgresql"
```

`v2/tests/libs-contract/prisma.config.ts`:

```ts
// The shared-tables project of the library contract suites (contracts §9.2 form): DATABASE_URL, or the trimmed
// content of the file named by DATABASE_URL_FILE; SHADOW_DATABASE_URL for authoring commands only.
import { readFileSync } from 'node:fs';
import { defineConfig } from 'prisma/config';

const file = process.env['DATABASE_URL_FILE'];
const url = process.env['DATABASE_URL'] ?? (file ? readFileSync(file, 'utf8').trim() : undefined);
const shadowDatabaseUrl = process.env['SHADOW_DATABASE_URL'];

export default defineConfig({
  schema: 'prisma/schema.prisma',
  migrations: { path: process.env['PRISMA_MIGRATIONS_PATH'] ?? 'prisma/migrations' },
  ...(url ? { datasource: { url, ...(shadowDatabaseUrl ? { shadowDatabaseUrl } : {}) } } : {}),
});
```

`v2/tests/libs-contract/src/db.ts`:

```ts
// The Prisma client of the shared tables, bound to one test schema (model queries are schema-qualified by Prisma,
// raw queries use the search_path of the runtime URL: both point at the suite's schema).
import { PrismaPg } from '@prisma/adapter-pg';
import { PrismaClient } from './generated/client';

export type { PrismaClient } from './generated/client';

export function sharedTablesClient(runtimeUrl: string, schema: string): PrismaClient {
  return new PrismaClient({ adapter: new PrismaPg({ connectionString: runtimeUrl, max: 5 }, { schema }) });
}

/** The directory createTestSchema migrates (it holds prisma.config.ts and prisma/migrations). */
export const SHARED_TABLES_DIR = `${__dirname}/..`;
```

`v2/tests/libs-contract/package.json`:

```json
{
  "name": "@jeeta/libs-contract-tests",
  "version": "0.0.0",
  "private": true,
  "scripts": {
    "prisma:generate": "prisma generate --config prisma.config.ts",
    "test": "jest --config jest.config.cjs",
    "test:contract": "jest --config jest.contract.config.cjs --runInBand"
  },
  "devDependencies": {
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*",
    "@jeeta/persistence": "workspace:*",
    "@jeeta/persistence-pg": "workspace:*",
    "@jeeta/platform": "workspace:*",
    "@jeeta/test-kit": "workspace:*",
    "@nats-io/jetstream": "catalog:",
    "@nats-io/kv": "catalog:",
    "@nats-io/transport-node": "catalog:",
    "@prisma/adapter-pg": "catalog:",
    "@prisma/client": "catalog:",
    "@types/pg": "catalog:",
    "pg": "catalog:",
    "prisma": "catalog:"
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
    { "path": "../../libs/persistence-pg/tsconfig.build.json" },
    { "path": "../../libs/platform/tsconfig.build.json" },
    { "path": "../../libs/test-kit/tsconfig.build.json" }
  ]
}
```

In `v2/.gitignore`, replace

```text
services/*/src/adapters/outbound/persistence/generated/
```

with

```text
services/*/src/adapters/outbound/persistence/generated/
tests/*/src/generated/
```

Run: `pnpm install && pnpm generate`

Expected: `✔ Generated Prisma Client (7.10.0) to ./src/generated in …ms` for `tests/libs-contract`.

- [ ] **Step 4: Write the failing contract tests (the tools, and the test kit's migrate step)**

`v2/tests/libs-contract/test/support.ts`:

```ts
// Shared helpers of the library contract suites.
import { startPostgres } from '@jeeta/test-kit';

export const silent = { debug: () => undefined, info: () => undefined, warn: () => undefined, error: () => undefined };

export { startPostgres };
```

`v2/tests/libs-contract/test/migrations.contract.spec.ts`:

```ts
// The reversible-migration tools (spec §11.2; contracts §3.4, §11 c.10–c.12) against real PostgreSQL: the round trip
// and its negative controls, the down runner's modes, the CLI's _FILE fallback, and the schema ↔ migrations parity gate.
import { execFile } from 'node:child_process';
import { chmodSync, cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { Client } from 'pg';
import { catalogSnapshot, listMigrations, migrateDown, migrateUp, migrationRoundTrip } from '@jeeta/persistence-pg';
import { removeTestContainers, requireDocker, type PgContainer } from '@jeeta/test-kit';
import { SHARED_TABLES_DIR } from '../src/db';
import { silent, startPostgres } from './support';

const run = (file: string, args: string[], opts: { cwd: string; env: NodeJS.ProcessEnv }): Promise<{ code: number; out: string }> =>
  new Promise((resolve) => {
    execFile(file, args, { ...opts, encoding: 'utf8' }, (error, stdout, stderr) => {
      resolve({ code: error === null ? 0 : typeof error.code === 'number' ? error.code : 1, out: `${stdout}${stderr}` });
    });
  });

/** A copy of the shared-tables project (schema, config, migrations) that a test may break; node_modules is linked. */
function serviceCopy(edit?: (dir: string) => void): string {
  const dir = mkdtempSync(path.join(tmpdir(), 'jeeta-mig-'));
  cpSync(path.join(SHARED_TABLES_DIR, 'prisma'), path.join(dir, 'prisma'), { recursive: true });
  cpSync(path.join(SHARED_TABLES_DIR, 'prisma.config.ts'), path.join(dir, 'prisma.config.ts'));
  symlinkSync(path.join(SHARED_TABLES_DIR, 'node_modules'), path.join(dir, 'node_modules'));
  edit?.(dir);
  return dir;
}
const SEED = '20261002000100_seed_probe_doc';
const addSeed = (dir: string): void => {
  const m = path.join(dir, 'prisma', 'migrations', SEED);
  mkdirSync(m);
  writeFileSync(path.join(m, 'migration.sql'), [
    `CREATE OR REPLACE FUNCTION "jobs_kind_guard"() RETURNS trigger LANGUAGE plpgsql AS $$`,
    `BEGIN IF NEW."kind" = '' THEN RAISE EXCEPTION 'empty kind'; END IF; RETURN NEW; END $$;`,
    `DROP TRIGGER IF EXISTS "jobs_kind_guard" ON "jobs";`,
    `CREATE TRIGGER "jobs_kind_guard" BEFORE INSERT ON "jobs" FOR EACH ROW EXECUTE FUNCTION "jobs_kind_guard"();`,
    `INSERT INTO "jobs" ("id","tenantId","kind","runAt","payload","createdAt","updatedAt")`,
    `VALUES ('01900000-0000-7000-8000-00000000000d','01900000-0000-7000-8000-000000000001','agent.seed','2026-10-02T00:00:00Z','{}','2026-10-02T00:00:00Z','2026-10-02T00:00:00Z')`,
    `ON CONFLICT DO NOTHING;`, ''].join('\n'));
  writeFileSync(path.join(m, 'down.sql'), [
    `DO $$ BEGIN IF to_regclass('jobs') IS NOT NULL THEN DELETE FROM "jobs" WHERE "id" = '01900000-0000-7000-8000-00000000000d'; END IF; END $$;`,
    `DROP TRIGGER IF EXISTS "jobs_kind_guard" ON "jobs";`,
    `DROP FUNCTION IF EXISTS "jobs_kind_guard"();`, ''].join('\n'));
};

let pg: PgContainer;
beforeAll(async () => {
  await requireDocker();
  pg = await startPostgres();
});
afterAll(async () => { await removeTestContainers(); });

describe('migration round trip (spec §11.2 gates 1 and 2)', () => {
  it('passes for the shared tables plus a seed with a $$ trigger function', async () => {
    const dir = serviceCopy(addSeed);
    const lines: string[] = [];
    await migrationRoundTrip({ serviceDir: dir, urlEnv: 'DATABASE_URL', adminDatabaseUrl: pg.adminUrl, logger: { info: (m) => lines.push(m), warn: () => undefined, error: () => undefined } });
    expect(lines).toEqual([
      'up      20261002000000_baseline', `up      ${SEED}`, `down x2 ${SEED}`, 'down x2 20261002000000_baseline',
      'down    whole chain again: no-op', 'up      whole chain again (2 migrations): identical', `round trip OK for ${path.basename(dir)}`,
    ]);
    rmSync(dir, { recursive: true, force: true });
  });

  it.each([
    ['a down.sql that forgets a table', (dir: string) => writeFileSync(path.join(dir, 'prisma/migrations/20261002000000_baseline/down.sql'),
      readFileSync(path.join(dir, 'prisma/migrations/20261002000000_baseline/down.sql'), 'utf8').replace('DROP TABLE IF EXISTS "jobs";\n', '')), /down does not restore/],
    ['a down.sql without IF EXISTS', (dir: string) => writeFileSync(path.join(dir, 'prisma/migrations/20261002000000_baseline/down.sql'),
      readFileSync(path.join(dir, 'prisma/migrations/20261002000000_baseline/down.sql'), 'utf8').replaceAll('IF EXISTS ', '')), /down\.sql of 20261002000000_baseline failed/],
    ['a seed whose down leaves its row', (dir: string) => { addSeed(dir); writeFileSync(path.join(dir, `prisma/migrations/${SEED}/down.sql`), 'SELECT 1;\n'); }, /down does not restore/],
    ['a missing down.sql', (dir: string) => rmSync(path.join(dir, 'prisma/migrations/20261002000000_baseline/down.sql')), /MISSING down\.sql/],
  ])('fails on %s', async (_label, edit, expected) => {
    const dir = serviceCopy(edit);
    await expect(migrationRoundTrip({ serviceDir: dir, urlEnv: 'DATABASE_URL', adminDatabaseUrl: pg.adminUrl, logger: silent })).rejects.toThrow(expected);
    rmSync(dir, { recursive: true, force: true });
  });
});

describe('down runner and CLI (contracts §11 c.10)', () => {
  const freshDb = async (): Promise<string> => {
    const name = `mig_${Math.random().toString(16).slice(2, 10)}`;
    const admin = new Client({ connectionString: pg.adminUrl });
    await admin.connect();
    await admin.query(`CREATE DATABASE "${name}"`);
    await admin.end();
    const url = new URL(pg.adminUrl);
    url.pathname = `/${name}`;
    return url.toString();
  };

  it('reverts the newest, N newest or all migrations, and replays one down.sql that is not recorded', async () => {
    const dir = serviceCopy(addSeed);
    const url = await freshDb();
    await migrateUp({ serviceDir: dir, env: { DATABASE_URL: url } });
    const migrationsDir = path.join(dir, 'prisma', 'migrations');
    expect(listMigrations(migrationsDir).map((m) => [m.name, m.hasDown])).toEqual([['20261002000000_baseline', true], [SEED, true]]);
    expect(await migrateDown({ migrationsDir, databaseUrl: url })).toEqual({ reverted: [SEED] });
    await migrateUp({ serviceDir: dir, env: { DATABASE_URL: url } });
    expect(await migrateDown({ migrationsDir, databaseUrl: url, mode: { steps: 2 } })).toEqual({ reverted: [SEED, '20261002000000_baseline'] });
    expect(await migrateDown({ migrationsDir, databaseUrl: url, mode: { all: true } })).toEqual({ reverted: [] });
    expect(await migrateDown({ migrationsDir, databaseUrl: url, mode: { replay: '20261002000000_baseline' } })).toEqual({ reverted: ['20261002000000_baseline'] });
    expect((await catalogSnapshot(url)).columns).toEqual([]);
    rmSync(dir, { recursive: true, force: true });
  });

  it('jeeta-migrate-down reads the URL from DATABASE_URL_FILE when DATABASE_URL is unset', async () => {
    const dir = serviceCopy();
    const url = await freshDb();
    await migrateUp({ serviceDir: dir, env: { DATABASE_URL: url } });
    const secret = path.join(dir, 'database_url');
    writeFileSync(secret, `${url}\n`);
    chmodSync(secret, 0o400);
    const cli = path.join(SHARED_TABLES_DIR, 'node_modules', '.bin', 'jeeta-migrate-down');
    const env: NodeJS.ProcessEnv = { ...process.env, DATABASE_URL_FILE: secret };
    delete env['DATABASE_URL'];
    const out = await run(cli, ['--migrations', 'prisma/migrations', '--url-env', 'DATABASE_URL', '--all'], { cwd: dir, env });
    expect(out).toEqual({ code: 0, out: 'rolled back 20261002000000_baseline\n' });
    rmSync(dir, { recursive: true, force: true });
  });
});

describe('schema ↔ migrations parity (spec §11.2 gate 3, contracts §11 c.12)', () => {
  const parity = async (dir: string): Promise<number> => {
    const admin = new Client({ connectionString: pg.adminUrl });
    await admin.connect();
    const shadow = `shadow_${Math.random().toString(16).slice(2, 10)}`;
    await admin.query(`CREATE DATABASE "${shadow}"`);
    const url = (db: string): string => { const u = new URL(pg.adminUrl); u.pathname = `/${db}`; return u.toString(); };
    const res = await run(path.join(dir, 'node_modules', '.bin', 'prisma'), ['migrate', 'diff', '--config', 'prisma.config.ts', '--from-migrations', 'prisma/migrations', '--to-schema', 'prisma/schema.prisma', '--exit-code'],
      { cwd: dir, env: { ...process.env, DATABASE_URL: url('postgres'), SHADOW_DATABASE_URL: url(shadow), CHECKPOINT_DISABLE: '1' } });
    await admin.query(`DROP DATABASE IF EXISTS "${shadow}" WITH (FORCE)`);
    await admin.end();
    return res.code;
  };
  it('exits 0 when the schema matches the migrations and 2 when it drifted', async () => {
    const same = serviceCopy();
    expect(await parity(same)).toBe(0);
    const drifted = serviceCopy((dir) => writeFileSync(path.join(dir, 'prisma/schema.prisma'),
      readFileSync(path.join(dir, 'prisma/schema.prisma'), 'utf8').replace('  correlationId  String\n', '  correlationId  String\n  drift          String?\n')));
    expect(await parity(drifted)).toBe(2);
    for (const d of [same, drifted]) rmSync(d, { recursive: true, force: true });
  });
});
```

In `v2/libs/test-kit/test/postgres.contract.spec.ts`, replace

```ts
  it('migrate (the default) is refused until plan 01b supplies migrateUp', async () => {
    await expect(createTestSchema(pg, { service: 'mail', serviceDir: '.' })).rejects.toThrow(/plan 01b/);
  });
```

with

```ts
  it('migrate (the default) runs migrateUp of @jeeta/persistence-pg in serviceDir: a directory without the Prisma CLI is refused by name', async () => {
    await expect(createTestSchema(pg, { service: 'mail', serviceDir: '.' })).rejects.toThrow(/^no Prisma CLI at \/.+\/node_modules\/\.bin\/prisma: /);
  });
```

Run: `pnpm --filter @jeeta/test-kit test:contract`

Expected: FAIL: 1 failed — `Expected pattern: /^no Prisma CLI at …/`, `Received message: "createTestSchema: migrate needs migrateUp from @jeeta/persistence-pg (plan 01b); pass { migrate: false }"`.

- [ ] **Step 5: Let `createTestSchema` migrate**

In `v2/libs/test-kit/package.json`, replace

```json
    "@jeeta/kernel": "workspace:*",
    "pg": "catalog:"
```

with

```json
    "@jeeta/kernel": "workspace:*",
    "@jeeta/persistence-pg": "workspace:*",
    "pg": "catalog:"
```

In `v2/libs/test-kit/tsconfig.json`, replace

```json
  "references": [
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" },
    { "path": "../bus-nats/tsconfig.build.json" }
  ]
```

with

```json
  "references": [
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" },
    { "path": "../bus-nats/tsconfig.build.json" },
    { "path": "../persistence-pg/tsconfig.build.json" }
  ]
```

In `v2/libs/test-kit/tsconfig.build.json`, replace

```json
  "references": [
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" },
    { "path": "../bus-nats/tsconfig.build.json" }
  ]
```

with

```json
  "references": [
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" },
    { "path": "../bus-nats/tsconfig.build.json" },
    { "path": "../persistence-pg/tsconfig.build.json" }
  ]
```

In `v2/libs/test-kit/src/postgres.ts`, replace

```ts
import type { ServiceName } from '@jeeta/contracts';
import { TEST_IMAGES, docker, ensureImage, labelArgs, publishedPort, randomName, waitForPort } from './docker';
```

with

```ts
import type { ServiceName } from '@jeeta/contracts';
import { migrateUp } from '@jeeta/persistence-pg';
import { TEST_IMAGES, docker, ensureImage, labelArgs, publishedPort, randomName, waitForPort } from './docker';
```

In `v2/libs/test-kit/src/postgres.ts`, replace

```ts
/** Creates database test_<service> once (admin), then a fresh schema t_<12 hex>. With migrate (default true) the
 *  service's migrations run into it: that step is migrateUp of @jeeta/persistence-pg, which plan 01b adds; until then
 *  only `migrate: false` is accepted. */
```

with

```ts
/** Creates database test_<service> once (admin), then a fresh schema t_<12 hex>. With migrate (default true) the
 *  service's migrations run into it: migrateUp({ serviceDir, env: { DATABASE_URL: migrateUrl } }) of
 *  @jeeta/persistence-pg (the service's prisma.config.ts reads DATABASE_URL, contracts §9.2). */
```

In `v2/libs/test-kit/src/postgres.ts`, delete

```ts
  if (opts.migrate !== false) {
    throw new Error('createTestSchema: migrate needs migrateUp from @jeeta/persistence-pg (plan 01b); pass { migrate: false }');
  }
```

In `v2/libs/test-kit/src/postgres.ts`, replace

```ts
  await withClient(runtimeUrl, (c) => c.query(`CREATE SCHEMA "${schema}"`));
  return {
```

with

```ts
  await withClient(runtimeUrl, (c) => c.query(`CREATE SCHEMA "${schema}"`));
  if (opts.migrate !== false) await migrateUp({ serviceDir: opts.serviceDir, env: { DATABASE_URL: migrateUrl } });
  return {
```

One more fix in the same file, found when a suite connected in the instant the image's init server restarts: `pg_isready` over the socket answers while that server (which listens on no TCP address) is still running, so the container was "healthy" before the real server listened. Ask over TCP:

In `v2/libs/test-kit/src/postgres.ts`, replace

```ts
'--health-cmd', 'pg_isready -U postgres -d postgres',
```

with

```ts
'--health-cmd', 'pg_isready -h 127.0.0.1 -U postgres -d postgres',
```

Run: `pnpm install && pnpm build && pnpm --filter @jeeta/test-kit test:contract && pnpm --filter @jeeta/libs-contract-tests test:contract test/migrations.contract.spec.ts`

Expected: the test kit `Tests: 7 passed, 7 total`; the tools `Tests: 8 passed, 8 total` (about 40 s) — the round trip of the shared tables plus a seed whose trigger function uses `$$` (`up`, `down x2` per step newest first, `down    whole chain again: no-op`, `up      whole chain again (2 migrations): identical`); its four negative controls (a missing `down.sql` → `MISSING down.sql in …`, a down that leaves a column, a non-idempotent down, a seed down that leaves its row — each refused with the diff); the down runner's default one step, `--steps 2`, `--all` and `--replay`; the CLI reading `DATABASE_URL_FILE`; and the parity gate (`prisma migrate diff --from-migrations … --to-schema … --exit-code`) exiting 0, then 2 after a drift. (`pnpm build` first: the CLI test runs the built bin.)

Run: `pnpm typecheck && pnpm lint && pnpm arch`

Expected: silent gates; `✔ no dependency violations found (…)`.

- [ ] **Step 6: Commit**

```bash
cd ..
git add v2/.gitignore v2/tsconfig.json v2/tsconfig.build.json v2/pnpm-lock.yaml v2/libs/persistence-pg v2/libs/test-kit v2/tests/libs-contract
git commit -m "feat(v2-persistence-pg): migration up, the down runner, the round trip gate and migrating test schemas"
cd v2
```

---

### Task 8: `@jeeta/persistence-pg` adapters — unit of work, inbox, command record, outbox, jobs, lock, audit — on the same suites

Contracts §3.4 and its fixed SQL (§3.4.1 "Statements the library uses"); spec §6.3 ("Outbox": the event row is written in the transaction of the change; "Inbox": the consumer claims `(consumer, eventId)` in the transaction of its effect; "Komut kaydı": `processed_commands` replays a repeat) and §13.1 (one suite per port, run against the fake and Postgres). `PrismaUnitOfWork` hands the use case a transaction handle `{ sql, afterCommit }` (`txOf` opens it), runs the after-commit hooks only on commit (the relay's and the job runner's `wake()`), and retries once when a unique violation on the command key shows another instance recorded the same command at the same moment. The job runner claims with `FOR UPDATE SKIP LOCKED`, refreshes the lock of a running job every `heartbeatEveryMs` so only a dead worker's job is reaped, and moves a stale job that collides with the pending-dedup index to `CANCELLED` (`SUPERSEDED`).

Lifts (copies whose content is replaced: the v2 contract changes the shape, the header of each file names what was kept): v1 `backend/src/modules/outbox/outbox.service.ts` lines 52-128 (append with a per-tenant idempotency key) and `outbox-worker.service.ts` lines 189-277 and 109-135 (claim `FOR UPDATE SKIP LOCKED`, backoff, `lastError`; prune) → `outbox-store.ts`, changed to one relay transaction that publishes and marks (no `dispatching` state, no reclaim sweep), the unique index instead of a read-then-insert guard, and the source-ledger `requeue`; v1 `backend/src/modules/marketing/scheduling/scheduled-job.service.ts` lines 36-106 and `scheduled-job-runner.service.ts` lines 109-181, 465-566, 590-681 → `jobs.ts`, with v1's product policy (`heldByPolicy`, lines 569-581) removed, a 1 s tick instead of a minute cron, and no advisory lock (SKIP LOCKED isolates workers); v1 `backend/src/common/scheduling/advisory-lock.ts` lines 26-76 (`pg_try_advisory_xact_lock` inside one interactive transaction) and 125-132 (`djb2`) → `exclusive-lock.ts`, without v1's cron-heartbeat table write and with an `AbortSignal` that fires at `timeoutMs`.

**Files:**
- Copy: `backend/src/modules/outbox/outbox.service.ts` → `v2/libs/persistence-pg/src/outbox-store.ts` (then replace its content)
- Copy: `backend/src/modules/marketing/scheduling/scheduled-job-runner.service.ts` → `v2/libs/persistence-pg/src/jobs.ts` (then replace its content)
- Copy: `backend/src/common/scheduling/advisory-lock.ts` → `v2/libs/persistence-pg/src/exclusive-lock.ts` (then replace its content)
- Create: `v2/libs/persistence-pg/src/unit-of-work.ts`, `src/liveness.ts`; Modify: `src/index.ts`
- Test: `v2/libs/persistence-pg/src/units.spec.ts`; `v2/tests/libs-contract/test/pg-subject.ts`, `persistence.pg.contract.spec.ts`, `job-runner.contract.spec.ts`

**Interfaces:**
- Consumes: Task 6 — the ports, `assertAuditDetail`, the suites of `persistence.cases.ts`, `memorySubject`; Task 7 — `prisma-like.ts`, `createTestSchema` migrating, `sharedTablesClient`, `SHARED_TABLES_DIR`, `silent`, `startPostgres`; plan 01a — `JOB_KIND_RE` (`@jeeta/contracts`).
- Produces: `@jeeta/persistence-pg` (contracts §3.4): `PrismaUnitOfWork(prisma, deps: { consumed; processed; clock }, opts?: { timeoutMs?; maxWaitMs? })`, `PgConsumedEvents(db)`, `PgProcessedCommands(db)`, `PgAuditLog(db)`, `PgOutboxStore(db, opts?: { relayTxTimeoutMs? })`, `OutboxEventSink(store, opts: { onAppended? })`, `PgJobQueue(db, deps: { ids; clock; onEnqueued? })`, `JobRunnerOptions`, `JobRunner` (`start`, `stop`, `restart`, `wake`, `stats`, `sampleStats`, `lastProgressMs`, `hasPendingWork`), `PgExclusiveLock(db, opts?: { logger? })`, `djb2(name)`, `pgPing(db, timeoutMs)`, `probeFreshPg(connectionString, timeoutMs)`.
- Produces: `v2/tests/libs-contract/test/pg-subject.ts`: `interface PgSchemaHandle { prisma; runtimeUrl; migrateUrl; dispose() }`, `migratedSchema(pg): Promise<PgSchemaHandle>`, `pgSubject(prisma): PersistenceSubject`.

- [ ] **Step 1: Write the failing tests**

`v2/libs/persistence-pg/src/units.spec.ts`:

```ts
import { djb2 } from './exclusive-lock';
import { isUniqueViolation } from './prisma-like';

describe('djb2 (v1 advisory-lock.ts:126-132)', () => {
  it('is the signed 32-bit hash v1 uses, stable across processes', () => {
    expect(djb2('')).toBe(5381);
    expect(djb2('a')).toBe(177670);
    expect(djb2('scheduled-job-runner')).toBe(djb2('scheduled-job-runner'));
    expect(Number.isInteger(djb2('x'.repeat(1000)))).toBe(true);
    expect(Math.abs(djb2('x'.repeat(1000)))).toBeLessThan(2 ** 31);
  });
});

describe('isUniqueViolation', () => {
  it('recognises pg, Prisma model and Prisma raw shapes', () => {
    expect(isUniqueViolation({ code: '23505' })).toBe(true);
    expect(isUniqueViolation({ code: 'P2002' })).toBe(true);
    expect(isUniqueViolation({ code: 'P2010', meta: { driverAdapterError: { cause: { originalCode: '23505', kind: 'UniqueConstraintViolation' } } } })).toBe(true);
    expect(isUniqueViolation({ code: 'P2010', meta: { driverAdapterError: { cause: { originalCode: '40001' } } } })).toBe(false);
    expect(isUniqueViolation(new Error('x'))).toBe(false);
  });
});
```

`v2/tests/libs-contract/test/pg-subject.ts`:

```ts
// The Postgres subject of the persistence port suites: one migrated schema of the shared-tables project per test
// (createTestSchema of @jeeta/test-kit), and the @jeeta/persistence-pg adapters on its Prisma client.
import { SystemClock, UuidV7Generator } from '@jeeta/kernel';
import {
  OutboxEventSink, PgAuditLog, PgConsumedEvents, PgExclusiveLock, PgJobQueue, PgOutboxStore, PgProcessedCommands, PrismaUnitOfWork,
} from '@jeeta/persistence-pg';
import { createTestSchema, type PgContainer } from '@jeeta/test-kit';
import { SHARED_TABLES_DIR, sharedTablesClient, type PrismaClient } from '../src/db';
import type { PersistenceSubject } from './persistence.cases';

export interface PgSchemaHandle { prisma: PrismaClient; runtimeUrl: string; migrateUrl: string; dispose(): Promise<void> }

export async function migratedSchema(pg: PgContainer): Promise<PgSchemaHandle> {
  const schema = await createTestSchema(pg, { service: 'auth', serviceDir: SHARED_TABLES_DIR });
  const prisma = sharedTablesClient(schema.runtimeUrl, schema.schema);
  return {
    prisma, runtimeUrl: schema.runtimeUrl, migrateUrl: schema.migrateUrl,
    dispose: async () => { await prisma.$disconnect(); await schema.drop(); },
  };
}

export function pgSubject(prisma: PrismaClient): PersistenceSubject {
  const clock = new SystemClock();
  const consumed = new PgConsumedEvents(prisma);
  const processed = new PgProcessedCommands(prisma);
  const outbox = new PgOutboxStore(prisma);
  return {
    uow: new PrismaUnitOfWork(prisma, { consumed, processed, clock }), consumed, processed, outbox,
    sink: new OutboxEventSink(outbox, {}), jobs: new PgJobQueue(prisma, { ids: new UuidV7Generator(clock), clock }),
    lock: new PgExclusiveLock(prisma), audit: new PgAuditLog(prisma),
    pendingJobs: async (kind) => prisma.$queryRawUnsafe<Array<{ id: string; payload: Record<string, unknown>; runAt: Date }>>(
      `SELECT "id", "payload", "runAt" FROM "jobs" WHERE "kind" = $1 AND "status" = 'PENDING' ORDER BY "id"`, kind),
    auditCount: async () => Number((await prisma.$queryRawUnsafe<Array<{ n: bigint }>>(`SELECT count(*) AS n FROM "audit_log"`))[0]?.n ?? 0),
  };
}
```

`v2/tests/libs-contract/test/persistence.pg.contract.spec.ts`:

```ts
import { requireDocker, removeTestContainers, type PgContainer } from '@jeeta/test-kit';
import { describeRepositoryContract } from '@jeeta/test-kit';
import { auditLogCases, exclusiveLockCases, jobQueueCases, outboxCases, unitOfWorkCases, type PersistenceSubject } from './persistence.cases';
import { memorySubject as memory } from './memory-subject';
import { migratedSchema, pgSubject } from './pg-subject';
import { startPostgres } from './support';

let pg: PgContainer;
beforeAll(async () => {
  await requireDocker();
  pg = await startPostgres();
});
afterAll(async () => {
  await removeTestContainers();
});

const postgres = async (): Promise<{ subject: PersistenceSubject; dispose(): Promise<void> }> => {
  const h = await migratedSchema(pg);
  return { subject: pgSubject(h.prisma), dispose: () => h.dispose() };
};

describe('Postgres adapters (real PostgreSQL 16, one schema per test)', () => {
  describeRepositoryContract('UnitOfWork + ConsumedEvents + ProcessedCommands', { memory, postgres }, unitOfWorkCases);
  describeRepositoryContract('OutboxStore', { memory, postgres }, outboxCases);
  describeRepositoryContract('JobQueue', { memory, postgres }, jobQueueCases);
  describeRepositoryContract('ExclusiveLock', { memory, postgres }, exclusiveLockCases);
  describeRepositoryContract('AuditLog', { memory, postgres }, auditLogCases);
});
```

`v2/tests/libs-contract/test/job-runner.contract.spec.ts`:

```ts
// JobRunner against real PostgreSQL (contracts §3.4): claim, outcomes, back-off, reschedule in place, reaping of a dead
// worker's job only, stats.
import { RealScheduler, SystemClock, UuidV7Generator } from '@jeeta/kernel';
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import { JobRunner, PgJobQueue } from '@jeeta/persistence-pg';
import type { JobHandler, JobResult } from '@jeeta/persistence';
import { removeTestContainers, requireDocker, type PgContainer } from '@jeeta/test-kit';
import { migratedSchema, type PgSchemaHandle } from './pg-subject';
import { silent, startPostgres } from './support';

const clock = new SystemClock();
const scheduler = new RealScheduler();
const until = async (what: string, cond: () => Promise<boolean>, ms = 15_000): Promise<void> => {
  const end = Date.now() + ms;
  while (!(await cond())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 100));
  }
};

let pg: PgContainer;
let h: PgSchemaHandle;
beforeAll(async () => {
  await requireDocker();
  pg = await startPostgres();
});
afterAll(async () => { await removeTestContainers(); });
beforeEach(async () => { h = await migratedSchema(pg); });
afterEach(async () => { await h.dispose(); });

const rows = (): Promise<Array<{ id: string; status: string; attempts: number; lastError: string | null; payload: Record<string, unknown>; runAt: Date }>> =>
  h.prisma.$queryRawUnsafe(`SELECT "id", "status", "attempts", "lastError", "payload", "runAt" FROM "jobs" ORDER BY "createdAt", "id"`);
const runner = (handlers: Record<string, JobHandler>, extra: Partial<ConstructorParameters<typeof JobRunner>[0]> = {}): JobRunner =>
  new JobRunner({ db: h.prisma, handlers, workerId: 'test-worker', clock, scheduler, logger: silent, tickMs: 100, ...extra });

describe('JobRunner (real PostgreSQL)', () => {
  it('runs due jobs, records done / fail / retry with back-off and reschedules in place', async () => {
    const queue = new PgJobQueue(h.prisma, { ids: new UuidV7Generator(clock), clock });
    const results: Record<string, JobResult> = {
      'agent.done': { kind: 'done' }, 'agent.fail': { kind: 'fail', error: 'BAD_INPUT' },
      'agent.retry': { kind: 'retry', error: 'LLM_DOWN', delayMs: 60_000 },
      'agent.again': { kind: 'reschedule', runAt: new Date(Date.now() + 3_600_000), payload: { step: 2 } },
    };
    for (const kind of Object.keys(results)) await queue.enqueue(null, { tenantId: DEFAULT_TENANT_ID, kind, runAt: new Date(), payload: { step: 1 } });
    const r = runner(Object.fromEntries(Object.entries(results).map(([k, v]) => [k, () => Promise.resolve(v)])));
    r.start();
    await until('all four settled', async () => (await rows()).every((j) => j.status !== 'RUNNING' && (j.status !== 'PENDING' || j.lastError !== null || (j.payload['step'] === 2))));
    await r.stop();
    const byKind = Object.fromEntries((await h.prisma.$queryRawUnsafe<Array<{ kind: string; status: string; attempts: number; lastError: string | null; payload: Record<string, unknown> }>>(
      `SELECT "kind", "status", "attempts", "lastError", "payload" FROM "jobs"`)).map((j) => [j.kind, j]));
    expect(byKind['agent.done']).toMatchObject({ status: 'DONE', attempts: 1, lastError: null });
    expect(byKind['agent.fail']).toMatchObject({ status: 'FAILED', lastError: 'BAD_INPUT' });
    expect(byKind['agent.retry']).toMatchObject({ status: 'PENDING', attempts: 1, lastError: 'LLM_DOWN' });
    expect(byKind['agent.again']).toMatchObject({ status: 'PENDING', attempts: 0, payload: { step: 2 } });
  });

  it('turns a thrown handler into a retry and fails the job after maxAttempts', async () => {
    const queue = new PgJobQueue(h.prisma, { ids: new UuidV7Generator(clock), clock });
    await queue.enqueue(null, { tenantId: DEFAULT_TENANT_ID, kind: 'agent.flaky', runAt: new Date(), payload: {}, maxAttempts: 2 });
    const r = runner({ 'agent.flaky': () => Promise.reject(new Error('boom')) }, { backoffBaseMs: 10 });
    r.start();
    await until('FAILED after 2 attempts', async () => (await rows())[0]?.status === 'FAILED');
    await r.stop();
    expect((await rows())[0]).toMatchObject({ attempts: 2, lastError: 'boom' });
  });

  it('keeps a live long job (lock refreshed) and reaps a dead worker\'s job', async () => {
    await h.prisma.$executeRawUnsafe(
      `INSERT INTO "jobs" ("id","tenantId","kind","runAt","payload","status","attempts","lockedAt","lockedBy","createdAt","updatedAt")
       VALUES ('01900000-0000-7000-8000-00000000d1ed', $1, 'agent.orphan', now(), '{}', 'RUNNING', 1, now() - interval '10 minutes', 'dead-worker', now(), now())`,
      DEFAULT_TENANT_ID,
    );
    let calls = 0;
    const r = runner({ 'agent.orphan': async () => { calls += 1; await new Promise((x) => setTimeout(x, 1_500)); return { kind: 'done' }; } },
      { reapAfterMs: 1_000, heartbeatEveryMs: 300 });
    r.start();
    await until('the orphan is reaped and done', async () => (await rows())[0]?.status === 'DONE');
    await r.stop();
    expect(calls).toBe(1);                                   // the live 1.5 s run outlived reapAfterMs and was not reaped
    expect((await rows())[0]?.attempts).toBe(2);
  });

  it('samples stats for the <svc>.jobs check', async () => {
    const queue = new PgJobQueue(h.prisma, { ids: new UuidV7Generator(clock), clock });
    await queue.enqueue(null, { tenantId: DEFAULT_TENANT_ID, kind: 'agent.later', runAt: new Date(Date.now() + 60_000), payload: {} });
    await queue.enqueue(null, { tenantId: DEFAULT_TENANT_ID, kind: 'agent.now', runAt: new Date(Date.now() - 5_000), payload: {} });
    const stats = await runner({}).sampleStats();
    expect(stats).toMatchObject({ pending: 2, due: 1, running: 0, failedLastHour: 0 });
    expect(stats.oldestDueAgeMs).toBeGreaterThanOrEqual(4_000);
  });
});
```

Run: `pnpm --filter @jeeta/persistence-pg test`

Expected: FAIL: `Cannot find module './exclusive-lock' from 'src/units.spec.ts'`.

- [ ] **Step 2: Implement the adapters (three of them as copies of v1 files whose content is replaced)**

Run: `cp ../backend/src/modules/outbox/outbox.service.ts libs/persistence-pg/src/outbox-store.ts && cp ../backend/src/modules/marketing/scheduling/scheduled-job-runner.service.ts libs/persistence-pg/src/jobs.ts && cp ../backend/src/common/scheduling/advisory-lock.ts libs/persistence-pg/src/exclusive-lock.ts`

Expected: no output. Replace the content of each copy with the file below.

`v2/libs/persistence-pg/src/unit-of-work.ts`:

```ts
// PrismaUnitOfWork, PgConsumedEvents, PgProcessedCommands, PgAuditLog (docs/v2/contracts.md §3.4; the fixed SQL of
// §3.4.1 "Statements the library uses").
import type { Clock, DomainError } from '@jeeta/kernel';
import {
  AbortUnitOfWork, assertAuditDetail,
  type AuditEntry, type AuditLog, type CommandKey, type ConsumedEvents, type DedupeKey, type ProcessedCommands,
  type StoredCommand, type TxHandle, type UnitOfWork, type UowOutcome,
} from '@jeeta/persistence';
import { isUniqueViolation, newPgTx, txOf, type PrismaLike, type SqlClient } from './prisma-like';

export class PgConsumedEvents implements ConsumedEvents {
  constructor(private readonly db: PrismaLike) {}
  /** INSERT with ON CONFLICT DO NOTHING; 'new' iff a row was inserted (return value 1). */
  async claim(tx: TxHandle, key: DedupeKey, at: Date): Promise<'new' | 'duplicate'> {
    const n = await txOf<SqlClient>(tx).$executeRawUnsafe(
      `INSERT INTO "consumed_events" ("tenantId", "consumer", "eventId", "eventType", "consumedAt")
       VALUES ($1, $2, $3, $4, $5) ON CONFLICT ("tenantId", "consumer", "eventId") DO NOTHING`,
      key.tenantId, key.consumer, key.eventId, key.eventType, at,
    );
    return n === 1 ? 'new' : 'duplicate';
  }
  prune(tenantId: string, before: Date): Promise<number> {
    return this.db.$executeRawUnsafe(`DELETE FROM "consumed_events" WHERE "tenantId" = $1 AND "consumedAt" < $2`, tenantId, before);
  }
}

export class PgProcessedCommands implements ProcessedCommands {
  constructor(private readonly db: PrismaLike) {}
  /** SELECT FOR UPDATE on (tenantId, subject, idempotencyKey) inside the caller's transaction. */
  async find(tx: TxHandle, key: { tenantId: string; subject: string; idempotencyKey: string }): Promise<StoredCommand | null> {
    const rows = await txOf<SqlClient>(tx).$queryRawUnsafe<Array<{ requestHash: string; response: unknown; createdAt: Date }>>(
      `SELECT "requestHash", "response", "createdAt" FROM "processed_commands"
       WHERE "tenantId" = $1 AND "subject" = $2 AND "idempotencyKey" = $3 FOR UPDATE`,
      key.tenantId, key.subject, key.idempotencyKey,
    );
    const row = rows[0];
    return row === undefined ? null : { requestHash: row.requestHash, response: row.response, createdAt: row.createdAt };
  }
  async record(tx: TxHandle, key: CommandKey, response: unknown, at: Date): Promise<void> {
    await txOf<SqlClient>(tx).$executeRawUnsafe(
      `INSERT INTO "processed_commands" ("tenantId", "subject", "idempotencyKey", "requestHash", "response", "createdAt")
       VALUES ($1, $2, $3, $4, $5::jsonb, $6)`,
      key.tenantId, key.subject, key.idempotencyKey, key.requestHash, JSON.stringify(response ?? null), at,
    );
  }
  prune(tenantId: string, before: Date): Promise<number> {
    return this.db.$executeRawUnsafe(`DELETE FROM "processed_commands" WHERE "tenantId" = $1 AND "createdAt" < $2`, tenantId, before);
  }
}

export class PgAuditLog implements AuditLog {
  constructor(private readonly db: PrismaLike) {}
  /** Rejects a detail that breaks the AuditEntry rule (no string over 120 characters, no '@'). */
  async append(tx: TxHandle, entry: AuditEntry): Promise<void> {
    assertAuditDetail(entry.detail);
    await txOf<SqlClient>(tx).$executeRawUnsafe(
      `INSERT INTO "audit_log" ("id", "tenantId", "at", "actorKind", "actorId", "action", "targetKind", "targetId", "correlationId", "detail")
       VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10::jsonb)`,
      entry.id, entry.tenantId, entry.at, entry.actor.kind, entry.actor.id, entry.action, entry.targetKind, entry.targetId,
      entry.correlationId, entry.detail === null ? null : JSON.stringify(entry.detail),
    );
  }
  /** The only DELETE on audit_log (the retention job, spec §10.1: 3 years). */
  prune(tenantId: string, before: Date): Promise<number> {
    return this.db.$executeRawUnsafe(`DELETE FROM "audit_log" WHERE "tenantId" = $1 AND "at" < $2`, tenantId, before);
  }
}

type RunOpts<T> = { dedupe?: DedupeKey; command?: CommandKey & { responseOf: (value: T) => unknown } };
class Rollback extends Error {
  constructor(readonly domainError: DomainError) { super('rollback'); }
}

export class PrismaUnitOfWork implements UnitOfWork {
  private readonly timeoutMs: number;
  private readonly maxWaitMs: number;
  constructor(
    private readonly prisma: PrismaLike,
    private readonly deps: { consumed: PgConsumedEvents; processed: PgProcessedCommands; clock: Clock },
    opts: { timeoutMs?: number; maxWaitMs?: number } = {},
  ) {
    this.timeoutMs = opts.timeoutMs ?? 10_000;
    this.maxWaitMs = opts.maxWaitMs ?? 2_000;
  }

  /** A new command key racing another delivery of the same key loses on the processed_commands primary key: its
   *  transaction rolls back and the whole run is retried once, which then finds the stored row (contracts §3.4.1). */
  async run<T>(fn: (tx: TxHandle) => Promise<T>, opts: RunOpts<T> = {}): Promise<UowOutcome<T>> {
    try {
      return await this.once(fn, opts);
    } catch (e) {
      if (opts.command !== undefined && isUniqueViolation(e)) return this.once(fn, opts);
      throw e;
    }
  }

  private async once<T>(fn: (tx: TxHandle) => Promise<T>, opts: RunOpts<T>): Promise<UowOutcome<T>> {
    const hooks: Array<() => void> = [];
    let outcome: UowOutcome<T>;
    try {
      outcome = await this.prisma.$transaction(async (sql) => {
        const tx = newPgTx(sql);
        const now = this.deps.clock.wallNow();
        if (opts.dedupe !== undefined && (await this.deps.consumed.claim(tx, opts.dedupe, now)) === 'duplicate') {
          return { kind: 'duplicate-event' } as const;
        }
        if (opts.command !== undefined) {
          const stored = await this.deps.processed.find(tx, opts.command);
          if (stored !== null) {
            return stored.requestHash === opts.command.requestHash
              ? ({ kind: 'replayed-command', response: stored.response, storedAt: stored.createdAt } as const)
              : ({ kind: 'idempotency-mismatch' } as const);
          }
        }
        let value: T;
        try {
          value = await fn(tx);
        } catch (e) {
          if (e instanceof AbortUnitOfWork) throw new Rollback(e.domainError);
          throw e;
        }
        if (opts.command !== undefined) await this.deps.processed.record(tx, opts.command, opts.command.responseOf(value), now);
        hooks.push(...tx.afterCommit);
        return { kind: 'ran', value } as const;
      }, { timeout: this.timeoutMs, maxWait: this.maxWaitMs });
    } catch (e) {
      if (e instanceof Rollback) return { kind: 'aborted', error: e.domainError };
      throw e;
    }
    for (const hook of hooks) hook();
    return outcome;
  }
}
```

`v2/libs/persistence-pg/src/outbox-store.ts`:

```ts
// PgOutboxStore and OutboxEventSink (docs/v2/contracts.md §3.4). Algorithm lifted from v1
// backend/src/modules/outbox/outbox.service.ts:52-128 (append with a per-tenant idempotency key) and
// outbox-worker.service.ts:189-277 (claim FOR UPDATE SKIP LOCKED, backoff, lastError) and :109-135 (prune), changed as
// the contract requires: one relay transaction publishes and marks (no 'dispatching' state, no reclaim sweep), the
// unique index (tenantId, idempotencyKey) replaces the read-then-insert guard, and source-ledger republish (requeue).
import { eventSubjectOf, parseEvent, type EventEnvelope, type EventType } from '@jeeta/contracts';
import type {
  EventSink, OutboxRow, OutboxStats, OutboxStore, RelayPublishResult, RequeueResult, TxHandle,
} from '@jeeta/persistence';
import { afterCommit, toNumber, txOf, type PrismaLike, type SqlClient } from './prisma-like';

interface RawRow {
  id: string; tenantId: string; type: string; version: number; subject: string; envelope: EventEnvelope;
  idempotencyKey: string; correlationId: string; status: 'queued' | 'dispatched'; attempts: number; lastError: string | null;
  nextAttemptAt: Date; dispatchedAt: Date | null; streamSeq: bigint | number | null; republishNo: number; createdAt: Date;
}
const toRow = (r: RawRow): OutboxRow => ({
  ...r,
  streamSeq: r.streamSeq === null ? null : BigInt(r.streamSeq),
});

export class PgOutboxStore implements OutboxStore {
  private readonly relayTxTimeoutMs: number;
  constructor(private readonly db: PrismaLike, opts: { relayTxTimeoutMs?: number } = {}) {
    this.relayTxTimeoutMs = opts.relayTxTimeoutMs ?? 30_000;
  }

  /** Validates every envelope with parseEvent(); ON CONFLICT ("tenantId","idempotencyKey") DO NOTHING. */
  async append(tx: TxHandle, events: ReadonlyArray<EventEnvelope<EventType>>, opts?: { idempotencyKeys?: ReadonlyArray<string | null> }): Promise<void> {
    const sql = txOf<SqlClient>(tx);
    for (const [i, event] of events.entries()) {
      const parsed = parseEvent(event);
      if (!parsed.ok) throw new TypeError(`outbox: event ${event.type} failed its schema (${parsed.error.message})`);
      await sql.$executeRawUnsafe(
        `INSERT INTO "outbox" ("id", "tenantId", "type", "version", "subject", "envelope", "idempotencyKey", "correlationId")
         VALUES ($1, $2, $3, $4, $5, $6::jsonb, $7, $8) ON CONFLICT ("tenantId", "idempotencyKey") DO NOTHING`,
        event.id, event.tenantId, event.type, event.version, eventSubjectOf(event.type), JSON.stringify(event),
        opts?.idempotencyKeys?.[i] ?? event.id, event.correlationId,
      );
    }
  }

  /** One transaction: due rows locked FOR UPDATE SKIP LOCKED in id order; publish() per row; success → dispatched;
   *  first failure → attempts+1, lastError, nextAttemptAt = now + backoffMs(attempts+1); stop. */
  relayBatch(limit: number, now: Date, publish: (row: OutboxRow) => Promise<RelayPublishResult>, backoffMs: (attempts: number) => number): Promise<{ published: number; failed: number }> {
    return this.db.$transaction(async (sql) => {
      const rows = await sql.$queryRawUnsafe<RawRow[]>(
        `SELECT * FROM "outbox" WHERE "status" = 'queued' AND "nextAttemptAt" <= $2 ORDER BY "id" LIMIT $1 FOR UPDATE SKIP LOCKED`,
        limit, now,
      );
      let published = 0;
      for (const raw of rows) {
        const row = toRow(raw);
        let result: RelayPublishResult;
        try {
          result = await publish(row);
        } catch (e) {
          result = { ok: false, error: e instanceof Error ? e.message : 'publish failed' };
        }
        if (!result.ok) {
          await sql.$executeRawUnsafe(
            `UPDATE "outbox" SET "attempts" = "attempts" + 1, "lastError" = $2, "nextAttemptAt" = $3 WHERE "id" = $1`,
            row.id, result.error.slice(0, 500), new Date(now.getTime() + backoffMs(row.attempts + 1)),
          );
          return { published, failed: 1 };
        }
        await sql.$executeRawUnsafe(
          `UPDATE "outbox" SET "status" = 'dispatched', "dispatchedAt" = $2, "streamSeq" = $3, "lastError" = NULL WHERE "id" = $1`,
          row.id, now, BigInt(result.streamSeq),
        );
        published += 1;
      }
      return { published, failed: 0 };
    }, { timeout: this.relayTxTimeoutMs, maxWait: 2_000 });
  }

  /** Source-ledger reconcilers (spec §6.3): a dispatched row goes back to queued with republishNo + 1. */
  async requeue(tx: TxHandle | null, tenantId: string, eventId: string, at: Date): Promise<RequeueResult> {
    const sql: SqlClient = tx === null ? this.db : txOf<SqlClient>(tx);
    const rows = await sql.$queryRawUnsafe<Array<{ republishNo: number }>>(
      `UPDATE "outbox" SET "status" = 'queued', "republishNo" = "republishNo" + 1, "nextAttemptAt" = $3,
              "attempts" = 0, "lastError" = NULL, "dispatchedAt" = NULL, "streamSeq" = NULL
       WHERE "tenantId" = $1 AND "id" = $2 AND "status" = 'dispatched' RETURNING "republishNo"`,
      tenantId, eventId, at,
    );
    const updated = rows[0];
    if (updated !== undefined) return { result: 'requeued', republishNo: updated.republishNo };
    const still = await sql.$queryRawUnsafe<Array<{ n: unknown }>>(
      `SELECT count(*) AS n FROM "outbox" WHERE "tenantId" = $1 AND "id" = $2`, tenantId, eventId,
    );
    return toNumber(still[0]?.n) > 0 ? { result: 'still-queued' } : { result: 'missing' };
  }

  prune(dispatchedBefore: Date): Promise<number> {
    return this.db.$executeRawUnsafe(`DELETE FROM "outbox" WHERE "status" = 'dispatched' AND "dispatchedAt" < $1`, dispatchedBefore);
  }

  async stats(now: Date): Promise<OutboxStats> {
    const rows = await this.db.$queryRawUnsafe<Array<{ pending: unknown; oldest: Date | null }>>(
      `SELECT count(*) AS pending, min("createdAt") AS oldest FROM "outbox" WHERE "status" = 'queued'`,
    );
    const oldest = rows[0]?.oldest ?? null;
    return {
      pending: toNumber(rows[0]?.pending),
      oldestPendingAgeMs: oldest === null ? null : Math.max(now.getTime() - oldest.getTime(), 0),
      sampledAt: now.toISOString(),
    };
  }
}

/** EventSink over an OutboxStore; onAppended (→ relay.wake()) runs after the caller's transaction commits. */
export class OutboxEventSink implements EventSink {
  constructor(private readonly store: OutboxStore, private readonly opts: { onAppended?: () => void }) {}
  async emit(tx: TxHandle, events: ReadonlyArray<EventEnvelope<EventType>>, opts?: { idempotencyKeys?: ReadonlyArray<string | null> }): Promise<void> {
    await this.store.append(tx, events, opts);
    const wake = this.opts.onAppended;
    if (wake !== undefined && events.length > 0) afterCommit(tx, wake);
  }
}
```

`v2/libs/persistence-pg/src/jobs.ts`:

```ts
// PgJobQueue and JobRunner (docs/v2/contracts.md §3.4). Algorithm lifted from v1
// backend/src/modules/marketing/scheduling/scheduled-job.service.ts:36-106 (dedup-collapsing schedule, cancel) and
// scheduled-job-runner.service.ts:109-181, 465-566, 590-681 (overlap guard, claim FOR UPDATE SKIP LOCKED, per-row
// outcome, backoff, reschedule-in-place) with the v1 product policy removed (heldByPolicy :569-581 and the claim's
// policy predicates), a 1 s tick instead of a minute cron, no advisory lock (SKIP LOCKED already isolates workers),
// the pending-dedup unique index of §3.4.1, and a lock refresh while a handler runs so only a dead worker is reaped.
import { JOB_KIND_RE } from '@jeeta/contracts';
import { JOBS_FINISHED_RETENTION_MS } from '@jeeta/persistence';
import type { Clock, IdGenerator, Scheduler, TimerHandle } from '@jeeta/kernel';
import type { JobHandler, JobQueue, JobRecord, JobResult, JobStats, NewJob, TxHandle } from '@jeeta/persistence';
import { afterCommit, isUniqueViolation, toNumber, txOf, type PgLogger, type PrismaLike, type SqlClient } from './prisma-like';

export class PgJobQueue implements JobQueue {
  constructor(private readonly db: PrismaLike, private readonly deps: { ids: IdGenerator; clock: Clock; onEnqueued?: () => void }) {}

  async enqueue(tx: TxHandle | null, job: NewJob): Promise<{ id: string; deduplicated: boolean }> {
    if (!JOB_KIND_RE.test(job.kind)) throw new TypeError(`job kind ${job.kind} does not match JOB_KIND_RE`);
    const sql: SqlClient = tx === null ? this.db : txOf<SqlClient>(tx);
    const now = this.deps.clock.wallNow();
    const values = [this.deps.ids.next(), job.tenantId, job.kind, job.runAt, JSON.stringify(job.payload), job.dedupKey ?? null, job.maxAttempts ?? 5, job.correlationId ?? null, now];
    const insert = `INSERT INTO "jobs" ("id","tenantId","kind","runAt","payload","dedupKey","maxAttempts","correlationId","createdAt","updatedAt")
      VALUES ($1,$2,$3,$4,$5::jsonb,$6,$7,$8,$9,$9)`;
    const conflict = `ON CONFLICT ("tenantId","kind","dedupKey") WHERE "status" = 'PENDING' AND "dedupKey" IS NOT NULL`;
    let result: { id: string; deduplicated: boolean };
    if (job.dedupKey === undefined) {
      await sql.$executeRawUnsafe(insert, ...values);
      result = { id: values[0] as string, deduplicated: false };
    } else if ((job.onDuplicate ?? 'keep') === 'replace') {
      const rows = await sql.$queryRawUnsafe<Array<{ id: string; deduplicated: boolean }>>(
        `${insert} ${conflict} DO UPDATE SET "payload" = EXCLUDED."payload", "runAt" = EXCLUDED."runAt", "updatedAt" = EXCLUDED."updatedAt"
         RETURNING "id", (xmax <> 0) AS "deduplicated"`, ...values);
      result = rows[0] ?? { id: values[0] as string, deduplicated: false };
    } else {
      result = await this.keep(sql, `${insert} ${conflict} DO NOTHING RETURNING "id"`, values, job);
    }
    const wake = this.deps.onEnqueued;
    if (wake !== undefined) afterCommit(tx, wake);
    return result;
  }

  private async keep(sql: SqlClient, statement: string, values: unknown[], job: NewJob): Promise<{ id: string; deduplicated: boolean }> {
    for (let attempt = 0; attempt < 3; attempt += 1) {
      const inserted = await sql.$queryRawUnsafe<Array<{ id: string }>>(statement, ...values);
      if (inserted[0] !== undefined) return { id: inserted[0].id, deduplicated: false };
      const existing = await sql.$queryRawUnsafe<Array<{ id: string }>>(
        `SELECT "id" FROM "jobs" WHERE "tenantId" = $1 AND "kind" = $2 AND "dedupKey" = $3 AND "status" = 'PENDING' LIMIT 1`,
        job.tenantId, job.kind, job.dedupKey,
      );
      if (existing[0] !== undefined) return { id: existing[0].id, deduplicated: true };
      // the PENDING row was claimed between the two statements: insert again
    }
    throw new Error(`enqueue ${job.kind}/${job.dedupKey ?? ''}: the pending row keeps changing`);
  }

  async cancel(tx: TxHandle | null, tenantId: string, kind: string, dedupKey: string): Promise<number> {
    const sql: SqlClient = tx === null ? this.db : txOf<SqlClient>(tx);
    const now = this.deps.clock.wallNow();
    return sql.$executeRawUnsafe(
      `UPDATE "jobs" SET "status" = 'CANCELLED', "completedAt" = $4, "updatedAt" = $4
       WHERE "tenantId" = $1 AND "kind" = $2 AND "dedupKey" = $3 AND "status" = 'PENDING'`,
      tenantId, kind, dedupKey, now,
    );
  }
}

export interface JobRunnerOptions {
  db: PrismaLike; handlers: Readonly<Record<string, JobHandler>>; workerId: string;
  clock: Clock; scheduler: Scheduler; logger: PgLogger;
  tickMs?: number; batchSize?: number; concurrency?: number; reapAfterMs?: number; heartbeatEveryMs?: number;
  backoffBaseMs?: number; backoffMaxMs?: number; statsEveryMs?: number; pruneEveryMs?: number;
}

interface ClaimedRow {
  id: string; tenantId: string; kind: string; runAt: Date; payload: Record<string, unknown>; dedupKey: string | null;
  attempts: number; maxAttempts: number; correlationId: string | null; createdAt: Date;
}

export class JobRunner {
  private readonly o: Required<Omit<JobRunnerOptions, 'handlers'>> & { handlers: Readonly<Record<string, JobHandler>> };
  private readonly running = new Map<string, { promise: Promise<void>; abort: AbortController }>();
  private timers: TimerHandle[] = [];
  private started = false;
  private ticking = false;
  private lastProgress: number;
  private lastStats: JobStats | null = null;
  private lastPruneMs = Number.NEGATIVE_INFINITY;
  private lastStatsMs = Number.NEGATIVE_INFINITY;

  constructor(opts: JobRunnerOptions) {
    this.o = {
      tickMs: 1000, batchSize: 20, concurrency: 4, reapAfterMs: 60_000, heartbeatEveryMs: 20_000,
      backoffBaseMs: 30_000, backoffMaxMs: 3_600_000, statsEveryMs: 5_000, pruneEveryMs: 3_600_000, ...opts,
    };
    if (this.o.heartbeatEveryMs >= this.o.reapAfterMs / 2) throw new Error('JobRunner: heartbeatEveryMs must be < reapAfterMs / 2');
    this.lastProgress = this.o.clock.monotonicMs();
  }

  start(): void {
    if (this.started) return;
    this.started = true;
    this.schedule(0);
  }
  /** Stops claiming and awaits running handlers (the process exit at the shutdown deadline ends what is left). */
  async stop(): Promise<void> {
    this.started = false;
    for (const t of this.timers) t.cancel();
    this.timers = [];
    while (this.ticking || this.running.size > 0) {
      await Promise.allSettled([...this.running.values()].map((r) => r.promise));
      if (this.ticking) await new Promise<void>((resolve) => { this.o.scheduler.setTimeout(resolve, 10); });
    }
  }
  async restart(): Promise<void> {
    await this.stop();
    this.start();
  }
  wake(): void {
    if (this.started && !this.ticking) this.schedule(0);
  }
  stats(): JobStats | null { return this.lastStats; }
  lastProgressMs(): number { return this.lastProgress; }
  hasPendingWork(): boolean { return (this.lastStats?.due ?? 0) > 0; }

  /** One fresh query (the `<svc>.jobs` sampler). */
  async sampleStats(): Promise<JobStats> {
    const now = this.o.clock.wallNow();
    const rows = await this.o.db.$queryRawUnsafe<Array<{ pending: unknown; due: unknown; running: unknown; oldest: Date | null; failed: unknown }>>(
      `SELECT count(*) FILTER (WHERE "status" = 'PENDING') AS pending,
              count(*) FILTER (WHERE "status" = 'PENDING' AND "runAt" <= $1) AS due,
              count(*) FILTER (WHERE "status" = 'RUNNING') AS running,
              min("runAt") FILTER (WHERE "status" = 'PENDING' AND "runAt" <= $1) AS oldest,
              count(*) FILTER (WHERE "status" = 'FAILED' AND "completedAt" > $2) AS failed
       FROM "jobs"`,
      now, new Date(now.getTime() - 3_600_000),
    );
    const r = rows[0];
    return {
      pending: toNumber(r?.pending), due: toNumber(r?.due), running: toNumber(r?.running),
      oldestDueAgeMs: r?.oldest ? Math.max(now.getTime() - r.oldest.getTime(), 0) : null,
      failedLastHour: toNumber(r?.failed), sampledAt: now.toISOString(),
    };
  }

  private schedule(ms: number): void {
    this.timers.push(this.o.scheduler.setTimeout(() => { void this.tick(); }, ms));
  }

  private async tick(): Promise<void> {
    if (!this.started || this.ticking) return;
    this.ticking = true;
    try {
      const mono = this.o.clock.monotonicMs();
      await this.reap();
      const free = this.o.concurrency - this.running.size;
      if (free > 0) for (const job of await this.claim(Math.min(free, this.o.batchSize))) this.launch(job);
      if (mono - this.lastStatsMs >= this.o.statsEveryMs) {
        this.lastStats = await this.sampleStats();
        this.lastStatsMs = mono;
      }
      if (mono - this.lastPruneMs >= this.o.pruneEveryMs) {
        await this.o.db.$executeRawUnsafe(
          `DELETE FROM "jobs" WHERE "status" IN ('DONE', 'FAILED', 'CANCELLED') AND "completedAt" < $1`,
          new Date(this.o.clock.wallNow().getTime() - JOBS_FINISHED_RETENTION_MS),
        );
        this.lastPruneMs = mono;
      }
      this.lastProgress = this.o.clock.monotonicMs();
    } catch (e) {
      this.o.logger.error('job runner tick failed', { error: e instanceof Error ? e.message : 'unknown' });
    } finally {
      this.ticking = false;
      if (this.started) this.schedule(this.o.tickMs);
    }
  }

  /** RUNNING rows whose lock was not refreshed for reapAfterMs belong to a dead worker: back to PENDING. A row that
   *  cannot go back because a newer PENDING row holds its dedup key is superseded: CANCELLED. */
  private async reap(): Promise<void> {
    const now = this.o.clock.wallNow();
    const stale = await this.o.db.$queryRawUnsafe<Array<{ id: string }>>(
      `SELECT "id" FROM "jobs" WHERE "status" = 'RUNNING' AND "lockedAt" < $1 ORDER BY "id" LIMIT 100`,
      new Date(now.getTime() - this.o.reapAfterMs),
    );
    for (const { id } of stale) {
      await this.settle(id, `UPDATE "jobs" SET "status" = 'PENDING', "lockedAt" = NULL, "lockedBy" = NULL, "updatedAt" = $2 WHERE "id" = $1 AND "status" = 'RUNNING'`, [id, now]);
      this.o.logger.warn('job reaped from a dead worker', { jobId: id });
    }
  }

  private async claim(limit: number): Promise<ClaimedRow[]> {
    const kinds = Object.keys(this.o.handlers);
    if (kinds.length === 0 || limit <= 0) return [];
    return this.o.db.$queryRawUnsafe<ClaimedRow[]>(
      `UPDATE "jobs" SET "status" = 'RUNNING', "lockedAt" = $3, "lockedBy" = $4, "attempts" = "attempts" + 1, "updatedAt" = $3
       WHERE "id" IN (
         SELECT "id" FROM "jobs"
         WHERE "status" = 'PENDING' AND "runAt" <= $3 AND "kind" = ANY($1)
         ORDER BY "runAt", "id" LIMIT $2 FOR UPDATE SKIP LOCKED)
       RETURNING *`,
      kinds, limit, this.o.clock.wallNow(), this.o.workerId,
    );
  }

  private launch(row: ClaimedRow): void {
    const abort = new AbortController();
    const handler = this.o.handlers[row.kind];
    const job: JobRecord = {
      id: row.id, tenantId: row.tenantId, kind: row.kind, runAt: row.runAt, payload: row.payload, dedupKey: row.dedupKey,
      attempts: row.attempts, maxAttempts: row.maxAttempts, correlationId: row.correlationId, createdAt: row.createdAt,
    };
    const lock: { timer: TimerHandle | null } = { timer: null };
    const refresh = (): void => {
      lock.timer = this.o.scheduler.setTimeout(() => {
        void this.o.db.$executeRawUnsafe(
          `UPDATE "jobs" SET "lockedAt" = $3, "updatedAt" = $3 WHERE "id" = $1 AND "status" = 'RUNNING' AND "lockedBy" = $2`,
          row.id, this.o.workerId, this.o.clock.wallNow(),
        ).catch(() => undefined);
        refresh();
      }, this.o.heartbeatEveryMs);
    };
    refresh();
    const promise = (async () => {
      let result: JobResult;
      try {
        result = handler === undefined ? { kind: 'fail', error: `no handler for ${row.kind}` } : await handler(job, abort.signal);
      } catch (e) {
        result = { kind: 'retry', error: e instanceof Error ? e.message : 'handler threw' };
      } finally {
        lock.timer?.cancel();
      }
      await this.finish(job, result).catch((e: unknown) => {
        this.o.logger.error('job outcome not recorded', { jobId: job.id, error: e instanceof Error ? e.message : 'unknown' });
      });
    })().finally(() => {
      this.running.delete(row.id);
      if (this.started) this.wake();
    });
    this.running.set(row.id, { promise, abort });
  }

  private async finish(job: JobRecord, result: JobResult): Promise<void> {
    const now = this.o.clock.wallNow();
    switch (result.kind) {
      case 'done':
        await this.o.db.$executeRawUnsafe(`UPDATE "jobs" SET "status" = 'DONE', "completedAt" = $2, "lastError" = NULL, "lockedAt" = NULL, "updatedAt" = $2 WHERE "id" = $1`, job.id, now);
        return;
      case 'fail':
        await this.failed(job, result.error, now);
        return;
      case 'retry': {
        if (job.attempts >= job.maxAttempts) {
          await this.failed(job, result.error, now);
          return;
        }
        const delay = result.delayMs ?? Math.min(this.o.backoffBaseMs * 2 ** (job.attempts - 1), this.o.backoffMaxMs);
        await this.settle(job.id, `UPDATE "jobs" SET "status" = 'PENDING', "runAt" = $3, "lastError" = $4, "lockedAt" = NULL, "lockedBy" = NULL, "updatedAt" = $2 WHERE "id" = $1`,
          [job.id, now, new Date(now.getTime() + delay), result.error.slice(0, 500)]);
        this.o.logger.warn('job will retry', { jobId: job.id, kind: job.kind, attempts: job.attempts });
        return;
      }
      case 'reschedule':
        await this.settle(job.id, `UPDATE "jobs" SET "status" = 'PENDING', "runAt" = $3, "payload" = COALESCE($4::jsonb, "payload"), "attempts" = GREATEST("attempts" - 1, 0), "lastError" = NULL, "lockedAt" = NULL, "lockedBy" = NULL, "updatedAt" = $2 WHERE "id" = $1`,
          [job.id, now, result.runAt, result.payload === undefined ? null : JSON.stringify(result.payload)]);
        return;
    }
  }

  private async failed(job: JobRecord, error: string, now: Date): Promise<void> {
    await this.o.db.$executeRawUnsafe(`UPDATE "jobs" SET "status" = 'FAILED', "lastError" = $3, "completedAt" = $2, "lockedAt" = NULL, "updatedAt" = $2 WHERE "id" = $1`, job.id, now, error.slice(0, 500));
    this.o.logger.error('job failed for good', { jobId: job.id, kind: job.kind, attempts: job.attempts });
  }

  /** A RUNNING → PENDING write; when a newer PENDING row holds the dedup key, this one is superseded: CANCELLED. */
  private async settle(id: string, statement: string, values: unknown[]): Promise<void> {
    try {
      await this.o.db.$executeRawUnsafe(statement, ...values);
    } catch (e) {
      if (!isUniqueViolation(e)) throw e;
      await this.o.db.$executeRawUnsafe(
        `UPDATE "jobs" SET "status" = 'CANCELLED', "lastError" = 'SUPERSEDED', "completedAt" = $2, "lockedAt" = NULL, "updatedAt" = $2 WHERE "id" = $1`,
        id, this.o.clock.wallNow(),
      );
    }
  }
}
```

`v2/libs/persistence-pg/src/exclusive-lock.ts`:

```ts
// PgExclusiveLock (docs/v2/contracts.md §3.4), lifted from v1 backend/src/common/scheduling/advisory-lock.ts:26-76
// and :125-132 (djb2): pg_try_advisory_xact_lock inside ONE interactive transaction pins acquire, hold and release to
// one connection and releases at COMMIT/ROLLBACK. The v1 cron-heartbeat table write is dropped (v2 tickers report
// through their own checks) and the body gets an AbortSignal that fires at timeoutMs.
import type { ExclusiveLock } from '@jeeta/persistence';
import type { PgLogger, PrismaLike } from './prisma-like';

/** Deterministic 32-bit hash (v1 advisory-lock.ts:126-132), stable across processes. */
export function djb2(name: string): number {
  let hash = 5381;
  for (let i = 0; i < name.length; i += 1) hash = ((hash << 5) + hash + name.charCodeAt(i)) | 0;
  return hash;
}

export class PgExclusiveLock implements ExclusiveLock {
  constructor(private readonly db: PrismaLike, private readonly opts: { logger?: PgLogger } = {}) {}
  async runExclusive(name: string, fn: (signal: AbortSignal) => Promise<void>, opts?: { timeoutMs?: number }): Promise<'ran' | 'skipped'> {
    const timeoutMs = opts?.timeoutMs ?? 300_000;
    let ran = false;
    await this.db.$transaction(async (tx) => {
      const rows = await tx.$queryRawUnsafe<Array<{ locked: boolean }>>(`SELECT pg_try_advisory_xact_lock($1::int) AS locked`, djb2(name));
      if (rows[0]?.locked !== true) {
        this.opts.logger?.info('exclusive lock held elsewhere: skipped', { lock: name });
        return;
      }
      ran = true;
      const controller = new AbortController();
      const timer = setTimeout(() => controller.abort(), timeoutMs);
      try {
        await fn(controller.signal);
      } finally {
        clearTimeout(timer);
      }
    }, { maxWait: 5_000, timeout: timeoutMs + 5_000 });
    return ran ? 'ran' : 'skipped';
  }
}
```

`v2/libs/persistence-pg/src/liveness.ts`:

```ts
// The two liveness inputs (docs/v2/contracts.md §3.4): the `<svc>.db` sampler and the watchdog's fresh connection.
import { Client } from 'pg';
import type { SqlClient } from './prisma-like';

const within = <T>(p: Promise<T>, ms: number, what: string): Promise<T> =>
  new Promise<T>((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(`${what} timed out after ${ms} ms`)), ms);
    p.then((v) => { clearTimeout(timer); resolve(v); }, (e: unknown) => { clearTimeout(timer); reject(e instanceof Error ? e : new Error(what)); });
  });

/** SELECT 1 through the service's client within timeoutMs; the `<svc>.db` sampler (spec §9.1 K1). */
export async function pgPing(db: SqlClient, timeoutMs: number): Promise<void> {
  await within(db.$queryRawUnsafe('SELECT 1'), timeoutMs, 'pgPing');
}

/** Watchdog input (spec §6.4): a NEW pg.Client (not the pool) connects, runs SELECT 1, ends; true iff it all
 *  happened within timeoutMs. */
export async function probeFreshPg(connectionString: string, timeoutMs: number): Promise<boolean> {
  const client = new Client({ connectionString, connectionTimeoutMillis: timeoutMs, query_timeout: timeoutMs });
  try {
    await within((async () => {
      await client.connect();
      await client.query('SELECT 1');
    })(), timeoutMs, 'probeFreshPg');
    return true;
  } catch {
    return false;
  } finally {
    await client.end().catch(() => undefined);
  }
}
```

`v2/libs/persistence-pg/src/index.ts`:

```ts
// @jeeta/persistence-pg — the Postgres adapters of the @jeeta/persistence ports, the job runner, the liveness inputs and
// the migration tools (docs/v2/contracts.md §3.4).
export type { SqlClient, PrismaLike, PgLogger } from './prisma-like';
export { txOf } from './prisma-like';
export { PrismaUnitOfWork, PgConsumedEvents, PgProcessedCommands, PgAuditLog } from './unit-of-work';
export { PgOutboxStore, OutboxEventSink } from './outbox-store';
export type { JobRunnerOptions } from './jobs';
export { PgJobQueue, JobRunner } from './jobs';
export { PgExclusiveLock, djb2 } from './exclusive-lock';
export { pgPing, probeFreshPg } from './liveness';
export type { MigrationEntry, DownMode, DownReport, CatalogSnapshot } from './migrations/migrations';
export { listMigrations, migrateUp, migrateDown, catalogSnapshot } from './migrations/migrations';
export { migrationRoundTrip } from './migrations/roundtrip';
```

Run: `pnpm --filter @jeeta/persistence-pg test`

Expected: `Tests: 4 passed, 4 total`.

- [ ] **Step 3: Run the port suites on PostgreSQL**

Run: `pnpm --filter @jeeta/libs-contract-tests test:contract test/persistence.pg.contract.spec.ts test/job-runner.contract.spec.ts`

Expected: `Tests: 42 passed, 42 total` (about 60 s): the same 19 cases on the fakes and on PostgreSQL 16 (one migrated schema per test), plus the job runner — done / fail / retry with back-off / reschedule in place, a thrown handler retried and failed after `maxAttempts`, a live long job kept (lock refreshed) while a dead worker's job is reaped, and the `<svc>.jobs` stats.

Run: `pnpm build && pnpm typecheck && pnpm lint && pnpm arch`

Expected: silent gates; `✔ no dependency violations found (…)`.

- [ ] **Step 4: Commit**

```bash
cd ..
git add v2/libs/persistence-pg v2/tests/libs-contract
git commit -m "feat(v2-persistence-pg): unit of work, inbox, command record, outbox, jobs, lock and audit on Postgres"
cd v2
```

---

### Task 9: `createNatsBus` — connection rules, request/reply with admission, the pull-consumer runner, dead letters, redrive, KV, core subjects; `HeartbeatPublisher`

Spec §6.3 (pull consumers, inbox, dead letters with metadata only, "Yeniden sürme yeniden yayın değildir", KV read by direct get only, no service creates topology), §6.4 "NATS istemcisi" (unlimited reconnects, the service starts and waits without NATS, `closed` → exit), §9.2 (1 Hz heartbeat) and contracts §3.3 with the runner of steps 1–7 and the redrive responder. `createNatsBus` connects with `maxReconnectAttempts: -1`, `waitOnFirstConnect`, `inboxPrefix: '_INBOX.<service>'` and the nkey authenticator, never awaits the connection in composition (`start()`), and applies every registration — `handle`, `consume`, `subscribe*`, `kvPoll` — at the first connect. `request` validates before sending and never rejects (`COMMON_TIMEOUT`, `BUS_UNAVAILABLE`, `COMMON_INTERNAL`); `handle` serves in queue group `<service>` behind `admitRequest`; `consume` runs the pull loop (`fetch` of `concurrency` messages, `expires` 5 s — the client refuses less than 1 s; the gate re-checked every second) through `processDelivery` of Task 4; a dead letter is published to `v2.sys.dlq.<service>` with `Nats-Msg-Id = <consumer>:<seq>` before `term()`, and a failed DLQ publish naks instead; a `'skip'` is acked and logged at info (`event skipped`, used by Task 16's proof); `serveDlqRedrive` reads one message by sequence and runs the same steps with `deliveryCount: 0`. `HeartbeatPublisher` beats on a fixed 1 s grid of the monotonic clock: a late tick skips the missed slots instead of bursting, and while disconnected the beat is skipped but `seq` still counts (spec §9.2). The contract test drives the real server with the generated permissions of Task 1.

**Files:**
- Create: `v2/libs/bus-nats/src/bus.ts`, `v2/libs/bus-nats/src/heartbeat-publisher.ts`; Modify: `v2/libs/bus-nats/{package.json,tsconfig.json,tsconfig.build.json,src/index.ts}`
- Test: `v2/libs/bus-nats/src/heartbeat-publisher.spec.ts`; `v2/tests/libs-contract/test/bus.contract.spec.ts`, `bus-connection.contract.spec.ts`
- Modify: `v2/tests/libs-contract/{package.json,tsconfig.json}`

**Interfaces:**
- Consumes: Task 1 — `generateNkeyPair`, `renderNatsConfig`, `provisionNats`, `BusLogger`, `startNats()`; Task 4/5 — `MessageBus`, `processDelivery`, `processDeadLetterDelivery`, `nakDelayMs`, `InMemoryBus`; Task 7 — `silent` (`test/support.ts`).
- Consumes: plan 01a — `@jeeta/contracts`: `admitRequest`, `RPC`, `RpcDef`, `replyEnvelopeSchema`, `CONSUMERS`, `DlqRedriveRequestSchema`, `HeartbeatSchema`, `HopMarkSchema`, `MonitorSnapshotSchema`, `MaxDeliveriesAdvisorySchema`, `HEARTBEAT_INTERVAL_MS`, `HEARTBEAT_WILDCARD`, `HOP_WILDCARD`, `LIVE_SUBJECT`, `MAX_DELIVERIES_ADVISORY_WILDCARD`, `eventSubject`, `dlqSubject`, `heartbeatSubject`, `hopSubject`, `inboxPrefix`; `@jeeta/kernel`: `TimeoutError`.
- Produces: `@jeeta/bus-nats` (contracts §3.3): `interface BusRunContext`, `interface NatsBusOptions { service; instance; servers; nkeySeed: Uint8Array; tenantId; clock; ids; scheduler; logger; runInContext?; reconnectTimeWaitMs?; reconnectJitterMs?; onClosed? }`, `interface NatsMessageBus extends MessageBus { start(): void; firstConnect(): Promise<void>; probeFreshConnection(timeoutMs: number): Promise<boolean> }`, `createNatsBus(opts): NatsMessageBus`.
- Produces: `class HeartbeatPublisher { constructor(opts: { bus; checks: () => HeartbeatCheck[]; service; instance; version; startedAt: Date; clock; scheduler }); start(); stop(); lastProgressMs(): number; restart(): Promise<void> }`.

- [ ] **Step 1: Write the failing tests**

`v2/libs/bus-nats/src/heartbeat-publisher.spec.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { DEFAULT_TENANT_ID, type Heartbeat } from '@jeeta/contracts';
import { InMemoryBus, InMemoryBusNetwork } from '@jeeta/bus';
import { HeartbeatPublisher } from './heartbeat-publisher';

describe('HeartbeatPublisher (spec §9.2)', () => {
  it('beats every second from seq 0, and skips — but counts — beats while disconnected', async () => {
    const clock = new FakeClock();
    const net = new InMemoryBusNetwork();
    const agent = new InMemoryBus({ service: 'agent', tenantId: DEFAULT_TENANT_ID, clock, scheduler: clock, network: net });
    const monitor = new InMemoryBus({ service: 'monitor', tenantId: DEFAULT_TENANT_ID, clock, scheduler: clock, network: net });
    const beats: Heartbeat[] = [];
    await monitor.subscribeHeartbeats((h) => beats.push(h));
    const hp = new HeartbeatPublisher({ bus: agent, checks: () => [], service: 'agent', instance: 'h:1', version: '1', startedAt: clock.wallNow(), clock, scheduler: clock });
    hp.start();
    await clock.advance(2000);
    agent.setConnected(false);
    await clock.advance(1000);
    agent.setConnected(true);
    await clock.advance(1000);
    hp.stop();
    expect(beats.map((b) => b.seq)).toEqual([0, 1, 2, 4]);
    expect(hp.lastProgressMs()).toBe(4000);
  });
});
```

`v2/tests/libs-contract/test/bus.contract.spec.ts`:

```ts
// createNatsBus against a real NATS server running the generated permissions (contracts §3.3): request/reply with the
// one admission function, the pull-consumer runner (ack, nak schedule, dead letters), the monitor's dead-letter
// consumer, redrive by sequence, KV, heartbeat / hop core subjects and the MAX_DELIVERIES advisory.
import { connect, nkeyAuthenticator } from '@nats-io/transport-node';
import { jetstream } from '@nats-io/jetstream';
import { RealScheduler, SystemClock, UuidV7Generator, ok } from '@jeeta/kernel';
import {
  DEFAULT_TENANT_ID, HeartbeatSchema, makeEvent, makeRequest,
  type Actor, type DlqRecord, type EventEnvelope, type Heartbeat, type HopMark, type MaxDeliveriesAdvisory, type RpcRequest, type RpcSubject, type ServiceName,
} from '@jeeta/contracts';
import { PermanentEventError, RetriableEventError, type DeliveryMeta, type MessageBus } from '@jeeta/bus';
import { HeartbeatPublisher, createNatsBus, type NatsMessageBus } from '@jeeta/bus-nats';
import { removeTestContainers, requireDocker, startNats, type NatsContainer } from '@jeeta/test-kit';
import { silent } from './support';

const clock = new SystemClock();
const scheduler = new RealScheduler();
const ids = new UuidV7Generator(clock);
const until = async (what: string, cond: () => boolean, ms = 15_000): Promise<void> => {
  const end = Date.now() + ms;
  while (!cond()) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 50));
  }
};
const operator = (stepUpAgoSec: number): Actor => ({ kind: 'operator', id: '01900000-0000-7000-8000-0000000000aa', stepUpAt: Math.floor(Date.now() / 1000) - stepUpAgoSec });
const request = <S extends RpcSubject>(subject: S, data: RpcRequest<S>, actor: Actor, key: string | null) => makeRequest(subject, data, {
  id: ids.next(), occurredAt: clock.wallNowIso(), tenantId: DEFAULT_TENANT_ID, correlationId: ids.next(), causationId: null, actor,
  idempotencyKey: key, deadlineAt: new Date(Date.now() + 5000).toISOString(),
});
const contactErased = (): EventEnvelope<'conversation.contact-erased'> => makeEvent('conversation.contact-erased', {
  erasureId: ids.next(), contactId: ids.next(), channelAccountId: ids.next(), channel: 'EMAIL', mergedContactIds: [], conversationIds: [],
  inboundLedgerRefs: [], requestedAt: clock.wallNowIso(), reapplied: false,
}, { id: ids.next(), occurredAt: clock.wallNowIso(), tenantId: DEFAULT_TENANT_ID, correlationId: ids.next(), causationId: null, actor: { kind: 'service', id: 'conversation' } });

let nats: NatsContainer;
const buses: NatsMessageBus[] = [];
const bus = async (service: ServiceName): Promise<NatsMessageBus> => {
  const b = createNatsBus({ service, instance: `test:${service}`, servers: nats.url, nkeySeed: nats.seeds[service], tenantId: DEFAULT_TENANT_ID, clock, ids, scheduler, logger: silent });
  b.start();
  await b.firstConnect();
  buses.push(b);
  return b;
};

beforeAll(async () => {
  await requireDocker();
  nats = await startNats();
});
afterAll(async () => {
  for (const b of buses) await b.close();
  await removeTestContainers();
});

describe('request / reply', () => {
  let gateway: MessageBus;
  let agent: MessageBus;
  beforeAll(async () => {
    gateway = await bus('gateway');
    agent = await bus('agent');
    await agent.handle('v2.agent.q.knowledge', () => Promise.resolve(ok({ docs: [] })));
    await agent.handle('v2.agent.cmd.delete-knowledge-doc', (req, call) => (req.data.docId.endsWith('0') ? Promise.reject(new Error('boom')) : Promise.resolve(ok(call.stepUpAt === null ? ({ deleted: 'no' } as never) : { deleted: true as const }))));
  });

  it('admits the request and validates the reply', async () => {
    expect(await gateway.request('v2.agent.q.knowledge', request('v2.agent.q.knowledge', { includeArchived: false }, operator(5), null))).toEqual({ ok: true, value: { docs: [] } });
    expect(await gateway.request('v2.agent.cmd.delete-knowledge-doc', request('v2.agent.cmd.delete-knowledge-doc', { docId: '01900000-0000-7000-8000-000000000011' }, operator(5), ids.next()))).toEqual({ ok: true, value: { deleted: true } });
  });
  it('refuses a stale step-up at the responder (STEP_UP_REQUIRED)', async () => {
    const r = await gateway.request('v2.agent.cmd.delete-knowledge-doc', request('v2.agent.cmd.delete-knowledge-doc', { docId: '01900000-0000-7000-8000-000000000011' }, operator(400), ids.next()));
    expect(!r.ok && r.error.code).toBe('STEP_UP_REQUIRED');
  });
  it('turns a thrown handler into COMMON_INTERNAL and a missing responder into BUS_UNAVAILABLE', async () => {
    const thrown = await gateway.request('v2.agent.cmd.delete-knowledge-doc', request('v2.agent.cmd.delete-knowledge-doc', { docId: '01900000-0000-7000-8000-000000000010' }, operator(5), ids.next()));
    expect(!thrown.ok && thrown.error.code).toBe('COMMON_INTERNAL');
    const none = await gateway.request('v2.agent.q.attempts', request('v2.agent.q.attempts', { conversationId: null, state: null, outcome: null, cursor: null, limit: 10 }, operator(5), null));
    expect(!none.ok && none.error.code).toBe('BUS_UNAVAILABLE');
  });
});

describe('the pull-consumer runner', () => {
  let conversation: MessageBus;
  let agent: MessageBus;
  let monitor: MessageBus;
  const seen: Array<{ id: string; meta: DeliveryMeta }> = [];
  const poison = new Set<string>();
  const flaky = new Set<string>();
  const done = new Set<string>();
  const records: DlqRecord[] = [];
  beforeAll(async () => {
    conversation = await bus('conversation');
    agent = await bus('agent');
    monitor = await bus('monitor');
    await agent.consume('agent--conversation', (e, meta) => {
      seen.push({ id: e.id, meta });
      if (poison.has(e.id)) return Promise.reject(new PermanentEventError('AGENT_ATTEMPT_NOT_FOUND', 'x'));
      if (flaky.has(e.id) && meta.deliveryCount === 1) return Promise.reject(new RetriableEventError('DB_DOWN', 'x'));
      if (done.has(e.id)) return Promise.resolve('skip' as const);
      done.add(e.id);
      return Promise.resolve();
    });
    await agent.serveDlqRedrive();
    await monitor.consumeDeadLetters((r) => { records.push(r); return Promise.resolve(); });
  });

  it('acks a handled event once', async () => {
    const e = contactErased();
    await conversation.publishEvent(e);
    await until('delivered', () => done.has(e.id));
    await new Promise((r) => setTimeout(r, 1500));
    expect(seen.filter((s) => s.id === e.id).map((s) => s.meta.deliveryCount)).toEqual([1]);
  });
  it('naks a transient failure and gets it again after 1 s with deliveryCount 2', async () => {
    const e = contactErased();
    flaky.add(e.id);
    const t0 = Date.now();
    await conversation.publishEvent(e);
    await until('redelivered', () => done.has(e.id));
    expect(seen.filter((s) => s.id === e.id).map((s) => s.meta.deliveryCount)).toEqual([1, 2]);
    expect(Date.now() - t0).toBeGreaterThanOrEqual(1000);
  });
  it('dead-letters a permanent failure (metadata only) to the monitor and redrives it by sequence', async () => {
    const e = contactErased();
    poison.add(e.id);
    const ack = await conversation.publishEvent(e);
    await until('dead letter', () => records.some((r) => r.seq === ack.seq));
    expect(records.find((r) => r.seq === ack.seq)).toMatchObject({ source: 'runner', service: 'agent', consumer: 'agent--conversation', stream: 'V2_CONVERSATION', errorCode: 'PERMANENT', detailCode: 'AGENT_ATTEMPT_NOT_FOUND', deliveryCount: 1 });
    poison.delete(e.id);
    const redrive = (seq: number) => monitor.request('v2.agent.cmd.dlq-redrive', request('v2.agent.cmd.dlq-redrive', { stream: 'V2_CONVERSATION', seq }, { kind: 'system', id: 'monitor:dlq' }, ids.next()));
    expect(await redrive(ack.seq)).toEqual({ ok: true, value: { outcome: 'REDRIVEN', errorCode: null, detailCode: null } });
    expect(await redrive(ack.seq)).toEqual({ ok: true, value: { outcome: 'ALREADY_PROCESSED', errorCode: null, detailCode: null } });
    expect(await redrive(ack.seq + 1000)).toEqual({ ok: true, value: { outcome: 'EXPIRED', errorCode: null, detailCode: null } });
    expect(seen.filter((s) => s.id === e.id).map((s) => s.meta.redrive)).toEqual([false, true, true]);
  });
  it('dead-letters an envelope that fails its schema without calling the handler', async () => {
    const bad = { ...contactErased(), data: { erasureId: 'nope' } } as unknown as EventEnvelope;
    const ack = await conversation.publishEvent(bad);
    await until('schema dead letter', () => records.some((r) => r.seq === ack.seq));
    expect(records.find((r) => r.seq === ack.seq)?.errorCode).toBe('SCHEMA_INVALID');
    expect(seen.some((s) => s.id === bad.id)).toBe(false);
  });
});

describe('KV', () => {
  it('reads by direct get, writes per key, compares revisions and polls changes', async () => {
    const conversation = await bus('conversation');
    const agent = await bus('agent');
    const { revision } = await conversation.kvPut('v2-control', 'aiMode', JSON.stringify({ mode: 'OFF' }));
    await expect(conversation.kvPut('v2-control', 'aiMode', '{}', { previousRevision: revision + 10 })).rejects.toThrow();
    await expect(agent.kvPut('v2-control', 'aiMode', '{}')).rejects.toThrow();
    expect((await agent.kvGet('v2-control', 'aiMode'))?.value).toBe('{"mode":"OFF"}');
    expect(await agent.kvGet('v2-control', 'metaRiskAccepted')).toBeNull();
    const values: Array<string | null> = [];
    const sub = await agent.kvPoll('v2-control', 'aiMode', 200, (e) => values.push(e?.value ?? null));
    await conversation.kvPut('v2-control', 'aiMode', JSON.stringify({ mode: 'ON' }));
    await until('polled change', () => values.length >= 2);
    await sub.stop();
    expect(values).toEqual(['{"mode":"OFF"}', '{"mode":"ON"}']);
  });
});

describe('core subjects', () => {
  it('a heartbeat every second, valid, seq increasing, reaches the monitor', async () => {
    const agent = await bus('agent');
    const monitor = await bus('monitor');
    const beats: Array<{ hb: Heartbeat; at: number }> = [];
    await monitor.subscribeHeartbeats((hb) => { if (hb.service === 'agent') beats.push({ hb, at: Date.now() }); });
    const hp = new HeartbeatPublisher({ bus: agent, checks: () => [], service: 'agent', instance: 'test:1', version: '0.0.0-test', startedAt: new Date(), clock, scheduler });
    hp.start();
    await until('4 beats', () => beats.length >= 4, 8_000);
    hp.stop();
    expect(beats.map((b) => b.hb.seq)).toEqual([0, 1, 2, 3].slice(0, beats.length));
    for (const b of beats) expect(HeartbeatSchema.safeParse(b.hb).success).toBe(true);
    const gaps = beats.slice(1).map((b, i) => b.at - (beats[i]?.at ?? 0));
    for (const g of gaps) expect(Math.abs(g - 1000)).toBeLessThan(250);
  });
  it('hop marks reach the monitor, and the advisory of a consumer that never acks too', async () => {
    const mail = await bus('mail');
    const monitor = await bus('monitor');
    const hops: HopMark[] = [];
    const advisories: MaxDeliveriesAdvisory[] = [];
    await monitor.subscribeHops((m) => hops.push(m));
    await monitor.subscribeMaxDeliveries((a) => advisories.push(a));
    await new Promise((r) => setTimeout(r, 200));
    const mark: HopMark = { correlationId: ids.next(), hop: 'mail.inbound-received', service: 'mail', at: clock.wallNowIso(), turnId: null, probeRunId: null, probeTurn: null, sourceAt: null };
    mail.publishHop(mark);
    await until('hop', () => hops.length === 1);
    expect(hops[0]).toEqual(mark);
    const raw = await connect({ servers: nats.url, inboxPrefix: '_INBOX.phone', authenticator: nkeyAuthenticator(nats.seeds.phone), maxReconnectAttempts: 0 });
    const consumer = await jetstream(raw, { checkAPI: false }).consumers.get('V2_CONVERSATION', 'phone--conversation');
    await (await bus('conversation')).publishEvent(makeEvent('conversation.turn-ingested', {
      turnId: ids.next(), conversationId: ids.next(), contactId: ids.next(), channelAccountId: ids.next(), channel: 'EMAIL',
      ledgerRef: { kind: 'inbound_item', id: ids.next() }, duplicate: false,
    } as never, { id: ids.next(), occurredAt: clock.wallNowIso(), tenantId: DEFAULT_TENANT_ID, correlationId: ids.next(), causationId: null, actor: { kind: 'service', id: 'conversation' } }));
    for (let i = 0; i < 40 && advisories.length === 0; i += 1) {
      const batch = await consumer.fetch({ max_messages: 1, expires: 1000 });
      for await (const m of batch) m.nak();
    }
    await until('advisory', () => advisories.length > 0);
    expect(advisories[0]).toMatchObject({ stream: 'V2_CONVERSATION', consumer: 'phone--conversation', deliveries: 20 });
    await raw.close();
  });
});

describe('the consumer gate (spec §6.3: no pulling while the own database is down)', () => {
  it('fetches nothing while the gate is closed, so no delivery is spent; delivers once with deliveryCount 1 when it opens', async () => {
    const agent = await bus('agent');
    const conversation = await bus('conversation');
    let dbUp = false;
    const got: DeliveryMeta[] = [];
    const sub = await conversation.consume('conversation--agent', (_e, meta) => { got.push(meta); return Promise.resolve(); }, { gate: () => dbUp });
    await agent.publishEvent(makeEvent('agent.erasure-completed', { erasureId: ids.next(), service: 'agent', deletedAttempts: 0 }, {
      id: ids.next(), occurredAt: clock.wallNowIso(), tenantId: DEFAULT_TENANT_ID, correlationId: ids.next(), causationId: null, actor: { kind: 'service', id: 'agent' },
    }));
    await new Promise((r) => setTimeout(r, 2500));                // two and a half gate checks
    expect(got).toEqual([]);
    expect(await sub.pending()).toBe(1);                           // still waiting in the stream, never delivered
    dbUp = true;
    await until('delivered', () => got.length === 1);
    expect(got[0]?.deliveryCount).toBe(1);
    await sub.stop();
  });
});
```

`v2/tests/libs-contract/test/bus-connection.contract.spec.ts`:

```ts
// The connection rules of spec §6.4 "NATS istemcisi" (contracts §3.3, D76): the bus starts without a server and
// connects when one appears (registrations made before take effect then), survives an outage with unlimited
// reconnects, reports it in status(), and probeFreshConnection() tells a dead server from a stuck client.
import { chmodSync, mkdtempSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { RealScheduler, SystemClock, UuidV7Generator, ok } from '@jeeta/kernel';
import { DEFAULT_TENANT_ID, NATS_USER_NAMES, makeRequest, type NatsUserName } from '@jeeta/contracts';
import { createNatsBus, generateNkeyPair, provisionNats, renderNatsConfig } from '@jeeta/bus-nats';
import { TEST_IMAGES, docker, labelArgs, removeTestContainers, requireDocker } from '@jeeta/test-kit';
import { silent } from './support';

const freePort = (): Promise<number> => new Promise((resolve, reject) => {
  const s = createServer();
  s.listen(0, '127.0.0.1', () => {
    const a = s.address();
    s.close(() => (typeof a === 'object' && a !== null ? resolve(a.port) : reject(new Error('no port'))));
  });
});
const until = async (what: string, cond: () => boolean | Promise<boolean>, ms = 30_000): Promise<void> => {
  const end = Date.now() + ms;
  while (!(await cond())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 100));
  }
};

const clock = new SystemClock();
const ids = new UuidV7Generator(clock);
const pairs = Object.fromEntries(NATS_USER_NAMES.map((n) => [n, generateNkeyPair()])) as Record<NatsUserName, { seed: Uint8Array; publicKey: string }>;
let port = 0;
let name = '';

beforeAll(async () => {
  await requireDocker();
  port = await freePort();
  name = `jeeta-v2-test-natsconn-${port}`;
});
afterAll(async () => { await removeTestContainers(); });

const runServer = async (): Promise<void> => {
  const dir = mkdtempSync(path.join(tmpdir(), 'jeeta-natsconn-'));
  const file = path.join(dir, 'nats.conf');
  writeFileSync(file, renderNatsConfig({ serverName: 'jeeta-v2-test', principals: NATS_USER_NAMES.map((p) => ({ principal: p, publicNkey: pairs[p].publicKey })), jetstream: { maxMemoryStore: '64MB', maxFileStore: '5GB' } }));
  chmodSync(file, 0o644);
  await docker(['run', '-d', '--name', name, ...labelArgs(), '-p', `127.0.0.1:${port}:4222`, '-v', `${file}:/etc/nats/jeeta.conf:ro`, TEST_IMAGES.nats, '--config', '/etc/nats/jeeta.conf']);
};

describe('NATS client rules (spec §6.4)', () => {
  it('starts without a server, connects when it appears, reconnects after an outage, and probes a fresh connection', async () => {
    const servers = `nats://127.0.0.1:${port}`;
    const agent = createNatsBus({ service: 'agent', instance: 'conn:agent', servers, nkeySeed: pairs.agent.seed, tenantId: DEFAULT_TENANT_ID, clock, ids, scheduler: new RealScheduler(), logger: silent, reconnectTimeWaitMs: 200, reconnectJitterMs: 50 });
    const gateway = createNatsBus({ service: 'gateway', instance: 'conn:gateway', servers, nkeySeed: pairs.gateway.seed, tenantId: DEFAULT_TENANT_ID, clock, ids, scheduler: new RealScheduler(), logger: silent, reconnectTimeWaitMs: 200, reconnectJitterMs: 50 });
    agent.start();
    gateway.start();
    await agent.handle('v2.agent.q.knowledge', () => Promise.resolve(ok({ docs: [] })));   // registered before any server
    expect(agent.status().connected).toBe(false);
    expect(await agent.probeFreshConnection(1_000)).toBe(false);
    const q = () => gateway.request('v2.agent.q.knowledge', makeRequest('v2.agent.q.knowledge', { includeArchived: false }, {
      id: ids.next(), occurredAt: clock.wallNowIso(), tenantId: DEFAULT_TENANT_ID, correlationId: ids.next(), causationId: null,
      actor: { kind: 'operator', id: '01900000-0000-7000-8000-0000000000aa', stepUpAt: 0 }, idempotencyKey: null, deadlineAt: new Date(Date.now() + 3000).toISOString(),
    }));
    expect((await q()).ok).toBe(false);                                                     // BUS_UNAVAILABLE, not a hang

    await runServer();
    await Promise.all([agent.firstConnect(), gateway.firstConnect()]);
    await provisionNats({ servers, nkeySeed: pairs.provisioner.seed, logger: silent });
    await until('reply', async () => (await q()).ok);
    expect(await agent.probeFreshConnection(2_000)).toBe(true);

    await docker(['stop', '-t', '1', name]);
    await until('disconnected', () => !agent.status().connected);
    expect(agent.status().disconnectedSinceMs).not.toBeNull();
    expect(await agent.probeFreshConnection(1_000)).toBe(false);                            // the dependency is really down: wait
    await docker(['start', name]);
    await until('reconnected', () => agent.status().connected && gateway.status().connected);
    expect(agent.status().reconnects).toBeGreaterThanOrEqual(1);
    await until('reply after the outage', async () => (await q()).ok);
    await agent.close();
    await gateway.close();
  });

  it('a client the server refuses for good (a seed it does not know) is closed and reported through onClosed — the default exits', async () => {
    const closed: string[] = [];
    const stranger = createNatsBus({
      service: 'agent', instance: 'conn:stranger', servers: `nats://127.0.0.1:${port}`, nkeySeed: generateNkeyPair().seed,
      tenantId: DEFAULT_TENANT_ID, clock, ids, scheduler: new RealScheduler(), logger: silent,
      onClosed: (e) => { closed.push(e instanceof Error ? e.message : String(e)); },
    });
    stranger.start();
    await until('onClosed', () => closed.length === 1, 15_000);
    expect(closed[0]).toMatch(/Authorization Violation/);
    expect(stranger.status().connected).toBe(false);
    await stranger.close();
  });
});
```

In `v2/libs/bus-nats/package.json`, replace

```json
  "dependencies": {
    "@jeeta/contracts": "workspace:*",
    "@nats-io/jetstream": "catalog:",
```

with

```json
  "dependencies": {
    "@jeeta/bus": "workspace:*",
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*",
    "@nats-io/jetstream": "catalog:",
```

In `v2/libs/bus-nats/tsconfig.json`, replace

```json
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" }
  ]
```

with

```json
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" },
    { "path": "../bus/tsconfig.build.json" }
  ]
```

In `v2/libs/bus-nats/tsconfig.build.json`, replace

```json
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" }
  ]
```

with

```json
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" },
    { "path": "../bus/tsconfig.build.json" }
  ]
```

`v2/tests/libs-contract/package.json`:

```json
{
  "name": "@jeeta/libs-contract-tests",
  "version": "0.0.0",
  "private": true,
  "scripts": {
    "prisma:generate": "prisma generate --config prisma.config.ts",
    "test": "jest --config jest.config.cjs",
    "test:contract": "jest --config jest.contract.config.cjs --runInBand"
  },
  "devDependencies": {
    "@jeeta/bus": "workspace:*",
    "@jeeta/bus-nats": "workspace:*",
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*",
    "@jeeta/persistence": "workspace:*",
    "@jeeta/persistence-pg": "workspace:*",
    "@jeeta/platform": "workspace:*",
    "@jeeta/test-kit": "workspace:*",
    "@nats-io/jetstream": "catalog:",
    "@nats-io/kv": "catalog:",
    "@nats-io/transport-node": "catalog:",
    "@prisma/adapter-pg": "catalog:",
    "@prisma/client": "catalog:",
    "@types/pg": "catalog:",
    "pg": "catalog:",
    "prisma": "catalog:"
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
    { "path": "../../libs/bus/tsconfig.build.json" },
    { "path": "../../libs/bus-nats/tsconfig.build.json" },
    { "path": "../../libs/persistence/tsconfig.build.json" },
    { "path": "../../libs/persistence-pg/tsconfig.build.json" },
    { "path": "../../libs/platform/tsconfig.build.json" },
    { "path": "../../libs/test-kit/tsconfig.build.json" }
  ]
}
```

Run: `pnpm install && pnpm --filter @jeeta/bus-nats test`

Expected: FAIL: `Cannot find module './heartbeat-publisher' from 'src/heartbeat-publisher.spec.ts'`.

- [ ] **Step 2: Implement the bus and the heartbeat publisher**

`v2/libs/bus-nats/src/bus.ts`:

```ts
// createNatsBus (docs/v2/contracts.md §3.3): the NATS adapter of MessageBus — connection, request/reply with the one
// admission function, pull-consumer runner (processDelivery), DLQ records, redrive by sequence, KV by direct get,
// heartbeat / hop / live core subjects, the MAX_DELIVERIES advisory. Bus code of the spike's services/hello adapters
// (nats-connection.ts, greeted.consumer.ts, greet-command.handler.ts, heartbeat.publisher.ts) is its starting point.
import {
  RequestError, TimeoutError, connect, headers, nkeyAuthenticator,
  type Msg, type NatsConnection, type Subscription,
} from '@nats-io/transport-node';
import { jetstream, jetstreamManager, type Consumer, type JetStreamClient, type JetStreamManager, type JsMsg } from '@nats-io/jetstream';
import { Kvm, type KV } from '@nats-io/kv';
import { domainError, err, ok, type Clock, type IdGenerator, type Result, type Scheduler } from '@jeeta/kernel';
import {
  CONSUMERS, DlqRedriveRequestSchema, HeartbeatSchema, HopMarkSchema, LIVE_SUBJECT, MAX_DELIVERIES_ADVISORY_WILDCARD,
  MaxDeliveriesAdvisorySchema, MonitorSnapshotSchema, RPC, HEARTBEAT_WILDCARD, HOP_WILDCARD, admitRequest, dlqSubject,
  eventSubject, heartbeatSubject, hopSubject, inboxPrefix, replyEnvelopeSchema,
  type Actor, type AppError, type CommandCall, type ConsumerDef, type ConsumerName, type DlqRecord, type DlqRedriveResponse,
  type EventEnvelope, type Heartbeat, type HopMark, type KvBucketName, type MaxDeliveriesAdvisory, type MonitorSnapshot,
  type RequestEnvelope, type RpcDef, type RpcRequest, type RpcResponse, type RpcSubject, type ServiceName, type StreamName,
} from '@jeeta/contracts';
import {
  nakDelayMs, processDeadLetterDelivery, processDelivery,
  type BusStatus, type BusSubscription, type ConsumeOptions, type ConsumerSubscription, type DeadLetterHandler,
  type DeliveryMeta, type EventHandler, type KvEntry, type MessageBus, type PublishAck, type RpcHandler, type StreamMessage,
} from '@jeeta/bus';
import type { BusLogger } from './topology';

export interface BusRunContext {
  correlationId: string; causationId: string | null; tenantId: string; actor: Actor; command: CommandCall | null;
}
export interface NatsBusOptions {
  service: ServiceName;
  instance: string;
  servers: string;
  nkeySeed: Uint8Array;
  tenantId: string;
  clock: Clock;
  ids: IdGenerator;
  scheduler: Scheduler;
  logger: BusLogger;
  runInContext?: <T>(ctx: BusRunContext, fn: () => Promise<T>) => Promise<T>;
  reconnectTimeWaitMs?: number;
  reconnectJitterMs?: number;
  onClosed?: (err: unknown) => void;
}
export interface NatsMessageBus extends MessageBus {
  start(): void;
  firstConnect(): Promise<void>;
  probeFreshConnection(timeoutMs: number): Promise<boolean>;
}

const decode = (data: Uint8Array): string => new TextDecoder().decode(data);
const message = (e: unknown): string => (e instanceof Error ? e.message : 'unknown error');
const unavailable = (why: string): AppError => domainError('BUS_UNAVAILABLE', `bus not available: ${why}`, { retriable: true });

interface Runner { def: ConsumerDef; stopped: boolean; done: Promise<void> | null; lastPullOkAt: string | null; consumer: Consumer | null }

/** Never creates streams, consumers or KV buckets (spec §6.3: only the provisioning user does). */
export function createNatsBus(opts: NatsBusOptions): NatsMessageBus {
  return new NatsBus(opts);
}

class NatsBus implements NatsMessageBus {
  private nc: NatsConnection | null = null;
  private js: JetStreamClient | null = null;
  private jsm: JetStreamManager | null = null;
  private kvm: Kvm | null = null;
  private readonly buckets = new Map<string, Promise<KV>>();
  private connected = false;
  private since: string;
  private disconnectedSinceMs: number | null;
  private reconnects = 0;
  private lastError: string | null = null;
  private server: string | null = null;
  private started = false;
  private closing = false;
  private readonly onConnect: Array<(nc: NatsConnection) => void> = [];
  private readonly subscriptions = new Set<Subscription>();
  private readonly runners = new Map<ConsumerName, { runner: Runner; handler: EventHandler | null; dlq: DeadLetterHandler | null; opts: ConsumeOptions }>();
  private readonly pollers = new Set<{ stop: () => void }>();
  private resolveFirst: () => void = () => undefined;
  private readonly first: Promise<void>;

  constructor(private readonly o: NatsBusOptions) {
    this.since = o.clock.wallNowIso();
    this.disconnectedSinceMs = o.clock.monotonicMs();
    this.first = new Promise<void>((resolve) => { this.resolveFirst = resolve; });
  }

  // ── connection ─────────────────────────────────────────────────────────────────────────
  start(): void {
    if (this.started) return;
    this.started = true;
    void this.connectLoop();
  }
  firstConnect(): Promise<void> { return this.first; }

  private async connectLoop(): Promise<void> {
    try {
      const nc = await connect({
        servers: this.o.servers, name: `${this.o.service}:${this.o.instance}`, inboxPrefix: inboxPrefix(this.o.service),
        authenticator: nkeyAuthenticator(this.o.nkeySeed), maxReconnectAttempts: -1, waitOnFirstConnect: true,
        reconnectTimeWait: this.o.reconnectTimeWaitMs ?? 1000, reconnectJitter: this.o.reconnectJitterMs ?? 500,
      });
      if (this.closing) { await nc.close(); return; }
      this.nc = nc;
      this.js = jetstream(nc, { checkAPI: false });
      this.jsm = await jetstreamManager(nc, { checkAPI: false });
      this.kvm = new Kvm(this.js);
      this.markConnected(nc.getServer());
      void this.watchStatus(nc);
      void nc.closed().then((e) => {
        this.markDisconnected('closed');
        this.closedForGood(e);
      });
      for (const fn of this.onConnect.splice(0)) fn(nc);
      this.resolveFirst();
    } catch (e) {
      // waitOnFirstConnect retries an absent server forever; connect() rejects only on a permanent refusal (an
      // Authorization Violation: a seed whose public key is not in nats.conf). That client is closed for good, so it
      // takes the same exit as a closed one (spec §6.4) — never a live process whose /health/live says 200 with no bus.
      this.lastError = message(e);
      this.o.logger.error('NATS connect failed', { error: this.lastError });
      this.closedForGood(e);
    }
  }
  /** Spec §6.4 "istemci closed olursa süreç çıkar": onClosed, by default log and exit 1 (Docker / systemd restart it). */
  private closedForGood(e: unknown): void {
    if (this.closing) return;
    (this.o.onClosed ?? ((x: unknown) => {
      this.o.logger.error('NATS client closed: exiting (spec §6.4)', { error: message(x) });
      process.exit(1);
    }))(e);
  }

  private async watchStatus(nc: NatsConnection): Promise<void> {
    for await (const s of nc.status()) {
      if (s.type === 'disconnect') this.markDisconnected(`disconnected from ${s.server}`);
      else if (s.type === 'reconnect') { this.reconnects += 1; this.markConnected(s.server); }
      else if (s.type === 'error') { this.lastError = s.error.message; this.o.logger.warn('NATS error', { error: s.error.message }); }
    }
  }
  private markConnected(server: string): void {
    this.connected = true;
    this.server = server;
    this.since = this.o.clock.wallNowIso();
    this.disconnectedSinceMs = null;
  }
  private markDisconnected(why: string): void {
    if (!this.connected) return;
    this.connected = false;
    this.lastError = why;
    this.since = this.o.clock.wallNowIso();
    this.disconnectedSinceMs = this.o.clock.monotonicMs();
  }
  /** Runs fn now when connected once already, else at the first connect (D76). */
  private whenConnected(fn: (nc: NatsConnection) => void): void {
    if (this.nc !== null) fn(this.nc);
    else this.onConnect.push(fn);
  }

  status(): BusStatus {
    return {
      connected: this.connected, since: this.since, disconnectedSinceMs: this.disconnectedSinceMs,
      reconnects: this.reconnects, lastError: this.lastError, server: this.server,
    };
  }

  async probeFreshConnection(timeoutMs: number): Promise<boolean> {
    try {
      const nc = await connect({
        servers: this.o.servers, name: `${this.o.service}:${this.o.instance}:probe`, inboxPrefix: inboxPrefix(this.o.service),
        authenticator: nkeyAuthenticator(this.o.nkeySeed), maxReconnectAttempts: 0, timeout: timeoutMs,
      });
      await nc.close();
      return true;
    } catch {
      return false;
    }
  }

  async close(): Promise<void> {
    this.closing = true;
    for (const p of this.pollers) p.stop();
    for (const { runner } of this.runners.values()) runner.stopped = true;
    await Promise.allSettled([...this.runners.values()].map(({ runner }) => runner.done ?? Promise.resolve()));
    for (const sub of this.subscriptions) await sub.drain().catch(() => undefined);
    if (this.nc !== null && !this.nc.isClosed()) await this.nc.drain().catch(() => undefined);
    this.connected = false;
  }

  // ── request / reply ────────────────────────────────────────────────────────────────────
  async request<S extends RpcSubject>(subject: S, envelope: RequestEnvelope<RpcRequest<S>>, ropts?: { timeoutMs?: number }): Promise<Result<RpcResponse<S>, AppError>> {
    const def = (RPC as Readonly<Record<string, RpcDef>>)[subject];
    if (def === undefined) return err(domainError('COMMON_VALIDATION_FAILED', `unknown subject ${subject}`));
    const checked = def.request.safeParse(envelope.data);
    if (!checked.success) return err(domainError('COMMON_VALIDATION_FAILED', 'request data failed its schema', { details: { issues: checked.error.issues } }));
    const nc = this.nc;
    if (nc === null || !this.connected) return err(unavailable('disconnected'));
    let reply: Msg;
    try {
      reply = await nc.request(subject, JSON.stringify(envelope), { timeout: ropts?.timeoutMs ?? def.timeoutMs });
    } catch (e) {
      if (e instanceof TimeoutError || (e instanceof RequestError && e.cause instanceof TimeoutError)) {
        return err(domainError('COMMON_TIMEOUT', `no reply to ${subject} before the deadline`, { retriable: true }));
      }
      return err(unavailable(e instanceof RequestError && e.isNoResponders() ? `no responder for ${subject}` : message(e)));
    }
    let parsed: unknown;
    try { parsed = JSON.parse(decode(reply.data)); } catch { return err(domainError('COMMON_INTERNAL', `unparsable reply to ${subject}`, { retriable: true })); }
    const r = replyEnvelopeSchema(def.response).safeParse(parsed);
    if (!r.success) return err(domainError('COMMON_INTERNAL', `unparsable reply to ${subject}`, { retriable: true }));
    return r.data.ok ? ok(r.data.data as RpcResponse<S>) : err(r.data.error);
  }

  handle<S extends RpcSubject>(subject: S, handler: RpcHandler<S>): Promise<BusSubscription> {
    const def = (RPC as Readonly<Record<string, RpcDef>>)[subject];
    if (def === undefined || def.service !== this.o.service) throw new Error(`${this.o.service} cannot serve ${subject}`);
    return this.serve(subject, def, async (raw) => {
      const admitted = await admitRequest(subject, raw, { service: this.o.service, tenantId: this.o.tenantId, wallNowMs: this.o.clock.wallNow().getTime() });
      if (!admitted.ok) return { ok: false, error: admitted.error };
      const { envelope, command, stepUpAt } = admitted.value;
      const run = (): Promise<Result<RpcResponse<S>, AppError>> => handler(envelope, { command, stepUpAt });
      const result = this.o.runInContext
        ? await this.o.runInContext({ correlationId: envelope.correlationId, causationId: envelope.id, tenantId: envelope.tenantId, actor: envelope.actor, command }, run)
        : await run();
      return result.ok ? { ok: true, data: result.value, requestId: envelope.id } : { ok: false, error: result.error, requestId: envelope.id };
    });
  }

  serveDlqRedrive(): Promise<BusSubscription> {
    const subject = `v2.${this.o.service}.cmd.dlq-redrive` as RpcSubject;
    const def = (RPC as Readonly<Record<string, RpcDef>>)[subject];
    if (def === undefined) throw new Error(`${this.o.service} serves no dlq-redrive (it runs no redrivable consumer)`);
    return this.serve(subject, def, async (raw) => {
      const admitted = await admitRequest(subject, raw, { service: this.o.service, tenantId: this.o.tenantId, wallNowMs: this.o.clock.wallNow().getTime() });
      if (!admitted.ok) return { ok: false, error: admitted.error };
      const req = DlqRedriveRequestSchema.parse(admitted.value.envelope.data);
      return { ok: true, data: await this.redrive(req.stream, req.seq), requestId: admitted.value.envelope.id };
    });
  }

  private serve(subject: string, def: RpcDef, answer: (raw: unknown) => Promise<{ ok: true; data: unknown; requestId: string } | { ok: false; error: AppError; requestId?: string }>): Promise<BusSubscription> {
    let sub: Subscription | null = null;
    this.whenConnected((nc) => {
      sub = nc.subscribe(subject, {
        queue: this.o.service,
        callback: (_e, msg) => { void this.respond(msg, def, answer); },
      });
      this.subscriptions.add(sub);
    });
    return Promise.resolve({
      name: `handle:${subject}`,
      stop: async () => {
        const s = sub;
        if (s !== null) { this.subscriptions.delete(s); await s.drain().catch(() => undefined); }
      },
    });
  }

  private async respond(msg: Msg, def: RpcDef, answer: (raw: unknown) => Promise<{ ok: true; data: unknown; requestId: string } | { ok: false; error: AppError; requestId?: string }>): Promise<void> {
    const base = { service: this.o.service, repliedAt: this.o.clock.wallNowIso() };
    let raw: unknown;
    let requestId = '00000000-0000-7000-8000-000000000000';
    try { raw = JSON.parse(decode(msg.data)); } catch { raw = null; }
    if (typeof raw === 'object' && raw !== null && typeof (raw as { id?: unknown }).id === 'string') requestId = (raw as { id: string }).id;
    let reply: unknown;
    try {
      const out = await answer(raw);
      if (out.ok) {
        const checked = replyEnvelopeSchema(def.response).safeParse({ ok: true, requestId: out.requestId, ...base, data: out.data });
        reply = checked.success ? checked.data : this.internal(requestId, base, 'the reply failed its schema');
        if (!checked.success) this.o.logger.error('reply failed its schema', { subject: msg.subject });
      } else {
        reply = { ok: false, requestId: out.requestId ?? requestId, ...base, error: out.error };
      }
    } catch (e) {
      this.o.logger.error('request handler threw', { subject: msg.subject, error: message(e), stack: e instanceof Error ? e.stack : undefined });
      reply = this.internal(requestId, base, 'the handler failed');
    }
    msg.respond(JSON.stringify(reply));
  }
  private internal(requestId: string, base: { service: string; repliedAt: string }, why: string): unknown {
    return { ok: false, requestId, ...base, error: domainError('COMMON_INTERNAL', why, { retriable: true }) };
  }

  // ── events ─────────────────────────────────────────────────────────────────────────────
  async publishEvent(event: EventEnvelope, popts?: { msgId?: string }): Promise<PublishAck> {
    const js = this.js;
    if (js === null || !this.connected) throw new Error('bus not available: disconnected');
    const h = headers();
    h.set('Jeeta-Type', event.type);
    h.set('Jeeta-Version', String(event.version));
    h.set('Jeeta-Correlation-Id', event.correlationId);
    const ack = await js.publish(eventSubject(event.type, event.version), JSON.stringify(event), { msgID: popts?.msgId ?? event.id, headers: h });
    return { stream: ack.stream as StreamName, seq: ack.seq, duplicate: ack.duplicate };
  }

  consume(consumer: ConsumerName, handler: EventHandler, copts: ConsumeOptions = {}): Promise<ConsumerSubscription> {
    if (consumer === 'monitor--dlq') throw new Error('monitor--dlq carries DlqRecords: use consumeDeadLetters()');
    return this.attach(consumer, handler, null, copts);
  }
  consumeDeadLetters(handler: DeadLetterHandler, copts: { gate?: () => boolean } = {}): Promise<ConsumerSubscription> {
    return this.attach('monitor--dlq', null, handler, copts);
  }

  private attach(consumer: ConsumerName, handler: EventHandler | null, dlq: DeadLetterHandler | null, copts: ConsumeOptions): Promise<ConsumerSubscription> {
    const def = CONSUMERS.find((c) => c.name === consumer);
    if (def === undefined || def.service !== this.o.service) throw new Error(`${this.o.service} cannot consume ${consumer}`);
    if (this.runners.has(consumer)) throw new Error(`${consumer} is already consumed by this bus`);
    const runner: Runner = { def, stopped: false, done: null, lastPullOkAt: null, consumer: null };
    this.runners.set(consumer, { runner, handler, dlq, opts: copts });
    this.whenConnected(() => { runner.done = this.pullLoop(consumer); });
    return Promise.resolve({
      name: `consume:${consumer}`,
      stop: async () => {
        runner.stopped = true;
        await (runner.done ?? Promise.resolve());
        this.runners.delete(consumer);
      },
      lastPullOkAt: () => runner.lastPullOkAt,
      pending: async () => {
        // null only when the bus is down: a closed gate has fetched nothing yet, but its backlog is still asked for
        const js = this.js;
        if (js === null || !this.connected) return null;
        try {
          runner.consumer ??= await js.consumers.get(runner.def.stream, runner.def.name);
          return (await runner.consumer.info(false)).num_pending;
        } catch { return null; }
      },
    });
  }

  private pause(ms: number): Promise<void> {
    return new Promise((resolve) => { this.o.scheduler.setTimeout(resolve, ms); });
  }

  /** The runner of §3.3: gate → fetch → steps 3–6 per message (in parallel up to concurrency) → ack / nak / DLQ. */
  private async pullLoop(name: ConsumerName): Promise<void> {
    const entry = this.runners.get(name);
    if (entry === undefined) return;
    const { runner, opts } = entry;
    const concurrency = Math.min(Math.max(opts.concurrency ?? 1, 1), 16);
    while (!runner.stopped) {
      if (!this.connected || this.js === null || (opts.gate !== undefined && !opts.gate())) {
        await this.pause(1000);
        continue;
      }
      try {
        runner.consumer ??= await this.js.consumers.get(runner.def.stream, runner.def.name);
        const batch = await runner.consumer.fetch({ max_messages: concurrency, expires: 5000 });
        const work: Array<Promise<void>> = [];
        for await (const m of batch) work.push(this.deliver(entry, m));
        await Promise.all(work);
        runner.lastPullOkAt = this.o.clock.wallNowIso();
      } catch (e) {
        this.lastError = message(e);
        this.o.logger.warn('pull failed', { consumer: name, error: this.lastError });
        runner.consumer = null;
        await this.pause(1000);
      }
    }
  }

  private async deliver(entry: { runner: Runner; handler: EventHandler | null; dlq: DeadLetterHandler | null; opts: ConsumeOptions }, m: JsMsg): Promise<void> {
    const def = entry.runner.def;
    const meta: DeliveryMeta = { consumer: def.name, stream: def.stream, streamSeq: m.info.streamSequence, subject: m.subject, deliveryCount: m.info.deliveryCount, redrive: false };
    if (entry.dlq !== null) {
      const out = await processDeadLetterDelivery({ body: m.data, meta, handler: entry.dlq });
      if (out.kind === 'nak') m.nak(out.delayMs);
      else {
        if (out.dropped) this.o.logger.warn('unparsable dead-letter record dropped', { seq: meta.streamSeq });
        m.ack();
      }
      return;
    }
    if (entry.handler === null) return;
    const inContext = this.o.runInContext;
    const outcome = await processDelivery({
      body: m.data, meta, service: this.o.service, tenantId: this.o.tenantId, handler: entry.handler, scheduler: this.o.scheduler,
      wallNowIso: () => this.o.clock.wallNowIso(), classify: entry.opts.classify, onWorking: () => m.working(),
      ...(inContext === undefined ? {} : {
        wrap: <T>(event: EventEnvelope, fn: () => Promise<T>): Promise<T> =>
          inContext({ correlationId: event.correlationId, causationId: event.id, tenantId: event.tenantId, actor: event.actor, command: null }, fn),
      }),
    });
    if (outcome.kind === 'ack') {
      m.ack();
      if (outcome.skipped) this.o.logger.info('event skipped', { consumer: def.name, seq: meta.streamSeq, deliveryCount: meta.deliveryCount });
      return;
    }
    if (outcome.kind === 'nak') { m.nak(outcome.delayMs); return; }
    try {
      await this.writeDeadLetter(outcome.record);
      m.term(outcome.record.errorCode);
    } catch (e) {
      this.o.logger.error('dead-letter record not written: nak', { consumer: def.name, seq: meta.streamSeq, error: message(e) });
      m.nak(nakDelayMs(meta.deliveryCount));
    }
  }

  private async writeDeadLetter(record: DlqRecord): Promise<void> {
    const js = this.js;
    if (js === null) throw new Error('bus not available: disconnected');
    await js.publish(dlqSubject(this.o.service), JSON.stringify(record), { msgID: `${record.consumer}:${record.seq}` });
    this.o.logger.warn('event dead-lettered', { consumer: record.consumer, stream: record.stream, seq: record.seq, errorCode: record.errorCode, detailCode: record.detailCode });
  }

  private async redrive(stream: StreamName, seq: number): Promise<DlqRedriveResponse> {
    const entry = [...this.runners.values()].find((r) => r.runner.def.stream === stream && r.handler !== null);
    if (entry === undefined || entry.handler === null) return { outcome: 'NO_CONSUMER', errorCode: null, detailCode: null };
    const msg = await this.readStreamMessage(stream, seq);
    if (msg === null) return { outcome: 'EXPIRED', errorCode: null, detailCode: null };
    const outcome = await processDelivery({
      body: msg.body, meta: { consumer: entry.runner.def.name, stream, streamSeq: seq, subject: msg.subject, deliveryCount: 0, redrive: true },
      service: this.o.service, tenantId: this.o.tenantId, handler: entry.handler, scheduler: this.o.scheduler,
      wallNowIso: () => this.o.clock.wallNowIso(), classify: entry.opts.classify,
    });
    if (outcome.kind === 'ack') return { outcome: outcome.skipped ? 'ALREADY_PROCESSED' : 'REDRIVEN', errorCode: null, detailCode: null };
    if (outcome.kind === 'nak') return { outcome: 'FAILED', errorCode: null, detailCode: outcome.detailCode };
    return { outcome: 'FAILED', errorCode: outcome.record.errorCode, detailCode: outcome.record.detailCode };
  }

  async readStreamMessage(stream: StreamName, seq: number): Promise<StreamMessage | null> {
    const jsm = this.jsm;
    if (jsm === null || !this.connected) throw new Error('bus not available: disconnected');
    const sm = await jsm.streams.getMessage(stream, { seq });
    if (sm === null) return null;
    return { stream, seq: sm.seq, subject: sm.subject, publishedAt: sm.time.toISOString(), body: sm.data };
  }

  // ── core subjects ──────────────────────────────────────────────────────────────────────
  publishHeartbeat(heartbeat: Heartbeat): void {
    this.publishCore(heartbeatSubject(this.o.service), HeartbeatSchema.safeParse(heartbeat), 'heartbeat');
  }
  publishHop(mark: HopMark): void {
    this.publishCore(hopSubject(this.o.service), HopMarkSchema.safeParse(mark), 'hop mark');
  }
  publishLive(snapshot: MonitorSnapshot): void {
    this.publishCore(LIVE_SUBJECT, MonitorSnapshotSchema.safeParse(snapshot), 'live snapshot');
  }
  private publishCore(subject: string, checked: { success: true; data: unknown } | { success: false }, what: string): void {
    if (!checked.success) { this.o.logger.error(`invalid ${what}: not published`); return; }
    if (this.nc === null || !this.connected) return;
    this.nc.publish(subject, JSON.stringify(checked.data));
  }
  subscribeHeartbeats(handler: (heartbeat: Heartbeat) => void): Promise<BusSubscription> {
    return this.coreSub(HEARTBEAT_WILDCARD, (v) => { const r = HeartbeatSchema.safeParse(v); if (r.success) handler(r.data); });
  }
  subscribeHops(handler: (mark: HopMark) => void): Promise<BusSubscription> {
    return this.coreSub(HOP_WILDCARD, (v) => { const r = HopMarkSchema.safeParse(v); if (r.success) handler(r.data); });
  }
  subscribeLive(handler: (snapshot: MonitorSnapshot) => void): Promise<BusSubscription> {
    return this.coreSub(LIVE_SUBJECT, (v) => { const r = MonitorSnapshotSchema.safeParse(v); if (r.success) handler(r.data); });
  }
  subscribeMaxDeliveries(handler: (advisory: MaxDeliveriesAdvisory) => void): Promise<BusSubscription> {
    return this.coreSub(MAX_DELIVERIES_ADVISORY_WILDCARD, (v) => { const r = MaxDeliveriesAdvisorySchema.safeParse(v); if (r.success) handler(r.data); });
  }
  private coreSub(subject: string, onValue: (v: unknown) => void): Promise<BusSubscription> {
    let sub: Subscription | null = null;
    this.whenConnected((nc) => {
      sub = nc.subscribe(subject, {
        callback: (_e, msg) => {
          try { onValue(JSON.parse(decode(msg.data))); } catch { /* not JSON: ignored */ }
        },
      });
      this.subscriptions.add(sub);
    });
    return Promise.resolve({
      name: `sub:${subject}`,
      stop: async () => {
        const s = sub;
        if (s !== null) { this.subscriptions.delete(s); await s.drain().catch(() => undefined); }
      },
    });
  }

  // ── KV ─────────────────────────────────────────────────────────────────────────────────
  private bucket(name: KvBucketName): Promise<KV> {
    const kvm = this.kvm;
    if (kvm === null || !this.connected) return Promise.reject(new Error('bus not available: disconnected'));
    let b = this.buckets.get(name);
    if (b === undefined) {
      b = kvm.open(name, { allow_direct: true });
      b.catch(() => this.buckets.delete(name));
      this.buckets.set(name, b);
    }
    return b;
  }
  async kvGet(bucket: KvBucketName, key: string): Promise<KvEntry | null> {
    const e = await (await this.bucket(bucket)).get(key);
    if (e === null || e.operation !== 'PUT') return null;
    return { key, value: e.string(), revision: e.revision, createdAt: e.created.toISOString() };
  }
  async kvPut(bucket: KvBucketName, key: string, value: string, popts?: { previousRevision?: number }): Promise<{ revision: number }> {
    const kv = await this.bucket(bucket);
    const revision = await kv.put(key, value, popts?.previousRevision === undefined ? undefined : { previousSeq: popts.previousRevision });
    return { revision };
  }
  async kvPoll(bucket: KvBucketName, key: string, everyMs: number, handler: (entry: KvEntry | null) => void): Promise<BusSubscription> {
    let last: number | null | undefined;
    let stopped = false;
    let timer: { cancel(): void } | null = null;
    const tick = async (): Promise<void> => {
      try {
        const entry = await this.kvGet(bucket, key);
        const revision = entry?.revision ?? null;
        if (revision !== last) { last = revision; handler(entry); }
      } catch {
        // a failed read keeps the last value; retried at the next tick
      }
      if (!stopped) timer = this.o.scheduler.setTimeout(() => { void tick(); }, everyMs);
    };
    const poller = { stop: () => { stopped = true; timer?.cancel(); } };
    this.pollers.add(poller);
    await tick();
    return { name: `kv:${bucket}.${key}`, stop: () => { poller.stop(); this.pollers.delete(poller); return Promise.resolve(); } };
  }
}
```

`v2/libs/bus-nats/src/heartbeat-publisher.ts`:

```ts
// HeartbeatPublisher (docs/v2/contracts.md §3.3, spec §9.2): every HEARTBEAT_INTERVAL_MS on the monotonic clock,
// self-rescheduling against a fixed origin (no drift), overlap-free; reads memory only (checks() is
// HealthRegistry.evaluateAll); skips the beat while disconnected but still counts seq.
import { HEARTBEAT_INTERVAL_MS, type HeartbeatCheck, type ServiceName } from '@jeeta/contracts';
import type { Clock, Scheduler, TimerHandle } from '@jeeta/kernel';
import type { MessageBus } from '@jeeta/bus';

export class HeartbeatPublisher {
  private timer: TimerHandle | null = null;
  private seq = 0;
  private originMs = 0;
  private beats = 0;
  private lastProgress: number;

  constructor(private readonly o: {
    bus: MessageBus; checks: () => HeartbeatCheck[]; service: ServiceName; instance: string; version: string;
    startedAt: Date; clock: Clock; scheduler: Scheduler;
  }) {
    this.lastProgress = o.clock.monotonicMs();
  }

  start(): void {
    if (this.timer !== null) return;
    this.originMs = this.o.clock.monotonicMs();
    this.beats = 0;
    this.beat();
  }
  stop(): void {
    this.timer?.cancel();
    this.timer = null;
  }
  lastProgressMs(): number { return this.lastProgress; }
  restart(): Promise<void> {
    this.stop();
    this.start();
    return Promise.resolve();
  }

  private beat(): void {
    const seq = this.seq;
    this.seq += 1;
    if (this.o.bus.status().connected) {
      this.o.bus.publishHeartbeat({
        service: this.o.service, instance: this.o.instance, version: this.o.version, startedAt: this.o.startedAt.toISOString(),
        seq, at: this.o.clock.wallNowIso(), checks: this.o.checks(),
      });
    }
    const now = this.o.clock.monotonicMs();
    this.lastProgress = now;
    // the next slot on the fixed 1 s grid that is still ahead: a stalled loop skips beats instead of bursting
    this.beats = Math.max(this.beats + 1, Math.floor((now - this.originMs) / HEARTBEAT_INTERVAL_MS) + 1);
    this.timer = this.o.scheduler.setTimeout(() => this.beat(), this.originMs + this.beats * HEARTBEAT_INTERVAL_MS - now);
  }
}
```

`v2/libs/bus-nats/src/index.ts`:

```ts
// @jeeta/bus-nats — the NATS adapter of @jeeta/bus and the NATS server config / topology tools (docs/v2/contracts.md §3.3).
// The only package that imports @nats-io/* (spec §13.2 rule 5); in a service only src/composition/** imports it.
export type { BusLogger, NatsPrincipalKey } from './topology';
export { generateNkeyPair, nkeyPublicKey, renderNatsConfig, provisionNats } from './topology';
export type { BusRunContext, NatsBusOptions, NatsMessageBus } from './bus';
export { createNatsBus } from './bus';
export { HeartbeatPublisher } from './heartbeat-publisher';
```

Run: `pnpm --filter @jeeta/bus-nats test`

Expected: `Tests: 4 passed, 4 total` (renderer 3, heartbeat 1: seq `[0, 1, 2, 4]` across a one-second disconnect).

- [ ] **Step 3: Run the bus against the real server**

Run: `pnpm --filter @jeeta/libs-contract-tests test:contract test/bus.contract.spec.ts test/bus-connection.contract.spec.ts`

Expected: `Tests: 13 passed, 13 total` (about 55 s): admission and reply validation, `STEP_UP_REQUIRED` at the responder for a step-up older than 300 s, a thrown handler answered `COMMON_INTERNAL`, no responder `BUS_UNAVAILABLE`; an event acked once, a transient failure redelivered after 1 s with `deliveryCount` 2, a permanent failure dead-lettered as `{ source: 'runner', errorCode: 'PERMANENT', detailCode: … }` to the monitor's `monitor--dlq`, redriven `REDRIVEN` then `ALREADY_PROCESSED`, an unknown sequence `EXPIRED`, a schema failure dead-lettered without calling the handler; a closed gate fetching nothing for 2.5 s (the event stays pending — `ConsumerSubscription.pending()` answers 1 even before the first fetch — and is then delivered once with `deliveryCount` 1, so a database outage spends no delivery, spec §6.3); KV by direct get with per-key put and compare-and-set, `kvPoll`; heartbeats every second reaching the monitor, hop marks, the `MAX_DELIVERIES` advisory of a consumer that never acks; and the client rules — a bus started with no server running connects when the server appears (registrations made before take effect), reconnects after a stop and start of the container, and `probeFreshConnection` answers false while the server is down and true when it is up; a bus whose seed the server does not know is refused at its first connect (`Authorization Violation`) and reported through `onClosed` — whose default logs and exits 1 (spec §6.4), so a service with wrong credentials restarts visibly instead of living on with `/health/live` 200 and no bus.

Run: `pnpm build && pnpm typecheck && pnpm lint && pnpm arch`

Expected: silent gates; `✔ no dependency violations found (…)`.

- [ ] **Step 4: Commit**

```bash
cd ..
git add v2/pnpm-lock.yaml v2/libs/bus-nats v2/tests/libs-contract
git commit -m "feat(v2-bus-nats): createNatsBus with the runner, dead letters, redrive and KV; the heartbeat publisher"
cd v2
```

---

### Task 10: `BusCommandClient`, `OutboxRelay` and `breakglassStop`; the test kit re-exports the fakes

Spec §6.3 ("Outbox": the relay publishes what the transaction wrote, a crash between publish and mark republishes the same message id, which JetStream's two-minute duplicate window or the consumer's inbox absorbs; "Zaman aşımı bilinmezlik demektir": a command that timed out is retried with the **same** envelope id and idempotency key; "Acil durum kullanıcısı") and contracts §3.3, D50, D55, D70. `BusCommandClient` retries `COMMON_TIMEOUT` and `BUS_UNAVAILABLE` after 2 s doubling to 30 s (±20 % jitter) until the budget is spent and never retries a query; its `random` is injectable so the schedule is testable (Contract addition B7). `OutboxRelay` runs `OutboxStore.relayBatch` with `Nats-Msg-Id = msgIdOf(row)` (`<id>`, or `<id>:r<n>` for a source-ledger republish), waits while the bus is down, prunes dispatched rows after 24 h and samples stats for the heartbeat. `breakglassStop` connects as the breakglass user, sends `v2.conversation.cmd.global-stop` as `{ kind: 'system', id: 'breakglass' }` with key `breakglass:<UUIDv7>`, and writes `v2-control.sendsHalted` itself when the conversation does not answer; it never resumes. The test kit now re-exports the in-memory bus, the persistence fakes and `BusCommandClient` (contracts §3.8).

**Files:**
- Create: `v2/libs/bus-nats/src/command-client.ts`, `outbox-relay.ts`, `breakglass.ts`; Modify: `v2/libs/bus-nats/{package.json,tsconfig.json,tsconfig.build.json,src/index.ts}`
- Test: `v2/libs/bus-nats/src/clients.spec.ts`; `v2/tests/libs-contract/test/outbox-relay.contract.spec.ts`, `breakglass.contract.spec.ts`
- Modify: `v2/libs/test-kit/{package.json,tsconfig.json,tsconfig.build.json,src/index.ts}`

**Interfaces:**
- Consumes: Task 6 — `OutboxStore`, `OutboxRow`, `OutboxStats`, `InMemoryOutboxStore`, `InMemoryUnitOfWork`; Task 8 — `PgOutboxStore`, `migratedSchema`, `pgSubject`; Task 9 — `createNatsBus`, `MessageBus`; plan 01a — `makeRequest`, `RPC`, `BREAKGLASS_ACTOR`, `SendsHaltedValueSchema`, `Sleeper`.
- Produces: `@jeeta/bus-nats`: `class BusCommandClient implements CommandBus { constructor(bus: MessageBus, deps: { tenantId; ids; clock; sleeper; random?: () => number }) }`; `interface OutboxRelayOptions`, `class OutboxRelay { start(); stop(); restart(); wake(); stats(); lastProgressMs(); hasPendingWork() }`, `msgIdOf(row: { id; republishNo }): string`; `type BreakglassResult`, `breakglassStop(opts: { servers; nkeySeed; tenantId; reason; clock; ids; logger; commandTimeoutMs?; connectTimeoutMs? }): Promise<BreakglassResult>`.
- Produces: `@jeeta/test-kit` re-exports `InMemoryBus`, `InMemoryBusNetwork`, `BusCommandClient` and the eight persistence fakes.

- [ ] **Step 1: Write the failing tests**

`v2/libs/bus-nats/src/clients.spec.ts`:

```ts
import { FakeClock, SequenceIdGenerator, ok } from '@jeeta/kernel';
import { DEFAULT_TENANT_ID, makeEvent, type RequestEnvelope } from '@jeeta/contracts';
import { InMemoryBus, InMemoryBusNetwork } from '@jeeta/bus';
import { InMemoryOutboxStore, InMemoryUnitOfWork } from '@jeeta/persistence';
import { BusCommandClient } from './command-client';
import { OutboxRelay, msgIdOf } from './outbox-relay';

const silent = { debug: () => undefined, info: () => undefined, warn: () => undefined, error: () => undefined };

describe('BusCommandClient (D50)', () => {
  it('retries a timed-out command with the SAME envelope id and key until the budget, and never retries a query', async () => {
    const clock = new FakeClock();
    const net = new InMemoryBusNetwork();
    const conversation = new InMemoryBus({ service: 'conversation', tenantId: DEFAULT_TENANT_ID, clock, scheduler: clock, network: net });
    const agent = new InMemoryBus({ service: 'agent', tenantId: DEFAULT_TENANT_ID, clock, scheduler: clock, network: net });
    const seen: RequestEnvelope[] = [];
    await conversation.handle('v2.conversation.cmd.mark-waiting', (req) => {
      seen.push(req);
      return seen.length < 3 ? new Promise(() => undefined) : Promise.resolve(ok({ recorded: true }));
    });
    const client = new BusCommandClient(agent, { tenantId: DEFAULT_TENANT_ID, ids: new SequenceIdGenerator(clock), clock, sleeper: clock, random: () => 0.5 });
    const attemptId = '01900000-0000-7000-8000-0000000000a1';
    const sending = client.send('v2.conversation.cmd.mark-waiting', { triggerTurnId: '01900000-0000-7000-8000-0000000000b1', attemptId, reason: 'AWAITING_LLM' },
      { correlationId: '01900000-0000-7000-8000-0000000000c1', causationId: null, actor: { kind: 'service', id: 'agent' }, idempotencyKey: `waiting:${attemptId}:AWAITING_LLM` });
    // attempt 1 times out at 5 s, waits 2 s; attempt 2 times out at 12 s, waits 4 s; attempt 3 at 16 s is answered
    for (let i = 0; i < 17; i += 1) await clock.advance(1000);
    expect(await sending).toEqual({ ok: true, value: { recorded: true } });
    expect(seen).toHaveLength(3);
    expect(new Set(seen.map((s) => s.id)).size).toBe(1);
    expect(new Set(seen.map((s) => s.idempotencyKey))).toEqual(new Set([`waiting:${attemptId}:AWAITING_LLM`]));
    const query = client.send('v2.conversation.q.unanswered', { since: null, limit: 10 } as never, { correlationId: '01900000-0000-7000-8000-0000000000c2', causationId: null, actor: { kind: 'service', id: 'agent' }, idempotencyKey: null });
    await clock.advance(1000);
    expect(await query).toMatchObject({ ok: false });                     // no responder: not retried, answered at once
  });
});

describe('OutboxRelay', () => {
  it('publishes due rows with Nats-Msg-Id = msgIdOf(row), marks them, and waits while the bus is down', async () => {
    const clock = new FakeClock();
    const bus = new InMemoryBus({ service: 'agent', tenantId: DEFAULT_TENANT_ID, clock, scheduler: clock });
    const store = new InMemoryOutboxStore();
    const ids = new SequenceIdGenerator(clock);
    const event = makeEvent('agent.erasure-completed', { erasureId: ids.next(), service: 'agent', deletedAttempts: 0 }, { id: ids.next(), occurredAt: clock.wallNowIso(), tenantId: DEFAULT_TENANT_ID, correlationId: ids.next(), causationId: null, actor: { kind: 'service', id: 'agent' } });
    await new InMemoryUnitOfWork({ clock }).run((tx) => store.append(tx, [event]));
    bus.setConnected(false);
    const relay = new OutboxRelay({ store, bus, clock, scheduler: clock, logger: silent, pollMs: 250 });
    relay.start();
    await clock.advance(1000);
    expect(store.rows()[0]?.status).toBe('queued');
    bus.setConnected(true);
    await clock.advance(250);
    await relay.stop();
    expect(store.rows()[0]?.status).toBe('dispatched');
    expect(bus.published().map((e) => e.id)).toEqual([event.id]);
    expect(msgIdOf({ id: 'x', republishNo: 0 })).toBe('x');
    expect(msgIdOf({ id: 'x', republishNo: 2 })).toBe('x:r2');
  });
});
```

`v2/tests/libs-contract/test/outbox-relay.contract.spec.ts`:

```ts
// Outbox → JetStream → consumer, once (spec §6.3 "Outbox", "Inbox"; contracts §3.3 OutboxRelay, D70): the relay
// publishes with Nats-Msg-Id = the row id; a publish whose row was not marked is republished with the same id and
// absorbed by the 2-minute duplicate window; a source-ledger republish (":r1") lands as a new stream message and is
// absorbed by the consumer's consumed_events row.
import { RealScheduler, SystemClock, UuidV7Generator } from '@jeeta/kernel';
import { DEFAULT_TENANT_ID, makeEvent, type EventEnvelope } from '@jeeta/contracts';
import { OutboxRelay, createNatsBus, msgIdOf, type NatsMessageBus } from '@jeeta/bus-nats';
import { removeTestContainers, requireDocker, startNats, type NatsContainer, type PgContainer } from '@jeeta/test-kit';
import { migratedSchema, pgSubject, type PgSchemaHandle } from './pg-subject';
import { silent, startPostgres } from './support';

const clock = new SystemClock();
const scheduler = new RealScheduler();
const ids = new UuidV7Generator(clock);
const until = async (what: string, cond: () => boolean | Promise<boolean>, ms = 15_000): Promise<void> => {
  const end = Date.now() + ms;
  while (!(await cond())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 50));
  }
};
const contactErased = (): EventEnvelope<'conversation.contact-erased'> => makeEvent('conversation.contact-erased', {
  erasureId: ids.next(), contactId: ids.next(), channelAccountId: ids.next(), channel: 'EMAIL', mergedContactIds: [], conversationIds: [],
  inboundLedgerRefs: [], requestedAt: clock.wallNowIso(), reapplied: false,
}, { id: ids.next(), occurredAt: clock.wallNowIso(), tenantId: DEFAULT_TENANT_ID, correlationId: ids.next(), causationId: null, actor: { kind: 'service', id: 'conversation' } });

let pg: PgContainer;
let nats: NatsContainer;
let producerDb: PgSchemaHandle;
let consumerDb: PgSchemaHandle;
let conversation: NatsMessageBus;
let agent: NatsMessageBus;
const deliveries: string[] = [];
const effects: string[] = [];

beforeAll(async () => {
  await requireDocker();
  [pg, nats] = await Promise.all([startPostgres(), startNats()]);
  [producerDb, consumerDb] = await Promise.all([migratedSchema(pg), migratedSchema(pg)]);
  const mk = (service: 'conversation' | 'agent') => {
    const b = createNatsBus({ service, instance: `relay:${service}`, servers: nats.url, nkeySeed: nats.seeds[service], tenantId: DEFAULT_TENANT_ID, clock, ids, scheduler, logger: silent });
    b.start();
    return b;
  };
  conversation = mk('conversation');
  agent = mk('agent');
  await Promise.all([conversation.firstConnect(), agent.firstConnect()]);
  const consumer = pgSubject(consumerDb.prisma);
  await agent.consume('agent--conversation', async (event) => {
    deliveries.push(event.id);
    const out = await consumer.uow.run(() => { effects.push(event.id); return Promise.resolve(); }, {
      dedupe: { tenantId: event.tenantId, consumer: 'agent--conversation', eventId: event.id, eventType: event.type },
    });
    return out.kind === 'duplicate-event' ? 'skip' : undefined;
  });
});
afterAll(async () => {
  await agent.close();
  await conversation.close();
  await producerDb.dispose();
  await consumerDb.dispose();
  await removeTestContainers();
});

describe('OutboxRelay with PgOutboxStore and a real NATS server', () => {
  it('publishes an appended row once, with Nats-Msg-Id = its id, and marks it dispatched', async () => {
    const producer = pgSubject(producerDb.prisma);
    const relay = new OutboxRelay({ store: producer.outbox, bus: conversation, clock, scheduler, logger: silent, pollMs: 50 });
    const e = contactErased();
    await producer.uow.run((tx) => producer.sink.emit(tx, [e]));
    relay.start();
    await until('effect', () => effects.includes(e.id));
    await relay.stop();
    const row = (await producerDb.prisma.$queryRawUnsafe<Array<{ status: string; streamSeq: bigint }>>(`SELECT "status", "streamSeq" FROM "outbox" WHERE "id" = $1`, e.id))[0];
    expect(row?.status).toBe('dispatched');
    const msg = await agent.readStreamMessage('V2_CONVERSATION', Number(row?.streamSeq));
    expect((JSON.parse(new TextDecoder().decode(msg?.body)) as { id: string }).id).toBe(e.id);
  });

  it('a publish whose row was not marked is published again with the same id and stored once (duplicate window)', async () => {
    const producer = pgSubject(producerDb.prisma);
    const e = contactErased();
    await producer.uow.run((tx) => producer.sink.emit(tx, [e]));
    const acks: boolean[] = [];
    // the crash between publish and mark: the publish reaches the stream, the row stays queued
    await producer.outbox.relayBatch(10, new Date(Date.now() + 1000), async (row) => {
      acks.push((await conversation.publishEvent(row.envelope, { msgId: msgIdOf(row) })).duplicate);
      throw new Error('process killed before the commit');
    }, () => 0);
    await producer.outbox.relayBatch(10, new Date(Date.now() + 1000), async (row) => {
      const ack = await conversation.publishEvent(row.envelope, { msgId: msgIdOf(row) });
      acks.push(ack.duplicate);
      return { ok: true, streamSeq: ack.seq };
    }, () => 0);
    expect(acks).toEqual([false, true]);
    await until('effect', () => effects.includes(e.id));
    await new Promise((r) => setTimeout(r, 1500));
    expect(deliveries.filter((d) => d === e.id)).toHaveLength(1);
  });

  it('a source-ledger republish (":r1") is a new stream message, and the consumer\'s inbox makes it a no-op', async () => {
    const producer = pgSubject(producerDb.prisma);
    const relay = new OutboxRelay({ store: producer.outbox, bus: conversation, clock, scheduler, logger: silent, pollMs: 50 });
    const e = contactErased();
    await producer.uow.run((tx) => producer.sink.emit(tx, [e]));
    relay.start();
    await until('first effect', () => effects.includes(e.id));
    expect(await producer.outbox.requeue(null, DEFAULT_TENANT_ID, e.id, new Date())).toEqual({ result: 'requeued', republishNo: 1 });
    relay.wake();
    await until('second delivery', () => deliveries.filter((d) => d === e.id).length === 2);
    await relay.stop();
    expect(effects.filter((x) => x === e.id)).toHaveLength(1);
  });
});
```

`v2/tests/libs-contract/test/breakglass.contract.spec.ts`:

```ts
// breakglassStop (spec §6.3 "Acil durum kullanıcısı", contracts §3.3, D79): the global-stop command when the
// conversation answers; the direct v2-control.sendsHalted write when it does not; BUS_DOWN without NATS.
import { RealScheduler, SystemClock, UuidV7Generator, ok } from '@jeeta/kernel';
import { DEFAULT_TENANT_ID, SendsHaltedValueSchema, type RequestEnvelope } from '@jeeta/contracts';
import { breakglassStop, createNatsBus, type NatsMessageBus } from '@jeeta/bus-nats';
import { removeTestContainers, requireDocker, startNats, type NatsContainer } from '@jeeta/test-kit';
import { silent } from './support';

const clock = new SystemClock();
const ids = new UuidV7Generator(clock);
let nats: NatsContainer;
let conversation: NatsMessageBus;
beforeAll(async () => {
  await requireDocker();
  nats = await startNats();
  conversation = createNatsBus({ service: 'conversation', instance: 'bg:conversation', servers: nats.url, nkeySeed: nats.seeds.conversation, tenantId: DEFAULT_TENANT_ID, clock, ids, scheduler: new RealScheduler(), logger: silent });
  conversation.start();
  await conversation.firstConnect();
});
afterAll(async () => {
  await conversation.close();
  await removeTestContainers();
});

const stop = (servers = nats.url) => breakglassStop({ servers, nkeySeed: nats.seeds.breakglass, tenantId: DEFAULT_TENANT_ID, reason: 'test', clock, ids, logger: silent, commandTimeoutMs: 1500, connectTimeoutMs: 1500 });

describe('jeeta stop-all (breakglassStop)', () => {
  it('writes v2-control.sendsHalted itself when the conversation does not answer', async () => {
    const r = await stop();
    expect(r.result).toBe('KV_WRITTEN');
    const entry = await conversation.kvGet('v2-control', 'sendsHalted');
    expect(SendsHaltedValueSchema.parse(JSON.parse(entry?.value ?? '{}'))).toMatchObject({ halted: true, by: { kind: 'system', id: 'breakglass' }, reason: 'test' });
  });
  it('sends global-stop as the breakglass actor with a breakglass:<UUIDv7> key when the conversation answers', async () => {
    const seen: RequestEnvelope[] = [];
    const sub = await conversation.handle('v2.conversation.cmd.global-stop', (req) => {
      seen.push(req);
      return Promise.resolve(ok({ sendsHalted: true, changed: true, at: clock.wallNowIso() }));
    });
    await new Promise((r) => setTimeout(r, 200));
    expect(await stop()).toEqual({ result: 'COMMAND_ACCEPTED' });
    expect(seen[0]?.actor).toEqual({ kind: 'system', id: 'breakglass' });
    expect(seen[0]?.idempotencyKey).toMatch(/^breakglass:[0-9a-f-]{36}$/);
    await sub.stop();
  });
  it('reports BUS_DOWN when NATS is unreachable', async () => {
    expect(await stop('nats://127.0.0.1:1')).toEqual({ result: 'BUS_DOWN' });
  });
});
```

In `v2/libs/bus-nats/package.json`, replace

```json
  "dependencies": {
    "@jeeta/bus": "workspace:*",
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*",
    "@nats-io/jetstream": "catalog:",
```

with

```json
  "dependencies": {
    "@jeeta/bus": "workspace:*",
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*",
    "@jeeta/persistence": "workspace:*",
    "@nats-io/jetstream": "catalog:",
```

In `v2/libs/bus-nats/tsconfig.json`, replace

```json
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" },
    { "path": "../bus/tsconfig.build.json" }
  ]
```

with

```json
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" },
    { "path": "../bus/tsconfig.build.json" },
    { "path": "../persistence/tsconfig.build.json" }
  ]
```

In `v2/libs/bus-nats/tsconfig.build.json`, replace

```json
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" },
    { "path": "../bus/tsconfig.build.json" }
  ]
```

with

```json
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" },
    { "path": "../bus/tsconfig.build.json" },
    { "path": "../persistence/tsconfig.build.json" }
  ]
```

Run: `pnpm install && pnpm --filter @jeeta/bus-nats test`

Expected: FAIL: `Cannot find module './command-client' from 'src/clients.spec.ts'`.

- [ ] **Step 2: Implement the three clients**

`v2/libs/bus-nats/src/command-client.ts`:

```ts
// BusCommandClient (docs/v2/contracts.md §3.3, D50): the CommandBus over any MessageBus. Retries a command only with the
// SAME envelope id and idempotencyKey, on COMMON_TIMEOUT and BUS_UNAVAILABLE, after 2 s doubling to 30 s (±20 % jitter),
// until the budget is spent; queries are never retried.
import { makeRequest, RPC, type AppError, type RpcDef, type RpcRequest, type RpcResponse, type RpcSubject } from '@jeeta/contracts';
import type { Clock, IdGenerator, Result, Sleeper } from '@jeeta/kernel';
import type { CallContext, CommandBus, MessageBus } from '@jeeta/bus';

const RETRIED: ReadonlySet<string> = new Set(['COMMON_TIMEOUT', 'BUS_UNAVAILABLE']);

export class BusCommandClient implements CommandBus {
  constructor(private readonly bus: MessageBus, private readonly deps: { tenantId: string; ids: IdGenerator; clock: Clock; sleeper: Sleeper; random?: () => number }) {}

  async send<S extends RpcSubject>(subject: S, data: RpcRequest<S>, ctx: CallContext): Promise<Result<RpcResponse<S>, AppError>> {
    const def = (RPC as Readonly<Record<string, RpcDef>>)[subject];
    if (def === undefined) throw new Error(`unknown subject ${subject}`);
    const timeoutMs = ctx.timeoutMs ?? def.timeoutMs;
    const budgetMs = def.kind === 'q' ? 0 : (ctx.budgetMs ?? def.retryBudgetMs);
    const id = this.deps.ids.next();
    const startMs = this.deps.clock.monotonicMs();
    const random = this.deps.random ?? Math.random;
    let delayMs = 2_000;
    for (;;) {
      const now = this.deps.clock.wallNow();
      const envelope = makeRequest(subject, data, {
        id, occurredAt: now.toISOString(), tenantId: this.deps.tenantId, correlationId: ctx.correlationId,
        causationId: ctx.causationId, actor: ctx.actor, idempotencyKey: ctx.idempotencyKey,
        deadlineAt: new Date(now.getTime() + timeoutMs).toISOString(),
      });
      const result = await this.bus.request(subject, envelope, { timeoutMs });
      if (result.ok || !RETRIED.has(result.error.code)) return result;
      const wait = Math.round(delayMs * (0.8 + 0.4 * random()));
      if (this.deps.clock.monotonicMs() - startMs + wait > budgetMs) return result;
      await this.deps.sleeper.sleep(wait);
      delayMs = Math.min(delayMs * 2, 30_000);
    }
  }
}
```

`v2/libs/bus-nats/src/outbox-relay.ts`:

```ts
// OutboxRelay (docs/v2/contracts.md §3.3, D70): polls the outbox, publishes each due row with Nats-Msg-Id = msgIdOf(row)
// and marks it dispatched in the same transaction (OutboxStore.relayBatch); prunes dispatched rows after 24 h; samples
// stats for the heartbeat. Ported from the spike's services/hello/src/adapters/outbound/outbox/outbox-relay.ts.
import type { Clock, Scheduler, TimerHandle } from '@jeeta/kernel';
import type { MessageBus } from '@jeeta/bus';
import type { OutboxRow, OutboxStats, OutboxStore } from '@jeeta/persistence';
import type { BusLogger } from './topology';

export interface OutboxRelayOptions {
  store: OutboxStore; bus: MessageBus; clock: Clock; scheduler: Scheduler; logger: BusLogger;
  batchSize?: number; pollMs?: number; backoffBaseMs?: number; maxBackoffMs?: number;
  pruneEveryMs?: number; pruneAfterMs?: number; statsEveryMs?: number;
}

/** "<id>" when republishNo = 0, else "<id>:r<republishNo>" (spec §6.3 source-ledger reconcilers). */
export function msgIdOf(row: Pick<OutboxRow, 'id' | 'republishNo'>): string {
  return row.republishNo === 0 ? row.id : `${row.id}:r${row.republishNo}`;
}

export class OutboxRelay {
  private readonly o: Required<OutboxRelayOptions>;
  private timer: TimerHandle | null = null;
  private running: Promise<void> | null = null;
  private started = false;
  private lastProgress: number;
  private lastStats: OutboxStats | null = null;
  private lastPruneMs = Number.NEGATIVE_INFINITY;
  private lastStatsMs = Number.NEGATIVE_INFINITY;

  constructor(opts: OutboxRelayOptions) {
    this.o = { batchSize: 50, pollMs: 250, backoffBaseMs: 500, maxBackoffMs: 60_000, pruneEveryMs: 60_000, pruneAfterMs: 86_400_000, statsEveryMs: 5_000, ...opts };
    this.lastProgress = this.o.clock.monotonicMs();
  }

  start(): void {
    if (this.started) return;
    this.started = true;
    this.schedule(0);
  }
  /** Stops polling and awaits the in-flight batch (graceful shutdown, phase 'drain'). */
  async stop(): Promise<void> {
    this.started = false;
    this.timer?.cancel();
    this.timer = null;
    await this.running;
  }
  async restart(): Promise<void> {
    await this.stop();
    this.start();
  }
  wake(): void {
    if (this.started && this.running === null) this.schedule(0);
  }
  stats(): OutboxStats | null { return this.lastStats; }
  lastProgressMs(): number { return this.lastProgress; }
  hasPendingWork(): boolean { return (this.lastStats?.pending ?? 0) > 0; }

  private schedule(ms: number): void {
    this.timer?.cancel();
    this.timer = this.o.scheduler.setTimeout(() => {
      this.timer = null;
      this.running = this.iteration().finally(() => { this.running = null; });
    }, ms);
  }

  private async iteration(): Promise<void> {
    let full = false;
    try {
      const now = this.o.clock.wallNow();
      const mono = this.o.clock.monotonicMs();
      if (this.o.bus.status().connected) {
        const { published } = await this.o.store.relayBatch(this.o.batchSize, now, async (row) => {
          try {
            const ack = await this.o.bus.publishEvent(row.envelope, { msgId: msgIdOf(row) });
            return { ok: true, streamSeq: ack.seq };
          } catch (e) {
            return { ok: false, error: e instanceof Error ? e.message : 'publish failed' };
          }
        }, (attempts) => Math.min(this.o.backoffBaseMs * 2 ** attempts, this.o.maxBackoffMs));
        full = published >= this.o.batchSize;
      }
      if (mono - this.lastPruneMs >= this.o.pruneEveryMs) {
        await this.o.store.prune(new Date(now.getTime() - this.o.pruneAfterMs));
        this.lastPruneMs = mono;
      }
      if (mono - this.lastStatsMs >= this.o.statsEveryMs) {
        this.lastStats = await this.o.store.stats(now);
        this.lastStatsMs = mono;
      }
      this.lastProgress = this.o.clock.monotonicMs();
    } catch (e) {
      this.o.logger.error('outbox relay iteration failed', { error: e instanceof Error ? e.message : 'unknown' });
    } finally {
      if (this.started) this.schedule(full ? 0 : this.o.pollMs);
    }
  }
}
```

`v2/libs/bus-nats/src/breakglass.ts`:

```ts
// breakglassStop (docs/v2/contracts.md §3.3, spec §6.3 "Acil durum kullanıcısı", D55, D79): connects as `breakglass`,
// sends v2.conversation.cmd.global-stop; with no ok reply within commandTimeoutMs it writes v2-control.sendsHalted
// itself. It never resumes. Used by the host CLI `jeeta stop-all` (plan 07).
import { connect, nkeyAuthenticator } from '@nats-io/transport-node';
import { jetstream } from '@nats-io/jetstream';
import { Kvm } from '@nats-io/kv';
import {
  BREAKGLASS_ACTOR, RPC, SendsHaltedValueSchema, inboxPrefix, makeRequest, replyEnvelopeSchema,
} from '@jeeta/contracts';
import type { Clock, IdGenerator } from '@jeeta/kernel';
import type { BusLogger } from './topology';

export type BreakglassResult =
  | { result: 'COMMAND_ACCEPTED' }
  | { result: 'KV_WRITTEN'; revision: number }
  | { result: 'BUS_DOWN' };

export async function breakglassStop(opts: {
  servers: string; nkeySeed: Uint8Array; tenantId: string; reason: string;
  clock: Clock; ids: IdGenerator; logger: BusLogger; commandTimeoutMs?: number; connectTimeoutMs?: number;
}): Promise<BreakglassResult> {
  let nc;
  try {
    nc = await connect({
      servers: opts.servers, name: 'breakglass', inboxPrefix: inboxPrefix('breakglass'), authenticator: nkeyAuthenticator(opts.nkeySeed),
      maxReconnectAttempts: 0, timeout: opts.connectTimeoutMs ?? 5_000,
    });
  } catch (e) {
    opts.logger.error('breakglass: NATS unreachable', { error: e instanceof Error ? e.message : 'unknown' });
    return { result: 'BUS_DOWN' };
  }
  try {
    const subject = 'v2.conversation.cmd.global-stop';
    const id = opts.ids.next();
    const now = opts.clock.wallNow();
    const timeout = opts.commandTimeoutMs ?? 5_000;
    // the command's schema caps the reason at 200 characters: a longer one would be refused and cost the clean path
    const envelope = makeRequest(subject, { reason: opts.reason.slice(0, 200) }, {
      id, occurredAt: now.toISOString(), tenantId: opts.tenantId, correlationId: opts.ids.next(), causationId: null,
      actor: BREAKGLASS_ACTOR, idempotencyKey: `breakglass:${id}`, deadlineAt: new Date(now.getTime() + timeout).toISOString(),
    });
    try {
      const reply = await nc.request(subject, JSON.stringify(envelope), { timeout });
      const parsed = replyEnvelopeSchema(RPC[subject].response).safeParse(JSON.parse(new TextDecoder().decode(reply.data)));
      if (parsed.success && parsed.data.ok) return { result: 'COMMAND_ACCEPTED' };
      opts.logger.warn('breakglass: global-stop not accepted; writing the halt directly');
    } catch (e) {
      opts.logger.warn('breakglass: global-stop got no reply; writing the halt directly', { error: e instanceof Error ? e.message : 'unknown' });
    }
    const value = SendsHaltedValueSchema.parse({ halted: true, at: opts.clock.wallNowIso(), by: BREAKGLASS_ACTOR, reason: opts.reason.slice(0, 200) });
    try {
      const kv = await new Kvm(jetstream(nc, { checkAPI: false })).open('v2-control', { allow_direct: true });
      const revision = await kv.put('sendsHalted', JSON.stringify(value));
      return { result: 'KV_WRITTEN', revision };
    } catch (e) {
      opts.logger.error('breakglass: sendsHalted not written', { error: e instanceof Error ? e.message : 'unknown' });
      return { result: 'BUS_DOWN' };
    }
  } finally {
    await nc.close().catch(() => undefined);
  }
}
```

`v2/libs/bus-nats/src/index.ts`:

```ts
// @jeeta/bus-nats — the NATS adapter of @jeeta/bus and the NATS server config / topology tools (docs/v2/contracts.md §3.3).
// The only package that imports @nats-io/* (spec §13.2 rule 5); in a service only src/composition/** imports it.
export type { BusLogger, NatsPrincipalKey } from './topology';
export { generateNkeyPair, nkeyPublicKey, renderNatsConfig, provisionNats } from './topology';
export type { BusRunContext, NatsBusOptions, NatsMessageBus } from './bus';
export { createNatsBus } from './bus';
export { BusCommandClient } from './command-client';
export type { OutboxRelayOptions } from './outbox-relay';
export { OutboxRelay, msgIdOf } from './outbox-relay';
export { HeartbeatPublisher } from './heartbeat-publisher';
export type { BreakglassResult } from './breakglass';
export { breakglassStop } from './breakglass';
```

Run: `pnpm --filter @jeeta/bus-nats test`

Expected: `Tests: 6 passed, 6 total` — among them three attempts of one command with ONE envelope id and key (timeouts at 5 s and 12 s, answered at 16 s) and a query that is not retried.

Run: `pnpm --filter @jeeta/libs-contract-tests test:contract test/outbox-relay.contract.spec.ts test/breakglass.contract.spec.ts`

Expected: `Tests: 6 passed, 6 total`: an appended row published once with `Nats-Msg-Id` = its id and marked dispatched; a publish whose row was not marked published again with the same id and stored once (the duplicate window); a source-ledger republish (`:r1`) stored as a new stream message that the consumer's inbox turns into a no-op; breakglass writing `sendsHalted` itself when nobody answers, sending `global-stop` as the breakglass actor when the conversation answers, and reporting `BUS_DOWN` without NATS.

- [ ] **Step 3: Re-export the fakes from the test kit**

In `v2/libs/test-kit/package.json`, replace

```json
  "dependencies": {
    "@jeeta/bus-nats": "workspace:*",
```

with

```json
  "dependencies": {
    "@jeeta/bus": "workspace:*",
    "@jeeta/bus-nats": "workspace:*",
```

In `v2/libs/test-kit/package.json`, replace

```json
    "@jeeta/kernel": "workspace:*",
    "@jeeta/persistence-pg": "workspace:*",
```

with

```json
    "@jeeta/kernel": "workspace:*",
    "@jeeta/persistence": "workspace:*",
    "@jeeta/persistence-pg": "workspace:*",
```

In `v2/libs/test-kit/tsconfig.json`, replace

```json
  "references": [
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" },
    { "path": "../bus-nats/tsconfig.build.json" },
    { "path": "../persistence-pg/tsconfig.build.json" }
  ]
```

with

```json
  "references": [
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" },
    { "path": "../bus/tsconfig.build.json" },
    { "path": "../bus-nats/tsconfig.build.json" },
    { "path": "../persistence/tsconfig.build.json" },
    { "path": "../persistence-pg/tsconfig.build.json" }
  ]
```

In `v2/libs/test-kit/tsconfig.build.json`, replace

```json
  "references": [
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" },
    { "path": "../bus-nats/tsconfig.build.json" },
    { "path": "../persistence-pg/tsconfig.build.json" }
  ]
```

with

```json
  "references": [
    { "path": "../kernel/tsconfig.build.json" },
    { "path": "../contracts/tsconfig.build.json" },
    { "path": "../bus/tsconfig.build.json" },
    { "path": "../bus-nats/tsconfig.build.json" },
    { "path": "../persistence/tsconfig.build.json" },
    { "path": "../persistence-pg/tsconfig.build.json" }
  ]
```

In `v2/libs/test-kit/src/index.ts`, replace

```ts
// @jeeta/test-kit — the core of docs/v2/contracts.md §3.8 built by plan 01a (docker, Postgres schema per suite, the
// NATS server helper, fake clock / ids, describeRepositoryContract). Plans 01b and 01c add the rest of §3.8.
```

with

```ts
// @jeeta/test-kit — docs/v2/contracts.md §3.8: the core of plan 01a (docker, Postgres schema per suite, the NATS server
// helper, fake clock / ids, describeRepositoryContract) and plan 01b's additions (startNats with the generated
// permissions and provisioned topology, migrations in createTestSchema, the bus and persistence fakes). Plan 01c adds
// the GreenMail rig, the scripted LLM and device doubles, the channel-gateway kit and the architecture helpers.
```

In `v2/libs/test-kit/src/index.ts`, replace

```ts
export { FakeClock, SequenceIdGenerator } from '@jeeta/kernel';
```

with

```ts
export { FakeClock, SequenceIdGenerator } from '@jeeta/kernel';
export { InMemoryBus, InMemoryBusNetwork } from '@jeeta/bus';
export { BusCommandClient } from '@jeeta/bus-nats';
export {
  InMemoryUnitOfWork, InMemoryConsumedEvents, InMemoryProcessedCommands, InMemoryOutboxStore, InMemoryJobQueue,
  InMemoryExclusiveLock, InMemoryAuditLog, RecordingEventSink,
} from '@jeeta/persistence';
```

Run: `pnpm install && pnpm build && pnpm typecheck && pnpm lint && pnpm arch && pnpm --filter @jeeta/test-kit test`

Expected: silent gates; `✔ no dependency violations found (…)`; the test kit's unit project `Tests: 7 passed, 7 total`.

- [ ] **Step 4: Commit**

```bash
cd ..
git add v2/pnpm-lock.yaml v2/libs/bus-nats v2/libs/test-kit v2/tests/libs-contract
git commit -m "feat(v2-bus-nats): command client with same-key retries, outbox relay and breakglass stop"
cd v2
```

---

### Task 11: `@jeeta/platform` configuration, metrics, the three-valued health registry with the standard checks, and the Nest edge

Spec §6.1 (the only `process.env` reader is `composition/config.ts`), T18 / §10.2 (secrets are per-service 0400 files owned by the service user), §6.4 (`/health/live` answers from memory, `/health/ready` is 200 iff no readiness check is `down`; `unknown` never fails readiness), §9.1 (sampler / evaluator: IO on its own cadence with a timeout below it, never overlapping; a sample older than 2 × cadence is `unknown`), §9.2 (the heartbeat reads memory only) and contracts §3.5, §6.0(f), (g), D23, D73, D74. `registerStandardChecks` defines `<svc>.db` (pgPing, readiness), `<svc>.bus` (memory, readiness, `BUS_DISCONNECTED`), `<svc>.outbox` (`down` when the oldest pending row is over 60 s old), `<svc>.jobs` (`down` when the oldest due job is over 120 s late) and `<svc>.clock-step` (`down` for `CLOCK_STEP_REPORT_MS` after a step, which also suppresses age-based state changes for 5 s), and returns the consumer gate `dbUp`. `outboxFailed` is reported `null`: `OutboxStats` has no failed count (spec problem recorded).

Metrics: `@prometheus-io/client` **0.16.1** is pinned instead of `prom-client` — npm marks `prom-client` 15.1.3 (v1's version) deprecated, "replaced by @prometheus-io/client"; the successor has the same API (proven by this task's test; published 2026-08-27, engines `^22 || ^24 || >=26`). Contract addition P2 records the swap; `MetricsRegistry(service, opts?: { processMetrics? })` (P1) lets tests leave the process collectors out.

Lifts (copies whose content is replaced, the header of each file names what was kept): v1 `backend/src/modules/metrics/metrics.service.ts` lines 25-77 (a dedicated registry, default process metrics, buckets) → `metrics.ts`, with the `service` default label and the `jeeta_<service>_` name rule (contracts §1.4) instead of v1's replica label and HTTP series; v1 `backend/src/modules/health/health.controller.ts` lines 1-63 (liveness touches no dependency, readiness 503 when not ready, `Cache-Control: no-store`) and `backend/src/common/middleware/request-id.middleware.ts` lines 19-41 (honour a safe inbound `X-Request-Id`, else mint one) → `nest.ts`, with readiness from the registry, liveness from the watchdog's main-loop stamp, a UUIDv7 request id and the platform's async context. `/health/ready` answers 503 **with the same body** through `ServiceUnavailableException` (contracts §11 e.33).

**Files:**
- Copy: `backend/src/modules/metrics/metrics.service.ts` → `v2/libs/platform/src/metrics.ts` (then replace its content)
- Copy: `backend/src/modules/health/health.controller.ts` → `v2/libs/platform/src/nest.ts` (then replace its content)
- Create: `v2/libs/platform/src/config.ts`, `v2/libs/platform/src/health.ts`; Modify: `v2/libs/platform/package.json`, `v2/libs/platform/src/index.ts`, `v2/pnpm-workspace.yaml` (catalog)
- Test: `v2/libs/platform/src/config.spec.ts`, `health.spec.ts`, `nest.spec.ts`

**Interfaces:**
- Consumes: Task 3 — the logger and lifecycle of `@jeeta/platform`; plan 01a — `@jeeta/contracts`: `checkCatalogEntry`, `CHECK_CATALOG` rows (`agent.db`, …), `SAMPLE_STALE_FACTOR`, `CLOCK_STEP_THRESHOLD_MS`, `CLOCK_STEP_SUPPRESS_MS`, `CLOCK_STEP_REPORT_MS`, `HealthLiveResponse`, `HealthReadyResponse`, `HeartbeatCheck`, `Metrics`, `CauseRef`, `CheckId`, `CheckState`, `CheckTier`, `DEFAULT_TENANT_ID`, `WATCHDOG_MAIN_LOOP_STALL_MS`.
- Produces: `@jeeta/platform` (contracts §3.5): `BaseEnvSchema`, `DatabaseEnvSchema`, `TokenVerifyEnvSchema`, `type BaseEnv`, `class ConfigError { issues }`, `loadConfig(schema, env?)`, `readSecretFile(path): string`, `readSecretFileBytes(path): Uint8Array`.
- Produces: `SampleOutcome<V>`, `Evaluation`, `EvalContext`, `CheckSource<V>`, `CheckSpec<V>`, `CheckHandle<V>`, `class HealthRegistry { define; start; stop; evaluateAll(): HeartbeatCheck[]; stateOf(name); ready(version): HealthReadyResponse }`, `registerStandardChecks(opts): { dbUp: () => boolean }`, `class ClockStepDetector { start; stop; lastStepAt; lastStepMs; stepsInLastHour; suppressing }`.
- Produces: `ROUND_TRIP_BUCKETS_MS`, `CounterLike`, `GaugeLike`, `HistogramLike`, `class MetricsRegistry(service, opts?: { processMetrics?: boolean }) { counter; gauge; histogram; render(); contentType }`; `PlatformModule.forRoot(opts)`, `bootstrapService(opts): Promise<INestApplication>`.

- [ ] **Step 1: Write the failing tests**

`v2/libs/platform/src/config.spec.ts`:

```ts
import { chmodSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { z } from 'zod';
import { BaseEnvSchema, ConfigError, loadConfig, readSecretFile, readSecretFileBytes } from './config';

const secret = (content: string, mode: number): string => {
  const file = path.join(mkdtempSync(path.join(tmpdir(), 'jeeta-secret-')), 'value');
  writeFileSync(file, content);
  chmodSync(file, mode);
  return file;
};

describe('loadConfig', () => {
  it('parses once and lists every issue by key, never by value', () => {
    expect(loadConfig(BaseEnvSchema, { NATS_URL: 'nats://nats:4222', NATS_NKEY_SEED_FILE: '/run/secrets/nats_seed' })).toMatchObject({ LOG_LEVEL: 'info', HTTP_HOST: '0.0.0.0' });
    try {
      loadConfig(z.object({ ...BaseEnvSchema.shape, DATABASE_URL_FILE: z.string().min(1) }), { NATS_URL: 'postgres://user:hunter2@x/db' });
      throw new Error('expected a ConfigError');
    } catch (e) {
      expect(e).toBeInstanceOf(ConfigError);
      const issues = (e as ConfigError).issues.join(' ');
      expect(issues).toContain('NATS_URL');
      expect(issues).toContain('NATS_NKEY_SEED_FILE');
      expect(issues).toContain('DATABASE_URL_FILE');
      expect(issues).not.toContain('hunter2');
    }
  });
});

describe('readSecretFile (spec T18, §10.2: files, mode 0400)', () => {
  it('reads a 0400 file and strips one trailing newline', () => {
    expect(readSecretFile(secret('postgresql://x\n', 0o400))).toBe('postgresql://x');
    expect([...readSecretFileBytes(secret('SUAB\n', 0o400))]).toEqual([...Buffer.from('SUAB')]);
  });
  it('refuses a group- or world-readable, an empty or a missing file', () => {
    expect(() => readSecretFile(secret('x', 0o440))).toThrow('group- or world-accessible');
    expect(() => readSecretFile(secret('x', 0o404))).toThrow('group- or world-accessible');
    expect(() => readSecretFile(secret('', 0o400))).toThrow('empty');
    expect(() => readSecretFile('/nonexistent/secret')).toThrow('missing');
  });
});
```

`v2/libs/platform/src/health.spec.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { ClockStepDetector, HealthRegistry, registerStandardChecks, type CheckSpec, type Evaluation } from './health';

describe('HealthRegistry (spec §9.1 sampler / evaluator, §6.4 three-valued)', () => {
  let clock: FakeClock;
  let registry: HealthRegistry;
  beforeEach(() => {
    clock = new FakeClock();
    registry = new HealthRegistry({ service: 'agent', clock, scheduler: clock });
  });
  const dbCheck = (sample: (signal: AbortSignal) => Promise<number>): CheckSpec<number> => ({
    name: 'agent.db', tier: 'K1', readiness: true, cadenceMs: 1000, source: { kind: 'sampler', timeoutMs: 900, sample },
    evaluate: (o): Evaluation => (o.ok ? { state: 'up', detail: null, metrics: { dbLatencyMs: o.value }, ref: null } : { state: 'down', detail: o.error, metrics: {}, ref: null }),
  });

  it('is unknown before the first sample, then evaluates the latest outcome', async () => {
    registry.define(dbCheck(() => Promise.resolve(3)));
    expect(registry.evaluateAll()).toMatchObject([{ name: 'agent.db', state: 'unknown', detail: 'NO_SAMPLE' }]);
    registry.start();
    await clock.advance(0);
    expect(registry.evaluateAll()).toMatchObject([{ state: 'up', metrics: { dbLatencyMs: 3 } }]);
    expect(registry.ready('1.0').status).toBe('ready');
  });

  it('records TIMEOUT for a sample that hangs and never overlaps runs', async () => {
    let runs = 0;
    registry.define(dbCheck(() => { runs += 1; return new Promise<number>(() => undefined); }));
    registry.start();
    await clock.advance(900);
    expect(registry.evaluateAll()).toMatchObject([{ state: 'down', detail: 'TIMEOUT' }]);
    await clock.advance(5000);
    expect(runs).toBe(1);                                  // the hanging run blocks the next one,
    expect(registry.evaluateAll()).toMatchObject([{ state: 'unknown', detail: 'STALE_SAMPLE' }]);   // so it goes unknown at 2c
    expect(registry.ready('1.0').status).toBe('ready');    // unknown never fails readiness
  });

  it('a down readiness check makes /health/ready not-ready', async () => {
    registry.define(dbCheck(() => Promise.reject(new Error('DB_UNREACHABLE'))));
    registry.start();
    await clock.advance(0);
    expect(registry.ready('1.0')).toMatchObject({ status: 'not-ready', checks: [{ name: 'agent.db', state: 'down', detail: 'DB_UNREACHABLE', readiness: true }] });
  });

  it('push sources go stale at 2c; memory sources are read at evaluation; since changes only with state', async () => {
    const handle = registry.define<boolean>({
      name: 'agent.llm', tier: 'K2', readiness: false, cadenceMs: 120_000, source: { kind: 'push' },
      evaluate: (o) => ({ state: o.ok && o.value ? 'up' : 'down', detail: null, metrics: {}, ref: null }),
    });
    handle.record({ ok: true, value: true });
    const first = registry.evaluateAll()[0];
    await clock.advance(10_000);
    expect(registry.evaluateAll()[0]?.since).toBe(first?.since);
    await clock.advance(240_001);
    expect(registry.evaluateAll()[0]).toMatchObject({ state: 'unknown', detail: 'STALE_SAMPLE' });
  });

  it('refuses a check outside the catalog, of another service, or with another cadence', () => {
    expect(() => registry.define({ ...dbCheck(() => Promise.resolve(1)), name: 'agent.nope' })).toThrow('no CHECK_CATALOG row');
    expect(() => registry.define({ ...dbCheck(() => Promise.resolve(1)), name: 'mail.db' })).toThrow('reported by mail');
    expect(() => registry.define({ ...dbCheck(() => Promise.resolve(1)), cadenceMs: 2000, source: { kind: 'sampler', timeoutMs: 900, sample: () => Promise.resolve(1) } })).toThrow('cadence');
  });
});

describe('registerStandardChecks (contracts §6.0(f))', () => {
  it('reports db, bus, outbox and clock-step with their metric keys and thresholds', async () => {
    const clock = new FakeClock();
    const clockStep = new ClockStepDetector({ clock, scheduler: clock });
    const registry = new HealthRegistry({ service: 'agent', clock, scheduler: clock, clockStep });
    let connected = true;
    let oldest: number | null = 1_000;
    const { dbUp } = registerStandardChecks({
      service: 'agent', registry, clockStep, bus: { status: () => ({ connected }) },
      db: { ping: () => Promise.resolve() }, outbox: { stats: () => Promise.resolve({ pending: 2, oldestPendingAgeMs: oldest }) },
    });
    registry.start();
    clockStep.start();
    await clock.advance(1000);
    const byName = () => Object.fromEntries(registry.evaluateAll().map((c) => [c.name, c]));
    expect(byName()['agent.outbox']).toMatchObject({ state: 'up', metrics: { outboxPending: 2, outboxOldestAgeMs: 1000 } });
    expect(byName()['agent.db']?.state).toBe('up');
    expect(dbUp()).toBe(true);
    oldest = 61_000;
    connected = false;
    await clock.advance(1000);
    expect(byName()['agent.outbox']?.state).toBe('down');
    expect(byName()['agent.bus']).toMatchObject({ state: 'down', detail: 'BUS_DISCONNECTED' });
    expect(byName()['agent.clock-step']?.state).toBe('up');
    clock.stepWall(5_000);
    await clock.advance(1000);
    expect(byName()['agent.clock-step']).toMatchObject({ state: 'down', detail: 'CLOCK_STEP', metrics: { steps1h: 1 } });
    expect(clockStep.suppressing()).toBe(true);
    await clock.advance(5000);
    expect(clockStep.suppressing()).toBe(false);
    await clock.advance(600_000);
    expect(byName()['agent.clock-step']?.state).toBe('up');
  });
});
```

`v2/libs/platform/src/nest.spec.ts`:

```ts
import { Test } from '@nestjs/testing';
import { FakeClock } from '@jeeta/kernel';
import { HealthRegistry, registerStandardChecks, ClockStepDetector } from './health';
import { GracefulShutdown, ProcessWatchdog } from './lifecycle';
import { createLogger } from './logger';
import { MetricsRegistry } from './metrics';
import { PlatformModule } from './nest';

describe('PlatformModule (contracts §6.0(g))', () => {
  it('serves /health/live, /health/ready with 503 and the same body when a readiness check is down, and /metrics', async () => {
    const clock = new FakeClock();
    const logger = createLogger({ service: 'agent', version: 't', level: 'error', sink: () => undefined });
    const registry = new HealthRegistry({ service: 'agent', clock, scheduler: clock });
    let connected = true;
    registerStandardChecks({ service: 'agent', registry, clockStep: new ClockStepDetector({ clock, scheduler: clock }), bus: { status: () => ({ connected }) } });
    const metrics = new MetricsRegistry('agent', { processMetrics: false });
    metrics.counter('jeeta_agent_attempts_total', 'attempts').inc();
    expect(() => metrics.counter('attempts_total', 'bad name')).toThrow('jeeta_agent_');
    const watchdog = new ProcessWatchdog({ logger, clock, scheduler: clock, shutdown: new GracefulShutdown({ service: 'agent', logger }) });
    const moduleRef = await Test.createTestingModule({ imports: [PlatformModule.forRoot({ service: 'agent', version: '9.9.9', startedAt: clock.wallNow(), registry, metrics, watchdog })] }).compile();
    const app = moduleRef.createNestApplication();
    await app.listen(0, '127.0.0.1');
    const url = await app.getUrl();
    try {
      const live = await fetch(`${url}/health/live`);
      expect([live.status, ((await live.json()) as { status: string }).status]).toEqual([200, 'ok']);
      expect((await fetch(`${url}/health/ready`)).status).toBe(200);
      connected = false;
      const notReady = await fetch(`${url}/health/ready`);
      expect(notReady.status).toBe(503);
      expect(await notReady.json()).toMatchObject({ service: 'agent', version: '9.9.9', status: 'not-ready', checks: expect.arrayContaining([expect.objectContaining({ name: 'agent.bus', state: 'down' })]) as unknown });
      const text = await (await fetch(`${url}/metrics`)).text();
      expect(text).toContain('jeeta_agent_attempts_total{service="agent"} 1');
    } finally {
      await app.close();
    }
  });
});
```

In `v2/pnpm-workspace.yaml`, replace

```yaml
  vite: 5.4.21
```

with

```yaml
  vite: 5.4.21
  # metrics (@jeeta/platform): the renamed successor of prom-client (prom-client 15.1.3, the version v1 runs, is
  # deprecated with "replaced by @prometheus-io/client"); the same API, proven by libs/platform's tests; published 2026-08-27
  '@prometheus-io/client': 0.16.1
```

In `v2/libs/platform/package.json`, replace

```json
  "dependencies": {
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*"
  }
}
```

with

```json
  "dependencies": {
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*",
    "@nestjs/common": "catalog:",
    "@nestjs/core": "catalog:",
    "@nestjs/platform-express": "catalog:",
    "@prometheus-io/client": "catalog:",
    "reflect-metadata": "catalog:",
    "rxjs": "catalog:",
    "zod": "catalog:"
  },
  "devDependencies": {
    "@nestjs/testing": "catalog:"
  }
}
```

Run: `pnpm install && pnpm --filter @jeeta/platform test`

Expected: FAIL: `Cannot find module './config' from 'src/config.spec.ts'` (and `./health` from the two other files).

- [ ] **Step 2: Implement configuration, health, metrics and the Nest edge (two of them as copies of v1 files whose content is replaced)**

Run: `cp ../backend/src/modules/metrics/metrics.service.ts libs/platform/src/metrics.ts && cp ../backend/src/modules/health/health.controller.ts libs/platform/src/nest.ts`

Expected: no output. Replace the content of each copy with the file below.

`v2/libs/platform/src/config.ts`:

```ts
// Configuration and secret files (docs/v2/contracts.md §3.5; spec §6.1, T18, §10.2; D61).
import { readFileSync, statSync } from 'node:fs';
import { z } from 'zod';

export const BaseEnvSchema = z.object({
  NODE_ENV: z.enum(['development', 'test', 'production']).default('development'),
  LOG_LEVEL: z.enum(['debug', 'info', 'warn', 'error']).default('info'),
  APP_VERSION: z.string().min(1).default('0.0.0-dev'),
  SERVICE_INSTANCE: z.string().min(1).max(120).optional(),
  TENANT_ID: z.uuidv7().default('01900000-0000-7000-8000-000000000001'),
  HTTP_HOST: z.string().min(1).default('0.0.0.0'),
  NATS_URL: z.string().regex(/^nats:\/\//),
  NATS_NKEY_SEED_FILE: z.string().min(1),
});
export type BaseEnv = z.output<typeof BaseEnvSchema>;
export const DatabaseEnvSchema = z.object({
  DATABASE_URL_FILE: z.string().min(1),
  DB_POOL_MAX: z.coerce.number().int().min(1).max(50).default(5),
});
export const TokenVerifyEnvSchema = z.object({
  AUTH_JWT_ISSUER: z.string().min(1).default('jeeta-v2-auth'),
  AUTH_JWT_AUDIENCE: z.string().min(1).default('jeeta-v2'),
});

export class ConfigError extends Error {
  readonly issues: ReadonlyArray<string>;
  constructor(issues: ReadonlyArray<string>) {
    super(`invalid configuration: ${issues.join('; ')}`);
    this.name = 'ConfigError';
    this.issues = issues;
  }
}

/** The only process.env reader in v2 service code (spec §6.1: composition/config.ts only). Parses once; throws
 *  ConfigError listing every issue by key name — never the value. */
export function loadConfig<S extends z.ZodType>(schema: S, env: Record<string, string | undefined> = process.env): z.output<S> {
  const parsed = schema.safeParse(env);
  if (parsed.success) return parsed.data;
  throw new ConfigError(parsed.error.issues.map((i) => `${i.path.join('.') || '(root)'}: ${i.code}`));
}

function checkedFile(path: string): Buffer {
  let mode: number;
  try {
    mode = statSync(path).mode;
  } catch {
    throw new ConfigError([`${path}: secret file missing`]);
  }
  if ((mode & 0o077) !== 0) throw new ConfigError([`${path}: secret file is group- or world-accessible (mode ${(mode & 0o777).toString(8)}; expected 0400)`]);
  const content = readFileSync(path);
  if (content.length === 0) throw new ConfigError([`${path}: secret file is empty`]);
  return content;
}

/** Spec T18/§10.2: a per-service file, mode 0400, owned by the service user. ConfigError when the file is missing,
 *  empty, or group/world-accessible. A trailing newline is stripped. Never logs the content. */
export function readSecretFile(path: string): string {
  const text = checkedFile(path).toString('utf8').replace(/\r?\n$/, '');
  if (text === '') throw new ConfigError([`${path}: secret file is empty`]);
  return text;
}
export function readSecretFileBytes(path: string): Uint8Array {
  const bytes = checkedFile(path);
  const end = bytes.at(-1) === 0x0a ? (bytes.at(-2) === 0x0d ? bytes.length - 2 : bytes.length - 1) : bytes.length;
  return new Uint8Array(bytes.subarray(0, end));
}
```

`v2/libs/platform/src/health.ts`:

```ts
// The sampler / evaluator framework and the three-valued health registry (spec §9.1, §6.4; docs/v2/contracts.md §3.5,
// §2.6, D74), the standard checks of every service (D23, §6.0(f)) and the clock-step detector (spec §6.4, D73).
// Readiness follows v1 backend/src/modules/health/health.controller.ts:37-62 (readiness = can this instance serve now),
// generalised from one database ping to every readiness check, with `unknown` never failing it.
import {
  CLOCK_STEP_REPORT_MS, CLOCK_STEP_SUPPRESS_MS, CLOCK_STEP_THRESHOLD_MS, SAMPLE_STALE_FACTOR, checkCatalogEntry,
  type CauseRef, type CheckId, type CheckState, type CheckTier, type HealthReadyResponse, type HeartbeatCheck, type Metrics,
  type ServiceName,
} from '@jeeta/contracts';
import type { Clock, Scheduler, TimerHandle } from '@jeeta/kernel';

export type SampleOutcome<V> = { ok: true; value: V } | { ok: false; error: string };
export interface Evaluation { state: CheckState; detail: string | null; metrics: Metrics; ref: CauseRef | null }
export interface EvalContext { sampleAgeMs: number; cadenceMs: number; clockStepSuppressed: boolean }
export type CheckSource<V> =
  | { kind: 'sampler'; timeoutMs: number; sample: (signal: AbortSignal) => Promise<V> }
  | { kind: 'push' }
  | { kind: 'memory'; read: () => V };
export interface CheckSpec<V> {
  name: CheckId; tier: CheckTier; readiness: boolean; cadenceMs: number; source: CheckSource<V>;
  evaluate: (outcome: SampleOutcome<V>, ctx: EvalContext) => Evaluation;
}
export interface CheckHandle<V> { record(outcome: SampleOutcome<V>): void; remove(): void }

/** Spec §6.4 "Saat": every second compares the wall delta with the monotonic delta; a difference bigger than
 *  thresholdMs is a step; suppressing() is true for suppressMs after it. */
export class ClockStepDetector {
  private readonly thresholdMs: number;
  private readonly suppressMs: number;
  private timer: TimerHandle | null = null;
  private lastWall = 0;
  private lastMono = 0;
  private steps: Array<{ mono: number; at: string; ms: number }> = [];
  constructor(private readonly o: { clock: Clock; scheduler: Scheduler; thresholdMs?: number; suppressMs?: number }) {
    this.thresholdMs = o.thresholdMs ?? CLOCK_STEP_THRESHOLD_MS;
    this.suppressMs = o.suppressMs ?? CLOCK_STEP_SUPPRESS_MS;
  }
  start(): void {
    if (this.timer !== null) return;
    this.lastWall = this.o.clock.wallNow().getTime();
    this.lastMono = this.o.clock.monotonicMs();
    const tick = (): void => {
      const wall = this.o.clock.wallNow().getTime();
      const mono = this.o.clock.monotonicMs();
      const jump = (wall - this.lastWall) - (mono - this.lastMono);
      if (Math.abs(jump) > this.thresholdMs) this.steps.push({ mono, at: new Date(wall).toISOString(), ms: jump });
      this.steps = this.steps.filter((s) => mono - s.mono <= 3_600_000);
      this.lastWall = wall;
      this.lastMono = mono;
      this.timer = this.o.scheduler.setTimeout(tick, 1000);
    };
    this.timer = this.o.scheduler.setTimeout(tick, 1000);
  }
  stop(): void { this.timer?.cancel(); this.timer = null; }
  lastStepAt(): string | null { return this.steps.at(-1)?.at ?? null; }
  lastStepMs(): number | null { return this.steps.at(-1)?.ms ?? null; }
  stepsInLastHour(): number { return this.steps.length; }
  suppressing(): boolean {
    const last = this.steps.at(-1);
    return last !== undefined && this.o.clock.monotonicMs() - last.mono < this.suppressMs;
  }
  /** @internal Monotonic ms since the last step (null without one). */
  sinceLastStepMs(): number | null {
    const last = this.steps.at(-1);
    return last === undefined ? null : this.o.clock.monotonicMs() - last.mono;
  }
}

interface Entry {
  spec: CheckSpec<unknown>;
  outcome: SampleOutcome<unknown> | null;
  atMono: number;
  atWall: string;
  state: CheckState;
  since: string;
  running: Promise<void> | null;
  abort: AbortController | null;
  timer: TimerHandle | null;
  removed: boolean;
}

export class HealthRegistry {
  private readonly checks = new Map<string, Entry>();
  private started = false;
  private readonly createdAt: string;
  constructor(private readonly o: { service: ServiceName; clock: Clock; scheduler: Scheduler; clockStep?: ClockStepDetector }) {
    this.createdAt = o.clock.wallNowIso();
  }

  /** Throws when the check is not in CHECK_CATALOG, belongs to another service, or its cadence or tier differ. */
  define<V>(spec: CheckSpec<V>): CheckHandle<V> {
    const catalog = checkCatalogEntry(spec.name);
    if (catalog === null) throw new Error(`${spec.name}: no CHECK_CATALOG row`);
    if (catalog.reportedBy !== this.o.service) throw new Error(`${spec.name}: reported by ${catalog.reportedBy}, not ${this.o.service}`);
    if (catalog.cadenceMs !== spec.cadenceMs) throw new Error(`${spec.name}: cadence ${spec.cadenceMs} ms differs from CHECK_CATALOG (${catalog.cadenceMs} ms)`);
    if (catalog.tier !== spec.tier) throw new Error(`${spec.name}: tier ${spec.tier} differs from CHECK_CATALOG (${catalog.tier})`);
    if (spec.source.kind === 'sampler' && spec.source.timeoutMs >= spec.cadenceMs) throw new Error(`${spec.name}: sampler timeout must be < cadence`);
    if (this.checks.has(spec.name)) throw new Error(`${spec.name}: defined twice`);
    const entry: Entry = {
      spec: spec as CheckSpec<unknown>, outcome: null, atMono: 0, atWall: this.createdAt, state: 'unknown', since: this.createdAt,
      running: null, abort: null, timer: null, removed: false,
    };
    this.checks.set(spec.name, entry);
    if (this.started && spec.source.kind === 'sampler') this.runSampler(entry);
    return {
      record: (outcome) => { this.record(entry, outcome); },
      remove: () => {
        entry.removed = true;
        entry.timer?.cancel();
        entry.abort?.abort();
        this.checks.delete(spec.name);
      },
    };
  }

  start(): void {
    if (this.started) return;
    this.started = true;
    for (const e of this.checks.values()) if (e.spec.source.kind === 'sampler') this.runSampler(e);
  }

  async stop(): Promise<void> {
    this.started = false;
    const running: Array<Promise<void>> = [];
    for (const e of this.checks.values()) {
      e.timer?.cancel();
      e.abort?.abort();
      if (e.running !== null) running.push(e.running);
    }
    await Promise.allSettled(running);
  }

  private record(e: Entry, outcome: SampleOutcome<unknown>): void {
    e.outcome = outcome;
    e.atMono = this.o.clock.monotonicMs();
    e.atWall = this.o.clock.wallNowIso();
  }

  /** The next run starts c after the previous START, or when the previous settles if that is later. */
  private runSampler(e: Entry): void {
    const source = e.spec.source;
    if (source.kind !== 'sampler' || e.removed || !this.started) return;
    const startMono = this.o.clock.monotonicMs();
    const abort = new AbortController();
    e.abort = abort;
    let timedOut = false;
    const timeout = this.o.scheduler.setTimeout(() => {
      timedOut = true;
      abort.abort();
      this.record(e, { ok: false, error: 'TIMEOUT' });
    }, source.timeoutMs);
    e.running = source.sample(abort.signal).then(
      (value) => { if (!timedOut) this.record(e, { ok: true, value }); },
      (err: unknown) => { if (!timedOut) this.record(e, { ok: false, error: err instanceof Error && /^[A-Z][A-Z0-9_]+$/.test(err.message) ? err.message : 'SAMPLE_FAILED' }); },
    ).finally(() => {
      timeout.cancel();
      e.running = null;
      const wait = Math.max(startMono + e.spec.cadenceMs - this.o.clock.monotonicMs(), 0);
      if (this.started && !e.removed) e.timer = this.o.scheduler.setTimeout(() => this.runSampler(e), wait);
    });
  }

  /** Memory only — the heartbeat calls this every tick (spec §9.2: no IO at tick time). */
  evaluateAll(): HeartbeatCheck[] {
    const suppressed = this.o.clockStep?.suppressing() ?? false;
    const now = this.o.clock.monotonicMs();
    const out: HeartbeatCheck[] = [];
    for (const e of this.checks.values()) {
      let observedAt = e.atWall;
      let evaluation: Evaluation;
      const source = e.spec.source;
      if (source.kind === 'memory') {
        let outcome: SampleOutcome<unknown>;
        try { outcome = { ok: true, value: source.read() }; } catch { outcome = { ok: false, error: 'READ_FAILED' }; }
        observedAt = this.o.clock.wallNowIso();
        evaluation = e.spec.evaluate(outcome, { sampleAgeMs: 0, cadenceMs: e.spec.cadenceMs, clockStepSuppressed: suppressed });
      } else if (e.outcome === null) {
        evaluation = { state: 'unknown', detail: 'NO_SAMPLE', metrics: {}, ref: null };
      } else {
        const age = now - e.atMono;
        if (age > SAMPLE_STALE_FACTOR * e.spec.cadenceMs) {
          evaluation = suppressed
            ? { state: e.state, detail: 'STALE_SAMPLE', metrics: { sampleAgeMs: age }, ref: null }
            : { state: 'unknown', detail: 'STALE_SAMPLE', metrics: { sampleAgeMs: age }, ref: null };
        } else {
          evaluation = e.spec.evaluate(e.outcome, { sampleAgeMs: age, cadenceMs: e.spec.cadenceMs, clockStepSuppressed: suppressed });
        }
      }
      if (evaluation.state !== e.state) {
        e.state = evaluation.state;
        e.since = this.o.clock.wallNowIso();
      }
      out.push({ name: e.spec.name, state: e.state, since: e.since, observedAt, detail: evaluation.detail, metrics: evaluation.metrics, ref: evaluation.ref });
    }
    return out;
  }

  stateOf(name: CheckId): CheckState {
    return this.checks.get(name)?.state ?? 'unknown';
  }

  /** 200 iff no readiness check is `down` (`unknown` never fails it, spec §6.4). */
  ready(version: string): HealthReadyResponse {
    const evaluated = new Map(this.evaluateAll().map((c) => [c.name, c]));
    const now = this.o.clock.monotonicMs();
    const checks = [...this.checks.values()].map((e) => ({
      name: e.spec.name, tier: e.spec.tier, readiness: e.spec.readiness, state: e.state,
      detail: evaluated.get(e.spec.name)?.detail ?? null,
      ageMs: e.spec.source.kind === 'memory' || e.outcome === null ? 0 : Math.max(Math.round(now - e.atMono), 0),
    }));
    const notReady = checks.some((c) => c.readiness && c.state === 'down');
    return { service: this.o.service, version, status: notReady ? 'not-ready' : 'ready', at: this.o.clock.wallNowIso(), checks };
  }
}

const sampleError = (o: SampleOutcome<unknown>): string => (o.ok ? 'OK' : o.error);

/** Defines <svc>.db, <svc>.bus, <svc>.outbox, <svc>.jobs and <svc>.clock-step (D23, contracts §6.0(f)) and returns the
 *  consumer gate (true iff <svc>.db is `up`). */
export function registerStandardChecks(opts: {
  service: ServiceName; registry: HealthRegistry; clockStep: ClockStepDetector;
  bus: { status: () => { connected: boolean } };
  db?: { ping: (timeoutMs: number) => Promise<void> };
  outbox?: { stats: () => Promise<{ pending: number; oldestPendingAgeMs: number | null }> };
  jobs?: { stats: () => Promise<{ pending: number; due: number; running: number; oldestDueAgeMs: number | null; failedLastHour: number }> };
}): { dbUp: () => boolean } {
  const { service, registry } = opts;
  const id = (check: string): CheckId => `${service}.${check}`;
  const db = opts.db;
  if (db !== undefined) {
    registry.define<number>({
      name: id('db'), tier: 'K1', readiness: true, cadenceMs: 1000,
      source: { kind: 'sampler', timeoutMs: 900, sample: async () => { const t0 = performance.now(); await db.ping(900); return Math.round(performance.now() - t0); } },
      evaluate: (o) => (o.ok ? { state: 'up', detail: null, metrics: { dbLatencyMs: o.value }, ref: null } : { state: 'down', detail: sampleError(o), metrics: { dbLatencyMs: null }, ref: null }),
    });
  }
  registry.define<boolean>({
    name: id('bus'), tier: 'K1', readiness: true, cadenceMs: 1000,
    source: { kind: 'memory', read: () => opts.bus.status().connected },
    evaluate: (o) => ({ state: o.ok && o.value ? 'up' : 'down', detail: o.ok && o.value ? null : 'BUS_DISCONNECTED', metrics: {}, ref: null }),
  });
  const outbox = opts.outbox;
  if (outbox !== undefined) {
    registry.define({
      name: id('outbox'), tier: 'K1', readiness: false, cadenceMs: 1000,
      source: { kind: 'sampler', timeoutMs: 900, sample: () => outbox.stats() },
      evaluate: (o): Evaluation => {
        if (!o.ok) return { state: 'unknown', detail: o.error, metrics: {}, ref: null };
        const age = o.value.oldestPendingAgeMs;
        return { state: age !== null && age > 60_000 ? 'down' : 'up', detail: null, metrics: { outboxPending: o.value.pending, outboxOldestAgeMs: age, outboxFailed: null }, ref: null };
      },
    });
  }
  const jobs = opts.jobs;
  if (jobs !== undefined) {
    registry.define({
      name: id('jobs'), tier: 'K1', readiness: false, cadenceMs: 1000,
      source: { kind: 'sampler', timeoutMs: 900, sample: () => jobs.stats() },
      evaluate: (o): Evaluation => {
        if (!o.ok) return { state: 'unknown', detail: o.error, metrics: {}, ref: null };
        const s = o.value;
        return {
          state: s.oldestDueAgeMs !== null && s.oldestDueAgeMs > 120_000 ? 'down' : 'up', detail: null, ref: null,
          metrics: { jobsPending: s.pending, jobsDue: s.due, jobsRunning: s.running, jobsOldestDueAgeMs: s.oldestDueAgeMs, jobsFailed1h: s.failedLastHour },
        };
      },
    });
  }
  const clockStep = opts.clockStep;
  registry.define({
    name: id('clock-step'), tier: 'K1', readiness: false, cadenceMs: 1000,
    source: { kind: 'memory', read: () => ({ since: clockStep.sinceLastStepMs(), lastStepMs: clockStep.lastStepMs(), lastStepAt: clockStep.lastStepAt(), steps1h: clockStep.stepsInLastHour() }) },
    evaluate: (o): Evaluation => {
      if (!o.ok) return { state: 'unknown', detail: o.error, metrics: {}, ref: null };
      const recent = o.value.since !== null && o.value.since < CLOCK_STEP_REPORT_MS;
      return { state: recent ? 'down' : 'up', detail: recent ? 'CLOCK_STEP' : null, ref: null, metrics: { lastStepMs: o.value.lastStepMs, lastStepAt: o.value.lastStepAt, steps1h: o.value.steps1h } };
    },
  });
  return { dbUp: () => registry.stateOf(id('db')) === 'up' };
}
```

`v2/libs/platform/src/metrics.ts`:

```ts
// MetricsRegistry (docs/v2/contracts.md §3.5). Lifted from v1 backend/src/modules/metrics/metrics.service.ts:25-77 (a
// DEDICATED prom-client Registry, default process metrics, histogram buckets), changed: @prometheus-io/client (the
// renamed prom-client, same API) instead of prom-client, the default label is service=<service> instead of replica,
// every metric name must be jeeta_<service>_<name>_<unit> (contracts §1.4), and the HTTP series are left to the
// services that serve HTTP routes (the gateway).
import { Counter, Gauge, Histogram, Registry, collectDefaultMetrics } from '@prometheus-io/client';
import type { ServiceName } from '@jeeta/contracts';

export const ROUND_TRIP_BUCKETS_MS: readonly number[] = [5, 10, 25, 50, 100, 250, 500, 1000, 2500, 5000, 10000, 30000, 60000, 120000, 300000, 600000];
export interface CounterLike { inc(labels?: Record<string, string>, value?: number): void }
export interface GaugeLike { set(labels: Record<string, string>, value: number): void }
export interface HistogramLike { observe(labels: Record<string, string>, value: number): void }

export class MetricsRegistry {
  private readonly registry = new Registry();
  /** opts.processMetrics (Contract addition P1, default true): the client's default process metrics. */
  constructor(private readonly service: ServiceName, opts: { processMetrics?: boolean } = {}) {
    this.registry.setDefaultLabels({ service });
    if (opts.processMetrics !== false) collectDefaultMetrics({ register: this.registry, prefix: `jeeta_${service}_` });
  }
  private checked(name: string): string {
    if (!new RegExp(`^jeeta_${this.service}_[a-z][a-z0-9_]*$`).test(name)) throw new Error(`metric ${name} must be named jeeta_${this.service}_<name>_<unit>`);
    return name;
  }
  counter(name: string, help: string, labelNames: readonly string[] = []): CounterLike {
    const c = new Counter({ name: this.checked(name), help, labelNames: [...labelNames], registers: [this.registry] });
    return { inc: (labels, value) => { if (labels) c.inc(labels, value ?? 1); else c.inc(value ?? 1); } };
  }
  gauge(name: string, help: string, labelNames: readonly string[] = []): GaugeLike {
    const g = new Gauge({ name: this.checked(name), help, labelNames: [...labelNames], registers: [this.registry] });
    return { set: (labels, value) => { g.set(labels, value); } };
  }
  histogram(name: string, help: string, labelNames: readonly string[] = [], buckets: readonly number[] = ROUND_TRIP_BUCKETS_MS): HistogramLike {
    const h = new Histogram({ name: this.checked(name), help, labelNames: [...labelNames], buckets: [...buckets], registers: [this.registry] });
    return { observe: (labels, value) => { h.observe(labels, value); } };
  }
  render(): Promise<string> { return this.registry.metrics(); }
  get contentType(): string { return this.registry.contentType; }
}
```

`v2/libs/platform/src/nest.ts`:

```ts
// The NestJS edge (docs/v2/contracts.md §3.5, §6.0(g)): GET /health/live, /health/ready (200/503 with the same body,
// via ServiceUnavailableException — contracts §11 e.33) and /metrics; bootstrapService creates and listens.
// Health lifted from v1 backend/src/modules/health/health.controller.ts:1-63 (liveness never touches a dependency;
// readiness 503 when not ready; Cache-Control: no-store), changed: the three-valued registry decides readiness and
// liveness is the watchdog's main-loop stamp. The request id lifted from v1
// backend/src/common/middleware/request-id.middleware.ts:19-41 (honour a safe inbound X-Request-Id, else mint one),
// changed: a UUIDv7 and the platform's async context.
import { Controller, Get, Header, Inject, Module, ServiceUnavailableException, type DynamicModule, type INestApplication, type LoggerService, type Type } from '@nestjs/common';
import { NestFactory } from '@nestjs/core';
import type { NestExpressApplication } from '@nestjs/platform-express';
import { DEFAULT_TENANT_ID, WATCHDOG_MAIN_LOOP_STALL_MS, type HealthLiveResponse, type HealthReadyResponse, type ServiceName } from '@jeeta/contracts';
import { UuidV7Generator } from '@jeeta/kernel';
import type { HealthRegistry } from './health';
import type { GracefulShutdown, ProcessWatchdog } from './lifecycle';
import { runWithContext, type Logger } from './logger';
import type { MetricsRegistry } from './metrics';

const PLATFORM = 'JEETA_PLATFORM_OPTIONS';
interface PlatformOptions {
  service: ServiceName; version: string; startedAt: Date; registry: HealthRegistry; metrics: MetricsRegistry; watchdog: ProcessWatchdog;
}

@Controller()
class HealthController {
  constructor(@Inject(PLATFORM) private readonly o: PlatformOptions) {}

  @Get('health/live')
  @Header('Cache-Control', 'no-store')
  live(): HealthLiveResponse {
    const age = Math.round(this.o.watchdog.lastBeatAgeMs());
    const body: HealthLiveResponse = {
      service: this.o.service, version: this.o.version, status: age < WATCHDOG_MAIN_LOOP_STALL_MS ? 'ok' : 'stalled',
      uptimeMs: Math.max(Date.now() - this.o.startedAt.getTime(), 0), lastLoopTickAgeMs: age,
    };
    if (body.status === 'stalled') throw new ServiceUnavailableException(body);
    return body;
  }

  @Get('health/ready')
  @Header('Cache-Control', 'no-store')
  ready(): HealthReadyResponse {
    const body = this.o.registry.ready(this.o.version);
    if (body.status !== 'ready') throw new ServiceUnavailableException(body);
    return body;
  }

  @Get('metrics')
  @Header('Cache-Control', 'no-store')
  @Header('Content-Type', 'text/plain; version=0.0.4; charset=utf-8')
  metrics(): Promise<string> {
    return this.o.metrics.render();
  }
}

@Module({})
export class PlatformModule {
  static forRoot(opts: PlatformOptions): DynamicModule {
    return { module: PlatformModule, controllers: [HealthController], providers: [{ provide: PLATFORM, useValue: opts }] };
  }
}

class NestLogger implements LoggerService {
  constructor(private readonly logger: Logger) {}
  log(message: unknown, context?: string): void { this.logger.info(String(message), { context }); }
  error(message: unknown, trace?: string, context?: string): void { this.logger.error(String(message), { context, trace }); }
  warn(message: unknown, context?: string): void { this.logger.warn(String(message), { context }); }
  debug(message: unknown, context?: string): void { this.logger.debug(String(message), { context }); }
  verbose(message: unknown, context?: string): void { this.logger.debug(String(message), { context }); }
}

const SAFE_ID = /^[A-Za-z0-9._-]{1,128}$/;

/** Creates the Nest app (JSON body ≤ 1 MiB), listens on host:port, registers app.close() as a 'close' shutdown step,
 *  installs shutdown + watchdog. */
export async function bootstrapService(opts: {
  service: ServiceName; appModule: Type<unknown>; host: string; port: number;
  logger: Logger; shutdown: GracefulShutdown; watchdog: ProcessWatchdog;
}): Promise<INestApplication> {
  const app = await NestFactory.create<NestExpressApplication>(opts.appModule, { logger: new NestLogger(opts.logger), bodyParser: false });
  app.useBodyParser('json', { limit: '1mb' });
  const ids = new UuidV7Generator();
  app.use((req: { headers: Record<string, string | string[] | undefined> }, res: { setHeader(k: string, v: string): void }, next: () => void) => {
    const inbound = req.headers['x-request-id'];
    const candidate = Array.isArray(inbound) ? inbound[0] : inbound;
    const id = candidate !== undefined && SAFE_ID.test(candidate) ? candidate : ids.next();
    res.setHeader('X-Request-Id', id);
    runWithContext({ correlationId: id, causationId: null, tenantId: DEFAULT_TENANT_ID, actor: { kind: 'system', id: `${opts.service}:http` }, requestId: id }, next);
  });
  opts.shutdown.register({ name: 'http', phase: 'close', run: () => app.close() });
  opts.shutdown.install();
  opts.watchdog.start();
  await app.listen(opts.port, opts.host);
  opts.logger.info('listening', { host: opts.host, port: opts.port });
  return app;
}
```

`v2/libs/platform/src/index.ts`:

```ts
// @jeeta/platform — service bootstrap, used from src/composition/** and src/adapters/** only (docs/v2/contracts.md §3.5).
export { BaseEnvSchema, DatabaseEnvSchema, TokenVerifyEnvSchema, ConfigError, loadConfig, readSecretFile, readSecretFileBytes } from './config';
export type { BaseEnv } from './config';
export type { LogLevel, Logger, ContextValues } from './logger';
export { createLogger, runWithContext, currentContext } from './logger';
export type { SampleOutcome, Evaluation, EvalContext, CheckSource, CheckSpec, CheckHandle } from './health';
export { HealthRegistry, registerStandardChecks, ClockStepDetector } from './health';
export type { CounterLike, GaugeLike, HistogramLike } from './metrics';
export { ROUND_TRIP_BUCKETS_MS, MetricsRegistry } from './metrics';
export type { ShutdownPhase, ShutdownStep, Ticker, SystemdNotifier } from './lifecycle';
export { GracefulShutdown, ProcessWatchdog, startTicker, createSystemdNotifier } from './lifecycle';
export { PlatformModule, bootstrapService } from './nest';
```

Run: `pnpm --filter @jeeta/platform test`

Expected: `Tests: 19 passed, 19 total` — a configuration error naming keys and codes but never a value; a secret file refused when missing, empty or group/world-accessible; `unknown` before the first sample, `TIMEOUT` for a hanging sample and `STALE_SAMPLE` at 2 × cadence without overlapping runs; a down readiness check making `/health/ready` 503 with the same body; a check outside `CHECK_CATALOG`, of another service or with another cadence refused; the outbox `down` past 60 s, the bus `BUS_DISCONNECTED`, a 5 s wall-clock step `CLOCK_STEP` with `steps1h: 1`; `/metrics` with `jeeta_agent_attempts_total{service="agent"} 1` and a name outside `jeeta_agent_` refused.

Run: `pnpm build && pnpm typecheck && pnpm lint && pnpm arch && pnpm check:catalog`

Expected: silent gates; `✔ no dependency violations found (…)`; `catalog check OK (…)`.

- [ ] **Step 3: Commit**

```bash
cd ..
git add v2/pnpm-workspace.yaml v2/pnpm-lock.yaml v2/libs/platform
git commit -m "feat(v2-platform): configuration, metrics, the three-valued health registry and the Nest edge"
cd v2
```

---

### Task 12: PostgreSQL bootstrap pairs — one database and one role per service, reversible

Spec §11.1 (one PostgreSQL, one database and one role per service, no access across databases) and contracts §9.2, §11 b.7: `deploy/postgres/init/010-<svc>.sql` creates role `v2_<svc>` (LOGIN, password from the psql variable `:v2_<svc>_password`) and database `v2_<svc>` owned by it, revokes `CONNECT` from `PUBLIC` and grants it to the role only; `deploy/postgres/teardown/010-<svc>.sql` reverts it exactly. Both are idempotent (owner's rule: every database change is a reversible pair). The teardown removes only what init added — an **empty** database and its role: while `v2_<svc>` still holds a relation other than `_prisma_migrations` it raises `teardown refused` (psql exit 3) and drops nothing, because the owner's rule also says a down never touches operator or runtime data; the service's migrations are reverted first (`jeeta-migrate-down --all`), then the teardown runs. The template `hello` of Task 14 gets its pair too (`v2_hello`, development and tests only). Two deliberate differences from the proven b.7 form, recorded under spec problems: the role is named `v2_<svc>` as §9.2's table says (b.7 shows `hello_svc`), and no `v2_<svc>_shadow` database is created on the machine — a shadow database is an authoring tool (`prisma migrate dev`, parity) and lives only where those run (CI, a developer's stack).

**Files:**
- Create: `v2/deploy/postgres/init/010-auth.sql`, `v2/deploy/postgres/teardown/010-auth.sql`
- Create: `v2/deploy/postgres/init/010-mail.sql`, `v2/deploy/postgres/teardown/010-mail.sql`
- Create: `v2/deploy/postgres/init/010-conversation.sql`, `v2/deploy/postgres/teardown/010-conversation.sql`
- Create: `v2/deploy/postgres/init/010-agent.sql`, `v2/deploy/postgres/teardown/010-agent.sql`
- Create: `v2/deploy/postgres/init/010-phone.sql`, `v2/deploy/postgres/teardown/010-phone.sql`
- Create: `v2/deploy/postgres/init/010-monitor.sql`, `v2/deploy/postgres/teardown/010-monitor.sql`
- Create: `v2/deploy/postgres/init/010-hello.sql`, `v2/deploy/postgres/teardown/010-hello.sql`
- Test: `v2/tests/libs-contract/test/postgres-bootstrap.contract.spec.ts`

**Interfaces:**
- Consumes: Task 7 — `startPostgres` (`test/support.ts`); plan 01a — `TEST_IMAGES.postgres`, `labelArgs()`, `requireDocker()`, `removeTestContainers()`.
- Produces: `v2/deploy/postgres/init/010-<svc>.sql` and `teardown/010-<svc>.sql` for auth, mail, conversation, agent, phone, monitor and hello; run as the cluster superuser with psql after `\set v2_<svc>_password <password>` (Task 17 shows the exact pipe).

- [ ] **Step 1: Write the failing test**

`v2/tests/libs-contract/test/postgres-bootstrap.contract.spec.ts`:

```ts
// The database bootstrap pairs of contracts §9.2 / §11 b.7 (deploy/postgres/init + teardown) against real PostgreSQL:
// init twice (idempotent) → the role logs in to its own database only; teardown twice (idempotent) → gone; init again;
// teardown refuses a database that still holds tables (the owner's rule: a down never deletes runtime data).
// psql runs in a throw-away container of the same image on the host network (it needs \gexec and \set).
import { spawn } from 'node:child_process';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { Client } from 'pg';
import { TEST_IMAGES, labelArgs, removeTestContainers, requireDocker, type PgContainer } from '@jeeta/test-kit';
import { startPostgres } from './support';

const DEPLOY = path.join(__dirname, '..', '..', '..', 'deploy', 'postgres');
const SERVICES = ['auth', 'mail', 'conversation', 'agent', 'phone', 'monitor', 'hello'] as const;

const psql = (adminUrl: string, script: string): Promise<{ code: number | null; out: string }> =>
  new Promise((resolve) => {
    const child = spawn('docker', ['run', '--rm', '-i', ...labelArgs(), '--network', 'host', '--entrypoint', 'psql', TEST_IMAGES.postgres,
      adminUrl, '-v', 'ON_ERROR_STOP=1', '-q', '-f', '-'], { stdio: ['pipe', 'pipe', 'pipe'] });
    let out = '';
    child.stdout.on('data', (d: Buffer) => { out += d.toString(); });
    child.stderr.on('data', (d: Buffer) => { out += d.toString(); });
    child.on('exit', (code) => resolve({ code, out }));
    child.stdin.end(script);
  });
const init = (svc: string, password: string): string =>
  `\\set v2_${svc}_password ${password}\n${readFileSync(path.join(DEPLOY, 'init', `010-${svc}.sql`), 'utf8')}`;
const teardown = (svc: string): string => readFileSync(path.join(DEPLOY, 'teardown', `010-${svc}.sql`), 'utf8');

let pg: PgContainer;
let admin: Client;
const url = (user: string, password: string, db: string): string => {
  const u = new URL(pg.adminUrl);
  u.username = user;
  u.password = password;
  u.pathname = `/${db}`;
  return u.toString();
};
const canConnect = async (connectionString: string): Promise<string> => {
  const c = new Client({ connectionString });
  try {
    await c.connect();
    await c.query('SELECT 1');
    return 'ok';
  } catch (e) {
    return (e as { code?: string }).code ?? 'error';
  } finally {
    await c.end().catch(() => undefined);
  }
};
const present = async (): Promise<{ roles: string[]; dbs: string[] }> => ({
  roles: (await admin.query<{ r: string }>(`SELECT rolname AS r FROM pg_roles WHERE rolname LIKE 'v2\\_%' ORDER BY 1`)).rows.map((x) => x.r),
  dbs: (await admin.query<{ d: string }>(`SELECT datname AS d FROM pg_database WHERE datname LIKE 'v2\\_%' ORDER BY 1`)).rows.map((x) => x.d),
});

beforeAll(async () => {
  await requireDocker();
  pg = await startPostgres();
  admin = new Client({ connectionString: pg.adminUrl });
  await admin.connect();
});
afterAll(async () => {
  await admin.end();
  await removeTestContainers();
});

it('init twice → each role reaches its own database only; teardown twice → gone; init again → back', async () => {
  const pw = (svc: string): string => `pw${svc}0123456789`;
  for (let round = 0; round < 2; round += 1) {
    for (const svc of SERVICES) expect(await psql(pg.adminUrl, init(svc, pw(svc)))).toEqual({ code: 0, out: '' });
  }
  const names = SERVICES.map((s) => `v2_${s}`).sort();
  expect(await present()).toEqual({ roles: names, dbs: names });
  expect(await canConnect(url('v2_mail', pw('mail'), 'v2_mail'))).toBe('ok');
  expect(await canConnect(url('v2_mail', pw('mail'), 'v2_auth'))).toBe('42501');          // insufficient_privilege: CONNECT revoked from PUBLIC
  expect(await canConnect(url('v2_mail', 'wrong-password', 'v2_mail'))).toBe('28P01');
  const owner = await admin.query<{ o: string }>(`SELECT pg_get_userbyid(datdba) AS o FROM pg_database WHERE datname = 'v2_agent'`);
  expect(owner.rows).toEqual([{ o: 'v2_agent' }]);
  for (let round = 0; round < 2; round += 1) {
    for (const svc of SERVICES) expect(await psql(pg.adminUrl, teardown(svc))).toMatchObject({ code: 0 });
  }
  expect(await present()).toEqual({ roles: [], dbs: [] });
  for (const svc of SERVICES) expect((await psql(pg.adminUrl, init(svc, pw(svc)))).code).toBe(0);
  expect(await present()).toEqual({ roles: names, dbs: names });
});

it('teardown refuses a database that still holds tables (it never deletes runtime data) and drops it once they are gone', async () => {
  const pw = 'pwmail0123456789';
  expect((await psql(pg.adminUrl, init('mail', pw))).code).toBe(0);
  const svc = new Client({ connectionString: url('v2_mail', pw, 'v2_mail') });
  await svc.connect();
  await svc.query('CREATE TABLE "greetings" ("id" TEXT PRIMARY KEY)');
  await svc.query('CREATE TABLE "_prisma_migrations" ("id" TEXT PRIMARY KEY)');   // what jeeta-migrate-down --all leaves
  const refused = await psql(pg.adminUrl, teardown('mail'));
  expect([refused.code, refused.out]).toEqual([3, expect.stringContaining('teardown refused: database v2_mail still holds tables') as unknown]);
  expect(await present()).toEqual(expect.objectContaining({ roles: expect.arrayContaining(['v2_mail']) as unknown, dbs: expect.arrayContaining(['v2_mail']) as unknown }));
  await svc.query('DROP TABLE "greetings"');
  await svc.end();
  expect(await psql(pg.adminUrl, teardown('mail'))).toMatchObject({ code: 0 });
  const after = await present();
  expect([after.roles.includes('v2_mail'), after.dbs.includes('v2_mail')]).toEqual([false, false]);
});
```

Run: `pnpm --filter @jeeta/libs-contract-tests test:contract test/postgres-bootstrap.contract.spec.ts`

Expected: FAIL: `ENOENT: no such file or directory, open '…/v2/deploy/postgres/init/010-auth.sql'`.

- [ ] **Step 2: Write the fourteen files**

Each init file follows one pattern; all seven are shown because each is applied as written:

`v2/deploy/postgres/init/010-auth.sql`:

```sql
-- Bootstrap of service "auth": its database and role (contracts §9.2, §11 b.7).
-- Run as the cluster superuser with psql (it uses \gexec), after `\set v2_auth_password <password>`.
-- Idempotent: safe to run again. Reverted exactly by ../teardown/010-auth.sql.
SELECT format('CREATE ROLE v2_auth LOGIN PASSWORD %L', :'v2_auth_password')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'v2_auth') \gexec

SELECT 'CREATE DATABASE v2_auth OWNER v2_auth'
WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'v2_auth') \gexec

REVOKE CONNECT ON DATABASE v2_auth FROM PUBLIC;
GRANT CONNECT ON DATABASE v2_auth TO v2_auth;
```

`v2/deploy/postgres/init/010-mail.sql`:

```sql
-- Bootstrap of service "mail": its database and role (contracts §9.2, §11 b.7).
-- Run as the cluster superuser with psql (it uses \gexec), after `\set v2_mail_password <password>`.
-- Idempotent: safe to run again. Reverted exactly by ../teardown/010-mail.sql.
SELECT format('CREATE ROLE v2_mail LOGIN PASSWORD %L', :'v2_mail_password')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'v2_mail') \gexec

SELECT 'CREATE DATABASE v2_mail OWNER v2_mail'
WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'v2_mail') \gexec

REVOKE CONNECT ON DATABASE v2_mail FROM PUBLIC;
GRANT CONNECT ON DATABASE v2_mail TO v2_mail;
```

`v2/deploy/postgres/init/010-conversation.sql`:

```sql
-- Bootstrap of service "conversation": its database and role (contracts §9.2, §11 b.7).
-- Run as the cluster superuser with psql (it uses \gexec), after `\set v2_conversation_password <password>`.
-- Idempotent: safe to run again. Reverted exactly by ../teardown/010-conversation.sql.
SELECT format('CREATE ROLE v2_conversation LOGIN PASSWORD %L', :'v2_conversation_password')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'v2_conversation') \gexec

SELECT 'CREATE DATABASE v2_conversation OWNER v2_conversation'
WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'v2_conversation') \gexec

REVOKE CONNECT ON DATABASE v2_conversation FROM PUBLIC;
GRANT CONNECT ON DATABASE v2_conversation TO v2_conversation;
```

`v2/deploy/postgres/init/010-agent.sql`:

```sql
-- Bootstrap of service "agent": its database and role (contracts §9.2, §11 b.7).
-- Run as the cluster superuser with psql (it uses \gexec), after `\set v2_agent_password <password>`.
-- Idempotent: safe to run again. Reverted exactly by ../teardown/010-agent.sql.
SELECT format('CREATE ROLE v2_agent LOGIN PASSWORD %L', :'v2_agent_password')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'v2_agent') \gexec

SELECT 'CREATE DATABASE v2_agent OWNER v2_agent'
WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'v2_agent') \gexec

REVOKE CONNECT ON DATABASE v2_agent FROM PUBLIC;
GRANT CONNECT ON DATABASE v2_agent TO v2_agent;
```

`v2/deploy/postgres/init/010-phone.sql`:

```sql
-- Bootstrap of service "phone": its database and role (contracts §9.2, §11 b.7).
-- Run as the cluster superuser with psql (it uses \gexec), after `\set v2_phone_password <password>`.
-- Idempotent: safe to run again. Reverted exactly by ../teardown/010-phone.sql.
SELECT format('CREATE ROLE v2_phone LOGIN PASSWORD %L', :'v2_phone_password')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'v2_phone') \gexec

SELECT 'CREATE DATABASE v2_phone OWNER v2_phone'
WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'v2_phone') \gexec

REVOKE CONNECT ON DATABASE v2_phone FROM PUBLIC;
GRANT CONNECT ON DATABASE v2_phone TO v2_phone;
```

`v2/deploy/postgres/init/010-monitor.sql`:

```sql
-- Bootstrap of service "monitor": its database and role (contracts §9.2, §11 b.7).
-- Run as the cluster superuser with psql (it uses \gexec), after `\set v2_monitor_password <password>`.
-- Idempotent: safe to run again. Reverted exactly by ../teardown/010-monitor.sql.
SELECT format('CREATE ROLE v2_monitor LOGIN PASSWORD %L', :'v2_monitor_password')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'v2_monitor') \gexec

SELECT 'CREATE DATABASE v2_monitor OWNER v2_monitor'
WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'v2_monitor') \gexec

REVOKE CONNECT ON DATABASE v2_monitor FROM PUBLIC;
GRANT CONNECT ON DATABASE v2_monitor TO v2_monitor;
```

`v2/deploy/postgres/init/010-hello.sql`:

```sql
-- Bootstrap of service "hello" (the plan-01b service template; never on the production machine): its database and role (contracts §9.2, §11 b.7).
-- Run as the cluster superuser with psql (it uses \gexec), after `\set v2_hello_password <password>`.
-- Idempotent: safe to run again. Reverted exactly by ../teardown/010-hello.sql.
SELECT format('CREATE ROLE v2_hello LOGIN PASSWORD %L', :'v2_hello_password')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'v2_hello') \gexec

SELECT 'CREATE DATABASE v2_hello OWNER v2_hello'
WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'v2_hello') \gexec

REVOKE CONNECT ON DATABASE v2_hello FROM PUBLIC;
GRANT CONNECT ON DATABASE v2_hello TO v2_hello;
```

`v2/deploy/postgres/teardown/010-auth.sql`:

```sql
-- Reverts ../init/010-auth.sql exactly: removes only what init added — an EMPTY database and its role. Idempotent.
-- Never deletes operator or runtime data: while v2_auth holds a relation other than _prisma_migrations it refuses
-- (psql exits 3, nothing is dropped); revert the service's migrations first (jeeta-migrate-down --all).
-- Run as the cluster superuser with psql -v ON_ERROR_STOP=1 (it uses \gset, \if and \connect).
SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'v2_auth') AS v2_db_exists \gset
\if :v2_db_exists
\connect v2_auth
SELECT count(*) = 0 AS v2_db_empty FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE c.relkind IN ('r', 'p', 'v', 'm', 'S', 'f') AND n.nspname NOT IN ('pg_catalog', 'information_schema')
  AND n.nspname NOT LIKE 'pg\_toast%' AND c.relname <> '_prisma_migrations' \gset
\connect postgres
\if :v2_db_empty
DROP DATABASE IF EXISTS v2_auth WITH (FORCE);
\else
DO $$ BEGIN RAISE EXCEPTION 'teardown refused: database v2_auth still holds tables; revert its migrations first (jeeta-migrate-down --all)'; END $$;
\endif
\endif
DROP ROLE IF EXISTS v2_auth;
```

`v2/deploy/postgres/teardown/010-mail.sql`:

```sql
-- Reverts ../init/010-mail.sql exactly: removes only what init added — an EMPTY database and its role. Idempotent.
-- Never deletes operator or runtime data: while v2_mail holds a relation other than _prisma_migrations it refuses
-- (psql exits 3, nothing is dropped); revert the service's migrations first (jeeta-migrate-down --all).
-- Run as the cluster superuser with psql -v ON_ERROR_STOP=1 (it uses \gset, \if and \connect).
SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'v2_mail') AS v2_db_exists \gset
\if :v2_db_exists
\connect v2_mail
SELECT count(*) = 0 AS v2_db_empty FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE c.relkind IN ('r', 'p', 'v', 'm', 'S', 'f') AND n.nspname NOT IN ('pg_catalog', 'information_schema')
  AND n.nspname NOT LIKE 'pg\_toast%' AND c.relname <> '_prisma_migrations' \gset
\connect postgres
\if :v2_db_empty
DROP DATABASE IF EXISTS v2_mail WITH (FORCE);
\else
DO $$ BEGIN RAISE EXCEPTION 'teardown refused: database v2_mail still holds tables; revert its migrations first (jeeta-migrate-down --all)'; END $$;
\endif
\endif
DROP ROLE IF EXISTS v2_mail;
```

`v2/deploy/postgres/teardown/010-conversation.sql`:

```sql
-- Reverts ../init/010-conversation.sql exactly: removes only what init added — an EMPTY database and its role. Idempotent.
-- Never deletes operator or runtime data: while v2_conversation holds a relation other than _prisma_migrations it refuses
-- (psql exits 3, nothing is dropped); revert the service's migrations first (jeeta-migrate-down --all).
-- Run as the cluster superuser with psql -v ON_ERROR_STOP=1 (it uses \gset, \if and \connect).
SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'v2_conversation') AS v2_db_exists \gset
\if :v2_db_exists
\connect v2_conversation
SELECT count(*) = 0 AS v2_db_empty FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE c.relkind IN ('r', 'p', 'v', 'm', 'S', 'f') AND n.nspname NOT IN ('pg_catalog', 'information_schema')
  AND n.nspname NOT LIKE 'pg\_toast%' AND c.relname <> '_prisma_migrations' \gset
\connect postgres
\if :v2_db_empty
DROP DATABASE IF EXISTS v2_conversation WITH (FORCE);
\else
DO $$ BEGIN RAISE EXCEPTION 'teardown refused: database v2_conversation still holds tables; revert its migrations first (jeeta-migrate-down --all)'; END $$;
\endif
\endif
DROP ROLE IF EXISTS v2_conversation;
```

`v2/deploy/postgres/teardown/010-agent.sql`:

```sql
-- Reverts ../init/010-agent.sql exactly: removes only what init added — an EMPTY database and its role. Idempotent.
-- Never deletes operator or runtime data: while v2_agent holds a relation other than _prisma_migrations it refuses
-- (psql exits 3, nothing is dropped); revert the service's migrations first (jeeta-migrate-down --all).
-- Run as the cluster superuser with psql -v ON_ERROR_STOP=1 (it uses \gset, \if and \connect).
SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'v2_agent') AS v2_db_exists \gset
\if :v2_db_exists
\connect v2_agent
SELECT count(*) = 0 AS v2_db_empty FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE c.relkind IN ('r', 'p', 'v', 'm', 'S', 'f') AND n.nspname NOT IN ('pg_catalog', 'information_schema')
  AND n.nspname NOT LIKE 'pg\_toast%' AND c.relname <> '_prisma_migrations' \gset
\connect postgres
\if :v2_db_empty
DROP DATABASE IF EXISTS v2_agent WITH (FORCE);
\else
DO $$ BEGIN RAISE EXCEPTION 'teardown refused: database v2_agent still holds tables; revert its migrations first (jeeta-migrate-down --all)'; END $$;
\endif
\endif
DROP ROLE IF EXISTS v2_agent;
```

`v2/deploy/postgres/teardown/010-phone.sql`:

```sql
-- Reverts ../init/010-phone.sql exactly: removes only what init added — an EMPTY database and its role. Idempotent.
-- Never deletes operator or runtime data: while v2_phone holds a relation other than _prisma_migrations it refuses
-- (psql exits 3, nothing is dropped); revert the service's migrations first (jeeta-migrate-down --all).
-- Run as the cluster superuser with psql -v ON_ERROR_STOP=1 (it uses \gset, \if and \connect).
SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'v2_phone') AS v2_db_exists \gset
\if :v2_db_exists
\connect v2_phone
SELECT count(*) = 0 AS v2_db_empty FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE c.relkind IN ('r', 'p', 'v', 'm', 'S', 'f') AND n.nspname NOT IN ('pg_catalog', 'information_schema')
  AND n.nspname NOT LIKE 'pg\_toast%' AND c.relname <> '_prisma_migrations' \gset
\connect postgres
\if :v2_db_empty
DROP DATABASE IF EXISTS v2_phone WITH (FORCE);
\else
DO $$ BEGIN RAISE EXCEPTION 'teardown refused: database v2_phone still holds tables; revert its migrations first (jeeta-migrate-down --all)'; END $$;
\endif
\endif
DROP ROLE IF EXISTS v2_phone;
```

`v2/deploy/postgres/teardown/010-monitor.sql`:

```sql
-- Reverts ../init/010-monitor.sql exactly: removes only what init added — an EMPTY database and its role. Idempotent.
-- Never deletes operator or runtime data: while v2_monitor holds a relation other than _prisma_migrations it refuses
-- (psql exits 3, nothing is dropped); revert the service's migrations first (jeeta-migrate-down --all).
-- Run as the cluster superuser with psql -v ON_ERROR_STOP=1 (it uses \gset, \if and \connect).
SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'v2_monitor') AS v2_db_exists \gset
\if :v2_db_exists
\connect v2_monitor
SELECT count(*) = 0 AS v2_db_empty FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE c.relkind IN ('r', 'p', 'v', 'm', 'S', 'f') AND n.nspname NOT IN ('pg_catalog', 'information_schema')
  AND n.nspname NOT LIKE 'pg\_toast%' AND c.relname <> '_prisma_migrations' \gset
\connect postgres
\if :v2_db_empty
DROP DATABASE IF EXISTS v2_monitor WITH (FORCE);
\else
DO $$ BEGIN RAISE EXCEPTION 'teardown refused: database v2_monitor still holds tables; revert its migrations first (jeeta-migrate-down --all)'; END $$;
\endif
\endif
DROP ROLE IF EXISTS v2_monitor;
```

`v2/deploy/postgres/teardown/010-hello.sql`:

```sql
-- Reverts ../init/010-hello.sql exactly: removes only what init added — an EMPTY database and its role. Idempotent.
-- Never deletes operator or runtime data: while v2_hello holds a relation other than _prisma_migrations it refuses
-- (psql exits 3, nothing is dropped); revert the service's migrations first (jeeta-migrate-down --all).
-- Run as the cluster superuser with psql -v ON_ERROR_STOP=1 (it uses \gset, \if and \connect).
SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'v2_hello') AS v2_db_exists \gset
\if :v2_db_exists
\connect v2_hello
SELECT count(*) = 0 AS v2_db_empty FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE c.relkind IN ('r', 'p', 'v', 'm', 'S', 'f') AND n.nspname NOT IN ('pg_catalog', 'information_schema')
  AND n.nspname NOT LIKE 'pg\_toast%' AND c.relname <> '_prisma_migrations' \gset
\connect postgres
\if :v2_db_empty
DROP DATABASE IF EXISTS v2_hello WITH (FORCE);
\else
DO $$ BEGIN RAISE EXCEPTION 'teardown refused: database v2_hello still holds tables; revert its migrations first (jeeta-migrate-down --all)'; END $$;
\endif
\endif
DROP ROLE IF EXISTS v2_hello;
```

Run: `pnpm --filter @jeeta/libs-contract-tests test:contract test/postgres-bootstrap.contract.spec.ts`

Expected: `Tests: 2 passed, 2 total` (about 30 s): init twice (idempotent), each role logs in to its own database and is refused another one (`42501`) and a wrong password (`28P01`), each database owned by its role; teardown twice (idempotent) → no `v2_*` role or database left; init again → all back; a teardown of `v2_mail` while it holds a table exits 3 with `teardown refused: database v2_mail still holds tables` and leaves database and role in place, and succeeds once only `_prisma_migrations` is left. psql runs in a labelled throw-away container of the same image.

- [ ] **Step 3: Commit**

```bash
cd ..
git add v2/deploy/postgres v2/tests/libs-contract/test/postgres-bootstrap.contract.spec.ts
git commit -m "feat(v2-deploy): reversible database and role bootstrap per service"
cd v2
```

---

Continue with Task 13 in part 3 (`2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra-part-3.md`).
