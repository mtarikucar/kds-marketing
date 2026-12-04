# Jeeta v2 Gateway and Console Shell Implementation Plan

> **Part 1 of 2** — Tasks 1–17. Every part repeats the plan header; execute the parts in order (part 1 first). The other parts are `2026-10-02-jeeta-v2-04-gateway-console.md` and `2026-10-02-jeeta-v2-04-gateway-console-part-N.md` in this directory.


> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the only public edge of v2 — the `gateway` service (cookies, CSRF triple, Cloudflare Access check, local token verification, step-up enforcement, revocation set, REST → bus mapping, the one multiplexed SSE stream, the read-only window while the bus is down, its heartbeat) — the `cloudflared` tunnel service with its Access runbook, and the `v2/console` shell (copied v1 design system, login + TOTP + step-up, the live board, and the first Kurulum sections: alert channels with test, operator 2FA, Meta risk acceptance), proven end to end by a Playwright smoke test against real `auth`, `monitor`, NATS and Postgres.

**Architecture:** `v2/services/gateway` is hexagonal like every service: pure rules in `domain/` (route matching, request data, CSRF, cookies, revocation set, SSE ring, read-only window), the request pipeline and the stream hub in `application/` behind ports (`CommandBus`, `AccessTokenVerifier`, `AccessAssertionVerifier`, `LiveFeed`, `EventFeed`, `MonitorHttp`, `SseConnection`), NestJS + Express only in `adapters/` and `composition/`. The browser talks only to the gateway (same origin, cookies only, no token in JavaScript); the gateway turns each `HTTP_ROUTES` row into one bus request and carries health, conversation, control and device state over one `EventSource` stream. `v2/console` is a separate Vite package that imports only the root entry of `@jeeta/contracts`.

**Tech Stack:** Node 24.21.0, pnpm 12.8.1, TypeScript 6.0.3, NestJS 11.2.7 (Express 5.2.1), zod 4.6.5, jose 6.2.12, Jest 30.5.2 + @swc/jest 0.2.39; console: React 18.3.1, Vite 5.4.21, Tailwind CSS 3.4.19, Vitest 2.1.9, @tanstack/react-query 5.101.0, @playwright/test 1.61.0 (all pins in "Contract additions" G1); `cloudflare/cloudflared:2026.9.3@sha256:072c067d25ccbe61d46e18f0d0723255f2bb5304f7317caa95b27031520ff92c`.

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §3 B2, §5.3, §6.1, §6.3 "Kimlik ve izinler", §6.4, §7.1 step-up and JWKS, §7.6 "HTTP istisnası", §7.7, §7.8, §9.2, §10.1, §10.3 risk acceptance, §12.1, §12.4, §13.1, §13.2 rules 1–5, 10, 11, 13, §14 M1) and
`docs/v2/contracts.md` (§0 D45, D54, D104, D119–D128; §1.2, §1.3, §1.6 operator keys, §1.7; §2.1–§2.6; §3.3, §3.5, §3.7, §3.9; §5.3, §5.5, §5.7; §6.1(c) step-up and auth routes; §6.6(c), (g); §6.7 complete; §7 complete; §8.11 gateway rows; §9.1, §9.3, §9.5; §11 Toolchain)

**Depends on:** `2026-10-02-jeeta-v2-01a-foundation-workspace-libs.md`, `2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md`, `2026-10-02-jeeta-v2-01c-foundation-arch-testkit-ci.md`, `2026-10-02-jeeta-v2-02-auth-service.md`, `2026-10-02-jeeta-v2-03-monitor-service.md` (all finished, including their verification tasks).

## Global Constraints

- Branch `feat/v2-04-gateway-console`; never commit on `main`. Plain conventional commits, scopes `v2-gateway`, `v2-console`, `v2-deploy`, `v2-ci`; **no** AI/Claude trailer, footer, co-author line or marker anywhere (commit, PR title, PR body, branch name).
- v1 is read-only: nothing under `backend/`, `frontend/`, `desktop/`, v1 workflows or `docker-compose*.yml` changes; v1 files are **copied** with `cp`, never moved or imported (spec §5.2, §6.1).
- Every command runs from `v2/` unless the step names another directory. Node **24.21.0**, pnpm **12.8.1** (corepack); behind a TLS-inspecting proxy only: `export NODE_EXTRA_CA_CERTS=/etc/ssl/certs/ca-certificates.crt` (contracts §11 e.1).
- Every third-party version is pinned exactly in the catalog of `v2/pnpm-workspace.yaml`; every manifest says `"catalog:"` or `"workspace:*"`; never `latest`, never a caret (PLAN-RULES 14, D48).
- Gateway TCP port **4100** (`127.0.0.1:4100` on the host = the tunnel's target); console dev server **4101** (D47); the gateway holds **no database, no secret file except its NATS nkey seed, no evidence** (spec §6.3, §10.1).
- Cookies (contracts §7.2): access `__Host-jeeta_at` — `HttpOnly; Secure; SameSite=Strict; Path=/`, no `Domain`, `Max-Age` = seconds to `exp` + `GATEWAY_READONLY_MAX_MS/1000`; refresh `__Secure-jeeta_rt` — `HttpOnly; Secure; SameSite=Strict; Path=/api/auth`, `Max-Age` = seconds to `refreshTokenExpiresAt`. No token ever appears in a response body or in browser JavaScript (spec T5).
- CSRF triple on `POST/PUT/PATCH/DELETE`: `X-Requested-With: jeeta-console`, `Origin` = `GATEWAY_PUBLIC_ORIGIN` exactly, `Sec-Fetch-Site: same-origin` → else 403 `GATEWAY_CSRF_REJECTED` (spec §7.7).
- Step-up window **300 s** (`STEP_UP_MAX_AGE_SEC`), gateway tolerance 0 (`stepUpFresh(claims.stepUpAt, nowSec)`); a flagged command with a stale step-up is answered 403 `STEP_UP_REQUIRED` `{ maxAgeSec: 300 }` and **nothing is published** (spec §7.1, §7.7).
- SSE: `retry: 2000`, ring of the last **500** non-health frames, ids `<bootId>-<seq>` (bootId = base36 of the start time in ms), keepalive comment after `GATEWAY_SSE_KEEPALIVE_MS` (default 15 000) of silence, at most `GATEWAY_SSE_MAX_CLIENTS` (default 20), slow client closed above `GATEWAY_SSE_MAX_BUFFERED_BYTES` (default 1 MiB); health frames are never queued (last state wins) (spec §7.7, contracts §7.4).
- Revocation set: start query `v2.auth.q.revoked-sessions { since: now − 75 min }` (`REVOCATION_LOOKBACK_MS` = 4 500 000), retried every 5 s; complete when that query succeeded or after 600 s of uptime; entries kept 70 min after `revokedAt` (contracts §6.7(d)).
- Read-only window: at most `GATEWAY_READONLY_MAX_MS` (default 3 600 000) past `exp`, only while auth is unreachable, only for `readOnly` routes and `/api/stream`, only for `iat ≥` the revocation coverage start (contracts §7.5).
- Security headers on **every** response: `Content-Security-Policy: default-src 'self'; script-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'`, `X-Content-Type-Options: nosniff`; every `/api/` response also `Cache-Control: no-store` (spec §7.7).
- Shutdown budget **20 s** (`SHUTDOWN_BUDGET_MS.gateway`), compose `stop_grace_period: 25s`, container uid **10100**, `restart: unless-stopped`, read-only root file system, logs `json-file` 5 × 20 MB (contracts §9.5).
- Heartbeat every **1 000 ms** on `v2.sys.hb.gateway`, memory only at tick time; checks `gateway.bus`, `gateway.sse`, `gateway.revocation`, `gateway.jwks`, `gateway.access`, `gateway.clock-step`; readiness = `gateway.jwks` + `gateway.access` (contracts §6.7(f), (g)).
- Console: Turkish only; customer content only as text nodes; every link built from data goes through `console/src/components/SafeLink.tsx` (prop `to`, never a raw `href={…}` elsewhere); no `dangerouslySetInnerHTML`; the console never computes a health state or an age — it draws the monitor's (spec §7.8, §13.2 rule 11).
- Test data is synthetic only: e-mail addresses under `example.com`, no real phone number, no real screenshot or UI dump (spec §10.6). Contract/e2e tests that need Docker **fail, never skip**, when it is missing (spec §13.1); every container started by a test carries `--label jeeta-v2-test=1`.

## Review Focus

1. **A forged or cross-site request changes state.** Missing or wrong `X-Requested-With`, a foreign `Origin`, `Sec-Fetch-Site: cross-site`, no or a forged / wrong-audience Cloudflare Access assertion (fail closed, also with zero certificates loaded), an access cookie of a revoked session — each is refused before any bus call: `services/gateway/src/domain/csrf.spec.ts` (Task 3), `src/adapters/outbound/access/cloudflare-access.adapter.spec.ts` (Task 12), `src/application/request-pipeline.spec.ts` (Task 8), `test/component/gateway.component.spec.ts` (Task 14).
2. **Step-up is bypassed or a resend runs twice.** A flagged command (also the conditional ones: TOTP via session, maintenance > 1 h, enabling an account's AI) with `stepUpAt` older than 300 s, `0`, or more than 5 s in the future is never published; the resend after `POST /api/auth/step-up` carries the same `Idempotency-Key`, and so does every resend after `504 COMMON_TIMEOUT` or a lost connection, including the operator's next identical click: `request-pipeline.spec.ts` (Task 8), `console/src/api/http-client.test.ts` (Task 18), `tools/console-e2e/e2e/smoke.spec.ts` (Task 23).
3. **The operator is thrown out during an outage, or let in after it.** Bus or auth down → `refresh` answers 503 `BUS_UNAVAILABLE` with `readOnlyUntil` and keeps the cookies; an expired token is admitted only to monitor queries and the stream, only up to 60 min past `exp`, only when `iat ≥` coverage start, never for a revoked session; the console never logs out on `BUS_UNAVAILABLE`, a timeout or a network error: `src/domain/read-only.spec.ts` (Task 6), `request-pipeline.spec.ts` (Task 8), `console/src/api/session.test.ts` (Task 18).
4. **A board that freezes or lies.** A slow client gets only the newest health frame and is closed `SLOW_CLIENT` beyond its byte budget; `Last-Event-ID` replays exactly the missed frames or yields a fresh snapshot; streams close at `exp` and at once on revocation; with no live tick for 3 s the board is fed from the monitor's HTTP stream; the console says "Bağlantı koptu; gösterilen değerler HH:MM:SS itibarıyla bayat." (spec §7.8 "bağlantı koptu, şu andan beri bayat", with the monitor's time of the last snapshot), greys every stale pill and never paints `unknown` red: `src/domain/sse-ring.spec.ts` (Task 5), `src/application/sse-client.spec.ts`, `stream-hub.spec.ts` (Task 10), `console/src/stream/stream-client.test.ts` (Task 19), `console/src/board/BoardScreen.test.tsx` (Task 21).
5. **A token or customer data escapes.** No access or refresh token in any HTTP body or in the envelope the gateway publishes (only the forwarded refresh token to `v2.auth.cmd.refresh`/`logout`, as data); cookie attributes exact; CSP and `nosniff` on every response including static files and errors; no raw `href` / `dangerouslySetInnerHTML` in the console: `src/domain/cookies.spec.ts` (Task 3), `request-pipeline.spec.ts` (Task 8), `test/component/gateway.component.spec.ts` (Task 14), `console/src/components/SafeLink.test.tsx` (Task 17) and the architecture rule 11 run in Task 24.

## Contract additions

The changes `docs/v2/contracts.md` needs for this plan, in its own form. Task 24 applies G1 to §11 (the catalog pins of this plan are proven by its install and test steps); the others are merged into the document by its owner before this plan's pull request is merged.

**G1 — §11.2 (a), §11.3 b.1, §11.6 "Pinning": the console stack (plan 04), proven on 2026-10-02/03 by a scratch install + `tsc --noEmit` (TS 6.0.3, 0 errors) + `vitest run` (39 kit test files, 202 tests) + `vite build`.** Every version below was published more than 24 h before 2026-10-02 (§11 e.5). Add to the npm table and, in the same order, to the catalog of b.1 under a comment `# console (plan 04): v1's resolved versions, spec §7.8`:

| Package | Version | Used by |
|---|---|---|
| react, react-dom | 18.3.1 | console |
| @types/react / @types/react-dom | 18.3.31 / 18.3.7 | console dev |
| @tanstack/react-query | 5.101.0 | console |
| @tanstack/react-table | 8.21.3 | console (kit `DataTable`) |
| zustand | 4.5.7 | console (kit `ThemeToggle` store) |
| class-variance-authority, clsx, tailwind-merge | 0.7.1, 2.1.1, 3.6.0 | console kit |
| lucide-react | 0.303.0 | console kit |
| sonner | 1.7.4 | console kit `Toast.tsx` (copied with its test; not exported from the kit barrel, so not bundled: spec problem 3) |
| @radix-ui/react-avatar 1.1.12, -checkbox 1.3.4, -dialog 1.1.16, -dropdown-menu 2.1.17, -label 2.1.9, -popover 1.1.16, -radio-group 1.4.0, -scroll-area 1.2.11, -select 2.3.0, -separator 1.1.9, -slot 1.2.5, -switch 1.3.0, -tabs 1.1.14, -tooltip 1.2.9 | as listed | console kit |
| @fontsource/inter, @fontsource/outfit | 5.3.0, 5.3.0 | console (fonts served by the gateway, spec §7.8 "Yazı tipleri makinede barındırılır") |
| @vitejs/plugin-react | 4.7.0 | console dev |
| vitest | 2.1.9 | console dev |
| jsdom | 29.1.1 | console dev |
| @testing-library/dom / jest-dom / react / user-event | 10.4.1 / 6.9.1 / 16.3.2 / 14.6.1 | console dev |
| axe-core | 4.12.1 | console dev (kit `a11y.axe.test.tsx`) |
| tailwindcss / tailwindcss-animate / postcss / autoprefixer | 3.4.19 / 1.0.7 / 8.5.15 / 10.5.0 | console dev |
| @playwright/test | 1.61.0 | `tools/console-e2e` (Chromium revision fetched by `playwright install chromium`) |

Docker images table: `cloudflare/cloudflared:2026.9.3` — digest `sha256:072c067d25ccbe61d46e18f0d0723255f2bb5304f7317caa95b27031520ff92c` (manifest list; amd64 `sha256:2fa795d0…0091`), image user `65532:65532`, entrypoint `["cloudflared","--no-autoupdate"]`; flags proven with `--help`: `tunnel run --token-file <path>`, `tunnel --metrics <addr> ready`. b.1 `packages:` gains `- console`. No new `allowBuilds` entry is needed (the install ran with plan 01a's `esbuild: false` only).

**G2 — §6.7(e) `RevocationSet`: one method more, and the clock.** Every `nowMs` / `revokedAtMs` of the interface is wall-clock milliseconds (they are compared with auth's `revokedAt` and the token's `iat`, both auth's wall timestamps — the same cross-process exception as step-up, §1.2). The interface gains `markConsumerPull(nowMs: number): void` (the durable consumer `gateway--auth` pulled successfully at `nowMs`; feeds `lastSyncMs()`). The factory is `createRevocationSet(opts: { startedAtMs: number; readOnlyMaxMs: number }): RevocationSet`.

**G3 — §3.5 composition order, the gateway exception.** The gateway does not call `bootstrapService` and does not call `registerStandardChecks`. (a) It creates its Nest app itself with `NestFactory.create<NestExpressApplication>(GatewayAppModule, { bufferLogs: true, bodyParser: false })` because it enforces its own `GATEWAY_BODY_LIMIT_BYTES` with a `413 GATEWAY_PAYLOAD_TOO_LARGE` `HttpErrorBody`, then registers `app.close()` as a `close` shutdown step, `shutdown.install()`, `watchdog.start()` and `app.listen(port, host)` — exactly `bootstrapService`'s duties. (b) It defines `gateway.bus` (metrics `busConnected`, `busReconnects`, `readOnlyMode`, §6.7(f)) and `gateway.clock-step` (metrics `lastStepMs`, `lastStepAt`, `steps1h`; `down` for `CLOCK_STEP_REPORT_MS` after a step, §6.0(f)) with `HealthRegistry.define`, because `registerStandardChecks`'s `bus: { status: () => { connected } }` cannot produce `busReconnects` / `readOnlyMode`.

**G4 — §6.7(e) one more gateway port.** `v2/services/gateway/src/application/ports/sse-connection.port.ts`:

```ts
/** One open text/event-stream response; implemented by the Express adapter (contracts §7.4). */
export interface SseConnection {
  /** Writes one chunk; false when the socket buffer is full (wait for onDrain). */
  write(chunk: string): boolean;
  /** Bytes accepted by write() and not yet flushed to the socket. */
  bufferedBytes(): number;
  onDrain(cb: () => void): void;
  onClose(cb: () => void): void;
  end(): void;
}
```

**G5 — §7.1, §7.2 rules made explicit.** (a) A request with a non-empty body must carry `Content-Type: application/json` (else 400 `COMMON_VALIDATION_FAILED`, `details.reason = 'CONTENT_TYPE'`); a body or `q` that is not a JSON object is 400 `COMMON_VALIDATION_FAILED` with `details.reason = 'NOT_A_JSON_OBJECT'`; a body above `GATEWAY_BODY_LIMIT_BYTES` is 413 `GATEWAY_PAYLOAD_TOO_LARGE`. (b) An `Idempotency-Key` sent on `/api/auth/*` must also be a UUIDv7. (c) With `GATEWAY_CF_ACCESS_REQUIRED=false` (refused when `NODE_ENV=production`, D126) the Access step is skipped and `gateway.access` is `up` with detail `NOT_REQUIRED`. (d) `POST` / `PUT` / `PATCH` / `DELETE` on a path that is neither `/api/…` nor a route is 404 `GATEWAY_ROUTE_NOT_FOUND`; `GET` / `HEAD` of such a path is a console static file (`index.html` fallback; `/assets/*` with `Cache-Control: public, max-age=31536000, immutable`, `index.html` with `no-cache`). (e) The gateway's Prometheus metrics are `jeeta_gateway_http_requests_total{method,route,status}` (`route` = the matched `HTTP_ROUTES` path template such as `/api/monitor/incidents/:incidentId/ack`, or `unmatched`; never a raw path, so ids never become label values) and `jeeta_gateway_sse_clients`. (f) The Access certificates are refreshed hourly **and** at once when an assertion names a `kid` that is not loaded (a Cloudflare key rotation), at most once per 60 s. (g) Once the shutdown has begun (stop-intake), `GET /api/stream` answers 503 `GATEWAY_STREAM_LIMIT`, so no stream holds the shutdown open. (h) The console's retry of §7.1 step 9: a command answered `COMMON_TIMEOUT` (504) or whose connection was lost is resent with the same `Idempotency-Key` after 1 s and 3 s; if its outcome is still unknown the key is reused for the next identical request (same subject, URL and body) for 10 minutes.

**G6 — §9.5 compose: the `cloudflared` row.** `cloudflared`: image as G1 by digest, `user: "65532:65532"`, `read_only: true`, `init: true`, `restart: unless-stopped`, `command: ["tunnel", "--metrics", "0.0.0.0:20241", "run", "--token-file", "/run/secrets/tunnel_token"]`, secret `cloudflared_tunnel_token` → `/run/secrets/tunnel_token` (host file `/etc/jeeta/secrets/cloudflared/tunnel_token`, owner 65532, mode 0400), no published port, healthcheck `["CMD", "cloudflared", "tunnel", "--metrics", "127.0.0.1:20241", "ready"]`, `depends_on: { gateway: { condition: service_started } }`, `json-file` 5 × 20 MB. The tunnel's public hostname is routed (in the Cloudflare dashboard) to `http://gateway:4100`.

**G7 — §3.9 / §11 b.2 architecture wiring for the console.** The root `arch` script covers `console` (`depcruise libs services tools tests deploy console --config .dependency-cruiser.cjs`, the final form of contracts §3.9 / §11 b.2: `tests deploy` from plan 01c X12, `console` from this plan) and `.dependency-cruiser.cjs` carries the rule `console-contracts-only` of §3.9; the root ESLint config ignores `console/**` (the console is type-checked by its own `tsc -p console/tsconfig.json --noEmit`, tested by Vitest, and guarded by the architecture rules 11 and 13; the copied v1 kit was written for v1's lint rules). `tools/console-e2e` (package `@jeeta/console-e2e`, scripts `typecheck` and `e2e`, deliberately no `test`) may import `@jeeta/test-kit`, `@jeeta/contracts`, `@jeeta/kernel` and spawns the built `auth`, `monitor` and `gateway` processes (no import of their code: rule `console-e2e-no-service-code`); ESLint ignores `tools/console-e2e/**` too (its own `tsc` checks it). Its `e2e/**` may import `node:child_process` (contracts §3.9 single-import-site row, D306: it spawns the built stack), so the `child_process` row of `tools/arch/src/rules/import-sites.ts` lists `tools/console-e2e/e2e` (plan 01c's `importSiteRows` already carries it, beside plan 09's `tools/email-e2e/src`; Task 23 only checks it and adds it on an older row that lacks it). It also uses the catalog's `pg` (§11 b.1, `pg` 8.23.1 / `@types/pg` 8.23.1) for one admin statement per spawned service: the built services bind Prisma to `public` (§9.2, D82: production passes no schema), so the smoke gives `auth` and `monitor` one database each (`e2e_auth`, `e2e_monitor`) migrated in its `public` schema, never a per-suite schema URL. Merged form of the §3.9 `tools/console-e2e/**` row's "may import" cell: `@jeeta/test-kit`, `@jeeta/contracts`, `@jeeta/kernel`, `@playwright/test`, `pg`; it spawns the built `auth`, `monitor` and `gateway` processes and the services' own Prisma CLI (`migrate deploy`).

**G8 — §6.1 risk acceptance: where the statement lives.** The Turkish statement the operator accepts for `META_TERMS_PHONE_CHANNELS` (version `RISK_STATEMENT_VERSIONS.META_TERMS_PHONE_CHANNELS` = `2026-10-02`) is the constant `META_RISK_STATEMENT_TR` of `v2/console/src/setup/meta-risk-statement.ts`; `statementSha256` is the lower-case hex SHA-256 of its UTF-8 bytes (WebCrypto). A change of the text needs a new statement version.


## Spec problems

Disagreements found while planning, and how this plan resolves each (referenced as "spec problem N"):

1. Spec §7.8 says the v1 kit is copied as "37 bileşen değişmeden + 4 küçük düzenlemeyle", but v1's `Breadcrumbs.tsx` writes `<a href={item.href}>`, which §13.2 rule 11 forbids outside `SafeLink`. Task 17 copies 36 files unchanged and edits 5 (Breadcrumbs renders through `SafeLink`).
2. Contracts §6.7(f) asks `gateway.bus` for `busReconnects` and `readOnlyMode`, which `registerStandardChecks` (§3.5) cannot produce: G3.
3. The CSP of spec §7.7 (`default-src 'self'`, no `style-src`) refuses `<style>` elements inserted at run time. sonner inserts one on import, so `Toast` leaves the barrel and the bundle (Task 17). Radix Dialog's scroll lock (react-remove-scroll) inserts one when a dialog opens: the browser refuses it, the dialog works, and only the page behind it stays scrollable (seen in Chromium through the HTTPS front, 2026-10-03). zod 4's `new Function` probe is a third refusal, avoided with `z.config({ jitless: true })` (Task 22).
4. Contracts §1.2 allows "exactly two" cross-process clock comparisons, but the revocation set compares auth's `revokedAt` and the token's `iat` with the gateway's wall clock: G2.
5. Plan 01a (A8) says plan 01c adds `console` to the `arch` script; plan 01c (X12) says plan 04 adds it when `v2/console/` exists. Task 17 adds it, and adds `console-contracts-only` only if it is missing.
6. Auth renders the TOTP QR code as SVG text (D41), but the CSP forbids `data:` / `blob:` images and rule 11 forbids `dangerouslySetInnerHTML`. `ServerSvg` (Task 20) parses the SVG and rebuilds it from an allow-list of 4 elements and 10 attributes.
7. `HTTP_ROUTES` is typed `ReadonlyArray<HttpRoute>`, so the console cannot read a route's path parameters or subject at the type level. The console's input type is derived from `RPC` minus `InjectedField`, and path parameters are checked at run time (Task 18).
8. Contracts §7.5 defines "auth unreachable" by `BUS_UNAVAILABLE` only; a `COMMON_TIMEOUT` from auth therefore keeps the session as it is and does not open the read-only window (Tasks 7, 18).
9. `PortView` and `ProbeStatusView` carry a `CheckState` but no `tone` (unlike `CheckView`), so the console maps `up/down/unknown` to `green/red/grey`, the base of the monitor's rule (contracts §6.6 "Tone"); `yellow` cannot appear there. Adding `tone` to both views would remove the mapping (Task 21).
10. Contracts §3.7 has `KvJwksSource(bus: MessageBus)` while plan 01a (A3) names the reader `JwksKvReader`; they are compatible (the gateway passes its bus).
11. Spec §7.8 asks for an age label "fed from one clock" and also says the browser makes no tick. This plan reads it as follows: labels draw the monitor's `ageMs` and change together on the monitor's 1 Hz tick; the console has no per-label timer and computes no age (Task 20).
12. PLAN-RULES 18 asks for a split above roughly 6,000 lines, but the workflow reads exactly one file at this path (and plans 05 and 09 cite it). The plan stays one file: Tasks 1–16 are the gateway, Tasks 17–24 the console, the smoke and the verification.
13. Spec §6.4 and §7.8 say a code is never printed raw, but contracts §2.5 leaves a check's `detail` an open "short machine text or code" and §6.6 types `IncidentView.recoveries[].action` as `z.string()`: there is no catalogue the console could translate completely. Task 21 names the codes that contracts §3.5, §6.6 and §6.7(f) define and shows any other as "tanınmayan ayrıntı kodu" (the code only in `data-code`). Suggest a `CHECK_DETAIL_CODES` table in `@jeeta/contracts` that every reporter's codes must come from.
14. Contracts §7.1 says the Access certificates are "refreshed hourly", which would refuse every request for up to an hour after Cloudflare rotates its signing key. Task 12 also re-reads them at once when an assertion names an unknown `kid` (at most once a minute).
15. Contracts §7.1 step 9 says the console retries a `COMMON_TIMEOUT` with the same `Idempotency-Key` but gives no schedule, and every operator command has `retryBudgetMs: 0` (§5.8), so nobody else retries. Task 18 resends after 1 s and 3 s, then keeps the key for 10 minutes for the operator's next identical click.

---


## File map

| File | Responsibility |
|---|---|
| `v2/services/gateway/package.json`, `tsconfig.json`, `tsconfig.build.json`, `jest.config.cjs`, `jest.contract.config.cjs` | the `@jeeta/gateway` package (unit + component lane, contract lane) |
| `v2/services/gateway/src/composition/config.ts` | `GatewayEnvSchema` (contracts §6.7(a) verbatim) + `loadGatewayConfig` (refuses Access off in production) |
| `v2/services/gateway/test/gateway-boundaries.spec.ts` | the gateway's own fitness test: no DB, no secret, one importer of `@jeeta/auth-client` and of `@nestjs/*`, env template parity |
| `v2/services/gateway/src/domain/route-match.ts` | `matchRoute(routes, method, path)` over `HTTP_ROUTES` |
| `v2/services/gateway/src/domain/request-data.ts` | `buildRequestData` (§7.1 step 6: `q` / body + path params + injected fields, collision refusal) |
| `v2/services/gateway/src/domain/csrf.ts` | the CSRF triple (§7.2) |
| `v2/services/gateway/src/domain/cookies.ts` | `Set-Cookie` strings for set / replace / clear (§7.2) |
| `v2/services/gateway/src/domain/edge-policy.ts` | security headers, Access-exempt paths, static-path normalisation, content types |
| `v2/services/gateway/src/domain/revocation-set.ts` | `REVOCATION_LOOKBACK_MS`, `createRevocationSet` (§6.7(d), G2) |
| `v2/services/gateway/src/domain/sse-ring.ts` | `createSseRing` (§6.7(e)), `formatSseFrame`, `SSE_PREAMBLE`, `SSE_KEEPALIVE`, `bootIdOf`, `seqOfId` |
| `v2/services/gateway/src/domain/read-only.ts` | `decideAccess` — the read-only window rule of §7.5 |
| `v2/services/gateway/src/application/ports/*.port.ts` | the ports of §6.7(e) + `SseConnection` (G4) |
| `v2/services/gateway/src/application/http-types.ts` | `ApiRequest`, `ApiResponse`, `gwError`, `errorResponse` |
| `v2/services/gateway/src/application/auth-reachability.ts` | "auth unreachable" (D123) |
| `v2/services/gateway/src/application/authenticate.ts` | access-cookie verification + tenant + revocation + read-only decision |
| `v2/services/gateway/src/application/request-pipeline.ts` | `RequestPipeline.handle()` — §7.1 steps 2–9 and every `respond` mode of §7.3 |
| `v2/services/gateway/src/application/revocation-tracker.ts` | start query (paged, retried), `gateway--auth` events, stream closing on revocation |
| `v2/services/gateway/src/application/sse-client.ts` | one stream client: seq-ordered writes, health slot (last state wins), byte budget, keepalive |
| `v2/services/gateway/src/application/stream-hub.ts` | `StreamHub`: clients, snapshot assembly, resume, live/HTTP source switch, closing rules |
| `v2/services/gateway/src/application/frame-builder.ts` | `gateway--conversation` / `gateway--phone` events → coalesced queries → frames |
| `v2/services/gateway/test/fakes/*.fake.ts` | in-memory fakes of every port |
| `v2/services/gateway/src/adapters/outbound/auth/token-verifier.adapter.ts` | `AccessTokenVerifier` over `@jeeta/auth-client` |
| `v2/services/gateway/src/adapters/outbound/access/cloudflare-access.adapter.ts` | `AccessAssertionVerifier`: RS256 assertion, certificates fetched and refreshed hourly |
| `v2/services/gateway/src/adapters/outbound/monitor/sse-parser.ts`, `monitor-http.adapter.ts` | `MonitorHttp` over `GET /snapshot` and `GET /snapshot/stream` |
| `v2/services/gateway/src/adapters/outbound/bus/bus-feeds.adapter.ts` | `LiveFeed`, `EventFeed`, `BusStatusSource` over `MessageBus` |
| `v2/services/gateway/src/adapters/inbound/http/edge.middleware.ts`, `static-files.ts`, `read-body.ts` | request id, security headers, Access step, static console files, 404 |
| `v2/services/gateway/src/adapters/inbound/http/api.controller.ts`, `stream.controller.ts`, `express-sse-connection.ts`, `http.module.ts` | the NestJS edge: one generic route handler, the SSE endpoint |
| `v2/services/gateway/src/composition/checks.ts`, `wiring.ts`, `app.module.ts`, `main.ts` | heartbeat checks, `configureGatewayApp`, process entry |
| `v2/services/gateway/test/support/*.ts`, `test/component/gateway.component.spec.ts` | the whole gateway over real HTTP with scripted auth/monitor on `InMemoryBus` |
| `v2/services/gateway/test/nats-feeds.contract.spec.ts` | the gateway's NATS user against a real server |
| `v2/services/gateway/Dockerfile` | `runtime` image with the console's static files |
| `v2/deploy/compose/compose.yaml` (modify) | services `gateway`, `cloudflared`; secrets; volume `gateway-jwks` |
| `v2/deploy/env/gateway.env.example` | env template (fitness rule 10) |
| `v2/docs/runbooks/console-access.md` | tunnel + Cloudflare Access set-up and the owner's manual checks |
| `v2/console/package.json`, `tsconfig.json`, `vite.config.ts`, `postcss.config.js`, `tailwind.config.js`, `index.html`, `public/theme-init.js` | the console package and toolchain |
| `v2/console/src/components/ui/**`, `src/index.css`, `src/lib/theme.ts`, `src/store/themeStore.ts`, `src/components/theme/ThemeProvider.tsx`, `src/test/setup.ts` | the copied v1 design system (36 unchanged, 5 edited) |
| `v2/console/src/core/{safe-href,uuid,error-text,format,state-tone,zod-config}.ts` | pure console rules: `safeHref` (Task 17), UUIDv7 keys and error sentences (Task 18), time and age formats (Task 20), state → tone for rows without a tone (Task 21), zod without its eval probe (Task 22) |
| `v2/console/src/components/{SafeLink,StatusPill,AgeLabel,ServerSvg}.tsx` | the new kit pieces (Tasks 17, 20) |
| `v2/console/src/api/{http-client,session,step-up}.ts` | `HTTP_ROUTES`-driven client (same-key resend on an unknown outcome), single-flight session refresh, step-up coordination (Task 18) |
| `v2/console/src/stream/{stream-client,live-store}.ts`, `src/test/fixtures.ts` | native `EventSource` client with resume and watchdog; per-key newest-`at` store; synthetic test data checked against the schemas (Task 19) |
| `v2/console/src/login/{LoginScreen,StepUpDialog}.tsx` | password → TOTP or backup code, first enrolment, the step-up dialog (Task 20) |
| `v2/console/src/board/{BoardScreen,panels,MaintenancePanel}.tsx`, `labels.ts`, `use-action.ts` | Canlı pano and its actions (Task 21) |
| `v2/console/src/setup/{SetupScreen,AlertChannelsSection,OperatorSection,RiskSection,BackupCodesScreen}.tsx`, `meta-risk-statement.ts` | Kurulum: alert channels + test, operator 2FA and password (new backup codes shown by the shell past the revocation), Meta risk acceptance (Task 22) |
| `v2/console/src/shell/{App,AppShell}.tsx`, `services.ts`, `router.ts`, `use-external.ts`; `src/main.tsx` (modify) | the services, boot, navigation and the header with the stream's state (Task 22) |
| `v2/tools/console-e2e/{package.json,tsconfig.json,playwright.config.ts}`, `e2e/{global-setup,smoke.spec,totp.spec}.ts`, `e2e/support/{stack,https,totp,operator}.ts` | Playwright smoke against real NATS, PostgreSQL, `auth`, `monitor`, `gateway` (Task 23) |
| `v2/pnpm-workspace.yaml`, `v2/package.json`, `v2/tsconfig.json`, `v2/tsconfig.build.json`, `v2/.dependency-cruiser.cjs`, `v2/eslint.config.mjs`, `v2/tools/check-catalog.cjs` (modify) | catalog pins, workspace globs, solution references, arch + lint wiring for the console and the smoke (Tasks 1, 17, 23) |
| `.github/workflows/v2-ci.yml` (modify) | the `console` lane (unit + Playwright) |
| `docs/v2/contracts.md` (modify, Task 24) | G1 pins into §11 |

### Task 1: Gateway package, environment schema and boundary test

The `@jeeta/gateway` package with the proven per-package shape (contracts §11 b.3–b.5), its environment schema exactly as contracts §6.7(a), the env template of fitness rule 10, and the gateway's own boundary test: spec §6.3 and §10.1 say the gateway holds no database and no secret, because compromising it is compromising the operator.

**Files:**
- Create: `v2/services/gateway/package.json`, `v2/services/gateway/tsconfig.json`, `v2/services/gateway/tsconfig.build.json`, `v2/services/gateway/jest.config.cjs`, `v2/services/gateway/jest.contract.config.cjs`, `v2/services/gateway/src/composition/config.ts`, `v2/deploy/env/gateway.env.example`
- Modify: `v2/tsconfig.json`, `v2/tsconfig.build.json`
- Test: `v2/services/gateway/test/gateway-boundaries.spec.ts`

**Interfaces:**
- Consumes: `BaseEnvSchema`, `TokenVerifyEnvSchema`, `loadConfig` from plan 01b — `v2/libs/platform/src/index.ts` (contracts §3.5); `walkFiles(root, opts?): string[]`, `importsOf(file): Array<{ specifier: string; typeOnly: boolean }>` from plan 01c — `v2/libs/test-kit/src/index.ts` (contracts §3.8).
- Produces: `GatewayEnvSchema`, `type GatewayEnv`, `loadGatewayConfig(env?: Record<string, string | undefined>): GatewayEnv` in `v2/services/gateway/src/composition/config.ts`; the package `@jeeta/gateway` with scripts `test` (unit + component lane) and `test:contract`.

- [ ] **Step 1: Write the failing test**

`v2/services/gateway/package.json`:

```json
{
  "name": "@jeeta/gateway",
  "version": "0.0.0",
  "private": true,
  "main": "./dist/composition/main.js",
  "files": ["dist"],
  "scripts": {
    "start": "node dist/composition/main.js",
    "test": "jest --config jest.config.cjs",
    "test:contract": "jest --config jest.contract.config.cjs --runInBand"
  },
  "dependencies": {
    "@jeeta/auth-client": "workspace:*",
    "@jeeta/bus": "workspace:*",
    "@jeeta/bus-nats": "workspace:*",
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*",
    "@jeeta/platform": "workspace:*",
    "@nestjs/common": "catalog:",
    "@nestjs/core": "catalog:",
    "@nestjs/platform-express": "catalog:",
    "jose": "catalog:",
    "reflect-metadata": "catalog:",
    "rxjs": "catalog:",
    "zod": "catalog:"
  },
  "devDependencies": {
    "@jeeta/test-kit": "workspace:*"
  }
}
```

`v2/services/gateway/tsconfig.json`:

```json
{
  "extends": "../../tsconfig.base.json",
  "compilerOptions": {
    "noEmit": true,
    "tsBuildInfoFile": "../../.tsbuild/gateway.tsbuildinfo",
    "types": ["node", "jest"],
    "experimentalDecorators": true,
    "emitDecoratorMetadata": true
  },
  "include": ["src/**/*.ts", "test/**/*.ts"],
  "references": [
    { "path": "../../libs/kernel/tsconfig.build.json" },
    { "path": "../../libs/contracts/tsconfig.build.json" },
    { "path": "../../libs/bus/tsconfig.build.json" },
    { "path": "../../libs/bus-nats/tsconfig.build.json" },
    { "path": "../../libs/platform/tsconfig.build.json" },
    { "path": "../../libs/auth-client/tsconfig.build.json" },
    { "path": "../../libs/test-kit/tsconfig.build.json" }
  ]
}
```

`v2/services/gateway/tsconfig.build.json`:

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
    { "path": "../../libs/platform/tsconfig.build.json" },
    { "path": "../../libs/auth-client/tsconfig.build.json" }
  ]
}
```

`v2/services/gateway/jest.config.cjs` (unit layer plus the component test: no infrastructure needed):

```js
/** Unit + component layer: domain, application with fakes, adapters against local HTTP servers. No Docker. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'gateway:unit',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts', '<rootDir>/test/**/*.spec.ts'],
  testPathIgnorePatterns: ['/node_modules/', '\\.contract\\.spec\\.ts$'],
  testTimeout: 20_000,
};
```

`v2/services/gateway/jest.contract.config.cjs`:

```js
/** Contract layer: a real NATS server (Docker). Fails, never skips, when Docker is missing (spec §13.1). */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'gateway:contract',
  rootDir: __dirname,
  testMatch: ['<rootDir>/test/**/*.contract.spec.ts'],
  testTimeout: 90_000,
};
```

In `v2/tsconfig.json` add `{ "path": "services/gateway" }` to `references`; in `v2/tsconfig.build.json` add `{ "path": "services/gateway/tsconfig.build.json" }`.

`v2/services/gateway/test/gateway-boundaries.spec.ts`:

```ts
import { readFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import { importsOf, walkFiles } from '@jeeta/test-kit';
import { GatewayEnvSchema, loadGatewayConfig } from '../src/composition/config';

const root = join(__dirname, '..');
const sources = walkFiles(join(root, 'src'), { extensions: ['.ts'] }).filter((f) => !f.endsWith('.spec.ts'));
const importersOf = (re: RegExp): string[] =>
  sources.filter((f) => importsOf(f).some((i) => re.test(i.specifier))).map((f) => relative(root, f).split('\\').join('/')).sort();

function parseEnvFile(text: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const line of text.split('\n')) {
    const t = line.trim();
    if (t === '' || t.startsWith('#')) continue;
    const eq = t.indexOf('=');
    out[t.slice(0, eq)] = t.slice(eq + 1);
  }
  return out;
}

describe('gateway boundaries (spec §6.3, §10.1: gateway compromise is operator compromise, so it holds nothing else)', () => {
  it('has no database client, persistence port, secret box or v1 import', () => {
    expect(importersOf(/^(@prisma\/|pg$|@jeeta\/persistence|@jeeta\/crypto)/)).toEqual([]);
    expect(importersOf(/(^|\/)(backend|frontend|desktop)\//)).toEqual([]);
    const pkg = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8')) as {
      dependencies: Record<string, string>; devDependencies: Record<string, string>;
    };
    const deps = Object.keys({ ...pkg.dependencies, ...pkg.devDependencies });
    expect(deps.filter((d) => /prisma|^pg$|persistence|crypto/.test(d))).toEqual([]);
  });

  it('reads exactly one secret file: its own NATS nkey seed (D61)', () => {
    expect(Object.keys(GatewayEnvSchema.shape).filter((k) => k.endsWith('_FILE'))).toEqual(['NATS_NKEY_SEED_FILE']);
  });

  it('verifies operator tokens only in its auth adapter and the composition root (spec §6.3)', () => {
    for (const f of importersOf(/^@jeeta\/auth-client$/)) {
      expect(f).toMatch(/^src\/(adapters\/outbound\/auth\/|composition\/)/);
    }
  });

  it('keeps NestJS and the NATS adapter at the edge (spec §6.1)', () => {
    for (const f of importersOf(/^@nestjs\//)) expect(f).toMatch(/^src\/(adapters|composition)\//);
    for (const f of importersOf(/^@jeeta\/bus-nats$/)) expect(f).toMatch(/^src\/composition\//);
  });

  it('the env template lists exactly the schema keys minus the compose-set secret file, and parses (rule 10)', () => {
    const template = parseEnvFile(readFileSync(join(root, '../../deploy/env/gateway.env.example'), 'utf8'));
    const schemaKeys = Object.keys(GatewayEnvSchema.shape).filter((k) => k !== 'NATS_NKEY_SEED_FILE').sort();
    expect(Object.keys(template).sort()).toEqual(schemaKeys);
    const cfg = loadGatewayConfig({ ...template, NATS_NKEY_SEED_FILE: '/run/secrets/nats_seed' });
    expect(cfg.HTTP_PORT).toBe(4100);
    expect(cfg.GATEWAY_CF_ACCESS_REQUIRED).toBe(true);
  });

  it('refuses GATEWAY_CF_ACCESS_REQUIRED=false in production (D126) and accepts it in test', () => {
    const base = parseEnvFile(readFileSync(join(root, '../../deploy/env/gateway.env.example'), 'utf8'));
    const env = { ...base, NATS_NKEY_SEED_FILE: '/run/secrets/nats_seed', GATEWAY_CF_ACCESS_REQUIRED: 'false' };
    expect(() => loadGatewayConfig({ ...env, NODE_ENV: 'production' })).toThrow('GATEWAY_CF_ACCESS_REQUIRED=false is refused');
    expect(loadGatewayConfig({ ...env, NODE_ENV: 'test' }).GATEWAY_CF_ACCESS_REQUIRED).toBe(false);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm install && pnpm --filter @jeeta/gateway test -- test/gateway-boundaries.spec.ts`
Expected: FAIL — `Cannot find module '../src/composition/config' from 'test/gateway-boundaries.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/gateway/src/composition/config.ts` (the schema is contracts §6.7(a) verbatim; the production refusal is D126):

```ts
// v2/services/gateway/src/composition/config.ts
import { z } from 'zod';
import { BaseEnvSchema, TokenVerifyEnvSchema, loadConfig } from '@jeeta/platform';

export const GatewayEnvSchema = z.object({
  ...BaseEnvSchema.shape,
  ...TokenVerifyEnvSchema.shape,                                 // AUTH_JWT_ISSUER / AUTH_JWT_AUDIENCE the access token must carry
  HTTP_PORT: z.coerce.number().int().default(4100),
  GATEWAY_PUBLIC_ORIGIN: z.url().regex(/^https:\/\/[^/]+$/),     // exact console origin, no path: the Origin check of §7.2
  GATEWAY_CONSOLE_DIR: z.string().min(1).default('/app/console'),
  GATEWAY_JWKS_CACHE_FILE: z.string().min(1).default('/var/lib/jeeta-gateway/jwks.json'), // KvJwksSource cacheFile (§3.7); a volume
  GATEWAY_CF_ACCESS_TEAM_DOMAIN: z.string().regex(/^[a-z0-9-]+\.cloudflareaccess\.com$/),
  GATEWAY_CF_ACCESS_AUD: z.string().min(16).max(128),            // the Access application's AUD tag
  GATEWAY_CF_ACCESS_REQUIRED: z.stringbool().default(true),      // false only for local dev/tests; refused when NODE_ENV=production
  GATEWAY_MONITOR_HTTP_URL: z.url().default('http://monitor:4160'), // spec §7.6 HTTP exception: snapshot while the bus is down
  GATEWAY_BODY_LIMIT_BYTES: z.coerce.number().int().min(1024).max(4194304).default(1048576),
  GATEWAY_SSE_MAX_CLIENTS: z.coerce.number().int().min(1).max(100).default(20),
  GATEWAY_SSE_MAX_BUFFERED_BYTES: z.coerce.number().int().min(65536).max(16777216).default(1048576),
  GATEWAY_SSE_KEEPALIVE_MS: z.coerce.number().int().min(5000).max(60000).default(15000),
  GATEWAY_READONLY_MAX_MS: z.coerce.number().int().min(0).max(3600000).default(3600000),  // spec §7.7: up to 60 min
});
export type GatewayEnv = z.output<typeof GatewayEnvSchema>;

/** The only reader of the environment (spec §6.1). D126: the second identity gate cannot be switched off in production. */
export function loadGatewayConfig(env?: Record<string, string | undefined>): GatewayEnv {
  const config = loadConfig(GatewayEnvSchema, env);
  if (config.NODE_ENV === 'production' && !config.GATEWAY_CF_ACCESS_REQUIRED) {
    throw new Error('GATEWAY_CF_ACCESS_REQUIRED=false is refused when NODE_ENV=production (contracts D126)');
  }
  return config;
}
```

`v2/deploy/env/gateway.env.example` (every key of `GatewayEnvSchema` except `NATS_NKEY_SEED_FILE`, which compose sets in `environment:`; the three owner values are placeholders the machine runbook replaces):

```dotenv
NODE_ENV=production
LOG_LEVEL=info
APP_VERSION=0.0.0-dev
SERVICE_INSTANCE=gateway
TENANT_ID=01900000-0000-7000-8000-000000000001
HTTP_HOST=0.0.0.0
NATS_URL=nats://nats:4222
AUTH_JWT_ISSUER=jeeta-v2-auth
AUTH_JWT_AUDIENCE=jeeta-v2
HTTP_PORT=4100
GATEWAY_PUBLIC_ORIGIN=https://console.example.com
GATEWAY_CONSOLE_DIR=/app/console
GATEWAY_JWKS_CACHE_FILE=/var/lib/jeeta-gateway/jwks.json
GATEWAY_CF_ACCESS_TEAM_DOMAIN=example-team.cloudflareaccess.com
GATEWAY_CF_ACCESS_AUD=replace-with-the-access-application-aud-tag
GATEWAY_CF_ACCESS_REQUIRED=true
GATEWAY_MONITOR_HTTP_URL=http://monitor:4160
GATEWAY_BODY_LIMIT_BYTES=1048576
GATEWAY_SSE_MAX_CLIENTS=20
GATEWAY_SSE_MAX_BUFFERED_BYTES=1048576
GATEWAY_SSE_KEEPALIVE_MS=15000
GATEWAY_READONLY_MAX_MS=3600000
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/gateway test -- test/gateway-boundaries.spec.ts && pnpm typecheck`
Expected: PASS — `Tests: 6 passed, 6 total`; `pnpm typecheck` exits 0.

- [ ] **Step 5: Commit**

```bash
cd ..   # commits run from the repository root
git switch feat/v2-04-gateway-console 2>/dev/null || git switch -c feat/v2-04-gateway-console   # never commit on main
git add v2/services/gateway v2/deploy/env/gateway.env.example v2/tsconfig.json v2/tsconfig.build.json v2/pnpm-lock.yaml
git commit -m "feat(v2-gateway): add the gateway package, its environment schema and boundary test"
cd v2
```

### Task 2: Route matching and request data (contracts §7.1 steps 2 and 6)

`HTTP_ROUTES` is the single source (D120): one generic handler answers every row. Matching is exact per segment; a `:name` segment fills the request field of the same name. Request data is the `q` parameter (GET) or the JSON body (other methods), plus path parameters and the injected fields; a client that sends a path-parameter or injected key itself is refused, so it can never choose `sessionId` or `refreshToken`.

**Files:**
- Create: `v2/services/gateway/src/domain/route-match.ts`, `v2/services/gateway/src/domain/request-data.ts`
- Test: `v2/services/gateway/src/domain/route-match.spec.ts`, `v2/services/gateway/src/domain/request-data.spec.ts`

**Interfaces:**
- Consumes: `HTTP_ROUTES`, `type HttpRoute`, `type InjectedField` from plan 01a — `v2/libs/contracts/src/http/routes.ts` (contracts §7.3).
- Produces: `interface RouteMatch { route: HttpRoute; params: Record<string, string> }`, `matchRoute(routes: ReadonlyArray<HttpRoute>, method: string, path: string): RouteMatch | null`; `interface InjectedValues { sessionId: string | null; userAgent: string | null; refreshToken: string | null }`, `type DataRefusal = 'NOT_A_JSON_OBJECT' | 'CONTENT_TYPE' | 'RESERVED_KEY'`, `buildRequestData(input: BuildRequestDataInput): { ok: true; data: Record<string, unknown> } | { ok: false; reason: DataRefusal; key: string | null }`, `readSourceObject(method: string, query: string | null, body: string | null, contentType: string | undefined): { ok: true; value: Record<string, unknown> } | { ok: false; reason: DataRefusal; key: null }`, `USER_AGENT_MAX = 400`, `cutUserAgent(ua: string | undefined): string | null`.

- [ ] **Step 1: Write the failing tests**

`v2/services/gateway/src/domain/route-match.spec.ts`:

```ts
import { HTTP_ROUTES } from '@jeeta/contracts';
import { matchRoute } from './route-match';

const ID = '01900000-0000-7000-8000-0000000000aa';

describe('matchRoute (contracts §7.1 step 2, §7.3)', () => {
  it('matches a static path and fills path parameters, decoded', () => {
    expect(matchRoute(HTTP_ROUTES, 'POST', '/api/auth/login')?.route.subject).toBe('v2.auth.cmd.login');
    const m = matchRoute(HTTP_ROUTES, 'POST', `/api/conversations/${ID}/send`);
    expect(m?.route.subject).toBe('v2.conversation.cmd.operator-send');
    expect(m?.params).toEqual({ conversationId: ID });
    expect(matchRoute(HTTP_ROUTES, 'GET', '/api/phone/evidence/a%20b')?.params).toEqual({ evidenceId: 'a b' });
  });

  it('requires the method, the segment count and every literal segment to match', () => {
    expect(matchRoute(HTTP_ROUTES, 'GET', '/api/auth/login')).toBeNull();
    expect(matchRoute(HTTP_ROUTES, 'POST', '/api/auth/login/')).toBeNull();
    expect(matchRoute(HTTP_ROUTES, 'POST', `/api/conversations/${ID}/sendx`)).toBeNull();
    expect(matchRoute(HTTP_ROUTES, 'POST', '/api/conversations//send')).toBeNull();
    expect(matchRoute(HTTP_ROUTES, 'GET', '/api/stream')).toBeNull();          // the stream is not a table row
    expect(matchRoute(HTTP_ROUTES, 'GET', '/api/phone/evidence/%E0%A4%A')).toBeNull(); // undecodable → no match
  });

  it('every row of HTTP_ROUTES is reachable: no row shadows another', () => {
    for (const route of HTTP_ROUTES) {
      const path = route.path.replace(/:[A-Za-z]+/g, ID);
      expect([route.method, route.path, matchRoute(HTTP_ROUTES, route.method, path)?.route]).toEqual([route.method, route.path, route]);
    }
  });
});
```

`v2/services/gateway/src/domain/request-data.spec.ts`:

```ts
import { HTTP_ROUTES, type HttpRoute } from '@jeeta/contracts';
import { buildRequestData, cutUserAgent, readSourceObject } from './request-data';

const route = (subject: string): HttpRoute => {
  const r = HTTP_ROUTES.find((x) => x.subject === subject);
  if (!r) throw new Error(subject);
  return r;
};
const none = { sessionId: null, userAgent: null, refreshToken: null };
const SID = '01900000-0000-7000-8000-000000000003';

describe('readSourceObject (contracts §7.1 step 6, G5)', () => {
  it('GET reads the q parameter as JSON; absent is {}', () => {
    expect(readSourceObject('GET', '{"limit":5}', null, undefined)).toEqual({ ok: true, value: { limit: 5 } });
    expect(readSourceObject('GET', null, 'ignored', undefined)).toEqual({ ok: true, value: {} });
  });
  it('other methods read the JSON body; empty is {}; it must be application/json and an object', () => {
    expect(readSourceObject('POST', null, '{"a":1}', 'application/json; charset=utf-8')).toEqual({ ok: true, value: { a: 1 } });
    expect(readSourceObject('POST', null, '', undefined)).toEqual({ ok: true, value: {} });
    expect(readSourceObject('POST', null, null, undefined)).toEqual({ ok: true, value: {} });
    expect(readSourceObject('POST', null, '{"a":1}', 'text/plain')).toEqual({ ok: false, reason: 'CONTENT_TYPE', key: null });
    for (const bad of ['[1]', 'null', '"x"', '{', '3']) {
      expect(readSourceObject('POST', null, bad, 'application/json')).toEqual({ ok: false, reason: 'NOT_A_JSON_OBJECT', key: null });
    }
    expect(readSourceObject('GET', '[]', null, undefined)).toEqual({ ok: false, reason: 'NOT_A_JSON_OBJECT', key: null });
  });
});

describe('buildRequestData (contracts §7.1 step 6, D119)', () => {
  it('adds path parameters and only the injected fields the route names', () => {
    const r = buildRequestData({
      route: route('v2.auth.cmd.refresh'), params: {}, source: {},
      apply: ['refreshToken', 'userAgent'], injected: { sessionId: SID, userAgent: 'UA', refreshToken: 'rt' },
    });
    expect(r).toEqual({ ok: true, data: { refreshToken: 'rt', userAgent: 'UA' } });
    const s = buildRequestData({
      route: route('v2.conversation.cmd.pause-ai'), params: { conversationId: 'c1' }, source: {}, apply: [], injected: none,
    });
    expect(s).toEqual({ ok: true, data: { conversationId: 'c1' } });
  });

  it('refuses a client value for a path parameter or any injected field of the route, even when not applied', () => {
    expect(buildRequestData({
      route: route('v2.conversation.cmd.pause-ai'), params: { conversationId: 'c1' }, source: { conversationId: 'c2' }, apply: [], injected: none,
    })).toEqual({ ok: false, reason: 'RESERVED_KEY', key: 'conversationId' });
    expect(buildRequestData({
      route: route('v2.auth.cmd.totp-enrol'), params: {}, source: { via: 'challenge', challengeToken: 'x', sessionId: SID }, apply: [], injected: none,
    })).toEqual({ ok: false, reason: 'RESERVED_KEY', key: 'sessionId' });
    expect(buildRequestData({
      route: route('v2.auth.cmd.logout'), params: {}, source: { refreshToken: 'stolen' }, apply: ['refreshToken', 'sessionId'], injected: none,
    })).toEqual({ ok: false, reason: 'RESERVED_KEY', key: 'refreshToken' });
  });

  it('cuts the User-Agent to 400 characters; absent or empty is null', () => {
    expect(cutUserAgent('a'.repeat(500))).toHaveLength(400);
    expect(cutUserAgent(undefined)).toBeNull();
    expect(cutUserAgent('')).toBeNull();
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/gateway test -- src/domain/route-match.spec.ts src/domain/request-data.spec.ts`
Expected: FAIL — `Cannot find module './route-match' from 'src/domain/route-match.spec.ts'` and `Cannot find module './request-data'`.

- [ ] **Step 3: Implement**

`v2/services/gateway/src/domain/route-match.ts`:

```ts
import type { HttpRoute } from '@jeeta/contracts';

export interface RouteMatch {
  route: HttpRoute;
  /** `:name` segments, URL-decoded; the request field of the same name (D119). */
  params: Record<string, string>;
}

/** Contracts §7.1 step 2: exact segment match against HTTP_ROUTES; null = 404 GATEWAY_ROUTE_NOT_FOUND. */
export function matchRoute(routes: ReadonlyArray<HttpRoute>, method: string, path: string): RouteMatch | null {
  const segments = path.split('/');
  for (const route of routes) {
    if (route.method !== method) continue;
    const pattern = route.path.split('/');
    if (pattern.length !== segments.length) continue;
    const params: Record<string, string> = {};
    let matched = true;
    for (let i = 0; i < pattern.length && matched; i += 1) {
      const p = pattern[i] ?? '';
      const s = segments[i] ?? '';
      if (p.startsWith(':')) {
        if (s === '') {
          matched = false;
          continue;
        }
        try {
          params[p.slice(1)] = decodeURIComponent(s);
        } catch {
          return null;
        }
      } else if (p !== s) {
        matched = false;
      }
    }
    if (matched) return { route, params };
  }
  return null;
}
```

`v2/services/gateway/src/domain/request-data.ts`:

```ts
import type { HttpRoute, InjectedField } from '@jeeta/contracts';

export type DataRefusal = 'NOT_A_JSON_OBJECT' | 'CONTENT_TYPE' | 'RESERVED_KEY';
export interface InjectedValues {
  sessionId: string | null;
  userAgent: string | null;
  refreshToken: string | null;
}
export interface BuildRequestDataInput {
  route: HttpRoute;
  params: Record<string, string>;
  source: Record<string, unknown>;
  /** The injected fields applied to this request (the route's list; the `via: 'challenge'` arm applies none). */
  apply: ReadonlyArray<InjectedField>;
  injected: InjectedValues;
}

export const USER_AGENT_MAX = 400;
export const cutUserAgent = (ua: string | undefined): string | null =>
  ua === undefined || ua === '' ? null : ua.slice(0, USER_AGENT_MAX);

const isPlainObject = (v: unknown): v is Record<string, unknown> =>
  typeof v === 'object' && v !== null && !Array.isArray(v);

function parseObject(text: string): Record<string, unknown> | null {
  try {
    const v: unknown = JSON.parse(text);
    return isPlainObject(v) ? v : null;
  } catch {
    return null;
  }
}

/** GET: the `q` parameter (URL-decoded JSON); other methods: the JSON body. Absent or empty = {} (contracts §7.1). */
export function readSourceObject(
  method: string,
  query: string | null,
  body: string | null,
  contentType: string | undefined,
): { ok: true; value: Record<string, unknown> } | { ok: false; reason: DataRefusal; key: null } {
  const text = method === 'GET' ? query : body;
  if (text === null || text === '') return { ok: true, value: {} };
  if (method !== 'GET' && !(contentType ?? '').toLowerCase().startsWith('application/json')) {
    return { ok: false, reason: 'CONTENT_TYPE', key: null };
  }
  const value = parseObject(text);
  return value === null ? { ok: false, reason: 'NOT_A_JSON_OBJECT', key: null } : { ok: true, value };
}

/** Source object + path parameters + injected fields; a client-supplied reserved key is refused (contracts §7.1 step 6). */
export function buildRequestData(
  input: BuildRequestDataInput,
): { ok: true; data: Record<string, unknown> } | { ok: false; reason: DataRefusal; key: string | null } {
  const reserved = [...Object.keys(input.params), ...input.route.inject];
  for (const key of reserved) {
    if (Object.prototype.hasOwnProperty.call(input.source, key)) return { ok: false, reason: 'RESERVED_KEY', key };
  }
  const data: Record<string, unknown> = { ...input.source, ...input.params };
  for (const field of input.apply) data[field] = input.injected[field];
  return { ok: true, data };
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/gateway test -- src/domain/route-match.spec.ts src/domain/request-data.spec.ts`
Expected: PASS — `Tests: 8 passed, 8 total`.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/services/gateway/src/domain/route-match.ts v2/services/gateway/src/domain/route-match.spec.ts v2/services/gateway/src/domain/request-data.ts v2/services/gateway/src/domain/request-data.spec.ts
git commit -m "feat(v2-gateway): match HTTP_ROUTES and build request data with reserved keys"
cd v2
```

### Task 3: CSRF triple, cookies and edge policy (contracts §7.1, §7.2, spec §7.7)

Pure rules the inbound adapters and the pipeline apply: the three CSRF conditions, the exact `Set-Cookie` strings of the two `__Host-` / `__Secure-` cookies, the security headers on every response, which paths skip the Access check, and the static-file path normalisation that keeps a request inside the console directory.

**Files:**
- Create: `v2/services/gateway/src/domain/csrf.ts`, `v2/services/gateway/src/domain/cookies.ts`, `v2/services/gateway/src/domain/edge-policy.ts`
- Test: `v2/services/gateway/src/domain/csrf.spec.ts`, `v2/services/gateway/src/domain/cookies.spec.ts`, `v2/services/gateway/src/domain/edge-policy.spec.ts`

**Interfaces:**
- Consumes: `ACCESS_COOKIE`, `REFRESH_COOKIE`, `REFRESH_COOKIE_PATH`, `CSRF_HEADER_VALUE` from plan 01a — `v2/libs/contracts/src/http/common.ts`.
- Produces: `isStateChanging(method: string): boolean`, `checkCsrf(input: CsrfInput): { ok: true } | { ok: false; failed: 'X_REQUESTED_WITH' | 'ORIGIN' | 'SEC_FETCH_SITE' }`; `accessCookie(token: string, expiresAtMs: number, nowMs: number, readOnlyMaxMs: number): string`, `refreshCookie(token: string, expiresAtMs: number, nowMs: number): string`, `clearAuthCookies(): string[]`; `SECURITY_HEADERS: Readonly<Record<string, string>>`, `API_CACHE_CONTROL = 'no-store'`, `ACCESS_EXEMPT_PATHS`, `isAccessExempt(path: string): boolean`, `isApiPath(path: string): boolean`, `staticRelativePath(path: string): string | null`, `contentTypeOf(file: string): string`, `cacheControlFor(file: string): string`.

- [ ] **Step 1: Write the failing tests**

`v2/services/gateway/src/domain/csrf.spec.ts`:

```ts
import { checkCsrf, isStateChanging } from './csrf';

const ORIGIN = 'https://console.example.com';
const good = { xRequestedWith: 'jeeta-console', origin: ORIGIN, secFetchSite: 'same-origin', publicOrigin: ORIGIN };

describe('CSRF triple (spec §7.7, contracts §7.2)', () => {
  it('only POST, PUT, PATCH and DELETE change state', () => {
    expect(['POST', 'PUT', 'PATCH', 'DELETE'].map(isStateChanging)).toEqual([true, true, true, true]);
    expect(['GET', 'HEAD', 'OPTIONS'].map(isStateChanging)).toEqual([false, false, false]);
  });
  it('passes only with all three conditions', () => {
    expect(checkCsrf(good)).toEqual({ ok: true });
  });
  it('fails on each missing or different condition, naming it', () => {
    expect(checkCsrf({ ...good, xRequestedWith: undefined })).toEqual({ ok: false, failed: 'X_REQUESTED_WITH' });
    expect(checkCsrf({ ...good, xRequestedWith: 'XMLHttpRequest' })).toEqual({ ok: false, failed: 'X_REQUESTED_WITH' });
    expect(checkCsrf({ ...good, origin: undefined })).toEqual({ ok: false, failed: 'ORIGIN' });
    expect(checkCsrf({ ...good, origin: 'https://console.example.com.evil.example' })).toEqual({ ok: false, failed: 'ORIGIN' });
    expect(checkCsrf({ ...good, origin: 'https://console.example.com/' })).toEqual({ ok: false, failed: 'ORIGIN' });
    expect(checkCsrf({ ...good, origin: 'null' })).toEqual({ ok: false, failed: 'ORIGIN' });
    expect(checkCsrf({ ...good, secFetchSite: 'same-site' })).toEqual({ ok: false, failed: 'SEC_FETCH_SITE' });
    expect(checkCsrf({ ...good, secFetchSite: 'cross-site' })).toEqual({ ok: false, failed: 'SEC_FETCH_SITE' });
    expect(checkCsrf({ ...good, secFetchSite: undefined })).toEqual({ ok: false, failed: 'SEC_FETCH_SITE' });
  });
});
```

`v2/services/gateway/src/domain/cookies.spec.ts`:

```ts
import { accessCookie, clearAuthCookies, refreshCookie } from './cookies';

const NOW = Date.parse('2026-10-02T12:00:00.000Z');

describe('session cookies (contracts §7.2, spec T5)', () => {
  it('access cookie: __Host- prefix, Path=/, no Domain, Max-Age = to exp + the read-only window', () => {
    const c = accessCookie('eyJ.a.b', NOW + 600_000, NOW, 3_600_000);
    expect(c).toBe('__Host-jeeta_at=eyJ.a.b; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age=4200');
    expect(c).not.toMatch(/Domain=/i);
  });
  it('refresh cookie: __Secure- prefix, Path=/api/auth, Max-Age = to the session end', () => {
    expect(refreshCookie('rt_-x', NOW + 30 * 86_400_000, NOW)).toBe(
      '__Secure-jeeta_rt=rt_-x; HttpOnly; Secure; SameSite=Strict; Path=/api/auth; Max-Age=2592000');
  });
  it('a past expiry gives Max-Age 0 (plus the window for the access cookie), never negative', () => {
    expect(refreshCookie('r', NOW - 5_000, NOW)).toMatch(/Max-Age=0$/);
    expect(accessCookie('a', NOW - 5_000, NOW, 0)).toMatch(/Max-Age=0$/);
  });
  it('clearing uses the same names and attributes with Max-Age=0', () => {
    expect(clearAuthCookies()).toEqual([
      '__Host-jeeta_at=; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age=0',
      '__Secure-jeeta_rt=; HttpOnly; Secure; SameSite=Strict; Path=/api/auth; Max-Age=0',
    ]);
  });
  it('refuses a value that could split the header (programming error, never a client value)', () => {
    expect(() => accessCookie('a; Domain=evil', NOW + 1000, NOW, 0)).toThrow('cookie value');
    expect(() => refreshCookie('a\r\nSet-Cookie: x=1', NOW + 1000, NOW)).toThrow('cookie value');
  });
});
```

`v2/services/gateway/src/domain/edge-policy.spec.ts`:

```ts
import { SECURITY_HEADERS, cacheControlFor, contentTypeOf, isAccessExempt, isApiPath, staticRelativePath } from './edge-policy';

describe('edge policy (spec §7.7, contracts §6.7(g), §7.1)', () => {
  it('sends the spec CSP and nosniff', () => {
    expect(SECURITY_HEADERS).toEqual({
      'Content-Security-Policy': "default-src 'self'; script-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'",
      'X-Content-Type-Options': 'nosniff',
    });
  });
  it('exempts exactly the health and metrics paths from the Access check', () => {
    expect(['/health/live', '/health/ready', '/metrics'].map(isAccessExempt)).toEqual([true, true, true]);
    expect(['/health', '/health/live/x', '/metrics/', '/api/auth/login', '/'].map(isAccessExempt)).toEqual([false, false, false, false, false]);
  });
  it('recognises API paths', () => {
    expect(['/api', '/api/x', '/apix', '/'].map(isApiPath)).toEqual([true, true, false, false]);
  });
  it('maps a request path to a file inside the console directory, never outside', () => {
    expect(staticRelativePath('/')).toBe('index.html');
    expect(staticRelativePath('/assets/index-a1.js')).toBe('assets/index-a1.js');
    expect(staticRelativePath('/kurulum')).toBe('kurulum');
    for (const bad of ['/../etc/passwd', '/assets/../../x', '/%2e%2e/x', '/a\\b', '/a%00b', '//x', '/%E0%A4%A']) {
      expect([bad, staticRelativePath(bad)]).toEqual([bad, null]);
    }
  });
  it('gives content types and cache rules (hashed assets immutable, the app shell no-cache)', () => {
    expect(contentTypeOf('index.html')).toBe('text/html; charset=utf-8');
    expect(contentTypeOf('assets/a.js')).toBe('text/javascript; charset=utf-8');
    expect(contentTypeOf('assets/inter.woff2')).toBe('font/woff2');
    expect(contentTypeOf('x.bin')).toBe('application/octet-stream');
    expect(cacheControlFor('assets/a.js')).toBe('public, max-age=31536000, immutable');
    expect(cacheControlFor('index.html')).toBe('no-cache');
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/gateway test -- src/domain/csrf.spec.ts src/domain/cookies.spec.ts src/domain/edge-policy.spec.ts`
Expected: FAIL — `Cannot find module './csrf'`, `Cannot find module './cookies'`, `Cannot find module './edge-policy'`.

- [ ] **Step 3: Implement**

`v2/services/gateway/src/domain/csrf.ts`:

```ts
import { CSRF_HEADER_VALUE } from '@jeeta/contracts';

const STATE_CHANGING: ReadonlySet<string> = new Set(['POST', 'PUT', 'PATCH', 'DELETE']);
export const isStateChanging = (method: string): boolean => STATE_CHANGING.has(method);

export interface CsrfInput {
  xRequestedWith: string | undefined;
  origin: string | undefined;
  secFetchSite: string | undefined;
  /** GATEWAY_PUBLIC_ORIGIN: scheme + host, no path. */
  publicOrigin: string;
}
export type CsrfFailure = 'X_REQUESTED_WITH' | 'ORIGIN' | 'SEC_FETCH_SITE';

/** Spec §7.7: custom header, Origin = the console origin, Sec-Fetch-Site: same-origin — all three. */
export function checkCsrf(input: CsrfInput): { ok: true } | { ok: false; failed: CsrfFailure } {
  if (input.xRequestedWith !== CSRF_HEADER_VALUE) return { ok: false, failed: 'X_REQUESTED_WITH' };
  if (input.origin !== input.publicOrigin) return { ok: false, failed: 'ORIGIN' };
  if (input.secFetchSite !== 'same-origin') return { ok: false, failed: 'SEC_FETCH_SITE' };
  return { ok: true };
}
```

`v2/services/gateway/src/domain/cookies.ts`:

```ts
import { ACCESS_COOKIE, REFRESH_COOKIE, REFRESH_COOKIE_PATH } from '@jeeta/contracts';

const ATTRS = 'HttpOnly; Secure; SameSite=Strict';
/** JWTs and opaque base64url tokens only: anything else would let a value add attributes or headers. */
const SAFE_VALUE = /^[A-Za-z0-9._~-]*$/;

function value(v: string): string {
  if (!SAFE_VALUE.test(v)) throw new Error('refusing an unsafe cookie value');
  return v;
}
const secondsUntil = (atMs: number, nowMs: number): number => Math.max(0, Math.ceil((atMs - nowMs) / 1000));

/** Contracts §7.2: Max-Age = seconds to exp + the read-only window, so an expired token is still presented (D121). */
export function accessCookie(token: string, expiresAtMs: number, nowMs: number, readOnlyMaxMs: number): string {
  const maxAge = secondsUntil(expiresAtMs, nowMs) + Math.floor(readOnlyMaxMs / 1000);
  return `${ACCESS_COOKIE}=${value(token)}; ${ATTRS}; Path=/; Max-Age=${maxAge}`;
}

/** Contracts §7.2: the refresh cookie travels only to /api/auth/*. */
export function refreshCookie(token: string, expiresAtMs: number, nowMs: number): string {
  return `${REFRESH_COOKIE}=${value(token)}; ${ATTRS}; Path=${REFRESH_COOKIE_PATH}; Max-Age=${secondsUntil(expiresAtMs, nowMs)}`;
}

export function clearAuthCookies(): string[] {
  return [`${ACCESS_COOKIE}=; ${ATTRS}; Path=/; Max-Age=0`, `${REFRESH_COOKIE}=; ${ATTRS}; Path=${REFRESH_COOKIE_PATH}; Max-Age=0`];
}
```

`v2/services/gateway/src/domain/edge-policy.ts`:

```ts
/** Spec §7.7 "Güvenlik başlıkları", on every response. */
export const SECURITY_HEADERS: Readonly<Record<string, string>> = {
  'Content-Security-Policy': "default-src 'self'; script-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'",
  'X-Content-Type-Options': 'nosniff',
};
export const API_CACHE_CONTROL = 'no-store';

/** Contracts §6.7(g): the monitor reaches these on the compose network; they carry no secret and no customer data. */
export const ACCESS_EXEMPT_PATHS = ['/health/live', '/health/ready', '/metrics'] as const;
export const isAccessExempt = (path: string): boolean => (ACCESS_EXEMPT_PATHS as readonly string[]).includes(path);
export const isApiPath = (path: string): boolean => path === '/api' || path.startsWith('/api/');

/** The file under the console directory a GET path names; null when the path could leave the directory. */
export function staticRelativePath(path: string): string | null {
  if (!path.startsWith('/') || path.startsWith('//')) return null;
  let decoded: string;
  try {
    decoded = decodeURIComponent(path);
  } catch {
    return null;
  }
  // eslint-disable-next-line no-control-regex
  if (/[\u0000-\u001f\\]/.test(decoded)) return null;
  const parts = decoded.slice(1).split('/');
  if (parts.some((p) => p === '..' || p === '.')) return null;
  const rel = parts.filter((p) => p !== '').join('/');
  return rel === '' ? 'index.html' : rel;
}

const TYPES: Readonly<Record<string, string>> = {
  html: 'text/html; charset=utf-8', js: 'text/javascript; charset=utf-8', css: 'text/css; charset=utf-8',
  svg: 'image/svg+xml', png: 'image/png', ico: 'image/x-icon', woff2: 'font/woff2', woff: 'font/woff',
  json: 'application/json', txt: 'text/plain; charset=utf-8', map: 'application/json',
};
export function contentTypeOf(file: string): string {
  const dot = file.lastIndexOf('.');
  return (dot >= 0 ? TYPES[file.slice(dot + 1).toLowerCase()] : undefined) ?? 'application/octet-stream';
}
/** Vite's hashed assets never change; the app shell must be re-validated so a release reaches the browser. */
export const cacheControlFor = (file: string): string =>
  file.startsWith('assets/') ? 'public, max-age=31536000, immutable' : 'no-cache';
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/gateway test -- src/domain/csrf.spec.ts src/domain/cookies.spec.ts src/domain/edge-policy.spec.ts`
Expected: PASS — `Tests: 13 passed, 13 total`.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/services/gateway/src/domain/csrf.ts v2/services/gateway/src/domain/csrf.spec.ts v2/services/gateway/src/domain/cookies.ts v2/services/gateway/src/domain/cookies.spec.ts v2/services/gateway/src/domain/edge-policy.ts v2/services/gateway/src/domain/edge-policy.spec.ts
git commit -m "feat(v2-gateway): add the CSRF triple, session cookies and edge policy"
cd v2
```

### Task 4: The revocation set (contracts §6.7(d), G2)

Spec §7.7 "İptal edilen oturum hemen düşer": the gateway keeps revoked session ids in memory, filled at start from `revoked-sessions` and kept current from `gateway--auth`. This task is the pure set: retention 70 min after `revokedAt`, completeness (start query ok, or 600 s of uptime), and the coverage start the read-only window needs.

**Files:**
- Create: `v2/services/gateway/src/domain/revocation-set.ts`
- Test: `v2/services/gateway/src/domain/revocation-set.spec.ts`

**Interfaces:**
- Consumes: `ACCESS_TOKEN_TTL_MAX_SEC` (600) from plan 01a — `v2/libs/contracts/src/auth/schemas.ts`.
- Produces: `REVOCATION_LOOKBACK_MS = 4_500_000`, `interface RevocationSet { add(sessionId: string, revokedAtMs: number): void; has(sessionId: string): boolean; prune(nowMs: number): number; markStartQuery(ok: boolean, nowMs: number): void; complete(nowMs: number): boolean; coverageStartMs(): number; lastSyncMs(): number | null; markConsumerPull(nowMs: number): void; size(): number }`, `createRevocationSet(opts: { startedAtMs: number; readOnlyMaxMs: number }): RevocationSet` (all times wall-clock ms, G2).

- [ ] **Step 1: Write the failing test**

`v2/services/gateway/src/domain/revocation-set.spec.ts`:

```ts
import { REVOCATION_LOOKBACK_MS, createRevocationSet } from './revocation-set';

const T0 = Date.parse('2026-10-02T12:00:00.000Z');
const MIN = 60_000;
const make = () => createRevocationSet({ startedAtMs: T0, readOnlyMaxMs: 60 * MIN });

describe('revocation set (contracts §6.7(d))', () => {
  it('the start-up lookback is token lifetime + the 60 min read-only window + 5 min margin', () => {
    expect(REVOCATION_LOOKBACK_MS).toBe(75 * MIN);
  });

  it('remembers a revoked session and keeps the latest revokedAt', () => {
    const s = make();
    s.add('s1', T0 - 5 * MIN);
    s.add('s1', T0 - 10 * MIN);
    expect(s.has('s1')).toBe(true);
    expect(s.has('s2')).toBe(false);
    expect(s.size()).toBe(1);
    expect(s.prune(T0 + 64 * MIN)).toBe(0);        // revokedAt T0−5 min + 70 min = T0+65 min
    expect(s.prune(T0 + 66 * MIN)).toBe(1);
    expect(s.has('s1')).toBe(false);
  });

  it('keeps an entry exactly as long as a token of that session can be admitted: 10 min lifetime + read-only window', () => {
    const s = createRevocationSet({ startedAtMs: T0, readOnlyMaxMs: 0 });
    s.add('s1', T0);
    expect(s.prune(T0 + 10 * MIN)).toBe(0);
    expect(s.prune(T0 + 10 * MIN + 1)).toBe(1);
  });

  it('is complete when the start query succeeded, or after one token lifetime of uptime', () => {
    const s = make();
    expect(s.complete(T0 + 9 * MIN)).toBe(false);
    s.markStartQuery(false, T0 + MIN);
    expect(s.complete(T0 + 9 * MIN)).toBe(false);
    expect(s.complete(T0 + 10 * MIN)).toBe(true);    // every token issued before the start has expired
    const q = make();
    q.markStartQuery(true, T0 + 2_000);
    expect(q.complete(T0 + 2_000)).toBe(true);
  });

  it('coverage starts at the gateway start until the start query succeeds, then at that query\'s since', () => {
    const s = make();
    expect(s.coverageStartMs()).toBe(T0);
    s.markStartQuery(false, T0 + 5_000);
    expect(s.coverageStartMs()).toBe(T0);
    s.markStartQuery(true, T0 + 10_000);
    expect(s.coverageStartMs()).toBe(T0 + 10_000 - REVOCATION_LOOKBACK_MS);
    s.markStartQuery(true, T0 + 99_000);              // only the first success counts
    expect(s.coverageStartMs()).toBe(T0 + 10_000 - REVOCATION_LOOKBACK_MS);
  });

  it('lastSyncMs is the later of the start query and the consumer pull', () => {
    const s = make();
    expect(s.lastSyncMs()).toBeNull();
    s.markConsumerPull(T0 + 1_000);
    expect(s.lastSyncMs()).toBe(T0 + 1_000);
    s.markStartQuery(true, T0 + 3_000);
    expect(s.lastSyncMs()).toBe(T0 + 3_000);
    s.markConsumerPull(T0 + 2_000);
    expect(s.lastSyncMs()).toBe(T0 + 3_000);
    s.markConsumerPull(T0 + 9_000);
    expect(s.lastSyncMs()).toBe(T0 + 9_000);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/gateway test -- src/domain/revocation-set.spec.ts`
Expected: FAIL — `Cannot find module './revocation-set' from 'src/domain/revocation-set.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/gateway/src/domain/revocation-set.ts`:

```ts
// v2/services/gateway/src/domain/revocation-set.ts
import { ACCESS_TOKEN_TTL_MAX_SEC } from '@jeeta/contracts';

/** Spec §7.7: the start-up query asks for revocations since now − 75 min (token lifetime 10 min + the read-only
 *  window's 60 min + 5 min margin), so every token the read-only window can still admit is covered. */
export const REVOCATION_LOOKBACK_MS = 4_500_000 as const;

/** All times are wall-clock milliseconds: they are compared with auth's revokedAt and the token's iat (G2). */
export interface RevocationSet {
  add(sessionId: string, revokedAtMs: number): void;
  has(sessionId: string): boolean;
  prune(nowMs: number): number;                                     // drops entries older than ACCESS_TOKEN_TTL_MAX_SEC + READONLY_MAX
  markStartQuery(ok: boolean, nowMs: number): void;
  complete(nowMs: number): boolean;                                 // §6.7(d)
  coverageStartMs(): number;                                        // §6.7(d)
  lastSyncMs(): number | null;                                      // later of start query ok / consumer lastPullOkAt
  markConsumerPull(nowMs: number): void;                            // G2
  size(): number;
}

export function createRevocationSet(opts: { startedAtMs: number; readOnlyMaxMs: number }): RevocationSet {
  const tokenLifetimeMs = ACCESS_TOKEN_TTL_MAX_SEC * 1000;
  const retentionMs = tokenLifetimeMs + opts.readOnlyMaxMs;
  const entries = new Map<string, number>();
  let startOkAtMs: number | null = null;
  let coverageStart = opts.startedAtMs;
  let lastPullMs: number | null = null;
  return {
    add(sessionId, revokedAtMs) {
      const prev = entries.get(sessionId);
      entries.set(sessionId, prev === undefined ? revokedAtMs : Math.max(prev, revokedAtMs));
    },
    has: (sessionId) => entries.has(sessionId),
    prune(nowMs) {
      let dropped = 0;
      for (const [id, at] of entries) {
        if (nowMs - at > retentionMs) {
          entries.delete(id);
          dropped += 1;
        }
      }
      return dropped;
    },
    markStartQuery(ok, nowMs) {
      if (!ok || startOkAtMs !== null) return;
      startOkAtMs = nowMs;
      coverageStart = Math.min(opts.startedAtMs, nowMs - REVOCATION_LOOKBACK_MS);
    },
    complete: (nowMs) => startOkAtMs !== null || nowMs - opts.startedAtMs >= tokenLifetimeMs,
    coverageStartMs: () => coverageStart,
    lastSyncMs() {
      if (startOkAtMs === null) return lastPullMs;
      return lastPullMs === null ? startOkAtMs : Math.max(startOkAtMs, lastPullMs);
    },
    markConsumerPull(nowMs) {
      lastPullMs = lastPullMs === null ? nowMs : Math.max(lastPullMs, nowMs);
    },
    size: () => entries.size,
  };
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/gateway test -- src/domain/revocation-set.spec.ts`
Expected: PASS — `Tests: 6 passed, 6 total`.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/services/gateway/src/domain/revocation-set.ts v2/services/gateway/src/domain/revocation-set.spec.ts
git commit -m "feat(v2-gateway): add the in-memory revocation set with coverage and retention"
cd v2
```

### Task 5: The SSE ring and frame wire format (contracts §7.4, §6.7(e))

One gateway-wide sequence numbers every broadcast frame; the last 500 non-health frames stay in a ring, only the newest health frame is kept. A `Last-Event-ID` resumes iff it is of this boot, not ahead of the last frame, and no non-health frame newer than it has been evicted; otherwise the client gets a fresh snapshot.

**Files:**
- Create: `v2/services/gateway/src/domain/sse-ring.ts`
- Test: `v2/services/gateway/src/domain/sse-ring.spec.ts`

**Interfaces:**
- Consumes: `SSE_RING_FRAMES` (500), `SSE_RETRY_MS` (2000), `sseId`, `parseSseId` from plan 01a — `v2/libs/contracts/src/http/sse.ts`.
- Produces: `type FrameEvent = 'health' | 'conversation' | 'control' | 'device'`, `interface RingFrame { id: string; event: string; data: unknown }`, `interface SseRing { push(event: FrameEvent, data: unknown): { id: string; seq: number }; resume(lastEventId: string | null): { kind: 'snapshot' } | { kind: 'replay'; frames: ReadonlyArray<RingFrame> }; latestHealth(): { id: string; data: unknown } | null; lastSeq(): number }`, `createSseRing(bootId: string, capacity?: number): SseRing`, `bootIdOf(startMs: number): string`, `seqOfId(id: string): number`, `formatSseFrame(frame: { id: string | null; event: string; data: unknown }): string`, `SSE_PREAMBLE = 'retry: 2000\n\n'`, `SSE_KEEPALIVE = ': keepalive\n\n'`.

- [ ] **Step 1: Write the failing test**

`v2/services/gateway/src/domain/sse-ring.spec.ts`:

```ts
import { SSE_ID_RE } from '@jeeta/contracts';
import { SSE_KEEPALIVE, SSE_PREAMBLE, bootIdOf, createSseRing, formatSseFrame, seqOfId } from './sse-ring';

const BOOT = bootIdOf(Date.parse('2026-10-02T12:00:00.000Z'));

describe('SSE ring (contracts §7.4)', () => {
  it('boot id is base36 of the start time in ms and ids match SSE_ID_RE', () => {
    expect(BOOT).toBe(Date.parse('2026-10-02T12:00:00.000Z').toString(36));
    const ring = createSseRing(BOOT);
    const { id, seq } = ring.push('health', { n: 1 });
    expect(seq).toBe(1);
    expect(id).toBe(`${BOOT}-1`);
    expect(SSE_ID_RE.test(id)).toBe(true);
    expect(seqOfId(id)).toBe(1);
  });

  it('one counter for every broadcast frame; health frames are not buffered, only the newest is kept', () => {
    const ring = createSseRing(BOOT);
    ring.push('health', { h: 1 });
    ring.push('conversation', { c: 1 });
    ring.push('health', { h: 2 });
    expect(ring.lastSeq()).toBe(3);
    expect(ring.latestHealth()).toEqual({ id: `${BOOT}-3`, data: { h: 2 } });
    const r = ring.resume(`${BOOT}-1`);
    expect(r).toEqual({ kind: 'replay', frames: [
      { id: `${BOOT}-2`, event: 'conversation', data: { c: 1 } },
      { id: `${BOOT}-3`, event: 'health', data: { h: 2 } },
    ] });
  });

  it('replays nothing new when the client is current, and only the newer health frame', () => {
    const ring = createSseRing(BOOT);
    ring.push('control', { a: 1 });
    ring.push('health', { h: 1 });
    expect(ring.resume(`${BOOT}-2`)).toEqual({ kind: 'replay', frames: [] });
    expect(ring.resume(`${BOOT}-1`)).toEqual({ kind: 'replay', frames: [{ id: `${BOOT}-2`, event: 'health', data: { h: 1 } }] });
  });

  it('a missing, malformed, foreign-boot or future id gets a snapshot', () => {
    const ring = createSseRing(BOOT);
    ring.push('device', {});
    for (const id of [null, '', 'x', 'abc-', `${BOOT}-1-2`, `zz${BOOT}-1`, `${BOOT}-9`]) {
      expect([id, ring.resume(id).kind]).toEqual([id, 'snapshot']);
    }
  });

  it('keeps the last N non-health frames; an id older than an evicted frame gets a snapshot', () => {
    const ring = createSseRing(BOOT, 3);
    for (let i = 1; i <= 5; i += 1) ring.push('conversation', { i });   // seq 1..5, ring holds 3..5
    expect(ring.resume(`${BOOT}-1`).kind).toBe('snapshot');            // frame 2 was evicted
    const r = ring.resume(`${BOOT}-2`);
    expect(r.kind).toBe('replay');
    if (r.kind === 'replay') expect(r.frames.map((f) => seqOfId(f.id))).toEqual([3, 4, 5]);
  });

  it('formats one frame per event: id, event, one-line JSON data, blank line; the closing frame has no id', () => {
    expect(formatSseFrame({ id: `${BOOT}-7`, event: 'health', data: { text: 'a\nb' } })).toBe(
      `id: ${BOOT}-7\nevent: health\ndata: {"text":"a\\nb"}\n\n`);
    expect(formatSseFrame({ id: null, event: 'closing', data: { reason: 'SHUTDOWN' } })).toBe(
      'event: closing\ndata: {"reason":"SHUTDOWN"}\n\n');
    expect(SSE_PREAMBLE).toBe('retry: 2000\n\n');
    expect(SSE_KEEPALIVE).toBe(': keepalive\n\n');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/gateway test -- src/domain/sse-ring.spec.ts`
Expected: FAIL — `Cannot find module './sse-ring' from 'src/domain/sse-ring.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/gateway/src/domain/sse-ring.ts`:

```ts
// v2/services/gateway/src/domain/sse-ring.ts
import { SSE_RETRY_MS, SSE_RING_FRAMES, parseSseId, sseId } from '@jeeta/contracts';

export type FrameEvent = 'health' | 'conversation' | 'control' | 'device';
export interface RingFrame { id: string; event: string; data: unknown }

export interface SseRing {
  /** Assigns the next seq of the boot; non-health frames enter the 500-frame ring, health frames only update `latestHealth`. */
  push(event: FrameEvent, data: unknown): { id: string; seq: number };
  /** Resume decision for a Last-Event-ID (§7.4). */
  resume(lastEventId: string | null): { kind: 'snapshot' } | { kind: 'replay'; frames: ReadonlyArray<RingFrame> };
  latestHealth(): { id: string; data: unknown } | null;
  lastSeq(): number;
}

/** Contracts §7.4: bootId = base36 of the gateway's start time in ms. */
export const bootIdOf = (startMs: number): string => startMs.toString(36);
export function seqOfId(id: string): number {
  const parsed = parseSseId(id);
  if (parsed === null) throw new Error(`not an SSE id: ${id}`);
  return parsed.seq;
}

export function createSseRing(bootId: string, capacity: number = SSE_RING_FRAMES): SseRing {
  let seq = 0;
  let evictedUpTo = 0;                                  // seq of the newest evicted non-health frame
  const frames: Array<RingFrame & { seq: number }> = [];
  let health: (RingFrame & { seq: number }) | null = null;
  return {
    push(event, data) {
      seq += 1;
      const frame = { id: sseId(bootId, seq), event, data, seq };
      if (event === 'health') {
        health = frame;
      } else {
        frames.push(frame);
        if (frames.length > capacity) evictedUpTo = frames.shift()?.seq ?? evictedUpTo;
      }
      return { id: frame.id, seq };
    },
    resume(lastEventId) {
      const parsed = parseSseId(lastEventId);
      if (parsed === null || parsed.bootId !== bootId || parsed.seq > seq || parsed.seq < evictedUpTo) {
        return { kind: 'snapshot' };
      }
      const newer: Array<RingFrame & { seq: number }> = frames.filter((f) => f.seq > parsed.seq);
      if (health !== null && health.seq > parsed.seq) newer.push(health);
      newer.sort((a, b) => a.seq - b.seq);
      return { kind: 'replay', frames: newer.map(({ id, event, data }) => ({ id, event, data })) };
    },
    latestHealth: () => (health === null ? null : { id: health.id, data: health.data }),
    lastSeq: () => seq,
  };
}

export const SSE_PREAMBLE = `retry: ${SSE_RETRY_MS}\n\n`;
export const SSE_KEEPALIVE = ': keepalive\n\n';

/** `id: <bootId>-<seq>\nevent: <name>\ndata: <one-line JSON>\n\n` (JSON.stringify escapes every line break). */
export function formatSseFrame(frame: { id: string | null; event: string; data: unknown }): string {
  const idLine = frame.id === null ? '' : `id: ${frame.id}\n`;
  return `${idLine}event: ${frame.event}\ndata: ${JSON.stringify(frame.data)}\n\n`;
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/gateway test -- src/domain/sse-ring.spec.ts`
Expected: PASS — `Tests: 6 passed, 6 total`.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/services/gateway/src/domain/sse-ring.ts v2/services/gateway/src/domain/sse-ring.spec.ts
git commit -m "feat(v2-gateway): add the SSE frame ring with resume decisions"
cd v2
```

### Task 6: The read-only window decision (contracts §7.5, D122, D123)

While auth is unreachable an operator is not thrown off the board: an access token that verifies in every respect except that `exp` passed at most 60 min ago may read the monitor routes and the stream — never a state change, never for a revoked session, and only when `iat` is inside the revocation set's coverage (so every revocation that could concern it is known).

**Files:**
- Create: `v2/services/gateway/src/domain/read-only.ts`
- Test: `v2/services/gateway/src/domain/read-only.spec.ts`

**Interfaces:**
- Produces: `type AccessDecision = { kind: 'admit'; readOnly: boolean } | { kind: 'reject'; code: 'AUTH_SESSION_REVOKED' | 'BUS_UNAVAILABLE' | 'GATEWAY_NOT_AUTHENTICATED' }`, `decideAccess(input: { expired: boolean; revoked: boolean; authReachable: boolean; readOnlyRoute: boolean; iatMs: number; coverageStartMs: number }): AccessDecision`, `readOnlyUntilMs(expSec: number, readOnlyMaxMs: number): number`.

- [ ] **Step 1: Write the failing test**

`v2/services/gateway/src/domain/read-only.spec.ts`:

```ts
import { decideAccess, readOnlyUntilMs } from './read-only';

const base = { expired: false, revoked: false, authReachable: true, readOnlyRoute: false, iatMs: 2_000, coverageStartMs: 1_000 };

describe('read-only window (contracts §7.5)', () => {
  it('a valid token is admitted normally, also while auth is unreachable', () => {
    expect(decideAccess(base)).toEqual({ kind: 'admit', readOnly: false });
    expect(decideAccess({ ...base, authReachable: false })).toEqual({ kind: 'admit', readOnly: false });
  });
  it('a revoked session is refused, expired or not, reachable or not', () => {
    for (const expired of [false, true]) for (const authReachable of [false, true]) {
      expect(decideAccess({ ...base, revoked: true, expired, authReachable, readOnlyRoute: true }))
        .toEqual({ kind: 'reject', code: 'AUTH_SESSION_REVOKED' });
    }
  });
  it('an expired token while auth is reachable must refresh: 401', () => {
    expect(decideAccess({ ...base, expired: true, readOnlyRoute: true })).toEqual({ kind: 'reject', code: 'GATEWAY_NOT_AUTHENTICATED' });
  });
  it('auth unreachable: an expired token reads the board only', () => {
    expect(decideAccess({ ...base, expired: true, authReachable: false, readOnlyRoute: true })).toEqual({ kind: 'admit', readOnly: true });
    expect(decideAccess({ ...base, expired: true, authReachable: false, readOnlyRoute: false })).toEqual({ kind: 'reject', code: 'BUS_UNAVAILABLE' });
  });
  it('a token issued before the revocation coverage start is never admitted read-only (D122)', () => {
    expect(decideAccess({ ...base, expired: true, authReachable: false, readOnlyRoute: true, iatMs: 999 }))
      .toEqual({ kind: 'reject', code: 'GATEWAY_NOT_AUTHENTICATED' });
    expect(decideAccess({ ...base, expired: true, authReachable: false, readOnlyRoute: true, iatMs: 1_000 }))
      .toEqual({ kind: 'admit', readOnly: true });
  });
  it('the window ends at exp + GATEWAY_READONLY_MAX_MS', () => {
    expect(readOnlyUntilMs(1_000, 3_600_000)).toBe(1_000_000 + 3_600_000);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/gateway test -- src/domain/read-only.spec.ts`
Expected: FAIL — `Cannot find module './read-only' from 'src/domain/read-only.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/gateway/src/domain/read-only.ts`:

```ts
export type AccessDecision =
  | { kind: 'admit'; readOnly: boolean }
  | { kind: 'reject'; code: 'AUTH_SESSION_REVOKED' | 'BUS_UNAVAILABLE' | 'GATEWAY_NOT_AUTHENTICATED' };

export interface AccessDecisionInput {
  /** The token verifies in every respect except that exp passed (within GATEWAY_READONLY_MAX_MS). */
  expired: boolean;
  revoked: boolean;
  authReachable: boolean;
  /** HttpRoute.readOnly (the monitor queries) or the stream. */
  readOnlyRoute: boolean;
  iatMs: number;
  coverageStartMs: number;
}

/** Contracts §7.5: nothing state-changing is ever admitted on an expired token. */
export function decideAccess(input: AccessDecisionInput): AccessDecision {
  if (input.revoked) return { kind: 'reject', code: 'AUTH_SESSION_REVOKED' };
  if (!input.expired) return { kind: 'admit', readOnly: false };
  if (input.authReachable) return { kind: 'reject', code: 'GATEWAY_NOT_AUTHENTICATED' };
  if (!input.readOnlyRoute) return { kind: 'reject', code: 'BUS_UNAVAILABLE' };
  if (input.iatMs < input.coverageStartMs) return { kind: 'reject', code: 'GATEWAY_NOT_AUTHENTICATED' };
  return { kind: 'admit', readOnly: true };
}

export const readOnlyUntilMs = (expSec: number, readOnlyMaxMs: number): number => expSec * 1000 + readOnlyMaxMs;
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/gateway test -- src/domain/read-only.spec.ts`
Expected: PASS — `Tests: 6 passed, 6 total`.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/services/gateway/src/domain/read-only.ts v2/services/gateway/src/domain/read-only.spec.ts
git commit -m "feat(v2-gateway): add the read-only window decision"
cd v2
```

### Task 7: Ports, fakes, authentication and auth reachability

The ports of contracts §6.7(e) (plus `SseConnection`, G4), one in-memory fake per port (contracts §9.3 `test/fakes/`), and the two pieces every request and every stream share: `Authenticator` (access cookie → verified claims → tenant check → revocation → read-only decision) and `AuthReachability` ("auth unreachable" = bus disconnected, or the last auth call answered `BUS_UNAVAILABLE` and none answered since, D123).

**Files:**
- Create: `v2/services/gateway/src/application/ports/upstream.port.ts`, `access-token-verifier.port.ts`, `access-assertion.port.ts`, `live-feed.port.ts`, `monitor-http.port.ts`, `event-feed.port.ts`, `bus-status.port.ts`, `boot-id.port.ts`, `sse-connection.port.ts` (all under `v2/services/gateway/src/application/ports/`), `v2/services/gateway/src/application/http-types.ts`, `v2/services/gateway/src/application/auth-reachability.ts`, `v2/services/gateway/src/application/authenticate.ts`, `v2/services/gateway/test/fakes/access-token-verifier.fake.ts`, `scripted-command-bus.fake.ts`, `bus-status.fake.ts`, `monitor-http.fake.ts`, `sse-connection.fake.ts`, `feeds.fake.ts` (under `v2/services/gateway/test/fakes/`), `v2/services/gateway/test/support/snapshot.ts`, `v2/services/gateway/test/support/claims.ts`
- Test: `v2/services/gateway/src/application/authenticate.spec.ts`, `v2/services/gateway/test/support/snapshot.spec.ts`

**Interfaces:**
- Consumes: `CommandBus`, `CallContext` from plan 01b — `v2/libs/bus/src/index.ts` (contracts §3.3); `Result`, `ok`, `err`, `Clock`, `IdGenerator`, `FakeClock`, `SequenceIdGenerator` from plan 01a — `v2/libs/kernel/src/index.ts`; `AccessTokenClaims`, `OperatorActor`, `AppError`, `ErrorCode`, `MonitorSnapshot`, `MonitorSnapshotSchema`, `EventEnvelope`, `EventType`, `RpcSubject`, `RpcRequest`, `RpcResponse`, `HttpErrorBody`, `errorHttpStatus`, `isRetriableCode` from plan 01a — `v2/libs/contracts/src/index.ts`; `RevocationSet` (Task 4), `decideAccess`, `readOnlyUntilMs` (Task 6).
- Produces:
  - ports exactly as contracts §6.7(e): `AccessTokenVerifier`, `VerifiedAccess`, `AccessAssertionVerifier`, `LiveFeed`, `MonitorHttp`, `EventFeed`, `GatewayConsumer`, `BusStatusSource`, `BootIdSource`, plus `SseConnection` (G4); `upstream.port.ts` re-exports `CommandBus`, `CallContext`.
  - `http-types.ts`: `interface ApiRequest { method: string; path: string; query: string | null; headers: ApiRequestHeaders; credentials: { accessToken: string | null; refreshToken: string | null }; body: string | null; requestId: string }`, `type ApiBody`, `interface ApiResponse { status: number; headers: Record<string, string>; cookies: string[]; body: ApiBody }`, `gwError(code: ErrorCode, message: string, details?: Record<string, unknown>): AppError`, `errorResponse(error: AppError, requestId: string, cookies?: string[]): ApiResponse`, `jsonResponse(value: unknown, cookies?: string[]): ApiResponse`.
  - `class AuthReachability { constructor(bus: BusStatusSource); record(outcome: Result<unknown, AppError>): void; reachable(): boolean }`.
  - `interface AuthenticatedSession { claims: AccessTokenClaims; actor: OperatorActor; readOnly: boolean }`, `interface AuthFailure { error: AppError; clearCookies: boolean }`, `class Authenticator { constructor(deps: AuthenticatorDeps); authenticate(accessToken: string | null, opts: { readOnlyRoute: boolean }): Promise<Result<AuthenticatedSession, AuthFailure>>; sessionIdOf(accessToken: string | null): Promise<string | null>; readOnlyUntil(accessToken: string | null): Promise<string | null> }`.
  - fakes: `FakeAccessTokenVerifier`, `ScriptedCommandBus`, `FakeBusStatus`, `FakeMonitorHttp`, `FakeSseConnection`, `FakeLiveFeed`, `FakeEventFeed`; support: `sampleSnapshot(over?: Partial<MonitorSnapshot>): MonitorSnapshot`, `TENANT`, `OPERATOR`, `SESSION`, `claimsAt(nowSec: number, over?: Partial<AccessTokenClaims>): AccessTokenClaims`.

- [ ] **Step 1: Write the failing tests**

`v2/services/gateway/test/support/claims.ts`:

```ts
import { DEFAULT_TENANT_ID, type AccessTokenClaims } from '@jeeta/contracts';

export const TENANT = DEFAULT_TENANT_ID;
export const OPERATOR = '01900000-0000-7000-8000-000000000101';
export const SESSION = '01900000-0000-7000-8000-000000000201';
export const KID = 'k-20261002-a1b2c3';

/** Every claim of spec §7.1, valid at nowSec for 600 s. */
export function claimsAt(nowSec: number, over: Partial<AccessTokenClaims> = {}): AccessTokenClaims {
  return {
    iss: 'jeeta-v2-auth', aud: 'jeeta-v2', sub: OPERATOR, tid: TENANT, typ: 'operator', sid: SESSION, kid: KID,
    auth_time: nowSec - 60, amr: ['pwd', 'otp'], stepUpAt: 0, iat: nowSec - 10, exp: nowSec + 590, ...over,
  };
}
```

`v2/services/gateway/test/support/snapshot.ts`:

```ts
import type { MonitorSnapshot } from '@jeeta/contracts';

/** A minimal valid MonitorSnapshot (contracts §6.6(c)); snapshot.spec.ts keeps it valid against the schema. */
export function sampleSnapshot(over: Partial<MonitorSnapshot> = {}): MonitorSnapshot {
  return {
    bootId: '01900000-0000-7000-8000-00000000b001', seq: 1, at: '2026-10-02T12:00:00.000Z', startedAt: '2026-10-02T11:00:00.000Z',
    warmingUp: false, overall: 'green', bus: { connected: true }, db: { up: true },
    control: { sendsHalted: false, aiMode: 'ON', metaRiskAccepted: false, readAgeMs: 400 },
    services: [{
      service: 'auth', instance: 'auth:1', version: '0.0.0-dev', startedAt: '2026-10-02T11:00:00.000Z', lastBeatAgeMs: 300,
      heartbeat: 'up', stale: false, restarts5m: 0, restarts10m: 0, green: true,
    }],
    checks: [{
      id: 'monitor.heartbeat:auth', reporter: 'monitor', tier: 'K1', rule: 'heartbeat', severity: 'P2', state: 'up', tone: 'green',
      since: '2026-10-02T11:00:03.000Z', observedAt: '2026-10-02T12:00:00.000Z', ageMs: 300, detail: null, metrics: {}, ref: null,
      badStreak: 0, suppressedBy: null, parentCheckId: null, incidentId: null,
    }],
    ports: [], incidents: [], probes: [], hops: [], maintenance: [],
    dlq: { unredriven: 0, unredrivenP1: 0, recent: [] },
    probeEmailBudget: { usedLast24h: 0, limit: 100 },
    ...over,
  };
}
```

`v2/services/gateway/test/support/snapshot.spec.ts`:

```ts
import { MonitorSnapshotSchema } from '@jeeta/contracts';
import { sampleSnapshot } from './snapshot';

it('the sample MonitorSnapshot of the tests is valid against contracts §6.6(c)', () => {
  expect(MonitorSnapshotSchema.safeParse(sampleSnapshot()).success).toBe(true);
});
```

`v2/services/gateway/src/application/authenticate.spec.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { createRevocationSet } from '../domain/revocation-set';
import { AuthReachability } from './auth-reachability';
import { Authenticator } from './authenticate';
import { FakeAccessTokenVerifier } from '../../test/fakes/access-token-verifier.fake';
import { FakeBusStatus } from '../../test/fakes/bus-status.fake';
import { SESSION, TENANT, claimsAt } from '../../test/support/claims';

const START = '2026-10-02T12:00:00.000Z';
const NOW_SEC = Date.parse(START) / 1000;

function setup() {
  const clock = new FakeClock(START);
  const verifier = new FakeAccessTokenVerifier(clock);
  const revocations = createRevocationSet({ startedAtMs: Date.parse(START) - 3_600_000, readOnlyMaxMs: 3_600_000 });
  revocations.markStartQuery(true, Date.parse(START) - 3_600_000);
  const bus = new FakeBusStatus();
  const reachability = new AuthReachability(bus);
  const auth = new Authenticator({ verifier, revocations, reachability, clock, tenantId: TENANT, readOnlyMaxMs: 3_600_000 });
  return { clock, verifier, revocations, bus, reachability, auth };
}

describe('Authenticator (contracts §7.1 step 5, §7.5, §1.3)', () => {
  it('admits a valid token and builds the operator actor from sub and stepUpAt', async () => {
    const { verifier, auth } = setup();
    const token = verifier.issue(claimsAt(NOW_SEC, { stepUpAt: NOW_SEC - 30 }));
    const r = await auth.authenticate(token, { readOnlyRoute: false });
    expect(r.ok && r.value.actor).toEqual({ kind: 'operator', id: claimsAt(NOW_SEC).sub, stepUpAt: NOW_SEC - 30 });
    expect(r.ok && r.value.readOnly).toBe(false);
  });

  it('no token / bad token → GATEWAY_NOT_AUTHENTICATED with the AUTH_TOKEN_* cause; no keys → AUTH_KEYS_UNAVAILABLE', async () => {
    const { verifier, auth } = setup();
    const a = await auth.authenticate(null, { readOnlyRoute: false });
    expect(!a.ok && a.error).toEqual({ error: expect.objectContaining({ code: 'GATEWAY_NOT_AUTHENTICATED', details: { cause: 'AUTH_TOKEN_MISSING' } }), clearCookies: false });
    const b = await auth.authenticate('forged', { readOnlyRoute: false });
    expect(!b.ok && b.error.error.details).toEqual({ cause: 'AUTH_TOKEN_INVALID' });
    verifier.keysLoaded = false;
    const c = await auth.authenticate(verifier.issue(claimsAt(NOW_SEC)), { readOnlyRoute: false });
    expect(!c.ok && c.error.error.code).toBe('AUTH_KEYS_UNAVAILABLE');
  });

  it('a token of another tenant is invalid (contracts §1.3)', async () => {
    const { verifier, auth } = setup();
    const r = await auth.authenticate(verifier.issue(claimsAt(NOW_SEC, { tid: '01900000-0000-7000-8000-00000000ffff' })), { readOnlyRoute: false });
    expect(!r.ok && r.error.error.details).toEqual({ cause: 'AUTH_TOKEN_INVALID' });
  });

  it('a revoked session → AUTH_SESSION_REVOKED and both cookies are to be cleared', async () => {
    const { verifier, revocations, auth } = setup();
    revocations.add(SESSION, Date.parse(START) - 1_000);
    const r = await auth.authenticate(verifier.issue(claimsAt(NOW_SEC)), { readOnlyRoute: true });
    expect(!r.ok && r.error).toEqual({ error: expect.objectContaining({ code: 'AUTH_SESSION_REVOKED' }), clearCookies: true });
  });

  it('expired + auth reachable → 401 (refresh); expired + auth unreachable → board only, until exp + 60 min', async () => {
    const { clock, verifier, bus, auth } = setup();
    const token = verifier.issue(claimsAt(NOW_SEC));
    await clock.advance(700_000);                                    // exp passed 110 s ago
    const a = await auth.authenticate(token, { readOnlyRoute: true });
    expect(!a.ok && a.error.error.details).toEqual({ cause: 'AUTH_TOKEN_EXPIRED' });
    bus.connectedNow = false;
    const b = await auth.authenticate(token, { readOnlyRoute: true });
    expect(b.ok && b.value.readOnly).toBe(true);
    const c = await auth.authenticate(token, { readOnlyRoute: false });
    expect(!c.ok && c.error.error.code).toBe('BUS_UNAVAILABLE');
    expect(await auth.readOnlyUntil(token)).toBe(new Date((NOW_SEC + 590) * 1000 + 3_600_000).toISOString());
    await clock.advance(3_600_000);                                  // now beyond exp + 60 min
    const d = await auth.authenticate(token, { readOnlyRoute: true });
    expect(!d.ok && d.error.error.details).toEqual({ cause: 'AUTH_TOKEN_EXPIRED' });
  });

  it('sessionIdOf: the sid of a still-valid token only (logout, D128)', async () => {
    const { clock, verifier, auth } = setup();
    const token = verifier.issue(claimsAt(NOW_SEC));
    expect(await auth.sessionIdOf(token)).toBe(SESSION);
    expect(await auth.sessionIdOf(null)).toBeNull();
    await clock.advance(700_000);
    expect(await auth.sessionIdOf(token)).toBeNull();
  });
});

describe('AuthReachability (D123)', () => {
  it('unreachable while the bus is down, or after BUS_UNAVAILABLE until any auth call is answered', () => {
    const bus = new FakeBusStatus();
    const r = new AuthReachability(bus);
    expect(r.reachable()).toBe(true);
    r.record({ ok: false, error: { code: 'BUS_UNAVAILABLE', message: 'no responder', retriable: true } });
    expect(r.reachable()).toBe(false);
    r.record({ ok: false, error: { code: 'COMMON_TIMEOUT', message: 'unknown', retriable: true } });
    expect(r.reachable()).toBe(false);                               // a timeout answers nothing
    r.record({ ok: false, error: { code: 'AUTH_REFRESH_INVALID', message: 'x', retriable: false } });
    expect(r.reachable()).toBe(true);                                // auth answered
    bus.connectedNow = false;
    expect(r.reachable()).toBe(false);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/gateway test -- src/application/authenticate.spec.ts test/support/snapshot.spec.ts`
Expected: FAIL — `authenticate.spec.ts` with `Cannot find module './auth-reachability' from 'src/application/authenticate.spec.ts'`; `snapshot.spec.ts` already passes (its support file is part of Step 1).

- [ ] **Step 3: Implement**

The ports (contracts §6.7(e), one file each):

`v2/services/gateway/src/application/ports/upstream.port.ts`:

```ts
// Every route maps to one RPC subject (contracts §6.7(e)).
export type { CallContext, CommandBus } from '@jeeta/bus';
```

`v2/services/gateway/src/application/ports/access-token-verifier.port.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AccessTokenClaims, AppError } from '@jeeta/contracts';

export interface VerifiedAccess { claims: AccessTokenClaims; expired: boolean }
/** Adapter over @jeeta/auth-client TokenVerifier (contracts §3.7). */
export interface AccessTokenVerifier {
  /** Signature (EdDSA, kid in the JWKS), iss, aud, typ 'operator', every claim (AccessTokenClaimsSchema).
   *  `expired: true` only when exp passed by at most `acceptExpiredUpToMs`; beyond that AUTH_TOKEN_EXPIRED. */
  verify(token: string | null, opts: { acceptExpiredUpToMs: number }): Promise<Result<VerifiedAccess, AppError>>;
  keyCount(): number;
  loadedAt(): string | null;
}
```

`v2/services/gateway/src/application/ports/access-assertion.port.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';

/** Cloudflare Access: RS256 JWT in Cf-Access-Jwt-Assertion, certs of the team domain (contracts §6.7(e)). */
export interface AccessAssertionVerifier {
  /** aud ∋ GATEWAY_CF_ACCESS_AUD, iss = https://<team domain>, exp/nbf; GATEWAY_ACCESS_DENIED otherwise. */
  verify(assertion: string | null): Promise<Result<{ email: string | null }, AppError>>;
  keyCount(): number;
  loadedAt(): string | null;
}
```

`v2/services/gateway/src/application/ports/live-feed.port.ts`:

```ts
import type { MonitorSnapshot } from '@jeeta/contracts';

/** bus subscribeLive: v2.monitor.live, 1 Hz MonitorSnapshot. */
export interface LiveFeed { subscribe(onSnapshot: (s: MonitorSnapshot) => void): Promise<{ stop(): Promise<void> }> }
```

`v2/services/gateway/src/application/ports/monitor-http.port.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AppError, MonitorSnapshot } from '@jeeta/contracts';

/** Spec §7.6 HTTP exception; used only while the bus is down. */
export interface MonitorHttp {
  snapshot(): Promise<Result<MonitorSnapshot, AppError>>;                                         // GET <url>/snapshot
  stream(onSnapshot: (s: MonitorSnapshot) => void, onError: (e: AppError) => void): { stop(): void }; // GET <url>/snapshot/stream
}
```

`v2/services/gateway/src/application/ports/event-feed.port.ts`:

```ts
import type { EventEnvelope, EventType } from '@jeeta/contracts';

/** The three durable consumers of contracts §6.7(c). */
export type GatewayConsumer = 'gateway--auth' | 'gateway--conversation' | 'gateway--phone';
export interface EventFeed {
  start(consumer: GatewayConsumer, onEvent: (e: EventEnvelope<EventType>) => Promise<void>): Promise<{
    stop(): Promise<void>;
    lastPullOkAt(): string | null;                                  // last pull round trip that succeeded (empty or not)
  }>;
}
```

`v2/services/gateway/src/application/ports/bus-status.port.ts`:

```ts
export interface BusStatusSource { connected(): boolean; reconnects(): number }
```

`v2/services/gateway/src/application/ports/boot-id.port.ts`:

```ts
export interface BootIdSource { bootId(): string }                  // base36 of the process start time in ms
```

`v2/services/gateway/src/application/ports/sse-connection.port.ts`:

```ts
/** One open text/event-stream response; implemented by the Express adapter (contracts §7.4, G4). */
export interface SseConnection {
  /** Writes one chunk; false when the socket buffer is full (wait for onDrain). */
  write(chunk: string): boolean;
  /** Bytes accepted by write() and not yet flushed to the socket. */
  bufferedBytes(): number;
  onDrain(cb: () => void): void;
  onClose(cb: () => void): void;
  end(): void;
}
```

`v2/services/gateway/src/application/http-types.ts`:

```ts
import { errorHttpStatus, isRetriableCode, type AppError, type ErrorCode, type HttpErrorBody } from '@jeeta/contracts';

export interface ApiRequestHeaders {
  origin?: string;
  secFetchSite?: string;
  xRequestedWith?: string;
  idempotencyKey?: string;
  userAgent?: string;
  contentType?: string;
}
/** What the inbound HTTP adapter hands the pipeline: one request, already size-checked, tokens read from the cookies. */
export interface ApiRequest {
  method: string;
  /** Path only, without the query string (e.g. /api/monitor/incidents). */
  path: string;
  /** The URL-decoded `q` parameter; null when absent (D119). */
  query: string | null;
  headers: ApiRequestHeaders;
  credentials: { accessToken: string | null; refreshToken: string | null };
  /** UTF-8 body; null or '' = none. */
  body: string | null;
  /** UUIDv7 minted by the edge: X-Request-Id and the correlationId (contracts §2.4). */
  requestId: string;
}
export type ApiBody = { kind: 'json'; value: unknown } | { kind: 'bytes'; contentType: string; bytes: Uint8Array };
export interface ApiResponse {
  status: number;
  headers: Record<string, string>;
  /** Full Set-Cookie values (contracts §7.2). */
  cookies: string[];
  body: ApiBody;
}

export function gwError(code: ErrorCode, message: string, details?: Record<string, unknown>): AppError {
  return { code, message, retriable: isRetriableCode(code), ...(details ? { details } : {}) };
}
export function errorResponse(error: AppError, requestId: string, cookies: string[] = []): ApiResponse {
  const body: HttpErrorBody = {
    error: { code: error.code, message: error.message, ...(error.details ? { details: error.details } : {}) },
    requestId,
  };
  return { status: errorHttpStatus(error.code), headers: {}, cookies, body: { kind: 'json', value: body } };
}
export const jsonResponse = (value: unknown, cookies: string[] = []): ApiResponse => ({
  status: 200, headers: {}, cookies, body: { kind: 'json', value },
});
```

`v2/services/gateway/src/application/auth-reachability.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import type { BusStatusSource } from './ports/bus-status.port';

/** D123: auth is unreachable while the bus is disconnected, or after an auth call answered BUS_UNAVAILABLE with no
 *  auth call answered since. A COMMON_TIMEOUT answers nothing either way ("unknown", spec §6.3). */
export class AuthReachability {
  private unavailable = false;
  constructor(private readonly bus: BusStatusSource) {}

  record(outcome: Result<unknown, AppError>): void {
    if (outcome.ok) {
      this.unavailable = false;
    } else if (outcome.error.code === 'BUS_UNAVAILABLE') {
      this.unavailable = true;
    } else if (outcome.error.code !== 'COMMON_TIMEOUT') {
      this.unavailable = false;
    }
  }

  reachable(): boolean {
    return this.bus.connected() && !this.unavailable;
  }
}
```

`v2/services/gateway/src/application/authenticate.ts`:

```ts
import { err, ok, type Clock, type Result } from '@jeeta/kernel';
import type { AccessTokenClaims, AppError, OperatorActor } from '@jeeta/contracts';
import { decideAccess, readOnlyUntilMs } from '../domain/read-only';
import type { RevocationSet } from '../domain/revocation-set';
import type { AuthReachability } from './auth-reachability';
import { gwError } from './http-types';
import type { AccessTokenVerifier } from './ports/access-token-verifier.port';

export interface AuthenticatedSession { claims: AccessTokenClaims; actor: OperatorActor; readOnly: boolean }
export interface AuthFailure { error: AppError; clearCookies: boolean }
export interface AuthenticatorDeps {
  verifier: AccessTokenVerifier;
  revocations: RevocationSet;
  reachability: AuthReachability;
  clock: Clock;
  tenantId: string;
  readOnlyMaxMs: number;
}

const notAuthenticated = (cause: string): AuthFailure => ({
  error: gwError('GATEWAY_NOT_AUTHENTICATED', 'a valid access cookie is required', { cause }),
  clearCookies: false,
});

/** Contracts §7.1 step 5 for `access` routes and the stream: verify, tenant, revocation, read-only window (§7.5). */
export class Authenticator {
  constructor(private readonly deps: AuthenticatorDeps) {}

  async authenticate(accessToken: string | null, opts: { readOnlyRoute: boolean }): Promise<Result<AuthenticatedSession, AuthFailure>> {
    const verified = await this.deps.verifier.verify(accessToken, { acceptExpiredUpToMs: this.deps.readOnlyMaxMs });
    if (!verified.ok) {
      if (verified.error.code.startsWith('AUTH_TOKEN_')) return err(notAuthenticated(verified.error.code));
      return err({ error: verified.error, clearCookies: false });
    }
    const { claims, expired } = verified.value;
    if (claims.tid !== this.deps.tenantId) return err(notAuthenticated('AUTH_TOKEN_INVALID'));
    const decision = decideAccess({
      expired,
      revoked: this.deps.revocations.has(claims.sid),
      authReachable: this.deps.reachability.reachable(),
      readOnlyRoute: opts.readOnlyRoute,
      iatMs: claims.iat * 1000,
      coverageStartMs: this.deps.revocations.coverageStartMs(),
    });
    if (decision.kind === 'admit') {
      return ok({ claims, actor: { kind: 'operator', id: claims.sub, stepUpAt: claims.stepUpAt }, readOnly: decision.readOnly });
    }
    if (decision.code === 'AUTH_SESSION_REVOKED') {
      return err({ error: gwError('AUTH_SESSION_REVOKED', 'the session was revoked'), clearCookies: true });
    }
    if (decision.code === 'BUS_UNAVAILABLE') {
      const until = new Date(readOnlyUntilMs(claims.exp, this.deps.readOnlyMaxMs)).toISOString();
      return err({ error: gwError('BUS_UNAVAILABLE', 'auth is unreachable; only the board is available', { readOnlyUntil: until }), clearCookies: false });
    }
    return err(notAuthenticated('AUTH_TOKEN_EXPIRED'));
  }

  /** The sid of a still-valid (not expired) token of this tenant, else null — the logout route (D128). */
  async sessionIdOf(accessToken: string | null): Promise<string | null> {
    if (accessToken === null) return null;
    const v = await this.deps.verifier.verify(accessToken, { acceptExpiredUpToMs: 0 });
    return v.ok && !v.value.expired && v.value.claims.tid === this.deps.tenantId ? v.value.claims.sid : null;
  }

  /** exp + GATEWAY_READONLY_MAX_MS of a token that still verifies (HttpReadOnlyDetails, contracts §7.5); else null. */
  async readOnlyUntil(accessToken: string | null): Promise<string | null> {
    if (accessToken === null) return null;
    const v = await this.deps.verifier.verify(accessToken, { acceptExpiredUpToMs: this.deps.readOnlyMaxMs });
    return v.ok ? new Date(readOnlyUntilMs(v.value.claims.exp, this.deps.readOnlyMaxMs)).toISOString() : null;
  }
}
```

The fakes:

`v2/services/gateway/test/fakes/access-token-verifier.fake.ts`:

```ts
import { err, ok, type Clock, type Result } from '@jeeta/kernel';
import type { AccessTokenClaims, AppError } from '@jeeta/contracts';
import type { AccessTokenVerifier, VerifiedAccess } from '../../src/application/ports/access-token-verifier.port';

const e = (code: AppError['code'], retriable = false): Result<never, AppError> => err({ code, message: code, retriable });

/** Opaque test tokens ("tok-<n>") mapped to claims; expiry judged on the injected clock like the real verifier. */
export class FakeAccessTokenVerifier implements AccessTokenVerifier {
  keysLoaded = true;
  private readonly tokens = new Map<string, AccessTokenClaims>();
  private n = 0;
  constructor(private readonly clock: Clock) {}

  issue(claims: AccessTokenClaims): string {
    this.n += 1;
    const token = `tok-${this.n}`;
    this.tokens.set(token, claims);
    return token;
  }

  verify(token: string | null, opts: { acceptExpiredUpToMs: number }): Promise<Result<VerifiedAccess, AppError>> {
    if (token === null || token === '') return Promise.resolve(e('AUTH_TOKEN_MISSING'));
    if (!this.keysLoaded) return Promise.resolve(e('AUTH_KEYS_UNAVAILABLE', true));
    const claims = this.tokens.get(token);
    if (claims === undefined) return Promise.resolve(e('AUTH_TOKEN_INVALID'));
    const overMs = this.clock.wallNow().getTime() - claims.exp * 1000;
    if (overMs <= 0) return Promise.resolve(ok({ claims, expired: false }));
    return Promise.resolve(overMs <= opts.acceptExpiredUpToMs ? ok({ claims, expired: true }) : e('AUTH_TOKEN_EXPIRED'));
  }
  keyCount(): number {
    return this.keysLoaded ? 1 : 0;
  }
  loadedAt(): string | null {
    return this.keysLoaded ? '2026-10-02T11:00:00.000Z' : null;
  }
}
```

`v2/services/gateway/test/fakes/scripted-command-bus.fake.ts`:

```ts
import { err, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse, RpcSubject } from '@jeeta/contracts';
import type { CallContext, CommandBus } from '../../src/application/ports/upstream.port';

type Reply = (data: unknown, ctx: CallContext) => Result<unknown, AppError> | Promise<Result<unknown, AppError>>;

/** CommandBus with scripted replies per subject; an unscripted subject answers BUS_UNAVAILABLE (no responder). */
export class ScriptedCommandBus implements CommandBus {
  readonly calls: Array<{ subject: string; data: unknown; ctx: CallContext }> = [];
  private readonly replies = new Map<string, Reply>();

  on<S extends RpcSubject>(subject: S, reply: (data: RpcRequest<S>, ctx: CallContext) => Result<RpcResponse<S>, AppError> | Promise<Result<RpcResponse<S>, AppError>>): this {
    this.replies.set(subject, reply as Reply);
    return this;
  }
  callsTo(subject: string): Array<{ data: unknown; ctx: CallContext }> {
    return this.calls.filter((c) => c.subject === subject);
  }
  async send<S extends RpcSubject>(subject: S, data: RpcRequest<S>, ctx: CallContext): Promise<Result<RpcResponse<S>, AppError>> {
    this.calls.push({ subject, data, ctx });
    const reply = this.replies.get(subject);
    if (reply === undefined) return err({ code: 'BUS_UNAVAILABLE', message: `no responder for ${subject}`, retriable: true });
    return (await reply(data, ctx)) as Result<RpcResponse<S>, AppError>;
  }
}
```

`v2/services/gateway/test/fakes/bus-status.fake.ts`:

```ts
import type { BusStatusSource } from '../../src/application/ports/bus-status.port';

export class FakeBusStatus implements BusStatusSource {
  connectedNow = true;
  reconnectCount = 0;
  connected(): boolean {
    return this.connectedNow;
  }
  reconnects(): number {
    return this.reconnectCount;
  }
}
```

`v2/services/gateway/test/fakes/monitor-http.fake.ts`:

```ts
import { err, type Result } from '@jeeta/kernel';
import type { AppError, MonitorSnapshot } from '@jeeta/contracts';
import type { MonitorHttp } from '../../src/application/ports/monitor-http.port';

export class FakeMonitorHttp implements MonitorHttp {
  snapshotResult: Result<MonitorSnapshot, AppError> = err({ code: 'BUS_UNAVAILABLE', message: 'monitor down', retriable: true });
  readonly streams: Array<{ onSnapshot: (s: MonitorSnapshot) => void; onError: (e: AppError) => void; stopped: boolean }> = [];
  snapshotCalls = 0;

  snapshot(): Promise<Result<MonitorSnapshot, AppError>> {
    this.snapshotCalls += 1;
    return Promise.resolve(this.snapshotResult);
  }
  stream(onSnapshot: (s: MonitorSnapshot) => void, onError: (e: AppError) => void): { stop(): void } {
    const s = { onSnapshot, onError, stopped: false };
    this.streams.push(s);
    return { stop: () => { s.stopped = true; } };
  }
  /** The open (not stopped) stream, if any. */
  open(): { onSnapshot: (s: MonitorSnapshot) => void; onError: (e: AppError) => void } | null {
    return this.streams.find((s) => !s.stopped) ?? null;
  }
}
```

`v2/services/gateway/test/fakes/sse-connection.fake.ts`:

```ts
import type { SseConnection } from '../../src/application/ports/sse-connection.port';

/** Records every chunk; `writable = false` makes write() report a full socket until drain(). */
export class FakeSseConnection implements SseConnection {
  readonly chunks: string[] = [];
  writable = true;
  pendingBytes = 0;
  ended = false;
  private drainCbs: Array<() => void> = [];
  private closeCbs: Array<() => void> = [];

  write(chunk: string): boolean {
    this.chunks.push(chunk);
    if (!this.writable) this.pendingBytes += chunk.length;
    return this.writable;
  }
  bufferedBytes(): number {
    return this.pendingBytes;
  }
  onDrain(cb: () => void): void {
    this.drainCbs.push(cb);
  }
  onClose(cb: () => void): void {
    this.closeCbs.push(cb);
  }
  end(): void {
    this.ended = true;
  }
  /** The socket accepted everything: flush and emit 'drain'. */
  drain(): void {
    this.writable = true;
    this.pendingBytes = 0;
    for (const cb of this.drainCbs) cb();
  }
  /** The browser went away. */
  disconnect(): void {
    for (const cb of this.closeCbs) cb();
  }
  /** Parsed frames ({ id, event, data }) in write order; comments and the retry preamble are skipped. */
  frames(): Array<{ id: string | null; event: string; data: unknown }> {
    const out: Array<{ id: string | null; event: string; data: unknown }> = [];
    for (const block of this.chunks.join('').split('\n\n')) {
      let id: string | null = null;
      let event = '';
      let data = '';
      for (const line of block.split('\n')) {
        if (line.startsWith('id: ')) id = line.slice(4);
        else if (line.startsWith('event: ')) event = line.slice(7);
        else if (line.startsWith('data: ')) data = line.slice(6);
      }
      if (event !== '') out.push({ id, event, data: JSON.parse(data) as unknown });
    }
    return out;
  }
}
```

`v2/services/gateway/test/fakes/feeds.fake.ts`:

```ts
import type { EventEnvelope, EventType, MonitorSnapshot } from '@jeeta/contracts';
import type { EventFeed, GatewayConsumer } from '../../src/application/ports/event-feed.port';
import type { LiveFeed } from '../../src/application/ports/live-feed.port';

export class FakeLiveFeed implements LiveFeed {
  private handler: ((s: MonitorSnapshot) => void) | null = null;
  subscribe(onSnapshot: (s: MonitorSnapshot) => void): Promise<{ stop(): Promise<void> }> {
    this.handler = onSnapshot;
    return Promise.resolve({ stop: () => { this.handler = null; return Promise.resolve(); } });
  }
  emit(s: MonitorSnapshot): void {
    this.handler?.(s);
  }
}

export class FakeEventFeed implements EventFeed {
  lastPull: string | null = null;
  private readonly handlers = new Map<GatewayConsumer, (e: EventEnvelope<EventType>) => Promise<void>>();
  start(consumer: GatewayConsumer, onEvent: (e: EventEnvelope<EventType>) => Promise<void>) {
    this.handlers.set(consumer, onEvent);
    return Promise.resolve({
      stop: () => { this.handlers.delete(consumer); return Promise.resolve(); },
      lastPullOkAt: () => this.lastPull,
    });
  }
  async deliver(consumer: GatewayConsumer, e: EventEnvelope<EventType>): Promise<void> {
    const h = this.handlers.get(consumer);
    if (h === undefined) throw new Error(`no consumer ${consumer}`);
    await h(e);
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/gateway test -- src/application/authenticate.spec.ts test/support/snapshot.spec.ts && pnpm typecheck`
Expected: PASS — `Tests: 8 passed, 8 total`; typecheck exits 0.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/services/gateway/src/application v2/services/gateway/test/fakes v2/services/gateway/test/support
git commit -m "feat(v2-gateway): add the gateway ports, fakes, authenticator and auth reachability"
cd v2
```

### Task 8: The request pipeline and the respond modes (contracts §7.1 steps 2–9, §7.2, §7.3, §7.5)

One generic handler for every `HTTP_ROUTES` row: route → CSRF triple → `Idempotency-Key` → request data → authentication by the route's `auth` → step-up from `STEP_UP` → validation against `RPC[subject].request` → one `CommandBus.send` → the reply turned into the HTTP response, setting or clearing cookies by the route's `respond`. Tokens enter and leave only through cookies; the envelope the gateway sends carries the operator actor, never a token. The gateway picks no fields and knows no service's codes: the data it forwards is what `RPC[subject].request` yields (so the optional `kvkkTransferConfirmed` of `PUT /api/settings/notice`, contracts §6.3(c) / plan 07, goes through), and a service's refusal (such as `CONV_KVKK_NOT_CONFIRMED` from `PUT /api/channel-accounts/:channelAccountId/ai`) passes through with `errorHttpStatus(code)` of contracts §1.7.

**Files:**
- Create: `v2/services/gateway/src/application/respond.ts`, `v2/services/gateway/src/application/request-pipeline.ts`
- Test: `v2/services/gateway/src/application/request-pipeline.spec.ts`

**Interfaces:**
- Consumes: `RPC`, `HTTP_ROUTES`, `STEP_UP_MAX_AGE_SEC`, `requiresStepUp(subject, data)`, `stepUpFresh(stepUpAtSec, nowSec, toleranceSec?)`, `type SessionTokens`, `type AccessGrant`, `type HttpSessionResponse`, `type HttpRoute`, `type InjectedField` from plan 01a — `v2/libs/contracts/src/index.ts`; `isUuidV7`, `assertNever` from plan 01a — `v2/libs/kernel/src/index.ts`; Tasks 2–7.
- Produces: `respond(input: RespondInput): ApiResponse`; `interface RequestPipelineDeps { routes; commands: CommandBus; authenticator: Authenticator; reachability: AuthReachability; busStatus: BusStatusSource; monitorHttp: MonitorHttp; ids: IdGenerator; clock: Clock; config: { publicOrigin: string; readOnlyMaxMs: number } }`, `class RequestPipeline { constructor(deps: RequestPipelineDeps); handle(req: ApiRequest): Promise<ApiResponse> }`.

- [ ] **Step 1: Write the failing test**

`v2/services/gateway/src/application/request-pipeline.spec.ts`:

```ts
import { FakeClock, SequenceIdGenerator, err, ok } from '@jeeta/kernel';
import { HTTP_ROUTES, RPC, type HttpErrorBody, type SessionTokens } from '@jeeta/contracts';
import { createRevocationSet } from '../domain/revocation-set';
import { AuthReachability } from './auth-reachability';
import { Authenticator } from './authenticate';
import type { ApiRequest, ApiResponse } from './http-types';
import { RequestPipeline } from './request-pipeline';
import { FakeAccessTokenVerifier } from '../../test/fakes/access-token-verifier.fake';
import { FakeBusStatus } from '../../test/fakes/bus-status.fake';
import { FakeMonitorHttp } from '../../test/fakes/monitor-http.fake';
import { ScriptedCommandBus } from '../../test/fakes/scripted-command-bus.fake';
import { OPERATOR, SESSION, TENANT, claimsAt } from '../../test/support/claims';
import { sampleSnapshot } from '../../test/support/snapshot';

const START = '2026-10-02T12:00:00.000Z';
const NOW_MS = Date.parse(START);
const NOW_SEC = NOW_MS / 1000;
const ORIGIN = 'https://console.example.com';
const KEY = '01900000-0000-7000-8000-00000000c001';
const iso = (ms: number) => new Date(ms).toISOString();
const ACCESS_JWT = 'eyJhbGciOiJFZERTQSJ9.eyJzdWIiOiJ4In0.c2ln';
const REFRESH = 'R'.repeat(43);
const tokens: SessionTokens = {
  accessToken: ACCESS_JWT, accessTokenExpiresAt: iso(NOW_MS + 600_000),
  session: { sessionId: SESSION, method: 'TOTP', authTime: iso(NOW_MS), stepUpAt: null, expiresAt: iso(NOW_MS + 30 * 86_400_000) },
  operator: { id: OPERATOR, email: 'operator@example.com', name: 'Operator', twoFactorEnabled: true, lastLoginAt: null },
  refreshToken: REFRESH, refreshTokenExpiresAt: iso(NOW_MS + 30 * 86_400_000),
};

function setup() {
  const clock = new FakeClock(START);
  const verifier = new FakeAccessTokenVerifier(clock);
  const revocations = createRevocationSet({ startedAtMs: NOW_MS - 3_600_000, readOnlyMaxMs: 3_600_000 });
  revocations.markStartQuery(true, NOW_MS - 3_600_000);
  const busStatus = new FakeBusStatus();
  const reachability = new AuthReachability(busStatus);
  const authenticator = new Authenticator({ verifier, revocations, reachability, clock, tenantId: TENANT, readOnlyMaxMs: 3_600_000 });
  const bus = new ScriptedCommandBus();
  const monitorHttp = new FakeMonitorHttp();
  const pipeline = new RequestPipeline({
    routes: HTTP_ROUTES, commands: bus, authenticator, reachability, busStatus, monitorHttp,
    ids: new SequenceIdGenerator(clock), clock, config: { publicOrigin: ORIGIN, readOnlyMaxMs: 3_600_000 },
  });
  const token = (stepUpAt = 0) => verifier.issue(claimsAt(NOW_SEC, { stepUpAt }));
  return { clock, verifier, revocations, busStatus, bus, monitorHttp, pipeline, token };
}

interface Opts { q?: unknown; body?: unknown; access?: string | null; refresh?: string | null; key?: string; csrf?: boolean; ua?: string }
function req(method: string, path: string, o: Opts = {}): ApiRequest {
  const stateChanging = method !== 'GET';
  const csrf = o.csrf ?? stateChanging;
  return {
    method, path, query: o.q === undefined ? null : JSON.stringify(o.q), requestId: '01900000-0000-7000-8000-0000000000e1',
    headers: {
      ...(csrf ? { xRequestedWith: 'jeeta-console', origin: ORIGIN, secFetchSite: 'same-origin' } : {}),
      ...(o.key !== undefined ? { idempotencyKey: o.key } : {}),
      ...(o.body !== undefined ? { contentType: 'application/json' } : {}),
      ...(o.ua !== undefined ? { userAgent: o.ua } : {}),
    },
    credentials: { accessToken: o.access ?? null, refreshToken: o.refresh ?? null },
    body: o.body === undefined ? null : JSON.stringify(o.body),
  };
}
const errOf = (r: ApiResponse) => (r.body.kind === 'json' ? (r.body.value as HttpErrorBody).error : null);

describe('RequestPipeline — routing, CSRF, idempotency (contracts §7.1 steps 2–4)', () => {
  it('an unknown /api path is 404 GATEWAY_ROUTE_NOT_FOUND', async () => {
    const r = await setup().pipeline.handle(req('GET', '/api/nope'));
    expect([r.status, errOf(r)?.code]).toEqual([404, 'GATEWAY_ROUTE_NOT_FOUND']);
  });

  it('a state change without the CSRF triple is refused before anything else', async () => {
    const { pipeline, bus, token } = setup();
    const r = await pipeline.handle(req('POST', '/api/monitor/alerts/test', { csrf: false, access: token(), key: KEY, body: { channel: 'NTFY' } }));
    expect([r.status, errOf(r)?.code, errOf(r)?.details]).toEqual([403, 'GATEWAY_CSRF_REJECTED', { failed: 'X_REQUESTED_WITH' }]);
    expect(bus.calls).toHaveLength(0);
  });

  it('commands outside /api/auth need a UUIDv7 Idempotency-Key, which becomes the envelope key', async () => {
    const { pipeline, bus, token } = setup();
    bus.on('v2.monitor.cmd.test-alert', () => ok({
      id: KEY, incidentId: null, conversationId: null, kind: 'TEST', channel: 'NTFY', severity: null, status: 'SENT',
      suppressedReason: null, reasonCode: 'TEST', errorCode: null, durationMs: 12, createdAt: START,
    }));
    const missing = await pipeline.handle(req('POST', '/api/monitor/alerts/test', { access: token(), body: { channel: 'NTFY' } }));
    expect(errOf(missing)?.details).toEqual({ reason: 'IDEMPOTENCY_KEY_MISSING' });
    const bad = await pipeline.handle(req('POST', '/api/monitor/alerts/test', { access: token(), key: 'abc', body: { channel: 'NTFY' } }));
    expect(errOf(bad)?.details).toEqual({ reason: 'IDEMPOTENCY_KEY' });
    const good = await pipeline.handle(req('POST', '/api/monitor/alerts/test', { access: token(), key: KEY, body: { channel: 'NTFY' } }));
    expect(good.status).toBe(200);
    expect(bus.callsTo('v2.monitor.cmd.test-alert')[0]?.ctx.idempotencyKey).toBe(KEY);
  });

  it('auth routes mint a key when none is sent; queries carry none', async () => {
    const { pipeline, bus, token } = setup();
    bus.on('v2.auth.cmd.login', () => ok({ next: 'TOTP', challengeToken: 'c'.repeat(43), challengeExpiresAt: START }));
    await pipeline.handle(req('POST', '/api/auth/login', { body: { email: 'operator@example.com', password: 'pw' }, ua: 'UA' }));
    const login = bus.callsTo('v2.auth.cmd.login')[0];
    expect(login?.ctx.idempotencyKey).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-7/);
    expect(login?.ctx.actor).toEqual({ kind: 'system', id: 'gateway:anonymous' });
    expect(login?.data).toEqual({ email: 'operator@example.com', password: 'pw', userAgent: 'UA' });
    bus.on('v2.monitor.q.incidents', () => ok({ incidents: [], nextCursor: null }));
    await pipeline.handle(req('GET', '/api/monitor/incidents', { access: token(), q: { limit: 5 } }));
    const q = bus.callsTo('v2.monitor.q.incidents')[0];
    expect(q?.ctx.idempotencyKey).toBeNull();
    expect(q?.data).toEqual({ state: null, cursor: null, limit: 5 });  // parsed with the schema's defaults
  });
});

describe('RequestPipeline — authentication, data, step-up, validation (steps 5–8)', () => {
  it('an access route without a cookie is 401 with the AUTH_TOKEN_* cause; a revoked session clears both cookies', async () => {
    const { pipeline, revocations, token } = setup();
    const a = await pipeline.handle(req('GET', '/api/auth/me'));
    expect([a.status, errOf(a)?.code, errOf(a)?.details]).toEqual([401, 'GATEWAY_NOT_AUTHENTICATED', { cause: 'AUTH_TOKEN_MISSING' }]);
    revocations.add(SESSION, NOW_MS);
    const b = await pipeline.handle(req('GET', '/api/auth/me', { access: token() }));
    expect([b.status, errOf(b)?.code]).toEqual([401, 'AUTH_SESSION_REVOKED']);
    expect(b.cookies.every((c) => c.endsWith('Max-Age=0'))).toBe(true);
  });

  it('injects sessionId from the token, sends the operator actor, and never forwards the access token', async () => {
    const { pipeline, bus, token } = setup();
    bus.on('v2.auth.q.me', () => ok({
      operator: tokens.operator, session: tokens.session, riskAcceptances: [], metaRiskAccepted: false,
    }));
    const t = token(NOW_SEC - 20);
    const r = await pipeline.handle(req('GET', '/api/auth/me', { access: t }));
    expect(r.status).toBe(200);
    const call = bus.callsTo('v2.auth.q.me')[0];
    expect(call?.data).toEqual({ sessionId: SESSION });
    expect(call?.ctx).toEqual({ correlationId: '01900000-0000-7000-8000-0000000000e1', causationId: null,
      actor: { kind: 'operator', id: OPERATOR, stepUpAt: NOW_SEC - 20 }, idempotencyKey: null });
    expect(JSON.stringify(bus.calls)).not.toContain(t);
  });

  it('refuses client-supplied injected or path keys', async () => {
    const { pipeline, bus, token } = setup();
    const r = await pipeline.handle(req('POST', '/api/auth/step-up', { access: token(), body: { code: '123456', sessionId: SESSION } }));
    expect([r.status, errOf(r)?.details]).toEqual([400, { reason: 'RESERVED_KEY', key: 'sessionId' }]);
    expect(bus.calls).toHaveLength(0);
  });

  it('a step-up-flagged command with a stale, zero or future stepUpAt is 403 and never published', async () => {
    const { pipeline, bus, token } = setup();
    bus.on('v2.auth.cmd.record-risk-acceptance', () => ok({ id: KEY, item: 'META_TERMS_PHONE_CHANNELS', operatorId: OPERATOR, statementVersion: '2026-10-02', acceptedAt: START }));
    const body = { item: 'META_TERMS_PHONE_CHANNELS', statementVersion: '2026-10-02', statementSha256: 'a'.repeat(64) };
    for (const stepUpAt of [0, NOW_SEC - 301, NOW_SEC + 6]) {
      const r = await pipeline.handle(req('POST', '/api/auth/risk-acceptance', { access: token(stepUpAt), key: KEY, body }));
      expect([stepUpAt, r.status, errOf(r)?.code, errOf(r)?.details]).toEqual([stepUpAt, 403, 'STEP_UP_REQUIRED', { maxAgeSec: 300 }]);
    }
    expect(bus.calls).toHaveLength(0);
    for (const stepUpAt of [NOW_SEC - 300, NOW_SEC + 5]) {
      const r = await pipeline.handle(req('POST', '/api/auth/risk-acceptance', { access: token(stepUpAt), key: KEY, body }));
      expect([stepUpAt, r.status]).toEqual([stepUpAt, 200]);
    }
  });

  it('conditional step-up flags: TOTP via session, maintenance over 1 h, enabling an account AI', async () => {
    const { pipeline, bus, token } = setup();
    const stale = token(0);
    const enrolChallenge = await pipeline.handle(req('POST', '/api/auth/totp/enrol', { body: { via: 'challenge', challengeToken: 'c'.repeat(43) } }));
    expect(errOf(enrolChallenge)?.code).toBe('BUS_UNAVAILABLE');      // admitted (no responder scripted), no step-up, no cookie needed
    expect(bus.callsTo('v2.auth.cmd.totp-enrol')[0]?.data).toEqual({ via: 'challenge', challengeToken: 'c'.repeat(43) });
    const enrolSession = await pipeline.handle(req('POST', '/api/auth/totp/enrol', { access: stale, body: { via: 'session' } }));
    expect(errOf(enrolSession)?.code).toBe('STEP_UP_REQUIRED');
    const window = (minutes: number) => ({ action: 'create', checkIds: ['monitor.tcp:nats-client'], startsAt: START, endsAt: iso(NOW_MS + minutes * 60_000), reason: 'bakım' });
    expect(errOf(await pipeline.handle(req('POST', '/api/monitor/maintenance', { access: stale, key: KEY, body: window(61) })))?.code).toBe('STEP_UP_REQUIRED');
    expect(errOf(await pipeline.handle(req('POST', '/api/monitor/maintenance', { access: stale, key: KEY, body: window(60) })))?.code).toBe('BUS_UNAVAILABLE');
    const acc = '01900000-0000-7000-8000-00000000a001';
    expect(errOf(await pipeline.handle(req('PUT', `/api/channel-accounts/${acc}/ai`, { access: stale, key: KEY, body: { enabled: true, confirm: true } })))?.code).toBe('STEP_UP_REQUIRED');
    expect(errOf(await pipeline.handle(req('PUT', `/api/channel-accounts/${acc}/ai`, { access: stale, key: KEY, body: { enabled: false, confirm: false } })))?.code).toBe('BUS_UNAVAILABLE');
  });

  it('data failing RPC[subject].request is 400 with the zod issues, and nothing is sent; accepted data goes on exactly as the schema yields it', async () => {
    const { pipeline, bus, token } = setup();
    const r = await pipeline.handle(req('POST', '/api/auth/login', { body: { email: 'not-an-address', password: 'pw' } }));
    expect([r.status, errOf(r)?.code]).toEqual([400, 'COMMON_VALIDATION_FAILED']);
    expect(Array.isArray(errOf(r)?.details?.['issues'])).toBe(true);
    expect(bus.calls).toHaveLength(0);
    // PUT /api/settings/notice: the gateway picks no fields of its own, so the optional kvkkTransferConfirmed of
    // ConvSetNoticeSettingsRequestSchema (contracts §6.3(c), plan 07; spec §7.3 "KVKK kapısı") reaches conversation unchanged
    const notice = { aiNoticeText: 'Bu yanıtı bir yapay zekâ asistanı yazdı.', privacyNoticeUrl: 'https://example.com/aydinlatma', kvkkTransferConfirmed: true };
    await pipeline.handle(req('PUT', '/api/settings/notice', { access: token(), key: KEY, body: notice }));
    expect(bus.callsTo('v2.conversation.cmd.set-notice-settings')[0]?.data).toEqual(RPC['v2.conversation.cmd.set-notice-settings'].request.parse(notice));
  });

  it('a body that is not JSON-typed or not an object is 400 (G5)', async () => {
    const { pipeline } = setup();
    const r = await pipeline.handle({ ...req('POST', '/api/auth/login', { body: {} }), body: '[1]' });
    expect(errOf(r)?.details).toEqual({ reason: 'NOT_A_JSON_OBJECT' });
  });
});

describe('RequestPipeline — respond modes and cookies (step 9, contracts §7.2)', () => {
  it('session: sets both cookies from SessionTokens; the body carries no token', async () => {
    const { pipeline, bus } = setup();
    bus.on('v2.auth.cmd.complete-2fa', () => ok(tokens));
    const r = await pipeline.handle(req('POST', '/api/auth/2fa', { body: { method: 'TOTP', challengeToken: 'c'.repeat(43), code: '123456' } }));
    expect(r.status).toBe(200);
    expect(r.cookies).toEqual([
      `__Host-jeeta_at=${ACCESS_JWT}; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age=4200`,
      `__Secure-jeeta_rt=${REFRESH}; HttpOnly; Secure; SameSite=Strict; Path=/api/auth; Max-Age=2592000`,
    ]);
    expect(r.body).toEqual({ kind: 'json', value: { accessTokenExpiresAt: tokens.accessTokenExpiresAt, session: tokens.session, operator: tokens.operator } });
    expect(JSON.stringify(r.body)).not.toContain(ACCESS_JWT);
    expect(JSON.stringify(r.body)).not.toContain(REFRESH);
  });

  it('step-up: replaces only the access cookie', async () => {
    const { pipeline, bus, token } = setup();
    const { refreshToken: _r, refreshTokenExpiresAt: _e, ...grant } = tokens;
    bus.on('v2.auth.cmd.step-up', () => ok(grant));
    const r = await pipeline.handle(req('POST', '/api/auth/step-up', { access: token(), body: { code: '654321' } }));
    expect(r.cookies).toHaveLength(1);
    expect(r.cookies[0]).toMatch(/^__Host-jeeta_at=/);
    expect(bus.callsTo('v2.auth.cmd.step-up')[0]?.data).toEqual({ code: '654321', sessionId: SESSION });
  });

  it('refresh: needs the refresh cookie; a dead refresh token clears both cookies; BUS_UNAVAILABLE keeps them', async () => {
    const { pipeline, bus, token } = setup();
    const missing = await pipeline.handle(req('POST', '/api/auth/refresh', { body: {} }));
    expect([missing.status, errOf(missing)?.code]).toEqual([401, 'GATEWAY_REFRESH_COOKIE_MISSING']);
    const access = token();
    const down = await pipeline.handle(req('POST', '/api/auth/refresh', { refresh: REFRESH, access }));
    expect([down.status, errOf(down)?.code, down.cookies]).toEqual([503, 'BUS_UNAVAILABLE', []]);
    expect(errOf(down)?.details).toEqual({ readOnlyUntil: iso((NOW_SEC + 590) * 1000 + 3_600_000) });
    bus.on('v2.auth.cmd.refresh', () => err({ code: 'AUTH_REFRESH_REUSED', message: 'reuse', retriable: false }));
    const reused = await pipeline.handle(req('POST', '/api/auth/refresh', { refresh: REFRESH, ua: 'UA' }));
    expect([reused.status, reused.cookies.length]).toEqual([401, 2]);
    expect(bus.callsTo('v2.auth.cmd.refresh').at(-1)?.data).toEqual({ refreshToken: REFRESH, userAgent: 'UA' });
    bus.on('v2.auth.cmd.refresh', () => err({ code: 'COMMON_REPLY_EXPIRED', message: 'expired', retriable: false }));
    expect((await pipeline.handle(req('POST', '/api/auth/refresh', { refresh: REFRESH }))).cookies).toHaveLength(2);
  });

  it('logout: no credentials → no bus call; otherwise refresh cookie + still-valid sid as the system actor; always clears', async () => {
    const { pipeline, bus, token } = setup();
    const none = await pipeline.handle(req('POST', '/api/auth/logout'));
    expect([none.status, none.body, none.cookies.length]).toEqual([200, { kind: 'json', value: { revoked: false } }, 2]);
    expect(bus.calls).toHaveLength(0);
    bus.on('v2.auth.cmd.logout', () => ok({ revoked: true }));
    const r = await pipeline.handle(req('POST', '/api/auth/logout', { refresh: REFRESH, access: token() }));
    expect([r.status, r.cookies.length]).toEqual([200, 2]);
    const call = bus.callsTo('v2.auth.cmd.logout')[0];
    expect(call?.data).toEqual({ refreshToken: REFRESH, sessionId: SESSION });
    expect(call?.ctx.actor).toEqual({ kind: 'system', id: 'gateway:anonymous' });
  });

  it('totp-enable clears both cookies on the session arm only; revokes-all routes clear them', async () => {
    const { pipeline, bus, token } = setup();
    bus.on('v2.auth.cmd.totp-enable', () => ok({ backupCodes: Array.from({ length: 10 }, (_, i) => `${i}`.padStart(10, 'a')), revokedSessions: 0 }));
    const viaChallenge = await pipeline.handle(req('POST', '/api/auth/totp/enable', { body: { via: 'challenge', challengeToken: 'c'.repeat(43), code: '123456' } }));
    expect([viaChallenge.status, viaChallenge.cookies]).toEqual([200, []]);
    const viaSession = await pipeline.handle(req('POST', '/api/auth/totp/enable', { access: token(NOW_SEC - 10), body: { via: 'session', challengeToken: 'c'.repeat(43), code: '123456' } }));
    expect(viaSession.cookies).toHaveLength(2);
    bus.on('v2.auth.cmd.change-password', () => ok({ revokedSessions: 1 }));
    const pw = await pipeline.handle(req('POST', '/api/auth/password', { access: token(NOW_SEC - 10), body: { currentPassword: 'a', newPassword: 'b'.repeat(12) } }));
    expect([pw.status, pw.cookies.length]).toEqual([200, 2]);
  });

  it('evidence: answers image bytes with the capture headers (the CSP forbids data: images, D45)', async () => {
    const { pipeline, bus, token } = setup();
    const ev = '01900000-0000-7000-8000-00000000d001';
    bus.on('v2.phone.q.evidence', () => ok({ evidenceId: ev, kind: 'SCREENSHOT', capturedAt: START, intentId: null, mime: 'image/png', imageBase64: 'AAEC' }));
    const r = await pipeline.handle(req('GET', `/api/phone/evidence/${ev}`, { access: token() }));
    expect(r.body.kind === 'bytes' && [r.body.contentType, [...r.body.bytes]]).toEqual(['image/png', [0, 1, 2]]);
    expect(r.headers).toEqual({ 'X-Jeeta-Captured-At': START, 'Cache-Control': 'no-store' });
  });

  it('upstream errors pass through with their HTTP status', async () => {
    const { pipeline, bus, token } = setup();
    bus.on('v2.monitor.cmd.ack-incident', () => err({ code: 'MONITOR_INCIDENT_NOT_FOUND', message: 'no such incident', retriable: false }));
    const id = '01900000-0000-7000-8000-00000000f001';
    const r = await pipeline.handle(req('POST', `/api/monitor/incidents/${id}/ack`, { access: token(), key: KEY, body: { note: null } }));
    expect([r.status, errOf(r)?.code]).toEqual([404, 'MONITOR_INCIDENT_NOT_FOUND']);
    expect(bus.callsTo('v2.monitor.cmd.ack-incident')[0]?.data).toEqual({ note: null, incidentId: id });
  });
});

describe('RequestPipeline — the read-only window (contracts §7.5)', () => {
  it('bus down + expired token: monitor queries admitted, the snapshot served over HTTP, state changes 503', async () => {
    const { pipeline, busStatus, monitorHttp, clock, token } = setup();
    monitorHttp.snapshotResult = ok(sampleSnapshot());
    const t = token();
    await clock.advance(1_200_000);                                  // exp passed 610 s ago
    expect(errOf(await pipeline.handle(req('GET', '/api/monitor/snapshot', { access: t })))?.code).toBe('GATEWAY_NOT_AUTHENTICATED');
    busStatus.connectedNow = false;
    const snap = await pipeline.handle(req('GET', '/api/monitor/snapshot', { access: t }));
    expect([snap.status, monitorHttp.snapshotCalls]).toEqual([200, 1]);
    const incidents = await pipeline.handle(req('GET', '/api/monitor/incidents', { access: t }));
    expect(errOf(incidents)?.code).toBe('BUS_UNAVAILABLE');            // admitted; the bus itself is down
    const change = await pipeline.handle(req('POST', '/api/monitor/alerts/test', { access: t, key: KEY, body: { channel: 'NTFY' } }));
    expect([change.status, errOf(change)?.code]).toEqual([503, 'BUS_UNAVAILABLE']);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/gateway test -- src/application/request-pipeline.spec.ts`
Expected: FAIL — `Cannot find module './request-pipeline' from 'src/application/request-pipeline.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/gateway/src/application/respond.ts`:

```ts
import { assertNever, type Result } from '@jeeta/kernel';
import type { AccessGrant, AppError, HttpRoute, HttpSessionResponse, SessionTokens } from '@jeeta/contracts';
import { accessCookie, clearAuthCookies, refreshCookie } from '../domain/cookies';
import { errorResponse, jsonResponse, type ApiResponse } from './http-types';

export interface RespondInput {
  route: HttpRoute;
  /** The request data as sent (respond 'totp-enable' reads its `via`). */
  data: Record<string, unknown>;
  result: Result<unknown, AppError>;
  requestId: string;
  nowMs: number;
  readOnlyMaxMs: number;
  /** HttpReadOnlyDetails.readOnlyUntil for a refresh answered BUS_UNAVAILABLE (contracts §7.5). */
  readOnlyUntil: string | null;
}

/** Contracts §7.2: any of these means the session is gone — clear both cookies. */
const SESSION_GONE: ReadonlySet<string> = new Set(['AUTH_REFRESH_INVALID', 'AUTH_REFRESH_EXPIRED', 'AUTH_REFRESH_REUSED', 'AUTH_SESSION_REVOKED']);

const sessionBody = (g: AccessGrant): HttpSessionResponse => ({
  accessTokenExpiresAt: g.accessTokenExpiresAt, session: g.session, operator: g.operator,
});

function decodeBase64(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i += 1) out[i] = bin.charCodeAt(i);
  return out;
}

function evidence(route: HttpRoute, value: unknown): ApiResponse {
  const v = value as { mime: string; imageBase64: string; capturedAt: string; screenClass?: string | null; foregroundPackage?: string | null };
  const headers: Record<string, string> = { 'X-Jeeta-Captured-At': v.capturedAt, 'Cache-Control': 'no-store' };
  if (route.subject === 'v2.phone.q.screen') {
    headers['X-Jeeta-Screen-Class'] = v.screenClass ?? '';
    headers['X-Jeeta-Foreground-Package'] = v.foregroundPackage ?? '';
  }
  return { status: 200, headers, cookies: [], body: { kind: 'bytes', contentType: v.mime, bytes: decodeBase64(v.imageBase64) } };
}

/** Contracts §7.3 `respond` mappings and the §7.2 clearing rules. */
export function respond(input: RespondInput): ApiResponse {
  const { route, result } = input;
  if (!result.ok) {
    const e = result.error;
    const isRefresh = route.subject === 'v2.auth.cmd.refresh';
    const clear = SESSION_GONE.has(e.code) || (isRefresh && e.code === 'COMMON_REPLY_EXPIRED') || route.respond === 'logout';
    const error = isRefresh && e.code === 'BUS_UNAVAILABLE' ? { ...e, details: { ...e.details, readOnlyUntil: input.readOnlyUntil } } : e;
    return errorResponse(error, input.requestId, clear ? clearAuthCookies() : []);
  }
  const value = result.value;
  switch (route.respond) {
    case 'json':
      return jsonResponse(value);
    case 'session': {
      const t = value as SessionTokens;
      return jsonResponse(sessionBody(t), [
        accessCookie(t.accessToken, Date.parse(t.accessTokenExpiresAt), input.nowMs, input.readOnlyMaxMs),
        refreshCookie(t.refreshToken, Date.parse(t.refreshTokenExpiresAt), input.nowMs),
      ]);
    }
    case 'step-up': {
      const g = value as AccessGrant;
      return jsonResponse(sessionBody(g), [accessCookie(g.accessToken, Date.parse(g.accessTokenExpiresAt), input.nowMs, input.readOnlyMaxMs)]);
    }
    case 'logout':
    case 'revokes-all':
      return jsonResponse(value, clearAuthCookies());
    case 'totp-enable':
      return jsonResponse(value, input.data['via'] === 'session' ? clearAuthCookies() : []);
    case 'evidence':
      return evidence(route, value);
    default:
      return assertNever(route.respond);
  }
}
```

`v2/services/gateway/src/application/request-pipeline.ts`:

```ts
import { isUuidV7, type Clock, type IdGenerator, type Result } from '@jeeta/kernel';
import {
  RPC, STEP_UP_MAX_AGE_SEC, requiresStepUp, stepUpFresh,
  type AppError, type ErrorCode, type HttpRoute, type InjectedField,
} from '@jeeta/contracts';
import { clearAuthCookies } from '../domain/cookies';
import { checkCsrf, isStateChanging } from '../domain/csrf';
import { buildRequestData, cutUserAgent, readSourceObject } from '../domain/request-data';
import { matchRoute } from '../domain/route-match';
import type { AuthReachability } from './auth-reachability';
import type { AuthenticatedSession, Authenticator } from './authenticate';
import { errorResponse, gwError, jsonResponse, type ApiRequest, type ApiResponse } from './http-types';
import type { BusStatusSource } from './ports/bus-status.port';
import type { MonitorHttp } from './ports/monitor-http.port';
import type { CallContext, CommandBus } from './ports/upstream.port';
import { respond } from './respond';

/** The one method of a zod schema the pipeline needs, without importing zod into the core (spec §6.1). */
interface SafeParser {
  safeParse(value: unknown): { success: true; data: unknown } | { success: false; error: { issues: ReadonlyArray<unknown> } };
}

export interface RequestPipelineDeps {
  routes: ReadonlyArray<HttpRoute>;
  commands: CommandBus;
  authenticator: Authenticator;
  reachability: AuthReachability;
  busStatus: BusStatusSource;
  monitorHttp: MonitorHttp;
  ids: IdGenerator;
  clock: Clock;
  config: { publicOrigin: string; readOnlyMaxMs: number };
}

/** Contracts §7.1 steps 2–9 (step 1, the Access check, runs earlier at the edge for every path). */
export class RequestPipeline {
  constructor(private readonly deps: RequestPipelineDeps) {}

  async handle(req: ApiRequest): Promise<ApiResponse> {
    const rid = req.requestId;
    const fail = (code: ErrorCode, message: string, details?: Record<string, unknown>): ApiResponse =>
      errorResponse(gwError(code, message, details), rid);

    // 2. route
    const match = matchRoute(this.deps.routes, req.method, req.path);
    if (match === null) return fail('GATEWAY_ROUTE_NOT_FOUND', 'no such route');
    const { route, params } = match;

    // 3. CSRF triple on state changes
    if (isStateChanging(req.method)) {
      const csrf = checkCsrf({
        xRequestedWith: req.headers.xRequestedWith, origin: req.headers.origin,
        secFetchSite: req.headers.secFetchSite, publicOrigin: this.deps.config.publicOrigin,
      });
      if (!csrf.ok) return fail('GATEWAY_CSRF_REJECTED', 'cross-site request refused', { failed: csrf.failed });
    }

    // 4. Idempotency-Key (commands only; minted on /api/auth/* when absent, D127)
    let idempotencyKey: string | null = null;
    if (RPC[route.subject].kind === 'cmd') {
      const header = req.headers.idempotencyKey;
      if (header !== undefined && header !== '') {
        if (!isUuidV7(header)) return fail('COMMON_VALIDATION_FAILED', 'Idempotency-Key must be a UUIDv7', { reason: 'IDEMPOTENCY_KEY' });
        idempotencyKey = header;
      } else if (route.path.startsWith('/api/auth/')) {
        idempotencyKey = this.deps.ids.next();
      } else {
        return fail('COMMON_VALIDATION_FAILED', 'Idempotency-Key is required', { reason: 'IDEMPOTENCY_KEY_MISSING' });
      }
    }

    // 6a. the request's own data (needed for `via` before authentication)
    const source = readSourceObject(req.method, req.query, req.body, req.headers.contentType);
    if (!source.ok) return fail('COMMON_VALIDATION_FAILED', 'request data must be a JSON object', { reason: source.reason });

    // 5. authentication by the route's auth
    const mode = route.auth === 'challenge-or-access' ? (source.value['via'] === 'challenge' ? 'none' : 'access') : route.auth;
    let session: AuthenticatedSession | null = null;
    if (mode === 'access') {
      const a = await this.deps.authenticator.authenticate(req.credentials.accessToken, { readOnlyRoute: route.readOnly });
      if (!a.ok) return errorResponse(a.error.error, rid, a.error.clearCookies ? clearAuthCookies() : []);
      session = a.value;
    } else if (mode === 'refresh' && req.credentials.refreshToken === null) {
      return fail('GATEWAY_REFRESH_COOKIE_MISSING', 'the refresh cookie is missing');
    }

    // 6b. path parameters + injected fields
    const apply: ReadonlyArray<InjectedField> = route.auth === 'challenge-or-access' && mode === 'none' ? [] : route.inject;
    const sessionId = session !== null
      ? session.claims.sid
      : apply.includes('sessionId') ? await this.deps.authenticator.sessionIdOf(req.credentials.accessToken) : null;
    const built = buildRequestData({
      route, params, source: source.value, apply,
      injected: { sessionId, userAgent: cutUserAgent(req.headers.userAgent), refreshToken: req.credentials.refreshToken },
    });
    if (!built.ok) return fail('COMMON_VALIDATION_FAILED', 'request data uses a reserved field', { reason: built.reason, key: built.key });
    const data = built.data;

    // 7. step-up (gateway tolerance 0, spec §7.1)
    if (requiresStepUp(route.subject, data)) {
      const nowSec = Math.floor(this.deps.clock.wallNow().getTime() / 1000);
      if (session === null || !stepUpFresh(session.claims.stepUpAt, nowSec)) {
        return fail('STEP_UP_REQUIRED', 'a fresh TOTP step-up is required', { maxAgeSec: STEP_UP_MAX_AGE_SEC });
      }
    }

    // logout with nothing to revoke: no bus call (contracts §7.3)
    if (route.respond === 'logout' && data['refreshToken'] === null && data['sessionId'] === null) {
      return jsonResponse({ revoked: false }, clearAuthCookies());
    }
    // the board while the bus is down (spec §7.6 HTTP exception, contracts §7.5)
    if (route.subject === 'v2.monitor.q.snapshot' && !this.deps.busStatus.connected()) {
      const s = await this.deps.monitorHttp.snapshot();
      return s.ok ? jsonResponse(s.value) : errorResponse(s.error, rid);
    }

    // 8. validate, then one bus call; the token never leaves the gateway (spec §6.3)
    const parsed = (RPC[route.subject].request as unknown as SafeParser).safeParse(data);
    if (!parsed.success) return fail('COMMON_VALIDATION_FAILED', 'request data failed its schema', { issues: parsed.error.issues });
    const ctx: CallContext = {
      correlationId: rid, causationId: null, idempotencyKey,
      actor: session !== null ? session.actor : { kind: 'system', id: 'gateway:anonymous' },
    };
    const result: Result<unknown, AppError> = await this.deps.commands.send(route.subject, parsed.data as never, ctx);
    if (route.subject.startsWith('v2.auth.')) this.deps.reachability.record(result);

    // 9. respond
    const readOnlyUntil = route.subject === 'v2.auth.cmd.refresh' && !result.ok && result.error.code === 'BUS_UNAVAILABLE'
      ? await this.deps.authenticator.readOnlyUntil(req.credentials.accessToken)
      : null;
    return respond({
      route, data, result, requestId: rid, nowMs: this.deps.clock.wallNow().getTime(),
      readOnlyMaxMs: this.deps.config.readOnlyMaxMs, readOnlyUntil,
    });
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/gateway test -- src/application/request-pipeline.spec.ts && pnpm typecheck && pnpm lint`
Expected: PASS — `Tests: 19 passed, 19 total`; typecheck and lint exit 0.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/services/gateway/src/application/respond.ts v2/services/gateway/src/application/request-pipeline.ts v2/services/gateway/src/application/request-pipeline.spec.ts
git commit -m "feat(v2-gateway): map HTTP routes to bus requests with CSRF, step-up and cookie rules"
cd v2
```

### Task 9: The revocation tracker (contracts §6.7(c), (d))

Fills the revocation set at start with `v2.auth.q.revoked-sessions { since: now − 75 min }` (paged on `truncated`, retried every 5 s while auth is down), keeps it current from the durable consumer `gateway--auth` (which also delivers the revocations made while the gateway was down), and closes every open stream of a revoked session at once.

**Files:**
- Create: `v2/services/gateway/src/application/revocation-tracker.ts`
- Test: `v2/services/gateway/src/application/revocation-tracker.spec.ts`

**Interfaces:**
- Consumes: `SessionRevokedSchema`, `type EventEnvelope`, `type EventType` from plan 01a — `v2/libs/contracts/src/index.ts`; `CommandBus` (Task 7 `upstream.port.ts`); `EventFeed` (Task 7); `AuthReachability.record(outcome)` (Task 7); `RevocationSet`, `REVOCATION_LOOKBACK_MS` (Task 4).
- Produces: `interface SessionStreams { closeSession(sessionId: string): void }`, `START_QUERY_RETRY_MS = 5_000`, `interface RevocationTrackerDeps { commands; events; revocations; reachability: AuthReachability; streams; ids; clock; scheduler }`, `class RevocationTracker { constructor(deps: RevocationTrackerDeps); start(): Promise<void>; stop(): Promise<void>; sync(nowMs: number): void; startQueryDone(): boolean }`. Every start-query outcome is recorded in `AuthReachability` (contracts §7.5: "the last call to an auth subject"), so a gateway that starts while auth is down knows it before the console's first refresh, and the 5 s retry is what tells it that auth is back.

- [ ] **Step 1: Write the failing test**

`v2/services/gateway/src/application/revocation-tracker.spec.ts`:

```ts
import { FakeClock, SequenceIdGenerator, ok } from '@jeeta/kernel';
import type { EventEnvelope, EventType } from '@jeeta/contracts';
import { REVOCATION_LOOKBACK_MS, createRevocationSet } from '../domain/revocation-set';
import { AuthReachability } from './auth-reachability';
import { RevocationTracker } from './revocation-tracker';
import { FakeBusStatus } from '../../test/fakes/bus-status.fake';
import { FakeEventFeed } from '../../test/fakes/feeds.fake';
import { ScriptedCommandBus } from '../../test/fakes/scripted-command-bus.fake';
import { OPERATOR, TENANT } from '../../test/support/claims';

const START = '2026-10-02T12:00:00.000Z';
const T0 = Date.parse(START);
const sid = (n: number) => `01900000-0000-7000-8000-${n.toString(16).padStart(12, '0')}`;
const revoked = (sessionId: string, revokedAt: string): EventEnvelope<EventType> => ({
  id: sid(9000), type: 'auth.session-revoked', version: 1, occurredAt: revokedAt, tenantId: TENANT,
  correlationId: sid(9001), causationId: null, actor: { kind: 'system', id: 'auth:session' },
  data: { sessionId, operatorId: OPERATOR, reason: 'LOGOUT', revokedAt },
});

/** Lets queued microtasks run until the condition holds (the start query is a chain of awaited sends). */
async function until(cond: () => boolean): Promise<void> {
  for (let i = 0; i < 200 && !cond(); i += 1) await Promise.resolve();
}

function setup() {
  const clock = new FakeClock(START);
  const bus = new ScriptedCommandBus();
  const events = new FakeEventFeed();
  const revocations = createRevocationSet({ startedAtMs: T0, readOnlyMaxMs: 3_600_000 });
  const reachability = new AuthReachability(new FakeBusStatus());
  const closed: string[] = [];
  const tracker = new RevocationTracker({
    commands: bus, events, revocations, reachability, streams: { closeSession: (s) => closed.push(s) },
    ids: new SequenceIdGenerator(clock), clock, scheduler: clock,
  });
  return { clock, bus, events, revocations, reachability, closed, tracker };
}

describe('RevocationTracker (spec §7.7 "İptal edilen oturum hemen düşer")', () => {
  it('asks for the revocations of the last 75 min as gateway:revocation and fills the set', async () => {
    const { bus, revocations, tracker } = setup();
    bus.on('v2.auth.q.revoked-sessions', () => ok({
      sessions: [{ sessionId: sid(1), operatorId: OPERATOR, revokedAt: '2026-10-02T11:30:00.000Z', reason: 'LOGOUT' }],
      truncated: false, asOf: START,
    }));
    await tracker.start();
    await until(() => tracker.startQueryDone());
    const call = bus.callsTo('v2.auth.q.revoked-sessions')[0];
    expect(call?.data).toEqual({ since: new Date(T0 - REVOCATION_LOOKBACK_MS).toISOString() });
    expect(call?.ctx.actor).toEqual({ kind: 'system', id: 'gateway:revocation' });
    expect(revocations.has(sid(1))).toBe(true);
    expect(revocations.complete(T0)).toBe(true);
    expect(revocations.coverageStartMs()).toBe(T0 - REVOCATION_LOOKBACK_MS);
    expect(tracker.startQueryDone()).toBe(true);
  });

  it('retries every 5 s while auth does not answer; the set stays incomplete and auth counts as unreachable meanwhile', async () => {
    const { clock, bus, revocations, reachability, tracker } = setup();
    await tracker.start();
    await clock.advance(1);
    expect(bus.callsTo('v2.auth.q.revoked-sessions')).toHaveLength(1);
    expect(revocations.complete(T0 + 1)).toBe(false);
    expect(reachability.reachable()).toBe(false);                    // the start query answered BUS_UNAVAILABLE (D123)
    bus.on('v2.auth.q.revoked-sessions', () => ok({ sessions: [], truncated: false, asOf: START }));
    await clock.advance(5_000);
    expect(bus.callsTo('v2.auth.q.revoked-sessions')).toHaveLength(2);
    expect(revocations.complete(T0 + 5_001)).toBe(true);
    expect(reachability.reachable()).toBe(true);                     // auth answered
  });

  it('pages on truncated from the last revokedAt', async () => {
    const { bus, revocations, tracker } = setup();
    let page = 0;
    bus.on('v2.auth.q.revoked-sessions', () => {
      page += 1;
      return page === 1
        ? ok({ sessions: [{ sessionId: sid(1), operatorId: OPERATOR, revokedAt: '2026-10-02T11:00:00.000Z', reason: 'LOGOUT' }], truncated: true, asOf: START })
        : ok({ sessions: [{ sessionId: sid(2), operatorId: OPERATOR, revokedAt: '2026-10-02T11:10:00.000Z', reason: 'TOTP_CHANGED' }], truncated: false, asOf: START });
    });
    await tracker.start();
    await until(() => tracker.startQueryDone());
    expect(bus.callsTo('v2.auth.q.revoked-sessions').map((c) => c.data)).toEqual([
      { since: new Date(T0 - REVOCATION_LOOKBACK_MS).toISOString() }, { since: '2026-10-02T11:00:00.000Z' },
    ]);
    expect([revocations.has(sid(1)), revocations.has(sid(2))]).toEqual([true, true]);
  });

  it('a session-revoked event enters the set and closes that session\'s streams at once', async () => {
    const { events, revocations, closed, tracker } = setup();
    await tracker.start();
    await events.deliver('gateway--auth', revoked(sid(7), START));
    expect(revocations.has(sid(7))).toBe(true);
    expect(closed).toEqual([sid(7)]);
  });

  it('sync feeds the consumer\'s last pull into the set and prunes old entries', async () => {
    const { events, revocations, tracker } = setup();
    await tracker.start();
    revocations.add(sid(3), T0 - 71 * 60_000);
    events.lastPull = '2026-10-02T12:00:05.000Z';
    tracker.sync(T0 + 5_000);
    expect(revocations.lastSyncMs()).toBe(T0 + 5_000);
    expect(revocations.has(sid(3))).toBe(false);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/gateway test -- src/application/revocation-tracker.spec.ts`
Expected: FAIL — `Cannot find module './revocation-tracker' from 'src/application/revocation-tracker.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/gateway/src/application/revocation-tracker.ts`:

```ts
import type { Clock, IdGenerator, Scheduler, TimerHandle } from '@jeeta/kernel';
import { SessionRevokedSchema, type EventEnvelope, type EventType } from '@jeeta/contracts';
import { REVOCATION_LOOKBACK_MS, type RevocationSet } from '../domain/revocation-set';
import type { AuthReachability } from './auth-reachability';
import type { EventFeed } from './ports/event-feed.port';
import type { CommandBus } from './ports/upstream.port';

/** The stream hub: every open stream of a revoked session closes at once (contracts §6.7(d)). */
export interface SessionStreams { closeSession(sessionId: string): void }
export const START_QUERY_RETRY_MS = 5_000;
const MAX_PAGES = 100;

export interface RevocationTrackerDeps {
  commands: CommandBus;
  events: EventFeed;
  revocations: RevocationSet;
  /** The start query is an auth call: its outcome feeds "auth unreachable" (D123, contracts §7.5). */
  reachability: AuthReachability;
  streams: SessionStreams;
  ids: IdGenerator;
  clock: Clock;
  scheduler: Scheduler;
}

export class RevocationTracker {
  private subscription: { stop(): Promise<void>; lastPullOkAt(): string | null } | null = null;
  private retry: TimerHandle | null = null;
  private stopped = false;
  private done = false;

  constructor(private readonly deps: RevocationTrackerDeps) {}

  async start(): Promise<void> {
    this.subscription = await this.deps.events.start('gateway--auth', (e) => this.onEvent(e));
    void this.runStartQuery();
  }

  async stop(): Promise<void> {
    this.stopped = true;
    this.retry?.cancel();
    await this.subscription?.stop();
    this.subscription = null;
  }

  /** Called by the heartbeat sampler each second (memory only). */
  sync(nowMs: number): void {
    const pull = this.subscription?.lastPullOkAt() ?? null;
    if (pull !== null) this.deps.revocations.markConsumerPull(Date.parse(pull));
    this.deps.revocations.prune(nowMs);
  }

  startQueryDone(): boolean {
    return this.done;
  }

  private onEvent(e: EventEnvelope<EventType>): Promise<void> {
    if (e.type !== 'auth.session-revoked') return Promise.resolve();
    const d = SessionRevokedSchema.parse(e.data);
    this.deps.revocations.add(d.sessionId, Date.parse(d.revokedAt));
    this.deps.streams.closeSession(d.sessionId);
    return Promise.resolve();
  }

  private async runStartQuery(): Promise<void> {
    if (this.stopped) return;
    const sentAtMs = this.deps.clock.wallNow().getTime();
    let since = new Date(sentAtMs - REVOCATION_LOOKBACK_MS).toISOString();
    for (let page = 0; page < MAX_PAGES; page += 1) {
      const r = await this.deps.commands.send('v2.auth.q.revoked-sessions', { since }, {
        correlationId: this.deps.ids.next(), causationId: null,
        actor: { kind: 'system', id: 'gateway:revocation' }, idempotencyKey: null,
      });
      this.deps.reachability.record(r);
      if (!r.ok) {
        this.deps.revocations.markStartQuery(false, sentAtMs);
        if (!this.stopped) this.retry = this.deps.scheduler.setTimeout(() => void this.runStartQuery(), START_QUERY_RETRY_MS);
        return;
      }
      for (const s of r.value.sessions) this.deps.revocations.add(s.sessionId, Date.parse(s.revokedAt));
      const last = r.value.sessions.at(-1);
      if (!r.value.truncated || last === undefined) break;
      since = last.revokedAt;
    }
    this.deps.revocations.markStartQuery(true, sentAtMs);
    this.done = true;
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/gateway test -- src/application/revocation-tracker.spec.ts`
Expected: PASS — `Tests: 5 passed, 5 total`.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/services/gateway/src/application/revocation-tracker.ts v2/services/gateway/src/application/revocation-tracker.spec.ts
git commit -m "feat(v2-gateway): keep the revocation set from the start query and gateway--auth"
cd v2
```

### Task 10: The SSE client and the stream hub (contracts §7.4, §7.5, spec §7.7)

`SseClient` owns one open stream: the `retry` preamble, a snapshot or replay first, then frames in sequence order; health frames are never queued (a newer one overwrites the unsent one — NestJS's `@Sse()` would queue without bound, which is why the adapter writes the stream itself); non-health frames queue, and past the byte budget the client gets `closing SLOW_CLIENT`; a comment line keeps a silent stream open. `StreamHub` owns all clients: it assembles the connect snapshot from the owners' queries, broadcasts health from `v2.monitor.live` — or from the monitor's HTTP stream after 3 s without a live tick — and closes streams at token expiry, at once on revocation, and on shutdown.

**Files:**
- Create: `v2/services/gateway/src/application/sse-client.ts`, `v2/services/gateway/src/application/stream-hub.ts`
- Test: `v2/services/gateway/src/application/sse-client.spec.ts`, `v2/services/gateway/src/application/stream-hub.spec.ts`

**Interfaces:**
- Consumes: `sseId`, `type SseFrame`, `type MonitorSnapshot`, `type AppError` from plan 01a — `v2/libs/contracts/src/index.ts`; `Clock`, `Scheduler`, `TimerHandle`, `IdGenerator`, `Result` from plan 01a; `SseRing`, `formatSseFrame`, `seqOfId`, `SSE_PREAMBLE`, `SSE_KEEPALIVE` (Task 5); ports and fakes (Task 7); `AuthReachability` (Task 7); `SessionStreams` (Task 9).
- Produces:
  - `type ClosingReason = 'TOKEN_EXPIRED' | 'SESSION_REVOKED' | 'SLOW_CLIENT' | 'SHUTDOWN'`, `interface StreamSession { sessionId: string; expMs: number; stepUpAt: number; readOnly: boolean }`, `class SseClient { constructor(session: StreamSession, opts: SseClientOptions); readonly session: StreamSession; begin(first: ReadonlyArray<{ seq: number; text: string }>, afterSeq: number): void; sendHealth(seq: number, text: string): void; sendFrame(seq: number, text: string): void; close(reason: ClosingReason): void; isClosed(): boolean }`.
  - `type SseSnapshot`, `LIVE_SILENCE_SWITCH_MS = 3_000`, `HUB_TICK_MS = 1_000`, `class StreamHub implements SessionStreams { constructor(deps: StreamHubDeps); start(): Promise<void>; stop(): Promise<void>; canAccept(): boolean; connect(connection: SseConnection, session: StreamSession, lastEventId: string | null): Promise<void>; publish(event: 'conversation' | 'control' | 'device', data: unknown): void; closeSession(sessionId: string): void; closeAll(reason: 'SHUTDOWN'): void; clientCount(): number; lastFrameAgeMs(): number | null; lastTickProgressMs(): number; restartTicker(): Promise<void> }`.

- [ ] **Step 1: Write the failing tests**

`v2/services/gateway/src/application/sse-client.spec.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { SseClient, type StreamSession } from './sse-client';
import { FakeSseConnection } from '../../test/fakes/sse-connection.fake';

const session: StreamSession = { sessionId: 's', expMs: 0, stepUpAt: 0, readOnly: false };
const frame = (seq: number, event = 'health') => ({ seq, text: `id: b-${seq}\nevent: ${event}\ndata: {"n":${seq}}\n\n` });

function setup(maxBufferedBytes = 10_000) {
  const clock = new FakeClock('2026-10-02T12:00:00.000Z');
  const conn = new FakeSseConnection();
  const closed: SseClient[] = [];
  const client = new SseClient(session, { connection: conn, clock, scheduler: clock, maxBufferedBytes, keepaliveMs: 15_000, onClosed: (c) => closed.push(c) });
  return { clock, conn, client, closed };
}
const ids = (conn: FakeSseConnection) => conn.frames().map((f) => `${f.event}:${f.id ?? '-'}`);

describe('SseClient (contracts §7.4)', () => {
  it('writes retry first, holds live frames until the snapshot, then only the newer ones in sequence order', () => {
    const { conn, client } = setup();
    expect(conn.chunks[0]).toBe('retry: 2000\n\n');
    client.sendFrame(4, frame(4, 'conversation').text);
    client.sendHealth(5, frame(5).text);
    client.sendFrame(2, frame(2, 'control').text);                 // older than the snapshot: dropped
    expect(conn.frames()).toEqual([]);
    client.begin([{ seq: 3, text: 'id: b-3\nevent: snapshot\ndata: {}\n\n' }], 3);
    expect(ids(conn)).toEqual(['snapshot:b-3', 'conversation:b-4', 'health:b-5']);
  });

  it('a slow client gets only the newest health frame; queued state frames keep their order', () => {
    const { conn, client } = setup();
    client.begin([], 0);
    conn.writable = false;
    client.sendHealth(1, frame(1).text);                            // written, the socket is now full
    client.sendHealth(2, frame(2).text);
    client.sendFrame(3, frame(3, 'device').text);
    client.sendHealth(4, frame(4).text);                            // overwrites 2
    conn.drain();
    expect(ids(conn)).toEqual(['health:b-1', 'device:b-3', 'health:b-4']);
  });

  it('closes SLOW_CLIENT when buffered + queued bytes pass the budget', () => {
    const { conn, client, closed } = setup(200);
    client.begin([], 0);
    conn.writable = false;
    for (let s = 1; s <= 5; s += 1) client.sendFrame(s, frame(s, 'conversation').text);
    expect(conn.frames().at(-1)).toEqual({ id: null, event: 'closing', data: { reason: 'SLOW_CLIENT', at: '2026-10-02T12:00:00.000Z' } });
    expect([conn.ended, closed.length, client.isClosed()]).toEqual([true, 1, true]);
  });

  it('sends a keepalive comment after the keepalive interval of silence only', async () => {
    const { clock, conn, client } = setup();
    client.begin([], 0);
    await clock.advance(10_000);
    client.sendHealth(1, frame(1).text);
    await clock.advance(10_000);                                    // 10 s since the last write: nothing yet
    expect(conn.chunks.filter((c) => c === ': keepalive\n\n')).toHaveLength(0);
    await clock.advance(20_000);
    expect(conn.chunks.filter((c) => c === ': keepalive\n\n').length).toBeGreaterThanOrEqual(1);
  });

  it('close writes the closing frame without an id; nothing is written afterwards; a browser disconnect disposes', () => {
    const a = setup();
    a.client.begin([], 0);
    a.client.close('SHUTDOWN');
    a.client.sendHealth(9, frame(9).text);
    expect(a.conn.frames()).toEqual([{ id: null, event: 'closing', data: { reason: 'SHUTDOWN', at: '2026-10-02T12:00:00.000Z' } }]);
    const b = setup();
    b.conn.disconnect();
    expect([b.client.isClosed(), b.closed.length]).toEqual([true, 1]);
  });
});
```

`v2/services/gateway/src/application/stream-hub.spec.ts`:

```ts
import { FakeClock, SequenceIdGenerator, err, ok } from '@jeeta/kernel';
import { createSseRing, type SseRing } from '../domain/sse-ring';
import { AuthReachability } from './auth-reachability';
import { StreamHub } from './stream-hub';
import type { StreamSession } from './sse-client';
import { FakeBusStatus } from '../../test/fakes/bus-status.fake';
import { FakeLiveFeed } from '../../test/fakes/feeds.fake';
import { FakeMonitorHttp } from '../../test/fakes/monitor-http.fake';
import { FakeSseConnection } from '../../test/fakes/sse-connection.fake';
import { ScriptedCommandBus } from '../../test/fakes/scripted-command-bus.fake';
import { SESSION } from '../../test/support/claims';
import { sampleSnapshot } from '../../test/support/snapshot';

const START = '2026-10-02T12:00:00.000Z';
const T0 = Date.parse(START);
const BOOT = 'mfqk7a00';
const session = (over: Partial<StreamSession> = {}): StreamSession => ({ sessionId: SESSION, expMs: T0 + 600_000, stepUpAt: 0, readOnly: false, ...over });

function setup(maxClients = 5) {
  const clock = new FakeClock(START);
  const ring: SseRing = createSseRing(BOOT);
  const bus = new ScriptedCommandBus();
  const live = new FakeLiveFeed();
  const monitorHttp = new FakeMonitorHttp();
  const busStatus = new FakeBusStatus();
  const reachability = new AuthReachability(busStatus);
  const hub = new StreamHub({
    ring, boot: { bootId: () => BOOT }, commands: bus, live, monitorHttp, busStatus, reachability, clock, scheduler: clock,
    ids: new SequenceIdGenerator(clock), config: { maxClients, maxBufferedBytes: 1_048_576, keepaliveMs: 15_000, readOnlyMaxMs: 3_600_000 },
  });
  return { clock, ring, bus, live, monitorHttp, busStatus, reachability, hub };
}

describe('StreamHub (contracts §7.4, §7.5)', () => {
  it('connect without an id: a snapshot whose id takes no new seq, from the latest tick and the owners\' queries', async () => {
    const { live, bus, hub } = setup();
    await hub.start();
    live.emit(sampleSnapshot({ seq: 7 }));
    bus.on('v2.conversation.q.settings', () => err({ code: 'BUS_UNAVAILABLE', message: 'down', retriable: true }));
    const conn = new FakeSseConnection();
    await hub.connect(conn, session({ stepUpAt: T0 / 1000 - 60 }), null);
    const [snap] = conn.frames();
    expect(snap?.id).toBe(`${BOOT}-1`);
    expect(snap?.event).toBe('snapshot');
    expect(snap?.data).toMatchObject({
      bootId: BOOT, at: START, readOnly: false, degraded: ['conversation', 'phone'], conversations: null, control: null, phone: null,
      session: { sessionId: SESSION, accessTokenExpiresAt: new Date(T0 + 600_000).toISOString(), stepUpAt: new Date(T0 - 60_000).toISOString() },
    });
    expect((snap?.data as { health: { seq: number } }).health.seq).toBe(7);
    expect(bus.callsTo('v2.monitor.q.snapshot')).toHaveLength(0);   // the fresh live tick was used
    expect(bus.callsTo('v2.phone.q.accounts')[0]?.data).toEqual({ includeRemoved: false });
    expect(bus.calls.every((c) => c.ctx.actor.kind === 'system' && c.ctx.actor.id === 'gateway:stream')).toBe(true);
  });

  it('broadcasts every live tick as a health frame to every client, one sequence for the whole gateway', async () => {
    const { live, hub } = setup();
    await hub.start();
    const a = new FakeSseConnection();
    const b = new FakeSseConnection();
    await hub.connect(a, session(), null);
    await hub.connect(b, session(), null);
    live.emit(sampleSnapshot({ seq: 1 }));
    hub.publish('conversation', { cause: 'conversation.turn-ingested' });
    live.emit(sampleSnapshot({ seq: 2 }));
    expect(a.frames().map((f) => `${f.event}:${f.id}`)).toEqual([`snapshot:${BOOT}-0`, `health:${BOOT}-1`, `conversation:${BOOT}-2`, `health:${BOOT}-3`]);
    expect(b.frames().length).toBe(4);
    expect(hub.lastFrameAgeMs()).toBe(0);
  });

  it('resumes from Last-Event-ID without a snapshot: the missed frames, then the newest health', async () => {
    const { live, hub } = setup();
    await hub.start();
    live.emit(sampleSnapshot({ seq: 1 }));                          // seq 1
    hub.publish('control', { n: 2 });                               // seq 2
    hub.publish('device', { n: 3 });                                // seq 3
    live.emit(sampleSnapshot({ seq: 4 }));                          // seq 4
    const conn = new FakeSseConnection();
    await hub.connect(conn, session(), `${BOOT}-1`);
    expect(conn.frames().map((f) => `${f.event}:${f.id}`)).toEqual([`control:${BOOT}-2`, `device:${BOOT}-3`, `health:${BOOT}-4`]);
    const other = new FakeSseConnection();
    await hub.connect(other, session(), 'otherboot-1');
    expect(other.frames()[0]?.event).toBe('snapshot');
  });

  it('switches to the monitor\'s HTTP stream after 3 s without a live tick, and back on the first live tick', async () => {
    const { clock, live, monitorHttp, hub } = setup();
    await hub.start();
    const conn = new FakeSseConnection();
    await hub.connect(conn, session(), null);
    await clock.advance(4_000);
    const http = monitorHttp.open();
    expect(http).not.toBeNull();
    http?.onSnapshot(sampleSnapshot({ seq: 50 }));
    expect(conn.frames().at(-1)?.event).toBe('health');
    live.emit(sampleSnapshot({ seq: 51 }));
    expect(monitorHttp.open()).toBeNull();
  });

  it('closes a session\'s streams on revocation, every stream at exp, and read-only streams when auth is back', async () => {
    const { clock, busStatus, hub } = setup();
    await hub.start();
    const revoked = new FakeSseConnection();
    const other = new FakeSseConnection();
    const expiring = new FakeSseConnection();
    const readOnly = new FakeSseConnection();
    await hub.connect(revoked, session(), null);
    await hub.connect(other, session({ sessionId: '01900000-0000-7000-8000-000000000299' }), null);
    await hub.connect(expiring, session({ sessionId: '01900000-0000-7000-8000-000000000298', expMs: T0 + 1_500 }), null);
    busStatus.connectedNow = false;
    await hub.connect(readOnly, session({ sessionId: '01900000-0000-7000-8000-000000000297', expMs: T0 - 10_000, readOnly: true }), null);
    hub.closeSession(SESSION);
    expect(revoked.frames().at(-1)?.data).toMatchObject({ reason: 'SESSION_REVOKED' });
    expect(other.ended).toBe(false);
    await clock.advance(2_000);
    expect(expiring.frames().at(-1)?.data).toMatchObject({ reason: 'TOKEN_EXPIRED' });
    expect(readOnly.ended).toBe(false);
    busStatus.connectedNow = true;
    await clock.advance(1_000);
    expect(readOnly.frames().at(-1)?.data).toMatchObject({ reason: 'TOKEN_EXPIRED' });
    hub.closeAll('SHUTDOWN');
    expect(other.frames().at(-1)?.data).toMatchObject({ reason: 'SHUTDOWN' });
    expect(hub.clientCount()).toBe(0);
  });

  it('bus down: the snapshot says readOnly, health comes over HTTP, conversation and phone are degraded', async () => {
    const { busStatus, monitorHttp, bus, hub } = setup();
    await hub.start();
    busStatus.connectedNow = false;
    monitorHttp.snapshotResult = ok(sampleSnapshot({ seq: 9, bus: { connected: false } }));
    const conn = new FakeSseConnection();
    await hub.connect(conn, session({ readOnly: true, expMs: T0 - 1_000 }), null);
    expect(conn.frames()[0]?.data).toMatchObject({ readOnly: true, degraded: ['conversation', 'phone'], health: { seq: 9 } });
    expect(bus.calls).toHaveLength(0);
  });

  it('accepts at most maxClients streams', async () => {
    const { hub } = setup(1);
    await hub.start();
    expect(hub.canAccept()).toBe(true);
    await hub.connect(new FakeSseConnection(), session(), null);
    expect(hub.canAccept()).toBe(false);
  });

  it('after closeAll(SHUTDOWN) accepts no stream, and a connect that raced it is closed at once (spec §6.4: no new work)', async () => {
    const { hub } = setup();
    await hub.start();
    hub.closeAll('SHUTDOWN');
    expect(hub.canAccept()).toBe(false);
    const late = new FakeSseConnection();
    await hub.connect(late, session(), null);
    expect([late.frames().at(-1)?.data, late.ended, hub.clientCount()]).toEqual([expect.objectContaining({ reason: 'SHUTDOWN' }), true, 0]);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/gateway test -- src/application/sse-client.spec.ts src/application/stream-hub.spec.ts`
Expected: FAIL — `Cannot find module './sse-client'` and `Cannot find module './stream-hub'`.

- [ ] **Step 3: Implement**

`v2/services/gateway/src/application/sse-client.ts`:

```ts
import type { Clock, Scheduler, TimerHandle } from '@jeeta/kernel';
import { SSE_KEEPALIVE, SSE_PREAMBLE, formatSseFrame } from '../domain/sse-ring';
import type { SseConnection } from './ports/sse-connection.port';

export type ClosingReason = 'TOKEN_EXPIRED' | 'SESSION_REVOKED' | 'SLOW_CLIENT' | 'SHUTDOWN';
export interface StreamSession {
  sessionId: string;
  /** The access token's exp in wall ms. */
  expMs: number;
  /** The token's stepUpAt claim (unix seconds, 0 = never). */
  stepUpAt: number;
  /** Admitted on an expired token inside the read-only window (contracts §7.5). */
  readOnly: boolean;
}
export interface SseClientOptions {
  connection: SseConnection;
  clock: Clock;
  scheduler: Scheduler;
  maxBufferedBytes: number;
  keepaliveMs: number;
  onClosed: (client: SseClient) => void;
}
interface Pending { seq: number; text: string }

const encoder = new TextEncoder();
const bytesOf = (text: string): number => encoder.encode(text).length;

/** One open stream (contracts §7.4): seq-ordered writes, one health slot (last state wins), a byte budget. */
export class SseClient {
  private queue: Pending[] = [];
  private health: Pending | null = null;
  private blocked = false;
  private holding = true;
  private closed = false;
  private lastWriteMs: number;
  private keepalive: TimerHandle | null = null;

  constructor(readonly session: StreamSession, private readonly o: SseClientOptions) {
    this.lastWriteMs = o.clock.monotonicMs();
    o.connection.onDrain(() => {
      this.blocked = false;
      this.flush();
    });
    o.connection.onClose(() => this.dispose());
    this.raw(SSE_PREAMBLE);
    this.armKeepalive();
  }

  isClosed(): boolean {
    return this.closed;
  }

  /** The snapshot or the replay first; then every frame held meanwhile whose seq is greater than afterSeq. */
  begin(first: ReadonlyArray<Pending>, afterSeq: number): void {
    if (this.closed) return;
    this.queue = [...first, ...this.queue.filter((f) => f.seq > afterSeq)];
    if (this.health !== null && this.health.seq <= afterSeq) this.health = null;
    this.holding = false;
    this.flush();
    this.checkBudget();
  }

  sendHealth(seq: number, text: string): void {
    if (this.closed) return;
    this.health = { seq, text };
    this.flush();
  }

  sendFrame(seq: number, text: string): void {
    if (this.closed) return;
    this.queue.push({ seq, text });
    this.flush();
    this.checkBudget();
  }

  close(reason: ClosingReason): void {
    if (this.closed) return;
    this.o.connection.write(formatSseFrame({ id: null, event: 'closing', data: { reason, at: this.o.clock.wallNowIso() } }));
    this.dispose();
    this.o.connection.end();
  }

  private flush(): void {
    if (this.closed || this.holding) return;
    while (!this.blocked) {
      const next = this.takeNext();
      if (next === null) return;
      this.raw(next.text);
    }
  }

  private takeNext(): Pending | null {
    const q = this.queue[0];
    const h = this.health;
    if (h !== null && (q === undefined || h.seq < q.seq)) {
      this.health = null;
      return h;
    }
    if (q === undefined) return null;
    this.queue.shift();
    return q;
  }

  private raw(text: string): void {
    if (!this.o.connection.write(text)) this.blocked = true;
    this.lastWriteMs = this.o.clock.monotonicMs();
  }

  private checkBudget(): void {
    const queued = this.queue.reduce((n, f) => n + bytesOf(f.text), 0);
    if (this.o.connection.bufferedBytes() + queued > this.o.maxBufferedBytes) this.close('SLOW_CLIENT');
  }

  private armKeepalive(): void {
    this.keepalive = this.o.scheduler.setTimeout(() => this.onKeepalive(), this.o.keepaliveMs);
  }

  private onKeepalive(): void {
    if (this.closed) return;
    if (!this.blocked && this.o.clock.monotonicMs() - this.lastWriteMs >= this.o.keepaliveMs) this.raw(SSE_KEEPALIVE);
    this.armKeepalive();
  }

  private dispose(): void {
    if (this.closed) return;
    this.closed = true;
    this.keepalive?.cancel();
    this.queue = [];
    this.health = null;
    this.o.onClosed(this);
  }
}
```

`v2/services/gateway/src/application/stream-hub.ts`:

```ts
import type { Clock, IdGenerator, Result, Scheduler, TimerHandle } from '@jeeta/kernel';
import { sseId, type AppError, type MonitorSnapshot, type SseFrame } from '@jeeta/contracts';
import { formatSseFrame, seqOfId, type SseRing } from '../domain/sse-ring';
import type { AuthReachability } from './auth-reachability';
import type { BootIdSource } from './ports/boot-id.port';
import type { BusStatusSource } from './ports/bus-status.port';
import type { LiveFeed } from './ports/live-feed.port';
import type { MonitorHttp } from './ports/monitor-http.port';
import type { SseConnection } from './ports/sse-connection.port';
import type { CallContext, CommandBus } from './ports/upstream.port';
import type { SessionStreams } from './revocation-tracker';
import { SseClient, type ClosingReason, type StreamSession } from './sse-client';

export type SseSnapshot = Extract<SseFrame, { event: 'snapshot' }>['data'];
/** Contracts §7.4: switch to the monitor's HTTP stream after 3 s without a live tick. */
export const LIVE_SILENCE_SWITCH_MS = 3_000;
export const HUB_TICK_MS = 1_000;

export interface StreamHubDeps {
  ring: SseRing;
  boot: BootIdSource;
  commands: CommandBus;
  live: LiveFeed;
  monitorHttp: MonitorHttp;
  busStatus: BusStatusSource;
  reachability: AuthReachability;
  clock: Clock;
  scheduler: Scheduler;
  ids: IdGenerator;
  config: { maxClients: number; maxBufferedBytes: number; keepaliveMs: number; readOnlyMaxMs: number };
  onError?: (message: string, error: unknown) => void;
}

const valueOf = <T>(r: Result<T, AppError> | null): T | null => (r !== null && r.ok ? r.value : null);

export class StreamHub implements SessionStreams {
  private readonly clients = new Set<SseClient>();
  private liveSub: { stop(): Promise<void> } | null = null;
  private http: { stop(): void } | null = null;
  private lastLiveMs: number | null = null;
  private lastFrameMs: number | null = null;
  private latest: { snapshot: MonitorSnapshot; atMs: number } | null = null;
  private tickTimer: TimerHandle | null = null;
  private lastTickMs: number;
  private readonly startedMs: number;
  /** Set by closeAll('SHUTDOWN'): the stop-intake phase. A stream accepted afterwards would hold app.close() open
   *  until the shutdown budget runs out (exit 1), so none is (spec §6.4 "yeni iş almaz"). */
  private closing = false;

  constructor(private readonly d: StreamHubDeps) {
    this.startedMs = d.clock.monotonicMs();
    this.lastTickMs = this.startedMs;
  }

  async start(): Promise<void> {
    this.liveSub = await this.d.live.subscribe((s) => this.onHealth(s, 'live'));
    this.scheduleTick();
  }

  async stop(): Promise<void> {
    this.tickTimer?.cancel();
    this.tickTimer = null;
    this.http?.stop();
    this.http = null;
    await this.liveSub?.stop();
    this.liveSub = null;
  }

  restartTicker(): Promise<void> {
    this.tickTimer?.cancel();
    this.scheduleTick();
    return Promise.resolve();
  }

  lastTickProgressMs(): number {
    return this.lastTickMs;
  }
  canAccept(): boolean {
    return !this.closing && this.clients.size < this.d.config.maxClients;
  }
  clientCount(): number {
    return this.clients.size;
  }
  lastFrameAgeMs(): number | null {
    return this.lastFrameMs === null ? null : this.d.clock.monotonicMs() - this.lastFrameMs;
  }

  async connect(connection: SseConnection, session: StreamSession, lastEventId: string | null): Promise<void> {
    const client = new SseClient(session, {
      connection, clock: this.d.clock, scheduler: this.d.scheduler,
      maxBufferedBytes: this.d.config.maxBufferedBytes, keepaliveMs: this.d.config.keepaliveMs,
      onClosed: (c) => this.clients.delete(c),
    });
    if (this.closing) {                                   // admitted just before the shutdown began
      client.close('SHUTDOWN');
      return;
    }
    this.clients.add(client);
    const decision = this.d.ring.resume(lastEventId);
    if (decision.kind === 'replay') {
      client.begin(decision.frames.map((f) => ({ seq: seqOfId(f.id), text: formatSseFrame(f) })), this.d.ring.lastSeq());
      return;
    }
    const capturedSeq = this.d.ring.lastSeq();
    const snapshot = await this.assemble(session);
    const id = sseId(this.d.boot.bootId(), capturedSeq);
    client.begin([{ seq: capturedSeq, text: formatSseFrame({ id, event: 'snapshot', data: snapshot }) }], capturedSeq);
  }

  publish(event: 'conversation' | 'control' | 'device', data: unknown): void {
    const { id, seq } = this.d.ring.push(event, data);
    const text = formatSseFrame({ id, event, data });
    this.lastFrameMs = this.d.clock.monotonicMs();
    for (const c of [...this.clients]) c.sendFrame(seq, text);
  }

  closeSession(sessionId: string): void {
    for (const c of [...this.clients]) if (c.session.sessionId === sessionId) c.close('SESSION_REVOKED');
  }

  closeAll(reason: Extract<ClosingReason, 'SHUTDOWN'>): void {
    this.closing = true;
    for (const c of [...this.clients]) c.close(reason);
  }

  private onHealth(snapshot: MonitorSnapshot, source: 'live' | 'http'): void {
    const now = this.d.clock.monotonicMs();
    if (source === 'live') {
      this.lastLiveMs = now;
      this.http?.stop();
      this.http = null;
    } else if (this.lastLiveMs !== null && now - this.lastLiveMs < LIVE_SILENCE_SWITCH_MS) {
      return;
    }
    this.latest = { snapshot, atMs: now };
    const { id, seq } = this.d.ring.push('health', snapshot);
    const text = formatSseFrame({ id, event: 'health', data: snapshot });
    this.lastFrameMs = now;
    for (const c of [...this.clients]) c.sendHealth(seq, text);
  }

  private scheduleTick(): void {
    this.tickTimer = this.d.scheduler.setTimeout(() => {
      this.tick();
      this.scheduleTick();
    }, HUB_TICK_MS);
  }

  private tick(): void {
    const now = this.d.clock.monotonicMs();
    this.lastTickMs = now;
    if (now - (this.lastLiveMs ?? this.startedMs) > LIVE_SILENCE_SWITCH_MS && this.http === null) {
      this.http = this.d.monitorHttp.stream((s) => this.onHealth(s, 'http'), (e) => {
        this.http = null;
        this.d.onError?.('monitor snapshot stream failed', e);
      });
    }
    const nowWall = this.d.clock.wallNow().getTime();
    const reachable = this.d.reachability.reachable();
    for (const c of [...this.clients]) {
      const s = c.session;
      const over = s.readOnly ? reachable || nowWall >= s.expMs + this.d.config.readOnlyMaxMs : nowWall >= s.expMs;
      if (over) c.close('TOKEN_EXPIRED');
    }
  }

  private async freshHealth(ctx: CallContext, busUp: boolean): Promise<MonitorSnapshot | null> {
    if (this.latest !== null && this.d.clock.monotonicMs() - this.latest.atMs < LIVE_SILENCE_SWITCH_MS) return this.latest.snapshot;
    if (busUp) {
      const r = await this.d.commands.send('v2.monitor.q.snapshot', {}, ctx);
      if (r.ok) return r.value;
    }
    return valueOf(await this.d.monitorHttp.snapshot());
  }

  /** Contracts §7.4 "Connect": a part that does not answer is null and named in `degraded`. */
  private async assemble(session: StreamSession): Promise<SseSnapshot> {
    const ctx: CallContext = {
      correlationId: this.d.ids.next(), causationId: null, actor: { kind: 'system', id: 'gateway:stream' }, idempotencyKey: null,
    };
    const busUp = this.d.busStatus.connected();
    const [health, conversations, control, devices, accounts] = await Promise.all([
      this.freshHealth(ctx, busUp),
      busUp ? this.d.commands.send('v2.conversation.q.list', {
        status: null, channelAccountId: null, awaitingReply: null, attention: null, aiPaused: null, includeProbe: false, cursor: null, limit: 50,
      }, ctx) : null,
      busUp ? this.d.commands.send('v2.conversation.q.settings', {}, ctx) : null,
      busUp ? this.d.commands.send('v2.phone.q.devices', {}, ctx) : null,
      busUp ? this.d.commands.send('v2.phone.q.accounts', { includeRemoved: false }, ctx) : null,
    ]);
    const conv = valueOf(conversations);
    const settings = valueOf(control);
    const dev = valueOf(devices);
    const acc = valueOf(accounts);
    const degraded: SseSnapshot['degraded'] = [];
    if (health === null) degraded.push('monitor');
    if (conv === null || settings === null) degraded.push('conversation');
    if (dev === null || acc === null) degraded.push('phone');
    return {
      bootId: this.d.boot.bootId(),
      at: this.d.clock.wallNowIso(),
      readOnly: session.readOnly || !this.d.reachability.reachable(),
      session: {
        sessionId: session.sessionId,
        accessTokenExpiresAt: new Date(session.expMs).toISOString(),
        stepUpAt: session.stepUpAt > 0 ? new Date(session.stepUpAt * 1000).toISOString() : null,
      },
      health, conversations: conv, control: settings, phone: dev !== null && acc !== null ? { devices: dev, accounts: acc } : null, degraded,
    };
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/gateway test -- src/application/sse-client.spec.ts src/application/stream-hub.spec.ts`
Expected: PASS — `Tests: 13 passed, 13 total`.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/services/gateway/src/application/sse-client.ts v2/services/gateway/src/application/sse-client.spec.ts v2/services/gateway/src/application/stream-hub.ts v2/services/gateway/src/application/stream-hub.spec.ts
git commit -m "feat(v2-gateway): add the multiplexed stream hub with resume, last-state-wins health and closing rules"
cd v2
```

### Task 11: The frame builder (contracts §6.7(c), §7.4 frame table)

The gateway's two frame consumers carry ids only; the frame carries state. Each event names a key (a conversation id, `control` or `device`); bursts are coalesced per key for 250 ms, then the owner is queried once with the actor `gateway:stream` and the full state goes out with the instant it was read (`at`), so the console keeps the newest per key. Events older than the gateway's boot are acknowledged without a frame (a new client gets a snapshot anyway); an erased contact's conversations get `state: null` without a query.

**Files:**
- Create: `v2/services/gateway/src/application/frame-builder.ts`
- Test: `v2/services/gateway/src/application/frame-builder.spec.ts`

**Interfaces:**
- Consumes: `SSE_CONVERSATION_CAUSES`, `SSE_CONTROL_CAUSES`, `SSE_DEVICE_CAUSES`, `type EventEnvelope`, `type EventType` from plan 01a — `v2/libs/contracts/src/http/sse.ts`, `envelope.ts`; `CommandBus`, `EventFeed` (Task 7); `StreamHub.publish` (Task 10).
- Produces: `COALESCE_MS = 250`, `FRAME_RETRY_MS = 1_000`, `FRAME_MAX_ATTEMPTS = 3`, `interface FramePublisher { publish(event: 'conversation' | 'control' | 'device', data: unknown): void }`, `class FrameBuilder { constructor(deps: FrameBuilderDeps); start(): Promise<void>; stop(): Promise<void> }`.

- [ ] **Step 1: Write the failing test**

`v2/services/gateway/src/application/frame-builder.spec.ts`:

```ts
import { FakeClock, SequenceIdGenerator, err, ok } from '@jeeta/kernel';
import type { EventEnvelope, EventType } from '@jeeta/contracts';
import { FrameBuilder } from './frame-builder';
import { FakeEventFeed } from '../../test/fakes/feeds.fake';
import { ScriptedCommandBus } from '../../test/fakes/scripted-command-bus.fake';
import { TENANT } from '../../test/support/claims';

const START = '2026-10-02T12:00:00.000Z';
const BOOT_MS = Date.parse(START);
const CONV_A = '01900000-0000-7000-8000-0000000c000a';
const CONV_B = '01900000-0000-7000-8000-0000000c000b';
let n = 0;
const ev = (type: string, data: Record<string, unknown>, occurredAt = START): EventEnvelope<EventType> => {
  n += 1;
  return {
    id: `01900000-0000-7000-8000-${n.toString(16).padStart(12, '0')}`, type: type as EventType, version: 1, occurredAt, tenantId: TENANT,
    correlationId: '01900000-0000-7000-8000-00000000cccc', causationId: null, actor: { kind: 'system', id: 'conversation:test' }, data,
  };
};

function setup() {
  const clock = new FakeClock(START);
  const bus = new ScriptedCommandBus();
  const events = new FakeEventFeed();
  const frames: Array<{ event: string; data: Record<string, unknown> }> = [];
  const builder = new FrameBuilder({
    events, commands: bus, hub: { publish: (event, data) => frames.push({ event, data: data as Record<string, unknown> }) },
    clock, scheduler: clock, ids: new SequenceIdGenerator(clock), bootAtMs: BOOT_MS,
  });
  return { clock, bus, events, frames, builder };
}
const conversationView = (id: string) => ({ conversation: { id }, account: { id: 'acc' } });

describe('FrameBuilder (contracts §6.7(c), §7.4)', () => {
  it('ignores events from before the boot', async () => {
    const { clock, bus, events, frames, builder } = setup();
    await builder.start();
    await events.deliver('gateway--conversation', ev('conversation.turn-ingested', { conversationId: CONV_A }, '2026-10-02T11:59:59.000Z'));
    await clock.advance(1_000);
    expect([bus.calls.length, frames.length]).toEqual([0, 0]);
  });

  it('coalesces a burst per conversation for 250 ms into one query and one frame with the last cause', async () => {
    const { clock, bus, events, frames, builder } = setup();
    bus.on('v2.conversation.q.get', (d) => ok(conversationView(d.conversationId) as never));
    await builder.start();
    await events.deliver('gateway--conversation', ev('conversation.turn-ingested', { conversationId: CONV_A }));
    await events.deliver('gateway--conversation', ev('conversation.ai-paused', { conversationId: CONV_A }));
    await events.deliver('gateway--conversation', ev('conversation.turn-ingested', { conversationId: CONV_B }));
    await clock.advance(249);
    expect(frames).toHaveLength(0);
    await clock.advance(1);
    expect(bus.callsTo('v2.conversation.q.get').map((c) => c.data)).toEqual([{ conversationId: CONV_A }, { conversationId: CONV_B }]);
    expect(bus.calls.every((c) => c.ctx.actor.kind === 'system' && c.ctx.actor.id === 'gateway:stream')).toBe(true);
    expect(frames).toEqual([
      { event: 'conversation', data: { cause: 'conversation.ai-paused', conversationId: CONV_A, at: '2026-10-02T12:00:00.250Z', state: conversationView(CONV_A) } },
      { event: 'conversation', data: { cause: 'conversation.turn-ingested', conversationId: CONV_B, at: '2026-10-02T12:00:00.250Z', state: conversationView(CONV_B) } },
    ]);
  });

  it('an erased contact gives state null for each of its conversations, without a query; not found is null too', async () => {
    const { clock, bus, events, frames, builder } = setup();
    bus.on('v2.conversation.q.get', () => err({ code: 'CONV_CONVERSATION_NOT_FOUND', message: 'gone', retriable: false }));
    await builder.start();
    await events.deliver('gateway--conversation', ev('conversation.contact-erased', { conversationIds: [CONV_A, CONV_B] }));
    await clock.advance(250);
    expect(bus.calls).toHaveLength(0);
    expect(frames.map((f) => [f.data['conversationId'], f.data['state'], f.data['cause']])).toEqual([
      [CONV_A, null, 'conversation.contact-erased'], [CONV_B, null, 'conversation.contact-erased']]);
    await events.deliver('gateway--conversation', ev('conversation.conversation-closed', { conversationId: CONV_A }));
    await clock.advance(250);
    expect(frames.at(-1)?.data['state']).toBeNull();
  });

  it('control events read the settings; device events read devices and accounts', async () => {
    const { clock, bus, events, frames, builder } = setup();
    bus.on('v2.conversation.q.settings', () => ok({ aiMode: 'ON' } as never));
    bus.on('v2.phone.q.devices', () => ok({ devices: [] }));
    bus.on('v2.phone.q.accounts', () => ok({ accounts: [], registrations: [], versions: [] }));
    await builder.start();
    await events.deliver('gateway--conversation', ev('conversation.sends-halted', {}));
    await events.deliver('gateway--phone', ev('phone.device-state-changed', {}));
    await clock.advance(250);
    expect(frames).toEqual([
      { event: 'control', data: { cause: 'conversation.sends-halted', at: '2026-10-02T12:00:00.250Z', settings: { aiMode: 'ON' } } },
      { event: 'device', data: { cause: 'phone.device-state-changed', at: '2026-10-02T12:00:00.250Z', phone: { devices: { devices: [] }, accounts: { accounts: [], registrations: [], versions: [] } } } },
    ]);
    expect(bus.callsTo('v2.phone.q.accounts')[0]?.data).toEqual({ includeRemoved: false });
  });

  it('a failed read is retried after 1 s, at most 3 attempts, then dropped', async () => {
    const { clock, bus, events, frames, builder } = setup();
    await builder.start();
    await events.deliver('gateway--conversation', ev('conversation.ai-mode-changed', {}));
    await clock.advance(250 + 1_000 + 1_000 + 5_000);
    expect(bus.callsTo('v2.conversation.q.settings')).toHaveLength(3);
    expect(frames).toHaveLength(0);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/gateway test -- src/application/frame-builder.spec.ts`
Expected: FAIL — `Cannot find module './frame-builder' from 'src/application/frame-builder.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/gateway/src/application/frame-builder.ts`:

```ts
import type { Clock, IdGenerator, Scheduler } from '@jeeta/kernel';
import {
  SSE_CONTROL_CAUSES, SSE_CONVERSATION_CAUSES, SSE_DEVICE_CAUSES, type EventEnvelope, type EventType,
} from '@jeeta/contracts';
import type { EventFeed } from './ports/event-feed.port';
import type { CallContext, CommandBus } from './ports/upstream.port';

export const COALESCE_MS = 250;
export const FRAME_RETRY_MS = 1_000;
export const FRAME_MAX_ATTEMPTS = 3;

export interface FramePublisher { publish(event: 'conversation' | 'control' | 'device', data: unknown): void }
export interface FrameBuilderDeps {
  events: EventFeed;
  commands: CommandBus;
  hub: FramePublisher;
  clock: Clock;
  scheduler: Scheduler;
  ids: IdGenerator;
  /** Wall ms of the gateway's start: older events are acknowledged without a frame (contracts §6.7(c)). */
  bootAtMs: number;
  onError?: (message: string, error: unknown) => void;
}
interface PendingKey { cause: string; erased: boolean; attempts: number }

const isOneOf = (list: readonly string[], type: string): boolean => list.includes(type);

function conversationIdsOf(e: EventEnvelope<EventType>): string[] {
  const d = e.data as { conversationId?: unknown; conversationIds?: unknown };
  if (Array.isArray(d.conversationIds)) return d.conversationIds.filter((x): x is string => typeof x === 'string');
  return typeof d.conversationId === 'string' ? [d.conversationId] : [];
}

export class FrameBuilder {
  private readonly pending = new Map<string, PendingKey>();
  private readonly subs: Array<{ stop(): Promise<void> }> = [];
  private stopped = false;

  constructor(private readonly d: FrameBuilderDeps) {}

  async start(): Promise<void> {
    const handler = (e: EventEnvelope<EventType>): Promise<void> => {
      this.onEvent(e);
      return Promise.resolve();
    };
    this.subs.push(await this.d.events.start('gateway--conversation', handler));
    this.subs.push(await this.d.events.start('gateway--phone', handler));
  }

  async stop(): Promise<void> {
    this.stopped = true;
    for (const s of this.subs.splice(0)) await s.stop();
  }

  private onEvent(e: EventEnvelope<EventType>): void {
    if (Date.parse(e.occurredAt) < this.d.bootAtMs) return;
    if (isOneOf(SSE_CONVERSATION_CAUSES, e.type)) {
      const erased = e.type === 'conversation.contact-erased';
      for (const id of conversationIdsOf(e)) this.schedule(`conversation:${id}`, e.type, erased);
    } else if (isOneOf(SSE_CONTROL_CAUSES, e.type)) {
      this.schedule('control', e.type, false);
    } else if (isOneOf(SSE_DEVICE_CAUSES, e.type)) {
      this.schedule('device', e.type, false);
    }
  }

  private schedule(key: string, cause: string, erased: boolean): void {
    const p = this.pending.get(key);
    if (p !== undefined) {
      p.cause = cause;
      p.erased = p.erased || erased;
      return;
    }
    this.pending.set(key, { cause, erased, attempts: 0 });
    this.d.scheduler.setTimeout(() => void this.flush(key), COALESCE_MS);
  }

  private async flush(key: string): Promise<void> {
    const p = this.pending.get(key);
    if (p === undefined || this.stopped) return;
    p.attempts += 1;
    const ctx: CallContext = {
      correlationId: this.d.ids.next(), causationId: null, actor: { kind: 'system', id: 'gateway:stream' }, idempotencyKey: null,
    };
    const done = await this.build(key, p, ctx);
    if (done) {
      this.pending.delete(key);
    } else if (p.attempts >= FRAME_MAX_ATTEMPTS) {
      this.pending.delete(key);
      this.d.onError?.('frame dropped after retries', { key });
    } else {
      this.d.scheduler.setTimeout(() => void this.flush(key), FRAME_RETRY_MS);
    }
  }

  /** Reads the owner and publishes the frame; false when the read failed (the key is retried). */
  private async build(key: string, p: PendingKey, ctx: CallContext): Promise<boolean> {
    if (key === 'control') {
      const s = await this.d.commands.send('v2.conversation.q.settings', {}, ctx);
      if (!s.ok) return false;
      this.d.hub.publish('control', { cause: p.cause, at: this.d.clock.wallNowIso(), settings: s.value });
      return true;
    }
    if (key === 'device') {
      const [devices, accounts] = await Promise.all([
        this.d.commands.send('v2.phone.q.devices', {}, ctx),
        this.d.commands.send('v2.phone.q.accounts', { includeRemoved: false }, ctx),
      ]);
      if (!devices.ok || !accounts.ok) return false;
      this.d.hub.publish('device', { cause: p.cause, at: this.d.clock.wallNowIso(), phone: { devices: devices.value, accounts: accounts.value } });
      return true;
    }
    const conversationId = key.slice('conversation:'.length);
    if (p.erased) {
      this.d.hub.publish('conversation', { cause: p.cause, conversationId, at: this.d.clock.wallNowIso(), state: null });
      return true;
    }
    const r = await this.d.commands.send('v2.conversation.q.get', { conversationId }, ctx);
    if (!r.ok && r.error.code !== 'CONV_CONVERSATION_NOT_FOUND') return false;
    this.d.hub.publish('conversation', { cause: p.cause, conversationId, at: this.d.clock.wallNowIso(), state: r.ok ? r.value : null });
    return true;
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/gateway test -- src/application/frame-builder.spec.ts`
Expected: PASS — `Tests: 5 passed, 5 total`.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/services/gateway/src/application/frame-builder.ts v2/services/gateway/src/application/frame-builder.spec.ts
git commit -m "feat(v2-gateway): build coalesced conversation, control and device frames from the gateway consumers"
cd v2
```

### Task 12: Outbound adapters — token verifier, Cloudflare Access, monitor HTTP, bus feeds

The four adapters behind the application's ports. The Cloudflare Access verifier is the second, independent identity gate (spec §10.1): RS256 assertion, issuer `https://<team domain>`, audience the Access application's AUD tag, certificates fetched from `/cdn-cgi/access/certs` and refreshed hourly; with no certificate loaded every request fails closed. CI cannot reach Cloudflare, so the tests sign assertions with a local RSA key and serve its certificate from a local HTTP server (the owner's real check is in Task 16's runbook). The monitor HTTP adapter is spec §7.6's one HTTP exception: `GET /snapshot` and its SSE stream, read with `fetch`.

**Files:**
- Create: `v2/services/gateway/src/adapters/outbound/auth/token-verifier.adapter.ts`, `v2/services/gateway/src/adapters/outbound/access/cloudflare-access.adapter.ts`, `v2/services/gateway/src/adapters/outbound/monitor/sse-parser.ts`, `v2/services/gateway/src/adapters/outbound/monitor/monitor-http.adapter.ts`, `v2/services/gateway/src/adapters/outbound/bus/bus-feeds.adapter.ts`, `v2/services/gateway/test/support/jwt.ts`, `v2/services/gateway/test/support/access.ts`, `v2/services/gateway/test/support/http.ts`
- Test: `v2/services/gateway/src/adapters/outbound/auth/token-verifier.adapter.spec.ts`, `v2/services/gateway/src/adapters/outbound/access/cloudflare-access.adapter.spec.ts`, `v2/services/gateway/src/adapters/outbound/monitor/sse-parser.spec.ts`, `v2/services/gateway/src/adapters/outbound/monitor/monitor-http.adapter.spec.ts`, `v2/services/gateway/src/adapters/outbound/bus/bus-feeds.adapter.spec.ts`

**Interfaces:**
- Consumes: `createTokenVerifier(opts)`, `StaticJwksSource`, `type TokenVerifier`, `type JwksSource` from plan 01a — `v2/libs/auth-client/src/index.ts` (contracts §3.7); `MessageBus`, `InMemoryBus`, `InMemoryBusNetwork` from plan 01b — `v2/libs/bus/src/index.ts` (contracts §3.3); `makeEvent`, `MonitorSnapshotSchema`, `JwksDocument` from plan 01a; jose 6.2.12 `SignJWT`, `generateKeyPair`, `exportJWK`, `createLocalJWKSet`, `jwtVerify`; ports (Task 7).
- Produces: `class AuthClientTokenVerifier implements AccessTokenVerifier { constructor(verifier: TokenVerifier, jwks: JwksSource) }`; `class CloudflareAccessVerifier implements AccessAssertionVerifier { constructor(opts: CloudflareAccessOptions); start(): Promise<void>; stop(): void; refresh(): Promise<void> }`; `class SseParser { push(chunk: string): SseMessage[] }`, `interface SseMessage { id: string | null; event: string; data: string }`; `class FetchMonitorHttp implements MonitorHttp { constructor(opts: { baseUrl: string; fetchFn?: typeof fetch; timeoutMs?: number }) }`; `class BusLiveFeed implements LiveFeed`, `class BusEventFeed implements EventFeed`, `class BusStatusAdapter implements BusStatusSource` (each `constructor(bus: MessageBus)`); test support `newEd25519Key(kid)`, `jwksOf(...keys)`, `signAccessToken(key, claims)`, `newAccessKey(kid)`, `signAssertion(key, opts)`, `startHttpServer(handler): Promise<{ url: string; close(): Promise<void> }>`.

- [ ] **Step 1: Write the failing tests**

`v2/services/gateway/test/support/http.ts`:

```ts
import { createServer, type IncomingMessage, type ServerResponse } from 'node:http';
import type { AddressInfo } from 'node:net';

/** A throw-away HTTP server on a random 127.0.0.1 port. */
export async function startHttpServer(handler: (req: IncomingMessage, res: ServerResponse) => void): Promise<{ url: string; close(): Promise<void> }> {
  const server = createServer(handler);
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  const { port } = server.address() as AddressInfo;
  return {
    url: `http://127.0.0.1:${port}`,
    close: () => new Promise<void>((resolve) => { server.closeAllConnections(); server.close(() => resolve()); }),
  };
}

/** Polls a condition with real timers (for adapters that do real I/O). */
export async function eventually(cond: () => boolean, timeoutMs = 3_000): Promise<void> {
  const until = Date.now() + timeoutMs;
  while (!cond()) {
    if (Date.now() > until) throw new Error('condition not met in time');
    await new Promise((r) => setTimeout(r, 20));
  }
}
```

`v2/services/gateway/test/support/jwt.ts`:

```ts
import { SignJWT, exportJWK, generateKeyPair, type CryptoKey } from 'jose';
import type { AccessTokenClaims, JwkEd25519, JwksDocument } from '@jeeta/contracts';

/** Test-only Ed25519 keys made per run: no key material is committed. */
export interface Ed25519TestKey { kid: string; privateKey: CryptoKey; jwk: JwkEd25519 }
export async function newEd25519Key(kid: string): Promise<Ed25519TestKey> {
  const { publicKey, privateKey } = await generateKeyPair('EdDSA', { crv: 'Ed25519', extractable: true });
  const pub = await exportJWK(publicKey);
  return { kid, privateKey, jwk: { kty: 'OKP', crv: 'Ed25519', x: String(pub.x), kid, alg: 'EdDSA', use: 'sig' } };
}
export const jwksOf = (...keys: Ed25519TestKey[]): JwksDocument => ({
  keys: keys.map((k) => k.jwk), activeKid: keys[0]?.kid ?? 'k-20261002-000000', publishedAt: '2026-10-02T11:00:00.000Z',
});
export const signAccessToken = (key: Ed25519TestKey, claims: AccessTokenClaims): Promise<string> =>
  new SignJWT({ ...claims }).setProtectedHeader({ alg: 'EdDSA', kid: key.kid }).sign(key.privateKey);
```

`v2/services/gateway/test/support/access.ts`:

```ts
import { SignJWT, exportJWK, generateKeyPair, type CryptoKey, type JWK } from 'jose';

export const TEAM_DOMAIN = 'jeeta-test.cloudflareaccess.com';
export const ACCESS_AUD = 'aud-tag-0123456789abcdef';

/** A local stand-in for a Cloudflare Access signing key (RS256), made per run. */
export interface AccessTestKey { kid: string; privateKey: CryptoKey; jwk: JWK }
export async function newAccessKey(kid: string): Promise<AccessTestKey> {
  const { publicKey, privateKey } = await generateKeyPair('RS256', { extractable: true });
  return { kid, privateKey, jwk: { ...(await exportJWK(publicKey)), kid, alg: 'RS256', use: 'sig' } };
}
export function signAssertion(key: AccessTestKey, o: { nowSec: number; aud?: string; iss?: string; expInSec?: number }): Promise<string> {
  return new SignJWT({ email: 'operator@example.com', type: 'app' })
    .setProtectedHeader({ alg: 'RS256', kid: key.kid })
    .setIssuer(o.iss ?? `https://${TEAM_DOMAIN}`)
    .setAudience([o.aud ?? ACCESS_AUD])
    .setSubject('access-user')
    .setIssuedAt(o.nowSec).setNotBefore(o.nowSec).setExpirationTime(o.nowSec + (o.expInSec ?? 3_600))
    .sign(key.privateKey);
}
```

`v2/services/gateway/src/adapters/outbound/auth/token-verifier.adapter.spec.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { StaticJwksSource, createTokenVerifier } from '@jeeta/auth-client';
import { AuthClientTokenVerifier } from './token-verifier.adapter';
import { claimsAt, KID } from '../../../../test/support/claims';
import { jwksOf, newEd25519Key, signAccessToken } from '../../../../test/support/jwt';

const START = '2026-10-02T12:00:00.000Z';
const NOW = Date.parse(START) / 1000;

describe('AuthClientTokenVerifier (contracts §3.7)', () => {
  it('passes claims and the expired flag through, and the key status of the JWKS source', async () => {
    const key = await newEd25519Key(KID);
    const clock = new FakeClock(START);
    const jwks = new StaticJwksSource(jwksOf(key));
    const verifier = new AuthClientTokenVerifier(createTokenVerifier({ jwks, issuer: 'jeeta-v2-auth', audience: 'jeeta-v2', clock }), jwks);
    const token = await signAccessToken(key, claimsAt(NOW));
    const r = await verifier.verify(token, { acceptExpiredUpToMs: 0 });
    expect(r.ok && [r.value.claims.sid, r.value.expired]).toEqual([claimsAt(NOW).sid, false]);
    await clock.advance(700_000);
    const late = await verifier.verify(token, { acceptExpiredUpToMs: 3_600_000 });
    expect(late.ok && late.value.expired).toBe(true);
    expect((await verifier.verify(token, { acceptExpiredUpToMs: 0 })).ok).toBe(false);
    expect(verifier.keyCount()).toBe(1);
  });
});
```

`v2/services/gateway/src/adapters/outbound/access/cloudflare-access.adapter.spec.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { CloudflareAccessVerifier } from './cloudflare-access.adapter';
import { ACCESS_AUD, TEAM_DOMAIN, newAccessKey, signAssertion, type AccessTestKey } from '../../../../test/support/access';
import { eventually, startHttpServer } from '../../../../test/support/http';

const START = '2026-10-02T12:00:00.000Z';
const NOW = Date.parse(START) / 1000;

describe('CloudflareAccessVerifier (spec §7.7, §10.1: the second gate, fail closed)', () => {
  let key: AccessTestKey;
  let other: AccessTestKey;
  let certs: { status: number; body: unknown };
  let server: { url: string; close(): Promise<void> };
  let hits = 0;

  beforeAll(async () => {
    key = await newAccessKey('cf-1');
    other = await newAccessKey('cf-1');                                // same kid, another key: a forgery
    server = await startHttpServer((req, res) => {
      hits += 1;
      expect(req.url).toBe('/cdn-cgi/access/certs');
      res.writeHead(certs.status, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify(certs.body));
    });
  });
  afterAll(() => server.close());
  beforeEach(() => {
    certs = { status: 200, body: { keys: [key.jwk], public_cert: { kid: 'cf-1', cert: 'x' }, public_certs: [] } };
  });
  const make = (clock: FakeClock) => new CloudflareAccessVerifier({
    teamDomain: TEAM_DOMAIN, audience: ACCESS_AUD, certsUrl: `${server.url}/cdn-cgi/access/certs`, clock, scheduler: clock,
  });

  it('accepts an assertion signed by a certificate of the team domain for this application', async () => {
    const v = make(new FakeClock(START));
    await v.start();
    expect(v.keyCount()).toBe(1);
    expect(await v.verify(await signAssertion(key, { nowSec: NOW }))).toEqual({ ok: true, value: { email: 'operator@example.com' } });
  });

  it('refuses a missing, forged, other-application, other-team or expired assertion', async () => {
    const v = make(new FakeClock(START));
    await v.start();
    const cases: Array<[string, string | null]> = [
      ['missing', null],
      ['forged', await signAssertion(other, { nowSec: NOW })],
      ['wrong aud', await signAssertion(key, { nowSec: NOW, aud: 'another-application-aud' })],
      ['wrong team', await signAssertion(key, { nowSec: NOW, iss: 'https://evil.cloudflareaccess.com' })],
      ['expired', await signAssertion(key, { nowSec: NOW - 7_200, expInSec: 3_600 })],
      ['garbage', 'not.a.jwt'],
    ];
    for (const [label, assertion] of cases) {
      const r = await v.verify(assertion);
      expect([label, r.ok ? 'ACCEPTED' : r.error.code]).toEqual([label, 'GATEWAY_ACCESS_DENIED']);
    }
  });

  it('fails closed while no certificate is loaded, and retries until one is', async () => {
    certs = { status: 500, body: {} };
    const clock = new FakeClock(START);
    const v = make(clock);
    await v.start();
    expect(v.keyCount()).toBe(0);
    const r = await v.verify(await signAssertion(key, { nowSec: NOW }));
    expect(!r.ok && r.error.details).toEqual({ cause: 'NO_CERTIFICATES' });
    certs = { status: 200, body: { keys: [key.jwk] } };
    await clock.advance(30_000);
    await eventually(() => v.keyCount() === 1);
    expect((await v.verify(await signAssertion(key, { nowSec: NOW + 30 }))).ok).toBe(true);
    v.stop();
  });

  it('an assertion signed by a key not loaded yet re-reads the certificates at once, at most once a minute', async () => {
    const clock = new FakeClock(START);
    const v = make(clock);
    await v.start();
    const rotated = await newAccessKey('cf-3');
    certs = { status: 200, body: { keys: [key.jwk, rotated.jwk] } };
    const before = hits;
    expect((await v.verify(await signAssertion(rotated, { nowSec: NOW }))).ok).toBe(true);   // Cloudflare rotated: no hour of 403s
    expect(hits).toBe(before + 1);
    const stranger = await newAccessKey('cf-4');
    const r = await v.verify(await signAssertion(stranger, { nowSec: NOW }));
    expect([r.ok, hits]).toEqual([false, before + 1]);                                     // within the minute: no second fetch
    v.stop();
  });

  it('refreshes the certificates hourly (a rotation is picked up)', async () => {
    const clock = new FakeClock(START);
    const v = make(clock);
    await v.start();
    const before = hits;
    const rotated = await newAccessKey('cf-2');
    certs = { status: 200, body: { keys: [rotated.jwk] } };
    await clock.advance(3_600_000);
    await eventually(() => hits > before);
    await eventually(() => v.loadedAt() === '2026-10-02T13:00:00.000Z');
    expect((await v.verify(await signAssertion(rotated, { nowSec: NOW + 3_600 }))).ok).toBe(true);
    v.stop();
  });
});
```

`v2/services/gateway/src/adapters/outbound/monitor/sse-parser.spec.ts`:

```ts
import { SseParser } from './sse-parser';

describe('SseParser (the monitor HTTP stream, contracts §6.6(g))', () => {
  it('parses frames split across chunks, LF and CRLF, and skips comments and retry', () => {
    const p = new SseParser();
    expect(p.push('retry: 2000\n\nid: a-1\nevent: snap')).toEqual([]);
    expect(p.push('shot\ndata: {"x":1}\n\n: keepalive\r\n\r\nid: a-2\r\nevent: snapshot\r\ndata: {"x":')).toEqual([
      { id: 'a-1', event: 'snapshot', data: '{"x":1}' },
    ]);
    expect(p.push('2}\r\n\r\n')).toEqual([{ id: 'a-2', event: 'snapshot', data: '{"x":2}' }]);
  });
  it('joins multi-line data and defaults the event to message', () => {
    const p = new SseParser();
    expect(p.push('data: a\ndata: b\n\n')).toEqual([{ id: null, event: 'message', data: 'a\nb' }]);
  });
  it('waits when a chunk ends in a lone CR (the first half of CRLF)', () => {
    const p = new SseParser();
    expect(p.push('data: x\r')).toEqual([]);
    expect(p.push('\n\r\n')).toEqual([{ id: null, event: 'message', data: 'x' }]);
  });
});
```

`v2/services/gateway/src/adapters/outbound/monitor/monitor-http.adapter.spec.ts`:

```ts
import type { ServerResponse } from 'node:http';
import type { MonitorSnapshot } from '@jeeta/contracts';
import { FetchMonitorHttp } from './monitor-http.adapter';
import { eventually, startHttpServer } from '../../../../test/support/http';
import { sampleSnapshot } from '../../../../test/support/snapshot';

describe('FetchMonitorHttp (spec §7.6 HTTP exception)', () => {
  let mode: 'ok' | 'down' | 'bad' = 'ok';
  let streamRes: ServerResponse | null = null;
  let server: { url: string; close(): Promise<void> };
  beforeAll(async () => {
    server = await startHttpServer((req, res) => {
      if (req.url === '/snapshot') {
        if (mode === 'down') { res.writeHead(503); res.end(); return; }
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify(mode === 'ok' ? sampleSnapshot({ seq: 3 }) : { nope: true }));
        return;
      }
      res.writeHead(200, { 'Content-Type': 'text/event-stream' });
      streamRes = res;
      res.write('retry: 2000\n\n');
    });
  });
  afterAll(() => server.close());

  it('reads the snapshot; a refusal or a dead monitor is BUS_UNAVAILABLE, a malformed one COMMON_INTERNAL', async () => {
    const m = new FetchMonitorHttp({ baseUrl: server.url });
    mode = 'ok';
    const a = await m.snapshot();
    expect(a.ok && a.value.seq).toBe(3);
    mode = 'down';
    expect((await m.snapshot()).ok ? 'ok' : 'BUS_UNAVAILABLE').toBe('BUS_UNAVAILABLE');
    mode = 'bad';
    const c = await m.snapshot();
    expect(!c.ok && c.error.code).toBe('COMMON_INTERNAL');
    const dead = new FetchMonitorHttp({ baseUrl: 'http://127.0.0.1:9', timeoutMs: 500 });
    const d = await dead.snapshot();
    expect(!d.ok && d.error.code).toBe('BUS_UNAVAILABLE');
  });

  it('streams snapshot frames until stopped; the end of the stream is reported', async () => {
    const got: MonitorSnapshot[] = [];
    const errors: string[] = [];
    const m = new FetchMonitorHttp({ baseUrl: server.url });
    const s = m.stream((snap) => got.push(snap), (e) => errors.push(e.code));
    await eventually(() => streamRes !== null);
    const text = JSON.stringify(sampleSnapshot({ seq: 11 }));
    streamRes?.write(`id: b-1\nevent: snapshot\ndata: ${text.slice(0, 40)}`);
    streamRes?.write(`${text.slice(40)}\n\n`);
    await eventually(() => got.length === 1);
    expect(got[0]?.seq).toBe(11);
    streamRes?.end();
    await eventually(() => errors.length === 1);
    expect(errors).toEqual(['BUS_UNAVAILABLE']);
    s.stop();
    streamRes = null;
    const quiet: string[] = [];
    const s2 = m.stream(() => undefined, (e) => quiet.push(e.code));
    await eventually(() => streamRes !== null);
    s2.stop();
    await new Promise((r) => setTimeout(r, 100));
    expect(quiet).toEqual([]);                                         // a deliberate stop is not an error
  });
});
```

`v2/services/gateway/src/adapters/outbound/bus/bus-feeds.adapter.spec.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { InMemoryBus, InMemoryBusNetwork } from '@jeeta/bus';
import { makeEvent, type EventEnvelope, type EventType, type MonitorSnapshot } from '@jeeta/contracts';
import { BusEventFeed, BusLiveFeed, BusStatusAdapter } from './bus-feeds.adapter';
import { OPERATOR, SESSION, TENANT } from '../../../../test/support/claims';
import { sampleSnapshot } from '../../../../test/support/snapshot';

describe('bus feed adapters over MessageBus (contracts §3.3)', () => {
  function setup() {
    const clock = new FakeClock('2026-10-02T12:00:00.000Z');
    const network = new InMemoryBusNetwork();
    const mk = (service: 'gateway' | 'auth' | 'monitor') => new InMemoryBus({ service, tenantId: TENANT, clock, scheduler: clock, network });
    return { gateway: mk('gateway'), auth: mk('auth'), monitor: mk('monitor') };
  }

  it('LiveFeed receives v2.monitor.live', async () => {
    const { gateway, monitor } = setup();
    const got: MonitorSnapshot[] = [];
    const sub = await new BusLiveFeed(gateway).subscribe((s) => got.push(s));
    monitor.publishLive(sampleSnapshot({ seq: 5 }));
    await gateway.settle();
    expect(got.map((s) => s.seq)).toEqual([5]);
    await sub.stop();
  });

  it('EventFeed runs the pre-provisioned durable gateway--auth', async () => {
    const { gateway, auth } = setup();
    const got: Array<EventEnvelope<EventType>> = [];
    await new BusEventFeed(gateway).start('gateway--auth', (e) => { got.push(e); return Promise.resolve(); });
    await auth.publishEvent(makeEvent('auth.session-revoked', {
      sessionId: SESSION, operatorId: OPERATOR, reason: 'LOGOUT', revokedAt: '2026-10-02T12:00:00.000Z',
    }, {
      id: '01900000-0000-7000-8000-0000000e0001', occurredAt: '2026-10-02T12:00:00.000Z', tenantId: TENANT,
      correlationId: '01900000-0000-7000-8000-0000000e0002', causationId: null, actor: { kind: 'system', id: 'auth:session' },
    }));
    await gateway.settle();
    expect(got.map((e) => e.type)).toEqual(['auth.session-revoked']);
  });

  it('BusStatusAdapter mirrors MessageBus.status()', () => {
    const { gateway } = setup();
    const status = new BusStatusAdapter(gateway);
    expect(status.connected()).toBe(true);
    gateway.setConnected(false);
    expect(status.connected()).toBe(false);
    expect(status.reconnects()).toBe(gateway.status().reconnects);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/gateway test -- src/adapters/outbound`
Expected: FAIL — `Cannot find module './token-verifier.adapter'`, `'./cloudflare-access.adapter'`, `'./sse-parser'`, `'./monitor-http.adapter'`, `'./bus-feeds.adapter'`.

- [ ] **Step 3: Implement**

`v2/services/gateway/src/adapters/outbound/auth/token-verifier.adapter.ts`:

```ts
import { ok, type Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import type { JwksSource, TokenVerifier } from '@jeeta/auth-client';
import type { AccessTokenVerifier, VerifiedAccess } from '../../../application/ports/access-token-verifier.port';

/** The gateway is the one verifier of operator tokens (spec §6.3); keys from KV + file (spec §7.1). */
export class AuthClientTokenVerifier implements AccessTokenVerifier {
  constructor(private readonly verifier: TokenVerifier, private readonly jwks: JwksSource) {}

  async verify(token: string | null, opts: { acceptExpiredUpToMs: number }): Promise<Result<VerifiedAccess, AppError>> {
    const r = await this.verifier.verify(token, { acceptExpiredUpToMs: opts.acceptExpiredUpToMs });
    return r.ok ? ok({ claims: r.value.claims, expired: r.value.expired }) : r;
  }
  keyCount(): number {
    return this.jwks.keyCount();
  }
  loadedAt(): string | null {
    return this.jwks.loadedAt();
  }
}
```

`v2/services/gateway/src/adapters/outbound/access/cloudflare-access.adapter.ts`:

```ts
import { createLocalJWKSet, jwtVerify, type JSONWebKeySet, type JWK } from 'jose';
import { err, ok, type Clock, type Result, type Scheduler, type TimerHandle } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import { gwError } from '../../../application/http-types';
import type { AccessAssertionVerifier } from '../../../application/ports/access-assertion.port';

export interface CloudflareAccessOptions {
  teamDomain: string;                 // GATEWAY_CF_ACCESS_TEAM_DOMAIN, e.g. <team>.cloudflareaccess.com
  audience: string;                   // GATEWAY_CF_ACCESS_AUD
  /** Default https://<teamDomain>/cdn-cgi/access/certs (contracts §7.1); tests serve their own. */
  certsUrl?: string;
  clock: Clock;
  scheduler: Scheduler;
  fetchFn?: typeof fetch;
  refreshEveryMs?: number;            // 3 600 000: "refreshed hourly"
  retryEveryMs?: number;              // 30 000 while no certificate is loaded
  fetchTimeoutMs?: number;            // 10 000
  /** An assertion whose kid is not loaded (Cloudflare rotated its signing key) re-reads the certificates at once, at
   *  most once per this interval, instead of refusing every request until the next hourly refresh. */
  unknownKidRefreshMinMs?: number;    // 60 000
  onError?: (error: unknown) => void;
}

const deny = (cause: string): AppError => gwError('GATEWAY_ACCESS_DENIED', 'Cloudflare Access assertion missing or invalid', { cause });
const codeOf = (e: unknown): string =>
  typeof e === 'object' && e !== null && typeof (e as { code?: unknown }).code === 'string' ? (e as { code: string }).code : 'INVALID';
const isRsaKey = (k: unknown): k is JWK => typeof k === 'object' && k !== null && (k as { kty?: unknown }).kty === 'RSA';

/** Spec §7.7: every request's Cf-Access-Jwt-Assertion is checked here, so a misconfigured Access still refuses. */
export class CloudflareAccessVerifier implements AccessAssertionVerifier {
  private keySet: ReturnType<typeof createLocalJWKSet> | null = null;
  private keys = 0;
  private loaded: string | null = null;
  private timer: TimerHandle | null = null;
  private stopped = false;
  private lastUnknownKidRefreshMs: number | null = null;
  private readonly certsUrl: string;
  private readonly fetchFn: typeof fetch;

  constructor(private readonly o: CloudflareAccessOptions) {
    this.certsUrl = o.certsUrl ?? `https://${o.teamDomain}/cdn-cgi/access/certs`;
    this.fetchFn = o.fetchFn ?? fetch;
  }

  /** Loads the certificates once; never rejects (a failure leaves the gate closed and schedules a retry). */
  async start(): Promise<void> {
    await this.refresh();
  }

  stop(): void {
    this.stopped = true;
    this.timer?.cancel();
  }

  async refresh(): Promise<void> {
    try {
      const res = await this.fetchFn(this.certsUrl, { signal: AbortSignal.timeout(this.o.fetchTimeoutMs ?? 10_000) });
      if (!res.ok) throw new Error(`Access certificates answered HTTP ${res.status}`);
      const body = (await res.json()) as { keys?: unknown };
      const keys = Array.isArray(body.keys) ? body.keys.filter(isRsaKey) : [];
      if (keys.length === 0) throw new Error('Access certificates carry no RSA key');
      const set: JSONWebKeySet = { keys };
      this.keySet = createLocalJWKSet(set);
      this.keys = keys.length;
      this.loaded = this.o.clock.wallNowIso();
    } catch (e) {
      this.o.onError?.(e);
    }
    if (!this.stopped) {
      this.timer?.cancel();                // an on-demand refresh (unknown kid) replaces the scheduled one
      this.timer = this.o.scheduler.setTimeout(() => void this.refresh(), this.keys > 0 ? (this.o.refreshEveryMs ?? 3_600_000) : (this.o.retryEveryMs ?? 30_000));
    }
  }

  async verify(assertion: string | null): Promise<Result<{ email: string | null }, AppError>> {
    if (this.keySet === null) return err(deny('NO_CERTIFICATES'));
    if (assertion === null || assertion === '') return err(deny('MISSING'));
    const first = await this.check(assertion);
    if (first.ok || first.error.details?.['cause'] !== 'ERR_JWKS_NO_MATCHING_KEY' || !this.claimUnknownKidRefresh()) return first;
    await this.refresh();
    return this.check(assertion);
  }

  keyCount(): number {
    return this.keys;
  }
  loadedAt(): string | null {
    return this.loaded;
  }

  private claimUnknownKidRefresh(): boolean {
    const now = this.o.clock.monotonicMs();
    const minMs = this.o.unknownKidRefreshMinMs ?? 60_000;
    if (this.lastUnknownKidRefreshMs !== null && now - this.lastUnknownKidRefreshMs < minMs) return false;
    this.lastUnknownKidRefreshMs = now;
    return true;
  }

  private async check(assertion: string): Promise<Result<{ email: string | null }, AppError>> {
    if (this.keySet === null) return err(deny('NO_CERTIFICATES'));
    try {
      const { payload } = await jwtVerify(assertion, this.keySet, {
        issuer: `https://${this.o.teamDomain}`, audience: this.o.audience, algorithms: ['RS256'], currentDate: this.o.clock.wallNow(),
      });
      const email = payload['email'];
      return ok({ email: typeof email === 'string' ? email : null });
    } catch (e) {
      return err(deny(codeOf(e)));
    }
  }
}
```

`v2/services/gateway/src/adapters/outbound/monitor/sse-parser.ts`:

```ts
export interface SseMessage { id: string | null; event: string; data: string }

/** Minimal text/event-stream parser (WHATWG "event stream interpretation"): fields id, event, data; comments skipped. */
export class SseParser {
  private buffer = '';
  private id: string | null = null;
  private event = '';
  private data: string[] = [];

  push(chunk: string): SseMessage[] {
    this.buffer += chunk;
    const out: SseMessage[] = [];
    for (;;) {
      const m = /\r\n|\r|\n/.exec(this.buffer);
      if (m === null) break;
      if (m[0] === '\r' && m.index === this.buffer.length - 1) break;   // maybe the first half of CRLF
      const line = this.buffer.slice(0, m.index);
      this.buffer = this.buffer.slice(m.index + m[0].length);
      if (line === '') {
        if (this.data.length > 0) out.push({ id: this.id, event: this.event === '' ? 'message' : this.event, data: this.data.join('\n') });
        this.event = '';
        this.data = [];
        continue;
      }
      if (line.startsWith(':')) continue;
      const colon = line.indexOf(':');
      const field = colon < 0 ? line : line.slice(0, colon);
      let value = colon < 0 ? '' : line.slice(colon + 1);
      if (value.startsWith(' ')) value = value.slice(1);
      if (field === 'data') this.data.push(value);
      else if (field === 'event') this.event = value;
      else if (field === 'id') this.id = value;
    }
    return out;
  }
}
```

`v2/services/gateway/src/adapters/outbound/monitor/monitor-http.adapter.ts`:

```ts
import { err, ok, type Result } from '@jeeta/kernel';
import { MonitorSnapshotSchema, type AppError, type MonitorSnapshot } from '@jeeta/contracts';
import { gwError } from '../../../application/http-types';
import type { MonitorHttp } from '../../../application/ports/monitor-http.port';
import { SseParser } from './sse-parser';

/** Spec §7.6 HTTP exception: the board while the bus is down (GATEWAY_MONITOR_HTTP_URL, default http://monitor:4160). */
export class FetchMonitorHttp implements MonitorHttp {
  private readonly fetchFn: typeof fetch;
  constructor(private readonly o: { baseUrl: string; fetchFn?: typeof fetch; timeoutMs?: number }) {
    this.fetchFn = o.fetchFn ?? fetch;
  }

  async snapshot(): Promise<Result<MonitorSnapshot, AppError>> {
    try {
      const res = await this.fetchFn(`${this.o.baseUrl}/snapshot`, {
        signal: AbortSignal.timeout(this.o.timeoutMs ?? 2_000), headers: { Accept: 'application/json' },
      });
      if (!res.ok) return err(gwError('BUS_UNAVAILABLE', `the monitor snapshot answered HTTP ${res.status}`));
      const parsed = MonitorSnapshotSchema.safeParse(await res.json());
      return parsed.success ? ok(parsed.data) : err(gwError('COMMON_INTERNAL', 'the monitor snapshot failed its schema'));
    } catch {
      return err(gwError('BUS_UNAVAILABLE', 'the monitor is unreachable over HTTP'));
    }
  }

  stream(onSnapshot: (s: MonitorSnapshot) => void, onError: (e: AppError) => void): { stop(): void } {
    const ac = new AbortController();
    const run = async (): Promise<void> => {
      const res = await this.fetchFn(`${this.o.baseUrl}/snapshot/stream`, { signal: ac.signal, headers: { Accept: 'text/event-stream' } });
      if (!res.ok || res.body === null) throw new Error(`HTTP ${res.status}`);
      const reader = res.body.getReader();
      const decoder = new TextDecoder();
      const parser = new SseParser();
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        for (const m of parser.push(decoder.decode(value, { stream: true }))) {
          if (m.event !== 'snapshot') continue;
          try {
            const parsed = MonitorSnapshotSchema.safeParse(JSON.parse(m.data));
            if (parsed.success) onSnapshot(parsed.data);
          } catch {
            // a malformed frame is skipped; the next one carries the whole state again
          }
        }
      }
    };
    run().then(
      () => { if (!ac.signal.aborted) onError(gwError('BUS_UNAVAILABLE', 'the monitor snapshot stream ended')); },
      () => { if (!ac.signal.aborted) onError(gwError('BUS_UNAVAILABLE', 'the monitor snapshot stream failed')); },
    );
    return { stop: () => ac.abort() };
  }
}
```

`v2/services/gateway/src/adapters/outbound/bus/bus-feeds.adapter.ts`:

```ts
import type { MessageBus } from '@jeeta/bus';
import type { EventEnvelope, EventType, MonitorSnapshot } from '@jeeta/contracts';
import type { BusStatusSource } from '../../../application/ports/bus-status.port';
import type { EventFeed, GatewayConsumer } from '../../../application/ports/event-feed.port';
import type { LiveFeed } from '../../../application/ports/live-feed.port';

/** v2.monitor.live — only the gateway subscribes (contracts §5.6). */
export class BusLiveFeed implements LiveFeed {
  constructor(private readonly bus: MessageBus) {}
  async subscribe(onSnapshot: (s: MonitorSnapshot) => void): Promise<{ stop(): Promise<void> }> {
    const sub = await this.bus.subscribeLive(onSnapshot);
    return { stop: () => sub.stop() };
  }
}

/** The pre-provisioned durables gateway--auth / --conversation / --phone (no gate: the gateway has no database). */
export class BusEventFeed implements EventFeed {
  constructor(private readonly bus: MessageBus) {}
  async start(consumer: GatewayConsumer, onEvent: (e: EventEnvelope<EventType>) => Promise<void>) {
    const sub = await this.bus.consume(consumer, async (event) => {
      await onEvent(event);
    });
    return { stop: () => sub.stop(), lastPullOkAt: () => sub.lastPullOkAt() };
  }
}

export class BusStatusAdapter implements BusStatusSource {
  constructor(private readonly bus: MessageBus) {}
  connected(): boolean {
    return this.bus.status().connected;
  }
  reconnects(): number {
    return this.bus.status().reconnects;
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/gateway test -- src/adapters/outbound && pnpm typecheck`
Expected: PASS — `Tests: 14 passed, 14 total`; typecheck exits 0.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/services/gateway/src/adapters/outbound v2/services/gateway/test/support
git commit -m "feat(v2-gateway): add the token, Cloudflare Access, monitor HTTP and bus feed adapters"
cd v2
```

### Task 13: Inbound HTTP adapters — the edge, the generic route handler, the SSE endpoint

The NestJS edge (spec §6.1: NestJS only in adapters and composition). An Express middleware installed before the routes gives every response its `X-Request-Id`, the CSP and `nosniff` (also errors and static files), runs the Cloudflare Access step for every path except `/health/live`, `/health/ready`, `/metrics`, serves the console's static files with the `index.html` fallback, and answers 404 for any other non-GET. Two controllers: `GET /api/stream` (declared first) writes the event stream itself — not `@Sse()`, which queues without bound on a slow client — and `@All(['api', 'api/*path'])` hands every other `/api` request to the pipeline (the bare `/api` too, so it is answered `404 GATEWAY_ROUTE_NOT_FOUND` as an `HttpErrorBody`, not with Nest's own 404 body). The Nest app runs with `bodyParser: false` (G3), so the controller reads the raw body under `GATEWAY_BODY_LIMIT_BYTES` and answers `413 GATEWAY_PAYLOAD_TOO_LARGE` itself.

**Files:**
- Create: `v2/services/gateway/src/adapters/inbound/http/read-body.ts`, `write-response.ts`, `static-files.ts`, `edge.middleware.ts`, `express-sse-connection.ts`, `http.tokens.ts`, `api.controller.ts`, `stream.controller.ts`, `http.module.ts` (all under `v2/services/gateway/src/adapters/inbound/http/`)
- Test: `v2/services/gateway/src/adapters/inbound/http/http-edge.spec.ts`

**Interfaces:**
- Consumes: `cookieValue`, `refreshTokenFromCookieHeader` from plan 01a — `v2/libs/auth-client/src/index.ts`; `ACCESS_COOKIE`, `ACCESS_ASSERTION_HEADER`, `REQUEST_ID_HEADER` from plan 01a — `v2/libs/contracts/src/http/common.ts`; `@nestjs/common` 11.2.7 `Controller`, `All`, `Get`, `Req`, `Res`, `Inject`, `Module`, `DynamicModule`; `NestFactory` (`@nestjs/core`), `NestExpressApplication` (`@nestjs/platform-express`); Tasks 3, 7, 8, 10.
- Produces: `readBody(req: IncomingMessage, limitBytes: number): Promise<{ ok: true; text: string | null } | { ok: false; reason: 'TOO_LARGE' }>`; `writeApiResponse(res: ServerResponse, r: ApiResponse): void`; `serveConsoleFile(req, res, consoleDir: string, path: string): Promise<void>`; `createEdgeMiddleware(d: EdgeDeps): (req, res, next) => void` with `interface EdgeDeps { ids: IdGenerator; access: AccessAssertionVerifier; accessRequired: boolean; consoleDir: string }`; `class ExpressSseConnection implements SseConnection`; `GATEWAY_HTTP` token + `interface GatewayHttpDeps { pipeline: RequestPipeline; hub: StreamHub; authenticator: Authenticator; ids: IdGenerator; bodyLimitBytes: number; onResponse?: (req: ApiRequest, res: ApiResponse) => void }`; `class GatewayHttpModule { static forRoot(deps: GatewayHttpDeps): DynamicModule }`.

- [ ] **Step 1: Write the failing test**

`v2/services/gateway/src/adapters/inbound/http/http-edge.spec.ts`:

```ts
import 'reflect-metadata';
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { AddressInfo } from 'node:net';
import { Module } from '@nestjs/common';
import { NestFactory } from '@nestjs/core';
import type { NestExpressApplication } from '@nestjs/platform-express';
import { RealScheduler, SequenceIdGenerator, SystemClock, err, ok } from '@jeeta/kernel';
import { HTTP_ROUTES, type SessionTokens } from '@jeeta/contracts';
import { createRevocationSet } from '../../../domain/revocation-set';
import { createSseRing } from '../../../domain/sse-ring';
import { AuthReachability } from '../../../application/auth-reachability';
import { Authenticator } from '../../../application/authenticate';
import { RequestPipeline } from '../../../application/request-pipeline';
import { StreamHub } from '../../../application/stream-hub';
import type { AccessAssertionVerifier } from '../../../application/ports/access-assertion.port';
import { SseParser, type SseMessage } from '../../outbound/monitor/sse-parser';
import { createEdgeMiddleware } from './edge.middleware';
import { GatewayHttpModule } from './http.module';
import { FakeAccessTokenVerifier } from '../../../../test/fakes/access-token-verifier.fake';
import { FakeBusStatus } from '../../../../test/fakes/bus-status.fake';
import { FakeLiveFeed } from '../../../../test/fakes/feeds.fake';
import { FakeMonitorHttp } from '../../../../test/fakes/monitor-http.fake';
import { ScriptedCommandBus } from '../../../../test/fakes/scripted-command-bus.fake';
import { OPERATOR, SESSION, TENANT, claimsAt } from '../../../../test/support/claims';
import { eventually } from '../../../../test/support/http';

const ORIGIN = 'https://console.example.com';
const KEY = '01900000-0000-7000-8000-00000000c001';
const CSP = "default-src 'self'; script-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'";
const access: AccessAssertionVerifier = {
  verify: (a) => Promise.resolve(a === 'good-assertion' ? ok({ email: null })
    : err({ code: 'GATEWAY_ACCESS_DENIED', message: 'denied', retriable: false, details: { cause: 'MISSING' } })),
  keyCount: () => 1,
  loadedAt: () => null,
};

describe('gateway HTTP edge (contracts §7.1, §7.4, spec §7.7)', () => {
  let app: NestExpressApplication;
  let base: string;
  let bus: ScriptedCommandBus;
  let hub: StreamHub;
  let verifier: FakeAccessTokenVerifier;
  let cookie: string;

  beforeAll(async () => {
    const consoleDir = mkdtempSync(join(tmpdir(), 'console-'));
    mkdirSync(join(consoleDir, 'assets'));
    writeFileSync(join(consoleDir, 'index.html'), '<!doctype html><title>Jeeta</title>');
    writeFileSync(join(consoleDir, 'assets', 'app-1.js'), 'console.log(1)');
    const clock = new SystemClock();
    const scheduler = new RealScheduler();
    const ids = new SequenceIdGenerator(clock);
    verifier = new FakeAccessTokenVerifier(clock);
    const busStatus = new FakeBusStatus();
    const reachability = new AuthReachability(busStatus);
    const revocations = createRevocationSet({ startedAtMs: Date.now(), readOnlyMaxMs: 3_600_000 });
    const authenticator = new Authenticator({ verifier, revocations, reachability, clock, tenantId: TENANT, readOnlyMaxMs: 3_600_000 });
    bus = new ScriptedCommandBus();
    const monitorHttp = new FakeMonitorHttp();
    const pipeline = new RequestPipeline({ routes: HTTP_ROUTES, commands: bus, authenticator, reachability, busStatus, monitorHttp, ids, clock, config: { publicOrigin: ORIGIN, readOnlyMaxMs: 3_600_000 } });
    hub = new StreamHub({
      ring: createSseRing('mfqk7a00'), boot: { bootId: () => 'mfqk7a00' }, commands: bus, live: new FakeLiveFeed(), monitorHttp, busStatus,
      reachability, clock, scheduler, ids, config: { maxClients: 2, maxBufferedBytes: 1_048_576, keepaliveMs: 15_000, readOnlyMaxMs: 3_600_000 },
    });
    await hub.start();
    @Module({ imports: [GatewayHttpModule.forRoot({ pipeline, hub, authenticator, ids, bodyLimitBytes: 1024 })] })
    class TestModule {}
    app = await NestFactory.create<NestExpressApplication>(TestModule, { bodyParser: false, logger: false });
    app.disable('x-powered-by');
    app.use(createEdgeMiddleware({ ids, access, accessRequired: true, consoleDir }));
    await app.listen(0, '127.0.0.1');
    base = `http://127.0.0.1:${(app.getHttpServer().address() as AddressInfo).port}`;
    cookie = `__Host-jeeta_at=${verifier.issue(claimsAt(Math.floor(Date.now() / 1000)))}`;
  });
  afterAll(async () => {
    hub.closeAll('SHUTDOWN');
    await hub.stop();
    await app.close();
  });

  const get = (path: string, headers: Record<string, string> = {}) => fetch(`${base}${path}`, { headers: { 'cf-access-jwt-assertion': 'good-assertion', ...headers } });
  const post = (path: string, body: string, headers: Record<string, string> = {}) => fetch(`${base}${path}`, {
    method: 'POST', body,
    headers: { 'cf-access-jwt-assertion': 'good-assertion', 'content-type': 'application/json', 'x-requested-with': 'jeeta-console', origin: ORIGIN, 'sec-fetch-site': 'same-origin', ...headers },
  });

  it('refuses every non-exempt path without a valid Access assertion, with the security headers', async () => {
    for (const path of ['/api/auth/me', '/', '/assets/app-1.js', '/api/stream']) {
      const res = await fetch(`${base}${path}`);
      const body = (await res.json()) as { error: { code: string }; requestId: string };
      expect([path, res.status, body.error.code]).toEqual([path, 403, 'GATEWAY_ACCESS_DENIED']);
      expect(res.headers.get('content-security-policy')).toBe(CSP);
      expect(res.headers.get('x-content-type-options')).toBe('nosniff');
      expect(res.headers.get('x-request-id')).toBe(body.requestId);
      expect(res.headers.get('x-powered-by')).toBeNull();
    }
    const health = await fetch(`${base}/health/live`);                 // exempt: reaches the routes (none in this test module)
    expect(health.status).toBe(404);
    expect(health.headers.get('content-security-policy')).toBe(CSP);
  });

  it('serves the console: hashed assets immutable, the shell no-cache, unknown routes fall back to index.html', async () => {
    const shell = await get('/');
    expect([shell.status, shell.headers.get('content-type'), shell.headers.get('cache-control')]).toEqual([200, 'text/html; charset=utf-8', 'no-cache']);
    const asset = await get('/assets/app-1.js');
    expect([asset.headers.get('content-type'), asset.headers.get('cache-control')]).toEqual(['text/javascript; charset=utf-8', 'public, max-age=31536000, immutable']);
    expect(await (await get('/kurulum')).text()).toContain('<title>Jeeta</title>');
    expect((await get('/assets/missing.js')).status).toBe(404);
    expect((await get('/..%2f..%2fetc%2fpasswd')).status).toBe(404);
    const bare = await get('/api');
    expect([bare.status, ((await bare.json()) as { error: { code: string } }).error.code]).toEqual([404, 'GATEWAY_ROUTE_NOT_FOUND']);
    const postOther = await post('/kurulum', '{}');
    expect([postOther.status, ((await postOther.json()) as { error: { code: string } }).error.code]).toEqual([404, 'GATEWAY_ROUTE_NOT_FOUND']);
  });

  it('API responses: no-store, Set-Cookie as separate headers, 413 above the body limit', async () => {
    bus.on('v2.auth.cmd.complete-2fa', () => ok({
      accessToken: 'eyJ.a.b', accessTokenExpiresAt: new Date(Date.now() + 600_000).toISOString(),
      session: { sessionId: SESSION, method: 'TOTP', authTime: new Date().toISOString(), stepUpAt: null, expiresAt: new Date(Date.now() + 86_400_000).toISOString() },
      operator: { id: OPERATOR, email: 'operator@example.com', name: 'Operator', twoFactorEnabled: true, lastLoginAt: null },
      refreshToken: 'R'.repeat(43), refreshTokenExpiresAt: new Date(Date.now() + 86_400_000).toISOString(),
    } satisfies SessionTokens));
    const res = await post('/api/auth/2fa', JSON.stringify({ method: 'TOTP', challengeToken: 'c'.repeat(43), code: '123456' }));
    expect(res.status).toBe(200);
    expect(res.headers.get('cache-control')).toBe('no-store');
    expect(res.headers.getSetCookie().map((c) => c.split('=')[0])).toEqual(['__Host-jeeta_at', '__Secure-jeeta_rt']);
    expect(await res.text()).not.toContain('eyJ.a.b');
    const big = await post('/api/auth/login', JSON.stringify({ email: 'operator@example.com', password: 'x'.repeat(2_000) }));
    expect([big.status, ((await big.json()) as { error: { code: string } }).error.code]).toEqual([413, 'GATEWAY_PAYLOAD_TOO_LARGE']);
  });

  it('answers evidence as image bytes', async () => {
    const id = '01900000-0000-7000-8000-00000000d001';
    bus.on('v2.phone.q.evidence', () => ok({ evidenceId: id, kind: 'SCREENSHOT', capturedAt: '2026-10-02T12:00:00.000Z', intentId: null, mime: 'image/png', imageBase64: 'AAEC' }));
    const res = await get(`/api/phone/evidence/${id}`, { cookie });
    expect([res.status, res.headers.get('content-type'), [...new Uint8Array(await res.arrayBuffer())]]).toEqual([200, 'image/png', [0, 1, 2]]);
  });

  it('GET /api/stream: event-stream headers, retry first, a snapshot, live frames, closing on revocation', async () => {
    const ac = new AbortController();
    const res = await fetch(`${base}/api/stream`, { signal: ac.signal, headers: { 'cf-access-jwt-assertion': 'good-assertion', cookie } });
    expect([res.status, res.headers.get('content-type'), res.headers.get('cache-control'), res.headers.get('x-accel-buffering')])
      .toEqual([200, 'text/event-stream; charset=utf-8', 'no-store', 'no']);
    const reader = res.body!.getReader();
    const decoder = new TextDecoder();
    const parser = new SseParser();
    let raw = '';
    const messages: SseMessage[] = [];
    const pump = (async () => {
      for (;;) {
        const { done, value } = await reader.read();
        if (done) return;
        const text = decoder.decode(value, { stream: true });
        raw += text;
        messages.push(...parser.push(text));
      }
    })();
    await eventually(() => messages.some((m) => m.event === 'snapshot'));
    expect(raw.startsWith('retry: 2000\n\n')).toBe(true);
    hub.publish('control', { cause: 'conversation.sends-halted' });
    await eventually(() => messages.some((m) => m.event === 'control'));
    hub.closeSession(SESSION);
    await pump;
    expect(messages.at(-1)).toMatchObject({ event: 'closing', id: messages.find((m) => m.event === 'control')?.id });
    expect(JSON.parse(messages.at(-1)!.data)).toMatchObject({ reason: 'SESSION_REVOKED' });
  });

  it('a stream without a valid access cookie is 401; beyond GATEWAY_SSE_MAX_CLIENTS it is 503 GATEWAY_STREAM_LIMIT', async () => {
    expect((await get('/api/stream')).status).toBe(401);
    const a1 = new AbortController();
    const a2 = new AbortController();
    await fetch(`${base}/api/stream`, { signal: a1.signal, headers: { 'cf-access-jwt-assertion': 'good-assertion', cookie } });
    await fetch(`${base}/api/stream`, { signal: a2.signal, headers: { 'cf-access-jwt-assertion': 'good-assertion', cookie } });
    await eventually(() => hub.clientCount() === 2);
    const third = await get('/api/stream', { cookie });
    expect([third.status, ((await third.json()) as { error: { code: string } }).error.code]).toEqual([503, 'GATEWAY_STREAM_LIMIT']);
    a1.abort();
    a2.abort();
    await eventually(() => hub.clientCount() === 0);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/gateway test -- src/adapters/inbound/http/http-edge.spec.ts`
Expected: FAIL — `Cannot find module './edge.middleware' from 'src/adapters/inbound/http/http-edge.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/gateway/src/adapters/inbound/http/read-body.ts`:

```ts
import type { IncomingMessage } from 'node:http';

export type BodyResult = { ok: true; text: string | null } | { ok: false; reason: 'TOO_LARGE' };

/** Reads the raw body under GATEWAY_BODY_LIMIT_BYTES (the Nest app has no body parser, G3). The rest of an oversized
 *  body is drained and discarded so the 413 can still be written. */
export function readBody(req: IncomingMessage, limitBytes: number): Promise<BodyResult> {
  const declared = Number(req.headers['content-length']);
  if (Number.isFinite(declared) && declared > limitBytes) {
    req.resume();
    return Promise.resolve({ ok: false, reason: 'TOO_LARGE' });
  }
  return new Promise<BodyResult>((resolve, reject) => {
    const chunks: Buffer[] = [];
    let size = 0;
    let over = false;
    req.on('data', (chunk: Buffer) => {
      if (over) return;
      size += chunk.length;
      if (size > limitBytes) {
        over = true;
        resolve({ ok: false, reason: 'TOO_LARGE' });
        return;
      }
      chunks.push(chunk);
    });
    req.on('end', () => {
      if (!over) resolve({ ok: true, text: size === 0 ? null : Buffer.concat(chunks).toString('utf8') });
    });
    req.on('error', (e) => {
      if (!over) reject(e);
    });
  });
}
```

`v2/services/gateway/src/adapters/inbound/http/write-response.ts`:

```ts
import type { ServerResponse } from 'node:http';
import type { ApiResponse } from '../../../application/http-types';

export function writeApiResponse(res: ServerResponse, r: ApiResponse): void {
  res.statusCode = r.status;
  for (const [k, v] of Object.entries(r.headers)) res.setHeader(k, v);
  if (r.cookies.length > 0) res.setHeader('Set-Cookie', r.cookies);
  if (r.body.kind === 'json') {
    const text = JSON.stringify(r.body.value);
    res.setHeader('Content-Type', 'application/json; charset=utf-8');
    res.setHeader('Content-Length', String(Buffer.byteLength(text)));
    res.end(text);
    return;
  }
  res.setHeader('Content-Type', r.body.contentType);
  res.setHeader('Content-Length', String(r.body.bytes.byteLength));
  res.end(r.body.bytes);
}
```

`v2/services/gateway/src/adapters/inbound/http/static-files.ts`:

```ts
import { createReadStream } from 'node:fs';
import { stat } from 'node:fs/promises';
import type { IncomingMessage, ServerResponse } from 'node:http';
import { join } from 'node:path';
import { cacheControlFor, contentTypeOf, staticRelativePath } from '../../../domain/edge-policy';

async function fileSize(path: string): Promise<number | null> {
  try {
    const s = await stat(path);
    return s.isFile() ? s.size : null;
  } catch {
    return null;
  }
}

function notFound(res: ServerResponse): void {
  res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
  res.end('not found');
}

/** Console static files from GATEWAY_CONSOLE_DIR; client routes fall back to index.html; missing assets are 404. */
export async function serveConsoleFile(req: IncomingMessage, res: ServerResponse, consoleDir: string, path: string): Promise<void> {
  const rel = staticRelativePath(path);
  if (rel === null) return notFound(res);
  let chosen = rel;
  let size = await fileSize(join(consoleDir, rel));
  if (size === null) {
    if (rel.startsWith('assets/')) return notFound(res);
    chosen = 'index.html';
    size = await fileSize(join(consoleDir, chosen));
    if (size === null) return notFound(res);
  }
  res.writeHead(200, { 'Content-Type': contentTypeOf(chosen), 'Cache-Control': cacheControlFor(chosen), 'Content-Length': String(size) });
  if (req.method === 'HEAD') {
    res.end();
    return;
  }
  createReadStream(join(consoleDir, chosen)).pipe(res);
}
```

`v2/services/gateway/src/adapters/inbound/http/edge.middleware.ts`:

```ts
import type { IncomingMessage, ServerResponse } from 'node:http';
import type { IdGenerator } from '@jeeta/kernel';
import { ACCESS_ASSERTION_HEADER, REQUEST_ID_HEADER } from '@jeeta/contracts';
import { API_CACHE_CONTROL, SECURITY_HEADERS, isAccessExempt, isApiPath } from '../../../domain/edge-policy';
import { errorResponse, gwError } from '../../../application/http-types';
import type { AccessAssertionVerifier } from '../../../application/ports/access-assertion.port';
import { serveConsoleFile } from './static-files';
import { writeApiResponse } from './write-response';

export interface EdgeDeps {
  ids: IdGenerator;
  access: AccessAssertionVerifier;
  /** GATEWAY_CF_ACCESS_REQUIRED (false only outside production, D126, G5). */
  accessRequired: boolean;
  consoleDir: string;
}
export type EdgeRequest = IncomingMessage & { jeetaRequestId?: string };

/** Contracts §7.1 step 1 + the headers of every response + static files (G5). Installed with app.use() before the routes. */
export function createEdgeMiddleware(d: EdgeDeps): (req: EdgeRequest, res: ServerResponse, next: (e?: unknown) => void) => void {
  const assertionHeader = ACCESS_ASSERTION_HEADER.toLowerCase();
  async function handle(req: EdgeRequest, res: ServerResponse, next: (e?: unknown) => void): Promise<void> {
    const requestId = d.ids.next();
    req.jeetaRequestId = requestId;
    res.setHeader(REQUEST_ID_HEADER, requestId);
    for (const [k, v] of Object.entries(SECURITY_HEADERS)) res.setHeader(k, v);
    res.removeHeader('X-Powered-By');
    const path = new URL(req.url ?? '/', 'http://gateway').pathname;
    if (isAccessExempt(path)) return next();
    if (isApiPath(path)) res.setHeader('Cache-Control', API_CACHE_CONTROL);
    if (d.accessRequired) {
      const header = req.headers[assertionHeader];
      const verdict = await d.access.verify(typeof header === 'string' ? header : null);
      if (!verdict.ok) return writeApiResponse(res, errorResponse(verdict.error, requestId));
    }
    if (isApiPath(path)) return next();
    if (req.method === 'GET' || req.method === 'HEAD') return serveConsoleFile(req, res, d.consoleDir, path);
    writeApiResponse(res, errorResponse(gwError('GATEWAY_ROUTE_NOT_FOUND', 'no such route'), requestId));
  }
  return (req, res, next) => {
    handle(req, res, next).catch((e: unknown) => next(e));
  };
}
```

`v2/services/gateway/src/adapters/inbound/http/express-sse-connection.ts`:

```ts
import type { ServerResponse } from 'node:http';
import type { SseConnection } from '../../../application/ports/sse-connection.port';

/** The stream is written on the raw response so the hub controls buffering (contracts §7.4 "Last state wins"). */
export class ExpressSseConnection implements SseConnection {
  constructor(private readonly res: ServerResponse) {}
  write(chunk: string): boolean {
    return this.res.write(chunk);
  }
  bufferedBytes(): number {
    return this.res.writableLength;
  }
  onDrain(cb: () => void): void {
    this.res.on('drain', cb);
  }
  onClose(cb: () => void): void {
    this.res.on('close', cb);
  }
  end(): void {
    if (!this.res.writableEnded) this.res.end();
  }
}
```

`v2/services/gateway/src/adapters/inbound/http/http.tokens.ts`:

```ts
import type { IdGenerator } from '@jeeta/kernel';
import type { Authenticator } from '../../../application/authenticate';
import type { ApiRequest, ApiResponse } from '../../../application/http-types';
import type { RequestPipeline } from '../../../application/request-pipeline';
import type { StreamHub } from '../../../application/stream-hub';

export const GATEWAY_HTTP = Symbol('GATEWAY_HTTP');
export interface GatewayHttpDeps {
  pipeline: RequestPipeline;
  hub: StreamHub;
  authenticator: Authenticator;
  ids: IdGenerator;
  bodyLimitBytes: number;
  /** Metrics hook (jeeta_gateway_http_requests_total, G5). */
  onResponse?: (req: ApiRequest, res: ApiResponse) => void;
}
```

`v2/services/gateway/src/adapters/inbound/http/api.controller.ts`:

```ts
import { All, Controller, Inject, Req, Res } from '@nestjs/common';
import type { IncomingMessage, ServerResponse } from 'node:http';
import { cookieValue, refreshTokenFromCookieHeader } from '@jeeta/auth-client';
import { ACCESS_COOKIE } from '@jeeta/contracts';
import { errorResponse, gwError, type ApiRequest } from '../../../application/http-types';
import { GATEWAY_HTTP, type GatewayHttpDeps } from './http.tokens';
import { readBody } from './read-body';
import { writeApiResponse } from './write-response';

const headerOf = (req: IncomingMessage, name: string): string | undefined => {
  const v = req.headers[name];
  return typeof v === 'string' ? v : undefined;
};

/** One generic route handler driven by HTTP_ROUTES (contracts §6.7, D120). */
@Controller()
export class ApiController {
  constructor(@Inject(GATEWAY_HTTP) private readonly d: GatewayHttpDeps) {}

  @All(['api', 'api/*path'])
  async handle(@Req() req: IncomingMessage & { jeetaRequestId?: string }, @Res() res: ServerResponse): Promise<void> {
    const requestId = req.jeetaRequestId ?? this.d.ids.next();
    const body = await readBody(req, this.d.bodyLimitBytes);
    if (!body.ok) {
      writeApiResponse(res, errorResponse(gwError('GATEWAY_PAYLOAD_TOO_LARGE', 'the request body is too large'), requestId));
      return;
    }
    const url = new URL(req.url ?? '/', 'http://gateway');
    const cookie = headerOf(req, 'cookie');
    const apiReq: ApiRequest = {
      method: req.method ?? 'GET',
      path: url.pathname,
      query: url.searchParams.get('q'),
      headers: {
        origin: headerOf(req, 'origin'), secFetchSite: headerOf(req, 'sec-fetch-site'),
        xRequestedWith: headerOf(req, 'x-requested-with'), idempotencyKey: headerOf(req, 'idempotency-key'),
        userAgent: headerOf(req, 'user-agent'), contentType: headerOf(req, 'content-type'),
      },
      credentials: { accessToken: cookieValue(cookie, ACCESS_COOKIE), refreshToken: refreshTokenFromCookieHeader(cookie) },
      body: body.text,
      requestId,
    };
    const response = await this.d.pipeline.handle(apiReq);
    this.d.onResponse?.(apiReq, response);
    writeApiResponse(res, response);
  }
}
```

`v2/services/gateway/src/adapters/inbound/http/stream.controller.ts`:

```ts
import { Controller, Get, Inject, Req, Res } from '@nestjs/common';
import type { IncomingMessage, ServerResponse } from 'node:http';
import { cookieValue } from '@jeeta/auth-client';
import { ACCESS_COOKIE } from '@jeeta/contracts';
import { clearAuthCookies } from '../../../domain/cookies';
import { errorResponse, gwError } from '../../../application/http-types';
import { ExpressSseConnection } from './express-sse-connection';
import { GATEWAY_HTTP, type GatewayHttpDeps } from './http.tokens';
import { writeApiResponse } from './write-response';

/** GET /api/stream (contracts §7.4). Registered before ApiController so the catch-all never sees it. */
@Controller()
export class StreamController {
  constructor(@Inject(GATEWAY_HTTP) private readonly d: GatewayHttpDeps) {}

  @Get('api/stream')
  async stream(@Req() req: IncomingMessage & { jeetaRequestId?: string }, @Res() res: ServerResponse): Promise<void> {
    const requestId = req.jeetaRequestId ?? this.d.ids.next();
    if (!this.d.hub.canAccept()) {
      writeApiResponse(res, errorResponse(gwError('GATEWAY_STREAM_LIMIT', 'too many open streams'), requestId));
      return;
    }
    const cookie = typeof req.headers.cookie === 'string' ? req.headers.cookie : undefined;
    const auth = await this.d.authenticator.authenticate(cookieValue(cookie, ACCESS_COOKIE), { readOnlyRoute: true });
    if (!auth.ok) {
      writeApiResponse(res, errorResponse(auth.error.error, requestId, auth.error.clearCookies ? clearAuthCookies() : []));
      return;
    }
    const url = new URL(req.url ?? '/', 'http://gateway');
    const header = req.headers['last-event-id'];
    const lastEventId = typeof header === 'string' ? header : url.searchParams.get('lastEventId');
    req.socket.setNoDelay(true);
    req.socket.setTimeout(0);
    res.writeHead(200, {
      'Content-Type': 'text/event-stream; charset=utf-8', 'Cache-Control': 'no-store', 'X-Accel-Buffering': 'no', Connection: 'keep-alive',
    });
    const { claims, readOnly } = auth.value;
    await this.d.hub.connect(new ExpressSseConnection(res), {
      sessionId: claims.sid, expMs: claims.exp * 1000, stepUpAt: claims.stepUpAt, readOnly,
    }, lastEventId);
  }
}
```

`v2/services/gateway/src/adapters/inbound/http/http.module.ts`:

```ts
import { Module, type DynamicModule } from '@nestjs/common';
import { ApiController } from './api.controller';
import { GATEWAY_HTTP, type GatewayHttpDeps } from './http.tokens';
import { StreamController } from './stream.controller';

@Module({})
export class GatewayHttpModule {
  static forRoot(deps: GatewayHttpDeps): DynamicModule {
    // StreamController first: Nest registers routes in this order, so GET /api/stream never reaches the catch-all.
    return { module: GatewayHttpModule, controllers: [StreamController, ApiController], providers: [{ provide: GATEWAY_HTTP, useValue: deps }] };
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/gateway test -- src/adapters/inbound/http/http-edge.spec.ts && pnpm typecheck && pnpm lint && pnpm arch`
Expected: PASS — `Tests: 6 passed, 6 total`; typecheck, lint and `pnpm arch` exit 0 (`no dependency violations found`).

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/services/gateway/src/adapters/inbound
git commit -m "feat(v2-gateway): add the HTTP edge, the generic route handler and the SSE endpoint"
cd v2
```

### Task 14: Heartbeat checks, the composition root and the component test

The gateway's six heartbeat checks (contracts §6.7(f), G3), the composition root `configureGatewayApp` (contracts §9.3: used by `main.ts` and by tests), and the component test of spec §13.1 layer 4: the whole gateway — real NestJS, real HTTP, real `@jeeta/auth-client`, real Cloudflare Access verifier — against scripted `auth` and `monitor` responders on a shared `InMemoryBusNetwork`, with locally signed EdDSA tokens and a locally signed Access assertion.

**Files:**
- Create: `v2/services/gateway/src/composition/checks.ts`, `v2/services/gateway/src/composition/app.module.ts`, `v2/services/gateway/src/composition/wiring.ts`, `v2/services/gateway/src/composition/main.ts`
- Test: `v2/services/gateway/src/composition/checks.spec.ts`, `v2/services/gateway/test/component/gateway.component.spec.ts`

**Interfaces:**
- Consumes: from plan 01b — `v2/libs/platform/src/index.ts`: `HealthRegistry`, `ClockStepDetector`, `MetricsRegistry`, `GracefulShutdown`, `ProcessWatchdog`, `PlatformModule.forRoot`, `createLogger`, `runWithContext`, `readSecretFileBytes`, `type CheckSpec`, `type Evaluation`, `type SampleOutcome`, `type ShutdownStep`; `v2/libs/bus-nats/src/index.ts`: `createNatsBus(opts): NatsMessageBus`, `BusCommandClient`, `HeartbeatPublisher`; `v2/libs/bus/src/index.ts`: `MessageBus`, `InMemoryBus`, `InMemoryBusNetwork`. From plan 01a — `v2/libs/auth-client/src/index.ts`: `KvJwksSource`, `createTokenVerifier`; `v2/libs/contracts/src/index.ts`: `HTTP_ROUTES`, `HEARTBEAT_INTERVAL_MS`, `CLOCK_STEP_REPORT_MS`, `makeEvent`. Tasks 1–13.
- Produces: `defineGatewayChecks(registry: HealthRegistry, s: GatewayCheckSources): void`; `class GatewayAppModule { static forRoot(o: { platform: PlatformModuleOptions; http: GatewayHttpDeps }): DynamicModule }`; `interface GatewayOverrides { bus?: MessageBus; clock?: Clock; scheduler?: Scheduler; ids?: IdGenerator; sleeper?: Sleeper; logSink?: (line: string) => void; accessCertsUrl?: string; fetchFn?: typeof fetch }`, `interface GatewayApp { app: NestExpressApplication; hub: StreamHub; registry: HealthRegistry; start(): Promise<void>; stop(): Promise<void>; installProcessHooks(): void; url(): string }`, `configureGatewayApp(config: GatewayEnv, overrides?: GatewayOverrides): Promise<GatewayApp>`; the process entry `dist/composition/main.js`.

- [ ] **Step 1: Write the failing tests**

`v2/services/gateway/src/composition/checks.spec.ts`:

```ts
import { FakeClock } from '@jeeta/kernel';
import { ClockStepDetector, HealthRegistry } from '@jeeta/platform';
import { defineGatewayChecks, type GatewayCheckSources } from './checks';

function setup(over: Partial<{ connected: boolean; clients: number; frameAge: number | null; complete: boolean; lastSync: number | null; jwksKeys: number; accessKeys: number; required: boolean }> = {}) {
  const clock = new FakeClock('2026-10-02T12:00:00.000Z');
  const now = clock.wallNow().getTime();
  const v = { connected: true, clients: 0, frameAge: null, complete: true, lastSync: now - 1_000, jwksKeys: 2, accessKeys: 1, required: true, ...over };
  const clockStep = new ClockStepDetector({ clock, scheduler: clock });
  const registry = new HealthRegistry({ service: 'gateway', clock, scheduler: clock, clockStep });
  const sources: GatewayCheckSources = {
    clock, clockStep,
    bus: { connected: () => v.connected, reconnects: () => 3 },
    readOnlyMode: () => !v.connected,
    sse: { clientCount: () => v.clients, lastFrameAgeMs: () => v.frameAge },
    revocation: { sync: () => undefined, lastSyncMs: () => v.lastSync, size: () => 4, complete: () => v.complete },
    jwks: { keyCount: () => v.jwksKeys, loadedAt: () => '2026-10-02T11:59:00.000Z' },
    access: { keyCount: () => v.accessKeys, loadedAt: () => '2026-10-02T11:00:00.000Z', required: v.required },
  };
  defineGatewayChecks(registry, sources);
  const byName = () => Object.fromEntries(registry.evaluateAll().map((c) => [c.name, c]));
  return { registry, byName };
}

describe('gateway heartbeat checks (contracts §6.7(f), G3)', () => {
  it('reports exactly the six checks with the contract metric keys', () => {
    const c = setup().byName();
    expect(Object.keys(c).sort()).toEqual(['gateway.access', 'gateway.bus', 'gateway.clock-step', 'gateway.jwks', 'gateway.revocation', 'gateway.sse']);
    expect(c['gateway.bus']?.metrics).toEqual({ busConnected: true, busReconnects: 3, readOnlyMode: false });
    expect(c['gateway.sse']?.metrics).toEqual({ sseClients: 0, lastFrameAgeMs: null });
    expect(c['gateway.revocation']?.metrics).toEqual({ revokedSetAgeMs: 1_000, revokedSessions: 4, revokedSetComplete: true });
    expect(c['gateway.jwks']?.metrics).toEqual({ jwksKeys: 2, jwksLoadedAgeMs: 60_000 });
    expect(c['gateway.access']?.metrics).toEqual({ accessKeys: 1, accessKeysLoadedAgeMs: 3_600_000 });
    expect(Object.keys(c['gateway.clock-step']?.metrics ?? {}).sort()).toEqual(['lastStepAt', 'lastStepMs', 'steps1h']);
    expect(Object.values(c).every((x) => x.state === 'up')).toBe(true);
  });

  it('goes down on the contract conditions', () => {
    expect(setup({ connected: false }).byName()['gateway.bus']?.state).toBe('down');
    expect(setup({ clients: 1, frameAge: 5_001 }).byName()['gateway.sse']?.state).toBe('down');
    expect(setup({ clients: 0, frameAge: 9_999 }).byName()['gateway.sse']?.state).toBe('up');
    expect(setup({ complete: false }).byName()['gateway.revocation']?.state).toBe('down');
    expect(setup({ lastSync: Date.parse('2026-10-02T12:00:00.000Z') - 60_001 }).byName()['gateway.revocation']?.state).toBe('down');
    expect(setup({ jwksKeys: 0 }).byName()['gateway.jwks']?.state).toBe('down');
    expect(setup({ accessKeys: 0 }).byName()['gateway.access']?.state).toBe('down');
    expect(setup({ accessKeys: 0, required: false }).byName()['gateway.access']).toMatchObject({ state: 'up', detail: 'NOT_REQUIRED' });
  });

  it('readiness = gateway.jwks and gateway.access only (the bus is deliberately not a readiness condition)', () => {
    expect(setup({ connected: false }).registry.ready('0.0.0-dev').status).toBe('ready');
    expect(setup({ jwksKeys: 0 }).registry.ready('0.0.0-dev').status).toBe('not-ready');
    expect(setup({ accessKeys: 0 }).registry.ready('0.0.0-dev').status).toBe('not-ready');
  });
});
```

`v2/services/gateway/test/component/gateway.component.spec.ts`:

```ts
import 'reflect-metadata';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { RealScheduler, SystemClock, ok, type Result } from '@jeeta/kernel';
import { InMemoryBus, InMemoryBusNetwork } from '@jeeta/bus';
import { DEFAULT_TENANT_ID, makeEvent, type AppError, type Heartbeat, type RequestEnvelope, type SessionTokens } from '@jeeta/contracts';
import { SseParser, type SseMessage } from '../../src/adapters/outbound/monitor/sse-parser';
import { GatewayEnvSchema } from '../../src/composition/config';
import { configureGatewayApp, type GatewayApp } from '../../src/composition/wiring';
import { ACCESS_AUD, TEAM_DOMAIN, newAccessKey, signAssertion, type AccessTestKey } from '../support/access';
import { KID, OPERATOR, SESSION, claimsAt } from '../support/claims';
import { eventually, startHttpServer } from '../support/http';
import { jwksOf, newEd25519Key, signAccessToken, type Ed25519TestKey } from '../support/jwt';
import { sampleSnapshot } from '../support/snapshot';

const ORIGIN = 'https://console.example.com';
const iso = (ms: number) => new Date(ms).toISOString();
const nowSec = () => Math.floor(Date.now() / 1000);
const uuid = (n: number) => `01900000-0000-7000-8000-${n.toString(16).padStart(12, '0')}`;

describe('gateway component (spec §13.1 layer 4): real HTTP, scripted auth and monitor', () => {
  const clock = new SystemClock();
  const scheduler = new RealScheduler();
  const network = new InMemoryBusNetwork();
  const bus = (service: 'gateway' | 'auth' | 'monitor') => new InMemoryBus({ service, tenantId: DEFAULT_TENANT_ID, clock, scheduler, network });
  const authBus = bus('auth');
  const monitorBus = bus('monitor');
  const seen: Array<{ subject: string; envelope: RequestEnvelope<unknown> }> = [];
  let gw: GatewayApp;
  let base: string;
  let signingKey: Ed25519TestKey;
  let accessKey: AccessTestKey;
  let certs: { url: string; close(): Promise<void> };
  let live: NodeJS.Timeout;
  let stepUpAt = 0;
  let cookies = '';

  const grant = async (): Promise<SessionTokens> => {
    const claims = claimsAt(nowSec(), { kid: KID, stepUpAt });
    return {
      accessToken: await signAccessToken(signingKey, claims), accessTokenExpiresAt: iso(claims.exp * 1000),
      session: { sessionId: SESSION, method: 'TOTP', authTime: iso(claims.auth_time * 1000), stepUpAt: stepUpAt > 0 ? iso(stepUpAt * 1000) : null, expiresAt: iso(Date.now() + 86_400_000) },
      operator: { id: OPERATOR, email: 'operator@example.com', name: 'Operator', twoFactorEnabled: true, lastLoginAt: null },
      refreshToken: 'R'.repeat(43), refreshTokenExpiresAt: iso(Date.now() + 86_400_000),
    };
  };
  function record<T>(subject: string, reply: () => Promise<Result<T, AppError>> | Result<T, AppError>) {
    return async (envelope: RequestEnvelope<unknown>) => {
      seen.push({ subject, envelope });
      return reply();
    };
  }
  const assertion = () => signAssertion(accessKey, { nowSec: nowSec() });
  const call = async (method: string, path: string, o: { body?: unknown; key?: string; headers?: Record<string, string> } = {}) =>
    fetch(`${base}${path}`, {
      method,
      headers: {
        'cf-access-jwt-assertion': await assertion(), cookie: cookies,
        ...(method !== 'GET' ? { 'x-requested-with': 'jeeta-console', origin: ORIGIN, 'sec-fetch-site': 'same-origin', 'content-type': 'application/json' } : {}),
        ...(o.key !== undefined ? { 'idempotency-key': o.key } : {}),
        ...o.headers,
      },
      ...(o.body !== undefined ? { body: JSON.stringify(o.body) } : {}),
    });
  const takeCookies = (res: Response) => {
    const jar = new Map(cookies.split('; ').filter(Boolean).map((c) => [c.split('=')[0] ?? '', c] as const));
    for (const sc of res.headers.getSetCookie()) {
      const pair = sc.split(';')[0] ?? '';
      const name = pair.split('=')[0] ?? '';
      if (sc.includes('Max-Age=0')) jar.delete(name);
      else jar.set(name, pair);
    }
    cookies = [...jar.values()].join('; ');
  };

  beforeAll(async () => {
    signingKey = await newEd25519Key(KID);
    accessKey = await newAccessKey('cf-1');
    certs = await startHttpServer((_req, res) => {
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ keys: [accessKey.jwk] }));
    });
    await authBus.kvPut('v2-auth-jwks', 'jwks', JSON.stringify(jwksOf(signingKey)));
    await authBus.handle('v2.auth.q.revoked-sessions', record('revoked-sessions', () => ok({ sessions: [], truncated: false, asOf: iso(Date.now()) })));
    await authBus.handle('v2.auth.cmd.login', record('login', () => ok({ next: 'TOTP' as const, challengeToken: 'c'.repeat(43), challengeExpiresAt: iso(Date.now() + 300_000) })));
    await authBus.handle('v2.auth.cmd.complete-2fa', record('complete-2fa', async () => ok(await grant())));
    await authBus.handle('v2.auth.cmd.step-up', record('step-up', async () => {
      stepUpAt = nowSec();
      const { refreshToken: _r, refreshTokenExpiresAt: _e, ...g } = await grant();
      return ok(g);
    }));
    await authBus.handle('v2.auth.q.me', record('me', async () => {
      const g = await grant();
      return ok({ operator: g.operator, session: g.session, riskAcceptances: [], metaRiskAccepted: false });
    }));
    await authBus.handle('v2.auth.cmd.record-risk-acceptance', record('risk', () => ok({
      id: uuid(77), item: 'META_TERMS_PHONE_CHANNELS' as const, operatorId: OPERATOR, statementVersion: '2026-10-02', acceptedAt: iso(Date.now()),
    })));
    await monitorBus.handle('v2.monitor.q.snapshot', record('snapshot', () => ok(sampleSnapshot({ at: iso(Date.now()) }))));
    let seq = 0;
    live = setInterval(() => { seq += 1; monitorBus.publishLive(sampleSnapshot({ seq, at: iso(Date.now()) })); }, 200);
    const consoleDir = mkdtempSync(join(tmpdir(), 'console-'));
    writeFileSync(join(consoleDir, 'index.html'), '<!doctype html><title>Jeeta</title>');
    const config = GatewayEnvSchema.parse({
      NODE_ENV: 'test', LOG_LEVEL: 'error', NATS_URL: 'nats://127.0.0.1:4222', NATS_NKEY_SEED_FILE: '/run/secrets/unused-with-a-bus-override',
      HTTP_HOST: '127.0.0.1', HTTP_PORT: '0', GATEWAY_PUBLIC_ORIGIN: ORIGIN, GATEWAY_CONSOLE_DIR: consoleDir,
      GATEWAY_JWKS_CACHE_FILE: join(consoleDir, 'jwks.json'), GATEWAY_CF_ACCESS_TEAM_DOMAIN: TEAM_DOMAIN, GATEWAY_CF_ACCESS_AUD: ACCESS_AUD,
    });
    gw = await configureGatewayApp(config, { bus: bus('gateway'), clock, scheduler, accessCertsUrl: `${certs.url}/cdn-cgi/access/certs`, logSink: () => undefined });
    await gw.start();
    base = gw.url();
  });
  afterAll(async () => {
    clearInterval(live);
    await gw.stop();
    await certs.close();
  });

  it('health is exempt from Access; readiness follows the JWKS and the Access certificates', async () => {
    expect((await fetch(`${base}/health/live`)).status).toBe(200);
    await eventually(() => gw.registry.stateOf('gateway.jwks') === 'up' && gw.registry.stateOf('gateway.access') === 'up', 5_000);
    const ready = await fetch(`${base}/health/ready`);
    expect(ready.status).toBe(200);
    expect((await fetch(`${base}/api/auth/me`)).status).toBe(403);   // no assertion
  });

  it('login → 2fa sets both cookies; no token is in any body', async () => {
    const login = await call('POST', '/api/auth/login', { body: { email: 'operator@example.com', password: 'a password' } });
    expect(login.status).toBe(200);
    const twofa = await call('POST', '/api/auth/2fa', { body: { method: 'TOTP', challengeToken: 'c'.repeat(43), code: '123456' } });
    expect(twofa.status).toBe(200);
    expect(twofa.headers.getSetCookie().map((c) => c.split('=')[0])).toEqual(['__Host-jeeta_at', '__Secure-jeeta_rt']);
    const text = await twofa.text();
    expect(text).not.toContain('R'.repeat(43));
    expect(text).not.toMatch(/eyJ[A-Za-z0-9_-]+\./);
    takeCookies(twofa);
    const sent = seen.find((s) => s.subject === 'complete-2fa')?.envelope;
    expect(sent?.actor).toEqual({ kind: 'system', id: 'gateway:anonymous' });
  });

  it('an access route reaches auth as the operator with sessionId injected, and without the token', async () => {
    const res = await call('GET', '/api/auth/me');
    expect(res.status).toBe(200);
    const sent = seen.filter((s) => s.subject === 'me').at(-1)?.envelope;
    expect(sent?.actor).toEqual({ kind: 'operator', id: OPERATOR, stepUpAt: 0 });
    expect(sent?.data).toEqual({ sessionId: SESSION });
    const accessToken = /__Host-jeeta_at=([^;]+)/.exec(cookies)?.[1] ?? '';
    expect(accessToken.length).toBeGreaterThan(20);
    expect(JSON.stringify(seen)).not.toContain(accessToken);
  });

  it('a step-up-flagged command is refused, then accepted after step-up when resent with the same key', async () => {
    const key = uuid(5001);
    const body = { item: 'META_TERMS_PHONE_CHANNELS', statementVersion: '2026-10-02', statementSha256: 'a'.repeat(64) };
    const first = await call('POST', '/api/auth/risk-acceptance', { body, key });
    expect(first.status).toBe(403);
    expect(((await first.json()) as { error: { code: string } }).error.code).toBe('STEP_UP_REQUIRED');
    expect(seen.some((s) => s.subject === 'risk')).toBe(false);
    const step = await call('POST', '/api/auth/step-up', { body: { code: '654321' } });
    expect(step.status).toBe(200);
    takeCookies(step);
    const again = await call('POST', '/api/auth/risk-acceptance', { body, key });
    expect(again.status).toBe(200);
    const sent = seen.find((s) => s.subject === 'risk')?.envelope;
    expect(sent?.idempotencyKey).toBe(key);
    expect(sent?.actor).toEqual({ kind: 'operator', id: OPERATOR, stepUpAt });
  });

  it('the stream: a snapshot, then live health frames; Last-Event-ID resumes without a snapshot', async () => {
    const open = async (lastEventId?: string) => {
      const ac = new AbortController();
      const res = await fetch(`${base}/api/stream`, {
        signal: ac.signal,
        headers: { 'cf-access-jwt-assertion': await assertion(), cookie: cookies, ...(lastEventId ? { 'last-event-id': lastEventId } : {}) },
      });
      const messages: SseMessage[] = [];
      const parser = new SseParser();
      const decoder = new TextDecoder();
      const reader = res.body!.getReader();
      void (async () => {
        for (;;) {
          const r = await reader.read().catch(() => ({ done: true as const, value: undefined }));
          if (r.done) return;
          messages.push(...parser.push(decoder.decode(r.value, { stream: true })));
        }
      })();
      return { res, messages, close: () => ac.abort() };
    };
    const s1 = await open();
    expect(s1.res.status).toBe(200);
    await eventually(() => s1.messages.filter((m) => m.event === 'health').length >= 2, 5_000);
    expect(s1.messages[0]?.event).toBe('snapshot');
    const lastId = s1.messages.at(-1)?.id ?? '';
    s1.close();
    const s2 = await open(lastId);
    await eventually(() => s2.messages.length >= 1, 5_000);
    expect(s2.messages[0]?.event).toBe('health');
    s2.close();
  });

  it('a revocation closes the open stream at once and the next request is 401 with both cookies cleared', async () => {
    const ac = new AbortController();
    const res = await fetch(`${base}/api/stream`, { signal: ac.signal, headers: { 'cf-access-jwt-assertion': await assertion(), cookie: cookies } });
    const parser = new SseParser();
    const decoder = new TextDecoder();
    const reader = res.body!.getReader();
    const messages: SseMessage[] = [];
    const done = (async () => {
      for (;;) {
        const r = await reader.read();
        if (r.done) return;
        messages.push(...parser.push(decoder.decode(r.value, { stream: true })));
      }
    })();
    await eventually(() => messages.some((m) => m.event === 'snapshot'), 5_000);
    await authBus.publishEvent(makeEvent('auth.session-revoked', { sessionId: SESSION, operatorId: OPERATOR, reason: 'LOGOUT', revokedAt: iso(Date.now()) }, {
      id: uuid(6001), occurredAt: iso(Date.now()), tenantId: DEFAULT_TENANT_ID, correlationId: uuid(6002), causationId: null,
      actor: { kind: 'system', id: 'auth:session' },
    }));
    await done;
    expect(JSON.parse(messages.at(-1)?.data ?? '{}')).toMatchObject({ reason: 'SESSION_REVOKED' });
    const me = await call('GET', '/api/auth/me');
    expect(me.status).toBe(401);
    expect(me.headers.getSetCookie().every((c) => c.includes('Max-Age=0'))).toBe(true);
  });

  it('publishes a 1 Hz heartbeat with the six gateway checks', async () => {
    const beats: Heartbeat[] = [];
    const sub = await monitorBus.subscribeHeartbeats((hb) => { if (hb.service === 'gateway') beats.push(hb); });
    await eventually(() => beats.length >= 2, 5_000);
    await sub.stop();
    expect(beats[1]!.seq).toBeGreaterThan(beats[0]!.seq);
    expect(beats[1]!.checks.map((c) => c.name).sort()).toEqual(['gateway.access', 'gateway.bus', 'gateway.clock-step', 'gateway.jwks', 'gateway.revocation', 'gateway.sse']);
  });

  it('counts API requests by route template, never by id (G5 e: a bounded label set in a 24/7 process)', async () => {
    await call('POST', `/api/monitor/incidents/${uuid(7001)}/ack`, { key: uuid(7002), body: { note: null } });
    const metrics = await (await fetch(`${base}/metrics`)).text();
    expect(metrics).toMatch(/jeeta_gateway_http_requests_total\{[^}]*route="\/api\/monitor\/incidents\/:incidentId\/ack"[^}]*\}/);
    expect(metrics).toMatch(/jeeta_gateway_http_requests_total\{[^}]*route="\/api\/auth\/me"[^}]*\}/);
    expect(metrics).not.toContain(uuid(7001));
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/gateway test -- src/composition/checks.spec.ts test/component/gateway.component.spec.ts`
Expected: FAIL — `Cannot find module './checks' from 'src/composition/checks.spec.ts'` and `Cannot find module '../../src/composition/wiring' from 'test/component/gateway.component.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/gateway/src/composition/checks.ts`:

```ts
import type { Clock } from '@jeeta/kernel';
import { CLOCK_STEP_REPORT_MS, type CheckId } from '@jeeta/contracts';
import type { ClockStepDetector, Evaluation, HealthRegistry, SampleOutcome } from '@jeeta/platform';

export interface GatewayCheckSources {
  clock: Clock;
  bus: { connected(): boolean; reconnects(): number };
  /** True while auth is unreachable: the read-only window of contracts §7.5 applies. */
  readOnlyMode(): boolean;
  sse: { clientCount(): number; lastFrameAgeMs(): number | null };
  revocation: { sync(nowMs: number): void; lastSyncMs(): number | null; size(): number; complete(nowMs: number): boolean };
  jwks: { keyCount(): number; loadedAt(): string | null };
  access: { keyCount(): number; loadedAt(): string | null; required: boolean };
  clockStep: ClockStepDetector;
}

const ageOf = (iso: string | null, nowMs: number): number | null => (iso === null ? null : Math.max(0, nowMs - Date.parse(iso)));

/** Contracts §6.7(f). Every source is memory: the heartbeat does no IO at tick time (spec §9.2). G3: the gateway defines
 *  gateway.bus and gateway.clock-step itself, with the semantics of registerStandardChecks (§6.0(f)). */
export function defineGatewayChecks(registry: HealthRegistry, s: GatewayCheckSources): void {
  const memory = <V>(name: CheckId, readiness: boolean, read: () => V, evaluate: (v: V, nowMs: number) => Evaluation): void => {
    registry.define<V>({
      name, tier: 'K1', readiness, cadenceMs: 1_000,
      source: { kind: 'memory', read },
      evaluate: (o: SampleOutcome<V>) =>
        o.ok ? evaluate(o.value, s.clock.wallNow().getTime()) : { state: 'unknown', detail: o.error, metrics: {}, ref: null },
    });
  };

  memory('gateway.bus', false, () => ({ connected: s.bus.connected(), reconnects: s.bus.reconnects(), readOnly: s.readOnlyMode() }), (v) => ({
    state: v.connected ? 'up' : 'down', detail: v.connected ? null : 'BUS_DISCONNECTED',
    metrics: { busConnected: v.connected, busReconnects: v.reconnects, readOnlyMode: v.readOnly }, ref: null,
  }));

  memory('gateway.sse', false, () => ({ clients: s.sse.clientCount(), ageMs: s.sse.lastFrameAgeMs() }), (v) => {
    const silent = v.clients > 0 && (v.ageMs === null || v.ageMs > 5_000);
    return { state: silent ? 'down' : 'up', detail: silent ? 'NO_FRAME_FOR_5S' : null, metrics: { sseClients: v.clients, lastFrameAgeMs: v.ageMs }, ref: null };
  });

  memory('gateway.revocation', false, () => {
    const now = s.clock.wallNow().getTime();
    s.revocation.sync(now);
    const last = s.revocation.lastSyncMs();
    return { complete: s.revocation.complete(now), ageMs: last === null ? null : Math.max(0, now - last), size: s.revocation.size() };
  }, (v) => {
    const down = !v.complete || v.ageMs === null || v.ageMs > 60_000;
    return {
      state: down ? 'down' : 'up', detail: !v.complete ? 'START_QUERY_PENDING' : down ? 'REVOCATIONS_STALE' : null,
      metrics: { revokedSetAgeMs: v.ageMs, revokedSessions: v.size, revokedSetComplete: v.complete }, ref: null,
    };
  });

  memory('gateway.jwks', true, () => ({ keys: s.jwks.keyCount(), loadedAt: s.jwks.loadedAt() }), (v, now) => ({
    state: v.keys > 0 ? 'up' : 'down', detail: v.keys > 0 ? null : 'NO_KEYS',
    metrics: { jwksKeys: v.keys, jwksLoadedAgeMs: ageOf(v.loadedAt, now) }, ref: null,
  }));

  memory('gateway.access', true, () => ({ keys: s.access.keyCount(), loadedAt: s.access.loadedAt() }), (v, now) => {
    const metrics = { accessKeys: v.keys, accessKeysLoadedAgeMs: ageOf(v.loadedAt, now) };
    if (!s.access.required) return { state: 'up', detail: 'NOT_REQUIRED', metrics, ref: null };
    return { state: v.keys > 0 ? 'up' : 'down', detail: v.keys > 0 ? null : 'NO_CERTIFICATES', metrics, ref: null };
  });

  memory('gateway.clock-step', false, () => ({
    lastStepAt: s.clockStep.lastStepAt(), lastStepMs: s.clockStep.lastStepMs(), steps1h: s.clockStep.stepsInLastHour(),
  }), (v, now) => {
    const recent = v.lastStepAt !== null && now - Date.parse(v.lastStepAt) < CLOCK_STEP_REPORT_MS;
    return {
      state: recent ? 'down' : 'up', detail: recent ? 'CLOCK_STEP' : null,
      metrics: { lastStepMs: v.lastStepMs, lastStepAt: v.lastStepAt, steps1h: v.steps1h }, ref: null,
    };
  });
}
```

`v2/services/gateway/src/composition/app.module.ts`:

```ts
import { Module, type DynamicModule } from '@nestjs/common';
import { PlatformModule } from '@jeeta/platform';
import { GatewayHttpModule } from '../adapters/inbound/http/http.module';
import type { GatewayHttpDeps } from '../adapters/inbound/http/http.tokens';

export type PlatformModuleOptions = Parameters<typeof PlatformModule.forRoot>[0];

/** Platform first: /health/*, /metrics are registered before the gateway's controllers. */
@Module({})
export class GatewayAppModule {
  static forRoot(o: { platform: PlatformModuleOptions; http: GatewayHttpDeps }): DynamicModule {
    return { module: GatewayAppModule, imports: [PlatformModule.forRoot(o.platform), GatewayHttpModule.forRoot(o.http)] };
  }
}
```

`v2/services/gateway/src/composition/wiring.ts`:

```ts
import 'reflect-metadata';
import type { AddressInfo } from 'node:net';
import { hostname } from 'node:os';
import { NestFactory } from '@nestjs/core';
import type { NestExpressApplication } from '@nestjs/platform-express';
import {
  RealScheduler, RealSleeper, SystemClock, UuidV7Generator, type Clock, type IdGenerator, type Scheduler, type Sleeper,
} from '@jeeta/kernel';
import { HEARTBEAT_INTERVAL_MS, HTTP_ROUTES } from '@jeeta/contracts';
import type { MessageBus } from '@jeeta/bus';
import { BusCommandClient, HeartbeatPublisher, createNatsBus, type NatsMessageBus } from '@jeeta/bus-nats';
import { KvJwksSource, createTokenVerifier } from '@jeeta/auth-client';
import {
  ClockStepDetector, GracefulShutdown, HealthRegistry, MetricsRegistry, ProcessWatchdog, createLogger, readSecretFileBytes,
  runWithContext, type ShutdownStep,
} from '@jeeta/platform';
import { createRevocationSet } from '../domain/revocation-set';
import { matchRoute } from '../domain/route-match';
import { bootIdOf, createSseRing } from '../domain/sse-ring';
import { AuthReachability } from '../application/auth-reachability';
import { Authenticator } from '../application/authenticate';
import { FrameBuilder } from '../application/frame-builder';
import { RequestPipeline } from '../application/request-pipeline';
import { RevocationTracker } from '../application/revocation-tracker';
import { StreamHub } from '../application/stream-hub';
import { CloudflareAccessVerifier } from '../adapters/outbound/access/cloudflare-access.adapter';
import { AuthClientTokenVerifier } from '../adapters/outbound/auth/token-verifier.adapter';
import { BusEventFeed, BusLiveFeed, BusStatusAdapter } from '../adapters/outbound/bus/bus-feeds.adapter';
import { FetchMonitorHttp } from '../adapters/outbound/monitor/monitor-http.adapter';
import { createEdgeMiddleware } from '../adapters/inbound/http/edge.middleware';
import { GatewayAppModule } from './app.module';
import { defineGatewayChecks } from './checks';
import type { GatewayEnv } from './config';

export interface GatewayOverrides {
  bus?: MessageBus;                   // tests: an InMemoryBus; default createNatsBus
  clock?: Clock;
  scheduler?: Scheduler;
  ids?: IdGenerator;
  sleeper?: Sleeper;
  logSink?: (line: string) => void;
  accessCertsUrl?: string;            // tests: a local certificate server
  fetchFn?: typeof fetch;
}
export interface GatewayApp {
  app: NestExpressApplication;
  hub: StreamHub;
  registry: HealthRegistry;
  start(): Promise<void>;
  stop(): Promise<void>;
  /** main.ts only: SIGTERM/SIGINT handling and the process watchdog (spec §6.4). */
  installProcessHooks(): void;
  url(): string;
}

/** The composition root (spec §6.1): the only place that binds ports to adapters. */
export async function configureGatewayApp(config: GatewayEnv, overrides: GatewayOverrides = {}): Promise<GatewayApp> {
  const logger = createLogger({ service: 'gateway', version: config.APP_VERSION, level: config.LOG_LEVEL, ...(overrides.logSink ? { sink: overrides.logSink } : {}) });
  const clock = overrides.clock ?? new SystemClock();
  const scheduler = overrides.scheduler ?? new RealScheduler();
  const ids = overrides.ids ?? new UuidV7Generator(clock);
  const sleeper = overrides.sleeper ?? new RealSleeper(scheduler);
  const instance = config.SERVICE_INSTANCE ?? `${hostname()}:${process.pid}`;
  const startedAt = clock.wallNow();
  const shutdown = new GracefulShutdown({ service: 'gateway', logger });
  const clockStep = new ClockStepDetector({ clock, scheduler });
  const registry = new HealthRegistry({ service: 'gateway', clock, scheduler, clockStep });

  const natsBus: NatsMessageBus | null = overrides.bus ? null : createNatsBus({
    service: 'gateway', instance, servers: config.NATS_URL, nkeySeed: readSecretFileBytes(config.NATS_NKEY_SEED_FILE),
    tenantId: config.TENANT_ID, clock, ids, scheduler, logger,
    runInContext: (ctx, fn) => runWithContext({ correlationId: ctx.correlationId, causationId: ctx.causationId, tenantId: ctx.tenantId, actor: ctx.actor }, fn),
  });
  const bus: MessageBus = overrides.bus ?? (natsBus as NatsMessageBus);
  const commands = new BusCommandClient(bus, { tenantId: config.TENANT_ID, ids, clock, sleeper });
  const busStatus = new BusStatusAdapter(bus);
  const onError = (message: string) => (e: unknown) => logger.warn(message, { err: e instanceof Error ? e.message : String(e) });

  const jwks = new KvJwksSource(bus, { clock, cacheFile: config.GATEWAY_JWKS_CACHE_FILE, onError: onError('jwks source') });
  const verifier = new AuthClientTokenVerifier(
    createTokenVerifier({ jwks, issuer: config.AUTH_JWT_ISSUER, audience: config.AUTH_JWT_AUDIENCE, clock }), jwks);
  const access = new CloudflareAccessVerifier({
    teamDomain: config.GATEWAY_CF_ACCESS_TEAM_DOMAIN, audience: config.GATEWAY_CF_ACCESS_AUD, clock, scheduler,
    ...(overrides.accessCertsUrl ? { certsUrl: overrides.accessCertsUrl } : {}), ...(overrides.fetchFn ? { fetchFn: overrides.fetchFn } : {}),
    onError: onError('cloudflare access certificates'),
  });
  const monitorHttp = new FetchMonitorHttp({ baseUrl: config.GATEWAY_MONITOR_HTTP_URL, ...(overrides.fetchFn ? { fetchFn: overrides.fetchFn } : {}) });

  const revocations = createRevocationSet({ startedAtMs: startedAt.getTime(), readOnlyMaxMs: config.GATEWAY_READONLY_MAX_MS });
  const reachability = new AuthReachability(busStatus);
  const authenticator = new Authenticator({
    verifier, revocations, reachability, clock, tenantId: config.TENANT_ID, readOnlyMaxMs: config.GATEWAY_READONLY_MAX_MS,
  });
  const bootId = bootIdOf(startedAt.getTime());
  const hub = new StreamHub({
    ring: createSseRing(bootId), boot: { bootId: () => bootId }, commands, live: new BusLiveFeed(bus), monitorHttp, busStatus,
    reachability, clock, scheduler, ids, onError: (m, e) => onError(m)(e),
    config: {
      maxClients: config.GATEWAY_SSE_MAX_CLIENTS, maxBufferedBytes: config.GATEWAY_SSE_MAX_BUFFERED_BYTES,
      keepaliveMs: config.GATEWAY_SSE_KEEPALIVE_MS, readOnlyMaxMs: config.GATEWAY_READONLY_MAX_MS,
    },
  });
  const events = new BusEventFeed(bus);
  const tracker = new RevocationTracker({ commands, events, revocations, reachability, streams: hub, ids, clock, scheduler });
  const frames = new FrameBuilder({ events, commands, hub, clock, scheduler, ids, bootAtMs: startedAt.getTime(), onError: (m, e) => onError(m)(e) });
  const pipeline = new RequestPipeline({
    routes: HTTP_ROUTES, commands, authenticator, reachability, busStatus, monitorHttp, ids, clock,
    config: { publicOrigin: config.GATEWAY_PUBLIC_ORIGIN, readOnlyMaxMs: config.GATEWAY_READONLY_MAX_MS },
  });

  const metrics = new MetricsRegistry('gateway');
  const requests = metrics.counter('jeeta_gateway_http_requests_total', 'HTTP API requests by route and status', ['method', 'route', 'status']);
  const sseClients = metrics.gauge('jeeta_gateway_sse_clients', 'Open SSE streams');
  defineGatewayChecks(registry, {
    clock, clockStep, bus: busStatus, readOnlyMode: () => !reachability.reachable(),
    sse: { clientCount: () => { const n = hub.clientCount(); sseClients.set({}, n); return n; }, lastFrameAgeMs: () => hub.lastFrameAgeMs() },
    revocation: {
      sync: (now) => tracker.sync(now), lastSyncMs: () => revocations.lastSyncMs(), size: () => revocations.size(),
      complete: (now) => revocations.complete(now),
    },
    jwks: verifier,
    access: { keyCount: () => access.keyCount(), loadedAt: () => access.loadedAt(), required: config.GATEWAY_CF_ACCESS_REQUIRED },
  });

  const watchdog = new ProcessWatchdog({ logger, clock, scheduler, shutdown });
  const heartbeat = new HeartbeatPublisher({
    bus, checks: () => registry.evaluateAll(), service: 'gateway', instance, version: config.APP_VERSION, startedAt, clock, scheduler,
  });
  const app = await NestFactory.create<NestExpressApplication>(GatewayAppModule.forRoot({
    platform: { service: 'gateway', version: config.APP_VERSION, startedAt, registry, metrics, watchdog },
    http: {
      pipeline, hub, authenticator, ids, bodyLimitBytes: config.GATEWAY_BODY_LIMIT_BYTES,
      // The route label is the HTTP_ROUTES template, never the raw path: ids in a label would grow the series without bound.
      onResponse: (req, res) => requests.inc({
        method: req.method, route: matchRoute(HTTP_ROUTES, req.method, req.path)?.route.path ?? 'unmatched', status: String(res.status),
      }),
    },
  }), { bufferLogs: true, bodyParser: false, logger: false });
  app.disable('x-powered-by');
  app.use(createEdgeMiddleware({ ids, access, accessRequired: config.GATEWAY_CF_ACCESS_REQUIRED, consoleDir: config.GATEWAY_CONSOLE_DIR }));

  const steps: ShutdownStep[] = [
    { name: 'streams', phase: 'stop-intake', run: () => { hub.closeAll('SHUTDOWN'); return Promise.resolve(); } },
    { name: 'consumers', phase: 'drain', run: async () => { await frames.stop(); await tracker.stop(); await hub.stop(); } },
    { name: 'http', phase: 'close', run: () => app.close() },
    { name: 'bus', phase: 'close', run: async () => { heartbeat.stop(); access.stop(); await jwks.stop(); clockStep.stop(); await registry.stop(); await bus.close(); } },
  ];
  for (const s of steps) shutdown.register(s);

  return {
    app, hub, registry,
    async start() {
      natsBus?.start();
      clockStep.start();
      registry.start();
      await jwks.start();
      await access.start();
      await hub.start();
      await tracker.start();
      await frames.start();
      heartbeat.start();
      watchdog.registerDependency({
        name: 'nats', connected: () => busStatus.connected(),
        probeFresh: (t) => (natsBus ? natsBus.probeFreshConnection(t) : Promise.resolve(false)),
      });
      watchdog.registerLoop({ name: 'heartbeat', cadenceMs: HEARTBEAT_INTERVAL_MS, lastProgressMs: () => heartbeat.lastProgressMs(), hasPendingWork: () => true, rebuild: () => heartbeat.restart() });
      watchdog.registerLoop({ name: 'stream-hub', cadenceMs: 1_000, lastProgressMs: () => hub.lastTickProgressMs(), hasPendingWork: () => true, rebuild: () => hub.restartTicker() });
      await app.listen(config.HTTP_PORT, config.HTTP_HOST);
      logger.info('gateway listening', { host: config.HTTP_HOST, port: config.HTTP_PORT, bootId });
    },
    async stop() {
      for (const phase of ['stop-intake', 'drain', 'close'] as const) {
        for (const s of steps.filter((x) => x.phase === phase)) await s.run();
      }
    },
    installProcessHooks() {
      shutdown.install();
      watchdog.start();
    },
    url() {
      const { port } = app.getHttpServer().address() as AddressInfo;
      return `http://${config.HTTP_HOST}:${port}`;
    },
  };
}
```

`v2/services/gateway/src/composition/main.ts`:

```ts
import 'reflect-metadata';
import { loadGatewayConfig } from './config';
import { configureGatewayApp } from './wiring';

async function main(): Promise<void> {
  const config = loadGatewayConfig();
  const gateway = await configureGatewayApp(config);
  gateway.installProcessHooks();
  await gateway.start();
}

main().catch((e: unknown) => {
  process.stderr.write(`gateway failed to start: ${e instanceof Error ? (e.stack ?? e.message) : String(e)}\n`);
  process.exit(1);
});
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/gateway test && pnpm typecheck && pnpm lint && pnpm arch`
Expected: PASS — every gateway unit and component suite green (`Test Suites: 24 passed, 24 total`; the component spec reports 8 tests); typecheck, lint and arch exit 0.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/services/gateway/src/composition v2/services/gateway/test/component
git commit -m "feat(v2-gateway): wire the gateway with heartbeat checks and prove it in a component test"
cd v2
```

### Task 15: The gateway's NATS user against a real server (contract lane)

The gateway's least-privilege user, generated from the publisher table by plan 01b (contracts §5.7 row `gateway`), must be enough for everything this plan built and nothing more: run its three pre-provisioned durables, receive `v2.monitor.live`, direct-get `v2-auth-jwks`, publish auth subjects whose callers include `gateway` — and it must not write `v2-control`.

**Files:**
- Test: `v2/services/gateway/test/nats-feeds.contract.spec.ts`

**Interfaces:**
- Consumes: `requireDocker()`, `startNats(opts?): Promise<NatsContainer>`, `removeTestContainers()` from plans 01a/01b — `v2/libs/test-kit/src/index.ts` (contracts §3.8: `NatsContainer.seeds` holds one nkey seed per principal, topology provisioned); `createNatsBus(opts): NatsMessageBus`, `BusCommandClient` from plan 01b — `v2/libs/bus-nats/src/index.ts`; `KvJwksSource` from plan 01a; `makeEvent` from plan 01a; `BusEventFeed`, `BusLiveFeed` (Task 12).
- Produces: the proof (no new API).

- [ ] **Step 1: Write the test**

`v2/services/gateway/test/nats-feeds.contract.spec.ts`:

```ts
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { RealScheduler, RealSleeper, SystemClock, UuidV7Generator } from '@jeeta/kernel';
import { DEFAULT_TENANT_ID, makeEvent, type EventEnvelope, type EventType, type MonitorSnapshot, type ServiceName } from '@jeeta/contracts';
import { BusCommandClient, createNatsBus, type NatsMessageBus } from '@jeeta/bus-nats';
import { KvJwksSource } from '@jeeta/auth-client';
import { removeTestContainers, requireDocker, startNats, type NatsContainer } from '@jeeta/test-kit';
import { BusEventFeed, BusLiveFeed } from '../src/adapters/outbound/bus/bus-feeds.adapter';
import { KID, OPERATOR, SESSION } from './support/claims';
import { eventually } from './support/http';
import { jwksOf, newEd25519Key } from './support/jwt';
import { sampleSnapshot } from './support/snapshot';

const clock = new SystemClock();
const scheduler = new RealScheduler();
const ids = new UuidV7Generator(clock);
const quiet = { debug: () => undefined, info: () => undefined, warn: () => undefined, error: () => undefined };

describe('gateway NATS user (contracts §5.7, generated from the publisher table)', () => {
  let nats: NatsContainer;
  const buses: NatsMessageBus[] = [];
  const busFor = async (service: ServiceName): Promise<NatsMessageBus> => {
    const bus = createNatsBus({
      service, instance: `${service}:contract`, servers: nats.url, nkeySeed: nats.seeds[service], tenantId: DEFAULT_TENANT_ID,
      clock, ids, scheduler, logger: quiet,
    });
    bus.start();
    await bus.firstConnect();
    buses.push(bus);
    return bus;
  };

  beforeAll(async () => {
    await requireDocker();
    nats = await startNats();
  });
  afterAll(async () => {
    for (const b of buses) await b.close();
    await nats.stop();
    await removeTestContainers();
  });

  it('runs the durable gateway--auth: a session-revoked published by auth arrives', async () => {
    const gateway = await busFor('gateway');
    const auth = await busFor('auth');
    const got: Array<EventEnvelope<EventType>> = [];
    const feed = await new BusEventFeed(gateway).start('gateway--auth', (e) => { got.push(e); return Promise.resolve(); });
    const at = clock.wallNowIso();
    await auth.publishEvent(makeEvent('auth.session-revoked', { sessionId: SESSION, operatorId: OPERATOR, reason: 'LOGOUT', revokedAt: at }, {
      id: ids.next(), occurredAt: at, tenantId: DEFAULT_TENANT_ID, correlationId: ids.next(), causationId: null, actor: { kind: 'system', id: 'auth:session' },
    }));
    await eventually(() => got.length === 1, 10_000);
    expect(got[0]?.type).toBe('auth.session-revoked');
    expect(feed.lastPullOkAt()).not.toBeNull();
    await feed.stop();
  });

  it('receives v2.monitor.live', async () => {
    const gateway = await busFor('gateway');
    const monitor = await busFor('monitor');
    const got: MonitorSnapshot[] = [];
    const sub = await new BusLiveFeed(gateway).subscribe((s) => got.push(s));
    await eventually(() => { monitor.publishLive(sampleSnapshot({ seq: got.length + 1 })); return got.length >= 1; }, 10_000);
    await sub.stop();
  });

  it('reads the JWKS auth published (direct get) and may not write v2-control', async () => {
    const gateway = await busFor('gateway');
    const auth = await busFor('auth');
    const key = await newEd25519Key(KID);
    await auth.kvPut('v2-auth-jwks', 'jwks', JSON.stringify(jwksOf(key)));
    const jwks = new KvJwksSource(gateway, { clock, cacheFile: join(mkdtempSync(join(tmpdir(), 'jwks-')), 'jwks.json') });
    await jwks.start();
    expect(await jwks.ready(10_000)).toBe(true);
    expect(jwks.keyCount()).toBe(1);
    await jwks.stop();
    await expect(gateway.kvPut('v2-control', 'sendsHalted', JSON.stringify({ halted: true }))).rejects.toThrow();
  });

  it('may publish an auth query whose callers include gateway; without a responder it is BUS_UNAVAILABLE, not a permission error', async () => {
    const gateway = await busFor('gateway');
    const commands = new BusCommandClient(gateway, { tenantId: DEFAULT_TENANT_ID, ids, clock, sleeper: new RealSleeper(scheduler) });
    const r = await commands.send('v2.auth.q.revoked-sessions', { since: clock.wallNowIso() }, {
      correlationId: ids.next(), causationId: null, actor: { kind: 'system', id: 'gateway:revocation' }, idempotencyKey: null,
    });
    expect(!r.ok && r.error.code).toBe('BUS_UNAVAILABLE');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `DOCKER_HOST=unix:///nonexistent.sock pnpm --filter @jeeta/gateway test:contract`
Expected: FAIL — `requireDocker` throws (the docker daemon is unreachable): the contract lane fails, it never skips (spec §13.1).

- [ ] **Step 3: Implement**

Nothing to add: the test proves Tasks 12–14 against the server. If a case fails with a permission violation, the fix belongs to the publisher table / `buildNatsUsers` of plan 01b (contracts §5.7), not to the gateway — record it there and in the PR.

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/gateway test:contract`
Expected: PASS — `Tests: 4 passed, 4 total` (needs Docker; starts `nats:2.15.0-alpine` with the rendered config and provisioned topology).

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/services/gateway/test/nats-feeds.contract.spec.ts
git commit -m "test(v2-gateway): prove the gateway's NATS user on a real server"
cd v2
```

### Task 16: Gateway image, compose services `gateway` + `cloudflared`, and the Access runbook

The gateway image carries the console's static files (contracts §9.6); compose runs it per the §9.5 template (uid 10100, read-only root, `127.0.0.1:4100`, the JWKS cache on the named volume `gateway-jwks`) next to `cloudflared` (G6), which opens the only path from the internet: an outbound tunnel to Cloudflare, behind Cloudflare Access (spec T17, §12.4). Nothing here can be proven in CI against Cloudflare: the image and the fail-closed behaviour are proven locally; the tunnel and Access are the owner's manual checks in the runbook.

**Files:**
- Create: `v2/services/gateway/Dockerfile`, `v2/docs/runbooks/console-access.md`
- Modify: `v2/deploy/compose/compose.yaml`

**Interfaces:**
- Consumes: the compose file of plan 01b (`v2/deploy/compose/compose.yaml`, network `jeeta-v2`, service `nats-provision`), the env template of Task 1, the console build of Task 17 (`pnpm --filter @jeeta/console build` → `v2/console/dist`).
- Produces: image target `runtime` (`jeeta-v2-gateway`), compose services `gateway` and `cloudflared`, secrets `gateway_nats_seed`, `cloudflared_tunnel_token`, volume `gateway-jwks`.

The image build needs the console package (Task 17), so building and running the image is part of the verification task (Task 24, Step 3); this task checks the compose wiring.

- [ ] **Step 1: Write the Dockerfile and the compose services**

`v2/services/gateway/Dockerfile`:

```dockerfile
# syntax=docker/dockerfile:1
# Build from the v2 root:  docker build -f services/gateway/Dockerfile --target runtime -t jeeta-v2/gateway:<tag> .
ARG NODE_IMAGE=node:24.21.0-bookworm-slim@sha256:0e0ff40c39bc087845bfb27465a0df4ea419520094bc35842ff83dd8cbe6f9b6

FROM ${NODE_IMAGE} AS build
ENV COREPACK_ENABLE_DOWNLOAD_PROMPT=0 CHECKPOINT_DISABLE=1
WORKDIR /w
# Optional build secret for networks behind a TLS-inspecting proxy (contracts §11 e.1):
#   docker build --secret id=extra_ca,src=/etc/ssl/certs/ca-certificates.crt ...
COPY . .
RUN --mount=type=secret,id=extra_ca,required=false \
    if [ -f /run/secrets/extra_ca ]; then export NODE_EXTRA_CA_CERTS=/run/secrets/extra_ca; fi \
 && corepack enable pnpm \
 && pnpm install --frozen-lockfile \
 && pnpm exec tsc -b services/gateway/tsconfig.build.json \
 && pnpm --filter @jeeta/console build \
 && pnpm --filter @jeeta/gateway --prod deploy /out \
 && cp -r console/dist /out/console

FROM ${NODE_IMAGE} AS runtime
ENV NODE_ENV=production GATEWAY_CONSOLE_DIR=/app/console
WORKDIR /app
COPY --from=build --chown=node:node /out ./
# The JWKS cache volume (GATEWAY_JWKS_CACHE_FILE): a named volume takes this directory's owner on first use.
RUN mkdir -p /var/lib/jeeta-gateway && chown 10100:10100 /var/lib/jeeta-gateway
USER 10100:10100
EXPOSE 4100
# exec form: node is PID 1 and receives SIGTERM itself (GracefulShutdown exits 0, contracts §3.5)
CMD ["node", "dist/composition/main.js"]
```

In `v2/deploy/compose/compose.yaml` add under `services:` (the image line uses contracts §9.5's form; if the file's existing services write their image with a variable, write these two the same way):

```yaml
  gateway:
    image: ghcr.io/<owner>/jeeta-v2-gateway@sha256:<digest>      # §9.6; never a bare tag
    user: "10100:10100"
    read_only: true
    init: true
    restart: unless-stopped
    stop_grace_period: 25s                                        # SHUTDOWN_BUDGET_MS.gateway + STOP_GRACE_EXTRA_MS
    env_file: ../env/gateway.env                                  # keys = GatewayEnvSchema minus NATS_NKEY_SEED_FILE (rule 10)
    environment:
      NATS_NKEY_SEED_FILE: /run/secrets/nats_seed
    secrets:
      - { source: gateway_nats_seed, target: nats_seed }
    tmpfs: ["/tmp:size=64m,mode=1777"]
    volumes:
      - gateway-jwks:/var/lib/jeeta-gateway                       # GATEWAY_JWKS_CACHE_FILE (spec §7.1: tokens verify while auth/NATS are down)
    networks: [jeeta-v2]
    ports: ["127.0.0.1:4100:4100"]                                # the tunnel's target; nothing else publishes 4100
    logging: { driver: json-file, options: { max-size: 20m, max-file: "5" } }
    healthcheck:
      test: ["CMD", "node", "-e", "fetch('http://127.0.0.1:4100/health/live').then(r=>process.exit(r.ok?0:1),()=>process.exit(1))"]
      interval: 5s
      timeout: 3s
      retries: 3
      start_period: 30s
    depends_on:
      nats-provision: { condition: service_completed_successfully }
  cloudflared:
    image: cloudflare/cloudflared:2026.9.3@sha256:072c067d25ccbe61d46e18f0d0723255f2bb5304f7317caa95b27031520ff92c
    user: "65532:65532"
    read_only: true
    init: true
    restart: unless-stopped
    command: ["tunnel", "--metrics", "0.0.0.0:20241", "run", "--token-file", "/run/secrets/tunnel_token"]
    secrets:
      - { source: cloudflared_tunnel_token, target: tunnel_token }
    networks: [jeeta-v2]                                          # no published port: the tunnel connects outward (spec §12.4)
    logging: { driver: json-file, options: { max-size: 20m, max-file: "5" } }
    healthcheck:
      test: ["CMD", "cloudflared", "tunnel", "--metrics", "127.0.0.1:20241", "ready"]
      interval: 10s
      timeout: 5s
      retries: 3
      start_period: 30s
    depends_on:
      gateway: { condition: service_started }
```

under the top-level `secrets:`:

```yaml
  gateway_nats_seed: { file: /etc/jeeta/secrets/gateway/nats_seed }               # owner 10100, mode 0400
  cloudflared_tunnel_token: { file: /etc/jeeta/secrets/cloudflared/tunnel_token } # owner 65532, mode 0400
```

and under the top-level `volumes:`:

```yaml
  gateway-jwks: {}
```

`v2/docs/runbooks/console-access.md`:

````markdown
# Console access: Cloudflare Tunnel and Cloudflare Access

Spec T17, §10.1, §12.4. The console is reachable only as browser → Cloudflare (Access) → tunnel → `gateway:4100`.
No inbound port is opened on the machine. The gateway checks the Access assertion itself as a second, independent
gate (`GATEWAY_CF_ACCESS_REQUIRED=true` is mandatory in production).

## Before you start

- A domain (or sub-domain) on Cloudflare that is **not** v1's domain (spec §7.7): the console needs a registrable
  domain of its own, otherwise a sibling sub-domain could interfere with its cookies.
- A Cloudflare Zero Trust organisation; its team name gives the team domain `<team>.cloudflareaccess.com`.

## 1. Tunnel

1. Zero Trust → Networks → Tunnels → Create a tunnel → type **Cloudflared**, name `jeeta-v2`.
2. Copy the tunnel token shown for "Docker" (the long string after `--token`). On the machine:
   `sudo install -d -o 65532 -g 65532 -m 0700 /etc/jeeta/secrets/cloudflared`, then
   `sudo install -o 65532 -g 65532 -m 0400 /dev/stdin /etc/jeeta/secrets/cloudflared/tunnel_token`, paste the token,
   press Enter and Ctrl-D. Never paste it into a file in the repository or into a chat.
3. Public hostname of the tunnel: `console.<your-domain>` → service type **HTTP**, URL `gateway:4100`.

## 2. Access application

1. Zero Trust → Access → Applications → Add → **Self-hosted**. Application domain: `console.<your-domain>`.
   Session duration: 24 h.
2. Policy: **Allow**, include → Emails → the operator's address only. Identity: one-time PIN or the owner's IdP.
3. Open the application's overview and copy the **Application Audience (AUD) Tag**.

## 3. Gateway environment

In `deploy/env/gateway.env` on the machine (created from `deploy/env/gateway.env.example`):

- `GATEWAY_PUBLIC_ORIGIN=https://console.<your-domain>` (no path, no trailing slash)
- `GATEWAY_CF_ACCESS_TEAM_DOMAIN=<team>.cloudflareaccess.com`
- `GATEWAY_CF_ACCESS_AUD=<the AUD tag>`
- `GATEWAY_CF_ACCESS_REQUIRED=true`

Then: `docker compose -f deploy/compose/compose.yaml up -d gateway cloudflared`.

## 4. Owner's checks (run each; write the result and the date into the deployment log)

1. In a private browser window open `https://console.<your-domain>`: the **Cloudflare Access** login appears, not the
   console.
2. Log in to Access with the operator's address: the console's Turkish login page loads. After the console login,
   the browser's developer tools → Application → Cookies show `__Host-jeeta_at` (Path `/`) and `__Secure-jeeta_rt`
   (Path `/api/auth`), both HttpOnly, Secure, SameSite Strict.
3. On the machine: `curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:4100/api/auth/me` prints `403` (the
   gateway's own Access check: a request without an assertion is refused even on loopback).
4. On the machine: `curl -s http://127.0.0.1:4100/health/ready` prints `"status":"ready"` and `gateway.access` is `up`.
5. From a phone on mobile data open `https://console.<your-domain>/api/auth/me`: Cloudflare's Access login appears,
   never the gateway's JSON.
6. Board over the tunnel (research X9): leave the Canlı pano open 30 minutes including 10 minutes without touching it.
   The connection indicator stays "canlı", the snapshot time advances every second, there is no reconnect. If the
   board reconnects every ~100 s, Cloudflare's proxy read timeout applies to the stream: lower
   `GATEWAY_SSE_KEEPALIVE_MS` (the stream already sends health frames every second; record the finding).
7. `docker compose -f deploy/compose/compose.yaml ps cloudflared` shows `healthy`.

## Rotating the tunnel token

Zero Trust → Tunnels → `jeeta-v2` → Refresh token; write the new token as in step 1.2;
`docker compose -f deploy/compose/compose.yaml restart cloudflared`.
````

- [ ] **Step 2: Check the compose wiring**

Run: `docker compose -f deploy/compose/compose.yaml config --services | grep -E '^(gateway|cloudflared)$' && grep -c 'jeeta-v2-gateway' deploy/compose/compose.yaml`
Expected: prints `gateway`, `cloudflared` and `1` (the services parse; the image is built and run in Task 24, Step 3).

- [ ] **Step 3: Commit**

```bash
cd ..
git add v2/services/gateway/Dockerfile v2/deploy/compose/compose.yaml v2/docs/runbooks/console-access.md
git commit -m "feat(v2-deploy): add the gateway image, the gateway and cloudflared services and the Access runbook"
cd v2
```

### Task 17: The console package, the copied design system and `SafeLink`

Spec §7.8 "Yapım": `v2/console` is a separate package; v1's design system is copied — tokens (`frontend/src/index.css` minus its RTL block, `frontend/tailwind.config.js`), the UI kit (`frontend/src/components/ui/`), the theme — at v1's versions (G1). 36 kit files are copied unchanged with their tests; five are edited: the four the spec names (`StatCard` tone, `ThemeToggle` labels, `Disclosure` without i18n, the `index.ts` barrel) plus `Breadcrumbs`, whose `<a href={…}>` would break architecture rule 11 (spec problem 1: it now renders through `SafeLink`, whose link prop is `to`, so no `href={` exists outside `SafeLink.tsx`). The theme files lose v1's `@/` alias (relative imports) and v1's storage key. Fonts are self-hosted (`@fontsource`), and the pre-paint theme script moves out of `index.html` into `public/theme-init.js` because the gateway's CSP forbids inline scripts.

**Files:**
- Copy (from the repository root; v1 files are not modified):
  - `frontend/src/components/ui/{cn.ts,a11y.axe.test.tsx}` and, each with its `.test.tsx`, `Button, IconButton, Card, Badge, Tag, Separator, Callout, EmptyState, QueryStateBoundary, Progress, SegmentedControl, Stepper, Skeleton, Spinner, Label, Field, Input, Textarea, Select, Checkbox, RadioGroup, Switch, Dialog, Sheet, Popover, DropdownMenu, Tooltip, ConfirmDialog, Toast, Tabs, ScrollArea, Avatar, Table, DataTable, PageHeader` → `v2/console/src/components/ui/` (unchanged)
  - `frontend/src/components/ui/{index.ts,Breadcrumbs.tsx,Breadcrumbs.test.tsx,StatCard.tsx,StatCard.test.tsx,ThemeToggle.tsx,ThemeToggle.test.tsx,Disclosure.tsx}` → `v2/console/src/components/ui/` (then edit, Step 3)
  - `frontend/src/lib/theme.ts` → `v2/console/src/lib/theme.ts` (unchanged); `frontend/src/store/{themeStore.ts,themeStore.test.ts}` → `v2/console/src/store/` (edit); `frontend/src/components/theme/ThemeProvider.tsx` → `v2/console/src/components/theme/` (edit); `frontend/src/test/setup.ts` → `v2/console/src/test/setup.ts` (unchanged); `frontend/tailwind.config.js`, `frontend/postcss.config.js` → `v2/console/` (unchanged); `frontend/src/index.css` lines 1–162 and 324–363 → `v2/console/src/index.css` (the RTL block 163–323 dropped)
- Create: `v2/console/package.json`, `v2/console/tsconfig.json`, `v2/console/vite.config.ts`, `v2/console/index.html`, `v2/console/public/theme-init.js`, `v2/console/src/main.tsx`, `v2/console/src/shell/App.tsx` (placeholder, replaced in Task 22), `v2/console/src/core/safe-href.ts`, `v2/console/src/components/SafeLink.tsx`, `v2/console/src/components/ui/Disclosure.test.tsx`
- Modify: `v2/pnpm-workspace.yaml` (G1), `v2/package.json` (`arch`, `typecheck`), `v2/.dependency-cruiser.cjs` (G7), `v2/eslint.config.mjs` (G7), `v2/tools/check-catalog.cjs`
- Test: `v2/console/src/core/safe-href.test.ts`, `v2/console/src/components/SafeLink.test.tsx`, the copied kit tests

**Interfaces:**
- Consumes: `@jeeta/contracts` root entry only (D27, contracts §3.9 console row); the catalog of plan 01a (`vite: 5.4.21`, `typescript: 6.0.3`).
- Produces: package `@jeeta/console` (scripts `dev` on 127.0.0.1:4101, `typecheck`, `test`, `build` → `v2/console/dist`); the kit barrel `v2/console/src/components/ui/index.ts`; `safeHref(value: string | null | undefined): string | null`, `ALLOWED_EXTERNAL_HOSTS`; `SafeLink({ to, children, ...anchorProps })`.

- [ ] **Step 1: Write the failing tests**

`v2/console/src/core/safe-href.test.ts`:

```ts
import { describe, expect, it } from 'vitest';
import { safeHref } from './safe-href';

describe('safeHref (spec §7.8: every link from data passes one allow-list)', () => {
  it('keeps site-relative paths', () => {
    expect(safeHref('/kurulum')).toBe('/kurulum');
    expect(safeHref('  /pano?x=1 ')).toBe('/pano?x=1');
  });
  it('refuses everything else', () => {
    for (const v of ['//evil.example/x', '/\\evil.example', 'javascript:alert(1)', 'JAVASCRIPT:alert(1)', 'data:text/html,x',
      'http://example.com', 'https://example.com', 'https://user:pw@example.com', '/a\u0000b', '', '   ', null, undefined, 'x'.repeat(3000)]) {
      expect([v, safeHref(v)]).toEqual([v, null]);
    }
  });
});
```

`v2/console/src/components/SafeLink.test.tsx`:

```tsx
import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { SafeLink } from './SafeLink';

describe('SafeLink (spec §7.8, §13.2 rule 11)', () => {
  it('renders an anchor for a safe target', () => {
    render(<SafeLink to="/kurulum" className="x">Kurulum</SafeLink>);
    const a = screen.getByRole('link', { name: 'Kurulum' });
    expect(a).toHaveAttribute('href', '/kurulum');
    expect(a).toHaveClass('x');
  });
  it('renders plain text, never an anchor, for an unsafe target', () => {
    render(<SafeLink to={'javascript:alert(1)'}>tıkla</SafeLink>);
    expect(screen.queryByRole('link')).toBeNull();
    expect(screen.getByText('tıkla').tagName).toBe('SPAN');
  });
});
```

`v2/console/src/components/ui/Disclosure.test.tsx` (the test the v1 file never had):

```tsx
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import { Disclosure } from './Disclosure';

describe('Disclosure', () => {
  it('mounts its body only while open, with Turkish toggle labels', async () => {
    render(<Disclosure title="Ayrıntı"><p>gövde</p></Disclosure>);
    const toggle = screen.getByRole('button');
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByText('gövde')).toBeNull();
    expect(screen.getByText('Göster')).toBeInTheDocument();
    await userEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByText('gövde')).toBeInTheDocument();
    expect(screen.getByText('Gizle')).toBeInTheDocument();
  });
  it('takes custom labels', () => {
    render(<Disclosure title="T" defaultOpen showLabel="aç" hideLabel="kapat"><p>b</p></Disclosure>);
    expect(screen.getByText('kapat')).toBeInTheDocument();
  });
});
```

`v2/console/package.json`:

```json
{
  "name": "@jeeta/console",
  "version": "0.0.0",
  "private": true,
  "type": "module",
  "scripts": {
    "dev": "vite",
    "typecheck": "tsc -p tsconfig.json --noEmit",
    "test": "vitest run",
    "build": "tsc -p tsconfig.json --noEmit && vite build"
  },
  "dependencies": {
    "@fontsource/inter": "catalog:",
    "@fontsource/outfit": "catalog:",
    "@jeeta/contracts": "workspace:*",
    "@radix-ui/react-avatar": "catalog:",
    "@radix-ui/react-checkbox": "catalog:",
    "@radix-ui/react-dialog": "catalog:",
    "@radix-ui/react-dropdown-menu": "catalog:",
    "@radix-ui/react-label": "catalog:",
    "@radix-ui/react-popover": "catalog:",
    "@radix-ui/react-radio-group": "catalog:",
    "@radix-ui/react-scroll-area": "catalog:",
    "@radix-ui/react-select": "catalog:",
    "@radix-ui/react-separator": "catalog:",
    "@radix-ui/react-slot": "catalog:",
    "@radix-ui/react-switch": "catalog:",
    "@radix-ui/react-tabs": "catalog:",
    "@radix-ui/react-tooltip": "catalog:",
    "@tanstack/react-query": "catalog:",
    "@tanstack/react-table": "catalog:",
    "class-variance-authority": "catalog:",
    "clsx": "catalog:",
    "lucide-react": "catalog:",
    "react": "catalog:",
    "react-dom": "catalog:",
    "sonner": "catalog:",
    "tailwind-merge": "catalog:",
    "zustand": "catalog:"
  },
  "devDependencies": {
    "@testing-library/dom": "catalog:",
    "@testing-library/jest-dom": "catalog:",
    "@testing-library/react": "catalog:",
    "@testing-library/user-event": "catalog:",
    "@types/react": "catalog:",
    "@types/react-dom": "catalog:",
    "@vitejs/plugin-react": "catalog:",
    "autoprefixer": "catalog:",
    "axe-core": "catalog:",
    "jsdom": "catalog:",
    "postcss": "catalog:",
    "tailwindcss": "catalog:",
    "tailwindcss-animate": "catalog:",
    "typescript": "catalog:",
    "vite": "catalog:",
    "vitest": "catalog:"
  }
}
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm install && pnpm --filter @jeeta/console exec vitest run src/core src/components/SafeLink.test.tsx`
Expected: FAIL — `pnpm install` first stops with `ERR_PNPM_CATALOG_ENTRY_NOT_FOUND_FOR_SPEC` (or the catalog-strict message `No catalog entry '@fontsource/inter' was found`): the console's versions are not in the catalog yet.

- [ ] **Step 3: Implement**

In `v2/pnpm-workspace.yaml`, add `- console` under `packages:` and append to `catalog:` (G1; every version proven 2026-10-02 by install + typecheck + 202 kit tests + build):

```yaml
  # console (plan 04): v1's resolved versions, spec §7.8
  react: 18.3.1
  react-dom: 18.3.1
  '@types/react': 18.3.31
  '@types/react-dom': 18.3.7
  '@tanstack/react-query': 5.101.0
  '@tanstack/react-table': 8.21.3
  zustand: 4.5.7
  class-variance-authority: 0.7.1
  clsx: 2.1.1
  tailwind-merge: 3.6.0
  lucide-react: 0.303.0
  sonner: 1.7.4
  '@radix-ui/react-avatar': 1.1.12
  '@radix-ui/react-checkbox': 1.3.4
  '@radix-ui/react-dialog': 1.1.16
  '@radix-ui/react-dropdown-menu': 2.1.17
  '@radix-ui/react-label': 2.1.9
  '@radix-ui/react-popover': 1.1.16
  '@radix-ui/react-radio-group': 1.4.0
  '@radix-ui/react-scroll-area': 1.2.11
  '@radix-ui/react-select': 2.3.0
  '@radix-ui/react-separator': 1.1.9
  '@radix-ui/react-slot': 1.2.5
  '@radix-ui/react-switch': 1.3.0
  '@radix-ui/react-tabs': 1.1.14
  '@radix-ui/react-tooltip': 1.2.9
  '@fontsource/inter': 5.3.0
  '@fontsource/outfit': 5.3.0
  '@vitejs/plugin-react': 4.7.0
  vitest: 2.1.9
  jsdom: 29.1.1
  '@testing-library/dom': 10.4.1
  '@testing-library/jest-dom': 6.9.1
  '@testing-library/react': 16.3.2
  '@testing-library/user-event': 14.6.1
  axe-core: 4.12.1
  tailwindcss: 3.4.19
  tailwindcss-animate: 1.0.7
  postcss: 8.5.15
  autoprefixer: 10.5.0
  '@playwright/test': 1.61.0
```

Copy the v1 files (from the repository root):

```bash
F=frontend/src/components/ui
C=v2/console/src/components/ui
mkdir -p "$C" v2/console/src/lib v2/console/src/store v2/console/src/components/theme v2/console/src/test v2/console/public v2/console/src/core v2/console/src/shell
for f in Button IconButton Card Badge Tag Separator Callout EmptyState QueryStateBoundary Progress SegmentedControl Stepper Skeleton Spinner Label Field Input Textarea Select Checkbox RadioGroup Switch Dialog Sheet Popover DropdownMenu Tooltip ConfirmDialog Toast Tabs ScrollArea Avatar Table DataTable PageHeader; do
  cp "$F/$f.tsx" "$F/$f.test.tsx" "$C/"
done
cp "$F/cn.ts" "$F/a11y.axe.test.tsx" "$F/index.ts" "$F/Breadcrumbs.tsx" "$F/Breadcrumbs.test.tsx" "$F/StatCard.tsx" "$F/StatCard.test.tsx" "$F/ThemeToggle.tsx" "$F/ThemeToggle.test.tsx" "$F/Disclosure.tsx" "$C/"
cp frontend/src/lib/theme.ts v2/console/src/lib/
cp frontend/src/store/themeStore.ts frontend/src/store/themeStore.test.ts v2/console/src/store/
cp frontend/src/components/theme/ThemeProvider.tsx v2/console/src/components/theme/
cp frontend/src/test/setup.ts v2/console/src/test/
cp frontend/tailwind.config.js frontend/postcss.config.js v2/console/
sed '163,323d' frontend/src/index.css > v2/console/src/index.css
grep -c 'rtl' v2/console/src/index.css; wc -l < v2/console/src/index.css   # expect 0 and 202
git diff --stat -- frontend                                                  # expect nothing: v1 untouched
```

Edits of the copied files (each "before → after"; nothing else in those files changes):

1. `v2/console/src/components/ui/index.ts` — delete these eleven lines (ten exports of kit files that are not copied, and the `Toast` export: sonner inserts its stylesheet as a `<style>` element the moment it is imported, which the gateway's CSP refuses; `Toast.tsx` stays copied and tested, nothing imports it, so the bundle has no sonner):
   `export { toast, Toaster, type ExternalToast, type ToasterProps } from './Toast';`,
   `export { ListPageShell, type ListPageShellProps } from './ListPageShell';`,
   `export { PhoneInput, splitPhone, combinePhone, PHONE_PLACEHOLDER, PHONE_COUNTRIES, type PhoneInputProps } from './PhoneInput';`,
   `export { Combobox, type ComboboxProps, type ComboboxOption } from './Combobox';`,
   `export { DatePicker, type DatePickerProps } from './DatePicker';`,
   `export { Slider, type SliderProps } from './Slider';`,
   `export { Accordion, AccordionItem, AccordionTrigger, AccordionContent } from './Accordion';`,
   `export { Pagination, type PaginationProps } from './Pagination';`,
   `export { FilterBar, type FilterBarProps, type FilterBarSearchProps } from './FilterBar';`,
   `export { LanguageSwitcher } from './LanguageSwitcher';`,
   `export { RoleGate, FeatureGate, type RoleGateProps, type FeatureGateProps } from './access-gates';`
   — and append one line at the end: `export { Disclosure, type DisclosureProps } from './Disclosure';`
2. `v2/console/src/components/ui/Breadcrumbs.tsx` — after `import { cn } from './cn';` add `import { SafeLink } from '../SafeLink';`; replace
   ```tsx
                      <a
                        href={item.href}
                        className={linkClassName}
                      >
                        {item.label}
                      </a>
   ```
   with
   ```tsx
                      <SafeLink
                        to={item.href}
                        className={linkClassName}
                      >
                        {item.label}
                      </SafeLink>
   ```
3. `v2/console/src/components/ui/Breadcrumbs.test.tsx` — after `import { Breadcrumbs, type BreadcrumbItem } from './Breadcrumbs';` add `import { SafeLink } from '../SafeLink';`; replace
   ```tsx
        <a href={item.href} data-spa="true" key={item.href}>
          {children}
        </a>
   ```
   with
   ```tsx
        <SafeLink to={item.href} data-spa="true" key={item.href}>
          {children}
        </SafeLink>
   ```
4. `v2/console/src/components/ui/StatCard.tsx` — before `const deltaColorClasses` insert
   ```tsx
   /** The value's colour follows `tone` (v1 declared the prop but never used it). */
   const toneValueClasses: Record<StatCardTone, string> = {
     neutral: 'text-foreground',
     primary: 'text-primary',
     success: 'text-success',
     warning: 'text-warning',
     danger: 'text-danger',
     info: 'text-info',
   };

   ```
   and replace `<p className="font-display text-h1 tabular-nums text-foreground leading-none">` with
   `<p className={cn('font-display text-h1 tabular-nums leading-none', toneValueClasses[tone])} data-tone={tone}>`.
5. `v2/console/src/components/ui/StatCard.test.tsx` — replace
   ```tsx
       expect(container.firstChild).toHaveClass('my-custom');
     });
   ```
   with
   ```tsx
       expect(container.firstChild).toHaveClass('my-custom');
     });

     it('colours the value by tone', () => {
       render(<StatCard label="Olay" value="3" tone="danger" />);
       const valueEl = screen.getByText('3');
       expect(valueEl).toHaveClass('text-danger');
       expect(valueEl).toHaveAttribute('data-tone', 'danger');
     });
   ```
6. `v2/console/src/components/ui/ThemeToggle.tsx` — `import { useThemeStore } from '@/store/themeStore';` → `import { useThemeStore } from '../../store/themeStore';`; `import type { ThemePref } from '@/lib/theme';` → `import type { ThemePref } from '../../lib/theme';`; labels `'System'` → `'Sistem'`, `'Light'` → `'Açık'`, `'Dark'` → `'Koyu'`; `aria-label="Theme"` → `aria-label="Tema"`.
7. `v2/console/src/components/ui/ThemeToggle.test.tsx` — `import { useThemeStore } from '@/store/themeStore';` → `import { useThemeStore } from '../../store/themeStore';`; `name: 'System', pressed: true` → `name: 'Sistem', pressed: true`; `name: 'Dark' }` → `name: 'Koyu' }`.
8. `v2/console/src/components/ui/Disclosure.tsx` — delete `import { useTranslation } from 'react-i18next';`; in `DisclosureProps`, after `'data-testid'?: string;` add
   ```tsx
     /** Toggle label while closed (the console's language: Turkish). */
     showLabel?: string;
     /** Toggle label while open. */
     hideLabel?: string;
   ```
   in the parameter list replace `'data-testid': testId,` with `'data-testid': testId,\n  showLabel = 'Göster',\n  hideLabel = 'Gizle',`; delete the line `  const { t } = useTranslation('marketing');`; replace `{open ? t('surface.section.hide', 'Gizle') : t('surface.section.show', 'Göster')}` with `{open ? hideLabel : showLabel}`.
9. `v2/console/src/store/themeStore.ts` — `import { applyTheme, type ThemePref } from '@/lib/theme';` → `import { applyTheme, type ThemePref } from '../lib/theme';`; `{ name: 'kds-theme' }` → `{ name: 'jeeta-v2-theme' }`.
10. `v2/console/src/store/themeStore.test.ts` — `localStorage.getItem('kds-theme')` → `localStorage.getItem('jeeta-v2-theme')`.
11. `v2/console/src/components/theme/ThemeProvider.tsx` — `import { useThemeStore } from '@/store/themeStore';` → `import { useThemeStore } from '../../store/themeStore';`; `import { applyTheme } from '@/lib/theme';` → `import { applyTheme } from '../../lib/theme';`.

New files:

`v2/console/tsconfig.json`:

```json
{
  "compilerOptions": {
    "target": "es2022",
    "lib": ["es2023", "dom", "dom.iterable"],
    "module": "esnext",
    "moduleResolution": "bundler",
    "customConditions": ["@jeeta/source"],
    "jsx": "react-jsx",
    "strict": true,
    "noFallthroughCasesInSwitch": true,
    "isolatedModules": true,
    "skipLibCheck": true,
    "noEmit": true,
    "resolveJsonModule": true,
    "useDefineForClassFields": true,
    "types": ["vite/client", "vitest/globals", "@testing-library/jest-dom"]
  },
  "include": ["src"]
}
```

`v2/console/vite.config.ts`:

```ts
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vitest/config';

// Workspace packages resolve to their TypeScript sources (`@jeeta/source`, as plan 01a's browser smoke test proves).
export default defineConfig({
  plugins: [react()],
  resolve: { conditions: ['@jeeta/source'] },
  server: { host: '127.0.0.1', port: 4101, strictPort: true },          // D47
  build: { target: 'es2022', outDir: 'dist', emptyOutDir: true, sourcemap: false },
  test: { environment: 'jsdom', globals: true, setupFiles: ['./src/test/setup.ts'], include: ['src/**/*.test.{ts,tsx}'] },
});
```

`v2/console/index.html` (no inline script: the CSP is `script-src 'self'`; no remote fonts):

```html
<!doctype html>
<html lang="tr">
  <head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <title>Jeeta v2 Konsol</title>
    <script src="/theme-init.js"></script>
  </head>
  <body>
    <div id="root"></div>
    <script type="module" src="/src/main.tsx"></script>
  </body>
</html>
```

`v2/console/public/theme-init.js` (v1's pre-paint theme script, moved to a file, with the v2 storage key):

```js
// Applies the stored theme before the first paint (lifted from v1 frontend/index.html; a file because the CSP forbids inline scripts).
try {
  var stored = JSON.parse(localStorage.getItem('jeeta-v2-theme') || '{}');
  var pref = (stored.state && stored.state.pref) || 'system';
  if (pref === 'dark' || (pref === 'system' && window.matchMedia('(prefers-color-scheme: dark)').matches)) {
    document.documentElement.classList.add('dark');
  }
} catch (e) {
  // no stored preference: the light theme
}
```

`v2/console/src/main.tsx`:

```tsx
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '@fontsource/inter/400.css';
import '@fontsource/inter/500.css';
import '@fontsource/inter/600.css';
import '@fontsource/inter/700.css';
import '@fontsource/outfit/500.css';
import '@fontsource/outfit/600.css';
import '@fontsource/outfit/700.css';
import './index.css';
import { App } from './shell/App';

const root = document.getElementById('root');
if (root !== null) {
  createRoot(root).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}
```

`v2/console/src/shell/App.tsx` (placeholder; Task 22 replaces it):

```tsx
export function App() {
  return <main className="p-6 font-sans text-foreground">Jeeta v2 konsol</main>;
}
```

`v2/console/src/core/safe-href.ts`:

```ts
/**
 * Spec §7.8: "Veriden kurulan her bağlantı tek bir SafeLink bileşeninden ve bir izin listesinden geçer."
 * Site-relative paths only ("/x", never "//x" or "/\x"), plus https URLs whose host is on the allow-list (empty at launch).
 */
export const ALLOWED_EXTERNAL_HOSTS: ReadonlyArray<string> = [];

export function safeHref(value: string | null | undefined): string | null {
  if (typeof value !== 'string') return null;
  const v = value.trim();
  if (v.length === 0 || v.length > 2048) return null;
  // eslint-disable-next-line no-control-regex
  if (/[\u0000-\u001f\u007f\\]/.test(v)) return null;
  if (v.startsWith('/') && !v.startsWith('//')) return v;
  let url: URL;
  try {
    url = new URL(v);
  } catch {
    return null;
  }
  if (url.protocol !== 'https:' || url.username !== '' || url.password !== '') return null;
  return ALLOWED_EXTERNAL_HOSTS.includes(url.hostname) ? url.toString() : null;
}
```

`v2/console/src/components/SafeLink.tsx`:

```tsx
import type { AnchorHTMLAttributes, ReactNode } from 'react';
import { safeHref } from '../core/safe-href';

export interface SafeLinkProps extends Omit<AnchorHTMLAttributes<HTMLAnchorElement>, 'href'> {
  /** The link target; anything safeHref refuses renders as plain text. Deliberately not named `href` (rule 11's scan). */
  to: string | null | undefined;
  children: ReactNode;
}

/** The only file of the console that writes an href (spec §7.8, §13.2 rule 11). */
export function SafeLink({ to, children, rel, target, ...rest }: SafeLinkProps) {
  const safe = safeHref(to);
  if (safe === null) return <span className={rest.className}>{children}</span>;
  const external = !safe.startsWith('/');
  return (
    <a {...rest} href={safe} target={external ? '_blank' : target} rel={external ? 'noopener noreferrer' : rel}>
      {children}
    </a>
  );
}
```

Architecture and lint wiring (G7):

- `v2/package.json`: set `"arch": "depcruise libs services tools tests deploy console --config .dependency-cruiser.cjs"` (plan 01c X12 already added `tests deploy`; this plan appends `console`, contracts §3.9 / §11 b.2) and `"typecheck": "tsc -b && pnpm --filter @jeeta/console typecheck"`.
- `v2/.dependency-cruiser.cjs`: if `grep -c console-contracts-only .dependency-cruiser.cjs` prints `0`, add to `forbidden` (contracts §3.9):
  ```js
  {
    name: 'console-contracts-only',
    comment: 'spec §6.1, D27: the console imports only the root entry of @jeeta/contracts — no other lib, no service, no v1',
    severity: 'error',
    from: { path: '^console/' },
    to: { path: '^(libs|services)/', pathNot: '^libs/contracts/src/(?!probe-marker\\.ts$)' },
  },
  ```
  and in the existing `not-to-unresolvable` rule change `to: { couldNotResolve: true }` to `to: { couldNotResolve: true, pathNot: '\\.css$' }` (the console's style sheets are resolved by Vite, not by the graph).
- `v2/eslint.config.mjs`: add `'console/**'` to the array of the first `{ ignores: [...] }` object.
- `v2/tools/check-catalog.cjs`: replace `const dirs = ['.', ` with `const dirs = ['.', 'console', `.

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm install && pnpm check:catalog && pnpm --filter @jeeta/console typecheck && pnpm --filter @jeeta/console test && pnpm --filter @jeeta/console build && pnpm arch && pnpm lint`
Expected: install exits 0; `catalog check OK`; typecheck silent; Vitest `Test Files  43 passed (43)` (39 copied kit test files incl. `a11y.axe.test.tsx`, `themeStore.test.ts`, `Disclosure.test.tsx`, `safe-href.test.ts`, `SafeLink.test.tsx`), `Tests  211 passed (211)`; `vite build` writes `dist/index.html`, `dist/theme-init.js`, `dist/assets/*.{js,css,woff2,woff}`; arch and lint exit 0.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/console v2/pnpm-workspace.yaml v2/pnpm-lock.yaml v2/package.json v2/.dependency-cruiser.cjs v2/eslint.config.mjs v2/tools/check-catalog.cjs
git commit -m "feat(v2-console): add the console package with the copied v1 design system and SafeLink"
cd v2
```
