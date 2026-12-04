# Jeeta v2 Gateway and Console Shell Implementation Plan

> **Part 2 of 2** — Tasks 18–24. Every part repeats the plan header; execute the parts in order (part 1 first). The other parts are `2026-10-02-jeeta-v2-04-gateway-console.md` and `2026-10-02-jeeta-v2-04-gateway-console-part-N.md` in this directory.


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

### Task 18: Console API client, session and step-up (contracts §7.1–§7.3, §7.5)

The console's client is driven by the same `HTTP_ROUTES` table as the gateway (D120): a subject's route gives method, path and auth; path parameters move into the URL, the rest becomes the JSON body or the `q` parameter; every state change carries `X-Requested-With: jeeta-console` and an `Idempotency-Key` minted once per user action and reused on the resend after a step-up. Tokens never reach JavaScript: the session manager knows only `accessTokenExpiresAt`, the operator and the session view. It keeps v1's single-flight refresh idea (`frontend/src/features/marketing/api/marketingApi.ts:26-73`: concurrent 401s share one refresh, a refresh that finishes after the session changed writes nothing back) but fixes v1's defect of logging out on any refresh failure: only a definite rejection ends the session; `BUS_UNAVAILABLE` turns the board read-only and a timeout or network error changes nothing (spec §7.7 "operatör kesintinin ortasında panodan atılmaz"). A command whose outcome is unknown (`504 COMMON_TIMEOUT`, or the connection lost before the answer) is resent with the same key twice (after 1 s and 3 s); if it is still unknown, its key is remembered for 10 minutes under a hash of subject, URL and body, so the operator's next identical click is the same action and cannot run twice (contracts §7.1 steps 4 and 9; the gateway never retries an operator command, their `retryBudgetMs` is 0).

**Files:**
- Create: `v2/console/src/core/uuid.ts`, `v2/console/src/core/error-text.ts`, `v2/console/src/api/http-client.ts`, `v2/console/src/api/session.ts`, `v2/console/src/api/step-up.ts`
- Modify: `v2/console/package.json` (dependency `"zod": "catalog:"` for `import type { z }`)
- Test: `v2/console/src/core/uuid.test.ts`, `v2/console/src/core/error-text.test.ts`, `v2/console/src/api/http-client.test.ts`, `v2/console/src/api/session.test.ts`, `v2/console/src/api/step-up.test.ts`

**Interfaces:**
- Consumes: from plan 01a — `v2/libs/contracts/src/index.ts` root entry: `HTTP_ROUTES`, `type HttpRoute`, `type InjectedField`, `type RPC` (type position), `type RpcSubject`, `type ErrorCode`, `HttpErrorBodySchema`, `HttpSessionResponseSchema`, `type HttpSessionResponse`, `CSRF_HEADER`, `CSRF_HEADER_VALUE`, `IDEMPOTENCY_HEADER`; zod 4.6.5 types.
- Produces: `uuidv7(nowMs?: number, random?: Uint8Array): string`; `errorText(code: string): string`; `class ApiError extends Error { status: number; code: string; details: Record<string, unknown> | undefined; requestId: string | null }`, `type InputOf<S extends RpcSubject>`, `interface ApiClientOptions { fetchFn?; newKey(): string; onUnauthenticated(): Promise<boolean>; onStepUpRequired(): Promise<boolean>; sleep?(ms: number): Promise<void>; now?(): number }`, `UNKNOWN_OUTCOME_RETRY_DELAYS_MS = [1_000, 3_000]`, `UNSETTLED_KEY_TTL_MS = 600_000`, `class ApiClient { constructor(o: ApiClientOptions); call<S extends RpcSubject, T>(subject: S, input: InputOf<S>, schema: { parse(v: unknown): T }, opts?: { idempotencyKey?: string }): Promise<T> }`; `type SessionState`, `class SessionManager { state(); subscribe(fn): () => void; boot(): Promise<boolean>; refresh(): Promise<boolean>; adopt(r: HttpSessionResponse): void; end(): void; logout(): Promise<void> }`; `class StepUpCoordinator { constructor(submit: (code: string) => Promise<void>); request(): Promise<boolean>; onRequest(listener): () => void }`, `interface StepUpPrompt { submit(code: string): Promise<void>; cancel(): void }`.

- [ ] **Step 1: Write the failing tests**

`v2/console/src/core/uuid.test.ts`:

```ts
import { describe, expect, it } from 'vitest';
import { uuidv7 } from './uuid';

describe('uuidv7 (the Idempotency-Key of every operator action, contracts §7.1 step 4)', () => {
  it('is a lower-case UUIDv7 whose first 48 bits are the time', () => {
    const id = uuidv7(0x0190_0000_0000, new Uint8Array(10).fill(0xff));
    expect(id).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
    expect(id.startsWith('01900000-0000-7')).toBe(true);
    expect(uuidv7()).not.toBe(uuidv7());
  });
});
```

`v2/console/src/core/error-text.test.ts`:

```ts
import { describe, expect, it } from 'vitest';
import { errorText } from './error-text';

describe('errorText (spec §6.4, §7.8: a code is never printed raw)', () => {
  it('gives a Turkish sentence for known codes and a generic one otherwise, never the code', () => {
    expect(errorText('AUTH_TOTP_REPLAYED')).toBe('Bu kod az önce kullanıldı; uygulamadaki bir sonraki kodu bekleyin.');
    expect(errorText('STEP_UP_REQUIRED')).toBe('Bu işlem için doğrulama kodu gerekiyor.');
    // set-alert-channel's verifyErrorCode / lastErrorCode while mail has not answered (plan 03 03-A12)
    expect(errorText('INDEPENDENCE_UNCHECKED')).toBe('Alarm e-postasının iş posta kutusundan farklı bir sağlayıcıda olduğu henüz denetlenemedi; posta servisi yanıt verince monitör yeniden denetler.');
    for (const code of ['SOMETHING_NEW', 'MAIL_SMTP_AUTH_FAILED']) {
      expect(errorText(code)).toBe('Beklenmeyen bir hata oluştu.');
      expect(errorText(code)).not.toContain(code);
    }
    expect(errorText('')).toBe('Beklenmeyen bir hata oluştu.');
  });
});
```

`v2/console/src/api/http-client.test.ts`:

```ts
import { describe, expect, it, vi } from 'vitest';
import { RPC } from '@jeeta/contracts';
import { ApiClient, ApiError } from './http-client';

const INC = '01900000-0000-7000-8000-00000000f001';
interface Sent { url: string; init: RequestInit }
function client(replies: Array<{ status: number; body: unknown }>, hooks: { refresh?: () => Promise<boolean>; stepUp?: () => Promise<boolean> } = {}) {
  const sent: Sent[] = [];
  const fetchFn = vi.fn(async (url: string, init: RequestInit) => {
    sent.push({ url, init });
    const r = replies.shift() ?? { status: 500, body: {} };
    return new Response(JSON.stringify(r.body), { status: r.status, headers: { 'Content-Type': 'application/json' } });
  });
  let n = 0;
  const api = new ApiClient({
    fetchFn: fetchFn as unknown as typeof fetch,
    newKey: () => `01900000-0000-7000-8000-${(++n).toString(16).padStart(12, '0')}`,
    onUnauthenticated: hooks.refresh ?? (() => Promise.resolve(false)),
    onStepUpRequired: hooks.stepUp ?? (() => Promise.resolve(false)),
  });
  return { api, sent };
}
const headers = (s: Sent | undefined) => new Headers(s?.init.headers);
const errBody = (code: string) => ({ error: { code, message: code }, requestId: '01900000-0000-7000-8000-0000000000e1' });
const incidents = { incidents: [], nextCursor: null };

describe('ApiClient (HTTP_ROUTES-driven, contracts §7.1–§7.3)', () => {
  it('GET: the data goes into q as URL-encoded JSON; no Idempotency-Key', async () => {
    const { api, sent } = client([{ status: 200, body: incidents }]);
    await api.call('v2.monitor.q.incidents', { limit: 5 }, RPC['v2.monitor.q.incidents'].response);
    expect(sent[0]?.url).toBe(`/api/monitor/incidents?q=${encodeURIComponent('{"limit":5}')}`);
    expect(sent[0]?.init.method).toBe('GET');
    expect(headers(sent[0]).get('Idempotency-Key')).toBeNull();
    expect(headers(sent[0]).get('X-Requested-With')).toBe('jeeta-console');
  });

  it('a state change: path parameters into the path, the rest into the JSON body, a fresh key', async () => {
    const { api, sent } = client([{ status: 404, body: errBody('MONITOR_INCIDENT_NOT_FOUND') }]);
    await expect(api.call('v2.monitor.cmd.ack-incident', { incidentId: INC, note: null }, RPC['v2.monitor.cmd.ack-incident'].response))
      .rejects.toMatchObject({ status: 404, code: 'MONITOR_INCIDENT_NOT_FOUND' });
    expect(sent[0]?.url).toBe(`/api/monitor/incidents/${INC}/ack`);
    expect(sent[0]?.init.method).toBe('POST');
    expect(sent[0]?.init.body).toBe('{"note":null}');
    expect(headers(sent[0]).get('Content-Type')).toBe('application/json');
    expect(headers(sent[0]).get('Idempotency-Key')).toBe('01900000-0000-7000-8000-000000000001');
  });

  it('401 on an access route refreshes once and replays; auth bootstrap routes never refresh', async () => {
    const refresh = vi.fn(() => Promise.resolve(true));
    const a = client([{ status: 401, body: errBody('GATEWAY_NOT_AUTHENTICATED') }, { status: 200, body: incidents }], { refresh });
    await a.api.call('v2.monitor.q.incidents', {}, RPC['v2.monitor.q.incidents'].response);
    expect([refresh.mock.calls.length, a.sent.length]).toEqual([1, 2]);
    const b = client([{ status: 401, body: errBody('AUTH_INVALID_CREDENTIALS') }], { refresh });
    await expect(b.api.call('v2.auth.cmd.login', { email: 'operator@example.com', password: 'x' }, RPC['v2.auth.cmd.login'].response))
      .rejects.toMatchObject({ code: 'AUTH_INVALID_CREDENTIALS' });
    expect(refresh.mock.calls.length).toBe(1);
  });

  it('STEP_UP_REQUIRED asks for a step-up and resends with the SAME Idempotency-Key', async () => {
    const stepUp = vi.fn(() => Promise.resolve(true));
    const { api, sent } = client([{ status: 403, body: errBody('STEP_UP_REQUIRED') }, { status: 200, body: { id: INC } }], { stepUp });
    await api.call('v2.auth.cmd.record-risk-acceptance', { item: 'META_TERMS_PHONE_CHANNELS', statementVersion: '2026-10-02', statementSha256: 'a'.repeat(64) },
      { parse: (v: unknown) => v });
    expect(stepUp).toHaveBeenCalledTimes(1);
    expect(headers(sent[1]).get('Idempotency-Key')).toBe(headers(sent[0]).get('Idempotency-Key'));
    const cancelled = client([{ status: 403, body: errBody('STEP_UP_REQUIRED') }], { stepUp: () => Promise.resolve(false) });
    await expect(cancelled.api.call('v2.auth.cmd.totp-disable', {}, { parse: (v: unknown) => v })).rejects.toBeInstanceOf(ApiError);
  });

  it('COMMON_TIMEOUT or a lost connection on a command: resent with the SAME key; still unknown, the next identical click reuses it', async () => {
    const sent: Sent[] = [];
    const sleeps: number[] = [];
    const replies: Array<{ status: number; body: unknown } | 'network'> = [
      { status: 504, body: errBody('COMMON_TIMEOUT') }, 'network', { status: 504, body: errBody('COMMON_TIMEOUT') }, // first click
      { status: 200, body: { id: INC } },                                                                              // the click again
      { status: 200, body: { id: INC } },                                                                              // a later, new action
    ];
    let n = 0;
    const api = new ApiClient({
      fetchFn: (async (url: string, init: RequestInit) => {
        sent.push({ url, init });
        const r = replies.shift();
        if (r === undefined || r === 'network') throw new TypeError('Failed to fetch');
        return new Response(JSON.stringify(r.body), { status: r.status, headers: { 'Content-Type': 'application/json' } });
      }) as unknown as typeof fetch,
      newKey: () => `01900000-0000-7000-8000-${(++n).toString(16).padStart(12, '0')}`,
      onUnauthenticated: () => Promise.resolve(false),
      onStepUpRequired: () => Promise.resolve(false),
      sleep: (ms) => { sleeps.push(ms); return Promise.resolve(); },
    });
    const ack = () => api.call('v2.monitor.cmd.ack-incident', { incidentId: INC, note: null }, { parse: (v: unknown) => v });
    await expect(ack()).rejects.toMatchObject({ status: 504, code: 'COMMON_TIMEOUT' });
    expect(sleeps).toEqual([1_000, 3_000]);
    await ack();
    expect(sent.map((s) => headers(s).get('Idempotency-Key'))).toEqual(Array(4).fill('01900000-0000-7000-8000-000000000001'));
    await ack();                                                      // the outcome is known now: a new click is a new action
    expect(headers(sent[4]).get('Idempotency-Key')).toBe('01900000-0000-7000-8000-000000000002');
  });

  it('a network failure is ApiError NETWORK, never an unhandled rejection', async () => {
    const api = new ApiClient({
      fetchFn: (() => Promise.reject(new TypeError('Failed to fetch'))) as unknown as typeof fetch,
      newKey: () => '01900000-0000-7000-8000-000000000001', onUnauthenticated: () => Promise.resolve(false), onStepUpRequired: () => Promise.resolve(false),
    });
    await expect(api.call('v2.monitor.q.snapshot', {}, RPC['v2.monitor.q.snapshot'].response)).rejects.toMatchObject({ code: 'NETWORK', status: 0 });
  });
});
```

`v2/console/src/api/session.test.ts`:

```ts
import { describe, expect, it } from 'vitest';
import { SessionManager, type SessionState } from './session';

const NOW = Date.parse('2026-10-02T12:00:00.000Z');
const SID = '01900000-0000-7000-8000-000000000201';
const ok = {
  accessTokenExpiresAt: new Date(NOW + 600_000).toISOString(),
  session: { sessionId: SID, method: 'TOTP', authTime: new Date(NOW).toISOString(), stepUpAt: null, expiresAt: new Date(NOW + 86_400_000).toISOString() },
  operator: { id: '01900000-0000-7000-8000-000000000101', email: 'operator@example.com', name: 'Operator', twoFactorEnabled: true, lastLoginAt: null },
};
const errBody = (code: string, details?: Record<string, unknown>) => ({ error: { code, message: code, ...(details ? { details } : {}) }, requestId: '01900000-0000-7000-8000-0000000000e1' });

function setup(replies: Array<{ status: number; body: unknown } | 'network'>) {
  const timers: Array<{ ms: number; fn: () => void }> = [];
  let calls = 0;
  let release: (() => void) | null = null;
  const gate = new Promise<void>((r) => { release = r; });
  const m = new SessionManager({
    now: () => NOW,
    setTimer: (fn, ms) => { timers.push({ fn, ms }); return { cancel: () => undefined }; },
    fetchFn: (async () => {
      calls += 1;
      await gate;
      const r = replies.shift() ?? 'network';
      if (r === 'network') throw new TypeError('Failed to fetch');
      return new Response(JSON.stringify(r.body), { status: r.status, headers: { 'Content-Type': 'application/json' } });
    }) as unknown as typeof fetch,
  });
  const states: SessionState['kind'][] = [];
  m.subscribe((s) => states.push(s.kind));
  return { m, timers, states, calls: () => calls, release: () => release?.() };
}

describe('SessionManager (contracts §7.2, §7.5; v1 marketingApi.ts:26-73 single-flight)', () => {
  it('boot refreshes; success makes the session active and schedules the next refresh 60 s before exp', async () => {
    const s = setup([{ status: 200, body: ok }]);
    s.release();
    expect(await s.m.boot()).toBe(true);
    expect(s.m.state()).toMatchObject({ kind: 'active', accessTokenExpiresAt: ok.accessTokenExpiresAt });
    expect(s.timers.at(-1)?.ms).toBe(540_000);
  });

  it('concurrent refreshes share one request', async () => {
    const s = setup([{ status: 200, body: ok }]);
    const a = s.m.refresh();
    const b = s.m.refresh();
    s.release();
    expect(await Promise.all([a, b])).toEqual([true, true]);
    expect(s.calls()).toBe(1);
  });

  it('BUS_UNAVAILABLE: read-only with readOnlyUntil, never a logout; a retry is scheduled', async () => {
    const s = setup([{ status: 503, body: errBody('BUS_UNAVAILABLE', { readOnlyUntil: '2026-10-02T13:10:00.000Z' }) }]);
    s.release();
    expect(await s.m.refresh()).toBe(false);
    expect(s.m.state()).toEqual({ kind: 'read-only', readOnlyUntil: '2026-10-02T13:10:00.000Z' });
    expect(s.timers.at(-1)?.ms).toBe(10_000);
  });

  it('a timeout (504) or a network error keeps the session as it is', async () => {
    const s = setup([{ status: 200, body: ok }, { status: 504, body: errBody('COMMON_TIMEOUT') }, 'network']);
    s.release();
    await s.m.boot();
    expect(await s.m.refresh()).toBe(true);
    expect(await s.m.refresh()).toBe(true);
    expect(s.m.state().kind).toBe('active');
  });

  it('a definite rejection ends the session (anonymous)', async () => {
    for (const code of ['AUTH_REFRESH_REUSED', 'GATEWAY_REFRESH_COOKIE_MISSING', 'COMMON_REPLY_EXPIRED', 'AUTH_SESSION_REVOKED']) {
      const s = setup([{ status: 401, body: errBody(code) }]);
      s.release();
      expect(await s.m.refresh()).toBe(false);
      expect([code, s.m.state().kind]).toEqual([code, 'anonymous']);
    }
  });

  it('a refresh that resolves after the session ended writes nothing back', async () => {
    const s = setup([{ status: 200, body: ok }]);
    const pending = s.m.refresh();
    s.m.end();
    s.release();
    await pending;
    expect(s.m.state().kind).toBe('anonymous');
  });
});
```

`v2/console/src/api/step-up.test.ts`:

```ts
import { describe, expect, it, vi } from 'vitest';
import { StepUpCoordinator, type StepUpPrompt } from './step-up';

describe('StepUpCoordinator (spec §7.1: the console asks for a TOTP and resends)', () => {
  it('shows one prompt for concurrent requests; a successful code resolves them all true', async () => {
    const submit = vi.fn(() => Promise.resolve());
    const c = new StepUpCoordinator(submit);
    const prompts: Array<StepUpPrompt | null> = [];
    c.onRequest((p) => prompts.push(p));
    const a = c.request();
    const b = c.request();
    expect(prompts.filter((p) => p !== null)).toHaveLength(1);
    await prompts[0]?.submit('123456');
    expect(await Promise.all([a, b])).toEqual([true, true]);
    expect(submit).toHaveBeenCalledWith('123456');
    expect(prompts.at(-1)).toBeNull();
  });
  it('a wrong code keeps the prompt open (the submit rejects); cancel resolves false', async () => {
    const c = new StepUpCoordinator(() => Promise.reject(new Error('AUTH_TOTP_INVALID')));
    let prompt: StepUpPrompt | null = null;
    c.onRequest((p) => { prompt = p; });
    const r = c.request();
    await expect((prompt as unknown as StepUpPrompt).submit('000000')).rejects.toThrow('AUTH_TOTP_INVALID');
    expect(prompt).not.toBeNull();
    (prompt as unknown as StepUpPrompt).cancel();
    expect(await r).toBe(false);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/console exec vitest run src/core src/api`
Expected: FAIL — `Failed to resolve import "./uuid"`, `"./error-text"`, `"./http-client"`, `"./session"`, `"./step-up"`.

- [ ] **Step 3: Implement**

In `v2/console/package.json` add `"zod": "catalog:"` to `dependencies`, then `pnpm install`.

`v2/console/src/core/uuid.ts`:

```ts
/** RFC 9562 UUIDv7: 48-bit ms timestamp, version 7, variant 10. The console mints one per user action (contracts §1.6). */
export function uuidv7(nowMs: number = Date.now(), random: Uint8Array = crypto.getRandomValues(new Uint8Array(10))): string {
  const b = new Uint8Array(16);
  let ms = nowMs;
  for (let i = 5; i >= 0; i -= 1) {
    b[i] = ms % 256;
    ms = Math.floor(ms / 256);
  }
  b.set(random.subarray(0, 10), 6);
  b[6] = 0x70 | ((b[6] ?? 0) & 0x0f);
  b[8] = 0x80 | ((b[8] ?? 0) & 0x3f);
  const h = Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
}
```

`v2/console/src/core/error-text.ts`:

```ts
/** Spec §6.4 / §7.8: the console turns a code into a sentence and never prints it raw. */
const SESSION_ENDED = 'Oturumunuz sona erdi. Lütfen yeniden giriş yapın.';
const TEXT: Readonly<Record<string, string>> = {
  NETWORK: 'Sunucuya ulaşılamadı. Bağlantınızı denetleyip yeniden deneyin.',
  BUS_UNAVAILABLE: 'Sistemin bu bölümü şu an yanıt vermiyor. Pano salt-okunur çalışıyor.',
  COMMON_TIMEOUT: 'İşlemin sonucu bilinmiyor; aynı işlemi yeniden deneyebilirsiniz, iki kez yapılmaz.',
  COMMON_VALIDATION_FAILED: 'Girilen bilgiler geçerli değil; alanları denetleyin.',
  COMMON_RATE_LIMITED: 'Çok sık denendi; biraz bekleyip yeniden deneyin.',
  COMMON_DB_UNAVAILABLE: 'Servisin veritabanına şu an ulaşılamıyor.',
  COMMON_INTERNAL: 'Beklenmeyen bir hata oluştu.',
  COMMON_REPLY_EXPIRED: SESSION_ENDED,
  STEP_UP_REQUIRED: 'Bu işlem için doğrulama kodu gerekiyor.',
  GATEWAY_NOT_AUTHENTICATED: SESSION_ENDED,
  GATEWAY_REFRESH_COOKIE_MISSING: SESSION_ENDED,
  GATEWAY_CSRF_REJECTED: 'İstek güvenlik denetiminden geçmedi; sayfayı yenileyin.',
  GATEWAY_ACCESS_DENIED: 'Cloudflare Access doğrulaması geçersiz; sayfayı yenileyin.',
  GATEWAY_PAYLOAD_TOO_LARGE: 'Gönderilen veri çok büyük.',
  GATEWAY_STREAM_LIMIT: 'Çok fazla açık pano var; başka bir sekmeyi kapatın.',
  GATEWAY_ROUTE_NOT_FOUND: 'İstenen işlem bulunamadı.',
  AUTH_INVALID_CREDENTIALS: 'E-posta adresi ya da parola hatalı.',
  AUTH_ACCOUNT_LOCKED: 'Çok fazla hatalı deneme yapıldı; hesap bir süre kilitlendi.',
  AUTH_ACCOUNT_INACTIVE: 'Bu operatör hesabı etkin değil.',
  AUTH_RATE_LIMITED: 'Çok sık denendi; biraz bekleyip yeniden deneyin.',
  AUTH_CHALLENGE_INVALID: 'Giriş adımı geçersiz; baştan giriş yapın.',
  AUTH_CHALLENGE_EXPIRED: 'Giriş adımının süresi doldu; baştan giriş yapın.',
  AUTH_TOTP_INVALID: 'Doğrulama kodu hatalı.',
  AUTH_TOTP_REPLAYED: 'Bu kod az önce kullanıldı; uygulamadaki bir sonraki kodu bekleyin.',
  AUTH_TOTP_NOT_ENROLLED: 'İki adımlı doğrulama henüz kurulmadı.',
  AUTH_TOTP_ALREADY_ENABLED: 'İki adımlı doğrulama zaten kurulu.',
  AUTH_BACKUP_CODE_INVALID: 'Yedek kod hatalı ya da daha önce kullanılmış.',
  AUTH_RISK_STATEMENT_MISMATCH: 'Kabul metni güncellendi; sayfayı yenileyip yeni metni okuyun.',
  AUTH_REFRESH_INVALID: SESSION_ENDED,
  AUTH_REFRESH_EXPIRED: SESSION_ENDED,
  AUTH_REFRESH_REUSED: SESSION_ENDED,
  AUTH_SESSION_REVOKED: 'Oturumunuz kapatıldı. Lütfen yeniden giriş yapın.',
  AUTH_KEYS_UNAVAILABLE: 'Kimlik doğrulama anahtarları henüz yüklenmedi; biraz sonra yeniden deneyin.',
  MONITOR_INCIDENT_NOT_FOUND: 'Olay bulunamadı.',
  MONITOR_INCIDENT_ALREADY_RESOLVED: 'Olay zaten çözülmüş.',
  MONITOR_MAINTENANCE_NOT_FOUND: 'Bakım penceresi bulunamadı.',
  MONITOR_INVALID_WINDOW: 'Bakım penceresi geçersiz: en çok 2 saat sürer, başlangıcı şimdi ile 24 saat arasındadır, P1 denetimi susturulamaz.',
  MONITOR_PROBE_NOT_CONFIGURED: 'Bu prob henüz kurulmadı.',
  MONITOR_PROBE_PAUSED: 'Prob şu an duraklatılmış.',
  MONITOR_PROBE_BUSY: 'Bu türden bir prob zaten çalışıyor.',
  MONITOR_PROBE_RATE_LIMITED: 'Saatlik elle prob çalıştırma sınırına ulaşıldı.',
  MONITOR_PROBE_SERIES_NOT_ALLOWED: 'E-posta probu tek tur çalışır.',
  MONITOR_PROBE_ADDRESS_MISMATCH: 'Prob posta kutusunun adresi beklenen adresle eşleşmiyor.',
  MONITOR_NOT_INDEPENDENT: 'Alarm e-postası iş posta kutusundan farklı bir sağlayıcıda olmalı.',
  MONITOR_ALERT_CHANNEL_NOT_CONFIGURED: 'Bu alarm kanalı henüz kurulmadı.',
  INDEPENDENCE_UNCHECKED: 'Alarm e-postasının iş posta kutusundan farklı bir sağlayıcıda olduğu henüz denetlenemedi; posta servisi yanıt verince monitör yeniden denetler.',
  MONITOR_DLQ_RECORD_NOT_FOUND: 'Ölü mektup bulunamadı.',
  MONITOR_DLQ_NOT_REDRIVABLE: 'Bu ölü mektup yeniden sürülemez.',
};
export const errorText = (code: string): string => TEXT[code] ?? 'Beklenmeyen bir hata oluştu.';
```

`v2/console/src/api/http-client.ts`:

```ts
import type { z } from 'zod';
import {
  CSRF_HEADER, CSRF_HEADER_VALUE, HTTP_ROUTES, HttpErrorBodySchema, IDEMPOTENCY_HEADER,
  type HttpRoute, type InjectedField, type RPC, type RpcSubject,
} from '@jeeta/contracts';
import { errorText } from '../core/error-text';

type DistributiveOmit<T, K extends PropertyKey> = T extends unknown ? Omit<T, K> : never;
/** What the console sends for a subject: the RPC request's input type minus what the gateway injects (contracts §7.3). */
export type InputOf<S extends RpcSubject> = DistributiveOmit<z.input<(typeof RPC)[S]['request']>, InjectedField>;

export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    readonly details: Record<string, unknown> | undefined,
    readonly requestId: string | null,
  ) {
    super(errorText(code));
    this.name = 'ApiError';
  }
}

export interface ApiClientOptions {
  fetchFn?: typeof fetch;
  newKey: () => string;
  /** A 401 on an access route: refresh once (single flight) and say whether to replay. */
  onUnauthenticated: () => Promise<boolean>;
  /** STEP_UP_REQUIRED: ask for a TOTP; true = stepped up, resend with the same key. */
  onStepUpRequired: () => Promise<boolean>;
  /** Waits between the automatic resends of a command whose outcome is unknown (default: a real timer). */
  sleep?: (ms: number) => Promise<void>;
  /** Console clock of the unsettled-key memory (default Date.now). */
  now?: () => number;
}

/** Contracts §7.1 step 9: COMMON_TIMEOUT (504) means "outcome unknown", and so does a connection lost before the
 *  answer arrived; the console resends the command with the SAME Idempotency-Key after these delays before it reports
 *  the failure (the gateway itself never retries an operator command: their retryBudgetMs is 0, §5.8). The delays are
 *  short so that a lost token-bearing reply (2fa, step-up: replayed for 10 s only, D239) can still be replayed; past
 *  that window auth answers COMMON_REPLY_EXPIRED and nothing runs twice either way. */
export const UNKNOWN_OUTCOME_RETRY_DELAYS_MS: ReadonlyArray<number> = [1_000, 3_000];
/** A command still unknown after those resends keeps its key this long: the operator's next identical click is the
 *  same user action (contracts §7.1 step 4: "reuses it on every retry of that action"), so the responder answers it
 *  from processed_commands instead of running it a second time. */
export const UNSETTLED_KEY_TTL_MS = 600_000;

function routeOf(subject: RpcSubject): HttpRoute {
  const route = HTTP_ROUTES.find((r) => r.subject === subject);
  if (route === undefined) throw new Error(`no HTTP route for ${subject}`);
  return route;
}

function buildRequest(route: HttpRoute, input: Record<string, unknown>): { url: string; body: string | null } {
  const params = new Set(route.path.split('/').filter((s) => s.startsWith(':')).map((s) => s.slice(1)));
  const path = route.path.split('/').map((seg) => {
    if (!seg.startsWith(':')) return seg;
    const v = input[seg.slice(1)];
    if (typeof v !== 'string' || v === '') throw new Error(`missing path parameter ${seg.slice(1)}`);
    return encodeURIComponent(v);
  }).join('/');
  const rest = Object.fromEntries(Object.entries(input).filter(([k]) => !params.has(k)));
  if (route.method === 'GET') {
    return { url: Object.keys(rest).length > 0 ? `${path}?q=${encodeURIComponent(JSON.stringify(rest))}` : path, body: null };
  }
  return { url: path, body: JSON.stringify(rest) };
}

async function toApiError(res: Response): Promise<ApiError> {
  const parsed = HttpErrorBodySchema.safeParse(await res.json().catch(() => null));
  if (!parsed.success) return new ApiError(res.status, 'COMMON_INTERNAL', undefined, null);
  return new ApiError(res.status, parsed.data.error.code, parsed.data.error.details, parsed.data.requestId);
}

/** SHA-256 of what identifies one user action: subject, URL and body. Hashed, so a secret in a body (a bot token, a
 *  password) is not kept in memory by the key memory below. */
async function fingerprintOf(subject: string, url: string, body: string | null): Promise<string> {
  const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(`${subject}\n${url}\n${body ?? ''}`));
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, '0')).join('');
}
const isUnknownOutcome = (e: ApiError): boolean => e.code === 'COMMON_TIMEOUT' || e.code === 'NETWORK';

/** One client for every route of HTTP_ROUTES (D120). Same origin: the cookies travel by themselves. */
export class ApiClient {
  private readonly fetchFn: typeof fetch;
  private readonly sleep: (ms: number) => Promise<void>;
  private readonly now: () => number;
  /** fingerprint → the key of a command whose outcome is still unknown. */
  private readonly unsettled = new Map<string, { key: string; untilMs: number }>();

  constructor(private readonly o: ApiClientOptions) {
    this.fetchFn = o.fetchFn ?? ((input, init) => fetch(input, init));
    this.sleep = o.sleep ?? ((ms) => new Promise<void>((r) => { setTimeout(r, ms); }));
    this.now = o.now ?? (() => Date.now());
  }

  async call<S extends RpcSubject, T>(subject: S, input: InputOf<S>, schema: { parse(v: unknown): T }, opts: { idempotencyKey?: string } = {}): Promise<T> {
    const route = routeOf(subject);
    const data = input as Record<string, unknown>;
    const { url, body } = buildRequest(route, data);
    const fingerprint = route.method === 'GET' ? null : await fingerprintOf(subject, url, body);
    const key = fingerprint === null ? null : (opts.idempotencyKey ?? this.unsettledKey(fingerprint) ?? this.o.newKey());
    const refreshable = route.auth === 'access' || (route.auth === 'challenge-or-access' && data['via'] === 'session');
    let refreshed = false;
    let resends = 0;
    for (;;) {
      const headers: Record<string, string> = { [CSRF_HEADER]: CSRF_HEADER_VALUE, Accept: 'application/json' };
      if (body !== null) headers['Content-Type'] = 'application/json';
      if (key !== null) headers[IDEMPOTENCY_HEADER] = key;
      let res: Response | null;
      try {
        res = await this.fetchFn(url, { method: route.method, headers, credentials: 'same-origin', ...(body !== null ? { body } : {}) });
      } catch {
        res = null;
      }
      if (res !== null && res.ok) {
        if (fingerprint !== null) this.unsettled.delete(fingerprint);
        return schema.parse(await res.json());
      }
      const error = res === null ? new ApiError(0, 'NETWORK', undefined, null) : await toApiError(res);
      if (fingerprint !== null && key !== null && isUnknownOutcome(error)) {
        const delay = UNKNOWN_OUTCOME_RETRY_DELAYS_MS[resends];
        if (delay !== undefined) {
          resends += 1;
          await this.sleep(delay);
          continue;
        }
        this.unsettled.set(fingerprint, { key, untilMs: this.now() + UNSETTLED_KEY_TTL_MS });
        throw error;
      }
      if (fingerprint !== null) this.unsettled.delete(fingerprint);
      if (error.code === 'GATEWAY_NOT_AUTHENTICATED' && refreshable && !refreshed) {
        refreshed = true;
        if (await this.o.onUnauthenticated()) continue;
      }
      if (error.code === 'STEP_UP_REQUIRED' && (await this.o.onStepUpRequired())) continue;
      throw error;
    }
  }

  private unsettledKey(fingerprint: string): string | undefined {
    const entry = this.unsettled.get(fingerprint);
    if (entry === undefined) return undefined;
    if (entry.untilMs > this.now()) return entry.key;
    this.unsettled.delete(fingerprint);
    return undefined;
  }
}
```

`v2/console/src/api/session.ts`:

```ts
import { CSRF_HEADER, CSRF_HEADER_VALUE, HttpErrorBodySchema, HttpSessionResponseSchema, type HttpSessionResponse } from '@jeeta/contracts';

export type SessionState =
  | { kind: 'unknown' }
  | { kind: 'anonymous' }
  | { kind: 'active'; operator: HttpSessionResponse['operator']; session: HttpSessionResponse['session']; accessTokenExpiresAt: string }
  | { kind: 'read-only'; readOnlyUntil: string | null };

export const REFRESH_LEAD_MS = 60_000;
export const REFRESH_TIMEOUT_MS = 10_000;
export const RETRY_MS = 10_000;
/** A definite answer that the session is gone (contracts §7.2 clearing rules); anything else keeps it. */
const SESSION_GONE: ReadonlySet<string> = new Set([
  'AUTH_REFRESH_INVALID', 'AUTH_REFRESH_EXPIRED', 'AUTH_REFRESH_REUSED', 'AUTH_SESSION_REVOKED',
  'GATEWAY_REFRESH_COOKIE_MISSING', 'GATEWAY_NOT_AUTHENTICATED', 'COMMON_REPLY_EXPIRED',
]);

type Timer = { cancel(): void };
export interface SessionDeps {
  fetchFn?: typeof fetch;
  setTimer?: (fn: () => void, ms: number) => Timer;
  now?: () => number;
}

/** Knows when the access cookie expires, never the token (spec T5). Single-flight refresh with a session-swap guard. */
export class SessionManager {
  private current: SessionState = { kind: 'unknown' };
  private readonly listeners = new Set<(s: SessionState) => void>();
  private inFlight: Promise<boolean> | null = null;
  private epoch = 0;
  private timer: Timer | null = null;
  private readonly fetchFn: typeof fetch;
  private readonly setTimer: (fn: () => void, ms: number) => Timer;
  private readonly now: () => number;

  constructor(d: SessionDeps = {}) {
    this.fetchFn = d.fetchFn ?? ((input, init) => fetch(input, init));
    this.setTimer = d.setTimer ?? ((fn, ms) => { const t = window.setTimeout(fn, ms); return { cancel: () => window.clearTimeout(t) }; });
    this.now = d.now ?? (() => Date.now());
  }

  state(): SessionState {
    return this.current;
  }
  subscribe(fn: (s: SessionState) => void): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }
  boot(): Promise<boolean> {
    return this.refresh();
  }

  refresh(): Promise<boolean> {
    if (this.inFlight !== null) return this.inFlight;
    const run = this.doRefresh(this.epoch).finally(() => {
      if (this.inFlight === run) this.inFlight = null;
    });
    this.inFlight = run;
    return run;
  }

  /** A response that set the access cookie (2fa, refresh, step-up). */
  adopt(r: HttpSessionResponse): void {
    this.epoch += 1;
    this.set({ kind: 'active', operator: r.operator, session: r.session, accessTokenExpiresAt: r.accessTokenExpiresAt });
    this.schedule(Math.max(0, Date.parse(r.accessTokenExpiresAt) - REFRESH_LEAD_MS - this.now()));
  }

  /** The server cleared the cookies (logout, password or TOTP change, revocation). */
  end(): void {
    this.epoch += 1;
    this.timer?.cancel();
    this.set({ kind: 'anonymous' });
  }

  async logout(): Promise<void> {
    try {
      await this.fetchFn('/api/auth/logout', { method: 'POST', headers: { [CSRF_HEADER]: CSRF_HEADER_VALUE }, credentials: 'same-origin' });
    } finally {
      this.end();
    }
  }

  private async doRefresh(epoch: number): Promise<boolean> {
    const ac = new AbortController();
    const timeout = this.setTimer(() => ac.abort(), REFRESH_TIMEOUT_MS);
    let res: Response;
    try {
      res = await this.fetchFn('/api/auth/refresh', {
        method: 'POST', headers: { [CSRF_HEADER]: CSRF_HEADER_VALUE }, credentials: 'same-origin', signal: ac.signal,
      });
    } catch {
      if (epoch === this.epoch) this.schedule(RETRY_MS);
      return this.current.kind === 'active';
    } finally {
      timeout.cancel();
    }
    if (epoch !== this.epoch) return this.current.kind === 'active';
    if (res.ok) {
      this.adopt(HttpSessionResponseSchema.parse(await res.json()));
      return true;
    }
    const body = HttpErrorBodySchema.safeParse(await res.json().catch(() => null));
    const code = body.success ? body.data.error.code : null;
    if (code === 'BUS_UNAVAILABLE') {
      const until = body.success ? body.data.error.details?.['readOnlyUntil'] : null;
      this.set({ kind: 'read-only', readOnlyUntil: typeof until === 'string' ? until : null });
      this.schedule(RETRY_MS);
      return false;
    }
    if (code !== null && SESSION_GONE.has(code)) {
      this.end();
      return false;
    }
    this.schedule(RETRY_MS);
    return this.current.kind === 'active';
  }

  private schedule(ms: number): void {
    this.timer?.cancel();
    this.timer = this.setTimer(() => void this.refresh(), ms);
  }

  private set(s: SessionState): void {
    this.current = s;
    for (const fn of this.listeners) fn(s);
  }
}
```

`v2/console/src/api/step-up.ts`:

```ts
export interface StepUpPrompt {
  /** Rejects when the code is refused (the prompt stays open). */
  submit(code: string): Promise<void>;
  cancel(): void;
}

/** One TOTP prompt for every concurrent STEP_UP_REQUIRED (spec §7.1, §7.7). */
export class StepUpCoordinator {
  private pending: { promise: Promise<boolean>; resolve: (v: boolean) => void } | null = null;
  private listener: ((p: StepUpPrompt | null) => void) | null = null;

  constructor(private readonly doStepUp: (code: string) => Promise<void>) {}

  onRequest(listener: (p: StepUpPrompt | null) => void): () => void {
    this.listener = listener;
    return () => {
      if (this.listener === listener) this.listener = null;
    };
  }

  request(): Promise<boolean> {
    if (this.pending !== null) return this.pending.promise;
    let resolve: (v: boolean) => void = () => undefined;
    const promise = new Promise<boolean>((r) => { resolve = r; });
    this.pending = { promise, resolve };
    const finish = (v: boolean): void => {
      const p = this.pending;
      this.pending = null;
      this.listener?.(null);
      p?.resolve(v);
    };
    this.listener?.({
      submit: async (code) => {
        await this.doStepUp(code);
        finish(true);
      },
      cancel: () => finish(false),
    });
    if (this.listener === null) finish(false);
    return promise;
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/console typecheck && pnpm --filter @jeeta/console exec vitest run src/core src/api`
Expected: PASS — `Test Files  6 passed (6)`, `Tests  18 passed (18)` (with Task 17's `safe-href.test.ts`).

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/console/src/core v2/console/src/api v2/console/package.json v2/pnpm-lock.yaml
git commit -m "feat(v2-console): add the routes-driven API client, single-flight session and step-up coordinator"
cd v2
```

### Task 19: Console stream client and live store (spec §7.7, §7.8; contracts §7.4)

The stream client is written from scratch (spec §7.8 "Akış istemcisi yeniden yazılır"). It uses the browser's own `EventSource` and resumes by id. It has a watchdog: 5 s without a frame turns the board stale ("bağlantı koptu, şu andan beri bayat") and reopens the stream, because a half-open TCP connection is something `EventSource` never notices. It also reports its connection state where the board can show it. The closing frames are handled like this. `TOKEN_EXPIRED` closes the stream, refreshes and reopens with `?lastEventId` (contracts §7.4 "Resume"); if the last snapshot said `readOnly`, the reopen asks for a fresh snapshot, because nothing but a snapshot fills conversations and devices again. `SESSION_REVOKED` closes the stream for good and ends the session. `SLOW_CLIENT` and `SHUTDOWN` reopen after `SSE_RETRY_MS`. A stream the browser gave up on (an HTTP error: `EventSource` goes to `CLOSED`) reopens with back-off from 2 s up to 30 s. It refreshes first only when the access cookie is about to run out, so a stream limit does not burn refresh tokens.

The live store keeps, per key, only the state with the newest `at` (contracts §7.4 "Last state wins"). A part that a degraded snapshot could not read (`null`) leaves the older value standing, and the board says which part is degraded.

**Files:**
- Create: `v2/console/src/test/fixtures.ts`, `v2/console/src/stream/live-store.ts`, `v2/console/src/stream/stream-client.ts`
- Test: `v2/console/src/test/fixtures.test.ts`, `v2/console/src/stream/live-store.test.ts`, `v2/console/src/stream/stream-client.test.ts`

**Interfaces:**
- Consumes: from plan 01a, root entry of `@jeeta/contracts`: `SSE_RETRY_MS`, `SseFrameSchema`, `SseClosingSchema`, `MonitorSnapshotSchema`, `SettingsViewSchema`, `HttpSessionResponseSchema`, `type SseFrame`, `type MonitorSnapshot`, `type CheckView`, `type IncidentView`, `type SettingsView`, `type HttpSessionResponse`; `SessionState`, `REFRESH_LEAD_MS` (Task 18).
- Produces:
  - `fixtures.ts`: `T0`, `OPERATOR_ID`, `SESSION_ID`, `healthSnapshot(over?)`, `checkView(over)`, `serviceView(service, over?)`, `portView(over)`, `incidentView(over?)`, `dlqView(over?)`, `probeStatusView(over?)`, `settingsView(over?)`, `sseSnapshot(over?)`, `sessionResponse(expiresAtMs)`, `activeSession(expiresAtMs)`.
  - `live-store.ts`: `interface Stamped<T> { at: string; value: T }`, `interface LiveState`, `EMPTY_LIVE_STATE`, `applyFrame(state, frame, receivedAtMs): LiveState`, `class LiveStore { get(): LiveState; subscribe(fn): () => void; apply(frame, receivedAtMs): void; reset(): void }`.
  - `stream-client.ts`: `STREAM_STALE_MS = 5_000`, `WATCHDOG_TICK_MS = 1_000`, `MAX_BACKOFF_MS = 30_000`, `type StreamStatus = { kind: 'connecting' } | { kind: 'live' } | { kind: 'stale'; sinceMs: number | null } | { kind: 'closed' }`, `interface EventSourceLike`, `interface StreamSessionPort { refresh(): Promise<boolean>; state(): SessionState; end(): void }`, `class StreamClient { constructor(o: StreamClientOptions); start(): void; stop(): void; status(): StreamStatus; subscribe(fn): () => void }`.

- [ ] **Step 1: Write the failing tests**

`v2/console/src/test/fixtures.ts` (test data only; synthetic identifiers, no real address):

```ts
import type { CheckView, HttpSessionResponse, IncidentView, MonitorSnapshot, SettingsView, SseFrame } from '@jeeta/contracts';
import { SettingsViewSchema } from '@jeeta/contracts';
import type { SessionState } from '../api/session';

export const T0 = '2026-10-02T12:00:00.000Z';
export const OPERATOR_ID = '01900000-0000-7000-8000-000000000101';
export const SESSION_ID = '01900000-0000-7000-8000-000000000201';
const MONITOR_BOOT = '01900000-0000-7000-8000-0000000000b1';
type ServiceView = MonitorSnapshot['services'][number];
type PortView = MonitorSnapshot['ports'][number];
type DlqView = MonitorSnapshot['dlq']['recent'][number];
type ProbeStatusView = MonitorSnapshot['probes'][number];
type SnapshotData = Extract<SseFrame, { event: 'snapshot' }>['data'];

export function healthSnapshot(over: Partial<MonitorSnapshot> = {}): MonitorSnapshot {
  return {
    bootId: MONITOR_BOOT, seq: 1, at: T0, startedAt: '2026-10-02T11:00:00.000Z', warmingUp: false, overall: 'green',
    bus: { connected: true }, db: { up: true },
    control: { sendsHalted: false, aiMode: 'ON', metaRiskAccepted: false, readAgeMs: 400 },
    services: [], checks: [], ports: [], incidents: [], probes: [], hops: [], maintenance: [],
    dlq: { unredriven: 0, unredrivenP1: 0, recent: [] }, probeEmailBudget: { usedLast24h: 0, limit: 12 },
    ...over,
  };
}

export function checkView(over: Partial<CheckView> & Pick<CheckView, 'id'>): CheckView {
  return {
    reporter: over.id.split('.')[0] as CheckView['reporter'], tier: 'K1', rule: 'K1', severity: 'P1', state: 'up', tone: 'green',
    since: T0, observedAt: T0, ageMs: 800, detail: null, metrics: {}, ref: null, badStreak: 0, suppressedBy: null,
    parentCheckId: null, incidentId: null, ...over,
  };
}

export function serviceView(service: ServiceView['service'], over: Partial<ServiceView> = {}): ServiceView {
  return {
    service, instance: `${service}-1`, version: '2.0.0', startedAt: '2026-10-02T11:00:00.000Z', lastBeatAgeMs: 700,
    heartbeat: 'up', stale: false, restarts5m: 0, restarts10m: 0, green: true, ...over,
  };
}

export function portView(over: Partial<PortView> & Pick<PortView, 'name' | 'hostPort'>): PortView {
  return { owner: 'monitor', watchedBy: 'monitor', state: 'up', latencyMs: 3, detail: null, checkedAt: T0, ...over };
}

export function incidentView(over: Partial<IncidentView> = {}): IncidentView {
  return {
    id: '01900000-0000-7000-8000-00000000f001', shortRef: 'INC-0001', rootCheckId: 'auth.db', reasonCode: 'DOWN', severity: 'P1',
    state: 'OPEN', memberCheckIds: ['auth.db'], cause: null, openedAt: T0, alertedAt: T0, ackedAt: null, ackedBy: null,
    ackSource: null, resolvedAt: null, escalationStep: 0, lastNotifiedAt: T0, recoveries: [], ...over,
  };
}

export function dlqView(over: Partial<DlqView> = {}): DlqView {
  return {
    source: 'runner', service: 'mail', consumer: 'mail--conversation', stream: 'V2_CONVERSATION', seq: 42,
    subject: 'v2.conversation.evt.turn-settled', errorCode: 'MAX_DELIVER', detailCode: null, deliveryCount: 5, failedAt: T0, severity: 'P2', redrivable: true, redrive: null, ...over,
  };
}

export function probeStatusView(over: Partial<ProbeStatusView> = {}): ProbeStatusView {
  return {
    kind: 'EMAIL', depth: 'transport', configured: true, cadenceMs: 900_000, pausedReason: null, state: 'up', lastRun: null,
    lastSuccessAt: T0, evidenceAgeMs: 60_000, evidenceP2AfterMs: 2_700_000, evidenceP1AfterMs: 5_400_000, nextDueAt: null, retryNo: 0,
    ...over,
  };
}

/** Built through SettingsViewSchema: the KVKK declaration fields of contracts §6.3(c) (plan 07, spec §7.3 "KVKK kapısı")
 *  default to "not recorded", and the result is exactly what the schema yields, so the builder stays valid whether or
 *  not the contracts package already carries those fields (a key the schema does not know is stripped). */
export function settingsView(over: Partial<SettingsView> = {}): SettingsView {
  return SettingsViewSchema.parse({
    aiMode: 'ON', aiModeChangedAt: T0, aiModeChangedBy: { kind: 'operator', id: OPERATOR_ID, stepUpAt: 0 }, aiModeReason: null,
    sendsHalted: false, sendsHaltedAt: null, sendsHaltedBy: null, haltReason: null,
    aiNoticeText: 'Bu yanıtı bir yapay zekâ asistanı yazdı.', privacyNoticeUrl: null, kvkkTransferConfirmedAt: null, kvkkTransferConfirmedBy: null,
    maxReplyDelayMs: { EMAIL: 600_000, WHATSAPP: 120_000, INSTAGRAM: 120_000 }, firstContactCapPerHour: 20, ...over,
  });
}

export function sseSnapshot(over: Partial<SnapshotData> = {}): SnapshotData {
  return {
    bootId: 'kq1', at: T0, readOnly: false,
    session: { sessionId: SESSION_ID, accessTokenExpiresAt: '2026-10-02T12:10:00.000Z', stepUpAt: null },
    health: healthSnapshot(), conversations: null, control: null, phone: null, degraded: ['conversation', 'phone'], ...over,
  };
}

export function sessionResponse(expiresAtMs: number): HttpSessionResponse {
  return {
    accessTokenExpiresAt: new Date(expiresAtMs).toISOString(),
    operator: { id: OPERATOR_ID, email: 'operator@example.com', name: 'Operatör', twoFactorEnabled: true, lastLoginAt: null },
    session: { sessionId: SESSION_ID, method: 'TOTP', authTime: T0, stepUpAt: null, expiresAt: '2026-11-01T12:00:00.000Z' },
  };
}

export function activeSession(expiresAtMs: number): SessionState {
  return { kind: 'active', ...sessionResponse(expiresAtMs) };
}
```

`v2/console/src/test/fixtures.test.ts` (the builders stay valid against the contracts, so no later test passes on data the gateway could never send):

```ts
import { describe, expect, it } from 'vitest';
import { HttpSessionResponseSchema, MonitorSnapshotSchema, SettingsViewSchema } from '@jeeta/contracts';
import { checkView, dlqView, healthSnapshot, incidentView, portView, probeStatusView, serviceView, sessionResponse, settingsView } from './fixtures';

describe('test fixtures', () => {
  it('build values that the contracts schemas accept', () => {
    const snapshot = healthSnapshot({
      services: [serviceView('auth')], checks: [checkView({ id: 'auth.db' })], ports: [portView({ name: 'nats', hostPort: 4222 })],
      incidents: [incidentView()], probes: [probeStatusView()], dlq: { unredriven: 1, unredrivenP1: 0, recent: [dlqView()] },
    });
    expect(MonitorSnapshotSchema.safeParse(snapshot).success).toBe(true);
    expect(SettingsViewSchema.safeParse(settingsView()).success).toBe(true);
    expect(HttpSessionResponseSchema.safeParse(sessionResponse(Date.parse('2026-10-02T12:10:00.000Z'))).success).toBe(true);
  });
});
```

`v2/console/src/stream/live-store.test.ts`:

```ts
import { describe, expect, it } from 'vitest';
import { RPC, type SseFrame } from '@jeeta/contracts';
import { EMPTY_LIVE_STATE, LiveStore, applyFrame } from './live-store';
import { healthSnapshot, settingsView, sseSnapshot } from '../test/fixtures';

const CONV = '01900000-0000-7000-8000-00000000c001';
const at = (s: number) => new Date(Date.parse('2026-10-02T12:00:00.000Z') + s * 1000).toISOString();
const health = (s: number, seq: number): SseFrame => ({ id: `kq1-${seq}`, event: 'health', data: healthSnapshot({ at: at(s), seq }) });

describe('live store (contracts §7.4: per key, only the newest at)', () => {
  it('a snapshot fills the parts; an older health frame is dropped, a newer one wins', () => {
    let s = applyFrame(EMPTY_LIVE_STATE, { id: 'kq1-0', event: 'snapshot', data: sseSnapshot({ health: healthSnapshot({ at: at(10) }) }) }, 1000);
    expect([s.bootId, s.readOnly, s.health?.at, s.healthReceivedAtMs]).toEqual(['kq1', false, at(10), 1000]);
    s = applyFrame(s, health(9, 1), 2000);
    expect([s.health?.at, s.healthReceivedAtMs]).toEqual([at(10), 1000]);
    s = applyFrame(s, health(11, 2), 3000);
    expect([s.health?.at, s.health?.value.seq, s.healthReceivedAtMs]).toEqual([at(11), 2, 3000]);
  });

  it('conversation frames are kept per conversation; the newest at wins; an erased contact is a null state', () => {
    const conv = (s: number): SseFrame => ({ id: `kq1-${s}`, event: 'conversation', data: { cause: 'conversation.contact-erased', conversationId: CONV, at: at(s), state: null } });
    let s = applyFrame(EMPTY_LIVE_STATE, conv(20), 1);
    s = applyFrame(s, conv(15), 2);
    expect(s.conversations.get(CONV)).toEqual({ at: at(20), value: null });
  });

  it('control frames replace the settings when newer; a degraded snapshot keeps what it could not read', () => {
    let s = applyFrame(EMPTY_LIVE_STATE, { id: 'kq1-3', event: 'control', data: { cause: 'conversation.sends-halted', at: at(30), settings: settingsView({ sendsHalted: true }) } }, 1);
    s = applyFrame(s, { id: 'kq1-3', event: 'snapshot', data: sseSnapshot({ at: at(40), health: null, readOnly: true, degraded: ['monitor', 'conversation', 'phone'] }) }, 2);
    expect([s.control?.value.sendsHalted, s.readOnly, s.degraded, s.health]).toEqual([true, true, ['monitor', 'conversation', 'phone'], null]);
    expect(RPC['v2.conversation.q.settings'].response.safeParse(s.control?.value).success).toBe(true);
  });

  it('LiveStore notifies subscribers and reset() empties it', () => {
    const store = new LiveStore();
    const seen: Array<string | undefined> = [];
    const off = store.subscribe((st) => seen.push(st.health?.at));
    store.apply(health(1, 1), 1);
    store.reset();
    off();
    store.apply(health(2, 2), 2);
    expect(seen).toEqual([at(1), undefined]);
  });
});
```

`v2/console/src/stream/stream-client.test.ts`:

```ts
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { SessionState } from '../api/session';
import { StreamClient, type EventSourceLike, type StreamStatus } from './stream-client';
import { activeSession, healthSnapshot, sseSnapshot } from '../test/fixtures';

const NOW = Date.parse('2026-10-02T12:00:00.000Z');

class FakeEventSource implements EventSourceLike {
  readyState = 0;
  onerror: ((ev: Event) => void) | null = null;
  closed = false;
  private readonly listeners = new Map<string, Array<(ev: MessageEvent<string>) => void>>();
  private lastEventId = '';
  constructor(readonly url: string) {}
  addEventListener(type: string, listener: (ev: MessageEvent<string>) => void): void {
    this.listeners.set(type, [...(this.listeners.get(type) ?? []), listener]);
  }
  close(): void {
    this.closed = true;
    this.readyState = 2;
  }
  emit(event: string, data: unknown, id?: string): void {
    this.readyState = 1;
    if (id !== undefined) this.lastEventId = id;
    const ev = new MessageEvent<string>(event, { data: typeof data === 'string' ? data : JSON.stringify(data), lastEventId: this.lastEventId });
    for (const l of this.listeners.get(event) ?? []) l(ev);
  }
  fail(): void {
    this.readyState = 2;
    this.onerror?.(new Event('error'));
  }
}

function setup(initial: SessionState = activeSession(NOW + 600_000)) {
  const sources: FakeEventSource[] = [];
  const frames: string[] = [];
  const statuses: StreamStatus[] = [];
  let current = initial;
  const session = {
    refresh: vi.fn(() => Promise.resolve(true)),
    state: () => current,
    end: vi.fn(() => { current = { kind: 'anonymous' }; }),
  };
  const client = new StreamClient({
    session,
    onFrame: (f) => frames.push(`${f.event}:${f.id ?? '-'}`),
    open: (url) => { const es = new FakeEventSource(url); sources.push(es); return es; },
  });
  client.subscribe((s) => statuses.push(s));
  const es = (i: number): FakeEventSource => {
    const s = sources[i];
    if (s === undefined) throw new Error(`no event source #${i}`);
    return s;
  };
  return { client, sources, frames, statuses, session, es, setState: (s: SessionState) => { current = s; } };
}
const closing = (reason: string) => ({ reason, at: '2026-10-02T12:00:01.000Z' });

beforeEach(() => { vi.useFakeTimers({ now: NOW }); });
afterEach(() => { vi.useRealTimers(); });

describe('StreamClient (spec §7.8: native EventSource, resume by id, watchdog, visible state)', () => {
  it('opens /api/stream, forwards valid frames in order and skips a malformed one without losing the last id', () => {
    const t = setup();
    t.client.start();
    expect(t.es(0).url).toBe('/api/stream');
    t.es(0).emit('snapshot', sseSnapshot(), 'kq1-0');
    t.es(0).emit('health', healthSnapshot({ seq: 2 }), 'kq1-1');
    t.es(0).emit('health', '{not json', 'kq1-2');
    t.es(0).emit('health', { seq: 'x' }, 'kq1-3');
    expect(t.frames).toEqual(['snapshot:kq1-0', 'health:kq1-1']);
    expect(t.client.status()).toEqual({ kind: 'live' });
    t.client.stop();
    expect(t.es(0).closed).toBe(true);
  });

  it('watchdog: 5 s without a frame turns the board stale since the last frame and reopens resuming from it', async () => {
    const t = setup();
    t.client.start();
    t.es(0).emit('health', healthSnapshot(), 'kq1-7');
    await vi.advanceTimersByTimeAsync(4_000);
    expect(t.client.status().kind).toBe('live');
    await vi.advanceTimersByTimeAsync(1_000);
    expect(t.client.status()).toEqual({ kind: 'stale', sinceMs: NOW });
    expect([t.es(0).closed, t.sources.length, t.es(1).url]).toEqual([true, 2, '/api/stream?lastEventId=kq1-7']);
    t.es(1).emit('health', healthSnapshot({ seq: 8 }), 'kq1-8');
    expect(t.client.status().kind).toBe('live');
    t.client.stop();
  });

  it('TOKEN_EXPIRED: closes, refreshes and resumes; after a read-only snapshot it asks for a fresh one', async () => {
    const t = setup();
    t.client.start();
    t.es(0).emit('snapshot', sseSnapshot(), 'kq1-3');
    t.es(0).emit('closing', closing('TOKEN_EXPIRED'));
    await vi.advanceTimersByTimeAsync(0);
    expect([t.es(0).closed, t.session.refresh.mock.calls.length, t.es(1).url]).toEqual([true, 1, '/api/stream?lastEventId=kq1-3']);
    t.es(1).emit('snapshot', sseSnapshot({ readOnly: true }), 'kq1-4');
    t.es(1).emit('closing', closing('TOKEN_EXPIRED'));
    await vi.advanceTimersByTimeAsync(0);
    expect(t.es(2).url).toBe('/api/stream');
    t.client.stop();
  });

  it('SESSION_REVOKED: closes for good and ends the session; SLOW_CLIENT reopens after retry', async () => {
    const a = setup();
    a.client.start();
    a.es(0).emit('health', healthSnapshot(), 'kq1-1');
    a.es(0).emit('closing', closing('SLOW_CLIENT'));
    await vi.advanceTimersByTimeAsync(1_999);
    expect(a.sources.length).toBe(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(a.es(1).url).toBe('/api/stream?lastEventId=kq1-1');
    a.es(1).emit('closing', closing('SESSION_REVOKED'));
    await vi.advanceTimersByTimeAsync(60_000);
    expect([a.es(1).closed, a.session.end.mock.calls.length, a.sources.length, a.client.status().kind]).toEqual([true, 1, 2, 'closed']);
  });

  it('a refused stream backs off 2 s, 4 s, 8 s, refreshes only near expiry, and stops once the session ended', async () => {
    const t = setup();
    t.client.start();
    t.es(0).fail();
    await vi.advanceTimersByTimeAsync(2_000);
    expect(t.sources.length).toBe(2);
    t.es(1).fail();
    await vi.advanceTimersByTimeAsync(3_999);
    expect(t.sources.length).toBe(2);
    await vi.advanceTimersByTimeAsync(1);
    expect([t.sources.length, t.session.refresh.mock.calls.length]).toEqual([3, 0]);
    t.setState(activeSession(Date.now() + 30_000));
    t.es(2).fail();
    await vi.advanceTimersByTimeAsync(8_000);
    expect([t.sources.length, t.session.refresh.mock.calls.length]).toEqual([4, 1]);
    t.setState({ kind: 'anonymous' });
    t.es(3).fail();
    await vi.advanceTimersByTimeAsync(60_000);
    expect([t.sources.length, t.client.status().kind]).toEqual([4, 'closed']);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/console exec vitest run src/test src/stream`
Expected: FAIL. `live-store.test.ts` and `stream-client.test.ts` report `Failed to resolve import "./live-store"` and `"./stream-client"`. `fixtures.test.ts` already passes, because it checks the test data and not new code.

- [ ] **Step 3: Implement**

`v2/console/src/stream/live-store.ts`:

```ts
import type { MonitorSnapshot, SseFrame } from '@jeeta/contracts';

type SnapshotData = Extract<SseFrame, { event: 'snapshot' }>['data'];
type Settings = NonNullable<SnapshotData['control']>;
type PhoneState = NonNullable<SnapshotData['phone']>;
type ConversationList = NonNullable<SnapshotData['conversations']>;
type ConversationState = Extract<SseFrame, { event: 'conversation' }>['data']['state'];

export interface Stamped<T> {
  readonly at: string;
  readonly value: T;
}
export interface LiveState {
  readonly bootId: string | null;
  readonly readOnly: boolean;
  readonly degraded: SnapshotData['degraded'];
  readonly health: Stamped<MonitorSnapshot> | null;
  /** Console clock at receipt of the health in force: the AgeLabel's base (Task 20). */
  readonly healthReceivedAtMs: number | null;
  readonly control: Stamped<Settings> | null;
  readonly phone: Stamped<PhoneState> | null;
  readonly conversationList: Stamped<ConversationList> | null;
  readonly conversations: ReadonlyMap<string, Stamped<ConversationState>>;
}

export const EMPTY_LIVE_STATE: LiveState = {
  bootId: null, readOnly: false, degraded: [], health: null, healthReceivedAtMs: null, control: null, phone: null,
  conversationList: null, conversations: new Map(),
};

/** Contracts §7.4: the console keeps, per key, only the state with the newest `at` (same instant: the later frame). */
const wins = (at: string, current: Stamped<unknown> | null | undefined): boolean =>
  current === null || current === undefined || Date.parse(at) >= Date.parse(current.at);

function stamp<T>(value: T | null, at: string, current: Stamped<T> | null): Stamped<T> | null {
  return value !== null && wins(at, current) ? { at, value } : current;
}

export function applyFrame(s: LiveState, f: SseFrame, receivedAtMs: number): LiveState {
  switch (f.event) {
    case 'snapshot': {
      const d = f.data;
      const health = d.health !== null && wins(d.health.at, s.health) ? { at: d.health.at, value: d.health } : s.health;
      return {
        ...s,
        bootId: d.bootId,
        readOnly: d.readOnly,
        degraded: d.degraded,
        health,
        healthReceivedAtMs: health !== s.health ? receivedAtMs : s.healthReceivedAtMs,
        control: stamp(d.control, d.at, s.control),
        phone: stamp(d.phone, d.at, s.phone),
        conversationList: stamp(d.conversations, d.at, s.conversationList),
      };
    }
    case 'health':
      return wins(f.data.at, s.health) ? { ...s, health: { at: f.data.at, value: f.data }, healthReceivedAtMs: receivedAtMs } : s;
    case 'conversation': {
      if (!wins(f.data.at, s.conversations.get(f.data.conversationId))) return s;
      const conversations = new Map(s.conversations);
      conversations.set(f.data.conversationId, { at: f.data.at, value: f.data.state });
      return { ...s, conversations };
    }
    case 'control':
      return { ...s, control: stamp(f.data.settings, f.data.at, s.control) };
    case 'device':
      return { ...s, phone: stamp(f.data.phone, f.data.at, s.phone) };
    case 'closing':
      return s;
  }
}

export class LiveStore {
  private state: LiveState = EMPTY_LIVE_STATE;
  private readonly listeners = new Set<(s: LiveState) => void>();

  get(): LiveState {
    return this.state;
  }
  subscribe(fn: (s: LiveState) => void): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }
  apply(frame: SseFrame, receivedAtMs: number): void {
    const next = applyFrame(this.state, frame, receivedAtMs);
    if (next !== this.state) this.set(next);
  }
  reset(): void {
    this.set(EMPTY_LIVE_STATE);
  }
  private set(s: LiveState): void {
    this.state = s;
    for (const fn of this.listeners) fn(s);
  }
}
```

`v2/console/src/stream/stream-client.ts`:

```ts
import { SSE_RETRY_MS, SseClosingSchema, SseFrameSchema, type SseFrame } from '@jeeta/contracts';
import { REFRESH_LEAD_MS, type SessionState } from '../api/session';

/** No frame for this long = stale (health frames come at 1 Hz; spec §7.8 "sessizce donmaz"). */
export const STREAM_STALE_MS = 5_000;
export const WATCHDOG_TICK_MS = 1_000;
export const MAX_BACKOFF_MS = 30_000;
const EVENT_SOURCE_CLOSED = 2;
const FRAME_EVENTS = ['snapshot', 'health', 'conversation', 'control', 'device'] as const;

export type StreamStatus =
  | { kind: 'connecting' }
  | { kind: 'live' }
  /** sinceMs: console clock at the last frame (null: none since the page opened). */
  | { kind: 'stale'; sinceMs: number | null }
  | { kind: 'closed' };

export interface EventSourceLike {
  readonly readyState: number;
  onerror: ((ev: Event) => void) | null;
  addEventListener(type: string, listener: (ev: MessageEvent<string>) => void): void;
  close(): void;
}
export interface StreamSessionPort {
  refresh(): Promise<boolean>;
  state(): SessionState;
  end(): void;
}
export interface StreamClientOptions {
  session: StreamSessionPort;
  onFrame: (frame: SseFrame, receivedAtMs: number) => void;
  open?: (url: string) => EventSourceLike;
  now?: () => number;
}

export class StreamClient {
  private es: EventSourceLike | null = null;
  private lastId: string | null = null;
  private lastFrameMs: number | null = null;
  private openedMs = 0;
  /** The last snapshot said readOnly: the next connection asks for a fresh snapshot instead of resuming. */
  private freshNext = false;
  private failures = 0;
  private reopenTimer: ReturnType<typeof setTimeout> | null = null;
  private watchdog: ReturnType<typeof setInterval> | null = null;
  private current: StreamStatus = { kind: 'connecting' };
  private readonly listeners = new Set<(s: StreamStatus) => void>();
  private running = false;
  private readonly now: () => number;
  private readonly openSource: (url: string) => EventSourceLike;

  constructor(private readonly o: StreamClientOptions) {
    this.now = o.now ?? (() => Date.now());
    this.openSource = o.open ?? ((url) => new EventSource(url));
  }

  start(): void {
    if (this.running) return;
    this.running = true;
    this.setStatus({ kind: 'connecting' });
    this.open();
    this.watchdog = setInterval(() => this.check(), WATCHDOG_TICK_MS);
  }

  stop(): void {
    this.running = false;
    if (this.watchdog !== null) clearInterval(this.watchdog);
    if (this.reopenTimer !== null) clearTimeout(this.reopenTimer);
    this.watchdog = null;
    this.reopenTimer = null;
    this.es?.close();
    this.es = null;
  }

  status(): StreamStatus {
    return this.current;
  }
  subscribe(fn: (s: StreamStatus) => void): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }

  private url(): string {
    if (this.freshNext || this.lastId === null) return '/api/stream';
    return `/api/stream?lastEventId=${encodeURIComponent(this.lastId)}`;
  }

  private open(): void {
    this.reopenTimer = null;
    if (!this.running) return;
    const es = this.openSource(this.url());
    this.es = es;
    this.openedMs = this.now();
    for (const event of FRAME_EVENTS) es.addEventListener(event, (m) => this.onMessage(es, event, m));
    es.addEventListener('closing', (m) => this.onClosing(es, m));
    es.onerror = () => this.onError(es);
  }

  private onMessage(es: EventSourceLike, event: (typeof FRAME_EVENTS)[number], m: MessageEvent<string>): void {
    if (es !== this.es) return;
    let data: unknown;
    try {
      data = JSON.parse(m.data);
    } catch {
      return;
    }
    const parsed = SseFrameSchema.safeParse({ id: m.lastEventId, event, data });
    if (!parsed.success) return;
    const frame = parsed.data;
    if (frame.id !== null) this.lastId = frame.id;
    if (frame.event === 'snapshot') this.freshNext = frame.data.readOnly;
    this.lastFrameMs = this.now();
    this.failures = 0;
    if (this.current.kind !== 'live') this.setStatus({ kind: 'live' });
    this.o.onFrame(frame, this.lastFrameMs);
  }

  private onClosing(es: EventSourceLike, m: MessageEvent<string>): void {
    if (es !== this.es) return;
    let data: unknown = null;
    try {
      data = JSON.parse(m.data);
    } catch {
      data = null;
    }
    const parsed = SseClosingSchema.safeParse(data);
    const reason = parsed.success ? parsed.data.reason : 'SHUTDOWN';
    es.close();
    this.es = null;
    if (reason === 'SESSION_REVOKED') {
      this.finish();
      this.o.session.end();
      return;
    }
    if (reason === 'TOKEN_EXPIRED') {
      void this.refreshThenOpen(true);
      return;
    }
    this.reopenTimer = setTimeout(() => this.open(), SSE_RETRY_MS);
  }

  private onError(es: EventSourceLike): void {
    if (es !== this.es) return;
    if (es.readyState !== EVENT_SOURCE_CLOSED) return;   // the browser reconnects by itself; the watchdog watches
    es.close();
    this.es = null;
    this.failures += 1;
    const delay = Math.min(MAX_BACKOFF_MS, SSE_RETRY_MS * 2 ** (this.failures - 1));
    this.reopenTimer = setTimeout(() => void this.refreshThenOpen(false), delay);
  }

  private async refreshThenOpen(always: boolean): Promise<void> {
    this.reopenTimer = null;
    if (!this.running) return;
    const s = this.o.session.state();
    if (s.kind === 'anonymous') {
      this.finish();
      return;
    }
    const expiring = s.kind !== 'active' || Date.parse(s.accessTokenExpiresAt) - this.now() <= REFRESH_LEAD_MS;
    if (always || expiring) await this.o.session.refresh();
    if (!this.running) return;
    if (this.o.session.state().kind === 'anonymous') {
      this.finish();
      return;
    }
    this.open();
  }

  private check(): void {
    if (!this.running) return;
    const last = this.lastFrameMs ?? this.openedMs;
    if (this.now() - last < STREAM_STALE_MS) return;
    if (this.current.kind !== 'stale') this.setStatus({ kind: 'stale', sinceMs: this.lastFrameMs });
    if (this.es !== null && this.now() - this.openedMs >= STREAM_STALE_MS) {
      this.es.close();
      this.es = null;
      this.open();
    }
  }

  private finish(): void {
    this.stop();
    this.setStatus({ kind: 'closed' });
  }

  private setStatus(s: StreamStatus): void {
    this.current = s;
    for (const fn of this.listeners) fn(s);
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/console typecheck && pnpm --filter @jeeta/console exec vitest run src/test src/stream`
Expected: PASS: `Test Files  3 passed (3)`, `Tests  10 passed (10)`.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/console/src/test/fixtures.ts v2/console/src/stream
git commit -m "feat(v2-console): add the resuming stream client with a watchdog and the newest-wins live store"
cd v2
```

### Task 20: Status pill, age label, server SVG, login, enrolment and step-up dialog (spec §7.1, §7.8)

These are the new kit pieces the spec names, plus the login. The "bilinmiyor/bayat" status pill draws the monitor's tone. A stale value is drawn grey with "bayat", and `unknown` is never red. The age label draws the monitor's `ageMs` as text. It has no timer of its own, so every age on the page moves together on the monitor's 1 Hz tick: that tick is the one clock, and the browser makes no tick of its own (spec §7.8 "Tıkı tarayıcı üretmez", "tek saatten beslenen yaş etiketi"). `ServerSvg` shows auth's server-rendered QR code (D41). The CSP forbids `data:` and `blob:` images and the console has no `dangerouslySetInnerHTML`, so `ServerSvg` parses the SVG with `DOMParser` and rebuilds it as React elements from an allow-list of four elements and ten attributes; anything else is dropped (spec problem 6).

The login follows spec §7.1. First the password. Then a TOTP code or a backup code. If TOTP was never enabled, the operator enrols first (QR code plus the secret in text, then the first code), sees the ten backup codes once, and then logs in again from the start; the first enrolment creates no session. One step-up dialog answers every `STEP_UP_REQUIRED` (Task 18's coordinator).

**Files:**
- Create: `v2/console/src/core/format.ts`, `v2/console/src/components/StatusPill.tsx`, `v2/console/src/components/AgeLabel.tsx`, `v2/console/src/components/ServerSvg.tsx`, `v2/console/src/login/LoginScreen.tsx`, `v2/console/src/login/StepUpDialog.tsx`
- Test: `v2/console/src/core/format.test.ts`, `v2/console/src/components/StatusPill.test.tsx`, `v2/console/src/components/AgeLabel.test.tsx`, `v2/console/src/components/ServerSvg.test.tsx`, `v2/console/src/login/LoginScreen.test.tsx`, `v2/console/src/login/StepUpDialog.test.tsx`

**Interfaces:**
- Consumes: `RPC`, `HttpSessionResponseSchema`, `HttpTotpEnableResponseSchema`, `type HttpSessionResponse`, `type DisplayTone` from `@jeeta/contracts` (plan 01a); `ApiClient`, `ApiError` (Task 18); `StepUpCoordinator`, `StepUpPrompt` (Task 18); the kit's `Button`, `Input`, `Field`, `Card*`, `Callout`, `Dialog*` (Task 17); `sessionResponse` (Task 19 fixtures).
- Produces: `DISPLAY_TIME_ZONE = 'Europe/Istanbul'`, `formatAge(ms)`, `formatClock(iso)`, `formatDateTime(iso)`; `<StatusPill tone stale? label? />`; `<AgeLabel ageMs />`; `<ServerSvg svg title className? />`, `sanitizeSvg(svg: string): ReactElement | null`; `type LoginApi = Pick<ApiClient, 'call'>`; `<LoginScreen api onSession notice? />`; `<StepUpDialog coordinator />`.

- [ ] **Step 1: Write the failing tests**

`v2/console/src/core/format.test.ts`:

```ts
import { describe, expect, it } from 'vitest';
import { formatAge, formatClock, formatDateTime } from './format';

describe('formats (Turkish, the operator time zone)', () => {
  it('formats a monitor age; nothing known is a dash', () => {
    expect([formatAge(0), formatAge(999), formatAge(4_200), formatAge(61_000), formatAge(120_000)]).toEqual(['0 sn', '0 sn', '4 sn', '1 dk 1 sn', '2 dk']);
    expect([formatAge(3_600_000), formatAge(5_460_000), formatAge(90_000_000)]).toEqual(['1 sa', '1 sa 31 dk', '1 gün 1 sa']);
    expect([formatAge(null), formatAge(undefined), formatAge(-1), formatAge(Number.NaN)]).toEqual(['—', '—', '—', '—']);
  });
  it('formats instants in Europe/Istanbul', () => {
    expect(formatClock('2026-10-02T12:00:05.000Z')).toBe('15:00:05');
    expect(formatDateTime('2026-10-02T12:00:05.000Z')).toBe('02.10.2026 15:00');
    expect([formatClock(null), formatClock('not a time')]).toEqual(['—', '—']);
  });
});
```

`v2/console/src/components/StatusPill.test.tsx`:

```tsx
import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/react';
import { StatusPill } from './StatusPill';

describe('StatusPill (spec §7.8: grey = unknown, never red; stale is said, not hidden)', () => {
  it('draws the monitor tone with its Turkish word', () => {
    render(<><StatusPill tone="green" /><StatusPill tone="yellow" /><StatusPill tone="red" /><StatusPill tone="grey" /></>);
    expect(screen.getByText('çalışıyor')).toHaveAttribute('data-tone', 'green');
    expect(screen.getByText('düştü').className).toContain('text-danger');
    const unknown = screen.getByText('bilinmiyor');
    expect(unknown.className).not.toContain('danger');
    expect(unknown).toHaveAttribute('data-tone', 'grey');
  });
  it('a stale value is grey and says so, whatever its last tone was', () => {
    render(<StatusPill tone="red" stale label="nats" />);
    const pill = screen.getByText('bayat · nats');
    expect(pill).toHaveAttribute('data-stale', 'true');
    expect(pill.className).not.toContain('danger');
  });
});
```

`v2/console/src/components/AgeLabel.test.tsx`:

```tsx
import { describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import { AgeLabel } from './AgeLabel';

describe('AgeLabel (spec §7.8: the monitor computes the age, the console draws it)', () => {
  it('draws the given age and starts no timer of its own', () => {
    vi.useFakeTimers();
    const { rerender } = render(<AgeLabel ageMs={3_000} />);
    expect(screen.getByText('3 sn')).toBeInTheDocument();
    expect(vi.getTimerCount()).toBe(0);
    vi.advanceTimersByTime(10_000);
    expect(screen.getByText('3 sn')).toBeInTheDocument();
    rerender(<AgeLabel ageMs={null} />);
    expect(screen.getByText('—')).toHaveAttribute('title', 'yaş bilinmiyor');
    vi.useRealTimers();
  });
});
```

`v2/console/src/components/ServerSvg.test.tsx`:

```tsx
import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/react';
import { ServerSvg } from './ServerSvg';

// The shape qrcode 1.5.4 emits for { type: 'svg', margin: 1 } (plan 02's QrcodeSvgRenderer).
const QR = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 43 43" shape-rendering="crispEdges"><path fill="#ffffff" d="M0 0h43v43H0z"/><path stroke="#000000" d="M1 1.5h7m2 0h2M1 2.5h1"/></svg>\n';

describe('ServerSvg (D41 under the CSP: no injected markup, no data: URL)', () => {
  it('rebuilds the QR code from allowed elements and attributes', () => {
    const { container } = render(<ServerSvg svg={QR} title="QR kodu" />);
    expect(screen.getByRole('img', { name: 'QR kodu' })).toBeInTheDocument();
    const paths = container.querySelectorAll('svg > path');
    expect(paths).toHaveLength(2);
    expect(paths[1]?.getAttribute('d')).toBe('M1 1.5h7m2 0h2M1 2.5h1');
    expect(container.querySelector('svg')?.getAttribute('viewBox')).toBe('0 0 43 43');
    expect(container.querySelector('svg')?.getAttribute('shape-rendering')).toBe('crispEdges');
  });
  it('drops scripts, handlers, links, foreign content and url() paint; refuses a non-SVG', () => {
    const evil = '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 4 4" onload="alert(1)">'
      + '<script>alert(1)</script><a xlink:href="javascript:alert(1)"><path d="M0 0h4"/></a>'
      + '<foreignObject><div>x</div></foreignObject><path fill="url(#p)" stroke="#000" d="M0 1h4" onclick="alert(1)"/></svg>';
    const { container } = render(<ServerSvg svg={evil} title="QR kodu" />);
    const html = new XMLSerializer().serializeToString(container);
    for (const bad of ['script', 'onload', 'onclick', 'href', 'foreignObject', 'url(', 'alert']) expect(html).not.toContain(bad);
    expect(container.querySelectorAll('path')).toHaveLength(1);
    render(<ServerSvg svg="<html><body>no</body></html>" title="QR kodu" />);
    expect(screen.getByText('QR kodu gösterilemiyor; aşağıdaki gizli anahtarı elle girin.')).toBeInTheDocument();
  });
});
```

`v2/console/src/login/LoginScreen.test.tsx`:

```tsx
import { describe, expect, it } from 'vitest';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { ApiError } from '../api/http-client';
import { sessionResponse } from '../test/fixtures';
import { LoginScreen, type LoginApi } from './LoginScreen';

const CHALLENGE = 'c'.repeat(43);
const loginReply = (next: 'TOTP' | 'TOTP_ENROLMENT') => ({ next, challengeToken: CHALLENGE, challengeExpiresAt: '2026-10-02T12:05:00.000Z' });
type Handler = (input: Record<string, unknown>) => unknown;

function fakeApi(handlers: Record<string, Handler>) {
  const calls: Array<{ subject: string; input: Record<string, unknown> }> = [];
  const api = {
    call: async (subject: string, input: Record<string, unknown>, schema: { parse(v: unknown): unknown }) => {
      calls.push({ subject, input });
      const handler = handlers[subject];
      if (handler === undefined) throw new Error(`unexpected ${subject}`);
      return schema.parse(await handler(input));
    },
  } as unknown as LoginApi;
  return { api, calls };
}

async function passwordStep(user: ReturnType<typeof userEvent.setup>) {
  await user.type(screen.getByLabelText('E-posta'), 'operator@example.com');
  await user.type(screen.getByLabelText('Parola'), 'a long test passphrase');
  await user.click(screen.getByRole('button', { name: 'Giriş yap' }));
}

describe('LoginScreen (spec §7.1)', () => {
  it('password, then the TOTP code: the session response is handed over', async () => {
    const user = userEvent.setup();
    const session = sessionResponse(Date.parse('2026-10-02T12:10:00.000Z'));
    const { api, calls } = fakeApi({ 'v2.auth.cmd.login': () => loginReply('TOTP'), 'v2.auth.cmd.complete-2fa': () => session });
    const got: unknown[] = [];
    render(<LoginScreen api={api} onSession={(r) => got.push(r)} />);
    await passwordStep(user);
    await user.type(await screen.findByLabelText('Doğrulama kodu'), '123456');
    await user.click(screen.getByRole('button', { name: 'Doğrula' }));
    await waitFor(() => expect(got).toEqual([session]));
    expect(calls.map((c) => c.subject)).toEqual(['v2.auth.cmd.login', 'v2.auth.cmd.complete-2fa']);
    expect(calls[1]?.input).toEqual({ method: 'TOTP', challengeToken: CHALLENGE, code: '123456' });
  });

  it('a backup code is normalised and sent as BACKUP_CODE; a refused code shows a sentence, not the code', async () => {
    const user = userEvent.setup();
    let first = true;
    const { api, calls } = fakeApi({
      'v2.auth.cmd.login': () => loginReply('TOTP'),
      'v2.auth.cmd.complete-2fa': () => {
        if (first) { first = false; throw new ApiError(401, 'AUTH_BACKUP_CODE_INVALID', undefined, null); }
        return sessionResponse(Date.parse('2026-10-02T12:10:00.000Z'));
      },
    });
    render(<LoginScreen api={api} onSession={() => undefined} />);
    await passwordStep(user);
    await user.click(await screen.findByRole('button', { name: 'Yedek kod kullan' }));
    await user.type(screen.getByLabelText('Yedek kod'), 'AB12-CD34 EF');
    await user.click(screen.getByRole('button', { name: 'Doğrula' }));
    expect(await screen.findByText('Yedek kod hatalı ya da daha önce kullanılmış.')).toBeInTheDocument();
    expect(screen.queryByText(/AUTH_BACKUP_CODE_INVALID/)).toBeNull();
    expect(calls[1]?.input).toEqual({ method: 'BACKUP_CODE', challengeToken: CHALLENGE, backupCode: 'ab12cd34ef' });
  });

  it('first login enrols: QR + secret, the first code, the backup codes once, then a fresh login', async () => {
    const user = userEvent.setup();
    const codes = Array.from({ length: 10 }, (_, i) => (0x1000000000 + i).toString(16));
    const { api, calls } = fakeApi({
      'v2.auth.cmd.login': () => loginReply('TOTP_ENROLMENT'),
      'v2.auth.cmd.totp-enrol': () => ({
        challengeToken: CHALLENGE, challengeExpiresAt: '2026-10-02T12:05:00.000Z', secretBase32: 'JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP',
        otpauthUri: 'otpauth://totp/Jeeta%20v2:operator?secret=JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP',
        qrSvg: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 4"><path stroke="#000000" d="M0 0.5h4"/></svg>',
      }),
      'v2.auth.cmd.totp-enable': () => ({ backupCodes: codes, revokedSessions: 0 }),
    });
    render(<LoginScreen api={api} onSession={() => undefined} />);
    await passwordStep(user);
    expect(await screen.findByRole('img', { name: 'İki adımlı doğrulama QR kodu' })).toBeInTheDocument();
    expect(screen.getByText('JBSW Y3DP EHPK 3PXP JBSW Y3DP EHPK 3PXP')).toBeInTheDocument();
    await user.type(screen.getByLabelText('Uygulamadaki ilk kod'), '654321');
    await user.click(screen.getByRole('button', { name: 'Doğrula ve etkinleştir' }));
    for (const c of codes) expect(await screen.findByText(c)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Kodları kaydettim' }));
    expect(await screen.findByText('İki adımlı doğrulama kuruldu. Şimdi parolanız ve uygulamadaki yeni kodla giriş yapın.')).toBeInTheDocument();
    expect(screen.queryByText(codes[0] ?? '')).toBeNull();
    expect(calls.map((c) => c.input['via'] ?? null)).toEqual([null, 'challenge', 'challenge']);
  });

  it('an expired challenge goes back to the password with the reason', async () => {
    const user = userEvent.setup();
    const { api } = fakeApi({
      'v2.auth.cmd.login': () => loginReply('TOTP'),
      'v2.auth.cmd.complete-2fa': () => { throw new ApiError(401, 'AUTH_CHALLENGE_EXPIRED', undefined, null); },
    });
    render(<LoginScreen api={api} onSession={() => undefined} />);
    await passwordStep(user);
    await user.type(await screen.findByLabelText('Doğrulama kodu'), '123456');
    await user.click(screen.getByRole('button', { name: 'Doğrula' }));
    expect(await screen.findByText('Giriş adımının süresi doldu; baştan giriş yapın.')).toBeInTheDocument();
    expect(screen.getByLabelText('E-posta')).toBeInTheDocument();
  });
});
```

`v2/console/src/login/StepUpDialog.test.tsx`:

```tsx
import { describe, expect, it } from 'vitest';
import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { ApiError } from '../api/http-client';
import { StepUpCoordinator } from '../api/step-up';
import { StepUpDialog } from './StepUpDialog';

function ask(coordinator: StepUpCoordinator): Promise<boolean> {
  let result: Promise<boolean> = Promise.resolve(false);
  act(() => { result = coordinator.request(); });
  return result;
}

describe('StepUpDialog (spec §7.1: a fresh TOTP, then the action is resent)', () => {
  it('opens on request; a wrong code keeps it open with the reason; a right one resolves true', async () => {
    const user = userEvent.setup();
    const sent: string[] = [];
    const coordinator = new StepUpCoordinator(async (code) => {
      sent.push(code);
      if (code === '000000') throw new ApiError(401, 'AUTH_TOTP_INVALID', undefined, null);
    });
    render(<StepUpDialog coordinator={coordinator} />);
    const result = ask(coordinator);
    await user.type(await screen.findByLabelText('Doğrulama kodu'), '000000');
    await user.click(screen.getByRole('button', { name: 'Doğrula' }));
    expect(await screen.findByText('Doğrulama kodu hatalı.')).toBeInTheDocument();
    await user.clear(screen.getByLabelText('Doğrulama kodu'));
    await user.type(screen.getByLabelText('Doğrulama kodu'), '123456');
    await user.click(screen.getByRole('button', { name: 'Doğrula' }));
    expect(await result).toBe(true);
    expect(sent).toEqual(['000000', '123456']);
    await waitFor(() => expect(screen.queryByLabelText('Doğrulama kodu')).toBeNull());
  });
  it('Vazgeç resolves false and sends nothing', async () => {
    const user = userEvent.setup();
    const coordinator = new StepUpCoordinator(() => Promise.reject(new Error('must not be called')));
    render(<StepUpDialog coordinator={coordinator} />);
    const result = ask(coordinator);
    await user.click(await screen.findByRole('button', { name: 'Vazgeç' }));
    expect(await result).toBe(false);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/console exec vitest run src/core/format.test.ts src/components src/login`
Expected: FAIL. The six new files report `Failed to resolve import` for `./format`, `./StatusPill`, `./AgeLabel`, `./ServerSvg`, `./LoginScreen` and `./StepUpDialog`. `SafeLink.test.tsx` still passes.

- [ ] **Step 3: Implement**

`v2/console/src/core/format.ts`:

```ts
/** The operator works in Türkiye (spec §7.8: one operator, Turkish). */
export const DISPLAY_TIME_ZONE = 'Europe/Istanbul';
const CLOCK = new Intl.DateTimeFormat('tr-TR', { hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false, timeZone: DISPLAY_TIME_ZONE });
const DATE_TIME = new Intl.DateTimeFormat('tr-TR', {
  day: '2-digit', month: '2-digit', year: 'numeric', hour: '2-digit', minute: '2-digit', hour12: false, timeZone: DISPLAY_TIME_ZONE,
});

/** A monitor-computed age as text; the console never computes an age (spec §7.8). */
export function formatAge(ms: number | null | undefined): string {
  if (ms === null || ms === undefined || !Number.isFinite(ms) || ms < 0) return '—';
  const s = Math.floor(ms / 1000);
  if (s < 60) return `${s} sn`;
  const m = Math.floor(s / 60);
  if (m < 60) return s % 60 === 0 ? `${m} dk` : `${m} dk ${s % 60} sn`;
  const h = Math.floor(m / 60);
  if (h < 24) return m % 60 === 0 ? `${h} sa` : `${h} sa ${m % 60} dk`;
  const d = Math.floor(h / 24);
  return h % 24 === 0 ? `${d} gün` : `${d} gün ${h % 24} sa`;
}

const instant = (iso: string | null | undefined): number | null => {
  if (typeof iso !== 'string') return null;
  const t = Date.parse(iso);
  return Number.isNaN(t) ? null : t;
};
export const formatClock = (iso: string | null | undefined): string => {
  const t = instant(iso);
  return t === null ? '—' : CLOCK.format(t);
};
export const formatDateTime = (iso: string | null | undefined): string => {
  const t = instant(iso);
  return t === null ? '—' : DATE_TIME.format(t).replace(',', '');
};
```

`v2/console/src/components/StatusPill.tsx`:

```tsx
import type { DisplayTone } from '@jeeta/contracts';
import { cn } from './ui/cn';

const TONE_CLASS: Record<DisplayTone, string> = {
  green: 'bg-success-subtle text-success',
  yellow: 'bg-warning-subtle text-warning',
  red: 'bg-danger-subtle text-danger',
  grey: 'bg-surface-muted text-muted-foreground',
};
const DOT_CLASS: Record<DisplayTone, string> = {
  green: 'bg-success', yellow: 'bg-warning', red: 'bg-danger', grey: 'bg-muted-foreground',
};
const TONE_WORD: Record<DisplayTone, string> = { green: 'çalışıyor', yellow: 'uyarı', red: 'düştü', grey: 'bilinmiyor' };

export interface StatusPillProps {
  /** The monitor's tone (spec §7.8: the console never computes one). */
  tone: DisplayTone;
  /** The stream is stale: drawn grey and labelled, never left looking live. */
  stale?: boolean;
  label?: string;
}

export function StatusPill({ tone, stale = false, label }: StatusPillProps) {
  const text = label ?? TONE_WORD[tone];
  return (
    <span
      data-tone={tone}
      data-stale={stale ? 'true' : undefined}
      className={cn(
        'inline-flex items-center gap-1.5 rounded-full px-2 py-0.5 text-caption font-medium',
        stale ? cn(TONE_CLASS.grey, 'opacity-70') : TONE_CLASS[tone],
      )}
    >
      <span aria-hidden="true" className={cn('h-2 w-2 shrink-0 rounded-full', stale ? DOT_CLASS.grey : DOT_CLASS[tone])} />
      {stale ? `bayat · ${text}` : text}
    </span>
  );
}
```

`v2/console/src/components/AgeLabel.tsx`:

```tsx
import { formatAge } from '../core/format';

/** Draws the monitor's age. No timer: every label moves on the monitor's 1 Hz tick, the one clock (spec §7.8). */
export function AgeLabel({ ageMs }: { ageMs: number | null | undefined }) {
  const known = typeof ageMs === 'number' && Number.isFinite(ageMs) && ageMs >= 0;
  return (
    <span className="tabular-nums" title={known ? undefined : 'yaş bilinmiyor'}>
      {formatAge(ageMs)}
    </span>
  );
}
```

`v2/console/src/components/ServerSvg.tsx`:

```tsx
import { createElement, useMemo, type ReactElement } from 'react';

const SVG_NS = 'http://www.w3.org/2000/svg';
const ELEMENTS: ReadonlySet<string> = new Set(['svg', 'g', 'path', 'rect']);
const NUMBER = /^[0-9]+(\.[0-9]+)?$/;
const COLOR = /^(#[0-9a-fA-F]{3,8}|none)$/;
/** SVG attribute → React prop, each with the only values it may carry. Nothing else survives. */
const ATTRIBUTES: Readonly<Record<string, { prop: string; re: RegExp }>> = {
  viewBox: { prop: 'viewBox', re: /^[-0-9.\s]{1,64}$/ },
  'shape-rendering': { prop: 'shapeRendering', re: /^(auto|crispEdges|geometricPrecision|optimizeSpeed)$/ },
  fill: { prop: 'fill', re: COLOR },
  stroke: { prop: 'stroke', re: COLOR },
  'stroke-width': { prop: 'strokeWidth', re: NUMBER },
  d: { prop: 'd', re: /^[MmLlHhVvCcSsQqTtAaZz0-9.,\s-]{1,40000}$/ },
  x: { prop: 'x', re: NUMBER },
  y: { prop: 'y', re: NUMBER },
  width: { prop: 'width', re: NUMBER },
  height: { prop: 'height', re: NUMBER },
};

function rebuild(node: Element, key: number, root: boolean): ReactElement | null {
  if (node.namespaceURI !== SVG_NS || !ELEMENTS.has(node.localName)) return null;
  const props: Record<string, string | number> = { key };
  for (const attr of Array.from(node.attributes)) {
    if (attr.namespaceURI !== null) continue;
    const rule = ATTRIBUTES[attr.name];
    if (rule !== undefined && rule.re.test(attr.value)) props[rule.prop] = attr.value;
  }
  if (root) props['className'] = 'h-full w-full';
  const children = Array.from(node.children)
    .map((child, i) => rebuild(child, i, false))
    .filter((c): c is ReactElement => c !== null);
  return createElement(node.localName, props, ...children);
}

/** Parses an SVG document and returns it rebuilt from the allow-list, or null when it is not an SVG. */
export function sanitizeSvg(svg: string): ReactElement | null {
  if (svg.length > 200_000) return null;
  const doc = new DOMParser().parseFromString(svg, 'image/svg+xml');
  const root = doc.documentElement;
  if (doc.getElementsByTagName('parsererror').length > 0 || root.localName !== 'svg') return null;
  return rebuild(root, 0, true);
}

export interface ServerSvgProps {
  svg: string;
  title: string;
  className?: string;
}

/** A server-rendered SVG (auth's QR code, D41), rebuilt as React elements: no markup injection, no data: URL (the CSP forbids it). */
export function ServerSvg({ svg, title, className }: ServerSvgProps) {
  const tree = useMemo(() => sanitizeSvg(svg), [svg]);
  if (tree === null) return <p className="text-sm text-muted-foreground">{title} gösterilemiyor; aşağıdaki gizli anahtarı elle girin.</p>;
  return (
    <div role="img" aria-label={title} className={className}>
      {tree}
    </div>
  );
}
```

`v2/console/src/login/LoginScreen.tsx`:

```tsx
import { useState, type FormEvent } from 'react';
import { HttpSessionResponseSchema, HttpTotpEnableResponseSchema, RPC, type HttpSessionResponse } from '@jeeta/contracts';
import { ApiError, type ApiClient } from '../api/http-client';
import { ServerSvg } from '../components/ServerSvg';
import { Button, Callout, Card, CardContent, CardDescription, CardHeader, CardTitle, Field, Input } from '../components/ui';

export type LoginApi = Pick<ApiClient, 'call'>;
type Enrolment = { challengeToken: string; secretBase32: string; qrSvg: string };
type Step =
  | { kind: 'password' }
  | { kind: 'code'; challengeToken: string; method: 'TOTP' | 'BACKUP_CODE' }
  | { kind: 'enrol'; enrolment: Enrolment }
  | { kind: 'backup-codes'; codes: ReadonlyArray<string> };

const RESTART_CODES: ReadonlySet<string> = new Set(['AUTH_CHALLENGE_EXPIRED', 'AUTH_CHALLENGE_INVALID']);
const UNEXPECTED = 'Beklenmeyen bir hata oluştu.';
const ENROLLED = 'İki adımlı doğrulama kuruldu. Şimdi parolanız ve uygulamadaki yeni kodla giriş yapın.';
const messageOf = (e: unknown): string => (e instanceof ApiError ? e.message : UNEXPECTED);
const groupSecret = (s: string): string => s.replace(/(.{4})/g, '$1 ').trim();
const normaliseBackup = (s: string): string => s.replace(/[\s-]/g, '').toLowerCase();

export interface LoginScreenProps {
  api: LoginApi;
  onSession: (r: HttpSessionResponse) => void;
  /** Shown above the form, e.g. why the session ended (password or TOTP changed). */
  notice?: string | null;
}

/** Spec §7.1: password → TOTP (or a backup code); a first login enrols and then logs in again. */
export function LoginScreen({ api, onSession, notice: initialNotice = null }: LoginScreenProps) {
  const [step, setStep] = useState<Step>({ kind: 'password' });
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [code, setCode] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(initialNotice);
  const [busy, setBusy] = useState(false);

  const restart = (message: string | null, info: string | null): void => {
    setStep({ kind: 'password' });
    setPassword('');
    setCode('');
    setError(message);
    setNotice(info);
  };

  const run = async (work: () => Promise<void>): Promise<void> => {
    setBusy(true);
    setError(null);
    try {
      await work();
    } catch (e) {
      if (e instanceof ApiError && RESTART_CODES.has(e.code)) restart(e.message, null);
      else setError(messageOf(e));
    } finally {
      setBusy(false);
    }
  };

  const submitPassword = (ev: FormEvent): void => {
    ev.preventDefault();
    void run(async () => {
      const r = await api.call('v2.auth.cmd.login', { email: email.trim(), password }, RPC['v2.auth.cmd.login'].response);
      setPassword('');
      setNotice(null);
      if (r.next === 'TOTP') {
        setStep({ kind: 'code', challengeToken: r.challengeToken, method: 'TOTP' });
        return;
      }
      const e = await api.call('v2.auth.cmd.totp-enrol', { via: 'challenge', challengeToken: r.challengeToken }, RPC['v2.auth.cmd.totp-enrol'].response);
      setStep({ kind: 'enrol', enrolment: { challengeToken: e.challengeToken, secretBase32: e.secretBase32, qrSvg: e.qrSvg } });
    });
  };

  const submitCode = (ev: FormEvent, s: Extract<Step, { kind: 'code' }>): void => {
    ev.preventDefault();
    if (s.method === 'TOTP' && !/^\d{6}$/.test(code)) return setError('Uygulamadaki 6 haneli kodu girin.');
    const backupCode = normaliseBackup(code);
    if (s.method === 'BACKUP_CODE' && !/^[0-9a-f]{10}$/.test(backupCode)) return setError('10 karakterlik yedek kodu girin.');
    void run(async () => {
      const r = s.method === 'TOTP'
        ? await api.call('v2.auth.cmd.complete-2fa', { method: 'TOTP', challengeToken: s.challengeToken, code }, HttpSessionResponseSchema)
        : await api.call('v2.auth.cmd.complete-2fa', { method: 'BACKUP_CODE', challengeToken: s.challengeToken, backupCode }, HttpSessionResponseSchema);
      onSession(r);
    });
  };

  const submitEnrolment = (ev: FormEvent, e: Enrolment): void => {
    ev.preventDefault();
    if (!/^\d{6}$/.test(code)) return setError('Uygulamadaki 6 haneli kodu girin.');
    void run(async () => {
      const r = await api.call('v2.auth.cmd.totp-enable', { via: 'challenge', challengeToken: e.challengeToken, code }, HttpTotpEnableResponseSchema);
      setCode('');
      setStep({ kind: 'backup-codes', codes: r.backupCodes });
    });
  };

  return (
    <main className="flex min-h-screen items-center justify-center bg-background p-4 font-sans text-foreground">
      <Card className="w-full max-w-md">
        <CardHeader>
          <CardTitle>Jeeta v2 konsol</CardTitle>
          <CardDescription>Operatör girişi</CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-4">
          {notice !== null && <Callout tone="success">{notice}</Callout>}
          {error !== null && <Callout tone="danger">{error}</Callout>}

          {step.kind === 'password' && (
            <form className="flex flex-col gap-4" onSubmit={submitPassword}>
              <Field label="E-posta">
                {({ id }) => <Input id={id} type="email" autoComplete="username" value={email} onChange={(e) => setEmail(e.target.value)} required />}
              </Field>
              <Field label="Parola">
                {({ id }) => <Input id={id} type="password" autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} required />}
              </Field>
              <Button type="submit" loading={busy}>Giriş yap</Button>
            </form>
          )}

          {step.kind === 'code' && (
            <form className="flex flex-col gap-4" onSubmit={(ev) => submitCode(ev, step)}>
              <Field
                label={step.method === 'TOTP' ? 'Doğrulama kodu' : 'Yedek kod'}
                hint={step.method === 'TOTP' ? 'Doğrulama uygulamasındaki 6 haneli kod.' : 'Her yedek kod yalnız bir kez kullanılabilir.'}
              >
                {({ id, describedBy }) => (
                  <Input id={id} aria-describedby={describedBy} inputMode={step.method === 'TOTP' ? 'numeric' : 'text'}
                    autoComplete="one-time-code" value={code} onChange={(e) => setCode(e.target.value)} autoFocus />
                )}
              </Field>
              <Button type="submit" loading={busy}>Doğrula</Button>
              <Button type="button" variant="ghost" onClick={() => { setCode(''); setError(null); setStep({ ...step, method: step.method === 'TOTP' ? 'BACKUP_CODE' : 'TOTP' }); }}>
                {step.method === 'TOTP' ? 'Yedek kod kullan' : 'Uygulama kodu kullan'}
              </Button>
            </form>
          )}

          {step.kind === 'enrol' && (
            <form className="flex flex-col gap-4" onSubmit={(ev) => submitEnrolment(ev, step.enrolment)}>
              <p className="text-sm">İki adımlı doğrulamayı kurun: doğrulama uygulamanızla QR kodunu okutun ya da gizli anahtarı elle girin.</p>
              <ServerSvg svg={step.enrolment.qrSvg} title="İki adımlı doğrulama QR kodu" className="mx-auto h-48 w-48 bg-white p-2" />
              <p className="text-center font-mono text-sm tracking-wide">{groupSecret(step.enrolment.secretBase32)}</p>
              <Field label="Uygulamadaki ilk kod">
                {({ id }) => <Input id={id} inputMode="numeric" autoComplete="one-time-code" value={code} onChange={(e) => setCode(e.target.value)} />}
              </Field>
              <Button type="submit" loading={busy}>Doğrula ve etkinleştir</Button>
            </form>
          )}

          {step.kind === 'backup-codes' && (
            <div className="flex flex-col gap-4">
              <Callout tone="warning" title="Yedek kodlar yalnız bir kez gösterilir">
                Kodları güvenli bir yere kaydedin. Her biri bir kez, telefonunuz yanınızda değilken giriş için kullanılabilir.
              </Callout>
              <ul className="grid grid-cols-2 gap-2 font-mono text-sm">
                {step.codes.map((c) => <li key={c}>{c}</li>)}
              </ul>
              <Button type="button" onClick={() => restart(null, ENROLLED)}>Kodları kaydettim</Button>
            </div>
          )}
        </CardContent>
      </Card>
    </main>
  );
}
```

`v2/console/src/login/StepUpDialog.tsx`:

```tsx
import { useEffect, useState, type FormEvent } from 'react';
import { ApiError } from '../api/http-client';
import type { StepUpCoordinator, StepUpPrompt } from '../api/step-up';
import { Button, Callout, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, Field, Input } from '../components/ui';

/** Spec §7.1: a step-up-flagged action asks for a fresh TOTP (valid 300 s), then the same request is resent. */
export function StepUpDialog({ coordinator }: { coordinator: StepUpCoordinator }) {
  const [prompt, setPrompt] = useState<StepUpPrompt | null>(null);
  const [code, setCode] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => coordinator.onRequest((p) => {
    setPrompt(p);
    setCode('');
    setError(null);
  }), [coordinator]);

  const submit = (ev: FormEvent): void => {
    ev.preventDefault();
    if (prompt === null) return;
    if (!/^\d{6}$/.test(code)) {
      setError('Uygulamadaki 6 haneli kodu girin.');
      return;
    }
    setBusy(true);
    setError(null);
    prompt.submit(code)
      .catch((e: unknown) => setError(e instanceof ApiError ? e.message : 'Beklenmeyen bir hata oluştu.'))
      .finally(() => setBusy(false));
  };

  return (
    <Dialog open={prompt !== null} onOpenChange={(open) => { if (!open) prompt?.cancel(); }}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Doğrulama gerekiyor</DialogTitle>
          <DialogDescription>Bu işlem için doğrulama uygulamanızdaki 6 haneli kodu girin. Kod 5 dakika boyunca başka onaylı işlemler için de geçerli sayılır.</DialogDescription>
        </DialogHeader>
        <form className="flex flex-col gap-4" onSubmit={submit}>
          {error !== null && <Callout tone="danger">{error}</Callout>}
          <Field label="Doğrulama kodu">
            {({ id }) => <Input id={id} inputMode="numeric" autoComplete="one-time-code" value={code} onChange={(e) => setCode(e.target.value)} autoFocus />}
          </Field>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => prompt?.cancel()}>Vazgeç</Button>
            <Button type="submit" loading={busy}>Doğrula</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/console typecheck && pnpm --filter @jeeta/console exec vitest run src/core/format.test.ts src/components src/login`
Expected: PASS: `Test Files  7 passed (7)`, `Tests  15 passed (15)` (with Task 17's `SafeLink.test.tsx`, 2 tests).

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/console/src/core/format.ts v2/console/src/core/format.test.ts v2/console/src/components v2/console/src/login
git commit -m "feat(v2-console): add the status pill, age label, sanitised server SVG, login with enrolment and the step-up dialog"
cd v2
```

### Task 21: Canlı pano, the live board (spec §7.8, §9; Review Focus 4)

The board draws `MonitorSnapshot` from the live store. It shows every ring with the monitor's tone, age and last change; the restart counts; the TCP port table; the phone; the latest probe runs and hop durations; the open incidents; the dead letters; and the "gönderimler durduruldu" and "AI devre dışı" indicators. It offers these actions: acknowledge an incident, maintenance mode, run a probe now, test an alert, redrive a dead letter. The global stop button is plan 09's (roadmap). Rules:

- A code is never printed raw (spec §6.4, §7.8 "Neden kodları ham basılmaz"): check and port `detail` codes, incident recovery steps and dead-letter errors go through the label tables of `labels.ts`; an unknown detail code is shown as "tanınmayan ayrıntı kodu", with the code only in a `data-code` attribute.
- "AI devre dışı" is not only the operator's switch (spec §7.4: "Pano, taşıma probu yeşilken bile 'AI devre dışı' der"). The AI pill reads `control.aiMode` **and** the snapshot check `agent.llm` (contracts §6.6 catalog: `down` while the breaker is open; `unknown` before the first call or without an API key). `aiMode` `null` → grey "AI durumu bilinmiyor"; `OFF` → red "AI devre dışı"; `RESTORE_HOLD` → yellow "AI yeniden açılmayı bekliyor"; `ON` with `agent.llm` `down` → red "AI devre dışı (model sağlayıcısına ulaşılamıyor)"; `ON` with `agent.llm` `unknown` or absent → grey "AI durumu bilinmiyor"; `ON` with `agent.llm` `up` → green "AI açık".
- A tone is never computed. Rows with a `tone` field draw it. Rows that carry only a `CheckState` (ports, probes) map `up/down/unknown` to `green/red/grey`, the base of the monitor's own rule (contracts §6.6 "Tone"); `yellow` stays the monitor's alone (spec problem 9).
- A stale stream turns every pill grey with "bayat" and shows "Bağlantı koptu; gösterilen değerler HH:MM:SS itibarıyla bayat." with the monitor's time of the last snapshot. Nothing on the board freezes silently.
- While read-only (snapshot `readOnly` or the session's read-only state), every action is disabled and the banner explains why. Every other action is disabled while one runs, so a double click never sends two.
- A maintenance window starts at the monitor's own `at` (contracts §6.6: start within [now − 1 min, now + 24 h]), never the browser's clock. Only non-P1 checks are offered (`MONITOR_INVALID_WINDOW` otherwise). A window over one hour goes through the client's step-up path (Task 18).

**Files:**
- Create: `v2/console/src/core/state-tone.ts`, `v2/console/src/board/labels.ts`, `v2/console/src/board/use-action.ts`, `v2/console/src/board/panels.tsx`, `v2/console/src/board/MaintenancePanel.tsx`, `v2/console/src/board/BoardScreen.tsx`
- Test: `v2/console/src/core/state-tone.test.ts`, `v2/console/src/board/BoardScreen.test.tsx`

**Interfaces:**
- Consumes: `RPC`, `type MonitorSnapshot`, `type CheckView`, `type IncidentView`, `type CheckState`, `type DisplayTone`, `type ServiceName`, `type AlertDeliveryChannel` from `@jeeta/contracts` (plan 01a); `ApiClient`, `ApiError`, `SessionState` (Task 18); `LiveState`, `StreamStatus` (Task 19); `StatusPill`, `AgeLabel`, `formatClock`, `formatDateTime` (Task 20); kit `Button`, `Callout`, `Card*`, `Table`, `THead`, `TBody`, `TR`, `TH`, `TD`, `Input`, `Field`, `cn` (Task 17); from plan 03 (03-A12, contracts §6.6(c)) the `monitor.alert-channel:EMAIL` detail codes `INDEPENDENCE_UNCHECKED` (`unknown`, the business mailbox not yet read) and `MONITOR_NOT_INDEPENDENT` (`down`, same provider), named in `CHECK_DETAIL_LABEL`.
- Produces: `toneOfState(state: CheckState): DisplayTone`; `type BoardApi = Pick<ApiClient, 'call'>`; `<BoardScreen live stream session api />`; `useAction(): { busy: string | null; result: ActionResult | null; run(key, work): Promise<void> }`.

- [ ] **Step 1: Write the failing tests**

`v2/console/src/core/state-tone.test.ts`:

```ts
import { describe, expect, it } from 'vitest';
import { toneOfState } from './state-tone';

describe('toneOfState (contracts §6.6 Tone, for rows that carry only a state)', () => {
  it('up green, down red, unknown grey: unknown is never red', () => {
    expect([toneOfState('up'), toneOfState('down'), toneOfState('unknown')]).toEqual(['green', 'red', 'grey']);
  });
});
```

`v2/console/src/board/BoardScreen.test.tsx`:

```tsx
import { describe, expect, it } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { EMPTY_LIVE_STATE, type LiveState } from '../stream/live-store';
import type { StreamStatus } from '../stream/stream-client';
import {
  T0, activeSession, checkView, dlqView, healthSnapshot, incidentView, portView, probeStatusView, serviceView,
} from '../test/fixtures';
import { BoardScreen, type BoardApi } from './BoardScreen';
import { detailText } from './labels';

const RUN_ID = '01900000-0000-7000-8000-00000000a001';
const WINDOW_ID = '01900000-0000-7000-8000-00000000d001';
const SESSION = activeSession(Date.parse(T0) + 600_000);
const LIVE: StreamStatus = { kind: 'live' };

function liveWith(over: Parameters<typeof healthSnapshot>[0] = {}, state: Partial<LiveState> = {}): LiveState {
  const health = healthSnapshot({
    overall: 'red',
    services: [serviceView('auth', { restarts5m: 2, restarts10m: 3, lastBeatAgeMs: 1_400 })],
    checks: [
      checkView({ id: 'monitor.heartbeat:auth', tone: 'green' }),
      checkView({ id: 'auth.db', state: 'down', tone: 'red', ageMs: 7_000, detail: 'STALE_SAMPLE' }),
      checkView({ id: 'mail.imap', severity: 'P2', state: 'unknown', tone: 'grey', ageMs: null, detail: 'SOME_FUTURE_CODE' }),
    ],
    ports: [portView({ name: 'nats', hostPort: 4222, state: 'unknown' })],
    incidents: [incidentView({ recoveries: [{ at: T0, action: 'RESTART_WATCHER', outcome: 'RATE_LIMITED', errorCode: null }] })],
    probes: [probeStatusView()],
    dlq: { unredriven: 1, unredrivenP1: 0, recent: [dlqView()] },
    ...over,
  });
  return { ...EMPTY_LIVE_STATE, bootId: 'kq1', health: { at: health.at, value: health }, healthReceivedAtMs: 1, ...state };
}

function fakeApi(replies: Record<string, unknown>) {
  const calls: Array<{ subject: string; input: Record<string, unknown> }> = [];
  const api = {
    call: async (subject: string, input: Record<string, unknown>, schema: { parse(v: unknown): unknown }) => {
      calls.push({ subject, input });
      if (!(subject in replies)) throw new Error(`unexpected ${subject}`);
      return schema.parse(replies[subject]);
    },
  } as unknown as BoardApi;
  return { api, calls };
}

describe('BoardScreen (spec §7.8)', () => {
  it('draws the monitor tones and ages; unknown is grey and never red; a port without a tone maps its state', () => {
    render(<BoardScreen live={liveWith()} stream={LIVE} session={SESSION} api={fakeApi({}).api} />);
    const checks = screen.getByRole('region', { name: 'Denetimler' });
    const dbRow = within(checks).getByText('auth.db').closest('tr') as HTMLElement;
    expect(within(dbRow).getByText('düştü')).toHaveAttribute('data-tone', 'red');
    expect(within(dbRow).getByText('7 sn')).toBeInTheDocument();
    expect(within(dbRow).getByText('son ölçüm bayat; değerine güvenilmiyor')).toBeInTheDocument();   // a code becomes a sentence
    expect(within(dbRow).queryByText('STALE_SAMPLE')).toBeNull();
    const imapRow = within(checks).getByText('mail.imap').closest('tr') as HTMLElement;
    expect(within(imapRow).getByText('tanınmayan ayrıntı kodu')).toBeInTheDocument();
    // monitor.alert-channel:EMAIL details (plan 03 03-A12) are named, not shown raw
    expect(detailText('INDEPENDENCE_UNCHECKED')).toBe('iş posta kutusundan bağımsızlığı henüz denetlenemedi (posta servisi yanıt verince denetlenir)');
    expect(detailText('MONITOR_NOT_INDEPENDENT')).toBe('alarm e-postası iş posta kutusuyla aynı sağlayıcıda; başka bir sağlayıcı seçin');
    expect(screen.queryByText(/SOME_FUTURE_CODE|RESTART_WATCHER|RATE_LIMITED/)).toBeNull();
    expect(screen.getByText('IMAP izleyicisini yeniden kur: saatlik sınır doldu')).toBeInTheDocument();
    const unknown = within(imapRow).getByText('bilinmiyor');
    expect(unknown).toHaveAttribute('data-tone', 'grey');
    expect(unknown.className).not.toContain('danger');
    const natsRow = screen.getByText('nats').closest('tr') as HTMLElement;
    expect(within(natsRow).getByText('bilinmiyor')).toHaveAttribute('data-tone', 'grey');
    const authRow = screen.getByText('Kimlik (auth)').closest('tr') as HTMLElement;
    expect(within(authRow).getByText('çalışıyor')).toHaveAttribute('data-tone', 'green');
    expect(within(authRow).getByText('2 / 3')).toBeInTheDocument();
    expect(within(authRow).getByText('1 sn')).toBeInTheDocument();
    expect(screen.getByText('Telefon durumu bilinmiyor.')).toBeInTheDocument();
  });

  it('a stale stream says since when (monitor time) and greys every pill', () => {
    render(<BoardScreen live={liveWith()} stream={{ kind: 'stale', sinceMs: 1 }} session={SESSION} api={fakeApi({}).api} />);
    expect(screen.getByText('Bağlantı koptu; gösterilen değerler 15:00:00 itibarıyla bayat.')).toBeInTheDocument();
    const pills = document.querySelectorAll('[data-tone]');
    expect(pills.length).toBeGreaterThan(4);
    for (const p of Array.from(pills)) expect(p).toHaveAttribute('data-stale', 'true');
    expect(screen.queryByText('düştü')).toBeNull();
  });

  it('read-only: the banner explains, and no action can be sent', () => {
    const live = liveWith({}, { readOnly: true });
    render(<BoardScreen live={live} stream={LIVE} session={{ kind: 'read-only', readOnlyUntil: '2026-10-02T13:00:00.000Z' }} api={fakeApi({}).api} />);
    expect(screen.getByText(/Salt-okunur kip/)).toHaveTextContent('16:00:00');
    for (const name of ['Onayla', 'Yeniden sür', 'Şimdi çalıştır', 'Telegram ile dene']) {
      expect(screen.getByRole('button', { name })).toBeDisabled();
    }
  });

  it('shows halted sends and AI off; unknown control is said, not guessed', () => {
    const { unmount } = render(<BoardScreen live={liveWith({ control: { sendsHalted: true, aiMode: 'OFF', metaRiskAccepted: true, readAgeMs: 500 } })} stream={LIVE} session={SESSION} api={fakeApi({}).api} />);
    expect(screen.getByText('Gönderimler durduruldu')).toHaveAttribute('data-tone', 'red');
    expect(screen.getByText('AI devre dışı')).toHaveAttribute('data-tone', 'red');
    unmount();
    render(<BoardScreen live={liveWith({ control: { sendsHalted: null, aiMode: null, metaRiskAccepted: null, readAgeMs: null } })} stream={LIVE} session={SESSION} api={fakeApi({}).api} />);
    expect(screen.getByText('Gönderim durumu bilinmiyor')).toHaveAttribute('data-tone', 'grey');
    expect(screen.getByText('AI durumu bilinmiyor')).toHaveAttribute('data-tone', 'grey');
  });

  it('AI on but the model provider unreachable says "AI devre dışı" even while the e-mail probe is green (spec §7.4)', () => {
    const llm = (state: 'up' | 'down' | 'unknown') => checkView({
      id: 'agent.llm', tier: 'K2', rule: 'K2', severity: 'P2', state, tone: state === 'up' ? 'green' : state === 'down' ? 'red' : 'grey',
    });
    const on = { sendsHalted: false, aiMode: 'ON' as const, metaRiskAccepted: true, readAgeMs: 500 };
    const { unmount } = render(<BoardScreen live={liveWith({ control: on, checks: [llm('down')], probes: [probeStatusView({ state: 'up' })] })} stream={LIVE} session={SESSION} api={fakeApi({}).api} />);
    expect(screen.getByText('AI devre dışı (model sağlayıcısına ulaşılamıyor)')).toHaveAttribute('data-tone', 'red');
    expect(screen.queryByText('AI açık')).toBeNull();
    unmount();
    const second = render(<BoardScreen live={liveWith({ control: on, checks: [llm('unknown')] })} stream={LIVE} session={SESSION} api={fakeApi({}).api} />);
    expect(screen.getByText('AI durumu bilinmiyor')).toHaveAttribute('data-tone', 'grey');
    second.unmount();
    render(<BoardScreen live={liveWith({ control: on, checks: [llm('up')] })} stream={LIVE} session={SESSION} api={fakeApi({}).api} />);
    expect(screen.getByText('AI açık')).toHaveAttribute('data-tone', 'green');
  });

  it('ack, redrive, run probe and test alert each send exactly their command and report the result', async () => {
    const user = userEvent.setup();
    const { api, calls } = fakeApi({
      'v2.monitor.cmd.ack-incident': incidentView({ state: 'ACKED', ackedAt: T0, ackSource: 'CONSOLE' }),
      'v2.monitor.cmd.dlq-redrive': { outcome: 'REDRIVEN', errorCode: null, detailCode: null },
      'v2.monitor.cmd.run-probe': { runIds: [RUN_ID], firstStartsAt: T0 },
      'v2.monitor.cmd.test-alert': {
        id: RUN_ID, incidentId: null, conversationId: null, kind: 'TEST', channel: 'TELEGRAM', severity: null, status: 'FAILED',
        suppressedReason: null, reasonCode: 'TEST', errorCode: 'COMMON_TIMEOUT', durationMs: 10_000, createdAt: T0,
      },
    });
    render(<BoardScreen live={liveWith()} stream={LIVE} session={SESSION} api={api} />);
    await user.click(screen.getByRole('button', { name: 'Onayla' }));
    expect(await screen.findByText('INC-0001 onaylandı.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Yeniden sür' }));
    expect(await screen.findByText('Ölü mektup: yeniden sürüldü.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Şimdi çalıştır' }));
    expect(await screen.findByText('E-posta (taşıma) probu başlatıldı: 15:00:00.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Telegram ile dene' }));
    expect(await screen.findByText('Telegram denemesi gönderilemedi: İşlemin sonucu bilinmiyor; aynı işlemi yeniden deneyebilirsiniz, iki kez yapılmaz.')).toBeInTheDocument();
    expect(calls).toEqual([
      { subject: 'v2.monitor.cmd.ack-incident', input: { incidentId: '01900000-0000-7000-8000-00000000f001', note: null } },
      { subject: 'v2.monitor.cmd.dlq-redrive', input: { consumer: 'mail--conversation', stream: 'V2_CONVERSATION', seq: 42 } },
      { subject: 'v2.monitor.cmd.run-probe', input: { kind: 'EMAIL', depth: 'transport', count: 1 } },
      { subject: 'v2.monitor.cmd.test-alert', input: { channel: 'TELEGRAM' } },
    ]);
  });

  it('maintenance offers only non-P1 checks and starts at the monitor time', async () => {
    const user = userEvent.setup();
    const window = { id: WINDOW_ID, checkIds: ['mail.imap'], startsAt: T0, endsAt: '2026-10-02T14:00:00.000Z', reason: 'IMAP sağlayıcı bakımı', createdBy: { kind: 'operator', id: SESSION.kind === 'active' ? SESSION.operator.id : '', stepUpAt: 0 }, cancelledAt: null };
    const { api, calls } = fakeApi({ 'v2.monitor.cmd.set-maintenance': { window } });
    render(<BoardScreen live={liveWith()} stream={LIVE} session={SESSION} api={api} />);
    const panel = screen.getByRole('region', { name: 'Bakım modu' });
    expect(within(panel).queryByLabelText('auth.db')).toBeNull();
    await user.click(within(panel).getByLabelText('mail.imap'));
    await user.selectOptions(within(panel).getByLabelText('Süre'), '120');
    await user.type(within(panel).getByLabelText('Neden'), 'IMAP sağlayıcı bakımı');
    await user.click(within(panel).getByRole('button', { name: 'Bakımı başlat' }));
    await waitFor(() => expect(calls).toHaveLength(1));
    expect(calls[0]).toEqual({
      subject: 'v2.monitor.cmd.set-maintenance',
      input: { action: 'create', checkIds: ['mail.imap'], startsAt: T0, endsAt: '2026-10-02T14:00:00.000Z', reason: 'IMAP sağlayıcı bakımı' },
    });
    expect(await screen.findByText('Bakım penceresi kaydedildi: 15:00 – 17:00.')).toBeInTheDocument();
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/console exec vitest run src/core/state-tone.test.ts src/board`
Expected: FAIL: `Failed to resolve import "./state-tone"` and `Failed to resolve import "./BoardScreen"`.

- [ ] **Step 3: Implement**

`v2/console/src/core/state-tone.ts`:

```ts
import type { CheckState, DisplayTone } from '@jeeta/contracts';

/** For views that carry a CheckState but no tone (PortView, ProbeStatusView): the base of the monitor's tone rule
 *  (contracts §6.6 "Tone"). Yellow needs staleness or a bad streak, which only the monitor knows, so it never appears here. */
const TONES: Readonly<Record<CheckState, DisplayTone>> = { up: 'green', down: 'red', unknown: 'grey' };
export const toneOfState = (state: CheckState): DisplayTone => TONES[state];
```

`v2/console/src/board/labels.ts`:

```ts
import type { AlertDeliveryChannel, CheckView, DeviceMode, DeviceState, IncidentView, MonitorSnapshot, ServiceName } from '@jeeta/contracts';

type ProbeStatusView = MonitorSnapshot['probes'][number];
type DlqView = MonitorSnapshot['dlq']['recent'][number];
type RedriveOutcome = NonNullable<DlqView['redrive']>['outcome'];

export const SERVICE_LABEL: Readonly<Record<ServiceName, string>> = {
  auth: 'Kimlik (auth)', mail: 'Posta (mail)', conversation: 'Konuşma', agent: 'AI ajanı', phone: 'Telefon', monitor: 'Monitör', gateway: 'Ağ geçidi',
};
export const SUPPRESSED_LABEL: Readonly<Record<NonNullable<CheckView['suppressedBy']>, string>> = {
  DEPENDENCY: 'bağlı olduğu halka düştü', WARMUP: 'monitör ısınıyor', MAINTENANCE: 'bakımda',
};
export const INCIDENT_STATE_LABEL: Readonly<Record<IncidentView['state'], string>> = { OPEN: 'açık', ACKED: 'onaylandı', RESOLVED: 'çözüldü' };
export const DEVICE_STATE_LABEL: Readonly<Record<DeviceState, string>> = {
  absent: 'bağlı değil', unauthorized: 'USB hata ayıklama izni yok', offline: 'çevrimdışı', online: 'bağlı', ready: 'hazır',
};
export const DEVICE_MODE_LABEL: Readonly<Record<DeviceMode, string>> = { AUTO: 'otomatik', PAUSED: 'duraklatıldı' };
export const PROBE_KIND_LABEL: Readonly<Record<ProbeStatusView['kind'], string>> = { EMAIL: 'E-posta', WHATSAPP: 'WhatsApp', INSTAGRAM: 'Instagram' };
export const PROBE_DEPTH_LABEL: Readonly<Record<ProbeStatusView['depth'], string>> = { transport: 'taşıma', full: 'tam tur' };
export const PROBE_PAUSE_LABEL: Readonly<Record<NonNullable<ProbeStatusView['pausedReason']>, string>> = {
  SENDS_HALTED: 'gönderimler durduruldu', AI_OFF: 'AI kapalı', CONTROL_UNKNOWN: 'denetim durumu bilinmiyor', ACCOUNT_AI_OFF: 'hesabın AI’ı kapalı',
  META_RISK_NOT_ACCEPTED: 'Meta riski kabul edilmedi', NOT_CONFIGURED: 'kurulmadı', BUDGET: 'günlük bütçe doldu',
  MONITOR_DB_DOWN: 'monitör veritabanına ulaşılamıyor', WARMUP: 'monitör ısınıyor',
};
export const PROBE_RUN_LABEL: Readonly<Record<NonNullable<ProbeStatusView['lastRun']>['state'], string>> = {
  RUNNING: 'sürüyor', PASSED: 'geçti', FAILED: 'başarısız', DEFERRED: 'ertelendi', ABORTED: 'yarıda kesildi',
};
export const DLQ_ERROR_LABEL: Readonly<Record<DlqView['errorCode'], string>> = {
  SCHEMA_INVALID: 'şema geçersiz', UNKNOWN_TYPE: 'bilinmeyen olay türü', TENANT_MISMATCH: 'kiracı uyuşmuyor', PERMANENT: 'kalıcı hata',
  MAX_DELIVER: '20 deneme başarısız', MAX_DELIVERIES: 'teslim sınırı aşıldı',
};
export const REDRIVE_LABEL: Readonly<Record<RedriveOutcome, string>> = {
  REDRIVEN: 'yeniden sürüldü', ALREADY_PROCESSED: 'zaten işlenmiş', EXPIRED: 'saklama süresi dolmuş', NO_CONSUMER: 'tüketici yok', FAILED: 'başarısız',
};
export const CHANNEL_LABEL: Readonly<Record<AlertDeliveryChannel, string>> = { TELEGRAM: 'Telegram', NTFY: 'ntfy', EMAIL: 'E-posta' };
/** Check and port `detail` codes the console can name (contracts §3.5 registry rules, §6.7(f), §6.6). Spec §6.4, §7.8:
 *  a code is never printed raw; an unknown one is said to be unknown (the code stays in `data-code` for diagnosis). */
export const CHECK_DETAIL_LABEL: Readonly<Record<string, string>> = {
  NO_SAMPLE: 'henüz ölçüm yok', STALE_SAMPLE: 'son ölçüm bayat; değerine güvenilmiyor', TIMEOUT: 'ölçüm zaman aşımına uğradı',
  BUS_DISCONNECTED: 'bus bağlantısı yok', NO_FRAME_FOR_5S: '5 saniyedir akışa çerçeve gelmiyor',
  START_QUERY_PENDING: 'iptal edilen oturumlar henüz okunamadı', REVOCATIONS_STALE: 'iptal edilen oturumlar 60 saniyeden eski',
  NO_KEYS: 'jeton doğrulama anahtarı yok', NO_CERTIFICATES: 'Cloudflare Access sertifikası yok',
  NOT_REQUIRED: 'Cloudflare Access denetimi kapalı (yalnız geliştirme)', CLOCK_STEP: 'saat atladı',
  PHONE_SERVICE_DOWN: 'telefon servisi düştü — adb/Appium durumu bilinmiyor',
  REPLY_IN_JUNK: 'prob yanıtı gereksiz klasöründe bulundu', CHECK_JUNK_OR_MX: 'gereksiz klasörünü / MX kaydını denetleyin',
  // monitor.alert-channel:EMAIL (contracts §6.6(c), plan 03 03-A12): independence not yet checked / same provider as the business mailbox
  INDEPENDENCE_UNCHECKED: 'iş posta kutusundan bağımsızlığı henüz denetlenemedi (posta servisi yanıt verince denetlenir)',
  MONITOR_NOT_INDEPENDENT: 'alarm e-postası iş posta kutusuyla aynı sağlayıcıda; başka bir sağlayıcı seçin',
};
export const detailText = (code: string): string => CHECK_DETAIL_LABEL[code] ?? 'tanınmayan ayrıntı kodu';
/** IncidentView.recoveries (spec §9.5 L4 "ne denendi, ne işe yaramadı"; contracts §6.6(h) self-healing L1). */
export const RECOVERY_ACTION_LABEL: Readonly<Record<string, string>> = {
  RESTART_WATCHER: 'IMAP izleyicisini yeniden kur', RECONNECT_ADB: 'adb’yi yeniden bağla',
  RESTART_UI_AUTOMATION: 'arayüz otomasyonunu yeniden başlat', RESTART_APP: 'uygulamayı yeniden aç', WAKE_SCREEN: 'ekranı uyandır',
};
export const RECOVERY_OUTCOME_LABEL: Readonly<Record<IncidentView['recoveries'][number]['outcome'], string>> = {
  ACCEPTED: 'kabul edildi', REJECTED: 'reddedildi', RATE_LIMITED: 'saatlik sınır doldu', UNAVAILABLE: 'servis yanıt vermedi',
};
```

`v2/console/src/board/use-action.ts`:

```ts
import { useCallback, useState } from 'react';
import { ApiError } from '../api/http-client';

export interface ActionResult {
  key: string;
  tone: 'success' | 'danger';
  text: string;
}

/** One action at a time on the board: the button that started it and every other action wait (no double send). */
export function useAction() {
  const [busy, setBusy] = useState<string | null>(null);
  const [result, setResult] = useState<ActionResult | null>(null);
  const run = useCallback(async (key: string, work: () => Promise<{ tone: ActionResult['tone']; text: string }>): Promise<void> => {
    setBusy(key);
    setResult(null);
    try {
      const r = await work();
      setResult({ key, ...r });
    } catch (e) {
      setResult({ key, tone: 'danger', text: e instanceof ApiError ? e.message : 'Beklenmeyen bir hata oluştu.' });
    } finally {
      setBusy(null);
    }
  }, []);
  return { busy, result, run };
}
export type BoardAction = ReturnType<typeof useAction>;
```

`v2/console/src/board/panels.tsx`:

```tsx
import type { ReactNode } from 'react';
import { RPC, type CheckView, type MonitorSnapshot } from '@jeeta/contracts';
import { errorText } from '../core/error-text';
import { formatClock, formatDateTime } from '../core/format';
import { toneOfState } from '../core/state-tone';
import { AgeLabel } from '../components/AgeLabel';
import { StatusPill } from '../components/StatusPill';
import { Button, Card, CardContent, CardHeader, CardTitle, TBody, TD, TH, THead, TR, Table } from '../components/ui';
import type { LiveState } from '../stream/live-store';
import type { BoardApi } from './BoardScreen';
import {
  CHANNEL_LABEL, DEVICE_MODE_LABEL, DEVICE_STATE_LABEL, DLQ_ERROR_LABEL, INCIDENT_STATE_LABEL, PROBE_DEPTH_LABEL,
  PROBE_KIND_LABEL, PROBE_PAUSE_LABEL, PROBE_RUN_LABEL, RECOVERY_ACTION_LABEL, RECOVERY_OUTCOME_LABEL, REDRIVE_LABEL, SERVICE_LABEL,
  SUPPRESSED_LABEL, detailText,
} from './labels';
import type { BoardAction } from './use-action';

export interface PanelProps {
  health: MonitorSnapshot;
  stale: boolean;
}
export interface ActionPanelProps extends PanelProps {
  api: BoardApi;
  action: BoardAction;
  locked: boolean;
}

export function Panel({ title, children, actions }: { title: string; children: ReactNode; actions?: ReactNode }) {
  return (
    <Card role="region" aria-label={title}>
      <CardHeader className="flex flex-row items-center justify-between gap-2">
        <CardTitle>{title}</CardTitle>
        {actions}
      </CardHeader>
      <CardContent className="overflow-x-auto">{children}</CardContent>
    </Card>
  );
}

const heartbeatOf = (checks: ReadonlyArray<CheckView>, service: string): CheckView | undefined =>
  checks.find((c) => c.id === `monitor.heartbeat:${service}`);

export function ServicesPanel({ health, stale }: PanelProps) {
  return (
    <Panel title="Servisler">
      <Table>
        <THead><TR><TH>Servis</TH><TH>Durum</TH><TH numeric>Son atış</TH><TH numeric>Yeniden başlama (5 dk / 10 dk)</TH><TH>Sürüm</TH><TH>Başlangıç</TH></TR></THead>
        <TBody>
          {health.services.map((s) => {
            const hb = heartbeatOf(health.checks, s.service);
            return (
              <TR key={s.service}>
                <TD>{SERVICE_LABEL[s.service]}</TD>
                <TD><StatusPill tone={hb?.tone ?? 'grey'} stale={stale} /></TD>
                <TD numeric><AgeLabel ageMs={s.lastBeatAgeMs} /></TD>
                <TD numeric>{`${s.restarts5m} / ${s.restarts10m}`}</TD>
                <TD>{s.version ?? '—'}</TD>
                <TD>{formatDateTime(s.startedAt)}</TD>
              </TR>
            );
          })}
        </TBody>
      </Table>
    </Panel>
  );
}

export function ChecksPanel({ health, stale }: PanelProps) {
  return (
    <Panel title="Denetimler">
      <Table>
        <THead><TR><TH>Denetim</TH><TH>Durum</TH><TH numeric>Yaş</TH><TH>Son değişim</TH><TH>Ayrıntı</TH></TR></THead>
        <TBody>
          {health.checks.map((c) => (
            <TR key={c.id}>
              <TD className="font-mono text-caption">{c.id}</TD>
              <TD><StatusPill tone={c.tone} stale={stale} /></TD>
              <TD numeric><AgeLabel ageMs={c.ageMs} /></TD>
              <TD>{formatClock(c.since)}</TD>
              <TD>
                {c.detail !== null && <span data-code={c.detail}>{detailText(c.detail)}</span>}
                {c.suppressedBy !== null && <span className="ms-2 text-muted-foreground">({SUPPRESSED_LABEL[c.suppressedBy]})</span>}
              </TD>
            </TR>
          ))}
        </TBody>
      </Table>
    </Panel>
  );
}

export function PortsPanel({ health, stale }: PanelProps) {
  return (
    <Panel title="TCP portları">
      <Table>
        <THead><TR><TH>Ad</TH><TH>Sahibi</TH><TH numeric>Port</TH><TH>Durum</TH><TH numeric>Gecikme</TH><TH>Ayrıntı</TH></TR></THead>
        <TBody>
          {health.ports.map((p) => (
            <TR key={`${p.name}-${p.hostPort}`}>
              <TD>{p.name}</TD>
              <TD>{p.owner}</TD>
              <TD numeric>{p.hostPort}</TD>
              <TD><StatusPill tone={toneOfState(p.state)} stale={stale} /></TD>
              <TD numeric>{p.latencyMs === null ? '—' : `${p.latencyMs} ms`}</TD>
              <TD>{p.detail === null ? '' : <span data-code={p.detail}>{detailText(p.detail)}</span>}</TD>
            </TR>
          ))}
        </TBody>
      </Table>
    </Panel>
  );
}

export function PhonePanel({ phone }: { phone: LiveState['phone'] }) {
  return (
    <Panel title="Telefon">
      {phone === null ? (
        <p className="text-sm text-muted-foreground">Telefon durumu bilinmiyor.</p>
      ) : phone.value.devices.devices.length === 0 ? (
        <p className="text-sm text-muted-foreground">Kayıtlı cihaz yok.</p>
      ) : (
        <Table>
          <THead><TR><TH>Cihaz</TH><TH>Bağlantı</TH><TH>Kip</TH><TH numeric>Pil</TH><TH>Öndeki uygulama</TH><TH>Değişim</TH></TR></THead>
          <TBody>
            {phone.value.devices.devices.map((d) => (
              <TR key={d.id}>
                <TD>{d.label}</TD>
                <TD>{DEVICE_STATE_LABEL[d.state]}</TD>
                <TD>{DEVICE_MODE_LABEL[d.mode]}</TD>
                <TD numeric>{d.battery.pct === null ? '—' : `%${d.battery.pct}${d.battery.charging === true ? ' (şarjda)' : ''}`}</TD>
                <TD>{d.foregroundPackage ?? '—'}</TD>
                <TD>{formatClock(d.stateSince)}</TD>
              </TR>
            ))}
          </TBody>
        </Table>
      )}
    </Panel>
  );
}

export function ProbesPanel({ health, stale, api, action, locked }: ActionPanelProps) {
  return (
    <Panel title="Problar">
      <p className="mb-2 text-caption text-muted-foreground">
        E-posta prob bütçesi (24 sa): {health.probeEmailBudget.usedLast24h} / {health.probeEmailBudget.limit}
      </p>
      <Table>
        <THead><TR><TH>Prob</TH><TH>Durum</TH><TH>Son başarı</TH><TH numeric>Kanıt yaşı</TH><TH>Son tur</TH><TH>Duraklatma</TH><TH /></TR></THead>
        <TBody>
          {health.probes.map((p) => {
            const name = `${PROBE_KIND_LABEL[p.kind]} (${PROBE_DEPTH_LABEL[p.depth]})`;
            const key = `probe:${p.kind}:${p.depth}`;
            return (
              <TR key={key}>
                <TD>{name}</TD>
                <TD><StatusPill tone={toneOfState(p.state)} stale={stale} /></TD>
                <TD>{formatDateTime(p.lastSuccessAt)}</TD>
                <TD numeric><AgeLabel ageMs={p.evidenceAgeMs} /></TD>
                <TD>{p.lastRun === null ? '—' : `${PROBE_RUN_LABEL[p.lastRun.state]}${p.lastRun.totalMs === null ? '' : ` · ${(p.lastRun.totalMs / 1000).toFixed(1)} sn`}`}</TD>
                <TD>{p.pausedReason === null ? '' : PROBE_PAUSE_LABEL[p.pausedReason]}</TD>
                <TD>
                  <Button size="sm" variant="outline" disabled={locked || !p.configured || p.pausedReason !== null} loading={action.busy === key}
                    onClick={() => void action.run(key, async () => {
                      const r = await api.call('v2.monitor.cmd.run-probe', { kind: p.kind, depth: p.depth, count: 1 }, RPC['v2.monitor.cmd.run-probe'].response);
                      return { tone: 'success', text: `${name} probu başlatıldı: ${formatClock(r.firstStartsAt)}.` };
                    })}>
                    Şimdi çalıştır
                  </Button>
                </TD>
              </TR>
            );
          })}
        </TBody>
      </Table>
      <h3 className="mb-2 mt-4 text-sm font-semibold">Hop süreleri (15 dk)</h3>
      <Table>
        <THead><TR><TH>Bölüm</TH><TH numeric>p50</TH><TH numeric>p95</TH><TH numeric>Hedef</TH><TH numeric>Hedefi aşan</TH><TH numeric>Sayı</TH></TR></THead>
        <TBody>
          {health.hops.map((h) => (
            <TR key={h.id}>
              <TD className="font-mono text-caption">{h.id}</TD>
              <TD numeric>{h.p50Ms === null ? '—' : `${h.p50Ms} ms`}</TD>
              <TD numeric>{h.p95Ms === null ? '—' : `${h.p95Ms} ms`}</TD>
              <TD numeric>{h.targetMs === null ? '—' : `${h.targetMs} ms`}</TD>
              <TD numeric>{h.overTarget15m}</TD>
              <TD numeric>{h.count15m}</TD>
            </TR>
          ))}
        </TBody>
      </Table>
    </Panel>
  );
}

export function IncidentsPanel({ health, api, action, locked }: ActionPanelProps) {
  return (
    <Panel title="Açık olaylar">
      {health.incidents.length === 0 ? <p className="text-sm text-muted-foreground">Açık olay yok.</p> : (
        <Table>
          <THead><TR><TH>Olay</TH><TH>Önem</TH><TH>Durum</TH><TH>Kök denetim</TH><TH>Açıldı</TH><TH>Denenen onarım</TH><TH /></TR></THead>
          <TBody>
            {health.incidents.map((i) => {
              const key = `ack:${i.id}`;
              return (
                <TR key={i.id}>
                  <TD className="font-mono">{i.shortRef}</TD>
                  <TD>{i.severity}</TD>
                  <TD>{INCIDENT_STATE_LABEL[i.state]}</TD>
                  <TD className="font-mono text-caption">{i.rootCheckId}</TD>
                  <TD>{formatClock(i.openedAt)}</TD>
                  <TD>{i.recoveries.length === 0 ? '—' : i.recoveries.map((r) => `${RECOVERY_ACTION_LABEL[r.action] ?? 'onarım adımı'}: ${RECOVERY_OUTCOME_LABEL[r.outcome]}`).join(', ')}</TD>
                  <TD>
                    {i.state === 'OPEN' && (
                      <Button size="sm" disabled={locked} loading={action.busy === key}
                        onClick={() => void action.run(key, async () => {
                          await api.call('v2.monitor.cmd.ack-incident', { incidentId: i.id, note: null }, RPC['v2.monitor.cmd.ack-incident'].response);
                          return { tone: 'success', text: `${i.shortRef} onaylandı.` };
                        })}>
                        Onayla
                      </Button>
                    )}
                  </TD>
                </TR>
              );
            })}
          </TBody>
        </Table>
      )}
    </Panel>
  );
}

export function DlqPanel({ health, api, action, locked }: ActionPanelProps) {
  return (
    <Panel title="Ölü mektuplar">
      <p className="mb-2 text-sm">Yeniden sürülmemiş: {health.dlq.unredriven} (P1: {health.dlq.unredrivenP1})</p>
      {health.dlq.recent.length > 0 && (
        <Table>
          <THead><TR><TH>Servis</TH><TH>Tüketici</TH><TH>Akış / sıra</TH><TH>Hata</TH><TH numeric>Teslim</TH><TH>Zaman</TH><TH /></TR></THead>
          <TBody>
            {health.dlq.recent.map((d) => {
              const key = `redrive:${d.consumer}:${d.stream}:${d.seq}`;
              return (
                <TR key={key}>
                  <TD>{SERVICE_LABEL[d.service]}</TD>
                  <TD className="font-mono text-caption">{d.consumer}</TD>
                  <TD className="font-mono text-caption">{`${d.stream} #${d.seq}`}</TD>
                  <TD>{DLQ_ERROR_LABEL[d.errorCode]}{d.detailCode === null ? '' : ` (${errorText(d.detailCode)})`}</TD>
                  <TD numeric>{d.deliveryCount}</TD>
                  <TD>{formatDateTime(d.failedAt)}</TD>
                  <TD>
                    {d.redrive !== null ? REDRIVE_LABEL[d.redrive.outcome] : d.redrivable && (
                      <Button size="sm" variant="outline" disabled={locked} loading={action.busy === key}
                        onClick={() => void action.run(key, async () => {
                          const r = await api.call('v2.monitor.cmd.dlq-redrive', { consumer: d.consumer, stream: d.stream, seq: d.seq }, RPC['v2.monitor.cmd.dlq-redrive'].response);
                          return { tone: r.outcome === 'REDRIVEN' || r.outcome === 'ALREADY_PROCESSED' ? 'success' : 'danger', text: `Ölü mektup: ${REDRIVE_LABEL[r.outcome]}.` };
                        })}>
                        Yeniden sür
                      </Button>
                    )}
                  </TD>
                </TR>
              );
            })}
          </TBody>
        </Table>
      )}
    </Panel>
  );
}

const TEST_CHANNELS = ['TELEGRAM', 'NTFY', 'EMAIL'] as const;

export function AlertTestPanel({ api, action, locked }: Omit<ActionPanelProps, 'health' | 'stale'>) {
  return (
    <Panel title="Alarmı dene">
      <div className="flex flex-wrap gap-2">
        {TEST_CHANNELS.map((channel) => {
          const key = `test-alert:${channel}`;
          const label = CHANNEL_LABEL[channel];
          return (
            <Button key={channel} size="sm" variant="outline" disabled={locked} loading={action.busy === key}
              onClick={() => void action.run(key, async () => {
                const r = await api.call('v2.monitor.cmd.test-alert', { channel }, RPC['v2.monitor.cmd.test-alert'].response);
                if (r.status === 'SENT') return { tone: 'success', text: `${label} denemesi gönderildi.` };
                const why = r.status === 'SUPPRESSED' ? 'kanal kapalı ya da kurulmadı' : errorText(r.errorCode ?? 'COMMON_INTERNAL');
                return { tone: 'danger', text: `${label} denemesi gönderilemedi: ${why}` };
              })}>
              {`${label} ile dene`}
            </Button>
          );
        })}
      </div>
    </Panel>
  );
}
```

`v2/console/src/board/MaintenancePanel.tsx`:

```tsx
import { useState, type FormEvent } from 'react';
import { RPC } from '@jeeta/contracts';
import { formatDateTime } from '../core/format';
import { Button, Field, Input } from '../components/ui';
import { Panel, type ActionPanelProps } from './panels';

const DURATIONS_MIN = [15, 30, 60, 120] as const;
const hm = (iso: string): string => formatDateTime(iso).slice(-5);

/** Spec §9.4: at most 2 h, P1 checks cannot be silenced; > 1 h needs a step-up (handled by the API client). */
export function MaintenancePanel({ health, api, action, locked }: ActionPanelProps) {
  const [checked, setChecked] = useState<ReadonlySet<string>>(new Set());
  const [minutes, setMinutes] = useState<number>(30);
  const [reason, setReason] = useState('');
  const candidates = health.checks.filter((c) => c.severity !== 'P1');

  const toggle = (id: string): void => {
    const next = new Set(checked);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    setChecked(next);
  };

  const submit = (ev: FormEvent): void => {
    ev.preventDefault();
    const startsAt = health.at;   // the monitor's clock, never the browser's
    const endsAt = new Date(Date.parse(startsAt) + minutes * 60_000).toISOString();
    void action.run('maintenance:create', async () => {
      const r = await api.call('v2.monitor.cmd.set-maintenance', { action: 'create', checkIds: [...checked], startsAt, endsAt, reason: reason.trim() }, RPC['v2.monitor.cmd.set-maintenance'].response);
      setChecked(new Set());
      setReason('');
      return { tone: 'success', text: `Bakım penceresi kaydedildi: ${hm(r.window.startsAt)} – ${hm(r.window.endsAt)}.` };
    });
  };

  return (
    <Panel title="Bakım modu">
      {health.maintenance.length > 0 && (
        <ul className="mb-4 flex flex-col gap-2 text-sm">
          {health.maintenance.map((w) => (
            <li key={w.id} className="flex flex-wrap items-center gap-2">
              <span>{`${formatDateTime(w.startsAt)} – ${hm(w.endsAt)} · ${w.checkIds.join(', ')} · ${w.reason}`}</span>
              <Button size="sm" variant="ghost" disabled={locked} loading={action.busy === `maintenance:${w.id}`}
                onClick={() => void action.run(`maintenance:${w.id}`, async () => {
                  await api.call('v2.monitor.cmd.set-maintenance', { action: 'cancel', windowId: w.id }, RPC['v2.monitor.cmd.set-maintenance'].response);
                  return { tone: 'success', text: 'Bakım penceresi iptal edildi.' };
                })}>
                İptal et
              </Button>
            </li>
          ))}
        </ul>
      )}
      <form className="flex flex-col gap-3" onSubmit={submit}>
        <fieldset className="flex max-h-48 flex-col gap-1 overflow-y-auto">
          <legend className="mb-1 text-sm font-medium">Susturulacak denetimler (P1 denetimleri susturulamaz)</legend>
          {candidates.map((c) => (
            <label key={c.id} className="flex items-center gap-2 font-mono text-caption">
              <input type="checkbox" checked={checked.has(c.id)} onChange={() => toggle(c.id)} aria-label={c.id} />
              {c.id}
            </label>
          ))}
        </fieldset>
        <Field label="Süre">
          {({ id }) => (
            <select id={id} className="h-9 rounded-lg border border-border-strong bg-surface px-3 text-sm" value={minutes} onChange={(e) => setMinutes(Number(e.target.value))}>
              {DURATIONS_MIN.map((m) => <option key={m} value={m}>{m < 60 ? `${m} dakika` : `${m / 60} saat`}</option>)}
            </select>
          )}
        </Field>
        <Field label="Neden">
          {({ id }) => <Input id={id} maxLength={300} value={reason} onChange={(e) => setReason(e.target.value)} />}
        </Field>
        <Button type="submit" disabled={locked || checked.size === 0 || reason.trim() === ''} loading={action.busy === 'maintenance:create'}>
          Bakımı başlat
        </Button>
      </form>
    </Panel>
  );
}
```

`v2/console/src/board/BoardScreen.tsx`:

```tsx
import type { MonitorSnapshot } from '@jeeta/contracts';
import type { ApiClient } from '../api/http-client';
import type { SessionState } from '../api/session';
import { formatClock } from '../core/format';
import { StatusPill } from '../components/StatusPill';
import { Callout, cn } from '../components/ui';
import type { LiveState } from '../stream/live-store';
import type { StreamStatus } from '../stream/stream-client';
import { MaintenancePanel } from './MaintenancePanel';
import { AlertTestPanel, ChecksPanel, DlqPanel, IncidentsPanel, PhonePanel, PortsPanel, ProbesPanel, ServicesPanel } from './panels';
import { useAction } from './use-action';

export type BoardApi = Pick<ApiClient, 'call'>;
export interface BoardScreenProps {
  live: LiveState;
  stream: StreamStatus;
  session: SessionState;
  api: BoardApi;
}

/** Spec §7.4: with AI mode ON the board still says "AI devre dışı" while the model provider is unreachable (the
 *  breaker of check `agent.llm` is open, contracts §6.6 catalog), even when the transport probe is green. A missing or
 *  `unknown` agent.llm (no call yet, no API key, agent not running) is said, not guessed. */
function aiPill(control: MonitorSnapshot['control'], checks: MonitorSnapshot['checks'], stale: boolean) {
  if (control.aiMode === null) return <StatusPill tone="grey" stale={stale} label="AI durumu bilinmiyor" />;
  if (control.aiMode === 'OFF') return <StatusPill tone="red" stale={stale} label="AI devre dışı" />;
  if (control.aiMode !== 'ON') return <StatusPill tone="yellow" stale={stale} label="AI yeniden açılmayı bekliyor" />;
  const llm = checks.find((c) => c.id === 'agent.llm');
  if (llm?.state === 'down') return <StatusPill tone="red" stale={stale} label="AI devre dışı (model sağlayıcısına ulaşılamıyor)" />;
  if (llm === undefined || llm.state === 'unknown') return <StatusPill tone="grey" stale={stale} label="AI durumu bilinmiyor" />;
  return <StatusPill tone="green" stale={stale} label="AI açık" />;
}

function Indicators({ control, checks, overall, stale }: { control: MonitorSnapshot['control']; checks: MonitorSnapshot['checks']; overall: MonitorSnapshot['overall']; stale: boolean }) {
  const sends = control.sendsHalted === null
    ? <StatusPill tone="grey" stale={stale} label="Gönderim durumu bilinmiyor" />
    : control.sendsHalted ? <StatusPill tone="red" stale={stale} label="Gönderimler durduruldu" /> : <StatusPill tone="green" stale={stale} label="Gönderimler açık" />;
  const ai = aiPill(control, checks, stale);
  return (
    <div className="flex flex-wrap items-center gap-2" aria-label="Göstergeler">
      <span className="text-sm font-medium">Genel durum</span>
      <StatusPill tone={overall} stale={stale} />
      {sends}
      {ai}
    </div>
  );
}

/** Spec §7.8 "Canlı pano". The global stop button is plan 09's. */
export function BoardScreen({ live, stream, session, api }: BoardScreenProps) {
  const action = useAction();
  const health = live.health?.value ?? null;
  const stale = stream.kind === 'stale' || stream.kind === 'closed';
  const readOnly = live.readOnly || session.kind === 'read-only';
  const locked = readOnly || action.busy !== null;
  const readOnlyUntil = session.kind === 'read-only' ? session.readOnlyUntil : null;

  return (
    <div className="flex flex-col gap-4">
      {stream.kind === 'stale' && (
        <Callout tone="warning">
          {live.health === null ? 'Bağlantı kurulamadı; henüz veri yok.' : `Bağlantı koptu; gösterilen değerler ${formatClock(live.health.at)} itibarıyla bayat.`}
        </Callout>
      )}
      {stream.kind === 'connecting' && health === null && <Callout tone="info">Pano bağlanıyor.</Callout>}
      {readOnly && (
        <Callout tone="warning">
          {`Salt-okunur kip: sistemin bir bölümü yanıt vermiyor. Pano izlenebilir; değişiklikler bağlantı dönünce yapılabilir.${readOnlyUntil === null ? '' : ` Bu kip en geç ${formatClock(readOnlyUntil)} saatine kadar sürer.`}`}
        </Callout>
      )}
      {live.degraded.includes('monitor') && <Callout tone="warning">Monitör şu an yanıt vermiyor; son bilinen durum gösteriliyor.</Callout>}
      {health?.warmingUp === true && <Callout tone="info">Monitör yeni başladı; ilk dakikada bazı değerler bilinmiyor görünür.</Callout>}
      {health !== null && (
        <div className={cn('flex flex-col gap-4', stale && 'opacity-60')}>
          <Indicators control={health.control} checks={health.checks} overall={health.overall} stale={stale} />
          {action.result !== null && <Callout tone={action.result.tone}>{action.result.text}</Callout>}
          <IncidentsPanel health={health} stale={stale} api={api} action={action} locked={locked} />
          <ServicesPanel health={health} stale={stale} />
          <ChecksPanel health={health} stale={stale} />
          <PortsPanel health={health} stale={stale} />
          <PhonePanel phone={live.phone} />
          <ProbesPanel health={health} stale={stale} api={api} action={action} locked={locked} />
          <DlqPanel health={health} stale={stale} api={api} action={action} locked={locked} />
          <MaintenancePanel health={health} stale={stale} api={api} action={action} locked={locked} />
          <AlertTestPanel api={api} action={action} locked={locked} />
        </div>
      )}
    </div>
  );
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/console typecheck && pnpm --filter @jeeta/console exec vitest run src/core/state-tone.test.ts src/board`
Expected: PASS: `Test Files  2 passed (2)`, `Tests  8 passed (8)`.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/console/src/core/state-tone.ts v2/console/src/core/state-tone.test.ts v2/console/src/board
git commit -m "feat(v2-console): add the live board with monitor tones, stale and read-only states and the board actions"
cd v2
```

### Task 22: Kurulum screen and the app shell (spec §7.1, §7.8, §9.4, §10.3)

This task covers the first set-up screens. **Alarm kanalları**: Telegram, ntfy, the alert e-mail and the dead-man URLs, each with its stored state shown masked and a test button. Secrets are sent once and are never shown back or kept in memory after the save. **Operatör 2FA**: change the authenticator over the session, using the step-up then the new secret's first code, then the backup codes; every session ends (spec §7.1). The revocation reaches the stream (`closing SESSION_REVOKED`) a moment after the reply, so the new backup codes are shown by the shell on a screen of their own (`BackupCodesScreen`) that outlives the session; otherwise the login would replace them before the operator could write them down. Changing the password also ends every session. **Meta riski kabul kaydı**: the statement of G8, a check box, a step-up, then the version plus the SHA-256 of the exact text. Mailboxes, the AI profile and knowledge documents, AI notice settings and the probe mailbox belong to plan 09's set-up screens.

The shell assembles the services: session, API client, step-up, live store, stream. It boots the session (`refresh`), shows the login when there is none and the board or Kurulum when there is one, and starts the stream only while signed in. Navigation uses `history.pushState` through `SafeLink`; the gateway serves `index.html` for `/kurulum` (G5 d). The stream's own state stays visible in the header (spec §7.8 "görünür bağlantı durumu").

**Files:**
- Create: `v2/console/src/core/zod-config.ts`, `v2/console/src/setup/meta-risk-statement.ts`, `v2/console/src/setup/AlertChannelsSection.tsx`, `v2/console/src/setup/OperatorSection.tsx`, `v2/console/src/setup/RiskSection.tsx`, `v2/console/src/setup/SetupScreen.tsx`, `v2/console/src/setup/BackupCodesScreen.tsx`, `v2/console/src/shell/services.ts`, `v2/console/src/shell/use-external.ts`, `v2/console/src/shell/router.ts`, `v2/console/src/shell/AppShell.tsx`
- Modify: `v2/console/src/shell/App.tsx` (replace Task 17's placeholder), `v2/console/src/main.tsx` (first import `./core/zod-config`), `v2/console/src/test/fixtures.ts` (append two reply builders)
- Test: `v2/console/src/setup/meta-risk-statement.test.ts`, `v2/console/src/setup/SetupScreen.test.tsx`, `v2/console/src/shell/App.test.tsx`

**Interfaces:**
- Consumes: `RPC`, `RISK_STATEMENT_VERSIONS`, `HttpSessionResponseSchema`, `HttpTotpEnableResponseSchema`, `type AlertChannelKind`, `type AlertDeliveryChannel`, `type DisplayTone` from `@jeeta/contracts`; `QueryClient`, `QueryClientProvider`, `useQuery`, `useQueryClient` from `@tanstack/react-query` 5.101.0; Tasks 17–21.
- Produces: `META_RISK_STATEMENT_TR`, `META_RISK_STATEMENT_SHA256`, `sha256Hex(text): Promise<string>`; `type SetupApi = Pick<ApiClient, 'call'>`; `<SetupScreen api readOnly onSessionEnded onTotpChanged />`; `<BackupCodesScreen codes onDone />`, `TOTP_CHANGED_NOTICE`; `interface ConsoleServices { session; api; stepUp; live; stream; queryClient }`, `createConsoleServices(deps?: { fetchFn?; openEventSource? }): ConsoleServices`; `useExternal(subscribe, get)`; `type Route = 'board' | 'setup'`, `ROUTE_PATH`, `routeOf(pathname)`, `useRoute()`; `<AppShell route onNavigate operatorName stream onLogout>`; `<App services? />`.

- [ ] **Step 1: Write the failing tests**

In `v2/console/src/test/fixtures.ts`, replace the first import line

```ts
import type { CheckView, HttpSessionResponse, IncidentView, MonitorSnapshot, SettingsView, SseFrame } from '@jeeta/contracts';
```

with

```ts
import type { z } from 'zod';
import type { CheckView, HttpSessionResponse, IncidentView, MonitorSnapshot, RPC, SettingsView, SseFrame } from '@jeeta/contracts';
```

and append to the end of the file:

```ts
type AlertChannelsReply = z.input<(typeof RPC)['v2.monitor.q.alert-channels']['response']>;
type MeReply = z.input<(typeof RPC)['v2.auth.q.me']['response']>;

export function alertChannelsReply(): AlertChannelsReply {
  const channel = (kind: 'TELEGRAM' | 'NTFY' | 'EMAIL' | 'DEADMAN', configured: boolean) => ({
    kind, configured, enabled: configured, masked: configured ? '••••1234' : null, verifiedAt: configured ? T0 : null,
    lastOkAt: configured ? T0 : null, lastCheckedAt: configured ? T0 : null, lastErrorCode: null, updatedAt: configured ? T0 : null,
  });
  return {
    channels: [channel('TELEGRAM', true), channel('NTFY', false), channel('EMAIL', false), channel('DEADMAN', false)],
    probeMailbox: { configured: false, masked: null, verifiedAt: null, lastErrorCode: null, markerKeyDeliveredAt: null },
    deadmanSettings: [{ check: 'ALIVE', periodSec: 60, graceSec: 180 }],
  };
}

export function meReply(): MeReply {
  const s = sessionResponse(Date.parse('2026-10-02T12:10:00.000Z'));
  return { operator: s.operator, session: s.session, riskAcceptances: [], metaRiskAccepted: false };
}
```

`v2/console/src/setup/meta-risk-statement.test.ts`:

```ts
import { describe, expect, it } from 'vitest';
import { RISK_STATEMENT_VERSIONS } from '@jeeta/contracts';
import { META_RISK_STATEMENT_SHA256, META_RISK_STATEMENT_TR, sha256Hex } from './meta-risk-statement';

describe('Meta risk statement (G8, spec §10.3)', () => {
  it('is pinned: a changed text fails here and needs a new statement version', async () => {
    expect(RISK_STATEMENT_VERSIONS.META_TERMS_PHONE_CHANNELS).toBe('2026-10-02');
    expect(await sha256Hex(META_RISK_STATEMENT_TR)).toBe(META_RISK_STATEMENT_SHA256);
    expect(META_RISK_STATEMENT_SHA256).toBe('94cf23c41c131c3b5eae633d6ca10140934c3c65c40e3b00ffe9169b21d28a0f');
    expect(META_RISK_STATEMENT_TR).toContain('Meta');
    expect(await sha256Hex('abc')).toBe('ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad');
  });
});
```

`v2/console/src/setup/SetupScreen.test.tsx`:

```tsx
import { describe, expect, it, vi } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { T0, alertChannelsReply, meReply } from '../test/fixtures';
import { SetupScreen, type SetupApi } from './SetupScreen';

const CHALLENGE = 'c'.repeat(43);
const TOKEN = `123456:${'A'.repeat(35)}`;

function fakeApi(replies: Record<string, unknown>) {
  const calls: Array<{ subject: string; input: Record<string, unknown> }> = [];
  const api = {
    call: async (subject: string, input: Record<string, unknown>, schema: { parse(v: unknown): unknown }) => {
      calls.push({ subject, input });
      if (!(subject in replies)) throw new Error(`unexpected ${subject}`);
      return schema.parse(replies[subject]);
    },
  } as unknown as SetupApi;
  return { api, calls, of: (subject: string) => calls.filter((c) => c.subject === subject) };
}
const base = { 'v2.monitor.q.alert-channels': alertChannelsReply(), 'v2.auth.q.me': meReply() };

function renderSetup(api: SetupApi, onSessionEnded = vi.fn(), onTotpChanged = vi.fn()) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><SetupScreen api={api} readOnly={false} onSessionEnded={onSessionEnded} onTotpChanged={onTotpChanged} /></QueryClientProvider>);
  return onSessionEnded;
}

describe('SetupScreen (spec §7.8 Kurulum)', () => {
  it('alert channels: masked state, an invalid Telegram config is not sent, a valid one is sent once and cleared', async () => {
    const user = userEvent.setup();
    const f = fakeApi({ ...base, 'v2.monitor.cmd.set-alert-channel': { channel: { ...alertChannelsReply().channels[0] }, verified: true, verifyErrorCode: null } });
    renderSetup(f.api);
    const telegram = await screen.findByRole('region', { name: 'Telegram' });
    expect(within(telegram).getByText('••••1234')).toBeInTheDocument();
    await user.type(within(telegram).getByLabelText('Bot belirteci'), 'nope');
    await user.type(within(telegram).getByLabelText('Sohbet kimliği'), '12345');
    await user.click(within(telegram).getByRole('button', { name: 'Kaydet' }));
    expect(await within(telegram).findByText('Girilen bilgiler geçerli değil: Bot belirteci.')).toBeInTheDocument();
    expect(f.of('v2.monitor.cmd.set-alert-channel')).toHaveLength(0);
    await user.clear(within(telegram).getByLabelText('Bot belirteci'));
    await user.type(within(telegram).getByLabelText('Bot belirteci'), TOKEN);
    await user.click(within(telegram).getByRole('button', { name: 'Kaydet' }));
    expect(await within(telegram).findByText('Telegram kaydedildi ve doğrulandı.')).toBeInTheDocument();
    expect(f.of('v2.monitor.cmd.set-alert-channel').map((c) => c.input)).toEqual([{ kind: 'TELEGRAM', enabled: true, config: { botToken: TOKEN, chatId: '12345' } }]);
    expect(within(telegram).getByLabelText('Bot belirteci')).toHaveValue('');
  });

  it('Meta risk: the box is required; version and the pinned hash are sent', async () => {
    const user = userEvent.setup();
    const f = fakeApi({ ...base, 'v2.auth.cmd.record-risk-acceptance': { id: '01900000-0000-7000-8000-00000000e101', item: 'META_TERMS_PHONE_CHANNELS', operatorId: '01900000-0000-7000-8000-000000000101', statementVersion: '2026-10-02', acceptedAt: T0 } });
    renderSetup(f.api);
    const risk = await screen.findByRole('region', { name: 'Meta riski kabul kaydı' });
    const accept = await within(risk).findByRole('button', { name: 'Riski kabul et' });
    expect(accept).toBeDisabled();
    await user.click(within(risk).getByLabelText('Okudum, anladım ve işletme adına kabul ediyorum'));
    await user.click(accept);
    expect(await within(risk).findByText('Kabul kaydedildi.')).toBeInTheDocument();
    expect(f.of('v2.auth.cmd.record-risk-acceptance')[0]?.input).toEqual({
      item: 'META_TERMS_PHONE_CHANNELS', statementVersion: '2026-10-02',
      statementSha256: '94cf23c41c131c3b5eae633d6ca10140934c3c65c40e3b00ffe9169b21d28a0f',
    });
  });

  it('password change: checked locally first, then every session ends with the reason', async () => {
    const user = userEvent.setup();
    const f = fakeApi({ ...base, 'v2.auth.cmd.change-password': { revokedSessions: 2 } });
    const ended = renderSetup(f.api);
    const op = await screen.findByRole('region', { name: 'Operatör 2FA ve parola' });
    await user.type(within(op).getByLabelText('Mevcut parola'), 'the current passphrase');
    await user.type(within(op).getByLabelText('Yeni parola'), 'a brand new passphrase');
    await user.type(within(op).getByLabelText('Yeni parola (tekrar)'), 'a different passphrase');
    await user.click(within(op).getByRole('button', { name: 'Parolayı değiştir' }));
    expect(await within(op).findByText('Yeni parolalar aynı değil.')).toBeInTheDocument();
    await user.clear(within(op).getByLabelText('Yeni parola (tekrar)'));
    await user.type(within(op).getByLabelText('Yeni parola (tekrar)'), 'a brand new passphrase');
    await user.click(within(op).getByRole('button', { name: 'Parolayı değiştir' }));
    await waitFor(() => expect(ended).toHaveBeenCalledWith('Parola değişti; tüm oturumlar kapatıldı. Yeni parolayla giriş yapın.'));
    expect(f.of('v2.auth.cmd.change-password')[0]?.input).toEqual({ currentPassword: 'the current passphrase', newPassword: 'a brand new passphrase' });
  });

  it('TOTP change over the session: new secret, its first code; the new backup codes go to the shell', async () => {
    const user = userEvent.setup();
    const codes = Array.from({ length: 10 }, (_, i) => (0x2000000000 + i).toString(16));
    const f = fakeApi({
      ...base,
      'v2.auth.cmd.totp-enrol': {
        challengeToken: CHALLENGE, challengeExpiresAt: '2026-10-02T12:05:00.000Z', secretBase32: 'JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP',
        otpauthUri: 'otpauth://totp/Jeeta%20v2:operator?secret=JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP',
        qrSvg: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 4"><path stroke="#000000" d="M0 0.5h4"/></svg>',
      },
      'v2.auth.cmd.totp-enable': { backupCodes: codes, revokedSessions: 1 },
    });
    const changed = vi.fn();
    const ended = renderSetup(f.api, vi.fn(), changed);
    const op = await screen.findByRole('region', { name: 'Operatör 2FA ve parola' });
    await user.click(within(op).getByRole('button', { name: 'Doğrulama uygulamasını değiştir' }));
    expect(await within(op).findByRole('img', { name: 'Yeni doğrulama QR kodu' })).toBeInTheDocument();
    await user.type(within(op).getByLabelText('Yeni uygulamadaki ilk kod'), '246810');
    await user.click(within(op).getByRole('button', { name: 'Doğrula ve etkinleştir' }));
    await waitFor(() => expect(changed).toHaveBeenCalledWith(codes));
    expect(ended).not.toHaveBeenCalled();
    expect(f.of('v2.auth.cmd.totp-enrol')[0]?.input).toEqual({ via: 'session' });
    expect(f.of('v2.auth.cmd.totp-enable')[0]?.input).toEqual({ via: 'session', challengeToken: CHALLENGE, code: '246810' });
  });
});
```

`v2/console/src/shell/App.test.tsx`:

```tsx
import { afterEach, describe, expect, it } from 'vitest';
import { act, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { EventSourceLike } from '../stream/stream-client';
import { alertChannelsReply, meReply, sessionResponse } from '../test/fixtures';
import { App } from './App';
import { createConsoleServices } from './services';

const REQUEST_ID = '01900000-0000-7000-8000-0000000000e1';
const NEW_CODES = Array.from({ length: 10 }, (_, i) => (0x3000000000 + i).toString(16));
const json = (status: number, body: unknown) => new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

interface Source { url: string; closed: boolean; listeners: Map<string, (ev: MessageEvent<string>) => void> }

function harness(signedIn: boolean) {
  const requests: string[] = [];
  const sources: Source[] = [];
  const fetchFn = (async (input: string, init?: RequestInit) => {
    const method = init?.method ?? 'GET';
    requests.push(`${method} ${input}`);
    if (input === '/api/auth/refresh') {
      return signedIn ? json(200, sessionResponse(Date.now() + 600_000))
        : json(401, { error: { code: 'GATEWAY_REFRESH_COOKIE_MISSING', message: 'no refresh cookie' }, requestId: REQUEST_ID });
    }
    if (input === '/api/auth/logout') return json(200, { revoked: true });
    if (input === '/api/auth/totp/enrol') {
      return json(200, {
        challengeToken: 'c'.repeat(43), challengeExpiresAt: '2026-10-02T12:05:00.000Z', secretBase32: 'JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP',
        otpauthUri: 'otpauth://totp/Jeeta%20v2:operator?secret=JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP',
        qrSvg: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 4"><path stroke="#000000" d="M0 0.5h4"/></svg>',
      });
    }
    if (input === '/api/auth/totp/enable') return json(200, { backupCodes: NEW_CODES, revokedSessions: 1 });
    if (input.startsWith('/api/monitor/alert-channels')) return json(200, alertChannelsReply());
    if (input.startsWith('/api/auth/me')) return json(200, meReply());
    return json(404, { error: { code: 'GATEWAY_ROUTE_NOT_FOUND', message: 'no route' }, requestId: REQUEST_ID });
  }) as unknown as typeof fetch;
  const openEventSource = (url: string): EventSourceLike => {
    const s: Source = { url, closed: false, listeners: new Map() };
    sources.push(s);
    return {
      readyState: 1, onerror: null,
      addEventListener: (type, listener) => { s.listeners.set(type, listener); },
      close: () => { s.closed = true; },
    };
  };
  /** A frame on the newest stream, as the gateway would write it. */
  const emit = (event: string, data: unknown): void => {
    sources.at(-1)?.listeners.get(event)?.(new MessageEvent<string>(event, { data: JSON.stringify(data) }));
  };
  return { services: createConsoleServices({ fetchFn, openEventSource }), requests, sources, emit };
}

afterEach(() => { window.history.replaceState(null, '', '/'); });

describe('App shell (spec §7.8)', () => {
  it('no session: the login, and no stream', async () => {
    const h = harness(false);
    render(<App services={h.services} />);
    expect(await screen.findByText('Operatör girişi')).toBeInTheDocument();
    expect(h.sources).toHaveLength(0);
    h.services.stream.stop();
  });

  it('a session: the shell and the stream; Kurulum navigates; Çıkış logs out and closes the stream', async () => {
    const user = userEvent.setup();
    const h = harness(true);
    render(<App services={h.services} />);
    expect(await screen.findByRole('navigation', { name: 'Ana menü' })).toBeInTheDocument();
    expect(screen.getByText('Pano bağlanıyor.')).toBeInTheDocument();
    expect(screen.getByText('Akış bağlanıyor')).toHaveAttribute('data-tone', 'grey');
    expect(h.sources.map((s) => s.url)).toEqual(['/api/stream']);
    await user.click(screen.getByRole('link', { name: 'Kurulum' }));
    expect(await screen.findByRole('heading', { name: 'Kurulum' })).toBeInTheDocument();
    expect(window.location.pathname).toBe('/kurulum');
    expect(await screen.findByRole('region', { name: 'Telegram' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Çıkış' }));
    expect(await screen.findByText('Operatör girişi')).toBeInTheDocument();
    expect(h.requests).toContain('POST /api/auth/logout');
    expect(h.sources[0]?.closed).toBe(true);
    h.services.stream.stop();
  });

  it('a TOTP change keeps the new backup codes on screen when the revocation closes the stream first (spec §7.1)', async () => {
    const user = userEvent.setup();
    const h = harness(true);
    render(<App services={h.services} />);
    await screen.findByRole('navigation', { name: 'Ana menü' });
    await user.click(screen.getByRole('link', { name: 'Kurulum' }));
    const op = await screen.findByRole('region', { name: 'Operatör 2FA ve parola' });
    await user.click(within(op).getByRole('button', { name: 'Doğrulama uygulamasını değiştir' }));
    await user.type(await within(op).findByLabelText('Yeni uygulamadaki ilk kod'), '246810');
    await user.click(within(op).getByRole('button', { name: 'Doğrula ve etkinleştir' }));
    expect(await screen.findByText(NEW_CODES[3] ?? '')).toBeInTheDocument();
    act(() => h.emit('closing', { reason: 'SESSION_REVOKED', at: '2026-10-02T12:00:01.000Z' }));
    expect(h.services.session.state().kind).toBe('anonymous');
    for (const c of NEW_CODES) expect(screen.getByText(c)).toBeInTheDocument();
    expect(screen.queryByText('Operatör girişi')).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Kodları kaydettim' }));
    expect(await screen.findByText('Doğrulama uygulaması değişti; tüm oturumlar kapatıldı. Yeni kodla giriş yapın.')).toBeInTheDocument();
    expect(screen.getByText('Operatör girişi')).toBeInTheDocument();
    expect(screen.queryByText(NEW_CODES[3] ?? '')).toBeNull();
    h.services.stream.stop();
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/console exec vitest run src/setup src/shell`
Expected: FAIL: `Failed to resolve import "./meta-risk-statement"`, `"./SetupScreen"` and `"./services"`.

- [ ] **Step 3: Implement**

`v2/console/src/setup/meta-risk-statement.ts`:

```ts
/** G8: the exact text the owner accepts for META_TERMS_PHONE_CHANNELS, version RISK_STATEMENT_VERSIONS (2026-10-02).
 *  Spec §10.3, said plainly. A change of a single character needs a new statement version (the test pins the hash). */
export const META_RISK_STATEMENT_TR = [
  `Jeeta v2'nin WhatsApp ve Instagram kanalları işletme telefonundaki uygulamaları otomatik olarak kullanır. Bu kullanım Meta'nın şartlarına aykırıdır: WhatsApp Business Uygulaması Şartları, önceden yazılı izin olmadan Business App hizmetleriyle etkileşen uygulama geliştirmeyi ya da kullanmayı yasaklar; WhatsApp Hizmet Şartları otomatik mesajlaşmayı, Instagram Şartları izinsiz otomatik erişimi yasaklar. Hiçbir önlem bu kullanımı şartlara uygun hâle getirmez.`,
  `Yaptırım, hesabın kısıtlanması ya da kapatılmasıdır. Kapatılan WhatsApp numarasının sohbet geçmişine yasak süresince erişilemez; yasak kesinleşirse geçmiş kaybolur.`,
  `Jeeta v2'nin korkulukları (yalnız müşterinin son mesajından sonraki 24 saat içinde yanıt verme, sıklık sınırları, insana devir, genel durdurma) bu olasılığı ve zararı azaltır, sıfırlamaz.`,
  `Bu riski okudum, anladım ve işletme adına kabul ediyorum. Bu kabul kaydedilmeden telefon kanalları açılmaz ve Meta uygulamalarına dokunan hiçbir akış çalışmaz.`,
].join('\n\n');

export const META_RISK_STATEMENT_SHA256 = '94cf23c41c131c3b5eae633d6ca10140934c3c65c40e3b00ffe9169b21d28a0f';

/** Lower-case hex SHA-256 of the UTF-8 bytes (WebCrypto). */
export async function sha256Hex(text: string): Promise<string> {
  const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(text));
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, '0')).join('');
}
```

`v2/console/src/setup/AlertChannelsSection.tsx`:

```tsx
import { useState, type FormEvent } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { RPC, type AlertChannelKind } from '@jeeta/contracts';
import type { z } from 'zod';
import { ApiError } from '../api/http-client';
import { errorText } from '../core/error-text';
import { formatDateTime } from '../core/format';
import { Button, Callout, Card, CardContent, CardDescription, CardHeader, CardTitle, Field, Input, QueryStateBoundary } from '../components/ui';
import type { SetupApi } from './SetupScreen';

type ChannelView = z.output<(typeof RPC)['v2.monitor.q.alert-channels']['response']>['channels'][number];
interface FieldDef { path: string; label: string; kind?: 'text' | 'secret' | 'number' | 'flag'; optional?: boolean }
type FormValues = Record<string, string | boolean>;
type Message = { tone: 'success' | 'warning' | 'danger'; text: string };

const KINDS: ReadonlyArray<AlertChannelKind> = ['TELEGRAM', 'NTFY', 'EMAIL', 'DEADMAN'];
const FORMS: Readonly<Record<AlertChannelKind, { title: string; hint: string; fields: ReadonlyArray<FieldDef> }>> = {
  TELEGRAM: {
    title: 'Telegram', hint: 'P1 ve P2 alarmları ve "/ack" ile onay. Bot belirtecini BotFather verir; sohbet kimliği botun yazacağı sohbetindir.',
    fields: [{ path: 'botToken', label: 'Bot belirteci', kind: 'secret' }, { path: 'chatId', label: 'Sohbet kimliği' }],
  },
  NTFY: {
    title: 'ntfy', hint: 'Telefona anlık bildirim veren ikinci kanal.',
    fields: [
      { path: 'serverUrl', label: 'Sunucu adresi (https)' }, { path: 'topic', label: 'Konu' },
      { path: 'accessToken', label: 'Erişim belirteci (isteğe bağlı)', kind: 'secret', optional: true },
    ],
  },
  EMAIL: {
    title: 'Alarm e-postası', hint: 'İş posta kutusundan farklı bir sağlayıcıda olmalı; aynı sağlayıcı bozulduğunda alarm yine gitsin.',
    fields: [
      { path: 'smtp.host', label: 'SMTP sunucusu' }, { path: 'smtp.port', label: 'SMTP portu', kind: 'number' },
      { path: 'smtp.secure', label: 'Doğrudan TLS (465)', kind: 'flag' }, { path: 'smtp.user', label: 'SMTP kullanıcısı' },
      { path: 'smtp.password', label: 'SMTP parolası', kind: 'secret' }, { path: 'from', label: 'Gönderen adres' }, { path: 'to', label: 'Alıcı adres' },
    ],
  },
  DEADMAN: {
    title: 'Dış nabız (healthchecks.io)', hint: 'Makine tümden kapanırsa dış servis alarm verir. Adresler https olmalı.',
    fields: [
      { path: 'aliveUrl', label: 'Canlılık adresi' }, { path: 'emailUrl', label: 'E-posta prob adresi', optional: true },
      { path: 'whatsappUrl', label: 'WhatsApp prob adresi', optional: true }, { path: 'instagramUrl', label: 'Instagram prob adresi', optional: true },
    ],
  },
};

function buildConfig(fields: ReadonlyArray<FieldDef>, values: FormValues): Record<string, unknown> {
  const config: Record<string, unknown> = {};
  for (const f of fields) {
    const raw = values[f.path];
    const text = typeof raw === 'string' ? raw.trim() : '';
    const value = f.kind === 'flag' ? raw === true
      : f.kind === 'number' ? (text === '' ? Number.NaN : Number(text))
      : text === '' && f.optional === true ? null : text;
    const keys = f.path.split('.');
    let target = config;
    for (const k of keys.slice(0, -1)) {
      const next = (target[k] ?? {}) as Record<string, unknown>;
      target[k] = next;
      target = next;
    }
    target[keys[keys.length - 1] ?? f.path] = value;
  }
  return config;
}

function invalidLabels(issues: ReadonlyArray<{ path: ReadonlyArray<PropertyKey> }>, fields: ReadonlyArray<FieldDef>): string {
  const labels = new Set<string>();
  for (const issue of issues) {
    const path = issue.path.slice(1).map(String).join('.');
    labels.add(fields.find((f) => f.path === path)?.label ?? 'kanal');
  }
  return [...labels].join(', ');
}

function ChannelCard({ kind, view, api, disabled, onSaved }: { kind: AlertChannelKind; view: ChannelView | undefined; api: SetupApi; disabled: boolean; onSaved: () => void }) {
  const form = FORMS[kind];
  const [values, setValues] = useState<FormValues>({});
  const [enabled, setEnabled] = useState<boolean>(view?.enabled ?? true);
  const [message, setMessage] = useState<Message | null>(null);
  const [busy, setBusy] = useState<'save' | 'test' | null>(null);

  const save = async (ev: FormEvent): Promise<void> => {
    ev.preventDefault();
    const parsed = RPC['v2.monitor.cmd.set-alert-channel'].request.safeParse({ kind, enabled, config: buildConfig(form.fields, values) });
    if (!parsed.success) {
      setMessage({ tone: 'danger', text: `Girilen bilgiler geçerli değil: ${invalidLabels(parsed.error.issues, form.fields)}.` });
      return;
    }
    setBusy('save');
    setMessage(null);
    try {
      const r = await api.call('v2.monitor.cmd.set-alert-channel', parsed.data, RPC['v2.monitor.cmd.set-alert-channel'].response);
      setValues({});
      setMessage(r.verified
        ? { tone: 'success', text: `${form.title} kaydedildi ve doğrulandı.` }
        : { tone: 'warning', text: `${form.title} kaydedildi; doğrulama başarısız: ${errorText(r.verifyErrorCode ?? 'COMMON_INTERNAL')}` });
      onSaved();
    } catch (e) {
      setMessage({ tone: 'danger', text: e instanceof ApiError ? e.message : 'Beklenmeyen bir hata oluştu.' });
    } finally {
      setBusy(null);
    }
  };

  const test = async (): Promise<void> => {
    if (kind === 'DEADMAN') return;
    setBusy('test');
    setMessage(null);
    try {
      const r = await api.call('v2.monitor.cmd.test-alert', { channel: kind }, RPC['v2.monitor.cmd.test-alert'].response);
      setMessage(r.status === 'SENT' ? { tone: 'success', text: `${form.title} denemesi gönderildi.` }
        : { tone: 'danger', text: `${form.title} denemesi gönderilemedi: ${r.status === 'SUPPRESSED' ? 'kanal kapalı ya da kurulmadı' : errorText(r.errorCode ?? 'COMMON_INTERNAL')}` });
    } catch (e) {
      setMessage({ tone: 'danger', text: e instanceof ApiError ? e.message : 'Beklenmeyen bir hata oluştu.' });
    } finally {
      setBusy(null);
    }
  };

  return (
    <Card role="region" aria-label={form.title}>
      <CardHeader>
        <CardTitle>{form.title}</CardTitle>
        <CardDescription>{form.hint}</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        <dl className="grid grid-cols-2 gap-x-4 gap-y-1 text-sm">
          <dt className="text-muted-foreground">Durum</dt>
          <dd>{view === undefined || !view.configured ? 'kurulmadı' : view.enabled ? 'açık' : 'kapalı'}</dd>
          <dt className="text-muted-foreground">Kayıtlı değer</dt><dd>{view?.masked ?? '—'}</dd>
          <dt className="text-muted-foreground">Doğrulandı</dt><dd>{formatDateTime(view?.verifiedAt ?? null)}</dd>
          <dt className="text-muted-foreground">Son başarılı</dt><dd>{formatDateTime(view?.lastOkAt ?? null)}</dd>
          {view?.lastErrorCode != null && (<><dt className="text-muted-foreground">Son hata</dt><dd>{errorText(view.lastErrorCode)}</dd></>)}
        </dl>
        {message !== null && <Callout tone={message.tone}>{message.text}</Callout>}
        <form className="flex flex-col gap-3" onSubmit={(ev) => void save(ev)}>
          {form.fields.map((f) => f.kind === 'flag' ? (
            <label key={f.path} className="flex items-center gap-2 text-sm">
              <input type="checkbox" checked={values[f.path] === true} onChange={(e) => setValues({ ...values, [f.path]: e.target.checked })} />
              {f.label}
            </label>
          ) : (
            <Field key={f.path} label={f.label}>
              {({ id }) => (
                <Input id={id} type={f.kind === 'secret' ? 'password' : 'text'} inputMode={f.kind === 'number' ? 'numeric' : undefined}
                  autoComplete="off" value={typeof values[f.path] === 'string' ? (values[f.path] as string) : ''}
                  onChange={(e) => setValues({ ...values, [f.path]: e.target.value })} />
              )}
            </Field>
          ))}
          <label className="flex items-center gap-2 text-sm">
            <input type="checkbox" checked={enabled} onChange={(e) => setEnabled(e.target.checked)} />
            Kanal açık
          </label>
          <div className="flex flex-wrap gap-2">
            <Button type="submit" disabled={disabled || busy !== null} loading={busy === 'save'}>Kaydet</Button>
            {kind !== 'DEADMAN' && (
              <Button type="button" variant="outline" disabled={disabled || busy !== null || view?.configured !== true} loading={busy === 'test'} onClick={() => void test()}>
                Dene
              </Button>
            )}
          </div>
        </form>
      </CardContent>
    </Card>
  );
}

/** Spec §7.6 alarm kanalları; set-alert-channel needs a step-up (handled by the API client). */
export function AlertChannelsSection({ api, disabled }: { api: SetupApi; disabled: boolean }) {
  const queryClient = useQueryClient();
  const q = useQuery({
    queryKey: ['monitor', 'alert-channels'],
    queryFn: () => api.call('v2.monitor.q.alert-channels', {}, RPC['v2.monitor.q.alert-channels'].response),
  });
  return (
    <section className="flex flex-col gap-3">
      <h2 className="text-lg font-semibold">Alarm kanalları</h2>
      <QueryStateBoundary isLoading={q.isPending} isError={q.isError} onRetry={() => void q.refetch()}
        errorMessage={q.error instanceof ApiError ? q.error.message : 'Alarm kanalları okunamadı.'} retryLabel="Yeniden dene">
        <div className="grid gap-3 md:grid-cols-2">
          {KINDS.map((kind) => (
            <ChannelCard key={kind} kind={kind} view={q.data?.channels.find((c) => c.kind === kind)} api={api} disabled={disabled}
              onSaved={() => void queryClient.invalidateQueries({ queryKey: ['monitor', 'alert-channels'] })} />
          ))}
        </div>
        {q.data !== undefined && q.data.deadmanSettings.length > 0 && (
          <p className="text-caption text-muted-foreground">
            healthchecks.io ayarları: {q.data.deadmanSettings.map((d) => `${d.check} her ${d.periodSec} sn, tolerans ${d.graceSec} sn`).join(' · ')}
          </p>
        )}
      </QueryStateBoundary>
    </section>
  );
}
```

`v2/console/src/setup/OperatorSection.tsx`:

```tsx
import { useState, type FormEvent } from 'react';
import { HttpTotpEnableResponseSchema, RPC } from '@jeeta/contracts';
import { ApiError } from '../api/http-client';
import { ServerSvg } from '../components/ServerSvg';
import { Button, Callout, Card, CardContent, CardDescription, CardHeader, CardTitle, Field, Input } from '../components/ui';
import type { SetupApi } from './SetupScreen';

type TotpStep =
  | { kind: 'idle' }
  | { kind: 'enrol'; challengeToken: string; secretBase32: string; qrSvg: string };

const PASSWORD_CHANGED = 'Parola değişti; tüm oturumlar kapatıldı. Yeni parolayla giriş yapın.';
const messageOf = (e: unknown): string => (e instanceof ApiError ? e.message : 'Beklenmeyen bir hata oluştu.');

export interface OperatorSectionProps {
  api: SetupApi;
  disabled: boolean;
  onSessionEnded: (notice: string) => void;
  /** The re-enrolment succeeded: the shell shows the new backup codes on a screen of its own, because the same
   *  transaction revoked every session and the stream closes (SESSION_REVOKED) while they are still on screen. */
  onTotpChanged: (backupCodes: ReadonlyArray<string>) => void;
}

/** Spec §7.1: TOTP re-enrolment (step-up, then the NEW secret's first code) and password change; both end every session. */
export function OperatorSection({ api, disabled, onSessionEnded, onTotpChanged }: OperatorSectionProps) {
  const [step, setStep] = useState<TotpStep>({ kind: 'idle' });
  const [code, setCode] = useState('');
  const [current, setCurrent] = useState('');
  const [next, setNext] = useState('');
  const [repeat, setRepeat] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<'enrol' | 'enable' | 'password' | null>(null);

  const run = async (key: 'enrol' | 'enable' | 'password', work: () => Promise<void>): Promise<void> => {
    setBusy(key);
    setError(null);
    try {
      await work();
    } catch (e) {
      if (e instanceof ApiError && (e.code === 'AUTH_CHALLENGE_EXPIRED' || e.code === 'AUTH_CHALLENGE_INVALID')) setStep({ kind: 'idle' });
      setError(messageOf(e));
    } finally {
      setBusy(null);
    }
  };

  const enrol = (): Promise<void> => run('enrol', async () => {
    const r = await api.call('v2.auth.cmd.totp-enrol', { via: 'session' }, RPC['v2.auth.cmd.totp-enrol'].response);
    setCode('');
    setStep({ kind: 'enrol', challengeToken: r.challengeToken, secretBase32: r.secretBase32, qrSvg: r.qrSvg });
  });

  const enable = (ev: FormEvent, s: Extract<TotpStep, { kind: 'enrol' }>): void => {
    ev.preventDefault();
    if (!/^\d{6}$/.test(code)) return setError('Uygulamadaki 6 haneli kodu girin.');
    void run('enable', async () => {
      const r = await api.call('v2.auth.cmd.totp-enable', { via: 'session', challengeToken: s.challengeToken, code }, HttpTotpEnableResponseSchema);
      setCode('');
      setStep({ kind: 'idle' });
      onTotpChanged(r.backupCodes);
    });
  };

  const changePassword = (ev: FormEvent): void => {
    ev.preventDefault();
    if (next.length < 12) return setError('Yeni parola en az 12 karakter olmalı.');
    if (next !== repeat) return setError('Yeni parolalar aynı değil.');
    void run('password', async () => {
      await api.call('v2.auth.cmd.change-password', { currentPassword: current, newPassword: next }, RPC['v2.auth.cmd.change-password'].response);
      setCurrent('');
      setNext('');
      setRepeat('');
      onSessionEnded(PASSWORD_CHANGED);
    });
  };

  return (
    <Card role="region" aria-label="Operatör 2FA ve parola">
      <CardHeader>
        <CardTitle>Operatör 2FA ve parola</CardTitle>
        <CardDescription>İkisi de doğrulama kodu ister ve değişince bütün oturumlar kapanır.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        {error !== null && <Callout tone="danger">{error}</Callout>}
        {step.kind === 'idle' && (
          <Button type="button" variant="outline" disabled={disabled || busy !== null} loading={busy === 'enrol'} onClick={() => void enrol()}>
            Doğrulama uygulamasını değiştir
          </Button>
        )}
        {step.kind === 'enrol' && (
          <form className="flex flex-col gap-3" onSubmit={(ev) => enable(ev, step)}>
            <ServerSvg svg={step.qrSvg} title="Yeni doğrulama QR kodu" className="mx-auto h-48 w-48 bg-white p-2" />
            <p className="text-center font-mono text-sm tracking-wide">{step.secretBase32.replace(/(.{4})/g, '$1 ').trim()}</p>
            <Field label="Yeni uygulamadaki ilk kod">
              {({ id }) => <Input id={id} inputMode="numeric" autoComplete="one-time-code" value={code} onChange={(e) => setCode(e.target.value)} />}
            </Field>
            <Button type="submit" loading={busy === 'enable'}>Doğrula ve etkinleştir</Button>
          </form>
        )}
        <form className="flex flex-col gap-3 border-t border-border pt-4" onSubmit={changePassword}>
          <Field label="Mevcut parola">
            {({ id }) => <Input id={id} type="password" autoComplete="current-password" value={current} onChange={(e) => setCurrent(e.target.value)} />}
          </Field>
          <Field label="Yeni parola" hint="En az 12 karakter.">
            {({ id, describedBy }) => <Input id={id} aria-describedby={describedBy} type="password" autoComplete="new-password" value={next} onChange={(e) => setNext(e.target.value)} />}
          </Field>
          <Field label="Yeni parola (tekrar)">
            {({ id }) => <Input id={id} type="password" autoComplete="new-password" value={repeat} onChange={(e) => setRepeat(e.target.value)} />}
          </Field>
          <Button type="submit" variant="outline" disabled={disabled || busy !== null || current === ''} loading={busy === 'password'}>Parolayı değiştir</Button>
        </form>
      </CardContent>
    </Card>
  );
}
```

`v2/console/src/setup/RiskSection.tsx`:

```tsx
import { useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { RISK_STATEMENT_VERSIONS, RPC } from '@jeeta/contracts';
import { ApiError } from '../api/http-client';
import { formatDateTime } from '../core/format';
import { Button, Callout, Card, CardContent, CardDescription, CardHeader, CardTitle, QueryStateBoundary } from '../components/ui';
import { META_RISK_STATEMENT_TR, sha256Hex } from './meta-risk-statement';
import type { SetupApi } from './SetupScreen';

const ITEM = 'META_TERMS_PHONE_CHANNELS' as const;
const VERSION = RISK_STATEMENT_VERSIONS[ITEM];

/** Spec §10.3: the owner's written acceptance, recorded by auth with step-up (who, when, which statement). */
export function RiskSection({ api, disabled }: { api: SetupApi; disabled: boolean }) {
  const queryClient = useQueryClient();
  const me = useQuery({ queryKey: ['auth', 'me'], queryFn: () => api.call('v2.auth.q.me', {}, RPC['v2.auth.q.me'].response) });
  const [agreed, setAgreed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ tone: 'success' | 'danger'; text: string } | null>(null);
  const accepted = me.data?.riskAcceptances.find((r) => r.item === ITEM && r.statementVersion === VERSION) ?? null;

  const accept = async (): Promise<void> => {
    setBusy(true);
    setMessage(null);
    try {
      const statementSha256 = await sha256Hex(META_RISK_STATEMENT_TR);
      await api.call('v2.auth.cmd.record-risk-acceptance', { item: ITEM, statementVersion: VERSION, statementSha256 }, RPC['v2.auth.cmd.record-risk-acceptance'].response);
      setMessage({ tone: 'success', text: 'Kabul kaydedildi.' });
      void queryClient.invalidateQueries({ queryKey: ['auth', 'me'] });
    } catch (e) {
      setMessage({ tone: 'danger', text: e instanceof ApiError ? e.message : 'Beklenmeyen bir hata oluştu.' });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card role="region" aria-label="Meta riski kabul kaydı">
      <CardHeader>
        <CardTitle>Meta riski kabul kaydı</CardTitle>
        <CardDescription>{`Sürüm ${VERSION}. Kabul edilmeden telefon kanalları açılmaz.`}</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        <div className="whitespace-pre-line rounded-lg border border-border bg-surface-muted p-3 text-sm">{META_RISK_STATEMENT_TR}</div>
        {message !== null && <Callout tone={message.tone}>{message.text}</Callout>}
        <QueryStateBoundary isLoading={me.isPending} isError={me.isError} onRetry={() => void me.refetch()}
          errorMessage="Kabul kaydı okunamadı." retryLabel="Yeniden dene">
          {accepted !== null ? (
            <Callout tone="success">{`Kabul edildi: ${formatDateTime(accepted.acceptedAt)}.`}</Callout>
          ) : (
            <div className="flex flex-col gap-3">
              <label className="flex items-center gap-2 text-sm">
                <input type="checkbox" checked={agreed} onChange={(e) => setAgreed(e.target.checked)} />
                Okudum, anladım ve işletme adına kabul ediyorum
              </label>
              <Button type="button" disabled={disabled || !agreed || busy} loading={busy} onClick={() => void accept()}>Riski kabul et</Button>
            </div>
          )}
        </QueryStateBoundary>
      </CardContent>
    </Card>
  );
}
```

`v2/console/src/setup/SetupScreen.tsx`:

```tsx
import type { ApiClient } from '../api/http-client';
import { Callout } from '../components/ui';
import { AlertChannelsSection } from './AlertChannelsSection';
import { OperatorSection } from './OperatorSection';
import { RiskSection } from './RiskSection';

export type SetupApi = Pick<ApiClient, 'call'>;
export interface SetupScreenProps {
  api: SetupApi;
  readOnly: boolean;
  /** The server ended every session (password change): the shell shows the login with this sentence. */
  onSessionEnded: (notice: string) => void;
  /** TOTP re-enrolled: the shell shows the new backup codes (BackupCodesScreen), then the login. */
  onTotpChanged: (backupCodes: ReadonlyArray<string>) => void;
}

/** Spec §7.8 "Kurulum", plan 04's part: alert channels, operator 2FA and password, Meta risk acceptance. */
export function SetupScreen({ api, readOnly, onSessionEnded, onTotpChanged }: SetupScreenProps) {
  return (
    <div className="flex flex-col gap-6">
      <h1 className="text-xl font-semibold">Kurulum</h1>
      {readOnly && <Callout tone="warning">Salt-okunur kip: kurulum değişiklikleri bağlantı dönünce yapılabilir.</Callout>}
      <AlertChannelsSection api={api} disabled={readOnly} />
      <OperatorSection api={api} disabled={readOnly} onSessionEnded={onSessionEnded} onTotpChanged={onTotpChanged} />
      <RiskSection api={api} disabled={readOnly} />
    </div>
  );
}
```

`v2/console/src/setup/BackupCodesScreen.tsx`:

```tsx
import { Button, Callout, Card, CardContent, CardDescription, CardHeader, CardTitle } from '../components/ui';

export const TOTP_CHANGED_NOTICE = 'Doğrulama uygulaması değişti; tüm oturumlar kapatıldı. Yeni kodla giriş yapın.';

/** Spec §7.1: re-enrolling over the session revokes every session in the same transaction, so the gateway clears the
 *  cookies and closes the stream (SESSION_REVOKED) while the new backup codes are on screen. The shell shows them
 *  here, above every session state, until the operator confirms; only then the login appears. */
export function BackupCodesScreen({ codes, onDone }: { codes: ReadonlyArray<string>; onDone: () => void }) {
  return (
    <main className="flex min-h-screen items-center justify-center bg-background p-4 font-sans text-foreground">
      <Card role="region" aria-label="Yeni yedek kodlar" className="w-full max-w-md">
        <CardHeader>
          <CardTitle>Yeni yedek kodlar</CardTitle>
          <CardDescription>Doğrulama uygulaması değişti; bütün oturumlar kapatıldı.</CardDescription>
        </CardHeader>
        <CardContent className="flex flex-col gap-3">
          <Callout tone="warning" title="Yeni yedek kodlar yalnız bir kez gösterilir">Eski yedek kodlar artık geçmez.</Callout>
          <ul className="grid grid-cols-2 gap-2 font-mono text-sm">{codes.map((c) => <li key={c}>{c}</li>)}</ul>
          <Button type="button" onClick={onDone}>Kodları kaydettim</Button>
        </CardContent>
      </Card>
    </main>
  );
}
```

`v2/console/src/shell/services.ts`:

```ts
import { QueryClient } from '@tanstack/react-query';
import { HttpSessionResponseSchema } from '@jeeta/contracts';
import { ApiClient } from '../api/http-client';
import { SessionManager } from '../api/session';
import { StepUpCoordinator } from '../api/step-up';
import { uuidv7 } from '../core/uuid';
import { LiveStore } from '../stream/live-store';
import { StreamClient, type EventSourceLike } from '../stream/stream-client';

export interface ConsoleServices {
  session: SessionManager;
  api: ApiClient;
  stepUp: StepUpCoordinator;
  live: LiveStore;
  stream: StreamClient;
  queryClient: QueryClient;
}
export interface ServiceDeps {
  fetchFn?: typeof fetch;
  openEventSource?: (url: string) => EventSourceLike;
}

export function createConsoleServices(deps: ServiceDeps = {}): ConsoleServices {
  const session = new SessionManager({ fetchFn: deps.fetchFn });
  const late: { stepUp: StepUpCoordinator | null } = { stepUp: null };
  const api = new ApiClient({
    fetchFn: deps.fetchFn,
    newKey: () => uuidv7(),
    onUnauthenticated: () => session.refresh(),
    onStepUpRequired: () => late.stepUp?.request() ?? Promise.resolve(false),
  });
  const stepUp = new StepUpCoordinator(async (code) => {
    session.adopt(await api.call('v2.auth.cmd.step-up', { code }, HttpSessionResponseSchema));
  });
  late.stepUp = stepUp;
  const live = new LiveStore();
  const stream = new StreamClient({ session, onFrame: (f, at) => live.apply(f, at), open: deps.openEventSource });
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false, refetchOnWindowFocus: false, staleTime: 10_000 } } });
  return { session, api, stepUp, live, stream, queryClient };
}
```

`v2/console/src/shell/use-external.ts`:

```ts
import { useSyncExternalStore } from 'react';

/** React view of the console's plain stores (session, live state, stream status). */
export function useExternal<T>(subscribe: (onChange: () => void) => () => void, get: () => T): T {
  return useSyncExternalStore(subscribe, get, get);
}
```

`v2/console/src/shell/router.ts`:

```ts
import { useCallback, useEffect, useState } from 'react';

export type Route = 'board' | 'setup';
export const ROUTE_PATH: Readonly<Record<Route, string>> = { board: '/', setup: '/kurulum' };
export const routeOf = (pathname: string): Route => (pathname === ROUTE_PATH.setup ? 'setup' : 'board');

/** Two screens, no router library: history.pushState plus popstate. */
export function useRoute(): [Route, (r: Route) => void] {
  const [route, setRoute] = useState<Route>(() => routeOf(window.location.pathname));
  useEffect(() => {
    const onPop = (): void => setRoute(routeOf(window.location.pathname));
    window.addEventListener('popstate', onPop);
    return () => window.removeEventListener('popstate', onPop);
  }, []);
  const navigate = useCallback((r: Route) => {
    if (window.location.pathname !== ROUTE_PATH[r]) window.history.pushState(null, '', ROUTE_PATH[r]);
    setRoute(r);
  }, []);
  return [route, navigate];
}
```

`v2/console/src/shell/AppShell.tsx`:

```tsx
import type { ReactNode } from 'react';
import type { DisplayTone } from '@jeeta/contracts';
import { SafeLink } from '../components/SafeLink';
import { StatusPill } from '../components/StatusPill';
import { Button, ThemeToggle, cn } from '../components/ui';
import type { StreamStatus } from '../stream/stream-client';
import { ROUTE_PATH, type Route } from './router';

const NAV: ReadonlyArray<{ route: Route; label: string }> = [
  { route: 'board', label: 'Canlı pano' },
  { route: 'setup', label: 'Kurulum' },
];
/** The console's own connection state (spec §7.8 "görünür bağlantı durumu"), not a health state. */
const STREAM_PILL: Readonly<Record<StreamStatus['kind'], { tone: DisplayTone; label: string }>> = {
  connecting: { tone: 'grey', label: 'Akış bağlanıyor' },
  live: { tone: 'green', label: 'Akış canlı' },
  stale: { tone: 'yellow', label: 'Akış koptu' },
  closed: { tone: 'grey', label: 'Akış kapalı' },
};

export interface AppShellProps {
  route: Route;
  onNavigate: (r: Route) => void;
  operatorName: string | null;
  stream: StreamStatus;
  onLogout: () => void;
  children: ReactNode;
}

export function AppShell({ route, onNavigate, operatorName, stream, onLogout, children }: AppShellProps) {
  const pill = STREAM_PILL[stream.kind];
  return (
    <div className="min-h-screen bg-background font-sans text-foreground">
      <header className="flex flex-wrap items-center gap-4 border-b border-border bg-surface px-4 py-3">
        <span className="font-semibold">Jeeta v2</span>
        <nav aria-label="Ana menü" className="flex gap-1">
          {NAV.map((n) => (
            <SafeLink key={n.route} to={ROUTE_PATH[n.route]} aria-current={route === n.route ? 'page' : undefined}
              className={cn('rounded-md px-3 py-1.5 text-sm', route === n.route ? 'bg-surface-muted font-medium' : 'text-muted-foreground')}
              onClick={(e) => { e.preventDefault(); onNavigate(n.route); }}>
              {n.label}
            </SafeLink>
          ))}
        </nav>
        <div className="ms-auto flex items-center gap-3">
          <StatusPill tone={pill.tone} label={pill.label} />
          {operatorName !== null && <span className="text-sm text-muted-foreground">{operatorName}</span>}
          <ThemeToggle />
          <Button size="sm" variant="outline" onClick={onLogout}>Çıkış</Button>
        </div>
      </header>
      <main className="mx-auto max-w-6xl p-4">{children}</main>
    </div>
  );
}
```

`v2/console/src/shell/App.tsx` (replaces the placeholder):

```tsx
import { useCallback, useEffect, useState } from 'react';
import { QueryClientProvider } from '@tanstack/react-query';
import { BoardScreen } from '../board/BoardScreen';
import { ThemeProvider } from '../components/theme/ThemeProvider';
import { Button, Callout, Spinner } from '../components/ui';
import { LoginScreen } from '../login/LoginScreen';
import { StepUpDialog } from '../login/StepUpDialog';
import { BackupCodesScreen, TOTP_CHANGED_NOTICE } from '../setup/BackupCodesScreen';
import { SetupScreen } from '../setup/SetupScreen';
import { AppShell } from './AppShell';
import { useRoute } from './router';
import { createConsoleServices, type ConsoleServices } from './services';
import { useExternal } from './use-external';

export function App({ services }: { services?: ConsoleServices }) {
  const [s] = useState<ConsoleServices>(() => services ?? createConsoleServices());
  const session = useExternal((fn) => s.session.subscribe(fn), () => s.session.state());
  const live = useExternal((fn) => s.live.subscribe(fn), () => s.live.get());
  const stream = useExternal((fn) => s.stream.subscribe(fn), () => s.stream.status());
  const [route, navigate] = useRoute();
  const [notice, setNotice] = useState<string | null>(null);
  /** New backup codes of a TOTP change: shown before anything else, whatever the session state meanwhile. */
  const [newBackupCodes, setNewBackupCodes] = useState<ReadonlyArray<string> | null>(null);
  /** Read-only with a token the gateway can still admit (§7.5): the board stays; without one there is nothing to show. */
  const signedIn = session.kind === 'active' || (session.kind === 'read-only' && session.readOnlyUntil !== null);

  useEffect(() => {
    void s.session.boot();
  }, [s]);
  useEffect(() => {
    if (signedIn) {
      s.stream.start();
      return;
    }
    s.stream.stop();
    if (session.kind === 'anonymous') {
      s.live.reset();
      s.queryClient.clear();
    }
  }, [s, signedIn, session.kind]);
  useEffect(() => () => s.stream.stop(), [s]);

  const endSession = useCallback((message: string) => {
    setNotice(message);
    s.session.end();
  }, [s]);

  let body;
  if (newBackupCodes !== null) {
    body = <BackupCodesScreen codes={newBackupCodes} onDone={() => { setNewBackupCodes(null); endSession(TOTP_CHANGED_NOTICE); }} />;
  } else if (session.kind === 'unknown') {
    body = (
      <main className="flex min-h-screen items-center justify-center gap-2 bg-background font-sans text-foreground">
        <Spinner /> Oturum denetleniyor.
      </main>
    );
  } else if (session.kind === 'anonymous') {
    body = <LoginScreen key={notice ?? ''} api={s.api} notice={notice} onSession={(r) => { setNotice(null); s.session.adopt(r); }} />;
  } else if (!signedIn) {
    body = (
      <main className="flex min-h-screen flex-col items-center justify-center gap-4 bg-background p-4 font-sans text-foreground">
        <Callout tone="warning">Sistem şu an yanıt vermiyor; oturum doğrulanamadı. Bağlantı dönünce yeniden deneyin.</Callout>
        <Button type="button" onClick={() => void s.session.refresh()}>Yeniden dene</Button>
      </main>
    );
  } else {
    const readOnly = live.readOnly || session.kind === 'read-only';
    body = (
      <AppShell route={route} onNavigate={navigate} operatorName={session.kind === 'active' ? session.operator.name : null}
        stream={stream} onLogout={() => void s.session.logout()}>
        {route === 'board'
          ? <BoardScreen live={live} stream={stream} session={session} api={s.api} />
          : <SetupScreen api={s.api} readOnly={readOnly} onSessionEnded={endSession} onTotpChanged={setNewBackupCodes} />}
      </AppShell>
    );
  }

  return (
    <ThemeProvider>
      <QueryClientProvider client={s.queryClient}>
        {body}
        {signedIn && <StepUpDialog coordinator={s.stepUp} />}
      </QueryClientProvider>
    </ThemeProvider>
  );
}
```

`v2/console/src/core/zod-config.ts`:

```ts
import { z } from 'zod';

// zod 4 probes `new Function('')` on its first object parse; the CSP (script-src 'self') refuses it and the browser
// reports a violation. jitless gives the same results without the probe. Imported first by main.tsx, so it runs
// before any module (contracts included) parses anything.
z.config({ jitless: true });
```

`v2/console/src/main.tsx`: insert `import './core/zod-config';` as its first line (ES modules evaluate imports in order).

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/console typecheck && pnpm --filter @jeeta/console exec vitest run src/setup src/shell`
Expected: PASS: `Test Files  3 passed (3)`, `Tests  8 passed (8)`.

Then run the whole console suite and build: `pnpm --filter @jeeta/console test && pnpm --filter @jeeta/console build`
Expected: `Test Files  62 passed (62)`, `Tests  266 passed (266)`; Vite prints `✓ built in` and writes `dist/index.html`, `dist/theme-init.js` and `dist/assets/*`.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/console/src/setup v2/console/src/shell v2/console/src/core/zod-config.ts v2/console/src/main.tsx v2/console/src/test/fixtures.ts
git commit -m "feat(v2-console): add Kurulum (alert channels, operator 2FA and password, Meta risk acceptance) and the app shell"
cd v2
```

### Task 23: Playwright smoke against the real stack (spec §7.1, §7.7, §7.8; roadmap M1)

One browser run proves the operator's path end to end on real infrastructure. The stack is NATS (`startNats`, nkeys and the provisioned topology), PostgreSQL (one database per service, `e2e_auth` and `e2e_monitor`, migrated in its `public` schema, because the built services bind Prisma to `public`: contracts §9.2, D82), and the built `auth`, `monitor` and `gateway` processes, with the built console served by the gateway behind a local HTTPS front. The front is needed because the cookies are `__Host-`/`__Secure-` and `GATEWAY_PUBLIC_ORIGIN` must be `https`. The run covers:

1. First login: password, enrolment (QR code and secret, the first code), the ten backup codes, then logging in again with a backup code. Using the backup code avoids reusing the TOTP step the enrolment spent.
2. The board goes live, and the auth service row turns `çalışıyor` from the monitor's heartbeat.
3. Meta risk acceptance. The first POST is refused with 403 `STEP_UP_REQUIRED`; the step-up dialog takes a fresh TOTP; the resend carries **the same** `Idempotency-Key` and succeeds (Review Focus 2).
4. Saving an alert channel (ntfy, pointed at a local HTTPS stub) inside the 300 s step-up window, without a second prompt.
5. `SIGKILL` of the auth process, once the monitor's 60 s warm-up is over: its row turns `düştü` within 8 s (roadmap M1: "Stopping a container … turns it red in the console within 8 s"), while the board itself stays live (the gateway verifies tokens without auth, spec §7.1).

The package spawns the built entry points and imports none of the services' code (G7). Containers carry the test kit's labels and are removed in teardown. Test data is synthetic (`operator@example.com`, generated secrets).

**Files:**
- Create: `v2/tools/console-e2e/package.json`, `v2/tools/console-e2e/tsconfig.json`, `v2/tools/console-e2e/playwright.config.ts`, `v2/tools/console-e2e/.gitignore`, `v2/tools/console-e2e/e2e/global-setup.ts`, `v2/tools/console-e2e/e2e/support/operator.ts`, `v2/tools/console-e2e/e2e/support/totp.ts`, `v2/tools/console-e2e/e2e/support/https.ts`, `v2/tools/console-e2e/e2e/support/stack.ts`
- Modify: `v2/.dependency-cruiser.cjs` (rule `console-e2e-no-service-code`), `v2/eslint.config.mjs` (ignore `tools/console-e2e/**`, G7), `v2/tools/arch/src/rules/import-sites.ts` (only if its `child_process` row lacks `tools/console-e2e/e2e`; plan 01c's row already lists it, G7, contracts §3.9)
- Test: `v2/tools/console-e2e/e2e/totp.spec.ts`, `v2/tools/console-e2e/e2e/smoke.spec.ts`

**Interfaces:**
- Consumes: from plan 01a/01b, `@jeeta/test-kit` (contracts §3.8): `requireDocker()`, `startPostgres(): Promise<PgContainer>` (`adminUrl`), `startNats(): Promise<NatsContainer>` (`url`, `monitorUrl`, `seeds[principal]`), `removeTestContainers()`. From `pg` (catalog 8.23.1): `new Client({ connectionString })` for `CREATE DATABASE`. From plans 02 and 03, each service's Prisma CLI `services/<svc>/node_modules/.bin/prisma migrate deploy --config prisma.config.ts` (the service's `migrate:up`; its `prisma.config.ts` reads `DATABASE_URL`, contracts §9.2). From plan 02, the built `services/auth/dist/composition/main.js` and `dist/composition/seed-operator.js up` (`AuthSeedEnvSchema`: `DATABASE_URL_FILE`, `AUTH_SEED_OPERATOR_EMAIL`, `AUTH_SEED_OPERATOR_PASSWORD_FILE`). From plan 03, the built `services/monitor/dist/composition/main.js` (`MonitorEnvSchema`, contracts §6.6(a)). Each built service gets a plain `postgresql://…/e2e_<svc>` URL and binds Prisma to `public` (`createPrismaClient(url, { max })`, no schema: contracts §9.2, D82). This plan's gateway (Task 14) and console build (Task 22). Everything answers `GET /health/ready` on its `HTTP_PORT`.
- Produces: package `@jeeta/console-e2e` with scripts `typecheck` and `e2e` (deliberately no `test` script, so the root `pnpm test` never needs Docker or a browser); `totpCode(key, step, digits?)`, `totpStep(ms)`, `base32Decode(s)`; `startStack(): Promise<Stack>`.

- [ ] **Step 1: Write the failing tests**

`v2/tools/console-e2e/package.json`:

```json
{
  "name": "@jeeta/console-e2e",
  "version": "0.0.0",
  "private": true,
  "scripts": {
    "typecheck": "tsc -p tsconfig.json --noEmit",
    "e2e": "playwright test"
  },
  "devDependencies": {
    "@jeeta/test-kit": "workspace:*",
    "@playwright/test": "catalog:",
    "@types/node": "catalog:",
    "@types/pg": "catalog:",
    "pg": "catalog:",
    "typescript": "catalog:"
  }
}
```

`v2/tools/console-e2e/tsconfig.json` (resolves `@jeeta/test-kit` through its built `dist` types, so run `pnpm build` first; `skipLibCheck` keeps the kit's Jest-typed declarations out of this check):

```json
{
  "compilerOptions": {
    "target": "es2023",
    "lib": ["es2023", "dom"],
    "module": "node16",
    "moduleResolution": "node16",
    "strict": true,
    "noUncheckedIndexedAccess": true,
    "skipLibCheck": true,
    "noEmit": true,
    "types": ["node"]
  },
  "include": ["playwright.config.ts", "e2e"]
}
```

`v2/tools/console-e2e/.gitignore`:

```gitignore
test-results/
playwright-report/
```

`v2/tools/console-e2e/playwright.config.ts`:

```ts
import { defineConfig } from '@playwright/test';

/** One worker, one browser: the smoke shares one stack (started by global-setup, torn down by its returned function). */
export default defineConfig({
  testDir: './e2e',
  timeout: 240_000,
  expect: { timeout: 15_000 },
  workers: 1,
  retries: 0,
  forbidOnly: true,
  reporter: [['list']],
  outputDir: './test-results/artifacts',
  globalSetup: './e2e/global-setup.ts',
  use: {
    browserName: 'chromium',
    ignoreHTTPSErrors: true,          // the local front's self-signed certificate
    locale: 'tr-TR',
    timezoneId: 'Europe/Istanbul',
    trace: 'retain-on-failure',
  },
});
```

`v2/tools/console-e2e/e2e/global-setup.ts`:

```ts
import { startStack } from './support/stack';

/** Starts the stack once; the env vars reach the test worker (Playwright starts it after this returns). */
export default async function globalSetup(): Promise<() => Promise<void>> {
  const stack = await startStack();
  process.env['JEETA_E2E_BASE_URL'] = stack.baseUrl;
  process.env['JEETA_E2E_AUTH_PID'] = String(stack.authPid);
  process.env['JEETA_E2E_NTFY_URL'] = stack.ntfyUrl;
  return () => stack.stop();
}
```

`v2/tools/console-e2e/e2e/totp.spec.ts`:

```ts
import { expect, test } from '@playwright/test';
import { base32Decode, totpCode, totpStep } from './support/totp';

test('the test TOTP helper matches RFC 6238 (SHA-1) and RFC 4648 base32', () => {
  const key = Buffer.from('12345678901234567890', 'ascii');
  expect(totpCode(key, totpStep(59_000), 8)).toBe('94287082');
  expect(totpCode(key, totpStep(1_111_111_109_000), 8)).toBe('07081804');
  expect(totpCode(key, totpStep(2_000_000_000_000), 8)).toBe('69279037');
  expect(totpCode(key, totpStep(59_000))).toBe('287082');
  expect(base32Decode('GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ').toString('ascii')).toBe('12345678901234567890');
  expect(() => base32Decode('GEZ1')).toThrow('not base32');
});
```

`v2/tools/console-e2e/e2e/smoke.spec.ts`:

```ts
import { expect, test, type Page } from '@playwright/test';
import { OPERATOR_EMAIL, OPERATOR_PASSWORD } from './support/operator';
import { base32Decode, totpCode, totpStep } from './support/totp';

const env = (name: string): string => {
  const v = process.env[name];
  if (v === undefined || v === '') throw new Error(`${name} is not set: run the smoke through playwright.config.ts (global setup)`);
  return v;
};

async function passwordStep(page: Page): Promise<void> {
  await page.getByLabel('E-posta').fill(OPERATOR_EMAIL);
  await page.getByLabel('Parola').fill(OPERATOR_PASSWORD);
  await page.getByRole('button', { name: 'Giriş yap' }).click();
}

/** A code of a later 30 s step than `usedStep`: auth refuses a step twice (AUTH_TOTP_REPLAYED, spec §7.1). */
async function codeAfter(key: Buffer, usedStep: number): Promise<string> {
  while (totpStep(Date.now()) <= usedStep) await new Promise((r) => setTimeout(r, 500));
  return totpCode(key, totpStep(Date.now()));
}

test('first login, live board, step-up with the same key, alert channel, auth killed → red within 8 s', async ({ page }) => {
  await page.goto(env('JEETA_E2E_BASE_URL'));

  // 1. first login: enrol, keep the backup codes, log in again with one of them
  await passwordStep(page);
  const secretText = await page.getByText(/^[A-Z2-7]{4}( [A-Z2-7]{4}){7}$/).textContent();
  const key = base32Decode((secretText ?? '').replace(/ /g, ''));
  const enrolStep = totpStep(Date.now());
  await page.getByLabel('Uygulamadaki ilk kod').fill(totpCode(key, enrolStep));
  await page.getByRole('button', { name: 'Doğrula ve etkinleştir' }).click();
  await expect(page.getByText('Yedek kodlar yalnız bir kez gösterilir')).toBeVisible();
  const backupCodes = (await page.getByRole('listitem').allTextContents()).filter((t) => /^[0-9a-f]{10}$/.test(t));
  expect(backupCodes).toHaveLength(10);
  await page.getByRole('button', { name: 'Kodları kaydettim' }).click();
  await expect(page.getByText('İki adımlı doğrulama kuruldu.', { exact: false })).toBeVisible();
  await passwordStep(page);
  await page.getByRole('button', { name: 'Yedek kod kullan' }).click();
  await page.getByLabel('Yedek kod').fill(backupCodes[0] ?? '');
  await page.getByRole('button', { name: 'Doğrula' }).click();

  // 2. the board is live and draws the monitor's view of auth
  await expect(page.getByRole('navigation', { name: 'Ana menü' })).toBeVisible();
  await expect(page.getByText('Akış canlı', { exact: true })).toBeVisible({ timeout: 20_000 });
  const authRow = page.getByRole('region', { name: 'Servisler' }).getByRole('row').filter({ hasText: 'Kimlik (auth)' });
  await expect(authRow.getByText('çalışıyor', { exact: true })).toBeVisible({ timeout: 90_000 });

  // 3. step-up: refused once, then resent with the same Idempotency-Key after the TOTP
  const riskPosts: Array<{ key: string | null; status: number }> = [];
  page.on('response', (r) => {
    if (r.request().method() === 'POST' && new URL(r.url()).pathname === '/api/auth/risk-acceptance') {
      riskPosts.push({ key: r.request().headers()['idempotency-key'] ?? null, status: r.status() });
    }
  });
  await page.getByRole('link', { name: 'Kurulum' }).click();
  const risk = page.getByRole('region', { name: 'Meta riski kabul kaydı' });
  await risk.getByLabel('Okudum, anladım ve işletme adına kabul ediyorum').check();
  await risk.getByRole('button', { name: 'Riski kabul et' }).click();
  const dialog = page.getByRole('dialog', { name: 'Doğrulama gerekiyor' });
  await expect(dialog).toBeVisible();
  await dialog.getByLabel('Doğrulama kodu').fill(await codeAfter(key, enrolStep));
  await dialog.getByRole('button', { name: 'Doğrula' }).click();
  await expect(risk.getByText('Kabul kaydedildi.')).toBeVisible();
  expect(riskPosts.map((p) => p.status)).toEqual([403, 200]);
  expect(riskPosts[0]?.key).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
  expect(riskPosts[1]?.key).toBe(riskPosts[0]?.key);

  // 4. an alert channel inside the 300 s step-up window: saved, no second prompt
  const ntfy = page.getByRole('region', { name: 'ntfy' });
  await ntfy.getByLabel('Sunucu adresi (https)').fill(env('JEETA_E2E_NTFY_URL'));
  await ntfy.getByLabel('Konu').fill('jeeta-e2e');
  await ntfy.getByRole('button', { name: 'Kaydet' }).click();
  await expect(ntfy.getByText(/^ntfy kaydedildi/)).toBeVisible({ timeout: 30_000 });
  await expect(dialog).toBeHidden();
  await expect(ntfy.getByText('açık', { exact: true })).toBeVisible();

  // 5. auth dies: the monitor's heartbeat rule turns its row red within 8 s. First the monitor's own 60 s warm-up
  //    (spec §9.3) must be over, or the measurement would depend on how fast steps 1–4 ran.
  await page.getByRole('link', { name: 'Canlı pano' }).click();
  await expect(page.getByText('Monitör yeni başladı; ilk dakikada bazı değerler bilinmiyor görünür.')).toBeHidden({ timeout: 90_000 });
  await expect(authRow.getByText('çalışıyor', { exact: true })).toBeVisible();
  process.kill(Number(env('JEETA_E2E_AUTH_PID')), 'SIGKILL');
  await expect(authRow.getByText('düştü', { exact: true })).toBeVisible({ timeout: 8_000 });
  await expect(page.getByText('Akış canlı', { exact: true })).toBeVisible();   // auth's death does not throw the operator off
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm install && pnpm --filter @jeeta/console-e2e exec playwright install chromium && pnpm --filter @jeeta/console-e2e e2e`
Expected: FAIL before any test runs: `Error: Cannot find module './support/stack'` (from `e2e/global-setup.ts`).

- [ ] **Step 3: Implement**

`v2/tools/console-e2e/e2e/support/operator.ts`:

```ts
/** The seeded operator of the smoke (synthetic; the domain is reserved for examples). */
export const OPERATOR_EMAIL = 'operator@example.com';
export const OPERATOR_PASSWORD = 'e2e operator passphrase 2026';
```

`v2/tools/console-e2e/e2e/support/totp.ts`:

```ts
import { createHmac } from 'node:crypto';

const ALPHABET = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';

/** RFC 4648 base32 (no padding needed); the secret the console shows. */
export function base32Decode(s: string): Buffer {
  let bits = 0;
  let value = 0;
  const out: number[] = [];
  for (const ch of s.replace(/[\s=]/g, '').toUpperCase()) {
    const i = ALPHABET.indexOf(ch);
    if (i < 0) throw new Error(`not base32: ${ch}`);
    value = (value << 5) | i;
    bits += 5;
    if (bits >= 8) {
      bits -= 8;
      out.push((value >> bits) & 0xff);
      value &= (1 << bits) - 1;
    }
  }
  return Buffer.from(out);
}

export const totpStep = (nowMs: number): number => Math.floor(nowMs / 30_000);

/** RFC 6238 with HMAC-SHA-1 and 30 s steps (what authenticator apps and plan 02 use). */
export function totpCode(key: Buffer, step: number, digits = 6): string {
  const msg = Buffer.alloc(8);
  msg.writeBigUInt64BE(BigInt(step));
  const h = createHmac('sha1', key).update(msg).digest();
  const off = (h[h.length - 1] ?? 0) & 0x0f;
  const bin = (((h[off] ?? 0) & 0x7f) << 24) | ((h[off + 1] ?? 0) << 16) | ((h[off + 2] ?? 0) << 8) | (h[off + 3] ?? 0);
  return String(bin % 10 ** digits).padStart(digits, '0');
}
```

`v2/tools/console-e2e/e2e/support/https.ts`:

```ts
import { request as httpRequest } from 'node:http';
import { createServer as createHttpsServer, type Server } from 'node:https';

export interface Listening {
  url: string;
  close(): Promise<void>;
}
interface Tls {
  key: Buffer;
  cert: Buffer;
}

function listen(server: Server, port: number): Promise<Listening> {
  return new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, '127.0.0.1', () => resolve({
      url: `https://127.0.0.1:${port}`,
      close: () => new Promise((r) => {
        server.closeAllConnections();
        server.close(() => r());
      }),
    }));
  });
}

/** The console's HTTPS origin in front of the gateway's plain HTTP (in production, cloudflared plays this part).
 *  Streams both ways without buffering, so the SSE stream passes through as it is written. */
export function startHttpsFront(o: Tls & { port: number; target: { host: string; port: number } }): Promise<Listening> {
  const server = createHttpsServer({ key: o.key, cert: o.cert }, (req, res) => {
    const upstream = httpRequest({ host: o.target.host, port: o.target.port, method: req.method, path: req.url, headers: req.headers }, (up) => {
      res.writeHead(up.statusCode ?? 502, up.headers);
      up.pipe(res);
    });
    upstream.on('error', () => {
      if (!res.headersSent) res.writeHead(502);
      res.end();
    });
    res.on('close', () => upstream.destroy());
    req.pipe(upstream);
  });
  return listen(server, o.port);
}

/** A stand-in for an ntfy server: accepts every publish and remembers it. */
export function startFakeNtfy(o: Tls & { port: number }): Promise<Listening & { requests: string[] }> {
  const requests: string[] = [];
  const server = createHttpsServer({ key: o.key, cert: o.cert }, (req, res) => {
    requests.push(`${req.method ?? 'GET'} ${req.url ?? '/'}`);
    req.resume();
    req.on('end', () => {
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ id: 'e2e', time: Math.floor(Date.now() / 1000), event: 'message', topic: 'jeeta-e2e' }));
    });
  });
  return listen(server, o.port).then((l) => ({ ...l, requests }));
}
```

`v2/tools/console-e2e/e2e/support/stack.ts`:

```ts
import { execFileSync, spawn, type ChildProcess } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { createWriteStream, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { removeTestContainers, requireDocker, startNats, startPostgres } from '@jeeta/test-kit';
import { Client } from 'pg';
import { startFakeNtfy, startHttpsFront, type Listening } from './https';
import { OPERATOR_EMAIL, OPERATOR_PASSWORD } from './operator';

/** v2/ (this file is v2/tools/console-e2e/e2e/support/stack.ts). */
const V2 = resolve(__dirname, '../../../..');
const LOG_DIR = resolve(__dirname, '../../test-results/logs');

export interface Stack {
  baseUrl: string;
  authPid: number;
  ntfyUrl: string;
  stop(): Promise<void>;
}

const freePort = (): Promise<number> => new Promise((res, rej) => {
  const s = createServer();
  s.once('error', rej);
  s.listen(0, '127.0.0.1', () => {
    const a = s.address();
    const port = typeof a === 'object' && a !== null ? a.port : 0;
    s.close(() => res(port));
  });
});

async function waitReady(url: string, label: string, child: ChildProcess, timeoutMs = 120_000): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  let last = 'no answer';
  while (Date.now() < deadline) {
    if (child.exitCode !== null || child.signalCode !== null) {
      throw new Error(`${label} exited (${child.exitCode ?? child.signalCode}) before it was ready; see ${join(LOG_DIR, `${label}.log`)}`);
    }
    try {
      const r = await fetch(url);
      if (r.ok) return;
      last = `${r.status} ${await r.text()}`;
    } catch (e) {
      last = (e as Error).message;
    }
    await new Promise((r) => setTimeout(r, 500));
  }
  throw new Error(`${label} never became ready at ${url} (last: ${last}); see ${join(LOG_DIR, `${label}.log`)}`);
}

function spawnService(label: string, entry: string, env: Record<string, string>): ChildProcess {
  const log = createWriteStream(join(LOG_DIR, `${label}.log`));
  const child = spawn(process.execPath, [entry], {
    cwd: dirname(dirname(dirname(entry))),     // services/<svc> (entry is services/<svc>/dist/composition/main.js)
    env: { PATH: process.env['PATH'] ?? '', ...env },
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  child.stdout?.pipe(log);
  child.stderr?.pipe(log);
  return child;
}

const exited = (c: ChildProcess): boolean => c.exitCode !== null || c.signalCode !== null;
async function stopChild(c: ChildProcess): Promise<void> {
  if (exited(c)) return;
  const done = new Promise<void>((r) => c.once('exit', () => r()));
  c.kill('SIGTERM');
  const timer = setTimeout(() => c.kill('SIGKILL'), 25_000);
  await done;
  clearTimeout(timer);
}

/** One database per spawned service, migrated in its `public` schema. The built services bind Prisma to `public`
 *  (createPrismaClient(url, { max }) without a schema: contracts §9.2, D82), so a per-suite schema URL
 *  (createTestSchema's runtimeUrl) would leave every model query on a missing `public.<table>`. The container is new
 *  for every run, so the database never exists yet. Returns the plain URL the service reads from DATABASE_URL_FILE. */
async function createServiceDatabase(adminUrl: string, service: 'auth' | 'monitor'): Promise<string> {
  const database = `e2e_${service}`;
  const admin = new Client({ connectionString: adminUrl });
  await admin.connect();
  try {
    await admin.query(`CREATE DATABASE "${database}"`);
  } finally {
    await admin.end();
  }
  const u = new URL(adminUrl);
  u.pathname = `/${database}`;
  u.search = '';
  const url = u.toString();
  const serviceDir = join(V2, 'services', service);
  // The service's own migrate:up (contracts §3.4 migrateUp spawns the same command; console-e2e may not import
  // @jeeta/persistence-pg, rule console-e2e-no-service-code). prisma.config.ts reads DATABASE_URL (§9.2).
  execFileSync(join(serviceDir, 'node_modules/.bin/prisma'), ['migrate', 'deploy', '--config', 'prisma.config.ts'], {
    cwd: serviceDir,
    env: { ...process.env, DATABASE_URL: `${url}?schema=public` },
    stdio: 'pipe',
  });
  return url;
}

/** NATS + PostgreSQL containers, the built auth, monitor and gateway, an HTTPS front and a fake ntfy. */
export async function startStack(): Promise<Stack> {
  await requireDocker();
  mkdirSync(LOG_DIR, { recursive: true });
  const dir = mkdtempSync(join(tmpdir(), 'jeeta-console-e2e-'));
  const secret = (name: string, content: string | Uint8Array): string => {
    const p = join(dir, name);
    writeFileSync(p, content, { mode: 0o400 });
    return p;
  };
  const keyRing = (): string => `k1:${randomBytes(32).toString('base64')}`;
  const children: ChildProcess[] = [];
  const servers: Listening[] = [];
  const stop = async (): Promise<void> => {
    for (const c of [...children].reverse()) await stopChild(c);
    for (const s of servers) await s.close();
    await removeTestContainers();
  };

  try {
    execFileSync('openssl', [
      'req', '-x509', '-newkey', 'ec', '-pkeyopt', 'ec_paramgen_curve:prime256v1', '-nodes', '-days', '2',
      '-subj', '/CN=127.0.0.1', '-addext', 'subjectAltName=IP:127.0.0.1', '-keyout', join(dir, 'tls.key'), '-out', join(dir, 'tls.crt'),
    ], { stdio: 'ignore' });
    const tls = { key: readFileSync(join(dir, 'tls.key')), cert: readFileSync(join(dir, 'tls.crt')) };

    const pg = await startPostgres();
    const nats = await startNats();
    const authDbUrl = await createServiceDatabase(pg.adminUrl, 'auth');
    const monitorDbUrl = await createServiceDatabase(pg.adminUrl, 'monitor');
    const [authPort, monitorPort, gatewayPort, frontPort, ntfyPort] = await Promise.all([freePort(), freePort(), freePort(), freePort(), freePort()]);
    const origin = `https://127.0.0.1:${frontPort}`;
    const common = { NODE_ENV: 'test', LOG_LEVEL: 'info', HTTP_HOST: '127.0.0.1', NATS_URL: nats.url };

    const authEnv = {
      ...common, HTTP_PORT: String(authPort), SERVICE_INSTANCE: 'auth-e2e',
      NATS_NKEY_SEED_FILE: secret('auth_nats_seed', nats.seeds.auth),
      DATABASE_URL_FILE: secret('auth_database_url', authDbUrl),
      AUTH_SECRET_KEYS_FILE: secret('auth_secret_keys', keyRing()),
    };
    execFileSync(process.execPath, [join(V2, 'services/auth/dist/composition/seed-operator.js'), 'up'], {
      env: {
        PATH: process.env['PATH'] ?? '', DATABASE_URL_FILE: authEnv.DATABASE_URL_FILE,
        AUTH_SEED_OPERATOR_EMAIL: OPERATOR_EMAIL, AUTH_SEED_OPERATOR_PASSWORD_FILE: secret('seed_password', OPERATOR_PASSWORD),
      },
      stdio: 'pipe',
    });
    const auth = spawnService('auth', join(V2, 'services/auth/dist/composition/main.js'), authEnv);
    children.push(auth);
    await waitReady(`http://127.0.0.1:${authPort}/health/ready`, 'auth', auth);

    const stateDir = join(dir, 'monitor-state');
    const jobsDir = join(dir, 'jobs');
    mkdirSync(stateDir);
    mkdirSync(jobsDir);
    const monitor = spawnService('monitor', join(V2, 'services/monitor/dist/composition/main.js'), {
      ...common, HTTP_PORT: String(monitorPort), SERVICE_INSTANCE: 'monitor-e2e',
      NATS_NKEY_SEED_FILE: secret('monitor_nats_seed', nats.seeds.monitor),
      DATABASE_URL_FILE: secret('monitor_database_url', monitorDbUrl),
      MONITOR_SECRET_KEYS_FILE: secret('monitor_secret_keys', keyRing()),
      MONITOR_STATE_DIR: stateDir, MONITOR_DISK_PATHS: stateDir, MONITOR_JOBS_DIR: jobsDir, MONITOR_CONSOLE_URL: origin,
      MONITOR_NATS_MONITOR_URL: nats.monitorUrl, MONITOR_NETWORK_TARGETS: `127.0.0.1:${new URL(nats.url).port}`,
      MONITOR_PROBE_EMAIL_PROVIDER_CLASS: 'small', MONITOR_PROBE_EMAIL_DAILY_SEND_LIMIT: '500',
      NODE_EXTRA_CA_CERTS: join(dir, 'tls.crt'),   // the fake ntfy's self-signed certificate
    });
    children.push(monitor);
    await waitReady(`http://127.0.0.1:${monitorPort}/health/ready`, 'monitor', monitor);

    const gateway = spawnService('gateway', join(V2, 'services/gateway/dist/composition/main.js'), {
      ...common, HTTP_PORT: String(gatewayPort), SERVICE_INSTANCE: 'gateway-e2e',
      NATS_NKEY_SEED_FILE: secret('gateway_nats_seed', nats.seeds.gateway),
      GATEWAY_PUBLIC_ORIGIN: origin, GATEWAY_CONSOLE_DIR: join(V2, 'console/dist'), GATEWAY_JWKS_CACHE_FILE: join(dir, 'jwks.json'),
      GATEWAY_CF_ACCESS_TEAM_DOMAIN: 'jeeta-test.cloudflareaccess.com', GATEWAY_CF_ACCESS_AUD: 'aud-tag-0123456789abcdef',
      GATEWAY_CF_ACCESS_REQUIRED: 'false', GATEWAY_MONITOR_HTTP_URL: `http://127.0.0.1:${monitorPort}`,
    });
    children.push(gateway);
    await waitReady(`http://127.0.0.1:${gatewayPort}/health/ready`, 'gateway', gateway);

    const front = await startHttpsFront({ ...tls, port: frontPort, target: { host: '127.0.0.1', port: gatewayPort } });
    servers.push(front);
    const ntfy = await startFakeNtfy({ ...tls, port: ntfyPort });
    servers.push(ntfy);
    if (auth.pid === undefined) throw new Error('auth has no pid');
    return { baseUrl: front.url, authPid: auth.pid, ntfyUrl: ntfy.url, stop };
  } catch (e) {
    await stop();
    throw e;
  }
}
```

Wiring (G7):

- `v2/.dependency-cruiser.cjs`: add to `forbidden`:
  ```js
  {
    name: 'console-e2e-no-service-code',
    comment: 'G7: the smoke spawns the built services; of the workspace it imports only the test kit, contracts and kernel',
    severity: 'error',
    from: { path: '^tools/console-e2e/' },
    to: { path: '^(services|console)/|^libs/(?!(test-kit|contracts|kernel)/)' },
  },
  ```
- `v2/eslint.config.mjs`: add `'tools/console-e2e/**'` next to `'console/**'` in the first `{ ignores: [...] }` object. The specs are type-checked by `pnpm --filter @jeeta/console-e2e typecheck`.
- `v2/tools/arch/src/rules/import-sites.ts` (rule 5, contracts §3.9: `node:child_process` is allowed in `tools/console-e2e/e2e/**`; `e2e/` is not a test path for the detector, so `stack.ts` would otherwise fail `single-import-sites.arch.spec.ts`): plan 01c's Task 12 (`importSiteRows`, rule 5) already lists the site, so the row of `name: 'child_process'` ends
  ```ts
          'libs/test-kit/src/docker.ts', 'tools/browser-smoke/src', 'tools/arch/src', 'tools/console-e2e/e2e', 'tools/email-e2e/src'),
  ```
  and `grep -c "'tools/console-e2e/e2e'" tools/arch/src/rules/import-sites.ts` prints `1`: then this file is not changed. Only if it prints `0` (a tree built from an older plan 01c whose row ends `'tools/arch/src'),`), insert `'tools/console-e2e/e2e'` into that `at(…)` call right after `'tools/arch/src'`, so the line reads as above without `'tools/email-e2e/src'` until plan 09 adds it. Nothing else of the file changes.

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm install && pnpm build && pnpm --filter @jeeta/console build && pnpm --filter @jeeta/console-e2e typecheck && pnpm --filter @jeeta/console-e2e e2e`
Expected: typecheck silent; Playwright prints `✓  1 [chromium] › e2e/smoke.spec.ts:…` and `✓  2 [chromium] › e2e/totp.spec.ts:…`, then `2 passed`. Afterwards `docker ps -a --filter label=jeeta-v2-test=1 -q` prints nothing, and `test-results/logs/{auth,monitor,gateway}.log` hold the three services' JSON logs. If the smoke fails, read those logs before changing any code: a service that never became ready names itself in the error.

Then: `pnpm arch && pnpm arch:test && pnpm lint`. Expected: all three exit 0; `single-import-sites.arch.spec.ts` passes `v2 holds the rule` with `tools/console-e2e/e2e/support/stack.ts` importing `node:child_process`. Check the row: `grep -c "'tools/console-e2e/e2e'" tools/arch/src/rules/import-sites.ts` prints `1`.

- [ ] **Step 5: Commit**

```bash
cd ..
git add v2/tools/console-e2e v2/pnpm-lock.yaml v2/.dependency-cruiser.cjs v2/eslint.config.mjs v2/tools/arch/src/rules/import-sites.ts
git commit -m "test(v2-console): add the Playwright smoke against real NATS, PostgreSQL, auth, monitor and gateway"
cd v2
```

### Task 24: CI lane `console`, the §11 pins, and the full verification

This task adds the `console` job that plan 01c's workflow leaves to this plan (X14), and writes the pins of G1 into contracts §11, so later plans read them from the document. It then runs every gate of this plan at once, including the gateway image, which needs the console build, so Task 16 could only check its compose wiring. It ends with what this plan deliberately leaves to others.

**Files:**
- Modify: `.github/workflows/v2-ci.yml` (job `console`), `docs/v2/contracts.md` (§11.2, §11.3 b.1, §11.6, per G1)

**Interfaces:**
- Consumes: plan 01c's workflow (jobs start with `actions/checkout@v5` and `./.github/actions/v2-setup`; `defaults.run.working-directory: v2`); every package of Tasks 1–23.
- Produces: the CI lane `console (unit + Playwright)`; contracts §11 listing the console stack and `cloudflared`.

- [ ] **Step 1: Write the failing checks**

From the repository root:

```bash
grep -c '^  console:$' .github/workflows/v2-ci.yml
grep -c '@playwright/test | 1.61.0' docs/v2/contracts.md
grep -c 'cloudflare/cloudflared:2026.9.3' docs/v2/contracts.md
```

- [ ] **Step 2: Run them and see them fail**

Run: the three commands above.
Expected: each prints `0` and exits 1. Neither the lane nor the pins exist yet.

- [ ] **Step 3: Implement, then run the whole verification**

Append to `jobs:` in `.github/workflows/v2-ci.yml`, after the last job and at the same indentation:

```yaml
  console:
    name: console (unit + Playwright)
    runs-on: ubuntu-24.04
    timeout-minutes: 30
    steps:
      - uses: actions/checkout@v5
      - uses: ./.github/actions/v2-setup
      - name: Docker is required (the smoke starts NATS and PostgreSQL on random loopback ports)
        run: docker version
      - run: pnpm --filter @jeeta/console typecheck
      - run: pnpm --filter @jeeta/console test
      - run: pnpm build
      - run: pnpm --filter @jeeta/console build
      - run: pnpm --filter @jeeta/console-e2e typecheck
      - name: Chromium for Playwright (the revision @playwright/test 1.61.0 expects)
        run: pnpm --filter @jeeta/console-e2e exec playwright install --with-deps chromium
      - name: Playwright smoke against NATS, PostgreSQL, auth, monitor and gateway
        run: pnpm --filter @jeeta/console-e2e e2e
      - name: the services' logs when the smoke failed
        if: failure()
        run: tail -n 200 tools/console-e2e/test-results/logs/*.log
```

In the header comment of the workflow, replace `# Lanes added by the plans that own their subject: console unit + Playwright (plan 04), emulator` with `# Lanes added by the plans that own their subject: console unit + Playwright (plan 04, job "console"), emulator`. If that comment line reads differently, leave the comment as it is.

In `docs/v2/contracts.md` (G1):

1. §11.2 "npm packages" table: after the row that starts with `| typescript-eslint |`, insert:

   ```markdown
   | react, react-dom | 18.3.1 | console (plan 04: v1's resolved versions, spec §7.8) | |
   | @types/react, @types/react-dom | 18.3.31, 18.3.7 | console dev | |
   | @tanstack/react-query | 5.101.0 | console | |
   | @tanstack/react-table | 8.21.3 | console (kit `DataTable`) | |
   | zustand | 4.5.7 | console (kit theme store) | |
   | class-variance-authority, clsx, tailwind-merge | 0.7.1, 2.1.1, 3.6.0 | console kit | |
   | lucide-react | 0.303.0 | console kit | |
   | sonner | 1.7.4 | console kit `Toast.tsx` (copied with its test; not exported, not bundled: it injects a `<style>` the CSP refuses) | |
   | @radix-ui/react-avatar 1.1.12, -checkbox 1.3.4, -dialog 1.1.16, -dropdown-menu 2.1.17, -label 2.1.9, -popover 1.1.16, -radio-group 1.4.0, -scroll-area 1.2.11, -select 2.3.0, -separator 1.1.9, -slot 1.2.5, -switch 1.3.0, -tabs 1.1.14, -tooltip 1.2.9 | as listed | console kit | |
   | @fontsource/inter, @fontsource/outfit | 5.3.0, 5.3.0 | console (fonts served by the gateway) | |
   | @vitejs/plugin-react | 4.7.0 | console dev (`vite` 5.4.21 is plan 01a's pin) | |
   | vitest, jsdom | 2.1.9, 29.1.1 | console dev | |
   | @testing-library/dom, jest-dom, react, user-event | 10.4.1, 6.9.1, 16.3.2, 14.6.1 | console dev | |
   | axe-core | 4.12.1 | console dev | |
   | tailwindcss, tailwindcss-animate, postcss, autoprefixer | 3.4.19, 1.0.7, 8.5.15, 10.5.0 | console dev | |
   | @playwright/test | 1.61.0 | `tools/console-e2e` (Chromium from `playwright install chromium`) | |
   ```

2. §11.2 "Docker images" table: after the `node:24.21.0-bookworm-slim` row, insert
   `| \`cloudflare/cloudflared:2026.9.3\` | \`sha256:072c067d25ccbe61d46e18f0d0723255f2bb5304f7317caa95b27031520ff92c\` | the console tunnel (plan 04): user 65532, entrypoint \`cloudflared --no-autoupdate\`, \`tunnel run --token-file\`, \`tunnel --metrics <addr> ready\` |`
3. §11.3 b.1: under `packages:` add the line `  - console` after the last entry. At the end of `catalog:`, after `  typescript-eslint: 8.71.0`, insert the YAML block of Task 17 Step 3 exactly as it stands in `v2/pnpm-workspace.yaml` (from `  # console (plan 04): v1's resolved versions, spec §7.8` to `  '@playwright/test': 1.61.0`).
4. §11.6 "Pinning": replace `plan **04** the console stack (React, Vite, Tailwind, Vitest, React Query, Playwright);` with `plan **04** the console stack (React, Vite, Tailwind, Vitest, React Query, Playwright) and the cloudflared image — done (§11.2);`.

Then run the whole verification from `v2/`:

```bash
pnpm install --frozen-lockfile
pnpm check:catalog
pnpm contracts:check
pnpm build
pnpm typecheck
pnpm lint
pnpm arch
pnpm arch:test
pnpm test
pnpm --filter @jeeta/gateway test:contract
pnpm --filter @jeeta/console build
pnpm --filter @jeeta/console-e2e typecheck
pnpm --filter @jeeta/console-e2e exec playwright install chromium
pnpm --filter @jeeta/console-e2e e2e
docker compose -f deploy/compose/compose.yaml config --services | grep -E '^(gateway|cloudflared)$'
```

The gateway image (Task 16), built and run standalone from `v2/`. There is no NATS here, so the bus never connects. The container runs as the invoking user (`--user`), because `readSecretFile` accepts only a 0400 file and the seed file below belongs to that user; the image's own user is checked with `inspect`:

```bash
docker build -f services/gateway/Dockerfile --target runtime -t jeeta-v2/gateway:plan04-check .
docker image inspect -f '{{.Config.User}}' jeeta-v2/gateway:plan04-check
docker run --rm --entrypoint ls jeeta-v2/gateway:plan04-check /app/console
CHECK=$(mktemp -d)
cat > "$CHECK/seed.cjs" <<'EOF'
// A valid NATS user nkey seed (base32 of the prefix, 32 random bytes and CRC-16/XMODEM), without the nkeys library.
const { randomBytes } = require('node:crypto');
const A = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
const crc16 = (buf) => { let c = 0; for (const b of buf) { c ^= b << 8; for (let i = 0; i < 8; i++) c = c & 0x8000 ? ((c << 1) ^ 0x1021) & 0xffff : (c << 1) & 0xffff; } return c; };
const b32 = (buf) => { let bits = 0, v = 0, out = ''; for (const b of buf) { v = (v << 8) | b; bits += 8; while (bits >= 5) { out += A[(v >>> (bits - 5)) & 31]; bits -= 5; } v &= (1 << bits) - 1; } return bits > 0 ? out + A[(v << (5 - bits)) & 31] : out; };
const user = 20 << 3;
const raw = Buffer.concat([Buffer.from([(18 << 3) | (user >> 5), (user & 31) << 3]), randomBytes(32)]);
const c = crc16(raw);
process.stdout.write(b32(Buffer.concat([raw, Buffer.from([c & 0xff, c >> 8])])));
EOF
node "$CHECK/seed.cjs" > "$CHECK/nats_seed" && chmod 0400 "$CHECK/nats_seed"
docker run -d --name jeeta-v2-gateway-check --label jeeta-v2-test=1 --user "$(id -u):$(id -g)" --read-only --tmpfs /tmp \
  -p 127.0.0.1::4100 -v "$CHECK/nats_seed:/run/secrets/nats_seed:ro" \
  -e NATS_URL=nats://127.0.0.1:4222 -e NATS_NKEY_SEED_FILE=/run/secrets/nats_seed -e GATEWAY_JWKS_CACHE_FILE=/tmp/jwks.json \
  -e GATEWAY_PUBLIC_ORIGIN=https://console.example.com -e GATEWAY_CF_ACCESS_TEAM_DOMAIN=example-team.cloudflareaccess.com \
  -e GATEWAY_CF_ACCESS_AUD=aud-tag-0123456789abcdef \
  jeeta-v2/gateway:plan04-check
PORT=$(docker port jeeta-v2-gateway-check 4100/tcp | head -n 1 | cut -d: -f2)
for i in $(seq 1 30); do curl -sf "http://127.0.0.1:$PORT/health/live" > /dev/null && break; sleep 1; done
curl -s -o /dev/null -w 'live %{http_code}\n' "http://127.0.0.1:$PORT/health/live"
curl -s -o /dev/null -w 'ready %{http_code}\n' "http://127.0.0.1:$PORT/health/ready"
curl -s "http://127.0.0.1:$PORT/"; echo
curl -s -D - -o /dev/null "http://127.0.0.1:$PORT/" | grep -iE '^(content-security-policy|x-content-type-options):'
docker stop -t 30 jeeta-v2-gateway-check > /dev/null && docker inspect -f 'exit {{.State.ExitCode}}' jeeta-v2-gateway-check
docker rm jeeta-v2-gateway-check > /dev/null && docker image rm jeeta-v2/gateway:plan04-check > /dev/null && rm -rf "$CHECK"
```

- [ ] **Step 4: See everything pass**

Expected, in order:

- the three Step 1 checks now print `1`, `1`, `1`;
- install exits 0 with no lock-file change; `catalog check OK`; `contracts:check` reports no drift;
- `build`, `typecheck`, `lint` and `arch` exit 0 (`no dependency violations found`);
- `arch:test` passes, and the rule 11 detector (`checkConsoleSafeLinks`) now scans more than 0 `.tsx` files under `console/src` (106 after Task 22) and finds no `href={` outside `SafeLink.tsx` and no `dangerouslySetInnerHTML` (spec §13.2 rule 11; Review Focus 5);
- `pnpm test`: the gateway prints `Test Suites: 24 passed, 24 total`, the console `Test Files  62 passed (62)` and `Tests  266 passed (266)`, and every earlier package stays green;
- `test:contract` for the gateway: `Tests: 4 passed, 4 total`;
- the smoke: `2 passed`, and afterwards `docker ps -a --filter label=jeeta-v2-test=1 -q` prints nothing;
- compose: `gateway` and `cloudflared`;
- the image: `10100:10100`; `assets`, `index.html`, `theme-init.js`; `live 200`; `ready 503` (no JWKS, no Access certificates: readiness is `gateway.jwks` + `gateway.access`); the body of `/` is `{"error":{"code":"GATEWAY_ACCESS_DENIED",…},"requestId":"…"}` (fail closed, D126); both security headers, with the CSP exactly `default-src 'self'; script-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'`; `exit 0` (SIGTERM → graceful shutdown inside the 25 s grace).

If any line differs, fix the task that owns it and run this step again from the top.

- [ ] **Step 5: Commit, then hand off**

```bash
cd ..
git add .github/workflows/v2-ci.yml
git commit -m "ci(v2-ci): add the console lane with the Playwright smoke"
git add docs/v2/contracts.md
git commit -m "docs(v2-console): record the console stack and cloudflared pins in contracts §11"
git push -u origin feat/v2-04-gateway-console
gh pr create --base main --head feat/v2-04-gateway-console --title "feat(v2): gateway and console shell (plan 04)" --body "Plan 04 of Jeeta v2: the gateway (cookies, CSRF, Cloudflare Access check, local JWT verification, step-up, revocation, read-only window, one multiplexed SSE stream), its image with the cloudflared tunnel, and the console shell (login with TOTP enrolment, the live board, Kurulum: alert channels, operator 2FA, Meta risk acceptance), proven by unit, component, contract and a Playwright smoke against real NATS, PostgreSQL, auth, monitor and gateway. Contract additions G2 to G8 are listed in the plan for the contracts owner."
```

The PR body and every commit carry no AI or tool attribution line (Global Constraints).

**Deliberately not in this plan:**

- The **Konuşmalar** screen, the conversation parts of **Kurulum** (mailboxes, probe mailbox, AI profile and knowledge documents, AI notice and privacy link, AI mode) and the **genel durdurma** button: plan 09. The live store already keeps `conversation`, `control` and `device` frames per key, so those screens only read it.
- The **Telefon** screen and every device action (pause, recovery step, version validation, supervised manual input): plan 11.
- The compose smoke of the whole stack and the e-mail end-to-end: plan 09. This plan's smoke runs processes, not compose.
- Machine set-up, creating the tunnel and the Access application, image release and tags: plan 10 and the owner (`docs/runbooks/console-access.md`).
- A TOTP **disable** screen: the route exists (`v2.auth.cmd.totp-disable`, step-up), but the console offers re-enrolment only.
- Toast notifications: sonner is not bundled (CSP); results are shown inline.
- Code-splitting of the console bundle (one ~640 kB chunk; it loads once per session over the tunnel).
- Cross-browser e2e: Chromium only.
- Proof against Cloudflare itself (real Access tokens, SSE through the tunnel, the ~100 s proxy timeout of research X9): the owner's checks 1–7 in the runbook. CI proves Access with locally signed assertions (Task 12) and with the check switched off in the smoke (`GATEWAY_CF_ACCESS_REQUIRED=false`, refused in production).
