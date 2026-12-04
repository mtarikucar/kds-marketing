# Phone Messaging Core Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The `phone` service becomes a channel gateway: it reads every customer message of a logged-in messaging app from the notification dump once a second (outside the device lease), keeps them in the observation ledger with stable `messageKey`s, watermarks and erasure tombstones, forwards them as `phone.im-inbound-observed`, and sends replies through a fenced, journaled, at-most-once flow on Appium with a raw-adb fallback — proven on an Android emulator against a purpose-built fixture messaging app (including the fallback drill, experiment 8), by the channel-gateway contract suite, and shown on the console's Telefon screen.

**Architecture:** Pure rules in `domain/` (UI dump tree, notification-dump parser, observation matching and watermarks, acceptance gates, automation mode, screen classifier, dialog policy, canary bookkeeping, flow step order); `application/` holds the in-memory fenced device lease, the UI backend manager (switch rule), the generic ten-step send flow over a per-app `AppFlow` surface, the notification reader, the ingestion and reconciliation use cases, intents, erasure and the version gate, all behind ports; adapters are WebdriverIO (Appium 3 + UiAutomator2), raw adb (`uiautomator dump` + `input tap` + ADBKeyboard), the dumpsys notification source, the single Send-tap file, a pngjs/jpeg-js evidence store, Postgres repositories and the bus. No WhatsApp or Instagram selector exists in this plan: production ships with an empty flow registry (plans 12 and 13 fill it), and every proof drives the fixture app `dev.jeeta.fixturechat`.

**Tech Stack:** Node 24.21.0, pnpm 12.8.1, TypeScript 6.0.3 (strict, `module node20`), zod 4.6.5, NestJS 11.2.7 (edge only), Prisma 7.10.0 + `@prisma/adapter-pg` 7.10.0, pg 8.23.1, PostgreSQL 16.15, NATS 2.15 through `@jeeta/bus-nats` (`@nats-io/*` 3.4.0), Jest 30.5.2 + `@swc/jest` 0.2.39; webdriverio 9.32.0, pngjs 7.0.0, jpeg-js 0.4.4, `@types/pngjs` 6.0.5; Appium 3.8.0 + `appium-uiautomator2-driver` 8.7.0, Android platform-tools 37.0.1, ADBKeyboard v2.4-dev; Android SDK build-tools 35.0.0 + platform android-34 (fixture app, CI only); console: React 18.3.1, Vitest 2.1.9, @testing-library/react 16.3.2.

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §7.5 all, §8.2, §8.3, §9.1 K1/K2 phone rows, §9.5 L1, §10.1, §10.3, §10.4 (d) and "Silme talebi", §10.6, §11.3, §13.1 layer 3, §13.2 rules 1, 5, 8, 9, 13, §14 plan 11 row, B4) and
`docs/v2/contracts.md` (§4 all, §6.5 all, §1.6, §1.7 phone codes, §2.4, §2.7, §3.3–§3.9, §5.3 `phone--conversation`, §5.5, §5.8 phone rows, §5.9 phone rows, §7.3 phone routes, §7.4 `device` frame, §8.11 phone rows, §9.3, §11 Toolchain)

**Depends on:** `2026-10-02-jeeta-v2-01a-foundation-workspace-libs.md`, `2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md`, `2026-10-02-jeeta-v2-01c-foundation-arch-testkit-ci.md`, `2026-10-02-jeeta-v2-04-gateway-console.md`, `2026-10-02-jeeta-v2-05-phone-liveness-device-experiments.md` (both part files, including the owner's experiment runs recorded in `docs/v2/device-experiments.md`), `2026-10-02-jeeta-v2-07-conversation-service.md` (contract only: `v2.conversation.q.send-permit`, `v2.conversation.cmd.merge-contact`, `turn-ingested`, `contact-erased`; no conversation code is imported). Milestone M2 (plans 06–10) is merged before this plan (roadmap): Task 38 builds on plan 09's console router (`go`, `useLocation`, the `conversations` route) and its `test/fake-api.ts`, and Task 48 deploys with plan 10's `update.sh`.

**Parts:** this plan is split in four files with this same header (PLAN-RULES 18): `2026-10-02-jeeta-v2-11-phone-messaging-core.md` holds Tasks 1–14; `2026-10-02-jeeta-v2-11-phone-messaging-core-part-2.md` holds Tasks 15–28; `2026-10-02-jeeta-v2-11-phone-messaging-core-part-3.md` holds Tasks 29–40; `2026-10-02-jeeta-v2-11-phone-messaging-core-part-4.md` holds Tasks 41–48 (Task 42 is the fallback drill, Tasks 43–47 are the experiment-gated contingencies of Task 1's table and run only under their recorded condition, Task 48 is the verification task). Execute the tasks in number order across the four files.

## Global Constraints

- Every device call is `AdbPort.execOut` with a raw argv array (adb escapes it; no adapter quoting, never `adb shell`); the first argument is a command word; success only by marker, never by exit code; every device-mutating call takes the current `LeaseGuard` and is refused `LEASE_STALE` otherwise (spec §7.5 "adb çağrıları", "Çit jetonunu adaptör denetler"; contracts §6.5(e), plan 05 C1).
- Risk gate fail-closed: while `v2-control.metaRiskAccepted` is absent, unread or stale, only `phone.device-watch`, `phone.version-check`, `phone.settings-check`, `phone.retention`, `phone.evidence-prune` and `phone.control-poll` run; the notification reader, sweeps, flows, login checks and the K2 UI read stop; the bookkeeping tickers of C11-22 that touch no app keep running; `im-send`/`probe-send` settle `RISK_NOT_ACCEPTED`; `manual-input` accepts only `SCREENSHOT` and `UI_DUMP` (spec §7.5, §10.3; contracts §6.5(e), D186, plan 05 C10).
- One screen = one in-memory device lease, token `"<bootId>:<n>"`; priority `MANUAL > RECOVERY > REPLY > RECONCILE > K2_CHECK > PROBE`; hold limits MANUAL 300 s (renewed per input), RECOVERY 180 s, REPLY 120 s (renewed while `VERIFYING`), RECONCILE 30 s, K2_CHECK 15 s, PROBE 30 s; preemption only at a step boundary and never between `TAP_INTENDED` and the end of `VERIFY_BUBBLE`; released at the end of every flow (spec §7.5; contracts `LEASE_HOLD_MS`, D187).
- Intents: `QUEUED → RUNNING → VERIFYING → SENT | UNCONFIRMED | FAILED`; unique on `turnId`, command key `<turnId>:<attemptNo>` with `attemptNo` 1–4; only `FAILED{retriable:true}` is re-queued; `notAfter` (5 min) expires only a `QUEUED` intent (`INTENT_EXPIRED`); only the phone settles a phone turn (spec §7.5, §6.3; contracts §4.3, §6.5(c)).
- At most once: after `TAP_INTENDED` is committed every interruption is `UNCONFIRMED` and the intent is never re-run; the one exception is step 7's verified `TEXT_MISMATCH`; a restart re-queues only intents whose last step is before `TAP_INTENDED` (spec §7.5 "En çok bir kez"; D193, D194, D243).
- Send fence before `TAP_INTENDED`: `sendsHalted` read (`halted` → `FAILED{false, SENDS_HALTED}`, `unreadable` → `FAILED{true, PERMIT_TIMEOUT}`), then `v2.conversation.q.send-permit` within `SEND_PERMIT_TIMEOUT_MS` = 2,000 ms; the allow is valid `SEND_PERMIT_VALID_MS` = 5,000 ms (spec §7.3 "Gönderim çiti", §7.5 step 5; contracts §4.4, D99, D100).
- Independent ceiling: 60 per rolling hour and 400 per rolling 24 h per app account, counted on `intents.tapIntendedAt`, probes and canary included (spec §7.5, §10.3; D192).
- Notification reader: one `dumpsys notification --noredact p <family>` per entry of `NOTIFICATION_PACKAGE_FAMILIES` every `PHONE_LIMITS.notifPollIntervalMs` (1,000 ms; C11-18 only under Task 44), once the phone's time zone is read (C11-16), guard `null`, outside the lease, routed by the exact `(packageName, userId)` of a live account; a dump without `Current Notification Manager state` is "unreadable", never "no messages" (spec §7.5 "Gelen mesaj", §9.1; plan 05 C8).
- Reconciliation triggers: exactly 1,024-character text, a media placeholder, `android.messages` holding 25 entries or not continuing the ledger (gap), a vanished notification, a weak identity, the 5-minute sweep, operator `sync-thread`, `ECHO_RECHECK`; every flow that opened a chat ends with `FINAL_READ` and the home screen (spec §7.5 "Uzlaştırma").
- Observation ledger rows are kept as long as the conversation's turns; `messageKey = "obs:<observed_messages.id>"`; the watermark never moves backwards; a bubble at or before the watermark is never new; a thread without a watermark (first read, reinstall, re-login) is `FIRST_SYNC`; erasure leaves an HMAC tombstone with the watermark (spec §7.5, §10.4; D35, D196).
- Groups, broadcast lists, communities, channels and status never become turns (`LOGGED{GROUP_THREAD}`) (spec §7.5, §10.3).
- Version gate: version read every 60 s and at the start of every flow; an unvalidated BUSINESS version is canary (only the paired probe identity may be sent to, operator sends included); validation after 100 counted probe turns for a package's first version, 20 later, turns ≥ 3 min apart, success ≥ 99 %, zero wrong sends; a PROBE package revalidates itself after 20 (spec §7.5 "Sürüm kapısı"; D197).
- Restriction screen or passive logout → app halted ≥ 24 h, P1, lifted only by `set-mode` with a reason ≥ 10 characters after `haltMinUntil`; an unclassified dialog's buttons are never touched; a security dialog is P1 and nothing is touched; no automated tap on a `SETTINGS_SENSITIVE` screen (settings, linked devices, account); the classifier reads only system/app-frame nodes, never the message list (spec §7.5 "Sürücüler, diyaloglar"; D184).
- Evidence: screenshot cropped to the chat pane plus the page source per send, files 0600 under `PHONE_EVIDENCE_DIR` (0700), 30 days, 10 GB quota oldest first, capture stops at disk ≥ 95 %; `q.evidence` / `q.screen` return ≤ 409,600 bytes, every read audited and announced with `phone.evidence-accessed` (spec §7.5 "Kanıt", §9.7, §10.4 (d); D45, D206).
- Source-ledger reconciler: a `FORWARDED` observation without `turn-ingested` is republished with the same envelope id after 2 min, 10 min, 30 min, 1 h, 2 h; then `FORWARD_FAILED` and `phone.inbound-forward` down (P1) (spec §6.3; D142).
- Only `v2/services/phone/src/adapters/outbound/apps/send-tap.ts` taps Send; `webdriverio` only under `src/adapters/outbound/appium/**`; `pngjs`/`jpeg-js` only under `src/adapters/outbound/evidence/**`; `node:child_process` only under `adb/` and `host/` (spec §13.2 rules 5, 8; contracts §3.9, X10 of plan 01c).
- Shutdown within `SHUTDOWN_BUDGET_MS.phone` = 60,000 ms; the consumer stops in `stop-intake`; the tickers, the job runner and the intent runner's step in progress (woken or ticked) finish in `drain` before Postgres closes; the in-flight step is journaled at the deadline (spec §6.4).
- The repository is public: test data is synthetic (numbers only in `+90 500 000 00 00`–`99` / `+44 7700 900000`–`900999`, addresses under `example.com`), the fixture app is ours, no real screenshot, UI dump or notification dump is committed, no Meta app or real account ever runs on the emulator (spec §10.6, §13.1).
- Versions only from the catalog (`catalog:`): webdriverio 9.32.0, pngjs 7.0.0, jpeg-js 0.4.4, `@types/pngjs` 6.0.5 (this plan); host and CI tools pinned exactly: Appium 3.8.0, `appium-uiautomator2-driver` 8.7.0, platform-tools 37.0.1, ADBKeyboard v2.4-dev (SHA-256 `e0d0cf276b710cb34c46121f58720f5285a83ed410b0d45f57a0677b67dc2852`) (PLAN-RULES 14).
- Branch `feat/v2-11-phone-messaging-core`; commits `feat(v2-phone): …` / `feat(v2-console): …` / `test(v2-gateway): …` with no AI/Claude trailer, footer or marker.

## Review Focus

1. **The same message is sent twice, or to the wrong person (spec B4, R3).** A stale flow's late `setText`/tap after its lease expired, a restart after `TAP_INTENDED`, an Appium crash after `TAP_INTENDED`, an opened chat that is not the recipient's — pinned by Task 13 `device-lease.spec.ts` ("an expired grant's guard is stale and its signal aborted"), Task 21 `flow-runner.spec.ts` ("an interruption after TAP_INTENDED settles UNCONFIRMED and never taps twice", "a chat whose header number differs settles RECIPIENT_MISMATCH with zero taps"), Task 22 `restart-recovery.spec.ts` ("a RUNNING intent past TAP_INTENDED is read and closed, never re-run") and Task 42 `fallback-drill.emulator.spec.ts`.
2. **A customer message is missed, forwarded twice or comes back after erasure.** Re-polls of the same notification, two identical "Merhaba" in one minute, a reinstall, a tombstone — pinned by Task 4 `matching.spec.ts`, Task 18 `ingest-observations.spec.ts` ("a re-poll of the same record forwards nothing", "an erased thread's old bubbles never come back"), Task 23 `notification-reader.spec.ts` ("an unreadable dump is not 'no messages'") and Task 40 `phone-messaging.component.spec.ts` ("an erased contact is gone and its old messages never come back; a later message is a new turn").
3. **A takeover, global stop or cancel does not stop a phone send (spec B1, §8.3).** Pinned by Task 21 `flow-runner.spec.ts` ("permit deny, halt, unreadable halt and permit timeout each send nothing and clear the compose field") and by the laws L8–L10 of Task 39 `channel-gateway.contract.spec.ts`.
4. **A customer's message text halts the channel, or an unclassified dialog is tapped.** A bubble saying "Your account has been restricted", an unknown dialog, a security dialog — pinned by Task 8 `classify-screen.spec.ts` ("a restriction text inside the message list is still CHAT") and Task 8 `dialog-policy.spec.ts` ("an unknown dialog gets one BACK, then human-only — never a tap"; "a security dialog touches nothing").
5. **Reply text is altered or executed on the device.** Shell metacharacters, a newline, Turkish letters and an emoji through `am start -d`, `setText` and ADBKeyboard `ADB_INPUT_B64` — pinned by Task 16 `raw-adb-ui-driver.spec.ts` ("the text reaches ADBKeyboard as base64 of its UTF-8 bytes, argv unchanged"), Task 9 `acceptance-gates.spec.ts` ("maps every gate to its outcome": a text the app path cannot reproduce is `TEXT_FIDELITY`, refused, never changed) and Task 41 `adb-quoting.contract.spec.ts` on the emulator.

---

## Contract additions

Each block below is written in the form of `docs/v2/contracts.md` and names the place it goes. Task 1 inserts them
verbatim (the two that change a `ts` block under `v2/libs/contracts/src/` are followed by `pnpm contracts:extract`,
plan 01a) — all but C11-18, C11-19 and C11-20, which only their contingency task (44, 46, 47) inserts, when its
recorded condition holds. Plan 05's additions C1–C20 are assumed merged.

**C11-1 — §11.2 (a) npm table and §11.3 b.1 catalog (D48, D206):** rows `pngjs` **7.0.0** (phone, evidence
scaling), `jpeg-js` **0.4.4** (phone, evidence scaling), `@types/pngjs` **6.0.5** (phone dev); catalog lines
`pngjs: 7.0.0`, `jpeg-js: 0.4.4`, `'@types/pngjs': 6.0.5` under a new comment `# phone evidence (plan 11)`. Proven
2026-10-03: a 1080 × 1800 crop of a noise PNG (8.9 MB) scales to a 402,328-byte JPEG in 1.8 s with pure JS; real
screenshots compress far below that. §11.6 "Pinning" drops the plan-11 item.

**C11-2 — §6.5(h) `PHONE_OUTCOME_DETAILS` and §6.5(c) acceptance gates (a phone without an app flow):** the list gains
`'NO_DRIVER'`:

```ts
export const PHONE_OUTCOME_DETAILS = [
  'DEVICE_PAUSED', 'MESSAGE_REQUEST_PENDING', 'UI_STEP_FAILED', 'LEASE_LOST', 'APP_VERSION_CHANGED', 'UNKNOWN_DIALOG',
  'SECURITY_DIALOG', 'DB_UNAVAILABLE', 'RESTRICTED', 'NOT_ON_WHATSAPP', 'TAP_UNVERIFIED', 'NO_DRIVER',
] as const;
```

and the acceptance-gate table gains, after gate 5: `| 5b | no AppFlow is registered for the account's package (plan 11
ships none; plans 12 and 13 register WhatsApp Business and Instagram) — AI and operator alike | false, CHANNEL_HUMAN_ONLY, NO_DRIVER |`.
`AppAccountView.automationMode` is `HUMAN_ONLY` for such an account (precedence `HALTED > CANARY > HUMAN_ONLY > AUTO`,
"no driver" counts as `HUMAN_ONLY`), so its inbound turns carry `channelMode: 'HUMAN_ONLY'`.

**C11-3 — §6.5(e) two new application ports and the flow surface:**

```ts
// send-tap.port.ts — the one Send tap (spec §13.2 rule 8): implemented only by src/adapters/outbound/apps/send-tap.ts
import type { Result } from '@jeeta/kernel';
import type { LeaseGuard, UiDriver, UiError } from '@jeeta/contracts';
export interface SendTapPort {
  /** Finds the Send button of `targetPackage` on the current screen with `ui` and taps it under `guard`. */
  tapSend(input: { targetPackage: string; ui: UiDriver; guard: LeaseGuard; timeoutMs: number }): Promise<Result<void, UiError>>;
}
// app-flow-registry.port.ts — composition registers one AppFlow per account package (plans 12, 13); tests register the fixture flow
import type { PhonePackage } from '@jeeta/contracts';
import type { AppFlow } from '../flows/app-flow';
export interface AppFlowRegistry {
  get(accountPackage: PhonePackage): AppFlow | null;
  all(): ReadonlyArray<AppFlow>;
}
```

The `AppFlow` interface (`src/application/flows/app-flow.ts`, Task 19) is the surface a driver plan implements: its
data (`DriverData`), `textEntry: 'prefilled' | 'after-tap-intended'`, `cannotReproduce(text)`, the notification-side
`threadKeyOf(record)` and `classifyMessage(message)`, the screen-side parsers `parseThread(pageSource)` and
`parseChatList(pageSource)`, and the device steps `openForReply`, `openForRead`, `openChatList`, `openListRow`,
`readIdentity`, `acceptMessageRequest`. A driver's Send selector is a `SEND_BUTTON_<APP>` constant in
`src/domain/apps/<package>/selectors.ts` (X10 of plan 01c), registered only inside `send-tap.ts`.

**C11-4 — §6.5(e) domain signatures, refined:** `classifyScreen(pageSource: string, driver: DriverData)` (the driver's
data, not only its package and version: the rules are data of the version); `ObservedCandidate` and `LedgerWindowRow`
gain `timeMs: number | null` (the notification's `android.messages[].time`; two candidates with different exact times
are different messages even with equal text and minute). `matchObservation`, `bubbleBelongsToIntent`,
`isBeforeTapIntended`, `leaseOutranks`, `reconcileTriggers`, `interruptionOutcome` and `normalizeObservedText` keep
their signatures.

**C11-5 — §6.5(e) `driver-data.ts` gains the frame boundary, and the parser outputs get a shape:**

```ts
// v2/services/phone/src/domain/apps/driver-data.ts (additions to DriverData)
  /** Resource ids of the message list container(s): the classifier and the restriction detector never read a node
   *  inside them (spec §7.5). */
  messageListContainerIds: readonly string[];
  /** Resource id of the chat pane the evidence screenshot is cropped to (spec §7.5 "sohbet bölmesine kırpılmış"). */
  chatPaneResourceId: string | null;
// selector names every DriverData.selectors must hold: composeField (the text field), messageList (the list
// container). The Send button is NOT in selectors (C11-3).
```

```ts
// v2/services/phone/src/domain/apps/thread-queue.ts
import type { ContactAddress, MediaMarker, ObservationDirection, ObservationKind } from '@jeeta/contracts';
export type BubbleDelivery = 'clock' | 'sent' | 'delivered' | 'read' | 'failed';
export interface ThreadBubble {
  direction: ObservationDirection; kind: ObservationKind; mediaKind: MediaMarker['kind'] | null;
  text: string; textTruncated: boolean;
  day: string | null; minute: string | null; ordinalInMinute: number;   // screen position (device time zone)
  delivery: BubbleDelivery | null;                                      // outbound bubbles only
  senderLabel: string | null;                                           // group rows only
}
export interface ThreadQueue {
  title: string | null; identity: ContactAddress | null; isGroup: boolean; isMessageRequest: boolean;
  bubbles: ThreadBubble[];                                              // oldest first, the visible window
  composeText: string | null;                                           // null when no compose field is shown
}
export interface ChatListRow {
  conversationKey: string | null; title: string; previewText: string; timeLabel: string; isGroup: boolean;
  /** Opaque to the core: what the driver's openListRow needs to open this row. */
  handle: string;
}
```

The message-list containers are every container that shows customer text — a chat's bubbles **and** the chat list's
previews: a preview reading "Your account has been restricted" is a customer's text, not a halt (found by Task 19's
simulation; the fixture driver names both, `messages` and `chat_list`).

**C11-6 — §6.5(e) repository additions (reads the use cases need):**

```ts
// intent.repository.port.ts — added to IntentRepository
  /** The business REPLY intent answering a probe turn of `probeRunId` (kind REPLY, probeRunId set). */
  findReplyByProbeRun(tenantId: string, probeRunId: string): Promise<IntentRecord | null>;
  /** PROBE_SEND intents settled before `settledBefore`, not yet counted for the canary (canaryCountedAt null), oldest first. */
  uncountedProbeSends(tenantId: string, settledBefore: Date, limit: number): Promise<IntentRecord[]>;
  markCanaryCounted(tx: TxHandle, tenantId: string, id: string, at: Date): Promise<boolean>;
  /** Spec §11.3: intents 180 days after settledAt (tombstones included; an intent that still has evidence rows waits). */
  pruneSettledBefore(tenantId: string, before: Date): Promise<number>;
// journal.repository.port.ts and evidence.repository.port.ts — the two prune methods take the tenant like every other
// statement (spec §13.2 rule 6, tenant-scope detector):
//   JournalRepository.pruneBefore(tenantId: string, before: Date): Promise<number>;
//   EvidenceRepository.pruneExpired(tenantId: string, before: Date): Promise<number>;
// observed-message.repository.port.ts — added to ObservedMessageRepository
  /** ECHO_PENDING rows first seen before `before` (the ECHO_RECHECK decides them). */
  echoPendingBefore(tenantId: string, before: Date, limit: number): Promise<ObservedMessageRecord[]>;
  /** The newest INBOUND row of the thread (the STALE rule of flow step 3). */
  newestInbound(tenantId: string, threadId: string): Promise<ObservedMessageRecord | null>;
// thread.repository.port.ts — added to ThreadRepository
  /** Non-group threads of the account whose identity is null (WEAK_IDENTITY sweeps). */
  listWeak(tenantId: string, appAccountId: string, limit: number): Promise<ThreadRecord[]>;
```

**C11-7 — §6.5(b) one column for the canary bookkeeping (migration `20261003110000_intent_canary_counted`):**

```prisma
// model Intent — added
  canaryCountedAt       DateTime? @db.Timestamptz(3)       // a PROBE_SEND counted once for its version's canary (D197)
```

```sql
-- v2/services/phone/prisma/migrations/20261003110000_intent_canary_counted/migration.sql
ALTER TABLE "intents" ADD COLUMN IF NOT EXISTS "canaryCountedAt" TIMESTAMPTZ(3);
-- v2/services/phone/prisma/migrations/20261003110000_intent_canary_counted/down.sql
ALTER TABLE IF EXISTS "intents" DROP COLUMN IF EXISTS "canaryCountedAt";
```

**C11-8 — §6.5(e) "Self-healing", L1 vs L3:** plan 11 runs the rungs `RECONNECT_ADB`, `WAKE_SCREEN`, `RESTART_APP`,
`RESTART_UI_AUTOMATION` and `RESTART_APPIUM_SERVER` (job `phone.recover`, `RECOVERY` lease, 3 per hour per rung); the
rungs `RESTART_ADB_SERVER`, `USB_REAUTHORIZE`, `USB_POWER_CYCLE`, `REBOOT_DEVICE` and the ticker
`phone.recovery-ladder` are plan 14's: until then `device-recover` with one of them answers
`PHONE_RECOVERY_UNAVAILABLE` with `details.reason = 'LADDER_NOT_BUILT'`.

**C11-9 — §6.5(e) "Inbound", a record with no stable key:** when the account's `AppFlow.threadKeyOf(record)` returns
`null` (experiment 2 `D-NOTIF-STABLE-ID-* = none`), no observation row is written from that record; the reader enqueues
`phone.reconcile-thread {threadId: null, trigger: 'WEAK_IDENTITY'}` (dedup `reconcile:list:<appAccountId>`), whose
chat-list read keys the thread on screen. Counted in the `phone.notif-poll` metric `notifUnkeyed`.

**C11-10 — §6.5(c) `DeviceView` fields plan 11 fills:** `uiAutomation` (the UI backend manager's state), `screenClass`
(the last classified screen of a flow or read, null before), `lease` (`{holder, intentId, since}` of the current grant),
`intents` (`queued`, `oldestQueuedAt`, `unconfirmed` of the last 24 h), `lastEvidenceId` (the newest evidence row).

**C11-11 — §13.1 layer 3 and §13.3, the emulator lane (merged with change as D321):** the lane is the job `emulator` of
`.github/workflows/v2-ci.yml` (created by plan 05, extended by this plan), not a separate workflow file: spec §13.3 lists
the emulator among that workflow's lanes, and plan 10's `release` job can only `need` a job of the same workflow (D311).
Like every job of `v2-ci.yml` it starts with `actions/checkout@v5` then `./.github/actions/v2-setup` (D258); it always
reports a result — its later steps run only when the push or pull request changes `v2/services/phone/**` (or plan 05's
Appium lock under `v2/deploy/host/phone/appium/`), and always on a `jeeta2-*` tag or a manual run — and `emulator` stays
in `release.needs`. The lane builds
the fixture app `dev.jeeta.fixturechat` from `v2/services/phone/test/fixture-app/` with the SDK's own tools (javac →
d8 → aapt2 → zipalign → apksigner; build-tools 35.0.0, platform android-34; no Gradle), installs ADBKeyboard v2.4-dev
(SHA-256 above), installs Appium 3.8.0 from plan 05's lock file and `uiautomator2@8.7.0`, and runs `test:emulator` with
`NODE_OPTIONS=--experimental-vm-modules` (webdriverio's CommonJS entry loads its ESM build with a dynamic `import()`;
proven 2026-10-03: Jest without the flag fails `A dynamic import callback was invoked without --experimental-vm-modules`,
with it `remote()` reaches the network). The fixture app is never built into an image and never installed on the
owner's phone.

**C11-12 — §6.5(f) metrics added to existing checks:** `phone.notif-poll:<dev>` gains `notifUnkeyed`;
`phone.ui-automation:<dev>` gains `backendSwitches1h`. No ceiling-refusal metric: a refusal by the independent ceiling
is an `APP_CAP_REACHED` settlement, already in the journal and in `phone.im-send-settled`.

**C11-13 — §6.5(e) flow step 1 (WAKE):** the screen-on check of a flow reads `dumpsys deviceidle` (`mScreenOn`), as plan
05's device-watch does (D283), not `dumpsys power` (~220 KB per call).

**C11-14 — §6.5(c), (e) the own send in the ledger:** the `EXPECTED` observation written at `TAP_INTENDED` takes the
intent's id (`observed_messages.id = intents.id`) and a `createdAt` at least 1 ms after its anchor row (so every later
window holds it); a `SENT` outcome's `externalMessageId` is therefore `obs:<intentId>`, equal to the `CONFIRMED` row's
`messageKey` (law L5's echo id equality).

**C11-15 — §6.5(e) `IntentRepository`:** `findForErasure(tenantId: string, where: { threadIds: ReadonlyArray<string>;
conversationIds: ReadonlyArray<string> }): Promise<string[]>` — exactly the ids `deleteForErasure(where)` deletes; the
erasure deletes their evidence rows first (`evidence.intentId` is `ON DELETE RESTRICT`), then the intents (the journal
cascades).

**C11-16 — §6.5(b) the phone's time zone:** before its first notification poll and every 60 s with the version check,
the service reads `getprop persist.sys.timezone` (read-only, guard null); an empty property is Android's own default,
`UTC`; a name `Intl` does not know is ignored. Until a zone is read the reader does not poll and the intent runner does
not run (bubble day/minute labels are device-local, spec §7.5 "Gözlem defteri"). The restart rule (spec §12.1) runs
once before the runner's first tick, and a wake on a new intent is ignored until both have happened.

**C11-17 — §6.5(e) "adb quoting law", the lane of its test:** `services/phone/test/contracts/adb-quoting.contract.spec.ts`
runs in the emulator lane (`jest.emulator.config.cjs` matches it, `jest.contract.config.cjs` ignores it): the law needs
a device.

**C11-18 — §6.5 `PHONE_LIMITS.notifPollIntervalMs` (only under Task 44, `D-NOTIF-POLL-1HZ` = `no`):** experiment 1's
p95 rounded up to 250 ms, never under 1,250 ms; spec §9.1's 1 s poll becomes that interval, and `phone.notif-poll` is
down after `max(5 s, 5 × interval)`.

**C11-19 — §6.5 `NOTIFICATION_PACKAGE_FAMILIES` (only under Task 46, `D-NOTIF-FILTER-SUBSTRING` = `not-observed`):**
`= PHONE_PACKAGES` — one dump per exact package.

**C11-20 — §6.5 `PHONE_LIMITS.notificationTextLimit` (only under Task 47, `D-NOTIF-LONG-TEXT-CHARS-*` < 1024):** the
smaller recorded number, and `TRUNCATED_TEXT` for every text at least that long (`≥`, no longer `=`).

**C11-21 — §6.5(e) "Erasure", what the phone erases:** the threads of `contactId` and `mergedContactIds` (learnt from
`turn-ingested`) **and** the threads of the event's `observed_message` `inboundLedgerRefs`, so a thread whose
acknowledgement never reached the phone is erased too. Afterwards, what the phone still shows of an erased thread (its
notification, bubbles at or before the watermark) re-creates neither the thread nor a row; only a message after the
erasure does, on the tombstone's watermark.

**C11-22 — §6.5(b) tickers and a job payload beyond the list (merged with change as D320):** `phone.backend-return`
(60 s: the UI returns to Appium after three consecutive checks, 60 s apart, at which an Appium session could be
established — a healthy `/status` alone does not count; spec §7.5 "art arda sağlıklı oturum kurulabildikten sonra", D202),
`phone.canary` (60 s: the canary bookkeeping of D197),
`phone.ledger-retention` (hourly: intents 180 days after `settledAt`, the journal after 30 days; beside plan 05's
`phone.retention`), `phone.account-checks` (60 s: re-defines the per-account heartbeat checks from fresh rows);
`phone.forward-reconcile` (30 s) also runs the `ECHO_RECHECK`; `phone.version-check` also reads the time zone (C11-16)
and, per live account, the **redacted** `dumpsys notification p <pkg>` (only the `AppSettings: <pkg> (<uid>) importance=…`
line, the read of plan 05's doctor check `notifications-on`) into `app_accounts.muted` — app notifications off = muted,
an alarm state (spec §7.5); a muted single chat inside the app is the drivers' (plans 12, 13).
A ticker skips its run while `phone.db` is not up. With the risk gate closed the tickers that touch no app
(`phone.canary`, `phone.forward-reconcile`, `phone.ledger-retention`, `phone.backend-return`, `phone.account-checks`)
keep running. Job `phone.recover`'s payload gains `appAccountId: string | null` (the account `RESTART_APP` restarts;
from `PhoneDeviceRecoverRequestSchema`). `phone.retention`'s `lastOkAgeMs` is the age of the oldest last success of
`phone.retention`, `phone.evidence-prune` and `phone.ledger-retention` (counted from process start before the first;
contracts §6.5(f)).

**C11-23 — D300 for the phone (merged with change):** the phone groups its inbound adapters by kind — every
`v2.phone.cmd.*` / `v2.phone.q.*` responder in `adapters/inbound/bus/phone.handlers.ts` (with `stored-command.ts`, the
shared idempotent-reply wrapper), its durable consumer in `phone--conversation.consumer.ts`, its job kinds in
`adapters/inbound/jobs/job-handlers.ts` (`phoneJobHandlers`) and its tickers in `adapters/inbound/schedule/tickers.ts`
(`phoneTickers`) — thin closures over use cases, built by `composition/messaging.ts` and registered by `wiring.ts`
(spec §6.1 puts the scheduler in `adapters/inbound/`); there is no file per ticker or job kind (plan 05's tickers keep
their files). Spec §6.1's one file per use case holds (D293): no file holds two use-case classes; the ones this plan
would otherwise group live in `application/use-cases/<name>.use-case.ts` (contracts §9.3).

---

## File map

| File | Responsibility |
|---|---|
| `docs/v2/contracts.md` (modify) | Contract additions C11-1…C11-23 (C11-18…C11-20 only under Tasks 44, 46, 47) |
| `v2/pnpm-workspace.yaml`, `v2/tools/check-catalog.cjs` (modify) | catalog pins of C11-1 |
| `v2/services/phone/package.json` (modify) | dependencies `webdriverio`, `pngjs`, `jpeg-js`, `@jeeta/crypto`; dev `@types/pngjs`; `test:emulator` with the vm-modules flag |
| `v2/services/phone/prisma/schema.prisma` (modify), `prisma/migrations/20261003110000_intent_canary_counted/{migration.sql,down.sql}` | C11-7 |
| `v2/services/phone/src/domain/ui/ui-dump.ts` | the UI dump / page source tree (lifted from v1 `desktop/src/ui-dump.ts`) |
| `v2/services/phone/src/domain/manual/manual-input-validator.ts` | manual input rules (lifted from v1 `backend/src/modules/marketing/devices/device-commands.ts`) |
| `v2/services/phone/src/domain/observations/{text,matching,decide,probe}.ts` | normalisation, device-time positions, matching, watermark, own-bubble rule, new-row decision, probe token |
| `v2/services/phone/src/domain/flow/steps.ts`, `domain/lease/priority.ts`, `domain/reconcile/triggers.ts`, `domain/index.ts` | flow order, restart rule, phase projection, lease priority, reconciliation triggers, the declared barrel |
| `v2/services/phone/src/domain/notifications/{parse-dumpsys,routing,candidates}.ts` | dumpsys parser, `(package, user)` routing, records → candidates |
| `v2/services/phone/src/domain/apps/{driver-data,thread-queue}.ts`, `domain/screens/classify-screen.ts`, `domain/dialogs/dialog-policy.ts` | driver shapes, parser outputs, screen classifier, dialog policy |
| `v2/services/phone/src/domain/{accounts/automation-mode,intents/acceptance-gates,intents/send-status,version/canary}.ts` | automation mode, acceptance gates, status projection, version gate and canary rules |
| `v2/services/phone/src/application/ports/*.port.ts` (new files) | the §6.5(e) ports of this plan + C11-3, C11-6 |
| `v2/services/phone/src/application/core.ts` | `PhoneCore` — the shared dependency bundle of the use cases |
| `v2/services/phone/src/application/lease/device-lease.ts` | the fenced in-memory device lease |
| `v2/services/phone/src/application/ui/ui-backend-manager.ts` | Appium primary, raw adb fallback, the switch rule, hysteresis |
| `v2/services/phone/src/application/flows/{app-flow,flow-io,flow-runner,restart-recovery}.ts` | the flow surface, step helpers, the ten-step send flow, the restart rule |
| `v2/services/phone/src/application/observations/{ingest-observations,notification-reader,reconcile-thread,sweep,forward-reconcile,turn-ingested,echo-recheck}.ts` | inbound line |
| `v2/services/phone/src/application/intents/{accept-send,cancel-send,send-status,probe-send,intent-runner,settle}.ts` | outbound line |
| `v2/services/phone/src/application/{erasure/erase-contact,apps/app-watch,apps/validate-app-version,device/set-mode,device/manual-input,device/functional-read,evidence/evidence-access,queries/phone-queries,accounts/account-admin}.ts` | erasure, version/login/halt, commands, the K2 read, the evidence helpers, queries, the account CLI core |
| `v2/services/phone/src/application/use-cases/{sync-thread,request-message-acceptance,accept-message-request-job,device-recover,recover-device-job,evidence-query,screen-query,evidence-prune,ledger-retention}.use-case.ts` | one use case per file (D293, contracts §9.3): operator thread commands, recovery, evidence and retention |
| `v2/services/phone/src/adapters/outbound/appium/appium-ui-driver.adapter.ts` | `UiDriver` over WebdriverIO |
| `v2/services/phone/src/adapters/outbound/adb/{raw-adb-ui-driver.adapter,dumpsys-notification-source.adapter}.ts` | raw-adb `UiDriver`, `NotificationSource` |
| `v2/services/phone/src/adapters/outbound/apps/send-tap.ts` | the only Send tap |
| `v2/services/phone/src/adapters/outbound/evidence/{image,fs-evidence-store.adapter}.ts` | crop/scale and the file store |
| `v2/services/phone/src/adapters/outbound/bus/{send-fence,conversation-client}.bus-adapter.ts`, `adapters/outbound/crypto/thread-key-hasher.adapter.ts` | permit, halt read, merge-contact, HMAC |
| `v2/services/phone/src/adapters/outbound/persistence/*.pg.ts` (8 new) | Postgres repositories |
| `v2/services/phone/src/adapters/inbound/bus/{phone.handlers,stored-command,phone--conversation.consumer}.ts` | every `v2.phone.*` responder, the idempotent reply, the durable consumer (C11-23) |
| `v2/services/phone/src/adapters/inbound/cli/account.command.ts` | the account CLI |
| `v2/services/phone/src/adapters/inbound/jobs/job-handlers.ts`, `adapters/inbound/schedule/tickers.ts` | plan 11's job kinds and tickers, thin closures over the use cases (C11-23, D300) |
| `v2/services/phone/src/composition/{messaging,messaging-checks,flows}.ts`, `domain/health/messaging-evaluators.ts`, `wiring.ts`, `cli.ts` (modify) | wiring of this plan, its heartbeat checks and their pure rules, the production flow registry |
| `v2/services/phone/test/fakes/*.fake.ts` (new), `test/support/{memory-world,rows,device-sim,fixture-flow,flow-rig,messaging-app-rig,phone-channel-harness}.ts`, `test/support/phone-test-app.ts` (modify) | fakes, the simulated phone, the fixture AppFlow, the flow rig, the composed-service rig and the channel harness |
| `v2/services/phone/test/contracts/phone-repositories.{contract.ts,memory.spec.ts,pg.contract.spec.ts}`, `channel-gateway.contract.spec.ts`, `adb-quoting.contract.spec.ts` | port suites, the channel laws, the quoting law |
| `v2/services/phone/test/component/phone-messaging.component.spec.ts` | the plan's end-to-end proof (Postgres, bus, simulated phone) |
| `v2/services/phone/test/fixture-app/**`, `test/emulator/{ui-drivers,notification-source,fallback-drill}.emulator.spec.ts`, `test/emulator/{support/emulator.ts,run-lane.sh}`, `jest.emulator.config.cjs`, `jest.contract.config.cjs` (modify) | fixture app, emulator proofs, experiment 8, the lane script (C11-17) |
| `.github/workflows/v2-ci.yml` (modify: the job `emulator` of plan 05) | the emulator lane of C11-11 (D321) |
| `v2/tools/arch/phone-messaging.arch.spec.ts` | the phone's fitness rules for UI automation (webdriverio, pngjs/jpeg-js, `tapSend`, no IO in `application/`) |
| `v2/console/src/phone/{PhoneScreen,DevicePanel,AccountsPanel,JournalPanel,ManualInputPanel}.tsx`, `console/src/phone/{phone-labels,phone-api,evidence-url}.ts`, `console/src/test/phone-fixtures.ts`, `console/src/shell/{router.ts,AppShell.tsx,App.tsx}`, `console/src/core/error-text.ts` (modify) | the Telefon screen |
| `v2/docs/runbooks/phone-messaging.md` | owner's runbook of this plan (accounts, modes, evidence, manual checks) |
| `v2/deploy/host/phone/listener-app/**`, `src/domain/notifications/parse-listener.ts`, `src/adapters/outbound/adb/listener-notification-source.adapter.ts` | only under Task 43 (or 45): the notification-listener source |
| `v2/tools/experiments-gate/{check-device-experiments,limits}.mjs` | the experiment gate (Task 1) and the recorded limits of Tasks 44 and 47 |

### Task 15: The Appium UI driver (WebdriverIO)

**Files:**
- Create: `v2/services/phone/src/adapters/outbound/appium/appium-ui-driver.adapter.ts`
- Test: `v2/services/phone/src/adapters/outbound/appium/appium-ui-driver.adapter.spec.ts`

**Interfaces:**
- Consumes: `remote` from `webdriverio` 9.32.0 (only import site, contracts §3.9); `UiDriver`, `UiError`, `UiElementRef`, `UiSelector`, `UiSelectorChain`, `LeaseGuard` from `@jeeta/contracts`; `ok`, `err`, `Result` from `@jeeta/kernel`.
- Produces: `interface WdioSessionLike { findElements(using: string, value: string): Promise<Array<Record<string, string>>>; elementClick(id: string): Promise<unknown>; elementClear(id: string): Promise<unknown>; elementSendKeys(id: string, text: string): Promise<unknown>; getElementText(id: string): Promise<string>; getElementRect(id: string): Promise<{ x: number; y: number; width: number; height: number }>; getPageSource(): Promise<string>; takeScreenshot(): Promise<string>; deleteSession(): Promise<unknown> }`; `type WdioConnect = (serial: string) => Promise<WdioSessionLike>`; `appiumConnector(opts: { url: string; systemPort: number }): WdioConnect`; `class AppiumUiDriver implements UiDriver { constructor(connect: WdioConnect, stepTimeoutMs: number) }`; `ELEMENT_KEY = 'element-6066-11e4-a52e-4f735466cecf'`; `toLocator(s: UiSelector): { using: string; value: string }`.

Spec §7.5 "Otomasyon yığını": Appium 3 + `appium-uiautomator2-driver` from Node with WebdriverIO, Appium on the host's
loopback; the only option that types full Unicode without a keyboard (`ACTION_SET_TEXT`). The adapter speaks the
WebDriver protocol commands of a session (`findElements`, `elementClick`, `elementClear` + `elementSendKeys` = set the
text, `getElementText`, `getElementRect`, `getPageSource`, `takeScreenshot`) — their types were checked against
webdriverio 9.32.0 under this repository's TypeScript settings on 2026-10-03. Selector strategies: resource id → `id`,
content description → `accessibility id`, text → `-android uiautomator` `new UiSelector().text("…")`, structural →
an XPath of the `index` path (`'0/2/1'` → `/hierarchy/*[1]/*[3]/*[2]`). Every mutating call checks the `LeaseGuard`
first and refuses `LEASE_STALE` without touching the device (spec §7.5 "Çit jetonunu adaptör denetler"). A lost
session maps to `SESSION_LOST` (the UI backend manager's cue to switch to raw adb, Task 20). The capabilities are the
ones plan 05 proved against Appium 3.8.0 (`appium:noReset`, `appium:systemPort`, `appium:newCommandTimeout`,
`appium:disableWindowAnimation`). The connector itself is exercised by the emulator lane (Task 41): webdriverio's CommonJS
entry loads its ESM build with a dynamic `import()`, which Jest runs only with `--experimental-vm-modules` (C11-11),
so the unit test drives a session double.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/adapters/outbound/appium/appium-ui-driver.adapter.spec.ts`:

```ts
// v2/services/phone/src/adapters/outbound/appium/appium-ui-driver.adapter.spec.ts
import type { LeaseGuard } from '@jeeta/contracts';
import { AppiumUiDriver, ELEMENT_KEY, toLocator, type WdioSessionLike } from './appium-ui-driver.adapter';

class FakeSession implements WdioSessionLike {
  readonly calls: string[] = [];
  elements = new Map<string, string[]>();      // "<using>|<value>" → element ids
  texts = new Map<string, string>();
  lost = false;
  private guard(): void { if (this.lost) throw new Error('A session is either terminated or not started'); }
  findElements(using: string, value: string) { this.guard(); return Promise.resolve((this.elements.get(`${using}|${value}`) ?? []).map((id) => ({ [ELEMENT_KEY]: id }))); }
  elementClick(id: string) { this.guard(); this.calls.push(`click:${id}`); return Promise.resolve(null); }
  elementClear(id: string) { this.guard(); this.calls.push(`clear:${id}`); this.texts.set(id, ''); return Promise.resolve(null); }
  elementSendKeys(id: string, text: string) { this.guard(); this.calls.push(`keys:${id}`); this.texts.set(id, text); return Promise.resolve(null); }
  getElementText(id: string) { this.guard(); return Promise.resolve(this.texts.get(id) ?? ''); }
  getElementRect() { this.guard(); return Promise.resolve({ x: 10, y: 20, width: 100, height: 50 }); }
  getPageSource() { this.guard(); return Promise.resolve('<hierarchy rotation="0"></hierarchy>'); }
  takeScreenshot() { this.guard(); return Promise.resolve(Buffer.from([0x89, 0x50, 0x4e, 0x47]).toString('base64')); }
  deleteSession() { this.calls.push('delete'); return Promise.resolve(null); }
}
const live = (): LeaseGuard => ({ token: 't:1', signal: new AbortController().signal, isCurrent: () => true });
const stale = (): LeaseGuard => ({ token: 't:0', signal: new AbortController().signal, isCurrent: () => false });

async function driver(s: FakeSession): Promise<AppiumUiDriver> {
  const d = new AppiumUiDriver(() => Promise.resolve(s), 2_000);
  expect(await d.ensureSession('emulator-5554')).toEqual({ ok: true, value: undefined });
  return d;
}

describe('AppiumUiDriver (spec §7.5)', () => {
  it('maps the selector strategies to WebDriver locators', () => {
    expect(toLocator({ strategy: 'resource-id', value: 'p:id/compose' })).toEqual({ using: 'id', value: 'p:id/compose' });
    expect(toLocator({ strategy: 'content-desc', value: 'Send' })).toEqual({ using: 'accessibility id', value: 'Send' });
    expect(toLocator({ strategy: 'text', value: 'Say "hi"' })).toEqual({ using: '-android uiautomator', value: 'new UiSelector().text("Say \\"hi\\"")' });
    expect(toLocator({ strategy: 'structural', value: '0/2/1' })).toEqual({ using: 'xpath', value: '/hierarchy/*[1]/*[3]/*[2]' });
  });

  it('finds through the chain in order; two matches are AMBIGUOUS; none within the timeout is NOT_FOUND', async () => {
    const s = new FakeSession();
    s.elements.set('accessibility id|Send', ['e1']);
    s.elements.set('id|p:id/row', ['r1', 'r2']);
    const d = await driver(s);
    expect(await d.find([{ strategy: 'resource-id', value: 'p:id/send' }, { strategy: 'content-desc', value: 'Send' }], { timeoutMs: 100 }))
      .toEqual({ ok: true, value: { backend: 'appium', handle: 'e1', bounds: { x: 10, y: 20, w: 100, h: 50 } } });
    expect(await d.find([{ strategy: 'resource-id', value: 'p:id/row' }], { timeoutMs: 100 })).toMatchObject({ ok: false, error: { code: 'AMBIGUOUS' } });
    expect(await d.find([{ strategy: 'text', value: 'yok' }], { timeoutMs: 50 })).toMatchObject({ ok: false, error: { code: 'NOT_FOUND' } });
  });

  it('sets text by clearing then sending keys; reads it back exactly', async () => {
    const s = new FakeSession();
    const d = await driver(s);
    const el = { backend: 'appium' as const, handle: 'c1', bounds: { x: 0, y: 0, w: 1, h: 1 } };
    const text = "Merhaba Ayşe; 'tırnak' $(id) 😀\nikinci satır";
    expect(await d.setText(el, text, live())).toEqual({ ok: true, value: undefined });
    expect(s.calls).toEqual(['clear:c1', 'keys:c1']);
    expect(await d.readText(el)).toEqual({ ok: true, value: text });
    expect(await d.setText(el, '', live())).toEqual({ ok: true, value: undefined });
    expect(s.calls).toEqual(['clear:c1', 'keys:c1', 'clear:c1']);
  });

  it('a stale guard is refused before anything reaches the device (spec §7.5 "çit jetonu")', async () => {
    const s = new FakeSession();
    const d = await driver(s);
    const el = { backend: 'appium' as const, handle: 'b1', bounds: { x: 0, y: 0, w: 1, h: 1 } };
    expect(await d.tap(el, stale())).toMatchObject({ ok: false, error: { code: 'LEASE_STALE' } });
    expect(await d.setText(el, 'x', stale())).toMatchObject({ ok: false, error: { code: 'LEASE_STALE' } });
    const aborted = new AbortController(); aborted.abort();
    expect(await d.tap(el, { token: 't:1', signal: aborted.signal, isCurrent: () => true })).toMatchObject({ ok: false, error: { code: 'LEASE_STALE' } });
    expect(s.calls).toEqual([]);
  });

  it('a terminated session is SESSION_LOST; a failed connect is BACKEND_DOWN; the screenshot is PNG bytes', async () => {
    const s = new FakeSession();
    const d = await driver(s);
    expect(await d.screenshotPng()).toEqual({ ok: true, value: new Uint8Array([0x89, 0x50, 0x4e, 0x47]) });
    s.lost = true;
    expect(await d.pageSource()).toMatchObject({ ok: false, error: { code: 'SESSION_LOST' } });
    const down = new AppiumUiDriver(() => Promise.reject(new Error('connect ECONNREFUSED 127.0.0.1:4723')), 2_000);
    expect(await down.ensureSession('emulator-5554')).toMatchObject({ ok: false, error: { code: 'BACKEND_DOWN' } });
    expect(await down.pageSource()).toMatchObject({ ok: false, error: { code: 'BACKEND_DOWN' } });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/outbound/appium`
Expected: FAIL with `Cannot find module './appium-ui-driver.adapter'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/adapters/outbound/appium/appium-ui-driver.adapter.ts`:

```ts
// v2/services/phone/src/adapters/outbound/appium/appium-ui-driver.adapter.ts — UiDriver over WebdriverIO → Appium 3 +
// UiAutomator2 (spec §7.5, T7). The only file that imports webdriverio (contracts §3.9).
import { remote } from 'webdriverio';
import { err, ok, type Result } from '@jeeta/kernel';
import type { LeaseGuard, UiDriver, UiElementRef, UiError, UiSelector, UiSelectorChain } from '@jeeta/contracts';

/** W3C WebDriver element reference key. */
export const ELEMENT_KEY = 'element-6066-11e4-a52e-4f735466cecf';

/** The protocol commands the adapter uses (a webdriverio session satisfies it structurally). */
export interface WdioSessionLike {
  findElements(using: string, value: string): Promise<Array<Record<string, string>>>;
  elementClick(id: string): Promise<unknown>;
  elementClear(id: string): Promise<unknown>;
  elementSendKeys(id: string, text: string): Promise<unknown>;
  getElementText(id: string): Promise<string>;
  getElementRect(id: string): Promise<{ x: number; y: number; width: number; height: number }>;
  getPageSource(): Promise<string>;
  takeScreenshot(): Promise<string>;
  deleteSession(): Promise<unknown>;
}
export type WdioConnect = (serial: string) => Promise<WdioSessionLike>;

/** A UiAutomator2 session attached to the current screen (noReset, no app launched) — plan 05's proven capabilities. */
export function appiumConnector(opts: { url: string; systemPort: number }): WdioConnect {
  const url = new URL(opts.url);
  return async (serial) => remote({
    hostname: url.hostname, port: Number(url.port || '4723'), path: '/', logLevel: 'warn', connectionRetryCount: 0, connectionRetryTimeout: 15_000,
    capabilities: {
      platformName: 'Android', 'appium:automationName': 'UiAutomator2', 'appium:udid': serial, 'appium:noReset': true,
      'appium:newCommandTimeout': 600, 'appium:systemPort': opts.systemPort, 'appium:disableWindowAnimation': true,
    },
  });
}

const quote = (v: string): string => `"${v.replace(/\\/g, '\\\\').replace(/"/g, '\\"')}"`;
export function toLocator(s: UiSelector): { using: string; value: string } {
  switch (s.strategy) {
    case 'resource-id': return { using: 'id', value: s.value };
    case 'content-desc': return { using: 'accessibility id', value: s.value };
    case 'text': return { using: '-android uiautomator', value: `new UiSelector().text(${quote(s.value)})` };
    case 'structural': return { using: 'xpath', value: `/hierarchy${s.value.split('/').map((i) => `/*[${Number(i) + 1}]`).join('')}` };
  }
}

const uiErr = (code: UiError['code'], message: string): Result<never, UiError> => err({ code, message });
const isLost = (e: unknown): boolean => /session|terminated|not started|ECONNREFUSED|socket hang up|ECONNRESET/i.test(String((e as Error)?.message ?? e));
const fresh = (g: LeaseGuard): boolean => g.isCurrent() && !g.signal.aborted;

export class AppiumUiDriver implements UiDriver {
  readonly backend = 'appium' as const;
  private session: WdioSessionLike | null = null;
  private serial: string | null = null;

  constructor(private readonly connect: WdioConnect, private readonly stepTimeoutMs: number) {}

  private async call<T>(fn: (s: WdioSessionLike) => Promise<T>): Promise<Result<T, UiError>> {
    const s = this.session;
    if (s === null) return uiErr('BACKEND_DOWN', 'no Appium session');
    let timer: NodeJS.Timeout | undefined;
    try {
      const v = await Promise.race([fn(s), new Promise<never>((_r, reject) => { timer = setTimeout(() => reject(new Error('STEP_TIMEOUT')), this.stepTimeoutMs); })]);
      return ok(v);
    } catch (e) {
      if (String((e as Error)?.message) === 'STEP_TIMEOUT') return uiErr('TIMEOUT', 'Appium call timed out');
      if (isLost(e)) { this.session = null; return uiErr('SESSION_LOST', String((e as Error)?.message ?? e)); }
      return uiErr('IO', String((e as Error)?.message ?? e));
    } finally {
      if (timer) clearTimeout(timer);
    }
  }

  async ensureSession(serial: string): Promise<Result<void, UiError>> {
    if (this.session !== null && this.serial === serial) return ok(undefined);
    try {
      this.session = await this.connect(serial);
      this.serial = serial;
      return ok(undefined);
    } catch (e) {
      this.session = null;
      return uiErr('BACKEND_DOWN', String((e as Error)?.message ?? e));
    }
  }

  async endSession(): Promise<void> {
    const s = this.session;
    this.session = null;
    if (s) { try { await s.deleteSession(); } catch { /* a dead session is already gone */ } }
  }

  pageSource(): Promise<Result<string, UiError>> { return this.call((s) => s.getPageSource()); }

  async find(chain: UiSelectorChain, opts: { timeoutMs: number }): Promise<Result<UiElementRef, UiError>> {
    const deadline = Date.now() + opts.timeoutMs;
    for (;;) {
      for (const sel of chain) {
        const loc = toLocator(sel);
        const r = await this.call((s) => s.findElements(loc.using, loc.value));
        if (!r.ok) return r;
        if (r.value.length > 1) return uiErr('AMBIGUOUS', `${r.value.length} elements for ${sel.strategy}=${sel.value}`);
        const id = r.value[0]?.[ELEMENT_KEY];
        if (id !== undefined) {
          const rect = await this.call((s) => s.getElementRect(id));
          if (!rect.ok) return rect;
          return ok({ backend: 'appium', handle: id, bounds: { x: rect.value.x, y: rect.value.y, w: rect.value.width, h: rect.value.height } });
        }
      }
      if (Date.now() >= deadline) return uiErr('NOT_FOUND', chain.map((s) => `${s.strategy}=${s.value}`).join(' | '));
      await new Promise((r) => setTimeout(r, 250));
    }
  }

  async setText(el: UiElementRef, text: string, guard: LeaseGuard): Promise<Result<void, UiError>> {
    if (!fresh(guard)) return uiErr('LEASE_STALE', 'lease guard is not current');
    const cleared = await this.call((s) => s.elementClear(el.handle));
    if (!cleared.ok) return cleared;
    if (text === '') return ok(undefined);
    if (!fresh(guard)) return uiErr('LEASE_STALE', 'lease guard is not current');
    const sent = await this.call((s) => s.elementSendKeys(el.handle, text));
    return sent.ok ? ok(undefined) : sent;
  }

  readText(el: UiElementRef): Promise<Result<string, UiError>> { return this.call((s) => s.getElementText(el.handle)); }

  async tap(el: UiElementRef, guard: LeaseGuard): Promise<Result<void, UiError>> {
    if (!fresh(guard)) return uiErr('LEASE_STALE', 'lease guard is not current');
    const r = await this.call((s) => s.elementClick(el.handle));
    return r.ok ? ok(undefined) : r;
  }

  async screenshotPng(): Promise<Result<Uint8Array, UiError>> {
    const r = await this.call((s) => s.takeScreenshot());
    if (!r.ok) return r;
    const b = Buffer.from(r.value, 'base64');
    return ok(new Uint8Array(b.buffer, b.byteOffset, b.byteLength));
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/outbound/appium && pnpm exec tsc -b services/phone`
Expected: `Tests: 5 passed, 5 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/adapters/outbound/appium && git commit -m "feat(v2-phone): add the Appium UI driver over WebdriverIO with lease-fenced mutations"
```

### Task 16: The raw-adb UI driver (`uiautomator dump` + `input tap` + ADBKeyboard)

**Files:**
- Create: `v2/services/phone/src/adapters/outbound/adb/raw-adb-ui-driver.adapter.ts`
- Test: `v2/services/phone/src/adapters/outbound/adb/raw-adb-ui-driver.adapter.spec.ts`

**Interfaces:**
- Consumes: `AdbPort`, `AdbResult`, `LeaseGuard`, `UiDriver`, `UiElementRef`, `UiError`, `UiSelectorChain` from `@jeeta/contracts`; `parseUiDump`, `resolveChain`, `nodeAtPath`, `centreOf` (Task 2); `FakeAdb` (plan 05, `test/fakes/fake-adb.fake.ts`).
- Produces: `UI_DUMP_MARKER = 'UI hierchary dumped to'`, `BROADCAST_MARKER = 'Broadcast completed'`, `ANY_OUTPUT = /[\s\S]*/`, `ADB_KEYBOARD_IME = 'com.android.adbkeyboard/.AdbIME'`, `ADB_CLEAR_TEXT_ARGS`, `adbKeyboardTextArgs(text: string): string[]`, `extractHierarchy(out: string): string | null`, `uiErrorOf(r: { code: AdbErrorCode; message: string }): UiError`, `class RawAdbUiDriver implements UiDriver { constructor(deps: { adb: AdbPort; dumpTimeoutMs: number; callTimeoutMs: number; pollMs?: number }) }` (element `handle` = the node's structural path, `'0/2/1'`).

Spec §7.5 "Otomasyon yığını", fallback row: `uiautomator dump` + `input tap` + ADBKeyboard (`ADB_INPUT_B64`). Every call goes
through `AdbPort.execOut` with a raw argv (the first word a command, never text; adb escapes the rest — plan 05 C1). The
UI dump's marker is the literal Android prints (`UI hierchary dumped to`, with Android's own misspelling, contracts
§6.5(e) "Success markers"). `input tap` and the IME commands print nothing: like plan 05's `forceStop`, they run with
`ANY_OUTPUT` (the call reached the device and adb reported no error) and their effect is proven by the next read (the
flow's screen check, the manager's `settings get secure default_input_method` in Task 20). The text is typed as
ADBKeyboard's `ADB_INPUT_B64` broadcast of the UTF-8 bytes — the only raw path that types Turkish letters and emoji
exactly (`input text` is ASCII only, v1's limitation). Every mutating call checks the `LeaseGuard` before it reaches adb.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/adapters/outbound/adb/raw-adb-ui-driver.adapter.spec.ts`:

```ts
// v2/services/phone/src/adapters/outbound/adb/raw-adb-ui-driver.adapter.spec.ts — synthetic dumps only (spec §10.6).
import type { LeaseGuard } from '@jeeta/contracts';
import { FakeAdb } from '../../../../test/fakes/fake-adb.fake';
import { ADB_CLEAR_TEXT_ARGS, RawAdbUiDriver, adbKeyboardTextArgs, extractHierarchy } from './raw-adb-ui-driver.adapter';

const PKG = 'dev.jeeta.fixturechat';
const node = (index: number, attrs: string, children = ''): string =>
  `<node index="${index}" ${attrs} package="${PKG}"${children ? `>${children}</node>` : ' />'}`;
const XML = "<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><hierarchy rotation=\"0\">"
  + node(0, 'text="" resource-id="" class="android.widget.FrameLayout" content-desc="" bounds="[0,0][1080,2400]"',
    node(0, 'text="Merhaba" resource-id="dev.jeeta.fixturechat:id/compose" class="android.widget.EditText" content-desc="" bounds="[0,2200][900,2300]"')
    + node(1, 'text="" resource-id="dev.jeeta.fixturechat:id/send" class="android.widget.Button" content-desc="Send" bounds="[900,2200][1080,2300]"')
    + node(2, 'text="a" resource-id="dev.jeeta.fixturechat:id/row" class="android.widget.TextView" content-desc="" bounds="[0,0][10,10]"')
    + node(3, 'text="b" resource-id="dev.jeeta.fixturechat:id/row" class="android.widget.TextView" content-desc="" bounds="[0,10][10,20]"'))
  + '</hierarchy>';
const DUMP_OUT = `${XML}UI hierchary dumped to: /dev/tty\n`;
const live = (): LeaseGuard => ({ token: 't:1', signal: new AbortController().signal, isCurrent: () => true });
const stale = (): LeaseGuard => ({ token: 't:0', signal: new AbortController().signal, isCurrent: () => false });

function rig(answer: (args: readonly string[]) => string | { error: 'DEVICE_OFFLINE' | 'TIMEOUT' }) {
  const adb = new FakeAdb(answer);
  const ui = new RawAdbUiDriver({ adb, dumpTimeoutMs: 10_000, callTimeoutMs: 3_000, pollMs: 5 });
  return { adb, ui };
}
const broadcastOk = 'Broadcasting: Intent { act=ADB_INPUT_B64 flg=0x400000 }\nBroadcast completed: result=0\n';

describe('RawAdbUiDriver (spec §7.5 fallback: uiautomator dump + input tap + ADBKeyboard)', () => {
  it('reads the hierarchy out of the dump and needs the dump marker', async () => {
    expect(extractHierarchy(DUMP_OUT)).toBe(XML);
    expect(extractHierarchy('ERROR: could not get idle state.')).toBeNull();
    const { ui } = rig((a) => (a[0] === 'uiautomator' ? DUMP_OUT : ''));
    expect(await ui.ensureSession('emulator-5554')).toEqual({ ok: true, value: undefined });
    expect(await ui.pageSource()).toEqual({ ok: true, value: XML });
    const broken = rig((a) => (a[0] === 'uiautomator' ? 'ERROR: null root node returned by UiTestAutomationBridge.' : ''));
    expect(await broken.ui.ensureSession('emulator-5554')).toMatchObject({ ok: false, error: { code: 'BACKEND_DOWN' } });
  });

  it('finds through the chain: the handle is the structural path, AMBIGUOUS never guesses, NOT_FOUND after the timeout', async () => {
    const { ui } = rig(() => DUMP_OUT);
    await ui.ensureSession('emulator-5554');
    expect(await ui.find([{ strategy: 'resource-id', value: `${PKG}:id/nope` }, { strategy: 'content-desc', value: 'Send' }], { timeoutMs: 50 }))
      .toEqual({ ok: true, value: { backend: 'raw-adb', handle: '0/1', bounds: { x: 900, y: 2200, w: 180, h: 100 } } });
    expect(await ui.find([{ strategy: 'resource-id', value: `${PKG}:id/row` }], { timeoutMs: 50 })).toMatchObject({ ok: false, error: { code: 'AMBIGUOUS' } });
    expect(await ui.find([{ strategy: 'text', value: 'yok' }], { timeoutMs: 20 })).toMatchObject({ ok: false, error: { code: 'NOT_FOUND' } });
  });

  it('the text reaches ADBKeyboard as base64 of its UTF-8 bytes, argv unchanged (spec §7.5 "adb çağrıları")', async () => {
    const { adb, ui } = rig((a) => (a[0] === 'uiautomator' ? DUMP_OUT : a[0] === 'am' ? broadcastOk : ''));
    await ui.ensureSession('emulator-5554');
    const el = { backend: 'raw-adb' as const, handle: '0/0', bounds: { x: 0, y: 2200, w: 900, h: 100 } };
    const text = "Merhaba Ayşe; 'tırnak' $(id) & \"x\" \\y\nikinci satır 😀";
    expect(await ui.setText(el, text, live())).toEqual({ ok: true, value: undefined });
    const mutating = adb.calls.filter((c) => c.args[0] !== 'uiautomator');
    expect(mutating.map((c) => c.args)).toEqual([['input', 'tap', '450', '2250'], [...ADB_CLEAR_TEXT_ARGS], adbKeyboardTextArgs(text)]);
    expect(mutating.every((c) => c.guarded)).toBe(true);
    const b64 = adbKeyboardTextArgs(text)[6] ?? '';
    expect(Buffer.from(b64, 'base64').toString('utf8')).toBe(text);
    expect(await ui.readText(el)).toEqual({ ok: true, value: 'Merhaba' });
  });

  it('clearing types nothing; a stale or aborted guard is refused before adb is called', async () => {
    const { adb, ui } = rig((a) => (a[0] === 'uiautomator' ? DUMP_OUT : a[0] === 'am' ? broadcastOk : ''));
    await ui.ensureSession('emulator-5554');
    const el = { backend: 'raw-adb' as const, handle: '0/1', bounds: { x: 900, y: 2200, w: 180, h: 100 } };
    adb.calls.length = 0;
    expect(await ui.setText(el, '', live())).toEqual({ ok: true, value: undefined });
    expect(adb.calls.map((c) => c.args[0])).toEqual(['input', 'am']);
    adb.calls.length = 0;
    expect(await ui.tap(el, stale())).toMatchObject({ ok: false, error: { code: 'LEASE_STALE' } });
    const aborted = new AbortController(); aborted.abort();
    expect(await ui.setText(el, 'x', { token: 't:1', signal: aborted.signal, isCurrent: () => true })).toMatchObject({ ok: false, error: { code: 'LEASE_STALE' } });
    expect(adb.calls).toEqual([]);
  });

  it('maps adb failures to UiError codes; a screenshot that is not a PNG is IO', async () => {
    const offline = rig(() => ({ error: 'DEVICE_OFFLINE' }));
    expect(await offline.ui.ensureSession('emulator-5554')).toMatchObject({ ok: false, error: { code: 'BACKEND_DOWN' } });
    const { ui } = rig((a) => (a[0] === 'uiautomator' ? DUMP_OUT : a[0] === 'screencap' ? 'not a png' : { error: 'TIMEOUT' }));
    await ui.ensureSession('emulator-5554');
    expect(await ui.screenshotPng()).toMatchObject({ ok: false, error: { code: 'IO' } });
    expect(await ui.tap({ backend: 'raw-adb', handle: '0/1', bounds: { x: 0, y: 0, w: 2, h: 2 } }, live())).toMatchObject({ ok: false, error: { code: 'TIMEOUT' } });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/outbound/adb/raw-adb-ui-driver`
Expected: FAIL with `Cannot find module './raw-adb-ui-driver.adapter'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/adapters/outbound/adb/raw-adb-ui-driver.adapter.ts`:

```ts
// v2/services/phone/src/adapters/outbound/adb/raw-adb-ui-driver.adapter.ts — UiDriver over raw adb (spec §7.5 fallback:
// `uiautomator dump` + `input tap` + ADBKeyboard ADB_INPUT_B64). Used only while the UI backend manager (Task 20) is on
// raw-adb, after it force-stopped Appium's server packages (Android allows one UiAutomation client at a time).
import { err, ok, type Result } from '@jeeta/kernel';
import type { AdbErrorCode, AdbPort, LeaseGuard, UiDriver, UiElementRef, UiError, UiSelectorChain } from '@jeeta/contracts';
import { centreOf, nodeAtPath, parseUiDump, resolveChain } from '../../../domain/ui/ui-dump';

/** Android's own spelling (UiAutomator's DumpCommand prints "UI hierchary dumped to: <file>"). */
export const UI_DUMP_MARKER = 'UI hierchary dumped to';
/** `am broadcast` ends with "Broadcast completed: result=<n>". */
export const BROADCAST_MARKER = 'Broadcast completed';
/** For commands that print nothing (`input tap`, `ime …`): the effect is proven by the next read, as plan 05's forceStop. */
export const ANY_OUTPUT = /[\s\S]*/;
/** ADBKeyboard v2.4-dev (contracts §6.5(i)); enabled only on the raw-adb path (spec §7.5). */
export const ADB_KEYBOARD_IME = 'com.android.adbkeyboard/.AdbIME';
export const ADB_CLEAR_TEXT_ARGS = ['am', 'broadcast', '-a', 'ADB_CLEAR_TEXT'] as const;
/** The text travels as base64 of its UTF-8 bytes in ONE argv element: no character of it reaches a shell unencoded. */
export function adbKeyboardTextArgs(text: string): string[] {
  return ['am', 'broadcast', '-a', 'ADB_INPUT_B64', '--es', 'msg', Buffer.from(text, 'utf8').toString('base64')];
}

/** The `<?xml … </hierarchy>` part of `uiautomator dump /dev/tty` (the marker line follows it). */
export function extractHierarchy(out: string): string | null {
  const xml = out.indexOf('<?xml');
  const start = xml >= 0 ? xml : out.indexOf('<hierarchy');
  const end = out.lastIndexOf('</hierarchy>');
  if (start < 0 || end < start) return null;
  return out.slice(start, end + '</hierarchy>'.length);
}

export function uiErrorOf(r: { code: AdbErrorCode; message: string }): UiError {
  switch (r.code) {
    case 'LEASE_STALE': case 'ABORTED': return { code: 'LEASE_STALE', message: r.message };
    case 'TIMEOUT': return { code: 'TIMEOUT', message: r.message };
    case 'SERVER_UNREACHABLE': case 'DEVICE_NOT_FOUND': case 'DEVICE_OFFLINE': case 'DEVICE_UNAUTHORIZED': case 'NO_PERMISSIONS':
      return { code: 'BACKEND_DOWN', message: `${r.code}: ${r.message}` };
    case 'MARKER_MISSING': case 'SPAWN_FAILED': return { code: 'IO', message: `${r.code}: ${r.message}` };
  }
}

const PNG_SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
const fresh = (g: LeaseGuard): boolean => g.isCurrent() && !g.signal.aborted;
const stale = (): Result<never, UiError> => err({ code: 'LEASE_STALE', message: 'lease guard is not current' });

export class RawAdbUiDriver implements UiDriver {
  readonly backend = 'raw-adb' as const;
  private serial: string | null = null;
  private readonly pollMs: number;

  constructor(private readonly deps: { adb: AdbPort; dumpTimeoutMs: number; callTimeoutMs: number; pollMs?: number }) {
    this.pollMs = deps.pollMs ?? 500;
  }

  async ensureSession(serial: string): Promise<Result<void, UiError>> {
    this.serial = serial;
    const r = await this.pageSource();
    if (r.ok) return ok(undefined);
    this.serial = null;
    return err({ code: 'BACKEND_DOWN', message: r.error.message });
  }

  endSession(): Promise<void> {
    this.serial = null;
    return Promise.resolve();
  }

  async pageSource(): Promise<Result<string, UiError>> {
    const serial = this.serial;
    if (serial === null) return err({ code: 'BACKEND_DOWN', message: 'no raw-adb session' });
    const r = await this.deps.adb.execOut({ serial, args: ['uiautomator', 'dump', '/dev/tty'], timeoutMs: this.deps.dumpTimeoutMs, successMarker: UI_DUMP_MARKER }, null);
    if (!r.ok) return err(uiErrorOf(r));
    const xml = extractHierarchy(r.text);
    return xml === null ? err({ code: 'IO', message: 'uiautomator dump without a hierarchy' }) : ok(xml);
  }

  async find(chain: UiSelectorChain, opts: { timeoutMs: number }): Promise<Result<UiElementRef, UiError>> {
    const deadline = Date.now() + opts.timeoutMs;
    for (;;) {
      const src = await this.pageSource();
      if (!src.ok) return src;
      const tree = parseUiDump(src.value);
      if (tree === null) return err({ code: 'IO', message: 'unparsable UI dump' });
      const hit = resolveChain(tree, chain);
      if (hit.kind === 'AMBIGUOUS') return err({ code: 'AMBIGUOUS', message: `${hit.count} nodes match` });
      if (hit.kind === 'found') {
        if (hit.node.bounds === null) return err({ code: 'IO', message: `node ${hit.node.path} has no bounds` });
        return ok({ backend: 'raw-adb', handle: hit.node.path, bounds: hit.node.bounds });
      }
      if (Date.now() >= deadline) return err({ code: 'NOT_FOUND', message: chain.map((s) => `${s.strategy}=${s.value}`).join(' | ') });
      await new Promise((resolve) => setTimeout(resolve, this.pollMs));
    }
  }

  async tap(el: UiElementRef, guard: LeaseGuard): Promise<Result<void, UiError>> {
    if (!fresh(guard)) return stale();
    const serial = this.serial;
    if (serial === null) return err({ code: 'BACKEND_DOWN', message: 'no raw-adb session' });
    const c = centreOf(el.bounds);
    const r = await this.deps.adb.execOut({ serial, args: ['input', 'tap', String(c.x), String(c.y)], timeoutMs: this.deps.callTimeoutMs, successMarker: ANY_OUTPUT }, guard);
    return r.ok ? ok(undefined) : err(uiErrorOf(r));
  }

  /** Focus by a tap, clear with ADB_CLEAR_TEXT, then type with ADB_INPUT_B64 (ADBKeyboard must be the current IME:
   *  the UI backend manager selects it when it switches to raw-adb, Task 20). '' only clears. */
  async setText(el: UiElementRef, text: string, guard: LeaseGuard): Promise<Result<void, UiError>> {
    if (!fresh(guard)) return stale();
    const serial = this.serial;
    if (serial === null) return err({ code: 'BACKEND_DOWN', message: 'no raw-adb session' });
    const focused = await this.tap(el, guard);
    if (!focused.ok) return focused;
    const cleared = await this.deps.adb.execOut({ serial, args: [...ADB_CLEAR_TEXT_ARGS], timeoutMs: this.deps.callTimeoutMs, successMarker: BROADCAST_MARKER }, guard);
    if (!cleared.ok) return err(uiErrorOf(cleared));
    if (text === '') return ok(undefined);
    if (!fresh(guard)) return stale();
    const typed = await this.deps.adb.execOut({ serial, args: adbKeyboardTextArgs(text), timeoutMs: this.deps.callTimeoutMs, successMarker: BROADCAST_MARKER }, guard);
    return typed.ok ? ok(undefined) : err(uiErrorOf(typed));
  }

  async readText(el: UiElementRef): Promise<Result<string, UiError>> {
    const src = await this.pageSource();
    if (!src.ok) return src;
    const tree = parseUiDump(src.value);
    const node = tree === null ? null : nodeAtPath(tree, el.handle);
    return node === null ? err({ code: 'NOT_FOUND', message: `no node at ${el.handle}` }) : ok(node.text);
  }

  async screenshotPng(): Promise<Result<Uint8Array, UiError>> {
    const serial = this.serial;
    if (serial === null) return err({ code: 'BACKEND_DOWN', message: 'no raw-adb session' });
    const r = await this.deps.adb.execOut({ serial, args: ['screencap', '-p'], timeoutMs: this.deps.dumpTimeoutMs, successMarker: null }, null);
    if (!r.ok) return err(uiErrorOf(r));
    const png = PNG_SIGNATURE.every((b, i) => r.stdout[i] === b);
    return png ? ok(r.stdout) : err({ code: 'IO', message: 'screencap output is not a PNG' });
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/outbound/adb/raw-adb-ui-driver && pnpm exec tsc -b services/phone`
Expected: `Tests: 5 passed, 5 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/adapters/outbound/adb/raw-adb-ui-driver.adapter.ts v2/services/phone/src/adapters/outbound/adb/raw-adb-ui-driver.adapter.spec.ts \
  && git commit -m "feat(v2-phone): add the raw-adb UI driver with ADBKeyboard base64 text entry"
```

### Task 17: The notification source adapter and the single Send-tap file

**Files:**
- Create: `v2/services/phone/src/adapters/outbound/adb/dumpsys-notification-source.adapter.ts`
- Create: `v2/services/phone/src/domain/apps/dev.jeeta.fixturechat/selectors.ts`
- Create: `v2/services/phone/src/adapters/outbound/apps/send-tap.ts`
- Test: `v2/services/phone/src/adapters/outbound/adb/dumpsys-notification-source.adapter.spec.ts`, `v2/services/phone/src/adapters/outbound/apps/send-tap.spec.ts`

**Interfaces:**
- Consumes: `NotificationSource`, `NotificationPollResult`, `NotificationRecord`, `AdbPort`, `UiDriver`, `LeaseGuard`, `UiSelectorChain` from `@jeeta/contracts`; `Clock`, `FakeClock` from `@jeeta/kernel`; `NOTIFICATION_DUMP_MARKER` (plan 05, `domain/notifications/markers.ts`); `parseNotificationDump` (Task 6); `SendTapPort` (Task 10); `FakeAdb` (plan 05).
- Produces: `notificationDumpArgs(family: string): string[]`; `class DumpsysNotificationSource implements NotificationSource { constructor(deps: { adb: AdbPort; clock: Clock }) }`; `FIXTURE_PACKAGE = 'dev.jeeta.fixturechat'`, `SEND_BUTTON_FIXTURECHAT: UiSelectorChain`; `class SendTap implements SendTapPort`.

Spec §7.5 "Gelen mesaj": the notification dump is read once a second, one call per package family, without the
lease and without UiAutomation; the package filter behaves like a substring match, so one family's dump may contain
another family's records and every record is kept once, by key; a dump without its list header is a failure
("okunamadı"), never "no messages". Spec §13.2 rule 8 and plan 01c X10: one file taps Send; a driver's Send selector is a
`SEND_BUTTON_…` constant in `src/domain/apps/<package>/selectors.ts`, referenced only by `send-tap.ts`. Plan 11 registers
exactly one button — the fixture messaging app's (`dev.jeeta.fixturechat`, Task 41), which is installed only on the CI
emulator; plans 12 and 13 add the Instagram and WhatsApp buttons in the same table.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/adapters/outbound/adb/dumpsys-notification-source.adapter.spec.ts`:

```ts
// v2/services/phone/src/adapters/outbound/adb/dumpsys-notification-source.adapter.spec.ts — synthetic dumps (spec §10.6).
import { FakeClock } from '@jeeta/kernel';
import { FakeAdb } from '../../../../test/fakes/fake-adb.fake';
import { DumpsysNotificationSource, notificationDumpArgs } from './dumpsys-notification-source.adapter';

const record = (pkg: string, id: number, text: string): string[] => [
  `    NotificationRecord(0x0a1b2c3${id}: pkg=${pkg} user=UserHandle{0} id=${id} tag=t${id} importance=4 key=0|${pkg}|${id}|t${id}|10123: Notification(channel=msgs))`,
  '      flags=0x8',
  '      extras={',
  `                android.text=String (${text})`,
  '      }',
];
const dump = (...records: string[][]): string =>
  ["Current Notification Manager state (filtered to 'x'):", '  Notification List:', ...records.flat(), '  '].join('\n');

describe('DumpsysNotificationSource (spec §7.5 "Gelen mesaj")', () => {
  it('one read-only exec-out per family, records kept once by key (the filter is a substring match)', async () => {
    const adb = new FakeAdb((a) => (a[4] === 'com.whatsapp'
      ? dump(record('com.whatsapp', 1, 'bir'), record('com.whatsapp.w4b', 2, 'iki'))
      : dump(record('com.whatsapp.w4b', 2, 'iki'), record('com.instagram.android', 3, 'üç'))));
    const src = new DumpsysNotificationSource({ adb, clock: new FakeClock('2026-10-02T10:00:00.000Z') });
    const r = await src.poll('emulator-5554', ['com.whatsapp', 'com.instagram'], 800);
    expect(adb.calls.map((c) => [c.args, c.guarded])).toEqual([[notificationDumpArgs('com.whatsapp'), false], [notificationDumpArgs('com.instagram'), false]]);
    expect(r.ok && r.records.map((x) => [x.packageName, x.text])).toEqual([['com.whatsapp', 'bir'], ['com.whatsapp.w4b', 'iki'], ['com.instagram.android', 'üç']]);
  });

  it('a dump without its header is "unreadable" (MARKER_MISSING), never an empty list', async () => {
    const adb = new FakeAdb(() => "Error: Can't find service: notification");
    const r = await new DumpsysNotificationSource({ adb, clock: new FakeClock('2026-10-02T10:00:00.000Z') }).poll('emulator-5554', ['com.whatsapp'], 800);
    expect(r).toMatchObject({ ok: false, code: 'MARKER_MISSING' });
  });

  it('an offline device is DEVICE_UNAVAILABLE, a slow one TIMEOUT', async () => {
    const clock = new FakeClock('2026-10-02T10:00:00.000Z');
    const offline = new DumpsysNotificationSource({ adb: new FakeAdb(() => ({ error: 'DEVICE_OFFLINE' })), clock });
    expect(await offline.poll('emulator-5554', ['com.whatsapp'], 800)).toMatchObject({ ok: false, code: 'DEVICE_UNAVAILABLE' });
    const slow = new DumpsysNotificationSource({ adb: new FakeAdb(() => ({ error: 'TIMEOUT' })), clock });
    expect(await slow.poll('emulator-5554', ['com.whatsapp'], 800)).toMatchObject({ ok: false, code: 'TIMEOUT' });
  });
});
```

`v2/services/phone/src/adapters/outbound/apps/send-tap.spec.ts`:

```ts
// v2/services/phone/src/adapters/outbound/apps/send-tap.spec.ts
import { err, ok, type Result } from '@jeeta/kernel';
import type { LeaseGuard, UiDriver, UiElementRef, UiError, UiSelectorChain } from '@jeeta/contracts';
import { SendTap } from './send-tap';

class OneButton implements UiDriver {
  readonly backend = 'appium' as const;
  readonly taps: string[] = [];
  readonly asked: UiSelectorChain[] = [];
  ensureSession(): Promise<Result<void, UiError>> { return Promise.resolve(ok(undefined)); }
  endSession(): Promise<void> { return Promise.resolve(); }
  pageSource(): Promise<Result<string, UiError>> { return Promise.resolve(ok('<hierarchy/>')); }
  find(chain: UiSelectorChain): Promise<Result<UiElementRef, UiError>> {
    this.asked.push(chain);
    return Promise.resolve(chain.some((s) => s.value === 'dev.jeeta.fixturechat:id/send')
      ? ok({ backend: 'appium', handle: 'send-1', bounds: { x: 0, y: 0, w: 1, h: 1 } }) : err({ code: 'NOT_FOUND', message: 'none' }));
  }
  setText(): Promise<Result<void, UiError>> { return Promise.resolve(ok(undefined)); }
  readText(): Promise<Result<string, UiError>> { return Promise.resolve(ok('')); }
  tap(el: UiElementRef, guard: LeaseGuard): Promise<Result<void, UiError>> {
    if (!guard.isCurrent()) return Promise.resolve(err({ code: 'LEASE_STALE', message: 'stale' }));
    this.taps.push(el.handle);
    return Promise.resolve(ok(undefined));
  }
  screenshotPng(): Promise<Result<Uint8Array, UiError>> { return Promise.resolve(ok(new Uint8Array())); }
}
const guard = (current: boolean): LeaseGuard => ({ token: 'b:1', signal: new AbortController().signal, isCurrent: () => current });

describe('SendTap — the one file that taps Send (spec §13.2 rule 8)', () => {
  it('taps the registered Send button of the target package', async () => {
    const ui = new OneButton();
    expect(await new SendTap().tapSend({ targetPackage: 'dev.jeeta.fixturechat', ui, guard: guard(true), timeoutMs: 100 })).toEqual({ ok: true, value: undefined });
    expect(ui.taps).toEqual(['send-1']);
  });

  it('a package without a registered button taps nothing; a stale guard taps nothing', async () => {
    const ui = new OneButton();
    expect(await new SendTap().tapSend({ targetPackage: 'com.whatsapp.w4b', ui, guard: guard(true), timeoutMs: 100 })).toMatchObject({ ok: false, error: { code: 'NOT_FOUND' } });
    expect(await new SendTap().tapSend({ targetPackage: 'dev.jeeta.fixturechat', ui, guard: guard(false), timeoutMs: 100 })).toMatchObject({ ok: false, error: { code: 'LEASE_STALE' } });
    expect(ui.taps).toEqual([]);
    expect(ui.asked).toEqual([]);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/outbound/adb/dumpsys-notification-source src/adapters/outbound/apps`
Expected: FAIL with `Cannot find module './dumpsys-notification-source.adapter'` and `Cannot find module './send-tap'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/adapters/outbound/adb/dumpsys-notification-source.adapter.ts`:

```ts
// v2/services/phone/src/adapters/outbound/adb/dumpsys-notification-source.adapter.ts — NotificationSource over
// `dumpsys notification --noredact p <family>` (spec §7.5, T8): read-only, no lease, no UiAutomation.
import type { Clock } from '@jeeta/kernel';
import type { AdbPort, NotificationPollResult, NotificationRecord, NotificationSource } from '@jeeta/contracts';
import { NOTIFICATION_DUMP_MARKER } from '../../../domain/notifications/markers';
import { parseNotificationDump } from '../../../domain/notifications/parse-dumpsys';

export const notificationDumpArgs = (family: string): string[] => ['dumpsys', 'notification', '--noredact', 'p', family];

export class DumpsysNotificationSource implements NotificationSource {
  constructor(private readonly deps: { adb: AdbPort; clock: Clock }) {}

  async poll(serial: string, packages: readonly string[], timeoutMs: number): Promise<NotificationPollResult> {
    const started = this.deps.clock.monotonicMs();
    const elapsed = (): number => this.deps.clock.monotonicMs() - started;
    const byKey = new Map<string, NotificationRecord>();
    for (const family of packages) {
      const left = timeoutMs - elapsed();
      if (left <= 0) return { ok: false, code: 'TIMEOUT', message: `poll budget of ${timeoutMs} ms spent before ${family}`, durationMs: elapsed() };
      const r = await this.deps.adb.execOut({ serial, args: notificationDumpArgs(family), timeoutMs: left, successMarker: NOTIFICATION_DUMP_MARKER }, null);
      if (!r.ok) {
        const code = r.code === 'MARKER_MISSING' ? 'MARKER_MISSING' : r.code === 'TIMEOUT' ? 'TIMEOUT' : 'DEVICE_UNAVAILABLE';
        return { ok: false, code, message: `${family}: ${r.code} ${r.message}`, durationMs: elapsed() };
      }
      const records = parseNotificationDump(r.text, this.deps.clock.wallNow().getTime());
      if (records === null) return { ok: false, code: 'PARSE_FAILED', message: `${family}: unparsable dump`, durationMs: elapsed() };
      for (const rec of records) if (!byKey.has(rec.key)) byKey.set(rec.key, rec);
    }
    return { ok: true, records: [...byKey.values()], durationMs: elapsed() };
  }
}
```

`v2/services/phone/src/domain/apps/dev.jeeta.fixturechat/selectors.ts`:

```ts
// v2/services/phone/src/domain/apps/dev.jeeta.fixturechat/selectors.ts — the fixture messaging app of the emulator lane
// (Task 41; built from v2/services/phone/test/fixture-app/, never installed on the owner's phone). Its Send selector is
// referenced only by src/adapters/outbound/apps/send-tap.ts (plan 01c X10).
import type { UiSelectorChain } from '@jeeta/contracts';

export const FIXTURE_PACKAGE = 'dev.jeeta.fixturechat';
export const SEND_BUTTON_FIXTURECHAT: UiSelectorChain = [
  { strategy: 'resource-id', value: 'dev.jeeta.fixturechat:id/send' },
  { strategy: 'content-desc', value: 'Send' },
];
```

`v2/services/phone/src/adapters/outbound/apps/send-tap.ts`:

```ts
// v2/services/phone/src/adapters/outbound/apps/send-tap.ts — the ONLY code path that taps Send (spec §13.2 rule 8).
import { err, type Result } from '@jeeta/kernel';
import type { LeaseGuard, UiDriver, UiError, UiSelectorChain } from '@jeeta/contracts';
import type { SendTapPort } from '../../../application/ports/send-tap.port';
import { FIXTURE_PACKAGE, SEND_BUTTON_FIXTURECHAT } from '../../../domain/apps/dev.jeeta.fixturechat/selectors';

/** Package → its Send button. Plans 12 and 13 add the BUSINESS and PROBE apps here (probe-send taps the probe app's). */
const SEND_BUTTONS: Readonly<Record<string, UiSelectorChain>> = {
  [FIXTURE_PACKAGE]: SEND_BUTTON_FIXTURECHAT,
};

export class SendTap implements SendTapPort {
  async tapSend(input: { targetPackage: string; ui: UiDriver; guard: LeaseGuard; timeoutMs: number }): Promise<Result<void, UiError>> {
    const chain = SEND_BUTTONS[input.targetPackage];
    if (chain === undefined) return err({ code: 'NOT_FOUND', message: `no Send button registered for ${input.targetPackage}` });
    if (!input.guard.isCurrent() || input.guard.signal.aborted) return err({ code: 'LEASE_STALE', message: 'lease guard is not current' });
    const button = await input.ui.find(chain, { timeoutMs: input.timeoutMs });
    if (!button.ok) return button;
    return input.ui.tap(button.value, input.guard);
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/outbound/adb/dumpsys-notification-source src/adapters/outbound/apps && pnpm exec tsc -b services/phone`
Expected: `Tests: 5 passed, 5 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/adapters/outbound/adb/dumpsys-notification-source.adapter.ts v2/services/phone/src/adapters/outbound/adb/dumpsys-notification-source.adapter.spec.ts \
  v2/services/phone/src/domain/apps/dev.jeeta.fixturechat v2/services/phone/src/adapters/outbound/apps \
  && git commit -m "feat(v2-phone): read notifications per package family and tap Send from one file"
```

### Task 18: Ingesting observations into the ledger (`IngestObservations`)

**Files:**
- Create: `v2/services/phone/src/application/observations/ingest-observations.ts`
- Test: `v2/services/phone/src/application/observations/ingest-observations.spec.ts`

**Interfaces:**
- Consumes: `PhoneCore` (Task 10); `matchObservation`, `LedgerWindowRow`, `ObservedCandidate` (Task 4); `normalizeObservedText`, `dayMinuteOf`, `comparePos`, `ScreenPos` (Task 4); `decideNewObservation` (Task 9); `probeTokenIn` (Task 9); `inboundChannelMode` (Task 7); `IntentRepository.consumeProbeToken`, `ThreadTombstoneRepository.find`, `ThreadRepository.{findByKey, insert, update, advanceWatermark}`, `ObservedMessageRepository.{afterAnchor, insert, touch, transition}` (Task 10); `makeEvent`, `PHONE_LIMITS`, `ChannelInboundEnvelope`, `HopMark` from `@jeeta/contracts`; test: `memoryWorld`, row builders (Task 11), `RingThreadKeyHasher` (Task 14).
- Produces: `interface ObservedMessageInput { direction: 'INBOUND' | 'OUTBOUND'; kind: ObservationKind; media: MediaMarker | null; targetText: string | null; text: string; textTruncated: boolean; timeMs: number | null; day: string | null; minute: string | null; ordinalInMinute: number | null; senderLabel: string | null; notificationKey: string | null; notifPostedAt: Date | null }`; `interface ThreadKeyInfo { conversationKey: string; keySource: ThreadKeySource; identity: ContactAddress | null; title: string | null; isGroup: boolean; isMessageRequest: boolean }`; `interface IngestInput { account: AppAccountRecord; key: ThreadKeyInfo; source: 'NOTIFICATION' | 'THREAD_READ'; messages: ReadonlyArray<ObservedMessageInput>; backlogBefore: Date | null; timeZone: string }`; `interface IngestResult { threadId: string | null; forwarded: string[]; echoes: string[]; echoPending: string[]; confirmedOwn: string[]; logged: number; matched: number; notNew: number; targetUpdates: number; identityUpgraded: boolean }`; `type IngestCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'accounts' | 'threads' | 'tombstones' | 'observations' | 'intents' | 'hasher' | 'hops'>`; `interface IngestDeps { automationModeOf(account: AppAccountRecord): Promise<AutomationMode> }`; `class IngestObservations { constructor(core: IngestCore, deps: IngestDeps); execute(input: IngestInput): Promise<IngestResult>; probeMarkerMissing1h(appAccountId: string): number }` (serialised per app account).

Spec §7.5 "Gelen mesaj", "Gözlem türü", "Grup konuşmaları", "Gözlem defteri ve eşleştirme", "Prob turunu tanıma" and the
echo paragraph; contracts §6.5(e) "Inbound", "Probe recognition", "Echo". One use case for both sources: the
notification reader (Task 23) and every thread read (reconciliation, the flow's `READ_THREAD`/`FINAL_READ`, Tasks 21, 24)
hand it the messages of one thread, oldest first; every candidate is matched against the ledger window after the
thread's anchor, so a re-poll or a re-read of the same physical message never makes a second row (law L4). Every new
candidate becomes a row — even an EDIT, a DELETE or a group message (as `LOGGED`) — so the next poll matches it.

Four decisions of this plan, each pinned by a test below:

- **Backlog (`FIRST_SYNC`).** A new inbound row is `FIRST_SYNC` when its thread had never been synced
  (`threads.firstSyncedAt` null) and the message is backlog: every bubble of a screen read, or a notification message
  older than `backlogBefore` (the reader's first poll of the account in this process, reset by a reinstall or
  re-login, Task 23). A brand-new customer who writes while the reader runs is not backlog (spec §7.5 compares the rule
  to e-mail's first-run rule, which suppresses only the first drain's backlog); a message that arrived while the
  service was down is (the conservative side: a human answers it). The batch then sets `firstSyncedAt`.
- **Tombstone (spec §10.4 "Silinen geri gelmemelidir").** A thread created where `thread_tombstones` holds the HMAC of
  its key starts from the tombstone's watermark; while the tombstone exists, a notification message timed at or before
  the erasure (`createdAt`) and a screen bubble at or before the tombstone's minute are dropped without a row. A later
  message is a new contact.
- **Watermark.** Only a screen read moves it (the newest matched or new bubble, monotonic); a notification row stores
  the device-local day and minute of its exact time so a later screen read matches it (±1 minute, Task 4).
- **Serialisation.** Calls for one app account run one after another inside this use case, so the 1 Hz reader and a
  reconciliation job never write the same thread at once.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/observations/ingest-observations.spec.ts`:

```ts
// v2/services/phone/src/application/observations/ingest-observations.spec.ts — synthetic data only (spec §10.6).
import type { AutomationMode, ChannelInboundEnvelope, HopMark } from '@jeeta/contracts';
import { memoryWorld } from '../../../test/support/memory-world';
import { accountRow, deviceRow, intentRow, observationRow, threadRow } from '../../../test/support/rows';
import { RingThreadKeyHasher } from '../../adapters/outbound/crypto/thread-key-hasher.adapter';
import { IngestObservations, type IngestInput, type ObservedMessageInput, type ThreadKeyInfo } from './ingest-observations';

const RUN = '01900000-0000-7000-8000-00000000abcd';
const TOKEN = `PRB:${RUN}.transport.0123456789abcdef`;
const CUSTOMER = { kind: 'PHONE_E164' as const, value: '+905000000001' };
const PROBE = { kind: 'PHONE_E164' as const, value: '+905000000099' };

function setup(mode: AutomationMode = 'AUTO') {
  const w = memoryWorld();
  const hops: HopMark[] = [];
  const hasher = new RingThreadKeyHasher(`pk1:${Buffer.alloc(32, 7).toString('base64')}`);
  const core = { ...w, hasher, hops: { publishHop: (m: HopMark): void => { hops.push(m); } } };
  const device = deviceRow();
  const probe = accountRow(device.id, { role: 'PROBE', packageName: 'com.whatsapp', identityValue: PROBE.value });
  const business = accountRow(device.id, { probeCounterpartId: probe.id });
  w.accounts.rows.push(business, probe);
  const ingest = new IngestObservations(core, { automationModeOf: () => Promise.resolve(mode) });
  return { w, hops, hasher, business, probe, ingest };
}
const note = (text: string, iso: string, over: Partial<ObservedMessageInput> = {}): ObservedMessageInput => ({
  direction: 'INBOUND', kind: 'TEXT', media: null, targetText: null, text, textTruncated: false, timeMs: Date.parse(iso),
  day: null, minute: null, ordinalInMinute: null, senderLabel: null, notificationKey: '0|com.whatsapp.w4b|7|t|1', notifPostedAt: new Date(iso), ...over,
});
const bubble = (text: string, minute: string, ordinal: number, over: Partial<ObservedMessageInput> = {}): ObservedMessageInput =>
  note(text, '2026-10-02T10:00:00.000Z', { timeMs: null, notifPostedAt: null, notificationKey: null, day: '2026-10-02', minute, ordinalInMinute: ordinal, ...over });
const key = (over: Partial<ThreadKeyInfo> = {}): ThreadKeyInfo => ({
  conversationKey: 'th-905000000001', keySource: 'NOTIFICATION_SHORTCUT', identity: CUSTOMER, title: 'Kaya', isGroup: false, isMessageRequest: false, ...over,
});
const make = (s: ReturnType<typeof setup>, messages: ObservedMessageInput[], over: Partial<IngestInput> = {}): IngestInput => ({
  account: s.business, key: key(), source: 'NOTIFICATION', messages, backlogBefore: new Date('2026-10-02T09:00:00.000Z'), timeZone: 'Europe/Istanbul', ...over,
});

describe('IngestObservations (spec §7.5 "Gelen mesaj", "Gözlem defteri ve eşleştirme")', () => {
  it('forwards a new message once under obs:<id>; a re-poll of the same record forwards nothing (law L4)', async () => {
    const s = setup();
    const first = await s.ingest.execute(make(s, [note('Merhaba', '2026-10-02T10:00:01.000Z')]));
    expect(first.forwarded).toHaveLength(1);
    const events = s.w.events.ofType('phone.im-inbound-observed');
    expect(events).toHaveLength(1);
    expect(events[0]?.data).toMatchObject({
      direction: 'INBOUND', externalMessageId: `obs:${first.forwarded[0] ?? ''}`, counterparty: CUSTOMER, text: 'Merhaba',
      automation: { state: 'allowed' }, channelMode: 'AUTO', probe: null, phone: { threadKey: 'th-905000000001' },
      ledgerRef: { kind: 'observed_message', id: first.forwarded[0] }, account: { id: s.business.id, kind: 'WHATSAPP', transport: 'phone', role: 'BUSINESS' },
    });
    expect(s.hops.map((h) => [h.hop, h.sourceAt])).toEqual([['phone.im-inbound-observed', '2026-10-02T10:00:01.000Z']]);
    const again = await s.ingest.execute(make(s, [note('Merhaba', '2026-10-02T10:00:01.000Z')]));
    expect(again).toMatchObject({ forwarded: [], matched: 1 });
    expect(s.w.events.ofType('phone.im-inbound-observed')).toHaveLength(1);
  });

  it('two identical "Merhaba" with different exact times are two messages; a screen read later matches both', async () => {
    const s = setup();
    const r = await s.ingest.execute(make(s, [note('Merhaba', '2026-10-02T10:00:01.000Z'), note('Merhaba', '2026-10-02T10:00:40.000Z')]));
    expect(r.forwarded).toHaveLength(2);
    const read = await s.ingest.execute(make(s, [bubble('Merhaba', '13:00', 0), bubble('Merhaba', '13:00', 1)], { source: 'THREAD_READ', backlogBefore: null }));
    expect(read).toMatchObject({ forwarded: [], matched: 2 });
    expect((await s.w.threads.findByKey(s.w.tenantId, s.business.id, 'th-905000000001'))?.watermark).toMatchObject({ day: '2026-10-02', minute: '13:00', ordinal: 1 });
  });

  it('backlog of a never-synced thread is FIRST_SYNC; a message after the reader started is not', async () => {
    const s = setup();
    const r = await s.ingest.execute(make(s, [note('eski', '2026-10-02T08:30:00.000Z'), note('yeni', '2026-10-02T09:30:00.000Z')]));
    expect(r.forwarded).toHaveLength(2);
    expect(s.w.events.ofType('phone.im-inbound-observed').map((e) => (e.data as ChannelInboundEnvelope).automation)).toEqual([{ state: 'suppressed', code: 'FIRST_SYNC' }, { state: 'allowed' }]);
    const screen = setup();
    await screen.ingest.execute(make(screen, [bubble('dünkü', '09:00', 0)], { source: 'THREAD_READ', backlogBefore: null }));
    expect((screen.w.events.ofType('phone.im-inbound-observed')[0]?.data as ChannelInboundEnvelope | undefined)?.automation).toEqual({ state: 'suppressed', code: 'FIRST_SYNC' });
  });

  it('an outbound bubble matching our EXPECTED row is confirmed, an unmatched one is a foreign ECHO, inside 10 s of our TAP_INTENDED it waits', async () => {
    const s = setup();
    const th = threadRow(s.business.id, { conversationKey: 'th-905000000001', identityValue: CUSTOMER.value });
    await s.w.threads.insert(null as never, th);
    const own = observationRow(s.business.id, th.id, {
      direction: 'OUTBOUND', state: 'EXPECTED', text: 'Siparişiniz yolda', textNorm: 'Siparişiniz yolda', firstSource: 'SEND', intentId: '01900000-0000-7000-8000-0000000000f1',
      forwardedAt: null, nextRepublishAt: null, createdAt: new Date(s.w.clock.wallNow().getTime() - 5_000),
    });
    await s.w.observations.insert(null as never, own);
    const r = await s.ingest.execute(make(s, [bubble('Siparişiniz yolda', '13:00', 0, { direction: 'OUTBOUND' }), bubble('Ben yazdım', '13:00', 1, { direction: 'OUTBOUND' })], { source: 'THREAD_READ', backlogBefore: null }));
    expect(r.confirmedOwn).toEqual([own.id]);
    expect(r.echoPending).toHaveLength(1);
    expect(s.w.events.ofType('phone.im-echo-observed')).toHaveLength(0);
    await s.w.clock.advance(20_000);
    const later = await s.ingest.execute(make(s, [bubble('Telefondan yazdım', '13:01', 0, { direction: 'OUTBOUND' })], { source: 'THREAD_READ', backlogBefore: null }));
    expect(later.echoes).toHaveLength(1);
    expect(s.w.events.ofType('phone.im-echo-observed')[0]?.data).toMatchObject({ direction: 'ECHO', counterparty: CUSTOMER, text: 'Telefondan yazdım' });
  });

  it('an erased thread\'s old bubbles never come back; a later message is new (spec §10.4)', async () => {
    const s = setup();
    const r = await s.ingest.execute(make(s, [note('Merhaba', '2026-10-02T10:00:01.000Z')]));
    await s.w.clock.advance(60_000);
    const h = s.hasher.current('th-905000000001');
    await s.w.threads.delete(null as never, s.w.tenantId, r.threadId ?? '');
    await s.w.tombstones.upsert(null as never, {
      id: '01900000-0000-7000-8000-0000000000e1', tenantId: s.w.tenantId, appAccountId: s.business.id, conversationKeyHmac: h.hex, keyId: h.keyId,
      watermarkDay: '2026-10-02', watermarkMinute: '13:00', watermarkOrdinal: null, erasureId: '01900000-0000-7000-8000-0000000000e2', createdAt: s.w.clock.wallNow(),
    });
    const repoll = await s.ingest.execute(make(s, [note('Merhaba', '2026-10-02T10:00:01.000Z')]));
    expect(repoll).toMatchObject({ threadId: null, forwarded: [], notNew: 1 });
    const reread = await s.ingest.execute(make(s, [bubble('Merhaba', '13:00', 0)], { source: 'THREAD_READ', backlogBefore: null }));
    expect(reread).toMatchObject({ threadId: null, forwarded: [], notNew: 1 });
    // what is still visible on the phone does not bring the erased thread back (its number would be stored again)
    expect(await s.w.threads.findByKey(s.w.tenantId, s.business.id, 'th-905000000001')).toBeNull();
    const fresh = await s.ingest.execute(make(s, [note('Merhaba', '2026-10-02T10:00:01.000Z'), note('Tekrar ben', '2026-10-02T10:05:00.000Z')]));
    expect(fresh.forwarded).toHaveLength(1);
    expect(s.w.events.ofType('phone.im-inbound-observed').at(-1)?.data).toMatchObject({ text: 'Tekrar ben', automation: { state: 'allowed' } });
  });

  it('a group is LOGGED; the paired probe with an unconsumed token is a probe turn (correlation = run id); without one it is LOGGED', async () => {
    const s = setup();
    const grp = await s.ingest.execute(make(s, [note('herkese selam', '2026-10-02T10:00:01.000Z')], { key: key({ conversationKey: 'grp-1', identity: null, isGroup: true }) }));
    expect(grp).toMatchObject({ forwarded: [], logged: 1 });
    s.w.intents.rows.push(intentRow({ kind: 'PROBE_SEND', priority: 'PROBE', probeRunId: RUN, probeDepth: 'transport', probeToken: TOKEN, appAccountId: s.probe.id, turnId: null, conversationId: null, author: null }));
    const probeKey = key({ conversationKey: 'th-905000000099', identity: PROBE });
    const p = await s.ingest.execute(make(s, [note(`Test ${TOKEN}`, '2026-10-02T10:00:02.000Z')], { key: probeKey }));
    expect(p.forwarded).toHaveLength(1);
    const ev = s.w.events.ofType('phone.im-inbound-observed').at(-1);
    expect((ev?.data as ChannelInboundEnvelope | undefined)?.probe).toEqual({ runId: RUN, turn: 1, depth: 'transport' });
    expect(ev?.correlationId).toBe(RUN);
    const bare = await s.ingest.execute(make(s, [note('işaretsiz', '2026-10-02T10:00:03.000Z')], { key: probeKey }));
    expect(bare).toMatchObject({ forwarded: [], logged: 1 });
    expect(s.ingest.probeMarkerMissing1h(s.business.id)).toBe(1);
    expect((await s.w.observations.afterAnchor(s.w.tenantId, bare.threadId ?? '', null, 10)).at(-1)?.logReason).toBe('PROBE_MARKER_MISSING');
  });

  it('an EDIT changes the target\'s text and wakes nothing; a weak thread is WEAK_IDENTITY until its number is known', async () => {
    const s = setup();
    await s.ingest.execute(make(s, [note('Merhaba', '2026-10-02T10:00:01.000Z')]));
    const edit = await s.ingest.execute(make(s, [note('Merhaba, nasılsınız', '2026-10-02T10:00:30.000Z', { kind: 'EDIT', targetText: 'Merhaba' })]));
    expect(edit).toMatchObject({ forwarded: [], targetUpdates: 1 });
    expect(s.w.events.ofType('phone.im-inbound-observed')).toHaveLength(1);
    const rows = await s.w.observations.afterAnchor(s.w.tenantId, edit.threadId ?? '', null, 10);
    expect(rows[0]).toMatchObject({ text: 'Merhaba, nasılsınız', editedAt: expect.any(Date) });
    const weak = setup();
    const w1 = await weak.ingest.execute(make(weak, [note('selam', '2026-10-02T10:00:01.000Z')], { key: key({ conversationKey: 'sc-77', keySource: 'NOTIFICATION_CONVERSATION_ID', identity: null }) }));
    expect(weak.w.events.ofType('phone.im-inbound-observed')[0]?.data).toMatchObject({ counterparty: { kind: 'THREAD_KEY', value: 'sc-77' }, automation: { state: 'suppressed', code: 'WEAK_IDENTITY' } });
    expect(w1.identityUpgraded).toBe(false);
    const w2 = await weak.ingest.execute(make(weak, [], { key: key({ conversationKey: 'sc-77', keySource: 'NOTIFICATION_CONVERSATION_ID', identity: CUSTOMER }), source: 'THREAD_READ' }));
    expect(w2.identityUpgraded).toBe(true);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/observations/ingest-observations`
Expected: FAIL with `Cannot find module './ingest-observations'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/observations/ingest-observations.ts`:

```ts
// v2/services/phone/src/application/observations/ingest-observations.ts — the observation ledger's only writer of
// customer messages (spec §7.5 "Gelen mesaj", "Gözlem türü", "Gözlem defteri ve eşleştirme", "Prob turunu tanıma").
import {
  PHONE_LIMITS, makeEvent, type AutomationMode, type ChannelInboundEnvelope, type ContactAddress, type HopMark, type MediaMarker,
  type ObservationKind, type PhoneIdentityKind, type ProbeMarker, type ThreadKeySource,
} from '@jeeta/contracts';
import type { TxHandle } from '@jeeta/persistence';
import { inboundChannelMode } from '../../domain/accounts/automation-mode';
import { decideNewObservation, type ObservationDecision } from '../../domain/observations/decide';
import { matchObservation, type LedgerWindowRow, type ObservedCandidate } from '../../domain/observations/matching';
import { probeTokenIn } from '../../domain/observations/probe';
import { comparePos, dayMinuteOf, normalizeObservedText, type ScreenPos } from '../../domain/observations/text';
import { SYSTEM_ACTOR, eventMeta, type PhoneCore } from '../core';
import type { AppAccountRecord } from '../ports/app-account.repository.port';
import type { ObservedMessageRecord } from '../ports/observed-message.repository.port';
import type { ThreadRecord } from '../ports/thread.repository.port';
import type { ThreadTombstoneRecord } from '../ports/thread-tombstone.repository.port';

export interface ObservedMessageInput {
  direction: 'INBOUND' | 'OUTBOUND';
  kind: ObservationKind;
  media: MediaMarker | null;
  /** EDIT / DELETE: the text of the message it changes. */
  targetText: string | null;
  text: string;
  textTruncated: boolean;
  /** Notification: android.messages[].time (exact, device clock). Screen: null. */
  timeMs: number | null;
  /** Screen position in the device's time zone; a notification's is derived from timeMs. */
  day: string | null; minute: string | null; ordinalInMinute: number | null;
  senderLabel: string | null;
  notificationKey: string | null;
  notifPostedAt: Date | null;
}
export interface ThreadKeyInfo {
  conversationKey: string; keySource: ThreadKeySource;
  identity: ContactAddress | null;        // the strong identity when the source shows it
  title: string | null; isGroup: boolean; isMessageRequest: boolean;
}
export interface IngestInput {
  account: AppAccountRecord;
  key: ThreadKeyInfo;
  source: 'NOTIFICATION' | 'THREAD_READ';
  messages: ReadonlyArray<ObservedMessageInput>;      // oldest first
  /** NOTIFICATION only: messages older than this are backlog of a never-synced thread (FIRST_SYNC); null = none. */
  backlogBefore: Date | null;
  timeZone: string;                                    // the device's (from `getprop persist.sys.timezone`)
}
export interface IngestResult {
  threadId: string | null;
  forwarded: string[]; echoes: string[]; echoPending: string[]; confirmedOwn: string[];
  logged: number; matched: number; notNew: number; targetUpdates: number;
  identityUpgraded: boolean;                           // weak → strong in this call: the caller sends merge-contact
}
export type IngestCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'accounts' | 'threads' | 'tombstones' | 'observations' | 'intents' | 'hasher' | 'hops'>;
export interface IngestDeps {
  /** The account's derived mode (Task 29 computes it from mode, halt, version and the flow registry). */
  automationModeOf(account: AppAccountRecord): Promise<AutomationMode>;
}

const WINDOW_LIMIT = 500;
const phoneKind = (k: string): k is PhoneIdentityKind => k === 'PHONE_E164' || k === 'IG_USERNAME';
const strongOf = (a: ContactAddress | null): { kind: PhoneIdentityKind; value: string } | null => (a !== null && phoneKind(a.kind) ? { kind: a.kind, value: a.value } : null);
const identityOf = (t: ThreadRecord): { kind: PhoneIdentityKind; value: string } | null =>
  (t.identityKind !== null && t.identityValue !== null ? { kind: t.identityKind, value: t.identityValue } : null);
const messageTime = (m: ObservedMessageInput): number | null => m.timeMs ?? m.notifPostedAt?.getTime() ?? null;

export class IngestObservations {
  private readonly chains = new Map<string, Promise<unknown>>();
  private readonly markerMissing = new Map<string, number[]>();             // appAccountId → monotonic ms (phone.probe-marker)

  constructor(private readonly core: IngestCore, private readonly deps: IngestDeps) {}

  /** Probe-identity messages without a valid token in the last hour (contracts §6.5(f) phone.probe-marker). */
  probeMarkerMissing1h(appAccountId: string): number {
    const from = this.core.clock.monotonicMs() - 3_600_000;
    const kept = (this.markerMissing.get(appAccountId) ?? []).filter((at) => at >= from);
    this.markerMissing.set(appAccountId, kept);
    return kept.length;
  }

  /** Serialised per app account (the reader and the reconciliation jobs never write one thread at once). */
  execute(input: IngestInput): Promise<IngestResult> {
    const previous = this.chains.get(input.account.id) ?? Promise.resolve();
    const run = previous.then(() => this.run(input), () => this.run(input));
    this.chains.set(input.account.id, run.catch(() => undefined));
    return run;
  }

  private async run(input: IngestInput): Promise<IngestResult> {
    const t = this.core.tenantId;
    const now = this.core.clock.wallNow();
    const result: IngestResult = { threadId: null, forwarded: [], echoes: [], echoPending: [], confirmedOwn: [], logged: 0, matched: 0, notNew: 0, targetUpdates: 0, identityUpgraded: false };
    const mode = await this.deps.automationModeOf(input.account);
    const probeIdentity = await this.pairedProbeIdentity(input.account);
    const tomb = await this.core.tombstones.find(t, input.account.id, this.core.hasher.all(input.key.conversationKey));
    const existing = await this.core.threads.findByKey(t, input.account.id, input.key.conversationKey);
    const window = existing ? await this.core.observations.afterAnchor(t, existing.id, existing.watermark.observationId, WINDOW_LIMIT) : [];
    const recent = existing ? await this.core.observations.afterAnchor(t, existing.id, null, WINDOW_LIMIT) : [];
    const hops: HopMark[] = [];
    // Spec §10.4: what an erased thread still shows on the phone does not bring the thread (and its number) back; only
    // a message after the erasure does, and then on the tombstone's watermark.
    if (existing === null && tomb !== null && input.messages.every((m) => this.erased(tomb, m, this.posOf(m, input.timeZone), input.source))) {
      result.notNew = input.messages.length;
      return result;
    }

    await this.core.uow.run(async (tx) => {
      let thread = existing ?? await this.createThread(tx, input, tomb, now);
      result.threadId = thread.id;
      thread = await this.refreshThread(tx, thread, input, result);
      const firstSync = thread.firstSyncedAt === null;
      const windowIndex = new Map(window.map((r, i) => [r.id, i] as const));
      const unmatched = [...window];
      let ordinalFromAnchor = 0;
      let newest: { id: string; pos: ScreenPos } | null = null;
      let forwardedAny = false;

      for (const m of input.messages) {
        const pos = this.posOf(m, input.timeZone);
        if (this.erased(tomb, m, pos, input.source)) { result.notNew++; continue; }
        const candidate: ObservedCandidate = {
          direction: m.direction, kind: m.kind, textNorm: normalizeObservedText(m.text), textTruncated: m.textTruncated,
          day: pos.day, minute: pos.minute, ordinalInMinute: pos.ordinal, ordinalFromAnchor, timeMs: m.timeMs,
        };
        const rows: LedgerWindowRow[] = unmatched.map((r) => ({
          id: r.id, direction: r.direction, kind: r.kind, textNorm: r.textNorm, textTruncated: r.textTruncated, day: r.screenDay,
          minute: r.screenMinute, ordinalFromAnchor: windowIndex.get(r.id) ?? 0, expectedOwnSend: r.state === 'EXPECTED',
          timeMs: r.notifMessageAt?.getTime() ?? null,
        }));
        const verdict = matchObservation(candidate, rows, thread.watermark);
        if (verdict.kind === 'not-new') { result.notNew++; continue; }
        ordinalFromAnchor++;
        if (verdict.kind === 'match') {
          const at = unmatched.findIndex((r) => r.id === verdict.observationId);
          const row = unmatched.splice(at, 1)[0];
          if (row) { await this.onMatch(tx, row, m, pos, input.source, now, result); newest = { id: row.id, pos }; }
          continue;
        }
        const created = await this.onNew(tx, { input, thread, m, pos, now, mode, probeIdentity, firstSync, recent, window, result, hops });
        if (created !== null) { newest = { id: created.id, pos }; forwardedAny = forwardedAny || created.forwarded; }
      }

      if (input.source === 'THREAD_READ' && newest !== null && newest.pos.ordinal !== null) {
        await this.core.threads.advanceWatermark(tx, t, thread.id, { observationId: newest.id, ...newest.pos });
      }
      await this.core.threads.update(tx, t, thread.id, {
        ...(firstSync ? { firstSyncedAt: now } : {}),
        ...(input.source === 'THREAD_READ' ? { lastReadAt: now } : { lastNotificationAt: now }),
      });
      if (forwardedAny) await this.core.accounts.recordAppState(tx, t, input.account.id, { lastInboundAt: now });
    });
    for (const h of hops) this.core.hops.publishHop(h);
    return result;
  }

  private async createThread(tx: TxHandle, input: IngestInput, tomb: ThreadTombstoneRecord | null, now: Date): Promise<ThreadRecord> {
    const identity = strongOf(input.key.identity);
    const thread: ThreadRecord = {
      id: this.core.ids.next(), tenantId: this.core.tenantId, appAccountId: input.account.id, conversationKey: input.key.conversationKey,
      keySource: input.key.keySource, identityKind: identity?.kind ?? null, identityValue: identity?.value ?? null,
      identityProvenAt: identity ? now : null, recordedTitle: null, lastTitle: input.key.title, isGroup: input.key.isGroup,
      isMessageRequest: input.key.isMessageRequest, messageRequestAcceptedAt: null, muted: false, contactId: null, conversationId: null,
      watermark: tomb
        ? { observationId: null, day: tomb.watermarkDay, minute: tomb.watermarkMinute, ordinal: tomb.watermarkOrdinal }
        : { observationId: null, day: null, minute: null, ordinal: null },
      // A tombstone-seeded thread is synced: what comes after the erasure is a new contact, not backlog.
      firstSyncedAt: tomb ? tomb.createdAt : null,
      lastReadAt: null, lastNotificationAt: null, listPreviewHash: null, listTimeLabel: null,
    };
    await this.core.threads.insert(tx, thread);
    return thread;
  }

  /** Title, request flag and the weak → strong identity upgrade (spec §7.5 "Karşı tarafın kimliği"). */
  private async refreshThread(tx: TxHandle, thread: ThreadRecord, input: IngestInput, result: IngestResult): Promise<ThreadRecord> {
    const identity = strongOf(input.key.identity);
    const patch: Partial<ThreadRecord> = {};
    if (identity !== null && thread.identityValue === null) {
      Object.assign(patch, { identityKind: identity.kind, identityValue: identity.value, identityProvenAt: this.core.clock.wallNow() });
      result.identityUpgraded = true;
    }
    if (input.key.title !== null && input.key.title !== thread.lastTitle) patch.lastTitle = input.key.title;
    if (input.key.isMessageRequest !== thread.isMessageRequest && thread.messageRequestAcceptedAt === null) patch.isMessageRequest = input.key.isMessageRequest;
    if (Object.keys(patch).length === 0) return thread;
    await this.core.threads.update(tx, this.core.tenantId, thread.id, patch);
    return { ...thread, ...patch };
  }

  private posOf(m: ObservedMessageInput, timeZone: string): ScreenPos {
    if (m.day !== null || m.minute !== null) return { day: m.day, minute: m.minute, ordinal: m.ordinalInMinute };
    const at = messageTime(m);
    if (at === null) return { day: null, minute: null, ordinal: null };
    const dm = dayMinuteOf(at, timeZone);
    return { day: dm.day, minute: dm.minute, ordinal: null };
  }

  /** Spec §10.4: nothing at or before an erasure comes back. */
  private erased(tomb: ThreadTombstoneRecord | null, m: ObservedMessageInput, pos: ScreenPos, source: IngestInput['source']): boolean {
    if (tomb === null) return false;
    if (source === 'NOTIFICATION') {
      const at = messageTime(m);
      return at !== null && at <= tomb.createdAt.getTime();
    }
    const cmp = comparePos({ day: pos.day, minute: pos.minute, ordinal: null }, { day: tomb.watermarkDay, minute: tomb.watermarkMinute, ordinal: null });
    return cmp !== null && cmp <= 0;
  }

  private async onMatch(tx: TxHandle, row: ObservedMessageRecord, m: ObservedMessageInput, pos: ScreenPos, source: IngestInput['source'], now: Date, result: IngestResult): Promise<void> {
    const t = this.core.tenantId;
    const longer = row.textTruncated && !m.textTruncated && [...m.text].length > [...row.text].length;
    await this.core.observations.touch(tx, t, row.id, {
      lastSeenAt: now,
      ...(source === 'NOTIFICATION' ? { seenInNotificationAt: now } : { seenInThreadAt: now, screenDay: pos.day, screenMinute: pos.minute, screenOrdinal: pos.ordinal }),
      ...(longer ? { text: m.text, textNorm: normalizeObservedText(m.text), textTruncated: false } : {}),
    });
    if (row.state === 'EXPECTED' && await this.core.observations.transition(tx, t, row.id, ['EXPECTED'], 'CONFIRMED', {})) result.confirmedOwn.push(row.id);
    result.matched++;
  }

  private async onNew(tx: TxHandle, c: {
    input: IngestInput; thread: ThreadRecord; m: ObservedMessageInput; pos: ScreenPos; now: Date; mode: AutomationMode;
    probeIdentity: { kind: PhoneIdentityKind; value: string } | null; firstSync: boolean;
    recent: ReadonlyArray<ObservedMessageRecord>; window: ReadonlyArray<ObservedMessageRecord>; result: IngestResult; hops: HopMark[];
  }): Promise<{ id: string; forwarded: boolean } | null> {
    const { input, thread, m, now, result } = c;
    const t = this.core.tenantId;
    const counterparty = identityOf(thread);
    let probe: 'recognised' | 'from-probe-without-token' | 'not-probe' = 'not-probe';
    let marker: ProbeMarker | null = null;
    let token: string | null = null;
    if (m.direction === 'INBOUND' && input.account.role === 'BUSINESS' && c.probeIdentity !== null && counterparty !== null
      && counterparty.kind === c.probeIdentity.kind && counterparty.value === c.probeIdentity.value) {
      const found = probeTokenIn(m.text);
      const consumed = found ? await this.core.intents.consumeProbeToken(tx, t, found.token, now) : null;
      if (found && consumed) { probe = 'recognised'; marker = { runId: found.runId, turn: 1, depth: found.depth }; token = found.token; }
      else probe = 'from-probe-without-token';
    }
    const at = messageTime(m);
    const backlog = c.firstSync && (input.source === 'THREAD_READ' || (at !== null && input.backlogBefore !== null && at < input.backlogBefore.getTime()));
    const graceFrom = now.getTime() - PHONE_LIMITS.echoGraceMs;
    const decision: ObservationDecision = decideNewObservation({
      direction: m.direction, kind: m.kind, mediaCaption: m.media?.caption ?? null, accountRole: input.account.role,
      threadIsGroup: thread.isGroup, threadFirstSync: backlog, threadWeak: counterparty === null,
      messageRequestPending: thread.isMessageRequest && thread.messageRequestAcceptedAt === null, automationMode: c.mode, probe,
      ownAutomationText: m.direction === 'OUTBOUND' && input.account.appAutomationTexts.some((x) => normalizeObservedText(x) === normalizeObservedText(m.text)),
      withinEchoGrace: c.window.some((r) => r.intentId !== null && r.createdAt.getTime() >= graceFrom),
    });

    const id = this.core.ids.next();
    const correlationId = marker?.runId ?? this.core.ids.next();
    const row: ObservedMessageRecord = {
      id, tenantId: t, appAccountId: input.account.id, threadId: thread.id, messageKey: `obs:${id}`, direction: m.direction, kind: m.kind,
      mediaKind: m.media?.kind ?? null, text: m.text, textNorm: normalizeObservedText(m.text), textTruncated: m.textTruncated,
      targetObservationId: null, senderLabel: m.senderLabel, notificationKey: m.notificationKey, notifPostedAt: m.notifPostedAt,
      notifMessageAt: m.timeMs === null ? null : new Date(m.timeMs), screenDay: c.pos.day, screenMinute: c.pos.minute, screenOrdinal: c.pos.ordinal,
      firstSource: input.source, seenInNotificationAt: input.source === 'NOTIFICATION' ? now : null, seenInThreadAt: input.source === 'THREAD_READ' ? now : null,
      state: 'LOGGED', logReason: null, automationAllowed: null, suppressionReason: null, intentId: null, turnId: null, eventId: null,
      forwardedAt: null, forwardAttempts: 0, nextRepublishAt: null, ingestedAt: null, probeRunId: marker?.runId ?? null, probeToken: token,
      editedAt: null, deletedAt: null, correlationId, createdAt: now, lastSeenAt: now,
    };

    switch (decision.state) {
      case 'TARGET_UPDATE': {
        const target = this.findTarget(c.recent, m.targetText);
        if (target !== null) {
          if (decision.action === 'EDIT') {
            await this.core.observations.touch(tx, t, target.id, { text: m.text, textNorm: normalizeObservedText(m.text), textTruncated: m.textTruncated });
            await this.core.observations.transition(tx, t, target.id, [target.state], target.state, { editedAt: now });
          } else {
            await this.core.observations.transition(tx, t, target.id, [target.state], target.state, { deletedAt: now });
          }
          result.targetUpdates++;
        }
        await this.core.observations.insert(tx, { ...row, logReason: 'NON_MESSAGE_KIND', targetObservationId: target?.id ?? null });
        return { id, forwarded: false };
      }
      case 'LOGGED':
        await this.core.observations.insert(tx, { ...row, logReason: decision.logReason });
        result.logged++;
        if (decision.logReason === 'PROBE_MARKER_MISSING') {
          this.markerMissing.set(input.account.id, [...(this.markerMissing.get(input.account.id) ?? []), this.core.clock.monotonicMs()]);
        }
        return { id, forwarded: false };
      case 'ECHO_PENDING':
        await this.core.observations.insert(tx, { ...row, state: 'ECHO_PENDING' });
        result.echoPending.push(id);
        return { id, forwarded: false };
      case 'ECHO': {
        const envelope = this.envelope(input, thread, row, 'ECHO', null, null, c.mode, now);
        const event = makeEvent('phone.im-echo-observed', envelope, eventMeta(this.core, { correlationId, causationId: null, actor: SYSTEM_ACTOR }));
        await this.core.observations.insert(tx, { ...row, state: 'ECHO', eventId: event.id });
        await this.core.events.emit(tx, [event]);
        result.echoes.push(id);
        return { id, forwarded: false };
      }
      case 'FORWARDED': {
        const envelope = this.envelope(input, thread, row, 'INBOUND', decision.suppression, decision.isProbe ? marker : null, c.mode, now);
        const event = makeEvent('phone.im-inbound-observed', envelope, eventMeta(this.core, { correlationId, causationId: null, actor: SYSTEM_ACTOR }));
        await this.core.observations.insert(tx, {
          ...row, state: 'FORWARDED', automationAllowed: decision.suppression === null, suppressionReason: decision.suppression,
          eventId: event.id, forwardedAt: now, nextRepublishAt: new Date(now.getTime() + PHONE_LIMITS.forwardRepublishAtMs[0]),
        });
        await this.core.events.emit(tx, [event]);
        result.forwarded.push(id);
        c.hops.push({
          correlationId, hop: 'phone.im-inbound-observed', service: 'phone', at: now.toISOString(), turnId: null,
          probeRunId: marker?.runId ?? null, probeTurn: marker ? 1 : null, sourceAt: at === null ? null : new Date(at).toISOString(),
        });
        return { id, forwarded: true };
      }
    }
  }

  private findTarget(recent: ReadonlyArray<ObservedMessageRecord>, targetText: string | null): ObservedMessageRecord | null {
    if (targetText === null) return null;
    const norm = normalizeObservedText(targetText);
    for (let i = recent.length - 1; i >= 0; i--) {
      const r = recent[i];
      if (r && (r.kind === 'TEXT' || r.kind === 'MEDIA') && r.textNorm === norm) return r;
    }
    return null;
  }

  private envelope(input: IngestInput, thread: ThreadRecord, row: ObservedMessageRecord, direction: 'INBOUND' | 'ECHO',
    suppression: ObservedMessageRecord['suppressionReason'], probe: ProbeMarker | null, mode: AutomationMode, now: Date): ChannelInboundEnvelope {
    const identity = identityOf(thread);
    const media = row.mediaKind === null ? [] : [{ kind: row.mediaKind, caption: row.kind === 'MEDIA' && row.text.trim() !== '' ? row.text : null }];
    return {
      account: { id: input.account.id, kind: input.account.channel, transport: 'phone', role: 'BUSINESS' },
      ledgerRef: { kind: 'observed_message', id: row.id },
      direction,
      externalMessageId: row.messageKey,
      counterparty: identity ?? { kind: 'THREAD_KEY', value: thread.conversationKey },
      counterpartyDisplayName: thread.lastTitle,
      subject: null,
      text: row.kind === 'MEDIA' ? (media[0]?.caption ?? '') : row.text,
      media,
      sentAt: row.notifMessageAt?.toISOString() ?? null,
      observedAt: now.toISOString(),
      automation: suppression === null || direction === 'ECHO' ? { state: 'allowed' } : { state: 'suppressed', code: suppression },
      channelMode: inboundChannelMode(mode, probe !== null),
      authVerdict: null,
      probe,
      email: null,
      phone: { threadKey: thread.conversationKey },
    };
  }

  private async pairedProbeIdentity(account: AppAccountRecord): Promise<{ kind: PhoneIdentityKind; value: string } | null> {
    if (account.role !== 'BUSINESS' || account.probeCounterpartId === null) return null;
    const probe = await this.core.accounts.get(this.core.tenantId, account.probeCounterpartId);
    return probe && probe.removedAt === null ? { kind: probe.identityKind, value: probe.identityValue } : null;
  }
}
```

The MEDIA caption rule: the driver's `classifyMessage` (Task 19) puts a captioned medium's caption in `text` and an
uncaptioned medium's placeholder in `text` with `media.caption = null`; the envelope carries the caption only when
`ObservedMessageInput.media.caption` was set — the stored row keeps what the app showed, so a re-poll matches it.

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/observations/ingest-observations && pnpm exec tsc -b services/phone`
Expected: `Tests: 7 passed, 7 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/observations/ingest-observations.ts v2/services/phone/src/application/observations/ingest-observations.spec.ts \
  && git commit -m "feat(v2-phone): ingest observations into the ledger with matching, watermark, tombstones and probe recognition"
```

### Task 19: The flow surface (`AppFlow`, `FlowIo`, the registry), the fixture driver and the simulated phone

**Files:**
- Create: `v2/services/phone/src/application/flows/flow-io.ts`
- Create: `v2/services/phone/src/application/flows/app-flow.ts`
- Create: `v2/services/phone/src/application/ports/app-flow-registry.port.ts`
- Create: `v2/services/phone/src/composition/flows.ts`
- Create: `v2/services/phone/test/support/device-sim.ts`, `v2/services/phone/test/support/fixture-flow.ts`
- Test: `v2/services/phone/src/application/flows/flow-io.spec.ts`

**Interfaces:**
- Consumes: `AdbPort`, `LeaseGuard`, `UiDriver`, `UiError`, `UiSelectorChain`, `ScreenClass`, `NotificationRecord`, `NotificationSource`, `ContactAddress`, `PhonePackage` from `@jeeta/contracts`; `classifyScreen` (Task 8); `DriverData`, `ThreadQueue`, `ThreadBubble`, `ChatListRow`, `BubbleDelivery` (Task 7); `RecordMessage` (Task 6); `parseUiDump`, `flattenTree`, `nodeAtPath`, `resolveChain`, `UiNode` (Task 2); `dayMinuteOf` (Task 4); `ObservedMessageInput`, `ThreadKeyInfo` (Task 18); `AM_START_OK_MARKER`, `DEVICEIDLE_SCREEN_MARKER` (plan 05 `domain/device/markers.ts`), `parseScreenOn` (plan 05 `domain/device/screen.ts`).
- Produces:
  - `flow-io.ts`: `type FlowKey = 'KEYCODE_BACK' | 'KEYCODE_HOME' | 'KEYCODE_WAKEUP'`; `interface ScreenRead { pageSource: string; screenClass: ScreenClass; dialogId: string | null }`; `interface FlowIo { readonly serial: string; readonly guard: LeaseGuard; readonly stepTimeoutMs: number; ui(): UiDriver; openUrl(url: string, pkg: string | null): Promise<Result<void, UiError>>; launch(pkg: string): Promise<Result<void, UiError>>; key(code: FlowKey): Promise<Result<void, UiError>>; screenOn(): Promise<Result<boolean, UiError>>; screen(data: DriverData): Promise<Result<ScreenRead, UiError>>; tapOn(chain: UiSelectorChain): Promise<Result<void, UiError>> }`; `adbUiError(r: { code: AdbErrorCode; message: string }): UiError`; `createFlowIo(deps: { serial: string; guard: LeaseGuard; adb: AdbPort; ui: () => UiDriver; stepTimeoutMs: number; callTimeoutMs: number; data?: DriverData }): FlowIo` (with `data`, `tapOn` refuses on `SETTINGS_SENSITIVE`, spec §7.5); `SENSITIVE_TAP_REFUSED = 'SETTINGS_SENSITIVE'`.
  - `app-flow.ts`: `type FlowFailureCode = 'UI_STEP_FAILED' | 'RECIPIENT_MISMATCH' | 'RECIPIENT_UNKNOWN' | 'GROUP_THREAD' | 'LEASE_LOST'`; `interface FlowFailure { code: FlowFailureCode; message: string }`; `interface ReplyTarget { recipient: ContactAddress; text: string; conversationKey: string }`; `interface ReadTarget { conversationKey: string; identity: ContactAddress | null; title: string | null }`; `type MessageShape = Pick<ObservedMessageInput, 'direction' | 'kind' | 'media' | 'targetText' | 'text' | 'textTruncated'>`; `interface AppFlow { readonly packageName: string; readonly data: DriverData; readonly textEntry: 'prefilled' | 'after-tap-intended'; cannotReproduce(text: string): boolean; threadKeyOf(record: NotificationRecord): ThreadKeyInfo | 'ignore' | null; classifyMessage(message: RecordMessage, record: NotificationRecord): MessageShape; isLoggedOutNotice(record: NotificationRecord): boolean; parseThread(pageSource: string): ThreadQueue | null; parseChatList(pageSource: string): ChatListRow[] | null; openForReply(io: FlowIo, target: ReplyTarget): Promise<Result<void, FlowFailure>>; openForRead(io: FlowIo, target: ReadTarget): Promise<Result<void, FlowFailure>>; openChatList(io: FlowIo): Promise<Result<void, FlowFailure>>; openListRow(io: FlowIo, row: ChatListRow): Promise<Result<void, FlowFailure>>; readIdentity(io: FlowIo): Promise<Result<{ identity: ContactAddress | null; title: string | null }, FlowFailure>>; acceptMessageRequest(io: FlowIo): Promise<Result<void, FlowFailure>> }`; `failure(code: FlowFailureCode, message: string): Result<never, FlowFailure>`.
  - `app-flow-registry.port.ts` (C11-3): `interface AppFlowRegistry { get(accountPackage: PhonePackage): AppFlow | null; all(): ReadonlyArray<AppFlow> }`.
  - `composition/flows.ts`: `interface FlowEntry { accountPackage: PhonePackage; flow: AppFlow }`; `createFlowRegistry(entries: ReadonlyArray<FlowEntry>): AppFlowRegistry`; `PRODUCTION_FLOWS: ReadonlyArray<FlowEntry> = []` (plans 12 and 13 append).
  - test support `device-sim.ts`: `SIM_PKG = 'dev.jeeta.fixturechat'`; `type SimDelivery = 'clock' | 'sent' | 'delivered' | 'read'`; `interface SimMessage { direction: 'INBOUND' | 'OUTBOUND'; text: string; day: string; minute: string; timeMs: number; delivery: SimDelivery | null }`; `interface SimThread { number: string; title: string; isGroup: boolean; messages: SimMessage[]; unread: number; notificationId: number; known: boolean }`; `class DeviceSim { readonly serial: string; readonly threads: Map<string, SimThread>; screen: SimScreen; compose: string; awake: boolean; versionName: string; ime: string; uia2Running: boolean; appiumDown: boolean; sendMode: 'deliver' | 'clock' | 'drop'; restricted: boolean; readonly redirects: Map<string, string>; draftFilter: ((t: string) => string) | null; typeFilter: ((t: string) => string) | null; readonly delivered: Array<{ number: string; text: string }>; readonly adb: AdbPort; readonly appium: UiDriver; readonly notifications: NotificationSource; constructor(clock: Clock, timeZone?: string); contact(number: string, title?: string): SimThread; customerWrites(number: string, text: string, opts?: { group?: boolean }): void; ownerWrites(number: string, text: string): void; showUnknownDialog(): void; pageSource(): string; failNextNotificationPoll(code: 'MARKER_MISSING' | 'TIMEOUT' | 'DEVICE_UNAVAILABLE' | 'PARSE_FAILED'): void }`.
  - test support `fixture-flow.ts`: `FIXTURE_PKG`, `fixtureRid(name: string): string`, `FIXTURE_DATA: DriverData`, `fixtureFlow(opts?: { textEntry?: 'prefilled' | 'after-tap-intended'; cannotType?: string }): AppFlow`.

Contracts §6.5(e) "Flow" says one reply-flow file per app; this plan keeps the ten steps in ONE generic runner (Task 21) over a
per-app `AppFlow` surface (C11-3), so the at-most-once machinery is written and tested once and a driver plan adds
only app data and device steps. Plan 11 ships no app driver (plans 12 and 13 do, from recorded dumps); every proof
drives the fixture messaging app `dev.jeeta.fixturechat` (the real Android app of Task 41 and, for the application and
component tests, `DeviceSim`, which renders the same resource ids and answers the same adb argv). The fixture behaves
like WhatsApp where the generic rules need it: a chat opens from a deep link that can pre-fill the compose field
(`jeetafixture://chat?phone=<digits>&text=<url-encoded>`), a saved contact's header shows the name and only the contact
info screen shows the number, an unknown number shows an in-app "is not on the fixture app" screen, bubbles carry their
minute and delivery state, and notifications are MessagingStyle with the shortcut id `th-<digits>`.

A driver's `messageListContainerIds` must name every container that shows customer text — the chat's bubble list and
the chat list's row previews (C11-5): the classifier reads only the nodes outside them, so a customer who writes "Your
account has been restricted" never halts the channel from either screen (the test below pins both).

The wake check of flow step 1 reads plan 05's proven `dumpsys deviceidle` (`mScreenOn=true`, = `PowerManager.isInteractive()`)
instead of the 217 KB `dumpsys power` the contracts table names (C11-13).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/flows/flow-io.spec.ts`:

```ts
// v2/services/phone/src/application/flows/flow-io.spec.ts — the fixture driver on the simulated phone (synthetic data).
import { FakeClock, ok } from '@jeeta/kernel';
import type { LeaseGuard, UiDriver } from '@jeeta/contracts';
import { DeviceSim } from '../../../test/support/device-sim';
import { FIXTURE_DATA, fixtureFlow, fixtureRid } from '../../../test/support/fixture-flow';
import { createFlowRegistry } from '../../composition/flows';
import { createFlowIo } from './flow-io';

const live = (): LeaseGuard => ({ token: 't:1', signal: new AbortController().signal, isCurrent: () => true });
function rig(guard: LeaseGuard = live()) {
  const clock = new FakeClock('2026-10-02T10:00:00.000Z');
  const sim = new DeviceSim(clock);
  const io = createFlowIo({ serial: sim.serial, guard, adb: sim.adb, ui: () => sim.appium, stepTimeoutMs: 1_000, callTimeoutMs: 1_000 });
  return { clock, sim, io };
}

describe('FlowIo and the fixture driver (C11-3)', () => {
  it('opens a known chat with the body pre-filled byte for byte and reads its queue', async () => {
    const { sim, io } = rig();
    expect(await sim.appium.ensureSession(sim.serial)).toEqual({ ok: true, value: undefined });
    sim.contact('+905000000001', 'Kaya');
    sim.customerWrites('+905000000001', 'Merhaba');
    const body = "Merhaba Ayşe; 'tırnak' $(id) & \"x\"\nikinci satır 😀";
    expect(await fixtureFlow().openForReply(io, { recipient: { kind: 'PHONE_E164', value: '+905000000001' }, text: body, conversationKey: 'th-905000000001' })).toEqual({ ok: true, value: undefined });
    const screen = await io.screen(FIXTURE_DATA);
    expect(screen.ok && screen.value.screenClass).toBe('CHAT');
    const queue = screen.ok ? fixtureFlow().parseThread(screen.value.pageSource) : null;
    expect(queue).toMatchObject({ title: 'Kaya', identity: null, isGroup: false, composeText: body });
    expect(queue?.bubbles.map((b) => [b.direction, b.text, b.day, b.minute, b.ordinalInMinute])).toEqual([['INBOUND', 'Merhaba', '2026-10-02', '13:00', 0]]);
  });

  it('an unknown number is RECIPIENT_UNKNOWN; the contact info proves a saved contact\'s number and goes back', async () => {
    const { sim, io } = rig();
    await sim.appium.ensureSession(sim.serial);
    expect(await fixtureFlow().openForReply(io, { recipient: { kind: 'PHONE_E164', value: '+905000000077' }, text: 'x', conversationKey: 'th-905000000077' }))
      .toMatchObject({ ok: false, error: { code: 'RECIPIENT_UNKNOWN' } });
    sim.contact('+905000000001', 'Kaya');
    await fixtureFlow().openForRead(io, { conversationKey: 'th-905000000001', identity: { kind: 'PHONE_E164', value: '+905000000001' }, title: 'Kaya' });
    expect(await fixtureFlow().readIdentity(io)).toEqual({ ok: true, value: { identity: { kind: 'PHONE_E164', value: '+905000000001' }, title: 'Kaya' } });
    expect(sim.screen).toEqual({ kind: 'chat', number: '+905000000001' });
  });

  it('classifies the fixture screens from frame nodes only: a restriction text in a bubble stays CHAT, in a list preview CHAT_LIST', async () => {
    const { sim, io } = rig();
    await sim.appium.ensureSession(sim.serial);
    sim.contact('+905000000001', 'Kaya');
    sim.customerWrites('+905000000001', 'Your account has been restricted');
    await fixtureFlow().openForRead(io, { conversationKey: 'th-905000000001', identity: { kind: 'PHONE_E164', value: '+905000000001' }, title: 'Kaya' });
    expect((await io.screen(FIXTURE_DATA)).ok && sim.screen.kind).toBe('chat');
    expect(await io.screen(FIXTURE_DATA)).toMatchObject({ ok: true, value: { screenClass: 'CHAT' } });
    await fixtureFlow().openChatList(io);
    expect(await io.screen(FIXTURE_DATA)).toMatchObject({ ok: true, value: { screenClass: 'CHAT_LIST' } });
    sim.restricted = true;
    expect(await io.screen(FIXTURE_DATA)).toMatchObject({ ok: true, value: { screenClass: 'RESTRICTION' } });
    sim.restricted = false;
    sim.showUnknownDialog();
    expect(await io.screen(FIXTURE_DATA)).toMatchObject({ ok: true, value: { screenClass: 'SYSTEM_DIALOG', dialogId: null } });
    await io.key('KEYCODE_HOME');
    expect(await io.screen(FIXTURE_DATA)).toMatchObject({ ok: true, value: { screenClass: 'HOME' } });
  });

  it('every device-changing call carries the guard: a stale guard changes nothing', async () => {
    const { sim, io } = rig({ token: 't:0', signal: new AbortController().signal, isCurrent: () => false });
    await sim.appium.ensureSession(sim.serial);
    sim.contact('+905000000001', 'Kaya');
    expect(await io.openUrl('jeetafixture://chat?phone=905000000001', fixtureFlow().packageName)).toMatchObject({ ok: false, error: { code: 'LEASE_STALE' } });
    expect(await io.tapOn([{ strategy: 'resource-id', value: fixtureRid('chat_title') }])).toMatchObject({ ok: false });
    expect(sim.screen).toEqual({ kind: 'home' });
  });

  it('refuses a tap on a settings, linked-devices or account screen; on any other screen the tap goes through (spec §7.5)', async () => {
    const node = (id: string): string => `<node index="0" class="android.widget.TextView" package="dev.jeeta.fixturechat" text="x" resource-id="${fixtureRid(id)}" bounds="[0,0][1080,200]" />`;
    let page = `<hierarchy rotation="0"><node index="0" class="android.widget.FrameLayout" package="dev.jeeta.fixturechat" text="" resource-id="" bounds="[0,0][1080,2400]">${node('linked_devices')}</node></hierarchy>`;
    const taps: string[] = [];
    const ui: UiDriver = {
      backend: 'appium',
      ensureSession: () => Promise.resolve(ok(undefined)), endSession: () => Promise.resolve(),
      pageSource: () => Promise.resolve(ok(page)),
      find: () => Promise.resolve(ok({ backend: 'appium' as const, handle: 'e1', bounds: { x: 0, y: 0, w: 1080, h: 200 } })),
      setText: () => Promise.resolve(ok(undefined)), readText: () => Promise.resolve(ok('')),
      tap: (el) => { taps.push(el.handle); return Promise.resolve(ok(undefined)); },
      screenshotPng: () => Promise.resolve(ok(new Uint8Array())),
    };
    const data = { ...FIXTURE_DATA, screens: [{ screenClass: 'SETTINGS_SENSITIVE' as const, frameResourceIds: [fixtureRid('linked_devices')], frameTexts: [] }, ...FIXTURE_DATA.screens] };
    const sim = new DeviceSim(new FakeClock('2026-10-02T10:00:00.000Z'));
    const io = createFlowIo({ serial: sim.serial, guard: live(), adb: sim.adb, ui: () => ui, stepTimeoutMs: 1_000, callTimeoutMs: 1_000, data });
    expect(await io.tapOn([{ strategy: 'resource-id', value: fixtureRid('linked_devices') }]))
      .toMatchObject({ ok: false, error: { code: 'IO', message: expect.stringMatching(/^SETTINGS_SENSITIVE/) } });
    expect(taps).toEqual([]);
    page = `<hierarchy rotation="0"><node index="0" class="android.widget.FrameLayout" package="dev.jeeta.fixturechat" text="" resource-id="" bounds="[0,0][1080,2400]">${node('chat_title')}${node('compose')}</node></hierarchy>`;
    expect(await io.tapOn([{ strategy: 'resource-id', value: fixtureRid('chat_title') }])).toEqual({ ok: true, value: undefined });
    expect(taps).toEqual(['e1']);
  });

  it('reads the screen state, the chat list and the notification records the fixture posts', async () => {
    const { sim, io } = rig();
    await sim.appium.ensureSession(sim.serial);
    sim.awake = false;
    expect(await io.screenOn()).toEqual({ ok: true, value: false });
    expect(await io.key('KEYCODE_WAKEUP')).toEqual({ ok: true, value: undefined });
    expect(await io.screenOn()).toEqual({ ok: true, value: true });
    sim.contact('+905000000001', 'Kaya');
    sim.customerWrites('+905000000001', 'bir');
    sim.customerWrites('+905000000002', 'iki', { group: true });
    await fixtureFlow().openChatList(io);
    const rows = fixtureFlow().parseChatList(sim.pageSource());
    expect(rows?.map((r) => [r.conversationKey, r.title, r.previewText, r.isGroup])).toEqual([['th-905000000001', 'Kaya', 'bir', false], ['th-905000000002', '+905000000002', 'iki', true]]);
    const polled = await sim.notifications.poll(sim.serial, ['dev.jeeta'], 800);
    const records = polled.ok ? polled.records : [];
    expect(records.map((r) => fixtureFlow().threadKeyOf(r))).toEqual([
      { conversationKey: 'th-905000000001', keySource: 'NOTIFICATION_SHORTCUT', identity: { kind: 'PHONE_E164', value: '+905000000001' }, title: 'Kaya', isGroup: false, isMessageRequest: false },
      { conversationKey: 'th-905000000002', keySource: 'NOTIFICATION_SHORTCUT', identity: null, title: '+905000000002', isGroup: true, isMessageRequest: false },
    ]);
  });

  it('the registry maps an account package to its flow; production ships none', () => {
    const flow = fixtureFlow();
    const reg = createFlowRegistry([{ accountPackage: 'com.whatsapp.w4b', flow }]);
    expect(reg.get('com.whatsapp.w4b')).toBe(flow);
    expect(reg.get('com.instagram.android')).toBeNull();
    expect(reg.all()).toEqual([flow]);
    expect(createFlowRegistry([]).all()).toEqual([]);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows/flow-io`
Expected: FAIL with `Cannot find module '../../../test/support/device-sim'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/flows/flow-io.ts`:

```ts
// v2/services/phone/src/application/flows/flow-io.ts — the device steps a flow may take, all under the flow's LeaseGuard
// (spec §7.5 "Çit jetonunu adaptör denetler"); the UI backend is read per call because it can switch under a flow.
import { err, ok, type Result } from '@jeeta/kernel';
import type { AdbErrorCode, AdbPort, LeaseGuard, ScreenClass, UiDriver, UiError, UiSelectorChain } from '@jeeta/contracts';
import type { DriverData } from '../../domain/apps/driver-data';
import { AM_START_OK_MARKER, DEVICEIDLE_SCREEN_MARKER } from '../../domain/device/markers';
import { parseScreenOn } from '../../domain/device/screen';
import { classifyScreen } from '../../domain/screens/classify-screen';

export type FlowKey = 'KEYCODE_BACK' | 'KEYCODE_HOME' | 'KEYCODE_WAKEUP';
export interface ScreenRead { pageSource: string; screenClass: ScreenClass; dialogId: string | null }
export interface FlowIo {
  readonly serial: string;
  readonly guard: LeaseGuard;
  readonly stepTimeoutMs: number;
  ui(): UiDriver;
  /** `am start -W -a android.intent.action.VIEW -d <url> [-p <pkg>]`, success marker `Status: ok` (contracts §6.5(e)). */
  openUrl(url: string, pkg: string | null): Promise<Result<void, UiError>>;
  /** The package's launcher activity: `am start -W -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -p <pkg>`. */
  launch(pkg: string): Promise<Result<void, UiError>>;
  /** `input keyevent <code>` (prints nothing: the next read proves it). */
  key(code: FlowKey): Promise<Result<void, UiError>>;
  /** `dumpsys deviceidle` mScreenOn (C11-13). */
  screenOn(): Promise<Result<boolean, UiError>>;
  screen(data: DriverData): Promise<Result<ScreenRead, UiError>>;
  /** Finds and taps under the guard. With the flow's `data` given to createFlowIo it first classifies the screen and
   *  refuses on SETTINGS_SENSITIVE (spec §7.5: "Sürücü, ekran sınıfı ayarlar, bağlı cihazlar ya da hesap ekranıyken
   *  dokunmayı reddeder") — code IO, message starting `SETTINGS_SENSITIVE`. */
  tapOn(chain: UiSelectorChain): Promise<Result<void, UiError>>;
}

/** The UiError message prefix of a tap refused on a settings, linked-devices or account screen. */
export const SENSITIVE_TAP_REFUSED = 'SETTINGS_SENSITIVE';

const ANY_OUTPUT = /[\s\S]*/;
export function adbUiError(r: { code: AdbErrorCode; message: string }): UiError {
  switch (r.code) {
    case 'LEASE_STALE': case 'ABORTED': return { code: 'LEASE_STALE', message: r.message };
    case 'TIMEOUT': return { code: 'TIMEOUT', message: r.message };
    case 'SERVER_UNREACHABLE': case 'DEVICE_NOT_FOUND': case 'DEVICE_OFFLINE': case 'DEVICE_UNAUTHORIZED': case 'NO_PERMISSIONS':
      return { code: 'BACKEND_DOWN', message: `${r.code}: ${r.message}` };
    case 'MARKER_MISSING': case 'SPAWN_FAILED': return { code: 'IO', message: `${r.code}: ${r.message}` };
  }
}

/** `data`: the driver data of the app the flow drives. Every flow, read, recovery and job of the service passes it
 *  (so tapOn refuses on SETTINGS_SENSITIVE); only the emulator lane's raw adapter checks omit it. */
export function createFlowIo(deps: { serial: string; guard: LeaseGuard; adb: AdbPort; ui: () => UiDriver; stepTimeoutMs: number; callTimeoutMs: number; data?: DriverData }): FlowIo {
  const run = async (args: string[], marker: string | RegExp | null): Promise<Result<string, UiError>> => {
    const r = await deps.adb.execOut({ serial: deps.serial, args, timeoutMs: deps.callTimeoutMs, successMarker: marker }, deps.guard);
    return r.ok ? ok(r.text) : err(adbUiError(r));
  };
  return {
    serial: deps.serial,
    guard: deps.guard,
    stepTimeoutMs: deps.stepTimeoutMs,
    ui: deps.ui,
    async openUrl(url, pkg) {
      const r = await run(['am', 'start', '-W', '-a', 'android.intent.action.VIEW', '-d', url, ...(pkg === null ? [] : ['-p', pkg])], AM_START_OK_MARKER);
      return r.ok ? ok(undefined) : r;
    },
    async launch(pkg) {
      const r = await run(['am', 'start', '-W', '-a', 'android.intent.action.MAIN', '-c', 'android.intent.category.LAUNCHER', '-p', pkg], AM_START_OK_MARKER);
      return r.ok ? ok(undefined) : r;
    },
    async key(code) {
      const r = await run(['input', 'keyevent', code], ANY_OUTPUT);
      return r.ok ? ok(undefined) : r;
    },
    async screenOn() {
      const r = await deps.adb.execOut({ serial: deps.serial, args: ['dumpsys', 'deviceidle'], timeoutMs: deps.callTimeoutMs, successMarker: DEVICEIDLE_SCREEN_MARKER }, null);
      if (!r.ok) return err(adbUiError(r));
      const on = parseScreenOn(r.text);
      return on === null ? err({ code: 'IO', message: 'mScreenOn not readable' }) : ok(on);
    },
    async screen(data) {
      const src = await deps.ui().pageSource();
      if (!src.ok) return src;
      const c = classifyScreen(src.value, data);
      return ok({ pageSource: src.value, screenClass: c.screenClass, dialogId: c.dialogId });
    },
    async tapOn(chain) {
      if (!deps.guard.isCurrent() || deps.guard.signal.aborted) return err({ code: 'LEASE_STALE', message: 'lease guard is not current' });
      if (deps.data !== undefined) {
        const src = await deps.ui().pageSource();
        if (!src.ok) return src;
        if (classifyScreen(src.value, deps.data).screenClass === 'SETTINGS_SENSITIVE') {
          return err({ code: 'IO', message: `${SENSITIVE_TAP_REFUSED}: no tap on a settings, linked-devices or account screen (spec §7.5)` });
        }
      }
      const el = await deps.ui().find(chain, { timeoutMs: deps.stepTimeoutMs });
      if (!el.ok) return el;
      return deps.ui().tap(el.value, deps.guard);
    },
  };
}
```

`v2/services/phone/src/application/flows/app-flow.ts`:

```ts
// v2/services/phone/src/application/flows/app-flow.ts — what a driver plan implements for one app (C11-3). Data and
// device steps only: the ten-step send flow, the fence, the journal and the at-most-once rule are the runner's (Task 21).
import { err, type Result } from '@jeeta/kernel';
import type { ContactAddress, NotificationRecord } from '@jeeta/contracts';
import type { DriverData } from '../../domain/apps/driver-data';
import type { ChatListRow, ThreadQueue } from '../../domain/apps/thread-queue';
import type { RecordMessage } from '../../domain/notifications/candidates';
import type { ObservedMessageInput, ThreadKeyInfo } from '../observations/ingest-observations';
import type { FlowIo } from './flow-io';

export type FlowFailureCode = 'UI_STEP_FAILED' | 'RECIPIENT_MISMATCH' | 'RECIPIENT_UNKNOWN' | 'GROUP_THREAD' | 'LEASE_LOST';
export interface FlowFailure { code: FlowFailureCode; message: string }
export const failure = (code: FlowFailureCode, message: string): Result<never, FlowFailure> => err({ code, message });

export interface ReplyTarget { recipient: ContactAddress; text: string; conversationKey: string }
export interface ReadTarget { conversationKey: string; identity: ContactAddress | null; title: string | null }
export type MessageShape = Pick<ObservedMessageInput, 'direction' | 'kind' | 'media' | 'targetText' | 'text' | 'textTruncated'>;

export interface AppFlow {
  /** The Android package this flow drives and whose notifications route to its account (plans 12/13: the account's
   *  own package; tests: the fixture app). */
  readonly packageName: string;
  readonly data: DriverData;
  /** 'prefilled': the open step puts the body into the compose field (WhatsApp wa.me; checked at VERIFY_DRAFT);
   *  'after-tap-intended': the body is typed at SET_TEXT, after TAP_INTENDED (Instagram, spec §7.5 step 7). */
  readonly textEntry: 'prefilled' | 'after-tap-intended';
  /** Gate 9 TEXT_FIDELITY: characters this app path cannot reproduce exactly (spec §7.5 "Metin sadakati"). */
  cannotReproduce(text: string): boolean;
  /** The stable thread key of a record; 'ignore' = broadcast list, community, channel or status (never written,
   *  spec §7.5); null = no stable key in this record (C11-9). */
  threadKeyOf(record: NotificationRecord): ThreadKeyInfo | 'ignore' | null;
  classifyMessage(message: RecordMessage, record: NotificationRecord): MessageShape;
  /** The passive logout signal in the same dump (spec §7.5 "Kısıtlama ekranı"). */
  isLoggedOutNotice(record: NotificationRecord): boolean;
  parseThread(pageSource: string): ThreadQueue | null;
  parseChatList(pageSource: string): ChatListRow[] | null;
  openForReply(io: FlowIo, target: ReplyTarget): Promise<Result<void, FlowFailure>>;
  openForRead(io: FlowIo, target: ReadTarget): Promise<Result<void, FlowFailure>>;
  openChatList(io: FlowIo): Promise<Result<void, FlowFailure>>;
  openListRow(io: FlowIo, row: ChatListRow): Promise<Result<void, FlowFailure>>;
  /** Contact info of the open chat, then back to the chat (WhatsApp recipient proof; weak → strong upgrade). */
  readIdentity(io: FlowIo): Promise<Result<{ identity: ContactAddress | null; title: string | null }, FlowFailure>>;
  acceptMessageRequest(io: FlowIo): Promise<Result<void, FlowFailure>>;
}
```

`v2/services/phone/src/application/ports/app-flow-registry.port.ts`:

```ts
// v2/services/phone/src/application/ports/app-flow-registry.port.ts — C11-3: one AppFlow per account package; the
// composition registers plans 12/13's drivers (production) or the fixture flow (tests). No flow = HUMAN_ONLY (C11-2).
import type { PhonePackage } from '@jeeta/contracts';
import type { AppFlow } from '../flows/app-flow';

export interface AppFlowRegistry {
  get(accountPackage: PhonePackage): AppFlow | null;
  all(): ReadonlyArray<AppFlow>;
}
```

`v2/services/phone/src/composition/flows.ts`:

```ts
// v2/services/phone/src/composition/flows.ts — the production flow registry. Plan 11 ships none (no selector is ever
// invented, spec §14 "Sıralama notları"); plan 12 appends Instagram, plan 13 WhatsApp Business (and their probe apps).
import type { PhonePackage } from '@jeeta/contracts';
import type { AppFlow } from '../application/flows/app-flow';
import type { AppFlowRegistry } from '../application/ports/app-flow-registry.port';

export interface FlowEntry { accountPackage: PhonePackage; flow: AppFlow }

export const PRODUCTION_FLOWS: ReadonlyArray<FlowEntry> = [];

export function createFlowRegistry(entries: ReadonlyArray<FlowEntry>): AppFlowRegistry {
  const byPackage = new Map(entries.map((e) => [e.accountPackage, e.flow] as const));
  return {
    get: (accountPackage) => byPackage.get(accountPackage) ?? null,
    all: () => [...new Set(byPackage.values())],
  };
}
```

`v2/services/phone/test/support/fixture-flow.ts`:

```ts
// v2/services/phone/test/support/fixture-flow.ts — the AppFlow of the fixture messaging app (Task 41's app; DeviceSim
// renders the same ids). Its Send button lives only in src/adapters/outbound/apps/send-tap.ts (plan 01c X10).
import { ok, type Result } from '@jeeta/kernel';
import type { ContactAddress, NotificationRecord } from '@jeeta/contracts';
import { failure, type AppFlow, type FlowFailure, type MessageShape, type ReadTarget, type ReplyTarget } from '../../src/application/flows/app-flow';
import type { FlowIo } from '../../src/application/flows/flow-io';
import type { ThreadKeyInfo } from '../../src/application/observations/ingest-observations';
import type { DriverData } from '../../src/domain/apps/driver-data';
import type { BubbleDelivery, ChatListRow, ThreadBubble, ThreadQueue } from '../../src/domain/apps/thread-queue';
import type { RecordMessage } from '../../src/domain/notifications/candidates';
import { flattenTree, parseUiDump, type UiNode } from '../../src/domain/ui/ui-dump';

export const FIXTURE_PKG = 'dev.jeeta.fixturechat';
export const fixtureRid = (name: string): string => `${FIXTURE_PKG}:id/${name}`;
const byId = (name: string) => [{ strategy: 'resource-id' as const, value: fixtureRid(name) }];

export const FIXTURE_DATA: DriverData = {
  packageName: FIXTURE_PKG,
  versionName: '1.0.0',
  selectors: { composeField: byId('compose'), messageList: byId('messages'), chatTitle: byId('chat_title'), infoNumber: byId('info_number'), accept: byId('accept') },
  screens: [
    { screenClass: 'CONTACT_INFO', frameResourceIds: [fixtureRid('info_number')], frameTexts: [] },
    { screenClass: 'MESSAGE_REQUEST', frameResourceIds: [fixtureRid('accept')], frameTexts: [] },
    { screenClass: 'CHAT', frameResourceIds: [fixtureRid('compose')], frameTexts: [] },
    { screenClass: 'CHAT_LIST', frameResourceIds: [fixtureRid('chat_list')], frameTexts: [] },
  ],
  dialogs: [
    { id: 'APP_NOT_RESPONDING', kind: 'KNOWN', match: { packages: ['android'], frameResourceIds: ['android:id/aerr_wait'], frameTexts: [] },
      actions: [[{ do: 'TAP', selector: [{ strategy: 'resource-id', value: 'android:id/aerr_wait' }] }], [{ do: 'TAP', selector: [{ strategy: 'resource-id', value: 'android:id/aerr_close' }] }, { do: 'RESTART_APP' }]] },
    { id: 'USB_DEBUG_OTHER_KEY', kind: 'SECURITY', match: { packages: ['com.android.systemui'], frameResourceIds: ['com.android.systemui:id/usb_debugging_prompt'], frameTexts: [] }, actions: [] },
  ],
  restrictionTexts: ['Your account has been restricted'],
  loggedOutNotificationTexts: ['You have been logged out'],
  notOnWhatsAppTexts: ['is not on the fixture app'],
  // Both containers hold customer text: the chat bubbles AND the chat list's previews (spec §7.5: the classifier and the
  // restriction detector never read customer text — a preview saying "Your account has been restricted" is not a halt).
  messageListContainerIds: [fixtureRid('messages'), fixtureRid('chat_list')],
  chatPaneResourceId: fixtureRid('messages'),
};

const digits = (a: ContactAddress): string => a.value.replace(/^\+/, '');
const nodes = (src: string): UiNode[] => { const t = parseUiDump(src); return t === null ? [] : flattenTree(t); };
const node = (all: readonly UiNode[], name: string): UiNode | undefined => all.find((n) => n.resourceId === fixtureRid(name));

export function fixtureFlow(opts: { textEntry?: 'prefilled' | 'after-tap-intended'; cannotType?: string } = {}): AppFlow {
  const textEntry = opts.textEntry ?? 'prefilled';
  const cannotType = opts.cannotType ?? '';
  const uiFail = (m: string): Result<never, FlowFailure> => failure('UI_STEP_FAILED', m);

  const notOnApp = async (io: FlowIo): Promise<boolean> => {
    const s = await io.ui().pageSource();
    return s.ok && FIXTURE_DATA.notOnWhatsAppTexts.some((t) => s.value.includes(t));
  };

  return {
    packageName: FIXTURE_PKG,
    data: FIXTURE_DATA,
    textEntry,
    cannotReproduce: (text) => [...cannotType].some((c) => text.includes(c)),
    threadKeyOf(record: NotificationRecord): ThreadKeyInfo | 'ignore' | null {
      if (record.channelId === 'status') return 'ignore';
      const m = record.shortcutId === null ? null : /^th-(\d{8,15})$/.exec(record.shortcutId);
      if (m === null || m[1] === undefined) return null;
      return {
        conversationKey: `th-${m[1]}`, keySource: 'NOTIFICATION_SHORTCUT',
        identity: record.isGroupConversation ? null : { kind: 'PHONE_E164', value: `+${m[1]}` },
        title: record.title, isGroup: record.isGroupConversation, isMessageRequest: false,
      };
    },
    classifyMessage(message: RecordMessage): MessageShape {
      const media = message.text.startsWith('📷');
      const caption = media ? message.text.replace(/^📷\s*/, '') : '';
      return {
        direction: message.own ? 'OUTBOUND' : 'INBOUND', kind: media ? 'MEDIA' : 'TEXT',
        media: media ? { kind: 'image', caption: caption === '' || caption === 'Photo' ? null : caption } : null,
        targetText: null, text: message.text, textTruncated: [...message.text].length === 1_024,
      };
    },
    isLoggedOutNotice: (record) => FIXTURE_DATA.loggedOutNotificationTexts.some((t) => (record.text ?? '').includes(t) || (record.title ?? '').includes(t)),
    parseThread(pageSource: string): ThreadQueue | null {
      const all = nodes(pageSource);
      const title = node(all, 'chat_title');
      const list = node(all, 'messages');
      if (title === undefined || list === undefined) return null;
      const number = node(all, 'chat_number')?.text ?? null;
      const bubbles: ThreadBubble[] = [];
      const perMinute = new Map<string, number>();
      let day: string | null = null;
      for (const child of list.children) {
        if (child.resourceId === fixtureRid('day')) { day = child.text; continue; }
        const direction = child.resourceId === fixtureRid('bubble_in') ? 'INBOUND' : child.resourceId === fixtureRid('bubble_out') ? 'OUTBOUND' : null;
        if (direction === null) continue;
        const [minute = null, status = '-'] = child.contentDesc.split('|');
        const k = `${day ?? ''}|${minute ?? ''}`;
        const ordinal = perMinute.get(k) ?? 0;
        perMinute.set(k, ordinal + 1);
        const media = child.text.startsWith('📷');
        bubbles.push({
          direction, kind: media ? 'MEDIA' : 'TEXT', mediaKind: media ? 'image' : null, text: child.text, textTruncated: false,
          day, minute, ordinalInMinute: ordinal, delivery: direction === 'OUTBOUND' && status !== '-' ? (status as BubbleDelivery) : null, senderLabel: null,
        });
      }
      const compose = node(all, 'compose');
      return {
        title: title.text, identity: number === null ? null : { kind: 'PHONE_E164', value: number },
        isGroup: node(all, 'chat_members') !== undefined, isMessageRequest: node(all, 'accept') !== undefined,
        bubbles, composeText: compose === undefined ? null : compose.text,
      };
    },
    parseChatList(pageSource: string): ChatListRow[] | null {
      const all = nodes(pageSource);
      if (node(all, 'chat_list') === undefined) return null;
      return all.filter((n) => n.resourceId === fixtureRid('row')).map((row) => {
        const kid = (name: string): string => row.children.find((c) => c.resourceId === fixtureRid(name))?.text ?? '';
        const number = /^\+(\d{8,15})$/.exec(row.contentDesc)?.[1];
        return {
          conversationKey: number === undefined ? null : `th-${number}`, title: kid('row_title'), previewText: kid('row_preview'),
          timeLabel: kid('row_time'), isGroup: row.children.some((c) => c.resourceId === fixtureRid('row_group')), handle: row.path,
        };
      });
    },
    async openForReply(io: FlowIo, target: ReplyTarget) {
      const text = textEntry === 'prefilled' ? `&text=${encodeURIComponent(target.text)}` : '';
      const opened = await io.openUrl(`jeetafixture://chat?phone=${digits(target.recipient)}${text}`, FIXTURE_PKG);
      if (!opened.ok) return opened.error.code === 'LEASE_STALE' ? failure('LEASE_LOST', opened.error.message) : uiFail(opened.error.message);
      if (await notOnApp(io)) return failure('RECIPIENT_UNKNOWN', 'the fixture app does not know the number');
      return ok(undefined);
    },
    async openForRead(io: FlowIo, target: ReadTarget) {
      if (target.identity !== null && target.identity.kind === 'PHONE_E164') {
        const opened = await io.openUrl(`jeetafixture://chat?phone=${digits(target.identity)}`, FIXTURE_PKG);
        return opened.ok ? ok(undefined) : uiFail(opened.error.message);
      }
      const list = await this.openChatList(io);
      if (!list.ok) return list;
      const src = await io.ui().pageSource();
      const row = src.ok ? this.parseChatList(src.value)?.find((r) => r.conversationKey === target.conversationKey || (target.title !== null && r.title === target.title)) : undefined;
      return row === undefined ? uiFail('chat list row not found') : this.openListRow(io, row);
    },
    async openChatList(io: FlowIo) {
      const opened = await io.openUrl('jeetafixture://chats', FIXTURE_PKG);
      return opened.ok ? ok(undefined) : uiFail(opened.error.message);
    },
    async openListRow(io: FlowIo, row: ChatListRow) {
      const tapped = await io.tapOn([{ strategy: 'structural', value: row.handle }]);
      return tapped.ok ? ok(undefined) : uiFail(tapped.error.message);
    },
    async readIdentity(io: FlowIo) {
      const before = await io.ui().pageSource();
      const title = before.ok ? (node(nodes(before.value), 'chat_title')?.text ?? null) : null;
      const opened = await io.tapOn(byId('chat_title'));
      if (!opened.ok) return uiFail(opened.error.message);
      const info = await io.ui().pageSource();
      const number = info.ok ? node(nodes(info.value), 'info_number')?.text : undefined;
      const back = await io.key('KEYCODE_BACK');
      if (!back.ok) return uiFail(back.error.message);
      return ok({ identity: number === undefined ? null : { kind: 'PHONE_E164' as const, value: number }, title });
    },
    async acceptMessageRequest(io: FlowIo) {
      const tapped = await io.tapOn(byId('accept'));
      return tapped.ok ? ok(undefined) : uiFail(tapped.error.message);
    },
  };
}
```

`v2/services/phone/test/support/device-sim.ts`:

```ts
// v2/services/phone/test/support/device-sim.ts — a simulated phone running the fixture messaging app: the same resource
// ids and the same adb argv as the real fixture app on the CI emulator (Task 41). Appium side = `appium`; the raw-adb
// side answers `uiautomator dump`, `input tap` and ADBKeyboard broadcasts on `adb`. Synthetic data only (spec §10.6).
import { err, ok, type Clock, type Result } from '@jeeta/kernel';
import type {
  AdbCall, AdbDeviceEntry, AdbErrorCode, AdbPort, AdbResult, LeaseGuard, NotificationPollResult, NotificationRecord,
  NotificationSource, UiDriver, UiElementRef, UiError, UiSelectorChain,
} from '@jeeta/contracts';
import { dayMinuteOf } from '../../src/domain/observations/text';
import { flattenTree, nodeAtPath, parseUiDump, resolveChain, type UiNode } from '../../src/domain/ui/ui-dump';

export const SIM_PKG = 'dev.jeeta.fixturechat';
const rid = (name: string): string => `${SIM_PKG}:id/${name}`;
const ADBKEYBOARD = 'com.android.adbkeyboard/.AdbIME';
export type SimDelivery = 'clock' | 'sent' | 'delivered' | 'read';
export interface SimMessage { direction: 'INBOUND' | 'OUTBOUND'; text: string; day: string; minute: string; timeMs: number; delivery: SimDelivery | null }
export interface SimThread { number: string; title: string; isGroup: boolean; messages: SimMessage[]; unread: number; notificationId: number; known: boolean }
export type SimScreen = { kind: 'home' } | { kind: 'list' } | { kind: 'chat'; number: string } | { kind: 'info'; number: string } | { kind: 'not-on-app' } | { kind: 'dialog' };

interface N { rid?: string; text?: string; desc?: string; cls?: string; pkg?: string; b: [number, number, number, number]; kids?: N[] }
const esc = (s: string): string => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;').replace(/\n/g, '&#10;');
function xml(roots: N[]): string {
  const w = (n: N, i: number): string => {
    const a = `index="${i}" text="${esc(n.text ?? '')}" resource-id="${n.rid ?? ''}" class="${n.cls ?? 'android.widget.TextView'}" package="${n.pkg ?? SIM_PKG}" content-desc="${esc(n.desc ?? '')}" bounds="[${n.b[0]},${n.b[1]}][${n.b[2]},${n.b[3]}]"`;
    return n.kids && n.kids.length > 0 ? `<node ${a}>${n.kids.map(w).join('')}</node>` : `<node ${a} />`;
  };
  return `<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><hierarchy rotation="0">${roots.map(w).join('')}</hierarchy>`;
}
const PNG = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0]);

export class DeviceSim {
  readonly serial = 'emulator-5554';
  readonly threads = new Map<string, SimThread>();
  screen: SimScreen = { kind: 'home' };
  compose = '';
  awake = true;
  versionName = '1.0.0';
  ime = 'com.android.inputmethod.latin/.LatinIME';
  uia2Running = false;
  appiumDown = false;
  sendMode: 'deliver' | 'clock' | 'drop' = 'deliver';
  restricted = false;
  /** The fixture app's notifications are blocked in Android's settings (the redacted `AppSettings … importance=NONE` line). */
  notificationsBlocked = false;
  /** Test knobs: a deep link for one number opens another's chat; the app alters a pre-filled draft / a typed text. */
  readonly redirects = new Map<string, string>();
  draftFilter: ((t: string) => string) | null = null;
  typeFilter: ((t: string) => string) | null = null;
  readonly delivered: Array<{ number: string; text: string }> = [];
  readonly adb: AdbPort;
  readonly appium: UiDriver;
  readonly notifications: NotificationSource;
  private nextNotification = 1;
  private failPoll: 'MARKER_MISSING' | 'TIMEOUT' | 'DEVICE_UNAVAILABLE' | 'PARSE_FAILED' | null = null;

  constructor(private readonly clock: Clock, readonly timeZone = 'Europe/Istanbul') {
    this.adb = new SimAdb(this);
    this.appium = new SimAppium(this);
    this.notifications = { poll: (_serial, packages) => Promise.resolve(this.poll(packages)) };
  }

  /** A contact the fixture app knows (saved under `title`; unsaved contacts show the number). */
  contact(number: string, title?: string): SimThread {
    const existing = this.threads.get(number);
    if (existing) return existing;
    const t: SimThread = { number, title: title ?? number, isGroup: false, messages: [], unread: 0, notificationId: this.nextNotification++, known: true };
    this.threads.set(number, t);
    return t;
  }
  customerWrites(number: string, text: string, opts: { group?: boolean } = {}): void {
    const t = this.contact(number);
    if (opts.group === true) t.isGroup = true;
    t.messages.push(this.message('INBOUND', text, null));
    if (!(this.screen.kind === 'chat' && this.screen.number === number)) t.unread++;   // an open chat posts no notification
  }
  /** The business owner writes on the phone, outside v2 (a foreign echo, spec §7.5). */
  ownerWrites(number: string, text: string): void {
    this.contact(number).messages.push(this.message('OUTBOUND', text, 'delivered'));
    this.delivered.push({ number, text });
  }
  showUnknownDialog(): void { this.screen = { kind: 'dialog' }; }
  failNextNotificationPoll(code: 'MARKER_MISSING' | 'TIMEOUT' | 'DEVICE_UNAVAILABLE' | 'PARSE_FAILED'): void { this.failPoll = code; }

  private message(direction: 'INBOUND' | 'OUTBOUND', text: string, delivery: SimDelivery | null): SimMessage {
    const timeMs = this.clock.wallNow().getTime();
    const dm = dayMinuteOf(timeMs, this.timeZone);
    return { direction, text, day: dm.day, minute: dm.minute, timeMs, delivery };
  }

  private poll(packages: readonly string[]): NotificationPollResult {
    if (this.failPoll !== null) { const code = this.failPoll; this.failPoll = null; return { ok: false, code, message: 'simulated', durationMs: 1 }; }
    if (!packages.some((p) => SIM_PKG.includes(p))) return { ok: true, records: [], durationMs: 1 };
    const records: NotificationRecord[] = [];
    for (const t of this.threads.values()) {
      if (t.unread === 0) continue;
      const inbound = t.messages.filter((m) => m.direction === 'INBOUND').slice(-Math.min(t.unread, 25));
      const last = inbound[inbound.length - 1];
      if (!last) continue;
      const d = t.number.replace(/^\+/, '');
      records.push({
        key: `0|${SIM_PKG}|${t.notificationId}|th-${d}|10123`, packageName: SIM_PKG, userId: 0, postedAtMs: last.timeMs, whenMs: last.timeMs,
        channelId: 'msgs', category: 'msg', isGroupSummary: false, isGroupConversation: t.isGroup, shortcutId: `th-${d}`, tag: `th-${d}`,
        title: t.title, conversationTitle: null, text: last.text, selfDisplayName: 'Ben',
        messages: inbound.map((m) => ({ text: m.text, timeMs: m.timeMs, sender: t.title, senderKey: t.number })), extras: {},
      });
    }
    return { ok: true, records, durationMs: 1 };
  }

  pageSource(): string {
    const frame = (kids: N[], pkg = SIM_PKG): N => ({ cls: 'android.widget.FrameLayout', pkg, b: [0, 0, 1080, 2400], kids });
    if (this.restricted) return xml([frame([{ rid: rid('banner'), text: 'Your account has been restricted', b: [0, 100, 1080, 200] }])]);
    switch (this.screen.kind) {
      case 'home': return xml([frame([{ rid: 'com.android.launcher3:id/workspace', pkg: 'com.android.launcher3', b: [0, 0, 1080, 2400] }], 'com.android.launcher3')]);
      case 'dialog': return xml([frame([{ rid: 'android:id/alertTitle', text: 'Something happened', pkg: 'android', b: [100, 900, 980, 1000] },
        { rid: 'android:id/button1', text: 'OK', pkg: 'android', b: [700, 1300, 980, 1400] }], 'android')]);
      case 'not-on-app': return xml([frame([{ rid: rid('not_on_app'), text: 'The number is not on the fixture app.', b: [100, 900, 980, 1000] },
        { rid: rid('not_on_app_ok'), text: 'OK', b: [700, 1300, 980, 1400] }])]);
      case 'list': {
        const rows: N[] = [...this.threads.values()].filter((t) => t.messages.length > 0).map((t, i) => {
          const last = t.messages[t.messages.length - 1];
          const y = 300 + i * 150;
          return { rid: rid('row'), desc: t.number, cls: 'android.widget.LinearLayout', b: [0, y, 1080, y + 150], kids: [
            { rid: rid('row_title'), text: t.title, b: [0, y, 800, y + 70] }, { rid: rid('row_preview'), text: last?.text ?? '', b: [0, y + 70, 800, y + 150] },
            { rid: rid('row_time'), text: last?.minute ?? '', b: [800, y, 1080, y + 70] }, ...(t.isGroup ? [{ rid: rid('row_group'), text: 'group', b: [800, y + 70, 1080, y + 150] } as N] : []),
          ] };
        });
        return xml([frame([{ rid: rid('screen_title'), text: 'Chats', b: [0, 100, 1080, 200] }, { rid: rid('chat_list'), cls: 'android.widget.LinearLayout', b: [0, 300, 1080, 2400], kids: rows }])]);
      }
      case 'info': {
        const t = this.threads.get(this.screen.number);
        return xml([frame([{ rid: rid('info_title'), text: 'Contact info', b: [0, 100, 1080, 200] }, { rid: rid('info_number'), text: t?.number ?? '', b: [0, 300, 1080, 400] }])]);
      }
      case 'chat': {
        const t = this.threads.get(this.screen.number);
        const kids: N[] = [];
        let day: string | null = null;
        let y = 300;
        for (const m of t?.messages ?? []) {
          if (m.day !== day) { day = m.day; kids.push({ rid: rid('day'), text: m.day, b: [0, y, 1080, y + 40] }); y += 40; }
          kids.push({ rid: rid(m.direction === 'INBOUND' ? 'bubble_in' : 'bubble_out'), text: m.text, desc: `${m.minute}|${m.delivery ?? '-'}`, b: [0, y, 1080, y + 60] });
          y += 60;
        }
        const header: N[] = [{ rid: rid('chat_title'), text: t?.title ?? '', b: [0, 100, 900, 200] }];
        if (t && t.title === t.number) header.push({ rid: rid('chat_number'), text: t.number, b: [0, 200, 900, 250] });
        if (t?.isGroup) header.push({ rid: rid('chat_members'), text: '3 participants', b: [900, 100, 1080, 200] });
        return xml([frame([...header, { rid: rid('messages'), cls: 'android.widget.LinearLayout', b: [0, 300, 1080, 2100], kids },
          { rid: rid('compose'), text: this.compose, cls: 'android.widget.EditText', b: [0, 2200, 900, 2300] },
          { rid: rid('send'), desc: 'Send', cls: 'android.widget.Button', b: [900, 2200, 1080, 2300] }])]);
      }
    }
  }

  // ── what a tap or a typed text does (shared by both backends) ─────────────────────────────
  /** true when the node has an action (a tap on a child view reaches its clickable ancestor, as on Android). */
  tapNode(n: UiNode): boolean {
    if (n.resourceId === rid('send')) { this.send(); return true; }
    if (n.resourceId === rid('chat_title') && this.screen.kind === 'chat') { this.screen = { kind: 'info', number: this.screen.number }; return true; }
    if (n.resourceId === rid('row')) { this.openChat(n.contentDesc, null); return true; }
    if (n.resourceId === 'android:id/button1' || n.resourceId === rid('not_on_app_ok')) { this.screen = { kind: 'list' }; return true; }
    return false;
  }
  typeInto(n: UiNode, text: string): void { if (n.resourceId === rid('compose')) this.compose = this.typeFilter ? this.typeFilter(text) : text; }
  openChat(number: string, prefill: string | null): void {
    const target = this.redirects.get(number) ?? number;
    const t = this.threads.get(target);
    if (!t || !t.known) { this.screen = { kind: 'not-on-app' }; return; }
    this.screen = { kind: 'chat', number: target };
    t.unread = 0;                                     // opening the chat reads it and clears the notification
    if (prefill !== null) this.compose = this.draftFilter ? this.draftFilter(prefill) : prefill;
  }
  back(): void {
    switch (this.screen.kind) {
      case 'info': this.screen = { kind: 'chat', number: this.screen.number }; return;
      case 'chat': case 'dialog': case 'not-on-app': this.screen = { kind: 'list' }; return;
      default: this.screen = { kind: 'home' };
    }
  }
  private send(): void {
    if (this.screen.kind !== 'chat' || this.compose === '' || this.sendMode === 'drop') return;
    const number = this.screen.number;
    this.contact(number).messages.push(this.message('OUTBOUND', this.compose, this.sendMode === 'clock' ? 'clock' : 'sent'));
    if (this.sendMode === 'deliver') this.delivered.push({ number, text: this.compose });
    this.compose = '';
  }
  /** Every node under (x, y), outermost first. */
  nodesAt(x: number, y: number): UiNode[] {
    const tree = parseUiDump(this.pageSource());
    if (tree === null) return [];
    return flattenTree(tree).filter((n) => n.bounds !== null && x >= n.bounds.x && x < n.bounds.x + n.bounds.w && y >= n.bounds.y && y < n.bounds.y + n.bounds.h);
  }
  tapAt(x: number, y: number): void {
    const hits = this.nodesAt(x, y);
    for (let i = hits.length - 1; i >= 0; i--) { const n = hits[i]; if (n !== undefined && this.tapNode(n)) return; }
  }
}

class SimAppium implements UiDriver {
  readonly backend = 'appium' as const;
  private session = false;
  constructor(private readonly sim: DeviceSim) {}
  private dead(): Result<never, UiError> | null {
    if (this.sim.appiumDown) { const was = this.session; this.session = false; return err({ code: was ? 'SESSION_LOST' : 'BACKEND_DOWN', message: 'simulated Appium is down' }); }
    return this.session ? null : err({ code: 'BACKEND_DOWN', message: 'no session' });
  }
  ensureSession(): Promise<Result<void, UiError>> {
    if (this.sim.appiumDown) return Promise.resolve(err({ code: 'BACKEND_DOWN', message: 'connect ECONNREFUSED 127.0.0.1:4723' }));
    this.session = true;
    this.sim.uia2Running = true;
    return Promise.resolve(ok(undefined));
  }
  endSession(): Promise<void> { this.session = false; this.sim.uia2Running = false; return Promise.resolve(); }
  pageSource(): Promise<Result<string, UiError>> { return Promise.resolve(this.dead() ?? ok(this.sim.pageSource())); }
  find(chain: UiSelectorChain): Promise<Result<UiElementRef, UiError>> {
    const d = this.dead();
    if (d) return Promise.resolve(d);
    const tree = parseUiDump(this.sim.pageSource());
    const hit = tree === null ? { kind: 'NOT_FOUND' as const } : resolveChain(tree, chain);
    if (hit.kind === 'AMBIGUOUS') return Promise.resolve(err({ code: 'AMBIGUOUS', message: `${hit.count}` }));
    if (hit.kind === 'NOT_FOUND' || hit.node.bounds === null) return Promise.resolve(err({ code: 'NOT_FOUND', message: chain.map((s) => s.value).join('|') }));
    return Promise.resolve(ok({ backend: 'appium', handle: hit.node.path, bounds: hit.node.bounds }));
  }
  private at(el: UiElementRef): UiNode | null {
    const tree = parseUiDump(this.sim.pageSource());
    return tree === null ? null : nodeAtPath(tree, el.handle);
  }
  setText(el: UiElementRef, text: string, guard: LeaseGuard): Promise<Result<void, UiError>> {
    if (!guard.isCurrent() || guard.signal.aborted) return Promise.resolve(err({ code: 'LEASE_STALE', message: 'stale' }));
    const d = this.dead();
    if (d) return Promise.resolve(d);
    const n = this.at(el);
    if (n === null) return Promise.resolve(err({ code: 'NOT_FOUND', message: el.handle }));
    this.sim.typeInto(n, text);
    return Promise.resolve(ok(undefined));
  }
  readText(el: UiElementRef): Promise<Result<string, UiError>> {
    const d = this.dead();
    if (d) return Promise.resolve(d);
    const n = this.at(el);
    return Promise.resolve(n === null ? err({ code: 'NOT_FOUND', message: el.handle }) : ok(n.text));
  }
  tap(el: UiElementRef, guard: LeaseGuard): Promise<Result<void, UiError>> {
    if (!guard.isCurrent() || guard.signal.aborted) return Promise.resolve(err({ code: 'LEASE_STALE', message: 'stale' }));
    const d = this.dead();
    if (d) return Promise.resolve(d);
    const n = this.at(el);
    if (n === null) return Promise.resolve(err({ code: 'NOT_FOUND', message: el.handle }));
    this.sim.tapNode(n);
    return Promise.resolve(ok(undefined));
  }
  screenshotPng(): Promise<Result<Uint8Array, UiError>> { return Promise.resolve(this.dead() ?? ok(PNG)); }
}

const text = (t: string): AdbResult => ({ ok: true, stdout: new TextEncoder().encode(t), text: t, durationMs: 1 });
const fail = (code: AdbErrorCode, message: string): AdbResult => ({ ok: false, code, message, durationMs: 1 });

class SimAdb implements AdbPort {
  readonly calls: Array<readonly string[]> = [];
  constructor(private readonly sim: DeviceSim) {}
  serverVersion(): Promise<AdbResult> { return Promise.resolve(text('0029')); }
  listDevices(): Promise<{ ok: true; devices: AdbDeviceEntry[]; durationMs: number }> {
    return Promise.resolve({ ok: true, devices: [{ serial: this.sim.serial, state: 'device', model: 'sdk_gphone64_x86_64' }], durationMs: 1 });
  }
  reconnect(): Promise<AdbResult> { return Promise.resolve(text('reconnecting emulator-5554 [device]')); }
  reboot(_s: string, _t: number, guard: LeaseGuard): Promise<AdbResult> { return Promise.resolve(guard.isCurrent() ? text('') : fail('LEASE_STALE', 'stale')); }
  forceStop(_s: string, pkg: string, guard: LeaseGuard): Promise<AdbResult> {
    if (!guard.isCurrent()) return Promise.resolve(fail('LEASE_STALE', 'stale'));
    if (pkg.startsWith('io.appium.uiautomator2.server')) this.sim.uia2Running = false;
    return Promise.resolve(text(''));
  }
  execOut(call: AdbCall & { serial: string }, guard: LeaseGuard | null): Promise<AdbResult> {
    const a = call.args;
    this.calls.push([...a]);
    if (guard !== null && (!guard.isCurrent() || guard.signal.aborted)) return Promise.resolve(fail('LEASE_STALE', 'stale'));
    const answer = this.answer(a);
    if (!answer.ok) return Promise.resolve(answer);
    const m = call.successMarker;
    const present = m === null ? answer.stdout.length > 0 : typeof m === 'string' ? answer.text.includes(m) : m.test(answer.text);
    return Promise.resolve(present ? answer : fail('MARKER_MISSING', 'marker missing'));
  }
  private answer(a: readonly string[]): AdbResult {
    const s = this.sim;
    const cmd = a.join(' ');
    if (cmd === 'uiautomator dump /dev/tty') return s.uia2Running ? text('ERROR: could not get idle state.') : text(`${s.pageSource()}UI hierchary dumped to: /dev/tty\n`);
    if (a[0] === 'dumpsys' && a[1] === 'notification' && a[2] === 'p' && a.length === 4) {   // the redacted per-package dump (no --noredact)
      return text(`Current Notification Manager state (filtered to '${a[3] ?? ''}'):\n    AppSettings: ${a[3] ?? ''} (10123) importance=${s.notificationsBlocked ? 'NONE' : 'DEFAULT'} userSet=true\n`);
    }
    if (a[0] === 'input' && a[1] === 'tap') { s.tapAt(Number(a[2]), Number(a[3])); return text(''); }
    if (a[0] === 'input' && a[1] === 'keyevent') {
      if (a[2] === 'KEYCODE_BACK') s.back(); else if (a[2] === 'KEYCODE_HOME') s.screen = { kind: 'home' }; else if (a[2] === 'KEYCODE_WAKEUP') s.awake = true;
      return text('');
    }
    if (a[0] === 'am' && a[1] === 'broadcast') {
      if (s.ime !== ADBKEYBOARD) return text('Broadcasting: Intent\nBroadcast completed: result=0\n');   // no receiver: nothing typed
      if (a[3] === 'ADB_CLEAR_TEXT') s.compose = '';
      if (a[3] === 'ADB_INPUT_B64') { const typed = Buffer.from(a[6] ?? '', 'base64').toString('utf8'); s.compose += s.typeFilter ? s.typeFilter(typed) : typed; }
      return text('Broadcasting: Intent\nBroadcast completed: result=0\n');
    }
    if (a[0] === 'am' && a[1] === 'start') {
      const d = a.indexOf('-d');
      const url = d >= 0 ? new URL(a[d + 1] ?? '') : null;
      if (url === null) { s.screen = { kind: 'list' }; return text('Starting: Intent\nStatus: ok\n'); }
      if (url.host === 'chats') s.screen = { kind: 'list' };
      else if (url.host === 'chat') s.openChat(`+${url.searchParams.get('phone') ?? ''}`, url.searchParams.get('text'));
      return text('Starting: Intent\nStatus: ok\nLaunchState: WARM\n');
    }
    if (cmd === 'dumpsys deviceidle') return text(`  mState=ACTIVE\n  mScreenOn=${String(s.awake)}\n`);
    if (a[0] === 'dumpsys' && a[1] === 'package') return text(`Packages:\n  Package [${a[2] ?? ''}] (1a2b3c):\n    versionCode=1 minSdk=26 targetSdk=34\n    versionName=${s.versionName}\n`);
    if (cmd === 'settings get secure default_input_method') return text(`${s.ime}\n`);
    if (a[0] === 'ime' && a[1] === 'set') { s.ime = a[2] ?? s.ime; return text(`Input method ${a[2] ?? ''} selected for user #0\n`); }
    if (a[0] === 'ime' && a[1] === 'enable') return text(`Input method ${a[2] ?? ''}: now enabled for user #0\n`);
    if (cmd === 'ime reset') { s.ime = 'com.android.inputmethod.latin/.LatinIME'; return text(''); }
    if (a[0] === 'am' && a[1] === 'force-stop') { if ((a[2] ?? '').startsWith('io.appium.uiautomator2.server')) s.uia2Running = false; return text(''); }
    if (a[0] === 'pidof') return text('');
    if (cmd === 'screencap -p') return { ok: true, stdout: PNG, text: '', durationMs: 1 };
    return fail('SPAWN_FAILED', `the simulated phone has no answer for: ${cmd}`);
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows/flow-io && pnpm exec tsc -b services/phone`
Expected: `Tests: 7 passed, 7 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/flows v2/services/phone/src/application/ports/app-flow-registry.port.ts v2/services/phone/src/composition/flows.ts \
  v2/services/phone/test/support/device-sim.ts v2/services/phone/test/support/fixture-flow.ts \
  && git commit -m "feat(v2-phone): add the app-flow surface, the flow registry and the simulated fixture phone"
```

### Task 20: The UI backend manager (Appium primary, raw adb fallback, the switch rule, the return hysteresis)

**Files:**
- Create: `v2/services/phone/src/application/ui/ui-backend-manager.ts`
- Test: `v2/services/phone/src/application/ui/ui-backend-manager.spec.ts`

**Interfaces:**
- Consumes: `UiDriver`, `UiError`, `AdbPort`, `LeaseGuard`, `UI_AUTOMATION_STATES`, `PHONE_LIMITS` (`appiumReturnHealthyStreak`) from `@jeeta/contracts`; `AppiumServerProbe` (plan 05, `application/ports/appium-server.port.ts`); `DeviceLease.tryAcquire` (Task 13; the `K2_CHECK` holder of the return check); `adbUiError` (Task 19); test: `DeviceSim` (Task 19), `RawAdbUiDriver` (Task 16), `FakeAppium` (plan 05, `test/fakes/fake-host.fake.ts`).
- Produces: `type UiAutomationState = (typeof UI_AUTOMATION_STATES)[number]`; `UIAUTOMATOR2_PACKAGES = ['io.appium.uiautomator2.server', 'io.appium.uiautomator2.server.test']`; `ADB_KEYBOARD_ID = 'com.android.adbkeyboard/.AdbIME'`; `interface BackendEvent { step: 'BACKEND_SWITCH' | 'IME_RESET'; code: string }`; `class UiBackendManager { constructor(deps: { appium: UiDriver; raw: UiDriver; adb: AdbPort; appiumStatus: AppiumServerProbe; clock: Clock; callTimeoutMs: number; onEvent?: (e: BackendEvent) => void }); state(): UiAutomationState; current(): UiDriver; switchesLastHour(): number; ensure(serial: string, guard: LeaseGuard | null): Promise<Result<UiDriver, UiError>>; switchToRaw(serial: string, guard: LeaseGuard, reason: string): Promise<Result<UiDriver, UiError>>; resetIme(serial: string, guard: LeaseGuard): Promise<Result<void, UiError>>; checkReturn(serial: string, lease: Pick<DeviceLease, 'tryAcquire'>): Promise<BackendReturnCheck> }`; `type BackendReturnCheck = 'NOT_ON_RAW' | 'BUSY' | 'FAILED' | 'COUNTED' | 'RETURNED'`.

Spec §7.5 "Otomasyon yığını", the switch rule; contracts §6.5(e) "UiAutomation backend switch", D202. Android admits one
UiAutomation client: before raw adb the two Appium server packages are force-stopped, `uiautomator dump` is verified,
and ADBKeyboard is enabled and selected (only on this path). `resetIme` is what every flow's `finally` and the restart
recovery call (journal `IME_RESET`). The return to Appium needs `PHONE_LIMITS.appiumReturnHealthyStreak` (3) consecutive
checks, taken by the 60 s ticker `phone.backend-return` (Task 37), at which an Appium **session** could be established
(spec §7.5 "art arda sağlıklı oturum kurulabildikten sonra"; D202, D320): a healthy `GET /status` of the host's Appium
server is not a session and never counts on its own (it only spares the phone a check that cannot succeed). A check
takes the `K2_CHECK` lease, opens a session, reads the page source, ends the session and force-stops the two
uiautomator2 packages again — raw adb stays the backend until the streak is complete, and its `uiautomator dump` needs
the device's one UiAutomation client back. A busy lease is no check (the streak neither grows nor resets); a failed
session resets it. After the third the next flow's `ensure` opens the session, and a failure there switches back at
once. Every switch is
reported through `onEvent` (the composition journals it as `BACKEND_SWITCH`, Task 37) and counted for the
`phone.ui-automation` metric `backendSwitches1h` (C11-12). Mid-flow switching (resume before `TAP_INTENDED`, read and
close after it) is the flow runner's (Task 21); this class only performs the switch.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/ui/ui-backend-manager.spec.ts`:

```ts
// v2/services/phone/src/application/ui/ui-backend-manager.spec.ts
import { FakeClock } from '@jeeta/kernel';
import type { LeaseGuard } from '@jeeta/contracts';
import { FakeAppium } from '../../../test/fakes/fake-host.fake';
import { DeviceSim } from '../../../test/support/device-sim';
import { RawAdbUiDriver } from '../../adapters/outbound/adb/raw-adb-ui-driver.adapter';
import { DeviceLease } from '../lease/device-lease';
import { ADB_KEYBOARD_ID, UiBackendManager, type BackendEvent } from './ui-backend-manager';

const live = (): LeaseGuard => ({ token: 't:1', signal: new AbortController().signal, isCurrent: () => true });
function rig() {
  const clock = new FakeClock('2026-10-02T10:00:00.000Z');
  const sim = new DeviceSim(clock);
  const status = new FakeAppium();
  const events: BackendEvent[] = [];
  const raw = new RawAdbUiDriver({ adb: sim.adb, dumpTimeoutMs: 1_000, callTimeoutMs: 1_000, pollMs: 1 });
  const manager = new UiBackendManager({ appium: sim.appium, raw, adb: sim.adb, appiumStatus: status, clock, callTimeoutMs: 1_000, onEvent: (e) => { events.push(e); } });
  const lease = new DeviceLease({ clock, scheduler: clock, bootId: 'b' });
  return { clock, sim, status, events, manager, lease };
}

describe('UiBackendManager (spec §7.5 switch rule, D202)', () => {
  it('uses Appium while it can open a session', async () => {
    const { sim, manager } = rig();
    const r = await manager.ensure(sim.serial, live());
    expect(r.ok && r.value.backend).toBe('appium');
    expect(manager.state()).toBe('appium');
    expect(sim.uia2Running).toBe(true);
  });

  it('switching force-stops both Appium server packages, proves the UI dump and selects ADBKeyboard first', async () => {
    const { sim, manager, events } = rig();
    await manager.ensure(sim.serial, live());
    sim.appiumDown = true;
    const r = await manager.ensure(sim.serial, live());
    expect(r.ok && r.value.backend).toBe('raw-adb');
    expect(sim.uia2Running).toBe(false);
    expect(sim.ime).toBe(ADB_KEYBOARD_ID);
    expect(manager.state()).toBe('raw-adb');
    expect(events).toEqual([{ step: 'BACKEND_SWITCH', code: 'appium->raw-adb:BACKEND_DOWN' }]);
    expect(manager.switchesLastHour()).toBe(1);
  });

  it('on raw adb a text reaches the compose field exactly; the IME reset restores the user keyboard', async () => {
    const { sim, manager, events } = rig();
    sim.appiumDown = true;
    sim.contact('+905000000001', 'Kaya');
    const ui = await manager.ensure(sim.serial, live());
    if (!ui.ok) throw new Error(ui.error.message);
    sim.openChat('+905000000001', null);
    const field = await ui.value.find([{ strategy: 'resource-id', value: 'dev.jeeta.fixturechat:id/compose' }], { timeoutMs: 100 });
    if (!field.ok) throw new Error(field.error.message);
    const text = "Teşekkürler 🙏 $(id); 'a' & \"b\"";
    expect(await ui.value.setText(field.value, text, live())).toEqual({ ok: true, value: undefined });
    expect(sim.compose).toBe(text);
    expect(await manager.resetIme(sim.serial, live())).toEqual({ ok: true, value: undefined });
    expect(sim.ime).not.toBe(ADB_KEYBOARD_ID);
    expect(events.at(-1)).toEqual({ step: 'IME_RESET', code: 'RESET' });
  });

  it('returns to Appium only after 3 consecutive checks that established a session; /status alone never counts (D202, D320)', async () => {
    const { sim, status, manager, events, lease } = rig();
    sim.appiumDown = true;
    await manager.ensure(sim.serial, live());
    status.up = false;
    expect(await manager.checkReturn(sim.serial, lease)).toBe('FAILED');      // no server: nothing on the phone is touched
    status.up = true;                                                          // the host's Appium answers /status …
    for (let i = 0; i < 3; i++) expect(await manager.checkReturn(sim.serial, lease)).toBe('FAILED');   // … but no session opens
    expect(manager.state()).toBe('raw-adb');
    sim.appiumDown = false;
    expect(await manager.checkReturn(sim.serial, lease)).toBe('COUNTED');
    expect(sim.uia2Running).toBe(false);          // session ended, uiautomator2 force-stopped: raw adb's dump keeps working
    expect(lease.current()).toBeNull();           // the K2_CHECK grant is released
    expect(await manager.checkReturn(sim.serial, lease)).toBe('COUNTED');
    sim.appiumDown = true;
    expect(await manager.checkReturn(sim.serial, lease)).toBe('FAILED');      // one failed session restarts the count
    sim.appiumDown = false;
    const held = lease.tryAcquire({ holder: 'REPLY' });
    expect(await manager.checkReturn(sim.serial, lease)).toBe('BUSY');        // a busy lease is no check: the count stays
    held?.release();
    expect(await manager.checkReturn(sim.serial, lease)).toBe('COUNTED');
    expect(await manager.checkReturn(sim.serial, lease)).toBe('COUNTED');
    expect(manager.state()).toBe('raw-adb');
    expect(await manager.checkReturn(sim.serial, lease)).toBe('RETURNED');
    expect(manager.state()).toBe('appium');
    expect(events.at(-1)).toEqual({ step: 'BACKEND_SWITCH', code: 'raw-adb->appium:HEALTHY_STREAK' });
    expect(await manager.checkReturn(sim.serial, lease)).toBe('NOT_ON_RAW');
    const r = await manager.ensure(sim.serial, live());
    expect(r.ok && r.value.backend).toBe('appium');
  });

  it('with no lease it never switches (switching changes the device); both backends gone is "down"', async () => {
    const { sim, manager } = rig();
    sim.appiumDown = true;
    expect(await manager.ensure(sim.serial, null)).toMatchObject({ ok: false, error: { code: 'BACKEND_DOWN' } });
    expect(manager.state()).toBe('down');
    sim.uia2Running = true;   // the dump cannot run while a UiAutomation client holds the device
    const stale: LeaseGuard = { token: 't:0', signal: new AbortController().signal, isCurrent: () => false };
    expect(await manager.ensure(sim.serial, stale)).toMatchObject({ ok: false, error: { code: 'LEASE_STALE' } });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/ui`
Expected: FAIL with `Cannot find module './ui-backend-manager'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/ui/ui-backend-manager.ts`:

```ts
// v2/services/phone/src/application/ui/ui-backend-manager.ts — spec §7.5 "Otomasyon yığını": Appium 3 + UiAutomator2
// primary, raw adb + ADBKeyboard fallback; one UiAutomation client at a time; the return is hysteretic (D202).
import { err, ok, type Clock, type Result } from '@jeeta/kernel';
import { PHONE_LIMITS, type AdbPort, type LeaseGuard, type UI_AUTOMATION_STATES, type UiDriver, type UiError } from '@jeeta/contracts';
import { adbUiError } from '../flows/flow-io';
import type { DeviceLease } from '../lease/device-lease';
import type { AppiumServerProbe } from '../ports/appium-server.port';

export type UiAutomationState = (typeof UI_AUTOMATION_STATES)[number];
/** What one phone.backend-return check found (D202, D320). */
export type BackendReturnCheck = 'NOT_ON_RAW' | 'BUSY' | 'FAILED' | 'COUNTED' | 'RETURNED';
export const UIAUTOMATOR2_PACKAGES = ['io.appium.uiautomator2.server', 'io.appium.uiautomator2.server.test'] as const;
export const ADB_KEYBOARD_ID = 'com.android.adbkeyboard/.AdbIME';
export interface BackendEvent { step: 'BACKEND_SWITCH' | 'IME_RESET'; code: string }

const ANY_OUTPUT = /[\s\S]*/;
const HOUR_MS = 3_600_000;

export class UiBackendManager {
  private mode: UiAutomationState = 'appium';
  private streak = 0;
  private switches: number[] = [];

  constructor(private readonly deps: {
    appium: UiDriver; raw: UiDriver; adb: AdbPort; appiumStatus: AppiumServerProbe; clock: Clock; callTimeoutMs: number;
    onEvent?: (e: BackendEvent) => void;
  }) {}

  state(): UiAutomationState { return this.mode; }
  current(): UiDriver { return this.mode === 'raw-adb' ? this.deps.raw : this.deps.appium; }
  switchesLastHour(): number {
    const from = this.deps.clock.monotonicMs() - HOUR_MS;
    this.switches = this.switches.filter((at) => at >= from);
    return this.switches.length;
  }

  /** A usable backend for the next flow. Without a guard nothing on the device may change, so no switch happens. */
  async ensure(serial: string, guard: LeaseGuard | null): Promise<Result<UiDriver, UiError>> {
    if (guard !== null && (!guard.isCurrent() || guard.signal.aborted)) return err({ code: 'LEASE_STALE', message: 'lease guard is not current' });
    if (this.mode !== 'raw-adb') {
      const a = await this.deps.appium.ensureSession(serial);
      if (a.ok) { this.mode = 'appium'; return ok(this.deps.appium); }
      if (guard === null) { this.mode = 'down'; return err(a.error); }
      return this.switchToRaw(serial, guard, a.error.code);
    }
    const r = await this.deps.raw.ensureSession(serial);
    if (!r.ok) { this.mode = 'down'; return err(r.error); }
    if (guard !== null) {
      const k = await this.selectAdbKeyboard(serial, guard);
      if (!k.ok) return k;
    }
    return ok(this.deps.raw);
  }

  /** The switch rule (spec §7.5): stop Appium's server packages, prove the dump, select ADBKeyboard, continue. */
  async switchToRaw(serial: string, guard: LeaseGuard, reason: string): Promise<Result<UiDriver, UiError>> {
    if (!guard.isCurrent() || guard.signal.aborted) return err({ code: 'LEASE_STALE', message: 'lease guard is not current' });
    await this.deps.appium.endSession();
    for (const pkg of UIAUTOMATOR2_PACKAGES) {
      const stopped = await this.deps.adb.forceStop(serial, pkg, guard);
      if (!stopped.ok && (stopped.code === 'LEASE_STALE' || stopped.code === 'ABORTED')) return err(adbUiError(stopped));
    }
    const dump = await this.deps.raw.ensureSession(serial);
    if (!dump.ok) { this.mode = 'down'; return err(dump.error); }
    const k = await this.selectAdbKeyboard(serial, guard);
    if (!k.ok) { this.mode = 'down'; return k; }
    const from = this.mode;
    this.mode = 'raw-adb';
    this.streak = 0;
    this.switches.push(this.deps.clock.monotonicMs());
    this.deps.onEvent?.({ step: 'BACKEND_SWITCH', code: `${from}->raw-adb:${reason}` });
    return ok(this.deps.raw);
  }

  /** Every flow's finally and the restart recovery: ADBKeyboard never stays selected (spec §7.5). */
  async resetIme(serial: string, guard: LeaseGuard): Promise<Result<void, UiError>> {
    const now = await this.imeNow(serial);
    if (!now.ok) return now;
    if (now.value !== ADB_KEYBOARD_ID) return ok(undefined);
    const reset = await this.deps.adb.execOut({ serial, args: ['ime', 'reset'], timeoutMs: this.deps.callTimeoutMs, successMarker: ANY_OUTPUT }, guard);
    if (!reset.ok) return err(adbUiError(reset));
    const after = await this.imeNow(serial);
    if (!after.ok) return after;
    if (after.value === ADB_KEYBOARD_ID) return err({ code: 'IO', message: 'ime reset left ADBKeyboard selected' });
    this.deps.onEvent?.({ step: 'IME_RESET', code: 'RESET' });
    return ok(undefined);
  }

  /**
   * The 60 s ticker phone.backend-return (Task 37; spec §7.5 "art arda sağlıklı oturum kurulabildikten sonra"; D202,
   * D320). A check counts only when an Appium session could be established: under a K2_CHECK grant it opens a session,
   * reads the page source, ends the session and force-stops the two uiautomator2 packages, so raw adb (still the
   * backend until the streak is complete) gets the device's one UiAutomation client back. A /status that is down fails
   * the check without touching the phone; a /status that is up is not a session and proves nothing by itself.
   */
  async checkReturn(serial: string, lease: Pick<DeviceLease, 'tryAcquire'>): Promise<BackendReturnCheck> {
    if (this.mode === 'appium') { this.streak = 0; return 'NOT_ON_RAW'; }
    const s = await this.deps.appiumStatus.status(this.deps.callTimeoutMs);
    if (!s.up) { this.streak = 0; return 'FAILED'; }
    const grant = lease.tryAcquire({ holder: 'K2_CHECK' });
    if (grant === null) return 'BUSY';                       // not a check: the streak neither grows nor resets
    let established = false;
    try {
      const opened = await this.deps.appium.ensureSession(serial);
      established = opened.ok && (await this.deps.appium.pageSource()).ok;
    } finally {
      await this.deps.appium.endSession();
      for (const pkg of UIAUTOMATOR2_PACKAGES) await this.deps.adb.forceStop(serial, pkg, grant);
      grant.release();
    }
    if (!established) { this.streak = 0; return 'FAILED'; }
    this.streak++;
    if (this.streak < PHONE_LIMITS.appiumReturnHealthyStreak) return 'COUNTED';
    const from = this.mode;
    this.mode = 'appium';
    this.streak = 0;
    await this.deps.raw.endSession();
    this.switches.push(this.deps.clock.monotonicMs());
    this.deps.onEvent?.({ step: 'BACKEND_SWITCH', code: `${from}->appium:HEALTHY_STREAK` });
    return 'RETURNED';
  }

  private async imeNow(serial: string): Promise<Result<string, UiError>> {
    const r = await this.deps.adb.execOut({ serial, args: ['settings', 'get', 'secure', 'default_input_method'], timeoutMs: this.deps.callTimeoutMs, successMarker: null }, null);
    return r.ok ? ok(r.text.trim()) : err(adbUiError(r));
  }

  /** `ime enable` and `ime set` print a line each; the positive proof is reading the selected IME back. */
  private async selectAdbKeyboard(serial: string, guard: LeaseGuard): Promise<Result<void, UiError>> {
    const now = await this.imeNow(serial);
    if (!now.ok) return now;
    if (now.value === ADB_KEYBOARD_ID) return ok(undefined);
    for (const args of [['ime', 'enable', ADB_KEYBOARD_ID], ['ime', 'set', ADB_KEYBOARD_ID]]) {
      const r = await this.deps.adb.execOut({ serial, args, timeoutMs: this.deps.callTimeoutMs, successMarker: ANY_OUTPUT }, guard);
      if (!r.ok) return err(adbUiError(r));
    }
    const after = await this.imeNow(serial);
    if (!after.ok) return after;
    return after.value === ADB_KEYBOARD_ID ? ok(undefined) : err({ code: 'IO', message: `ADBKeyboard not selected (${after.value})` });
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/ui && pnpm exec tsc -b services/phone`
Expected: `Tests: 5 passed, 5 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/ui && git commit -m "feat(v2-phone): switch between Appium and raw adb by the spec's switch rule with a return hysteresis"
```

### Task 21: The send flow runner (steps 1–10, the fence, `TAP_INTENDED`, at most once)

**Files:**
- Create: `v2/services/phone/src/application/intents/settle.ts`
- Create: `v2/services/phone/src/application/flows/flow-runner.ts`
- Create: `v2/services/phone/test/support/flow-rig.ts`
- Test: `v2/services/phone/src/application/flows/flow-runner.spec.ts`

**Interfaces:**
- Consumes: `PhoneCore`, `audit`, `eventMeta`, `SYSTEM_ACTOR` (Task 10); `LeaseGrant`, `DeviceLease` (Task 13); `IngestObservations`, `ObservedMessageInput` (Task 18); `AppFlow`, `FlowFailure`, `FlowIo`, `createFlowIo`, `adbUiError`, `ScreenRead` (Task 19); `UiBackendManager` (Task 20); `SendTapPort` (Task 10), `SendTap` (Task 17, tests); `evaluatePreTapGates`, `AcceptanceFacts` (Task 9); `failed`, `unconfirmed`, `outcomeOf` (Task 9); `decideDialog` (Task 8); `bubbleBelongsToIntent`, `normalizeObservedText` (Task 4); `parsePackageVersion` (Task 7); `SendPermitPort`, `SendsHaltedPort`, `SendPermitAnswer`, `SEND_PERMIT_VALID_MS`, `PHONE_LIMITS`, `makeEvent`, `ChannelSendSettled` from `@jeeta/contracts`; `Sleeper` from `@jeeta/kernel`; `RiskGatePort` (plan 05).
- Produces:
  - `settle.ts`: `type Settlement = { state: 'SENT'; outcomeCode: null; retriable: null; retryAfterMs: null; detail: null } | ReturnType<typeof failed> | ReturnType<typeof unconfirmed>`; `sent(): Settlement`; `type SettleCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'events' | 'audit' | 'intents' | 'accounts' | 'observations'>`; `probeOf(i: IntentRecord): ProbeMarker | null`; `settleIntent(core: SettleCore, tx: TxHandle, intent: IntentRecord, s: Settlement, opts: { from: ReadonlyArray<IntentState>; causationId: string | null; actor?: Actor }): Promise<boolean>` (the final state, our EXPECTED row → `CONFIRMED` on SENT, audit `INTENT_SETTLED`, outbox `phone.im-send-settled` for a REPLY that is not a tombstone — one transaction).
  - `flow-runner.ts`: `type FlowCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'accounts' | 'devices' | 'threads' | 'observations' | 'intents' | 'journal' | 'evidence' | 'evidenceStore' | 'hops'>`; `interface FlowHooks { onRestriction(account: AppAccountRecord, evidenceId: string | null): Promise<void>; onUnknownDialog(account: AppAccountRecord, evidenceId: string | null): Promise<void>; onSecurityDialog(deviceId: string, dialogId: string): void; onVersionChanged(account: AppAccountRecord, versionName: string): Promise<void>; onFlowStarted?(account: AppAccountRecord): void; afterStep?(step: JournalStep): Promise<void> }`; `interface FlowRunnerDeps { core: FlowCore; ui: UiBackendManager; adb: AdbPort; permit: SendPermitPort; halted: SendsHaltedPort; sendTap: SendTapPort; ingest: IngestObservations; sleeper: Sleeper; riskGate: RiskGatePort; hooks: FlowHooks; stepTimeoutMs: number; callTimeoutMs: number; verifyPollMs?: number }`; `interface RunContext { intent: IntentRecord; account: AppAccountRecord; device: DeviceRecord; thread: ThreadRecord | null; flow: AppFlow; grant: LeaseGrant; knownVersion: string | null; versionValidated: boolean; recipientIsPairedProbe: boolean; timeZone: string }`; `type FlowOutcome = { kind: 'settled'; settlement: Settlement } | { kind: 'requeued'; reason: string }`; `class FlowRunner { constructor(d: FlowRunnerDeps); run(ctx: RunContext): Promise<FlowOutcome>; readQueue(ctx: RunContext, io: FlowIo): Promise<ThreadQueue | null>; provenOwnBubble(ctx: RunContext, queue: ThreadQueue, anchor: ScreenAnchor | null): Promise<boolean> }`; `interface ScreenAnchor { count: number; last: { direction: 'INBOUND' | 'OUTBOUND'; textNorm: string; day: string | null; minute: string | null; ordinal: number } | null }`; `toObservedInputs(q: ThreadQueue): ObservedMessageInput[]`.
  - test support `flow-rig.ts`: `CUSTOMER = '+905000000001'`; `class ScriptedPermit implements SendPermitPort { answers: SendPermitAnswer[]; asked: string[] }`; `class ScriptedHalt implements SendsHaltedPort { state: 'halted' | 'running' | 'unreadable' }`; `interface FlowRig { w: MemoryWorld; sim: DeviceSim; core: MemoryWorld & Pick<PhoneCore, 'hasher' | 'hops'>; ingest: IngestObservations; ui: UiBackendManager; runner: FlowRunner; permit: ScriptedPermit; halt: ScriptedHalt; hooks: FlowHooks & { restrictions: number; unknownDialogs: number; security: string[]; onAfterStep: ((step: JournalStep) => void | Promise<void>) | null }; taps: () => number; device: DeviceRecord; account: AppAccountRecord; thread: ThreadRecord; replyKey: string; lease: DeviceLease; flow: AppFlow; context(over?: Partial<IntentRecord>, ctxOver?: Partial<RunContext>): Promise<RunContext> }`; `flowRig(opts?: { textEntry?: 'prefilled' | 'after-tap-intended'; cannotType?: string }): Promise<FlowRig>`; `journalSteps(w: MemoryWorld, intentId: string): string[]`.

Spec §7.5 "Gönderim: niyet, kira, günlük, kanıt" (steps 1–10, "En çok bir kez", "Metin sadakati", "Kanıt"), the switch rule;
spec §7.3 "Gönderim çiti"; contracts §6.5(e) flow table and outcome list, D193, D194, D243, C11-14. One generic runner
for every app (C11-3). The rules that make it at-most-once, each pinned by a test below:

- Every journaled step before `TAP_INTENDED` is committed with `IntentRepository.recordStep` fenced on the lease token; a
  step that cannot commit means the lease is lost and nothing irreversible happens. At a step boundary before
  `TAP_INTENDED` a pre-empting holder (`RECOVERY`) makes the intent go back to `QUEUED` (the restart rule's "back to
  QUEUED"; expiry then applies).
- `TAP_INTENDED` is one transaction (the fenced step, the journal row, the EXPECTED observation, the audit row) and only
  then is the section irreversible (`LeaseGrant.enterIrreversible()`): from here every interruption reads the queue and
  closes `SENT` (our bubble proven below the anchor and on the server) or `UNCONFIRMED{INTERRUPTED_AFTER_TAP}`; the
  intent is never run again. The one exception is step 7's verified `TEXT_MISMATCH`.
- The EXPECTED observation takes the intent's id (C11-14), so the `SENT` outcome's `externalMessageId` is
  `obs:<intentId>` — the ledger row the later screen reads match without an echo (law L5). The ledger window is ordered
  by `(createdAt, id)` and an intent's id is older than the read's anchor row, so the EXPECTED row's `createdAt` is at
  least 1 ms after the anchor row's (without that, a millisecond tie would leave our own bubble outside the window and
  report it as a foreign echo — the first test below fails exactly so without the rule).
- A UI backend loss before `TAP_INTENDED` switches to raw adb and resumes the step; after it, the switch only serves the
  read-and-close. Steps 3–5 touch no device, so the `PERMIT` step first reads the screen (the chat must still be on it):
  a session lost after `READ_THREAD` is found there, before the point of no return, not by the Send tap after it.
- An allow older than `SEND_PERMIT_VALID_MS` when `TAP_INTENDED` would commit is asked for again (at most three asks).
- Only the journal (never `intents.lastStep`) records the cleanup steps after settlement (`CAPTURE_EVIDENCE`,
  `FINAL_READ`, `GO_HOME`, `LEASE_RELEASED`, and `CLEAR_COMPOSE` on a failure), so a failed intent's `lastStep` stays
  before `TAP_INTENDED` for the restart rule.
- The verification polls once per `verifyPollMs` (1 s) through the `Sleeper` port: a clock-icon bubble keeps the
  intent `VERIFYING` and renews the lease up to `PHONE_LIMITS.verifyQueuedOnDeviceMs` (60 s) → `UNCONFIRMED{QUEUED_ON_DEVICE}`;
  no bubble after 5 polls → `UNCONFIRMED{OUTCOME_UNKNOWN}` [`TAP_UNVERIFIED`].

- [ ] **Step 1: Write the test rig**

`v2/services/phone/test/support/flow-rig.ts`:

```ts
// v2/services/phone/test/support/flow-rig.ts — a business account on the simulated phone with one inbound message in
// the ledger, and a FlowRunner wired to it (shared by the flow, restart, runner and contract tests).
import type { HopMark, JournalStep, SendPermitAnswer, SendPermitPort, SendsHaltedPort, UiError } from '@jeeta/contracts';
import type { Result } from '@jeeta/kernel';
import { RingThreadKeyHasher } from '../../src/adapters/outbound/crypto/thread-key-hasher.adapter';
import { RawAdbUiDriver } from '../../src/adapters/outbound/adb/raw-adb-ui-driver.adapter';
import { SendTap } from '../../src/adapters/outbound/apps/send-tap';
import type { AppFlow } from '../../src/application/flows/app-flow';
import type { PhoneCore } from '../../src/application/core';
import { FlowRunner, type FlowHooks, type RunContext } from '../../src/application/flows/flow-runner';
import { DeviceLease } from '../../src/application/lease/device-lease';
import { IngestObservations } from '../../src/application/observations/ingest-observations';
import type { AppAccountRecord } from '../../src/application/ports/app-account.repository.port';
import type { DeviceRecord } from '../../src/application/ports/device.repository.port';
import type { IntentRecord } from '../../src/application/ports/intent.repository.port';
import type { ThreadRecord } from '../../src/application/ports/thread.repository.port';
import { UiBackendManager } from '../../src/application/ui/ui-backend-manager';
import { messagesOf } from '../../src/domain/notifications/candidates';
import { FakeAppium } from '../fakes/fake-host.fake';
import { DeviceSim } from './device-sim';
import { fixtureFlow } from './fixture-flow';
import { memoryWorld, type MemoryWorld } from './memory-world';
import { accountRow, deviceRow, intentRow, T } from './rows';

export const CUSTOMER = '+905000000001';

export class ScriptedPermit implements SendPermitPort {
  answers: SendPermitAnswer[] = [];
  readonly asked: string[] = [];
  check(turnId: string): Promise<SendPermitAnswer> { this.asked.push(turnId); return Promise.resolve(this.answers.shift() ?? { decision: 'allow' }); }
}
export class ScriptedHalt implements SendsHaltedPort {
  state: 'halted' | 'running' | 'unreadable' = 'running';
  read(): Promise<'halted' | 'running' | 'unreadable'> { return Promise.resolve(this.state); }
}

export interface FlowRig {
  w: MemoryWorld; sim: DeviceSim; core: MemoryWorld & Pick<PhoneCore, 'hasher' | 'hops'>; ingest: IngestObservations; ui: UiBackendManager; runner: FlowRunner;
  permit: ScriptedPermit; halt: ScriptedHalt;
  hooks: FlowHooks & { restrictions: number; unknownDialogs: number; security: string[]; onAfterStep: ((step: JournalStep) => void | Promise<void>) | null };
  taps: () => number; device: DeviceRecord; account: AppAccountRecord; thread: ThreadRecord; replyKey: string; lease: DeviceLease; flow: AppFlow;
  context(over?: Partial<IntentRecord>, ctxOver?: Partial<RunContext>): Promise<RunContext>;
}

export async function flowRig(opts: { textEntry?: 'prefilled' | 'after-tap-intended'; cannotType?: string } = {}): Promise<FlowRig> {
  const w = memoryWorld();
  const sim = new DeviceSim(w.clock);
  const hops: HopMark[] = [];
  const core: FlowRig['core'] = { ...w, hasher: new RingThreadKeyHasher(`pk1:${Buffer.alloc(32, 7).toString('base64')}`), hops: { publishHop: (m: HopMark): void => { hops.push(m); } } };
  const d = deviceRow({ serial: sim.serial });
  await w.devices.insertSeen(null as never, d);
  await w.devices.setMode(null as never, T, d.id, 'AUTO', 'test', w.clock.wallNow());
  const device = (await w.devices.get(T, d.id)) as DeviceRecord;
  const account = accountRow(device.id);
  w.accounts.rows.push(account);
  const flow = fixtureFlow(opts);
  const ingest = new IngestObservations(core, { automationModeOf: () => Promise.resolve('AUTO') });
  sim.contact(CUSTOMER, 'Kaya');
  sim.customerWrites(CUSTOMER, 'Merhaba');
  const polled = await sim.notifications.poll(sim.serial, ['dev.jeeta'], 800);
  const record = polled.ok ? polled.records[0] : undefined;
  const key = record ? flow.threadKeyOf(record) : null;
  if (!record || key === null || key === 'ignore') throw new Error('flowRig: no fixture notification');
  const ingested = await ingest.execute({
    account, key, source: 'NOTIFICATION', backlogBefore: new Date(0), timeZone: sim.timeZone,
    messages: messagesOf(record).map((m) => ({ ...flow.classifyMessage(m, record), timeMs: m.timeMs, day: null, minute: null, ordinalInMinute: null, senderLabel: null, notificationKey: record.key, notifPostedAt: new Date(record.postedAtMs) })),
  });
  const thread = (await w.threads.get(T, ingested.threadId ?? '')) as ThreadRecord;
  const replyKey = `obs:${ingested.forwarded[0] ?? ''}`;
  const raw = new RawAdbUiDriver({ adb: sim.adb, dumpTimeoutMs: 1_000, callTimeoutMs: 1_000, pollMs: 1 });
  const ui = new UiBackendManager({ appium: sim.appium, raw, adb: sim.adb, appiumStatus: new FakeAppium(), clock: w.clock, callTimeoutMs: 1_000 });
  const permit = new ScriptedPermit();
  const halt = new ScriptedHalt();
  const hooks: FlowRig['hooks'] = {
    restrictions: 0, unknownDialogs: 0, security: [], onAfterStep: null,
    onRestriction() { hooks.restrictions++; return Promise.resolve(); },
    onUnknownDialog() { hooks.unknownDialogs++; return Promise.resolve(); },
    onSecurityDialog(_deviceId, dialogId) { hooks.security.push(dialogId); },
    onVersionChanged() { return Promise.resolve(); },
    afterStep(step) { const r = hooks.onAfterStep?.(step); return r instanceof Promise ? r : Promise.resolve(); },
  };
  const realTap = new SendTap();
  let tapCount = 0;
  const sendTap = { tapSend: (input: Parameters<SendTap['tapSend']>[0]): Promise<Result<void, UiError>> => { tapCount++; return realTap.tapSend(input); } };
  const runner = new FlowRunner({
    core, ui, adb: sim.adb, permit, halted: halt, sendTap, ingest, sleeper: { sleep: () => Promise.resolve() },
    riskGate: { accepted: () => true, lastReadAgeMs: () => 0 }, hooks, stepTimeoutMs: 200, callTimeoutMs: 1_000,
  });
  const lease = new DeviceLease({ clock: w.clock, scheduler: w.clock, bootId: 'boot' });
  return {
    w, sim, core, ingest, ui, runner, permit, halt, hooks, taps: () => tapCount, device, account, thread, replyKey, lease, flow,
    async context(over = {}, ctxOver = {}) {
      const grant = lease.tryAcquire({ holder: 'REPLY' });
      if (grant === null) throw new Error('flowRig: lease busy');
      const intent = intentRow({
        appAccountId: account.id, threadId: thread.id, replyToMessageKey: replyKey, recipientValue: CUSTOMER, text: 'Siparişiniz yolda 🚚',
        state: 'RUNNING', leaseToken: grant.token, startedAt: w.clock.wallNow(), ...over,
      });
      await w.intents.insert(null as never, intent);
      return { intent, account, device, thread: (await w.threads.get(T, thread.id)) as ThreadRecord, flow, grant, knownVersion: '1.0.0', versionValidated: true, recipientIsPairedProbe: false, timeZone: sim.timeZone, ...ctxOver };
    },
  };
}

/** The steps journaled for one intent, in order. */
export function journalSteps(w: MemoryWorld, intentId: string): string[] {
  return w.journal.rows.filter((r) => r.intentId === intentId).sort((a, b) => a.seq - b.seq).map((r) => (r.status === 'OK' ? r.step : `${r.step}:${r.status}`));
}
```

- [ ] **Step 2: Write the failing test**

`v2/services/phone/src/application/flows/flow-runner.spec.ts`:

```ts
// v2/services/phone/src/application/flows/flow-runner.spec.ts — the ten-step flow on the simulated phone (synthetic data).
import type { ChannelSendSettled, JournalStep } from '@jeeta/contracts';
import { T } from '../../../test/support/rows';
import { CUSTOMER, flowRig, journalSteps, type FlowRig } from '../../../test/support/flow-rig';

const settledOf = (rig: FlowRig): ChannelSendSettled[] => rig.w.events.ofType('phone.im-send-settled').map((e) => e.data as ChannelSendSettled);
const onStep = (rig: FlowRig, at: JournalStep, fn: () => void): void => { rig.hooks.onAfterStep = (s) => { if (s === at) fn(); }; };

describe('FlowRunner (spec §7.5 "Akış", "En çok bir kez")', () => {
  it('sends once in the ten-step order, confirms our bubble and settles SENT with obs:<intentId>', async () => {
    const rig = await flowRig();
    const ctx = await rig.context();
    const out = await rig.runner.run(ctx);
    expect(out).toEqual({ kind: 'settled', settlement: { state: 'SENT', outcomeCode: null, retriable: null, retryAfterMs: null, detail: null } });
    expect(journalSteps(rig.w, ctx.intent.id)).toEqual([
      'WAKE', 'VERSION_CHECK', 'OPEN_THREAD', 'VERIFY_SCREEN', 'VERIFY_RECIPIENT', 'READ_CONTACT_INFO', 'READ_THREAD', 'CHECK_STALE',
      'VERIFY_DRAFT', 'PERMIT', 'TAP_INTENDED', 'TAP_DONE', 'VERIFY_BUBBLE', 'CAPTURE_EVIDENCE', 'FINAL_READ', 'GO_HOME', 'LEASE_RELEASED',
    ]);
    expect(rig.sim.delivered).toEqual([{ number: CUSTOMER, text: 'Siparişiniz yolda 🚚' }]);
    expect(rig.taps()).toBe(1);
    expect(settledOf(rig)).toEqual([expect.objectContaining({ turnId: ctx.intent.turnId, outcome: expect.objectContaining({ status: 'SENT', externalMessageId: `obs:${ctx.intent.id}` }), ledgerRef: { kind: 'intent', id: ctx.intent.id } })]);
    expect((await rig.w.observations.get(T, ctx.intent.id))?.state).toBe('CONFIRMED');
    expect((await rig.w.evidence.forIntents(T, [ctx.intent.id])).map((e) => e.kind).sort()).toEqual(['PAGE_SOURCE', 'SCREENSHOT']);
    expect((await rig.w.threads.get(T, rig.thread.id))?.recordedTitle).toBe('Kaya');
    expect(rig.sim.screen).toEqual({ kind: 'home' });
    expect(rig.lease.current()).toBeNull();
    expect(rig.w.events.ofType('phone.im-echo-observed')).toHaveLength(0);
  });

  it('permit deny, halt, unreadable halt and permit timeout each send nothing and clear the compose field', async () => {
    const rig = await flowRig();
    const cases: Array<[() => void, { outcomeCode: string; retriable: boolean }]> = [
      [() => { rig.permit.answers = [{ decision: 'deny', code: 'PAUSED' }]; }, { outcomeCode: 'PAUSED', retriable: false }],
      [() => { rig.halt.state = 'halted'; }, { outcomeCode: 'SENDS_HALTED', retriable: false }],
      [() => { rig.halt.state = 'unreadable'; }, { outcomeCode: 'PERMIT_TIMEOUT', retriable: true }],
      [() => { rig.halt.state = 'running'; rig.permit.answers = [{ decision: 'timeout' }]; }, { outcomeCode: 'PERMIT_TIMEOUT', retriable: true }],
    ];
    for (const [arrange, expected] of cases) {
      arrange();
      const out = await rig.runner.run(await rig.context());
      expect(out).toMatchObject({ kind: 'settled', settlement: { state: 'FAILED', ...expected } });
      expect(rig.sim.compose).toBe('');
    }
    expect(rig.sim.delivered).toEqual([]);
    expect(rig.taps()).toBe(0);
    expect(settledOf(rig).map((s) => s.outcome.status)).toEqual(['FAILED', 'FAILED', 'FAILED', 'FAILED']);
  });

  it('an interruption after TAP_INTENDED settles UNCONFIRMED and never taps twice', async () => {
    const rig = await flowRig();
    onStep(rig, 'TAP_INTENDED', () => { rig.sim.appiumDown = true; });
    const ctx = await rig.context();
    const out = await rig.runner.run(ctx);
    expect(out).toMatchObject({ kind: 'settled', settlement: { state: 'UNCONFIRMED', outcomeCode: 'INTERRUPTED_AFTER_TAP' } });
    expect(rig.taps()).toBe(1);                               // the one attempt, which failed on the lost session
    expect(rig.sim.delivered).toEqual([]);
    expect((await rig.w.intents.get(T, ctx.intent.id))?.state).toBe('UNCONFIRMED');
    expect(settledOf(rig)[0]?.outcome).toMatchObject({ status: 'UNCONFIRMED', code: 'INTERRUPTED_AFTER_TAP' });
  });

  it('a chat whose header number differs settles RECIPIENT_MISMATCH with zero taps', async () => {
    const rig = await flowRig();
    rig.sim.contact('+905000000002');                          // unsaved: the header shows its number
    rig.sim.redirects.set(CUSTOMER, '+905000000002');
    const out = await rig.runner.run(await rig.context());
    expect(out).toMatchObject({ kind: 'settled', settlement: { state: 'FAILED', outcomeCode: 'RECIPIENT_MISMATCH', retriable: false } });
    expect(rig.taps()).toBe(0);
    expect(rig.sim.delivered).toEqual([]);
    expect(rig.sim.compose).toBe('');
  });

  it('an AI reply with a newer inbound on screen settles STALE; the same situation for an operator is sent', async () => {
    const rig = await flowRig();
    onStep(rig, 'OPEN_THREAD', () => { rig.sim.customerWrites(CUSTOMER, 'Bir şey daha'); });
    expect(await rig.runner.run(await rig.context({ author: 'AI' }))).toMatchObject({ settlement: { state: 'FAILED', outcomeCode: 'STALE', retriable: false } });
    expect(rig.sim.delivered).toEqual([]);
    expect(rig.w.events.ofType('phone.im-inbound-observed').length).toBeGreaterThanOrEqual(2);   // the newer inbound was recorded and forwarded
    onStep(rig, 'OPEN_THREAD', () => undefined);
    expect(await rig.runner.run(await rig.context({ author: 'OPERATOR' }))).toMatchObject({ settlement: { state: 'SENT' } });
  });

  it('a pre-filled draft that differs from the body is cleared: FAILED{TEXT_MISMATCH}, nothing sent', async () => {
    const rig = await flowRig();
    rig.sim.draftFilter = (t) => `${t} `;
    expect(await rig.runner.run(await rig.context())).toMatchObject({ settlement: { state: 'FAILED', outcomeCode: 'TEXT_MISMATCH', retriable: false } });
    expect(rig.sim.compose).toBe('');
    expect(rig.taps()).toBe(0);
  });

  it('typed-after entry types only after TAP_INTENDED; a changed field with no new bubble is the one FAILED after it', async () => {
    const rig = await flowRig({ textEntry: 'after-tap-intended' });
    const ok = await rig.context();
    expect(await rig.runner.run(ok)).toMatchObject({ settlement: { state: 'SENT' } });
    const steps = journalSteps(rig.w, ok.intent.id);
    expect(steps.indexOf('TAP_INTENDED')).toBeLessThan(steps.indexOf('SET_TEXT'));
    expect(steps).not.toContain('VERIFY_DRAFT');
    rig.sim.typeFilter = (t) => t.toUpperCase();
    const bad = await rig.context();
    expect(await rig.runner.run(bad)).toMatchObject({ settlement: { state: 'FAILED', outcomeCode: 'TEXT_MISMATCH', retriable: false } });
    expect(rig.sim.delivered).toHaveLength(1);
    expect(rig.sim.compose).toBe('');
  });

  it('a clock bubble for 60 s is UNCONFIRMED{QUEUED_ON_DEVICE}; a tap that sent nothing is UNCONFIRMED{OUTCOME_UNKNOWN}', async () => {
    const rig = await flowRig();
    rig.sim.sendMode = 'clock';
    expect(await rig.runner.run(await rig.context())).toMatchObject({ settlement: { state: 'UNCONFIRMED', outcomeCode: 'QUEUED_ON_DEVICE' } });
    rig.sim.sendMode = 'drop';
    expect(await rig.runner.run(await rig.context())).toMatchObject({ settlement: { state: 'UNCONFIRMED', outcomeCode: 'OUTCOME_UNKNOWN', detail: 'TAP_UNVERIFIED' } });
    expect(rig.taps()).toBe(2);
  });

  it('Appium lost before TAP_INTENDED: the flow resumes on raw adb, sends exactly once and resets the IME', async () => {
    const rig = await flowRig();
    onStep(rig, 'OPEN_THREAD', () => { rig.sim.appiumDown = true; });
    expect(await rig.runner.run(await rig.context())).toMatchObject({ settlement: { state: 'SENT' } });
    expect(rig.ui.state()).toBe('raw-adb');
    expect(rig.sim.delivered).toEqual([{ number: CUSTOMER, text: 'Siparişiniz yolda 🚚' }]);
    expect(rig.sim.ime).not.toBe('com.android.adbkeyboard/.AdbIME');
  });

  it('Appium lost after READ_THREAD is found before TAP_INTENDED: the flow resumes on raw adb and sends once (experiment 8)', async () => {
    const rig = await flowRig();
    onStep(rig, 'READ_THREAD', () => { rig.sim.appiumDown = true; });
    const ctx = await rig.context();
    expect(await rig.runner.run(ctx)).toMatchObject({ settlement: { state: 'SENT' } });
    expect(rig.ui.state()).toBe('raw-adb');
    expect(rig.taps()).toBe(1);
    expect(rig.sim.delivered).toEqual([{ number: CUSTOMER, text: 'Siparişiniz yolda 🚚' }]);
    expect(journalSteps(rig.w, ctx.intent.id)).toContain('TAP_INTENDED');
  });

  it('an allow older than 5 s when TAP_INTENDED would commit is asked for again; one send (spec §7.5 step 5)', async () => {
    const rig = await flowRig();
    let delayed = false;
    rig.hooks.onAfterStep = async (s) => { if (s === 'PERMIT' && !delayed) { delayed = true; await rig.w.clock.advance(6_000); } };
    const ctx = await rig.context();
    expect(await rig.runner.run(ctx)).toMatchObject({ settlement: { state: 'SENT' } });
    expect(rig.permit.asked).toEqual([ctx.intent.turnId, ctx.intent.turnId]);
    expect(journalSteps(rig.w, ctx.intent.id).filter((s) => s === 'PERMIT')).toHaveLength(2);
    expect(rig.taps()).toBe(1);
    expect(rig.sim.delivered).toHaveLength(1);
  });

  it('an unvalidated version to a customer stops before any device change; a restriction screen halts the app', async () => {
    const rig = await flowRig();
    const ctx = await rig.context({}, { versionValidated: false, recipientIsPairedProbe: false });
    expect(await rig.runner.run(ctx)).toMatchObject({ settlement: { state: 'FAILED', outcomeCode: 'UNVALIDATED_APP_VERSION', retriable: false } });
    expect(journalSteps(rig.w, ctx.intent.id).slice(0, 2)).toEqual(['WAKE', 'VERSION_CHECK:FAILED']);
    expect(rig.sim.screen).toEqual({ kind: 'home' });
    onStep(rig, 'OPEN_THREAD', () => { rig.sim.restricted = true; });
    expect(await rig.runner.run(await rig.context())).toMatchObject({ settlement: { state: 'FAILED', outcomeCode: 'CHANNEL_HALTED', detail: 'RESTRICTED' } });
    expect(rig.hooks.restrictions).toBe(1);
    expect(rig.taps()).toBe(0);
  });
});
```

- [ ] **Step 3: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows/flow-runner`
Expected: FAIL with `Cannot find module '../../src/application/flows/flow-runner'` (from the rig).

- [ ] **Step 4: Implement**

`v2/services/phone/src/application/intents/settle.ts`:

```ts
// v2/services/phone/src/application/intents/settle.ts — the one way an intent reaches a final state (spec §7.5 "Telefon
// turunu yalnız telefon servisi sonuçlandırır"; contracts §6.5(d) im-send-settled "exactly once per attempt").
import { makeEvent, type Actor, type ChannelSendSettled, type IntentState, type ProbeMarker } from '@jeeta/contracts';
import type { TxHandle } from '@jeeta/persistence';
import { failed, outcomeOf, unconfirmed } from '../../domain/intents/send-status';
import { audit, eventMeta, SYSTEM_ACTOR, type PhoneCore } from '../core';
import type { IntentRecord } from '../ports/intent.repository.port';

export type Settlement =
  | { state: 'SENT'; outcomeCode: null; retriable: null; retryAfterMs: null; detail: null }
  | ReturnType<typeof failed>
  | ReturnType<typeof unconfirmed>;
export const sent = (): Settlement => ({ state: 'SENT', outcomeCode: null, retriable: null, retryAfterMs: null, detail: null });
export type SettleCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'events' | 'audit' | 'intents' | 'accounts' | 'observations'>;

/** The command's probe marker, passed through to the settled event (law L14). Phone probes are single-turn. */
export const probeOf = (i: IntentRecord): ProbeMarker | null =>
  (i.probeRunId !== null && i.probeDepth !== null ? { runId: i.probeRunId, turn: 1, depth: i.probeDepth } : null);

/** One transaction: the intent's final state (only from `from`), our EXPECTED row CONFIRMED on SENT (its id is the
 *  intent's, C11-14), the audit row and — for a REPLY that is not a tombstone — the outbox `phone.im-send-settled`.
 *  false = the intent was not in `from` (already settled: nothing is written twice). */
export async function settleIntent(core: SettleCore, tx: TxHandle, intent: IntentRecord, s: Settlement,
  opts: { from: ReadonlyArray<IntentState>; causationId: string | null; actor?: Actor }): Promise<boolean> {
  const t = core.tenantId;
  const at = core.clock.wallNow();
  const moved = await core.intents.transition(tx, t, intent.id, opts.from, s.state, {
    outcomeCode: s.outcomeCode, retriable: s.retriable, retryAfterMs: s.retryAfterMs, detail: s.detail, settledAt: at,
  });
  if (!moved) return false;
  if (s.state === 'SENT') await core.observations.transition(tx, t, intent.id, ['EXPECTED'], 'CONFIRMED', {});
  const actor = opts.actor ?? SYSTEM_ACTOR;
  await core.audit.append(tx, audit(core, {
    actor, action: 'INTENT_SETTLED', targetKind: 'intent', targetId: intent.id, correlationId: intent.correlationId,
    detail: { state: s.state, code: s.outcomeCode ?? null, attemptNo: intent.attemptNo },
  }));
  if (intent.kind !== 'REPLY' || intent.tombstone || intent.turnId === null || intent.conversationId === null || intent.appAccountId === null) return true;
  const account = await core.accounts.get(t, intent.appAccountId);
  const outcome = outcomeOf({
    id: intent.id, state: s.state, lastStep: intent.lastStep, attemptNo: intent.attemptNo, outcomeCode: s.outcomeCode, retriable: s.retriable,
    retryAfterMs: s.retryAfterMs, detail: s.detail, tombstone: false, settledAt: at, sentMessageKey: s.state === 'SENT' ? `obs:${intent.id}` : null,
  });
  if (account === null || outcome === null) return true;
  const data: ChannelSendSettled = {
    account: { id: account.id, kind: account.channel, transport: 'phone', role: 'BUSINESS' },
    conversationId: intent.conversationId, turnId: intent.turnId, attemptNo: intent.attemptNo, ledgerRef: { kind: 'intent', id: intent.id },
    outcome, settledAt: at.toISOString(), probe: probeOf(intent), promotedFrom: null,
  };
  await core.events.emit(tx, [makeEvent('phone.im-send-settled', data, eventMeta(core, { correlationId: intent.correlationId, causationId: opts.causationId, actor }))]);
  return true;
}
```

`v2/services/phone/src/application/flows/flow-runner.ts`:

```ts
// v2/services/phone/src/application/flows/flow-runner.ts — THE send flow (spec §7.5 "Akış" 1–10, "En çok bir kez",
// "Metin sadakati", "Kanıt"; contracts §6.5(e) flow table). Generic over AppFlow (C11-3): every device call carries the
// flow's LeaseGuard; the only Send tap is SendTapPort (src/adapters/outbound/apps/send-tap.ts).
import { err, ok, type Result, type Sleeper } from '@jeeta/kernel';
import {
  PHONE_LIMITS, SEND_PERMIT_VALID_MS, type AdbPort, type HopName, type JournalStep, type JournalStepStatus, type SendPermitPort,
  type SendsHaltedPort, type UiError,
} from '@jeeta/contracts';
import type { ThreadBubble, ThreadQueue } from '../../domain/apps/thread-queue';
import { decideDialog } from '../../domain/dialogs/dialog-policy';
import { evaluatePreTapGates } from '../../domain/intents/acceptance-gates';
import { failed, unconfirmed } from '../../domain/intents/send-status';
import { bubbleBelongsToIntent } from '../../domain/observations/matching';
import { normalizeObservedText } from '../../domain/observations/text';
import { flattenTree, parseUiDump } from '../../domain/ui/ui-dump';
import { parsePackageVersion } from '../../domain/version/canary';
import { audit, SYSTEM_ACTOR, type PhoneCore } from '../core';
import { sent, settleIntent, type Settlement } from '../intents/settle';
import type { LeaseGrant } from '../lease/device-lease';
import type { IngestObservations, ObservedMessageInput } from '../observations/ingest-observations';
import type { AppAccountRecord } from '../ports/app-account.repository.port';
import type { DeviceRecord } from '../ports/device.repository.port';
import type { IntentRecord } from '../ports/intent.repository.port';
import type { RiskGatePort } from '../ports/risk-gate.port';
import type { SendTapPort } from '../ports/send-tap.port';
import type { ThreadRecord } from '../ports/thread.repository.port';
import type { UiBackendManager } from '../ui/ui-backend-manager';
import type { AppFlow, FlowFailure } from './app-flow';
import { adbUiError, createFlowIo, type FlowIo, type ScreenRead } from './flow-io';

export type FlowCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'accounts' | 'devices' | 'threads' | 'observations' | 'intents' | 'journal' | 'evidence' | 'evidenceStore' | 'hops'>;
export interface FlowHooks {
  onRestriction(account: AppAccountRecord, evidenceId: string | null): Promise<void>;
  onUnknownDialog(account: AppAccountRecord, evidenceId: string | null): Promise<void>;
  onSecurityDialog(deviceId: string, dialogId: string): void;
  onVersionChanged(account: AppAccountRecord, versionName: string): Promise<void>;
  /** A flow is about to touch the app (Task 29: the login check waits 30 idle minutes). */
  onFlowStarted?(account: AppAccountRecord): void;
  /** Test hook (Task 42's fallback drill): after a step was journaled. */
  afterStep?(step: JournalStep): Promise<void>;
}
export interface FlowRunnerDeps {
  core: FlowCore; ui: UiBackendManager; adb: AdbPort; permit: SendPermitPort; halted: SendsHaltedPort; sendTap: SendTapPort;
  ingest: IngestObservations; sleeper: Sleeper; riskGate: RiskGatePort; hooks: FlowHooks;
  stepTimeoutMs: number; callTimeoutMs: number; verifyPollMs?: number;
}
export interface RunContext {
  intent: IntentRecord; account: AppAccountRecord; device: DeviceRecord; thread: ThreadRecord | null; flow: AppFlow; grant: LeaseGrant;
  knownVersion: string | null; versionValidated: boolean; recipientIsPairedProbe: boolean; timeZone: string;
}
export type FlowOutcome = { kind: 'settled'; settlement: Settlement } | { kind: 'requeued'; reason: string };
export interface ScreenAnchor {
  count: number;
  last: { direction: 'INBOUND' | 'OUTBOUND'; textNorm: string; day: string | null; minute: string | null; ordinal: number } | null;
}

class Stop extends Error {
  constructor(readonly settlement: Settlement | null, readonly requeue: string | null = null) { super(settlement?.outcomeCode ?? requeue ?? 'stop'); }
}
interface Run {
  ctx: RunContext; io: FlowIo; seq: number; irreversible: boolean; composeMayHoldText: boolean; allowAtMs: number | null;
  anchor: ScreenAnchor; dialogs: Map<string, number>; backTried: boolean;
}
type StepError = UiError | FlowFailure;
const SERVER_REACHED = new Set(['sent', 'delivered', 'read']);
const MISSING_POLLS = 5;

export function toObservedInputs(q: ThreadQueue): ObservedMessageInput[] {
  return q.bubbles.map((b) => ({
    direction: b.direction, kind: b.kind, media: b.kind === 'MEDIA' ? { kind: b.mediaKind ?? 'other', caption: null } : null, targetText: null,
    text: b.text, textTruncated: b.textTruncated, timeMs: null, day: b.day, minute: b.minute, ordinalInMinute: b.ordinalInMinute,
    senderLabel: b.senderLabel, notificationKey: null, notifPostedAt: null,
  }));
}
const anchorOf = (q: ThreadQueue): ScreenAnchor => {
  const last = q.bubbles[q.bubbles.length - 1];
  return { count: q.bubbles.length, last: last ? { direction: last.direction, textNorm: normalizeObservedText(last.text), day: last.day, minute: last.minute, ordinal: last.ordinalInMinute } : null };
};
function belowAnchor(q: ThreadQueue, a: ScreenAnchor | null): ThreadBubble[] {
  if (a === null || a.last === null) return q.bubbles;
  const l = a.last;
  for (let i = q.bubbles.length - 1; i >= 0; i--) {
    const b = q.bubbles[i];
    if (b && b.direction === l.direction && normalizeObservedText(b.text) === l.textNorm && b.day === l.day && b.minute === l.minute && b.ordinalInMinute === l.ordinal) return q.bubbles.slice(i + 1);
  }
  return q.bubbles.slice(a.count);
}
const isBackendLoss = (e: StepError): boolean => e.code === 'SESSION_LOST' || e.code === 'BACKEND_DOWN';
function failureOf(e: StepError): Settlement {
  switch (e.code) {
    case 'RECIPIENT_MISMATCH': return failed('RECIPIENT_MISMATCH', null);
    case 'RECIPIENT_UNKNOWN': return failed('RECIPIENT_UNKNOWN', 'NOT_ON_WHATSAPP');
    case 'GROUP_THREAD': return failed('GROUP_THREAD', null);
    case 'LEASE_LOST': case 'LEASE_STALE': return failed('FLOW_ABORTED', 'LEASE_LOST');
    default: return failed('FLOW_ABORTED', 'UI_STEP_FAILED');
  }
}

export class FlowRunner {
  private readonly pollMs: number;
  constructor(private readonly d: FlowRunnerDeps) { this.pollMs = d.verifyPollMs ?? 1_000; }

  async run(ctx: RunContext): Promise<FlowOutcome> {
    const io = createFlowIo({ serial: ctx.device.serial, guard: ctx.grant, adb: this.d.adb, ui: () => this.d.ui.current(), stepTimeoutMs: this.d.stepTimeoutMs, callTimeoutMs: this.d.callTimeoutMs, data: ctx.flow.data });
    const r: Run = { ctx, io, seq: 0, irreversible: false, composeMayHoldText: false, allowAtMs: null, anchor: { count: 0, last: null }, dialogs: new Map(), backTried: false };
    this.d.hooks.onFlowStarted?.(ctx.account);
    try {
      return await this.flow(r);
    } catch (e) {
      if (r.irreversible) return this.closeAfterTap(r);
      if (e instanceof Stop && e.requeue !== null) return this.requeue(r, e.requeue);
      return this.finishBeforeTap(r, e instanceof Stop && e.settlement !== null ? e.settlement : failed('FLOW_ABORTED', 'UI_STEP_FAILED'));
    } finally {
      await this.cleanup(r);
    }
  }

  // ── the ten steps ─────────────────────────────────────────────────────────────────────────
  private async flow(r: Run): Promise<FlowOutcome> {
    const { ctx } = r;
    const ui = await this.d.ui.ensure(ctx.device.serial, ctx.grant);
    if (!ui.ok) throw new Stop(ui.error.code === 'LEASE_STALE' ? failed('FLOW_ABORTED', 'LEASE_LOST') : failed('DEVICE_UNAVAILABLE', null));
    await this.step(r, 'WAKE', async () => {                                                                          // 1
      const k = await r.io.key('KEYCODE_WAKEUP');
      if (!k.ok) return k;
      const on = await r.io.screenOn();
      return on.ok && !on.value ? err({ code: 'IO', message: 'the screen is still off' }) : on;
    });
    await this.step(r, 'VERSION_CHECK', () => this.versionCheck(r));
    await this.step(r, 'OPEN_THREAD', () => {                                                                         // 2
      r.composeMayHoldText = ctx.flow.textEntry === 'prefilled';
      return ctx.flow.openForReply(r.io, { recipient: this.recipient(ctx), text: ctx.intent.text, conversationKey: ctx.thread?.conversationKey ?? '' });
    });
    const screen = await this.step(r, 'VERIFY_SCREEN', () => this.expectChat(r));
    const header = await this.step(r, 'VERIFY_RECIPIENT', () => Promise.resolve(this.verifyHeader(r, screen)));
    if (header.needsContactInfo) await this.step(r, 'READ_CONTACT_INFO', () => this.readContactInfo(r, header.title));
    const queue = await this.step(r, 'READ_THREAD', () => this.readThread(r), async () => ({ anchorObservationId: await this.ledgerAnchor(ctx) }));   // 3
    if (ctx.intent.author === 'AI') await this.step(r, 'CHECK_STALE', () => this.checkStale(r));
    if (ctx.flow.textEntry === 'prefilled') {                                                                          // 4
      await this.step(r, 'VERIFY_DRAFT', () => (queue.composeText === ctx.intent.text ? Promise.resolve(ok(undefined)) : Promise.reject(new Stop(failed('TEXT_MISMATCH', null)))));
    }
    for (let attempt = 0; ; attempt++) {                                                                               // 5
      await this.step(r, 'PERMIT', () => this.permit(r));
      if (this.d.core.clock.monotonicMs() - (r.allowAtMs ?? 0) <= SEND_PERMIT_VALID_MS) break;
      if (attempt >= 2) throw new Stop(failed('PERMIT_TIMEOUT', null));
    }
    await this.commitTapIntended(r);                                                                                   // 6
    if (ctx.flow.textEntry === 'after-tap-intended') {                                                                 // 7
      const early = await this.typeAfterTapIntended(r);
      if (early !== null) return this.settleAfterTap(r, early);
    }
    await this.afterTap(r, 'TAP_DONE', () => this.tapSend(r));                                                         // 8
    return this.settleAfterTap(r, await this.verifyBubble(r));                                                         // 9, 10
  }

  private recipient(ctx: RunContext): { kind: 'PHONE_E164' | 'IG_USERNAME' | 'EMAIL' | 'THREAD_KEY'; value: string } {
    if (ctx.intent.recipientKind === null || ctx.intent.recipientValue === null) throw new Stop(failed('WEAK_RECIPIENT', null));
    return { kind: ctx.intent.recipientKind, value: ctx.intent.recipientValue };
  }

  /** A step before TAP_INTENDED: lease and pre-emption at the boundary, a backend loss resumes on raw adb, the step is
   *  journaled and committed fenced on the lease token. */
  private async step<T>(r: Run, name: JournalStep, fn: () => Promise<Result<T, StepError>>, patchOf?: (v: T) => Promise<{ anchorObservationId: string | null }>): Promise<T> {
    const { grant } = r.ctx;
    if (!grant.isCurrent()) throw new Stop(failed('FLOW_ABORTED', 'LEASE_LOST'));
    if (grant.preemptRequested()) throw new Stop(null, 'PREEMPTED');
    const started = this.d.core.clock.monotonicMs();
    let res: Result<T, StepError>;
    try {
      res = await fn();
      if (!res.ok && isBackendLoss(res.error) && this.d.ui.state() === 'appium') {
        const switched = await this.d.ui.switchToRaw(r.ctx.device.serial, grant, res.error.code);
        if (switched.ok) res = await fn();
      }
    } catch (e) {
      if (e instanceof Stop) await this.journal(r, name, 'FAILED', e.settlement?.outcomeCode ?? e.requeue, started, false);
      throw e;
    }
    if (!res.ok) {
      await this.journal(r, name, 'FAILED', res.error.code, started, false);
      throw new Stop(failureOf(res.error));
    }
    const patch = patchOf ? await patchOf(res.value) : undefined;
    await this.journal(r, name, 'OK', null, started, true, patch);
    await this.d.hooks.afterStep?.(name);
    return res.value;
  }

  /** A step after TAP_INTENDED: any failure is an interruption (the caller's catch reads the queue and closes). */
  private async afterTap<T>(r: Run, name: JournalStep, fn: () => Promise<Result<T, StepError>>): Promise<T> {
    const started = this.d.core.clock.monotonicMs();
    const res = await fn();
    if (!res.ok) { await this.journal(r, name, 'FAILED', res.error.code, started, false); throw new Stop(unconfirmed('INTERRUPTED_AFTER_TAP', null)); }
    await this.journal(r, name, 'OK', null, started, true);
    await this.d.hooks.afterStep?.(name);
    return res.value;
  }

  private async journal(r: Run, step: JournalStep, status: JournalStepStatus, code: string | null, startedMs: number, commit: boolean,
    patch?: { anchorObservationId?: string | null; tapIntendedAt?: Date }): Promise<void> {
    const c = this.d.core;
    const state = this.d.ui.state();
    const entry = {
      id: c.ids.next(), tenantId: c.tenantId, deviceId: r.ctx.device.id, intentId: r.ctx.intent.id, jobId: null, leaseHolder: r.ctx.grant.holder,
      leaseToken: r.ctx.grant.token, seq: ++r.seq, step, status, code: code === null ? null : code.slice(0, 80), backend: state === 'down' ? null : state,
      durationMs: Math.max(0, c.clock.monotonicMs() - startedMs), evidenceId: null, actorKind: 'system', actorId: 'phone:flow', at: c.clock.wallNow(),
    };
    if (!commit) { await c.journal.append(null, entry); return; }
    await c.uow.run(async (tx) => {
      const fenced = await c.intents.recordStep(tx, c.tenantId, r.ctx.intent.id, step, r.ctx.grant.token, patch);
      if (!fenced) throw new Stop(r.irreversible ? unconfirmed('INTERRUPTED_AFTER_TAP', null) : failed('FLOW_ABORTED', 'LEASE_LOST'));
      await c.journal.append(tx, entry);
    });
  }

  private hop(r: Run, hop: HopName): void {
    const i = r.ctx.intent;
    this.d.core.hops.publishHop({ correlationId: i.correlationId, hop, service: 'phone', at: this.d.core.clock.wallNow().toISOString(), turnId: i.turnId, probeRunId: i.probeRunId, probeTurn: i.probeRunId === null ? null : 1, sourceAt: null });
  }

  private async versionCheck(r: Run): Promise<Result<void, StepError>> {
    const { ctx } = r;
    const res = await this.d.adb.execOut({ serial: ctx.device.serial, args: ['dumpsys', 'package', ctx.flow.packageName], timeoutMs: this.d.callTimeoutMs, successMarker: /versionName=/ }, null);
    if (!res.ok) return err(adbUiError(res));
    const v = parsePackageVersion(res.text);
    if (v === null) return err({ code: 'IO', message: `${ctx.flow.packageName} is not installed` });
    if (ctx.knownVersion !== null && v.versionName !== ctx.knownVersion) {
      await this.d.hooks.onVersionChanged(ctx.account, v.versionName);
      throw new Stop(failed('FLOW_ABORTED', 'APP_VERSION_CHANGED'));
    }
    await this.d.core.uow.run((tx) => this.d.core.intents.transition(tx, this.d.core.tenantId, ctx.intent.id, ['RUNNING'], 'RUNNING', { appVersionName: v.versionName }));
    if (!ctx.versionValidated && ctx.intent.kind === 'REPLY' && !ctx.recipientIsPairedProbe) throw new Stop(failed('UNVALIDATED_APP_VERSION', null));
    return ok(undefined);
  }

  /** VERIFY_SCREEN: CHAT, after at most three dialog decisions (spec §7.5 "Diyalog politikası"). */
  private async expectChat(r: Run): Promise<Result<ScreenRead, StepError>> {
    const { ctx } = r;
    for (let i = 0; i < 4; i++) {
      const s = await r.io.screen(ctx.flow.data);
      if (!s.ok) return s;
      switch (s.value.screenClass) {
        case 'CHAT': return s;
        case 'RESTRICTION': {
          const evidenceId = await this.capture(r, s.value.pageSource);
          await this.d.hooks.onRestriction(ctx.account, evidenceId);
          throw new Stop(failed('CHANNEL_HALTED', 'RESTRICTED'));
        }
        case 'MESSAGE_REQUEST': throw new Stop(failed('CHANNEL_HUMAN_ONLY', 'MESSAGE_REQUEST_PENDING'));
        case 'SYSTEM_DIALOG': await this.handleDialog(r, s.value); continue;
        default: return err({ code: 'UI_STEP_FAILED', message: `expected CHAT, saw ${s.value.screenClass}` });
      }
    }
    return err({ code: 'UI_STEP_FAILED', message: 'the dialogs did not clear' });
  }

  private async handleDialog(r: Run, screen: ScreenRead): Promise<void> {
    const { ctx } = r;
    const key = screen.dialogId ?? 'unknown';
    const occurrence = r.dialogs.get(key) ?? 0;
    const decision = decideDialog({ dialogId: screen.dialogId, rules: ctx.flow.data.dialogs, occurrence, backTried: r.backTried });
    const started = this.d.core.clock.monotonicMs();
    switch (decision.kind) {
      case 'security':                                                     // nothing is touched (spec §7.5); P1
        this.d.hooks.onSecurityDialog(ctx.device.id, decision.ruleId);
        throw new Stop(failed('FLOW_ABORTED', 'SECURITY_DIALOG'));
      case 'human-only': {                                                 // never a tap on an unclassified dialog
        const evidenceId = await this.capture(r, screen.pageSource);
        await this.d.hooks.onUnknownDialog(ctx.account, evidenceId);
        throw new Stop(failed('FLOW_ABORTED', 'UNKNOWN_DIALOG'));
      }
      case 'back':
        r.backTried = true;
        await r.io.key('KEYCODE_BACK');
        await this.journal(r, 'DIALOG_ACTION', 'OK', 'BACK', started, false);
        return;
      case 'act':
        for (const action of decision.actions) {
          if (action.do === 'TAP') await r.io.tapOn(action.selector);
          else { await this.d.adb.forceStop(ctx.device.serial, ctx.flow.packageName, ctx.grant); await r.io.launch(ctx.flow.packageName); }
        }
        r.dialogs.set(key, occurrence + 1);
        await this.journal(r, 'DIALOG_ACTION', 'OK', decision.ruleId, started, false);
    }
  }

  /** VERIFY_RECIPIENT (spec §7.5 "Alıcı kanıtı"): a display name is never proof. */
  private verifyHeader(r: Run, screen: ScreenRead): Result<{ needsContactInfo: boolean; title: string | null }, StepError> {
    const { ctx } = r;
    const q = ctx.flow.parseThread(screen.pageSource);
    if (q === null) return err({ code: 'UI_STEP_FAILED', message: 'no conversation queue on screen' });
    if (q.isGroup) return err({ code: 'GROUP_THREAD', message: 'the open chat is a group' });
    const want = this.recipient(ctx);
    if (q.identity !== null) return q.identity.kind === want.kind && q.identity.value === want.value ? ok({ needsContactInfo: false, title: q.title }) : err({ code: 'RECIPIENT_MISMATCH', message: 'header identity differs' });
    const known = ctx.thread !== null && ctx.thread.recordedTitle !== null && q.title === ctx.thread.recordedTitle;
    return ok({ needsContactInfo: !known, title: q.title });
  }

  private async readContactInfo(r: Run, title: string | null): Promise<Result<void, StepError>> {
    const { ctx } = r;
    const id = await ctx.flow.readIdentity(r.io);
    if (!id.ok) return id;
    const want = this.recipient(ctx);
    if (id.value.identity === null || id.value.identity.kind !== want.kind || id.value.identity.value !== want.value) return err({ code: 'RECIPIENT_MISMATCH', message: 'contact info differs' });
    if (ctx.thread !== null && title !== null) {
      const threadId = ctx.thread.id;
      await this.d.core.uow.run((tx) => this.d.core.threads.update(tx, this.d.core.tenantId, threadId, { recordedTitle: title }));
    }
    return ok(undefined);
  }

  async readQueue(ctx: RunContext, io: FlowIo): Promise<ThreadQueue | null> {
    const src = await io.ui().pageSource();
    return src.ok ? ctx.flow.parseThread(src.value) : null;
  }

  /** READ_THREAD: parse, record the screen anchor, ingest the read (new inbound rows are forwarded). */
  private async readThread(r: Run): Promise<Result<ThreadQueue, StepError>> {
    const { ctx } = r;
    const src = await r.io.ui().pageSource();
    if (!src.ok) return src;
    const q = ctx.flow.parseThread(src.value);
    if (q === null) return err({ code: 'UI_STEP_FAILED', message: 'no conversation queue on screen' });
    r.anchor = anchorOf(q);
    await this.ingestRead(ctx, q);
    return ok(q);
  }

  private async ingestRead(ctx: RunContext, q: ThreadQueue): Promise<void> {
    if (ctx.thread === null) return;
    await this.d.ingest.execute({
      account: ctx.account, source: 'THREAD_READ', backlogBefore: null, timeZone: ctx.timeZone, messages: toObservedInputs(q),
      key: { conversationKey: ctx.thread.conversationKey, keySource: ctx.thread.keySource, identity: q.identity, title: q.title, isGroup: q.isGroup, isMessageRequest: q.isMessageRequest },
    });
  }

  private async ledgerAnchor(ctx: RunContext): Promise<string | null> {
    if (ctx.thread === null) return null;
    return (await this.d.core.threads.get(this.d.core.tenantId, ctx.thread.id))?.watermark.observationId ?? null;
  }

  /** CHECK_STALE (AI only): a newer inbound than the one we answer → STALE (spec §7.5 step 3). */
  private async checkStale(r: Run): Promise<Result<void, StepError>> {
    const { ctx } = r;
    const c = this.d.core;
    if (ctx.thread === null || ctx.intent.replyToMessageKey === null || ctx.intent.appAccountId === null) return ok(undefined);
    const replyTo = await c.observations.findByMessageKey(c.tenantId, ctx.intent.appAccountId, ctx.intent.replyToMessageKey);
    const newest = await c.observations.newestInbound(c.tenantId, ctx.thread.id);
    if (replyTo !== null && newest !== null && newest.id !== replyTo.id) throw new Stop(failed('STALE', null));
    return ok(undefined);
  }

  /** PERMIT (spec §7.3 "Gönderim çiti", §7.5 step 5): the halt key, the permit, gates 1–3 and 10. It first reads the
   *  screen once more: the UI backend must still answer, and the chat must still be on screen, before the irreversible
   *  section. Steps 3–5 touch no device, so without this read an Appium lost after READ_THREAD would be found only by
   *  the Send tap — after TAP_INTENDED, closing UNCONFIRMED — where the spec's switch rule resumes the flow on raw adb
   *  (the step wrapper switches on SESSION_LOST / BACKEND_DOWN and runs this step again). */
  private async permit(r: Run): Promise<Result<void, StepError>> {
    const { ctx } = r;
    const c = this.d.core;
    const live = await r.io.screen(ctx.flow.data);
    if (!live.ok) return live;
    if (live.value.screenClass !== 'CHAT') return err({ code: 'UI_STEP_FAILED', message: `expected CHAT before TAP_INTENDED, saw ${live.value.screenClass}` });
    const halt = await this.d.halted.read();
    if (halt === 'halted') throw new Stop(failed('SENDS_HALTED', null));
    if (halt === 'unreadable') throw new Stop(failed('PERMIT_TIMEOUT', null));
    if (ctx.intent.kind === 'REPLY' && ctx.intent.turnId !== null) {
      const a = await this.d.permit.check(ctx.intent.turnId, { correlationId: ctx.intent.correlationId, causationId: null });
      if (a.decision === 'timeout') throw new Stop(failed('PERMIT_TIMEOUT', null));
      if (a.decision === 'deny') throw new Stop(failed(a.code, null));
    }
    const now = c.clock.wallNow();
    const device = await c.devices.get(c.tenantId, ctx.device.id);
    const account = await c.accounts.get(c.tenantId, ctx.account.id);
    const hour = await c.intents.countTapIntended(c.tenantId, ctx.account.id, new Date(now.getTime() - 3_600_000));
    const day = await c.intents.countTapIntended(c.tenantId, ctx.account.id, new Date(now.getTime() - 86_400_000));
    const refusal = evaluatePreTapGates({
      command: ctx.intent.kind === 'REPLY' ? 'im-send' : 'probe-send', replyTargetKnown: true, riskAccepted: this.d.riskGate.accepted(),
      deviceMode: device?.mode ?? null, halted: account?.haltedAt != null, versionValidated: true, recipientIsPairedProbe: true, author: null,
      appMode: 'AUTO', hasFlow: true, recipientKind: ctx.account.identityKind, accountIdentityKind: ctx.account.identityKind, threadIsGroup: false,
      messageRequestPending: false, textLength: 0, maxTextLength: 1, cannotReproduce: false, sendsLastHour: hour.count, sendsLastDay: day.count, notAfterPassed: false,
    });
    if (refusal !== null) throw new Stop(failed(refusal.code, refusal.detail));
    r.allowAtMs = c.clock.monotonicMs();
    this.hop(r, 'phone.permit-granted');
    return ok(undefined);
  }

  /** Step 6: the point of no return, committed in one transaction before anything irreversible. */
  private async commitTapIntended(r: Run): Promise<void> {
    const { ctx } = r;
    const c = this.d.core;
    if (!ctx.grant.isCurrent()) throw new Stop(failed('FLOW_ABORTED', 'LEASE_LOST'));
    const now = c.clock.wallNow();
    const started = c.clock.monotonicMs();
    const text = ctx.intent.text;
    // The ledger window is ordered by (createdAt, id) and the intent's id is older than the read's anchor row: the
    // EXPECTED row is written at least 1 ms after the anchor so every later window holds it (C11-14).
    const anchorId = await this.ledgerAnchor(ctx);
    const anchorRow = anchorId === null ? null : await c.observations.get(c.tenantId, anchorId);
    const expectedAt = anchorRow !== null && anchorRow.createdAt.getTime() >= now.getTime() ? new Date(anchorRow.createdAt.getTime() + 1) : now;
    try {
      await c.uow.run(async (tx) => {
        const fenced = await c.intents.recordStep(tx, c.tenantId, ctx.intent.id, 'TAP_INTENDED', ctx.grant.token, { tapIntendedAt: now });
        if (!fenced) throw new Stop(failed('FLOW_ABORTED', 'LEASE_LOST'));
        await c.journal.append(tx, {
          id: c.ids.next(), tenantId: c.tenantId, deviceId: ctx.device.id, intentId: ctx.intent.id, jobId: null, leaseHolder: ctx.grant.holder,
          leaseToken: ctx.grant.token, seq: ++r.seq, step: 'TAP_INTENDED', status: 'OK', code: null, backend: this.d.ui.state() === 'raw-adb' ? 'raw-adb' : 'appium',
          durationMs: 0, evidenceId: null, actorKind: 'system', actorId: 'phone:flow', at: now,
        });
        if (ctx.thread !== null && ctx.intent.appAccountId !== null) {
          await c.observations.insert(tx, {
            id: ctx.intent.id, tenantId: c.tenantId, appAccountId: ctx.intent.appAccountId, threadId: ctx.thread.id, messageKey: `obs:${ctx.intent.id}`,
            direction: 'OUTBOUND', kind: 'TEXT', mediaKind: null, text, textNorm: normalizeObservedText(text), textTruncated: false,
            targetObservationId: null, senderLabel: null, notificationKey: null, notifPostedAt: null, notifMessageAt: null,
            screenDay: null, screenMinute: null, screenOrdinal: null, firstSource: 'SEND', seenInNotificationAt: null, seenInThreadAt: null,
            state: 'EXPECTED', logReason: null, automationAllowed: null, suppressionReason: null, intentId: ctx.intent.id, turnId: ctx.intent.turnId,
            eventId: null, forwardedAt: null, forwardAttempts: 0, nextRepublishAt: null, ingestedAt: null, probeRunId: ctx.intent.probeRunId,
            probeToken: null, editedAt: null, deletedAt: null, correlationId: ctx.intent.correlationId, createdAt: expectedAt, lastSeenAt: now,
          });
        }
        await c.audit.append(tx, audit(c, { actor: SYSTEM_ACTOR, action: 'TAP_INTENDED', targetKind: 'intent', targetId: ctx.intent.id, correlationId: ctx.intent.correlationId, detail: { attemptNo: ctx.intent.attemptNo } }));
      });
    } catch (e) {
      throw e instanceof Stop ? e : new Stop(failed('FLOW_ABORTED', 'DB_UNAVAILABLE'));
    }
    r.irreversible = true;
    ctx.grant.enterIrreversible();
    void started;
    await this.d.hooks.afterStep?.('TAP_INTENDED');
  }

  /** Step 7 (after-tap-intended apps): type with setValue only now; null = the field equals the body, go on to Send. */
  private async typeAfterTapIntended(r: Run): Promise<Settlement | null> {
    const { ctx } = r;
    const ui = r.io.ui();
    const field = await this.afterTap(r, 'SET_TEXT', async () => {
      const el = await ui.find(ctx.flow.data.selectors['composeField'] ?? [], { timeoutMs: this.d.stepTimeoutMs });
      if (!el.ok) return el;
      const typed = await ui.setText(el.value, ctx.intent.text, ctx.grant);
      return typed.ok ? ok(el.value) : typed;
    });
    r.composeMayHoldText = true;
    const read = await ui.readText(field);
    await this.journal(r, 'VERIFY_TEXT', read.ok && read.value === ctx.intent.text ? 'OK' : 'FAILED', read.ok ? (read.value === ctx.intent.text ? null : 'FIELD_DIFFERS') : read.error.code, this.d.core.clock.monotonicMs(), read.ok && read.value === ctx.intent.text);
    if (read.ok && read.value === ctx.intent.text) return null;
    await this.clearCompose(r);
    const q = await this.readQueue(ctx, r.io);
    if (q === null) return unconfirmed('TEXT_FIELD_CHANGED', null);
    const outbound = belowAnchor(q, r.anchor).filter((b) => b.direction === 'OUTBOUND').length;
    return outbound > (await this.ledgerOutboundBelowAnchor(ctx, null)) ? sent() : failed('TEXT_MISMATCH', null);
  }

  private async tapSend(r: Run): Promise<Result<void, StepError>> {
    const { ctx } = r;
    const c = this.d.core;
    const tapped = await this.d.sendTap.tapSend({ targetPackage: ctx.flow.packageName, ui: r.io.ui(), guard: ctx.grant, timeoutMs: this.d.stepTimeoutMs });
    if (!tapped.ok) return tapped;
    const now = c.clock.wallNow();
    await c.uow.run((tx) => c.intents.transition(tx, c.tenantId, ctx.intent.id, ['RUNNING'], 'VERIFYING', { tappedAt: now, verifyingSince: now }));
    r.composeMayHoldText = false;
    this.hop(r, 'phone.tap-done');
    return ok(undefined);
  }

  /** Rows of the ledger that already explain an identical outbound bubble below the anchor (ours excluded). */
  private async ledgerOutboundBelowAnchor(ctx: RunContext, textNorm: string | null): Promise<number> {
    const c = this.d.core;
    if (ctx.thread === null) return 0;
    const fresh = await c.intents.get(c.tenantId, ctx.intent.id);
    const rows = await c.observations.afterAnchor(c.tenantId, ctx.thread.id, fresh?.anchorObservationId ?? null, 500);
    return rows.filter((o) => o.direction === 'OUTBOUND' && o.id !== ctx.intent.id && (textNorm === null || o.textNorm === textNorm)).length;
  }

  /** Our bubble: below the anchor, more identical outbound bubbles on screen than the ledger explains, and on the server. */
  async provenOwnBubble(ctx: RunContext, queue: ThreadQueue, anchor: ScreenAnchor | null): Promise<boolean> {
    const norm = normalizeObservedText(ctx.intent.text);
    const mine = belowAnchor(queue, anchor).filter((b) => b.direction === 'OUTBOUND' && normalizeObservedText(b.text) === norm);
    const last = mine[mine.length - 1];
    return last !== undefined && SERVER_REACHED.has(last.delivery ?? '')
      && bubbleBelongsToIntent({ identicalOutboundBelowAnchorOnScreen: mine.length, identicalOutboundBelowAnchorInLedger: await this.ledgerOutboundBelowAnchor(ctx, norm) });
  }

  /** Step 9 (spec §7.5): our bubble below the anchor and on the server → SENT; clock → wait (lease renewed) up to 60 s. */
  private async verifyBubble(r: Run): Promise<Settlement> {
    const { ctx } = r;
    const started = this.d.core.clock.monotonicMs();
    const norm = normalizeObservedText(ctx.intent.text);
    const clockPolls = Math.ceil(PHONE_LIMITS.verifyQueuedOnDeviceMs / this.pollMs);
    for (let poll = 0; ; poll++) {
      ctx.grant.renew();
      const q = await this.readQueue(ctx, r.io);
      if (q !== null && await this.provenOwnBubble(ctx, q, r.anchor)) {
        await this.journal(r, 'VERIFY_BUBBLE', 'OK', 'SENT', started, true);
        this.hop(r, 'phone.send-verified');
        return sent();
      }
      const mine = q === null ? [] : belowAnchor(q, r.anchor).filter((b) => b.direction === 'OUTBOUND' && normalizeObservedText(b.text) === norm);
      const queued = mine[mine.length - 1]?.delivery === 'clock';
      if (queued && poll >= clockPolls) { await this.journal(r, 'VERIFY_BUBBLE', 'FAILED', 'QUEUED_ON_DEVICE', started, true); return unconfirmed('QUEUED_ON_DEVICE', null); }
      if (!queued && poll >= MISSING_POLLS) { await this.journal(r, 'VERIFY_BUBBLE', 'FAILED', 'TAP_UNVERIFIED', started, true); return unconfirmed('OUTCOME_UNKNOWN', 'TAP_UNVERIFIED'); }
      await this.d.sleeper.sleep(this.pollMs);
    }
  }

  /** Steps 9–10: the final state in one transaction, then evidence, the final read and the home screen (whose failures
   *  are journaled and change nothing, spec §7.5 "Kanıt yazılamazsa sonuç değişmez"). */
  private async settleAfterTap(r: Run, s: Settlement): Promise<FlowOutcome> {
    const c = this.d.core;
    await c.uow.run((tx) => settleIntent(c, tx, r.ctx.intent, s, { from: ['RUNNING', 'VERIFYING'], causationId: null }));
    await this.finalSteps(r);
    return { kind: 'settled', settlement: s };
  }

  /** Any interruption after TAP_INTENDED: read the queue (on raw adb if Appium is gone) and close; never re-run. */
  private async closeAfterTap(r: Run): Promise<FlowOutcome> {
    const { ctx } = r;
    let s: Settlement = unconfirmed('INTERRUPTED_AFTER_TAP', null);
    const started = this.d.core.clock.monotonicMs();
    if (ctx.grant.isCurrent()) {
      try {
        let q = await this.readQueue(ctx, r.io);
        if (q === null && this.d.ui.state() === 'appium') {
          const switched = await this.d.ui.switchToRaw(ctx.device.serial, ctx.grant, 'SESSION_LOST');
          if (switched.ok) q = await this.readQueue(ctx, r.io);
        }
        if (q !== null && await this.provenOwnBubble(ctx, q, r.anchor)) s = sent();
      } catch { /* the outcome stays UNCONFIRMED */ }
      await this.journal(r, 'RECONCILE_READ', 'OK', s.state === 'SENT' ? 'SENT' : 'INTERRUPTED_AFTER_TAP', started, false);
    }
    return this.settleAfterTap(r, s);
  }

  private async finishBeforeTap(r: Run, s: Settlement): Promise<FlowOutcome> {
    const c = this.d.core;
    if (r.ctx.grant.isCurrent()) {
      if (r.composeMayHoldText) await this.clearCompose(r);
      await r.io.key('KEYCODE_HOME');
      await this.journal(r, 'GO_HOME', 'OK', null, c.clock.monotonicMs(), false);
    }
    await c.uow.run((tx) => settleIntent(c, tx, r.ctx.intent, s, { from: ['RUNNING'], causationId: null }));
    return { kind: 'settled', settlement: s };
  }

  private async requeue(r: Run, reason: string): Promise<FlowOutcome> {
    const c = this.d.core;
    if (r.composeMayHoldText && r.ctx.grant.isCurrent()) await this.clearCompose(r);
    await c.uow.run((tx) => c.intents.transition(tx, c.tenantId, r.ctx.intent.id, ['RUNNING'], 'QUEUED', { leaseToken: null }));
    return { kind: 'requeued', reason };
  }

  private async clearCompose(r: Run): Promise<void> {
    const started = this.d.core.clock.monotonicMs();
    const ui = r.io.ui();
    const el = await ui.find(r.ctx.flow.data.selectors['composeField'] ?? [], { timeoutMs: this.d.stepTimeoutMs });
    const cleared = el.ok ? await ui.setText(el.value, '', r.ctx.grant) : el;
    await this.journal(r, 'CLEAR_COMPOSE', cleared.ok ? 'OK' : 'FAILED', cleared.ok ? null : cleared.error.code, started, false);
    r.composeMayHoldText = !cleared.ok;
  }

  private async finalSteps(r: Run): Promise<void> {
    const { ctx } = r;
    const c = this.d.core;
    if (!ctx.grant.isCurrent()) return;
    const src = await r.io.ui().pageSource();
    await this.capture(r, src.ok ? src.value : null);
    const startedRead = c.clock.monotonicMs();
    const q = src.ok ? ctx.flow.parseThread(src.value) : null;
    if (q !== null) await this.ingestRead(ctx, q);
    await this.journal(r, 'FINAL_READ', q === null ? 'FAILED' : 'OK', q === null ? 'UNREADABLE' : null, startedRead, false);
    const home = await r.io.key('KEYCODE_HOME');
    await this.journal(r, 'GO_HOME', home.ok ? 'OK' : 'FAILED', home.ok ? null : home.error.code, c.clock.monotonicMs(), false);
  }

  /** Spec §7.5 "Kanıt": a screenshot cropped to the chat pane and the page source; capture stops at disk ≥ 95 %. */
  private async capture(r: Run, pageSource: string | null): Promise<string | null> {
    const { ctx } = r;
    const c = this.d.core;
    const started = c.clock.monotonicMs();
    try {
      const usage = await c.evidenceStore.usage();
      if (usage.diskUsedPct >= PHONE_LIMITS.evidenceStopCaptureDiskPct) { await this.journal(r, 'CAPTURE_EVIDENCE', 'SKIPPED', 'DISK_FULL', started, false); return null; }
      const png = await r.io.ui().screenshotPng();
      if (!png.ok) { await this.journal(r, 'CAPTURE_EVIDENCE', 'FAILED', png.error.code, started, false); return null; }
      const now = c.clock.wallNow();
      const expiresAt = new Date(now.getTime() + PHONE_LIMITS.evidenceRetentionMs);
      const crop = pageSource === null ? null : this.chatPane(pageSource, ctx.flow.data.chatPaneResourceId);
      const shotId = c.ids.next();
      const shot = await c.evidenceStore.save({ id: shotId, kind: 'SCREENSHOT', bytes: png.value, capturedAt: now, crop });
      if (!shot.ok) { await this.journal(r, 'CAPTURE_EVIDENCE', 'FAILED', shot.error.code, started, false); return null; }
      await c.evidence.insert(null, { id: shotId, tenantId: c.tenantId, deviceId: ctx.device.id, intentId: ctx.intent.id, threadId: ctx.thread?.id ?? null, kind: 'SCREENSHOT', ...shot.value, cropped: crop !== null, capturedAt: now, expiresAt, deletedAt: null });
      if (pageSource !== null) {
        const srcId = c.ids.next();
        const saved = await c.evidenceStore.save({ id: srcId, kind: 'PAGE_SOURCE', bytes: new TextEncoder().encode(pageSource), capturedAt: now, crop: null });
        if (saved.ok) await c.evidence.insert(null, { id: srcId, tenantId: c.tenantId, deviceId: ctx.device.id, intentId: ctx.intent.id, threadId: ctx.thread?.id ?? null, kind: 'PAGE_SOURCE', ...saved.value, cropped: false, capturedAt: now, expiresAt, deletedAt: null });
      }
      await c.journal.append(null, {
        id: c.ids.next(), tenantId: c.tenantId, deviceId: ctx.device.id, intentId: ctx.intent.id, jobId: null, leaseHolder: ctx.grant.holder, leaseToken: ctx.grant.token,
        seq: ++r.seq, step: 'CAPTURE_EVIDENCE', status: 'OK', code: null, backend: this.d.ui.state() === 'raw-adb' ? 'raw-adb' : 'appium',
        durationMs: c.clock.monotonicMs() - started, evidenceId: shotId, actorKind: 'system', actorId: 'phone:flow', at: now,
      });
      return shotId;
    } catch {
      await this.journal(r, 'CAPTURE_EVIDENCE', 'FAILED', 'EXCEPTION', started, false);
      return null;
    }
  }

  private chatPane(pageSource: string, resourceId: string | null): { x: number; y: number; w: number; h: number } | null {
    if (resourceId === null) return null;
    const tree = parseUiDump(pageSource);
    return tree === null ? null : (flattenTree(tree).find((n) => n.resourceId === resourceId)?.bounds ?? null);
  }

  private async cleanup(r: Run): Promise<void> {
    const { ctx } = r;
    try {
      if (ctx.grant.isCurrent() && this.d.ui.state() === 'raw-adb') await this.d.ui.resetIme(ctx.device.serial, ctx.grant);
    } finally {
      if (r.irreversible) ctx.grant.leaveIrreversible();
      await this.journal(r, 'LEASE_RELEASED', 'OK', null, this.d.core.clock.monotonicMs(), false).catch(() => undefined);
      ctx.grant.release();
    }
  }
}
```

- [ ] **Step 5: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows && pnpm exec tsc -b services/phone`
Expected: `Tests: 19 passed, 19 total` (the 7 of Task 19 and these 12); `tsc -b` prints nothing.

- [ ] **Step 6: Commit**

```bash
git add v2/services/phone/src/application/intents/settle.ts v2/services/phone/src/application/flows/flow-runner.ts \
  v2/services/phone/src/application/flows/flow-runner.spec.ts v2/services/phone/test/support/flow-rig.ts \
  && git commit -m "feat(v2-phone): run the ten-step send flow with the fence, TAP_INTENDED and the at-most-once close"
```

### Task 22: The restart rule (`RestartRecovery`)

**Files:**
- Create: `v2/services/phone/src/application/flows/restart-recovery.ts`
- Test: `v2/services/phone/src/application/flows/restart-recovery.spec.ts`

**Interfaces:**
- Consumes: `FlowRunner.readQueue`, `FlowRunner.provenOwnBubble`, `FlowCore`, `RunContext`, `ScreenAnchor` (Task 21); `settleIntent`, `sent`, `Settlement` (Task 21); `interruptionOutcome` (Task 5); `unconfirmed` (Task 9); `DeviceLease` (Task 13); `UiBackendManager` (Task 20); `createFlowIo` (Task 19); `AppFlowRegistry` (Task 19); `IntentRepository.inFlight` (Task 10); test: `flowRig`, `journalSteps` (Task 21), `createFlowRegistry` (Task 19).
- Produces: `interface RestartResult { requeued: string[]; sent: string[]; unconfirmed: string[] }`; `class RestartRecovery { constructor(d: { core: FlowCore; runner: FlowRunner; lease: DeviceLease; ui: UiBackendManager; adb: AdbPort; flows: AppFlowRegistry; stepTimeoutMs: number; callTimeoutMs: number; timeZone: () => string }); execute(): Promise<RestartResult> }`.

Spec §7.5 "En çok bir kez" ("Baştan deneme yalnız son işlenmiş adım `TAP_INTENDED`'dan önceyse yapılır"); contracts §6.5(e)
"Restart rule", D194. Run once at start-up, before the intent runner (Task 37 wires the order). For every `RUNNING` or
`VERIFYING` intent: `interruptionOutcome(lastStep)` — before `TAP_INTENDED` the intent goes back to `QUEUED` (its
`notAfter` then applies); at or after it, a `RECONCILE` lease reads the thread once (after `ime reset`) and the intent
closes `SENT` only when our bubble is proven below the anchor recorded at `READ_THREAD` (the anchor row's screen
position; an anchor that is not on screen proves nothing) and reached the server — otherwise
`UNCONFIRMED{PROCESS_RESTARTED}`. The intent is never run again; nothing is tapped.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/flows/restart-recovery.spec.ts`:

```ts
// v2/services/phone/src/application/flows/restart-recovery.spec.ts — a process that died mid-flow (synthetic data).
import type { JournalStep } from '@jeeta/contracts';
import { flowRig, journalSteps, type FlowRig } from '../../../test/support/flow-rig';
import { T } from '../../../test/support/rows';
import { createFlowRegistry } from '../../composition/flows';
import { DeviceLease } from '../lease/device-lease';
import type { RunContext } from './flow-runner';
import { RestartRecovery } from './restart-recovery';

/** The flow stops forever after `at` was journaled — as if the process died there. */
async function crashAt(rig: FlowRig, at: JournalStep): Promise<RunContext> {
  rig.hooks.onAfterStep = (s) => (s === at ? new Promise<void>(() => undefined) : undefined);
  const ctx = await rig.context();
  void rig.runner.run(ctx);
  for (let i = 0; i < 500 && !journalSteps(rig.w, ctx.intent.id).includes(at); i++) await new Promise((r) => setImmediate(r));
  return ctx;
}
function restarted(rig: FlowRig): RestartRecovery {
  return new RestartRecovery({
    core: rig.core, runner: rig.runner, lease: new DeviceLease({ clock: rig.w.clock, scheduler: rig.w.clock, bootId: 'boot2' }), ui: rig.ui,
    adb: rig.sim.adb, flows: createFlowRegistry([{ accountPackage: 'com.whatsapp.w4b', flow: rig.flow }]), stepTimeoutMs: 200, callTimeoutMs: 1_000,
    timeZone: () => rig.sim.timeZone,
  });
}

describe('RestartRecovery (spec §7.5 "En çok bir kez", D194)', () => {
  it('an intent stopped before TAP_INTENDED goes back to QUEUED; nothing touches the phone', async () => {
    const rig = await flowRig();
    const ctx = await crashAt(rig, 'PERMIT');
    const r = await restarted(rig).execute();
    expect(r).toEqual({ requeued: [ctx.intent.id], sent: [], unconfirmed: [] });
    expect(await rig.w.intents.get(T, ctx.intent.id)).toMatchObject({ state: 'QUEUED', leaseToken: null });
    expect(rig.taps()).toBe(0);
  });

  it('a RUNNING intent past TAP_INTENDED is read and closed, never re-run: no bubble → UNCONFIRMED{PROCESS_RESTARTED}', async () => {
    const rig = await flowRig();
    const ctx = await crashAt(rig, 'TAP_INTENDED');
    rig.sim.ime = 'com.android.adbkeyboard/.AdbIME';
    const r = await restarted(rig).execute();
    expect(r).toEqual({ requeued: [], sent: [], unconfirmed: [ctx.intent.id] });
    expect(await rig.w.intents.get(T, ctx.intent.id)).toMatchObject({ state: 'UNCONFIRMED', outcomeCode: 'PROCESS_RESTARTED' });
    expect(rig.taps()).toBe(0);
    expect(rig.sim.delivered).toEqual([]);
    expect(rig.sim.ime).not.toBe('com.android.adbkeyboard/.AdbIME');
    expect(await rig.w.intents.inFlight(T)).toEqual([]);
  });

  it('a VERIFYING intent whose bubble is on screen below the anchor with a tick closes SENT', async () => {
    const rig = await flowRig();
    const ctx = await crashAt(rig, 'TAP_DONE');
    expect(rig.sim.delivered).toHaveLength(1);
    const r = await restarted(rig).execute();
    expect(r.sent).toEqual([ctx.intent.id]);
    expect(rig.taps()).toBe(1);
    expect(rig.w.events.ofType('phone.im-send-settled').map((e) => (e.data as { outcome: { status: string } }).outcome.status)).toEqual(['SENT']);
    expect(journalSteps(rig.w, ctx.intent.id)).toContain('RESTART_RECOVERY');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows/restart-recovery`
Expected: FAIL with `Cannot find module './restart-recovery'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/flows/restart-recovery.ts`:

```ts
// v2/services/phone/src/application/flows/restart-recovery.ts — spec §7.5 "En çok bir kez"; contracts §6.5(e) "Restart
// rule", D194: at start-up, an intent before TAP_INTENDED is re-queued; one at or after it is read once and closed.
import type { AdbPort } from '@jeeta/contracts';
import { interruptionOutcome } from '../../domain/flow/steps';
import { unconfirmed } from '../../domain/intents/send-status';
import { sent, settleIntent, type Settlement } from '../intents/settle';
import type { DeviceLease } from '../lease/device-lease';
import type { AppFlowRegistry } from '../ports/app-flow-registry.port';
import type { IntentRecord } from '../ports/intent.repository.port';
import type { UiBackendManager } from '../ui/ui-backend-manager';
import { createFlowIo } from './flow-io';
import type { FlowCore, FlowRunner, RunContext, ScreenAnchor } from './flow-runner';

export interface RestartResult { requeued: string[]; sent: string[]; unconfirmed: string[] }

export class RestartRecovery {
  constructor(private readonly d: {
    core: FlowCore; runner: FlowRunner; lease: DeviceLease; ui: UiBackendManager; adb: AdbPort; flows: AppFlowRegistry;
    stepTimeoutMs: number; callTimeoutMs: number; timeZone: () => string;
  }) {}

  async execute(): Promise<RestartResult> {
    const c = this.d.core;
    const result: RestartResult = { requeued: [], sent: [], unconfirmed: [] };
    for (const intent of await c.intents.inFlight(c.tenantId)) {
      if (interruptionOutcome(intent.lastStep).kind === 'requeue') {
        const moved = await c.uow.run((tx) => c.intents.transition(tx, c.tenantId, intent.id, ['RUNNING', 'VERIFYING'], 'QUEUED', { leaseToken: null }));
        if (moved.kind === 'ran' && moved.value) { result.requeued.push(intent.id); await this.journal(intent, 'REQUEUED'); }
        continue;
      }
      const s = await this.readAndClose(intent);
      (s.state === 'SENT' ? result.sent : result.unconfirmed).push(intent.id);
    }
    return result;
  }

  private async readAndClose(intent: IntentRecord): Promise<Settlement> {
    const c = this.d.core;
    const t = c.tenantId;
    let s: Settlement = unconfirmed('PROCESS_RESTARTED', null);
    const account = intent.appAccountId === null ? null : await c.accounts.get(t, intent.appAccountId);
    const device = account === null ? null : await c.devices.get(t, account.deviceId);
    const flow = account === null ? null : this.d.flows.get(account.packageName);
    const thread = intent.threadId === null ? null : await c.threads.get(t, intent.threadId);
    const anchorRow = intent.anchorObservationId === null ? null : await c.observations.get(t, intent.anchorObservationId);
    const grant = device === null ? null : this.d.lease.tryAcquire({ holder: 'RECONCILE', intentId: intent.id });
    try {
      if (account !== null && device !== null && flow !== null && thread !== null && grant !== null && anchorRow !== null && anchorRow.screenOrdinal !== null) {
        const ui = await this.d.ui.ensure(device.serial, grant);
        if (ui.ok) {
          await this.d.ui.resetIme(device.serial, grant);
          const io = createFlowIo({ serial: device.serial, guard: grant, adb: this.d.adb, ui: () => this.d.ui.current(), stepTimeoutMs: this.d.stepTimeoutMs, callTimeoutMs: this.d.callTimeoutMs, data: flow.data });
          const identity = thread.identityKind !== null && thread.identityValue !== null ? { kind: thread.identityKind, value: thread.identityValue } : null;
          const opened = await flow.openForRead(io, { conversationKey: thread.conversationKey, identity, title: thread.lastTitle });
          if (opened.ok) {
            const ctx: RunContext = { intent, account, device, thread, flow, grant, knownVersion: null, versionValidated: true, recipientIsPairedProbe: false, timeZone: this.d.timeZone() };
            // An anchor that is not on screen proves nothing (count = no fallback slice).
            const anchor: ScreenAnchor = { count: Number.MAX_SAFE_INTEGER, last: { direction: anchorRow.direction, textNorm: anchorRow.textNorm, day: anchorRow.screenDay, minute: anchorRow.screenMinute, ordinal: anchorRow.screenOrdinal } };
            const q = await this.d.runner.readQueue(ctx, io);
            if (q !== null && await this.d.runner.provenOwnBubble(ctx, q, anchor)) s = sent();
          }
          await io.key('KEYCODE_HOME');
        }
      }
    } finally {
      await c.uow.run((tx) => settleIntent(c, tx, intent, s, { from: ['RUNNING', 'VERIFYING'], causationId: null }));
      await this.journal(intent, s.state === 'SENT' ? 'SENT' : 'PROCESS_RESTARTED', device?.id ?? null, grant?.token ?? null);
      grant?.release();
    }
    return s;
  }

  private async journal(intent: IntentRecord, code: string, deviceId: string | null = null, leaseToken: string | null = null): Promise<void> {
    const c = this.d.core;
    const account = deviceId === null && intent.appAccountId !== null ? await c.accounts.get(c.tenantId, intent.appAccountId) : null;
    const device = deviceId ?? account?.deviceId ?? null;
    if (device === null) return;
    await c.journal.append(null, {
      id: c.ids.next(), tenantId: c.tenantId, deviceId: device, intentId: intent.id, jobId: null, leaseHolder: 'RECONCILE', leaseToken,
      seq: 1_000, step: 'RESTART_RECOVERY', status: 'OK', code, backend: null, durationMs: null, evidenceId: null,
      actorKind: 'system', actorId: 'phone:restart', at: c.clock.wallNow(),
    });
  }
}
```

The restart row takes `seq` 1,000 so it sorts after every step the dead flow journaled (a flow journals far fewer than
1,000 steps).

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows/restart-recovery && pnpm exec tsc -b services/phone`
Expected: `Tests: 3 passed, 3 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/flows/restart-recovery.ts v2/services/phone/src/application/flows/restart-recovery.spec.ts \
  && git commit -m "feat(v2-phone): re-queue or read-and-close the intents a restart finds in flight"
```

### Task 23: The notification reader (1 s, outside the lease)

**Files:**
- Create: `v2/services/phone/src/application/observations/notification-reader.ts`
- Test: `v2/services/phone/src/application/observations/notification-reader.spec.ts`

**Interfaces:**
- Consumes: `NotificationSource`, `NotificationRecord`, `ReconcileTrigger`, `PHONE_LIMITS` from `@jeeta/contracts`; `routeRecords` (Task 6), `messagesOf` (Task 6); `reconcileTriggers` (Task 5); `IngestObservations`, `ObservedMessageInput` (Task 18); `AppFlow`, `AppFlowRegistry` (Task 19); `RiskGatePort` (plan 05); `JobQueue.enqueue` (`@jeeta/persistence`); test: `DeviceSim`, `fixtureFlow` (Task 19), `memoryWorld` (Task 11), `RingThreadKeyHasher` (Task 14).
- Produces: `interface ActiveDevice { id: string; serial: string; ready: boolean }`; `interface NotifPollMetrics { gated: boolean; lagMs: number | null; lastOkAgeMs: number | null; notifUnrouted: number; notifUnkeyed: number; notifIgnored: number; lastError: string | null }`; `type ReaderCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'jobs' | 'accounts' | 'threads' | 'observations'>`; `interface NotificationReaderDeps { core: ReaderCore; source: NotificationSource; flows: AppFlowRegistry; ingest: IngestObservations; riskGate: RiskGatePort; families: readonly string[]; timeoutMs: number; device: () => ActiveDevice | null; timeZone: () => string; onLoggedOut(account: AppAccountRecord): Promise<void>; onIdentityUpgraded(threadId: string): Promise<void> }`; `class NotificationReader { constructor(d: NotificationReaderDeps); tick(): Promise<void>; metrics(): NotifPollMetrics; resetBaseline(appAccountId: string): void }`; `enqueueReconcile(core: Pick<PhoneCore, 'tenantId' | 'clock' | 'jobs'>, appAccountId: string, threadId: string | null, trigger: ReconcileTrigger): Promise<void>` (dedup `reconcile:<threadId>` / `reconcile:list:<appAccountId>`).

Spec §7.5 "Gelen mesaj", "Uzlaştırma", the known-losses table; T8; contracts §6.5(e) "Inbound", "Reconciliation triggers",
"Risk gate", C11-9. One `poll` per second with the guard `null` (never the lease, never UiAutomation; the source calls
`dumpsys notification --noredact p <family>` once per family), every record routed by the exact
`(package, Android user)` of a live account that has a flow — the flow's `packageName` is the routing package (the
fixture app in the tests, the account's own package in production). Per record: the passive logout notice →
`onLoggedOut`; the flow's `threadKeyOf` → `'ignore'` (broadcast lists, communities, channels, status: never written),
`null` (no stable key: a chat-list reconciliation, C11-9) or a key whose messages go to `IngestObservations` with the
account's backlog boundary. Triggers enqueue `phone.reconcile-thread` jobs: the record-level triggers of Task 5
(`TRUNCATED_TEXT`, `MEDIA_PLACEHOLDER`, `MESSAGES_FULL`, `GAP`, `WEAK_IDENTITY`) and `NOTIFICATION_VANISHED` (a key seen in
the last readable poll is gone while an inbound row of its thread was never read on screen). An unreadable dump changes
nothing — no message is concluded absent and no key vanishes. While the risk gate is not open the reader reads nothing
and reports itself `gated` (the `phone.notif-poll` check is `unknown` then, contracts §6.5(f)).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/observations/notification-reader.spec.ts`:

```ts
// v2/services/phone/src/application/observations/notification-reader.spec.ts — synthetic data only (spec §10.6).
import type { HopMark, NotificationPollResult, NotificationRecord, NotificationSource } from '@jeeta/contracts';
import { DeviceSim } from '../../../test/support/device-sim';
import { fixtureFlow } from '../../../test/support/fixture-flow';
import { memoryWorld } from '../../../test/support/memory-world';
import { accountRow, deviceRow } from '../../../test/support/rows';
import { RingThreadKeyHasher } from '../../adapters/outbound/crypto/thread-key-hasher.adapter';
import { createFlowRegistry } from '../../composition/flows';
import { IngestObservations } from './ingest-observations';
import { NotificationReader } from './notification-reader';

const CUSTOMER = '+905000000001';
function rig(opts: { source?: NotificationSource; accepted?: boolean } = {}) {
  const w = memoryWorld();
  const sim = new DeviceSim(w.clock);
  const core = { ...w, hasher: new RingThreadKeyHasher(`pk1:${Buffer.alloc(32, 7).toString('base64')}`), hops: { publishHop: (_m: HopMark): void => undefined } };
  const device = deviceRow({ serial: sim.serial });
  const account = accountRow(device.id);
  w.accounts.rows.push(account);
  const flow = fixtureFlow();
  const ingest = new IngestObservations(core, { automationModeOf: () => Promise.resolve('AUTO') });
  let polls = 0;
  const source = opts.source ?? sim.notifications;
  const loggedOut: string[] = [];
  const upgraded: string[] = [];
  const reader = new NotificationReader({
    core: w, source: { poll: (s, p, t) => { polls++; return source.poll(s, p, t); } }, flows: createFlowRegistry([{ accountPackage: 'com.whatsapp.w4b', flow }]),
    ingest, riskGate: { accepted: () => opts.accepted ?? true, lastReadAgeMs: () => 0 }, families: ['dev.jeeta'], timeoutMs: 800,
    device: () => ({ id: device.id, serial: sim.serial, ready: true }), timeZone: () => sim.timeZone,
    onLoggedOut: (a) => { loggedOut.push(a.id); return Promise.resolve(); }, onIdentityUpgraded: (id) => { upgraded.push(id); return Promise.resolve(); },
  });
  return { w, sim, account, reader, polls: () => polls, loggedOut, upgraded };
}
const record = (over: Partial<NotificationRecord>): NotificationRecord => ({
  key: '0|dev.jeeta.fixturechat|9|x|10123', packageName: 'dev.jeeta.fixturechat', userId: 0, postedAtMs: Date.parse('2026-10-02T10:00:00.000Z'), whenMs: null,
  channelId: 'msgs', category: 'msg', isGroupSummary: false, isGroupConversation: false, shortcutId: null, tag: null, title: 'x', conversationTitle: null,
  text: 'x', selfDisplayName: null, messages: [], extras: {}, ...over,
});
const stub = (records: NotificationRecord[]): NotificationSource => ({ poll: (): Promise<NotificationPollResult> => Promise.resolve({ ok: true, records, durationMs: 4 }) });

describe('NotificationReader (spec §7.5 "Gelen mesaj", T8)', () => {
  it('routes by (package, user) and forwards each new message once across repeated polls', async () => {
    const r = rig();
    await r.reader.tick();
    r.sim.customerWrites(CUSTOMER, 'Merhaba');
    await r.w.clock.advance(1_000);
    await r.reader.tick();
    await r.reader.tick();
    await r.reader.tick();
    expect(r.w.events.ofType('phone.im-inbound-observed')).toHaveLength(1);
    expect(r.reader.metrics()).toMatchObject({ gated: false, lagMs: 1, lastOkAgeMs: 0, notifUnrouted: 0, lastError: null });
  });

  it('an unreadable dump is not "no messages": nothing is concluded and no key vanishes', async () => {
    const r = rig();
    await r.reader.tick();
    r.sim.customerWrites(CUSTOMER, 'Merhaba');
    await r.w.clock.advance(1_000);
    await r.reader.tick();
    r.sim.failNextNotificationPoll('MARKER_MISSING');
    await r.w.clock.advance(3_000);
    await r.reader.tick();
    expect(r.reader.metrics()).toMatchObject({ lastError: 'MARKER_MISSING', lastOkAgeMs: 3_000 });
    expect(r.w.jobs.pending('phone.reconcile-thread')).toEqual([]);
  });

  it('while the risk gate is not open nothing is read and the reader says it is gated', async () => {
    const r = rig({ accepted: false });
    await r.reader.tick();
    expect(r.polls()).toBe(0);
    expect(r.reader.metrics().gated).toBe(true);
  });

  it('a 1,024-character text, a vanished unread notification and a record without a stable key enqueue reconciliations', async () => {
    const r = rig();
    await r.reader.tick();
    r.sim.customerWrites(CUSTOMER, 'a'.repeat(1_024));
    await r.w.clock.advance(1_000);
    await r.reader.tick();
    expect(r.w.jobs.pending('phone.reconcile-thread').map((j) => j.payload['trigger'])).toEqual(['TRUNCATED_TEXT']);
    const thread = r.w.threads.rows[0];
    r.sim.contact(CUSTOMER).unread = 0;                  // the notification was dismissed on the phone, never read here
    await r.reader.tick();
    expect(r.w.jobs.pending('phone.reconcile-thread').map((j) => [j.dedupKey, j.payload['trigger']])).toEqual([[`reconcile:${thread?.id ?? ''}`, 'TRUNCATED_TEXT']]);
    const unkeyed = rig({ source: stub([record({ messages: [{ text: 'merhaba', timeMs: Date.parse('2026-10-02T10:00:00.000Z'), sender: 'Biri', senderKey: null }] })]) });
    await unkeyed.reader.tick();
    expect(unkeyed.w.jobs.pending('phone.reconcile-thread').map((j) => [j.dedupKey, j.payload['trigger']])).toEqual([[`reconcile:list:${unkeyed.account.id}`, 'WEAK_IDENTITY']]);
    expect(unkeyed.reader.metrics().notifUnkeyed).toBe(1);
    expect(unkeyed.w.events.events()).toEqual([]);
  });

  it('a vanished notification whose inbound was never read on screen enqueues NOTIFICATION_VANISHED', async () => {
    const r = rig();
    await r.reader.tick();
    r.sim.customerWrites(CUSTOMER, 'Merhaba');
    await r.w.clock.advance(1_000);
    await r.reader.tick();
    r.sim.contact(CUSTOMER).unread = 0;
    await r.reader.tick();
    expect(r.w.jobs.pending('phone.reconcile-thread').map((j) => j.payload['trigger'])).toEqual(['NOTIFICATION_VANISHED']);
  });

  it('backlog before the first poll is FIRST_SYNC; status is ignored; another package is unrouted; a logout notice is reported', async () => {
    const r = rig();
    r.sim.customerWrites(CUSTOMER, 'dünden');
    await r.w.clock.advance(1_000);
    await r.reader.tick();
    expect(r.w.events.ofType('phone.im-inbound-observed')[0]?.data).toMatchObject({ automation: { state: 'suppressed', code: 'FIRST_SYNC' } });
    const s = rig({ source: stub([
      record({ channelId: 'status', shortcutId: 'th-905000000003', text: 'durum' }),
      record({ packageName: 'com.example.other', key: '0|com.example.other|1|t|1' }),
      record({ key: '0|dev.jeeta.fixturechat|2|t|1', title: 'Fixture', text: 'You have been logged out' }),
    ]) });
    await s.reader.tick();
    expect(s.reader.metrics()).toMatchObject({ notifIgnored: 1, notifUnrouted: 1 });
    expect(s.loggedOut).toEqual([s.account.id]);
    expect(s.w.events.events()).toEqual([]);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/observations/notification-reader`
Expected: FAIL with `Cannot find module './notification-reader'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/observations/notification-reader.ts`:

```ts
// v2/services/phone/src/application/observations/notification-reader.ts — spec §7.5 "Gelen mesaj" (T8): the
// notification dump is the authoritative source, read every second, outside the device lease, without UiAutomation.
import type { NotificationRecord, NotificationSource, ReconcileTrigger } from '@jeeta/contracts';
import { messagesOf } from '../../domain/notifications/candidates';
import { routeRecords } from '../../domain/notifications/routing';
import { reconcileTriggers } from '../../domain/reconcile/triggers';
import type { PhoneCore } from '../core';
import type { AppFlow } from '../flows/app-flow';
import type { AppAccountRecord } from '../ports/app-account.repository.port';
import type { AppFlowRegistry } from '../ports/app-flow-registry.port';
import type { RiskGatePort } from '../ports/risk-gate.port';
import type { IngestObservations, ObservedMessageInput } from './ingest-observations';

export interface ActiveDevice { id: string; serial: string; ready: boolean }
export interface NotifPollMetrics {
  gated: boolean; lagMs: number | null; lastOkAgeMs: number | null;
  notifUnrouted: number; notifUnkeyed: number; notifIgnored: number; lastError: string | null;
}
export type ReaderCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'jobs' | 'accounts' | 'threads' | 'observations'>;
export interface NotificationReaderDeps {
  core: ReaderCore; source: NotificationSource; flows: AppFlowRegistry; ingest: IngestObservations; riskGate: RiskGatePort;
  families: readonly string[]; timeoutMs: number; device: () => ActiveDevice | null; timeZone: () => string;
  /** The passive logout signal (spec §7.5): Task 29 halts the app account (LOGGED_OUT). */
  onLoggedOut(account: AppAccountRecord): Promise<void>;
  /** A thread's identity went weak → strong (Task 24 sends merge-contact). */
  onIdentityUpgraded(threadId: string): Promise<void>;
}

export async function enqueueReconcile(core: Pick<PhoneCore, 'tenantId' | 'clock' | 'jobs'>, appAccountId: string, threadId: string | null, trigger: ReconcileTrigger): Promise<void> {
  await core.jobs.enqueue(null, {
    tenantId: core.tenantId, kind: 'phone.reconcile-thread', runAt: core.clock.wallNow(), payload: { appAccountId, threadId, trigger },
    dedupKey: threadId === null ? `reconcile:list:${appAccountId}` : `reconcile:${threadId}`,
  });
}

interface Routable { id: string; packageName: string; androidUserId: number; account: AppAccountRecord; flow: AppFlow }

export class NotificationReader {
  private gated = false;
  private lastOkMs: number | null = null;
  private lagMs: number | null = null;
  private lastError: string | null = null;
  private counts = { unrouted: 0, unkeyed: 0, ignored: 0 };
  private readonly baselines = new Map<string, Date>();               // appAccountId → first readable poll in this process
  private tracked = new Map<string, { appAccountId: string; threadId: string }>();   // record key → thread (last readable poll)
  private running = false;

  constructor(private readonly d: NotificationReaderDeps) {}

  metrics(): NotifPollMetrics {
    const now = this.d.core.clock.monotonicMs();
    return {
      gated: this.gated, lagMs: this.lagMs, lastOkAgeMs: this.lastOkMs === null ? null : now - this.lastOkMs,
      notifUnrouted: this.counts.unrouted, notifUnkeyed: this.counts.unkeyed, notifIgnored: this.counts.ignored, lastError: this.lastError,
    };
  }

  /** A reinstall or re-login (Task 29): what the notifications hold from before now is backlog again. */
  resetBaseline(appAccountId: string): void { this.baselines.delete(appAccountId); }

  async tick(): Promise<void> {
    if (this.running) return;                                          // no overlap (the cadence is 1 s, the budget 800 ms)
    this.running = true;
    try { await this.poll(); } finally { this.running = false; }
  }

  private async poll(): Promise<void> {
    const c = this.d.core;
    this.gated = this.d.riskGate.accepted() !== true;
    if (this.gated) return;
    const device = this.d.device();
    if (device === null || !device.ready) return;
    const routable: Routable[] = [];
    for (const account of await c.accounts.listLive(c.tenantId)) {
      const flow = this.d.flows.get(account.packageName);
      if (flow !== null) routable.push({ id: account.id, packageName: flow.packageName, androidUserId: account.androidUserId, account, flow });
    }
    if (routable.length === 0) return;
    const polled = await this.d.source.poll(device.serial, this.d.families, this.d.timeoutMs);
    if (!polled.ok) { this.lastError = polled.code; return; }            // "okunamadı": nothing concluded, nothing vanishes
    const now = c.clock.wallNow();
    this.lastOkMs = c.clock.monotonicMs();
    this.lagMs = polled.durationMs;
    this.lastError = null;
    for (const r of routable) if (!this.baselines.has(r.id)) this.baselines.set(r.id, now);

    const { routed, unrouted } = routeRecords(polled.records, routable);
    this.counts = { unrouted, unkeyed: 0, ignored: 0 };
    const seen = new Map<string, { appAccountId: string; threadId: string }>();
    for (const { account: r, record } of routed) {
      if (r.flow.isLoggedOutNotice(record)) { await this.d.onLoggedOut(r.account); continue; }
      const threadId = await this.ingestRecord(r, record);
      if (threadId !== null) seen.set(record.key, { appAccountId: r.id, threadId });
    }
    for (const [key, gone] of this.tracked) {
      if (!seen.has(key) && await this.unreadOnScreen(gone.threadId)) await enqueueReconcile(c, gone.appAccountId, gone.threadId, 'NOTIFICATION_VANISHED');
    }
    this.tracked = seen;
  }

  private async ingestRecord(r: Routable, record: NotificationRecord): Promise<string | null> {
    const c = this.d.core;
    const key = r.flow.threadKeyOf(record);
    if (key === 'ignore') { this.counts.ignored++; return null; }
    if (key === null) { this.counts.unkeyed++; await enqueueReconcile(c, r.id, null, 'WEAK_IDENTITY'); return null; }
    const messages: ObservedMessageInput[] = messagesOf(record).map((m) => ({
      ...r.flow.classifyMessage(m, record), timeMs: m.timeMs, day: null, minute: null, ordinalInMinute: null, senderLabel: null,
      notificationKey: record.key, notifPostedAt: new Date(record.postedAtMs),
    }));
    const before = await c.threads.findByKey(c.tenantId, r.id, key.conversationKey);
    const hadRows = before !== null && (await c.observations.lastMatched(c.tenantId, before.id)) !== null;
    const res = await this.d.ingest.execute({
      account: r.account, key, source: 'NOTIFICATION', messages, backlogBefore: this.baselines.get(r.id) ?? null, timeZone: this.d.timeZone(),
    });
    if (res.threadId === null) return null;
    if (res.identityUpgraded) await this.d.onIdentityUpgraded(res.threadId);
    const triggers = reconcileTriggers({
      messages: messages.map((m) => ({ text: m.text, isMediaPlaceholder: m.kind === 'MEDIA' && m.media?.caption == null })),
      oldestEntryContinuesLedger: !hadRows || res.matched > 0 || res.notNew > 0,
      vanishedUnseen: false,
      weakIdentity: key.identity === null && !key.isGroup,
    });
    if (triggers[0] !== undefined) await enqueueReconcile(c, r.id, res.threadId, triggers[0]);
    return res.threadId;
  }

  /** NOTIFICATION_VANISHED only when an inbound row of the thread was never read on screen (our own reads clear the
   *  notification too, and must not loop). */
  private async unreadOnScreen(threadId: string): Promise<boolean> {
    const c = this.d.core;
    const rows = await c.observations.afterAnchor(c.tenantId, threadId, null, 50);
    return rows.some((o) => o.direction === 'INBOUND' && o.seenInThreadAt === null && (o.state === 'FORWARDED' || o.state === 'INGESTED'));
  }
}
```

One job per thread carries one trigger (the job's `dedupKey` is per thread): the first of the record's triggers in
`RECONCILE_TRIGGERS` order is enough, because a reconciliation reads the whole visible queue whatever the trigger.

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/observations && pnpm exec tsc -b services/phone`
Expected: `Tests: 13 passed, 13 total` (Task 18's 7 and these 6); `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/observations/notification-reader.ts v2/services/phone/src/application/observations/notification-reader.spec.ts \
  && git commit -m "feat(v2-phone): read notifications every second outside the lease and enqueue reconciliation triggers"
```

### Task 24: The source-ledger reconciler, the `turn-ingested` ack, weak → strong merge and the echo re-check

**Files:**
- Create: `v2/services/phone/src/application/observations/forward-reconcile.ts`
- Create: `v2/services/phone/src/application/observations/turn-ingested.ts`
- Create: `v2/services/phone/src/application/observations/merge-identity.ts`
- Create: `v2/services/phone/src/application/observations/echo-recheck.ts`
- Test: `v2/services/phone/src/application/observations/ledger-followups.spec.ts`

**Interfaces:**
- Consumes: `PhoneCore`, `eventMeta`, `SYSTEM_ACTOR` (Task 10); `ObservedMessageRepository.{dueForRepublish, recordRepublish, transition, forwardStats, echoPendingBefore, get}`, `ThreadRepository.{get, update}`, `ConversationClient.mergeContact` (Task 10); `OutboxStore.requeue`, `RequeueResult`, `DedupeKey` (`@jeeta/persistence`); `PHONE_LIMITS` (`forwardRepublishAtMs`, `forwardAckMs`, `echoGraceMs`), `makeEvent`, `ChannelInboundEnvelope` from `@jeeta/contracts`; `inboundChannelMode` (Task 7); `enqueueReconcile` (Task 23).
- Produces: `class ForwardReconcile { constructor(d: { core: Pick<PhoneCore, 'tenantId' | 'clock' | 'uow' | 'observations'>; outbox: Pick<OutboxStore, 'requeue'> }); tick(): Promise<{ republished: number; failed: number }> }`; `interface TurnIngestedInput { ledgerRef: { kind: 'inbound_item' | 'observed_message'; id: string }; turnId: string; conversationId: string; contactId: string }`; `class OnTurnIngested { constructor(d: { core: Pick<PhoneCore, 'tenantId' | 'clock' | 'uow' | 'observations' | 'threads'>; merge: MergeIdentity }); execute(data: TurnIngestedInput, ctx: { dedupe: DedupeKey; correlationId: string; causationId: string | null }): Promise<'done' | 'skip' | 'duplicate'> }`; `type MergeOutcome = 'merged' | 'not-needed' | 'pending' | 'failed'`; `class MergeIdentity { constructor(d: { core: Pick<PhoneCore, 'tenantId' | 'uow' | 'threads'>; conversation: ConversationClient }); execute(threadId: string, ctx: { correlationId: string; causationId: string | null }): Promise<MergeOutcome> }`; `class EchoRecheck { constructor(d: { core: Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'jobs' | 'accounts' | 'threads' | 'observations'>; automationModeOf(account: AppAccountRecord): Promise<AutomationMode> }); tick(): Promise<{ confirmed: number; echoes: number; recheckQueued: number }> }`.

Four follow-ups of the ledger, each a spec rule:

- **Source-ledger reconciler** (spec §6.3 "Kaynak defteri uzlaştırıcıları", contracts §6.5(e), D142): a `FORWARDED` row without
  `turn-ingested` is republished with the same envelope id (`OutboxStore.requeue`, the relay adds `:r<n>` to
  `Nats-Msg-Id`) at forward + 2 min, then + 10 min, 30 min, 1 h, 2 h after each republish; after the 5th, no ack within
  `forwardAckMs` → `FORWARD_FAILED` (one P1 from `phone.inbound-forward`, Task 37); `missing` → `FORWARD_FAILED` at once;
  `still-queued` → nothing. Ticker `phone.forward-reconcile`, 30 s.
- **`turn-ingested`** (contracts §6.5(d) "Consumed"): the observation goes `FORWARDED`/`FORWARD_FAILED` → `INGESTED`
  (`ingestedAt`, `turnId`) — a late ack still rescues a `FORWARD_FAILED` row — and its thread learns `contactId` and
  `conversationId` (the merge key and the erasure key). A duplicate ack is a no-op (the consumer's inbox row).
- **Weak → strong** (spec §7.5 "Zayıf kimlik güçlüye yükseldiğinde telefon servisi `merge-contact` gönderir"): when a thread
  that was forwarded weak (`THREAD_KEY`) now has its number, `v2.conversation.cmd.merge-contact {weakContactId:
  threads.contactId, strongAddress}` (key `merge:<weakContactId>`, D56); the reply's surviving `contactId` replaces
  `threads.contactId`. If the contact id is not known yet, the `turn-ingested` of the weak row sends it later. Two strong
  identities are never merged (only a weak contact is ever named).
- **Echo re-check** (spec §7.5 echo exception 2, D195): an `ECHO_PENDING` row older than `echoGraceMs` is decided only after
  a read of its thread that happened at least `echoGraceMs` after the row was first seen (the "second reconciliation"):
  an own send with the same text within ±10 s of it → `CONFIRMED` (it was ours, seen twice); otherwise → `ECHO` and
  `phone.im-echo-observed` (the conversation pauses the AI, `EXTERNAL_REPLY`). Without that read, a `phone.reconcile-thread
  {ECHO_RECHECK}` job is enqueued. Ticker in the same 30 s loop as the forward reconciler (Task 37).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/observations/ledger-followups.spec.ts`:

```ts
// v2/services/phone/src/application/observations/ledger-followups.spec.ts — synthetic data only (spec §10.6).
import { err, ok } from '@jeeta/kernel';
import type { ContactAddress } from '@jeeta/contracts';
import type { RequeueResult } from '@jeeta/persistence';
import { memoryWorld } from '../../../test/support/memory-world';
import { accountRow, deviceRow, observationRow, rid, T, threadRow } from '../../../test/support/rows';
import { EchoRecheck } from './echo-recheck';
import { ForwardReconcile } from './forward-reconcile';
import { MergeIdentity } from './merge-identity';
import { OnTurnIngested } from './turn-ingested';

function world() {
  const w = memoryWorld();
  const account = accountRow(deviceRow().id);
  w.accounts.rows.push(account);
  return { w, account };
}
const MIN = 60_000;

describe('ForwardReconcile (spec §6.3, D142)', () => {
  it('republishes at +2 min, +10 min, +30 min, +1 h, +2 h, then fails once; missing fails at once; still-queued waits', async () => {
    const { w, account } = world();
    const th = threadRow(account.id);
    await w.threads.insert(null as never, th);
    const row = observationRow(account.id, th.id, { eventId: rid(), forwardedAt: w.clock.wallNow(), nextRepublishAt: new Date(w.clock.wallNow().getTime() + 2 * MIN) });
    await w.observations.insert(null as never, row);
    const answers: RequeueResult[] = [];
    const rec = new ForwardReconcile({ core: w, outbox: { requeue: () => Promise.resolve(answers.shift() ?? { result: 'requeued', republishNo: 1 }) } });
    expect(await rec.tick()).toEqual({ republished: 0, failed: 0 });
    const gaps = [2, 10, 30, 60, 120];
    for (const [i, gap] of gaps.entries()) {
      await w.clock.advance(gap * MIN);
      expect(await rec.tick()).toEqual({ republished: 1, failed: 0 });
      expect((await w.observations.get(T, row.id))?.forwardAttempts).toBe(i + 1);
    }
    await w.clock.advance(1 * MIN);
    expect(await rec.tick()).toEqual({ republished: 0, failed: 0 });              // no ack window over yet
    await w.clock.advance(1 * MIN);
    expect(await rec.tick()).toEqual({ republished: 0, failed: 1 });              // no ack 2 min after the 5th
    expect((await w.observations.get(T, row.id))?.state).toBe('FORWARD_FAILED');
    const other = observationRow(account.id, th.id, { eventId: rid(), forwardedAt: w.clock.wallNow(), nextRepublishAt: w.clock.wallNow() });
    await w.observations.insert(null as never, other);
    answers.push({ result: 'still-queued' });
    expect(await rec.tick()).toEqual({ republished: 0, failed: 0 });
    expect((await w.observations.get(T, other.id))).toMatchObject({ state: 'FORWARDED', forwardAttempts: 0 });
    answers.push({ result: 'missing' });
    expect(await rec.tick()).toEqual({ republished: 0, failed: 1 });
    expect(await w.observations.forwardStats(T, w.clock.wallNow())).toMatchObject({ failed: 2 });
  });
});

describe('OnTurnIngested and MergeIdentity (contracts §6.5(d), spec §7.5 "Karşı tarafın kimliği")', () => {
  it('acks the row, teaches the thread its contact and conversation, and a duplicate ack changes nothing', async () => {
    const { w, account } = world();
    const th = threadRow(account.id);
    await w.threads.insert(null as never, th);
    const row = observationRow(account.id, th.id);
    await w.observations.insert(null as never, row);
    const merged: Array<{ weakContactId: string; strongAddress: ContactAddress }> = [];
    const merge = new MergeIdentity({ core: w, conversation: { mergeContact: (i) => { merged.push(i); return Promise.resolve(ok({ contactId: i.weakContactId })); } } });
    const ack = new OnTurnIngested({ core: w, merge });
    const data = { ledgerRef: { kind: 'observed_message' as const, id: row.id }, turnId: rid(), conversationId: rid(), contactId: rid() };
    const dedupe = { tenantId: T, consumer: 'phone--conversation', eventId: rid(), eventType: 'conversation.turn-ingested' };
    expect(await ack.execute(data, { dedupe, correlationId: rid(), causationId: null })).toBe('done');
    expect(await w.observations.get(T, row.id)).toMatchObject({ state: 'INGESTED', turnId: data.turnId, ingestedAt: expect.any(Date) });
    expect(await w.threads.get(T, th.id)).toMatchObject({ contactId: data.contactId, conversationId: data.conversationId });
    expect(await ack.execute(data, { dedupe, correlationId: rid(), causationId: null })).toBe('duplicate');
    expect(await ack.execute({ ...data, ledgerRef: { kind: 'inbound_item', id: rid() } }, { dedupe: { ...dedupe, eventId: rid() }, correlationId: rid(), causationId: null })).toBe('skip');
    expect(merged).toEqual([]);
  });

  it('a row forwarded weak on a thread that is now strong merges the weak contact into the strong address once', async () => {
    const { w, account } = world();
    const th = threadRow(account.id, { identityKind: 'PHONE_E164', identityValue: '+905000000001' });
    await w.threads.insert(null as never, th);
    const row = observationRow(account.id, th.id, { suppressionReason: 'WEAK_IDENTITY', automationAllowed: false });
    await w.observations.insert(null as never, row);
    const survivor = rid();
    const merged: string[] = [];
    const merge = new MergeIdentity({ core: w, conversation: { mergeContact: (i) => { merged.push(i.weakContactId); return Promise.resolve(ok({ contactId: survivor })); } } });
    const weakContact = rid();
    const out = await new OnTurnIngested({ core: w, merge }).execute(
      { ledgerRef: { kind: 'observed_message', id: row.id }, turnId: rid(), conversationId: rid(), contactId: weakContact },
      { dedupe: { tenantId: T, consumer: 'phone--conversation', eventId: rid(), eventType: 'conversation.turn-ingested' }, correlationId: rid(), causationId: null });
    expect(out).toBe('done');
    expect(merged).toEqual([weakContact]);
    expect((await w.threads.get(T, th.id))?.contactId).toBe(survivor);
    const unknown = new MergeIdentity({ core: w, conversation: { mergeContact: () => Promise.resolve(err({ code: 'BUS_UNAVAILABLE', message: 'down' } as never)) } });
    const weakThread = threadRow(account.id, { identityKind: null, identityValue: null });
    await w.threads.insert(null as never, weakThread);
    expect(await unknown.execute(weakThread.id, { correlationId: rid(), causationId: null })).toBe('not-needed');
    const noContact = threadRow(account.id, { contactId: null });
    await w.threads.insert(null as never, noContact);
    expect(await unknown.execute(noContact.id, { correlationId: rid(), causationId: null })).toBe('pending');
  });
});

describe('EchoRecheck (spec §7.5 echo exception 2, D195)', () => {
  it('decides only after a later read: our own text → CONFIRMED, anything else → ECHO; without the read it asks for one', async () => {
    const { w, account } = world();
    const th = threadRow(account.id, { lastReadAt: null });
    await w.threads.insert(null as never, th);
    const at = w.clock.wallNow();
    const own = observationRow(account.id, th.id, { direction: 'OUTBOUND', state: 'CONFIRMED', text: 'Tamam', textNorm: 'Tamam', intentId: rid(), createdAt: at, forwardedAt: null, nextRepublishAt: null });
    const twin = observationRow(account.id, th.id, { direction: 'OUTBOUND', state: 'ECHO_PENDING', text: 'Tamam', textNorm: 'Tamam', createdAt: at, forwardedAt: null, nextRepublishAt: null });
    const foreign = observationRow(account.id, th.id, { direction: 'OUTBOUND', state: 'ECHO_PENDING', text: 'Ben yazdım', textNorm: 'Ben yazdım', createdAt: at, forwardedAt: null, nextRepublishAt: null });
    for (const r of [own, twin, foreign]) await w.observations.insert(null as never, r);
    const recheck = new EchoRecheck({ core: w, automationModeOf: () => Promise.resolve('AUTO') });
    await w.clock.advance(11_000);
    expect(await recheck.tick()).toEqual({ confirmed: 0, echoes: 0, recheckQueued: 1 });
    expect(w.jobs.pending('phone.reconcile-thread').map((j) => j.payload['trigger'])).toEqual(['ECHO_RECHECK']);
    await w.threads.update(null as never, T, th.id, { lastReadAt: w.clock.wallNow() });
    expect(await recheck.tick()).toEqual({ confirmed: 1, echoes: 1, recheckQueued: 0 });
    expect((await w.observations.get(T, twin.id))?.state).toBe('CONFIRMED');
    expect((await w.observations.get(T, foreign.id))?.state).toBe('ECHO');
    expect(w.events.ofType('phone.im-echo-observed').map((e) => (e.data as { text: string }).text)).toEqual(['Ben yazdım']);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/observations/ledger-followups`
Expected: FAIL with `Cannot find module './echo-recheck'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/observations/forward-reconcile.ts`:

```ts
// v2/services/phone/src/application/observations/forward-reconcile.ts — spec §6.3 "Kaynak defteri uzlaştırıcıları";
// contracts §6.5(e) "Source-ledger reconciler", D142 (the same schedule as mail's ReconcileForwarding).
import { PHONE_LIMITS } from '@jeeta/contracts';
import type { OutboxStore } from '@jeeta/persistence';
import type { PhoneCore } from '../core';

const MAX_REPUBLISH = PHONE_LIMITS.forwardRepublishAtMs.length;          // 5

export class ForwardReconcile {
  constructor(private readonly d: { core: Pick<PhoneCore, 'tenantId' | 'clock' | 'uow' | 'observations'>; outbox: Pick<OutboxStore, 'requeue'> }) {}

  async tick(): Promise<{ republished: number; failed: number }> {
    const c = this.d.core;
    const now = c.clock.wallNow();
    let republished = 0;
    let failed = 0;
    for (const row of await c.observations.dueForRepublish(c.tenantId, now, 100)) {
      const fail = async (): Promise<void> => {
        await c.uow.run((tx) => c.observations.transition(tx, c.tenantId, row.id, ['FORWARDED'], 'FORWARD_FAILED', {}));
        failed++;
      };
      if (row.forwardAttempts >= MAX_REPUBLISH || row.eventId === null) { await fail(); continue; }
      const eventId = row.eventId;
      const out = await c.uow.run(async (tx) => {
        const r = await this.d.outbox.requeue(tx, c.tenantId, eventId, now);
        if (r.result === 'requeued') {
          const n = row.forwardAttempts + 1;
          const delay = n < MAX_REPUBLISH ? (PHONE_LIMITS.forwardRepublishAtMs[n] ?? PHONE_LIMITS.forwardAckMs) : PHONE_LIMITS.forwardAckMs;
          await c.observations.recordRepublish(tx, c.tenantId, row.id, n, new Date(now.getTime() + delay));
        }
        return r.result;
      });
      const result = out.kind === 'ran' ? out.value : 'still-queued';
      if (result === 'requeued') republished++;
      else if (result === 'missing') await fail();
    }
    return { republished, failed };
  }
}
```

`v2/services/phone/src/application/observations/merge-identity.ts`:

```ts
// v2/services/phone/src/application/observations/merge-identity.ts — spec §7.5 "Zayıf kimlik güçlüye yükseldiğinde";
// spec §6.3: the phone is the only publisher of v2.conversation.cmd.merge-contact (key merge:<weakContactId>, D56).
import type { PhoneCore } from '../core';
import type { ConversationClient } from '../ports/conversation-client.port';

export type MergeOutcome = 'merged' | 'not-needed' | 'pending' | 'failed';

export class MergeIdentity {
  constructor(private readonly d: { core: Pick<PhoneCore, 'tenantId' | 'uow' | 'threads'>; conversation: ConversationClient }) {}

  /** The thread's weak contact into its now-known strong address. 'pending' = the contact id is not known yet (the
   *  turn-ingested of the weak row calls again). Only a weak contact is ever named: two strong identities never merge. */
  async execute(threadId: string, ctx: { correlationId: string; causationId: string | null }): Promise<MergeOutcome> {
    const c = this.d.core;
    const thread = await c.threads.get(c.tenantId, threadId);
    if (thread === null || thread.identityKind === null || thread.identityValue === null) return 'not-needed';
    if (thread.contactId === null) return 'pending';
    const r = await this.d.conversation.mergeContact({ weakContactId: thread.contactId, strongAddress: { kind: thread.identityKind, value: thread.identityValue } }, ctx);
    if (!r.ok) return 'failed';
    const survivor = r.value.contactId;
    if (survivor !== thread.contactId) await c.uow.run((tx) => c.threads.update(tx, c.tenantId, threadId, { contactId: survivor }));
    return 'merged';
  }
}
```

`v2/services/phone/src/application/observations/turn-ingested.ts`:

```ts
// v2/services/phone/src/application/observations/turn-ingested.ts — contracts §6.5(d) "Consumed": the conversation's
// ack of a phone observation (durable consumer phone--conversation).
import type { DedupeKey } from '@jeeta/persistence';
import type { PhoneCore } from '../core';
import type { MergeIdentity } from './merge-identity';

export interface TurnIngestedInput {
  ledgerRef: { kind: 'inbound_item' | 'observed_message'; id: string };
  turnId: string; conversationId: string; contactId: string;
}

export class OnTurnIngested {
  constructor(private readonly d: { core: Pick<PhoneCore, 'tenantId' | 'clock' | 'uow' | 'observations' | 'threads'>; merge: MergeIdentity }) {}

  async execute(data: TurnIngestedInput, ctx: { dedupe: DedupeKey; correlationId: string; causationId: string | null }): Promise<'done' | 'skip' | 'duplicate'> {
    if (data.ledgerRef.kind !== 'observed_message') return 'skip';                    // an e-mail turn: mail's ack
    const c = this.d.core;
    const ledgerId = data.ledgerRef.id;
    const out = await c.uow.run(async (tx) => {
      const row = await c.observations.get(c.tenantId, ledgerId);
      if (row === null) return null;                                                    // erased meanwhile
      const now = c.clock.wallNow();
      if (row.state === 'ECHO') await c.observations.transition(tx, c.tenantId, row.id, ['ECHO'], 'ECHO', { ingestedAt: now, turnId: data.turnId });
      else await c.observations.transition(tx, c.tenantId, row.id, ['FORWARDED', 'FORWARD_FAILED'], 'INGESTED', { ingestedAt: now, turnId: data.turnId });
      const thread = await c.threads.get(c.tenantId, row.threadId);
      if (thread !== null) await c.threads.update(tx, c.tenantId, thread.id, { conversationId: data.conversationId, ...(thread.contactId === null ? { contactId: data.contactId } : {}) });
      return { threadId: row.threadId, weak: row.suppressionReason === 'WEAK_IDENTITY', strongNow: thread !== null && thread.identityValue !== null };
    }, { dedupe: ctx.dedupe });
    if (out.kind === 'duplicate-event') return 'duplicate';
    if (out.kind !== 'ran' || out.value === null) return 'done';
    if (out.value.weak && out.value.strongNow) await this.d.merge.execute(out.value.threadId, { correlationId: ctx.correlationId, causationId: ctx.causationId });
    return 'done';
  }
}
```

`v2/services/phone/src/application/observations/echo-recheck.ts`:

```ts
// v2/services/phone/src/application/observations/echo-recheck.ts — spec §7.5: an unmatched outbound bubble seen right
// after our TAP_INTENDED waits for a second reconciliation before it is declared a foreign echo (D195).
import { PHONE_LIMITS, makeEvent, type AutomationMode, type ChannelInboundEnvelope } from '@jeeta/contracts';
import { inboundChannelMode } from '../../domain/accounts/automation-mode';
import { eventMeta, SYSTEM_ACTOR, type PhoneCore } from '../core';
import type { AppAccountRecord } from '../ports/app-account.repository.port';
import type { ObservedMessageRecord } from '../ports/observed-message.repository.port';
import { enqueueReconcile } from './notification-reader';

export class EchoRecheck {
  constructor(private readonly d: {
    core: Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'jobs' | 'accounts' | 'threads' | 'observations'>;
    automationModeOf(account: AppAccountRecord): Promise<AutomationMode>;
  }) {}

  async tick(): Promise<{ confirmed: number; echoes: number; recheckQueued: number }> {
    const c = this.d.core;
    const now = c.clock.wallNow();
    const grace = PHONE_LIMITS.echoGraceMs;
    const out = { confirmed: 0, echoes: 0, recheckQueued: 0 };
    const asked = new Set<string>();
    for (const row of await c.observations.echoPendingBefore(c.tenantId, new Date(now.getTime() - grace), 100)) {
      const thread = await c.threads.get(c.tenantId, row.threadId);
      const account = await c.accounts.get(c.tenantId, row.appAccountId);
      if (thread === null || account === null) continue;
      if (thread.lastReadAt === null || thread.lastReadAt.getTime() < row.createdAt.getTime() + grace) {
        if (!asked.has(thread.id)) {                                     // one re-read per thread
          asked.add(thread.id);
          await enqueueReconcile(c, account.id, thread.id, 'ECHO_RECHECK');
          out.recheckQueued++;
        }
        continue;
      }
      const recent = await c.observations.afterAnchor(c.tenantId, thread.id, null, 200);
      const ours = recent.some((o) => o.id !== row.id && o.intentId !== null && o.textNorm === row.textNorm
        && Math.abs(o.createdAt.getTime() - row.createdAt.getTime()) <= grace && (o.state === 'CONFIRMED' || o.state === 'EXPECTED'));
      if (ours) {
        await c.uow.run((tx) => c.observations.transition(tx, c.tenantId, row.id, ['ECHO_PENDING'], 'CONFIRMED', {}));
        out.confirmed++;
        continue;
      }
      const mode = await this.d.automationModeOf(account);
      await c.uow.run(async (tx) => {
        const event = makeEvent('phone.im-echo-observed', this.echoEnvelope(account, thread.conversationKey, thread.identityKind, thread.identityValue, thread.lastTitle, row, mode, now),
          eventMeta(c, { correlationId: row.correlationId, causationId: null, actor: SYSTEM_ACTOR }));
        if (await c.observations.transition(tx, c.tenantId, row.id, ['ECHO_PENDING'], 'ECHO', { eventId: event.id })) await c.events.emit(tx, [event]);
      });
      out.echoes++;
    }
    return out;
  }

  private echoEnvelope(account: AppAccountRecord, conversationKey: string, identityKind: 'PHONE_E164' | 'IG_USERNAME' | null, identityValue: string | null,
    title: string | null, row: ObservedMessageRecord, mode: AutomationMode, now: Date): ChannelInboundEnvelope {
    return {
      account: { id: account.id, kind: account.channel, transport: 'phone', role: 'BUSINESS' },
      ledgerRef: { kind: 'observed_message', id: row.id }, direction: 'ECHO', externalMessageId: row.messageKey,
      counterparty: identityKind !== null && identityValue !== null ? { kind: identityKind, value: identityValue } : { kind: 'THREAD_KEY', value: conversationKey },
      counterpartyDisplayName: title, subject: null, text: row.text, media: [], sentAt: null, observedAt: now.toISOString(),
      automation: { state: 'allowed' }, channelMode: inboundChannelMode(mode, false), authVerdict: null, probe: null, email: null,
      phone: { threadKey: conversationKey },
    };
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/observations && pnpm exec tsc -b services/phone`
Expected: `Tests: 17 passed, 17 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/observations/forward-reconcile.ts v2/services/phone/src/application/observations/turn-ingested.ts \
  v2/services/phone/src/application/observations/merge-identity.ts v2/services/phone/src/application/observations/echo-recheck.ts \
  v2/services/phone/src/application/observations/ledger-followups.spec.ts \
  && git commit -m "feat(v2-phone): republish unacked observations, ack turn-ingested, merge upgraded identities and re-check echoes"
```

### Task 25: Reconciliation on the screen (`phone.reconcile-thread`) and the 5-minute sweep

**Files:**
- Create: `v2/services/phone/src/domain/reconcile/list-diff.ts`
- Create: `v2/services/phone/src/application/observations/reconcile-thread.ts`
- Create: `v2/services/phone/src/application/observations/sweep.ts`
- Test: `v2/services/phone/src/domain/reconcile/list-diff.spec.ts`, `v2/services/phone/src/application/observations/reconcile-thread.spec.ts`

**Interfaces:**
- Consumes: `IngestObservations` (Task 18); `ActiveDevice`, `enqueueReconcile` (Task 23); `MergeIdentity` (Task 24); `createFlowIo`, `AppFlowRegistry` (Task 19); `toObservedInputs` (Task 21); `UiBackendManager` (Task 20); `DeviceLease` (Task 13); `normalizeObservedText` (Task 4); `ChatListRow` (Task 7); `JobResult` (`@jeeta/persistence`); `ReconcileTrigger`, `AdbPort` from `@jeeta/contracts`; test: `flowRig` (Task 21).
- Produces: `listRowDiffers(row: Pick<ChatListRow, 'previewText' | 'timeLabel'>, last: { textNorm: string; screenMinute: string | null } | null): boolean`; `interface ReconcileJob { id: string; payload: { appAccountId: string; threadId: string | null; trigger: ReconcileTrigger } }`; `type ReconcileCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'accounts' | 'threads' | 'observations' | 'journal' | 'jobs'>`; `class ReconcileThread { constructor(d: { core: ReconcileCore; flows: AppFlowRegistry; lease: DeviceLease; ui: UiBackendManager; adb: AdbPort; ingest: IngestObservations; merge: MergeIdentity; riskGate: RiskGatePort; device: () => ActiveDevice | null; timeZone: () => string; stepTimeoutMs: number; callTimeoutMs: number; maxListReads?: number }); execute(job: ReconcileJob): Promise<JobResult> }`; `class Sweep { constructor(d: { core: Pick<PhoneCore, 'tenantId' | 'clock' | 'jobs' | 'accounts'>; flows: AppFlowRegistry; riskGate: RiskGatePort }); tick(): Promise<number> }`.

Spec §7.5 "Uzlaştırma" (open the chat, read the queue; it sends read receipts and clears the notification — journaled),
"Süpürme" (the chat-list row's last-message preview and time against the ledger's last row, never the unread badge),
"Karşı tarafın kimliği" (the first reconciliation of a weak thread reads the contact info; weak → strong merges), C11-9
(a thread with no stable key is keyed from the chat list). The job takes the `RECONCILE` lease (hold 30 s): a busy lease
retries the job in 5 s; a closed risk gate makes it a no-op; every read ends at the home screen with the IME reset.
A chat-list read opens at most `maxListReads` (5) differing rows per job — the next sweep continues — so one job stays
inside its 30 s hold. The sweep itself is a 5-minute ticker that enqueues one `reconcile:list:<appAccountId>` job per
account with a driver.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/domain/reconcile/list-diff.spec.ts`:

```ts
// v2/services/phone/src/domain/reconcile/list-diff.spec.ts
import { listRowDiffers } from './list-diff';

describe('listRowDiffers (spec §7.5 "Süpürme": preview and time, never the badge)', () => {
  it('a row is new work when the ledger has no row, the preview is not the last text, or the minute moved', () => {
    expect(listRowDiffers({ previewText: 'Merhaba', timeLabel: '13:00' }, null)).toBe(true);
    expect(listRowDiffers({ previewText: 'Merhaba', timeLabel: '13:00' }, { textNorm: 'Merhaba', screenMinute: '13:00' })).toBe(false);
    expect(listRowDiffers({ previewText: 'Uzun bir mesajın baş…', timeLabel: '13:00' }, { textNorm: 'Uzun bir mesajın başı ve devamı', screenMinute: '13:00' })).toBe(false);
    expect(listRowDiffers({ previewText: 'Yeni', timeLabel: '13:00' }, { textNorm: 'Merhaba', screenMinute: '13:00' })).toBe(true);
    expect(listRowDiffers({ previewText: 'Merhaba', timeLabel: '13:05' }, { textNorm: 'Merhaba', screenMinute: '13:00' })).toBe(true);
    expect(listRowDiffers({ previewText: 'Merhaba', timeLabel: 'Yesterday' }, { textNorm: 'Merhaba', screenMinute: '13:00' })).toBe(false);
  });
});
```

`v2/services/phone/src/application/observations/reconcile-thread.spec.ts`:

```ts
// v2/services/phone/src/application/observations/reconcile-thread.spec.ts — synthetic data only (spec §10.6).
import { ok } from '@jeeta/kernel';
import { CUSTOMER, flowRig, type FlowRig } from '../../../test/support/flow-rig';
import { T } from '../../../test/support/rows';
import { createFlowRegistry } from '../../composition/flows';
import { MergeIdentity } from './merge-identity';
import { ReconcileThread } from './reconcile-thread';
import { Sweep } from './sweep';

function reconciler(rig: FlowRig, opts: { accepted?: boolean } = {}) {
  const merged: string[] = [];
  const merge = new MergeIdentity({ core: rig.core, conversation: { mergeContact: (i) => { merged.push(i.weakContactId); return Promise.resolve(ok({ contactId: i.weakContactId })); } } });
  const job = new ReconcileThread({
    core: rig.core, flows: createFlowRegistry([{ accountPackage: 'com.whatsapp.w4b', flow: rig.flow }]), lease: rig.lease, ui: rig.ui, adb: rig.sim.adb,
    ingest: rig.ingest, merge, riskGate: { accepted: () => opts.accepted ?? true, lastReadAgeMs: () => 0 },
    device: () => ({ id: rig.device.id, serial: rig.sim.serial, ready: true }), timeZone: () => rig.sim.timeZone, stepTimeoutMs: 200, callTimeoutMs: 1_000,
  });
  return { job, merged };
}
const steps = (rig: FlowRig): string[] => rig.w.journal.rows.filter((r) => r.jobId !== null).sort((a, b) => a.at.getTime() - b.at.getTime() || a.seq - b.seq).map((r) => `${r.step}:${r.code ?? ''}`);

describe('ReconcileThread (spec §7.5 "Uzlaştırma")', () => {
  it('reads the whole queue: a message the notification missed is forwarded; the read receipt is journaled; home at the end', async () => {
    const rig = await flowRig();
    rig.sim.customerWrites(CUSTOMER, 'İkinci mesaj');
    rig.sim.contact(CUSTOMER).unread = 0;                                    // dismissed on the phone: no notification
    const { job } = reconciler(rig);
    expect(await job.execute({ id: 'job-1', payload: { appAccountId: rig.account.id, threadId: rig.thread.id, trigger: 'NOTIFICATION_VANISHED' } })).toEqual({ kind: 'done' });
    expect(rig.w.events.ofType('phone.im-inbound-observed').map((e) => (e.data as { text: string }).text)).toEqual(['Merhaba', 'İkinci mesaj']);
    expect(steps(rig)).toEqual(['RECONCILE_READ:READ_RECEIPT_SENT', 'GO_HOME:']);
    expect(rig.sim.screen).toEqual({ kind: 'home' });
    expect(rig.lease.current()).toBeNull();
  });

  it('the first reconciliation of a weak thread reads the contact info and merges the weak contact', async () => {
    const rig = await flowRig();
    await rig.w.threads.update(null as never, T, rig.thread.id, { identityKind: null, identityValue: null, contactId: '01900000-0000-7000-8000-00000000c0de' });
    const { job, merged } = reconciler(rig);
    await job.execute({ id: 'job-2', payload: { appAccountId: rig.account.id, threadId: rig.thread.id, trigger: 'WEAK_IDENTITY' } });
    expect(await rig.w.threads.get(T, rig.thread.id)).toMatchObject({ identityKind: 'PHONE_E164', identityValue: CUSTOMER });
    expect(merged).toEqual(['01900000-0000-7000-8000-00000000c0de']);
  });

  it('the sweep reads only chat-list rows whose preview or time differs from the ledger', async () => {
    const rig = await flowRig();
    rig.sim.contact('+905000000002', 'Ece');
    rig.sim.customerWrites('+905000000002', 'Yeni konuşma');
    rig.sim.contact('+905000000002').unread = 0;
    const { job } = reconciler(rig);
    const sweep = new Sweep({ core: rig.core, flows: createFlowRegistry([{ accountPackage: 'com.whatsapp.w4b', flow: rig.flow }]), riskGate: { accepted: () => true, lastReadAgeMs: () => 0 } });
    expect(await sweep.tick()).toBe(1);
    const queued = rig.w.jobs.pending('phone.reconcile-thread');
    expect(queued.map((j) => [j.dedupKey, j.payload['trigger']])).toEqual([[`reconcile:list:${rig.account.id}`, 'SWEEP']]);
    await job.execute({ id: 'job-3', payload: { appAccountId: rig.account.id, threadId: null, trigger: 'SWEEP' } });
    expect(steps(rig).filter((s) => s.startsWith('RECONCILE_READ'))).toHaveLength(1);
    expect(rig.w.events.ofType('phone.im-inbound-observed').at(-1)?.data).toMatchObject({ text: 'Yeni konuşma', automation: { state: 'suppressed', code: 'FIRST_SYNC' } });
  });

  it('a busy lease retries in 5 s; a closed risk gate reads nothing', async () => {
    const rig = await flowRig();
    const held = rig.lease.tryAcquire({ holder: 'REPLY' });
    expect(await reconciler(rig).job.execute({ id: 'job-4', payload: { appAccountId: rig.account.id, threadId: rig.thread.id, trigger: 'SWEEP' } }))
      .toEqual({ kind: 'retry', error: 'LEASE_BUSY', delayMs: 5_000 });
    held?.release();
    expect(await reconciler(rig, { accepted: false }).job.execute({ id: 'job-5', payload: { appAccountId: rig.account.id, threadId: rig.thread.id, trigger: 'SWEEP' } })).toEqual({ kind: 'done' });
    expect(steps(rig)).toEqual([]);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/reconcile/list-diff src/application/observations/reconcile-thread`
Expected: FAIL with `Cannot find module './list-diff'` and `Cannot find module './reconcile-thread'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/reconcile/list-diff.ts`:

```ts
// v2/services/phone/src/domain/reconcile/list-diff.ts — spec §7.5 "Süpürme" (pure): the chat-list row's last-message
// preview and time against the ledger's last row; a message read on another device leaves no badge, so the badge is
// never the signal.
import type { ChatListRow } from '../apps/thread-queue';
import { normalizeObservedText } from '../observations/text';

const ELLIPSIS_RE = /(?:…|\.\.\.)$/u;
const MINUTE_RE = /^\d{2}:\d{2}$/;

export function listRowDiffers(row: Pick<ChatListRow, 'previewText' | 'timeLabel'>, last: { textNorm: string; screenMinute: string | null } | null): boolean {
  if (last === null) return true;
  const preview = normalizeObservedText(row.previewText.replace(ELLIPSIS_RE, ''));
  const textMatches = preview === last.textNorm || (preview.length > 0 && last.textNorm.startsWith(preview));
  if (!textMatches) return true;
  return MINUTE_RE.test(row.timeLabel) && last.screenMinute !== null && row.timeLabel !== last.screenMinute;
}
```

`v2/services/phone/src/application/observations/reconcile-thread.ts`:

```ts
// v2/services/phone/src/application/observations/reconcile-thread.ts — job phone.reconcile-thread (contracts §6.5(b)):
// spec §7.5 "Uzlaştırma", "Süpürme", "Karşı tarafın kimliği"; C11-9.
import type { AdbPort, ContactAddress, ReconcileTrigger } from '@jeeta/contracts';
import type { JobResult } from '@jeeta/persistence';
import { listRowDiffers } from '../../domain/reconcile/list-diff';
import type { PhoneCore } from '../core';
import type { AppFlow } from '../flows/app-flow';
import { createFlowIo, type FlowIo } from '../flows/flow-io';
import { toObservedInputs } from '../flows/flow-runner';
import type { DeviceLease, LeaseGrant } from '../lease/device-lease';
import type { AppAccountRecord } from '../ports/app-account.repository.port';
import type { AppFlowRegistry } from '../ports/app-flow-registry.port';
import type { RiskGatePort } from '../ports/risk-gate.port';
import type { ThreadRecord } from '../ports/thread.repository.port';
import type { UiBackendManager } from '../ui/ui-backend-manager';
import type { IngestObservations } from './ingest-observations';
import type { MergeIdentity } from './merge-identity';
import type { ActiveDevice } from './notification-reader';

export interface ReconcileJob { id: string; payload: { appAccountId: string; threadId: string | null; trigger: ReconcileTrigger } }
export type ReconcileCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'accounts' | 'threads' | 'observations' | 'journal' | 'jobs'>;
interface Read { account: AppAccountRecord; flow: AppFlow; io: FlowIo; grant: LeaseGrant; device: ActiveDevice; job: ReconcileJob; seq: number }

export class ReconcileThread {
  constructor(private readonly d: {
    core: ReconcileCore; flows: AppFlowRegistry; lease: DeviceLease; ui: UiBackendManager; adb: AdbPort; ingest: IngestObservations;
    merge: MergeIdentity; riskGate: RiskGatePort; device: () => ActiveDevice | null; timeZone: () => string;
    stepTimeoutMs: number; callTimeoutMs: number; maxListReads?: number;
  }) {}

  async execute(job: ReconcileJob): Promise<JobResult> {
    const c = this.d.core;
    if (this.d.riskGate.accepted() !== true) return { kind: 'done' };                  // the risk gate stops reconciliation
    const device = this.d.device();
    if (device === null || !device.ready) return { kind: 'retry', error: 'DEVICE_NOT_READY', delayMs: 30_000 };
    const account = await c.accounts.get(c.tenantId, job.payload.appAccountId);
    const flow = account === null || account.removedAt !== null ? null : this.d.flows.get(account.packageName);
    if (account === null || flow === null) return { kind: 'done' };
    const grant = this.d.lease.tryAcquire({ holder: 'RECONCILE', jobId: job.id });
    if (grant === null) return { kind: 'retry', error: 'LEASE_BUSY', delayMs: 5_000 };
    const r: Read = { account, flow, grant, device, job, seq: 0, io: createFlowIo({ serial: device.serial, guard: grant, adb: this.d.adb, ui: () => this.d.ui.current(), stepTimeoutMs: this.d.stepTimeoutMs, callTimeoutMs: this.d.callTimeoutMs, data: flow.data }) };
    try {
      const ui = await this.d.ui.ensure(device.serial, grant);
      if (!ui.ok) return { kind: 'retry', error: ui.error.code, delayMs: 30_000 };
      if (job.payload.threadId !== null) {
        const thread = await c.threads.get(c.tenantId, job.payload.threadId);
        if (thread !== null) await this.readThread(r, thread);
      } else {
        await this.readList(r);
      }
      return { kind: 'done' };
    } finally {
      if (grant.isCurrent()) {
        await r.io.key('KEYCODE_HOME');
        await this.journal(r, 'GO_HOME', 'OK', null);
        if (this.d.ui.state() === 'raw-adb') await this.d.ui.resetIme(device.serial, grant);
      }
      grant.release();
    }
  }

  private async readThread(r: Read, thread: ThreadRecord): Promise<void> {
    const identity: ContactAddress | null = thread.identityKind !== null && thread.identityValue !== null ? { kind: thread.identityKind, value: thread.identityValue } : null;
    const opened = await r.flow.openForRead(r.io, { conversationKey: thread.conversationKey, identity, title: thread.lastTitle });
    if (!opened.ok) { await this.journal(r, 'RECONCILE_READ', 'FAILED', opened.error.code); return; }
    await this.readOpenChat(r, { conversationKey: thread.conversationKey, keySource: thread.keySource, known: identity, threadId: thread.id, isGroupHint: thread.isGroup });
  }

  /** The open chat: parse, prove a weak identity from the contact info, ingest the read, merge an upgraded identity. */
  private async readOpenChat(r: Read, t: { conversationKey: string; keySource: ThreadRecord['keySource']; known: ContactAddress | null; threadId: string | null; isGroupHint: boolean }): Promise<void> {
    const src = await r.io.ui().pageSource();
    const q = src.ok ? r.flow.parseThread(src.value) : null;
    if (q === null) { await this.journal(r, 'RECONCILE_READ', 'FAILED', 'UNREADABLE'); return; }
    let identity = q.identity ?? t.known;
    if (identity === null && !q.isGroup && !t.isGroupHint) {
      const read = await r.flow.readIdentity(r.io);
      if (read.ok) identity = read.value.identity;
    }
    const res = await this.d.ingest.execute({
      account: r.account, source: 'THREAD_READ', backlogBefore: null, timeZone: this.d.timeZone(), messages: toObservedInputs(q),
      key: { conversationKey: t.conversationKey, keySource: t.keySource, identity, title: q.title, isGroup: q.isGroup || t.isGroupHint, isMessageRequest: q.isMessageRequest },
    });
    // Spec §7.5: a reconciliation sends read receipts and clears the notification; the journal records it.
    await this.journal(r, 'RECONCILE_READ', 'OK', 'READ_RECEIPT_SENT');
    if (res.identityUpgraded && res.threadId !== null) await this.d.merge.execute(res.threadId, { correlationId: this.d.core.ids.next(), causationId: null });
  }

  /** C11-9 and the sweep: the chat list, then every differing row (at most maxListReads per job). */
  private async readList(r: Read): Promise<void> {
    const c = this.d.core;
    const opened = await r.flow.openChatList(r.io);
    if (!opened.ok) { await this.journal(r, 'CHAT_LIST_READ', 'FAILED', opened.error.code); return; }
    const src = await r.io.ui().pageSource();
    const rows = src.ok ? r.flow.parseChatList(src.value) : null;
    if (rows === null) { await this.journal(r, 'CHAT_LIST_READ', 'FAILED', 'UNREADABLE'); return; }
    await this.journal(r, 'CHAT_LIST_READ', 'OK', null);
    let reads = 0;
    for (const row of rows) {
      if (reads >= (this.d.maxListReads ?? 5) || !r.grant.isCurrent()) break;
      if (row.conversationKey === null) continue;
      const existing = await c.threads.findByKey(c.tenantId, r.account.id, row.conversationKey);
      const last = existing === null ? null : await c.observations.lastMatched(c.tenantId, existing.id);
      if (!listRowDiffers(row, last)) continue;
      const tapped = await r.flow.openListRow(r.io, row);
      if (!tapped.ok) { await this.journal(r, 'RECONCILE_READ', 'FAILED', tapped.error.code); continue; }
      reads++;
      const known: ContactAddress | null = existing !== null && existing.identityKind !== null && existing.identityValue !== null ? { kind: existing.identityKind, value: existing.identityValue } : null;
      await this.readOpenChat(r, { conversationKey: row.conversationKey, keySource: existing?.keySource ?? 'TITLE_NUMBER', known, threadId: existing?.id ?? null, isGroupHint: row.isGroup });
      const back = await r.flow.openChatList(r.io);
      if (!back.ok) break;
    }
  }

  private async journal(r: Read, step: 'RECONCILE_READ' | 'CHAT_LIST_READ' | 'GO_HOME', status: 'OK' | 'FAILED', code: string | null): Promise<void> {
    const c = this.d.core;
    const state = this.d.ui.state();
    await c.journal.append(null, {
      id: c.ids.next(), tenantId: c.tenantId, deviceId: r.device.id, intentId: null, jobId: r.job.id, leaseHolder: 'RECONCILE', leaseToken: r.grant.token,
      seq: ++r.seq, step, status, code, backend: state === 'down' ? null : state, durationMs: null, evidenceId: null, actorKind: 'system', actorId: 'phone:reconcile',
      at: c.clock.wallNow(),
    });
  }
}
```

`v2/services/phone/src/application/observations/sweep.ts`:

```ts
// v2/services/phone/src/application/observations/sweep.ts — ticker phone.sweep (5 min, contracts §6.5(b)): one chat-list
// reconciliation per account that has a driver (spec §7.5 "5 dakikalık süpürme").
import type { PhoneCore } from '../core';
import type { AppFlowRegistry } from '../ports/app-flow-registry.port';
import type { RiskGatePort } from '../ports/risk-gate.port';
import { enqueueReconcile } from './notification-reader';

export class Sweep {
  constructor(private readonly d: { core: Pick<PhoneCore, 'tenantId' | 'clock' | 'jobs' | 'accounts'>; flows: AppFlowRegistry; riskGate: RiskGatePort }) {}

  async tick(): Promise<number> {
    if (this.d.riskGate.accepted() !== true) return 0;
    const c = this.d.core;
    let queued = 0;
    for (const account of await c.accounts.listLive(c.tenantId)) {
      if (account.role !== 'BUSINESS' || this.d.flows.get(account.packageName) === null) continue;
      await enqueueReconcile(c, account.id, null, 'SWEEP');
      queued++;
    }
    return queued;
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/reconcile src/application/observations && pnpm exec tsc -b services/phone`
Expected: the list-diff suite and `reconcile-thread.spec.ts` pass (`Tests: 24 passed` for the two directories with Task 5's triggers suite); `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/reconcile/list-diff.ts v2/services/phone/src/domain/reconcile/list-diff.spec.ts \
  v2/services/phone/src/application/observations/reconcile-thread.ts v2/services/phone/src/application/observations/sweep.ts \
  v2/services/phone/src/application/observations/reconcile-thread.spec.ts \
  && git commit -m "feat(v2-phone): reconcile threads on screen, diff the chat list every 5 minutes and upgrade weak identities"
```

### Task 26: Intents: `im-send` acceptance, `cancel-send`, `send-status` and `probe-send`

**Files:**
- Create: `v2/services/phone/src/application/intents/accept-send.ts`
- Create: `v2/services/phone/src/application/intents/cancel-send.ts`
- Create: `v2/services/phone/src/application/intents/send-status.ts`
- Create: `v2/services/phone/src/application/intents/probe-send.ts`
- Test: `v2/services/phone/src/application/intents/intents.spec.ts`

**Interfaces:**
- Consumes: `evaluateAcceptanceGates` (Task 9); `failed`, `toChannelSendStatus`, `IntentStatusInput` (Task 9); `probeTokenIn` (Task 9); `settleIntent` (Task 21); `audit` (Task 10); `AppFlowRegistry` (Task 19); `RiskGatePort` (plan 05); `sendAttemptKey`, `channelImplementation`, `outboundTextLength`, `ChannelSendCommand`, `ChannelSendStatus`, `ChannelCancelSendResponse`, `ChannelSendStatusResponse`, `RpcRequest`, `RpcResponse`, `AppError`, `Actor`, `PhoneChannel` from `@jeeta/contracts`; `domainError`, `err`, `ok`, `Result` from `@jeeta/kernel`; test: `memoryWorld`, row builders (Task 11), `fixtureFlow` (Task 19), `createFlowRegistry` (Task 19).
- Produces: `statusInputOf(i: IntentRecord): IntentStatusInput`; `statusOf(turnId: string, i: IntentRecord): ChannelSendStatus`; `type IntentCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'accounts' | 'devices' | 'threads' | 'observations' | 'intents' | 'versions'>`; `interface CallInfo { idempotencyKey: string | null; correlationId: string; causationId: string | null; actor: Actor }`; `class AcceptSend { constructor(d: { core: IntentCore; flows: AppFlowRegistry; riskGate: RiskGatePort; onQueued?: () => void }); execute(cmd: ChannelSendCommand, call: CallInfo): Promise<Result<ChannelSendStatus, AppError>> }`; `class CancelSend { constructor(d: { core: IntentCore }); execute(turnId: string, call: CallInfo): Promise<Result<ChannelCancelSendResponse, AppError>> }`; `class SendStatusQuery { constructor(d: { core: Pick<PhoneCore, 'tenantId' | 'intents'> }); execute(turnId: string): Promise<Result<ChannelSendStatusResponse, AppError>> }`; `class ProbeSend { constructor(d: { core: IntentCore; flows: AppFlowRegistry; riskGate: RiskGatePort; onQueued?: () => void }); execute(req: RpcRequest<'v2.phone.cmd.probe-send'>, call: CallInfo): Promise<Result<RpcResponse<'v2.phone.cmd.probe-send'>, AppError>> }`.

Spec §7.5 "Gönderim: niyet …" (one intent per `turnId`; key `<turnId>:<attemptNo>`; only `FAILED{retriable:true}` re-queues;
pause and `cancel-send` drop only a `QUEUED` intent), §6.3 (the two keys), §7.3 step 7 (an unseen turn gets a tombstone
and a late command is refused), contracts §4.3 attempt rule, §6.5(c) table and acceptance gates (with C11-2's 5b), laws
L2, L3, L10, L13, L14. Every refusal after acceptance is a **settled outcome** (a `FAILED` intent and one
`phone.im-send-settled`), never a reply error; the only reply errors are an unknown account and a key that is not
`<turnId>:<attemptNo>`. The business reply to a probe turn and every probe send take the `PROBE` lease priority (D188).
`probe-send` (monitor only, key `probe:<runId>`) writes one `PROBE_SEND` intent per run on the PROBE app, to the paired
BUSINESS identity; it is never refused for an unvalidated version (a PROBE package revalidates itself) and it settles no
event (it has no turn: `q.probe-observe` serves its outcome, Task 34).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/intents/intents.spec.ts`:

```ts
// v2/services/phone/src/application/intents/intents.spec.ts — synthetic data only (spec §10.6).
import type { Actor, ChannelSendCommand } from '@jeeta/contracts';
import { fixtureFlow } from '../../../test/support/fixture-flow';
import { memoryWorld } from '../../../test/support/memory-world';
import { accountRow, deviceRow, observationRow, rid, T, threadRow, versionRow } from '../../../test/support/rows';
import { createFlowRegistry } from '../../composition/flows';
import { AcceptSend } from './accept-send';
import { CancelSend } from './cancel-send';
import { ProbeSend } from './probe-send';
import { SendStatusQuery } from './send-status';

const CONV: Actor = { kind: 'service', id: 'conversation' };
const RUN = '01900000-0000-7000-8000-00000000abcd';
async function world(opts: { accepted?: boolean; flows?: boolean } = {}) {
  const w = memoryWorld();
  const d = deviceRow();
  await w.devices.insertSeen(null as never, d);
  await w.devices.setMode(null as never, T, d.id, 'AUTO', 'test', w.clock.wallNow());
  const probe = accountRow(d.id, { role: 'PROBE', packageName: 'com.whatsapp', identityValue: '+905000000099' });
  const business = accountRow(d.id, { probeCounterpartId: probe.id });
  probe.probeCounterpartId = business.id;
  w.accounts.rows.push(business, probe);
  await w.versions.ensureSeen(null as never, versionRow({ packageName: 'com.whatsapp.w4b', versionName: '1.0.0', validatedAt: w.clock.wallNow(), validatedBy: 'operator' }));
  const thread = threadRow(business.id, { identityValue: '+905000000001' });
  await w.threads.insert(null as never, thread);
  const target = observationRow(business.id, thread.id);
  await w.observations.insert(null as never, target);
  const flows = createFlowRegistry(opts.flows === false ? [] : [{ accountPackage: 'com.whatsapp.w4b', flow: fixtureFlow() }, { accountPackage: 'com.whatsapp', flow: fixtureFlow() }]);
  const riskGate = { accepted: () => opts.accepted ?? true, lastReadAgeMs: () => 0 };
  let woken = 0;
  const accept = new AcceptSend({ core: w, flows, riskGate, onQueued: () => { woken++; } });
  return { w, business, probe, thread, target, accept, cancel: new CancelSend({ core: w }), status: new SendStatusQuery({ core: w }), probeSend: new ProbeSend({ core: w, flows, riskGate }), woken: () => woken };
}
const command = (s: Awaited<ReturnType<typeof world>>, over: Partial<ChannelSendCommand> = {}): ChannelSendCommand => ({
  account: { id: s.business.id, kind: 'WHATSAPP', transport: 'phone', role: 'BUSINESS' }, conversationId: rid(), turnId: rid(), attemptNo: 1,
  author: 'AI', policyException: null, recipient: { kind: 'PHONE_E164', value: '+905000000001' }, text: 'Siparişiniz yolda',
  replyToExternalMessageId: s.target.messageKey, notAfter: new Date(s.w.clock.wallNow().getTime() + 300_000).toISOString(), probe: null, ...over,
});
const call = (cmd: ChannelSendCommand) => ({ idempotencyKey: `${cmd.turnId}:${cmd.attemptNo}`, correlationId: rid(), causationId: null, actor: CONV });

describe('AcceptSend (contracts §6.5(c) im-send, laws L2, L3)', () => {
  it('queues one intent per turn; the same attempt again returns the current state; a new attempt re-queues the same row only after FAILED{retriable:true}', async () => {
    const s = await world();
    const cmd = command(s);
    const first = await s.accept.execute(cmd, call(cmd));
    expect(first).toMatchObject({ ok: true, value: { turnId: cmd.turnId, attemptNo: 1, phase: 'QUEUED', tombstoned: false, outcome: null } });
    const again = await s.accept.execute(cmd, call(cmd));
    expect(again.ok && again.value.ledgerRef).toEqual(first.ok ? first.value.ledgerRef : null);
    expect(s.w.intents.rows).toHaveLength(1);
    expect(s.woken()).toBe(1);
    const row = s.w.intents.rows[0];
    if (row) Object.assign(row, { state: 'FAILED', retriable: true, outcomeCode: 'FLOW_ABORTED', settledAt: s.w.clock.wallNow() });
    const retry = { ...cmd, attemptNo: 2 };
    expect(await s.accept.execute(retry, call(retry))).toMatchObject({ ok: true, value: { attemptNo: 2, phase: 'QUEUED' } });
    expect(s.w.intents.rows).toHaveLength(1);
    if (row) Object.assign(row, { state: 'SENT', outcomeCode: null, retriable: null, settledAt: s.w.clock.wallNow() });
    const after = { ...cmd, attemptNo: 3 };
    expect(await s.accept.execute(after, call(after))).toMatchObject({ ok: true, value: { attemptNo: 2, phase: 'SETTLED', outcome: { status: 'SENT', externalMessageId: `obs:${row?.id ?? ''}` } } });
  });

  it('a key that is not <turnId>:<attemptNo> and an unknown account are the only reply errors', async () => {
    const s = await world();
    const cmd = command(s);
    expect(await s.accept.execute(cmd, { ...call(cmd), idempotencyKey: cmd.turnId })).toMatchObject({ ok: false, error: { code: 'COMMON_VALIDATION_FAILED' } });
    const stranger = command(s, { account: { id: rid(), kind: 'WHATSAPP', transport: 'phone', role: 'BUSINESS' } });
    expect(await s.accept.execute(stranger, call(stranger))).toMatchObject({ ok: false, error: { code: 'PHONE_APP_ACCOUNT_NOT_FOUND' } });
  });

  it('every gate refusal is a FAILED intent and one im-send-settled, never a reply error', async () => {
    const cases: Array<[Parameters<typeof world>[0], Partial<ChannelSendCommand> | ((s: Awaited<ReturnType<typeof world>>) => Partial<ChannelSendCommand>), string, boolean, string | null]> = [
      [{}, { replyToExternalMessageId: 'obs:nope' }, 'REPLY_TARGET_UNKNOWN', false, null],
      [{ accepted: false }, {}, 'RISK_NOT_ACCEPTED', false, null],
      [{ flows: false }, { author: 'OPERATOR' }, 'CHANNEL_HUMAN_ONLY', false, 'NO_DRIVER'],
      [{}, { text: 'a'.repeat(4_097) }, 'TEXT_TOO_LONG', false, null],
      [{}, { recipient: { kind: 'THREAD_KEY', value: 'th-1' } }, 'WEAK_RECIPIENT', false, null],
      [{}, { notAfter: '2026-10-02T09:00:00.000Z' }, 'INTENT_EXPIRED', true, null],
    ];
    for (const [opts, over, code, retriable, detail] of cases) {
      const s = await world(opts);
      const cmd = command(s, typeof over === 'function' ? over(s) : over);
      const r = await s.accept.execute(cmd, call(cmd));
      expect(r).toMatchObject({ ok: true, value: { phase: 'SETTLED', outcome: { status: 'FAILED', code, retriable, detail } } });
      expect(s.w.events.ofType('phone.im-send-settled')).toHaveLength(1);
      expect(s.woken()).toBe(0);
    }
  });

  it('an unvalidated business version refuses customers but lets the paired probe be answered (canary, gate 4)', async () => {
    const s = await world();
    s.business.versionName = '2.0.0';
    const customer = command(s);
    expect(await s.accept.execute(customer, call(customer))).toMatchObject({ ok: true, value: { outcome: { code: 'UNVALIDATED_APP_VERSION' } } });
    const toProbe = command(s, { recipient: { kind: 'PHONE_E164', value: '+905000000099' }, probe: { runId: RUN, turn: 1, depth: 'transport' } });
    expect(await s.accept.execute(toProbe, call(toProbe))).toMatchObject({ ok: true, value: { phase: 'QUEUED' } });
    expect((await s.w.intents.findByTurn(T, toProbe.turnId))).toMatchObject({ priority: 'PROBE', probeRunId: RUN, probeDepth: 'transport' });
  });
});

describe('CancelSend and SendStatusQuery (spec §7.3 step 7, law L10)', () => {
  it('drops a QUEUED intent; tombstones an unseen turn so a late command sends nothing and settles nothing', async () => {
    const s = await world();
    const cmd = command(s);
    await s.accept.execute(cmd, call(cmd));
    expect(await s.cancel.execute(cmd.turnId, call(cmd))).toMatchObject({ ok: true, value: { cancelled: true, status: { phase: 'SETTLED', outcome: { status: 'FAILED', code: 'CANCELLED', retriable: false } } } });
    const late = command(s);
    expect(await s.cancel.execute(late.turnId, call(late))).toMatchObject({ ok: true, value: { cancelled: true, status: { tombstoned: true, ledgerRef: null } } });
    expect(await s.accept.execute(late, call(late))).toMatchObject({ ok: true, value: { tombstoned: true, phase: 'SETTLED' } });
    expect(s.w.events.ofType('phone.im-send-settled')).toHaveLength(1);
    expect(await s.status.execute(late.turnId)).toMatchObject({ ok: true, value: { found: true, status: { tombstoned: true } } });
    expect(await s.status.execute(rid())).toEqual({ ok: true, value: { found: false } });
  });
});

describe('ProbeSend (contracts §6.5(c) probe-send)', () => {
  it('one PROBE_SEND intent per run on the PROBE app to the business identity; a repeat is deduplicated', async () => {
    const s = await world();
    const token = `PRB:${RUN}.transport.0123456789abcdef`;
    const req = { runId: RUN, channel: 'WHATSAPP' as const, depth: 'transport' as const, text: `Test ${token}` };
    const pcall = { idempotencyKey: `probe:${RUN}`, correlationId: RUN, causationId: null, actor: { kind: 'probe', id: 'monitor' } as Actor };
    const r = await s.probeSend.execute(req, pcall);
    expect(r).toMatchObject({ ok: true, value: { probeAppAccountId: s.probe.id, businessAppAccountId: s.business.id, state: 'QUEUED', deduplicated: false } });
    expect(await s.w.intents.findProbeSend(T, RUN)).toMatchObject({ kind: 'PROBE_SEND', priority: 'PROBE', probeToken: token, recipientValue: '+905000000000', turnId: null });
    expect(await s.probeSend.execute(req, pcall)).toMatchObject({ ok: true, value: { deduplicated: true } });
    expect(s.w.events.ofType('phone.im-send-settled')).toHaveLength(0);
    s.w.accounts.rows.splice(1, 1);
    const missing = await s.probeSend.execute({ ...req, runId: rid() }, pcall);
    expect(missing).toMatchObject({ ok: false, error: { code: 'PHONE_PROBE_ACCOUNT_MISSING' } });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/intents`
Expected: FAIL with `Cannot find module './accept-send'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/intents/accept-send.ts`:

```ts
// v2/services/phone/src/application/intents/accept-send.ts — v2.phone.cmd.im-send (contracts §6.5(c), §4.3 attempt rule):
// one intent per turnId, the attempt key checked, every refusal a settled outcome.
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import {
  channelImplementation, outboundTextLength, sendAttemptKey, type Actor, type AppError, type ChannelSendCommand, type ChannelSendStatus,
} from '@jeeta/contracts';
import { evaluateAcceptanceGates } from '../../domain/intents/acceptance-gates';
import { failed, toChannelSendStatus, type IntentStatusInput } from '../../domain/intents/send-status';
import { audit, type PhoneCore } from '../core';
import type { AppFlowRegistry } from '../ports/app-flow-registry.port';
import type { IntentRecord } from '../ports/intent.repository.port';
import type { RiskGatePort } from '../ports/risk-gate.port';
import { settleIntent } from './settle';

export type IntentCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'accounts' | 'devices' | 'threads' | 'observations' | 'intents' | 'versions'>;
export interface CallInfo { idempotencyKey: string | null; correlationId: string; causationId: string | null; actor: Actor }

export const statusInputOf = (i: IntentRecord): IntentStatusInput => ({
  id: i.id, state: i.state, lastStep: i.lastStep, attemptNo: i.attemptNo, outcomeCode: i.outcomeCode, retriable: i.retriable,
  retryAfterMs: i.retryAfterMs, detail: i.detail, tombstone: i.tombstone, settledAt: i.settledAt,
  sentMessageKey: i.state === 'SENT' ? `obs:${i.id}` : null,                                  // C11-14
});
export const statusOf = (turnId: string, i: IntentRecord): ChannelSendStatus => toChannelSendStatus(turnId, statusInputOf(i));

export class AcceptSend {
  constructor(private readonly d: { core: IntentCore; flows: AppFlowRegistry; riskGate: RiskGatePort; onQueued?: () => void }) {}

  async execute(cmd: ChannelSendCommand, call: CallInfo): Promise<Result<ChannelSendStatus, AppError>> {
    const c = this.d.core;
    const t = c.tenantId;
    if (call.idempotencyKey !== sendAttemptKey(cmd.turnId, cmd.attemptNo)) {
      return err(domainError('COMMON_VALIDATION_FAILED', 'idempotencyKey must be <turnId>:<attemptNo> (spec §6.3)'));
    }
    const account = await c.accounts.get(t, cmd.account.id);
    if (account === null || account.removedAt !== null || account.role !== 'BUSINESS') return err(domainError('PHONE_APP_ACCOUNT_NOT_FOUND', 'no live business app account with this id'));

    const existing = await c.intents.findByTurn(t, cmd.turnId);
    if (existing !== null) {
      if (existing.state === 'FAILED' && existing.retriable === true && !existing.tombstone && cmd.attemptNo > existing.attemptNo) {
        const moved = await c.uow.run((tx) => c.intents.requeueForAttempt(tx, t, existing.id, cmd.attemptNo, new Date(cmd.notAfter), c.clock.wallNow()));
        if (moved.kind === 'ran' && moved.value) this.d.onQueued?.();
      }
      return ok(statusOf(cmd.turnId, (await c.intents.findByTurn(t, cmd.turnId)) ?? existing));
    }

    const now = c.clock.wallNow();
    const target = await c.observations.findByMessageKey(t, account.id, cmd.replyToExternalMessageId);
    const thread = target === null ? null : await c.threads.get(t, target.threadId);
    const device = await c.devices.get(t, account.deviceId);
    const version = account.versionName === null ? null : await c.versions.get(t, account.packageName, account.role, account.versionName);
    const probe = account.probeCounterpartId === null ? null : await c.accounts.get(t, account.probeCounterpartId);
    const flow = this.d.flows.get(account.packageName);
    const hour = await c.intents.countTapIntended(t, account.id, new Date(now.getTime() - 3_600_000));
    const day = await c.intents.countTapIntended(t, account.id, new Date(now.getTime() - 86_400_000));
    const refusal = evaluateAcceptanceGates({
      command: 'im-send', replyTargetKnown: target !== null && thread !== null, riskAccepted: this.d.riskGate.accepted(),
      deviceMode: device?.mode ?? null, halted: account.haltedAt !== null, versionValidated: version?.validatedAt != null,
      recipientIsPairedProbe: probe !== null && probe.removedAt === null && probe.identityKind === cmd.recipient.kind && probe.identityValue === cmd.recipient.value,
      author: cmd.author, appMode: account.mode, hasFlow: flow !== null, recipientKind: cmd.recipient.kind, accountIdentityKind: account.identityKind,
      threadIsGroup: thread?.isGroup ?? false, messageRequestPending: thread !== null && thread.isMessageRequest && thread.messageRequestAcceptedAt === null,
      textLength: outboundTextLength(cmd.text), maxTextLength: channelImplementation(cmd.account.kind, 'phone')?.capabilities.maxTextLength ?? 1_000,
      cannotReproduce: flow?.cannotReproduce(cmd.text) ?? false, sendsLastHour: hour.count, sendsLastDay: day.count,
      notAfterPassed: Date.parse(cmd.notAfter) <= now.getTime(),
    });
    const intent: IntentRecord = {
      id: c.ids.next(), tenantId: t, kind: 'REPLY', priority: cmd.probe !== null ? 'PROBE' : 'REPLY', appAccountId: account.id,
      threadId: thread?.id ?? null, conversationId: cmd.conversationId, turnId: cmd.turnId, attemptNo: cmd.attemptNo,
      probeRunId: cmd.probe?.runId ?? null, probeDepth: cmd.probe?.depth ?? null, probeToken: null, probeTokenConsumedAt: null,
      // A THREAD_KEY or EMAIL recipient is refused by gate 6 in this transaction; the baseline CHECK still wants a kind.
      author: cmd.author, recipientKind: cmd.recipient.kind === 'PHONE_E164' || cmd.recipient.kind === 'IG_USERNAME' ? cmd.recipient.kind : account.identityKind,
      recipientValue: cmd.recipient.value, replyToMessageKey: cmd.replyToExternalMessageId, text: cmd.text, state: 'QUEUED',
      outcomeCode: null, retriable: null, retryAfterMs: null, detail: null, tombstone: false, lastStep: null, leaseToken: null,
      anchorObservationId: null, appVersionName: account.versionName, notAfter: new Date(cmd.notAfter), queuedAt: now, startedAt: null,
      tapIntendedAt: null, tappedAt: null, verifyingSince: null, settledAt: null, cancelledAt: null, correlationId: call.correlationId,
    };
    let inserted = false;
    await c.uow.run(async (tx) => {
      if (await c.intents.insert(tx, intent) === 'exists') return;                      // a racing duplicate: its row stands
      inserted = true;
      await c.audit.append(tx, audit(c, { actor: call.actor, action: 'INTENT_ACCEPTED', targetKind: 'intent', targetId: intent.id, correlationId: call.correlationId, detail: { attemptNo: cmd.attemptNo, refusedBy: refusal?.gate ?? null } }));
      if (refusal !== null) await settleIntent(c, tx, intent, failed(refusal.code, refusal.detail), { from: ['QUEUED'], causationId: call.causationId, actor: call.actor });
    });
    if (inserted && refusal === null) this.d.onQueued?.();
    return ok(statusOf(cmd.turnId, (await c.intents.findByTurn(t, cmd.turnId)) ?? intent));
  }
}
```

`v2/services/phone/src/application/intents/cancel-send.ts`:

```ts
// v2/services/phone/src/application/intents/cancel-send.ts — v2.phone.cmd.cancel-send (spec §7.3 step 7, §7.5; D97, D174):
// QUEUED → FAILED{retriable:false, CANCELLED} + settled; RUNNING/COMMITTED/SETTLED unchanged (the permit stops a RUNNING
// one); an unseen turn gets a tombstone that refuses a late command and publishes nothing.
import { ok, type Result } from '@jeeta/kernel';
import type { AppError, ChannelCancelSendResponse } from '@jeeta/contracts';
import { failed } from '../../domain/intents/send-status';
import { statusOf, type CallInfo, type IntentCore } from './accept-send';
import { settleIntent } from './settle';

export class CancelSend {
  constructor(private readonly d: { core: IntentCore }) {}

  async execute(turnId: string, call: CallInfo): Promise<Result<ChannelCancelSendResponse, AppError>> {
    const c = this.d.core;
    const t = c.tenantId;
    const existing = await c.intents.findByTurn(t, turnId);
    if (existing === null) {
      const now = c.clock.wallNow();
      await c.uow.run((tx) => c.intents.writeTombstone(tx, { id: c.ids.next(), tenantId: t, turnId, correlationId: call.correlationId, notAfter: now, queuedAt: now, at: now }));
      const row = await c.intents.findByTurn(t, turnId);
      if (row === null) throw new Error(`tombstone for ${turnId} was not written`);
      return ok({ cancelled: true, status: statusOf(turnId, row) });
    }
    if (existing.state !== 'QUEUED' || existing.tombstone) return ok({ cancelled: false, status: statusOf(turnId, existing) });
    const out = await c.uow.run((tx) => settleIntent(c, tx, existing, failed('CANCELLED', null), { from: ['QUEUED'], causationId: call.causationId, actor: call.actor }));
    return ok({ cancelled: out.kind === 'ran' && out.value, status: statusOf(turnId, (await c.intents.findByTurn(t, turnId)) ?? existing) });
  }
}
```

`v2/services/phone/src/application/intents/send-status.ts`:

```ts
// v2/services/phone/src/application/intents/send-status.ts — v2.phone.q.send-status (spec §7.3 step 7): the reconciler's
// view; it never re-dispatches.
import { ok, type Result } from '@jeeta/kernel';
import type { AppError, ChannelSendStatusResponse } from '@jeeta/contracts';
import type { PhoneCore } from '../core';
import { statusOf } from './accept-send';

export class SendStatusQuery {
  constructor(private readonly d: { core: Pick<PhoneCore, 'tenantId' | 'intents'> }) {}

  async execute(turnId: string): Promise<Result<ChannelSendStatusResponse, AppError>> {
    const row = await this.d.core.intents.findByTurn(this.d.core.tenantId, turnId);
    return ok(row === null ? { found: false } : { found: true, status: statusOf(turnId, row) });
  }
}
```

`v2/services/phone/src/application/intents/probe-send.ts`:

```ts
// v2/services/phone/src/application/intents/probe-send.ts — v2.phone.cmd.probe-send (monitor only; contracts §6.5(c),
// §4.6; spec §7.5 "Prob hesapları", §8.4 last paragraph).
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import { CHANNEL_IMPLEMENTATIONS, outboundTextLength, type AppError, type RpcRequest, type RpcResponse } from '@jeeta/contracts';
import { evaluateAcceptanceGates } from '../../domain/intents/acceptance-gates';
import { failed } from '../../domain/intents/send-status';
import { probeTokenIn } from '../../domain/observations/probe';
import { audit } from '../core';
import type { AppFlowRegistry } from '../ports/app-flow-registry.port';
import type { IntentRecord } from '../ports/intent.repository.port';
import type { RiskGatePort } from '../ports/risk-gate.port';
import type { CallInfo, IntentCore } from './accept-send';
import { settleIntent } from './settle';

export class ProbeSend {
  constructor(private readonly d: { core: IntentCore; flows: AppFlowRegistry; riskGate: RiskGatePort; onQueued?: () => void }) {}

  async execute(req: RpcRequest<'v2.phone.cmd.probe-send'>, call: CallInfo): Promise<Result<RpcResponse<'v2.phone.cmd.probe-send'>, AppError>> {
    const c = this.d.core;
    const t = c.tenantId;
    const live = await c.accounts.listLive(t);
    const probe = live.find((a) => a.role === 'PROBE' && a.channel === req.channel);
    const business = probe?.probeCounterpartId == null ? undefined : live.find((a) => a.id === probe.probeCounterpartId && a.role === 'BUSINESS');
    if (probe === undefined || business === undefined) return err(domainError('PHONE_PROBE_ACCOUNT_MISSING', `no paired probe account for ${req.channel}`));
    const existing = await c.intents.findProbeSend(t, req.runId);
    if (existing !== null) return ok({ intentId: existing.id, probeAppAccountId: probe.id, businessAppAccountId: business.id, state: existing.state, deduplicated: true });
    if (this.d.riskGate.accepted() !== true) return err(domainError('PHONE_RISK_NOT_ACCEPTED', 'v2-control.metaRiskAccepted is not set'));
    const device = await c.devices.get(t, probe.deviceId);
    if (device === null || device.mode !== 'AUTO') return err(domainError('PHONE_DEVICE_PAUSED', 'the device is paused'));
    const token = probeTokenIn(req.text);
    if (token === null || token.runId !== req.runId || token.depth !== req.depth) return err(domainError('COMMON_VALIDATION_FAILED', 'text must carry this run\'s PRB token'));
    const now = c.clock.wallNow();
    const flow = this.d.flows.get(probe.packageName);
    const hour = await c.intents.countTapIntended(t, probe.id, new Date(now.getTime() - 3_600_000));
    const day = await c.intents.countTapIntended(t, probe.id, new Date(now.getTime() - 86_400_000));
    const impl = CHANNEL_IMPLEMENTATIONS[req.channel === 'WHATSAPP' ? 'WHATSAPP/phone' : 'INSTAGRAM/phone'];
    const refusal = evaluateAcceptanceGates({
      command: 'probe-send', replyTargetKnown: true, riskAccepted: true, deviceMode: device.mode, halted: probe.haltedAt !== null,
      versionValidated: true, recipientIsPairedProbe: true, author: null, appMode: probe.mode, hasFlow: flow !== null,
      recipientKind: business.identityKind, accountIdentityKind: probe.identityKind, threadIsGroup: false, messageRequestPending: false,
      textLength: outboundTextLength(req.text), maxTextLength: impl.capabilities.maxTextLength, cannotReproduce: flow?.cannotReproduce(req.text) ?? false,
      sendsLastHour: hour.count, sendsLastDay: day.count, notAfterPassed: false,
    });
    const intent: IntentRecord = {
      id: c.ids.next(), tenantId: t, kind: 'PROBE_SEND', priority: 'PROBE', appAccountId: probe.id, threadId: null, conversationId: null, turnId: null,
      attemptNo: 1, probeRunId: req.runId, probeDepth: req.depth, probeToken: token.token, probeTokenConsumedAt: null, author: null,
      recipientKind: business.identityKind, recipientValue: business.identityValue, replyToMessageKey: null, text: req.text, state: 'QUEUED',
      outcomeCode: null, retriable: null, retryAfterMs: null, detail: null, tombstone: false, lastStep: null, leaseToken: null, anchorObservationId: null,
      appVersionName: probe.versionName, notAfter: new Date(now.getTime() + impl.notAfterMs), queuedAt: now, startedAt: null, tapIntendedAt: null,
      tappedAt: null, verifyingSince: null, settledAt: null, cancelledAt: null, correlationId: req.runId,
    };
    let inserted = false;
    await c.uow.run(async (tx) => {
      if (await c.intents.insert(tx, intent) === 'exists') return;
      inserted = true;
      await c.audit.append(tx, audit(c, { actor: call.actor, action: 'INTENT_ACCEPTED', targetKind: 'intent', targetId: intent.id, correlationId: req.runId, detail: { kind: 'PROBE_SEND', refusedBy: refusal?.gate ?? null } }));
      if (refusal !== null) await settleIntent(c, tx, intent, failed(refusal.code, refusal.detail), { from: ['QUEUED'], causationId: call.causationId, actor: call.actor });
    });
    if (inserted && refusal === null) this.d.onQueued?.();
    const row = (await c.intents.findProbeSend(t, req.runId)) ?? intent;
    return ok({ intentId: row.id, probeAppAccountId: probe.id, businessAppAccountId: business.id, state: row.state, deduplicated: !inserted });
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/intents && pnpm exec tsc -b services/phone`
Expected: `Tests: 6 passed, 6 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/intents && git commit -m "feat(v2-phone): accept, cancel and report intents and write one probe send per run"
```

### Task 27: The intent runner (priority, expiry, runner gates, the lease)

**Files:**
- Create: `v2/services/phone/src/application/intents/intent-runner.ts`
- Test: `v2/services/phone/src/application/intents/intent-runner.spec.ts`

**Interfaces:**
- Consumes: `FlowRunner`, `FlowCore`, `RunContext` (Task 21); `settleIntent` (Task 21); `evaluateRunnerGates` (Task 9); `failed` (Task 9); `DeviceLease` (Task 13); `AppFlowRegistry` (Task 19); `ActiveDevice` (Task 23); `IntentRepository.{nextQueued, transition, countTapIntended}`, `ValidatedVersionRepository.get` (Task 10); `RiskGatePort` (plan 05); test: `flowRig`, `CUSTOMER` (Task 21), `intentRow` (Task 11).
- Produces: `type RunnerCore = FlowCore & Pick<PhoneCore, 'versions'>`; `type RunnerTick = 'idle' | 'ran' | 'busy' | 'gated'`; `class IntentRunner { constructor(d: { core: RunnerCore; runner: FlowRunner; lease: DeviceLease; flows: AppFlowRegistry; riskGate: RiskGatePort; device: () => ActiveDevice | null; timeZone: () => string }); tick(): Promise<RunnerTick>; wake(): void; stop(): Promise<void>; lastProgressMs(): number; hasPendingWork(): boolean }` — `stop()` refuses every later tick and wake and resolves when the step in progress (a woken one included) has settled, so the shutdown's drain waits for it before Postgres closes.

Spec §7.5 "Gönderim": intents are run one at a time per screen in lease priority (`REPLY` before `PROBE`, D188), then
`queuedAt` (`IntentRepository.nextQueued`); `notAfter` expires only a `QUEUED` intent (`FAILED{retriable:true,
INTENT_EXPIRED}`, law L13); gates 1–3, 5, 10 and 11 are re-checked when the runner picks an intent (contracts §6.5(c));
the intent goes `QUEUED → RUNNING` with the lease token only once the lease is held, so a busy screen leaves it queued.
When the risk gate closes while open, every `QUEUED` intent is dropped with `RISK_NOT_ACCEPTED` and settles once
(contracts §6.5(e) "Risk gate"). The ticker `phone.intent-runner` calls `tick` every second and `wake` on insert (Task 37);
`lastProgressMs`/`hasPendingWork` feed the process watchdog (spec §6.4).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/intents/intent-runner.spec.ts`:

```ts
// v2/services/phone/src/application/intents/intent-runner.spec.ts — synthetic data only (spec §10.6).
import { CUSTOMER, flowRig, type FlowRig } from '../../../test/support/flow-rig';
import { intentRow, T } from '../../../test/support/rows';
import { createFlowRegistry } from '../../composition/flows';
import type { IntentRecord } from '../ports/intent.repository.port';
import { IntentRunner } from './intent-runner';

function runner(rig: FlowRig) {
  const gate = { open: true as boolean };
  const r = new IntentRunner({
    core: rig.core, runner: rig.runner, lease: rig.lease, flows: createFlowRegistry([{ accountPackage: 'com.whatsapp.w4b', flow: rig.flow }]),
    riskGate: { accepted: () => gate.open, lastReadAgeMs: () => 0 }, device: () => ({ id: rig.device.id, serial: rig.sim.serial, ready: true }),
    timeZone: () => rig.sim.timeZone,
  });
  return { r, gate };
}
async function queue(rig: FlowRig, over: Partial<IntentRecord> = {}): Promise<IntentRecord> {
  await rig.w.versions.ensureSeen(null as never, { id: '01900000-0000-7000-8000-0000000000f9', tenantId: T, packageName: 'com.whatsapp.w4b', versionName: '1.0.0', side: 'BUSINESS', firstSeenAt: rig.w.clock.wallNow(), requiredTurns: 100, canaryTurns: 100, canarySuccesses: 100, canaryWrongSends: 0, lastCountedTurnAt: null, validatedAt: rig.w.clock.wallNow(), validatedBy: 'operator', fixturesRef: null, note: null });
  const i = intentRow({ appAccountId: rig.account.id, threadId: rig.thread.id, replyToMessageKey: rig.replyKey, recipientValue: CUSTOMER, text: 'Siparişiniz yolda', ...over });
  await rig.w.intents.insert(null as never, i);
  return i;
}

describe('IntentRunner (spec §7.5, contracts §6.5(c) runner gates)', () => {
  it('runs the customer reply before the probe reply, then by queuedAt; the lease is free afterwards', async () => {
    const rig = await flowRig();
    const { r } = runner(rig);
    const probeReply = await queue(rig, { priority: 'PROBE', queuedAt: new Date('2026-10-02T09:59:00.000Z'), text: 'PROBE-ACK x' });
    const reply = await queue(rig, { queuedAt: new Date('2026-10-02T09:59:30.000Z') });
    expect(await r.tick()).toBe('ran');
    expect((await rig.w.intents.get(T, reply.id))?.state).toBe('SENT');
    expect((await rig.w.intents.get(T, probeReply.id))?.state).toBe('QUEUED');
    expect(rig.lease.current()).toBeNull();
    expect(await r.tick()).toBe('ran');
    expect((await rig.w.intents.get(T, probeReply.id))?.state).toBe('SENT');
    expect(await r.tick()).toBe('idle');
  });

  it('a QUEUED intent past notAfter fails INTENT_EXPIRED (retriable) without touching the phone', async () => {
    const rig = await flowRig();
    const { r } = runner(rig);
    const i = await queue(rig, { notAfter: new Date(rig.w.clock.wallNow().getTime() - 1) });
    expect(await r.tick()).toBe('ran');
    expect(await rig.w.intents.get(T, i.id)).toMatchObject({ state: 'FAILED', outcomeCode: 'INTENT_EXPIRED', retriable: true });
    expect(rig.taps()).toBe(0);
    expect(rig.sim.screen).toEqual({ kind: 'home' });
  });

  it('re-checks gates when it picks: a paused device and a halted app settle without a flow', async () => {
    const rig = await flowRig();
    const { r } = runner(rig);
    const i = await queue(rig);
    await rig.w.devices.setMode(null as never, T, rig.device.id, 'PAUSED', 'operator', rig.w.clock.wallNow());
    expect(await r.tick()).toBe('ran');
    expect(await rig.w.intents.get(T, i.id)).toMatchObject({ state: 'FAILED', outcomeCode: 'ACCOUNT_PAUSED', detail: 'DEVICE_PAUSED' });
    await rig.w.devices.setMode(null as never, T, rig.device.id, 'AUTO', 'operator', rig.w.clock.wallNow());
    rig.account.haltedAt = rig.w.clock.wallNow();
    const j = await queue(rig);
    expect(await r.tick()).toBe('ran');
    expect(await rig.w.intents.get(T, j.id)).toMatchObject({ state: 'FAILED', outcomeCode: 'CHANNEL_HALTED' });
    expect(rig.taps()).toBe(0);
  });

  it('a closed risk gate drops every QUEUED intent once with RISK_NOT_ACCEPTED; a busy lease leaves an intent queued', async () => {
    const rig = await flowRig();
    const { r, gate } = runner(rig);
    const held = rig.lease.tryAcquire({ holder: 'MANUAL' });
    const i = await queue(rig);
    expect(await r.tick()).toBe('busy');
    expect((await rig.w.intents.get(T, i.id))?.state).toBe('QUEUED');
    held?.release();
    const j = await queue(rig);
    gate.open = false;
    expect(await r.tick()).toBe('gated');
    expect(await r.tick()).toBe('gated');
    for (const id of [i.id, j.id]) expect(await rig.w.intents.get(T, id)).toMatchObject({ state: 'FAILED', outcomeCode: 'RISK_NOT_ACCEPTED' });
    expect(rig.w.events.ofType('phone.im-send-settled')).toHaveLength(2);
  });

  it('stop() waits for a woken run to settle and refuses every later tick (the shutdown drain, spec §6.4)', async () => {
    const rig = await flowRig();
    const { r } = runner(rig);
    const i = await queue(rig);
    r.wake();                                                   // the run AcceptSend's onQueued starts, outside any ticker
    await r.stop();
    expect((await rig.w.intents.get(T, i.id))?.state).toBe('SENT');
    const j = await queue(rig);
    r.wake();
    expect(await r.tick()).toBe('idle');
    expect((await rig.w.intents.get(T, j.id))?.state).toBe('QUEUED');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/intents/intent-runner`
Expected: FAIL with `Cannot find module './intent-runner'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/intents/intent-runner.ts`:

```ts
// v2/services/phone/src/application/intents/intent-runner.ts — ticker phone.intent-runner (1 s + wake on insert;
// contracts §6.5(b)): one intent at a time per screen, lease priority then queuedAt (spec §7.5, D188, D190).
import { evaluateRunnerGates } from '../../domain/intents/acceptance-gates';
import { failed } from '../../domain/intents/send-status';
import type { PhoneCore } from '../core';
import type { FlowCore, FlowRunner, RunContext } from '../flows/flow-runner';
import type { DeviceLease } from '../lease/device-lease';
import type { ActiveDevice } from '../observations/notification-reader';
import type { AppFlowRegistry } from '../ports/app-flow-registry.port';
import type { IntentRecord } from '../ports/intent.repository.port';
import type { RiskGatePort } from '../ports/risk-gate.port';
import { settleIntent, type Settlement } from './settle';

export type RunnerCore = FlowCore & Pick<PhoneCore, 'versions'>;
export type RunnerTick = 'idle' | 'ran' | 'busy' | 'gated';

export class IntentRunner {
  private running = false;
  private stopped = false;
  private current: Promise<RunnerTick> | null = null;
  private wasOpen = false;
  private progressMs: number;
  private pending = false;

  constructor(private readonly d: {
    core: RunnerCore; runner: FlowRunner; lease: DeviceLease; flows: AppFlowRegistry; riskGate: RiskGatePort;
    device: () => ActiveDevice | null; timeZone: () => string;
  }) { this.progressMs = d.core.clock.monotonicMs(); }

  lastProgressMs(): number { return this.progressMs; }
  hasPendingWork(): boolean { return this.pending; }
  wake(): void { void this.tick(); }

  async tick(): Promise<RunnerTick> {
    if (this.stopped) return 'idle';
    if (this.running) return 'busy';
    this.running = true;
    const current = this.step();
    this.current = current;
    try { return await current; } finally { this.running = false; this.current = null; this.progressMs = this.d.core.clock.monotonicMs(); }
  }

  /** The shutdown's drain (spec §6.4): no new step; resolves when the one in progress, woken or ticked, has settled. */
  async stop(): Promise<void> {
    this.stopped = true;
    await this.current?.catch(() => undefined);
  }

  private async step(): Promise<RunnerTick> {
    const c = this.d.core;
    const t = c.tenantId;
    const open = this.d.riskGate.accepted() === true;
    const accounts = await c.accounts.listLive(t);
    const ids = accounts.map((a) => a.id);
    if (!open) {
      if (this.wasOpen) await this.dropAll(ids);
      this.wasOpen = false;
      this.pending = false;
      return 'gated';
    }
    this.wasOpen = true;
    const device = this.d.device();
    if (device === null || !device.ready) return 'idle';
    const next = await c.intents.nextQueued(t, ids);
    this.pending = next !== null;
    if (next === null) return 'idle';
    const now = c.clock.wallNow();
    if (next.notAfter.getTime() <= now.getTime()) { await this.settle(next, failed('INTENT_EXPIRED', null)); return 'ran'; }
    const account = accounts.find((a) => a.id === next.appAccountId);
    const deviceRow = account === undefined ? null : await c.devices.get(t, account.deviceId);
    const flow = account === undefined ? null : this.d.flows.get(account.packageName);
    if (account === undefined || deviceRow === null || flow === null) { await this.settle(next, failed('CHANNEL_HUMAN_ONLY', 'NO_DRIVER')); return 'ran'; }
    const hour = await c.intents.countTapIntended(t, account.id, new Date(now.getTime() - 3_600_000));
    const day = await c.intents.countTapIntended(t, account.id, new Date(now.getTime() - 86_400_000));
    const refusal = evaluateRunnerGates({
      command: next.kind === 'REPLY' ? 'im-send' : 'probe-send', replyTargetKnown: true, riskAccepted: true, deviceMode: deviceRow.mode,
      halted: account.haltedAt !== null, versionValidated: true, recipientIsPairedProbe: true, author: next.author, appMode: account.mode, hasFlow: true,
      recipientKind: account.identityKind, accountIdentityKind: account.identityKind, threadIsGroup: false, messageRequestPending: false, textLength: 0,
      maxTextLength: 1, cannotReproduce: false, sendsLastHour: hour.count, sendsLastDay: day.count, notAfterPassed: false,
    });
    if (refusal !== null) { await this.settle(next, failed(refusal.code, refusal.detail)); return 'ran'; }
    const grant = this.d.lease.tryAcquire({ holder: next.priority === 'PROBE' ? 'PROBE' : 'REPLY', intentId: next.id });
    if (grant === null) return 'busy';
    const started = await c.uow.run((tx) => c.intents.transition(tx, t, next.id, ['QUEUED'], 'RUNNING', { leaseToken: grant.token, startedAt: now }));
    if (started.kind !== 'ran' || !started.value) { grant.release(); return 'idle'; }
    const version = account.versionName === null ? null : await c.versions.get(t, account.packageName, account.role, account.versionName);
    const probe = account.probeCounterpartId === null ? null : await c.accounts.get(t, account.probeCounterpartId);
    const ctx: RunContext = {
      intent: { ...next, state: 'RUNNING', leaseToken: grant.token, startedAt: now }, account, device: deviceRow,
      thread: next.threadId === null ? null : await c.threads.get(t, next.threadId), flow, grant, knownVersion: account.versionName,
      versionValidated: version?.validatedAt != null,
      recipientIsPairedProbe: probe !== null && probe.identityKind === next.recipientKind && probe.identityValue === next.recipientValue,
      timeZone: this.d.timeZone(),
    };
    await this.d.runner.run(ctx);
    return 'ran';
  }

  private async settle(intent: IntentRecord, s: Settlement): Promise<void> {
    const c = this.d.core;
    await c.uow.run((tx) => settleIntent(c, tx, intent, s, { from: ['QUEUED'], causationId: null }));
  }

  /** Contracts §6.5(e) "Risk gate": when the gate closes, QUEUED intents are dropped with RISK_NOT_ACCEPTED. */
  private async dropAll(accountIds: ReadonlyArray<string>): Promise<void> {
    const c = this.d.core;
    for (let i = 0; i < 1_000; i++) {
      const next = await c.intents.nextQueued(c.tenantId, accountIds);
      if (next === null) return;
      await this.settle(next, failed('RISK_NOT_ACCEPTED', null));
    }
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/intents && pnpm exec tsc -b services/phone`
Expected: `Tests: 10 passed, 10 total` (Task 26's 6 and these 4); `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/intents/intent-runner.ts v2/services/phone/src/application/intents/intent-runner.spec.ts \
  && git commit -m "feat(v2-phone): run queued intents one at a time in lease priority with expiry and runner gates"
```

### Task 28: Erasure: the phone's half of `contact-erased`, with watermark tombstones

**Files:**
- Create: `v2/services/phone/src/application/erasure/erase-contact.ts`
- Modify: `v2/services/phone/src/application/ports/intent.repository.port.ts`, `v2/services/phone/test/fakes/in-memory-intent.repository.fake.ts`, `v2/services/phone/src/adapters/outbound/persistence/intent.repository.pg.ts`, `v2/services/phone/test/contracts/phone-repositories.contract.ts` (C11-15: `findForErasure`)
- Test: `v2/services/phone/src/application/erasure/erase-contact.spec.ts`

**Interfaces:**
- Consumes: `PhoneCore`, `audit`, `eventMeta`, `SYSTEM_ACTOR` (Task 10); `ThreadRepository.{findByContact, delete}`, `ThreadTombstoneRepository.upsert`, `ObservedMessageRepository.{afterAnchor, deleteForThreads}`, `IntentRepository.deleteForErasure`, `EvidenceRepository.{forThreads, forIntents, deleteRows}`, `EvidenceStore.remove`, `JournalRepository.list`, `ThreadKeyHasher.current` (Task 10); `laterPos` (Task 4); `makeEvent` from `@jeeta/contracts`; `DedupeKey` (`@jeeta/persistence`); test: `memoryWorld`, row builders (Task 11), `RingThreadKeyHasher` (Task 14).
- Produces: `IntentRepository.findForErasure(tenantId: string, where: { threadIds: ReadonlyArray<string>; conversationIds: ReadonlyArray<string> }): Promise<string[]>` (C11-15; the ids `deleteForErasure` would delete); `interface ContactErasedInput { erasureId: string; contactId: string; mergedContactIds: ReadonlyArray<string>; conversationIds: ReadonlyArray<string>; inboundLedgerRefs: ReadonlyArray<{ kind: 'inbound_item' | 'observed_message'; id: string }> }` (the threads erased are those of the contact ids — learnt from `turn-ingested` — and those of the contact's `observed_message` ledger rows, so a thread whose acknowledgement never arrived is erased too); `type EraseCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'threads' | 'tombstones' | 'observations' | 'intents' | 'journal' | 'evidence' | 'evidenceStore' | 'hasher'>`; `class EraseContact { constructor(d: { core: EraseCore }); execute(data: ContactErasedInput, ctx: { dedupe: DedupeKey; correlationId: string; causationId: string | null }): Promise<'done' | 'duplicate'> }`.

Spec §10.4 "Silme talebi" and "Silinen geri gelmemelidir"; contracts §6.5(e) "Erasure", D171, D196. The event carries ids only:
the phone finds the threads by the `contactId` it learned from `turn-ingested` (Task 24), for the contact and every
contact merged into it, and in one transaction: per thread a tombstone (the current-key HMAC of the conversation key and
the watermark — the thread's screen watermark, or the newest observation's day and minute when the thread was only
ever seen in notifications, so Task 18's rules drop every old message), the evidence rows of those threads and of their
intents — before the intents, because `evidence."intentId"` is `ON DELETE RESTRICT` in plan 05's baseline — then the
intents (their journal rows, counted first, go with them: `action_journal."intentId"` is `ON DELETE CASCADE`), the
observations and the threads, the audit row
`CONTACT_ERASED` (ids only) and the outbox `phone.erasure-completed` with the counts. The evidence files are removed
after the commit (a file that fails to go is caught by the 30-day prune). A redelivery is a no-op (the consumer's inbox
row); a re-applied erasure after a restore (spec §10.4) finds nothing and still completes, so the conversation's
`erasure_log` closes.

The intent ids are needed before anything is deleted (for the evidence and the journal count), so the repository gains
one read with exactly `deleteForErasure`'s condition (C11-15).

- [ ] **Step 1: Write the failing tests**

In `v2/services/phone/test/contracts/phone-repositories.contract.ts`, directly after the line
`  describe('IntentRepository', () => {`, insert this case (it runs against the fake and Postgres, Tasks 11–12):

```ts
// v2/services/phone/test/contracts/phone-repositories.contract.ts (addition inside describe('IntentRepository'))
    it('findForErasure names exactly the intents deleteForErasure deletes (C11-15)', async () => {
      const s = subject();
      const { account } = await seedAccount(s);
      const th = threadRow(account.id);
      await s.tx((h) => s.repos.threads.insert(h, th));
      const byThread = intentRow({ appAccountId: account.id, threadId: th.id });
      const byConversation = intentRow({ appAccountId: account.id });
      const other = intentRow({ appAccountId: account.id });
      for (const i of [byThread, byConversation, other]) await s.tx((h) => s.repos.intents.insert(h, i));
      const where = { threadIds: [th.id], conversationIds: [byConversation.conversationId ?? ''] };
      expect((await s.repos.intents.findForErasure(T, where)).sort()).toEqual([byThread.id, byConversation.id].sort());
      expect((await s.tx((h) => s.repos.intents.deleteForErasure(h, T, where))).sort()).toEqual([byThread.id, byConversation.id].sort());
      expect(await s.repos.intents.findForErasure(T, where)).toEqual([]);
      expect(await s.repos.intents.get(T, other.id)).not.toBeNull();
    });
```

If `threadRow` is not yet imported at the top of that file, add it to the existing import from `'../support/rows'`.

`v2/services/phone/src/application/erasure/erase-contact.spec.ts`:

```ts
// v2/services/phone/src/application/erasure/erase-contact.spec.ts — synthetic data only (spec §10.6).
import { memoryWorld } from '../../../test/support/memory-world';
import { accountRow, deviceRow, evidenceRow, intentRow, journalRow, observationRow, rid, T, threadRow } from '../../../test/support/rows';
import { RingThreadKeyHasher } from '../../adapters/outbound/crypto/thread-key-hasher.adapter';
import { EraseContact } from './erase-contact';

function world() {
  const w = memoryWorld();
  const hasher = new RingThreadKeyHasher(`pk1:${Buffer.alloc(32, 7).toString('base64')}`);
  const device = deviceRow();
  const account = accountRow(device.id);
  w.accounts.rows.push(account);
  return { w, hasher, device, account, erase: new EraseContact({ core: { ...w, hasher } }) };
}
const dedupe = () => ({ tenantId: T, consumer: 'phone--conversation', eventId: rid(), eventType: 'conversation.contact-erased' });

describe('EraseContact (spec §10.4, D196)', () => {
  it('deletes the threads of the contact and of its merged contacts, with ledger, intents and evidence, and leaves watermark tombstones', async () => {
    const s = world();
    const contact = rid();
    const merged = rid();
    const keep = threadRow(s.account.id, { contactId: rid(), conversationKey: 'th-905000000009' });
    const strong = threadRow(s.account.id, { contactId: contact, conversationKey: 'th-905000000001', watermark: { observationId: null, day: '2026-10-02', minute: '13:00', ordinal: 2 } });
    const weak = threadRow(s.account.id, { contactId: merged, conversationKey: 'sc-77', identityKind: null, identityValue: null });
    for (const th of [keep, strong, weak]) await s.w.threads.insert(null as never, th);
    await s.w.observations.insert(null as never, observationRow(s.account.id, strong.id));
    await s.w.observations.insert(null as never, observationRow(s.account.id, weak.id, { screenDay: '2026-10-02', screenMinute: '12:40' }));
    await s.w.observations.insert(null as never, observationRow(s.account.id, keep.id));
    const intent = intentRow({ appAccountId: s.account.id, threadId: strong.id });
    await s.w.intents.insert(null as never, intent);
    await s.w.journal.append(null, journalRow(s.device.id, { intentId: intent.id }));
    const shot = evidenceRow(s.device.id, { intentId: intent.id, threadId: strong.id });
    await s.w.evidence.insert(null, shot);
    s.w.evidenceStore.files.set(shot.path, new Uint8Array([1, 2, 3]));

    const out = await s.erase.execute({ erasureId: rid(), contactId: contact, mergedContactIds: [merged], conversationIds: [], inboundLedgerRefs: [] }, { dedupe: dedupe(), correlationId: rid(), causationId: null });
    expect(out).toBe('done');
    expect((await s.w.threads.listForAccount(T, s.account.id)).map((t) => t.id)).toEqual([keep.id]);
    expect(await s.w.intents.get(T, intent.id)).toBeNull();
    expect(await s.w.evidence.get(T, shot.id)).toBeNull();
    expect(s.w.evidenceStore.files.has(shot.path)).toBe(false);
    const completed = s.w.events.ofType('phone.erasure-completed');
    expect(completed.map((e) => e.data)).toEqual([expect.objectContaining({
      contactId: contact, tombstones: 2, deleted: { threads: 2, observedMessages: 2, intents: 1, evidenceFiles: 1, journalEntries: 1 },
    })]);
    const strongTomb = await s.w.tombstones.find(T, s.account.id, s.hasher.all('th-905000000001'));
    expect(strongTomb).toMatchObject({ watermarkDay: '2026-10-02', watermarkMinute: '13:00', watermarkOrdinal: 2 });
    const weakTomb = await s.w.tombstones.find(T, s.account.id, s.hasher.all('sc-77'));
    expect(weakTomb).toMatchObject({ watermarkDay: '2026-10-02', watermarkMinute: '12:40', watermarkOrdinal: null });
    expect(s.w.audit.entries().filter((a) => a.action === 'CONTACT_ERASED')).toHaveLength(1);
    expect(JSON.stringify(s.w.audit.entries())).not.toContain('905000000001');
  });

  it('a redelivery does nothing; a re-applied erasure with nothing left still completes with zeros', async () => {
    const s = world();
    const d = dedupe();
    const data = { erasureId: rid(), contactId: rid(), mergedContactIds: [], conversationIds: [rid()], inboundLedgerRefs: [] };
    expect(await s.erase.execute(data, { dedupe: d, correlationId: rid(), causationId: null })).toBe('done');
    expect(await s.erase.execute(data, { dedupe: d, correlationId: rid(), causationId: null })).toBe('duplicate');
    expect(s.w.events.ofType('phone.erasure-completed').map((e) => e.data)).toEqual([expect.objectContaining({
      tombstones: 0, deleted: { threads: 0, observedMessages: 0, intents: 0, evidenceFiles: 0, journalEntries: 0 },
    })]);
  });

  it('a thread the conversation never acknowledged is found through the contact\'s ledger rows', async () => {
    const s = world();
    const unacked = threadRow(s.account.id, { contactId: null, conversationKey: 'th-905000000002' });
    await s.w.threads.insert(null as never, unacked);
    const row = observationRow(s.account.id, unacked.id);
    await s.w.observations.insert(null as never, row);
    const out = await s.erase.execute({ erasureId: rid(), contactId: rid(), mergedContactIds: [], conversationIds: [], inboundLedgerRefs: [{ kind: 'observed_message', id: row.id }] },
      { dedupe: dedupe(), correlationId: rid(), causationId: null });
    expect(out).toBe('done');
    expect(await s.w.threads.listForAccount(T, s.account.id)).toEqual([]);
    expect(await s.w.tombstones.find(T, s.account.id, s.hasher.all('th-905000000002'))).not.toBeNull();
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/erasure test/contracts/phone-repositories.memory.spec.ts`
Expected: FAIL with `Cannot find module './erase-contact'` and `s.repos.intents.findForErasure is not a function`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/ports/intent.repository.port.ts` — in `interface IntentRepository`, after the
`deleteForErasure(…)` line:

```ts
  /** C11-15: the ids deleteForErasure(where) would delete (the erasure counts and clears their evidence first). */
  findForErasure(tenantId: string, where: { threadIds: ReadonlyArray<string>; conversationIds: ReadonlyArray<string> }): Promise<string[]>;
```

`v2/services/phone/test/fakes/in-memory-intent.repository.fake.ts` — in `class InMemoryIntentRepository`, after the
`deleteForErasure(…)` method:

```ts
  findForErasure(t: string, where: { threadIds: ReadonlyArray<string>; conversationIds: ReadonlyArray<string> }): Promise<string[]> {
    return Promise.resolve(this.rows.filter((r) => r.tenantId === t && ((r.threadId !== null && where.threadIds.includes(r.threadId))
      || (r.conversationId !== null && where.conversationIds.includes(r.conversationId)))).map((r) => r.id));
  }
```

`v2/services/phone/src/adapters/outbound/persistence/intent.repository.pg.ts` — in `class PgIntentRepository`, after the
`deleteForErasure(…)` method:

```ts
  async findForErasure(t: string, where: { threadIds: ReadonlyArray<string>; conversationIds: ReadonlyArray<string> }): Promise<string[]> {
    const rows = await this.db.$queryRawUnsafe<Array<{ id: string }>>(
      `SELECT "id" FROM "intents" WHERE "tenantId" = $1 AND ("threadId" = ANY($2::text[]) OR "conversationId" = ANY($3::text[]))`,
      t, [...where.threadIds], [...where.conversationIds]);
    return rows.map((r) => r.id);
  }
```

`v2/services/phone/src/application/erasure/erase-contact.ts`:

```ts
// v2/services/phone/src/application/erasure/erase-contact.ts — consumer of conversation.contact-erased (spec §10.4;
// contracts §6.5(e) "Erasure", D171, D196). Ids only in, counts only out: no text, no address, no thread key leaves.
import { makeEvent } from '@jeeta/contracts';
import type { DedupeKey } from '@jeeta/persistence';
import { laterPos } from '../../domain/observations/matching';
import { audit, eventMeta, SYSTEM_ACTOR, type PhoneCore } from '../core';
import type { EvidenceRecord } from '../ports/evidence.repository.port';
import type { ThreadRecord } from '../ports/thread.repository.port';

export interface ContactErasedInput {
  erasureId: string; contactId: string; mergedContactIds: ReadonlyArray<string>; conversationIds: ReadonlyArray<string>;
  /** The channel ledger rows of the contact's inbound turns (ContactErasedSchema); this channel's are 'observed_message'. */
  inboundLedgerRefs: ReadonlyArray<{ kind: 'inbound_item' | 'observed_message'; id: string }>;
}
export type EraseCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'threads' | 'tombstones' | 'observations' | 'intents' | 'journal' | 'evidence' | 'evidenceStore' | 'hasher'>;

export class EraseContact {
  constructor(private readonly d: { core: EraseCore }) {}

  async execute(data: ContactErasedInput, ctx: { dedupe: DedupeKey; correlationId: string; causationId: string | null }): Promise<'done' | 'duplicate'> {
    const c = this.d.core;
    const t = c.tenantId;
    const threads: ThreadRecord[] = [];
    const add = (th: ThreadRecord | null): void => { if (th !== null && !threads.some((x) => x.id === th.id)) threads.push(th); };
    for (const contactId of [data.contactId, ...data.mergedContactIds]) for (const th of await c.threads.findByContact(t, contactId)) add(th);
    // the ledger rows name their threads even when the conversation's turn-ingested never reached this service
    for (const ref of data.inboundLedgerRefs) {
      if (ref.kind !== 'observed_message') continue;
      const row = await c.observations.get(t, ref.id);
      if (row !== null) add(await c.threads.get(t, row.threadId));
    }
    const threadIds = threads.map((th) => th.id);
    const marks = new Map<string, { day: string | null; minute: string | null; ordinal: number | null }>();
    for (const th of threads) {
      const newest = (await c.observations.afterAnchor(t, th.id, null, 1))[0];
      const fromRows = newest === undefined ? { day: null, minute: null, ordinal: null } : { day: newest.screenDay, minute: newest.screenMinute, ordinal: newest.screenOrdinal };
      marks.set(th.id, laterPos({ day: th.watermark.day, minute: th.watermark.minute, ordinal: th.watermark.ordinal }, fromRows));
    }
    const removedFiles: EvidenceRecord[] = [];
    const counts = { threads: 0, observedMessages: 0, intents: 0, evidenceFiles: 0, journalEntries: 0 };
    let tombstones = 0;
    const out = await c.uow.run(async (tx) => {
      const now = c.clock.wallNow();
      for (const th of threads) {
        const h = c.hasher.current(th.conversationKey);
        const m = marks.get(th.id) ?? { day: null, minute: null, ordinal: null };
        await c.tombstones.upsert(tx, {
          id: c.ids.next(), tenantId: t, appAccountId: th.appAccountId, conversationKeyHmac: h.hex, keyId: h.keyId,
          watermarkDay: m.day, watermarkMinute: m.minute, watermarkOrdinal: m.ordinal, erasureId: data.erasureId, createdAt: now,
        });
        tombstones++;
      }
      const where = { threadIds, conversationIds: data.conversationIds };
      const intentIds = await c.intents.findForErasure(t, where);
      for (const id of intentIds) counts.journalEntries += (await c.journal.list({ tenantId: t, deviceId: null, intentId: id, turnId: null, cursor: null, limit: 200 })).rows.length;
      const evidence = [...await c.evidence.forThreads(t, threadIds), ...await c.evidence.forIntents(t, intentIds)];
      const unique = evidence.filter((e, i) => evidence.findIndex((x) => x.id === e.id) === i);
      counts.evidenceFiles = await c.evidence.deleteRows(tx, t, unique.map((e) => e.id));   // before the intents (RESTRICT)
      removedFiles.push(...unique);
      counts.intents = (await c.intents.deleteForErasure(tx, t, where)).length;              // the journal cascades
      counts.observedMessages = await c.observations.deleteForThreads(tx, t, threadIds);
      for (const id of threadIds) await c.threads.delete(tx, t, id);
      counts.threads = threadIds.length;
      await c.audit.append(tx, audit(c, {
        actor: SYSTEM_ACTOR, action: 'CONTACT_ERASED', targetKind: 'contact', targetId: data.contactId, correlationId: ctx.correlationId,
        detail: { erasureId: data.erasureId, threads: counts.threads, intents: counts.intents, tombstones },
      }));
      await c.events.emit(tx, [makeEvent('phone.erasure-completed', {
        erasureId: data.erasureId, contactId: data.contactId, deleted: counts, tombstones, completedAt: now.toISOString(),
      }, eventMeta(c, { correlationId: ctx.correlationId, causationId: ctx.causationId, actor: SYSTEM_ACTOR }))]);
    }, { dedupe: ctx.dedupe });
    if (out.kind === 'duplicate-event') return 'duplicate';
    for (const e of removedFiles) await c.evidenceStore.remove(e.path);
    return 'done';
  }
}
```

The journal rows of an erased intent are counted before the delete; Postgres removes them with the intent
(`action_journal."intentId"` → `intents` `ON DELETE CASCADE`, plan 05's baseline) — the in-memory fake has no cascade,
so its journal rows stay, which no assertion reads. The audit row records the erasure itself (ids only, spec §10.1).

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/erasure test/contracts/phone-repositories.memory.spec.ts && pnpm exec tsc -b services/phone`
Expected: both suites pass (the erasure suite `2 passed`, the memory run of the repository suite one case more than
before); `tsc -b` prints nothing. The Postgres run of the new case is the contract command of Task 12 (`phone-repositories.pg.contract.spec.ts`), which must pass it too.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/erasure v2/services/phone/src/application/ports/intent.repository.port.ts \
  v2/services/phone/test/fakes/in-memory-intent.repository.fake.ts v2/services/phone/src/adapters/outbound/persistence/intent.repository.pg.ts \
  v2/services/phone/test/contracts/phone-repositories.contract.ts \
  && git commit -m "feat(v2-phone): erase a contact's threads, ledger, intents and evidence and leave watermark tombstones"
```

