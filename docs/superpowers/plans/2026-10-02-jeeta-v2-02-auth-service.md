# Jeeta v2 Auth Service (02) Implementation Plan

> **Part 1 of 2** — Tasks 1–18. Every part repeats the plan header; execute the parts in order (part 1 first). The other parts are `2026-10-02-jeeta-v2-02-auth-service.md` and `2026-10-02-jeeta-v2-02-auth-service-part-N.md` in this directory.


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



### Task 1: The auth package, its new pins, and the pure domain rules

Spec §7.1 (e-mail lower-cased; lock blocks only new logins; every claim mandatory, `stepUpAt` 0 before any step-up; refresh rotation and the 10 s tolerance; key lifecycle), contracts §6.1(b), D15, D111, D115. Contract addition C1.

**Files:**
- Modify: `v2/pnpm-workspace.yaml`, `docs/v2/contracts.md` (§11.2 table, §11.6 "Pinning"), `v2/tsconfig.json`, `v2/tsconfig.build.json`
- Create: `v2/services/auth/package.json`, `tsconfig.json`, `tsconfig.build.json`, `jest.config.cjs`, `jest.contract.config.cjs`
- Create: `v2/services/auth/src/domain/auth-error.ts`, `operator-email.ts`, `lockout.ts`, `access-claims.ts`, `refresh-rules.ts`, `key-rotation.ts`
- Test: `v2/services/auth/src/domain/domain.spec.ts`

**Interfaces:**
- Consumes: from `@jeeta/contracts` (plan 01a): `isRetriableCode(code: ErrorCode): boolean`, `type AppError`, `type ErrorCode`, `type AccessTokenClaims`.
- Produces (`v2/services/auth/src/domain/`):
  - `authError(code: ErrorCode, message: string, details?: Record<string, unknown>): AppError`
  - `normalizeOperatorEmail(raw: string): string`; `isLocked(lockedUntil: Date | null, now: Date): boolean`
  - `toUnixSec(d: Date): number`; `interface AccessClaimsInput { issuer; audience; operatorId; tenantId; sessionId; kid: string; authTime: Date; stepUpAt: Date | null; sessionExpiresAt: Date; now: Date; ttlSec: number }`; `buildAccessClaims(i: AccessClaimsInput): AccessTokenClaims`
  - `type PresentedRefresh = 'INVALID' | 'SESSION_REVOKED' | 'EXPIRED' | 'USABLE'`; `classifyPresentedRefresh(token: { revokedAt: Date | null; expiresAt: Date } | null, session: { state: 'ACTIVE' | 'REVOKED' } | null, now: Date): PresentedRefresh`; `toleranceApplies(token: { rotatedAt; successorUsedAt: Date | null; successorSealed: string | null }, sessionState, now: Date, toleranceSec: number): boolean`
  - `type KeyStatus`, `interface PlannedKey { status; createdAt: Date; activatedAt: Date | null; retiringAt: Date | null }`, `interface KeyRotationConfig { rotationDays; publishLeadSec; accessTtlSec }`, `type KeyRotationStep = { kind: 'bootstrap' } | { kind: 'prepare' } | { kind: 'promote' } | { kind: 'retire'; retiringBefore: Date }`, `planKeyRotation(keys: ReadonlyArray<PlannedKey>, now: Date, cfg: KeyRotationConfig): KeyRotationStep[]`

- [ ] **Step 1: Branch, pins and the package skeleton**

```bash
git switch main && git pull --ff-only && git switch -c feat/v2-02-auth-service
```

In `v2/pnpm-workspace.yaml`, append to the end of the `catalog:` map (directly above the `allowBuilds:` key, two-space indent like the other entries):

```yaml
  # auth service (plan 02): bcryptjs 2.4.3 is what v1 runs; npm "latest" is 3.0.3, an ESM major — do not use
  bcryptjs: 2.4.3
  '@types/bcryptjs': 2.4.6
  qrcode: 1.5.4
  '@types/qrcode': 1.5.5
```

In `docs/v2/contracts.md` §11.2 (a), insert after the line that starts with `| typescript-eslint | **8.71.0** |`:

```markdown
| bcryptjs | **2.4.3** | auth `BcryptPasswordHasher` (pure JS, CommonJS; the version v1 runs) | `latest` = 3.0.3 (new major, ESM): do not use |
| @types/bcryptjs | 2.4.6 | auth dev | |
| qrcode | **1.5.4** | auth `QrcodeSvgRenderer` (D41) | `latest` = 1.5.4 |
| @types/qrcode | 1.5.5 | auth dev | |
```

and in §11.6 "Pinning" replace `plan **02** a bcrypt implementation (spec §7.1, cost 12)` with `plan **02** bcryptjs 2.4.3 (spec §7.1, cost 12) and qrcode 1.5.4 (D41) — done`.

`v2/services/auth/package.json`:

```json
{
  "name": "@jeeta/auth",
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
    "migrate:down": "jeeta-migrate-down --migrations prisma/migrations --url-env DATABASE_URL",
    "seed:operator": "node dist/composition/seed-operator.js"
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
    "bcryptjs": "catalog:",
    "jose": "catalog:",
    "pg": "catalog:",
    "qrcode": "catalog:",
    "reflect-metadata": "catalog:",
    "rxjs": "catalog:",
    "zod": "catalog:"
  },
  "devDependencies": {
    "@jeeta/auth-client": "workspace:*",
    "@jeeta/test-kit": "workspace:*",
    "@nestjs/testing": "catalog:",
    "@types/bcryptjs": "catalog:",
    "@types/pg": "catalog:",
    "@types/qrcode": "catalog:",
    "prisma": "catalog:"
  }
}
```

`v2/services/auth/tsconfig.json` (type-check: sources, tests, `prisma.config.ts`):

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/auth.tsbuildinfo",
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
    { "path": "../../libs/auth-client/tsconfig.build.json" },
    { "path": "../../libs/test-kit/tsconfig.build.json" }
  ]
}
```

`v2/services/auth/tsconfig.build.json` (emit; tests excluded; the test-only libraries are not referenced):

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

`v2/services/auth/jest.config.cjs`:

```js
/** Unit lane (domain, application with in-memory fakes, pure adapters, the architecture test): no infrastructure. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'auth:unit',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts', '<rootDir>/test/**/*.memory.spec.ts', '<rootDir>/test/arch/**/*.spec.ts'],
};
```

`v2/services/auth/jest.contract.config.cjs`:

```js
/** Contract lane: real PostgreSQL and NATS through @jeeta/test-kit. Fails (never skips) when they are missing. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'auth:contract',
  rootDir: __dirname,
  testMatch: ['<rootDir>/test/**/*.contract.spec.ts', '<rootDir>/test/component/**/*.component.spec.ts'],
  testTimeout: 60_000,
};
```

In `v2/tsconfig.json` add `{ "path": "services/auth" }` to `references`; in `v2/tsconfig.build.json` add `{ "path": "services/auth/tsconfig.build.json" }`. Then:

```bash
pnpm install
pnpm check:catalog
```

Expected: install exits 0 (the lock file gains `bcryptjs@2.4.3`, `qrcode@1.5.4` and their types); `catalog check OK (… package.json files)`.

- [ ] **Step 2: Write the failing test**

`v2/services/auth/src/domain/domain.spec.ts`:

```ts
import { buildAccessClaims, toUnixSec } from './access-claims';
import { authError } from './auth-error';
import { planKeyRotation, type PlannedKey } from './key-rotation';
import { isLocked } from './lockout';
import { normalizeOperatorEmail } from './operator-email';
import { classifyPresentedRefresh, toleranceApplies } from './refresh-rules';

const NOW = new Date('2026-10-02T12:00:00.000Z');
const at = (iso: string): Date => new Date(iso);

describe('auth domain rules (spec §7.1)', () => {
  it('e-mails are trimmed and lower-cased', () => {
    expect(normalizeOperatorEmail('  Operator@Example.COM\t')).toBe('operator@example.com');
  });

  it('a lock blocks only while lockedUntil is in the future', () => {
    expect(isLocked(null, NOW)).toBe(false);
    expect(isLocked(at('2026-10-02T12:00:00.001Z'), NOW)).toBe(true);
    expect(isLocked(NOW, NOW)).toBe(false);
  });

  it('authError takes retriable from the contract list, never from the caller', () => {
    expect(authError('AUTH_RATE_LIMITED', 'x', { retryAfterMs: 5 })).toEqual({ code: 'AUTH_RATE_LIMITED', message: 'x', retriable: true, details: { retryAfterMs: 5 } });
    expect(authError('AUTH_INVALID_CREDENTIALS', 'y')).toEqual({ code: 'AUTH_INVALID_CREDENTIALS', message: 'y', retriable: false });
  });

  it('access claims: every claim, stepUpAt 0 before any step-up, exp capped by the session end', () => {
    const base = { issuer: 'i', audience: 'a', operatorId: 'op', tenantId: 't', sessionId: 's', kid: 'k-20261002-abcdef', authTime: at('2026-10-02T11:59:00.000Z'),
      stepUpAt: null, sessionExpiresAt: at('2026-11-01T11:59:00.000Z'), now: NOW, ttlSec: 600 };
    const c = buildAccessClaims(base);
    expect(c).toEqual({ iss: 'i', aud: 'a', sub: 'op', tid: 't', typ: 'operator', sid: 's', kid: 'k-20261002-abcdef', auth_time: toUnixSec(base.authTime),
      amr: ['pwd', 'otp'], stepUpAt: 0, iat: toUnixSec(NOW), exp: toUnixSec(NOW) + 600 });
    expect(buildAccessClaims({ ...base, stepUpAt: at('2026-10-02T11:59:30.900Z') }).stepUpAt).toBe(toUnixSec(at('2026-10-02T11:59:30.000Z')));
    expect(buildAccessClaims({ ...base, sessionExpiresAt: at('2026-10-02T12:03:00.000Z') }).exp).toBe(toUnixSec(NOW) + 180);
  });

  it('refresh classification: unknown, revoked (session or token), expired, usable', () => {
    const tok = { revokedAt: null, expiresAt: at('2026-11-01T00:00:00.000Z') };
    expect(classifyPresentedRefresh(null, null, NOW)).toBe('INVALID');
    expect(classifyPresentedRefresh(tok, { state: 'REVOKED' }, NOW)).toBe('SESSION_REVOKED');
    expect(classifyPresentedRefresh({ ...tok, revokedAt: NOW }, { state: 'ACTIVE' }, NOW)).toBe('SESSION_REVOKED');
    expect(classifyPresentedRefresh(tok, null, NOW)).toBe('SESSION_REVOKED');
    expect(classifyPresentedRefresh({ ...tok, expiresAt: NOW }, { state: 'ACTIVE' }, NOW)).toBe('EXPIRED');
    expect(classifyPresentedRefresh(tok, { state: 'ACTIVE' }, NOW)).toBe('USABLE');
  });

  it('the 10 s tolerance needs: rotated ≤ 10 s ago, ACTIVE session, successor unused and still sealed', () => {
    const r = { rotatedAt: at('2026-10-02T11:59:50.000Z'), successorUsedAt: null, successorSealed: 's1.x' };
    expect(toleranceApplies(r, 'ACTIVE', NOW, 10)).toBe(true);
    expect(toleranceApplies({ ...r, rotatedAt: at('2026-10-02T11:59:49.999Z') }, 'ACTIVE', NOW, 10)).toBe(false);
    expect(toleranceApplies(r, 'REVOKED', NOW, 10)).toBe(false);
    expect(toleranceApplies({ ...r, successorUsedAt: NOW }, 'ACTIVE', NOW, 10)).toBe(false);
    expect(toleranceApplies({ ...r, successorSealed: null }, 'ACTIVE', NOW, 10)).toBe(false);
    expect(toleranceApplies({ ...r, rotatedAt: null }, 'ACTIVE', NOW, 10)).toBe(false);
  });

  it('key rotation plan: bootstrap, prepare after 30 days, promote after the 300 s lead, retire after ttl + 1 h', () => {
    const cfg = { rotationDays: 30, publishLeadSec: 300, accessTtlSec: 600 };
    const key = (status: PlannedKey['status'], iso: string, extra: Partial<PlannedKey> = {}): PlannedKey =>
      ({ status, createdAt: at(iso), activatedAt: status === 'ACTIVE' ? at(iso) : null, retiringAt: null, ...extra });
    expect(planKeyRotation([], NOW, cfg)).toEqual([{ kind: 'bootstrap' }]);
    expect(planKeyRotation([key('ACTIVE', '2026-09-02T12:00:00.001Z')], NOW, cfg)).toEqual([]);
    expect(planKeyRotation([key('ACTIVE', '2026-09-02T12:00:00.000Z')], NOW, cfg)).toEqual([{ kind: 'prepare' }]);
    expect(planKeyRotation([key('ACTIVE', '2026-09-01T00:00:00.000Z'), key('NEXT', '2026-10-02T11:55:00.001Z')], NOW, cfg)).toEqual([]);
    expect(planKeyRotation([key('ACTIVE', '2026-09-01T00:00:00.000Z'), key('NEXT', '2026-10-02T11:55:00.000Z')], NOW, cfg)).toEqual([{ kind: 'promote' }]);
    const retiring = key('RETIRING', '2026-09-01T00:00:00.000Z', { retiringAt: at('2026-10-02T10:49:59.999Z') });
    expect(planKeyRotation([key('ACTIVE', '2026-10-02T10:49:59.999Z'), retiring], NOW, cfg))
      .toEqual([{ kind: 'retire', retiringBefore: at('2026-10-02T10:50:00.000Z') }]);
  });
});
```

- [ ] **Step 3: Run it and see it fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/domain`   Expected: FAIL with `Cannot find module './access-claims' from 'src/domain/domain.spec.ts'`.

- [ ] **Step 4: Implement**

`v2/services/auth/src/domain/auth-error.ts`:

```ts
import { isRetriableCode, type AppError, type ErrorCode } from '@jeeta/contracts';

/** A DomainError of this service (contracts §1.7): `retriable` follows RETRIABLE_ERROR_CODES, never a guess. */
export function authError(code: ErrorCode, message: string, details?: Record<string, unknown>): AppError {
  return { code, message, retriable: isRetriableCode(code), ...(details ? { details } : {}) };
}
```

`v2/services/auth/src/domain/operator-email.ts`:

```ts
/** Spec §7.1: the e-mail is trimmed and lower-cased before every lookup and every store (a v1 defect fixed). */
export function normalizeOperatorEmail(raw: string): string {
  return raw.trim().toLowerCase();
}
```

`v2/services/auth/src/domain/lockout.ts`:

```ts
/** Spec §7.1: a lock blocks new logins only; it never touches an open session. */
export function isLocked(lockedUntil: Date | null, now: Date): boolean {
  return lockedUntil !== null && lockedUntil.getTime() > now.getTime();
}
```

`v2/services/auth/src/domain/access-claims.ts`:

```ts
import type { AccessTokenClaims } from '@jeeta/contracts';

export const toUnixSec = (d: Date): number => Math.floor(d.getTime() / 1000);

export interface AccessClaimsInput {
  issuer: string;
  audience: string;
  operatorId: string;
  tenantId: string;
  sessionId: string;
  kid: string;
  authTime: Date;
  stepUpAt: Date | null;
  sessionExpiresAt: Date;
  now: Date;
  ttlSec: number;
}

/** Spec §7.1 / contracts §6.1(b) "Access token": every claim is set; exp = min(iat + ttl, the session's absolute end);
 *  stepUpAt is unix seconds of the last step-up, 0 when the session never stepped up (D111). */
export function buildAccessClaims(i: AccessClaimsInput): AccessTokenClaims {
  const iat = toUnixSec(i.now);
  return {
    iss: i.issuer,
    aud: i.audience,
    sub: i.operatorId,
    tid: i.tenantId,
    typ: 'operator',
    sid: i.sessionId,
    kid: i.kid,
    auth_time: toUnixSec(i.authTime),
    amr: ['pwd', 'otp'],
    stepUpAt: i.stepUpAt ? toUnixSec(i.stepUpAt) : 0,
    iat,
    exp: Math.min(iat + i.ttlSec, toUnixSec(i.sessionExpiresAt)),
  };
}
```

`v2/services/auth/src/domain/refresh-rules.ts`:

```ts
/** The refresh rules of contracts §6.1(b) "Refresh rotation and the tolerance rule", as pure functions. */
export type PresentedRefresh = 'INVALID' | 'SESSION_REVOKED' | 'EXPIRED' | 'USABLE';

export function classifyPresentedRefresh(
  token: { revokedAt: Date | null; expiresAt: Date } | null,
  session: { state: 'ACTIVE' | 'REVOKED' } | null,
  now: Date,
): PresentedRefresh {
  if (!token) return 'INVALID';
  if (!session || session.state === 'REVOKED' || token.revokedAt !== null) return 'SESSION_REVOKED';
  if (token.expiresAt.getTime() <= now.getTime()) return 'EXPIRED';
  return 'USABLE';
}

/** Step 3: an already rotated token gets the SAME successor back while all four conditions hold (spec §7.1). */
export function toleranceApplies(
  token: { rotatedAt: Date | null; successorUsedAt: Date | null; successorSealed: string | null },
  sessionState: 'ACTIVE' | 'REVOKED',
  now: Date,
  toleranceSec: number,
): boolean {
  return (
    token.rotatedAt !== null &&
    now.getTime() - token.rotatedAt.getTime() <= toleranceSec * 1000 &&
    sessionState === 'ACTIVE' &&
    token.successorUsedAt === null &&
    token.successorSealed !== null
  );
}
```

`v2/services/auth/src/domain/key-rotation.ts`:

```ts
/** Contracts §6.1(b) "Signing keys and JWKS" (D115): NEXT → ACTIVE → RETIRING → RETIRED, as a pure planner. */
export type KeyStatus = 'NEXT' | 'ACTIVE' | 'RETIRING' | 'RETIRED';
export interface PlannedKey { status: KeyStatus; createdAt: Date; activatedAt: Date | null; retiringAt: Date | null }
export interface KeyRotationConfig { rotationDays: number; publishLeadSec: number; accessTtlSec: number }
export type KeyRotationStep =
  | { kind: 'bootstrap' }                    // no ACTIVE key: create one ACTIVE at once (no token exists yet)
  | { kind: 'prepare' }                      // ACTIVE older than rotationDays and no NEXT: create NEXT
  | { kind: 'promote' }                      // NEXT published longer than publishLeadSec: ACTIVE → RETIRING, NEXT → ACTIVE
  | { kind: 'retire'; retiringBefore: Date }; // RETIRING longer than the token lifetime + 1 h: RETIRED

const DAY_MS = 86_400_000;

/** The steps due at `now`, in the order they must run. */
export function planKeyRotation(keys: ReadonlyArray<PlannedKey>, now: Date, cfg: KeyRotationConfig): KeyRotationStep[] {
  const t = now.getTime();
  const steps: KeyRotationStep[] = [];
  const active = keys.find((k) => k.status === 'ACTIVE');
  const next = keys.find((k) => k.status === 'NEXT');
  if (!active) {
    steps.push({ kind: 'bootstrap' });
  } else if (next) {
    if (t - next.createdAt.getTime() >= cfg.publishLeadSec * 1000) steps.push({ kind: 'promote' });
  } else if (t - (active.activatedAt ?? active.createdAt).getTime() >= cfg.rotationDays * DAY_MS) {
    steps.push({ kind: 'prepare' });
  }
  const retiringBefore = new Date(t - (cfg.accessTtlSec + 3600) * 1000);
  if (keys.some((k) => k.status === 'RETIRING' && k.retiringAt !== null && k.retiringAt.getTime() < retiringBefore.getTime())) {
    steps.push({ kind: 'retire', retiringBefore });
  }
  return steps;
}
```

- [ ] **Step 5: Run it and see it pass**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/domain`   Expected: PASS, 7 tests. Then `pnpm typecheck` and `pnpm lint` exit 0 (the Prisma client does not exist yet; nothing imports it).

- [ ] **Step 6: Commit**

```bash
git add pnpm-workspace.yaml pnpm-lock.yaml tsconfig.json tsconfig.build.json services/auth ../docs/v2/contracts.md
git commit -m "feat(v2-auth): auth package skeleton, bcryptjs and qrcode pins, pure domain rules"
```

---

### Task 2: Contract addition C7 — the `auth.control` check and the KV-sync metrics

Spec §7.1 ("`v2-control` kovasına `metaRiskAccepted` anahtarını koyar"), §9.1 (each check has a catalog row), PLAN-RULES 7 (a failure per outbound port). `HealthRegistry.define` (plan 01b) refuses a check whose cadence differs from its `CHECK_CATALOG` row, so the row must exist before Task 19 defines it. `v2/libs/contracts/src/**` is generated from the document (plan 01a): change the document, regenerate, never edit the package by hand.

**Files:**
- Modify: `docs/v2/contracts.md` (§6.1(f) table, §8.11 `CHECK_CATALOG`)
- Modify (generated): `v2/libs/contracts/src/checks.ts` via `pnpm contracts:extract`
- Test: `v2/services/auth/src/composition/catalog.spec.ts`

**Interfaces:**
- Consumes: `checkCatalogEntry(checkId: string): CheckCatalogEntry | null` from `@jeeta/contracts` (plan 01a, `v2/libs/contracts/src/checks.ts`); the root scripts `pnpm contracts:extract` / `pnpm contracts:check` (plan 01a A8).
- Produces: the catalog row `{ pattern: 'auth.control', reportedBy: 'auth', tier: 'K1', rule: 'K1', severity: 'P3', cadenceMs: 1000, hasSubject: false }`.

- [ ] **Step 1: Write the failing test**

`v2/services/auth/src/composition/catalog.spec.ts`:

```ts
import { checkCatalogEntry } from '@jeeta/contracts';

describe('every auth heartbeat check has its CHECK_CATALOG row (contracts §6.1(f), §8.11, C7)', () => {
  it.each([
    ['auth.db', 1_000, 'P2'], ['auth.bus', 1_000, 'P2'], ['auth.outbox', 1_000, 'P2'], ['auth.clock-step', 1_000, 'P2'],
    ['auth.signing', 1_000, 'P2'], ['auth.sessions', 5_000, 'P3'], ['auth.retention', 1_000, 'P2'], ['auth.control', 1_000, 'P3'],
  ] as const)('%s: K1, cadence %i ms, %s', (id, cadenceMs, severity) => {
    expect(checkCatalogEntry(id)).toEqual({ pattern: id, reportedBy: 'auth', tier: 'K1', rule: 'K1', severity, cadenceMs, hasSubject: false });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/composition/catalog.spec.ts`   Expected: FAIL in `auth.control: K1, cadence 1000 ms, P3` with `Expected: {…} Received: null`.

- [ ] **Step 3: Implement — edit the document, regenerate**

In `docs/v2/contracts.md` §6.1(f), replace the `auth.signing` row with:

```markdown
| `auth.signing` | K1 | `keysLoaded` (number of NEXT + ACTIVE + RETIRING keys in the signer), `activeKid` (string\|null), `signVerifySelfTestAgeMs` (number\|null: age of the last successful sign + verify), `jwksInSync` (boolean: the last JWKS put holds the table's published kid set), `jwksLastPutAgeMs` (number\|null), `unopenableKeys` (number: keys whose sealed private key did not open at the last reload) | `keysLoaded`, `activeKid`, `signVerifySelfTestAgeMs` | no keys, no active kid, the last self-test failed, `signVerifySelfTestAgeMs > 3 × AUTH_SELF_TEST_INTERVAL_MS`, or a due JWKS put has not succeeded for > 120 s (`JWKS_NOT_PUBLISHED`, C7) |
```

and insert directly after the `auth.retention` row:

```markdown
| `auth.control` | K1 | `metaRiskAccepted` (boolean\|null: a `risk_acceptances` row exists), `controlInSync` (boolean\|null), `controlLastOkAgeMs` (number\|null) | — (spec §7.1 "anahtarını koyar"; D101) | an acceptance exists and `v2-control.metaRiskAccepted` has not been confirmed for > 120 s (`CONTROL_NOT_WRITTEN`); `unknown` before the first `auth.control-publish` run |
```

In §8.11, in the `ts` block `// v2/libs/contracts/src/checks.ts`, insert directly after the line `  k1('auth.retention', 'auth', 'P2'),                         // spec §11.3: prune jobs are supervised`:

```ts
  k1('auth.control', 'auth', 'P3'),                           // C7 (plan 02): v2-control.metaRiskAccepted mirrors the newest acceptance
```

Then regenerate and check the package against the document:

```bash
pnpm contracts:extract
pnpm contracts:check
pnpm --filter @jeeta/contracts test
```

Expected: `contracts:check` exits 0; the contracts tests pass (they include "every check id named in a (f) Heartbeat checks table has a CHECK_CATALOG row").

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/composition/catalog.spec.ts`   Expected: PASS, 8 tests.

- [ ] **Step 5: Commit**

```bash
git add ../docs/v2/contracts.md libs/contracts/src services/auth/src/composition/catalog.spec.ts
git commit -m "chore(v2-contracts): auth.control check and the JWKS sync metrics of auth.signing (plan 02 C7)"
```

---

### Task 3: TOTP — lift v1's RFC 6238 code behind the `Totp` port

Spec §7.1 "TOTP: v1'in saf uygulaması kopyalanır (… mühür açma başarısız olduğunda şifreli metni tohum sayan sessiz dal alınmaz)"; contracts §6.1 (lift list), §6.1(e) `totp.port.ts`. v1 source: `backend/src/modules/marketing/util/totp.ts` (138 lines; opened: imports `createHmac, createHash, randomBytes` from `crypto` and `sealSecret, openSecret, isSecretBoxConfigured` from `../../../common/crypto/secret-box.helper` at lines 1–6; `sealTotpSecret`/`openTotpSecret` at 53–77 with the plaintext fallback at 60 and the silent `catch { return stored; }` at 70–74; `totpUri` default issuer `'kds-marketing'` at 79; `hotp` at 84–96; `generateTotpCode(secret, atMs = Date.now())` at 98; `verifyTotpStep` at 109–121 compares with `===`; `verifyTotp` at 123–130; `generateBackupCodes` / `hashBackupCode` at 132–138). Its spec `backend/src/modules/marketing/util/totp.spec.ts` (62 lines) is carried into the new spec.

**Files:**
- Copy: `backend/src/modules/marketing/util/totp.ts` → `v2/services/auth/src/adapters/outbound/crypto/totp.ts` (then edit — see Step 3)
- Create: `v2/services/auth/src/application/ports/totp.port.ts`, `v2/services/auth/src/adapters/outbound/crypto/totp.adapter.ts`
- Test: `v2/services/auth/src/adapters/outbound/crypto/totp.spec.ts`

**Interfaces:**
- Consumes: nothing from other tasks.
- Produces:
  - `v2/services/auth/src/application/ports/totp.port.ts`: `interface Totp { generateSecret(): string; otpauthUri(secretBase32: string, label: string, issuer: string): string; verifyStep(secretBase32: string, code: string, atMs: number): number; generateBackupCodes(n: number): string[]; hashBackupCode(code: string): string }` (contracts §6.1(e), verbatim)
  - `totp.ts`: `base32Encode(buf: Buffer): string`, `base32Decode(s: string): Buffer`, `generateTotpSecret(): string`, `totpUri(secret, label, issuer: string): string`, `generateTotpCode(secret: string, atMs: number): string`, `verifyTotpStep(secret, token, atMs: number, window = 1): number`, `verifyTotp(…): boolean`, `generateBackupCodes(n = 10): string[]`, `hashBackupCode(code: string): string`
  - `class Rfc6238Totp implements Totp`

- [ ] **Step 1: Write the failing test**

`v2/services/auth/src/adapters/outbound/crypto/totp.spec.ts`:

```ts
// Carried from v1 backend/src/modules/marketing/util/totp.spec.ts, plus the RFC 6238 Appendix B vectors (SHA-1, 6 digits).
import { base32Decode, base32Encode, generateBackupCodes, generateTotpCode, generateTotpSecret, hashBackupCode, totpUri, verifyTotp, verifyTotpStep } from './totp';
import { Rfc6238Totp } from './totp.adapter';

const RFC_SECRET = base32Encode(Buffer.from('12345678901234567890'));

describe('lifted TOTP (RFC 6238)', () => {
  it('round-trips base32', () => {
    expect(base32Decode(base32Encode(Buffer.from('hello world'))).toString()).toBe('hello world');
    expect(RFC_SECRET).toBe('GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ');
  });

  it.each([[59, '287082'], [1_111_111_109, '081804'], [1_111_111_111, '050471'], [1_234_567_890, '005924'], [2_000_000_000, '279037']])(
    'RFC 6238 vector at %i s → %s', (sec, code) => {
      expect(generateTotpCode(RFC_SECRET, sec * 1000)).toBe(code);
      expect(verifyTotpStep(RFC_SECRET, code, sec * 1000)).toBe(Math.floor(sec / 30));
    });

  it('accepts ±1 step and returns the matched step (the replay key); -1 on a miss or malformed input', () => {
    const at = 1_700_000_000_000;
    const step = Math.floor(at / 1000 / 30);
    expect(verifyTotpStep(RFC_SECRET, generateTotpCode(RFC_SECRET, at - 30_000), at)).toBe(step - 1);
    expect(verifyTotpStep(RFC_SECRET, generateTotpCode(RFC_SECRET, at + 30_000), at)).toBe(step + 1);
    expect(verifyTotpStep(RFC_SECRET, generateTotpCode(RFC_SECRET, at + 60_000), at)).toBe(-1);
    expect(verifyTotp(RFC_SECRET, 'abc', at)).toBe(false);
    expect(verifyTotp(RFC_SECRET, '', at)).toBe(false);
  });

  it('secrets are 20 random bytes in base32; backup codes are 10 hex chars; their hash ignores case and spaces', () => {
    expect(generateTotpSecret()).toMatch(/^[A-Z2-7]{32}$/);
    expect(generateBackupCodes(10)).toHaveLength(10);
    for (const c of generateBackupCodes(3)) expect(c).toMatch(/^[0-9a-f]{10}$/);
    expect(hashBackupCode(' ABCDEF0123 ')).toBe(hashBackupCode('abcdef0123'));
  });

  it('the issuer is explicit (no "kds-marketing" default) and the label is escaped', () => {
    expect(totpUri('SECRET', 'operator@example.com', 'Jeeta v2'))
      .toBe('otpauth://totp/Jeeta%20v2:operator%40example.com?secret=SECRET&issuer=Jeeta%20v2&algorithm=SHA1&digits=6&period=30');
  });

  it('the port adapter delegates with a ±1 window', () => {
    const t = new Rfc6238Totp();
    const s = t.generateSecret();
    expect(t.verifyStep(s, generateTotpCode(s, 1_000_000_000_000), 1_000_000_000_000)).toBe(Math.floor(1_000_000_000 / 30));
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/adapters/outbound/crypto/totp.spec.ts`   Expected: FAIL with `Cannot find module './totp'`.

- [ ] **Step 3: Implement — copy, then edit**

```bash
mkdir -p services/auth/src/adapters/outbound/crypto services/auth/src/application/ports
cp ../backend/src/modules/marketing/util/totp.ts services/auth/src/adapters/outbound/crypto/totp.ts
```

Edits to `v2/services/auth/src/adapters/outbound/crypto/totp.ts`, each before → after:

1. Lines 1–6 (the imports). Before:
   ```ts
   import { createHmac, createHash, randomBytes } from 'crypto';
   import {
     sealSecret,
     openSecret,
     isSecretBoxConfigured,
   } from '../../../common/crypto/secret-box.helper';
   ```
   After:
   ```ts
   // Lifted from v1 backend/src/modules/marketing/util/totp.ts (copy; plan 02 Task 3). Sealing lives in the
   // SecretSealer adapter; there is no plaintext fallback and no silent "treat the ciphertext as the seed" branch.
   import { createHmac, createHash, randomBytes, timingSafeEqual } from 'node:crypto';
   ```
2. Delete the whole block from the doc comment `/**\n * Seal a TOTP shared secret for at-rest storage …` through the closing `}` of `openTotpSecret` (v1 lines 53–77). Nothing replaces it: sealing is `SecretBoxSealer` (Task 4), and opening fails loudly.
3. `totpUri`: before `export function totpUri(secret: string, label: string, issuer = 'kds-marketing'): string {` → after `export function totpUri(secret: string, label: string, issuer: string): string {`.
4. `hotp`, the four byte reads (strict `noUncheckedIndexedAccess`). Before:
   ```ts
     const offset = hmac[hmac.length - 1] & 0xf;
     const code =
       ((hmac[offset] & 0x7f) << 24) |
       ((hmac[offset + 1] & 0xff) << 16) |
       ((hmac[offset + 2] & 0xff) << 8) |
       (hmac[offset + 3] & 0xff);
   ```
   After:
   ```ts
     const offset = hmac[hmac.length - 1]! & 0xf;
     const code =
       ((hmac[offset]! & 0x7f) << 24) |
       ((hmac[offset + 1]! & 0xff) << 16) |
       ((hmac[offset + 2]! & 0xff) << 8) |
       (hmac[offset + 3]! & 0xff);
   ```
5. `generateTotpCode`: before `export function generateTotpCode(secret: string, atMs: number = Date.now()): string {` → after `export function generateTotpCode(secret: string, atMs: number): string {` (time always comes from the `Clock` port).
6. `verifyTotpStep`: the parameter `atMs: number = Date.now(),` → `atMs: number,`; the comparison `if (hotp(secret, counter + w) === token) return counter + w;` → `if (sameCode(hotp(secret, counter + w), token)) return counter + w;`; and directly after the function's closing `}` add:
   ```ts

   /** Constant-time comparison of two 6-digit codes (both are validated to /^\d{6}$/ first). */
   function sameCode(a: string, b: string): boolean {
     return a.length === b.length && timingSafeEqual(Buffer.from(a, 'utf8'), Buffer.from(b, 'utf8'));
   }
   ```
7. `verifyTotp`: the parameter `atMs: number = Date.now(),` → `atMs: number,`.

`base32Encode`, `base32Decode`, `generateTotpSecret`, `generateBackupCodes` and `hashBackupCode` stay byte-for-byte as in v1.

`v2/services/auth/src/application/ports/totp.port.ts`:

```ts
// contracts §6.1(e) — totp.port.ts (lifted v1 totp.ts behind a port; ±1 step)
export interface Totp {
  generateSecret(): string;                                                          // base32, 20 random bytes
  otpauthUri(secretBase32: string, label: string, issuer: string): string;
  /** The matched RFC 6238 step, or -1. */
  verifyStep(secretBase32: string, code: string, atMs: number): number;
  generateBackupCodes(n: number): string[];
  hashBackupCode(code: string): string;
}
```

`v2/services/auth/src/adapters/outbound/crypto/totp.adapter.ts`:

```ts
import type { Totp } from '../../../application/ports/totp.port';
import { generateBackupCodes, generateTotpSecret, hashBackupCode, totpUri, verifyTotpStep } from './totp';

/** The Totp port over the lifted v1 RFC 6238 code (SHA-1, 6 digits, 30 s, ±1 step). */
export class Rfc6238Totp implements Totp {
  generateSecret(): string {
    return generateTotpSecret();
  }
  otpauthUri(secretBase32: string, label: string, issuer: string): string {
    return totpUri(secretBase32, label, issuer);
  }
  verifyStep(secretBase32: string, code: string, atMs: number): number {
    return verifyTotpStep(secretBase32, code, atMs, 1);
  }
  generateBackupCodes(n: number): string[] {
    return generateBackupCodes(n);
  }
  hashBackupCode(code: string): string {
    return hashBackupCode(code);
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/adapters/outbound/crypto/totp.spec.ts`   Expected: PASS, 10 tests (5 RFC 6238 vectors). Then `pnpm --filter @jeeta/auth exec tsc -p tsconfig.json` exits 0 and `diff ../backend/src/modules/marketing/util/totp.ts services/auth/src/adapters/outbound/crypto/totp.ts` shows only the seven edits above.

- [ ] **Step 5: Commit**

```bash
git add services/auth/src/adapters/outbound/crypto services/auth/src/application/ports/totp.port.ts
git commit -m "feat(v2-auth): lift v1 RFC 6238 TOTP behind the Totp port, without the silent unseal branch"
```


---

### Task 4: Crypto adapters — bcrypt, the secret sealer, opaque tokens, the QR renderer

Spec §7.1 (bcrypt cost 12; constant-time unknown-user path; opaque tokens stored as SHA-256), §10.2 (sealed with AES-256-GCM, per-service key, AAD `kiracı|servis|tablo|sütun|satır|anahtar kimliği`); contracts §3.6 (`@jeeta/crypto`), D40, D41, D83, C4. v1 references (opened): `backend/src/modules/platform/services/platform-auth.service.ts:10-13` (the dummy bcrypt hash) and `:39-43` (one compare for an unknown e-mail); `backend/src/modules/mcp-oauth/mcp-oauth.crypto.ts:20-27` (`sha256Hex`, `newSecret`) — already lifted into `@jeeta/crypto` by plan 01a, so auth consumes it rather than copying it again.

**Files:**
- Create: `v2/services/auth/src/application/ports/password-hasher.port.ts`, `secret-sealer.port.ts`, `opaque-tokens.port.ts`, `qr-renderer.port.ts`
- Create: `v2/services/auth/src/adapters/outbound/crypto/bcrypt-password-hasher.adapter.ts`, `secret-sealer.adapter.ts`, `opaque-tokens.adapter.ts`
- Create: `v2/services/auth/src/adapters/outbound/qr/qrcode-renderer.adapter.ts`
- Test: `v2/services/auth/src/adapters/outbound/crypto/bcrypt-password-hasher.adapter.spec.ts`, `secret-sealer.adapter.spec.ts`, `v2/services/auth/src/adapters/outbound/qr/qrcode-renderer.adapter.spec.ts`

**Interfaces:**
- Consumes (plan 01a, `v2/libs/crypto/src/index.ts`, contracts §3.6): `parseKeyRing(spec: string): KeyRing`, `createSecretBox(ring: KeyRing): SecretBox` (`seal(plain, aad: SecretAad): string`, `open(sealed, aad): string` throws `SecretBoxError` with `reason: 'FORMAT' | 'UNKNOWN_KEY' | 'AUTH_FAILED' | 'BAD_AAD'`), `newOpaqueToken(bytes?: number): string`, `sha256Hex(data: string | Uint8Array): string`; `ok`, `err`, `Result` from `@jeeta/kernel`; `authError` (Task 1).
- Produces:
  - ports (contracts §6.1(e) verbatim, + C4): `PasswordHasher { hash(plain): Promise<string>; verify(plain, hash): Promise<boolean>; dummyVerify(plain): Promise<void> }`; `SealAad { tenantId; table; column; rowId }`, `SecretSealer { seal(plain, aad: SealAad): string; open(sealed, aad: SealAad): Result<string, AppError> }`; `OpaqueTokens { mint(): string; digest(token: string): string }`; `QrRenderer { svg(text: string): Promise<string> }`
  - `class BcryptPasswordHasher implements PasswordHasher { constructor(cost: number) }`; `class SecretBoxSealer implements SecretSealer { constructor(box: SecretBox) }` (an unopenable value → `COMMON_INTERNAL` with `details { table, column, reason }`); `class CryptoOpaqueTokens implements OpaqueTokens`; `class QrcodeSvgRenderer implements QrRenderer`

- [ ] **Step 1: Write the failing tests**

`v2/services/auth/src/adapters/outbound/crypto/bcrypt-password-hasher.adapter.spec.ts`:

```ts
import { BcryptPasswordHasher } from './bcrypt-password-hasher.adapter';

describe('BcryptPasswordHasher (spec §7.1: bcrypt, cost 12)', () => {
  jest.setTimeout(20_000);
  const hasher = new BcryptPasswordHasher(12);

  it('hashes with cost 12 and verifies only the right password', async () => {
    const h = await hasher.hash('correct horse battery');
    expect(h).toMatch(/^\$2[aby]\$12\$/);
    await expect(hasher.verify('correct horse battery', h)).resolves.toBe(true);
    await expect(hasher.verify('Correct horse battery', h)).resolves.toBe(false);
  });

  it('dummyVerify costs about one real compare (constant-time unknown-user path)', async () => {
    const h = await hasher.hash('x-password-123');
    await hasher.dummyVerify('warm-up');
    const t0 = performance.now();
    await hasher.verify('wrong', h);
    const real = performance.now() - t0;
    const t1 = performance.now();
    await hasher.dummyVerify('wrong');
    const dummy = performance.now() - t1;
    expect(dummy).toBeGreaterThan(real * 0.5);
    expect(dummy).toBeLessThan(real * 2);
  });
});
```

`v2/services/auth/src/adapters/outbound/crypto/secret-sealer.adapter.spec.ts`:

```ts
import { randomBytes } from 'node:crypto';
import { createSecretBox, parseKeyRing } from '@jeeta/crypto';
import { SecretBoxSealer } from './secret-sealer.adapter';
import { CryptoOpaqueTokens } from './opaque-tokens.adapter';

const ring = (...kids: string[]): string => kids.map((k) => `${k}:${randomBytes(32).toString('base64')}`).join(',');
const AAD = { tenantId: '01900000-0000-7000-8000-000000000001', table: 'operators', column: 'twoFactorSecret', rowId: '01900000-0000-7000-8000-0000000000a1' };

describe('SecretBoxSealer (spec §10.2, D40, D83)', () => {
  const sealer = new SecretBoxSealer(createSecretBox(parseKeyRing(ring('k1'))));

  it('seals in the s1 format with service auth, opens with the same AAD only', () => {
    const sealed = sealer.seal('GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ', AAD);
    expect(sealed.startsWith('s1.k1.')).toBe(true);
    expect(sealed).not.toContain('GEZDGNBV');
    expect(sealer.open(sealed, AAD)).toEqual({ ok: true, value: 'GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ' });
    for (const moved of [{ ...AAD, rowId: '01900000-0000-7000-8000-0000000000a2' }, { ...AAD, column: 'passwordHash' }, { ...AAD, table: 'sessions' },
      { ...AAD, tenantId: '01900000-0000-7000-8000-000000000002' }]) {
      expect(sealer.open(sealed, moved)).toMatchObject({ ok: false, error: { code: 'COMMON_INTERNAL', details: { reason: 'AUTH_FAILED' } } });
    }
  });

  it('an unopenable value is an error, never "the ciphertext is the secret" (the v1 branch that was not lifted)', () => {
    const r = sealer.open('not-sealed-at-all', AAD);
    expect(r.ok).toBe(false);
    expect(JSON.stringify(r)).not.toContain('not-sealed-at-all');
  });

  it('a value sealed under an older ring key still opens after a new key is prepended', () => {
    const old = ring('k1');
    const before = new SecretBoxSealer(createSecretBox(parseKeyRing(old)));
    const sealed = before.seal('secret', AAD);
    const after = new SecretBoxSealer(createSecretBox(parseKeyRing(`${ring('k2')},${old}`)));
    expect(after.open(sealed, AAD)).toEqual({ ok: true, value: 'secret' });
  });
});

describe('CryptoOpaqueTokens', () => {
  it('mints 32-byte base64url tokens and stores their SHA-256 hex', () => {
    const t = new CryptoOpaqueTokens();
    const a = t.mint();
    expect(a).toMatch(/^[A-Za-z0-9_-]{43}$/);
    expect(t.mint()).not.toBe(a);
    expect(t.digest(a)).toMatch(/^[0-9a-f]{64}$/);
    expect(t.digest(a)).toBe(t.digest(a));
  });
});
```

`v2/services/auth/src/adapters/outbound/qr/qrcode-renderer.adapter.spec.ts`:

```ts
import { QrcodeSvgRenderer } from './qrcode-renderer.adapter';

describe('QrcodeSvgRenderer (D41)', () => {
  it('renders an SVG document for an otpauth URI', async () => {
    const svg = await new QrcodeSvgRenderer().svg('otpauth://totp/Jeeta%20v2:operator%40example.com?secret=ABC&issuer=Jeeta%20v2');
    expect(svg.startsWith('<svg')).toBe(true);
    expect(svg).toContain('</svg>');
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/adapters/outbound/crypto src/adapters/outbound/qr`   Expected: FAIL with `Cannot find module './bcrypt-password-hasher.adapter'`, `Cannot find module './secret-sealer.adapter'` and `Cannot find module './qrcode-renderer.adapter'` (the TOTP suite of Task 3 still passes).

- [ ] **Step 3: Implement**

`v2/services/auth/src/application/ports/password-hasher.port.ts`:

```ts
// contracts §6.1(e) — password-hasher.port.ts (bcryptjs, cost AUTH_BCRYPT_COST)
export interface PasswordHasher { hash(plain: string): Promise<string>; verify(plain: string, hash: string): Promise<boolean>; dummyVerify(plain: string): Promise<void> }
```

`v2/services/auth/src/application/ports/secret-sealer.port.ts`:

```ts
// contracts §6.1(e) — secret-sealer.port.ts (SecretBox from AUTH_SECRET_KEYS_FILE; the adapter completes the §3.6
// SecretAad with service 'auth' and the key id, so the AAD is "<tenantId>|auth|<table>|<column>|<rowId>|<kid>")
import type { Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';

export interface SealAad { tenantId: string; table: string; column: string; rowId: string }
export interface SecretSealer { seal(plain: string, aad: SealAad): string; open(sealed: string, aad: SealAad): Result<string, AppError> }
```

`v2/services/auth/src/application/ports/opaque-tokens.port.ts`:

```ts
// plan 02 Contract addition C4 — opaque-tokens.port.ts (@jeeta/crypto newOpaqueToken + sha256Hex behind a port:
// application code may not import @jeeta/crypto, contracts §3.9)
export interface OpaqueTokens {
  /** 32 random bytes, base64url (challenge and refresh tokens, spec §7.1). */
  mint(): string;
  /** Lower-case hex SHA-256: how challenge and refresh tokens are stored and looked up. */
  digest(token: string): string;
}
```

`v2/services/auth/src/application/ports/qr-renderer.port.ts`:

```ts
// contracts §6.1(e) — qr-renderer.port.ts (qrcode → SVG)
export interface QrRenderer { svg(text: string): Promise<string> }
```

`v2/services/auth/src/adapters/outbound/crypto/bcrypt-password-hasher.adapter.ts`:

```ts
import * as bcrypt from 'bcryptjs';
import type { PasswordHasher } from '../../../application/ports/password-hasher.port';

/** bcryptjs, cost AUTH_BCRYPT_COST (12, spec §7.1). Only the asynchronous calls are used: they yield to the event loop
 *  every 100 ms, so a login does not stall the 1 s heartbeat. dummyVerify spends one compare against a fixed hash so an
 *  unknown e-mail costs the same as a wrong password (v1 platform-auth.service.ts:10-13, :39-43). */
export class BcryptPasswordHasher implements PasswordHasher {
  private dummy: Promise<string> | null = null;
  constructor(private readonly cost: number) {}

  hash(plain: string): Promise<string> {
    return bcrypt.hash(plain, this.cost);
  }
  verify(plain: string, hash: string): Promise<boolean> {
    return bcrypt.compare(plain, hash);
  }
  async dummyVerify(plain: string): Promise<void> {
    this.dummy ??= bcrypt.hash('not-a-real-password', this.cost);
    await bcrypt.compare(plain, await this.dummy);
  }
}
```

`v2/services/auth/src/adapters/outbound/crypto/secret-sealer.adapter.ts`:

```ts
import { ok, err, type Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import { SecretBoxError, type SecretBox } from '@jeeta/crypto';
import { authError } from '../../../domain/auth-error';
import type { SealAad, SecretSealer } from '../../../application/ports/secret-sealer.port';

/** SecretSealer over the @jeeta/crypto secret box of AUTH_SECRET_KEYS_FILE (spec §10.2, D40, D83): AAD
 *  "<tenantId>|auth|<table>|<column>|<rowId>|<kid>", so a sealed value cannot move to another row, column or table.
 *  Opening never falls back to "the ciphertext is the secret" (the v1 branch that was not lifted). */
export class SecretBoxSealer implements SecretSealer {
  constructor(private readonly box: SecretBox) {}

  seal(plain: string, aad: SealAad): string {
    return this.box.seal(plain, { ...aad, service: 'auth' });
  }

  open(sealed: string, aad: SealAad): Result<string, AppError> {
    try {
      return ok(this.box.open(sealed, { ...aad, service: 'auth' }));
    } catch (e) {
      const reason = e instanceof SecretBoxError ? e.reason : 'UNKNOWN';
      return err(authError('COMMON_INTERNAL', 'a sealed value could not be opened', { table: aad.table, column: aad.column, reason }));
    }
  }
}
```

`v2/services/auth/src/adapters/outbound/crypto/opaque-tokens.adapter.ts`:

```ts
import { newOpaqueToken, sha256Hex } from '@jeeta/crypto';
import type { OpaqueTokens } from '../../../application/ports/opaque-tokens.port';

/** Challenge and refresh tokens: 32 CSPRNG bytes, base64url; stored and looked up as SHA-256 hex (v1 mcp-oauth.crypto.ts:20-27, lifted into @jeeta/crypto by plan 01a). */
export class CryptoOpaqueTokens implements OpaqueTokens {
  mint(): string {
    return newOpaqueToken(32);
  }
  digest(token: string): string {
    return sha256Hex(token);
  }
}
```

`v2/services/auth/src/adapters/outbound/qr/qrcode-renderer.adapter.ts`:

```ts
import { toString as qrToString } from 'qrcode';
import type { QrRenderer } from '../../../application/ports/qr-renderer.port';

/** The otpauth:// URI as an SVG string, rendered server-side (D41); the console shows it once. */
export class QrcodeSvgRenderer implements QrRenderer {
  svg(text: string): Promise<string> {
    return qrToString(text, { type: 'svg', errorCorrectionLevel: 'M', margin: 1 });
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/adapters/outbound/crypto src/adapters/outbound/qr`   Expected: PASS — bcrypt 2, sealer 3, opaque tokens 1, QR 1, TOTP 10. (Measured on the dev workstation: one bcrypt compare at cost 12 ≈ 300 ms; bcryptjs's asynchronous calls yield every 100 ms, so a login never stalls the 1 s heartbeat.)

- [ ] **Step 5: Commit**

```bash
git add services/auth/src/application/ports services/auth/src/adapters/outbound/crypto services/auth/src/adapters/outbound/qr
git commit -m "feat(v2-auth): bcrypt hasher, AAD-bound secret sealer, opaque tokens and the TOTP QR renderer"
```

---

### Task 5: `JoseTokenSigner` — EdDSA access tokens the gateway's verifier accepts

Spec §4.2 T5, §7.1 (EdDSA Ed25519, every claim mandatory, `kid`, the gateway verifies without asking auth); contracts §3.7 (`@jeeta/auth-client`), §6.1(b) "Access token", "Signing keys and JWKS", §6.1(e) `token-signer.port.ts`, `signing-key.repository.port.ts`. jose 6.2.12 is ESM-only; Node 24 loads it with `require(esm)` and `v2/jest.base.cjs` transforms it (plan 01a A7). Proven in scratch on 2026-10-02: a token signed this way carries exactly the twelve claims, header `{ alg: 'EdDSA', typ: 'JWT', kid }`, and passes `jwtVerify` + `AccessTokenClaimsSchema` (strict).

**Files:**
- Create: `v2/services/auth/src/application/ports/signing-key.repository.port.ts`, `token-signer.port.ts`
- Create: `v2/services/auth/src/adapters/outbound/jwt/jose-token-signer.adapter.ts`
- Test: `v2/services/auth/src/adapters/outbound/jwt/jose-token-signer.adapter.spec.ts`

**Interfaces:**
- Consumes: `SecretSealer`, `SecretBoxSealer` (Task 4); `buildAccessClaims` (Task 1); from `@jeeta/contracts`: `AccessTokenClaimsSchema`, `JwkEd25519Schema`, `JwksDocumentSchema`, `SIGNING_KID_RE`, `DEFAULT_TENANT_ID`; from `@jeeta/auth-client` (plan 01a, test only): `createTokenVerifier(opts: { jwks: JwksSource; issuer: string; audience: string; clock: Clock; clockToleranceSec?: number }): TokenVerifier`, `class StaticJwksSource { constructor(doc: JwksDocument) }`; `FakeClock` from `@jeeta/kernel`.
- Produces:
  - `signing-key.repository.port.ts` (verbatim §6.1(e)): `SigningKeyRecord { kid; publicJwk: unknown; privateKeySealed; status: 'NEXT' | 'ACTIVE' | 'RETIRING' | 'RETIRED'; createdAt; activatedAt: Date | null; retiringAt: Date | null }`, `SigningKeyRepository { listPublished(tenantId); insert(tx, key); promoteNext(tx, tenantId, at); retireOlderThan(tx, tenantId, retiringBefore, at) }`
  - `token-signer.port.ts` (verbatim §6.1(e)): `TokenSigner { sign(claims, kid): Promise<Result<string, AppError>>; selfTest(): Promise<Result<{ kid; durationMs }, AppError>>; loadedKeys(): { kids: string[]; activeKid: string | null }; reload(keys: SigningKeyRecord[]): Promise<void>; generateKeyPair(): Promise<{ kid; publicJwk: unknown; privatePkcs8Pem: string }> }`
  - `class JoseTokenSigner implements TokenSigner { constructor(deps: { sealer: SecretSealer; tenantId: string; clock: Clock; issuer: string; audience: string }); unopenableKeys(): number }` — `generateKeyPair()` returns `publicJwk: JwkEd25519` and a kid `k-<YYYYMMDD of the wall clock>-<6 hex>`

- [ ] **Step 1: Write the failing test**

`v2/services/auth/src/adapters/outbound/jwt/jose-token-signer.adapter.spec.ts`:

```ts
import { randomBytes } from 'node:crypto';
import { FakeClock } from '@jeeta/kernel';
import { DEFAULT_TENANT_ID, JwksDocumentSchema, SIGNING_KID_RE, type JwkEd25519 } from '@jeeta/contracts';
import { createTokenVerifier, StaticJwksSource } from '@jeeta/auth-client';
import { createSecretBox, parseKeyRing } from '@jeeta/crypto';
import { buildAccessClaims } from '../../../domain/access-claims';
import { SecretBoxSealer } from '../crypto/secret-sealer.adapter';
import type { SigningKeyRecord } from '../../../application/ports/signing-key.repository.port';
import { JoseTokenSigner } from './jose-token-signer.adapter';

const ISS = 'jeeta-v2-auth';
const AUD = 'jeeta-v2';
const OP = '01900000-0000-7000-8000-0000000000a1';
const SID = '01900000-0000-7000-8000-0000000000b1';

async function setup() {
  const clock = new FakeClock('2026-10-02T12:00:00.000Z');
  const sealer = new SecretBoxSealer(createSecretBox(parseKeyRing(`k1:${randomBytes(32).toString('base64')}`)));
  const signer = new JoseTokenSigner({ sealer, tenantId: DEFAULT_TENANT_ID, clock, issuer: ISS, audience: AUD });
  const pair = await signer.generateKeyPair();
  const record = (status: SigningKeyRecord['status'], p = pair): SigningKeyRecord => ({
    kid: p.kid, publicJwk: p.publicJwk, status, createdAt: clock.wallNow(), activatedAt: status === 'ACTIVE' ? clock.wallNow() : null, retiringAt: null,
    privateKeySealed: sealer.seal(p.privatePkcs8Pem, { tenantId: DEFAULT_TENANT_ID, table: 'signing_keys', column: 'privateKeySealed', rowId: p.kid }),
  });
  return { clock, sealer, signer, pair, record };
}

describe('JoseTokenSigner (spec §7.1, T5) — what auth signs, the gateway\'s verifier accepts', () => {
  it('generates Ed25519 keys with a k-YYYYMMDD-6hex kid and a public JWK the JWKS schema accepts', async () => {
    const { pair } = await setup();
    expect(pair.kid).toMatch(SIGNING_KID_RE);
    expect(pair.kid.startsWith('k-20261002-')).toBe(true);
    expect(pair.privatePkcs8Pem.startsWith('-----BEGIN PRIVATE KEY-----')).toBe(true);
    expect(JwksDocumentSchema.parse({ keys: [pair.publicJwk], activeKid: pair.kid, publishedAt: '2026-10-02T12:00:00.000Z' }).keys).toHaveLength(1);
  });

  it('a signed access token verifies with @jeeta/auth-client against the published JWK; the actor carries stepUpAt', async () => {
    const { clock, signer, pair, record } = await setup();
    await signer.reload([record('ACTIVE')]);
    const claims = buildAccessClaims({ issuer: ISS, audience: AUD, operatorId: OP, tenantId: DEFAULT_TENANT_ID, sessionId: SID, kid: pair.kid,
      authTime: clock.wallNow(), stepUpAt: new Date('2026-10-02T11:59:00.000Z'), sessionExpiresAt: new Date('2026-11-01T12:00:00.000Z'), now: clock.wallNow(), ttlSec: 600 });
    const token = await signer.sign(claims, pair.kid);
    if (!token.ok) throw new Error(token.error.code);
    const verifier = createTokenVerifier({ jwks: new StaticJwksSource({ keys: [pair.publicJwk], activeKid: pair.kid, publishedAt: clock.wallNowIso() }),
      issuer: ISS, audience: AUD, clock });
    const v = await verifier.verify(token.value);
    expect(v.ok && v.value.actor).toEqual({ kind: 'operator', id: OP, stepUpAt: Date.parse('2026-10-02T11:59:00.000Z') / 1000 });
    expect(v.ok && v.value.claims.sid).toBe(SID);
  });

  it('only the ACTIVE key signs; NEXT is loaded for publication; a key sealed to another row is not loaded', async () => {
    const { signer, pair, record } = await setup();
    const next = await signer.generateKeyPair();
    const moved = { ...record('NEXT', next), privateKeySealed: record('NEXT', pair).privateKeySealed };
    await signer.reload([record('ACTIVE'), moved]);
    expect(signer.loadedKeys()).toEqual({ kids: [pair.kid], activeKid: pair.kid });
    expect(signer.unopenableKeys()).toBe(1);
  });

  it('selfTest signs and verifies a throwaway token with the ACTIVE key; no key → AUTH_KEYS_UNAVAILABLE', async () => {
    const { signer, record } = await setup();
    expect(await signer.selfTest()).toMatchObject({ ok: false, error: { code: 'AUTH_KEYS_UNAVAILABLE' } });
    await signer.reload([record('ACTIVE')]);
    expect((await signer.selfTest()).ok).toBe(true);
    const jwk: JwkEd25519 = (await signer.generateKeyPair()).publicJwk;
    expect(jwk.use).toBe('sig');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/adapters/outbound/jwt`   Expected: FAIL with `Cannot find module './jose-token-signer.adapter'`.

- [ ] **Step 3: Implement**

`v2/services/auth/src/application/ports/signing-key.repository.port.ts`:

```ts
// contracts §6.1(e) — signing-key.repository.port.ts
import type { TxHandle } from '@jeeta/persistence';

export interface SigningKeyRecord {
  kid: string; publicJwk: unknown; privateKeySealed: string; status: 'NEXT' | 'ACTIVE' | 'RETIRING' | 'RETIRED';
  createdAt: Date; activatedAt: Date | null; retiringAt: Date | null;
}
export interface SigningKeyRepository {
  listPublished(tenantId: string): Promise<SigningKeyRecord[]>;                       // NEXT + ACTIVE + RETIRING
  insert(tx: TxHandle, key: { kid: string; tenantId: string; publicJwk: unknown; privateKeySealed: string; status: 'NEXT' | 'ACTIVE'; at: Date }): Promise<void>;
  promoteNext(tx: TxHandle, tenantId: string, at: Date): Promise<boolean>;           // ACTIVE → RETIRING, NEXT → ACTIVE
  retireOlderThan(tx: TxHandle, tenantId: string, retiringBefore: Date, at: Date): Promise<number>;
}
```

`v2/services/auth/src/application/ports/token-signer.port.ts`:

```ts
// contracts §6.1(e) — token-signer.port.ts (jose, EdDSA)
import type { Result } from '@jeeta/kernel';
import type { AccessTokenClaims, AppError } from '@jeeta/contracts';
import type { SigningKeyRecord } from './signing-key.repository.port';

export interface TokenSigner {
  sign(claims: AccessTokenClaims, kid: string): Promise<Result<string, AppError>>;
  selfTest(): Promise<Result<{ kid: string; durationMs: number }, AppError>>;          // sign + verify a throwaway token with the ACTIVE key
  loadedKeys(): { kids: string[]; activeKid: string | null };
  reload(keys: SigningKeyRecord[]): Promise<void>;
  generateKeyPair(): Promise<{ kid: string; publicJwk: unknown; privatePkcs8Pem: string }>;
}
```

`v2/services/auth/src/adapters/outbound/jwt/jose-token-signer.adapter.ts`:

```ts
import { generateKeyPairSync, randomBytes } from 'node:crypto';
import { SignJWT, exportJWK, importJWK, importPKCS8, jwtVerify, type CryptoKey } from 'jose';
import { err, ok, type Clock, type Result } from '@jeeta/kernel';
import { AccessTokenClaimsSchema, JwkEd25519Schema, type AccessTokenClaims, type AppError, type JwkEd25519 } from '@jeeta/contracts';
import { authError } from '../../../domain/auth-error';
import type { SecretSealer } from '../../../application/ports/secret-sealer.port';
import type { SigningKeyRecord } from '../../../application/ports/signing-key.repository.port';
import type { TokenSigner } from '../../../application/ports/token-signer.port';

interface LoadedKey { kid: string; status: SigningKeyRecord['status']; privateKey: CryptoKey; publicKey: CryptoKey }
/** A syntactically valid UUIDv7 used only inside the self-test token, which never leaves this process. */
const SELF_TEST_ID = '01900000-0000-7000-8000-00000000f00d';

/** EdDSA (Ed25519) access tokens with jose (spec §7.1, T5). Private keys live in signing_keys sealed (AAD
 *  "signing_keys|privateKeySealed|<kid>"); reload() opens them into memory; only the ACTIVE key signs. */
export class JoseTokenSigner implements TokenSigner {
  private keys = new Map<string, LoadedKey>();
  private activeKid: string | null = null;
  private unopenable = 0;

  constructor(private readonly deps: { sealer: SecretSealer; tenantId: string; clock: Clock; issuer: string; audience: string }) {}

  loadedKeys(): { kids: string[]; activeKid: string | null } {
    return { kids: [...this.keys.keys()].sort(), activeKid: this.activeKid };
  }

  /** Keys that could not be opened or imported at the last reload (shown in auth.signing's detail). */
  unopenableKeys(): number {
    return this.unopenable;
  }

  async reload(records: SigningKeyRecord[]): Promise<void> {
    const next = new Map<string, LoadedKey>();
    let failed = 0;
    for (const r of records) {
      if (r.status === 'RETIRED') continue;
      const pem = this.deps.sealer.open(r.privateKeySealed, { tenantId: this.deps.tenantId, table: 'signing_keys', column: 'privateKeySealed', rowId: r.kid });
      const jwk = JwkEd25519Schema.safeParse(r.publicJwk);
      if (!pem.ok || !jwk.success) { failed += 1; continue; }
      try {
        next.set(r.kid, { kid: r.kid, status: r.status, privateKey: await importPKCS8(pem.value, 'EdDSA'),
          publicKey: await importJWK(jwk.data, 'EdDSA') });
      } catch {
        failed += 1;
      }
    }
    this.keys = next;
    this.unopenable = failed;
    this.activeKid = [...next.values()].find((k) => k.status === 'ACTIVE')?.kid ?? null;
  }

  async sign(claims: AccessTokenClaims, kid: string): Promise<Result<string, AppError>> {
    const key = this.keys.get(kid);
    if (!key) return err(authError('AUTH_KEYS_UNAVAILABLE', 'the signing key is not loaded', { kid }));
    const token = await new SignJWT({ ...claims }).setProtectedHeader({ alg: 'EdDSA', typ: 'JWT', kid }).sign(key.privateKey);
    return ok(token);
  }

  async selfTest(): Promise<Result<{ kid: string; durationMs: number }, AppError>> {
    const kid = this.activeKid;
    const key = kid ? this.keys.get(kid) : undefined;
    if (!kid || !key) return err(authError('AUTH_KEYS_UNAVAILABLE', 'no active signing key is loaded'));
    const started = this.deps.clock.monotonicMs();
    const nowSec = Math.floor(this.deps.clock.wallNow().getTime() / 1000);
    const claims: AccessTokenClaims = {
      iss: this.deps.issuer, aud: this.deps.audience, sub: SELF_TEST_ID, tid: this.deps.tenantId, typ: 'operator', sid: SELF_TEST_ID,
      kid, auth_time: nowSec, amr: ['pwd', 'otp'], stepUpAt: 0, iat: nowSec, exp: nowSec + 60,
    };
    try {
      const signed = await this.sign(claims, kid);
      if (!signed.ok) return signed;
      const { payload, protectedHeader } = await jwtVerify(signed.value, key.publicKey, {
        algorithms: ['EdDSA'], issuer: this.deps.issuer, audience: this.deps.audience, currentDate: this.deps.clock.wallNow(),
      });
      const parsed = AccessTokenClaimsSchema.safeParse(payload);
      if (!parsed.success || protectedHeader.kid !== kid) return err(authError('COMMON_INTERNAL', 'the self-test token did not verify'));
      return ok({ kid, durationMs: Math.round(this.deps.clock.monotonicMs() - started) });
    } catch {
      return err(authError('COMMON_INTERNAL', 'the self-test token did not verify'));
    }
  }

  async generateKeyPair(): Promise<{ kid: string; publicJwk: JwkEd25519; privatePkcs8Pem: string }> {
    const { publicKey, privateKey } = generateKeyPairSync('ed25519');
    const day = this.deps.clock.wallNowIso().slice(0, 10).replace(/-/g, '');
    const kid = `k-${day}-${randomBytes(3).toString('hex')}`;
    const pub = await exportJWK(publicKey);
    const publicJwk = JwkEd25519Schema.parse({ kty: 'OKP', crv: 'Ed25519', x: pub.x, kid, alg: 'EdDSA', use: 'sig' });
    return { kid, publicJwk, privatePkcs8Pem: privateKey.export({ type: 'pkcs8', format: 'pem' }).toString() };
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/adapters/outbound/jwt`   Expected: PASS, 4 tests. If the verifier test fails with `AUTH_TOKEN_INVALID`, print `decodeJwt(token)` (jose) and compare its keys with `AccessTokenClaimsSchema` — the schema is `.strict()` and every one of the twelve claims is mandatory.

- [ ] **Step 5: Commit**

```bash
git add services/auth/src/application/ports services/auth/src/adapters/outbound/jwt
git commit -m "feat(v2-auth): EdDSA token signer with sealed keys, self-test and kid generation"
```

---

### Task 6: The `v2_auth` schema — Prisma model, reversible baseline and tenant seed

Spec §7.1 "Sahip olduğu veri", §11.1 (tenant on every row, real foreign keys inside the service), §11.2 (reversible pairs, idempotent, three CI gates); contracts §6.1(b), §3.4.1, §9.2, §1.3, D1, D2, D46, C2, C10, C13. Proven in scratch on 2026-10-02 against `postgres:16.15-alpine`: plan 01b's `jeeta-migration-roundtrip` over these two migrations prints exactly the Step 5 lines below and `round trip OK for auth` (with the seed's `createdAt` as `CURRENT_TIMESTAMP` instead of the fixed literal it fails with `re-up of the whole chain differs from the first up` on the `tenants` row checksum — C13); `migrate deploy` → `jeeta-migrate-down --all` → `migrate deploy` works; re-running the baseline `migration.sql` on an applied database is a no-op; `prisma migrate diff --from-migrations … --to-schema … --exit-code` prints `No difference detected.`

**Files:**
- Create: `v2/services/auth/prisma/schema.prisma`, `v2/services/auth/prisma.config.ts`, `v2/services/auth/prisma/migrations/migration_lock.toml`
- Create: `v2/services/auth/prisma/migrations/20261002000000_baseline/migration.sql`, `down.sql`
- Create: `v2/services/auth/prisma/migrations/20261002000100_seed_default_tenant/migration.sql`, `down.sql`
- Create: `v2/services/auth/src/adapters/outbound/persistence/prisma-client.ts`
- Test: `v2/services/auth/test/contracts/schema.pg.contract.spec.ts`

**Interfaces:**
- Consumes (`@jeeta/test-kit`, contracts §3.8): `requireDocker(): Promise<void>`, `startPostgres(): Promise<PgContainer>`, `createTestSchema(pg, { service: 'auth', serviceDir }): Promise<TestSchema>` (plan 01a; with plan 01b's `migrateUp` wired in it runs `prisma migrate deploy` with `migrateUrl`; `runtimeUrl` has `options=-c search_path=<schema>`); the CLIs `jeeta-migrate-down`, `jeeta-migration-roundtrip` of `@jeeta/persistence-pg` (plan 01b).
- Produces: `createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient` (contracts §9.2, D82), `export type { PrismaClient, Prisma }` from `v2/services/auth/src/adapters/outbound/persistence/prisma-client.ts`; the generated client at `src/adapters/outbound/persistence/generated/` (git-ignored, contracts §11 b.10 `.gitignore`); tables `tenants`, `operators`, `two_factor_challenges`, `sessions`, `refresh_tokens`, `signing_keys`, `risk_acceptances`, `outbox`, `processed_commands`, `audit_log`.

- [ ] **Step 1: The Prisma schema, its config and the client factory**

`v2/services/auth/prisma/schema.prisma` consists of exactly three parts, in this order, with nothing else:
1. the `generator client { … }` and `datasource db { … }` blocks of contracts §9.2 (the `prisma` code block that starts with `generator client {`), verbatim;
2. the `prisma` code block of contracts §6.1(b) (models `Tenant`, `Operator`, `TwoFactorChallenge`, `Session`, `RefreshToken`, `SigningKey`, `RiskAcceptance`), verbatim;
3. from the `prisma` code block of contracts §3.4.1, the models `OutboxEvent`, `ProcessedCommand` and `AuditLog`, verbatim (not `ConsumedEvent`, not `Job`: auth consumes no event and runs no job, §6.0(b)).

`v2/services/auth/prisma.config.ts`:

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

`v2/services/auth/src/adapters/outbound/persistence/prisma-client.ts`:

```ts
import { PrismaPg } from '@prisma/adapter-pg';
import { PrismaClient } from './generated/client';

export type { PrismaClient } from './generated/client';
export type { Prisma } from './generated/client';

/** Prisma 7: the driver adapter is mandatory; the URL is passed in, never read from env here (contracts §11 b.6, §9.2).
 *  `schema` binds the model queries to one schema: Prisma's query compiler qualifies every model query with the
 *  adapter's schema ("public" unless told otherwise), and the search_path of TestSchema.runtimeUrl reaches raw SQL only
 *  (C10, D82). Tests pass the suite's schema; production passes none. Never parsed from the URL. */
export function createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient {
  const adapter = new PrismaPg({ connectionString, max: opts.max }, opts.schema === undefined ? {} : { schema: opts.schema });
  return new PrismaClient({ adapter });
}
```

`v2/services/auth/prisma/migrations/migration_lock.toml`:

```toml
# Please do not edit this file manually
# It should be added in your version-control system (e.g., Git)
provider = "postgresql"
```

```bash
pnpm --filter @jeeta/auth run prisma:generate
cd services/auth && pnpm exec prisma validate --config prisma.config.ts && cd ../..
```

Expected: `✔ Generated Prisma Client (7.10.0) to ./src/adapters/outbound/persistence/generated`; `The schema at prisma/schema.prisma is valid 🚀`.

- [ ] **Step 2: Write the failing test**

`v2/services/auth/test/contracts/schema.pg.contract.spec.ts`:

```ts
// Database rules the repository ports cannot show (contracts §6.1(b), §3.4.1, D2): append-only tables, the CHECK
// constraints of the §8.7 vocabularies, one ACTIVE signing key per tenant, the seeded launch tenant.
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
  schema = await createTestSchema(pg, { service: 'auth', serviceDir: resolve(__dirname, '../..') });
  db = createPrismaClient(schema.runtimeUrl, { max: 5, schema: schema.schema });
});
afterAll(async () => {
  await db?.$disconnect();
  await schema?.drop();
  await pg?.stop();
});

const exec = (sql: string, ...values: unknown[]): Promise<number> => db.$executeRawUnsafe(sql, ...values);

describe('auth schema (baseline + seed migrations)', () => {
  it('the launch tenant is seeded', async () => {
    expect(await db.$queryRawUnsafe<Array<{ id: string }>>(`SELECT "id" FROM "tenants"`)).toEqual([{ id: T }]);
  });

  it('risk_acceptances and audit_log are append-only', async () => {
    await exec(`INSERT INTO "risk_acceptances" VALUES ('01900000-0000-7000-8000-0000000000a1', $1, '01900000-0000-7000-8000-0000000000a2',
      'META_TERMS_PHONE_CHANNELS', '2026-10-02', $2, now(), now(), '01900000-0000-7000-8000-0000000000a3')`, T, 'a'.repeat(64));
    await expect(exec(`UPDATE "risk_acceptances" SET "statementVersion" = 'x' WHERE "tenantId" = $1`, T)).rejects.toThrow(/append-only/);
    await expect(exec(`DELETE FROM "risk_acceptances" WHERE "tenantId" = $1`, T)).rejects.toThrow(/append-only/);
    await exec(`INSERT INTO "audit_log" ("id", "tenantId", "at", "actorKind", "actorId", "action", "targetKind") VALUES ('01900000-0000-7000-8000-0000000000b1', $1, now(), 'system', 'auth:seed', 'SEED_APPLIED', 'operator')`, T);
    await expect(exec(`UPDATE "audit_log" SET "action" = 'TOTP_RESET' WHERE "tenantId" = $1`, T)).rejects.toThrow(/append-only/);
  });

  it.each([
    [`INSERT INTO "audit_log" ("id", "tenantId", "at", "actorKind", "actorId", "action", "targetKind") VALUES ('01900000-0000-7000-8000-0000000000b2', '${T}', now(), 'system', 'auth:x', 'NOT_AN_ACTION', 'operator')`, 'audit_log_action_check'],
    [`INSERT INTO "operators" ("id", "tenantId", "email", "passwordHash", "name", "status", "updatedAt") VALUES ('01900000-0000-7000-8000-0000000000c1', '${T}', 'x@example.com', 'h', 'X', 'BANNED', now())`, 'operators_status_check'],
    [`INSERT INTO "signing_keys" ("kid", "tenantId", "publicJwk", "privateKeySealed", "status") VALUES ('k-20261002-000001', '${T}', '{}', 's', 'LOST')`, 'signing_keys_status_check'],
  ])('a value outside its vocabulary is refused: %#', async (sql, constraint) => {
    await expect(exec(sql)).rejects.toThrow(new RegExp(constraint));
  });

  it('a session may only be revoked with a SESSION_REVOKE_REASONS value (a lockout is not one)', async () => {
    await exec(`INSERT INTO "operators" ("id", "tenantId", "email", "passwordHash", "name", "updatedAt") VALUES ('01900000-0000-7000-8000-0000000000d1', $1, 'd@example.com', 'h', 'D', now())`, T);
    await exec(`INSERT INTO "sessions" ("id", "tenantId", "operatorId", "method", "authTime", "expiresAt") VALUES ('01900000-0000-7000-8000-0000000000d2', $1, '01900000-0000-7000-8000-0000000000d1', 'TOTP', now(), now() + interval '30 days')`, T);
    await expect(exec(`UPDATE "sessions" SET "revokedReason" = 'OPERATOR_LOCKED' WHERE "tenantId" = $1`, T)).rejects.toThrow(/sessions_revokedReason_check/);
  });

  it('at most one ACTIVE and one NEXT signing key per tenant', async () => {
    await exec(`INSERT INTO "signing_keys" ("kid", "tenantId", "publicJwk", "privateKeySealed", "status") VALUES ('k-20261002-0000a1', $1, '{}', 's', 'ACTIVE')`, T);
    await expect(exec(`INSERT INTO "signing_keys" ("kid", "tenantId", "publicJwk", "privateKeySealed", "status") VALUES ('k-20261002-0000a2', $1, '{}', 's', 'ACTIVE')`, T))
      .rejects.toThrow(/signing_keys_one_active/);
  });
});
```

- [ ] **Step 3: Run it and see it fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.contract.config.cjs --runInBand test/contracts/schema.pg.contract.spec.ts`   Expected: FAIL with `relation "tenants" does not exist` (no migration yet).

- [ ] **Step 4: Implement the two migration pairs**

`v2/services/auth/prisma/migrations/20261002000000_baseline/migration.sql`:

```sql
-- Baseline of the auth service (spec §7.1, §11.1; contracts §6.1(b), D46).
-- Order: the §3.4.1 shared tables of auth's role (outbox, processed_commands, audit_log), the tables of the
-- Prisma models (generated with `prisma migrate diff --from-empty --to-schema`, then made re-runnable by hand:
-- IF NOT EXISTS, and every constraint as DROP IF EXISTS + ADD), the raw SQL of §6.1(b), the CHECK constraints.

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

-- auth tables (Prisma models of contracts §6.1(b))
CREATE TABLE IF NOT EXISTS "tenants" (
    "id" TEXT NOT NULL,
    "name" TEXT NOT NULL,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,

    CONSTRAINT "tenants_pkey" PRIMARY KEY ("id")
);

CREATE TABLE IF NOT EXISTS "operators" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "email" TEXT NOT NULL,
    "passwordHash" TEXT NOT NULL,
    "name" TEXT NOT NULL,
    "status" TEXT NOT NULL DEFAULT 'ACTIVE',
    "failedLogins" INTEGER NOT NULL DEFAULT 0,
    "lockedUntil" TIMESTAMPTZ(3),
    "lastLoginAt" TIMESTAMPTZ(3),
    "twoFactorEnabled" BOOLEAN NOT NULL DEFAULT false,
    "twoFactorSecret" TEXT,
    "twoFactorBackupCodes" TEXT[] DEFAULT ARRAY[]::TEXT[],
    "twoFactorLastStep" INTEGER,
    "passwordChangedAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updatedAt" TIMESTAMPTZ(3) NOT NULL,

    CONSTRAINT "operators_pkey" PRIMARY KEY ("id")
);

CREATE TABLE IF NOT EXISTS "two_factor_challenges" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "operatorId" TEXT NOT NULL,
    "challengeHash" TEXT NOT NULL,
    "purpose" TEXT NOT NULL,
    "sessionId" TEXT,
    "pendingSecret" TEXT,
    "expiresAt" TIMESTAMPTZ(3) NOT NULL,
    "attempts" INTEGER NOT NULL DEFAULT 0,
    "consumedAt" TIMESTAMPTZ(3),
    "userAgent" TEXT,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,

    CONSTRAINT "two_factor_challenges_pkey" PRIMARY KEY ("id")
);

CREATE TABLE IF NOT EXISTS "sessions" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "operatorId" TEXT NOT NULL,
    "state" TEXT NOT NULL DEFAULT 'ACTIVE',
    "method" TEXT NOT NULL,
    "authTime" TIMESTAMPTZ(3) NOT NULL,
    "stepUpAt" TIMESTAMPTZ(3),
    "userAgent" TEXT,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "lastRefreshedAt" TIMESTAMPTZ(3),
    "expiresAt" TIMESTAMPTZ(3) NOT NULL,
    "revokedAt" TIMESTAMPTZ(3),
    "revokedReason" TEXT,

    CONSTRAINT "sessions_pkey" PRIMARY KEY ("id")
);

CREATE TABLE IF NOT EXISTS "refresh_tokens" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "sessionId" TEXT NOT NULL,
    "tokenHash" TEXT NOT NULL,
    "parentId" TEXT,
    "issuedAt" TIMESTAMPTZ(3) NOT NULL,
    "expiresAt" TIMESTAMPTZ(3) NOT NULL,
    "rotatedAt" TIMESTAMPTZ(3),
    "successorId" TEXT,
    "successorSealed" TEXT,
    "successorUsedAt" TIMESTAMPTZ(3),
    "revokedAt" TIMESTAMPTZ(3),

    CONSTRAINT "refresh_tokens_pkey" PRIMARY KEY ("id")
);

CREATE TABLE IF NOT EXISTS "signing_keys" (
    "kid" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "alg" TEXT NOT NULL DEFAULT 'EdDSA',
    "publicJwk" JSONB NOT NULL,
    "privateKeySealed" TEXT NOT NULL,
    "status" TEXT NOT NULL,
    "createdAt" TIMESTAMPTZ(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "activatedAt" TIMESTAMPTZ(3),
    "retiringAt" TIMESTAMPTZ(3),
    "retiredAt" TIMESTAMPTZ(3),

    CONSTRAINT "signing_keys_pkey" PRIMARY KEY ("kid")
);

CREATE TABLE IF NOT EXISTS "risk_acceptances" (
    "id" TEXT NOT NULL,
    "tenantId" TEXT NOT NULL,
    "operatorId" TEXT NOT NULL,
    "item" TEXT NOT NULL,
    "statementVersion" TEXT NOT NULL,
    "statementSha256" TEXT NOT NULL,
    "acceptedAt" TIMESTAMPTZ(3) NOT NULL,
    "stepUpAt" TIMESTAMPTZ(3) NOT NULL,
    "correlationId" TEXT NOT NULL,

    CONSTRAINT "risk_acceptances_pkey" PRIMARY KEY ("id")
);

CREATE UNIQUE INDEX IF NOT EXISTS "operators_tenantId_email_key" ON "operators"("tenantId", "email");
CREATE INDEX IF NOT EXISTS "two_factor_challenges_tenantId_expiresAt_idx" ON "two_factor_challenges"("tenantId", "expiresAt");
CREATE UNIQUE INDEX IF NOT EXISTS "two_factor_challenges_tenantId_challengeHash_key" ON "two_factor_challenges"("tenantId", "challengeHash");
CREATE INDEX IF NOT EXISTS "sessions_tenantId_operatorId_state_idx" ON "sessions"("tenantId", "operatorId", "state");
CREATE INDEX IF NOT EXISTS "sessions_tenantId_state_expiresAt_idx" ON "sessions"("tenantId", "state", "expiresAt");
CREATE INDEX IF NOT EXISTS "sessions_tenantId_revokedAt_idx" ON "sessions"("tenantId", "revokedAt");
CREATE INDEX IF NOT EXISTS "refresh_tokens_sessionId_idx" ON "refresh_tokens"("sessionId");
CREATE INDEX IF NOT EXISTS "refresh_tokens_tenantId_expiresAt_idx" ON "refresh_tokens"("tenantId", "expiresAt");
CREATE UNIQUE INDEX IF NOT EXISTS "refresh_tokens_tenantId_tokenHash_key" ON "refresh_tokens"("tenantId", "tokenHash");
CREATE INDEX IF NOT EXISTS "signing_keys_tenantId_status_idx" ON "signing_keys"("tenantId", "status");
CREATE INDEX IF NOT EXISTS "risk_acceptances_tenantId_item_acceptedAt_idx" ON "risk_acceptances"("tenantId", "item", "acceptedAt");

ALTER TABLE "operators" DROP CONSTRAINT IF EXISTS "operators_tenantId_fkey";
ALTER TABLE "operators" ADD CONSTRAINT "operators_tenantId_fkey" FOREIGN KEY ("tenantId") REFERENCES "tenants"("id") ON DELETE RESTRICT ON UPDATE CASCADE;
ALTER TABLE "two_factor_challenges" DROP CONSTRAINT IF EXISTS "two_factor_challenges_operatorId_fkey";
ALTER TABLE "two_factor_challenges" ADD CONSTRAINT "two_factor_challenges_operatorId_fkey" FOREIGN KEY ("operatorId") REFERENCES "operators"("id") ON DELETE CASCADE ON UPDATE CASCADE;
ALTER TABLE "sessions" DROP CONSTRAINT IF EXISTS "sessions_operatorId_fkey";
ALTER TABLE "sessions" ADD CONSTRAINT "sessions_operatorId_fkey" FOREIGN KEY ("operatorId") REFERENCES "operators"("id") ON DELETE CASCADE ON UPDATE CASCADE;
ALTER TABLE "refresh_tokens" DROP CONSTRAINT IF EXISTS "refresh_tokens_sessionId_fkey";
ALTER TABLE "refresh_tokens" ADD CONSTRAINT "refresh_tokens_sessionId_fkey" FOREIGN KEY ("sessionId") REFERENCES "sessions"("id") ON DELETE CASCADE ON UPDATE CASCADE;

-- raw SQL of contracts §6.1(b) ("migration.sql (tail)")
CREATE UNIQUE INDEX IF NOT EXISTS "signing_keys_one_active" ON "signing_keys"("tenantId") WHERE "status" = 'ACTIVE';
CREATE UNIQUE INDEX IF NOT EXISTS "signing_keys_one_next" ON "signing_keys"("tenantId") WHERE "status" = 'NEXT';
CREATE OR REPLACE FUNCTION "risk_acceptances_append_only"() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN RAISE EXCEPTION 'risk_acceptances is append-only'; END $$;
DROP TRIGGER IF EXISTS "risk_acceptances_append_only" ON "risk_acceptances";
CREATE TRIGGER "risk_acceptances_append_only" BEFORE UPDATE OR DELETE ON "risk_acceptances"
  FOR EACH ROW EXECUTE FUNCTION "risk_acceptances_append_only"();

-- CHECK constraints (contracts D2; the §6.1(b) "CHECK" line; values = the §8.7 enums of @jeeta/contracts)
ALTER TABLE "operators" DROP CONSTRAINT IF EXISTS "operators_status_check";
ALTER TABLE "operators" ADD CONSTRAINT "operators_status_check" CHECK ("status" IN ('ACTIVE', 'INACTIVE'));
ALTER TABLE "two_factor_challenges" DROP CONSTRAINT IF EXISTS "two_factor_challenges_purpose_check";
ALTER TABLE "two_factor_challenges" ADD CONSTRAINT "two_factor_challenges_purpose_check" CHECK ("purpose" IN ('LOGIN', 'ENROLMENT'));
ALTER TABLE "sessions" DROP CONSTRAINT IF EXISTS "sessions_state_check";
ALTER TABLE "sessions" ADD CONSTRAINT "sessions_state_check" CHECK ("state" IN ('ACTIVE', 'REVOKED'));
ALTER TABLE "sessions" DROP CONSTRAINT IF EXISTS "sessions_method_check";
ALTER TABLE "sessions" ADD CONSTRAINT "sessions_method_check" CHECK ("method" IN ('TOTP', 'BACKUP_CODE'));
ALTER TABLE "sessions" DROP CONSTRAINT IF EXISTS "sessions_revokedReason_check";
ALTER TABLE "sessions" ADD CONSTRAINT "sessions_revokedReason_check" CHECK ("revokedReason" IS NULL OR "revokedReason" IN (
  'LOGOUT', 'PASSWORD_CHANGED', 'TOTP_CHANGED', 'REFRESH_REUSE', 'OPERATOR_RESEEDED'));
ALTER TABLE "signing_keys" DROP CONSTRAINT IF EXISTS "signing_keys_status_check";
ALTER TABLE "signing_keys" ADD CONSTRAINT "signing_keys_status_check" CHECK ("status" IN ('NEXT', 'ACTIVE', 'RETIRING', 'RETIRED'));
ALTER TABLE "risk_acceptances" DROP CONSTRAINT IF EXISTS "risk_acceptances_item_check";
ALTER TABLE "risk_acceptances" ADD CONSTRAINT "risk_acceptances_item_check" CHECK ("item" IN ('META_TERMS_PHONE_CHANNELS'));
ALTER TABLE "audit_log" DROP CONSTRAINT IF EXISTS "audit_log_action_check";
ALTER TABLE "audit_log" ADD CONSTRAINT "audit_log_action_check" CHECK ("action" IN (
  'LOGIN_SUCCEEDED', 'LOGIN_FAILED', 'OPERATOR_LOCKED', 'STEP_UP', 'STEP_UP_FAILED', 'SESSION_REVOKED',
  'REFRESH_REUSE_DETECTED', 'PASSWORD_CHANGED', 'TOTP_ENROLMENT_STARTED', 'TOTP_ENABLED', 'TOTP_DISABLED',
  'TOTP_RESET', 'RISK_ACCEPTED', 'KEY_ROTATED', 'SEED_APPLIED', 'SEED_REVERTED', 'SECRETS_REWRAPPED'));
```

`v2/services/auth/prisma/migrations/20261002000000_baseline/down.sql`:

```sql
-- Reverts 20261002000000_baseline exactly. Every line is a no-op when already reverted (Prisma's generated DROP
-- statements are not, so they are written by hand); children before parents; then the §3.4.1 shared lines of
-- auth's role (contracts §6.1(b), §3.4.1, §11 e.18). Dropping a table drops its indexes and constraints.
ALTER TABLE IF EXISTS "audit_log" DROP CONSTRAINT IF EXISTS "audit_log_action_check";
DROP TRIGGER IF EXISTS "risk_acceptances_append_only" ON "risk_acceptances";
DROP FUNCTION IF EXISTS "risk_acceptances_append_only"();
DROP INDEX IF EXISTS "signing_keys_one_next";
DROP INDEX IF EXISTS "signing_keys_one_active";
DROP TABLE IF EXISTS "risk_acceptances";
DROP TABLE IF EXISTS "signing_keys";
DROP TABLE IF EXISTS "refresh_tokens";
DROP TABLE IF EXISTS "sessions";
DROP TABLE IF EXISTS "two_factor_challenges";
DROP TABLE IF EXISTS "operators";
DROP TABLE IF EXISTS "tenants";
-- shared tables (@jeeta/persistence-pg) — contracts §3.4.1
DROP TRIGGER IF EXISTS "audit_log_no_update" ON "audit_log";
DROP FUNCTION IF EXISTS "audit_log_no_update"();
DROP TABLE IF EXISTS "audit_log";
DROP TABLE IF EXISTS "processed_commands";
DROP TABLE IF EXISTS "outbox";
```

`v2/services/auth/prisma/migrations/20261002000100_seed_default_tenant/migration.sql`:

```sql
-- Seeds the launch tenant (contracts §1.3, D4): the one fixed-key row, with a fixed createdAt too, so the row is
-- byte-identical after every up (the round trip compares row checksums, §3.4 catalogSnapshot; C13). Re-runnable.
INSERT INTO "tenants" ("id", "name", "createdAt")
VALUES ('01900000-0000-7000-8000-000000000001', 'Jeeta', '2026-10-02T00:00:00.000Z')
ON CONFLICT ("id") DO NOTHING;
```

`v2/services/auth/prisma/migrations/20261002000100_seed_default_tenant/down.sql`:

```sql
-- Removes exactly the seeded row; a no-op when it is gone, when an operator still points at it,
-- or when the baseline down already dropped the tables (the round trip runs every down twice).
DO $$
BEGIN
  IF to_regclass('tenants') IS NOT NULL AND to_regclass('operators') IS NOT NULL THEN
    DELETE FROM "tenants" WHERE "id" = '01900000-0000-7000-8000-000000000001'
      AND NOT EXISTS (SELECT 1 FROM "operators" WHERE "tenantId" = '01900000-0000-7000-8000-000000000001');
  END IF;
END
$$;
```

- [ ] **Step 5: Run it and see it pass, then prove the round trip and the parity gate**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.contract.config.cjs --runInBand test/contracts/schema.pg.contract.spec.ts`   Expected: PASS, 7 tests.

Spec §11.2 gates 1 and 2 (both files in every directory; the whole chain up → down ×2 → up with identical catalog snapshots) and the manual up → down → up the owner's rule asks for, on a throw-away PostgreSQL 16:

```bash
docker run -d --name jeeta-v2-auth-rt --label jeeta-v2-test=1 -e POSTGRES_PASSWORD=rt -p 127.0.0.1::5432 \
  --health-cmd 'pg_isready -U postgres -d postgres' --health-interval 1s --health-timeout 2s --health-retries 30 \
  postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea
until [ "$(docker inspect -f '{{.State.Health.Status}}' jeeta-v2-auth-rt)" = healthy ]; do sleep 1; done
PGPORT=$(docker port jeeta-v2-auth-rt 5432/tcp | cut -d: -f2)
export ADMIN_DATABASE_URL="postgresql://postgres:rt@127.0.0.1:$PGPORT/postgres"
pnpm --filter @jeeta/auth exec jeeta-migration-roundtrip --service-dir . --url-env DATABASE_URL
```

Expected (the last line is the contract):

```text
up      20261002000000_baseline
up      20261002000100_seed_default_tenant
down x2 20261002000100_seed_default_tenant
down x2 20261002000000_baseline
down    whole chain again: no-op
up      whole chain again (2 migrations): identical
round trip OK for auth
```

```bash
docker exec jeeta-v2-auth-rt psql -U postgres -c 'CREATE DATABASE auth_dev' -c 'CREATE DATABASE auth_shadow'
cd services/auth
export DATABASE_URL="postgresql://postgres:rt@127.0.0.1:$PGPORT/auth_dev" SHADOW_DATABASE_URL="postgresql://postgres:rt@127.0.0.1:$PGPORT/auth_shadow"
pnpm run migrate:up && pnpm run migrate:down --all && pnpm run migrate:up
docker exec jeeta-v2-auth-rt psql -U postgres -d auth_dev -Atc 'SELECT count(*) FROM tenants'
: "${DATABASE_URL:?}" "${SHADOW_DATABASE_URL:?}"
pnpm exec prisma migrate diff --config prisma.config.ts --from-migrations prisma/migrations --to-schema prisma/schema.prisma --exit-code
cd ../.. && docker rm -f jeeta-v2-auth-rt && unset DATABASE_URL SHADOW_DATABASE_URL ADMIN_DATABASE_URL
```

Expected: both `migrate:up` runs end with `All migrations have been successfully applied.`; `migrate:down --all` reverts `20261002000100_seed_default_tenant` then `20261002000000_baseline`; the count prints `1`; the parity gate (spec §11.2 gate 3) prints `No difference detected.` and exits 0 (exit 2 = drift: fix `schema.prisma` or the baseline, never the gate).

- [ ] **Step 6: Commit**

```bash
git add services/auth/prisma services/auth/prisma.config.ts services/auth/src/adapters/outbound/persistence/prisma-client.ts services/auth/test/contracts/schema.pg.contract.spec.ts
git commit -m "feat(v2-auth): v2_auth baseline and tenant seed as reversible migration pairs"
```


---

### Task 7: The remaining ports, the in-memory fakes and ONE repository contract suite

Spec §6.1 (ports are interfaces in `application/ports/`), §13.1 ("Her depo portunun tek bir sözleşme test takımı vardır ve hem bellek içi sahteye hem Postgres adaptörüne karşı çalışır"); contracts §6.1(e) (ports verbatim, one file each), C3, C4; §3.8 `describeRepositoryContract`. The fakes keep the semantics of the §6.1(b) statements and C2 exactly (rotation once, revoke takes the refresh tokens, the failed-login counter resets at the lock, one ACTIVE/NEXT key, cascade on operator delete) and roll every table back when a unit of work throws, so use-case tests can prove "nothing was written".

**Files:**
- Create: `v2/services/auth/src/application/ports/operator.repository.port.ts`, `challenge.repository.port.ts`, `session.repository.port.ts`, `refresh-token.repository.port.ts`, `stored-reply-expiry.port.ts`, `risk-acceptance.repository.port.ts`, `jwks-publisher.port.ts`, `control-publisher.port.ts`, `rate-limiter.port.ts`, `failed-login-counter.port.ts`
- Create: `v2/services/auth/test/fakes/in-memory-auth-store.ts`, `v2/services/auth/test/fakes/doubles.ts`
- Create: `v2/services/auth/test/contracts/auth-repositories.contract.ts`
- Test: `v2/services/auth/test/contracts/auth-repositories.memory.spec.ts`

**Interfaces:**
- Consumes: from `@jeeta/persistence` (plan 01b, contracts §3.4): `type TxHandle`, `type UnitOfWork`, `type UowOutcome<T>`, `type CommandKey`, `type DedupeKey`, `type EventSink`, `type AuditLog`, `type AuditEntry`, `class AbortUnitOfWork { domainError }`; from `@jeeta/test-kit` (plan 01a, `v2/libs/test-kit/src/contract-kits.ts`): `describeRepositoryContract<P>(name, { memory: () => Promise<P>; postgres?: () => Promise<{ subject: P; dispose(): Promise<void> }> }, cases: (subject: () => P) => void): void`; ports of Tasks 3–5.
- Produces:
  - the ten ports, exactly as contracts §6.1(e) (+ `ChallengeRepository.findByHash`, C3)
  - `test/fakes/in-memory-auth-store.ts`: `class InMemoryAuthStore { t: AuthTables; snapshot(); restore(s); eventsOf(type); auditActions(): string[] }`, `class InMemoryAuthUnitOfWork implements UnitOfWork { constructor(store, clock: { wallNow(): Date }) }`, `InMemoryEvents implements EventSink`, `InMemoryAudit implements AuditLog` (enforces the AuditEntry rule: no string over 120 characters, no `@`), `InMemoryOperatorRepository`, `InMemoryChallengeRepository`, `InMemorySessionRepository`, `InMemoryRefreshTokenRepository` (each `constructor(store, tenantId)`), `InMemorySigningKeyRepository`, `InMemoryRiskAcceptanceRepository`, `InMemoryStoredReplyExpiry` (each `constructor(store)`)
  - `test/fakes/doubles.ts`: `FakePasswordHasher` (`hash:<plain>`, counts `dummyCalls`), `FakeSecretSealer` (`sealed[<aad>]<plain>`, opens only with the same AAD), `FakeOpaqueTokens` (`tok-NNN-x…`, digest `sha:<token>`), `FakeTokenSigner` (records `signed` claims; `selfTestResult` override), `FakeJwksPublisher` (`docs`, `failNext`), `FakeControlPublisher` (`value`, `puts`, `failNext`), `FakeQrRenderer`
  - `test/contracts/auth-repositories.contract.ts`: `interface AuthRepos`, `memoryRepos(): AuthRepos`, `authRepositoryCases(subject: () => AuthRepos): void` (11 cases)

- [ ] **Step 1: Write the failing test**

`v2/services/auth/test/contracts/auth-repositories.contract.ts`:

```ts
// ONE contract suite for every auth repository port (spec §13.1: run against the in-memory fakes AND Postgres).
// Each case creates its own rows (unique e-mails, hashes and kids), so the suite is order-independent.
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import type { TxHandle } from '@jeeta/persistence';
import type { ChallengeRepository } from '../../src/application/ports/challenge.repository.port';
import type { OperatorRepository } from '../../src/application/ports/operator.repository.port';
import type { RefreshTokenRepository } from '../../src/application/ports/refresh-token.repository.port';
import type { RiskAcceptanceRepository } from '../../src/application/ports/risk-acceptance.repository.port';
import type { SessionRepository } from '../../src/application/ports/session.repository.port';
import type { SigningKeyRepository } from '../../src/application/ports/signing-key.repository.port';
import type { StoredReplyExpiry } from '../../src/application/ports/stored-reply-expiry.port';
import {
  InMemoryAuthStore, InMemoryAuthUnitOfWork, InMemoryChallengeRepository, InMemoryOperatorRepository, InMemoryRefreshTokenRepository,
  InMemoryRiskAcceptanceRepository, InMemorySessionRepository, InMemorySigningKeyRepository, InMemoryStoredReplyExpiry,
} from '../fakes/in-memory-auth-store';

export interface AuthRepos {
  operators: OperatorRepository;
  challenges: ChallengeRepository;
  sessions: SessionRepository;
  refreshTokens: RefreshTokenRepository;
  signingKeys: SigningKeyRepository;
  risks: RiskAcceptanceRepository;
  storedReplies: StoredReplyExpiry;
  /** Runs fn in one transaction of this implementation. */
  tx<T>(fn: (tx: TxHandle) => Promise<T>): Promise<T>;
  /** Writes / reads a processed_commands row directly (the table belongs to @jeeta/persistence-pg). */
  putStoredCommand(row: { subject: string; idempotencyKey: string; response: unknown; createdAt: Date }): Promise<void>;
  readStoredCommand(subject: string, idempotencyKey: string): Promise<unknown>;
}

const T = DEFAULT_TENANT_ID;

/** The in-memory side of the suite: one shared store, a rollback-capable unit of work. */
export function memoryRepos(): AuthRepos {
  const store = new InMemoryAuthStore();
  const uow = new InMemoryAuthUnitOfWork(store, { wallNow: () => new Date('2026-10-02T12:00:00.000Z') });
  return {
    operators: new InMemoryOperatorRepository(store, DEFAULT_TENANT_ID), challenges: new InMemoryChallengeRepository(store, DEFAULT_TENANT_ID),
    sessions: new InMemorySessionRepository(store, DEFAULT_TENANT_ID), refreshTokens: new InMemoryRefreshTokenRepository(store, DEFAULT_TENANT_ID),
    signingKeys: new InMemorySigningKeyRepository(store), risks: new InMemoryRiskAcceptanceRepository(store), storedReplies: new InMemoryStoredReplyExpiry(store),
    tx: async <T>(fn: (tx: TxHandle) => Promise<T>): Promise<T> => {
      const out = await uow.run(fn);
      if (out.kind !== 'ran') throw new Error(`tx ${out.kind}`);
      return out.value;
    },
    putStoredCommand: (row) => {
      store.t.storedCommands.push({ tenantId: DEFAULT_TENANT_ID, requestHash: 'h', ...row });
      return Promise.resolve();
    },
    readStoredCommand: (subject, key) => Promise.resolve(store.t.storedCommands.find((s) => s.subject === subject && s.idempotencyKey === key)?.response),
  };
}

const NOW = new Date('2026-10-02T12:00:00.000Z');
const LATER = new Date('2026-11-01T12:00:00.000Z');
let n = 0;
const uid = (): string => `01920000-0000-7000-8000-${(++n + Math.floor(Math.random() * 1e9) * 1000).toString(16).padStart(12, '0').slice(-12)}`;

async function operator(r: AuthRepos, opts: { backupCodes?: string[] } = {}): Promise<string> {
  const id = uid();
  await r.tx((tx) => r.operators.insert(tx, { id, tenantId: T, email: `op-${id}@example.com`, passwordHash: 'h', name: 'Op', at: NOW }));
  if (opts.backupCodes) await r.tx((tx) => r.operators.enableTotp(tx, id, 'sealed-secret', opts.backupCodes ?? [], 1));
  return id;
}
async function session(r: AuthRepos, operatorId: string, expiresAt = LATER): Promise<string> {
  const id = uid();
  await r.tx((tx) => r.sessions.create(tx, { id, tenantId: T, operatorId, method: 'TOTP', authTime: NOW, expiresAt, userAgent: null }));
  return id;
}

export function authRepositoryCases(subject: () => AuthRepos): void {
  it('operators: insert, find by (tenant, e-mail) and id; a second row with the same e-mail is refused', async () => {
    const r = subject();
    const id = await operator(r);
    const byEmail = await r.operators.findByEmail(T, `op-${id}@example.com`);
    expect(byEmail).toMatchObject({ id, status: 'ACTIVE', failedLogins: 0, lockedUntil: null, twoFactorEnabled: false, twoFactorBackupCodes: [], twoFactorLastStep: null });
    expect((await r.operators.findById(T, id))?.email).toBe(`op-${id}@example.com`);
    await expect(r.tx((tx) => r.operators.insert(tx, { id: uid(), tenantId: T, email: `op-${id}@example.com`, passwordHash: 'h', name: 'x', at: NOW }))).rejects.toThrow();
    expect(await r.operators.findByEmail(T, 'nobody@example.com')).toBeNull();
  });

  it('operators: the failed-login statement counts, locks at the threshold and resets the counter in the same step', async () => {
    const r = subject();
    const id = await operator(r);
    const lock = new Date('2026-10-02T12:15:00.000Z');
    for (let i = 1; i <= 2; i++) expect(await r.tx((tx) => r.operators.recordFailedLogin(tx, id, 3, lock))).toEqual({ failedLogins: i, lockedUntil: null });
    expect(await r.tx((tx) => r.operators.recordFailedLogin(tx, id, 3, lock))).toEqual({ failedLogins: 0, lockedUntil: lock });
    await r.tx((tx) => r.operators.recordSuccessfulLogin(tx, id, NOW));
    expect(await r.operators.findById(T, id)).toMatchObject({ failedLogins: 0, lockedUntil: null, lastLoginAt: NOW });
  });

  it('operators: a TOTP step is claimed once and only forward; a backup code is consumed once', async () => {
    const r = subject();
    const id = await operator(r, { backupCodes: ['c1', 'c2'] });
    expect(await r.tx((tx) => r.operators.claimTotpStep(tx, id, 1))).toBe(false);       // enableTotp recorded step 1
    expect(await r.tx((tx) => r.operators.claimTotpStep(tx, id, 2))).toBe(true);
    expect(await r.tx((tx) => r.operators.claimTotpStep(tx, id, 2))).toBe(false);
    expect(await r.tx((tx) => r.operators.consumeBackupCode(tx, id, 'c1'))).toBe(true);
    expect(await r.tx((tx) => r.operators.consumeBackupCode(tx, id, 'c1'))).toBe(false);
    expect((await r.operators.findById(T, id))?.twoFactorBackupCodes).toEqual(['c2']);
    await r.tx((tx) => r.operators.clearTotp(tx, id));
    expect(await r.operators.findById(T, id)).toMatchObject({ twoFactorEnabled: false, twoFactorSecret: null, twoFactorBackupCodes: [], twoFactorLastStep: null });
    await r.tx((tx) => r.operators.setPassword(tx, id, 'h2', LATER));
    expect(await r.operators.findById(T, id)).toMatchObject({ passwordHash: 'h2', passwordChangedAt: LATER });
  });

  it('challenges: live lookup, wrong-code attempts until death, single-use consume, expiry', async () => {
    const r = subject();
    const op = await operator(r);
    const id = uid();
    const hash = `hash-${id}`;
    const expiresAt = new Date('2026-10-02T12:05:00.000Z');
    await r.tx((tx) => r.challenges.create(tx, { id, tenantId: T, operatorId: op, challengeHash: hash, purpose: 'ENROLMENT', sessionId: null, expiresAt, userAgent: 'ua' }));
    expect((await r.challenges.findLive(T, hash, NOW))?.id).toBe(id);
    expect(await r.challenges.findLive(T, hash, expiresAt)).toBeNull();
    await r.tx((tx) => r.challenges.setPendingSecret(tx, id, 'pending'));
    expect(await r.tx((tx) => r.challenges.recordWrongCode(tx, id, 2, NOW))).toEqual({ attempts: 1, dead: false });
    expect(await r.tx((tx) => r.challenges.consume(tx, T, hash, expiresAt))).toBeNull();          // expired at that instant
    const consumed = await r.tx((tx) => r.challenges.consume(tx, T, hash, NOW));
    expect(consumed).toMatchObject({ id, operatorId: op, purpose: 'ENROLMENT', sessionId: null, pendingSecret: 'pending', attempts: 1 });
    expect(await r.tx((tx) => r.challenges.consume(tx, T, hash, NOW))).toBeNull();
    expect((await r.challenges.findByHash(T, hash))?.consumedAt).toEqual(NOW);
    expect(await r.tx((tx) => r.challenges.recordWrongCode(tx, id, 2, NOW))).toEqual({ attempts: 2, dead: true });
  });

  it('challenges: the challenge dies at maxAttempts; pruneExpired removes expired rows', async () => {
    const r = subject();
    const op = await operator(r);
    const id = uid();
    await r.tx((tx) => r.challenges.create(tx, { id, tenantId: T, operatorId: op, challengeHash: `h-${id}`, purpose: 'LOGIN', sessionId: null,
      expiresAt: new Date('2026-10-02T12:05:00.000Z'), userAgent: null }));
    expect(await r.tx((tx) => r.challenges.recordWrongCode(tx, id, 2, NOW))).toEqual({ attempts: 1, dead: false });
    expect(await r.tx((tx) => r.challenges.recordWrongCode(tx, id, 2, NOW))).toEqual({ attempts: 2, dead: true });
    expect(await r.challenges.findLive(T, `h-${id}`, NOW)).toBeNull();
    expect(await r.challenges.pruneExpired(new Date('2026-10-02T13:00:00.000Z'))).toBeGreaterThanOrEqual(1);
    expect(await r.challenges.findByHash(T, `h-${id}`)).toBeNull();
  });

  it('sessions: step-up only on an ACTIVE unexpired session; revoke takes its refresh tokens; revokeAll returns the ids', async () => {
    const r = subject();
    const op = await operator(r);
    const s1 = await session(r, op);
    const s2 = await session(r, op);
    const rt = uid();
    await r.tx((tx) => r.refreshTokens.insert(tx, { id: rt, tenantId: T, sessionId: s1, tokenHash: `rt-${rt}`, parentId: null, issuedAt: NOW, expiresAt: LATER }));
    expect(await r.tx((tx) => r.sessions.recordStepUp(tx, s1, NOW))).toBe(true);
    expect((await r.sessions.findById(T, s1))?.stepUpAt).toEqual(NOW);
    expect(await r.tx((tx) => r.sessions.recordStepUp(tx, s1, LATER))).toBe(false);        // at the absolute end
    expect(await r.tx((tx) => r.sessions.revoke(tx, s1, 'LOGOUT', NOW))).toBe(true);
    expect(await r.tx((tx) => r.sessions.revoke(tx, s1, 'LOGOUT', NOW))).toBe(false);
    expect((await r.refreshTokens.findByHash(T, `rt-${rt}`))?.revokedAt).toEqual(NOW);
    expect(await r.tx((tx) => r.sessions.revokeAllForOperator(tx, op, 'PASSWORD_CHANGED', LATER))).toEqual([s2]);
    expect(await r.sessions.findById(T, s2)).toMatchObject({ state: 'REVOKED', revokedReason: 'PASSWORD_CHANGED', revokedAt: LATER });
    const listed = await r.sessions.listRevokedSince(T, NOW, 10);
    expect(listed.filter((l) => l.id === s1 || l.id === s2).map((l) => [l.id, l.reason])).toEqual([[s1, 'LOGOUT'], [s2, 'PASSWORD_CHANGED']]);
  });

  it('refresh tokens: rotate once (atomic), successor bookkeeping, tolerance clean-up, prune', async () => {
    const r = subject();
    const op = await operator(r);
    const s = await session(r, op);
    const a = uid();
    const b = uid();
    await r.tx((tx) => r.refreshTokens.insert(tx, { id: a, tenantId: T, sessionId: s, tokenHash: `a-${a}`, parentId: null, issuedAt: NOW, expiresAt: LATER }));
    expect(await r.tx((tx) => r.refreshTokens.rotate(tx, a, NOW, b, 'sealed-b'))).toBe(true);
    expect(await r.tx((tx) => r.refreshTokens.rotate(tx, a, NOW, uid(), 'sealed-x'))).toBe(false);
    await r.tx((tx) => r.refreshTokens.insert(tx, { id: b, tenantId: T, sessionId: s, tokenHash: `b-${b}`, parentId: a, issuedAt: NOW, expiresAt: LATER }));
    expect(await r.refreshTokens.findByHash(T, `a-${a}`)).toMatchObject({ rotatedAt: NOW, successorId: b, successorSealed: 'sealed-b', successorUsedAt: null });
    expect(await r.refreshTokens.clearSuccessorsRotatedBefore(NOW)).toBe(0);
    await r.tx((tx) => r.refreshTokens.markSuccessorUsed(tx, a, NOW));
    expect(await r.refreshTokens.findByHash(T, `a-${a}`)).toMatchObject({ successorUsedAt: NOW, successorSealed: null });
    expect(await r.tx((tx) => r.refreshTokens.rotate(tx, b, LATER, uid(), 'x'))).toBe(false);   // expired at its end
    expect(await r.refreshTokens.pruneExpired(new Date(LATER.getTime() + 1))).toBeGreaterThanOrEqual(2);
    expect(await r.refreshTokens.findByHash(T, `b-${b}`)).toBeNull();
  });

  it('signing keys: one ACTIVE and one NEXT at most; promote in order; retire by age; RETIRED is not published', async () => {
    const r = subject();
    const tenant = uid();                                                         // a tenant of its own: the suite shares one table
    const k = (s: string) => `k-20261002-${s}`;
    await r.tx((tx) => r.signingKeys.insert(tx, { kid: k(tenant.slice(-6)), tenantId: tenant, publicJwk: { kty: 'OKP' }, privateKeySealed: 's1', status: 'ACTIVE', at: NOW }));
    await r.tx((tx) => r.signingKeys.insert(tx, { kid: k(`${tenant.slice(-5)}n`), tenantId: tenant, publicJwk: { kty: 'OKP' }, privateKeySealed: 's2', status: 'NEXT',
      at: new Date(NOW.getTime() + 1) }));                                        // later createdAt: listPublished is oldest first
    await expect(r.tx((tx) => r.signingKeys.insert(tx, { kid: k(`${tenant.slice(-5)}x`), tenantId: tenant, publicJwk: {}, privateKeySealed: 's3', status: 'NEXT', at: NOW }))).rejects.toThrow();
    expect(await r.tx((tx) => r.signingKeys.promoteNext(tx, tenant, LATER))).toBe(true);
    expect((await r.signingKeys.listPublished(tenant)).map((x) => [x.kid, x.status])).toEqual([[k(tenant.slice(-6)), 'RETIRING'], [k(`${tenant.slice(-5)}n`), 'ACTIVE']]);
    expect(await r.tx((tx) => r.signingKeys.promoteNext(tx, tenant, LATER))).toBe(false);
    expect(await r.tx((tx) => r.signingKeys.retireOlderThan(tx, tenant, LATER, LATER))).toBe(0);
    expect(await r.tx((tx) => r.signingKeys.retireOlderThan(tx, tenant, new Date(LATER.getTime() + 1), LATER))).toBe(1);
    expect((await r.signingKeys.listPublished(tenant)).map((x) => x.status)).toEqual(['ACTIVE']);
  });

  it('risk acceptances: append-only rows, newest per item', async () => {
    const r = subject();
    const tenant = uid();
    const op = uid();
    for (const [id, at] of [[uid(), NOW], [uid(), LATER]] as const) {
      await r.tx((tx) => r.risks.insert(tx, { id, tenantId: tenant, operatorId: op, item: 'META_TERMS_PHONE_CHANNELS', statementVersion: '2026-10-02',
        statementSha256: 'a'.repeat(64), acceptedAt: at, stepUpAt: at, correlationId: uid() }));
    }
    const newest = await r.risks.newestPerItem(tenant);
    expect(newest).toHaveLength(1);
    expect(newest[0]).toMatchObject({ operatorId: op, acceptedAt: LATER, item: 'META_TERMS_PHONE_CHANNELS' });
  });

  it('stored replies: only the given subjects, only older than `before`, only once', async () => {
    const r = subject();
    const key = uid();
    await r.putStoredCommand({ subject: 'v2.auth.cmd.refresh', idempotencyKey: key, response: { sealed: 's1.x' }, createdAt: NOW });
    await r.putStoredCommand({ subject: 'v2.auth.cmd.login', idempotencyKey: key, response: { sealed: 's1.y' }, createdAt: NOW });
    const after = new Date(NOW.getTime() + 10_001);
    expect(await r.storedReplies.eraseBefore(T, ['v2.auth.cmd.refresh'], NOW)).toBe(0);
    expect(await r.storedReplies.eraseBefore(T, ['v2.auth.cmd.refresh'], after)).toBeGreaterThanOrEqual(1);
    expect(await r.readStoredCommand('v2.auth.cmd.refresh', key)).toEqual({ expired: true });
    expect(await r.readStoredCommand('v2.auth.cmd.login', key)).toEqual({ sealed: 's1.y' });
    expect(await r.storedReplies.eraseBefore(T, ['v2.auth.cmd.refresh'], after)).toBe(0);
  });

  it('deleting an operator by e-mail removes its challenges, sessions and refresh tokens (cascade)', async () => {
    const r = subject();
    const op = await operator(r);
    const s = await session(r, op);
    const rt = uid();
    await r.tx((tx) => r.refreshTokens.insert(tx, { id: rt, tenantId: T, sessionId: s, tokenHash: `c-${rt}`, parentId: null, issuedAt: NOW, expiresAt: LATER }));
    expect(await r.tx((tx) => r.operators.deleteByEmail(tx, T, `op-${op}@example.com`))).toBe(true);
    expect(await r.sessions.findById(T, s)).toBeNull();
    expect(await r.refreshTokens.findByHash(T, `c-${rt}`)).toBeNull();
    expect(await r.tx((tx) => r.operators.deleteByEmail(tx, T, `op-${op}@example.com`))).toBe(false);
  });
}
```

`v2/services/auth/test/contracts/auth-repositories.memory.spec.ts`:

```ts
import { describeRepositoryContract } from '@jeeta/test-kit';
import { authRepositoryCases, memoryRepos, type AuthRepos } from './auth-repositories.contract';

describeRepositoryContract<AuthRepos>('auth repositories', { memory: () => Promise.resolve(memoryRepos()) }, authRepositoryCases);
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs test/contracts`   Expected: FAIL with `Cannot find module '../fakes/in-memory-auth-store'`.

- [ ] **Step 3: Implement — the ports**

`v2/services/auth/src/application/ports/operator.repository.port.ts`:

```ts
// contracts §6.1(e) — operator.repository.port.ts
import type { TxHandle } from '@jeeta/persistence';

export interface OperatorRecord {
  id: string; tenantId: string; email: string; passwordHash: string; name: string;
  status: 'ACTIVE' | 'INACTIVE'; failedLogins: number; lockedUntil: Date | null; lastLoginAt: Date | null;
  twoFactorEnabled: boolean; twoFactorSecret: string | null; twoFactorBackupCodes: string[]; twoFactorLastStep: number | null;
  passwordChangedAt: Date;
}
export interface OperatorRepository {
  findByEmail(tenantId: string, email: string): Promise<OperatorRecord | null>;
  findById(tenantId: string, id: string): Promise<OperatorRecord | null>;
  insert(tx: TxHandle, op: { id: string; tenantId: string; email: string; passwordHash: string; name: string; at: Date }): Promise<void>;
  deleteByEmail(tx: TxHandle, tenantId: string, email: string): Promise<boolean>;                         // seed down only
  recordFailedLogin(tx: TxHandle, id: string, threshold: number, lockedUntil: Date): Promise<{ failedLogins: number; lockedUntil: Date | null }>;
  recordSuccessfulLogin(tx: TxHandle, id: string, at: Date): Promise<void>;          // failedLogins = 0, lockedUntil = null, lastLoginAt
  claimTotpStep(tx: TxHandle, id: string, step: number): Promise<boolean>;
  consumeBackupCode(tx: TxHandle, id: string, codeHash: string): Promise<boolean>;
  enableTotp(tx: TxHandle, id: string, sealedSecret: string, backupCodeHashes: string[], step: number): Promise<void>;
  clearTotp(tx: TxHandle, id: string): Promise<void>;                                // disable and reset-totp
  setPassword(tx: TxHandle, id: string, passwordHash: string, at: Date): Promise<void>;
}
```

`v2/services/auth/src/application/ports/challenge.repository.port.ts`:

```ts
// contracts §6.1(e) — challenge.repository.port.ts (+ findByHash, plan 02 Contract addition C3)
import type { TxHandle } from '@jeeta/persistence';

export interface ChallengeRecord {
  id: string; tenantId: string; operatorId: string; purpose: 'LOGIN' | 'ENROLMENT'; sessionId: string | null;
  pendingSecret: string | null; expiresAt: Date; attempts: number; consumedAt: Date | null;
}
export interface ChallengeRepository {
  create(tx: TxHandle, c: { id: string; tenantId: string; operatorId: string; challengeHash: string; purpose: 'LOGIN' | 'ENROLMENT'; sessionId: string | null; expiresAt: Date; userAgent: string | null }): Promise<void>;
  findLive(tenantId: string, challengeHash: string, now: Date): Promise<ChallengeRecord | null>;
  /** The row whatever its state (consumed, expired): lets a use case tell AUTH_CHALLENGE_EXPIRED from AUTH_CHALLENGE_INVALID. */
  findByHash(tenantId: string, challengeHash: string): Promise<ChallengeRecord | null>;
  setPendingSecret(tx: TxHandle, id: string, sealedSecret: string): Promise<void>;
  /** §(b) wrong-code statement; returns the new count and whether the challenge died. */
  recordWrongCode(tx: TxHandle, id: string, maxAttempts: number, at: Date): Promise<{ attempts: number; dead: boolean }>;
  /** §(b) consume statement; null = already consumed or expired. */
  consume(tx: TxHandle, tenantId: string, challengeHash: string, at: Date): Promise<ChallengeRecord | null>;
  pruneExpired(before: Date): Promise<number>;
}
```

`v2/services/auth/src/application/ports/session.repository.port.ts`:

```ts
// contracts §6.1(e) — session.repository.port.ts
import type { TxHandle } from '@jeeta/persistence';

export interface SessionRecord {
  id: string; tenantId: string; operatorId: string; state: 'ACTIVE' | 'REVOKED'; method: 'TOTP' | 'BACKUP_CODE';
  authTime: Date; stepUpAt: Date | null; expiresAt: Date; revokedAt: Date | null;
  revokedReason: 'LOGOUT' | 'PASSWORD_CHANGED' | 'TOTP_CHANGED' | 'REFRESH_REUSE' | 'OPERATOR_RESEEDED' | null;
}
export type RevokeReason = NonNullable<SessionRecord['revokedReason']>;
export interface SessionRepository {
  create(tx: TxHandle, s: { id: string; tenantId: string; operatorId: string; method: SessionRecord['method']; authTime: Date; expiresAt: Date; userAgent: string | null }): Promise<void>;
  findById(tenantId: string, id: string): Promise<SessionRecord | null>;
  recordStepUp(tx: TxHandle, id: string, at: Date): Promise<boolean>;               // §(b) step-up statement
  touchRefreshed(tx: TxHandle, id: string, at: Date): Promise<void>;
  /** Revokes the session and every refresh token of it; false when it was not ACTIVE. */
  revoke(tx: TxHandle, id: string, reason: RevokeReason, at: Date): Promise<boolean>;
  /** Same for every ACTIVE session of the operator; returns the revoked session ids. */
  revokeAllForOperator(tx: TxHandle, operatorId: string, reason: RevokeReason, at: Date): Promise<string[]>;
  listRevokedSince(tenantId: string, since: Date, limit: number): Promise<Array<{ id: string; operatorId: string; revokedAt: Date; reason: RevokeReason }>>;
  countActive(tenantId: string, now: Date): Promise<number>;
}
```

`v2/services/auth/src/application/ports/refresh-token.repository.port.ts`:

```ts
// contracts §6.1(e) — refresh-token.repository.port.ts
import type { TxHandle } from '@jeeta/persistence';

export interface RefreshTokenRecord {
  id: string; sessionId: string; tokenHash: string; parentId: string | null; issuedAt: Date; expiresAt: Date;
  rotatedAt: Date | null; successorId: string | null; successorSealed: string | null; successorUsedAt: Date | null; revokedAt: Date | null;
}
export interface RefreshTokenRepository {
  insert(tx: TxHandle, t: { id: string; tenantId: string; sessionId: string; tokenHash: string; parentId: string | null; issuedAt: Date; expiresAt: Date }): Promise<void>;
  findByHash(tenantId: string, tokenHash: string): Promise<RefreshTokenRecord | null>;
  rotate(tx: TxHandle, id: string, at: Date, successorId: string, successorSealed: string): Promise<boolean>;  // §(b) statement
  markSuccessorUsed(tx: TxHandle, parentId: string, at: Date): Promise<void>;
  pruneExpired(before: Date): Promise<number>;
  clearSuccessorsRotatedBefore(before: Date): Promise<number>;                      // ends the tolerance window (auth.sealed-expiry)
}
```

`v2/services/auth/src/application/ports/stored-reply-expiry.port.ts`:

```ts
// contracts §6.1(e) — stored-reply-expiry.port.ts (auth.sealed-expiry, §(b) statement): erases the 'stored-briefly'
// replies older than `before`
export interface StoredReplyExpiry {
  eraseBefore(tenantId: string, subjects: ReadonlyArray<string>, before: Date): Promise<number>;
}
```

`v2/services/auth/src/application/ports/risk-acceptance.repository.port.ts`:

```ts
// contracts §6.1(e) — risk-acceptance.repository.port.ts
import type { TxHandle } from '@jeeta/persistence';

export interface RiskAcceptanceRecord {
  id: string; tenantId: string; operatorId: string; item: 'META_TERMS_PHONE_CHANNELS'; statementVersion: string;
  statementSha256: string; acceptedAt: Date; stepUpAt: Date;
}
export interface RiskAcceptanceRepository {
  insert(tx: TxHandle, r: RiskAcceptanceRecord & { correlationId: string }): Promise<void>;
  newestPerItem(tenantId: string): Promise<RiskAcceptanceRecord[]>;
}
```

`v2/services/auth/src/application/ports/jwks-publisher.port.ts`:

```ts
// contracts §6.1(e) — jwks-publisher.port.ts (KV v2-auth-jwks / jwks; put only — auth has no read grant on the bucket, D102, D238)
import type { Result } from '@jeeta/kernel';
import type { AppError, JwksDocument } from '@jeeta/contracts';

export interface JwksPublisher { publish(doc: JwksDocument): Promise<Result<{ revision: number }, AppError>> }
```

`v2/services/auth/src/application/ports/control-publisher.port.ts`:

```ts
// contracts §6.1(e) — control-publisher.port.ts (KV v2-control / metaRiskAccepted — auth's only key there)
import type { Result } from '@jeeta/kernel';
import type { AppError, MetaRiskAcceptedValue } from '@jeeta/contracts';

export interface ControlPublisher {
  publishMetaRiskAccepted(value: MetaRiskAcceptedValue): Promise<Result<{ revision: number }, AppError>>;
  currentMetaRiskAccepted(): Promise<MetaRiskAcceptedValue | null>;
}
```

`v2/services/auth/src/application/ports/rate-limiter.port.ts`:

```ts
// contracts §6.1(e) — rate-limiter.port.ts (in memory; one instance for logins keyed by e-mail, one for step-ups keyed by session)
export interface RateLimiter { check(key: string, nowMs: number): { allowed: boolean; retryAfterMs: number }; record(key: string, nowMs: number): void }
```

`v2/services/auth/src/application/ports/failed-login-counter.port.ts`:

```ts
// contracts §6.1(e) — failed-login-counter.port.ts (in memory, sliding 5 min; feeds failedLogins5m)
export interface FailedLoginCounter { record(nowMs: number): void; countSince(sinceMs: number): number }
```

- [ ] **Step 4: Implement — the fakes**

`v2/services/auth/test/fakes/in-memory-auth-store.ts`:

```ts
// In-memory fakes of every auth repository port (contracts §6.1(e)), sharing one store so that, like the Postgres
// adapters, revoking a session also revokes its refresh tokens and deleting an operator cascades. Every method keeps
// the semantics of the matching statement of contracts §6.1(b); the port contract suites run against both.
import { AbortUnitOfWork, type AuditEntry, type AuditLog, type CommandKey, type DedupeKey, type EventSink, type TxHandle, type UnitOfWork, type UowOutcome } from '@jeeta/persistence';
import type { EventEnvelope, EventType } from '@jeeta/contracts';
import type { ChallengeRecord, ChallengeRepository } from '../../src/application/ports/challenge.repository.port';
import type { OperatorRecord, OperatorRepository } from '../../src/application/ports/operator.repository.port';
import type { RefreshTokenRecord, RefreshTokenRepository } from '../../src/application/ports/refresh-token.repository.port';
import type { RiskAcceptanceRecord, RiskAcceptanceRepository } from '../../src/application/ports/risk-acceptance.repository.port';
import type { RevokeReason, SessionRecord, SessionRepository } from '../../src/application/ports/session.repository.port';
import type { SigningKeyRecord, SigningKeyRepository } from '../../src/application/ports/signing-key.repository.port';
import type { StoredReplyExpiry } from '../../src/application/ports/stored-reply-expiry.port';

interface ChallengeRow extends ChallengeRecord { challengeHash: string; userAgent: string | null }
interface SessionRow extends SessionRecord { userAgent: string | null; lastRefreshedAt: Date | null }
interface RefreshRow extends RefreshTokenRecord { tenantId: string }
interface KeyRow extends SigningKeyRecord { tenantId: string; retiredAt: Date | null }
interface StoredCommandRow { tenantId: string; subject: string; idempotencyKey: string; requestHash: string; response: unknown; createdAt: Date }

export interface AuthTables {
  operators: OperatorRecord[];
  challenges: ChallengeRow[];
  sessions: SessionRow[];
  refreshTokens: RefreshRow[];
  signingKeys: KeyRow[];
  risks: Array<RiskAcceptanceRecord & { correlationId: string }>;
  storedCommands: StoredCommandRow[];
  events: EventEnvelope<EventType>[];
  audit: AuditEntry[];
}
const emptyTables = (): AuthTables => ({
  operators: [], challenges: [], sessions: [], refreshTokens: [], signingKeys: [], risks: [], storedCommands: [], events: [], audit: [],
});
const copy = <T>(v: T): T => structuredClone(v);
const ok = <T>(v: T): Promise<T> => Promise.resolve(v);

export class InMemoryAuthStore {
  t: AuthTables = emptyTables();
  snapshot(): AuthTables { return copy(this.t); }
  restore(s: AuthTables): void { this.t = s; }
  eventsOf<T extends EventType>(type: T): Array<EventEnvelope<EventType>> { return this.t.events.filter((e) => e.type === type); }
  auditActions(): string[] { return this.t.audit.map((a) => a.action); }
}

/** A UnitOfWork over the store: processed_commands semantics of contracts §3.4 (lookup, replay with storedAt, mismatch,
 *  record in the same "transaction"), and a real rollback of every table when fn throws (AbortUnitOfWork included). */
export class InMemoryAuthUnitOfWork implements UnitOfWork {
  constructor(private readonly store: InMemoryAuthStore, private readonly clock: { wallNow(): Date }) {}

  async run<T>(fn: (tx: TxHandle) => Promise<T>, opts?: { dedupe?: DedupeKey; command?: CommandKey & { responseOf: (value: T) => unknown } }): Promise<UowOutcome<T>> {
    const tx = {} as TxHandle;
    const key = opts?.command;
    if (key) {
      const found = this.store.t.storedCommands.find((r) => r.tenantId === key.tenantId && r.subject === key.subject && r.idempotencyKey === key.idempotencyKey);
      if (found) return found.requestHash === key.requestHash ? { kind: 'replayed-command', response: copy(found.response), storedAt: found.createdAt } : { kind: 'idempotency-mismatch' };
    }
    const before = this.store.snapshot();
    try {
      const value = await fn(tx);
      if (key) {
        this.store.t.storedCommands.push({ tenantId: key.tenantId, subject: key.subject, idempotencyKey: key.idempotencyKey,
          requestHash: key.requestHash, response: JSON.parse(JSON.stringify(key.responseOf(value))) as unknown, createdAt: this.clock.wallNow() });
      }
      return { kind: 'ran', value };
    } catch (e) {
      this.store.restore(before);
      if (e instanceof AbortUnitOfWork) return { kind: 'aborted', error: e.domainError };
      throw e;
    }
  }
}

export class InMemoryEvents implements EventSink {
  constructor(private readonly store: InMemoryAuthStore) {}
  emit(_tx: TxHandle, events: ReadonlyArray<EventEnvelope<EventType>>): Promise<void> { this.store.t.events.push(...copy([...events])); return ok(undefined); }
}

export class InMemoryAudit implements AuditLog {
  constructor(private readonly store: InMemoryAuthStore) {}
  append(_tx: TxHandle, entry: AuditEntry): Promise<void> {
    for (const v of Object.values(entry.detail ?? {})) {
      if (typeof v === 'string' && (v.length > 120 || v.includes('@'))) throw new Error(`audit detail breaks the AuditEntry rule: ${v}`);
    }
    this.store.t.audit.push(copy(entry));
    return ok(undefined);
  }
  prune(tenantId: string, before: Date): Promise<number> {
    const n = this.store.t.audit.length;
    this.store.t.audit = this.store.t.audit.filter((a) => a.tenantId !== tenantId || a.at >= before);
    return ok(n - this.store.t.audit.length);
  }
}

export class InMemoryOperatorRepository implements OperatorRepository {
  constructor(private readonly store: InMemoryAuthStore, private readonly tenantId: string) {}
  private row(id: string): OperatorRecord | undefined { return this.store.t.operators.find((o) => o.tenantId === this.tenantId && o.id === id); }
  findByEmail(tenantId: string, email: string): Promise<OperatorRecord | null> { return ok(copy(this.store.t.operators.find((o) => o.tenantId === tenantId && o.email === email) ?? null)); }
  findById(tenantId: string, id: string): Promise<OperatorRecord | null> { return ok(copy(this.store.t.operators.find((o) => o.tenantId === tenantId && o.id === id) ?? null)); }
  insert(_tx: TxHandle, op: { id: string; tenantId: string; email: string; passwordHash: string; name: string; at: Date }): Promise<void> {
    if (this.store.t.operators.some((o) => o.tenantId === op.tenantId && o.email === op.email)) throw new Error('unique violation: operators_tenantId_email_key');
    this.store.t.operators.push({ id: op.id, tenantId: op.tenantId, email: op.email, passwordHash: op.passwordHash, name: op.name, status: 'ACTIVE',
      failedLogins: 0, lockedUntil: null, lastLoginAt: null, twoFactorEnabled: false, twoFactorSecret: null, twoFactorBackupCodes: [],
      twoFactorLastStep: null, passwordChangedAt: op.at });
    return ok(undefined);
  }
  deleteByEmail(_tx: TxHandle, tenantId: string, email: string): Promise<boolean> {
    const op = this.store.t.operators.find((o) => o.tenantId === tenantId && o.email === email);
    if (!op) return ok(false);
    const t = this.store.t;
    const sessionIds = new Set(t.sessions.filter((s) => s.operatorId === op.id).map((s) => s.id));
    t.operators = t.operators.filter((o) => o !== op);
    t.challenges = t.challenges.filter((c) => c.operatorId !== op.id);
    t.sessions = t.sessions.filter((s) => s.operatorId !== op.id);
    t.refreshTokens = t.refreshTokens.filter((r) => !sessionIds.has(r.sessionId));
    return ok(true);
  }
  recordFailedLogin(_tx: TxHandle, id: string, threshold: number, lockedUntil: Date): Promise<{ failedLogins: number; lockedUntil: Date | null }> {
    const op = this.row(id);
    if (!op) throw new Error(`recordFailedLogin: operator ${id} not found`);
    if (op.failedLogins + 1 >= threshold) { op.failedLogins = 0; op.lockedUntil = lockedUntil; } else op.failedLogins += 1;
    return ok({ failedLogins: op.failedLogins, lockedUntil: op.lockedUntil });
  }
  recordSuccessfulLogin(_tx: TxHandle, id: string, at: Date): Promise<void> {
    const op = this.row(id);
    if (op) { op.failedLogins = 0; op.lockedUntil = null; op.lastLoginAt = at; }
    return ok(undefined);
  }
  claimTotpStep(_tx: TxHandle, id: string, step: number): Promise<boolean> {
    const op = this.row(id);
    if (!op || (op.twoFactorLastStep !== null && op.twoFactorLastStep >= step)) return ok(false);
    op.twoFactorLastStep = step;
    return ok(true);
  }
  consumeBackupCode(_tx: TxHandle, id: string, codeHash: string): Promise<boolean> {
    const op = this.row(id);
    if (!op || !op.twoFactorBackupCodes.includes(codeHash)) return ok(false);
    op.twoFactorBackupCodes = op.twoFactorBackupCodes.filter((c) => c !== codeHash);
    return ok(true);
  }
  enableTotp(_tx: TxHandle, id: string, sealedSecret: string, backupCodeHashes: string[], step: number): Promise<void> {
    const op = this.row(id);
    if (op) { op.twoFactorEnabled = true; op.twoFactorSecret = sealedSecret; op.twoFactorBackupCodes = [...backupCodeHashes]; op.twoFactorLastStep = step; }
    return ok(undefined);
  }
  clearTotp(_tx: TxHandle, id: string): Promise<void> {
    const op = this.row(id);
    if (op) { op.twoFactorEnabled = false; op.twoFactorSecret = null; op.twoFactorBackupCodes = []; op.twoFactorLastStep = null; }
    return ok(undefined);
  }
  setPassword(_tx: TxHandle, id: string, passwordHash: string, at: Date): Promise<void> {
    const op = this.row(id);
    if (op) { op.passwordHash = passwordHash; op.passwordChangedAt = at; }
    return ok(undefined);
  }
}

const challengeRecord = (c: ChallengeRow): ChallengeRecord => copy({ id: c.id, tenantId: c.tenantId, operatorId: c.operatorId, purpose: c.purpose,
  sessionId: c.sessionId, pendingSecret: c.pendingSecret, expiresAt: c.expiresAt, attempts: c.attempts, consumedAt: c.consumedAt });

export class InMemoryChallengeRepository implements ChallengeRepository {
  constructor(private readonly store: InMemoryAuthStore, private readonly tenantId: string) {}
  create(_tx: TxHandle, c: { id: string; tenantId: string; operatorId: string; challengeHash: string; purpose: 'LOGIN' | 'ENROLMENT'; sessionId: string | null; expiresAt: Date; userAgent: string | null }): Promise<void> {
    if (!this.store.t.operators.some((o) => o.id === c.operatorId)) throw new Error('foreign key violation: two_factor_challenges_operatorId_fkey');
    if (this.store.t.challenges.some((x) => x.tenantId === c.tenantId && x.challengeHash === c.challengeHash)) throw new Error('unique violation: challengeHash');
    this.store.t.challenges.push({ ...c, pendingSecret: null, attempts: 0, consumedAt: null });
    return ok(undefined);
  }
  findLive(tenantId: string, challengeHash: string, now: Date): Promise<ChallengeRecord | null> {
    const c = this.store.t.challenges.find((x) => x.tenantId === tenantId && x.challengeHash === challengeHash && x.consumedAt === null && x.expiresAt > now);
    return ok(c ? challengeRecord(c) : null);
  }
  findByHash(tenantId: string, challengeHash: string): Promise<ChallengeRecord | null> {
    const c = this.store.t.challenges.find((x) => x.tenantId === tenantId && x.challengeHash === challengeHash);
    return ok(c ? challengeRecord(c) : null);
  }
  setPendingSecret(_tx: TxHandle, id: string, sealedSecret: string): Promise<void> {
    const c = this.store.t.challenges.find((x) => x.tenantId === this.tenantId && x.id === id && x.consumedAt === null);
    if (c) c.pendingSecret = sealedSecret;
    return ok(undefined);
  }
  recordWrongCode(_tx: TxHandle, id: string, maxAttempts: number, at: Date): Promise<{ attempts: number; dead: boolean }> {
    const c = this.store.t.challenges.find((x) => x.tenantId === this.tenantId && x.id === id && x.consumedAt === null);
    if (!c) return ok({ attempts: maxAttempts, dead: true });
    c.attempts += 1;
    if (c.attempts >= maxAttempts) c.consumedAt = at;
    return ok({ attempts: c.attempts, dead: c.consumedAt !== null });
  }
  consume(_tx: TxHandle, tenantId: string, challengeHash: string, at: Date): Promise<ChallengeRecord | null> {
    const c = this.store.t.challenges.find((x) => x.tenantId === tenantId && x.challengeHash === challengeHash && x.consumedAt === null && x.expiresAt > at);
    if (!c) return ok(null);
    c.consumedAt = at;
    return ok(challengeRecord(c));
  }
  pruneExpired(before: Date): Promise<number> {
    const n = this.store.t.challenges.length;
    this.store.t.challenges = this.store.t.challenges.filter((c) => c.tenantId !== this.tenantId || c.expiresAt >= before);
    return ok(n - this.store.t.challenges.length);
  }
}

const sessionRecord = (s: SessionRow): SessionRecord => copy({ id: s.id, tenantId: s.tenantId, operatorId: s.operatorId, state: s.state, method: s.method,
  authTime: s.authTime, stepUpAt: s.stepUpAt, expiresAt: s.expiresAt, revokedAt: s.revokedAt, revokedReason: s.revokedReason });

export class InMemorySessionRepository implements SessionRepository {
  constructor(private readonly store: InMemoryAuthStore, private readonly tenantId: string) {}
  private revokeRow(s: SessionRow, reason: RevokeReason, at: Date): void {
    s.state = 'REVOKED'; s.revokedAt = at; s.revokedReason = reason;
    for (const r of this.store.t.refreshTokens) if (r.sessionId === s.id && r.revokedAt === null) { r.revokedAt = at; r.successorSealed = null; }
  }
  create(_tx: TxHandle, s: { id: string; tenantId: string; operatorId: string; method: SessionRecord['method']; authTime: Date; expiresAt: Date; userAgent: string | null }): Promise<void> {
    if (!this.store.t.operators.some((o) => o.id === s.operatorId)) throw new Error('foreign key violation: sessions_operatorId_fkey');
    this.store.t.sessions.push({ ...s, state: 'ACTIVE', stepUpAt: null, revokedAt: null, revokedReason: null, lastRefreshedAt: null });
    return ok(undefined);
  }
  findById(tenantId: string, id: string): Promise<SessionRecord | null> {
    const s = this.store.t.sessions.find((x) => x.tenantId === tenantId && x.id === id);
    return ok(s ? sessionRecord(s) : null);
  }
  recordStepUp(_tx: TxHandle, id: string, at: Date): Promise<boolean> {
    const s = this.store.t.sessions.find((x) => x.tenantId === this.tenantId && x.id === id && x.state === 'ACTIVE' && x.expiresAt > at);
    if (!s) return ok(false);
    s.stepUpAt = at;
    return ok(true);
  }
  touchRefreshed(_tx: TxHandle, id: string, at: Date): Promise<void> {
    const s = this.store.t.sessions.find((x) => x.tenantId === this.tenantId && x.id === id);
    if (s) s.lastRefreshedAt = at;
    return ok(undefined);
  }
  revoke(_tx: TxHandle, id: string, reason: RevokeReason, at: Date): Promise<boolean> {
    const s = this.store.t.sessions.find((x) => x.tenantId === this.tenantId && x.id === id && x.state === 'ACTIVE');
    if (!s) return ok(false);
    this.revokeRow(s, reason, at);
    return ok(true);
  }
  revokeAllForOperator(_tx: TxHandle, operatorId: string, reason: RevokeReason, at: Date): Promise<string[]> {
    const rows = this.store.t.sessions.filter((x) => x.tenantId === this.tenantId && x.operatorId === operatorId && x.state === 'ACTIVE');
    for (const s of rows) this.revokeRow(s, reason, at);
    return ok(rows.map((s) => s.id).sort());
  }
  listRevokedSince(tenantId: string, since: Date, limit: number): Promise<Array<{ id: string; operatorId: string; revokedAt: Date; reason: RevokeReason }>> {
    const rows = this.store.t.sessions
      .filter((s) => s.tenantId === tenantId && s.revokedAt !== null && s.revokedAt >= since)
      .sort((a, b) => (a.revokedAt!.getTime() - b.revokedAt!.getTime()) || a.id.localeCompare(b.id))
      .slice(0, limit);
    return ok(rows.map((s) => ({ id: s.id, operatorId: s.operatorId, revokedAt: new Date(s.revokedAt!), reason: s.revokedReason ?? 'LOGOUT' })));
  }
  countActive(tenantId: string, now: Date): Promise<number> {
    return ok(this.store.t.sessions.filter((s) => s.tenantId === tenantId && s.state === 'ACTIVE' && s.expiresAt > now).length);
  }
}

export class InMemoryRefreshTokenRepository implements RefreshTokenRepository {
  constructor(private readonly store: InMemoryAuthStore, private readonly tenantId: string) {}
  insert(_tx: TxHandle, t: { id: string; tenantId: string; sessionId: string; tokenHash: string; parentId: string | null; issuedAt: Date; expiresAt: Date }): Promise<void> {
    if (!this.store.t.sessions.some((s) => s.id === t.sessionId)) throw new Error('foreign key violation: refresh_tokens_sessionId_fkey');
    if (this.store.t.refreshTokens.some((r) => r.tenantId === t.tenantId && r.tokenHash === t.tokenHash)) throw new Error('unique violation: tokenHash');
    this.store.t.refreshTokens.push({ ...t, rotatedAt: null, successorId: null, successorSealed: null, successorUsedAt: null, revokedAt: null });
    return ok(undefined);
  }
  findByHash(tenantId: string, tokenHash: string): Promise<RefreshTokenRecord | null> {
    const r = this.store.t.refreshTokens.find((x) => x.tenantId === tenantId && x.tokenHash === tokenHash);
    if (!r) return ok(null);
    return ok(copy({ id: r.id, sessionId: r.sessionId, tokenHash: r.tokenHash, parentId: r.parentId, issuedAt: r.issuedAt, expiresAt: r.expiresAt,
      rotatedAt: r.rotatedAt, successorId: r.successorId, successorSealed: r.successorSealed, successorUsedAt: r.successorUsedAt, revokedAt: r.revokedAt }));
  }
  rotate(_tx: TxHandle, id: string, at: Date, successorId: string, successorSealed: string): Promise<boolean> {
    const r = this.store.t.refreshTokens.find((x) => x.tenantId === this.tenantId && x.id === id && x.rotatedAt === null && x.revokedAt === null && x.expiresAt > at);
    if (!r) return ok(false);
    r.rotatedAt = at; r.successorId = successorId; r.successorSealed = successorSealed;
    return ok(true);
  }
  markSuccessorUsed(_tx: TxHandle, parentId: string, at: Date): Promise<void> {
    const r = this.store.t.refreshTokens.find((x) => x.tenantId === this.tenantId && x.id === parentId && x.successorUsedAt === null);
    if (r) { r.successorUsedAt = at; r.successorSealed = null; }
    return ok(undefined);
  }
  pruneExpired(before: Date): Promise<number> {
    const n = this.store.t.refreshTokens.length;
    this.store.t.refreshTokens = this.store.t.refreshTokens.filter((r) => r.tenantId !== this.tenantId || r.expiresAt >= before);
    return ok(n - this.store.t.refreshTokens.length);
  }
  clearSuccessorsRotatedBefore(before: Date): Promise<number> {
    let n = 0;
    for (const r of this.store.t.refreshTokens) {
      if (r.tenantId === this.tenantId && r.rotatedAt !== null && r.rotatedAt < before && r.successorSealed !== null) { r.successorSealed = null; n += 1; }
    }
    return ok(n);
  }
}

export class InMemorySigningKeyRepository implements SigningKeyRepository {
  constructor(private readonly store: InMemoryAuthStore) {}
  listPublished(tenantId: string): Promise<SigningKeyRecord[]> {
    return ok(this.store.t.signingKeys
      .filter((k) => k.tenantId === tenantId && k.status !== 'RETIRED')
      .sort((a, b) => (a.createdAt.getTime() - b.createdAt.getTime()) || a.kid.localeCompare(b.kid))
      .map((k) => copy({ kid: k.kid, publicJwk: k.publicJwk, privateKeySealed: k.privateKeySealed, status: k.status, createdAt: k.createdAt,
        activatedAt: k.activatedAt, retiringAt: k.retiringAt })));
  }
  insert(_tx: TxHandle, key: { kid: string; tenantId: string; publicJwk: unknown; privateKeySealed: string; status: 'NEXT' | 'ACTIVE'; at: Date }): Promise<void> {
    if (this.store.t.signingKeys.some((k) => k.tenantId === key.tenantId && k.status === key.status)) throw new Error(`unique violation: signing_keys_one_${key.status.toLowerCase()}`);
    this.store.t.signingKeys.push({ kid: key.kid, tenantId: key.tenantId, publicJwk: copy(key.publicJwk), privateKeySealed: key.privateKeySealed,
      status: key.status, createdAt: key.at, activatedAt: key.status === 'ACTIVE' ? key.at : null, retiringAt: null, retiredAt: null });
    return ok(undefined);
  }
  promoteNext(_tx: TxHandle, tenantId: string, at: Date): Promise<boolean> {
    const next = this.store.t.signingKeys.find((k) => k.tenantId === tenantId && k.status === 'NEXT');
    if (!next) return ok(false);
    for (const k of this.store.t.signingKeys) if (k.tenantId === tenantId && k.status === 'ACTIVE') { k.status = 'RETIRING'; k.retiringAt = at; }
    next.status = 'ACTIVE'; next.activatedAt = at;
    return ok(true);
  }
  retireOlderThan(_tx: TxHandle, tenantId: string, retiringBefore: Date, at: Date): Promise<number> {
    let n = 0;
    for (const k of this.store.t.signingKeys) {
      if (k.tenantId === tenantId && k.status === 'RETIRING' && k.retiringAt !== null && k.retiringAt < retiringBefore) { k.status = 'RETIRED'; k.retiredAt = at; n += 1; }
    }
    return ok(n);
  }
}

export class InMemoryRiskAcceptanceRepository implements RiskAcceptanceRepository {
  constructor(private readonly store: InMemoryAuthStore) {}
  insert(_tx: TxHandle, r: RiskAcceptanceRecord & { correlationId: string }): Promise<void> { this.store.t.risks.push(copy(r)); return ok(undefined); }
  newestPerItem(tenantId: string): Promise<RiskAcceptanceRecord[]> {
    const newest = new Map<string, RiskAcceptanceRecord & { correlationId: string }>();
    for (const r of this.store.t.risks.filter((x) => x.tenantId === tenantId)) {
      const cur = newest.get(r.item);
      if (!cur || r.acceptedAt > cur.acceptedAt || (r.acceptedAt.getTime() === cur.acceptedAt.getTime() && r.id > cur.id)) newest.set(r.item, r);
    }
    return ok([...newest.values()].sort((a, b) => a.item.localeCompare(b.item)).map((r) => copy({ id: r.id, tenantId: r.tenantId,
      operatorId: r.operatorId, item: r.item, statementVersion: r.statementVersion, statementSha256: r.statementSha256, acceptedAt: r.acceptedAt, stepUpAt: r.stepUpAt })));
  }
}

export class InMemoryStoredReplyExpiry implements StoredReplyExpiry {
  constructor(private readonly store: InMemoryAuthStore) {}
  eraseBefore(tenantId: string, subjects: ReadonlyArray<string>, before: Date): Promise<number> {
    let n = 0;
    for (const r of this.store.t.storedCommands) {
      const expired = typeof r.response === 'object' && r.response !== null && 'expired' in r.response;
      if (r.tenantId === tenantId && subjects.includes(r.subject) && r.createdAt < before && !expired) { r.response = { expired: true }; n += 1; }
    }
    return ok(n);
  }
}
```

`v2/services/auth/test/fakes/doubles.ts`:

```ts
// Doubles of the non-repository auth ports (contracts §6.1(e) + C4) for application tests.
import { err, ok, type Result } from '@jeeta/kernel';
import type { AccessTokenClaims, AppError, JwksDocument, MetaRiskAcceptedValue } from '@jeeta/contracts';
import type { ControlPublisher } from '../../src/application/ports/control-publisher.port';
import type { JwksPublisher } from '../../src/application/ports/jwks-publisher.port';
import type { OpaqueTokens } from '../../src/application/ports/opaque-tokens.port';
import type { PasswordHasher } from '../../src/application/ports/password-hasher.port';
import type { QrRenderer } from '../../src/application/ports/qr-renderer.port';
import type { SealAad, SecretSealer } from '../../src/application/ports/secret-sealer.port';
import type { SigningKeyRecord } from '../../src/application/ports/signing-key.repository.port';
import type { TokenSigner } from '../../src/application/ports/token-signer.port';

const appError = (code: AppError['code'], message: string): AppError => ({ code, message, retriable: false });

/** "hash:<plain>" — no bcrypt cost in unit tests; dummyVerify calls are counted (constant-time path). */
export class FakePasswordHasher implements PasswordHasher {
  dummyCalls = 0;
  hash(plain: string): Promise<string> { return Promise.resolve(`hash:${plain}`); }
  verify(plain: string, hash: string): Promise<boolean> { return Promise.resolve(hash === `hash:${plain}`); }
  dummyVerify(): Promise<void> { this.dummyCalls += 1; return Promise.resolve(); }
}

/** Seals as "sealed[<aad>]<plain>": opening with any other AAD fails, so a test proves every value is bound to its row. */
export class FakeSecretSealer implements SecretSealer {
  private readonly prefix = (a: SealAad): string => `sealed[${a.tenantId}|auth|${a.table}|${a.column}|${a.rowId}]`;
  seal(plain: string, aad: SealAad): string { return `${this.prefix(aad)}${plain}`; }
  open(sealed: string, aad: SealAad): Result<string, AppError> {
    const p = this.prefix(aad);
    return sealed.startsWith(p) ? ok(sealed.slice(p.length)) : err(appError('COMMON_INTERNAL', 'a sealed value could not be opened'));
  }
}

/** Deterministic opaque tokens: tok-001-xxxx, tok-002-xxxx in order (≥ 40 chars to pass the request schemas); digest = "sha:<token>". */
export class FakeOpaqueTokens implements OpaqueTokens {
  private n = 0;
  mint(): string { this.n += 1; return `tok-${String(this.n).padStart(3, '0')}-${'x'.repeat(40)}`; }
  digest(token: string): string { return `sha:${token}`; }
}

/** Signs "jwt(<kid>):<claims json>"; signed claims are kept for assertions. */
export class FakeTokenSigner implements TokenSigner {
  signed: AccessTokenClaims[] = [];
  private kids: string[] = [];
  private active: string | null = null;
  private generated = 0;
  selfTestResult: Result<{ kid: string; durationMs: number }, AppError> | null = null;
  constructor(private readonly kidDay = '20261002') {}
  sign(claims: AccessTokenClaims, kid: string): Promise<Result<string, AppError>> {
    if (!this.kids.includes(kid)) return Promise.resolve(err(appError('AUTH_KEYS_UNAVAILABLE', 'not loaded')));
    this.signed.push(claims);
    return Promise.resolve(ok(`jwt(${kid}):${JSON.stringify(claims)}`));
  }
  selfTest(): Promise<Result<{ kid: string; durationMs: number }, AppError>> {
    if (this.selfTestResult) return Promise.resolve(this.selfTestResult);
    return Promise.resolve(this.active ? ok({ kid: this.active, durationMs: 1 }) : err(appError('AUTH_KEYS_UNAVAILABLE', 'no active key')));
  }
  loadedKeys(): { kids: string[]; activeKid: string | null } { return { kids: [...this.kids], activeKid: this.active }; }
  reload(keys: SigningKeyRecord[]): Promise<void> {
    this.kids = keys.filter((k) => k.status !== 'RETIRED').map((k) => k.kid).sort();
    this.active = keys.find((k) => k.status === 'ACTIVE')?.kid ?? null;
    return Promise.resolve();
  }
  generateKeyPair(): Promise<{ kid: string; publicJwk: unknown; privatePkcs8Pem: string }> {
    this.generated += 1;
    const kid = `k-${this.kidDay}-${this.generated.toString(16).padStart(6, '0')}`;
    return Promise.resolve({ kid, privatePkcs8Pem: `pem-${kid}`,
      publicJwk: { kty: 'OKP', crv: 'Ed25519', x: 'A'.repeat(43), kid, alg: 'EdDSA', use: 'sig' } });
  }
}

export class FakeJwksPublisher implements JwksPublisher {
  docs: JwksDocument[] = [];
  failNext = false;
  publish(doc: JwksDocument): Promise<Result<{ revision: number }, AppError>> {
    if (this.failNext) { this.failNext = false; return Promise.resolve(err(appError('BUS_UNAVAILABLE', 'kv down'))); }
    this.docs.push(doc);
    return Promise.resolve(ok({ revision: this.docs.length }));
  }
}

export class FakeControlPublisher implements ControlPublisher {
  value: MetaRiskAcceptedValue | null = null;
  puts = 0;
  failNext = false;
  publishMetaRiskAccepted(value: MetaRiskAcceptedValue): Promise<Result<{ revision: number }, AppError>> {
    if (this.failNext) { this.failNext = false; return Promise.resolve(err(appError('BUS_UNAVAILABLE', 'kv down'))); }
    this.value = value; this.puts += 1;
    return Promise.resolve(ok({ revision: this.puts }));
  }
  currentMetaRiskAccepted(): Promise<MetaRiskAcceptedValue | null> { return Promise.resolve(this.value); }
}

export class FakeQrRenderer implements QrRenderer {
  svg(text: string): Promise<string> { return Promise.resolve(`<svg data-text="${text.length}"></svg>`); }
}
```

- [ ] **Step 5: Run it and see it pass**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs test/contracts`   Expected: PASS, 11 tests in `auth repositories [memory]`. Then `pnpm --filter @jeeta/auth exec tsc -p tsconfig.json` exits 0.

- [ ] **Step 6: Commit**

```bash
git add services/auth/src/application/ports services/auth/test/fakes services/auth/test/contracts
git commit -m "feat(v2-auth): auth ports, in-memory fakes and the repository contract suite"
```

---

### Task 8: Postgres adapters of the repository ports

Spec §11.1 ("Depo erişimi yalnız `adapters/outbound/` içindedir"; every query carries the tenant), §13.1 (the same suite against Postgres), §13.2 rule 5 (the generated client only here) and rule 6; contracts §6.1(b) statements with C2, §3.4 `txOf`, D1. Every statement of this task ran in scratch on 2026-10-02 against Prisma 7.10.0 + `@prisma/adapter-pg` + PostgreSQL 16.15 (Date and `text[]` parameters, `RETURNING` through `$queryRawUnsafe`, the CHECKs, the append-only trigger, the cascade), and the suite below passed 11/11 on both sides.

**Files:**
- Create: `v2/services/auth/src/adapters/outbound/persistence/operator.pg.ts`, `challenge.pg.ts`, `session.pg.ts`, `refresh-token.pg.ts`, `signing-key.pg.ts`, `risk-acceptance.pg.ts`, `stored-reply-expiry.pg.ts`
- Test: `v2/services/auth/test/contracts/auth-repositories.pg.contract.spec.ts`

**Interfaces:**
- Consumes: `txOf<TTx>(handle: TxHandle): TTx` from `@jeeta/persistence-pg` (plan 01b); `createPrismaClient`, `type Prisma`, `type PrismaClient` (Task 6); the ports and `authRepositoryCases`, `memoryRepos`, `AuthRepos` (Task 7); `startPostgres`, `createTestSchema`, `requireDocker`, `describeRepositoryContract` from `@jeeta/test-kit`.
- Produces: `PgOperatorRepository`, `PgChallengeRepository`, `PgSessionRepository`, `PgRefreshTokenRepository` (each `constructor(db: PrismaClient, tenantId: string)`), `PgSigningKeyRepository`, `PgRiskAcceptanceRepository`, `PgStoredReplyExpiry` (each `constructor(db: PrismaClient)`), each implementing its port.

- [ ] **Step 1: Write the failing test**

`v2/services/auth/test/contracts/auth-repositories.pg.contract.spec.ts`:

```ts
import { resolve } from 'node:path';
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import type { TxHandle } from '@jeeta/persistence';
import { createTestSchema, describeRepositoryContract, requireDocker, startPostgres, type PgContainer, type TestSchema } from '@jeeta/test-kit';
import { createPrismaClient } from '../../src/adapters/outbound/persistence/prisma-client';
import { PgChallengeRepository } from '../../src/adapters/outbound/persistence/challenge.pg';
import { PgOperatorRepository } from '../../src/adapters/outbound/persistence/operator.pg';
import { PgRefreshTokenRepository } from '../../src/adapters/outbound/persistence/refresh-token.pg';
import { PgRiskAcceptanceRepository } from '../../src/adapters/outbound/persistence/risk-acceptance.pg';
import { PgSessionRepository } from '../../src/adapters/outbound/persistence/session.pg';
import { PgSigningKeyRepository } from '../../src/adapters/outbound/persistence/signing-key.pg';
import { PgStoredReplyExpiry } from '../../src/adapters/outbound/persistence/stored-reply-expiry.pg';
import { authRepositoryCases, memoryRepos, type AuthRepos } from './auth-repositories.contract';

jest.setTimeout(120_000);
const T = DEFAULT_TENANT_ID;

describeRepositoryContract<AuthRepos>('auth repositories', {
  memory: () => Promise.resolve(memoryRepos()),
  postgres: async () => {
    await requireDocker();
    const pg: PgContainer = await startPostgres();
    const schema: TestSchema = await createTestSchema(pg, { service: 'auth', serviceDir: resolve(__dirname, '../..') });
    const prisma = createPrismaClient(schema.runtimeUrl, { max: 5, schema: schema.schema });
    const subject: AuthRepos = {
      operators: new PgOperatorRepository(prisma, T), challenges: new PgChallengeRepository(prisma, T), sessions: new PgSessionRepository(prisma, T),
      refreshTokens: new PgRefreshTokenRepository(prisma, T), signingKeys: new PgSigningKeyRepository(prisma), risks: new PgRiskAcceptanceRepository(prisma),
      storedReplies: new PgStoredReplyExpiry(prisma),
      tx: (fn) => prisma.$transaction((t) => fn(t as unknown as TxHandle)),
      putStoredCommand: async (row) => {
        await prisma.$executeRawUnsafe(
          `INSERT INTO "processed_commands" ("tenantId", "subject", "idempotencyKey", "requestHash", "response", "createdAt") VALUES ($1, $2, $3, $4, $5::jsonb, $6)`,
          T, row.subject, row.idempotencyKey, 'h', JSON.stringify(row.response), row.createdAt);
      },
      readStoredCommand: async (subject, key) => (await prisma.$queryRawUnsafe<Array<{ response: unknown }>>(
        `SELECT "response" FROM "processed_commands" WHERE "tenantId" = $1 AND "subject" = $2 AND "idempotencyKey" = $3`, T, subject, key))[0]?.response,
    };
    return { subject, dispose: async () => { await prisma.$disconnect(); await schema.drop(); await pg.stop(); } };
  },
}, authRepositoryCases);
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.contract.config.cjs --runInBand test/contracts/auth-repositories.pg.contract.spec.ts`   Expected: FAIL with `Cannot find module '../../src/adapters/outbound/persistence/challenge.pg'`.

- [ ] **Step 3: Implement**

`v2/services/auth/src/adapters/outbound/persistence/operator.pg.ts`:

```ts
import { txOf } from '@jeeta/persistence-pg';
import type { TxHandle } from '@jeeta/persistence';
import type { OperatorRecord, OperatorRepository } from '../../../application/ports/operator.repository.port';
import type { Prisma, PrismaClient } from './prisma-client';

type Row = {
  id: string; tenantId: string; email: string; passwordHash: string; name: string; status: string; failedLogins: number;
  lockedUntil: Date | null; lastLoginAt: Date | null; twoFactorEnabled: boolean; twoFactorSecret: string | null;
  twoFactorBackupCodes: string[]; twoFactorLastStep: number | null; passwordChangedAt: Date;
};
const toRecord = (r: Row): OperatorRecord => ({
  id: r.id, tenantId: r.tenantId, email: r.email, passwordHash: r.passwordHash, name: r.name,
  status: r.status === 'INACTIVE' ? 'INACTIVE' : 'ACTIVE', failedLogins: r.failedLogins, lockedUntil: r.lockedUntil,
  lastLoginAt: r.lastLoginAt, twoFactorEnabled: r.twoFactorEnabled, twoFactorSecret: r.twoFactorSecret,
  twoFactorBackupCodes: [...r.twoFactorBackupCodes], twoFactorLastStep: r.twoFactorLastStep, passwordChangedAt: r.passwordChangedAt,
});
const tx = (h: TxHandle): Prisma.TransactionClient => txOf<Prisma.TransactionClient>(h);

/** `operators` (contracts §6.1(b)). Every statement carries the configured tenant (spec §11.1, fitness rule 6). */
export class PgOperatorRepository implements OperatorRepository {
  constructor(private readonly db: PrismaClient, private readonly tenantId: string) {}

  async findByEmail(tenantId: string, email: string): Promise<OperatorRecord | null> {
    const r = await this.db.operator.findFirst({ where: { tenantId, email } });
    return r ? toRecord(r) : null;
  }

  async findById(tenantId: string, id: string): Promise<OperatorRecord | null> {
    const r = await this.db.operator.findFirst({ where: { tenantId, id } });
    return r ? toRecord(r) : null;
  }

  async insert(h: TxHandle, op: { id: string; tenantId: string; email: string; passwordHash: string; name: string; at: Date }): Promise<void> {
    await tx(h).operator.create({
      data: { id: op.id, tenantId: op.tenantId, email: op.email, passwordHash: op.passwordHash, name: op.name,
        passwordChangedAt: op.at, createdAt: op.at, updatedAt: op.at },
    });
  }

  async deleteByEmail(h: TxHandle, tenantId: string, email: string): Promise<boolean> {
    const { count } = await tx(h).operator.deleteMany({ where: { tenantId, email } });
    return count > 0;
  }

  async recordFailedLogin(h: TxHandle, id: string, threshold: number, lockedUntil: Date): Promise<{ failedLogins: number; lockedUntil: Date | null }> {
    // contracts §6.1(b) "failed login": reaching the threshold locks AND resets the counter (spec §7.1 known defect fixed).
    const rows = await tx(h).$queryRawUnsafe<Array<{ failedLogins: number; lockedUntil: Date | null }>>(
      `UPDATE "operators" SET
         "failedLogins" = CASE WHEN "failedLogins" + 1 >= $2 THEN 0 ELSE "failedLogins" + 1 END,
         "lockedUntil"  = CASE WHEN "failedLogins" + 1 >= $2 THEN $3 ELSE "lockedUntil" END,
         "updatedAt" = CURRENT_TIMESTAMP
       WHERE "id" = $1 AND "tenantId" = $4 RETURNING "failedLogins", "lockedUntil"`,
      id, threshold, lockedUntil, this.tenantId);
    const row = rows[0];
    if (!row) throw new Error(`recordFailedLogin: operator ${id} not found`);
    return { failedLogins: row.failedLogins, lockedUntil: row.lockedUntil };
  }

  async recordSuccessfulLogin(h: TxHandle, id: string, at: Date): Promise<void> {
    await tx(h).operator.updateMany({ where: { tenantId: this.tenantId, id }, data: { failedLogins: 0, lockedUntil: null, lastLoginAt: at } });
  }

  async claimTotpStep(h: TxHandle, id: string, step: number): Promise<boolean> {
    // contracts §6.1(b) "claim a TOTP step": 1 row = accepted; a step not newer than the last one is a replay.
    const n = await tx(h).$executeRawUnsafe(
      `UPDATE "operators" SET "twoFactorLastStep" = $2, "updatedAt" = CURRENT_TIMESTAMP
       WHERE "id" = $1 AND "tenantId" = $3 AND ("twoFactorLastStep" IS NULL OR "twoFactorLastStep" < $2)`,
      id, step, this.tenantId);
    return n === 1;
  }

  async consumeBackupCode(h: TxHandle, id: string, codeHash: string): Promise<boolean> {
    const n = await tx(h).$executeRawUnsafe(
      `UPDATE "operators" SET "twoFactorBackupCodes" = array_remove("twoFactorBackupCodes", $2), "updatedAt" = CURRENT_TIMESTAMP
       WHERE "id" = $1 AND "tenantId" = $3 AND $2 = ANY("twoFactorBackupCodes")`,
      id, codeHash, this.tenantId);
    return n === 1;
  }

  async enableTotp(h: TxHandle, id: string, sealedSecret: string, backupCodeHashes: string[], step: number): Promise<void> {
    await tx(h).operator.updateMany({
      where: { tenantId: this.tenantId, id },
      data: { twoFactorEnabled: true, twoFactorSecret: sealedSecret, twoFactorBackupCodes: backupCodeHashes, twoFactorLastStep: step },
    });
  }

  async clearTotp(h: TxHandle, id: string): Promise<void> {
    await tx(h).operator.updateMany({
      where: { tenantId: this.tenantId, id },
      data: { twoFactorEnabled: false, twoFactorSecret: null, twoFactorBackupCodes: [], twoFactorLastStep: null },
    });
  }

  async setPassword(h: TxHandle, id: string, passwordHash: string, at: Date): Promise<void> {
    await tx(h).operator.updateMany({ where: { tenantId: this.tenantId, id }, data: { passwordHash, passwordChangedAt: at } });
  }
}
```

`v2/services/auth/src/adapters/outbound/persistence/challenge.pg.ts`:

```ts
import { txOf } from '@jeeta/persistence-pg';
import type { TxHandle } from '@jeeta/persistence';
import type { ChallengeRecord, ChallengeRepository } from '../../../application/ports/challenge.repository.port';
import type { Prisma, PrismaClient } from './prisma-client';

type Row = {
  id: string; tenantId: string; operatorId: string; purpose: string; sessionId: string | null; pendingSecret: string | null;
  expiresAt: Date; attempts: number; consumedAt: Date | null;
};
const toRecord = (r: Row): ChallengeRecord => ({
  id: r.id, tenantId: r.tenantId, operatorId: r.operatorId, purpose: r.purpose === 'ENROLMENT' ? 'ENROLMENT' : 'LOGIN',
  sessionId: r.sessionId, pendingSecret: r.pendingSecret, expiresAt: r.expiresAt, attempts: r.attempts, consumedAt: r.consumedAt,
});
const tx = (h: TxHandle): Prisma.TransactionClient => txOf<Prisma.TransactionClient>(h);
const COLUMNS = `"id", "tenantId", "operatorId", "purpose", "sessionId", "pendingSecret", "expiresAt", "attempts", "consumedAt"`;

/** `two_factor_challenges` (contracts §6.1(b)): the opaque, single-use, 5-minute login stage (spec §7.1). */
export class PgChallengeRepository implements ChallengeRepository {
  constructor(private readonly db: PrismaClient, private readonly tenantId: string) {}

  async create(h: TxHandle, c: { id: string; tenantId: string; operatorId: string; challengeHash: string; purpose: 'LOGIN' | 'ENROLMENT'; sessionId: string | null; expiresAt: Date; userAgent: string | null }): Promise<void> {
    await tx(h).twoFactorChallenge.create({
      data: { id: c.id, tenantId: c.tenantId, operatorId: c.operatorId, challengeHash: c.challengeHash, purpose: c.purpose,
        sessionId: c.sessionId, expiresAt: c.expiresAt, userAgent: c.userAgent },
    });
  }

  async findLive(tenantId: string, challengeHash: string, now: Date): Promise<ChallengeRecord | null> {
    const r = await this.db.twoFactorChallenge.findFirst({ where: { tenantId, challengeHash, consumedAt: null, expiresAt: { gt: now } } });
    return r ? toRecord(r) : null;
  }

  async findByHash(tenantId: string, challengeHash: string): Promise<ChallengeRecord | null> {
    const r = await this.db.twoFactorChallenge.findFirst({ where: { tenantId, challengeHash } });
    return r ? toRecord(r) : null;
  }

  async setPendingSecret(h: TxHandle, id: string, sealedSecret: string): Promise<void> {
    await tx(h).twoFactorChallenge.updateMany({ where: { tenantId: this.tenantId, id, consumedAt: null }, data: { pendingSecret: sealedSecret } });
  }

  async recordWrongCode(h: TxHandle, id: string, maxAttempts: number, at: Date): Promise<{ attempts: number; dead: boolean }> {
    // contracts §6.1(b) "wrong code on a challenge": the challenge dies at maxAttempts.
    const rows = await tx(h).$queryRawUnsafe<Array<{ attempts: number; consumedAt: Date | null }>>(
      `UPDATE "two_factor_challenges" SET "attempts" = "attempts" + 1,
         "consumedAt" = CASE WHEN "attempts" + 1 >= $2 THEN $3 ELSE "consumedAt" END
       WHERE "id" = $1 AND "tenantId" = $4 AND "consumedAt" IS NULL RETURNING "attempts", "consumedAt"`,
      id, maxAttempts, at, this.tenantId);
    const row = rows[0];
    return row ? { attempts: row.attempts, dead: row.consumedAt !== null } : { attempts: maxAttempts, dead: true };
  }

  async consume(h: TxHandle, tenantId: string, challengeHash: string, at: Date): Promise<ChallengeRecord | null> {
    // contracts §6.1(b) "consume a challenge": 1 row = consumed (single use, not expired).
    const rows = await tx(h).$queryRawUnsafe<Row[]>(
      `UPDATE "two_factor_challenges" SET "consumedAt" = $3
       WHERE "tenantId" = $1 AND "challengeHash" = $2 AND "consumedAt" IS NULL AND "expiresAt" > $3
       RETURNING ${COLUMNS}`,
      tenantId, challengeHash, at);
    const row = rows[0];
    return row ? toRecord(row) : null;
  }

  async pruneExpired(before: Date): Promise<number> {
    const { count } = await this.db.twoFactorChallenge.deleteMany({ where: { tenantId: this.tenantId, expiresAt: { lt: before } } });
    return count;
  }
}
```

`v2/services/auth/src/adapters/outbound/persistence/session.pg.ts`:

```ts
import { txOf } from '@jeeta/persistence-pg';
import type { TxHandle } from '@jeeta/persistence';
import type { RevokeReason, SessionRecord, SessionRepository } from '../../../application/ports/session.repository.port';
import type { Prisma, PrismaClient } from './prisma-client';

const REASONS: readonly RevokeReason[] = ['LOGOUT', 'PASSWORD_CHANGED', 'TOTP_CHANGED', 'REFRESH_REUSE', 'OPERATOR_RESEEDED'];
const asReason = (v: string | null): RevokeReason | null => (v !== null && (REASONS as readonly string[]).includes(v) ? (v as RevokeReason) : null);
type Row = {
  id: string; tenantId: string; operatorId: string; state: string; method: string; authTime: Date; stepUpAt: Date | null;
  expiresAt: Date; revokedAt: Date | null; revokedReason: string | null;
};
const toRecord = (r: Row): SessionRecord => ({
  id: r.id, tenantId: r.tenantId, operatorId: r.operatorId, state: r.state === 'REVOKED' ? 'REVOKED' : 'ACTIVE',
  method: r.method === 'BACKUP_CODE' ? 'BACKUP_CODE' : 'TOTP', authTime: r.authTime, stepUpAt: r.stepUpAt,
  expiresAt: r.expiresAt, revokedAt: r.revokedAt, revokedReason: asReason(r.revokedReason),
});
const tx = (h: TxHandle): Prisma.TransactionClient => txOf<Prisma.TransactionClient>(h);

/** `sessions` = the refresh-token family roots (spec §7.1 "aile kökü açık bir sessions satırıdır"). */
export class PgSessionRepository implements SessionRepository {
  constructor(private readonly db: PrismaClient, private readonly tenantId: string) {}

  async create(h: TxHandle, s: { id: string; tenantId: string; operatorId: string; method: SessionRecord['method']; authTime: Date; expiresAt: Date; userAgent: string | null }): Promise<void> {
    await tx(h).session.create({
      data: { id: s.id, tenantId: s.tenantId, operatorId: s.operatorId, method: s.method, authTime: s.authTime,
        expiresAt: s.expiresAt, userAgent: s.userAgent, createdAt: s.authTime },
    });
  }

  async findById(tenantId: string, id: string): Promise<SessionRecord | null> {
    const r = await this.db.session.findFirst({ where: { tenantId, id } });
    return r ? toRecord(r) : null;
  }

  async recordStepUp(h: TxHandle, id: string, at: Date): Promise<boolean> {
    // contracts §6.1(b) "step-up": 1 row = recorded (ACTIVE, not expired).
    const n = await tx(h).$executeRawUnsafe(
      `UPDATE "sessions" SET "stepUpAt" = $2 WHERE "id" = $1 AND "tenantId" = $3 AND "state" = 'ACTIVE' AND "expiresAt" > $2`,
      id, at, this.tenantId);
    return n === 1;
  }

  async touchRefreshed(h: TxHandle, id: string, at: Date): Promise<void> {
    await tx(h).session.updateMany({ where: { tenantId: this.tenantId, id }, data: { lastRefreshedAt: at } });
  }

  async revoke(h: TxHandle, id: string, reason: RevokeReason, at: Date): Promise<boolean> {
    const t = tx(h);
    const { count } = await t.session.updateMany({
      where: { tenantId: this.tenantId, id, state: 'ACTIVE' },
      data: { state: 'REVOKED', revokedAt: at, revokedReason: reason },
    });
    if (count === 0) return false;
    await t.refreshToken.updateMany({ where: { tenantId: this.tenantId, sessionId: id, revokedAt: null }, data: { revokedAt: at, successorSealed: null } });
    return true;
  }

  async revokeAllForOperator(h: TxHandle, operatorId: string, reason: RevokeReason, at: Date): Promise<string[]> {
    const t = tx(h);
    const rows = await t.$queryRawUnsafe<Array<{ id: string }>>(
      `UPDATE "sessions" SET "state" = 'REVOKED', "revokedAt" = $3, "revokedReason" = $4
       WHERE "tenantId" = $1 AND "operatorId" = $2 AND "state" = 'ACTIVE' RETURNING "id"`,
      this.tenantId, operatorId, at, reason);
    const ids = rows.map((r) => r.id).sort();
    if (ids.length > 0) {
      await t.refreshToken.updateMany({
        where: { tenantId: this.tenantId, sessionId: { in: ids }, revokedAt: null },
        data: { revokedAt: at, successorSealed: null },
      });
    }
    return ids;
  }

  async listRevokedSince(tenantId: string, since: Date, limit: number): Promise<Array<{ id: string; operatorId: string; revokedAt: Date; reason: RevokeReason }>> {
    // contracts §6.1(b) "revoked-sessions query".
    const rows = await this.db.$queryRawUnsafe<Array<{ id: string; operatorId: string; revokedAt: Date; revokedReason: string | null }>>(
      `SELECT "id", "operatorId", "revokedAt", "revokedReason" FROM "sessions"
       WHERE "tenantId" = $1 AND "revokedAt" >= $2 ORDER BY "revokedAt" ASC, "id" ASC LIMIT $3`,
      tenantId, since, limit);
    return rows.map((r) => ({ id: r.id, operatorId: r.operatorId, revokedAt: r.revokedAt, reason: asReason(r.revokedReason) ?? 'LOGOUT' }));
  }

  countActive(tenantId: string, now: Date): Promise<number> {
    return this.db.session.count({ where: { tenantId, state: 'ACTIVE', expiresAt: { gt: now } } });
  }
}
```

`v2/services/auth/src/adapters/outbound/persistence/refresh-token.pg.ts`:

```ts
import { txOf } from '@jeeta/persistence-pg';
import type { TxHandle } from '@jeeta/persistence';
import type { RefreshTokenRecord, RefreshTokenRepository } from '../../../application/ports/refresh-token.repository.port';
import type { Prisma, PrismaClient } from './prisma-client';

const tx = (h: TxHandle): Prisma.TransactionClient => txOf<Prisma.TransactionClient>(h);

/** `refresh_tokens` (contracts §6.1(b)): opaque tokens stored as SHA-256, rotated atomically. */
export class PgRefreshTokenRepository implements RefreshTokenRepository {
  constructor(private readonly db: PrismaClient, private readonly tenantId: string) {}

  async insert(h: TxHandle, t: { id: string; tenantId: string; sessionId: string; tokenHash: string; parentId: string | null; issuedAt: Date; expiresAt: Date }): Promise<void> {
    await tx(h).refreshToken.create({ data: { id: t.id, tenantId: t.tenantId, sessionId: t.sessionId, tokenHash: t.tokenHash,
      parentId: t.parentId, issuedAt: t.issuedAt, expiresAt: t.expiresAt } });
  }

  async findByHash(tenantId: string, tokenHash: string): Promise<RefreshTokenRecord | null> {
    const r = await this.db.refreshToken.findFirst({ where: { tenantId, tokenHash } });
    if (!r) return null;
    return { id: r.id, sessionId: r.sessionId, tokenHash: r.tokenHash, parentId: r.parentId, issuedAt: r.issuedAt, expiresAt: r.expiresAt,
      rotatedAt: r.rotatedAt, successorId: r.successorId, successorSealed: r.successorSealed, successorUsedAt: r.successorUsedAt, revokedAt: r.revokedAt };
  }

  async rotate(h: TxHandle, id: string, at: Date, successorId: string, successorSealed: string): Promise<boolean> {
    // contracts §6.1(b) "rotate": 1 row = rotated; 0 = a tolerance replay or a reuse (spec §7.1, the atomic fix of v1).
    const n = await tx(h).$executeRawUnsafe(
      `UPDATE "refresh_tokens" SET "rotatedAt" = $2, "successorId" = $3, "successorSealed" = $4
       WHERE "id" = $1 AND "tenantId" = $5 AND "rotatedAt" IS NULL AND "revokedAt" IS NULL AND "expiresAt" > $2`,
      id, at, successorId, successorSealed, this.tenantId);
    return n === 1;
  }

  async markSuccessorUsed(h: TxHandle, parentId: string, at: Date): Promise<void> {
    await tx(h).refreshToken.updateMany({
      where: { tenantId: this.tenantId, id: parentId, successorUsedAt: null },
      data: { successorUsedAt: at, successorSealed: null },
    });
  }

  async pruneExpired(before: Date): Promise<number> {
    const { count } = await this.db.refreshToken.deleteMany({ where: { tenantId: this.tenantId, expiresAt: { lt: before } } });
    return count;
  }

  async clearSuccessorsRotatedBefore(before: Date): Promise<number> {
    const { count } = await this.db.refreshToken.updateMany({
      where: { tenantId: this.tenantId, rotatedAt: { lt: before }, successorSealed: { not: null } },
      data: { successorSealed: null },
    });
    return count;
  }
}
```

`v2/services/auth/src/adapters/outbound/persistence/signing-key.pg.ts`:

```ts
import { txOf } from '@jeeta/persistence-pg';
import type { TxHandle } from '@jeeta/persistence';
import type { SigningKeyRecord, SigningKeyRepository } from '../../../application/ports/signing-key.repository.port';
import type { Prisma, PrismaClient } from './prisma-client';

const STATUSES: readonly SigningKeyRecord['status'][] = ['NEXT', 'ACTIVE', 'RETIRING', 'RETIRED'];
type Row = { kid: string; publicJwk: Prisma.JsonValue; privateKeySealed: string; status: string; createdAt: Date; activatedAt: Date | null; retiringAt: Date | null };
const toRecord = (r: Row): SigningKeyRecord => ({
  kid: r.kid, publicJwk: r.publicJwk, privateKeySealed: r.privateKeySealed,
  status: STATUSES.find((s) => s === r.status) ?? 'RETIRED', createdAt: r.createdAt, activatedAt: r.activatedAt, retiringAt: r.retiringAt,
});
const tx = (h: TxHandle): Prisma.TransactionClient => txOf<Prisma.TransactionClient>(h);

/** `signing_keys` (contracts §6.1(b), D115): NEXT → ACTIVE → RETIRING → RETIRED; one ACTIVE and one NEXT at most. */
export class PgSigningKeyRepository implements SigningKeyRepository {
  constructor(private readonly db: PrismaClient) {}

  async listPublished(tenantId: string): Promise<SigningKeyRecord[]> {
    const rows = await this.db.signingKey.findMany({
      where: { tenantId, status: { in: ['NEXT', 'ACTIVE', 'RETIRING'] } }, orderBy: [{ createdAt: 'asc' }, { kid: 'asc' }],
    });
    return rows.map(toRecord);
  }

  async insert(h: TxHandle, key: { kid: string; tenantId: string; publicJwk: unknown; privateKeySealed: string; status: 'NEXT' | 'ACTIVE'; at: Date }): Promise<void> {
    await tx(h).signingKey.create({
      data: { kid: key.kid, tenantId: key.tenantId, publicJwk: key.publicJwk as Prisma.InputJsonValue, privateKeySealed: key.privateKeySealed,
        status: key.status, createdAt: key.at, activatedAt: key.status === 'ACTIVE' ? key.at : null },
    });
  }

  async promoteNext(h: TxHandle, tenantId: string, at: Date): Promise<boolean> {
    const t = tx(h);
    const next = await t.signingKey.findFirst({ where: { tenantId, status: 'NEXT' } });
    if (!next) return false;
    // This order keeps the one-ACTIVE partial unique index satisfied inside the transaction.
    await t.signingKey.updateMany({ where: { tenantId, status: 'ACTIVE' }, data: { status: 'RETIRING', retiringAt: at } });
    await t.signingKey.updateMany({ where: { tenantId, kid: next.kid }, data: { status: 'ACTIVE', activatedAt: at } });
    return true;
  }

  async retireOlderThan(h: TxHandle, tenantId: string, retiringBefore: Date, at: Date): Promise<number> {
    const { count } = await tx(h).signingKey.updateMany({
      where: { tenantId, status: 'RETIRING', retiringAt: { lt: retiringBefore } }, data: { status: 'RETIRED', retiredAt: at },
    });
    return count;
  }
}
```

`v2/services/auth/src/adapters/outbound/persistence/risk-acceptance.pg.ts`:

```ts
import { txOf } from '@jeeta/persistence-pg';
import type { TxHandle } from '@jeeta/persistence';
import type { RiskAcceptanceRecord, RiskAcceptanceRepository } from '../../../application/ports/risk-acceptance.repository.port';
import type { Prisma, PrismaClient } from './prisma-client';

const tx = (h: TxHandle): Prisma.TransactionClient => txOf<Prisma.TransactionClient>(h);
type Row = { id: string; tenantId: string; operatorId: string; item: string; statementVersion: string; statementSha256: string; acceptedAt: Date; stepUpAt: Date };

/** `risk_acceptances` (spec §7.1, §10.3): append-only — a trigger refuses UPDATE and DELETE. */
export class PgRiskAcceptanceRepository implements RiskAcceptanceRepository {
  constructor(private readonly db: PrismaClient) {}

  async insert(h: TxHandle, r: RiskAcceptanceRecord & { correlationId: string }): Promise<void> {
    await tx(h).riskAcceptance.create({
      data: { id: r.id, tenantId: r.tenantId, operatorId: r.operatorId, item: r.item, statementVersion: r.statementVersion,
        statementSha256: r.statementSha256, acceptedAt: r.acceptedAt, stepUpAt: r.stepUpAt, correlationId: r.correlationId },
    });
  }

  async newestPerItem(tenantId: string): Promise<RiskAcceptanceRecord[]> {
    const rows = await this.db.$queryRawUnsafe<Row[]>(
      `SELECT DISTINCT ON ("item") "id", "tenantId", "operatorId", "item", "statementVersion", "statementSha256", "acceptedAt", "stepUpAt"
       FROM "risk_acceptances" WHERE "tenantId" = $1 ORDER BY "item", "acceptedAt" DESC, "id" DESC`,
      tenantId);
    return rows.map((r) => ({ id: r.id, tenantId: r.tenantId, operatorId: r.operatorId, item: 'META_TERMS_PHONE_CHANNELS',
      statementVersion: r.statementVersion, statementSha256: r.statementSha256, acceptedAt: r.acceptedAt, stepUpAt: r.stepUpAt }));
  }
}
```

`v2/services/auth/src/adapters/outbound/persistence/stored-reply-expiry.pg.ts`:

```ts
import type { StoredReplyExpiry } from '../../../application/ports/stored-reply-expiry.port';
import type { PrismaClient } from './prisma-client';

/** contracts §6.1(b) "expire token-bearing replies" (spec §7.1, D239): at most 10 s in processed_commands. */
export class PgStoredReplyExpiry implements StoredReplyExpiry {
  constructor(private readonly db: PrismaClient) {}

  eraseBefore(tenantId: string, subjects: ReadonlyArray<string>, before: Date): Promise<number> {
    return this.db.$executeRawUnsafe(
      `UPDATE "processed_commands" SET "response" = '{"expired":true}'::jsonb
       WHERE "tenantId" = $1 AND "subject" = ANY($2) AND "createdAt" < $3 AND NOT ("response" ? 'expired')`,
      tenantId, [...subjects], before);
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.contract.config.cjs --runInBand test/contracts/auth-repositories.pg.contract.spec.ts`   Expected: PASS, 22 tests (`auth repositories [memory]` 11, `auth repositories [postgres]` 11). A model query failing with `The table public.<name> does not exist` means the client was built without the suite's schema — pass `{ max: 5, schema: schema.schema }` to `createPrismaClient` (C10, Task 6).

- [ ] **Step 5: Commit**

```bash
git add services/auth/src/adapters/outbound/persistence services/auth/test/contracts/auth-repositories.pg.contract.spec.ts
git commit -m "feat(v2-auth): Postgres adapters of the auth repositories, tenant-scoped, one suite with the fakes"
```


---

### Task 9: The application core — context, recorded commands, events and audit, the in-memory limiters

Spec §6.3 "Komutlar" (the reply is recorded with the effect, in one transaction; a repeat returns it), §6.4 (use cases return `Result`), §7.1 "Jeton taşıyan yanıtlar ve idempotentlik" (sealed, at most 10 s, then refused), "Hız sınırı bellek içidir ve ilke başınadır", §10.1 (audit rows carry ids only); contracts §1.6, §2.4, §3.4 (`UnitOfWork`), D57, D58, D239, C5, C9.

**Files:**
- Create: `v2/services/auth/src/application/use-case-context.ts`, `auth-core.ts`, `recorded.ts`, `emit.ts`, `views.ts`, `access-grant.ts`, `failed-attempt.ts`, `revoke.ts`
- Create: `v2/services/auth/src/adapters/outbound/memory/sliding-window-rate-limiter.adapter.ts`, `sliding-failed-login-counter.adapter.ts`
- Create: `v2/services/auth/test/support/auth-fixture.ts`
- Test: `v2/services/auth/src/application/recorded.spec.ts`, `v2/services/auth/src/adapters/outbound/memory/memory-adapters.spec.ts`

**Interfaces:**
- Consumes: every port (Tasks 3–7); `makeEvent<T extends EventType>(type, data, meta: EventMeta)`, `BRIEF_REPLY_WINDOW_MS`, `RPC` (its `replyOnRepeat` column, §5.8), `AUTH_AUDIT_ACTIONS`, `type AccessGrant`, `type OperatorView`, `type SessionView`, `type Actor` from `@jeeta/contracts`; `UnitOfWork`, `AbortUnitOfWork`, `EventSink`, `AuditLog`, `ExclusiveLock`, `ProcessedCommands`, `InMemoryExclusiveLock`, `InMemoryProcessedCommands` (test) from `@jeeta/persistence`; `FakeClock`, `SequenceIdGenerator` (test) from `@jeeta/kernel`; `buildAccessClaims`, `authError` (Task 1).
- Produces:
  - `interface UseCaseContext { tenantId; actor: Actor; correlationId; causationId: string | null; dedupe?: DedupeKey; command?: CommandKey }` (C5)
  - `interface AuthPolicy { issuer; audience; accessTtlSec; sessionMaxDays; refreshToleranceSec; challengeTtlSec; challengeMaxAttempts; lockoutThreshold; lockoutMinutes; keyRotationDays; keyPublishLeadSec; totpIssuer }`; `interface AuthCore` (every port + `tenantId`, `policy`, `clock`, `ids`, `uow`, `events`, `audit`, `lock`, `processed`, `loginLimiter`, `stepUpLimiter`, `failedLogins`)
  - `recorded.ts`: `type StoredReply`, `interface ReplyKeeping { sealed; briefly }`, `PLAIN`, `SEALED`, `SEALED_BRIEFLY`, `abort(error: AppError): never`, `runRecorded<T>(deps: { uow; sealer; clock }, ctx: UseCaseContext, keeping: ReplyKeeping, fn: (tx: TxHandle) => Promise<Result<T, AppError>>): Promise<Result<T, AppError>>`
  - `emit.ts`: `type AuthEventType`, `type AuthAuditAction`, `class AuthRecords { event(type, data, ctx); audit(ctx, action, targetKind, targetId, detail?) }`, `stepUpOf(ctx): number | null`
  - `views.ts`: `operatorView(op)`, `sessionView(s)`, `riskView(r)`; `access-grant.ts`: `issueAccessGrant(deps: { signer; policy; tenantId }, operator, session, now): Promise<Result<AccessGrant, AppError>>`
  - `failed-attempt.ts`: `type FailedStage`, `type FailedReason`, `noteFailure(deps, tx, ctx, { operatorId, stage, reason, failedLogins })`, `countFailure(deps, tx, ctx, operator, stage, reason): Promise<{ locked: boolean; lockedUntil: Date | null }>`
  - `revoke.ts`: `revokeAllSessions(deps, tx, ctx, operatorId, reason): Promise<string[]>`, `announceRevoked(deps, tx, ctx, operatorId, sessionIds, reason, at)`
  - `SlidingWindowRateLimiter implements RateLimiter { constructor(opts: { limit; windowMs; blockMs; maxKeys? }) }`, `SlidingFailedLoginCounter implements FailedLoginCounter`, `FAILED_LOGIN_WINDOW_MS = 300_000`
  - `test/support/auth-fixture.ts`: `makeFixture(policy?): Fixture` (`core`, `store`, `clock`, `signer`, `hasher`, `sealer`, `jwks`, `control`, `tokens`), `cmd(subject, actor, key?, requestHash?)`, `query(actor)`, `GATEWAY`, `operatorActor(id, stepUpAt?)`, `withActiveKey(f)`, `withOperator(f, opts?)`, `codeNow(f, secret?, offsetMs?)`, `TENANT`, `START`, `TOTP_SECRET`, `POLICY`

- [ ] **Step 1: Write the failing tests**

`v2/services/auth/src/application/recorded.spec.ts`:

```ts
import { err, ok } from '@jeeta/kernel';
import { cmd, GATEWAY, makeFixture, TENANT } from '../../test/support/auth-fixture';
import { abort, PLAIN, runRecorded, SEALED, SEALED_BRIEFLY } from './recorded';

const bump = (counter: { n: number }) => () => { counter.n += 1; return Promise.resolve(ok({ n: counter.n })); };

describe('runRecorded (spec §6.3 "Komutlar", contracts §1.6, D57, D239, C9)', () => {
  it('records the reply with the effect; a repeat with the same key returns it and does not run again', async () => {
    const f = makeFixture();
    const c = { n: 0 };
    const ctx = cmd('v2.auth.cmd.logout', GATEWAY, 'k1');
    expect(await runRecorded(f.core, ctx, PLAIN, bump(c))).toEqual({ ok: true, value: { n: 1 } });
    expect(await runRecorded(f.core, ctx, PLAIN, bump(c))).toEqual({ ok: true, value: { n: 1 } });
    expect(c.n).toBe(1);
    expect(f.store.t.storedCommands[0]?.response).toEqual({ ok: true, data: { n: 1 } });
  });

  it('a refusal that is an effect is recorded too, so the repeat answers the same refusal', async () => {
    const f = makeFixture();
    const ctx = cmd('v2.auth.cmd.login', GATEWAY, 'k2');
    const refusal = { code: 'AUTH_INVALID_CREDENTIALS' as const, message: 'invalid credentials', retriable: false };
    expect(await runRecorded(f.core, ctx, SEALED, () => Promise.resolve(err(refusal)))).toEqual({ ok: false, error: refusal });
    expect(await runRecorded(f.core, ctx, SEALED, () => Promise.resolve(ok('never')))).toEqual({ ok: false, error: refusal });
  });

  it('sealed replies are stored as { sealed } bound to "processed_commands|response|<subject>:<key>"', async () => {
    const f = makeFixture();
    await runRecorded(f.core, cmd('v2.auth.cmd.totp-enrol', GATEWAY, 'k3'), SEALED, () => Promise.resolve(ok({ secret: 'S' })));
    const stored = f.store.t.storedCommands[0]?.response as { sealed: string };
    expect(stored.sealed.startsWith(`sealed[${TENANT}|auth|processed_commands|response|v2.auth.cmd.totp-enrol:k3]`)).toBe(true);
  });

  it('stored-briefly: replayed within 10 s, COMMON_REPLY_EXPIRED after, and also once erased to {"expired":true}', async () => {
    const f = makeFixture();
    const ctx = cmd('v2.auth.cmd.refresh', GATEWAY, 'k4');
    await runRecorded(f.core, ctx, SEALED_BRIEFLY, () => Promise.resolve(ok('token')));
    await f.clock.advance(10_000);
    expect(await runRecorded(f.core, ctx, SEALED_BRIEFLY, () => Promise.resolve(ok('again')))).toEqual({ ok: true, value: 'token' });
    await f.clock.advance(1);
    expect(await runRecorded(f.core, ctx, SEALED_BRIEFLY, () => Promise.resolve(ok('again')))).toMatchObject({ ok: false, error: { code: 'COMMON_REPLY_EXPIRED' } });
    const fresh = cmd('v2.auth.cmd.refresh', GATEWAY, 'k5');
    await runRecorded(f.core, fresh, SEALED_BRIEFLY, () => Promise.resolve(ok('t2')));
    f.store.t.storedCommands.find((s) => s.idempotencyKey === 'k5')!.response = { expired: true };
    expect(await runRecorded(f.core, fresh, SEALED_BRIEFLY, () => Promise.resolve(ok('x')))).toMatchObject({ ok: false, error: { code: 'COMMON_REPLY_EXPIRED' } });
  });

  it('same key with other data → COMMON_IDEMPOTENCY_MISMATCH; an aborted run rolls back and records nothing', async () => {
    const f = makeFixture();
    await runRecorded(f.core, cmd('v2.auth.cmd.logout', GATEWAY, 'k6', 'hash-a'), PLAIN, () => Promise.resolve(ok(1)));
    expect(await runRecorded(f.core, cmd('v2.auth.cmd.logout', GATEWAY, 'k6', 'hash-b'), PLAIN, () => Promise.resolve(ok(2))))
      .toMatchObject({ ok: false, error: { code: 'COMMON_IDEMPOTENCY_MISMATCH' } });
    const ctx = cmd('v2.auth.cmd.complete-2fa', GATEWAY, 'k7');
    const r = await runRecorded(f.core, ctx, SEALED_BRIEFLY, async (tx) => {
      await f.core.audit.append(tx, { id: 'a', tenantId: TENANT, at: f.clock.wallNow(), actor: GATEWAY, action: 'LOGIN_FAILED', targetKind: 'operator', targetId: null, correlationId: null, detail: null });
      return abort({ code: 'AUTH_KEYS_UNAVAILABLE', message: 'no key', retriable: true });
    });
    expect(r).toEqual({ ok: false, error: { code: 'AUTH_KEYS_UNAVAILABLE', message: 'no key', retriable: true } });
    expect(f.store.t.audit).toHaveLength(0);
    expect(f.store.t.storedCommands.some((s) => s.idempotencyKey === 'k7')).toBe(false);
  });

  it('the keeping must agree with RPC[subject].replyOnRepeat (contracts §5.8, D57): otherwise nothing runs', async () => {
    const f = makeFixture();
    const c = { n: 0 };
    expect(await runRecorded(f.core, cmd('v2.auth.cmd.refresh', GATEWAY), SEALED, bump(c))).toMatchObject({ ok: false, error: { code: 'COMMON_INTERNAL' } });
    expect(await runRecorded(f.core, cmd('v2.auth.cmd.login', GATEWAY), SEALED_BRIEFLY, bump(c))).toMatchObject({ ok: false, error: { code: 'COMMON_INTERNAL' } });
    expect(c.n).toBe(0);
    expect(f.store.t.storedCommands).toHaveLength(0);
  });

  it('a query context (no command key) runs without recording', async () => {
    const f = makeFixture();
    const c = { n: 0 };
    const ctx = { tenantId: TENANT, actor: GATEWAY, correlationId: 'c', causationId: null };
    await runRecorded(f.core, ctx, PLAIN, bump(c));
    await runRecorded(f.core, ctx, PLAIN, bump(c));
    expect(c.n).toBe(2);
    expect(f.store.t.storedCommands).toHaveLength(0);
  });
});
```

`v2/services/auth/src/adapters/outbound/memory/memory-adapters.spec.ts`:

```ts
import { FAILED_LOGIN_WINDOW_MS, SlidingFailedLoginCounter } from './sliding-failed-login-counter.adapter';
import { SlidingWindowRateLimiter } from './sliding-window-rate-limiter.adapter';

describe('SlidingWindowRateLimiter (spec §7.1: per principal, in memory, D58)', () => {
  it('allows `limit` attempts per sliding window, then blocks for blockMs; other keys are independent', () => {
    const l = new SlidingWindowRateLimiter({ limit: 3, windowMs: 60_000, blockMs: 300_000 });
    for (const t of [0, 10, 20]) { expect(l.check('a', t).allowed).toBe(true); l.record('a', t); }
    expect(l.check('a', 30)).toEqual({ allowed: false, retryAfterMs: 300_000 });
    expect(l.check('a', 299_000)).toEqual({ allowed: false, retryAfterMs: 1_030 });
    expect(l.check('b', 30).allowed).toBe(true);
    expect(l.check('a', 300_030).allowed).toBe(true);                        // block over; the old attempts left the window
  });

  it('the window slides: the oldest attempt leaving the window frees one slot', () => {
    const l = new SlidingWindowRateLimiter({ limit: 2, windowMs: 1_000, blockMs: 10 });
    l.record('k', 0); l.record('k', 500);
    expect(l.check('k', 1_001).allowed).toBe(true);
  });
});

describe('SlidingFailedLoginCounter (failedLogins5m)', () => {
  it('counts failures inside the last 5 minutes only', () => {
    const c = new SlidingFailedLoginCounter();
    c.record(0); c.record(1_000); c.record(FAILED_LOGIN_WINDOW_MS + 500);
    expect(c.countSince(FAILED_LOGIN_WINDOW_MS + 500 - FAILED_LOGIN_WINDOW_MS)).toBe(2);
    expect(c.countSince(0)).toBe(2);                                          // the first stamp was dropped by the window
  });
});
```

`v2/services/auth/test/support/auth-fixture.ts`:

```ts
// Builds an AuthCore of in-memory fakes, a fake clock and the real lifted TOTP, plus helpers the use-case tests share.
import { FakeClock, SequenceIdGenerator } from '@jeeta/kernel';
import { DEFAULT_TENANT_ID, type Actor } from '@jeeta/contracts';
import { InMemoryExclusiveLock, InMemoryProcessedCommands } from '@jeeta/persistence';
import type { AuthCore, AuthPolicy } from '../../src/application/auth-core';
import type { UseCaseContext } from '../../src/application/use-case-context';
import { Rfc6238Totp } from '../../src/adapters/outbound/crypto/totp.adapter';
import { generateTotpCode } from '../../src/adapters/outbound/crypto/totp';
import { SlidingWindowRateLimiter } from '../../src/adapters/outbound/memory/sliding-window-rate-limiter.adapter';
import { SlidingFailedLoginCounter } from '../../src/adapters/outbound/memory/sliding-failed-login-counter.adapter';
import {
  InMemoryAudit, InMemoryAuthStore, InMemoryAuthUnitOfWork, InMemoryChallengeRepository, InMemoryEvents, InMemoryOperatorRepository,
  InMemoryRefreshTokenRepository, InMemoryRiskAcceptanceRepository, InMemorySessionRepository, InMemorySigningKeyRepository,
  InMemoryStoredReplyExpiry,
} from '../fakes/in-memory-auth-store';
import {
  FakeControlPublisher, FakeJwksPublisher, FakeOpaqueTokens, FakePasswordHasher, FakeQrRenderer, FakeSecretSealer, FakeTokenSigner,
} from '../fakes/doubles';

export const TENANT = DEFAULT_TENANT_ID;
export const START = '2026-10-02T12:00:00.000Z';
export const TOTP_SECRET = 'GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ'; // RFC 6238's test secret, base32
export const POLICY: AuthPolicy = {
  issuer: 'jeeta-v2-auth', audience: 'jeeta-v2', accessTtlSec: 600, sessionMaxDays: 30, refreshToleranceSec: 10,
  challengeTtlSec: 300, challengeMaxAttempts: 5, lockoutThreshold: 5, lockoutMinutes: 15, keyRotationDays: 30,
  keyPublishLeadSec: 300, totpIssuer: 'Jeeta v2',
};

export interface Fixture {
  core: AuthCore;
  store: InMemoryAuthStore;
  clock: FakeClock;
  signer: FakeTokenSigner;
  hasher: FakePasswordHasher;
  sealer: FakeSecretSealer;
  jwks: FakeJwksPublisher;
  control: FakeControlPublisher;
  tokens: FakeOpaqueTokens;
}

export function makeFixture(policy: Partial<AuthPolicy> = {}): Fixture {
  const clock = new FakeClock(START);
  const store = new InMemoryAuthStore();
  const signer = new FakeTokenSigner();
  const hasher = new FakePasswordHasher();
  const sealer = new FakeSecretSealer();
  const jwks = new FakeJwksPublisher();
  const control = new FakeControlPublisher();
  const tokens = new FakeOpaqueTokens();
  const core: AuthCore = {
    tenantId: TENANT, policy: { ...POLICY, ...policy }, clock, ids: new SequenceIdGenerator(clock),
    uow: new InMemoryAuthUnitOfWork(store, clock), events: new InMemoryEvents(store), audit: new InMemoryAudit(store),
    lock: new InMemoryExclusiveLock(), processed: new InMemoryProcessedCommands(),
    operators: new InMemoryOperatorRepository(store, TENANT), challenges: new InMemoryChallengeRepository(store, TENANT),
    sessions: new InMemorySessionRepository(store, TENANT), refreshTokens: new InMemoryRefreshTokenRepository(store, TENANT),
    signingKeys: new InMemorySigningKeyRepository(store), risks: new InMemoryRiskAcceptanceRepository(store),
    storedReplies: new InMemoryStoredReplyExpiry(store), hasher, totp: new Rfc6238Totp(), signer, jwks, control, sealer,
    qr: new FakeQrRenderer(), tokens,
    loginLimiter: new SlidingWindowRateLimiter({ limit: 5, windowMs: 60_000, blockMs: 300_000 }),
    stepUpLimiter: new SlidingWindowRateLimiter({ limit: 5, windowMs: 60_000, blockMs: 60_000 }),
    failedLogins: new SlidingFailedLoginCounter(),
  };
  return { core, store, clock, signer, hasher, sealer, jwks, control, tokens };
}

let keySeq = 0;
/** A command context as the bus adapter builds it (contracts §2.3 rule 7, C5); a fresh idempotency key per call. */
export function cmd(subject: string, actor: Actor, key = `key-${++keySeq}`, requestHash = 'h'): UseCaseContext {
  return { tenantId: TENANT, actor, correlationId: '01900000-0000-7000-8000-0000000000c1', causationId: null,
    command: { tenantId: TENANT, subject, idempotencyKey: key, requestHash } };
}
export const GATEWAY: Actor = { kind: 'system', id: 'gateway:anonymous' };
export const operatorActor = (id: string, stepUpAt = 0): Actor => ({ kind: 'operator', id, stepUpAt });
export const query = (actor: Actor): UseCaseContext => ({ tenantId: TENANT, actor, correlationId: '01900000-0000-7000-8000-0000000000c2', causationId: null });

/** Seeds an ACTIVE signing key into the store and the signer. */
export async function withActiveKey(f: Fixture): Promise<void> {
  const pair = await f.signer.generateKeyPair();
  await f.core.uow.run((tx) => f.core.signingKeys.insert(tx, { kid: pair.kid, tenantId: TENANT, publicJwk: pair.publicJwk,
    privateKeySealed: f.sealer.seal(pair.privatePkcs8Pem, { tenantId: TENANT, table: 'signing_keys', column: 'privateKeySealed', rowId: pair.kid }),
    status: 'ACTIVE', at: f.clock.wallNow() }));
  await f.signer.reload(await f.core.signingKeys.listPublished(TENANT));
}

/** Inserts an operator "operator@example.com" / "correct horse battery" (TOTP on with TOTP_SECRET unless totp:false). */
export async function withOperator(f: Fixture, opts: { totp?: boolean; backupCodes?: string[] } = {}): Promise<string> {
  const id = f.core.ids.next();
  await f.core.uow.run(async (tx) => {
    await f.core.operators.insert(tx, { id, tenantId: TENANT, email: 'operator@example.com', passwordHash: await f.hasher.hash('correct horse battery'),
      name: 'Operator', at: f.clock.wallNow() });
    if (opts.totp !== false) {
      await f.core.operators.enableTotp(tx, id, f.sealer.seal(TOTP_SECRET, { tenantId: TENANT, table: 'operators', column: 'twoFactorSecret', rowId: id }),
        (opts.backupCodes ?? []).map((c) => f.core.totp.hashBackupCode(c)), 0);
    }
  });
  return id;
}

/** The TOTP code of TOTP_SECRET at the fake clock's wall time (+ offsetMs). */
export const codeNow = (f: Fixture, secret = TOTP_SECRET, offsetMs = 0): string => generateTotpCode(secret, f.clock.wallNow().getTime() + offsetMs);
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/application/recorded.spec.ts src/adapters/outbound/memory`   Expected: FAIL with `Cannot find module './recorded'` and `Cannot find module './sliding-failed-login-counter.adapter'`.

- [ ] **Step 3: Implement**

`v2/services/auth/src/application/use-case-context.ts`:

```ts
import type { Actor } from '@jeeta/contracts';
import type { CommandKey, DedupeKey } from '@jeeta/persistence';

/** Contracts §9.3, plus `command` (plan 02 Contract addition C5): the processed_commands key a command's use case
 *  records its reply under, inside the transaction of its effect (spec §6.3 "Komutlar"). Absent for queries. */
export interface UseCaseContext {
  tenantId: string;
  actor: Actor;
  correlationId: string;
  causationId: string | null;
  dedupe?: DedupeKey;
  command?: CommandKey;
}
```

`v2/services/auth/src/application/auth-core.ts`:

```ts
import type { Clock, IdGenerator } from '@jeeta/kernel';
import type { AuditLog, EventSink, ExclusiveLock, ProcessedCommands, UnitOfWork } from '@jeeta/persistence';
import type { ChallengeRepository } from './ports/challenge.repository.port';
import type { ControlPublisher } from './ports/control-publisher.port';
import type { FailedLoginCounter } from './ports/failed-login-counter.port';
import type { JwksPublisher } from './ports/jwks-publisher.port';
import type { OpaqueTokens } from './ports/opaque-tokens.port';
import type { OperatorRepository } from './ports/operator.repository.port';
import type { PasswordHasher } from './ports/password-hasher.port';
import type { QrRenderer } from './ports/qr-renderer.port';
import type { RateLimiter } from './ports/rate-limiter.port';
import type { RefreshTokenRepository } from './ports/refresh-token.repository.port';
import type { RiskAcceptanceRepository } from './ports/risk-acceptance.repository.port';
import type { SecretSealer } from './ports/secret-sealer.port';
import type { SessionRepository } from './ports/session.repository.port';
import type { SigningKeyRepository } from './ports/signing-key.repository.port';
import type { StoredReplyExpiry } from './ports/stored-reply-expiry.port';
import type { Totp } from './ports/totp.port';
import type { TokenSigner } from './ports/token-signer.port';

/** The numbers of AuthEnvSchema (contracts §6.1(a)) the use cases need; built once in composition. */
export interface AuthPolicy {
  issuer: string;               // AUTH_JWT_ISSUER
  audience: string;             // AUTH_JWT_AUDIENCE
  accessTtlSec: number;         // AUTH_ACCESS_TTL_SEC (≤ 600, spec §7.1)
  sessionMaxDays: number;       // AUTH_SESSION_MAX_DAYS (30, spec §7.1)
  refreshToleranceSec: number;  // AUTH_REFRESH_TOLERANCE_SEC (10, spec §7.1)
  challengeTtlSec: number;      // AUTH_CHALLENGE_TTL_SEC (300, spec §7.1)
  challengeMaxAttempts: number; // AUTH_CHALLENGE_MAX_ATTEMPTS
  lockoutThreshold: number;     // AUTH_LOCKOUT_THRESHOLD
  lockoutMinutes: number;       // AUTH_LOCKOUT_MINUTES
  keyRotationDays: number;      // AUTH_KEY_ROTATION_DAYS
  keyPublishLeadSec: number;    // AUTH_KEY_PUBLISH_LEAD_SEC
  totpIssuer: string;           // AUTH_TOTP_ISSUER
}

/** Every port of the auth service (contracts §6.1(e) + C4); each use case takes the Pick it needs. */
export interface AuthCore {
  tenantId: string;
  policy: AuthPolicy;
  clock: Clock;
  ids: IdGenerator;
  uow: UnitOfWork;
  events: EventSink;
  audit: AuditLog;
  lock: ExclusiveLock;
  processed: ProcessedCommands;
  operators: OperatorRepository;
  challenges: ChallengeRepository;
  sessions: SessionRepository;
  refreshTokens: RefreshTokenRepository;
  signingKeys: SigningKeyRepository;
  risks: RiskAcceptanceRepository;
  storedReplies: StoredReplyExpiry;
  hasher: PasswordHasher;
  totp: Totp;
  signer: TokenSigner;
  jwks: JwksPublisher;
  control: ControlPublisher;
  sealer: SecretSealer;
  qr: QrRenderer;
  tokens: OpaqueTokens;
  loginLimiter: RateLimiter;
  stepUpLimiter: RateLimiter;
  failedLogins: FailedLoginCounter;
}
```

`v2/services/auth/src/application/recorded.ts`:

```ts
import { err, type Result } from '@jeeta/kernel';
import { BRIEF_REPLY_WINDOW_MS, RPC, type AppError } from '@jeeta/contracts';
import { AbortUnitOfWork, type TxHandle, type UnitOfWork } from '@jeeta/persistence';
import { authError } from '../domain/auth-error';
import type { SecretSealer } from './ports/secret-sealer.port';
import type { UseCaseContext } from './use-case-context';

/** What auth stores in processed_commands.response: the whole Result, so a repeat answers exactly as the first call. */
export type StoredReply = { ok: true; data: unknown } | { ok: false; error: AppError };

/** How a subject's reply is kept (contracts §6.1(c) "Rules", D57, D239).
 *  sealed: the reply carries a token, a challenge, a TOTP secret or backup codes → sealed with the auth key ring.
 *  briefly: a token-bearing reply ('stored-briefly') → replayed only within BRIEF_REPLY_WINDOW_MS (10 s). */
export interface ReplyKeeping { sealed: boolean; briefly: boolean }
export const PLAIN: ReplyKeeping = { sealed: false, briefly: false };
export const SEALED: ReplyKeeping = { sealed: true, briefly: false };
export const SEALED_BRIEFLY: ReplyKeeping = { sealed: true, briefly: true };

/** Throw inside a recorded transaction to roll it back WITHOUT recording a reply (infrastructure-like failures:
 *  no signing key, an unopenable sealed value, a lost race); the caller may repeat with the same key. */
export function abort(error: AppError): never {
  throw new AbortUnitOfWork(error);
}

export interface RecordedDeps { uow: UnitOfWork; sealer: SecretSealer; clock: { wallNow(): Date } }

/** RPC[subject].replyOnRepeat of contracts §5.8 (D57): the one source of a subject's replay mode (PLAIN / SEALED must
 *  not mark a 'stored-briefly' subject, SEALED_BRIEFLY must not mark any other). */
const replayModeOf = (subject: string): 'stored' | 'stored-briefly' | 'current' | null =>
  (RPC as Readonly<Record<string, { replyOnRepeat: 'stored' | 'stored-briefly' | 'current' | null }>>)[subject]?.replyOnRepeat ?? null;

/** Runs a command's effect and records its reply in the same transaction (spec §6.3 "Komutlar", contracts §1.6):
 *  ran → the effect's Result (a refusal that wrote a counter, an event or an audit row is an effect and is recorded);
 *  replayed → the stored Result, opened when sealed; 'stored-briefly' older than 10 s or erased → COMMON_REPLY_EXPIRED;
 *  a `keeping` that disagrees with RPC[subject].replyOnRepeat → COMMON_INTERNAL before anything runs;
 *  same key, other data → COMMON_IDEMPOTENCY_MISMATCH; aborted → its error, nothing recorded. */
export async function runRecorded<T>(
  deps: RecordedDeps,
  ctx: UseCaseContext,
  keeping: ReplyKeeping,
  fn: (tx: TxHandle) => Promise<Result<T, AppError>>,
): Promise<Result<T, AppError>> {
  const key = ctx.command;
  if (key && keeping.briefly !== (replayModeOf(key.subject) === 'stored-briefly')) {
    return err(authError('COMMON_INTERNAL', `the reply keeping of ${key.subject} disagrees with RPC.replyOnRepeat`));
  }
  const aad = key
    ? { tenantId: key.tenantId, table: 'processed_commands', column: 'response', rowId: `${key.subject}:${key.idempotencyKey}` }
    : null;
  const encode = (r: Result<T, AppError>): unknown => {
    const stored: StoredReply = r.ok ? { ok: true, data: r.value } : { ok: false, error: r.error };
    return keeping.sealed && aad ? { sealed: deps.sealer.seal(JSON.stringify(stored), aad) } : stored;
  };
  const outcome = await deps.uow.run(fn, key ? { command: { ...key, responseOf: encode } } : undefined);
  switch (outcome.kind) {
    case 'ran':
      return outcome.value;
    case 'aborted':
      return err(outcome.error as AppError);
    case 'idempotency-mismatch':
      return err(authError('COMMON_IDEMPOTENCY_MISMATCH', 'this idempotency key was used with other data'));
    case 'duplicate-event':
      return err(authError('COMMON_INTERNAL', 'a command must not carry an event dedupe key'));
    case 'replayed-command': {
      const expired = (): Result<T, AppError> =>
        err(authError('COMMON_REPLY_EXPIRED', 'the stored reply of this key has expired; nothing ran'));
      if (keeping.briefly && deps.clock.wallNow().getTime() - outcome.storedAt.getTime() > BRIEF_REPLY_WINDOW_MS) return expired();
      const raw = outcome.response as { sealed?: unknown; expired?: unknown } & Partial<StoredReply>;
      if (raw.expired === true) return expired();
      let stored: StoredReply;
      if (typeof raw.sealed === 'string') {
        if (!aad) return err(authError('COMMON_INTERNAL', 'sealed reply without a command key'));
        const opened = deps.sealer.open(raw.sealed, aad);
        if (!opened.ok) return err(opened.error);
        stored = JSON.parse(opened.value) as StoredReply;
      } else {
        stored = raw as StoredReply;
      }
      return stored.ok ? { ok: true, value: stored.data as T } : err(stored.error);
    }
  }
}
```

`v2/services/auth/src/application/emit.ts`:

```ts
import type { Clock, IdGenerator } from '@jeeta/kernel';
import { AUTH_AUDIT_ACTIONS, makeEvent, type EventData, type EventEnvelope, type EventType } from '@jeeta/contracts';
import type { AuditEntry } from '@jeeta/persistence';
import type { UseCaseContext } from './use-case-context';

export type AuthEventType = Extract<EventType, `auth.${string}`>;
export type AuthAuditAction = (typeof AUTH_AUDIT_ACTIONS)[number];
export type AuditDetail = Readonly<Record<string, string | number | boolean | null>>;

/** Events and audit rows of this service: ids from IdGenerator, time from Clock, chain fields from the context
 *  (contracts §2.4). Audit details carry ids, codes and counts only — never an address or a secret (spec §10.1). */
export class AuthRecords {
  constructor(private readonly deps: { ids: IdGenerator; clock: Clock }) {}

  event<T extends AuthEventType>(type: T, data: EventData<T>, ctx: UseCaseContext): EventEnvelope<T, EventData<T>> {
    return makeEvent(type, data, {
      id: this.deps.ids.next(),
      occurredAt: this.deps.clock.wallNowIso(),
      tenantId: ctx.tenantId,
      correlationId: ctx.correlationId,
      causationId: ctx.causationId,
      actor: ctx.actor,
    });
  }

  audit(ctx: UseCaseContext, action: AuthAuditAction, targetKind: string, targetId: string | null, detail: AuditDetail | null = null): AuditEntry {
    return {
      id: this.deps.ids.next(),
      tenantId: ctx.tenantId,
      at: this.deps.clock.wallNow(),
      actor: ctx.actor,
      action,
      targetKind,
      targetId,
      correlationId: ctx.correlationId,
      detail,
    };
  }
}

/** spec §7.1 "değeri denetim kaydına yazar": the step-up instant a flagged command carried (unix s), or null. */
export const stepUpOf = (ctx: UseCaseContext): number | null => (ctx.actor.kind === 'operator' ? ctx.actor.stepUpAt : null);
```

`v2/services/auth/src/application/views.ts`:

```ts
import type { OperatorView, SessionView } from '@jeeta/contracts';
import type { OperatorRecord } from './ports/operator.repository.port';
import type { RiskAcceptanceRecord } from './ports/risk-acceptance.repository.port';
import type { SessionRecord } from './ports/session.repository.port';

export const operatorView = (op: OperatorRecord): OperatorView => ({
  id: op.id, email: op.email, name: op.name, twoFactorEnabled: op.twoFactorEnabled,
  lastLoginAt: op.lastLoginAt ? op.lastLoginAt.toISOString() : null,
});

export const sessionView = (s: Pick<SessionRecord, 'id' | 'method' | 'authTime' | 'stepUpAt' | 'expiresAt'>): SessionView => ({
  sessionId: s.id, method: s.method, authTime: s.authTime.toISOString(),
  stepUpAt: s.stepUpAt ? s.stepUpAt.toISOString() : null, expiresAt: s.expiresAt.toISOString(),
});

export const riskView = (r: RiskAcceptanceRecord): { id: string; item: 'META_TERMS_PHONE_CHANNELS'; operatorId: string; statementVersion: string; acceptedAt: string } => ({
  id: r.id, item: r.item, operatorId: r.operatorId, statementVersion: r.statementVersion, acceptedAt: r.acceptedAt.toISOString(),
});
```

`v2/services/auth/src/application/access-grant.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import type { AccessGrant, AppError } from '@jeeta/contracts';
import { buildAccessClaims } from '../domain/access-claims';
import { authError } from '../domain/auth-error';
import type { AuthCore } from './auth-core';
import type { OperatorRecord } from './ports/operator.repository.port';
import type { SessionRecord } from './ports/session.repository.port';
import { operatorView, sessionView } from './views';

export type GrantDeps = Pick<AuthCore, 'signer' | 'policy' | 'tenantId'>;
type GrantSession = Pick<SessionRecord, 'id' | 'method' | 'authTime' | 'stepUpAt' | 'expiresAt'>;

/** Signs a fresh EdDSA access token for the session with the ACTIVE key (spec §7.1, T5) and builds the grant. */
export async function issueAccessGrant(deps: GrantDeps, operator: OperatorRecord, session: GrantSession, now: Date): Promise<Result<AccessGrant, AppError>> {
  const kid = deps.signer.loadedKeys().activeKid;
  if (kid === null) return err(authError('AUTH_KEYS_UNAVAILABLE', 'no active signing key is loaded'));
  const claims = buildAccessClaims({
    issuer: deps.policy.issuer, audience: deps.policy.audience, operatorId: operator.id, tenantId: deps.tenantId,
    sessionId: session.id, kid, authTime: session.authTime, stepUpAt: session.stepUpAt, sessionExpiresAt: session.expiresAt,
    now, ttlSec: deps.policy.accessTtlSec,
  });
  const signed = await deps.signer.sign(claims, kid);
  if (!signed.ok) return signed;
  return ok({
    accessToken: signed.value,
    accessTokenExpiresAt: new Date(claims.exp * 1000).toISOString(),
    session: sessionView(session),
    operator: operatorView(operator),
  });
}
```

`v2/services/auth/src/application/failed-attempt.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type { AuthCore } from './auth-core';
import { AuthRecords, type AuthAuditAction } from './emit';
import type { OperatorRecord } from './ports/operator.repository.port';
import type { UseCaseContext } from './use-case-context';

export type FailedStage = 'PASSWORD' | 'TOTP' | 'BACKUP_CODE' | 'CHALLENGE' | 'STEP_UP';
export type FailedReason =
  | 'INVALID_CREDENTIALS' | 'LOCKED' | 'INACTIVE' | 'TOTP_INVALID' | 'TOTP_REPLAYED' | 'BACKUP_CODE_INVALID'
  | 'CHALLENGE_EXPIRED' | 'CHALLENGE_INVALID' | 'RATE_LIMITED';
export type FailureDeps = Pick<AuthCore, 'operators' | 'events' | 'audit' | 'failedLogins' | 'clock' | 'ids' | 'policy'>;

const auditActionOf = (stage: FailedStage): AuthAuditAction => (stage === 'STEP_UP' ? 'STEP_UP_FAILED' : 'LOGIN_FAILED');

/** A failed attempt that does NOT count toward the lockout (unknown e-mail, a replayed code, an expired challenge):
 *  login-failed + audit + the in-memory failedLogins5m counter. */
export async function noteFailure(
  deps: FailureDeps, tx: TxHandle, ctx: UseCaseContext,
  f: { operatorId: string | null; stage: FailedStage; reason: FailedReason; failedLogins: number },
): Promise<void> {
  const records = new AuthRecords(deps);
  deps.failedLogins.record(deps.clock.monotonicMs());
  await deps.events.emit(tx, [records.event('auth.login-failed', f, ctx)]);
  await deps.audit.append(tx, records.audit(ctx, auditActionOf(f.stage), 'operator', f.operatorId, { stage: f.stage, reason: f.reason }));
}

/** A wrong password, TOTP or backup code (D114: they all count): the atomic failed-login statement; reaching the
 *  threshold locks for AUTH_LOCKOUT_MINUTES, resets the counter and emits operator-locked (spec §7.1). A lock revokes
 *  nothing. Returns whether this attempt set the lock. */
export async function countFailure(
  deps: FailureDeps, tx: TxHandle, ctx: UseCaseContext, operator: OperatorRecord, stage: FailedStage, reason: FailedReason,
): Promise<{ locked: boolean; lockedUntil: Date | null }> {
  const now = deps.clock.wallNow();
  const lockedUntil = new Date(now.getTime() + deps.policy.lockoutMinutes * 60_000);
  const after = await deps.operators.recordFailedLogin(tx, operator.id, deps.policy.lockoutThreshold, lockedUntil);
  const locked = after.lockedUntil !== null && after.lockedUntil.getTime() === lockedUntil.getTime();
  await noteFailure(deps, tx, ctx, { operatorId: operator.id, stage, reason, failedLogins: after.failedLogins });
  if (locked) {
    const records = new AuthRecords(deps);
    await deps.events.emit(tx, [records.event('auth.operator-locked', { operatorId: operator.id, lockedUntil: lockedUntil.toISOString() }, ctx)]);
    await deps.audit.append(tx, records.audit(ctx, 'OPERATOR_LOCKED', 'operator', operator.id, { stage }));
  }
  return { locked, lockedUntil: after.lockedUntil };
}
```

`v2/services/auth/src/application/revoke.ts`:

```ts
import type { TxHandle } from '@jeeta/persistence';
import type { AuthCore } from './auth-core';
import { AuthRecords } from './emit';
import type { RevokeReason } from './ports/session.repository.port';
import type { UseCaseContext } from './use-case-context';

export type RevokeDeps = Pick<AuthCore, 'sessions' | 'events' | 'audit' | 'clock' | 'ids'>;

/** Spec §7.1: password change, TOTP change and a re-seed revoke every session of the operator with all its refresh
 *  tokens in the same transaction, and publish one session-revoked per session. Returns the revoked session ids. */
export async function revokeAllSessions(deps: RevokeDeps, tx: TxHandle, ctx: UseCaseContext, operatorId: string, reason: RevokeReason): Promise<string[]> {
  const at = deps.clock.wallNow();
  const ids = await deps.sessions.revokeAllForOperator(tx, operatorId, reason, at);
  await announceRevoked(deps, tx, ctx, operatorId, ids, reason, at);
  return ids;
}

export async function announceRevoked(
  deps: RevokeDeps, tx: TxHandle, ctx: UseCaseContext, operatorId: string, sessionIds: ReadonlyArray<string>, reason: RevokeReason, at: Date,
): Promise<void> {
  if (sessionIds.length === 0) return;
  const records = new AuthRecords(deps);
  await deps.events.emit(tx, sessionIds.map((sessionId) =>
    records.event('auth.session-revoked', { sessionId, operatorId, reason, revokedAt: at.toISOString() }, ctx)));
  for (const sessionId of sessionIds) await deps.audit.append(tx, records.audit(ctx, 'SESSION_REVOKED', 'session', sessionId, { reason }));
}
```

`v2/services/auth/src/adapters/outbound/memory/sliding-window-rate-limiter.adapter.ts`:

```ts
import type { RateLimiter } from '../../../application/ports/rate-limiter.port';

/** In-memory limiter keyed by principal (spec §7.1: per principal, not per IP — every service shares one network):
 *  at most `limit` attempts in a sliding `windowMs` (D58); the attempt over the limit starts a `blockMs` block.
 *  Monotonic milliseconds only (spec §6.4). */
export class SlidingWindowRateLimiter implements RateLimiter {
  private readonly attempts = new Map<string, number[]>();
  private readonly blockedUntil = new Map<string, number>();
  constructor(private readonly opts: { limit: number; windowMs: number; blockMs: number; maxKeys?: number }) {}

  check(key: string, nowMs: number): { allowed: boolean; retryAfterMs: number } {
    const until = this.blockedUntil.get(key);
    if (until !== undefined && until > nowMs) return { allowed: false, retryAfterMs: until - nowMs };
    if (until !== undefined) this.blockedUntil.delete(key);
    const recent = (this.attempts.get(key) ?? []).filter((t) => t > nowMs - this.opts.windowMs);
    this.attempts.set(key, recent);
    if (recent.length < this.opts.limit) return { allowed: true, retryAfterMs: 0 };
    this.blockedUntil.set(key, nowMs + this.opts.blockMs);
    return { allowed: false, retryAfterMs: this.opts.blockMs };
  }

  record(key: string, nowMs: number): void {
    const list = this.attempts.get(key) ?? [];
    list.push(nowMs);
    this.attempts.set(key, list);
    if (this.attempts.size > (this.opts.maxKeys ?? 10_000)) {
      const oldest = this.attempts.keys().next().value;
      if (oldest !== undefined) this.attempts.delete(oldest);
    }
  }
}
```

`v2/services/auth/src/adapters/outbound/memory/sliding-failed-login-counter.adapter.ts`:

```ts
import type { FailedLoginCounter } from '../../../application/ports/failed-login-counter.port';

export const FAILED_LOGIN_WINDOW_MS = 300_000;

/** failedLogins5m of the heartbeat (spec §7.1 "Kalp atışı alanları"): failed attempts in a sliding 5-minute window. */
export class SlidingFailedLoginCounter implements FailedLoginCounter {
  private stamps: number[] = [];

  record(nowMs: number): void {
    this.stamps = this.stamps.filter((t) => t > nowMs - FAILED_LOGIN_WINDOW_MS);
    this.stamps.push(nowMs);
  }

  countSince(sinceMs: number): number {
    return this.stamps.filter((t) => t >= sinceMs).length;
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/application/recorded.spec.ts src/adapters/outbound/memory`   Expected: PASS, 7 + 3 tests. Then `pnpm --filter @jeeta/auth exec tsc -p tsconfig.json` and `pnpm lint` exit 0.

- [ ] **Step 5: Commit**

```bash
git add services/auth/src/application services/auth/src/adapters/outbound/memory services/auth/test/support
git commit -m "feat(v2-auth): recorded commands, event and audit builders, in-memory limiters"
```

---

### Task 10: `LoginUseCase` — password first, then an opaque challenge

Spec §7.1 "Giriş" (bcrypt, cost 12; TOTP mandatory; uniform error until the password is verified; e-mail lower-cased; "kilit konunca hata sayacı sıfırlanır"), "İki adımlı girişin ara aşaması bir JWT değildir: … tek kullanımlık, 5 dakikalık opak bir kayıt", "Hız sınırı … ilke başınadır"; contracts §6.1(c) "Login", D114, D57 (login's reply carries the challenge token: stored sealed). v1 base (opened): `backend/src/modules/platform/services/platform-auth.service.ts:34-98` — the constant-time unknown-user path (`:39-43`) and the atomic increment (`:54-65`) are kept; its three defects are fixed here (the counter is reset when the lock is set; locked and inactive answer only after the password verified; the e-mail is normalised) and its 12 h HS256 token (`:80-88`) is replaced by the challenge.

**Files:**
- Create: `v2/services/auth/src/application/use-cases/login.use-case.ts`
- Test: `v2/services/auth/src/application/use-cases/login.use-case.spec.ts`

**Interfaces:**
- Consumes: `runRecorded`, `SEALED`, `noteFailure`, `countFailure`, `AuthCore` (Task 9); `normalizeOperatorEmail`, `isLocked`, `authError` (Task 1); `type RpcRequest<'v2.auth.cmd.login'>`, `type RpcResponse<'v2.auth.cmd.login'>` from `@jeeta/contracts`.
- Produces: `class LoginUseCase { constructor(d: LoginDeps); execute(input: RpcRequest<'v2.auth.cmd.login'>, ctx: UseCaseContext): Promise<Result<RpcResponse<'v2.auth.cmd.login'>, AppError>> }`, `type LoginDeps`.

- [ ] **Step 1: Write the failing test**

`v2/services/auth/src/application/use-cases/login.use-case.spec.ts`:

```ts
import { cmd, GATEWAY, makeFixture, TENANT, withOperator } from '../../../test/support/auth-fixture';
import { LoginUseCase } from './login.use-case';

const LOGIN = 'v2.auth.cmd.login';
const input = (password: string, email = 'operator@example.com') => ({ email, password, userAgent: 'test-agent' });

describe('LoginUseCase (spec §7.1 "Giriş", contracts §6.1(c) "Login")', () => {
  it('a correct password opens an opaque LOGIN challenge — never a session, never a JWT', async () => {
    const f = makeFixture();
    await withOperator(f);
    const r = await new LoginUseCase(f.core).execute(input('correct horse battery'), cmd(LOGIN, GATEWAY));
    expect(r.ok && r.value.next).toBe('TOTP');
    if (!r.ok) return;
    expect(r.value.challengeToken).not.toContain('.');                       // not a JWT
    expect(f.store.t.challenges).toHaveLength(1);
    expect(f.store.t.challenges[0]).toMatchObject({ purpose: 'LOGIN', challengeHash: `sha:${r.value.challengeToken}`, consumedAt: null });
    expect(r.value.challengeExpiresAt).toBe('2026-10-02T12:05:00.000Z');       // 5 minutes
    expect(f.store.t.sessions).toHaveLength(0);
  });

  it('an operator without TOTP gets an ENROLMENT challenge (first login, spec §7.1 "İlk kurulum")', async () => {
    const f = makeFixture();
    await withOperator(f, { totp: false });
    const r = await new LoginUseCase(f.core).execute(input('correct horse battery'), cmd(LOGIN, GATEWAY));
    expect(r.ok && r.value.next).toBe('TOTP_ENROLMENT');
    expect(f.store.t.challenges[0]?.purpose).toBe('ENROLMENT');
  });

  it('the e-mail is trimmed and lower-cased', async () => {
    const f = makeFixture();
    await withOperator(f);
    const r = await new LoginUseCase(f.core).execute(input('correct horse battery', '  Operator@Example.COM '), cmd(LOGIN, GATEWAY));
    expect(r.ok).toBe(true);
  });

  it('unknown e-mail and wrong password give the SAME error; the unknown e-mail still costs one compare', async () => {
    const f = makeFixture();
    await withOperator(f);
    const uc = new LoginUseCase(f.core);
    const unknown = await uc.execute(input('whatever', 'nobody@example.com'), cmd(LOGIN, GATEWAY));
    const wrong = await uc.execute(input('wrong password!'), cmd(LOGIN, GATEWAY));
    expect(!unknown.ok && unknown.error.code).toBe('AUTH_INVALID_CREDENTIALS');
    expect(!wrong.ok && wrong.error.code).toBe('AUTH_INVALID_CREDENTIALS');
    expect(!unknown.ok && !wrong.ok && unknown.error.message).toBe(!wrong.ok ? wrong.error.message : '');
    expect(f.hasher.dummyCalls).toBe(1);
    expect(f.store.eventsOf('auth.login-failed').map((e) => (e.data as { operatorId: string | null }).operatorId)).toEqual([null, f.store.t.operators[0]?.id]);
  });

  it('the 5th wrong password locks, resets the counter, emits operator-locked; locked + wrong stays uniform', async () => {
    const f = makeFixture({ lockoutThreshold: 5 });
    const id = await withOperator(f);
    const uc = new LoginUseCase(f.core);
    for (let i = 0; i < 4; i++) await uc.execute(input(`wrong-${i}`), cmd(LOGIN, GATEWAY));
    expect(f.store.t.operators[0]?.failedLogins).toBe(4);
    await f.clock.advance(61_000);                                             // stay under the per-minute limiter
    const fifth = await uc.execute(input('wrong-5'), cmd(LOGIN, GATEWAY));
    expect(!fifth.ok && fifth.error.code).toBe('AUTH_INVALID_CREDENTIALS');
    expect(f.store.t.operators[0]).toMatchObject({ failedLogins: 0, lockedUntil: new Date('2026-10-02T12:16:01.000Z') });
    expect(f.store.eventsOf('auth.operator-locked')).toHaveLength(1);
    const lockedWrong = await uc.execute(input('wrong-6'), cmd(LOGIN, GATEWAY));
    expect(!lockedWrong.ok && lockedWrong.error.code).toBe('AUTH_INVALID_CREDENTIALS');
    const lockedRight = await uc.execute(input('correct horse battery'), cmd(LOGIN, GATEWAY));
    expect(!lockedRight.ok && lockedRight.error).toMatchObject({ code: 'AUTH_ACCOUNT_LOCKED', details: { lockedUntil: '2026-10-02T12:16:01.000Z' } });
    expect(f.store.t.sessions.filter((s) => s.operatorId === id && s.state === 'REVOKED')).toHaveLength(0); // a lock revokes nothing
  });

  it('per-principal rate limit: the 6th attempt in a minute is AUTH_RATE_LIMITED with retryAfterMs, before any lookup', async () => {
    const f = makeFixture({ lockoutThreshold: 20 });
    await withOperator(f);
    const uc = new LoginUseCase(f.core);
    for (let i = 0; i < 5; i++) await uc.execute(input(`wrong-${i}`), cmd(LOGIN, GATEWAY));
    const sixth = await uc.execute(input('correct horse battery'), cmd(LOGIN, GATEWAY));
    expect(!sixth.ok && sixth.error).toMatchObject({ code: 'AUTH_RATE_LIMITED', retriable: true, details: { retryAfterMs: 300_000 } });
  });

  it('an INACTIVE operator with the right password gets AUTH_ACCOUNT_INACTIVE', async () => {
    const f = makeFixture();
    await withOperator(f);
    f.store.t.operators[0]!.status = 'INACTIVE';
    const r = await new LoginUseCase(f.core).execute(input('correct horse battery'), cmd(LOGIN, GATEWAY));
    expect(!r.ok && r.error.code).toBe('AUTH_ACCOUNT_INACTIVE');
  });

  it('a repeat with the same key returns the stored reply, sealed at rest, and opens no second challenge', async () => {
    const f = makeFixture();
    await withOperator(f);
    const uc = new LoginUseCase(f.core);
    const ctx = cmd(LOGIN, GATEWAY, 'same-key');
    const a = await uc.execute(input('correct horse battery'), ctx);
    const b = await uc.execute(input('correct horse battery'), ctx);
    expect(b).toEqual(a);
    expect(f.store.t.challenges).toHaveLength(1);
    const stored = f.store.t.storedCommands[0]?.response as { sealed: string };
    expect(Object.keys(stored)).toEqual(['sealed']);                          // the challenge token is stored sealed (D57)
    expect(stored.sealed.startsWith(`sealed[${TENANT}|auth|processed_commands|response|${LOGIN}:same-key]`)).toBe(true);
    expect(f.store.t.storedCommands[0]).toMatchObject({ tenantId: TENANT, subject: LOGIN, idempotencyKey: 'same-key' });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/application/use-cases/login`   Expected: FAIL with `Cannot find module './login.use-case'`.

- [ ] **Step 3: Implement**

`v2/services/auth/src/application/use-cases/login.use-case.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { authError } from '../../domain/auth-error';
import { isLocked } from '../../domain/lockout';
import { normalizeOperatorEmail } from '../../domain/operator-email';
import type { AuthCore } from '../auth-core';
import { countFailure, noteFailure } from '../failed-attempt';
import { runRecorded, SEALED } from '../recorded';
import type { UseCaseContext } from '../use-case-context';

type Input = RpcRequest<'v2.auth.cmd.login'>;
type Output = RpcResponse<'v2.auth.cmd.login'>;
export type LoginDeps = Pick<AuthCore,
  'tenantId' | 'policy' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'operators' | 'challenges' | 'hasher' | 'tokens' | 'sealer'
  | 'loginLimiter' | 'failedLogins'>;

/** Spec §7.1 "Giriş" (contracts §6.1(c) "Login"): e-mail + password, then an opaque, single-use, 5-minute challenge —
 *  never a session and never a JWT. One uniform error until the password is verified. */
export class LoginUseCase {
  constructor(private readonly d: LoginDeps) {}

  execute(input: Input, ctx: UseCaseContext): Promise<Result<Output, AppError>> {
    return runRecorded(this.d, ctx, SEALED, async (tx) => {
      const email = normalizeOperatorEmail(input.email);
      const now = this.d.clock.wallNow();
      const nowMs = this.d.clock.monotonicMs();
      const gate = this.d.loginLimiter.check(email, nowMs);
      if (!gate.allowed) {
        await noteFailure(this.d, tx, ctx, { operatorId: null, stage: 'PASSWORD', reason: 'RATE_LIMITED', failedLogins: 0 });
        return err(authError('AUTH_RATE_LIMITED', 'too many login attempts', { retryAfterMs: gate.retryAfterMs }));
      }
      this.d.loginLimiter.record(email, nowMs);
      const invalid = authError('AUTH_INVALID_CREDENTIALS', 'invalid credentials');
      const operator = await this.d.operators.findByEmail(this.d.tenantId, email);
      if (!operator) {
        await this.d.hasher.dummyVerify(input.password); // constant time: an unknown e-mail costs one bcrypt compare
        await noteFailure(this.d, tx, ctx, { operatorId: null, stage: 'PASSWORD', reason: 'INVALID_CREDENTIALS', failedLogins: 0 });
        return err(invalid);
      }
      if (!(await this.d.hasher.verify(input.password, operator.passwordHash))) {
        await countFailure(this.d, tx, ctx, operator, 'PASSWORD', 'INVALID_CREDENTIALS');
        return err(invalid);
      }
      if (isLocked(operator.lockedUntil, now)) {
        await noteFailure(this.d, tx, ctx, { operatorId: operator.id, stage: 'PASSWORD', reason: 'LOCKED', failedLogins: operator.failedLogins });
        return err(authError('AUTH_ACCOUNT_LOCKED', 'the account is locked', { lockedUntil: operator.lockedUntil?.toISOString() ?? null }));
      }
      if (operator.status !== 'ACTIVE') {
        await noteFailure(this.d, tx, ctx, { operatorId: operator.id, stage: 'PASSWORD', reason: 'INACTIVE', failedLogins: operator.failedLogins });
        return err(authError('AUTH_ACCOUNT_INACTIVE', 'the account is inactive'));
      }
      const token = this.d.tokens.mint();
      const expiresAt = new Date(now.getTime() + this.d.policy.challengeTtlSec * 1000);
      await this.d.challenges.create(tx, {
        id: this.d.ids.next(), tenantId: this.d.tenantId, operatorId: operator.id, challengeHash: this.d.tokens.digest(token),
        purpose: operator.twoFactorEnabled ? 'LOGIN' : 'ENROLMENT', sessionId: null, expiresAt, userAgent: input.userAgent,
      });
      return ok({ next: operator.twoFactorEnabled ? 'TOTP' : 'TOTP_ENROLMENT', challengeToken: token, challengeExpiresAt: expiresAt.toISOString() });
    });
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/application/use-cases/login`   Expected: PASS, 8 tests.

- [ ] **Step 5: Commit**

```bash
git add services/auth/src/application/use-cases/login.use-case.ts services/auth/src/application/use-cases/login.use-case.spec.ts
git commit -m "feat(v2-auth): login with uniform errors, per-principal limit and an opaque challenge"
```

---

### Task 11: `CompleteTwoFactorUseCase` — the session, the first refresh token and the access token

Spec §7.1 (TOTP mandatory; "TOTP adımı her kullanımda atomik olarak tüketilir"; backup codes; session 30 days absolute; the access token's claims), "Jeton taşıyan yanıtlar" (complete-2fa is `stored-briefly`); contracts §6.1(c) "Second factor", D15, D111, D114, D239, C6. v1 reference (opened; the algorithm, not the code): `backend/src/modules/marketing/services/marketing-auth.service.ts:315-370` (`verify2fa`: a backup code consumed atomically so two concurrent uses cannot both win, then the RFC 6238 step claimed only when strictly newer than the last one) — here both are the §6.1(b) statements behind `consumeBackupCode` / `claimTotpStep`.

**Files:**
- Create: `v2/services/auth/src/application/use-cases/complete-two-factor.use-case.ts`
- Create: `v2/services/auth/test/support/sessions.ts`
- Test: `v2/services/auth/src/application/use-cases/complete-two-factor.use-case.spec.ts`

**Interfaces:**
- Consumes: Tasks 1, 9, 10.
- Produces: `class CompleteTwoFactorUseCase { constructor(d: CompleteTwoFactorDeps); execute(input: RpcRequest<'v2.auth.cmd.complete-2fa'>, ctx: UseCaseContext): Promise<Result<RpcResponse<'v2.auth.cmd.complete-2fa'>, AppError>> }`; `test/support/sessions.ts`: `loginFully(f: Fixture): Promise<RpcResponse<'v2.auth.cmd.complete-2fa'>>` (logs the fixture's operator in and advances the fake clock 30 s so the next TOTP code is a new step).

- [ ] **Step 1: Write the failing test**

`v2/services/auth/src/application/use-cases/complete-two-factor.use-case.spec.ts`:

```ts
import { cmd, codeNow, GATEWAY, makeFixture, withActiveKey, withOperator, type Fixture } from '../../../test/support/auth-fixture';
import { CompleteTwoFactorUseCase } from './complete-two-factor.use-case';
import { LoginUseCase } from './login.use-case';

const C2FA = 'v2.auth.cmd.complete-2fa';
const T0 = Date.parse('2026-10-02T12:00:00.000Z') / 1000;
async function challenge(f: Fixture): Promise<string> {
  const r = await new LoginUseCase(f.core).execute({ email: 'operator@example.com', password: 'correct horse battery', userAgent: null }, cmd('v2.auth.cmd.login', GATEWAY));
  if (!r.ok) throw new Error(r.error.code);
  return r.value.challengeToken;
}

describe('CompleteTwoFactorUseCase (spec §7.1, contracts §6.1(c) "Second factor")', () => {
  it('a correct TOTP creates the session (family root), the first refresh token and an access token with every claim', async () => {
    const f = makeFixture();
    const opId = await withOperator(f);
    await withActiveKey(f);
    const token = await challenge(f);
    const r = await new CompleteTwoFactorUseCase(f.core).execute({ method: 'TOTP', challengeToken: token, code: codeNow(f), userAgent: 'ua' }, cmd(C2FA, GATEWAY));
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    const session = f.store.t.sessions[0]!;
    expect(session).toMatchObject({ operatorId: opId, state: 'ACTIVE', method: 'TOTP', stepUpAt: null, expiresAt: new Date('2026-11-01T12:00:00.000Z') });
    expect(r.value.session).toEqual({ sessionId: session.id, method: 'TOTP', authTime: '2026-10-02T12:00:00.000Z', stepUpAt: null, expiresAt: '2026-11-01T12:00:00.000Z' });
    expect(f.store.t.refreshTokens).toEqual([expect.objectContaining({ sessionId: session.id, parentId: null, tokenHash: `sha:${r.value.refreshToken}` })]);
    expect(r.value.refreshTokenExpiresAt).toBe('2026-11-01T12:00:00.000Z');  // = the session's absolute end (D15)
    const claims = f.signer.signed[0]!;
    expect(claims).toEqual({ iss: 'jeeta-v2-auth', aud: 'jeeta-v2', sub: opId, tid: session.tenantId, typ: 'operator', sid: session.id,
      kid: f.signer.loadedKeys().activeKid, auth_time: T0,
      amr: ['pwd', 'otp'], stepUpAt: 0, iat: claims.iat, exp: claims.iat + 600 });
    expect(r.value.accessTokenExpiresAt).toBe('2026-10-02T12:10:00.000Z');
    expect(f.store.t.challenges[0]?.consumedAt).not.toBeNull();
    expect(f.store.eventsOf('auth.login-succeeded')).toHaveLength(1);
    expect(f.store.auditActions()).toContain('LOGIN_SUCCEEDED');
  });

  it('a wrong code counts toward the challenge AND the lockout (D114); the challenge dies at max attempts', async () => {
    const f = makeFixture({ challengeMaxAttempts: 3, lockoutThreshold: 10 });
    await withOperator(f);
    await withActiveKey(f);
    const token = await challenge(f);
    const uc = new CompleteTwoFactorUseCase(f.core);
    const wrong = codeNow(f) === '000000' ? '000001' : '000000';
    for (let i = 0; i < 3; i++) {
      const r = await uc.execute({ method: 'TOTP', challengeToken: token, code: wrong, userAgent: null }, cmd(C2FA, GATEWAY));
      expect(!r.ok && r.error.code).toBe('AUTH_TOTP_INVALID');
    }
    expect(f.store.t.operators[0]?.failedLogins).toBe(3);
    const dead = await uc.execute({ method: 'TOTP', challengeToken: token, code: codeNow(f), userAgent: null }, cmd(C2FA, GATEWAY));
    expect(!dead.ok && dead.error.code).toBe('AUTH_CHALLENGE_INVALID');
    expect(f.store.t.sessions).toHaveLength(0);
  });

  it('a TOTP step is used once: the same code again is AUTH_TOTP_REPLAYED (RFC 6238 §5.2)', async () => {
    const f = makeFixture();
    await withOperator(f);
    await withActiveKey(f);
    const uc = new CompleteTwoFactorUseCase(f.core);
    const code = codeNow(f);
    expect((await uc.execute({ method: 'TOTP', challengeToken: await challenge(f), code, userAgent: null }, cmd(C2FA, GATEWAY))).ok).toBe(true);
    const again = await uc.execute({ method: 'TOTP', challengeToken: await challenge(f), code, userAgent: null }, cmd(C2FA, GATEWAY));
    expect(!again.ok && again.error.code).toBe('AUTH_TOTP_REPLAYED');
  });

  it('a backup code works once and creates a BACKUP_CODE session', async () => {
    const f = makeFixture();
    await withOperator(f, { backupCodes: ['0123456789'] });
    await withActiveKey(f);
    const uc = new CompleteTwoFactorUseCase(f.core);
    const first = await uc.execute({ method: 'BACKUP_CODE', challengeToken: await challenge(f), backupCode: '0123456789', userAgent: null }, cmd(C2FA, GATEWAY));
    expect(first.ok && first.value.session.method).toBe('BACKUP_CODE');
    const second = await uc.execute({ method: 'BACKUP_CODE', challengeToken: await challenge(f), backupCode: '0123456789', userAgent: null }, cmd(C2FA, GATEWAY));
    expect(!second.ok && second.error.code).toBe('AUTH_BACKUP_CODE_INVALID');
  });

  it('expired, unknown and enrolment challenges are refused with their own codes', async () => {
    const f = makeFixture();
    await withOperator(f);
    await withActiveKey(f);
    const uc = new CompleteTwoFactorUseCase(f.core);
    const token = await challenge(f);
    await f.clock.advance(300_000);
    expect(await uc.execute({ method: 'TOTP', challengeToken: token, code: codeNow(f), userAgent: null }, cmd(C2FA, GATEWAY)))
      .toMatchObject({ ok: false, error: { code: 'AUTH_CHALLENGE_EXPIRED' } });
    expect(await uc.execute({ method: 'TOTP', challengeToken: 'z'.repeat(43), code: codeNow(f), userAgent: null }, cmd(C2FA, GATEWAY)))
      .toMatchObject({ ok: false, error: { code: 'AUTH_CHALLENGE_INVALID' } });
    f.store.t.operators[0]!.twoFactorEnabled = false;
    const enrolment = await challenge(f);
    expect(await uc.execute({ method: 'TOTP', challengeToken: enrolment, code: codeNow(f), userAgent: null }, cmd(C2FA, GATEWAY)))
      .toMatchObject({ ok: false, error: { code: 'AUTH_TOTP_NOT_ENROLLED' } });
  });

  it('a lock set during the login ends the challenge with AUTH_ACCOUNT_LOCKED (C6)', async () => {
    const f = makeFixture();
    await withOperator(f);
    await withActiveKey(f);
    const token = await challenge(f);
    f.store.t.operators[0]!.lockedUntil = new Date('2026-10-02T12:15:00.000Z');
    const r = await new CompleteTwoFactorUseCase(f.core).execute({ method: 'TOTP', challengeToken: token, code: codeNow(f), userAgent: null }, cmd(C2FA, GATEWAY));
    expect(!r.ok && r.error.code).toBe('AUTH_ACCOUNT_LOCKED');
    expect(f.store.t.challenges[0]?.consumedAt).not.toBeNull();
  });

  it('no signing key: AUTH_KEYS_UNAVAILABLE and NOTHING is written or recorded, so the same key can be retried', async () => {
    const f = makeFixture();
    await withOperator(f);
    const token = await challenge(f);
    const ctx = cmd(C2FA, GATEWAY, 'retry-me');
    const code = codeNow(f);
    const r = await new CompleteTwoFactorUseCase(f.core).execute({ method: 'TOTP', challengeToken: token, code, userAgent: null }, ctx);
    expect(!r.ok && r.error.code).toBe('AUTH_KEYS_UNAVAILABLE');
    expect(f.store.t.sessions).toHaveLength(0);
    expect(f.store.t.challenges[0]?.consumedAt).toBeNull();
    expect(f.store.t.operators[0]?.twoFactorLastStep).toBe(0);
    expect(f.store.t.storedCommands.filter((s) => s.idempotencyKey === 'retry-me')).toHaveLength(0);
    await withActiveKey(f);
    expect((await new CompleteTwoFactorUseCase(f.core).execute({ method: 'TOTP', challengeToken: token, code, userAgent: null }, ctx)).ok).toBe(true);
  });

  it('the token-bearing reply is replayed only within 10 s, then COMMON_REPLY_EXPIRED (D239)', async () => {
    const f = makeFixture();
    await withOperator(f);
    await withActiveKey(f);
    const uc = new CompleteTwoFactorUseCase(f.core);
    const req = { method: 'TOTP' as const, challengeToken: await challenge(f), code: codeNow(f), userAgent: null };
    const ctx = cmd(C2FA, GATEWAY, 'k-brief');
    const first = await uc.execute(req, ctx);
    await f.clock.advance(9_000);
    expect(await uc.execute(req, ctx)).toEqual(first);
    await f.clock.advance(2_000);
    expect(await uc.execute(req, ctx)).toMatchObject({ ok: false, error: { code: 'COMMON_REPLY_EXPIRED' } });
    expect(f.store.t.sessions).toHaveLength(1);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/application/use-cases/complete-two-factor`   Expected: FAIL with `Cannot find module './complete-two-factor.use-case'`.

- [ ] **Step 3: Implement**

`v2/services/auth/src/application/use-cases/complete-two-factor.use-case.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { authError } from '../../domain/auth-error';
import { isLocked } from '../../domain/lockout';
import { issueAccessGrant } from '../access-grant';
import type { AuthCore } from '../auth-core';
import { AuthRecords } from '../emit';
import { countFailure, noteFailure } from '../failed-attempt';
import { abort, runRecorded, SEALED_BRIEFLY } from '../recorded';
import type { UseCaseContext } from '../use-case-context';

type Input = RpcRequest<'v2.auth.cmd.complete-2fa'>;
type Output = RpcResponse<'v2.auth.cmd.complete-2fa'>;
export type CompleteTwoFactorDeps = Pick<AuthCore,
  'tenantId' | 'policy' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'operators' | 'challenges' | 'sessions' | 'refreshTokens'
  | 'totp' | 'signer' | 'sealer' | 'tokens' | 'failedLogins'>;

const DAY_MS = 86_400_000;

/** Spec §7.1 second factor (contracts §6.1(c) "Second factor"): TOTP or a backup code on a LOGIN challenge creates the
 *  session (the refresh-token family root), its first refresh token and an access token. A wrong code counts toward
 *  the challenge's attempts AND the lockout (D114). The challenge is consumed only on success. */
export class CompleteTwoFactorUseCase {
  constructor(private readonly d: CompleteTwoFactorDeps) {}

  execute(input: Input, ctx: UseCaseContext): Promise<Result<Output, AppError>> {
    return runRecorded(this.d, ctx, SEALED_BRIEFLY, async (tx) => {
      const now = this.d.clock.wallNow();
      const hash = this.d.tokens.digest(input.challengeToken);
      const stage = input.method === 'TOTP' ? 'TOTP' : 'BACKUP_CODE';
      const challenge = await this.d.challenges.findByHash(this.d.tenantId, hash);
      if (!challenge || challenge.consumedAt !== null) {
        await noteFailure(this.d, tx, ctx, { operatorId: challenge?.operatorId ?? null, stage: 'CHALLENGE', reason: 'CHALLENGE_INVALID', failedLogins: 0 });
        return err(authError('AUTH_CHALLENGE_INVALID', 'the challenge is unknown or already used'));
      }
      if (challenge.expiresAt.getTime() <= now.getTime()) {
        await noteFailure(this.d, tx, ctx, { operatorId: challenge.operatorId, stage: 'CHALLENGE', reason: 'CHALLENGE_EXPIRED', failedLogins: 0 });
        return err(authError('AUTH_CHALLENGE_EXPIRED', 'the challenge has expired'));
      }
      if (challenge.purpose === 'ENROLMENT') return err(authError('AUTH_TOTP_NOT_ENROLLED', 'enrol TOTP first, then log in again'));
      const operator = await this.d.operators.findById(this.d.tenantId, challenge.operatorId);
      if (!operator) return err(authError('AUTH_CHALLENGE_INVALID', 'the challenge is unknown or already used'));
      if (isLocked(operator.lockedUntil, now)) {
        await this.d.challenges.consume(tx, this.d.tenantId, hash, now); // a lock ends the login in progress (C6)
        await noteFailure(this.d, tx, ctx, { operatorId: operator.id, stage, reason: 'LOCKED', failedLogins: operator.failedLogins });
        return err(authError('AUTH_ACCOUNT_LOCKED', 'the account is locked', { lockedUntil: operator.lockedUntil?.toISOString() ?? null }));
      }
      if (!operator.twoFactorEnabled || operator.twoFactorSecret === null) return err(authError('AUTH_TOTP_NOT_ENROLLED', 'TOTP is not enabled'));

      if (input.method === 'TOTP') {
        const secret = this.d.sealer.open(operator.twoFactorSecret, { tenantId: this.d.tenantId, table: 'operators', column: 'twoFactorSecret', rowId: operator.id });
        if (!secret.ok) abort(secret.error);
        const step = this.d.totp.verifyStep(secret.value, input.code, now.getTime());
        if (step < 0) {
          await this.d.challenges.recordWrongCode(tx, challenge.id, this.d.policy.challengeMaxAttempts, now);
          await countFailure(this.d, tx, ctx, operator, 'TOTP', 'TOTP_INVALID');
          return err(authError('AUTH_TOTP_INVALID', 'the code is wrong'));
        }
        if (!(await this.d.operators.claimTotpStep(tx, operator.id, step))) {
          await noteFailure(this.d, tx, ctx, { operatorId: operator.id, stage: 'TOTP', reason: 'TOTP_REPLAYED', failedLogins: operator.failedLogins });
          return err(authError('AUTH_TOTP_REPLAYED', 'this code was already used; wait for the next one'));
        }
      } else if (!(await this.d.operators.consumeBackupCode(tx, operator.id, this.d.totp.hashBackupCode(input.backupCode)))) {
        await this.d.challenges.recordWrongCode(tx, challenge.id, this.d.policy.challengeMaxAttempts, now);
        await countFailure(this.d, tx, ctx, operator, 'BACKUP_CODE', 'BACKUP_CODE_INVALID');
        return err(authError('AUTH_BACKUP_CODE_INVALID', 'the backup code is wrong or used'));
      }
      if (!(await this.d.challenges.consume(tx, this.d.tenantId, hash, now))) abort(authError('AUTH_CHALLENGE_INVALID', 'the challenge was used meanwhile'));

      const session = {
        id: this.d.ids.next(), method: input.method, authTime: now, stepUpAt: null,
        expiresAt: new Date(now.getTime() + this.d.policy.sessionMaxDays * DAY_MS),
      } as const;
      await this.d.sessions.create(tx, { id: session.id, tenantId: this.d.tenantId, operatorId: operator.id, method: session.method,
        authTime: now, expiresAt: session.expiresAt, userAgent: input.userAgent });
      const refreshToken = this.d.tokens.mint();
      await this.d.refreshTokens.insert(tx, { id: this.d.ids.next(), tenantId: this.d.tenantId, sessionId: session.id,
        tokenHash: this.d.tokens.digest(refreshToken), parentId: null, issuedAt: now, expiresAt: session.expiresAt });
      await this.d.operators.recordSuccessfulLogin(tx, operator.id, now);
      const records = new AuthRecords(this.d);
      await this.d.events.emit(tx, [records.event('auth.login-succeeded', { operatorId: operator.id, sessionId: session.id, method: session.method }, ctx)]);
      await this.d.audit.append(tx, records.audit(ctx, 'LOGIN_SUCCEEDED', 'session', session.id, { method: session.method }));
      const grant = await issueAccessGrant(this.d, { ...operator, failedLogins: 0, lockedUntil: null, lastLoginAt: now }, session, now);
      if (!grant.ok) abort(grant.error);
      return ok({ ...grant.value, refreshToken, refreshTokenExpiresAt: session.expiresAt.toISOString() });
    });
  }
}
```

`v2/services/auth/test/support/sessions.ts`:

```ts
// Logs the fixture's operator in through the real use cases and returns what the gateway would hold.
import type { RpcResponse } from '@jeeta/contracts';
import { CompleteTwoFactorUseCase } from '../../src/application/use-cases/complete-two-factor.use-case';
import { LoginUseCase } from '../../src/application/use-cases/login.use-case';
import { cmd, codeNow, GATEWAY, type Fixture } from './auth-fixture';

export async function loginFully(f: Fixture): Promise<RpcResponse<'v2.auth.cmd.complete-2fa'>> {
  const l = await new LoginUseCase(f.core).execute({ email: 'operator@example.com', password: 'correct horse battery', userAgent: null }, cmd('v2.auth.cmd.login', GATEWAY));
  if (!l.ok) throw new Error(l.error.code);
  const r = await new CompleteTwoFactorUseCase(f.core).execute({ method: 'TOTP', challengeToken: l.value.challengeToken, code: codeNow(f), userAgent: null },
    cmd('v2.auth.cmd.complete-2fa', GATEWAY));
  if (!r.ok) throw new Error(r.error.code);
  await f.clock.advance(30_000);                                               // the next TOTP code is a new step
  return r.value;
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/application/use-cases/complete-two-factor`   Expected: PASS, 8 tests.

- [ ] **Step 5: Commit**

```bash
git add services/auth/src/application/use-cases/complete-two-factor.use-case.ts services/auth/src/application/use-cases/complete-two-factor.use-case.spec.ts services/auth/test/support/sessions.ts
git commit -m "feat(v2-auth): second factor creates the session family root and the first tokens"
```


---

### Task 12: TOTP enrolment, re-enrolment and disabling

Spec §7.1 "İlk kurulum" (an operator without TOTP gets no session: enrol and enable over the opaque challenge, then log in again; re-enrolment and disabling from an open session need a step-up and no second code), "Çıkış, parola değişikliği ve TOTP değişikliği … oturumu ve bütün jetonlarını aynı işlemde iptal eder"; contracts §6.1(c) "Enrolment", "Operator identity", D41, D112, D113. v1 reference (opened): `backend/src/modules/marketing/services/two-factor.service.ts:55-100` (`beginEnroll` / `enable`) — v2 keeps the shape (a pending secret, the first code proves it, ten backup codes shown once), keeps the pending secret on the ENROLMENT challenge instead of the operator row (a re-enrolment never disables a working TOTP before the new one is proven), and records the enabling code's step (v1 `enable` calls plain `verifyTotp`, `:88`, and records none).

**Files:**
- Create: `v2/services/auth/src/application/use-cases/session-guard.ts`, `enrol-totp.use-case.ts`, `enable-totp.use-case.ts`, `disable-totp.use-case.ts`
- Test: `v2/services/auth/src/application/use-cases/totp-enrolment.use-case.spec.ts`

**Interfaces:**
- Consumes: Tasks 1, 3, 9, 10, 11.
- Produces:
  - `ownLiveSession(d: { sessions; tenantId; clock }, ctx, sessionId): Promise<Result<SessionRecord, AppError>>` (operator actor only; another operator's session → `COMMON_FORBIDDEN`; revoked or past its end → `AUTH_SESSION_REVOKED`); `armAllowed(via: 'challenge' | 'session', ctx): boolean`
  - `class EnrolTotpUseCase`, `class EnableTotpUseCase`, `class DisableTotpUseCase`, each `execute(input: RpcRequest<'v2.auth.cmd.totp-…'>, ctx: UseCaseContext): Promise<Result<RpcResponse<…>, AppError>>`

- [ ] **Step 1: Write the failing test**

`v2/services/auth/src/application/use-cases/totp-enrolment.use-case.spec.ts`:

```ts
import { cmd, codeNow, GATEWAY, makeFixture, operatorActor, TENANT, withActiveKey, withOperator, type Fixture } from '../../../test/support/auth-fixture';
import { CompleteTwoFactorUseCase } from './complete-two-factor.use-case';
import { DisableTotpUseCase } from './disable-totp.use-case';
import { EnableTotpUseCase } from './enable-totp.use-case';
import { EnrolTotpUseCase } from './enrol-totp.use-case';
import { LoginUseCase } from './login.use-case';

const login = async (f: Fixture): Promise<string> => {
  const r = await new LoginUseCase(f.core).execute({ email: 'operator@example.com', password: 'correct horse battery', userAgent: null }, cmd('v2.auth.cmd.login', GATEWAY));
  if (!r.ok) throw new Error(r.error.code);
  return r.value.challengeToken;
};
async function sessionFor(f: Fixture): Promise<string> {
  const r = await new CompleteTwoFactorUseCase(f.core).execute({ method: 'TOTP', challengeToken: await login(f), code: codeNow(f), userAgent: null }, cmd('v2.auth.cmd.complete-2fa', GATEWAY));
  if (!r.ok) throw new Error(r.error.code);
  return r.value.session.sessionId;
}

describe('TOTP enrolment (spec §7.1 "İlk kurulum", D112, D113)', () => {
  it('first login: enrol over the challenge, enable with the NEW secret\'s first code — no session; then log in normally', async () => {
    const f = makeFixture();
    const opId = await withOperator(f, { totp: false });
    await withActiveKey(f);
    const challengeToken = await login(f);
    const enrol = await new EnrolTotpUseCase(f.core).execute({ via: 'challenge', challengeToken }, cmd('v2.auth.cmd.totp-enrol', GATEWAY));
    expect(enrol.ok).toBe(true);
    if (!enrol.ok) return;
    expect(enrol.value.challengeToken).toBe(challengeToken);
    expect(enrol.value.secretBase32).toMatch(/^[A-Z2-7]{32}$/);
    expect(enrol.value.otpauthUri).toBe(`otpauth://totp/Jeeta%20v2:operator%40example.com?secret=${enrol.value.secretBase32}&issuer=Jeeta%20v2&algorithm=SHA1&digits=6&period=30`);
    expect(enrol.value.qrSvg.startsWith('<svg')).toBe(true);
    const pending = f.store.t.challenges[0]?.pendingSecret ?? '';
    expect(pending).toBe(`sealed[${TENANT}|auth|two_factor_challenges|pendingSecret|${f.store.t.challenges[0]?.id}]${enrol.value.secretBase32}`);

    const enable = await new EnableTotpUseCase(f.core).execute(
      { via: 'challenge', challengeToken, code: codeNow(f, enrol.value.secretBase32) }, cmd('v2.auth.cmd.totp-enable', GATEWAY));
    expect(enable.ok && enable.value.revokedSessions).toBe(0);
    expect(enable.ok && enable.value.backupCodes).toHaveLength(10);
    expect(f.store.t.sessions).toHaveLength(0);                               // spec: "oturum almaz", "sonra baştan giriş yapar"
    expect(f.store.t.operators[0]).toMatchObject({ id: opId, twoFactorEnabled: true,
      twoFactorSecret: `sealed[${TENANT}|auth|operators|twoFactorSecret|${opId}]${enrol.value.secretBase32}` });
    expect(f.store.t.operators[0]?.twoFactorBackupCodes).toEqual(enable.ok ? enable.value.backupCodes.map((c) => f.core.totp.hashBackupCode(c)) : []);

    await f.clock.advance(30_000);                                             // the enable step is consumed: use the next one
    const next = await login(f);
    const done = await new CompleteTwoFactorUseCase(f.core).execute({ method: 'TOTP', challengeToken: next, code: codeNow(f, enrol.value.secretBase32), userAgent: null },
      cmd('v2.auth.cmd.complete-2fa', GATEWAY));
    expect(done.ok).toBe(true);
  });

  it('enrol over a LOGIN challenge (TOTP already on) is AUTH_TOTP_ALREADY_ENABLED; the challenge arm refuses an operator actor', async () => {
    const f = makeFixture();
    const opId = await withOperator(f);
    const token = await login(f);
    expect(await new EnrolTotpUseCase(f.core).execute({ via: 'challenge', challengeToken: token }, cmd('v2.auth.cmd.totp-enrol', GATEWAY)))
      .toMatchObject({ ok: false, error: { code: 'AUTH_TOTP_ALREADY_ENABLED' } });
    expect(await new EnrolTotpUseCase(f.core).execute({ via: 'challenge', challengeToken: token }, cmd('v2.auth.cmd.totp-enrol', operatorActor(opId))))
      .toMatchObject({ ok: false, error: { code: 'COMMON_FORBIDDEN' } });
  });

  it('a wrong first code burns an attempt of the challenge but does not lock the account', async () => {
    const f = makeFixture({ challengeMaxAttempts: 2 });
    await withOperator(f, { totp: false });
    const challengeToken = await login(f);
    const enrol = await new EnrolTotpUseCase(f.core).execute({ via: 'challenge', challengeToken }, cmd('v2.auth.cmd.totp-enrol', GATEWAY));
    if (!enrol.ok) throw new Error('enrol');
    const good = codeNow(f, enrol.value.secretBase32);
    const bad = good === '000000' ? '000001' : '000000';
    const uc = new EnableTotpUseCase(f.core);
    expect(await uc.execute({ via: 'challenge', challengeToken, code: bad }, cmd('v2.auth.cmd.totp-enable', GATEWAY))).toMatchObject({ ok: false, error: { code: 'AUTH_TOTP_INVALID' } });
    expect(await uc.execute({ via: 'challenge', challengeToken, code: bad }, cmd('v2.auth.cmd.totp-enable', GATEWAY))).toMatchObject({ ok: false, error: { code: 'AUTH_TOTP_INVALID' } });
    expect(await uc.execute({ via: 'challenge', challengeToken, code: good }, cmd('v2.auth.cmd.totp-enable', GATEWAY))).toMatchObject({ ok: false, error: { code: 'AUTH_CHALLENGE_INVALID' } });
    expect(f.store.t.operators[0]?.failedLogins).toBe(0);
  });

  it('re-enrolment from a session (step-up flagged) opens a new challenge; enabling revokes every session (a TOTP change)', async () => {
    const f = makeFixture();
    const opId = await withOperator(f);
    await withActiveKey(f);
    const sid = await sessionFor(f);
    const actor = operatorActor(opId, Math.floor(f.clock.wallNow().getTime() / 1000));
    const enrol = await new EnrolTotpUseCase(f.core).execute({ via: 'session', sessionId: sid }, cmd('v2.auth.cmd.totp-enrol', actor));
    if (!enrol.ok) throw new Error(enrol.error.code);
    expect(f.store.t.challenges.find((c) => c.sessionId === sid)?.purpose).toBe('ENROLMENT');
    expect(f.store.t.audit.find((a) => a.action === 'TOTP_ENROLMENT_STARTED')?.detail).toEqual({ via: 'session', stepUpAt: actor.kind === 'operator' ? actor.stepUpAt : null });
    await f.clock.advance(30_000);
    const enable = await new EnableTotpUseCase(f.core).execute(
      { via: 'session', sessionId: sid, challengeToken: enrol.value.challengeToken, code: codeNow(f, enrol.value.secretBase32) }, cmd('v2.auth.cmd.totp-enable', actor));
    expect(enable.ok && enable.value.revokedSessions).toBe(1);
    expect(f.store.t.sessions[0]).toMatchObject({ state: 'REVOKED', revokedReason: 'TOTP_CHANGED' });
    expect(f.store.eventsOf('auth.session-revoked')).toHaveLength(1);
    expect(f.store.t.refreshTokens.every((r) => r.revokedAt !== null)).toBe(true);
  });

  it('the session arm refuses another operator\'s session (COMMON_FORBIDDEN) and the gateway\'s system actor', async () => {
    const f = makeFixture();
    const opId = await withOperator(f);
    await withActiveKey(f);
    const sid = await sessionFor(f);
    expect(await new EnrolTotpUseCase(f.core).execute({ via: 'session', sessionId: sid }, cmd('v2.auth.cmd.totp-enrol', operatorActor('01900000-0000-7000-8000-0000000000ff'))))
      .toMatchObject({ ok: false, error: { code: 'COMMON_FORBIDDEN' } });
    expect(await new EnrolTotpUseCase(f.core).execute({ via: 'session', sessionId: sid }, cmd('v2.auth.cmd.totp-enrol', GATEWAY)))
      .toMatchObject({ ok: false, error: { code: 'COMMON_FORBIDDEN' } });
    expect(opId).toBeDefined();
  });

  it('disable needs no code, clears the secret and revokes every session; the next login is an enrolment', async () => {
    const f = makeFixture();
    const opId = await withOperator(f);
    await withActiveKey(f);
    await sessionFor(f);
    const r = await new DisableTotpUseCase(f.core).execute({}, cmd('v2.auth.cmd.totp-disable', operatorActor(opId, 1)));
    expect(r).toEqual({ ok: true, value: { revokedSessions: 1 } });
    expect(f.store.t.operators[0]).toMatchObject({ twoFactorEnabled: false, twoFactorSecret: null, twoFactorBackupCodes: [], twoFactorLastStep: null });
    const again = await new LoginUseCase(f.core).execute({ email: 'operator@example.com', password: 'correct horse battery', userAgent: null }, cmd('v2.auth.cmd.login', GATEWAY));
    expect(again.ok && again.value.next).toBe('TOTP_ENROLMENT');
    expect(await new DisableTotpUseCase(f.core).execute({}, cmd('v2.auth.cmd.totp-disable', operatorActor(opId, 1))))
      .toMatchObject({ ok: false, error: { code: 'AUTH_TOTP_NOT_ENROLLED' } });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/application/use-cases/totp-enrolment`   Expected: FAIL with `Cannot find module './disable-totp.use-case'`.

- [ ] **Step 3: Implement**

`v2/services/auth/src/application/use-cases/session-guard.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import { authError } from '../../domain/auth-error';
import type { AuthCore } from '../auth-core';
import type { SessionRecord } from '../ports/session.repository.port';
import type { UseCaseContext } from '../use-case-context';

/** Contracts §6.1(c) "Operator identity": the gateway injects `sessionId` from the verified token's `sid`; it must be
 *  a session of `actor.id` (else COMMON_FORBIDDEN) and ACTIVE and unexpired (else AUTH_SESSION_REVOKED). */
export async function ownLiveSession(
  d: Pick<AuthCore, 'sessions' | 'tenantId' | 'clock'>, ctx: UseCaseContext, sessionId: string,
): Promise<Result<SessionRecord, AppError>> {
  if (ctx.actor.kind !== 'operator') return err(authError('COMMON_FORBIDDEN', 'this request needs the operator actor'));
  const session = await d.sessions.findById(d.tenantId, sessionId);
  if (!session) return err(authError('AUTH_SESSION_REVOKED', 'the session is not active'));
  if (session.operatorId !== ctx.actor.id) return err(authError('COMMON_FORBIDDEN', 'the session belongs to another operator'));
  if (session.state !== 'ACTIVE' || session.expiresAt.getTime() <= d.clock.wallNow().getTime()) {
    return err(authError('AUTH_SESSION_REVOKED', 'the session is not active'));
  }
  return ok(session);
}

/** The arm rule of totp-enrol / totp-enable: `via: 'challenge'` only with the system actor, `via: 'session'` only with
 *  the operator actor (contracts §6.1(c) "Operator identity"). */
export function armAllowed(via: 'challenge' | 'session', ctx: UseCaseContext): boolean {
  return via === 'challenge' ? ctx.actor.kind === 'system' : ctx.actor.kind === 'operator';
}
```

`v2/services/auth/src/application/use-cases/enrol-totp.use-case.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { authError } from '../../domain/auth-error';
import type { AuthCore } from '../auth-core';
import { AuthRecords, stepUpOf } from '../emit';
import { runRecorded, SEALED } from '../recorded';
import type { UseCaseContext } from '../use-case-context';
import { armAllowed, ownLiveSession } from './session-guard';

type Input = RpcRequest<'v2.auth.cmd.totp-enrol'>;
type Output = RpcResponse<'v2.auth.cmd.totp-enrol'>;
export type EnrolTotpDeps = Pick<AuthCore,
  'tenantId' | 'policy' | 'clock' | 'ids' | 'uow' | 'audit' | 'operators' | 'challenges' | 'sessions' | 'totp' | 'sealer' | 'qr' | 'tokens'>;

/** Spec §7.1 "İlk kurulum" + re-enrolment (D112): a new TOTP secret, sealed on an ENROLMENT challenge until
 *  totp-enable proves it. Via challenge: the first login's challenge, no session. Via session: a logged-in operator
 *  (step-up flagged) opens a new ENROLMENT challenge. A repeat with a new key replaces the pending secret. */
export class EnrolTotpUseCase {
  constructor(private readonly d: EnrolTotpDeps) {}

  execute(input: Input, ctx: UseCaseContext): Promise<Result<Output, AppError>> {
    return runRecorded(this.d, ctx, SEALED, async (tx) => {
      if (!armAllowed(input.via, ctx)) return err(authError('COMMON_FORBIDDEN', 'wrong actor for this enrolment arm'));
      const now = this.d.clock.wallNow();
      let challengeId: string;
      let challengeToken: string;
      let expiresAt: Date;
      let operatorId: string;
      if (input.via === 'challenge') {
        const c = await this.d.challenges.findByHash(this.d.tenantId, this.d.tokens.digest(input.challengeToken));
        if (!c || c.consumedAt !== null || c.sessionId !== null) return err(authError('AUTH_CHALLENGE_INVALID', 'the challenge is unknown or already used'));
        if (c.expiresAt.getTime() <= now.getTime()) return err(authError('AUTH_CHALLENGE_EXPIRED', 'the challenge has expired'));
        if (c.purpose === 'LOGIN') return err(authError('AUTH_TOTP_ALREADY_ENABLED', 'TOTP is already enabled'));
        challengeId = c.id; challengeToken = input.challengeToken; expiresAt = c.expiresAt; operatorId = c.operatorId;
      } else {
        const session = await ownLiveSession(this.d, ctx, input.sessionId);
        if (!session.ok) return session;
        challengeId = this.d.ids.next(); challengeToken = this.d.tokens.mint(); operatorId = session.value.operatorId;
        expiresAt = new Date(now.getTime() + this.d.policy.challengeTtlSec * 1000);
        await this.d.challenges.create(tx, { id: challengeId, tenantId: this.d.tenantId, operatorId, challengeHash: this.d.tokens.digest(challengeToken),
          purpose: 'ENROLMENT', sessionId: session.value.id, expiresAt, userAgent: null });
      }
      const operator = await this.d.operators.findById(this.d.tenantId, operatorId);
      if (!operator) return err(authError('AUTH_CHALLENGE_INVALID', 'the challenge is unknown or already used'));
      if (input.via === 'challenge' && operator.twoFactorEnabled) return err(authError('AUTH_TOTP_ALREADY_ENABLED', 'TOTP is already enabled'));
      const secret = this.d.totp.generateSecret();
      await this.d.challenges.setPendingSecret(tx, challengeId,
        this.d.sealer.seal(secret, { tenantId: this.d.tenantId, table: 'two_factor_challenges', column: 'pendingSecret', rowId: challengeId }));
      const records = new AuthRecords(this.d);
      await this.d.audit.append(tx, records.audit(ctx, 'TOTP_ENROLMENT_STARTED', 'operator', operator.id, { via: input.via, stepUpAt: stepUpOf(ctx) }));
      const otpauthUri = this.d.totp.otpauthUri(secret, operator.email, this.d.policy.totpIssuer);
      return ok({ challengeToken, challengeExpiresAt: expiresAt.toISOString(), secretBase32: secret, otpauthUri, qrSvg: await this.d.qr.svg(otpauthUri) });
    });
  }
}
```

`v2/services/auth/src/application/use-cases/enable-totp.use-case.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { authError } from '../../domain/auth-error';
import type { AuthCore } from '../auth-core';
import { AuthRecords, stepUpOf } from '../emit';
import { noteFailure } from '../failed-attempt';
import { abort, runRecorded, SEALED } from '../recorded';
import { revokeAllSessions } from '../revoke';
import type { UseCaseContext } from '../use-case-context';
import { armAllowed, ownLiveSession } from './session-guard';

type Input = RpcRequest<'v2.auth.cmd.totp-enable'>;
type Output = RpcResponse<'v2.auth.cmd.totp-enable'>;
export type EnableTotpDeps = Pick<AuthCore,
  'tenantId' | 'policy' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'operators' | 'challenges' | 'sessions' | 'totp' | 'sealer' | 'tokens'
  | 'failedLogins'>;

/** Spec §7.1: `code` is the first code of the NEW secret. Success enables TOTP with 10 fresh backup codes (shown once)
 *  and consumes the challenge. Via challenge no session is created (the operator logs in again); via session it is a
 *  TOTP change: every session is revoked in the same transaction (D112). */
export class EnableTotpUseCase {
  constructor(private readonly d: EnableTotpDeps) {}

  execute(input: Input, ctx: UseCaseContext): Promise<Result<Output, AppError>> {
    return runRecorded(this.d, ctx, SEALED, async (tx) => {
      if (!armAllowed(input.via, ctx)) return err(authError('COMMON_FORBIDDEN', 'wrong actor for this enrolment arm'));
      const now = this.d.clock.wallNow();
      if (input.via === 'session') {
        const session = await ownLiveSession(this.d, ctx, input.sessionId);
        if (!session.ok) return session;
      }
      const hash = this.d.tokens.digest(input.challengeToken);
      const c = await this.d.challenges.findByHash(this.d.tenantId, hash);
      const expectedSession = input.via === 'session' ? input.sessionId : null;
      if (!c || c.consumedAt !== null || c.purpose !== 'ENROLMENT' || c.sessionId !== expectedSession
        || (ctx.actor.kind === 'operator' && c.operatorId !== ctx.actor.id)) {
        return err(authError('AUTH_CHALLENGE_INVALID', 'the challenge is unknown or already used'));
      }
      if (c.expiresAt.getTime() <= now.getTime()) return err(authError('AUTH_CHALLENGE_EXPIRED', 'the challenge has expired'));
      if (c.pendingSecret === null) return err(authError('AUTH_TOTP_NOT_ENROLLED', 'call totp-enrol first'));
      const operator = await this.d.operators.findById(this.d.tenantId, c.operatorId);
      if (!operator || (input.via === 'challenge' && operator.twoFactorEnabled)) {
        return err(authError('AUTH_CHALLENGE_INVALID', 'the challenge is unknown or already used'));
      }
      const secret = this.d.sealer.open(c.pendingSecret, { tenantId: this.d.tenantId, table: 'two_factor_challenges', column: 'pendingSecret', rowId: c.id });
      if (!secret.ok) abort(secret.error);
      const step = this.d.totp.verifyStep(secret.value, input.code, now.getTime());
      if (step < 0) {
        await this.d.challenges.recordWrongCode(tx, c.id, this.d.policy.challengeMaxAttempts, now);
        await noteFailure(this.d, tx, ctx, { operatorId: operator.id, stage: 'TOTP', reason: 'TOTP_INVALID', failedLogins: operator.failedLogins });
        return err(authError('AUTH_TOTP_INVALID', 'the code is wrong'));
      }
      if (!(await this.d.challenges.consume(tx, this.d.tenantId, hash, now))) abort(authError('AUTH_CHALLENGE_INVALID', 'the challenge was used meanwhile'));
      const backupCodes = this.d.totp.generateBackupCodes(10);
      await this.d.operators.enableTotp(tx, operator.id,
        this.d.sealer.seal(secret.value, { tenantId: this.d.tenantId, table: 'operators', column: 'twoFactorSecret', rowId: operator.id }),
        backupCodes.map((code) => this.d.totp.hashBackupCode(code)), step);
      const revoked = input.via === 'session' ? await revokeAllSessions(this.d, tx, ctx, operator.id, 'TOTP_CHANGED') : [];
      const records = new AuthRecords(this.d);
      await this.d.audit.append(tx, records.audit(ctx, 'TOTP_ENABLED', 'operator', operator.id,
        { via: input.via, revokedSessions: revoked.length, stepUpAt: stepUpOf(ctx) }));
      return ok({ backupCodes, revokedSessions: revoked.length });
    });
  }
}
```

`v2/services/auth/src/application/use-cases/disable-totp.use-case.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { authError } from '../../domain/auth-error';
import type { AuthCore } from '../auth-core';
import { AuthRecords, stepUpOf } from '../emit';
import { runRecorded, PLAIN } from '../recorded';
import { revokeAllSessions } from '../revoke';
import type { UseCaseContext } from '../use-case-context';

type Input = RpcRequest<'v2.auth.cmd.totp-disable'>;
type Output = RpcResponse<'v2.auth.cmd.totp-disable'>;
export type DisableTotpDeps = Pick<AuthCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'operators' | 'sessions' | 'sealer'>;

/** Spec §7.1: turning TOTP off needs a step-up and no second code (D113); it is a TOTP change, so every session is
 *  revoked. TOTP stays mandatory: the next login is an enrolment. */
export class DisableTotpUseCase {
  constructor(private readonly d: DisableTotpDeps) {}

  execute(_input: Input, ctx: UseCaseContext): Promise<Result<Output, AppError>> {
    return runRecorded(this.d, ctx, PLAIN, async (tx) => {
      if (ctx.actor.kind !== 'operator') return err(authError('COMMON_FORBIDDEN', 'this request needs the operator actor'));
      const operator = await this.d.operators.findById(this.d.tenantId, ctx.actor.id);
      if (!operator || !operator.twoFactorEnabled) return err(authError('AUTH_TOTP_NOT_ENROLLED', 'TOTP is not enabled'));
      await this.d.operators.clearTotp(tx, operator.id);
      const revoked = await revokeAllSessions(this.d, tx, ctx, operator.id, 'TOTP_CHANGED');
      await this.d.audit.append(tx, new AuthRecords(this.d).audit(ctx, 'TOTP_DISABLED', 'operator', operator.id,
        { revokedSessions: revoked.length, stepUpAt: stepUpOf(ctx) }));
      return ok({ revokedSessions: revoked.length });
    });
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/application/use-cases/totp-enrolment`   Expected: PASS, 6 tests.

- [ ] **Step 5: Commit**

```bash
git add services/auth/src/application/use-cases
git commit -m "feat(v2-auth): TOTP enrolment over the challenge, re-enrolment and disable from a session"
```

---

### Task 13: `RefreshSessionUseCase` and `LogoutUseCase`

Spec §7.1 (opaque refresh, SHA-256 at rest, rotated on every use; reuse inside the family revokes the family; "döndürme atomiktir … 0 satır = tekrar"; "aile kökü açık bir `sessions` satırıdır"; the 10 s tolerance rule; logout revokes the session and its tokens and publishes `session-revoked`); contracts §6.1(b) "Refresh rotation and the tolerance rule" steps 1–4, §6.1(c), D14, D15, D128, D239. v1 base (opened; the algorithm, not the class): `backend/src/modules/mcp-oauth/mcp-oauth-token.service.ts:181-221` (`refresh`: look up by hash, a revoked token replays → revoke the chain, expired, rotate, issue) and `:283-328` (`revokeFamily` / `revokeFrom`). The three spec fixes are here: rotation is the atomic `UPDATE … WHERE "rotatedAt" IS NULL AND "revokedAt" IS NULL` (v1 read then wrote, `:208-211`); the family root is the `sessions` row (v1 rooted it at an authorization code and walked `parentId`, `:283-306`), so "revoke the family" is one `revoke(session)`; and the tolerance rule (v1 had none).

**Files:**
- Create: `v2/services/auth/src/application/use-cases/refresh-session.use-case.ts`, `logout.use-case.ts`
- Test: `v2/services/auth/src/application/use-cases/refresh-session.use-case.spec.ts`

**Interfaces:**
- Consumes: `classifyPresentedRefresh`, `toleranceApplies` (Task 1); `runRecorded`, `SEALED_BRIEFLY`, `PLAIN`, `abort`, `issueAccessGrant`, `announceRevoked`, `AuthRecords` (Task 9); `loginFully` (Task 11).
- Produces: `class RefreshSessionUseCase { execute(input: RpcRequest<'v2.auth.cmd.refresh'>, ctx): Promise<Result<SessionTokens, AppError>> }`, `class LogoutUseCase { execute(input: RpcRequest<'v2.auth.cmd.logout'>, ctx): Promise<Result<{ revoked: boolean }, AppError>> }`.

- [ ] **Step 1: Write the failing test**

`v2/services/auth/src/application/use-cases/refresh-session.use-case.spec.ts`:

```ts
import { cmd, GATEWAY, makeFixture, withActiveKey, withOperator } from '../../../test/support/auth-fixture';
import { loginFully } from '../../../test/support/sessions';
import { LogoutUseCase } from './logout.use-case';
import { RefreshSessionUseCase } from './refresh-session.use-case';

const REFRESH = 'v2.auth.cmd.refresh';
const setup = async () => {
  const f = makeFixture();
  await withOperator(f);
  await withActiveKey(f);
  const tokens = await loginFully(f);
  return { f, tokens, uc: new RefreshSessionUseCase(f.core) };
};

describe('RefreshSessionUseCase (spec §7.1, contracts §6.1(b) "Refresh rotation and the tolerance rule")', () => {
  it('rotates: a new refresh token, the same session end, a fresh access token, stepUpAt carried forward', async () => {
    const { f, tokens, uc } = await setup();
    f.store.t.sessions[0]!.stepUpAt = new Date('2026-10-02T12:00:20.000Z');
    const r = await uc.execute({ refreshToken: tokens.refreshToken, userAgent: null }, cmd(REFRESH, GATEWAY));
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    expect(r.value.refreshToken).not.toBe(tokens.refreshToken);
    expect(r.value.refreshTokenExpiresAt).toBe(tokens.refreshTokenExpiresAt);        // rotation never extends the session (D15)
    expect(f.signer.signed.at(-1)?.stepUpAt).toBe(Date.parse('2026-10-02T12:00:20.000Z') / 1000);
    const [parent, child] = f.store.t.refreshTokens;
    expect(parent).toMatchObject({ rotatedAt: f.clock.wallNow(), successorId: child?.id });
    expect(child).toMatchObject({ parentId: parent?.id, tokenHash: `sha:${r.value.refreshToken}` });
  });

  it('tolerance: the same old token within 10 s gets the SAME successor back and writes nothing new', async () => {
    const { f, tokens, uc } = await setup();
    const first = await uc.execute({ refreshToken: tokens.refreshToken, userAgent: null }, cmd(REFRESH, GATEWAY));
    await f.clock.advance(9_000);
    const retry = await uc.execute({ refreshToken: tokens.refreshToken, userAgent: null }, cmd(REFRESH, GATEWAY));
    expect(first.ok && retry.ok && retry.value.refreshToken).toBe(first.ok ? first.value.refreshToken : 'x');
    expect(f.store.t.refreshTokens).toHaveLength(2);
    expect(f.store.t.sessions[0]?.state).toBe('ACTIVE');
  });

  it('reuse after the window revokes the whole family and emits refresh-reuse-detected + session-revoked', async () => {
    const { f, tokens, uc } = await setup();
    const first = await uc.execute({ refreshToken: tokens.refreshToken, userAgent: null }, cmd(REFRESH, GATEWAY));
    await f.clock.advance(11_000);
    const reuse = await uc.execute({ refreshToken: tokens.refreshToken, userAgent: null }, cmd(REFRESH, GATEWAY));
    expect(!reuse.ok && reuse.error.code).toBe('AUTH_REFRESH_REUSED');
    expect(f.store.t.sessions[0]).toMatchObject({ state: 'REVOKED', revokedReason: 'REFRESH_REUSE' });
    expect(f.store.eventsOf('auth.refresh-reuse-detected')).toHaveLength(1);
    expect(f.store.eventsOf('auth.session-revoked')).toHaveLength(1);
    const successor = await uc.execute({ refreshToken: first.ok ? first.value.refreshToken : '', userAgent: null }, cmd(REFRESH, GATEWAY));
    expect(!successor.ok && successor.error.code).toBe('AUTH_SESSION_REVOKED');       // the successor died with its family
  });

  it('the tolerance ends as soon as the successor itself is used', async () => {
    const { tokens, uc } = await setup();
    const first = await uc.execute({ refreshToken: tokens.refreshToken, userAgent: null }, cmd(REFRESH, GATEWAY));
    if (!first.ok) throw new Error('first');
    await uc.execute({ refreshToken: first.value.refreshToken, userAgent: null }, cmd(REFRESH, GATEWAY));
    const old = await uc.execute({ refreshToken: tokens.refreshToken, userAgent: null }, cmd(REFRESH, GATEWAY));
    expect(!old.ok && old.error.code).toBe('AUTH_REFRESH_REUSED');
  });

  it('unknown → AUTH_REFRESH_INVALID; after logout → AUTH_SESSION_REVOKED; after 30 days → AUTH_REFRESH_EXPIRED', async () => {
    const { f, tokens, uc } = await setup();
    expect(await uc.execute({ refreshToken: 'u'.repeat(43), userAgent: null }, cmd(REFRESH, GATEWAY))).toMatchObject({ ok: false, error: { code: 'AUTH_REFRESH_INVALID' } });
    await f.clock.advance(30 * 86_400_000);
    expect(await uc.execute({ refreshToken: tokens.refreshToken, userAgent: null }, cmd(REFRESH, GATEWAY))).toMatchObject({ ok: false, error: { code: 'AUTH_REFRESH_EXPIRED' } });
    await new LogoutUseCase(f.core).execute({ refreshToken: tokens.refreshToken, sessionId: null }, cmd('v2.auth.cmd.logout', GATEWAY));
    expect(await uc.execute({ refreshToken: tokens.refreshToken, userAgent: null }, cmd(REFRESH, GATEWAY))).toMatchObject({ ok: false, error: { code: 'AUTH_SESSION_REVOKED' } });
  });

  it('the access token never outlives the session: exp = min(iat + 600, session end)', async () => {
    const { f, tokens, uc } = await setup();
    await f.clock.advance(30 * 86_400_000 - 120_000);
    const r = await uc.execute({ refreshToken: tokens.refreshToken, userAgent: null }, cmd(REFRESH, GATEWAY));
    expect(r.ok && r.value.accessTokenExpiresAt).toBe(tokens.refreshTokenExpiresAt);
  });

  it('the successor is sealed to its parent row: a sealed value moved to another row does not open', async () => {
    const { f, tokens, uc } = await setup();
    await uc.execute({ refreshToken: tokens.refreshToken, userAgent: null }, cmd(REFRESH, GATEWAY));
    const parent = f.store.t.refreshTokens[0]!;
    expect(parent.successorSealed?.startsWith(`sealed[${parent.tenantId}|auth|refresh_tokens|successorSealed|${parent.id}]`)).toBe(true);
  });
});

describe('LogoutUseCase', () => {
  it('revokes the session of the refresh token (or of sessionId), publishes session-revoked once; nothing matched is still ok', async () => {
    const { f, tokens } = await setup();
    const uc = new LogoutUseCase(f.core);
    expect(await uc.execute({ refreshToken: tokens.refreshToken, sessionId: null }, cmd('v2.auth.cmd.logout', GATEWAY))).toEqual({ ok: true, value: { revoked: true } });
    expect(await uc.execute({ refreshToken: null, sessionId: tokens.session.sessionId }, cmd('v2.auth.cmd.logout', GATEWAY))).toEqual({ ok: true, value: { revoked: false } });
    expect(await uc.execute({ refreshToken: 'n'.repeat(43), sessionId: null }, cmd('v2.auth.cmd.logout', GATEWAY))).toEqual({ ok: true, value: { revoked: false } });
    expect(f.store.eventsOf('auth.session-revoked').map((e) => e.data)).toEqual([
      { sessionId: tokens.session.sessionId, operatorId: tokens.operator.id, reason: 'LOGOUT', revokedAt: f.clock.wallNowIso() }]);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/application/use-cases/refresh-session`   Expected: FAIL with `Cannot find module './logout.use-case'`.

- [ ] **Step 3: Implement**

`v2/services/auth/src/application/use-cases/refresh-session.use-case.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { authError } from '../../domain/auth-error';
import { classifyPresentedRefresh, toleranceApplies } from '../../domain/refresh-rules';
import { issueAccessGrant } from '../access-grant';
import type { AuthCore } from '../auth-core';
import { AuthRecords } from '../emit';
import { abort, runRecorded, SEALED_BRIEFLY } from '../recorded';
import { announceRevoked } from '../revoke';
import type { UseCaseContext } from '../use-case-context';

type Input = RpcRequest<'v2.auth.cmd.refresh'>;
type Output = RpcResponse<'v2.auth.cmd.refresh'>;
export type RefreshSessionDeps = Pick<AuthCore,
  'tenantId' | 'policy' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'operators' | 'sessions' | 'refreshTokens' | 'signer' | 'sealer' | 'tokens'>;

/** Spec §7.1 rotating refresh (contracts §6.1(b) steps 1–4, D14, D15): atomic rotation; within 10 s the same old token
 *  gets the SAME successor back (a lost reply must not log the always-on console out); otherwise a second use is reuse
 *  and the whole family (the session) is revoked. Rotation never extends the session's absolute end. */
export class RefreshSessionUseCase {
  constructor(private readonly d: RefreshSessionDeps) {}

  execute(input: Input, ctx: UseCaseContext): Promise<Result<Output, AppError>> {
    return runRecorded(this.d, ctx, SEALED_BRIEFLY, async (tx) => {
      const now = this.d.clock.wallNow();
      const hash = this.d.tokens.digest(input.refreshToken);
      const token = await this.d.refreshTokens.findByHash(this.d.tenantId, hash);
      const session = token ? await this.d.sessions.findById(this.d.tenantId, token.sessionId) : null;
      const verdict = classifyPresentedRefresh(token, session, now);
      if (verdict === 'INVALID') return err(authError('AUTH_REFRESH_INVALID', 'the refresh token is not valid'));
      if (verdict === 'SESSION_REVOKED') return err(authError('AUTH_SESSION_REVOKED', 'the session was revoked'));
      if (verdict === 'EXPIRED') return err(authError('AUTH_REFRESH_EXPIRED', 'the session reached its absolute end'));
      if (!token || !session) abort(authError('COMMON_INTERNAL', 'unreachable: a usable refresh token without a session'));
      const operator = await this.d.operators.findById(this.d.tenantId, session.operatorId);
      if (!operator) return err(authError('AUTH_SESSION_REVOKED', 'the session was revoked'));
      const aad = { tenantId: this.d.tenantId, table: 'refresh_tokens', column: 'successorSealed', rowId: token.id };

      const successor = this.d.tokens.mint();
      const successorId = this.d.ids.next();
      if (await this.d.refreshTokens.rotate(tx, token.id, now, successorId, this.d.sealer.seal(successor, aad))) {
        await this.d.refreshTokens.insert(tx, { id: successorId, tenantId: this.d.tenantId, sessionId: session.id,
          tokenHash: this.d.tokens.digest(successor), parentId: token.id, issuedAt: now, expiresAt: token.expiresAt });
        if (token.parentId !== null) await this.d.refreshTokens.markSuccessorUsed(tx, token.parentId, now);
        await this.d.sessions.touchRefreshed(tx, session.id, now);
        const grant = await issueAccessGrant(this.d, operator, session, now);
        if (!grant.ok) abort(grant.error);
        return ok({ ...grant.value, refreshToken: successor, refreshTokenExpiresAt: token.expiresAt.toISOString() });
      }

      const current = await this.d.refreshTokens.findByHash(this.d.tenantId, hash);
      if (current && current.successorSealed !== null && toleranceApplies(current, session.state, now, this.d.policy.refreshToleranceSec)) {
        const same = this.d.sealer.open(current.successorSealed, aad);
        if (!same.ok) abort(same.error);
        const grant = await issueAccessGrant(this.d, operator, session, now);
        if (!grant.ok) abort(grant.error);
        return ok({ ...grant.value, refreshToken: same.value, refreshTokenExpiresAt: token.expiresAt.toISOString() });
      }

      if (await this.d.sessions.revoke(tx, session.id, 'REFRESH_REUSE', now)) {
        const records = new AuthRecords(this.d);
        await this.d.events.emit(tx, [records.event('auth.refresh-reuse-detected', {
          sessionId: session.id, operatorId: session.operatorId, refreshTokenId: token.id,
          rotatedAt: (current?.rotatedAt ?? now).toISOString(), reusedAt: now.toISOString(),
        }, ctx)]);
        await this.d.audit.append(tx, records.audit(ctx, 'REFRESH_REUSE_DETECTED', 'session', session.id, null));
        await announceRevoked(this.d, tx, ctx, session.operatorId, [session.id], 'REFRESH_REUSE', now);
      }
      return err(authError('AUTH_REFRESH_REUSED', 'the refresh token was already used; the session is revoked'));
    });
  }
}
```

`v2/services/auth/src/application/use-cases/logout.use-case.ts`:

```ts
import { ok, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import type { AuthCore } from '../auth-core';
import { runRecorded, PLAIN } from '../recorded';
import { announceRevoked } from '../revoke';
import type { UseCaseContext } from '../use-case-context';

type Input = RpcRequest<'v2.auth.cmd.logout'>;
type Output = RpcResponse<'v2.auth.cmd.logout'>;
export type LogoutDeps = Pick<AuthCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'sessions' | 'refreshTokens' | 'sealer' | 'tokens'>;

/** Spec §7.1: logout revokes the session of the refresh cookie, else of the still-valid access cookie's `sid`
 *  (D128), with all its refresh tokens, and publishes session-revoked. Nothing matched is still a success. */
export class LogoutUseCase {
  constructor(private readonly d: LogoutDeps) {}

  execute(input: Input, ctx: UseCaseContext): Promise<Result<Output, AppError>> {
    return runRecorded(this.d, ctx, PLAIN, async (tx) => {
      const now = this.d.clock.wallNow();
      const byToken = input.refreshToken !== null ? await this.d.refreshTokens.findByHash(this.d.tenantId, this.d.tokens.digest(input.refreshToken)) : null;
      const sessionId = byToken?.sessionId ?? input.sessionId;
      const session = sessionId !== null ? await this.d.sessions.findById(this.d.tenantId, sessionId) : null;
      if (!session) return ok({ revoked: false });
      const revoked = await this.d.sessions.revoke(tx, session.id, 'LOGOUT', now);
      if (revoked) await announceRevoked(this.d, tx, ctx, session.operatorId, [session.id], 'LOGOUT', now);
      return ok({ revoked });
    });
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/application/use-cases/refresh-session`   Expected: PASS, 8 tests.

- [ ] **Step 5: Commit**

```bash
git add services/auth/src/application/use-cases
git commit -m "feat(v2-auth): atomic refresh rotation with the 10 s tolerance and family revocation; logout"
```

---

### Task 14: `StepUpUseCase` and `ChangePasswordUseCase`

Spec §7.1 "Yükseltilmiş doğrulama" (a TOTP entered within the last 5 minutes; success gives a new access token whose `stepUpAt` is now; "Çalınmış bir erişim çerezi 10 dakikada bunların hiçbirini yapamaz"; every TOTP use consumes its step), "parola değişikliği … oturumu ve bütün jetonlarını aynı işlemde iptal eder"; contracts §6.1(c) "Step-up" (per-session limit; a wrong code counts toward the lockout, audited `STEP_UP_FAILED`, `login-failed` with `stage: 'STEP_UP'`; no backup codes), D54, D111, D113, D114, C6. The step-up *check* (`STEP_UP_REQUIRED`) is admission's (plan 01a `admitRequest` rule 8, applied by `MessageBus.handle`); Task 20 proves it end to end.

**Files:**
- Create: `v2/services/auth/src/application/use-cases/step-up.use-case.ts`, `change-password.use-case.ts`
- Test: `v2/services/auth/src/application/use-cases/step-up.use-case.spec.ts`

**Interfaces:**
- Consumes: Tasks 9, 11, 12 (`ownLiveSession`).
- Produces: `class StepUpUseCase { execute(input: RpcRequest<'v2.auth.cmd.step-up'>, ctx): Promise<Result<AccessGrant, AppError>> }`, `class ChangePasswordUseCase { execute(input: RpcRequest<'v2.auth.cmd.change-password'>, ctx): Promise<Result<{ revokedSessions: number }, AppError>> }`.

- [ ] **Step 1: Write the failing test**

`v2/services/auth/src/application/use-cases/step-up.use-case.spec.ts`:

```ts
import { cmd, codeNow, makeFixture, operatorActor, withActiveKey, withOperator } from '../../../test/support/auth-fixture';
import { loginFully } from '../../../test/support/sessions';
import { ChangePasswordUseCase } from './change-password.use-case';
import { LoginUseCase } from './login.use-case';
import { StepUpUseCase } from './step-up.use-case';

const STEP = 'v2.auth.cmd.step-up';
const setup = async (policy = {}) => {
  const f = makeFixture(policy);
  const opId = await withOperator(f);
  await withActiveKey(f);
  const tokens = await loginFully(f);
  return { f, opId, sid: tokens.session.sessionId, uc: new StepUpUseCase(f.core) };
};

describe('StepUpUseCase (spec §7.1 "Yükseltilmiş doğrulama")', () => {
  it('a fresh TOTP sets sessions.stepUpAt = now and returns an access token whose stepUpAt claim is that instant', async () => {
    const { f, opId, sid, uc } = await setup();
    const r = await uc.execute({ sessionId: sid, code: codeNow(f) }, cmd(STEP, operatorActor(opId)));
    expect(r.ok).toBe(true);
    const nowSec = Math.floor(f.clock.wallNow().getTime() / 1000);
    expect(f.signer.signed.at(-1)?.stepUpAt).toBe(nowSec);
    expect(r.ok && r.value.session.stepUpAt).toBe(f.clock.wallNowIso());
    expect(f.store.t.sessions[0]?.stepUpAt).toEqual(f.clock.wallNow());
    expect(f.store.auditActions()).toContain('STEP_UP');
  });

  it('a wrong code counts toward the lockout (D114) and is audited STEP_UP_FAILED; a lock does not block a step-up', async () => {
    const { f, opId, sid, uc } = await setup({ lockoutThreshold: 2 });
    const good = codeNow(f);
    const bad = good === '000000' ? '000001' : '000000';
    await uc.execute({ sessionId: sid, code: bad }, cmd(STEP, operatorActor(opId)));
    await uc.execute({ sessionId: sid, code: bad }, cmd(STEP, operatorActor(opId)));
    expect(f.store.t.operators[0]?.lockedUntil).not.toBeNull();
    expect(f.store.auditActions().filter((a) => a === 'STEP_UP_FAILED')).toHaveLength(2);
    expect(f.store.eventsOf('auth.login-failed').at(-1)?.data).toMatchObject({ stage: 'STEP_UP', reason: 'TOTP_INVALID' });
    expect((await uc.execute({ sessionId: sid, code: good }, cmd(STEP, operatorActor(opId)))).ok).toBe(true); // the open session still steps up
  });

  it('another operator\'s session is COMMON_FORBIDDEN; a revoked one AUTH_SESSION_REVOKED; the 6th attempt in a minute AUTH_RATE_LIMITED', async () => {
    const { f, opId, sid, uc } = await setup({ lockoutThreshold: 50 });
    expect(await uc.execute({ sessionId: sid, code: codeNow(f) }, cmd(STEP, operatorActor('01900000-0000-7000-8000-0000000000ee'))))
      .toMatchObject({ ok: false, error: { code: 'COMMON_FORBIDDEN' } });
    const bad = codeNow(f) === '000000' ? '000001' : '000000';
    for (let i = 0; i < 5; i++) await uc.execute({ sessionId: sid, code: bad }, cmd(STEP, operatorActor(opId)));
    expect(await uc.execute({ sessionId: sid, code: codeNow(f) }, cmd(STEP, operatorActor(opId))))
      .toMatchObject({ ok: false, error: { code: 'AUTH_RATE_LIMITED' } });
    f.store.t.sessions[0]!.state = 'REVOKED';
    expect(await uc.execute({ sessionId: sid, code: codeNow(f) }, cmd(STEP, operatorActor(opId))))
      .toMatchObject({ ok: false, error: { code: 'AUTH_SESSION_REVOKED' } });
  });
});

describe('ChangePasswordUseCase', () => {
  it('verifies the current password, stores the new hash and revokes every session; the old password stops working', async () => {
    const { f, opId } = await setup();
    const r = await new ChangePasswordUseCase(f.core).execute({ currentPassword: 'correct horse battery', newPassword: 'a brand new passphrase' },
      cmd('v2.auth.cmd.change-password', operatorActor(opId, 1)));
    expect(r).toEqual({ ok: true, value: { revokedSessions: 1 } });
    expect(f.store.t.sessions[0]).toMatchObject({ state: 'REVOKED', revokedReason: 'PASSWORD_CHANGED' });
    expect(f.store.t.audit.find((a) => a.action === 'PASSWORD_CHANGED')?.detail).toEqual({ revokedSessions: 1, stepUpAt: 1 });
    const old = await new LoginUseCase(f.core).execute({ email: 'operator@example.com', password: 'correct horse battery', userAgent: null }, cmd('v2.auth.cmd.login', { kind: 'system', id: 'gateway:anonymous' }));
    expect(!old.ok && old.error.code).toBe('AUTH_INVALID_CREDENTIALS');
  });

  it('a wrong current password is AUTH_INVALID_CREDENTIALS, counts toward the lockout and changes nothing', async () => {
    const { f, opId } = await setup();
    const r = await new ChangePasswordUseCase(f.core).execute({ currentPassword: 'not the password', newPassword: 'a brand new passphrase' },
      cmd('v2.auth.cmd.change-password', operatorActor(opId, 1)));
    expect(!r.ok && r.error.code).toBe('AUTH_INVALID_CREDENTIALS');
    expect(f.store.t.operators[0]?.failedLogins).toBe(1);
    expect(f.store.t.sessions[0]?.state).toBe('ACTIVE');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/application/use-cases/step-up`   Expected: FAIL with `Cannot find module './change-password.use-case'`.

- [ ] **Step 3: Implement**

`v2/services/auth/src/application/use-cases/step-up.use-case.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { authError } from '../../domain/auth-error';
import { issueAccessGrant } from '../access-grant';
import type { AuthCore } from '../auth-core';
import { AuthRecords } from '../emit';
import { countFailure, noteFailure } from '../failed-attempt';
import { abort, runRecorded, SEALED_BRIEFLY } from '../recorded';
import type { UseCaseContext } from '../use-case-context';
import { ownLiveSession } from './session-guard';

type Input = RpcRequest<'v2.auth.cmd.step-up'>;
type Output = RpcResponse<'v2.auth.cmd.step-up'>;
export type StepUpDeps = Pick<AuthCore,
  'tenantId' | 'policy' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'operators' | 'sessions' | 'totp' | 'signer' | 'sealer'
  | 'stepUpLimiter' | 'failedLogins'>;

/** Spec §7.1 "Yükseltilmiş doğrulama": a fresh TOTP inside an open session sets sessions.stepUpAt = now and returns an
 *  access token whose stepUpAt claim is that instant. Per-session rate limit; a wrong code counts toward the lockout
 *  (D114) but a lock never blocks a step-up in an open session; backup codes are not accepted here. */
export class StepUpUseCase {
  constructor(private readonly d: StepUpDeps) {}

  execute(input: Input, ctx: UseCaseContext): Promise<Result<Output, AppError>> {
    return runRecorded(this.d, ctx, SEALED_BRIEFLY, async (tx) => {
      const now = this.d.clock.wallNow();
      const nowMs = this.d.clock.monotonicMs();
      const live = await ownLiveSession(this.d, ctx, input.sessionId);
      if (!live.ok) return live;
      const session = live.value;
      const gate = this.d.stepUpLimiter.check(session.id, nowMs);
      if (!gate.allowed) {
        await noteFailure(this.d, tx, ctx, { operatorId: session.operatorId, stage: 'STEP_UP', reason: 'RATE_LIMITED', failedLogins: 0 });
        return err(authError('AUTH_RATE_LIMITED', 'too many step-up attempts', { retryAfterMs: gate.retryAfterMs }));
      }
      this.d.stepUpLimiter.record(session.id, nowMs);
      const operator = await this.d.operators.findById(this.d.tenantId, session.operatorId);
      if (!operator || !operator.twoFactorEnabled || operator.twoFactorSecret === null) return err(authError('AUTH_TOTP_NOT_ENROLLED', 'TOTP is not enabled'));
      const secret = this.d.sealer.open(operator.twoFactorSecret, { tenantId: this.d.tenantId, table: 'operators', column: 'twoFactorSecret', rowId: operator.id });
      if (!secret.ok) abort(secret.error);
      const step = this.d.totp.verifyStep(secret.value, input.code, now.getTime());
      if (step < 0) {
        await countFailure(this.d, tx, ctx, operator, 'STEP_UP', 'TOTP_INVALID');
        return err(authError('AUTH_TOTP_INVALID', 'the code is wrong'));
      }
      if (!(await this.d.operators.claimTotpStep(tx, operator.id, step))) {
        await noteFailure(this.d, tx, ctx, { operatorId: operator.id, stage: 'STEP_UP', reason: 'TOTP_REPLAYED', failedLogins: operator.failedLogins });
        return err(authError('AUTH_TOTP_REPLAYED', 'this code was already used; wait for the next one'));
      }
      if (!(await this.d.sessions.recordStepUp(tx, session.id, now))) abort(authError('AUTH_SESSION_REVOKED', 'the session is not active'));
      await this.d.audit.append(tx, new AuthRecords(this.d).audit(ctx, 'STEP_UP', 'session', session.id, null));
      const grant = await issueAccessGrant(this.d, operator, { ...session, stepUpAt: now }, now);
      if (!grant.ok) abort(grant.error);
      return ok(grant.value);
    });
  }
}
```

`v2/services/auth/src/application/use-cases/change-password.use-case.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { authError } from '../../domain/auth-error';
import type { AuthCore } from '../auth-core';
import { AuthRecords, stepUpOf } from '../emit';
import { countFailure } from '../failed-attempt';
import { runRecorded, PLAIN } from '../recorded';
import { revokeAllSessions } from '../revoke';
import type { UseCaseContext } from '../use-case-context';

type Input = RpcRequest<'v2.auth.cmd.change-password'>;
type Output = RpcResponse<'v2.auth.cmd.change-password'>;
export type ChangePasswordDeps = Pick<AuthCore,
  'tenantId' | 'policy' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'operators' | 'sessions' | 'hasher' | 'sealer' | 'failedLogins'>;

/** Spec §7.1: step-up flagged; the current password is verified (a wrong one counts toward the lockout), the new one is
 *  hashed with bcrypt, and every session of the operator is revoked in the same transaction. */
export class ChangePasswordUseCase {
  constructor(private readonly d: ChangePasswordDeps) {}

  execute(input: Input, ctx: UseCaseContext): Promise<Result<Output, AppError>> {
    return runRecorded(this.d, ctx, PLAIN, async (tx) => {
      if (ctx.actor.kind !== 'operator') return err(authError('COMMON_FORBIDDEN', 'this request needs the operator actor'));
      const operator = await this.d.operators.findById(this.d.tenantId, ctx.actor.id);
      if (!operator) return err(authError('COMMON_FORBIDDEN', 'unknown operator'));
      if (!(await this.d.hasher.verify(input.currentPassword, operator.passwordHash))) {
        await countFailure(this.d, tx, ctx, operator, 'PASSWORD', 'INVALID_CREDENTIALS');
        return err(authError('AUTH_INVALID_CREDENTIALS', 'the current password is wrong'));
      }
      await this.d.operators.setPassword(tx, operator.id, await this.d.hasher.hash(input.newPassword), this.d.clock.wallNow());
      const revoked = await revokeAllSessions(this.d, tx, ctx, operator.id, 'PASSWORD_CHANGED');
      await this.d.audit.append(tx, new AuthRecords(this.d).audit(ctx, 'PASSWORD_CHANGED', 'operator', operator.id,
        { revokedSessions: revoked.length, stepUpAt: stepUpOf(ctx) }));
      return ok({ revokedSessions: revoked.length });
    });
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/application/use-cases/step-up`   Expected: PASS, 5 tests.

- [ ] **Step 5: Commit**

```bash
git add services/auth/src/application/use-cases
git commit -m "feat(v2-auth): step-up with a fresh TOTP and password change that revokes every session"
```


---

### Task 15: Meta risk acceptance, the `v2-control` mirror, `me` and `revoked-sessions`

Spec §7.1 "Meta riski kabul kaydı burada tutulur: `record-risk-acceptance` komutu (step-up ister) kimin, ne zaman, hangi maddeyi kabul ettiğini yazar ve `v2-control` kovasına `metaRiskAccepted` anahtarını koyar", §10.3 (the phone opens no channel without it), §7.7 (the gateway fills its revocation set with `revoked-sessions {since: now − 75 min}`); contracts §5.5 (`v2-control`: auth is the only writer of `metaRiskAccepted`, re-asserted every 30 s), §6.1(c) "Risk acceptance", D101, D118, C7.

**Files:**
- Create: `v2/services/auth/src/application/use-cases/publish-control.use-case.ts`, `record-risk-acceptance.use-case.ts`, `get-me.use-case.ts`, `list-revoked-sessions.use-case.ts`
- Test: `v2/services/auth/src/application/use-cases/risk-and-me.use-case.spec.ts`

**Interfaces:**
- Consumes: `RISK_STATEMENT_VERSIONS`, `type MetaRiskAcceptedValue` from `@jeeta/contracts`; Tasks 9, 11, 12, 13.
- Produces:
  - `class PublishControlUseCase { execute(): Promise<'NOTHING_ACCEPTED' | 'IN_SYNC' | 'WRITTEN' | 'FAILED'>; status(): ControlStatus }`, `interface ControlStatus { accepted: boolean | null; inSync: boolean | null; lastOkAtMs: number | null }`
  - `class RecordRiskAcceptanceUseCase { constructor(d: RecordRiskAcceptanceDeps /* AuthCore Pick + publishControl */); execute(input, ctx): Promise<Result<RiskAcceptanceView, AppError>> }`
  - `class GetMeUseCase { execute(input: { sessionId }, ctx) }`, `class ListRevokedSessionsUseCase { execute(input: { since }) }`, `REVOKED_PAGE = 1000`

- [ ] **Step 1: Write the failing test**

`v2/services/auth/src/application/use-cases/risk-and-me.use-case.spec.ts`:

```ts
import { RISK_STATEMENT_VERSIONS } from '@jeeta/contracts';
import { cmd, makeFixture, operatorActor, query, withActiveKey, withOperator } from '../../../test/support/auth-fixture';
import { loginFully } from '../../../test/support/sessions';
import { GetMeUseCase } from './get-me.use-case';
import { ListRevokedSessionsUseCase } from './list-revoked-sessions.use-case';
import { LogoutUseCase } from './logout.use-case';
import { PublishControlUseCase } from './publish-control.use-case';
import { RecordRiskAcceptanceUseCase } from './record-risk-acceptance.use-case';

const SHA = 'a'.repeat(64);
const setup = async () => {
  const f = makeFixture();
  const opId = await withOperator(f);
  await withActiveKey(f);
  const tokens = await loginFully(f);
  const publishControl = new PublishControlUseCase(f.core);
  return { f, opId, tokens, publishControl, record: new RecordRiskAcceptanceUseCase({ ...f.core, publishControl }) };
};

describe('RecordRiskAcceptanceUseCase + PublishControlUseCase (spec §7.1, §10.3, D101, D118)', () => {
  it('appends who/when/which item with the step-up instant, then writes v2-control.metaRiskAccepted', async () => {
    const { f, opId, record, publishControl } = await setup();
    const stepUpAt = Math.floor(f.clock.wallNow().getTime() / 1000) - 30;
    const r = await record.execute({ item: 'META_TERMS_PHONE_CHANNELS', statementVersion: RISK_STATEMENT_VERSIONS.META_TERMS_PHONE_CHANNELS, statementSha256: SHA },
      cmd('v2.auth.cmd.record-risk-acceptance', operatorActor(opId, stepUpAt)));
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    expect(f.store.t.risks[0]).toMatchObject({ operatorId: opId, statementSha256: SHA, stepUpAt: new Date(stepUpAt * 1000) });
    expect(f.control.value).toEqual({ acceptanceId: r.value.id, operatorId: opId, item: 'META_TERMS_PHONE_CHANNELS',
      statementVersion: '2026-10-02', acceptedAt: r.value.acceptedAt });
    expect(f.store.eventsOf('auth.risk-accepted')).toHaveLength(1);
    expect(f.store.t.audit.find((a) => a.action === 'RISK_ACCEPTED')?.detail).toMatchObject({ stepUpAt });
    expect(publishControl.status()).toMatchObject({ accepted: true, inSync: true });
  });

  it('a statement version other than the current one is AUTH_RISK_STATEMENT_MISMATCH and writes nothing', async () => {
    const { f, opId, record } = await setup();
    const r = await record.execute({ item: 'META_TERMS_PHONE_CHANNELS', statementVersion: '2025-01-01', statementSha256: SHA },
      cmd('v2.auth.cmd.record-risk-acceptance', operatorActor(opId, 1)));
    expect(!r.ok && r.error.code).toBe('AUTH_RISK_STATEMENT_MISMATCH');
    expect(f.store.t.risks).toHaveLength(0);
    expect(f.control.value).toBeNull();
  });

  it('a lost KV write is healed by the next control-publish run; nothing accepted → the key stays absent', async () => {
    const { f, opId, record, publishControl } = await setup();
    expect(await publishControl.execute()).toBe('NOTHING_ACCEPTED');
    f.control.failNext = true;
    await record.execute({ item: 'META_TERMS_PHONE_CHANNELS', statementVersion: '2026-10-02', statementSha256: SHA }, cmd('v2.auth.cmd.record-risk-acceptance', operatorActor(opId, 1)));
    expect(f.control.value).toBeNull();
    expect(publishControl.status().inSync).toBe(false);
    expect(await publishControl.execute()).toBe('WRITTEN');
    expect(await publishControl.execute()).toBe('IN_SYNC');
    expect(f.control.puts).toBe(1);
  });
});

describe('GetMeUseCase and ListRevokedSessionsUseCase', () => {
  it('me: operator, session and the newest acceptance; another operator\'s session is COMMON_FORBIDDEN', async () => {
    const { f, opId, tokens, record } = await setup();
    await record.execute({ item: 'META_TERMS_PHONE_CHANNELS', statementVersion: '2026-10-02', statementSha256: SHA }, cmd('v2.auth.cmd.record-risk-acceptance', operatorActor(opId, 1)));
    const me = await new GetMeUseCase(f.core).execute({ sessionId: tokens.session.sessionId }, query(operatorActor(opId)));
    expect(me.ok && me.value).toMatchObject({ operator: { id: opId, email: 'operator@example.com', twoFactorEnabled: true },
      session: { sessionId: tokens.session.sessionId }, metaRiskAccepted: true });
    expect(me.ok && me.value.riskAcceptances).toHaveLength(1);
    expect(await new GetMeUseCase(f.core).execute({ sessionId: tokens.session.sessionId }, query(operatorActor('01900000-0000-7000-8000-0000000000aa'))))
      .toMatchObject({ ok: false, error: { code: 'COMMON_FORBIDDEN' } });
  });

  it('revoked-sessions lists revocations since `since`, oldest first, with the reason', async () => {
    const { f, opId, tokens } = await setup();
    const since = f.clock.wallNowIso();
    await new LogoutUseCase(f.core).execute({ refreshToken: tokens.refreshToken, sessionId: null }, cmd('v2.auth.cmd.logout', { kind: 'system', id: 'gateway:anonymous' }));
    const r = await new ListRevokedSessionsUseCase(f.core).execute({ since });
    expect(r).toEqual({ ok: true, value: { sessions: [{ sessionId: tokens.session.sessionId, operatorId: opId, revokedAt: f.clock.wallNowIso(), reason: 'LOGOUT' }],
      truncated: false, asOf: f.clock.wallNowIso() } });
    const later = await new ListRevokedSessionsUseCase(f.core).execute({ since: new Date(f.clock.wallNow().getTime() + 1).toISOString() });
    expect(later.ok && later.value.sessions).toEqual([]);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/application/use-cases/risk-and-me`   Expected: FAIL with `Cannot find module './get-me.use-case'`.

- [ ] **Step 3: Implement**

`v2/services/auth/src/application/use-cases/publish-control.use-case.ts`:

```ts
import type { MetaRiskAcceptedValue } from '@jeeta/contracts';
import type { AuthCore } from '../auth-core';

export type PublishControlDeps = Pick<AuthCore, 'tenantId' | 'clock' | 'risks' | 'control'>;
export type ControlOutcome = 'NOTHING_ACCEPTED' | 'IN_SYNC' | 'WRITTEN' | 'FAILED';
export interface ControlStatus {
  /** A risk_acceptances row exists, so v2-control.metaRiskAccepted must be present (null before the first run). */
  accepted: boolean | null;
  /** The last run saw or wrote the right value. */
  inSync: boolean | null;
  /** Monotonic time of the last run that ended IN_SYNC, WRITTEN or NOTHING_ACCEPTED. */
  lastOkAtMs: number | null;
}

const same = (a: MetaRiskAcceptedValue | null, b: MetaRiskAcceptedValue): boolean =>
  a !== null && a.acceptanceId === b.acceptanceId && a.operatorId === b.operatorId && a.item === b.item &&
  a.statementVersion === b.statementVersion && a.acceptedAt === b.acceptedAt;

/** Spec §7.1 / §10.3, D101: auth is the only writer of v2-control.metaRiskAccepted = the newest acceptance row. Run after
 *  record-risk-acceptance commits, at start and every CONTROL_REASSERT_MS (ticker auth.control-publish), so a lost KV
 *  write heals. Without a row the key is left absent (the phone keeps its channels closed). */
export class PublishControlUseCase {
  private state: ControlStatus = { accepted: null, inSync: null, lastOkAtMs: null };
  constructor(private readonly d: PublishControlDeps) {}

  status(): ControlStatus {
    return { ...this.state };
  }

  async execute(): Promise<ControlOutcome> {
    const newest = (await this.d.risks.newestPerItem(this.d.tenantId)).find((r) => r.item === 'META_TERMS_PHONE_CHANNELS');
    if (!newest) {
      this.state = { accepted: false, inSync: true, lastOkAtMs: this.d.clock.monotonicMs() };
      return 'NOTHING_ACCEPTED';
    }
    const value: MetaRiskAcceptedValue = {
      acceptanceId: newest.id, operatorId: newest.operatorId, item: newest.item, statementVersion: newest.statementVersion,
      acceptedAt: newest.acceptedAt.toISOString(),
    };
    const current = await this.d.control.currentMetaRiskAccepted().catch(() => null);
    if (same(current, value)) {
      this.state = { accepted: true, inSync: true, lastOkAtMs: this.d.clock.monotonicMs() };
      return 'IN_SYNC';
    }
    const put = await this.d.control.publishMetaRiskAccepted(value);
    this.state = put.ok
      ? { accepted: true, inSync: true, lastOkAtMs: this.d.clock.monotonicMs() }
      : { accepted: true, inSync: false, lastOkAtMs: this.state.lastOkAtMs };
    return put.ok ? 'WRITTEN' : 'FAILED';
  }
}
```

`v2/services/auth/src/application/use-cases/record-risk-acceptance.use-case.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import { RISK_STATEMENT_VERSIONS, type AppError, type RpcRequest, type RpcResponse } from '@jeeta/contracts';
import { authError } from '../../domain/auth-error';
import type { AuthCore } from '../auth-core';
import { AuthRecords } from '../emit';
import { runRecorded, PLAIN } from '../recorded';
import type { UseCaseContext } from '../use-case-context';
import { riskView } from '../views';
import type { PublishControlUseCase } from './publish-control.use-case';

type Input = RpcRequest<'v2.auth.cmd.record-risk-acceptance'>;
type Output = RpcResponse<'v2.auth.cmd.record-risk-acceptance'>;
export type RecordRiskAcceptanceDeps = Pick<AuthCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'risks' | 'sealer'>
  & { publishControl: Pick<PublishControlUseCase, 'execute'> };

/** Spec §7.1 / §10.3 "Meta riski kabul kaydı" (D118): who, when, which item, which statement text — appended, step-up
 *  flagged, in one transaction with its audit row and risk-accepted; after the commit the v2-control key is written. */
export class RecordRiskAcceptanceUseCase {
  constructor(private readonly d: RecordRiskAcceptanceDeps) {}

  async execute(input: Input, ctx: UseCaseContext): Promise<Result<Output, AppError>> {
    const result = await runRecorded(this.d, ctx, PLAIN, async (tx) => {
      if (ctx.actor.kind !== 'operator') return err(authError('COMMON_FORBIDDEN', 'this request needs the operator actor'));
      if (input.statementVersion !== RISK_STATEMENT_VERSIONS[input.item]) {
        return err(authError('AUTH_RISK_STATEMENT_MISMATCH', 'the statement version is not the current one',
          { expected: RISK_STATEMENT_VERSIONS[input.item] }));
      }
      const now = this.d.clock.wallNow();
      const record = {
        id: this.d.ids.next(), tenantId: this.d.tenantId, operatorId: ctx.actor.id, item: input.item,
        statementVersion: input.statementVersion, statementSha256: input.statementSha256, acceptedAt: now,
        stepUpAt: new Date(ctx.actor.stepUpAt * 1000),
      };
      await this.d.risks.insert(tx, { ...record, correlationId: ctx.correlationId });
      const records = new AuthRecords(this.d);
      await this.d.events.emit(tx, [records.event('auth.risk-accepted', { acceptanceId: record.id, operatorId: record.operatorId,
        item: record.item, statementVersion: record.statementVersion, acceptedAt: now.toISOString() }, ctx)]);
      await this.d.audit.append(tx, records.audit(ctx, 'RISK_ACCEPTED', 'risk_acceptance', record.id,
        { item: record.item, statementVersion: record.statementVersion, stepUpAt: ctx.actor.stepUpAt }));
      return ok(riskView(record));
    });
    if (result.ok) await this.d.publishControl.execute().catch(() => 'FAILED' as const);
    return result;
  }
}
```

`v2/services/auth/src/application/use-cases/get-me.use-case.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { authError } from '../../domain/auth-error';
import type { AuthCore } from '../auth-core';
import type { UseCaseContext } from '../use-case-context';
import { operatorView, riskView, sessionView } from '../views';
import { ownLiveSession } from './session-guard';

type Input = RpcRequest<'v2.auth.q.me'>;
type Output = RpcResponse<'v2.auth.q.me'>;
export type GetMeDeps = Pick<AuthCore, 'tenantId' | 'clock' | 'operators' | 'sessions' | 'risks'>;

/** `v2.auth.q.me`: the operator, the calling session and the newest risk acceptance per item (contracts §6.1(c)). */
export class GetMeUseCase {
  constructor(private readonly d: GetMeDeps) {}

  async execute(input: Input, ctx: UseCaseContext): Promise<Result<Output, AppError>> {
    const live = await ownLiveSession(this.d, ctx, input.sessionId);
    if (!live.ok) return live;
    const operator = await this.d.operators.findById(this.d.tenantId, live.value.operatorId);
    if (!operator) return err(authError('AUTH_SESSION_REVOKED', 'the session is not active'));
    const risks = await this.d.risks.newestPerItem(this.d.tenantId);
    return ok({
      operator: operatorView(operator),
      session: sessionView(live.value),
      riskAcceptances: risks.map(riskView),
      metaRiskAccepted: risks.some((r) => r.item === 'META_TERMS_PHONE_CHANNELS'),
    });
  }
}
```

`v2/services/auth/src/application/use-cases/list-revoked-sessions.use-case.ts`:

```ts
import { ok, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import type { AuthCore } from '../auth-core';

type Input = RpcRequest<'v2.auth.q.revoked-sessions'>;
type Output = RpcResponse<'v2.auth.q.revoked-sessions'>;
export type ListRevokedSessionsDeps = Pick<AuthCore, 'tenantId' | 'clock' | 'sessions'>;
export const REVOKED_PAGE = 1000;

/** `v2.auth.q.revoked-sessions` (spec §7.7): the gateway fills its revocation set at start with `since = now − 75 min`;
 *  oldest first, at most 1000, `truncated` tells it to ask again from the last revokedAt. */
export class ListRevokedSessionsUseCase {
  constructor(private readonly d: ListRevokedSessionsDeps) {}

  async execute(input: Input): Promise<Result<Output, AppError>> {
    const rows = await this.d.sessions.listRevokedSince(this.d.tenantId, new Date(input.since), REVOKED_PAGE + 1);
    return ok({
      sessions: rows.slice(0, REVOKED_PAGE).map((r) => ({ sessionId: r.id, operatorId: r.operatorId, revokedAt: r.revokedAt.toISOString(), reason: r.reason })),
      truncated: rows.length > REVOKED_PAGE,
      asOf: this.d.clock.wallNowIso(),
    });
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/application/use-cases/risk-and-me`   Expected: PASS, 5 tests.

- [ ] **Step 5: Commit**

```bash
git add services/auth/src/application/use-cases
git commit -m "feat(v2-auth): Meta risk acceptance mirrored to v2-control, me and revoked-sessions queries"
```

---

### Task 16: Signing-key rotation, JWKS publication, the self-test and the KV adapters

Spec §7.1 "Açık anahtarlar NATS KV kovasında (`v2-auth-jwks`) yayınlanır … Anahtar döndürme: yeni anahtar yayınlanır, eski anahtar jeton ömrü + 1 saat kovada kalır", "Kalp atışı alanları" (`keysLoaded`, `activeKid`, `signVerifySelfTestAgeMs`); contracts §6.1(b) "Signing keys and JWKS" (the four steps, the `auth:key-rotation` lock), §5.5 (`v2-auth-jwks/jwks`, auth writes and never reads, D102), D16, D115, D238, C12 (the promotion waits for a successful put).

**Files:**
- Create: `v2/services/auth/src/application/use-cases/publish-jwks.use-case.ts`, `rotate-signing-keys.use-case.ts`, `run-self-test.use-case.ts`
- Create: `v2/services/auth/src/adapters/outbound/bus/kv-jwks-publisher.adapter.ts`, `kv-control-publisher.adapter.ts`
- Test: `v2/services/auth/src/application/use-cases/signing-keys.use-case.spec.ts`, `v2/services/auth/src/adapters/outbound/bus/kv-publishers.spec.ts`

**Interfaces:**
- Consumes: `planKeyRotation` (Task 1); `JwkEd25519Schema`, `JwksDocumentSchema`, `MetaRiskAcceptedValueSchema`, `JWKS_KV_KEY` from `@jeeta/contracts`; `MessageBus.kvPut(bucket, key, value): Promise<{ revision: number }>` and `MessageBus.kvGet(bucket, key): Promise<KvEntry | null>`, `type KvEntry` from `@jeeta/bus` (plan 01b, contracts §3.3); Tasks 5, 9.
- Produces:
  - `class PublishJwksUseCase { execute(): Promise<'PUT' | 'UNCHANGED' | 'NO_ACTIVE_KEY' | 'FAILED'>; status(): JwksStatus; publishedForMs(kid: string): number | null }`, `interface JwksStatus { inSync: boolean; lastPutAtMs: number | null; outOfSyncSinceMs: number | null }`, `JWKS_REPUT_EVERY_MS = 3_600_000`
  - `class RotateSigningKeysUseCase { constructor(d: RotateSigningKeysDeps /* + publishJwks: Pick<PublishJwksUseCase, 'execute' | 'publishedForMs'> */); execute(ctx: UseCaseContext): Promise<{ ran: boolean; steps: KeyRotationStep['kind'][] }> }` — `promote` runs only when `publishedForMs(nextKid) ≥ AUTH_KEY_PUBLISH_LEAD_SEC × 1000` (C12)
  - `class RunSelfTestUseCase { execute(): Promise<void>; status(): SelfTestStatus }`, `interface SelfTestStatus { lastOkAtMs: number | null; lastFailed: boolean; lastErrorCode: string | null; lastDurationMs: number | null }`
  - `class KvJwksPublisher implements JwksPublisher { constructor(bus: Pick<MessageBus, 'kvPut'>) }`, `class KvControlPublisher implements ControlPublisher { constructor(bus: Pick<MessageBus, 'kvPut' | 'kvGet'>) }`

- [ ] **Step 1: Write the failing tests**

`v2/services/auth/src/application/use-cases/signing-keys.use-case.spec.ts`:

```ts
import { makeFixture, query, TENANT } from '../../../test/support/auth-fixture';
import { PublishJwksUseCase } from './publish-jwks.use-case';
import { RotateSigningKeysUseCase } from './rotate-signing-keys.use-case';
import { RunSelfTestUseCase } from './run-self-test.use-case';

const SYSTEM = query({ kind: 'system', id: 'auth:key-rotation' });
const setup = () => {
  const f = makeFixture({ keyRotationDays: 30, keyPublishLeadSec: 300, accessTtlSec: 600 });
  const publishJwks = new PublishJwksUseCase(f.core);
  return { f, publishJwks, rotate: new RotateSigningKeysUseCase({ ...f.core, publishJwks }) };
};
const statuses = (f: ReturnType<typeof makeFixture>) => f.store.t.signingKeys.map((k) => k.status);

describe('RotateSigningKeysUseCase + PublishJwksUseCase (spec §7.1, D16, D115, D238)', () => {
  it('first start: one ACTIVE key, sealed to its row, published and loaded into the signer', async () => {
    const { f, rotate } = setup();
    expect((await rotate.execute(SYSTEM)).steps).toEqual(['bootstrap']);
    const key = f.store.t.signingKeys[0]!;
    expect(key.status).toBe('ACTIVE');
    expect(key.privateKeySealed).toBe(`sealed[${TENANT}|auth|signing_keys|privateKeySealed|${key.kid}]pem-${key.kid}`);
    expect(f.jwks.docs).toHaveLength(1);
    expect(f.jwks.docs[0]).toEqual({ keys: [key.publicJwk], activeKid: key.kid, publishedAt: f.clock.wallNowIso() });
    expect(f.signer.loadedKeys()).toEqual({ kids: [key.kid], activeKid: key.kid });
  });

  it('after 30 days a NEXT key is published 300 s before it signs; then ACTIVE → RETIRING, NEXT → ACTIVE; RETIRING is retired after ttl + 1 h', async () => {
    const { f, rotate } = setup();
    await rotate.execute(SYSTEM);
    await f.clock.advance(30 * 86_400_000);
    expect((await rotate.execute(SYSTEM)).steps).toEqual(['prepare']);
    expect(statuses(f)).toEqual(['ACTIVE', 'NEXT']);
    expect(f.jwks.docs.at(-1)?.keys).toHaveLength(2);                          // the verifiers learn NEXT before it signs
    expect(f.jwks.docs.at(-1)?.activeKid).toBe(f.store.t.signingKeys[0]?.kid);
    await f.clock.advance(299_000);
    expect((await rotate.execute(SYSTEM)).steps).toEqual([]);
    await f.clock.advance(1_000);
    expect((await rotate.execute(SYSTEM)).steps).toEqual(['promote']);
    expect(statuses(f)).toEqual(['RETIRING', 'ACTIVE']);
    expect(f.signer.loadedKeys().activeKid).toBe(f.store.t.signingKeys[1]?.kid);
    expect(f.store.auditActions()).toContain('KEY_ROTATED');
    await f.clock.advance((600 + 3600) * 1000 + 1);
    expect((await rotate.execute(SYSTEM)).steps).toEqual(['retire']);
    expect(statuses(f)).toEqual(['RETIRED', 'ACTIVE']);
    expect(f.jwks.docs.at(-1)?.keys.map((k) => k.kid)).toEqual([f.store.t.signingKeys[1]?.kid]);
  });

  it('a NEXT key whose JWKS put failed is not promoted until a document holding it has been out for the lead time (D115, C12)', async () => {
    const { f, rotate } = setup();
    await rotate.execute(SYSTEM);
    await f.clock.advance(30 * 86_400_000);
    f.jwks.failNext = true;
    expect((await rotate.execute(SYSTEM)).steps).toEqual(['prepare']);         // NEXT inserted; its JWKS put failed
    expect(f.jwks.docs.at(-1)?.keys).toHaveLength(1);
    await f.clock.advance(300_000);
    expect((await rotate.execute(SYSTEM)).steps).toEqual([]);                  // old enough by createdAt, never published: no promote
    expect(f.jwks.docs.at(-1)?.keys).toHaveLength(2);                          // this run put the document holding NEXT
    await f.clock.advance(299_000);
    expect((await rotate.execute(SYSTEM)).steps).toEqual([]);
    expect(statuses(f)).toEqual(['ACTIVE', 'NEXT']);
    await f.clock.advance(1_000);
    expect((await rotate.execute(SYSTEM)).steps).toEqual(['promote']);
    expect(statuses(f)).toEqual(['RETIRING', 'ACTIVE']);
  });

  it('a failed JWKS put is retried on the next run; an unchanged set is put again once an hour', async () => {
    const { f, rotate, publishJwks } = setup();
    f.jwks.failNext = true;
    await rotate.execute(SYSTEM);
    expect(f.jwks.docs).toHaveLength(0);
    expect(publishJwks.status().inSync).toBe(false);
    expect(await publishJwks.execute()).toBe('PUT');
    expect(publishJwks.status().inSync).toBe(true);
    expect(await publishJwks.execute()).toBe('UNCHANGED');
    await f.clock.advance(3_600_000);
    expect(await publishJwks.execute()).toBe('PUT');
  });
});

describe('RunSelfTestUseCase', () => {
  it('records the age of the last successful sign + verify and a failure code', async () => {
    const { f, rotate } = setup();
    const st = new RunSelfTestUseCase(f.core);
    await st.execute();
    expect(st.status()).toMatchObject({ lastOkAtMs: null, lastFailed: true, lastErrorCode: 'AUTH_KEYS_UNAVAILABLE' });
    await rotate.execute(SYSTEM);
    await st.execute();
    expect(st.status()).toMatchObject({ lastOkAtMs: f.clock.monotonicMs(), lastFailed: false, lastErrorCode: null });
  });
});
```

`v2/services/auth/src/adapters/outbound/bus/kv-publishers.spec.ts`:

```ts
import type { KvEntry } from '@jeeta/bus';
import { KvControlPublisher } from './kv-control-publisher.adapter';
import { KvJwksPublisher } from './kv-jwks-publisher.adapter';

class StubKv {
  readonly entries = new Map<string, KvEntry>();
  down = false;
  kvPut(bucket: string, key: string, value: string): Promise<{ revision: number }> {
    if (this.down) return Promise.reject(new Error('disconnected'));
    const revision = (this.entries.get(`${bucket}/${key}`)?.revision ?? 0) + 1;
    this.entries.set(`${bucket}/${key}`, { key, value, revision, createdAt: '2026-10-02T12:00:00.000Z' });
    return Promise.resolve({ revision });
  }
  kvGet(bucket: string, key: string): Promise<KvEntry | null> {
    return this.down ? Promise.reject(new Error('disconnected')) : Promise.resolve(this.entries.get(`${bucket}/${key}`) ?? null);
  }
}
const jwk = { kty: 'OKP' as const, crv: 'Ed25519' as const, x: 'A'.repeat(43), kid: 'k-20261002-aaaaaa', alg: 'EdDSA' as const, use: 'sig' as const };
const risk = { acceptanceId: '01900000-0000-7000-8000-0000000000a1', operatorId: '01900000-0000-7000-8000-0000000000a2',
  item: 'META_TERMS_PHONE_CHANNELS' as const, statementVersion: '2026-10-02', acceptedAt: '2026-10-02T12:00:00.000Z' };

describe('KV adapters (contracts §5.5, D16, D102)', () => {
  it('the JWKS goes to v2-auth-jwks/jwks as the validated JSON document; a down bus is BUS_UNAVAILABLE', async () => {
    const kv = new StubKv();
    const doc = { keys: [jwk], activeKid: jwk.kid, publishedAt: '2026-10-02T12:00:00.000Z' };
    expect(await new KvJwksPublisher(kv).publish(doc)).toEqual({ ok: true, value: { revision: 1 } });
    expect(JSON.parse(kv.entries.get('v2-auth-jwks/jwks')?.value ?? '')).toEqual(doc);
    kv.down = true;
    expect(await new KvJwksPublisher(kv).publish(doc)).toMatchObject({ ok: false, error: { code: 'BUS_UNAVAILABLE' } });
  });

  it('metaRiskAccepted is written to v2-control and read back; an invalid stored value reads as absent', async () => {
    const kv = new StubKv();
    const p = new KvControlPublisher(kv);
    expect(await p.currentMetaRiskAccepted()).toBeNull();
    expect((await p.publishMetaRiskAccepted(risk)).ok).toBe(true);
    expect(await p.currentMetaRiskAccepted()).toEqual(risk);
    kv.entries.set('v2-control/metaRiskAccepted', { key: 'metaRiskAccepted', value: '{"not":"valid"}', revision: 9, createdAt: '2026-10-02T12:00:00.000Z' });
    expect(await p.currentMetaRiskAccepted()).toBeNull();
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/application/use-cases/signing-keys src/adapters/outbound/bus`   Expected: FAIL with `Cannot find module './publish-jwks.use-case'` and `Cannot find module './kv-control-publisher.adapter'`.

- [ ] **Step 3: Implement**

`v2/services/auth/src/application/use-cases/publish-jwks.use-case.ts`:

```ts
import { JwkEd25519Schema, type JwksDocument } from '@jeeta/contracts';
import type { AuthCore } from '../auth-core';

export type PublishJwksDeps = Pick<AuthCore, 'tenantId' | 'clock' | 'signingKeys' | 'signer' | 'jwks'>;
export interface JwksStatus {
  /** The table's published kid set equals the last document put successfully. */
  inSync: boolean;
  /** Monotonic time of the last successful put (null before the first). */
  lastPutAtMs: number | null;
  /** Monotonic time since which a due put has not succeeded (null while in sync). */
  outOfSyncSinceMs: number | null;
}
export const JWKS_REPUT_EVERY_MS = 3_600_000;

/** Spec §7.1 "Açık anahtarlar", D16, D238: writes KV v2-auth-jwks/jwks with every NEXT, ACTIVE and RETIRING public key
 *  and reloads the signer from the table. Auth never reads the bucket: it re-puts whenever the table's kid set differs
 *  from the last document it put successfully (so a failed put is retried), and once an hour unconditionally. */
export class PublishJwksUseCase {
  private lastPutKids: string | null = null;
  private lastPutAtMs: number | null = null;
  private tableKids: string | null = null;
  private outOfSyncSinceMs: number | null = null;
  /** Monotonic time of the first successful put whose document held each kid. In memory only: after a restart a NEXT
   *  key waits one more lead time before it may sign, which is the safe direction (D115). */
  private readonly publishedSince = new Map<string, number>();
  constructor(private readonly d: PublishJwksDeps) {}

  /** How long a document holding `kid` has been out in v2-auth-jwks (since its first successful put in this process);
   *  null while no successful put held it. RotateSigningKeysUseCase promotes a NEXT key only after the lead time. */
  publishedForMs(kid: string): number | null {
    const since = this.publishedSince.get(kid);
    return since === undefined ? null : this.d.clock.monotonicMs() - since;
  }

  status(): JwksStatus {
    return { inSync: this.tableKids !== null && this.tableKids === this.lastPutKids, lastPutAtMs: this.lastPutAtMs, outOfSyncSinceMs: this.outOfSyncSinceMs };
  }

  async execute(): Promise<'PUT' | 'UNCHANGED' | 'NO_ACTIVE_KEY' | 'FAILED'> {
    const keys = await this.d.signingKeys.listPublished(this.d.tenantId);
    await this.d.signer.reload(keys);
    const kids = keys.map((k) => k.kid).sort().join(',');
    this.tableKids = kids;
    const nowMs = this.d.clock.monotonicMs();
    const due = kids !== this.lastPutKids || this.lastPutAtMs === null || nowMs - this.lastPutAtMs >= JWKS_REPUT_EVERY_MS;
    if (!due) return 'UNCHANGED';
    const active = keys.find((k) => k.status === 'ACTIVE');
    if (!active) {
      this.outOfSyncSinceMs ??= nowMs;
      return 'NO_ACTIVE_KEY';
    }
    const doc: JwksDocument = {
      keys: keys.map((k) => JwkEd25519Schema.parse(k.publicJwk)),
      activeKid: active.kid,
      publishedAt: this.d.clock.wallNowIso(),
    };
    const put = await this.d.jwks.publish(doc);
    if (!put.ok) {
      this.outOfSyncSinceMs ??= nowMs;
      return 'FAILED';
    }
    this.lastPutKids = kids;
    this.lastPutAtMs = nowMs;
    for (const k of keys) if (!this.publishedSince.has(k.kid)) this.publishedSince.set(k.kid, nowMs);
    for (const kid of [...this.publishedSince.keys()]) if (!keys.some((k) => k.kid === kid)) this.publishedSince.delete(kid);
    this.outOfSyncSinceMs = null;
    return 'PUT';
  }
}
```

`v2/services/auth/src/application/use-cases/rotate-signing-keys.use-case.ts`:

```ts
import { planKeyRotation, type KeyRotationStep } from '../../domain/key-rotation';
import type { AuthCore } from '../auth-core';
import { AuthRecords } from '../emit';
import type { UseCaseContext } from '../use-case-context';
import type { PublishJwksUseCase } from './publish-jwks.use-case';

export type RotateSigningKeysDeps = Pick<AuthCore, 'tenantId' | 'policy' | 'clock' | 'ids' | 'uow' | 'audit' | 'lock' | 'signingKeys' | 'signer' | 'sealer'>
  & { publishJwks: Pick<PublishJwksUseCase, 'execute' | 'publishedForMs'> };

/** The ticker auth.key-rotation (every 60 s, under ExclusiveLock 'auth:key-rotation', contracts §6.1(b)): applies the
 *  planned steps — bootstrap, prepare, promote, retire — each in its own transaction, then publishes the JWKS (which
 *  also reloads the signer). A NEXT key is published AUTH_KEY_PUBLISH_LEAD_SEC before it signs (D115): the promotion
 *  waits until a JWKS document holding the NEXT key has been put successfully at least that long ago, so a failed or
 *  lost put (NATS down, a restart) delays the rotation instead of signing with a key no verifier has (C12). */
export class RotateSigningKeysUseCase {
  constructor(private readonly d: RotateSigningKeysDeps) {}

  async execute(ctx: UseCaseContext): Promise<{ ran: boolean; steps: KeyRotationStep['kind'][] }> {
    const steps: KeyRotationStep['kind'][] = [];
    const outcome = await this.d.lock.runExclusive('auth:key-rotation', async () => {
      const now = this.d.clock.wallNow();
      const keys = await this.d.signingKeys.listPublished(this.d.tenantId);
      const plan = planKeyRotation(keys, now, {
        rotationDays: this.d.policy.keyRotationDays, publishLeadSec: this.d.policy.keyPublishLeadSec, accessTtlSec: this.d.policy.accessTtlSec,
      });
      const records = new AuthRecords(this.d);
      for (const step of plan) {
        if (step.kind === 'bootstrap' || step.kind === 'prepare') {
          const pair = await this.d.signer.generateKeyPair();
          const privateKeySealed = this.d.sealer.seal(pair.privatePkcs8Pem,
            { tenantId: this.d.tenantId, table: 'signing_keys', column: 'privateKeySealed', rowId: pair.kid });
          await this.d.uow.run((tx) => this.d.signingKeys.insert(tx, { kid: pair.kid, tenantId: this.d.tenantId, publicJwk: pair.publicJwk,
            privateKeySealed, status: step.kind === 'bootstrap' ? 'ACTIVE' : 'NEXT', at: now }));
        } else if (step.kind === 'promote') {
          const nextKid = keys.find((k) => k.status === 'NEXT')?.kid ?? null;
          const shownMs = nextKid === null ? null : this.d.publishJwks.publishedForMs(nextKid);
          if (shownMs === null || shownMs < this.d.policy.keyPublishLeadSec * 1000) continue;   // not yet published long enough
          const previousKid = keys.find((k) => k.status === 'ACTIVE')?.kid ?? null;
          await this.d.uow.run(async (tx) => {
            if (await this.d.signingKeys.promoteNext(tx, this.d.tenantId, now)) {
              await this.d.audit.append(tx, records.audit(ctx, 'KEY_ROTATED', 'signing_key', nextKid, { previousKid }));
            }
          });
        } else {
          await this.d.uow.run((tx) => this.d.signingKeys.retireOlderThan(tx, this.d.tenantId, step.retiringBefore, now));
        }
        steps.push(step.kind);
      }
      await this.d.publishJwks.execute();
    });
    return { ran: outcome === 'ran', steps };
  }
}
```

`v2/services/auth/src/application/use-cases/run-self-test.use-case.ts`:

```ts
import type { AuthCore } from '../auth-core';

export interface SelfTestStatus {
  /** Monotonic time of the last successful sign + verify (null before the first). */
  lastOkAtMs: number | null;
  lastFailed: boolean;
  lastErrorCode: string | null;
  lastDurationMs: number | null;
}

/** The ticker auth.self-test (AUTH_SELF_TEST_INTERVAL_MS): signs and verifies a throwaway token with the ACTIVE key;
 *  its age is the heartbeat's signVerifySelfTestAgeMs (spec §7.1 "Kalp atışı alanları"). */
export class RunSelfTestUseCase {
  private state: SelfTestStatus = { lastOkAtMs: null, lastFailed: false, lastErrorCode: null, lastDurationMs: null };
  constructor(private readonly d: Pick<AuthCore, 'signer' | 'clock'>) {}

  status(): SelfTestStatus {
    return { ...this.state };
  }

  async execute(): Promise<void> {
    const r = await this.d.signer.selfTest();
    this.state = r.ok
      ? { lastOkAtMs: this.d.clock.monotonicMs(), lastFailed: false, lastErrorCode: null, lastDurationMs: r.value.durationMs }
      : { ...this.state, lastFailed: true, lastErrorCode: r.error.code };
  }
}
```

`v2/services/auth/src/adapters/outbound/bus/kv-jwks-publisher.adapter.ts`:

```ts
import { ok, err, type Result } from '@jeeta/kernel';
import { JWKS_KV_KEY, JwksDocumentSchema, type AppError, type JwksDocument } from '@jeeta/contracts';
import type { MessageBus } from '@jeeta/bus';
import { authError } from '../../../domain/auth-error';
import type { JwksPublisher } from '../../../application/ports/jwks-publisher.port';

/** KV v2-auth-jwks / key "jwks" (contracts §5.5, D16). Auth may only put this key (its NATS grant is
 *  $KV.v2-auth-jwks.jwks); it never reads the bucket (only the gateway does, D102). */
export class KvJwksPublisher implements JwksPublisher {
  constructor(private readonly bus: Pick<MessageBus, 'kvPut'>) {}

  async publish(doc: JwksDocument): Promise<Result<{ revision: number }, AppError>> {
    try {
      const value = JSON.stringify(JwksDocumentSchema.parse(doc));
      return ok(await this.bus.kvPut('v2-auth-jwks', JWKS_KV_KEY, value));
    } catch (e) {
      return err(authError('BUS_UNAVAILABLE', 'the JWKS could not be written to v2-auth-jwks', { cause: e instanceof Error ? e.name : 'unknown' }));
    }
  }
}
```

`v2/services/auth/src/adapters/outbound/bus/kv-control-publisher.adapter.ts`:

```ts
import { ok, err, type Result } from '@jeeta/kernel';
import { MetaRiskAcceptedValueSchema, type AppError, type MetaRiskAcceptedValue } from '@jeeta/contracts';
import type { MessageBus } from '@jeeta/bus';
import { authError } from '../../../domain/auth-error';
import type { ControlPublisher } from '../../../application/ports/control-publisher.port';

const KEY = 'metaRiskAccepted';

/** KV v2-control / key "metaRiskAccepted" (contracts §5.5): auth is its only writer and may read v2-control by direct
 *  get. An invalid stored value reads as absent (the phone treats absent as "not accepted", fail closed). */
export class KvControlPublisher implements ControlPublisher {
  constructor(private readonly bus: Pick<MessageBus, 'kvPut' | 'kvGet'>) {}

  async publishMetaRiskAccepted(value: MetaRiskAcceptedValue): Promise<Result<{ revision: number }, AppError>> {
    try {
      return ok(await this.bus.kvPut('v2-control', KEY, JSON.stringify(MetaRiskAcceptedValueSchema.parse(value))));
    } catch (e) {
      return err(authError('BUS_UNAVAILABLE', 'v2-control.metaRiskAccepted could not be written', { cause: e instanceof Error ? e.name : 'unknown' }));
    }
  }

  async currentMetaRiskAccepted(): Promise<MetaRiskAcceptedValue | null> {
    const entry = await this.bus.kvGet('v2-control', KEY);
    if (!entry) return null;
    try {
      const parsed = MetaRiskAcceptedValueSchema.safeParse(JSON.parse(entry.value));
      return parsed.success ? parsed.data : null;
    } catch {
      return null;
    }
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/application/use-cases/signing-keys src/adapters/outbound/bus`   Expected: PASS, 5 + 2 tests. Negative control (once, then revert): replace the `if (shownMs === null || …) continue;` line of `rotate-signing-keys.use-case.ts` with `void shownMs;` — the test "a NEXT key whose JWKS put failed is not promoted …" FAILS (the key is promoted 300 s after its creation although no verifier ever saw it); `git checkout services/auth/src/application/use-cases/rotate-signing-keys.use-case.ts` and it passes again.

- [ ] **Step 5: Commit**

```bash
git add services/auth/src/application/use-cases services/auth/src/adapters/outbound/bus
git commit -m "feat(v2-auth): signing-key rotation, JWKS publication with re-put, self-test, KV writers"
```

---

### Task 17: Retention, sealed-reply expiry and the reversible first-operator seed

Spec §7.1 "İlk operatör, ortam değişkenleriyle çalışan, tekrar çalıştırılabilir tohumla kurulur (v1 `backend/prisma/seed-platform-operator.ts` kopyası); tohumun geri alma yarısı da yazılır. Tohum hatası açılışı durdurur", "Kurtarma: yedek kodlar + makinede `seed` komutuyla sıfırlama (yazılı prosedür)", "Jeton taşıyan yanıtlar … en çok 10 saniye"; §10.1 (audit 3 years), §11.2 ("Betikle çalışan tohum … için eşli bir geri alma komutu vardır"), §11.3 (`processed_commands` 30 days; "saklama işleri gözetim altındaki işlerdir"), §12.8 ("operatör 2FA kurtarma"); contracts §6.1(a) seed table, D116, D239, C8, C11 (`down` revokes the operator's sessions before the delete). v1 base (opened): `backend/prisma/seed-platform-operator.ts:30-76` — kept: both env keys unset = no-op exit 0, exactly one set or a password under 12 characters = error exit 1 (`:39-52`), the password is hashed with bcrypt; changed: the upsert that always rehashes and bumps `tokenVersion` (`:60-72`) becomes create / no-op when the password matches / rotate + revoke every session; the e-mail is lower-cased and never printed (v1 logs it, `:74`); a `down` and a `reset-totp` exist.

**Files:**
- Create: `v2/services/auth/src/application/use-cases/expire-sealed-replies.use-case.ts`, `prune.use-case.ts`, `seed-operator.use-case.ts`
- Create: `v2/services/auth/src/composition/seed-config.ts`, `v2/services/auth/src/composition/seed-operator.ts`
- Create: `v2/deploy/env/auth-migrate.env.example`, `v2/docs/runbooks/operator-2fa-recovery.md`
- Test: `v2/services/auth/src/application/use-cases/maintenance.use-case.spec.ts`, `v2/services/auth/test/contracts/seed.pg.contract.spec.ts`

**Interfaces:**
- Consumes: `RPC`, `BRIEF_REPLY_WINDOW_MS` from `@jeeta/contracts`; `PROCESSED_COMMANDS_RETENTION_MS`, `AUDIT_LOG_RETENTION_MS`, `ProcessedCommands.prune` from `@jeeta/persistence`; `loadConfig(schema, env?)`, `readSecretFile(path)`, `DatabaseEnvSchema` from `@jeeta/platform`; `SystemClock`, `UuidV7Generator` from `@jeeta/kernel`; `PrismaUnitOfWork(prisma, { consumed: PgConsumedEvents, processed: PgProcessedCommands, clock })`, `PgConsumedEvents`, `PgProcessedCommands`, `PgOutboxStore`, `OutboxEventSink(store, { onAppended? })`, `PgAuditLog` from `@jeeta/persistence-pg` (plan 01b); Tasks 4, 6, 8, 9.
- Produces:
  - `STORED_BRIEFLY_SUBJECTS: readonly string[]`, `class ExpireSealedRepliesUseCase { execute(): Promise<{ replies: number; successors: number }> }`
  - `class PruneUseCase { execute(): Promise<PruneCounts>; lastOkMs(): number | null }`, `CHALLENGE_KEEP_AFTER_EXPIRY_MS = 3_600_000`
  - `class SeedOperatorUseCase { up(input: { email: string | null; password: string | null; name: string }, ctx): Promise<Result<'SKIPPED' | 'CREATED' | 'UNCHANGED' | 'PASSWORD_ROTATED', AppError>>; down(input: { email: string | null }, ctx): Promise<'SKIPPED' | 'DELETED' | 'ABSENT'>; resetTotp(input, ctx): Promise<Result<'RESET', AppError>> }` — `down` revokes every open session (`OPERATOR_RESEEDED`, one `session-revoked` each) in the transaction of the delete (C11)
  - `AuthSeedEnvSchema` (contracts §6.1(a), verbatim) in `composition/seed-config.ts`; `runSeedCommand(mode: string, env?: Record<string, string | undefined>, print?: (line: string) => void, opts?: { prismaSchema?: string }): Promise<number>` (0 done / 1 refused / 2 bad usage) and `SEED_USAGE` in `composition/seed-operator.ts`; `node dist/composition/seed-operator.js <up|down|reset-totp>`

- [ ] **Step 1: Write the failing tests**

`v2/services/auth/src/application/use-cases/maintenance.use-case.spec.ts`:

```ts
import { cmd, GATEWAY, makeFixture, query, withActiveKey, withOperator } from '../../../test/support/auth-fixture';
import { loginFully } from '../../../test/support/sessions';
import { ExpireSealedRepliesUseCase, STORED_BRIEFLY_SUBJECTS } from './expire-sealed-replies.use-case';
import { PruneUseCase } from './prune.use-case';
import { RefreshSessionUseCase } from './refresh-session.use-case';
import { SeedOperatorUseCase } from './seed-operator.use-case';

const SEED = query({ kind: 'system', id: 'auth:seed' });

describe('ExpireSealedRepliesUseCase (spec §7.1 "Jeton taşıyan yanıtlar", D239)', () => {
  it('the stored-briefly subjects are exactly complete-2fa, refresh and step-up', () => {
    expect(STORED_BRIEFLY_SUBJECTS).toEqual(['v2.auth.cmd.complete-2fa', 'v2.auth.cmd.refresh', 'v2.auth.cmd.step-up']);
  });

  it('erases token-bearing replies older than 10 s and nulls refresh successors past the tolerance', async () => {
    const f = makeFixture();
    await withOperator(f);
    await withActiveKey(f);
    const tokens = await loginFully(f);                                        // advances 30 s after complete-2fa
    await new RefreshSessionUseCase(f.core).execute({ refreshToken: tokens.refreshToken, userAgent: null }, cmd('v2.auth.cmd.refresh', GATEWAY));
    const uc = new ExpireSealedRepliesUseCase(f.core);
    expect(await uc.execute()).toEqual({ replies: 1, successors: 0 });          // complete-2fa's reply (30 s old); refresh's is fresh
    await f.clock.advance(10_001);
    expect(await uc.execute()).toEqual({ replies: 1, successors: 1 });
    expect(f.store.t.storedCommands.filter((s) => s.subject !== 'v2.auth.cmd.login').map((s) => s.response)).toEqual([{ expired: true }, { expired: true }]);
    expect(f.store.t.storedCommands.find((s) => s.subject === 'v2.auth.cmd.login')?.response).not.toEqual({ expired: true });
    expect(f.store.t.refreshTokens[0]?.successorSealed).toBeNull();
  });

  it('a repeat of an erased reply is COMMON_REPLY_EXPIRED even inside the window, and nothing runs again', async () => {
    const f = makeFixture();
    await withOperator(f);
    await withActiveKey(f);
    const tokens = await loginFully(f);
    const ctx = cmd('v2.auth.cmd.refresh', GATEWAY, 'erased-key');
    const uc = new RefreshSessionUseCase(f.core);
    await uc.execute({ refreshToken: tokens.refreshToken, userAgent: null }, ctx);
    f.store.t.storedCommands.find((s) => s.idempotencyKey === 'erased-key')!.response = { expired: true };
    expect(await uc.execute({ refreshToken: tokens.refreshToken, userAgent: null }, ctx)).toMatchObject({ ok: false, error: { code: 'COMMON_REPLY_EXPIRED' } });
    expect(f.store.t.refreshTokens).toHaveLength(2);
  });
});

describe('PruneUseCase (spec §10.1, §11.3)', () => {
  it('deletes challenges expired > 1 h, refresh tokens past their end, processed_commands > 30 d and audit rows > 3 y', async () => {
    const f = makeFixture();
    await withOperator(f);
    await withActiveKey(f);
    await loginFully(f);
    const uc = new PruneUseCase(f.core);
    expect(await uc.execute()).toMatchObject({ challenges: 0, refreshTokens: 0 });
    await f.clock.advance(31 * 86_400_000);
    expect(await uc.execute()).toMatchObject({ challenges: 1, refreshTokens: 1 });
    expect(uc.lastOkMs()).toBe(f.clock.monotonicMs());
  });
});

describe('SeedOperatorUseCase (spec §7.1, §11.2 reversible seed, D116)', () => {
  const env = (email: string | null, password: string | null) => ({ email, password, name: 'Operator' });

  it('up creates, then is a no-op with the same env; down deletes exactly that operator (with its sessions); down again is a no-op', async () => {
    const f = makeFixture();
    const seed = new SeedOperatorUseCase(f.core);
    expect(await seed.up(env(' Operator@Example.com ', 'a long enough secret'), SEED)).toEqual({ ok: true, value: 'CREATED' });
    expect(f.store.t.operators[0]).toMatchObject({ email: 'operator@example.com', twoFactorEnabled: false, status: 'ACTIVE' });
    expect(await seed.up(env('operator@example.com', 'a long enough secret'), SEED)).toEqual({ ok: true, value: 'UNCHANGED' });
    expect(f.store.t.operators).toHaveLength(1);
    expect(await seed.down({ email: 'operator@example.com' }, SEED)).toBe('DELETED');
    expect(f.store.t.operators).toHaveLength(0);
    expect(await seed.down({ email: 'operator@example.com' }, SEED)).toBe('ABSENT');
    expect(f.store.auditActions()).toEqual(['SEED_APPLIED', 'SEED_REVERTED']);
    expect(f.store.t.audit.every((a) => JSON.stringify(a).indexOf('@') === -1)).toBe(true);   // no address in the audit log
  });

  it('down revokes the operator\'s open sessions first (one session-revoked each, for the gateway), then deletes (C11)', async () => {
    const f = makeFixture();
    await withOperator(f);
    await withActiveKey(f);
    const tokens = await loginFully(f);
    expect(await new SeedOperatorUseCase(f.core).down({ email: 'operator@example.com' }, SEED)).toBe('DELETED');
    expect(f.store.eventsOf('auth.session-revoked').map((e) => e.data)).toEqual([
      expect.objectContaining({ sessionId: tokens.session.sessionId, reason: 'OPERATOR_RESEEDED' })]);
    expect(f.store.t.sessions).toHaveLength(0);
    expect(f.store.t.audit.find((a) => a.action === 'SEED_REVERTED')?.detail).toEqual({ revokedSessions: 1 });
  });

  it('a new password rotates the hash and revokes every session (OPERATOR_RESEEDED), once', async () => {
    const f = makeFixture();
    await withOperator(f);
    await withActiveKey(f);
    await loginFully(f);
    const seed = new SeedOperatorUseCase(f.core);
    expect(await seed.up(env('operator@example.com', 'a different long secret'), SEED)).toEqual({ ok: true, value: 'PASSWORD_ROTATED' });
    expect(f.store.t.sessions[0]).toMatchObject({ state: 'REVOKED', revokedReason: 'OPERATOR_RESEEDED' });
    expect(await seed.up(env('operator@example.com', 'a different long secret'), SEED)).toEqual({ ok: true, value: 'UNCHANGED' });
    expect(f.store.eventsOf('auth.session-revoked')).toHaveLength(1);
  });

  it('both unset → SKIPPED; exactly one set or a short password → COMMON_VALIDATION_FAILED (the migrate step fails)', async () => {
    const seed = new SeedOperatorUseCase(makeFixture().core);
    expect(await seed.up(env(null, null), SEED)).toEqual({ ok: true, value: 'SKIPPED' });
    expect(await seed.up(env('operator@example.com', null), SEED)).toMatchObject({ ok: false, error: { code: 'COMMON_VALIDATION_FAILED' } });
    expect(await seed.up(env(null, 'a long enough secret'), SEED)).toMatchObject({ ok: false, error: { code: 'COMMON_VALIDATION_FAILED' } });
    expect(await seed.up(env('operator@example.com', 'short'), SEED)).toMatchObject({ ok: false, error: { code: 'COMMON_VALIDATION_FAILED' } });
  });

  it('reset-totp turns TOTP off and revokes every session; the next login enrols', async () => {
    const f = makeFixture();
    await withOperator(f);
    await withActiveKey(f);
    await loginFully(f);
    expect(await new SeedOperatorUseCase(f.core).resetTotp({ email: 'operator@example.com' }, SEED)).toEqual({ ok: true, value: 'RESET' });
    expect(f.store.t.operators[0]).toMatchObject({ twoFactorEnabled: false, twoFactorSecret: null });
    expect(f.store.t.sessions[0]?.revokedReason).toBe('TOTP_CHANGED');
    expect(f.store.auditActions()).toContain('TOTP_RESET');
  });
});
```

`v2/services/auth/test/contracts/seed.pg.contract.spec.ts`:

```ts
// The reversible first-operator seed against PostgreSQL (spec §7.1, §11.2 "Betikle çalışan tohum" with "eşli bir geri alma
// komutu"; D116): up → up (no-op) → down → down (no-op) → up, through the real CLI entry and the real adapters.
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createTestSchema, requireDocker, startPostgres, type PgContainer, type TestSchema } from '@jeeta/test-kit';
import { createPrismaClient, type PrismaClient } from '../../src/adapters/outbound/persistence/prisma-client';
import { runSeedCommand } from '../../src/composition/seed-operator';

jest.setTimeout(120_000);
let pg: PgContainer;
let schema: TestSchema;
let db: PrismaClient;
const dir = mkdtempSync(join(tmpdir(), 'jeeta-auth-seed-'));
const file = (name: string, content: string): string => {
  const p = join(dir, name);
  writeFileSync(p, content, { mode: 0o400 });
  return p;
};
let env: Record<string, string>;
const lines: string[] = [];
const run = (mode: string, extra: Record<string, string> = {}) =>
  runSeedCommand(mode, { ...env, ...extra }, (l) => lines.push(l), { prismaSchema: schema.schema });
const operators = () => db.$queryRawUnsafe<Array<{ email: string; twoFactorEnabled: boolean }>>(`SELECT "email", "twoFactorEnabled" FROM "operators"`);

beforeAll(async () => {
  await requireDocker();
  pg = await startPostgres();
  schema = await createTestSchema(pg, { service: 'auth', serviceDir: resolve(__dirname, '../..') });
  db = createPrismaClient(schema.runtimeUrl, { max: 5, schema: schema.schema });
  env = { DATABASE_URL_FILE: file('database_url', schema.runtimeUrl), AUTH_SEED_OPERATOR_EMAIL: 'Seed.Operator@example.com',
    AUTH_SEED_OPERATOR_PASSWORD_FILE: file('password', 'a seed passphrase long enough') };
});
afterAll(async () => {
  await db?.$disconnect();
  await schema?.drop();
  await pg?.stop();
});

describe('seed-operator up | down | reset-totp on PostgreSQL', () => {
  it('up → up → down → down → up leaves exactly one operator and is idempotent both ways', async () => {
    expect(await run('up')).toBe(0);
    expect(await operators()).toEqual([{ email: 'seed.operator@example.com', twoFactorEnabled: false }]);
    expect(await run('up')).toBe(0);
    expect(await operators()).toHaveLength(1);
    expect(await run('down')).toBe(0);
    expect(await operators()).toEqual([]);
    expect(await run('down')).toBe(0);
    expect(await run('up')).toBe(0);
    expect(await operators()).toHaveLength(1);
    expect(lines).toEqual(['seed up: CREATED', 'seed up: UNCHANGED', 'seed down: DELETED', 'seed down: ABSENT', 'seed up: CREATED']);
    expect(lines.join('\n')).not.toMatch(/example\.com|passphrase/);           // never prints the e-mail or the password
  });

  it('a misconfiguration exits 1 (the migrate step fails, compose never starts auth); a bad mode exits 2', async () => {
    expect(await run('up', { AUTH_SEED_OPERATOR_PASSWORD_FILE: file('short', 'short') })).toBe(1);
    expect(await runSeedCommand('up', { DATABASE_URL_FILE: env['DATABASE_URL_FILE']!, AUTH_SEED_OPERATOR_EMAIL: 'x@example.com' }, () => undefined,
      { prismaSchema: schema.schema })).toBe(1);
    expect(await run('sideways')).toBe(2);
  });

  it('reset-totp clears TOTP and is audited; the audit log holds no address', async () => {
    await db.$executeRawUnsafe(`UPDATE "operators" SET "twoFactorEnabled" = true, "twoFactorSecret" = 's1.x' WHERE "tenantId" = '01900000-0000-7000-8000-000000000001'`);
    expect(await run('reset-totp')).toBe(0);
    expect(await operators()).toEqual([{ email: 'seed.operator@example.com', twoFactorEnabled: false }]);
    const audit = await db.$queryRawUnsafe<Array<{ action: string; detail: unknown }>>(`SELECT "action", "detail" FROM "audit_log" ORDER BY "at"`);
    expect(audit.map((a) => a.action)).toEqual(['SEED_APPLIED', 'SEED_REVERTED', 'SEED_APPLIED', 'TOTP_RESET']);
    expect(JSON.stringify(audit)).not.toContain('@');
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/application/use-cases/maintenance`   Expected: FAIL with `Cannot find module './expire-sealed-replies.use-case'`.
Run: `pnpm --filter @jeeta/auth exec jest --config jest.contract.config.cjs --runInBand test/contracts/seed.pg.contract.spec.ts`   Expected: FAIL with `Cannot find module '../../src/composition/seed-operator'`.

- [ ] **Step 3: Implement**

`v2/services/auth/src/application/use-cases/expire-sealed-replies.use-case.ts`:

```ts
import { BRIEF_REPLY_WINDOW_MS, RPC } from '@jeeta/contracts';
import type { AuthCore } from '../auth-core';

/** The 'stored-briefly' subjects of the RPC registry: complete-2fa, refresh, step-up (D239). */
export const STORED_BRIEFLY_SUBJECTS: readonly string[] = Object.entries(RPC)
  .filter(([, def]) => def.replyOnRepeat === 'stored-briefly')
  .map(([subject]) => subject)
  .sort();

/** The ticker auth.sealed-expiry (every 1 s, spec §7.1 "Jeton taşıyan yanıtlar"): token-bearing replies older than
 *  BRIEF_REPLY_WINDOW_MS become {"expired":true}; refresh successors past the tolerance window are nulled. */
export class ExpireSealedRepliesUseCase {
  constructor(private readonly d: Pick<AuthCore, 'tenantId' | 'policy' | 'clock' | 'storedReplies' | 'refreshTokens'>) {}

  async execute(): Promise<{ replies: number; successors: number }> {
    const now = this.d.clock.wallNow().getTime();
    const replies = await this.d.storedReplies.eraseBefore(this.d.tenantId, STORED_BRIEFLY_SUBJECTS, new Date(now - BRIEF_REPLY_WINDOW_MS));
    const successors = await this.d.refreshTokens.clearSuccessorsRotatedBefore(new Date(now - this.d.policy.refreshToleranceSec * 1000));
    return { replies, successors };
  }
}
```

`v2/services/auth/src/application/use-cases/prune.use-case.ts`:

```ts
import { AUDIT_LOG_RETENTION_MS, PROCESSED_COMMANDS_RETENTION_MS } from '@jeeta/persistence';
import type { AuthCore } from '../auth-core';

export const CHALLENGE_KEEP_AFTER_EXPIRY_MS = 3_600_000;
export interface PruneCounts { challenges: number; refreshTokens: number; processedCommands: number; auditLog: number }

/** The ticker auth.prune (hourly, spec §10.1, §11.3): challenges expired more than 1 h ago, refresh tokens past their
 *  session's end, processed_commands older than 30 days, audit_log older than 3 years. Its age is auth.retention. */
export class PruneUseCase {
  private lastOkAtMs: number | null = null;
  constructor(private readonly d: Pick<AuthCore, 'tenantId' | 'clock' | 'challenges' | 'refreshTokens' | 'processed' | 'audit'>) {}

  lastOkMs(): number | null {
    return this.lastOkAtMs;
  }

  async execute(): Promise<PruneCounts> {
    const now = this.d.clock.wallNow().getTime();
    const counts: PruneCounts = {
      challenges: await this.d.challenges.pruneExpired(new Date(now - CHALLENGE_KEEP_AFTER_EXPIRY_MS)),
      refreshTokens: await this.d.refreshTokens.pruneExpired(new Date(now)),
      processedCommands: await this.d.processed.prune(this.d.tenantId, new Date(now - PROCESSED_COMMANDS_RETENTION_MS)),
      auditLog: await this.d.audit.prune(this.d.tenantId, new Date(now - AUDIT_LOG_RETENTION_MS)),
    };
    this.lastOkAtMs = this.d.clock.monotonicMs();
    return counts;
  }
}
```

`v2/services/auth/src/application/use-cases/seed-operator.use-case.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import { authError } from '../../domain/auth-error';
import { normalizeOperatorEmail } from '../../domain/operator-email';
import type { AuthCore } from '../auth-core';
import { AuthRecords } from '../emit';
import { revokeAllSessions } from '../revoke';
import type { UseCaseContext } from '../use-case-context';

export type SeedOperatorDeps = Pick<AuthCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'operators' | 'sessions' | 'hasher'>;
export type SeedUpOutcome = 'SKIPPED' | 'CREATED' | 'UNCHANGED' | 'PASSWORD_ROTATED';
export const SEED_MIN_PASSWORD = 12;

/** The reversible first-operator seed (spec §7.1, §11.2; contracts §6.1(a) table, D116): up / down / reset-totp.
 *  Actor { kind: 'system', id: 'auth:seed' }; idempotent; never logs the e-mail or the password. */
export class SeedOperatorUseCase {
  constructor(private readonly d: SeedOperatorDeps) {}

  async up(input: { email: string | null; password: string | null; name: string }, ctx: UseCaseContext): Promise<Result<SeedUpOutcome, AppError>> {
    if (input.email === null && input.password === null) return ok('SKIPPED');
    if (input.email === null || input.password === null) {
      return err(authError('COMMON_VALIDATION_FAILED', 'AUTH_SEED_OPERATOR_EMAIL and AUTH_SEED_OPERATOR_PASSWORD_FILE must be set together'));
    }
    if (input.password.length < SEED_MIN_PASSWORD) return err(authError('COMMON_VALIDATION_FAILED', 'the operator password must be at least 12 characters'));
    const email = normalizeOperatorEmail(input.email);
    const records = new AuthRecords(this.d);
    const existing = await this.d.operators.findByEmail(this.d.tenantId, email);
    if (!existing) {
      const id = this.d.ids.next();
      const passwordHash = await this.d.hasher.hash(input.password);
      await this.d.uow.run(async (tx) => {
        await this.d.operators.insert(tx, { id, tenantId: this.d.tenantId, email, passwordHash, name: input.name, at: this.d.clock.wallNow() });
        await this.d.audit.append(tx, records.audit(ctx, 'SEED_APPLIED', 'operator', id, { change: 'CREATED' }));
      });
      return ok('CREATED');
    }
    if (await this.d.hasher.verify(input.password, existing.passwordHash)) return ok('UNCHANGED');
    const passwordHash = await this.d.hasher.hash(input.password);
    await this.d.uow.run(async (tx) => {
      await this.d.operators.setPassword(tx, existing.id, passwordHash, this.d.clock.wallNow());
      const revoked = await revokeAllSessions(this.d, tx, ctx, existing.id, 'OPERATOR_RESEEDED');
      await this.d.audit.append(tx, records.audit(ctx, 'SEED_APPLIED', 'operator', existing.id, { change: 'PASSWORD_ROTATED', revokedSessions: revoked.length }));
    });
    return ok('PASSWORD_ROTATED');
  }

  async down(input: { email: string | null }, ctx: UseCaseContext): Promise<'SKIPPED' | 'DELETED' | 'ABSENT'> {
    if (input.email === null) return 'SKIPPED';
    const email = normalizeOperatorEmail(input.email);
    const existing = await this.d.operators.findByEmail(this.d.tenantId, email);
    if (!existing) return 'ABSENT';
    const records = new AuthRecords(this.d);
    await this.d.uow.run(async (tx) => {
      // The sessions go with the operator (cascade). Revoke them first, in the same transaction, so one session-revoked
      // per open session reaches the gateway (its outbox rows outlive the delete) and no access token of a deleted
      // operator keeps working for its remaining minutes (spec §7.7 "İptal edilen oturum hemen düşer"; C11).
      const revoked = await revokeAllSessions(this.d, tx, ctx, existing.id, 'OPERATOR_RESEEDED');
      await this.d.operators.deleteByEmail(tx, this.d.tenantId, email);   // challenges, sessions, refresh tokens: by cascade
      await this.d.audit.append(tx, records.audit(ctx, 'SEED_REVERTED', 'operator', existing.id, { revokedSessions: revoked.length }));
    });
    return 'DELETED';
  }

  async resetTotp(input: { email: string | null }, ctx: UseCaseContext): Promise<Result<'RESET', AppError>> {
    if (input.email === null) return err(authError('COMMON_VALIDATION_FAILED', 'AUTH_SEED_OPERATOR_EMAIL must be set'));
    const operator = await this.d.operators.findByEmail(this.d.tenantId, normalizeOperatorEmail(input.email));
    if (!operator) return err(authError('COMMON_VALIDATION_FAILED', 'no operator with that e-mail'));
    const records = new AuthRecords(this.d);
    await this.d.uow.run(async (tx) => {
      await this.d.operators.clearTotp(tx, operator.id);
      const revoked = await revokeAllSessions(this.d, tx, ctx, operator.id, 'TOTP_CHANGED');
      await this.d.audit.append(tx, records.audit(ctx, 'TOTP_RESET', 'operator', operator.id, { revokedSessions: revoked.length }));
    });
    return ok('RESET');
  }
}
```

`v2/services/auth/src/composition/seed-config.ts` — the `ts` code block of contracts §6.1(a) whose first line is `// v2/services/auth/src/composition/seed-config.ts — read only by …`, verbatim:

```ts
// v2/services/auth/src/composition/seed-config.ts — read only by `seed:operator up|down|reset-totp`
import { z } from 'zod';
import { DatabaseEnvSchema } from '@jeeta/platform';

export const AuthSeedEnvSchema = z.object({
  ...DatabaseEnvSchema.shape,
  TENANT_ID: z.uuidv7().default('01900000-0000-7000-8000-000000000001'),
  AUTH_BCRYPT_COST: z.coerce.number().int().min(12).max(15).default(12),
  AUTH_SEED_OPERATOR_EMAIL: z.email().max(254).optional(),     // both unset = no-op; exactly one set = error (v1 rule)
  AUTH_SEED_OPERATOR_PASSWORD_FILE: z.string().min(1).optional(),
  AUTH_SEED_OPERATOR_NAME: z.string().min(1).max(120).default('Operator'),
});
export type AuthSeedEnv = z.output<typeof AuthSeedEnvSchema>;
```

`v2/services/auth/src/composition/seed-operator.ts`:

```ts
import { SystemClock, UuidV7Generator } from '@jeeta/kernel';
import { OutboxEventSink, PgAuditLog, PgConsumedEvents, PgOutboxStore, PgProcessedCommands, PrismaUnitOfWork } from '@jeeta/persistence-pg';
import { loadConfig, readSecretFile } from '@jeeta/platform';
import type { UseCaseContext } from '../application/use-case-context';
import { SeedOperatorUseCase } from '../application/use-cases/seed-operator.use-case';
import { BcryptPasswordHasher } from '../adapters/outbound/crypto/bcrypt-password-hasher.adapter';
import { PgOperatorRepository } from '../adapters/outbound/persistence/operator.pg';
import { createPrismaClient } from '../adapters/outbound/persistence/prisma-client';
import { PgSessionRepository } from '../adapters/outbound/persistence/session.pg';
import { AuthSeedEnvSchema } from './seed-config';

export const SEED_USAGE = 'usage: seed-operator <up|down|reset-totp>';

/** `pnpm --filter @jeeta/auth run seed:operator <up|down|reset-totp>` (in the image: node dist/composition/seed-operator.js),
 *  run by the one-shot auth-migrate step right after the migrations (D116). Exit 0 = done or nothing to do; 1 = refused
 *  (a misconfiguration fails the step, so compose never starts auth on a bad seed — spec §7.1); 2 = bad usage.
 *  Prints outcomes and operator ids only — never the e-mail or the password. `opts.prismaSchema` binds the model queries
 *  to a test schema of createTestSchema (C10, D82); the CLI entry never sets it (production schema `public`). */
export async function runSeedCommand(
  mode: string,
  env: Record<string, string | undefined> = process.env,
  print: (line: string) => void = (l) => console.log(l),
  opts: { prismaSchema?: string } = {},
): Promise<number> {
  if (mode !== 'up' && mode !== 'down' && mode !== 'reset-totp') {
    print(SEED_USAGE);
    return 2;
  }
  const cfg = loadConfig(AuthSeedEnvSchema, env);
  const prisma = createPrismaClient(readSecretFile(cfg.DATABASE_URL_FILE), {
    max: cfg.DB_POOL_MAX, ...(opts.prismaSchema === undefined ? {} : { schema: opts.prismaSchema }),
  });
  try {
    const clock = new SystemClock();
    const ids = new UuidV7Generator(clock);
    const tenantId = cfg.TENANT_ID;
    const seed = new SeedOperatorUseCase({
      tenantId, clock, ids,
      uow: new PrismaUnitOfWork(prisma, { consumed: new PgConsumedEvents(prisma), processed: new PgProcessedCommands(prisma), clock }),
      events: new OutboxEventSink(new PgOutboxStore(prisma), {}),
      audit: new PgAuditLog(prisma),
      operators: new PgOperatorRepository(prisma, tenantId),
      sessions: new PgSessionRepository(prisma, tenantId),
      hasher: new BcryptPasswordHasher(cfg.AUTH_BCRYPT_COST),
    });
    const ctx: UseCaseContext = { tenantId, actor: { kind: 'system', id: 'auth:seed' }, correlationId: ids.next(), causationId: null };
    const email = cfg.AUTH_SEED_OPERATOR_EMAIL ?? null;
    if (mode === 'up') {
      const password = cfg.AUTH_SEED_OPERATOR_PASSWORD_FILE ? readSecretFile(cfg.AUTH_SEED_OPERATOR_PASSWORD_FILE) : null;
      const r = await seed.up({ email, password, name: cfg.AUTH_SEED_OPERATOR_NAME }, ctx);
      print(r.ok ? `seed up: ${r.value}` : `seed up refused: ${r.error.code}: ${r.error.message}`);
      return r.ok ? 0 : 1;
    }
    if (mode === 'down') {
      print(`seed down: ${await seed.down({ email }, ctx)}`);
      return 0;
    }
    const r = await seed.resetTotp({ email }, ctx);
    print(r.ok ? `seed reset-totp: ${r.value}` : `seed reset-totp refused: ${r.error.code}: ${r.error.message}`);
    return r.ok ? 0 : 1;
  } finally {
    await prisma.$disconnect();
  }
}

if (require.main === module) {
  runSeedCommand(process.argv[2] ?? '').then(
    (code) => process.exit(code),
    (e: unknown) => {
      console.error(e instanceof Error ? `${e.name}: ${e.message}` : 'seed failed');
      process.exit(1);
    },
  );
}
```

`v2/deploy/env/auth-migrate.env.example` (C8; the real `auth-migrate.env` lives only on the machine):

```dotenv
# v2/deploy/env/auth-migrate.env.example — the keys of AuthSeedEnvSchema (contracts §6.1(a)) minus the two *_FILE keys
# compose sets in `environment:` (DATABASE_URL_FILE, AUTH_SEED_OPERATOR_PASSWORD_FILE; plan 02 C8).
# Copy to deploy/env/auth-migrate.env on the machine and fill the operator's e-mail there — never in the repository.
TENANT_ID=01900000-0000-7000-8000-000000000001
DB_POOL_MAX=2
AUTH_BCRYPT_COST=12
AUTH_SEED_OPERATOR_EMAIL=operator@example.com
AUTH_SEED_OPERATOR_NAME=Operator
```

`v2/docs/runbooks/operator-2fa-recovery.md`:

```markdown
# Runbook — operator 2FA recovery (spec §7.1 "Kurtarma", §12.8 "operatör 2FA kurtarma")

There is one operator and TOTP is mandatory. There is no e-mail reset (spec §7.1 "Yapmadıkları").

## 1. The authenticator is lost, a backup code is at hand

1. In the console, log in with e-mail and password.
2. On the second-factor screen choose "backup code" and enter one of the ten codes shown at enrolment. Each code works once.
3. You are in, but every step-up asks for a TOTP code (backup codes are not accepted for step-up, contracts §6.1(c)), so a
   new authenticator cannot be enrolled from the console. Continue with section 2 to reset TOTP; the next login enrols.

## 2. No authenticator and no usable backup code — reset on the machine

Only someone with root on the machine can do this (the seed's secrets are root-owned files under `/etc/jeeta/secrets/auth/`).

1. Make sure `v2/deploy/env/auth-migrate.env` holds the operator's e-mail as `AUTH_SEED_OPERATOR_EMAIL`.
2. Run, from `v2/deploy/compose/`:
   `docker compose run --rm auth-migrate node dist/composition/seed-operator.js reset-totp`
   Expected output: `seed reset-totp: RESET`. TOTP is now off, every session of the operator is revoked
   (`TOTP_CHANGED`) and the audit log has a `TOTP_RESET` row.
3. Log in again with e-mail and password: the console answers with the TOTP enrolment (scan the new QR code, enter the
   first code, store the ten new backup codes offline).

## 3. The password is lost

1. Write a new password (≥ 12 characters) into `/etc/jeeta/secrets/auth/seed_operator_password` (owner uid 10110, mode 0400).
2. Run `docker compose run --rm auth-migrate node dist/composition/seed-operator.js up` → `seed up: PASSWORD_ROTATED`.
   Every session is revoked (`OPERATOR_RESEEDED`); log in with the new password.

## 4. Removing the seeded operator (the seed's down half)

`docker compose run --rm auth-migrate node dist/composition/seed-operator.js down` → `seed down: DELETED` (or `ABSENT`).
Every open session of the operator is revoked first (`OPERATOR_RESEEDED`, one `session-revoked` each, so the gateway drops
them at once); risk acceptances and audit rows stay (they are append-only history).
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/application/use-cases/maintenance`   Expected: PASS, 9 tests.
Run: `pnpm --filter @jeeta/auth exec jest --config jest.contract.config.cjs --runInBand test/contracts/seed.pg.contract.spec.ts`   Expected: PASS, 3 tests — the seed's up → down → up round trip against PostgreSQL (the owner's reversible-seed rule).

- [ ] **Step 5: Commit**

```bash
git add services/auth/src/application/use-cases services/auth/src/composition services/auth/test/contracts/seed.pg.contract.spec.ts deploy/env/auth-migrate.env.example docs/runbooks/operator-2fa-recovery.md
git commit -m "feat(v2-auth): retention and sealed-reply expiry, reversible operator seed with reset-totp, 2FA recovery runbook"
```


---

### Task 18: The bus adapter — one handler per auth subject

Spec §6.1 (inbound adapters translate, use cases decide), §7.1 (auth answers over NATS request–reply only; HTTP is the gateway's), §6.4 and D228 (while the database is down a request is answered at once, retriable); contracts §2.3 rules 7–8, §3.3 `MessageBus.handle` / `RpcHandler` / `RpcCall`, §5.8 (the twelve auth subjects), C5. Admission (envelope, tenant, deadline, actor kind, allowed publisher, step-up) already ran inside `MessageBus.handle` (plan 01a `admitRequest`, applied by plan 01b's bus); a handler only builds the context and calls its use case, inside one `InFlightLimit` shared by every subject: each request holds a transaction connection while the ports' finders (which take no transaction, contracts §6.1(e)) read through a second one, so an unbounded burst of requests — logins under many different e-mails pass the per-e-mail limiter — could take the whole pool with transactions that each wait for one more connection.

**Files:**
- Create: `v2/services/auth/src/adapters/inbound/bus/context.ts`, `v2/services/auth/src/adapters/inbound/bus/auth-handlers.ts`
- Test: `v2/services/auth/src/adapters/inbound/bus/context.spec.ts`

**Interfaces:**
- Consumes: `MessageBus`, `RpcHandler<S>`, `RpcCall { command: CommandCall | null; stepUpAt: number | null }`, `BusSubscription` from `@jeeta/bus` (plan 01b, `v2/libs/bus/src/index.ts`, contracts §3.3); `RequestEnvelope`, `RpcSubject`, `AppError` from `@jeeta/contracts`; `authError` (Task 1); `UseCaseContext` (Task 9); the twelve request use cases (Tasks 10–15).
- Produces:
  - `contextOf(request: RequestEnvelope<unknown>, call: RpcCall): UseCaseContext` (the request id is the causation; `command` = `call.command` plus the tenant, absent for queries)
  - `guarded<T>(dbUp: () => boolean, run: () => Promise<Result<T, AppError>>): Promise<Result<T, AppError>>` (`COMMON_DB_UNAVAILABLE` while the database is down, also for a throw that coincides with a down database)
  - `class InFlightLimit { constructor(max: number); run<T>(fn: () => Promise<T>): Promise<T>; inFlight(): number; queued(): number }` — one instance for every auth subject (composition: `max = max(1, DB_POOL_MAX − 2)`), FIFO, a finishing request hands its slot to the oldest waiter
  - `interface AuthUseCases` (`login`, `complete2fa`, `refresh`, `logout`, `stepUp`, `changePassword`, `totpEnrol`, `totpEnable`, `totpDisable`, `recordRiskAcceptance`, `me`, `revokedSessions`)
  - `authHandlers(uc: AuthUseCases, dbUp: () => boolean, limit: InFlightLimit): { [S in AuthSubject]: RpcHandler<S> }` and `serveAuth(bus: MessageBus, uc: AuthUseCases, dbUp: () => boolean, limit: InFlightLimit): Promise<BusSubscription[]>`

- [ ] **Step 1: Write the failing test**

`v2/services/auth/src/adapters/inbound/bus/context.spec.ts`:

```ts
import { ok } from '@jeeta/kernel';
import type { RequestEnvelope } from '@jeeta/contracts';
import { contextOf, guarded, InFlightLimit } from './context';

const request = (over: Partial<RequestEnvelope<unknown>> = {}): RequestEnvelope<unknown> => ({
  id: '01900000-0000-7000-8000-0000000000a1', type: 'auth.cmd.login', version: 1, occurredAt: '2026-10-02T12:00:00.000Z',
  tenantId: '01900000-0000-7000-8000-000000000001', correlationId: '01900000-0000-7000-8000-0000000000c1', causationId: null,
  actor: { kind: 'system', id: 'gateway:anonymous' }, idempotencyKey: 'k1', deadlineAt: '2026-10-02T12:00:10.000Z', data: {}, ...over,
});

describe('bus adapter context (contracts §2.3 rule 7, C5)', () => {
  it('a command carries its processed_commands key with the tenant; the request id is the causation', () => {
    expect(contextOf(request(), { command: { subject: 'v2.auth.cmd.login', idempotencyKey: 'k1', requestHash: 'h' }, stepUpAt: null })).toEqual({
      tenantId: '01900000-0000-7000-8000-000000000001', actor: { kind: 'system', id: 'gateway:anonymous' },
      correlationId: '01900000-0000-7000-8000-0000000000c1', causationId: '01900000-0000-7000-8000-0000000000a1',
      command: { subject: 'v2.auth.cmd.login', idempotencyKey: 'k1', requestHash: 'h', tenantId: '01900000-0000-7000-8000-000000000001' },
    });
    expect(contextOf(request({ idempotencyKey: null }), { command: null, stepUpAt: null })).not.toHaveProperty('command');
  });

  it('while the database is down the answer is COMMON_DB_UNAVAILABLE (retriable) and the use case does not run', async () => {
    let ran = 0;
    const run = () => { ran += 1; return Promise.resolve(ok('done')); };
    expect(await guarded(() => false, run)).toMatchObject({ ok: false, error: { code: 'COMMON_DB_UNAVAILABLE', retriable: true } });
    expect(ran).toBe(0);
    expect(await guarded(() => true, run)).toEqual({ ok: true, value: 'done' });
    let up = true;
    await expect(guarded(() => up, () => { up = false; return Promise.reject(new Error('connection reset')); })).resolves.toMatchObject({ ok: false, error: { code: 'COMMON_DB_UNAVAILABLE' } });
    await expect(guarded(() => true, () => Promise.reject(new Error('bug')))).rejects.toThrow('bug');
  });
});

const flush = (): Promise<void> => new Promise((resolve) => setImmediate(resolve));

describe('InFlightLimit (a burst of requests cannot hold every pooled connection)', () => {
  it('runs at most `max` at once, starts the rest in arrival order, and a failure frees its slot', async () => {
    const limit = new InFlightLimit(2);
    const started: string[] = [];
    const settle = new Map<string, (fail: boolean) => void>();
    const job = (name: string): Promise<string> => limit.run(() => new Promise<string>((resolve, reject) => {
      started.push(name);
      settle.set(name, (fail) => (fail ? reject(new Error(name)) : resolve(name)));
    }));
    const jobs = ['a', 'b', 'c', 'd'].map(job);
    await flush();
    expect(started).toEqual(['a', 'b']);
    expect([limit.inFlight(), limit.queued()]).toEqual([2, 2]);
    settle.get('a')!(true);
    await expect(jobs[0]).rejects.toThrow('a');
    await flush();
    expect(started).toEqual(['a', 'b', 'c']);
    settle.get('b')!(false);
    settle.get('c')!(false);
    await flush();
    expect(started).toEqual(['a', 'b', 'c', 'd']);
    expect([limit.inFlight(), limit.queued()]).toEqual([1, 0]);
    settle.get('d')!(false);
    await expect(Promise.all(jobs.slice(1))).resolves.toEqual(['b', 'c', 'd']);
    expect([limit.inFlight(), limit.queued()]).toEqual([0, 0]);
  });

  it('a request arriving while a slot is being handed over queues behind the one already waiting', async () => {
    const limit = new InFlightLimit(1);
    const order: string[] = [];
    let releaseFirst: () => void = () => undefined;
    const first = limit.run(() => new Promise<void>((resolve) => { order.push('first'); releaseFirst = resolve; }));
    const second = limit.run(() => { order.push('second'); return Promise.resolve(); });
    await flush();
    releaseFirst();
    const third = limit.run(() => { order.push('third'); return Promise.resolve(); });
    await Promise.all([first, second, third]);
    expect(order).toEqual(['first', 'second', 'third']);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/adapters/inbound/bus`   Expected: FAIL with `Cannot find module './context'`.

- [ ] **Step 3: Implement**

`v2/services/auth/src/adapters/inbound/bus/context.ts`:

```ts
import { err, type Result } from '@jeeta/kernel';
import type { AppError, RequestEnvelope } from '@jeeta/contracts';
import type { RpcCall } from '@jeeta/bus';
import { authError } from '../../../domain/auth-error';
import type { UseCaseContext } from '../../../application/use-case-context';

/** The use-case context of one admitted request (contracts §2.3 rule 7, §2.4): the request id is the causation; the
 *  processed_commands key comes from admission (`call.command`, null for queries) (C5). */
export function contextOf(request: RequestEnvelope<unknown>, call: RpcCall): UseCaseContext {
  return {
    tenantId: request.tenantId,
    actor: request.actor,
    correlationId: request.correlationId,
    causationId: request.id,
    ...(call.command ? { command: { ...call.command, tenantId: request.tenantId } } : {}),
  };
}

/** D228: while auth's own database is down a request is answered COMMON_DB_UNAVAILABLE (retriable) at once, and a
 *  thrown error that coincides with a down database is reported the same way; anything else becomes COMMON_INTERNAL
 *  in the bus layer (contracts §2.3 rule 8). */
export async function guarded<T>(dbUp: () => boolean, run: () => Promise<Result<T, AppError>>): Promise<Result<T, AppError>> {
  const unavailable = (): Result<T, AppError> => err(authError('COMMON_DB_UNAVAILABLE', 'the auth database is unreachable'));
  if (!dbUp()) return unavailable();
  try {
    return await run();
  } catch (e) {
    if (!dbUp()) return unavailable();
    throw e;
  }
}

/** Bounds how many auth requests run at once (one instance for every subject). Each runs inside a database transaction
 *  that holds one pooled connection while its reads (the ports' finders take no transaction, contracts §6.1(e)) and a
 *  bcrypt compare run, so an unbounded burst — logins under many different e-mails pass the per-e-mail limiter — could
 *  hold every connection of the pool while each waits for one more, and auth would stall until the 10 s transaction
 *  timeout. At most `max` run (composition: DB_POOL_MAX − 2, at least 1); the rest wait in arrival order, and a
 *  finishing request hands its slot straight to the oldest waiter. */
export class InFlightLimit {
  private running = 0;
  private readonly waiting: Array<() => void> = [];
  constructor(private readonly max: number) {}

  async run<T>(fn: () => Promise<T>): Promise<T> {
    if (this.running < this.max) this.running += 1;
    else await new Promise<void>((resolve) => this.waiting.push(resolve));
    try {
      return await fn();
    } finally {
      const next = this.waiting.shift();
      if (next) next();
      else this.running -= 1;
    }
  }

  inFlight(): number {
    return this.running;
  }

  queued(): number {
    return this.waiting.length;
  }
}
```

`v2/services/auth/src/adapters/inbound/bus/auth-handlers.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { BusSubscription, MessageBus, RpcHandler } from '@jeeta/bus';
import type { AppError, RpcSubject } from '@jeeta/contracts';
import type { ChangePasswordUseCase } from '../../../application/use-cases/change-password.use-case';
import type { CompleteTwoFactorUseCase } from '../../../application/use-cases/complete-two-factor.use-case';
import type { DisableTotpUseCase } from '../../../application/use-cases/disable-totp.use-case';
import type { EnableTotpUseCase } from '../../../application/use-cases/enable-totp.use-case';
import type { EnrolTotpUseCase } from '../../../application/use-cases/enrol-totp.use-case';
import type { GetMeUseCase } from '../../../application/use-cases/get-me.use-case';
import type { ListRevokedSessionsUseCase } from '../../../application/use-cases/list-revoked-sessions.use-case';
import type { LoginUseCase } from '../../../application/use-cases/login.use-case';
import type { LogoutUseCase } from '../../../application/use-cases/logout.use-case';
import type { RecordRiskAcceptanceUseCase } from '../../../application/use-cases/record-risk-acceptance.use-case';
import type { RefreshSessionUseCase } from '../../../application/use-cases/refresh-session.use-case';
import type { StepUpUseCase } from '../../../application/use-cases/step-up.use-case';
import { contextOf, guarded, type InFlightLimit } from './context';

export interface AuthUseCases {
  login: LoginUseCase; complete2fa: CompleteTwoFactorUseCase; refresh: RefreshSessionUseCase; logout: LogoutUseCase;
  stepUp: StepUpUseCase; changePassword: ChangePasswordUseCase; totpEnrol: EnrolTotpUseCase; totpEnable: EnableTotpUseCase;
  totpDisable: DisableTotpUseCase; recordRiskAcceptance: RecordRiskAcceptanceUseCase; me: GetMeUseCase; revokedSessions: ListRevokedSessionsUseCase;
}

type AuthSubject = Extract<RpcSubject, `v2.auth.${string}`>;
/** One handler per auth subject of the RPC registry (contracts §5.8). Admission (envelope, tenant, deadline, actor kind,
 *  publisher, step-up) already ran in MessageBus.handle (admitRequest, §3.2); the handler maps to its use case, inside
 *  the shared in-flight limit and behind the database guard. */
export function authHandlers(uc: AuthUseCases, dbUp: () => boolean, limit: InFlightLimit): { [S in AuthSubject]: RpcHandler<S> } {
  const guardedRun = <T>(run: () => Promise<Result<T, AppError>>): Promise<Result<T, AppError>> => limit.run(() => guarded(dbUp, run));
  return {
    'v2.auth.cmd.login': (req, call) => guardedRun(() => uc.login.execute(req.data, contextOf(req, call))),
    'v2.auth.cmd.complete-2fa': (req, call) => guardedRun(() => uc.complete2fa.execute(req.data, contextOf(req, call))),
    'v2.auth.cmd.refresh': (req, call) => guardedRun(() => uc.refresh.execute(req.data, contextOf(req, call))),
    'v2.auth.cmd.logout': (req, call) => guardedRun(() => uc.logout.execute(req.data, contextOf(req, call))),
    'v2.auth.cmd.step-up': (req, call) => guardedRun(() => uc.stepUp.execute(req.data, contextOf(req, call))),
    'v2.auth.cmd.change-password': (req, call) => guardedRun(() => uc.changePassword.execute(req.data, contextOf(req, call))),
    'v2.auth.cmd.totp-enrol': (req, call) => guardedRun(() => uc.totpEnrol.execute(req.data, contextOf(req, call))),
    'v2.auth.cmd.totp-enable': (req, call) => guardedRun(() => uc.totpEnable.execute(req.data, contextOf(req, call))),
    'v2.auth.cmd.totp-disable': (req, call) => guardedRun(() => uc.totpDisable.execute(req.data, contextOf(req, call))),
    'v2.auth.cmd.record-risk-acceptance': (req, call) => guardedRun(() => uc.recordRiskAcceptance.execute(req.data, contextOf(req, call))),
    'v2.auth.q.me': (req, call) => guardedRun(() => uc.me.execute(req.data, contextOf(req, call))),
    'v2.auth.q.revoked-sessions': (req) => guardedRun(() => uc.revokedSessions.execute(req.data)),
  };
}

/** Registers every auth subject on the bus (queue group "auth"); returns the subscriptions for shutdown. */
export async function serveAuth(bus: MessageBus, uc: AuthUseCases, dbUp: () => boolean, limit: InFlightLimit): Promise<BusSubscription[]> {
  const handlers = authHandlers(uc, dbUp, limit);
  const subs: BusSubscription[] = [];
  for (const subject of Object.keys(handlers) as AuthSubject[]) {
    subs.push(await bus.handle(subject, handlers[subject]));
  }
  return subs;
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/auth exec jest --config jest.config.cjs src/adapters/inbound/bus`   Expected: PASS, 4 tests. Then `pnpm --filter @jeeta/auth exec tsc -p tsconfig.json` exits 0. The mapped return type of `authHandlers` is this adapter's check against the registry: the compiler refuses a missing auth subject, an extra one, or a handler whose request or reply type differs from contracts §5.8. The handlers run end to end in Task 20.

- [ ] **Step 5: Commit**

```bash
git add services/auth/src/adapters/inbound/bus
git commit -m "feat(v2-auth): bus handlers for the twelve auth subjects behind the database guard"
```

---
