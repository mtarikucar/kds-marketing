# Jeeta v2 E-mail End to End (09) Implementation Plan

> **Part 1 of 2** — Tasks 1–15. Every part repeats the plan header; execute the parts in order (part 1 first). The other parts are `2026-10-02-jeeta-v2-09-email-end-to-end.md` and `2026-10-02-jeeta-v2-09-email-end-to-end-part-N.md` in this directory.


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

### Task 1: The probe ports, their fakes, the probe client's CA setting and the import rules

Spec §6.1 (ports in `application/ports/`), §7.2 "Prob işareti", §8.4; contracts §6.6(a) (E1), §6.6(e) (the four probe ports, verbatim, plus E2). Plan 03 left these four ports to this plan (its §6.6(e) list stops at `probe-scenario.port.ts`). The fakes keep the adapters' semantics — a reply is found only after it was scripted, a failed read is an error and not "not found", a refused submission is an error — so the scenario tests of Task 5 prove the real behaviour.

**Files:**
- Create: `v2/services/monitor/src/application/ports/probe-mail-client.port.ts`, `mail-ledger.port.ts`, `probe-marker.port.ts`, `marker-key-distributor.port.ts`
- Create: `v2/services/monitor/test/fakes/email-probe.fake.ts`
- Modify: `v2/services/monitor/src/application/ports/index.ts`, `v2/services/monitor/src/composition/config.ts`, `v2/deploy/env/monitor.env.example`, `v2/services/monitor/package.json`, `v2/services/monitor/test/arch/monitor-architecture.spec.ts`, `docs/v2/contracts.md` (§6.6(a) E1, §6.6(e) E2)
- Test: `v2/services/monitor/src/composition/config.probe.spec.ts`, `v2/services/monitor/test/fakes/email-probe.fake.memory.spec.ts`

**Interfaces:**
- Consumes: plan 03 — `MonitorEnvSchema` (`v2/services/monitor/src/composition/config.ts`), `ProbeRunIo`, `ProbeScenario` (`probe-scenario.port.ts`), `ProbeStepRecord` (`records.ts`); plan 01a — `type Result`, `ok`, `err`, `domainError` (`@jeeta/kernel`); `type AppError`, `type RpcRequest`, `type ProbeMarker`, `type ProbeDepth`, `type ProbeMarkerKeyRing`, `type HopMark` (`@jeeta/contracts` root entry).
- Produces: `interface ProbeMailClient` (contracts §6.6(e) verbatim), `type ProbeMailboxSecret`, `interface ManagedProbeMailClient extends ProbeMailClient { start(): void; stop(): Promise<void>; verifyLogin(): Promise<Result<void, AppError>> }`, `interface ProbeMailClientFactory { create(secret: ProbeMailboxSecret): ManagedProbeMailClient }`; `interface MailLedgerReader`; `interface ProbeMarkerSigner`, `interface MarkerKeyGenerator { generate(at: Date): ProbeMarkerKeyRing }`; `interface MarkerKeyDistributor`; the fakes `FakeProbeMailClient` (`sent`, `script(runId, turn, reply)`, `sentCopy(runId, turn, messageId)`, `failSend`, `failReads`, `verifyError`, `state`, `starts`, `stops`), `FakeProbeMailClientFactory` (`created`, `verifyError`), `FakeMailLedger` (`see(runId, turn, messageId)`, `down`), `FakeProbeMarkerSigner` (`fail`, `calls`), `FakeMarkerKeyGenerator` (`next`), `FakeMarkerKeyDistributor` (`delivered`, `fail`), `RecordingRunIo` (`steps`, `markerMissing`, `healthy`, `hops`), `PROBE_ADDRESS`, `BUSINESS_ADDRESS`, `probeSecret(over?)`; env key `MONITOR_PROBE_EXTRA_CA_FILE`.

- [ ] **Step 1: Write the failing tests**

`v2/services/monitor/src/composition/config.probe.spec.ts`:

```ts
import { MonitorEnvSchema } from './config';

const base = {
  NODE_ENV: 'test', LOG_LEVEL: 'warn', APP_VERSION: '0.0.0-test', SERVICE_INSTANCE: 'monitor-test', TENANT_ID: '01900000-0000-7000-8000-000000000001',
  HTTP_HOST: '127.0.0.1', HTTP_PORT: '4160', NATS_URL: 'nats://nats:4222', NATS_NKEY_SEED_FILE: '/run/secrets/nats_seed',
  DATABASE_URL_FILE: '/run/secrets/database_url', MONITOR_SECRET_KEYS_FILE: '/run/secrets/secret_keys',
  MONITOR_CONSOLE_URL: 'https://console.example.com', MONITOR_PROBE_EMAIL_PROVIDER_CLASS: 'workspace', MONITOR_PROBE_EMAIL_DAILY_SEND_LIMIT: '2000',
};

describe('MonitorEnvSchema — E1 MONITOR_PROBE_EXTRA_CA_FILE', () => {
  it('is optional, and the empty value of the env template counts as unset', () => {
    expect(MonitorEnvSchema.parse(base).MONITOR_PROBE_EXTRA_CA_FILE).toBeUndefined();
    expect(MonitorEnvSchema.parse({ ...base, MONITOR_PROBE_EXTRA_CA_FILE: '' }).MONITOR_PROBE_EXTRA_CA_FILE).toBeUndefined();
  });
  it('keeps a path as given', () => {
    expect(MonitorEnvSchema.parse({ ...base, MONITOR_PROBE_EXTRA_CA_FILE: '/etc/jeeta/smoke/ca.pem' }).MONITOR_PROBE_EXTRA_CA_FILE).toBe('/etc/jeeta/smoke/ca.pem');
  });
});
```

`v2/services/monitor/test/fakes/email-probe.fake.memory.spec.ts` (the fakes behave like the adapters, so Task 5 proves real behaviour):

```ts
import { BUSINESS_ADDRESS, FakeMailLedger, FakeProbeMailClient, PROBE_ADDRESS, RecordingRunIo } from './email-probe.fake';

const RUN = '0192d000-0000-7000-8000-00000000e001';

describe('email probe fakes', () => {
  it('a reply is found only after it is scripted; a failed read is an error, not "not found"', async () => {
    const c = new FakeProbeMailClient();
    expect(await c.findReply({ runId: RUN, turn: 1 })).toEqual({ ok: true, value: { found: false } });
    c.script(RUN, 1, { folder: 'INBOX', messageId: 'r1@example.com', inReplyTo: 'm1@example.org', references: ['m1@example.org'], text: 'PROBE-ACK x' });
    expect(await c.findReply({ runId: RUN, turn: 1 })).toMatchObject({ ok: true, value: { found: true, messageId: 'r1@example.com' } });
    c.failReads = true;
    expect(await c.findReply({ runId: RUN, turn: 1 })).toMatchObject({ ok: false, error: { details: { errorCode: 'IMAP_DOWN' } } });
  });
  it('records what was sent; a refused submission is an error and records nothing', async () => {
    const c = new FakeProbeMailClient();
    const mail = { messageId: 'run-x-1@example.org', from: PROBE_ADDRESS, to: BUSINESS_ADDRESS, subject: 's', text: 't', headers: {}, inReplyTo: null, references: [] };
    expect((await c.send(mail)).ok).toBe(true);
    c.failSend = true;
    expect(await c.send(mail)).toMatchObject({ ok: false, error: { details: { errorCode: 'SMTP_550' } } });
    expect(c.sent).toHaveLength(1);
  });
  it('the ledger says seen only for the scripted (run, turn); the run io records steps in order', async () => {
    const l = new FakeMailLedger();
    l.see(RUN, 2, 'm2@example.org');
    expect(await l.probeInbound(RUN, 1)).toEqual({ ok: true, value: { seen: false } });
    expect(await l.probeInbound(RUN, 2)).toMatchObject({ ok: true, value: { seen: true, messageId: 'm2@example.org' } });
    const io = new RecordingRunIo();
    io.step({ turn: 1, step: 'monitor.probe-sent', state: 'OK', at: new Date(0), durationMs: null, detail: null });
    expect(io.steps.map((s) => s.step)).toEqual(['monitor.probe-sent']);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/composition/config.probe.spec.ts test/fakes/email-probe.fake.memory.spec.ts`
Expected: FAIL — `config.probe.spec.ts` with `expect(received).toBe(expected)` on the path case (zod strips the unknown key, so the value is `undefined`), and `Cannot find module './email-probe.fake' from 'test/fakes/email-probe.fake.memory.spec.ts'`.

- [ ] **Step 3: Implement**

In `v2/services/monitor/src/composition/config.ts`, after the line

```ts
  MONITOR_SNAPSHOT_STREAM_MAX_CLIENTS: z.coerce.number().int().min(1).max(16).default(4),
```

insert (E1):

```ts
  /** PEM bundle (not a secret) the probe mailbox client trusts in addition to the system store; empty = none. The
   *  compose smoke points it at its own CA; production leaves it empty (a real provider has a public certificate). */
  MONITOR_PROBE_EXTRA_CA_FILE: z.preprocess((v) => (v === '' ? undefined : v), z.string().min(1).optional()),
```

In `v2/deploy/env/monitor.env.example`, after the line `MONITOR_SNAPSHOT_STREAM_MAX_CLIENTS=4`, add:

```dotenv
# Only for a probe mailbox whose server uses a private CA (the compose smoke): a PEM path mounted read-only. Empty = none.
MONITOR_PROBE_EXTRA_CA_FILE=
```

In `v2/services/monitor/package.json` `"dependencies"`, after `"nodemailer": "catalog:",` add `"imapflow": "catalog:",` (alphabetical order is `@…`, then `imapflow`, `nodemailer`; put it before `nodemailer`).

In `v2/services/monitor/test/arch/monitor-architecture.spec.ts` (rule 5), replace

```ts
      nodemailer: /^src\/adapters\/outbound\/mail-client\//,
```

with

```ts
      nodemailer: /^src\/adapters\/outbound\/mail-client\//,
      imapflow: /^src\/adapters\/outbound\/mail-client\//,
```

and replace

```ts
      '@jeeta/contracts/probe-marker': /^$/,
```

with

```ts
      '@jeeta/contracts/probe-marker': /^src\/adapters\/outbound\/crypto\//,
```

`v2/services/monitor/src/application/ports/probe-mail-client.port.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AppError, RpcRequest } from '@jeeta/contracts';

/** probe-mail-client.port.ts — the monitor's own SMTP + IMAP client of the probe mailbox (nodemailer/imapflow live
 *  only in adapters/outbound/mail-client/). Sends like a human: no Auto-Submitted, Precedence or List-* headers. */
export interface ProbeMailClient {
  send(input: { messageId: string; from: string; to: string; subject: string; text: string; headers: Readonly<Record<string, string>>; inReplyTo: string | null; references: readonly string[] }): Promise<Result<{ acceptedAt: Date }, AppError>>;
  /** The held IMAP session (one connection, EXAMINE + BODY.PEEK, NOOP every PROBE_IMAP_NOOP_MS): its state for monitor.probe-imap. */
  session(): { state: 'connected' | 'connecting' | 'backoff' | 'down'; lastNoopOkAt: Date | null; loginsLastHour: number };
  /** Message-ID of our own copy in the Sent folder (spec §8.4 step 1); null when the provider keeps none. */
  findSentMessageId(input: { runId: string; turn: number }): Promise<Result<string | null, AppError>>;
  /** The business reply carrying `X-Jeeta-Probe-Echo: run=<runId>; turn=<turn>`, searched in INBOX and Junk. */
  findReply(input: { runId: string; turn: number }): Promise<Result<{ found: false } | { found: true; folder: 'INBOX' | 'JUNK'; messageId: string; inReplyTo: string | null; references: string[]; text: string; receivedAt: Date }, AppError>>;
}

// ── E2: the client's lifecycle ───────────────────────────────────────────────────────────────────────
/** set-probe-mailbox's request = the sealed PROBE_MAILBOX plaintext (ProbeMailboxSecretSchema, contracts §6.6(c)). */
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

`v2/services/monitor/src/application/ports/mail-ledger.port.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';

/** mail-ledger.port.ts — over CommandBus: v2.mail.q.ledger {direction: 'inbound', probeRunId}; the turn is matched
 *  client-side on InboundItemView.probeTurn. */
export interface MailLedgerReader { probeInbound(runId: string, turn: number): Promise<Result<{ seen: false } | { seen: true; messageId: string | null; receivedAt: Date }, AppError>> }
```

`v2/services/monitor/src/application/ports/probe-marker.port.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AppError, ProbeDepth, ProbeMarker, ProbeMarkerKeyRing } from '@jeeta/contracts';

/** probe-marker.port.ts — wraps '@jeeta/contracts/probe-marker' with the active key of probe_secrets. */
export interface ProbeMarkerSigner {
  mailHeader(marker: ProbeMarker, tsSec: number, ctx: { from: string; to: string }): Result<string, AppError>;
  imToken(runId: string, depth: ProbeDepth, fromIdentity: string, toIdentity: string): Result<string, AppError>;
}
/** E2 — a fresh marker key ring (D207: 32 random bytes, kid `pmk-<YYYYMMDD>-<6 hex>`, base64 key of 44 characters). */
export interface MarkerKeyGenerator { generate(at: Date): ProbeMarkerKeyRing }
```

`v2/services/monitor/src/application/ports/marker-key-distributor.port.ts`:

```ts
import type { Result } from '@jeeta/kernel';
import type { AppError, ProbeMarkerKeyRing } from '@jeeta/contracts';

/** marker-key-distributor.port.ts — over CommandBus: v2.mail.cmd.set-probe-marker-keys. */
export interface MarkerKeyDistributor { deliver(ring: ProbeMarkerKeyRing): Promise<Result<{ activeKid: string }, AppError>> }
```

In `v2/services/monitor/src/application/ports/index.ts`, append:

```ts
export type * from './probe-mail-client.port';
export type * from './mail-ledger.port';
export type * from './probe-marker.port';
export type * from './marker-key-distributor.port';
```

`v2/services/monitor/test/fakes/email-probe.fake.ts`:

```ts
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { AppError, HopMark, ProbeDepth, ProbeMarker, ProbeMarkerKeyRing } from '@jeeta/contracts';
import type { MailLedgerReader } from '../../src/application/ports/mail-ledger.port';
import type { MarkerKeyDistributor } from '../../src/application/ports/marker-key-distributor.port';
import type { ManagedProbeMailClient, ProbeMailClientFactory, ProbeMailboxSecret } from '../../src/application/ports/probe-mail-client.port';
import type { MarkerKeyGenerator, ProbeMarkerSigner } from '../../src/application/ports/probe-marker.port';
import type { ProbeRunIo } from '../../src/application/ports/probe-scenario.port';
import type { ProbeStepRecord } from '../../src/application/ports/records';

export const PROBE_ADDRESS = 'probe@example.org';
export const BUSINESS_ADDRESS = 'business@example.com';
export const probeSecret = (over: Partial<ProbeMailboxSecret> = {}): ProbeMailboxSecret => ({
  address: PROBE_ADDRESS,
  smtp: { host: 'smtp.example.org', port: 465, secure: true, user: PROBE_ADDRESS, password: 'probe-test-password' },
  imap: { host: 'imap.example.org', port: 993, secure: true, user: PROBE_ADDRESS, password: 'probe-test-password' },
  ...over,
});

type SendInput = Parameters<ManagedProbeMailClient['send']>[0];
type Reply = { folder: 'INBOX' | 'JUNK'; messageId: string; inReplyTo: string | null; references: string[]; text: string; receivedAt?: Date };
const failure = (errorCode: string): AppError => domainError('COMMON_INTERNAL', 'probe mailbox failure', { retriable: true, details: { errorCode } });

/** The adapter's semantics: a reply is found only once it exists; a failed read is an error, never "not found". */
export class FakeProbeMailClient implements ManagedProbeMailClient {
  readonly sent: SendInput[] = [];
  failSend = false;
  failReads = false;
  verifyError: string | null = null;
  state: 'connected' | 'connecting' | 'backoff' | 'down' = 'connected';
  lastNoopOkAt: Date | null = new Date('2026-10-02T00:00:00.000Z');
  starts = 0;
  stops = 0;
  /** Called after every accepted send (a test may script the reply from what was sent). */
  onSend: ((mail: SendInput) => void) | null = null;
  private readonly replies = new Map<string, Reply>();
  private readonly sentCopies = new Map<string, string>();

  constructor(readonly secret: ProbeMailboxSecret = probeSecret()) {}

  script(runId: string, turn: number, reply: Reply): void { this.replies.set(`${runId}:${turn}`, reply); }
  sentCopy(runId: string, turn: number, messageId: string): void { this.sentCopies.set(`${runId}:${turn}`, messageId); }

  send(input: SendInput): Promise<Result<{ acceptedAt: Date }, AppError>> {
    if (this.failSend) return Promise.resolve(err(failure('SMTP_550')));
    this.sent.push(input);
    this.onSend?.(input);
    return Promise.resolve(ok({ acceptedAt: new Date('2026-10-02T00:00:00.000Z') }));
  }
  session(): { state: 'connected' | 'connecting' | 'backoff' | 'down'; lastNoopOkAt: Date | null; loginsLastHour: number } {
    return { state: this.state, lastNoopOkAt: this.lastNoopOkAt, loginsLastHour: 1 };
  }
  findSentMessageId(input: { runId: string; turn: number }): Promise<Result<string | null, AppError>> {
    if (this.failReads) return Promise.resolve(err(failure('IMAP_DOWN')));
    return Promise.resolve(ok(this.sentCopies.get(`${input.runId}:${input.turn}`) ?? null));
  }
  findReply(input: { runId: string; turn: number }): Promise<Result<{ found: false } | { found: true; folder: 'INBOX' | 'JUNK'; messageId: string; inReplyTo: string | null; references: string[]; text: string; receivedAt: Date }, AppError>> {
    if (this.failReads) return Promise.resolve(err(failure('IMAP_DOWN')));
    const r = this.replies.get(`${input.runId}:${input.turn}`);
    if (r === undefined) return Promise.resolve(ok({ found: false as const }));
    return Promise.resolve(ok({ found: true as const, folder: r.folder, messageId: r.messageId, inReplyTo: r.inReplyTo, references: r.references, text: r.text, receivedAt: r.receivedAt ?? new Date('2026-10-02T00:00:01.000Z') }));
  }
  start(): void { this.starts += 1; }
  stop(): Promise<void> { this.stops += 1; return Promise.resolve(); }
  verifyLogin(): Promise<Result<void, AppError>> {
    return Promise.resolve(this.verifyError === null ? ok(undefined) : err(failure(this.verifyError)));
  }
}

export class FakeProbeMailClientFactory implements ProbeMailClientFactory {
  readonly created: FakeProbeMailClient[] = [];
  verifyError: string | null = null;
  create(secret: ProbeMailboxSecret): FakeProbeMailClient {
    const c = new FakeProbeMailClient(secret);
    c.verifyError = this.verifyError;
    this.created.push(c);
    return c;
  }
  latest(): FakeProbeMailClient | null { return this.created[this.created.length - 1] ?? null; }
}

export class FakeMailLedger implements MailLedgerReader {
  down = false;
  private readonly seen = new Map<string, { messageId: string | null; receivedAt: Date }>();
  see(runId: string, turn: number, messageId: string | null): void { this.seen.set(`${runId}:${turn}`, { messageId, receivedAt: new Date('2026-10-02T00:00:00.500Z') }); }
  probeInbound(runId: string, turn: number): Promise<Result<{ seen: false } | { seen: true; messageId: string | null; receivedAt: Date }, AppError>> {
    if (this.down) return Promise.resolve(err(domainError('BUS_UNAVAILABLE', 'bus down', { retriable: true })));
    const s = this.seen.get(`${runId}:${turn}`);
    return Promise.resolve(ok(s === undefined ? { seen: false as const } : { seen: true as const, ...s }));
  }
}

export class FakeProbeMarkerSigner implements ProbeMarkerSigner {
  fail = false;
  readonly calls: Array<{ marker: ProbeMarker; tsSec: number; ctx: { from: string; to: string } }> = [];
  mailHeader(marker: ProbeMarker, tsSec: number, ctx: { from: string; to: string }): Result<string, AppError> {
    if (this.fail) return err(domainError('COMMON_INTERNAL', 'no active marker key'));
    this.calls.push({ marker, tsSec, ctx });
    return ok(`v=1; kid=pmk-20261002-abcdef; run=${marker.runId}; turn=${marker.turn}; d=${marker.depth}; ts=${tsSec}; sig=${'0'.repeat(64)}`);
  }
  imToken(runId: string, depth: ProbeDepth): Result<string, AppError> {
    return ok(`PRB:${runId}.${depth}.${'0'.repeat(16)}`);
  }
}

export class FakeMarkerKeyGenerator implements MarkerKeyGenerator {
  next = 0;
  generate(at: Date): ProbeMarkerKeyRing {
    this.next += 1;
    const day = at.toISOString().slice(0, 10).replace(/-/g, '');
    const kid = `pmk-${day}-${this.next.toString(16).padStart(6, '0')}`;
    return { activeKid: kid, keys: [{ kid, keyBase64: `${'A'.repeat(43)}=` }] };
  }
}

export class FakeMarkerKeyDistributor implements MarkerKeyDistributor {
  readonly delivered: ProbeMarkerKeyRing[] = [];
  fail = false;
  deliver(ring: ProbeMarkerKeyRing): Promise<Result<{ activeKid: string }, AppError>> {
    if (this.fail) return Promise.resolve(err(domainError('BUS_UNAVAILABLE', 'mail not answering', { retriable: true })));
    this.delivered.push(ring);
    return Promise.resolve(ok({ activeKid: ring.activeKid }));
  }
}

export class RecordingRunIo implements ProbeRunIo {
  readonly steps: Array<Omit<ProbeStepRecord, 'id' | 'runId' | 'seq'>> = [];
  markerMissing = false;
  healthy = false;
  hops: HopMark[] = [];
  step(s: Omit<ProbeStepRecord, 'id' | 'runId' | 'seq'>): void { this.steps.push(s); }
  hopsOf(runId: string): ReadonlyArray<HopMark> { return this.hops.filter((h) => h.correlationId === runId); }
  markerMissingSince(): boolean { return this.markerMissing; }
  businessInboxHealthy(): boolean { return this.healthy; }
}
```

In `docs/v2/contracts.md`: in §6.6(a), insert the E1 lines of this plan's "Contract additions" after `MONITOR_SNAPSHOT_STREAM_MAX_CLIENTS`; in §6.6(e), after the `MarkerKeyDistributor` line, insert the `ProbeMailboxSecret`, `ManagedProbeMailClient`, `ProbeMailClientFactory` and `MarkerKeyGenerator` declarations of E2 with the comment `// E2 (plan 09)`.

- [ ] **Step 4: Run them and see them pass**

```bash
pnpm install
pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/composition/config.probe.spec.ts test/fakes/email-probe.fake.memory.spec.ts test/arch
pnpm --filter @jeeta/monitor exec tsc -p tsconfig.json --noEmit
```

Expected: the install adds no package version to the lock file that was not there (imapflow 2.0.0 is already the test kit's); PASS, 5 tests plus the architecture suite (the env-parity rule now sees `MONITOR_PROBE_EXTRA_CA_FILE` in both the schema and the template); the type-check exits 0.

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/application/ports services/monitor/test/fakes/email-probe.fake.ts services/monitor/test/fakes/email-probe.fake.memory.spec.ts services/monitor/src/composition/config.ts services/monitor/src/composition/config.probe.spec.ts services/monitor/package.json services/monitor/test/arch/monitor-architecture.spec.ts deploy/env/monitor.env.example pnpm-lock.yaml ../docs/v2/contracts.md
git commit -m "feat(v2-monitor): add the e-mail probe ports, their fakes and the probe client's CA setting"
```

---

### Task 2: The probe mailbox client — nodemailer submission, one held imapflow session, reply and Sent lookup

Spec §8.4 steps 1, 5 and 6 (the probe sends like a customer, reads its own mailbox, finds the reply in INBOX or Junk), §9.1 (`monitor.probe-imap`: NOOP every 30 s; at most 12 logins an hour), §6.4 (network ladder 1 s → 5 min); contracts §6.6(e) `ProbeMailClient` + E2, §4.6 (`X-Jeeta-Probe`, `X-Jeeta-Probe-Echo`). nodemailer and imapflow are imported only here (architecture rule 5). Every network call is bounded by 10 s (three times that for a whole folder search). The client never writes to the probe mailbox: folders are opened with EXAMINE (`readOnly: true`) and bodies are fetched with `BODY.PEEK` (imapflow's `download`), so a reply stays unread for a human who looks.

Searching: IMAP `SINCE` has day granularity, so the client searches the last two days, keeps the newest 200 UIDs, fetches only five header fields of each and matches the echo (`run=<runId>; turn=<n>`) itself — no server-side `HEADER` search, which providers implement unevenly. Only the matching message's first `text/plain` part is downloaded (decoded and converted to UTF-8 by imapflow).

TLS: implicit TLS when `secure`, else STARTTLS is required (`requireTls`, default true in production; the GreenMail contract test sets it false for the plain ports). Certificates are always verified; an extra CA (E1) is added to Node's root store, never instead of it.

**Files:**
- Create: `v2/services/monitor/src/adapters/outbound/mail-client/mail-headers.ts`, `v2/services/monitor/src/adapters/outbound/mail-client/probe-mail.client.ts`
- Test: `v2/services/monitor/src/adapters/outbound/mail-client/mail-headers.spec.ts`, `v2/services/monitor/test/contracts/probe-mail.client.contract.spec.ts`

**Interfaces:**
- Consumes: `ManagedProbeMailClient`, `ProbeMailClientFactory`, `ProbeMailboxSecret` (Task 1); `PROBE_HEADER`, `PROBE_ECHO_HEADER`, `PROBE_IMAP_NOOP_MS`, `type AppError` from `@jeeta/contracts`; `domainError`, `err`, `ok`, `type Clock`, `type Result`, `SystemClock` from `@jeeta/kernel`; `startGreenMail(): Promise<GreenMail>` (`host`, `smtpPort`, `smtpsPort`, `imapPort`, `imapsPort`, `reset()`, `stop()`), `deliver(gm, mail)`, `readMailbox(gm, { user, password, folder? })`, `headerOf(mail, name)` from `@jeeta/test-kit` (plan 01c, contracts §3.8); nodemailer 8.0.11, imapflow 2.0.0.
- Produces: `parseHeaderBlock(raw: string): Map<string, string>`, `bareIds(value: string | null | undefined): string[]`, `echoMatches(value: string | undefined, runId: string, turn: number): boolean`, `probeHeaderMatches(value: string | undefined, runId: string, turn: number): boolean`, `firstTextPart(node: BodyNode): string | null`, `interface BodyNode`; `mailErrorCode(e: unknown): string`, `PROBE_IO_TIMEOUT_MS` (10 000), `PROBE_MAX_LOGINS_PER_HOUR` (12), `PROBE_RECONNECT_LADDER_MS`, `interface ProbeClientOptions { clock; caPem: string | null; requireTls: boolean; ioTimeoutMs?; noopMs?; warn? }`, `class ImapProbeMailClient implements ManagedProbeMailClient`, `class ImapProbeMailClientFactory implements ProbeMailClientFactory { constructor(o: ProbeClientOptions) }`.

- [ ] **Step 1: Write the failing tests**

`v2/services/monitor/src/adapters/outbound/mail-client/mail-headers.spec.ts`:

```ts
import { bareIds, echoMatches, firstTextPart, parseHeaderBlock, probeHeaderMatches } from './mail-headers';
import { mailErrorCode } from './probe-mail.client';

const RUN = '0192d000-0000-7000-8000-00000000e001';

describe('mail headers (contracts §4.6)', () => {
  it('unfolds folded lines and keys the fields by lower-case name', () => {
    const h = parseHeaderBlock('X-Jeeta-Probe-Echo: run=a;\r\n turn=1\r\nReferences: <a@x>\r\n\t<b@y>\r\n\r\n');
    expect(h.get('x-jeeta-probe-echo')).toBe('run=a; turn=1');
    expect(h.get('references')).toBe('<a@x> <b@y>');
  });
  it('returns bare ids in order, with or without angle brackets in the source', () => {
    expect(bareIds('<a@x> <b@y>')).toEqual(['a@x', 'b@y']);
    expect(bareIds('<<c@z>>')).toEqual(['c@z']);
    expect(bareIds(undefined)).toEqual([]);
  });
  it('matches the echo and the marker on run AND turn only', () => {
    expect(echoMatches(`run=${RUN}; turn=2`, RUN, 2)).toBe(true);
    expect(echoMatches(`run=${RUN}; turn=2`, RUN, 1)).toBe(false);
    expect(echoMatches(`run=${RUN}x; turn=2`, RUN, 2)).toBe(false);
    expect(echoMatches(undefined, RUN, 1)).toBe(false);
    expect(probeHeaderMatches(`v=1; kid=pmk-20261002-abcdef; run=${RUN}; turn=3; d=full; ts=1; sig=00`, RUN, 3)).toBe(true);
    expect(probeHeaderMatches(`v=1; kid=k; run=${RUN}; turn=1`, RUN, 3)).toBe(false);
  });
  it('finds the first non-attachment text/plain part of a body structure', () => {
    expect(firstTextPart({ type: 'text/plain' })).toBe('1');
    expect(firstTextPart({ type: 'multipart/mixed', childNodes: [
      { part: '1', type: 'multipart/alternative', childNodes: [{ part: '1.1', type: 'text/plain' }, { part: '1.2', type: 'text/html' }] },
      { part: '2', type: 'text/plain', disposition: 'attachment' },
    ] })).toBe('1.1');
    expect(firstTextPart({ type: 'multipart/mixed', childNodes: [{ part: '1', type: 'text/html' }] })).toBeNull();
  });
  it('classifies a login failure: a refused STARTTLS is TLS although it carries an SMTP reply code (E2)', () => {
    // The error shapes nodemailer 8.0.11 and imapflow 2.0.0 produced against GreenMail 2.1.0 (2026-10-03).
    expect(mailErrorCode({ code: 'ETLS', responseCode: 500, command: 'STARTTLS', message: 'Error upgrading connection with STARTTLS: 500 Invalid command' })).toBe('TLS');
    expect(mailErrorCode({ code: 'ESOCKET', message: 'self-signed certificate' })).toBe('TLS');
    expect(mailErrorCode({ message: 'Server does not support STARTTLS', tlsFailed: true })).toBe('TLS');
    expect(mailErrorCode({ code: 'EAUTH', responseCode: 535, command: 'AUTH PLAIN', message: 'Invalid login: 535 5.7.8 Authentication failed' })).toBe('SMTP_535');
    expect(mailErrorCode({ authenticationFailed: true, message: 'Command failed' })).toBe('IMAP_AUTH');
    expect(mailErrorCode({ code: 'ETIMEDOUT', message: 'timeout' })).toBe('TIMEOUT');
    expect(mailErrorCode({ code: 'ECONNREFUSED', message: 'connect ECONNREFUSED 127.0.0.1:1' })).toBe('NETWORK');
  });
});
```

`v2/services/monitor/test/contracts/probe-mail.client.contract.spec.ts`:

```ts
// The probe mailbox client against a real IMAP/SMTP server (GreenMail, @jeeta/test-kit): what it sends, what it
// finds, and that TLS is verified. Fails (never skips) without Docker (spec §13.1).
import { SystemClock } from '@jeeta/kernel';
import { deliver, headerOf, readMailbox, startGreenMail, type GreenMail } from '@jeeta/test-kit';
import type { ProbeMailboxSecret } from '../../src/application/ports/probe-mail-client.port';
import { ImapProbeMailClient, ImapProbeMailClientFactory } from '../../src/adapters/outbound/mail-client/probe-mail.client';

const PROBE = 'probe@example.org';
const BUSINESS = 'business@example.com';
const RUN = '0192d000-0000-7000-8000-00000000e001';
const clock = new SystemClock();
let gm: GreenMail;

const secret = (over: Partial<ProbeMailboxSecret> = {}): ProbeMailboxSecret => ({
  address: PROBE,
  smtp: { host: gm.host, port: gm.smtpPort, secure: false, user: PROBE, password: 'probe-test-password' },
  imap: { host: gm.host, port: gm.imapPort, secure: false, user: PROBE, password: 'probe-test-password' },
  ...over,
});
async function until<T>(probe: () => Promise<T | null>, ms: number, label: string): Promise<T> {
  const end = Date.now() + ms;
  for (;;) {
    const v = await probe();
    if (v !== null) return v;
    if (Date.now() > end) throw new Error(`timed out waiting for ${label}`);
    await new Promise((r) => setTimeout(r, 250));
  }
}

beforeAll(async () => { gm = await startGreenMail(); }, 120_000);
afterAll(async () => { await gm.stop(); });
beforeEach(async () => { await gm.reset(); });

describe('ImapProbeMailClient against GreenMail', () => {
  it('sends a probe mail that looks human: our Message-ID, the marker and suppress headers, no automation header', async () => {
    const c = new ImapProbeMailClient(secret(), { clock, caPem: null, requireTls: false });
    const sent = await c.send({
      messageId: `run-${RUN}-1@example.org`, from: PROBE, to: BUSINESS, subject: 'Jeeta bağlantı denemesi', text: 'Merhaba, bu kısa bir bağlantı denemesidir.',
      headers: { 'X-Jeeta-Probe': `v=1; run=${RUN}; turn=1`, 'X-Auto-Response-Suppress': 'OOF, AutoReply' }, inReplyTo: null, references: [],
    });
    expect(sent.ok).toBe(true);
    const mail = await until(async () => (await readMailbox(gm, { user: BUSINESS, password: 'x' }))[0] ?? null, 10_000, 'the probe mail');
    expect(mail.messageId).toContain(`run-${RUN}-1@example.org`);
    expect(headerOf(mail, 'X-Jeeta-Probe')).toBe(`v=1; run=${RUN}; turn=1`);
    expect(headerOf(mail, 'X-Auto-Response-Suppress')).toBe('OOF, AutoReply');
    for (const h of ['Auto-Submitted', 'Precedence', 'List-Id', 'List-Unsubscribe']) expect(headerOf(mail, h)).toBeNull();
    expect(mail.text.trim()).toBe('Merhaba, bu kısa bir bağlantı denemesidir.');
  });

  it('holds one session, finds the echoed reply with its thread headers and decoded text, and nothing for another turn', async () => {
    const c = new ImapProbeMailClientFactory({ clock, caPem: null, requireTls: false }).create(secret());
    c.start();
    await until(async () => (c.session().state === 'connected' ? true : null), 15_000, 'the IMAP session');
    expect(c.session()).toMatchObject({ state: 'connected', loginsLastHour: 1 });
    await deliver(gm, {
      from: BUSINESS, to: PROBE, subject: 'Re: Jeeta bağlantı denemesi', text: 'PROBE-ACK x — teşekkürler, çok güzel',
      headers: { 'X-Jeeta-Probe-Echo': `run=${RUN}; turn=1` }, messageId: '<reply-1@example.com>',
      inReplyTo: `<run-${RUN}-1@example.org>`, references: [`<run-${RUN}-1@example.org>`],
    });
    const reply = await until(async () => {
      const r = await c.findReply({ runId: RUN, turn: 1 });
      return r.ok && r.value.found ? r.value : null;
    }, 15_000, 'the reply');
    expect(reply).toMatchObject({ folder: 'INBOX', messageId: 'reply-1@example.com', inReplyTo: `run-${RUN}-1@example.org`, references: [`run-${RUN}-1@example.org`] });
    expect(reply.text.trim()).toBe('PROBE-ACK x — teşekkürler, çok güzel');
    expect(await c.findReply({ runId: RUN, turn: 2 })).toEqual({ ok: true, value: { found: false } });
    expect(await c.findSentMessageId({ runId: RUN, turn: 1 })).toEqual({ ok: true, value: null });   // GreenMail keeps no Sent copy
    await c.stop();
    expect(c.session().state).toBe('down');
    expect(await c.findReply({ runId: RUN, turn: 1 })).toMatchObject({ ok: false, error: { details: { errorCode: 'IMAP_DOWN' } } });
  });

  it('verifyLogin: one SMTP AUTH and one IMAP LOGIN; an unverifiable certificate and a missing STARTTLS are TLS, never sent in clear', async () => {
    const plain = new ImapProbeMailClientFactory({ clock, caPem: null, requireTls: false });
    expect(await plain.create(secret()).verifyLogin()).toEqual({ ok: true, value: undefined });
    const strict = new ImapProbeMailClientFactory({ clock, caPem: null, requireTls: true });
    const selfSigned = secret({
      smtp: { host: gm.host, port: gm.smtpsPort, secure: true, user: PROBE, password: 'p' },
      imap: { host: gm.host, port: gm.imapsPort, secure: true, user: PROBE, password: 'p' },
    });
    expect(await strict.create(selfSigned).verifyLogin()).toMatchObject({ ok: false, error: { details: { errorCode: 'TLS' } } });
    expect(await strict.create(secret()).verifyLogin()).toMatchObject({ ok: false, error: { details: { errorCode: 'TLS' } } });
    expect(await readMailbox(gm, { user: BUSINESS, password: 'x' })).toEqual([]);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/adapters/outbound/mail-client/mail-headers.spec.ts`
Expected: FAIL with `Cannot find module './mail-headers' from 'src/adapters/outbound/mail-client/mail-headers.spec.ts'`.

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.contract.config.cjs --runInBand test/contracts/probe-mail.client.contract.spec.ts`
Expected: FAIL with `Cannot find module '../../src/adapters/outbound/mail-client/probe-mail.client'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/adapters/outbound/mail-client/mail-headers.ts`:

```ts
/** Unfolds an RFC 5322 header block into lower-case name → value (the last occurrence wins; folds become one space). */
export function parseHeaderBlock(raw: string): Map<string, string> {
  const out = new Map<string, string>();
  const unfolded = raw.replace(/\r\n/g, '\n').replace(/\n[ \t]+/g, ' ');
  for (const line of unfolded.split('\n')) {
    const i = line.indexOf(':');
    if (i <= 0) continue;
    out.set(line.slice(0, i).trim().toLowerCase(), line.slice(i + 1).trim());
  }
  return out;
}

/** Every <id> of a Message-ID / In-Reply-To / References value, without the angle brackets, in order. */
export function bareIds(value: string | null | undefined): string[] {
  if (value === null || value === undefined) return [];
  return [...value.matchAll(/<([^<>\s]+)>/g)].map((m) => m[1] ?? '').filter((id) => id !== '');
}

function fields(value: string): Map<string, string> {
  const out = new Map<string, string>();
  for (const part of value.split(';')) {
    const eq = part.indexOf('=');
    if (eq > 0) out.set(part.slice(0, eq).trim(), part.slice(eq + 1).trim());
  }
  return out;
}

/** `X-Jeeta-Probe-Echo: run=<runId>; turn=<n>` on the business reply (contracts §4.6). */
export function echoMatches(value: string | undefined, runId: string, turn: number): boolean {
  if (value === undefined) return false;
  const f = fields(value);
  return f.get('run') === runId && f.get('turn') === String(turn);
}

/** Our own `X-Jeeta-Probe` marker (on the Sent copy): run and turn only; the signature is mail's business. */
export function probeHeaderMatches(value: string | undefined, runId: string, turn: number): boolean {
  return echoMatches(value, runId, turn);
}

export interface BodyNode { part?: string | undefined; type: string; disposition?: string | undefined; childNodes?: BodyNode[] | undefined }

/** The part number of the first text/plain part that is not an attachment ('1' for a single-part message). */
export function firstTextPart(node: BodyNode): string | null {
  if (node.childNodes === undefined || node.childNodes.length === 0) {
    return node.type.toLowerCase() === 'text/plain' && node.disposition?.toLowerCase() !== 'attachment' ? (node.part ?? '1') : null;
  }
  for (const child of node.childNodes) {
    const hit = firstTextPart(child);
    if (hit !== null) return hit;
  }
  return null;
}
```

`v2/services/monitor/src/adapters/outbound/mail-client/probe-mail.client.ts`:

```ts
import { rootCertificates } from 'node:tls';
import type { Readable } from 'node:stream';
import { createTransport, type Transporter } from 'nodemailer';
import type Mail from 'nodemailer/lib/mailer';
import type SMTPTransport from 'nodemailer/lib/smtp-transport';
import { ImapFlow, type MailboxLockObject, type MessageStructureObject } from 'imapflow';
import { PROBE_ECHO_HEADER, PROBE_HEADER, PROBE_IMAP_NOOP_MS, type AppError } from '@jeeta/contracts';
import { domainError, err, ok, type Clock, type Result } from '@jeeta/kernel';
import type { ManagedProbeMailClient, ProbeMailClientFactory, ProbeMailboxSecret } from '../../../application/ports/probe-mail-client.port';
import { bareIds, echoMatches, firstTextPart, parseHeaderBlock, probeHeaderMatches } from './mail-headers';

export const PROBE_IO_TIMEOUT_MS = 10_000;
export const PROBE_MAX_LOGINS_PER_HOUR = 12;
/** Spec §6.4 network ladder: 1 s → 5 min. */
export const PROBE_RECONNECT_LADDER_MS: readonly number[] = [1_000, 5_000, 15_000, 60_000, 300_000];
const HOUR_MS = 3_600_000;
const SEARCH_LOOKBACK_MS = 2 * 86_400_000;      // IMAP SINCE has day granularity
const MAX_CANDIDATES = 200;
const FETCHED_HEADERS = [PROBE_HEADER, PROBE_ECHO_HEADER, 'Message-ID', 'In-Reply-To', 'References'];

export interface ProbeClientOptions {
  clock: Clock;
  /** Extra CA (MONITOR_PROBE_EXTRA_CA_FILE content), added to Node's root store; null = the root store alone. */
  caPem: string | null;
  /** STARTTLS is mandatory on a non-secure port (production true; the plain GreenMail contract test false). */
  requireTls: boolean;
  ioTimeoutMs?: number;
  noopMs?: number;
  warn?: (msg: string, fields?: Record<string, unknown>) => void;
}

/** E2 error codes: certificate or STARTTLS → TLS (checked FIRST: a server without STARTTLS answers the command with an
 *  SMTP reply such as `500`, which nodemailer reports as `{ code: 'ETLS', command: 'STARTTLS', responseCode: 500 }` —
 *  measured against GreenMail 2.1.0 on 2026-10-03); an SMTP reply → SMTP_<code>; IMAP authentication → IMAP_AUTH; a
 *  timeout → TIMEOUT; anything else NETWORK. */
export function mailErrorCode(e: unknown): string {
  const x = (typeof e === 'object' && e !== null ? e : {}) as { responseCode?: unknown; code?: unknown; command?: unknown; authenticationFailed?: unknown; tlsFailed?: unknown; message?: unknown };
  const text = `${typeof x.code === 'string' ? x.code : ''} ${typeof x.message === 'string' ? x.message : ''}`;
  if (x.tlsFailed === true || x.code === 'ETLS' || x.command === 'STARTTLS' || /CERT|SELF.SIGNED|certificate|ALTNAME/i.test(text)) return 'TLS';
  if (typeof x.responseCode === 'number') return `SMTP_${x.responseCode}`;
  if (x.authenticationFailed === true) return 'IMAP_AUTH';
  if (/\bTLS\b|\bSSL\b/i.test(text)) return 'TLS';
  if (/TIMEOUT|ETIMEDOUT/i.test(text)) return 'TIMEOUT';
  return 'NETWORK';
}

const failure = (errorCode: string, message: string): AppError => domainError('COMMON_INTERNAL', message, { retriable: true, details: { errorCode } });
const notConnected = (): AppError => failure('IMAP_DOWN', 'probe mailbox session not connected');

function within<T>(p: Promise<T>, ms: number): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const t = setTimeout(() => reject(Object.assign(new Error('timeout'), { code: 'ETIMEDOUT' })), ms);
    p.then((v) => { clearTimeout(t); resolve(v); }, (e: unknown) => { clearTimeout(t); reject(e); });
  });
}
async function readAll(stream: Readable): Promise<string> {
  const chunks: Buffer[] = [];
  for await (const chunk of stream) chunks.push(Buffer.isBuffer(chunk) ? chunk : Buffer.from(String(chunk)));
  return Buffer.concat(chunks).toString('utf8');
}

interface Candidate { uid: number; headers: Map<string, string>; envelopeId: string | null; internalDate: Date; structure: MessageStructureObject | undefined }

/**
 * The monitor's own client of the probe mailbox (spec §8.4): it submits the probe mail like a customer's client
 * would and reads the reply from the probe mailbox over ONE held IMAP session. Nothing here retries a send: the
 * scenario decides.
 */
export class ImapProbeMailClient implements ManagedProbeMailClient {
  private imap: ImapFlow | null = null;
  private status: 'connected' | 'connecting' | 'backoff' | 'down' = 'down';
  private lastNoopOk: Date | null = null;
  private logins: number[] = [];
  private attempt = 0;
  private running = false;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private folders: { junk: string | null; sent: string | null } = { junk: null, sent: null };

  constructor(private readonly s: ProbeMailboxSecret, private readonly o: ProbeClientOptions) {}

  private get ioMs(): number { return this.o.ioTimeoutMs ?? PROBE_IO_TIMEOUT_MS; }
  private tls(): { rejectUnauthorized: true; ca?: string[] } {
    return this.o.caPem === null ? { rejectUnauthorized: true } : { rejectUnauthorized: true, ca: [...rootCertificates, this.o.caPem] };
  }
  private smtp(): Transporter<SMTPTransport.SentMessageInfo> {
    const { smtp } = this.s;
    const options: SMTPTransport.Options = {
      host: smtp.host, port: smtp.port, secure: smtp.secure, requireTLS: !smtp.secure && this.o.requireTls,
      auth: { user: smtp.user, pass: smtp.password }, tls: this.tls(),
      connectionTimeout: this.ioMs, greetingTimeout: this.ioMs, socketTimeout: this.ioMs * 3, dnsTimeout: this.ioMs, logger: false, debug: false,
    };
    return createTransport(options);
  }
  private newImap(): ImapFlow {
    const { imap } = this.s;
    const c = new ImapFlow({
      host: imap.host, port: imap.port, secure: imap.secure,
      ...(imap.secure ? {} : { doSTARTTLS: this.o.requireTls }),
      auth: { user: imap.user, pass: imap.password }, tls: this.tls(), logger: false, disableAutoIdle: true,
      connectionTimeout: this.ioMs, greetingTimeout: this.ioMs, socketTimeout: 120_000,
    });
    c.on('error', () => undefined);             // a socket error ends in 'close'; never an unhandled 'error' event
    return c;
  }
  private loginsLastHour(): number {
    const now = this.o.clock.monotonicMs();
    this.logins = this.logins.filter((t) => now - t < HOUR_MS);
    return this.logins.length;
  }
  private schedule(ms: number): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = setTimeout(() => { this.timer = null; void this.connect(); }, ms);
    this.timer.unref();
  }
  private backoff(): void {
    this.status = 'backoff';
    const ms = PROBE_RECONNECT_LADDER_MS[Math.min(this.attempt, PROBE_RECONNECT_LADDER_MS.length - 1)] ?? 300_000;
    this.attempt += 1;
    this.schedule(ms);
  }

  start(): void {
    if (this.running) return;
    this.running = true;
    this.schedule(0);
  }

  async stop(): Promise<void> {
    this.running = false;
    if (this.timer !== null) { clearTimeout(this.timer); this.timer = null; }
    const c = this.imap;
    this.imap = null;
    this.status = 'down';
    if (c !== null) await within(c.logout(), this.ioMs).catch(() => c.close());
  }

  private async connect(): Promise<void> {
    if (!this.running) return;
    if (this.loginsLastHour() >= PROBE_MAX_LOGINS_PER_HOUR) {
      this.status = 'backoff';
      const oldest = this.logins[0] ?? this.o.clock.monotonicMs();
      this.schedule(Math.max(1_000, HOUR_MS - (this.o.clock.monotonicMs() - oldest)));
      return;
    }
    this.status = 'connecting';
    const c = this.newImap();
    this.logins.push(this.o.clock.monotonicMs());
    try {
      await c.connect();
      if (!this.running) { await within(c.logout(), this.ioMs).catch(() => c.close()); return; }
      this.imap = c;
      this.status = 'connected';
      this.attempt = 0;
      this.lastNoopOk = this.o.clock.wallNow();
      c.on('close', () => this.lost(c));
      const list = await within(c.list(), this.ioMs).catch(() => []);
      this.folders = {
        junk: list.find((f) => f.specialUse === '\\Junk')?.path ?? null,
        sent: list.find((f) => f.specialUse === '\\Sent')?.path ?? null,
      };
      this.noopLater(c);
    } catch (e) {
      c.close();
      this.o.warn?.('probe mailbox IMAP connection failed', { errorCode: mailErrorCode(e) });
      if (this.running) this.backoff();
    }
  }

  private lost(c: ImapFlow): void {
    if (this.imap !== c) return;
    this.imap = null;
    if (this.running) this.backoff(); else this.status = 'down';
  }

  private noopLater(c: ImapFlow): void {
    const t = setTimeout(() => {
      if (this.imap !== c) return;
      within(c.noop(), this.ioMs).then(
        () => { this.lastNoopOk = this.o.clock.wallNow(); this.noopLater(c); },
        () => { c.close(); },                   // 'close' → lost() → the ladder
      );
    }, this.o.noopMs ?? PROBE_IMAP_NOOP_MS);
    t.unref();
  }

  session(): { state: 'connected' | 'connecting' | 'backoff' | 'down'; lastNoopOkAt: Date | null; loginsLastHour: number } {
    return { state: this.status, lastNoopOkAt: this.lastNoopOk, loginsLastHour: this.loginsLastHour() };
  }

  async send(input: { messageId: string; from: string; to: string; subject: string; text: string; headers: Readonly<Record<string, string>>; inReplyTo: string | null; references: readonly string[] }): Promise<Result<{ acceptedAt: Date }, AppError>> {
    const t = this.smtp();
    const mail: Mail.Options = { messageId: `<${input.messageId}>`, from: input.from, to: input.to, subject: input.subject, text: input.text, headers: { ...input.headers } };
    if (input.inReplyTo !== null) mail.inReplyTo = `<${input.inReplyTo}>`;
    if (input.references.length > 0) mail.references = input.references.map((r) => `<${r}>`);
    try {
      await within(t.sendMail(mail), this.ioMs * 3);
      return ok({ acceptedAt: this.o.clock.wallNow() });
    } catch (e) {
      return err(failure(mailErrorCode(e), 'probe submission refused'));
    } finally {
      t.close();
    }
  }

  private async inFolder<T>(path: string, fn: (c: ImapFlow) => Promise<T>): Promise<Result<T, AppError>> {
    const c = this.imap;
    if (c === null || !c.usable) return err(notConnected());
    let lock: MailboxLockObject;
    try {
      lock = await within(c.getMailboxLock(path, { readOnly: true }), this.ioMs);
    } catch (e) {
      return err(failure(mailErrorCode(e), 'probe mailbox folder not readable'));
    }
    try {
      return ok(await within(fn(c), this.ioMs * 3));
    } catch (e) {
      return err(failure(mailErrorCode(e), 'probe mailbox read failed'));
    } finally {
      lock.release();
    }
  }

  private async candidates(c: ImapFlow): Promise<Candidate[]> {
    const found = await c.search({ since: new Date(this.o.clock.wallNow().getTime() - SEARCH_LOOKBACK_MS) }, { uid: true });
    const uids = (Array.isArray(found) ? found : []).slice(-MAX_CANDIDATES);
    if (uids.length === 0) return [];
    const out: Candidate[] = [];
    for await (const m of c.fetch(uids, { uid: true, envelope: true, internalDate: true, bodyStructure: true, headers: FETCHED_HEADERS }, { uid: true })) {
      out.push({
        uid: m.uid, headers: parseHeaderBlock(m.headers?.toString('utf8') ?? ''), envelopeId: m.envelope?.messageId ?? null,
        internalDate: m.internalDate === undefined ? this.o.clock.wallNow() : new Date(m.internalDate), structure: m.bodyStructure,
      });
    }
    return out;
  }

  async findSentMessageId(input: { runId: string; turn: number }): Promise<Result<string | null, AppError>> {
    if (this.imap === null) return err(notConnected());
    const sent = this.folders.sent;
    if (sent === null) return ok(null);
    return this.inFolder(sent, async (c) => {
      const hit = (await this.candidates(c)).filter((m) => probeHeaderMatches(m.headers.get(PROBE_HEADER.toLowerCase()), input.runId, input.turn)).pop();
      return hit === undefined ? null : (bareIds(hit.headers.get('message-id') ?? hit.envelopeId)[0] ?? null);
    });
  }

  async findReply(input: { runId: string; turn: number }): Promise<Result<{ found: false } | { found: true; folder: 'INBOX' | 'JUNK'; messageId: string; inReplyTo: string | null; references: string[]; text: string; receivedAt: Date }, AppError>> {
    if (this.imap === null) return err(notConnected());
    const folders: Array<{ label: 'INBOX' | 'JUNK'; path: string }> = [{ label: 'INBOX', path: 'INBOX' }];
    if (this.folders.junk !== null) folders.push({ label: 'JUNK', path: this.folders.junk });
    for (const f of folders) {
      const r = await this.inFolder(f.path, async (c) => {
        const hit = (await this.candidates(c)).filter((m) => echoMatches(m.headers.get(PROBE_ECHO_HEADER.toLowerCase()), input.runId, input.turn)).pop();
        if (hit === undefined) return null;
        const part = hit.structure === undefined ? '1' : (firstTextPart(hit.structure) ?? '1');
        const { content } = await c.download(String(hit.uid), part, { uid: true, maxBytes: 65_536 });
        return { hit, text: await readAll(content) };
      });
      if (!r.ok) return r;
      if (r.value !== null) {
        const { hit, text } = r.value;
        return ok({
          found: true as const, folder: f.label, messageId: bareIds(hit.headers.get('message-id') ?? hit.envelopeId)[0] ?? '',
          inReplyTo: bareIds(hit.headers.get('in-reply-to'))[0] ?? null, references: bareIds(hit.headers.get('references')), text, receivedAt: hit.internalDate,
        });
      }
    }
    return ok({ found: false as const });
  }

  async verifyLogin(): Promise<Result<void, AppError>> {
    const t = this.smtp();
    try {
      await within(t.verify(), this.ioMs);
    } catch (e) {
      return err(failure(mailErrorCode(e), 'probe SMTP login failed'));
    } finally {
      t.close();
    }
    const c = this.newImap();
    this.logins.push(this.o.clock.monotonicMs());
    try {
      await within(c.connect(), this.ioMs * 2);
      await within(c.logout(), this.ioMs).catch(() => c.close());
      return ok(undefined);
    } catch (e) {
      c.close();
      return err(failure(mailErrorCode(e), 'probe IMAP login failed'));
    }
  }
}

export class ImapProbeMailClientFactory implements ProbeMailClientFactory {
  constructor(private readonly o: ProbeClientOptions) {}
  create(secret: ProbeMailboxSecret): ImapProbeMailClient { return new ImapProbeMailClient(secret, this.o); }
}
```

- [ ] **Step 4: Run them and see them pass**

```bash
pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/adapters/outbound/mail-client test/arch
pnpm --filter @jeeta/monitor exec jest --config jest.contract.config.cjs --runInBand test/contracts/probe-mail.client.contract.spec.ts
pnpm --filter @jeeta/monitor exec tsc -p tsconfig.json --noEmit
```

Expected: PASS — the header suite (5 tests, the error classifier included) and the architecture suite (imapflow and nodemailer only under `mail-client/`); the contract suite, 3 tests, in about 20 s after the GreenMail pull (`sends a probe mail that looks human …`, `holds one session, finds the echoed reply …`, `verifyLogin: … TLS, never sent in clear`); the type-check exits 0. The contract suite's TLS case was run in a scratch copy on 2026-10-03 against `greenmail/standalone:2.1.0` with nodemailer 8.0.11 and imapflow 2.0.0: the self-signed SMTPS port and the plain port without STARTTLS both answer `TLS` (the plain port's refusal carries `responseCode: 500`, which is why `mailErrorCode` checks TLS before the SMTP code). If a TLS case reports anything else, print the raw error once (`console.log(e)` in a scratch copy, never committed): the classifier must learn that shape, not the test.

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/adapters/outbound/mail-client/mail-headers.ts services/monitor/src/adapters/outbound/mail-client/mail-headers.spec.ts services/monitor/src/adapters/outbound/mail-client/probe-mail.client.ts services/monitor/test/contracts/probe-mail.client.contract.spec.ts
git commit -m "feat(v2-monitor): add the probe mailbox client with one held IMAP session and verified TLS"
```

---

### Task 3: The marker signer, the key generator, the key distributor and the ledger reader

Spec §7.2 "Prob işareti" (HMAC with a key only monitor and mail hold), §7.6 (`probe_secrets`), §8.4 step 1 (the on-wire Message-ID as the business recorded it); contracts §4.6 (`encodeMailProbeHeader`, `encodeImProbeToken`), §6.6(e) `ProbeMarkerSigner`, `MarkerKeyDistributor`, `MailLedgerReader`, D207 (32 random bytes, kid `pmk-<YYYYMMDD>-<6 hex>`, key `pmk:<activeKid>`, actor `monitor:probe-keys`), D236 (the ledger read runs as actor `{kind: 'probe', id: <runId>}`). The codec of `@jeeta/contracts/probe-marker` is imported only under `adapters/outbound/crypto/` (architecture rule 5, Task 1).

**Files:**
- Create: `v2/services/monitor/src/adapters/outbound/crypto/probe-marker.adapter.ts`, `v2/services/monitor/src/adapters/outbound/bus/probe-ports.adapter.ts`
- Test: `v2/services/monitor/src/adapters/outbound/crypto/probe-marker.adapter.spec.ts`, `v2/services/monitor/src/adapters/outbound/bus/probe-ports.adapter.spec.ts`

**Interfaces:**
- Consumes: `ProbeMarkerSigner`, `MarkerKeyGenerator`, `MarkerKeyDistributor`, `MailLedgerReader` (Task 1); `encodeMailProbeHeader(k: ProbeKey, m: ProbeMarker, tsSec: number, p: ProbeParties): string`, `encodeImProbeToken(k, runId, depth, p): string`, `checkMailProbe(keys, facts): MailProbeVerdict` from `@jeeta/contracts/probe-marker` (plan 01a, contracts §4.6); `ProbeMarkerKeyRingSchema`, `type ProbeMarkerKeyRing`, `type InboundItemView` from `@jeeta/contracts`; `type CommandBus`, `type CallContext`, `InMemoryBus`, `InMemoryBusNetwork` from `@jeeta/bus`; `BusCommandClient` from `@jeeta/bus-nats` (tests); `FakeClock`, `SequenceIdGenerator`, `type IdGenerator`, `type Result`, `ok`, `err`, `domainError` from `@jeeta/kernel`.
- Produces: `class ContractProbeMarkerSigner implements ProbeMarkerSigner { constructor(ring: () => ProbeMarkerKeyRing | null) }`, `class NodeMarkerKeyGenerator implements MarkerKeyGenerator`; `PROBE_KEYS_ACTOR` (`{ kind: 'system', id: 'monitor:probe-keys' }`), `class BusMarkerKeyDistributor implements MarkerKeyDistributor { constructor(bus: CommandBus, ids: IdGenerator) }`, `class BusMailLedgerReader implements MailLedgerReader { constructor(bus: CommandBus, ids: IdGenerator) }`.

- [ ] **Step 1: Write the failing tests**

`v2/services/monitor/src/adapters/outbound/crypto/probe-marker.adapter.spec.ts`:

```ts
import { ProbeMarkerKeyRingSchema } from '@jeeta/contracts';
import { checkMailProbe } from '@jeeta/contracts/probe-marker';
import { ContractProbeMarkerSigner, NodeMarkerKeyGenerator } from './probe-marker.adapter';

const RUN = '0192d000-0000-7000-8000-00000000e001';
const AT = new Date('2026-10-02T09:30:00.000Z');

describe('probe marker adapters (contracts §4.6, D207)', () => {
  it('generates a ring the contract accepts: pmk-<day>-<6 hex>, 32 random bytes, a new key every time', () => {
    const g = new NodeMarkerKeyGenerator();
    const a = g.generate(AT);
    const b = g.generate(AT);
    expect(ProbeMarkerKeyRingSchema.safeParse(a).success).toBe(true);
    expect(a.activeKid).toMatch(/^pmk-20261002-[0-9a-f]{6}$/);
    expect(a.keys).toHaveLength(1);
    expect(Buffer.from(a.keys[0]?.keyBase64 ?? '', 'base64')).toHaveLength(32);
    expect(a.keys[0]?.keyBase64).not.toBe(b.keys[0]?.keyBase64);
  });
  it('signs a header mail can verify with the same ring (and with no other key)', () => {
    const ring = new NodeMarkerKeyGenerator().generate(AT);
    const signer = new ContractProbeMarkerSigner(() => ring);
    const tsSec = Math.floor(AT.getTime() / 1000);
    const parties = { from: 'probe@example.org', to: 'business@example.com' };
    const header = signer.mailHeader({ runId: RUN, turn: 2, depth: 'full' }, tsSec, parties);
    expect(header.ok).toBe(true);
    const keys = ring.keys.map((k) => ({ kid: k.kid, key: new Uint8Array(Buffer.from(k.keyBase64, 'base64')) }));
    const facts = { header: header.ok ? header.value : null, parties, receivedAtMs: AT.getTime() + 5_000, probeAddress: 'probe@example.org', dkimOrDmarcPass: true };
    expect(checkMailProbe(keys, facts)).toEqual({ ok: true, marker: { runId: RUN, turn: 2, depth: 'full' }, tsSec });
    const other = new NodeMarkerKeyGenerator().generate(AT).keys.map((k) => ({ kid: ring.activeKid, key: new Uint8Array(Buffer.from(k.keyBase64, 'base64')) }));
    expect(checkMailProbe(other, facts)).toEqual({ ok: false, reason: 'BAD_SIGNATURE' });
  });
  it('without a delivered ring it refuses to sign', () => {
    const signer = new ContractProbeMarkerSigner(() => null);
    expect(signer.mailHeader({ runId: RUN, turn: 1, depth: 'transport' }, 1, { from: 'a@example.org', to: 'b@example.com' })).toMatchObject({ ok: false, error: { code: 'COMMON_INTERNAL' } });
    expect(signer.imToken(RUN, 'transport', '+905000000001', '+905000000002').ok).toBe(false);
  });
});
```

`v2/services/monitor/src/adapters/outbound/bus/probe-ports.adapter.spec.ts`:

```ts
import { InMemoryBus, InMemoryBusNetwork } from '@jeeta/bus';
import { BusCommandClient } from '@jeeta/bus-nats';
import type { InboundItemView, ProbeMarkerKeyRing } from '@jeeta/contracts';
import { FakeClock, SequenceIdGenerator } from '@jeeta/kernel';
import { BusMailLedgerReader, BusMarkerKeyDistributor } from './probe-ports.adapter';

const T = '01900000-0000-7000-8000-000000000001';
const RUN = '0192d000-0000-7000-8000-00000000e001';
const RING: ProbeMarkerKeyRing = { activeKid: 'pmk-20261002-abcdef', keys: [{ kid: 'pmk-20261002-abcdef', keyBase64: `${'A'.repeat(43)}=` }] };

const item = (turn: number, messageId: string): InboundItemView => ({
  direction: 'inbound', id: `0192d000-0000-7000-8000-0000000001${String(turn).padStart(2, '0')}`, mailboxId: '0192d000-0000-7000-8000-0000000000b1',
  folder: 'INBOX', itemKey: `1:${turn}`, dedupKey: `d${turn}`, messageId, syncMode: 'CONTINUE', source: 'imap-idle', state: 'FORWARDED',
  reason: null, reasonDetail: null, duplicateOfItemId: null, duplicateOfTurnId: null, kind: null, authVerdict: null, automationCode: null,
  firstContact: null, errorCount: 0, lastError: null, fromAddress: 'probe@example.org', fromName: null, subject: 'Jeeta bağlantı denemesi',
  receivedAt: '2026-10-02T00:00:05.000Z', probeRunId: RUN, probeTurn: turn, turnId: null, conversationId: null, republishCount: 0,
  forwardedAt: null, ingestedAt: null, createdAt: '2026-10-02T00:00:05.000Z', updatedAt: '2026-10-02T00:00:05.000Z',
});

function world() {
  const clock = new FakeClock();
  const ids = new SequenceIdGenerator(clock);
  const network = new InMemoryBusNetwork();
  const monitor = new InMemoryBus({ service: 'monitor', tenantId: T, clock, scheduler: clock, network });
  const mail = new InMemoryBus({ service: 'mail', tenantId: T, clock, scheduler: clock, network });
  return { clock, ids, mail, commands: new BusCommandClient(monitor, { tenantId: T, ids, clock, sleeper: clock }) };
}

describe('probe bus adapters', () => {
  it('delivers the ring as monitor:probe-keys with the key pmk:<activeKid> (D207)', async () => {
    const w = world();
    const seen: Array<{ key: string | null; actor: unknown; ring: ProbeMarkerKeyRing }> = [];
    await w.mail.handle('v2.mail.cmd.set-probe-marker-keys', (req) => {
      seen.push({ key: req.idempotencyKey, actor: req.actor, ring: req.data.ring });
      return Promise.resolve({ ok: true as const, value: { activeKid: req.data.ring.activeKid, storedKids: [req.data.ring.activeKid] } });
    });
    expect(await new BusMarkerKeyDistributor(w.commands, w.ids).deliver(RING)).toEqual({ ok: true, value: { activeKid: 'pmk-20261002-abcdef' } });
    expect(seen).toEqual([{ key: 'pmk:pmk-20261002-abcdef', actor: { kind: 'system', id: 'monitor:probe-keys' }, ring: RING }]);
  });
  it('reads the inbound ledger as the probe actor and matches the turn client-side (D236)', async () => {
    const w = world();
    const actors: unknown[] = [];
    await w.mail.handle('v2.mail.q.ledger', (req) => {
      actors.push(req.actor);
      expect(req.data).toMatchObject({ direction: 'inbound', probeRunId: RUN });
      return Promise.resolve({ ok: true as const, value: { items: [item(1, 'run-x-1@example.org')], nextCursor: null } });
    });
    const ledger = new BusMailLedgerReader(w.commands, w.ids);
    expect(await ledger.probeInbound(RUN, 1)).toEqual({ ok: true, value: { seen: true, messageId: 'run-x-1@example.org', receivedAt: new Date('2026-10-02T00:00:05.000Z') } });
    expect(await ledger.probeInbound(RUN, 2)).toEqual({ ok: true, value: { seen: false } });
    expect(actors).toEqual([{ kind: 'probe', id: RUN }, { kind: 'probe', id: RUN }]);
  });
  it('a mail service that does not answer is an error, never "not seen"', async () => {
    const w = world();
    const r = await new BusMailLedgerReader(w.commands, w.ids).probeInbound(RUN, 1);
    expect(r).toMatchObject({ ok: false, error: { code: 'BUS_UNAVAILABLE' } });
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/adapters/outbound/crypto/probe-marker.adapter.spec.ts src/adapters/outbound/bus/probe-ports.adapter.spec.ts`
Expected: FAIL with `Cannot find module './probe-marker.adapter'` and `Cannot find module './probe-ports.adapter'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/adapters/outbound/crypto/probe-marker.adapter.ts`:

```ts
import { randomBytes } from 'node:crypto';
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { AppError, ProbeDepth, ProbeMarker, ProbeMarkerKeyRing } from '@jeeta/contracts';
import { encodeImProbeToken, encodeMailProbeHeader, type ProbeKey } from '@jeeta/contracts/probe-marker';
import type { MarkerKeyGenerator, ProbeMarkerSigner } from '../../../application/ports/probe-marker.port';

/** Signs with the ACTIVE key of the ring the monitor holds in memory (probe_secrets PROBE_MARKER_KEY, opened at start). */
export class ContractProbeMarkerSigner implements ProbeMarkerSigner {
  constructor(private readonly ring: () => ProbeMarkerKeyRing | null) {}

  private activeKey(): Result<ProbeKey, AppError> {
    const ring = this.ring();
    const entry = ring?.keys.find((k) => k.kid === ring.activeKid);
    if (ring === null || entry === undefined) return err(domainError('COMMON_INTERNAL', 'no probe marker key in memory'));
    return ok({ kid: entry.kid, key: new Uint8Array(Buffer.from(entry.keyBase64, 'base64')) });
  }

  mailHeader(marker: ProbeMarker, tsSec: number, ctx: { from: string; to: string }): Result<string, AppError> {
    const k = this.activeKey();
    return k.ok ? ok(encodeMailProbeHeader(k.value, marker, tsSec, { from: ctx.from.toLowerCase(), to: ctx.to.toLowerCase() })) : k;
  }

  imToken(runId: string, depth: ProbeDepth, fromIdentity: string, toIdentity: string): Result<string, AppError> {
    const k = this.activeKey();
    return k.ok ? ok(encodeImProbeToken(k.value, runId, depth, { from: fromIdentity.toLowerCase(), to: toIdentity.toLowerCase() })) : k;
  }
}

/** D207: 32 random bytes, kid `pmk-<YYYYMMDD>-<6 hex>` (UTC day of generation). */
export class NodeMarkerKeyGenerator implements MarkerKeyGenerator {
  generate(at: Date): ProbeMarkerKeyRing {
    const kid = `pmk-${at.toISOString().slice(0, 10).replace(/-/g, '')}-${randomBytes(3).toString('hex')}`;
    return { activeKid: kid, keys: [{ kid, keyBase64: randomBytes(32).toString('base64') }] };
  }
}
```

`v2/services/monitor/src/adapters/outbound/bus/probe-ports.adapter.ts`:

```ts
import type { CallContext, CommandBus } from '@jeeta/bus';
import { ok, type IdGenerator, type Result } from '@jeeta/kernel';
import type { Actor, AppError, ProbeMarkerKeyRing } from '@jeeta/contracts';
import type { MailLedgerReader } from '../../../application/ports/mail-ledger.port';
import type { MarkerKeyDistributor } from '../../../application/ports/marker-key-distributor.port';

export const PROBE_KEYS_ACTOR: Actor = { kind: 'system', id: 'monitor:probe-keys' };
const ctx = (ids: IdGenerator, actor: Actor, idempotencyKey: string | null): CallContext => ({ correlationId: ids.next(), causationId: null, actor, idempotencyKey });

/** v2.mail.cmd.set-probe-marker-keys (D6, D207): the same ring again is a no-op on mail's side ('stored'). */
export class BusMarkerKeyDistributor implements MarkerKeyDistributor {
  constructor(private readonly bus: CommandBus, private readonly ids: IdGenerator) {}

  async deliver(ring: ProbeMarkerKeyRing): Promise<Result<{ activeKid: string }, AppError>> {
    const r = await this.bus.send('v2.mail.cmd.set-probe-marker-keys', { ring }, ctx(this.ids, PROBE_KEYS_ACTOR, `pmk:${ring.activeKid}`));
    return r.ok ? ok({ activeKid: r.value.activeKid }) : r;
  }
}

/** v2.mail.q.ledger {direction: 'inbound', probeRunId} as actor {kind: 'probe', id: runId} (D236); the turn is matched here. */
export class BusMailLedgerReader implements MailLedgerReader {
  constructor(private readonly bus: CommandBus, private readonly ids: IdGenerator) {}

  async probeInbound(runId: string, turn: number): Promise<Result<{ seen: false } | { seen: true; messageId: string | null; receivedAt: Date }, AppError>> {
    const r = await this.bus.send('v2.mail.q.ledger', {
      direction: 'inbound', mailboxId: null, turnId: null, conversationId: null, probeRunId: runId, state: null, cursor: null, limit: 50,
    }, ctx(this.ids, { kind: 'probe', id: runId }, null));
    if (!r.ok) return r;
    const hit = r.value.items.find((i) => i.direction === 'inbound' && i.probeTurn === turn);
    if (hit === undefined || hit.direction !== 'inbound') return ok({ seen: false as const });
    return ok({ seen: true as const, messageId: hit.messageId, receivedAt: new Date(hit.receivedAt) });
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/adapters/outbound/crypto src/adapters/outbound/bus test/arch`
Expected: PASS — 3 + 3 new tests, the earlier adapter suites and the architecture suite (the codec now has its one import site).

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/adapters/outbound/crypto/probe-marker.adapter.ts services/monitor/src/adapters/outbound/crypto/probe-marker.adapter.spec.ts services/monitor/src/adapters/outbound/bus/probe-ports.adapter.ts services/monitor/src/adapters/outbound/bus/probe-ports.adapter.spec.ts
git commit -m "feat(v2-monitor): sign probe markers, generate and deliver the marker key, read the probe ledger"
```

---

### Task 4: The probe mailbox command and the marker key — `ProbeConfig`, `SetProbeMailboxUseCase`, `EnsureProbeMarkerKeyUseCase`

Spec §7.2 (the probe mailbox credential lives only in the monitor; the marker key only in monitor and mail), §7.6 (`probe_secrets`; "Bağımsızlık kuralı"), §12.2 (another provider than the business mailbox), §10.2 (sealed); contracts §6.6(c) `set-probe-mailbox` (+ E3: the order of its rules), §6.6(h) "Probe marker key", D207, D208, `MONITOR_AUDIT_ACTIONS` (`PROBE_MAILBOX_SET`, `PROBE_MARKER_KEY_CREATED`). `ProbeConfig` is the in-memory home of the opened secrets: the probe mailbox, its live client, the marker ring — and it keeps plan 03's `state.probeMailbox` (the `ProbeMailboxView` of `q.alert-channels`) current. Nothing secret reaches `state.json`, an audit row or a log line.

A probe mailbox whose login failed is stored (contracts: "store either way") but gets no IMAP session: an unverified password retried every ladder step would lock the account at the provider. The marker key is generated once (no rotation in this plan, see Task 20) and delivered until mail acknowledges; `EnsureProbeMarkerKeyUseCase` also opens the stored probe mailbox at start (and after a database outage), so one ticker (`monitor.probe-keys`, 60 s, Task 6) covers both.

**Files:**
- Create: `v2/services/monitor/src/application/probe-config.ts`, `v2/services/monitor/src/application/use-cases/set-probe-mailbox.use-case.ts`, `v2/services/monitor/src/application/use-cases/ensure-probe-marker-key.use-case.ts`
- Modify: `docs/v2/contracts.md` (§6.6(c) `set-probe-mailbox` rules: E3)
- Test: `v2/services/monitor/src/application/use-cases/probe-mailbox.use-case.spec.ts`

**Interfaces:**
- Consumes: Task 1 ports and fakes; plan 03 — `MonitorState` (`state.probeMailbox`, `state.targets.email`, `dbUp()`), `MonitorConfigStore` (`probeSecret(tenantId, kind)`, `putProbeSecret(tx | null, tenantId, s)`), `ProbeSecretRecord`, `SecretSealer` (`seal(plain, { tenantId, table: 'probe_secrets', rowId })`, `open(sealed, aad)`), `ProbeTargets.email()`, `inCommandTx(uow, ctx, fn)`, `type CommandContext` (`v2/services/monitor/src/application/use-case-context.ts`), test helpers `makeHarness()`, `TEST_TENANT`, `check()` (`test/fakes/monitor-harness.ts`), `InMemoryMonitorConfigStore` (`test/fakes/history.fake.ts`), `FakeSealer`, `FakeProbeTargets` (`test/fakes/world.fake.ts`); `InMemoryUnitOfWork`, `InMemoryAuditLog`, `type AuditLog`, `type UnitOfWork` from `@jeeta/persistence`; `ProbeMailboxSecretSchema`, `ProbeMarkerKeyRingSchema`, `type RpcRequest`, `type RpcResponse` from `@jeeta/contracts`.
- Produces: `class ProbeConfig { constructor(d: { state: MonitorState; factory: ProbeMailClientFactory }); mailbox(); ring(); client(): ManagedProbeMailClient | null; loadedMailbox: boolean; setMailbox(record, secret): Promise<void>; noMailbox(): void; unreadableMailbox(record): void; setRing(record, ring): void; stop(): Promise<void> }`; `maskAddress(address: string): string`; `class SetProbeMailboxUseCase { execute(req, ctx): Promise<Result<RpcResponse<'v2.monitor.cmd.set-probe-mailbox'>, AppError>> }`; `type EnsureOutcome = 'NO_DB' | 'PENDING' | 'DELIVERED' | 'READY'`, `class EnsureProbeMarkerKeyUseCase { execute(): Promise<EnsureOutcome> }`.

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/application/use-cases/probe-mailbox.use-case.spec.ts`:

```ts
import { InMemoryAuditLog, InMemoryUnitOfWork } from '@jeeta/persistence';
import { BUSINESS_ADDRESS, FakeMarkerKeyDistributor, FakeMarkerKeyGenerator, FakeProbeMailClientFactory, PROBE_ADDRESS, probeSecret } from '../../../test/fakes/email-probe.fake';
import { InMemoryMonitorConfigStore } from '../../../test/fakes/history.fake';
import { TEST_TENANT, check, makeHarness } from '../../../test/fakes/monitor-harness';
import { FakeProbeTargets, FakeSealer } from '../../../test/fakes/world.fake';
import { ProbeConfig } from '../probe-config';
import type { CommandContext } from '../use-case-context';
import { EnsureProbeMarkerKeyUseCase } from './ensure-probe-marker-key.use-case';
import { SetProbeMailboxUseCase, maskAddress } from './set-probe-mailbox.use-case';

const OPERATOR = { kind: 'operator' as const, id: '0192d000-0000-7000-8000-00000000aaaa', stepUpAt: 0 };
let n = 0;
const ctx = (key?: string): CommandContext => {
  n += 1;
  const k = key ?? `k-${n}`;
  return { tenantId: TEST_TENANT, actor: OPERATOR, correlationId: '0192d000-0000-7000-8000-00000000cccc', causationId: null, idempotencyKey: k,
    command: { subject: 'v2.monitor.cmd.set-probe-mailbox', idempotencyKey: k, requestHash: `h-${k}` }, stepUpAt: 1_790_000_000 };
};

async function setup() {
  const h = makeHarness();
  await h.seconds(2);
  const store = new InMemoryMonitorConfigStore();
  const sealer = new FakeSealer();
  const factory = new FakeProbeMailClientFactory();
  const targets = new FakeProbeTargets();
  const config = new ProbeConfig({ state: h.state, factory });
  const audit = new InMemoryAuditLog();
  const uow = new InMemoryUnitOfWork();
  const set = new SetProbeMailboxUseCase({ state: h.state, clock: h.clock, ids: h.ids, uow, audit, store, sealer, factory, targets, config });
  const distributor = new FakeMarkerKeyDistributor();
  const ensure = new EnsureProbeMarkerKeyUseCase({
    state: h.state, clock: h.clock, ids: h.ids, uow, audit, store, sealer, generator: new FakeMarkerKeyGenerator(), distributor, config,
    tenantId: TEST_TENANT, warn: () => undefined,
  });
  return { h, store, sealer, factory, targets, config, audit, set, ensure, distributor };
}

describe('set-probe-mailbox (contracts §6.6(c) + E3; D208)', () => {
  it('masks an address without revealing the local part', () => {
    expect(maskAddress('probe@example.org')).toBe('p…e@example.org');
    expect(maskAddress('x@Example.ORG')).toBe('x…@example.org');
  });

  it('refuses an address that is not mail\'s PROBE mailbox, and stores nothing', async () => {
    const s = await setup();
    expect(s.h.state.dbUp()).toBe(true);
    const r = await s.set.execute(probeSecret({ address: 'other@example.org' }), ctx());
    expect(r).toMatchObject({ ok: false, error: { code: 'MONITOR_PROBE_ADDRESS_MISMATCH' } });
    expect(s.store.secrets.size).toBe(0);
    expect(s.factory.created).toHaveLength(0);
  });

  it('refuses a probe mailbox on the business domain or the business SMTP host (spec §12.2)', async () => {
    const s = await setup();
    s.targets.emailResult = { ok: true, value: { business: { mailboxId: '0192d000-0000-7000-8000-0000000000b1', address: BUSINESS_ADDRESS, smtpHost: 'smtp.example.org', aiEnabled: true }, probeAddress: PROBE_ADDRESS } };
    expect(await s.set.execute(probeSecret(), ctx())).toMatchObject({ ok: false, error: { code: 'MONITOR_NOT_INDEPENDENT' } });
    s.targets.emailResult = { ok: true, value: { business: { mailboxId: '0192d000-0000-7000-8000-0000000000b1', address: 'owner@example.org', smtpHost: 'smtp.example.net', aiEnabled: true }, probeAddress: PROBE_ADDRESS } };
    expect(await s.set.execute(probeSecret(), ctx())).toMatchObject({ ok: false, error: { code: 'MONITOR_NOT_INDEPENDENT' } });
  });

  it('a failed login is stored sealed with its code, audited without secrets, and starts no session', async () => {
    const s = await setup();
    s.factory.verifyError = 'IMAP_AUTH';
    const r = await s.set.execute(probeSecret(), ctx());
    expect(r).toEqual({ ok: true, value: { configured: true, masked: 'p…e@example.org', verifiedAt: null, lastErrorCode: 'IMAP_AUTH', markerKeyDeliveredAt: null } });
    const row = s.store.secrets.get('PROBE_MAILBOX');
    expect(row?.sealed).not.toContain('probe-test-password');
    expect(JSON.stringify(s.audit.entries())).not.toContain('probe-test-password');
    expect(s.audit.entries()).toMatchObject([{ action: 'PROBE_MAILBOX_SET', targetKind: 'probe_secret', detail: { verified: false, errorCode: 'IMAP_AUTH', stepUpAt: 1_790_000_000 } }]);
    expect(s.config.client()).toBeNull();
    expect(s.h.state.probeMailbox).toMatchObject({ configured: true, verifiedAt: null, lastErrorCode: 'IMAP_AUTH' });
  });

  it('a verified mailbox gets one live session; a repeat of the same key replays without a second one', async () => {
    const s = await setup();
    const key = '0192d000-0000-7000-8000-00000000dddd';
    const first = await s.set.execute(probeSecret(), ctx(key));
    expect(first).toMatchObject({ ok: true, value: { configured: true, verifiedAt: s.h.clock.wallNowIso(), lastErrorCode: null } });
    const live = s.config.client();
    expect(live).not.toBeNull();
    expect(s.factory.latest()?.starts).toBe(1);
    const again = await s.set.execute(probeSecret(), ctx(key));
    expect(again).toEqual(first);
    expect(s.config.client()).toBe(live);
    expect(s.audit.entries()).toHaveLength(1);
  });

  it('without the database it answers COMMON_DB_UNAVAILABLE before any login', async () => {
    const s = await setup();
    s.h.setOwn((at) => [check('monitor.db', 'down', at), check('monitor.bus', 'up', at), check('monitor.nats', 'up', at), check('monitor.tick', 'up', at)]);
    await s.h.seconds(3);
    expect(s.h.state.dbUp()).toBe(false);
    expect(await s.set.execute(probeSecret(), ctx())).toMatchObject({ ok: false, error: { code: 'COMMON_DB_UNAVAILABLE' } });
    expect(s.factory.created).toHaveLength(0);
  });
});

describe('the probe marker key (contracts §6.6(h), D207)', () => {
  it('generates once, seals it, audits the kid, delivers with retries until mail acknowledges', async () => {
    const s = await setup();
    s.distributor.fail = true;
    expect(await s.ensure.execute()).toBe('PENDING');
    const row = s.store.secrets.get('PROBE_MARKER_KEY');
    expect(row).toMatchObject({ kind: 'PROBE_MARKER_KEY', masked: 'pmk-20261002-000001', deliveredToMailAt: null });
    expect(row?.sealed).not.toContain('AAAAAAAA');
    expect(s.audit.entries()).toMatchObject([{ action: 'PROBE_MARKER_KEY_CREATED', detail: { kid: 'pmk-20261002-000001' } }]);
    expect(s.h.state.probeMailbox.markerKeyDeliveredAt).toBeNull();
    s.distributor.fail = false;
    expect(await s.ensure.execute()).toBe('DELIVERED');
    expect(s.distributor.delivered.map((r) => r.activeKid)).toEqual(['pmk-20261002-000001']);
    expect(s.h.state.probeMailbox.markerKeyDeliveredAt).toBe(s.h.clock.wallNowIso());
    expect(await s.ensure.execute()).toBe('READY');
    expect(s.distributor.delivered).toHaveLength(1);
    expect(s.audit.entries()).toHaveLength(1);
  });

  it('a restart reopens the stored ring and the stored probe mailbox instead of generating new ones', async () => {
    const s = await setup();
    await s.set.execute(probeSecret(), ctx());
    await s.ensure.execute();
    const fresh = new ProbeConfig({ state: s.h.state, factory: s.factory });
    const ensure = new EnsureProbeMarkerKeyUseCase({
      state: s.h.state, clock: s.h.clock, ids: s.h.ids, uow: new InMemoryUnitOfWork(), audit: s.audit, store: s.store, sealer: s.sealer,
      generator: new FakeMarkerKeyGenerator(), distributor: s.distributor, config: fresh, tenantId: TEST_TENANT, warn: () => undefined,
    });
    expect(await ensure.execute()).toBe('READY');
    expect(fresh.ring()?.ring.activeKid).toBe('pmk-20261002-000001');
    expect(fresh.mailbox()?.secret.address).toBe(PROBE_ADDRESS);
    expect(fresh.client()).not.toBeNull();
    expect(s.audit.entries().filter((e) => e.action === 'PROBE_MARKER_KEY_CREATED')).toHaveLength(1);
  });

  it('does nothing without the database', async () => {
    const s = await setup();
    s.h.setOwn((at) => [check('monitor.db', 'down', at), check('monitor.bus', 'up', at), check('monitor.nats', 'up', at), check('monitor.tick', 'up', at)]);
    await s.h.seconds(3);
    expect(await s.ensure.execute()).toBe('NO_DB');
    expect(s.store.secrets.size).toBe(0);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/application/use-cases/probe-mailbox.use-case.spec.ts`
Expected: FAIL with `Cannot find module '../probe-config' from 'src/application/use-cases/probe-mailbox.use-case.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/application/probe-config.ts`:

```ts
import type { ProbeMarkerKeyRing } from '@jeeta/contracts';
import type { MonitorState } from './monitor-state';
import type { ManagedProbeMailClient, ProbeMailClientFactory, ProbeMailboxSecret } from './ports/probe-mail-client.port';
import type { ProbeSecretRecord } from './ports/records';

/**
 * The opened probe secrets in memory (spec §7.6: they exist nowhere else in plaintext) and the live probe mailbox
 * client. Keeps state.probeMailbox — the ProbeMailboxView of q.alert-channels — current.
 */
export class ProbeConfig {
  private mailboxEntry: { record: ProbeSecretRecord; secret: ProbeMailboxSecret } | null = null;
  private ringEntry: { record: ProbeSecretRecord; ring: ProbeMarkerKeyRing } | null = null;
  private live: ManagedProbeMailClient | null = null;
  /** True once the stored PROBE_MAILBOX row was read (or written) since the start. */
  loadedMailbox = false;

  constructor(private readonly d: { state: MonitorState; factory: ProbeMailClientFactory }) {}

  mailbox(): { record: ProbeSecretRecord; secret: ProbeMailboxSecret } | null { return this.mailboxEntry; }
  ring(): { record: ProbeSecretRecord; ring: ProbeMarkerKeyRing } | null { return this.ringEntry; }
  client(): ManagedProbeMailClient | null { return this.live; }

  /** A verified mailbox gets a live session; an unverified one none (a wrong password retried would lock the account). */
  async setMailbox(record: ProbeSecretRecord, secret: ProbeMailboxSecret): Promise<void> {
    const old = this.live;
    this.mailboxEntry = { record, secret };
    this.live = null;
    if (record.verifiedAt !== null) {
      this.live = this.d.factory.create(secret);
      this.live.start();
    }
    this.loadedMailbox = true;
    const v = this.d.state.probeMailbox;
    v.configured = true;
    v.masked = record.masked;
    v.verifiedAt = record.verifiedAt === null ? null : record.verifiedAt.toISOString();
    v.lastErrorCode = record.lastErrorCode;
    if (old !== null) await old.stop();
  }

  noMailbox(): void {
    this.loadedMailbox = true;
    this.d.state.probeMailbox.configured = false;
  }

  /** A stored row the key ring cannot open (a lost or rotated key): shown as configured with an error, no session. */
  unreadableMailbox(record: ProbeSecretRecord): void {
    this.loadedMailbox = true;
    const v = this.d.state.probeMailbox;
    v.configured = true;
    v.masked = record.masked;
    v.verifiedAt = null;
    v.lastErrorCode = 'SECRET_UNREADABLE';
  }

  setRing(record: ProbeSecretRecord, ring: ProbeMarkerKeyRing): void {
    this.ringEntry = { record, ring };
    this.d.state.probeMailbox.markerKeyDeliveredAt = record.deliveredToMailAt === null ? null : record.deliveredToMailAt.toISOString();
  }

  async stop(): Promise<void> {
    const c = this.live;
    this.live = null;
    if (c !== null) await c.stop();
  }
}
```

`v2/services/monitor/src/application/use-cases/set-probe-mailbox.use-case.ts`:

```ts
import { domainError, err, type Clock, type IdGenerator, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import type { AuditLog, UnitOfWork } from '@jeeta/persistence';
import type { MonitorState } from '../monitor-state';
import type { ProbeConfig } from '../probe-config';
import type { MonitorConfigStore } from '../ports/config-store.port';
import type { ProbeMailClientFactory } from '../ports/probe-mail-client.port';
import type { ProbeTargets } from '../ports/probe-targets.port';
import type { ProbeSecretRecord } from '../ports/records';
import type { SecretSealer } from '../ports/secret-sealer.port';
import { inCommandTx, type CommandContext } from '../use-case-context';

type Req = RpcRequest<'v2.monitor.cmd.set-probe-mailbox'>;
type Res = RpcResponse<'v2.monitor.cmd.set-probe-mailbox'>;

const domainOf = (address: string): string => address.slice(address.lastIndexOf('@') + 1).toLowerCase();
const errorCodeOf = (e: AppError): string => (typeof e.details?.['errorCode'] === 'string' ? (e.details['errorCode'] as string) : e.code);
const dbUnavailable = (): AppError => domainError('COMMON_DB_UNAVAILABLE', 'monitor database unavailable', { retriable: true });

/** First and last letter of the local part, then the domain: enough to recognise, not enough to reuse. */
export function maskAddress(address: string): string {
  const at = address.lastIndexOf('@');
  const local = address.slice(0, at);
  const last = local.length > 1 ? local.slice(-1) : '';
  return `${local.slice(0, 1)}…${last}@${address.slice(at + 1).toLowerCase()}`;
}

/**
 * v2.monitor.cmd.set-probe-mailbox (step-up always; contracts §6.6(c), E3): the address must be mail's PROBE
 * mailbox, the provider must differ from the business mailbox's (spec §12.2), then one SMTP AUTH and one IMAP LOGIN,
 * then the credential is sealed and stored either way. state.json is not touched: probe secrets are not in it.
 */
export class SetProbeMailboxUseCase {
  constructor(private readonly d: {
    state: MonitorState; clock: Clock; ids: IdGenerator; uow: UnitOfWork; audit: AuditLog; store: MonitorConfigStore;
    sealer: SecretSealer; factory: ProbeMailClientFactory; targets: ProbeTargets; config: ProbeConfig;
  }) {}

  async execute(req: Req, ctx: CommandContext): Promise<Result<Res, AppError>> {
    if (!this.d.state.dbUp()) return err(dbUnavailable());
    const t = await this.d.targets.email();
    if (!t.ok) return t;
    this.d.state.targets.email = t.value;
    const business = t.value.business;
    if (business === null || t.value.probeAddress === null || t.value.probeAddress.toLowerCase() !== req.address.toLowerCase()) {
      return err(domainError('MONITOR_PROBE_ADDRESS_MISMATCH', 'the probe mailbox must be the PROBE mailbox registered in mail'));
    }
    const sameHost = business.smtpHost !== null && business.smtpHost.toLowerCase() === req.smtp.host.toLowerCase();
    if (sameHost || domainOf(business.address) === domainOf(req.address)) {
      return err(domainError('MONITOR_NOT_INDEPENDENT', 'the probe mailbox must not use the business mailbox provider'));
    }
    const verify = await this.d.factory.create(req).verifyLogin();
    const code = verify.ok ? null : errorCodeOf(verify.error);
    const now = this.d.clock.wallNow();
    let existing: ProbeSecretRecord | null;
    try {
      existing = this.d.config.mailbox()?.record ?? await this.d.store.probeSecret(ctx.tenantId, 'PROBE_MAILBOX');
    } catch {
      return err(dbUnavailable());
    }
    const id = existing?.id ?? this.d.ids.next();
    const record: ProbeSecretRecord = {
      id, kind: 'PROBE_MAILBOX', sealed: this.d.sealer.seal(JSON.stringify(req), { tenantId: ctx.tenantId, table: 'probe_secrets', rowId: id }),
      masked: maskAddress(req.address), verifiedAt: verify.ok ? now : null, lastErrorCode: code, deliveredToMailAt: null, updatedBy: ctx.actor, updatedAt: now,
    };
    let ran = false;
    const result = await inCommandTx(this.d.uow, ctx, async (tx): Promise<Res> => {
      ran = true;
      await this.d.store.putProbeSecret(tx, ctx.tenantId, record);
      await this.d.audit.append(tx, {
        id: this.d.ids.next(), tenantId: ctx.tenantId, at: now, actor: ctx.actor, action: 'PROBE_MAILBOX_SET', targetKind: 'probe_secret',
        targetId: id, correlationId: ctx.correlationId, detail: { verified: verify.ok, errorCode: code, stepUpAt: ctx.stepUpAt },
      });
      return {
        configured: true, masked: record.masked, verifiedAt: verify.ok ? now.toISOString() : null, lastErrorCode: code,
        markerKeyDeliveredAt: this.d.state.probeMailbox.markerKeyDeliveredAt,
      };
    });
    if (result.ok && ran) await this.d.config.setMailbox(record, req);
    return result;
  }
}
```

`v2/services/monitor/src/application/use-cases/ensure-probe-marker-key.use-case.ts`:

```ts
import { ProbeMailboxSecretSchema, ProbeMarkerKeyRingSchema, type Actor, type ProbeMarkerKeyRing } from '@jeeta/contracts';
import type { Clock, IdGenerator } from '@jeeta/kernel';
import type { AuditLog, UnitOfWork } from '@jeeta/persistence';
import type { MonitorState } from '../monitor-state';
import type { ProbeConfig } from '../probe-config';
import type { MonitorConfigStore } from '../ports/config-store.port';
import type { MarkerKeyDistributor } from '../ports/marker-key-distributor.port';
import type { MarkerKeyGenerator } from '../ports/probe-marker.port';
import type { ProbeSecretRecord } from '../ports/records';
import type { SecretSealer } from '../ports/secret-sealer.port';
import { inCommandTx } from '../use-case-context';

export type EnsureOutcome = 'NO_DB' | 'PENDING' | 'DELIVERED' | 'READY';
/** D207: the system actor of the key work (also the actor mail sees on set-probe-marker-keys). */
const KEYS_ACTOR: Actor = { kind: 'system', id: 'monitor:probe-keys' };

/**
 * Ticker monitor.probe-keys (60 s, runs at start; contracts §6.6(h) "Probe marker key"): opens the stored probe
 * mailbox once, then makes sure a marker key ring exists (generated once, sealed in probe_secrets) and that mail holds
 * it (v2.mail.cmd.set-probe-marker-keys, retried every 60 s until acknowledged). No EMAIL probe runs before that.
 */
export class EnsureProbeMarkerKeyUseCase {
  constructor(private readonly d: {
    state: MonitorState; clock: Clock; ids: IdGenerator; uow: UnitOfWork; audit: AuditLog; store: MonitorConfigStore;
    sealer: SecretSealer; generator: MarkerKeyGenerator; distributor: MarkerKeyDistributor; config: ProbeConfig; tenantId: string;
    warn: (msg: string, fields?: Record<string, unknown>) => void;
  }) {}

  async execute(): Promise<EnsureOutcome> {
    if (!this.d.state.dbUp()) return 'NO_DB';
    try {
      if (!this.d.config.loadedMailbox) await this.loadMailbox();
      let entry = this.d.config.ring();
      if (entry === null) {
        const stored = await this.d.store.probeSecret(this.d.tenantId, 'PROBE_MARKER_KEY');
        entry = stored === null ? await this.create() : this.open(stored);
        if (entry === null) return 'PENDING';
        this.d.config.setRing(entry.record, entry.ring);
      }
      if (entry.record.deliveredToMailAt !== null) return 'READY';
      const r = await this.d.distributor.deliver(entry.ring);
      if (!r.ok) {
        this.d.warn('probe marker key not delivered to mail; retrying in 60 s', { code: r.error.code });
        return 'PENDING';
      }
      const now = this.d.clock.wallNow();
      const record: ProbeSecretRecord = { ...entry.record, deliveredToMailAt: now, updatedAt: now };
      await this.d.store.putProbeSecret(null, this.d.tenantId, record);
      this.d.config.setRing(record, entry.ring);
      return 'DELIVERED';
    } catch {
      this.d.warn('probe secrets not readable from the database; retrying in 60 s');
      return 'PENDING';
    }
  }

  private async loadMailbox(): Promise<void> {
    const stored = await this.d.store.probeSecret(this.d.tenantId, 'PROBE_MAILBOX');
    if (stored === null) { this.d.config.noMailbox(); return; }
    const plain = this.d.sealer.open(stored.sealed, { tenantId: this.d.tenantId, table: 'probe_secrets', rowId: stored.id });
    const parsed = plain.ok ? ProbeMailboxSecretSchema.safeParse(JSON.parse(plain.value)) : null;
    if (parsed === null || !parsed.success) {
      this.d.warn('the stored probe mailbox cannot be opened with the key ring');
      this.d.config.unreadableMailbox(stored);
      return;
    }
    await this.d.config.setMailbox(stored, parsed.data);
  }

  private open(stored: ProbeSecretRecord): { record: ProbeSecretRecord; ring: ProbeMarkerKeyRing } | null {
    const plain = this.d.sealer.open(stored.sealed, { tenantId: this.d.tenantId, table: 'probe_secrets', rowId: stored.id });
    const parsed = plain.ok ? ProbeMarkerKeyRingSchema.safeParse(JSON.parse(plain.value)) : null;
    if (parsed === null || !parsed.success) {
      this.d.warn('the stored probe marker key cannot be opened with the key ring');
      return null;
    }
    return { record: stored, ring: parsed.data };
  }

  private async create(): Promise<{ record: ProbeSecretRecord; ring: ProbeMarkerKeyRing } | null> {
    const now = this.d.clock.wallNow();
    const ring = this.d.generator.generate(now);
    const id = this.d.ids.next();
    const record: ProbeSecretRecord = {
      id, kind: 'PROBE_MARKER_KEY', sealed: this.d.sealer.seal(JSON.stringify(ring), { tenantId: this.d.tenantId, table: 'probe_secrets', rowId: id }),
      masked: ring.activeKid, verifiedAt: now, lastErrorCode: null, deliveredToMailAt: null, updatedBy: KEYS_ACTOR, updatedAt: now,
    };
    const ctx = { tenantId: this.d.tenantId, actor: KEYS_ACTOR, correlationId: this.d.ids.next(), causationId: null, idempotencyKey: `pmk:${ring.activeKid}`, command: null, stepUpAt: null };
    const r = await inCommandTx(this.d.uow, ctx, async (tx) => {
      await this.d.store.putProbeSecret(tx, this.d.tenantId, record);
      await this.d.audit.append(tx, {
        id: this.d.ids.next(), tenantId: this.d.tenantId, at: now, actor: KEYS_ACTOR, action: 'PROBE_MARKER_KEY_CREATED', targetKind: 'probe_secret',
        targetId: id, correlationId: ctx.correlationId, detail: { kid: ring.activeKid },
      });
    });
    return r.ok ? { record, ring } : null;
  }
}
```

In `docs/v2/contracts.md` §6.6(c), under the "Rules:" list after the `set-alert-channel` / `set-probe-mailbox` verification bullet, add the E3 bullet of this plan's "Contract additions" verbatim.

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/application/use-cases/probe-mailbox.use-case.spec.ts test/arch`
Expected: PASS, 9 tests, and the architecture suite (no `Buffer`, no fake, no adapter import in `application/`).

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/application/probe-config.ts services/monitor/src/application/use-cases/set-probe-mailbox.use-case.ts services/monitor/src/application/use-cases/ensure-probe-marker-key.use-case.ts services/monitor/src/application/use-cases/probe-mailbox.use-case.spec.ts ../docs/v2/contracts.md
git commit -m "feat(v2-monitor): set the probe mailbox and generate and deliver the probe marker key"
```

---

### Task 5: The e-mail probe scenario

Spec §8.4 (the probe acts as a customer; single and three-turn runs; every hop recorded), §9.1 (turn timeout 10 min, 150 s between turns, evidence), §9.6 (failure classes by the furthest hop reached); contracts §6.6(h) "E-mail scenario" steps (1)–(5) and "Failure classes", §4.6 (marker, echo, `probeAckText`, `PROBE_FULL_EXPECTED_TOKEN`). The scenario is driven by plan 03's `RunProbeUseCase`, which owns the run row, the deadline (`turns × 600 s + (turns − 1) × 150 s`) and the abort; a thrown `AbortError` becomes `ABORTED` there, which carries no failure class and no evidence. The abort fires at exactly that deadline, so a turn that waited its full 600 s would lose to it (both timers are due at the same instant and the abort was armed first): every turn therefore stops waiting `RUN_DEADLINE_RESERVE_MS` (30 s) before the run's deadline, and a dead loop ends classified, never `ABORTED`. Every wait goes through the `Sleeper` port with the run's signal, so a stopped monitor never leaves a timer behind.

The per-turn loop polls, in this order and at most every `pollMs` (15 s): our own copy in Sent for the on-wire Message-ID (first 60 s only), mail's ledger for "the business saw it" (until seen), the reply in INBOX and Junk, and the marker-missing signal. A reply ends the wait at once; a `mail.probe-marker-missing` for this run ends it at once as `MARKER_LOST` (the business will never answer a mail it dropped); otherwise the turn times out after 10 min and `classifyProbeFailure` (plan 03) decides from what was learnt. A read that never succeeded in the whole window is the probe's own failure (`PROBE_MAILBOX_UNREADABLE`), never the system's (Review Focus 3).

**Files:**
- Create: `v2/services/monitor/src/application/probes/email-probe.scenario.ts`
- Modify: `docs/v2/contracts.md` (§6.6(h) e-mail scenario step (3): E8)
- Test: `v2/services/monitor/src/application/probes/email-probe.scenario.spec.ts`

**Interfaces:**
- Consumes: Task 1 fakes; Task 4 `ProbeConfig`; plan 03 — `ProbeScenario`, `ProbeRunIo`, `ProbeScenarioResult` (`probe-scenario.port.ts`), `ProbeRunRecord`, `ProbeSecretRecord` (`records.ts`), `classifyProbeFailure(f: ProbeFailureFacts): { failureClass; failureCode }`, `type ProbeFailureFacts` (`v2/services/monitor/src/domain/probes/failure-class.ts`), `makeHarness()`; `PROBE_HEADER`, `PROBE_SUPPRESS_HEADER`, `PROBE_SUPPRESS_VALUE`, `PROBE_MAIL_SUBJECT`, `PROBE_TRANSPORT_TEXT`, `PROBE_FULL_QUESTION_TEXT`, `PROBE_FULL_EXPECTED_TOKEN`, `PROBE_TURN_GAP_MS`, `PROBE_TURN_TIMEOUT_MS`, `probeAckText`, `type ProbeFailureClass`, `type ProbeFailureCode` from `@jeeta/contracts`; `type Clock`, `type Sleeper`, `FakeClock` from `@jeeta/kernel`.
- Produces: `interface EmailProbeTiming { pollMs: number; turnGapMs: number; sentLookupMs: number }`, `EMAIL_PROBE_TIMING`, `RUN_DEADLINE_RESERVE_MS` (30 000), `class EmailProbeScenario implements ProbeScenario { constructor(d: { state; clock; sleeper; config: ProbeConfig; signer: ProbeMarkerSigner; ledger: MailLedgerReader; timing?: Partial<EmailProbeTiming> }) }`.

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/application/probes/email-probe.scenario.spec.ts`:

```ts
import { PROBE_MAIL_SUBJECT, probeAckText, type ProbeDepth } from '@jeeta/contracts';
import type { FakeClock } from '@jeeta/kernel';
import {
  BUSINESS_ADDRESS, FakeMailLedger, FakeProbeMailClient, FakeProbeMailClientFactory, FakeProbeMarkerSigner, PROBE_ADDRESS, RecordingRunIo, probeSecret,
} from '../../../test/fakes/email-probe.fake';
import { makeHarness } from '../../../test/fakes/monitor-harness';
import { ProbeConfig } from '../probe-config';
import type { ProbeRunRecord, ProbeSecretRecord } from '../ports/records';
import { EmailProbeScenario } from './email-probe.scenario';

const RUN = '0192d000-0000-7000-8000-00000000e001';
const SYS = { kind: 'system' as const, id: 'monitor:test' };
const T0 = new Date('2026-10-02T00:00:00.000Z');
const secretRow = (kind: ProbeSecretRecord['kind'], over: Partial<ProbeSecretRecord> = {}): ProbeSecretRecord => ({
  id: kind === 'PROBE_MAILBOX' ? '0192d000-0000-7000-8000-0000000000f1' : '0192d000-0000-7000-8000-0000000000f2', kind, sealed: 's1.x', masked: 'm',
  verifiedAt: T0, lastErrorCode: null, deliveredToMailAt: T0, updatedBy: SYS, updatedAt: T0, ...over,
});
const runOf = (depth: ProbeDepth): ProbeRunRecord => ({
  id: RUN, kind: 'EMAIL', depth, trigger: 'OPERATOR', turns: depth === 'full' ? 3 : 1, state: 'RUNNING', failureClass: null, failureCode: null,
  failureTurn: null, retryOfRunId: null, retryNo: 0, requestedBy: SYS, startedAt: T0, finishedAt: null, totalMs: null,
});

async function setup(opts: { verified?: boolean; delivered?: boolean } = {}) {
  const h = makeHarness();
  h.state.targets.email = { business: { mailboxId: '0192d000-0000-7000-8000-0000000000b1', address: BUSINESS_ADDRESS, smtpHost: 'smtp.example.com', aiEnabled: true }, probeAddress: PROBE_ADDRESS };
  const factory = new FakeProbeMailClientFactory();
  const config = new ProbeConfig({ state: h.state, factory });
  await config.setMailbox(secretRow('PROBE_MAILBOX', { verifiedAt: opts.verified === false ? null : T0 }), probeSecret());
  config.setRing(secretRow('PROBE_MARKER_KEY', { deliveredToMailAt: opts.delivered === false ? null : T0 }), { activeKid: 'pmk-20261002-abcdef', keys: [{ kid: 'pmk-20261002-abcdef', keyBase64: `${'A'.repeat(43)}=` }] });
  const signer = new FakeProbeMarkerSigner();
  const ledger = new FakeMailLedger();
  const scenario = new EmailProbeScenario({ state: h.state, clock: h.clock, sleeper: h.clock, config, signer, ledger });
  const client = (config.client() ?? new FakeProbeMailClient()) as FakeProbeMailClient;
  return { h, config, signer, ledger, scenario, client, io: new RecordingRunIo() };
}

/** Advances the fake clock until the run settles (the scenario waits through the Sleeper port only). */
async function drive<T>(clock: FakeClock, p: Promise<T>, stepMs = 1_000): Promise<T> {
  let done = false;
  void p.then(() => { done = true; }, () => { done = true; });
  for (let t = 0; t < 3_600_000 && !done; t += stepMs) await clock.advance(stepMs);
  return p;
}
/** The business answers every turn correctly: In-Reply-To = the probe mail, References grown by one. */
function businessAnswers(c: FakeProbeMailClient, text: (turn: number) => string, folder: 'INBOX' | 'JUNK' = 'INBOX'): void {
  c.onSend = (mail) => {
    const turn = Number(/-(\d)@/.exec(mail.messageId)?.[1]);
    c.script(RUN, turn, { folder, messageId: `reply-${turn}@example.com`, inReplyTo: mail.messageId, references: [...mail.references, mail.messageId], text: text(turn) });
  };
}

describe('EmailProbeScenario readiness (03-A4)', () => {
  it('is READY only with a verified probe mailbox, a delivered marker key and mail\'s PROBE address equal to it', async () => {
    expect(await (await setup({ verified: false })).scenario.readiness()).toBe('NOT_CONFIGURED');
    expect(await (await setup({ delivered: false })).scenario.readiness()).toBe('NOT_CONFIGURED');
    const s = await setup();
    expect(await s.scenario.readiness()).toBe('READY');
    s.h.state.targets.email = { business: s.h.state.targets.email?.business ?? null, probeAddress: 'someone@example.org' };
    expect(await s.scenario.readiness()).toBe('NOT_CONFIGURED');
  });
});

describe('EmailProbeScenario passes (spec §8.4)', () => {
  it('transport: one human-looking mail, the ack in the same thread, three steps', async () => {
    const s = await setup();
    businessAnswers(s.client, () => `Merhaba.\n${probeAckText(RUN)}`);
    const r = await drive(s.h.clock, s.scenario.run({ run: runOf('transport'), deadlineMs: 600_000 }, s.io, new AbortController().signal));
    expect(r).toEqual({ state: 'PASSED' });
    const [mail] = s.client.sent;
    expect(mail).toMatchObject({
      messageId: `run-${RUN}-1@example.org`, from: PROBE_ADDRESS, to: BUSINESS_ADDRESS, subject: PROBE_MAIL_SUBJECT,
      text: 'Merhaba, bu kısa bir bağlantı denemesidir.', inReplyTo: null, references: [],
    });
    expect(Object.keys(mail?.headers ?? {}).sort()).toEqual(['X-Auto-Response-Suppress', 'X-Jeeta-Probe']);
    expect(mail?.headers['X-Auto-Response-Suppress']).toBe('OOF, AutoReply');
    expect(s.signer.calls[0]).toMatchObject({ marker: { runId: RUN, turn: 1, depth: 'transport' }, ctx: { from: PROBE_ADDRESS, to: BUSINESS_ADDRESS } });
    expect(s.io.steps.map((x) => [x.turn, x.step, x.state, x.detail])).toEqual([
      [1, 'monitor.probe-sent', 'OK', null], [1, 'monitor.probe-reply-seen', 'OK', null], [1, 'monitor.probe-reply-verified', 'OK', null],
    ]);
  });

  it('full: three turns in one thread, 150 s apart, Re: subject, In-Reply-To the last reply, References growing', async () => {
    const s = await setup();
    const sentAt: number[] = [];
    businessAnswers(s.client, () => 'Fener kodumuz mavi-kestane-42.');
    const inner = s.client.onSend;
    s.client.onSend = (m) => { sentAt.push(s.h.clock.monotonicMs()); inner?.(m); };
    const r = await drive(s.h.clock, s.scenario.run({ run: runOf('full'), deadlineMs: 2_100_000 }, s.io, new AbortController().signal));
    expect(r).toEqual({ state: 'PASSED' });
    expect(s.client.sent.map((m) => [m.subject, m.inReplyTo, m.references.length, m.text])).toEqual([
      [PROBE_MAIL_SUBJECT, null, 0, 'Merhaba, işletmenizin fener kodu nedir?'],
      [`Re: ${PROBE_MAIL_SUBJECT}`, 'reply-1@example.com', 2, 'Merhaba, işletmenizin fener kodu nedir?'],
      [`Re: ${PROBE_MAIL_SUBJECT}`, 'reply-2@example.com', 4, 'Merhaba, işletmenizin fener kodu nedir?'],
    ]);
    expect(s.client.sent[1]?.references).toEqual([`run-${RUN}-1@example.org`, 'reply-1@example.com']);
    expect((sentAt[1] ?? 0) - (sentAt[0] ?? 0)).toBeGreaterThanOrEqual(150_000);
    expect(s.io.steps.filter((x) => x.step === 'monitor.probe-reply-verified' && x.state === 'OK').map((x) => x.turn)).toEqual([1, 2, 3]);
  });

  it('a reply in Junk still passes, marked REPLY_IN_JUNK', async () => {
    const s = await setup();
    businessAnswers(s.client, () => probeAckText(RUN), 'JUNK');
    expect(await drive(s.h.clock, s.scenario.run({ run: runOf('transport'), deadlineMs: 600_000 }, s.io, new AbortController().signal))).toEqual({ state: 'PASSED' });
    expect(s.io.steps.at(-1)).toMatchObject({ step: 'monitor.probe-reply-verified', state: 'OK', detail: 'REPLY_IN_JUNK' });
  });

  it('compares In-Reply-To with the on-wire Message-ID when the provider rewrote ours (the Sent copy)', async () => {
    const s = await setup();
    s.client.sentCopy(RUN, 1, 'rewritten-1@mail.example.org');
    s.client.onSend = () => s.client.script(RUN, 1, { folder: 'INBOX', messageId: 'reply-1@example.com', inReplyTo: 'rewritten-1@mail.example.org', references: ['rewritten-1@mail.example.org'], text: probeAckText(RUN) });
    expect(await drive(s.h.clock, s.scenario.run({ run: runOf('transport'), deadlineMs: 600_000 }, s.io, new AbortController().signal))).toEqual({ state: 'PASSED' });
  });
});

describe('EmailProbeScenario failure classes (spec §9.6, Review Focus 2 and 3)', () => {
  const run = async (s: Awaited<ReturnType<typeof setup>>, depth: ProbeDepth = 'transport') =>
    drive(s.h.clock, s.scenario.run({ run: runOf(depth), deadlineMs: 2_100_000 }, s.io, new AbortController().signal));

  it('WRONG_THREAD: the reply answers our own id while the wire carried another', async () => {
    const s = await setup();
    s.client.sentCopy(RUN, 1, 'rewritten-1@mail.example.org');
    businessAnswers(s.client, () => probeAckText(RUN));
    expect(await run(s)).toEqual({ state: 'FAILED', failureClass: 'SYSTEM_SIDE', failureCode: 'WRONG_THREAD', failureTurn: 1 });
    expect(s.io.steps.at(-1)).toMatchObject({ step: 'monitor.probe-reply-verified', state: 'FAILED', detail: 'WRONG_THREAD' });
  });
  it('WRONG_CONTENT: a transport reply without the ack, a full reply without the token', async () => {
    const s = await setup();
    businessAnswers(s.client, () => 'Teşekkürler, size döneceğiz.');
    expect(await run(s)).toMatchObject({ state: 'FAILED', failureClass: 'SYSTEM_SIDE', failureCode: 'WRONG_CONTENT', failureTurn: 1 });
    const f = await setup();
    businessAnswers(f.client, (turn) => (turn === 2 ? 'Bilmiyorum.' : 'Kod: KESTANE-42'));
    expect(await run(f, 'full')).toMatchObject({ state: 'FAILED', failureCode: 'WRONG_CONTENT', failureTurn: 2 });
  });
  it('THREAD_NOT_GROWN: from turn 2 the reply\'s References must grow', async () => {
    const s = await setup();
    s.client.onSend = (mail) => {
      const turn = Number(/-(\d)@/.exec(mail.messageId)?.[1]);
      s.client.script(RUN, turn, { folder: 'INBOX', messageId: `reply-${turn}@example.com`, inReplyTo: mail.messageId, references: [mail.messageId], text: 'KESTANE-42' });
    };
    expect(await run(s, 'full')).toMatchObject({ state: 'FAILED', failureClass: 'SYSTEM_SIDE', failureCode: 'THREAD_NOT_GROWN', failureTurn: 2 });
  });
  it('PROBE_SIDE: a refused submission or no marker key — never counted against the system', async () => {
    const s = await setup();
    s.client.failSend = true;
    expect(await run(s)).toEqual({ state: 'FAILED', failureClass: 'PROBE_SIDE', failureCode: 'PROBE_SEND_FAILED', failureTurn: 1 });
    expect(s.io.steps).toMatchObject([{ step: 'monitor.probe-sent', state: 'FAILED' }]);
    const k = await setup();
    k.signer.fail = true;
    expect(await run(k)).toEqual({ state: 'FAILED', failureClass: 'PROBE_SIDE', failureCode: 'PROBE_INTERNAL', failureTurn: 1 });
  });
  it('PROBE_SIDE: a probe mailbox that could not be read for the whole turn', async () => {
    const s = await setup();
    s.client.failReads = true;
    s.ledger.see(RUN, 1, `run-${RUN}-1@example.org`);
    expect(await run(s)).toEqual({ state: 'FAILED', failureClass: 'PROBE_SIDE', failureCode: 'PROBE_MAILBOX_UNREADABLE', failureTurn: 1 });
  });
  it('MARKER_LOST at once when mail reports the marker missing, without waiting 10 minutes', async () => {
    const s = await setup();
    s.io.markerMissing = true;
    const started = s.h.clock.monotonicMs();
    expect(await run(s)).toEqual({ state: 'FAILED', failureClass: 'MARKER_LOST', failureCode: 'MARKER_MISSING', failureTurn: 1 });
    expect(s.h.clock.monotonicMs() - started).toBeLessThan(60_000);
  });
  it('INBOUND_NOT_SEEN: AMBIGUOUS while the business inbox was healthy, SYSTEM_SIDE otherwise; seen but unanswered is NO_REPLY', async () => {
    const a = await setup();
    a.io.healthy = true;
    expect(await run(a)).toEqual({ state: 'FAILED', failureClass: 'AMBIGUOUS', failureCode: 'INBOUND_NOT_SEEN', failureTurn: 1 });
    expect(a.io.steps.at(-1)).toMatchObject({ step: 'monitor.probe-reply-seen', state: 'MISSING' });
    const b = await setup();
    expect(await run(b)).toEqual({ state: 'FAILED', failureClass: 'SYSTEM_SIDE', failureCode: 'INBOUND_NOT_SEEN', failureTurn: 1 });
    const c = await setup();
    c.ledger.see(RUN, 1, `run-${RUN}-1@example.org`);
    expect(await run(c)).toEqual({ state: 'FAILED', failureClass: 'SYSTEM_SIDE', failureCode: 'NO_REPLY', failureTurn: 1 });
    const d = await setup();
    d.io.hops = [{ correlationId: RUN, hop: 'mail.inbound-received', service: 'mail', at: T0.toISOString(), turnId: null, probeRunId: RUN, probeTurn: 1, sourceAt: null }];
    expect(await run(d)).toMatchObject({ failureClass: 'SYSTEM_SIDE', failureCode: 'NO_REPLY' });
  });
  it('a turn that gets no reply is classified before the run deadline, so RunProbeUseCase\'s abort never turns a dead loop into ABORTED', async () => {
    const s = await setup();
    const ac = new AbortController();
    s.h.clock.setTimeout(() => ac.abort(), 600_000);            // what RunProbeUseCase arms for a one-turn EMAIL run
    const r = await drive(s.h.clock, s.scenario.run({ run: runOf('transport'), deadlineMs: 600_000 }, s.io, ac.signal));
    expect(r).toEqual({ state: 'FAILED', failureClass: 'SYSTEM_SIDE', failureCode: 'INBOUND_NOT_SEEN', failureTurn: 1 });
    expect(ac.signal.aborted).toBe(false);
    expect(s.io.steps.at(-1)).toMatchObject({ step: 'monitor.probe-reply-seen', state: 'MISSING' });
  });
  it('an abort ends the wait with an AbortError (RunProbeUseCase records ABORTED)', async () => {
    const s = await setup();
    const ac = new AbortController();
    const p = s.scenario.run({ run: runOf('transport'), deadlineMs: 600_000 }, s.io, ac.signal);
    await s.h.clock.advance(1_000);
    ac.abort();
    await s.h.clock.advance(15_000);
    await expect(p).rejects.toMatchObject({ name: 'AbortError' });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/application/probes/email-probe.scenario.spec.ts`
Expected: FAIL with `Cannot find module './email-probe.scenario' from 'src/application/probes/email-probe.scenario.spec.ts'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/application/probes/email-probe.scenario.ts`:

```ts
import {
  PROBE_FULL_EXPECTED_TOKEN, PROBE_FULL_QUESTION_TEXT, PROBE_HEADER, PROBE_MAIL_SUBJECT, PROBE_SUPPRESS_HEADER, PROBE_SUPPRESS_VALUE,
  PROBE_TRANSPORT_TEXT, PROBE_TURN_GAP_MS, PROBE_TURN_TIMEOUT_MS, probeAckText, type ProbeFailureClass, type ProbeFailureCode,
} from '@jeeta/contracts';
import type { Clock, Sleeper } from '@jeeta/kernel';
import { classifyProbeFailure } from '../../domain/probes/failure-class';
import type { MonitorState } from '../monitor-state';
import type { ProbeConfig } from '../probe-config';
import type { MailLedgerReader } from '../ports/mail-ledger.port';
import type { ProbeMailClient } from '../ports/probe-mail-client.port';
import type { ProbeMarkerSigner } from '../ports/probe-marker.port';
import type { ProbeRunIo, ProbeScenario, ProbeScenarioResult } from '../ports/probe-scenario.port';
import type { ProbeRunRecord } from '../ports/records';

/** Contract values (spec §9.1, contracts §6.6(h)); E2 lets the component test shorten the waits, never production. */
export interface EmailProbeTiming { pollMs: number; turnGapMs: number; sentLookupMs: number }
export const EMAIL_PROBE_TIMING: EmailProbeTiming = { pollMs: 15_000, turnGapMs: PROBE_TURN_GAP_MS, sentLookupMs: 60_000 };
/**
 * RunProbeUseCase (plan 03) aborts the run at exactly `deadlineMs` = turns × 600 s + (turns − 1) × 150 s and records an
 * aborted run as ABORTED — no failure class, no evidence, no K3 count. A turn that waits the full 600 s for a reply
 * would end on that abort (a timer due at the same instant as the turn's last sleep, armed earlier, fires first), so a
 * dead loop would never count as SYSTEM_SIDE. Each turn therefore stops waiting this long before the run's deadline,
 * which leaves one round of reads and the classification inside the run.
 */
export const RUN_DEADLINE_RESERVE_MS = 30_000;

type Reply = { folder: 'INBOX' | 'JUNK'; messageId: string; inReplyTo: string | null; references: string[]; text: string };
type Turn = { ok: true; reply: Reply } | { ok: false; result: ProbeScenarioResult };
interface TurnInput {
  run: ProbeRunRecord; n: number; client: ProbeMailClient; from: string; to: string; domain: string; prev: Reply | null;
  /** Monotonic ms after which this turn stops waiting: the run's deadline minus RUN_DEADLINE_RESERVE_MS. */
  runDeadlineMono: number;
}

const failed = (failureClass: ProbeFailureClass, failureCode: ProbeFailureCode, failureTurn: number): { ok: false; result: ProbeScenarioResult } =>
  ({ ok: false, result: { state: 'FAILED', failureClass, failureCode, failureTurn } });

/** The EMAIL probe (spec §8.4): the monitor writes to the business mailbox like a customer and reads the answer. */
export class EmailProbeScenario implements ProbeScenario {
  readonly kind = 'EMAIL' as const;
  private readonly t: EmailProbeTiming;

  constructor(private readonly d: {
    state: MonitorState; clock: Clock; sleeper: Sleeper; config: ProbeConfig; signer: ProbeMarkerSigner; ledger: MailLedgerReader;
    timing?: Partial<EmailProbeTiming>;
  }) {
    this.t = { ...EMAIL_PROBE_TIMING, ...d.timing };
  }

  /** 03-A4: a verified probe mailbox with a live client, the marker key delivered to mail, mail's PROBE address = ours. */
  readiness(): Promise<'READY' | 'NOT_CONFIGURED'> {
    const mailbox = this.d.config.mailbox();
    const ring = this.d.config.ring();
    const email = this.d.state.targets.email;
    const ready = mailbox !== null && mailbox.record.verifiedAt !== null && this.d.config.client() !== null
      && ring !== null && ring.record.deliveredToMailAt !== null
      && email !== null && email.business !== null && email.probeAddress !== null
      && email.probeAddress.toLowerCase() === mailbox.secret.address.toLowerCase();
    return Promise.resolve(ready ? 'READY' : 'NOT_CONFIGURED');
  }

  async run(input: { run: ProbeRunRecord; deadlineMs: number }, io: ProbeRunIo, signal: AbortSignal): Promise<ProbeScenarioResult> {
    const client = this.d.config.client();
    const mailbox = this.d.config.mailbox();
    const business = this.d.state.targets.email?.business ?? null;
    if (client === null || mailbox === null) return failed('PROBE_SIDE', 'PROBE_MAILBOX_UNREADABLE', 1).result;
    if (business === null) return failed('PROBE_SIDE', 'PROBE_INTERNAL', 1).result;
    const from = mailbox.secret.address.toLowerCase();
    const to = business.address.toLowerCase();
    const runDeadlineMono = this.d.clock.monotonicMs() + input.deadlineMs - RUN_DEADLINE_RESERVE_MS;
    let prev: Reply | null = null;
    for (let n = 1; n <= input.run.turns; n += 1) {
      if (n > 1) await this.d.sleeper.sleep(this.t.turnGapMs, signal);
      const turn = await this.turn({ run: input.run, n, client, from, to, domain: from.slice(from.lastIndexOf('@') + 1), prev, runDeadlineMono }, io, signal);
      if (!turn.ok) return turn.result;
      prev = turn.reply;
    }
    return { state: 'PASSED' };
  }

  private async turn(c: TurnInput, io: ProbeRunIo, signal: AbortSignal): Promise<Turn> {
    const { run, n, client } = c;
    const clock = this.d.clock;
    const windowStart = clock.monotonicMs();
    const ownId = `run-${run.id}-${n}@${c.domain}`;
    const header = this.d.signer.mailHeader({ runId: run.id, turn: n, depth: run.depth }, Math.floor(clock.wallNow().getTime() / 1000), { from: c.from, to: c.to });
    if (!header.ok) return failed('PROBE_SIDE', 'PROBE_INTERNAL', n);
    const sent = await client.send({
      messageId: ownId, from: c.from, to: c.to, subject: n === 1 ? PROBE_MAIL_SUBJECT : `Re: ${PROBE_MAIL_SUBJECT}`,
      text: run.depth === 'full' ? PROBE_FULL_QUESTION_TEXT : PROBE_TRANSPORT_TEXT,
      headers: { [PROBE_HEADER]: header.value, [PROBE_SUPPRESS_HEADER]: PROBE_SUPPRESS_VALUE },
      inReplyTo: c.prev?.messageId ?? null, references: c.prev === null ? [] : [...c.prev.references, c.prev.messageId],
    });
    if (!sent.ok) {
      io.step({ turn: n, step: 'monitor.probe-sent', state: 'FAILED', at: clock.wallNow(), durationMs: null, detail: 'PROBE_SEND_FAILED' });
      return failed('PROBE_SIDE', 'PROBE_SEND_FAILED', n);
    }
    io.step({ turn: n, step: 'monitor.probe-sent', state: 'OK', at: clock.wallNow(), durationMs: null, detail: null });

    let onWire: string | null = null;
    let inboundSeen = false;
    /** A reply read (INBOX / Junk) that succeeded at least once; a readable Sent folder proves nothing about INBOX. */
    let readOk = false;
    const deadline = Math.min(windowStart + PROBE_TURN_TIMEOUT_MS.EMAIL, c.runDeadlineMono);
    for (;;) {
      if (onWire === null && clock.monotonicMs() - windowStart < this.t.sentLookupMs) {
        const s = await client.findSentMessageId({ runId: run.id, turn: n });
        if (s.ok) onWire = s.value;
      }
      if (!inboundSeen) {
        const l = await this.d.ledger.probeInbound(run.id, n);
        if (l.ok && l.value.seen) {
          inboundSeen = true;
          if (onWire === null) onWire = l.value.messageId;
        }
      }
      const r = await client.findReply({ runId: run.id, turn: n });
      if (r.ok) {
        readOk = true;
        if (r.value.found) return this.verify(c, r.value, onWire ?? ownId, io);
      }
      if (io.markerMissingSince(windowStart, run.id)) {
        io.step({ turn: n, step: 'monitor.probe-reply-seen', state: 'MISSING', at: clock.wallNow(), durationMs: null, detail: 'MARKER_MISSING' });
        return failed('MARKER_LOST', 'MARKER_MISSING', n);
      }
      const left = deadline - clock.monotonicMs();
      if (left <= 0) break;
      await this.d.sleeper.sleep(Math.min(this.t.pollMs, left), signal);
    }
    io.step({ turn: n, step: 'monitor.probe-reply-seen', state: 'MISSING', at: clock.wallNow(), durationMs: null, detail: null });
    const hopSeen = io.hopsOf(run.id).some((h) => h.hop === 'mail.inbound-received' && (h.probeTurn === null || h.probeTurn === n));
    const verdict = classifyProbeFailure({
      kind: 'EMAIL', probeSide: readOk ? null : 'PROBE_MAILBOX_UNREADABLE', markerMissing: io.markerMissingSince(windowStart, run.id),
      deviceUnavailable: false, inboundSeen: inboundSeen || hopSeen, businessInboxHealthy: io.businessInboxHealthy(windowStart), laterHop: null,
    });
    return failed(verdict.failureClass, verdict.failureCode, n);
  }

  /** Contracts §6.6(h) step (4): the thread, the content, then (from turn 2) the growth of References. */
  private verify(c: TurnInput, reply: Reply, parent: string, io: ProbeRunIo): Turn {
    const at = this.d.clock.wallNow();
    io.step({ turn: c.n, step: 'monitor.probe-reply-seen', state: 'OK', at, durationMs: null, detail: reply.folder === 'JUNK' ? 'REPLY_IN_JUNK' : null });
    const contentOk = c.run.depth === 'full'
      ? reply.text.toUpperCase().includes(PROBE_FULL_EXPECTED_TOKEN.toUpperCase())
      : reply.text.includes(probeAckText(c.run.id));
    const bad = reply.inReplyTo !== parent ? 'WRONG_THREAD' as const
      : !contentOk ? 'WRONG_CONTENT' as const
        : c.prev !== null && reply.references.length <= c.prev.references.length ? 'THREAD_NOT_GROWN' as const
          : null;
    if (bad !== null) {
      io.step({ turn: c.n, step: 'monitor.probe-reply-verified', state: 'FAILED', at, durationMs: null, detail: bad });
      const verdict = classifyProbeFailure({
        kind: 'EMAIL', probeSide: null, markerMissing: false, deviceUnavailable: false, inboundSeen: true, businessInboxHealthy: true, laterHop: bad,
      });
      return failed(verdict.failureClass, verdict.failureCode, c.n);
    }
    io.step({ turn: c.n, step: 'monitor.probe-reply-verified', state: 'OK', at, durationMs: null, detail: reply.folder === 'JUNK' ? 'REPLY_IN_JUNK' : null });
    return { ok: true, reply };
  }
}
```

In `docs/v2/contracts.md` §6.6(h), make the E8 replacement of this plan's "Contract additions" in the bullet that begins `- E-mail scenario, per turn`.

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/application/probes test/arch`
Expected: PASS, 15 tests, plus the architecture suite (no timer, clock or adapter in the scenario). The deadline case fails without `RUN_DEADLINE_RESERVE_MS` (the run's abort fires first and `run()` rejects with `AbortError`).

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/application/probes/email-probe.scenario.ts services/monitor/src/application/probes/email-probe.scenario.spec.ts ../docs/v2/contracts.md
git commit -m "feat(v2-monitor): the e-mail probe scenario with single and three-turn runs and failure classes"
```

---

### Task 6: Wiring — the 13th subject, the EMAIL scenario, the key ticker and `monitor.probe-imap`

Spec §7.6 ("Bus yüzeyi": `set-probe-mailbox`), §9.1 (`monitor.probe-imap`, K2, single sample), §6.4 (every loop supervised); contracts §6.6(c) (`v2.monitor.cmd.set-probe-mailbox`, step-up `always`, timeout 60 s), §6.6(e) tickers (+ `monitor.probe-keys`, 60 s), §6.6(h) "Samplers" row `monitor.probe-imap` (30 s / 10 s), `CHECK_CATALOG` (`monitor.probe-imap` K2 P2 30 000). Spec problem 4: plan 03's 03-A5 does not say where `monitor.probe-imap` is evaluated; here it is a `memory` source of the monitor's `HealthRegistry` over `ProbeMailClient.session()` (the session's own NOOP is the IO, Task 2), so it travels in the monitor's heartbeat like the other K2 checks. A session that never connected yet is `unknown` (`CONNECTING`), not `down`, so saving a new probe mailbox does not raise a P2 for the seconds of its first login.

**Files:**
- Create: `v2/services/monitor/src/composition/probe-checks.ts`
- Modify: `v2/services/monitor/src/adapters/inbound/bus/monitor-handlers.ts`, `v2/services/monitor/src/composition/wiring.ts`
- Test: `v2/services/monitor/src/composition/probe-checks.spec.ts`, `v2/services/monitor/src/adapters/inbound/bus/monitor-handlers.probe.spec.ts`

**Interfaces:**
- Consumes: Tasks 2–5; plan 03 — `registerMonitorHandlers(d: MonitorHandlerDeps)`, `commandContext(req, call)` (`monitor-handlers.ts`), `configureMonitorApp(config, overrides)`, `MonitorAppOverrides`, the `every(name, intervalMs, run, runImmediately?)` helper, `BusProbeTargets(commands, ids)` (`wiring.ts`); plan 01b — `HealthRegistry.define<V>(spec: CheckSpec<V>)`, `type Evaluation`, `type SampleOutcome` (`@jeeta/platform`); `PROBE_IMAP_NOOP_MS` from `@jeeta/contracts`.
- Produces: `PROBE_IMAP_CHECK`, `evalProbeImap(s, configured, nowMs, noopMs): Evaluation`, `defineProbeChecks(d: { registry; clock; config: { client(); mailbox() } }): void`; `MonitorHandlerDeps.setProbeMailbox?: SetProbeMailboxUseCase` (optional only so plan 03's handler test keeps compiling; the composition root always passes it); `MonitorAppOverrides.probeMailClients?: ProbeMailClientFactory`, `MonitorAppOverrides.emailProbe?: Partial<EmailProbeTiming>` (E2); ticker `monitor.probe-keys`.

- [ ] **Step 1: Write the failing tests**

`v2/services/monitor/src/composition/probe-checks.spec.ts`:

```ts
import { PROBE_IMAP_NOOP_MS } from '@jeeta/contracts';
import { FakeClock } from '@jeeta/kernel';
import type { CheckSpec, HealthRegistry, SampleOutcome } from '@jeeta/platform';
import { FakeProbeMailClient } from '../../test/fakes/email-probe.fake';
import { PROBE_IMAP_CHECK, defineProbeChecks, evalProbeImap } from './probe-checks';

const NOW = Date.parse('2026-10-02T00:10:00.000Z');
const session = (state: 'connected' | 'connecting' | 'backoff' | 'down', noopAgoMs: number | null) =>
  ({ state, lastNoopOkAt: noopAgoMs === null ? null : new Date(NOW - noopAgoMs), loginsLastHour: 2 });

describe('monitor.probe-imap (contracts §6.6(h) Samplers)', () => {
  it('unknown without a probe mailbox; down when stored but not verified', () => {
    expect(evalProbeImap(null, false, NOW, PROBE_IMAP_NOOP_MS)).toMatchObject({ state: 'unknown', detail: 'NOT_CONFIGURED' });
    expect(evalProbeImap(null, true, NOW, PROBE_IMAP_NOOP_MS)).toMatchObject({ state: 'down', detail: 'NOT_VERIFIED' });
  });
  it('up while connected with a recent NOOP; down on a stale NOOP, back-off or a lost session', () => {
    expect(evalProbeImap(session('connected', 5_000), true, NOW, PROBE_IMAP_NOOP_MS)).toMatchObject({ state: 'up', detail: null, metrics: { loginsLastHour: 2, lastNoopAgeMs: 5_000 } });
    expect(evalProbeImap(session('connected', 120_000), true, NOW, PROBE_IMAP_NOOP_MS)).toMatchObject({ state: 'down', detail: 'NOOP_FAILED' });
    expect(evalProbeImap(session('backoff', 40_000), true, NOW, PROBE_IMAP_NOOP_MS)).toMatchObject({ state: 'down', detail: 'BACKOFF' });
    expect(evalProbeImap(session('down', 40_000), true, NOW, PROBE_IMAP_NOOP_MS)).toMatchObject({ state: 'down', detail: 'DOWN' });
  });
  it('the first login in progress is unknown, not a P2', () => {
    expect(evalProbeImap(session('connecting', null), true, NOW, PROBE_IMAP_NOOP_MS)).toMatchObject({ state: 'unknown', detail: 'CONNECTING' });
    expect(evalProbeImap(session('connecting', 90_000), true, NOW, PROBE_IMAP_NOOP_MS)).toMatchObject({ state: 'down', detail: 'CONNECTING' });
  });
  it('is defined once, K2, 30 s, memory source, not a readiness check', () => {
    const specs: Array<CheckSpec<unknown>> = [];
    const registry = { define: (s: CheckSpec<unknown>) => { specs.push(s); return { record: () => undefined, remove: () => undefined }; } } as unknown as HealthRegistry;
    const client = new FakeProbeMailClient();
    defineProbeChecks({ registry, clock: new FakeClock('2026-10-02T00:00:00.000Z'), config: { client: () => client, mailbox: () => ({}) } });
    expect(specs.map((s) => [s.name, s.tier, s.cadenceMs, s.readiness, s.source.kind])).toEqual([[PROBE_IMAP_CHECK, 'K2', 30_000, false, 'memory']]);
    const spec = specs[0];
    if (spec === undefined || spec.source.kind !== 'memory') throw new Error('no memory check');
    const outcome = { ok: true, value: spec.source.read() } as SampleOutcome<unknown>;
    expect(spec.evaluate(outcome, { sampleAgeMs: 0, cadenceMs: 30_000, clockStepSuppressed: false })).toMatchObject({ state: 'up' });
  });
});
```

`v2/services/monitor/src/adapters/inbound/bus/monitor-handlers.probe.spec.ts`:

```ts
import { InMemoryBus, InMemoryBusNetwork } from '@jeeta/bus';
import { BusCommandClient } from '@jeeta/bus-nats';
import { InMemoryAuditLog, InMemoryUnitOfWork } from '@jeeta/persistence';
import { FakeProbeMailClientFactory, probeSecret } from '../../../../test/fakes/email-probe.fake';
import { InMemoryMonitorConfigStore } from '../../../../test/fakes/history.fake';
import { TEST_TENANT, makeHarness } from '../../../../test/fakes/monitor-harness';
import { FakeProbeTargets, FakeSealer } from '../../../../test/fakes/world.fake';
import { ProbeConfig } from '../../../application/probe-config';
import { SetProbeMailboxUseCase } from '../../../application/use-cases/set-probe-mailbox.use-case';
import { registerMonitorHandlers } from './monitor-handlers';
import type { MonitorHandlerDeps } from './monitor-handlers';

describe('v2.monitor.cmd.set-probe-mailbox on the bus (contracts §6.6(c), 03-A6)', () => {
  it('is served, refuses an operator without a fresh step-up, and reaches the use case with one', async () => {
    const h = makeHarness();
    await h.seconds(2);
    const network = new InMemoryBusNetwork();
    const monitor = new InMemoryBus({ service: 'monitor', tenantId: TEST_TENANT, clock: h.clock, scheduler: h.clock, network });
    const gateway = new InMemoryBus({ service: 'gateway', tenantId: TEST_TENANT, clock: h.clock, scheduler: h.clock, network });
    const factory = new FakeProbeMailClientFactory();
    const setProbeMailbox = new SetProbeMailboxUseCase({
      state: h.state, clock: h.clock, ids: h.ids, uow: new InMemoryUnitOfWork(), audit: new InMemoryAuditLog(), store: new InMemoryMonitorConfigStore(),
      sealer: new FakeSealer(), factory, targets: new FakeProbeTargets(), config: new ProbeConfig({ state: h.state, factory }),
    });
    // Only the new subject is under test; the other twelve handlers read their use cases lazily (plan 03's
    // monitor-inbound.spec.ts covers them), so registering them with the partial deps below is harmless.
    const subs = await registerMonitorHandlers({ bus: monitor, setProbeMailbox } as unknown as MonitorHandlerDeps);
    expect(subs).toHaveLength(13);
    const client = new BusCommandClient(gateway, { tenantId: TEST_TENANT, ids: h.ids, clock: h.clock, sleeper: h.clock });
    const send = (stepUpAt: number) => client.send('v2.monitor.cmd.set-probe-mailbox', probeSecret({ address: 'other@example.org' }), {
      correlationId: h.ids.next(), causationId: null, actor: { kind: 'operator', id: '0192d000-0000-7000-8000-00000000aaaa', stepUpAt }, idempotencyKey: h.ids.next(),
    });
    expect(await send(0)).toMatchObject({ ok: false, error: { code: 'STEP_UP_REQUIRED' } });
    expect(await send(Math.floor(h.clock.wallNow().getTime() / 1000))).toMatchObject({ ok: false, error: { code: 'MONITOR_PROBE_ADDRESS_MISMATCH' } });
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/composition/probe-checks.spec.ts src/adapters/inbound/bus/monitor-handlers.probe.spec.ts`
Expected: FAIL — `Cannot find module './probe-checks'`, and in the handler spec `expect(received).toHaveLength(expected)` with `Expected length: 13, Received length: 12` (`@swc/jest` strips types, so the unknown `setProbeMailbox` field compiles; the subject has no responder yet).

- [ ] **Step 3: Implement**

`v2/services/monitor/src/composition/probe-checks.ts`:

```ts
import { PROBE_IMAP_NOOP_MS } from '@jeeta/contracts';
import type { Clock } from '@jeeta/kernel';
import type { Evaluation, HealthRegistry } from '@jeeta/platform';
import type { ProbeMailClient } from '../application/ports/probe-mail-client.port';

export const PROBE_IMAP_CHECK = 'monitor.probe-imap';
type Session = ReturnType<ProbeMailClient['session']>;
const NOOP_TIMEOUT_MS = 10_000;

/**
 * Contracts §6.6(h): NOOP fails or no session → down (single sample, K2, P2); unknown without a probe mailbox and
 * during the very first login. A NOOP older than two cadences plus its timeout counts as failed.
 */
export function evalProbeImap(s: Session | null, configured: boolean, nowMs: number, noopMs: number): Evaluation {
  if (!configured) return { state: 'unknown', detail: 'NOT_CONFIGURED', metrics: {}, ref: null };
  if (s === null) return { state: 'down', detail: 'NOT_VERIFIED', metrics: {}, ref: null };
  const metrics = s.lastNoopOkAt === null ? { loginsLastHour: s.loginsLastHour } : { loginsLastHour: s.loginsLastHour, lastNoopAgeMs: nowMs - s.lastNoopOkAt.getTime() };
  if (s.state === 'connecting' && s.lastNoopOkAt === null) return { state: 'unknown', detail: 'CONNECTING', metrics, ref: null };
  if (s.state !== 'connected') return { state: 'down', detail: s.state.toUpperCase(), metrics, ref: null };
  if (s.lastNoopOkAt === null || nowMs - s.lastNoopOkAt.getTime() > 2 * noopMs + NOOP_TIMEOUT_MS) return { state: 'down', detail: 'NOOP_FAILED', metrics, ref: null };
  return { state: 'up', detail: null, metrics, ref: null };
}

export function defineProbeChecks(d: { registry: HealthRegistry; clock: Clock; config: { client(): ProbeMailClient | null; mailbox(): unknown } }): void {
  d.registry.define<{ session: Session | null; configured: boolean }>({
    name: PROBE_IMAP_CHECK, tier: 'K2', readiness: false, cadenceMs: 30_000,
    source: { kind: 'memory', read: () => ({ session: d.config.client()?.session() ?? null, configured: d.config.mailbox() !== null }) },
    evaluate: (o) => (o.ok
      ? evalProbeImap(o.value.session, o.value.configured, d.clock.wallNow().getTime(), PROBE_IMAP_NOOP_MS)
      : { state: 'unknown', detail: o.error, metrics: {}, ref: null }),
  });
}
```

In `v2/services/monitor/src/adapters/inbound/bus/monitor-handlers.ts`:

1. After `import type { SetMaintenanceUseCase } from '../../../application/use-cases/set-maintenance.use-case';` add
   `import type { SetProbeMailboxUseCase } from '../../../application/use-cases/set-probe-mailbox.use-case';`.
2. Replace `  setChannel: SetAlertChannelUseCase; redrive: RedriveDlqUseCase; queries: MonitorQueries;` with
   ```ts
     setChannel: SetAlertChannelUseCase; redrive: RedriveDlqUseCase; queries: MonitorQueries;
     /** Plan 09: always passed by the composition root (optional only for plan 03's handler test). */
     setProbeMailbox?: SetProbeMailboxUseCase;
   ```
3. Replace the doc comment line ` * The monitor's subjects of contracts §6.6(c) — every one but v2.monitor.cmd.set-probe-mailbox, which plan 09 adds with` and the line after it (` * the e-mail probe (03-A6). A handler only maps: the use case decides, the bus validates the reply.`) with
   ```ts
    * The monitor's thirteen subjects of contracts §6.6(c) (set-probe-mailbox: plan 09, 03-A6). A handler only maps: the
    * use case decides, the bus validates the reply and has already checked the step-up flag.
   ```
4. Replace the body line `  const { bus } = d;` and the `return Promise.all([` line with
   ```ts
     const { bus } = d;
     const probe = d.setProbeMailbox;
     const own = probe === undefined ? [] : [bus.handle('v2.monitor.cmd.set-probe-mailbox', (req, call) => probe.execute(req.data, commandContext(req, call)))];
     return Promise.all([
       ...own,
   ```
   (the twelve existing `bus.handle(...)` lines stay as they are, after `...own,`).

In `v2/services/monitor/src/composition/wiring.ts`:

1. After `import { hostname } from 'node:os';` add `import { readFileSync } from 'node:fs';`.
2. Before `import { monitorAppModule } from './app.module';` add:
   ```ts
   import { ProbeConfig } from '../application/probe-config';
   import { EmailProbeScenario, type EmailProbeTiming } from '../application/probes/email-probe.scenario';
   import type { ProbeMailClientFactory } from '../application/ports/probe-mail-client.port';
   import { EnsureProbeMarkerKeyUseCase } from '../application/use-cases/ensure-probe-marker-key.use-case';
   import { SetProbeMailboxUseCase } from '../application/use-cases/set-probe-mailbox.use-case';
   import { BusMailLedgerReader, BusMarkerKeyDistributor } from '../adapters/outbound/bus/probe-ports.adapter';
   import { ContractProbeMarkerSigner, NodeMarkerKeyGenerator } from '../adapters/outbound/crypto/probe-marker.adapter';
   import { ImapProbeMailClientFactory } from '../adapters/outbound/mail-client/probe-mail.client';
   import { defineProbeChecks } from './probe-checks';
   ```
3. In `interface MonitorAppOverrides`, after `  scenarios?: ReadonlyMap<ProbeKind, ProbeScenario>;` add:
   ```ts
     /** E2: the probe mailbox clients (the component test: GreenMail's plain ports); default ImapProbeMailClientFactory. */
     probeMailClients?: ProbeMailClientFactory;
     /** E2: shorter e-mail probe waits for the component test only; production uses the contract values. */
     emailProbe?: Partial<EmailProbeTiming>;
   ```
4. Replace `  const scenarios = overrides.scenarios ?? new Map<ProbeKind, ProbeScenario>();` with
   `  const scenarios = new Map<ProbeKind, ProbeScenario>(overrides.scenarios ?? []);`
5. After `  const http = new FetchHttpProber(clock);` add:
   ```ts
     const probeCa = config.MONITOR_PROBE_EXTRA_CA_FILE === undefined ? null : readFileSync(config.MONITOR_PROBE_EXTRA_CA_FILE, 'utf8');
     const probeClients = overrides.probeMailClients ?? new ImapProbeMailClientFactory({ clock, caPem: probeCa, requireTls: true, warn });
   ```
6. After the `defineMonitorChecks({ … });` call (its last line is `    diskPaths: config.MONITOR_DISK_PATHS.split(','), networkTargets: parseTargets(config.MONITOR_NETWORK_TARGETS),` followed by `  });`) add:
   ```ts
     const probeConfig = new ProbeConfig({ state, factory: probeClients });
     defineProbeChecks({ registry, clock, config: probeConfig });
     if (!scenarios.has('EMAIL')) {
       scenarios.set('EMAIL', new EmailProbeScenario({
         state, clock, sleeper, config: probeConfig, signer: new ContractProbeMarkerSigner(() => probeConfig.ring()?.ring ?? null),
         ledger: new BusMailLedgerReader(commands, ids), ...(overrides.emailProbe === undefined ? {} : { timing: overrides.emailProbe }),
       }));
     }
   ```
7. After `  const indexDlq = new IndexDlqRecordUseCase({ state, clock, saveNow });` add:
   ```ts
     const ensureKey = new EnsureProbeMarkerKeyUseCase({
       state, clock, ids, uow, audit, store: configStore, sealer, generator: new NodeMarkerKeyGenerator(),
       distributor: new BusMarkerKeyDistributor(commands, ids), config: probeConfig, tenantId, warn,
     });
   ```
8. In `stopAll`, after `    await poller.stop();` add `    await probeConfig.stop();`.
9. In `start()`, after the line `      redrive: new RedriveDlqUseCase({ state, clock, ids, uow, audit, redriver: new BusDlqRedriver(commands, ids), saveNow }),` add:
   ```ts
         setProbeMailbox: new SetProbeMailboxUseCase({
           state, clock, ids, uow, audit, store: configStore, sealer, factory: probeClients, targets: new BusProbeTargets(commands, ids), config: probeConfig,
         }),
   ```
10. In the `tickers = [ … ]` list, after `      every('monitor.prune', 3_600_000, () => housekeeping.prune.execute()),` add
    `      every('monitor.probe-keys', 60_000, () => ensureKey.execute(), true),`.

- [ ] **Step 4: Run them and see them pass; the whole unit lane; build**

```bash
pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/composition/probe-checks.spec.ts src/adapters/inbound/bus
pnpm --filter @jeeta/monitor test
pnpm --filter @jeeta/monitor exec tsc -p tsconfig.json --noEmit
pnpm exec tsc -b services/monitor/tsconfig.build.json
```

Expected: PASS — 4 + 1 new tests and plan 03's `monitor-inbound.spec.ts`; the whole unit lane green (plan 03's 27 suites plus this plan's 9: `config.probe`, `email-probe.fake.memory`, `mail-headers`, `probe-marker.adapter`, `probe-ports.adapter`, `probe-mailbox.use-case`, `email-probe.scenario`, `probe-checks`, `monitor-handlers.probe`); both compilations exit 0.

- [ ] **Step 5: Commit**

```bash
git add services/monitor/src/composition/probe-checks.ts services/monitor/src/composition/probe-checks.spec.ts services/monitor/src/composition/wiring.ts services/monitor/src/adapters/inbound/bus/monitor-handlers.ts services/monitor/src/adapters/inbound/bus/monitor-handlers.probe.spec.ts
git commit -m "feat(v2-monitor): serve set-probe-mailbox, run the e-mail probe, keep the marker key delivered, watch the probe IMAP session"
```

---

### Task 7: The probe's pass path for real — monitor over NATS, PostgreSQL and GreenMail, with a scripted business side

Spec §13.1 (component tests on real infrastructure; layer 6 "the same use case runs against fakes and real adapters"), §8.4, §9.4 (the per-channel dead-man ping after a PASSED run); contracts §6.6(h), §4.6. Spec problem 1: over the compose stack a probe passes only through the stamping front the smoke itself provides and with every service in the loop (Task 19), so the monitor's pass path, with every failure isolated to the monitor, is proven here with a business stand-in that plays mail and conversation on the bus — it answers `q.mailboxes`, `q.accounts`, `set-probe-marker-keys` and `q.ledger` with schema-valid views (the bus validates every reply), writes `v2-control` as conversation would, reads the business mailbox in GreenMail, verifies the signed marker with the delivered ring (`checkMailProbe`), and answers in the thread. Everything the monitor does is the production code: `configureMonitorApp` with its real tickers, the real probe client over SMTP/IMAP, real sealing in PostgreSQL. Only the waits are shorter (E2 `emailProbe`: poll 1 s, gap 2 s, Sent lookup 2 s); the 60 s warm-up is real.

**Files:**
- Create: `v2/services/monitor/test/support/business-stand-in.ts`
- Test: `v2/services/monitor/test/component/email-probe.component.spec.ts`

**Interfaces:**
- Consumes: Tasks 1–6; plan 03 — `startRig(): Promise<Rig>`, `waitFor(probe, ms, label)`, `RIG_TENANT` (`test/support/monitor-rig.ts`), `configureMonitorApp`, `MonitorApp` (`state`, `start()`, `stop()`), `MonitorAppOverrides` (its `dbSchema?: string`, which `rig.overrides` already sets to `rig.schema.schema`, so the spread `...rig.overrides` binds this app's Prisma client to the suite's schema), `HttpAlertChannelFactory`, `SecretBoxSealer`, `PgMonitorConfigStore`, `createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient` (`src/adapters/outbound/persistence/prisma-client.ts`), `AlertChannelFactory`, `DeadmanPinger`; `startGreenMail()`, `type GreenMail` from `@jeeta/test-kit`; `createNatsBus(opts): NatsMessageBus` (`start()`, `firstConnect()`, `handle()`, `kvPut()`, `close()`), `BusCommandClient` from `@jeeta/bus-nats`; `createSecretBox`, `parseKeyRing` from `@jeeta/crypto`; `checkMailProbe` from `@jeeta/contracts/probe-marker`; `parseHeaderBlock`, `bareIds` (Task 2).
- Produces: `startBusinessStandIn(o): Promise<BusinessStandIn>`, `interface BusinessStandIn { ring(): ProbeMarkerKeyRing | null; received: Array<{ runId: string; turn: number; references: number }>; stop(): Promise<void> }`, `BUSINESS`, `PROBE`.

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/test/component/email-probe.component.spec.ts`:

```ts
// The e-mail probe's pass path on real infrastructure (spec §8.4, §13.1): the real monitor (configureMonitorApp) over
// NATS and PostgreSQL, its real probe client against GreenMail, a scripted business side. Fails, never skips.
import { readFileSync } from 'node:fs';
import { BusCommandClient, createNatsBus, type NatsMessageBus } from '@jeeta/bus-nats';
import { createSecretBox, parseKeyRing } from '@jeeta/crypto';
import { RealScheduler, RealSleeper, SystemClock, UuidV7Generator, ok, type Result } from '@jeeta/kernel';
import type { AppError } from '@jeeta/contracts';
import type { TxHandle } from '@jeeta/persistence';
import { startGreenMail, type GreenMail } from '@jeeta/test-kit';
import type { AlertChannelFactory } from '../../src/application/ports/alert-channel.port';
import type { DeadmanPinger } from '../../src/application/ports/deadman.port';
import { SecretBoxSealer } from '../../src/adapters/outbound/crypto/secret-sealer.adapter';
import { ImapProbeMailClientFactory } from '../../src/adapters/outbound/mail-client/probe-mail.client';
import { PgMonitorConfigStore } from '../../src/adapters/outbound/persistence/config-store.pg';
import { createPrismaClient } from '../../src/adapters/outbound/persistence/prisma-client';
import { configureMonitorApp, type MonitorApp } from '../../src/composition/wiring';
import { PROBE, startBusinessStandIn, type BusinessStandIn } from '../support/business-stand-in';
import { RIG_TENANT, startRig, waitFor, type Rig } from '../support/monitor-rig';

jest.setTimeout(600_000);

class RecordingDeadman implements DeadmanPinger {
  readonly pings: Array<[string, string]> = [];
  ping(check: 'ALIVE' | 'EMAIL' | 'WHATSAPP' | 'INSTAGRAM', outcome: 'ok' | 'fail'): Promise<Result<void, AppError>> {
    this.pings.push([check, outcome]);
    return Promise.resolve(ok(undefined));
  }
}
/** The rig's real channels, with the dead-man pinger recorded instead of calling healthchecks.io. */
const recordingDeadman = (inner: AlertChannelFactory, deadman: RecordingDeadman): AlertChannelFactory => ({
  telegram: (c) => inner.telegram(c), ntfy: (c) => inner.ntfy(c), email: (c) => inner.email(c), deadman: () => deadman,
});

const clock = new SystemClock();
const ids = new UuidV7Generator(clock);
const silent = { debug: () => undefined, info: () => undefined, warn: () => undefined, error: () => undefined, child: () => silent };
const OPERATOR_ID = '01900000-0000-7000-8000-000000000101';
let rig: Rig;
let gm: GreenMail;
let standIn: BusinessStandIn;
let app: MonitorApp;
let gateway: NatsMessageBus;
let operator: BusCommandClient;
const deadman = new RecordingDeadman();

const call = { correlationId: ids.next(), causationId: null };
const asOperator = (stepUp: boolean) => ({ kind: 'operator' as const, id: OPERATOR_ID, stepUpAt: stepUp ? Math.floor(Date.now() / 1000) : 0 });

async function runProbe(depth: 'transport' | 'full'): Promise<string> {
  return waitFor(async () => {
    const r = await operator.send('v2.monitor.cmd.run-probe', { kind: 'EMAIL', depth, count: 1 }, { ...call, actor: asOperator(false), idempotencyKey: ids.next() });
    if (r.ok) return r.value.runIds[0] ?? null;
    if (['MONITOR_PROBE_PAUSED', 'MONITOR_PROBE_NOT_CONFIGURED', 'MONITOR_PROBE_BUSY'].includes(r.error.code)) return null;
    throw new Error(`run-probe refused: ${r.error.code}`);
  }, 180_000, `run-probe ${depth} accepted`);
}
async function finished(runId: string) {
  return waitFor(async () => {
    const r = await operator.send('v2.monitor.q.probe-runs', { kind: 'EMAIL', ids: [runId], cursor: null, limit: 1 }, { ...call, actor: asOperator(false), idempotencyKey: null });
    const run = r.ok ? r.value.runs[0] : undefined;
    return run !== undefined && run.state !== 'RUNNING' ? run : null;
  }, 180_000, `probe run ${runId} finished`);
}

beforeAll(async () => {
  rig = await startRig();
  gm = await startGreenMail();
  // A DEADMAN channel sealed as set-alert-channel stores it, so the per-channel ping after a PASSED run is observable.
  const sealer = new SecretBoxSealer(createSecretBox(parseKeyRing(readFileSync(rig.config.MONITOR_SECRET_KEYS_FILE, 'utf8'))));
  const prisma = createPrismaClient(rig.schema.runtimeUrl, { max: 1, schema: rig.schema.schema });
  const rowId = ids.next();
  const cfg = { aliveUrl: 'https://hc-ping.example.com/alive', emailUrl: 'https://hc-ping.example.com/email', whatsappUrl: null, instagramUrl: null };
  await prisma.$transaction((tx) => new PgMonitorConfigStore(prisma).putAlertChannel(tx as unknown as TxHandle, RIG_TENANT, {
    id: rowId, kind: 'DEADMAN', enabled: true, sealed: sealer.seal(JSON.stringify(cfg), { tenantId: RIG_TENANT, table: 'alert_channels', rowId }),
    masked: 'hc-ping.example.com · 2 checks', verifiedAt: clock.wallNow(), lastOkAt: null, lastCheckedAt: null, lastErrorCode: null,
    updatedBy: { kind: 'system', id: 'monitor:test' }, updatedAt: clock.wallNow(),
  }));
  await prisma.$disconnect();

  standIn = await startBusinessStandIn({ natsUrl: rig.nats.url, seeds: { mail: rig.nats.seeds.mail, conversation: rig.nats.seeds.conversation }, tenantId: RIG_TENANT, gm });
  const inner = rig.overrides.channelFactory;
  if (inner === undefined) throw new Error('the rig provides the channel factory');
  app = await configureMonitorApp(rig.config, {
    ...rig.overrides, channelFactory: recordingDeadman(inner, deadman),
    probeMailClients: new ImapProbeMailClientFactory({ clock, caPem: null, requireTls: false }),
    emailProbe: { pollMs: 1_000, turnGapMs: 2_000, sentLookupMs: 2_000 },
  });
  await app.start();
  gateway = createNatsBus({ service: 'gateway', instance: 'gateway-test', servers: rig.nats.url, nkeySeed: rig.nats.seeds.gateway, tenantId: RIG_TENANT, clock, ids, scheduler: new RealScheduler(), logger: silent });
  gateway.start();
  await gateway.firstConnect();
  operator = new BusCommandClient(gateway, { tenantId: RIG_TENANT, ids, clock, sleeper: new RealSleeper() });
}, 300_000);

afterAll(async () => {
  await app?.stop();
  await gateway?.close();
  await standIn?.stop();
  await gm?.stop();
  await rig?.dispose();
});

describe('the e-mail probe end to end (monitor side)', () => {
  it('delivers the generated marker key to mail and says so in q.alert-channels', async () => {
    const ring = await waitFor(() => standIn.ring(), 120_000, 'the marker ring at mail');
    expect(ring.activeKid).toMatch(/^pmk-\d{8}-[0-9a-f]{6}$/);
    const view = await waitFor(async () => {
      const r = await operator.send('v2.monitor.q.alert-channels', {}, { ...call, actor: asOperator(false), idempotencyKey: null });
      return r.ok && r.value.probeMailbox.markerKeyDeliveredAt !== null ? r.value.probeMailbox : null;
    }, 30_000, 'markerKeyDeliveredAt');
    expect(view.configured).toBe(false);
  });

  it('set-probe-mailbox logs in to GreenMail, stores the credential sealed, and the probe IMAP session comes up', async () => {
    const secret = {
      address: PROBE,
      smtp: { host: gm.host, port: gm.smtpPort, secure: false, user: PROBE, password: 'probe-test-password' },
      imap: { host: gm.host, port: gm.imapPort, secure: false, user: PROBE, password: 'probe-test-password' },
    };
    const r = await operator.send('v2.monitor.cmd.set-probe-mailbox', secret, { ...call, actor: asOperator(true), idempotencyKey: ids.next() });
    expect(r).toMatchObject({ ok: true, value: { configured: true, masked: 'p…e@example.org', lastErrorCode: null } });
    expect(r.ok && r.value.verifiedAt).not.toBeNull();
    const prisma = createPrismaClient(rig.schema.runtimeUrl, { max: 1, schema: rig.schema.schema });
    const rows = await prisma.$queryRawUnsafe<Array<{ sealed: string; masked: string }>>(
      'SELECT "sealed", "masked" FROM "probe_secrets" WHERE "tenantId" = $1 AND "kind" = $2', RIG_TENANT, 'PROBE_MAILBOX');
    await prisma.$disconnect();
    expect(rows).toHaveLength(1);
    expect(rows[0]?.sealed.startsWith('s1.')).toBe(true);
    expect(rows[0]?.sealed).not.toContain('probe-test-password');
    await waitFor(() => app.state.stateOf('monitor.probe-imap') === 'up', 60_000, 'monitor.probe-imap up');
  });

  it('a transport probe passes through SMTP and IMAP, records every step, and pings the EMAIL dead-man check', async () => {
    const runId = await runProbe('transport');
    const run = await finished(runId);
    expect(run).toMatchObject({ state: 'PASSED', depth: 'transport', turns: 1, failureClass: null });
    expect(run.steps.map((s) => s.step)).toEqual(expect.arrayContaining(['monitor.probe-sent', 'monitor.probe-reply-seen', 'monitor.probe-reply-verified']));
    expect(standIn.received.filter((x) => x.runId === runId)).toEqual([{ runId, turn: 1, references: 0 }]);
    await waitFor(() => deadman.pings.some(([c, o]) => c === 'EMAIL' && o === 'ok'), 10_000, 'the EMAIL dead-man ping');
  });

  it('a full probe passes three turns in one thread, each probe mail carrying a longer References', async () => {
    const runId = await runProbe('full');
    const run = await finished(runId);
    expect(run).toMatchObject({ state: 'PASSED', depth: 'full', turns: 3 });
    expect(standIn.received.filter((x) => x.runId === runId)).toEqual([
      { runId, turn: 1, references: 0 }, { runId, turn: 2, references: 2 }, { runId, turn: 3, references: 4 },
    ]);
    expect(run.steps.filter((s) => s.step === 'monitor.probe-reply-verified').map((s) => [s.turn, s.state])).toEqual([[1, 'OK'], [2, 'OK'], [3, 'OK']]);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.contract.config.cjs --runInBand test/component/email-probe.component.spec.ts`
Expected: FAIL with `Cannot find module '../support/business-stand-in' from 'test/component/email-probe.component.spec.ts'`.

- [ ] **Step 3: Implement the business stand-in**

No production code changes: Tasks 1–6 are the implementation. If a case fails after this step, fix the production code it names, never the stand-in's answers (they are the contract's views and the bus validates them).

`v2/services/monitor/test/support/business-stand-in.ts`:

```ts
// The business side of the e-mail probe for the monitor's component test: mail + conversation on the bus, a mail
// "service" that reads the business mailbox in GreenMail and answers probe mails in the same thread. Test code only.
import { ImapFlow } from 'imapflow';
import { createTransport } from 'nodemailer';
import { createNatsBus, type NatsMessageBus } from '@jeeta/bus-nats';
import {
  PROBE_ECHO_HEADER, PROBE_HEADER, PROBE_MAIL_SUBJECT, probeAckText,
  type ChannelAccountView, type InboundItemView, type MailboxView, type ProbeMarkerKeyRing,
} from '@jeeta/contracts';
import { checkMailProbe } from '@jeeta/contracts/probe-marker';
import { RealScheduler, SystemClock, UuidV7Generator, ok } from '@jeeta/kernel';
import type { GreenMail } from '@jeeta/test-kit';
import { bareIds, parseHeaderBlock } from '../../src/adapters/outbound/mail-client/mail-headers';

export const BUSINESS = 'business@example.com';
export const PROBE = 'probe@example.org';
const BUSINESS_ID = '01900000-0000-7000-8000-0000000000b1';
const PROBE_ROW_ID = '01900000-0000-7000-8000-0000000000b2';
const ACCOUNT_ID = '01900000-0000-7000-8000-0000000000c1';
const T = '2026-10-02T00:00:00.000Z';
const silent = { debug: () => undefined, info: () => undefined, warn: () => undefined, error: () => undefined, child: () => silent };

export interface BusinessStandIn {
  ring(): ProbeMarkerKeyRing | null;
  /** Every verified probe mail the business answered: its run, turn and how many References it carried. */
  received: Array<{ runId: string; turn: number; references: number }>;
  stop(): Promise<void>;
}

const mailbox = (role: 'BUSINESS' | 'PROBE'): MailboxView => ({
  id: role === 'BUSINESS' ? BUSINESS_ID : PROBE_ROW_ID, role, address: role === 'BUSINESS' ? BUSINESS : PROBE, displayName: role === 'BUSINESS' ? 'İşletme' : 'Prob',
  status: 'ACTIVE', probesMailboxId: role === 'PROBE' ? BUSINESS_ID : null, probeCounterpartAddress: role === 'BUSINESS' ? PROBE : BUSINESS,
  smtp: role === 'BUSINESS' ? { host: 'smtp.example.com', port: 465, secure: true, user: BUSINESS } : null,
  imap: role === 'BUSINESS' ? { host: 'imap.example.com', port: 993, secure: true, user: BUSINESS } : null,
  inboundPolicy: 'ALL_SENDERS', paused: null, verifiedAt: T, authResultsPresent: true, hasCredentials: role === 'BUSINESS', createdAt: T, updatedAt: T,
});
const account: ChannelAccountView = {
  id: ACCOUNT_ID, kind: 'EMAIL', transport: 'smtp-imap', role: 'BUSINESS', address: { kind: 'EMAIL', value: BUSINESS }, displayName: 'İşletme',
  probeCounterpart: { kind: 'EMAIL', value: PROBE }, status: 'ACTIVE', automationMode: 'AUTO',
  capabilities: { inbound: 'push', messageIds: 'provider', echoes: false, canInitiate: false, receipts: false, maxConcurrentSends: 1, maxTextLength: 20000, maxSettleMs: 120_000 },
  aiEnabled: true, aiEnabledAt: T, updatedAt: T,
};
const inboundItem = (runId: string, turn: number, messageId: string, uid: number): InboundItemView => ({
  direction: 'inbound', id: new UuidV7Generator(new SystemClock()).next(), mailboxId: BUSINESS_ID, folder: 'INBOX', itemKey: `1:${uid}`, dedupKey: `d${uid}`,
  messageId, syncMode: 'CONTINUE', source: 'imap-sweep', state: 'FORWARDED', reason: null, reasonDetail: null, duplicateOfItemId: null,
  duplicateOfTurnId: null, kind: null, authVerdict: null, automationCode: null, firstContact: null, errorCount: 0, lastError: null,
  fromAddress: PROBE, fromName: null, subject: PROBE_MAIL_SUBJECT, receivedAt: new Date().toISOString(), probeRunId: runId, probeTurn: turn,
  turnId: null, conversationId: null, republishCount: 0, forwardedAt: null, ingestedAt: null, createdAt: T, updatedAt: T,
});

export async function startBusinessStandIn(o: { natsUrl: string; seeds: { mail: Uint8Array; conversation: Uint8Array }; tenantId: string; gm: GreenMail }): Promise<BusinessStandIn> {
  const clock = new SystemClock();
  const ids = new UuidV7Generator(clock);
  const bus = (service: 'mail' | 'conversation', seed: Uint8Array): NatsMessageBus =>
    createNatsBus({ service, instance: `${service}-stand-in`, servers: o.natsUrl, nkeySeed: seed, tenantId: o.tenantId, clock, ids, scheduler: new RealScheduler(), logger: silent });
  const mail = bus('mail', o.seeds.mail);
  const conversation = bus('conversation', o.seeds.conversation);
  mail.start();
  conversation.start();
  await Promise.all([mail.firstConnect(), conversation.firstConnect()]);

  let ring: ProbeMarkerKeyRing | null = null;
  const ledger: InboundItemView[] = [];
  const received: BusinessStandIn['received'] = [];
  const subs = await Promise.all([
    mail.handle('v2.mail.q.mailboxes', () => Promise.resolve(ok({ mailboxes: [mailbox('BUSINESS'), mailbox('PROBE')] }))),
    mail.handle('v2.mail.cmd.set-probe-marker-keys', (req) => {
      ring = req.data.ring;
      return Promise.resolve(ok({ activeKid: req.data.ring.activeKid, storedKids: req.data.ring.keys.map((k) => k.kid) }));
    }),
    mail.handle('v2.mail.q.ledger', (req) => Promise.resolve(ok({ items: ledger.filter((i) => i.probeRunId === req.data.probeRunId), nextCursor: null }))),
    conversation.handle('v2.conversation.q.accounts', () => Promise.resolve(ok({ accounts: [account] }))),
  ]);
  const by = { kind: 'service' as const, id: 'conversation' as const };
  await conversation.kvPut('v2-control', 'aiMode', JSON.stringify({ mode: 'ON', at: clock.wallNowIso(), by, reason: null }));
  await conversation.kvPut('v2-control', 'sendsHalted', JSON.stringify({ halted: false, at: clock.wallNowIso(), by, reason: null }));

  const smtp = createTransport({ host: o.gm.host, port: o.gm.smtpPort, secure: false, ignoreTLS: true, logger: false });
  const imap = new ImapFlow({ host: o.gm.host, port: o.gm.imapPort, secure: false, doSTARTTLS: false, auth: { user: BUSINESS, pass: 'x' }, logger: false });
  imap.on('error', () => undefined);
  await imap.connect();
  const handled = new Set<number>();
  let running = true;

  const answer = async (uid: number, source: string): Promise<void> => {
    const head = source.slice(0, Math.max(0, source.indexOf('\r\n\r\n')));
    const h = parseHeaderBlock(head);
    const fromAddress = (/<([^>]+)>/.exec(h.get('from') ?? '')?.[1] ?? h.get('from') ?? '').toLowerCase();
    const keys = (ring?.keys ?? []).map((k) => ({ kid: k.kid, key: new Uint8Array(Buffer.from(k.keyBase64, 'base64')) }));
    const verdict = checkMailProbe(keys, {
      header: h.get(PROBE_HEADER.toLowerCase()) ?? null, parties: { from: fromAddress, to: BUSINESS }, receivedAtMs: Date.now(),
      probeAddress: PROBE, dkimOrDmarcPass: true,                       // the stand-in plays a provider that stamps a pass
    });
    if (!verdict.ok) return;
    const { runId, turn, depth } = verdict.marker;
    const messageId = bareIds(h.get('message-id'))[0] ?? '';
    const references = bareIds(h.get('references'));
    ledger.push(inboundItem(runId, turn, messageId, uid));
    received.push({ runId, turn, references: references.length });
    await smtp.sendMail({
      from: BUSINESS, to: PROBE, subject: `Re: ${PROBE_MAIL_SUBJECT}`, inReplyTo: `<${messageId}>`, references: [...references, messageId].map((r) => `<${r}>`),
      headers: { [PROBE_ECHO_HEADER]: `run=${runId}; turn=${turn}`, 'Auto-Submitted': 'auto-replied' },
      text: depth === 'transport' ? `Merhaba.\n${probeAckText(runId)}` : 'Fener kodumuz MAVI-KESTANE-42.',
    });
  };

  const loop = (async () => {
    while (running) {
      try {
        const lock = await imap.getMailboxLock('INBOX');
        try {
          await imap.noop();
          const uids = await imap.search({ all: true }, { uid: true });
          const fresh = (Array.isArray(uids) ? uids : []).filter((u) => !handled.has(u));
          const sources: Array<{ uid: number; source: string }> = [];
          if (fresh.length > 0) {
            for await (const m of imap.fetch(fresh, { uid: true, source: true }, { uid: true })) sources.push({ uid: m.uid, source: m.source?.toString('utf8') ?? '' });
          }
          for (const s of sources) { handled.add(s.uid); await answer(s.uid, s.source); }
        } finally {
          lock.release();
        }
      } catch {
        // GreenMail restarting or the connection dropped: the next round tries again
      }
      await new Promise((r) => setTimeout(r, 500));
    }
  })();

  return {
    ring: () => ring,
    received,
    stop: async () => {
      running = false;
      await loop;
      await Promise.all(subs.map((s) => s.stop()));
      await imap.logout().catch(() => imap.close());
      smtp.close();
      await mail.close();
      await conversation.close();
    },
  };
}
```


- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/monitor exec jest --config jest.contract.config.cjs --runInBand test/component/email-probe.component.spec.ts`
Expected: PASS, 4 tests, in about 2–3 minutes (the 60 s warm-up dominates): the ring reaches the stand-in within the first `monitor.probe-keys` round; `probe_secrets` holds an `s1.` sealed value without the password; `monitor.probe-imap` turns `up`; the transport run `PASSED` with its three steps and an `EMAIL ok` dead-man ping; the full run `PASSED` with References counts `0, 2, 4` on the three probe mails. Then `docker ps -aq --filter label=jeeta-v2-test=1` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add services/monitor/test/support/business-stand-in.ts services/monitor/test/component/email-probe.component.spec.ts
git commit -m "test(v2-monitor): prove the e-mail probe's pass path over NATS, PostgreSQL and GreenMail"
```

---

### Task 8: The agent's scripted-model base URL (E4)

Spec §13.1 layer 5 ("betikli LLM"); contracts §6.4(a) + E4. Plan 08's `AnthropicLlmAdapter` already takes an optional `baseURL` for its stub-server tests; the compose smoke needs the running agent to call a scripted Messages API, so the setting becomes an env key that production refuses. The model id still comes from `AGENT_MODEL`; the key file is still required for the adapter to be "configured" (the smoke gives it a dummy file).

**Files:**
- Modify: `v2/services/agent/src/composition/config.ts`, `v2/services/agent/src/composition/wiring.ts`, `v2/services/agent/src/composition/main.ts`, `v2/deploy/env/agent.env.example`, `docs/v2/contracts.md` (§6.4(a): E4)
- Test: `v2/services/agent/src/composition/config.base-url.spec.ts`

**Interfaces:**
- Consumes: plan 08 — `AgentEnvSchema`, `type AgentEnv` (`v2/services/agent/src/composition/config.ts`), `configureAgentApp(config, o?)` and its `new AnthropicLlmAdapter({ apiKey, effort, breakerFailures, clock })` call (`wiring.ts`), `AnthropicLlmOptions.baseURL?: string` (`v2/services/agent/src/adapters/outbound/anthropic/anthropic-llm.adapter.ts`); `loadConfig(schema, env?)` from `@jeeta/platform`.
- Produces: env key `AGENT_LLM_BASE_URL` (optional http(s) URL; empty = unset), `loadAgentConfig(env?: Record<string, string | undefined>): AgentEnv`.

- [ ] **Step 1: Write the failing test**

`v2/services/agent/src/composition/config.base-url.spec.ts`:

```ts
import { AgentEnvSchema, loadAgentConfig } from './config';

const base = { NATS_URL: 'nats://nats:4222', NATS_NKEY_SEED_FILE: '/run/secrets/nats_seed', DATABASE_URL_FILE: '/run/secrets/database_url', AGENT_MODEL: 'claude-opus-5-5' };

describe('AGENT_LLM_BASE_URL (E4)', () => {
  it('is unset by default and when the template leaves it empty', () => {
    expect(AgentEnvSchema.parse(base).AGENT_LLM_BASE_URL).toBeUndefined();
    expect(AgentEnvSchema.parse({ ...base, AGENT_LLM_BASE_URL: '' }).AGENT_LLM_BASE_URL).toBeUndefined();
  });
  it('takes an http(s) URL and nothing else', () => {
    expect(AgentEnvSchema.parse({ ...base, AGENT_LLM_BASE_URL: 'http://llm-stub:8080' }).AGENT_LLM_BASE_URL).toBe('http://llm-stub:8080');
    expect(AgentEnvSchema.safeParse({ ...base, AGENT_LLM_BASE_URL: 'ftp://llm-stub' }).success).toBe(false);
  });
  it('is refused in production, naming the key and not the value', () => {
    expect(() => loadAgentConfig({ ...base, NODE_ENV: 'production', AGENT_LLM_BASE_URL: 'http://llm-stub:8080' })).toThrow(/AGENT_LLM_BASE_URL/);
    expect(() => loadAgentConfig({ ...base, NODE_ENV: 'production', AGENT_LLM_BASE_URL: 'http://llm-stub:8080' })).not.toThrow(/llm-stub/);
    expect(loadAgentConfig({ ...base, NODE_ENV: 'test', AGENT_LLM_BASE_URL: 'http://llm-stub:8080' }).AGENT_LLM_BASE_URL).toBe('http://llm-stub:8080');
    expect(loadAgentConfig({ ...base, NODE_ENV: 'production' }).AGENT_LLM_BASE_URL).toBeUndefined();
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/agent test -- src/composition/config.base-url.spec.ts`
Expected: FAIL — `TypeError: (0 , _config.loadAgentConfig) is not a function` (and the URL case: `expect(received).toBe(expected)`, received `undefined`).

- [ ] **Step 3: Implement**

In `v2/services/agent/src/composition/config.ts`:

1. Replace `import { BaseEnvSchema, DatabaseEnvSchema } from '@jeeta/platform';` with `import { BaseEnvSchema, DatabaseEnvSchema, loadConfig } from '@jeeta/platform';`.
2. After the line `  AGENT_CONTROL_POLL_MS: z.coerce.number().int().min(250).max(5000).default(1000),` insert:
   ```ts
     /** Tests and the compose smoke only: the Messages API base URL of a scripted stand-in (spec §13.1 layer 5
      *  "betikli LLM"). Refused when NODE_ENV=production; empty = the public API. */
     AGENT_LLM_BASE_URL: z.preprocess((v) => (v === '' ? undefined : v), z.url({ protocol: /^https?$/ }).optional()),
   ```
3. Append at the end of the file:
   ```ts
   /** The only reader of the environment (spec §6.1). E4: a scripted model is never reachable from production. */
   export function loadAgentConfig(env?: Record<string, string | undefined>): AgentEnv {
     const config = loadConfig(AgentEnvSchema, env);
     if (config.NODE_ENV === 'production' && config.AGENT_LLM_BASE_URL !== undefined) {
       throw new Error('AGENT_LLM_BASE_URL is refused when NODE_ENV=production (contracts §6.4(a), E4)');
     }
     return config;
   }
   ```

In `v2/services/agent/src/composition/main.ts`: replace `import { AgentEnvSchema } from './config';` with `import { loadAgentConfig } from './config';`, replace `  const config = loadConfig(AgentEnvSchema);` with `  const config = loadAgentConfig();`, and replace `import { bootstrapService, loadConfig } from '@jeeta/platform';` with `import { bootstrapService } from '@jeeta/platform';`.

In `v2/services/agent/src/composition/wiring.ts`, replace

```ts
        effort: config.AGENT_EFFORT ?? null, breakerFailures: config.AGENT_BREAKER_FAILURES, clock,
      })
```

with

```ts
        effort: config.AGENT_EFFORT ?? null, breakerFailures: config.AGENT_BREAKER_FAILURES, clock,
        ...(config.AGENT_LLM_BASE_URL === undefined ? {} : { baseURL: config.AGENT_LLM_BASE_URL }),
      })
```

In `v2/deploy/env/agent.env.example`, append:

```dotenv
# Tests and the compose smoke only (a scripted Messages API); refused when NODE_ENV=production. Leave empty.
AGENT_LLM_BASE_URL=
```

In `docs/v2/contracts.md` §6.4(a) `AgentEnvSchema`, insert the E4 lines after `AGENT_CONTROL_POLL_MS`.

- [ ] **Step 4: Run it and see it pass**

```bash
pnpm --filter @jeeta/agent test -- src/composition
pnpm --filter @jeeta/agent exec tsc -p tsconfig.json --noEmit
pnpm exec tsc -b services/agent/tsconfig.build.json
```

Expected: PASS — 3 new tests and plan 08's `config.spec.ts`; the agent's architecture and env-parity tests stay green (the template now carries `AGENT_LLM_BASE_URL=`); both compilations exit 0.

- [ ] **Step 5: Commit**

```bash
git add services/agent/src/composition/config.ts services/agent/src/composition/config.base-url.spec.ts services/agent/src/composition/main.ts services/agent/src/composition/wiring.ts deploy/env/agent.env.example ../docs/v2/contracts.md
git commit -m "feat(v2-agent): point the model client at a scripted Messages API outside production"
```

---

### Task 9: Console groundwork — the `conversations` route, the sentences for every code, the route coverage, the fixtures

Spec §7.8 ("Neden kodları ham basılmaz", "Konuşmalar"), §6.4 (a code becomes a sentence), §3 B5 (every unanswered message shows why); contracts §6.3 vocabularies (`NO_REPLY_REASONS` and their sub-codes, `PENDING_REASONS`, `ATTENTION_KINDS`, `PAUSE_REASONS`, `REPLY_POLICY_CODES`), §6.2 (`MAILBOX_LANE_REASONS`, `MAIL_OUTCOME_CODES`), §1.7 (the `CONV_`, `MAIL_`, `AGENT_` codes), §7.3 (`HTTP_ROUTES`), §6.6(h) "Alert payload" (links `/conversations/<id>` and `/conversations?attention=1`, spec problem 3). The router stays library-free (plan 04): one `go(path)` that pushes the state and fires the `popstate` every listener already handles.

**Files:**
- Modify: `v2/console/src/shell/router.ts` (whole file below), `v2/console/src/shell/AppShell.tsx` (the `NAV` table), `v2/console/src/core/error-text.ts`, `v2/console/src/core/error-text.test.ts`, `v2/console/src/test/fixtures.ts`, `v2/console/src/test/fixtures.test.ts`
- Create: `v2/console/src/conversations/reason-text.ts`, `v2/console/src/test/fake-api.ts`
- Test: `v2/console/src/shell/router.test.ts`, `v2/console/src/conversations/reason-text.test.ts`, `v2/console/src/api/routes-coverage.test.ts`

**Interfaces:**
- Consumes: plan 04 — `ApiClient`, `ApiError(status, code, details, requestId)` (`v2/console/src/api/http-client.ts`), `errorText` (`core/error-text.ts`), `ROUTE_PATH`, `Route`, `routeOf`, `useRoute` (`shell/router.ts`), `AppShell` `NAV`, `T0`, `OPERATOR_ID`, `settingsView` (`test/fixtures.ts`); plan 07 — the KVKK gate of E10 (`SettingsView.kvkkTransferConfirmedAt: string | null` (ISO time) / `kvkkTransferConfirmedBy: string | null` (the operator's id), the sub-code `KVKK_NOT_CONFIRMED` of `AUTOMATION_SUPPRESSED{…}` and `SEND_FAILED{…}`, the reply-policy code `KVKK_NOT_CONFIRMED`, the error code `CONV_KVKK_NOT_CONFIRMED`); `HTTP_ROUTES`, `requiresStepUp`, `NO_REPLY_REASONS`, `ATTENTION_KINDS`, `PENDING_REASONS`, `PAUSE_REASONS`, `REPLY_POLICY_CODES`, `MAILBOX_LANE_REASONS`, `ConversationViewSchema`, `TurnViewSchema`, `ChannelAccountViewSchema`, `MailboxViewSchema`, `MailboxHealthViewSchema`, `RPC`, `type NoReply`, `type TurnView`, `type ConversationView`, `type ChannelAccountView`, `type ContactView`, `type MailboxView`, `type MailboxHealthView` from `@jeeta/contracts`.
- Produces: `type Route = 'board' | 'conversations' | 'setup'`, `ROUTE_PATH.conversations = '/conversations'`, `conversationIdOf(pathname): string | null`, `attentionOf(search): boolean`, `conversationPath(id, attention): string`, `go(path): void`, `useLocation(): { pathname; search }`; `UNKNOWN_DETAIL`, `noReplyText(n: NoReply): string`, `pendingText(r)`, `attentionText(kind, code)`, `pauseReasonText(r)`, `policyRefusalText(code)`, `laneReasonText(r)`, `loginErrorText(code)`, `authorLabel(a)`, `outboundStatusLabel(s)`, `hopLabel(hop)`; `fakeApi(replies)`, `apiError(code, status?, details?)`; fixtures `CONVERSATION_ID`, `ACCOUNT_ID`, `CONTACT_ID`, `contactView`, `conversationView`, `accountView`, `turnView`, `historyReply`, `getReply`, `mailboxView`, `mailboxHealthView`, `profileReply`, `knowledgeDoc`, `SCREEN_SUBJECTS`.

- [ ] **Step 1: Write the failing tests**

`v2/console/src/shell/router.test.ts`:

```ts
import { afterEach, describe, expect, it } from 'vitest';
import { attentionOf, conversationIdOf, conversationPath, go, routeOf } from './router';

const ID = '01900000-0000-7000-8000-00000000c001';
afterEach(() => { window.history.replaceState(null, '', '/'); });

describe('router (spec §7.8; the alert links of contracts §6.6(h))', () => {
  it('maps the three screens; the conversation links are the ones the monitor alerts carry', () => {
    expect([routeOf('/'), routeOf('/kurulum'), routeOf('/conversations'), routeOf(`/conversations/${ID}`), routeOf('/anything')])
      .toEqual(['board', 'setup', 'conversations', 'conversations', 'board']);
    expect(conversationIdOf(`/conversations/${ID}`)).toBe(ID);
    expect(conversationIdOf('/conversations/not-an-id')).toBeNull();
    expect(conversationIdOf(`/conversations/${ID}/x`)).toBeNull();
    expect(attentionOf('?attention=1')).toBe(true);
    expect(attentionOf('?attention=0')).toBe(false);
    expect(conversationPath(ID, true)).toBe(`/conversations/${ID}?attention=1`);
    expect(conversationPath(null, false)).toBe('/conversations');
  });
  it('go() pushes the path once and tells every listener', () => {
    let pops = 0;
    const on = (): void => { pops += 1; };
    window.addEventListener('popstate', on);
    go('/conversations?attention=1');
    go('/conversations?attention=1');
    window.removeEventListener('popstate', on);
    expect(`${window.location.pathname}${window.location.search}`).toBe('/conversations?attention=1');
    expect(pops).toBe(1);
  });
});
```

`v2/console/src/conversations/reason-text.test.ts`:

```ts
import { describe, expect, it } from 'vitest';
import { ATTENTION_KINDS, MAILBOX_LANE_REASONS, NO_REPLY_REASONS, PAUSE_REASONS, PENDING_REASONS, REPLY_POLICY_CODES } from '@jeeta/contracts';
import { errorText } from '../core/error-text';
import {
  UNKNOWN_DETAIL, attentionText, laneReasonText, loginErrorText, noReplyText, outboundStatusLabel, pauseReasonText, pendingText, policyRefusalText,
} from './reason-text';

const at = '2026-10-02T12:00:00.000Z';
const NO_CODE = ['EMPTY_TEXT', 'OPTED_OUT', 'ACCOUNT_AI_OFF', 'AI_OFF', 'RESTORE_HOLD', 'PAUSED', 'CHANNEL_HUMAN_ONLY', 'SENDS_HALTED', 'STALE', 'TOO_LATE', 'CONVERSATION_CLOSED', 'REPLY_WINDOW_CLOSED', 'TEXT_TOO_LONG'];

describe('reason sentences (spec §3 B5, §7.8: a code is never printed raw)', () => {
  it('every no-reply reason, every pending reason, attention kind, pause reason and lane reason has a Turkish sentence', () => {
    for (const reason of NO_REPLY_REASONS) {
      const text = noReplyText({ reason, code: NO_CODE.includes(reason) ? null : 'X_UNKNOWN', at });
      expect(text).not.toContain(reason);
      expect(text).not.toBe(UNKNOWN_DETAIL);
    }
    for (const r of PENDING_REASONS) expect(pendingText(r)).not.toContain(r);
    for (const k of ATTENTION_KINDS) expect(attentionText(k, null)).not.toContain(k);
    for (const p of PAUSE_REASONS) expect(pauseReasonText(p)).not.toContain(p);
    for (const l of MAILBOX_LANE_REASONS) expect(laneReasonText(l)).not.toContain(l);
    for (const c of REPLY_POLICY_CODES) expect(policyRefusalText(c)).not.toContain(c);
  });
  it('a known sub-code is explained; an unknown one says so without printing it', () => {
    expect(noReplyText({ reason: 'AUTOMATION_SUPPRESSED', code: 'FIRST_CONTACT_UNAUTHENTICATED', at })).toBe('Otomatik yanıt verilmedi: ilk temas ve gönderen doğrulanamadı; ilk yanıtı bir insan verir.');
    expect(noReplyText({ reason: 'DECLINE', code: 'MODEL_EMPTY', at })).toBe('AI yanıt vermedi: model sessiz kalmayı seçti.');
    // Spec §7.3 "KVKK kapısı" (E10): held at ingest, refused by the reply policy, denied at the send fence — a sentence each.
    expect(noReplyText({ reason: 'AUTOMATION_SUPPRESSED', code: 'KVKK_NOT_CONFIRMED', at })).toBe('Otomatik yanıt verilmedi: KVKK beyanı ya da aydınlatma bağlantısı kayıtlı değil; müşteri mesajını bir insan yanıtlar.');
    expect(noReplyText({ reason: 'SEND_FAILED', code: 'KVKK_NOT_CONFIRMED', at })).toBe('Yanıt gönderilemedi: KVKK beyanı ya da aydınlatma bağlantısı kayıtlı değil.');
    expect(policyRefusalText('KVKK_NOT_CONFIRMED')).toBe('KVKK beyanı ya da aydınlatma bağlantısı kayıtlı değil; AI müşteriye yanıt veremez.');
    const odd = noReplyText({ reason: 'SEND_FAILED', code: 'SOMETHING_NEW', at });
    expect(odd).toBe(`Yanıt gönderilemedi (${UNKNOWN_DETAIL}).`);
    expect(odd).not.toContain('SOMETHING_NEW');
  });
  it('an outbound turn that did not certainly go out never reads as sent', () => {
    expect(outboundStatusLabel('SENT')).toBe('gönderildi');
    for (const s of ['PENDING', 'FAILED', 'UNCONFIRMED', 'DELIVERY_FAILED'] as const) expect(outboundStatusLabel(s)).not.toBe('gönderildi');
  });
  it('the probe mailbox login codes of set-probe-mailbox read as sentences', () => {
    expect(loginErrorText('SMTP_535')).toBe('SMTP sunucusu girişi reddetti.');
    expect(loginErrorText('SMTP_421')).toBe('SMTP sunucusu geçici bir hata verdi.');
    expect(loginErrorText('IMAP_AUTH')).toBe('IMAP kullanıcı adı ya da parola reddedildi.');
    expect(loginErrorText('NEVER_SEEN')).toBe(UNKNOWN_DETAIL);
  });
  it('the mail, conversation and agent error codes have sentences too', () => {
    for (const code of ['MAIL_SMTP_AUTH_FAILED', 'MAIL_V1_EXCLUSIVITY_NOT_CONFIRMED', 'MAIL_HOST_FORBIDDEN', 'CONV_POLICY_REFUSED', 'CONV_NOTHING_TO_ANSWER', 'CONV_CONFIRMATION_REQUIRED', 'CONV_KVKK_NOT_CONFIRMED', 'AGENT_KNOWLEDGE_DOC_PROTECTED', 'COMMON_IDEMPOTENCY_MISMATCH']) {
      expect(errorText(code)).not.toBe('Beklenmeyen bir hata oluştu.');
    }
  });
});
```

`v2/console/src/api/routes-coverage.test.ts`:

```ts
// E6: the screens of plan 09 call only subjects that have an HTTP route; the gateway needs no new code.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { HTTP_ROUTES, requiresStepUp } from '@jeeta/contracts';
import { SCREEN_SUBJECTS } from '../test/fixtures';

const SRC = join(__dirname, '..');
const walk = (dir: string): string[] => readdirSync(dir).flatMap((n) => {
  const p = join(dir, n);
  return statSync(p).isDirectory() ? walk(p) : /\.tsx?$/.test(n) && !/\.test\.tsx?$/.test(n) ? [p] : [];
});

describe('routes of the conversation and set-up screens (contracts §7.3, E6)', () => {
  it('every subject the screens call has exactly one route', () => {
    for (const s of SCREEN_SUBJECTS) expect(HTTP_ROUTES.filter((r) => r.subject === s)).toHaveLength(1);
  });
  it('the screens call no subject outside that list', () => {
    const called = new Set<string>();
    for (const dir of ['conversations', 'setup', 'board']) {
      for (const f of walk(join(SRC, dir))) for (const m of readFileSync(f, 'utf8').matchAll(/\.call\(\s*'(v2\.[a-z]+\.(?:cmd|q)\.[a-z-]+)'/g)) called.add(m[1] ?? '');
    }
    const plan04 = ['v2.monitor.q.alert-channels', 'v2.monitor.cmd.set-alert-channel', 'v2.monitor.cmd.test-alert', 'v2.auth.q.me', 'v2.auth.cmd.change-password',
      'v2.auth.cmd.totp-enrol', 'v2.auth.cmd.totp-enable', 'v2.auth.cmd.record-risk-acceptance', 'v2.monitor.cmd.ack-incident', 'v2.monitor.cmd.set-maintenance',
      'v2.monitor.cmd.run-probe', 'v2.monitor.cmd.dlq-redrive'];
    expect([...called].filter((s) => !(SCREEN_SUBJECTS as readonly string[]).includes(s) && !plan04.includes(s))).toEqual([]);
  });
  it('the step-up flags the screens rely on (spec §7.1)', () => {
    expect(requiresStepUp('v2.conversation.cmd.global-stop', {})).toBe(false);
    expect(requiresStepUp('v2.conversation.cmd.global-resume', {})).toBe(true);
    expect(requiresStepUp('v2.conversation.cmd.set-account-ai', { enabled: true })).toBe(true);
    expect(requiresStepUp('v2.conversation.cmd.set-account-ai', { enabled: false })).toBe(false);
    expect(requiresStepUp('v2.conversation.cmd.operator-send', {})).toBe(false);
    for (const s of ['v2.mail.cmd.connect-mailbox', 'v2.mail.cmd.update-mailbox', 'v2.monitor.cmd.set-probe-mailbox', 'v2.agent.cmd.upsert-knowledge-doc', 'v2.conversation.cmd.enable-ai']) {
      expect(requiresStepUp(s, {})).toBe(true);
    }
  });
});
```

In `v2/console/src/test/fixtures.test.ts`, replace the import line

```ts
import { HttpSessionResponseSchema, MonitorSnapshotSchema, SettingsViewSchema } from '@jeeta/contracts';
```

with

```ts
import { HttpSessionResponseSchema, MonitorSnapshotSchema, RPC, SettingsViewSchema } from '@jeeta/contracts';
```

and append inside the `describe` block:

```ts
  it('the conversation, mailbox and agent builders are valid replies too', () => {
    const conv = conversationView();
    expect(RPC['v2.conversation.q.get'].response.safeParse(getReply(conv)).success).toBe(true);
    expect(RPC['v2.conversation.q.history'].response.safeParse(historyReply(conv, [turnView(), turnView({ direction: 'OUTBOUND', author: 'AI', status: 'SENT' })])).success).toBe(true);
    expect(RPC['v2.mail.q.mailboxes'].response.safeParse({ mailboxes: [mailboxView()] }).success).toBe(true);
    expect(RPC['v2.mail.q.mailbox-health'].response.safeParse(mailboxHealthView()).success).toBe(true);
    expect(RPC['v2.agent.q.profile'].response.safeParse(profileReply()).success).toBe(true);
    expect(RPC['v2.agent.q.knowledge'].response.safeParse({ docs: [knowledgeDoc()] }).success).toBe(true);
    expect(RPC['v2.conversation.q.accounts'].response.safeParse({ accounts: [accountView()] }).success).toBe(true);
  });
```

and add `accountView, conversationView, getReply, historyReply, knowledgeDoc, mailboxHealthView, mailboxView, profileReply, turnView` to its import from `./fixtures`.

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/console exec vitest run src/shell/router.test.ts src/conversations/reason-text.test.ts src/api/routes-coverage.test.ts src/test/fixtures.test.ts`
Expected: FAIL — `does not provide an export named 'attentionOf'` (router), `Failed to resolve import "./reason-text"`, `does not provide an export named 'SCREEN_SUBJECTS'` / `'conversationView'`.

- [ ] **Step 3: Implement**

`v2/console/src/shell/router.ts` (replaces plan 04's file):

```ts
import { useCallback, useEffect, useState } from 'react';

export type Route = 'board' | 'conversations' | 'setup';
export const ROUTE_PATH: Readonly<Record<Route, string>> = { board: '/', conversations: '/conversations', setup: '/kurulum' };
const UUID_V7_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

export const routeOf = (pathname: string): Route =>
  pathname === ROUTE_PATH.setup ? 'setup'
    : pathname === ROUTE_PATH.conversations || pathname.startsWith(`${ROUTE_PATH.conversations}/`) ? 'conversations'
      : 'board';

/** `/conversations/<id>` — the link a monitor alert carries (contracts §6.6(h)); anything else is no conversation. */
export function conversationIdOf(pathname: string): string | null {
  const prefix = `${ROUTE_PATH.conversations}/`;
  const rest = pathname.startsWith(prefix) ? pathname.slice(prefix.length) : '';
  return UUID_V7_RE.test(rest) ? rest : null;
}
/** `/conversations?attention=1` opens the "insan bekliyor" list. */
export const attentionOf = (search: string): boolean => new URLSearchParams(search).get('attention') === '1';
export const conversationPath = (id: string | null, attention: boolean): string =>
  `${ROUTE_PATH.conversations}${id === null ? '' : `/${id}`}${attention ? '?attention=1' : ''}`;

/** In-app navigation without a router library: pushState, then the popstate every listener already handles. */
export function go(path: string): void {
  if (`${window.location.pathname}${window.location.search}` === path) return;
  window.history.pushState(null, '', path);
  window.dispatchEvent(new PopStateEvent('popstate'));
}

const readLocation = (): { pathname: string; search: string } => ({ pathname: window.location.pathname, search: window.location.search });

export function useLocation(): { pathname: string; search: string } {
  const [loc, setLoc] = useState(readLocation);
  useEffect(() => {
    const onPop = (): void => setLoc(readLocation());
    window.addEventListener('popstate', onPop);
    return () => window.removeEventListener('popstate', onPop);
  }, []);
  return loc;
}

export function useRoute(): [Route, (r: Route) => void] {
  const { pathname } = useLocation();
  const navigate = useCallback((r: Route) => go(ROUTE_PATH[r]), []);
  return [routeOf(pathname), navigate];
}
```

In `v2/console/src/shell/AppShell.tsx`, replace

```tsx
  { route: 'board', label: 'Canlı pano' },
  { route: 'setup', label: 'Kurulum' },
```

with

```tsx
  { route: 'board', label: 'Canlı pano' },
  { route: 'conversations', label: 'Konuşmalar' },
  { route: 'setup', label: 'Kurulum' },
```

In `v2/console/src/core/error-text.ts`, replace the line
`  MONITOR_NOT_INDEPENDENT: 'Alarm e-postası iş posta kutusundan farklı bir sağlayıcıda olmalı.',`
with
`  MONITOR_NOT_INDEPENDENT: 'Bu posta kutusu iş posta kutusundan farklı bir sağlayıcıda olmalı (alarm e-postası ve prob kutusu için).',`
and insert before the closing `};` of `TEXT`:

```ts
  COMMON_IDEMPOTENCY_MISMATCH: 'Bu işlem farklı bilgilerle zaten gönderildi; sayfayı yenileyip yeniden deneyin.',
  MAIL_MAILBOX_NOT_FOUND: 'Posta kutusu bulunamadı.',
  MAIL_MAILBOX_EXISTS: 'Bu adres zaten bağlı.',
  MAIL_ROLE_NOT_SENDABLE: 'Prob posta kutusundan gönderim yapılmaz, doğrulanmaz ve duraklatılmaz.',
  MAIL_INVALID_ADDRESS: 'E-posta adresi geçersiz.',
  MAIL_HOST_FORBIDDEN: 'Bu sunucu adresine bağlanmaya izin verilmiyor (yerel ya da özel ağ adresi).',
  MAIL_SMTP_CONNECT_FAILED: 'SMTP sunucusuna bağlanılamadı.',
  MAIL_SMTP_AUTH_FAILED: 'SMTP kullanıcı adı ya da parola reddedildi.',
  MAIL_IMAP_CONNECT_FAILED: 'IMAP sunucusuna bağlanılamadı.',
  MAIL_IMAP_AUTH_FAILED: 'IMAP kullanıcı adı ya da parola reddedildi.',
  MAIL_LOGIN_CAP_REACHED: 'Saatlik giriş sınırına ulaşıldı; biraz sonra yeniden deneyin.',
  MAIL_V1_EXCLUSIVITY_NOT_CONFIRMED: 'Bu posta kutusunun eski sisteme bağlı olmadığını onaylayın.',
  MAIL_PROBE_TARGET_INVALID: 'Prob kutusu yalnız etkin bir iş posta kutusuna bağlanabilir.',
  MAIL_INBOUND_ITEM_NOT_FOUND: 'Gelen ileti bulunamadı.',
  MAIL_INBOUND_ITEM_NOT_RETRIABLE: 'Bu ileti yeniden işlenemez.',
  MAIL_SECRET_UNREADABLE: 'Kayıtlı parola açılamadı; parolayı yeniden girin.',
  CONV_CONVERSATION_NOT_FOUND: 'Konuşma bulunamadı.',
  CONV_ACCOUNT_NOT_FOUND: 'Kanal hesabı bulunamadı.',
  CONV_TURN_NOT_FOUND: 'Mesaj bulunamadı.',
  CONV_CONTACT_NOT_FOUND: 'Kişi bulunamadı.',
  CONV_POLICY_REFUSED: 'Gönderim kurallara takıldı.',
  CONV_CONFIRMATION_REQUIRED: 'Bu işlem için ayrıca onay gerekiyor.',
  CONV_KVKK_NOT_CONFIRMED: 'KVKK beyanı ya da aydınlatma metni bağlantısı kayıtlı değil: müşteri mesajlarını AI yanıtlamaz, bir insan yanıtlar. Kurulum’daki "KVKK beyanı" bölümüne bakın.',
  CONV_CONVERSATION_CLOSED: 'Konuşma kapalı.',
  CONV_NOTHING_TO_ANSWER: 'Bu konuşmada yanıtlanacak bir müşteri mesajı yok.',
  AGENT_PROFILE_NOT_FOUND: 'AI profili bulunamadı.',
  AGENT_KNOWLEDGE_DOC_NOT_FOUND: 'Belge bulunamadı.',
  AGENT_KNOWLEDGE_DOC_PROTECTED: 'Bu belge gözetim probunun belgesidir; değiştirilemez ve silinemez.',
```

In `v2/console/src/core/error-text.test.ts`, replace `for (const code of ['SOMETHING_NEW', 'MAIL_SMTP_AUTH_FAILED']) {` with `for (const code of ['SOMETHING_NEW', 'PHONE_SOMETHING_NEW']) {` (`MAIL_SMTP_AUTH_FAILED` now has its sentence).

`v2/console/src/conversations/reason-text.ts`:

```ts
import type { AttentionKind, HopName, MailboxLaneReason, NoReply, PauseReason, PendingReason, TurnAuthor, TurnStatus } from '@jeeta/contracts';

/** Spec §7.8: shown instead of a code the console does not know; the code itself only in a data-code attribute. */
export const UNKNOWN_DETAIL = 'tanınmayan ayrıntı kodu';

const REASON: Readonly<Record<NoReply['reason'], string>> = {
  AUTOMATION_SUPPRESSED: 'Otomatik yanıt verilmedi', EMPTY_TEXT: 'Mesajda yanıtlanacak metin yok',
  OPTED_OUT: 'Kişi otomatik mesaj almak istemediğini bildirdi', ACCOUNT_AI_OFF: 'Bu hesapta AI kapalı', AI_OFF: 'AI genel olarak kapalı',
  RESTORE_HOLD: 'Geri yüklemeden sonra AI yeniden açılmayı bekliyor', PAUSED: 'Konuşmayı bir insan devraldı; AI duraklatıldı',
  CHANNEL_HUMAN_ONLY: 'Kanal yalnız insan kipinde', SENDS_HALTED: 'Tüm gönderimler durduruldu', DECLINE: 'AI yanıt vermedi',
  HANDOFF: 'AI konuşmayı insana devretti', STALE: 'Daha yeni bir mesaj geldi; yanıt ona verilir', TOO_LATE: 'Yanıt süresi geçti',
  CONVERSATION_CLOSED: 'Konuşma kapatıldı', REPLY_WINDOW_CLOSED: 'Yanıt penceresi kapandı (müşterinin son mesajının üstünden 24 saat geçti)',
  RATE_LIMITED: 'AI yanıt sınırına ulaşıldı', LOOP_SUSPECTED: 'Otomatik yanıt döngüsü şüphesi', TEXT_TOO_LONG: 'Yanıt kanalın sınırından uzun',
  SEND_FAILED: 'Yanıt gönderilemedi', DELIVERY_FAILED: 'Yanıt teslim edilemedi (geri döndü)', CANCELLED: 'Gönderim iptal edildi',
};
const SUPPRESSION: Readonly<Record<string, string>> = {
  UNAUTHENTICATED_SENDER: 'gönderen doğrulanamadı; sahte olabilir', REPLY_TO_UNVERIFIED: 'yanıt adresi başka bir alan adında',
  FIRST_CONTACT_UNAUTHENTICATED: 'ilk temas ve gönderen doğrulanamadı; ilk yanıtı bir insan verir', FIRST_CONNECT: 'posta kutusu ilk bağlandığında okunan eski bir posta',
  UIDVALIDITY_RESET: 'sunucu klasörü sıfırladı; eski posta yeniden okundu', FIRST_SYNC: 'konuşma ilk kez okundu', WEAK_IDENTITY: 'kişinin kimliği henüz doğrulanmadı',
  MEDIA_ONLY: 'yalnız açıklamasız medya', MESSAGE_REQUEST: 'mesaj isteği önce onaylanmalı', FIRST_CONTACT_CAP: 'saatlik ilk temas sınırı aşıldı',
  KVKK_NOT_CONFIRMED: 'KVKK beyanı ya da aydınlatma bağlantısı kayıtlı değil; müşteri mesajını bir insan yanıtlar',
};
const SUB: Readonly<Partial<Record<NoReply['reason'], Readonly<Record<string, string>>>>> = {
  AUTOMATION_SUPPRESSED: SUPPRESSION,
  DECLINE: {
    STALE: 'daha yeni bir mesaj vardı', ALREADY_ANSWERED: 'mesaj zaten yanıtlanmıştı', CONVERSATION_NOT_OPEN: 'konuşma açık değil',
    AGENT_PROFILE_MISSING: 'AI profili yok', AGENT_PROFILE_INACTIVE: 'AI profili duraklatılmış', LLM_NOT_CONFIGURED: 'model anahtarı tanımlı değil',
    MODEL_EMPTY: 'model sessiz kalmayı seçti', MODEL_MAX_TOKENS: 'yanıt yarıda kesildiği için gönderilmedi', MODEL_REFUSAL: 'model yanıt vermeyi reddetti',
    MODEL_ERROR: 'model isteği reddetti', TEXT_TOO_LONG: 'yanıt kanalın sınırından uzundu', OUTPUT_CHECK_FAILED: 'yanıt denetimden geçmedi',
    AI_OFF: 'AI kapalıydı', CONVERSATION_MISSING: 'konuşma bulunamadı',
  },
  HANDOFF: { MODEL_HANDOFF: 'model bir insan istedi', KEYWORD_HANDOFF: 'mesajda devir sözcüğü geçti', LLM_UNAVAILABLE: 'model zamanında yanıt vermedi' },
  RATE_LIMITED: { CONV_HOUR: 'bu konuşmada saatlik sınır', CONV_DAY: 'bu konuşmada günlük sınır', ACCOUNT_HOUR: 'hesapta saatlik sınır', ACCOUNT_DAY: 'hesapta günlük sınır' },
  LOOP_SUSPECTED: { IDENTICAL_INBOUND: 'aynı mesaj yeniden geldi', FAST_INBOUND: 'mesajlar çok hızlı geliyor', AI_CHAIN: 'arka arkaya çok AI yanıtı', AUTO_REPLY_SUBJECT: 'konu otomatik yanıta benziyor' },
  SEND_FAILED: {
    INVALID_RECIPIENT: 'alıcı adresi geçersiz', ACCOUNT_PAUSED: 'posta kutusu duraklatılmış', SUPPRESSED: 'alıcı engel listesinde', RATE_LIMITED: 'gönderim hızı sınırı',
    REPLY_TARGET_UNKNOWN: 'yanıtlanacak ileti bulunamadı', TEXT_TOO_LONG: 'metin çok uzun', RECIPIENT_UNKNOWN: 'alıcı bulunamadı', REJECTED: 'sunucu reddetti',
    SYSTEMIC: 'posta sunucusu sorunu', TRANSIENT: 'geçici bir hata; yeniden denemeler tükendi', EXPIRED: 'gönderim süresi doldu', PERMIT_TIMEOUT: 'gönderim izni alınamadı',
    PROCESS_RESTARTED: 'servis gönderim sırasında yeniden başladı', CANCELLED: 'gönderim iptal edildi', PAUSED: 'insan devraldı', STALE: 'daha yeni bir mesaj geldi',
    OPTED_OUT: 'kişi otomatik mesaj istemiyor', SENDS_HALTED: 'tüm gönderimler durduruldu', AI_OFF: 'AI kapatıldı', ACCOUNT_AI_OFF: 'hesapta AI kapatıldı',
    CLOSED: 'konuşma kapatıldı', NOT_PENDING: 'gönderim artık beklemiyordu', KVKK_NOT_CONFIRMED: 'KVKK beyanı ya da aydınlatma bağlantısı kayıtlı değil',
  },
  CANCELLED: { PAUSED: 'insan devraldı', OPTED_OUT: 'kişi otomatik mesaj istemiyor', SENDS_HALTED: 'tüm gönderimler durduruldu', AI_OFF: 'AI kapatıldı', ACCOUNT_AI_OFF: 'hesapta AI kapatıldı', CLOSED: 'konuşma kapatıldı', STALE: 'daha yeni bir mesaj geldi' },
};

/** Spec §3 B5: the reason of an unanswered inbound turn, with its sub-code explained (never printed). */
export function noReplyText(n: NoReply): string {
  const base = REASON[n.reason];
  if (n.code === null) return `${base}.`;
  const sub = SUB[n.reason]?.[n.code];
  return sub === undefined ? `${base} (${UNKNOWN_DETAIL}).` : `${base}: ${sub}.`;
}

const PENDING: Readonly<Record<PendingReason, string>> = { AWAITING_LLM: 'AI yanıtı hazırlanıyor; model bekleniyor', AGENT_BACKLOG: 'AI sırada bekliyor' };
export const pendingText = (r: PendingReason): string => PENDING[r];

const ATTENTION: Readonly<Record<AttentionKind, string>> = {
  HANDOFF: 'AI konuşmayı insana devretti', SUPPRESSED_INBOUND: 'Otomatik yanıtlanmayan bir mesaj var', SEND_FAILED: 'Bir yanıt gönderilemedi',
  UNCONFIRMED: 'Bir yanıtın gönderildiği doğrulanamadı', DELIVERY_FAILED: 'Bir yanıt geri döndü', LOOP_SUSPECTED: 'Otomatik yanıt döngüsü şüphesi',
  EXTERNAL_REPLY: 'Bu konuşmaya v2 dışından yanıt verildi', WEAK_IDENTITY: 'Kişinin kimliği henüz doğrulanmadı', MEDIA_ONLY: 'Yalnız medya içeren bir mesaj var',
  MESSAGE_REQUEST: 'Bir mesaj isteği onay bekliyor', PAUSED_INBOUND: 'Devralınmış konuşmaya yeni mesaj geldi', RATE_LIMITED: 'AI yanıt sınırına ulaşıldı',
};
export const attentionText = (kind: AttentionKind, _code: string | null): string => ATTENTION[kind];

const PAUSE: Readonly<Record<PauseReason, string>> = {
  OPERATOR_REPLY: 'operatör yanıt yazdı', MANUAL: 'operatör devraldı', KEYWORD_HANDOFF: 'mesajda devir sözcüğü geçti', MODEL_HANDOFF: 'model bir insan istedi',
  EXTERNAL_REPLY: 'v2 dışından yanıt verildi', LOOP_SUSPECTED: 'otomatik yanıt döngüsü şüphesi', LLM_UNAVAILABLE: 'model yanıt vermedi',
};
export const pauseReasonText = (r: PauseReason): string => PAUSE[r];

const POLICY: Readonly<Record<string, string>> = {
  SENDS_HALTED: 'Tüm gönderimler durdurulmuş; önce gönderimleri yeniden başlatın.', CONVERSATION_CLOSED: 'Konuşma kapalı.',
  AI_OFF: 'AI kapalı.', RESTORE_HOLD: 'Geri yüklemeden sonra AI açılmayı bekliyor.', ACCOUNT_AI_OFF: 'Bu hesapta AI kapalı.',
  CHANNEL_HUMAN_ONLY: 'Kanal yalnız insan kipinde.', PAUSED: 'Konuşma devralınmış.', STALE: 'Daha yeni bir mesaj geldi.', TOO_LATE: 'Yanıt süresi geçti.',
  OPTED_OUT: 'Kişi mesaj almak istemiyor (ret kaydı var).', REPLY_WINDOW_CLOSED: 'Yanıt penceresi kapandı: müşterinin son mesajının üstünden 24 saat geçti.',
  RATE_LIMITED: 'Gönderim sınırına ulaşıldı.', LOOP_SUSPECTED: 'Otomatik yanıt döngüsü şüphesi.', EMPTY_TEXT: 'Boş mesaj gönderilemez.',
  TEXT_TOO_LONG: 'Mesaj kanalın sınırından uzun.', KVKK_NOT_CONFIRMED: 'KVKK beyanı ya da aydınlatma bağlantısı kayıtlı değil; AI müşteriye yanıt veremez.',
};
/** CONV_POLICY_REFUSED.details.code (contracts §6.3: a REPLY_POLICY_CODES value). */
export const policyRefusalText = (code: string): string => POLICY[code] ?? `Gönderim kurallara takıldı (${UNKNOWN_DETAIL}).`;

const LANE: Readonly<Record<MailboxLaneReason, string>> = {
  AUTH_FAILED: 'kullanıcı adı ya da parola reddedildi', CONNECT_FAILED: 'sunucuya bağlanılamadı', TLS_FAILED: 'güvenli bağlantı kurulamadı (sertifika)',
  TIMEOUT: 'sunucu zamanında yanıt vermedi', PROTOCOL: 'sunucu beklenmeyen bir yanıt verdi', INBOX_UNAVAILABLE: 'gelen kutusu açılamadı',
  LOGIN_CAP: 'saatlik giriş sınırına ulaşıldı', UNKNOWN: 'nedeni bilinmiyor',
};
export const laneReasonText = (r: MailboxLaneReason): string => LANE[r];

/** set-probe-mailbox / probe mailbox lastErrorCode (E2: SMTP_<code>, IMAP_AUTH, TLS, TIMEOUT, NETWORK; SECRET_UNREADABLE). */
export function loginErrorText(code: string): string {
  const smtp = /^SMTP_(\d)\d\d$/.exec(code);
  if (smtp !== null) return smtp[1] === '4' ? 'SMTP sunucusu geçici bir hata verdi.' : 'SMTP sunucusu girişi reddetti.';
  const text: Readonly<Record<string, string>> = {
    IMAP_AUTH: 'IMAP kullanıcı adı ya da parola reddedildi.', TLS: 'Güvenli bağlantı kurulamadı: sertifika doğrulanamadı ya da STARTTLS yok.',
    TIMEOUT: 'Sunucu zamanında yanıt vermedi.', NETWORK: 'Sunucuya ulaşılamadı.', SECRET_UNREADABLE: 'Kayıtlı parola anahtarla açılamadı; yeniden girin.',
  };
  return text[code] ?? UNKNOWN_DETAIL;
}

const AUTHOR: Readonly<Record<TurnAuthor, string>> = { CUSTOMER: 'Müşteri', AI: 'AI', OPERATOR: 'Operatör', SYSTEM: 'Sistem', EXTERNAL: 'Dış yanıt' };
export const authorLabel = (a: TurnAuthor): string => AUTHOR[a];

/** Spec §7.8: only SENT reads "gönderildi"; FAILED and UNCONFIRMED never look sent. */
const OUTBOUND: Readonly<Record<Exclude<TurnStatus, 'RECEIVED'>, string>> = {
  PENDING: 'gönderiliyor', SENT: 'gönderildi', FAILED: 'GÖNDERİLEMEDİ', UNCONFIRMED: 'gönderildiği doğrulanamadı', DELIVERY_FAILED: 'teslim edilemedi (geri döndü)',
};
export const outboundStatusLabel = (s: Exclude<TurnStatus, 'RECEIVED'>): string => OUTBOUND[s];

/** Every PROBE_STEP_NAMES value (contracts §2.7 HOP_NAMES + 'monitor.probe-reply-verified'), checked in Task 10. */
const HOP: Readonly<Record<HopName | 'monitor.probe-reply-verified', string>> = {
  'mail.inbound-announced': 'posta sunucusu yeni iletiyi bildirdi', 'mail.inbound-received': 'posta servisi iletiyi aldı',
  'phone.im-inbound-observed': 'telefon mesajı gördü', 'conversation.turn-ingested': 'konuşmaya eklendi',
  'agent.attempt-started': 'AI çalışmaya başladı', 'agent.decided': 'AI karar verdi', 'conversation.send-requested': 'gönderim istendi',
  'mail.permit-granted': 'gönderim izni verildi', 'mail.smtp-accepted': 'posta sunucusu kabul etti', 'phone.permit-granted': 'telefona gönderim izni verildi',
  'phone.tap-done': 'telefonda Gönder’e dokunuldu', 'phone.send-verified': 'telefonda gönderim doğrulandı',
  'conversation.turn-settled': 'sonuç kaydedildi', 'monitor.probe-sent': 'prob iletisi gönderildi', 'monitor.probe-reply-seen': 'prob yanıtı görüldü',
  'monitor.probe-reply-verified': 'prob yanıtı doğrulandı',
};
export const hopLabel = (hop: string): string => (HOP as Readonly<Record<string, string>>)[hop] ?? UNKNOWN_DETAIL;
```

`v2/console/src/test/fake-api.ts`:

```ts
import { ApiError, type ApiClient } from '../api/http-client';

type Opts = { idempotencyKey?: string };
export type Reply = unknown;
export type ReplyFn = (input: Record<string, unknown>, opts: Opts) => unknown;

/** A scripted API client for screen tests: a reply per subject (a value, a function, or an ApiError to throw). The
 *  schema of the real call still parses the reply, so a test never passes on data the gateway could not send. */
export function fakeApi(replies: Record<string, Reply | ReplyFn>) {
  const calls: Array<{ subject: string; input: Record<string, unknown>; key: string | undefined }> = [];
  const api = {
    call: async (subject: string, input: Record<string, unknown>, schema: { parse(v: unknown): unknown }, opts: Opts = {}) => {
      calls.push({ subject, input, key: opts.idempotencyKey });
      if (!(subject in replies)) throw new ApiError(404, 'GATEWAY_ROUTE_NOT_FOUND', undefined, null);
      const r = replies[subject];
      const v = typeof r === 'function' ? await (r as ReplyFn)(input, opts) : r;
      if (v instanceof ApiError) throw v;
      return schema.parse(v);
    },
  } as unknown as Pick<ApiClient, 'call'>;
  return { api, calls, of: (subject: string) => calls.filter((c) => c.subject === subject), replies };
}
export const apiError = (code: string, status = 409, details?: Record<string, unknown>): ApiError => new ApiError(status, code, details, null);
```

In `v2/console/src/test/fixtures.ts`, replace the import line

```ts
import type { CheckView, HttpSessionResponse, IncidentView, MonitorSnapshot, RPC, SettingsView, SseFrame } from '@jeeta/contracts';
```

with

```ts
import type {
  ChannelAccountView, CheckView, ContactView, ConversationView, HttpSessionResponse, IncidentView, MailboxHealthView, MailboxView, MonitorSnapshot, RPC,
  RpcSubject, SettingsView, SseFrame, TurnView,
} from '@jeeta/contracts';
```

then, in plan 04's `settingsView` builder of the same file, replace the line

```ts
    aiNoticeText: 'Bu yanıtı bir yapay zekâ asistanı yazdı.', privacyNoticeUrl: null,
```

with

```ts
    aiNoticeText: 'Bu yanıtı bir yapay zekâ asistanı yazdı.', privacyNoticeUrl: null, kvkkTransferConfirmedAt: null, kvkkTransferConfirmedBy: null,
```

(E10: plan 07's `SettingsView` carries the KVKK declaration; plan 04's `fixtures.test.ts` parses `settingsView()` with `SettingsViewSchema`. If plan 07's KVKK task already added the two keys to this line, leave it as it is.)

and append to the end of the file:

```ts
export const CONVERSATION_ID = '01900000-0000-7000-8000-00000000c001';
export const ACCOUNT_ID = '01900000-0000-7000-8000-00000000a001';
export const CONTACT_ID = '01900000-0000-7000-8000-00000000d001';
export const MAILBOX_ID = '01900000-0000-7000-8000-00000000b001';

export function contactView(over: Partial<ContactView> = {}): ContactView {
  return { id: CONTACT_ID, channelAccountId: ACCOUNT_ID, address: { kind: 'EMAIL', value: 'customer@example.net' }, isProbe: false, optedOutAt: null, mergedInto: null, createdAt: T0, ...over };
}
export function conversationView(over: Partial<ConversationView> = {}): ConversationView {
  return {
    id: CONVERSATION_ID, channelAccountId: ACCOUNT_ID, channel: 'EMAIL', status: 'OPEN', isProbe: false, contact: contactView(), subject: 'Fiyat sorusu',
    gatewayThreadKey: null, ai: { paused: false, pausedBy: null, pausedAt: null, pauseReason: null, aiGeneration: 0 }, attention: null,
    lastInboundTurnId: null, lastInboundAt: T0, lastAnswerTurnId: null, awaitingReply: true, lastMessageAt: T0, unconfirmedOutbound: 0, openedAt: T0, closedAt: null,
    ...over,
  };
}
export function accountView(over: Partial<ChannelAccountView> = {}): ChannelAccountView {
  return {
    id: ACCOUNT_ID, kind: 'EMAIL', transport: 'smtp-imap', role: 'BUSINESS', address: { kind: 'EMAIL', value: 'business@example.com' }, displayName: 'İşletme',
    probeCounterpart: { kind: 'EMAIL', value: 'probe@example.org' }, status: 'ACTIVE', automationMode: 'AUTO',
    capabilities: { inbound: 'push', messageIds: 'provider', echoes: false, canInitiate: false, receipts: false, maxConcurrentSends: 1, maxTextLength: 20000, maxSettleMs: 120_000 },
    aiEnabled: true, aiEnabledAt: T0, updatedAt: T0, ...over,
  };
}
let turnSeq = 0;
export function turnView(over: Partial<TurnView> = {}): TurnView {
  turnSeq += 1;
  const id = `01900000-0000-7000-8000-0000000e${String(turnSeq).padStart(4, '0')}`;
  return {
    id, conversationId: CONVERSATION_ID, channelAccountId: ACCOUNT_ID, direction: 'INBOUND', author: 'CUSTOMER', status: 'RECEIVED',
    text: 'Merhaba, fiyat nedir?', textTruncated: false, subject: 'Fiyat sorusu', attachments: [], externalMessageId: `m${turnSeq}@example.net`,
    replyToTurnId: null, aiGeneration: null, replyAttemptId: null, policyException: null, attemptNo: 1, retryAt: null, outcome: null,
    answered: false, noReply: null, pending: null, replyDeadlineAt: null, automation: { state: 'allowed' }, probe: null, relatedConversationId: null,
    email: { messageId: `m${turnSeq}@example.net`, inReplyTo: null, references: [] },
    hops: { observedAt: T0, ingestedAt: T0, decidedAt: null, sendRequestedAt: null, settledAt: null }, correlationId: id, createdAt: T0, ...over,
  };
}
export const getReply = (conversation: ConversationView = conversationView(), account: ChannelAccountView = accountView()) => ({ conversation, account });
export const historyReply = (conversation: ConversationView, turns: TurnView[]) => ({ conversation, turns, hasMore: false, maxReplyLength: 20_000 });

export function mailboxView(over: Partial<MailboxView> = {}): MailboxView {
  return {
    id: MAILBOX_ID, role: 'BUSINESS', address: 'business@example.com', displayName: 'İşletme', status: 'ACTIVE', probesMailboxId: null,
    probeCounterpartAddress: null, smtp: { host: 'smtp.example.com', port: 465, secure: true, user: 'business@example.com' },
    imap: { host: 'imap.example.com', port: 993, secure: true, user: 'business@example.com' }, inboundPolicy: 'ALL_SENDERS', paused: null,
    verifiedAt: T0, authResultsPresent: true, hasCredentials: true, createdAt: T0, updatedAt: T0, ...over,
  };
}
export function mailboxHealthView(over: Partial<MailboxHealthView> = {}): MailboxHealthView {
  const check = { state: 'up' as const, checkedAt: T0, latencyMs: 40, code: null, detail: null };
  const lane = { ok: true, since: T0, lastOkAt: T0, lastErrorAt: null, lastError: null, reason: null };
  return {
    mailboxId: MAILBOX_ID,
    watcher: { state: 'idling', since: T0, lastServerActivityAt: T0, lastNoopOkAt: T0, lastDrainAt: T0, lastInboundAt: null, lastSyncMode: 'CONTINUE', lastUidValidityResetAt: null, loginsLastHour: 1, backoffUntil: null },
    smtp: { reachable: check, auth: check, loginsLastHour: 1, sessionOpen: false },
    lanes: { send: lane, receive: lane },
    outbound: { pending: 0, oldestPendingAgeMs: null, unconfirmed: 0, lastSentAt: null, failureStreak: 0, queuedLastMinute: 0, queuedLastHour: 0 },
    inbound: { awaitingAck: 0, forwardFailed: 0, quarantined: 0 }, paused: false, authResultsPresent: true, at: T0, ...over,
  };
}
type ProfileReply = z.input<(typeof RPC)['v2.agent.q.profile']['response']>;
export function profileReply(over: Partial<ProfileReply> = {}): ProfileReply {
  return {
    profiles: [{
      id: '01900000-0000-7000-8000-00000000f101', channelAccountId: null, name: 'Varsayılan', status: 'ACTIVE', persona: 'Kibar bir satış danışmanı.',
      tone: 'sıcak', goals: null, guardrails: null, language: 'tr', handoffKeywords: ['şikayet'], maxTokens: null, updatedAt: T0,
    }],
    brand: null, model: 'claude-opus-5-5', llmConfigured: true, aiMode: 'ON', ...over,
  };
}
type KnowledgeDoc = z.input<(typeof RPC)['v2.agent.q.knowledge']['response']>['docs'][number];
export function knowledgeDoc(over: Partial<KnowledgeDoc> = {}): KnowledgeDoc {
  return {
    id: '01900000-0000-7000-8000-00000000f201', title: 'Fiyat listesi', content: 'Temel paket aylık 100 TL.', source: 'MANUAL', language: 'tr',
    status: 'ACTIVE', protected: false, updatedAt: T0, ...over,
  };
}

/** Every subject plan 09's screens call (E6, routes-coverage.test.ts). */
export const SCREEN_SUBJECTS = [
  'v2.conversation.q.list', 'v2.conversation.q.get', 'v2.conversation.q.history', 'v2.conversation.cmd.operator-send', 'v2.conversation.cmd.pause-ai',
  'v2.conversation.cmd.resume-ai', 'v2.conversation.cmd.close', 'v2.conversation.cmd.dismiss-attention', 'v2.conversation.cmd.clear-opt-out',
  'v2.conversation.cmd.erase-contact', 'v2.conversation.q.accounts', 'v2.conversation.cmd.set-account-ai', 'v2.conversation.q.settings',
  'v2.conversation.cmd.set-notice-settings', 'v2.conversation.cmd.enable-ai', 'v2.conversation.cmd.disable-ai', 'v2.conversation.cmd.global-stop',
  'v2.conversation.cmd.global-resume', 'v2.mail.q.mailboxes', 'v2.mail.cmd.connect-mailbox', 'v2.mail.cmd.update-mailbox', 'v2.mail.cmd.verify-mailbox',
  'v2.mail.cmd.pause-mailbox', 'v2.mail.cmd.resume-mailbox', 'v2.mail.q.mailbox-health', 'v2.agent.q.profile', 'v2.agent.cmd.update-profile',
  'v2.agent.q.knowledge', 'v2.agent.cmd.upsert-knowledge-doc', 'v2.agent.cmd.delete-knowledge-doc', 'v2.monitor.q.timeline',
  'v2.monitor.q.alert-channels', 'v2.monitor.cmd.set-probe-mailbox',
] as const satisfies readonly RpcSubject[];
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/console typecheck && pnpm --filter @jeeta/console exec vitest run src/shell src/conversations src/api src/core src/test`
Expected: PASS — the new router (2), reason (5) and route-coverage (3) tests, the extended fixtures test, plan 04's `App.test.tsx` (the shell now navigates through `go()`) and `error-text.test.ts`.

- [ ] **Step 5: Commit**

```bash
git add console/src/shell/router.ts console/src/shell/router.test.ts console/src/shell/AppShell.tsx console/src/core/error-text.ts console/src/core/error-text.test.ts console/src/conversations/reason-text.ts console/src/conversations/reason-text.test.ts console/src/api/routes-coverage.test.ts console/src/test/fixtures.ts console/src/test/fixtures.test.ts console/src/test/fake-api.ts
git commit -m "feat(v2-console): add the conversations route, the reason sentences and the screens' route coverage"
```

---

### Task 10: One turn on screen — `TurnBubble` and `HopTimeline`

Spec §7.8 Konuşmalar ("her turun durumu (`SENT`, `FAILED` + neden, `UNCONFIRMED`, "ulaşmadı"); AI neden sustu (`noReplyReason`) ya da neyi bekliyor (`pendingReason`); turun hop zaman çizelgesi; ilişkili konuşma bağlantısı") and its rules ("`FAILED` bir mesaj asla gönderilmiş gibi görünmez", "Neden kodları ham basılmaz", "Müşteriden gelen içerik yalnız metin düğümü olarak çizilir", `SafeLink`), §3 B5, §8.3 ("bu mesaj çıktı"); contracts §6.3(c) `TurnView`, §6.6(c) `q.timeline` / `TimelineView`, D32 (older than 15 min → the turn's own hop timestamps). These are the leaf components of the thread; the v1 bubble (`git show 47fcb8af:frontend/src/pages/marketing/inbox/ThreadPane.tsx`, lines 291–355) is the model for the layout, and its two defects are not carried over: it printed the author code raw (line 310, `<span>{m.authorType}</span>`) and built an `href` from message data (line 335, `href={m.meta.raw.documentUrl}`). Here the author is a Turkish word and the only link (the related conversation) goes through `SafeLink`. A duration is printed only when the monitor measured it (`sincePrevMs`); the console computes no age (spec §7.8 "Tıkı tarayıcı üretmez").

**Files:**
- Create: `v2/console/src/conversations/TurnBubble.tsx`, `v2/console/src/conversations/HopTimeline.tsx`
- Test: `v2/console/src/conversations/TurnBubble.test.tsx`, `v2/console/src/conversations/HopTimeline.test.tsx`

**Interfaces:**
- Consumes: Task 9 — `authorLabel`, `noReplyText`, `outboundStatusLabel`, `pendingText`, `hopLabel`, `UNKNOWN_DETAIL` (`conversations/reason-text.ts`), `conversationPath`, `go` (`shell/router.ts`), `turnView`, `T0` (`test/fixtures.ts`), `fakeApi` (`test/fake-api.ts`); plan 04 — `SafeLink` (`components/SafeLink.tsx`), `Badge`, `Button`, `cn` (`components/ui`), `formatClock`, `formatDateTime` (`core/format.ts`), `ApiClient` (`api/http-client.ts`); `RPC`, `PROBE_STEP_NAMES`, `type TurnView` from `@jeeta/contracts`; `useQuery`, `QueryClient`, `QueryClientProvider` from `@tanstack/react-query`.
- Produces: `interface TurnBubbleProps { turn: TurnView; pastPointOfNoReturn?: boolean; timelineOpen?: boolean; onToggleTimeline?: () => void; timeline?: ReactNode }`, `<TurnBubble />`, `outcomeSentence(turn: TurnView): string | null`; `type TimelineApi = Pick<ApiClient, 'call'>`, `formatDuration(ms: number): string`, `<HopTimeline api turn />`.

- [ ] **Step 1: Write the failing tests**

`v2/console/src/conversations/TurnBubble.test.tsx`:

```tsx
import { describe, expect, it } from 'vitest';
import { render, screen, within } from '@testing-library/react';
import { TurnBubble } from './TurnBubble';
import { T0, turnView } from '../test/fixtures';

const RELATED = '01900000-0000-7000-8000-00000000c009';
const bubble = (ui: JSX.Element) => render(<ul>{ui}</ul>);

describe('TurnBubble (spec §7.8 Konuşmalar)', () => {
  it('draws customer content as text only, with its subject and the reason it is unanswered', () => {
    const turn = turnView({
      text: '<img src="x" onerror="alert(1)"> fiyat <b>nedir</b>?', subject: 'Fiyat sorusu',
      noReply: { reason: 'AUTOMATION_SUPPRESSED', code: 'FIRST_CONTACT_UNAUTHENTICATED', at: T0 },
    });
    const { container } = bubble(<TurnBubble turn={turn} />);
    expect(container.querySelector('img')).toBeNull();
    expect(container.querySelector('b')).toBeNull();
    expect(screen.getByText('<img src="x" onerror="alert(1)"> fiyat <b>nedir</b>?')).toBeInTheDocument();
    expect(screen.getByText('Konu: Fiyat sorusu')).toBeInTheDocument();
    expect(screen.getByText('Müşteri')).toBeInTheDocument();
    expect(screen.getByText('Otomatik yanıt verilmedi: ilk temas ve gönderen doğrulanamadı; ilk yanıtı bir insan verir.')).toBeInTheDocument();
    expect(screen.queryByText(/AUTOMATION_SUPPRESSED|FIRST_CONTACT_UNAUTHENTICATED/)).toBeNull();
  });

  it('a FAILED reply never reads as sent; its cause is a sentence; an unknown cause says so without the code', () => {
    const failed = turnView({ direction: 'OUTBOUND', author: 'AI', status: 'FAILED', outcome: { code: 'PERMIT_TIMEOUT', retriable: true, detail: null } });
    const { unmount } = bubble(<TurnBubble turn={failed} />);
    const li = document.querySelector(`[data-turn-id="${failed.id}"]`) as HTMLElement;
    expect(within(li).getByText('GÖNDERİLEMEDİ')).toHaveAttribute('data-status', 'FAILED');
    expect(within(li).queryByText('gönderildi')).toBeNull();
    expect(within(li).getByText('Yanıt gönderilemedi: gönderim izni alınamadı.')).toBeInTheDocument();
    unmount();
    const odd = turnView({ direction: 'OUTBOUND', author: 'OPERATOR', status: 'FAILED', outcome: { code: 'SOMETHING_NEW', retriable: false, detail: null } });
    bubble(<TurnBubble turn={odd} />);
    expect(screen.getByText('Yanıt gönderilemedi (tanınmayan ayrıntı kodu).')).toHaveAttribute('data-code', 'SOMETHING_NEW');
    expect(screen.queryByText('SOMETHING_NEW')).toBeNull();
  });

  it('UNCONFIRMED, a pending retry and a turn past its point of no return are said plainly', () => {
    const unconfirmed = turnView({ direction: 'OUTBOUND', author: 'AI', status: 'UNCONFIRMED', outcome: { code: 'OUTCOME_UNKNOWN', retriable: null, detail: null } });
    const { unmount } = bubble(<TurnBubble turn={unconfirmed} pastPointOfNoReturn />);
    expect(screen.getByText('gönderildiği doğrulanamadı')).toHaveAttribute('data-status', 'UNCONFIRMED');
    expect(screen.getByText('Gönderildiği doğrulanamadı; otomatik olarak yeniden denenmez.')).toBeInTheDocument();
    expect(screen.getByText('Devralmadan önce gönderime çıkmıştı; müşteriye ulaşmış olabilir.')).toBeInTheDocument();
    unmount();
    bubble(<TurnBubble turn={turnView({ direction: 'OUTBOUND', author: 'AI', status: 'PENDING', attemptNo: 2, retryAt: '2026-10-02T12:02:00.000Z' })} />);
    expect(screen.getByText('gönderiliyor')).toBeInTheDocument();
    expect(screen.getByText('Yeniden denenecek: 15:02:00 (2. deneme)')).toBeInTheDocument();
  });

  it('a waiting turn says what it waits for; a probe turn is marked; the related conversation is a SafeLink', () => {
    const turn = turnView({
      pending: { reason: 'AWAITING_LLM', since: T0, attemptId: '01900000-0000-7000-8000-00000000aa01' }, relatedConversationId: RELATED,
      probe: { runId: '01900000-0000-7000-8000-00000000e001', turn: 1, depth: 'transport' },
    });
    const { container } = bubble(<TurnBubble turn={turn} />);
    expect(screen.getByText('AI yanıtı hazırlanıyor; model bekleniyor (15:00:00 itibarıyla)')).toBeInTheDocument();
    expect(screen.getByText('Prob')).toBeInTheDocument();
    const anchors = container.querySelectorAll('a');
    expect(anchors).toHaveLength(1);
    expect(anchors[0]).toHaveAttribute('href', `/conversations/${RELATED}`);
    expect(anchors[0]).toHaveTextContent('İlişkili konuşma');
  });

  it('a SENT reply reads "gönderildi"; the timeline toggle reports its state', () => {
    let toggled = 0;
    bubble(<TurnBubble turn={turnView({ direction: 'OUTBOUND', author: 'OPERATOR', status: 'SENT' })} timelineOpen onToggleTimeline={() => { toggled += 1; }} timeline={<p>çizelge</p>} />);
    expect(screen.getByText('gönderildi')).toHaveAttribute('data-status', 'SENT');
    expect(screen.getByText('Operatör')).toBeInTheDocument();
    expect(screen.getByText('çizelge')).toBeInTheDocument();
    screen.getByRole('button', { name: 'Zaman çizelgesini gizle' }).click();
    expect(toggled).toBe(1);
  });
});
```

`v2/console/src/conversations/HopTimeline.test.tsx`:

```tsx
import { describe, expect, it } from 'vitest';
import { render, screen, within } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { PROBE_STEP_NAMES } from '@jeeta/contracts';
import { HopTimeline, formatDuration } from './HopTimeline';
import { UNKNOWN_DETAIL, hopLabel } from './reason-text';
import { fakeApi } from '../test/fake-api';
import { turnView } from '../test/fixtures';

const withClient = (ui: JSX.Element) => render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{ui}</QueryClientProvider>);

describe('HopTimeline (spec §7.8 "turun hop zaman çizelgesi", contracts D32)', () => {
  it('every hop name of the contract has a sentence', () => {
    for (const h of PROBE_STEP_NAMES) expect(hopLabel(h)).not.toBe(UNKNOWN_DETAIL);
  });

  it('draws the monitor’s hops with the durations the monitor measured', async () => {
    const turn = turnView();
    const f = fakeApi({
      'v2.monitor.q.timeline': {
        correlationId: turn.correlationId, source: 'memory', hops: [
          { hop: 'mail.inbound-received', service: 'mail', at: '2026-10-02T12:00:00.000Z', turnId: null, sinceStartMs: 0, sincePrevMs: 0 },
          { hop: 'conversation.turn-ingested', service: 'conversation', at: '2026-10-02T12:00:00.250Z', turnId: turn.id, sinceStartMs: 250, sincePrevMs: 250 },
          { hop: 'agent.decided', service: 'agent', at: '2026-10-02T12:00:01.450Z', turnId: turn.id, sinceStartMs: 1450, sincePrevMs: 1200 },
        ],
      },
    });
    withClient(<HopTimeline api={f.api} turn={turn} />);
    const region = await screen.findByRole('region', { name: 'Zaman çizelgesi' });
    const items = within(region).getAllByRole('listitem').map((li) => li.textContent);
    expect(items).toEqual([
      'posta servisi iletiyi aldı · 15:00:00',
      'konuşmaya eklendi · 15:00:00 · +250 ms',
      'AI karar verdi · 15:00:01 · +1,2 sn',
    ]);
    expect(f.calls).toEqual([{ subject: 'v2.monitor.q.timeline', input: { correlationId: turn.correlationId }, key: undefined }]);
  });

  it('older than the monitor keeps: the turn’s own timestamps, no computed durations', async () => {
    const turn = turnView({ hops: { observedAt: '2026-10-02T12:00:00.000Z', ingestedAt: '2026-10-02T12:00:02.000Z', decidedAt: null, sendRequestedAt: null, settledAt: null } });
    withClient(<HopTimeline api={fakeApi({ 'v2.monitor.q.timeline': { correlationId: turn.correlationId, source: 'none', hops: [] } }).api} turn={turn} />);
    expect(await screen.findByText('Ayrıntılı hop süreleri yalnız son 15 dakika için tutulur; mesajın kendi zaman damgaları gösteriliyor.')).toBeInTheDocument();
    expect(screen.getAllByRole('listitem').map((li) => li.textContent)).toEqual(['Mesaj alındı: 15:00:00', 'Konuşmaya eklendi: 15:00:02']);
    expect(screen.queryByText(/\+/)).toBeNull();
  });

  it('formats a measured duration in Turkish', () => {
    expect([formatDuration(0), formatDuration(999), formatDuration(1000), formatDuration(61_250)]).toEqual(['0 ms', '999 ms', '1,0 sn', '61,3 sn']);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/console exec vitest run src/conversations/TurnBubble.test.tsx src/conversations/HopTimeline.test.tsx`
Expected: FAIL — `Failed to resolve import "./TurnBubble"` and `Failed to resolve import "./HopTimeline"`.

- [ ] **Step 3: Implement**

`v2/console/src/conversations/TurnBubble.tsx`:

```tsx
import type { ReactNode } from 'react';
import type { TurnView } from '@jeeta/contracts';
import { SafeLink } from '../components/SafeLink';
import { Badge, Button, cn } from '../components/ui';
import { formatClock, formatDateTime } from '../core/format';
import { conversationPath, go } from '../shell/router';
import { authorLabel, noReplyText, outboundStatusLabel, pendingText } from './reason-text';

type BadgeTone = 'neutral' | 'success' | 'warning' | 'danger' | 'info';
const STATUS_TONE: Readonly<Record<Exclude<TurnView['status'], 'RECEIVED'>, BadgeTone>> = {
  PENDING: 'info', SENT: 'success', FAILED: 'danger', UNCONFIRMED: 'warning', DELIVERY_FAILED: 'danger',
};
const MEDIA_LABEL: Readonly<Record<TurnView['attachments'][number]['kind'], string>> = {
  image: 'görsel', video: 'video', audio: 'ses', 'voice-note': 'sesli not', document: 'belge', sticker: 'çıkartma', other: 'dosya',
};

export interface TurnBubbleProps {
  turn: TurnView;
  /** pause-ai listed this turn as past its point of no return (spec §8.3: "bu mesaj çıktı"). */
  pastPointOfNoReturn?: boolean;
  timelineOpen?: boolean;
  onToggleTimeline?: () => void;
  /** The hop timeline, drawn under the bubble while open. */
  timeline?: ReactNode;
}

/** Why an outbound turn did not (certainly) reach the customer, as a sentence (spec §7.8: never a raw code). */
export function outcomeSentence(turn: TurnView): string | null {
  if (turn.direction === 'INBOUND') return null;
  if (turn.status === 'UNCONFIRMED') return 'Gönderildiği doğrulanamadı; otomatik olarak yeniden denenmez.';
  if (turn.status === 'FAILED') return noReplyText({ reason: 'SEND_FAILED', code: turn.outcome?.code ?? 'UNKNOWN', at: turn.createdAt });
  if (turn.status === 'DELIVERY_FAILED') return noReplyText({ reason: 'DELIVERY_FAILED', code: turn.outcome?.code ?? 'UNKNOWN', at: turn.createdAt });
  return null;
}

/** One turn of the thread. Customer content is a text node only (spec §7.8); the only link is the SafeLink. */
export function TurnBubble({ turn, pastPointOfNoReturn = false, timelineOpen = false, onToggleTimeline, timeline }: TurnBubbleProps) {
  const ours = turn.direction !== 'INBOUND';
  const status = turn.status === 'RECEIVED' ? null : turn.status;
  const outcome = outcomeSentence(turn);
  const related = turn.relatedConversationId;
  return (
    <li data-turn-id={turn.id} data-direction={turn.direction} className={cn('flex flex-col gap-1', ours ? 'items-end' : 'items-start')}>
      <div className={cn(
        'max-w-[80%] rounded-2xl px-3 py-2 text-sm text-foreground',
        ours ? 'bg-primary/10' : 'border border-border bg-surface',
        status === 'FAILED' && 'border border-danger',
      )}>
        <div className="mb-1 flex flex-wrap items-center gap-2 text-caption text-muted-foreground">
          <span>{authorLabel(turn.author)}</span>
          <span>{formatDateTime(turn.hops.observedAt ?? turn.createdAt)}</span>
          {turn.probe !== null && <Badge tone="info" size="sm">Prob</Badge>}
          {status !== null && <Badge tone={STATUS_TONE[status]} size="sm" data-status={status}>{outboundStatusLabel(status)}</Badge>}
        </div>
        {turn.direction === 'INBOUND' && turn.subject !== null && <p className="mb-1 font-medium">{`Konu: ${turn.subject}`}</p>}
        <p className="whitespace-pre-wrap break-words">{turn.text}</p>
        {turn.textTruncated && <p className="text-caption text-muted-foreground">Metin uzun olduğu için kısaltıldı.</p>}
        {turn.attachments.map((a, i) => (
          <p key={i} className="text-caption">{`Ek: ${MEDIA_LABEL[a.kind]}${a.caption !== null ? ` — ${a.caption}` : ''}`}</p>
        ))}
      </div>
      {outcome !== null && <p className="text-caption text-danger" data-code={turn.outcome?.code}>{outcome}</p>}
      {status === 'PENDING' && turn.retryAt !== null && (
        <p className="text-caption text-muted-foreground">{`Yeniden denenecek: ${formatClock(turn.retryAt)} (${turn.attemptNo}. deneme)`}</p>
      )}
      {pastPointOfNoReturn && <p className="text-caption text-warning">Devralmadan önce gönderime çıkmıştı; müşteriye ulaşmış olabilir.</p>}
      {turn.direction === 'INBOUND' && turn.noReply !== null && (
        <p className="text-caption text-muted-foreground" data-code={turn.noReply.code ?? turn.noReply.reason}>{noReplyText(turn.noReply)}</p>
      )}
      {turn.direction === 'INBOUND' && turn.pending !== null && (
        <p className="text-caption text-muted-foreground">{`${pendingText(turn.pending.reason)} (${formatClock(turn.pending.since)} itibarıyla)`}</p>
      )}
      {related !== null && (
        <SafeLink to={conversationPath(related, false)} className="text-caption underline"
          onClick={(e) => { e.preventDefault(); go(conversationPath(related, false)); }}>
          İlişkili konuşma
        </SafeLink>
      )}
      {onToggleTimeline !== undefined && (
        <Button type="button" size="sm" variant="ghost" aria-expanded={timelineOpen} onClick={onToggleTimeline}>
          {timelineOpen ? 'Zaman çizelgesini gizle' : 'Zaman çizelgesi'}
        </Button>
      )}
      {timelineOpen && timeline}
    </li>
  );
}
```

`v2/console/src/conversations/HopTimeline.tsx`:

```tsx
import { useQuery } from '@tanstack/react-query';
import { RPC, type TurnView } from '@jeeta/contracts';
import type { ApiClient } from '../api/http-client';
import { formatClock } from '../core/format';
import { hopLabel } from './reason-text';

export type TimelineApi = Pick<ApiClient, 'call'>;

const TURN_HOPS: ReadonlyArray<{ key: keyof TurnView['hops']; label: string }> = [
  { key: 'observedAt', label: 'Mesaj alındı' }, { key: 'ingestedAt', label: 'Konuşmaya eklendi' }, { key: 'decidedAt', label: 'AI karar verdi' },
  { key: 'sendRequestedAt', label: 'Gönderim istendi' }, { key: 'settledAt', label: 'Sonuç kaydedildi' },
];

/** A duration the monitor measured (`sincePrevMs`); the console only formats it (spec §7.8). */
export function formatDuration(ms: number): string {
  return ms < 1000 ? `${ms} ms` : `${(ms / 1000).toFixed(1).replace('.', ',')} sn`;
}

/** A turn's hops (contracts §6.6(c) q.timeline): the monitor's marks of the last 15 minutes or the probe's steps; older
 *  turns fall back to the turn's own hop timestamps (D32), shown as times, never as computed durations. */
export function HopTimeline({ api, turn }: { api: TimelineApi; turn: TurnView }) {
  const q = useQuery({
    queryKey: ['monitor', 'timeline', turn.correlationId],
    queryFn: () => api.call('v2.monitor.q.timeline', { correlationId: turn.correlationId }, RPC['v2.monitor.q.timeline'].response),
  });
  if (q.isPending) return <p className="text-caption text-muted-foreground">Zaman çizelgesi yükleniyor.</p>;
  if (q.isError) return <p className="text-caption text-danger">Zaman çizelgesi okunamadı.</p>;
  if (q.data.source === 'none') {
    const rows = TURN_HOPS.filter((h) => turn.hops[h.key] !== null);
    return (
      <div role="region" aria-label="Zaman çizelgesi" className="text-caption">
        <p className="text-muted-foreground">Ayrıntılı hop süreleri yalnız son 15 dakika için tutulur; mesajın kendi zaman damgaları gösteriliyor.</p>
        <ol>{rows.map((h) => <li key={h.key}>{`${h.label}: ${formatClock(turn.hops[h.key])}`}</li>)}</ol>
      </div>
    );
  }
  return (
    <div role="region" aria-label="Zaman çizelgesi" className="text-caption">
      <ol>
        {q.data.hops.map((h, i) => (
          <li key={`${h.hop}-${i}`} data-hop={h.hop}>
            {`${hopLabel(h.hop)} · ${formatClock(h.at)}${i > 0 ? ` · +${formatDuration(h.sincePrevMs)}` : ''}`}
          </li>
        ))}
      </ol>
    </div>
  );
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/console typecheck && pnpm --filter @jeeta/console exec vitest run src/conversations`
Expected: PASS — `TurnBubble.test.tsx` (5), `HopTimeline.test.tsx` (4) and Task 9's `reason-text.test.ts` (5); the type-check exits 0.

- [ ] **Step 5: Commit**

```bash
git add console/src/conversations/TurnBubble.tsx console/src/conversations/TurnBubble.test.tsx console/src/conversations/HopTimeline.tsx console/src/conversations/HopTimeline.test.tsx
git commit -m "feat(v2-console): draw a turn with its status, reason and hop timeline"
```

---

### Task 11: The thread — `ThreadPane`, `ContactActions` and the live overlay

Spec §7.8 Konuşmalar (devral, bırak, operatör olarak yaz, "gördüm", konuşmayı kapat, vazgeçmeyi kaldır, kişiyi sil) and its rules ("başarısız gönderimde taslak silinmez; gönderim sürerken ikinci tıklama yeni gönderim başlatmaz (operatör gönderimi konsolun ürettiği taslak kimliğini `idempotencyKey` olarak taşır)"), §8.3 (the pause reply lists what already left: "bu mesaj çıktı"), §7.3 "Devralma" (the operator reply pauses first, then sends; e-mail has no foreign echo — the console says so, §4.2 T20), §10.4 (erasure; the mailbox copy stays — the operator is told), §7.4 contracts "Last state wins".

The thread is rebuilt from v1's `ThreadPane` (`git show 47fcb8af:frontend/src/pages/marketing/inbox/ThreadPane.tsx`): the auto-scroll rule of lines 120–130 (scroll to the bottom only when the thread changes or the newest turn is ours), the AI toggle of lines 186–203 (here two explicit buttons, "Devral" and "Bırak"), the close button of lines 205–227 (no reopen: in v2 the next inbound mail opens a new conversation, contracts §6.3 *close*), and the composer guard of lines 359–386 (a second submit while one is in flight sends nothing). What v1 did not have and v2 adds: the draft id as `Idempotency-Key`, the pause reply's `pastPointOfNoReturn`, the attention line, the e-mail limit of T20, and the contact actions.

**State and the stream.** A `conversation` frame carries the conversation's whole state as the gateway read it after the change (contracts §7.4); the turns are not in it. The pane shows, in this order of precedence: the reply of the operator's own last action, as long as no newer frame for this conversation has arrived since (no clock is compared: the frame's `at` that was current when the action ran is remembered); else the newest frame; else its own `q.get`. Each new frame for the open conversation re-reads `q.history` (text comes only by query, spec §7.7). A frame whose state is `null` means the contact was erased.

**Keys.** The composer mints one UUIDv7 (`uuidv7()`) per draft and keeps it until the outcome is known: a success clears draft and key; an unknown outcome (`COMMON_TIMEOUT`, `NETWORK` — the API client has already resent twice with it) keeps both, so the next click is the same action; a definite refusal keeps the text but mints a new key for the next attempt (a refused command's reply is stored under its key, contracts §1.6, so reusing it would replay the refusal after the cause is gone).

**Files:**
- Create: `v2/console/src/conversations/live-overlay.ts`, `v2/console/src/conversations/ContactActions.tsx`, `v2/console/src/conversations/ThreadPane.tsx`
- Test: `v2/console/src/conversations/live-overlay.test.ts`, `v2/console/src/conversations/ContactActions.test.tsx`, `v2/console/src/conversations/ThreadPane.test.tsx`

**Interfaces:**
- Consumes: Task 9 — `attentionText`, `pauseReasonText`, `policyRefusalText` (`reason-text.ts`), `conversationPath`, `go` (`shell/router.ts`), `fakeApi`, `apiError` (`test/fake-api.ts`), `conversationView`, `contactView`, `accountView`, `turnView`, `getReply`, `historyReply`, `CONVERSATION_ID`, `CONTACT_ID`, `T0` (`test/fixtures.ts`); Task 10 — `TurnBubble`, `HopTimeline`; plan 04 — `ApiClient`, `ApiError` (`api/http-client.ts`), `uuidv7` (`core/uuid.ts`), `formatDateTime` (`core/format.ts`), `StatusPill` (`components/StatusPill.tsx`), kit `Badge`, `Button`, `Callout`, `Card`, `CardContent`, `CardHeader`, `CardTitle`, `Dialog`, `DialogContent`, `DialogDescription`, `DialogFooter`, `DialogHeader`, `DialogTitle`, `Textarea`, `cn`, `EMPTY_LIVE_STATE`, `type LiveState`, `type Stamped` (`stream/live-store.ts`); `RPC`, `textLength`, `type ConversationView`, `type RpcResponse` from `@jeeta/contracts`; `useQuery`, `useQueryClient`, `QueryClient`, `QueryClientProvider` from `@tanstack/react-query`.
- Produces: `type ConvGet = RpcResponse<'v2.conversation.q.get'>`, `interface LocalReply { reply: ConvGet; liveAtWhenSet: string | null }`, `currentConversation(read: ConvGet | undefined, live: Stamped<ConvGet | null> | undefined, local: LocalReply | null): { state: ConvGet | null; erased: boolean }`, `overlayList(items: readonly ConversationView[], live: LiveState['conversations'], filter: { attention: boolean }): ConversationView[]`; `type ContactActionsApi`, `<ContactActions api conversation readOnly onErased />`; `type ThreadApi = Pick<ApiClient, 'call'>`, `interface ThreadPaneProps { api; conversationId; live; readOnly; attention }`, `<ThreadPane />`.

- [ ] **Step 1: Write the failing tests**

`v2/console/src/conversations/live-overlay.test.ts`:

```ts
import { describe, expect, it } from 'vitest';
import { T0, accountView, conversationView, getReply } from '../test/fixtures';
import { currentConversation, overlayList } from './live-overlay';

const A = '01900000-0000-7000-8000-00000000c001';
const B = '01900000-0000-7000-8000-00000000c002';
const C = '01900000-0000-7000-8000-00000000c003';
const at = (s: number) => new Date(Date.parse(T0) + s * 1000).toISOString();

describe('live overlay (contracts §7.4: last state wins)', () => {
  it('own action reply until a newer frame, then the frame, else the read; a null frame is an erasure', () => {
    const read = getReply(conversationView({ id: A }));
    const paused = getReply(conversationView({ id: A, ai: { paused: true, pausedBy: null, pausedAt: T0, pauseReason: 'MANUAL', aiGeneration: 0 } }));
    const frame = { at: at(1), value: getReply(conversationView({ id: A, status: 'CLOSED' })) };
    expect(currentConversation(read, undefined, null)).toEqual({ state: read, erased: false });
    expect(currentConversation(read, frame, null).state?.conversation.status).toBe('CLOSED');
    expect(currentConversation(read, frame, { reply: paused, liveAtWhenSet: at(1) }).state?.conversation.ai.paused).toBe(true);
    expect(currentConversation(read, { at: at(2), value: frame.value }, { reply: paused, liveAtWhenSet: at(1) }).state?.conversation.status).toBe('CLOSED');
    expect(currentConversation(read, { at: at(3), value: null }, null)).toEqual({ state: null, erased: true });
    expect(currentConversation(undefined, undefined, null)).toEqual({ state: null, erased: false });
  });

  it('overlays the list: newer states replace rows, erased rows vanish, new conversations join, the attention list keeps its order', () => {
    const items = [conversationView({ id: A, lastMessageAt: at(10) }), conversationView({ id: B, lastMessageAt: at(5) })];
    const live = new Map([
      [B, { at: at(20), value: { conversation: conversationView({ id: B, lastMessageAt: at(30) }), account: accountView() } }],
      [A, { at: at(21), value: null }],
      [C, { at: at(22), value: { conversation: conversationView({ id: C, lastMessageAt: at(25), attention: { kind: 'HANDOFF', code: 'MODEL_HANDOFF', since: at(25) } }), account: accountView() } }],
    ]);
    expect(overlayList(items, live, { attention: false }).map((c) => c.id)).toEqual([B, C]);
    const attention = [conversationView({ id: B, attention: { kind: 'SEND_FAILED', code: 'REJECTED', since: at(1) } })];
    expect(overlayList(attention, new Map([[C, live.get(C)!]]), { attention: true }).map((c) => c.id)).toEqual([B, C]);
    const dismissed = new Map([[B, { at: at(40), value: { conversation: conversationView({ id: B, attention: null }), account: accountView() } }]]);
    expect(overlayList(attention, dismissed, { attention: true })).toEqual([]);
  });

  it('never lists a probe conversation', () => {
    const live = new Map([[C, { at: at(1), value: { conversation: conversationView({ id: C, isProbe: true }), account: accountView() } }]]);
    expect(overlayList([], live, { attention: false })).toEqual([]);
  });
});
```

`v2/console/src/conversations/ContactActions.test.tsx`:

```tsx
import { describe, expect, it, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { ContactActions } from './ContactActions';
import { fakeApi } from '../test/fake-api';
import { CONTACT_ID, T0, contactView, conversationView } from '../test/fixtures';

describe('ContactActions (spec §7.8 "vazgeçmeyi kaldır", "kişiyi sil"; §10.4)', () => {
  it('offers clearing the opt-out only for an opted-out contact, and says what it does', async () => {
    const user = userEvent.setup();
    const f = fakeApi({ 'v2.conversation.cmd.clear-opt-out': { contact: contactView() } });
    const { rerender } = render(<ContactActions api={f.api} conversation={conversationView()} readOnly={false} onErased={vi.fn()} />);
    expect(screen.queryByRole('button', { name: 'Vazgeçmeyi kaldır' })).toBeNull();
    rerender(<ContactActions api={f.api} conversation={conversationView({ contact: contactView({ optedOutAt: T0 }) })} readOnly={false} onErased={vi.fn()} />);
    expect(screen.getByText('Bu kişi otomatik mesaj almak istemediğini bildirdi (02.10.2026 15:00).')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Vazgeçmeyi kaldır' }));
    expect(await screen.findByText('Vazgeçme kaldırıldı; AI bu kişiye yeniden yazabilir.')).toBeInTheDocument();
    expect(f.of('v2.conversation.cmd.clear-opt-out').map((c) => c.input)).toEqual([{ contactId: CONTACT_ID }]);
  });

  it('erasing needs the explicit confirmation, sends the contact id once and hands the result back', async () => {
    const user = userEvent.setup();
    const erased = { erasureId: '01900000-0000-7000-8000-00000000ee01', conversationsDeleted: 1, turnsDeleted: 4 };
    const f = fakeApi({ 'v2.conversation.cmd.erase-contact': erased });
    const onErased = vi.fn();
    render(<ContactActions api={f.api} conversation={conversationView()} readOnly={false} onErased={onErased} />);
    await user.click(screen.getByRole('button', { name: 'Kişiyi sil' }));
    const dialog = await screen.findByRole('dialog', { name: 'Kişiyi kalıcı olarak sil' });
    expect(dialog).toHaveTextContent('Posta kutusundaki iletiler silinmez; onları posta istemcinizden ayrıca silin.');
    const confirm = screen.getByRole('button', { name: 'Sil' });
    expect(confirm).toBeDisabled();
    await user.click(screen.getByLabelText('Bu kişinin bütün konuşmalarını ve mesajlarını kalıcı olarak silmek istiyorum.'));
    await user.click(confirm);
    await waitFor(() => expect(onErased).toHaveBeenCalledWith(erased));
    expect(f.of('v2.conversation.cmd.erase-contact').map((c) => c.input)).toEqual([{ contactId: CONTACT_ID }]);
  });

  it('read-only: nothing can be sent', () => {
    render(<ContactActions api={fakeApi({}).api} conversation={conversationView({ contact: contactView({ optedOutAt: T0 }) })} readOnly onErased={vi.fn()} />);
    expect(screen.getByRole('button', { name: 'Vazgeçmeyi kaldır' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Kişiyi sil' })).toBeDisabled();
  });
});
```

`v2/console/src/conversations/ThreadPane.test.tsx`:

```tsx
import { afterEach, describe, expect, it } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { EMPTY_LIVE_STATE, type LiveState } from '../stream/live-store';
import { apiError, fakeApi, type ReplyFn } from '../test/fake-api';
import { CONVERSATION_ID, T0, accountView, conversationView, getReply, historyReply, turnView } from '../test/fixtures';
import { ThreadPane } from './ThreadPane';

const UUID_V7 = /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
const inbound = turnView({ text: 'Fiyat nedir?' });
const failed = turnView({ direction: 'OUTBOUND', author: 'AI', status: 'FAILED', outcome: { code: 'REJECTED', retriable: false, detail: null } });
const pending = turnView({ direction: 'OUTBOUND', author: 'AI', status: 'PENDING' });
const open = conversationView({ attention: { kind: 'SEND_FAILED', code: 'REJECTED', since: T0 } });
const paused = conversationView({ ai: { paused: true, pausedBy: { kind: 'operator', id: '01900000-0000-7000-8000-000000000101', stepUpAt: 0 }, pausedAt: T0, pauseReason: 'MANUAL', aiGeneration: 0 } });

function show(replies: Record<string, unknown>, opts: { live?: LiveState; readOnly?: boolean } = {}) {
  const f = fakeApi({ 'v2.conversation.q.get': getReply(open), 'v2.conversation.q.history': historyReply(open, [inbound, failed, pending]), ...replies });
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const pane = (live: LiveState) => (
    <QueryClientProvider client={client}>
      <ThreadPane api={f.api} conversationId={CONVERSATION_ID} live={live} readOnly={opts.readOnly ?? false} attention={false} />
    </QueryClientProvider>
  );
  const view = render(pane(opts.live ?? EMPTY_LIVE_STATE));
  /** Re-renders with another live state on the SAME query client (a new client would re-read everything anyway). */
  const withLive = (live: LiveState): void => { view.rerender(pane(live)); };
  return { ...f, view, withLive };
}
afterEach(() => { window.history.replaceState(null, '', '/'); });

describe('ThreadPane (spec §7.8 Konuşmalar, §8.3)', () => {
  it('draws the conversation: contact as text, attention as a sentence, the e-mail limit, every turn in order', async () => {
    show({});
    const turns = await screen.findByRole('list', { name: 'Mesajlar' });
    expect(within(turns).getAllByRole('listitem').map((li) => li.getAttribute('data-turn-id'))).toEqual([inbound.id, failed.id, pending.id]);
    expect(screen.getByText('customer@example.net')).toBeInTheDocument();
    expect(screen.getByText('Bir yanıt gönderilemedi (15:00:00 itibarıyla)')).toBeInTheDocument();
    expect(screen.getByText(/E-postada işletmenin kendi posta istemcisinden yazdığı yanıtı v2 görmez/)).toBeInTheDocument();
    expect(within(turns).queryAllByText('gönderildi')).toHaveLength(0);
  });

  it('Devral pauses, reports the cancelled AI reply and marks the one already on its way', async () => {
    const user = userEvent.setup();
    const f = show({ 'v2.conversation.cmd.pause-ai': { conversation: paused, cancelled: ['01900000-0000-7000-8000-0000000e9001'], pastPointOfNoReturn: [pending.id] } });
    await user.click(await screen.findByRole('button', { name: 'Devral' }));
    expect(await screen.findByText('Konuşma devralındı; AI bu konuşmaya yazmayacak. Bekleyen 1 AI yanıtı gönderilmeyecek. 1 AI yanıtı devralmadan önce gönderime çıkmıştı (işaretlendi).')).toBeInTheDocument();
    const li = document.querySelector(`[data-turn-id="${pending.id}"]`) as HTMLElement;
    expect(within(li).getByText('Devralmadan önce gönderime çıkmıştı; müşteriye ulaşmış olabilir.')).toBeInTheDocument();
    expect(screen.getByText('AI duraklatıldı: operatör devraldı')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Bırak' })).toBeEnabled();
    expect(f.of('v2.conversation.cmd.pause-ai').map((c) => c.input)).toEqual([{ conversationId: CONVERSATION_ID }]);
  });

  it('the operator send carries the draft id; a timeout keeps draft and key, a refusal keeps the draft with a new key, success clears both', async () => {
    const user = userEvent.setup();
    const outcomes: Array<() => unknown> = [
      () => apiError('COMMON_TIMEOUT', 504),
      () => apiError('CONV_POLICY_REFUSED', 422, { code: 'SENDS_HALTED' }),
      () => ({ turn: turnView({ direction: 'OUTBOUND', author: 'OPERATOR', status: 'PENDING' }), pausedNow: true }),
    ];
    const f = show({ 'v2.conversation.cmd.operator-send': (() => outcomes.shift()?.()) as ReplyFn });
    const box = await screen.findByLabelText('Yanıtınız');
    await user.type(box, 'Merhaba, fiyat 100 TL.');
    const send = screen.getByRole('button', { name: 'Gönder' });
    await user.click(send);
    expect(await screen.findByText('İşlemin sonucu bilinmiyor; aynı işlemi yeniden deneyebilirsiniz, iki kez yapılmaz.')).toBeInTheDocument();
    expect(box).toHaveValue('Merhaba, fiyat 100 TL.');
    await user.click(send);
    expect(await screen.findByText('Tüm gönderimler durdurulmuş; önce gönderimleri yeniden başlatın.')).toBeInTheDocument();
    expect(box).toHaveValue('Merhaba, fiyat 100 TL.');
    await user.click(send);
    expect(await screen.findByText('Yanıt gönderim için sıraya alındı. Operatör yanıtı AI’ı bu konuşmada duraklattı.')).toBeInTheDocument();
    expect(box).toHaveValue('');
    const keys = f.of('v2.conversation.cmd.operator-send').map((c) => c.key);
    expect(keys).toHaveLength(3);
    for (const k of keys) expect(k).toMatch(UUID_V7);
    expect(keys[1]).toBe(keys[0]);
    expect(keys[2]).not.toBe(keys[1]);
    expect(f.of('v2.conversation.cmd.operator-send')[0]?.input).toEqual({ conversationId: CONVERSATION_ID, text: 'Merhaba, fiyat 100 TL.' });
  });

  it('a second click while the send is in flight sends nothing more', async () => {
    const user = userEvent.setup();
    let resolve: (v: unknown) => void = () => undefined;
    const f = show({ 'v2.conversation.cmd.operator-send': (() => new Promise((r) => { resolve = r; })) as ReplyFn });
    await user.type(await screen.findByLabelText('Yanıtınız'), 'Tamam');
    const send = screen.getByRole('button', { name: 'Gönder' });
    await user.click(send);
    await user.click(send);
    expect(f.of('v2.conversation.cmd.operator-send')).toHaveLength(1);
    resolve({ turn: turnView({ direction: 'OUTBOUND', author: 'OPERATOR', status: 'PENDING' }), pausedNow: false });
    await waitFor(() => expect(screen.getByLabelText('Yanıtınız')).toHaveValue(''));
  });

  it('gördüm, release and close each send exactly their command', async () => {
    const user = userEvent.setup();
    const f = show({
      'v2.conversation.q.get': getReply(conversationView({ ai: paused.ai, attention: { kind: 'PAUSED_INBOUND', code: null, since: T0 } })),
      'v2.conversation.cmd.dismiss-attention': { conversation: conversationView({ ai: paused.ai, attention: null }) },
      'v2.conversation.cmd.resume-ai': { conversation: conversationView(), retriggered: true },
      'v2.conversation.cmd.close': { conversation: conversationView({ status: 'CLOSED', closedAt: T0 }) },
    });
    await user.click(await screen.findByRole('button', { name: 'Gördüm' }));
    expect(await screen.findByText('Görüldü olarak işaretlendi.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Gördüm' })).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Bırak' }));
    expect(await screen.findByText('AI yeniden açıldı; en yeni mesaj AI’a yeniden verildi.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Konuşmayı kapat' }));
    expect(await screen.findByText('Konuşma kapatıldı. Kişi yeniden yazarsa yeni bir konuşma açılır.')).toBeInTheDocument();
    expect(screen.getByLabelText('Yanıtınız')).toBeDisabled();
    expect(f.calls.filter((c) => c.subject.includes('.cmd.')).map((c) => [c.subject, c.input])).toEqual([
      ['v2.conversation.cmd.dismiss-attention', { conversationId: CONVERSATION_ID }],
      ['v2.conversation.cmd.resume-ai', { conversationId: CONVERSATION_ID }],
      ['v2.conversation.cmd.close', { conversationId: CONVERSATION_ID }],
    ]);
  });

  it('a newer frame re-reads the turns; a frame for an erased contact says so', async () => {
    const f = show({});
    await screen.findByRole('list', { name: 'Mesajlar' });
    await waitFor(() => expect(f.of('v2.conversation.q.history')).toHaveLength(1));
    const live = (at: string, value: ReturnType<typeof getReply> | null): LiveState => ({ ...EMPTY_LIVE_STATE, conversations: new Map([[CONVERSATION_ID, { at, value }]]) });
    f.withLive(live('2026-10-02T12:00:05.000Z', getReply(conversationView({ status: 'CLOSED', closedAt: T0 }), accountView())));
    await waitFor(() => expect(f.of('v2.conversation.q.history')).toHaveLength(2));
    expect(screen.getByText('Kapalı')).toBeInTheDocument();
    f.withLive(live('2026-10-02T12:00:09.000Z', null));
    expect(await screen.findByText('Bu kişi ve konuşmaları silindi.')).toBeInTheDocument();
  });

  it('read-only: every action and the composer are disabled', async () => {
    show({}, { readOnly: true });
    expect(await screen.findByRole('button', { name: 'Devral' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Gördüm' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Konuşmayı kapat' })).toBeDisabled();
    expect(screen.getByLabelText('Yanıtınız')).toBeDisabled();
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/console exec vitest run src/conversations/live-overlay.test.ts src/conversations/ContactActions.test.tsx src/conversations/ThreadPane.test.tsx`
Expected: FAIL — `Failed to resolve import "./live-overlay"`, `"./ContactActions"` and `"./ThreadPane"`.

- [ ] **Step 3: Implement**

`v2/console/src/conversations/live-overlay.ts`:

```ts
import type { ConversationView, RpcResponse } from '@jeeta/contracts';
import type { LiveState, Stamped } from '../stream/live-store';

export type ConvGet = RpcResponse<'v2.conversation.q.get'>;
/** The reply of the operator's own action, and the `at` of the newest frame of this conversation when it ran. */
export interface LocalReply { reply: ConvGet; liveAtWhenSet: string | null }

/**
 * Contracts §7.4: a conversation frame carries the whole state as the gateway read it after the change. The operator's
 * own action reply wins until a newer frame of this conversation arrives (no clock is compared: the frame's `at` is
 * remembered when the action ran); then the newest frame; else this screen's own read. A null frame = erased.
 */
export function currentConversation(read: ConvGet | undefined, live: Stamped<ConvGet | null> | undefined, local: LocalReply | null): { state: ConvGet | null; erased: boolean } {
  if (local !== null && (live?.at ?? null) === local.liveAtWhenSet) return { state: local.reply, erased: false };
  if (live !== undefined) return live.value === null ? { state: null, erased: true } : { state: live.value, erased: false };
  return { state: read ?? null, erased: false };
}

const byLastMessage = (a: ConversationView, b: ConversationView): number =>
  (b.lastMessageAt ?? '').localeCompare(a.lastMessageAt ?? '') || b.id.localeCompare(a.id);
const byAttentionSince = (a: ConversationView, b: ConversationView): number =>
  (a.attention?.since ?? '').localeCompare(b.attention?.since ?? '') || a.id.localeCompare(b.id);

/** The list as read (q.list), with every newer frame applied; probe conversations are never listed (q.list default). */
export function overlayList(items: readonly ConversationView[], live: LiveState['conversations'], filter: { attention: boolean }): ConversationView[] {
  const out = new Map<string, ConversationView>();
  for (const c of items) out.set(c.id, c);
  for (const [id, entry] of live) {
    if (entry.value === null) out.delete(id);
    else out.set(id, entry.value.conversation);
  }
  const rows = [...out.values()].filter((c) => !c.isProbe && (!filter.attention || c.attention !== null));
  return rows.sort(filter.attention ? byAttentionSince : byLastMessage);
}
```

`v2/console/src/conversations/ContactActions.tsx`:

```tsx
import { useState } from 'react';
import { RPC, type ConversationView, type RpcResponse } from '@jeeta/contracts';
import { ApiError, type ApiClient } from '../api/http-client';
import { Button, Callout, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '../components/ui';
import { formatDateTime } from '../core/format';

export type ContactActionsApi = Pick<ApiClient, 'call'>;
type Erased = RpcResponse<'v2.conversation.cmd.erase-contact'>;
type Message = { tone: 'success' | 'danger'; text: string };

/** Spec §7.8 "vazgeçmeyi kaldır", "kişiyi sil" (§10.4: the contact, its conversations and turns, everywhere). */
export function ContactActions({ api, conversation, readOnly, onErased }: {
  api: ContactActionsApi; conversation: ConversationView; readOnly: boolean; onErased: (r: Erased) => void;
}) {
  const contact = conversation.contact;
  const [busy, setBusy] = useState<'clear' | 'erase' | null>(null);
  const [message, setMessage] = useState<Message | null>(null);
  const [asking, setAsking] = useState(false);
  const [sure, setSure] = useState(false);
  const fail = (e: unknown): void => setMessage({ tone: 'danger', text: e instanceof ApiError ? e.message : 'Beklenmeyen bir hata oluştu.' });

  const clearOptOut = async (): Promise<void> => {
    if (busy !== null) return;
    setBusy('clear');
    setMessage(null);
    try {
      await api.call('v2.conversation.cmd.clear-opt-out', { contactId: contact.id }, RPC['v2.conversation.cmd.clear-opt-out'].response);
      setMessage({ tone: 'success', text: 'Vazgeçme kaldırıldı; AI bu kişiye yeniden yazabilir.' });
    } catch (e) {
      fail(e);
    } finally {
      setBusy(null);
    }
  };

  const erase = async (): Promise<void> => {
    if (busy !== null || !sure) return;
    setBusy('erase');
    setMessage(null);
    try {
      const r = await api.call('v2.conversation.cmd.erase-contact', { contactId: contact.id }, RPC['v2.conversation.cmd.erase-contact'].response);
      setAsking(false);
      onErased(r);
    } catch (e) {
      fail(e);
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="flex flex-col gap-2" role="region" aria-label="Kişi işlemleri">
      {contact.optedOutAt !== null && (
        <p className="text-sm">{`Bu kişi otomatik mesaj almak istemediğini bildirdi (${formatDateTime(contact.optedOutAt)}).`}</p>
      )}
      {message !== null && <Callout tone={message.tone}>{message.text}</Callout>}
      <div className="flex flex-wrap gap-2">
        {contact.optedOutAt !== null && (
          <Button type="button" size="sm" variant="outline" disabled={readOnly || busy !== null} loading={busy === 'clear'} onClick={() => void clearOptOut()}>
            Vazgeçmeyi kaldır
          </Button>
        )}
        <Button type="button" size="sm" variant="destructive" disabled={readOnly || busy !== null} onClick={() => { setSure(false); setAsking(true); }}>
          Kişiyi sil
        </Button>
      </div>
      <Dialog open={asking} onOpenChange={(o) => { if (!o) setAsking(false); }}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Kişiyi kalıcı olarak sil</DialogTitle>
            <DialogDescription>
              Kişi, bütün konuşmaları ve mesajları v2’nin her servisinden silinir; yalnız içeriksiz bir silme kaydı kalır.
              Posta kutusundaki iletiler silinmez; onları posta istemcinizden ayrıca silin.
            </DialogDescription>
          </DialogHeader>
          <label className="flex items-center gap-2 text-sm">
            <input type="checkbox" checked={sure} onChange={(e) => setSure(e.target.checked)} />
            Bu kişinin bütün konuşmalarını ve mesajlarını kalıcı olarak silmek istiyorum.
          </label>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => setAsking(false)}>Vazgeç</Button>
            <Button type="button" variant="destructive" disabled={!sure || busy !== null} loading={busy === 'erase'} onClick={() => void erase()}>Sil</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}
```

`v2/console/src/conversations/ThreadPane.tsx`:

```tsx
import { useEffect, useRef, useState, type FormEvent } from 'react';
import { useQuery } from '@tanstack/react-query';
import { RPC, textLength } from '@jeeta/contracts';
import { ApiError, type ApiClient } from '../api/http-client';
import { StatusPill } from '../components/StatusPill';
import { Badge, Button, Callout, Card, CardContent, CardHeader, CardTitle, Textarea } from '../components/ui';
import { formatClock } from '../core/format';
import { uuidv7 } from '../core/uuid';
import { conversationPath, go } from '../shell/router';
import type { LiveState } from '../stream/live-store';
import { ContactActions } from './ContactActions';
import { HopTimeline } from './HopTimeline';
import { currentConversation, type LocalReply } from './live-overlay';
import { attentionText, pauseReasonText, policyRefusalText } from './reason-text';
import { TurnBubble } from './TurnBubble';

export type ThreadApi = Pick<ApiClient, 'call'>;
export interface ThreadPaneProps {
  api: ThreadApi;
  conversationId: string;
  live: LiveState;
  readOnly: boolean;
  /** The list the operator came from (kept in the URL when the pane navigates). */
  attention: boolean;
}
type Message = { tone: 'success' | 'warning' | 'danger'; text: string };
type Action = 'pause' | 'resume' | 'dismiss' | 'close';
const CHANNEL_LABEL = { EMAIL: 'E-posta', WHATSAPP: 'WhatsApp', INSTAGRAM: 'Instagram' } as const;
const UNKNOWN_OUTCOME = new Set(['COMMON_TIMEOUT', 'NETWORK']);

const errorSentence = (e: unknown): string => {
  if (!(e instanceof ApiError)) return 'Beklenmeyen bir hata oluştu.';
  if (e.code === 'CONV_POLICY_REFUSED' && typeof e.details?.['code'] === 'string') return policyRefusalText(e.details['code']);
  return e.message;
};

/** Spec §7.8 Konuşmalar: the thread, its state, and the operator's actions on it. */
export function ThreadPane({ api, conversationId, live, readOnly, attention }: ThreadPaneProps) {
  const getQ = useQuery({
    queryKey: ['conversation', conversationId],
    queryFn: () => api.call('v2.conversation.q.get', { conversationId }, RPC['v2.conversation.q.get'].response),
  });
  const historyQ = useQuery({
    queryKey: ['conversation', conversationId, 'history'],
    queryFn: () => api.call('v2.conversation.q.history', { conversationId, limit: 200 }, RPC['v2.conversation.q.history'].response),
  });
  const liveEntry = live.conversations.get(conversationId);
  const [local, setLocal] = useState<LocalReply | null>(null);
  const [busy, setBusy] = useState<Action | 'send' | null>(null);
  const [message, setMessage] = useState<Message | null>(null);
  const [pastPnr, setPastPnr] = useState<ReadonlySet<string>>(new Set());
  const [openTimeline, setOpenTimeline] = useState<string | null>(null);
  const [draft, setDraft] = useState('');
  const [draftId, setDraftId] = useState<string | null>(null);
  const sending = useRef(false);
  const endRef = useRef<HTMLDivElement | null>(null);

  // A newer frame of this conversation: its turns changed too (frames carry no text, spec §7.7).
  const liveAt = liveEntry?.at ?? null;
  const refetchHistory = historyQ.refetch;
  useEffect(() => { if (liveAt !== null) void refetchHistory(); }, [liveAt, refetchHistory]);

  const { state, erased } = currentConversation(getQ.data, liveEntry, local);
  const turns = historyQ.data?.turns ?? [];
  const newestOurs = turns.length > 0 && turns[turns.length - 1]?.direction !== 'INBOUND';
  // v1 ThreadPane.tsx:120-130: jump to the bottom when the thread opens or our own reply is newest, never on inbound.
  useEffect(() => { if (newestOurs) endRef.current?.scrollIntoView?.({ behavior: 'smooth' }); }, [turns.length, newestOurs]);
  useEffect(() => { endRef.current?.scrollIntoView?.({ behavior: 'auto' }); }, [conversationId]);

  if (erased) return <Card><CardContent className="p-4"><Callout tone="info">Bu kişi ve konuşmaları silindi.</Callout></CardContent></Card>;
  if (state === null) {
    return <Card><CardContent className="p-4">{getQ.isError ? <Callout tone="danger">Konuşma okunamadı.</Callout> : 'Konuşma yükleniyor.'}</CardContent></Card>;
  }
  const { conversation, account } = state;
  const isOpen = conversation.status === 'OPEN';
  const locked = readOnly || busy !== null;

  const act = async (action: Action): Promise<void> => {
    if (busy !== null) return;
    setBusy(action);
    setMessage(null);
    const keep = (c: typeof conversation): void => setLocal({ reply: { conversation: c, account }, liveAtWhenSet: liveAt });
    try {
      if (action === 'pause') {
        const r = await api.call('v2.conversation.cmd.pause-ai', { conversationId }, RPC['v2.conversation.cmd.pause-ai'].response);
        keep(r.conversation);
        setPastPnr(new Set(r.pastPointOfNoReturn));
        const parts = ['Konuşma devralındı; AI bu konuşmaya yazmayacak.'];
        if (r.cancelled.length > 0) parts.push(`Bekleyen ${r.cancelled.length} AI yanıtı gönderilmeyecek.`);
        if (r.pastPointOfNoReturn.length > 0) parts.push(`${r.pastPointOfNoReturn.length} AI yanıtı devralmadan önce gönderime çıkmıştı (işaretlendi).`);
        setMessage({ tone: r.pastPointOfNoReturn.length > 0 ? 'warning' : 'success', text: parts.join(' ') });
      } else if (action === 'resume') {
        const r = await api.call('v2.conversation.cmd.resume-ai', { conversationId }, RPC['v2.conversation.cmd.resume-ai'].response);
        keep(r.conversation);
        setMessage({ tone: 'success', text: r.retriggered ? 'AI yeniden açıldı; en yeni mesaj AI’a yeniden verildi.' : 'AI yeniden açıldı.' });
      } else if (action === 'dismiss') {
        const r = await api.call('v2.conversation.cmd.dismiss-attention', { conversationId }, RPC['v2.conversation.cmd.dismiss-attention'].response);
        keep(r.conversation);
        setMessage({ tone: 'success', text: 'Görüldü olarak işaretlendi.' });
      } else {
        const r = await api.call('v2.conversation.cmd.close', { conversationId }, RPC['v2.conversation.cmd.close'].response);
        keep(r.conversation);
        setMessage({ tone: 'success', text: 'Konuşma kapatıldı. Kişi yeniden yazarsa yeni bir konuşma açılır.' });
      }
      void historyQ.refetch();
    } catch (e) {
      setMessage({ tone: 'danger', text: errorSentence(e) });
    } finally {
      setBusy(null);
    }
  };

  const tooLong = textLength(draft) > account.capabilities.maxTextLength;
  const send = async (ev: FormEvent): Promise<void> => {
    ev.preventDefault();
    if (sending.current || draft.trim() === '' || tooLong || !isOpen || readOnly) return;
    sending.current = true;
    const key = draftId ?? uuidv7();
    setDraftId(key);
    setBusy('send');
    setMessage(null);
    try {
      const r = await api.call('v2.conversation.cmd.operator-send', { conversationId, text: draft }, RPC['v2.conversation.cmd.operator-send'].response, { idempotencyKey: key });
      setDraft('');
      setDraftId(null);
      setMessage({ tone: 'success', text: `Yanıt gönderim için sıraya alındı.${r.pausedNow ? ' Operatör yanıtı AI’ı bu konuşmada duraklattı.' : ''}` });
      void historyQ.refetch();
    } catch (e) {
      // spec §7.8: the draft survives a failure; the key survives only an unknown outcome (the same action again)
      if (!(e instanceof ApiError) || !UNKNOWN_OUTCOME.has(e.code)) setDraftId(null);
      setMessage({ tone: 'danger', text: errorSentence(e) });
    } finally {
      sending.current = false;
      setBusy(null);
    }
  };

  const ai = conversation.ai;
  return (
    <Card className="flex min-h-0 flex-col">
      <CardHeader className="flex flex-col gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <CardTitle>{conversation.contact.address.value}</CardTitle>
          <Badge tone="neutral">{CHANNEL_LABEL[conversation.channel]}</Badge>
          {conversation.isProbe && <Badge tone="info">Prob konuşması</Badge>}
          {!isOpen && <Badge tone="neutral">Kapalı</Badge>}
          {ai.paused
            ? <StatusPill tone="yellow" label={`AI duraklatıldı: ${ai.pauseReason === null ? 'neden kayıtlı değil' : pauseReasonText(ai.pauseReason)}`} />
            : <StatusPill tone="green" label="AI açık" />}
        </div>
        {conversation.subject !== null && <p className="text-sm text-muted-foreground">{`Konu: ${conversation.subject}`}</p>}
        {conversation.attention !== null && (
          <Callout tone="warning" data-code={conversation.attention.code ?? conversation.attention.kind}>
            {`${attentionText(conversation.attention.kind, conversation.attention.code)} (${formatClock(conversation.attention.since)} itibarıyla)`}
          </Callout>
        )}
        {conversation.channel === 'EMAIL' && (
          <p className="text-caption text-muted-foreground">
            E-postada işletmenin kendi posta istemcisinden yazdığı yanıtı v2 görmez: yanıtı buradan yazın ya da önce Devral’a basın.
          </p>
        )}
        <div className="flex flex-wrap gap-2">
          {isOpen && !ai.paused && <Button type="button" size="sm" disabled={locked} loading={busy === 'pause'} onClick={() => void act('pause')}>Devral</Button>}
          {isOpen && ai.paused && <Button type="button" size="sm" variant="outline" disabled={locked} loading={busy === 'resume'} onClick={() => void act('resume')}>Bırak</Button>}
          {conversation.attention !== null && <Button type="button" size="sm" variant="outline" disabled={locked} loading={busy === 'dismiss'} onClick={() => void act('dismiss')}>Gördüm</Button>}
          {isOpen && <Button type="button" size="sm" variant="ghost" disabled={locked} loading={busy === 'close'} onClick={() => void act('close')}>Konuşmayı kapat</Button>}
        </div>
        {message !== null && <Callout tone={message.tone}>{message.text}</Callout>}
      </CardHeader>
      <CardContent className="flex min-h-0 flex-col gap-3">
        {historyQ.isError && <Callout tone="danger">Mesajlar okunamadı.</Callout>}
        {historyQ.data?.hasMore === true && <p className="text-caption text-muted-foreground">Yalnız son 200 mesaj gösteriliyor.</p>}
        <ol aria-label="Mesajlar" className="flex flex-col gap-3">
          {turns.map((t) => (
            <TurnBubble key={t.id} turn={t} pastPointOfNoReturn={pastPnr.has(t.id)} timelineOpen={openTimeline === t.id}
              onToggleTimeline={() => setOpenTimeline(openTimeline === t.id ? null : t.id)}
              timeline={openTimeline === t.id ? <HopTimeline api={api} turn={t} /> : null} />
          ))}
        </ol>
        <div ref={endRef} />
        <form className="flex flex-col gap-2" onSubmit={(ev) => void send(ev)}>
          <label className="text-sm font-medium" htmlFor={`draft-${conversationId}`}>Yanıtınız</label>
          <Textarea id={`draft-${conversationId}`} value={draft} disabled={readOnly || !isOpen}
            onChange={(e) => setDraft(e.target.value)} placeholder={isOpen ? 'Yanıt yazmak AI’ı bu konuşmada duraklatır.' : 'Konuşma kapalı; yanıt yazılamaz.'} />
          <div className="flex items-center justify-between gap-2 text-caption text-muted-foreground">
            <span>{`${textLength(draft)} / ${account.capabilities.maxTextLength}`}{tooLong ? ' — mesaj kanalın sınırından uzun' : ''}</span>
            <Button type="submit" disabled={readOnly || !isOpen || draft.trim() === '' || tooLong} loading={busy === 'send'}>Gönder</Button>
          </div>
        </form>
        <ContactActions api={api} conversation={conversation} readOnly={readOnly}
          onErased={() => { setMessage({ tone: 'success', text: 'Kişi silindi.' }); go(conversationPath(null, attention)); }} />
      </CardContent>
    </Card>
  );
}
```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/console typecheck && pnpm --filter @jeeta/console exec vitest run src/conversations`
Expected: PASS — `live-overlay.test.ts` (3), `ContactActions.test.tsx` (3), `ThreadPane.test.tsx` (7), and Tasks 9–10's suites; the type-check exits 0. If the button stays enabled during the in-flight case, the guard is the `sending` ref (set before the first `await`), not the `busy` state: React has not re-rendered between two synchronous clicks.

- [ ] **Step 5: Commit**

```bash
git add console/src/conversations/live-overlay.ts console/src/conversations/live-overlay.test.ts console/src/conversations/ContactActions.tsx console/src/conversations/ContactActions.test.tsx console/src/conversations/ThreadPane.tsx console/src/conversations/ThreadPane.test.tsx
git commit -m "feat(v2-console): the conversation thread with takeover, operator send, close and contact actions"
```

---

### Task 12: Konuşmalar — the two lists, the screen and its route

Spec §7.8 Konuşmalar ("kanal rozetiyle konuşma listesi; **"insan bekliyor" listesi** (`attention`)"), §7.3 "Operatörün dikkati" (the attention list is ordered by `since`), §9.4 (an alert links `/conversations/<id>` and `/conversations?attention=1`, contracts §6.6(h)); contracts §6.3(c) `q.list` (`attention: true` = the "insan bekliyor" list, order `attentionSince` asc; probe conversations excluded by default), §7.4 (the snapshot's `conversations` and the `conversation` frames). The list is read once with `q.list` and then kept current from the frames with `overlayList` (Task 11) — no re-read per frame. The screen is two panes: the list on the left, the thread of the selected conversation on the right; the selection and the list choice live in the URL, so an alert link opens exactly that view and the browser's back button works.

**Files:**
- Create: `v2/console/src/conversations/ConversationList.tsx`, `v2/console/src/conversations/ConversationsScreen.tsx`
- Modify: `v2/console/src/shell/App.tsx`
- Test: `v2/console/src/conversations/ConversationList.test.tsx`, `v2/console/src/conversations/ConversationsScreen.test.tsx`

**Interfaces:**
- Consumes: Task 9 — `attentionText`, `attentionOf`, `conversationIdOf`, `conversationPath`, `go`, `useLocation`, `fakeApi`, fixtures; Task 11 — `overlayList`, `ThreadPane`; plan 04 — `ApiClient`, `ApiError`, kit `Badge`, `Button`, `Callout`, `Card`, `CardContent`, `cn`, `formatDateTime`, `EMPTY_LIVE_STATE`, `type LiveState`, `App` (`shell/App.tsx`); `RPC`, `type ConversationView` from `@jeeta/contracts`.
- Produces: `type ConversationsApi = Pick<ApiClient, 'call'>`, `<ConversationList api live attention selectedId onSelect onAttentionChange />`, `<ConversationsScreen api live readOnly />`; `App` renders `ConversationsScreen` for the `conversations` route.

- [ ] **Step 1: Write the failing tests**

`v2/console/src/conversations/ConversationList.test.tsx`:

```tsx
import { describe, expect, it, vi } from 'vitest';
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { EMPTY_LIVE_STATE, type LiveState } from '../stream/live-store';
import { fakeApi } from '../test/fake-api';
import { T0, accountView, contactView, conversationView } from '../test/fixtures';
import { ConversationList } from './ConversationList';

const A = '01900000-0000-7000-8000-00000000c001';
const B = '01900000-0000-7000-8000-00000000c002';
const list = (conversations: unknown[]) => ({ conversations, nextCursor: null });
const client = () => new QueryClient({ defaultOptions: { queries: { retry: false } } });

describe('ConversationList (spec §7.8)', () => {
  it('lists with channel, contact as text, waiting and paused marks, and the attention sentence', async () => {
    const f = fakeApi({
      'v2.conversation.q.list': list([
        conversationView({ id: A, lastMessageAt: '2026-10-02T12:05:00.000Z', awaitingReply: true }),
        conversationView({ id: B, contact: contactView({ address: { kind: 'EMAIL', value: 'other@example.net' } }), awaitingReply: false,
          ai: { paused: true, pausedBy: null, pausedAt: T0, pauseReason: 'OPERATOR_REPLY', aiGeneration: 0 },
          attention: { kind: 'HANDOFF', code: 'MODEL_HANDOFF', since: T0 } }),
      ]),
    });
    render(<QueryClientProvider client={client()}><ConversationList api={f.api} live={EMPTY_LIVE_STATE} attention={false} selectedId={B} onSelect={vi.fn()} onAttentionChange={vi.fn()} /></QueryClientProvider>);
    const items = await screen.findAllByRole('listitem');
    expect(items).toHaveLength(2);
    expect(within(items[0] as HTMLElement).getByText('customer@example.net')).toBeInTheDocument();
    expect(within(items[0] as HTMLElement).getByText('E-posta')).toBeInTheDocument();
    expect(within(items[0] as HTMLElement).getByText('Yanıt bekliyor')).toBeInTheDocument();
    expect(within(items[1] as HTMLElement).getByText('AI duraklatıldı')).toBeInTheDocument();
    expect(within(items[1] as HTMLElement).getByText('AI konuşmayı insana devretti')).toBeInTheDocument();
    expect(within(items[1] as HTMLElement).getByRole('button')).toHaveAttribute('aria-current', 'true');
    expect(f.calls).toEqual([{ subject: 'v2.conversation.q.list', input: {}, key: undefined }]);
  });

  it('the "insan bekliyor" list asks for attention and is kept current by the frames', async () => {
    const user = userEvent.setup();
    const onSelect = vi.fn();
    const f = fakeApi({ 'v2.conversation.q.list': list([conversationView({ id: A, attention: { kind: 'SEND_FAILED', code: 'REJECTED', since: T0 } })]) });
    const qc = client();
    const ui = (live: LiveState) => (
      <QueryClientProvider client={qc}><ConversationList api={f.api} live={live} attention selectedId={null} onSelect={onSelect} onAttentionChange={vi.fn()} /></QueryClientProvider>
    );
    const { rerender } = render(ui(EMPTY_LIVE_STATE));
    expect(await screen.findByRole('list', { name: 'İnsan bekliyor' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /İnsan bekliyor/ })).toHaveAttribute('aria-pressed', 'true');
    expect(f.calls[0]?.input).toEqual({ attention: true });
    await user.click(screen.getByRole('button', { name: /customer@example.net/ }));
    expect(onSelect).toHaveBeenCalledWith(A);
    rerender(ui({ ...EMPTY_LIVE_STATE, conversations: new Map([[A, { at: T0, value: { conversation: conversationView({ id: A, attention: null }), account: accountView() } }]]) }));
    expect(await screen.findByText('İnsan bekleyen konuşma yok.')).toBeInTheDocument();
    expect(f.calls).toHaveLength(1);
  });
});
```

`v2/console/src/conversations/ConversationsScreen.test.tsx`:

```tsx
import { afterEach, describe, expect, it } from 'vitest';
import { act, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { go } from '../shell/router';
import { EMPTY_LIVE_STATE } from '../stream/live-store';
import { fakeApi } from '../test/fake-api';
import { CONVERSATION_ID, T0, conversationView, getReply, historyReply, turnView } from '../test/fixtures';
import { ConversationsScreen } from './ConversationsScreen';

const conv = conversationView({ attention: { kind: 'SUPPRESSED_INBOUND', code: 'FIRST_CONTACT_UNAUTHENTICATED', since: T0 } });
const api = () => fakeApi({
  'v2.conversation.q.list': { conversations: [conv], nextCursor: null },
  'v2.conversation.q.get': getReply(conv),
  'v2.conversation.q.history': historyReply(conv, [turnView()]),
});
const mount = (f: ReturnType<typeof api>) => render(
  <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
    <ConversationsScreen api={f.api} live={EMPTY_LIVE_STATE} readOnly={false} />
  </QueryClientProvider>,
);
afterEach(() => { window.history.replaceState(null, '', '/'); });

describe('ConversationsScreen (contracts §6.6(h): the alert links)', () => {
  it('/conversations/<id>?attention=1 opens the attention list and that thread', async () => {
    window.history.replaceState(null, '', `/conversations/${CONVERSATION_ID}?attention=1`);
    const f = api();
    mount(f);
    expect(await screen.findByRole('list', { name: 'İnsan bekliyor' })).toBeInTheDocument();
    expect(await screen.findByRole('list', { name: 'Mesajlar' })).toBeInTheDocument();
    expect(f.of('v2.conversation.q.list')[0]?.input).toEqual({ attention: true });
    expect(f.of('v2.conversation.q.get')[0]?.input).toEqual({ conversationId: CONVERSATION_ID });
  });

  it('selecting and switching lists changes the URL; without a selection it asks for one', async () => {
    const user = userEvent.setup();
    window.history.replaceState(null, '', '/conversations');
    mount(api());
    expect(await screen.findByText('Soldaki listeden bir konuşma seçin.')).toBeInTheDocument();
    await user.click(await screen.findByRole('button', { name: /customer@example.net/ }));
    expect(`${window.location.pathname}${window.location.search}`).toBe(`/conversations/${CONVERSATION_ID}`);
    expect(await screen.findByRole('list', { name: 'Mesajlar' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: /İnsan bekliyor/ }));
    expect(`${window.location.pathname}${window.location.search}`).toBe(`/conversations/${CONVERSATION_ID}?attention=1`);
    act(() => { go('/conversations'); });
    expect(await screen.findByText('Soldaki listeden bir konuşma seçin.')).toBeInTheDocument();
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/console exec vitest run src/conversations/ConversationList.test.tsx src/conversations/ConversationsScreen.test.tsx`
Expected: FAIL — `Failed to resolve import "./ConversationList"` and `"./ConversationsScreen"`.

- [ ] **Step 3: Implement**

`v2/console/src/conversations/ConversationList.tsx`:

```tsx
import { useQuery } from '@tanstack/react-query';
import { RPC } from '@jeeta/contracts';
import { ApiError, type ApiClient } from '../api/http-client';
import { Badge, Button, Callout, cn } from '../components/ui';
import { formatDateTime } from '../core/format';
import type { LiveState } from '../stream/live-store';
import { overlayList } from './live-overlay';
import { attentionText } from './reason-text';

export type ConversationsApi = Pick<ApiClient, 'call'>;
const CHANNEL_LABEL = { EMAIL: 'E-posta', WHATSAPP: 'WhatsApp', INSTAGRAM: 'Instagram' } as const;

export interface ConversationListProps {
  api: ConversationsApi;
  live: LiveState;
  /** true = the "insan bekliyor" list (spec §7.3 "Operatörün dikkati"). */
  attention: boolean;
  selectedId: string | null;
  onSelect: (id: string) => void;
  onAttentionChange: (attention: boolean) => void;
}

/** Spec §7.8: every conversation with its channel, or only those that wait for a human. Read once, then the frames. */
export function ConversationList({ api, live, attention, selectedId, onSelect, onAttentionChange }: ConversationListProps) {
  const q = useQuery({
    queryKey: ['conversations', 'list', attention],
    queryFn: () => api.call('v2.conversation.q.list', attention ? { attention: true } : {}, RPC['v2.conversation.q.list'].response),
  });
  const rows = q.data === undefined ? [] : overlayList(q.data.conversations, live.conversations, { attention });
  const title = attention ? 'İnsan bekliyor' : 'Konuşmalar';
  return (
    <div className="flex min-h-0 flex-col gap-2">
      <div className="flex gap-1" role="group" aria-label="Liste">
        <Button type="button" size="sm" variant={attention ? 'outline' : 'secondary'} aria-pressed={!attention} onClick={() => onAttentionChange(false)}>Tümü</Button>
        <Button type="button" size="sm" variant={attention ? 'secondary' : 'outline'} aria-pressed={attention} onClick={() => onAttentionChange(true)}>İnsan bekliyor</Button>
      </div>
      {q.isError && <Callout tone="danger">{q.error instanceof ApiError ? q.error.message : 'Konuşmalar okunamadı.'}</Callout>}
      {q.isPending && <p className="text-sm text-muted-foreground">Konuşmalar yükleniyor.</p>}
      {q.isSuccess && rows.length === 0 && <p className="text-sm text-muted-foreground">{attention ? 'İnsan bekleyen konuşma yok.' : 'Konuşma yok.'}</p>}
      <ul aria-label={title} className="flex flex-col gap-1">
        {rows.map((c) => (
          <li key={c.id}>
            <button type="button" aria-current={c.id === selectedId ? 'true' : undefined} onClick={() => onSelect(c.id)}
              className={cn('flex w-full flex-col gap-1 rounded-lg border border-border px-3 py-2 text-start text-sm', c.id === selectedId ? 'bg-surface-muted' : 'bg-surface')}>
              <span className="flex flex-wrap items-center gap-2">
                <span className="font-medium">{c.contact.address.value}</span>
                <Badge tone="neutral" size="sm">{CHANNEL_LABEL[c.channel]}</Badge>
                {c.status === 'CLOSED' && <Badge tone="neutral" size="sm">Kapalı</Badge>}
                {c.awaitingReply && <Badge tone="info" size="sm">Yanıt bekliyor</Badge>}
                {c.ai.paused && <Badge tone="warning" size="sm">AI duraklatıldı</Badge>}
                {c.unconfirmedOutbound > 0 && <Badge tone="warning" size="sm">Doğrulanamayan gönderim</Badge>}
              </span>
              {c.subject !== null && <span className="text-muted-foreground">{c.subject}</span>}
              {c.attention !== null && <span className="text-warning" data-code={c.attention.code ?? c.attention.kind}>{attentionText(c.attention.kind, c.attention.code)}</span>}
              <span className="text-caption text-muted-foreground">{formatDateTime(c.lastMessageAt)}</span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}
```

`v2/console/src/conversations/ConversationsScreen.tsx`:

```tsx
import { Card, CardContent } from '../components/ui';
import { attentionOf, conversationIdOf, conversationPath, go, useLocation } from '../shell/router';
import type { LiveState } from '../stream/live-store';
import { ConversationList, type ConversationsApi } from './ConversationList';
import { ThreadPane } from './ThreadPane';

/** Spec §7.8 Konuşmalar. The URL holds the state: `/conversations[/<id>][?attention=1]` (the links alerts carry). */
export function ConversationsScreen({ api, live, readOnly }: { api: ConversationsApi; live: LiveState; readOnly: boolean }) {
  const { pathname, search } = useLocation();
  const selectedId = conversationIdOf(pathname);
  const attention = attentionOf(search);
  return (
    <div className="grid gap-4 md:grid-cols-[22rem_1fr]">
      <ConversationList api={api} live={live} attention={attention} selectedId={selectedId}
        onSelect={(id) => go(conversationPath(id, attention))} onAttentionChange={(a) => go(conversationPath(selectedId, a))} />
      {selectedId === null
        ? <Card><CardContent className="p-4 text-sm text-muted-foreground">Soldaki listeden bir konuşma seçin.</CardContent></Card>
        : <ThreadPane key={selectedId} api={api} conversationId={selectedId} live={live} readOnly={readOnly} attention={attention} />}
    </div>
  );
}
```

In `v2/console/src/shell/App.tsx`:

1. After `import { BoardScreen } from '../board/BoardScreen';` add `import { ConversationsScreen } from '../conversations/ConversationsScreen';`.
2. Replace
   ```tsx
           {route === 'board'
             ? <BoardScreen live={live} stream={stream} session={session} api={s.api} />
             : <SetupScreen api={s.api} readOnly={readOnly} onSessionEnded={endSession} onTotpChanged={setNewBackupCodes} />}
   ```
   with
   ```tsx
           {route === 'board' && <BoardScreen live={live} stream={stream} session={session} api={s.api} />}
           {route === 'conversations' && <ConversationsScreen api={s.api} live={live} readOnly={readOnly} />}
           {route === 'setup' && <SetupScreen api={s.api} readOnly={readOnly} onSessionEnded={endSession} onTotpChanged={setNewBackupCodes} />}
   ```

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/console typecheck && pnpm --filter @jeeta/console exec vitest run src/conversations src/shell`
Expected: PASS — `ConversationList.test.tsx` (2), `ConversationsScreen.test.tsx` (2), the earlier conversation suites, plan 04's `App.test.tsx` and Task 9's `router.test.ts`; the type-check exits 0.

- [ ] **Step 5: Commit**

```bash
git add console/src/conversations/ConversationList.tsx console/src/conversations/ConversationList.test.tsx console/src/conversations/ConversationsScreen.tsx console/src/conversations/ConversationsScreen.test.tsx console/src/shell/App.tsx
git commit -m "feat(v2-console): the conversations screen with the human-waiting list, routed by the alert links"
```

---

### Task 13: The global-stop button on the board

Spec §7.8 Canlı pano ("müdahale: … **genel durdurma**"), §7.3 "Genel durdurma" (`global-stop` writes `v2-control.sendsHalted` and cancels pending AI sends; lifting it — `global-resume` — needs a step-up; with the console unreachable `jeeta stop-all` does it from the machine), §8.5 (re-trigger of the newest young turn; older ones stay in "insan bekliyor"), §10.3 ("tek komutla bütün gönderimler ≤ 1 saniyede durur"); contracts §6.3(c) `global-stop` / `global-resume` (`ConvSendsHaltedResponse`), §7.3 routes `POST /api/control/sends/stop` (no step-up) and `/resume` (step-up `always`), §7.4 `control` frames (`SettingsView`).

Stopping is one click and is offered in every state the console can still send in — also when the state is unknown (an emergency brake must not wait for a status read). Resuming asks for a confirmation that says what will happen, and the API client turns the gateway's `STEP_UP_REQUIRED` into the TOTP dialog and resends with the same `Idempotency-Key` (plan 04 Task 18). The control sits above the health panels, so it is there before the first health snapshot and while the monitor is down. Its state is the conversation service's settings from the stream; until the first `control` frame it falls back to the monitor's reading of `v2-control.sendsHalted`; after its own reply it shows the reply until a newer frame arrives (the Task 11 rule, no clock compared). Its sentences differ from the board's indicator pills, so plan 04's `BoardScreen.test.tsx` keeps finding exactly one of each.

**Files:**
- Create: `v2/console/src/board/GlobalStopControl.tsx`
- Modify: `v2/console/src/board/BoardScreen.tsx`
- Test: `v2/console/src/board/GlobalStopControl.test.tsx`

**Interfaces:**
- Consumes: plan 04 — `ApiClient`, `ApiError`, `StatusPill`, kit `Button`, `Callout`, `Card`, `CardContent`, `CardHeader`, `CardTitle`, `Dialog`, `DialogContent`, `DialogDescription`, `DialogFooter`, `DialogHeader`, `DialogTitle`, `Field`, `Input`, `formatClock`, `type Stamped`, `EMPTY_LIVE_STATE`, `BoardScreen`, fixtures `settingsView`, `activeSession`, `T0`; Task 9 `fakeApi`; `RPC`, `type SettingsView` from `@jeeta/contracts`.
- Produces: `type GlobalStopApi = Pick<ApiClient, 'call'>`, `interface GlobalStopControlProps { api; control: Stamped<SettingsView> | null; fallbackHalted: boolean | null; readOnly: boolean; stale?: boolean }`, `<GlobalStopControl />`, `haltedByText(by: SettingsView['sendsHaltedBy']): string`.

- [ ] **Step 1: Write the failing test**

`v2/console/src/board/GlobalStopControl.test.tsx`:

```tsx
import { describe, expect, it } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { EMPTY_LIVE_STATE } from '../stream/live-store';
import { fakeApi, type ReplyFn } from '../test/fake-api';
import { T0, activeSession, settingsView } from '../test/fixtures';
import { BoardScreen } from './BoardScreen';
import { GlobalStopControl, haltedByText } from './GlobalStopControl';

const running = { at: T0, value: settingsView({ sendsHalted: false }) };
const byBreakglass = {
  at: T0, value: settingsView({ sendsHalted: true, sendsHaltedAt: T0, sendsHaltedBy: { kind: 'system', id: 'breakglass' }, haltReason: 'stop-all' }),
};

describe('GlobalStopControl (spec §7.3 "Genel durdurma", §8.5)', () => {
  it('one click stops; a second click while it runs sends nothing more; the reply is shown at once', async () => {
    const user = userEvent.setup();
    let resolve: (v: unknown) => void = () => undefined;
    const f = fakeApi({ 'v2.conversation.cmd.global-stop': (() => new Promise((r) => { resolve = r; })) as ReplyFn });
    render(<GlobalStopControl api={f.api} control={running} fallbackHalted={null} readOnly={false} />);
    expect(screen.getByText('Şu an: gönderimler açık')).toHaveAttribute('data-tone', 'green');
    const stop = screen.getByRole('button', { name: 'Gönderimleri durdur' });
    await user.click(stop);
    await user.click(stop);
    expect(f.of('v2.conversation.cmd.global-stop').map((c) => c.input)).toEqual([{ reason: null }]);
    resolve({ sendsHalted: true, changed: true, at: '2026-10-02T12:00:03.000Z' });
    expect(await screen.findByText('Gönderimler durduruldu (15:00:03). Gelen mesajlar kaydedilmeye devam ediyor; hiçbir yanıt gönderilmiyor.')).toBeInTheDocument();
    expect(screen.getByText('Şu an: gönderimler durduruldu')).toHaveAttribute('data-tone', 'red');
    expect(screen.getByRole('button', { name: 'Gönderimleri yeniden başlat' })).toBeEnabled();
  });

  it('the reason is optional and trimmed; a halt by the machine says who and when', async () => {
    const user = userEvent.setup();
    const f = fakeApi({ 'v2.conversation.cmd.global-stop': { sendsHalted: true, changed: true, at: T0 } });
    const { unmount } = render(<GlobalStopControl api={f.api} control={null} fallbackHalted={null} readOnly={false} />);
    expect(screen.getByText('Şu an: gönderim durumu bilinmiyor')).toHaveAttribute('data-tone', 'grey');
    await user.type(screen.getByLabelText('Neden (isteğe bağlı)'), '  yanlış yanıtlar  ');
    await user.click(screen.getByRole('button', { name: 'Gönderimleri durdur' }));
    await waitFor(() => expect(f.of('v2.conversation.cmd.global-stop').map((c) => c.input)).toEqual([{ reason: 'yanlış yanıtlar' }]));
    unmount();
    render(<GlobalStopControl api={f.api} control={byBreakglass} fallbackHalted={true} readOnly={false} />);
    expect(screen.getByText('Durduran: makineden (jeeta stop-all) · 15:00:00 · Neden: stop-all')).toBeInTheDocument();
    expect([haltedByText({ kind: 'operator', id: '01900000-0000-7000-8000-000000000101', stepUpAt: 0 }), haltedByText(null)]).toEqual(['operatör', 'bilinmiyor']);
  });

  it('resume asks first, says what will happen, then sends global-resume once', async () => {
    const user = userEvent.setup();
    const f = fakeApi({ 'v2.conversation.cmd.global-resume': { sendsHalted: false, changed: true, at: '2026-10-02T12:10:00.000Z' } });
    render(<GlobalStopControl api={f.api} control={byBreakglass} fallbackHalted={null} readOnly={false} />);
    await user.click(screen.getByRole('button', { name: 'Gönderimleri yeniden başlat' }));
    const dialog = await screen.findByRole('dialog', { name: 'Gönderimler yeniden başlatılsın mı?' });
    expect(dialog).toHaveTextContent('daha eskileri "insan bekliyor" listesinde kalır');
    await user.click(within(dialog).getByRole('button', { name: 'Vazgeç' }));
    expect(f.of('v2.conversation.cmd.global-resume')).toHaveLength(0);
    await user.click(screen.getByRole('button', { name: 'Gönderimleri yeniden başlat' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Yeniden başlat' }));
    expect(await screen.findByText('Gönderimler yeniden başladı (15:10:00). Her konuşmanın en yeni ve yeterince genç yanıtsız mesajı AI’a yeniden verildi.')).toBeInTheDocument();
    expect(f.of('v2.conversation.cmd.global-resume').map((c) => c.input)).toEqual([{}]);
    expect(screen.getByText('Şu an: gönderimler açık')).toBeInTheDocument();
  });

  it('read-only: the console cannot send, and says how to stop from the machine', () => {
    render(<GlobalStopControl api={fakeApi({}).api} control={running} fallbackHalted={null} readOnly />);
    expect(screen.getByRole('button', { name: 'Gönderimleri durdur' })).toBeDisabled();
    expect(screen.getByText(/sudo jeeta stop-all --reason/)).toBeInTheDocument();
  });

  it('a stale stream greys its pill like every other pill of the board', () => {
    render(<GlobalStopControl api={fakeApi({}).api} control={running} fallbackHalted={null} readOnly={false} stale />);
    const pill = screen.getByText('bayat · Şu an: gönderimler açık');
    expect(pill).toHaveAttribute('data-stale', 'true');
  });

  it('the board shows it before the first health snapshot', () => {
    render(<BoardScreen live={{ ...EMPTY_LIVE_STATE, control: running }} stream={{ kind: 'connecting' }} session={activeSession(Date.parse(T0) + 600_000)} api={fakeApi({}).api} />);
    expect(screen.getByRole('region', { name: 'Genel durdurma' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Gönderimleri durdur' })).toBeEnabled();
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run: `pnpm --filter @jeeta/console exec vitest run src/board/GlobalStopControl.test.tsx`
Expected: FAIL with `Failed to resolve import "./GlobalStopControl"`.

- [ ] **Step 3: Implement**

`v2/console/src/board/GlobalStopControl.tsx`:

```tsx
import { useRef, useState } from 'react';
import { RPC, type SettingsView } from '@jeeta/contracts';
import { ApiError, type ApiClient } from '../api/http-client';
import { StatusPill } from '../components/StatusPill';
import {
  Button, Callout, Card, CardContent, CardHeader, CardTitle, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, Field, Input,
} from '../components/ui';
import { formatClock } from '../core/format';
import type { Stamped } from '../stream/live-store';

export type GlobalStopApi = Pick<ApiClient, 'call'>;
export interface GlobalStopControlProps {
  api: GlobalStopApi;
  /** The conversation service's settings from the stream (contracts §7.4 `control` frames). */
  control: Stamped<SettingsView> | null;
  /** The monitor's reading of v2-control.sendsHalted, used until the first control frame. */
  fallbackHalted: boolean | null;
  readOnly: boolean;
  /** The stream is stale: the pill is drawn grey with "bayat" like every other pill of the board (plan 04). */
  stale?: boolean;
}
type Message = { tone: 'success' | 'danger'; text: string };

export function haltedByText(by: SettingsView['sendsHaltedBy']): string {
  if (by === null) return 'bilinmiyor';
  if (by.kind === 'system' && by.id === 'breakglass') return 'makineden (jeeta stop-all)';
  if (by.kind === 'operator') return 'operatör';
  return 'sistem';
}

/** Spec §7.3 "Genel durdurma": stop in one click; resume after a confirmation and a step-up (the API client asks it). */
export function GlobalStopControl({ api, control, fallbackHalted, readOnly, stale = false }: GlobalStopControlProps) {
  const [reason, setReason] = useState('');
  const [busy, setBusy] = useState<'stop' | 'resume' | null>(null);
  const [message, setMessage] = useState<Message | null>(null);
  const [asking, setAsking] = useState(false);
  const [local, setLocal] = useState<{ halted: boolean; liveAtWhenSet: string | null } | null>(null);
  const inFlight = useRef(false);
  const liveAt = control?.at ?? null;
  const ownReply = local !== null && local.liveAtWhenSet === liveAt;
  const halted: boolean | null = ownReply ? local.halted : control !== null ? control.value.sendsHalted : fallbackHalted;

  const run = async (kind: 'stop' | 'resume'): Promise<void> => {
    if (inFlight.current) return;
    inFlight.current = true;
    setBusy(kind);
    setMessage(null);
    try {
      if (kind === 'stop') {
        const r = await api.call('v2.conversation.cmd.global-stop', { reason: reason.trim() === '' ? null : reason.trim() }, RPC['v2.conversation.cmd.global-stop'].response);
        setLocal({ halted: r.sendsHalted, liveAtWhenSet: liveAt });
        setMessage({ tone: 'success', text: `Gönderimler durduruldu (${formatClock(r.at)}). Gelen mesajlar kaydedilmeye devam ediyor; hiçbir yanıt gönderilmiyor.` });
        setReason('');
      } else {
        const r = await api.call('v2.conversation.cmd.global-resume', {}, RPC['v2.conversation.cmd.global-resume'].response);
        setLocal({ halted: r.sendsHalted, liveAtWhenSet: liveAt });
        setMessage({ tone: 'success', text: `Gönderimler yeniden başladı (${formatClock(r.at)}). Her konuşmanın en yeni ve yeterince genç yanıtsız mesajı AI’a yeniden verildi.` });
      }
    } catch (e) {
      setMessage({ tone: 'danger', text: e instanceof ApiError ? e.message : 'Beklenmeyen bir hata oluştu.' });
    } finally {
      inFlight.current = false;
      setBusy(null);
    }
  };

  const settings = control?.value ?? null;
  return (
    <Card role="region" aria-label="Genel durdurma">
      <CardHeader><CardTitle>Genel durdurma</CardTitle></CardHeader>
      <CardContent className="flex flex-col gap-3">
        {halted === true && <StatusPill tone="red" stale={stale} label="Şu an: gönderimler durduruldu" />}
        {halted === false && <StatusPill tone="green" stale={stale} label="Şu an: gönderimler açık" />}
        {halted === null && <StatusPill tone="grey" stale={stale} label="Şu an: gönderim durumu bilinmiyor" />}
        {halted === true && !ownReply && settings !== null && settings.sendsHalted && (
          <p className="text-sm">
            {`Durduran: ${haltedByText(settings.sendsHaltedBy)} · ${formatClock(settings.sendsHaltedAt)}${settings.haltReason ? ` · Neden: ${settings.haltReason}` : ''}`}
          </p>
        )}
        {message !== null && <Callout tone={message.tone}>{message.text}</Callout>}
        {readOnly && (
          <Callout tone="warning">Konsol salt-okunur; gönderimleri durdurmak için makinede şunu çalıştırın: sudo jeeta stop-all --reason "…"</Callout>
        )}
        {halted !== true && (
          <div className="flex flex-wrap items-end gap-2">
            <Field label="Neden (isteğe bağlı)">
              {({ id }) => <Input id={id} value={reason} maxLength={200} disabled={readOnly} onChange={(e) => setReason(e.target.value)} />}
            </Field>
            <Button type="button" variant="destructive" disabled={readOnly || busy !== null} loading={busy === 'stop'} onClick={() => void run('stop')}>
              Gönderimleri durdur
            </Button>
          </div>
        )}
        {halted === true && (
          <Button type="button" variant="outline" disabled={readOnly || busy !== null} loading={busy === 'resume'} onClick={() => setAsking(true)}>
            Gönderimleri yeniden başlat
          </Button>
        )}
        <Dialog open={asking} onOpenChange={(o) => { if (!o) setAsking(false); }}>
          <DialogContent>
            <DialogHeader>
              <DialogTitle>Gönderimler yeniden başlatılsın mı?</DialogTitle>
              <DialogDescription>
                Yeniden başlatınca her konuşmanın en yeni ve yeterince genç yanıtsız mesajı AI’a yeniden verilir; daha eskileri "insan bekliyor" listesinde kalır. Bu işlem doğrulama kodu ister.
              </DialogDescription>
            </DialogHeader>
            <DialogFooter>
              <Button type="button" variant="outline" onClick={() => setAsking(false)}>Vazgeç</Button>
              <Button type="button" onClick={() => { setAsking(false); void run('resume'); }}>Yeniden başlat</Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      </CardContent>
    </Card>
  );
}
```

In `v2/console/src/board/BoardScreen.tsx`:

1. After `import { MaintenancePanel } from './MaintenancePanel';` add `import { GlobalStopControl } from './GlobalStopControl';`.
2. Replace the line
   ```tsx
         {live.degraded.includes('monitor') && <Callout tone="warning">Monitör şu an yanıt vermiyor; son bilinen durum gösteriliyor.</Callout>}
   ```
   with
   ```tsx
         <GlobalStopControl api={api} control={live.control} fallbackHalted={health?.control.sendsHalted ?? null} readOnly={readOnly} stale={stale} />
         {live.degraded.includes('monitor') && <Callout tone="warning">Monitör şu an yanıt vermiyor; son bilinen durum gösteriliyor.</Callout>}
   ```
3. Replace the doc comment `/** Spec §7.8 "Canlı pano". The global stop button is plan 09's. */` with `/** Spec §7.8 "Canlı pano", with the global stop of §7.3 above the health panels (plan 09). */`.

- [ ] **Step 4: Run it and see it pass**

Run: `pnpm --filter @jeeta/console typecheck && pnpm --filter @jeeta/console exec vitest run src/board`
Expected: PASS — `GlobalStopControl.test.tsx` (6) and plan 04's `BoardScreen.test.tsx` (6, unchanged: the control makes no call on render, its button is disabled in read-only, its sentences differ from the indicator pills, and its pill is stale with the rest of the board).

- [ ] **Step 5: Commit**

```bash
git add console/src/board/GlobalStopControl.tsx console/src/board/GlobalStopControl.test.tsx console/src/board/BoardScreen.tsx
git commit -m "feat(v2-console): the global-stop button with a confirmed, step-up resume"
```

---

### Task 14: Kurulum — the business mailboxes, the probe address and the probe mailbox

Spec §7.8 Kurulum ("Posta kutuları (iş / prob) … bağla, doğrula, düzenle") and its rule "Bir kurulum adımı ancak ilk başarılı probdan sonra 'tamam' sayılır", §7.2 "Posta kutusu türü" (password SMTP + IMAP; verify forces a real login), "v1 ile aynı kutuyu paylaşma yasağı" ("bağlama ekranı bunu sorar"), the no-`Authentication-Results` warning ("pano 'sahte gönderici koruması yok' der"), §7.6 (the probe mailbox credential lives only in the monitor), §12.2 (the probe mailbox at another provider); contracts §6.2(c) `connect-mailbox` (BUSINESS and PROBE arms), `update-mailbox` (an absent password = unchanged), `verify-mailbox`, `pause-mailbox` / `resume-mailbox`, `q.mailboxes`, `q.mailbox-health`; §6.6(c) `set-probe-mailbox` (+ E3) and `q.alert-channels.probeMailbox`; step-up `always` for connect, update and set-probe-mailbox (the API client asks for it). The form is a rebuild of v1's `frontend/src/pages/marketing/accounts/EmailChannelDialog.tsx` password path — its rule at lines 272–273 (a password is never trimmed; an empty password field means "unchanged") is kept — without the OAuth branch (v2 has none at launch, spec §7.2); because Microsoft 365 has switched password IMAP off (spec §7.2 "Posta kutusu türü"), the form warns as soon as the IMAP host is a Microsoft 365 one (`outlook.office365.com`, `outlook.office.com`) — such a mailbox would fail verify with `IMAP_AUTH` and needs the XOAUTH2 phase brought forward. The health card follows v1's `frontend/src/pages/marketing/settings/EmailHealthCard.tsx` (the send / receive lanes of lines 317–321 and `Lane` of lines 405–413) over v2's `MailboxHealthView`; it shows the times the mail service reports and computes no age. Secrets are sent once and the password fields are emptied after a save (plan 04's rule for alert channels).

**Files:**
- Create: `v2/console/src/setup/form-errors.ts`, `v2/console/src/setup/mail-text.ts`, `v2/console/src/setup/ServerFields.tsx`, `v2/console/src/setup/MailboxForm.tsx`, `v2/console/src/setup/MailboxHealthCard.tsx`, `v2/console/src/setup/MailboxesSection.tsx`, `v2/console/src/setup/ProbeMailboxSection.tsx`
- Modify: `v2/console/src/setup/SetupScreen.tsx`, `v2/console/src/setup/SetupScreen.test.tsx`, `v2/console/src/shell/App.tsx`
- Test: `v2/console/src/setup/MailboxForm.test.tsx`, `v2/console/src/setup/MailboxesSection.test.tsx`, `v2/console/src/setup/ProbeMailboxSection.test.tsx`

**Interfaces:**
- Consumes: Task 9 — `laneReasonText`, `loginErrorText`, `UNKNOWN_DETAIL` (`conversations/reason-text.ts`), `fakeApi`, `apiError`, fixtures `mailboxView`, `mailboxHealthView`, `MAILBOX_ID`, `T0`; plan 04 — `SetupApi` (`setup/SetupScreen.tsx`), `ApiError`, `errorText`, `formatClock`, `formatDateTime`, `toneOfState` (`core/state-tone.ts`), `StatusPill`, kit `Badge`, `Button`, `Callout`, `Card`, `CardContent`, `CardDescription`, `CardHeader`, `CardTitle`, `Field`, `Input`, `QueryStateBoundary`, `EMPTY_LIVE_STATE`, `type LiveState`, fixtures `healthSnapshot`, `probeStatusView`, `alertChannelsReply`; `RPC`, `MAILBOX_LANE_REASONS`, `type MailboxView`, `type MailboxHealthView`, `type MailboxLaneReason`, `type RpcResponse` from `@jeeta/contracts`.
- Produces: `invalidText(issues, labels): string`; `checkCodeText(code: string | null): string`, `checkText(c: { state: 'up' | 'down' | 'unknown'; code: string | null }): string`; `interface ServerValues`, `emptyServer(port)`, `serverValuesOf(view)`, `serverOf(values, fallbackUser)`, `serverLabels(key, name)`, `<ServerFields name values onChange disabled passwordHint? />`; `type MailboxFormMode`, `<MailboxForm api mode disabled onDone />`, `NO_AUTH_RESULTS`, `M365_IMAP_HINT`, `isMicrosoft365Host(host: string): boolean`; `<MailboxHealthCard api mailboxId />`; `<MailboxesSection api disabled live />`; `<ProbeMailboxSection api disabled />`; `SetupScreenProps.live?: LiveState`.

- [ ] **Step 1: Write the failing tests**

`v2/console/src/setup/MailboxForm.test.tsx`:

```tsx
import { describe, expect, it, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { fakeApi } from '../test/fake-api';
import { MAILBOX_ID, T0, mailboxView } from '../test/fixtures';
import { checkCodeText, checkText } from './mail-text';
import { M365_IMAP_HINT, MailboxForm, isMicrosoft365Host } from './MailboxForm';

const verification = (smtpState: 'up' | 'down', code: string | null) => ({
  mailboxId: MAILBOX_ID, smtp: { state: smtpState, checkedAt: T0, latencyMs: 40, code, detail: null },
  imap: { state: 'up' as const, checkedAt: T0, latencyMs: 30, code: null, detail: null }, authResultsPresent: false, cached: false, at: T0,
});

describe('MailboxForm (spec §7.2 "Posta kutusu türü", "v1 ile aynı kutuyu paylaşma yasağı")', () => {
  it('turns server check codes into sentences', () => {
    expect([checkCodeText('535'), checkCodeText('421'), checkCodeText('TLS_FAILED'), checkCodeText('ODD'), checkCodeText(null)])
      .toEqual(['sunucu reddetti', 'sunucu geçici bir hata verdi', 'güvenli bağlantı kurulamadı (sertifika)', 'tanınmayan ayrıntı kodu', 'nedeni bilinmiyor']);
    expect(checkText({ state: 'down', code: '535' })).toBe('çalışmıyor (sunucu reddetti)');
  });

  it('asks for the v1 confirmation and checks the fields before anything is sent', async () => {
    const user = userEvent.setup();
    const f = fakeApi({});
    render(<MailboxForm api={f.api} mode={{ kind: 'connect' }} disabled={false} onDone={vi.fn()} />);
    await user.click(screen.getByRole('button', { name: 'Bağla ve doğrula' }));
    expect(await screen.findByText('Bu posta kutusunun eski sisteme bağlı olmadığını onaylayın.')).toBeInTheDocument();
    await user.click(screen.getByLabelText('Bu posta kutusu eski sisteme (v1) bağlı değil; bağlıysa önce oradan kaldırdım.'));
    await user.type(screen.getByLabelText('E-posta adresi'), 'business@example.com');
    await user.clear(screen.getByLabelText('SMTP portu'));
    await user.click(screen.getByRole('button', { name: 'Bağla ve doğrula' }));
    expect(await screen.findByText(/^Girilen bilgiler geçerli değil: .*SMTP portu/)).toBeInTheDocument();
    expect(f.calls).toHaveLength(0);
  });

  it('connects with the exact request (user defaults to the address, the password is not trimmed) and reports the checks', async () => {
    const user = userEvent.setup();
    const onDone = vi.fn();
    const f = fakeApi({ 'v2.mail.cmd.connect-mailbox': { mailbox: mailboxView({ authResultsPresent: false }), verification: verification('up', null), replacedMailboxId: null } });
    render(<MailboxForm api={f.api} mode={{ kind: 'connect' }} disabled={false} onDone={onDone} />);
    await user.type(screen.getByLabelText('E-posta adresi'), 'business@example.com');
    await user.type(screen.getByLabelText('Görünen ad'), 'İşletme');
    await user.type(screen.getByLabelText('SMTP sunucusu'), 'smtp.example.com');
    await user.type(screen.getByLabelText('SMTP parolası'), ' sır ');
    await user.type(screen.getByLabelText('IMAP sunucusu'), 'imap.example.com');
    await user.type(screen.getByLabelText('IMAP parolası'), 'imap-pw');
    await user.click(screen.getByLabelText('Bu posta kutusu eski sisteme (v1) bağlı değil; bağlıysa önce oradan kaldırdım.'));
    await user.click(screen.getByRole('button', { name: 'Bağla ve doğrula' }));
    await waitFor(() => expect(onDone).toHaveBeenCalledWith('Posta kutusu bağlandı. SMTP: çalışıyor, IMAP: çalışıyor. Bu sunucu Authentication-Results damgalamıyor: sahte gönderici koruması yok; her ilk temas insana bırakılır.'));
    expect(f.of('v2.mail.cmd.connect-mailbox')[0]?.input).toEqual({
      role: 'BUSINESS', address: 'business@example.com', displayName: 'İşletme',
      smtp: { host: 'smtp.example.com', port: 465, secure: true, user: 'business@example.com', password: ' sır ' },
      imap: { host: 'imap.example.com', port: 993, secure: true, user: 'business@example.com', password: 'imap-pw' },
      inboundPolicy: 'ALL_SENDERS', v1ExclusivityConfirmed: true,
    });
    expect(screen.getByLabelText('SMTP parolası')).toHaveValue('');
  });

  it('edit: an empty password field means unchanged; a typed one is sent', async () => {
    const user = userEvent.setup();
    const f = fakeApi({ 'v2.mail.cmd.update-mailbox': { mailbox: mailboxView(), verification: null } });
    render(<MailboxForm api={f.api} mode={{ kind: 'edit', mailbox: mailboxView() }} disabled={false} onDone={vi.fn()} />);
    expect(screen.queryByLabelText('E-posta adresi')).toBeNull();
    await user.type(screen.getByLabelText('IMAP parolası'), 'yeni parola');
    await user.click(screen.getByRole('button', { name: 'Kaydet ve doğrula' }));
    await waitFor(() => expect(f.of('v2.mail.cmd.update-mailbox')).toHaveLength(1));
    expect(f.of('v2.mail.cmd.update-mailbox')[0]?.input).toEqual({
      mailboxId: MAILBOX_ID, displayName: 'İşletme', inboundPolicy: 'ALL_SENDERS',
      smtp: { host: 'smtp.example.com', port: 465, secure: true, user: 'business@example.com' },
      imap: { host: 'imap.example.com', port: 993, secure: true, user: 'business@example.com', password: 'yeni parola' },
    });
  });

  it('a Microsoft 365 IMAP host gets the XOAUTH2 warning (spec §7.2 "Posta kutusu türü")', async () => {
    const user = userEvent.setup();
    expect(['outlook.office365.com', 'Outlook.Office.com.', 'imap.example.com', 'outlook.office365.com.example.net'].map(isMicrosoft365Host))
      .toEqual([true, true, false, false]);
    render(<MailboxForm api={fakeApi({}).api} mode={{ kind: 'connect' }} disabled={false} onDone={vi.fn()} />);
    await user.type(screen.getByLabelText('IMAP sunucusu'), 'imap.example.com');
    expect(screen.queryByText(M365_IMAP_HINT)).toBeNull();
    await user.clear(screen.getByLabelText('IMAP sunucusu'));
    await user.type(screen.getByLabelText('IMAP sunucusu'), 'outlook.office365.com');
    expect(screen.getByText('Microsoft 365 parola ile IMAP girişini kapatıyor; bu kutu için XOAUTH2 desteği (sonraki faz) gerekir.')).toBeInTheDocument();
  });
});
```

`v2/console/src/setup/MailboxesSection.test.tsx`:

```tsx
import { describe, expect, it } from 'vitest';
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { EMPTY_LIVE_STATE, type LiveState } from '../stream/live-store';
import { fakeApi } from '../test/fake-api';
import { MAILBOX_ID, T0, healthSnapshot, mailboxHealthView, mailboxView, probeStatusView } from '../test/fixtures';
import { MailboxesSection } from './MailboxesSection';

const PROBE_ROW = '01900000-0000-7000-8000-00000000b002';
const rows = () => ({ mailboxes: [
  mailboxView({ authResultsPresent: false, probeCounterpartAddress: 'probe@example.org' }),
  mailboxView({ id: PROBE_ROW, role: 'PROBE', address: 'probe@example.org', displayName: 'Prob', probesMailboxId: MAILBOX_ID, probeCounterpartAddress: 'business@example.com', smtp: null, imap: null, hasCredentials: false }),
] });
const withHealth = (lastSuccessAt: string | null): LiveState => {
  const health = healthSnapshot({ probes: [probeStatusView({ kind: 'EMAIL', lastSuccessAt })] });
  return { ...EMPTY_LIVE_STATE, health: { at: health.at, value: health } };
};
const mount = (replies: Record<string, unknown>, live: LiveState = EMPTY_LIVE_STATE, disabled = false) => {
  const f = fakeApi({ 'v2.mail.q.mailboxes': rows(), 'v2.mail.q.mailbox-health': mailboxHealthView(), ...replies });
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}><MailboxesSection api={f.api} disabled={disabled} live={live} /></QueryClientProvider>);
  return f;
};

describe('MailboxesSection (spec §7.8 Kurulum)', () => {
  it('shows the mailbox, the missing sender check, its health, and "tamam" only after a successful probe', async () => {
    mount({}, withHealth(null));
    const box = await screen.findByRole('region', { name: 'Posta kutusu business@example.com' });
    expect(within(box).getByText('Kurulum tamamlanmadı: ilk başarılı prob bekleniyor')).toBeInTheDocument();
    expect(within(box).getByText(/sahte gönderici koruması yok/)).toBeInTheDocument();
    const health = await within(box).findByRole('region', { name: 'Posta kutusu sağlığı' });
    expect(within(health).getByText('dinliyor (IDLE) (15:00:00 itibarıyla)')).toBeInTheDocument();
    expect(within(health).getByText('Gönderim: çalışıyor')).toHaveAttribute('data-tone', 'green');
    expect(screen.getByText('probe@example.org → business@example.com')).toBeInTheDocument();
  });

  it('with a successful e-mail probe the step reads "tamam"', async () => {
    mount({}, withHealth(T0));
    const box = await screen.findByRole('region', { name: 'Posta kutusu business@example.com' });
    expect(within(box).getByText('Kurulum tamam (ilk başarılı prob: 02.10.2026 15:00)')).toBeInTheDocument();
  });

  it('verify, pause and resume send their command and say the result', async () => {
    const user = userEvent.setup();
    const f = mount({
      'v2.mail.cmd.verify-mailbox': { mailboxId: MAILBOX_ID, smtp: { state: 'down', checkedAt: T0, latencyMs: 50, code: '535', detail: null },
        imap: { state: 'up', checkedAt: T0, latencyMs: 30, code: null, detail: null }, authResultsPresent: true, cached: true, at: T0 },
      'v2.mail.cmd.pause-mailbox': mailboxView({ paused: { at: T0, by: { kind: 'operator', id: '01900000-0000-7000-8000-000000000101', stepUpAt: 0 }, reason: 'OPERATOR', note: null } }),
    });
    const box = await screen.findByRole('region', { name: 'Posta kutusu business@example.com' });
    await user.click(within(box).getByRole('button', { name: 'Doğrula' }));
    expect(await within(box).findByText('Doğrulama: SMTP çalışmıyor (sunucu reddetti), IMAP çalışıyor (son bir dakikadaki sonuç).')).toBeInTheDocument();
    await user.click(within(box).getByRole('button', { name: 'Duraklat' }));
    expect(await within(box).findByText('Posta kutusu duraklatıldı; gönderim yapılmaz.')).toBeInTheDocument();
    expect(f.calls.filter((c) => c.subject.includes('.cmd.')).map((c) => [c.subject, c.input])).toEqual([
      ['v2.mail.cmd.verify-mailbox', { mailboxId: MAILBOX_ID }],
      ['v2.mail.cmd.pause-mailbox', { mailboxId: MAILBOX_ID, note: null }],
    ]);
  });

  it('defines the probe address for a business mailbox', async () => {
    const user = userEvent.setup();
    const f = mount({ 'v2.mail.cmd.connect-mailbox': { mailbox: rows().mailboxes[1], verification: null, replacedMailboxId: null } });
    await screen.findByRole('region', { name: 'Posta kutusu business@example.com' });
    const form = screen.getByRole('region', { name: 'Prob adresi' });
    await user.type(within(form).getByLabelText('Prob e-posta adresi'), 'probe@example.org');
    await user.click(within(form).getByRole('button', { name: 'Prob adresini kaydet' }));
    expect(await within(form).findByText('Prob adresi kaydedildi. Posta servisi bu kutuya bağlanmaz; prob kimlik bilgisini aşağıdaki "Prob posta kutusu" bölümüne girin.')).toBeInTheDocument();
    expect(f.of('v2.mail.cmd.connect-mailbox')[0]?.input).toEqual({ role: 'PROBE', address: 'probe@example.org', displayName: 'Prob', probesMailboxId: MAILBOX_ID });
  });
});
```

`v2/console/src/setup/ProbeMailboxSection.test.tsx`:

```tsx
import { describe, expect, it } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fakeApi } from '../test/fake-api';
import { alertChannelsReply } from '../test/fixtures';
import { ProbeMailboxSection } from './ProbeMailboxSection';

const reply = (probeMailbox: ReturnType<typeof alertChannelsReply>['probeMailbox']) => ({ ...alertChannelsReply(), probeMailbox });

describe('ProbeMailboxSection (spec §7.6, §12.2; contracts §6.6(c) set-probe-mailbox)', () => {
  it('shows the stored state: masked address, the last login error as a sentence, the marker key not yet with mail', async () => {
    const f = fakeApi({ 'v2.monitor.q.alert-channels': reply({ configured: true, masked: 'p…e@example.org', verifiedAt: null, lastErrorCode: 'IMAP_AUTH', markerKeyDeliveredAt: null }) });
    render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}><ProbeMailboxSection api={f.api} disabled={false} /></QueryClientProvider>);
    const region = await screen.findByRole('region', { name: 'Prob posta kutusu' });
    expect(await within(region).findByText('p…e@example.org')).toBeInTheDocument();
    expect(within(region).getByText('IMAP kullanıcı adı ya da parola reddedildi.')).toBeInTheDocument();
    expect(within(region).getByText('henüz posta servisine verilmedi')).toBeInTheDocument();
    expect(within(region).queryByText('IMAP_AUTH')).toBeNull();
  });

  it('sends the credential once, empties the password fields and reports a failed login', async () => {
    const user = userEvent.setup();
    const f = fakeApi({
      'v2.monitor.q.alert-channels': reply({ configured: false, masked: null, verifiedAt: null, lastErrorCode: null, markerKeyDeliveredAt: '2026-10-02T12:00:00.000Z' }),
      'v2.monitor.cmd.set-probe-mailbox': { configured: true, masked: 'p…e@example.org', verifiedAt: null, lastErrorCode: 'SMTP_535', markerKeyDeliveredAt: '2026-10-02T12:00:00.000Z' },
    });
    render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}><ProbeMailboxSection api={f.api} disabled={false} /></QueryClientProvider>);
    const region = await screen.findByRole('region', { name: 'Prob posta kutusu' });
    await user.type(within(region).getByLabelText('Prob posta adresi'), 'probe@example.org');
    await user.type(within(region).getByLabelText('SMTP sunucusu'), 'smtp.example.org');
    await user.type(within(region).getByLabelText('SMTP parolası'), 'probe-pw');
    await user.type(within(region).getByLabelText('IMAP sunucusu'), 'imap.example.org');
    await user.type(within(region).getByLabelText('IMAP parolası'), 'probe-pw');
    await user.click(within(region).getByRole('button', { name: 'Kaydet ve giriş yap' }));
    expect(await within(region).findByText('Prob posta kutusu kaydedildi; giriş başarısız: SMTP sunucusu girişi reddetti.')).toBeInTheDocument();
    await waitFor(() => expect(within(region).getByLabelText('SMTP parolası')).toHaveValue(''));
    expect(f.of('v2.monitor.cmd.set-probe-mailbox').map((c) => c.input)).toEqual([{
      address: 'probe@example.org',
      smtp: { host: 'smtp.example.org', port: 465, secure: true, user: 'probe@example.org', password: 'probe-pw' },
      imap: { host: 'imap.example.org', port: 993, secure: true, user: 'probe@example.org', password: 'probe-pw' },
    }]);
  });
});
```

In `v2/console/src/setup/SetupScreen.test.tsx` (plan 04), replace

```tsx
const base = { 'v2.monitor.q.alert-channels': alertChannelsReply(), 'v2.auth.q.me': meReply() };
```

with

```tsx
const base = { 'v2.monitor.q.alert-channels': alertChannelsReply(), 'v2.auth.q.me': meReply(), 'v2.mail.q.mailboxes': { mailboxes: [] } };
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/console exec vitest run src/setup`
Expected: FAIL — `Failed to resolve import "./mail-text"`, `"./MailboxesSection"`, `"./ProbeMailboxSection"` (plan 04's `SetupScreen.test.tsx` and `meta-risk-statement.test.ts` still pass).

- [ ] **Step 3: Implement**

`v2/console/src/setup/form-errors.ts`:

```ts
/** One sentence naming the fields a zod check refused (the field labels, never the schema paths). */
export function invalidText(issues: ReadonlyArray<{ path: ReadonlyArray<PropertyKey> }>, labels: Readonly<Record<string, string>>): string {
  const names = new Set<string>();
  for (const issue of issues) names.add(labels[issue.path.map(String).join('.')] ?? 'form');
  return `Girilen bilgiler geçerli değil: ${[...names].join(', ')}.`;
}
```

`v2/console/src/setup/mail-text.ts`:

```ts
import { MAILBOX_LANE_REASONS, type MailboxLaneReason } from '@jeeta/contracts';
import { UNKNOWN_DETAIL, laneReasonText } from '../conversations/reason-text';

/** ServerCheckView.code (contracts §6.2(c)): an SMTP reply code, a MAILBOX_LANE_REASONS value or LOGIN_CAP — as a sentence. */
export function checkCodeText(code: string | null): string {
  if (code === null) return 'nedeni bilinmiyor';
  if (/^4\d\d$/.test(code)) return 'sunucu geçici bir hata verdi';
  if (/^5\d\d$/.test(code)) return 'sunucu reddetti';
  if ((MAILBOX_LANE_REASONS as readonly string[]).includes(code)) return laneReasonText(code as MailboxLaneReason);
  return UNKNOWN_DETAIL;
}

export function checkText(c: { state: 'up' | 'down' | 'unknown'; code: string | null }): string {
  if (c.state === 'up') return 'çalışıyor';
  if (c.state === 'unknown') return 'bilinmiyor';
  return `çalışmıyor (${checkCodeText(c.code)})`;
}
```

`v2/console/src/setup/ServerFields.tsx`:

```tsx
import { Field, Input } from '../components/ui';

export interface ServerValues { host: string; port: string; secure: boolean; user: string; password: string }
export const emptyServer = (port: number): ServerValues => ({ host: '', port: String(port), secure: true, user: '', password: '' });
export const serverValuesOf = (s: { host: string; port: number; secure: boolean; user: string }): ServerValues =>
  ({ host: s.host, port: String(s.port), secure: s.secure, user: s.user, password: '' });

/** v1 EmailChannelDialog.tsx:272-273: the password is never trimmed (it may begin or end with a space). */
export function serverOf(v: ServerValues, fallbackUser: string): { host: string; port: number; secure: boolean; user: string; password: string } {
  const port = v.port.trim();
  return { host: v.host.trim(), port: port === '' ? Number.NaN : Number(port), secure: v.secure, user: v.user.trim() === '' ? fallbackUser : v.user.trim(), password: v.password };
}

export function serverLabels(key: 'smtp' | 'imap', name: 'SMTP' | 'IMAP'): Record<string, string> {
  return {
    [`${key}.host`]: `${name} sunucusu`, [`${key}.port`]: `${name} portu`, [`${key}.secure`]: `${name} doğrudan TLS`,
    [`${key}.user`]: `${name} kullanıcısı`, [`${key}.password`]: `${name} parolası`,
  };
}

export function ServerFields({ name, values, onChange, disabled, passwordHint }: {
  name: 'SMTP' | 'IMAP'; values: ServerValues; onChange: (v: ServerValues) => void; disabled: boolean; passwordHint?: string;
}) {
  const set = (patch: Partial<ServerValues>): void => onChange({ ...values, ...patch });
  return (
    <fieldset className="grid gap-2 md:grid-cols-2" disabled={disabled}>
      <legend className="text-sm font-medium">{name}</legend>
      <Field label={`${name} sunucusu`}>{({ id }) => <Input id={id} value={values.host} autoComplete="off" onChange={(e) => set({ host: e.target.value })} />}</Field>
      <Field label={`${name} portu`}>{({ id }) => <Input id={id} value={values.port} inputMode="numeric" onChange={(e) => set({ port: e.target.value })} />}</Field>
      <label className="flex items-center gap-2 text-sm">
        <input type="checkbox" checked={values.secure} onChange={(e) => set({ secure: e.target.checked })} />
        {`${name} doğrudan TLS`}
      </label>
      <Field label={`${name} kullanıcısı`}>
        {({ id }) => <Input id={id} value={values.user} autoComplete="off" placeholder="boşsa e-posta adresi" onChange={(e) => set({ user: e.target.value })} />}
      </Field>
      <Field label={`${name} parolası`} hint={passwordHint}>
        {({ id, describedBy }) => (
          <Input id={id} type="password" autoComplete="new-password" aria-describedby={describedBy} value={values.password} onChange={(e) => set({ password: e.target.value })} />
        )}
      </Field>
      <p className="text-caption text-muted-foreground md:col-span-2">Doğrudan TLS kapalıyken STARTTLS zorunludur; şifresiz bağlantı kurulmaz.</p>
    </fieldset>
  );
}
```

`v2/console/src/setup/MailboxForm.tsx`:

```tsx
import { useState, type FormEvent } from 'react';
import { RPC, type MailboxView } from '@jeeta/contracts';
import { ApiError } from '../api/http-client';
import { Button, Callout, Field, Input } from '../components/ui';
import { errorText } from '../core/error-text';
import { invalidText } from './form-errors';
import { checkText } from './mail-text';
import { ServerFields, emptyServer, serverLabels, serverOf, serverValuesOf, type ServerValues } from './ServerFields';
import type { SetupApi } from './SetupScreen';

export type MailboxFormMode = { kind: 'connect' } | { kind: 'edit'; mailbox: MailboxView };
type Verification = { smtp: { state: 'up' | 'down' | 'unknown'; code: string | null }; imap: { state: 'up' | 'down' | 'unknown'; code: string | null }; authResultsPresent: boolean | null };

const POLICY_LABEL = { ALL_SENDERS: 'Herkesten (önerilen)', REPLIES_AND_KNOWN: 'Yalnız yanıtlar ve tanınan kişiler' } as const;
const LABELS: Readonly<Record<string, string>> = {
  address: 'E-posta adresi', displayName: 'Görünen ad', inboundPolicy: 'Kimden gelen posta işlensin', ...serverLabels('smtp', 'SMTP'), ...serverLabels('imap', 'IMAP'),
};
export const NO_AUTH_RESULTS = 'Bu sunucu Authentication-Results damgalamıyor: sahte gönderici koruması yok; her ilk temas insana bırakılır.';
/** Spec §7.2 "Posta kutusu türü": Microsoft 365 has switched password (basic-auth) IMAP off, so such a mailbox fails
 *  verify with IMAP_AUTH until the XOAUTH2 phase (spec §16) is brought forward. */
export const M365_IMAP_HINT = 'Microsoft 365 parola ile IMAP girişini kapatıyor; bu kutu için XOAUTH2 desteği (sonraki faz) gerekir.';
export const isMicrosoft365Host = (host: string): boolean => /(^|\.)outlook\.office(365)?\.com\.?$/i.test(host.trim());

const checksText = (v: Verification): string =>
  `SMTP: ${checkText(v.smtp)}, IMAP: ${checkText(v.imap)}.${v.authResultsPresent === false ? ` ${NO_AUTH_RESULTS}` : ''}`;

/** Connect a BUSINESS mailbox or edit one (step-up `always`: the API client asks for the TOTP). */
export function MailboxForm({ api, mode, disabled, onDone }: { api: SetupApi; mode: MailboxFormMode; disabled: boolean; onDone: (text: string) => void }) {
  const edit = mode.kind === 'edit' ? mode.mailbox : null;
  const [address, setAddress] = useState(edit?.address ?? '');
  const [displayName, setDisplayName] = useState(edit?.displayName ?? '');
  const [smtp, setSmtp] = useState<ServerValues>(edit?.smtp ? serverValuesOf(edit.smtp) : emptyServer(465));
  const [imap, setImap] = useState<ServerValues>(edit?.imap ? serverValuesOf(edit.imap) : emptyServer(993));
  const [policy, setPolicy] = useState<keyof typeof POLICY_LABEL>(edit?.inboundPolicy ?? 'ALL_SENDERS');
  const [v1Free, setV1Free] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const done = (text: string): void => {
    setSmtp({ ...smtp, password: '' });
    setImap({ ...imap, password: '' });
    onDone(text);
  };
  const run = async (work: () => Promise<string>): Promise<void> => {
    setBusy(true);
    try {
      done(await work());
    } catch (e) {
      setError(e instanceof ApiError ? e.message : 'Beklenmeyen bir hata oluştu.');
    } finally {
      setBusy(false);
    }
  };

  const submit = async (ev: FormEvent): Promise<void> => {
    ev.preventDefault();
    if (busy) return;
    setError(null);
    const user = (edit?.address ?? address).trim();
    if (edit === null) {
      if (!v1Free) { setError(errorText('MAIL_V1_EXCLUSIVITY_NOT_CONFIRMED')); return; }
      const parsed = RPC['v2.mail.cmd.connect-mailbox'].request.safeParse({
        role: 'BUSINESS', address: address.trim(), displayName: displayName.trim(), smtp: serverOf(smtp, user), imap: serverOf(imap, user),
        inboundPolicy: policy, v1ExclusivityConfirmed: v1Free,
      });
      if (!parsed.success) { setError(invalidText(parsed.error.issues, LABELS)); return; }
      await run(async () => {
        const r = await api.call('v2.mail.cmd.connect-mailbox', parsed.data, RPC['v2.mail.cmd.connect-mailbox'].response);
        return `Posta kutusu bağlandı.${r.verification === null ? '' : ` ${checksText(r.verification)}`}`;
      });
      return;
    }
    const patch = (v: ServerValues) => {
      const { password, ...rest } = serverOf(v, user);
      return password === '' ? rest : { ...rest, password };
    };
    const parsed = RPC['v2.mail.cmd.update-mailbox'].request.safeParse({
      mailboxId: edit.id, displayName: displayName.trim(), smtp: patch(smtp), imap: patch(imap), inboundPolicy: policy,
    });
    if (!parsed.success) { setError(invalidText(parsed.error.issues, LABELS)); return; }
    await run(async () => {
      const r = await api.call('v2.mail.cmd.update-mailbox', parsed.data, RPC['v2.mail.cmd.update-mailbox'].response);
      return `Posta kutusu güncellendi.${r.verification === null ? '' : ` ${checksText(r.verification)}`}`;
    });
  };

  return (
    <form className="flex flex-col gap-3" onSubmit={(ev) => void submit(ev)}>
      {error !== null && <Callout tone="danger">{error}</Callout>}
      {edit === null && (
        <Field label="E-posta adresi">{({ id }) => <Input id={id} value={address} autoComplete="off" onChange={(e) => setAddress(e.target.value)} />}</Field>
      )}
      <Field label="Görünen ad">{({ id }) => <Input id={id} value={displayName} onChange={(e) => setDisplayName(e.target.value)} />}</Field>
      <ServerFields name="SMTP" values={smtp} onChange={setSmtp} disabled={disabled} passwordHint={edit === null ? undefined : 'Boş bırakırsanız kayıtlı parola değişmez.'} />
      <ServerFields name="IMAP" values={imap} onChange={setImap} disabled={disabled} passwordHint={edit === null ? undefined : 'Boş bırakırsanız kayıtlı parola değişmez.'} />
      {isMicrosoft365Host(imap.host) && <Callout tone="warning">{M365_IMAP_HINT}</Callout>}
      <label className="flex flex-col gap-1 text-sm">
        Kimden gelen posta işlensin
        <select value={policy} disabled={disabled} onChange={(e) => setPolicy(e.target.value as keyof typeof POLICY_LABEL)}>
          {(Object.keys(POLICY_LABEL) as Array<keyof typeof POLICY_LABEL>).map((k) => <option key={k} value={k}>{POLICY_LABEL[k]}</option>)}
        </select>
      </label>
      {edit === null && (
        <label className="flex items-center gap-2 text-sm">
          <input type="checkbox" checked={v1Free} disabled={disabled} onChange={(e) => setV1Free(e.target.checked)} />
          Bu posta kutusu eski sisteme (v1) bağlı değil; bağlıysa önce oradan kaldırdım.
        </label>
      )}
      <Button type="submit" disabled={disabled || busy} loading={busy}>{edit === null ? 'Bağla ve doğrula' : 'Kaydet ve doğrula'}</Button>
    </form>
  );
}
```

`v2/console/src/setup/MailboxHealthCard.tsx`:

```tsx
import { useQuery } from '@tanstack/react-query';
import { RPC, type MailboxHealthView } from '@jeeta/contracts';
import { ApiError } from '../api/http-client';
import { StatusPill } from '../components/StatusPill';
import { Callout } from '../components/ui';
import { formatClock, formatDateTime } from '../core/format';
import { toneOfState } from '../core/state-tone';
import { laneReasonText } from '../conversations/reason-text';
import { checkText } from './mail-text';
import type { SetupApi } from './SetupScreen';

const WATCHER_LABEL: Readonly<Record<MailboxHealthView['watcher']['state'], string>> = {
  disconnected: 'bağlı değil', connecting: 'bağlanıyor', authenticated: 'giriş yapıldı', selected: 'gelen kutusu açık', idling: 'dinliyor (IDLE)',
};
type Lane = MailboxHealthView['lanes']['send'];
const laneTone = (l: Lane): 'green' | 'red' | 'grey' => (l.ok === null ? 'grey' : l.ok ? 'green' : 'red');
const laneText = (l: Lane): string => (l.ok === null ? 'bilinmiyor' : l.ok ? 'çalışıyor' : `çalışmıyor: ${laneReasonText(l.reason ?? 'UNKNOWN')}`);

/** v1 EmailHealthCard.tsx (lanes, lines 317-321 and 405-413) over v2's MailboxHealthView; times as reported, no ages. */
export function MailboxHealthCard({ api, mailboxId }: { api: SetupApi; mailboxId: string }) {
  const q = useQuery({
    queryKey: ['mail', 'health', mailboxId],
    queryFn: () => api.call('v2.mail.q.mailbox-health', { mailboxId }, RPC['v2.mail.q.mailbox-health'].response),
    refetchInterval: 5_000,
  });
  if (q.isPending) return <p className="text-sm text-muted-foreground">Sağlık bilgisi yükleniyor.</p>;
  if (q.isError) return <Callout tone="danger">{q.error instanceof ApiError ? q.error.message : 'Sağlık bilgisi okunamadı.'}</Callout>;
  const h = q.data;
  return (
    <div role="region" aria-label="Posta kutusu sağlığı" className="flex flex-col gap-2 text-sm">
      <div className="flex flex-wrap gap-2">
        <StatusPill tone={toneOfState(h.smtp.reachable.state)} label={`SMTP erişimi: ${checkText(h.smtp.reachable)}`} />
        <StatusPill tone={toneOfState(h.smtp.auth.state)} label={`SMTP girişi: ${checkText(h.smtp.auth)}`} />
        <StatusPill tone={laneTone(h.lanes.send)} label={`Gönderim: ${laneText(h.lanes.send)}`} />
        <StatusPill tone={laneTone(h.lanes.receive)} label={`Alım: ${laneText(h.lanes.receive)}`} />
      </div>
      <dl className="grid grid-cols-2 gap-x-4 gap-y-1">
        <dt className="text-muted-foreground">IMAP izleyici</dt><dd>{`${WATCHER_LABEL[h.watcher.state]} (${formatClock(h.watcher.since)} itibarıyla)`}</dd>
        <dt className="text-muted-foreground">Son başarılı NOOP</dt><dd>{formatClock(h.watcher.lastNoopOkAt)}</dd>
        <dt className="text-muted-foreground">Son boşaltma</dt><dd>{formatClock(h.watcher.lastDrainAt)}</dd>
        <dt className="text-muted-foreground">Son gelen posta</dt><dd>{formatDateTime(h.watcher.lastInboundAt)}</dd>
        <dt className="text-muted-foreground">Son saatteki IMAP girişi</dt><dd>{`${h.watcher.loginsLastHour} / 12`}</dd>
        {h.watcher.backoffUntil !== null && (<><dt className="text-muted-foreground">Yeniden bağlanma</dt><dd>{formatClock(h.watcher.backoffUntil)}</dd></>)}
        <dt className="text-muted-foreground">Bekleyen gönderim</dt><dd>{h.outbound.pending}</dd>
        <dt className="text-muted-foreground">Gönderildiği doğrulanamayan</dt><dd>{h.outbound.unconfirmed}</dd>
        <dt className="text-muted-foreground">Art arda başarısız gönderim</dt><dd>{h.outbound.failureStreak}</dd>
        <dt className="text-muted-foreground">Son gönderim</dt><dd>{formatDateTime(h.outbound.lastSentAt)}</dd>
        <dt className="text-muted-foreground">Onay bekleyen / iletilemeyen / karantinada gelen</dt>
        <dd>{`${h.inbound.awaitingAck} / ${h.inbound.forwardFailed} / ${h.inbound.quarantined}`}</dd>
      </dl>
    </div>
  );
}
```

`v2/console/src/setup/MailboxesSection.tsx`:

```tsx
import { useState, type FormEvent } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { RPC, type MailboxView } from '@jeeta/contracts';
import { ApiError } from '../api/http-client';
import { Badge, Button, Callout, Card, CardContent, CardDescription, CardHeader, CardTitle, Field, Input, QueryStateBoundary } from '../components/ui';
import { formatDateTime } from '../core/format';
import type { LiveState } from '../stream/live-store';
import { invalidText } from './form-errors';
import { MailboxForm, NO_AUTH_RESULTS } from './MailboxForm';
import { MailboxHealthCard } from './MailboxHealthCard';
import { checkText } from './mail-text';
import type { SetupApi } from './SetupScreen';

type Message = { tone: 'success' | 'warning' | 'danger'; text: string };
const KEY = ['mail', 'mailboxes'] as const;
const failText = (e: unknown): string => (e instanceof ApiError ? e.message : 'Beklenmeyen bir hata oluştu.');

function BusinessMailbox({ api, m, disabled, probeOkAt, onChanged }: { api: SetupApi; m: MailboxView; disabled: boolean; probeOkAt: string | null; onChanged: () => void }) {
  const [busy, setBusy] = useState<'verify' | 'pause' | 'resume' | null>(null);
  const [message, setMessage] = useState<Message | null>(null);
  const [editing, setEditing] = useState(false);
  const act = async (kind: 'verify' | 'pause' | 'resume'): Promise<void> => {
    if (busy !== null) return;
    setBusy(kind);
    setMessage(null);
    try {
      if (kind === 'verify') {
        const r = await api.call('v2.mail.cmd.verify-mailbox', { mailboxId: m.id }, RPC['v2.mail.cmd.verify-mailbox'].response);
        setMessage({ tone: r.smtp.state === 'up' && r.imap.state === 'up' ? 'success' : 'warning',
          text: `Doğrulama: SMTP ${checkText(r.smtp)}, IMAP ${checkText(r.imap)}${r.cached ? ' (son bir dakikadaki sonuç)' : ''}.` });
      } else if (kind === 'pause') {
        await api.call('v2.mail.cmd.pause-mailbox', { mailboxId: m.id, note: null }, RPC['v2.mail.cmd.pause-mailbox'].response);
        setMessage({ tone: 'success', text: 'Posta kutusu duraklatıldı; gönderim yapılmaz.' });
      } else {
        await api.call('v2.mail.cmd.resume-mailbox', { mailboxId: m.id }, RPC['v2.mail.cmd.resume-mailbox'].response);
        setMessage({ tone: 'success', text: 'Posta kutusu yeniden etkin.' });
      }
      onChanged();
    } catch (e) {
      setMessage({ tone: 'danger', text: failText(e) });
    } finally {
      setBusy(null);
    }
  };
  return (
    <Card role="region" aria-label={`Posta kutusu ${m.address}`}>
      <CardHeader>
        <CardTitle>{m.address}</CardTitle>
        <CardDescription>{m.displayName}</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        {probeOkAt !== null
          ? <Badge tone="success">{`Kurulum tamam (ilk başarılı prob: ${formatDateTime(probeOkAt)})`}</Badge>
          : <Badge tone="warning">Kurulum tamamlanmadı: ilk başarılı prob bekleniyor</Badge>}
        <dl className="grid grid-cols-2 gap-x-4 gap-y-1 text-sm">
          <dt className="text-muted-foreground">Durum</dt>
          <dd>{m.paused === null ? 'etkin' : `duraklatıldı (${m.paused.reason === 'OPERATOR' ? 'operatör' : 'SMTP girişi reddedildi'}, ${formatDateTime(m.paused.at)})`}</dd>
          <dt className="text-muted-foreground">SMTP</dt><dd>{m.smtp === null ? '—' : `${m.smtp.host}:${m.smtp.port} (${m.smtp.secure ? 'doğrudan TLS' : 'STARTTLS'})`}</dd>
          <dt className="text-muted-foreground">IMAP</dt><dd>{m.imap === null ? '—' : `${m.imap.host}:${m.imap.port} (${m.imap.secure ? 'doğrudan TLS' : 'STARTTLS'})`}</dd>
          <dt className="text-muted-foreground">Doğrulandı</dt><dd>{formatDateTime(m.verifiedAt)}</dd>
          <dt className="text-muted-foreground">Prob adresi</dt><dd>{m.probeCounterpartAddress ?? 'tanımlanmadı'}</dd>
        </dl>
        {m.authResultsPresent !== true && (
          <Callout tone="warning">{m.authResultsPresent === false ? NO_AUTH_RESULTS : 'Sunucunun Authentication-Results damgalayıp damgalamadığı henüz bilinmiyor; bilinene kadar sahte gönderici koruması yok sayılır.'}</Callout>
        )}
        {message !== null && <Callout tone={message.tone}>{message.text}</Callout>}
        <div className="flex flex-wrap gap-2">
          <Button type="button" size="sm" variant="outline" disabled={disabled || busy !== null} loading={busy === 'verify'} onClick={() => void act('verify')}>Doğrula</Button>
          {m.paused === null
            ? <Button type="button" size="sm" variant="outline" disabled={disabled || busy !== null} loading={busy === 'pause'} onClick={() => void act('pause')}>Duraklat</Button>
            : <Button type="button" size="sm" variant="outline" disabled={disabled || busy !== null} loading={busy === 'resume'} onClick={() => void act('resume')}>Sürdür</Button>}
          <Button type="button" size="sm" variant="ghost" disabled={disabled} onClick={() => setEditing(!editing)}>{editing ? 'Düzenlemeyi kapat' : 'Düzenle'}</Button>
        </div>
        {editing && (
          <MailboxForm api={api} mode={{ kind: 'edit', mailbox: m }} disabled={disabled}
            onDone={(text) => { setEditing(false); setMessage({ tone: 'success', text }); onChanged(); }} />
        )}
        <MailboxHealthCard api={api} mailboxId={m.id} />
      </CardContent>
    </Card>
  );
}

function ProbeAddressForm({ api, businesses, disabled, onChanged }: { api: SetupApi; businesses: MailboxView[]; disabled: boolean; onChanged: () => void }) {
  const [address, setAddress] = useState('');
  const [displayName, setDisplayName] = useState('Prob');
  const [target, setTarget] = useState(businesses[0]?.id ?? '');
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<Message | null>(null);
  const submit = async (ev: FormEvent): Promise<void> => {
    ev.preventDefault();
    if (busy) return;
    const parsed = RPC['v2.mail.cmd.connect-mailbox'].request.safeParse({ role: 'PROBE', address: address.trim(), displayName: displayName.trim(), probesMailboxId: target });
    if (!parsed.success) { setMessage({ tone: 'danger', text: invalidText(parsed.error.issues, { address: 'Prob e-posta adresi', displayName: 'Görünen ad', probesMailboxId: 'İş posta kutusu' }) }); return; }
    setBusy(true);
    setMessage(null);
    try {
      await api.call('v2.mail.cmd.connect-mailbox', parsed.data, RPC['v2.mail.cmd.connect-mailbox'].response);
      setMessage({ tone: 'success', text: 'Prob adresi kaydedildi. Posta servisi bu kutuya bağlanmaz; prob kimlik bilgisini aşağıdaki "Prob posta kutusu" bölümüne girin.' });
      onChanged();
    } catch (e) {
      setMessage({ tone: 'danger', text: failText(e) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card role="region" aria-label="Prob adresi">
      <CardHeader>
        <CardTitle>Prob adresi</CardTitle>
        <CardDescription>Uçtan uca probun müşteri gibi yazacağı adres; iş posta kutusundan farklı bir sağlayıcıda olmalı.</CardDescription>
      </CardHeader>
      <CardContent>
        <form className="flex flex-col gap-3" onSubmit={(ev) => void submit(ev)}>
          {message !== null && <Callout tone={message.tone}>{message.text}</Callout>}
          <Field label="Prob e-posta adresi">{({ id }) => <Input id={id} value={address} autoComplete="off" onChange={(e) => setAddress(e.target.value)} />}</Field>
          <Field label="Görünen ad">{({ id }) => <Input id={id} value={displayName} onChange={(e) => setDisplayName(e.target.value)} />}</Field>
          <label className="flex flex-col gap-1 text-sm">
            İş posta kutusu
            <select value={target} disabled={disabled} onChange={(e) => setTarget(e.target.value)}>
              {businesses.map((b) => <option key={b.id} value={b.id}>{b.address}</option>)}
            </select>
          </label>
          <Button type="submit" disabled={disabled || busy || businesses.length === 0} loading={busy}>Prob adresini kaydet</Button>
        </form>
      </CardContent>
    </Card>
  );
}

/** Spec §7.8 Kurulum "Posta kutuları (iş / prob)". */
export function MailboxesSection({ api, disabled, live }: { api: SetupApi; disabled: boolean; live: LiveState }) {
  const queryClient = useQueryClient();
  const q = useQuery({ queryKey: KEY, queryFn: () => api.call('v2.mail.q.mailboxes', {}, RPC['v2.mail.q.mailboxes'].response) });
  const [connecting, setConnecting] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const refresh = (): void => void queryClient.invalidateQueries({ queryKey: KEY });
  const probeOkAt = live.health?.value.probes.find((p) => p.kind === 'EMAIL' && p.lastSuccessAt !== null)?.lastSuccessAt ?? null;
  const businesses = (q.data?.mailboxes ?? []).filter((m) => m.role === 'BUSINESS' && m.status === 'ACTIVE');
  const probes = (q.data?.mailboxes ?? []).filter((m) => m.role === 'PROBE' && m.status === 'ACTIVE');
  const addressOf = (id: string | null): string => businesses.find((b) => b.id === id)?.address ?? '—';
  return (
    <section className="flex flex-col gap-3">
      <h2 className="text-lg font-semibold">Posta kutuları</h2>
      <Callout tone="info">Bir posta kutusu aynı anda hem eski sisteme (v1) hem v2’ye bağlı olmamalıdır: iki sistem de aynı postaya yanıt verir.</Callout>
      <QueryStateBoundary isLoading={q.isPending} isError={q.isError} onRetry={() => void q.refetch()}
        errorMessage={q.error instanceof ApiError ? q.error.message : 'Posta kutuları okunamadı.'} retryLabel="Yeniden dene">
        <div className="flex flex-col gap-3">
          {businesses.map((m) => <BusinessMailbox key={m.id} api={api} m={m} disabled={disabled} probeOkAt={probeOkAt} onChanged={refresh} />)}
          {probes.length > 0 && (
            <ul className="text-sm" aria-label="Prob adresleri">
              {probes.map((p) => <li key={p.id}>{`${p.address} → ${addressOf(p.probesMailboxId)}`}</li>)}
            </ul>
          )}
          {message !== null && <Callout tone="success">{message}</Callout>}
          {connecting
            ? <MailboxForm api={api} mode={{ kind: 'connect' }} disabled={disabled} onDone={(text) => { setConnecting(false); setMessage(text); refresh(); }} />
            : <Button type="button" variant="outline" disabled={disabled} onClick={() => setConnecting(true)}>Posta kutusu bağla</Button>}
          {businesses.length > 0 && <ProbeAddressForm api={api} businesses={businesses} disabled={disabled} onChanged={refresh} />}
        </div>
      </QueryStateBoundary>
    </section>
  );
}
```

`v2/console/src/setup/ProbeMailboxSection.tsx`:

```tsx
import { useState, type FormEvent } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { RPC } from '@jeeta/contracts';
import { ApiError } from '../api/http-client';
import { Button, Callout, Card, CardContent, CardDescription, CardHeader, CardTitle, Field, Input } from '../components/ui';
import { formatDateTime } from '../core/format';
import { loginErrorText } from '../conversations/reason-text';
import { invalidText } from './form-errors';
import { ServerFields, emptyServer, serverLabels, serverOf, type ServerValues } from './ServerFields';
import type { SetupApi } from './SetupScreen';

const LABELS: Readonly<Record<string, string>> = { address: 'Prob posta adresi', ...serverLabels('smtp', 'SMTP'), ...serverLabels('imap', 'IMAP') };
type Message = { tone: 'success' | 'warning' | 'danger'; text: string };

/** Spec §7.6: the probe mailbox credential lives only in the monitor (set-probe-mailbox, step-up always). */
export function ProbeMailboxSection({ api, disabled }: { api: SetupApi; disabled: boolean }) {
  const queryClient = useQueryClient();
  const q = useQuery({ queryKey: ['monitor', 'alert-channels'], queryFn: () => api.call('v2.monitor.q.alert-channels', {}, RPC['v2.monitor.q.alert-channels'].response) });
  const [address, setAddress] = useState('');
  const [smtp, setSmtp] = useState<ServerValues>(emptyServer(465));
  const [imap, setImap] = useState<ServerValues>(emptyServer(993));
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<Message | null>(null);
  const view = q.data?.probeMailbox ?? null;

  const submit = async (ev: FormEvent): Promise<void> => {
    ev.preventDefault();
    if (busy) return;
    const user = address.trim();
    const parsed = RPC['v2.monitor.cmd.set-probe-mailbox'].request.safeParse({ address: user, smtp: serverOf(smtp, user), imap: serverOf(imap, user) });
    if (!parsed.success) { setMessage({ tone: 'danger', text: invalidText(parsed.error.issues, LABELS) }); return; }
    setBusy(true);
    setMessage(null);
    try {
      const r = await api.call('v2.monitor.cmd.set-probe-mailbox', parsed.data, RPC['v2.monitor.cmd.set-probe-mailbox'].response);
      setSmtp({ ...smtp, password: '' });
      setImap({ ...imap, password: '' });
      setMessage(r.verifiedAt !== null
        ? { tone: 'success', text: 'Prob posta kutusu kaydedildi ve doğrulandı.' }
        : { tone: 'warning', text: `Prob posta kutusu kaydedildi; giriş başarısız: ${loginErrorText(r.lastErrorCode ?? 'UNKNOWN')}` });
      void queryClient.invalidateQueries({ queryKey: ['monitor', 'alert-channels'] });
    } catch (e) {
      setMessage({ tone: 'danger', text: e instanceof ApiError ? e.message : 'Beklenmeyen bir hata oluştu.' });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card role="region" aria-label="Prob posta kutusu">
      <CardHeader>
        <CardTitle>Prob posta kutusu</CardTitle>
        <CardDescription>İş posta kutusundan farklı bir sağlayıcıda olmalı. Kimlik bilgisi yalnız monitörde, şifreli saklanır.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        {q.isError && <Callout tone="danger">Prob posta kutusunun durumu okunamadı.</Callout>}
        {view !== null && (
          <dl className="grid grid-cols-2 gap-x-4 gap-y-1 text-sm">
            <dt className="text-muted-foreground">Durum</dt><dd>{view.configured ? 'kuruldu' : 'kurulmadı'}</dd>
            <dt className="text-muted-foreground">Kayıtlı adres</dt><dd>{view.masked ?? '—'}</dd>
            <dt className="text-muted-foreground">Doğrulandı</dt><dd>{formatDateTime(view.verifiedAt)}</dd>
            {view.lastErrorCode !== null && (<><dt className="text-muted-foreground">Son hata</dt><dd data-code={view.lastErrorCode}>{loginErrorText(view.lastErrorCode)}</dd></>)}
            <dt className="text-muted-foreground">İşaret anahtarı</dt>
            <dd>{view.markerKeyDeliveredAt === null ? 'henüz posta servisine verilmedi' : `posta servisine verildi (${formatDateTime(view.markerKeyDeliveredAt)})`}</dd>
          </dl>
        )}
        {message !== null && <Callout tone={message.tone}>{message.text}</Callout>}
        <form className="flex flex-col gap-3" onSubmit={(ev) => void submit(ev)}>
          <Field label="Prob posta adresi">{({ id }) => <Input id={id} value={address} autoComplete="off" onChange={(e) => setAddress(e.target.value)} />}</Field>
          <ServerFields name="SMTP" values={smtp} onChange={setSmtp} disabled={disabled} />
          <ServerFields name="IMAP" values={imap} onChange={setImap} disabled={disabled} />
          <Button type="submit" disabled={disabled || busy} loading={busy}>Kaydet ve giriş yap</Button>
        </form>
      </CardContent>
    </Card>
  );
}
```

In `v2/console/src/setup/SetupScreen.tsx`:

1. Replace `import { Callout } from '../components/ui';` with
   ```tsx
   import { Callout } from '../components/ui';
   import { EMPTY_LIVE_STATE, type LiveState } from '../stream/live-store';
   import { MailboxesSection } from './MailboxesSection';
   import { ProbeMailboxSection } from './ProbeMailboxSection';
   ```
2. In `SetupScreenProps`, after `  readOnly: boolean;` add
   ```tsx
     /** The live state (the e-mail probe's last success marks the mailbox step "tamam", spec §7.8). */
     live?: LiveState;
   ```
3. Replace `export function SetupScreen({ api, readOnly, onSessionEnded, onTotpChanged }: SetupScreenProps) {` with `export function SetupScreen({ api, readOnly, live = EMPTY_LIVE_STATE, onSessionEnded, onTotpChanged }: SetupScreenProps) {`.
4. Replace `      <AlertChannelsSection api={api} disabled={readOnly} />` with
   ```tsx
         <MailboxesSection api={api} disabled={readOnly} live={live} />
         <ProbeMailboxSection api={api} disabled={readOnly} />
         <AlertChannelsSection api={api} disabled={readOnly} />
   ```

In `v2/console/src/shell/App.tsx`, replace `{route === 'setup' && <SetupScreen api={s.api} readOnly={readOnly} onSessionEnded={endSession} onTotpChanged={setNewBackupCodes} />}` with `{route === 'setup' && <SetupScreen api={s.api} readOnly={readOnly} live={live} onSessionEnded={endSession} onTotpChanged={setNewBackupCodes} />}`.

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/console typecheck && pnpm --filter @jeeta/console exec vitest run src/setup src/shell`
Expected: PASS — `MailboxForm.test.tsx` (5), `MailboxesSection.test.tsx` (4), `ProbeMailboxSection.test.tsx` (2), and plan 04's `SetupScreen.test.tsx`, `meta-risk-statement.test.ts`, `App.test.tsx`; the type-check exits 0.

- [ ] **Step 5: Commit**

```bash
git add console/src/setup console/src/shell/App.tsx
git commit -m "feat(v2-console): Kurulum mailboxes, probe address and probe mailbox with health and verification"
```

---

### Task 15: Kurulum — AI mode, account AI, notice texts, the AI profile and the knowledge documents

Spec §7.8 Kurulum ("AI profili ve bilgi belgeleri, AI bildirimi ve aydınlatma bağlantısı, AI kipi … AI'ı kapat / aç") and "Telefonun kendi başına davranması açılmadan önce onay istenir", §7.3 "AI kipi" (`disable-ai` at once; `enable-ai` with a step-up; `RESTORE_HOLD` turns are not re-opened), "AI bildirimi ve aydınlatma bağlantısı" (`set-notice-settings`), §7.4 (the model id comes from configuration; without a key every turn goes to a human), §7.1 (step-up for knowledge-document writes and for enabling AI); contracts §6.3(c) `q.settings`, `q.accounts`, `enable-ai`, `disable-ai`, `set-account-ai` (`confirm: true` for an observe-inbound account, `CONV_CONFIRMATION_REQUIRED`), `set-notice-settings` (`https` only; with E10's `kvkkTransferConfirmed`, plan 07) and spec §7.3 "KVKK kapısı" / §10.4 (b) (until the privacy link and the operator's dated KVKK declaration are recorded, the AI answers no customer turn: conversation stores it `AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}` for a human on the "insan bekliyor" list, probe conversations are exempt; the declaration is entered from Kurulum and audited; switching an account's AI on is not gated, so the account-AI toggle maps no KVKK code), §6.4(c) `q.profile`, `update-profile` (`agent` and `brand` patches), `q.knowledge`, `upsert-knowledge-doc` ("idempotencyKey = a UUIDv7 the console mints per form submission"), `delete-knowledge-doc` (archive), `AGENT_KNOWLEDGE_DOC_PROTECTED` (the probe's seeded document). The AI-mode card shows the reply of its own action until a newer `control` frame (the Task 11 rule); the knowledge form keeps its key across an unknown outcome and mints a new one after a definite answer (the Task 11 composer rule).

**Files:**
- Create: `v2/console/src/setup/AiSection.tsx`, `v2/console/src/setup/KnowledgeSection.tsx`
- Modify: `v2/console/src/setup/SetupScreen.tsx`, `v2/console/src/setup/SetupScreen.test.tsx`
- Test: `v2/console/src/setup/AiSection.test.tsx`, `v2/console/src/setup/KnowledgeSection.test.tsx`

**Interfaces:**
- Consumes: Task 9 — `fakeApi`, `apiError`, `type ReplyFn`, fixtures `accountView`, `profileReply`, `knowledgeDoc`, `ACCOUNT_ID`; Task 14 — `invalidText`; plan 04 — `SetupApi`, `ApiError`, `uuidv7`, `formatDateTime` (`core/format.ts`), `StatusPill`, kit `Badge`, `Button`, `Callout`, `Card`, `CardContent`, `CardDescription`, `CardHeader`, `CardTitle`, `Field`, `Input`, `Textarea`, `EMPTY_LIVE_STATE`, `type LiveState`, fixtures `settingsView`, `T0`, `OPERATOR_ID`; plan 07 — E10 (`ConvSetNoticeSettingsRequest.kvkkTransferConfirmed?: boolean` (a repeated `true` keeps the original date, `false` clears both fields), `SettingsView.kvkkTransferConfirmedAt: string | null` (ISO time), `SettingsView.kvkkTransferConfirmedBy: string | null` (the confirming operator's id)); `RPC`, `type AiMode`, `type ChannelAccountView`, `type SettingsView`, `type RpcResponse` from `@jeeta/contracts`.
- Produces: `<AiSection api disabled live />` (with the "KVKK beyanı" card), `KVKK_DUTIES`, `<KnowledgeSection api disabled />`.

- [ ] **Step 1: Write the failing tests**

`v2/console/src/setup/AiSection.test.tsx`:

```tsx
import { describe, expect, it } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { EMPTY_LIVE_STATE } from '../stream/live-store';
import { fakeApi, type ReplyFn } from '../test/fake-api';
import { ACCOUNT_ID, OPERATOR_ID, T0, accountView, profileReply, settingsView } from '../test/fixtures';
import { AiSection } from './AiSection';

const IG_ID = '01900000-0000-7000-8000-00000000a002';
const igAccount = accountView({
  id: IG_ID, kind: 'INSTAGRAM', transport: 'phone', address: { kind: 'IG_USERNAME', value: 'isletme_test' }, probeCounterpart: null, aiEnabled: false,
  capabilities: { inbound: 'observe', messageIds: 'synthetic', echoes: true, canInitiate: false, receipts: true, maxConcurrentSends: 1, maxTextLength: 1000, maxSettleMs: 420_000 },
});
const mount = (replies: Record<string, unknown>) => {
  const f = fakeApi({
    'v2.conversation.q.settings': settingsView(), 'v2.conversation.q.accounts': { accounts: [accountView({ aiEnabled: false }), igAccount] },
    'v2.agent.q.profile': profileReply(), ...replies,
  });
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}><AiSection api={f.api} disabled={false} live={EMPTY_LIVE_STATE} /></QueryClientProvider>);
  return f;
};

describe('AiSection (spec §7.8 Kurulum, §7.3 "AI kipi")', () => {
  it('turns the AI off at once, with an optional reason', async () => {
    const user = userEvent.setup();
    const f = mount({ 'v2.conversation.cmd.disable-ai': { aiMode: 'OFF', previous: 'ON', changed: true } });
    const card = await screen.findByRole('region', { name: 'AI kipi' });
    expect(await within(card).findByText('AI açık')).toHaveAttribute('data-tone', 'green');
    await user.click(within(card).getByRole('button', { name: 'AI’ı kapat' }));
    expect(await within(card).findByText('AI kapalı')).toHaveAttribute('data-tone', 'red');
    expect(f.of('v2.conversation.cmd.disable-ai').map((c) => c.input)).toEqual([{ reason: null }]);
  });

  it('turning it on asks first and says what is re-opened', async () => {
    const user = userEvent.setup();
    const f = mount({ 'v2.conversation.q.settings': settingsView({ aiMode: 'RESTORE_HOLD' }), 'v2.conversation.cmd.enable-ai': { aiMode: 'ON', previous: 'RESTORE_HOLD', changed: true } });
    const card = await screen.findByRole('region', { name: 'AI kipi' });
    expect(await within(card).findByText('Geri yüklemeden sonra AI açılmayı bekliyor')).toHaveAttribute('data-tone', 'yellow');
    await user.click(within(card).getByRole('button', { name: 'AI’ı aç' }));
    expect(within(card).getByText(/geri yükleme sırasında gelenler "insan bekliyor" listesinde kalır/)).toBeInTheDocument();
    expect(f.of('v2.conversation.cmd.enable-ai')).toHaveLength(0);
    await user.click(within(card).getByRole('button', { name: 'Evet, AI’ı aç' }));
    expect(await within(card).findByText('AI açık')).toBeInTheDocument();
    expect(f.of('v2.conversation.cmd.enable-ai').map((c) => c.input)).toEqual([{}]);
  });

  it('account AI: e-mail at once; a phone account only with its explicit confirmation', async () => {
    const user = userEvent.setup();
    const f = mount({ 'v2.conversation.cmd.set-account-ai': ((input: Record<string, unknown>) => (input['channelAccountId'] === ACCOUNT_ID ? accountView({ aiEnabled: true }) : { ...igAccount, aiEnabled: true })) as ReplyFn });
    const mail = await screen.findByRole('listitem', { name: 'Hesap business@example.com' });
    await user.click(within(mail).getByRole('button', { name: 'Bu hesapta AI’ı aç' }));
    expect(await within(mail).findByText('Bu hesapta AI açıldı.')).toBeInTheDocument();
    const ig = screen.getByRole('listitem', { name: 'Hesap isletme_test' });
    await user.click(within(ig).getByRole('button', { name: 'Bu hesapta AI’ı aç' }));
    expect(await within(ig).findByText('Telefon kanalında AI’ı açmadan önce onay kutusunu işaretleyin.')).toBeInTheDocument();
    await user.click(within(ig).getByLabelText('Telefon kanalında AI’ın müşterilere kendi başına yazmasını onaylıyorum.'));
    await user.click(within(ig).getByRole('button', { name: 'Bu hesapta AI’ı aç' }));
    await waitFor(() => expect(f.of('v2.conversation.cmd.set-account-ai')).toHaveLength(2));
    expect(f.of('v2.conversation.cmd.set-account-ai').map((c) => c.input)).toEqual([
      { channelAccountId: ACCOUNT_ID, enabled: true, confirm: false },
      { channelAccountId: IG_ID, enabled: true, confirm: true },
    ]);
  });

  it('notice texts: only an https privacy link is accepted; an empty one is sent as null', async () => {
    const user = userEvent.setup();
    const f = mount({ 'v2.conversation.cmd.set-notice-settings': settingsView({ privacyNoticeUrl: 'https://example.com/aydinlatma' }) });
    const card = await screen.findByRole('region', { name: 'AI bildirimi ve aydınlatma bağlantısı' });
    await user.type(within(card).getByLabelText('Aydınlatma metni bağlantısı'), 'http://example.com/aydinlatma');
    await user.click(within(card).getByRole('button', { name: 'Metinleri kaydet' }));
    expect(await within(card).findByText('Girilen bilgiler geçerli değil: Aydınlatma metni bağlantısı.')).toBeInTheDocument();
    await user.clear(within(card).getByLabelText('Aydınlatma metni bağlantısı'));
    await user.type(within(card).getByLabelText('Aydınlatma metni bağlantısı'), 'https://example.com/aydinlatma');
    await user.click(within(card).getByRole('button', { name: 'Metinleri kaydet' }));
    expect(await within(card).findByText('Bildirim metinleri kaydedildi.')).toBeInTheDocument();
    expect(f.of('v2.conversation.cmd.set-notice-settings').map((c) => c.input)).toEqual([
      { aiNoticeText: 'Bu yanıtı bir yapay zekâ asistanı yazdı.', privacyNoticeUrl: 'https://example.com/aydinlatma' },
    ]);
  });

  it('KVKK declaration (spec §7.3 "KVKK kapısı"): needs the box, is sent with the saved notice texts and shows who and when', async () => {
    const user = userEvent.setup();
    const url = 'https://example.com/aydinlatma';
    const f = mount({
      'v2.conversation.q.settings': settingsView({ privacyNoticeUrl: url }),
      'v2.conversation.cmd.set-notice-settings': ((input: Record<string, unknown>) => (input['kvkkTransferConfirmed'] === true
        ? settingsView({ privacyNoticeUrl: url, kvkkTransferConfirmedAt: T0, kvkkTransferConfirmedBy: OPERATOR_ID })
        : settingsView({ privacyNoticeUrl: url, kvkkTransferConfirmedAt: null, kvkkTransferConfirmedBy: null }))) as ReplyFn,
    });
    const card = await screen.findByRole('region', { name: 'KVKK beyanı' });
    expect(within(card).getByText('Beyan girilmedi: müşteri mesajları insana kalır')).toHaveAttribute('data-tone', 'red');
    expect(within(card).getAllByRole('listitem')).toHaveLength(3);
    await user.click(within(card).getByRole('button', { name: 'Beyanı kaydet' }));
    expect(await within(card).findByText('Beyan için onay kutusunu işaretleyin.')).toBeInTheDocument();
    expect(f.of('v2.conversation.cmd.set-notice-settings')).toHaveLength(0);
    await user.click(within(card).getByLabelText('Yukarıdaki üç işin tamamlandığını beyan ederim.'));
    await user.click(within(card).getByRole('button', { name: 'Beyanı kaydet' }));
    expect(await within(card).findByText('KVKK beyanı kaydedildi.')).toBeInTheDocument();
    expect(within(card).getByText('Beyan girildi')).toHaveAttribute('data-tone', 'green');
    expect(within(card).getByText(`Beyanı giren: operatör ${OPERATOR_ID} · 02.10.2026 15:00`)).toBeInTheDocument();
    // Withdrawing sends false, which clears who and when (E10).
    await user.click(within(card).getByRole('button', { name: 'Beyanı geri al' }));
    expect(await within(card).findByText('KVKK beyanı geri alındı; müşteri mesajları yeniden insana kalır.')).toBeInTheDocument();
    expect(within(card).getByText('Beyan girilmedi: müşteri mesajları insana kalır')).toHaveAttribute('data-tone', 'red');
    expect(within(card).queryByText(/^Beyanı giren:/)).toBeNull();
    expect(f.of('v2.conversation.cmd.set-notice-settings').map((c) => c.input)).toEqual([
      { aiNoticeText: 'Bu yanıtı bir yapay zekâ asistanı yazdı.', privacyNoticeUrl: url, kvkkTransferConfirmed: true },
      { aiNoticeText: 'Bu yanıtı bir yapay zekâ asistanı yazdı.', privacyNoticeUrl: url, kvkkTransferConfirmed: false },
    ]);
  });

  it('KVKK: without a saved privacy link nothing is sent; the card says customer mail waits for a human, and account AI is not gated', async () => {
    const user = userEvent.setup();
    const f = mount({ 'v2.conversation.cmd.set-account-ai': accountView({ aiEnabled: true }) });
    const card = await screen.findByRole('region', { name: 'KVKK beyanı' });
    expect(within(card).getByText(/müşteriden gelen mesajları AI yanıtlamaz; "İnsan bekliyor" listesine düşerler/)).toBeInTheDocument();
    await user.click(within(card).getByLabelText('Yukarıdaki üç işin tamamlandığını beyan ederim.'));
    await user.click(within(card).getByRole('button', { name: 'Beyanı kaydet' }));
    expect(await within(card).findByText('Önce aydınlatma metni bağlantısını kaydedin.')).toBeInTheDocument();
    expect(f.of('v2.conversation.cmd.set-notice-settings')).toHaveLength(0);
    // Spec §7.3 "KVKK kapısı": the gate holds customer turns, not the switch — the account's AI goes on without the declaration.
    const mail = await screen.findByRole('listitem', { name: 'Hesap business@example.com' });
    await user.click(within(mail).getByRole('button', { name: 'Bu hesapta AI’ı aç' }));
    expect(await within(mail).findByText('Bu hesapta AI açıldı.')).toBeInTheDocument();
    expect(within(mail).getByText('AI açık')).toBeInTheDocument();
    expect(f.of('v2.conversation.cmd.set-account-ai').map((c) => c.input)).toEqual([{ channelAccountId: ACCOUNT_ID, enabled: true, confirm: false }]);
  });

  it('the profile: says when no model key is set and saves the default profile', async () => {
    const user = userEvent.setup();
    const f = mount({ 'v2.agent.q.profile': profileReply({ llmConfigured: false }), 'v2.agent.cmd.update-profile': profileReply() });
    const card = await screen.findByRole('region', { name: 'AI profili' });
    expect(within(card).getByText('Model anahtarı tanımlı değil: AI yanıt üretemez, her mesaj insana kalır.')).toBeInTheDocument();
    await user.clear(within(card).getByLabelText('Kişilik'));
    await user.type(within(card).getByLabelText('Kişilik'), 'Kısa ve kibar yanıt ver.');
    await user.click(within(card).getByRole('button', { name: 'Profili kaydet' }));
    expect(await within(card).findByText('AI profili kaydedildi.')).toBeInTheDocument();
    expect(f.of('v2.agent.cmd.update-profile').map((c) => c.input)).toEqual([{
      profileId: '01900000-0000-7000-8000-00000000f101',
      agent: { name: 'Varsayılan', status: 'ACTIVE', persona: 'Kısa ve kibar yanıt ver.', tone: 'sıcak', goals: null, guardrails: null, language: 'tr', handoffKeywords: ['şikayet'] },
      brand: null,
    }]);
  });
});
```

`v2/console/src/setup/KnowledgeSection.test.tsx`:

```tsx
import { describe, expect, it } from 'vitest';
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { apiError, fakeApi, type ReplyFn } from '../test/fake-api';
import { knowledgeDoc } from '../test/fixtures';
import { KnowledgeSection } from './KnowledgeSection';

const PROBE_DOC = knowledgeDoc({ id: '01900000-0000-7000-8000-0000000000a1', title: 'Jeeta prob belgesi', source: 'PROBE_SEED', protected: true });
const mount = (replies: Record<string, unknown>) => {
  const f = fakeApi({ 'v2.agent.q.knowledge': { docs: [knowledgeDoc(), PROBE_DOC] }, ...replies });
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}><KnowledgeSection api={f.api} disabled={false} /></QueryClientProvider>);
  return f;
};

describe('KnowledgeSection (spec §7.8 "bilgi belgeleri"; contracts §6.4(c))', () => {
  it('lists the documents as text; the probe document cannot be edited or archived', async () => {
    mount({});
    const probe = await screen.findByRole('region', { name: 'Belge Jeeta prob belgesi' });
    expect(within(probe).getByText('Prob belgesi — değiştirilemez')).toBeInTheDocument();
    expect(within(probe).queryByRole('button')).toBeNull();
    const manual = screen.getByRole('region', { name: 'Belge Fiyat listesi' });
    expect(within(manual).getByText('Temel paket aylık 100 TL.')).toBeInTheDocument();
    expect(within(manual).getByRole('button', { name: 'Düzenle' })).toBeEnabled();
  });

  it('a new document keeps its key across an unknown outcome, then the form clears', async () => {
    const user = userEvent.setup();
    const outcomes: Array<() => unknown> = [
      () => apiError('COMMON_TIMEOUT', 504),
      () => ({ doc: knowledgeDoc({ id: '01900000-0000-7000-8000-00000000f209', title: 'Kargo süresi', content: 'Kargo 2 iş günüdür.' }), created: true }),
    ];
    const f = mount({ 'v2.agent.cmd.upsert-knowledge-doc': (() => outcomes.shift()?.()) as ReplyFn });
    const form = await screen.findByRole('region', { name: 'Belge ekle' });
    await user.type(within(form).getByLabelText('Başlık'), 'Kargo süresi');
    await user.type(within(form).getByLabelText('İçerik'), 'Kargo 2 iş günüdür.');
    await user.click(within(form).getByRole('button', { name: 'Belgeyi kaydet' }));
    expect(await within(form).findByText('İşlemin sonucu bilinmiyor; aynı işlemi yeniden deneyebilirsiniz, iki kez yapılmaz.')).toBeInTheDocument();
    await user.click(within(form).getByRole('button', { name: 'Belgeyi kaydet' }));
    expect(await within(form).findByText('Belge eklendi.')).toBeInTheDocument();
    expect(within(form).getByLabelText('Başlık')).toHaveValue('');
    const calls = f.of('v2.agent.cmd.upsert-knowledge-doc');
    expect(calls.map((c) => c.input)).toEqual([
      { docId: null, title: 'Kargo süresi', content: 'Kargo 2 iş günüdür.', language: 'tr', status: 'ACTIVE' },
      { docId: null, title: 'Kargo süresi', content: 'Kargo 2 iş günüdür.', language: 'tr', status: 'ACTIVE' },
    ]);
    expect(calls[1]?.key).toBe(calls[0]?.key);
  });

  it('editing sends the document id; archiving needs a second click', async () => {
    const user = userEvent.setup();
    const doc = knowledgeDoc();
    const f = mount({
      'v2.agent.cmd.upsert-knowledge-doc': { doc: { ...doc, content: 'Temel paket aylık 120 TL.' }, created: false },
      'v2.agent.cmd.delete-knowledge-doc': { deleted: true },
    });
    const manual = await screen.findByRole('region', { name: 'Belge Fiyat listesi' });
    await user.click(within(manual).getByRole('button', { name: 'Düzenle' }));
    const form = screen.getByRole('region', { name: 'Belgeyi düzenle' });
    await user.clear(within(form).getByLabelText('İçerik'));
    await user.type(within(form).getByLabelText('İçerik'), 'Temel paket aylık 120 TL.');
    await user.click(within(form).getByRole('button', { name: 'Belgeyi kaydet' }));
    expect(await screen.findByText('Belge güncellendi.')).toBeInTheDocument();
    await user.click(within(manual).getByRole('button', { name: 'Arşivle' }));
    expect(f.of('v2.agent.cmd.delete-knowledge-doc')).toHaveLength(0);
    await user.click(within(manual).getByRole('button', { name: 'Evet, arşivle' }));
    expect(await screen.findByText('Belge arşivlendi; AI artık kullanmaz.')).toBeInTheDocument();
    expect(f.of('v2.agent.cmd.upsert-knowledge-doc')[0]?.input).toMatchObject({ docId: doc.id, title: 'Fiyat listesi', content: 'Temel paket aylık 120 TL.' });
    expect(f.of('v2.agent.cmd.delete-knowledge-doc').map((c) => c.input)).toEqual([{ docId: doc.id }]);
  });
});
```

In `v2/console/src/setup/SetupScreen.test.tsx` (plan 04), replace

```tsx
import { T0, alertChannelsReply, meReply } from '../test/fixtures';
```

with

```tsx
import { T0, alertChannelsReply, meReply, profileReply, settingsView } from '../test/fixtures';
```

and replace the `base` line written in Task 14,

```tsx
const base = { 'v2.monitor.q.alert-channels': alertChannelsReply(), 'v2.auth.q.me': meReply(), 'v2.mail.q.mailboxes': { mailboxes: [] } };
```

with

```tsx
const base = {
  'v2.monitor.q.alert-channels': alertChannelsReply(), 'v2.auth.q.me': meReply(), 'v2.mail.q.mailboxes': { mailboxes: [] },
  'v2.conversation.q.settings': settingsView(), 'v2.conversation.q.accounts': { accounts: [] }, 'v2.agent.q.profile': profileReply(),
  'v2.agent.q.knowledge': { docs: [] },
};
```

- [ ] **Step 2: Run them and see them fail**

Run: `pnpm --filter @jeeta/console exec vitest run src/setup/AiSection.test.tsx src/setup/KnowledgeSection.test.tsx`
Expected: FAIL — `Failed to resolve import "./AiSection"` and `"./KnowledgeSection"`.

- [ ] **Step 3: Implement**

`v2/console/src/setup/AiSection.tsx`:

```tsx
import { useState, type FormEvent } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { RPC, type AiMode, type ChannelAccountView, type RpcResponse, type SettingsView } from '@jeeta/contracts';
import { ApiError } from '../api/http-client';
import { StatusPill } from '../components/StatusPill';
import { Button, Callout, Card, CardContent, CardDescription, CardHeader, CardTitle, Field, Input, Textarea } from '../components/ui';
import { formatDateTime } from '../core/format';
import type { LiveState } from '../stream/live-store';
import { invalidText } from './form-errors';
import type { SetupApi } from './SetupScreen';

type Message = { tone: 'success' | 'warning' | 'danger'; text: string };
type ProfileReply = RpcResponse<'v2.agent.q.profile'>;
const failText = (e: unknown): string => (e instanceof ApiError ? e.message : 'Beklenmeyen bir hata oluştu.');
const MODE_LABEL: Readonly<Record<AiMode, string>> = { ON: 'AI açık', OFF: 'AI kapalı', RESTORE_HOLD: 'Geri yüklemeden sonra AI açılmayı bekliyor' };
const MODE_TONE: Readonly<Record<AiMode, 'green' | 'red' | 'yellow'>> = { ON: 'green', OFF: 'red', RESTORE_HOLD: 'yellow' };
const KIND_LABEL = { EMAIL: 'E-posta', WHATSAPP: 'WhatsApp', INSTAGRAM: 'Instagram' } as const;
const blankToNull = (s: string): string | null => (s.trim() === '' ? null : s.trim());

function AiModeCard({ api, settings, live, disabled }: { api: SetupApi; settings: SettingsView | undefined; live: LiveState; disabled: boolean }) {
  const [local, setLocal] = useState<{ mode: AiMode; liveAtWhenSet: string | null } | null>(null);
  const [reason, setReason] = useState('');
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<Message | null>(null);
  const liveAt = live.control?.at ?? null;
  const mode: AiMode | null = local !== null && local.liveAtWhenSet === liveAt ? local.mode : (live.control?.value.aiMode ?? settings?.aiMode ?? null);
  const run = async (enable: boolean): Promise<void> => {
    if (busy) return;
    setBusy(true);
    setMessage(null);
    try {
      const r = enable
        ? await api.call('v2.conversation.cmd.enable-ai', {}, RPC['v2.conversation.cmd.enable-ai'].response)
        : await api.call('v2.conversation.cmd.disable-ai', { reason: blankToNull(reason) }, RPC['v2.conversation.cmd.disable-ai'].response);
      setLocal({ mode: r.aiMode, liveAtWhenSet: liveAt });
      setAsking(false);
      setReason('');
      setMessage({ tone: 'success', text: enable
        ? 'AI açıldı. Yeterince genç ve en yeni yanıtsız mesajlar AI’a yeniden verildi.'
        : 'AI kapatıldı; bekleyen AI yanıtları gönderilmeyecek. Operatör yanıtları etkilenmez.' });
    } catch (e) {
      setMessage({ tone: 'danger', text: failText(e) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card role="region" aria-label="AI kipi">
      <CardHeader>
        <CardTitle>AI kipi</CardTitle>
        <CardDescription>AI kapalıyken gelen mesajlar saklanır, AI yanıt yazmaz. Operatör yanıtları kipten etkilenmez.</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        {mode === null ? <StatusPill tone="grey" label="AI kipi bilinmiyor" /> : <StatusPill tone={MODE_TONE[mode]} label={MODE_LABEL[mode]} />}
        {message !== null && <Callout tone={message.tone}>{message.text}</Callout>}
        {mode === 'ON' && (
          <div className="flex flex-wrap items-end gap-2">
            <Field label="Kapatma nedeni (isteğe bağlı)">{({ id }) => <Input id={id} value={reason} maxLength={200} onChange={(e) => setReason(e.target.value)} />}</Field>
            <Button type="button" variant="destructive" disabled={disabled || busy} loading={busy} onClick={() => void run(false)}>AI’ı kapat</Button>
          </div>
        )}
        {mode !== null && mode !== 'ON' && !asking && (
          <Button type="button" disabled={disabled || busy} onClick={() => setAsking(true)}>AI’ı aç</Button>
        )}
        {asking && (
          <div className="flex flex-col gap-2">
            <Callout tone="warning">
              AI açılınca her konuşmanın en yeni ve yeterince genç yanıtsız mesajı AI’a yeniden verilir; daha eskileri ve geri yükleme sırasında gelenler "insan bekliyor" listesinde kalır. Doğrulama kodu istenir.
            </Callout>
            <div className="flex gap-2">
              <Button type="button" disabled={disabled || busy} loading={busy} onClick={() => void run(true)}>Evet, AI’ı aç</Button>
              <Button type="button" variant="outline" onClick={() => setAsking(false)}>Vazgeç</Button>
            </div>
          </div>
        )}
      </CardContent>
    </Card>
  );
}

function AccountRow({ api, account, disabled }: { api: SetupApi; account: ChannelAccountView; disabled: boolean }) {
  const observe = account.capabilities.inbound === 'observe';
  const [enabled, setEnabled] = useState(account.aiEnabled);
  const [confirmed, setConfirmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<Message | null>(null);
  const toggle = async (): Promise<void> => {
    if (busy) return;
    const next = !enabled;
    if (next && observe && !confirmed) {
      setMessage({ tone: 'warning', text: 'Telefon kanalında AI’ı açmadan önce onay kutusunu işaretleyin.' });
      return;
    }
    setBusy(true);
    setMessage(null);
    try {
      const r = await api.call('v2.conversation.cmd.set-account-ai', { channelAccountId: account.id, enabled: next, confirm: next && observe }, RPC['v2.conversation.cmd.set-account-ai'].response);
      setEnabled(r.aiEnabled);
      setMessage({ tone: 'success', text: r.aiEnabled ? 'Bu hesapta AI açıldı.' : 'Bu hesapta AI kapatıldı; bekleyen AI yanıtları gönderilmeyecek.' });
    } catch (e) {
      setMessage({ tone: 'danger', text: failText(e) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <li aria-label={`Hesap ${account.address.value}`} className="flex flex-col gap-2 rounded-lg border border-border p-3">
      <div className="flex flex-wrap items-center gap-2 text-sm">
        <span className="font-medium">{`${KIND_LABEL[account.kind]} · ${account.address.value}`}</span>
        <StatusPill tone={enabled ? 'green' : 'grey'} label={enabled ? 'AI açık' : 'AI kapalı'} />
      </div>
      {observe && !enabled && (
        <label className="flex items-center gap-2 text-sm">
          <input type="checkbox" checked={confirmed} onChange={(e) => setConfirmed(e.target.checked)} />
          Telefon kanalında AI’ın müşterilere kendi başına yazmasını onaylıyorum.
        </label>
      )}
      {message !== null && <Callout tone={message.tone}>{message.text}</Callout>}
      <Button type="button" size="sm" variant={enabled ? 'outline' : 'primary'} disabled={disabled || busy} loading={busy} onClick={() => void toggle()}>
        {enabled ? 'Bu hesapta AI’ı kapat' : 'Bu hesapta AI’ı aç'}
      </Button>
    </li>
  );
}

function NoticeCard({ api, settings, disabled, onSaved }: { api: SetupApi; settings: SettingsView; disabled: boolean; onSaved: () => void }) {
  const [text, setText] = useState(settings.aiNoticeText);
  const [url, setUrl] = useState(settings.privacyNoticeUrl ?? '');
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<Message | null>(null);
  const submit = async (ev: FormEvent): Promise<void> => {
    ev.preventDefault();
    if (busy) return;
    const parsed = RPC['v2.conversation.cmd.set-notice-settings'].request.safeParse({ aiNoticeText: text, privacyNoticeUrl: blankToNull(url) });
    if (!parsed.success) {
      setMessage({ tone: 'danger', text: invalidText(parsed.error.issues, { aiNoticeText: 'AI bildirimi', privacyNoticeUrl: 'Aydınlatma metni bağlantısı' }) });
      return;
    }
    setBusy(true);
    setMessage(null);
    try {
      await api.call('v2.conversation.cmd.set-notice-settings', parsed.data, RPC['v2.conversation.cmd.set-notice-settings'].response);
      setMessage({ tone: 'success', text: 'Bildirim metinleri kaydedildi.' });
      onSaved();
    } catch (e) {
      setMessage({ tone: 'danger', text: failText(e) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card role="region" aria-label="AI bildirimi ve aydınlatma bağlantısı">
      <CardHeader>
        <CardTitle>AI bildirimi ve aydınlatma bağlantısı</CardTitle>
        <CardDescription>Konuşmanın ilk AI yanıtına, 24 saatlik sessizlikten sonraki ilk yanıta ve insandan AI’a dönüşteki ilk yanıta eklenir; ilk yanıt operatördense yalnız bağlantı eklenir.</CardDescription>
      </CardHeader>
      <CardContent>
        <form className="flex flex-col gap-3" onSubmit={(ev) => void submit(ev)}>
          {message !== null && <Callout tone={message.tone}>{message.text}</Callout>}
          <Field label="AI bildirimi">{({ id }) => <Textarea id={id} value={text} maxLength={300} onChange={(e) => setText(e.target.value)} />}</Field>
          <Field label="Aydınlatma metni bağlantısı">{({ id }) => <Input id={id} value={url} placeholder="https://" onChange={(e) => setUrl(e.target.value)} />}</Field>
          <Button type="submit" disabled={disabled || busy} loading={busy}>Metinleri kaydet</Button>
        </form>
      </CardContent>
    </Card>
  );
}

/** Spec §10.4 (b), §15.3: what the operator declares done before the first real customer message (e-mail included). */
export const KVKK_DUTIES = [
  'Dil modeli sağlayıcısıyla Kurul’un standart sözleşmesi imzalandı.',
  'Sözleşme, imzadan sonra 5 iş günü içinde Kurul’a bildirildi.',
  'Aydınlatma metni yayınlandı ve bağlantısı yukarıda kayıtlı: konuşma içeriğinin yurt dışındaki bir dil modeli sağlayıcısına gönderildiğini ve yedeklerin en çok 12 ay saklandığını söylüyor.',
] as const;
/** E10: kvkkTransferConfirmedBy is the confirming operator's id (only an operator records the declaration). */
const confirmedByText = (by: SettingsView['kvkkTransferConfirmedBy']): string => (by === null ? 'bilinmiyor' : `operatör ${by}`);

/** Spec §7.3 "KVKK kapısı": the operator's dated declaration, sent through set-notice-settings (E10) and audited by
 *  conversation. Until it and the privacy link are recorded, conversation holds every customer turn for a human
 *  (AUTOMATION_SUPPRESSED{KVKK_NOT_CONFIRMED}, the "insan bekliyor" list) and the AI answers none; probe conversations
 *  are exempt, and switching an account's AI on is not gated. A repeated declaration keeps its first date; withdrawing
 *  (false) clears who and when. The declaration re-sends the stored notice texts, never the unsaved ones of the card above. */
function KvkkCard({ api, settings, disabled }: { api: SetupApi; settings: SettingsView; disabled: boolean }) {
  const [current, setCurrent] = useState<SettingsView>(settings);
  const [checked, setChecked] = useState(false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<Message | null>(null);
  const confirmed = current.kvkkTransferConfirmedAt !== null;
  const save = async (confirm: boolean): Promise<void> => {
    if (busy) return;
    if (confirm && current.privacyNoticeUrl === null) { setMessage({ tone: 'warning', text: 'Önce aydınlatma metni bağlantısını kaydedin.' }); return; }
    if (confirm && !checked) { setMessage({ tone: 'warning', text: 'Beyan için onay kutusunu işaretleyin.' }); return; }
    setBusy(true);
    setMessage(null);
    try {
      const r = await api.call('v2.conversation.cmd.set-notice-settings',
        { aiNoticeText: current.aiNoticeText, privacyNoticeUrl: current.privacyNoticeUrl, kvkkTransferConfirmed: confirm },
        RPC['v2.conversation.cmd.set-notice-settings'].response);
      setCurrent(r);
      setChecked(false);
      setMessage({ tone: 'success', text: confirm ? 'KVKK beyanı kaydedildi.' : 'KVKK beyanı geri alındı; müşteri mesajları yeniden insana kalır.' });
    } catch (e) {
      setMessage({ tone: 'danger', text: failText(e) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card role="region" aria-label="KVKK beyanı">
      <CardHeader>
        <CardTitle>KVKK beyanı</CardTitle>
        <CardDescription>Aydınlatma metni bağlantısı kayıtlı ve bu beyan girilmiş olmadan müşteriden gelen mesajları AI yanıtlamaz; "İnsan bekliyor" listesine düşerler ve bir insan yanıtlar. Hesaplarda AI bu beyanı beklemeden açılabilir; prob konuşmaları beklemez (yalnız sentetik trafik).</CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        {confirmed
          ? <StatusPill tone="green" label="Beyan girildi" />
          : <StatusPill tone="red" label="Beyan girilmedi: müşteri mesajları insana kalır" />}
        {confirmed && <p className="text-sm">{`Beyanı giren: ${confirmedByText(current.kvkkTransferConfirmedBy)} · ${formatDateTime(current.kvkkTransferConfirmedAt)}`}</p>}
        <ul className="list-disc pl-5 text-sm">
          {KVKK_DUTIES.map((d) => <li key={d}>{d}</li>)}
        </ul>
        {message !== null && <Callout tone={message.tone}>{message.text}</Callout>}
        {!confirmed && (
          <label className="flex items-center gap-2 text-sm">
            <input type="checkbox" checked={checked} disabled={disabled} onChange={(e) => setChecked(e.target.checked)} />
            Yukarıdaki üç işin tamamlandığını beyan ederim.
          </label>
        )}
        {confirmed
          ? <Button type="button" variant="outline" disabled={disabled || busy} loading={busy} onClick={() => void save(false)}>Beyanı geri al</Button>
          : <Button type="button" disabled={disabled || busy} loading={busy} onClick={() => void save(true)}>Beyanı kaydet</Button>}
      </CardContent>
    </Card>
  );
}

function ProfileCard({ api, reply, disabled }: { api: SetupApi; reply: ProfileReply; disabled: boolean }) {
  const p = reply.profiles.find((x) => x.channelAccountId === null) ?? reply.profiles[0] ?? null;
  const [name, setName] = useState(p?.name ?? '');
  const [status, setStatus] = useState<'ACTIVE' | 'PAUSED'>(p?.status ?? 'ACTIVE');
  const [persona, setPersona] = useState(p?.persona ?? '');
  const [tone, setTone] = useState(p?.tone ?? '');
  const [goals, setGoals] = useState(p?.goals ?? '');
  const [guardrails, setGuardrails] = useState(p?.guardrails ?? '');
  const [language, setLanguage] = useState<'tr' | 'en'>(p?.language ?? 'tr');
  const [keywords, setKeywords] = useState((p?.handoffKeywords ?? []).join(', '));
  const [brandName, setBrandName] = useState(reply.brand?.brandName ?? '');
  const [brandDescription, setBrandDescription] = useState(reply.brand?.description ?? '');
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<Message | null>(null);
  if (p === null) {
    return <Card role="region" aria-label="AI profili"><CardContent className="p-4"><Callout tone="warning">AI profili yok; AI yanıt vermez.</Callout></CardContent></Card>;
  }
  const submit = async (ev: FormEvent): Promise<void> => {
    ev.preventDefault();
    if (busy) return;
    const parsed = RPC['v2.agent.cmd.update-profile'].request.safeParse({
      profileId: p.id,
      agent: {
        name: name.trim(), status, persona: persona.trim(), tone: blankToNull(tone), goals: blankToNull(goals), guardrails: blankToNull(guardrails), language,
        handoffKeywords: keywords.split(',').map((k) => k.trim()).filter((k) => k !== ''),
      },
      brand: brandName.trim() === '' ? null : { brandName: brandName.trim(), description: blankToNull(brandDescription), status: 'ACTIVE' },
    });
    if (!parsed.success) {
      setMessage({ tone: 'danger', text: invalidText(parsed.error.issues, {
        'agent.name': 'Ad', 'agent.persona': 'Kişilik', 'agent.tone': 'Üslup', 'agent.goals': 'Hedefler', 'agent.guardrails': 'Sınırlar',
        'agent.handoffKeywords': 'Devir sözcükleri', 'brand.brandName': 'Marka adı', 'brand.description': 'Marka açıklaması',
      }) });
      return;
    }
    setBusy(true);
    setMessage(null);
    try {
      await api.call('v2.agent.cmd.update-profile', parsed.data, RPC['v2.agent.cmd.update-profile'].response);
      setMessage({ tone: 'success', text: 'AI profili kaydedildi.' });
    } catch (e) {
      setMessage({ tone: 'danger', text: failText(e) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card role="region" aria-label="AI profili">
      <CardHeader>
        <CardTitle>AI profili</CardTitle>
        <CardDescription>{`Model: ${reply.model}. AI yanıtı sorulan konuda kalır, tanıtım eklemez; bilmediğini uydurmaz, insana devreder.`}</CardDescription>
      </CardHeader>
      <CardContent>
        <form className="flex flex-col gap-3" onSubmit={(ev) => void submit(ev)}>
          {!reply.llmConfigured && <Callout tone="danger">Model anahtarı tanımlı değil: AI yanıt üretemez, her mesaj insana kalır.</Callout>}
          {message !== null && <Callout tone={message.tone}>{message.text}</Callout>}
          <Field label="Ad">{({ id }) => <Input id={id} value={name} onChange={(e) => setName(e.target.value)} />}</Field>
          <label className="flex flex-col gap-1 text-sm">
            Durum
            <select value={status} onChange={(e) => setStatus(e.target.value as 'ACTIVE' | 'PAUSED')}>
              <option value="ACTIVE">etkin</option>
              <option value="PAUSED">duraklatıldı (AI yanıt vermez)</option>
            </select>
          </label>
          <Field label="Kişilik">{({ id }) => <Textarea id={id} value={persona} onChange={(e) => setPersona(e.target.value)} />}</Field>
          <Field label="Üslup">{({ id }) => <Input id={id} value={tone} onChange={(e) => setTone(e.target.value)} />}</Field>
          <Field label="Hedefler">{({ id }) => <Textarea id={id} value={goals} onChange={(e) => setGoals(e.target.value)} />}</Field>
          <Field label="Sınırlar">{({ id }) => <Textarea id={id} value={guardrails} onChange={(e) => setGuardrails(e.target.value)} />}</Field>
          <label className="flex flex-col gap-1 text-sm">
            Dil
            <select value={language} onChange={(e) => setLanguage(e.target.value as 'tr' | 'en')}>
              <option value="tr">Türkçe</option>
              <option value="en">İngilizce</option>
            </select>
          </label>
          <Field label="Devir sözcükleri" hint="Virgülle ayırın; mesajda geçerse konuşma insana devredilir.">
            {({ id, describedBy }) => <Input id={id} aria-describedby={describedBy} value={keywords} onChange={(e) => setKeywords(e.target.value)} />}
          </Field>
          <Field label="Marka adı" hint="Boş bırakılırsa marka bilgisi değişmez.">
            {({ id, describedBy }) => <Input id={id} aria-describedby={describedBy} value={brandName} onChange={(e) => setBrandName(e.target.value)} />}
          </Field>
          <Field label="Marka açıklaması">{({ id }) => <Textarea id={id} value={brandDescription} onChange={(e) => setBrandDescription(e.target.value)} />}</Field>
          <Button type="submit" disabled={disabled || busy} loading={busy}>Profili kaydet</Button>
        </form>
      </CardContent>
    </Card>
  );
}

/** Spec §7.8 Kurulum: AI mode, account AI, notice texts, the KVKK declaration, the AI profile. */
export function AiSection({ api, disabled, live }: { api: SetupApi; disabled: boolean; live: LiveState }) {
  const queryClient = useQueryClient();
  const refreshSettings = (): void => void queryClient.invalidateQueries({ queryKey: ['conversation', 'settings'] });
  const settingsQ = useQuery({ queryKey: ['conversation', 'settings'], queryFn: () => api.call('v2.conversation.q.settings', {}, RPC['v2.conversation.q.settings'].response) });
  const accountsQ = useQuery({ queryKey: ['conversation', 'accounts'], queryFn: () => api.call('v2.conversation.q.accounts', {}, RPC['v2.conversation.q.accounts'].response) });
  const profileQ = useQuery({ queryKey: ['agent', 'profile'], queryFn: () => api.call('v2.agent.q.profile', {}, RPC['v2.agent.q.profile'].response) });
  const accounts = (accountsQ.data?.accounts ?? []).filter((a) => a.role === 'BUSINESS' && a.status === 'ACTIVE');
  return (
    <section className="flex flex-col gap-3">
      <h2 className="text-lg font-semibold">AI</h2>
      <AiModeCard api={api} settings={settingsQ.data} live={live} disabled={disabled} />
      <Card role="region" aria-label="Hesaplarda AI">
        <CardHeader><CardTitle>Hesaplarda AI</CardTitle></CardHeader>
        <CardContent>
          {accountsQ.isError && <Callout tone="danger">Hesaplar okunamadı.</Callout>}
          {accountsQ.isSuccess && accounts.length === 0 && <p className="text-sm text-muted-foreground">Henüz bağlı hesap yok.</p>}
          <ul className="flex flex-col gap-2">
            {accounts.map((a) => <AccountRow key={a.id} api={api} account={a} disabled={disabled} />)}
          </ul>
        </CardContent>
      </Card>
      {settingsQ.isError && <Callout tone="danger">Bildirim ayarları okunamadı.</Callout>}
      {settingsQ.data !== undefined && <NoticeCard api={api} settings={settingsQ.data} disabled={disabled} onSaved={refreshSettings} />}
      {settingsQ.data !== undefined && <KvkkCard key={settingsQ.dataUpdatedAt} api={api} settings={settingsQ.data} disabled={disabled} />}
      {profileQ.isError && <Callout tone="danger">AI profili okunamadı.</Callout>}
      {profileQ.data !== undefined && (
        <ProfileCard key={profileQ.dataUpdatedAt} api={api} reply={profileQ.data} disabled={disabled} />
      )}
    </section>
  );
}
```

`v2/console/src/setup/KnowledgeSection.tsx`:

```tsx
import { useState, type FormEvent } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { RPC, type RpcResponse } from '@jeeta/contracts';
import { ApiError } from '../api/http-client';
import { Badge, Button, Callout, Card, CardContent, CardHeader, CardTitle, Field, Input, Textarea } from '../components/ui';
import { uuidv7 } from '../core/uuid';
import { invalidText } from './form-errors';
import type { SetupApi } from './SetupScreen';

type Doc = RpcResponse<'v2.agent.q.knowledge'>['docs'][number];
type Message = { tone: 'success' | 'danger'; text: string };
const KEY = ['agent', 'knowledge'] as const;
const UNKNOWN_OUTCOME = new Set(['COMMON_TIMEOUT', 'NETWORK']);
const failText = (e: unknown): string => (e instanceof ApiError ? e.message : 'Beklenmeyen bir hata oluştu.');

function DocCard({ api, doc, disabled, onEdit, onArchived }: { api: SetupApi; doc: Doc; disabled: boolean; onEdit: () => void; onArchived: () => void }) {
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const archive = async (): Promise<void> => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await api.call('v2.agent.cmd.delete-knowledge-doc', { docId: doc.id }, RPC['v2.agent.cmd.delete-knowledge-doc'].response);
      onArchived();
    } catch (e) {
      setError(failText(e));
    } finally {
      setBusy(false);
      setConfirming(false);
    }
  };
  return (
    <Card role="region" aria-label={`Belge ${doc.title}`}>
      <CardHeader className="flex flex-wrap items-center gap-2">
        <CardTitle>{doc.title}</CardTitle>
        <Badge tone="neutral" size="sm">{doc.language === 'tr' ? 'Türkçe' : 'İngilizce'}</Badge>
        {doc.protected && <Badge tone="info" size="sm">Prob belgesi — değiştirilemez</Badge>}
      </CardHeader>
      <CardContent className="flex flex-col gap-2">
        <p className="whitespace-pre-wrap break-words text-sm">{doc.content.length > 300 ? `${doc.content.slice(0, 300)}…` : doc.content}</p>
        {error !== null && <Callout tone="danger">{error}</Callout>}
        {!doc.protected && (
          <div className="flex flex-wrap gap-2">
            <Button type="button" size="sm" variant="outline" disabled={disabled || busy} onClick={onEdit}>Düzenle</Button>
            {confirming
              ? <Button type="button" size="sm" variant="destructive" disabled={disabled || busy} loading={busy} onClick={() => void archive()}>Evet, arşivle</Button>
              : <Button type="button" size="sm" variant="ghost" disabled={disabled || busy} onClick={() => setConfirming(true)}>Arşivle</Button>}
          </div>
        )}
      </CardContent>
    </Card>
  );
}

/** Spec §7.8 "bilgi belgeleri": the documents the AI may quote (writes need a step-up, the API client asks for it). */
export function KnowledgeSection({ api, disabled }: { api: SetupApi; disabled: boolean }) {
  const queryClient = useQueryClient();
  const q = useQuery({ queryKey: KEY, queryFn: () => api.call('v2.agent.q.knowledge', {}, RPC['v2.agent.q.knowledge'].response) });
  const [editing, setEditing] = useState<Doc | null>(null);
  const [title, setTitle] = useState('');
  const [content, setContent] = useState('');
  const [language, setLanguage] = useState<'tr' | 'en'>('tr');
  const [formKey, setFormKey] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<Message | null>(null);
  const refresh = (): void => void queryClient.invalidateQueries({ queryKey: KEY });
  const reset = (): void => { setEditing(null); setTitle(''); setContent(''); setLanguage('tr'); setFormKey(null); };

  const submit = async (ev: FormEvent): Promise<void> => {
    ev.preventDefault();
    if (busy) return;
    const parsed = RPC['v2.agent.cmd.upsert-knowledge-doc'].request.safeParse({ docId: editing?.id ?? null, title: title.trim(), content, language });
    if (!parsed.success) { setMessage({ tone: 'danger', text: invalidText(parsed.error.issues, { title: 'Başlık', content: 'İçerik' }) }); return; }
    const key = formKey ?? uuidv7();
    setFormKey(key);
    setBusy(true);
    setMessage(null);
    try {
      const r = await api.call('v2.agent.cmd.upsert-knowledge-doc', parsed.data, RPC['v2.agent.cmd.upsert-knowledge-doc'].response, { idempotencyKey: key });
      reset();
      setMessage({ tone: 'success', text: r.created ? 'Belge eklendi.' : 'Belge güncellendi.' });
      refresh();
    } catch (e) {
      if (!(e instanceof ApiError) || !UNKNOWN_OUTCOME.has(e.code)) setFormKey(null);
      setMessage({ tone: 'danger', text: failText(e) });
    } finally {
      setBusy(false);
    }
  };

  const docs = (q.data?.docs ?? []).filter((d) => d.status === 'ACTIVE');
  return (
    <section className="flex flex-col gap-3">
      <h2 className="text-lg font-semibold">Bilgi belgeleri</h2>
      {q.isError && <Callout tone="danger">Belgeler okunamadı.</Callout>}
      {docs.map((d) => (
        <DocCard key={d.id} api={api} doc={d} disabled={disabled}
          onEdit={() => { setEditing(d); setTitle(d.title); setContent(d.content); setLanguage(d.language); setFormKey(null); setMessage(null); }}
          onArchived={() => { setMessage({ tone: 'success', text: 'Belge arşivlendi; AI artık kullanmaz.' }); refresh(); }} />
      ))}
      <Card role="region" aria-label={editing === null ? 'Belge ekle' : 'Belgeyi düzenle'}>
        <CardHeader><CardTitle>{editing === null ? 'Belge ekle' : 'Belgeyi düzenle'}</CardTitle></CardHeader>
        <CardContent>
          <form className="flex flex-col gap-3" onSubmit={(ev) => void submit(ev)}>
            {message !== null && <Callout tone={message.tone}>{message.text}</Callout>}
            <Field label="Başlık">{({ id }) => <Input id={id} value={title} maxLength={300} onChange={(e) => setTitle(e.target.value)} />}</Field>
            <Field label="İçerik">{({ id }) => <Textarea id={id} value={content} onChange={(e) => setContent(e.target.value)} />}</Field>
            <label className="flex flex-col gap-1 text-sm">
              Dil
              <select value={language} onChange={(e) => setLanguage(e.target.value as 'tr' | 'en')}>
                <option value="tr">Türkçe</option>
                <option value="en">İngilizce</option>
              </select>
            </label>
            <div className="flex gap-2">
              <Button type="submit" disabled={disabled || busy} loading={busy}>Belgeyi kaydet</Button>
              {editing !== null && <Button type="button" variant="outline" onClick={reset}>Vazgeç</Button>}
            </div>
          </form>
        </CardContent>
      </Card>
    </section>
  );
}
```

In `v2/console/src/setup/SetupScreen.tsx`:

1. After `import { ProbeMailboxSection } from './ProbeMailboxSection';` (Task 14) add `import { AiSection } from './AiSection';` and `import { KnowledgeSection } from './KnowledgeSection';`.
2. Replace `      <ProbeMailboxSection api={api} disabled={readOnly} />` with
   ```tsx
         <ProbeMailboxSection api={api} disabled={readOnly} />
         <AiSection api={api} disabled={readOnly} live={live} />
         <KnowledgeSection api={api} disabled={readOnly} />
   ```
3. Replace the doc comment `/** Spec §7.8 "Kurulum", plan 04's part: alert channels, operator 2FA and password, Meta risk acceptance. */` with `/** Spec §7.8 "Kurulum": mailboxes and the probe mailbox, AI, knowledge documents (plan 09); alert channels, operator 2FA and password, Meta risk acceptance (plan 04). */`.

- [ ] **Step 4: Run them and see them pass**

Run: `pnpm --filter @jeeta/console typecheck && pnpm --filter @jeeta/console test`
Expected: PASS — `AiSection.test.tsx` (7), `KnowledgeSection.test.tsx` (3) and the whole console suite (plan 04's and this plan's), the type-check exits 0. Then `pnpm --filter @jeeta/console build` exits 0 (the CSP-safe bundle still builds) and `pnpm arch:test` passes rule 11 (no raw `href`, no `dangerouslySetInnerHTML` in the new screens).

- [ ] **Step 5: Commit**

```bash
git add console/src/setup
git commit -m "feat(v2-console): Kurulum AI mode, account AI, notice texts, AI profile and knowledge documents"
```

---
