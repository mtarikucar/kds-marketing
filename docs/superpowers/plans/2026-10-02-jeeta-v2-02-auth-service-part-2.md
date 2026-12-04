# Jeeta v2 Auth Service (02) Implementation Plan

> **Part 2 of 2** — Tasks 19–22. Every part repeats the plan header; execute the parts in order (part 1 first). The other parts are `2026-10-02-jeeta-v2-02-auth-service.md` and `2026-10-02-jeeta-v2-02-auth-service-part-N.md` in this directory.


> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build `v2/services/auth` — the hexagonal operator identity service: e-mail + password then mandatory TOTP through an opaque single-use challenge, EdDSA access tokens with every claim (`stepUpAt` included), rotating refresh tokens with family reuse detection and the 10-second tolerance rule, sessions, step-up, signing-key rotation with JWKS publication to `v2-auth-jwks`, lockout, the reversible first-operator seed, the Meta risk-acceptance record mirrored to `v2-control.metaRiskAccepted`, the `revoked-sessions` query, the audit log and a 1-second heartbeat — proven end to end against real PostgreSQL 16 and NATS JetStream.

**Architecture:** One service with the spec §6.1 layout: pure `domain/` rules (claims, refresh classification, key-rotation planner), `application/` use cases that talk only to ports (the 16 ports of contracts §6.1(e) plus `OpaqueTokens`, C4) and record every command's reply in `processed_commands` inside the same transaction as its effect, and `adapters/` for Postgres (Prisma 7), the bus (NATS request–reply handlers, KV writers), crypto (bcryptjs, the lifted RFC 6238 TOTP, the `@jeeta/crypto` secret box, jose EdDSA) and in-memory limiters. `composition/` is the only place that binds them; NestJS appears only there (health endpoints). Gateway, cookies and the console are plan 04.

**Tech Stack:** Node 24.21.0, pnpm 12.8.1, TypeScript 6.0.3 (`strict`, `noUncheckedIndexedAccess`, CommonJS), zod 4.6.5, NestJS 11.2.7 (edge only), Prisma 7.10.0 + `@prisma/adapter-pg` 7.10.0 + pg 8.23.1, `@nats-io/*` 3.4.0 (through `@jeeta/bus-nats` only), jose 6.2.12, bcryptjs 2.4.3 (new pin), qrcode 1.5.4 (new pin), Jest 30.5.2 + @swc/jest 0.2.39, PostgreSQL `postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea`, NATS `nats:2.15.0-alpine@sha256:ac8f88a6494bffc2c2a5289a0ca61cb28a9145c11ba5677cf24265d07f46d8d4`.

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §2, §4.2 T4–T6 T18, §5.3, §6.1–§6.4, §7.1, §9.1–§9.2, §10.1, §10.2, §10.3 (risk acceptance), §11.1–§11.3, §12.1, §12.8 (2FA recovery runbook), §13.1–§13.2, Ek A row "auth") and
`docs/v2/contracts.md` (§0 D14–D16, D40, D54, D57, D61, D101–D102, D110–D118, D228, D238–D239; §1; §2; §3.1–§3.9; §5.5, §5.7, §5.8 auth rows, §5.9 auth rows; §6.0; §6.1 complete; §8.7, §8.11 auth rows; §9.1–§9.5; §11 Toolchain)

**Depends on:** `2026-10-02-jeeta-v2-01a-foundation-workspace-libs.md`, `2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md`, `2026-10-02-jeeta-v2-01c-foundation-arch-testkit-ci.md` (all three finished: the workspace, every `@jeeta/*` library, the `hello` template, `v2/deploy/compose/compose.yaml` with `postgres`, `nats`, `nats-provision`, the database/role `v2_auth` from `v2/deploy/postgres/init/010-auth.sql`, the test kit and the CI lanes).

## Global Constraints

- Branch `feat/v2-02-auth-service`; never commit on `main`. Commits are plain conventional commits with scope `v2-auth` (one `chore(v2-contracts)` in Task 2) and carry **no** AI/Claude trailer, footer, co-author or marker.
- v1 is read-only: nothing under `backend/`, `frontend/`, `desktop/`, v1 workflows or `docker-compose*.yml` changes; v1 code is copied with `cp`, never imported (spec §5.2, §6.1).
- Every command runs from `v2/` unless the step says otherwise; Node **24.21.0** and pnpm **12.8.1** (corepack); behind a TLS-inspecting proxy only, `export NODE_EXTRA_CA_CERTS=/etc/ssl/certs/ca-certificates.crt` (contracts §11 e.1).
- Versions only from the catalog of `v2/pnpm-workspace.yaml`, every `package.json` entry `catalog:` or `workspace:*`; new pins of this plan: `bcryptjs 2.4.3`, `@types/bcryptjs 2.4.6`, `qrcode 1.5.4`, `@types/qrcode 1.5.5` (npm `latest` of bcryptjs is 3.0.3 — a new ESM major: do not use).
- Hexagonal: `src/domain/**` and `src/application/**` import only their own layers, `@jeeta/kernel`, `@jeeta/contracts` (root), `@jeeta/bus`, `@jeeta/persistence`; no `process`, `Date.now()`, `new Date()`, timers, `Buffer`, fakes; Prisma only in `src/adapters/outbound/persistence/**`; `@jeeta/bus-nats` only in `src/composition/**` (spec §6.1, §13.2).
- Spec §7.1 numbers: bcrypt cost **12**; access token EdDSA (Ed25519), **600 s**, `exp = min(iat + 600, session end)`; session absolute life **30 days**; refresh tolerance **10 s**; challenge **300 s**, single use; step-up window **300 s** (gateway tolerance 0, responder +5 s); token-bearing replies kept sealed **≤ 10 s** (`BRIEF_REPLY_WINDOW_MS`); signing key rotation **30 days**, NEXT published **300 s** before it signs, RETIRING kept **ttl + 3600 s**; JWKS re-put at least **hourly**; `v2-control` re-asserted every **30 s** (`CONTROL_REASSERT_MS`).
- Service facts: TCP port **4110** (`/health/live`, `/health/ready`, `/metrics` only), database/role **`v2_auth`**, tenant `DEFAULT_TENANT_ID = '01900000-0000-7000-8000-000000000001'`, NATS user `auth`, heartbeat on `v2.sys.hb.auth` every **1 000 ms**, shutdown budget **20 s** (`stop_grace_period 25s`), container uid **10110**.
- Secrets are files only (`*_FILE`, mode 0400, read by `readSecretFile`); no secret, token, TOTP secret, password or e-mail address is ever logged, put in an audit `detail`, an event or a heartbeat (spec §10.1, §10.2, D61).
- Every sealed value uses AAD `<tenantId>|auth|<table>|<column>|<rowId>|<kid>` (D40); the four sealed columns are `operators.twoFactorSecret`, `two_factor_challenges.pendingSecret`, `refresh_tokens.successorSealed`, `signing_keys.privateKeySealed`, plus sealed replies in `processed_commands` (AAD row `<subject>:<idempotencyKey>`).
- Migrations and the seed are reversible pairs, idempotent both ways, verified up → down → up against a real PostgreSQL 16 (owner's rule, spec §11.2).
- Contract and component tests fail, never skip, when Docker, PostgreSQL or NATS is missing (spec §13.1). Test data is synthetic: e-mail addresses only under `example.com`, the RFC 6238 test secret, no real person's data (spec §10.6).

## Review Focus

1. **A lost refresh reply logs the console out, or a stolen refresh token keeps working** — the same old token within 10 s must return the *same* successor (never a second one), after 10 s or after the successor's own use it must revoke the whole session: `src/application/use-cases/refresh-session.use-case.spec.ts` (Task 13), `test/component/auth.component.spec.ts` (Task 20).
2. **Credential guessing** — wrong passwords, wrong TOTP codes and wrong backup codes all count toward the lockout (D114), the lock resets the counter, the answer is uniform until the password is verified, the per-e-mail limiter answers `AUTH_RATE_LIMITED` before any lookup, a TOTP step is accepted once, and a burst of guesses under many e-mails cannot hold every pooled database connection (at most `DB_POOL_MAX − 2` requests run at once): `login.use-case.spec.ts` (Task 10), `complete-two-factor.use-case.spec.ts` (Task 11), `step-up.use-case.spec.ts` (Task 14), `context.spec.ts` (Task 18).
3. **A flagged command without a fresh step-up** — the responder refuses `STEP_UP_REQUIRED` for `stepUpAt` 0 or older than 305 s, and only `step-up` with a fresh TOTP produces a token whose `stepUpAt` claim is now: `step-up.use-case.spec.ts` (Task 14), `auth.component.spec.ts` (Task 20).
4. **A secret readable at rest or replayable** — TOTP secrets, signing keys, refresh successors and token-bearing replies are sealed and bound to their row (moving a sealed value fails), token-bearing replies replay only for 10 s and are then erased: `secret-sealer.adapter.spec.ts` (Task 4), `complete-two-factor.use-case.spec.ts` (Task 11), `maintenance.use-case.spec.ts` (Task 17).
5. **Verifiers that cannot verify** — a token signed by auth must verify with the gateway's `@jeeta/auth-client` against the published JWKS; a NEXT key signs only after a JWKS document holding it has been out 300 s (a failed or lost put delays the promotion, C12), a RETIRING key stays ttl + 1 h, a failed JWKS put is retried and turns `auth.signing` down after 120 s: `jose-token-signer.adapter.spec.ts` (Task 5), `signing-keys.use-case.spec.ts` (Task 16), `health-checks.spec.ts` (Task 19), `auth.component.spec.ts` (Task 20).

## Contract additions

These are the changes to `docs/v2/contracts.md` this plan needs, in the document's own form (C1–C13). C1 and C7 change files that are generated from or checked against the document, so **Tasks 1 and 2 apply them to the document**; the others describe this plan's exact shapes and are merged into the document by its owner (Task 22 lists them again).

**C1 — §11.2 (a), §11.3 b.1, §11.6 "Pinning": the auth service's two third-party packages.** Add to the npm table:

| Package | Version | Used by | npm dist-tag trap on 2026-10-02 |
|---|---|---|---|
| bcryptjs | **2.4.3** | auth `BcryptPasswordHasher` (pure JS, CommonJS; the version v1 runs, `backend/package.json`) | `latest` = 3.0.3 (new major, ESM): do not use |
| @types/bcryptjs | 2.4.6 | auth dev | |
| qrcode | **1.5.4** | auth `QrcodeSvgRenderer` (D41) | `latest` = 1.5.4 |
| @types/qrcode | 1.5.5 | auth dev | |

b.1 gains under a new `# auth service` comment: `bcryptjs: 2.4.3`, `'@types/bcryptjs': 2.4.6`, `qrcode: 1.5.4`, `'@types/qrcode': 1.5.5`. In §11.6 "Pinning", plan **02** pins "bcryptjs (spec §7.1, cost 12) and qrcode (D41)".

**C2 — §6.1(b) "Atomic statements" and the baseline: every statement names the tenant.** Fitness rule 6 requires `"tenantId"` in every statement on a tenant table; the statements whose port method has no `tenantId` parameter take it from the adapter's configured tenant:

```sql
-- failed login: $1 id, $2 threshold, $3 lockedUntil, $4 tenantId
UPDATE "operators" SET
  "failedLogins" = CASE WHEN "failedLogins" + 1 >= $2 THEN 0 ELSE "failedLogins" + 1 END,
  "lockedUntil"  = CASE WHEN "failedLogins" + 1 >= $2 THEN $3 ELSE "lockedUntil" END,
  "updatedAt" = CURRENT_TIMESTAMP
WHERE "id" = $1 AND "tenantId" = $4 RETURNING "failedLogins", "lockedUntil";
-- claim a TOTP step: $1 id, $2 step, $3 tenantId
UPDATE "operators" SET "twoFactorLastStep" = $2, "updatedAt" = CURRENT_TIMESTAMP
WHERE "id" = $1 AND "tenantId" = $3 AND ("twoFactorLastStep" IS NULL OR "twoFactorLastStep" < $2);
-- consume a backup code: $1 id, $2 codeHash, $3 tenantId
UPDATE "operators" SET "twoFactorBackupCodes" = array_remove("twoFactorBackupCodes", $2), "updatedAt" = CURRENT_TIMESTAMP
WHERE "id" = $1 AND "tenantId" = $3 AND $2 = ANY("twoFactorBackupCodes");
-- wrong code on a challenge: $1 id, $2 maxAttempts, $3 now, $4 tenantId
UPDATE "two_factor_challenges" SET "attempts" = "attempts" + 1,
  "consumedAt" = CASE WHEN "attempts" + 1 >= $2 THEN $3 ELSE "consumedAt" END
WHERE "id" = $1 AND "tenantId" = $4 AND "consumedAt" IS NULL RETURNING "attempts", "consumedAt";
-- consume a challenge: returns every ChallengeRecord column
UPDATE "two_factor_challenges" SET "consumedAt" = $3
WHERE "tenantId" = $1 AND "challengeHash" = $2 AND "consumedAt" IS NULL AND "expiresAt" > $3
RETURNING "id", "tenantId", "operatorId", "purpose", "sessionId", "pendingSecret", "expiresAt", "attempts", "consumedAt";
-- rotate: $1 id, $2 now, $3 successorId, $4 successorSealed, $5 tenantId
UPDATE "refresh_tokens" SET "rotatedAt" = $2, "successorId" = $3, "successorSealed" = $4
WHERE "id" = $1 AND "tenantId" = $5 AND "rotatedAt" IS NULL AND "revokedAt" IS NULL AND "expiresAt" > $2;
-- step-up: $1 sessionId, $2 now, $3 tenantId
UPDATE "sessions" SET "stepUpAt" = $2 WHERE "id" = $1 AND "tenantId" = $3 AND "state" = 'ACTIVE' AND "expiresAt" > $2;
-- revoke every ACTIVE session of an operator: $1 tenantId, $2 operatorId, $3 now, $4 reason
UPDATE "sessions" SET "state" = 'REVOKED', "revokedAt" = $3, "revokedReason" = $4
WHERE "tenantId" = $1 AND "operatorId" = $2 AND "state" = 'ACTIVE' RETURNING "id";
-- newest acceptance per item: $1 tenantId
SELECT DISTINCT ON ("item") "id", "tenantId", "operatorId", "item", "statementVersion", "statementSha256", "acceptedAt", "stepUpAt"
FROM "risk_acceptances" WHERE "tenantId" = $1 ORDER BY "item", "acceptedAt" DESC, "id" DESC;
```

Revoking a session (one or all) also sets `revokedAt` and nulls `successorSealed` on its refresh tokens; `markSuccessorUsed` nulls the parent's `successorSealed` with `successorUsedAt` (a sealed successor never outlives its usefulness). The baseline's hand edits of the Prisma DDL: no `CREATE SCHEMA "public"`; `CREATE TABLE/INDEX IF NOT EXISTS`; every foreign key and CHECK as `ALTER TABLE … DROP CONSTRAINT IF EXISTS` + `ADD CONSTRAINT` (re-runnable). The seed-tenant `down.sql` tests `to_regclass('tenants')` / `to_regclass('operators')` (search-path relative) instead of `'public.…'`, so it also reverts inside a per-suite test schema (D82).

**C3 — §6.1(e) `challenge.repository.port.ts`: one more method.**

```ts
  /** The row whatever its state (consumed, expired): lets a use case tell AUTH_CHALLENGE_EXPIRED from AUTH_CHALLENGE_INVALID. */
  findByHash(tenantId: string, challengeHash: string): Promise<ChallengeRecord | null>;
```

**C4 — §6.1(e): a port for opaque tokens** (application code may not import `@jeeta/crypto`, §3.9):

```ts
// opaque-tokens.port.ts (@jeeta/crypto newOpaqueToken + sha256Hex behind a port)
export interface OpaqueTokens {
  /** 32 random bytes, base64url (challenge and refresh tokens, spec §7.1). */
  mint(): string;
  /** Lower-case hex SHA-256: how challenge and refresh tokens are stored and looked up. */
  digest(token: string): string;
}
```

**C5 — §9.3 "Use-case context type": the command key.** `export interface UseCaseContext { tenantId: string; actor: Actor; correlationId: string; causationId: string | null; dedupe?: DedupeKey; command?: CommandKey }` — `command` is the `processed_commands` key (`RpcCall.command` + `tenantId`) a command's use case records its reply under in the transaction of its effect (spec §6.3); absent for queries.

**C6 — §6.1(c) `v2.auth.cmd.complete-2fa` errors gain `AUTH_ACCOUNT_LOCKED`** (`details.lockedUntil`): when the operator is locked while a LOGIN challenge is open (wrong TOTP codes on other challenges or at step-up, D114), `complete-2fa` consumes that challenge and answers `AUTH_ACCOUNT_LOCKED`. A lock never blocks `step-up` inside an open session (spec §7.1 "Kilitlenme yalnız yeni girişi engeller").

**C7 — §6.1(f) and §8.11: the failure of each KV writer is visible.** `auth.signing` gains the metric keys `jwksInSync` (boolean), `jwksLastPutAgeMs` (number|null), `unopenableKeys` (number) and is also `down` (`JWKS_NOT_PUBLISHED`) when a due JWKS put has not succeeded for more than 120 s. New row:

| Check id | Tier | Metric keys | Spec field | `down` when |
|---|---|---|---|---|
| `auth.control` | K1 | `metaRiskAccepted` (boolean\|null: a `risk_acceptances` row exists), `controlInSync` (boolean\|null), `controlLastOkAgeMs` (number\|null) | — (spec §7.1 "anahtarını koyar"; D101) | an acceptance exists and `v2-control.metaRiskAccepted` has not been confirmed for > 120 s (`CONTROL_NOT_WRITTEN`); `unknown` before the first `auth.control-publish` run |

§8.11 `CHECK_CATALOG`, after `k1('auth.retention', 'auth', 'P2'),`: `k1('auth.control', 'auth', 'P3'),                          // C7: v2-control.metaRiskAccepted mirrors the newest acceptance`.

**C8 — §9.5: the auth migrate step's environment.** `auth-migrate` runs `prisma migrate deploy` and then `node dist/composition/seed-operator.js up` (D116). Besides `DATABASE_URL_FILE` it gets `AUTH_SEED_OPERATOR_PASSWORD_FILE: /run/secrets/seed_operator_password` and `env_file: ../env/auth-migrate.env` (the e-mail of the operator must not be committed to the public repository); `deploy/env/auth-migrate.env.example` lists the keys of `AuthSeedEnvSchema` minus `DATABASE_URL_FILE` and `AUTH_SEED_OPERATOR_PASSWORD_FILE`.

**C9 — §6.1(c) "Rules": the stored reply shape.** Auth stores in `processed_commands.response` the whole result, `{ "ok": true, "data": <reply data> }` or `{ "ok": false, "error": <AppError> }`, so a repeat answers exactly as the first call; a refusal that wrote a counter, an event or an audit row is an effect and is recorded (§1.6 rule 6). For `login`, `complete-2fa`, `refresh`, `step-up`, `totp-enrol` and `totp-enable` it is stored as `{ "sealed": "s1.…" }` (the JSON of that result, sealed with AAD row `<subject>:<idempotencyKey>`). Failures that are not effects — no active signing key, an unopenable sealed value, a lost race — roll back and record nothing (`AbortUnitOfWork`), so the same key may be retried. The step-up limiter blocks a session's step-ups for 60 s after `AUTH_STEP_UP_RATE_PER_MIN` attempts in a sliding minute.

**C10 — §9.2 and D82: a Prisma 7 client must be told its schema.** Measured on 2026-10-02 with Prisma 7.10.0 +
`@prisma/adapter-pg` 7.10.0 on PostgreSQL 16.15: model queries are schema-qualified (`"public"."operators"`), so a
runtime URL with `options=-c search_path=<schema>` isolates raw SQL but **not** model queries (`The table public.operators
does not exist`). Every service's `createPrismaClient(connectionString: string, opts: { max: number; schema?: string }):
PrismaClient` therefore passes `new PrismaPg({ connectionString, max }, { schema })` — the schema is given explicitly, never
parsed from the URL; without one it passes `{}` (`public`). A test binds its client with `createPrismaClient(schema.runtimeUrl,
{ max: 5, schema: schema.schema })`, and a composition a test boots takes it as an override (`AuthAppOverrides.prismaSchema`,
the `prismaSchema` option of `runSeedCommand`); production passes no schema. Already merged as contracts §9.2 / D82 (plan
01b B6), whose wording wins.

**C11 — §6.1(a) seed table, row `down`: the deleted operator's sessions are revoked first.** Replace the row's Effect
with: "Deletes exactly the operator with `(tenantId, AUTH_SEED_OPERATOR_EMAIL)`. In the same transaction, first every
`ACTIVE` session of it is revoked with reason `OPERATOR_RESEEDED` and one `session-revoked` per session goes to the outbox
(its rows outlive the delete), so the gateway drops a live access token at once (spec §7.7 "İptal edilen oturum hemen
düşer"); then its challenges, sessions and refresh tokens go by cascade. `risk_acceptances` and `audit_log` rows stay (no
foreign key; both are append-only history). Audit `SEED_REVERTED` (detail `{ revokedSessions }`). Unset e-mail → no-op."

**C12 — §6.1(b) "Signing keys and JWKS", row `promote`: measured from publication, not from creation.** Replace the
row's When with: "`NEXT.createdAt` older than `AUTH_KEY_PUBLISH_LEAD_SEC` **and** a JWKS document holding the NEXT key was
put successfully at least `AUTH_KEY_PUBLISH_LEAD_SEC` ago by this process (in memory; after a restart the promotion waits
one more lead time)". Reason: D115 ("a NEXT key is published 300 s before it signs") cannot hold when the put that should
publish it fails — NATS down, or a restart between `prepare` and the put — and the key would otherwise sign tokens no
verifier has; `auth.signing` reports the failed put (`JWKS_NOT_PUBLISHED`, C7).

**C13 — §6.1(b) seed migration `20261002000100_seed_default_tenant`: a fixed `createdAt`.** Replace `CURRENT_TIMESTAMP`
in its `migration.sql` with the literal `'2026-10-02T00:00:00.000Z'`. Reason: `migrationRoundTrip` (§3.4) compares
`catalogSnapshot(...).tableRowsMd5` of the first up with the re-up of the whole chain; a seed row stamped with the
current time differs on every up, so the spec §11.2 gate 2 fails on an empty database (measured on 2026-10-02 with plan
01b's round-trip tool: `re-up of the whole chain differs from the first up`, `- rows: tenants 1:7ef8…` / `+ rows: tenants
1:66cb…`; with the literal: `round trip OK for auth`). The same rule holds for every seed of every service: fixed keys
**and** fixed values.

---

## File map

| File | Responsibility |
|---|---|
| `docs/v2/contracts.md` | C1 (Task 1) and C7 (Task 2) applied |
| `v2/pnpm-workspace.yaml`, `v2/pnpm-lock.yaml` | the four new pins (C1) |
| `v2/libs/contracts/src/**` | regenerated by `pnpm contracts:extract` (the `auth.control` catalog row) |
| `v2/tsconfig.json`, `v2/tsconfig.build.json` | references to `services/auth` |
| `v2/services/auth/package.json`, `tsconfig.json`, `tsconfig.build.json`, `jest.config.cjs`, `jest.contract.config.cjs` | the package, its type-check/build pair, the unit and contract lanes |
| `v2/services/auth/prisma.config.ts`, `prisma/schema.prisma` | Prisma 7 config (URL from `DATABASE_URL` or `DATABASE_URL_FILE`) and the models of §6.1(b) + the shared models of auth's role |
| `v2/services/auth/prisma/migrations/20261002000000_baseline/{migration.sql,down.sql}` | the baseline pair (D46) |
| `v2/services/auth/prisma/migrations/20261002000100_seed_default_tenant/{migration.sql,down.sql}` | the launch tenant seed pair (§1.3) |
| `v2/services/auth/src/domain/*.ts` | `authError`, e-mail normalisation, lockout, access claims, refresh rules, key-rotation planner |
| `v2/services/auth/src/application/ports/*.port.ts` | the 16 ports of §6.1(e) (one file each, `findByHash` added, C3) + `opaque-tokens.port.ts` (C4) |
| `v2/services/auth/src/application/{use-case-context,auth-core,recorded,emit,views,access-grant,failed-attempt,revoke}.ts` | the context (C5), the dependency bag, recorded commands (C9), events/audit builders, views, grant issuing, failed-attempt and revocation helpers |
| `v2/services/auth/src/application/use-cases/*.use-case.ts` | the 17 use cases of §6.1(e) + `expire-sealed-replies`, `prune`, `session-guard` |
| `v2/services/auth/src/adapters/outbound/persistence/*.pg.ts`, `prisma-client.ts` | Postgres adapters of the repository ports (the only importers of the generated client); the client factory with the schema rule (C10) |
| `v2/services/auth/src/adapters/outbound/crypto/totp.ts` | COPY of v1 `backend/src/modules/marketing/util/totp.ts` (edited) |
| `v2/services/auth/src/adapters/outbound/crypto/*.adapter.ts` | `Rfc6238Totp`, `BcryptPasswordHasher`, `SecretBoxSealer`, `CryptoOpaqueTokens` |
| `v2/services/auth/src/adapters/outbound/jwt/jose-token-signer.adapter.ts` | `JoseTokenSigner` (EdDSA, self-test, key generation) |
| `v2/services/auth/src/adapters/outbound/qr/qrcode-renderer.adapter.ts` | `QrcodeSvgRenderer` |
| `v2/services/auth/src/adapters/outbound/memory/*.adapter.ts` | `SlidingWindowRateLimiter`, `SlidingFailedLoginCounter` |
| `v2/services/auth/src/adapters/outbound/bus/*.adapter.ts` | `KvJwksPublisher`, `KvControlPublisher` |
| `v2/services/auth/src/adapters/inbound/bus/{context,auth-handlers}.ts` | context building, DB guard, the shared in-flight limit, one handler per auth subject |
| `v2/services/auth/src/adapters/inbound/schedule/auth-tickers.ts` | the five tickers of §6.1(e), watchdog-supervised |
| `v2/services/auth/src/composition/{config,seed-config,health-checks,use-cases,wiring,main,seed-operator}.ts` | env schemas, heartbeat checks, the use-case set, the composition root, the process entry, the seed CLI |
| `v2/services/auth/test/fakes/{in-memory-auth-store,doubles}.ts` | in-memory fakes of every port |
| `v2/services/auth/test/support/{auth-fixture,sessions}.ts` | the shared fixture of the use-case tests |
| `v2/services/auth/test/contracts/auth-repositories.{contract.ts,memory.spec.ts,pg.contract.spec.ts}` | ONE repository contract suite, run against the fakes and Postgres |
| `v2/services/auth/test/contracts/{schema,seed}.pg.contract.spec.ts` | database rules (append-only, CHECKs) and the seed round trip on Postgres |
| `v2/services/auth/test/component/auth.component.spec.ts` | the end-to-end test (real Postgres + NATS) |
| `v2/services/auth/test/arch/auth-architecture.spec.ts` | the service's architecture-fitness test |
| `v2/services/auth/Dockerfile` | `runtime` and `migrate` image targets |
| `v2/deploy/env/auth.env.example`, `v2/deploy/env/auth-migrate.env.example` | env templates (fitness rule 10, C8) |
| `v2/deploy/compose/compose.yaml` | the `auth` and `auth-migrate` services and their secrets (§9.5) |
| `v2/docs/runbooks/operator-2fa-recovery.md` | spec §7.1 / §12.8 "operatör 2FA kurtarma" |



### Task 19: Heartbeat checks, the tickers, the env schema and the architecture test

Spec §9.1 and §9.2 (three-valued checks; the heartbeat reads memory and does no IO), §6.4 "Süreç bekçisi" (every loop is registered with the watchdog: rebuilt once, then the process exits), §7.6 (self-rescheduling tickers, never `@Cron`), §6.1 (`process.env` only in `composition/config.ts`), §13.2 rules 1–7 and 10; contracts §6.1(a) (`AuthEnvSchema`, verbatim), §6.1(e) (the five tickers; `auth.sample` is the `auth.sessions` sampler), §6.1(f) (the checks and their metrics), C7 (`auth.control`, the KV-sync grace), D230 (a sampler's timeout is below its cadence).

**Files:**
- Create: `v2/services/auth/src/composition/health-checks.ts`, `v2/services/auth/src/adapters/inbound/schedule/auth-tickers.ts`, `v2/services/auth/src/composition/config.ts`, `v2/deploy/env/auth.env.example`
- Test: `v2/services/auth/src/composition/health-checks.spec.ts`, `v2/services/auth/test/arch/auth-architecture.spec.ts`

**Interfaces:**
- Consumes: from `@jeeta/platform` (plan 01b, contracts §3.5): `HealthRegistry.define<V>(spec: CheckSpec<V>)` with `source: { kind: 'memory'; read } | { kind: 'sampler'; timeoutMs; sample }`, `Evaluation`, `SampleOutcome<V>`, `startTicker({ name, intervalMs, run, scheduler, clock, logger, runImmediately }): Ticker`, `ProcessWatchdog.registerLoop({ name, cadenceMs, lastProgressMs, hasPendingWork, rebuild })`, `BaseEnvSchema`, `DatabaseEnvSchema`, `TokenVerifyEnvSchema`; `CONTROL_REASSERT_MS` from `@jeeta/contracts`; `SelfTestStatus`, `JwksStatus` (Task 16), `ControlStatus` (Task 15); the six ticker use cases (Tasks 15–17); the `auth.control` catalog row (Task 2).
- Produces:
  - `evaluateSigning(f: SigningFacts): Evaluation`, `evaluateSessions(o: SampleOutcome<{ activeSessions: number; failedLogins5m: number }>): Evaluation`, `evaluateRetention(lastOkAgeMs: number): Evaluation`, `evaluateControl(s: ControlStatus, nowMs: number): Evaluation`
  - `interface AuthCheckSources`, `defineAuthChecks(registry: HealthRegistry, s: AuthCheckSources): void`, `KV_SYNC_GRACE_MS = 120_000`, `RETENTION_MAX_AGE_MS = 7_200_000`, `SESSIONS_SAMPLE_TIMEOUT_MS = 4_000`
  - `interface AuthTickerDeps`, `startAuthTickers(d: AuthTickerDeps): { stop(): Promise<void> }`, `KEY_ROTATION_EVERY_MS = 60_000`, `SEALED_EXPIRY_EVERY_MS = 1_000`, `PRUNE_EVERY_MS = 3_600_000`
  - `AuthEnvSchema`, `type AuthEnv` (contracts §6.1(a), verbatim)

- [ ] **Step 1: Write the failing tests**

`v2/services/auth/src/composition/health-checks.spec.ts`:

```ts
import { evaluateControl, evaluateRetention, evaluateSessions, evaluateSigning, type SigningFacts } from './health-checks';

const facts = (over: Partial<SigningFacts> = {}): SigningFacts => ({
  kids: 1, activeKid: 'k-20261002-aaaaaa', unopenable: 0, selfTestIntervalMs: 5_000, nowMs: 100_000,
  selfTest: { lastOkAtMs: 99_000, lastFailed: false, lastErrorCode: null, lastDurationMs: 2 },
  jwks: { inSync: true, lastPutAtMs: 90_000, outOfSyncSinceMs: null }, ...over,
});

describe('auth heartbeat evaluators (contracts §6.1(f) + C7)', () => {
  it('auth.signing is up with the spec metrics when keys, active kid, a fresh self-test and the JWKS are fine', () => {
    expect(evaluateSigning(facts())).toEqual({ state: 'up', detail: null, ref: null,
      metrics: { keysLoaded: 1, activeKid: 'k-20261002-aaaaaa', signVerifySelfTestAgeMs: 1_000, jwksInSync: true, jwksLastPutAgeMs: 10_000, unopenableKeys: 0 } });
  });

  it.each([
    [{ kids: 0 }, 'NO_KEYS'],
    [{ activeKid: null }, 'NO_ACTIVE_KEY'],
    [{ selfTest: { lastOkAtMs: 99_000, lastFailed: true, lastErrorCode: 'AUTH_KEYS_UNAVAILABLE', lastDurationMs: null } }, 'SELF_TEST_FAILED:AUTH_KEYS_UNAVAILABLE'],
    [{ selfTest: { lastOkAtMs: 84_999, lastFailed: false, lastErrorCode: null, lastDurationMs: 1 } }, 'SELF_TEST_STALE'],
    [{ selfTest: { lastOkAtMs: null, lastFailed: false, lastErrorCode: null, lastDurationMs: null } }, 'SELF_TEST_STALE'],
    [{ jwks: { inSync: false, lastPutAtMs: null, outOfSyncSinceMs: -20_001 } }, 'JWKS_NOT_PUBLISHED'],
  ] as const)('auth.signing down: %j → %s', (over, detail) => {
    expect(evaluateSigning(facts(over as Partial<SigningFacts>))).toMatchObject({ state: 'down', detail });
  });

  it('a JWKS put failing for less than 120 s keeps auth.signing up', () => {
    expect(evaluateSigning(facts({ jwks: { inSync: false, lastPutAtMs: null, outOfSyncSinceMs: 0 } })).state).toBe('up');
  });

  it('auth.sessions is never down: up with its metrics, unknown when the count fails', () => {
    expect(evaluateSessions({ ok: true, value: { activeSessions: 2, failedLogins5m: 7 } })).toEqual({ state: 'up', detail: null, ref: null, metrics: { activeSessions: 2, failedLogins5m: 7 } });
    expect(evaluateSessions({ ok: false, error: 'TIMEOUT' })).toMatchObject({ state: 'unknown', detail: 'TIMEOUT' });
  });

  it('auth.retention goes down after 2 h without a good prune', () => {
    expect(evaluateRetention(7_200_000).state).toBe('up');
    expect(evaluateRetention(7_200_001)).toMatchObject({ state: 'down', detail: 'PRUNE_OVERDUE', metrics: { lastOkAgeMs: 7_200_001 } });
  });

  it('auth.control: unknown before the first run, up when in sync or nothing accepted, down after 120 s unwritten', () => {
    expect(evaluateControl({ accepted: null, inSync: null, lastOkAtMs: null }, 0).state).toBe('unknown');
    expect(evaluateControl({ accepted: false, inSync: true, lastOkAtMs: 0 }, 500_000).state).toBe('up');
    expect(evaluateControl({ accepted: true, inSync: false, lastOkAtMs: 0 }, 120_000).state).toBe('up');
    expect(evaluateControl({ accepted: true, inSync: false, lastOkAtMs: 0 }, 120_001)).toMatchObject({ state: 'down', detail: 'CONTROL_NOT_WRITTEN',
      metrics: { metaRiskAccepted: true, controlInSync: false, controlLastOkAgeMs: 120_001 } });
  });
});
```

`v2/services/auth/test/arch/auth-architecture.spec.ts`:

```ts
// The architecture-fitness test of the auth service (PLAN-RULES 3; spec §6.1, §13.2 rules 1, 2, 3, 4, 5, 6, 7, 10).
// Self-contained: it scans the sources with node:fs, so it does not depend on how the shared detectors walk services.
import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative, resolve, sep } from 'node:path';
import { AuthEnvSchema } from '../../src/composition/config';
import { AuthSeedEnvSchema } from '../../src/composition/seed-config';

const ROOT = resolve(__dirname, '../..');                  // v2/services/auth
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
  return [...src.matchAll(/(?:import|export)\s[^'"]*?from\s+['"]([^'"]+)['"]|import\(\s*['"]([^'"]+)['"]\s*\)|require\(\s*['"]([^'"]+)['"]\s*\)/g)]
    .map((m) => m[1] ?? m[2] ?? m[3] ?? '');
};
const sources = walk(SRC).filter((f) => !f.endsWith('.spec.ts'));
const inLayer = (layer: string) => sources.filter((f) => rel(f).startsWith(`src/${layer}/`));

describe('auth architecture (spec §6.1, §13.2)', () => {
  it('rule 1: domain/ and application/ import only their own layers, kernel, contracts (root) and the port packages', () => {
    const allowed = /^(\.{1,2}\/|@jeeta\/(kernel|contracts|bus|persistence)$)/;
    const bad = [...inLayer('domain'), ...inLayer('application')].flatMap((f) =>
      specifiers(f).filter((s) => !allowed.test(s)).map((s) => `${rel(f)} → ${s}`));
    expect(bad).toEqual([]);
    const domainToApplication = inLayer('domain').flatMap((f) => specifiers(f).filter((s) => s.includes('application/')).map((s) => `${rel(f)} → ${s}`));
    expect(domainToApplication).toEqual([]);
    const relativeEscapes = [...inLayer('domain'), ...inLayer('application')].flatMap((f) =>
      specifiers(f).filter((s) => s.startsWith('.') && (s.includes('/adapters/') || s.includes('/composition/'))).map((s) => `${rel(f)} → ${s}`));
    expect(relativeEscapes).toEqual([]);
  });

  it('rule 1 (fakes): no InMemory* fake, RecordingEventSink or Buffer in domain/ and application/', () => {
    const bad = [...inLayer('domain'), ...inLayer('application')].filter((f) =>
      /\b(InMemory[A-Z]\w*|RecordingEventSink|Buffer)\b/.test(stripComments(readFileSync(f, 'utf8'))));
    expect(bad.map(rel)).toEqual([]);
  });

  it('rule 2: no clock, environment or timer in domain/ and application/', () => {
    const banned = [/\bprocess\./, /\bDate\.now\(/, /new Date\(\s*\)/, /\bsetTimeout\(/, /\bsetInterval\(/, /\bperformance\./];
    const bad = [...inLayer('domain'), ...inLayer('application')].flatMap((f) => {
      const src = stripComments(readFileSync(f, 'utf8'));
      return banned.filter((re) => re.test(src)).map((re) => `${rel(f)}: ${re.source}`);
    });
    expect(bad).toEqual([]);
  });

  it('rules 3 and 4: no import of another service or of v1', () => {
    const bad = [...walk(SRC), ...walk(join(ROOT, 'test'))].flatMap((f) => specifiers(f)
      .filter((s) => /services\/(?!auth\/)/.test(s) || /(^|\/)(backend|frontend|desktop)\//.test(s)).map((s) => `${rel(f)} → ${s}`));
    expect(bad).toEqual([]);
  });

  it('rule 5: each risky package has one import site', () => {
    const sites: Record<string, RegExp> = {
      bcryptjs: /^src\/adapters\/outbound\/crypto\/bcrypt-password-hasher\.adapter\.ts$/,
      jose: /^src\/adapters\/outbound\/jwt\//,
      qrcode: /^src\/adapters\/outbound\/qr\//,
      '@jeeta/crypto': /^src\/(adapters\/outbound\/crypto\/|composition\/)/,
      '@jeeta/bus-nats': /^src\/composition\//,
      '@jeeta/persistence-pg': /^src\/(adapters\/outbound\/persistence\/|composition\/)/,
      '@prisma/adapter-pg': /^src\/adapters\/outbound\/persistence\/prisma-client\.ts$/,
      'node:child_process': /^$/,
    };
    const bad = sources.flatMap((f) => specifiers(f).filter((s) => sites[s] !== undefined && !sites[s].test(rel(f))).map((s) => `${rel(f)} → ${s}`));
    const generatedClient = sources.filter((f) => specifiers(f).some((s) => s.endsWith('/generated/client')) && !rel(f).startsWith('src/adapters/outbound/persistence/'));
    expect(bad).toEqual([]);
    expect(generatedClient.map(rel)).toEqual([]);
  });

  it('rule 6: every SQL statement and Prisma call on an auth table names the tenant', () => {
    const tables = /"(operators|two_factor_challenges|sessions|refresh_tokens|signing_keys|risk_acceptances|processed_commands)"/;
    const bad = walk(join(SRC, 'adapters/outbound/persistence')).flatMap((f) => {
      const src = stripComments(readFileSync(f, 'utf8'));
      const statements = [...src.matchAll(/`([^`]*)`/g)].map((m) => m[1] ?? '').filter((sql) => /\b(SELECT|UPDATE|DELETE|INSERT)\b/.test(sql) && tables.test(sql));
      const sqlWithout = statements.filter((sql) => !sql.includes('"tenantId"')).map((sql) => `${rel(f)}: ${sql.slice(0, 60)}`);
      const delegates = [...src.matchAll(/\.(operator|twoFactorChallenge|session|refreshToken|signingKey|riskAcceptance)\.(findFirst|findMany|findUnique|updateMany|deleteMany|count)\(\s*\{([^;]*?)\}\s*\)/g)]
        .filter((m) => !(m[3] ?? '').includes('tenantId')).map((m) => `${rel(f)}: .${m[1]}.${m[2]}`);
      return [...sqlWithout, ...delegates];
    });
    expect(bad).toEqual([]);
  });

  it('rule 7: every migration directory has migration.sql and down.sql', () => {
    const dir = join(ROOT, 'prisma/migrations');
    const missing = readdirSync(dir).filter((d) => statSync(join(dir, d)).isDirectory())
      .filter((d) => !existsSync(join(dir, d, 'migration.sql')) || !existsSync(join(dir, d, 'down.sql')));
    expect(missing).toEqual([]);
  });

  const templateKeys = (file: string): string[] => readFileSync(join(V2, file), 'utf8').split('\n')
    .map((l) => l.trim()).filter((l) => l !== '' && !l.startsWith('#')).map((l) => l.split('=')[0] ?? '');

  it('rule 10: deploy/env/auth.env.example lists exactly the AuthEnvSchema keys minus the *_FILE keys compose sets', () => {
    const composeSet = new Set(['NATS_NKEY_SEED_FILE', 'DATABASE_URL_FILE', 'AUTH_SECRET_KEYS_FILE']);
    expect(templateKeys('deploy/env/auth.env.example').sort()).toEqual(Object.keys(AuthEnvSchema.shape).filter((k) => !composeSet.has(k)).sort());
  });

  it('rule 10 (migrate step, C8): deploy/env/auth-migrate.env.example lists exactly the AuthSeedEnvSchema keys minus its two *_FILE keys', () => {
    const composeSet = new Set(['DATABASE_URL_FILE', 'AUTH_SEED_OPERATOR_PASSWORD_FILE']);
    expect(templateKeys('deploy/env/auth-migrate.env.example').sort()).toEqual(Object.keys(AuthSeedEnvSchema.shape).filter((k) => !composeSet.has(k)).sort());
  });

  it('process.env is read only in composition/ (spec §6.1)', () => {
    const bad = sources.filter((f) => /\bprocess\.env\b/.test(stripComments(readFileSync(f, 'utf8'))) && !rel(f).startsWith('src/composition/'));
    expect(bad.map(rel)).toEqual([]);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/composition/health-checks test/arch`   Expected: FAIL — `Cannot find module './health-checks'` and `Cannot find module '../../src/composition/config'`.

- [ ] **Step 3: Implement**

`v2/services/auth/src/composition/health-checks.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import type { Evaluation, HealthRegistry, SampleOutcome } from '@jeeta/platform';
import type { ControlStatus } from '../application/use-cases/publish-control.use-case';
import type { JwksStatus } from '../application/use-cases/publish-jwks.use-case';
import type { SelfTestStatus } from '../application/use-cases/run-self-test.use-case';

/** A due KV write (JWKS or v2-control) failing longer than this turns its check down (plan 02 Contract addition C7). */
export const KV_SYNC_GRACE_MS = 120_000;
export const RETENTION_MAX_AGE_MS = 7_200_000;              // 2 × the hourly auth.prune (contracts §6.1(f))
export const SESSIONS_SAMPLE_TIMEOUT_MS = 4_000;            // < the 5 s cadence of auth.sessions (D230)

export interface SigningFacts { kids: number; activeKid: string | null; unopenable: number; selfTest: SelfTestStatus; jwks: JwksStatus; selfTestIntervalMs: number; nowMs: number }

/** auth.signing (contracts §6.1(f) + C7): down when there are no keys, no active kid, the last self-test failed, the
 *  last good self-test is older than 3 × AUTH_SELF_TEST_INTERVAL_MS, or a due JWKS put has failed for > 120 s. */
export function evaluateSigning(f: SigningFacts): Evaluation {
  const selfTestAge = f.selfTest.lastOkAtMs === null ? null : f.nowMs - f.selfTest.lastOkAtMs;
  const metrics = {
    keysLoaded: f.kids, activeKid: f.activeKid, signVerifySelfTestAgeMs: selfTestAge,
    jwksInSync: f.jwks.inSync, jwksLastPutAgeMs: f.jwks.lastPutAtMs === null ? null : f.nowMs - f.jwks.lastPutAtMs, unopenableKeys: f.unopenable,
  };
  const down = (detail: string): Evaluation => ({ state: 'down', detail, metrics, ref: null });
  if (f.kids === 0) return down('NO_KEYS');
  if (f.activeKid === null) return down('NO_ACTIVE_KEY');
  if (f.selfTest.lastFailed) return down(`SELF_TEST_FAILED:${f.selfTest.lastErrorCode ?? 'UNKNOWN'}`);
  if (selfTestAge === null || selfTestAge > 3 * f.selfTestIntervalMs) return down('SELF_TEST_STALE');
  if (!f.jwks.inSync && f.jwks.outOfSyncSinceMs !== null && f.nowMs - f.jwks.outOfSyncSinceMs > KV_SYNC_GRACE_MS) return down('JWKS_NOT_PUBLISHED');
  return { state: 'up', detail: f.unopenable > 0 ? `UNOPENABLE_KEYS:${f.unopenable}` : null, metrics, ref: null };
}

/** auth.sessions (contracts §6.1(f)): informational, never down; unknown when the count cannot be read. */
export function evaluateSessions(o: SampleOutcome<{ activeSessions: number; failedLogins5m: number }>): Evaluation {
  return o.ok
    ? { state: 'up', detail: null, metrics: { activeSessions: o.value.activeSessions, failedLogins5m: o.value.failedLogins5m }, ref: null }
    : { state: 'unknown', detail: o.error, metrics: {}, ref: null };
}

/** auth.retention (contracts §6.1(f)): down when the last good prune (or the process start) is older than 2 h. */
export function evaluateRetention(lastOkAgeMs: number): Evaluation {
  return { state: lastOkAgeMs > RETENTION_MAX_AGE_MS ? 'down' : 'up', detail: lastOkAgeMs > RETENTION_MAX_AGE_MS ? 'PRUNE_OVERDUE' : null,
    metrics: { lastOkAgeMs }, ref: null };
}

/** auth.control (C7): v2-control.metaRiskAccepted must mirror the newest acceptance; down when an acceptance exists and
 *  the key has not been confirmed for > 120 s (4 × CONTROL_REASSERT_MS). */
export function evaluateControl(s: ControlStatus, nowMs: number): Evaluation {
  const metrics = { metaRiskAccepted: s.accepted, controlInSync: s.inSync, controlLastOkAgeMs: s.lastOkAtMs === null ? null : nowMs - s.lastOkAtMs };
  if (s.accepted === null) return { state: 'unknown', detail: 'NOT_RUN', metrics, ref: null };
  const stale = s.lastOkAtMs === null || nowMs - s.lastOkAtMs > KV_SYNC_GRACE_MS;
  if (s.accepted && s.inSync === false && stale) return { state: 'down', detail: 'CONTROL_NOT_WRITTEN', metrics, ref: null };
  return { state: 'up', detail: null, metrics, ref: null };
}

export interface AuthCheckSources {
  clock: Clock;
  startedAtMs: number;
  selfTestIntervalMs: number;
  signer: { loadedKeys(): { kids: string[]; activeKid: string | null }; unopenableKeys(): number };
  selfTest: { status(): SelfTestStatus };
  jwks: { status(): JwksStatus };
  control: { status(): ControlStatus };
  prune: { lastOkMs(): number | null };
  sessions: () => Promise<{ activeSessions: number; failedLogins5m: number }>;
}

/** The auth-specific checks of contracts §6.1(f) (+ C7); auth.db, auth.bus, auth.outbox and auth.clock-step come from
 *  registerStandardChecks. Memory sources read in-process state only, so the heartbeat does no IO (spec §9.2). */
export function defineAuthChecks(registry: HealthRegistry, s: AuthCheckSources): void {
  registry.define({
    name: 'auth.signing', tier: 'K1', readiness: true, cadenceMs: 1_000,
    source: { kind: 'memory', read: (): SigningFacts => ({ kids: s.signer.loadedKeys().kids.length, activeKid: s.signer.loadedKeys().activeKid,
      unopenable: s.signer.unopenableKeys(), selfTest: s.selfTest.status(), jwks: s.jwks.status(), selfTestIntervalMs: s.selfTestIntervalMs,
      nowMs: s.clock.monotonicMs() }) },
    evaluate: (o) => (o.ok ? evaluateSigning(o.value) : { state: 'unknown', detail: o.error, metrics: {}, ref: null }),
  });
  registry.define({
    name: 'auth.sessions', tier: 'K1', readiness: false, cadenceMs: 5_000,
    source: { kind: 'sampler', timeoutMs: SESSIONS_SAMPLE_TIMEOUT_MS, sample: () => s.sessions() },
    evaluate: (o) => evaluateSessions(o),
  });
  registry.define({
    name: 'auth.retention', tier: 'K1', readiness: false, cadenceMs: 1_000,
    source: { kind: 'memory', read: () => s.clock.monotonicMs() - (s.prune.lastOkMs() ?? s.startedAtMs) },
    evaluate: (o) => (o.ok ? evaluateRetention(o.value) : { state: 'unknown', detail: o.error, metrics: {}, ref: null }),
  });
  registry.define({
    name: 'auth.control', tier: 'K1', readiness: false, cadenceMs: 1_000,
    source: { kind: 'memory', read: () => ({ status: s.control.status(), nowMs: s.clock.monotonicMs() }) },
    evaluate: (o) => (o.ok ? evaluateControl(o.value.status, o.value.nowMs) : { state: 'unknown', detail: o.error, metrics: {}, ref: null }),
  });
}
```

`v2/services/auth/src/adapters/inbound/schedule/auth-tickers.ts`:

```ts
import type { Clock, IdGenerator, Scheduler } from '@jeeta/kernel';
import { CONTROL_REASSERT_MS } from '@jeeta/contracts';
import { startTicker, type Logger, type ProcessWatchdog, type Ticker } from '@jeeta/platform';
import type { UseCaseContext } from '../../../application/use-case-context';
import type { ExpireSealedRepliesUseCase } from '../../../application/use-cases/expire-sealed-replies.use-case';
import type { PruneUseCase } from '../../../application/use-cases/prune.use-case';
import type { PublishControlUseCase } from '../../../application/use-cases/publish-control.use-case';
import type { RotateSigningKeysUseCase } from '../../../application/use-cases/rotate-signing-keys.use-case';
import type { RunSelfTestUseCase } from '../../../application/use-cases/run-self-test.use-case';

export const KEY_ROTATION_EVERY_MS = 60_000;
export const SEALED_EXPIRY_EVERY_MS = 1_000;
export const PRUNE_EVERY_MS = 3_600_000;

export interface AuthTickerDeps {
  tenantId: string; clock: Clock; ids: IdGenerator; scheduler: Scheduler; logger: Logger; watchdog: ProcessWatchdog;
  selfTestIntervalMs: number;
  selfTest: Pick<RunSelfTestUseCase, 'execute'>; rotate: Pick<RotateSigningKeysUseCase, 'execute'>;
  publishControl: Pick<PublishControlUseCase, 'execute'>; expire: Pick<ExpireSealedRepliesUseCase, 'execute'>; prune: Pick<PruneUseCase, 'execute'>;
}

/** A ticker the process watchdog can rebuild (spec §6.4 "Süreç bekçisi": a stalled loop is rebuilt, then the process exits). */
class SupervisedTicker {
  private ticker: Ticker;
  constructor(private readonly start: () => Ticker) { this.ticker = start(); }
  lastProgressMs(): number { return this.ticker.lastProgressMs(); }
  async rebuild(): Promise<void> { await this.ticker.stop(); this.ticker = this.start(); }
  stop(): Promise<void> { return this.ticker.stop(); }
}

/** The tickers of contracts §6.1(e): self-test, key-rotation, control-publish, sealed-expiry, prune (auth.sample is the
 *  auth.sessions sampler of the health registry). Self-rescheduling on the monotonic clock, never @Cron (spec §7.6). */
export function startAuthTickers(d: AuthTickerDeps): { stop(): Promise<void> } {
  const systemCtx = (component: string): UseCaseContext => ({
    tenantId: d.tenantId, actor: { kind: 'system', id: `auth:${component}` }, correlationId: d.ids.next(), causationId: null,
  });
  const spec: Array<{ name: string; intervalMs: number; run: () => Promise<unknown> }> = [
    { name: 'auth.self-test', intervalMs: d.selfTestIntervalMs, run: () => d.selfTest.execute() },
    { name: 'auth.key-rotation', intervalMs: KEY_ROTATION_EVERY_MS, run: () => d.rotate.execute(systemCtx('key-rotation')) },
    { name: 'auth.control-publish', intervalMs: CONTROL_REASSERT_MS, run: () => d.publishControl.execute() },
    { name: 'auth.sealed-expiry', intervalMs: SEALED_EXPIRY_EVERY_MS, run: () => d.expire.execute() },
    { name: 'auth.prune', intervalMs: PRUNE_EVERY_MS, run: () => d.prune.execute() },
  ];
  const tickers = spec.map((s) => {
    const t = new SupervisedTicker(() => startTicker({
      name: s.name, intervalMs: s.intervalMs, scheduler: d.scheduler, clock: d.clock, logger: d.logger, runImmediately: true,
      run: async () => { await s.run(); },
    }));
    d.watchdog.registerLoop({ name: s.name, cadenceMs: s.intervalMs, lastProgressMs: () => t.lastProgressMs(), hasPendingWork: () => true, rebuild: () => t.rebuild() });
    return t;
  });
  return { stop: async () => { await Promise.all(tickers.map((t) => t.stop())); } };
}
```

`v2/services/auth/src/composition/config.ts` — the `ts` code block of contracts §6.1(a) whose first line is `// v2/services/auth/src/composition/config.ts`, verbatim:

```ts
// v2/services/auth/src/composition/config.ts
import { z } from 'zod';
import { BaseEnvSchema, DatabaseEnvSchema, TokenVerifyEnvSchema } from '@jeeta/platform';

export const AuthEnvSchema = z.object({
  ...BaseEnvSchema.shape,
  ...DatabaseEnvSchema.shape,
  ...TokenVerifyEnvSchema.shape,                      // AUTH_JWT_ISSUER / AUTH_JWT_AUDIENCE: what auth signs with (iss, aud)
  HTTP_PORT: z.coerce.number().int().default(4110),
  AUTH_SECRET_KEYS_FILE: z.string().min(1),           // key ring (D40): TOTP secrets, signing keys, refresh successors, sealed replies
  AUTH_ACCESS_TTL_SEC: z.coerce.number().int().min(60).max(600).default(600),          // spec §7.1: 10 min
  AUTH_SESSION_MAX_DAYS: z.coerce.number().int().min(1).max(30).default(30),           // spec §7.1: 30 days absolute
  AUTH_REFRESH_TOLERANCE_SEC: z.coerce.number().int().min(0).max(10).default(10),      // spec §7.1 "tolerans kuralı": 10 s
  AUTH_CHALLENGE_TTL_SEC: z.coerce.number().int().min(60).max(300).default(300),       // spec §7.1: 5 min, single use
  AUTH_CHALLENGE_MAX_ATTEMPTS: z.coerce.number().int().min(1).max(10).default(5),
  AUTH_BCRYPT_COST: z.coerce.number().int().min(12).max(15).default(12),               // spec §7.1: cost 12
  AUTH_LOCKOUT_THRESHOLD: z.coerce.number().int().min(3).max(20).default(5),
  AUTH_LOCKOUT_MINUTES: z.coerce.number().int().min(1).max(1440).default(15),
  AUTH_LOGIN_RATE_PER_MIN: z.coerce.number().int().min(1).max(60).default(5),          // per normalised e-mail (spec: per principal)
  AUTH_LOGIN_RATE_BLOCK_MIN: z.coerce.number().int().min(1).max(60).default(5),
  AUTH_STEP_UP_RATE_PER_MIN: z.coerce.number().int().min(1).max(30).default(5),        // per session
  AUTH_KEY_ROTATION_DAYS: z.coerce.number().int().min(1).max(365).default(30),
  AUTH_KEY_PUBLISH_LEAD_SEC: z.coerce.number().int().min(120).max(3600).default(300),  // a NEXT key is in the JWKS this long before it signs
  AUTH_SELF_TEST_INTERVAL_MS: z.coerce.number().int().min(1000).max(60000).default(5000),
  AUTH_TOTP_ISSUER: z.string().min(1).max(60).default('Jeeta v2'),
});
export type AuthEnv = z.output<typeof AuthEnvSchema>;
```

`v2/deploy/env/auth.env.example` (fitness rule 10: the `AuthEnvSchema` keys minus the three `*_FILE` keys compose sets in `environment:`, Task 21):

```dotenv
# v2/deploy/env/auth.env.example — the keys of AuthEnvSchema (contracts §6.1(a)) minus the three *_FILE keys compose
# sets in `environment:` (NATS_NKEY_SEED_FILE, DATABASE_URL_FILE, AUTH_SECRET_KEYS_FILE; contracts §9.5).
# Copy to deploy/env/auth.env on the machine. No secret ever goes in this file (spec T18). Every key has a value:
# compose passes an empty `KEY=` as an empty string, which the schema refuses (SERVICE_INSTANCE is min(1)).
NODE_ENV=production
LOG_LEVEL=info
APP_VERSION=0.0.0-dev
SERVICE_INSTANCE=auth-1
TENANT_ID=01900000-0000-7000-8000-000000000001
HTTP_HOST=0.0.0.0
HTTP_PORT=4110
NATS_URL=nats://nats:4222
DB_POOL_MAX=5
AUTH_JWT_ISSUER=jeeta-v2-auth
AUTH_JWT_AUDIENCE=jeeta-v2
AUTH_ACCESS_TTL_SEC=600
AUTH_SESSION_MAX_DAYS=30
AUTH_REFRESH_TOLERANCE_SEC=10
AUTH_CHALLENGE_TTL_SEC=300
AUTH_CHALLENGE_MAX_ATTEMPTS=5
AUTH_BCRYPT_COST=12
AUTH_LOCKOUT_THRESHOLD=5
AUTH_LOCKOUT_MINUTES=15
AUTH_LOGIN_RATE_PER_MIN=5
AUTH_LOGIN_RATE_BLOCK_MIN=5
AUTH_STEP_UP_RATE_PER_MIN=5
AUTH_KEY_ROTATION_DAYS=30
AUTH_KEY_PUBLISH_LEAD_SEC=300
AUTH_SELF_TEST_INTERVAL_MS=5000
AUTH_TOTP_ISSUER=Jeeta v2
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/composition/health-checks test/arch`   Expected: PASS, 21 tests (health checks 11, architecture 10). Then `pnpm --filter @jeeta/auth exec tsc -p tsconfig.json`, `pnpm lint` and `pnpm arch` exit 0 (`pnpm arch` ends with `no dependency violations found`).

Negative control for the architecture test (run it once, then revert): append `export const leak = process.env['X'];` to `src/domain/lockout.ts` and run `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs test/arch` — expected FAIL in `rule 2` and in `process.env is read only in composition/`; `git checkout services/auth/src/domain/lockout.ts` and the suite passes again.

- [ ] **Step 5: Commit**

```bash
git add services/auth/src/composition services/auth/src/adapters/inbound/schedule services/auth/test/arch deploy/env/auth.env.example
git commit -m "feat(v2-auth): auth heartbeat checks, supervised tickers, env schema and the architecture test"
```

---

### Task 20: The composition root, the process entry and the end-to-end test

Spec §6.1 ("`composition/` bağlar; başka hiçbir yer bağlamaz"), §6.4 (composition order: bus started, never awaited; the watchdog over every loop and both connections; graceful shutdown 20 s), §7.1 (the whole login → 2FA → session → refresh → step-up → logout life, JWKS in KV, `metaRiskAccepted` in `v2-control`, `session-revoked` to the gateway), §9.2 (1 s heartbeat), §13.1 (component tests against real PostgreSQL and NATS, failing when they are missing); contracts §3.5 "Composition order", §6.1(c)–(f), §9.3, D76, D102. The test plays the gateway (its nkey, its subjects, its KV reads, its durable `gateway--auth`) and the monitor (heartbeats).

**Files:**
- Create: `v2/services/auth/src/composition/use-cases.ts`, `v2/services/auth/src/composition/wiring.ts`, `v2/services/auth/src/composition/main.ts`
- Test: `v2/services/auth/test/component/auth.component.spec.ts`

**Interfaces:**
- Consumes: every adapter of Tasks 3–8 and 16; `serveAuth`, `InFlightLimit` (Task 18); `defineAuthChecks`, `startAuthTickers`, `AuthEnvSchema` (Task 19); `runSeedCommand` (Task 17); from plan 01b: `createNatsBus`, `HeartbeatPublisher`, `OutboxRelay`, `BusCommandClient` (`@jeeta/bus-nats`), `PrismaUnitOfWork`, `PgOutboxStore`, `OutboxEventSink`, `PgAuditLog`, `PgConsumedEvents`, `PgProcessedCommands`, `PgExclusiveLock`, `pgPing`, `probeFreshPg` (`@jeeta/persistence-pg`), `createLogger`, `GracefulShutdown`, `HealthRegistry`, `ClockStepDetector`, `registerStandardChecks`, `ProcessWatchdog`, `PlatformModule.forRoot`, `MetricsRegistry`, `bootstrapService`, `loadConfig`, `readSecretFile`, `readSecretFileBytes`, `runWithContext` (`@jeeta/platform`); `createSecretBox`, `parseKeyRing` (`@jeeta/crypto`); from `@jeeta/test-kit`: `requireDocker`, `startPostgres`, `createTestSchema` (plan 01a) and `startNats(opts?: { provision?: boolean }): Promise<NatsContainer>` (plan 01b; `seeds` per NATS user, topology provisioned); `createTokenVerifier`, `StaticJwksSource` (`@jeeta/auth-client`).
- Produces:
  - `buildAuthUseCases(core: AuthCore): AllAuthUseCases` (`AuthUseCases` plus `rotateKeys`, `publishJwks`, `publishControl`, `selfTest`, `prune`, `expire`)
  - `authPolicyOf(c: AuthEnv): AuthPolicy`; `interface AuthAppOverrides { clock?; scheduler?; ids?; bus?; logger?; prismaSchema? }`; `interface AuthApp { config; logger; registry; bus; prisma; shutdown; watchdog; useCases; appModule; start(): Promise<void>; stop(): Promise<void> }`; `configureAuthApp(config: AuthEnv, overrides?: AuthAppOverrides): AuthApp`
  - `node dist/composition/main.js` — the auth process (HTTP `/health/live`, `/health/ready`, `/metrics` on `HTTP_PORT` 4110)
  - for plan 04's console smoke (shapes unchanged): the built `dist/composition/main.js` and `dist/composition/seed-operator.js up` run against a plain `postgresql://…/e2e_auth` URL read from `DATABASE_URL_FILE` and bind Prisma to `public` — `configureAuthApp(config)` and `runSeedCommand` without `prismaSchema` call `createPrismaClient(url, { max })` with no schema, and nothing parses a schema or `search_path` from the URL (C10, contracts §9.2, D82); `services/auth/node_modules/.bin/prisma migrate deploy --config prisma.config.ts` (the `migrate:up` script) reads `DATABASE_URL` (Task 6)

- [ ] **Step 1: Write the failing test**

`v2/services/auth/test/component/auth.component.spec.ts`:

```ts
// The end-to-end proof of plan 02 (spec §7.1, §10.1): the auth service in-process against a real PostgreSQL 16 (one schema
// for this suite, migrated with the service's own migrations) and a real NATS JetStream with the generated least-privilege
// users. The test plays the gateway (its nkey, its subjects, its KV reads) and the monitor (heartbeats). Fails, never
// skips, when Docker is missing (spec §13.1).
import 'reflect-metadata';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { randomBytes } from 'node:crypto';
import { NestFactory } from '@nestjs/core';
import { RealScheduler, RealSleeper, SystemClock, UuidV7Generator } from '@jeeta/kernel';
import {
  DEFAULT_TENANT_ID, HealthReadyResponseSchema, JwksDocumentSchema, MetaRiskAcceptedValueSchema, RISK_STATEMENT_VERSIONS, type Actor, type Heartbeat,
  type RpcRequest, type RpcSubject,
} from '@jeeta/contracts';
import { BusCommandClient, createNatsBus, type NatsMessageBus } from '@jeeta/bus-nats';
import { createTokenVerifier, StaticJwksSource } from '@jeeta/auth-client';
import { loadConfig } from '@jeeta/platform';
import { createTestSchema, requireDocker, startNats, startPostgres, type NatsContainer, type PgContainer, type TestSchema } from '@jeeta/test-kit';
import { generateTotpCode } from '../../src/adapters/outbound/crypto/totp';
import { AuthEnvSchema } from '../../src/composition/config';
import { runSeedCommand } from '../../src/composition/seed-operator';
import { configureAuthApp, type AuthApp } from '../../src/composition/wiring';

jest.setTimeout(180_000);

const SERVICE_DIR = resolve(__dirname, '../..');
const EMAIL = 'operator@example.com';
const PASSWORD = 'component test passphrase';
const ANON: Actor = { kind: 'system', id: 'gateway:anonymous' };
const silent = { debug: () => undefined, info: () => undefined, warn: () => undefined, error: () => undefined };
const clock = new SystemClock();
const ids = new UuidV7Generator(clock);

let pg: PgContainer;
let schema: TestSchema;
let nats: NatsContainer;
let app: AuthApp;
let gateway: NatsMessageBus;
let monitor: NatsMessageBus;
let client: BusCommandClient;
const dir = mkdtempSync(join(tmpdir(), 'jeeta-auth-component-'));
const secretFile = (name: string, content: string | Uint8Array): string => {
  const p = join(dir, name);
  writeFileSync(p, content, { mode: 0o400 });
  return p;
};
const busFor = (service: 'gateway' | 'monitor' | 'auth'): NatsMessageBus => {
  const bus = createNatsBus({ service, instance: `component:${service}`, servers: nats.url, nkeySeed: nats.seeds[service], tenantId: DEFAULT_TENANT_ID,
    clock, ids, scheduler: new RealScheduler(), logger: silent });
  bus.start();
  return bus;
};
const send = <S extends RpcSubject>(subject: S, data: RpcRequest<S>, actor: Actor = ANON, idempotencyKey: string | null = ids.next()) =>
  client.send(subject, data, { correlationId: ids.next(), causationId: null, actor, idempotencyKey });
async function eventually<T>(read: () => Promise<T | null | undefined>, ms = 15_000): Promise<T> {
  const end = Date.now() + ms;
  for (;;) {
    const v = await read().catch(() => null);
    if (v !== null && v !== undefined) return v;
    if (Date.now() > end) throw new Error('condition not reached in time');
    await new Promise((r) => setTimeout(r, 200));
  }
}

beforeAll(async () => {
  await requireDocker();
  pg = await startPostgres();
  schema = await createTestSchema(pg, { service: 'auth', serviceDir: SERVICE_DIR });
  nats = await startNats();
  const env = {
    NODE_ENV: 'test', LOG_LEVEL: 'error', HTTP_HOST: '127.0.0.1', NATS_URL: nats.url,
    NATS_NKEY_SEED_FILE: secretFile('nats_seed', nats.seeds.auth),
    DATABASE_URL_FILE: secretFile('database_url', schema.runtimeUrl),
    AUTH_SECRET_KEYS_FILE: secretFile('secret_keys', `k1:${randomBytes(32).toString('base64')}`),
    AUTH_SELF_TEST_INTERVAL_MS: '1000',
    AUTH_SEED_OPERATOR_EMAIL: EMAIL,
    AUTH_SEED_OPERATOR_PASSWORD_FILE: secretFile('seed_password', PASSWORD),
  };
  expect(await runSeedCommand('up', env, () => undefined, { prismaSchema: schema.schema })).toBe(0);
  app = configureAuthApp(loadConfig(AuthEnvSchema, env), { prismaSchema: schema.schema });
  await app.start();
  // Requests are answered COMMON_DB_UNAVAILABLE until the first auth.db sample is `up` (D228; the guard of Task 18).
  await eventually(() => Promise.resolve(app.registry.stateOf('auth.db') === 'up' ? true : null), 30_000);
  gateway = busFor('gateway');
  monitor = busFor('monitor');
  await gateway.firstConnect();
  await monitor.firstConnect();
  client = new BusCommandClient(gateway, { tenantId: DEFAULT_TENANT_ID, ids, clock, sleeper: new RealSleeper() });
});

afterAll(async () => {
  await app?.stop();
  await gateway?.close();
  await monitor?.close();
  await schema?.drop();
  await nats?.stop();
  await pg?.stop();
});

describe('auth service end to end (real PostgreSQL + NATS)', () => {
  let secret = '';
  let backupCodes: string[] = [];
  let accessToken = '';
  let refreshToken = '';
  let sessionId = '';
  let operatorId = '';

  it('publishes its JWKS to v2-auth-jwks, readable by the gateway only (D102)', async () => {
    // 75 s: createNatsBus().start() is never awaited (D76), so the first auth.key-rotation run (at start) may find the bus
    // still connecting; its failed put is retried by the next run 60 s later (D238).
    const entry = await eventually(() => gateway.kvGet('v2-auth-jwks', 'jwks'), 75_000);
    const doc = JwksDocumentSchema.parse(JSON.parse(entry.value));
    expect(doc.keys.some((k) => k.kid === doc.activeKid)).toBe(true);
    const intruder = busFor('auth');
    await intruder.firstConnect();
    const read = await intruder.kvGet('v2-auth-jwks', 'jwks').then((e) => e, () => 'refused' as const);
    await intruder.close();
    expect(read === 'refused' || read === null).toBe(true);
  });

  it('first login: password → TOTP_ENROLMENT challenge → enrol → enable (no session)', async () => {
    const login = await send('v2.auth.cmd.login', { email: EMAIL, password: PASSWORD, userAgent: 'component' });
    expect(login.ok && login.value.next).toBe('TOTP_ENROLMENT');
    if (!login.ok) return;
    const enrol = await send('v2.auth.cmd.totp-enrol', { via: 'challenge', challengeToken: login.value.challengeToken });
    if (!enrol.ok) throw new Error(enrol.error.code);
    secret = enrol.value.secretBase32;
    expect(enrol.value.qrSvg.startsWith('<svg')).toBe(true);
    const enable = await send('v2.auth.cmd.totp-enable', { via: 'challenge', challengeToken: login.value.challengeToken, code: generateTotpCode(secret, Date.now()) });
    if (!enable.ok) throw new Error(enable.error.code);
    expect(enable.value.revokedSessions).toBe(0);
    backupCodes = enable.value.backupCodes;
  });

  it('second login with a backup code issues a session; the access token verifies with @jeeta/auth-client', async () => {
    const login = await send('v2.auth.cmd.login', { email: EMAIL, password: PASSWORD, userAgent: null });
    if (!login.ok || login.value.next !== 'TOTP') throw new Error('expected a TOTP challenge');
    const done = await send('v2.auth.cmd.complete-2fa', { method: 'BACKUP_CODE', challengeToken: login.value.challengeToken, backupCode: backupCodes[0]!, userAgent: null });
    if (!done.ok) throw new Error(done.error.code);
    ({ accessToken, refreshToken } = done.value);
    sessionId = done.value.session.sessionId;
    operatorId = done.value.operator.id;
    const jwks = JwksDocumentSchema.parse(JSON.parse((await eventually(() => gateway.kvGet('v2-auth-jwks', 'jwks'))).value));
    const verified = await createTokenVerifier({ jwks: new StaticJwksSource(jwks), issuer: 'jeeta-v2-auth', audience: 'jeeta-v2', clock }).verify(accessToken);
    expect(verified.ok && verified.value.actor).toEqual({ kind: 'operator', id: operatorId, stepUpAt: 0 });
    const me = await send('v2.auth.q.me', { sessionId }, { kind: 'operator', id: operatorId, stepUpAt: 0 }, null);
    expect(me.ok && me.value.operator).toMatchObject({ id: operatorId, twoFactorEnabled: true });
  });

  it('a step-up-flagged command without a fresh step-up is refused by the responder (spec §7.1, contracts §2.3 rule 5)', async () => {
    const data = { item: 'META_TERMS_PHONE_CHANNELS' as const, statementVersion: RISK_STATEMENT_VERSIONS.META_TERMS_PHONE_CHANNELS, statementSha256: 'b'.repeat(64) };
    const never = await send('v2.auth.cmd.record-risk-acceptance', data, { kind: 'operator', id: operatorId, stepUpAt: 0 });
    expect(!never.ok && never.error.code).toBe('STEP_UP_REQUIRED');
    // 306 s old: past STEP_UP_MAX_AGE_SEC (300) + STEP_UP_RESPONDER_TOLERANCE_SEC (5)
    const stale = await send('v2.auth.cmd.record-risk-acceptance', data, { kind: 'operator', id: operatorId, stepUpAt: Math.floor(Date.now() / 1000) - 306 });
    expect(!stale.ok && stale.error.code).toBe('STEP_UP_REQUIRED');
  });

  it('step-up → a token with a fresh stepUpAt → the risk acceptance is recorded and v2-control.metaRiskAccepted appears', async () => {
    const stepUp = await send('v2.auth.cmd.step-up', { sessionId, code: generateTotpCode(secret, Date.now() + 30_000) }, { kind: 'operator', id: operatorId, stepUpAt: 0 });
    if (!stepUp.ok) throw new Error(stepUp.error.code);
    const jwks = JwksDocumentSchema.parse(JSON.parse((await eventually(() => gateway.kvGet('v2-auth-jwks', 'jwks'))).value));
    const v = await createTokenVerifier({ jwks: new StaticJwksSource(jwks), issuer: 'jeeta-v2-auth', audience: 'jeeta-v2', clock }).verify(stepUp.value.accessToken);
    if (!v.ok) throw new Error(v.error.code);
    expect(Math.abs(v.value.claims.stepUpAt - Math.floor(Date.now() / 1000))).toBeLessThan(10);
    const accepted = await send('v2.auth.cmd.record-risk-acceptance', { item: 'META_TERMS_PHONE_CHANNELS', statementVersion: '2026-10-02', statementSha256: 'b'.repeat(64) },
      v.value.actor);
    if (!accepted.ok) throw new Error(accepted.error.code);
    const kv = await eventually(() => gateway.kvGet('v2-control', 'metaRiskAccepted'));
    expect(MetaRiskAcceptedValueSchema.parse(JSON.parse(kv.value))).toMatchObject({ acceptanceId: accepted.value.id, operatorId });
  });

  it('refresh rotates; the same old token within 10 s (new key) gets the same successor; the same key replays the stored reply', async () => {
    const first = await send('v2.auth.cmd.refresh', { refreshToken, userAgent: null }, ANON, 'refresh-key-1');
    if (!first.ok) throw new Error(first.error.code);
    expect(first.value.refreshToken).not.toBe(refreshToken);
    const tolerance = await send('v2.auth.cmd.refresh', { refreshToken, userAgent: null }, ANON, 'refresh-key-2');
    expect(tolerance.ok && tolerance.value.refreshToken).toBe(first.value.refreshToken);
    const replay = await send('v2.auth.cmd.refresh', { refreshToken, userAgent: null }, ANON, 'refresh-key-1');
    expect(replay).toEqual(first);
    refreshToken = first.value.refreshToken;
  });

  it('logout revokes the session, session-revoked reaches the gateway--auth durable, revoked-sessions lists it', async () => {
    const seen: string[] = [];
    const sub = await gateway.consume('gateway--auth', (event) => {
      if (event.type === 'auth.session-revoked') seen.push((event.data as { sessionId: string }).sessionId);
      return Promise.resolve();
    });
    const since = new Date(Date.now() - 60_000).toISOString();
    const out = await send('v2.auth.cmd.logout', { refreshToken, sessionId: null });
    expect(out.ok && out.value.revoked).toBe(true);
    await eventually(() => Promise.resolve(seen.includes(sessionId) ? true : null));
    await sub.stop();
    const revoked = await send('v2.auth.q.revoked-sessions', { since }, { kind: 'system', id: 'gateway:revocation' }, null);
    expect(revoked.ok && revoked.value.sessions.map((s) => [s.sessionId, s.reason])).toContainEqual([sessionId, 'LOGOUT']);
    const after = await send('v2.auth.cmd.refresh', { refreshToken, userAgent: null });
    expect(!after.ok && after.error.code).toBe('AUTH_SESSION_REVOKED');
  });

  it('beats every second on v2.sys.hb.auth with db, bus, outbox, signing, sessions, retention and control checks', async () => {
    const beats: Heartbeat[] = [];
    const sub = await monitor.subscribeHeartbeats((hb) => { if (hb.service === 'auth') beats.push(hb); });
    await eventually(() => Promise.resolve(beats.length >= 3 ? true : null), 10_000);
    await sub.stop();
    const last = beats.at(-1)!;
    expect(last.seq).toBeGreaterThan(beats[0]!.seq);
    const state = Object.fromEntries(last.checks.map((c) => [c.name, c.state]));
    expect(state).toMatchObject({ 'auth.db': 'up', 'auth.bus': 'up', 'auth.outbox': 'up', 'auth.clock-step': 'up', 'auth.signing': 'up',
      'auth.sessions': 'up', 'auth.retention': 'up', 'auth.control': 'up' });
    expect(last.checks.find((c) => c.name === 'auth.signing')?.metrics).toMatchObject({ keysLoaded: 1, jwksInSync: true });
    expect(app.registry.ready('test').status).toBe('ready');
  });

  it('serves GET /health/ready (200, ready; auth.db and auth.signing count) and GET /metrics on its HTTP edge (contracts §6.1(g))', async () => {
    const http = await NestFactory.create(app.appModule, { logger: false });
    await http.listen(0, '127.0.0.1');
    try {
      const base = await http.getUrl();
      const ready = await fetch(`${base}/health/ready`);
      expect(ready.status).toBe(200);
      const body = HealthReadyResponseSchema.parse(await ready.json());
      expect(body).toMatchObject({ service: 'auth', status: 'ready' });
      expect(body.checks.filter((c) => c.readiness).map((c) => c.name)).toEqual(expect.arrayContaining(['auth.db', 'auth.signing']));
      const metrics = await fetch(`${base}/metrics`);
      expect(metrics.status).toBe(200);
      expect(await metrics.text()).toContain('service="auth"');
    } finally {
      await http.close();
    }
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.contract.config.cjs --runInBand test/component`   Expected: FAIL with `Cannot find module '../../src/composition/wiring'`.

- [ ] **Step 3: Implement**

`v2/services/auth/src/composition/use-cases.ts`:

```ts
import type { AuthCore } from '../application/auth-core';
import { ChangePasswordUseCase } from '../application/use-cases/change-password.use-case';
import { CompleteTwoFactorUseCase } from '../application/use-cases/complete-two-factor.use-case';
import { DisableTotpUseCase } from '../application/use-cases/disable-totp.use-case';
import { EnableTotpUseCase } from '../application/use-cases/enable-totp.use-case';
import { EnrolTotpUseCase } from '../application/use-cases/enrol-totp.use-case';
import { ExpireSealedRepliesUseCase } from '../application/use-cases/expire-sealed-replies.use-case';
import { GetMeUseCase } from '../application/use-cases/get-me.use-case';
import { ListRevokedSessionsUseCase } from '../application/use-cases/list-revoked-sessions.use-case';
import { LoginUseCase } from '../application/use-cases/login.use-case';
import { LogoutUseCase } from '../application/use-cases/logout.use-case';
import { PruneUseCase } from '../application/use-cases/prune.use-case';
import { PublishControlUseCase } from '../application/use-cases/publish-control.use-case';
import { PublishJwksUseCase } from '../application/use-cases/publish-jwks.use-case';
import { RecordRiskAcceptanceUseCase } from '../application/use-cases/record-risk-acceptance.use-case';
import { RefreshSessionUseCase } from '../application/use-cases/refresh-session.use-case';
import { RotateSigningKeysUseCase } from '../application/use-cases/rotate-signing-keys.use-case';
import { RunSelfTestUseCase } from '../application/use-cases/run-self-test.use-case';
import { StepUpUseCase } from '../application/use-cases/step-up.use-case';
import type { AuthUseCases } from '../adapters/inbound/bus/auth-handlers';

export interface AllAuthUseCases extends AuthUseCases {
  rotateKeys: RotateSigningKeysUseCase;
  publishJwks: PublishJwksUseCase;
  publishControl: PublishControlUseCase;
  selfTest: RunSelfTestUseCase;
  prune: PruneUseCase;
  expire: ExpireSealedRepliesUseCase;
}

/** Every use case of contracts §6.1(e) over one AuthCore (the bus handlers' twelve plus the tickers' six). */
export function buildAuthUseCases(core: AuthCore): AllAuthUseCases {
  const publishJwks = new PublishJwksUseCase(core);
  const publishControl = new PublishControlUseCase(core);
  return {
    login: new LoginUseCase(core), complete2fa: new CompleteTwoFactorUseCase(core), refresh: new RefreshSessionUseCase(core),
    logout: new LogoutUseCase(core), stepUp: new StepUpUseCase(core), changePassword: new ChangePasswordUseCase(core),
    totpEnrol: new EnrolTotpUseCase(core), totpEnable: new EnableTotpUseCase(core), totpDisable: new DisableTotpUseCase(core),
    recordRiskAcceptance: new RecordRiskAcceptanceUseCase({ ...core, publishControl }), me: new GetMeUseCase(core),
    revokedSessions: new ListRevokedSessionsUseCase(core), rotateKeys: new RotateSigningKeysUseCase({ ...core, publishJwks }),
    publishJwks, publishControl, selfTest: new RunSelfTestUseCase(core), prune: new PruneUseCase(core), expire: new ExpireSealedRepliesUseCase(core),
  };
}
```

`v2/services/auth/src/composition/wiring.ts`:

```ts
import { hostname } from 'node:os';
import { Module, type Type } from '@nestjs/common';
import { RealScheduler, SystemClock, UuidV7Generator, type Clock, type IdGenerator, type Scheduler } from '@jeeta/kernel';
import { HEARTBEAT_INTERVAL_MS } from '@jeeta/contracts';
import type { BusSubscription, MessageBus } from '@jeeta/bus';
import { createNatsBus, HeartbeatPublisher, OutboxRelay, type NatsMessageBus } from '@jeeta/bus-nats';
import {
  OutboxEventSink, PgAuditLog, PgConsumedEvents, PgExclusiveLock, PgOutboxStore, PgProcessedCommands, pgPing, PrismaUnitOfWork, probeFreshPg,
} from '@jeeta/persistence-pg';
import {
  ClockStepDetector, createLogger, GracefulShutdown, HealthRegistry, MetricsRegistry, PlatformModule, ProcessWatchdog, readSecretFile,
  readSecretFileBytes, registerStandardChecks, runWithContext, type Logger,
} from '@jeeta/platform';
import { createSecretBox, parseKeyRing } from '@jeeta/crypto';
import type { AuthCore, AuthPolicy } from '../application/auth-core';
import { serveAuth } from '../adapters/inbound/bus/auth-handlers';
import { InFlightLimit } from '../adapters/inbound/bus/context';
import { startAuthTickers } from '../adapters/inbound/schedule/auth-tickers';
import { KvControlPublisher } from '../adapters/outbound/bus/kv-control-publisher.adapter';
import { KvJwksPublisher } from '../adapters/outbound/bus/kv-jwks-publisher.adapter';
import { BcryptPasswordHasher } from '../adapters/outbound/crypto/bcrypt-password-hasher.adapter';
import { CryptoOpaqueTokens } from '../adapters/outbound/crypto/opaque-tokens.adapter';
import { SecretBoxSealer } from '../adapters/outbound/crypto/secret-sealer.adapter';
import { Rfc6238Totp } from '../adapters/outbound/crypto/totp.adapter';
import { JoseTokenSigner } from '../adapters/outbound/jwt/jose-token-signer.adapter';
import { SlidingFailedLoginCounter } from '../adapters/outbound/memory/sliding-failed-login-counter.adapter';
import { SlidingWindowRateLimiter } from '../adapters/outbound/memory/sliding-window-rate-limiter.adapter';
import { PgChallengeRepository } from '../adapters/outbound/persistence/challenge.pg';
import { PgOperatorRepository } from '../adapters/outbound/persistence/operator.pg';
import { createPrismaClient, type PrismaClient } from '../adapters/outbound/persistence/prisma-client';
import { PgRefreshTokenRepository } from '../adapters/outbound/persistence/refresh-token.pg';
import { PgRiskAcceptanceRepository } from '../adapters/outbound/persistence/risk-acceptance.pg';
import { PgSessionRepository } from '../adapters/outbound/persistence/session.pg';
import { PgSigningKeyRepository } from '../adapters/outbound/persistence/signing-key.pg';
import { PgStoredReplyExpiry } from '../adapters/outbound/persistence/stored-reply-expiry.pg';
import { QrcodeSvgRenderer } from '../adapters/outbound/qr/qrcode-renderer.adapter';
import type { AuthEnv } from './config';
import { defineAuthChecks } from './health-checks';
import { buildAuthUseCases, type AllAuthUseCases } from './use-cases';

export interface AuthAppOverrides {
  clock?: Clock;
  scheduler?: Scheduler;
  ids?: IdGenerator;
  /** An InMemoryBus (component tests without NATS); default createNatsBus. */
  bus?: MessageBus;
  logger?: Logger;
  /** Binds the Prisma model queries to one schema (a test schema of createTestSchema; C10, D82); production uses the default. */
  prismaSchema?: string;
}

export interface AuthApp {
  readonly config: AuthEnv;
  readonly logger: Logger;
  readonly registry: HealthRegistry;
  readonly bus: MessageBus;
  readonly prisma: PrismaClient;
  readonly shutdown: GracefulShutdown;
  readonly watchdog: ProcessWatchdog;
  readonly useCases: AllAuthUseCases;
  /** The Nest module of the HTTP edge: /health/live, /health/ready, /metrics (PlatformModule). */
  readonly appModule: Type<unknown>;
  /** Serves the bus subjects and starts the relay, the tickers, the samplers and the 1 s heartbeat. */
  start(): Promise<void>;
  /** Stops everything start() started and closes the bus and the database (tests; main uses GracefulShutdown). */
  stop(): Promise<void>;
}

export const authPolicyOf = (c: AuthEnv): AuthPolicy => ({
  issuer: c.AUTH_JWT_ISSUER, audience: c.AUTH_JWT_AUDIENCE, accessTtlSec: c.AUTH_ACCESS_TTL_SEC, sessionMaxDays: c.AUTH_SESSION_MAX_DAYS,
  refreshToleranceSec: c.AUTH_REFRESH_TOLERANCE_SEC, challengeTtlSec: c.AUTH_CHALLENGE_TTL_SEC, challengeMaxAttempts: c.AUTH_CHALLENGE_MAX_ATTEMPTS,
  lockoutThreshold: c.AUTH_LOCKOUT_THRESHOLD, lockoutMinutes: c.AUTH_LOCKOUT_MINUTES, keyRotationDays: c.AUTH_KEY_ROTATION_DAYS,
  keyPublishLeadSec: c.AUTH_KEY_PUBLISH_LEAD_SEC, totpIssuer: c.AUTH_TOTP_ISSUER,
});

/** The composition root of auth (spec §6.1; contracts §3.5 "Composition order", §9.3): the only place that binds ports
 *  to adapters. Used by main.ts and by the component test. */
export function configureAuthApp(config: AuthEnv, overrides: AuthAppOverrides = {}): AuthApp {
  const logger = overrides.logger ?? createLogger({ service: 'auth', version: config.APP_VERSION, level: config.LOG_LEVEL });
  const clock = overrides.clock ?? new SystemClock();
  const scheduler = overrides.scheduler ?? new RealScheduler();
  const ids = overrides.ids ?? new UuidV7Generator(clock);
  const instance = config.SERVICE_INSTANCE ?? `${hostname()}:${process.pid}`;
  const tenantId = config.TENANT_ID;
  const shutdown = new GracefulShutdown({ service: 'auth', logger });
  const clockStep = new ClockStepDetector({ clock, scheduler });
  const registry = new HealthRegistry({ service: 'auth', clock, scheduler, clockStep });

  const databaseUrl = readSecretFile(config.DATABASE_URL_FILE);
  const prisma = createPrismaClient(databaseUrl, { max: config.DB_POOL_MAX, ...(overrides.prismaSchema === undefined ? {} : { schema: overrides.prismaSchema }) });
  let nats: NatsMessageBus | null = null;
  if (!overrides.bus) {
    nats = createNatsBus({ service: 'auth', instance, servers: config.NATS_URL, nkeySeed: readSecretFileBytes(config.NATS_NKEY_SEED_FILE),
      tenantId, clock, ids, scheduler, logger, runInContext: (ctx, fn) => runWithContext(ctx, fn) });
    nats.start();                                                               // never awaited (D76)
  }
  const bus: MessageBus = overrides.bus ?? (nats as NatsMessageBus);

  const outboxStore = new PgOutboxStore(prisma);
  const { dbUp } = registerStandardChecks({ service: 'auth', registry, clockStep, bus, db: { ping: (t) => pgPing(prisma, t) },
    outbox: { stats: () => outboxStore.stats(clock.wallNow()) } });
  const relay = new OutboxRelay({ store: outboxStore, bus, clock, scheduler, logger });
  const sealer = new SecretBoxSealer(createSecretBox(parseKeyRing(readSecretFile(config.AUTH_SECRET_KEYS_FILE))));
  const signer = new JoseTokenSigner({ sealer, tenantId, clock, issuer: config.AUTH_JWT_ISSUER, audience: config.AUTH_JWT_AUDIENCE });
  const processed = new PgProcessedCommands(prisma);
  const core: AuthCore = {
    tenantId, policy: authPolicyOf(config), clock, ids,
    uow: new PrismaUnitOfWork(prisma, { consumed: new PgConsumedEvents(prisma), processed, clock }),
    events: new OutboxEventSink(outboxStore, { onAppended: () => relay.wake() }),
    audit: new PgAuditLog(prisma), lock: new PgExclusiveLock(prisma, { logger }), processed,
    operators: new PgOperatorRepository(prisma, tenantId), challenges: new PgChallengeRepository(prisma, tenantId),
    sessions: new PgSessionRepository(prisma, tenantId), refreshTokens: new PgRefreshTokenRepository(prisma, tenantId),
    signingKeys: new PgSigningKeyRepository(prisma), risks: new PgRiskAcceptanceRepository(prisma), storedReplies: new PgStoredReplyExpiry(prisma),
    hasher: new BcryptPasswordHasher(config.AUTH_BCRYPT_COST), totp: new Rfc6238Totp(), signer, sealer,
    jwks: new KvJwksPublisher(bus), control: new KvControlPublisher(bus), qr: new QrcodeSvgRenderer(), tokens: new CryptoOpaqueTokens(),
    loginLimiter: new SlidingWindowRateLimiter({ limit: config.AUTH_LOGIN_RATE_PER_MIN, windowMs: 60_000, blockMs: config.AUTH_LOGIN_RATE_BLOCK_MIN * 60_000 }),
    stepUpLimiter: new SlidingWindowRateLimiter({ limit: config.AUTH_STEP_UP_RATE_PER_MIN, windowMs: 60_000, blockMs: 60_000 }),
    failedLogins: new SlidingFailedLoginCounter(),
  };
  const useCases = buildAuthUseCases(core);
  defineAuthChecks(registry, {
    clock, startedAtMs: clock.monotonicMs(), selfTestIntervalMs: config.AUTH_SELF_TEST_INTERVAL_MS, signer, selfTest: useCases.selfTest,
    jwks: useCases.publishJwks, control: useCases.publishControl, prune: useCases.prune,
    sessions: async () => ({ activeSessions: await core.sessions.countActive(tenantId, clock.wallNow()),
      failedLogins5m: core.failedLogins.countSince(clock.monotonicMs() - 300_000) }),
  });

  const watchdog = new ProcessWatchdog({ logger, clock, scheduler, shutdown });
  watchdog.registerLoop({ name: 'outbox-relay', cadenceMs: 1_000, lastProgressMs: () => relay.lastProgressMs(), hasPendingWork: () => relay.hasPendingWork(), rebuild: () => relay.restart() });
  if (nats) {
    const natsBus = nats;
    watchdog.registerDependency({ name: 'nats', connected: () => natsBus.status().connected, probeFresh: (t) => natsBus.probeFreshConnection(t) });
  }
  watchdog.registerDependency({ name: 'postgres', connected: () => registry.stateOf('auth.db') === 'up', probeFresh: (t) => probeFreshPg(databaseUrl, t) });
  const startedAt = clock.wallNow();
  const heartbeat = new HeartbeatPublisher({ bus, checks: () => registry.evaluateAll(), service: 'auth', instance, version: config.APP_VERSION, startedAt, clock, scheduler });
  watchdog.registerLoop({ name: 'heartbeat', cadenceMs: HEARTBEAT_INTERVAL_MS, lastProgressMs: () => heartbeat.lastProgressMs(), hasPendingWork: () => true, rebuild: () => heartbeat.restart() });

  const platform = PlatformModule.forRoot({ service: 'auth', version: config.APP_VERSION, startedAt, registry, metrics: new MetricsRegistry('auth'), watchdog });
  @Module({ imports: [platform] })
  class AuthAppModule {}

  // Every request holds a transaction connection and may read through a second one: keep two of the pool free (Task 18).
  const inFlight = new InFlightLimit(Math.max(1, config.DB_POOL_MAX - 2));
  let subscriptions: BusSubscription[] = [];
  let tickers: { stop(): Promise<void> } | null = null;
  const start = async (): Promise<void> => {
    clockStep.start();
    registry.start();
    subscriptions = await serveAuth(bus, useCases, dbUp, inFlight);
    relay.start();
    tickers = startAuthTickers({ tenantId, clock, ids, scheduler, logger, watchdog, selfTestIntervalMs: config.AUTH_SELF_TEST_INTERVAL_MS,
      selfTest: useCases.selfTest, rotate: useCases.rotateKeys, publishControl: useCases.publishControl, expire: useCases.expire, prune: useCases.prune });
    heartbeat.start();
    shutdown.register({ name: 'bus-intake', phase: 'stop-intake', run: async () => { await Promise.all(subscriptions.map((s) => s.stop())); } });
    shutdown.register({ name: 'workers', phase: 'drain', run: async () => { heartbeat.stop(); await tickers?.stop(); await relay.stop(); await registry.stop(); clockStep.stop(); } });
    shutdown.register({ name: 'connections', phase: 'close', run: async () => { await bus.close(); await prisma.$disconnect(); } });
  };
  const stop = async (): Promise<void> => {
    await Promise.all(subscriptions.map((s) => s.stop()));
    heartbeat.stop();
    await tickers?.stop();
    await relay.stop();
    await registry.stop();
    clockStep.stop();
    await bus.close();
    await prisma.$disconnect();
  };
  return { config, logger, registry, bus, prisma, shutdown, watchdog, useCases, appModule: AuthAppModule, start, stop };
}
```

`v2/services/auth/src/composition/main.ts`:

```ts
import 'reflect-metadata';
import { bootstrapService, loadConfig } from '@jeeta/platform';
import { AuthEnvSchema } from './config';
import { configureAuthApp } from './wiring';

/** auth's process entry (spec §7.1). Migrations and the first-operator seed are NOT run here: they are the one-shot
 *  auth-migrate step (spec §11.2, D116). SIGTERM → GracefulShutdown with the 20 s budget (spec §6.4). */
async function main(): Promise<void> {
  const config = loadConfig(AuthEnvSchema);
  const app = configureAuthApp(config);
  await app.start();
  await bootstrapService({ service: 'auth', appModule: app.appModule, host: config.HTTP_HOST, port: config.HTTP_PORT,
    logger: app.logger, shutdown: app.shutdown, watchdog: app.watchdog });
}

main().catch((e: unknown) => {
  console.error(e instanceof Error ? `${e.name}: ${e.message}` : 'auth failed to start');
  process.exit(1);
});
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.contract.config.cjs --runInBand test/component`   Expected: PASS, 9 tests, in under 4 minutes (the first run pulls the pinned `postgres` and `nats` images). With Docker stopped the suite FAILS in `requireDocker` (spec §13.1), it never skips.

Then the package's two lanes and the gates: `pnpm --filter @jeeta/auth test` (every unit suite, the architecture test included) and `pnpm --filter @jeeta/auth test:contract` (the repository suites on both sides, the schema and seed suites, this component test) pass; `pnpm build`, `pnpm typecheck`, `pnpm lint` and `pnpm arch` exit 0.

If the first test fails with `refused` never reached because the auth user CAN read `v2-auth-jwks`, the generated NATS permissions of plan 01b disagree with D102 (only the gateway reads the JWKS bucket): fix the publisher table in `docs/v2/contracts.md` §5 and regenerate, never this test.

- [ ] **Step 5: Commit**

```bash
git add services/auth/src/composition services/auth/test/component
git commit -m "feat(v2-auth): composition root, process entry and the end-to-end test on PostgreSQL and NATS"
```

---

### Task 21: Images and the compose entries

Spec §12.1 (one compose project; one-shot migrate steps before the services), §11.2 (migrations run as a separate one-shot step, never at process start), §6.4 (stop budget), §9.7 (5 × 20 MB logs), §10.2 and T18 (secrets are 0400 files owned by the service user); contracts §9.5 (the template, followed literally: uid 10110, port 4110, `stop_grace_period` 25 s = `SHUTDOWN_BUDGET_MS.auth` 20 s + `STOP_GRACE_EXTRA_MS` 5 s), §9.6 (images by digest), §11 b.10 (the proven Dockerfile), C8, D116. The two `image:` lines keep the §9.5 template's `ghcr.io/<owner>/jeeta-v2-<svc>@sha256:<digest>` form character for character, exactly as the document's own `mail` example: the release job and `update.sh` of plan 10 own the real owner and digests (§9.6), and `docker compose config` accepts the line as it is.

**Files:**
- Create: `v2/services/auth/Dockerfile`
- Modify: `v2/deploy/compose/compose.yaml` (plan 01b's file: the `auth` and `auth-migrate` services, four secrets)

**Interfaces:**
- Consumes: the workspace's `pnpm deploy` set-up and `.dockerignore` (plans 01a–01c); `services/auth/package.json` `files` (`dist`, `prisma`, `prisma.config.ts`, Task 1); `postgres` and `nats-provision` services of `compose.yaml` (plan 01b); `deploy/env/auth.env.example` (Task 19), `deploy/env/auth-migrate.env.example` (Task 17).
- Produces: image targets `runtime` (`node dist/composition/main.js`, port 4110) and `migrate` (`prisma migrate deploy`, then `node dist/composition/seed-operator.js up`); compose services `auth` and `auth-migrate`; secrets `auth_nats_seed`, `auth_database_url`, `auth_secret_keys`, `auth_seed_operator_password` (host files under `/etc/jeeta/secrets/auth/`, owned by uid 10110, mode 0400).

- [ ] **Step 1: Run the build and see it fail**

Run (from `v2/`): `docker build -f services/auth/Dockerfile --target runtime -t jeeta-v2/auth:local .`   Expected: exit 1, the error names `services/auth/Dockerfile: no such file or directory`.

- [ ] **Step 2: Write the Dockerfile**

`v2/services/auth/Dockerfile`:

```dockerfile
# syntax=docker/dockerfile:1
# Build from the v2 root:
#   docker build -f services/auth/Dockerfile --target runtime -t jeeta-v2/auth:local .
#   docker build -f services/auth/Dockerfile --target migrate -t jeeta-v2/auth-migrate:local .
# The proven shape of contracts §11 b.10, with three changes: the base image is pinned by digest; the whole workspace is
# copied before the install (a frozen install needs every workspace package.json, and the set grows plan by plan); and
# only auth and its libraries are built (another service's Prisma client is not generated in this image).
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
 && pnpm --filter @jeeta/auth exec prisma generate --config prisma.config.ts \
 && pnpm exec tsc -b services/auth/tsconfig.build.json \
 && pnpm --filter @jeeta/auth --prod deploy /out \
 && pnpm --filter @jeeta/auth deploy /out-migrate

FROM ${NODE_IMAGE} AS runtime
ENV NODE_ENV=production
WORKDIR /app
COPY --from=build --chown=node:node /out ./
USER node
EXPOSE 4110
# exec form: node is PID 1 and receives SIGTERM itself (GracefulShutdown exits 0, spec §6.4)
CMD ["node", "dist/composition/main.js"]

# One-shot step (compose: auth-migrate, `service_completed_successfully` before auth): the migrations, then the
# first-operator seed (D116). A failing seed fails the step, so compose never starts auth on a bad seed (spec §7.1).
FROM ${NODE_IMAGE} AS migrate
RUN apt-get update && apt-get install -y --no-install-recommends openssl && rm -rf /var/lib/apt/lists/*
ENV CHECKPOINT_DISABLE=1
WORKDIR /app
COPY --from=build --chown=node:node /out-migrate ./
USER node
CMD ["sh", "-c", "node_modules/.bin/prisma migrate deploy --config prisma.config.ts && node dist/composition/seed-operator.js up"]
```

- [ ] **Step 3: Add the compose entries**

In `v2/deploy/compose/compose.yaml`, append these two services at the end of the `services:` map (two-space indent, after the last service plan 01b wrote):

```yaml
  # ── auth (spec §7.1; contracts §9.5 template, uid 10110, port 4110, budget 20 s + 5 s) ─────────────────────────────
  auth:
    image: ghcr.io/<owner>/jeeta-v2-auth@sha256:<digest>          # §9.6; never a bare tag
    user: "10110:10110"
    read_only: true
    init: true
    restart: unless-stopped
    stop_grace_period: 25s                                        # SHUTDOWN_BUDGET_MS.auth + STOP_GRACE_EXTRA_MS
    env_file: ../env/auth.env                                     # keys = AuthEnvSchema minus the three below (fitness rule 10)
    environment:
      NATS_NKEY_SEED_FILE: /run/secrets/nats_seed
      DATABASE_URL_FILE: /run/secrets/database_url
      AUTH_SECRET_KEYS_FILE: /run/secrets/secret_keys
    secrets:
      - { source: auth_nats_seed, target: nats_seed }
      - { source: auth_database_url, target: database_url }
      - { source: auth_secret_keys, target: secret_keys }
    tmpfs: ["/tmp:size=64m,mode=1777"]
    networks: [jeeta-v2]
    ports: ["127.0.0.1:4110:4110"]
    logging: { driver: json-file, options: { max-size: 20m, max-file: "5" } }   # spec §9.7: 5 × 20 MB per service
    healthcheck:
      test: ["CMD", "node", "-e", "fetch('http://127.0.0.1:4110/health/live').then(r=>process.exit(r.ok?0:1),()=>process.exit(1))"]
      interval: 5s
      timeout: 3s
      retries: 3
      start_period: 30s
    depends_on:
      auth-migrate: { condition: service_completed_successfully }
      nats-provision: { condition: service_completed_successfully }
  auth-migrate:
    image: ghcr.io/<owner>/jeeta-v2-auth-migrate@sha256:<digest>  # the `migrate` target: migrations, then seed-operator up (D116)
    user: "10110:10110"
    read_only: true
    restart: "no"
    env_file: ../env/auth-migrate.env                             # C8: AUTH_SEED_OPERATOR_EMAIL lives only on the machine
    environment:
      DATABASE_URL_FILE: /run/secrets/database_url
      AUTH_SEED_OPERATOR_PASSWORD_FILE: /run/secrets/seed_operator_password
    secrets:
      - { source: auth_database_url, target: database_url }
      - { source: auth_seed_operator_password, target: seed_operator_password }
    networks: [jeeta-v2]
    logging: { driver: json-file, options: { max-size: 20m, max-file: "5" } }
    depends_on: { postgres: { condition: service_healthy } }
```

and append these four entries at the end of the top-level `secrets:` map (if plan 01b's file has no top-level `secrets:` key, add the line `secrets:` at the end of the file first):

```yaml
  # auth (contracts §9.5: host files owned by uid 10110, mode 0400)
  auth_nats_seed: { file: /etc/jeeta/secrets/auth/nats_seed }
  auth_database_url: { file: /etc/jeeta/secrets/auth/database_url }
  auth_secret_keys: { file: /etc/jeeta/secrets/auth/secret_keys }
  auth_seed_operator_password: { file: /etc/jeeta/secrets/auth/seed_operator_password }
```

- [ ] **Step 4: Build, validate and smoke-test**

Both targets build, and the runtime image loads its whole module graph (Prisma client, bcryptjs, qrcode, jose, every `@jeeta/*` library) before refusing a missing configuration:

```bash
docker build -f services/auth/Dockerfile --target runtime -t jeeta-v2/auth:local .
docker build -f services/auth/Dockerfile --target migrate -t jeeta-v2/auth-migrate:local .
docker run --rm jeeta-v2/auth:local; echo "exit=$?"
```

Expected: both builds end with `naming to docker.io/jeeta-v2/auth:local` / `naming to docker.io/jeeta-v2/auth-migrate:local` and `done`; the run prints one line starting `ConfigError:` that names `NATS_URL` (and no value), then `exit=1`.

The migrate image applies both migrations and the seed, and a second run changes nothing (the seed is idempotent, D116):

```bash
docker network create --label jeeta-v2-test=1 jeeta-v2-auth-smoke
docker run -d --name jeeta-v2-auth-smoke-db --label jeeta-v2-test=1 --network jeeta-v2-auth-smoke \
  -e POSTGRES_PASSWORD=smoke -e POSTGRES_DB=v2_auth \
  --health-cmd 'pg_isready -U postgres -d v2_auth' --health-interval 1s --health-timeout 2s --health-retries 30 \
  postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea
until [ "$(docker inspect -f '{{.State.Health.Status}}' jeeta-v2-auth-smoke-db)" = healthy ]; do sleep 1; done
SMOKE=$(mktemp -d)
printf 'postgresql://postgres:smoke@jeeta-v2-auth-smoke-db:5432/v2_auth' > "$SMOKE/database_url"
printf 'smoke test passphrase' > "$SMOKE/seed_operator_password"
chmod 0400 "$SMOKE/database_url" "$SMOKE/seed_operator_password"
for run in 1 2; do
  docker run --rm --read-only --network jeeta-v2-auth-smoke --user "$(id -u):$(id -g)" -v "$SMOKE:/run/secrets:ro" \
    -e DATABASE_URL_FILE=/run/secrets/database_url -e AUTH_SEED_OPERATOR_PASSWORD_FILE=/run/secrets/seed_operator_password \
    -e AUTH_SEED_OPERATOR_EMAIL=operator@example.com jeeta-v2/auth-migrate:local; echo "exit=$?"
done
docker exec jeeta-v2-auth-smoke-db psql -U postgres -d v2_auth -Atc 'SELECT count(*) FROM operators'
docker rm -f jeeta-v2-auth-smoke-db && docker network rm jeeta-v2-auth-smoke && rm -rf "$SMOKE"
```

Expected: run 1 prints `All migrations have been successfully applied.`, then `seed up: CREATED`, then `exit=0`; run 2 prints `No pending migrations to apply.`, then `seed up: UNCHANGED`, then `exit=0`; the count prints `1`. The run mirrors the compose entry exactly: `--read-only` like `read_only: true`, no `HOME` and no tmpfs like the §9.5 migrate template, and `--user` as the owner of the 0400 files (compose runs uid 10110 over files owned by 10110).

If run 1 instead fails with `EROFS` or `read-only file system` (Prisma writing a cache or engine file), the read-only migrate container needs a writable `/tmp` and `HOME`: add `tmpfs: ["/tmp:size=64m,mode=1777"]` and `HOME: /tmp` (under `environment:`) to the `auth-migrate` entry of Step 3, add `--tmpfs /tmp:size=64m,mode=1777 -e HOME=/tmp` to both `docker run` lines here and in Task 22 Step 3, rerun, and record the change for the document's owner as a Contract addition to §9.5 (the `<svc>-migrate` row's "Writable mounts" column) in the pull request of Task 22 Step 6.

The compose file validates with the auth entries (an `env_file` must exist for `config`, so the missing ones are copied from their templates and removed again):

```bash
CREATED=$(mktemp)
for f in deploy/env/*.env.example; do t="${f%.example}"; [ -e "$t" ] || { cp "$f" "$t"; echo "$t" >> "$CREATED"; }; done
docker compose -f deploy/compose/compose.yaml config --quiet && echo compose-ok
docker compose -f deploy/compose/compose.yaml config auth auth-migrate | grep -E '^ +(stop_grace_period|user|read_only|condition):'
xargs rm -f < "$CREATED"; rm -f "$CREATED"
```

Expected: `compose-ok`; the second command lists `condition: service_completed_successfully` (twice, under `auth`), `condition: service_healthy` (under `auth-migrate`), `read_only: true` (twice), `stop_grace_period: 25s` and `user: "10110:10110"` (twice). Then `pnpm arch:test` passes: plan 01c's rule 10 now finds the `auth` service in exactly one compose file and its three `environment:` keys complete `auth.env.example`; and `pnpm arch:test env-parity 2>&1 | grep 'SKIPPED (no config.ts): auth'` prints nothing (auth is checked, not skipped).

- [ ] **Step 5: Commit**

```bash
git add services/auth/Dockerfile deploy/compose/compose.yaml
git commit -m "feat(v2-auth): runtime and migrate images, auth and auth-migrate compose services"
```

---

### Task 22: Verification, and what this plan deliberately leaves out

Spec §13.1 (every lane green, nothing skipped), §11.2 (round trip and parity), the owner's two standing rules (reversible migrations and seeds; no AI trace in commits). Nothing new is written here; every command runs from `v2/` unless it says otherwise.

**Files:**
- none created; read-only checks over the branch `feat/v2-02-auth-service`

**Interfaces:**
- Consumes: everything of Tasks 1–21; from plan 01c — `v2/tools/arch/src/rules/deploy.ts` — `checkEnvParity(base: string, opts?: { strict?: boolean }): { checked: string[]; skipped: string[] }` (run by `env-parity.arch.spec.ts` under `pnpm arch:test`; each skipped service printed `SKIPPED (no config.ts): <svc>`; `strict` defaults to `envParityStrict(): boolean`, i.e. `ARCH_ENV_PARITY_STRICT=1`).
- Produces: the evidence below, and the list of contract additions for the document's owner.

- [ ] **Step 1: The workspace gates**

```bash
pnpm install --frozen-lockfile
pnpm check:catalog
pnpm contracts:check
pnpm generate
pnpm build
pnpm typecheck
pnpm lint
pnpm arch
pnpm arch:test
pnpm --filter @jeeta/auth test
pnpm --filter @jeeta/auth test:contract
```

Expected: every command exits 0; `pnpm arch` ends with `no dependency violations found`; `pnpm contracts:check` reports the generated package in sync with `docs/v2/contracts.md` (the `auth.control` row of Task 2 included); no test is skipped (`Tests:` lines show only `passed`).

Rule 10 now checks `auth` instead of passing over it (plan 01c's `checkEnvParity` prints `SKIPPED (no config.ts): <svc>` for every `SERVICE_NAMES` service without `services/<svc>/src/composition/config.ts`; contracts §3.9 row 10, plan 01c X11):

```bash
pnpm arch:test env-parity 2>&1 | grep 'SKIPPED (no config.ts): auth'
```

Expected: the command prints nothing (`grep` finds no line and exits 1 — here the non-zero exit is the pass). The `SKIPPED (no config.ts): …` lines of services whose plans have not run yet (`agent`, `conversation`, `gateway`, `mail`, `monitor`, `phone`) may still appear in the unfiltered output; `auth` is not among them. A printed `SKIPPED (no config.ts): auth` means `services/auth/src/composition/config.ts` (Task 19) is missing from the tree.

- [ ] **Step 2: The migration round trip and the parity gate, once more on the final tree**

```bash
docker run -d --name jeeta-v2-auth-rt --label jeeta-v2-test=1 -e POSTGRES_PASSWORD=rt -p 127.0.0.1::5432 \
  --health-cmd 'pg_isready -U postgres -d postgres' --health-interval 1s --health-timeout 2s --health-retries 30 \
  postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea
until [ "$(docker inspect -f '{{.State.Health.Status}}' jeeta-v2-auth-rt)" = healthy ]; do sleep 1; done
PGPORT=$(docker port jeeta-v2-auth-rt 5432/tcp | cut -d: -f2)
export ADMIN_DATABASE_URL="postgresql://postgres:rt@127.0.0.1:$PGPORT/postgres"
pnpm --filter @jeeta/auth exec jeeta-migration-roundtrip --service-dir . --url-env DATABASE_URL
docker exec jeeta-v2-auth-rt psql -U postgres -c 'CREATE DATABASE auth_dev' -c 'CREATE DATABASE auth_shadow'
cd services/auth
export DATABASE_URL="postgresql://postgres:rt@127.0.0.1:$PGPORT/auth_dev" SHADOW_DATABASE_URL="postgresql://postgres:rt@127.0.0.1:$PGPORT/auth_shadow"
pnpm run migrate:up && pnpm run migrate:down --all && pnpm run migrate:up
pnpm exec prisma migrate diff --config prisma.config.ts --from-migrations prisma/migrations --to-schema prisma/schema.prisma --exit-code
cd ../.. && docker rm -f jeeta-v2-auth-rt && unset DATABASE_URL SHADOW_DATABASE_URL ADMIN_DATABASE_URL
```

Expected: the round-trip tool's last line is `round trip OK for auth`; both `migrate:up` runs end with `All migrations have been successfully applied.`; `migrate:down --all` reverts `20261002000100_seed_default_tenant`, then `20261002000000_baseline`; the parity gate prints `No difference detected.` and exits 0. The operator seed's own up → down → up ran in `test/contracts/seed.pg.contract.spec.ts` inside Step 1.

- [ ] **Step 3: The images and the compose file, on the final tree**

```bash
docker build -f services/auth/Dockerfile --target runtime -t jeeta-v2/auth:local .
docker build -f services/auth/Dockerfile --target migrate -t jeeta-v2/auth-migrate:local .
docker run --rm jeeta-v2/auth:local; echo "exit=$?"
docker network create --label jeeta-v2-test=1 jeeta-v2-auth-smoke
docker run -d --name jeeta-v2-auth-smoke-db --label jeeta-v2-test=1 --network jeeta-v2-auth-smoke \
  -e POSTGRES_PASSWORD=smoke -e POSTGRES_DB=v2_auth \
  --health-cmd 'pg_isready -U postgres -d v2_auth' --health-interval 1s --health-timeout 2s --health-retries 30 \
  postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea
until [ "$(docker inspect -f '{{.State.Health.Status}}' jeeta-v2-auth-smoke-db)" = healthy ]; do sleep 1; done
SMOKE=$(mktemp -d)
printf 'postgresql://postgres:smoke@jeeta-v2-auth-smoke-db:5432/v2_auth' > "$SMOKE/database_url"
printf 'smoke test passphrase' > "$SMOKE/seed_operator_password"
chmod 0400 "$SMOKE/database_url" "$SMOKE/seed_operator_password"
for run in 1 2; do
  docker run --rm --read-only --network jeeta-v2-auth-smoke --user "$(id -u):$(id -g)" -v "$SMOKE:/run/secrets:ro" \
    -e DATABASE_URL_FILE=/run/secrets/database_url -e AUTH_SEED_OPERATOR_PASSWORD_FILE=/run/secrets/seed_operator_password \
    -e AUTH_SEED_OPERATOR_EMAIL=operator@example.com jeeta-v2/auth-migrate:local; echo "exit=$?"
done
docker rm -f jeeta-v2-auth-smoke-db && docker network rm jeeta-v2-auth-smoke && rm -rf "$SMOKE"
CREATED=$(mktemp)
for f in deploy/env/*.env.example; do t="${f%.example}"; [ -e "$t" ] || { cp "$f" "$t"; echo "$t" >> "$CREATED"; }; done
docker compose -f deploy/compose/compose.yaml config --quiet && echo compose-ok
xargs rm -f < "$CREATED"; rm -f "$CREATED"
```

Expected: both builds succeed; the bare runtime image prints a `ConfigError:` line naming `NATS_URL`, then `exit=1`; the migrate image prints `seed up: CREATED` then `exit=0` on run 1 and `seed up: UNCHANGED` then `exit=0` on run 2; the last block prints `compose-ok`. `docker ps -a --filter label=jeeta-v2-test=1` lists nothing afterwards.

- [ ] **Step 4: v1 untouched, no AI trace, no secret, no real person**

Run from the repository root:

```bash
git diff --stat main -- backend frontend desktop 'docker-compose*.yml' .github/workflows/ci.yml .github/workflows/deploy.yml .github/workflows/cutover.yml .github/workflows/release-desktop.yml
git log --format='%an <%ae>%n%B' main..HEAD | grep -ciE 'co-authored-by|anthropic|claude|generated with' || true
git diff main --name-only | grep -E '(^|/)\.env$|\.pem$|\.key$|(^|/)deploy/env/[^/]+\.env$' || true
git diff main -U0 -- v2 | grep -oE '[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[a-z]{2,}' | grep -vE '@(example\.com|example\.org|example\.net)$' | sort -u || true
```

Expected: the first command prints nothing (no v1 directory, none of v1's three compose files `docker-compose.yml`, `docker-compose.prod.yml`, `docker-compose.local-ai.yml`, and none of its four workflows changed — spec §5.2, B8); the second prints `0`; the third and fourth print nothing (no env file, key or certificate committed; every e-mail address in the diff is under `example.com`, `example.org` or `example.net`). Every commit's author and committer is the repository owner's own git identity.

- [ ] **Step 5: Deliberately not in this plan**

Each of these belongs to another plan; none of it is a gap of this one:

- Cookies, CSRF, the HTTP routes for login, 2FA, refresh, step-up and logout, the JWKS reader with the file fallback, the revocation set fed by `gateway--auth` and `v2.auth.q.revoked-sessions`, and the console's login, TOTP enrolment, step-up dialog, operator 2FA and Meta risk-acceptance screens → plan 04 (gateway + console). This plan's component test only plays the gateway.
- The reader of `v2-control.metaRiskAccepted` (the phone's risk-acceptance gate) → plan 05.
- The monitor's collection of `v2.sys.hb.auth`, its staleness rules and alerts on `auth.*` checks → plan 03.
- `node dist/composition/cli.js rewrap-secrets` (re-sealing the four sealed columns and the sealed replies after a key-ring change, audit `SECRETS_REWRAPPED`) and the key-rotation job → plan 14 (contracts §9.6).
- The release job, cosign signing, the real `<owner>` and digests in `compose.yaml`, `update.sh`, the host secret files under `/etc/jeeta/secrets/auth/` and the machine's `deploy/env/auth.env` / `auth-migrate.env` → plan 10.
- CI lanes: this plan adds none. Plan 01c's lanes run the root scripts, which reach `@jeeta/auth` through `pnpm -r`.
- Power-loss and clean-machine drills and the 72-hour soak → plan 14.

- [ ] **Step 6: Hand the contract additions to the document's owner**

C1 (Task 1) and C7 (Task 2) are already applied to `docs/v2/contracts.md` by this plan; C10 is already in the document (§9.2, D82, from plan 01b's B6), so the owner only confirms it. C2, C3, C4, C5, C6, C8, C9, C10, C11, C12 and C13 (section "Contract additions" at the top of this plan) describe shapes this plan implements and are merged into the document by its owner, in that order, each at the section it names (plus the §9.5 migrate-step addition of Task 21 Step 4, only if that contingency ran). Open the pull request from `feat/v2-02-auth-service` with a plain description (what the service does, the evidence of Steps 1–4, the list C1–C13) and no AI or tool attribution line.
