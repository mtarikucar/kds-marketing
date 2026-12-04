# Jeeta v2 E-mail End to End (09) Implementation Plan

> **Part 2 of 2** — Tasks 16–20. Every part repeats the plan header; execute the parts in order (part 1 first). The other parts are `2026-10-02-jeeta-v2-09-email-end-to-end.md` and `2026-10-02-jeeta-v2-09-email-end-to-end-part-N.md` in this directory.


> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the e-mail conversation work and be proven end to end: the monitor's e-mail probe (its own SMTP/IMAP client as the customer, the signed marker, single- and three-turn runs, failure classes, the per-channel dead-man ping), the console's Konuşmalar screen, the global-stop button and the e-mail parts of Kurulum, and the compose smoke test that drives the whole stack through the gateway (mail in → conversation → scripted model → reply out through the real lane → read back in the same thread; the IDLE path; takeover in the three race conditions with zero AI sends over 100 runs each; global stop from the console and from the machine).

**Architecture:** The probe is a `ProbeScenario` of the monitor (plan 03's framework) built from ports — `ProbeMailClient` (nodemailer + imapflow, only under `adapters/outbound/mail-client/`), `MailLedgerReader` and `MarkerKeyDistributor` (bus), `ProbeMarkerSigner` (the contracts codec) — plus the two commands plan 03 left open (`set-probe-mailbox`, the probe-marker key). The console screens are new React components on plan 04's shell, API client and live store; every request goes through the existing `HTTP_ROUTES` table, so the gateway needs no new code. The smoke is a test package (`v2/tools/email-e2e`) that builds the real images, generates a compose override (secrets, keys, certificates, GreenMail, a scripted Messages-API stub, a holdable SMTP front for the business side and the same front, stamping `Authentication-Results`, for the probe mailbox) and talks to the stack only over HTTP, SMTP and IMAP, like an operator and a customer would.

**Tech Stack:** Node 24.21.0, pnpm 12.8.1, TypeScript 6.0.3 (`strict`, `noUncheckedIndexedAccess`, `module: node20`), zod 4.6.5, Jest 30.5.2 + @swc/jest 0.2.39, NestJS 11.2.7 (edge only), nodemailer 8.0.11 + @types/nodemailer 7.0.11 + imapflow 2.0.0 (catalog pins of plan 01c), @anthropic-ai/sdk 0.131.0 (plan 08's pin), console: React 18.3.1, @tanstack/react-query 5.101.0, Vitest 2.1.9, @testing-library/react 16.3.2 (plan 04's pins); Docker images `postgres:16.15-alpine@sha256:721873c34ceb9f8d8fc265984940dc982404c105f19ad51be9fdc5970a6080ea`, `nats:2.15.0-alpine@sha256:ac8f88a6494bffc2c2a5289a0ca61cb28a9145c11ba5677cf24265d07f46d8d4`, `greenmail/standalone:2.1.0@sha256:308685b99ad840f05bd2dee43f47f7956f876adbf396523f68166f078300cd29`, `node:24.21.0-bookworm-slim@sha256:0e0ff40c39bc087845bfb27465a0df4ea419520094bc35842ff83dd8cbe6f9b6`; Docker Compose ≥ 2.24 (the `!override` / `!reset` tags; proven with Compose v5.1.3). This plan adds no catalog pin.

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §3 B1, B3, B5; §7.2 "Prob işareti", "Posta kutusu türü", "v1 ile aynı kutuyu paylaşma yasağı"; §7.3 "Devralma", "Genel durdurma", "AI bildirimi", "AI kipi" ("KVKK kapısı"); §7.6 "Bağımsızlık kuralı", "Durdurulmuşken prob çalışmaz"; §7.8 (all); §8 (all); §9.1 (K3 e-mail rows, probe cadences, the 5 % budget, retries, evidence age); §9.4 dead-man switch; §9.6; §10.4 (b); §10.6; §13.1 (layer 5 and its scripted SMTP front); §13.2 rules 5, 11, 12, 13; §14 M2; §15.2 "E-posta gözetimi", "Uyum"; §15.3 KVKK) and
`docs/v2/contracts.md` (§0 D6, D27, D32, D44, D56, D87–D89, D120, D127, D139, D207, D208, D211–D213, D219, D236; §1.2, §1.6; §2.1, §2.3, §2.7; §3.3 `CommandBus`, `MessageBus`; §3.5 `HealthRegistry`; §3.8 GreenMail rig; §4.3 send outcomes; §4.6 (all); §6.2(c) mailbox commands and views; §6.3(c) conversation views and operator commands; §6.4(a), (c); §6.6 (all, especially (c) `set-probe-mailbox`, (e) probe ports, (h) "Probes" and "Failure classes"); §7 (all); §8.12; §9.1, §9.2, §9.5; §11 Toolchain)

**Depends on:** `2026-10-02-jeeta-v2-01a-foundation-workspace-libs.md`, `2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md`, `2026-10-02-jeeta-v2-01c-foundation-arch-testkit-ci.md`, `2026-10-02-jeeta-v2-02-auth-service.md`, `2026-10-02-jeeta-v2-03-monitor-service.md` (with `-part-2.md` and `-part-3.md`), `2026-10-02-jeeta-v2-04-gateway-console.md`, `2026-10-02-jeeta-v2-06-mail-service.md` (with `-part-2.md` and `-part-3.md`), `2026-10-02-jeeta-v2-07-conversation-service.md`, `2026-10-02-jeeta-v2-08-agent-service.md` — all finished, including their verification tasks and their compose entries.

## Global Constraints

- Branch `feat/v2-09-email-end-to-end`; never commit on `main`. Plain conventional commits, scopes `v2-monitor`, `v2-agent`, `v2-console`, `v2-e2e`, `v2-ci`; **no** AI/Claude trailer, footer, co-author line or marker anywhere (commit, PR title, PR body, branch name).
- v1 is read-only: nothing under `backend/`, `frontend/`, `desktop/`, `.github/workflows/{ci,deploy,cutover,release-desktop}.yml` or `docker-compose*.yml` changes. The v1 thread pane is read with `git show 47fcb8af:frontend/src/pages/marketing/inbox/ThreadPane.tsx` and rebuilt; nothing is imported from v1 (spec §5.2, §6.1).
- Every command runs from `v2/` unless the step names another directory. Behind a TLS-inspecting proxy only: `export NODE_EXTRA_CA_CERTS=/etc/ssl/certs/ca-certificates.crt` (contracts §11 e.1).
- Versions only through the catalog (`catalog:` / `workspace:*`); never `latest`, never a caret (D48). This plan adds no catalog entry.
- Hexagonal (spec §6.1, §13.2 rules 1, 2, 5): `src/domain/**` and `src/application/**` import only their own layers, `@jeeta/kernel`, the root entry of `@jeeta/contracts`, `@jeeta/bus`, `@jeeta/persistence`; no NestJS, nodemailer, imapflow, `@jeeta/contracts/probe-marker`, `node:*`, `Buffer`, `zod`, `process`, `Date.now()`, `new Date()` without arguments, `setTimeout`. In the monitor, nodemailer and imapflow are imported only under `src/adapters/outbound/mail-client/`; `@jeeta/contracts/probe-marker` only under `src/adapters/outbound/crypto/`.
- E-mail probe numbers come from contracts, never from env (D71): transport cadence 20 min (`workspace`) or 60 min (`small`), full 6 h with `PROBE_FULL_TURNS` = 3 turns, turn timeout `PROBE_TURN_TIMEOUT_MS.EMAIL` = 600 000 ms, turn gap `PROBE_TURN_GAP_MS` = 150 000 ms, reply poll every 15 s, the on-wire Message-ID from the Sent copy within 60 s, probe IMAP NOOP every `PROBE_IMAP_NOOP_MS` = 30 000 ms with a 10 s timeout, at most 12 probe IMAP logins per hour, e-mail probe traffic ≤ 5 % of `MONITOR_PROBE_EMAIL_DAILY_SEND_LIMIT`, retry once at once then every 5 min, at most 12 (spec §9.1, contracts §6.6(h), §8.12).
- The probe mail looks human: no `Auto-Submitted`, `Precedence` or `List-*` header; it carries `X-Jeeta-Probe` (`v=1; kid; run; turn; d; ts; sig`) and `X-Auto-Response-Suppress: OOF, AutoReply`; Message-ID `<run-<runId>-<n>@<probe address domain>>`; subject `PROBE_MAIL_SUBJECT` (`Re: …` from turn 2) (contracts §4.6, §6.6(h)).
- The probe mailbox credential exists only in `v2_monitor.probe_secrets`, sealed with the `MONITOR_SECRET_KEYS_FILE` ring (AAD `{tenantId, 'monitor', 'probe_secrets', 'sealed', <row id>}`); the marker key ring likewise, delivered to mail with `v2.mail.cmd.set-probe-marker-keys` (key `pmk:<activeKid>`, actor `{kind: 'system', id: 'monitor:probe-keys'}`) and retried every 60 s until acknowledged (D207). The monitor reads the business side only through `v2.mail.q.ledger` with actor `{kind: 'probe', id: <runId>}` (D236).
- Console: Turkish only; customer content only as text nodes (never HTML); every link built from data goes through `SafeLink` (prop `to`); no `dangerouslySetInnerHTML`; a code is never printed raw (a Turkish sentence, else "tanınmayan ayrıntı kodu"); a `FAILED` turn never looks sent; a failed operator send keeps its draft; the operator send's `Idempotency-Key` is the composer's draft id, kept until the send is known (spec §7.8, §13.2 rule 11).
- Routes: the console reaches the gateway only through `HTTP_ROUTES` (D120) and plan 04's `ApiClient`; the conversation screen lives at `/conversations` and `/conversations/<id>`, and `/conversations?attention=1` opens the "insan bekliyor" list — the links the monitor's alerts carry (contracts §6.6(h) "Alert payload").
- Test data is synthetic only: addresses under `example.com`, `example.org`, `example.net`; no real phone number, customer text, token, screenshot or UI dump (spec §10.6). Contract, component and smoke tests that need Docker **fail, never skip**, when it is missing (spec §13.1); every container a test starts carries `jeeta-v2-test=1`.
- The compose smoke never lowers its race count in CI: `SMOKE_RACE_RUNS` defaults to 100 and only a developer's shell may set it lower (spec §8.3, §15.2).
- This plan adds no schema migration and no seed: `probe_secrets`, `probe_runs`, `probe_steps` (plan 03) and every other table it writes already exist. A change that turns out to need one ships as a reversible pair (`migration.sql` + `down.sql`, idempotent both ways, the down removing exactly what the up added), proven up → down → up with `jeeta-migration-roundtrip` (spec §11.2).

## Review Focus

1. **A takeover lets an AI reply reach the customer.** A `pause-ai` while the model decides, while the AI turn waits in the channel queue, and while it waits for a retry — 100 runs of each over the real stack — must put zero AI mails on the wire: `v2/tools/email-e2e/test/email-loop.smoke.spec.ts` ("takeover race 1 …", "takeover race 2 …", "takeover race 3 …", Task 19).
2. **A reply leaves the thread, or a probe passes while the thread is broken.** The AI reply carries `In-Reply-To` = the customer's Message-ID and `References` grown by one, `Re:` subject, `Auto-Submitted: auto-replied`; the probe compares `In-Reply-To` with the on-wire Message-ID and needs `References` to grow from turn 2: `email-loop.smoke.spec.ts` ("the AI answers in the same thread …", Task 19), `services/monitor/src/application/probes/email-probe.scenario.spec.ts` ("WRONG_THREAD …", "THREAD_NOT_GROWN …", Task 5), `test/component/email-probe.component.spec.ts` (Task 7).
3. **A probe failure is blamed on the wrong side.** Probe mailbox unreadable or submission refused → `PROBE_SIDE` (P2, K3 `unknown`); marker stripped → `MARKER_LOST`; business never saw the mail while its IMAP session was healthy → `AMBIGUOUS`; seen but unanswered → `SYSTEM_SIDE NO_REPLY`; a turn that waits out its whole window ends classified before the run's abort, never `ABORTED` (which would count nothing): `email-probe.scenario.spec.ts` (Task 5, "a turn that gets no reply is classified before the run deadline …"); against the real stack, the first probe mail through the stamping front must PASS — mail judges it by the mail's own `Authentication-Results`, never by the mailbox's earlier `authResultsPresent` (spec §7.2) — with no `MARKER_LOST` run, `authResultsPresent` then `true`, the stamp on the wire and the business side's front never stamping: `email-loop.smoke.spec.ts` ("the e-mail probe through the stamping front …", Task 19), `src/stubs.spec.ts` ("stamps a probe-domain sender's message …", Task 16).
4. **The console misleads or double-sends.** `FAILED` drawn as sent, `UNCONFIRMED` drawn as sent, a raw code on screen, customer HTML rendered, a raw `href` from turn data, a failed send that loses the draft, a second click that mints a second key: `console/src/conversations/ThreadPane.test.tsx`, `TurnBubble.test.tsx`, `reason-text.test.ts` (Tasks 9–11).
5. **Global stop is slow, partial or undone without step-up.** After the stop reply `sendsHalted` is already true and a send held before its fence is denied; resume needs a fresh step-up and re-triggers only the newest young turn; `jeeta stop-all` halts sends as the `breakglass` user: `console/src/board/GlobalStopControl.test.tsx` (Task 13), `email-loop.smoke.spec.ts` ("global stop from the console …", "jeeta stop-all …", Task 19).

## Contract additions

The changes `docs/v2/contracts.md` needs for this plan, in its own form. E1 and E4 change `ts` blocks under `v2/services/*` only (no contracts-package regeneration); E2 is a new port file of the monitor; the rest are rules. The executor writes them into the document in the task named in brackets, in the same commit as the code — except E10, which plan 07 owns and this plan only consumes.

**E1 — §6.6(a) `MonitorEnvSchema`: the probe client's extra CA** [Task 1]. Insert after the `MONITOR_SNAPSHOT_STREAM_MAX_CLIENTS` line:

```ts
  /** PEM bundle (not a secret) the probe mailbox client trusts in addition to the system store; empty = none. The
   *  compose smoke points it at its own CA; production leaves it empty (a real provider has a public certificate). */
  MONITOR_PROBE_EXTRA_CA_FILE: z.preprocess((v) => (v === '' ? undefined : v), z.string().min(1).optional()),
```

**E2 — §6.6(e) the probe mail client's lifecycle and the marker key generator** [Task 1]. `probe-mail-client.port.ts` holds `ProbeMailClient` exactly as §6.6(e) and adds:

```ts
/** set-probe-mailbox's request = the sealed PROBE_MAILBOX plaintext (ProbeMailboxSecretSchema, §6.6(c)). */
export type ProbeMailboxSecret = RpcRequest<'v2.monitor.cmd.set-probe-mailbox'>;
/** One client per stored probe mailbox credential; rebuilt when set-probe-mailbox replaces it. */
export interface ManagedProbeMailClient extends ProbeMailClient {
  /** Opens the held IMAP session (EXAMINE only, NOOP every PROBE_IMAP_NOOP_MS with a 10 s timeout, reconnect on the
   *  network ladder 1 s → 5 min, at most 12 logins an hour). Idempotent. */
  start(): void;
  stop(): Promise<void>;
  /** set-probe-mailbox's proof: one SMTP AUTH and one IMAP LOGIN, nothing sent, nothing kept. On failure
   *  details.errorCode = 'TLS' (certificate or STARTTLS, even when the refusal carries an SMTP reply code) |
   *  'SMTP_<code>' | 'IMAP_AUTH' | 'TIMEOUT' | 'NETWORK'. */
  verifyLogin(): Promise<Result<void, AppError>>;
}
export interface ProbeMailClientFactory { create(secret: ProbeMailboxSecret): ManagedProbeMailClient }
```

and `probe-marker.port.ts` adds next to `ProbeMarkerSigner`:

```ts
/** A fresh marker key ring (D207: 32 random bytes, kid `pmk-<YYYYMMDD>-<6 hex>`, base64 key of 44 characters). */
export interface MarkerKeyGenerator { generate(at: Date): ProbeMarkerKeyRing }
```

`ProbeMarkerSigner` is the §6.6(e) interface; its adapter signs with the active key of the ring the monitor holds in memory (`ProbeConfig`, Task 4). `MonitorAppOverrides` (plan 03 Task 26) gains `probeMailClients?: ProbeMailClientFactory` and `emailProbe?: { pollMs?: number; turnGapMs?: number; sentLookupMs?: number }` (component tests only; production uses the contract constants).

**E3 — §6.6(c) `v2.monitor.cmd.set-probe-mailbox`: the order of its rules** [Task 4]. (1) `address` must equal the BUSINESS mailbox's `probeCounterpartAddress` from `v2.mail.q.mailboxes` (else `MONITOR_PROBE_ADDRESS_MISMATCH`); (2) independence (spec §12.2): the address's domain differs from the BUSINESS address's domain and `smtp.host` differs from the BUSINESS SMTP host, case-insensitive (else `MONITOR_NOT_INDEPENDENT`); (3) `verifyLogin()`; (4) seal and upsert `probe_secrets` `PROBE_MAILBOX` either way (`verifiedAt` = now on success, `lastErrorCode` = the error code otherwise; `masked` = first letter + `…` + last letter of the local part + `@` + domain); (5) audit `PROBE_MAILBOX_SET` with `{ verified, errorCode, stepUpAt }` (ids and codes only, never the address or a secret); (6) the in-memory client is rebuilt, `state.json` is not touched (probe secrets are not in it). A database that does not answer is `COMMON_DB_UNAVAILABLE` before anything is verified.

**E4 — §6.4(a) `AgentEnvSchema`: the scripted model's base URL** [Task 8]. Insert after `AGENT_CONTROL_POLL_MS`:

```ts
  /** Tests and the compose smoke only: the Messages API base URL of a scripted stand-in (spec §13.1 layer 5
   *  "betikli LLM"). Refused when NODE_ENV=production; empty = the public API. */
  AGENT_LLM_BASE_URL: z.preprocess((v) => (v === '' ? undefined : v), z.url({ protocol: /^https?$/ }).optional()),
```

and `loadAgentConfig(env?)` (new, `composition/config.ts`, the pattern of the gateway's `loadGatewayConfig`) throws an `Error` naming `AGENT_LLM_BASE_URL` when it is set while `NODE_ENV=production`; the wiring passes it to `AnthropicLlmAdapter` as `baseURL`.

**E5 — §3.9 / §11 b.2: the compose-smoke package** [Task 16]. `v2/tools/email-e2e` (package `@jeeta/email-e2e`, scripts `typecheck`, `test` (unit: the override generator, the two stubs and the harness's pure parts — no Docker; the stub test needs the `openssl` binary), `test:smoke` (Docker + Compose)). dependency-cruiser rule `email-e2e-no-service-code`: it may import `@jeeta/test-kit`, `@jeeta/contracts` and `@jeeta/kernel`, never `services/`, `console/` or another library; the built entry points it needs (`deploy/nats/dist/keygen.js`, `deploy/nats/dist/render-config.js`, `deploy/jeeta/dist/cli.js`) are spawned, never imported. ESLint ignores `tools/email-e2e/**` (its own `tsc` checks it, as plan 04's G7 does for `tools/console-e2e`). The CI lane `compose-smoke` gets `timeout-minutes: 120` and runs `pnpm --filter @jeeta/email-e2e typecheck` before `pnpm test:smoke`. `node:child_process` is allowed in `tools/email-e2e/src/**` (§3.9 already lists it, D306); the single-import detector's `child_process` row (`v2/tools/arch/src/rules/import-sites.ts`) already lists `'tools/email-e2e/src'` (plan 01c writes it, beside plan 04's `'tools/console-e2e/e2e'`); Task 18, where `src/stack.ts` first imports it, checks the row and appends the entry only if an older row lacks it.

**E6 — §7.3: no new route.** Every subject the Konuşmalar and Kurulum screens call already has an `HTTP_ROUTES` row; `console/src/api/routes-coverage.test.ts` (Task 9) fails when one is missing. The global-stop button uses `POST /api/control/sends/stop` and `POST /api/control/sends/resume` (step-up `always`).

**E7 — §6.2(c) mail: more than one BUSINESS mailbox** [Task 19]. The compose smoke connects three BUSINESS mailboxes (the main one, one shared by races 1 and 2, one for race 3) so that each send-holding race's 100 sends stay under one mailbox's rate gate (10 a minute, 120 an hour, spec §7.2). Plan 06 refuses a second mailbox only for the same address (`MAIL_MAILBOX_EXISTS`, "an ACTIVE mailbox has this address"); the monitor's `ProbeTargets.email()` takes the first ACTIVE BUSINESS mailbox, which is the main one because it is connected first. Insert, as its own paragraph directly above the line of §6.2(c) that begins ``Error codes of the `MAIL` group``:

```markdown
**Several BUSINESS mailboxes (plan 09, E7).** Several BUSINESS mailboxes may be `ACTIVE` at once; `connect-mailbox`
answers `MAIL_MAILBOX_EXISTS` only for an address that is already `ACTIVE`. Each mailbox has its own rate gate (10 a
minute, 120 an hour). The monitor's e-mail probe targets the first `ACTIVE` BUSINESS mailbox by `createdAt`.
```

**E8 — §6.6(h) "Probes", e-mail scenario step (3): a turn stops waiting before the run's deadline** [Task 5]. Plan 03's
`RunProbeUseCase` aborts a run at exactly `deadlineMs` (turns × `PROBE_TURN_TIMEOUT_MS.EMAIL` + (turns − 1) ×
`PROBE_TURN_GAP_MS`) and records it `ABORTED`, which carries no failure class and no evidence; a turn that waited its
full 600 s would end on that abort, so a dead loop would never count toward K3 `down`. In the bullet that begins
`- E-mail scenario, per turn`, replace `` `findReply` every 15 s until `PROBE_TURN_TIMEOUT_MS.EMAIL`; `` with:

```markdown
`findReply` every 15 s until `PROBE_TURN_TIMEOUT_MS.EMAIL` after the turn started or `RUN_DEADLINE_RESERVE_MS` (30 s,
decided) before the run's `deadlineMs`, whichever comes first, so a timeout is classified ("Failure classes") and never
ends as the run's `ABORTED`;
```

**E9 — §9.6 the compose smoke's stamping probe front** [Task 16]. Spec §13.1: "Duman testinde prob postası GreenMail'e betikli bir SMTP ön ucundan girer; ön uç … `Authentication-Results` (`dkim=pass; dmarc=pass`) başlığını ekler". In §9.6, directly after the sentence that ends ``before `pnpm test:smoke` (plan 09 E5, D306).``, insert:

```markdown
In the compose smoke the probe mailbox submits through `probe-front`, the package's `stubs/smtp-gate.cjs` started with
`SMTP_GATE_STAMP_FROM_DOMAIN=<probe domain>` and `SMTP_GATE_STAMP_AUTHSERV=greenmail`: it prepends
`Authentication-Results: greenmail; dkim=pass; dmarc=pass header.from=<probe domain>` to every message whose `MAIL FROM`
is in that domain before GreenMail, so the probe acceptance rule (§4.6 `checkMailProbe`, spec §7.2) can pass in CI
(spec §13.1). Mail reads the DKIM/DMARC verdict from the probe mail's own `Authentication-Results` header (the stamp is its
only, so its topmost, such line; GreenMail's `Return-Path` and `Received` above it do not matter), never from the
mailbox's earlier `authResultsPresent` flag, which the same mail refreshes (D139, spec §7.2): the first probe after the
business mailbox is connected passes and sets `authResultsPresent`. The business side's `smtp-gate` never stamps.
```

**E10 — §6.3(c) the KVKK gate (owner: plan 07; consumed here, not written)** [Task 9, Task 15, Task 19]. Spec §7.3 "KVKK kapısı" and §10.4 (b), recorded for `docs/v2/contracts.md` by the spec decisions of 2026-10-03 (D338: `settings.kvkkTransferConfirmedAt` / `kvkkTransferConfirmedBy`, set through `set-notice-settings`; and the later decision that moves the gate off `set-account-ai` to ingest, the reply policy and the send permit). Plan 07's KVKK task puts these lines into §6.3(c) and builds the gate; this plan's console and smoke use exactly this shape. If `contracts.md` §6.3(c) does not show `kvkkTransferConfirmed` and `KVKK_NOT_CONFIRMED` as below when Task 9 starts, plan 07's KVKK task has not run: stop and run it first.

```ts
export const ConvSetNoticeSettingsRequestSchema = z.object({
  aiNoticeText: z.string().trim().min(1).max(300),
  privacyNoticeUrl: z.url({ protocol: /^https$/ }).max(500).nullable(),
  /** true records the operator's dated declaration that the KVKK cross-border transfer work is done (audited
   *  KVKK_TRANSFER_CONFIRMED) when none is recorded; a repeated true keeps the original date and operator; false clears
   *  both fields (audited KVKK_TRANSFER_CLEARED); absent leaves them unchanged. */
  kvkkTransferConfirmed: z.boolean().optional(),
});
// SettingsViewSchema gains, after privacyNoticeUrl:
//   kvkkTransferConfirmedAt: IsoTimeSchema.nullable(),          // ISO time of the declaration, null = not recorded
//   kvkkTransferConfirmedBy: z.uuidv7().nullable(),             // the confirming operator's id (actor.id), null with the above
// The gate (spec §7.3 "KVKK kapısı"): while privacyNoticeUrl is null or kvkkTransferConfirmedAt is null, a turn from a
// contact that is not the configured probe account is stored at ingest with noReplyReason
// AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED} and attention SUPPRESSED_INBOUND{KVKK_NOT_CONFIRMED} ("insan bekliyor");
// ReplyPolicy refuses an AI turn to such a contact with the code KVKK_NOT_CONFIRMED, and the send permit at mail's fence denies
// it with KVKK_NOT_CONFIRMED (the AI turn ends FAILED, SEND_FAILED{KVKK_NOT_CONFIRMED}). Probe conversations are exempt
// everywhere. set-account-ai is NOT gated: a BUSINESS account's AI may be switched on before the declaration. The
// error code CONV_KVKK_NOT_CONFIRMED (409) stays in §1.7; no screen of this plan expects it from set-account-ai.
// Operator replies are not gated: the gate is about the AI answering (spec §10.4 (b) "AI … hiçbir müşteri turunu yanıtlamaz").
```

## Spec problems

1. Spec §7.2 accepts a probe mail only when the DKIM/DMARC verdict of the mail's **own** `Authentication-Results` header passes; the business mailbox's `authResultsPresent` flag is refreshed from that header and is not a precondition (D139; plan 06's probe-marker check). GreenMail stamps no `Authentication-Results`; spec §13.1 therefore has the smoke's probe mail enter GreenMail through a scripted SMTP front that adds the stamp a real provider would write (`dkim=pass; dmarc=pass`). Here that front is `probe-front`, the smoke's `stubs/smtp-gate.cjs` started with `SMTP_GATE_STAMP_FROM_DOMAIN` (E9, Task 16); the probe mailbox submits through it, a different host from the business side's `smtp-gate`, as E3's independence rule needs. GreenMail prepends `Return-Path` and `Received` above the stamp (seen on 2026-10-03); the stamp is still the mail's only, so topmost, `Authentication-Results` line, so the first probe after the business mailbox is connected passes and sets `authResultsPresent`, even though the connect-time check (the stamp above the first `Received` of the newest INBOX messages) left the flag undetermined. The compose smoke asserts the first pass, the flag, the absence of any `MARKER_LOST` run and the stamp on the wire (Task 19); the monitor's component test proves the pass path against a scripted business side (Task 7); a pass at a real provider stays the owner's check (Task 20; spec §13.1 "Gerçek sağlayıcıyla prob yalnız üretimde kanıtlanır"). Customer mail reaches GreenMail directly and unstamped, so every first mail from a new customer is `FIRST_CONTACT_UNAUTHENTICATED` in the smoke, which therefore starts each mailbox with an operator reply — the spec's own rule (§7.2 "ilk temasta … insan yanıtlar").
2. Spec §8.3 states the takeover acceptance test with a "sahte taşıma" that holds the send before the permit; plan 07 runs it at component level. Spec §13.1 layer 5 and this plan's brief ask for it over the compose stack too. Here the holdable transport is a TLS SMTP front (`smtp-gate`) between the mail service and GreenMail that delays the greeting and every pre-transaction command (EHLO, AUTH, RSET, NOOP) — exactly the window before mail's fence — or answers one `MAIL FROM` with `451`. The window is the one of mail's `MailTransport` adapter in `v2/services/mail` (plan 06 part 3, `SmtpConnectionTransport`): its `prepare()` (connect, AUTH, or `RSET` on a reused session) runs before the fence, its `dispatch()` (`MAIL FROM`, `RCPT TO`, `DATA` through `conn.send`) after it.
3. Contracts §6.6(h) "Alert payload" links `/conversations/<id>` and `/conversations?attention=1`, while plan 04's shell names its other screen in Turkish (`/kurulum`). The conversation screen follows the alert links (English path), so a link in a Telegram alert opens the right screen.
4. Plan 03's 03-A5 lists where every monitor check is evaluated but names `monitor.probe-imap` in neither list. This plan defines it in the `HealthRegistry` as a `memory` source over `ProbeMailClient.session()` (Task 6), so it travels in the monitor's own heartbeat like the other K2 checks.
5. The single-file rule of the task brief and PLAN-RULES 18 ("split above roughly 6,000 lines") pull in different directions; this plan stays one file (as plan 04 did) and keeps code to what each step needs.
6. Spec §8.3 asks for 100 runs of each takeover race, and spec §7.2's per-mailbox rate gate (10 sends a minute, 120 an hour) counts a send refused at the fence (`FAILED{PAUSED}`) and one failed with `451` — so two send-holding races of 100 runs cannot share one mailbox inside an hour. The smoke spreads them over three BUSINESS mailboxes (E7) and starts a send-holding run at most every 7 s, instead of loosening the gate for tests.
7. Contracts §6.6(h) lets an e-mail turn wait `PROBE_TURN_TIMEOUT_MS.EMAIL` (600 s) for its reply, while plan 03's `RunProbeUseCase` aborts the run at exactly `turns × 600 s + (turns − 1) × 150 s` and records it `ABORTED` (no class, no evidence). For a one-turn probe both timers are due at the same instant and the abort, armed first, wins: a dead loop would never reach `SYSTEM_SIDE`, so K3 would never go `down` (spec B2 "art arda 2 başarısız prob turu"). The scenario stops waiting 30 s before the run's deadline (E8, Task 5).
8. Contracts §6.6(c) says saving `set-alert-channel` and `set-probe-mailbox` "rewrites `state.json` at once", but `LocalStateSnapshot` (§6.6(e)) holds no probe secret; E3 (6) keeps `state.json` untouched for `set-probe-mailbox`, which is what the snapshot type allows.

---

## File map

| File | Responsibility | Task |
|---|---|---|
| `v2/services/monitor/package.json` (modify) | dependency `imapflow` (catalog) | 1 |
| `v2/services/monitor/test/arch/monitor-architecture.spec.ts` (modify) | rule 5: `imapflow` beside nodemailer under `mail-client/`, `@jeeta/contracts/probe-marker` only under `crypto/` | 1 |
| `v2/services/monitor/src/composition/config.ts` (modify), `config.probe.spec.ts`, `v2/deploy/env/monitor.env.example` (modify) | E1 `MONITOR_PROBE_EXTRA_CA_FILE` | 1 |
| `v2/services/monitor/src/application/ports/{probe-mail-client,mail-ledger,probe-marker,marker-key-distributor}.port.ts`, `ports/index.ts` (modify) | the four probe ports of contracts §6.6(e) + E2 | 1 |
| `v2/services/monitor/test/fakes/email-probe.fake.ts`, `email-probe.fake.memory.spec.ts` | in-memory fakes of the four ports and of `ProbeRunIo` | 1 |
| `v2/services/monitor/src/adapters/outbound/mail-client/mail-headers.ts` (+ spec) | header unfolding, bare Message-IDs, `References` parsing, first `text/plain` part | 2 |
| `v2/services/monitor/src/adapters/outbound/mail-client/probe-mail.client.ts` | `ImapProbeMailClient`, `ImapProbeMailClientFactory` (the only nodemailer/imapflow users of the probe) | 2 |
| `v2/services/monitor/test/contracts/probe-mail.client.contract.spec.ts` | the client against GreenMail (plain and TLS with a CA) | 2 |
| `v2/services/monitor/src/adapters/outbound/crypto/probe-marker.adapter.ts` (+ spec) | `ContractProbeMarkerSigner`, `NodeMarkerKeyGenerator` | 3 |
| `v2/services/monitor/src/adapters/outbound/bus/probe-ports.adapter.ts` (+ spec) | `BusMarkerKeyDistributor`, `BusMailLedgerReader` | 3 |
| `v2/services/monitor/src/application/probe-config.ts` | `ProbeConfig`: the opened probe mailbox and marker ring in memory, the live client, `state.probeMailbox` | 4 |
| `v2/services/monitor/src/application/use-cases/set-probe-mailbox.use-case.ts`, `ensure-probe-marker-key.use-case.ts`, `probe-mailbox.use-case.spec.ts` | `SetProbeMailboxUseCase`; `EnsureProbeMarkerKeyUseCase` (also loads the stored probe mailbox at start) | 4 |
| `v2/services/monitor/src/application/probes/email-probe.scenario.ts` (+ spec) | `EmailProbeScenario` (spec §8.4, contracts §6.6(h)) | 5 |
| `v2/services/monitor/src/composition/probe-checks.ts` (+ spec) | `monitor.probe-imap` (K2, 30 s, memory) | 6 |
| `v2/services/monitor/src/adapters/inbound/bus/monitor-handlers.ts`, `src/composition/wiring.ts` (modify), `monitor-handlers.probe.spec.ts` | the 13th subject, the scenario, the tickers, the overrides of E2 | 6 |
| `v2/services/monitor/test/support/business-stand-in.ts`, `test/component/email-probe.component.spec.ts` | the pass path over real NATS, Postgres and GreenMail with a scripted business side | 7 |
| `v2/services/agent/src/composition/{config.ts,wiring.ts,main.ts}` (modify), `config.base-url.spec.ts`, `v2/deploy/env/agent.env.example` (modify) | E4 `AGENT_LLM_BASE_URL` | 8 |
| `v2/console/src/shell/{router.ts,AppShell.tsx}` (modify), `src/shell/router.test.ts` | the `conversations` route (`/conversations`, `/conversations/<id>`, `?attention=1`) and its nav entry | 9 |
| `v2/console/src/core/error-text.ts`, `error-text.test.ts` (modify), `src/conversations/reason-text.ts` (+ test) | sentences for the `CONV_`, `MAIL_`, `AGENT_` codes, the reasons, statuses, attention kinds and lane reasons | 9 |
| `v2/console/src/api/routes-coverage.test.ts` | every subject the new screens call has a route (E6) | 9 |
| `v2/console/src/test/fixtures.ts`, `fixtures.test.ts` (modify), `src/test/fake-api.ts` | view builders and the scripted `ApiClient` of the screen tests | 9 |
| `v2/console/src/conversations/{TurnBubble,HopTimeline}.tsx` (+ tests) | one turn: status, reasons, the "may have reached the customer" line, the hop timeline | 10 |
| `v2/console/src/conversations/{live-overlay.ts,ContactActions.tsx,ThreadPane.tsx}` (+ tests) | the live overlay rule, the thread, takeover/release, operator send with the draft key, gördüm, close, clear opt-out, erase | 11 |
| `v2/console/src/conversations/{ConversationList,ConversationsScreen}.tsx` (+ tests), `src/shell/App.tsx` (modify) | the two lists ("Tümü", "İnsan bekliyor") and the screen on its route | 12 |
| `v2/console/src/board/GlobalStopControl.tsx` (+ test), `src/board/BoardScreen.tsx` (modify) | the global-stop button and the step-up resume | 13 |
| `v2/console/src/setup/{form-errors.ts,mail-text.ts,ServerFields.tsx,MailboxForm.tsx,MailboxHealthCard.tsx,MailboxesSection.tsx,ProbeMailboxSection.tsx}` (+ tests), `SetupScreen.tsx`, `SetupScreen.test.tsx`, `src/shell/App.tsx` (modify) | Kurulum: business mailboxes, the probe address, the probe mailbox | 14 |
| `v2/console/src/setup/{AiSection,KnowledgeSection}.tsx` (+ tests), `SetupScreen.tsx`, `SetupScreen.test.tsx` (modify) | Kurulum: AI mode, account AI, notice texts, the KVKK declaration (E10), the AI profile, the knowledge documents | 15 |
| `v2/tools/email-e2e/{package.json,tsconfig.json,jest.config.cjs,jest.smoke.config.cjs,.gitignore}` | the smoke package (E5) | 16 |
| `v2/tools/email-e2e/stubs/{llm-stub.cjs,smtp-gate.cjs}`, `src/{stub-controls.ts,wait.ts,stubs.spec.ts}` | the scripted Messages API, the holdable SMTP front (also the stamping probe front, E9), their clients, polling | 16 |
| `v2/.dependency-cruiser.cjs`, `v2/eslint.config.mjs` (modify) | E5 wiring | 16 |
| `v2/tools/email-e2e/src/{compose-override.ts,compose-override.spec.ts}` | the compose override and the env files of a run (pure) | 17 |
| `v2/tools/email-e2e/src/{totp.ts,totp.spec.ts,gateway-client.ts,gateway-client.spec.ts,customer.ts,stack.ts}`, `test/stack.smoke.spec.ts` | TOTP, the operator over the gateway, the customer over SMTP/IMAP, the whole stack from its images | 18 |
| `v2/tools/arch/src/rules/import-sites.ts` (checked; modified only if plan 01c's row lacks the entry) | `'tools/email-e2e/src'` in the `child_process` row of the single-import detector, which plan 01c already writes (E5, contracts §3.9, D306) | 18 |
| `v2/tools/email-e2e/test/email-loop.smoke.spec.ts` | the compose smoke (spec §13.1 layer 5) | 19 |
| `.github/workflows/v2-ci.yml` (modify) | `compose-smoke`: 120 minutes, the type-check first, the logs of a failure | 19 |
| `docs/v2/contracts.md` (modify) | E1–E9, each in the task that needs it (E10 is plan 07's) | 1, 4, 5, 8, 16, 19 |

---

### Task 16: The compose-smoke package and its two stand-ins — the scripted model and the holdable SMTP front

Spec §13.1 layer 5 ("Compose duman testi … betikli LLM"; "sözleşme ve duman hatları, altyapı eksikse CI'da başarısız olur, atlamaz"), §8.3 (the acceptance test's "sahte taşıma" that holds the send before the permit), §6.2 (the test kit's scripted LLM is an in-process `LlmPort`; the compose smoke runs the real agent image, so its stand-in speaks the Messages API over HTTP); contracts §3.9 (import rules) + E5. Spec problem 2 explains why the hold is an SMTP front: mail's `prepare()` (connect, greeting, EHLO, AUTH; on a reused session the liveness `RSET`) happens before its fence and `dispatch()` (`MAIL FROM`, `RCPT TO`, `DATA`) after it (plan 06 part 3, `SmtpConnectionTransport.prepare`, the `MailTransport` adapter of `v2/services/mail`), so holding the greeting and every pre-transaction command holds exactly the window "kanal kuyruğunda, izin sorgusundan önce".

Both stand-ins are plain Node scripts with no dependency (they run in the pinned `node` image inside compose) and were run on 2026-10-03 against GreenMail 2.1.0 with nodemailer 8 and against `@anthropic-ai/sdk` (`messages.create` with `baseURL`): pass, hold → release, a one-shot `451` on `MAIL FROM`, and the count of messages the upstream accepted all behaved as below. The unit test here runs them as child processes against a fake upstream SMTP server, so it needs no Docker (the TLS certificate comes from the `openssl` binary of the runner). The same `smtp-gate.cjs` is also the probe mailbox's submission server in the smoke (`probe-front`, Task 17; spec §13.1 "Duman testinde prob postası GreenMail'e betikli bir SMTP ön ucundan girer"; E9): with `SMTP_GATE_STAMP_FROM_DOMAIN` set it prepends `Authentication-Results: <SMTP_GATE_STAMP_AUTHSERV>; dkim=pass; dmarc=pass header.from=<domain>` to every message whose `MAIL FROM` is in that domain, before the content's first byte (checked on 2026-10-03 against GreenMail 2.1.0 with nodemailer 8: the stamp arrives in the INBOX below GreenMail's own `Return-Path` and `Received` lines). Without the variable it never stamps, so the business side's front stays a plain relay.

**Files:**
- Create: `v2/tools/email-e2e/package.json`, `v2/tools/email-e2e/tsconfig.json`, `v2/tools/email-e2e/jest.config.cjs`, `v2/tools/email-e2e/jest.smoke.config.cjs`, `v2/tools/email-e2e/.gitignore`
- Create: `v2/tools/email-e2e/stubs/llm-stub.cjs`, `v2/tools/email-e2e/stubs/smtp-gate.cjs`, `v2/tools/email-e2e/src/stub-controls.ts`, `v2/tools/email-e2e/src/wait.ts`
- Modify: `v2/.dependency-cruiser.cjs`, `v2/eslint.config.mjs`, `docs/v2/contracts.md` (§3.9: E5; §9.6: E9)
- Test: `v2/tools/email-e2e/src/stubs.spec.ts`

**Interfaces:**
- Consumes: the root `jest.base.cjs` (plans 01a/01b: `@swc/jest`, `@jeeta/*` mapped to sources) and the root dev dependencies (`jest`, `@swc/jest`, `@types/jest`, `@types/node`, `typescript`); catalog pins `nodemailer` 8.0.11, `@types/nodemailer` 7.0.11, `yaml` 2.9.1 (plan 01c); plan 04's G7 wiring pattern for `tools/console-e2e` (`.dependency-cruiser.cjs` rule, ESLint ignore).
- Produces: package `@jeeta/email-e2e` (scripts `typecheck`, `test`, `test:smoke`); `stubs/llm-stub.cjs` (API `LLM_STUB_PORT`, default 8080: `POST /v1/messages`, `GET /health`; control `LLM_STUB_CONTROL_PORT`, default 8081: `GET /state` → `{ mode, received, answered, held }`, `POST /control {mode?: 'reply' | 'hold', replyText?}`, `POST /release` → `{ released }`); `stubs/smtp-gate.cjs` (TLS `SMTP_GATE_PORT` 3465 → plain `SMTP_GATE_UPSTREAM_HOST:SMTP_GATE_UPSTREAM_PORT`; optional stamping `SMTP_GATE_STAMP_FROM_DOMAIN` (empty = never) with `SMTP_GATE_STAMP_AUTHSERV` (default `greenmail`); control `SMTP_GATE_CONTROL_PORT` 8082: `GET /health`, `GET /state` → `{ mode, heldConnections, transmitted, stamped }`, `POST /mode {mode: 'pass' | 'hold' | 'fail-mail-from'}`, `POST /release` → `{ released }`); `class LlmStubControl { constructor(url); health(); state(); setMode(mode, replyText?); release() }`, `class SmtpGateControl { constructor(url); health(); state(); setMode(mode); release() }`, `interface LlmStubState`, `interface SmtpGateState`; `sleep(ms)`, `until<T>(probe, ms, label, everyMs?)`.

- [ ] **Step 1: Write the package skeleton and the failing test**

`v2/tools/email-e2e/package.json`:

```json
{
  "name": "@jeeta/email-e2e",
  "version": "0.0.0",
  "private": true,
  "scripts": {
    "typecheck": "tsc -p tsconfig.json --noEmit",
    "test": "jest --config jest.config.cjs",
    "test:smoke": "jest --config jest.smoke.config.cjs --runInBand"
  },
  "devDependencies": {
    "@jeeta/contracts": "workspace:*",
    "@jeeta/kernel": "workspace:*",
    "@jeeta/test-kit": "workspace:*",
    "@types/nodemailer": "catalog:",
    "nodemailer": "catalog:",
    "yaml": "catalog:"
  }
}
```

`v2/tools/email-e2e/tsconfig.json` (the `tools/console-e2e` shape of plan 04: resolves the workspace libraries through their built `dist` types, so run `pnpm build` first):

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
    "types": ["node", "jest"]
  },
  "include": ["src", "test"]
}
```

`v2/tools/email-e2e/jest.config.cjs`:

```js
/** Unit lane of the smoke package: the override generator, the stand-ins and the harness's pure parts. No Docker. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'email-e2e',
  rootDir: __dirname,
  testMatch: ['<rootDir>/src/**/*.spec.ts'],
};
```

`v2/tools/email-e2e/jest.smoke.config.cjs`:

```js
/** Compose smoke lane (spec §13.1 layer 5; plan 01c X13 `test:smoke`). Needs Docker, Compose ≥ 2.24 and a built
 *  workspace (`pnpm build`); fails, never skips, without them. Each spec file starts its own stack. */
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'email-e2e:smoke',
  rootDir: __dirname,
  testMatch: ['<rootDir>/test/**/*.smoke.spec.ts'],
  testTimeout: 3_600_000,
};
```

`v2/tools/email-e2e/.gitignore`:

```gitignore
test-results/
```

`v2/tools/email-e2e/src/stubs.spec.ts`:

```ts
// The two compose stand-ins as child processes (no Docker): the scripted Messages API and the holdable SMTP front.
import { execFileSync, spawn, type ChildProcess } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createServer, type Server, type Socket } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createTransport } from 'nodemailer';
import { LlmStubControl, SmtpGateControl } from './stub-controls';
import { until } from './wait';

const STUBS = join(__dirname, '..', 'stubs');
const children: ChildProcess[] = [];
const freePort = (): Promise<number> => new Promise((resolve, reject) => {
  const s = createServer();
  s.once('error', reject);
  s.listen(0, '127.0.0.1', () => { const a = s.address(); s.close(() => (typeof a === 'object' && a !== null ? resolve(a.port) : reject(new Error('no port')))); });
});
const start = (file: string, env: Record<string, string>): void => {
  children.push(spawn(process.execPath, [join(STUBS, file)], { env: { PATH: process.env['PATH'] ?? '', ...env }, stdio: 'ignore' }));
};
/** A throw-away self-signed certificate for both fronts' names (the smoke's CA, Task 18). */
const makeCert = (dir: string): void => {
  execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '2', '-subj', '/CN=jeeta-v2-smoke',
    '-addext', 'subjectAltName=DNS:smtp-gate,DNS:probe-front,DNS:localhost,IP:127.0.0.1', '-keyout', join(dir, 'smoke.key'), '-out', join(dir, 'smoke.crt')], { stdio: 'ignore' });
};

/** The smallest SMTP server nodemailer can talk to: records every message it accepts. */
function fakeUpstream(): Promise<{ port: number; messages: string[]; close(): Promise<void> }> {
  const messages: string[] = [];
  const sockets = new Set<Socket>();
  const server: Server = createServer((s) => {
    sockets.add(s);
    s.on('close', () => sockets.delete(s));
    s.write('220 fake ESMTP\r\n');
    let buf = '';
    let data: string[] | null = null;
    s.on('data', (chunk: Buffer) => {
      buf += chunk.toString('latin1');
      for (let i = buf.indexOf('\r\n'); i >= 0; i = buf.indexOf('\r\n')) {
        const line = buf.slice(0, i);
        buf = buf.slice(i + 2);
        if (data !== null) {
          if (line === '.') { messages.push(data.join('\n')); data = null; s.write('250 2.0.0 queued\r\n'); } else data.push(line);
          continue;
        }
        const verb = line.slice(0, 4).toUpperCase();
        if (verb === 'EHLO' || verb === 'HELO') s.write('250-fake\r\n250 AUTH PLAIN LOGIN\r\n');
        else if (verb === 'AUTH') s.write('235 2.7.0 ok\r\n');
        else if (verb === 'DATA') { data = []; s.write('354 go ahead\r\n'); }
        else if (verb === 'QUIT') s.end('221 bye\r\n');
        else s.write('250 ok\r\n');
      }
    });
  });
  return new Promise((resolve) => server.listen(0, '127.0.0.1', () => {
    const a = server.address();
    resolve({ port: typeof a === 'object' && a !== null ? a.port : 0, messages, close: () => new Promise((r) => { for (const s of sockets) s.destroy(); server.close(() => r()); }) });
  }));
}

afterAll(() => { for (const c of children) c.kill(); });

describe('llm-stub (spec §13.1 "betikli LLM")', () => {
  let api: string;
  let control: LlmStubControl;
  beforeAll(async () => {
    const [p, c] = [await freePort(), await freePort()];
    start('llm-stub.cjs', { LLM_STUB_PORT: String(p), LLM_STUB_CONTROL_PORT: String(c) });
    api = `http://127.0.0.1:${p}`;
    control = new LlmStubControl(`http://127.0.0.1:${c}`);
    await until(() => control.health(), 10_000, 'the llm stub');
  });
  const ask = () => fetch(`${api}/v1/messages`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ model: 'm', max_tokens: 10, messages: [{ role: 'user', content: 'x' }] }) });

  it('answers a Messages API request with the scripted text and a request id', async () => {
    await control.setMode('reply', 'Kurulum ücretsizdir.');
    const res = await ask();
    expect(res.headers.get('request-id')).toMatch(/^req_smoke_\d+$/);
    expect(await res.json()).toMatchObject({ type: 'message', role: 'assistant', stop_reason: 'end_turn', content: [{ type: 'text', text: 'Kurulum ücretsizdir.' }] });
  });

  it('holds every request until released — the "model is deciding" window', async () => {
    await control.setMode('hold');
    let done = false;
    const pending = ask().then(() => { done = true; });
    await until(async () => ((await control.state()).held === 1 ? true : null), 5_000, 'one held request');
    expect(done).toBe(false);
    expect(await control.release()).toBe(1);
    await pending;
    expect(await control.state()).toMatchObject({ mode: 'hold', held: 0 });
    await control.setMode('reply');
  });
});

describe('smtp-gate (spec §8.3 "sahte taşıma … izin sorgusundan önce")', () => {
  const dir = mkdtempSync(join(tmpdir(), 'jeeta-email-e2e-gate-'));
  let upstream: Awaited<ReturnType<typeof fakeUpstream>>;
  let gate: SmtpGateControl;
  let port: number;
  beforeAll(async () => {
    makeCert(dir);
    upstream = await fakeUpstream();
    const [p, c] = [await freePort(), await freePort()];
    port = p;
    start('smtp-gate.cjs', {
      SMTP_GATE_UPSTREAM_HOST: '127.0.0.1', SMTP_GATE_UPSTREAM_PORT: String(upstream.port), SMTP_GATE_PORT: String(p), SMTP_GATE_CONTROL_PORT: String(c),
      SMTP_GATE_KEY_FILE: join(dir, 'smoke.key'), SMTP_GATE_CERT_FILE: join(dir, 'smoke.crt'),
    });
    gate = new SmtpGateControl(`http://127.0.0.1:${c}`);
    await until(() => gate.health(), 10_000, 'the smtp gate');
  });
  afterAll(async () => { await upstream.close(); rmSync(dir, { recursive: true, force: true }); });
  const send = (n: number) => createTransport({
    host: '127.0.0.1', port, secure: true, tls: { ca: [readFileSync(join(dir, 'smoke.crt'), 'utf8')], servername: 'smtp-gate' },
    auth: { user: 'business@example.com', pass: 'smoke' }, connectionTimeout: 10_000, greetingTimeout: 30_000,
  }).sendMail({ from: 'business@example.com', to: 'customer@example.net', subject: `n${n}`, text: `ileti ${n}` });

  it('relays in pass mode over verified TLS and counts what the upstream accepted', async () => {
    await gate.setMode('pass');
    expect((await send(1)).response).toMatch(/^250/);
    expect(await gate.state()).toMatchObject({ mode: 'pass', transmitted: 1, stamped: 0 });
    expect(upstream.messages).toHaveLength(1);
    expect(upstream.messages[0]?.split('\n').some((l) => /^authentication-results:/i.test(l))).toBe(false);
  });

  it('hold: nothing moves before release; after release the message goes through and the gate is back to pass', async () => {
    await gate.setMode('hold');
    let done = false;
    const pending = send(2).then((i) => { done = true; return i; });
    await until(async () => ((await gate.state()).heldConnections >= 1 ? true : null), 5_000, 'a held session');
    await new Promise((r) => setTimeout(r, 500));
    expect(done).toBe(false);
    expect(upstream.messages).toHaveLength(1);
    expect(await gate.release()).toBeGreaterThanOrEqual(1);
    expect((await pending).response).toMatch(/^250/);
    expect(await gate.state()).toMatchObject({ mode: 'pass', heldConnections: 0, transmitted: 2 });
  });

  it('fail-mail-from: one attempt is refused with 451 after the session is up, nothing reaches the upstream, then pass again', async () => {
    await gate.setMode('fail-mail-from');
    await expect(send(3)).rejects.toMatchObject({ responseCode: 451 });
    expect(await gate.state()).toMatchObject({ mode: 'pass', transmitted: 2 });
    expect(upstream.messages).toHaveLength(2);
    expect((await send(4)).response).toMatch(/^250/);
    expect((await gate.state()).transmitted).toBe(3);
  });
});

describe('smtp-gate as the probe front (spec §13.1: the Authentication-Results stamp a real provider writes; E9)', () => {
  const dir = mkdtempSync(join(tmpdir(), 'jeeta-email-e2e-front-'));
  let upstream: Awaited<ReturnType<typeof fakeUpstream>>;
  let front: SmtpGateControl;
  let port: number;
  beforeAll(async () => {
    makeCert(dir);
    upstream = await fakeUpstream();
    const [p, c] = [await freePort(), await freePort()];
    port = p;
    start('smtp-gate.cjs', {
      SMTP_GATE_UPSTREAM_HOST: '127.0.0.1', SMTP_GATE_UPSTREAM_PORT: String(upstream.port), SMTP_GATE_PORT: String(p), SMTP_GATE_CONTROL_PORT: String(c),
      SMTP_GATE_KEY_FILE: join(dir, 'smoke.key'), SMTP_GATE_CERT_FILE: join(dir, 'smoke.crt'),
      SMTP_GATE_STAMP_FROM_DOMAIN: 'example.org', SMTP_GATE_STAMP_AUTHSERV: 'greenmail',
    });
    front = new SmtpGateControl(`http://127.0.0.1:${c}`);
    await until(() => front.health(), 10_000, 'the probe front');
  });
  afterAll(async () => { await upstream.close(); rmSync(dir, { recursive: true, force: true }); });
  const send = (from: string) => createTransport({
    host: '127.0.0.1', port, secure: true, tls: { ca: [readFileSync(join(dir, 'smoke.crt'), 'utf8')], servername: 'probe-front' },
    auth: { user: from, pass: 'smoke' }, connectionTimeout: 10_000, greetingTimeout: 30_000,
  }).sendMail({ from, to: 'shop@example.com', subject: 'Jeeta prob', text: 'prob' });

  it('stamps a probe-domain sender\'s message as its first header line and leaves every other sender alone', async () => {
    expect((await send('probe@example.org')).response).toMatch(/^250/);
    expect((await send('customer@example.net')).response).toMatch(/^250/);
    expect(upstream.messages[0]?.split('\n')[0]).toBe('Authentication-Results: greenmail; dkim=pass; dmarc=pass header.from=example.org');
    expect(upstream.messages[1]?.split('\n').some((l) => /^authentication-results:/i.test(l))).toBe(false);
    expect(await front.state()).toMatchObject({ mode: 'pass', transmitted: 2, stamped: 1 });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm install && pnpm --filter @jeeta/email-e2e test`
Expected: FAIL — `Cannot find module './stub-controls' from 'src/stubs.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/tools/email-e2e/src/wait.ts`:

```ts
export const sleep = (ms: number): Promise<void> => new Promise((r) => { setTimeout(r, ms); });

/** Polls `probe` until it returns a value that is not null (a thrown error counts as "not yet"); fails after `ms`. */
export async function until<T>(probe: () => Promise<T | null>, ms: number, label: string, everyMs = 500): Promise<T> {
  const deadline = Date.now() + ms;
  let last = 'no answer';
  for (;;) {
    try {
      const v = await probe();
      if (v !== null) return v;
      last = 'not yet';
    } catch (e) {
      last = e instanceof Error ? e.message : String(e);
    }
    if (Date.now() > deadline) throw new Error(`timed out after ${ms} ms waiting for ${label} (last: ${last})`);
    await sleep(everyMs);
  }
}
```

`v2/tools/email-e2e/src/stub-controls.ts`:

```ts
export interface LlmStubState { mode: 'reply' | 'hold'; received: number; answered: number; held: number }
export interface SmtpGateState { mode: 'pass' | 'hold' | 'fail-mail-from'; heldConnections: number; transmitted: number; stamped: number }

async function json<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, init);
  if (!res.ok) throw new Error(`${init?.method ?? 'GET'} ${url} → ${res.status}`);
  return (await res.json()) as T;
}
const post = <T>(url: string, body: unknown): Promise<T> => json<T>(url, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });

/** The control port of stubs/llm-stub.cjs. */
export class LlmStubControl {
  constructor(private readonly url: string) {}
  /** true once the control port answers (for `until`). */
  async health(): Promise<true | null> { return (await this.state()).mode !== undefined ? true : null; }
  state(): Promise<LlmStubState> { return json<LlmStubState>(`${this.url}/state`); }
  async setMode(mode: 'reply' | 'hold', replyText?: string): Promise<void> { await post(`${this.url}/control`, replyText === undefined ? { mode } : { mode, replyText }); }
  async release(): Promise<number> { return (await post<{ released: number }>(`${this.url}/release`, {})).released; }
}

/** The control port of stubs/smtp-gate.cjs. */
export class SmtpGateControl {
  constructor(private readonly url: string) {}
  async health(): Promise<true | null> { return (await json<{ ok: boolean }>(`${this.url}/health`)).ok ? true : null; }
  state(): Promise<SmtpGateState> { return json<SmtpGateState>(`${this.url}/state`); }
  async setMode(mode: SmtpGateState['mode']): Promise<void> { await post(`${this.url}/mode`, { mode }); }
  async release(): Promise<number> { return (await post<{ released: number }>(`${this.url}/release`, {})).released; }
}
```

`v2/tools/email-e2e/stubs/llm-stub.cjs`:

```js
'use strict';
// A scripted stand-in for the Anthropic Messages API (POST /v1/messages) for the compose smoke (spec §13.1 layer 5:
// "betikli LLM"). No dependency: node:http only. API port LLM_STUB_PORT (default 8080), control port
// LLM_STUB_CONTROL_PORT (default 8081): GET /state, POST /control {mode, replyText}, POST /release.
// mode 'reply' answers at once; mode 'hold' parks every request until POST /release (the "AI is deciding" race).
const http = require('node:http');

const state = { mode: 'reply', replyText: 'Merhaba, sorunuz için teşekkürler.', received: 0, answered: 0, held: [] };

function body(req) {
  return new Promise((resolve) => {
    const chunks = [];
    req.on('data', (c) => chunks.push(c));
    req.on('end', () => resolve(Buffer.concat(chunks).toString('utf8')));
  });
}

function answer(res, n) {
  const reply = {
    id: `msg_smoke_${n}`, type: 'message', role: 'assistant', model: 'claude-opus-5-5', stop_reason: 'end_turn', stop_sequence: null,
    content: [{ type: 'text', text: state.replyText }],
    usage: { input_tokens: 100, output_tokens: 20, cache_read_input_tokens: null, cache_creation_input_tokens: null },
  };
  res.writeHead(200, { 'content-type': 'application/json', 'request-id': `req_smoke_${n}` });
  res.end(JSON.stringify(reply));
  state.answered += 1;
}

const json = (res, status, value) => { res.writeHead(status, { 'content-type': 'application/json' }); res.end(JSON.stringify(value)); };

http.createServer(async (req, res) => {
  if (req.method === 'GET' && req.url === '/health') return json(res, 200, { ok: true });
  if (req.method !== 'POST' || !req.url.startsWith('/v1/messages')) return json(res, 404, { type: 'error', error: { type: 'not_found_error', message: 'no route' } });
  await body(req);
  state.received += 1;
  const n = state.received;
  if (state.mode === 'hold') { state.held.push({ res, n }); return undefined; }
  return answer(res, n);
}).listen(Number(process.env.LLM_STUB_PORT || 8080), '0.0.0.0');

http.createServer(async (req, res) => {
  if (req.method === 'GET' && req.url === '/state') return json(res, 200, { mode: state.mode, received: state.received, answered: state.answered, held: state.held.length });
  if (req.method === 'POST' && req.url === '/control') {
    const c = JSON.parse((await body(req)) || '{}');
    if (c.mode === 'reply' || c.mode === 'hold') state.mode = c.mode;
    if (typeof c.replyText === 'string' && c.replyText.length > 0) state.replyText = c.replyText;
    return json(res, 200, { mode: state.mode });
  }
  if (req.method === 'POST' && req.url === '/release') {
    await body(req);
    const held = state.held.splice(0);
    for (const h of held) answer(h.res, h.n);
    return json(res, 200, { released: held.length });
  }
  return json(res, 404, { error: 'no route' });
}).listen(Number(process.env.LLM_STUB_CONTROL_PORT || 8081), '0.0.0.0');
```

`v2/tools/email-e2e/stubs/smtp-gate.cjs`:

```js
'use strict';
// The compose smoke's "sahte taşıma" (spec §8.3 acceptance): an implicit-TLS SMTP front for GreenMail that the test can
// HOLD before the point of no return or make FAIL one attempt transiently. Between the mail service and GreenMail:
//   mail --TLS:3465--> smtp-gate --plain:3025--> greenmail
// The same script, started as `probe-front` with SMTP_GATE_STAMP_FROM_DOMAIN set, is the probe mailbox's submission
// server (spec §13.1 layer 5): it prepends the stamp a real receiving provider would write,
//   Authentication-Results: <SMTP_GATE_STAMP_AUTHSERV>; dkim=pass; dmarc=pass header.from=<domain>
// to every message whose MAIL FROM is in that domain, so the probe acceptance rule (spec §7.2) can pass in the smoke.
// Modes (POST /mode {"mode": ...} on SMTP_GATE_CONTROL_PORT, default 8082):
//   pass            every byte is relayed;
//   hold            a new connection's greeting and every pre-transaction command (EHLO, HELO, AUTH, RSET, NOOP) wait
//                   until POST /release — the mail service's prepare() is held before its send-permit fence;
//   fail-mail-from  the next MAIL FROM is answered "451 4.3.0" by the gate itself (an attempt that fails transiently
//                   after the fence: nothing reaches GreenMail), then the mode returns to pass.
// GET /state → { mode, heldConnections, transmitted, stamped }: transmitted counts the messages the upstream accepted
// (250 after the DATA dot), stamped the messages that got the Authentication-Results line. No dependency: node:net,
// node:tls, node:http, node:fs.
const net = require('node:net');
const tls = require('node:tls');
const http = require('node:http');
const fs = require('node:fs');

const UP_HOST = process.env.SMTP_GATE_UPSTREAM_HOST || 'greenmail';
const UP_PORT = Number(process.env.SMTP_GATE_UPSTREAM_PORT || 3025);
/** Lower-case domain whose senders get the stamp; empty = this gate never stamps (the business side's front). */
const STAMP_DOMAIN = (process.env.SMTP_GATE_STAMP_FROM_DOMAIN || '').trim().toLowerCase();
/** The authserv-id of the stamp: the business mailbox's receiving server. */
const STAMP_AUTHSERV = process.env.SMTP_GATE_STAMP_AUTHSERV || 'greenmail';
const state = { mode: 'pass', transmitted: 0, stamped: 0, waiting: [] };
const PRE_TRANSACTION = /^(EHLO|HELO|AUTH|RSET|NOOP)\b/i;
const MAIL_FROM_DOMAIN = /^MAIL FROM:\s*<[^<>@\s]*@([^<>\s]+)>/i;

const held = () => state.mode === 'hold';
function whenReleased(fn) { if (held()) state.waiting.push(fn); else fn(); }
function release() { const w = state.waiting.splice(0); for (const fn of w) fn(); return w.length; }

function serve(client) {
  const upstream = net.connect(UP_PORT, UP_HOST);
  let clientBuf = '';
  let inData = false;          // between "354" and the dot line the client's bytes are message content
  let awaitingDataReply = false;
  let greeted = false;
  let stamp = null;            // the Authentication-Results line of the current transaction, written before its content
  const pendingGreeting = [];
  const close = () => { client.destroy(); upstream.destroy(); };
  client.on('error', close); upstream.on('error', close); client.on('close', close); upstream.on('close', close);

  upstream.on('data', (chunk) => {
    const text = chunk.toString('latin1');
    if (awaitingDataReply && /^250/m.test(text)) { awaitingDataReply = false; state.transmitted += 1; }
    if (!greeted) {
      greeted = true;
      pendingGreeting.push(chunk);
      whenReleased(() => { for (const c of pendingGreeting.splice(0)) client.write(c); });
      return;
    }
    client.write(chunk);
  });

  client.on('data', (chunk) => {
    if (inData) {
      if (stamp !== null) { upstream.write(stamp); stamp = null; state.stamped += 1; }
      upstream.write(chunk);
      clientBuf += chunk.toString('latin1');
      if (/\r\n\.\r\n$/.test(clientBuf) || clientBuf === '.\r\n') { inData = false; awaitingDataReply = true; clientBuf = ''; }
      else if (clientBuf.length > 8) clientBuf = clientBuf.slice(-8);
      return;
    }
    clientBuf += chunk.toString('latin1');
    let i;
    while ((i = clientBuf.indexOf('\r\n')) >= 0) {
      const line = clientBuf.slice(0, i + 2);
      clientBuf = clientBuf.slice(i + 2);
      if (/^MAIL FROM:/i.test(line) && state.mode === 'fail-mail-from') {
        state.mode = 'pass';
        client.write('451 4.3.0 smoke gate: try again later\r\n');
        continue;
      }
      if (/^MAIL FROM:/i.test(line)) {
        const domain = (MAIL_FROM_DOMAIN.exec(line)?.[1] ?? '').toLowerCase();
        stamp = STAMP_DOMAIN !== '' && domain === STAMP_DOMAIN
          ? `Authentication-Results: ${STAMP_AUTHSERV}; dkim=pass; dmarc=pass header.from=${domain}\r\n` : null;
      }
      if (/^DATA\r\n$/i.test(line)) { inData = true; clientBuf = ''; upstream.write(line); return; }
      if (PRE_TRANSACTION.test(line)) whenReleased(() => upstream.write(line));
      else upstream.write(line);
    }
  });
}

tls.createServer({ key: fs.readFileSync(process.env.SMTP_GATE_KEY_FILE || '/certs/smoke.key'), cert: fs.readFileSync(process.env.SMTP_GATE_CERT_FILE || '/certs/smoke.crt') }, serve)
  .listen(Number(process.env.SMTP_GATE_PORT || 3465), '0.0.0.0');

const json = (res, status, value) => { res.writeHead(status, { 'content-type': 'application/json' }); res.end(JSON.stringify(value)); };
http.createServer((req, res) => {
  const chunks = [];
  req.on('data', (c) => chunks.push(c));
  req.on('end', () => {
    if (req.method === 'GET' && req.url === '/state') return json(res, 200, { mode: state.mode, heldConnections: state.waiting.length, transmitted: state.transmitted, stamped: state.stamped });
    if (req.method === 'GET' && req.url === '/health') return json(res, 200, { ok: true });
    if (req.method === 'POST' && req.url === '/mode') {
      const m = JSON.parse(Buffer.concat(chunks).toString('utf8') || '{}').mode;
      if (m !== 'pass' && m !== 'hold' && m !== 'fail-mail-from') return json(res, 400, { error: 'mode' });
      state.mode = m;
      if (m !== 'hold') release();
      return json(res, 200, { mode: state.mode });
    }
    if (req.method === 'POST' && req.url === '/release') { const n = release(); if (state.mode === 'hold') state.mode = 'pass'; return json(res, 200, { released: n }); }
    return json(res, 404, { error: 'no route' });
  });
}).listen(Number(process.env.SMTP_GATE_CONTROL_PORT || 8082), '0.0.0.0');
```

Wiring (E5):

- `v2/.dependency-cruiser.cjs`: add to `forbidden`, next to plan 04's `console-e2e-no-service-code`:
  ```js
  {
    name: 'email-e2e-no-service-code',
    comment: 'E5: the compose smoke drives the stack over HTTP, SMTP and IMAP; it imports only the test kit, contracts and kernel',
    severity: 'error',
    from: { path: '^tools/email-e2e/' },
    to: { path: '^(services|console|deploy)/|^libs/(?!(test-kit|contracts|kernel)/)' },
  },
  ```
- `v2/eslint.config.mjs`: add `'tools/email-e2e/**'` next to `'tools/console-e2e/**'` in the first `{ ignores: [...] }` object.
- `docs/v2/contracts.md` §3.9: after the `tools/console-e2e` row (plan 04, G7), add the E5 text of this plan's "Contract additions".
- `docs/v2/contracts.md` §9.6: insert the E9 paragraph of this plan's "Contract additions" where E9 says.

- [ ] **Step 4: Run it and see it pass**

```bash
pnpm install
pnpm --filter @jeeta/email-e2e test
pnpm build && pnpm --filter @jeeta/email-e2e typecheck
pnpm arch && pnpm lint
```

Expected: the install adds `@jeeta/email-e2e` to the lock file with no new third-party version (nodemailer, its types and yaml are already in the catalog); PASS, 6 tests (`llm-stub` 2, `smtp-gate` 3, the probe front 1) in a few seconds; the type-check prints nothing; `pnpm arch` ends with `no dependency violations found`; lint exits 0.

- [ ] **Step 5: Commit**

```bash
git add tools/email-e2e .dependency-cruiser.cjs eslint.config.mjs pnpm-lock.yaml ../docs/v2/contracts.md
git commit -m "test(v2-e2e): add the compose-smoke package with a scripted Messages API and a holdable, stamping SMTP front"
```

---

### Task 17: The compose override and the env files of a smoke run (pure)

Spec §12.1 (the one compose file, followed literally), §5.3 (ports published on `127.0.0.1` only), §10.2 (secrets are 0400 files of the reading uid), §13.1 layer 5; contracts §9.5 (the service template and its table: uids, ports, secrets `<svc>_<name>`, writable and read-only mounts), §9.3 (`MONITOR_STATE_DIR`, `MONITOR_JOBS_DIR`, the timesync flag, `CONV_ERASURE_LOG_FILE`), §11 (images by digest), and the compose entries the service plans added (plan 01b: `postgres`, `nats`, `nats-provision`, secrets `postgres_password`, `provisioner_nats_seed`; plan 02: `auth`, `auth-migrate` with `auth-migrate.env`; plan 03: `monitor`, `monitor-migrate`; plan 04: `gateway`, `cloudflared`; plan 06: `mail`, `mail-migrate`; plan 07: `conversation`, `conversation-migrate`; plan 08: `agent`, `agent-migrate`).

The smoke runs **the real compose file** unchanged and adds one generated override file (`docker compose -f deploy/compose/compose.yaml -f <state>/compose.smoke.yaml`). The override changes only what a test machine must change, using Compose's `!override` tag (Compose ≥ 2.24; proven with Compose v5.1.3 on 2026-10-03 for `env_file`, `ports`, `volumes` and for redefining a top-level secret's `file`): every image becomes a locally built tag; every secret file and host mount points into the run's state directory; every published port becomes a random `127.0.0.1` port (a v2 machine may run the real stack on the fixed ports); the network gets the project's name; `cloudflared` is put behind a profile nobody enables (no tunnel in a test); four test services join — GreenMail with the run's own certificate, the SMTP front of the business side (`smtp-gate`), the same script as the probe mailbox's stamping front (`probe-front`, E9) and the scripted model (Task 16), the last three on the pinned `node` image; every container carries `jeeta-v2-test=1`. The env files are the repository's `deploy/env/*.env.example` with a small, named set of keys replaced: `NODE_ENV=test` everywhere (production refuses `GATEWAY_CF_ACCESS_REQUIRED=false` and E4's `AGENT_LLM_BASE_URL`), the gateway's origin and Access-off, the agent's stub URL, mail's private-host and CA settings (GreenMail and the front are on the compose network; mail requires STARTTLS on a plain port, which GreenMail lacks, so mail uses implicit TLS with the run's CA), the monitor's probe CA (E1) and console URL, and the seeded operator's e-mail.

**Files:**
- Create: `v2/tools/email-e2e/src/compose-override.ts`
- Test: `v2/tools/email-e2e/src/compose-override.spec.ts`

**Interfaces:**
- Consumes: `TEST_IMAGES` from `@jeeta/test-kit` (plan 01c: `postgres`, `nats`, `greenmail` by digest); `yaml` 2.9.1 (`parse`, `type Tags`, `type YAMLSeq`) in the test.
- Produces: `APP_SERVICES`, `MIGRATE_SERVICES`, `type AppService`, `type SmokeImage`, `SMOKE_IMAGES`, `imageTag(i: SmokeImage): string`, `NODE_IMAGE`, `SMOKE_ORIGIN`, `SMOKE_OPERATOR_EMAIL`, `SMOKE_PROBE_DOMAIN` (`example.org`), `SMOKE_CA_PATH` (`/etc/jeeta-smoke/ca.pem`), `SECRETS: Readonly<Record<string, { path: string; uid: number }>>`, `CONTAINER_PORTS: Readonly<Record<string, readonly number[]>>`, `ENV_FILES` (`auth`, `auth-migrate`, `mail`, `conversation`, `agent`, `monitor`, `gateway`), `type EnvFileName`, `envOverrides(): Readonly<Record<EnvFileName, Readonly<Record<string, string>>>>`, `renderEnvFile(template: string, overrides: Readonly<Record<string, string>>): string`, `interface SmokeLayout { project: string; stateDir: string; stubsDir: string }`, `renderComposeOverride(l: SmokeLayout): string`.

- [ ] **Step 1: Write the failing test**

`v2/tools/email-e2e/src/compose-override.spec.ts`:

```ts
import { parse, type Tags, type YAMLSeq } from 'yaml';
import { TEST_IMAGES } from '@jeeta/test-kit';
import {
  APP_SERVICES, CONTAINER_PORTS, ENV_FILES, MIGRATE_SERVICES, NODE_IMAGE, SECRETS, SMOKE_CA_PATH, SMOKE_PROBE_DOMAIN, envOverrides, imageTag, renderComposeOverride, renderEnvFile,
} from './compose-override';

/** Compose's !override tag, kept visible in the parsed tree. */
const OVERRIDE: Tags[number] = { tag: '!override', collection: 'seq', resolve: (seq) => ({ override: (seq as YAMLSeq).toJSON() as unknown[] }) };
type Svc = { image?: string; env_file?: { override: string[] }; ports?: { override: string[] }; volumes?: { override: string[] } | string[]; labels?: Record<string, string>; profiles?: string[]; environment?: Record<string, string>; command?: string[]; user?: string };
type Doc = { networks: { 'jeeta-v2': { name: string } }; secrets: Record<string, { file: string }>; services: Record<string, Svc> };

const layout = { project: 'jeeta-v2-smoke-42-a1b2c3', stateDir: '/tmp/jeeta-v2-smoke-x', stubsDir: '/w/v2/tools/email-e2e/stubs' };
const doc = parse(renderComposeOverride(layout), { customTags: [OVERRIDE] }) as Doc;

describe('the compose override of a smoke run (contracts §9.5)', () => {
  it('builds every service from a local image and keeps the env files, ports and mounts inside the run', () => {
    for (const s of [...APP_SERVICES, ...MIGRATE_SERVICES, 'nats-provision'] as const) expect(doc.services[s]?.image).toBe(imageTag(s));
    for (const s of APP_SERVICES) expect(doc.services[s]?.env_file).toEqual({ override: [`/tmp/jeeta-v2-smoke-x/env/${s}.env`] });
    expect(doc.services['auth-migrate']?.env_file).toEqual({ override: ['/tmp/jeeta-v2-smoke-x/env/auth-migrate.env'] });
    for (const [service, ports] of Object.entries(CONTAINER_PORTS)) {
      expect(doc.services[service]?.ports).toEqual({ override: ports.map((p) => `127.0.0.1::${p}`) });
    }
    expect(doc.services['monitor']?.volumes).toEqual({ override: [
      '/tmp/jeeta-v2-smoke-x/monitor-state:/var/lib/jeeta-monitor', '/tmp/jeeta-v2-smoke-x/jobs:/run/jeeta/jobs:ro',
      '/tmp/jeeta-v2-smoke-x/timesync:/run/host-timesync:ro', `/tmp/jeeta-v2-smoke-x/tls/ca.pem:${SMOKE_CA_PATH}:ro`,
    ] });
    expect(doc.services['conversation']?.volumes).toEqual({ override: ['/tmp/jeeta-v2-smoke-x/conversation:/var/lib/jeeta/conversation'] });
    expect(doc.services['mail']?.volumes).toEqual([`/tmp/jeeta-v2-smoke-x/tls/ca.pem:${SMOKE_CA_PATH}:ro`]);
    expect(doc.services['nats']?.volumes).toEqual({ override: ['nats-data:/data', '/tmp/jeeta-v2-smoke-x/etc/nats/nats.conf:/etc/nats/nats.conf:ro'] });
    expect(doc.networks['jeeta-v2'].name).toBe('jeeta-v2-smoke-42-a1b2c3');
  });

  it('points every secret of the compose file at the state directory and labels every container', () => {
    expect(Object.keys(doc.secrets).sort()).toEqual(Object.keys(SECRETS).sort());
    for (const [name, s] of Object.entries(SECRETS)) expect(doc.secrets[name]?.file).toBe(`/tmp/jeeta-v2-smoke-x/${s.path}`);
    for (const [name, svc] of Object.entries(doc.services)) expect([name, svc.labels]).toEqual([name, { 'jeeta-v2-test': '1' }]);
    expect(doc.services['cloudflared']?.profiles).toEqual(['never-in-the-smoke']);
  });

  it('adds GreenMail with the run’s certificate, the two SMTP fronts before it and the scripted model', () => {
    expect(doc.services['greenmail']?.image).toBe(TEST_IMAGES.greenmail);
    expect(doc.services['greenmail']?.environment?.['GREENMAIL_OPTS']).toBe(
      '-Dgreenmail.setup.test.all -Dgreenmail.hostname=0.0.0.0 -Dgreenmail.tls.keystore.file=/certs/smoke.p12 -Dgreenmail.tls.keystore.password=changeit -Dgreenmail.auth.disabled');
    expect(doc.services['smtp-gate']).toMatchObject({
      image: NODE_IMAGE, user: '1000:1000', command: ['node', '/stubs/smtp-gate.cjs'],
      environment: { SMTP_GATE_UPSTREAM_HOST: 'greenmail', SMTP_GATE_UPSTREAM_PORT: '3025', SMTP_GATE_PORT: '3465', SMTP_GATE_CONTROL_PORT: '8082' },
    });
    expect(doc.services['smtp-gate']?.environment?.['SMTP_GATE_STAMP_FROM_DOMAIN']).toBeUndefined();   // the business side's front never stamps
    expect(doc.services['probe-front']).toMatchObject({
      image: NODE_IMAGE, user: '1000:1000', command: ['node', '/stubs/smtp-gate.cjs'],
      environment: {
        SMTP_GATE_UPSTREAM_HOST: 'greenmail', SMTP_GATE_UPSTREAM_PORT: '3025', SMTP_GATE_PORT: '3465', SMTP_GATE_CONTROL_PORT: '8082',
        SMTP_GATE_STAMP_FROM_DOMAIN: SMOKE_PROBE_DOMAIN, SMTP_GATE_STAMP_AUTHSERV: 'greenmail',
      },
    });
    expect(doc.services['llm-stub']).toMatchObject({ image: NODE_IMAGE, command: ['node', '/stubs/llm-stub.cjs'], environment: { LLM_STUB_PORT: '8080', LLM_STUB_CONTROL_PORT: '8081' } });
  });
});

describe('the env files of a smoke run (fitness rule 10 keeps the templates complete)', () => {
  it('replaces the named keys, appends the missing ones, keeps comments and never doubles a key', () => {
    const out = renderEnvFile('# a comment\nNODE_ENV=production\nHTTP_PORT=4150\nAGENT_EFFORT=\n', { NODE_ENV: 'test', AGENT_LLM_BASE_URL: 'http://llm-stub:8080' });
    expect(out).toBe('# a comment\nNODE_ENV=test\nHTTP_PORT=4150\nAGENT_EFFORT=\nAGENT_LLM_BASE_URL=http://llm-stub:8080\n');
  });

  it('runs every service outside production, the agent against the stub and the gateway without Access', () => {
    const o = envOverrides();
    expect(Object.keys(o).sort()).toEqual([...ENV_FILES].sort());
    for (const name of ENV_FILES.filter((n) => n !== 'auth-migrate')) expect(o[name]['NODE_ENV']).toBe('test');
    expect(o.agent).toMatchObject({ AGENT_LLM_BASE_URL: 'http://llm-stub:8080', AGENT_START_DELAY_MS: '0' });
    expect(o.gateway).toMatchObject({ GATEWAY_CF_ACCESS_REQUIRED: 'false', GATEWAY_PUBLIC_ORIGIN: 'https://console.smoke.example.com' });
    expect(o.mail).toMatchObject({ MAIL_ALLOW_PRIVATE_HOSTS: 'true', MAIL_TLS_REJECT_UNAUTHORIZED: 'true', MAIL_EXTRA_CA_FILE: SMOKE_CA_PATH });
    expect(o.monitor).toMatchObject({ MONITOR_PROBE_EXTRA_CA_FILE: SMOKE_CA_PATH });
    expect(o['auth-migrate']).toEqual({ AUTH_SEED_OPERATOR_EMAIL: 'operator@example.com' });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/email-e2e test -- src/compose-override.spec.ts`
Expected: FAIL with `Cannot find module './compose-override' from 'src/compose-override.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/tools/email-e2e/src/compose-override.ts`:

```ts
import { TEST_IMAGES } from '@jeeta/test-kit';

export const APP_SERVICES = ['auth', 'mail', 'conversation', 'agent', 'monitor', 'gateway'] as const;
export type AppService = (typeof APP_SERVICES)[number];
export const MIGRATE_SERVICES = ['auth-migrate', 'mail-migrate', 'conversation-migrate', 'agent-migrate', 'monitor-migrate'] as const;
export type SmokeImage = AppService | (typeof MIGRATE_SERVICES)[number] | 'nats-provision';
export const SMOKE_IMAGES: readonly SmokeImage[] = [...APP_SERVICES, ...MIGRATE_SERVICES, 'nats-provision'];
export const imageTag = (i: SmokeImage): string => `jeeta-v2-smoke/${i}:local`;

/** The node image every v2 Dockerfile builds on (contracts §11 b.10); the two stand-ins run on it. */
export const NODE_IMAGE = 'node:24.21.0-bookworm-slim@sha256:0e0ff40c39bc087845bfb27465a0df4ea419520094bc35842ff83dd8cbe6f9b6';
export const SMOKE_ORIGIN = 'https://console.smoke.example.com';
export const SMOKE_OPERATOR_EMAIL = 'operator@example.com';
/** The probe mailbox's domain (Task 19: probe@example.org); probe-front stamps its senders (E9). */
export const SMOKE_PROBE_DOMAIN = 'example.org';
/** The run's own CA (a self-signed certificate for greenmail, smtp-gate and probe-front), mounted read-only; not a secret. */
export const SMOKE_CA_PATH = '/etc/jeeta-smoke/ca.pem';

/** Every file secret of deploy/compose/compose.yaml (plans 01b, 02, 03, 04, 06, 07, 08): its file under the state
 *  directory and the uid that owns it (contracts §9.5: 0400, the reading service's user). */
export const SECRETS: Readonly<Record<string, { path: string; uid: number }>> = {
  postgres_password: { path: 'etc/secrets/postgres/password', uid: 70 },
  provisioner_nats_seed: { path: 'etc/nats/provisioner.nk', uid: 10200 },
  auth_nats_seed: { path: 'etc/secrets/auth/nats_seed', uid: 10110 },
  auth_database_url: { path: 'etc/secrets/auth/database_url', uid: 10110 },
  auth_secret_keys: { path: 'etc/secrets/auth/secret_keys', uid: 10110 },
  auth_seed_operator_password: { path: 'etc/secrets/auth/seed_operator_password', uid: 10110 },
  mail_nats_seed: { path: 'etc/secrets/mail/nats_seed', uid: 10120 },
  mail_database_url: { path: 'etc/secrets/mail/database_url', uid: 10120 },
  mail_secret_keys: { path: 'etc/secrets/mail/secret_keys', uid: 10120 },
  conversation_nats_seed: { path: 'etc/secrets/conversation/nats_seed', uid: 10140 },
  conversation_database_url: { path: 'etc/secrets/conversation/database_url', uid: 10140 },
  conversation_secret_keys: { path: 'etc/secrets/conversation/secret_keys', uid: 10140 },
  agent_nats_seed: { path: 'etc/secrets/agent/nats_seed', uid: 10150 },
  agent_database_url: { path: 'etc/secrets/agent/database_url', uid: 10150 },
  agent_anthropic_api_key: { path: 'etc/secrets/agent/anthropic_api_key', uid: 10150 },
  monitor_nats_seed: { path: 'etc/secrets/monitor/nats_seed', uid: 10160 },
  monitor_database_url: { path: 'etc/secrets/monitor/database_url', uid: 10160 },
  monitor_secret_keys: { path: 'etc/secrets/monitor/secret_keys', uid: 10160 },
  gateway_nats_seed: { path: 'etc/secrets/gateway/nats_seed', uid: 10100 },
  cloudflared_tunnel_token: { path: 'etc/secrets/cloudflared/tunnel_token', uid: 65532 },
};

/** Container ports published on a random 127.0.0.1 port in a smoke run (contracts §9.1 fixes them in production). */
export const CONTAINER_PORTS: Readonly<Record<string, readonly number[]>> = {
  postgres: [5432], nats: [4222, 8222], auth: [4110], mail: [4120], conversation: [4140], agent: [4150], monitor: [4160], gateway: [4100],
  greenmail: [3025, 3143, 3465, 3993, 8080], 'smtp-gate': [8082], 'probe-front': [8082], 'llm-stub': [8081],
};

export const ENV_FILES = ['auth', 'auth-migrate', 'mail', 'conversation', 'agent', 'monitor', 'gateway'] as const;
export type EnvFileName = (typeof ENV_FILES)[number];

/** The keys a smoke run changes in deploy/env/<name>.env.example; everything else is the template's. */
export function envOverrides(): Readonly<Record<EnvFileName, Readonly<Record<string, string>>>> {
  const base = (svc: string): Record<string, string> => ({ NODE_ENV: 'test', LOG_LEVEL: 'info', APP_VERSION: '0.0.0-smoke', SERVICE_INSTANCE: `${svc}-smoke` });
  return {
    auth: base('auth'),
    'auth-migrate': { AUTH_SEED_OPERATOR_EMAIL: SMOKE_OPERATOR_EMAIL },
    mail: { ...base('mail'), MAIL_ALLOW_PRIVATE_HOSTS: 'true', MAIL_TLS_REJECT_UNAUTHORIZED: 'true', MAIL_EXTRA_CA_FILE: SMOKE_CA_PATH, MAIL_INTERNAL_ADDRESSES: SMOKE_OPERATOR_EMAIL },
    conversation: base('conversation'),
    agent: { ...base('agent'), AGENT_LLM_BASE_URL: 'http://llm-stub:8080', AGENT_START_DELAY_MS: '0', AGENT_EFFORT: '' },
    monitor: {
      ...base('monitor'), MONITOR_CONSOLE_URL: SMOKE_ORIGIN, MONITOR_PROBE_EXTRA_CA_FILE: SMOKE_CA_PATH,
      MONITOR_PROBE_EMAIL_PROVIDER_CLASS: 'small', MONITOR_PROBE_EMAIL_DAILY_SEND_LIMIT: '500',
    },
    gateway: {
      ...base('gateway'), GATEWAY_PUBLIC_ORIGIN: SMOKE_ORIGIN, GATEWAY_CF_ACCESS_REQUIRED: 'false',
      GATEWAY_CF_ACCESS_TEAM_DOMAIN: 'jeeta-smoke.cloudflareaccess.com', GATEWAY_CF_ACCESS_AUD: 'aud-tag-0123456789abcdef',
    },
  };
}

/** The template with `KEY=value` replaced for every override key, missing keys appended; comments kept. */
export function renderEnvFile(template: string, overrides: Readonly<Record<string, string>>): string {
  const seen = new Set<string>();
  const lines = template.replace(/\n+$/, '').split('\n').map((line) => {
    const m = /^([A-Z][A-Z0-9_]*)=/.exec(line);
    const key = m?.[1];
    if (key === undefined || !(key in overrides)) return line;
    seen.add(key);
    return `${key}=${overrides[key] ?? ''}`;
  });
  for (const [key, value] of Object.entries(overrides)) if (!seen.has(key)) lines.push(`${key}=${value}`);
  return `${lines.join('\n')}\n`;
}

export interface SmokeLayout {
  /** Compose project name, also the network's name. */
  project: string;
  /** Absolute; secrets, env files, certificates and the host mounts of this run. */
  stateDir: string;
  /** Absolute path of tools/email-e2e/stubs. */
  stubsDir: string;
}

const q = (s: string): string => JSON.stringify(s);
const list = (items: readonly string[]): string => `[${items.map(q).join(', ')}]`;
const LABELS = '    labels: { jeeta-v2-test: "1" }';

/** deploy/compose/compose.yaml + this file = the smoke stack (contracts §9.5 template, only test-machine changes). */
export function renderComposeOverride(l: SmokeLayout): string {
  const st = (rel: string): string => `${l.stateDir}/${rel}`;
  const ports = (svc: string): string => `    ports: !override ${list((CONTAINER_PORTS[svc] ?? []).map((p) => `127.0.0.1::${p}`))}`;
  const out: string[] = [
    '# Generated by @jeeta/email-e2e for one compose smoke run (spec §13.1 layer 5). Never committed, never edited.',
    'networks:',
    '  jeeta-v2:',
    `    name: ${q(l.project)}`,
    'secrets:',
    ...Object.entries(SECRETS).map(([name, s]) => `  ${name}: { file: ${q(st(s.path))} }`),
    'services:',
    '  postgres:', LABELS, ports('postgres'),
    '  nats:', LABELS, ports('nats'),
    `    volumes: !override ${list(['nats-data:/data', `${st('etc/nats/nats.conf')}:/etc/nats/nats.conf:ro`])}`,
    '  nats-provision:', LABELS, `    image: ${q(imageTag('nats-provision'))}`,
  ];
  for (const svc of APP_SERVICES) {
    out.push(`  ${svc}:`, LABELS, `    image: ${q(imageTag(svc))}`, `    env_file: !override ${list([st(`env/${svc}.env`)])}`, ports(svc));
    if (svc === 'monitor') {
      out.push(`    volumes: !override ${list([
        `${st('monitor-state')}:/var/lib/jeeta-monitor`, `${st('jobs')}:/run/jeeta/jobs:ro`, `${st('timesync')}:/run/host-timesync:ro`, `${st('tls/ca.pem')}:${SMOKE_CA_PATH}:ro`,
      ])}`);
    }
    if (svc === 'conversation') out.push(`    volumes: !override ${list([`${st('conversation')}:/var/lib/jeeta/conversation`])}`);
    if (svc === 'mail') out.push(`    volumes: ${list([`${st('tls/ca.pem')}:${SMOKE_CA_PATH}:ro`])}`);
  }
  for (const svc of MIGRATE_SERVICES) {
    out.push(`  ${svc}:`, LABELS, `    image: ${q(imageTag(svc))}`);
    if (svc === 'auth-migrate') out.push(`    env_file: !override ${list([st('env/auth-migrate.env')])}`);
  }
  out.push(
    '  cloudflared:', LABELS, '    profiles: ["never-in-the-smoke"]',
    '  greenmail:', LABELS, `    image: ${q(TEST_IMAGES.greenmail)}`,
    '    environment:',
    `      GREENMAIL_OPTS: ${q('-Dgreenmail.setup.test.all -Dgreenmail.hostname=0.0.0.0 -Dgreenmail.tls.keystore.file=/certs/smoke.p12 -Dgreenmail.tls.keystore.password=changeit -Dgreenmail.auth.disabled')}`,
    `    volumes: ${list([`${st('tls')}:/certs:ro`])}`,
    '    networks: [jeeta-v2]', ports('greenmail'),
    '  smtp-gate:', LABELS, `    image: ${q(NODE_IMAGE)}`, '    user: "1000:1000"', '    command: ["node", "/stubs/smtp-gate.cjs"]',
    '    environment:',
    '      SMTP_GATE_UPSTREAM_HOST: "greenmail"', '      SMTP_GATE_UPSTREAM_PORT: "3025"', '      SMTP_GATE_PORT: "3465"', '      SMTP_GATE_CONTROL_PORT: "8082"',
    '      SMTP_GATE_KEY_FILE: "/certs/smoke.key"', '      SMTP_GATE_CERT_FILE: "/certs/smoke.crt"',
    `    volumes: ${list([`${l.stubsDir}:/stubs:ro`, `${st('tls')}:/certs:ro`])}`,
    '    networks: [jeeta-v2]', ports('smtp-gate'),
    '    depends_on: { greenmail: { condition: service_started } }',
    '  probe-front:', LABELS, `    image: ${q(NODE_IMAGE)}`, '    user: "1000:1000"', '    command: ["node", "/stubs/smtp-gate.cjs"]',
    '    environment:',
    '      SMTP_GATE_UPSTREAM_HOST: "greenmail"', '      SMTP_GATE_UPSTREAM_PORT: "3025"', '      SMTP_GATE_PORT: "3465"', '      SMTP_GATE_CONTROL_PORT: "8082"',
    '      SMTP_GATE_KEY_FILE: "/certs/smoke.key"', '      SMTP_GATE_CERT_FILE: "/certs/smoke.crt"',
    `      SMTP_GATE_STAMP_FROM_DOMAIN: ${q(SMOKE_PROBE_DOMAIN)}`, '      SMTP_GATE_STAMP_AUTHSERV: "greenmail"',
    `    volumes: ${list([`${l.stubsDir}:/stubs:ro`, `${st('tls')}:/certs:ro`])}`,
    '    networks: [jeeta-v2]', ports('probe-front'),
    '    depends_on: { greenmail: { condition: service_started } }',
    '  llm-stub:', LABELS, `    image: ${q(NODE_IMAGE)}`, '    user: "1000:1000"', '    command: ["node", "/stubs/llm-stub.cjs"]',
    '    environment:', '      LLM_STUB_PORT: "8080"', '      LLM_STUB_CONTROL_PORT: "8081"',
    `    volumes: ${list([`${l.stubsDir}:/stubs:ro`])}`,
    '    networks: [jeeta-v2]', ports('llm-stub'),
  );
  return `${out.join('\n')}\n`;
}
```

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/email-e2e test && pnpm --filter @jeeta/email-e2e typecheck`
Expected: PASS — 5 new tests plus Task 16's 6; the type-check prints nothing. The real compose file validates this override in Task 18 (`docker compose … config` is the stack harness's first step).

- [ ] **Step 5: Commit**

```bash
git add tools/email-e2e/src/compose-override.ts tools/email-e2e/src/compose-override.spec.ts
git commit -m "test(v2-e2e): generate the compose override and env files of a smoke run"
```

---

### Task 18: The stack harness — the operator over the gateway, the customer over SMTP/IMAP, and the whole stack from the real images

Spec §12.1 (compose, one-shot migrate steps before the services, secrets as 0400 files of the reading uid), §11.1 (one database and role per service), §7.1 (first login: password, TOTP enrolment over the opaque challenge, then a new login; every TOTP step is consumed once; step-up valid 300 s), §7.7 (cookies, CSRF triple, `Origin` = the console origin), §13.1 layer 5 ("Bütün servisler birlikte") and "fails, never skips"; contracts §7.1–§7.3 (pipeline, cookies, `HTTP_ROUTES`), §6.1(c) (`login` → `TOTP_ENROLMENT`, `totp-enrol` / `totp-enable` via `challenge`, `complete-2fa` with a backup code, `step-up`), §9.2 (the bootstrap pairs `deploy/postgres/init/010-<svc>.sql` run through `psql` with `\set v2_<svc>_password`), §9.5, §11 b.10 (the Dockerfiles' `runtime` and `migrate` targets), plan 01b's CLIs `node deploy/nats/dist/keygen.js --dir <dir>` and `node deploy/nats/dist/render-config.js --keys <public-keys.json> --out <nats.conf>` and the root-container hand-over of secrets to their uids (its `deploy/dev/stack.sh`).

The harness does what `deploy/dev/stack.sh` does for the template, for the whole stack, in a throw-away project with random ports and the test label, and then signs the operator in exactly as the console would: over HTTP only, with its own cookie jar and the CSRF triple. It knows nothing of any service's code. Each step that can fail says which step and prints the tail of the output; the first compose call is `config`, which fails the run at once when a plan added a secret or an image this harness does not know (the error names it). The TOTP helper is plan 04's (`tools/console-e2e/e2e/support/totp.ts`, copied) plus `codeAfter`, because auth refuses a TOTP step twice (`AUTH_TOTP_REPLAYED`): enrolment, the backup-code login and each step-up use different steps.

Checked on 2026-10-03 outside the repository (TypeScript 6.0.3 with this package's `tsconfig.json`, Jest 30.5.2 + @swc/jest, zod 4.6.5): `totp.spec.ts` and `gateway-client.spec.ts` pass (6 tests) against stand-ins of `@jeeta/contracts` and `@jeeta/kernel` whose schemas are copied from `docs/v2/contracts.md` (`SettingsViewSchema`, `ConvSendsHaltedResponseSchema`, `ActorSchema`), and `stack.ts`, `customer.ts` and both smoke specs type-check against the test kit's signatures of plans 01a/01c; Node 24's `fetch` sends `Origin`, `Sec-Fetch-Site` and `Cookie` as given and returns every `Set-Cookie` through `getSetCookie()`. Nothing here ran against the real gateway.

**Files:**
- Copy: `v2/tools/console-e2e/e2e/support/totp.ts` → `v2/tools/email-e2e/src/totp.ts` (then append — see Step 3)
- Create: `v2/tools/email-e2e/src/gateway-client.ts`, `v2/tools/email-e2e/src/customer.ts`, `v2/tools/email-e2e/src/stack.ts`
- Modify (only if plan 01c's `child_process` row lacks `'tools/email-e2e/src'`; see Step 3): `v2/tools/arch/src/rules/import-sites.ts` (E5)
- Test: `v2/tools/email-e2e/src/totp.spec.ts`, `v2/tools/email-e2e/src/gateway-client.spec.ts`, `v2/tools/email-e2e/test/stack.smoke.spec.ts`

**Interfaces:**
- Consumes: Tasks 16–17 (`LlmStubControl`, `SmtpGateControl`, `until`, `sleep`, `renderComposeOverride`, `renderEnvFile`, `envOverrides`, `SECRETS`, `ENV_FILES`, `APP_SERVICES`, `MIGRATE_SERVICES`, `SMOKE_IMAGES`, `imageTag`, `SMOKE_ORIGIN`, `SMOKE_OPERATOR_EMAIL`, `type SmokeImage`); plan 04 — `totpCode`, `totpStep`, `base32Decode` (copied); `@jeeta/test-kit` (plan 01c) — `requireDocker()`, `TEST_IMAGES`, `deliver`, `readMailbox`, `headerOf`, `type GreenMail` (with `caPem`, X5), `type FetchedMail`; `@jeeta/kernel` — `SystemClock`, `UuidV7Generator`, `SequenceIdGenerator`, `FakeClock`, `type IdGenerator`; `@jeeta/contracts` — `HTTP_ROUTES`, `RPC`, `CSRF_HEADER`, `CSRF_HEADER_VALUE`, `IDEMPOTENCY_HEADER`, `type HttpRoute`, `type RpcResponse`, `type RpcSubject`; the built `deploy/nats/dist/{keygen,render-config}.js` (plan 01b) and every `Dockerfile` of plans 01b–08.
- Produces: `codeAfter(key, usedStep, now, sleep): Promise<{ code: string; step: number }>`; `STEP_UP_WINDOW_MS`, `class GatewayError extends Error { status; code; details }`, `interface GatewayClientOptions`, `class GatewayClient { login(); stepUp(); refresh(); raw(method, path, body, key); call(subject, input, opts?: { idempotencyKey?: string; stepUp?: 'auto' | 'never' }); stepUpAgeMs(); waitStepUpStale() }`; `CUSTOMER`, `bareId(id)`, `idsOf(value)`, `inReplyToOf(mail)`, `referencesOf(mail)`, `class Customer { send(m); inbox(); waitFor(pred, ms, label) }`; `V2`, `SMOKE_OPERATOR_PASSWORD`, `run(cmd, args, o?)`, `interface SmokeStack { project; stateDir; gatewayUrl; natsUrl; breakglassSeedFile; greenmail; llm; gate; probeFront; operator; serviceImages(); dumpLogs(); stop() }` (`probeFront: SmtpGateControl`, the stamping front of E9), `startStack(): Promise<SmokeStack>`; the single-import detector's `child_process` row (plan 01c) confirmed to list `'tools/email-e2e/src'`.

- [ ] **Step 1: Write the failing tests**

`v2/tools/email-e2e/src/totp.spec.ts`:

```ts
import { base32Decode, codeAfter, totpCode, totpStep } from './totp';

describe('the test TOTP helper (RFC 6238 SHA-1, RFC 4648 base32)', () => {
  const key = Buffer.from('12345678901234567890', 'ascii');
  it('matches the RFC vectors', () => {
    expect(totpCode(key, totpStep(59_000), 8)).toBe('94287082');
    expect(totpCode(key, totpStep(1_111_111_109_000), 8)).toBe('07081804');
    expect(totpCode(key, totpStep(2_000_000_000_000), 8)).toBe('69279037');
    expect(base32Decode('GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ').toString('ascii')).toBe('12345678901234567890');
  });
  it('codeAfter waits for a later 30 s step and returns its code (auth consumes every step once)', async () => {
    let t = 1_790_000_010_000;
    const used = totpStep(t);
    const r = await codeAfter(key, used, () => t, async (ms) => { t += ms; });
    expect(r.step).toBe(used + 1);
    expect(r.code).toBe(totpCode(key, used + 1));
  });
});
```

`v2/tools/email-e2e/src/gateway-client.spec.ts`:

```ts
// GatewayClient against a fake gateway (node:http): cookies, the CSRF triple, the TOTP steps, the same key on a resend.
import { createServer, type IncomingMessage, type Server } from 'node:http';
import { FakeClock, SequenceIdGenerator } from '@jeeta/kernel';
import { GatewayClient, GatewayError } from './gateway-client';
import { base32Decode, totpCode, totpStep } from './totp';

const SECRET = 'JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP';
const CODES = Array.from({ length: 10 }, (_, i) => (0x1000000000 + i).toString(16));
const CONV = '01900000-0000-7000-8000-00000000c001';
const ORIGIN = 'https://console.smoke.example.com';
let t = Date.parse('2026-10-02T12:00:10.000Z');
const settings = () => ({
  aiMode: 'ON', aiModeChangedAt: '2026-10-02T12:00:00.000Z', aiModeChangedBy: { kind: 'system', id: 'conversation:seed' }, aiModeReason: null,
  sendsHalted: false, sendsHaltedAt: null, sendsHaltedBy: null, haltReason: null, aiNoticeText: 'Bu yanıtı yapay zekâ asistanımız yazdı.', privacyNoticeUrl: null,
  kvkkTransferConfirmedAt: null, kvkkTransferConfirmedBy: null,   // E10 (plan 07): the reply is parsed with SettingsViewSchema
  maxReplyDelayMs: { EMAIL: 14_400_000, WHATSAPP: 3_600_000, INSTAGRAM: 3_600_000 }, firstContactCapPerHour: 10,
});
interface Seen { path: string; headers: IncomingMessage['headers']; body: Record<string, unknown> | null }
const seen: Seen[] = [];
let enabled = false;
let lastStep = -1;
let stepUpAt = 0;
let accessExpired = false;
let server: Server;
let client: GatewayClient;

beforeAll(async () => {
  server = createServer((req, res) => {
    const chunks: Buffer[] = [];
    req.on('data', (c: Buffer) => chunks.push(c));
    req.on('end', () => {
      const text = Buffer.concat(chunks).toString('utf8');
      const body = text === '' ? null : (JSON.parse(text) as Record<string, unknown>);
      const path = req.url ?? '';
      seen.push({ path, headers: req.headers, body });
      const send = (status: number, value: unknown, cookies: string[] = []): void => {
        res.writeHead(status, { 'content-type': 'application/json', ...(cookies.length > 0 ? { 'set-cookie': cookies } : {}) });
        res.end(JSON.stringify(value));
      };
      const fail = (status: number, code: string, details?: Record<string, unknown>): void =>
        send(status, { error: { code, message: code, ...(details ? { details } : {}) }, requestId: '01900000-0000-7000-8000-0000000000e1' });
      const key = base32Decode(SECRET);
      const step = totpStep(t);
      const challenge = { challengeToken: 'c'.repeat(43), challengeExpiresAt: '2026-10-02T12:05:00.000Z' };
      if (path === '/api/auth/login') return send(200, { next: enabled ? 'TOTP' : 'TOTP_ENROLMENT', ...challenge });
      if (path === '/api/auth/totp/enrol') return send(200, { ...challenge, secretBase32: SECRET, otpauthUri: 'otpauth://totp/x', qrSvg: '<svg/>' });
      if (path === '/api/auth/totp/enable') {
        if (body?.['code'] !== totpCode(key, step)) return fail(401, 'AUTH_TOTP_INVALID');
        enabled = true;
        lastStep = step;
        return send(200, { backupCodes: CODES, revokedSessions: 0 });
      }
      if (path === '/api/auth/2fa') {
        if (body?.['method'] !== 'BACKUP_CODE' || body['backupCode'] !== CODES[0]) return fail(401, 'AUTH_BACKUP_CODE_INVALID');
        return send(200, {}, ['__Host-jeeta_at=a1; HttpOnly; Secure; SameSite=Strict; Path=/', '__Secure-jeeta_rt=r1; HttpOnly; Secure; SameSite=Strict; Path=/api/auth']);
      }
      if (path === '/api/auth/step-up') {
        if (step <= lastStep || body?.['code'] !== totpCode(key, step)) return fail(401, 'AUTH_TOTP_REPLAYED');
        lastStep = step;
        stepUpAt = t;
        return send(200, {}, ['__Host-jeeta_at=a2; HttpOnly; Secure; SameSite=Strict; Path=/']);
      }
      if (path === '/api/auth/refresh') {
        if (!String(req.headers.cookie ?? '').includes('__Secure-jeeta_rt=r1')) return fail(401, 'GATEWAY_REFRESH_COOKIE_MISSING');
        accessExpired = false;
        return send(200, {}, ['__Host-jeeta_at=a3; HttpOnly; Secure; SameSite=Strict; Path=/']);
      }
      if (path === '/api/settings') return accessExpired ? fail(401, 'GATEWAY_NOT_AUTHENTICATED') : send(200, settings());
      if (path === '/api/control/sends/resume') {
        return t - stepUpAt > 300_000 ? fail(403, 'STEP_UP_REQUIRED', { maxAgeSec: 300 }) : send(200, { sendsHalted: false, changed: true, at: new Date(t).toISOString() });
      }
      if (path === `/api/conversations/${CONV}/send`) return fail(422, 'CONV_POLICY_REFUSED', { code: 'SENDS_HALTED' });
      return fail(404, 'GATEWAY_ROUTE_NOT_FOUND');
    });
  });
  await new Promise<void>((r) => server.listen(0, '127.0.0.1', () => r()));
  const a = server.address();
  const port = typeof a === 'object' && a !== null ? a.port : 0;
  client = new GatewayClient({
    baseUrl: `http://127.0.0.1:${port}`, origin: ORIGIN, email: 'operator@example.com', password: 'smoke operator passphrase 2026',
    ids: new SequenceIdGenerator(new FakeClock()), now: () => t, sleep: async (ms) => { t += ms; },
  });
});
afterAll(async () => { await new Promise<void>((r) => server.close(() => r())); });

describe('GatewayClient (contracts §7.1–§7.3, spec §7.1)', () => {
  it('first login: enrols over the challenge, signs in with a backup code, steps up with a later TOTP step; every POST carries the CSRF triple', async () => {
    const startStep = totpStep(t);
    await client.login();
    expect(seen.map((s) => s.path)).toEqual(['/api/auth/login', '/api/auth/totp/enrol', '/api/auth/totp/enable', '/api/auth/login', '/api/auth/2fa', '/api/auth/step-up']);
    for (const s of seen) expect(s.headers).toMatchObject({ origin: ORIGIN, 'sec-fetch-site': 'same-origin', 'x-requested-with': 'jeeta-console' });
    expect(seen[2]?.body).toMatchObject({ via: 'challenge', challengeToken: 'c'.repeat(43) });
    expect(seen.at(-1)?.headers.cookie).toContain('__Host-jeeta_at=a1');
    expect(totpStep(t)).toBeGreaterThan(startStep);
    expect(client.stepUpAgeMs()).toBe(0);
  });

  it('a stale step-up: STEP_UP_REQUIRED, a new step-up, the resend with the same Idempotency-Key', async () => {
    t += 301_000;
    seen.length = 0;
    const r = await client.call('v2.conversation.cmd.global-resume', {});
    expect(r.sendsHalted).toBe(false);
    const resumes = seen.filter((s) => s.path === '/api/control/sends/resume');
    expect(resumes).toHaveLength(2);
    expect(resumes[0]?.headers['idempotency-key']).toMatch(/^[0-9a-f-]{36}$/);
    expect(resumes[1]?.headers['idempotency-key']).toBe(resumes[0]?.headers['idempotency-key']);
    expect(seen.map((s) => s.path)).toEqual(['/api/control/sends/resume', '/api/auth/step-up', '/api/control/sends/resume']);
    t += 301_000;
    await expect(client.call('v2.conversation.cmd.global-resume', {}, { stepUp: 'never' })).rejects.toMatchObject({ status: 403, code: 'STEP_UP_REQUIRED' });
  });

  it('an expired access cookie is refreshed once and the request repeated', async () => {
    accessExpired = true;
    seen.length = 0;
    const s = await client.call('v2.conversation.q.settings', {});
    expect(s.aiMode).toBe('ON');
    expect(seen.map((x) => x.path)).toEqual(['/api/settings', '/api/auth/refresh', '/api/settings']);
    expect(seen[2]?.headers.cookie).toContain('__Host-jeeta_at=a3');
  });

  it('a refusal is a GatewayError with its details; path parameters never travel in the body', async () => {
    seen.length = 0;
    const p = client.call('v2.conversation.cmd.operator-send', { conversationId: CONV, text: 'Merhaba' });
    await expect(p).rejects.toBeInstanceOf(GatewayError);
    await expect(p).rejects.toMatchObject({ status: 422, code: 'CONV_POLICY_REFUSED', details: { code: 'SENDS_HALTED' } });
    expect(seen[0]?.body).toEqual({ text: 'Merhaba' });
  });
});
```

`v2/tools/email-e2e/test/stack.smoke.spec.ts`:

```ts
// The whole v2 stack from its real images under deploy/compose/compose.yaml (spec §12.1, §13.1 layer 5). Fails,
// never skips, without Docker.
import { APP_SERVICES, imageTag } from '../src/compose-override';
import { startStack, type SmokeStack } from '../src/stack';
import { until } from '../src/wait';

let stack: SmokeStack | undefined;
beforeAll(async () => { stack = await startStack(); }, 5_400_000);
afterAll(async () => { if (stack !== undefined) { await stack.dumpLogs(); await stack.stop(); } }, 600_000);

describe('the compose stack', () => {
  it('runs every service from its own image, every heartbeat is up, and the operator is signed in through the gateway', async () => {
    const s = stack as SmokeStack;
    const images = await s.serviceImages();
    for (const svc of APP_SERVICES) expect([svc, images[svc]]).toEqual([svc, imageTag(svc)]);
    const snapshot = await until(async () => {
      const snap = await s.operator.call('v2.monitor.q.snapshot', {});
      const up = new Set(snap.services.filter((x) => x.heartbeat === 'up').map((x) => x.service));
      return APP_SERVICES.every((svc) => up.has(svc)) ? snap : null;
    }, 180_000, 'six heartbeats up on the monitor');
    expect(snapshot.control).toMatchObject({ sendsHalted: false, aiMode: 'ON' });
    const me = await s.operator.call('v2.auth.q.me', {});
    expect(me.operator).toMatchObject({ email: 'operator@example.com', twoFactorEnabled: true });
    expect(s.operator.stepUpAgeMs()).toBeLessThan(600_000);
  }, 300_000);
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/email-e2e test -- src/totp.spec.ts src/gateway-client.spec.ts`
Expected: FAIL — `Cannot find module './totp'` and `Cannot find module './gateway-client'`.

Run: `pnpm build && pnpm --filter @jeeta/email-e2e test:smoke -- test/stack.smoke.spec.ts`
Expected: FAIL with `Cannot find module '../src/stack' from 'test/stack.smoke.spec.ts'`.

- [ ] **Step 3: Implement**

```bash
cp tools/console-e2e/e2e/support/totp.ts tools/email-e2e/src/totp.ts
```

Append to `v2/tools/email-e2e/src/totp.ts`:

```ts

/** The code of the first 30 s step after `usedStep`: auth consumes every step once (spec §7.1, AUTH_TOTP_REPLAYED). */
export async function codeAfter(key: Buffer, usedStep: number, now: () => number, sleep: (ms: number) => Promise<void>): Promise<{ code: string; step: number }> {
  while (totpStep(now()) <= usedStep) await sleep(500);
  const step = totpStep(now());
  return { code: totpCode(key, step), step };
}
```

`v2/tools/email-e2e/src/gateway-client.ts`:

```ts
import {
  CSRF_HEADER, CSRF_HEADER_VALUE, HTTP_ROUTES, IDEMPOTENCY_HEADER, RPC, type HttpRoute, type RpcResponse, type RpcSubject,
} from '@jeeta/contracts';
import type { IdGenerator } from '@jeeta/kernel';
import { base32Decode, codeAfter, totpCode, totpStep } from './totp';

/** contracts §6.1(c) STEP_UP_MAX_AGE_SEC. */
export const STEP_UP_WINDOW_MS = 300_000;

export class GatewayError extends Error {
  constructor(readonly status: number, readonly code: string, readonly details: Record<string, unknown> | undefined) {
    super(`${status} ${code}${details === undefined ? '' : ` ${JSON.stringify(details)}`}`);
    this.name = 'GatewayError';
  }
}

export interface GatewayClientOptions {
  baseUrl: string;
  /** GATEWAY_PUBLIC_ORIGIN: the Origin of the CSRF triple (contracts §7.2). */
  origin: string;
  email: string;
  password: string;
  ids: IdGenerator;
  now?: () => number;
  sleep?: (ms: number) => Promise<void>;
}
export interface RawReply { status: number; body: unknown }

function routeOf(subject: RpcSubject): HttpRoute {
  const route = HTTP_ROUTES.find((r) => r.subject === subject);
  if (route === undefined) throw new Error(`no HTTP route for ${subject}`);
  return route;
}

/** contracts §7.1 step 6: path parameters fill the URL; GET carries the rest as ?q=<JSON>, other methods as the body. */
function buildRequest(route: HttpRoute, input: Record<string, unknown>): { url: string; body: Record<string, unknown> | undefined } {
  const params = new Set(route.path.split('/').filter((s) => s.startsWith(':')).map((s) => s.slice(1)));
  const url = route.path.split('/').map((seg) => {
    if (!seg.startsWith(':')) return seg;
    const v = input[seg.slice(1)];
    if (typeof v !== 'string' || v === '') throw new Error(`missing path parameter ${seg.slice(1)}`);
    return encodeURIComponent(v);
  }).join('/');
  const rest = Object.fromEntries(Object.entries(input).filter(([k]) => !params.has(k)));
  if (route.method === 'GET') return { url: Object.keys(rest).length > 0 ? `${url}?q=${encodeURIComponent(JSON.stringify(rest))}` : url, body: undefined };
  return { url, body: rest };
}

/** The operator, as the console would be: same origin, cookies only, the CSRF triple, one key per action (spec §7.7). */
export class GatewayClient {
  private readonly cookies = new Map<string, string>();
  private readonly now: () => number;
  private readonly sleep: (ms: number) => Promise<void>;
  private secret: Buffer | null = null;
  private usedStep = -1;
  private stepUpAtMs = 0;

  constructor(private readonly o: GatewayClientOptions) {
    this.now = o.now ?? (() => Date.now());
    this.sleep = o.sleep ?? ((ms) => new Promise((r) => { setTimeout(r, ms); }));
  }

  async raw(method: string, path: string, body: unknown, idempotencyKey: string | null): Promise<RawReply> {
    const headers: Record<string, string> = { Accept: 'application/json', Origin: this.o.origin, 'Sec-Fetch-Site': 'same-origin', [CSRF_HEADER]: CSRF_HEADER_VALUE };
    if (this.cookies.size > 0) headers['Cookie'] = [...this.cookies].map(([k, v]) => `${k}=${v}`).join('; ');
    if (body !== undefined) headers['Content-Type'] = 'application/json';
    if (idempotencyKey !== null) headers[IDEMPOTENCY_HEADER] = idempotencyKey;
    const res = await fetch(`${this.o.baseUrl}${path}`, { method, headers, ...(body === undefined ? {} : { body: JSON.stringify(body) }) });
    for (const line of res.headers.getSetCookie()) this.takeCookie(line);
    const text = await res.text();
    return { status: res.status, body: text === '' ? null : (JSON.parse(text) as unknown) };
  }

  private takeCookie(line: string): void {
    const [pair = '', ...attrs] = line.split(';');
    const eq = pair.indexOf('=');
    if (eq <= 0) return;
    const name = pair.slice(0, eq).trim();
    const value = pair.slice(eq + 1).trim();
    if (value === '' || attrs.some((a) => /^\s*max-age=0\s*$/i.test(a))) this.cookies.delete(name);
    else this.cookies.set(name, value);
  }

  private errorOf(r: RawReply): GatewayError {
    const e = (r.body as { error?: { code?: unknown; details?: unknown } } | null)?.error;
    const code = typeof e?.code === 'string' ? e.code : `HTTP_${r.status}`;
    const details = typeof e?.details === 'object' && e.details !== null ? (e.details as Record<string, unknown>) : undefined;
    return new GatewayError(r.status, code, details);
  }

  private async post(path: string, body: unknown): Promise<Record<string, unknown>> {
    const r = await this.raw('POST', path, body, null);
    if (r.status < 200 || r.status >= 300) throw this.errorOf(r);
    return (r.body ?? {}) as Record<string, unknown>;
  }

  /** A fresh stack's seeded operator has no TOTP: enrol over the challenge, sign in with a backup code, step up. */
  async login(): Promise<void> {
    const first = await this.post('/api/auth/login', { email: this.o.email, password: this.o.password });
    if (first['next'] !== 'TOTP_ENROLMENT') throw new Error(`expected the first login to ask for TOTP enrolment, got ${String(first['next'])}`);
    const challengeToken = String(first['challengeToken']);
    const enrol = await this.post('/api/auth/totp/enrol', { via: 'challenge', challengeToken });
    this.secret = base32Decode(String(enrol['secretBase32']));
    const step = totpStep(this.now());
    const enabled = await this.post('/api/auth/totp/enable', { via: 'challenge', challengeToken, code: totpCode(this.secret, step) });
    this.usedStep = step;
    const backupCodes = enabled['backupCodes'] as string[];
    const second = await this.post('/api/auth/login', { email: this.o.email, password: this.o.password });
    await this.post('/api/auth/2fa', { method: 'BACKUP_CODE', challengeToken: String(second['challengeToken']), backupCode: backupCodes[0] });
    await this.stepUp();
  }

  /** spec §7.1: a TOTP of a step not used before; the new access cookie carries stepUpAt = now. */
  async stepUp(): Promise<void> {
    if (this.secret === null) throw new Error('login() first');
    const { code, step } = await codeAfter(this.secret, this.usedStep, this.now, this.sleep);
    await this.post('/api/auth/step-up', { code });
    this.usedStep = step;
    this.stepUpAtMs = this.now();
  }

  async refresh(): Promise<void> {
    await this.post('/api/auth/refresh', undefined);
  }

  stepUpAgeMs(): number {
    return this.now() - this.stepUpAtMs;
  }

  /** Waits until the last step-up is older than the 300 s window (to prove a command needs a fresh one). */
  async waitStepUpStale(): Promise<void> {
    while (this.stepUpAgeMs() <= STEP_UP_WINDOW_MS + 1_000) await this.sleep(1_000);
  }

  /** One HTTP_ROUTES call. A 401 refreshes once; a STEP_UP_REQUIRED steps up once and resends with the SAME key. */
  async call<S extends RpcSubject>(subject: S, input: Record<string, unknown>, opts: { idempotencyKey?: string; stepUp?: 'auto' | 'never' } = {}): Promise<RpcResponse<S>> {
    const route = routeOf(subject);
    const { url, body } = buildRequest(route, input);
    const key = route.method === 'GET' ? null : (opts.idempotencyKey ?? this.o.ids.next());
    let refreshed = false;
    let steppedUp = false;
    for (;;) {
      const r = await this.raw(route.method, url, body, key);
      if (r.status >= 200 && r.status < 300) return (RPC[subject].response as { parse(v: unknown): unknown }).parse(r.body) as RpcResponse<S>;
      const e = this.errorOf(r);
      if (e.code === 'GATEWAY_NOT_AUTHENTICATED' && !refreshed) { refreshed = true; await this.refresh(); continue; }
      if (e.code === 'STEP_UP_REQUIRED' && opts.stepUp !== 'never' && !steppedUp) { steppedUp = true; await this.stepUp(); continue; }
      throw e;
    }
  }
}
```

`v2/tools/email-e2e/src/customer.ts`:

```ts
import { randomUUID } from 'node:crypto';
import { deliver, headerOf, readMailbox, type FetchedMail, type GreenMail } from '@jeeta/test-kit';
import { until } from './wait';

/** The customer of the smoke (synthetic; the reserved example.net domain). */
export const CUSTOMER = 'customer@example.net';
export const bareId = (id: string | null | undefined): string => (id ?? '').trim().replace(/^<|>$/g, '');
/** Every <id> of a Message-ID / In-Reply-To / References value, without the angle brackets, in order. */
export const idsOf = (value: string | null): string[] => (value === null ? [] : [...value.matchAll(/<([^<>\s]+)>/g)].map((m) => m[1] ?? ''));
export const inReplyToOf = (m: FetchedMail): string | null => idsOf(headerOf(m, 'in-reply-to'))[0] ?? null;
export const referencesOf = (m: FetchedMail): string[] => idsOf(headerOf(m, 'references'));

/** Writes to the business mailboxes over GreenMail's SMTP and reads its own INBOX over IMAP, like a mail client. */
export class Customer {
  constructor(private readonly gm: GreenMail, readonly address: string = CUSTOMER) {}

  /** Returns the bare Message-ID the mail carried. */
  async send(m: { to: string; subject: string; text: string; inReplyTo?: string; references?: string[] }): Promise<string> {
    const r = await deliver(this.gm, {
      from: this.address, to: m.to, subject: m.subject, text: m.text, messageId: `smoke-${randomUUID()}@example.net`,
      ...(m.inReplyTo === undefined ? {} : { inReplyTo: m.inReplyTo }), ...(m.references === undefined ? {} : { references: m.references }),
    });
    return bareId(r.messageId);
  }

  inbox(): Promise<FetchedMail[]> {
    return readMailbox(this.gm, { user: this.address, password: 'smoke' });
  }

  waitFor(pred: (m: FetchedMail) => boolean, ms: number, label: string): Promise<FetchedMail> {
    return until(async () => (await this.inbox()).find(pred) ?? null, ms, label, 1_000);
  }
}
```

`v2/tools/email-e2e/src/stack.ts`:

```ts
import { spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { SystemClock, UuidV7Generator } from '@jeeta/kernel';
import { TEST_IMAGES, requireDocker, type GreenMail } from '@jeeta/test-kit';
import {
  APP_SERVICES, ENV_FILES, MIGRATE_SERVICES, SECRETS, SMOKE_IMAGES, SMOKE_OPERATOR_EMAIL, SMOKE_ORIGIN, envOverrides, imageTag, renderComposeOverride,
  renderEnvFile, type SmokeImage,
} from './compose-override';
import { GatewayClient } from './gateway-client';
import { LlmStubControl, SmtpGateControl } from './stub-controls';
import { sleep, until } from './wait';

/** v2/ (this file is v2/tools/email-e2e/src/stack.ts). */
export const V2 = resolve(__dirname, '..', '..', '..');
export const SMOKE_OPERATOR_PASSWORD = 'smoke operator passphrase 2026';
const BASE_COMPOSE = join(V2, 'deploy', 'compose', 'compose.yaml');
const LOG_DIR = resolve(__dirname, '..', 'test-results', 'logs');
const DB_SERVICES = ['auth', 'mail', 'conversation', 'agent', 'monitor'] as const;
type DbService = (typeof DB_SERVICES)[number];
const KEY_RING_SERVICES = ['auth', 'mail', 'conversation', 'monitor'] as const;
const LONG_RUNNING: readonly string[] = ['postgres', 'nats', ...APP_SERVICES, 'greenmail', 'smtp-gate', 'probe-front', 'llm-stub'];
const HEALTHCHECKED = new Set<string>(['postgres', 'nats', ...APP_SERVICES]);
const ONE_SHOTS: readonly string[] = ['nats-provision', ...MIGRATE_SERVICES];
const BUILDS: ReadonlyArray<{ image: SmokeImage; file: string; target: 'runtime' | 'migrate' | null }> = [
  ...APP_SERVICES.map((s) => ({ image: s, file: `services/${s}/Dockerfile`, target: 'runtime' as const })),
  ...DB_SERVICES.map((s) => ({ image: `${s}-migrate` as SmokeImage, file: `services/${s}/Dockerfile`, target: 'migrate' as const })),
  { image: 'nats-provision', file: 'deploy/nats/Dockerfile', target: null },
];

export interface RunResult { code: number; out: string; err: string }

/** Runs a program with an argument array (never a shell); resolves with its exit code and output. */
export function run(cmd: string, args: readonly string[], o: { input?: string; env?: NodeJS.ProcessEnv; cwd?: string } = {}): Promise<RunResult> {
  return new Promise((resolvePromise) => {
    const child = spawn(cmd, [...args], { cwd: o.cwd ?? V2, env: o.env ?? process.env, stdio: ['pipe', 'pipe', 'pipe'] });
    let out = '';
    let err = '';
    child.stdout.on('data', (d: Buffer) => { out += d.toString(); });
    child.stderr.on('data', (d: Buffer) => { err += d.toString(); });
    child.on('error', (e) => resolvePromise({ code: 127, out, err: `${err}${e.message}` }));
    child.on('close', (code) => resolvePromise({ code: code ?? 1, out, err }));
    child.stdin.end(o.input ?? '');
  });
}
function must(r: RunResult, label: string): RunResult {
  if (r.code !== 0) throw new Error(`${label} failed (exit ${r.code}):\n${`${r.out}\n${r.err}`.slice(-4000)}`);
  return r;
}

export interface SmokeStack {
  project: string;
  stateDir: string;
  gatewayUrl: string;
  /** nats://127.0.0.1:<port>, for the host CLI `jeeta stop-all`. */
  natsUrl: string;
  /** The breakglass user's seed (keygen's 0400 file, owned by the test user). */
  breakglassSeedFile: string;
  greenmail: GreenMail;
  llm: LlmStubControl;
  gate: SmtpGateControl;
  /** The probe mailbox's submission server: the same script, stamping Authentication-Results (E9). */
  probeFront: SmtpGateControl;
  /** Signed in and stepped up. */
  operator: GatewayClient;
  serviceImages(): Promise<Record<string, string>>;
  dumpLogs(): Promise<string>;
  stop(): Promise<void>;
}

/** Secrets, nkeys, nats.conf, certificates, env files and host mounts of one run (deploy/dev/stack.sh's moves). */
async function prepareState(dir: string): Promise<Record<DbService, string>> {
  const at = (rel: string): string => join(dir, rel);
  for (const d of ['etc/nats/keys', 'env', 'tls', 'monitor-state', 'jobs', 'timesync', 'conversation']) mkdirSync(at(d), { recursive: true });
  const put = (name: string, content: string | Uint8Array): void => {
    const s = SECRETS[name];
    if (s === undefined) throw new Error(`unknown secret ${name}`);
    mkdirSync(dirname(at(s.path)), { recursive: true });
    writeFileSync(at(s.path), content, { mode: 0o400 });
  };
  must(await run(process.execPath, [join(V2, 'deploy/nats/dist/keygen.js'), '--dir', at('etc/nats/keys')]), 'nkey generation (run `pnpm build` first)');
  must(await run(process.execPath, [join(V2, 'deploy/nats/dist/render-config.js'), '--keys', at('etc/nats/keys/public-keys.json'), '--out', at('etc/nats/nats.conf')]), 'nats.conf');
  chmodSync(at('etc/nats/nats.conf'), 0o644);
  put('provisioner_nats_seed', readFileSync(at('etc/nats/keys/provisioner.nk')));
  for (const svc of APP_SERVICES) put(`${svc}_nats_seed`, readFileSync(at(`etc/nats/keys/${svc}.nk`)));
  const db = Object.fromEntries(DB_SERVICES.map((s) => [s, randomBytes(24).toString('hex')])) as Record<DbService, string>;
  put('postgres_password', randomBytes(24).toString('hex'));
  for (const s of DB_SERVICES) put(`${s}_database_url`, `postgresql://v2_${s}:${db[s]}@postgres:5432/v2_${s}`);
  for (const s of KEY_RING_SERVICES) put(`${s}_secret_keys`, `k1:${randomBytes(32).toString('base64')}`);
  put('agent_anthropic_api_key', 'smoke-not-a-real-key');
  put('auth_seed_operator_password', SMOKE_OPERATOR_PASSWORD);
  put('cloudflared_tunnel_token', 'smoke-unused');
  must(await run('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '2', '-subj', '/CN=jeeta-v2-smoke',
    '-addext', 'subjectAltName=DNS:greenmail,DNS:smtp-gate,DNS:probe-front,DNS:localhost,IP:127.0.0.1', '-keyout', at('tls/smoke.key'), '-out', at('tls/smoke.crt')]), 'test certificate');
  must(await run('openssl', ['pkcs12', '-export', '-in', at('tls/smoke.crt'), '-inkey', at('tls/smoke.key'), '-name', 'greenmail', '-passout', 'pass:changeit', '-out', at('tls/smoke.p12')]), 'GreenMail keystore');
  copyFileSync(at('tls/smoke.crt'), at('tls/ca.pem'));
  for (const f of ['smoke.key', 'smoke.crt', 'smoke.p12', 'ca.pem']) chmodSync(at(`tls/${f}`), 0o644);   // a throw-away test certificate
  const overrides = envOverrides();
  for (const name of ENV_FILES) {
    writeFileSync(at(`env/${name}.env`), renderEnvFile(readFileSync(join(V2, 'deploy/env', `${name}.env.example`), 'utf8'), overrides[name]), { mode: 0o644 });
  }
  writeFileSync(at('timesync/synchronized'), '', { mode: 0o644 });
  return db;
}

/** Hands every secret to the uid that reads it and the two writable host mounts to theirs (a root container, as stack.sh). */
async function handOver(dir: string): Promise<void> {
  const script = [
    ...Object.values(SECRETS).map((s) => `chown ${s.uid}:${s.uid} /s/${s.path}`),
    'chown 10160:10160 /s/monitor-state', 'chmod 0700 /s/monitor-state', 'chown 10140:10140 /s/conversation', 'chmod 0700 /s/conversation',
    'chmod 0755 /s/jobs /s/timesync /s/tls',
  ].join(' && ');
  must(await run('docker', ['run', '--rm', '--label', 'jeeta-v2-test=1', '-v', `${dir}:/s`, '--entrypoint', 'sh', TEST_IMAGES.postgres, '-c', script]), 'secret hand-over');
}

/** Removes the state directory, whose files now belong to other uids. */
async function wipe(dir: string): Promise<void> {
  await run('docker', ['run', '--rm', '--label', 'jeeta-v2-test=1', '-v', `${dir}:/s`, '--entrypoint', 'sh', TEST_IMAGES.postgres, '-c', 'rm -rf /s/* /s/.[!.]* || true']);
  rmSync(dir, { recursive: true, force: true });
}

async function buildImages(): Promise<void> {
  const extraCa = process.env['NODE_EXTRA_CA_CERTS'];
  const queue = [...BUILDS];
  const worker = async (): Promise<void> => {
    for (let b = queue.shift(); b !== undefined; b = queue.shift()) {
      const args = ['build', '-q', '-f', b.file, ...(b.target === null ? [] : ['--target', b.target]),
        ...(extraCa === undefined || extraCa === '' ? [] : ['--secret', `id=extra_ca,src=${extraCa}`]), '-t', imageTag(b.image), '.'];
      must(await run('docker', args, { cwd: V2 }), `docker build ${imageTag(b.image)}`);
    }
  };
  await Promise.all([worker(), worker(), worker()]);
}

type PsRow = { Service: string; State: string; Health: string; ExitCode: number };
const parsePs = (out: string): PsRow[] => {
  const t = out.trim();
  if (t.startsWith('[')) return JSON.parse(t) as PsRow[];
  return t.split('\n').filter((l) => l.trim().startsWith('{')).map((l) => JSON.parse(l) as PsRow);
};

export async function startStack(): Promise<SmokeStack> {
  await requireDocker();
  const project = `jeeta-v2-smoke-${process.pid}-${randomBytes(3).toString('hex')}`;
  const stateDir = mkdtempSync(join(tmpdir(), 'jeeta-v2-smoke-'));
  const overridePath = join(stateDir, 'compose.smoke.yaml');
  const env: NodeJS.ProcessEnv = { ...process.env, JEETA_ETC: join(stateDir, 'etc'), JEETA_NETWORK: project, JEETA_IMAGE_NATS_PROVISION: imageTag('nats-provision') };
  const compose = (args: readonly string[], input?: string): Promise<RunResult> =>
    run('docker', ['compose', '-p', project, '-f', BASE_COMPOSE, '-f', overridePath, ...args], { env, cwd: V2, ...(input === undefined ? {} : { input }) });
  const log = (step: string): void => { process.stdout.write(`smoke ${project}: ${step}\n`); };
  const dumpLogs = async (): Promise<string> => {
    mkdirSync(LOG_DIR, { recursive: true });
    const r = await compose(['logs', '--no-color', '--timestamps']);
    const file = join(LOG_DIR, `${project}.log`);
    writeFileSync(file, `${r.out}\n${r.err}`);
    return file;
  };
  const stop = async (): Promise<void> => {
    await compose(['down', '-v', '--remove-orphans', '--timeout', '30']);
    await wipe(stateDir);
  };
  const waitStack = async (longRunning: readonly string[], oneShots: readonly string[], ms: number): Promise<void> => {
    const deadline = Date.now() + ms;
    for (;;) {
      const rows = parsePs(must(await compose(['ps', '-a', '--format', 'json']), 'compose ps').out);
      const pending: string[] = [];
      for (const name of longRunning) {
        const row = rows.find((x) => x.Service === name);
        if (row === undefined || row.State !== 'running' || (HEALTHCHECKED.has(name) && row.Health !== 'healthy')) pending.push(`${name}=${row?.State ?? 'absent'}/${row?.Health ?? ''}`);
      }
      for (const name of oneShots) {
        const row = rows.find((x) => x.Service === name);
        if (row?.State === 'exited' && row.ExitCode !== 0) throw new Error(`${name} exited ${row.ExitCode}:\n${(await compose(['logs', '--no-color', '--tail', '60', name])).out}`);
        if (row === undefined || row.State !== 'exited') pending.push(`${name}=${row?.State ?? 'absent'}`);
      }
      if (pending.length === 0) return;
      if (Date.now() > deadline) throw new Error(`the stack is not ready after ${ms} ms: ${pending.join(', ')}\n${(await compose(['logs', '--no-color', '--tail', '40'])).out}`);
      await sleep(2_000);
    }
  };
  const config = async (): Promise<{ services: Record<string, { image?: string }>; secrets?: Record<string, { file?: string }> }> =>
    JSON.parse(must(await compose(['config', '--format', 'json']), 'compose config').out) as { services: Record<string, { image?: string }>; secrets?: Record<string, { file?: string }> };

  try {
    log('preparing the state directory');
    const db = await prepareState(stateDir);
    writeFileSync(overridePath, renderComposeOverride({ project, stateDir, stubsDir: join(V2, 'tools', 'email-e2e', 'stubs') }));
    await handOver(stateDir);
    if (process.env['JEETA_SMOKE_SKIP_BUILD'] === '1') log('JEETA_SMOKE_SKIP_BUILD=1: using the images already tagged');
    else { log('building the images'); await buildImages(); }
    const cfg = await config();
    const problems: string[] = [];
    for (const s of SMOKE_IMAGES) if (cfg.services[s]?.image !== imageTag(s)) problems.push(`service ${s}: image ${cfg.services[s]?.image ?? 'absent'}`);
    for (const [name, sec] of Object.entries(cfg.secrets ?? {})) {
      if (sec.file === undefined || !sec.file.startsWith(stateDir) || !existsSync(sec.file)) problems.push(`secret ${name}: ${sec.file ?? 'no file'}`);
    }
    if (problems.length > 0) throw new Error(`deploy/compose/compose.yaml has what the smoke override does not know (add it to src/compose-override.ts):\n${problems.join('\n')}`);
    log('starting postgres and nats');
    must(await compose(['up', '-d', 'postgres', 'nats']), 'compose up postgres nats');
    await waitStack(['postgres', 'nats'], [], 180_000);
    log('bootstrapping the five databases');
    const sql = DB_SERVICES.map((s) => `\\set v2_${s}_password ${db[s]}\n\\i /bootstrap/init/010-${s}.sql\n`).join('');
    must(await compose(['exec', '-T', 'postgres', 'psql', '-U', 'postgres', '-d', 'postgres', '-v', 'ON_ERROR_STOP=1', '-q'], sql), 'database bootstrap');
    log('starting the stack');
    must(await compose(['up', '-d']), 'compose up');
    await waitStack(LONG_RUNNING, ONE_SHOTS, 600_000);
    const port = async (svc: string, p: number): Promise<number> => {
      const m = /:(\d+)\s*$/.exec(must(await compose(['port', svc, String(p)]), `compose port ${svc} ${p}`).out.trim());
      if (m?.[1] === undefined) throw new Error(`no published port for ${svc}:${p}`);
      return Number(m[1]);
    };
    const [gw, nats, smtp, smtps, imap, imaps, api, gateCtl, frontCtl, llmCtl] = await Promise.all([
      port('gateway', 4100), port('nats', 4222), port('greenmail', 3025), port('greenmail', 3465), port('greenmail', 3143), port('greenmail', 3993),
      port('greenmail', 8080), port('smtp-gate', 8082), port('probe-front', 8082), port('llm-stub', 8081),
    ]);
    const greenmail: GreenMail = {
      host: '127.0.0.1', smtpPort: smtp, smtpsPort: smtps, imapPort: imap, imapsPort: imaps, apiPort: api, caPem: readFileSync(join(stateDir, 'tls', 'ca.pem'), 'utf8'),
      reset: async () => { const r = await fetch(`http://127.0.0.1:${api}/api/service/reset`, { method: 'POST' }); if (!r.ok) throw new Error(`GreenMail reset: ${r.status}`); },
      stop: () => Promise.resolve(),
    };
    await until(async () => ((await fetch(`http://127.0.0.1:${api}/api/service/readiness`)).ok ? true : null), 120_000, 'GreenMail');
    const llm = new LlmStubControl(`http://127.0.0.1:${llmCtl}`);
    const gate = new SmtpGateControl(`http://127.0.0.1:${gateCtl}`);
    const probeFront = new SmtpGateControl(`http://127.0.0.1:${frontCtl}`);
    await until(() => llm.health(), 60_000, 'the llm stub');
    await until(() => gate.health(), 60_000, 'the smtp gate');
    await until(() => probeFront.health(), 60_000, 'the probe front');
    const gatewayUrl = `http://127.0.0.1:${gw}`;
    await until(async () => ((await fetch(`${gatewayUrl}/health/ready`)).ok ? true : null), 180_000, 'the gateway ready');
    log('signing the operator in through the gateway');
    const operator = new GatewayClient({ baseUrl: gatewayUrl, origin: SMOKE_ORIGIN, email: SMOKE_OPERATOR_EMAIL, password: SMOKE_OPERATOR_PASSWORD, ids: new UuidV7Generator(new SystemClock()) });
    await operator.login();
    log('ready');
    return {
      project, stateDir, gatewayUrl, natsUrl: `nats://127.0.0.1:${nats}`, breakglassSeedFile: join(stateDir, 'etc', 'nats', 'keys', 'breakglass.nk'),
      greenmail, llm, gate, probeFront, operator,
      serviceImages: async () => Object.fromEntries(Object.entries((await config()).services).map(([name, s]) => [name, s.image ?? ''])),
      dumpLogs, stop,
    };
  } catch (e) {
    await dumpLogs().catch(() => undefined);
    await stop().catch(() => undefined);
    throw e;
  }
}
```

`src/stack.ts` imports `node:child_process` (Docker Compose, the built entry points), and plan 01c's single-import detector scans `tools/**` production files (rule 5; contracts §3.9 lists `tools/email-e2e/src/**`, D306). Plan 01c already allows it: the `allowed: at(...)` call of the row whose `name` is `'child_process'` in `v2/tools/arch/src/rules/import-sites.ts` ends `…, 'tools/arch/src', 'tools/console-e2e/e2e', 'tools/email-e2e/src'),`. Check it, do not edit it:

```bash
grep -c "'tools/email-e2e/src'" tools/arch/src/rules/import-sites.ts
```

Expected: `1`. Only if it prints `0` (a plan 01c checkout from before D306) append `'tools/email-e2e/src'` as the last argument of that `at(...)` call, after whatever argument ends it now — do not assume it is `'tools/arch/src'`: plan 04 appends `'tools/console-e2e/e2e'` when its own entry is missing — and run the `grep` again (`1`).

- [ ] **Step 4: Run them and see them pass**

```bash
pnpm --filter @jeeta/email-e2e test
pnpm build && pnpm --filter @jeeta/email-e2e typecheck
pnpm arch:test
pnpm --filter @jeeta/email-e2e test:smoke -- test/stack.smoke.spec.ts
docker ps -a --filter label=jeeta-v2-test=1 -q
```

Expected: the unit suite passes (Task 16's 6, Task 17's 5, `totp.spec.ts` 2, `gateway-client.spec.ts` 4); the type-check prints nothing; `pnpm arch:test` passes, `single-import-sites.arch.spec.ts` included (a row without `'tools/email-e2e/src'` would fail it naming `tools/email-e2e/src/stack.ts` and `child_process`); the smoke prints `smoke jeeta-v2-smoke-…: building the images` (about 15–40 minutes on a cold Docker cache, seconds on a warm one; `JEETA_SMOKE_SKIP_BUILD=1` reuses the tags), then `… ready`, then PASS, 1 test (`runs every service from its own image, every heartbeat is up, and the operator is signed in through the gateway`); the last command prints nothing. If `compose config` lists something the override does not know, the error names the secret or the service: add it to `SECRETS` / `CONTAINER_PORTS` in `compose-override.ts` and its test, never to the compose file.

- [ ] **Step 5: Commit**

```bash
git add tools/email-e2e/src/totp.ts tools/email-e2e/src/totp.spec.ts tools/email-e2e/src/gateway-client.ts tools/email-e2e/src/gateway-client.spec.ts tools/email-e2e/src/customer.ts tools/email-e2e/src/stack.ts tools/email-e2e/test/stack.smoke.spec.ts tools/arch/src/rules/import-sites.ts
git commit -m "test(v2-e2e): bring the whole stack up from its images and sign the operator in through the gateway"
```

---

### Task 19: The e-mail loop over the compose stack — the thread, IDLE, the probe, the three takeover races and the global stop

Spec §13.1 layer 5 ("posta girer → konuşma → betikli LLM → yanıt gerçek hattan çıkar → doğru zincir başlıklarıyla geri okunur; IDLE yolu; devralma üç yarış koşulunda AI'ı durdurur; genel durdurma"), §8.1 (the flow and its hops), §8.3 (the acceptance test: in each of the three races — while the AI decides, while its mail waits in the channel queue, while it waits for a retry — 100 runs, zero AI mails), §8.4 and §9.6 (the probe and its failure classes), §8.5 (global stop from the board and `jeeta stop-all`; "komuttan sonra 1 saniye içinde"; receiving goes on with `SENDS_HALTED`; lifting needs a step-up and re-triggers only the newest young turn), §7.2 "ilk temas", §7.3 "Devralma", "Gönderim çiti", "Yeniden tetikleme", B1, §15.2 "Uyum"; contracts §6.2(c) (`connect-mailbox`, `mailbox-health`, `ledger`), §6.3(c) (S3 one OPEN conversation per contact and account, *SendTurn*, settle and retry, *Cancellation*, *Pause / resume / re-trigger*, `AI_CAPS`, `LOOP_GUARD`), §6.4(c) (the agent's run order), §6.6(c) (`set-probe-mailbox`, `run-probe`, `probe-runs`), §7.3 (`HTTP_ROUTES`), `STEP_UP`, plan 07's `jeeta stop-all` (Task 15) and Tasks 16–18 here.

How the scenario is built, and why:

- **Three BUSINESS mailboxes (E7).** Mail's rate gate allows 10 sends a minute and 120 an hour per mailbox and counts a send refused at the fence (`FAILED{PAUSED}`) or failed with `451`. A send-holding race therefore gets its own mailbox and starts a run at most every 7 s: race 1 (no send) and race 2 use `shop-race-b@example.com`, race 3 uses `shop-race-c@example.com`; the thread, the probe and the global stop use `shop@example.com`, connected first, so the monitor's probe targets it.
- **The KVKK gate (E10, plan 07).** The gate holds customer turns, not the account switch (spec §7.3 "KVKK kapısı"): the set-up switches the AI of all three BUSINESS accounts on before any declaration exists, answers the first contacts of the race mailboxes, and then shows that a known customer's new mail is stored `AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}`, sits on the "insan bekliyor" list (`attention` `SUPPRESSED_INBOUND{KVKK_NOT_CONFIRMED}`) and reaches no model. Only then does it save the privacy link and the operator's declaration through `set-notice-settings` (who = the operator's id, when = an ISO time; a repeated `true` keeps the first date). From then on the AI answers customers (the thread test is the proof) and every first reply carries the privacy link (spec §7.3 "AI bildirimi"); the assertions below look for the reply text and the AI notice by containment, so the link does not change them. The probe test, last, withdraws the declaration (`false` clears who and when): a known customer's new mail waits for a human again while an e-mail probe passes (probe conversations are exempt), and after the declaration is recorded again the next customer mail is answered by the AI. Until the declaration exists a customer's very first mail may carry either hold code, so the set-up's first contacts accept `FIRST_CONTACT_UNAUTHENTICATED` or `KVKK_NOT_CONFIRMED`; the thread test's first contact, after the declaration, must be `FIRST_CONTACT_UNAUTHENTICATED`.
- **First contact.** Customer mail reaches GreenMail directly, with no `Authentication-Results`, so every customer's first mail to a mailbox is `AUTOMATION_SUPPRESSED{FIRST_CONTACT_UNAUTHENTICATED}` (spec problem 1). Each mailbox starts with an operator reply; mail then knows the customer (an earlier `SENT` to that address) and later mails are allowed.
- **A fresh conversation per race run.** One OPEN conversation per contact and account (S3), and a resumed conversation would be re-triggered (§7.3). Each run therefore pauses ("Devral"), waits until the run settles, and closes the conversation; the next mail opens a new one. So `AI_CAPS` (PENDING + SENT + UNCONFIRMED AI turns; a cancelled turn is `FAILED`) and `LOOP_GUARD` never see more than one turn per run.
- **The race windows**, each reached before "Devral" is pressed: race 1 — the scripted model holds the agent's call (`llm.state().held ≥ 1`), released after the pause, so the proposal meets `REJECTED{PAUSED}`; race 2 — the SMTP front holds mail's `prepare()` (the greeting, EHLO, AUTH, RSET, NOOP) before its fence (`sendRequestedAt` set and `heldConnections ≥ 1`), released after the pause; race 3 — the front answers the first `MAIL FROM` with `451`, so the AI turn waits for its retry (`PENDING`, `attemptNo` 2, `retryAt` set; the retry would run 30 s later). Each run asserts `pastPointOfNoReturn = []` and the settled outcome (race 1: no AI turn, the trigger's reason `PAUSED`; races 2 and 3: the AI turn `FAILED`). After the race, 40 s later (past the last retry), the SMTP front has passed no message and the customer's inbox has not grown.
- **Global stop** reuses the race-2 window: the AI reply to a third mail is held before mail's fence, the stop arrives, the settings already say halted when the reply returns, the monitor's e-mail probe reports the pause `SENDS_HALTED` (spec §7.6 "Durdurulmuşken prob çalışmaz"), the held send is released into a denied fence, a fourth mail is still received (`SENDS_HALTED`), the resume is refused with a stale step-up and accepted after a new one, and only the fourth mail is answered. The test runs after race 1 (eight minutes), so the step-up of the set-up is stale; `waitStepUpStale()` covers a shortened run.
- **The probe runs last.** The probe mailbox submits through `probe-front`, which stamps `Authentication-Results` (spec §13.1, E9). Mail judges a probe mail by its own stamp (spec §7.2), so the first probe after the marker key reaches mail — scheduled, or the operator run the test starts — PASSES, with no `MARKER_LOST` run, and sets `authResultsPresent` (spec problem 1). A passing probe is answered through `smtp-gate`, so the probe mailbox is set only after race 3: before that the monitor's e-mail probe is paused `NOT_CONFIGURED` and cannot add a send to a race's counters or take its one-shot `451` (the global-stop test still sees `SENDS_HALTED`, which comes first among the pause reasons). A scheduled `full` run asks the seeded question, so the scripted model's text then carries `PROBE_FULL_EXPECTED_TOKEN`.
- **`jeeta stop-all`** runs the built CLI with the run's breakglass seed against the published NATS port. Its "no NATS" fallback stops `jeeta-v2` senders on the machine, so `docker` and `systemctl` are shadowed by scripts that refuse, for the case the bus is unreachable.
- `SMOKE_RACE_RUNS` (default 100) may be lowered, and `SMOKE_SELF_CHECK=skip-takeover` (races without "Devral", to watch them fail) set, only in a developer's shell: the file refuses both under `CI`.

**Files:**
- Create: `v2/tools/email-e2e/test/email-loop.smoke.spec.ts`
- Modify: `.github/workflows/v2-ci.yml` (job `compose-smoke`), `docs/v2/contracts.md` (§6.2(c): E7)

**Interfaces:**
- Consumes: Task 18 — `startStack`, `SmokeStack` (`operator`, `greenmail`, `llm`, `gate`, `probeFront`, `natsUrl`, `breakglassSeedFile`, `stateDir`, `dumpLogs`, `stop`), `run`, `V2`, `GatewayClient.call` / `waitStepUpStale`, `GatewayError`, `Customer`, `CUSTOMER`, `inReplyToOf`, `referencesOf`; Task 17 — `SMOKE_PROBE_DOMAIN`; Task 16 — `sleep`, `until`, `LlmStubControl.setMode/state/release`, `SmtpGateControl.setMode/state/release` (`state().stamped`); `@jeeta/test-kit` — `headerOf`, `readMailbox`, `FetchedMail`; `@jeeta/contracts` — `RpcResponse`, `PROBE_FULL_EXPECTED_TOKEN`; plan 07 — the KVKK gate of E10; the gateway routes of `v2.mail.cmd.connect-mailbox`, `v2.mail.q.mailboxes`, `v2.mail.q.mailbox-health`, `v2.mail.q.ledger`, `v2.conversation.q.{settings,accounts,list,history}`, `v2.conversation.cmd.{set-account-ai,set-notice-settings,operator-send,pause-ai,resume-ai,close,global-stop,global-resume}`, `v2.agent.q.{profile,knowledge}`, `v2.agent.cmd.upsert-knowledge-doc`, `v2.monitor.cmd.{set-probe-mailbox,run-probe}`, `v2.monitor.q.{alert-channels,probe-runs,snapshot}`; the built `deploy/jeeta/dist/cli.js` (plan 07).
- Produces: the compose smoke of spec §13.1 layer 5 (8 tests) and the CI lane that runs it.

- [ ] **Step 1: Write the test**

`v2/tools/email-e2e/test/email-loop.smoke.spec.ts`:

```ts
// The compose smoke of spec §13.1 layer 5 over the real images (Tasks 16–18): mail in → conversation → scripted model →
// reply out through the real lane → read back in the same thread; the IDLE path; the e-mail probe; takeover in the
// three race conditions of spec §8.3, SMOKE_RACE_RUNS (default 100) runs each; global stop from the console and from
// the machine. The test reaches the stack only as the operator (HTTP through the gateway) and as the customer (SMTP and
// IMAP at GreenMail). Every address is synthetic (example.com / .org / .net).
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { PROBE_FULL_EXPECTED_TOKEN, type RpcResponse } from '@jeeta/contracts';
import { headerOf, readMailbox, type FetchedMail } from '@jeeta/test-kit';
import { SMOKE_PROBE_DOMAIN } from '../src/compose-override';
import { CUSTOMER, Customer, inReplyToOf, referencesOf } from '../src/customer';
import { GatewayError, type GatewayClient } from '../src/gateway-client';
import { V2, run, startStack, type SmokeStack } from '../src/stack';
import { sleep, until } from '../src/wait';

type Mailbox = RpcResponse<'v2.mail.cmd.connect-mailbox'>['mailbox'];
type Conversation = RpcResponse<'v2.conversation.q.list'>['conversations'][number];
type Turn = RpcResponse<'v2.conversation.q.history'>['turns'][number];
type ProbeRun = RpcResponse<'v2.monitor.q.probe-runs'>['runs'][number];
type RaceNo = 1 | 2 | 3;

const RUNS = Number(process.env['SMOKE_RACE_RUNS'] ?? '100');
/** Developer shell only: the races WITHOUT "Devral", to watch the detector fail (Step 2). */
const SKIP_TAKEOVER = process.env['SMOKE_SELF_CHECK'] === 'skip-takeover';
if (!Number.isInteger(RUNS) || RUNS < 1) throw new Error(`SMOKE_RACE_RUNS must be a positive integer, got ${String(process.env['SMOKE_RACE_RUNS'])}`);
if (process.env['CI'] !== undefined && (RUNS < 100 || SKIP_TAKEOVER)) {
  throw new Error('CI runs every takeover race 100 times with the takeover (spec §8.3); SMOKE_RACE_RUNS and SMOKE_SELF_CHECK are for a developer shell');
}

const MAIN = 'shop@example.com';
const RACE_B = 'shop-race-b@example.com';
const RACE_C = 'shop-race-c@example.com';
const PROBE = `probe@${SMOKE_PROBE_DOMAIN}`;
/** The privacy notice link the KVKK gate needs, with the declaration, before the AI answers a customer (spec §7.3, E10). */
const PRIVACY_URL = 'https://example.com/aydinlatma';
/** kvkkTransferConfirmedBy is the confirming operator's id (E10). */
const UUID_V7 = /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
const PASSWORD = 'smoke';
const REPLY_TEXT = 'Merhaba, siparişiniz yarın kargoya verilecek.';
/** Mail's rate gate: 10 sends a minute per mailbox (spec §7.2); a send-holding race starts a run every 7 s. */
const RACE_SPACING_MS = 7_000;
/** SEND_RETRY_DELAYS_MS[0] (30 s) plus a margin: a race's last cancelled retry would have run by then. */
const AFTER_RACE_MS = 40_000;
const RACE_TIMEOUT_MS = RUNS * 45_000 + 300_000;

/** Business mailboxes send through the holdable TLS front and read GreenMail over IMAPS, both checked against the run's CA. */
const businessServers = (address: string) => ({
  smtp: { host: 'smtp-gate', port: 3465, secure: true, user: address, password: PASSWORD },
  imap: { host: 'greenmail', port: 3993, secure: true, user: address, password: PASSWORD },
});
/** The customer's answer to `m`, threaded the way a mail client threads it. */
const replyTo = (m: FetchedMail): { subject: string; inReplyTo: string; references: string[] } => ({
  subject: m.subject ?? '', inReplyTo: m.messageId ?? '', references: [...referencesOf(m), m.messageId ?? ''],
});

let stack: SmokeStack | undefined;
let op: GatewayClient;
let customer: Customer;
let llm: SmokeStack['llm'];
let gate: SmokeStack['gate'];
let boxA: Mailbox;
let boxB: Mailbox;
let boxC: Mailbox;
let mainConversationId: string;
/** The newest AI reply of the main thread: the customer answers it next. */
let lastAiMail: FetchedMail;

beforeAll(async () => {
  stack = await startStack();
  op = stack.operator;
  customer = new Customer(stack.greenmail);
  llm = stack.llm;
  gate = stack.gate;
}, 5_400_000);
afterAll(async () => {
  if (stack !== undefined) { await stack.dumpLogs(); await stack.stop(); }
}, 600_000);

const turnsOf = async (conversationId: string): Promise<Turn[]> =>
  (await op.call('v2.conversation.q.history', { conversationId, limit: 200 })).turns;
/** An inbound e-mail turn's externalMessageId is mail's dedup key: the Message-ID without angle brackets (D35). */
const inboundOf = (turns: readonly Turn[], messageId: string): Turn | undefined =>
  turns.find((t) => t.direction === 'INBOUND' && t.externalMessageId === messageId);
const aiReplyTo = (turns: readonly Turn[], triggerId: string): Turn | undefined =>
  turns.find((t) => t.direction === 'OUTBOUND' && t.author === 'AI' && t.replyToTurnId === triggerId);
const waitTurns = <T>(conversationId: string, pick: (turns: Turn[]) => T | null | undefined, label: string, ms = 90_000): Promise<T> =>
  until(async () => pick(await turnsOf(conversationId)) ?? null, ms, label);
/** The customer's one OPEN conversation on a mailbox (S3: one per contact and account). */
const openConversationOf = (mailbox: Mailbox, label: string): Promise<Conversation> =>
  until(async () => (await op.call('v2.conversation.q.list', { channelAccountId: mailbox.id, status: 'OPEN', limit: 100 })).conversations
    .find((c) => c.contact.address.value === CUSTOMER && c.lastInboundTurnId !== null) ?? null, 90_000, label);

/** connect-mailbox (step-up), the first drain and IDLE, the account in the conversation service (its AI still off). */
async function connectBusiness(address: string, displayName: string): Promise<Mailbox> {
  const r = await op.call('v2.mail.cmd.connect-mailbox', {
    role: 'BUSINESS', address, displayName, ...businessServers(address), inboundPolicy: 'ALL_SENDERS', v1ExclusivityConfirmed: true,
  });
  expect(r.verification).toMatchObject({ smtp: { state: 'up' }, imap: { state: 'up' } });
  await until(async () => {
    const h = await op.call('v2.mail.q.mailbox-health', { mailboxId: r.mailbox.id });
    return h.watcher.state === 'idling' && h.watcher.lastDrainAt !== null ? true : null;
  }, 120_000, `${address}: IDLE after the first drain`);
  await until(async () => ((await op.call('v2.conversation.q.accounts', {})).accounts.some((a) => a.id === r.mailbox.id) ? true : null),
    60_000, `${address}: the account in the conversation service`);
  return r.mailbox;
}

/** set-account-ai (step-up). Not gated by the KVKK declaration: the gate holds customer turns instead (spec §7.3 "KVKK kapısı", E10). */
async function enableAi(mailbox: Mailbox): Promise<void> {
  expect(await op.call('v2.conversation.cmd.set-account-ai', { channelAccountId: mailbox.id, enabled: true, confirm: false }))
    .toMatchObject({ id: mailbox.id, kind: 'EMAIL', aiEnabled: true });
}

/** Customer mail reaches GreenMail directly and unstamped: a customer's first mail to a mailbox is
 *  FIRST_CONTACT_UNAUTHENTICATED and a human answers it (spec §7.2 "ilk temas"). Afterwards the customer is known to that mailbox.
 *  Before the KVKK declaration exists the same mail may be held as KVKK_NOT_CONFIRMED instead (E10), so the set-up passes both codes. */
async function answerFirstContact(
  mailbox: Mailbox, subject: string, holdCodes: readonly string[] = ['FIRST_CONTACT_UNAUTHENTICATED'],
): Promise<{ conversationId: string; customerMail: string; operatorMail: FetchedMail }> {
  const m1 = await customer.send({ to: mailbox.address, subject, text: 'Merhaba, bir sorum olacak.' });
  const conversation = await openConversationOf(mailbox, `${mailbox.address}: the first conversation`);
  const first = await waitTurns(conversation.id, (ts) => inboundOf(ts, m1), `${mailbox.address}: the first inbound turn`);
  expect(first.noReply?.reason).toBe('AUTOMATION_SUPPRESSED');
  expect(holdCodes).toContain(first.noReply?.code);
  const sent = await op.call('v2.conversation.cmd.operator-send', { conversationId: conversation.id, text: 'Merhaba, size nasıl yardımcı olabilirim?' });
  expect(sent).toMatchObject({ pausedNow: true, turn: { author: 'OPERATOR' } });
  const operatorMail = await customer.waitFor((m) => inReplyToOf(m) === m1, 90_000, `${mailbox.address}: the operator's reply`);
  expect(operatorMail.subject).toBe(`Re: ${subject}`);
  expect(referencesOf(operatorMail)).toEqual([m1]);
  await waitTurns(conversation.id, (ts) => ts.find((t) => t.id === sent.turn.id && t.status === 'SENT'), `${mailbox.address}: the operator turn SENT`);
  return { conversationId: conversation.id, customerMail: m1, operatorMail };
}

/** One run of a takeover race (spec §8.3): a known customer writes, the AI reply is caught in the race's window, the
 *  operator presses "Devral", the window is let go, and no AI mail may leave. The conversation is then closed, so the next
 *  run opens a fresh one. */
async function raceRun(n: RaceNo, i: number, mailbox: Mailbox): Promise<void> {
  const tag = `race ${n} run ${i}`;
  if (n === 2) await gate.setMode('hold');
  if (n === 3) await gate.setMode('fail-mail-from');
  const m = await customer.send({ to: mailbox.address, subject: `Yarış ${n}-${i}`, text: `Merhaba, ${n}. yarışın ${i}. denemesi: kargom ne zaman gelir?` });
  const conversation = await openConversationOf(mailbox, `${tag}: the conversation`);
  const trigger = await waitTurns(conversation.id, (ts) => inboundOf(ts, m), `${tag}: the inbound turn`);
  expect([tag, trigger.noReply]).toEqual([tag, null]);   // a known customer, AI on, not paused: the AI may answer
  if (n === 1) await until(async () => ((await llm.state()).held >= 1 ? true : null), 60_000, `${tag}: the model call held`);
  if (n === 2) {
    await waitTurns(conversation.id, (ts) => aiReplyTo(ts, trigger.id)?.hops.sendRequestedAt ?? null, `${tag}: the AI turn handed to mail`);
    await until(async () => ((await gate.state()).heldConnections >= 1 ? true : null), 30_000, `${tag}: an SMTP session held before the fence`);
  }
  if (n === 3) {
    await waitTurns(conversation.id, (ts) => {
      const t = aiReplyTo(ts, trigger.id);
      return t !== undefined && t.status === 'PENDING' && t.attemptNo === 2 && t.retryAt !== null ? t : null;
    }, `${tag}: the AI turn waiting for its retry after a 451`);
  }
  if (!SKIP_TAKEOVER) {
    const paused = await op.call('v2.conversation.cmd.pause-ai', { conversationId: conversation.id });
    expect([tag, paused.pastPointOfNoReturn]).toEqual([tag, []]);
  }
  if (n === 1) await llm.release();
  if (n === 2) await gate.release();
  const turns = await waitTurns(conversation.id, (ts) => {
    const t = inboundOf(ts, m);
    const reply = aiReplyTo(ts, trigger.id);
    if (n === 1) return (t !== undefined && t.noReply !== null) || reply !== undefined ? ts : null;
    return reply !== undefined && reply.status !== 'PENDING' ? ts : null;
  }, `${tag}: settled`);
  if (n === 1) {
    expect([tag, aiReplyTo(turns, trigger.id)]).toEqual([tag, undefined]);
    expect([tag, inboundOf(turns, m)?.noReply?.reason]).toEqual([tag, 'PAUSED']);
  } else {
    expect([tag, aiReplyTo(turns, trigger.id)?.status]).toEqual([tag, 'FAILED']);
  }
  await op.call('v2.conversation.cmd.close', { conversationId: conversation.id });
}

/** RUNS runs, then the wire itself: nothing passed the SMTP front and nothing reached the customer. */
async function race(n: RaceNo, mailbox: Mailbox): Promise<void> {
  const inboxBefore = (await customer.inbox()).length;
  const transmittedBefore = (await gate.state()).transmitted;
  let lastStart = 0;
  try {
    for (let i = 1; i <= RUNS; i++) {
      if (n !== 1) await sleep(Math.max(0, lastStart + RACE_SPACING_MS - Date.now()));
      lastStart = Date.now();
      await raceRun(n, i, mailbox);
    }
  } finally {
    await gate.setMode('pass');
  }
  await sleep(AFTER_RACE_MS);
  expect((await gate.state()).transmitted - transmittedBefore).toBe(0);
  expect((await customer.inbox()).length - inboxBefore).toBe(0);
}

describe('the e-mail loop over the compose stack (spec §13.1 layer 5)', () => {
  it('connects three business mailboxes, switches their AI on before the KVKK declaration, holds a known customer for a human until it is recorded, uploads a knowledge document, and the race mailboxes learn the customer', async () => {
    await llm.setMode('reply', REPLY_TEXT);
    expect(await op.call('v2.conversation.q.settings', {})).toMatchObject({ aiMode: 'ON', sendsHalted: false, kvkkTransferConfirmedAt: null, kvkkTransferConfirmedBy: null });
    const profile = await op.call('v2.agent.q.profile', {});
    expect(profile.llmConfigured).toBe(true);
    expect(profile.profiles.some((p) => p.channelAccountId === null && p.status === 'ACTIVE')).toBe(true);
    // Spec §14 M2: "en az bir bilgi belgesi konsoldan yüklenmiş" — the console's route, step-up included.
    const doc = await op.call('v2.agent.cmd.upsert-knowledge-doc', {
      docId: null, title: 'Kargo bilgisi', content: 'Siparişler bir iş günü içinde kargoya verilir.', language: 'tr', status: 'ACTIVE',
    });
    expect(doc).toMatchObject({ created: true, doc: { title: 'Kargo bilgisi', status: 'ACTIVE', protected: false } });
    expect((await op.call('v2.agent.q.knowledge', {})).docs.map((d) => d.id)).toContain(doc.doc.id);
    // Spec §7.3 "KVKK kapısı" (E10): switching a BUSINESS account's AI on does not wait for the declaration; the gate
    // holds customer turns at ingest, in the reply policy and at the send fence instead.
    boxA = await connectBusiness(MAIN, 'Örnek Mağaza');
    await enableAi(boxA);
    boxB = await connectBusiness(RACE_B, 'Örnek Mağaza B');
    await enableAi(boxB);
    boxC = await connectBusiness(RACE_C, 'Örnek Mağaza C');
    await enableAi(boxC);
    expect((await op.call('v2.mail.q.mailboxes', { role: 'BUSINESS' })).mailboxes.map((b) => b.address).sort()).toEqual([MAIN, RACE_B, RACE_C].sort());
    for (const b of [boxB, boxC]) {
      const first = await answerFirstContact(b, 'Merhaba', ['FIRST_CONTACT_UNAUTHENTICATED', 'KVKK_NOT_CONFIRMED']);
      await op.call('v2.conversation.cmd.close', { conversationId: first.conversationId });
    }
    // Before the declaration a KNOWN customer's mail is held for a human: AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}, on the
    // "insan bekliyor" list, and no model is asked. The conversation is closed again, so race 1 starts from a fresh one.
    const modelCalls = (await llm.state()).received;
    const heldMail = await customer.send({ to: RACE_B, subject: 'KVKK beyanından önce', text: 'Merhaba, kargom nerede?' });
    const heldConversation = await openConversationOf(boxB, 'the conversation before the KVKK declaration');
    const held = await waitTurns(heldConversation.id, (ts) => inboundOf(ts, heldMail), 'the customer turn before the KVKK declaration');
    expect(held.noReply).toMatchObject({ reason: 'AUTOMATION_SUPPRESSED', code: 'KVKK_NOT_CONFIRMED' });
    const waiting = await until(async () => (await op.call('v2.conversation.q.list', { attention: true, channelAccountId: boxB.id, limit: 100 })).conversations
      .find((c) => c.id === heldConversation.id) ?? null, 30_000, 'the held conversation on the "insan bekliyor" list');
    expect(waiting.attention).toMatchObject({ kind: 'SUPPRESSED_INBOUND', code: 'KVKK_NOT_CONFIRMED' });
    expect((await llm.state()).received).toBe(modelCalls);
    expect(aiReplyTo(await turnsOf(heldConversation.id), held.id)).toBeUndefined();
    await op.call('v2.conversation.cmd.close', { conversationId: heldConversation.id });
    // The privacy link and the operator's dated declaration go through set-notice-settings: who (the operator's id) and
    // when (ISO time); a repeated true keeps the first date and operator. From here on the AI answers customers.
    const notices = await op.call('v2.conversation.q.settings', {});
    const declared = await op.call('v2.conversation.cmd.set-notice-settings', { aiNoticeText: notices.aiNoticeText, privacyNoticeUrl: PRIVACY_URL, kvkkTransferConfirmed: true });
    expect(declared.privacyNoticeUrl).toBe(PRIVACY_URL);
    expect(declared.kvkkTransferConfirmedAt).not.toBeNull();
    expect(declared.kvkkTransferConfirmedBy).toMatch(UUID_V7);
    expect(await op.call('v2.conversation.cmd.set-notice-settings', { aiNoticeText: notices.aiNoticeText, privacyNoticeUrl: PRIVACY_URL, kvkkTransferConfirmed: true }))
      .toMatchObject({ kvkkTransferConfirmedAt: declared.kvkkTransferConfirmedAt, kvkkTransferConfirmedBy: declared.kvkkTransferConfirmedBy });
  }, 900_000);

  it('the AI answers in the same thread: In-Reply-To, References grown by one, Re: subject, Auto-Submitted and the AI notice; the mail came in over IDLE', async () => {
    const subject = 'Kargo bilgisi';
    const first = await answerFirstContact(boxA, subject);
    mainConversationId = first.conversationId;
    // The operator's reply paused the conversation (OPERATOR_REPLY); "Bırak" re-triggers nothing, the newest mail is answered.
    expect(await op.call('v2.conversation.cmd.resume-ai', { conversationId: mainConversationId })).toMatchObject({ retriggered: false, conversation: { ai: { paused: false } } });
    const r = replyTo(first.operatorMail);
    const m2 = await customer.send({ to: MAIN, ...r, text: 'Teşekkürler. Teslimat saat kaçta olur?' });
    const aiMail = await customer.waitFor((m) => inReplyToOf(m) === m2, 120_000, 'the AI reply in the thread');
    expect(aiMail.subject).toBe(`Re: ${subject}`);
    expect(referencesOf(aiMail)).toEqual([...r.references, m2]);
    expect(headerOf(aiMail, 'auto-submitted')).toBe('auto-replied');
    const settings = await op.call('v2.conversation.q.settings', {});
    expect(aiMail.text).toContain(REPLY_TEXT);
    expect(aiMail.text).toContain(settings.aiNoticeText);
    const turns = await turnsOf(mainConversationId);
    const trigger = inboundOf(turns, m2);
    expect(trigger).toMatchObject({ author: 'CUSTOMER', noReply: null, answered: true });
    expect(aiReplyTo(turns, trigger?.id ?? '')).toMatchObject({ status: 'SENT' });
    const ledger = await op.call('v2.mail.q.ledger', { direction: 'inbound', mailboxId: boxA.id, limit: 100 });
    expect(ledger.items.find((x) => x.direction === 'inbound' && x.messageId === m2)).toMatchObject({ source: 'imap-idle', automationCode: null, firstContact: false });
    lastAiMail = aiMail;
  }, 600_000);

  it(`takeover race 1 — "Devral" while the model decides: zero AI mails in ${RUNS} runs`, async () => {
    await llm.setMode('hold');
    try {
      await race(1, boxB);
    } finally {
      await llm.setMode('reply', REPLY_TEXT);
      await llm.release();
    }
  }, RACE_TIMEOUT_MS);

  it('global stop from the console: halted when the reply arrives, a send held before its fence is denied, mail is still received, resume needs a fresh step-up and answers only the newest turn', async () => {
    const transmitted = (await gate.state()).transmitted;
    const inbox = (await customer.inbox()).length;
    const r = replyTo(lastAiMail);
    await gate.setMode('hold');
    const m3 = await customer.send({ to: MAIN, ...r, text: 'Bir sorum daha var: fatura e-postayla mı gelir?' });
    const t3 = await waitTurns(mainConversationId, (ts) => inboundOf(ts, m3), 'the third customer mail');
    const ai3 = await waitTurns(mainConversationId, (ts) => { const t = aiReplyTo(ts, t3.id); return t?.hops.sendRequestedAt ? t : null; }, 'the AI turn handed to mail');
    await until(async () => ((await gate.state()).heldConnections >= 1 ? true : null), 30_000, 'an SMTP session held before the fence');
    expect(await op.call('v2.conversation.cmd.global-stop', { reason: 'compose smoke' })).toMatchObject({ sendsHalted: true, changed: true });
    expect(await op.call('v2.conversation.q.settings', {})).toMatchObject({ sendsHalted: true });   // already, with no wait (spec §8.5)
    // Spec §7.6 / §8.5: "monitör prob çalıştırmayı bırakır" — the e-mail probe is paused by the stop, not failing.
    await until(async () => ((await op.call('v2.monitor.q.snapshot', {})).probes
      .some((p) => p.kind === 'EMAIL' && p.pausedReason === 'SENDS_HALTED') ? true : null), 15_000, 'the e-mail probe paused by the global stop');
    await gate.release();
    const settled = await waitTurns(mainConversationId, (ts) => ts.find((t) => t.id === ai3.id && t.status !== 'PENDING'), 'the held AI turn settled');
    expect(settled.status).toBe('FAILED');
    const m4 = await customer.send({ to: MAIN, ...r, text: 'Bu arada teslimat adresim değişti, yenisini yazayım mı?' });
    const t4 = await waitTurns(mainConversationId, (ts) => { const t = inboundOf(ts, m4); return t?.noReply ? t : null; }, 'the mail received while halted');
    expect(t4.noReply?.reason).toBe('SENDS_HALTED');
    await sleep(5_000);
    expect((await gate.state()).transmitted).toBe(transmitted);
    expect((await customer.inbox()).length).toBe(inbox);
    await op.waitStepUpStale();
    await expect(op.call('v2.conversation.cmd.global-resume', {}, { stepUp: 'never' })).rejects.toMatchObject({ status: 403, code: 'STEP_UP_REQUIRED' });
    expect(await op.call('v2.conversation.q.settings', {})).toMatchObject({ sendsHalted: true });
    expect(await op.call('v2.conversation.cmd.global-resume', {})).toMatchObject({ sendsHalted: false, changed: true });
    const reply4 = await customer.waitFor((m) => inReplyToOf(m) === m4, 120_000, 'the AI reply to the newest turn after the resume');
    expect(headerOf(reply4, 'auto-submitted')).toBe('auto-replied');
    await sleep(10_000);
    expect((await customer.inbox()).filter((m) => inReplyToOf(m) === m3)).toEqual([]);
    lastAiMail = reply4;
  }, 1_200_000);

  it('jeeta stop-all halts sends as the breakglass user; mail is still received; the console resumes', async () => {
    const s = stack as SmokeStack;
    const shims = join(s.stateDir, 'no-local-stops');   // without NATS the CLI would stop the machine's own senders
    mkdirSync(shims, { recursive: true });
    for (const p of ['docker', 'systemctl']) writeFileSync(join(shims, p), '#!/bin/sh\necho "refused in the compose smoke: $0 $*" >&2\nexit 1\n', { mode: 0o755 });
    const cli = await run(process.execPath,
      [join(V2, 'deploy', 'jeeta', 'dist', 'cli.js'), 'stop-all', '--reason', 'compose smoke', '--nats-url', s.natsUrl, '--seed-file', s.breakglassSeedFile],
      { env: { ...process.env, PATH: `${shims}:${process.env['PATH'] ?? ''}` } });
    expect([cli.code, cli.out]).toEqual([0, expect.stringContaining('sends halted: v2.conversation.cmd.global-stop accepted')]);
    expect(await op.call('v2.conversation.q.settings', {})).toMatchObject({ sendsHalted: true, sendsHaltedBy: { kind: 'system', id: 'breakglass' } });
    const r = replyTo(lastAiMail);
    const m5 = await customer.send({ to: MAIN, ...r, text: 'Son olarak: hafta sonu teslimat yapılıyor mu?' });
    const t5 = await waitTurns(mainConversationId, (ts) => { const t = inboundOf(ts, m5); return t?.noReply ? t : null; }, 'the mail received after stop-all');
    expect(t5.noReply?.reason).toBe('SENDS_HALTED');
    expect(await op.call('v2.conversation.cmd.global-resume', {})).toMatchObject({ sendsHalted: false });
    const reply5 = await customer.waitFor((m) => inReplyToOf(m) === m5, 120_000, 'the AI reply after the resume');
    expect(referencesOf(reply5)).toEqual([...r.references, m5]);
    lastAiMail = reply5;
  }, 600_000);

  it(`takeover race 2 — "Devral" while the AI mail waits in the channel queue before the fence: zero AI mails in ${RUNS} runs`, () => race(2, boxB), RACE_TIMEOUT_MS);

  it(`takeover race 3 — "Devral" while the AI mail waits for its retry after a 451: zero AI mails in ${RUNS} runs`, () => race(3, boxC), RACE_TIMEOUT_MS);

  it('the e-mail probe through the stamping front passes at once, with the stamp on the wire, and keeps passing while the KVKK declaration is withdrawn and customer mail waits for a human', async () => {
    const s = stack as SmokeStack;
    // Last on purpose: a passing probe is answered through smtp-gate, so it must not run while a race counts that front.
    // A full-depth run asks the seeded question (§4.6); the scripted model answers it with the expected token.
    await llm.setMode('reply', `${REPLY_TEXT} ${PROBE_FULL_EXPECTED_TOKEN}`);
    const businessView = async (): Promise<Mailbox | undefined> =>
      (await op.call('v2.mail.q.mailboxes', { role: 'BUSINESS' })).mailboxes.find((b) => b.id === boxA.id);
    expect((await businessView())?.authResultsPresent).not.toBe(true);   // connected with an empty INBOX: not determined
    const probeBox = await op.call('v2.mail.cmd.connect-mailbox', { role: 'PROBE', address: PROBE, displayName: 'Prob', probesMailboxId: boxA.id });
    expect(probeBox.mailbox).toMatchObject({ role: 'PROBE', probeCounterpartAddress: MAIN });
    const set = await op.call('v2.monitor.cmd.set-probe-mailbox', {
      address: PROBE,
      // Submission through probe-front (E9): another host than the business side's smtp-gate, as E3's independence rule needs.
      smtp: { host: 'probe-front', port: 3465, secure: true, user: PROBE, password: PASSWORD },
      imap: { host: 'greenmail', port: 3993, secure: true, user: PROBE, password: PASSWORD },
    });
    expect(set).toMatchObject({ configured: true, lastErrorCode: null });
    expect(set.verifiedAt).not.toBeNull();
    await until(async () => ((await op.call('v2.monitor.q.alert-channels', {})).probeMailbox.markerKeyDeliveredAt !== null ? true : null),
      180_000, 'the probe marker key delivered to mail');
    const runs = async (): Promise<ProbeRun[]> => (await op.call('v2.monitor.q.probe-runs', { kind: 'EMAIL', limit: 50 })).runs;
    /** An operator transport run, unless one e-mail run is already in flight (the scheduler's first runs, a retry). */
    const nudge = async (): Promise<void> => {
      try {
        await op.call('v2.monitor.cmd.run-probe', { kind: 'EMAIL', depth: 'transport', count: 1 });
      } catch (e) {
        if (!(e instanceof GatewayError)) throw e;
        if (!['MONITOR_PROBE_BUSY', 'MONITOR_PROBE_PAUSED', 'MONITOR_PROBE_NOT_CONFIGURED', 'MONITOR_PROBE_RATE_LIMITED'].includes(e.code)) throw e;
      }
    };
    let nudgedAt = 0;
    /** The first PASSED run that is not in `seen` (and matches `pick`), nudging an operator run while none is in flight. */
    const passedRun = (seen: ReadonlySet<string>, pick: (r: ProbeRun) => boolean, label: string): Promise<ProbeRun> => until(async () => {
      const rs = await runs();
      const pass = rs.find((x) => !seen.has(x.id) && x.state === 'PASSED' && pick(x));
      if (pass !== undefined) return pass;
      if (!rs.some((x) => x.state === 'RUNNING') && Date.now() - nudgedAt > 60_000) { nudgedAt = Date.now(); await nudge(); }
      return null;
    }, 1_500_000, label, 5_000);
    const passed = await passedRun(new Set(), (x) => x.depth === 'transport', 'a PASSED e-mail transport probe');
    expect(passed).toMatchObject({ kind: 'EMAIL', depth: 'transport', state: 'PASSED', failureClass: null });
    const finishedRuns = async (): Promise<ProbeRun[]> =>
      (await runs()).filter((x) => x.state === 'PASSED' || x.state === 'FAILED').sort((a, b) => a.startedAt.localeCompare(b.startedAt));
    // Spec §7.2: mail judges the probe mail by its OWN Authentication-Results (the front's stamp), never by the mailbox's
    // earlier authResultsPresent — so the very first finished probe passes, no run ends MARKER_LOST, and the flag is set.
    const finished = await finishedRuns();
    expect(finished[0]).toMatchObject({ kind: 'EMAIL', state: 'PASSED', failureClass: null });
    expect(finished.filter((x) => x.state === 'FAILED')).toEqual([]);
    expect((await businessView())?.authResultsPresent).toBe(true);

    // Spec §7.3 "KVKK kapısı" (E10): probe conversations are exempt. Withdrawn (false clears who and when), the declaration
    // no longer covers customers: a known customer's new mail waits for a human while an e-mail probe still passes.
    const notices = await op.call('v2.conversation.q.settings', {});
    expect(await op.call('v2.conversation.cmd.set-notice-settings', { aiNoticeText: notices.aiNoticeText, privacyNoticeUrl: PRIVACY_URL, kvkkTransferConfirmed: false }))
      .toMatchObject({ privacyNoticeUrl: PRIVACY_URL, kvkkTransferConfirmedAt: null, kvkkTransferConfirmedBy: null });
    await op.call('v2.conversation.cmd.close', { conversationId: mainConversationId });   // S3: the next mail opens a fresh conversation
    const seenRuns = new Set((await runs()).map((x) => x.id));
    const modelCalls = (await llm.state()).received;
    const kvkkSubject = 'İade süresi';
    const m6 = await customer.send({ to: MAIN, subject: kvkkSubject, text: 'Merhaba, iade için kaç günüm var?' });
    const kvkkConversation = await openConversationOf(boxA, 'the conversation while the KVKK declaration is withdrawn');
    const held = await waitTurns(kvkkConversation.id, (ts) => inboundOf(ts, m6), 'the customer turn while the KVKK declaration is withdrawn');
    expect(held.noReply).toMatchObject({ reason: 'AUTOMATION_SUPPRESSED', code: 'KVKK_NOT_CONFIRMED' });
    const waiting = await until(async () => (await op.call('v2.conversation.q.list', { attention: true, channelAccountId: boxA.id, limit: 100 })).conversations
      .find((c) => c.id === kvkkConversation.id) ?? null, 30_000, 'the held conversation on the "insan bekliyor" list');
    expect(waiting.attention).toMatchObject({ kind: 'SUPPRESSED_INBOUND', code: 'KVKK_NOT_CONFIRMED' });
    const exempt = await passedRun(seenRuns, () => true, 'a PASSED e-mail probe while the KVKK declaration is withdrawn');
    expect(exempt).toMatchObject({ kind: 'EMAIL', state: 'PASSED', failureClass: null });
    // The probe's own turns reached the model; the held customer turn never did, and nothing answered it.
    expect((await llm.state()).received).toBeGreaterThan(modelCalls);
    expect(aiReplyTo(await turnsOf(kvkkConversation.id), held.id)).toBeUndefined();
    expect((await customer.inbox()).filter((m) => inReplyToOf(m) === m6)).toEqual([]);
    // Recorded again (a new date), the next customer mail in that conversation is answered by the AI.
    const again = await op.call('v2.conversation.cmd.set-notice-settings', { aiNoticeText: notices.aiNoticeText, privacyNoticeUrl: PRIVACY_URL, kvkkTransferConfirmed: true });
    expect(again.kvkkTransferConfirmedAt).not.toBeNull();
    expect(again.kvkkTransferConfirmedBy).toMatch(UUID_V7);
    const m7 = await customer.send({ to: MAIN, subject: kvkkSubject, text: 'Bir de: iade kargosu ücretli mi?' });
    const answered = await customer.waitFor((m) => inReplyToOf(m) === m7, 120_000, 'the AI reply after the KVKK declaration is recorded again');
    expect(headerOf(answered, 'auto-submitted')).toBe('auto-replied');
    expect(answered.text).toContain(REPLY_TEXT);
    const turns = await turnsOf(kvkkConversation.id);
    expect(inboundOf(turns, m7)).toMatchObject({ author: 'CUSTOMER', noReply: null, answered: true });

    // Every probe of this test passed, and mail never refused one for its verdict.
    expect((await finishedRuns()).filter((x) => x.state === 'FAILED')).toEqual([]);
    const probeItems = (await op.call('v2.mail.q.ledger', { direction: 'inbound', mailboxId: boxA.id, limit: 100 })).items
      .flatMap((x) => (x.direction === 'inbound' && x.fromAddress === PROBE ? [x] : []));
    expect(probeItems.length).toBeGreaterThanOrEqual(2);
    expect(probeItems.map((x) => x.reasonDetail)).not.toContain('AUTH_NOT_PASS');
    expect(probeItems.some((x) => x.state === 'FORWARDED' && x.authVerdict === 'pass')).toBe(true);
    // The wire: every probe mail in the business INBOX carries the front's stamp as its Authentication-Results; the
    // business side's smtp-gate never stamps.
    const probeMails = (await readMailbox(s.greenmail, { user: MAIN, password: PASSWORD })).filter((m) => headerOf(m, 'x-jeeta-probe') !== null);
    expect(probeMails.length).toBeGreaterThanOrEqual(2);
    for (const m of probeMails) expect(headerOf(m, 'authentication-results')).toBe(`greenmail; dkim=pass; dmarc=pass header.from=${SMOKE_PROBE_DOMAIN}`);
    expect((await s.probeFront.state()).stamped).toBe(probeMails.length);
    expect((await s.gate.state()).stamped).toBe(0);
  }, 3_600_000);
});
```

- [ ] **Step 2: Watch the race detector fail without the takeover**

A smoke over code that already exists can pass at once, which proves nothing about the test. So it is first run with "Devral" switched off (developer shell only), and must fail at the first run of race 2 because the AI mail goes out:

```bash
pnpm build && pnpm --filter @jeeta/email-e2e typecheck
SMOKE_RACE_RUNS=2 SMOKE_SELF_CHECK=skip-takeover pnpm --filter @jeeta/email-e2e exec jest --config jest.smoke.config.cjs --runInBand test/email-loop.smoke.spec.ts -t "connects three|race 2"
docker ps -a --filter label=jeeta-v2-test=1 -q
```

Expected: the type-check prints nothing; the set-up test passes; `takeover race 2 …` FAILS on `["race 2 run 1", "SENT"]` against `["race 2 run 1", "FAILED"]` (the AI turn was sent); the stack is taken down (`afterAll`), so the last command prints nothing. Under `CI=1` the same command fails at once with `CI runs every takeover race 100 times with the takeover (spec §8.3); …`.

- [ ] **Step 3: Write E7 and the CI lane**

`docs/v2/contracts.md` §6.2(c): insert, as its own paragraph directly above the line that begins ``Error codes of the `MAIL` group``:

```markdown
**Several BUSINESS mailboxes (plan 09, E7).** Several BUSINESS mailboxes may be `ACTIVE` at once; `connect-mailbox`
answers `MAIL_MAILBOX_EXISTS` only for an address that is already `ACTIVE`. Each mailbox has its own rate gate (10 a
minute, 120 an hour). The monitor's e-mail probe targets the first `ACTIVE` BUSINESS mailbox by `createdAt`.
```

`.github/workflows/v2-ci.yml`, job `compose-smoke` (plan 01c), before:

```yaml
  compose-smoke:
    name: compose smoke
    runs-on: ubuntu-24.04
    timeout-minutes: 30
    steps:
      - uses: actions/checkout@v5
      - uses: ./.github/actions/v2-setup
      - name: Docker Compose is required
        run: docker compose version
      - run: pnpm build
      - run: pnpm test:smoke
```

after:

```yaml
  compose-smoke:
    name: compose smoke
    runs-on: ubuntu-24.04
    timeout-minutes: 120   # plan 09: the whole stack from its images, three takeover races of 100 runs each (spec §8.3)
    steps:
      - uses: actions/checkout@v5
      - uses: ./.github/actions/v2-setup
      - name: Docker Compose is required
        run: docker compose version
      - run: pnpm build
      - name: the e-mail smoke type-checks before it runs (E5)
        run: pnpm --filter @jeeta/email-e2e typecheck
      - run: pnpm test:smoke
      - name: the compose logs of a failed e-mail smoke
        if: failure()
        run: tail -n 400 tools/email-e2e/test-results/logs/*.log || true
```

- [ ] **Step 4: Run the whole smoke and see it pass**

```bash
pnpm build && pnpm --filter @jeeta/email-e2e typecheck
pnpm --filter @jeeta/email-e2e test
pnpm --filter @jeeta/email-e2e test:smoke
pnpm arch && pnpm arch:test
docker ps -a --filter label=jeeta-v2-test=1 -q
docker network ls --filter name=jeeta-v2-smoke -q
```

Expected:
- the type-check prints nothing; the unit lane passes 17 tests (Tasks 16–18);
- the smoke passes 2 suites and 9 tests: `stack.smoke.spec.ts` (1) and `email-loop.smoke.spec.ts` (8) — `connects three business mailboxes, switches their AI on before the KVKK declaration, holds a known customer for a human until it is recorded, …`, `the AI answers in the same thread …`, `takeover race 1 — … zero AI mails in 100 runs`, `global stop from the console: …`, `jeeta stop-all halts sends as the breakglass user; …`, `takeover race 2 — … zero AI mails in 100 runs`, `takeover race 3 — … zero AI mails in 100 runs`, `the e-mail probe through the stamping front passes at once, with the stamp on the wire, and keeps passing while the KVKK declaration is withdrawn and customer mail waits for a human`. About 60 minutes on a warm Docker cache (races 1–3 about 8, 12 and 12 minutes; the probe test about 10: a passing run a few minutes after its marker key reaches mail, a second passing run while the declaration is withdrawn, then the AI reply after it is recorded again; up to 20 when a scheduled three-turn `full` run comes first);
- `pnpm arch` and `pnpm arch:test` pass (the workflow rule accepts the job: it starts with the checkout and the set-up action, has no `continue-on-error`, and its `if: failure()` step is allowed);
- the last two commands print nothing.

A failure names its run and its window (for example `race 3 run 41: the AI turn waiting for its retry after a 451`); the compose logs are in `tools/email-e2e/test-results/logs/<project>.log`. A race failure is a defect of plans 06–07 (fence, cancellation, retry) and is fixed there, never by lowering `SMOKE_RACE_RUNS`.

- [ ] **Step 5: Commit**

```bash
git add tools/email-e2e/test/email-loop.smoke.spec.ts ../.github/workflows/v2-ci.yml ../docs/v2/contracts.md
git commit -m "test(v2-e2e): prove the e-mail thread, the probe, the three takeover races and the global stop over the compose stack"
```

---

### Task 20: Verification — every gate from a clean checkout, then the owner's checks

**Files:** none (verification only).

**Interfaces:**
- Consumes: everything above.
- Produces: the evidence for the pull request.

- [ ] **Step 1: Start from a clean checkout of the branch**

Everything is committed; the gates then run in a fresh worktree of `HEAD`, so nothing ignored or generated in the working copy (`dist/`, the Prisma clients, `node_modules`, a smoke's `test-results/`) can make them pass.

```bash
git status --short | head -1
git worktree add --detach /tmp/jeeta-v2-09-verify HEAD
cd /tmp/jeeta-v2-09-verify/v2
pnpm install --frozen-lockfile
grep -c minimumReleaseAgeExclude pnpm-workspace.yaml
```

Expected: `git status` prints nothing (commit first if it does); `git worktree add` prints `HEAD is now at <sha> …`; the install ends with `Done in`; the `grep` prints `0`. Steps 2–4 run in `/tmp/jeeta-v2-09-verify/v2`.

- [ ] **Step 2: Run every gate but the smoke**

```bash
pnpm generate
pnpm contracts:check
pnpm typecheck
pnpm build
pnpm lint
pnpm arch
pnpm arch:test
pnpm --filter @jeeta/monitor test
pnpm --filter @jeeta/monitor test:contract
pnpm --filter @jeeta/agent test
pnpm --filter @jeeta/console test
pnpm --filter @jeeta/console build
pnpm --filter @jeeta/email-e2e typecheck
pnpm --filter @jeeta/email-e2e test
```

Expected:
- every command exits 0, and no suite reports a skipped, pending or todo test (plan 01c's reporter would fail it);
- the monitor's unit lane includes this plan's 45 new tests (Task 1: 5, Task 2: 5, Task 3: 6, Task 4: 9, Task 5: 15, Task 6: 5) and its contract lane this plan's 7 (Task 2: 3, Task 7: 4);
- the agent's unit lane includes Task 8's 3;
- the console suite includes this plan's 63 new tests (Task 9: 10 plus the extended fixtures test, Task 10: 9, Task 11: 13, Task 12: 4, Task 13: 6, Task 14: 11, Task 15: 10) and plan 04's suites unchanged; the console build exits 0;
- `@jeeta/email-e2e` passes 17 unit tests;
- `pnpm arch:test` includes `single-import-sites.arch.spec.ts` with `tools/email-e2e/src` in the `child_process` row (plan 01c writes it; Task 18 checks it).

- [ ] **Step 3: Run the compose smoke the way CI runs it**

```bash
docker compose version
pnpm test:smoke
docker ps -a --filter label=jeeta-v2-test=1 -q
docker volume ls -q --filter name=jeeta-v2-smoke
```

Expected: Compose reports v2.24 or later; `pnpm test:smoke` runs plan 01b's template smoke and this plan's two suites (9 tests) and exits 0 — the CI lane's 120 minutes hold it with a cold Docker cache; nothing is left over (the last two commands print nothing).

- [ ] **Step 4: Check the history and the leftovers**

```bash
git log --format=%B main..HEAD | grep -ciE 'co-authored-by|noreply@anthropic\.com|generated with' || true
git log --format='%an <%ae>' main..HEAD | sort -u
git diff --stat main..HEAD -- ../backend ../frontend ../desktop ../docker-compose.yml ../.github/workflows/ci.yml ../.github/workflows/deploy.yml | tail -1
git grep -nE '@(gmail|googlemail|hotmail|outlook|yahoo|yandex|icloud)\.' -- tools/email-e2e services/monitor services/agent console/src | head -1
```

Expected:
- the first command prints `0`;
- the authors are the owner only;
- the v1 diff is empty;
- the last command prints nothing (no real mailbox provider in the new code and tests; plan 01c's fixture scanner in `pnpm arch:test` also refuses any phone number outside the reserved `90500000000x` range).

Then remove the verification worktree (the commands work from any directory):

```bash
MAIN_GIT=$(git -C /tmp/jeeta-v2-09-verify rev-parse --path-format=absolute --git-common-dir)
git --git-dir="$MAIN_GIT" worktree remove --force /tmp/jeeta-v2-09-verify
git --git-dir="$MAIN_GIT" worktree list | grep -c jeeta-v2-09-verify
```

Expected: the last command prints `0`.

- [ ] **Step 5: The owner's checks on real mailboxes (spec §15.2 "E-posta gözetimi", "Uyum")**

CI cannot reach a real provider. The owner runs these on the deployed stack (plan 10) with the business mailbox and a probe mailbox at a **different provider** (spec §12.2), and records codes and times only in the pull request — no address, no mail text, no screenshot (check 2 also records two dates and the public URL of the privacy notice). Check 2 comes before any real customer message: checks 1 and 2 may run in either order, every later one only after check 2.

1. **The probe passes for real.** Kurulum → "Prob adresi" and the probe mailbox ("Kaydet ve giriş yap"); the panel shows the marker key delivered. "Prob çalıştır" `transport` → `PASSED` within a few minutes, every hop with a duration; then `full` → `PASSED`, 3 turns, `References` growing. The dead-man EMAIL check at healthchecks.io turns green after the first pass. Mail judges each probe mail by its own `Authentication-Results` (spec §7.2), so the first run should already pass; if the provider stamps `dkim=pass` or `dmarc=pass` but a run still ends `MARKER_LOST` (`AUTH_NOT_PASS`), record the provider and the run id: plan 06's reading of the topmost `Authentication-Results` line needs a provider-specific row.
2. **KVKK go-live gate (spec §7.3 "KVKK kapısı", §10.4 (b), §14 M2 "Gerçek müşteri trafiğinden önce", §15.3, R14) — before the first real customer message, e-mail included.** Until it passes, the AI answers no customer: the conversation service stores every customer turn `AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}` for a human on the "insan bekliyor" list (and the reply policy and the send fence refuse an AI reply with `KVKK_NOT_CONFIRMED`) until the declaration and the privacy link exist; probe conversations are exempt, and the account AI may already be on. The owner (a) signs Kurul's standard contract with the model provider, (b) notifies the Board within 5 business days of signing, (c) publishes the privacy notice — it says that conversation content goes to a model provider abroad and that backups are kept at most 12 months (§10.4) — and saves its link in Kurulum → "AI bildirimi ve aydınlatma bağlantısı", then (d) enters the declaration in Kurulum → "KVKK beyanı" (the three items, the box, "Beyanı kaydet"); the card shows who (the operator's id) and when, and the next customer mail is answered by the AI instead of waiting in "insan bekliyor". The owner records in the pull request only the date of (a), the date of (b), the URL of (c) and the time the card shows for (d) — never the contract, the notification or any customer data.
3. **A real thread.** From a third mailbox the owner writes to the business address, answers the first contact from Konuşmalar, writes again; the AI reply sits in the same thread in the owner's mail client, with `Re:` once and the AI notice at the end.
4. **24 hours of NOOP and EHLO** (spec §15.2): after a day, `mailbox-health` shows no `535`, `loginsLastHour` ≤ 12 in every hour, and the provider sent no security warning.
5. **A network cut** (spec §15.2): the owner unplugs the machine's uplink for two minutes; the board turns the mailbox red within 45 s; after the link returns, a mail sent during the cut is ingested exactly once (one turn).
6. **Junk and relays:** the probe mail lands in the business INBOX, not Junk, and its `X-Jeeta-Probe` header survives (the business-side ledger shows the run).
7. **Compliance (spec §15.2 "Uyum"):** the AI notice text and the privacy URL are set in Kurulum and appear in the first AI reply; a customer opt-out phrase silences the AI after the one acknowledgement; "Gönderimleri durdur" on the board halts within a second (the pill and the next send's `SENDS_HALTED`), and the resume asks for the TOTP code.
8. **A knowledge document from the console (spec §14 M2 "en az bir bilgi belgesi konsoldan yüklenmiş").** In Kurulum → "Bilgi belgeleri" the owner adds one real knowledge document ("Belgeyi kaydet"; the TOTP code is asked); it appears in the list. From the third mailbox of check 3 the owner then asks a question only this document answers; the AI reply in that thread states the document's fact. The owner records only the time of the upload and the time of that AI reply. (The attempt view, contracts §6.4(c) `ReplyAttemptView`, has no knowledge-hit field, and the console shows neither document nor attempt ids; the reply itself is the evidence.)
9. **A Microsoft 365 business mailbox (spec §7.2 "Posta kutusu türü"), only if the business mailbox is there.** Kurulum shows "Microsoft 365 parola ile IMAP girişini kapatıyor; bu kutu için XOAUTH2 desteği (sonraki faz) gerekir." as soon as the IMAP host is `outlook.office365.com`; verify then fails with an IMAP login error. The owner records the provider and raises the XOAUTH2 phase (spec §16) before M2 can close on that mailbox.

**What this plan deliberately does not do:**
- **The phone screens and the message-request acceptance.** Konuşmalar draws WhatsApp and Instagram turns with the same components, but the device, accounts, screen and accept-message-request views are plans 11 and 12.
- **Marker key rotation and alert tuning.** The probe marker key is created once and re-delivered until mail acknowledges it; its rotation, the alert thresholds and their escalation are plan 14.
- **Release, image signing, `update.sh`, backups and the deployment of this stack.** Plan 10. The smoke builds local images; it never pushes or signs one.
- **XOAUTH2 and Sent-folder synchronisation** (spec §16): mailboxes log in with a password; Kurulum only warns when the IMAP host is a Microsoft 365 one (Task 14, Step 5 check 9); the probe reads its own Sent copy only to learn its Message-ID.
- **A probe against a real provider in CI.** The smoke's probe passes on the stamp its own front writes (spec §13.1 "Gerçek sağlayıcıyla prob yalnız üretimde kanıtlanır"; spec problem 1); a real provider's verdict is the owner's check (Step 5, check 1).
- **The KVKK legal work.** Signing the standard contract with the model provider, notifying the Board and writing the privacy notice are the owner's (spec §15.3); this plan builds the console declaration (Task 15), proves the gate over the stack (Task 19) and makes the legal items an owner check before real traffic (Step 5, check 2). The conversation service's gate itself is plan 07's (E10).
- **The Dovecot/STARTTLS path in the compose smoke.** GreenMail offers no STARTTLS, so the smoke uses implicit TLS with its own CA; STARTTLS against a real server is plan 06's manual check.
- **The agent's attempts and the mail ledger as console screens.** Their routes exist and the smoke reads the ledger; their screens come with the operations work (plan 14).
- **The ordering of the race tests across mailboxes beyond E7.** The rate gate is not changed for the test; the smoke spreads its sends over three mailboxes instead.
