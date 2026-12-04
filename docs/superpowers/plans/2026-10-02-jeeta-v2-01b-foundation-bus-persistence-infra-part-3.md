# Jeeta v2 Foundation (01b): bus, persistence, platform, infrastructure and the service template Implementation Plan (part 3 of 3)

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

### Task 13: `v2/deploy/nats` — key generation, nats.conf rendering, the generated `permissions.json`, the one-shot provisioning job and its image

Contracts §5 intro, §5.1, §5.7, §9.3 row "NATS config / provisioning", §9.5 row `nats-provision`, D21, D22: the server configuration is rendered from the topology (`render-config.ts`), never edited by hand; the permission lists are a generated artefact (`permissions.json`) reviewed in every change that touches §5 — a unit test fails when the committed file differs from `buildNatsUsers(rpcRoutes())`; the one-shot `nats-provision` job (`provision.ts`, image `jeeta-v2-nats-provision`, uid 10200) creates the topology as the provisioner, whose seed reaches no service. `keygen.ts` (new, the operator's and the development stack's tool) creates one 0400 user seed per NATS user, keeps existing seeds, and writes the public keys `render-config` reads — seeds never reach the renderer. The package `@jeeta/nats-deploy` is a private workspace package (Contract addition B8). Its image build excludes the development stack's state and env files from the context (`.dockerignore`), so no secret ever enters a build.

**Files:**
- Create: `v2/deploy/nats/{package.json,tsconfig.json,tsconfig.build.json,jest.config.cjs,permissions.ts,render-config.ts,keygen.ts,provision.ts,Dockerfile}`, generated `v2/deploy/nats/permissions.json`
- Test: `v2/deploy/nats/test/render-config.spec.ts`
- Modify: `v2/pnpm-workspace.yaml`, `v2/tools/check-catalog.cjs`, `v2/tsconfig.json`, `v2/tsconfig.build.json`, `v2/.dockerignore`

**Interfaces:**
- Consumes: Task 1 — `generateNkeyPair`, `nkeyPublicKey`, `renderNatsConfig`, `provisionNats`; Task 11 — `readSecretFileBytes`; plan 01a — `buildNatsUsers`, `rpcRoutes`, `NATS_USER_NAMES`.
- Produces: `node deploy/nats/dist/keygen.js --dir <dir>` → `<dir>/<user>.nk` (0400, kept when present) and `<dir>/public-keys.json`.
- Produces: `node deploy/nats/dist/render-config.js --keys <public-keys.json> --out <nats.conf>`; `--permissions <file>` writes, `--check-permissions <file>` exits 1 when stale.
- Produces: `node dist/provision.js` (env `NATS_URL`, `NATS_NKEY_SEED_FILE`) — the `nats-provision` image `CMD`; exit 0 = topology in place.
- Produces: Exported for tests: `keygen(dir)`, `renderFromKeys(keys)`, `permissionsJson()`.

- [ ] **Step 1: Register the package and write the failing test**

In `v2/pnpm-workspace.yaml`, replace

```yaml
  - tests/*
```

with

```yaml
  - tests/*
  - deploy/nats
```

In `v2/tools/check-catalog.cjs`, replace

```js
const dirs = ['.', ...['libs', 'services', 'tools', 'tests'].flatMap((d) =>
```

with

```js
const dirs = ['.', 'deploy/nats', ...['libs', 'services', 'tools', 'tests'].flatMap((d) =>
```

In `v2/tsconfig.json`, replace

```json
    { "path": "libs/persistence-pg" }
  ]
```

with

```json
    { "path": "libs/persistence-pg" },
    { "path": "deploy/nats" }
  ]
```

In `v2/tsconfig.build.json`, replace

```json
    { "path": "libs/persistence-pg/tsconfig.build.json" }
  ]
```

with

```json
    { "path": "libs/persistence-pg/tsconfig.build.json" },
    { "path": "deploy/nats/tsconfig.build.json" }
  ]
```

`v2/deploy/nats/package.json`:

```json
{
  "name": "@jeeta/nats-deploy",
  "version": "0.0.0",
  "private": true,
  "files": [
    "dist",
    "permissions.json"
  ],
  "scripts": {
    "test": "jest --config jest.config.cjs",
    "permissions": "node dist/render-config.js --permissions permissions.json"
  },
  "dependencies": {
    "@jeeta/bus-nats": "workspace:*",
    "@jeeta/contracts": "workspace:*",
    "@jeeta/platform": "workspace:*"
  }
}
```

`v2/deploy/nats/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/nats-deploy.tsbuildinfo",
    "types": ["node", "jest"]
  },
  "include": ["*.ts", "test/**/*.ts"],
  "references": [
    { "path": "../../libs/contracts/tsconfig.build.json" },
    { "path": "../../libs/bus-nats/tsconfig.build.json" },
    { "path": "../../libs/platform/tsconfig.build.json" }
  ]
}
```

`v2/deploy/nats/tsconfig.build.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "rootDir": ".",
    "outDir": "dist",
    "tsBuildInfoFile": "dist/.tsbuildinfo",
    "types": ["node"]
  },
  "include": ["*.ts"],
  "references": [
    { "path": "../../libs/contracts/tsconfig.build.json" },
    { "path": "../../libs/bus-nats/tsconfig.build.json" },
    { "path": "../../libs/platform/tsconfig.build.json" }
  ]
}
```

`v2/deploy/nats/jest.config.cjs`:

```js
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'nats-deploy',
  rootDir: __dirname,
  testMatch: ['<rootDir>/test/**/*.spec.ts'],
};
```

`v2/deploy/nats/test/render-config.spec.ts`:

```ts
import { mkdtempSync, readFileSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { NATS_USER_NAMES } from '@jeeta/contracts';
import { keygen } from '../keygen';
import { permissionsJson } from '../permissions';
import { renderFromKeys } from '../render-config';

describe('deploy/nats (contracts §5.1, §5.7)', () => {
  it('permissions.json is the generated artefact of the registries (regenerate and review on any §5 change)', () => {
    expect(readFileSync(path.join(__dirname, '..', 'permissions.json'), 'utf8')).toBe(permissionsJson());
  });

  it('keygen writes one 0400 seed per user, keeps existing seeds, and render-config renders every user from the public keys', () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'jeeta-nkeys-'));
    const first = keygen(dir);
    expect(first.created).toEqual([...NATS_USER_NAMES]);
    for (const u of NATS_USER_NAMES) expect(statSync(path.join(dir, `${u}.nk`)).mode & 0o777).toBe(0o400);
    const again = keygen(dir);
    expect(again.created).toEqual([]);
    expect(again.publicKeys).toEqual(first.publicKeys);
    const conf = renderFromKeys(first.publicKeys);
    for (const key of Object.values(first.publicKeys)) expect(conf).toContain(`{ nkey: ${key}, permissions: {`);
    expect(conf).not.toMatch(/SU[A-Z2-7]{50,}/);                    // no seed ever reaches the config
    const { provisioner: _dropped, ...rest } = first.publicKeys;
    expect(_dropped).toMatch(/^U/);
    expect(() => renderFromKeys(rest)).toThrow('no key for provisioner');
  });
});
```

Run: `pnpm install && pnpm --filter @jeeta/nats-deploy test`

Expected: FAIL: `Cannot find module '../keygen' from 'test/render-config.spec.ts'`.

- [ ] **Step 2: Implement the tools and generate `permissions.json`**

`v2/deploy/nats/permissions.ts`:

```ts
// The generated permission lists (contracts §5.7): buildNatsUsers(rpcRoutes()), written as permissions.json and
// reviewed in every change that touches §5. Deterministic: the same registries give the same bytes.
import { buildNatsUsers, rpcRoutes } from '@jeeta/contracts';

export function permissionsJson(): string {
  return `${JSON.stringify(buildNatsUsers(rpcRoutes()), null, 2)}\n`;
}
```

`v2/deploy/nats/render-config.ts`:

```ts
#!/usr/bin/env node
// Renders deploy/nats/nats.conf from the topology (contracts §5.1, §5.7; D21, D22) and writes or checks the generated
// permissions.json. The renderer needs public keys only; seeds never reach it.
//   node dist/render-config.js --keys <public-keys.json> --out <nats.conf>
//   node dist/render-config.js --permissions permissions.json        (write)
//   node dist/render-config.js --check-permissions permissions.json  (exit 1 when stale)
import { readFileSync, writeFileSync } from 'node:fs';
import { parseArgs } from 'node:util';
import { NATS_USER_NAMES, type NatsUserName } from '@jeeta/contracts';
import { renderNatsConfig } from '@jeeta/bus-nats';
import { permissionsJson } from './permissions';

/** public-keys.json: { "<user>": "U<55 base32 characters>" } for every NATS_USER_NAMES entry. */
export function renderFromKeys(keys: Readonly<Record<string, unknown>>): string {
  const principals = NATS_USER_NAMES.map((principal: NatsUserName) => {
    const publicNkey = keys[principal];
    if (typeof publicNkey !== 'string') throw new Error(`public-keys.json: no key for ${principal}`);
    return { principal, publicNkey };
  });
  return renderNatsConfig({ serverName: 'jeeta-v2', principals, jetstream: { maxMemoryStore: '64MB', maxFileStore: '5GB' } });
}

function main(): void {
  const { values } = parseArgs({
    options: { keys: { type: 'string' }, out: { type: 'string' }, permissions: { type: 'string' }, 'check-permissions': { type: 'string' } },
    strict: true,
  });
  if (values.permissions !== undefined) {
    writeFileSync(values.permissions, permissionsJson());
    console.log(`wrote ${values.permissions}`);
    return;
  }
  const check = values['check-permissions'];
  if (check !== undefined) {
    if (readFileSync(check, 'utf8') !== permissionsJson()) {
      console.error(`${check} is stale: run pnpm --filter @jeeta/nats-deploy run permissions and review the diff`);
      process.exitCode = 1;
      return;
    }
    console.log(`${check} matches the registries`);
    return;
  }
  if (values.keys === undefined || values.out === undefined) throw new Error('usage: --keys <public-keys.json> --out <nats.conf>');
  writeFileSync(values.out, renderFromKeys(JSON.parse(readFileSync(values.keys, 'utf8')) as Record<string, unknown>), { mode: 0o644 });
  console.log(`wrote ${values.out}`);
}

if (require.main === module) {
  try { main(); } catch (e) { console.error(`render-config FAILED: ${e instanceof Error ? e.message : 'unknown error'}`); process.exitCode = 1; }
}
```

`v2/deploy/nats/keygen.ts`:

```ts
#!/usr/bin/env node
// Creates one user nkey seed per NATS user (contracts §5.1: services, breakglass, provisioner) in <dir>, mode 0400,
// keeping any seed already there, and writes <dir>/public-keys.json for render-config. Run by the operator (root)
// on the host, and by deploy/dev/stack.sh for a development stack.
//   node dist/keygen.js --dir <secrets dir>
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { parseArgs } from 'node:util';
import { NATS_USER_NAMES } from '@jeeta/contracts';
import { generateNkeyPair, nkeyPublicKey } from '@jeeta/bus-nats';

export function keygen(dir: string): { created: string[]; publicKeys: Record<string, string> } {
  const created: string[] = [];
  const publicKeys: Record<string, string> = {};
  for (const user of NATS_USER_NAMES) {
    const file = path.join(dir, `${user}.nk`);
    if (!existsSync(file)) {
      writeFileSync(file, generateNkeyPair().seed, { mode: 0o400, flag: 'wx' });
      created.push(user);
    }
    publicKeys[user] = nkeyPublicKey(new Uint8Array(readFileSync(file)));
  }
  writeFileSync(path.join(dir, 'public-keys.json'), `${JSON.stringify(publicKeys, null, 2)}\n`, { mode: 0o644 });
  return { created, publicKeys };
}

if (require.main === module) {
  try {
    const { values } = parseArgs({ options: { dir: { type: 'string' } }, strict: true });
    if (values.dir === undefined) throw new Error('usage: --dir <secrets dir>');
    const { created } = keygen(values.dir);
    console.log(`nkeys ready in ${values.dir} (created: ${created.length === 0 ? 'none' : created.join(', ')})`);
  } catch (e) {
    console.error(`keygen FAILED: ${e instanceof Error ? e.message : 'unknown error'}`);
    process.exitCode = 1;
  }
}
```

`v2/deploy/nats/provision.ts`:

```ts
#!/usr/bin/env node
// The one-shot nats-provision job (contracts §5, D21): connects as the provisioner (NATS_NKEY_SEED_FILE, a 0400
// file) and creates or updates every stream, consumer and KV bucket, idempotently. Exit 0 = topology in place;
// update.sh writes nats-provision.json from the exit status (§9.4).
import { readSecretFileBytes } from '@jeeta/platform';
import { provisionNats } from '@jeeta/bus-nats';

const line = (level: string, msg: string, fields: Record<string, unknown> = {}): void => {
  process.stdout.write(`${JSON.stringify({ ts: new Date().toISOString(), level, service: 'nats-provision', msg, ...fields })}\n`);
};

async function main(): Promise<void> {
  const servers = process.env['NATS_URL'];
  const seedFile = process.env['NATS_NKEY_SEED_FILE'];
  if (servers === undefined || !servers.startsWith('nats://') || seedFile === undefined) throw new Error('NATS_URL and NATS_NKEY_SEED_FILE are required');
  await provisionNats({
    servers, nkeySeed: readSecretFileBytes(seedFile),
    logger: { debug: () => undefined, info: (m, f) => line('info', m, f), warn: (m, f) => line('warn', m, f), error: (m, f) => line('error', m, f) },
  });
  line('info', 'topology provisioned');
}

main().catch((e: unknown) => {
  line('error', 'provisioning failed', { error: e instanceof Error ? e.message : 'unknown error' });
  process.exitCode = 1;
});
```

Run: `pnpm build && node deploy/nats/dist/render-config.js --permissions deploy/nats/permissions.json && node deploy/nats/dist/render-config.js --check-permissions deploy/nats/permissions.json && pnpm --filter @jeeta/nats-deploy test`

Expected: `wrote deploy/nats/permissions.json`, `deploy/nats/permissions.json matches the registries`, `Tests: 2 passed, 2 total`. Review the generated file before committing: it is the exact allow-list of every user (its first entry is `auth` with `$JS.API.DIRECT.GET.KV_v2-control.>`, `$KV.v2-auth-jwks.jwks`, `$KV.v2-control.metaRiskAccepted`, `v2.auth.evt.>`, `v2.sys.hb.auth`, `v2.sys.hop.auth`).

- [ ] **Step 3: Build the provisioning image**

`v2/deploy/nats/Dockerfile`:

```dockerfile
# syntax=docker/dockerfile:1
# The one-shot nats-provision image (contracts §9.5, §9.6). Build from the v2 root:
#   docker build -f deploy/nats/Dockerfile -t jeeta-v2-nats-provision:<tag> .
ARG NODE_IMAGE=node:24.21.0-bookworm-slim@sha256:0e0ff40c39bc087845bfb27465a0df4ea419520094bc35842ff83dd8cbe6f9b6

FROM ${NODE_IMAGE} AS build
ENV COREPACK_ENABLE_DOWNLOAD_PROMPT=0 CHECKPOINT_DISABLE=1
WORKDIR /w
COPY . .
RUN --mount=type=secret,id=extra_ca,required=false \
    if [ -f /run/secrets/extra_ca ]; then export NODE_EXTRA_CA_CERTS=/run/secrets/extra_ca; fi \
 && corepack enable pnpm \
 && pnpm install --frozen-lockfile \
 && pnpm exec tsc -b deploy/nats/tsconfig.build.json \
 && pnpm --filter @jeeta/nats-deploy --prod deploy /out

FROM ${NODE_IMAGE} AS runtime
ENV NODE_ENV=production
WORKDIR /app
COPY --from=build --chown=node:node /out ./
USER node
CMD ["node", "dist/provision.js"]
```

In `v2/.dockerignore`, replace

```text
**/.env*
```

with

```text
**/.env*
# never in a build context: the development stack state holds secrets, env files hold configuration
deploy/dev/.state
deploy/env/*.env
```

Run: `docker build -f deploy/nats/Dockerfile -t jeeta-v2-dev/nats-provision:local .`

Expected: ends with `naming to docker.io/jeeta-v2-dev/nats-provision:local` (behind a TLS-inspecting proxy add `--secret id=extra_ca,src=$NODE_EXTRA_CA_CERTS`, contracts §11 e.1). Task 17 runs it in compose.

Run: `pnpm check:catalog && pnpm typecheck && pnpm lint && pnpm arch`

Expected: `catalog check OK (…)`; silent gates; `✔ no dependency violations found (…)`.

- [ ] **Step 4: Commit**

```bash
cd ..
git add v2/pnpm-workspace.yaml v2/pnpm-lock.yaml v2/tools/check-catalog.cjs v2/tsconfig.json v2/tsconfig.build.json v2/.dockerignore v2/deploy/nats
git commit -m "feat(v2-deploy): NATS key generation, rendered config, generated permissions and the provisioning job"
cd v2
```

---

### Task 14: The service template `services/hello` — package, schema, reversible migrations and the three migration gates

The template every service plan copies (spec §6.1 layout; contracts §9.2, §9.3, §11 b.4, b.6, b.10; spec §11.2 gates). Contracts close their registries (`SERVICE_NAMES`, `RPC`, `EVENTS`, `CONSUMERS`), so a template cannot register a name of its own; it **binds the registered `agent` identity** — consumer `agent--conversation` handling `conversation.contact-erased` and emitting `agent.erasure-completed`, the operator command `v2.agent.cmd.delete-knowledge-doc` (step-up `always`, `processed_commands`) and `v2.agent.cmd.dlq-redrive` — with its own database `v2_hello`, HTTP port 4199 and compose overlay, and never runs beside the real agent (Contract addition H1; plan 08 builds the agent from the same shape). Its tables: the shared tables of its role (outbox, consumed_events, processed_commands, audit_log — no jobs) and its own `greetings` (keyed `(tenantId, id)`, contracts §1.3) and `erasure_holds` (an operator hold that makes an erasure fail deterministically — the dead-letter demonstration of Task 16).

The migrations are reversible pairs (owner's rule): the baseline and a seed with a fixed key whose down deletes exactly that key, guarded by `to_regclass` so it is a no-op when the baseline is already gone (contracts §11 e.18). The three gates of spec §11.2 run in the template's contract lane — `jeeta-migration-roundtrip` (gates 1 and 2: both halves, the whole chain up → down ×2 → up with equal catalog snapshots), `prisma migrate diff --exit-code` (gate 3) — and so do the one-shot step's own scripts `migrate:up` / `migrate:down`. Plan 01c's `migration` CI lane runs gates 2 and 3 for every `services/*/prisma/migrations`; this test is the template's own copy of the same proof.

**Files:**
- Create: `v2/services/hello/{package.json,tsconfig.json,tsconfig.build.json,jest.config.cjs,jest.contract.config.cjs,prisma.config.ts}`
- Create: `v2/services/hello/prisma/schema.prisma`, `prisma/migrations/migration_lock.toml`, `prisma/migrations/20261002000000_baseline/{migration.sql,down.sql}`, `prisma/migrations/20261002000100_seed_greeting/{migration.sql,down.sql}`
- Test: `v2/services/hello/test/migrations.contract.spec.ts`
- Modify: `v2/tsconfig.json`

**Interfaces:**
- Consumes: Task 7 — the bins `jeeta-migration-roundtrip`, `jeeta-migrate-down` (`@jeeta/persistence-pg`); plan 01a — `startPostgres`, `requireDocker`, `removeTestContainers`.
- Produces: `@jeeta/hello` (private): scripts `start`, `test`, `test:contract`, `prisma:generate`, `migrate:up` (`prisma migrate deploy --config prisma.config.ts`), `migrate:down` (`jeeta-migrate-down --migrations prisma/migrations --url-env DATABASE_URL`) — exactly the §3.4 forms every service uses.
- Produces: Tables `greetings (tenantId, id, conversationId, text, archivedAt, createdAt; PK (tenantId, id))`, `erasure_holds (tenantId, erasureId, createdAt; PK (tenantId, erasureId))`; the seed greeting `01900000-0000-7000-8000-00000000a001` (text `merhaba`).

- [ ] **Step 1: Write the failing gate test (with the package scaffold and the schema)**

`v2/services/hello/package.json` (Task 17 adds `test:smoke`):

```json
{
  "name": "@jeeta/hello",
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
    "@jeeta/kernel": "workspace:*",
    "@jeeta/persistence": "workspace:*",
    "@jeeta/persistence-pg": "workspace:*",
    "@jeeta/platform": "workspace:*",
    "@nestjs/common": "catalog:",
    "@nestjs/core": "catalog:",
    "@nestjs/platform-express": "catalog:",
    "@prisma/adapter-pg": "catalog:",
    "@prisma/client": "catalog:",
    "pg": "catalog:",
    "reflect-metadata": "catalog:",
    "rxjs": "catalog:",
    "zod": "catalog:"
  },
  "devDependencies": {
    "@jeeta/test-kit": "workspace:*",
    "@nestjs/testing": "catalog:",
    "@types/pg": "catalog:",
    "prisma": "catalog:"
  }
}
```

`v2/services/hello/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/hello.tsbuildinfo",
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
    { "path": "../../libs/test-kit/tsconfig.build.json" }
  ]
}
```

`v2/services/hello/tsconfig.build.json`:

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
    { "path": "../../libs/platform/tsconfig.build.json" }
  ]
}
```

`v2/services/hello/jest.config.cjs`:

```js
/** Unit layer (domain + application + in-memory adapters): no infrastructure. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'hello:unit',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts', '<rootDir>/test/**/*.memory.spec.ts'],
};
```

`v2/services/hello/jest.contract.config.cjs`:

```js
/** Contract / end-to-end layer: real PostgreSQL and NATS in Docker and the BUILT service (`pnpm build` first).
 *  Fails (never skips) when they are missing (spec §13.1). */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'hello:contract',
  rootDir: __dirname,
  testMatch: ['<rootDir>/test/**/*.contract.spec.ts'],
  testTimeout: 240_000,
};
```

`v2/services/hello/prisma.config.ts`:

```ts
// The service's Prisma CLI config (contracts §9.2): DATABASE_URL, or the trimmed content of the file named by
// DATABASE_URL_FILE; SHADOW_DATABASE_URL for authoring commands only (contracts §11 e.9–e.11).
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

`v2/services/hello/prisma/schema.prisma`:

```prisma
// Service template `hello` (plan 01b). Generator and datasource: contracts §9.2. The shared tables are the §3.4.1
// models of its role (publishes, consumes, serves commands; no jobs); its own tables are greetings and erasure_holds.
generator client {
  provider               = "prisma-client"
  output                 = "../src/adapters/outbound/persistence/generated"
  moduleFormat           = "cjs"
  runtime                = "nodejs"
  generatedFileExtension = "ts"
  importFileExtension    = ""
}

datasource db {
  provider = "postgresql"
}

/// Every key of a tenant-owned table starts with tenantId (contracts §1.3).
model Greeting {
  tenantId       String
  id             String
  conversationId String
  text           String
  archivedAt     DateTime? @db.Timestamptz(3)
  createdAt      DateTime  @db.Timestamptz(3)

  @@id([tenantId, id])
  @@index([tenantId, conversationId])
  @@map("greetings")
}

/// An operator-placed hold that makes an erasure fail permanently (the template's dead-letter demonstration).
model ErasureHold {
  tenantId  String
  erasureId String
  createdAt DateTime @default(now()) @db.Timestamptz(3)

  @@id([tenantId, erasureId])
  @@map("erasure_holds")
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

`v2/services/hello/test/migrations.contract.spec.ts`:

```ts
// The three reversible-migration gates of spec §11.2 for this service, in the contract lane (contracts §3.4 CLIs,
// §11 c.10–c.12): (1) both halves in every directory and (2) the whole chain up → down ×2 → up with equal catalog
// snapshots — jeeta-migration-roundtrip; (3) schema ↔ migrations parity — prisma migrate diff --exit-code. Plus the
// package scripts migrate:up / migrate:down as the one-shot step runs them. Every service copies this file.
import { execFile } from 'node:child_process';
import path from 'node:path';
import { Client } from 'pg';
import { removeTestContainers, requireDocker, startPostgres, type PgContainer } from '@jeeta/test-kit';

const SERVICE_DIR = path.join(__dirname, '..');
const bin = (name: string): string => path.join(SERVICE_DIR, 'node_modules', '.bin', name);
const run = (file: string, args: string[], env: NodeJS.ProcessEnv): Promise<{ code: number; out: string }> =>
  new Promise((resolve) => {
    execFile(file, args, { cwd: SERVICE_DIR, env: { ...process.env, CHECKPOINT_DISABLE: '1', ...env }, encoding: 'utf8' }, (error, stdout, stderr) => {
      resolve({ code: error === null ? 0 : typeof error.code === 'number' ? error.code : 1, out: `${stdout}${stderr}` });
    });
  });

let pg: PgContainer;
let admin: Client;
const dbUrl = (db: string): string => { const u = new URL(pg.adminUrl); u.pathname = `/${db}`; return u.toString(); };
const fresh = async (prefix: string): Promise<string> => {
  const name = `${prefix}_${Math.random().toString(16).slice(2, 10)}`;
  await admin.query(`CREATE DATABASE "${name}"`);
  return name;
};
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

it('gates 1 and 2: the round trip of the whole chain passes', async () => {
  const r = await run(bin('jeeta-migration-roundtrip'), ['--service-dir', '.', '--url-env', 'DATABASE_URL'], { ADMIN_DATABASE_URL: pg.adminUrl });
  expect(r.out.trim().split('\n')).toEqual([
    'up      20261002000000_baseline', 'up      20261002000100_seed_greeting',
    'down x2 20261002000100_seed_greeting', 'down x2 20261002000000_baseline',
    'down    whole chain again: no-op', 'up      whole chain again (2 migrations): identical', 'round trip OK for hello',
  ]);
  expect(r.code).toBe(0);
});

it('gate 3: the Prisma schema and the migrations agree', async () => {
  const shadow = await fresh('shadow');
  const r = await run(bin('prisma'), ['migrate', 'diff', '--config', 'prisma.config.ts', '--from-migrations', 'prisma/migrations', '--to-schema', 'prisma/schema.prisma', '--exit-code'],
    { DATABASE_URL: dbUrl('postgres'), SHADOW_DATABASE_URL: dbUrl(shadow) });
  await admin.query(`DROP DATABASE IF EXISTS "${shadow}" WITH (FORCE)`);
  expect([r.code, r.out]).toEqual([0, expect.stringContaining('No difference detected') as unknown]);
});

it('the one-shot step: migrate:up applies both, migrate status agrees, migrate:down reverts the newest and removes its _prisma_migrations row', async () => {
  const db = await fresh('v2_hello');
  const env = { DATABASE_URL: dbUrl(db) };
  expect((await run('pnpm', ['run', '--silent', 'migrate:up'], env)).code).toBe(0);
  const c = new Client({ connectionString: dbUrl(db) });
  await c.connect();
  const rows = async (): Promise<string[]> => (await c.query<{ migration_name: string }>('SELECT migration_name FROM _prisma_migrations ORDER BY migration_name')).rows.map((x) => x.migration_name);
  expect(await rows()).toEqual(['20261002000000_baseline', '20261002000100_seed_greeting']);
  expect((await c.query('SELECT "text" FROM "greetings" WHERE "id" = $1', ['01900000-0000-7000-8000-00000000a001'])).rows).toEqual([{ text: 'merhaba' }]);
  const status = (): Promise<{ code: number; out: string }> => run(bin('prisma'), ['migrate', 'status', '--config', 'prisma.config.ts'], env);
  const current = await status();
  expect([current.code, current.out]).toEqual([0, expect.stringContaining('Database schema is up to date!') as unknown]);
  const down = await run('pnpm', ['run', '--silent', 'migrate:down'], env);
  expect([down.code, down.out]).toEqual([0, 'rolled back 20261002000100_seed_greeting\n']);
  expect(await rows()).toEqual(['20261002000000_baseline']);
  const behind = await status();                                    // contracts §11.6: the phone CLI's `migrate status`
  expect([behind.code, behind.out]).toEqual([1, expect.stringContaining('20261002000100_seed_greeting') as unknown]);
  expect(behind.out).toContain('have not yet been applied');
  expect((await c.query('SELECT count(*)::int AS n FROM "greetings"')).rows).toEqual([{ n: 0 }]);
  await c.end();
  await admin.query(`DROP DATABASE IF EXISTS "${db}" WITH (FORCE)`);
});
```

In `v2/tsconfig.json`, replace

```json
    { "path": "deploy/nats" }
  ]
```

with

```json
    { "path": "deploy/nats" },
    { "path": "services/hello" }
  ]
```

(`tsconfig.build.json` gains the template in Task 15, when it has sources; the generated client lands in `src/adapters/outbound/persistence/generated/`, ignored by git since plan 01a.)

Run: `pnpm install && pnpm generate && pnpm build && pnpm --filter @jeeta/hello test:contract test/migrations.contract.spec.ts`

Expected: `✔ Generated Prisma Client (7.10.0) to ./src/adapters/outbound/persistence/generated`, then FAIL: the round trip prints `migration-roundtrip FAILED: ENOENT: no such file or directory, scandir '…/services/hello/prisma/migrations'`.

- [ ] **Step 2: Write the two migration pairs**

The baseline: the four shared-table `sql` blocks of contracts §3.4.1 for the role "publishes, consumes, serves commands" (outbox, consumed_events, processed_commands, audit_log), then the template's own tables:

`v2/services/hello/prisma/migrations/20261002000000_baseline/migration.sql`:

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

-- service template hello (plan 01b): its own tables
CREATE TABLE IF NOT EXISTS "greetings" (
    "tenantId" TEXT NOT NULL,
    "id" TEXT NOT NULL,
    "conversationId" TEXT NOT NULL,
    "text" TEXT NOT NULL,
    "archivedAt" TIMESTAMPTZ(3),
    "createdAt" TIMESTAMPTZ(3) NOT NULL,
    CONSTRAINT "greetings_pkey" PRIMARY KEY ("tenantId", "id")
);
CREATE INDEX IF NOT EXISTS "greetings_tenantId_conversationId_idx" ON "greetings"("tenantId", "conversationId");
CREATE TABLE IF NOT EXISTS "erasure_holds" (
    "tenantId" TEXT NOT NULL,
    "erasureId" TEXT NOT NULL,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT "erasure_holds_pkey" PRIMARY KEY ("tenantId", "erasureId")
);
```

`v2/services/hello/prisma/migrations/20261002000000_baseline/down.sql`:

```sql
-- Reverts 20261002000000_baseline exactly. Idempotent: every statement is a no-op when already reverted.
DROP TABLE IF EXISTS "erasure_holds";
DROP TABLE IF EXISTS "greetings";
-- shared tables (@jeeta/persistence-pg) — contracts §3.4.1
DROP TRIGGER IF EXISTS "audit_log_no_update" ON "audit_log";
DROP FUNCTION IF EXISTS "audit_log_no_update"();
DROP TABLE IF EXISTS "audit_log";
DROP TABLE IF EXISTS "processed_commands";
DROP TABLE IF EXISTS "consumed_events";
DROP TABLE IF EXISTS "outbox";
```

`v2/services/hello/prisma/migrations/20261002000100_seed_greeting/migration.sql`:

```sql
-- Seed with a fixed key (spec §11.2: seeds are migration pairs); the down deletes exactly this key.
INSERT INTO "greetings" ("tenantId", "id", "conversationId", "text", "createdAt")
VALUES ('01900000-0000-7000-8000-000000000001', '01900000-0000-7000-8000-00000000a001', '01900000-0000-7000-8000-00000000c001', 'merhaba', '2026-10-02T00:00:00.000Z')
ON CONFLICT ("tenantId", "id") DO NOTHING;
```

`v2/services/hello/prisma/migrations/20261002000100_seed_greeting/down.sql`:

```sql
-- Reverts 20261002000100_seed_greeting exactly; a no-op when the table of the baseline is already gone (contracts §11 e.18).
DO $$
BEGIN
  IF to_regclass('greetings') IS NOT NULL THEN
    DELETE FROM "greetings" WHERE "tenantId" = '01900000-0000-7000-8000-000000000001' AND "id" = '01900000-0000-7000-8000-00000000a001';
  END IF;
END
$$;
```

`v2/services/hello/prisma/migrations/migration_lock.toml`:

```toml
# Please do not edit this file manually
# It should be added in your version-control system (e.g., Git)
provider = "postgresql"
```

Run: `pnpm --filter @jeeta/hello test:contract test/migrations.contract.spec.ts`

Expected: `Tests: 3 passed, 3 total`: the round trip prints `up      20261002000000_baseline`, `up      20261002000100_seed_greeting`, `down x2 20261002000100_seed_greeting`, `down x2 20261002000000_baseline`, `down    whole chain again: no-op`, `up      whole chain again (2 migrations): identical`, `round trip OK for hello`; the parity diff prints `No difference detected` and exits 0; `migrate:up` applies both and `prisma migrate status --config prisma.config.ts` exits 0 with `Database schema is up to date!` (contracts §11.6 lists this command, which the phone's CLI runs, as unproven); `migrate:down` prints `rolled back 20261002000100_seed_greeting`, removes its `_prisma_migrations` row and the seeded greeting, and `migrate status` then exits 1 naming `20261002000100_seed_greeting` as not yet applied.

The same round trip by hand, against any PostgreSQL 16 you can reach as superuser (the up → down → up rule, shown as the commands an operator runs):

Run: `ADMIN_DATABASE_URL=postgresql://postgres:<password>@127.0.0.1:<port>/postgres pnpm --filter @jeeta/hello exec jeeta-migration-roundtrip --service-dir . --url-env DATABASE_URL`

Expected: the seven lines above, ending `round trip OK for hello`; the throw-away database `rt_hello_<hex>` is dropped again.

Run: `pnpm typecheck && pnpm lint && pnpm arch`

Expected: silent gates; `✔ no dependency violations found (…)`.

- [ ] **Step 3: Commit**

```bash
cd ..
git add v2/tsconfig.json v2/pnpm-lock.yaml v2/services/hello
git commit -m "feat(v2-hello): service template package with reversible migrations and the migration gates"
cd v2
```

---

### Task 15: Template domain and application — two use cases on ports, a fake, and the repository port suite on both sides

Spec §6.1 (hexagonal: `domain/` pure, `application/` use cases on ports in `application/ports/`, adapters implement them, wiring only in `composition/`), §6.3 (inbox in the transaction of the effect; the command record in the transaction of the effect), §7.1 (a step-up-flagged command writes `stepUpAt` into its audit row), §10.4 (a consuming service deletes its copies on `conversation.contact-erased` and announces it) and §13.1 (one suite per repository port, fake and Postgres) — in the shapes of contracts §9.3: `execute(input, ctx: UseCaseContext): Promise<Result<…>>`, `test/fakes/<name>.fake.ts`, `test/contracts/<port>.contract.ts` run by `<port>.memory.spec.ts` (unit lane) and `<port>.pg.contract.spec.ts` (contract lane).

`EraseConversationsUseCase` deletes the greetings of the listed conversations, emits `agent.erasure-completed { erasureId, service: 'agent', deletedAttempts }` through the outbox and audits `ERASURE_APPLIED` — all in one transaction with the inbox claim; a held erasure is refused with `TEMPLATE_HOLD` through `AbortUnitOfWork`, which records nothing, not even the claim, so the redrive after the hold is lifted runs it. `ArchiveGreetingUseCase` (the command in the role of `delete-knowledge-doc`) archives one greeting, records its reply in `processed_commands` in the same transaction, replays it for the same key, refuses another request hash on the key with `COMMON_IDEMPOTENCY_MISMATCH`, and answers an unknown id `AGENT_KNOWLEDGE_DOC_NOT_FOUND` without using the key. The fake joins the in-memory rollback through `onRollback`. The Postgres adapter is the only importer of the generated client besides `prisma-client.ts`, which passes `{ schema }` to `PrismaPg` so model queries reach a test schema (Contract addition B6).

**Files:**
- Create: `v2/services/hello/src/domain/greeting.ts`, `src/application/use-case-context.ts`, `src/application/ports/greeting-repository.port.ts`, `src/application/use-cases/{erase-conversations,archive-greeting}.use-case.ts`
- Create: `v2/services/hello/src/adapters/outbound/persistence/{prisma-client.ts,greeting-repository.pg.ts}`, `v2/services/hello/test/fakes/in-memory-greeting-repository.fake.ts`
- Test: `v2/services/hello/src/domain/greeting.spec.ts`, `src/application/use-cases/{erase-conversations,archive-greeting}.use-case.spec.ts`, `test/contracts/greeting-repository.{contract.ts,memory.spec.ts,pg.contract.spec.ts}`
- Modify: `v2/tsconfig.build.json`

**Interfaces:**
- Consumes: Task 6 — `UnitOfWork`, `AbortUnitOfWork`, `EventSink`, `AuditLog`, `onRollback`, `InMemoryUnitOfWork`, `InMemoryConsumedEvents`, `InMemoryProcessedCommands`, `InMemoryOutboxStore`, `InMemoryAuditLog`; Task 8 — `PrismaUnitOfWork`, `PgConsumedEvents`, `PgProcessedCommands`, `txOf`; Task 7 — `createTestSchema` migrating; plan 01a — `makeEvent`, `EventData`, `CommandCall`, `Actor`, `domainError`, `ok`, `err`, `describeRepositoryContract`.
- Produces: `interface GreetingRepository { findById(tx, tenantId, id); save(tx, greeting); deleteByConversations(tx, tenantId, conversationIds): Promise<number>; isErasureHeld(tx, tenantId, erasureId): Promise<boolean> }` and its two implementations.
- Produces: `EraseConversationsUseCase.execute(input: EventData<'conversation.contact-erased'>, ctx): Promise<Result<{ kind: 'erased'; deleted } | { kind: 'duplicate' }, DomainError>>`; `ArchiveGreetingUseCase.execute(input: { docId; command: CommandCall; stepUpAt: number | null }, ctx): Promise<Result<{ deleted: true }, DomainError>>`; `createPrismaClient(url, opts: { max: number; schema?: string })`.

- [ ] **Step 1: Write the failing tests**

`v2/services/hello/src/domain/greeting.spec.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { archiveGreeting, type Greeting } from './greeting';

describe('archiveGreeting', () => {
  it('archives once and keeps the first archive time', async () => {
    const clock = new FakeClock();
    const g: Greeting = { tenantId: 't', id: 'g', conversationId: 'c', text: 'merhaba', archivedAt: null, createdAt: clock.wallNow() };
    const first = archiveGreeting(g, clock.wallNow());
    await clock.advance(1000);
    expect(archiveGreeting(first, clock.wallNow()).archivedAt).toEqual(first.archivedAt);
    expect(g.archivedAt).toBeNull();
  });
});
```

`v2/services/hello/src/application/use-cases/erase-conversations.use-case.spec.ts`:

```ts
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import { FakeClock, SequenceIdGenerator } from '@jeeta/kernel';
import { InMemoryAuditLog, InMemoryConsumedEvents, InMemoryOutboxStore, InMemoryUnitOfWork } from '@jeeta/persistence';
import { InMemoryGreetingRepository } from '../../../test/fakes/in-memory-greeting-repository.fake';
import { EraseConversationsUseCase } from './erase-conversations.use-case';

const T = DEFAULT_TENANT_ID;
const id = (n: number): string => `01900000-0000-7000-8000-${n.toString(16).padStart(12, '0')}`;

describe('EraseConversationsUseCase (spec §10.4, §6.3 inbox)', () => {
  const make = () => {
    const clock = new FakeClock();
    const greetings = new InMemoryGreetingRepository();
    const outbox = new InMemoryOutboxStore();
    const audit = new InMemoryAuditLog();
    const uow = new InMemoryUnitOfWork({ consumed: new InMemoryConsumedEvents(), clock });
    const useCase = new EraseConversationsUseCase({ uow, greetings, events: { emit: (tx, e, o) => outbox.append(tx, e, o) }, audit, clock, ids: new SequenceIdGenerator(clock) });
    return { clock, greetings, outbox, audit, useCase };
  };
  const input = (conversationIds: string[]) => ({
    erasureId: id(0xe1), contactId: id(0xc0), channelAccountId: id(0xca), channel: 'EMAIL' as const, mergedContactIds: [], conversationIds,
    inboundLedgerRefs: [], requestedAt: '2026-10-02T10:00:00.000Z', reapplied: false,
  });
  const ctx = (eventId: string) => ({
    tenantId: T, actor: { kind: 'service' as const, id: 'conversation' as const }, correlationId: id(0xcc), causationId: eventId,
    dedupe: { tenantId: T, consumer: 'agent--conversation', eventId, eventType: 'conversation.contact-erased' },
  });

  it('deletes the greetings, emits agent.erasure-completed and audits once; a redelivery is a duplicate', async () => {
    const s = make();
    const tx = { undo: [] } as never;
    await s.greetings.save(tx, { tenantId: T, id: id(1), conversationId: id(0xa), text: 'merhaba', archivedAt: null, createdAt: s.clock.wallNow() });
    await s.greetings.save(tx, { tenantId: T, id: id(2), conversationId: id(0xb), text: 'merhaba', archivedAt: null, createdAt: s.clock.wallNow() });
    expect(await s.useCase.execute(input([id(0xa)]), ctx(id(0x100)))).toEqual({ ok: true, value: { kind: 'erased', deleted: 1 } });
    expect(await s.useCase.execute(input([id(0xa)]), ctx(id(0x100)))).toEqual({ ok: true, value: { kind: 'duplicate' } });
    expect(s.greetings.all().map((g) => g.id)).toEqual([id(2)]);
    expect(s.outbox.rows().map((r) => [r.type, (r.envelope.data as { deletedAttempts: number }).deletedAttempts, r.envelope.causationId])).toEqual([['agent.erasure-completed', 1, id(0x100)]]);
    expect(s.audit.entries().map((e) => [e.action, e.detail])).toEqual([['ERASURE_APPLIED', { deleted: 1 }]]);
  });

  it('a held erasure is refused with TEMPLATE_HOLD and records nothing, so a later run after release erases', async () => {
    const s = make();
    s.greetings.hold(T, id(0xe1));
    const held = await s.useCase.execute(input([]), ctx(id(0x200)));
    expect(!held.ok && [held.error.code, held.error.retriable]).toEqual(['TEMPLATE_HOLD', false]);
    expect(s.outbox.rows()).toHaveLength(0);
    s.greetings.release(T, id(0xe1));
    expect(await s.useCase.execute(input([]), ctx(id(0x200)))).toEqual({ ok: true, value: { kind: 'erased', deleted: 0 } });
  });

  it('refuses to run without an inbox key', async () => {
    const s = make();
    const { dedupe: _omit, ...noKey } = ctx(id(0x300));
    expect(_omit.eventId).toBe(id(0x300));
    const r = await s.useCase.execute(input([]), noKey);
    expect(!r.ok && r.error.code).toBe('COMMON_INTERNAL');
  });
});
```

`v2/services/hello/src/application/use-cases/archive-greeting.use-case.spec.ts`:

```ts
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import { FakeClock, SequenceIdGenerator } from '@jeeta/kernel';
import { InMemoryAuditLog, InMemoryProcessedCommands, InMemoryUnitOfWork } from '@jeeta/persistence';
import { InMemoryGreetingRepository } from '../../../test/fakes/in-memory-greeting-repository.fake';
import { ArchiveGreetingUseCase } from './archive-greeting.use-case';

const T = DEFAULT_TENANT_ID;
const DOC = '01900000-0000-7000-8000-00000000a001';
const operator = { kind: 'operator' as const, id: '01900000-0000-7000-8000-0000000000aa', stepUpAt: 1_790_000_000 };
const ctx = { tenantId: T, actor: operator, correlationId: '01900000-0000-7000-8000-0000000000cc', causationId: null };
const command = (key: string, requestHash = 'h1') => ({ subject: 'v2.agent.cmd.delete-knowledge-doc', idempotencyKey: key, requestHash });

describe('ArchiveGreetingUseCase (spec §6.3 processed_commands, §7.1 step-up audit)', () => {
  const make = async () => {
    const clock = new FakeClock();
    const greetings = new InMemoryGreetingRepository();
    const audit = new InMemoryAuditLog();
    const uow = new InMemoryUnitOfWork({ processed: new InMemoryProcessedCommands(), clock });
    await greetings.save({ undo: [] } as never, { tenantId: T, id: DOC, conversationId: '01900000-0000-7000-8000-00000000c001', text: 'merhaba', archivedAt: null, createdAt: clock.wallNow() });
    return { clock, greetings, audit, useCase: new ArchiveGreetingUseCase({ uow, greetings, audit, clock, ids: new SequenceIdGenerator(clock) }) };
  };

  it('archives once; the same key replays the stored reply; another request hash on the key is a mismatch', async () => {
    const s = await make();
    const first = await s.useCase.execute({ docId: DOC, command: command('k1'), stepUpAt: operator.stepUpAt }, ctx);
    expect(first).toEqual({ ok: true, value: { deleted: true } });
    const archivedAt = s.greetings.all()[0]?.archivedAt;
    await s.clock.advance(60_000);
    expect(await s.useCase.execute({ docId: DOC, command: command('k1'), stepUpAt: operator.stepUpAt }, ctx)).toEqual({ ok: true, value: { deleted: true } });
    expect(s.greetings.all()[0]?.archivedAt).toEqual(archivedAt);
    expect(s.audit.entries().map((e) => [e.action, e.detail])).toEqual([['GREETING_ARCHIVED', { stepUpAt: operator.stepUpAt }]]);
    const mismatch = await s.useCase.execute({ docId: DOC, command: command('k1', 'h2'), stepUpAt: operator.stepUpAt }, ctx);
    expect(!mismatch.ok && mismatch.error.code).toBe('COMMON_IDEMPOTENCY_MISMATCH');
  });

  it('an unknown greeting is AGENT_KNOWLEDGE_DOC_NOT_FOUND and records nothing (the key stays unused)', async () => {
    const s = await make();
    const missing = await s.useCase.execute({ docId: '01900000-0000-7000-8000-00000000a0ff', command: command('k2'), stepUpAt: null }, ctx);
    expect(!missing.ok && missing.error.code).toBe('AGENT_KNOWLEDGE_DOC_NOT_FOUND');
    expect(s.audit.entries()).toHaveLength(0);
    expect(await s.useCase.execute({ docId: DOC, command: command('k2'), stepUpAt: null }, ctx)).toEqual({ ok: true, value: { deleted: true } });
  });
});
```

`v2/services/hello/test/contracts/greeting-repository.contract.ts`:

```ts
// ONE contract suite for the GreetingRepository port (spec §13.1, contracts §9.3), run against InMemoryGreetingRepository
// (greeting-repository.memory.spec.ts, unit lane) and GreetingRepositoryPg (greeting-repository.pg.contract.spec.ts).
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import { SystemClock, UuidV7Generator } from '@jeeta/kernel';
import type { UnitOfWork } from '@jeeta/persistence';
import type { Greeting } from '../../src/domain/greeting';
import type { GreetingRepository } from '../../src/application/ports/greeting-repository.port';

export interface GreetingRepositorySubject {
  repo: GreetingRepository;
  uow: UnitOfWork;
  /** Places an operator hold (an INSERT into erasure_holds in Postgres). */
  hold(tenantId: string, erasureId: string): Promise<void>;
}

const ids = new UuidV7Generator(new SystemClock());
const OTHER_TENANT = '01900000-0000-7000-8000-0000000000ff';
const greeting = (over: Partial<Greeting> = {}): Greeting => ({
  tenantId: DEFAULT_TENANT_ID, id: ids.next(), conversationId: ids.next(), text: 'merhaba', archivedAt: null,
  createdAt: new Date('2026-10-02T10:00:00.000Z'), ...over,
});
const inTx = async <T>(s: GreetingRepositorySubject, fn: Parameters<UnitOfWork['run']>[0]): Promise<T> => {
  const out = await s.uow.run(fn);
  if (out.kind !== 'ran') throw new Error(`unexpected ${out.kind}`);
  return out.value as T;
};

export function greetingRepositoryCases(s: () => GreetingRepositorySubject): void {
  it('saves, finds by tenant and id, and updates in place', async () => {
    const g = greeting();
    await inTx(s(), (tx) => s().repo.save(tx, g));
    expect(await inTx(s(), (tx) => s().repo.findById(tx, DEFAULT_TENANT_ID, g.id))).toEqual(g);
    expect(await inTx(s(), (tx) => s().repo.findById(tx, OTHER_TENANT, g.id))).toBeNull();
    const archived = { ...g, archivedAt: new Date('2026-10-02T11:00:00.000Z') };
    await inTx(s(), (tx) => s().repo.save(tx, archived));
    expect(await inTx(s(), (tx) => s().repo.findById(tx, DEFAULT_TENANT_ID, g.id))).toEqual(archived);
  });

  it('deletes the greetings of the listed conversations of one tenant only and counts them', async () => {
    const conversationId = ids.next();
    const mine = [greeting({ conversationId }), greeting({ conversationId })];
    const kept = [greeting(), greeting({ tenantId: OTHER_TENANT, conversationId })];
    for (const g of [...mine, ...kept]) await inTx(s(), (tx) => s().repo.save(tx, g));
    expect(await inTx(s(), (tx) => s().repo.deleteByConversations(tx, DEFAULT_TENANT_ID, [conversationId, ids.next()]))).toBe(2);
    for (const g of mine) expect(await inTx(s(), (tx) => s().repo.findById(tx, DEFAULT_TENANT_ID, g.id))).toBeNull();
    for (const g of kept) expect(await inTx(s(), (tx) => s().repo.findById(tx, g.tenantId, g.id))).toEqual(g);
    expect(await inTx(s(), (tx) => s().repo.deleteByConversations(tx, DEFAULT_TENANT_ID, []))).toBe(0);
  });

  it('a rolled-back transaction leaves no greeting behind', async () => {
    const g = greeting();
    await expect(s().uow.run(async (tx) => { await s().repo.save(tx, g); throw new Error('boom'); })).rejects.toThrow('boom');
    expect(await inTx(s(), (tx) => s().repo.findById(tx, DEFAULT_TENANT_ID, g.id))).toBeNull();
  });

  it('reports a hold for its tenant and erasure only', async () => {
    const erasureId = ids.next();
    expect(await inTx(s(), (tx) => s().repo.isErasureHeld(tx, DEFAULT_TENANT_ID, erasureId))).toBe(false);
    await s().hold(DEFAULT_TENANT_ID, erasureId);
    expect(await inTx(s(), (tx) => s().repo.isErasureHeld(tx, DEFAULT_TENANT_ID, erasureId))).toBe(true);
    expect(await inTx(s(), (tx) => s().repo.isErasureHeld(tx, OTHER_TENANT, erasureId))).toBe(false);
  });
}
```

`v2/services/hello/test/contracts/greeting-repository.memory.spec.ts`:

```ts
import { SystemClock } from '@jeeta/kernel';
import { InMemoryUnitOfWork } from '@jeeta/persistence';
import { describeRepositoryContract } from '@jeeta/test-kit';
import { InMemoryGreetingRepository } from '../fakes/in-memory-greeting-repository.fake';
import { greetingRepositoryCases, type GreetingRepositorySubject } from './greeting-repository.contract';

const memory = (): Promise<GreetingRepositorySubject> => {
  const repo = new InMemoryGreetingRepository();
  return Promise.resolve({ repo, uow: new InMemoryUnitOfWork({ clock: new SystemClock() }), hold: (t, e) => { repo.hold(t, e); return Promise.resolve(); } });
};
describeRepositoryContract('GreetingRepository', { memory }, greetingRepositoryCases);
```

`v2/services/hello/test/contracts/greeting-repository.pg.contract.spec.ts`:

```ts
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import { SystemClock } from '@jeeta/kernel';
import { InMemoryUnitOfWork } from '@jeeta/persistence';
import { PgConsumedEvents, PgProcessedCommands, PrismaUnitOfWork } from '@jeeta/persistence-pg';
import { createTestSchema, describeRepositoryContract, removeTestContainers, requireDocker, startPostgres, type PgContainer } from '@jeeta/test-kit';
import { createPrismaClient } from '../../src/adapters/outbound/persistence/prisma-client';
import { GreetingRepositoryPg } from '../../src/adapters/outbound/persistence/greeting-repository.pg';
import { InMemoryGreetingRepository } from '../fakes/in-memory-greeting-repository.fake';
import { greetingRepositoryCases, type GreetingRepositorySubject } from './greeting-repository.contract';

let pg: PgContainer;
beforeAll(async () => {
  await requireDocker();
  pg = await startPostgres();
});
afterAll(async () => {
  await removeTestContainers();
});

const memory = (): Promise<GreetingRepositorySubject> => {
  const repo = new InMemoryGreetingRepository();
  return Promise.resolve({ repo, uow: new InMemoryUnitOfWork({ clock: new SystemClock() }), hold: (t, e) => { repo.hold(t, e); return Promise.resolve(); } });
};
const postgres = async (): Promise<{ subject: GreetingRepositorySubject; dispose(): Promise<void> }> => {
  const schema = await createTestSchema(pg, { service: 'agent', serviceDir: `${__dirname}/../..` });
  const prisma = createPrismaClient(schema.runtimeUrl, { max: 5, schema: schema.schema });
  const clock = new SystemClock();
  return {
    subject: {
      repo: new GreetingRepositoryPg(),
      uow: new PrismaUnitOfWork(prisma, { consumed: new PgConsumedEvents(prisma), processed: new PgProcessedCommands(prisma), clock }),
      hold: async (tenantId, erasureId) => { await prisma.erasureHold.create({ data: { tenantId, erasureId } }); },
    },
    dispose: async () => { await prisma.$disconnect(); await schema.drop(); },
  };
};

describe(`hello persistence on PostgreSQL 16 (tenant ${DEFAULT_TENANT_ID})`, () => {
  describeRepositoryContract('GreetingRepository', { memory, postgres }, greetingRepositoryCases);
});
```

Run: `pnpm --filter @jeeta/hello test`

Expected: FAIL: `Cannot find module './greeting' from 'src/domain/greeting.spec.ts'` (and the use cases, the fake and the port).

- [ ] **Step 2: Implement the domain, the use cases, the fake and the Postgres adapter**

`v2/services/hello/src/domain/greeting.ts`:

```ts
// The template's only entity. Pure: no clock, no ids, no IO (spec §6.1).
export interface Greeting {
  tenantId: string;
  id: string;
  conversationId: string;
  text: string;
  archivedAt: Date | null;
  createdAt: Date;
}

/** Archiving is idempotent: an archived greeting stays as it is (its first archive time is kept). */
export function archiveGreeting(g: Greeting, at: Date): Greeting {
  return g.archivedAt === null ? { ...g, archivedAt: at } : g;
}
```

`v2/services/hello/src/application/use-case-context.ts`:

```ts
// The context every use case receives (contracts §9.3).
import type { Actor } from '@jeeta/contracts';
import type { DedupeKey } from '@jeeta/persistence';

export interface UseCaseContext { tenantId: string; actor: Actor; correlationId: string; causationId: string | null; dedupe?: DedupeKey }
```

`v2/services/hello/src/application/ports/greeting-repository.port.ts`:

```ts
// Outbound port of the template (spec §6.1: an interface in application/ports, implemented in adapters/outbound).
import type { TxHandle } from '@jeeta/persistence';
import type { Greeting } from '../../domain/greeting';

export interface GreetingRepository {
  findById(tx: TxHandle, tenantId: string, id: string): Promise<Greeting | null>;
  save(tx: TxHandle, greeting: Greeting): Promise<void>;
  /** Deletes the greetings of these conversations; returns how many. */
  deleteByConversations(tx: TxHandle, tenantId: string, conversationIds: readonly string[]): Promise<number>;
  isErasureHeld(tx: TxHandle, tenantId: string, erasureId: string): Promise<boolean>;
}
```

`v2/services/hello/src/application/use-cases/erase-conversations.use-case.ts`:

```ts
// The erasure duty of a consuming service (spec §10.4): on conversation.contact-erased, delete this service's copies
// of the listed conversations and announce agent.erasure-completed, in ONE transaction with the inbox claim
// (spec §6.3 "Inbox"). A held erasure is a deterministic refusal (TEMPLATE_HOLD): nothing is recorded, not even the
// inbox claim, so the redrive after the hold is lifted runs it; the inbound adapter dead-letters the refusal.
import { makeEvent, type EventData } from '@jeeta/contracts';
import { domainError, err, ok, type Clock, type DomainError, type IdGenerator, type Result } from '@jeeta/kernel';
import { AbortUnitOfWork, type AuditLog, type EventSink, type UnitOfWork } from '@jeeta/persistence';
import type { GreetingRepository } from '../ports/greeting-repository.port';
import type { UseCaseContext } from '../use-case-context';

export interface EraseConversationsDeps { uow: UnitOfWork; greetings: GreetingRepository; events: EventSink; audit: AuditLog; clock: Clock; ids: IdGenerator }
export type EraseOutcome = { kind: 'erased'; deleted: number } | { kind: 'duplicate' };

export class EraseConversationsUseCase {
  constructor(private readonly deps: EraseConversationsDeps) {}

  async execute(input: EventData<'conversation.contact-erased'>, ctx: UseCaseContext): Promise<Result<EraseOutcome, DomainError>> {
    if (ctx.dedupe === undefined) return err(domainError('COMMON_INTERNAL', 'an erasure runs under its inbox key'));
    const out = await this.deps.uow.run(async (tx): Promise<EraseOutcome> => {
      if (await this.deps.greetings.isErasureHeld(tx, ctx.tenantId, input.erasureId)) {
        throw new AbortUnitOfWork(domainError('TEMPLATE_HOLD', `erasure ${input.erasureId} is held`));
      }
      const deleted = await this.deps.greetings.deleteByConversations(tx, ctx.tenantId, input.conversationIds);
      const now = this.deps.clock.wallNow();
      await this.deps.events.emit(tx, [makeEvent('agent.erasure-completed', { erasureId: input.erasureId, service: 'agent', deletedAttempts: deleted }, {
        id: this.deps.ids.next(), occurredAt: now.toISOString(), tenantId: ctx.tenantId, correlationId: ctx.correlationId,
        causationId: ctx.causationId, actor: { kind: 'service', id: 'agent' },
      })]);
      await this.deps.audit.append(tx, {
        id: this.deps.ids.next(), tenantId: ctx.tenantId, at: now, actor: ctx.actor, action: 'ERASURE_APPLIED', targetKind: 'erasure',
        targetId: input.erasureId, correlationId: ctx.correlationId, detail: { deleted },
      });
      return { kind: 'erased', deleted };
    }, { dedupe: ctx.dedupe });
    switch (out.kind) {
      case 'ran': return ok(out.value);
      case 'duplicate-event': return ok({ kind: 'duplicate' });
      case 'aborted': return err(out.error);
      case 'replayed-command':
      case 'idempotency-mismatch': return err(domainError('COMMON_INTERNAL', `unexpected unit-of-work outcome ${out.kind}`));
    }
  }
}
```

`v2/services/hello/src/application/use-cases/archive-greeting.use-case.ts`:

```ts
// An operator command with step-up, in the role of v2.agent.cmd.delete-knowledge-doc: archive one greeting. The
// response is recorded once in processed_commands in the SAME transaction as the effect, so a retry with the same
// key replays it (spec §6.3); the audit row carries the checked stepUpAt (spec §7.1).
import type { CommandCall } from '@jeeta/contracts';
import { domainError, err, ok, type Clock, type DomainError, type IdGenerator, type Result } from '@jeeta/kernel';
import { AbortUnitOfWork, type AuditLog, type UnitOfWork } from '@jeeta/persistence';
import { archiveGreeting } from '../../domain/greeting';
import type { GreetingRepository } from '../ports/greeting-repository.port';
import type { UseCaseContext } from '../use-case-context';

export interface ArchiveGreetingDeps { uow: UnitOfWork; greetings: GreetingRepository; audit: AuditLog; clock: Clock; ids: IdGenerator }
export interface ArchiveGreetingInput { docId: string; command: CommandCall; stepUpAt: number | null }
export interface ArchiveReply { deleted: true }

export class ArchiveGreetingUseCase {
  constructor(private readonly deps: ArchiveGreetingDeps) {}

  async execute(input: ArchiveGreetingInput, ctx: UseCaseContext): Promise<Result<ArchiveReply, DomainError>> {
    const out = await this.deps.uow.run(async (tx): Promise<ArchiveReply> => {
      const found = await this.deps.greetings.findById(tx, ctx.tenantId, input.docId);
      if (found === null) throw new AbortUnitOfWork(domainError('AGENT_KNOWLEDGE_DOC_NOT_FOUND', `no greeting ${input.docId}`));
      const now = this.deps.clock.wallNow();
      await this.deps.greetings.save(tx, archiveGreeting(found, now));
      await this.deps.audit.append(tx, {
        id: this.deps.ids.next(), tenantId: ctx.tenantId, at: now, actor: ctx.actor, action: 'GREETING_ARCHIVED',
        targetKind: 'greeting', targetId: input.docId, correlationId: ctx.correlationId, detail: { stepUpAt: input.stepUpAt },
      });
      return { deleted: true };
    }, { command: { ...input.command, tenantId: ctx.tenantId, responseOf: (reply) => reply } });
    switch (out.kind) {
      case 'ran': return ok(out.value);
      case 'replayed-command': return ok(out.response as ArchiveReply);
      case 'idempotency-mismatch': return err(domainError('COMMON_IDEMPOTENCY_MISMATCH', 'the key was used with other data'));
      case 'aborted': return err(out.error);
      case 'duplicate-event': return err(domainError('COMMON_INTERNAL', 'unexpected unit-of-work outcome duplicate-event'));
    }
  }
}
```

`v2/services/hello/test/fakes/in-memory-greeting-repository.fake.ts`:

```ts
// InMemoryGreetingRepository (contracts §9.3 "test/fakes/<name>.fake.ts"): the Postgres adapter's semantics, and every
// write registers its undo with onRollback so that InMemoryUnitOfWork's rollback removes it (Contract addition B3).
import { onRollback, type TxHandle } from '@jeeta/persistence';
import type { Greeting } from '../../src/domain/greeting';
import type { GreetingRepository } from '../../src/application/ports/greeting-repository.port';

/** Rows are keyed (tenantId, id), as the table is (contracts §1.3). */
const key = (tenantId: string, id: string): string => `${tenantId}/${id}`;

export class InMemoryGreetingRepository implements GreetingRepository {
  private readonly rows = new Map<string, Greeting>();
  private readonly holds = new Set<string>();

  findById(_tx: TxHandle, tenantId: string, id: string): Promise<Greeting | null> {
    const g = this.rows.get(key(tenantId, id));
    return Promise.resolve(g === undefined ? null : { ...g });
  }
  save(tx: TxHandle, greeting: Greeting): Promise<void> {
    const k = key(greeting.tenantId, greeting.id);
    const before = this.rows.get(k);
    this.rows.set(k, { ...greeting });
    onRollback(tx, () => { if (before !== undefined) this.rows.set(k, before); else this.rows.delete(k); });
    return Promise.resolve();
  }
  deleteByConversations(tx: TxHandle, tenantId: string, conversationIds: readonly string[]): Promise<number> {
    const gone = [...this.rows.values()].filter((g) => g.tenantId === tenantId && conversationIds.includes(g.conversationId));
    for (const g of gone) this.rows.delete(key(g.tenantId, g.id));
    onRollback(tx, () => { for (const g of gone) this.rows.set(key(g.tenantId, g.id), g); });
    return Promise.resolve(gone.length);
  }
  isErasureHeld(_tx: TxHandle, tenantId: string, erasureId: string): Promise<boolean> {
    return Promise.resolve(this.holds.has(`${tenantId}/${erasureId}`));
  }
  /** Test helper: what an operator's hold row is in Postgres. */
  hold(tenantId: string, erasureId: string): void { this.holds.add(`${tenantId}/${erasureId}`); }
  release(tenantId: string, erasureId: string): void { this.holds.delete(`${tenantId}/${erasureId}`); }
  all(): ReadonlyArray<Greeting> { return [...this.rows.values()]; }
}
```

`v2/services/hello/src/adapters/outbound/persistence/prisma-client.ts`:

```ts
// The service's Prisma client (contracts §9.2): @prisma/adapter-pg with the pool size DB_POOL_MAX. `schema` binds the
// model queries to one schema (Prisma qualifies them with the adapter's schema, default "public"; the search_path of
// the URL reaches raw queries only) — tests pass the suite's schema (Contract addition B6).
import { PrismaPg } from '@prisma/adapter-pg';
import { PrismaClient } from './generated/client';

export type HelloPrismaClient = PrismaClient;

export function createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient {
  const adapter = new PrismaPg({ connectionString, max: opts.max }, opts.schema === undefined ? {} : { schema: opts.schema });
  return new PrismaClient({ adapter });
}
```

`v2/services/hello/src/adapters/outbound/persistence/greeting-repository.pg.ts`:

```ts
// GreetingRepository on PostgreSQL (contracts §9.3 "<name>.pg.ts"): the only importer of the generated client besides
// prisma-client.ts (spec §13.2 rule 5). Runs inside the caller's transaction: txOf opens the PrismaUnitOfWork handle.
import { txOf } from '@jeeta/persistence-pg';
import type { TxHandle } from '@jeeta/persistence';
import type { Prisma } from './generated/client';
import type { Greeting } from '../../../domain/greeting';
import type { GreetingRepository } from '../../../application/ports/greeting-repository.port';

type Tx = Prisma.TransactionClient;

export class GreetingRepositoryPg implements GreetingRepository {
  async findById(tx: TxHandle, tenantId: string, id: string): Promise<Greeting | null> {
    const row = await txOf<Tx>(tx).greeting.findUnique({ where: { tenantId_id: { tenantId, id } } });
    return row === null ? null : { ...row };
  }
  async save(tx: TxHandle, g: Greeting): Promise<void> {
    await txOf<Tx>(tx).greeting.upsert({
      where: { tenantId_id: { tenantId: g.tenantId, id: g.id } },
      create: { tenantId: g.tenantId, id: g.id, conversationId: g.conversationId, text: g.text, archivedAt: g.archivedAt, createdAt: g.createdAt },
      update: { conversationId: g.conversationId, text: g.text, archivedAt: g.archivedAt },
    });
  }
  async deleteByConversations(tx: TxHandle, tenantId: string, conversationIds: readonly string[]): Promise<number> {
    if (conversationIds.length === 0) return 0;
    const { count } = await txOf<Tx>(tx).greeting.deleteMany({ where: { tenantId, conversationId: { in: [...conversationIds] } } });
    return count;
  }
  async isErasureHeld(tx: TxHandle, tenantId: string, erasureId: string): Promise<boolean> {
    return (await txOf<Tx>(tx).erasureHold.findUnique({ where: { tenantId_erasureId: { tenantId, erasureId } } })) !== null;
  }
}
```

In `v2/tsconfig.build.json`, replace

```json
    { "path": "deploy/nats/tsconfig.build.json" }
  ]
```

with

```json
    { "path": "deploy/nats/tsconfig.build.json" },
    { "path": "services/hello/tsconfig.build.json" }
  ]
```

Run: `pnpm --filter @jeeta/hello test`

Expected: `Tests: 10 passed, 10 total`.

Run: `pnpm --filter @jeeta/hello test:contract test/contracts/greeting-repository.pg.contract.spec.ts`

Expected: `Tests: 8 passed, 8 total`: the four repository cases on the fake and on PostgreSQL — save / find by tenant and id / update in place, delete the listed conversations of one tenant only with the count, a rolled-back transaction leaving no greeting, a hold reported for its tenant and erasure only.

Run: `pnpm build && pnpm typecheck && pnpm lint && pnpm arch`

Expected: silent gates; `✔ no dependency violations found (…)`.

- [ ] **Step 3: Commit**

```bash
cd ..
git add v2/tsconfig.build.json v2/services/hello
git commit -m "feat(v2-hello): erasure and archive use cases on ports with a fake and one repository suite"
cd v2
```

---

### Task 16: Template adapters and composition — supervision, and the end-to-end proof (exactly once across SIGKILL, dead letter + redrive, idempotent command, readiness, shutdown)

This task makes the template a running service and proves the plan's goal on it. Composition follows the order of contracts §3.5 exactly: `loadConfig` → logger → `SystemClock`, `RealScheduler`, `UuidV7Generator` → `GracefulShutdown` → `ClockStepDetector` + `HealthRegistry` → Prisma client → `createNatsBus(...).start()` (never awaited) → `registerStandardChecks` → adapters, use cases, handlers (`bus.handle`, `bus.consume(..., { gate: dbUp })`, `bus.serveDlqRedrive()`) → `OutboxRelay` → `ProcessWatchdog` (loops: the relay and the heartbeat; dependencies: NATS with `probeFreshConnection`, Postgres with `probeFreshPg`) → `HeartbeatPublisher` (fed by `registry.evaluateAll`) → `bootstrapService`. Shutdown phases: stop intake (bus subscriptions, heartbeat) → drain (relay) → close (bus, Prisma, health samplers, HTTP).

**Supervision (PLAN-RULES 7).** The template publishes on `v2.sys.hb.agent` every 1 000 ms `{ service: 'agent', instance: SERVICE_INSTANCE ?? '<hostname>:<pid>', version: APP_VERSION, startedAt, seq (from 0), at, checks }` with the checks `agent.db` (`dbLatencyMs`; down with the sample's error code, e.g. `SAMPLE_FAILED` or `TIMEOUT`, when Postgres does not answer), `agent.bus` (down `BUS_DISCONNECTED`), `agent.outbox` (`outboxPending`, `outboxOldestAgeMs`; down past 60 s) and `agent.clock-step` (down `CLOCK_STEP`); `/health/live` answers from the watchdog's main-loop stamp, `/health/ready` is 503 with the same body while a readiness check (`agent.db`, `agent.bus`) is down; the consumer stops pulling while `agent.db` is not up (the gate), so a database outage spends no deliveries.

**The seam.** `HELLO_TEST_ACK_DELAY_MS` (default 0) holds a handled event between its commit and its ack, so the test can SIGKILL the process inside that window (Contract addition H1). Adapters map the outside world onto the use cases and nothing else: a refusal that is retriable becomes `RetriableEventError` (nak), any other a `PermanentEventError` carrying the code (`TEMPLATE_HOLD` lands in `DlqRecord.detailCode`); a domain error code that is not a registered `ErrorCode` never crosses the wire as itself (`COMMON_INTERNAL`).

**Files:**
- Create: `v2/services/hello/src/adapters/inbound/bus/{agent--conversation.consumer.ts,delete-knowledge-doc.handler.ts}`
- Create: `v2/services/hello/src/composition/{config.ts,app.module.ts,wiring.ts,main.ts}`
- Test: `v2/services/hello/src/adapters/inbound/bus/inbound.spec.ts`, `v2/services/hello/test/hello.e2e.contract.spec.ts`

**Interfaces:**
- Consumes: Task 3 / 11 — `@jeeta/platform` (all of §3.5); Task 9 / 10 — `createNatsBus`, `HeartbeatPublisher`, `OutboxRelay`; Task 8 — `PgOutboxStore`, `OutboxEventSink`, `PrismaUnitOfWork`, `PgConsumedEvents`, `PgProcessedCommands`, `PgAuditLog`, `pgPing`, `probeFreshPg`, `migrateUp`; Task 4 — `EventHandler`, `RpcHandler`, `RetriableEventError`, `PermanentEventError`; plan 01a — `ErrorCodeSchema`, `AppError`.
- Produces: `HelloEnvSchema` (`BaseEnvSchema` + `DatabaseEnvSchema` + `HTTP_PORT` default 4199 + `HELLO_TEST_ACK_DELAY_MS` 0–20000, default 0), `readHelloConfig(env?)`; `configureHelloApp(config: HelloEnv, overrides?: { clock?; scheduler?; ids?; logSink?; exit?; prismaSchema? }): HelloRuntime` with `HelloRuntime { logger; bus; registry; shutdown; listen(): Promise<INestApplication> }` (contracts §9.3 `configure<Svc>App`).
- Produces: `agentConversationConsumer(deps: { erase }): EventHandler`, `deleteKnowledgeDocHandler(deps: { archive }): RpcHandler<'v2.agent.cmd.delete-knowledge-doc'>`, `toAppError(e: DomainError): AppError`; `dist/composition/main.js` (the image `CMD`).

- [ ] **Step 1: Write the failing tests**

`v2/services/hello/src/adapters/inbound/bus/inbound.spec.ts`:

```ts
import { DEFAULT_TENANT_ID, makeEvent, makeRequest } from '@jeeta/contracts';
import { FakeClock, SequenceIdGenerator, domainError, err, ok } from '@jeeta/kernel';
import { PermanentEventError, RetriableEventError, type DeliveryMeta } from '@jeeta/bus';
import type { EraseConversationsUseCase } from '../../../application/use-cases/erase-conversations.use-case';
import type { ArchiveGreetingUseCase } from '../../../application/use-cases/archive-greeting.use-case';
import { agentConversationConsumer } from './agent--conversation.consumer';
import { deleteKnowledgeDocHandler, toAppError } from './delete-knowledge-doc.handler';

const clock = new FakeClock();
const ids = new SequenceIdGenerator(clock);
const meta: DeliveryMeta = { consumer: 'agent--conversation', stream: 'V2_CONVERSATION', streamSeq: 7, subject: 'v2.conversation.evt.contact-erased.v1', deliveryCount: 1, redrive: false };
const erased = makeEvent('conversation.contact-erased', {
  erasureId: ids.next(), contactId: ids.next(), channelAccountId: ids.next(), channel: 'EMAIL', mergedContactIds: [], conversationIds: [],
  inboundLedgerRefs: [], requestedAt: clock.wallNowIso(), reapplied: false,
}, { id: ids.next(), occurredAt: clock.wallNowIso(), tenantId: DEFAULT_TENANT_ID, correlationId: ids.next(), causationId: null, actor: { kind: 'service', id: 'conversation' } });

describe('agent--conversation consumer adapter', () => {
  const consumer = (result: Awaited<ReturnType<EraseConversationsUseCase['execute']>>) => {
    const calls: unknown[] = [];
    const erase = { execute: (input: unknown, ctx: unknown) => { calls.push([input, ctx]); return Promise.resolve(result); } } as unknown as EraseConversationsUseCase;
    return { calls, handler: agentConversationConsumer({ erase }) };
  };
  it('passes the inbox key of the delivery and acks; a duplicate is a skip; other subjects are skipped', async () => {
    const c = consumer(ok({ kind: 'erased', deleted: 2 }));
    await expect(c.handler(erased, meta)).resolves.toBeUndefined();
    expect(c.calls[0]).toEqual([erased.data, expect.objectContaining({ causationId: erased.id, dedupe: { tenantId: DEFAULT_TENANT_ID, consumer: 'agent--conversation', eventId: erased.id, eventType: 'conversation.contact-erased' } })]);
    await expect(consumer(ok({ kind: 'duplicate' })).handler(erased, meta)).resolves.toBe('skip');
    const other = { ...erased, type: 'conversation.turn-settled' } as never;
    await expect(consumer(ok({ kind: 'duplicate' })).handler(other, meta)).resolves.toBe('skip');
  });
  it('classifies refusals: retriable → RetriableEventError, otherwise PermanentEventError with the code', async () => {
    await expect(consumer(err(domainError('COMMON_DB_UNAVAILABLE', 'db', { retriable: true }))).handler(erased, meta)).rejects.toBeInstanceOf(RetriableEventError);
    await expect(consumer(err(domainError('TEMPLATE_HOLD', 'held'))).handler(erased, meta)).rejects.toEqual(expect.objectContaining({ name: 'PermanentEventError', code: 'TEMPLATE_HOLD' }));
    expect(new PermanentEventError('TEMPLATE_HOLD', 'x').code).toBe('TEMPLATE_HOLD');
  });
});

describe('delete-knowledge-doc handler adapter', () => {
  const request = makeRequest('v2.agent.cmd.delete-knowledge-doc', { docId: '01900000-0000-7000-8000-00000000a001' }, {
    id: ids.next(), occurredAt: clock.wallNowIso(), tenantId: DEFAULT_TENANT_ID, correlationId: ids.next(), causationId: null,
    actor: { kind: 'operator', id: '01900000-0000-7000-8000-0000000000aa', stepUpAt: 1_790_000_000 }, idempotencyKey: ids.next(), deadlineAt: clock.wallNowIso(),
  });
  const command = { subject: 'v2.agent.cmd.delete-knowledge-doc', idempotencyKey: 'k', requestHash: 'h' };
  it('maps the call onto the use case and its errors onto registered codes', async () => {
    const seen: unknown[] = [];
    const archive = { execute: (input: unknown) => { seen.push(input); return Promise.resolve(ok({ deleted: true as const })); } } as unknown as ArchiveGreetingUseCase;
    const handler = deleteKnowledgeDocHandler({ archive });
    expect(await handler(request, { command, stepUpAt: 1_790_000_000 })).toEqual({ ok: true, value: { deleted: true } });
    expect(seen).toEqual([{ docId: '01900000-0000-7000-8000-00000000a001', command, stepUpAt: 1_790_000_000 }]);
    const noKey = await handler(request, { command: null, stepUpAt: null });
    expect(!noKey.ok && noKey.error.code).toBe('COMMON_VALIDATION_FAILED');
    expect(toAppError(domainError('AGENT_KNOWLEDGE_DOC_NOT_FOUND', 'x')).code).toBe('AGENT_KNOWLEDGE_DOC_NOT_FOUND');
    expect(toAppError(domainError('TEMPLATE_HOLD', 'x'))).toMatchObject({ code: 'COMMON_INTERNAL', retriable: true });
  });
});
```

`v2/services/hello/test/hello.e2e.contract.spec.ts`:

```ts
// The service template end to end (plan 01b): the BUILT service (`pnpm build` first) as a child process against real
// PostgreSQL 16 and NATS JetStream with the generated permissions, driven by test buses playing conversation, monitor
// and gateway. Proves: 1 Hz heartbeat with the standard checks; an idempotent step-up command; a dead letter and its
// redrive; exactly-once across SIGKILL between commit and ack; readiness following the database; SIGTERM → exit 0.
import { spawn, type ChildProcess } from 'node:child_process';
import { chmodSync, mkdtempSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { Client } from 'pg';
import { DEFAULT_TENANT_ID, makeEvent, makeRequest, type Actor, type DlqRecord, type EventData, type EventEnvelope, type Heartbeat, type RpcRequest, type RpcSubject, type ServiceName } from '@jeeta/contracts';
import { RealScheduler, SystemClock, UuidV7Generator } from '@jeeta/kernel';
import { createNatsBus, type NatsMessageBus } from '@jeeta/bus-nats';
import { migrateUp } from '@jeeta/persistence-pg';
import { removeTestContainers, requireDocker, startNats, startPostgres, type NatsContainer, type PgContainer } from '@jeeta/test-kit';

const SERVICE_DIR = path.join(__dirname, '..');
const MAIN = path.join(SERVICE_DIR, 'dist', 'composition', 'main.js');
const SEED_GREETING = '01900000-0000-7000-8000-00000000a001';
const T = DEFAULT_TENANT_ID;
const clock = new SystemClock();
const ids = new UuidV7Generator(clock);
const silent = { debug: () => undefined, info: () => undefined, warn: () => undefined, error: () => undefined };
const until = async (what: string, cond: () => boolean | Promise<boolean>, ms = 20_000): Promise<void> => {
  const end = Date.now() + ms;
  while (!(await cond())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 100));
  }
};
const freePort = (): Promise<number> => new Promise((resolve, reject) => {
  const s = createServer();
  s.listen(0, '127.0.0.1', () => { const a = s.address(); s.close(() => (typeof a === 'object' && a !== null ? resolve(a.port) : reject(new Error('no port')))); });
});
const secretFile = (dir: string, name: string, content: string | Uint8Array): string => {
  const file = path.join(dir, name);
  writeFileSync(file, content);
  chmodSync(file, 0o400);
  return file;
};

class ServiceProcess {
  readonly lines: string[] = [];
  readonly exited: Promise<number | null>;
  private readonly child: ChildProcess;
  constructor(env: NodeJS.ProcessEnv) {
    this.child = spawn(process.execPath, [MAIN], { env, stdio: ['ignore', 'pipe', 'pipe'] });
    const collect = (chunk: Buffer): void => { for (const l of chunk.toString('utf8').split('\n')) if (l !== '') this.lines.push(l); };
    this.child.stdout?.on('data', collect);
    this.child.stderr?.on('data', collect);
    this.exited = new Promise((resolve) => { this.child.on('exit', (code) => resolve(code)); });
  }
  logged(msg: string, fields: Record<string, unknown> = {}): boolean {
    return this.lines.some((l) => {
      try {
        const o = JSON.parse(l) as Record<string, unknown>;
        return o['msg'] === msg && Object.entries(fields).every(([k, v]) => o[k] === v);
      } catch { return false; }
    });
  }
  kill(signal: NodeJS.Signals): void { this.child.kill(signal); }
}

let pg: PgContainer;
let nats: NatsContainer;
let db: Client;
let baseEnv: NodeJS.ProcessEnv;
let httpUrl: string;
const buses: NatsMessageBus[] = [];
const bus = async (service: ServiceName): Promise<NatsMessageBus> => {
  const b = createNatsBus({ service, instance: `test:${service}`, servers: nats.url, nkeySeed: nats.seeds[service], tenantId: T, clock, ids, scheduler: new RealScheduler(), logger: silent });
  b.start();
  await b.firstConnect();
  buses.push(b);
  return b;
};
const request = <S extends RpcSubject>(subject: S, data: RpcRequest<S>, actor: Actor, key: string | null) => makeRequest(subject, data, {
  id: ids.next(), occurredAt: clock.wallNowIso(), tenantId: T, correlationId: ids.next(), causationId: null, actor,
  idempotencyKey: key, deadlineAt: new Date(Date.now() + 10_000).toISOString(),
});
const operator = (stepUpAgoSec: number): Actor => ({ kind: 'operator', id: '01900000-0000-7000-8000-0000000000aa', stepUpAt: Math.floor(Date.now() / 1000) - stepUpAgoSec });
const contactErased = (erasureId: string, conversationIds: string[]): EventEnvelope<'conversation.contact-erased'> => makeEvent('conversation.contact-erased', {
  erasureId, contactId: ids.next(), channelAccountId: ids.next(), channel: 'EMAIL', mergedContactIds: [], conversationIds,
  inboundLedgerRefs: [], requestedAt: clock.wallNowIso(), reapplied: false,
}, { id: ids.next(), occurredAt: clock.wallNowIso(), tenantId: T, correlationId: ids.next(), causationId: null, actor: { kind: 'service', id: 'conversation' } });
const count = async (sql: string, values: unknown[]): Promise<number> => (await db.query<{ n: number }>(`SELECT count(*)::int AS n FROM ${sql}`, values)).rows[0]?.n ?? -1;
const addGreetings = async (conversationId: string, n: number): Promise<void> => {
  for (let i = 0; i < n; i += 1) {
    await db.query(`INSERT INTO "greetings" ("tenantId","id","conversationId","text","createdAt") VALUES ($1,$2,$3,'merhaba',now())`, [T, ids.next(), conversationId]);
  }
};

let conversation: NatsMessageBus;
let monitor: NatsMessageBus;
let gateway: NatsMessageBus;
const completed: Array<EventEnvelope<'agent.erasure-completed', EventData<'agent.erasure-completed'>>> = [];
const deadLetters: DlqRecord[] = [];
const beats: Heartbeat[] = [];
let service: ServiceProcess;
const start = (env: NodeJS.ProcessEnv = {}): ServiceProcess => new ServiceProcess({ ...baseEnv, ...env });
const ready = (): Promise<boolean> => fetch(`${httpUrl}/health/ready`).then((r) => r.status === 200, () => false);

beforeAll(async () => {
  await requireDocker();
  [pg, nats] = await Promise.all([startPostgres(), startNats()]);
  const admin = new Client({ connectionString: pg.adminUrl });
  await admin.connect();
  await admin.query('CREATE DATABASE "v2_hello"');
  await admin.end();
  const url = new URL(pg.adminUrl);
  url.pathname = '/v2_hello';
  await migrateUp({ serviceDir: SERVICE_DIR, env: { DATABASE_URL: url.toString() } });
  db = new Client({ connectionString: url.toString() });
  await db.connect();
  const dir = mkdtempSync(path.join(tmpdir(), 'jeeta-hello-'));
  const port = await freePort();
  httpUrl = `http://127.0.0.1:${port}`;
  baseEnv = {
    PATH: process.env['PATH'], NODE_ENV: 'test', LOG_LEVEL: 'info', APP_VERSION: '0.0.0-e2e', HTTP_HOST: '127.0.0.1', HTTP_PORT: String(port),
    NATS_URL: nats.url, NATS_NKEY_SEED_FILE: secretFile(dir, 'nats_seed', nats.seeds.agent), DATABASE_URL_FILE: secretFile(dir, 'database_url', url.toString()),
  };
  [conversation, monitor, gateway] = await Promise.all([bus('conversation'), bus('monitor'), bus('gateway')]);
  await conversation.consume('conversation--agent', (e) => { completed.push(e as EventEnvelope<'agent.erasure-completed', EventData<'agent.erasure-completed'>>); return Promise.resolve(); });
  await monitor.consumeDeadLetters((r) => { deadLetters.push(r); return Promise.resolve(); });
  await monitor.subscribeHeartbeats((h) => { if (h.service === 'agent') beats.push(h); });
  service = start();
  await until('the service to become ready', ready, 60_000);
});
afterAll(async () => {
  service.kill('SIGKILL');
  for (const b of buses) await b.close();
  await db.end();
  await removeTestContainers();
});

it('beats at 1 Hz with the standard checks, and serves /health/live and /health/ready', async () => {
  const from = beats.length;
  await until('five heartbeats', () => beats.length >= from + 5, 10_000);
  const run = beats.slice(from, from + 5);
  for (const [i, h] of run.entries()) {
    if (i === 0) continue;
    const prev = run[i - 1] as Heartbeat;
    expect(h.seq).toBe(prev.seq + 1);
    expect(Math.abs(Date.parse(h.at) - Date.parse(prev.at) - 1000)).toBeLessThan(250);
  }
  const states = Object.fromEntries((run.at(-1) as Heartbeat).checks.map((c) => [c.name, c.state]));
  expect(states).toEqual(expect.objectContaining({ 'agent.db': 'up', 'agent.bus': 'up', 'agent.outbox': 'up', 'agent.clock-step': 'up' }));
  const live = await fetch(`${httpUrl}/health/live`);
  expect([live.status, ((await live.json()) as { status: string }).status]).toEqual([200, 'ok']);
  expect((await fetch(`${httpUrl}/health/ready`)).status).toBe(200);
});

it('an operator command runs once: the same key replays the stored reply; a stale step-up and an unknown id are refused', async () => {
  const key = ids.next();
  const call = () => gateway.request('v2.agent.cmd.delete-knowledge-doc', request('v2.agent.cmd.delete-knowledge-doc', { docId: SEED_GREETING }, operator(5), key));
  expect(await call()).toEqual({ ok: true, value: { deleted: true } });
  expect(await call()).toEqual({ ok: true, value: { deleted: true } });
  expect(await count(`"processed_commands" WHERE "idempotencyKey" = $1`, [key])).toBe(1);
  expect(await count(`"audit_log" WHERE "action" = 'GREETING_ARCHIVED' AND "targetId" = $1`, [SEED_GREETING])).toBe(1);
  expect(await count(`"greetings" WHERE "id" = $1 AND "archivedAt" IS NOT NULL`, [SEED_GREETING])).toBe(1);
  const stale = await gateway.request('v2.agent.cmd.delete-knowledge-doc', request('v2.agent.cmd.delete-knowledge-doc', { docId: SEED_GREETING }, operator(400), ids.next()));
  expect(!stale.ok && stale.error.code).toBe('STEP_UP_REQUIRED');
  const missing = await gateway.request('v2.agent.cmd.delete-knowledge-doc', request('v2.agent.cmd.delete-knowledge-doc', { docId: ids.next() }, operator(5), ids.next()));
  expect(!missing.ok && missing.error.code).toBe('AGENT_KNOWLEDGE_DOC_NOT_FOUND');
});

it('a held erasure is dead-lettered with metadata only; after the hold is lifted the redrive runs it once', async () => {
  const erasureId = ids.next();
  const conversationId = ids.next();
  await addGreetings(conversationId, 1);
  await db.query(`INSERT INTO "erasure_holds" ("tenantId","erasureId") VALUES ($1,$2)`, [T, erasureId]);
  const ack = await conversation.publishEvent(contactErased(erasureId, [conversationId]));
  await until('the dead letter', () => deadLetters.some((r) => r.seq === ack.seq));
  expect(deadLetters.find((r) => r.seq === ack.seq)).toEqual({
    source: 'runner', service: 'agent', consumer: 'agent--conversation', stream: 'V2_CONVERSATION', seq: ack.seq,
    subject: 'v2.conversation.evt.contact-erased.v1', errorCode: 'PERMANENT', detailCode: 'TEMPLATE_HOLD', deliveryCount: 1,
    failedAt: expect.any(String) as unknown,
  });
  expect(await count(`"greetings" WHERE "conversationId" = $1`, [conversationId])).toBe(1);
  await db.query(`DELETE FROM "erasure_holds" WHERE "tenantId" = $1 AND "erasureId" = $2`, [T, erasureId]);
  const redrive = () => monitor.request('v2.agent.cmd.dlq-redrive', request('v2.agent.cmd.dlq-redrive', { stream: 'V2_CONVERSATION', seq: ack.seq }, { kind: 'system', id: 'monitor:dlq' }, ids.next()));
  expect(await redrive()).toEqual({ ok: true, value: { outcome: 'REDRIVEN', errorCode: null, detailCode: null } });
  expect(await redrive()).toEqual({ ok: true, value: { outcome: 'ALREADY_PROCESSED', errorCode: null, detailCode: null } });
  expect(await count(`"greetings" WHERE "conversationId" = $1`, [conversationId])).toBe(0);
  await until('agent.erasure-completed', () => completed.some((e) => e.data.erasureId === erasureId));
  expect(completed.filter((e) => e.data.erasureId === erasureId).map((e) => e.data.deletedAttempts)).toEqual([1]);
});

it('exactly once across a SIGKILL between the commit and the ack', async () => {
  service.kill('SIGTERM');
  expect(await service.exited).toBe(0);
  service = start({ HELLO_TEST_ACK_DELAY_MS: '15000' });
  await until('the delayed service to become ready', ready, 60_000);
  const erasureId = ids.next();
  const conversationId = ids.next();
  await addGreetings(conversationId, 2);
  const event = contactErased(erasureId, [conversationId]);
  await conversation.publishEvent(event);
  await until('the erasure commit', async () => (await count(`"audit_log" WHERE "action" = 'ERASURE_APPLIED' AND "targetId" = $1`, [erasureId])) === 1);
  service.kill('SIGKILL');
  expect(await service.exited).toBeNull();
  service = start();
  // ack_wait (30 s, contracts §5.3) passes, JetStream redelivers, the inbox answers duplicate, the runner acks
  await until('the redelivery to be skipped', () => service.logged('event skipped', { consumer: 'agent--conversation', deliveryCount: 2 }), 90_000);
  await until('agent.erasure-completed', () => completed.some((e) => e.data.erasureId === erasureId), 30_000);
  await new Promise((r) => setTimeout(r, 3000));
  expect(completed.filter((e) => e.data.erasureId === erasureId).map((e) => e.data.deletedAttempts)).toEqual([2]);
  expect(await count(`"audit_log" WHERE "action" = 'ERASURE_APPLIED' AND "targetId" = $1`, [erasureId])).toBe(1);
  expect(await count(`"consumed_events" WHERE "eventId" = $1`, [event.id])).toBe(1);
  expect(await count(`"outbox" WHERE "type" = 'agent.erasure-completed' AND "envelope"->'data'->>'erasureId' = $1`, [erasureId])).toBe(1);
});

it('readiness follows the database: 503 with agent.db down while it refuses connections, 200 again after; liveness stays 200', async () => {
  const mine = (await db.query<{ pid: number }>('SELECT pg_backend_pid() AS pid')).rows[0]?.pid;
  const admin = new Client({ connectionString: pg.adminUrl });
  await admin.connect();
  try {
    await admin.query(`ALTER DATABASE "v2_hello" ALLOW_CONNECTIONS false`);
    await admin.query(`SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = 'v2_hello' AND pid <> $1`, [mine]);
    await until('not ready', async () => !(await ready()), 15_000);
    const body = (await (await fetch(`${httpUrl}/health/ready`)).json()) as { status: string; checks: Array<{ name: string; state: string }> };
    expect(body.status).toBe('not-ready');
    expect(body.checks.find((c) => c.name === 'agent.db')?.state).toBe('down');
    expect((await fetch(`${httpUrl}/health/live`)).status).toBe(200);
  } finally {
    await admin.query(`ALTER DATABASE "v2_hello" ALLOW_CONNECTIONS true`);
    await admin.end();
  }
  await until('ready again', ready, 20_000);
});

it('SIGTERM stops intake, drains and exits 0 within the budget', async () => {
  const t0 = Date.now();
  service.kill('SIGTERM');
  expect(await service.exited).toBe(0);
  expect(Date.now() - t0).toBeLessThan(20_000);
  expect(service.logged('shutdown complete', { exitCode: 0 })).toBe(true);
});
```

Run: `pnpm --filter @jeeta/hello test`

Expected: FAIL: `Cannot find module './agent--conversation.consumer' from 'src/adapters/inbound/bus/inbound.spec.ts'`.

- [ ] **Step 2: Implement the inbound adapters and the composition root**

`v2/services/hello/src/adapters/inbound/bus/agent--conversation.consumer.ts`:

```ts
// Inbound adapter of the durable consumer agent--conversation (contracts §5.3): conversation.contact-erased runs the
// erasure; the consumer's other subjects are not the template's business and are acked without work ('skip').
// A refusal is classified for the runner (spec §6.3): retriable → RetriableEventError (nak with NAK_DELAYS_MS),
// anything else → PermanentEventError (dead-lettered at once, its code in DlqRecord.detailCode).
import type { EventData } from '@jeeta/contracts';
import { PermanentEventError, RetriableEventError, type EventHandler } from '@jeeta/bus';
import type { EraseConversationsUseCase } from '../../../application/use-cases/erase-conversations.use-case';

export function agentConversationConsumer(deps: { erase: EraseConversationsUseCase }): EventHandler {
  return async (event, meta) => {
    if (event.type !== 'conversation.contact-erased') return 'skip';
    const r = await deps.erase.execute(event.data as EventData<'conversation.contact-erased'>, {
      tenantId: event.tenantId, actor: event.actor, correlationId: event.correlationId, causationId: event.id,
      dedupe: { tenantId: event.tenantId, consumer: meta.consumer, eventId: event.id, eventType: event.type },
    });
    if (r.ok) return r.value.kind === 'duplicate' ? 'skip' : undefined;
    if (r.error.retriable) throw new RetriableEventError(r.error.code, r.error.message);
    throw new PermanentEventError(r.error.code, r.error.message);
  };
}
```

`v2/services/hello/src/adapters/inbound/bus/delete-knowledge-doc.handler.ts`:

```ts
// Inbound adapter of v2.agent.cmd.delete-knowledge-doc (contracts §5.2 RPC row: gateway → agent, operator, step-up
// 'always', idempotency processed_commands). Admission (schema, caller, tenant, deadline, step-up) already ran in the
// bus (§3.3 admitRequest); the handler maps the request onto the use case and its DomainError onto the AppError wire.
import { ErrorCodeSchema, type AppError } from '@jeeta/contracts';
import { domainError, err, ok, type DomainError } from '@jeeta/kernel';
import type { RpcHandler } from '@jeeta/bus';
import type { ArchiveGreetingUseCase } from '../../../application/use-cases/archive-greeting.use-case';

/** A domain error whose code is not a registered ErrorCode never crosses the wire as itself (contracts §1.6). */
export function toAppError(e: DomainError): AppError {
  const code = ErrorCodeSchema.safeParse(e.code);
  return code.success ? { ...e, code: code.data } : domainError('COMMON_INTERNAL', `unregistered error code ${e.code}`, { retriable: true });
}

export function deleteKnowledgeDocHandler(deps: { archive: ArchiveGreetingUseCase }): RpcHandler<'v2.agent.cmd.delete-knowledge-doc'> {
  return async (request, call) => {
    if (call.command === null) return err(domainError('COMMON_VALIDATION_FAILED', 'an idempotency key is required'));
    const r = await deps.archive.execute(
      { docId: request.data.docId, command: call.command, stepUpAt: call.stepUpAt },
      { tenantId: request.tenantId, actor: request.actor, correlationId: request.correlationId, causationId: request.id },
    );
    return r.ok ? ok(r.value) : err(toAppError(r.error));
  };
}
```

`v2/services/hello/src/composition/config.ts`:

```ts
// The template's env schema (contracts §3.5 rule: z.object({ ...BaseEnvSchema.shape, ...DatabaseEnvSchema.shape, own })).
// The only process.env reader of the service is loadConfig (spec §6.1).
import { z } from 'zod';
import { BaseEnvSchema, DatabaseEnvSchema, loadConfig } from '@jeeta/platform';

export const HelloEnvSchema = z.object({
  ...BaseEnvSchema.shape,
  ...DatabaseEnvSchema.shape,
  /** Not in TCP_PORTS: the template never runs beside the real agent (4150), so it takes a port of its own. */
  HTTP_PORT: z.coerce.number().int().default(4199),
  /** Test seam of the exactly-once proof: a handled event waits this long between its commit and its ack, so a
   *  test can SIGKILL the process in that window. 0 (the default) in every real run. */
  HELLO_TEST_ACK_DELAY_MS: z.coerce.number().int().min(0).max(20000).default(0),
});
export type HelloEnv = z.output<typeof HelloEnvSchema>;

export function readHelloConfig(env: Record<string, string | undefined> = process.env): HelloEnv {
  return loadConfig(HelloEnvSchema, env);
}
```

`v2/services/hello/src/composition/app.module.ts`:

```ts
// The Nest root module: the platform edge only (/health/live, /health/ready, /metrics). The template serves no other
// HTTP route; its work arrives over the bus.
import { Module, type DynamicModule, type Type } from '@nestjs/common';

export function helloAppModule(platform: DynamicModule): Type<unknown> {
  @Module({ imports: [platform] })
  class HelloAppModule {}
  return HelloAppModule;
}
```

`v2/services/hello/src/composition/wiring.ts`:

```ts
// configureHelloApp (contracts §9.3 "wiring.ts"): the one place that builds the service, in the composition order of
// contracts §3.5, used by main.ts and by tests. It binds the registered `agent` identity (Plan 01b decision: the
// closed registries name seven services; the template never runs beside the real agent).
import { hostname } from 'node:os';
import type { INestApplication } from '@nestjs/common';
import { RealScheduler, SystemClock, UuidV7Generator, type Clock, type IdGenerator, type Scheduler } from '@jeeta/kernel';
import type { BusSubscription, EventHandler } from '@jeeta/bus';
import { HeartbeatPublisher, OutboxRelay, createNatsBus, type NatsMessageBus } from '@jeeta/bus-nats';
import {
  OutboxEventSink, PgAuditLog, PgConsumedEvents, PgOutboxStore, PgProcessedCommands, PrismaUnitOfWork, pgPing, probeFreshPg,
} from '@jeeta/persistence-pg';
import {
  ClockStepDetector, GracefulShutdown, HealthRegistry, MetricsRegistry, PlatformModule, ProcessWatchdog, bootstrapService,
  createLogger, readSecretFile, readSecretFileBytes, registerStandardChecks, runWithContext, type Logger,
} from '@jeeta/platform';
import { createPrismaClient } from '../adapters/outbound/persistence/prisma-client';
import { GreetingRepositoryPg } from '../adapters/outbound/persistence/greeting-repository.pg';
import { agentConversationConsumer } from '../adapters/inbound/bus/agent--conversation.consumer';
import { deleteKnowledgeDocHandler } from '../adapters/inbound/bus/delete-knowledge-doc.handler';
import { ArchiveGreetingUseCase } from '../application/use-cases/archive-greeting.use-case';
import { EraseConversationsUseCase } from '../application/use-cases/erase-conversations.use-case';
import { helloAppModule } from './app.module';
import type { HelloEnv } from './config';

const SERVICE = 'agent' as const;

export interface HelloOverrides {
  clock?: Clock;
  scheduler?: Scheduler;
  ids?: IdGenerator;
  logSink?: (line: string) => void;
  exit?: (code: number) => never;
  /** Binds the Prisma model queries to one schema (a test schema of createTestSchema); production uses the default. */
  prismaSchema?: string;
}

export interface HelloRuntime {
  readonly logger: Logger;
  readonly bus: NatsMessageBus;
  readonly registry: HealthRegistry;
  readonly shutdown: GracefulShutdown;
  /** Starts the samplers, loops and heartbeat, then listens on HTTP_HOST:HTTP_PORT (contracts §3.5 last step). */
  listen(): Promise<INestApplication>;
}

/** Holds a handled event between its commit and its ack (HELLO_TEST_ACK_DELAY_MS); identity when 0. */
function withAckDelay(handler: EventHandler, delayMs: number, scheduler: Scheduler): EventHandler {
  if (delayMs === 0) return handler;
  return async (event, meta) => {
    const out = await handler(event, meta);
    await new Promise<void>((resolve) => { scheduler.setTimeout(resolve, delayMs); });
    return out;
  };
}

export function configureHelloApp(config: HelloEnv, overrides: HelloOverrides = {}): HelloRuntime {
  // logger → clock, scheduler, ids → shutdown → clock-step + registry
  const logger = createLogger({ service: SERVICE, version: config.APP_VERSION, level: config.LOG_LEVEL, ...(overrides.logSink ? { sink: overrides.logSink } : {}) });
  const clock = overrides.clock ?? new SystemClock();
  const scheduler = overrides.scheduler ?? new RealScheduler();
  const ids = overrides.ids ?? new UuidV7Generator(clock);
  const instance = config.SERVICE_INSTANCE ?? `${hostname()}:${process.pid}`;
  const startedAt = clock.wallNow();
  const shutdown = new GracefulShutdown({ service: SERVICE, logger, ...(overrides.exit ? { exit: overrides.exit } : {}) });
  const clockStep = new ClockStepDetector({ clock, scheduler });
  const registry = new HealthRegistry({ service: SERVICE, clock, scheduler, clockStep });
  const metrics = new MetricsRegistry(SERVICE);

  // Prisma client → bus (started, never awaited: the service waits for its connections, spec §6.4)
  const databaseUrl = readSecretFile(config.DATABASE_URL_FILE);
  const prisma = createPrismaClient(databaseUrl, { max: config.DB_POOL_MAX, ...(overrides.prismaSchema ? { schema: overrides.prismaSchema } : {}) });
  const bus = createNatsBus({
    service: SERVICE, instance, servers: config.NATS_URL, nkeySeed: readSecretFileBytes(config.NATS_NKEY_SEED_FILE),
    tenantId: config.TENANT_ID, clock, ids, scheduler, logger,
    runInContext: (ctx, fn) => runWithContext({ correlationId: ctx.correlationId, causationId: ctx.causationId, tenantId: ctx.tenantId, actor: ctx.actor }, fn),
  });
  bus.start();

  // standard checks
  const outbox = new PgOutboxStore(prisma);
  const { dbUp } = registerStandardChecks({
    service: SERVICE, registry, clockStep, bus,
    db: { ping: (timeoutMs) => pgPing(prisma, timeoutMs) },
    outbox: { stats: () => outbox.stats(clock.wallNow()) },
  });

  // adapters → use cases → handlers
  const consumed = new PgConsumedEvents(prisma);
  const processed = new PgProcessedCommands(prisma);
  const uow = new PrismaUnitOfWork(prisma, { consumed, processed, clock });
  const audit = new PgAuditLog(prisma);
  const greetings = new GreetingRepositoryPg();
  const relay = new OutboxRelay({ store: outbox, bus, clock, scheduler, logger });
  const events = new OutboxEventSink(outbox, { onAppended: () => relay.wake() });
  const erase = new EraseConversationsUseCase({ uow, greetings, events, audit, clock, ids });
  const archive = new ArchiveGreetingUseCase({ uow, greetings, audit, clock, ids });
  const intake: Array<Promise<BusSubscription>> = [
    bus.handle('v2.agent.cmd.delete-knowledge-doc', deleteKnowledgeDocHandler({ archive })),
    bus.consume('agent--conversation', withAckDelay(agentConversationConsumer({ erase }), config.HELLO_TEST_ACK_DELAY_MS, scheduler), { gate: dbUp }),
    bus.serveDlqRedrive(),
  ];

  // watchdog (loops + dependencies) → heartbeat
  const watchdog = new ProcessWatchdog({ logger, clock, scheduler, shutdown });
  const heartbeat = new HeartbeatPublisher({ bus, checks: () => registry.evaluateAll(), service: SERVICE, instance, version: config.APP_VERSION, startedAt, clock, scheduler });
  watchdog.registerLoop({ name: 'outbox-relay', cadenceMs: 1000, lastProgressMs: () => relay.lastProgressMs(), hasPendingWork: () => relay.hasPendingWork(), rebuild: () => relay.restart() });
  watchdog.registerLoop({ name: 'heartbeat', cadenceMs: 1000, lastProgressMs: () => heartbeat.lastProgressMs(), hasPendingWork: () => true, rebuild: () => heartbeat.restart() });
  watchdog.registerDependency({ name: 'nats', connected: () => bus.status().connected, probeFresh: (t) => bus.probeFreshConnection(t) });
  watchdog.registerDependency({ name: 'postgres', connected: () => registry.stateOf(`${SERVICE}.db`) === 'up', probeFresh: (t) => probeFreshPg(databaseUrl, t) });

  // shutdown (spec §6.4 "Kapanış"): stop intake → drain the relay → close the bus and the pool
  shutdown.register({ name: 'bus-intake', phase: 'stop-intake', run: async () => { for (const s of await Promise.all(intake)) await s.stop(); } });
  shutdown.register({ name: 'heartbeat', phase: 'stop-intake', run: () => { heartbeat.stop(); return Promise.resolve(); } });
  shutdown.register({ name: 'outbox-relay', phase: 'drain', run: () => relay.stop() });
  shutdown.register({ name: 'bus', phase: 'close', run: () => bus.close() });
  shutdown.register({ name: 'prisma', phase: 'close', run: () => prisma.$disconnect() });
  shutdown.register({ name: 'health', phase: 'close', run: async () => { clockStep.stop(); await registry.stop(); } });

  return {
    logger, bus, registry, shutdown,
    listen: async () => {
      registry.start();
      clockStep.start();
      relay.start();
      heartbeat.start();
      const platform = PlatformModule.forRoot({ service: SERVICE, version: config.APP_VERSION, startedAt, registry, metrics, watchdog });
      return bootstrapService({ service: SERVICE, appModule: helloAppModule(platform), host: config.HTTP_HOST, port: config.HTTP_PORT, logger, shutdown, watchdog });
    },
  };
}
```

`v2/services/hello/src/composition/main.ts`:

```ts
// Entry point (contracts §3.5 composition order; spec §6.4: a configuration error exits 1 with the key names only).
import 'reflect-metadata';
import { readHelloConfig } from './config';
import { configureHelloApp } from './wiring';

async function main(): Promise<void> {
  const app = configureHelloApp(readHelloConfig());
  await app.listen();
}

main().catch((e: unknown) => {
  process.stderr.write(`${JSON.stringify({ ts: new Date().toISOString(), level: 'error', service: 'agent', msg: 'start failed', error: e instanceof Error ? e.message : String(e) })}\n`);
  process.exit(1);
});
```

Run: `pnpm --filter @jeeta/hello test`

Expected: `Tests: 13 passed, 13 total`.

- [ ] **Step 3: Run the end-to-end proof on the built service**

Run: `pnpm build && pnpm --filter @jeeta/hello test:contract test/hello.e2e.contract.spec.ts`

Expected: `Tests: 6 passed, 6 total` (about 60 s): five consecutive heartbeats with `seq` +1 and gaps of 1 000 ± 250 ms and the four checks `up`; `/health/live` 200 `ok`, `/health/ready` 200; the command archived once, replayed for the same key (one `processed_commands` row, one `GREETING_ARCHIVED` audit row), refused `STEP_UP_REQUIRED` for a step-up 400 s old and `AGENT_KNOWLEDGE_DOC_NOT_FOUND` for an unknown id; a held erasure dead-lettered as `{ source: 'runner', service: 'agent', consumer: 'agent--conversation', stream: 'V2_CONVERSATION', errorCode: 'PERMANENT', detailCode: 'TEMPLATE_HOLD', deliveryCount: 1 }` with nothing deleted, then — hold removed — redriven `REDRIVEN`, again `ALREADY_PROCESSED`, the greeting gone and ONE `agent.erasure-completed` with `deletedAttempts: 1`; the SIGKILL between commit and ack (delay 15 s) followed by a restart: JetStream redelivers after `ack_wait` (30 s), the inbox answers duplicate, the runner logs `event skipped` with `deliveryCount: 2`, and there is exactly one `agent.erasure-completed` (`deletedAttempts: 2`), one `ERASURE_APPLIED` audit row, one `consumed_events` row and one outbox row; readiness 503 with `agent.db` down while the database refuses connections (liveness stays 200) and 200 again after; SIGTERM → `shutdown complete`, exit 0 in under 20 s.

Run: `pnpm typecheck && pnpm lint && pnpm arch`

Expected: silent gates; `✔ no dependency violations found (…)`.

- [ ] **Step 4: Commit**

```bash
cd ..
git add v2/services/hello
git commit -m "feat(v2-hello): bus adapters and composition with heartbeat, health and the end-to-end proof"
cd v2
```

---

### Task 17: Template images, the compose file and overlay, the env template, the development stack and the compose smoke test

Spec §12.1 (compose row), §9.7 (5 × 20 MB logs), §10.2 / T18 (secrets are files of the reading uid, mode 0400), §11.2 (migrations in a separate one-shot step the monitor sees) and contracts §9.5 (D232), §11 b.10. `deploy/compose/compose.yaml` holds the infrastructure — `postgres` (`pg_isready` healthcheck, `POSTGRES_PASSWORD_FILE` from a 0400 file of uid 70, the bootstrap pairs of Task 12 mounted read-only at `/bootstrap`), `nats` (the rendered `nats.conf`, `/healthz` healthcheck), `nats-provision` (uid 10200, `restart: "no"`, the provisioner seed as `/run/secrets/nats_seed`) — with every host path under `JEETA_ETC` (production `/etc/jeeta`) and host ports overridable for tests. `compose.template.yaml` adds `hello` and `hello-migrate` literally in the §9.5 template form (uid 10199 = 10100 + 4199 − 4100; `read_only`, `init`, `/tmp` tmpfs, `stop_grace_period` 25 s = `SHUTDOWN_BUDGET_MS` + 5 s, healthcheck on `/health/live`, `depends_on` `service_completed_successfully` for both one-shot steps). The images come from `services/hello/Dockerfile` (targets `runtime` and `migrate`, node image by digest). `deploy/env/hello.env.example` holds exactly `HelloEnvSchema`'s keys minus the two `*_FILE` keys compose sets (plan 01c's env-parity detector checks it).

`deploy/dev/stack.sh` brings the whole thing up on a development machine: it builds the three images, generates every nkey with `keygen`, renders `nats.conf`, creates the passwords and the `database_url` file, hands each secret to its uid in mode 0400 through a root container (the move Task 2 proved), starts postgres and nats, runs the template's bootstrap pair through `psql` over stdin (`\set v2_hello_password …` then `\i /bootstrap/init/010-hello.sql` — the password never appears on a command line), starts `hello` alone (`compose up -d hello`: `depends_on` brings `hello-migrate` and `nats-provision`; the `<svc>` and `<svc>-migrate` blocks the service plans append to `compose.yaml` are never started, so their images, secret files and env files need not exist and the real agent never runs beside the template) and waits until `hello` is healthy; every `${JEETA_IMAGE_<NAME>:?…}` the files name and the script does not build gets the dummy value `jeeta-v2-dev/unused:none`, so interpolation never aborts; `down` removes containers, volumes and the state. The template's `test:smoke` script runs the stack in a throw-away project with random ports and the test labels and checks the result; plan 01c's `compose-smoke` CI lane runs it (`pnpm test:smoke`).

**Files:**
- Create: `v2/services/hello/Dockerfile`, `v2/deploy/compose/compose.yaml`, `v2/deploy/compose/compose.template.yaml`, `v2/deploy/env/hello.env.example`, `v2/deploy/dev/stack.sh`
- Create: `v2/services/hello/jest.smoke.config.cjs`; Test: `v2/services/hello/test/compose.smoke.spec.ts`
- Modify: `v2/services/hello/package.json` (`test:smoke`), `v2/package.json` (`test:smoke`), `v2/.gitignore`

**Interfaces:**
- Consumes: Task 12 — `deploy/postgres/init/010-hello.sql`; Task 13 — `keygen.js`, `render-config.js`, the `nats-provision` image; Task 16 — the runnable template; plan 01a — `docker()`, `requireDocker()`, `TEST_LABEL`, `RUN_LABEL`.
- Produces: `deploy/compose/compose.yaml` (project `jeeta-v2`, network `jeeta-v2`, volumes `pg-data`, `nats-data`; variables `JEETA_ETC`, `JEETA_NETWORK`, `JEETA_PG_PORT` 5440, `JEETA_NATS_PORT` 4222, `JEETA_NATS_MONITOR_PORT` 8222, `JEETA_IMAGE_NATS_PROVISION`) — every service plan adds its `<svc>` and `<svc>-migrate` blocks here, `image:` as the literal placeholder `ghcr.io/<owner>/jeeta-v2-<svc>[-migrate]@sha256:<digest>` (plan 10's `images.yaml` and plan 09's override replace it; D1). Only `nats-provision` here and the template overlay's `hello` / `hello-migrate` read a required `${JEETA_IMAGE_<NAME>:?…}`.
- Produces: `deploy/dev/stack.sh up | down | ps` (variables `JEETA_DEV_DIR`, `JEETA_COMPOSE_PROJECT`, `JEETA_STACK_LABELS`, `JEETA_COMPOSE_EXTRA`, `JEETA_SKIP_BUILD`, the port and image variables); `up` starts only `hello` and its `depends_on` chain (`postgres`, `nats`, `nats-provision`, `hello-migrate`), and sets every other `JEETA_IMAGE_<NAME>` the files name to `jeeta-v2-dev/unused:none`.
- Produces: Root script `"test:smoke": "pnpm -r --workspace-concurrency=1 run test:smoke"` and the template's `test:smoke` (plan 01c X13).

- [ ] **Step 1: Write the failing smoke test**

`v2/services/hello/jest.smoke.config.cjs`:

```js
/** Compose smoke lane (plan 01c X13 `test:smoke`): the template's images under deploy/compose with deploy/dev/stack.sh.
 *  Needs Docker and a built workspace; fails (never skips) without them (spec §13.1). */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'hello:smoke',
  rootDir: __dirname,
  testMatch: ['<rootDir>/test/**/*.smoke.spec.ts'],
  testTimeout: 900_000,
};
```

`v2/services/hello/test/compose.smoke.spec.ts`:

```ts
// The compose wiring of contracts §9.5 for the template (spec §12.1 Compose row; contracts §11.6 "Compose"): the real
// images, compose.yaml + compose.template.yaml, secrets as uid-owned 0400 files, one-shot steps gated by
// service_completed_successfully, healthchecks, restart: unless-stopped, read-only root, init, graceful stop.
import { spawn } from 'node:child_process';
import { mkdtempSync, readFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import path from 'node:path';
import type { Heartbeat } from '@jeeta/contracts';
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import { RealScheduler, SystemClock, UuidV7Generator } from '@jeeta/kernel';
import { createNatsBus, type NatsMessageBus } from '@jeeta/bus-nats';
import { RUN_LABEL, TEST_LABEL, docker, requireDocker } from '@jeeta/test-kit';

const V2 = path.join(__dirname, '..', '..', '..');
const STACK = path.join(V2, 'deploy', 'dev', 'stack.sh');
const PROJECT = `jeeta-v2-smoke-${process.pid}`;
const STATE = mkdtempSync(path.join(tmpdir(), 'jeeta-v2-smoke-'));
const clock = new SystemClock();
const silent = { debug: () => undefined, info: () => undefined, warn: () => undefined, error: () => undefined };
const freePort = (): Promise<number> => new Promise((resolve, reject) => {
  const s = createServer();
  s.listen(0, '127.0.0.1', () => { const a = s.address(); s.close(() => (typeof a === 'object' && a !== null ? resolve(a.port) : reject(new Error('no port')))); });
});
const until = async (what: string, cond: () => Promise<boolean>, ms: number): Promise<void> => {
  const end = Date.now() + ms;
  while (!(await cond())) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 500));
  }
};

let env: NodeJS.ProcessEnv;
const stack = (command: 'up' | 'down'): Promise<{ code: number | null; out: string }> => new Promise((resolve) => {
  const child = spawn('bash', [STACK, command], { env, stdio: ['ignore', 'pipe', 'pipe'] });
  let out = '';
  child.stdout.on('data', (d: Buffer) => { out += d.toString(); });
  child.stderr.on('data', (d: Buffer) => { out += d.toString(); });
  child.on('exit', (code) => resolve({ code, out }));
});
const container = (service: string): string => `${PROJECT}-${service}-1`;
const inspect = (service: string, format: string): Promise<string> => docker(['inspect', '-f', format, container(service)]);
const exec = (service: string, script: string): Promise<string> => docker(['exec', container(service), 'sh', '-c', script]).catch((e: Error) => `ERR ${e.message}`);
let helloUrl: string;
let monitor: NatsMessageBus | null = null;

beforeAll(async () => {
  await requireDocker();
  const [pgPort, natsPort, monitorPort, helloPort] = [await freePort(), await freePort(), await freePort(), await freePort()];
  helloUrl = `http://127.0.0.1:${helloPort}`;
  env = {
    ...process.env, JEETA_DEV_DIR: STATE, JEETA_COMPOSE_PROJECT: PROJECT, JEETA_STACK_LABELS: `${TEST_LABEL} ${RUN_LABEL}`,
    JEETA_PG_PORT: String(pgPort), JEETA_NATS_PORT: String(natsPort), JEETA_NATS_MONITOR_PORT: String(monitorPort), JEETA_HELLO_PORT: String(helloPort),
    JEETA_IMAGE_NATS_PROVISION: 'jeeta-v2-smoke/nats-provision:local', JEETA_IMAGE_HELLO: 'jeeta-v2-smoke/hello:local',
    JEETA_IMAGE_HELLO_MIGRATE: 'jeeta-v2-smoke/hello-migrate:local',
  };
  const up = await stack('up');
  if (up.code !== 0) throw new Error(`stack.sh up failed:\n${up.out}`);
  monitor = createNatsBus({
    service: 'monitor', instance: 'smoke', servers: `nats://127.0.0.1:${natsPort}`, tenantId: DEFAULT_TENANT_ID,
    nkeySeed: new Uint8Array(readFileSync(path.join(STATE, 'etc', 'nats', 'keys', 'monitor.nk'))), clock, ids: new UuidV7Generator(clock), scheduler: new RealScheduler(), logger: silent,
  });
  monitor.start();
  await monitor.firstConnect();
});
afterAll(async () => {
  await monitor?.close();
  const down = await stack('down');
  expect(down.code).toBe(0);
  expect(await docker(['ps', '-aq', '--filter', `label=com.docker.compose.project=${PROJECT}`])).toBe('');
});

it('the one-shot steps completed before the service started, and the service is healthy and ready', async () => {
  expect(await inspect('nats-provision', '{{.State.Status}} {{.State.ExitCode}}')).toBe('exited 0');
  expect(await inspect('hello-migrate', '{{.State.Status}} {{.State.ExitCode}}')).toBe('exited 0');
  expect(await inspect('hello', '{{.State.Status}} {{.State.Health.Status}}')).toBe('running healthy');
  const ready = await fetch(`${helloUrl}/health/ready`);
  const body = (await ready.json()) as { status: string; checks: Array<{ name: string; state: string }> };
  expect([ready.status, body.status]).toEqual([200, 'ready']);
  expect(body.checks.map((c) => `${c.name}=${c.state}`)).toEqual(['agent.db=up', 'agent.bus=up', 'agent.outbox=up', 'agent.clock-step=up']);
});

it('runs as its own uid on a read-only root with tini as PID 1 and reads 0400 secrets it owns', async () => {
  expect(await exec('hello', 'id -u')).toBe('10199');
  expect(await exec('hello', 'stat -c "%a %u" /run/secrets/nats_seed /run/secrets/database_url')).toBe('400 10199\n400 10199');
  expect(await exec('hello', 'cat /proc/1/comm')).toBe('docker-init');
  expect(await exec('hello', 'touch /app/x 2>&1 || true')).toContain('Read-only file system');
  expect(await exec('hello', 'touch /tmp/ok && echo ok')).toBe('ok');
  expect(await inspect('hello', '{{.HostConfig.LogConfig.Type}} {{index .HostConfig.LogConfig.Config "max-size"}} {{index .HostConfig.LogConfig.Config "max-file"}}')).toBe('json-file 20m 5');
});

it('beats once a second on v2.sys.hb.agent, seen by the monitor user over the published NATS port', async () => {
  const beats: Heartbeat[] = [];
  const sub = await (monitor as NatsMessageBus).subscribeHeartbeats((h) => { if (h.service === 'agent') beats.push(h); });
  await until('three heartbeats', () => Promise.resolve(beats.length >= 3), 15_000);
  await sub.stop();
  expect(beats[1]?.seq).toBe((beats[0]?.seq ?? -2) + 1);
  expect(beats[0]?.instance).toBe('hello-1');
});

it('restart: unless-stopped brings a crashed process back, healthy again', async () => {
  const before = Number(await inspect('hello', '{{.RestartCount}}'));
  await exec('hello', 'kill -9 $(cat /proc/1/task/1/children)');
  await until('the restart', async () => Number(await inspect('hello', '{{.RestartCount}}')) === before + 1, 30_000);
  await until('healthy again', async () => (await inspect('hello', '{{.State.Health.Status}}')) === 'healthy', 90_000);
});

it('docker stop sends SIGTERM through tini: the service drains and exits 0 well inside stop_grace_period', async () => {
  const t0 = Date.now();
  await docker(['stop', container('hello')], { timeoutMs: 60_000 });
  expect(Date.now() - t0).toBeLessThan(25_000);
  expect(await inspect('hello', '{{.State.ExitCode}}')).toBe('0');
  const logs = await docker(['logs', container('hello')]);                // the JSON logger writes stdout
  expect(logs).toContain('"msg":"shutdown complete"');
});
```

In `v2/services/hello/package.json`, replace

```json
    "test:contract": "jest --config jest.contract.config.cjs --runInBand",
```

with

```json
    "test:contract": "jest --config jest.contract.config.cjs --runInBand",
    "test:smoke": "jest --config jest.smoke.config.cjs --runInBand",
```

In `v2/package.json`, replace

```json
    "test:contract": "pnpm -r --workspace-concurrency=1 run test:contract",
```

with

```json
    "test:contract": "pnpm -r --workspace-concurrency=1 run test:contract",
    "test:smoke": "pnpm -r --workspace-concurrency=1 run test:smoke",
```

Run: `pnpm --filter @jeeta/hello test:smoke`

Expected: FAIL in `beforeAll` with `stack.sh up failed:` and `bash: …/deploy/dev/stack.sh: No such file or directory`.

- [ ] **Step 2: Write the images, the compose files, the env template and the stack**

`v2/services/hello/Dockerfile`:

```dockerfile
# syntax=docker/dockerfile:1
# The service template's images (contracts §11 b.10, adapted to the whole v2 workspace). Build from the v2 root:
# the build stage compiles only services/hello/tsconfig.build.json (its library references come with it), never the
# root tsconfig.build.json, which needs every other service's generated Prisma client (D296).
#   docker build -f services/hello/Dockerfile --target runtime -t jeeta-v2-hello:<tag> .
#   docker build -f services/hello/Dockerfile --target migrate -t jeeta-v2-hello-migrate:<tag> .
ARG NODE_IMAGE=node:24.21.0-bookworm-slim@sha256:0e0ff40c39bc087845bfb27465a0df4ea419520094bc35842ff83dd8cbe6f9b6

FROM ${NODE_IMAGE} AS build
ENV COREPACK_ENABLE_DOWNLOAD_PROMPT=0 CHECKPOINT_DISABLE=1
# bookworm-slim has no libssl: without it Prisma's postinstall picks the openssl-1.1.x schema engine (contracts §11 e.14)
RUN apt-get update && apt-get install -y --no-install-recommends openssl && rm -rf /var/lib/apt/lists/*
WORKDIR /w
# Optional build secret for networks behind a TLS-inspecting proxy (contracts §11 e.1):
#   docker build --secret id=extra_ca,src=/etc/ssl/certs/ca-certificates.crt ...
COPY . .
RUN --mount=type=secret,id=extra_ca,required=false \
    if [ -f /run/secrets/extra_ca ]; then export NODE_EXTRA_CA_CERTS=/run/secrets/extra_ca; fi \
 && corepack enable pnpm \
 && pnpm install --frozen-lockfile \
 && pnpm --filter @jeeta/hello run prisma:generate \
 && pnpm exec tsc -b services/hello/tsconfig.build.json \
 && pnpm --filter @jeeta/hello --prod deploy /out \
 && pnpm --filter @jeeta/hello deploy /out-migrate

FROM ${NODE_IMAGE} AS runtime
ENV NODE_ENV=production
WORKDIR /app
COPY --from=build --chown=node:node /out ./
USER node
EXPOSE 4199
# exec form: node gets SIGTERM itself (compose `init: true` runs tini as PID 1, which forwards it); main.ts exits 0
CMD ["node", "dist/composition/main.js"]

# One-shot migration image (compose: hello-migrate, `service_completed_successfully` before hello). Same build,
# deployed WITH devDependencies: the prisma CLI + schema engine and @jeeta/persistence-pg's down runner.
FROM ${NODE_IMAGE} AS migrate
RUN apt-get update && apt-get install -y --no-install-recommends openssl && rm -rf /var/lib/apt/lists/*
ENV CHECKPOINT_DISABLE=1
WORKDIR /app
COPY --from=build --chown=node:node /out-migrate ./
USER node
CMD ["node_modules/.bin/prisma", "migrate", "deploy", "--config", "prisma.config.ts"]
```

`v2/deploy/compose/compose.yaml`:

```yaml
# Jeeta v2 — the one compose file (contracts §9.5; spec §12.1). Plan 01b: the infrastructure (postgres, nats,
# nats-provision); every service plan adds its `<svc>` and `<svc>-migrate` blocks from the template of §9.5, with
# `image:` as the literal placeholder ghcr.io/<owner>/jeeta-v2-<svc>[-migrate]@sha256:<digest> (plan 10's images.yaml
# replaces it on the machine). Only nats-provision reads its image from a required variable.
# Host paths come from JEETA_ETC (production: /etc/jeeta; deploy/dev/stack.sh: its state directory). Secrets are
# files owned by the reading uid with mode 0400 (spec §10.2, D61); nothing secret is an environment value.
name: jeeta-v2

networks:
  jeeta-v2:
    name: ${JEETA_NETWORK:-jeeta-v2}

volumes:
  pg-data:
  nats-data:

secrets:
  postgres_password:
    file: ${JEETA_ETC:-/etc/jeeta}/secrets/postgres/password
  provisioner_nats_seed:
    file: ${JEETA_ETC:-/etc/jeeta}/nats/provisioner.nk

x-logging: &logging
  driver: json-file
  options:
    max-size: 20m
    max-file: "5"

services:
  postgres:
    image: postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea
    restart: unless-stopped
    environment:
      POSTGRES_PASSWORD_FILE: /run/secrets/postgres_password
    secrets:
      - postgres_password
    volumes:
      - pg-data:/var/lib/postgresql/data
      - ../postgres:/bootstrap:ro
    networks: [jeeta-v2]
    ports:
      - "127.0.0.1:${JEETA_PG_PORT:-5440}:5432"
    logging: *logging
    healthcheck:
      test: ["CMD", "pg_isready", "-h", "127.0.0.1", "-U", "postgres", "-d", "postgres"]   # TCP: the init server listens on the socket only
      interval: 2s
      timeout: 3s
      retries: 30
      start_period: 10s

  nats:
    image: nats:2.15.0-alpine@sha256:ac8f88a6494bffc2c2a5289a0ca61cb28a9145c11ba5677cf24265d07f46d8d4
    restart: unless-stopped
    command: ["--config", "/etc/nats/nats.conf"]
    volumes:
      - nats-data:/data
      - ${JEETA_ETC:-/etc/jeeta}/nats/nats.conf:/etc/nats/nats.conf:ro
    networks: [jeeta-v2]
    ports:
      - "127.0.0.1:${JEETA_NATS_PORT:-4222}:4222"
      - "127.0.0.1:${JEETA_NATS_MONITOR_PORT:-8222}:8222"
    logging: *logging
    healthcheck:
      test: ["CMD", "wget", "-qO-", "http://127.0.0.1:8222/healthz"]
      interval: 2s
      timeout: 3s
      retries: 30
      start_period: 5s

  nats-provision:
    image: ${JEETA_IMAGE_NATS_PROVISION:?the nats-provision image (ghcr.io/<owner>/jeeta-v2-nats-provision@sha256:<digest>)}
    user: "10200:10200"
    read_only: true
    restart: "no"
    environment:
      NATS_URL: nats://nats:4222
      NATS_NKEY_SEED_FILE: /run/secrets/nats_seed
    secrets:
      - source: provisioner_nats_seed
        target: nats_seed
    networks: [jeeta-v2]
    logging: *logging
    depends_on:
      nats:
        condition: service_healthy
```

`v2/deploy/compose/compose.template.yaml`:

```yaml
# The service template of plan 01b (`services/hello`, bound to the registered `agent` identity) as the overlay
#   docker compose -f compose.yaml -f compose.template.yaml ...
# It follows the §9.5 template literally; it runs only on a development machine (deploy/dev/stack.sh) and in the
# template's compose smoke test, never beside the real agent. uid 10199 = 10100 + (4199 - 4100), D232.
secrets:
  hello_nats_seed:
    file: ${JEETA_ETC:-/etc/jeeta}/secrets/hello/nats_seed
  hello_database_url:
    file: ${JEETA_ETC:-/etc/jeeta}/secrets/hello/database_url

services:
  hello:
    image: ${JEETA_IMAGE_HELLO:?the hello runtime image}
    user: "10199:10199"
    read_only: true
    init: true
    restart: unless-stopped
    stop_grace_period: 25s
    env_file: ${JEETA_ENV_DIR:-../env}/hello.env
    environment:
      NATS_NKEY_SEED_FILE: /run/secrets/nats_seed
      DATABASE_URL_FILE: /run/secrets/database_url
    secrets:
      - source: hello_nats_seed
        target: nats_seed
      - source: hello_database_url
        target: database_url
    tmpfs:
      - /tmp:size=64m,mode=1777
    networks: [jeeta-v2]
    ports:
      - "127.0.0.1:${JEETA_HELLO_PORT:-4199}:4199"
    logging:
      driver: json-file
      options:
        max-size: 20m
        max-file: "5"
    healthcheck:
      test: ["CMD", "node", "-e", "fetch('http://127.0.0.1:4199/health/live').then(r=>process.exit(r.ok?0:1),()=>process.exit(1))"]
      interval: 5s
      timeout: 3s
      retries: 3
      start_period: 30s
    depends_on:
      hello-migrate:
        condition: service_completed_successfully
      nats-provision:
        condition: service_completed_successfully

  hello-migrate:
    image: ${JEETA_IMAGE_HELLO_MIGRATE:?the hello migrate image}
    user: "10199:10199"
    read_only: true
    restart: "no"
    environment:
      DATABASE_URL_FILE: /run/secrets/database_url
    secrets:
      - source: hello_database_url
        target: database_url
    networks: [jeeta-v2]
    logging:
      driver: json-file
      options:
        max-size: 20m
        max-file: "5"
    depends_on:
      postgres:
        condition: service_healthy
```

`v2/deploy/env/hello.env.example`:

```text
# Environment of the service template (HelloEnvSchema minus the *_FILE keys compose sets in `environment:`; §9.5).
NODE_ENV=production
LOG_LEVEL=info
APP_VERSION=0.0.0-template
SERVICE_INSTANCE=hello-1
TENANT_ID=01900000-0000-7000-8000-000000000001
HTTP_HOST=0.0.0.0
HTTP_PORT=4199
NATS_URL=nats://nats:4222
DB_POOL_MAX=5
HELLO_TEST_ACK_DELAY_MS=0
```

`v2/deploy/dev/stack.sh`:

```bash
#!/usr/bin/env bash
# Development stack (plan 01b): postgres + nats + nats-provision from deploy/compose/compose.yaml and the service
# template from compose.template.yaml, with every secret generated into a state directory and owned by the uid
# that reads it (mode 0400). Needs Docker, Node 24 and a built workspace (`pnpm build`).
#   deploy/dev/stack.sh up      build the images, prepare the state, start hello and what it depends on, wait until
#                               hello is healthy (the other services of compose.yaml are never started here)
#   deploy/dev/stack.sh down    stop, remove the containers and volumes, delete the state directory
#   deploy/dev/stack.sh ps      show the containers
# Environment: JEETA_DEV_DIR (state, default deploy/dev/.state), JEETA_COMPOSE_PROJECT (default jeeta-v2-dev),
# JEETA_PG_PORT / JEETA_NATS_PORT / JEETA_NATS_MONITOR_PORT / JEETA_HELLO_PORT (host ports), JEETA_COMPOSE_EXTRA
# (more -f files, space separated), JEETA_STACK_LABELS ("key=value ..." put on every container, e.g. the test labels),
# JEETA_SKIP_BUILD=1 (use the images already tagged), NODE_EXTRA_CA_CERTS (passed to docker build as the optional
# extra_ca secret, contracts §11 e.1).
set -euo pipefail

V2="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
STATE="${JEETA_DEV_DIR:-$V2/deploy/dev/.state}"
PROJECT="${JEETA_COMPOSE_PROJECT:-jeeta-v2-dev}"
PG_IMAGE='postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea'
export JEETA_ETC="$STATE/etc" JEETA_ENV_DIR="$STATE/env" JEETA_NETWORK="${JEETA_NETWORK:-$PROJECT}"
export JEETA_IMAGE_NATS_PROVISION="${JEETA_IMAGE_NATS_PROVISION:-jeeta-v2-dev/nats-provision:local}"
export JEETA_IMAGE_HELLO="${JEETA_IMAGE_HELLO:-jeeta-v2-dev/hello:local}"
export JEETA_IMAGE_HELLO_MIGRATE="${JEETA_IMAGE_HELLO_MIGRATE:-jeeta-v2-dev/hello-migrate:local}"
FILES=(-f "$V2/deploy/compose/compose.yaml" -f "$V2/deploy/compose/compose.template.yaml")
for extra in ${JEETA_COMPOSE_EXTRA:-}; do FILES+=(-f "$extra"); done
# Service plans append their blocks to compose.yaml. The stack starts only the template, but compose interpolates
# every file whole, and one unset `${JEETA_IMAGE_<NAME>:?…}` aborts every call (contracts §9.5): each image variable
# the files name and this script does not build gets a dummy value that is never pulled.
for file in "${FILES[@]}"; do
  [ "$file" != -f ] || continue
  for var in $(grep -oE '\$\{JEETA_IMAGE_[A-Z0-9_]+' "$file" | cut -c3- | sort -u || true); do
    [ -n "${!var:-}" ] || export "$var=jeeta-v2-dev/unused:none"
  done
done
LABELS_FILE="$STATE/labels.override.yaml"
LABEL_ARGS=()
for label in ${JEETA_STACK_LABELS:-}; do LABEL_ARGS+=(--label "$label"); done
compose() {
  if [ -n "${JEETA_STACK_LABELS:-}" ] && [ -f "$LABELS_FILE" ]; then docker compose -p "$PROJECT" "${FILES[@]}" -f "$LABELS_FILE" "$@"
  else docker compose -p "$PROJECT" "${FILES[@]}" "$@"; fi
}
log() { printf 'stack: %s\n' "$*"; }

build_images() {
  local secret=()
  if [ -n "${NODE_EXTRA_CA_CERTS:-}" ]; then secret=(--secret "id=extra_ca,src=$NODE_EXTRA_CA_CERTS"); fi
  log "building images"
  docker build -q "${secret[@]}" -f "$V2/deploy/nats/Dockerfile" -t "$JEETA_IMAGE_NATS_PROVISION" "$V2" >/dev/null
  docker build -q "${secret[@]}" -f "$V2/services/hello/Dockerfile" --target runtime -t "$JEETA_IMAGE_HELLO" "$V2" >/dev/null
  docker build -q "${secret[@]}" -f "$V2/services/hello/Dockerfile" --target migrate -t "$JEETA_IMAGE_HELLO_MIGRATE" "$V2" >/dev/null
}

random_hex() { node -e "process.stdout.write(require('node:crypto').randomBytes(24).toString('hex'))"; }

write_labels_override() {
  [ -n "${JEETA_STACK_LABELS:-}" ] || return 0
  { echo 'services:'
    for service in $(docker compose -p "$PROJECT" "${FILES[@]}" config --services); do
      echo "  $service:"
      echo '    labels:'
      for label in $JEETA_STACK_LABELS; do echo "      ${label%%=*}: \"${label#*=}\""; done
    done; } > "$LABELS_FILE"
}

prepare_state() {
  mkdir -p "$STATE/etc/nats/keys" "$STATE/etc/secrets/postgres" "$STATE/etc/secrets/hello" "$STATE/env" "$STATE/private"
  chmod 0700 "$STATE/etc/nats/keys" "$STATE/private"
  [ -f "$STATE/env/hello.env" ] || cp "$V2/deploy/env/hello.env.example" "$STATE/env/hello.env"
  write_labels_override
  node "$V2/deploy/nats/dist/keygen.js" --dir "$STATE/etc/nats/keys"
  node "$V2/deploy/nats/dist/render-config.js" --keys "$STATE/etc/nats/keys/public-keys.json" --out "$STATE/etc/nats/nats.conf"
  [ -f "$STATE/private/postgres_password" ] || (umask 077 && random_hex > "$STATE/private/postgres_password")
  [ -f "$STATE/private/hello_db_password" ] || (umask 077 && random_hex > "$STATE/private/hello_db_password")
  # the files compose mounts as secrets: copies of the private originals, each handed to the uid that reads it
  if [ ! -f "$STATE/etc/nats/provisioner.nk" ]; then
    install -m 0400 "$STATE/etc/nats/keys/provisioner.nk" "$STATE/etc/nats/provisioner.nk"
    install -m 0400 "$STATE/etc/nats/keys/agent.nk" "$STATE/etc/secrets/hello/nats_seed"
    install -m 0400 "$STATE/private/postgres_password" "$STATE/etc/secrets/postgres/password"
    (umask 077 && printf 'postgresql://v2_hello:%s@postgres:5432/v2_hello' "$(cat "$STATE/private/hello_db_password")" > "$STATE/etc/secrets/hello/database_url")
    chmod 0400 "$STATE/etc/secrets/hello/database_url"
    docker run --rm --label jeeta-v2-dev=1 "${LABEL_ARGS[@]}" -v "$STATE/etc:/etc/jeeta" --entrypoint sh "$PG_IMAGE" -c '
      chown 70:70 /etc/jeeta/secrets/postgres/password &&
      chown 10200:10200 /etc/jeeta/nats/provisioner.nk &&
      chown 10199:10199 /etc/jeeta/secrets/hello/nats_seed /etc/jeeta/secrets/hello/database_url'
  fi
}

bootstrap_databases() {
  log "bootstrapping v2_hello"
  { printf '\\set v2_hello_password %s\n' "$(cat "$STATE/private/hello_db_password")"; printf '\\i /bootstrap/init/010-hello.sql\n'; } \
    | compose exec -T postgres psql -U postgres -d postgres -v ON_ERROR_STOP=1 -q
}

wait_healthy() {
  local service="$1" deadline=$((SECONDS + ${2:-180})) id state
  while :; do
    id="$(compose ps -aq "$service")"
    state="$( [ -n "$id" ] && docker inspect -f '{{.State.Status}}/{{if .State.Health}}{{.State.Health.Status}}{{end}}/{{.State.ExitCode}}' "$id" || echo 'none//')"
    case "$state" in
      running/healthy/*) return 0 ;;
      exited/*) log "$service exited ($state)"; compose logs --no-color "$service" | tail -n 40; return 1 ;;
    esac
    if [ "$SECONDS" -ge "$deadline" ]; then log "$service not healthy in time ($state)"; compose logs --no-color | tail -n 80; return 1; fi
    sleep 1
  done
}

case "${1:-}" in
  up)
    [ "${JEETA_SKIP_BUILD:-0}" = 1 ] || build_images
    prepare_state
    compose up -d postgres nats
    wait_healthy postgres
    wait_healthy nats
    bootstrap_databases
    # only the template: depends_on brings hello-migrate and nats-provision; the other services' blocks need images,
    # secrets and env files this development state does not have, and the real agent must never run beside hello
    compose up -d hello
    wait_healthy hello
    log "up (project $PROJECT)"
    ;;
  down)
    compose down -v --remove-orphans
    rm -rf "$STATE"
    log "down (project $PROJECT)"
    ;;
  ps)
    compose ps -a
    ;;
  *)
    echo "usage: $0 up|down|ps" >&2
    exit 2
    ;;
esac
```

Run: `chmod +x deploy/dev/stack.sh`

Expected: no output.

In `v2/.gitignore`, replace

```text
tests/*/src/generated/
```

with

```text
tests/*/src/generated/
# development stack state (deploy/dev/stack.sh) and real env files: never committed
deploy/dev/.state/
deploy/env/*.env
```

Run: `pnpm build && pnpm --filter @jeeta/hello test:smoke`

Expected: `Tests: 5 passed, 5 total` (about 2–3 minutes, mostly image builds): `nats-provision` and `hello-migrate` `exited 0` before `hello` started, `hello` `running healthy` and `/health/ready` `ready` with `agent.db=up`, `agent.bus=up`, `agent.outbox=up`, `agent.clock-step=up`; inside the container `id -u` = `10199`, both secrets `400 10199`, PID 1 `docker-init`, the root file system read-only and `/tmp` writable, logs `json-file 20m 5`; heartbeats every second on `v2.sys.hb.agent` from instance `hello-1`, read by the monitor user over the published NATS port; a killed node process brought back by `restart: unless-stopped` and healthy again; `docker stop` → `shutdown complete`, exit 0 in under 25 s. The suite's `afterAll` runs `stack.sh down` and checks that no container of the project is left.

The same stack by hand, for development (state under `deploy/dev/.state`, ignored by git and by the Docker context):

Run: `deploy/dev/stack.sh up && curl -s http://127.0.0.1:4199/health/ready && deploy/dev/stack.sh down`

Expected: `stack: up (project jeeta-v2-dev)`, a `ready` body naming the four `agent.*` checks, then `stack: down (project jeeta-v2-dev)`. The default host ports are the production ones (5440, 4222, 8222) plus 4199: set `JEETA_PG_PORT`, `JEETA_NATS_PORT`, `JEETA_NATS_MONITOR_PORT`, `JEETA_HELLO_PORT` when something else holds them.

Run: `pnpm typecheck && pnpm lint && pnpm arch && docker ps -aq --filter label=jeeta-v2-test=1`

Expected: silent gates; `✔ no dependency violations found (…)`; no container id.

- [ ] **Step 3: Commit**

```bash
cd ..
git add v2/package.json v2/.gitignore v2/services/hello v2/deploy/compose v2/deploy/env v2/deploy/dev
git commit -m "feat(v2-deploy): compose infrastructure, the template overlay, the development stack and its smoke test"
cd v2
```

---

### Task 18: Architecture rules for the new libraries and the template (hexagonal fitness test)

Spec §6.1 and §13.2 rules 1 and 5, contracts §3 dependency graph and §3.9 (the import table and detector `core-allowed-imports`), plan 01a's A8 (`pnpm arch` cruises `services` from the first service on). Three changes to `.dependency-cruiser.cjs`, each shown failing first: (1) the libraries of this plan get their `LIB_EXTERNAL` rows (no third-party package for `bus` and `persistence`; `@nats-io/*` only in `bus-nats`; `pg` and `child_process` in `persistence-pg`; Nest, the metrics client, zod and `worker_threads` / `child_process` in `platform`) — `npm()` learns pnpm's `<scope>+<name>` store directories so scoped packages match; (2) the proven pair `domain-pure` / `application-no-io` is replaced by contracts §3.9's pair verbatim: the pair refuses `application/` → `@jeeta/bus` / `@jeeta/persistence`, which the spec allows and the template uses; (3) the root `arch` script cruises `services`. Plan 01c then proves every detector on fixtures (its Task 12 finds this pair already in place, and its `console-contracts-only` and exclusion changes apply on top). The probes below are created and removed inside this task; nothing of them is committed.

**Files:**
- Modify: `v2/.dependency-cruiser.cjs`, `v2/package.json` (`arch`)

**Interfaces:**
- Consumes: plan 01a — `.dependency-cruiser.cjs` (`LIB_DEPS`, `LIB_EXTERNAL`, `npm()`, `libRules`, the forbidden list); Tasks 1–17 — the libraries and the template.
- Produces: `pnpm arch` = `depcruise libs services tools --config .dependency-cruiser.cjs`, green; rules `core-allowed-imports`, `domain-not-to-application`, `lib-external-{bus,persistence,bus-nats,persistence-pg,platform}`.

- [ ] **Step 1: Show the gap with the current rules**

`v2/libs/platform/src/zz-probe.ts` (a library importing what its row must forbid):

```ts
import { Kvm } from '@nats-io/kv';
import { Client } from 'pg';
export const x = [Kvm, Client];
```

`v2/services/hello/src/application/zz-probe.ts` (an application file importing an adapter and a Node built-in):

```ts
import { readFileSync } from 'node:fs';
import { PrismaUnitOfWork } from '@jeeta/persistence-pg';
export const y = [readFileSync, PrismaUnitOfWork];
```

Run: `npx depcruise libs/platform/src/zz-probe.ts services --config .dependency-cruiser.cjs`

Expected: FAIL with `application-no-io` errors on the template's **allowed** imports (`services/hello/src/application/… → libs/persistence/src/index.ts`, `→ libs/bus/src/index.ts`) and no `lib-external-platform` error for the platform probe: the old pair is wrong in both directions.

- [ ] **Step 2: Apply the rules of contracts §3.9**

In `v2/.dependency-cruiser.cjs`, replace

```js
/** A third-party package as dependency-cruiser resolves it under pnpm: its real path in the virtual store. */
const npm = (name) => `^node_modules/[.]pnpm/${name}@[^/]+/node_modules/${name}/`;
```

with

```js
/** A third-party package as dependency-cruiser resolves it under pnpm: its real path in the virtual store (a scoped
 *  package's store directory is "<scope>+<name>@<version>"). */
const npm = (name) => `^node_modules/[.]pnpm/${name.replace('/', '[+]')}@[^/]+/node_modules/${name}/`;
```

In `v2/.dependency-cruiser.cjs`, replace

```js
  'test-kit': [npm('pg'), '^(child_process|crypto|fs|net|os|path)$'],
};
```

with

```js
  'test-kit': [npm('pg'), '^(child_process|crypto|fs|net|os|path)$'],
  // plan 01b (contracts §3 graph; §3.9 single import sites: @nats-io/* only in bus-nats, child_process only in
  // persistence-pg's migration tools and platform's systemd notifier)
  bus: [],
  persistence: [],
  'bus-nats': [npm('@nats-io/transport-node'), npm('@nats-io/jetstream'), npm('@nats-io/kv'), npm('@nats-io/nkeys')],
  'persistence-pg': [npm('pg'), '^(child_process|crypto|fs|fs/promises|os|path|util)$'],
  platform: [npm('@nestjs/common'), npm('@nestjs/core'), npm('@nestjs/platform-express'), npm('@prometheus-io/client'), npm('zod'),
    '^(async_hooks|child_process|fs|worker_threads)$'],
};
```

In `v2/.dependency-cruiser.cjs`, replace

```js
    {
      name: 'domain-pure',
      comment: 'domain/ imports only domain/ and @jeeta/kernel: no npm package, no node: builtin, no adapter',
      severity: 'error',
      from: { path: '^services/[^/]+/src/domain/', pathNot: '\\.spec\\.ts$' },
      to: { pathNot: ['^services/[^/]+/src/domain/', '^libs/kernel/src/'] },
    },
    {
      name: 'application-no-io',
      comment:
        'application/ imports only domain/, application/, @jeeta/kernel and @jeeta/contracts: ' +
        'so no adapters, no NestJS, no Prisma, no NATS, no node:child_process (type-only imports included)',
      severity: 'error',
      from: { path: '^services/[^/]+/src/application/', pathNot: '\\.spec\\.ts$' },
      to: { pathNot: ['^services/[^/]+/src/(domain|application)/', '^libs/(kernel|contracts)/src/'] },
    },
```

with

```js
    {
      name: 'core-allowed-imports',
      comment: 'spec §6.1 / §13.2 rule 1: domain/ and application/ import only their own layers, @jeeta/kernel, ' +
        '@jeeta/contracts (root entry, not probe-marker) and the port packages @jeeta/bus and @jeeta/persistence',
      severity: 'error',
      from: { path: '^services/([^/]+)/src/(domain|application)/', pathNot: '\\.spec\\.ts$' },
      to: { pathNot: ['^services/$1/src/(domain|application)/', '^libs/(kernel|bus|persistence)/src/', '^libs/contracts/src/(?!probe-marker\\.ts$)'] },
    },
    {
      name: 'domain-not-to-application',
      comment: 'dependencies point inward: adapters → application → domain (spec §6.1)',
      severity: 'error',
      from: { path: '^services/[^/]+/src/domain/', pathNot: '\\.spec\\.ts$' },
      to: { path: '^services/[^/]+/src/application/' },
    },
```

In `v2/package.json`, replace

```json
"arch": "depcruise libs tools --config .dependency-cruiser.cjs",
```

with

```json
"arch": "depcruise libs services tools --config .dependency-cruiser.cjs",
```

Run: `npx depcruise libs/platform/src/zz-probe.ts services/hello/src/application/zz-probe.ts --config .dependency-cruiser.cjs`

Expected: exactly the probes' violations: `lib-external-platform` → `pg` and → `@nats-io/kv`, `core-allowed-imports` → `libs/persistence-pg/src/index.ts` and → `fs` (plus `not-to-unresolvable` for the two packages platform does not depend on), `x 6 dependency violations (6 errors, 0 warnings)`.

Run: `rm libs/platform/src/zz-probe.ts services/hello/src/application/zz-probe.ts && pnpm arch`

Expected: `✔ no dependency violations found (…)` over `libs services tools`.

- [ ] **Step 3: Commit**

```bash
cd ..
git add v2/.dependency-cruiser.cjs v2/package.json
git commit -m "build(v2-arch): import rules for the bus, persistence and platform libraries and the service core"
cd v2
```

---

### Task 19: Verification — every gate from a clean checkout, and what this plan deliberately does not do

PLAN-RULES 8: the commands that prove the plan's goal end to end, from a clean clone of the branch, with the expected output. Docker must be running (contract and smoke lanes fail, never skip, without it — spec §13.1).

**Files:**
- No new files.

**Interfaces:**
- Consumes: Tasks 1–18.
- Produces: A branch `feat/v2-01b-foundation-bus-persistence-infra` ready for review: the foundation every service plan (02–09) builds on.

- [ ] **Step 1: Start from a clean tree**

Run (from the repository root): `git status --short && git log --format=%B main..HEAD | grep -ciE "co-authored-by|claude|anthropic|generated with"`

Expected: no `git status` line, then `0`: no commit of this plan carries an AI/Claude trailer, footer or marker.

Run (from `v2/`: `cd v2` first): `pnpm clean && rm -rf tests/libs-contract/src/generated services/hello/src/adapters/outbound/persistence/generated && deploy/dev/stack.sh down`

Expected: every `dist/` and `.tsbuild/` output and both generated Prisma clients are gone (nothing else is deleted: `node_modules` stays, and so do v1's ignored files), and a development stack left running from Task 17 is removed (`stack: down (project jeeta-v2-dev)`).

- [ ] **Step 2: Static and unit gates**

Run: `pnpm install --frozen-lockfile && pnpm check:catalog && pnpm contracts:check && pnpm generate && pnpm build && pnpm typecheck && pnpm lint && pnpm arch && pnpm test`

Expected: in order: `Lockfile is up to date`; `catalog check OK (…)`; `contracts in sync with docs/v2/contracts.md (… files)` (this plan changes no contract file); `Generated Prisma Client (7.10.0)` for `tests/libs-contract` and `services/hello`; `tsc -b` twice and `eslint .` silent; `✔ no dependency violations found (…)`; `pnpm test` green in every package — among them `@jeeta/bus` `Tests: 19 passed`, `@jeeta/persistence` `2`, `@jeeta/persistence-pg` `4`, `@jeeta/bus-nats` `6`, `@jeeta/platform` `19`, `@jeeta/libs-contract-tests` `19`, `@jeeta/hello` `13`, `@jeeta/nats-deploy` `2`, and plan 01a's packages unchanged.

- [ ] **Step 3: Contract and smoke lanes**

Run: `pnpm test:contract`

Expected: every package green: `@jeeta/test-kit` `Tests: 7 passed, 7 total`; `@jeeta/libs-contract-tests` `Test Suites: 11 passed, 11 total`, `Tests: 89 passed, 89 total` (NATS permissions 13, compose wiring 4, watchdog 1, migration tools 8, persistence ports on Postgres 38, job runner 4, bus 11, bus connection 2, outbox relay 3, breakglass 3, Postgres bootstrap 2) and the line `sync_interval always: publish median <n> ms, p95 <n> ms`; `@jeeta/hello` `Test Suites: 3 passed, 3 total`, `Tests: 17 passed, 17 total` (migration gates 3, repository suite 8, end to end 6). About 8 minutes.

Run: `pnpm test:smoke && docker ps -aq --filter label=jeeta-v2-test=1`

Expected: `@jeeta/hello` `Tests: 5 passed, 5 total`; no container id left.

- [ ] **Step 4: What this plan deliberately does not do**

- **No real service.** `services/hello` is a template bound to the `agent` identity; plans 02–09 build the seven services from it (the agent in plan 08) and the template never runs beside them. Its `deploy/postgres` pair and `compose.template.yaml` stay development-only.
- **No CI workflow, no architecture detector suite, no GreenMail rig, no test-data scanner.** Plan 01c builds them (`.github/workflows/v2-ci.yml` with the `migration` and `compose-smoke` lanes that run this plan's gates, `tools/arch`, the rigs); `nodemailer`, `imapflow` and GreenMail's digest are pinned there (plan 01c X2; contracts §11.6 listed them under 01b).
- **No production installer or update script.** Plan 10 writes `update.sh`, the host directories `/etc/jeeta/secrets/<svc>/`, image signing and the host-job status files; this plan's `stack.sh` is for a development machine only.
- **No soak, power-cut or load proof.** 24 h of heartbeats (X2), `docker restart nats` under 100 events/s (X4) and a power cut with `sync_interval: always` (X15) are not run here; heartbeats are measured over 5 s, reconnects with an idle bus (contracts §11.6).
- **No systemd unit file.** `createSystemdNotifier` is proven against a stand-in `systemd-notify` in the unit lane and by hand on a systemd user manager (Task 3 Step 4); the phone's unit file (`deploy/systemd/jeeta-phone.service`) and its `WatchdogSec` belong to the phone plans (05, 11).
- **No Prisma 6 fallback.** Prisma 7.10.0 worked in every setting this plan needed (contracts §11.6).

---
