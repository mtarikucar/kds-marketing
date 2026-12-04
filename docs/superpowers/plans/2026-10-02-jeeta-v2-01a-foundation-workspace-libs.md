# Jeeta v2 Foundation (01a): workspace and pure libraries Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Create the `v2/` pnpm workspace on the proven toolchain and build the five libraries every later plan imports — `@jeeta/kernel`, the complete `@jeeta/contracts` (generated from `docs/v2/contracts.md` and held to it by a parity test), `@jeeta/crypto`, `@jeeta/auth-client` and the core of `@jeeta/test-kit` — with the two architecture rules that apply to libraries.

**Architecture:** One pnpm workspace in `v2/` (own lock file, strict version catalog, TypeScript project references, Jest + `@swc/jest`, ESLint with typed rules, dependency-cruiser). The contracts package source *is* the document: a small extractor (`v2/tools/contracts-extract`, a port of the proven integration extractor) writes every `ts` block whose first line names a file under `v2/libs/contracts/src/` into that file, splices in the implementations of the eight `export declare function` signatures, and a parity test fails whenever document and package differ. Pure packages (kernel, contracts) read no clock, environment or timer and stay browser-safe; Node-only code (crypto, auth-client, test-kit, the probe-marker entry) is kept at the edge by dependency-cruiser and ESLint rules proven with planted violations.

**Tech Stack:** Node 24.21.0, pnpm 12.8.1 (corepack), TypeScript 6.0.3 (`strict`, `module: node20`, CommonJS output), zod 4.6.5, Jest 30.5.2 + @swc/jest 0.2.39 + @swc/core 1.16.13, ESLint 10.11.0 + typescript-eslint 8.71.0, dependency-cruiser 18.5.0, pg 8.23.1, jose 6.2.12 (new pin), vite 5.4.21 (new pin, smoke test only), Docker images `postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea` and `nats:2.15.0-alpine@sha256:ac8f88a6494bffc2c2a5289a0ca61cb28a9145c11ba5677cf24265d07f46d8d4`.

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §4.2 T1, T2, T4; §5.2; §6.1; §6.2; §6.4 "Saat"; §10.2; §10.6; §13.1; §13.2 rules 1–4; Ek A rows `@jeeta/kernel`, `@jeeta/crypto`, `@jeeta/test-kit`) and
`docs/v2/contracts.md` (§0, §1, §2, §3.1, §3.2, §3.6, §3.7, §3.8 core part, §3.9, §4, §8, §11 Toolchain, and every `ts` block under `v2/libs/contracts/src/`)

**Depends on:** none (this is the first plan).

## Global Constraints

- Work on branch `feat/v2-01a-foundation-workspace-libs`; never commit on `main`. Commits are plain conventional commits with scope `v2-<package>` (`v2-workspace`, `v2-kernel`, `v2-contracts`, `v2-crypto`, `v2-auth-client`, `v2-test-kit`, `v2-arch`) and carry **no** AI/Claude trailer, footer or marker.
- v1 is read-only: nothing under `backend/`, `frontend/`, `desktop/`, `.github/workflows/{ci,deploy,cutover,release-desktop}.yml` or `docker-compose*.yml` changes. Code taken from v1 is **copied** (`cp`), never moved or imported (spec §5.2, §6.1).
- Every command in this plan runs from `v2/` unless the step names another directory.
- Node **24.21.0** on `PATH` (root `engines` is `>=24.19.0 <25` with `engineStrict: true`, so 24.13.x is refused on purpose — contracts §11.1); pnpm **12.8.1** through corepack (`packageManager: pnpm@12.8.1`); behind a TLS-inspecting proxy only, `export NODE_EXTRA_CA_CERTS=/etc/ssl/certs/ca-certificates.crt` (contracts §11 e.1).
- Every third-party version lives once, pinned exactly, in the catalog of `v2/pnpm-workspace.yaml`; every `package.json` dependency is `"catalog:"` or `"workspace:*"`; never `latest`, never a caret (PLAN-RULES 14, D48). New pins of this plan: `jose: 6.2.12`, `vite: 5.4.21` (both published more than 24 h before 2026-10-02, contracts §11 e.5).
- TypeScript `strict` + `noUncheckedIndexedAccess` + `module: node20` (CommonJS output) for sources **and** tests: `pnpm typecheck` type-checks test files, `pnpm build` emits `dist/` without them (contracts §11 b.3).
- `@jeeta/kernel` imports nothing (no npm package, no `node:*`); `@jeeta/contracts` imports only `@jeeta/kernel` and `zod`, its root entry is browser-safe and only `@jeeta/contracts/probe-marker` may import `node:crypto` (contracts §3, §3.2, D27).
- In `libs/{kernel,contracts,bus,persistence}/src/**` (tests excepted): no `process`, `setTimeout`, `setInterval`, `performance`, `Buffer`, `Date.now()` or `new Date()` without arguments, neither bare nor as `globalThis.<name>`; the single exempt file is `libs/kernel/src/system.ts`, and the Node-only entry `libs/contracts/src/probe-marker.ts` may use `Buffer` and nothing else of the list (spec §6.1, §13.2 rule 2).
- Time: every age, timeout and timer uses `monotonicMs()`; the wall clock is for display and stored timestamps (spec §6.4, contracts §1.2). Every id is a lower-case, hyphenated UUIDv7 (contracts §1.1). The launch tenant is `DEFAULT_TENANT_ID = '01900000-0000-7000-8000-000000000001'` (D4).
- `libs/contracts/src/**` is generated: never edit it by hand. Change `docs/v2/contracts.md` (or a fragment under `tools/contracts-extract/impl/`), run `pnpm contracts:extract`, commit both (PLAN-RULES 15).
- Sealed values use the format `s1.<kid>.<iv>.<tag>.<ct>` (base64url parts) with AAD `tenant|service|table|column|row|kid` (spec §10.2, D40); errors never echo key material.
- Contract tests need Docker; when Docker, PostgreSQL or NATS is missing they **fail, never skip** (spec §13.1). Every test container carries `--label jeeta-v2-test=1` and publishes only on `127.0.0.1` random ports.
- The repository is public: test data is synthetic only — e-mail addresses under `example.com` / `example.org` / `example.net`, phone numbers `+90 500 000 00 0X` (Turkish shape, unassigned prefix 500) or `+44 7700 900XXX` (UK range reserved for fiction); no real screenshot, UI dump, customer text or secret (spec §10.6).

## Review Focus

1. **Contract drift** — `libs/contracts/src` and `docs/v2/contracts.md` disagree (a hand edit, a stale extraction, a stray file): `tools/contracts-extract/src/parity.spec.ts` (Task 5) fails and `pnpm contracts:check` exits 1.
2. **A forged or stale request reaches a handler** — an operator, probe or breakglass actor on a subject that may not carry it, a stale or missing step-up, another tenant, a passed deadline, an idempotency key that does not match the data: `libs/contracts/test/rpc/admit.spec.ts` (Task 5), `publishers.spec.ts` and `step-up.spec.ts` (Task 6).
3. **A sealed secret is moved, tampered with or lost in a key rotation** — a value copied to another row, column, table, service or tenant, a flipped byte, an unknown or swapped key id, a rewrap: `libs/crypto/src/secret-box.spec.ts` (Task 8).
4. **A forged, expired or wrong-type operator token is accepted** — another key under the same kid, an HS256 token, a missing or extra claim, `typ` other than `operator`, expired outside the read-only window, an unknown kid after a rotation: `libs/auth-client/src/verifier.spec.ts` (Task 9).
5. **A customer-supplied address writes a header or reaches two people** — CR, LF or NUL anywhere, `a@x; b@x`, display-name forms, plus the phone spellings that must collide: `libs/kernel/src/email-address.spec.ts`, `phone-normalize.spec.ts` (Task 3).

## Contract additions

These are the changes to `docs/v2/contracts.md` this plan needs, in the document's own form. A1 is applied to the document by Task 5 (the package is generated from it and does not lint without it); the others describe what this plan builds beyond or instead of the current text and must be merged into the document by its owner.

**A1 — §4.4, block `// v2/libs/contracts/src/ports/channel-gateway.ts`: drop an unused import.** ESLint (`@typescript-eslint/no-unused-vars`, `recommendedTypeChecked`) rejects the generated file. Replace

```ts
  ChannelSendCommand, ChannelSendStatus, ChannelSendStatusResponse, SendPermitDecision, Transport,
} from '../channel/channel';
```

with

```ts
  ChannelSendCommand, ChannelSendStatus, ChannelSendStatusResponse, Transport,
} from '../channel/channel';
```

**A2 — §11.2 (a), §11.3 b.1, §11.6 "Pinning": two pins move to plan 01a.** Add to the npm table:

| Package | Version | Used by | npm dist-tag trap on 2026-10-02 |
|---|---|---|---|
| jose | **6.2.12** | `@jeeta/auth-client` (EdDSA JWT verification); ESM only — Node 24 loads it with `require(esm)`, Jest through the transform of b.5 | `latest` = 6.2.12 |
| vite | **5.4.21** | `tools/browser-smoke` (the browser bundle of `@jeeta/contracts`); the console of plan 04 uses the same pin (spec §7.8: v1's Vite 5, resolved 5.4.21 in `frontend/package-lock.json`) | `latest` = 8.3.2: do not use |

b.1 gains `- tools/*` under `packages`, `jose: 6.2.12` and `vite: 5.4.21` in the catalog, and `esbuild: false   # (vite) native binary comes from @esbuild/linux-x64 (optional dep)` in `allowBuilds`. In §11.6 "Pinning", `jose` moves from plan 01b to plan 01a and `vite` from plan 04 to plan 01a.

**A3 — §3 dependency graph and §3.7 `@jeeta/auth-client`: no dependency on `@jeeta/bus`.** `@jeeta/bus` is built by plan 01b, after this plan. The dependency line becomes `auth-client → kernel, contracts, jose, node:fs, node:path`, and §3.7 changes as follows (everything else in §3.7 stays):

```ts
// v2/libs/auth-client/src/index.ts — additions and the changed constructor
/** One KV entry, as MessageBus.kvGet returns it (§3.3 KvEntry). */
export interface JwksKvEntry { key: string; value: string; revision: number; createdAt: string }
/** The two MessageBus methods KvJwksSource uses (structurally MessageBus.kvGet / kvPoll, §3.3): any MessageBus is one. */
export interface JwksKvReader {
  kvGet(bucket: KvBucketName, key: string): Promise<JwksKvEntry | null>;
  kvPoll(bucket: KvBucketName, key: string, everyMs: number, handler: (entry: JwksKvEntry | null) => void): Promise<{ readonly name: string; stop(): Promise<void> }>;
}
export interface JwksSource {
  current(): JwksDocument | null;
  /** Resolves true once a document is loaded (from KV or the cache file), false after timeoutMs (default 0). */
  ready(timeoutMs?: number): Promise<boolean>;
  loadedAt(): string | null;
  keyCount(): number;
  /** Re-read the source now (a token named an unknown kid); KvJwksSource reads the KV at most once every 5 s. Never rejects. */
  refresh?(): Promise<void>;
}
export declare class KvJwksSource implements JwksSource {
  constructor(bus: JwksKvReader, opts: { clock: Clock; cacheFile: string; pollMs?: number; onError?: (e: unknown) => void }); // pollMs 30000
  start(): Promise<void>;
  stop(): Promise<void>;
  /** Resolves when the last cache-file write has finished. */
  flushed(): Promise<void>;
  current(): JwksDocument | null;
  ready(timeoutMs?: number): Promise<boolean>;
  loadedAt(): string | null;
  keyCount(): number;
  refresh(): Promise<void>;
}
```

A KV entry whose `revision` is lower than the loaded one is ignored unless its `createdAt` is later (a re-created bucket): a poll that started before an unknown-kid `refresh()` and answers after it must not bring back the key set without the rotated key.

**A4 — §3.8 `@jeeta/test-kit`: the core this plan builds, and the NATS server helper `startNats` is built on.**

```ts
// v2/libs/test-kit/src/index.ts — additions of plan 01a
/** GreenMail's entry is added by the plan that pins its digest (§11.6); until then TEST_IMAGES has postgres and nats. */
export declare const TEST_IMAGES: {
  readonly postgres: 'postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea';
  readonly nats: 'nats:2.15.0-alpine@sha256:ac8f88a6494bffc2c2a5289a0ca61cb28a9145c11ba5677cf24265d07f46d8d4';
};
export declare const TEST_LABEL: 'jeeta-v2-test=1';
/** "jeeta-v2-test-run=<pid>-<6 hex>", fixed when the module loads: removeTestContainers() removes only the containers
 *  started through this module instance (under Jest one per test file, since each file gets its own module registry). */
export declare const RUN_LABEL: string;
/** ['--label', TEST_LABEL, '--label', RUN_LABEL] — every `docker run` of the kit. */
export declare function labelArgs(): string[];
/** docker pull unless the image is present. */
export declare function ensureImage(image: string): Promise<void>;
export interface NatsServerContainer {
  name: string; url: string; monitorUrl: string;
  /** Rewrites the mounted config (when given) and sends HUP; resolves when /healthz answers again. */
  reload(config?: string): Promise<void>;
  stop(): Promise<void>;
}
/** TEST_IMAGES.nats with `config` mounted read-only at /etc/nats/jeeta.conf, ports 4222 and 8222 on random loopback
 *  ports, healthy (/healthz?js-enabled-only=true). startNats() renders its config with renderNatsConfig and
 *  provisions with provisionNats on top of this (plan 01b). */
export declare function startNatsServer(opts: { config: string }): Promise<NatsServerContainer>;
/** server_name jeeta-v2-test, no authorization, JetStream on: for the kit's own contract test. */
export declare const OPEN_TEST_NATS_CONFIG: string;
```

`createTestSchema(pg, { migrate })` with `migrate` true (the default) runs `migrateUp` of `@jeeta/persistence-pg`; until plan 01b wires that in, it rejects with `createTestSchema: migrate needs migrateUp from @jeeta/persistence-pg (plan 01b); pass { migrate: false }`. `removeTestContainers()` removes by `RUN_LABEL` (this module instance: one per test file under Jest), not by `TEST_LABEL`, so two suites running at once do not remove each other's containers. `createTestSchema` may be called concurrently by suites sharing one container: a `CREATE DATABASE` that loses the race (SQLSTATE `42P04` or `23505`) counts as "the database exists".

**A5 — §3.9 single import sites: `node:child_process` in the test kit.** The docker helpers run the `docker` CLI. Add to the `node:child_process` row: `libs/test-kit/src/docker.ts` (docker CLI) and `tools/browser-smoke/src/**` (runs the vite CLI in a test).

**A6 — §11.3 b.3: per-package TypeScript settings the libraries need.** The proven "pure library without Node types" shape (`"types": []`) cannot compile `@jeeta/kernel` (timers, `performance`, `crypto.getRandomValues`, `AbortSignal`) or `@jeeta/contracts` (`AbortSignal` in the shared ports, `node:crypto` + `Buffer` in the probe-marker entry). Therefore: `libs/kernel/tsconfig*.json` add `"lib": ["es2023", "dom"]` (browser and Node globals, no Node module types, so a Node API in the kernel is a compile error); `libs/contracts/tsconfig*.json` use `"types": ["node", …]` and reference `../kernel/tsconfig.build.json`; the browser safety of the contracts root entry is enforced by the ESLint block `lib-pure-no-clock-env-timers` (no `Buffer`, no `process`), the dependency-cruiser rule `lib-external-contracts` and the vite smoke test of `tools/browser-smoke`.

**A7 — §11.3 b.5 `jest.base.cjs`.** `moduleNameMapper` maps `^@jeeta/contracts/probe-marker$` to `libs/contracts/src/probe-marker.ts` and `^@jeeta/(kernel|contracts|bus|bus-nats|persistence|persistence-pg|platform|crypto|auth-client|test-kit)$` to `libs/$1/src/index.ts`; `transform` adds `'/node_modules/\\.pnpm/jose@[^/]+/node_modules/jose/.+\\.js$': ['@swc/jest', swcOptions]` and `transformIgnorePatterns: ['/node_modules/(?!(\\.pnpm/jose@[^/]+/node_modules/)?jose/)']` (jose 6 is ESM only; Jest's CommonJS runtime cannot `require` it without `--experimental-vm-modules`).

**A8 — §11.3 b.2 root `package.json` scripts.** `"arch": "depcruise libs tools --config .dependency-cruiser.cjs"` (dependency-cruiser exits 1 with `Can't open 'services' for reading` while `services/` does not exist; plan 01b adds `services` when it creates the template, plan 01c `console`); new `"contracts:extract": "tsc -b tools/contracts-extract/tsconfig.build.json && node tools/contracts-extract/dist/cli.js --write"` and `"contracts:check": "tsc -b tools/contracts-extract/tsconfig.build.json && node tools/contracts-extract/dist/cli.js --check"`. `tools/check-catalog.cjs` scans `libs`, `services` **and** `tools`.

**A9 — §3.2 `@jeeta/contracts`: how the package is built, and two behaviours of declared functions.** Every file under `v2/libs/contracts/src/` is generated by `v2/tools/contracts-extract` (package `@jeeta/contracts-extract`) and starts with the line `// GENERATED by v2/tools/contracts-extract from docs/v2/contracts.md. Do not edit: change the document, then run \`pnpm contracts:extract\`.`; `index.ts` re-exports every module except `probe-marker`. Each `export declare function <name><signature>;` line of a block is replaced by the fragment `v2/tools/contracts-extract/impl/<module without .ts>.<name>.ts`, which must define exactly `export [async] function <name><signature> {`. The package's tests live in `v2/libs/contracts/test/`. `makeEvent` builds the envelope without validating it (the outbox sink validates with `parseEvent`, plan 01b); `parseEvent` answers `UNKNOWN_TYPE` for an unknown `type` and also for a known `type` with a `version` other than `EVENTS[type].version`. `admitRequest` answers rule 5 (cmd/q key) in its documented place by parsing the envelope fields without the cmd/q refinement first.

**A10 — §3.9 / spec §13.2 rule 13: reserved synthetic phone numbers.** The fixture scanner (plan 01c) allows `+90 500 000 00 00`–`+90 500 000 00 99` (prefix 500 is not assigned to a Turkish mobile operator — UNVERIFIED, see the plan report) and `+44 7700 900000`–`+44 7700 900999` (Ofcom's drama range); the tests of this plan use only those.

**A11 — §3.9: the library detectors (spec §13.2 rules 1, 2 and 4 for `libs/*`).** dependency-cruiser: `lib-graph-<lib>` (table `LIB_DEPS` = the §3 graph), `lib-external-<lib>` (table `LIB_EXTERNAL`: third-party packages and Node built-ins per library — rows `kernel`, `contracts`, `crypto`, `auth-client`, `test-kit` by plan 01a, the other five by plan 01b, which also extends `test-kit`'s), `contracts-probe-marker-node-only`, `lib-no-service`, `lib-no-test-kit`, and the proven `no-v1-or-outside-v2`; ESLint `lib-pure-no-clock-env-timers` over `libs/{kernel,contracts,bus,persistence}/src/**`: no `process`, `setTimeout`, `setInterval`, `performance`, `Buffer`, `Date.now()` or argument-less `new Date()`, bare or as `globalThis.<name>`; exempt `libs/kernel/src/system.ts`; `libs/contracts/src/probe-marker.ts` may use `Buffer` only.

**Spec/contract disagreements:** none open for this plan. The four an earlier draft of the document carried (who reads `v2-auth-jwks`, D102; the monitor's read-by-sequence on `V2_DLQ`, D105; `OPERATOR_LOCKED` as a session-revoke reason; the foreign echo missing from `DLQ_P1_SUBJECTS`) are resolved in the document of 2026-10-02 23:51 the way the spec decides (§6.3, §7.1); no code of this plan depends on them.

---

## File map

| File | Responsibility |
|---|---|
| `v2/package.json` | root manifest: `packageManager`, `engines`, the gate scripts (`build`, `typecheck`, `test`, `test:contract`, `lint`, `arch`, `check:catalog`, `contracts:extract`, `contracts:check`) |
| `v2/pnpm-workspace.yaml` | workspace globs (`libs/*`, `services/*`, `tools/*`), strict catalog with every pin, `allowBuilds` |
| `v2/pnpm-lock.yaml` | lock file written by `pnpm install`, committed |
| `v2/tsconfig.base.json`, `v2/tsconfig.json`, `v2/tsconfig.build.json` | compiler options (proven verbatim); type-check solution (tests included); build solution |
| `v2/jest.base.cjs` | shared Jest settings (`@swc/jest`, workspace libraries from source, jose transform) |
| `v2/eslint.config.mjs` | ESLint 10 flat config (proven) + the pure-library block `lib-pure-no-clock-env-timers` |
| `v2/.dependency-cruiser.cjs` | proven hexagonal rules + the library graph rules `lib-graph-*`, `lib-external-*`, `contracts-probe-marker-node-only`, `lib-no-service`, `lib-no-test-kit` |
| `v2/.gitignore`, `v2/.dockerignore` | proven ignore lists |
| `v2/tools/check-catalog.cjs` | CI gate: every dependency is `catalog:` or `workspace:*` |
| `v2/libs/kernel/src/result.ts` | `Result`, `DomainError`, `ok`/`err`/`isOk`/`isErr`/`domainError`/`mapOk` (the §1.7 block) |
| `v2/libs/kernel/src/clock.ts`, `scheduler.ts`, `sleeper.ts`, `ids.ts` | `Clock`, `Scheduler`/`TimerHandle`, `Sleeper`/`RealSleeper`, `IdGenerator`/`UuidV7Generator`/`isUuidV7`/`uuidV7TimestampMs` |
| `v2/libs/kernel/src/system.ts` | `SystemClock`, `RealScheduler`: the only real clock and timers of the pure packages |
| `v2/libs/kernel/src/fake-clock.ts` | `FakeClock` (Clock + Scheduler + Sleeper), `SequenceIdGenerator` |
| `v2/libs/kernel/src/with-timeout.ts`, `retry.ts` | lifted `withTimeout` / `withRetry`, on the `Sleeper` port |
| `v2/libs/kernel/src/email-address.ts`, `phone-normalize.ts`, `misc.ts` | lifted address rules and phone/e-mail match keys; `assertNever` |
| `v2/libs/kernel/src/index.ts` | the complete public API of contracts §3.1 |
| `v2/tools/contracts-extract/src/extract.ts`, `files.ts`, `cli.ts` | the extractor (pure), its file-system side, the `--write` / `--check` CLI |
| `v2/tools/contracts-extract/impl/**` | implementation fragments of the eight declared contract functions |
| `v2/tools/contracts-extract/src/parity.spec.ts` | the drift test (document ↔ package) |
| `v2/libs/contracts/src/**` | GENERATED: 44 modules + `index.ts` (do not edit) |
| `v2/libs/contracts/test/**` | tests of the generated package (admission, registries, publisher table, step-up, envelopes, probe marker, document tables) |
| `v2/tools/browser-smoke/**` | vite build of the contracts root entry (must succeed) and of the probe-marker entry (must fail) |
| `v2/libs/crypto/src/key-ring.ts`, `secret-box.ts`, `hash.ts`, `index.ts` | key rings, the `s1` secret box with AAD (lifted), HMAC / SHA-256 / constant-time compare / opaque tokens (lifted) |
| `v2/libs/auth-client/src/cookies.ts`, `jwks-source.ts`, `verifier.ts`, `index.ts` | cookie readers, `JwksSource` port + `StaticJwksSource` + `KvJwksSource`, the EdDSA token verifier |
| `v2/libs/auth-client/test/tokens.ts` | test-only Ed25519 keys and token builders |
| `v2/libs/test-kit/src/docker.ts`, `postgres.ts`, `nats.ts`, `contract-kits.ts`, `index.ts` | docker helpers (lifted), Postgres with one schema per suite, the NATS server helper, `describeRepositoryContract` |
| `v2/libs/test-kit/test/*.contract.spec.ts` | the kit's own contract tests against real Docker, PostgreSQL and NATS |

### Task 1: Workspace toolchain and the kernel's `Result`

The proven toolchain of contracts §11, copied, with the four changes this plan needs: the `tools/*` workspace glob, the `arch` script over `libs tools` (A8), the check-catalog scan of `tools` (A8), and the Jest module map for all ten libraries (A7). The first package (`@jeeta/kernel`) and its first type (`Result`) give the gates something to run.

**Files:**
- Create: `v2/package.json`, `v2/pnpm-workspace.yaml`, `v2/tsconfig.base.json`, `v2/tsconfig.json`, `v2/tsconfig.build.json`, `v2/jest.base.cjs`, `v2/eslint.config.mjs`, `v2/.dependency-cruiser.cjs`, `v2/.gitignore`, `v2/.dockerignore`, `v2/tools/check-catalog.cjs`
- Create: `v2/libs/kernel/package.json`, `v2/libs/kernel/tsconfig.json`, `v2/libs/kernel/tsconfig.build.json`, `v2/libs/kernel/jest.config.cjs`
- Create: `v2/libs/kernel/src/result.ts` (the `ts` block of contracts.md §1.7 whose first line is `// v2/libs/kernel/src/result.ts`), `v2/libs/kernel/src/index.ts`
- Test: `v2/libs/kernel/src/result.spec.ts`
- Generated and committed: `v2/pnpm-lock.yaml`

**Interfaces:**
- Consumes: nothing.
- Produces: the workspace and its gate scripts (`pnpm install --frozen-lockfile`, `pnpm check:catalog`, `pnpm build`, `pnpm typecheck`, `pnpm test`, `pnpm test:contract`, `pnpm lint`, `pnpm arch`); `@jeeta/kernel` exporting `type Ok<T>`, `type Err<E>`, `type Result<T, E = DomainError>`, `interface DomainError<C extends string = string> { code: C; message: string; retriable: boolean; details?: Readonly<Record<string, unknown>> }`, `ok(value)`, `err(error)`, `isOk(r)`, `isErr(r)`, `domainError(code, message, opts?: { retriable?: boolean; details?: Record<string, unknown> })`, `mapOk(r, f)` — exactly contracts §1.7.

- [ ] **Step 0: Prepare the machine (once)**

Run from the repository root:

```bash
git switch -c feat/v2-01a-foundation-workspace-libs
node --version
```

Expected: `v24.21.0`. If the host has another Node (this workstation has `v24.13.1` through nvm, which `engineStrict` refuses), use the portable build outside the repository and put it first on `PATH` for every later command:

```bash
mkdir -p ~/.local/jeeta-v2-node && cd ~/.local/jeeta-v2-node
curl -fsSLO https://nodejs.org/dist/v24.21.0/node-v24.21.0-linux-x64.tar.xz
curl -fsSL https://nodejs.org/dist/v24.21.0/SHASUMS256.txt | grep ' node-v24.21.0-linux-x64.tar.xz$' | sha256sum -c -
tar xf node-v24.21.0-linux-x64.tar.xz
export PATH="$HOME/.local/jeeta-v2-node/node-v24.21.0-linux-x64/bin:$PATH"
mkdir -p ~/.local/jeeta-v2-node/bin && corepack enable --install-directory ~/.local/jeeta-v2-node/bin pnpm
export PATH="$HOME/.local/jeeta-v2-node/bin:$PATH"
cd - >/dev/null   # back to the repository root
# behind a TLS-inspecting proxy only:
export NODE_EXTRA_CA_CERTS=/etc/ssl/certs/ca-certificates.crt
```

Expected: `sha256sum` prints `node-v24.21.0-linux-x64.tar.xz: OK`; afterwards `node --version` prints `v24.21.0`. (`pnpm --version` prints `12.8.1` once `v2/package.json` exists, because corepack reads its `packageManager` field.)

- [ ] **Step 1: Create the workspace files**

`v2/package.json` (contracts §11 b.2 with the `arch` arguments of A8):

```json
{
  "name": "jeeta-v2",
  "version": "0.0.0",
  "private": true,
  "packageManager": "pnpm@12.8.1",
  "engines": {
    "node": ">=24.19.0 <25"
  },
  "scripts": {
    "generate": "pnpm -r --if-present run prisma:generate",
    "build": "tsc -b tsconfig.build.json",
    "typecheck": "tsc -b",
    "test": "pnpm -r --workspace-concurrency=1 run test",
    "test:contract": "pnpm -r --workspace-concurrency=1 run test:contract",
    "lint": "eslint .",
    "arch": "depcruise libs tools --config .dependency-cruiser.cjs",
    "clean": "tsc -b --clean tsconfig.build.json && tsc -b --clean",
    "check:catalog": "node tools/check-catalog.cjs"
  },
  "devDependencies": {
    "@eslint/js": "catalog:",
    "@swc/core": "catalog:",
    "@swc/jest": "catalog:",
    "@types/jest": "catalog:",
    "@types/node": "catalog:",
    "dependency-cruiser": "catalog:",
    "eslint": "catalog:",
    "jest": "catalog:",
    "typescript": "catalog:",
    "typescript-eslint": "catalog:"
  }
}
```

`v2/pnpm-workspace.yaml` (contracts §11 b.1 plus the `tools/*` glob):

```yaml
packages:
  - libs/*
  - services/*
  - tools/*

# `pnpm add` may only pick versions that are in the catalog.
catalogMode: strict

# Enforce package.json "engines" (without this pnpm 12 does not even warn).
engineStrict: true

# Every third-party version lives here, pinned exactly. package.json files say "catalog:".
catalog:
  # language + runtime types
  typescript: 6.0.3
  '@types/node': 24.19.0
  # framework edge (NestJS 11 = npm dist-tag "legacy"; never "latest", which is 12)
  '@nestjs/common': 11.2.7
  '@nestjs/core': 11.2.7
  '@nestjs/platform-express': 11.2.7
  '@nestjs/testing': 11.2.7
  reflect-metadata: 0.2.2
  rxjs: 7.8.2
  # persistence (Prisma "latest" is an 8.0 RC; 7.10.0 is pinned on purpose)
  prisma: 7.10.0
  '@prisma/client': 7.10.0
  '@prisma/adapter-pg': 7.10.0
  pg: 8.23.1
  '@types/pg': 8.23.1
  # broker
  '@nats-io/transport-node': 3.4.0
  '@nats-io/jetstream': 3.4.0
  '@nats-io/kv': 3.4.0
  '@nats-io/nkeys': 2.0.3
  # contracts
  zod: 4.6.5
  # test
  jest: 30.5.2
  '@swc/jest': 0.2.39
  '@swc/core': 1.16.13
  '@types/jest': 30.0.0
  # quality gates
  dependency-cruiser: 18.5.0
  eslint: 10.11.0
  '@eslint/js': 10.0.1
  typescript-eslint: 8.71.0

# pnpm 12 fails the install (ERR_PNPM_IGNORED_BUILDS) on any dependency build script nobody ruled on.
allowBuilds:
  '@prisma/engines': true     # postinstall downloads the schema engine used by `prisma migrate`
  prisma: true                # preinstall: Node/version sanity check only
  '@swc/core': false          # native binding comes from @swc/core-linux-x64-gnu (optional dep)
  unrs-resolver: false        # native binding comes from @unrs/resolver-binding-* (optional dep)
  '@parcel/watcher': false    # build-from-source fallback; prebuilt binary is an optional dep
```

`v2/tsconfig.base.json` (contracts §11 b.3, verbatim):

```json
{
  "compilerOptions": {
    "target": "es2023",
    "lib": ["es2023"],
    "module": "node20",
    "moduleResolution": "node16",
    "types": [],

    "strict": true,
    "noUncheckedIndexedAccess": true,
    "noImplicitOverride": true,
    "noFallthroughCasesInSwitch": true,
    "isolatedModules": true,
    "esModuleInterop": true,
    "forceConsistentCasingInFileNames": true,
    "skipLibCheck": true,

    "composite": true,
    "declaration": true,
    "declarationMap": true,
    "sourceMap": true
  }
}
```

`v2/tsconfig.json` (type-check solution; every later task adds its package here):

```json
{
  "files": [],
  "references": [
    { "path": "libs/kernel" }
  ]
}
```

`v2/tsconfig.build.json` (build solution; every later task adds its package here):

```json
{
  "files": [],
  "references": [
    { "path": "libs/kernel/tsconfig.build.json" }
  ]
}
```

`v2/jest.base.cjs` (contracts §11 b.5 with the module map of A7; Task 9 adds the jose transform):

```js
// Shared Jest settings for every v2 package. Each package's jest.config.cjs spreads this and sets
// displayName, rootDir and testMatch. TypeScript is transpiled per file by @swc/jest (no type
// checking here: `pnpm typecheck` type-checks the same files with tsc).
const path = require('node:path');

/** @type {import('@swc/core').Options} */
const swcOptions = {
  swcrc: false,
  sourceMaps: 'inline',
  module: { type: 'commonjs' },
  jsc: {
    target: 'es2023',
    parser: { syntax: 'typescript', decorators: true },
    transform: { legacyDecorator: true, decoratorMetadata: true },
    keepClassNames: true,
  },
};

const libs = path.join(__dirname, 'libs');

/** @type {import('jest').Config} */
module.exports = {
  testEnvironment: 'node',
  transform: { '^.+\\.ts$': ['@swc/jest', swcOptions] },
  // Workspace libraries are tested from source: no build step before `jest`.
  moduleNameMapper: {
    '^@jeeta/contracts/probe-marker$': `${libs}/contracts/src/probe-marker.ts`,
    '^@jeeta/(kernel|contracts|bus|bus-nats|persistence|persistence-pg|platform|crypto|auth-client|test-kit)$':
      `${libs}/$1/src/index.ts`,
  },
  clearMocks: true,
};
```

`v2/eslint.config.mjs` (contracts §11 b.9, verbatim; Tasks 5 and 11 extend it):

```js
// ESLint 10 flat config + typescript-eslint 8 (typed linting through the project service:
// every .ts file must belong to a file named tsconfig.json, which is why each package's
// tsconfig.json includes src, test and prisma.config.ts while tsconfig.build.json emits).
import js from '@eslint/js';
import { defineConfig } from 'eslint/config';
import tseslint from 'typescript-eslint';

export default defineConfig(
  { ignores: ['**/dist/**', '**/node_modules/**', '**/generated/**', '.tsbuild/**', '**/*.cjs', '**/*.mjs'] },
  js.configs.recommended,
  tseslint.configs.recommendedTypeChecked,
  {
    languageOptions: { parserOptions: { projectService: true, tsconfigRootDir: import.meta.dirname } },
  },
  {
    // Spec 6.1: no wall clock, no env, no timers in the core (Clock / Sleeper ports instead).
    files: ['services/*/src/domain/**/*.ts', 'services/*/src/application/**/*.ts'],
    ignores: ['**/*.spec.ts'],
    rules: {
      'no-restricted-globals': [
        'error',
        { name: 'process', message: 'read configuration in composition/config.ts only' },
        { name: 'setTimeout', message: 'use the Sleeper port' },
        { name: 'setInterval', message: 'use a scheduler adapter' },
      ],
      'no-restricted-syntax': [
        'error',
        { selector: "NewExpression[callee.name='Date'][arguments.length=0]", message: 'use the Clock port' },
        { selector: "CallExpression[callee.object.name='Date'][callee.property.name='now']", message: 'use the Clock port' },
      ],
    },
  },
);
```

`v2/.dependency-cruiser.cjs` (contracts §11 b.8, verbatim; Tasks 5 and 11 extend it):

```js
// Hexagonal + boundary rules for v2 (dependency-cruiser 18.5.0). Run: pnpm arch
// Paths are relative to the v2 root; anything outside v2 (v1's backend/, frontend/, desktop/)
// shows up as "../<dir>/...".
/** @type {import('dependency-cruiser').IConfiguration} */
module.exports = {
  forbidden: [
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
    {
      name: 'no-cross-service',
      comment: 'a service never imports another service; shared code lives in libs/',
      severity: 'error',
      from: { path: '^services/([^/]+)/' },
      to: { path: '^services/', pathNot: '^services/$1/' },
    },
    {
      name: 'no-v1-or-outside-v2',
      comment: 'nothing in v2 imports v1 (backend/, frontend/, desktop/) or anything else outside v2: copy, do not import',
      severity: 'error',
      from: {},
      to: { path: '^\\.\\./' },
    },
    {
      name: 'prisma-client-only-in-persistence',
      comment: 'the generated Prisma client is used only by the persistence adapter',
      severity: 'error',
      from: { pathNot: '^services/[^/]+/src/adapters/outbound/persistence/' },
      to: { path: '^services/[^/]+/src/adapters/outbound/persistence/generated/' },
    },
    {
      name: 'not-to-unresolvable',
      severity: 'error',
      from: {},
      to: { couldNotResolve: true },
    },
  ],
  options: {
    tsPreCompilationDeps: true,
    doNotFollow: { path: ['node_modules', '/generated/'] },
    exclude: { path: ['/dist/', '\\.tsbuildinfo$'] },
    enhancedResolveOptions: {
      // libs export "@jeeta/source": "./src/index.ts" first, so the graph uses sources (no build needed)
      conditionNames: ['@jeeta/source', 'require', 'node', 'default', 'types'],
      exportsFields: ['exports'],
      extensions: ['.ts', '.js', '.cjs', '.json', '.d.ts'],
    },
  },
};
```

`v2/.gitignore` (contracts §11 b.10):

```text
node_modules/
dist/
.tsbuild/
# Prisma client is generated (pnpm generate), never committed
services/*/src/adapters/outbound/persistence/generated/
```

`v2/.dockerignore` (contracts §11 b.10):

```text
**/node_modules
**/dist
**/generated
.tsbuild
**/*.log
**/.env*
```

`v2/tools/check-catalog.cjs` (contracts §11 b.12; the only change is `'tools'` in the scanned directories, A8):

```js
#!/usr/bin/env node
// CI gate: every dependency in every workspace package.json is "catalog:" or "workspace:*".
// (pnpm's `catalogMode: strict` only guards `pnpm add`; a hand-edited version would install.)
const fs = require('node:fs');
const path = require('node:path');

const root = path.resolve(__dirname, '..');
const dirs = ['.', ...['libs', 'services', 'tools'].flatMap((d) =>
  fs.existsSync(path.join(root, d)) ? fs.readdirSync(path.join(root, d)).map((n) => path.join(d, n)) : [])];
const bad = [];
for (const dir of dirs) {
  const file = path.join(root, dir, 'package.json');
  if (!fs.existsSync(file)) continue;
  const pkg = JSON.parse(fs.readFileSync(file, 'utf8'));
  for (const field of ['dependencies', 'devDependencies', 'optionalDependencies', 'peerDependencies']) {
    for (const [name, spec] of Object.entries(pkg[field] ?? {})) {
      if (spec !== 'catalog:' && spec !== 'workspace:*') bad.push(`${path.join(dir, 'package.json')} ${field}.${name} = "${spec}"`);
    }
  }
}
if (bad.length > 0) {
  console.error(`dependencies must use "catalog:" (or "workspace:*"):\n  ${bad.join('\n  ')}`);
  process.exit(1);
}
console.log(`catalog check OK (${dirs.length} package.json files)`);
```

- [ ] **Step 2: Create the kernel package shell and write the failing test**

`v2/libs/kernel/package.json`:

```json
{
  "name": "@jeeta/kernel",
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
  }
}
```

`v2/libs/kernel/tsconfig.json` (A6: `lib` adds `dom` for timers, `performance`, `crypto.getRandomValues` and `AbortSignal` without Node module types):

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/kernel.tsbuildinfo",
    "lib": ["es2023", "dom"],
    "types": ["jest"]
  },
  "include": ["src/**/*.ts", "test/**/*.ts"]
}
```

`v2/libs/kernel/tsconfig.build.json`:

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
  "exclude": ["src/**/*.spec.ts"]
}
```

`v2/libs/kernel/jest.config.cjs`:

```js
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'kernel',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts'],
};
```

`v2/libs/kernel/src/result.spec.ts`:

```ts
import { domainError, err, isErr, isOk, mapOk, ok } from './result';

describe('Result', () => {
  it('ok and err are discriminated by `ok`', () => {
    const a = ok(2);
    const b = err(domainError('COMMON_TIMEOUT', 'no reply', { retriable: true }));
    expect(isOk(a) && a.value).toBe(2);
    expect(isErr(b) && b.error).toEqual({ code: 'COMMON_TIMEOUT', message: 'no reply', retriable: true });
  });

  it('mapOk maps the value and passes an error through unchanged', () => {
    const e = err(domainError('X_FAILED', 'nope'));
    expect(mapOk(ok(2), (n) => n * 3)).toEqual({ ok: true, value: 6 });
    expect(mapOk(e, (n: number) => n * 3)).toBe(e);
  });

  it('domainError defaults retriable to false and keeps details only when given', () => {
    expect(domainError('A_B', 'm')).toEqual({ code: 'A_B', message: 'm', retriable: false });
    expect(domainError('A_B', 'm', { details: { k: 1 } })).toEqual({ code: 'A_B', message: 'm', retriable: false, details: { k: 1 } });
  });
});
```

- [ ] **Step 3: Install and see the test fail**

```bash
cd v2
pnpm install
pnpm --filter @jeeta/kernel test
```

Expected: `pnpm install` ends with `Done in …` and writes `v2/pnpm-lock.yaml`; the test run FAILS with `Cannot find module './result' from 'src/result.spec.ts'`.

- [ ] **Step 4: Implement**

Copy the block of contracts.md §1.7 whose first line is `// v2/libs/kernel/src/result.ts` verbatim (from `v2/`):

```bash
awk '/^\/\/ v2\/libs\/kernel\/src\/result\.ts$/{f=1} f&&/^```$/{exit} f{print}' ../docs/v2/contracts.md > libs/kernel/src/result.ts
```

The file must then read exactly:

```ts
// v2/libs/kernel/src/result.ts
export type Ok<T> = { readonly ok: true; readonly value: T };
export type Err<E> = { readonly ok: false; readonly error: E };
export type Result<T, E = DomainError> = Ok<T> | Err<E>;

export interface DomainError<C extends string = string> {
  readonly code: C;
  /** English, for logs and operators. The console never prints it raw; it maps `code` to a sentence. */
  readonly message: string;
  /** True when the same request, unchanged, may succeed later. */
  readonly retriable: boolean;
  readonly details?: Readonly<Record<string, unknown>>;
}

export const ok = <T>(value: T): Ok<T> => ({ ok: true, value });
export const err = <E>(error: E): Err<E> => ({ ok: false, error });
export const isOk = <T, E>(r: Result<T, E>): r is Ok<T> => r.ok;
export const isErr = <T, E>(r: Result<T, E>): r is Err<E> => !r.ok;
export function domainError<C extends string>(
  code: C,
  message: string,
  opts: { retriable?: boolean; details?: Record<string, unknown> } = {},
): DomainError<C> {
  return { code, message, retriable: opts.retriable ?? false, ...(opts.details ? { details: opts.details } : {}) };
}
export function mapOk<T, U, E>(r: Result<T, E>, f: (v: T) => U): Result<U, E> {
  return r.ok ? ok(f(r.value)) : r;
}
```

`v2/libs/kernel/src/index.ts` (grows in Tasks 2 and 3):

```ts
// @jeeta/kernel — public API (contracts §3.1); completed by Tasks 2 and 3.
export type { Ok, Err, Result, DomainError } from './result';
export { ok, err, isOk, isErr, domainError, mapOk } from './result';
```

- [ ] **Step 5: Run it and see it pass, then run every gate**

```bash
pnpm --filter @jeeta/kernel test
pnpm install --frozen-lockfile && pnpm check:catalog && pnpm build && pnpm typecheck && pnpm lint && pnpm arch
grep -c minimumReleaseAgeExclude pnpm-workspace.yaml
```

Expected: `Tests: 3 passed, 3 total`; then `Lockfile is up to date`, `catalog check OK (…)`, `tsc -b tsconfig.build.json` and `tsc -b` with no output, `eslint .` with no output, and `✔ no dependency violations found (…)`. Each command exits 0 except the `grep`, which prints `0` (and therefore exits 1) (pnpm 12 silently adds a `minimumReleaseAgeExclude` entry when an exact pin is younger than 24 h — contracts §11 e.5; no pin of this plan is, and none may be added that way).

- [ ] **Step 6: Commit**

```bash
cd ..   # commits run from the repository root
git add v2/package.json v2/pnpm-workspace.yaml v2/pnpm-lock.yaml v2/tsconfig.base.json v2/tsconfig.json v2/tsconfig.build.json \
  v2/jest.base.cjs v2/eslint.config.mjs v2/.dependency-cruiser.cjs v2/.gitignore v2/.dockerignore v2/tools/check-catalog.cjs v2/libs/kernel
git commit -m "build(v2-workspace): pnpm workspace with the proven toolchain and the kernel Result type"
cd v2
```

### Task 2: Kernel time and identity — `Clock`, `Scheduler`, `Sleeper`, UUIDv7, `FakeClock`

Spec §6.1 ("Zaman `Clock`, kimlik `IdGenerator`, bekleme `Sleeper` portundan gelir"), §6.4 "Saat" and §13.1 ("1 saniyelik tık sahte saat ilerletilerek sınanır"). The real clock and the real timers live in one file, `system.ts`, which is the only file of the pure packages the ESLint rule of Task 11 exempts.

**Files:**
- Create: `v2/libs/kernel/src/clock.ts`, `scheduler.ts`, `system.ts`, `sleeper.ts`, `ids.ts`, `fake-clock.ts`
- Modify: `v2/libs/kernel/src/index.ts`
- Test: `v2/libs/kernel/src/system.spec.ts`, `sleeper.spec.ts`, `ids.spec.ts`, `fake-clock.spec.ts`

**Interfaces:**
- Consumes: `Result` exports of Task 1 (unchanged).
- Produces (all from `@jeeta/kernel`, contracts §3.1):
  - `interface Clock { wallNow(): Date; wallNowIso(): string; monotonicMs(): number }`, `class SystemClock implements Clock`
  - `interface TimerHandle { cancel(): void }`, `interface Scheduler { setTimeout(fn: () => void, ms: number): TimerHandle }`, `class RealScheduler implements Scheduler` (Node timers, `unref()`'d — a pending timer never keeps a process alive)
  - `interface Sleeper { sleep(ms: number, signal?: AbortSignal): Promise<void> }` (rejects with an `Error` named `AbortError` on abort), `class RealSleeper implements Sleeper { constructor(scheduler?: Scheduler) }`
  - `interface IdGenerator { next(): string }`, `class UuidV7Generator implements IdGenerator { constructor(clock?: Clock, randomBytes?: (n: number) => Uint8Array) }` (monotonic within the process, also when the wall clock steps back), `isUuidV7(value: string): boolean` (lower case only), `uuidV7TimestampMs(id: string): number | null`
  - `class FakeClock implements Clock, Scheduler, Sleeper { constructor(startIso = '2026-10-02T00:00:00.000Z'); advance(ms: number): Promise<void>; stepWall(ms: number): void; pendingTimers(): number }` — `advance` moves both clocks, fires due timers in time order then insertion order and lets the work each timer started settle before the next; `stepWall` moves only the wall clock
  - `class SequenceIdGenerator implements IdGenerator { constructor(clock: Clock, prefixSeed = 0) }` — deterministic valid UUIDv7s `<clock ms>-7<seed 3 hex>-8000-<counter 12 hex>`

- [ ] **Step 1: Write the failing tests**

`v2/libs/kernel/src/system.spec.ts`:

```ts
import { RealScheduler, SystemClock, realMacrotask } from './system';

describe('SystemClock', () => {
  it('gives an ISO wall time and a non-decreasing monotonic time', () => {
    const clock = new SystemClock();
    expect(clock.wallNowIso()).toMatch(/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$/);
    const a = clock.monotonicMs();
    const b = clock.monotonicMs();
    expect(b).toBeGreaterThanOrEqual(a);
  });
});

describe('RealScheduler', () => {
  it('fires a timer and never fires a cancelled one', async () => {
    const s = new RealScheduler();
    const fired: string[] = [];
    s.setTimeout(() => fired.push('a'), 5);
    s.setTimeout(() => fired.push('b'), 5).cancel();
    await new Promise<void>((r) => s.setTimeout(r, 30));
    expect(fired).toEqual(['a']);
  });

  it('realMacrotask resolves after queued microtasks ran', async () => {
    const seen: number[] = [];
    void Promise.resolve().then(() => seen.push(1)).then(() => seen.push(2));
    await realMacrotask();
    expect(seen).toEqual([1, 2]);
  });
});
```

`v2/libs/kernel/src/sleeper.spec.ts`:

```ts
import { FakeClock } from './fake-clock';
import { RealSleeper } from './sleeper';

describe('RealSleeper', () => {
  it('resolves after the delay', async () => {
    const t0 = performance.now();
    await new RealSleeper().sleep(20);
    expect(performance.now() - t0).toBeGreaterThanOrEqual(15);
  });

  it('rejects with AbortError when aborted, also when already aborted', async () => {
    const c = new AbortController();
    const p = new RealSleeper().sleep(10_000, c.signal);
    c.abort();
    await expect(p).rejects.toMatchObject({ name: 'AbortError' });
    await expect(new RealSleeper().sleep(1, c.signal)).rejects.toMatchObject({ name: 'AbortError' });
  });
});

describe('FakeClock as a Sleeper', () => {
  it('wakes only when advanced far enough and leaves no timer after an abort', async () => {
    const clock = new FakeClock();
    let woke = false;
    const p = clock.sleep(1_000).then(() => {
      woke = true;
    });
    await clock.advance(999);
    expect(woke).toBe(false);
    await clock.advance(1);
    await p;
    expect(woke).toBe(true);

    const c = new AbortController();
    const q = clock.sleep(5_000, c.signal);
    c.abort();
    await expect(q).rejects.toMatchObject({ name: 'AbortError' });
    expect(clock.pendingTimers()).toBe(0);
  });
});
```

`v2/libs/kernel/src/ids.spec.ts`:

```ts
import type { Clock } from './clock';
import { FakeClock, SequenceIdGenerator } from './fake-clock';
import { UuidV7Generator, isUuidV7, uuidV7TimestampMs } from './ids';

const fixedClock = (iso: string): Clock & { set(iso: string): void } => {
  let ms = Date.parse(iso);
  return {
    wallNow: () => new Date(ms),
    wallNowIso: () => new Date(ms).toISOString(),
    monotonicMs: () => 0,
    set: (next: string) => {
      ms = Date.parse(next);
    },
  };
};

describe('UuidV7Generator', () => {
  it('makes lower-case, hyphenated UUIDv7s carrying the wall-clock millisecond', () => {
    const clock = fixedClock('2026-10-02T12:00:00.123Z');
    const id = new UuidV7Generator(clock).next();
    expect(id).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
    expect(isUuidV7(id)).toBe(true);
    expect(uuidV7TimestampMs(id)).toBe(Date.parse('2026-10-02T12:00:00.123Z'));
  });

  it('is strictly increasing within one millisecond and when the wall clock steps back', () => {
    const clock = fixedClock('2026-10-02T12:00:00.000Z');
    const gen = new UuidV7Generator(clock);
    const ids: string[] = [];
    for (let i = 0; i < 10_000; i++) ids.push(gen.next());   // > 4096: forces the counter overflow path
    clock.set('2026-10-02T11:59:00.000Z');                  // a clock step backwards (spec §6.4)
    for (let i = 0; i < 100; i++) ids.push(gen.next());
    for (let i = 1; i < ids.length; i++) expect(ids[i]! > ids[i - 1]!).toBe(true);
    expect(new Set(ids).size).toBe(ids.length);
  });

  it('uses the injected random source', () => {
    const zeros = (n: number): Uint8Array => new Uint8Array(n);
    const id = new UuidV7Generator(fixedClock('2026-10-02T00:00:00.000Z'), zeros).next();
    expect(id.slice(14)).toBe('7000-8000-000000000000');
  });
});

describe('isUuidV7 / uuidV7TimestampMs', () => {
  it('refuses upper case, other versions and other variants', () => {
    expect(isUuidV7('01900000-0000-7000-8000-000000000001')).toBe(true);
    expect(isUuidV7('01900000-0000-7000-8000-00000000000A')).toBe(false);
    expect(isUuidV7('01900000-0000-4000-8000-000000000001')).toBe(false);
    expect(isUuidV7('01900000-0000-7000-c000-000000000001')).toBe(false);
    expect(uuidV7TimestampMs('not-a-uuid')).toBeNull();
  });
});

describe('SequenceIdGenerator', () => {
  it('is deterministic, valid, ordered, and separates seeds', () => {
    const clock = new FakeClock('2026-10-02T00:00:00.000Z');
    const a = new SequenceIdGenerator(clock);
    const b = new SequenceIdGenerator(clock, 0x0ab);
    const a1 = a.next();
    const a2 = a.next();
    expect(a1).toBe('01a0f9e9-2000-7000-8000-000000000001');
    expect([a1, a2, b.next()].every(isUuidV7)).toBe(true);
    expect(a2 > a1).toBe(true);
    expect(new SequenceIdGenerator(clock).next()).toBe(a1);
    expect(b.next().slice(14, 18)).toBe('70ab');
    expect(() => new SequenceIdGenerator(clock, 0x1000)).toThrow(RangeError);
  });
});
```

`v2/libs/kernel/src/fake-clock.spec.ts`:

```ts
import { FakeClock } from './fake-clock';

describe('FakeClock', () => {
  it('starts at 2026-10-02T00:00:00.000Z with monotonic time 0', () => {
    const c = new FakeClock();
    expect(c.wallNowIso()).toBe('2026-10-02T00:00:00.000Z');
    expect(c.monotonicMs()).toBe(0);
  });

  it('fires due timers in time order, then insertion order, moving both clocks', async () => {
    const c = new FakeClock('2026-10-02T10:00:00.000Z');
    const seen: string[] = [];
    c.setTimeout(() => seen.push(`b@${c.monotonicMs()}`), 200);
    c.setTimeout(() => seen.push(`a@${c.monotonicMs()}`), 100);
    c.setTimeout(() => seen.push(`c@${c.monotonicMs()}`), 200);
    c.setTimeout(() => seen.push('late'), 1_001);
    await c.advance(1_000);
    expect(seen).toEqual(['a@100', 'b@200', 'c@200']);
    expect(c.wallNowIso()).toBe('2026-10-02T10:00:01.000Z');
    expect(c.pendingTimers()).toBe(1);
  });

  it('a self-rescheduling 1 s tick fires exactly 5 times in advance(5000) (spec §13.1)', async () => {
    const c = new FakeClock();
    let ticks = 0;
    const tick = (): void => {
      ticks += 1;
      c.setTimeout(tick, 1_000);
    };
    c.setTimeout(tick, 1_000);
    await c.advance(5_000);
    expect(ticks).toBe(5);
  });

  it('awaits the async work a timer starts before firing the next one', async () => {
    const c = new FakeClock();
    const seen: string[] = [];
    c.setTimeout(() => {
      void (async () => {
        await Promise.resolve();
        await Promise.resolve();
        seen.push('first done');
      })();
    }, 10);
    c.setTimeout(() => seen.push('second'), 20);
    await c.advance(20);
    expect(seen).toEqual(['first done', 'second']);
  });

  it('stepWall moves only the wall clock (a clock step); cancel removes a timer', async () => {
    const c = new FakeClock();
    let fired = false;
    c.setTimeout(() => {
      fired = true;
    }, 500).cancel();
    c.stepWall(-60_000);
    expect(c.wallNowIso()).toBe('2026-10-01T23:59:00.000Z');
    expect(c.monotonicMs()).toBe(0);
    await c.advance(1_000);
    expect(fired).toBe(false);
    expect(c.monotonicMs()).toBe(1_000);
  });

  it('refuses negative or non-finite advances and bad start times', async () => {
    const c = new FakeClock();
    await expect(c.advance(-1)).rejects.toThrow(RangeError);
    await expect(c.advance(Number.NaN)).rejects.toThrow(RangeError);
    expect(() => new FakeClock('yesterday')).toThrow(RangeError);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/kernel test`
Expected: FAIL — four suites with `Cannot find module './system' from 'src/system.spec.ts'` (and `./fake-clock`, `./ids` likewise); `result.spec.ts` still passes.

- [ ] **Step 3: Implement**

`v2/libs/kernel/src/clock.ts`:

```ts
// Spec §6.4 "Saat": every age, timeout, tick schedule and in-memory lease uses monotonicMs(); the wall clock is
// for display and stored timestamps only. Never mix the two in one computation. Exception: a timestamp written
// by ANOTHER process (a JWT's stepUpAt, a heartbeat's `at`) can only be compared with wallNow().
export interface Clock {
  wallNow(): Date;
  /** wallNow().toISOString() */
  wallNowIso(): string;
  /** Monotonic milliseconds since an arbitrary origin (performance.now() in SystemClock). Never jumps. */
  monotonicMs(): number;
}
```

`v2/libs/kernel/src/scheduler.ts`:

```ts
// The only way code outside composition/adapters defers work; delays are monotonic.
export interface TimerHandle {
  cancel(): void;
}
export interface Scheduler {
  setTimeout(fn: () => void, ms: number): TimerHandle;
}
```

`v2/libs/kernel/src/system.ts`:

```ts
// The only file of the pure packages (@jeeta/kernel, @jeeta/contracts, @jeeta/bus, @jeeta/persistence) that
// touches the real clock and real timers (spec §6.1, §13.2 rule 2). ESLint exempts exactly this file.
import type { Clock } from './clock';
import type { Scheduler, TimerHandle } from './scheduler';

/** Wall clock = Date; monotonic clock = performance.now() (never jumps; spec §6.4 "Saat"). */
export class SystemClock implements Clock {
  wallNow(): Date {
    return new Date();
  }
  wallNowIso(): string {
    return new Date().toISOString();
  }
  monotonicMs(): number {
    return performance.now();
  }
}

/** Real timers, unref()'d where the host supports it (Node): a pending timer never keeps a process alive. */
export class RealScheduler implements Scheduler {
  setTimeout(fn: () => void, ms: number): TimerHandle {
    const handle = globalThis.setTimeout(fn, Math.max(0, ms));
    (handle as unknown as { unref?: () => void }).unref?.();
    return { cancel: () => globalThis.clearTimeout(handle) };
  }
}

/** One real macrotask turn: every microtask queued before it has run when it resolves (FakeClock.advance). */
export function realMacrotask(): Promise<void> {
  return new Promise<void>((resolve) => {
    globalThis.setTimeout(resolve, 0);
  });
}
```

`v2/libs/kernel/src/sleeper.ts` (`sleepOn` and `abortError` are internal helpers: `index.ts` does not export them):

```ts
// Spec §6.1 "bekleme Sleeper portundan gelir".
import type { Scheduler } from './scheduler';
import { RealScheduler } from './system';

export interface Sleeper {
  /** Resolves after ms; rejects with an Error named 'AbortError' when signal aborts first. */
  sleep(ms: number, signal?: AbortSignal): Promise<void>;
}

export function abortError(): Error {
  const e = new Error('The operation was aborted');
  e.name = 'AbortError';
  return e;
}

/** Sleeps on a Scheduler (default: RealScheduler, whose timers are unref()'d). */
export function sleepOn(scheduler: Scheduler, ms: number, signal?: AbortSignal): Promise<void> {
  return new Promise<void>((resolve, reject) => {
    if (signal?.aborted) {
      reject(abortError());
      return;
    }
    const onAbort = (): void => {
      timer.cancel();
      reject(abortError());
    };
    const timer = scheduler.setTimeout(() => {
      signal?.removeEventListener('abort', onAbort);
      resolve();
    }, ms);
    signal?.addEventListener('abort', onAbort, { once: true });
  });
}

export class RealSleeper implements Sleeper {
  private readonly scheduler: Scheduler;
  constructor(scheduler?: Scheduler) {
    this.scheduler = scheduler ?? new RealScheduler();
  }
  sleep(ms: number, signal?: AbortSignal): Promise<void> {
    return sleepOn(this.scheduler, ms, signal);
  }
}
```

`v2/libs/kernel/src/ids.ts` (`formatUuid` and `writeTimestamp` are internal helpers shared with `fake-clock.ts`):

```ts
// Spec §1.1 (contracts): every id is a UUIDv7, lower-case, hyphenated, 36 characters, made through IdGenerator.
import type { Clock } from './clock';
import { SystemClock } from './system';

export interface IdGenerator {
  /** UUIDv7, lower-case, hyphenated. */
  next(): string;
}

const UUID_V7_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

export function isUuidV7(value: string): boolean {
  return UUID_V7_RE.test(value);
}

/** The 48-bit unix-millisecond timestamp of a UUIDv7; null when the value is not one. */
export function uuidV7TimestampMs(id: string): number | null {
  if (!isUuidV7(id)) return null;
  return Number.parseInt(id.slice(0, 8) + id.slice(9, 13), 16);
}

const HEX: readonly string[] = Array.from({ length: 256 }, (_, i) => i.toString(16).padStart(2, '0'));

/** Formats 16 bytes as 8-4-4-4-12 lower-case hex. */
export function formatUuid(bytes: Uint8Array): string {
  let s = '';
  for (let i = 0; i < 16; i++) {
    if (i === 4 || i === 6 || i === 8 || i === 10) s += '-';
    s += HEX[bytes[i] ?? 0];
  }
  return s;
}

/** Writes the 48-bit millisecond timestamp big-endian into bytes[0..5]. */
export function writeTimestamp(bytes: Uint8Array, ms: number): void {
  let t = ms;
  for (let i = 5; i >= 0; i--) {
    bytes[i] = t % 256;
    t = Math.floor(t / 256);
  }
}

const defaultRandomBytes = (n: number): Uint8Array => globalThis.crypto.getRandomValues(new Uint8Array(n));

/** RFC 9562 UUIDv7. Monotonic within the process: the 12-bit rand_a field is a counter, seeded at random below
 *  0x800 for every new millisecond and incremented within one; on overflow, or when the wall clock steps back,
 *  the generator keeps using its last millisecond (+1 on overflow), so ids never go backwards. */
export class UuidV7Generator implements IdGenerator {
  private readonly clock: Clock;
  private readonly randomBytes: (n: number) => Uint8Array;
  private lastMs = -1;
  private counter = 0;

  constructor(clock?: Clock, randomBytes?: (n: number) => Uint8Array) {
    this.clock = clock ?? new SystemClock();
    this.randomBytes = randomBytes ?? defaultRandomBytes;
  }

  next(): string {
    const now = this.clock.wallNow().getTime();
    if (now > this.lastMs) {
      this.lastMs = now;
      this.counter = this.seed();
    } else {
      this.counter += 1;
      if (this.counter > 0xfff) {
        this.lastMs += 1;
        this.counter = this.seed();
      }
    }
    const rand = this.randomBytes(8);
    const bytes = new Uint8Array(16);
    writeTimestamp(bytes, this.lastMs);
    bytes[6] = 0x70 | ((this.counter >> 8) & 0x0f);
    bytes[7] = this.counter & 0xff;
    bytes[8] = 0x80 | ((rand[0] ?? 0) & 0x3f);
    for (let i = 1; i < 8; i++) bytes[8 + i] = rand[i] ?? 0;
    return formatUuid(bytes);
  }

  private seed(): number {
    const r = this.randomBytes(2);
    return (((r[0] ?? 0) << 8) | (r[1] ?? 0)) & 0x7ff;
  }
}
```

`v2/libs/kernel/src/fake-clock.ts`:

```ts
// For tests; framework-free so domain tests can use it (spec §13.1: the 1 s tick is tested by advancing a fake
// clock, never with real timers).
import type { Clock } from './clock';
import type { IdGenerator } from './ids';
import { formatUuid, writeTimestamp } from './ids';
import type { Scheduler, TimerHandle } from './scheduler';
import type { Sleeper } from './sleeper';
import { sleepOn } from './sleeper';
import { realMacrotask } from './system';

interface FakeTimer {
  readonly seq: number;
  readonly at: number;
  readonly fn: () => void;
}

/** Upper bound on timers fired by one advance(): a callback that keeps rescheduling itself at 0 ms is a bug. */
const MAX_FIRES_PER_ADVANCE = 100_000;

export class FakeClock implements Clock, Scheduler, Sleeper {
  private wallMs: number;
  private mono = 0;
  private seq = 0;
  private timers: FakeTimer[] = [];

  constructor(startIso = '2026-10-02T00:00:00.000Z') {
    const parsed = Date.parse(startIso);
    if (Number.isNaN(parsed)) throw new RangeError(`FakeClock: not an ISO time: ${startIso}`);
    this.wallMs = parsed;
  }

  wallNow(): Date {
    return new Date(this.wallMs);
  }
  wallNowIso(): string {
    return new Date(this.wallMs).toISOString();
  }
  monotonicMs(): number {
    return this.mono;
  }

  setTimeout(fn: () => void, ms: number): TimerHandle {
    const timer: FakeTimer = { seq: this.seq++, at: this.mono + Math.max(0, ms), fn };
    this.timers.push(timer);
    return {
      cancel: () => {
        this.timers = this.timers.filter((t) => t !== timer);
      },
    };
  }

  sleep(ms: number, signal?: AbortSignal): Promise<void> {
    return sleepOn(this, ms, signal);
  }

  /** Moves BOTH clocks forward, firing due timers in order and awaiting queued microtasks after each. */
  async advance(ms: number): Promise<void> {
    if (!Number.isFinite(ms) || ms < 0) throw new RangeError(`FakeClock.advance expects ms >= 0, got ${ms}`);
    const target = this.mono + ms;
    await realMacrotask();
    for (let fired = 0; ; fired++) {
      if (fired > MAX_FIRES_PER_ADVANCE) throw new Error('FakeClock.advance: too many timers fired (a 0 ms loop?)');
      const due = this.nextDue(target);
      if (!due) break;
      this.timers = this.timers.filter((t) => t !== due);
      this.wallMs += due.at - this.mono;
      this.mono = due.at;
      due.fn();
      await realMacrotask();
    }
    this.wallMs += target - this.mono;
    this.mono = target;
    await realMacrotask();
  }

  /** Moves only the wall clock (a clock step, spec §6.4); monotonic time and timers are unaffected. */
  stepWall(ms: number): void {
    this.wallMs += ms;
  }

  pendingTimers(): number {
    return this.timers.length;
  }

  private nextDue(target: number): FakeTimer | undefined {
    let best: FakeTimer | undefined;
    for (const t of this.timers) {
      if (t.at > target) continue;
      if (!best || t.at < best.at || (t.at === best.at && t.seq < best.seq)) best = t;
    }
    return best;
  }
}

/** Deterministic, valid UUIDv7s: the clock's wall time as the timestamp, `prefixSeed` (0..0xfff) in rand_a and a
 *  counter in rand_b, so two generators with different seeds never collide and ids sort in creation order while
 *  the clock does not step back. */
export class SequenceIdGenerator implements IdGenerator {
  private readonly clock: Clock;
  private readonly prefixSeed: number;
  private n = 0;

  constructor(clock: Clock, prefixSeed = 0) {
    if (!Number.isInteger(prefixSeed) || prefixSeed < 0 || prefixSeed > 0xfff) {
      throw new RangeError(`SequenceIdGenerator: prefixSeed must be 0..4095, got ${prefixSeed}`);
    }
    this.clock = clock;
    this.prefixSeed = prefixSeed;
  }

  next(): string {
    this.n += 1;
    const bytes = new Uint8Array(16);
    writeTimestamp(bytes, this.clock.wallNow().getTime());
    bytes[6] = 0x70 | ((this.prefixSeed >> 8) & 0x0f);
    bytes[7] = this.prefixSeed & 0xff;
    bytes[8] = 0x80;
    let c = this.n;
    for (let i = 15; i >= 9; i--) {
      bytes[i] = c % 256;
      c = Math.floor(c / 256);
    }
    return formatUuid(bytes);
  }
}
```

Replace `v2/libs/kernel/src/index.ts` with:

```ts
// @jeeta/kernel — public API (contracts §3.1); completed by Task 3.
export type { Ok, Err, Result, DomainError } from './result';
export { ok, err, isOk, isErr, domainError, mapOk } from './result';
export type { Clock } from './clock';
export type { TimerHandle, Scheduler } from './scheduler';
export type { Sleeper } from './sleeper';
export type { IdGenerator } from './ids';
export { SystemClock, RealScheduler } from './system';
export { RealSleeper } from './sleeper';
export { UuidV7Generator, isUuidV7, uuidV7TimestampMs } from './ids';
export { FakeClock, SequenceIdGenerator } from './fake-clock';
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/kernel test && pnpm typecheck && pnpm lint`
Expected: `Test Suites: 5 passed, 5 total`, `Tests: 20 passed, 20 total`; `tsc -b` and `eslint .` print nothing.

- [ ] **Step 5: Commit**

```bash
cd ..   # commits run from the repository root
git add v2/libs/kernel/src
git commit -m "feat(v2-kernel): clock, scheduler, sleeper, UUIDv7 ids and the fake clock"
cd v2
```

### Task 3: Kernel lifts — `withTimeout`, `withRetry`, address rules, phone keys

Spec Ek A row `@jeeta/kernel`: v1's `retry.util.ts`, `util/with-timeout.ts`, `util/email-address.ts`, `marketing/utils/lead-normalize.ts`, "`Clock`/`Sleeper` alacak biçimde, strict düzeltmeleriyle". Every lift is a copy; the v1 files stay as they are.

**Files:**
- Copy: `backend/src/common/util/with-timeout.ts` → `v2/libs/kernel/src/with-timeout.ts` (then replace its content, Step 3a)
- Copy: `backend/src/common/retry.util.ts` → `v2/libs/kernel/src/retry.ts` (then edit, Step 3b)
- Copy: `backend/src/common/util/email-address.ts` → `v2/libs/kernel/src/email-address.ts` (then edit, Step 3c)
- Copy: `backend/src/modules/marketing/utils/lead-normalize.ts` → `v2/libs/kernel/src/phone-normalize.ts` (then edit, Step 3d)
- Create: `v2/libs/kernel/src/misc.ts`
- Modify: `v2/libs/kernel/src/index.ts` (final public API)
- Test: `v2/libs/kernel/src/with-timeout.spec.ts`, `retry.spec.ts`, `email-address.spec.ts`, `phone-normalize.spec.ts`

**Interfaces:**
- Consumes: `Sleeper`, `FakeClock` (Task 2).
- Produces (from `@jeeta/kernel`, contracts §3.1):
  - `class TimeoutError extends Error { readonly label: string; readonly ms: number }`, `withTimeout<T>(promise: PromiseLike<T>, ms: number, opts: { sleeper: Sleeper; label?: string }): Promise<T>`
  - `interface RetryOptions<T> { attempts: number; shouldRetry: (o: { result?: T; error?: unknown }) => boolean; delayMs: (attempt: number) => number; sleeper: Sleeper; signal?: AbortSignal }`, `withRetry<T>(fn: () => Promise<T>, opts: RetryOptions<T>): Promise<T>` (attempts < 1 → `RangeError`; abort → `AbortError`)
  - `MAX_ADDRESS_LENGTH` (`254`), `SINGLE_ADDRESS_RE`, `class HeaderInjectionError`, `hasHeaderInjection(value)`, `assertNoHeaderInjection(value, field?)`, `isSingleAddress(value)`, `normalizeAddress(value)`
  - `normalizePhone(phone?)`, `normalizeEmail(email?)`, `localMsisdnVariants(phoneNormalized)`, `toE164(raw?)`, `phoneIdentityVariants(raw?)`
  - `assertNever(value: never, message?: string): never`

- [ ] **Step 1: Write the failing tests**

`v2/libs/kernel/src/with-timeout.spec.ts`:

```ts
import { FakeClock } from './fake-clock';
import { TimeoutError, withTimeout } from './with-timeout';

describe('withTimeout', () => {
  it('resolves with the value and leaves no timer behind', async () => {
    const clock = new FakeClock();
    await expect(withTimeout(Promise.resolve(7), 1_000, { sleeper: clock })).resolves.toBe(7);
    await clock.advance(0);
    expect(clock.pendingTimers()).toBe(0);
  });

  it('rejects with TimeoutError carrying label and ms once the sleeper says time is up', async () => {
    const clock = new FakeClock();
    const never = new Promise<number>(() => undefined);
    const p = withTimeout(never, 1_000, { sleeper: clock, label: 'smtp prepare' });
    const settled = p.catch((e: unknown) => e);
    await clock.advance(1_000);
    const e = await settled;
    expect(e).toBeInstanceOf(TimeoutError);
    expect(e).toMatchObject({ label: 'smtp prepare', ms: 1_000, message: 'smtp prepare timed out after 1000ms' });
  });

  it('passes the original rejection through', async () => {
    const clock = new FakeClock();
    const boom = new Error('boom');
    await expect(withTimeout(Promise.reject(boom), 1_000, { sleeper: clock })).rejects.toBe(boom);
  });
});
```

`v2/libs/kernel/src/retry.spec.ts`:

```ts
import { FakeClock } from './fake-clock';
import { withRetry } from './retry';

describe('withRetry', () => {
  it('retries a thrown error after delayMs(attempt) on the sleeper and returns the first good result', async () => {
    const clock = new FakeClock();
    const startedAt: number[] = [];
    let calls = 0;
    const p = withRetry(
      () => {
        startedAt.push(clock.monotonicMs());
        calls += 1;
        return calls < 3 ? Promise.reject(new Error('transient')) : Promise.resolve('ok');
      },
      { attempts: 5, shouldRetry: (o) => o.error !== undefined, delayMs: (n) => n * 100, sleeper: clock },
    );
    await clock.advance(1_000);
    await expect(p).resolves.toBe('ok');
    expect(startedAt).toEqual([0, 100, 300]);
  });

  it('returns the last retriable result, and rethrows the last error, when attempts run out', async () => {
    const clock = new FakeClock();
    const r = withRetry(() => Promise.resolve('busy'), { attempts: 2, shouldRetry: (o) => o.result === 'busy', delayMs: () => 10, sleeper: clock });
    await clock.advance(10);
    await expect(r).resolves.toBe('busy');

    const last = new Error('second');
    let n = 0;
    const t = withRetry(() => Promise.reject(n++ === 0 ? new Error('first') : last), {
      attempts: 2, shouldRetry: () => true, delayMs: () => 10, sleeper: clock,
    });
    const settled = t.catch((e: unknown) => e);
    await clock.advance(10);
    expect(await settled).toBe(last);
  });

  it('never sleeps after a non-retriable outcome, refuses attempts < 1 and stops on abort', async () => {
    const clock = new FakeClock();
    await expect(withRetry(() => Promise.resolve(1), { attempts: 3, shouldRetry: () => false, delayMs: () => 10, sleeper: clock })).resolves.toBe(1);
    expect(clock.pendingTimers()).toBe(0);
    await expect(withRetry(() => Promise.resolve(1), { attempts: 0, shouldRetry: () => false, delayMs: () => 0, sleeper: clock })).rejects.toThrow(RangeError);

    const c = new AbortController();
    const p = withRetry(() => Promise.reject(new Error('x')), { attempts: 3, shouldRetry: () => true, delayMs: () => 1_000, sleeper: clock, signal: c.signal });
    const settled = p.catch((e: unknown) => e);
    await clock.advance(0);
    c.abort();
    expect(await settled).toMatchObject({ name: 'AbortError' });
  });
});
```

`v2/libs/kernel/src/email-address.spec.ts`:

```ts
import {
  HeaderInjectionError, MAX_ADDRESS_LENGTH, assertNoHeaderInjection, hasHeaderInjection, isSingleAddress, normalizeAddress,
} from './email-address';

// Synthetic addresses only (example.com / example.org, RFC 2606).
describe('email-address', () => {
  it('accepts exactly one bare address, padded or plus-addressed', () => {
    expect(isSingleAddress('musteri@example.com')).toBe(true);
    expect(isSingleAddress('  musteri+etiket@sub.example.org  ')).toBe(true);
  });

  it('refuses list forms, display names, missing dots, over-long and empty values', () => {
    for (const v of ['a@example.com, b@example.com', 'a@example.com; b@example.com', '"A" <a@example.com>',
      'a@localhost', '', '   ', null, undefined, `${'a'.repeat(MAX_ADDRESS_LENGTH)}@example.com`]) {
      expect(isSingleAddress(v)).toBe(false);
    }
  });

  it('refuses CR, LF and NUL anywhere, even at the end (header injection, spec §7.2 step 1)', () => {
    for (const v of ['a@example.com\r\nBcc: b@example.org', 'a@example.com\n', 'a@exa\u0000mple.com']) {
      expect(hasHeaderInjection(v)).toBe(true);
      expect(isSingleAddress(v)).toBe(false);
    }
    expect(() => assertNoHeaderInjection('Konu\r\nX-Evil: 1', 'Subject')).toThrow(HeaderInjectionError);
    expect(() => assertNoHeaderInjection('Konu\r\nX-Evil: 1', 'Subject')).toThrow('Subject contains a line break');
    expect(assertNoHeaderInjection('Merhaba', 'Subject')).toBe('Merhaba');
  });

  it('normalizeAddress trims and lower-cases without judging validity', () => {
    expect(normalizeAddress('  Musteri@Example.COM ')).toBe('musteri@example.com');
    expect(normalizeAddress('not an address')).toBe('not an address');
    expect(normalizeAddress('   ')).toBeNull();
  });
});
```

`v2/libs/kernel/src/phone-normalize.spec.ts`:

```ts
import { localMsisdnVariants, normalizeEmail, normalizePhone, phoneIdentityVariants, toE164 } from './phone-normalize';

// Synthetic numbers only: the Turkish shape uses the unassigned mobile prefix 500 (5000000001); the foreign one is
// in the UK's range reserved for fiction (+44 7700 900xxx).
describe('phone-normalize', () => {
  it('normalizePhone keeps digits only; normalizeEmail trims and lower-cases', () => {
    expect(normalizePhone('+90 (500) 000-00-01')).toBe('905000000001');
    expect(normalizePhone(' - ')).toBeNull();
    expect(normalizeEmail(' A@Example.COM ')).toBe('a@example.com');
    expect(normalizeEmail('')).toBeNull();
  });

  it('toE164 maps every national shape to +90, keeps stated country codes', () => {
    for (const raw of ['05000000001', '5000000001', '905000000001', '+90 500 000 00 01', '0090 500 000 00 01']) {
      expect(toE164(raw)).toBe('+905000000001');
    }
    expect(toE164('+44 7700 900123')).toBe('+447700900123');
    expect(toE164('0044 7700 900123')).toBe('+447700900123');
    expect(toE164('abc')).toBeNull();
  });

  it('localMsisdnVariants and phoneIdentityVariants enumerate every stored spelling', () => {
    expect(localMsisdnVariants('905000000001')).toEqual(['5000000001', '05000000001', '905000000001']);
    expect(localMsisdnVariants('00905000000001')).toEqual(['5000000001', '05000000001', '905000000001']);
    expect(localMsisdnVariants('447700900123')).toEqual(['447700900123']);
    expect(phoneIdentityVariants('+905000000001').sort()).toEqual(
      ['+05000000001', '+5000000001', '+905000000001', '05000000001', '5000000001', '905000000001'].sort(),
    );
    expect(phoneIdentityVariants('')).toEqual([]);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/kernel test`
Expected: FAIL — `Cannot find module './with-timeout' from 'src/with-timeout.spec.ts'`, and likewise for `./retry`, `./email-address`, `./phone-normalize`.

- [ ] **Step 3: Implement**

Copy the four v1 files (run from `v2/`; the paths are relative to the repository root, the sources are not modified):

```bash
(cd .. && cp backend/src/common/util/with-timeout.ts v2/libs/kernel/src/with-timeout.ts \
  && cp backend/src/common/retry.util.ts v2/libs/kernel/src/retry.ts \
  && cp backend/src/common/util/email-address.ts v2/libs/kernel/src/email-address.ts \
  && cp backend/src/modules/marketing/utils/lead-normalize.ts v2/libs/kernel/src/phone-normalize.ts)
```

**3a — `with-timeout.ts`.** v1's timer is a raw `setTimeout` and its third parameter a positional label; v2 races a `Sleeper` (spec §6.1) and takes an options object (contracts §3.1). Every line changes, so replace the copied content with:

```ts
/**
 * Races a promise against a bounded timeout (lifted from v1 `backend/src/common/util/with-timeout.ts`). The timer
 * is a Sleeper (spec §6.1), so a FakeClock drives it in tests; the sleeper's wait is aborted as soon as the promise
 * settles, so no timer outlives the race.
 */
import type { Sleeper } from './sleeper';

export class TimeoutError extends Error {
  readonly label: string;
  readonly ms: number;
  constructor(label: string, ms: number) {
    super(`${label} timed out after ${ms}ms`);
    this.name = 'TimeoutError';
    this.label = label;
    this.ms = ms;
  }
}

/** Rejects with TimeoutError after ms; the sleeper's wait is aborted when the promise settles first. */
export function withTimeout<T>(
  promise: PromiseLike<T>,
  ms: number,
  opts: { sleeper: Sleeper; label?: string },
): Promise<T> {
  const label = opts.label ?? 'operation';
  const timer = new AbortController();
  return new Promise<T>((resolve, reject) => {
    opts.sleeper.sleep(ms, timer.signal).then(
      () => reject(new TimeoutError(label, ms)),
      () => undefined, // aborted: the promise settled first
    );
    Promise.resolve(promise).then(
      (value) => {
        timer.abort();
        resolve(value);
      },
      (error: unknown) => {
        timer.abort();
        reject(error instanceof Error ? error : new Error(String(error)));
      },
    );
  });
}
```

**3b — `retry.ts`.** Five edits; the algorithm (sleep only between attempts, last result or last error at the end) is v1's.

Before (line 1):

```ts
/** Bounded in-process retry with caller-defined backoff. */
export interface RetryOptions<T> {
```

After:

```ts
/** Bounded in-process retry with caller-defined backoff (lifted from v1 `backend/src/common/retry.util.ts`; it sleeps
 *  through the Sleeper port, spec §6.1). */
import type { Sleeper } from './sleeper';
import { abortError } from './sleeper';

export interface RetryOptions<T> {
```

Before (lines 10–14):

```ts
  /** Injectable for tests; defaults to a real setTimeout sleep. */
  sleep?: (ms: number) => Promise<void>;
}

const realSleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));
```

After:

```ts
  /** The backoff waits here (FakeClock in tests, RealSleeper in production). */
  sleeper: Sleeper;
  /** Aborting stops the retries: the pending wait rejects with an AbortError and no further attempt starts. */
  signal?: AbortSignal;
}
```

Before (line 23):

```ts
  const sleep = opts.sleep ?? realSleep;
```

After:

```ts
  if (!Number.isInteger(opts.attempts) || opts.attempts < 1) {
    throw new RangeError(`withRetry: attempts must be an integer >= 1, got ${opts.attempts}`);
  }
```

Before (lines 28–29):

```ts
  for (let attempt = 1; attempt <= opts.attempts; attempt++) {
    threw = false;
```

After:

```ts
  for (let attempt = 1; attempt <= opts.attempts; attempt++) {
    if (opts.signal?.aborted) throw abortError();
    threw = false;
```

Before (line 47):

```ts
    await sleep(opts.delayMs(attempt));
```

After:

```ts
    await opts.sleeper.sleep(opts.delayMs(attempt), opts.signal);
```

The file now reads:

```ts
/** Bounded in-process retry with caller-defined backoff (lifted from v1 `backend/src/common/retry.util.ts`; it sleeps
 *  through the Sleeper port, spec §6.1). */
import type { Sleeper } from './sleeper';
import { abortError } from './sleeper';

export interface RetryOptions<T> {
  /** Total attempts (>= 1). */
  attempts: number;
  /** Retry when the call THREW (`error` set) or returned a retriable RESULT. */
  shouldRetry: (outcome: { result?: T; error?: unknown }) => boolean;
  /** Backoff before the next attempt; `attempt` is the 1-based index of the
   *  attempt that just failed (so the first delay is delayMs(1)). */
  delayMs: (attempt: number) => number;
  /** The backoff waits here (FakeClock in tests, RealSleeper in production). */
  sleeper: Sleeper;
  /** Aborting stops the retries: the pending wait rejects with an AbortError and no further attempt starts. */
  signal?: AbortSignal;
}

/**
 * Run `fn`, retrying transient failures up to `attempts` times. A failure is
 * either a thrown error or a returned result the caller flags via `shouldRetry`.
 * Sleeps BETWEEN attempts only (never after the last). Returns the last result
 * or rethrows the last error once attempts are exhausted.
 */
export async function withRetry<T>(fn: () => Promise<T>, opts: RetryOptions<T>): Promise<T> {
  if (!Number.isInteger(opts.attempts) || opts.attempts < 1) {
    throw new RangeError(`withRetry: attempts must be an integer >= 1, got ${opts.attempts}`);
  }
  let lastError: unknown;
  let lastResult: T | undefined;
  let threw = false;

  for (let attempt = 1; attempt <= opts.attempts; attempt++) {
    if (opts.signal?.aborted) throw abortError();
    threw = false;
    try {
      lastResult = await fn();
    } catch (e) {
      threw = true;
      lastError = e;
    }

    const isLast = attempt === opts.attempts;
    const wantRetry = threw
      ? opts.shouldRetry({ error: lastError })
      : opts.shouldRetry({ result: lastResult });

    if (!wantRetry) {
      if (threw) throw lastError;
      return lastResult as T;
    }
    if (isLast) break;
    await opts.sleeper.sleep(opts.delayMs(attempt), opts.signal);
  }

  if (threw) throw lastError;
  return lastResult as T;
}
```

**3c — `email-address.ts`.** Two edits; every function is unchanged.

Before (lines 1–18): v1's file comment, which describes v1 call sites. After (the v2 requirement instead):

```ts
/**
 * One recipient, always — and no recipient may write a header (lifted unchanged from v1
 * `backend/src/common/util/email-address.ts`; only this comment is new). v2 rule (spec §7.2 step 1): a send has
 * exactly one recipient and no header value may contain CR, LF or NUL; the check runs twice, in the mail gateway
 * and again in the transport adapter.
 */
```

Before:

```ts
const HEADER_BREAK_RE = /[\r\n\u0000]/;
```

After (ESLint's `no-control-regex` rejects the NUL the rule exists for):

```ts
// eslint-disable-next-line no-control-regex -- NUL is one of the three bytes this rule exists to refuse
const HEADER_BREAK_RE = /[\r\n\u0000]/;
```

**3d — `phone-normalize.ts`.** Delete `toIysMsisdn` (v1 lines 118–144; İYS is out of v2's scope) and replace the four doc comments, which describe v1 call sites and use v1-era example numbers, with v2 ones. The code of the five remaining functions is byte-for-byte v1's (only comment lines differ). The file then reads:

```ts
/**
 * Phone and e-mail match keys (lifted from v1 `backend/src/modules/marketing/utils/lead-normalize.ts`: the code of
 * the five functions is unchanged, v1's İYS helper `toIysMsisdn` is not carried over, and the comments are
 * rewritten for v2).
 *
 * Phone: digits only (spaces, dashes, parentheses and the leading `+` dropped) so the same number written
 * different ways collides; a leading `00` stays and is reconciled by `localMsisdnVariants`. E-mail: trimmed and
 * lower-cased. Both return null for empty or blank input, so absent contact data never matches.
 */
export function normalizePhone(phone?: string | null): string | null {
  if (!phone) return null;
  const digits = phone.replace(/[^0-9]/g, '');
  return digits.length ? digits : null;
}

export function normalizeEmail(email?: string | null): string | null {
  if (!email) return null;
  const v = email.trim().toLowerCase();
  return v.length ? v : null;
}

/**
 * Every spelling a digits-only Turkish mobile number (see `normalizePhone`) may be stored under: bare 10 digits,
 * `0` + 10 digits, `90` + 10 digits. A leading `00` international prefix is dropped first. Input that does not
 * reduce to 10 digits is returned unchanged as the only candidate, so a foreign or malformed number still gets
 * an exact-match attempt.
 */
export function localMsisdnVariants(phoneNormalized: string): string[] {
  let d = phoneNormalized;
  if (d.length >= 12 && d.startsWith('00')) d = d.slice(2);
  if (d.length === 12 && d.startsWith('90')) d = d.slice(2);
  else if (d.length === 11 && d.startsWith('0')) d = d.slice(1);
  if (d.length !== 10) return [phoneNormalized];
  return [d, `0${d}`, `90${d}`];
}

/**
 * The canonical E.164 spelling (`+<digits>`) of a channel address. A leading `+` or `00` means the caller stated a
 * country code and is taken at its word; otherwise the national shapes `0XXXXXXXXXX`, bare `XXXXXXXXXX` and
 * `90XXXXXXXXXX` become `+90XXXXXXXXXX`. A foreign number is not refused: it keeps its digits behind a `+`.
 */
export function toE164(raw?: string | null): string | null {
  const src = (raw ?? '').trim();
  let d = src.replace(/\D/g, '');
  if (!d) return null;

  const international = src.startsWith('+') || d.startsWith('00');
  if (d.startsWith('00')) d = d.slice(2);
  if (international) return `+${d}`;

  if (d.length === 12 && d.startsWith('90')) d = d.slice(2);
  else if (d.length === 11 && d.startsWith('0')) d = d.slice(1);
  if (d.length === 10) return `+90${d}`;
  return `+${d}`;
}

/**
 * Every spelling a phone identity for this number may be stored under (with and without `+`, for each of
 * `localMsisdnVariants`); an exact-match lookup on one spelling would miss a row written by another path.
 */
export function phoneIdentityVariants(raw?: string | null): string[] {
  const digits = (raw ?? '').replace(/\D/g, '');
  if (!digits) return [];
  const out = new Set<string>();
  for (const b of localMsisdnVariants(digits)) {
    out.add(b);
    out.add(`+${b}`);
  }
  return [...out];
}
```

`v2/libs/kernel/src/misc.ts`:

```ts
/** Exhaustiveness guard for switch statements over unions. */
export function assertNever(value: never, message?: string): never {
  throw new Error(message ?? `unexpected value: ${JSON.stringify(value)}`);
}
```

Replace `v2/libs/kernel/src/index.ts` with the complete public API of contracts §3.1:

```ts
// @jeeta/kernel — the complete public API of docs/v2/contracts.md §3.1. Browser-safe: no node:* import.
export type { Ok, Err, Result, DomainError } from './result';
export { ok, err, isOk, isErr, domainError, mapOk } from './result';
export type { Clock } from './clock';
export type { TimerHandle, Scheduler } from './scheduler';
export type { Sleeper } from './sleeper';
export type { IdGenerator } from './ids';
export type { RetryOptions } from './retry';
export { SystemClock, RealScheduler } from './system';
export { RealSleeper } from './sleeper';
export { UuidV7Generator, isUuidV7, uuidV7TimestampMs } from './ids';
export { FakeClock, SequenceIdGenerator } from './fake-clock';
export { TimeoutError, withTimeout } from './with-timeout';
export { withRetry } from './retry';
export {
  MAX_ADDRESS_LENGTH, SINGLE_ADDRESS_RE, HeaderInjectionError, hasHeaderInjection, assertNoHeaderInjection,
  isSingleAddress, normalizeAddress,
} from './email-address';
export { normalizePhone, normalizeEmail, localMsisdnVariants, toE164, phoneIdentityVariants } from './phone-normalize';
export { assertNever } from './misc';
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/kernel test && pnpm typecheck && pnpm lint && pnpm arch`
Expected: `Test Suites: 9 passed, 9 total`, `Tests: 33 passed, 33 total`; `tsc -b` and `eslint .` print nothing; `✔ no dependency violations found (…)`.

Check that the v1 sources are untouched: `git status --short -- ../backend` prints nothing.

- [ ] **Step 5: Commit**

```bash
cd ..   # commits run from the repository root
git add v2/libs/kernel/src
git commit -m "feat(v2-kernel): lift withTimeout, withRetry, address rules and phone keys onto the kernel ports"
cd v2
```

### Task 4: The contracts extractor (`v2/tools/contracts-extract`)

A TypeScript port of the extractor that proved contracts.md type-checks (`extract.py` of the integration step), narrowed to the contracts package: every fenced `ts` block whose first line names a file under `v2/libs/contracts/src/` is that file; the parts of one file are concatenated in document order; a line `// v2/<path>.ts` at column 0 inside a block starts another file (the same split rule as the proven extractor); `index.ts` is generated and re-exports every module except `probe-marker`. New here (A9): each `export declare function <name><signature>;` line is replaced by a fragment that must define exactly that signature, and every generated file starts with a GENERATED header line. This task builds and unit-tests the tool on a synthetic document; Task 5 runs it on the real one.

**Files:**
- Create: `v2/tools/contracts-extract/package.json`, `tsconfig.json`, `tsconfig.build.json`, `jest.config.cjs`
- Create: `v2/tools/contracts-extract/src/extract.ts` (pure), `src/files.ts` (file system), `src/cli.ts`
- Modify: `v2/package.json` (scripts `contracts:extract`, `contracts:check`), `v2/tsconfig.json`, `v2/tsconfig.build.json`
- Test: `v2/tools/contracts-extract/src/extract.spec.ts`

**Interfaces:**
- Consumes: nothing from other packages (Node built-ins only).
- Produces:
  - `extract.ts`: `CONTRACTS_PREFIX = 'v2/libs/contracts/src/'`, `GENERATED_HEADER` (the A9 line), `codeBlocks(doc: string): CodeBlock[]`, `contractParts(doc: string): Map<string, string[]>`, `declaredFunctions(module: string, content: string): DeclaredFunction[]`, `fragmentPath(module: string, name: string): string` (`'rpc/admit.ts', 'admitRequest'` → `'rpc/admit.admitRequest.ts'`), `spliceImplementations(module, content, readFragment): string`, `indexSource(modules): string`, `generateContracts(doc: string, readFragment: (fragment: string) => string | null): Map<string, string>` (relative path → content, sorted)
  - `files.ts`: `interface ExtractPaths { doc: string; outDir: string; implDir: string }`, `defaultPaths(v2Root?)` (doc `<repo>/docs/v2/contracts.md`, out `v2/libs/contracts/src`, impl `v2/tools/contracts-extract/impl`), `generateFromDisk(paths)`, `listTs(dir)`, `compareWithDisk(expected, outDir): Drift` with `Drift = { missing: string[]; extra: string[]; changed: Array<{ file: string; line: number }> }`, `hasDrift(d)`, `writeTree(expected, outDir)` (the directory ends up holding exactly the generated set)
  - `pnpm contracts:extract` (writes, prints `contracts extracted: <n> files into …`) and `pnpm contracts:check` (prints `contracts in sync with docs/v2/contracts.md (<n> files)` and exits 0, or lists `MISSING` / `EXTRA` / `CHANGED <file> (first difference at line <n>)` and exits 1)

- [ ] **Step 1: Create the package and write the failing test**

`v2/tools/contracts-extract/package.json`:

```json
{
  "name": "@jeeta/contracts-extract",
  "version": "0.0.0",
  "private": true,
  "description": "Generates libs/contracts/src from docs/v2/contracts.md and checks that the two never drift.",
  "scripts": {
    "test": "jest --config jest.config.cjs"
  }
}
```

`v2/tools/contracts-extract/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/contracts-extract.tsbuildinfo",
    "types": ["node", "jest"]
  },
  "include": ["src/**/*.ts"]
}
```

`v2/tools/contracts-extract/tsconfig.build.json`:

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
  "exclude": ["src/**/*.spec.ts"]
}
```

`v2/tools/contracts-extract/jest.config.cjs`:

```js
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'contracts-extract',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts'],
};
```

`v2/tools/contracts-extract/src/extract.spec.ts`:

```ts
import {
  GENERATED_HEADER, codeBlocks, contractParts, declaredFunctions, fragmentPath, generateContracts, indexSource,
  spliceImplementations,
} from './extract';

const fence = '```';
const doc = [
  '# A document',
  `${fence}ts`,
  '// v2/libs/contracts/src/a.ts (part 1)',
  'export const A = 1;',
  fence,
  'prose',
  `${fence}ts`,
  '// v2/libs/kernel/src/index.ts — not a contracts file',
  'export declare function k(): void;',
  fence,
  `${fence}sql`,
  '-- v2/libs/contracts/src/a.ts is mentioned but this is sql',
  fence,
  `${fence}ts`,
  '// v2/libs/contracts/src/a.ts (part 2)',
  'export declare function twice(n: number): number;  // n * 2',
  '// v2/libs/contracts/src/sub/b.ts',
  'export const B = 2;',
  fence,
  '',
].join('\n');

const fragments: Record<string, string> = {
  'a.twice.ts': 'export function twice(n: number): number {\n  return n * 2;\n}\n',
};
const read = (f: string): string | null => fragments[f] ?? null;

describe('codeBlocks / contractParts', () => {
  it('finds fenced blocks with their language and first body line', () => {
    expect(codeBlocks(doc).map((b) => [b.lang, b.startLine])).toEqual([['ts', 3], ['ts', 8], ['sql', 12], ['ts', 15]]);
  });

  it('keeps only ts blocks under v2/libs/contracts/src/, concatenates parts in order, splits a mid-block file header', () => {
    const parts = contractParts(doc);
    expect([...parts.keys()].sort()).toEqual(['a.ts', 'sub/b.ts']);
    expect(parts.get('a.ts')).toEqual([
      '// v2/libs/contracts/src/a.ts (part 1)\nexport const A = 1;',
      '// v2/libs/contracts/src/a.ts (part 2)\nexport declare function twice(n: number): number;  // n * 2',
    ]);
    expect(parts.get('sub/b.ts')).toEqual(['// v2/libs/contracts/src/sub/b.ts\nexport const B = 2;']);
  });

  it('refuses a document that defines index.ts', () => {
    expect(() => contractParts(`${fence}ts\n// v2/libs/contracts/src/index.ts\nexport {};\n${fence}\n`)).toThrow(/index\.ts/);
  });
});

describe('implementation fragments', () => {
  it('lists declared functions and names their fragment file', () => {
    expect(declaredFunctions('a.ts', 'export declare function twice(n: number): number;  // x')).toEqual([
      { module: 'a.ts', name: 'twice', signature: '(n: number): number' },
    ]);
    expect(fragmentPath('rpc/admit.ts', 'admitRequest')).toBe('rpc/admit.admitRequest.ts');
  });

  it('replaces the declare line with a fragment of exactly that signature', () => {
    const out = spliceImplementations('a.ts', 'x\nexport declare function twice(n: number): number;  // n * 2\ny\n', read);
    expect(out).toBe('x\nexport function twice(n: number): number {\n  return n * 2;\n}\ny\n');
  });

  it('fails on a missing fragment, a changed signature and an unsupported declare', () => {
    expect(() => spliceImplementations('a.ts', 'export declare function nope(): void;', read)).toThrow(/no implementation fragment a\.nope\.ts/);
    const wrong = (): string | null => 'export function twice(n: string): number {\n  return 0;\n}\n';
    expect(() => spliceImplementations('a.ts', 'export declare function twice(n: number): number;', wrong)).toThrow(/must contain exactly one/);
    expect(() => spliceImplementations('a.ts', 'export declare const X: number;', read)).toThrow(/only "export declare function"/);
  });
});

describe('generateContracts', () => {
  it('writes the header, the spliced parts and an index of every module but probe-marker', () => {
    const out = generateContracts(doc, read);
    expect([...out.keys()]).toEqual(['a.ts', 'index.ts', 'sub/b.ts']);
    expect(out.get('a.ts')?.startsWith(`${GENERATED_HEADER}\n// v2/libs/contracts/src/a.ts (part 1)\n`)).toBe(true);
    expect(out.get('a.ts')).toContain('export function twice(n: number): number {');
    expect(out.get('index.ts')).toBe(`${GENERATED_HEADER}\nexport * from './a';\nexport * from './sub/b';\n`);
    expect(indexSource(['probe-marker.ts', 'x.ts'])).toBe(`${GENERATED_HEADER}\nexport * from './x';\n`);
  });
});
```

In `v2/tsconfig.json` add `{ "path": "tools/contracts-extract" }` to `references`; in `v2/tsconfig.build.json` add `{ "path": "tools/contracts-extract/tsconfig.build.json" }`. In `v2/package.json` add to `scripts` (after `check:catalog`):

```json
    "contracts:extract": "tsc -b tools/contracts-extract/tsconfig.build.json && node tools/contracts-extract/dist/cli.js --write",
    "contracts:check": "tsc -b tools/contracts-extract/tsconfig.build.json && node tools/contracts-extract/dist/cli.js --check"
```

(Mind the comma after the `check:catalog` line.)

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm install && pnpm --filter @jeeta/contracts-extract test`
Expected: FAIL with `Cannot find module './extract' from 'src/extract.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/tools/contracts-extract/src/extract.ts`:

```ts
// Port of the proven integration extractor (S/tmp-contracts/integ/extract.py), narrowed to @jeeta/contracts: every
// ```ts block of docs/v2/contracts.md whose first line names a file under v2/libs/contracts/src/ IS that file
// (parts concatenated in document order). Pure functions: no file system access here.

export const CONTRACTS_PREFIX = 'v2/libs/contracts/src/';
export const GENERATED_HEADER =
  '// GENERATED by v2/tools/contracts-extract from docs/v2/contracts.md. Do not edit: change the document, then run `pnpm contracts:extract`.';

export interface CodeBlock {
  lang: string;
  /** 1-based line number of the first body line in the document. */
  startLine: number;
  body: string;
}

/** Every fenced block, in document order. A fence opens with ```<lang> and closes with a line that is ``` alone. */
export function codeBlocks(doc: string): CodeBlock[] {
  const lines = doc.split('\n');
  const blocks: CodeBlock[] = [];
  for (let i = 0; i < lines.length; i++) {
    const open = /^```(\w*)\s*$/.exec(lines[i] ?? '');
    if (!open) continue;
    let j = i + 1;
    while (j < lines.length && (lines[j] ?? '').trim() !== '```') j++;
    blocks.push({ lang: open[1] ?? '', startLine: i + 2, body: lines.slice(i + 1, j).join('\n') });
    i = j;
  }
  return blocks;
}

const FIRST_LINE_PATH_RE = /^\/\/\s*(v2\/[A-Za-z0-9_./-]+?\.ts)\b/;
const MID_BLOCK_FILE_RE = /\n(?=\/\/ v2\/[A-Za-z0-9_./-]+\.ts\b)/;

/** relative path under libs/contracts/src → its parts, in document order. */
export function contractParts(doc: string): Map<string, string[]> {
  const files = new Map<string, string[]>();
  const add = (fullPath: string, part: string): void => {
    if (!fullPath.startsWith(CONTRACTS_PREFIX)) return;
    const rel = fullPath.slice(CONTRACTS_PREFIX.length);
    const parts = files.get(rel) ?? [];
    parts.push(part);
    files.set(rel, parts);
  };
  for (const block of codeBlocks(doc)) {
    if (block.lang !== 'ts') continue;
    const first = FIRST_LINE_PATH_RE.exec(block.body.split('\n', 1)[0] ?? '');
    if (!first?.[1]) continue;
    const subs = block.body.split(MID_BLOCK_FILE_RE);
    if (subs.length === 1) {
      add(first[1], block.body);
      continue;
    }
    for (const sub of subs) add(FIRST_LINE_PATH_RE.exec(sub)?.[1] ?? first[1], sub);
  }
  if (files.has('index.ts')) throw new Error('contracts.md must not define libs/contracts/src/index.ts: it is generated');
  return files;
}

/** `export declare function <name><signature>;` — the shape of a contract function the plan implements. */
const DECLARE_RE = /^export declare function (\w+)(.*);\s*(?:\/\/.*)?$/;

export interface DeclaredFunction {
  module: string;
  name: string;
  signature: string;
}

export function declaredFunctions(module: string, content: string): DeclaredFunction[] {
  const out: DeclaredFunction[] = [];
  for (const line of content.split('\n')) {
    const m = DECLARE_RE.exec(line);
    if (m?.[1] && m[2] !== undefined) out.push({ module, name: m[1], signature: m[2] });
  }
  return out;
}

/** Fragment file of one implementation: impl/<module without .ts>.<name>.ts */
export const fragmentPath = (module: string, name: string): string => `${module.replace(/\.ts$/, '')}.${name}.ts`;

/** Replaces every declare line by its fragment. The fragment must define exactly the declared signature:
 *  `export function <name><signature> {` or `export async function <name><signature> {`. */
export function spliceImplementations(
  module: string,
  content: string,
  readFragment: (fragment: string) => string | null,
): string {
  return content
    .split('\n')
    .map((line) => {
      const m = DECLARE_RE.exec(line);
      if (!m?.[1] || m[2] === undefined) {
        if (/^export declare /.test(line)) throw new Error(`${module}: only "export declare function" lines can be implemented: ${line}`);
        return line;
      }
      const name = m[1];
      const fragment = fragmentPath(module, name);
      const text = readFragment(fragment);
      if (text === null) throw new Error(`${module}: no implementation fragment ${fragment} for declared function ${name}`);
      const head = `function ${name}${m[2]} {`;
      const at = text.indexOf(head);
      const exported = at >= 0 && (text.slice(0, at).endsWith('export ') || text.slice(0, at).endsWith('export async '));
      if (!exported || text.indexOf(head, at + 1) >= 0) {
        throw new Error(`${fragment}: must contain exactly one "export [async] ${head}" (the signature of ${module})`);
      }
      return text.replace(/\n+$/, '');
    })
    .join('\n');
}

export function indexSource(modules: readonly string[]): string {
  const lines = modules
    .filter((m) => m !== 'index.ts' && m !== 'probe-marker.ts')
    .map((m) => m.replace(/\.ts$/, ''))
    .sort()
    .map((m) => `export * from './${m}';`);
  return `${GENERATED_HEADER}\n${lines.join('\n')}\n`;
}

/** The complete package source: relative path → file content. */
export function generateContracts(doc: string, readFragment: (fragment: string) => string | null): Map<string, string> {
  const out = new Map<string, string>();
  for (const [rel, parts] of contractParts(doc)) {
    const joined = `${parts.join('\n')}\n`;
    out.set(rel, `${GENERATED_HEADER}\n${spliceImplementations(rel, joined, readFragment)}`);
  }
  out.set('index.ts', indexSource([...out.keys()]));
  return new Map([...out.entries()].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)));
}
```

`v2/tools/contracts-extract/src/files.ts`:

```ts
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { generateContracts } from './extract';

export interface ExtractPaths {
  doc: string;
  outDir: string;
  implDir: string;
}

/** v2 root = three levels above this file (src/ and dist/ alike). */
export function defaultPaths(v2Root: string = resolve(__dirname, '..', '..', '..')): ExtractPaths {
  return {
    doc: resolve(v2Root, '..', 'docs', 'v2', 'contracts.md'),
    outDir: resolve(v2Root, 'libs', 'contracts', 'src'),
    implDir: resolve(v2Root, 'tools', 'contracts-extract', 'impl'),
  };
}

export function generateFromDisk(paths: ExtractPaths): Map<string, string> {
  const doc = readFileSync(paths.doc, 'utf8');
  return generateContracts(doc, (fragment) => {
    const file = join(paths.implDir, fragment);
    return existsSync(file) ? readFileSync(file, 'utf8') : null;
  });
}

/** Every .ts file under dir, as paths relative to dir. */
export function listTs(dir: string): string[] {
  if (!existsSync(dir)) return [];
  const out: string[] = [];
  const walk = (d: string): void => {
    for (const name of readdirSync(d).sort()) {
      const full = join(d, name);
      if (statSync(full).isDirectory()) walk(full);
      else if (name.endsWith('.ts')) out.push(relative(dir, full).split('\\').join('/'));
    }
  };
  walk(dir);
  return out;
}

export interface Drift {
  missing: string[];
  extra: string[];
  changed: Array<{ file: string; line: number }>;
}

export function compareWithDisk(expected: ReadonlyMap<string, string>, outDir: string): Drift {
  const onDisk = new Set(listTs(outDir));
  const drift: Drift = { missing: [], extra: [], changed: [] };
  for (const [file, content] of expected) {
    if (!onDisk.has(file)) {
      drift.missing.push(file);
      continue;
    }
    const actual = readFileSync(join(outDir, file), 'utf8');
    if (actual === content) continue;
    const a = actual.split('\n');
    const e = content.split('\n');
    let line = 0;
    while (line < Math.max(a.length, e.length) && a[line] === e[line]) line++;
    drift.changed.push({ file, line: line + 1 });
  }
  for (const file of onDisk) if (!expected.has(file)) drift.extra.push(file);
  return drift;
}

export const hasDrift = (d: Drift): boolean => d.missing.length + d.extra.length + d.changed.length > 0;

/** Rewrites outDir to exactly the generated set (the directory holds generated files only). */
export function writeTree(expected: ReadonlyMap<string, string>, outDir: string): void {
  for (const file of listTs(outDir)) if (!expected.has(file)) rmSync(join(outDir, file));
  for (const [file, content] of expected) {
    const target = join(outDir, file);
    mkdirSync(dirname(target), { recursive: true });
    writeFileSync(target, content);
  }
}
```

`v2/tools/contracts-extract/src/cli.ts`:

```ts
// pnpm contracts:extract  → node tools/contracts-extract/dist/cli.js --write
// pnpm contracts:check    → node tools/contracts-extract/dist/cli.js --check   (exit 1 on any drift)
import { compareWithDisk, defaultPaths, generateFromDisk, hasDrift, writeTree } from './files';

function main(argv: readonly string[]): number {
  const mode = argv.includes('--write') ? 'write' : argv.includes('--check') ? 'check' : null;
  if (mode === null) {
    console.error('usage: cli.js --write | --check');
    return 2;
  }
  const paths = defaultPaths();
  const expected = generateFromDisk(paths);
  if (mode === 'write') {
    writeTree(expected, paths.outDir);
    console.log(`contracts extracted: ${expected.size} files into ${paths.outDir}`);
    return 0;
  }
  const drift = compareWithDisk(expected, paths.outDir);
  if (!hasDrift(drift)) {
    console.log(`contracts in sync with docs/v2/contracts.md (${expected.size} files)`);
    return 0;
  }
  for (const f of drift.missing) console.error(`MISSING  ${f}`);
  for (const f of drift.extra) console.error(`EXTRA    ${f}`);
  for (const c of drift.changed) console.error(`CHANGED  ${c.file} (first difference at line ${c.line})`);
  console.error('libs/contracts/src differs from docs/v2/contracts.md: run `pnpm contracts:extract` and commit both.');
  return 1;
}

process.exitCode = main(process.argv.slice(2));
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/contracts-extract test && pnpm typecheck && pnpm lint && pnpm arch`
Expected: `Tests: 7 passed, 7 total`; `tsc -b` and `eslint .` print nothing; `✔ no dependency violations found (…)`.

- [ ] **Step 5: Commit**

```bash
cd ..   # commits run from the repository root
git add v2/tools/contracts-extract v2/package.json v2/pnpm-lock.yaml v2/tsconfig.json v2/tsconfig.build.json
git commit -m "feat(v2-contracts): extractor that generates the contracts package from docs/v2/contracts.md"
cd v2
```

### Task 5: Generate `@jeeta/contracts` from the document, with the eight declared functions

PLAN-RULES 15: after this plan `@jeeta/contracts` holds every schema, enum, subject name, the publisher table and the step-up flags of `docs/v2/contracts.md`. The package source is generated (Task 4's extractor) and never edited by hand; the only hand-written code are the eight implementation fragments of the document's `export declare function` lines (contracts §3.2): `eventSubjectOf`, `makeEvent`, `parseEvent` (`events/registry.ts`), `makeRequest`, `requestHash`, `rpcRoutes` (`rpc/registry.ts`), `admitRequest` (`rpc/admit.ts`) and `checkCatalogEntry` (`checks.ts`). Proven on 2026-10-02 against the document as it stood at 23:51: it generates 45 files (44 modules + `index.ts`, 767 runtime exports) that compile under the §11 options, lint clean once A1 is applied, and load in Node 24 without an import cycle.

**Files:**
- Modify: `docs/v2/contracts.md` (Contract addition A1, only if not yet applied — Step 3a)
- Create: `v2/libs/contracts/package.json`, `tsconfig.json`, `tsconfig.build.json`, `jest.config.cjs`
- Create: `v2/tools/contracts-extract/impl/events/registry.eventSubjectOf.ts`, `impl/events/registry.makeEvent.ts`, `impl/events/registry.parseEvent.ts`, `impl/rpc/registry.makeRequest.ts`, `impl/rpc/registry.requestHash.ts`, `impl/rpc/registry.rpcRoutes.ts`, `impl/rpc/admit.admitRequest.ts`, `impl/checks.checkCatalogEntry.ts`
- Generate (by `pnpm contracts:extract`, then commit): `v2/libs/contracts/src/**` (45 files)
- Modify: `v2/eslint.config.mjs`, `v2/.dependency-cruiser.cjs` (fragments are not modules), `v2/tsconfig.json`, `v2/tsconfig.build.json`
- Test: `v2/tools/contracts-extract/src/parity.spec.ts`, `v2/libs/contracts/test/support.ts`, `test/rpc/admit.spec.ts`, `test/events.spec.ts`, `test/request.spec.ts`, `test/checks.spec.ts`

**Interfaces:**
- Consumes: `generateFromDisk`, `compareWithDisk`, `defaultPaths`, `hasDrift` (Task 4); from `@jeeta/kernel`: `Result`, `ok`, `err`, `domainError`, `isUuidV7` (Tasks 1–2).
- Produces: `@jeeta/contracts` (root entry, browser-safe) and `@jeeta/contracts/probe-marker` (Node only) with **every** export of the `ts` blocks under `v2/libs/contracts/src/` in contracts.md — later plans import from here and never redefine one (PLAN-RULES 15). In particular, implemented here:
  - `eventSubjectOf(type: EventType): string` = `eventSubject(type, EVENTS[type].version)`
  - `makeEvent<T extends EventType>(type: T, data: EventData<T>, meta: EventMeta): EventEnvelope<T, EventData<T>>` — construction only, no validation (A9)
  - `parseEvent(raw: unknown): Result<EventEnvelope<EventType>, AppError>` — `COMMON_VALIDATION_FAILED` with `details.reason` `'SCHEMA_INVALID'` (envelope or data) or `'UNKNOWN_TYPE'` (unknown type, or a version other than the registry's), plus `details.issues`
  - `makeRequest<S extends RpcSubject>(subject: S, data: RpcRequest<S>, meta: RequestMeta): RequestEnvelope<RpcRequest<S>>` — `type = requestTypeOf(subject)`, `version = 1`
  - `requestHash(data: unknown): Promise<string>` — SHA-256 hex (WebCrypto, browser-safe) of canonical JSON: keys sorted, no whitespace, `undefined` members dropped
  - `rpcRoutes(): Array<{ subject: string; service: ServiceName; callers: readonly RpcCaller[] }>` — one row per `RPC` subject
  - `admitRequest<S extends RpcSubject>(subject: S, raw: unknown, ctx: AdmitContext): Promise<Result<AdmittedRequest<S>, AppError>>` — the responder rules 1–9 of contracts §3.2 in that order (unknown subject → `COMMON_FORBIDDEN`); `command` non-null only for `cmd` subjects with `idempotency: 'processed_commands'`; `stepUpAt` = the checked `actor.stepUpAt` when `requiresStepUp` held
  - `checkCatalogEntry(checkId: string): CheckCatalogEntry | null` — exact pattern first, then the part before `:`

- [ ] **Step 1: Create the package shell and write the failing tests**

`v2/libs/contracts/package.json` (contracts §3.2 exports; `zod` and the kernel are its only dependencies):

```json
{
  "name": "@jeeta/contracts",
  "version": "0.0.0",
  "private": true,
  "main": "./dist/index.js",
  "types": "./dist/index.d.ts",
  "exports": {
    ".": {
      "@jeeta/source": "./src/index.ts",
      "types": "./dist/index.d.ts",
      "default": "./dist/index.js"
    },
    "./probe-marker": {
      "@jeeta/source": "./src/probe-marker.ts",
      "types": "./dist/probe-marker.d.ts",
      "default": "./dist/probe-marker.js"
    }
  },
  "files": [
    "dist"
  ],
  "scripts": {
    "test": "jest --config jest.config.cjs"
  },
  "dependencies": {
    "@jeeta/kernel": "workspace:*",
    "zod": "catalog:"
  }
}
```

`v2/libs/contracts/tsconfig.json` (A6: Node types because of the probe-marker entry and `AbortSignal` in the shared ports):

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/contracts.tsbuildinfo",
    "types": ["node", "jest"]
  },
  "include": ["src/**/*.ts", "test/**/*.ts"],
  "references": [{ "path": "../kernel/tsconfig.build.json" }]
}
```

`v2/libs/contracts/tsconfig.build.json`:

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
  "references": [{ "path": "../kernel/tsconfig.build.json" }]
}
```

`v2/libs/contracts/jest.config.cjs` (the package's tests live in `test/`, because `src/` is generated):

```js
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'contracts',
  rootDir: __dirname,
  testMatch: ['<rootDir>/test/**/*.spec.ts'],
};
```

In `v2/tsconfig.json` add `{ "path": "libs/contracts" }` after `libs/kernel`; in `v2/tsconfig.build.json` add `{ "path": "libs/contracts/tsconfig.build.json" }` after the kernel's.

`v2/tools/contracts-extract/src/parity.spec.ts`:

```ts
// The two sources can never drift: libs/contracts/src is exactly what docs/v2/contracts.md generates (PLAN-RULES 15).
import { cpSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { compareWithDisk, defaultPaths, generateFromDisk, hasDrift } from './files';

describe('libs/contracts/src ↔ docs/v2/contracts.md', () => {
  const paths = defaultPaths();

  it('the package source is exactly what the document generates', () => {
    const drift = compareWithDisk(generateFromDisk(paths), paths.outDir);
    expect(drift).toEqual({ missing: [], extra: [], changed: [] });
  });

  it('detects a change on either side (negative control on a copy)', () => {
    const work = mkdtempSync(join(tmpdir(), 'contracts-parity-'));
    const outDir = join(work, 'src');
    cpSync(paths.outDir, outDir, { recursive: true });
    const doc = join(work, 'contracts.md');
    writeFileSync(doc, readFileSync(paths.doc, 'utf8').replace(
      "export const DEFAULT_TENANT_ID = '01900000-0000-7000-8000-000000000001' as const;",
      "export const DEFAULT_TENANT_ID = '01900000-0000-7000-8000-000000000002' as const;",
    ));
    const drift = compareWithDisk(generateFromDisk({ ...paths, doc }), outDir);
    expect(hasDrift(drift)).toBe(true);
    expect(drift.changed).toEqual([{ file: 'tenant.ts', line: 3 }]);
    writeFileSync(join(outDir, 'stray.ts'), 'export {};\n');
    expect(compareWithDisk(generateFromDisk(paths), outDir).extra).toEqual(['stray.ts']);
  });
});
```

`v2/libs/contracts/test/support.ts`:

```ts
// Shared fixtures for the contracts tests. Ids are fixed, valid UUIDv7s; no personal data.
import { DEFAULT_TENANT_ID, type Actor, type RequestEnvelope } from '../src';

export const NOW_MS = Date.parse('2026-10-02T12:00:00.000Z');
export const NOW_SEC = Math.floor(NOW_MS / 1000);
export const id = (n: number): string => `01900000-0000-7000-8000-${n.toString(16).padStart(12, '0')}`;

export const SERVICE_ACTOR: Actor = { kind: 'service', id: 'mail' };
export const operator = (stepUpAt = 0): Actor => ({ kind: 'operator', id: id(900), stepUpAt });

/** A request envelope for `subject` exactly as BusCommandClient builds one (D53): type = subject without "v2.". */
export function envelope(subject: string, data: unknown, over: Partial<RequestEnvelope> = {}): RequestEnvelope {
  return {
    id: id(1),
    type: subject.replace(/^v2\./, ''),
    version: 1,
    occurredAt: new Date(NOW_MS).toISOString(),
    tenantId: DEFAULT_TENANT_ID,
    correlationId: id(2),
    causationId: null,
    actor: SERVICE_ACTOR,
    idempotencyKey: subject.includes('.cmd.') ? id(3) : null,
    deadlineAt: new Date(NOW_MS + 5_000).toISOString(),
    data,
    ...over,
  };
}
```

`v2/libs/contracts/test/rpc/admit.spec.ts` (one case per responder rule, 7b and 7c next to 7, as contracts §3.2 requires):

```ts
// contracts §3.2 admitRequest: the responder rules of §2.3, one case per rule (7b and 7c next to 7).
import { DEFAULT_TENANT_ID, admitRequest, requestHash, type AdmitContext } from '../../src';
import { NOW_MS, NOW_SEC, envelope, id, operator } from '../support';

const at = (service: AdmitContext['service']): AdmitContext => ({ service, tenantId: DEFAULT_TENANT_ID, wallNowMs: NOW_MS });
const PAUSE = 'v2.conversation.cmd.pause-ai';
const pauseData = { conversationId: id(40) };
const codeOf = async (p: ReturnType<typeof admitRequest>): Promise<string> => {
  const r = await p;
  return r.ok ? 'OK' : r.error.code;
};

describe('admitRequest', () => {
  it('admits an operator command from the gateway and returns its processed_commands identity', async () => {
    const r = await admitRequest(PAUSE, envelope(PAUSE, pauseData, { actor: operator() }), at('conversation'));
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    expect(r.value.command).toEqual({ subject: PAUSE, idempotencyKey: id(3), requestHash: await requestHash(pauseData) });
    expect(r.value.stepUpAt).toBeNull();
    expect(r.value.envelope.data).toEqual(pauseData);
  });

  it('rule 1: a malformed envelope, a type that is not the subject, or data that fails its schema', async () => {
    expect(await codeOf(admitRequest(PAUSE, { ...envelope(PAUSE, pauseData, { actor: operator() }), id: 'x' }, at('conversation')))).toBe('COMMON_VALIDATION_FAILED');
    expect(await codeOf(admitRequest(PAUSE, envelope(PAUSE, pauseData, { actor: operator(), type: 'conversation.cmd.resume-ai' }), at('conversation')))).toBe('COMMON_VALIDATION_FAILED');
    expect(await codeOf(admitRequest(PAUSE, envelope(PAUSE, { conversationId: 'not-an-id' }, { actor: operator() }), at('conversation')))).toBe('COMMON_VALIDATION_FAILED');
  });

  it('rule 2: a subject of another service', async () => {
    expect(await codeOf(admitRequest(PAUSE, envelope(PAUSE, pauseData, { actor: operator() }), at('mail')))).toBe('COMMON_FORBIDDEN');
  });

  it('rule 3: another tenant', async () => {
    const env = envelope(PAUSE, pauseData, { actor: operator(), tenantId: id(77) });
    expect(await codeOf(admitRequest(PAUSE, env, at('conversation')))).toBe('COMMON_TENANT_MISMATCH');
  });

  it('rule 4: the deadline is already past (no work starts)', async () => {
    const env = envelope(PAUSE, pauseData, { actor: operator(), deadlineAt: new Date(NOW_MS).toISOString() });
    expect(await codeOf(admitRequest(PAUSE, env, at('conversation')))).toBe('COMMON_DEADLINE_PASSED');
  });

  it('rule 5: a command without a key, a query with one — answered after rules 2-4', async () => {
    expect(await codeOf(admitRequest(PAUSE, envelope(PAUSE, pauseData, { actor: operator(), idempotencyKey: null }), at('conversation')))).toBe('COMMON_VALIDATION_FAILED');
    expect(await codeOf(admitRequest(PAUSE, envelope(PAUSE, pauseData, { actor: operator(), idempotencyKey: null }), at('mail')))).toBe('COMMON_FORBIDDEN');
    const q = 'v2.conversation.q.send-permit';
    expect(await codeOf(admitRequest(q, envelope(q, { turnId: id(41) }, { idempotencyKey: 'k' }), at('conversation')))).toBe('COMMON_VALIDATION_FAILED');
  });

  it('rule 6: an actor kind the subject does not accept', async () => {
    expect(await codeOf(admitRequest(PAUSE, envelope(PAUSE, pauseData), at('conversation')))).toBe('COMMON_FORBIDDEN');
    const q = 'v2.conversation.q.send-permit';
    expect(await codeOf(admitRequest(q, envelope(q, { turnId: id(41) }, { actor: operator() }), at('conversation')))).toBe('COMMON_FORBIDDEN');
  });

  it('rule 7: every subject that accepts an operator is gateway-callable (pinned in registry.spec.ts), so the operator check never passes elsewhere', async () => {
    const q = 'v2.mail.q.ledger';
    const r = await admitRequest(q, envelope(q, { direction: 'outbound' }, { actor: operator() }), at('mail'));
    expect(r.ok ? 'OK' : r.error.code).toBe('OK');
  });

  it('rule 7b: a service cannot assert the breakglass actor on a subject breakglass may not publish', async () => {
    const s = 'v2.mail.cmd.dlq-redrive';
    const env = envelope(s, { stream: 'V2_CONVERSATION', seq: 5 }, { actor: { kind: 'system', id: 'breakglass' } });
    expect(await codeOf(admitRequest(s, env, at('mail')))).toBe('COMMON_FORBIDDEN');
    const stop = 'v2.conversation.cmd.global-stop';
    expect(await codeOf(admitRequest(stop, envelope(stop, { reason: 'test' }, { actor: { kind: 'system', id: 'breakglass' } }), at('conversation')))).toBe('OK');
  });

  it('rule 7c: the probe actor is accepted only where the monitor publishes', async () => {
    const s = 'v2.phone.cmd.probe-send';
    const runId = id(50);
    const data = { runId, channel: 'WHATSAPP', depth: 'transport', text: 'x' };
    const env = envelope(s, data, { actor: { kind: 'probe', id: runId }, idempotencyKey: `probe:${runId}` });
    expect(await codeOf(admitRequest(s, env, at('phone')))).toBe('OK');
    expect(await codeOf(admitRequest(PAUSE, envelope(PAUSE, pauseData, { actor: { kind: 'probe', id: runId } }), at('conversation')))).toBe('COMMON_FORBIDDEN');
  });

  it('rule 8: a step-up subject needs an operator whose stepUpAt is at most 300 s (+5 s) old, and reports it', async () => {
    const s = 'v2.conversation.cmd.global-resume';
    expect(await codeOf(admitRequest(s, envelope(s, {}, { actor: operator(0) }), at('conversation')))).toBe('STEP_UP_REQUIRED');
    expect(await codeOf(admitRequest(s, envelope(s, {}, { actor: operator(NOW_SEC - 306) }), at('conversation')))).toBe('STEP_UP_REQUIRED');
    const r = await admitRequest(s, envelope(s, {}, { actor: operator(NOW_SEC - 304) }), at('conversation'));
    expect(r.ok && r.value.stepUpAt).toBe(NOW_SEC - 304);
    const acc = 'v2.conversation.cmd.set-account-ai';
    const off = { channelAccountId: id(60), enabled: false };
    expect(await codeOf(admitRequest(acc, envelope(acc, off, { actor: operator(0) }), at('conversation')))).toBe('OK');
    expect(await codeOf(admitRequest(acc, envelope(acc, { ...off, enabled: true }, { actor: operator(0) }), at('conversation')))).toBe('STEP_UP_REQUIRED');
  });

  it('rule 9: the key a subject derives from its data must be the envelope key', async () => {
    const s = 'v2.phone.cmd.probe-send';
    const runId = id(51);
    const data = { runId, channel: 'INSTAGRAM', depth: 'full', text: 'x' };
    const env = envelope(s, data, { actor: { kind: 'probe', id: runId }, idempotencyKey: `probe:${id(52)}` });
    expect(await codeOf(admitRequest(s, env, at('phone')))).toBe('COMMON_VALIDATION_FAILED');
  });

  it('queries and non-processed_commands commands carry no command identity', async () => {
    const q = 'v2.conversation.q.send-permit';
    const r = await admitRequest(q, envelope(q, { turnId: id(41) }), at('conversation'));
    expect(r.ok && r.value.command).toBeNull();
    const s = 'v2.mail.cmd.dlq-redrive';
    const d = await admitRequest(s, envelope(s, { stream: 'V2_CONVERSATION', seq: 5 }, { actor: { kind: 'system', id: 'monitor:dlq' } }), at('mail'));
    expect(d.ok && d.value.command).toBeNull();
  });

  it('an unknown subject is refused', async () => {
    expect(await codeOf(admitRequest('v2.mail.cmd.nope' as never, envelope('v2.mail.cmd.nope', {}), at('mail')))).toBe('COMMON_FORBIDDEN');
  });
});
```

`v2/libs/contracts/test/events.spec.ts`:

```ts
import { DEFAULT_TENANT_ID, EVENTS, eventSubjectOf, makeEvent, parseEvent, type EventMeta } from '../src';
import { id } from './support';

const meta: EventMeta = {
  id: id(20), occurredAt: '2026-10-02T12:00:00.000Z', tenantId: DEFAULT_TENANT_ID, correlationId: id(21),
  causationId: id(22), actor: { kind: 'service', id: 'conversation' },
};
const data = { conversationId: id(23), reason: 'MANUAL' };

describe('event registry functions', () => {
  it('eventSubjectOf builds v2.<service>.evt.<name>.v<version>', () => {
    expect(eventSubjectOf('mail.send-settled')).toBe('v2.mail.evt.send-settled.v1');
    expect(eventSubjectOf('conversation.contact-erased')).toBe(`v2.conversation.evt.contact-erased.v${EVENTS['conversation.contact-erased'].version}`);
  });

  it('makeEvent copies the meta and the registry version; parseEvent reads the wire form back', () => {
    const halted = { by: { kind: 'operator' as const, id: id(26), stepUpAt: 0 }, at: meta.occurredAt, reason: null, adoptedFromKv: false };
    const e = makeEvent('conversation.sends-halted', halted, meta);
    expect(e).toEqual({ ...meta, type: 'conversation.sends-halted', version: 1, data: halted });
    const back = parseEvent(JSON.parse(JSON.stringify(e)));
    expect(back).toEqual({ ok: true, value: e });
  });

  it('parseEvent: unknown type or version → UNKNOWN_TYPE; bad envelope or data → SCHEMA_INVALID', () => {
    const env = { ...meta, type: 'mail.does-not-exist', version: 1, data };
    const unknown = parseEvent(env);
    expect(!unknown.ok && unknown.error.details).toMatchObject({ reason: 'UNKNOWN_TYPE' });
    const wrongVersion = parseEvent({ ...env, type: 'mail.send-settled', version: 9 });
    expect(!wrongVersion.ok && wrongVersion.error.details).toMatchObject({ reason: 'UNKNOWN_TYPE' });
    const badData = parseEvent({ ...env, type: 'mail.send-settled', data: { nope: true } });
    expect(!badData.ok && badData.error).toMatchObject({ code: 'COMMON_VALIDATION_FAILED', details: { reason: 'SCHEMA_INVALID' } });
    const badEnvelope = parseEvent({ ...env, tenantId: 'x' });
    expect(!badEnvelope.ok && badEnvelope.error.details).toMatchObject({ reason: 'SCHEMA_INVALID' });
  });
});
```

`v2/libs/contracts/test/request.spec.ts`:

```ts
import { DEFAULT_TENANT_ID, RPC, makeRequest, requestHash, rpcRoutes } from '../src';
import { id } from './support';

describe('makeRequest (D53)', () => {
  it('type = the subject without "v2.", version 1, the meta copied', () => {
    const env = makeRequest('v2.conversation.cmd.pause-ai', { conversationId: id(30) }, {
      id: id(31), occurredAt: '2026-10-02T12:00:00.000Z', tenantId: DEFAULT_TENANT_ID, correlationId: id(32), causationId: null,
      actor: { kind: 'operator', id: id(33), stepUpAt: 0 }, idempotencyKey: id(34), deadlineAt: '2026-10-02T12:00:15.000Z',
    });
    expect(env).toMatchObject({ type: 'conversation.cmd.pause-ai', version: 1, id: id(31), idempotencyKey: id(34), data: { conversationId: id(30) } });
  });
});

describe('requestHash (contracts §1.6 rule 2)', () => {
  it('is the SHA-256 hex of canonical JSON: key order and undefined members do not matter, values do', async () => {
    const a = await requestHash({ b: 1, a: [1, { d: 2, c: 3 }] });
    expect(a).toMatch(/^[0-9a-f]{64}$/);
    expect(await requestHash({ a: [1, { c: 3, d: 2 }], b: 1, z: undefined })).toBe(a);
    expect(await requestHash({ a: [{ d: 2, c: 3 }, 1], b: 1 })).not.toBe(a);
    expect(await requestHash({})).toBe('44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a'); // sha256("{}")
  });
});

describe('rpcRoutes', () => {
  it('one row per RPC subject with its responder and callers', () => {
    const routes = rpcRoutes();
    expect(routes).toHaveLength(Object.keys(RPC).length);
    expect(routes.find((r) => r.subject === 'v2.mail.cmd.send')).toEqual({ subject: 'v2.mail.cmd.send', service: 'mail', callers: ['conversation'] });
  });
});
```

`v2/libs/contracts/test/checks.spec.ts`:

```ts
import { CHECK_CATALOG, checkCatalogEntry } from '../src';

describe('checkCatalogEntry (contracts §8.11)', () => {
  it('finds the exact row first, then the pattern of "<check>:<subject>", and null for an unknown check', () => {
    expect(checkCatalogEntry('auth.signing')?.pattern).toBe('auth.signing');
    expect(checkCatalogEntry('mail.imap-session:01900000-0000-7000-8000-000000000042')?.pattern).toBe('mail.imap-session');
    expect(checkCatalogEntry('mail.nothing-like-this')).toBeNull();
    expect(checkCatalogEntry('mail.nothing-like-this:x')).toBeNull();
  });

  it('every catalog row answers for its own pattern', () => {
    for (const e of CHECK_CATALOG) expect(checkCatalogEntry(e.pattern)).toBe(e);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

```bash
pnpm install
pnpm --filter @jeeta/contracts-extract test
pnpm --filter @jeeta/contracts test
```

Expected: the extractor's parity suite FAILS — `the package source is exactly what the document generates` shows `"missing": Array [ "agent/rules.ts", …` and the negative control fails on the missing directory; the contracts suites FAIL with `Cannot find module '../../src' from 'test/rpc/admit.spec.ts'` (and `'../src'` for the others).

- [ ] **Step 3: Implement**

**3a — Contract addition A1.** From `v2/` (the document is one level up):

```bash
grep -n 'ChannelSendStatusResponse, SendPermitDecision, Transport,' ../docs/v2/contracts.md
```

If it prints a line, apply A1 (an exact one-line replacement inside the block `// v2/libs/contracts/src/ports/channel-gateway.ts`); if it prints nothing, A1 is already in the document — skip to 3b. (On 2026-10-02 `docs/v2/contracts.md` is not yet committed on `main` — `git status` lists `docs/v2/` as untracked. Step 5 then commits the whole document on this branch, which is required: the parity test, `doc-invariants.spec.ts` and the clean-worktree check of Task 12 read it from the checkout.)

```bash
python3 - <<'PY'
p = '../docs/v2/contracts.md'
s = open(p, encoding='utf-8').read()
old = '  ChannelSendCommand, ChannelSendStatus, ChannelSendStatusResponse, SendPermitDecision, Transport,\n'
new = '  ChannelSendCommand, ChannelSendStatus, ChannelSendStatusResponse, Transport,\n'
assert s.count(old) == 1, 'expected exactly one occurrence'
open(p, 'w', encoding='utf-8').write(s.replace(old, new))
PY
```

**3b — the eight fragments.** Each is spliced in place of its `export declare function` line, so it uses the names its target module already imports (for example `EVENTS`, `EventType`, `AppError` in `events/registry.ts`) and adds its own imports at the top of the fragment. Paths in the imports are relative to the target module.

`v2/tools/contracts-extract/impl/events/registry.eventSubjectOf.ts`:

```ts
import { eventSubject } from '../naming';
export function eventSubjectOf(type: EventType): string {
  return eventSubject(type, EVENTS[type].version);
}
```

`v2/tools/contracts-extract/impl/events/registry.makeEvent.ts`:

```ts
/** Builds the envelope from the use case's metadata (ids and time come from its ports). It does not validate: the
 *  outbox sink validates with parseEvent before anything is stored or published (spec §6.3 "Sözleşme tek yerde"). */
export function makeEvent<T extends EventType>(type: T, data: EventData<T>, meta: EventMeta): EventEnvelope<T, EventData<T>> {
  return {
    id: meta.id,
    type,
    version: EVENTS[type].version,
    occurredAt: meta.occurredAt,
    tenantId: meta.tenantId,
    correlationId: meta.correlationId,
    causationId: meta.causationId,
    actor: meta.actor,
    data,
  };
}
```

`v2/tools/contracts-extract/impl/events/registry.parseEvent.ts`:

```ts
import { domainError, err, ok } from '@jeeta/kernel';
import { EventEnvelopeBaseSchema } from '../envelope';
const invalidEvent = (reason: 'SCHEMA_INVALID' | 'UNKNOWN_TYPE', issues: readonly unknown[]): AppError =>
  domainError('COMMON_VALIDATION_FAILED', `event rejected: ${reason}`, { details: { reason, issues } });
/** An unknown `type`, or a `version` other than EVENTS[type].version, is UNKNOWN_TYPE (no schema for it). */
export function parseEvent(raw: unknown): Result<EventEnvelope<EventType>, AppError> {
  const base = EventEnvelopeBaseSchema.safeParse(raw);
  if (!base.success) return err(invalidEvent('SCHEMA_INVALID', base.error.issues));
  const def = (EVENTS as Readonly<Record<string, EventDef>>)[base.data.type];
  if (def === undefined || def.version !== base.data.version) return err(invalidEvent('UNKNOWN_TYPE', []));
  const data = def.data.safeParse(base.data.data);
  if (!data.success) return err(invalidEvent('SCHEMA_INVALID', data.error.issues));
  return ok({ ...base.data, type: base.data.type as EventType, data: data.data });
}
```

`v2/tools/contracts-extract/impl/rpc/registry.makeRequest.ts`:

```ts
import { requestTypeOf } from '../naming';
export function makeRequest<S extends RpcSubject>(subject: S, data: RpcRequest<S>, meta: RequestMeta): RequestEnvelope<RpcRequest<S>> {
  return {
    id: meta.id,
    type: requestTypeOf(subject),
    version: 1,
    occurredAt: meta.occurredAt,
    tenantId: meta.tenantId,
    correlationId: meta.correlationId,
    causationId: meta.causationId,
    actor: meta.actor,
    idempotencyKey: meta.idempotencyKey,
    deadlineAt: meta.deadlineAt,
    data,
  };
}
```

`v2/tools/contracts-extract/impl/rpc/registry.requestHash.ts`:

```ts
/** Canonical JSON: object keys sorted (UTF-16 order), no whitespace, undefined members dropped as JSON.stringify does. */
function canonicalJson(value: unknown): string {
  if (value === null || typeof value !== 'object') return JSON.stringify(value) ?? 'null';
  if (Array.isArray(value)) return `[${value.map((v: unknown) => canonicalJson(v === undefined ? null : v)).join(',')}]`;
  const o = value as Record<string, unknown>;
  const keys = Object.keys(o).filter((k) => o[k] !== undefined).sort();
  return `{${keys.map((k) => `${JSON.stringify(k)}:${canonicalJson(o[k])}`).join(',')}}`;
}
export async function requestHash(data: unknown): Promise<string> {
  const digest = await globalThis.crypto.subtle.digest('SHA-256', new TextEncoder().encode(canonicalJson(data)));
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, '0')).join('');
}
```

`v2/tools/contracts-extract/impl/rpc/registry.rpcRoutes.ts`:

```ts
export function rpcRoutes(): Array<{ subject: string; service: ServiceName; callers: readonly RpcCaller[] }> {
  return Object.entries(RPC as Readonly<Record<string, RpcDef>>).map(([subject, def]) => ({
    subject,
    service: def.service,
    callers: def.callers,
  }));
}
```

`v2/tools/contracts-extract/impl/rpc/admit.admitRequest.ts` (`z.object(RequestEnvelopeBaseSchema.shape)` is the envelope without its cmd/q refinement — zod 4 keeps `.shape` on a refined object — so rule 5 answers after rules 2–4, A9):

```ts
import { z } from 'zod';
import { domainError, err, ok } from '@jeeta/kernel';
import { STEP_UP_RESPONDER_TOLERANCE_SEC, requiresStepUp, stepUpFresh } from '../auth/step-up';
import { BREAKGLASS_ACTOR_ID, RequestEnvelopeBaseSchema } from '../envelope';
import type { ErrorCode } from '../errors';
import { requestTypeOf } from '../naming';
import { RPC, requestHash, type RpcDef } from './registry';

const refuse = (code: ErrorCode, message: string, details?: Record<string, unknown>): AppError =>
  domainError(code, message, details ? { details } : {});
/** The envelope fields without the cmd/q key refinement, so that rule 5 answers in its documented place. */
const EnvelopeFieldsSchema = z.object(RequestEnvelopeBaseSchema.shape);

export async function admitRequest<S extends RpcSubject>(subject: S, raw: unknown, ctx: AdmitContext): Promise<Result<AdmittedRequest<S>, AppError>> {
  const def: RpcDef | undefined = (RPC as Readonly<Record<string, RpcDef>>)[subject];
  if (def === undefined) return err(refuse('COMMON_FORBIDDEN', `unknown subject ${subject}`));
  // 1. envelope + data
  const env = EnvelopeFieldsSchema.safeParse(raw);
  if (!env.success) return err(refuse('COMMON_VALIDATION_FAILED', 'request envelope failed its schema', { issues: env.error.issues }));
  if (env.data.type !== requestTypeOf(subject)) {
    return err(refuse('COMMON_VALIDATION_FAILED', `envelope type ${env.data.type} does not match ${subject}`));
  }
  const parsed = def.request.safeParse(env.data.data);
  if (!parsed.success) return err(refuse('COMMON_VALIDATION_FAILED', 'request data failed its schema', { issues: parsed.error.issues }));
  const data: unknown = parsed.data;
  // 2. a subject of another service
  if (def.service !== ctx.service) return err(refuse('COMMON_FORBIDDEN', `${subject} is served by ${def.service}`));
  // 3. tenant
  if (env.data.tenantId !== ctx.tenantId) return err(refuse('COMMON_TENANT_MISMATCH', 'request tenant is not the configured tenant'));
  // 4. deadline (no work after it)
  if (Date.parse(env.data.deadlineAt) <= ctx.wallNowMs) return err(refuse('COMMON_DEADLINE_PASSED', 'the request deadline has passed'));
  // 5. key on cmd, none on q
  const key = env.data.idempotencyKey;
  if ((def.kind === 'cmd') !== (key !== null)) {
    return err(refuse('COMMON_VALIDATION_FAILED', 'idempotencyKey is required on cmd subjects and null on q subjects'));
  }
  // 6, 7, 7b, 7c. actor
  const actor = env.data.actor;
  if (!def.actorKinds.includes(actor.kind)) return err(refuse('COMMON_FORBIDDEN', `actor kind ${actor.kind} is not accepted on ${subject}`));
  if (actor.kind === 'operator' && !def.callers.includes('gateway')) {
    return err(refuse('COMMON_FORBIDDEN', `only the gateway asserts an operator; ${subject} is not gateway-callable`));
  }
  if (actor.kind === 'system' && actor.id === BREAKGLASS_ACTOR_ID && !def.callers.includes('breakglass')) {
    return err(refuse('COMMON_FORBIDDEN', `the breakglass actor is not accepted on ${subject}`));
  }
  if (actor.kind === 'probe' && !def.callers.includes('monitor')) {
    return err(refuse('COMMON_FORBIDDEN', `the probe actor is not accepted on ${subject}`));
  }
  // 8. step-up
  let stepUpAt: number | null = null;
  if (requiresStepUp(subject, data)) {
    const nowSec = Math.floor(ctx.wallNowMs / 1000);
    if (actor.kind !== 'operator' || !stepUpFresh(actor.stepUpAt, nowSec, STEP_UP_RESPONDER_TOLERANCE_SEC)) {
      return err(refuse('STEP_UP_REQUIRED', `${subject} needs a step-up within the last 300 s`));
    }
    stepUpAt = actor.stepUpAt;
  }
  // 9. the key the data dictates
  if (def.idempotencyKeyOf !== null && key !== (def.idempotencyKeyOf as (d: unknown) => string)(data)) {
    return err(refuse('COMMON_VALIDATION_FAILED', 'idempotencyKey does not match the request data'));
  }
  const command =
    def.kind === 'cmd' && def.idempotency === 'processed_commands' && key !== null
      ? { subject, idempotencyKey: key, requestHash: await requestHash(data) }
      : null;
  const envelope = { ...env.data, version: 1 as const, data } as RequestEnvelope<RpcRequest<S>>;
  return ok({ envelope, command, stepUpAt });
}
```

`v2/tools/contracts-extract/impl/checks.checkCatalogEntry.ts`:

```ts
export function checkCatalogEntry(checkId: string): CheckCatalogEntry | null {
  const exact = CHECK_CATALOG.find((e) => e.pattern === checkId);
  if (exact !== undefined) return exact;
  const colon = checkId.indexOf(':');
  if (colon < 0) return null;
  const pattern = checkId.slice(0, colon);
  return CHECK_CATALOG.find((e) => e.pattern === pattern) ?? null;
}
```

**3c — the fragments are not modules.** In `v2/eslint.config.mjs` replace the first config object

```js
  { ignores: ['**/dist/**', '**/node_modules/**', '**/generated/**', '.tsbuild/**', '**/*.cjs', '**/*.mjs'] },
```

with

```js
  {
    ignores: [
      '**/dist/**', '**/node_modules/**', '**/generated/**', '.tsbuild/**', '**/*.cjs', '**/*.mjs',
      // Implementation fragments of tools/contracts-extract: linted where they land, inside libs/contracts/src.
      'tools/contracts-extract/impl/**',
    ],
  },
```

and in `v2/.dependency-cruiser.cjs` replace

```js
    exclude: { path: ['/dist/', '\\.tsbuildinfo$'] },
```

with

```js
    // implementation fragments are not modules: they are cruised where they land, inside libs/contracts/src
    exclude: { path: ['/dist/', '\\.tsbuildinfo$', '^tools/contracts-extract/impl/'] },
```

**3d — generate.**

```bash
pnpm contracts:extract
```

Expected: `contracts extracted: 45 files into …/v2/libs/contracts/src`. Every file starts with the GENERATED header, e.g. `head -2 libs/contracts/src/tenant.ts` prints the header and `// v2/libs/contracts/src/tenant.ts`.

- [ ] **Step 4: Run them and see them pass**

```bash
pnpm --filter @jeeta/contracts-extract test
pnpm --filter @jeeta/contracts test
pnpm contracts:check && pnpm build && pnpm typecheck && pnpm lint && pnpm arch
node -e "const c=require('./libs/contracts/dist/index.js'); console.log(Object.keys(c).length, Object.keys(c.RPC).length, Object.keys(c.EVENTS).length)"
```

Expected: `Tests: 9 passed, 9 total` (extractor), `Tests: 22 passed, 22 total` (contracts, 4 suites); `contracts in sync with docs/v2/contracts.md (45 files)`; build, typecheck and lint silent; `✔ no dependency violations found (…)`; the last line prints `767 88 44` for the document as of 2026-10-02 23:51 (a later version of the document may change these counts — the parity test, not the numbers, is the gate).

- [ ] **Step 5: Commit**

```bash
cd ..   # commits run from the repository root
git add docs/v2/contracts.md v2/libs/contracts v2/tools/contracts-extract v2/eslint.config.mjs v2/.dependency-cruiser.cjs \
  v2/tsconfig.json v2/tsconfig.build.json v2/pnpm-lock.yaml
git commit -m "feat(v2-contracts): generate @jeeta/contracts from docs/v2/contracts.md with a parity test"
cd v2
```

### Task 6: Exercise the extracted schemas, registries, publisher table and step-up flags

The brief of this plan: "the plan's tests then import and exercise the extracted schemas (envelope, tenant id, probe marker, registries, publisher table, step-up flags)". These tests characterise code generated in Task 5, so their red phase is a **mutation**: Step 2 breaks two generated lines on purpose and shows the tests (and the parity check) fail; Step 3 regenerates. The registry tests are the runtime invariants the integration step proved on contracts.md (its header, "Runtime invariants"), now part of `pnpm test`.

**Files:**
- Test: `v2/libs/contracts/test/envelope.spec.ts`, `registry.spec.ts`, `publishers.spec.ts`, `step-up.spec.ts`, `probe-marker.spec.ts`, `doc-invariants.spec.ts`

**Interfaces:**
- Consumes: from `@jeeta/contracts` (Task 5): `DEFAULT_TENANT_ID`, `TenantIdSchema`, `ActorSchema`, `BREAKGLASS_ACTOR`, `EventEnvelopeBaseSchema`, `eventEnvelopeSchema`, `RequestEnvelopeBaseSchema`, `replyEnvelopeSchema`, `RPC`, `RpcDef`, `EVENTS`, `CONSUMERS`, `SERVICE_NAMES`, `eventSubject`, `HTTP_ROUTES`, `KV_KEYS`, `DlqRecordSchema`, `CHECK_CATALOG`, `MONITOR_CHECKS`, `DERIVED_CHECKS`, `DEPENDENCY_GRAPH`, `HOST_JOBS`, `HOST_JOB_RULES`, `assertSpecPublishers`, `buildNatsUsers`, `rpcRoutes`, `STEP_UP`, `requiresStepUp`, `stepUpFresh`, `PROBE_IM_TOKEN_RE`; from `@jeeta/contracts/probe-marker`: `checkMailProbe`, `encodeMailProbeHeader`, `encodeImProbeToken`, `extractImProbeToken`, `MailProbeFacts`.
- Produces: no new API; the invariants later plans may rely on: every subject that accepts an operator actor lists `gateway` as a caller and every subject that accepts a probe actor lists `monitor`; every `STEP_UP` subject has callers exactly `['gateway']`; the spec §6.3 publisher rows hold; NATS users are nkey users, no service holds `$JS.API.>`, each listens only on `_INBOX.<itself>.>`, breakglass writes only `global-stop` and `$KV.v2-control.sendsHalted`; customer-text events reach only the conversation; every `(f) Heartbeat checks` id of the document has a `CHECK_CATALOG` row.

- [ ] **Step 1: Write the tests**

`v2/libs/contracts/test/envelope.spec.ts`:

```ts
import {
  ActorSchema, BREAKGLASS_ACTOR, DEFAULT_TENANT_ID, EventEnvelopeBaseSchema, RequestEnvelopeBaseSchema, TenantIdSchema,
  eventEnvelopeSchema, replyEnvelopeSchema,
} from '../src';
import { z } from 'zod';
import { envelope, id } from './support';

describe('tenant (contracts §1.3)', () => {
  it('DEFAULT_TENANT_ID is the fixed UUIDv7 every envelope and row carries at launch', () => {
    expect(DEFAULT_TENANT_ID).toBe('01900000-0000-7000-8000-000000000001');
    expect(TenantIdSchema.safeParse(DEFAULT_TENANT_ID).success).toBe(true);
    expect(TenantIdSchema.safeParse('tenant-1').success).toBe(false);
  });
});

describe('actor (spec §6.3, contracts §2.1)', () => {
  it('accepts the four kinds with their id rules', () => {
    expect(ActorSchema.safeParse({ kind: 'operator', id: id(5), stepUpAt: 0 }).success).toBe(true);
    expect(ActorSchema.safeParse({ kind: 'service', id: 'conversation' }).success).toBe(true);
    expect(ActorSchema.safeParse({ kind: 'system', id: 'monitor:recovery' }).success).toBe(true);
    expect(ActorSchema.safeParse(BREAKGLASS_ACTOR).success).toBe(true);
    expect(ActorSchema.safeParse({ kind: 'probe', id: id(6) }).success).toBe(true);
  });

  it('refuses an operator without stepUpAt, an unknown service and a free-form system id', () => {
    expect(ActorSchema.safeParse({ kind: 'operator', id: id(5) }).success).toBe(false);
    expect(ActorSchema.safeParse({ kind: 'service', id: 'crm' }).success).toBe(false);
    expect(ActorSchema.safeParse({ kind: 'system', id: 'root' }).success).toBe(false);
  });
});

describe('event envelope (contracts §2.2)', () => {
  const base = {
    id: id(10), type: 'mail.send-settled', version: 1, occurredAt: '2026-10-02T12:00:00.000Z', tenantId: DEFAULT_TENANT_ID,
    correlationId: id(11), causationId: null, actor: { kind: 'service', id: 'mail' }, data: {},
  };

  it('parses the nine spec fields and refuses offsets and non-UUIDv7 ids', () => {
    expect(EventEnvelopeBaseSchema.safeParse(base).success).toBe(true);
    expect(EventEnvelopeBaseSchema.safeParse({ ...base, occurredAt: '2026-10-02T15:00:00+03:00' }).success).toBe(false);
    expect(EventEnvelopeBaseSchema.safeParse({ ...base, id: 'f47ac10b-58cc-4372-a567-0e02b2c3d479' }).success).toBe(false);
    expect(EventEnvelopeBaseSchema.safeParse({ ...base, type: 'Mail.SendSettled' }).success).toBe(false);
  });

  it('eventEnvelopeSchema pins type, version and data', () => {
    const S = eventEnvelopeSchema('mail.send-settled', 1, z.object({ n: z.number() }));
    expect(S.safeParse({ ...base, data: { n: 1 } }).success).toBe(true);
    expect(S.safeParse({ ...base, version: 2, data: { n: 1 } }).success).toBe(false);
    expect(S.safeParse({ ...base, data: { n: 'x' } }).success).toBe(false);
  });
});

describe('request and reply envelopes (contracts §2.3)', () => {
  it('a cmd needs an idempotencyKey and a q must carry null', () => {
    expect(RequestEnvelopeBaseSchema.safeParse(envelope('v2.conversation.cmd.pause-ai', {})).success).toBe(true);
    expect(RequestEnvelopeBaseSchema.safeParse(envelope('v2.conversation.cmd.pause-ai', {}, { idempotencyKey: null })).success).toBe(false);
    expect(RequestEnvelopeBaseSchema.safeParse(envelope('v2.auth.q.me', {}, { idempotencyKey: 'k' })).success).toBe(false);
    expect(RequestEnvelopeBaseSchema.safeParse(envelope('v2.auth.q.me', {})).success).toBe(true);
  });

  it('a reply is ok with data or not ok with a DomainError', () => {
    const R = replyEnvelopeSchema(z.object({ n: z.number() }));
    const head = { requestId: id(1), service: 'auth', repliedAt: '2026-10-02T12:00:00.000Z' };
    expect(R.safeParse({ ...head, ok: true, data: { n: 1 } }).success).toBe(true);
    expect(R.safeParse({ ...head, ok: false, error: { code: 'COMMON_TIMEOUT', message: 'x', retriable: true } }).success).toBe(true);
    expect(R.safeParse({ ...head, ok: false, error: { code: 'NOT_A_CODE', message: 'x', retriable: true } }).success).toBe(false);
  });
});
```

`v2/libs/contracts/test/registry.spec.ts`:

```ts
// The runtime invariants proven by the integration check of contracts.md (header "Runtime invariants"), as tests.
import {
  CHECK_CATALOG, CONSUMERS, DEPENDENCY_GRAPH, DERIVED_CHECKS, DlqRecordSchema, EVENTS, HOST_JOBS, HOST_JOB_RULES,
  HTTP_ROUTES, KV_KEYS, MONITOR_CHECKS, RPC, SERVICE_NAMES, eventSubject, type RpcDef,
} from '../src';

const rows = Object.entries(RPC as Readonly<Record<string, RpcDef>>);

describe('RPC registry (contracts §5.8)', () => {
  it('every row agrees with its subject: kind, responder, idempotency and replay mode', () => {
    for (const [subject, d] of rows) {
      const kind = subject.includes('.cmd.') ? 'cmd' : 'q';
      expect([subject, d.kind]).toEqual([subject, kind]);
      expect([subject, d.service]).toEqual([subject, subject.split('.')[1]]);
      if (kind === 'cmd') {
        expect([subject, d.idempotency === null || d.replyOnRepeat === null]).toEqual([subject, false]);
      } else {
        expect([subject, d.idempotency, d.replyOnRepeat, d.retryBudgetMs]).toEqual([subject, null, null, 0]);
      }
      expect(typeof d.request.parse).toBe('function');
      expect(typeof d.response.parse).toBe('function');
    }
  });

  it('only the gateway asserts an operator, only the monitor a probe (rules 7 and 7c can never be bypassed)', () => {
    for (const [subject, d] of rows) {
      if (d.actorKinds.includes('operator')) expect([subject, d.callers.includes('gateway')]).toEqual([subject, true]);
      if (d.actorKinds.includes('probe')) expect([subject, d.callers.includes('monitor')]).toEqual([subject, true]);
    }
  });

  it('a dlq-redrive responder exists exactly for the services with a redrivable consumer', () => {
    const redrivable = new Set(CONSUMERS.filter((c) => c.redrivable).map((c) => c.service));
    for (const svc of SERVICE_NAMES.filter((s) => s !== 'monitor')) {
      expect([svc, `v2.${svc}.cmd.dlq-redrive` in RPC]).toEqual([svc, redrivable.has(svc)]);
    }
  });
});

describe('event registry and consumers (contracts §5.3, §5.9)', () => {
  const subjectToType = new Map(Object.entries(EVENTS).map(([t, d]) => [eventSubject(t, d.version), t] as const));

  it('every event type starts with its publisher', () => {
    for (const [type, d] of Object.entries(EVENTS)) expect(type.startsWith(`${d.publisher}.`)).toBe(true);
  });

  it('every consumer filter is an event of its own stream, and customer text reaches only the conversation', () => {
    for (const c of CONSUMERS) {
      for (const f of c.filterSubjects) {
        if (f === 'v2.sys.dlq.>') continue;
        const type = subjectToType.get(f);
        expect([c.name, f, type !== undefined]).toEqual([c.name, f, true]);
        expect(f.startsWith(`v2.${c.stream.slice(3).toLowerCase()}.`)).toBe(true);
        if (type !== undefined && EVENTS[type as keyof typeof EVENTS].carriesCustomerText) expect(c.service).toBe('conversation');
      }
    }
  });

  it('at most one durable per (service, stream) (D69)', () => {
    const keys = CONSUMERS.map((c) => `${c.service}/${c.stream}`);
    expect(new Set(keys).size).toBe(keys.length);
  });
});

describe('HTTP routes, KV, DLQ (contracts §5.4, §5.5, §7.3)', () => {
  it('every route maps to a gateway-callable subject with the right actor kind', () => {
    for (const r of HTTP_ROUTES) {
      const d = (RPC as Readonly<Record<string, RpcDef>>)[r.subject];
      expect([r.path, d !== undefined]).toEqual([r.path, true]);
      if (d === undefined) continue;
      expect(d.callers.includes('gateway')).toBe(true);
      expect(d.actorKinds.includes(r.auth === 'access' ? 'operator' : 'system')).toBe(true);
    }
  });

  it('sendsHalted is written by the conversation and breakglass only (spec §6.3)', () => {
    expect(KV_KEYS.find((k) => k.key === 'sendsHalted')?.writers).toEqual(['conversation', 'breakglass']);
  });

  it('a dead letter carries metadata only', () => {
    const rec = {
      source: 'runner', service: 'mail', consumer: 'mail--conversation', stream: 'V2_CONVERSATION', seq: 5,
      subject: 'v2.conversation.evt.turn-ingested.v1', errorCode: 'PERMANENT', detailCode: 'MAIL_INBOUND_ITEM_NOT_FOUND',
      deliveryCount: 1, failedAt: '2026-10-02T00:00:00.000Z',
    };
    expect(DlqRecordSchema.safeParse(rec).success).toBe(true);
    expect(DlqRecordSchema.safeParse({ ...rec, body: 'customer text' }).data).not.toHaveProperty('body');
  });
});

describe('supervision data (contracts §6.6(h), §8.11, §9.4)', () => {
  const catalog = (p: string) => CHECK_CATALOG.find((e) => e.pattern === p);

  it('check patterns are unique and every derived check and graph edge names catalog rows', () => {
    const pats = CHECK_CATALOG.map((e) => e.pattern);
    expect(new Set(pats).size).toBe(pats.length);
    for (const d of DERIVED_CHECKS) {
      expect(MONITOR_CHECKS.some((e) => e.pattern === d.check)).toBe(true);
      expect(catalog(d.source)).toBeDefined();
    }
    for (const e of DEPENDENCY_GRAPH) {
      const parent = e.parent.split(':')[0] ?? e.parent;
      expect([e.parent, CHECK_CATALOG.some((x) => x.pattern === parent || x.pattern === e.parent)]).toEqual([e.parent, true]);
      if (e.child === '*') expect(e.link).toBe('reporter-heartbeat');
      else expect([e.child, catalog(e.child) !== undefined]).toEqual([e.child, true]);
    }
  });

  it('host jobs and K1 cadences follow the spec (1 s, except the D230 rows)', () => {
    expect(Object.keys(HOST_JOB_RULES).sort()).toEqual([...HOST_JOBS].sort());
    const slowK1 = ['auth.sessions', 'phone.evidence-store', 'monitor.host-network', 'monitor.hop-latency'];
    for (const e of CHECK_CATALOG) if (e.tier === 'K1' && e.cadenceMs !== 1_000) expect(slowK1).toContain(e.pattern);
    expect([catalog('phone.device')?.severity, catalog('monitor.device-lost')?.severity]).toEqual(['P2', 'P1']);
  });
});
```

`v2/libs/contracts/test/publishers.spec.ts`:

```ts
// Spec §6.3 "Komut ve sorgu konuları yayıncıya göre ayrılır": the publisher table, and the NATS users built from it.
import { RPC, assertSpecPublishers, buildNatsUsers, rpcRoutes, type RpcDef } from '../src';

const callersOf = (s: string): readonly string[] => [...((RPC as Readonly<Record<string, RpcDef>>)[s]?.callers ?? [])].sort();

describe('publisher table (spec §6.3)', () => {
  it('assertSpecPublishers holds for the registry', () => {
    expect(() => assertSpecPublishers(rpcRoutes())).not.toThrow();
  });

  it.each([
    ['v2.conversation.cmd.propose-reply', ['agent']],
    ['v2.conversation.cmd.mark-waiting', ['agent']],
    ['v2.conversation.q.unanswered', ['agent']],
    ['v2.conversation.cmd.merge-contact', ['phone']],
    ['v2.conversation.q.send-permit', ['mail', 'phone']],
    ['v2.mail.cmd.send', ['conversation']],
    ['v2.mail.cmd.cancel-send', ['conversation']],
    ['v2.phone.cmd.im-send', ['conversation']],
    ['v2.phone.cmd.cancel-send', ['conversation']],
    ['v2.phone.cmd.probe-send', ['monitor']],
    ['v2.mail.cmd.set-probe-marker-keys', ['monitor']],
    ['v2.mail.cmd.recover-mailbox', ['gateway', 'monitor']],
    ['v2.phone.cmd.device-recover', ['gateway', 'monitor']],
    ['v2.conversation.cmd.global-stop', ['breakglass', 'gateway']],
    ['v2.conversation.cmd.global-resume', ['gateway']],
    ['v2.conversation.cmd.operator-send', ['gateway']],
  ])('%s may be published only by %j', (subject, callers) => {
    expect(callersOf(subject)).toEqual(callers);
  });

  it('a route table that lets a second publisher onto an agent-only subject is refused', () => {
    const forged = rpcRoutes().map((r) =>
      r.subject === 'v2.conversation.cmd.propose-reply' ? { ...r, callers: [...r.callers, 'gateway' as const] } : r);
    expect(() => assertSpecPublishers(forged)).toThrow(/propose-reply/);
  });
});

describe('NATS users generated from the table (contracts §5.7)', () => {
  const users = buildNatsUsers(rpcRoutes());
  const user = (name: string) => users.find((u) => u.user === name);

  it('one nkey user per service plus breakglass and provisioner', () => {
    expect(users.map((u) => u.user).sort()).toEqual(
      ['agent', 'auth', 'breakglass', 'conversation', 'gateway', 'mail', 'monitor', 'phone', 'provisioner'],
    );
    expect(users.every((u) => u.auth === 'nkey')).toBe(true);
  });

  it('no service gets $JS.API.>; each listens only on its own inbox prefix', () => {
    for (const u of users.filter((x) => x.user !== 'provisioner')) {
      expect(u.publish).not.toContain('$JS.API.>');
      expect(u.subscribe.filter((s) => s.startsWith('_INBOX'))).toEqual([`_INBOX.${u.user}.>`]);
    }
    expect(user('provisioner')?.publish).toEqual(['$JS.API.>']);
  });

  it('breakglass may publish global-stop and write sendsHalted, nothing else; it cannot resume', () => {
    const writes = (user('breakglass')?.publish ?? []).filter((p) => !p.startsWith('$JS.API.DIRECT.GET.'));
    expect(writes).toEqual(['$KV.v2-control.sendsHalted', 'v2.conversation.cmd.global-stop']);
  });

  it('only the monitor publishes v2.monitor.live, and a service publishes only its own sys subjects', () => {
    for (const u of users) {
      if (u.user !== 'monitor') expect(u.publish).not.toContain('v2.monitor.live');
      for (const p of u.publish.filter((s) => s.startsWith('v2.sys.'))) expect(p.endsWith(`.${u.user}`)).toBe(true);
    }
  });
});
```

`v2/libs/contracts/test/step-up.spec.ts`:

```ts
// Spec §7.1 "Yükseltilmiş doğrulama": one per-command flag in the contracts package (D110).
import { RPC, STEP_UP, requiresStepUp, stepUpFresh, type RpcDef } from '../src';

describe('STEP_UP table', () => {
  it('every flagged subject exists and may be published only by the gateway (contracts §2.3 rule 5)', () => {
    for (const subject of Object.keys(STEP_UP)) {
      const d = (RPC as Readonly<Record<string, RpcDef>>)[subject];
      expect([subject, d?.callers]).toEqual([subject, ['gateway']]);
      expect(d?.actorKinds).toContain('operator');
    }
  });

  it.each([
    'v2.auth.cmd.change-password', 'v2.auth.cmd.totp-disable', 'v2.auth.cmd.record-risk-acceptance',
    'v2.mail.cmd.connect-mailbox', 'v2.mail.cmd.update-mailbox', 'v2.monitor.cmd.set-alert-channel',
    'v2.monitor.cmd.set-probe-mailbox', 'v2.phone.cmd.validate-app-version', 'v2.phone.cmd.set-mode',
    'v2.phone.cmd.manual-input', 'v2.agent.cmd.upsert-knowledge-doc', 'v2.agent.cmd.delete-knowledge-doc',
    'v2.conversation.cmd.global-resume', 'v2.conversation.cmd.enable-ai',
  ])('%s always needs a step-up', (subject) => {
    expect(requiresStepUp(subject, {})).toBe(true);
  });

  it.each(['v2.conversation.cmd.global-stop', 'v2.conversation.cmd.disable-ai', 'v2.conversation.cmd.pause-ai', 'v2.auth.cmd.login'])(
    '%s never needs one (stopping is never harder than starting)', (subject) => {
      expect(requiresStepUp(subject, {})).toBe(false);
    },
  );

  it('conditional rows: TOTP from a session, maintenance over 1 h, enabling account AI', () => {
    expect(requiresStepUp('v2.auth.cmd.totp-enrol', { via: 'challenge' })).toBe(false);
    expect(requiresStepUp('v2.auth.cmd.totp-enrol', { via: 'session' })).toBe(true);
    const window = (h: number) => ({ startsAt: '2026-10-02T12:00:00.000Z', endsAt: new Date(Date.parse('2026-10-02T12:00:00.000Z') + h * 3_600_000).toISOString() });
    expect(requiresStepUp('v2.monitor.cmd.set-maintenance', window(1))).toBe(false);
    expect(requiresStepUp('v2.monitor.cmd.set-maintenance', window(1.5))).toBe(true);
    expect(requiresStepUp('v2.conversation.cmd.set-account-ai', { enabled: false })).toBe(false);
    expect(requiresStepUp('v2.conversation.cmd.set-account-ai', { enabled: true })).toBe(true);
    expect(requiresStepUp('v2.conversation.cmd.set-account-ai', 'garbage')).toBe(true);   // unparsable: fail closed
  });
});

describe('stepUpFresh (D54)', () => {
  it('fresh for 300 s (+ tolerance), never when 0, not more than 5 s in the future', () => {
    expect(stepUpFresh(1_000, 1_300)).toBe(true);
    expect(stepUpFresh(1_000, 1_301)).toBe(false);
    expect(stepUpFresh(1_000, 1_305, 5)).toBe(true);
    expect(stepUpFresh(1_000, 994)).toBe(false);
    expect(stepUpFresh(0, 0)).toBe(false);
  });
});
```

`v2/libs/contracts/test/probe-marker.spec.ts` (synthetic addresses and a constant test key only):

```ts
// contracts §4.6: the signed probe marker (spec §7.2 "Prob işareti", §7.5 "Prob turunu tanıma").
import { checkMailProbe, encodeImProbeToken, encodeMailProbeHeader, extractImProbeToken, type MailProbeFacts } from '../src/probe-marker';
import { PROBE_IM_TOKEN_RE } from '../src';
import { id } from './support';

const key = { kid: 'pmk-20261002-a1b2c3', key: new Uint8Array(32).fill(7) };
const parties = { from: 'probe@example.org', to: 'business@example.com' };
const runId = id(70);
const tsSec = Math.floor(Date.parse('2026-10-02T12:00:00.000Z') / 1000);
const header = encodeMailProbeHeader(key, { runId, turn: 1, depth: 'transport' }, tsSec, parties);
const facts = (over: Partial<MailProbeFacts> = {}): MailProbeFacts => ({
  header, parties, receivedAtMs: tsSec * 1000 + 30_000, probeAddress: parties.from, dkimOrDmarcPass: true, ...over,
});

describe('mail probe marker', () => {
  it('a marker made by the monitor is accepted by mail', () => {
    expect(checkMailProbe([key], facts())).toEqual({ ok: true, marker: { runId, turn: 1, depth: 'transport' }, tsSec });
  });

  it('refuses each failed condition with its own reason', () => {
    const reason = (f: MailProbeFacts): string => {
      const v = checkMailProbe([key], f);
      return v.ok ? 'OK' : v.reason;
    };
    expect(reason(facts({ parties: { ...parties, from: 'someone@example.net' } }))).toBe('NOT_PROBE_SENDER');
    expect(reason(facts({ header: null }))).toBe('ABSENT');
    expect(reason(facts({ header: header.replace('turn=1', 'turn=2') }))).toBe('BAD_SIGNATURE');
    expect(reason(facts({ parties: { from: parties.from, to: 'other@example.com' } }))).toBe('BAD_SIGNATURE');
    expect(reason(facts({ header: header.replace(key.kid, 'pmk-20261002-ffffff') }))).toBe('UNKNOWN_KID');
    expect(reason(facts({ receivedAtMs: tsSec * 1000 + 3_600_001 }))).toBe('TOO_OLD');
    expect(reason(facts({ receivedAtMs: tsSec * 1000 - 60_001 }))).toBe('TOO_OLD');
    expect(reason(facts({ dkimOrDmarcPass: false }))).toBe('AUTH_NOT_PASS');
    expect(reason(facts({ header: `${header}; extra` }))).toBe('MALFORMED');
  });

  it('the unsigned depth can only make a probe fail (D87): changing it keeps the signature valid', () => {
    const v = checkMailProbe([key], facts({ header: header.replace('d=transport', 'd=full') }));
    expect(v.ok && v.marker.depth).toBe('full');
  });
});

describe('phone probe token', () => {
  it('round-trips and is found inside a longer message', () => {
    const token = encodeImProbeToken(key, runId, 'full', parties);
    expect(token).toMatch(PROBE_IM_TOKEN_RE);
    expect(extractImProbeToken(`Merhaba ${token} teşekkürler`)).toEqual({ token, runId, depth: 'full', sig: token.slice(-16) });
    expect(extractImProbeToken('PRB:not-a-run.full.0123456789abcdef')).toBeNull();
  });
});
```

`v2/libs/contracts/test/doc-invariants.spec.ts`:

```ts
// The package agrees with the tables of its own document (contracts.md header, "Runtime invariants").
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { CHECK_CATALOG } from '../src';

const doc = readFileSync(join(__dirname, '..', '..', '..', '..', 'docs', 'v2', 'contracts.md'), 'utf8');

describe('check catalog vs the services\' heartbeat tables (contracts §6.x(f), §8.11)', () => {
  it('every check id named in a "(f) Heartbeat checks" table has a CHECK_CATALOG row', () => {
    const ids = new Set<string>();
    for (const section of doc.split('#### (f) Heartbeat checks').slice(1)) {
      const end = section.indexOf('\n#### ');
      const table = end < 0 ? section : section.slice(0, end);
      for (const m of table.matchAll(/^\| `([a-z]+\.[a-z0-9-]+)(?::<[a-z]+>)?`/gm)) if (m[1]) ids.add(m[1]);
    }
    expect(ids.size).toBeGreaterThan(30);
    const patterns = new Set(CHECK_CATALOG.map((e) => e.pattern));
    expect([...ids].filter((x) => !patterns.has(x))).toEqual([]);
  });
});
```

- [ ] **Step 2: Mutate the generated package and see the tests fail**

Run: `pnpm --filter @jeeta/contracts test` — Expected: `Tests: 88 passed, 88 total` (the code under test exists already). Now break two generated lines on purpose (from `v2/`):

```bash
python3 - <<'PY'
p = 'libs/contracts/src/auth/step-up.ts'
s = open(p).read()
s = s.replace("  'v2.conversation.cmd.global-resume': 'always',\n", '', 1)
open(p, 'w').write(s)
p = 'libs/contracts/src/rpc/registry.ts'
s = open(p).read()
at = s.index("'v2.conversation.cmd.propose-reply'")
s = s[:at] + s[at:].replace("callers: ['agent']", "callers: ['agent', 'gateway']", 1)
open(p, 'w').write(s)
PY
pnpm --filter @jeeta/contracts test
pnpm contracts:check
```

Expected: FAIL — `Tests: 4 failed, 84 passed, 88 total`: `STEP_UP table › v2.conversation.cmd.global-resume always needs a step-up`, `admitRequest › rule 8: …` (global-resume no longer asks for a step-up), `publisher table (spec §6.3) › assertSpecPublishers holds for the registry` (`publisher table: v2.conversation.cmd.propose-reply must be callable by exactly [agent]`) and `publisher table (spec §6.3) › v2.conversation.cmd.propose-reply may be published only by ["agent"]`; `pnpm contracts:check` prints `CHANGED  auth/step-up.ts (first difference at line 35)` and `CHANGED  rpc/registry.ts (first difference at line 215)` and exits 1 (line numbers of the document of 2026-10-02 23:51; a later document may move them — the two `CHANGED` lines and exit 1 are the check).

- [ ] **Step 3: Restore the package from the document**

```bash
pnpm contracts:extract
```

Expected: `contracts extracted: 45 files into …`; `git status --short -- libs/contracts/src` prints nothing (the generated files are back to the committed ones).

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/contracts test && pnpm contracts:check && pnpm typecheck && pnpm lint`
Expected: `Test Suites: 10 passed, 10 total`, `Tests: 88 passed, 88 total`; `contracts in sync with docs/v2/contracts.md (45 files)`; typecheck and lint silent.

- [ ] **Step 5: Commit**

```bash
cd ..   # commits run from the repository root
git add v2/libs/contracts/test
git commit -m "test(v2-contracts): exercise envelopes, registries, publisher table, step-up flags and the probe marker"
cd v2
```

### Task 7: Browser bundle smoke test of `@jeeta/contracts` (`v2/tools/browser-smoke`)

Contracts §3.2: "plan 01a proves the split with a `vite build` smoke test of a file that imports the root entry"; D27: the console imports only the root entry, which must contain no `node:*` and no `Buffer`. The smoke package resolves workspace packages to their TypeScript sources (`@jeeta/source` condition) exactly as the console's Vite build will, and a plugin turns any Node built-in in the import graph into a build error. The negative case (the Node-only entry `@jeeta/contracts/probe-marker`) must fail the build.

**Files:**
- Create: `v2/tools/browser-smoke/package.json`, `tsconfig.json`, `jest.config.cjs`, `vite.config.mjs`, `fixtures/root-entry.ts`, `fixtures/node-entry.ts`
- Modify: `v2/pnpm-workspace.yaml` (pin `vite: 5.4.21`; `allowBuilds` entry `esbuild: false`, A2), `v2/tsconfig.json`
- Test: `v2/tools/browser-smoke/src/browser-smoke.spec.ts`

**Interfaces:**
- Consumes: `@jeeta/contracts` root entry and `@jeeta/contracts/probe-marker` (Task 5).
- Produces: the catalog pin `vite: 5.4.21` (plan 04's console uses the same pin); the guarantee "the root entry of `@jeeta/contracts` bundles for a browser" as a test in `pnpm test`.

- [ ] **Step 1: Write the failing test**

`v2/tools/browser-smoke/package.json` (first without vite, so the red phase is visible):

```json
{
  "name": "@jeeta/browser-smoke",
  "version": "0.0.0",
  "private": true,
  "description": "Proves that the root entry of @jeeta/contracts bundles for a browser and the Node-only entry does not.",
  "scripts": {
    "test": "jest --config jest.config.cjs"
  },
  "dependencies": {
    "@jeeta/contracts": "workspace:*"
  }
}
```

`v2/tools/browser-smoke/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/browser-smoke.tsbuildinfo",
    "lib": ["es2023", "dom"],
    "types": ["node", "jest"]
  },
  "include": ["src/**/*.ts", "fixtures/**/*.ts"],
  "references": [{ "path": "../../libs/contracts/tsconfig.build.json" }]
}
```

`v2/tools/browser-smoke/jest.config.cjs`:

```js
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'browser-smoke',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts'],
  testTimeout: 120_000,
};
```

`v2/tools/browser-smoke/fixtures/root-entry.ts`:

```ts
// What the console does (D27): import the root entry only.
import { DEFAULT_TENANT_ID, HTTP_ROUTES, RPC, STEP_UP, requestHash } from '@jeeta/contracts';

export const smoke = [DEFAULT_TENANT_ID, HTTP_ROUTES.length, Object.keys(RPC).length, Object.keys(STEP_UP).length, requestHash];
```

`v2/tools/browser-smoke/fixtures/node-entry.ts`:

```ts
// The Node-only entry: a browser bundle of this file must fail (node:crypto).
import { checkMailProbe } from '@jeeta/contracts/probe-marker';

export const smoke = [checkMailProbe];
```

`v2/tools/browser-smoke/src/browser-smoke.spec.ts`:

```ts
import { spawnSync } from 'node:child_process';
import { join } from 'node:path';

const root = join(__dirname, '..');
const viteBin = join(root, 'node_modules', 'vite', 'bin', 'vite.js');

function bundle(fixture: string): { status: number | null; output: string } {
  const r = spawnSync(process.execPath, [viteBin, 'build', '--config', join(root, 'vite.config.mjs')], {
    cwd: root,
    env: { ...process.env, SMOKE_ENTRY: join(root, 'fixtures', fixture) },
    encoding: 'utf8',
    timeout: 120_000,
  });
  return { status: r.status, output: `${r.stdout}${r.stderr}` };
}

describe('browser bundle of @jeeta/contracts (contracts §3.2, D27)', () => {
  it('the root entry bundles with no Node built-in anywhere in its graph', () => {
    const r = bundle('root-entry.ts');
    expect(r.output).not.toContain('Node built-in');
    expect(r.output).not.toContain('externalized for browser compatibility');
    expect(r.status).toBe(0);
  });

  it('the Node-only entry @jeeta/contracts/probe-marker does not', () => {
    const r = bundle('node-entry.ts');
    expect(r.status).not.toBe(0);
    expect(r.output).toContain('browser bundle imports the Node built-in "node:crypto"');
  });
});
```

In `v2/tsconfig.json` add `{ "path": "tools/browser-smoke" }` to `references` (type-check only; the package builds nothing).

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm install && pnpm --filter @jeeta/browser-smoke test`
Expected: FAIL — both cases: the first with `Expected: 0, Received: 1` (the output says `Cannot find module …/node_modules/vite/bin/vite.js`), the second because the output lacks `browser bundle imports the Node built-in "node:crypto"`.

- [ ] **Step 3: Implement**

In `v2/pnpm-workspace.yaml`, after the `zod: 4.6.5` line add:

```yaml
  # browser bundle smoke test of @jeeta/contracts (spec §7.8: the console's Vite, v1's pin)
  vite: 5.4.21
```

and at the end of `allowBuilds` add (without it pnpm 12 stops the install with `ERR_PNPM_IGNORED_BUILDS … esbuild@0.21.5`):

```yaml
  esbuild: false              # (vite) native binary comes from @esbuild/linux-x64 (optional dep)
```

Replace `v2/tools/browser-smoke/package.json` with:

```json
{
  "name": "@jeeta/browser-smoke",
  "version": "0.0.0",
  "private": true,
  "description": "Proves that the root entry of @jeeta/contracts bundles for a browser and the Node-only entry does not.",
  "scripts": {
    "test": "jest --config jest.config.cjs"
  },
  "dependencies": {
    "@jeeta/contracts": "workspace:*"
  },
  "devDependencies": {
    "vite": "catalog:"
  }
}
```

`v2/tools/browser-smoke/vite.config.mjs`:

```js
// Browser bundle of one fixture (SMOKE_ENTRY), resolving workspace packages to their TypeScript sources. Any Node
// built-in in the import graph fails the build (contracts §3.2: the root entry of @jeeta/contracts is browser-safe).
import { builtinModules } from 'node:module';
import { defineConfig } from 'vite';

const entry = process.env.SMOKE_ENTRY;
if (!entry) throw new Error('SMOKE_ENTRY is not set');

export default defineConfig({
  logLevel: 'error',
  resolve: { conditions: ['@jeeta/source'] },
  build: {
    write: false,
    minify: false,
    target: 'es2022',
    lib: { entry, formats: ['es'], fileName: 'smoke' },
  },
  plugins: [
    {
      name: 'refuse-node-builtins',
      enforce: 'pre',
      resolveId(source) {
        const bare = source.startsWith('node:') ? source.slice('node:'.length) : source;
        if (builtinModules.includes(bare)) this.error(`browser bundle imports the Node built-in "${source}"`);
        return null;
      },
    },
  ],
});
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm install && pnpm --filter @jeeta/browser-smoke test && pnpm check:catalog && pnpm typecheck && pnpm lint`
Expected: `Tests: 2 passed, 2 total`. (Vite prints Rollup notes about `/* @__PURE__ */` comments inside zod; they are not errors and the test does not assert on them.) `catalog check OK (…)`; typecheck and lint silent.

- [ ] **Step 5: Commit**

```bash
cd ..   # commits run from the repository root
git add v2/tools/browser-smoke v2/pnpm-workspace.yaml v2/pnpm-lock.yaml v2/tsconfig.json
git commit -m "test(v2-contracts): prove the contracts root entry bundles for the browser and probe-marker does not"
cd v2
```

### Task 8: `@jeeta/crypto` — key rings, the `s1` secret box with AAD, HMAC, tokens

Spec §10.2: posta kutusu parolaları, prob kimlik bilgileri, prob işareti anahtarı, TOTP tohumu ve imzalama anahtarları AES-256-GCM sır kutusuyla mühürlenir; servis başına ayrı anahtar; ek veri `kiracı|servis|tablo|sütun|satır|anahtar kimliği`, so "bir satırın mühürlü değeri başka bir satıra taşınamaz". Contracts §3.6 and D40 give the exact API, the key-ring file format and the sealed format. Lifted with edits: v1 `backend/src/common/crypto/secret-box.helper.ts` (AES-256-GCM with a 12-byte random IV and the auth tag; `maskSecret` unchanged) and `backend/src/modules/mcp-oauth/mcp-oauth.crypto.ts` (`sha256Hex`, `newSecret` → `newOpaqueToken`, `secureEquals` → `constantTimeEqual`).

**Files:**
- Create: `v2/libs/crypto/package.json`, `tsconfig.json`, `tsconfig.build.json`, `jest.config.cjs`, `src/key-ring.ts`, `src/index.ts`
- Copy: `backend/src/common/crypto/secret-box.helper.ts` → `v2/libs/crypto/src/secret-box.ts` (then edit, Step 3b)
- Copy: `backend/src/modules/mcp-oauth/mcp-oauth.crypto.ts` → `v2/libs/crypto/src/hash.ts` (then edit, Step 3c)
- Modify: `v2/tsconfig.json`, `v2/tsconfig.build.json`
- Test: `v2/libs/crypto/src/key-ring.spec.ts`, `secret-box.spec.ts`, `hash.spec.ts`

**Interfaces:**
- Consumes: Node built-in `node:crypto` only (contracts §3 graph: `crypto → node:crypto only`).
- Produces (from `@jeeta/crypto`, contracts §3.6):
  - `interface KeyRingEntry { id: string; key: Uint8Array }`, `interface KeyRing { current: KeyRingEntry; all: ReadonlyArray<KeyRingEntry> }`, `parseKeyRing(spec: string): KeyRing` (`"<kid>:<base64 32 bytes>[,…]"`, first entry current; kid `/^[a-z0-9-]{1,32}$/`; throws on a duplicate kid, a wrong length or non-canonical base64, never echoing key material), `decodeBase64Key(value: string, expectedBytes: number): Uint8Array`, `parseHmacKey(base64Key: string): Uint8Array`
  - `interface SecretAad { tenantId: string; service: 'auth' | 'mail' | 'monitor'; table: string; column: string; rowId: string }`, `secretAadString(aad, keyId): string`, `class SecretBoxError extends Error { readonly reason: 'FORMAT' | 'UNKNOWN_KEY' | 'AUTH_FAILED' | 'BAD_AAD' }`, `interface SecretBox { readonly currentKeyId: string; seal(plaintext, aad): string; open(sealed, aad): string; keyIdOf(sealed): string; needsRewrap(sealed): boolean; rewrap(sealed, aad): string }`, `createSecretBox(ring: KeyRing): SecretBox`, `maskSecret(plain, visible = 4): string`
  - `hmacSha256Hex(key: Uint8Array, data: string): string`, `sha256Hex(data: string | Uint8Array): string`, `constantTimeEqual(a: string, b: string): boolean`, `newOpaqueToken(bytes = 32): string` (base64url; 16–1024 bytes)

- [ ] **Step 1: Create the package and write the failing tests**

`v2/libs/crypto/package.json`:

```json
{
  "name": "@jeeta/crypto",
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
  }
}
```

`v2/libs/crypto/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/crypto.tsbuildinfo",
    "types": ["node", "jest"]
  },
  "include": ["src/**/*.ts", "test/**/*.ts"]
}
```

`v2/libs/crypto/tsconfig.build.json`:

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
  "exclude": ["src/**/*.spec.ts"]
}
```

`v2/libs/crypto/jest.config.cjs`:

```js
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'crypto',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts'],
};
```

In `v2/tsconfig.json` add `{ "path": "libs/crypto" }`; in `v2/tsconfig.build.json` add `{ "path": "libs/crypto/tsconfig.build.json" }`.

`v2/libs/crypto/src/key-ring.spec.ts`:

```ts
import { decodeBase64Key, parseHmacKey, parseKeyRing } from './key-ring';

const k = (byte: number): string => Buffer.alloc(32, byte).toString('base64');

describe('parseKeyRing (D40)', () => {
  it('reads comma-separated "<kid>:<base64>" entries, first entry current, surrounding whitespace and a trailing newline ignored', () => {
    const ring = parseKeyRing(` k-2026a:${k(1)} , k-2025b:${k(2)}\n`);
    expect(ring.current.id).toBe('k-2026a');
    expect(ring.all.map((e) => e.id)).toEqual(['k-2026a', 'k-2025b']);
    expect(Array.from(ring.all[1]!.key.slice(0, 2))).toEqual([2, 2]);
  });

  it.each([
    ['', /empty/],
    [`Bad_Kid:${k(1)}`, /key id/],
    [`a:${k(1)},a:${k(2)}`, /duplicate key id a/],
    [`a:${Buffer.alloc(16, 1).toString('base64')}`, /32 bytes, got 16/],
    ['a:not base64!', /canonical base64/],
    [`a:${k(1).replace(/=$/, '')}`, /canonical base64/],
  ])('refuses %j', (spec, message) => {
    expect(() => parseKeyRing(spec)).toThrow(message);
  });

  it('never echoes key material in an error', () => {
    const secret = Buffer.alloc(31, 9).toString('base64');
    let message = '';
    try {
      parseKeyRing(`a:${secret}`);
    } catch (e) {
      message = (e as Error).message;
    }
    expect(message).toMatch(/32 bytes, got 31/);
    expect(message).not.toContain(secret);
  });
});

describe('decodeBase64Key / parseHmacKey', () => {
  it('decodes exactly the expected length', () => {
    expect(decodeBase64Key(k(5), 32)).toHaveLength(32);
    expect(parseHmacKey(` ${k(5)} `)).toHaveLength(32);
    expect(() => decodeBase64Key(k(5), 16)).toThrow(/16 bytes, got 32/);
  });
});
```

`v2/libs/crypto/src/secret-box.spec.ts`:

```ts
import { parseKeyRing } from './key-ring';
import { SecretBoxError, createSecretBox, maskSecret, secretAadString, type SecretAad } from './secret-box';

const k = (byte: number): string => Buffer.alloc(32, byte).toString('base64');
const aad: SecretAad = { tenantId: '01900000-0000-7000-8000-000000000001', service: 'mail', table: 'mailbox_secrets', column: 'sealed', rowId: 'row-1' };
const reasonOf = (fn: () => unknown): string => {
  try {
    fn();
    return 'OPENED';
  } catch (e) {
    return e instanceof SecretBoxError ? e.reason : 'OTHER';
  }
};

describe('secret box (spec §10.2)', () => {
  const box = createSecretBox(parseKeyRing(`k-new:${k(1)},k-old:${k(2)}`));
  const oldBox = createSecretBox(parseKeyRing(`k-old:${k(2)}`));

  it('seals to s1.<kid>.<iv>.<tag>.<ct> with a fresh IV and opens it again', () => {
    const a = box.seal('app-password', aad);
    const b = box.seal('app-password', aad);
    expect(a).toMatch(/^s1\.k-new\.[A-Za-z0-9_-]{16}\.[A-Za-z0-9_-]{22}\.[A-Za-z0-9_-]+$/);
    expect(a).not.toBe(b);
    expect(box.open(a, aad)).toBe('app-password');
    expect(box.open(box.seal('', aad), aad)).toBe('');
  });

  it('a value moved to another row, column, table, service or tenant does not open (AAD)', () => {
    const sealed = box.seal('app-password', aad);
    for (const moved of [
      { ...aad, rowId: 'row-2' }, { ...aad, column: 'other' }, { ...aad, table: 'probe_secrets' },
      { ...aad, service: 'auth' as const }, { ...aad, tenantId: '01900000-0000-7000-8000-000000000002' },
    ]) {
      expect(reasonOf(() => box.open(sealed, moved))).toBe('AUTH_FAILED');
    }
  });

  it('tampering, an unknown key id and a malformed value are refused with their reason', () => {
    const sealed = box.seal('app-password', aad);
    const [v, kid, iv, tag, ct] = sealed.split('.') as [string, string, string, string, string];
    const flipped = `${ct.slice(0, -1)}${ct.endsWith('A') ? 'B' : 'A'}`;
    expect(reasonOf(() => box.open([v, kid, iv, tag, flipped].join('.'), aad))).toBe('AUTH_FAILED');
    expect(reasonOf(() => box.open([v, 'k-other', iv, tag, ct].join('.'), aad))).toBe('UNKNOWN_KEY');
    expect(reasonOf(() => box.open([v, 'k-old', iv, tag, ct].join('.'), aad))).toBe('AUTH_FAILED');   // kid is in the AAD
    expect(reasonOf(() => box.open('v1:abc:def:ghi', aad))).toBe('FORMAT');
    expect(reasonOf(() => box.keyIdOf('s1.k-new.only-three'))).toBe('FORMAT');
    expect(reasonOf(() => box.seal('x', { ...aad, rowId: 'a|b' }))).toBe('BAD_AAD');
    expect(reasonOf(() => box.seal('x', { ...aad, table: '' }))).toBe('BAD_AAD');
  });

  it('key rotation: an old value opens, needs a rewrap, and rewrap moves it to the current key', () => {
    const legacy = oldBox.seal('totp-seed', aad);
    expect(box.keyIdOf(legacy)).toBe('k-old');
    expect(box.needsRewrap(legacy)).toBe(true);
    const fresh = box.rewrap(legacy, aad);
    expect(box.keyIdOf(fresh)).toBe('k-new');
    expect(box.open(fresh, aad)).toBe('totp-seed');
    expect(box.rewrap(fresh, aad)).toBe(fresh);
    expect(box.currentKeyId).toBe('k-new');
  });

  it('secretAadString is the spec\'s "tenant|service|table|column|row|kid"', () => {
    expect(secretAadString(aad, 'k-new')).toBe('01900000-0000-7000-8000-000000000001|mail|mailbox_secrets|sealed|row-1|k-new');
  });

  it('maskSecret (lifted) shows only the last characters', () => {
    expect(maskSecret('app-password')).toBe('••••word');
    expect(maskSecret('abc')).toBe('•••');
    expect(maskSecret(null)).toBe('');
  });
});
```

`v2/libs/crypto/src/hash.spec.ts` (known-answer vectors: FIPS 180-2 "abc", RFC 4231 test case 2):

```ts
import { constantTimeEqual, hmacSha256Hex, newOpaqueToken, sha256Hex } from './hash';

describe('hash helpers', () => {
  it('sha256Hex of a string and of its bytes agree (known vector)', () => {
    expect(sha256Hex('abc')).toBe('ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad');
    expect(sha256Hex(new TextEncoder().encode('abc'))).toBe(sha256Hex('abc'));
  });

  it('hmacSha256Hex matches RFC 4231 test case 2', () => {
    const key = new TextEncoder().encode('Jefe');
    expect(hmacSha256Hex(key, 'what do ya want for nothing?')).toBe('5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843');
  });

  it('constantTimeEqual: equal, different, different length', () => {
    expect(constantTimeEqual('abc', 'abc')).toBe(true);
    expect(constantTimeEqual('abc', 'abd')).toBe(false);
    expect(constantTimeEqual('abc', 'abcd')).toBe(false);
  });

  it('newOpaqueToken is base64url of the requested size and unique', () => {
    const t = newOpaqueToken();
    expect(t).toMatch(/^[A-Za-z0-9_-]{43}$/);
    expect(newOpaqueToken()).not.toBe(t);
    expect(newOpaqueToken(16)).toMatch(/^[A-Za-z0-9_-]{22}$/);
    expect(() => newOpaqueToken(8)).toThrow(RangeError);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm install && pnpm --filter @jeeta/crypto test`
Expected: FAIL — `Cannot find module './key-ring' from 'src/key-ring.spec.ts'`, `Cannot find module './key-ring' from 'src/secret-box.spec.ts'` (its first missing import) and `Cannot find module './hash' from 'src/hash.spec.ts'`.

- [ ] **Step 3: Implement**

**3a — `key-ring.ts`** (new):

```ts
// Spec §10.2 / D40: one key-ring file per service, content "<kid>:<base64 32 bytes>" entries joined by ",", first entry
// current. Errors name the entry index, never key material.
export interface KeyRingEntry {
  /** /^[a-z0-9-]{1,32}$/ */
  id: string;
  /** 32 bytes */
  key: Uint8Array;
}
export interface KeyRing {
  current: KeyRingEntry;
  all: ReadonlyArray<KeyRingEntry>;
}

const KID_RE = /^[a-z0-9-]{1,32}$/;
const BASE64_RE = /^[A-Za-z0-9+/]*={0,2}$/;

/** Strict standard base64 (canonical, padded) decoding to exactly expectedBytes; throws otherwise. */
export function decodeBase64Key(value: string, expectedBytes: number): Uint8Array {
  if (value.length % 4 !== 0 || !BASE64_RE.test(value)) throw new Error('key is not canonical base64');
  const bytes = Buffer.from(value, 'base64');
  if (bytes.toString('base64') !== value) throw new Error('key is not canonical base64');
  if (bytes.length !== expectedBytes) throw new Error(`key must be ${expectedBytes} bytes, got ${bytes.length}`);
  return new Uint8Array(bytes);
}

/** A single base64 32-byte key (e.g. one entry of a delivered probe-marker key ring). */
export function parseHmacKey(base64Key: string): Uint8Array {
  return decodeBase64Key(base64Key.trim(), 32);
}

export function parseKeyRing(spec: string): KeyRing {
  const entries = spec.trim().split(',').map((s) => s.trim());
  if (entries.length === 0 || entries[0] === '') throw new Error('key ring is empty');
  const all: KeyRingEntry[] = [];
  entries.forEach((entry, i) => {
    const colon = entry.indexOf(':');
    const id = colon < 0 ? '' : entry.slice(0, colon);
    if (!KID_RE.test(id)) throw new Error(`key ring entry ${i + 1}: key id must match ${KID_RE.source}`);
    if (all.some((e) => e.id === id)) throw new Error(`key ring entry ${i + 1}: duplicate key id ${id}`);
    let key: Uint8Array;
    try {
      key = decodeBase64Key(entry.slice(colon + 1), 32);
    } catch (e) {
      throw new Error(`key ring entry ${i + 1} (${id}): ${(e as Error).message}`, { cause: e });
    }
    all.push({ id, key });
  });
  const current = all[0];
  if (current === undefined) throw new Error('key ring is empty');
  return { current, all };
}
```

**3b — `secret-box.ts`.** From `v2/`:

```bash
cp ../backend/src/common/crypto/secret-box.helper.ts libs/crypto/src/secret-box.ts
```

Edits. v1 lines 1–84 (the `crypto` import, the `v1:` format comment, `VERSION`, the env-reading `masterKey()`, `isSecretBoxConfigured`, `sealSecret`, `openSecret`, `hmacHex`) are replaced: the key comes from an injected ring instead of `process.env.MARKETING_SECRET_KEY`, the format is `s1.<kid>.<iv>.<tag>.<ct>` (base64url) instead of `v1:<iv>:<tag>:<ct>`, the AAD binds every value to its row (spec §10.2), `isSecretBoxConfigured` is dropped (contracts §3.6) and the keyed `hmacHex` becomes `hmacSha256Hex` with an explicit key (3c). The cipher calls — `createCipheriv('aes-256-gcm', key, iv)` with a 12-byte `randomBytes` IV, `getAuthTag`, `setAuthTag`, `decipher.final()` — are v1's. v1 lines 86–91 (`maskSecret`) stay byte for byte. Replace lines 1–84 with:

```ts
import { createCipheriv, createDecipheriv, randomBytes } from 'node:crypto';
import type { KeyRing, KeyRingEntry } from './key-ring';

/**
 * AES-256-GCM sealing of secrets at rest (lifted from v1 `backend/src/common/crypto/secret-box.helper.ts`: same
 * algorithm and 12-byte random IV; the key ring is injected instead of read from the environment, every value names
 * its key id, and it is bound to its row by additional authenticated data, spec §10.2). Format:
 *
 *   s1.<kid>.<iv>.<tag>.<ciphertext>        (base64url parts)
 *
 * AAD = "tenant|service|table|column|row|kid": a sealed value cannot be moved to another row, column, table,
 * service or tenant, and cannot be opened under another key id.
 */

const VERSION = 's1';
const KID_RE = /^[a-z0-9-]{1,32}$/;

/** Spec §10.2 AAD parts. Each part: non-empty, no '|'. */
export interface SecretAad {
  tenantId: string;
  service: 'auth' | 'mail' | 'monitor';
  table: string;
  column: string;
  rowId: string;
}

export type SecretBoxFailure = 'FORMAT' | 'UNKNOWN_KEY' | 'AUTH_FAILED' | 'BAD_AAD';

export class SecretBoxError extends Error {
  readonly reason: SecretBoxFailure;
  constructor(reason: SecretBoxFailure, message?: string, options?: ErrorOptions) {
    super(message ?? `secret box: ${reason}`, options);
    this.name = 'SecretBoxError';
    this.reason = reason;
  }
}

export function secretAadString(aad: SecretAad, keyId: string): string {
  const parts = [aad.tenantId, aad.service, aad.table, aad.column, aad.rowId, keyId];
  if (parts.some((p) => typeof p !== 'string' || p.length === 0 || p.includes('|'))) {
    throw new SecretBoxError('BAD_AAD', 'secret box: every AAD part must be non-empty and contain no "|"');
  }
  return parts.join('|');
}

export interface SecretBox {
  readonly currentKeyId: string;
  /** AES-256-GCM, 12-byte random IV. Output "s1.<kid>.<iv>.<tag>.<ct>" (base64url parts). */
  seal(plaintext: string, aad: SecretAad): string;
  /** Throws SecretBoxError. */
  open(sealed: string, aad: SecretAad): string;
  /** Throws SecretBoxError('FORMAT'). */
  keyIdOf(sealed: string): string;
  /** True when `sealed` was made with a key other than the current one. */
  needsRewrap(sealed: string): boolean;
  /** open + seal under the current key (the key-rotation job, spec §10.2); returns the input when already current. */
  rewrap(sealed: string, aad: SecretAad): string;
}

interface Parsed {
  kid: string;
  iv: Buffer;
  tag: Buffer;
  ct: Buffer;
}

const B64URL_RE = /^[A-Za-z0-9_-]*$/;

function parse(sealed: string): Parsed {
  const parts = sealed.split('.');
  const [version, kid, iv, tag, ct] = parts;
  if (parts.length !== 5 || version !== VERSION || kid === undefined || !KID_RE.test(kid)
      || iv === undefined || tag === undefined || ct === undefined
      || !B64URL_RE.test(iv) || !B64URL_RE.test(tag) || !B64URL_RE.test(ct)) {
    throw new SecretBoxError('FORMAT', 'secret box: not an s1 sealed value');
  }
  const parsed = { kid, iv: Buffer.from(iv, 'base64url'), tag: Buffer.from(tag, 'base64url'), ct: Buffer.from(ct, 'base64url') };
  if (parsed.iv.length !== 12 || parsed.tag.length !== 16) throw new SecretBoxError('FORMAT', 'secret box: bad IV or tag length');
  return parsed;
}

export function createSecretBox(ring: KeyRing): SecretBox {
  const byId = new Map<string, KeyRingEntry>(ring.all.map((e) => [e.id, e]));
  const current = ring.current;
  const seal = (plaintext: string, aad: SecretAad): string => {
    const additional = Buffer.from(secretAadString(aad, current.id), 'utf8');
    const iv = randomBytes(12); // GCM standard nonce length
    const cipher = createCipheriv('aes-256-gcm', current.key, iv);
    cipher.setAAD(additional);
    const ct = Buffer.concat([cipher.update(plaintext, 'utf8'), cipher.final()]);
    const tag = cipher.getAuthTag();
    return [VERSION, current.id, iv.toString('base64url'), tag.toString('base64url'), ct.toString('base64url')].join('.');
  };
  const open = (sealed: string, aad: SecretAad): string => {
    const p = parse(sealed);
    const entry = byId.get(p.kid);
    if (!entry) throw new SecretBoxError('UNKNOWN_KEY', `secret box: key id ${p.kid} is not in the ring`);
    const additional = Buffer.from(secretAadString(aad, p.kid), 'utf8');
    try {
      const decipher = createDecipheriv('aes-256-gcm', entry.key, p.iv);
      decipher.setAAD(additional);
      decipher.setAuthTag(p.tag);
      return Buffer.concat([decipher.update(p.ct), decipher.final()]).toString('utf8');
    } catch (e) {
      throw new SecretBoxError('AUTH_FAILED', 'secret box: authentication failed (wrong key, row or tampered value)', { cause: e });
    }
  };
  const keyIdOf = (sealed: string): string => parse(sealed).kid;
  return {
    currentKeyId: current.id,
    seal,
    open,
    keyIdOf,
    needsRewrap: (sealed) => keyIdOf(sealed) !== current.id,
    rewrap: (sealed, aad) => (keyIdOf(sealed) === current.id ? sealed : seal(open(sealed, aad), aad)),
  };
}
```

(`SecretBoxFailure` is exported for the module's own type only; `index.ts` does not re-export it.)

**3c — `hash.ts`.** From `v2/`:

```bash
cp ../backend/src/modules/mcp-oauth/mcp-oauth.crypto.ts libs/crypto/src/hash.ts
```

Edits: the import gains `createHmac`; `sha256Hex(raw: string)` → `sha256Hex(data: string | Uint8Array)`; `newSecret(prefix = '')` → `newOpaqueToken(bytes = 32)` (no prefix, size bounded); `pkceS256Challenge` is deleted (no OAuth server in v2, spec §7.1 "Yapmadıkları"); `secureEquals` → `constantTimeEqual` (same body); `hmacSha256Hex` is added. The file then reads:

```ts
import { createHash, createHmac, randomBytes, timingSafeEqual } from 'node:crypto';

/**
 * Hashes, HMAC, constant-time comparison and opaque tokens (lifted from v1
 * `backend/src/modules/mcp-oauth/mcp-oauth.crypto.ts`: `sha256Hex` widened to bytes, `newSecret` → `newOpaqueToken`,
 * `secureEquals` → `constantTimeEqual`; `pkceS256Challenge` is not carried over).
 */

/** SHA-256, hex. Right for 256-bit random secrets (refresh tokens): nothing to brute-force, an indexed lookup. */
export function sha256Hex(data: string | Uint8Array): string {
  return createHash('sha256').update(data).digest('hex');
}

/** HMAC-SHA256, hex (erasure and suppression HMACs, D40; the probe marker signature). */
export function hmacSha256Hex(key: Uint8Array, data: string): string {
  return createHmac('sha256', key).update(data, 'utf8').digest('hex');
}

/** Constant-time string compare for secret-derived values: false on a length mismatch, no early exit otherwise. */
export function constantTimeEqual(a: string, b: string): boolean {
  const left = Buffer.from(a, 'utf8');
  const right = Buffer.from(b, 'utf8');
  if (left.length !== right.length) return false;
  return timingSafeEqual(left, right);
}

/** CSPRNG bytes, base64url (default 32 bytes = 256 bits). */
export function newOpaqueToken(bytes = 32): string {
  if (!Number.isInteger(bytes) || bytes < 16 || bytes > 1024) throw new RangeError(`newOpaqueToken: bytes must be 16..1024, got ${bytes}`);
  return randomBytes(bytes).toString('base64url');
}
```

**3d — `index.ts`**:

```ts
// @jeeta/crypto — the complete public API of docs/v2/contracts.md §3.6 (Node only; adapters and composition).
export type { KeyRingEntry, KeyRing } from './key-ring';
export { parseKeyRing, parseHmacKey, decodeBase64Key } from './key-ring';
export type { SecretAad, SecretBox } from './secret-box';
export { secretAadString, SecretBoxError, createSecretBox, maskSecret } from './secret-box';
export { hmacSha256Hex, sha256Hex, constantTimeEqual, newOpaqueToken } from './hash';
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/crypto test && pnpm build && pnpm typecheck && pnpm lint && pnpm arch`
Expected: `Test Suites: 3 passed, 3 total`, `Tests: 19 passed, 19 total`; the rest silent or `✔ no dependency violations found (…)`. `git status --short -- ../backend` prints nothing.

- [ ] **Step 5: Commit**

```bash
cd ..   # commits run from the repository root
git add v2/libs/crypto v2/tsconfig.json v2/tsconfig.build.json v2/pnpm-lock.yaml
git commit -m "feat(v2-crypto): key rings, AAD-bound s1 secret box, HMAC and opaque tokens"
cd v2
```

### Task 9: `@jeeta/auth-client` — the EdDSA token verifier and the JWKS source

Spec T5 and §7.1: EdDSA (Ed25519) access tokens of 10 minutes; every claim (`iss, aud, sub, tid, typ, sid, kid, auth_time, amr, iat, exp, stepUpAt`) is mandatory and a token missing one is refused; the gateway accepts only `typ: operator`; keys come from KV bucket `v2-auth-jwks` and are kept in memory and in a local file, so issued tokens keep verifying while auth or NATS is down. Contracts §3.7 gives the API; Contract addition A3 removes the dependency on `@jeeta/bus` (built later, by plan 01b) through the structural port `JwksKvReader` and adds `JwksSource.refresh()` for the "unknown kid → immediate KV read, at most once every 5 s" rule. jose 6 is ESM only: Node 24 `require`s it natively; Jest needs the transform of A7 (Step 4 shows why).

**Files:**
- Create: `v2/libs/auth-client/package.json`, `tsconfig.json`, `tsconfig.build.json`, `jest.config.cjs`, `src/cookies.ts`, `src/jwks-source.ts`, `src/verifier.ts`, `src/index.ts`, `test/tokens.ts`
- Modify: `v2/pnpm-workspace.yaml` (pin `jose: 6.2.12`, A2), `v2/jest.base.cjs` (jose transform, A7), `v2/tsconfig.json`, `v2/tsconfig.build.json`
- Test: `v2/libs/auth-client/src/verifier.spec.ts`, `jwks-source.spec.ts`, `cookies.spec.ts`

**Interfaces:**
- Consumes: from `@jeeta/kernel`: `Clock`, `Result`, `ok`, `err`, `domainError`, `FakeClock` (tests); from `@jeeta/contracts`: `AccessTokenClaimsSchema`, `AccessTokenClaims`, `JwksDocumentSchema`, `JwksDocument`, `JwkEd25519`, `Actor`, `AppError`, `ErrorCode`, `KvBucketName`, `JWKS_KV_KEY`, `REFRESH_COOKIE`.
- Produces (from `@jeeta/auth-client`, contracts §3.7 with A3):
  - `interface JwksSource { current(): JwksDocument | null; ready(timeoutMs?: number): Promise<boolean>; loadedAt(): string | null; keyCount(): number; refresh?(): Promise<void> }`
  - `interface JwksKvEntry { key: string; value: string; revision: number; createdAt: string }`, `interface JwksKvReader { kvGet(bucket, key): Promise<JwksKvEntry | null>; kvPoll(bucket, key, everyMs, handler): Promise<{ readonly name: string; stop(): Promise<void> }> }` — any `MessageBus` of plan 01b satisfies it
  - `class StaticJwksSource implements JwksSource { constructor(doc: JwksDocument) }` (validates the document)
  - `class KvJwksSource implements JwksSource { constructor(bus: JwksKvReader, opts: { clock: Clock; cacheFile: string; pollMs?: number; onError?: (e: unknown) => void }); start(): Promise<void>; stop(): Promise<void>; flushed(): Promise<void>; refresh(): Promise<void> }` — bucket `v2-auth-jwks`, key `jwks`, poll 30 000 ms, cache file written atomically (temp + rename, mode 0600); an entry with a lower revision than the loaded one is ignored unless its `createdAt` is later (a late poll answer never brings back a key set without the rotated key; a re-created bucket is followed)
  - `interface VerifiedToken { claims: AccessTokenClaims; actor: { kind: 'operator'; id: string; stepUpAt: number }; expired: boolean }`, `interface TokenVerifier { verify(token: string | null, opts?: { acceptExpiredUpToMs?: number }): Promise<Result<VerifiedToken, AppError>> }`, `createTokenVerifier(opts: { jwks: JwksSource; issuer: string; audience: string; clock: Clock; clockToleranceSec?: number }): TokenVerifier` (tolerance 5 s) — errors `AUTH_TOKEN_MISSING | AUTH_TOKEN_INVALID | AUTH_TOKEN_EXPIRED | AUTH_TOKEN_WRONG_TYPE | AUTH_KEYS_UNAVAILABLE` (the last `retriable: true`); revocation and the `tid` tenant check stay with the gateway (contracts §1.3, §6.7)
  - `cookieValue(header: string | undefined, cookieName: string): string | null`, `refreshTokenFromCookieHeader(header): string | null` (cookie `__Secure-jeeta_rt`)

- [ ] **Step 1: Create the package and write the failing tests**

In `v2/pnpm-workspace.yaml`, after the `zod: 4.6.5` line, add:

```yaml
  # operator tokens (EdDSA JWT verification, @jeeta/auth-client)
  jose: 6.2.12
```

`v2/libs/auth-client/package.json`:

```json
{
  "name": "@jeeta/auth-client",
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
    "@jeeta/kernel": "workspace:*",
    "jose": "catalog:"
  }
}
```

`v2/libs/auth-client/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/auth-client.tsbuildinfo",
    "types": ["node", "jest"]
  },
  "include": ["src/**/*.ts", "test/**/*.ts"],
  "references": [{ "path": "../kernel/tsconfig.build.json" }, { "path": "../contracts/tsconfig.build.json" }]
}
```

`v2/libs/auth-client/tsconfig.build.json`:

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
  "references": [{ "path": "../kernel/tsconfig.build.json" }, { "path": "../contracts/tsconfig.build.json" }]
}
```

`v2/libs/auth-client/jest.config.cjs`:

```js
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'auth-client',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts'],
};
```

In `v2/tsconfig.json` add `{ "path": "libs/auth-client" }`; in `v2/tsconfig.build.json` add `{ "path": "libs/auth-client/tsconfig.build.json" }`.

`v2/libs/auth-client/test/tokens.ts` (test-only signing helpers; a fresh Ed25519 key per call, no committed key material):

```ts
// Test-only signing helpers: a fresh Ed25519 key per call, tokens with every spec §7.1 claim.
import { SignJWT, exportJWK, generateKeyPair, type CryptoKey } from 'jose';
import type { JwkEd25519, JwksDocument } from '@jeeta/contracts';

export const ISSUER = 'jeeta-v2-auth-test';
export const AUDIENCE = 'jeeta-v2-gateway-test';
export const id = (n: number): string => `01900000-0000-7000-8000-${n.toString(16).padStart(12, '0')}`;

export interface TestKey {
  kid: string;
  privateKey: CryptoKey;
  jwk: JwkEd25519;
}

export async function newKey(kid: string): Promise<TestKey> {
  const { publicKey, privateKey } = await generateKeyPair('EdDSA', { crv: 'Ed25519', extractable: true });
  const pub = await exportJWK(publicKey);
  return { kid, privateKey, jwk: { kty: 'OKP', crv: 'Ed25519', x: String(pub.x), kid, alg: 'EdDSA', use: 'sig' } };
}

export const jwksOf = (...keys: TestKey[]): JwksDocument => ({
  keys: keys.map((k) => k.jwk),
  activeKid: keys[0]!.kid,
  publishedAt: '2026-10-02T11:00:00.000Z',
});

/** All twelve claims, valid at nowSec; `over` replaces or (with undefined) removes claims. */
export function claims(nowSec: number, kid: string, over: Record<string, unknown> = {}): Record<string, unknown> {
  const base: Record<string, unknown> = {
    iss: ISSUER, aud: AUDIENCE, sub: id(1), tid: id(2), typ: 'operator', sid: id(3), kid,
    auth_time: nowSec - 60, amr: ['pwd', 'otp'], stepUpAt: 0, iat: nowSec - 10, exp: nowSec + 590,
  };
  for (const [k, v] of Object.entries(over)) {
    if (v === undefined) delete base[k];
    else base[k] = v;
  }
  return base;
}

export function sign(key: TestKey, body: Record<string, unknown>, headerKid = key.kid): Promise<string> {
  return new SignJWT(body).setProtectedHeader({ alg: 'EdDSA', kid: headerKid }).sign(key.privateKey);
}
```

`v2/libs/auth-client/src/verifier.spec.ts`:

```ts
import { SignJWT } from 'jose';
import { FakeClock } from '@jeeta/kernel';
import type { JwksDocument } from '@jeeta/contracts';
import { StaticJwksSource, type JwksSource } from './jwks-source';
import { createTokenVerifier } from './verifier';
import { AUDIENCE, ISSUER, claims, id, jwksOf, newKey, sign, type TestKey } from '../test/tokens';

const START = '2026-10-02T12:00:00.000Z';
const NOW = Date.parse(START) / 1000;
const KID = 'k-20261002-a1b2c3';

describe('createTokenVerifier (spec §7.1, contracts §3.7)', () => {
  let key: TestKey;
  let clock: FakeClock;
  const verifierFor = (jwks: JwksSource) => createTokenVerifier({ jwks, issuer: ISSUER, audience: AUDIENCE, clock });
  const codeOf = async (token: string | null, jwks?: JwksSource, opts?: { acceptExpiredUpToMs?: number }) => {
    const r = await verifierFor(jwks ?? new StaticJwksSource(jwksOf(key))).verify(token, opts);
    return r.ok ? 'OK' : r.error.code;
  };

  beforeAll(async () => {
    key = await newKey(KID);
  });
  beforeEach(() => {
    clock = new FakeClock(START);
  });

  it('accepts a token with every claim and returns the operator actor the gateway forwards', async () => {
    const r = await verifierFor(new StaticJwksSource(jwksOf(key))).verify(await sign(key, claims(NOW, KID, { stepUpAt: NOW - 30 })));
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    expect(r.value.actor).toEqual({ kind: 'operator', id: id(1), stepUpAt: NOW - 30 });
    expect(r.value.expired).toBe(false);
    expect(r.value.claims.sid).toBe(id(3));
  });

  it('no token → AUTH_TOKEN_MISSING; no key set yet → AUTH_KEYS_UNAVAILABLE (retriable)', async () => {
    expect(await codeOf(null)).toBe('AUTH_TOKEN_MISSING');
    expect(await codeOf('')).toBe('AUTH_TOKEN_MISSING');
    const empty: JwksSource = { current: () => null, ready: () => Promise.resolve(false), loadedAt: () => null, keyCount: () => 0 };
    const r = await verifierFor(empty).verify(await sign(key, claims(NOW, KID)));
    expect(!r.ok && r.error).toMatchObject({ code: 'AUTH_KEYS_UNAVAILABLE', retriable: true });
  });

  it('a token signed by another key under the same kid, or a garbage token, is invalid', async () => {
    const forger = await newKey(KID);
    expect(await codeOf(await sign(forger, claims(NOW, KID)))).toBe('AUTH_TOKEN_INVALID');
    expect(await codeOf('not.a.jwt')).toBe('AUTH_TOKEN_INVALID');
  });

  it('only EdDSA is accepted: an HS256 token is invalid even if its kid is known', async () => {
    const hs = await new SignJWT(claims(NOW, KID)).setProtectedHeader({ alg: 'HS256', kid: KID }).sign(new Uint8Array(32).fill(1));
    expect(await codeOf(hs)).toBe('AUTH_TOKEN_INVALID');
  });

  it('every claim is mandatory and no extra claim is allowed', async () => {
    for (const missing of ['iss', 'aud', 'sub', 'tid', 'sid', 'kid', 'auth_time', 'amr', 'stepUpAt', 'iat', 'exp']) {
      expect([missing, await codeOf(await sign(key, claims(NOW, KID, { [missing]: undefined })))]).toEqual([missing, 'AUTH_TOKEN_INVALID']);
    }
    expect(await codeOf(await sign(key, claims(NOW, KID, { role: 'admin' })))).toBe('AUTH_TOKEN_INVALID');
  });

  it('typ other than operator → AUTH_TOKEN_WRONG_TYPE; wrong issuer, audience or claim kid → invalid', async () => {
    expect(await codeOf(await sign(key, claims(NOW, KID, { typ: 'service' })))).toBe('AUTH_TOKEN_WRONG_TYPE');
    expect(await codeOf(await sign(key, claims(NOW, KID, { typ: undefined })))).toBe('AUTH_TOKEN_WRONG_TYPE');
    expect(await codeOf(await sign(key, claims(NOW, KID, { iss: 'someone-else' })))).toBe('AUTH_TOKEN_INVALID');
    expect(await codeOf(await sign(key, claims(NOW, KID, { aud: 'console' })))).toBe('AUTH_TOKEN_INVALID');
    expect(await codeOf(await sign(key, claims(NOW, 'k-20261002-ffffff')))).toBe('AUTH_TOKEN_INVALID');
  });

  it('expired → AUTH_TOKEN_EXPIRED, unless the read-only window admits it (then expired: true)', async () => {
    const token = await sign(key, claims(NOW, KID, { iat: NOW - 700, exp: NOW - 100 }));
    expect(await codeOf(token)).toBe('AUTH_TOKEN_EXPIRED');
    const r = await verifierFor(new StaticJwksSource(jwksOf(key))).verify(token, { acceptExpiredUpToMs: 3_600_000 });
    expect(r.ok && r.value.expired).toBe(true);
    expect(await codeOf(token, undefined, { acceptExpiredUpToMs: 50_000 })).toBe('AUTH_TOKEN_EXPIRED');
    const forged = await sign(await newKey(KID), claims(NOW, KID, { iat: NOW - 700, exp: NOW - 100 }));
    expect(await codeOf(forged, undefined, { acceptExpiredUpToMs: 3_600_000 })).toBe('AUTH_TOKEN_INVALID');
  });

  it('uses the injected clock: the same token is expired one hour later', async () => {
    const token = await sign(key, claims(NOW, KID));
    expect(await codeOf(token)).toBe('OK');
    await clock.advance(3_600_000);
    expect(await codeOf(token)).toBe('AUTH_TOKEN_EXPIRED');
  });

  it('an unknown kid asks the source to refresh once, then verifies with the rotated key', async () => {
    const next = await newKey('k-20261003-0a0b0c');
    let doc: JwksDocument = jwksOf(key);
    let refreshes = 0;
    const rotating: JwksSource = {
      current: () => doc, ready: () => Promise.resolve(true), loadedAt: () => START, keyCount: () => doc.keys.length,
      refresh: () => {
        refreshes += 1;
        doc = jwksOf(next, key);
        return Promise.resolve();
      },
    };
    expect(await codeOf(await sign(next, claims(NOW, next.kid)), rotating)).toBe('OK');
    expect(refreshes).toBe(1);
  });
});
```

`v2/libs/auth-client/src/jwks-source.spec.ts`:

```ts
import { mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { FakeClock } from '@jeeta/kernel';
import type { KvBucketName } from '@jeeta/contracts';
import { KvJwksSource, StaticJwksSource, type JwksKvEntry, type JwksKvReader } from './jwks-source';
import { jwksOf, newKey, type TestKey } from '../test/tokens';

/** In-memory stand-in for MessageBus.kvGet / kvPoll on v2-auth-jwks. */
class FakeKv implements JwksKvReader {
  entry: JwksKvEntry | null = null;
  gets = 0;
  private handlers: Array<(e: JwksKvEntry | null) => void> = [];
  /** Hands an entry to the poll handlers without changing what kvGet returns (a slow, late poll result). */
  deliver(entry: JwksKvEntry): void {
    for (const h of this.handlers) h(entry);
  }
  put(value: string): void {
    this.entry = { key: 'jwks', value, revision: (this.entry?.revision ?? 0) + 1, createdAt: '2026-10-02T12:00:00.000Z' };
    for (const h of this.handlers) h(this.entry);
  }
  kvGet(bucket: KvBucketName, key: string): Promise<JwksKvEntry | null> {
    expect([bucket, key]).toEqual(['v2-auth-jwks', 'jwks']);
    this.gets += 1;
    return Promise.resolve(this.entry);
  }
  kvPoll(_b: KvBucketName, _k: string, _everyMs: number, handler: (e: JwksKvEntry | null) => void) {
    this.handlers.push(handler);
    handler(this.entry);
    return Promise.resolve({ name: 'jwks-poll', stop: () => Promise.resolve() });
  }
}

describe('KvJwksSource (spec §7.1: tokens keep verifying while auth or NATS is down)', () => {
  let a: TestKey;
  let b: TestKey;
  let dir: string;
  beforeAll(async () => {
    a = await newKey('k-20261002-a1b2c3');
    b = await newKey('k-20261003-0a0b0c');
  });
  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), 'jwks-'));
  });

  it('loads the KV document, writes the 0600 cache file, and follows a rotation', async () => {
    const kv = new FakeKv();
    kv.put(JSON.stringify(jwksOf(a)));
    const cacheFile = join(dir, 'jwks.json');
    const src = new KvJwksSource(kv, { clock: new FakeClock(), cacheFile });
    expect(await src.ready()).toBe(false);
    await src.start();
    expect(await src.ready()).toBe(true);
    expect(src.keyCount()).toBe(1);
    await src.flushed();
    expect(statSync(cacheFile).mode & 0o777).toBe(0o600);
    kv.put(JSON.stringify(jwksOf(b, a)));
    expect(src.current()?.activeKid).toBe(b.kid);
    await src.flushed();
    expect((JSON.parse(readFileSync(cacheFile, 'utf8')) as { activeKid: string }).activeKid).toBe(b.kid);
    await src.stop();
  });

  it('starts from the cache file when the KV has nothing (NATS down after a restart)', async () => {
    const cacheFile = join(dir, 'jwks.json');
    writeFileSync(cacheFile, JSON.stringify(jwksOf(a)));
    const src = new KvJwksSource(new FakeKv(), { clock: new FakeClock(), cacheFile });
    await src.start();
    expect(src.current()?.activeKid).toBe(a.kid);
  });

  it('ignores an invalid document (onError) and keeps the last good one', async () => {
    const kv = new FakeKv();
    kv.put(JSON.stringify(jwksOf(a)));
    const errors: unknown[] = [];
    const src = new KvJwksSource(kv, { clock: new FakeClock(), cacheFile: join(dir, 'c.json'), onError: (e) => errors.push(e) });
    await src.start();
    kv.put('{"keys":[]}');
    kv.put('not json');
    expect(errors).toHaveLength(2);
    expect(src.current()?.activeKid).toBe(a.kid);
    writeFileSync(join(dir, 'broken.json'), '{');
    const fresh = new KvJwksSource(new FakeKv(), { clock: new FakeClock(), cacheFile: join(dir, 'broken.json') });
    await fresh.start();
    expect(fresh.current()).toBeNull();
  });

  it('refresh() reads the KV at once, at most once every 5 s of monotonic time', async () => {
    const kv = new FakeKv();
    const clock = new FakeClock();
    const src = new KvJwksSource(kv, { clock, cacheFile: join(dir, 'c.json') });
    await src.start();
    kv.entry = { key: 'jwks', value: JSON.stringify(jwksOf(a)), revision: 7, createdAt: '2026-10-02T12:00:00.000Z' };
    await src.refresh();
    await src.refresh();
    expect(kv.gets).toBe(1);
    expect(src.current()?.activeKid).toBe(a.kid);
    await clock.advance(5_000);
    await src.refresh();
    expect(kv.gets).toBe(2);
  });

  it('never steps back to an older revision that a slow poll delivers late; a re-created bucket is followed', async () => {
    const kv = new FakeKv();
    const src = new KvJwksSource(kv, { clock: new FakeClock(), cacheFile: join(dir, 'c.json') });
    await src.start();
    kv.entry = { key: 'jwks', value: JSON.stringify(jwksOf(b, a)), revision: 8, createdAt: '2026-10-02T12:05:00.000Z' };
    await src.refresh();
    expect(src.current()?.activeKid).toBe(b.kid);
    kv.deliver({ key: 'jwks', value: JSON.stringify(jwksOf(a)), revision: 7, createdAt: '2026-10-02T12:00:00.000Z' });
    expect(src.current()?.activeKid).toBe(b.kid);
    kv.deliver({ key: 'jwks', value: JSON.stringify(jwksOf(a)), revision: 1, createdAt: '2026-10-02T13:00:00.000Z' });
    expect(src.current()?.activeKid).toBe(a.kid);
    await src.stop();
  });

  it('ready(timeout) resolves true as soon as a document arrives', async () => {
    const kv = new FakeKv();
    const src = new KvJwksSource(kv, { clock: new FakeClock(), cacheFile: join(dir, 'c.json') });
    await src.start();
    const waiting = src.ready(5_000);
    kv.put(JSON.stringify(jwksOf(a)));
    expect(await waiting).toBe(true);
  });

  it('StaticJwksSource validates its document', () => {
    expect(new StaticJwksSource(jwksOf(a)).keyCount()).toBe(1);
    expect(() => new StaticJwksSource({ ...jwksOf(a), activeKid: 'k-20990101-000000' })).toThrow();
  });
});
```

`v2/libs/auth-client/src/cookies.spec.ts`:

```ts
import { cookieValue, refreshTokenFromCookieHeader } from './cookies';

describe('cookie helpers (contracts §7.2)', () => {
  it('finds a cookie by exact name; first occurrence wins; absent or empty is null', () => {
    const header = 'theme=dark; __Host-jeeta_at=eyJ.a.b; __Secure-jeeta_rt=rt-1; __Host-jeeta_at=second';
    expect(cookieValue(header, '__Host-jeeta_at')).toBe('eyJ.a.b');
    expect(cookieValue(header, 'jeeta_at')).toBeNull();
    expect(cookieValue('a=; b=1', 'a')).toBeNull();
    expect(cookieValue(undefined, 'a')).toBeNull();
    expect(refreshTokenFromCookieHeader(header)).toBe('rt-1');
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm install && pnpm --filter @jeeta/auth-client test`
Expected: FAIL — `Cannot find module './jwks-source' from 'src/jwks-source.spec.ts'`, `Cannot find module './cookies' from 'src/cookies.spec.ts'`, and `verifier.spec.ts` already stops at its first import with `Must use import to load ES Module: …/jose/dist/webapi/index.js` (Steps 4–5 explain and fix that).

- [ ] **Step 3: Implement**

`v2/libs/auth-client/src/cookies.ts`:

```ts
import { REFRESH_COOKIE } from '@jeeta/contracts';

/** The value of cookie `cookieName` in a Cookie request header; null when absent or empty. The first occurrence
 *  wins (a `__Host-` / `__Secure-` cookie cannot be shadowed by a sibling domain, contracts §7.2). */
export function cookieValue(header: string | undefined, cookieName: string): string | null {
  if (!header) return null;
  for (const part of header.split(';')) {
    const eq = part.indexOf('=');
    if (eq < 0) continue;
    if (part.slice(0, eq).trim() !== cookieName) continue;
    const value = part.slice(eq + 1).trim();
    return value.length > 0 ? value : null;
  }
  return null;
}

/** cookieValue(header, '__Secure-jeeta_rt'): the refresh cookie (contracts §7.2). */
export function refreshTokenFromCookieHeader(header: string | undefined): string | null {
  return cookieValue(header, REFRESH_COOKIE);
}
```

`v2/libs/auth-client/src/jwks-source.ts`:

```ts
import { mkdir, readFile, rename, writeFile } from 'node:fs/promises';
import { dirname } from 'node:path';
import type { Clock } from '@jeeta/kernel';
import { JWKS_KV_KEY, JwksDocumentSchema, type JwksDocument, type KvBucketName } from '@jeeta/contracts';

/** The JWKS source port: where verification keys come from (spec §7.1, contracts §3.7). */
export interface JwksSource {
  current(): JwksDocument | null;
  /** Resolves true once a document is loaded (from KV or the cache file), false after timeoutMs (default 0). */
  ready(timeoutMs?: number): Promise<boolean>;
  loadedAt(): string | null;
  keyCount(): number;
  /** Re-read the source now (a token named an unknown kid); a no-op for a static source. Never rejects. */
  refresh?(): Promise<void>;
}

/** One KV entry, as MessageBus.kvGet returns it (contracts §3.3 KvEntry). */
export interface JwksKvEntry {
  key: string;
  value: string;
  revision: number;
  createdAt: string;
}
/** The two MessageBus methods KvJwksSource uses (structurally MessageBus.kvGet / kvPoll of @jeeta/bus, §3.3): any
 *  MessageBus can be passed, and @jeeta/auth-client needs no dependency on @jeeta/bus. */
export interface JwksKvReader {
  kvGet(bucket: KvBucketName, key: string): Promise<JwksKvEntry | null>;
  kvPoll(
    bucket: KvBucketName,
    key: string,
    everyMs: number,
    handler: (entry: JwksKvEntry | null) => void,
  ): Promise<{ readonly name: string; stop(): Promise<void> }>;
}

export const JWKS_BUCKET: KvBucketName = 'v2-auth-jwks';
/** A token with an unknown kid triggers an immediate KV read at most this often (contracts §3.7). */
export const JWKS_REFRESH_MIN_INTERVAL_MS = 5_000;

export class StaticJwksSource implements JwksSource {
  private readonly doc: JwksDocument;
  constructor(doc: JwksDocument) {
    this.doc = JwksDocumentSchema.parse(doc);
  }
  current(): JwksDocument | null {
    return this.doc;
  }
  ready(): Promise<boolean> {
    return Promise.resolve(true);
  }
  loadedAt(): string | null {
    return this.doc.publishedAt;
  }
  keyCount(): number {
    return this.doc.keys.length;
  }
}

/**
 * Keys from KV bucket v2-auth-jwks, key `jwks` (D16), polled with kvPoll (no watcher: services create no consumers,
 * D77), kept in memory AND in `cacheFile`, so issued tokens keep verifying while auth or NATS is down and after a
 * restart without NATS (spec §7.1). start() loads the cache file first (a missing or invalid file is ignored).
 * A document that fails JwksDocumentSchema is ignored (onError); an absent entry keeps the last document.
 */
export class KvJwksSource implements JwksSource {
  private readonly bus: JwksKvReader;
  private readonly clock: Clock;
  private readonly cacheFile: string;
  private readonly pollMs: number;
  private readonly onError: (e: unknown) => void;
  private doc: JwksDocument | null = null;
  private loadedAtIso: string | null = null;
  private revision = -1;
  private revisionCreatedAt = '';
  private subscription: { stop(): Promise<void> } | null = null;
  private lastRefreshMs = Number.NEGATIVE_INFINITY;
  private waiters: Array<(loaded: boolean) => void> = [];
  private writing: Promise<void> = Promise.resolve();

  constructor(bus: JwksKvReader, opts: { clock: Clock; cacheFile: string; pollMs?: number; onError?: (e: unknown) => void }) {
    this.bus = bus;
    this.clock = opts.clock;
    this.cacheFile = opts.cacheFile;
    this.pollMs = opts.pollMs ?? 30_000;
    this.onError = opts.onError ?? (() => undefined);
  }

  async start(): Promise<void> {
    try {
      const parsed = JwksDocumentSchema.safeParse(JSON.parse(await readFile(this.cacheFile, 'utf8')));
      if (parsed.success) this.accept(parsed.data, false);
    } catch {
      // no cache yet, or an unreadable one: the KV poll fills it
    }
    this.subscription = await this.bus.kvPoll(JWKS_BUCKET, JWKS_KV_KEY, this.pollMs, (entry) => this.onEntry(entry));
  }

  async stop(): Promise<void> {
    await this.subscription?.stop();
    this.subscription = null;
    await this.writing;
  }

  current(): JwksDocument | null {
    return this.doc;
  }

  ready(timeoutMs = 0): Promise<boolean> {
    if (this.doc !== null) return Promise.resolve(true);
    if (timeoutMs <= 0) return Promise.resolve(false);
    return new Promise<boolean>((resolve) => {
      const timer = setTimeout(() => {
        this.waiters = this.waiters.filter((w) => w !== done);
        resolve(false);
      }, timeoutMs);
      timer.unref();
      const done = (loaded: boolean): void => {
        clearTimeout(timer);
        resolve(loaded);
      };
      this.waiters.push(done);
    });
  }

  loadedAt(): string | null {
    return this.loadedAtIso;
  }

  keyCount(): number {
    return this.doc?.keys.length ?? 0;
  }

  async refresh(): Promise<void> {
    const now = this.clock.monotonicMs();
    if (now - this.lastRefreshMs < JWKS_REFRESH_MIN_INTERVAL_MS) return;
    this.lastRefreshMs = now;
    try {
      this.onEntry(await this.bus.kvGet(JWKS_BUCKET, JWKS_KV_KEY));
    } catch (e) {
      this.onError(e);
    }
  }

  /** Resolves when the last cache write has finished (tests and shutdown). */
  flushed(): Promise<void> {
    return this.writing;
  }

  private onEntry(entry: JwksKvEntry | null): void {
    if (entry === null || entry.revision === this.revision) return;
    // A poll that started before refresh()'s read can answer after it: never step back to an older revision (the
    // rotated key would vanish until the next poll). A lower revision written later is a re-created bucket.
    if (entry.revision < this.revision && entry.createdAt <= this.revisionCreatedAt) return;
    let raw: unknown;
    try {
      raw = JSON.parse(entry.value);
    } catch (e) {
      this.onError(e);
      return;
    }
    const parsed = JwksDocumentSchema.safeParse(raw);
    if (!parsed.success) {
      this.onError(parsed.error);
      return;
    }
    this.revision = entry.revision;
    this.revisionCreatedAt = entry.createdAt;
    this.accept(parsed.data, true);
  }

  private accept(doc: JwksDocument, persist: boolean): void {
    this.doc = doc;
    this.loadedAtIso = this.clock.wallNowIso();
    const waiters = this.waiters;
    this.waiters = [];
    for (const w of waiters) w(true);
    if (persist) this.writing = this.writing.then(() => this.writeCache(doc));
  }

  private async writeCache(doc: JwksDocument): Promise<void> {
    const tmp = `${this.cacheFile}.tmp`;
    try {
      await mkdir(dirname(this.cacheFile), { recursive: true });
      await writeFile(tmp, JSON.stringify(doc), { mode: 0o600 });
      await rename(tmp, this.cacheFile);
    } catch (e) {
      this.onError(e);
    }
  }
}
```

`v2/libs/auth-client/src/verifier.ts` (an expired token inside the read-only window is verified a second time at a moment it was valid, so its signature, issuer and audience are still proven; `typ` is checked before the strict schema so a service token answers `AUTH_TOKEN_WRONG_TYPE`, not `AUTH_TOKEN_INVALID`):

```ts
import { decodeProtectedHeader, errors, importJWK, jwtVerify, type CryptoKey, type JWTPayload } from 'jose';
import { domainError, err, ok, type Clock, type Result } from '@jeeta/kernel';
import { AccessTokenClaimsSchema, type AccessTokenClaims, type Actor, type AppError, type ErrorCode, type JwkEd25519 } from '@jeeta/contracts';
import type { JwksSource } from './jwks-source';

export interface VerifiedToken {
  claims: AccessTokenClaims;
  /** What the gateway puts in RequestEnvelope.actor: { kind: 'operator', id: claims.sub, stepUpAt: claims.stepUpAt }. */
  actor: Extract<Actor, { kind: 'operator' }>;
  /** true only when opts.acceptExpiredUpToMs admitted a token whose exp has passed (the read-only window, §7.5). */
  expired: boolean;
}

export interface TokenVerifier {
  /** EdDSA only, issuer, audience, clockTolerance, currentDate = clock.wallNow(); key = the JWKS entry whose kid
   *  equals the header kid; then AccessTokenClaimsSchema (every claim mandatory, spec §7.1), claim kid = header kid,
   *  typ = 'operator'. Revocation (the gateway's revoked-session set) is not checked here. Never rejects. */
  verify(token: string | null, opts?: { acceptExpiredUpToMs?: number }): Promise<Result<VerifiedToken, AppError>>;
}

const fail = (code: ErrorCode, message: string): Result<never, AppError> =>
  err(domainError(code, message, { retriable: code === 'AUTH_KEYS_UNAVAILABLE' }));

export function createTokenVerifier(opts: {
  jwks: JwksSource;
  issuer: string;
  audience: string;
  clock: Clock;
  clockToleranceSec?: number;
}): TokenVerifier {
  const tolerance = opts.clockToleranceSec ?? 5;
  const keys = new Map<string, Promise<CryptoKey | Uint8Array>>();
  const keyFor = (jwk: JwkEd25519): Promise<CryptoKey | Uint8Array> => {
    const cacheKey = `${jwk.kid}:${jwk.x}`;
    let key = keys.get(cacheKey);
    if (key === undefined) {
      key = importJWK(jwk, 'EdDSA');
      keys.set(cacheKey, key);
    }
    return key;
  };
  const findKey = (kid: string): JwkEd25519 | undefined => opts.jwks.current()?.keys.find((k) => k.kid === kid);

  const check = (token: string, key: CryptoKey | Uint8Array, at: Date): Promise<JWTPayload> =>
    jwtVerify(token, key, {
      algorithms: ['EdDSA'],
      issuer: opts.issuer,
      audience: opts.audience,
      clockTolerance: tolerance,
      currentDate: at,
    }).then((r) => r.payload);

  return {
    async verify(token, verifyOpts = {}) {
      if (token === null || token.length === 0) return fail('AUTH_TOKEN_MISSING', 'no access token');
      if (opts.jwks.current() === null) return fail('AUTH_KEYS_UNAVAILABLE', 'no verification keys loaded yet');
      let kid: string;
      try {
        const header = decodeProtectedHeader(token);
        if (header.alg !== 'EdDSA' || typeof header.kid !== 'string') return fail('AUTH_TOKEN_INVALID', 'token header is not EdDSA with a kid');
        kid = header.kid;
      } catch {
        return fail('AUTH_TOKEN_INVALID', 'token is not a JWS');
      }
      let jwk = findKey(kid);
      if (jwk === undefined && opts.jwks.refresh) {
        await opts.jwks.refresh();
        jwk = findKey(kid);
      }
      if (jwk === undefined) return fail('AUTH_TOKEN_INVALID', 'token key id is not in the key set');

      let payload: JWTPayload;
      let expired = false;
      try {
        const key = await keyFor(jwk);
        try {
          payload = await check(token, key, opts.clock.wallNow());
        } catch (e) {
          const window = verifyOpts.acceptExpiredUpToMs ?? 0;
          const exp = e instanceof errors.JWTExpired ? e.payload.exp : undefined;
          if (typeof exp !== 'number' || window <= 0 || opts.clock.wallNow().getTime() - exp * 1000 > window) throw e;
          // Signature, issuer and audience are checked again at a moment the token was valid.
          payload = await check(token, key, new Date((exp - 1) * 1000));
          expired = true;
        }
      } catch (e) {
        if (e instanceof errors.JWTExpired) return fail('AUTH_TOKEN_EXPIRED', 'access token expired');
        return fail('AUTH_TOKEN_INVALID', 'access token failed verification');
      }

      if (payload['typ'] !== 'operator') return fail('AUTH_TOKEN_WRONG_TYPE', 'only operator tokens are accepted');
      const claims = AccessTokenClaimsSchema.safeParse(payload);
      if (!claims.success) return fail('AUTH_TOKEN_INVALID', 'access token claims are incomplete or malformed');
      if (claims.data.kid !== kid) return fail('AUTH_TOKEN_INVALID', 'claim kid differs from header kid');
      return ok({
        claims: claims.data,
        actor: { kind: 'operator', id: claims.data.sub, stepUpAt: claims.data.stepUpAt },
        expired,
      });
    },
  };
}
```

`v2/libs/auth-client/src/index.ts`:

```ts
// @jeeta/auth-client — the public API of docs/v2/contracts.md §3.7 (with this plan's Contract additions: the
// JwksKvReader parameter type and the optional JwksSource.refresh()).
export type { JwksSource, JwksKvEntry, JwksKvReader } from './jwks-source';
export { KvJwksSource, StaticJwksSource } from './jwks-source';
export type { VerifiedToken, TokenVerifier } from './verifier';
export { createTokenVerifier } from './verifier';
export { cookieValue, refreshTokenFromCookieHeader } from './cookies';
```

- [ ] **Step 4: Run them and see the ESM failure**

Run: `pnpm --filter @jeeta/auth-client test`
Expected: FAIL — `verifier.spec.ts` and `jwks-source.spec.ts` stop with `Must use import to load ES Module: …/node_modules/.pnpm/jose@6.2.12/node_modules/jose/dist/webapi/index.js` (Jest's CommonJS runtime cannot `require` an ES module without `--experimental-vm-modules`); `cookies.spec.ts` passes. Node itself has no such problem: `node -e "console.log(typeof require('jose').jwtVerify)"` run in `v2/libs/auth-client` prints `function`.

- [ ] **Step 5: Teach Jest to transpile jose, then see the tests pass**

In `v2/jest.base.cjs` replace

```js
  transform: { '^.+\\.ts$': ['@swc/jest', swcOptions] },
```

with

```js
  transform: {
    '^.+\\.ts$': ['@swc/jest', swcOptions],
    // jose 6 ships ESM only. Node 24 loads it with require(esm); Jest's CommonJS runtime cannot (it would need
    // --experimental-vm-modules), so @swc/jest compiles exactly that package to CommonJS.
    '/node_modules/\\.pnpm/jose@[^/]+/node_modules/jose/.+\\.js$': ['@swc/jest', swcOptions],
  },
  transformIgnorePatterns: ['/node_modules/(?!(\\.pnpm/jose@[^/]+/node_modules/)?jose/)'],
```

(The lookahead must accept both `/node_modules/` segments of the pnpm path — `node_modules/.pnpm/jose@…/node_modules/jose/…` — or the second one re-ignores the file.)

Run: `pnpm --filter @jeeta/auth-client test && pnpm test && pnpm build && pnpm typecheck && pnpm lint && pnpm arch && pnpm check:catalog`
Expected: `Test Suites: 3 passed, 3 total`, `Tests: 17 passed, 17 total`; every other package still green; the rest silent, `✔ no dependency violations found (…)`, `catalog check OK (…)`.

- [ ] **Step 6: Commit**

```bash
cd ..   # commits run from the repository root
git add v2/libs/auth-client v2/pnpm-workspace.yaml v2/pnpm-lock.yaml v2/jest.base.cjs v2/tsconfig.json v2/tsconfig.build.json
git commit -m "feat(v2-auth-client): EdDSA token verifier with every claim mandatory and a KV-plus-file JWKS source"
cd v2
```

### Task 10: `@jeeta/test-kit` core — Docker, PostgreSQL with one schema per suite, the NATS server helper

Spec §6.2 (`@jeeta/test-kit`: docker yardımcıları, süit başına yalıtılmış Postgres, sahte saat) and §13.1 ("Sözleşme ve duman hatları, altyapı eksikse CI'da başarısız olur, atlamaz"; "Her depo portunun tek bir sözleşme test takımı vardır"). This task builds the part of contracts §3.8 that needs no package of plan 01b (A4): the docker helpers lifted from v1's live-loop test, `startPostgres` + `createTestSchema` (database `test_<service>`, schema `t_<12 hex>`, D82 — the runtime `search_path` URL is proven here against a real PostgreSQL), the lower-level `startNatsServer` that plan 01b's `startNats` renders and provisions on, `describeRepositoryContract`, and the fake clock / id re-exports.

**Files:**
- Create: `v2/libs/test-kit/package.json`, `tsconfig.json`, `tsconfig.build.json`, `jest.config.cjs`, `jest.contract.config.cjs`
- Lift: lines 183–238 of `backend/test/e2e/email-live-loop.realdb.e2e-spec.ts` (`docker`, `dockerQuiet`, `haveImage`, `publishedPort`, `sleep`, `waitForPort`) → `v2/libs/test-kit/src/docker.ts` (then replace, Step 3a)
- Create: `v2/libs/test-kit/src/postgres.ts`, `src/nats.ts`, `src/contract-kits.ts`, `src/index.ts`
- Modify: `v2/tsconfig.json`, `v2/tsconfig.build.json`
- Test: `v2/libs/test-kit/src/contract-kits.spec.ts`, `src/postgres.spec.ts` (unit); `v2/libs/test-kit/test/postgres.contract.spec.ts`, `test/nats.contract.spec.ts` (Docker)

**Interfaces:**
- Consumes: `FakeClock`, `SequenceIdGenerator` (Task 2); `ServiceName` (Task 5); `pg` 8.23.1 (`Client`).
- Produces (from `@jeeta/test-kit`, contracts §3.8 with A4):
  - `TEST_IMAGES` (`postgres`, `nats` by digest), `TEST_LABEL = 'jeeta-v2-test=1'`, `RUN_LABEL`, `labelArgs(): string[]`, `ensureImage(image): Promise<void>`, `docker(args: string[], opts?: { timeoutMs?: number }): Promise<string>`, `haveImage(image): Promise<boolean>`, `publishedPort(container: string, containerPort: number): Promise<number>`, `waitForPort(host: string, port: number, timeoutMs: number, label: string): Promise<void>`, `requireDocker(): Promise<void>`, `removeTestContainers(): Promise<void>`
  - `interface PgContainer { adminUrl: string; host: string; port: number; stop(): Promise<void> }`, `startPostgres(): Promise<PgContainer>`, `interface TestSchema { schema: string; migrateUrl: string; runtimeUrl: string; drop(): Promise<void> }`, `createTestSchema(pg, opts: { service: ServiceName; serviceDir: string; migrate?: boolean }): Promise<TestSchema>` (`migrate` true → rejects until plan 01b; suites that start together on one container may call it concurrently — the first creates `test_<service>`, the others use it)
  - `interface NatsServerContainer { name: string; url: string; monitorUrl: string; reload(config?: string): Promise<void>; stop(): Promise<void> }`, `startNatsServer(opts: { config: string }): Promise<NatsServerContainer>`, `OPEN_TEST_NATS_CONFIG`
  - `describeRepositoryContract<P>(name, factories: { memory: () => Promise<P>; postgres?: () => Promise<{ subject: P; dispose(): Promise<void> }> }, cases: (subject: () => P) => void): void`
  - `FakeClock`, `SequenceIdGenerator` (re-exported from `@jeeta/kernel`)

- [ ] **Step 1: Create the package and write the failing tests**

`v2/libs/test-kit/package.json`:

```json
{
  "name": "@jeeta/test-kit",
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
    "test": "jest --config jest.config.cjs",
    "test:contract": "jest --config jest.contract.config.cjs --runInBand"
  },
  "dependencies": {
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*",
    "pg": "catalog:"
  },
  "devDependencies": {
    "@types/pg": "catalog:"
  }
}
```

`v2/libs/test-kit/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/test-kit.tsbuildinfo",
    "types": ["node", "jest"]
  },
  "include": ["src/**/*.ts", "test/**/*.ts"],
  "references": [{ "path": "../kernel/tsconfig.build.json" }, { "path": "../contracts/tsconfig.build.json" }]
}
```

`v2/libs/test-kit/tsconfig.build.json` (Jest globals are part of the kit's public code, so the build keeps `jest` types):

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "rootDir": "src",
    "outDir": "dist",
    "tsBuildInfoFile": "dist/.tsbuildinfo",
    "types": ["node", "jest"]
  },
  "include": ["src/**/*.ts"],
  "exclude": ["src/**/*.spec.ts"],
  "references": [{ "path": "../kernel/tsconfig.build.json" }, { "path": "../contracts/tsconfig.build.json" }]
}
```

`v2/libs/test-kit/jest.config.cjs`:

```js
/** Unit layer of the test kit: no Docker. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'test-kit:unit',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts'],
};
```

`v2/libs/test-kit/jest.contract.config.cjs`:

```js
/** Contract layer: real Docker, PostgreSQL and NATS. Fails (never skips) when they are missing (spec §13.1). */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'test-kit:contract',
  rootDir: __dirname,
  testMatch: ['<rootDir>/test/**/*.contract.spec.ts'],
  testTimeout: 180_000,
};
```

In `v2/tsconfig.json` add `{ "path": "libs/test-kit" }`; in `v2/tsconfig.build.json` add `{ "path": "libs/test-kit/tsconfig.build.json" }`.

`v2/libs/test-kit/src/contract-kits.spec.ts`:

```ts
import { describeRepositoryContract } from './contract-kits';

interface Counter {
  add(n: number): void;
  total(): number;
}
const memoryCounter = (): Counter => {
  let sum = 0;
  return { add: (n) => void (sum += n), total: () => sum };
};

const disposed: number[] = [];
let built = 0;
describeRepositoryContract<Counter>(
  'Counter',
  {
    memory: () => Promise.resolve(memoryCounter()),
    // stands in for a Postgres-backed subject: built per test, disposed after it
    postgres: () => {
      const n = ++built;
      return Promise.resolve({ subject: memoryCounter(), dispose: () => Promise.resolve(void disposed.push(n)) });
    },
  },
  (subject) => {
    it('starts at zero for every test (a fresh subject each time)', () => {
      expect(subject().total()).toBe(0);
      subject().add(2);
    });
    it('adds', () => {
      subject().add(3);
      expect(subject().total()).toBe(3);
    });
  },
);

describe('describeRepositoryContract bookkeeping', () => {
  it('ran every case under both names and disposed each postgres subject', () => {
    expect(built).toBe(2);
    expect(disposed).toEqual([1, 2]);
  });
});
```

`v2/libs/test-kit/src/postgres.spec.ts`:

```ts
import { schemaUrls } from './postgres';
import { TEST_IMAGES, labelArgs } from './docker';

describe('schemaUrls (D82)', () => {
  it('points the Prisma CLI at ?schema= and the runtime at search_path, on database test_<service>', () => {
    const u = schemaUrls('postgresql://postgres:pw@127.0.0.1:55432/postgres', 'test_mail', 't_0123456789ab');
    expect(u.migrateUrl).toBe('postgresql://postgres:pw@127.0.0.1:55432/test_mail?schema=t_0123456789ab');
    expect(u.runtimeUrl).toBe('postgresql://postgres:pw@127.0.0.1:55432/test_mail?options=-c%20search_path%3Dt_0123456789ab');
  });
});

describe('test containers', () => {
  it('images are pinned by digest and every container is labelled for clean-up', () => {
    expect(Object.values(TEST_IMAGES).every((i) => /@sha256:[0-9a-f]{64}$/.test(i))).toBe(true);
    expect(labelArgs()).toEqual(['--label', 'jeeta-v2-test=1', '--label', expect.stringMatching(/^jeeta-v2-test-run=\d+-[0-9a-f]{6}$/) as unknown as string]);
  });
});
```

`v2/libs/test-kit/test/postgres.contract.spec.ts`:

```ts
import { Client } from 'pg';
import { createTestSchema, removeTestContainers, requireDocker, startPostgres, type PgContainer } from '../src';

async function query<T>(url: string, sql: string, params: unknown[] = []): Promise<T[]> {
  const c = new Client({ connectionString: url });
  await c.connect();
  try {
    return (await c.query(sql, params)).rows as T[];
  } finally {
    await c.end();
  }
}

describe('Postgres: one schema per suite (spec §6.2, D82)', () => {
  let pg: PgContainer;
  beforeAll(async () => {
    await requireDocker();
    pg = await startPostgres();
  });
  afterAll(async () => {
    await pg?.stop();
    await removeTestContainers();
  });

  it('two suites get two schemas of test_<service>; unqualified names land in the suite\'s own schema', async () => {
    const a = await createTestSchema(pg, { service: 'mail', serviceDir: '.', migrate: false });
    const b = await createTestSchema(pg, { service: 'mail', serviceDir: '.', migrate: false });
    expect(a.schema).toMatch(/^t_[0-9a-f]{12}$/);
    expect(b.schema).not.toBe(a.schema);
    expect(a.migrateUrl).toContain(`/test_mail?schema=${a.schema}`);

    expect(await query<{ s: string }>(a.runtimeUrl, 'SELECT current_schema() AS s')).toEqual([{ s: a.schema }]);
    await query(a.runtimeUrl, 'CREATE TABLE greetings (id int PRIMARY KEY)');
    await query(a.runtimeUrl, 'INSERT INTO greetings VALUES (1)');
    const where = await query<{ table_schema: string }>(
      pg.adminUrl.replace(/\/postgres$/, '/test_mail'),
      "SELECT table_schema FROM information_schema.tables WHERE table_name = 'greetings'",
    );
    expect(where).toEqual([{ table_schema: a.schema }]);
    await expect(query(b.runtimeUrl, 'SELECT * FROM greetings')).rejects.toThrow(/does not exist/);

    await a.drop();
    await a.drop(); // idempotent
    expect(await query(pg.adminUrl.replace(/\/postgres$/, '/test_mail'), 'SELECT 1 FROM pg_namespace WHERE nspname = $1', [a.schema])).toEqual([]);
    await b.drop();
  });

  it('suites that start together share test_<service>: the first use creates the database once, nobody fails', async () => {
    const schemas = await Promise.all(
      Array.from({ length: 6 }, () => createTestSchema(pg, { service: 'conversation', serviceDir: '.', migrate: false })),
    );
    expect(new Set(schemas.map((s) => s.schema)).size).toBe(6);
    const dbs = await query<{ n: string }>(pg.adminUrl, "SELECT count(*)::text AS n FROM pg_database WHERE datname = 'test_conversation'");
    expect(dbs).toEqual([{ n: '1' }]);
    for (const s of schemas) await s.drop();
  });

  it('migrate (the default) is refused until plan 01b supplies migrateUp', async () => {
    await expect(createTestSchema(pg, { service: 'mail', serviceDir: '.' })).rejects.toThrow(/plan 01b/);
  });
});
```

`v2/libs/test-kit/test/nats.contract.spec.ts`:

```ts
import { OPEN_TEST_NATS_CONFIG, docker, removeTestContainers, requireDocker, startNatsServer, waitForPort, type NatsServerContainer } from '../src';

const varz = async (n: NatsServerContainer): Promise<Record<string, unknown>> =>
  (await (await fetch(`${n.monitorUrl}/varz`)).json()) as Record<string, unknown>;

describe('NATS test server (contracts §11 b.11, b.13)', () => {
  let nats: NatsServerContainer;
  beforeAll(async () => {
    await requireDocker();
    nats = await startNatsServer({ config: OPEN_TEST_NATS_CONFIG });
  });
  afterAll(async () => {
    await removeTestContainers();
  });

  it('serves clients and JetStream on random loopback ports with the given config', async () => {
    expect(nats.url).toMatch(/^nats:\/\/127\.0\.0\.1:\d+$/);
    await waitForPort('127.0.0.1', Number(nats.url.split(':').pop()), 5_000, 'nats');
    const v = await varz(nats);
    expect(v['server_name']).toBe('jeeta-v2-test');
    expect(v['jetstream']).toBeDefined();
  });

  it('reload() applies a changed config (HUP)', async () => {
    await nats.reload(OPEN_TEST_NATS_CONFIG.replace('http: 0.0.0.0:8222', 'http: 0.0.0.0:8222\nmax_payload: 2MB'));
    expect((await varz(nats))['max_payload']).toBe(2 * 1024 * 1024);
  });

  it('stop() removes the container', async () => {
    await nats.stop();
    expect(await docker(['ps', '-aq', '--filter', `name=^${nats.name}$`])).toBe('');
  });
});

describe('docker()', () => {
  it('rejects with the command and docker\'s own message when the daemon cannot be reached', async () => {
    await expect(docker(['--host', 'unix:///nonexistent/jeeta.sock', 'info'])).rejects.toThrow(/docker --host unix:\/\/\/nonexistent\/jeeta.sock info failed/);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm install && pnpm --filter @jeeta/test-kit test && pnpm --filter @jeeta/test-kit test:contract`
Expected: FAIL — `Cannot find module './contract-kits' from 'src/contract-kits.spec.ts'` (and `./postgres`); the contract suites `Cannot find module '../src' …`.

- [ ] **Step 3: Implement**

**3a — `docker.ts`.** From `v2/`, take the helper section of v1's live-loop test (the v1 file is not modified):

```bash
sed -n '183,238p' ../backend/test/e2e/email-live-loop.realdb.e2e-spec.ts > libs/test-kit/src/docker.ts
```

Then replace its content with the version below. Edits: every helper becomes asynchronous (`execFileSync` → `execFile`), so a suite never blocks the event loop; `docker(args, timeout)` → `docker(args, { timeoutMs })` rejecting with docker's own stderr; `publishedPort(container, containerPort: string)` → `containerPort: number`; `waitForPort(host, port, what, timeoutMs)` → `waitForPort(host, port, timeoutMs, label)` (contracts §3.8 order); `dockerQuiet` and the local `sleep` are dropped; new: `TEST_IMAGES` (pinned digests), the two labels, `labelArgs`, `ensureImage`, `requireDocker` (throws — the suite fails, never skips) and `removeTestContainers`. The `waitForPort` loop (2 s connect timeout, 300 ms pause, the last error in the message) and `publishedPort`'s parsing are v1's.

```ts
// Docker helpers (lifted from v1 `backend/test/e2e/email-live-loop.realdb.e2e-spec.ts` lines 183-238: docker,
// haveImage, publishedPort, waitForPort), made asynchronous. Every container a suite starts carries the label
// jeeta-v2-test=1 (for a manual clean-up) and jeeta-v2-test-run=<this process> (what removeTestContainers removes),
// and publishes its ports on a random 127.0.0.1 port. Infrastructure missing → the suite FAILS, never skips
// (spec §13.1).
import { execFile } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { connect } from 'node:net';

/** Images by digest (contracts §11 a). GreenMail's digest is pinned and added by the plan that builds the GreenMail rig. */
export const TEST_IMAGES = {
  postgres: 'postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea',
  nats: 'nats:2.15.0-alpine@sha256:ac8f88a6494bffc2c2a5289a0ca61cb28a9145c11ba5677cf24265d07f46d8d4',
} as const;

export const TEST_LABEL = 'jeeta-v2-test=1';
export const RUN_ID = `${process.pid}-${randomBytes(3).toString('hex')}`;
export const RUN_LABEL = `jeeta-v2-test-run=${RUN_ID}`;
/** `docker run` arguments every test container gets. */
export const labelArgs = (): string[] => ['--label', TEST_LABEL, '--label', RUN_LABEL];

export const randomName = (prefix: string): string => `${prefix}-${randomBytes(4).toString('hex')}`;

/** Runs the docker CLI; resolves with trimmed stdout, rejects with an Error naming the command and its stderr. */
export function docker(args: string[], opts: { timeoutMs?: number } = {}): Promise<string> {
  return new Promise((resolve, reject) => {
    execFile('docker', args, { encoding: 'utf8', timeout: opts.timeoutMs ?? 180_000, maxBuffer: 16 * 1024 * 1024 }, (error, stdout, stderr) => {
      if (error) {
        reject(new Error(`docker ${args.join(' ')} failed: ${stderr.trim() || error.message}`, { cause: error }));
        return;
      }
      resolve(stdout.trim());
    });
  });
}

export async function haveImage(image: string): Promise<boolean> {
  try {
    await docker(['image', 'inspect', image], { timeoutMs: 30_000 });
    return true;
  } catch {
    return false;
  }
}

/** Pulls the image unless it is already present. */
export async function ensureImage(image: string): Promise<void> {
  if (!(await haveImage(image))) await docker(['pull', image], { timeoutMs: 900_000 });
}

/** The host port Docker chose for a container port published as `127.0.0.1::<port>`. */
export async function publishedPort(container: string, containerPort: number): Promise<number> {
  const out = await docker(['port', container, `${containerPort}/tcp`], { timeoutMs: 30_000 });
  const line = out.split('\n').find((l) => l.includes('127.0.0.1')) ?? out.split('\n')[0] ?? '';
  const port = Number(line.trim().split(':').pop());
  if (!Number.isInteger(port) || port <= 0) {
    throw new Error(`could not read the published port for ${container}:${containerPort} (docker said "${out}")`);
  }
  return port;
}

const tryConnect = (host: string, port: number): Promise<string | null> =>
  new Promise((resolve) => {
    const socket = connect({ host, port });
    const done = (error: string | null): void => {
      socket.destroy();
      resolve(error);
    };
    socket.setTimeout(2_000);
    socket.once('connect', () => done(null));
    socket.once('timeout', () => done('timeout'));
    socket.once('error', (e: NodeJS.ErrnoException) => done(e.code ?? e.message));
  });

const pause = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

/** Waits until something accepts a TCP connection, or throws naming the address that never answered. */
export async function waitForPort(host: string, port: number, timeoutMs: number, label: string): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  let last = 'none';
  while (Date.now() < deadline) {
    const error = await tryConnect(host, port);
    if (error === null) return;
    last = error;
    await pause(300);
  }
  throw new Error(`${label} never accepted a connection on ${host}:${port} (last error: ${last})`);
}

/** Throws (the test fails) when the docker daemon is unreachable. */
export async function requireDocker(): Promise<void> {
  try {
    await docker(['info', '--format', '{{.ServerVersion}}'], { timeoutMs: 30_000 });
  } catch (e) {
    throw new Error(`Docker is required for this suite and is not reachable: ${(e as Error).message}`, { cause: e });
  }
}

/** docker rm -f of every container started through this module instance (label jeeta-v2-test-run=<RUN_ID>; under Jest
 *  each test file loads its own instance, so a file removes only its own containers). */
export async function removeTestContainers(): Promise<void> {
  const ids = (await docker(['ps', '-aq', '--filter', `label=${RUN_LABEL}`])).split('\n').filter(Boolean);
  if (ids.length > 0) await docker(['rm', '-f', '-v', ...ids]);
}
```

**3b — `postgres.ts`** (the container command is contracts §11 b.13; `schemaUrls` is internal):

```ts
// PostgreSQL for contract tests: one container per run, one database test_<service> per service, one schema per
// suite (spec §6.2 "süit başına şema", D82).
import { randomBytes } from 'node:crypto';
import { Client } from 'pg';
import type { ServiceName } from '@jeeta/contracts';
import { TEST_IMAGES, docker, ensureImage, labelArgs, publishedPort, randomName, waitForPort } from './docker';

export interface PgContainer {
  adminUrl: string;
  host: string;
  port: number;
  stop(): Promise<void>;
}

const pause = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

/** SQLSTATEs of a CREATE DATABASE that lost the race against another suite's CREATE DATABASE. */
const DATABASE_EXISTS_CODES: ReadonlySet<string> = new Set(['42P04', '23505']);

/** TEST_IMAGES.postgres on a random loopback port, health-checked (contracts §11 b.13). */
export async function startPostgres(): Promise<PgContainer> {
  await ensureImage(TEST_IMAGES.postgres);
  const name = randomName('jeeta-v2-test-pg');
  const password = randomBytes(12).toString('hex');
  await docker([
    'run', '-d', '--name', name, ...labelArgs(),
    '-e', `POSTGRES_PASSWORD=${password}`, '-p', '127.0.0.1::5432',
    '--health-cmd', 'pg_isready -U postgres -d postgres', '--health-interval', '1s', '--health-timeout', '2s', '--health-retries', '60',
    TEST_IMAGES.postgres,
  ]);
  const port = await publishedPort(name, 5432);
  const deadline = Date.now() + 90_000;
  for (;;) {
    const status = await docker(['inspect', '-f', '{{.State.Health.Status}}', name]);
    if (status === 'healthy') break;
    if (Date.now() > deadline) throw new Error(`postgres container ${name} never became healthy (last status: ${status})`);
    await pause(500);
  }
  await waitForPort('127.0.0.1', port, 30_000, 'the test PostgreSQL');
  return {
    adminUrl: `postgresql://postgres:${password}@127.0.0.1:${port}/postgres`,
    host: '127.0.0.1',
    port,
    stop: async () => {
      await docker(['rm', '-f', '-v', name]);
    },
  };
}

export interface TestSchema {
  /** "t_<12 hex>" */
  schema: string;
  /** For the Prisma CLI (migrate deploy): <admin URL with database test_<service>>?schema=<schema>. */
  migrateUrl: string;
  /** For the service's createPrismaClient and pg: the same URL with ?options=-c%20search_path%3D<schema>, so unqualified table
   *  names resolve to the suite's schema. */
  runtimeUrl: string;
  /** DROP SCHEMA IF EXISTS "<schema>" CASCADE */
  drop(): Promise<void>;
}

/** The two URLs of one schema in one database, from the container's admin URL. */
export function schemaUrls(adminUrl: string, database: string, schema: string): { migrateUrl: string; runtimeUrl: string } {
  const base = new URL(adminUrl);
  base.pathname = `/${database}`;
  base.search = '';
  const migrate = new URL(base.toString());
  migrate.searchParams.set('schema', schema);
  const runtime = new URL(base.toString());
  runtime.search = `?options=${encodeURIComponent(`-c search_path=${schema}`)}`;
  return { migrateUrl: migrate.toString(), runtimeUrl: runtime.toString() };
}

async function withClient<T>(url: string, fn: (c: Client) => Promise<T>): Promise<T> {
  const client = new Client({ connectionString: url });
  await client.connect();
  try {
    return await fn(client);
  } finally {
    await client.end();
  }
}

/** Creates database test_<service> once (admin), then a fresh schema t_<12 hex>. With migrate (default true) the
 *  service's migrations run into it: that step is migrateUp of @jeeta/persistence-pg, which plan 01b adds; until then
 *  only `migrate: false` is accepted. */
export async function createTestSchema(
  pg: PgContainer,
  opts: { service: ServiceName; serviceDir: string; migrate?: boolean },
): Promise<TestSchema> {
  if (opts.migrate !== false) {
    throw new Error('createTestSchema: migrate needs migrateUp from @jeeta/persistence-pg (plan 01b); pass { migrate: false }');
  }
  const database = `test_${opts.service}`;
  const schema = `t_${randomBytes(6).toString('hex')}`;
  await withClient(pg.adminUrl, async (c) => {
    const exists = await c.query('SELECT 1 FROM pg_database WHERE datname = $1', [database]);
    if (exists.rowCount !== 0) return;
    try {
      await c.query(`CREATE DATABASE "${database}"`);
    } catch (e) {
      // A second suite created it between our SELECT and our CREATE: 42P04 duplicate_database, or 23505 when both
      // CREATEs race on the catalog's unique index. Either way the database now exists, which is all we need.
      if (!DATABASE_EXISTS_CODES.has((e as { code?: string }).code ?? '')) throw e;
    }
  });
  const { migrateUrl, runtimeUrl } = schemaUrls(pg.adminUrl, database, schema);
  await withClient(runtimeUrl, (c) => c.query(`CREATE SCHEMA "${schema}"`));
  return {
    schema,
    migrateUrl,
    runtimeUrl,
    drop: async () => {
      await withClient(runtimeUrl, (c) => c.query(`DROP SCHEMA IF EXISTS "${schema}" CASCADE`));
    },
  };
}
```

**3c — `nats.ts`** (the `docker run` and `/healthz?js-enabled-only=true` check are contracts §11 b.13; a HUP reloads the config, §11 e.29):

```ts
// A NATS JetStream server for contract tests, with a caller-supplied nats.conf (contracts §11 b.11, b.13).
// startNats() of contracts §3.8 (rendered nkey config + provisioned topology) is built on this by plan 01b, which
// owns renderNatsConfig and provisionNats (@jeeta/bus-nats: the only package that imports @nats-io/*).
import { chmodSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { TEST_IMAGES, docker, ensureImage, labelArgs, publishedPort, randomName, waitForPort } from './docker';

export interface NatsServerContainer {
  name: string;
  /** nats://127.0.0.1:<random> */
  url: string;
  /** http://127.0.0.1:<random> (the monitoring endpoint, port 8222 in the container) */
  monitorUrl: string;
  /** Rewrites the mounted config file and sends HUP (contracts §11 e.29: docker kill -s HUP reloads it). */
  reload(config?: string): Promise<void>;
  stop(): Promise<void>;
}

const pause = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

async function waitHealthy(monitorUrl: string, timeoutMs: number): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  let last = 'no answer';
  while (Date.now() < deadline) {
    try {
      const res = await fetch(`${monitorUrl}/healthz?js-enabled-only=true`);
      const body = await res.text();
      if (res.ok && body.includes('"ok"')) return;
      last = `${res.status} ${body}`;
    } catch (e) {
      last = (e as Error).message;
    }
    await pause(300);
  }
  throw new Error(`the test NATS server never became healthy at ${monitorUrl} (last: ${last})`);
}

/** Runs TEST_IMAGES.nats with `config` mounted read-only at /etc/nats/jeeta.conf. The config must listen on
 *  0.0.0.0:4222 and serve http on 0.0.0.0:8222. */
export async function startNatsServer(opts: { config: string }): Promise<NatsServerContainer> {
  await ensureImage(TEST_IMAGES.nats);
  const dir = mkdtempSync(join(tmpdir(), 'jeeta-v2-nats-'));
  const file = join(dir, 'jeeta.conf');
  const writeConfig = (text: string): void => {
    writeFileSync(file, text);
    chmodSync(file, 0o644);   // read by the server process inside the container
  };
  writeConfig(opts.config);
  const name = randomName('jeeta-v2-test-nats');
  await docker([
    'run', '-d', '--name', name, ...labelArgs(), '-p', '127.0.0.1::4222', '-p', '127.0.0.1::8222',
    '-v', `${file}:/etc/nats/jeeta.conf:ro`, TEST_IMAGES.nats, '--config', '/etc/nats/jeeta.conf',
  ]);
  const clientPort = await publishedPort(name, 4222);
  const monitorPort = await publishedPort(name, 8222);
  const monitorUrl = `http://127.0.0.1:${monitorPort}`;
  await waitForPort('127.0.0.1', clientPort, 60_000, 'the test NATS server');
  await waitHealthy(monitorUrl, 60_000);
  return {
    name,
    url: `nats://127.0.0.1:${clientPort}`,
    monitorUrl,
    reload: async (config?: string) => {
      if (config !== undefined) writeConfig(config);
      await docker(['kill', '-s', 'HUP', name]);
      await waitHealthy(monitorUrl, 30_000);
    },
    stop: async () => {
      await docker(['rm', '-f', '-v', name]);
    },
  };
}

/** The smallest config startNatsServer accepts: no authorization, JetStream on (contract tests of the kit itself). */
export const OPEN_TEST_NATS_CONFIG = [
  'server_name: jeeta-v2-test',
  'listen: 0.0.0.0:4222',
  'http: 0.0.0.0:8222',
  'jetstream { store_dir: /data, max_memory_store: 64MB, max_file_store: 256MB }',
  '',
].join('\n');
```

**3d — `contract-kits.ts`**:

```ts
// Spec §13.1: every repository port has ONE contract suite, run against the in-memory fake and the Postgres adapter.

/** Registers `describe(name + ' [memory]')` and, when given, `describe(name + ' [postgres]')`; `cases` receives a
 *  getter for the subject built fresh before each test (and disposed after it, for Postgres). */
export function describeRepositoryContract<P>(
  name: string,
  factories: { memory: () => Promise<P>; postgres?: () => Promise<{ subject: P; dispose(): Promise<void> }> },
  cases: (subject: () => P) => void,
): void {
  describe(`${name} [memory]`, () => {
    let current: P | undefined;
    beforeEach(async () => {
      current = await factories.memory();
    });
    cases(() => {
      if (current === undefined) throw new Error(`${name} [memory]: subject used outside a test`);
      return current;
    });
  });
  const postgres = factories.postgres;
  if (postgres === undefined) return;
  describe(`${name} [postgres]`, () => {
    let current: { subject: P; dispose(): Promise<void> } | undefined;
    beforeEach(async () => {
      current = await postgres();
    });
    afterEach(async () => {
      await current?.dispose();
      current = undefined;
    });
    cases(() => {
      if (current === undefined) throw new Error(`${name} [postgres]: subject used outside a test`);
      return current.subject;
    });
  });
}
```

**3e — `index.ts`**:

```ts
// @jeeta/test-kit — the core of docs/v2/contracts.md §3.8 built by plan 01a (docker, Postgres schema per suite, the
// NATS server helper, fake clock / ids, describeRepositoryContract). Plans 01b and 01c add the rest of §3.8.
export { TEST_IMAGES, TEST_LABEL, RUN_LABEL, labelArgs, ensureImage, docker, haveImage, publishedPort, waitForPort, requireDocker, removeTestContainers } from './docker';
export type { PgContainer, TestSchema } from './postgres';
export { startPostgres, createTestSchema } from './postgres';
export type { NatsServerContainer } from './nats';
export { startNatsServer, OPEN_TEST_NATS_CONFIG } from './nats';
export { describeRepositoryContract } from './contract-kits';
export { FakeClock, SequenceIdGenerator } from '@jeeta/kernel';
```

- [ ] **Step 4: Run them and see them pass**

Docker must be running (the contract suites fail without it — that is the rule):

```bash
pnpm --filter @jeeta/test-kit test
pnpm --filter @jeeta/test-kit test:contract
docker ps -a --filter label=jeeta-v2-test=1 --format '{{.Names}}'
pnpm build && pnpm typecheck && pnpm lint && pnpm arch
```

Expected: unit `Tests: 7 passed, 7 total`; contract `Test Suites: 2 passed, 2 total`, `Tests: 7 passed, 7 total` (about 6 s with the images present; the first run pulls `postgres:16.15-alpine` and `nats:2.15.0-alpine` by digest); the `docker ps` line prints nothing (every container was removed); the gates are silent or `✔ no dependency violations found (…)`. Negative check of the "fail, never skip" rule: `DOCKER_HOST=unix:///nonexistent.sock pnpm --filter @jeeta/test-kit test:contract` FAILS with `Docker is required for this suite and is not reachable: …` (it must not report skipped tests). The concurrency case is a real failure mode, not a formality: without the `DATABASE_EXISTS_CODES` branch it fails on every run with `duplicate key value violates unique constraint "pg_database_datname_index"`.

- [ ] **Step 5: Commit**

```bash
cd ..   # commits run from the repository root
git add v2/libs/test-kit v2/tsconfig.json v2/tsconfig.build.json v2/pnpm-lock.yaml
git commit -m "feat(v2-test-kit): docker helpers, a Postgres schema per suite, the NATS server helper and the repository contract kit"
cd v2
```

### Task 11: The two architecture rules that apply to libraries

Spec §13.2 rules 1–4 as they apply to `v2/libs/*` (contracts §3 dependency graph, §3.9 row `libs/*`): **(1) allowed imports** — each library imports only the libraries the graph allows, no library imports a service or (outside tests) `@jeeta/test-kit`, and the libraries this plan builds import only their listed third-party packages and Node built-ins (`kernel`: nothing; `contracts`: `zod` and the kernel, the Node-only `probe-marker` entry additionally `node:crypto`; `crypto`: `node:crypto`; `auth-client`: `jose`, `node:fs/promises`, `node:path`; `test-kit`: `pg` and `node:child_process`, `node:crypto`, `node:fs`, `node:net`, `node:os`, `node:path`), and no library imports v1 (the proven rule `no-v1-or-outside-v2`, spec §13.2 rule 4, already covers `libs/`; a planted import proves it); **(2) no clock, environment or timer in the pure packages** (`kernel`, `contracts`, `bus`, `persistence`), neither bare nor through `globalThis.<name>`, which also stay browser-safe (no `Buffer`), with `libs/kernel/src/system.ts` the single exempt file and `libs/contracts/src/probe-marker.ts` (the Node-only entry) allowed `Buffer` only. Plan 01c owns the thirteen service-level detectors of §13.2; this task adds the library rules to the two proven tools and proves each with planted violations.

**Files:**
- Modify: `v2/.dependency-cruiser.cjs` (rules `lib-graph-<lib>`, `lib-external-<lib>`, `contracts-probe-marker-node-only`, `lib-no-service`, `lib-no-test-kit`)
- Modify: `v2/eslint.config.mjs` (block `lib-pure-no-clock-env-timers`)
- Test (planted, deleted again in Step 4): `v2/libs/kernel/src/zz-violation.ts`, `v2/libs/crypto/src/zz-violation.ts`, `v2/libs/contracts/src/zz-violation.ts`, `v2/libs/test-kit/src/zz-violation.ts`, and one line appended to the generated `v2/libs/contracts/src/probe-marker.ts` (regenerated in Step 4); the kernel plant imports v1's `backend/src/common/retry.util.ts`, which is read, never changed

**Interfaces:**
- Consumes: the packages of Tasks 1–10.
- Produces: `LIB_DEPS` and `LIB_EXTERNAL` tables in `v2/.dependency-cruiser.cjs` — plan 01b adds the `LIB_EXTERNAL` rows of `bus`, `bus-nats`, `persistence`, `persistence-pg`, `platform` and extends `test-kit`'s when it builds them; the ESLint block already covers `libs/bus/src/**` and `libs/persistence/src/**`, so plan 01b's in-memory fakes must take time from `Clock` and timers from `Scheduler`.

- [ ] **Step 1: Plant the violations (the failing test)**

`v2/libs/kernel/src/zz-violation.ts`:

```ts
// Deliberate violations (Task 11 negative control): removed again in Step 4.
import { readFileSync } from 'node:fs';
import { withRetry } from '../../../../backend/src/common/retry.util';
import { DEFAULT_TENANT_ID } from '../../contracts/src/tenant';
export const v = [readFileSync, withRetry, DEFAULT_TENANT_ID, Date.now(), new Date(), setTimeout, performance.now(), globalThis.setTimeout];
```

`v2/libs/crypto/src/zz-violation.ts`:

```ts
// Deliberate violations (Task 11 negative control): removed again in Step 4.
import { readFileSync } from 'node:fs';
import { labelArgs } from '../../test-kit/src/docker';
export const v = [readFileSync, labelArgs];
```

`v2/libs/contracts/src/zz-violation.ts` (inside the generated directory on purpose; it never reaches a commit):

```ts
// Deliberate violations (Task 11 negative control): removed again in Step 4.
import { createHash } from 'node:crypto';
export const v = [createHash, Buffer.from('x'), process.env['X']];
```

`v2/libs/test-kit/src/zz-violation.ts`:

```ts
// Deliberate violations (Task 11 negative control): removed again in Step 4.
import { createServer } from 'node:http';
export const v = [createServer];
```

and append a wall-clock read to the Node-only entry (from `v2/`; Step 4 regenerates the file from the document):

```bash
printf 'export const zzStamp = Date.now();\n' >> libs/contracts/src/probe-marker.ts
```

- [ ] **Step 2: Run the gates and see the violations go unnoticed**

Run: `pnpm arch; pnpm lint`
Expected: the library rules do not exist yet. `pnpm arch` reports exactly one violation, from the proven rule that already holds for every directory — `error no-v1-or-outside-v2: libs/kernel/src/zz-violation.ts → ../backend/src/common/retry.util.ts` and `x 1 dependency violations (1 errors, 0 warnings)` — and `pnpm lint` prints nothing: every other plant goes unnoticed, the failure this task fixes.

- [ ] **Step 3: Implement**

In `v2/.dependency-cruiser.cjs`, insert the following block directly above the line `/** @type {import('dependency-cruiser').IConfiguration} */` (dependency-cruiser refuses regular expressions with nested quantifiers — "unsafe regular expression" — hence the flat `npm()` pattern):

```js
// ── libraries (spec §6.2; docs/v2/contracts.md §3 dependency graph and §3.9 row `libs/*`) ──────────────────────
/** A third-party package as dependency-cruiser resolves it under pnpm: its real path in the virtual store. */
const npm = (name) => `^node_modules/[.]pnpm/${name}@[^/]+/node_modules/${name}/`;
/** Which libraries each library may import (the arrows of contracts §3); nothing else in libs/. */
const LIB_DEPS = {
  kernel: [],
  contracts: ['kernel'],
  bus: ['kernel', 'contracts'],
  persistence: ['kernel', 'contracts'],
  'bus-nats': ['kernel', 'contracts', 'bus', 'persistence'],
  'persistence-pg': ['kernel', 'contracts', 'persistence'],
  platform: ['kernel', 'contracts'],
  crypto: [],
  'auth-client': ['kernel', 'contracts'],
  'test-kit': ['kernel', 'contracts', 'bus', 'bus-nats', 'persistence', 'persistence-pg', 'platform', 'crypto', 'auth-client'],
};
/** Third-party packages and Node built-ins (resolved without "node:") each library may import. A library without a
 *  row here is held only by LIB_DEPS until the plan that builds it adds its row. */
const LIB_EXTERNAL = {
  kernel: [],
  contracts: [npm('zod')],
  crypto: ['^crypto$'],
  'auth-client': [npm('jose'), '^fs/promises$', '^path$'],
  // plan 01b extends this row (zod), plan 01c adds nodemailer and imapflow (contracts §3 graph, §3.9 single import sites)
  'test-kit': [npm('pg'), '^(child_process|crypto|fs|net|os|path)$'],
};
const libRules = [
  ...Object.entries(LIB_DEPS).map(([lib, deps]) => ({
    name: `lib-graph-${lib}`,
    comment: `libs/${lib} may import ${deps.length ? deps.map((d) => '@jeeta/' + d).join(', ') : 'no other library'} (contracts §3)`,
    severity: 'error',
    from: { path: `^libs/${lib}/src/`, pathNot: '\\.spec\\.ts$' },
    to: { path: '^libs/', pathNot: [`^libs/${lib}/src/`, ...deps.map((d) => `^libs/${d}/src/`)] },
  })),
  ...Object.entries(LIB_EXTERNAL).map(([lib, allowed]) => ({
    name: `lib-external-${lib}`,
    comment: `libs/${lib} imports no third-party package or Node built-in beyond its LIB_EXTERNAL row`,
    severity: 'error',
    from: { path: `^libs/${lib}/src/`, pathNot: ['\\.spec\\.ts$', '^libs/contracts/src/probe-marker\\.ts$'] },
    to: { pathNot: ['^libs/', ...allowed] },
  })),
  {
    name: 'contracts-probe-marker-node-only',
    comment: 'the Node-only entry @jeeta/contracts/probe-marker adds node:crypto and nothing else (contracts §3.2)',
    severity: 'error',
    from: { path: '^libs/contracts/src/probe-marker\\.ts$' },
    to: { pathNot: ['^libs/(contracts|kernel)/src/', '^crypto$'] },
  },
  {
    name: 'lib-no-service',
    comment: 'no library imports a service (contracts §3)',
    severity: 'error',
    from: { path: '^libs/' },
    to: { path: '^services/' },
  },
  {
    name: 'lib-no-test-kit',
    comment: 'only test files import @jeeta/test-kit (contracts §3.9)',
    severity: 'error',
    from: { path: '^libs/(?!test-kit/)[^/]+/src/', pathNot: '\\.spec\\.ts$' },
    to: { path: '^libs/test-kit/' },
  },
];
```

and make `libRules` the first entries of `forbidden`:

Before:

```js
module.exports = {
  forbidden: [
    {
      name: 'domain-pure',
```

After:

```js
module.exports = {
  forbidden: [
    ...libRules,
    {
      name: 'domain-pure',
```

In `v2/eslint.config.mjs`, append these two config objects as the last arguments of `defineConfig(…)` (after the proven domain/application object, before the closing `);`). In a flat config a later object's options for a rule replace the earlier ones for the files it matches, so the second object gives the Node-only entry the same lists without `Buffer`:

```js
  {
    // Spec §6.1 / §13.2 rule 2 applied to the pure libraries (detector lib-pure-no-clock-env-timers): kernel,
    // contracts, bus and persistence are imported by domain and application code, so they read no wall clock,
    // no environment and no timer, and stay browser-safe (no Buffer). The only file that touches the real clock and
    // real timers is libs/kernel/src/system.ts (SystemClock, RealScheduler). `globalThis.<name>` is refused too, or
    // `globalThis.setTimeout(…)` would walk around the globals rule.
    files: ['libs/kernel/src/**/*.ts', 'libs/contracts/src/**/*.ts', 'libs/bus/src/**/*.ts', 'libs/persistence/src/**/*.ts'],
    ignores: ['**/*.spec.ts', 'libs/kernel/src/system.ts'],
    rules: {
      'no-restricted-globals': [
        'error',
        { name: 'process', message: 'a pure library reads no environment' },
        { name: 'setTimeout', message: 'use the Scheduler or Sleeper port' },
        { name: 'setInterval', message: 'use the Scheduler port' },
        { name: 'performance', message: 'use the Clock port' },
        { name: 'Buffer', message: 'pure libraries are browser-safe: use Uint8Array' },
      ],
      'no-restricted-properties': [
        'error',
        { object: 'globalThis', property: 'process', message: 'a pure library reads no environment' },
        { object: 'globalThis', property: 'setTimeout', message: 'use the Scheduler or Sleeper port' },
        { object: 'globalThis', property: 'setInterval', message: 'use the Scheduler port' },
        { object: 'globalThis', property: 'performance', message: 'use the Clock port' },
        { object: 'globalThis', property: 'Date', message: 'use the Clock port' },
        { object: 'globalThis', property: 'Buffer', message: 'pure libraries are browser-safe: use Uint8Array' },
      ],
      'no-restricted-syntax': [
        'error',
        { selector: "NewExpression[callee.name='Date'][arguments.length=0]", message: 'use the Clock port' },
        { selector: "CallExpression[callee.object.name='Date'][callee.property.name='now']", message: 'use the Clock port' },
      ],
    },
  },
  {
    // The Node-only entry @jeeta/contracts/probe-marker (contracts §3.2) may use Buffer — node:crypto's
    // timingSafeEqual takes Buffers — and nothing else of the list above: no clock, no environment, no timer.
    files: ['libs/contracts/src/probe-marker.ts'],
    rules: {
      'no-restricted-globals': [
        'error',
        { name: 'process', message: 'a pure library reads no environment' },
        { name: 'setTimeout', message: 'use the Scheduler or Sleeper port' },
        { name: 'setInterval', message: 'use the Scheduler port' },
        { name: 'performance', message: 'use the Clock port' },
      ],
      'no-restricted-properties': [
        'error',
        { object: 'globalThis', property: 'process', message: 'a pure library reads no environment' },
        { object: 'globalThis', property: 'setTimeout', message: 'use the Scheduler or Sleeper port' },
        { object: 'globalThis', property: 'setInterval', message: 'use the Scheduler port' },
        { object: 'globalThis', property: 'performance', message: 'use the Clock port' },
        { object: 'globalThis', property: 'Date', message: 'use the Clock port' },
      ],
    },
  },
```

- [ ] **Step 4: Run the gates, see every planted violation reported, then remove the plants**

Run: `pnpm arch; pnpm lint`
Expected: `pnpm arch` exits non-zero with exactly these nine errors (order may differ) and `x 9 dependency violations (9 errors, 0 warnings)`:

```text
  error no-v1-or-outside-v2: libs/kernel/src/zz-violation.ts → ../backend/src/common/retry.util.ts
  error lib-no-test-kit: libs/crypto/src/zz-violation.ts → libs/test-kit/src/docker.ts
  error lib-graph-kernel: libs/kernel/src/zz-violation.ts → libs/contracts/src/tenant.ts
  error lib-graph-crypto: libs/crypto/src/zz-violation.ts → libs/test-kit/src/docker.ts
  error lib-external-test-kit: libs/test-kit/src/zz-violation.ts → http
  error lib-external-kernel: libs/kernel/src/zz-violation.ts → fs
  error lib-external-kernel: libs/kernel/src/zz-violation.ts → ../backend/src/common/retry.util.ts
  error lib-external-crypto: libs/crypto/src/zz-violation.ts → fs
  error lib-external-contracts: libs/contracts/src/zz-violation.ts → crypto
```

and `pnpm lint` exits non-zero with `✖ 8 problems (8 errors, 0 warnings)`: in `libs/contracts/src/probe-marker.ts` `use the Clock port` (the appended `Date.now()`; its `Buffer` uses are not reported); in `libs/contracts/src/zz-violation.ts` `Unexpected use of 'Buffer'. pure libraries are browser-safe: use Uint8Array` and `Unexpected use of 'process'. a pure library reads no environment`; in `libs/kernel/src/zz-violation.ts` twice `use the Clock port` (`Date.now()`, `new Date()`), `Unexpected use of 'setTimeout'. use the Scheduler or Sleeper port`, `Unexpected use of 'performance'. use the Clock port` and `'globalThis.setTimeout' is restricted from being used. use the Scheduler or Sleeper port`. (`libs/kernel/src/system.ts`, which uses `new Date()`, `performance` and `globalThis.setTimeout`, is not reported.)

Remove the plants, regenerate the Node-only entry from the document and re-run every gate:

```bash
rm libs/kernel/src/zz-violation.ts libs/crypto/src/zz-violation.ts libs/contracts/src/zz-violation.ts libs/test-kit/src/zz-violation.ts
pnpm contracts:check || true   # shows the plant: CHANGED  probe-marker.ts (first difference at line …)
pnpm contracts:extract
pnpm arch && pnpm lint && pnpm contracts:check && pnpm typecheck
```

Expected: the first `contracts:check` prints `CHANGED  probe-marker.ts (first difference at line …)` (the appended line); then `contracts extracted: 45 files into …`, `✔ no dependency violations found (…)`, lint silent, `contracts in sync with docs/v2/contracts.md (45 files)`, typecheck silent.

- [ ] **Step 5: Commit**

```bash
cd ..   # commits run from the repository root
git status --short v2/libs   # must list no zz-violation.ts file and no change to libs/contracts/src
git add v2/.dependency-cruiser.cjs v2/eslint.config.mjs
git commit -m "feat(v2-arch): library dependency graph and no clock, env or timer in the pure libraries"
cd v2
```

### Task 12: Verification — every gate from a clean checkout

The plan's goal end to end: a fresh checkout of the branch installs from the committed lock file, the contracts package equals its document, every library builds, type-checks (tests included), lints, passes the architecture rules, and its unit and contract tests pass; v1 is untouched.

**Files:** none created; this task only runs commands.

**Interfaces:**
- Consumes: everything of Tasks 1–11.
- Produces: the evidence below, pasted into the pull-request description.

- [ ] **Step 1: Run every gate in a clean worktree**

From the repository root (Docker running; Node 24.21.0 and corepack's pnpm on `PATH` as in Task 1 Step 0):

```bash
REPO="$(git rev-parse --show-toplevel)"
# --detach: the branch is checked out in the main worktree, and git refuses a second worktree on the same branch
# ("fatal: '…' is already used by worktree at …"); the detached checkout has exactly the branch's committed tree.
git worktree add --detach /tmp/jeeta-v2-01a-verify feat/v2-01a-foundation-workspace-libs
cd /tmp/jeeta-v2-01a-verify/v2
pnpm install --frozen-lockfile
grep -c minimumReleaseAgeExclude pnpm-workspace.yaml || true
pnpm check:catalog
pnpm contracts:check
pnpm build
pnpm typecheck
pnpm lint
pnpm arch
pnpm test
pnpm test:contract
```

Expected, in order: `Lockfile is up to date` and `Done in …`; `0` (no pin of this plan — `jose`, `vite` included — was let in through pnpm's release-age exclusion, contracts §11 e.5); `catalog check OK (…)`; `contracts in sync with docs/v2/contracts.md (45 files)`; `tsc -b tsconfig.build.json` and `tsc -b` silent; `eslint .` silent; `✔ no dependency violations found (…)`; `pnpm test` runs seven packages, each green:

| Package | Suites | Tests |
|---|---|---|
| `@jeeta/kernel` | 9 | 33 |
| `@jeeta/contracts-extract` | 2 | 9 |
| `@jeeta/contracts` | 10 | 88 |
| `@jeeta/crypto` | 3 | 19 |
| `@jeeta/auth-client` | 3 | 17 |
| `@jeeta/test-kit` (unit) | 2 | 7 |
| `@jeeta/browser-smoke` | 1 | 2 |

and `pnpm test:contract` runs `@jeeta/test-kit` with `Test Suites: 2 passed, 2 total`, `Tests: 7 passed, 7 total`. (If a later version of `docs/v2/contracts.md` is in the checkout, the `@jeeta/contracts` count can differ; every test must still pass.)

- [ ] **Step 2: Check what changed outside `v2/` and the commit messages**

```bash
cd "$REPO"   # set in Step 1 (same shell)
git diff --stat main...feat/v2-01a-foundation-workspace-libs -- . ':!v2'
git log main..feat/v2-01a-foundation-workspace-libs --format=%B | grep -ciE 'co-authored-by|claude|anthropic|generated with' || true
docker ps -a --filter label=jeeta-v2-test=1 --format '{{.Names}}'
git worktree remove /tmp/jeeta-v2-01a-verify
```

Expected: the diff lists at most `docs/v2/contracts.md` — the whole document when `main` does not track it yet (the state of 2026-10-02, Task 5 Step 3a), otherwise the one line of A1, or nothing when `main` already carries A1 — and nothing under `backend/`, `frontend/`, `desktop/`, `.github/` or `docker-compose*.yml` (spec B8); the `grep` prints `0`; `docker ps` prints nothing.

No step of this plan needs real credentials, the target machine or the phone; there is no owner-only check.

**What this plan deliberately does not do:**

- `@jeeta/bus`, `@jeeta/bus-nats`, `@jeeta/persistence`, `@jeeta/persistence-pg`, `@jeeta/platform`, Compose, NATS permissions, migrations and the `hello` template — plan **01b**. This plan has no database table, migration or seed, so it ships no up/down pair.
- `startNats()` (rendered nkey config + provisioned topology), test-kit's re-exports of `InMemoryBus`, `BusCommandClient` and the persistence fakes, and `createTestSchema`'s `migrate` step — plan **01b**, on top of `startNatsServer` and `createTestSchema` of Task 10.
- The GreenMail rig and `TEST_IMAGES.greenmail`, the scripted LLM and device doubles, `describeChannelGatewayContract`, the architecture helpers (`walkFiles`, `importsOf`, `assertSingleImportSite`, `assertNoPattern`, …), the thirteen detectors of spec §13.2, the fixture scanner and sanitiser, the env-parity check and `.github/workflows/v2-ci.yml` — plan **01c**.
- A planted violation of `lib-no-service`: no `services/` directory exists before plan 01b, so the rule is written here and proven by plan 01b's first service (the template) with a planted library → service import.
- Heartbeats, health endpoints and metrics: libraries have no supervision surface of their own; `HeartbeatPublisher`, `HealthRegistry` and the watchdog are plan 01b's, each service's heartbeat is its own plan's.
- Merging Contract additions A2–A10 into `docs/v2/contracts.md` and resolving the recorded spec/contract disagreements — the document's owner (A1 is applied here because the generated package does not lint without it).
- Any service.

