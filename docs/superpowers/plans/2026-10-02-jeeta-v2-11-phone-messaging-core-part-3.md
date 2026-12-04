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

### Task 29: App watch — automation mode, halts, dialogs, the version read and the login check

**Files:**
- Create: `v2/services/phone/src/application/apps/app-watch.ts`, `v2/services/phone/src/domain/notifications/app-settings.ts`
- Test: `v2/services/phone/src/application/apps/app-watch.spec.ts`, `v2/services/phone/src/domain/notifications/app-settings.spec.ts`

**Interfaces:**
- Consumes: `deriveAutomationMode` (Task 7); `parsePackageVersion`, `requiredTurnsFor` (Task 7); `failed` (Task 9); `settleIntent` (Task 21); `FlowHooks` (Task 21); `createFlowIo` (Task 19); `DeviceLease` (Task 13); `UiBackendManager` (Task 20); `ActiveDevice` (Task 23); `AppAccountRepository.{halt, setMode, recordAppState, listLive, get}`, `ValidatedVersionRepository.{get, anyValidated, ensureSeen}`, `ThreadRepository.resetFirstSync`, `IntentRepository.nextQueued` (Task 10); `PHONE_LIMITS`, `makeEvent`, `AppHaltReason`, `AutomationMode`, `ChannelAccountRef` from `@jeeta/contracts`; test: `DeviceSim`, `fixtureFlow` (Task 19), `memoryWorld`, rows (Task 11).
- Produces: `type AppWatchCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'accounts' | 'devices' | 'intents' | 'versions' | 'threads' | 'journal' | 'observations'>`; `type AppChange = 'INSTALLED' | 'VERSION' | 'VALIDATED' | 'LOGIN' | 'MUTED' | 'MODE' | 'HALT' | 'HALT_LIFTED'`; `class AppWatch { constructor(d: { core: AppWatchCore; flows: AppFlowRegistry; adb: AdbPort; lease: DeviceLease; ui: UiBackendManager; device: () => ActiveDevice | null; resetBaseline: (appAccountId: string) => void; callTimeoutMs: number; stepTimeoutMs: number }); automationModeOf(account: AppAccountRecord): Promise<AutomationMode>; hooks(): FlowHooks; halt(account: AppAccountRecord, reason: AppHaltReason, evidenceId: string | null): Promise<boolean>; unknownDialog(account: AppAccountRecord, evidenceId: string | null): Promise<void>; versionChanged(account: AppAccountRecord, versionName: string): Promise<void>; reloggedIn(account: AppAccountRecord): Promise<void>; versionTick(): Promise<void>; loginTick(): Promise<void>; touch(appAccountId: string): void; securityDialog(): { deviceId: string; dialogId: string } | null; clearSecurityDialog(): void; unknownDialogAgeMs(appAccountId: string): number | null; publishAppState(account: AppAccountRecord, changes: AppChange[], evidenceId: string | null): Promise<void> }`; `appNotificationsBlocked(redactedDump: string, pkg: string): boolean | null` (`domain/notifications/app-settings.ts`).

Spec §7.5 "Sürücüler, diyaloglar ve sürüm kapısı", "Kısıtlama ekranı", "Sürüm kapısı"; contracts §6.5(e) "Restriction and
login", "Dialogs", "Version gate", D184, D197. The app watch owns everything the phone knows about an app account's
state and is the `FlowHooks` the flow runner calls (Task 21):

- **Automation mode** (contracts §6.5(c) `AppAccountView.automationMode`): `deriveAutomationMode` over the account's mode,
  halt, role, whether its installed version is validated, and whether a driver is registered (C11-2: no driver =
  `HUMAN_ONLY`).
- **Halt** (a restriction screen, the passive logout notice, a login screen): `haltedAt`, `haltMinUntil = at + 24 h`
  (`PHONE_LIMITS.restrictionMinHaltMs`), the evidence id, audit `HALT_SET`, `app-state-changed{HALT}`, then every
  `QUEUED` intent of the account settles `FAILED{false, CHANNEL_HALTED}` [`RESTRICTED`]. A second halt is a no-op; only
  `set-mode` lifts it (Task 32).
- **Dialogs**: an unknown dialog that survived one BACK makes the app `HUMAN_ONLY{UNKNOWN_DIALOG}` (audit `MODE_CHANGED`,
  `app-state-changed{MODE}`), timed for `phone.unknown-dialog`; a security dialog is held in memory for
  `phone.security-dialog` (P1) until a later screen read shows none (Task 32's functional read clears it).
- **Version read** (ticker `phone.version-check`, 60 s, read-only `dumpsys package <pkg>`, runs with the risk gate closed):
  a change records the version, makes sure a `validated_app_versions` row exists (`requiredTurns` 100 for a package
  never validated, 20 after, 20 on the PROBE side — `requiredTurnsFor`) and publishes `app-state-changed{VERSION}`; an
  app that disappears and comes back (reinstall) resets the thread first-sync and the reader's backlog boundary
  (spec §7.5 "uygulama yeniden kurulduktan … sonra … FIRST_SYNC").
- **Login check** (ticker `phone.login-check`, 60 s): only when no flow, read or inbound touched the app for 30 min
  (`PHONE_LIMITS.activeLoginCheckIdleMs`), under the `K2_CHECK` lease: launch the app, classify — `LOGIN` halts
  `LOGGED_OUT`, `RESTRICTION` halts `TEMPORARY_BLOCK`, anything else records `loggedIn = true`.
- **Muted** (spec §7.5 "Sessize alınmış iş sohbeti bir alarm durumudur"; contracts `app_accounts.muted` = "app
  notifications off, or any business chat muted"): the same 60 s tick reads the **redacted** per-package dump
  `dumpsys notification p <pkg>` (no `--noredact`: only the `AppSettings: <pkg> (<uid>) importance=…` line, never a
  notification's text — the read plan 05's doctor check `notifications-on` makes, so it also runs with the risk gate
  closed) and records `muted = importance=NONE`; a change publishes `app-state-changed{MUTED}` and `phone.app` of a
  BUSINESS account goes down (Task 37). A missing `AppSettings` line keeps the last value. Per-chat muting inside the
  app is visible only on the app's own chat list, so it is the drivers' (plans 12, 13) to record.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/apps/app-watch.spec.ts`:

```ts
// v2/services/phone/src/application/apps/app-watch.spec.ts — synthetic data only (spec §10.6).
import { DeviceSim } from '../../../test/support/device-sim';
import { fixtureFlow } from '../../../test/support/fixture-flow';
import { memoryWorld } from '../../../test/support/memory-world';
import { accountRow, deviceRow, intentRow, T, versionRow } from '../../../test/support/rows';
import { RawAdbUiDriver } from '../../adapters/outbound/adb/raw-adb-ui-driver.adapter';
import { createFlowRegistry } from '../../composition/flows';
import { FakeAppium } from '../../../test/fakes/fake-host.fake';
import { DeviceLease } from '../lease/device-lease';
import { UiBackendManager } from '../ui/ui-backend-manager';
import { AppWatch } from './app-watch';

async function rig(opts: { flows?: boolean } = {}) {
  const w = memoryWorld();
  const sim = new DeviceSim(w.clock);
  const d = deviceRow({ serial: sim.serial });
  await w.devices.insertSeen(null as never, d);
  const account = accountRow(d.id, { versionName: '1.0.0' });
  w.accounts.rows.push(account);
  await w.versions.ensureSeen(null as never, versionRow({ packageName: 'com.whatsapp.w4b', versionName: '1.0.0', validatedAt: w.clock.wallNow(), validatedBy: 'operator' }));
  const flows = createFlowRegistry(opts.flows === false ? [] : [{ accountPackage: 'com.whatsapp.w4b', flow: fixtureFlow() }]);
  const lease = new DeviceLease({ clock: w.clock, scheduler: w.clock, bootId: 'b' });
  const ui = new UiBackendManager({ appium: sim.appium, raw: new RawAdbUiDriver({ adb: sim.adb, dumpTimeoutMs: 500, callTimeoutMs: 500, pollMs: 1 }), adb: sim.adb, appiumStatus: new FakeAppium(), clock: w.clock, callTimeoutMs: 500 });
  const resets: string[] = [];
  const watch = new AppWatch({ core: w, flows, adb: sim.adb, lease, ui, device: () => ({ id: d.id, serial: sim.serial, ready: true }), resetBaseline: (id) => { resets.push(id); }, callTimeoutMs: 500, stepTimeoutMs: 200 });
  return { w, sim, account, watch, lease, resets };
}
const states = (w: ReturnType<typeof memoryWorld>) => w.events.ofType('phone.app-state-changed').map((e) => (e.data as { changes: string[]; automationMode: string }));

describe('AppWatch (spec §7.5 "Sürüm kapısı", "Kısıtlama ekranı", "Diyalog politikası")', () => {
  it('derives the automation mode: validated AUTO, unvalidated CANARY, operator HUMAN_ONLY, no driver HUMAN_ONLY, halted HALTED', async () => {
    const s = await rig();
    expect(await s.watch.automationModeOf(s.account)).toBe('AUTO');
    expect(await s.watch.automationModeOf({ ...s.account, versionName: '2.0.0' })).toBe('CANARY');
    expect(await s.watch.automationModeOf({ ...s.account, mode: 'HUMAN_ONLY' })).toBe('HUMAN_ONLY');
    expect(await s.watch.automationModeOf({ ...s.account, haltedAt: s.w.clock.wallNow() })).toBe('HALTED');
    expect(await (await rig({ flows: false })).watch.automationModeOf(s.account)).toBe('HUMAN_ONLY');
  });

  it('a halt lasts at least 24 h, drops every queued intent once and says so; a second halt changes nothing', async () => {
    const s = await rig();
    for (let i = 0; i < 2; i++) await s.w.intents.insert(null as never, intentRow({ appAccountId: s.account.id }));
    expect(await s.watch.halt(s.account, 'TEMPORARY_BLOCK', null)).toBe(true);
    const row = await s.w.accounts.get(T, s.account.id);
    expect(row).toMatchObject({ haltReason: 'TEMPORARY_BLOCK' });
    expect((row?.haltMinUntil?.getTime() ?? 0) - (row?.haltedAt?.getTime() ?? 0)).toBe(86_400_000);
    expect(s.w.intents.rows.map((i) => [i.state, i.outcomeCode, i.detail])).toEqual([['FAILED', 'CHANNEL_HALTED', 'RESTRICTED'], ['FAILED', 'CHANNEL_HALTED', 'RESTRICTED']]);
    expect(s.w.events.ofType('phone.im-send-settled')).toHaveLength(2);
    expect(states(s.w)).toEqual([expect.objectContaining({ changes: ['HALT'], automationMode: 'HALTED' })]);
    expect(await s.watch.halt(s.account, 'LOGGED_OUT', null)).toBe(false);
    expect(states(s.w)).toHaveLength(1);
  });

  it('an unknown dialog makes the app human-only; a security dialog is held for the P1 check', async () => {
    const s = await rig();
    await s.watch.unknownDialog(s.account, null);
    expect(await s.w.accounts.get(T, s.account.id)).toMatchObject({ mode: 'HUMAN_ONLY', modeReason: 'UNKNOWN_DIALOG' });
    expect(s.watch.unknownDialogAgeMs(s.account.id)).toBe(0);
    s.watch.hooks().onSecurityDialog('dev-1', 'USB_DEBUG_OTHER_KEY');
    expect(s.watch.securityDialog()).toEqual({ deviceId: 'dev-1', dialogId: 'USB_DEBUG_OTHER_KEY' });
    s.watch.clearSecurityDialog();
    expect(s.watch.securityDialog()).toBeNull();
  });

  it('the 60 s version read records a new version, seeds its canary row (20 turns after a validated one) and goes CANARY', async () => {
    const s = await rig();
    s.sim.versionName = '1.1.0';
    await s.watch.versionTick();
    expect(await s.w.accounts.get(T, s.account.id)).toMatchObject({ versionName: '1.1.0', installed: true });
    expect(await s.w.versions.get(T, 'com.whatsapp.w4b', 'BUSINESS', '1.1.0')).toMatchObject({ requiredTurns: 20, validatedAt: null, side: 'BUSINESS' });
    expect(await s.w.versions.get(T, 'com.whatsapp.w4b', 'PROBE', '1.1.0')).toBeNull();   // the row is the account's side only (D324)
    expect(states(s.w)).toEqual([expect.objectContaining({ changes: ['VERSION'], automationMode: 'CANARY' })]);
    await s.watch.versionTick();
    expect(states(s.w)).toHaveLength(1);
  });

  it('an app whose notifications are blocked is muted (spec §7.5 alarm state), said once; the read is the redacted dump', async () => {
    const s = await rig();
    await s.watch.versionTick();
    expect(await s.w.accounts.get(T, s.account.id)).toMatchObject({ muted: false });
    s.sim.notificationsBlocked = true;
    await s.watch.versionTick();
    expect(await s.w.accounts.get(T, s.account.id)).toMatchObject({ muted: true });
    await s.watch.versionTick();
    expect(states(s.w).filter((x) => x.changes.includes('MUTED'))).toHaveLength(1);
    expect((s.sim.adb as unknown as { calls: string[][] }).calls.filter((a) => a[0] === 'dumpsys' && a[1] === 'notification').every((a) => !a.includes('--noredact'))).toBe(true);
  });

  it('the login check runs only after 30 idle minutes, under K2_CHECK, and halts on a restriction screen', async () => {
    const s = await rig();
    s.watch.touch(s.account.id);
    await s.watch.loginTick();
    expect(s.sim.screen).toEqual({ kind: 'home' });
    await s.w.clock.advance(1_800_001);
    await s.watch.loginTick();
    expect(await s.w.accounts.get(T, s.account.id)).toMatchObject({ loggedIn: true, haltedAt: null });
    expect(s.lease.current()).toBeNull();
    await s.w.clock.advance(1_800_001);
    s.sim.restricted = true;
    await s.watch.loginTick();
    expect(await s.w.accounts.get(T, s.account.id)).toMatchObject({ haltReason: 'TEMPORARY_BLOCK' });
  });
});
```

`v2/services/phone/src/domain/notifications/app-settings.spec.ts`:

```ts
// v2/services/phone/src/domain/notifications/app-settings.spec.ts — synthetic dumps only (spec §10.6).
import { appNotificationsBlocked } from './app-settings';

describe('appNotificationsBlocked (spec §7.5 "sessize alınmış iş sohbeti bir alarm durumudur")', () => {
  it('reads the AppSettings line of exactly that package: NONE is blocked, anything else is on, no line is unknown', () => {
    const dump = (pkg: string, importance: string): string =>
      `Current Notification Manager state (filtered to 'com.whatsapp'):\n    AppSettings: ${pkg} (10123) importance=${importance} userSet=true\n`;
    expect(appNotificationsBlocked(dump('com.whatsapp.w4b', 'NONE'), 'com.whatsapp.w4b')).toBe(true);
    expect(appNotificationsBlocked(dump('com.whatsapp.w4b', 'DEFAULT'), 'com.whatsapp.w4b')).toBe(false);
    expect(appNotificationsBlocked(dump('com.whatsapp.w4b', 'NONE'), 'com.whatsapp')).toBeNull();
    expect(appNotificationsBlocked('Current Notification Manager state:\n', 'com.whatsapp.w4b')).toBeNull();
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/apps src/domain/notifications/app-settings`
Expected: FAIL with `Cannot find module './app-watch'` and `Cannot find module './app-settings'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/notifications/app-settings.ts`:

```ts
// v2/services/phone/src/domain/notifications/app-settings.ts — the app-level notification switch, read from the REDACTED
// per-package dump `dumpsys notification p <pkg>`: PreferencesHelper's `AppSettings: <pkg> (<uid>) importance=…` line
// (the line plan 05's doctor check notifications-on reads). Pure; a notification's content is never read here.
/** true = blocked (importance=NONE), false = on, null = no AppSettings line for exactly this package (unknown). */
export function appNotificationsBlocked(redactedDump: string, pkg: string): boolean | null {
  const escaped = pkg.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const m = new RegExp(`^\\s*AppSettings: ${escaped} \\(\\d+\\)(.*)$`, 'm').exec(redactedDump);
  if (m === null) return null;
  return /\bimportance=NONE\b/.test(m[1] ?? '');
}
```

`v2/services/phone/src/application/apps/app-watch.ts`:

```ts
// v2/services/phone/src/application/apps/app-watch.ts — an app account's state: automation mode, halts, dialogs,
// version and login (spec §7.5; contracts §6.5(e) "Restriction and login", "Dialogs", "Version gate"; D184, D197).
import { PHONE_LIMITS, makeEvent, type AdbPort, type AppHaltReason, type AutomationMode } from '@jeeta/contracts';
import { deriveAutomationMode } from '../../domain/accounts/automation-mode';
import { failed } from '../../domain/intents/send-status';
import { appNotificationsBlocked } from '../../domain/notifications/app-settings';
import { NOTIFICATION_DUMP_MARKER } from '../../domain/notifications/markers';
import { parsePackageVersion, requiredTurnsFor } from '../../domain/version/canary';
import { audit, eventMeta, SYSTEM_ACTOR, type PhoneCore } from '../core';
import { createFlowIo } from '../flows/flow-io';
import type { FlowHooks } from '../flows/flow-runner';
import { settleIntent } from '../intents/settle';
import type { DeviceLease } from '../lease/device-lease';
import type { ActiveDevice } from '../observations/notification-reader';
import type { AppAccountRecord } from '../ports/app-account.repository.port';
import type { AppFlowRegistry } from '../ports/app-flow-registry.port';
import type { UiBackendManager } from '../ui/ui-backend-manager';

export type AppWatchCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'accounts' | 'devices' | 'intents' | 'versions' | 'threads' | 'journal' | 'observations'>;
export type AppChange = 'INSTALLED' | 'VERSION' | 'VALIDATED' | 'LOGIN' | 'MUTED' | 'MODE' | 'HALT' | 'HALT_LIFTED';

export class AppWatch {
  private readonly touched = new Map<string, number>();                   // appAccountId → monotonic ms of the last use
  private readonly dialogs = new Map<string, number>();                   // appAccountId → monotonic ms of the unknown dialog
  private security: { deviceId: string; dialogId: string } | null = null;

  constructor(private readonly d: {
    core: AppWatchCore; flows: AppFlowRegistry; adb: AdbPort; lease: DeviceLease; ui: UiBackendManager;
    device: () => ActiveDevice | null; resetBaseline: (appAccountId: string) => void; callTimeoutMs: number; stepTimeoutMs: number;
  }) {}

  async automationModeOf(account: AppAccountRecord): Promise<AutomationMode> {
    const c = this.d.core;
    const version = account.versionName === null ? null : await c.versions.get(c.tenantId, account.packageName, account.role, account.versionName);
    return deriveAutomationMode({ mode: account.mode, haltedAt: account.haltedAt, role: account.role, versionValidated: version === null ? null : version.validatedAt !== null, hasFlow: this.d.flows.get(account.packageName) !== null });
  }

  /** The FlowHooks the flow runner calls (Task 21). */
  hooks(): FlowHooks {
    return {
      onRestriction: async (account, evidenceId) => { await this.halt(account, 'TEMPORARY_BLOCK', evidenceId); },
      onUnknownDialog: (account, evidenceId) => this.unknownDialog(account, evidenceId),
      onSecurityDialog: (deviceId, dialogId) => { this.security = { deviceId, dialogId }; },
      onVersionChanged: (account, versionName) => this.versionChanged(account, versionName),
      onFlowStarted: (account) => { this.touch(account.id); },
    };
  }

  touch(appAccountId: string): void { this.touched.set(appAccountId, this.d.core.clock.monotonicMs()); }
  securityDialog(): { deviceId: string; dialogId: string } | null { return this.security; }
  clearSecurityDialog(): void { this.security = null; }
  unknownDialogAgeMs(appAccountId: string): number | null {
    const at = this.dialogs.get(appAccountId);
    return at === undefined ? null : this.d.core.clock.monotonicMs() - at;
  }

  /** Spec §7.5 "Kısıtlama ekranı": at least 24 h, P1, lifted only by set-mode with a reason. */
  async halt(account: AppAccountRecord, reason: AppHaltReason, evidenceId: string | null): Promise<boolean> {
    const c = this.d.core;
    const at = c.clock.wallNow();
    const out = await c.uow.run(async (tx) => {
      const done = await c.accounts.halt(tx, c.tenantId, account.id, { at, reason, minUntil: new Date(at.getTime() + PHONE_LIMITS.restrictionMinHaltMs), evidenceId });
      if (done) await c.audit.append(tx, audit(c, { actor: SYSTEM_ACTOR, action: 'HALT_SET', targetKind: 'app_account', targetId: account.id, correlationId: null, detail: { reason, evidenceId } }));
      return done;
    });
    if (out.kind !== 'ran' || !out.value) return false;
    const fresh = (await c.accounts.get(c.tenantId, account.id)) ?? account;
    await this.publishAppState(fresh, ['HALT'], evidenceId);
    for (let i = 0; i < 1_000; i++) {
      const next = await c.intents.nextQueued(c.tenantId, [account.id]);
      if (next === null) break;
      await c.uow.run((tx) => settleIntent(c, tx, next, failed('CHANNEL_HALTED', 'RESTRICTED'), { from: ['QUEUED'], causationId: null }));
    }
    return true;
  }

  async unknownDialog(account: AppAccountRecord, evidenceId: string | null): Promise<void> {
    const c = this.d.core;
    const at = c.clock.wallNow();
    await c.uow.run(async (tx) => {
      if (await c.accounts.setMode(tx, c.tenantId, account.id, 'HUMAN_ONLY', 'UNKNOWN_DIALOG', at)) {
        await c.audit.append(tx, audit(c, { actor: SYSTEM_ACTOR, action: 'MODE_CHANGED', targetKind: 'app_account', targetId: account.id, correlationId: null, detail: { mode: 'HUMAN_ONLY', reason: 'UNKNOWN_DIALOG', evidenceId } }));
      }
    });
    this.dialogs.set(account.id, c.clock.monotonicMs());
    await this.publishAppState((await c.accounts.get(c.tenantId, account.id)) ?? account, ['MODE'], evidenceId);
  }

  async versionChanged(account: AppAccountRecord, versionName: string): Promise<void> {
    await this.record(account, { installed: true, versionName, versionCode: null });
  }

  /** set-mode lifted a LOGGED_OUT halt after the owner logged in again: what the app shows now is backlog (FIRST_SYNC). */
  async reloggedIn(account: AppAccountRecord): Promise<void> {
    const c = this.d.core;
    await c.uow.run((tx) => c.threads.resetFirstSync(tx, c.tenantId, account.id));
    this.d.resetBaseline(account.id);
  }

  /** Ticker phone.version-check (60 s): read-only `dumpsys package` (contracts §6.5(e) "Risk gate": it runs gated). */
  async versionTick(): Promise<void> {
    const device = this.d.device();
    if (device === null || !device.ready) return;
    const c = this.d.core;
    for (const account of await c.accounts.listLive(c.tenantId)) {
      const pkg = this.d.flows.get(account.packageName)?.packageName ?? account.packageName;
      const r = await this.d.adb.execOut({ serial: device.serial, args: ['dumpsys', 'package', pkg], timeoutMs: this.d.callTimeoutMs, successMarker: null }, null);
      if (!r.ok) continue;
      const v = parsePackageVersion(r.text);
      await this.record(account, v === null ? { installed: false, versionName: null, versionCode: null } : { installed: true, versionName: v.versionName, versionCode: v.versionCode });
      if (v === null) continue;
      // Redacted on purpose (no --noredact): only the AppSettings line is read, never a notification's content.
      const n = await this.d.adb.execOut({ serial: device.serial, args: ['dumpsys', 'notification', 'p', pkg], timeoutMs: this.d.callTimeoutMs, successMarker: NOTIFICATION_DUMP_MARKER }, null);
      if (n.ok) await this.recordMuted(account.id, appNotificationsBlocked(n.text, pkg));
    }
  }

  /** `muted` = the app's notifications are blocked (spec §7.5: a muted business chat is an alarm state). null = unread. */
  private async recordMuted(appAccountId: string, blocked: boolean | null): Promise<void> {
    if (blocked === null) return;
    const c = this.d.core;
    const before = await c.accounts.get(c.tenantId, appAccountId);
    if (before === null || before.muted === blocked) return;
    await c.accounts.recordAppState(null, c.tenantId, appAccountId, { muted: blocked });
    if (before.muted !== null || blocked) await this.publishAppState((await c.accounts.get(c.tenantId, appAccountId)) ?? before, ['MUTED'], null);
  }

  private async record(account: AppAccountRecord, now: { installed: boolean; versionName: string | null; versionCode: bigint | null }): Promise<void> {
    const c = this.d.core;
    const changes: AppChange[] = [];
    if (account.installed !== null && account.installed !== now.installed) changes.push('INSTALLED');
    if (now.installed && now.versionName !== account.versionName) changes.push('VERSION');
    const at = c.clock.wallNow();
    await c.uow.run(async (tx) => {
      await c.accounts.recordAppState(tx, c.tenantId, account.id, { installed: now.installed, versionName: now.versionName ?? account.versionName, versionCode: now.versionCode ?? account.versionCode, versionCheckedAt: at });
      if (now.installed && now.versionName !== null && now.versionName !== account.versionName) {
        const ever = await c.versions.anyValidated(c.tenantId, account.packageName, account.role);   // per side (D324)
        await c.versions.ensureSeen(tx, {
          id: c.ids.next(), tenantId: c.tenantId, packageName: account.packageName, versionName: now.versionName, side: account.role, firstSeenAt: at,
          requiredTurns: requiredTurnsFor(account.role, ever), canaryTurns: 0, canarySuccesses: 0, canaryWrongSends: 0, lastCountedTurnAt: null,
          validatedAt: null, validatedBy: null, fixturesRef: null, note: null,
        });
      }
      if (account.installed === false && now.installed) await c.threads.resetFirstSync(tx, c.tenantId, account.id);   // a reinstall
    });
    if (account.installed === false && now.installed) this.d.resetBaseline(account.id);
    if (changes.length > 0) await this.publishAppState((await c.accounts.get(c.tenantId, account.id)) ?? account, changes, null);
  }

  /** Ticker phone.login-check (60 s): the active check only after 30 idle minutes, under K2_CHECK (spec §7.5). */
  async loginTick(): Promise<void> {
    const device = this.d.device();
    if (device === null || !device.ready) return;
    const c = this.d.core;
    const nowMs = c.clock.monotonicMs();
    for (const account of await c.accounts.listLive(c.tenantId)) {
      const flow = this.d.flows.get(account.packageName);
      if (flow === null || account.haltedAt !== null) continue;
      const last = this.touched.get(account.id);
      if (last === undefined) { this.touched.set(account.id, nowMs); continue; }       // start-up counts as use
      if (nowMs - last < PHONE_LIMITS.activeLoginCheckIdleMs) continue;
      const grant = this.d.lease.tryAcquire({ holder: 'K2_CHECK' });
      if (grant === null) return;
      try {
        const ui = await this.d.ui.ensure(device.serial, grant);
        if (!ui.ok) continue;
        const io = createFlowIo({ serial: device.serial, guard: grant, adb: this.d.adb, ui: () => this.d.ui.current(), stepTimeoutMs: this.d.stepTimeoutMs, callTimeoutMs: this.d.callTimeoutMs, data: flow.data });
        await io.launch(flow.packageName);
        const s = await io.screen(flow.data);
        if (s.ok && s.value.screenClass === 'LOGIN') await this.halt(account, 'LOGGED_OUT', null);
        else if (s.ok && s.value.screenClass === 'RESTRICTION') await this.halt(account, 'TEMPORARY_BLOCK', null);
        else if (s.ok) {
          await c.accounts.recordAppState(null, c.tenantId, account.id, { loggedIn: true, loggedInCheckedAt: c.clock.wallNow() });
          if (account.loggedIn !== true) await this.publishAppState({ ...account, loggedIn: true }, ['LOGIN'], null);
        }
        await c.journal.append(null, {
          id: c.ids.next(), tenantId: c.tenantId, deviceId: device.id, intentId: null, jobId: null, leaseHolder: 'K2_CHECK', leaseToken: grant.token, seq: 1,
          step: 'LOGIN_CHECK', status: s.ok ? 'OK' : 'FAILED', code: s.ok ? s.value.screenClass : s.error.code, backend: this.d.ui.state() === 'raw-adb' ? 'raw-adb' : 'appium',
          durationMs: null, evidenceId: null, actorKind: 'system', actorId: 'phone:login-check', at: c.clock.wallNow(),
        });
        await io.key('KEYCODE_HOME');
        this.touch(account.id);
      } finally {
        grant.release();
      }
    }
  }

  async publishAppState(account: AppAccountRecord, changes: AppChange[], evidenceId: string | null): Promise<void> {
    const c = this.d.core;
    const mode = await this.automationModeOf(account);
    const version = account.versionName === null ? null : await c.versions.get(c.tenantId, account.packageName, account.role, account.versionName);
    const at = c.clock.wallNow();
    await c.uow.run((tx) => c.events.emit(tx, [makeEvent('phone.app-state-changed', {
      account: { id: account.id, kind: account.channel, transport: 'phone', role: account.role }, deviceId: account.deviceId, packageName: account.packageName,
      changes, installed: account.installed, versionName: account.versionName, validated: version === null ? null : version.validatedAt !== null,
      loggedIn: account.loggedIn, muted: account.muted, mode: account.mode, automationMode: mode, haltReason: account.haltReason, evidenceId,
      at: at.toISOString(),
    }, eventMeta(c, { correlationId: c.ids.next(), causationId: null, actor: SYSTEM_ACTOR }))]));
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/apps src/domain/notifications/app-settings && pnpm exec tsc -b services/phone`
Expected: `Tests: 7 passed, 7 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/apps/app-watch.ts v2/services/phone/src/application/apps/app-watch.spec.ts \
  v2/services/phone/src/domain/notifications/app-settings.ts v2/services/phone/src/domain/notifications/app-settings.spec.ts \
  && git commit -m "feat(v2-phone): watch app accounts: automation mode, halts, dialogs, version, muted and login checks"
```

### Task 30: The operator's manual input (`manual-input`)

**Files:**
- Create: `v2/services/phone/src/application/device/manual-input.ts`
- Test: `v2/services/phone/src/application/device/manual-input.spec.ts`

**Interfaces:**
- Consumes: `validateManualInput`, `manualInputMutates`, `manualInputAllowedWhileRiskClosed`, `KEYCODE_OF`, `MANUAL_ALLOWED_SCREENS` (Task 3); `classifyScreen` (Task 8); `DriverData` (Task 7); `parseUiDump`, `flattenTree`, `centreOf` (Task 2); `createFlowIo`, `adbUiError` (Task 19); `DeviceLease`, `LeaseGrant` (Task 13); `UiBackendManager` (Task 20); `ActiveDevice` (Task 23); `audit`, `SYSTEM_ACTOR` (Task 10); `ManualInput`, `RpcResponse`, `AppError`, `Actor`, `LEASE_HOLD_MS`, `PHONE_LIMITS` from `@jeeta/contracts`.
- Produces: `EMPTY_DRIVER: DriverData`; `type ManualCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'audit' | 'devices' | 'journal' | 'evidence' | 'evidenceStore'>`; `class ManualInputUseCase { constructor(d: { core: ManualCore; lease: DeviceLease; ui: UiBackendManager; adb: AdbPort; flows: AppFlowRegistry; riskGate: RiskGatePort; device: () => ActiveDevice | null; foreground: () => string | null; callTimeoutMs: number; stepTimeoutMs: number }); execute(req: { deviceId: string; input: ManualInput }, ctx: { actor: Actor; correlationId: string }): Promise<Result<RpcResponse<'v2.phone.cmd.manual-input'>, AppError>>; session(): { holder: 'MANUAL'; expiresAtMs: number } | null }`.

Spec §7.5 (the operator's input outranks everything; operator session 5 min, renewed by each input, the console warns at
4 min; manual input only on `CHAT_LIST`, `CHAT`, `SYSTEM_DIALOG`; never on settings / linked devices / account),
§7.8 Telefon "denetimli elle girdi", §10.1 (every phone action audited); contracts §6.5(c) `manual-input` errors, D186
(risk gate closed: only `SCREENSHOT` and `UI_DUMP`). The `MANUAL` lease is held across inputs as one operator session
and released by `END_SESSION` or its expiry; a busy screen answers `PHONE_LEASE_BUSY` (retriable) and asks the holder to
yield at its next step boundary. Read-only inputs (`SCREENSHOT`, `UI_DUMP`) need no lease and work on any screen; every
other input needs the current screen classified as allowed — with the driver of the app in the foreground, or with
`EMPTY_DRIVER` when no driver knows it (so an app without a driver accepts operator input only on a system dialog). The
journal records the input's kind, the audit row `MANUAL_INPUT` its kind only (never the typed text, spec §10.1). Step-up
is enforced by the gateway and the command handler (Task 35; `STEP_UP` flag of contracts §6.1).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/device/manual-input.spec.ts`:

```ts
// v2/services/phone/src/application/device/manual-input.spec.ts — synthetic data only (spec §10.6).
import type { Actor } from '@jeeta/contracts';
import { FakeAppium } from '../../../test/fakes/fake-host.fake';
import { DeviceSim } from '../../../test/support/device-sim';
import { fixtureFlow } from '../../../test/support/fixture-flow';
import { memoryWorld } from '../../../test/support/memory-world';
import { deviceRow, T } from '../../../test/support/rows';
import { RawAdbUiDriver } from '../../adapters/outbound/adb/raw-adb-ui-driver.adapter';
import { createFlowRegistry } from '../../composition/flows';
import { DeviceLease } from '../lease/device-lease';
import { UiBackendManager } from '../ui/ui-backend-manager';
import { ManualInputUseCase } from './manual-input';

const OP: Actor = { kind: 'operator', id: '01900000-0000-7000-8000-0000000000aa', stepUpAt: 1_790_935_000 };
async function rig(accepted = true) {
  const w = memoryWorld();
  const sim = new DeviceSim(w.clock);
  const d = deviceRow({ serial: sim.serial });
  await w.devices.insertSeen(null as never, d);
  const lease = new DeviceLease({ clock: w.clock, scheduler: w.clock, bootId: 'b' });
  const ui = new UiBackendManager({ appium: sim.appium, raw: new RawAdbUiDriver({ adb: sim.adb, dumpTimeoutMs: 500, callTimeoutMs: 500, pollMs: 1 }), adb: sim.adb, appiumStatus: new FakeAppium(), clock: w.clock, callTimeoutMs: 500 });
  const manual = new ManualInputUseCase({
    core: w, lease, ui, adb: sim.adb, flows: createFlowRegistry([{ accountPackage: 'com.whatsapp.w4b', flow: fixtureFlow() }]),
    riskGate: { accepted: () => accepted, lastReadAgeMs: () => 0 }, device: () => ({ id: d.id, serial: sim.serial, ready: true }),
    foreground: () => 'dev.jeeta.fixturechat', callTimeoutMs: 500, stepTimeoutMs: 200,
  });
  return { w, sim, d, lease, manual };
}
const ctx = { actor: OP, correlationId: '01900000-0000-7000-8000-0000000000bb' };

describe('ManualInputUseCase (spec §7.5, §7.8; contracts §6.5(c) manual-input)', () => {
  it('taps a chat-list row by its label under a MANUAL session that each input renews; END_SESSION releases it', async () => {
    const s = await rig();
    s.sim.contact('+905000000001', 'Kaya');
    s.sim.customerWrites('+905000000001', 'Merhaba');
    s.sim.screen = { kind: 'list' };
    const r = await s.manual.execute({ deviceId: s.d.id, input: { kind: 'TAP_ON', label: 'Kaya', occurrence: 1 } }, ctx);
    expect(r).toMatchObject({ ok: true, value: { screenClass: 'CHAT', foregroundPackage: 'dev.jeeta.fixturechat', leaseExpiresAt: '2026-10-02T10:05:00.000Z' } });
    expect(s.sim.screen).toEqual({ kind: 'chat', number: '+905000000001' });
    expect(s.lease.current()?.holder).toBe('MANUAL');
    const text = "Merhaba Ayşe 😀 $(id)";
    expect(await s.manual.execute({ deviceId: s.d.id, input: { kind: 'TEXT', text } }, ctx)).toMatchObject({ ok: true });
    expect(s.sim.compose).toBe(text);
    expect(await s.manual.execute({ deviceId: s.d.id, input: { kind: 'END_SESSION' } }, ctx)).toMatchObject({ ok: true, value: { leaseExpiresAt: null } });
    expect(s.lease.current()).toBeNull();
    expect(s.w.journal.rows.map((j) => [j.step, j.code])).toEqual([['MANUAL_INPUT', 'TAP_ON'], ['MANUAL_INPUT', 'TEXT'], ['MANUAL_INPUT', 'END_SESSION']]);
    expect(JSON.stringify(s.w.audit.entries())).not.toContain('Ayşe');
  });

  it('refuses a device-changing input outside the allowed screens; a screenshot works anywhere and becomes evidence', async () => {
    const s = await rig();
    expect(await s.manual.execute({ deviceId: s.d.id, input: { kind: 'TAP', x: 10, y: 10 } }, ctx)).toMatchObject({ ok: false, error: { code: 'PHONE_SCREEN_NOT_ALLOWED' } });
    const shot = await s.manual.execute({ deviceId: s.d.id, input: { kind: 'SCREENSHOT' } }, ctx);
    expect(shot.ok && shot.value.evidenceId).toEqual(expect.any(String));
    expect(s.lease.current()).toBeNull();
  });

  it('with the risk gate closed only SCREENSHOT and UI_DUMP run; a busy screen is PHONE_LEASE_BUSY and asks the holder to yield', async () => {
    const closed = await rig(false);
    closed.sim.screen = { kind: 'list' };
    expect(await closed.manual.execute({ deviceId: closed.d.id, input: { kind: 'KEY', key: 'BACK' } }, ctx)).toMatchObject({ ok: false, error: { code: 'PHONE_RISK_NOT_ACCEPTED' } });
    expect(await closed.manual.execute({ deviceId: closed.d.id, input: { kind: 'UI_DUMP' } }, ctx)).toMatchObject({ ok: true });
    const s = await rig();
    s.sim.screen = { kind: 'list' };
    const reply = s.lease.tryAcquire({ holder: 'REPLY' });
    expect(await s.manual.execute({ deviceId: s.d.id, input: { kind: 'KEY', key: 'BACK' } }, ctx)).toMatchObject({ ok: false, error: { code: 'PHONE_LEASE_BUSY', retriable: true } });
    expect(reply?.preemptRequested()).toBe(true);
    expect(await s.manual.execute({ deviceId: '01900000-0000-7000-8000-0000000000cc', input: { kind: 'UI_DUMP' } }, ctx)).toMatchObject({ ok: false, error: { code: 'PHONE_DEVICE_NOT_FOUND' } });
    expect(T).toBeDefined();
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/device/manual-input`
Expected: FAIL with `Cannot find module './manual-input'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/device/manual-input.ts`:

```ts
// v2/services/phone/src/application/device/manual-input.ts — v2.phone.cmd.manual-input (spec §7.5, §7.8; contracts
// §6.5(c); D186). The operator's input outranks every holder; it is audited by kind, never by content.
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import { PHONE_LIMITS, type Actor, type AdbPort, type AppError, type ManualInput, type RpcResponse, type ScreenClass } from '@jeeta/contracts';
import type { DriverData } from '../../domain/apps/driver-data';
import { KEYCODE_OF, MANUAL_ALLOWED_SCREENS, manualInputAllowedWhileRiskClosed, manualInputMutates, validateManualInput } from '../../domain/manual/manual-input-validator';
import { classifyScreen } from '../../domain/screens/classify-screen';
import { centreOf, flattenTree, parseUiDump } from '../../domain/ui/ui-dump';
import { audit, type PhoneCore } from '../core';
import { adbUiError, createFlowIo, type FlowIo } from '../flows/flow-io';
import type { DeviceLease, LeaseGrant } from '../lease/device-lease';
import type { ActiveDevice } from '../observations/notification-reader';
import type { AppFlowRegistry } from '../ports/app-flow-registry.port';
import type { RiskGatePort } from '../ports/risk-gate.port';
import type { UiBackendManager } from '../ui/ui-backend-manager';

export const EMPTY_DRIVER: DriverData = {
  packageName: '', versionName: '', selectors: {}, screens: [], dialogs: [], restrictionTexts: [], loggedOutNotificationTexts: [],
  notOnWhatsAppTexts: [], messageListContainerIds: [], chatPaneResourceId: null,
};
export type ManualCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'audit' | 'devices' | 'journal' | 'evidence' | 'evidenceStore'>;
type Response = RpcResponse<'v2.phone.cmd.manual-input'>;

export class ManualInputUseCase {
  private grant: LeaseGrant | null = null;

  constructor(private readonly d: {
    core: ManualCore; lease: DeviceLease; ui: UiBackendManager; adb: AdbPort; flows: AppFlowRegistry; riskGate: RiskGatePort;
    device: () => ActiveDevice | null; foreground: () => string | null; callTimeoutMs: number; stepTimeoutMs: number;
  }) {}

  session(): { holder: 'MANUAL'; expiresAtMs: number } | null {
    return this.grant !== null && this.grant.isCurrent() ? { holder: 'MANUAL', expiresAtMs: this.grant.expiresAtMs() } : null;
  }

  async execute(req: { deviceId: string; input: ManualInput }, ctx: { actor: Actor; correlationId: string }): Promise<Result<Response, AppError>> {
    const c = this.d.core;
    const valid = validateManualInput(req.input);
    if (!valid.ok) return err(valid.error);
    const input = valid.value;
    const device = this.d.device();
    if (device === null || device.id !== req.deviceId || (await c.devices.get(c.tenantId, req.deviceId)) === null) return err(domainError('PHONE_DEVICE_NOT_FOUND', 'no such attached device'));
    if (!device.ready) return err(domainError('PHONE_DEVICE_NOT_READY', 'the device is not ready', { retriable: true }));
    if (this.d.riskGate.accepted() !== true && !manualInputAllowedWhileRiskClosed(input)) return err(domainError('PHONE_RISK_NOT_ACCEPTED', 'only SCREENSHOT and UI_DUMP until the risk acceptance is recorded'));

    if (input.kind === 'END_SESSION') {
      this.grant?.release();
      this.grant = null;
      return ok(await this.finish(device, input, ctx, null, null, null));
    }
    const mutates = manualInputMutates(input);
    let guard: LeaseGrant | null = null;
    let opened = false;
    if (mutates || (this.grant !== null && this.grant.isCurrent())) {
      if (this.grant === null || !this.grant.isCurrent()) { this.grant = this.d.lease.tryAcquire({ holder: 'MANUAL' }); opened = this.grant !== null; }
      if (this.grant === null) return err(domainError('PHONE_LEASE_BUSY', 'the screen is busy; the holder yields at its next step', { retriable: true }));
      this.grant.renew();
      guard = this.grant;
    }
    const refuse = (e: AppError): Result<never, AppError> => {
      if (opened) { this.grant?.release(); this.grant = null; }                  // a refused first input opens no session
      return err(e);
    };
    const ui = await this.d.ui.ensure(device.serial, guard);
    if (!ui.ok) return refuse(domainError('PHONE_DEVICE_NOT_READY', ui.error.message, { retriable: true }));
    const io = guard === null ? null : createFlowIo({ serial: device.serial, guard, adb: this.d.adb, ui: () => this.d.ui.current(), stepTimeoutMs: this.d.stepTimeoutMs, callTimeoutMs: this.d.callTimeoutMs });
    const before = await this.d.ui.current().pageSource();
    if (!before.ok) return refuse(domainError('PHONE_DEVICE_NOT_READY', before.error.message, { retriable: true }));
    const driver = this.driverFor(before.value);
    if (mutates && !MANUAL_ALLOWED_SCREENS.includes(classifyScreen(before.value, driver).screenClass)) {
      return refuse(domainError('PHONE_SCREEN_NOT_ALLOWED', 'manual input runs only on a chat list, a chat or a system dialog'));
    }
    let evidenceId: string | null = null;
    const done = await this.apply(input, io, before.value, driver, device);
    if (!done.ok) return refuse(done.error);
    if (input.kind === 'SCREENSHOT' || input.kind === 'UI_DUMP') evidenceId = await this.capture(device, input.kind, before.value);
    const after = await this.d.ui.current().pageSource();
    const screenClass = after.ok ? classifyScreen(after.value, this.driverFor(after.value)).screenClass : null;
    return ok(await this.finish(device, input, ctx, evidenceId, screenClass, guard));
  }

  /** The foreground app's driver data, or EMPTY_DRIVER (then only system dialogs allow input). */
  private driverFor(pageSource: string): DriverData {
    return this.d.flows.all().find((f) => pageSource.includes(`package="${f.packageName}"`))?.data ?? EMPTY_DRIVER;
  }

  private async apply(input: ManualInput, io: FlowIo | null, pageSource: string, driver: DriverData, device: ActiveDevice): Promise<Result<void, AppError>> {
    const bad = (m: string): Result<never, AppError> => err(domainError('PHONE_INVALID_INPUT', m));
    const run = async (args: string[], marker: string | RegExp): Promise<Result<void, AppError>> => {
      if (io === null) return bad('no session');
      const r = await this.d.adb.execOut({ serial: device.serial, args, timeoutMs: this.d.callTimeoutMs, successMarker: marker }, io.guard);
      return r.ok ? ok(undefined) : bad(adbUiError(r).message);
    };
    const ANY = /[\s\S]*/;
    switch (input.kind) {
      case 'TAP': return run(['input', 'tap', String(input.x), String(input.y)], ANY);
      case 'SWIPE': return run(['input', 'swipe', String(input.x1), String(input.y1), String(input.x2), String(input.y2), String(input.durationMs)], ANY);
      case 'KEY': return run(['input', 'keyevent', KEYCODE_OF[input.key]], ANY);
      case 'OPEN_URL': return run(['am', 'start', '-W', '-a', 'android.intent.action.VIEW', '-d', input.url], 'Status: ok');
      case 'LAUNCH_APP': return run(['am', 'start', '-W', '-a', 'android.intent.action.MAIN', '-c', 'android.intent.category.LAUNCHER', '-p', input.packageName], 'Status: ok');
      case 'TAP_ON': {
        const tree = parseUiDump(pageSource);
        const hits = tree === null ? [] : flattenTree(tree).filter((n) => n.bounds !== null && (n.text === input.label || n.contentDesc === input.label || n.resourceId === input.label));
        const node = hits[input.occurrence - 1];
        if (node === undefined || node.bounds === null) return bad(`"${input.label.slice(0, 40)}" is not on the screen`);
        const p = centreOf(node.bounds);
        return run(['input', 'tap', String(p.x), String(p.y)], ANY);
      }
      case 'TEXT': {
        if (io === null) return bad('no session');
        const ui = this.d.ui.current();
        const chain = driver.selectors['composeField'];
        const tree = parseUiDump(pageSource);
        const focused = tree === null ? undefined : flattenTree(tree).find((n) => n.focused && n.bounds !== null);
        const target = chain !== undefined ? await ui.find(chain, { timeoutMs: this.d.stepTimeoutMs })
          : focused !== undefined && focused.bounds !== null ? ok({ backend: ui.backend, handle: focused.path, bounds: focused.bounds }) : err({ code: 'NOT_FOUND' as const, message: 'no focused field' });
        if (!target.ok) return bad(target.error.message);
        const current = await ui.readText(target.value);
        const typed = await ui.setText(target.value, `${current.ok ? current.value : ''}${input.text}`, io.guard);
        return typed.ok ? ok(undefined) : bad(typed.error.message);
      }
      case 'SCREENSHOT': case 'UI_DUMP': case 'END_SESSION': return ok(undefined);
    }
  }

  private async capture(device: ActiveDevice, kind: 'SCREENSHOT' | 'UI_DUMP', pageSource: string): Promise<string | null> {
    const c = this.d.core;
    const now = c.clock.wallNow();
    const id = c.ids.next();
    const bytes = kind === 'SCREENSHOT' ? await this.d.ui.current().screenshotPng() : ok(new TextEncoder().encode(pageSource));
    if (!bytes.ok) return null;
    const evidenceKind = kind === 'SCREENSHOT' ? 'SCREENSHOT' : 'PAGE_SOURCE';
    const saved = await c.evidenceStore.save({ id, kind: evidenceKind, bytes: bytes.value, capturedAt: now, crop: null });
    if (!saved.ok) return null;
    await c.evidence.insert(null, { id, tenantId: c.tenantId, deviceId: device.id, intentId: null, threadId: null, kind: evidenceKind, ...saved.value, cropped: false, capturedAt: now, expiresAt: new Date(now.getTime() + PHONE_LIMITS.evidenceRetentionMs), deletedAt: null });
    return id;
  }

  private async finish(device: ActiveDevice, input: ManualInput, ctx: { actor: Actor; correlationId: string }, evidenceId: string | null,
    screenClass: ScreenClass | null, guard: LeaseGrant | null): Promise<Response> {
    const c = this.d.core;
    const now = c.clock.wallNow();
    const journalEntryId = c.ids.next();
    await c.uow.run(async (tx) => {
      await c.journal.append(tx, {
        id: journalEntryId, tenantId: c.tenantId, deviceId: device.id, intentId: null, jobId: null, leaseHolder: guard === null ? null : 'MANUAL',
        leaseToken: guard?.token ?? null, seq: 1, step: 'MANUAL_INPUT', status: 'OK', code: input.kind, backend: this.d.ui.state() === 'raw-adb' ? 'raw-adb' : 'appium',
        durationMs: null, evidenceId, actorKind: ctx.actor.kind, actorId: ctx.actor.id, at: now,
      });
      await c.audit.append(tx, audit(c, { actor: ctx.actor, action: 'MANUAL_INPUT', targetKind: 'device', targetId: device.id, correlationId: ctx.correlationId, detail: { kind: input.kind, evidenceId } }));
    });
    const expires = this.grant !== null && this.grant.isCurrent() ? new Date(now.getTime() + (this.grant.expiresAtMs() - c.clock.monotonicMs())).toISOString() : null;
    return { journalEntryId, evidenceId, screenClass, foregroundPackage: this.d.foreground(), leaseExpiresAt: expires };
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/device/manual-input && pnpm exec tsc -b services/phone`
Expected: `Tests: 3 passed, 3 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/device/manual-input.ts v2/services/phone/src/application/device/manual-input.spec.ts \
  && git commit -m "feat(v2-phone): run the operator's audited manual input under a MANUAL lease session"
```

### Task 31: The canary bookkeeping and `validate-app-version`

**Files:**
- Create: `v2/services/phone/src/application/apps/canary.ts`
- Create: `v2/services/phone/src/application/apps/validate-app-version.ts`
- Test: `v2/services/phone/src/application/apps/canary.spec.ts`

**Interfaces:**
- Consumes: `canaryTurnOutcome`, `canaryTurnCountable`, `canaryPassed`, `CanaryTurnFacts` (Task 7); `probeAckRunId` (Task 9); `normalizeObservedText` (Task 4); `IntentRepository.{uncountedProbeSends, findReplyByProbeRun, markCanaryCounted}`, `ObservedMessageRepository.{probeSideReplies, afterAnchor}`, `ThreadRepository.listForAccount`, `ValidatedVersionRepository.{get, countCanaryTurn, validate}` (Task 10, C11-6); `AppWatch.publishAppState` (Task 29); `PHONE_LIMITS`, `RpcRequest`, `RpcResponse`, `Actor` from `@jeeta/contracts`.
- Produces: `type CanaryCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'audit' | 'accounts' | 'intents' | 'observations' | 'threads' | 'versions'>`; `class CanaryBookkeeping { constructor(d: { core: CanaryCore; publish: (account: AppAccountRecord) => Promise<void> }); tick(): Promise<number> }`; `class ValidateAppVersion { constructor(d: { core: CanaryCore; publish: (account: AppAccountRecord) => Promise<void> }); execute(req: RpcRequest<'v2.phone.cmd.validate-app-version'>, ctx: { actor: Actor; correlationId: string }): Promise<Result<RpcResponse<'v2.phone.cmd.validate-app-version'>, AppError>> }`.

Spec §7.5 "Sürüm kapısı" (a version is validated after the canary: 100 probe turns at least 3 min apart on the first
install, 20 after each update, ≥ 99 % success and zero wrong sends; canary traffic counts toward the ceiling; a probe
app's new version revalidates itself after 20 turns), contracts §6.5(e) "Version gate", D197. One turn = one probe send
of a run, judged `canaryTurnDeadlineMs` (10 min) after it settled: success iff the probe intent was `SENT`, the business
side recognised its token, the business reply intent was `SENT` and the probe app saw `PROBE-ACK <runId>` from the
business identity within the deadline; a wrong send iff the reply's text appears as a foreign echo in another thread
of the business account. Each probe send is counted once (`markCanaryCounted`, C11-7) on the unvalidated rows of the
versions that took part (business: the reply's `appVersionName`; probe: the probe intent's), and only when at least
3 min after the row's previous counted turn. The ticker `phone.canary` (60 s, `adapters/inbound/schedule/tickers.ts`, Task 37) runs it. `validate-app-version`
(operator, step-up) validates a BUSINESS version only when the canary passed, else `PHONE_CANARY_NOT_PASSED` with the
counts; a PROBE row validates itself (`validatedBy = 'phone:canary'`). Each validation publishes `app-state-changed
{VALIDATED}` for the accounts on that version.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/apps/canary.spec.ts`:

```ts
// v2/services/phone/src/application/apps/canary.spec.ts — synthetic data only (spec §10.6).
import type { Actor } from '@jeeta/contracts';
import { memoryWorld } from '../../../test/support/memory-world';
import { accountRow, deviceRow, intentRow, observationRow, rid, T, threadRow, versionRow } from '../../../test/support/rows';
import type { AppAccountRecord } from '../ports/app-account.repository.port';
import { CanaryBookkeeping } from './canary';
import { ValidateAppVersion } from './validate-app-version';

const OP: Actor = { kind: 'operator', id: '01900000-0000-7000-8000-0000000000aa', stepUpAt: 1_790_935_000 };
async function world(required = { business: 20, probe: 20 }) {
  const w = memoryWorld();
  const d = deviceRow();
  const probe = accountRow(d.id, { role: 'PROBE', packageName: 'com.whatsapp', identityValue: '+905000000099', versionName: '9.0' });
  const business = accountRow(d.id, { versionName: '2.0', probeCounterpartId: probe.id });
  probe.probeCounterpartId = business.id;
  w.accounts.rows.push(business, probe);
  await w.versions.ensureSeen(null as never, versionRow({ id: rid(), packageName: 'com.whatsapp.w4b', versionName: '2.0', requiredTurns: required.business }));
  await w.versions.ensureSeen(null as never, versionRow({ id: rid(), packageName: 'com.whatsapp', versionName: '9.0', side: 'PROBE', requiredTurns: required.probe }));
  const probeThread = threadRow(probe.id, { identityValue: '+905000000000' });
  await w.threads.insert(null as never, probeThread);
  const published: string[] = [];
  const publish = (a: AppAccountRecord): Promise<void> => { published.push(a.id); return Promise.resolve(); };
  return { w, probe, business, probeThread, published, canary: new CanaryBookkeeping({ core: w, publish }), validate: new ValidateAppVersion({ core: w, publish }) };
}
/** One canary turn: the probe send, the business reply and (when `ack`) the probe app's PROBE-ACK. */
async function turn(s: Awaited<ReturnType<typeof world>>, opts: { ack: boolean }): Promise<void> {
  const run = rid();
  const at = s.w.clock.wallNow();
  await s.w.intents.insert(null as never, intentRow({ kind: 'PROBE_SEND', priority: 'PROBE', appAccountId: s.probe.id, turnId: null, conversationId: null, author: null, probeRunId: run, probeDepth: 'transport', probeToken: `PRB:${run}.transport.0123456789abcdef`, probeTokenConsumedAt: at, state: 'SENT', settledAt: at, appVersionName: '9.0' }));
  await s.w.intents.insert(null as never, intentRow({ appAccountId: s.business.id, probeRunId: run, probeDepth: 'transport', state: 'SENT', settledAt: at, appVersionName: '2.0', text: `PROBE-ACK ${run}` }));
  if (opts.ack) await s.w.observations.insert(null as never, observationRow(s.probe.id, s.probeThread.id, { state: 'LOGGED', logReason: 'PROBE_SIDE', text: `PROBE-ACK ${run}`, textNorm: `PROBE-ACK ${run}`, createdAt: new Date(at.getTime() + 20_000), forwardedAt: null, nextRepublishAt: null }));
}

describe('CanaryBookkeeping and ValidateAppVersion (spec §7.5 "Sürüm kapısı", D197)', () => {
  it('judges a turn 10 min after it settled and counts it once on both versions; turns closer than 3 min count once', async () => {
    const s = await world();
    await turn(s, { ack: true });
    await turn(s, { ack: false });
    expect(await s.canary.tick()).toBe(0);                        // not yet 10 min old
    await s.w.clock.advance(600_001);
    expect(await s.canary.tick()).toBe(2);
    expect(await s.w.versions.get(T, 'com.whatsapp.w4b', 'BUSINESS', '2.0')).toMatchObject({ canaryTurns: 1, canarySuccesses: 1, canaryWrongSends: 0 });
    expect(await s.w.versions.get(T, 'com.whatsapp', 'PROBE', '9.0')).toMatchObject({ canaryTurns: 1 });
    expect(await s.canary.tick()).toBe(0);                        // each probe send is counted once
  });

  it('validates a business version only after the canary passed; the probe side validates itself', async () => {
    const s = await world({ business: 2, probe: 2 });
    const req = { packageName: 'com.whatsapp.w4b' as const, versionName: '2.0', fixturesRef: 'v2/services/phone/test/fixtures/com.whatsapp.w4b/2.0/', note: null };
    expect(await s.validate.execute(req, { actor: OP, correlationId: rid() })).toMatchObject({ ok: false, error: { code: 'PHONE_CANARY_NOT_PASSED', details: { canaryTurns: 0, requiredTurns: 2 } } });
    for (let i = 0; i < 2; i++) {
      await turn(s, { ack: true });
      await s.w.clock.advance(600_001);
      await s.canary.tick();
    }
    expect(await s.w.versions.get(T, 'com.whatsapp', 'PROBE', '9.0')).toMatchObject({ validatedBy: 'phone:canary', validatedAt: expect.any(Date) });
    expect(await s.validate.execute(req, { actor: OP, correlationId: rid() })).toMatchObject({ ok: true, value: { packageName: 'com.whatsapp.w4b', versionName: '2.0', canaryTurns: 2, validatedAt: expect.any(String) } });
    expect(s.published).toEqual(expect.arrayContaining([s.business.id, s.probe.id]));
    expect(s.w.audit.entries().map((a) => a.action)).toContain('VERSION_VALIDATED');
    expect(await s.validate.execute({ ...req, versionName: '3.0' }, { actor: OP, correlationId: rid() })).toMatchObject({ ok: false, error: { code: 'PHONE_VERSION_UNKNOWN' } });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/apps/canary`
Expected: FAIL with `Cannot find module './canary'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/apps/canary.ts`:

```ts
// v2/services/phone/src/application/apps/canary.ts — ticker phone.canary (60 s): one canary turn per probe send, judged
// after canaryTurnDeadlineMs (spec §7.5 "Sürüm kapısı"; contracts §6.5(e); D197).
import { PHONE_LIMITS } from '@jeeta/contracts';
import { normalizeObservedText } from '../../domain/observations/text';
import { probeAckRunId } from '../../domain/observations/probe';
import { canaryPassed, canaryTurnCountable, canaryTurnOutcome } from '../../domain/version/canary';
import { audit, SYSTEM_ACTOR, type PhoneCore } from '../core';
import type { AppAccountRecord } from '../ports/app-account.repository.port';
import type { IntentRecord } from '../ports/intent.repository.port';

export type CanaryCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'audit' | 'accounts' | 'intents' | 'observations' | 'threads' | 'versions'>;

export class CanaryBookkeeping {
  constructor(private readonly d: { core: CanaryCore; publish: (account: AppAccountRecord) => Promise<void> }) {}

  async tick(): Promise<number> {
    const c = this.d.core;
    const t = c.tenantId;
    const now = c.clock.wallNow();
    let counted = 0;
    for (const p of await c.intents.uncountedProbeSends(t, new Date(now.getTime() - PHONE_LIMITS.canaryTurnDeadlineMs), 50)) {
      const probe = p.appAccountId === null ? null : await c.accounts.get(t, p.appAccountId);
      const business = probe?.probeCounterpartId == null ? null : await c.accounts.get(t, probe.probeCounterpartId);
      const reply = p.probeRunId === null ? null : await c.intents.findReplyByProbeRun(t, p.probeRunId);
      const outcome = canaryTurnOutcome({
        probeIntentSent: p.state === 'SENT', tokenRecognised: p.probeTokenConsumedAt !== null, businessReplySent: reply?.state === 'SENT',
        ackSeenWithinDeadline: probe !== null && await this.ackSeen(probe, p), wrongThreadSighting: business !== null && reply !== null && await this.wrongThread(business, reply),
      });
      const rows = [
        business === null ? null : await c.versions.get(t, business.packageName, 'BUSINESS', reply?.appVersionName ?? business.versionName ?? ''),
        probe === null ? null : await c.versions.get(t, probe.packageName, 'PROBE', p.appVersionName ?? probe.versionName ?? ''),
      ];
      const validatedNow: AppAccountRecord[] = [];
      await c.uow.run(async (tx) => {
        if (!await c.intents.markCanaryCounted(tx, t, p.id, now)) return;
        counted++;
        for (const row of rows) {
          if (row === null || row.validatedAt !== null || !canaryTurnCountable(row.lastCountedTurnAt, now)) continue;
          await c.versions.countCanaryTurn(tx, t, row.id, { success: outcome.success, wrongSend: outcome.wrongSend, at: now });
          const after = { canaryTurns: row.canaryTurns + 1, canarySuccesses: row.canarySuccesses + (outcome.success ? 1 : 0), canaryWrongSends: row.canaryWrongSends + (outcome.wrongSend ? 1 : 0), requiredTurns: row.requiredTurns };
          if (row.side === 'PROBE' && probe !== null && canaryPassed(after) && await c.versions.validate(tx, t, row.id, { at: now, by: 'phone:canary', fixturesRef: null, note: null })) {
            await c.audit.append(tx, audit(c, { actor: SYSTEM_ACTOR, action: 'VERSION_VALIDATED', targetKind: 'app_version', targetId: row.id, correlationId: null, detail: { side: 'PROBE', turns: after.canaryTurns } }));
            validatedNow.push(probe);
          }
        }
      });
      for (const a of validatedNow) await this.d.publish(a);
    }
    return counted;
  }

  /** The probe app saw PROBE-ACK <runId> within the deadline (spec §8.4: the probe confirms from its own notification). */
  private async ackSeen(probe: AppAccountRecord, p: IntentRecord): Promise<boolean> {
    const c = this.d.core;
    const since = p.settledAt ?? p.queuedAt;
    const until = since.getTime() + PHONE_LIMITS.canaryTurnDeadlineMs;
    const rows = await c.observations.probeSideReplies(c.tenantId, probe.id, since, 50);
    return rows.some((o) => probeAckRunId(o.text) === p.probeRunId && o.createdAt.getTime() <= until);
  }

  /** The reply's text seen as a foreign echo in another thread of the business account = a wrong send. */
  private async wrongThread(business: AppAccountRecord, reply: IntentRecord): Promise<boolean> {
    const c = this.d.core;
    const norm = normalizeObservedText(reply.text);
    for (const th of await c.threads.listForAccount(c.tenantId, business.id)) {
      if (th.id === reply.threadId) continue;
      const rows = await c.observations.afterAnchor(c.tenantId, th.id, null, 50);
      if (rows.some((o) => o.direction === 'OUTBOUND' && (o.state === 'ECHO' || o.state === 'ECHO_PENDING') && o.textNorm === norm)) return true;
    }
    return false;
  }
}
```

`v2/services/phone/src/application/apps/validate-app-version.ts`:

```ts
// v2/services/phone/src/application/apps/validate-app-version.ts — v2.phone.cmd.validate-app-version (operator, step-up;
// spec §7.5 "Sürüm kapısı", §7.1 "uygulama sürümü doğrulama").
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { Actor, AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { canaryPassed } from '../../domain/version/canary';
import { audit } from '../core';
import type { AppAccountRecord } from '../ports/app-account.repository.port';
import type { CanaryCore } from './canary';

export class ValidateAppVersion {
  constructor(private readonly d: { core: CanaryCore; publish: (account: AppAccountRecord) => Promise<void> }) {}

  async execute(req: RpcRequest<'v2.phone.cmd.validate-app-version'>, ctx: { actor: Actor; correlationId: string }): Promise<Result<RpcResponse<'v2.phone.cmd.validate-app-version'>, AppError>> {
    const c = this.d.core;
    const t = c.tenantId;
    const row = await c.versions.get(t, req.packageName, 'BUSINESS', req.versionName);   // the BUSINESS row; a PROBE row validates itself (D324)
    if (row === null) return err(domainError('PHONE_VERSION_UNKNOWN', 'this version was never seen on the phone'));
    if (row.validatedAt === null && !canaryPassed(row)) {
      return err(domainError('PHONE_CANARY_NOT_PASSED', 'the canary has not passed', { details: { canaryTurns: row.canaryTurns, canarySuccesses: row.canarySuccesses, canaryWrongSends: row.canaryWrongSends, requiredTurns: row.requiredTurns } }));
    }
    const now = c.clock.wallNow();
    await c.uow.run(async (tx) => {
      if (await c.versions.validate(tx, t, row.id, { at: now, by: ctx.actor.id, fixturesRef: req.fixturesRef, note: req.note })) {
        await c.audit.append(tx, audit(c, { actor: ctx.actor, action: 'VERSION_VALIDATED', targetKind: 'app_version', targetId: row.id, correlationId: ctx.correlationId, detail: { side: row.side, turns: row.canaryTurns } }));
      }
    });
    for (const a of await c.accounts.listLive(t)) if (a.role === 'BUSINESS' && a.packageName === req.packageName && a.versionName === req.versionName) await this.d.publish(a);
    const fresh = (await c.versions.get(t, req.packageName, 'BUSINESS', req.versionName)) ?? row;
    return ok({
      packageName: fresh.packageName, versionName: fresh.versionName, side: fresh.side, requiredTurns: fresh.requiredTurns, canaryTurns: fresh.canaryTurns,
      canarySuccesses: fresh.canarySuccesses, canaryWrongSends: fresh.canaryWrongSends, firstSeenAt: fresh.firstSeenAt.toISOString(),
      validatedAt: fresh.validatedAt === null ? null : fresh.validatedAt.toISOString(),
    });
  }
}
```

In the composition (Task 37, `composition/messaging.ts`) `publish` is `(a) => appWatch.publishAppState(a, ['VALIDATED'], null)`.

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/apps && pnpm exec tsc -b services/phone`
Expected: `Tests: 7 passed, 7 total` (Task 29's 5 and these 2); `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/apps/canary.ts v2/services/phone/src/application/apps/validate-app-version.ts \
  v2/services/phone/src/application/apps/canary.spec.ts \
  && git commit -m "feat(v2-phone): count canary turns per probe run and validate app versions only after the canary passed"
```

### Task 32: Operator commands: `set-mode`, `sync-thread`, `accept-message-request`

**Files:**
- Create: `v2/services/phone/src/application/device/set-mode.ts`
- Create: `v2/services/phone/src/application/use-cases/sync-thread.use-case.ts`
- Create: `v2/services/phone/src/application/use-cases/request-message-acceptance.use-case.ts`
- Create: `v2/services/phone/src/application/use-cases/accept-message-request-job.use-case.ts`
- Test: `v2/services/phone/src/application/device/set-mode.spec.ts`, `v2/services/phone/src/application/use-cases/sync-thread.use-case.spec.ts`, `v2/services/phone/src/application/use-cases/request-message-acceptance.use-case.spec.ts`, `v2/services/phone/src/application/use-cases/accept-message-request-job.use-case.spec.ts`

**Interfaces:**
- Consumes: `AppWatch.{publishAppState, reloggedIn}` (Task 29); `settleIntent` (Task 21); `failed` (Task 9); `enqueueReconcile` (Task 23); `ReconcileThread`'s job shape and `createFlowIo` (Tasks 19, 25); `DeviceLease` (Task 13); `UiBackendManager` (Task 20); `IngestObservations` (Task 18); `toObservedInputs` (Task 21); `DeviceView`, `AppAccountView`, `RpcRequest`, `RpcResponse`, `Actor`, `AppError` from `@jeeta/contracts`; `JobResult` (`@jeeta/persistence`).
- Produces: `interface ViewSource { device(id: string): Promise<DeviceView | null>; account(id: string): Promise<AppAccountView | null> }`; `class SetMode { constructor(d: { core: Pick<PhoneCore, 'tenantId' | 'clock' | 'uow' | 'events' | 'audit' | 'ids' | 'accounts' | 'devices' | 'intents' | 'observations'>; watch: Pick<AppWatch, 'publishAppState' | 'reloggedIn'>; riskGate: RiskGatePort; views: ViewSource }); execute(req: RpcRequest<'v2.phone.cmd.set-mode'>, ctx: { actor: Actor; correlationId: string }): Promise<Result<RpcResponse<'v2.phone.cmd.set-mode'>, AppError>> }`; `class SyncThread { execute(req: RpcRequest<'v2.phone.cmd.sync-thread'>): Promise<Result<RpcResponse<'v2.phone.cmd.sync-thread'>, AppError>> }` (`application/use-cases/sync-thread.use-case.ts`); `class RequestMessageAcceptance { execute(req: RpcRequest<'v2.phone.cmd.accept-message-request'>, ctx: { actor: Actor }): Promise<Result<RpcResponse<'v2.phone.cmd.accept-message-request'>, AppError>> }` (`application/use-cases/request-message-acceptance.use-case.ts`; both with `constructor(d: { core: Pick<PhoneCore, 'tenantId' | 'clock' | 'jobs' | 'accounts' | 'devices' | 'threads'>; riskGate: RiskGatePort })`); `class AcceptMessageRequestJob { constructor(d: { core: Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'audit' | 'accounts' | 'threads' | 'journal'>; flows: AppFlowRegistry; lease: DeviceLease; ui: UiBackendManager; adb: AdbPort; ingest: IngestObservations; riskGate: RiskGatePort; device: () => ActiveDevice | null; timeZone: () => string; stepTimeoutMs: number; callTimeoutMs: number }); execute(job: { id: string; payload: { appAccountId: string; threadId: string; requestedBy: string } }): Promise<JobResult> }` (`application/use-cases/accept-message-request-job.use-case.ts`). One use case per file (D293, spec §6.1 "her kullanım senaryosu tek dosya"), under `application/use-cases/` (contracts §9.3).

Spec §7.5 "Kısıtlama ekranı" (lifted only by the operator's reasoned `set-mode`, never by itself), §7.8 ("duraklat bir
durdurmadır": pausing drops what is queued and says so; turning the phone loose needs a confirmation), "Karşı tarafın
kimliği" (a message request is a separate screen; accepting it needs the operator, `accept-message-request`);
contracts §6.5(c) errors of these subjects, D184, D185, D186. `set-mode` on a device: `AUTO` needs `confirm` and the
risk acceptance; `PAUSED` settles every queued intent of the device `FAILED{false, ACCOUNT_PAUSED}` [`DEVICE_PAUSED`]
and returns how many. On an app account: lifting a halt needs a reason and `haltMinUntil` passed; a lifted `LOGGED_OUT`
halt means the owner logged in again, so the backlog rule restarts (Task 29 `reloggedIn`). Each change is audited and
published (`app-state-changed{MODE|HALT_LIFTED}`). `sync-thread` and `accept-message-request` only enqueue jobs (dedup
`reconcile:<threadId>` / `accept:<threadId>`); the acceptance job opens the chat under `RECONCILE`, taps the driver's
accept control only on a `MESSAGE_REQUEST` screen, records `messageRequestAcceptedAt` (audit `MESSAGE_REQUEST_ACCEPTED`) and
reads the chat (the request's messages then reach the conversation as ordinary turns).

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/application/device/set-mode.spec.ts`:

```ts
// v2/services/phone/src/application/device/set-mode.spec.ts — synthetic data only (spec §10.6).
import type { Actor } from '@jeeta/contracts';
import { memoryWorld } from '../../../test/support/memory-world';
import { accountRow, deviceRow, intentRow, rid, T } from '../../../test/support/rows';
import type { AppAccountRecord } from '../ports/app-account.repository.port';
import { SetMode } from './set-mode';

const OP: Actor = { kind: 'operator', id: '01900000-0000-7000-8000-0000000000aa', stepUpAt: 1_790_935_000 };
async function world(accepted = true) {
  const w = memoryWorld();
  const d = deviceRow();
  await w.devices.insertSeen(null as never, d);
  const account = accountRow(d.id);
  w.accounts.rows.push(account);
  const published: string[][] = [];
  const relogged: string[] = [];
  const setMode = new SetMode({
    core: w, riskGate: { accepted: () => accepted, lastReadAgeMs: () => 0 }, views: { device: () => Promise.resolve(null), account: () => Promise.resolve(null) },
    watch: { publishAppState: (_a: AppAccountRecord, changes) => { published.push(changes); return Promise.resolve(); }, reloggedIn: (a) => { relogged.push(a.id); return Promise.resolve(); } },
  });
  return { w, d, account, setMode, published, relogged };
}
const ctx = { actor: OP, correlationId: rid() };

describe('SetMode (spec §7.5, §7.8; D184, D185)', () => {
  it('a device goes AUTO only with a confirmation and the risk acceptance; PAUSED drops the queue and counts it', async () => {
    const s = await world();
    expect(await s.setMode.execute({ target: { kind: 'device', deviceId: s.d.id, mode: 'AUTO' }, confirm: false, reason: null }, ctx)).toMatchObject({ ok: false, error: { code: 'PHONE_CONFIRMATION_REQUIRED' } });
    expect(await (await world(false)).setMode.execute({ target: { kind: 'device', deviceId: s.d.id, mode: 'AUTO' }, confirm: true, reason: null }, ctx)).toMatchObject({ ok: false });
    expect(await s.setMode.execute({ target: { kind: 'device', deviceId: s.d.id, mode: 'AUTO' }, confirm: true, reason: null }, ctx)).toMatchObject({ ok: true, value: { droppedIntents: 0 } });
    for (let i = 0; i < 2; i++) await s.w.intents.insert(null as never, intentRow({ appAccountId: s.account.id }));
    expect(await s.setMode.execute({ target: { kind: 'device', deviceId: s.d.id, mode: 'PAUSED' }, confirm: false, reason: null }, ctx)).toMatchObject({ ok: true, value: { droppedIntents: 2, haltLifted: false } });
    expect(s.w.intents.rows.map((i) => [i.outcomeCode, i.detail])).toEqual([['ACCOUNT_PAUSED', 'DEVICE_PAUSED'], ['ACCOUNT_PAUSED', 'DEVICE_PAUSED']]);
    expect((await s.w.devices.get(T, s.d.id))?.mode).toBe('PAUSED');
  });

  it('a halt is lifted only with a reason after its 24 h; a lifted logout restarts the backlog rule', async () => {
    const s = await world();
    const at = s.w.clock.wallNow();
    Object.assign(s.account, { mode: 'HUMAN_ONLY', haltedAt: at, haltReason: 'LOGGED_OUT', haltMinUntil: new Date(at.getTime() + 86_400_000) });
    const lift = { target: { kind: 'app-account' as const, appAccountId: s.account.id, mode: 'AUTO' as const }, confirm: true };
    expect(await s.setMode.execute({ ...lift, reason: null }, ctx)).toMatchObject({ ok: false, error: { code: 'PHONE_REASON_REQUIRED' } });
    expect(await s.setMode.execute({ ...lift, reason: 'telefondan yeniden giriş yapıldı' }, ctx)).toMatchObject({ ok: false, error: { code: 'PHONE_HALT_MIN_NOT_ELAPSED' } });
    await s.w.clock.advance(86_400_000);
    expect(await s.setMode.execute({ ...lift, reason: 'telefondan yeniden giriş yapıldı' }, ctx)).toMatchObject({ ok: true, value: { haltLifted: true } });
    expect((await s.w.accounts.get(T, s.account.id))?.haltedAt).toBeNull();
    expect(s.relogged).toEqual([s.account.id]);
    expect(s.published.at(-1)).toEqual(['MODE', 'HALT_LIFTED']);
    expect(s.w.audit.entries().map((a) => a.action)).toEqual(expect.arrayContaining(['HALT_LIFTED', 'MODE_CHANGED']));
  });
});
```

`v2/services/phone/src/application/use-cases/sync-thread.use-case.spec.ts`:

```ts
// v2/services/phone/src/application/use-cases/sync-thread.use-case.spec.ts — synthetic data only (spec §10.6).
import { flowRig } from '../../../test/support/flow-rig';
import { SyncThread } from './sync-thread.use-case';

describe('SyncThread (v2.phone.cmd.sync-thread; spec §7.5, §7.8)', () => {
  it('enqueues one OPERATOR reconciliation per thread; unknown thread and closed gate are refused', async () => {
    const rig = await flowRig();
    const sync = new SyncThread({ core: rig.core, riskGate: { accepted: () => true, lastReadAgeMs: () => 0 } });
    expect(await sync.execute({ appAccountId: rig.account.id, threadId: rig.thread.id })).toMatchObject({ ok: true, value: { deduplicated: false } });
    expect(await sync.execute({ appAccountId: rig.account.id, threadId: rig.thread.id })).toMatchObject({ ok: true, value: { deduplicated: true } });
    expect(rig.w.jobs.pending('phone.reconcile-thread').map((j) => j.payload['trigger'])).toEqual(['OPERATOR']);
    expect(await sync.execute({ appAccountId: rig.account.id, threadId: '01900000-0000-7000-8000-0000000000ee' })).toMatchObject({ ok: false, error: { code: 'PHONE_THREAD_NOT_FOUND' } });
    const closed = new SyncThread({ core: rig.core, riskGate: { accepted: () => false, lastReadAgeMs: () => 0 } });
    expect(await closed.execute({ appAccountId: rig.account.id, threadId: null })).toMatchObject({ ok: false, error: { code: 'PHONE_RISK_NOT_ACCEPTED' } });
  });
});
```

`v2/services/phone/src/application/use-cases/request-message-acceptance.use-case.spec.ts`:

```ts
// v2/services/phone/src/application/use-cases/request-message-acceptance.use-case.spec.ts — synthetic data only (spec §10.6).
import { flowRig } from '../../../test/support/flow-rig';
import { T } from '../../../test/support/rows';
import { RequestMessageAcceptance } from './request-message-acceptance.use-case';

describe('RequestMessageAcceptance (v2.phone.cmd.accept-message-request; spec §7.5 "Karşı tarafın kimliği")', () => {
  it('needs a pending message request and enqueues one acceptance job per thread', async () => {
    const rig = await flowRig();
    const op = { actor: { kind: 'operator' as const, id: 'op', stepUpAt: 0 } };
    const ask = new RequestMessageAcceptance({ core: rig.core, riskGate: { accepted: () => true, lastReadAgeMs: () => 0 } });
    expect(await ask.execute({ appAccountId: rig.account.id, threadId: rig.thread.id }, op)).toMatchObject({ ok: false, error: { code: 'PHONE_NOT_MESSAGE_REQUEST' } });
    await rig.w.threads.update(null as never, T, rig.thread.id, { isMessageRequest: true });
    expect(await ask.execute({ appAccountId: rig.account.id, threadId: rig.thread.id }, op)).toMatchObject({ ok: true, value: { deduplicated: false } });
    expect(await ask.execute({ appAccountId: rig.account.id, threadId: rig.thread.id }, op)).toMatchObject({ ok: true, value: { deduplicated: true } });
    expect(rig.w.jobs.pending('phone.accept-message-request').map((j) => j.payload['requestedBy'])).toEqual(['op']);
  });
});
```

`v2/services/phone/src/application/use-cases/accept-message-request-job.use-case.spec.ts`:

```ts
// v2/services/phone/src/application/use-cases/accept-message-request-job.use-case.spec.ts — synthetic data only (spec §10.6).
import { flowRig } from '../../../test/support/flow-rig';
import { T } from '../../../test/support/rows';
import { createFlowRegistry } from '../../composition/flows';
import { AcceptMessageRequestJob } from './accept-message-request-job.use-case';

describe('AcceptMessageRequestJob (job phone.accept-message-request; spec §7.5)', () => {
  it('taps accept only on the request screen: elsewhere nothing is tapped and the job ends without acceptance', async () => {
    const rig = await flowRig();
    await rig.w.threads.update(null as never, T, rig.thread.id, { isMessageRequest: true });
    const job = new AcceptMessageRequestJob({
      core: rig.core, flows: createFlowRegistry([{ accountPackage: 'com.whatsapp.w4b', flow: rig.flow }]), lease: rig.lease, ui: rig.ui, adb: rig.sim.adb, ingest: rig.ingest,
      riskGate: { accepted: () => true, lastReadAgeMs: () => 0 }, device: () => ({ id: rig.device.id, serial: rig.sim.serial, ready: true }), timeZone: () => rig.sim.timeZone,
      stepTimeoutMs: 200, callTimeoutMs: 1_000,
    });
    // the fixture chat is not a request screen: nothing is tapped, the job ends without acceptance
    expect(await job.execute({ id: 'j1', payload: { appAccountId: rig.account.id, threadId: rig.thread.id, requestedBy: 'op' } })).toEqual({ kind: 'done' });
    expect((await rig.w.threads.get(T, rig.thread.id))?.messageRequestAcceptedAt).toBeNull();
    expect(rig.w.journal.rows.map((j) => [j.step, j.status, j.code])).toContainEqual(['ACCEPT_MESSAGE_REQUEST', 'SKIPPED', 'NOT_A_REQUEST_SCREEN']);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/device/set-mode src/application/use-cases/sync-thread src/application/use-cases/request-message-acceptance src/application/use-cases/accept-message-request-job`
Expected: FAIL with `Cannot find module './set-mode'`, `Cannot find module './sync-thread.use-case'`, `Cannot find module './request-message-acceptance.use-case'` and `Cannot find module './accept-message-request-job.use-case'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/device/set-mode.ts`:

```ts
// v2/services/phone/src/application/device/set-mode.ts — v2.phone.cmd.set-mode (operator, step-up; spec §7.5, §7.8;
// contracts §6.5(c); D184, D185).
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { Actor, AppAccountView, AppError, DeviceView, RpcRequest, RpcResponse } from '@jeeta/contracts';
import { failed } from '../../domain/intents/send-status';
import type { AppWatch } from '../apps/app-watch';
import { audit, type PhoneCore } from '../core';
import { settleIntent } from '../intents/settle';
import type { RiskGatePort } from '../ports/risk-gate.port';

export interface ViewSource { device(id: string): Promise<DeviceView | null>; account(id: string): Promise<AppAccountView | null> }
type SetModeCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'uow' | 'events' | 'audit' | 'ids' | 'accounts' | 'devices' | 'intents' | 'observations'>;

export class SetMode {
  constructor(private readonly d: { core: SetModeCore; watch: Pick<AppWatch, 'publishAppState' | 'reloggedIn'>; riskGate: RiskGatePort; views: ViewSource }) {}

  async execute(req: RpcRequest<'v2.phone.cmd.set-mode'>, ctx: { actor: Actor; correlationId: string }): Promise<Result<RpcResponse<'v2.phone.cmd.set-mode'>, AppError>> {
    const c = this.d.core;
    const t = c.tenantId;
    const now = c.clock.wallNow();
    const target = req.target;
    if (target.kind === 'device') {
      const device = await c.devices.get(t, target.deviceId);
      if (device === null) return err(domainError('PHONE_DEVICE_NOT_FOUND', 'no such device'));
      if (target.mode === 'AUTO' && !req.confirm) return err(domainError('PHONE_CONFIRMATION_REQUIRED', 'turning the phone loose needs a confirmation (spec §7.8)'));
      if (target.mode === 'AUTO' && this.d.riskGate.accepted() !== true) return err(domainError('PHONE_RISK_NOT_ACCEPTED', 'the Meta risk acceptance is not recorded'));
      await c.uow.run(async (tx) => {
        if (await c.devices.setMode(tx, t, device.id, target.mode, ctx.actor.id, now)) {
          await c.audit.append(tx, audit(c, { actor: ctx.actor, action: 'MODE_CHANGED', targetKind: 'device', targetId: device.id, correlationId: ctx.correlationId, detail: { mode: target.mode } }));
        }
      });
      let dropped = 0;
      if (target.mode === 'PAUSED') {
        const ids = (await c.accounts.listLive(t)).filter((a) => a.deviceId === device.id).map((a) => a.id);
        for (let i = 0; i < 1_000; i++) {
          const next = await c.intents.nextQueued(t, ids);
          if (next === null) break;
          const out = await c.uow.run((tx) => settleIntent(c, tx, next, failed('ACCOUNT_PAUSED', 'DEVICE_PAUSED'), { from: ['QUEUED'], causationId: null, actor: ctx.actor }));
          if (out.kind === 'ran' && out.value) dropped++;
        }
      }
      return ok({ device: await this.d.views.device(device.id), appAccount: null, droppedIntents: dropped, haltLifted: false });
    }

    const account = await c.accounts.get(t, target.appAccountId);
    if (account === null || account.removedAt !== null) return err(domainError('PHONE_APP_ACCOUNT_NOT_FOUND', 'no live app account with this id'));
    let haltLifted = false;
    if (account.haltedAt !== null) {
      if (req.reason === null) return err(domainError('PHONE_REASON_REQUIRED', 'lifting a halt needs a written reason (spec §7.5)'));
      if (account.haltMinUntil !== null && account.haltMinUntil.getTime() > now.getTime()) return err(domainError('PHONE_HALT_MIN_NOT_ELAPSED', 'a halt lasts at least 24 hours', { details: { haltMinUntil: account.haltMinUntil.toISOString() } }));
      const lifted = await c.uow.run(async (tx) => {
        const done = await c.accounts.liftHalt(tx, t, account.id, now);
        if (done) await c.audit.append(tx, audit(c, { actor: ctx.actor, action: 'HALT_LIFTED', targetKind: 'app_account', targetId: account.id, correlationId: ctx.correlationId, detail: { haltReason: account.haltReason, reasonLength: req.reason?.length ?? 0 } }));
        return done;
      });
      haltLifted = lifted.kind === 'ran' && lifted.value;
      if (haltLifted && account.haltReason === 'LOGGED_OUT') await this.d.watch.reloggedIn(account);
    }
    const changed = await c.uow.run(async (tx) => {
      const done = target.mode !== account.mode && await c.accounts.setMode(tx, t, account.id, target.mode, 'OPERATOR', now);
      if (done) await c.audit.append(tx, audit(c, { actor: ctx.actor, action: 'MODE_CHANGED', targetKind: 'app_account', targetId: account.id, correlationId: ctx.correlationId, detail: { mode: target.mode } }));
      return done;
    });
    const changes: Array<'MODE' | 'HALT_LIFTED'> = ['MODE', ...(haltLifted ? ['HALT_LIFTED' as const] : [])];
    if ((changed.kind === 'ran' && changed.value) || haltLifted) await this.d.watch.publishAppState((await c.accounts.get(t, account.id)) ?? account, changes, null);
    return ok({ device: null, appAccount: await this.d.views.account(account.id), droppedIntents: 0, haltLifted });
  }
}
```

`v2/services/phone/src/application/use-cases/sync-thread.use-case.ts`:

```ts
// v2/services/phone/src/application/use-cases/sync-thread.use-case.ts — v2.phone.cmd.sync-thread (operator; contracts
// §6.5(c)): enqueues one phone.reconcile-thread job (dedup reconcile:<threadId> / reconcile:list:<appAccountId>).
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import type { PhoneCore } from '../core';
import type { RiskGatePort } from '../ports/risk-gate.port';

type SyncCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'jobs' | 'accounts' | 'devices' | 'threads'>;

export class SyncThread {
  constructor(private readonly d: { core: SyncCore; riskGate: RiskGatePort }) {}

  async execute(req: RpcRequest<'v2.phone.cmd.sync-thread'>): Promise<Result<RpcResponse<'v2.phone.cmd.sync-thread'>, AppError>> {
    const c = this.d.core;
    if (this.d.riskGate.accepted() !== true) return err(domainError('PHONE_RISK_NOT_ACCEPTED', 'the Meta risk acceptance is not recorded'));
    const account = await c.accounts.get(c.tenantId, req.appAccountId);
    if (account === null || account.removedAt !== null) return err(domainError('PHONE_APP_ACCOUNT_NOT_FOUND', 'no live app account with this id'));
    const device = await c.devices.get(c.tenantId, account.deviceId);
    if (device === null || device.mode !== 'AUTO') return err(domainError('PHONE_DEVICE_PAUSED', 'the device is paused'));
    if (req.threadId !== null) {
      const thread = await c.threads.get(c.tenantId, req.threadId);
      if (thread === null || thread.appAccountId !== req.appAccountId) return err(domainError('PHONE_THREAD_NOT_FOUND', 'no such thread on this account'));
    }
    const job = await c.jobs.enqueue(null, {
      tenantId: c.tenantId, kind: 'phone.reconcile-thread', runAt: c.clock.wallNow(), payload: { appAccountId: req.appAccountId, threadId: req.threadId, trigger: 'OPERATOR' },
      dedupKey: req.threadId === null ? `reconcile:list:${req.appAccountId}` : `reconcile:${req.threadId}`,
    });
    return ok({ jobId: job.id, deduplicated: job.deduplicated });
  }
}
```

`v2/services/phone/src/application/use-cases/request-message-acceptance.use-case.ts`:

```ts
// v2/services/phone/src/application/use-cases/request-message-acceptance.use-case.ts — v2.phone.cmd.accept-message-request
// (operator; contracts §6.5(c)): only enqueues the job phone.accept-message-request (dedup accept:<threadId>).
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { Actor, AppError, RpcRequest, RpcResponse } from '@jeeta/contracts';
import type { PhoneCore } from '../core';
import type { RiskGatePort } from '../ports/risk-gate.port';

type RequestCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'jobs' | 'accounts' | 'devices' | 'threads'>;

export class RequestMessageAcceptance {
  constructor(private readonly d: { core: RequestCore; riskGate: RiskGatePort }) {}

  async execute(req: RpcRequest<'v2.phone.cmd.accept-message-request'>, ctx: { actor: Actor }): Promise<Result<RpcResponse<'v2.phone.cmd.accept-message-request'>, AppError>> {
    const c = this.d.core;
    if (this.d.riskGate.accepted() !== true) return err(domainError('PHONE_RISK_NOT_ACCEPTED', 'the Meta risk acceptance is not recorded'));
    const thread = await c.threads.get(c.tenantId, req.threadId);
    if (thread === null || thread.appAccountId !== req.appAccountId) return err(domainError('PHONE_THREAD_NOT_FOUND', 'no such thread on this account'));
    if (!thread.isMessageRequest || thread.messageRequestAcceptedAt !== null) return err(domainError('PHONE_NOT_MESSAGE_REQUEST', 'the thread is not a pending message request'));
    const job = await c.jobs.enqueue(null, {
      tenantId: c.tenantId, kind: 'phone.accept-message-request', runAt: c.clock.wallNow(),
      payload: { appAccountId: req.appAccountId, threadId: req.threadId, requestedBy: ctx.actor.id }, dedupKey: `accept:${req.threadId}`,
    });
    return ok({ jobId: job.id, deduplicated: job.deduplicated });
  }
}
```

`v2/services/phone/src/application/use-cases/accept-message-request-job.use-case.ts`:

```ts
// v2/services/phone/src/application/use-cases/accept-message-request-job.use-case.ts — the job phone.accept-message-request
// (contracts §6.5(b)): opens the chat under RECONCILE and taps the driver's accept control only on a MESSAGE_REQUEST screen.
import type { AdbPort } from '@jeeta/contracts';
import type { JobResult } from '@jeeta/persistence';
import { audit, type PhoneCore } from '../core';
import { createFlowIo } from '../flows/flow-io';
import { toObservedInputs } from '../flows/flow-runner';
import type { DeviceLease } from '../lease/device-lease';
import type { IngestObservations } from '../observations/ingest-observations';
import type { ActiveDevice } from '../observations/notification-reader';
import type { AppFlowRegistry } from '../ports/app-flow-registry.port';
import type { RiskGatePort } from '../ports/risk-gate.port';
import type { UiBackendManager } from '../ui/ui-backend-manager';

export class AcceptMessageRequestJob {
  constructor(private readonly d: {
    core: Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'audit' | 'accounts' | 'threads' | 'journal'>; flows: AppFlowRegistry; lease: DeviceLease;
    ui: UiBackendManager; adb: AdbPort; ingest: IngestObservations; riskGate: RiskGatePort; device: () => ActiveDevice | null; timeZone: () => string;
    stepTimeoutMs: number; callTimeoutMs: number;
  }) {}

  async execute(job: { id: string; payload: { appAccountId: string; threadId: string; requestedBy: string } }): Promise<JobResult> {
    const c = this.d.core;
    const t = c.tenantId;
    if (this.d.riskGate.accepted() !== true) return { kind: 'done' };
    const device = this.d.device();
    if (device === null || !device.ready) return { kind: 'retry', error: 'DEVICE_NOT_READY', delayMs: 30_000 };
    const account = await c.accounts.get(t, job.payload.appAccountId);
    const thread = await c.threads.get(t, job.payload.threadId);
    const flow = account === null ? null : this.d.flows.get(account.packageName);
    if (account === null || thread === null || flow === null) return { kind: 'done' };
    const grant = this.d.lease.tryAcquire({ holder: 'RECONCILE', jobId: job.id });
    if (grant === null) return { kind: 'retry', error: 'LEASE_BUSY', delayMs: 5_000 };
    const journal = (status: 'OK' | 'FAILED' | 'SKIPPED', code: string | null): Promise<void> => c.journal.append(null, {
      id: c.ids.next(), tenantId: t, deviceId: device.id, intentId: null, jobId: job.id, leaseHolder: 'RECONCILE', leaseToken: grant.token, seq: 1,
      step: 'ACCEPT_MESSAGE_REQUEST', status, code, backend: this.d.ui.state() === 'raw-adb' ? 'raw-adb' : 'appium', durationMs: null, evidenceId: null,
      actorKind: 'operator', actorId: job.payload.requestedBy, at: c.clock.wallNow(),
    });
    try {
      const ui = await this.d.ui.ensure(device.serial, grant);
      if (!ui.ok) return { kind: 'retry', error: ui.error.code, delayMs: 30_000 };
      const io = createFlowIo({ serial: device.serial, guard: grant, adb: this.d.adb, ui: () => this.d.ui.current(), stepTimeoutMs: this.d.stepTimeoutMs, callTimeoutMs: this.d.callTimeoutMs, data: flow.data });
      const identity = thread.identityKind !== null && thread.identityValue !== null ? { kind: thread.identityKind, value: thread.identityValue } : null;
      const opened = await flow.openForRead(io, { conversationKey: thread.conversationKey, identity, title: thread.lastTitle });
      const screen = opened.ok ? await io.screen(flow.data) : null;
      if (screen === null || !screen.ok || screen.value.screenClass !== 'MESSAGE_REQUEST') { await journal('SKIPPED', 'NOT_A_REQUEST_SCREEN'); return { kind: 'done' }; }
      const accepted = await flow.acceptMessageRequest(io);
      if (!accepted.ok) { await journal('FAILED', accepted.error.code); return { kind: 'retry', error: accepted.error.code, delayMs: 60_000 }; }
      const now = c.clock.wallNow();
      await c.uow.run(async (tx) => {
        await c.threads.update(tx, t, thread.id, { isMessageRequest: false, messageRequestAcceptedAt: now });
        await c.audit.append(tx, audit(c, { actor: { kind: 'operator', id: job.payload.requestedBy, stepUpAt: 0 }, action: 'MESSAGE_REQUEST_ACCEPTED', targetKind: 'thread', targetId: thread.id, correlationId: null, detail: null }));
      });
      await journal('OK', null);
      const src = await io.ui().pageSource();
      const q = src.ok ? flow.parseThread(src.value) : null;
      if (q !== null) {
        await this.d.ingest.execute({
          account, source: 'THREAD_READ', backlogBefore: null, timeZone: this.d.timeZone(), messages: toObservedInputs(q),
          key: { conversationKey: thread.conversationKey, keySource: thread.keySource, identity: q.identity ?? identity, title: q.title, isGroup: q.isGroup, isMessageRequest: false },
        });
      }
      await io.key('KEYCODE_HOME');
      return { kind: 'done' };
    } finally {
      grant.release();
    }
  }
}
```

The audit actor of the acceptance is the operator who asked (`requestedBy` from the job payload; the step-up time is not
carried into the job, so `stepUpAt` is recorded as `0` there — the command's own audit row, written by the handler of
Task 35, carries the checked value).

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/device/set-mode src/application/use-cases/sync-thread src/application/use-cases/request-message-acceptance src/application/use-cases/accept-message-request-job && pnpm exec tsc -b services/phone`
Expected: `Tests: 5 passed, 5 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/device/set-mode.ts v2/services/phone/src/application/device/set-mode.spec.ts \
  v2/services/phone/src/application/use-cases/sync-thread.use-case.ts v2/services/phone/src/application/use-cases/sync-thread.use-case.spec.ts \
  v2/services/phone/src/application/use-cases/request-message-acceptance.use-case.ts v2/services/phone/src/application/use-cases/request-message-acceptance.use-case.spec.ts \
  v2/services/phone/src/application/use-cases/accept-message-request-job.use-case.ts v2/services/phone/src/application/use-cases/accept-message-request-job.use-case.spec.ts \
  && git commit -m "feat(v2-phone): add set-mode, sync-thread and accept-message-request with the 24-hour halt rule"
```

### Task 33: `device-recover` (the L1 rungs) and the K2 functional read

**Files:**
- Create: `v2/services/phone/src/application/use-cases/device-recover.use-case.ts`
- Create: `v2/services/phone/src/application/use-cases/recover-device-job.use-case.ts`
- Create: `v2/services/phone/src/application/device/functional-read.ts`
- Test: `v2/services/phone/src/application/use-cases/device-recover.use-case.spec.ts`, `v2/services/phone/src/application/use-cases/recover-device-job.use-case.spec.ts`, `v2/services/phone/src/application/device/functional-read.spec.ts`

**Interfaces:**
- Consumes: `DeviceLease` (Task 13); `UiBackendManager`, `UIAUTOMATOR2_PACKAGES` (Task 20); `classifyScreen` (Task 8); `EMPTY_DRIVER` (Task 30); `AppWatch.{securityDialog, clearSecurityDialog}` (Task 29); `HostUnits` (plan 05, `application/ports/host-units.port.ts`); `JournalRepository.countSince` (Task 10); `PHONE_LIMITS`, `RECOVERY_RUNGS`, `RecoveryRung`, `DeviceState`, `RpcRequest`, `RpcResponse`, `AppError`, `Actor`, `AdbPort`, `UiDriver` from `@jeeta/contracts`; `thermalAtLeast` (plan 05 `domain/device/thermal.ts`); `JobResult` (`@jeeta/persistence`).
- Produces: `PLAN11_RUNGS: readonly RecoveryRung[]` (`RECONNECT_ADB`, `WAKE_SCREEN`, `RESTART_APP`, `RESTART_UI_AUTOMATION`, `RESTART_APPIUM_SERVER`); `interface DeviceVitals { state: DeviceState; batteryPct: number | null; thermal: PhoneThermalStatus | null }`; `class DeviceRecover { constructor(d: { core: Pick<PhoneCore, 'tenantId' | 'clock' | 'jobs' | 'journal' | 'devices' | 'accounts'>; riskGate: RiskGatePort; vitals: (deviceId: string) => DeviceVitals | null }); execute(req: RpcRequest<'v2.phone.cmd.device-recover'>, ctx: { actor: Actor }): Promise<Result<RpcResponse<'v2.phone.cmd.device-recover'>, AppError>> }` (with `PLAN11_RUNGS` and `DeviceVitals`, in `application/use-cases/device-recover.use-case.ts`); `class RecoverDeviceJob { constructor(d: { core: Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'audit' | 'journal' | 'devices' | 'accounts'>; lease: DeviceLease; ui: UiBackendManager; appium: Pick<UiDriver, 'endSession'>; adb: AdbPort; units: HostUnits; flows: AppFlowRegistry; device: () => ActiveDevice | null; callTimeoutMs: number }); execute(job: { id: string; payload: { deviceId: string; rung: RecoveryRung; appAccountId: string | null; reason: string; requestedBy: string } }): Promise<JobResult> }` (`application/use-cases/recover-device-job.use-case.ts`); `class FunctionalRead { constructor(d: { lease: DeviceLease; ui: UiBackendManager; flows: AppFlowRegistry; watch: Pick<AppWatch, 'securityDialog' | 'clearSecurityDialog'>; device: () => ActiveDevice | null; clock: Clock }); noteRead(): void; tick(): Promise<void>; metrics(): { state: 'up' | 'down' | 'unknown'; lastScreenReadAgeMs: number | null } }` (`application/device/functional-read.ts`). The command and the job are two use cases, one file each (D293, spec §6.1; contracts §9.3).

Spec §9.5 L1 (the monitor asks; best effort; never the only rung) and "Her otomatik kurtarma adımı günlüğe yazılır ve hız
sınırlıdır (aynı adım saatte en çok 3 kez) … `unauthorized` cihaz durumu, termal uyarı ve ≤ %20 pil kurtarma denemeden
doğrudan insana gider"; contracts §6.5(c) `device-recover` errors, §6.5(e) "Self-healing", D201, D226, C11-8. Plan 11
runs five rungs; the four host-level rungs (`RESTART_ADB_SERVER`, `USB_REAUTHORIZE`, `USB_POWER_CYCLE`, `REBOOT_DEVICE`)
and the automatic ladder are plan 14's and answer `PHONE_RECOVERY_UNAVAILABLE {reason: 'LADDER_NOT_BUILT'}` until then.
The command only enqueues `phone.recover` (dedup `recover:<deviceId>:<rung>`); the job takes the `RECOVERY` lease (which
pre-empts lower holders at their next step boundary — a busy lease retries in 2 s), journals `RECOVERY_RUNG` with the
rung as code (which is what the 3-per-hour count reads) and audits `RECOVERY_RUN`. `RESTART_APP` touches a Meta app,
so it needs the risk acceptance and an app account.

The K2 functional read (spec §9.1 K2 "telefonda işlevsel gidiş-dönüş": any successful screen read in the last 60 s is
enough; when the lease is busy the check is `unknown`) runs every 60 s under `K2_CHECK` only when no flow or read noted a
successful screen read in the last `PHONE_LIMITS.functionalReadMaxAgeMs`; the same read clears a held security dialog
once the screen no longer shows one.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/use-cases/device-recover.use-case.spec.ts`:

```ts
// v2/services/phone/src/application/use-cases/device-recover.use-case.spec.ts — synthetic data only (spec §10.6).
import { flowRig } from '../../../test/support/flow-rig';
import { journalRow } from '../../../test/support/rows';
import { DeviceRecover, type DeviceVitals } from './device-recover.use-case';

const OP = { kind: 'operator' as const, id: 'op-1', stepUpAt: 0 };
describe('DeviceRecover (v2.phone.cmd.device-recover; spec §9.5; C11-8)', () => {
  it('refuses the host rungs until plan 14, a human-only state, and a fourth run of a rung within the hour', async () => {
    const rig = await flowRig();
    let vitals: DeviceVitals = { state: 'ready', batteryPct: 80, thermal: 'none' };
    const cmd = new DeviceRecover({ core: rig.core, riskGate: { accepted: () => true, lastReadAgeMs: () => 0 }, vitals: () => vitals });
    const req = (rung: 'WAKE_SCREEN' | 'REBOOT_DEVICE' | 'RESTART_APP') => ({ deviceId: rig.device.id, rung, appAccountId: null, reason: 'K2 read failing' });
    expect(await cmd.execute(req('REBOOT_DEVICE'), { actor: OP })).toMatchObject({ ok: false, error: { code: 'PHONE_RECOVERY_UNAVAILABLE', details: { reason: 'LADDER_NOT_BUILT' } } });
    expect(await cmd.execute(req('RESTART_APP'), { actor: OP })).toMatchObject({ ok: false, error: { code: 'PHONE_INVALID_INPUT' } });
    vitals = { state: 'unauthorized', batteryPct: 80, thermal: 'none' };
    expect(await cmd.execute(req('WAKE_SCREEN'), { actor: OP })).toMatchObject({ ok: false, error: { code: 'PHONE_RECOVERY_NOT_ALLOWED' } });
    vitals = { state: 'ready', batteryPct: 15, thermal: 'none' };
    expect(await cmd.execute(req('WAKE_SCREEN'), { actor: OP })).toMatchObject({ ok: false, error: { code: 'PHONE_RECOVERY_NOT_ALLOWED' } });
    vitals = { state: 'ready', batteryPct: 80, thermal: 'none' };
    for (let i = 0; i < 3; i++) await rig.w.journal.append(null, journalRow(rig.device.id, { step: 'RECOVERY_RUNG', code: 'WAKE_SCREEN', at: rig.w.clock.wallNow() }));
    expect(await cmd.execute(req('WAKE_SCREEN'), { actor: OP })).toMatchObject({ ok: false, error: { code: 'PHONE_RECOVERY_RATE_LIMITED' } });
    await rig.w.clock.advance(3_600_001);
    expect(await cmd.execute(req('WAKE_SCREEN'), { actor: OP })).toMatchObject({ ok: true, value: { deduplicated: false } });
    expect(rig.w.jobs.pending('phone.recover').map((j) => j.dedupKey)).toEqual([`recover:${rig.device.id}:WAKE_SCREEN`]);
  });
});
```

`v2/services/phone/src/application/use-cases/recover-device-job.use-case.spec.ts`:

```ts
// v2/services/phone/src/application/use-cases/recover-device-job.use-case.spec.ts — synthetic data only (spec §10.6).
import { FakeHostUnits } from '../../../test/fakes/fake-host.fake';
import { flowRig } from '../../../test/support/flow-rig';
import { createFlowRegistry } from '../../composition/flows';
import { RecoverDeviceJob } from './recover-device-job.use-case';

describe('RecoverDeviceJob (job phone.recover; spec §9.5 L1; C11-8)', () => {
  it('the job takes the RECOVERY lease, runs the rung, journals and audits it', async () => {
    const rig = await flowRig();
    const units = new FakeHostUnits();
    const job = new RecoverDeviceJob({
      core: rig.core, lease: rig.lease, ui: rig.ui, appium: rig.sim.appium, adb: rig.sim.adb, units, flows: createFlowRegistry([{ accountPackage: 'com.whatsapp.w4b', flow: rig.flow }]),
      device: () => ({ id: rig.device.id, serial: rig.sim.serial, ready: true }), callTimeoutMs: 500,
    });
    rig.sim.awake = false;
    const payload = { deviceId: rig.device.id, rung: 'WAKE_SCREEN' as const, appAccountId: null, reason: 'screen off with queued intents', requestedBy: 'monitor' };
    expect(await job.execute({ id: 'j1', payload })).toEqual({ kind: 'done' });
    expect(rig.sim.awake).toBe(true);
    expect(await job.execute({ id: 'j2', payload: { ...payload, rung: 'RESTART_APPIUM_SERVER' } })).toEqual({ kind: 'done' });
    expect(units.restarted).toEqual(['jeeta-appium']);
    expect(rig.w.journal.rows.filter((r) => r.step === 'RECOVERY_RUNG').map((r) => [r.leaseHolder, r.code, r.status])).toEqual([['RECOVERY', 'WAKE_SCREEN', 'OK'], ['RECOVERY', 'RESTART_APPIUM_SERVER', 'OK']]);
    expect(rig.w.audit.entries().filter((a) => a.action === 'RECOVERY_RUN')).toHaveLength(2);
    const held = rig.lease.tryAcquire({ holder: 'REPLY' });
    expect(await job.execute({ id: 'j3', payload })).toEqual({ kind: 'retry', error: 'LEASE_BUSY', delayMs: 2_000 });
    expect(held?.preemptRequested()).toBe(true);
  });
});
```

`v2/services/phone/src/application/device/functional-read.spec.ts`:

```ts
// v2/services/phone/src/application/device/functional-read.spec.ts — synthetic data only (spec §10.6).
import { flowRig } from '../../../test/support/flow-rig';
import { createFlowRegistry } from '../../composition/flows';
import { FunctionalRead } from './functional-read';

describe('FunctionalRead (check phone.ui-roundtrip; spec §9.1 K2)', () => {
  it('the functional read: skipped after a recent read, unknown on a busy lease, up after a K2 read', async () => {
    const rig = await flowRig();
    const security = { held: { deviceId: rig.device.id, dialogId: 'USB_DEBUG_OTHER_KEY' } as { deviceId: string; dialogId: string } | null };
    const read = new FunctionalRead({
      lease: rig.lease, ui: rig.ui, flows: createFlowRegistry([{ accountPackage: 'com.whatsapp.w4b', flow: rig.flow }]),
      watch: { securityDialog: () => security.held, clearSecurityDialog: () => { security.held = null; } },
      device: () => ({ id: rig.device.id, serial: rig.sim.serial, ready: true }), clock: rig.w.clock,
    });
    const held = rig.lease.tryAcquire({ holder: 'REPLY' });
    await read.tick();
    expect(read.metrics()).toEqual({ state: 'unknown', lastScreenReadAgeMs: null });
    held?.release();
    await read.tick();
    expect(read.metrics()).toEqual({ state: 'up', lastScreenReadAgeMs: 0 });
    expect(security.held).toBeNull();
    await rig.w.clock.advance(30_000);
    rig.sim.appiumDown = true;
    rig.sim.uia2Running = true;
    await read.tick();                                   // a read 30 s ago is enough: nothing runs
    expect(read.metrics()).toEqual({ state: 'up', lastScreenReadAgeMs: 30_000 });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/use-cases/device-recover src/application/use-cases/recover-device-job src/application/device/functional-read`
Expected: FAIL with `Cannot find module './device-recover.use-case'`, `Cannot find module './recover-device-job.use-case'` and `Cannot find module './functional-read'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/use-cases/device-recover.use-case.ts`:

```ts
// v2/services/phone/src/application/use-cases/device-recover.use-case.ts — v2.phone.cmd.device-recover (monitor, gateway):
// checks and enqueues the job phone.recover (spec §9.5 L1; contracts §6.5(c), §6.5(e) "Self-healing"; D201, D226; C11-8).
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import { PHONE_LIMITS, type Actor, type AppError, type DeviceState, type RecoveryRung, type RpcRequest, type RpcResponse } from '@jeeta/contracts';
import { thermalAtLeast, type PhoneThermalStatus } from '../../domain/device/thermal';
import type { PhoneCore } from '../core';
import type { RiskGatePort } from '../ports/risk-gate.port';

export const PLAN11_RUNGS: readonly RecoveryRung[] = ['RECONNECT_ADB', 'WAKE_SCREEN', 'RESTART_APP', 'RESTART_UI_AUTOMATION', 'RESTART_APPIUM_SERVER'];
export interface DeviceVitals { state: DeviceState; batteryPct: number | null; thermal: PhoneThermalStatus | null }
const HOUR_MS = 3_600_000;

export class DeviceRecover {
  constructor(private readonly d: { core: Pick<PhoneCore, 'tenantId' | 'clock' | 'jobs' | 'journal' | 'devices' | 'accounts'>; riskGate: RiskGatePort; vitals: (deviceId: string) => DeviceVitals | null }) {}

  async execute(req: RpcRequest<'v2.phone.cmd.device-recover'>, ctx: { actor: Actor }): Promise<Result<RpcResponse<'v2.phone.cmd.device-recover'>, AppError>> {
    const c = this.d.core;
    const t = c.tenantId;
    if ((await c.devices.get(t, req.deviceId)) === null) return err(domainError('PHONE_DEVICE_NOT_FOUND', 'no such device'));
    if (!PLAN11_RUNGS.includes(req.rung)) return err(domainError('PHONE_RECOVERY_UNAVAILABLE', `${req.rung} is part of the automatic ladder (plan 14)`, { details: { reason: 'LADDER_NOT_BUILT' } }));
    if (req.rung === 'RESTART_APP') {
      if (req.appAccountId === null || (await c.accounts.get(t, req.appAccountId)) === null) return err(domainError('PHONE_INVALID_INPUT', 'RESTART_APP needs an app account'));
      if (this.d.riskGate.accepted() !== true) return err(domainError('PHONE_RISK_NOT_ACCEPTED', 'restarting a Meta app needs the risk acceptance'));
    }
    const v = this.d.vitals(req.deviceId);
    if (v !== null && (v.state === 'unauthorized' || thermalAtLeast(v.thermal, PHONE_LIMITS.noRecoveryThermal) || (v.batteryPct !== null && v.batteryPct <= PHONE_LIMITS.noRecoveryBatteryPct))) {
      return err(domainError('PHONE_RECOVERY_NOT_ALLOWED', 'unauthorized, hot or nearly empty: a human must act (spec §9.5)'));
    }
    const now = c.clock.wallNow();
    if (await c.journal.countSince(t, req.deviceId, 'RECOVERY_RUNG', req.rung, new Date(now.getTime() - HOUR_MS)) >= PHONE_LIMITS.recoverySameRungPerHour) {
      return err(domainError('PHONE_RECOVERY_RATE_LIMITED', `${req.rung} ran 3 times in the last hour`));
    }
    const job = await c.jobs.enqueue(null, {
      tenantId: t, kind: 'phone.recover', runAt: now, dedupKey: `recover:${req.deviceId}:${req.rung}`,
      payload: { deviceId: req.deviceId, rung: req.rung, appAccountId: req.appAccountId, reason: req.reason, requestedBy: ctx.actor.kind === 'operator' ? 'gateway' : 'monitor' },
    });
    return ok({ jobId: job.id, deduplicated: job.deduplicated });
  }
}
```

`v2/services/phone/src/application/use-cases/recover-device-job.use-case.ts`:

```ts
// v2/services/phone/src/application/use-cases/recover-device-job.use-case.ts — the job phone.recover: one L1 rung under the
// RECOVERY lease, journaled and audited (spec §9.5 L1; contracts §6.5(e) "Self-healing"; D201, D226; C11-8).
import { PHONE_LIMITS, type AdbPort, type RecoveryRung, type UiDriver } from '@jeeta/contracts';
import type { JobResult } from '@jeeta/persistence';
import { audit, type PhoneCore } from '../core';
import type { DeviceLease } from '../lease/device-lease';
import type { ActiveDevice } from '../observations/notification-reader';
import type { AppFlowRegistry } from '../ports/app-flow-registry.port';
import type { HostUnits } from '../ports/host-units.port';
import { UIAUTOMATOR2_PACKAGES, type UiBackendManager } from '../ui/ui-backend-manager';

const HOUR_MS = 3_600_000;
const ANY_OUTPUT = /[\s\S]*/;

export class RecoverDeviceJob {
  constructor(private readonly d: {
    core: Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'audit' | 'journal' | 'devices' | 'accounts'>; lease: DeviceLease; ui: UiBackendManager;
    appium: Pick<UiDriver, 'endSession'>; adb: AdbPort; units: HostUnits; flows: AppFlowRegistry; device: () => ActiveDevice | null; callTimeoutMs: number;
  }) {}

  async execute(job: { id: string; payload: { deviceId: string; rung: RecoveryRung; appAccountId: string | null; reason: string; requestedBy: string } }): Promise<JobResult> {
    const c = this.d.core;
    const t = c.tenantId;
    const p = job.payload;
    const device = this.d.device();
    if (device === null || device.id !== p.deviceId) return { kind: 'done' };
    const since = new Date(c.clock.wallNow().getTime() - HOUR_MS);
    if (await c.journal.countSince(t, p.deviceId, 'RECOVERY_RUNG', p.rung, since) >= PHONE_LIMITS.recoverySameRungPerHour) return { kind: 'done' };
    const grant = this.d.lease.tryAcquire({ holder: 'RECOVERY', jobId: job.id });
    if (grant === null) return { kind: 'retry', error: 'LEASE_BUSY', delayMs: 2_000 };
    let status: 'OK' | 'FAILED' = 'OK';
    let code: string = p.rung;
    try {
      const run = async (args: string[], marker: string | RegExp): Promise<boolean> =>
        (await this.d.adb.execOut({ serial: device.serial, args, timeoutMs: this.d.callTimeoutMs, successMarker: marker }, grant)).ok;
      switch (p.rung) {
        case 'RECONNECT_ADB': status = (await this.d.adb.reconnect(device.serial, this.d.callTimeoutMs)).ok ? 'OK' : 'FAILED'; break;
        case 'WAKE_SCREEN': status = await run(['input', 'keyevent', 'KEYCODE_WAKEUP'], ANY_OUTPUT) ? 'OK' : 'FAILED'; break;
        case 'RESTART_APP': {
          const account = p.appAccountId === null ? null : await c.accounts.get(t, p.appAccountId);
          const pkg = account === null ? null : (this.d.flows.get(account.packageName)?.packageName ?? account.packageName);
          const stopped = pkg !== null && (await this.d.adb.forceStop(device.serial, pkg, grant)).ok;
          status = stopped && pkg !== null && await run(['am', 'start', '-W', '-a', 'android.intent.action.MAIN', '-c', 'android.intent.category.LAUNCHER', '-p', pkg], 'Status: ok') ? 'OK' : 'FAILED';
          break;
        }
        case 'RESTART_UI_AUTOMATION': {
          await this.d.appium.endSession();
          let all = true;
          for (const pkg of UIAUTOMATOR2_PACKAGES) all = (await this.d.adb.forceStop(device.serial, pkg, grant)).ok && all;
          status = all ? 'OK' : 'FAILED';
          break;
        }
        case 'RESTART_APPIUM_SERVER': {
          await this.d.appium.endSession();
          const r = await this.d.units.restart('jeeta-appium');
          status = r.ok ? 'OK' : 'FAILED';
          if (!r.ok) code = `${p.rung}:${r.error.code}`.slice(0, 80);
          break;
        }
        default: status = 'FAILED'; code = `${p.rung}:LADDER_NOT_BUILT`;
      }
    } finally {
      const now = c.clock.wallNow();
      await c.uow.run(async (tx) => {
        await c.journal.append(tx, {
          id: c.ids.next(), tenantId: t, deviceId: p.deviceId, intentId: null, jobId: job.id, leaseHolder: 'RECOVERY', leaseToken: grant.token, seq: 1,
          step: 'RECOVERY_RUNG', status, code, backend: null, durationMs: null, evidenceId: null, actorKind: 'system', actorId: `phone:recover:${p.requestedBy}`, at: now,
        });
        await c.audit.append(tx, audit(c, { actor: { kind: 'system', id: 'phone:recover' }, action: 'RECOVERY_RUN', targetKind: 'device', targetId: p.deviceId, correlationId: null, detail: { rung: p.rung, status, requestedBy: p.requestedBy } }));
      });
      grant.release();
    }
    return { kind: 'done' };
  }
}
```

The journal's `code` is the rung itself on success (the 3-per-hour count reads `countSince(…, 'RECOVERY_RUNG', rung, …)`).

`v2/services/phone/src/application/device/functional-read.ts`:

```ts
// v2/services/phone/src/application/device/functional-read.ts — check phone.ui-roundtrip (spec §9.1 K2 "telefonda
// işlevsel gidiş-dönüş"; contracts §6.5(f)): any successful screen read in the last 60 s is enough.
import { PHONE_LIMITS } from '@jeeta/contracts';
import type { Clock } from '@jeeta/kernel';
import { classifyScreen } from '../../domain/screens/classify-screen';
import type { AppWatch } from '../apps/app-watch';
import type { DeviceLease } from '../lease/device-lease';
import type { ActiveDevice } from '../observations/notification-reader';
import type { AppFlowRegistry } from '../ports/app-flow-registry.port';
import type { UiBackendManager } from '../ui/ui-backend-manager';
import { EMPTY_DRIVER } from './manual-input';

export class FunctionalRead {
  private lastOkMs: number | null = null;
  private state: 'up' | 'down' | 'unknown' = 'unknown';

  constructor(private readonly d: {
    lease: DeviceLease; ui: UiBackendManager; flows: AppFlowRegistry; watch: Pick<AppWatch, 'securityDialog' | 'clearSecurityDialog'>;
    device: () => ActiveDevice | null; clock: Clock;
  }) {}

  /** A flow, a reconciliation or a manual input read the screen successfully. */
  noteRead(): void { this.lastOkMs = this.d.clock.monotonicMs(); this.state = 'up'; }

  metrics(): { state: 'up' | 'down' | 'unknown'; lastScreenReadAgeMs: number | null } {
    return { state: this.state, lastScreenReadAgeMs: this.lastOkMs === null ? null : this.d.clock.monotonicMs() - this.lastOkMs };
  }

  async tick(): Promise<void> {
    if (this.lastOkMs !== null && this.d.clock.monotonicMs() - this.lastOkMs < PHONE_LIMITS.functionalReadMaxAgeMs) return;
    const device = this.d.device();
    if (device === null || !device.ready) { this.state = 'unknown'; return; }
    const grant = this.d.lease.tryAcquire({ holder: 'K2_CHECK' });
    if (grant === null) { this.state = 'unknown'; return; }
    try {
      const ui = await this.d.ui.ensure(device.serial, grant);
      const src = ui.ok ? await this.d.ui.current().pageSource() : null;
      if (src === null || !src.ok) { this.state = 'down'; return; }
      this.noteRead();
      const held = this.d.watch.securityDialog();
      if (held !== null) {
        const drivers = [...this.d.flows.all().map((f) => f.data), EMPTY_DRIVER];
        if (!drivers.some((dd) => classifyScreen(src.value, dd).dialogId === held.dialogId)) this.d.watch.clearSecurityDialog();
      }
    } finally {
      grant.release();
    }
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/device src/application/use-cases/device-recover src/application/use-cases/recover-device-job && pnpm exec tsc -b services/phone`
Expected: the device directory passes (`functional-read.spec.ts` 1 test, with plan 05's device-monitor and Tasks 30, 32 suites), `device-recover.use-case.spec.ts` 1 and `recover-device-job.use-case.spec.ts` 1; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/use-cases/device-recover.use-case.ts v2/services/phone/src/application/use-cases/device-recover.use-case.spec.ts \
  v2/services/phone/src/application/use-cases/recover-device-job.use-case.ts v2/services/phone/src/application/use-cases/recover-device-job.use-case.spec.ts \
  v2/services/phone/src/application/device/functional-read.ts v2/services/phone/src/application/device/functional-read.spec.ts \
  && git commit -m "feat(v2-phone): run the L1 recovery rungs under the RECOVERY lease and read the screen as the K2 check"
```

### Task 34: The evidence store, the `evidence` and `screen` queries, the evidence prune and the ledger retention

**Files:**
- Create: `v2/services/phone/src/adapters/outbound/evidence/image.ts`
- Create: `v2/services/phone/src/adapters/outbound/evidence/fs-evidence-store.adapter.ts`
- Create: `v2/services/phone/src/application/evidence/evidence-access.ts`
- Create: `v2/services/phone/src/application/use-cases/evidence-query.use-case.ts`
- Create: `v2/services/phone/src/application/use-cases/screen-query.use-case.ts`
- Create: `v2/services/phone/src/application/use-cases/evidence-prune.use-case.ts`
- Create: `v2/services/phone/src/application/use-cases/ledger-retention.use-case.ts`
- Test: `v2/services/phone/src/adapters/outbound/evidence/fs-evidence-store.adapter.spec.ts`, `v2/services/phone/src/application/use-cases/evidence-query.use-case.spec.ts`, `v2/services/phone/src/application/use-cases/screen-query.use-case.spec.ts`, `v2/services/phone/src/application/use-cases/evidence-prune.use-case.spec.ts`, `v2/services/phone/src/application/use-cases/ledger-retention.use-case.spec.ts`

**Interfaces:**
- Consumes: `EvidenceStore`, `EvidenceRepository.{get, oldestLive, markDeleted, pruneExpired}`, `IntentRepository.pruneSettledBefore`, `JournalRepository.pruneBefore` (Task 10, C11-6); `pngjs` 7.0.0, `jpeg-js` 0.4.4 (C11-1; only under `adapters/outbound/evidence/`); `classifyScreen` (Task 8), `EMPTY_DRIVER` (Task 30); `UiBackendManager` (Task 20); `audit`, `eventMeta`, `SYSTEM_ACTOR` (Task 10); `PHONE_LIMITS`, `makeEvent`, `RpcResponse`, `Actor`, `AppError` from `@jeeta/contracts`.
- Produces: `interface Rgba { width: number; height: number; data: Uint8Array }`, `decodePng`, `encodePng`, `encodeJpeg`, `crop`, `downscale`, `scaleToFit(png: Uint8Array, maxBytes: number): { mime: 'image/jpeg' | 'image/png'; bytes: Uint8Array }` (`image.ts`); `class FsEvidenceStore implements EvidenceStore { constructor(opts: { dir: string }) }`; `toBase64(bytes: Uint8Array): string`, `type EvidenceCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'evidence' | 'evidenceStore' | 'devices' | 'intents' | 'journal'>`, `announceEvidenceAccess(c: EvidenceCore, ctx: { actor: Actor; correlationId: string }, e: { evidenceId: string | null; deviceId: string; source: 'EVIDENCE' | 'LIVE_SCREEN' }): Promise<void>` (`application/evidence/evidence-access.ts`); one use case per file under `application/use-cases/` (D293, spec §6.1; contracts §9.3): `class EvidenceQuery { constructor(d: { core: EvidenceCore }); execute(req: { evidenceId: string }, ctx: { actor: Actor; correlationId: string }): Promise<Result<RpcResponse<'v2.phone.q.evidence'>, AppError>> }` (`evidence-query.use-case.ts`); `class ScreenQuery { constructor(d: { core: EvidenceCore; ui: UiBackendManager; flows: AppFlowRegistry; device: () => ActiveDevice | null; foreground: () => string | null }); execute(req: { deviceId: string }, ctx: { actor: Actor; correlationId: string }): Promise<Result<RpcResponse<'v2.phone.q.screen'>, AppError>> }` (`screen-query.use-case.ts`); `class EvidencePrune { constructor(d: { core: EvidenceCore }); tick(): Promise<{ expired: number; overQuota: number; captureMode: 'full' | 'journal-only'; evidenceBytes: number; diskUsedPct: number }> }` (`evidence-prune.use-case.ts`); `class LedgerRetention { constructor(d: { core: EvidenceCore }); tick(): Promise<{ intents: number; journal: number }> }` (`ledger-retention.use-case.ts`).

Spec §7.5 "Kanıt" (a screenshot cropped to the chat pane and the page source per send, kept on the machine in a private
directory, 30 days, 10 GB quota oldest first, never leaving the machine; the console gets at most a 400 KB downscaled
image through `q.evidence`; every read audited), §9.7 (capture stops at disk ≥ 95 %), §10.4 (d), §11.3 (intents 180
days, journal and evidence 30 days, the observation ledger forever); contracts §6.5(e) "Evidence", D45, D206. The images
are cropped and scaled with pure JavaScript (`pngjs` + `jpeg-js`, proven in C11-1: a 1080 × 1800 noise crop scales to a
402,328-byte JPEG in 1.8 s). Files are written `0600` under date directories created `0700`, atomically (temporary file +
rename); a path that would leave the evidence directory is refused. The live screen (`q.screen`) is read without the
lease (read-only), scaled the same way and audited as `SCREEN_READ` with `evidence-accessed{LIVE_SCREEN}`.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/adapters/outbound/evidence/fs-evidence-store.adapter.spec.ts`:

```ts
// v2/services/phone/src/adapters/outbound/evidence/fs-evidence-store.adapter.spec.ts — synthetic images only (spec §10.6).
import { mkdtempSync, rmSync, statSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { FsEvidenceStore } from './fs-evidence-store.adapter';
import { decodePng, encodePng } from './image';

const noise = (w: number, h: number): Uint8Array => {
  const data = new Uint8Array(w * h * 4);
  let s = 7;
  for (let i = 0; i < data.length; i++) { s = (s * 1_103_515_245 + 12_345) % 2_147_483_648; data[i] = i % 4 === 3 ? 255 : s % 256; }
  return encodePng({ width: w, height: h, data });
};

describe('FsEvidenceStore (spec §7.5 "Kanıt", D206)', () => {
  let dir = '';
  beforeEach(() => { dir = mkdtempSync(join(tmpdir(), 'jeeta-evidence-')); });
  afterEach(() => { rmSync(dir, { recursive: true, force: true }); });

  it('crops a screenshot to the chat pane and writes it 0600 under a 0700 date directory', async () => {
    const store = new FsEvidenceStore({ dir });
    const r = await store.save({ id: '01900000-0000-7000-8000-0000000000e1', kind: 'SCREENSHOT', bytes: noise(200, 400), capturedAt: new Date('2026-10-02T10:00:00.000Z'), crop: { x: 0, y: 100, w: 200, h: 250 } });
    if (!r.ok) throw new Error(r.error.message);
    expect(r.value).toMatchObject({ path: '2026/10/02/01900000-0000-7000-8000-0000000000e1.png', width: 200, height: 250, sha256: expect.stringMatching(/^[0-9a-f]{64}$/) });
    expect(statSync(join(dir, r.value.path)).mode & 0o777).toBe(0o600);
    expect(statSync(join(dir, '2026', '10', '02')).mode & 0o777).toBe(0o700);
    const back = await store.readScaled(r.value.path, 409_600);
    expect(back.ok && back.value.mime).toBe('image/png');
  });

  it('scales a large screenshot to at most 400 KB as JPEG; removing a missing file is fine; no path leaves the directory', async () => {
    const store = new FsEvidenceStore({ dir });
    const big = noise(1080, 1800);
    expect(big.byteLength).toBeGreaterThan(409_600);
    const scaled = await store.scale(big, 409_600);
    expect(scaled.ok && scaled.value.mime).toBe('image/jpeg');
    expect(scaled.ok && scaled.value.bytes.byteLength).toBeLessThanOrEqual(409_600);
    await expect(store.remove('2026/10/02/none.png')).resolves.toBeUndefined();
    expect(await store.readScaled('../../etc/passwd', 409_600)).toMatchObject({ ok: false, error: { code: 'PHONE_EVIDENCE_NOT_FOUND' } });
    expect(decodePng(big).width).toBe(1080);
  }, 30_000);
});
```

`v2/services/phone/src/application/use-cases/evidence-query.use-case.spec.ts`:

```ts
// v2/services/phone/src/application/use-cases/evidence-query.use-case.spec.ts — synthetic data only (spec §10.6).
import { flowRig } from '../../../test/support/flow-rig';
import { evidenceRow } from '../../../test/support/rows';
import { EvidenceQuery } from './evidence-query.use-case';

const OP = { kind: 'operator' as const, id: '01900000-0000-7000-8000-0000000000aa', stepUpAt: 0 };
const ctx = { actor: OP, correlationId: '01900000-0000-7000-8000-0000000000bb' };

describe('EvidenceQuery (v2.phone.q.evidence; spec §7.5 "Kanıt")', () => {
  it('serves a screenshot scaled, audits and announces every read; page sources and expired files are not served', async () => {
    const rig = await flowRig();
    const shot = evidenceRow(rig.device.id);
    await rig.w.evidence.insert(null, shot);
    rig.w.evidenceStore.files.set(shot.path, new Uint8Array([0x89, 0x50, 0x4e, 0x47]));
    const q = new EvidenceQuery({ core: rig.core });
    expect(await q.execute({ evidenceId: shot.id }, ctx)).toMatchObject({ ok: true, value: { evidenceId: shot.id, kind: 'SCREENSHOT', mime: 'image/png', imageBase64: 'iVBORw==' } });
    expect(rig.w.events.ofType('phone.evidence-accessed').map((e) => e.data)).toEqual([expect.objectContaining({ evidenceId: shot.id, source: 'EVIDENCE' })]);
    expect(rig.w.audit.entries().filter((a) => a.action === 'EVIDENCE_READ')).toHaveLength(1);
    const source = evidenceRow(rig.device.id, { kind: 'PAGE_SOURCE' });
    await rig.w.evidence.insert(null, source);
    expect(await q.execute({ evidenceId: source.id }, ctx)).toMatchObject({ ok: false, error: { code: 'PHONE_EVIDENCE_NOT_FOUND' } });
    await rig.w.clock.advance(2_592_000_001);
    expect(await q.execute({ evidenceId: shot.id }, ctx)).toMatchObject({ ok: false, error: { code: 'PHONE_EVIDENCE_EXPIRED' } });
  });
});
```

`v2/services/phone/src/application/use-cases/screen-query.use-case.spec.ts`:

```ts
// v2/services/phone/src/application/use-cases/screen-query.use-case.spec.ts — synthetic data only (spec §10.6).
import { flowRig } from '../../../test/support/flow-rig';
import { createFlowRegistry } from '../../composition/flows';
import { ScreenQuery } from './screen-query.use-case';

const OP = { kind: 'operator' as const, id: '01900000-0000-7000-8000-0000000000aa', stepUpAt: 0 };
const ctx = { actor: OP, correlationId: '01900000-0000-7000-8000-0000000000bb' };

describe('ScreenQuery (v2.phone.q.screen; spec §7.5 "Kanıt", §10.4 (d))', () => {
  it('reads the live screen without the lease, classifies it, scales it and announces the read', async () => {
    const rig = await flowRig();
    const screen = new ScreenQuery({ core: rig.core, ui: rig.ui, flows: createFlowRegistry([{ accountPackage: 'com.whatsapp.w4b', flow: rig.flow }]), device: () => ({ id: rig.device.id, serial: rig.sim.serial, ready: true }), foreground: () => null });
    expect(await screen.execute({ deviceId: rig.device.id }, ctx)).toMatchObject({ ok: true, value: { screenClass: 'HOME', mime: 'image/png' } });
    expect(rig.w.events.ofType('phone.evidence-accessed').at(-1)?.data).toMatchObject({ evidenceId: null, source: 'LIVE_SCREEN' });
    expect(rig.w.audit.entries().filter((a) => a.action === 'SCREEN_READ')).toHaveLength(1);
  });
});
```

`v2/services/phone/src/application/use-cases/evidence-prune.use-case.spec.ts`:

```ts
// v2/services/phone/src/application/use-cases/evidence-prune.use-case.spec.ts — synthetic data only (spec §10.6).
import { flowRig } from '../../../test/support/flow-rig';
import { evidenceRow } from '../../../test/support/rows';
import { EvidencePrune } from './evidence-prune.use-case';

describe('EvidencePrune (ticker phone.evidence-prune; spec §7.5 "Kanıt", §9.7)', () => {
  it('prunes expired files and the oldest files over the quota; disk at 95 % or more is journal only', async () => {
    const rig = await flowRig();
    const old = evidenceRow(rig.device.id, { expiresAt: rig.w.clock.wallNow() });
    const fresh = evidenceRow(rig.device.id, { expiresAt: new Date(rig.w.clock.wallNow().getTime() + 1_000_000) });
    for (const e of [old, fresh]) { await rig.w.evidence.insert(null, e); rig.w.evidenceStore.files.set(e.path, new Uint8Array(10)); }
    await rig.w.clock.advance(1);
    const prune = new EvidencePrune({ core: rig.core });
    expect(await prune.tick()).toMatchObject({ expired: 1, overQuota: 0, captureMode: 'full' });
    expect(rig.w.evidenceStore.files.has(old.path)).toBe(false);
    expect(rig.w.evidenceStore.files.has(fresh.path)).toBe(true);
    rig.w.evidenceStore.diskUsedPct = 96;
    expect((await prune.tick()).captureMode).toBe('journal-only');
  });
});
```

`v2/services/phone/src/application/use-cases/ledger-retention.use-case.spec.ts`:

```ts
// v2/services/phone/src/application/use-cases/ledger-retention.use-case.spec.ts — synthetic data only (spec §10.6).
import { flowRig } from '../../../test/support/flow-rig';
import { intentRow, journalRow, T } from '../../../test/support/rows';
import { LedgerRetention } from './ledger-retention.use-case';

describe('LedgerRetention (ticker phone.ledger-retention; spec §11.3)', () => {
  it('keeps intents 180 days after settledAt and the journal 30 days', async () => {
    const rig = await flowRig();
    const settled = intentRow({ appAccountId: rig.account.id, state: 'SENT', settledAt: rig.w.clock.wallNow() });
    await rig.w.intents.insert(null as never, settled);
    await rig.w.journal.append(null, journalRow(rig.device.id, { at: rig.w.clock.wallNow() }));
    const retention = new LedgerRetention({ core: rig.core });
    await rig.w.clock.advance(2_592_000_001);
    expect((await retention.tick()).journal).toBeGreaterThanOrEqual(1);
    expect(await rig.w.intents.get(T, settled.id)).not.toBeNull();
    await rig.w.clock.advance(15_552_000_000);
    expect((await retention.tick()).intents).toBeGreaterThanOrEqual(1);
    expect(await rig.w.intents.get(T, settled.id)).toBeNull();
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/outbound/evidence src/application/use-cases/evidence-query src/application/use-cases/screen-query src/application/use-cases/evidence-prune src/application/use-cases/ledger-retention`
Expected: FAIL with `Cannot find module './fs-evidence-store.adapter'`, `Cannot find module './evidence-query.use-case'`, `Cannot find module './screen-query.use-case'`, `Cannot find module './evidence-prune.use-case'` and `Cannot find module './ledger-retention.use-case'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/adapters/outbound/evidence/image.ts`:

```ts
// v2/services/phone/src/adapters/outbound/evidence/image.ts — pure-JS crop and scale (D206; C11-1): the only importer of
// pngjs and jpeg-js (contracts §3.9 single import site).
import { PNG } from 'pngjs';
import * as jpeg from 'jpeg-js';

export interface Rgba { width: number; height: number; data: Uint8Array }

export function decodePng(bytes: Uint8Array): Rgba {
  const png = PNG.sync.read(Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength));
  return { width: png.width, height: png.height, data: new Uint8Array(png.data.buffer, png.data.byteOffset, png.data.byteLength) };
}
export function encodePng(img: Rgba): Uint8Array {
  const png = new PNG({ width: img.width, height: img.height });
  Buffer.from(img.data.buffer, img.data.byteOffset, img.data.byteLength).copy(png.data);
  const out = PNG.sync.write(png);
  return new Uint8Array(out.buffer, out.byteOffset, out.byteLength);
}
export function encodeJpeg(img: Rgba, quality: number): Uint8Array {
  const out = jpeg.encode({ width: img.width, height: img.height, data: img.data }, quality);
  return new Uint8Array(out.data.buffer, out.data.byteOffset, out.data.byteLength);
}
export function crop(img: Rgba, r: { x: number; y: number; w: number; h: number }): Rgba {
  const x0 = Math.max(0, Math.min(img.width, Math.floor(r.x)));
  const y0 = Math.max(0, Math.min(img.height, Math.floor(r.y)));
  const x1 = Math.max(x0, Math.min(img.width, Math.floor(r.x + r.w)));
  const y1 = Math.max(y0, Math.min(img.height, Math.floor(r.y + r.h)));
  const w = x1 - x0;
  const h = y1 - y0;
  const data = new Uint8Array(w * h * 4);
  for (let y = 0; y < h; y++) data.set(img.data.subarray(((y0 + y) * img.width + x0) * 4, ((y0 + y) * img.width + x0 + w) * 4), y * w * 4);
  return { width: w, height: h, data };
}
/** Box-filter downscale by `factor` (> 1). */
export function downscale(img: Rgba, factor: number): Rgba {
  const w = Math.max(1, Math.floor(img.width / factor));
  const h = Math.max(1, Math.floor(img.height / factor));
  const data = new Uint8Array(w * h * 4);
  for (let y = 0; y < h; y++) {
    const sy0 = Math.floor(y * factor);
    const sy1 = Math.max(sy0 + 1, Math.floor((y + 1) * factor));
    for (let x = 0; x < w; x++) {
      const sx0 = Math.floor(x * factor);
      const sx1 = Math.max(sx0 + 1, Math.floor((x + 1) * factor));
      const acc = [0, 0, 0, 0];
      let n = 0;
      for (let sy = sy0; sy < sy1 && sy < img.height; sy++) {
        for (let sx = sx0; sx < sx1 && sx < img.width; sx++) {
          const i = (sy * img.width + sx) * 4;
          for (let c = 0; c < 4; c++) acc[c] = (acc[c] ?? 0) + (img.data[i + c] ?? 0);
          n++;
        }
      }
      const o = (y * w + x) * 4;
      for (let c = 0; c < 4; c++) data[o + c] = Math.round((acc[c] ?? 0) / Math.max(1, n));
    }
  }
  return { width: w, height: h, data };
}
/** At most maxBytes: the PNG itself when small enough, else JPEG at falling quality, downscaling by 1.5 between rounds. */
export function scaleToFit(png: Uint8Array, maxBytes: number): { mime: 'image/jpeg' | 'image/png'; bytes: Uint8Array } {
  if (png.byteLength <= maxBytes) return { mime: 'image/png', bytes: png };
  let img = decodePng(png);
  for (let round = 0; round < 8; round++) {
    for (const q of [80, 65, 50]) {
      const j = encodeJpeg(img, q);
      if (j.byteLength <= maxBytes) return { mime: 'image/jpeg', bytes: j };
    }
    img = downscale(img, 1.5);
  }
  throw new Error('IMAGE_TOO_LARGE');
}
```

`v2/services/phone/src/adapters/outbound/evidence/fs-evidence-store.adapter.ts`:

```ts
// v2/services/phone/src/adapters/outbound/evidence/fs-evidence-store.adapter.ts — EvidenceStore on the host's private
// evidence directory (spec §7.5 "Kanıt": never leaves the machine, never mounted into a container; D203: only
// jeeta-phone writes PHONE_EVIDENCE_DIR).
import { createHash } from 'node:crypto';
import { mkdir, readFile, readdir, rename, stat, statfs, unlink, writeFile } from 'node:fs/promises';
import { join, relative, resolve, sep } from 'node:path';
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { AppError, EvidenceKind } from '@jeeta/contracts';
import type { EvidenceStore } from '../../../application/ports/evidence-store.port';
import { crop, decodePng, encodePng, scaleToFit } from './image';

export class FsEvidenceStore implements EvidenceStore {
  private readonly dir: string;
  constructor(opts: { dir: string }) { this.dir = resolve(opts.dir); }

  private inside(path: string): string | null {
    const full = resolve(this.dir, path);
    return full.startsWith(this.dir + sep) ? full : null;
  }

  async save(f: { id: string; kind: EvidenceKind; bytes: Uint8Array; capturedAt: Date; crop: { x: number; y: number; w: number; h: number } | null }):
    Promise<Result<{ path: string; sha256: string; bytes: number; width: number | null; height: number | null }, AppError>> {
    try {
      const iso = f.capturedAt.toISOString();
      const rel = join(iso.slice(0, 4), iso.slice(5, 7), iso.slice(8, 10), `${f.id}.${f.kind === 'SCREENSHOT' ? 'png' : 'xml'}`);
      const full = this.inside(rel);
      if (full === null) return err(domainError('COMMON_VALIDATION_FAILED', 'evidence path outside the directory'));
      let bytes = f.bytes;
      let width: number | null = null;
      let height: number | null = null;
      if (f.kind === 'SCREENSHOT') {
        const img = f.crop === null ? decodePng(bytes) : crop(decodePng(bytes), f.crop);
        bytes = f.crop === null ? bytes : encodePng(img);
        width = img.width;
        height = img.height;
      }
      await mkdir(join(full, '..'), { recursive: true, mode: 0o700 });
      const tmp = `${full}.tmp`;
      await writeFile(tmp, bytes, { mode: 0o600 });
      await rename(tmp, full);
      return ok({ path: relative(this.dir, full), sha256: createHash('sha256').update(bytes).digest('hex'), bytes: bytes.byteLength, width, height });
    } catch (e) {
      return err(domainError('COMMON_INTERNAL', `evidence write failed: ${String((e as Error)?.message ?? e)}`, { retriable: true }));
    }
  }

  async readScaled(path: string, maxBytes: number): Promise<Result<{ mime: 'image/jpeg' | 'image/png'; bytes: Uint8Array }, AppError>> {
    const full = this.inside(path);
    if (full === null) return err(domainError('PHONE_EVIDENCE_NOT_FOUND', 'no such evidence file'));
    try {
      const b = await readFile(full);
      return this.scale(new Uint8Array(b.buffer, b.byteOffset, b.byteLength), maxBytes);
    } catch {
      return err(domainError('PHONE_EVIDENCE_EXPIRED', 'the evidence file is gone'));
    }
  }

  scale(png: Uint8Array, maxBytes: number): Promise<Result<{ mime: 'image/jpeg' | 'image/png'; bytes: Uint8Array }, AppError>> {
    try {
      return Promise.resolve(ok(scaleToFit(png, maxBytes)));
    } catch (e) {
      return Promise.resolve(err(domainError('COMMON_INTERNAL', `image scaling failed: ${String((e as Error)?.message ?? e)}`)));
    }
  }

  async remove(path: string): Promise<void> {
    const full = this.inside(path);
    if (full === null) return;
    try { await unlink(full); } catch (e) { if ((e as NodeJS.ErrnoException).code !== 'ENOENT') throw e; }
  }

  async usage(): Promise<{ bytes: number; diskUsedPct: number }> {
    let bytes = 0;
    const walk = async (d: string): Promise<void> => {
      let entries: Array<{ name: string; isDirectory(): boolean }> = [];
      try { entries = await readdir(d, { withFileTypes: true }); } catch { return; }
      for (const e of entries) {
        const p = join(d, e.name);
        if (e.isDirectory()) await walk(p); else bytes += (await stat(p)).size;
      }
    };
    await walk(this.dir);
    const fs = await statfs(this.dir);
    const diskUsedPct = fs.blocks === 0 ? 0 : Math.round(((fs.blocks - fs.bavail) / fs.blocks) * 1_000) / 10;
    return { bytes, diskUsedPct };
  }
}
```

`v2/services/phone/src/application/evidence/evidence-access.ts`:

```ts
// v2/services/phone/src/application/evidence/evidence-access.ts — what the evidence and screen queries share: the core they
// read, base64 without Buffer, and the audit + phone.evidence-accessed announcement of every read (spec §7.5 "Kanıt",
// §10.4 (d); contracts §6.5(e) "Evidence", D45). No use case lives here (D293).
import { makeEvent, type Actor } from '@jeeta/contracts';
import { audit, eventMeta, type PhoneCore } from '../core';

export type EvidenceCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'evidence' | 'evidenceStore' | 'devices' | 'intents' | 'journal'>;

/** Base64 without Buffer (the application layer is runtime-neutral). */
export function toBase64(bytes: Uint8Array): string {
  let s = '';
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

export async function announceEvidenceAccess(c: EvidenceCore, ctx: { actor: Actor; correlationId: string }, e: { evidenceId: string | null; deviceId: string; source: 'EVIDENCE' | 'LIVE_SCREEN' }): Promise<void> {
  const at = c.clock.wallNow();
  await c.uow.run(async (tx) => {
    await c.audit.append(tx, audit(c, { actor: ctx.actor, action: e.source === 'EVIDENCE' ? 'EVIDENCE_READ' : 'SCREEN_READ', targetKind: e.source === 'EVIDENCE' ? 'evidence' : 'device', targetId: e.evidenceId ?? e.deviceId, correlationId: ctx.correlationId, detail: null }));
    await c.events.emit(tx, [makeEvent('phone.evidence-accessed', { evidenceId: e.evidenceId, deviceId: e.deviceId, source: e.source, at: at.toISOString() }, eventMeta(c, { correlationId: ctx.correlationId, causationId: null, actor: ctx.actor }))]);
  });
}
```

`v2/services/phone/src/application/use-cases/evidence-query.use-case.ts`:

```ts
// v2/services/phone/src/application/use-cases/evidence-query.use-case.ts — v2.phone.q.evidence: one stored screenshot,
// downscaled to ≤ 400 KB, audited and announced (spec §7.5 "Kanıt", §10.4 (d); D45).
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import { PHONE_LIMITS, type Actor, type AppError, type RpcResponse } from '@jeeta/contracts';
import { announceEvidenceAccess, toBase64, type EvidenceCore } from '../evidence/evidence-access';

export class EvidenceQuery {
  constructor(private readonly d: { core: EvidenceCore }) {}

  async execute(req: { evidenceId: string }, ctx: { actor: Actor; correlationId: string }): Promise<Result<RpcResponse<'v2.phone.q.evidence'>, AppError>> {
    const c = this.d.core;
    const row = await c.evidence.get(c.tenantId, req.evidenceId);
    if (row === null || row.kind !== 'SCREENSHOT') return err(domainError('PHONE_EVIDENCE_NOT_FOUND', 'no such screenshot'));
    if (row.deletedAt !== null || row.expiresAt.getTime() <= c.clock.wallNow().getTime()) return err(domainError('PHONE_EVIDENCE_EXPIRED', 'evidence is kept 30 days'));
    const img = await c.evidenceStore.readScaled(row.path, PHONE_LIMITS.evidenceViewMaxBytes);
    if (!img.ok) return err(domainError('PHONE_EVIDENCE_EXPIRED', 'the evidence file is gone'));
    await announceEvidenceAccess(c, ctx, { evidenceId: row.id, deviceId: row.deviceId, source: 'EVIDENCE' });
    return ok({ evidenceId: row.id, kind: 'SCREENSHOT', capturedAt: row.capturedAt.toISOString(), intentId: row.intentId, mime: img.value.mime, imageBase64: toBase64(img.value.bytes) });
  }
}
```

`v2/services/phone/src/application/use-cases/screen-query.use-case.ts`:

```ts
// v2/services/phone/src/application/use-cases/screen-query.use-case.ts — v2.phone.q.screen: the live screen, read without
// the lease (read-only), classified, scaled like evidence, audited SCREEN_READ (spec §7.5 "Kanıt", §10.4 (d)).
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import { PHONE_LIMITS, type Actor, type AppError, type RpcResponse } from '@jeeta/contracts';
import { classifyScreen } from '../../domain/screens/classify-screen';
import { EMPTY_DRIVER } from '../device/manual-input';
import { announceEvidenceAccess, toBase64, type EvidenceCore } from '../evidence/evidence-access';
import type { ActiveDevice } from '../observations/notification-reader';
import type { AppFlowRegistry } from '../ports/app-flow-registry.port';
import type { UiBackendManager } from '../ui/ui-backend-manager';

export class ScreenQuery {
  constructor(private readonly d: { core: EvidenceCore; ui: UiBackendManager; flows: AppFlowRegistry; device: () => ActiveDevice | null; foreground: () => string | null }) {}

  async execute(req: { deviceId: string }, ctx: { actor: Actor; correlationId: string }): Promise<Result<RpcResponse<'v2.phone.q.screen'>, AppError>> {
    const c = this.d.core;
    const device = this.d.device();
    if (device === null || device.id !== req.deviceId || (await c.devices.get(c.tenantId, req.deviceId)) === null) return err(domainError('PHONE_DEVICE_NOT_FOUND', 'no such attached device'));
    const ui = await this.d.ui.ensure(device.serial, null);
    const png = ui.ok ? await this.d.ui.current().screenshotPng() : null;
    if (png === null || !png.ok) return err(domainError('PHONE_DEVICE_NOT_READY', 'the screen cannot be read now', { retriable: true }));
    const src = await this.d.ui.current().pageSource();
    const driver = src.ok ? (this.d.flows.all().find((f) => src.value.includes(`package="${f.packageName}"`))?.data ?? EMPTY_DRIVER) : EMPTY_DRIVER;
    const scaled = await c.evidenceStore.scale(png.value, PHONE_LIMITS.evidenceViewMaxBytes);
    if (!scaled.ok) return err(scaled.error);
    await announceEvidenceAccess(c, ctx, { evidenceId: null, deviceId: device.id, source: 'LIVE_SCREEN' });
    return ok({
      capturedAt: c.clock.wallNow().toISOString(), screenClass: src.ok ? classifyScreen(src.value, driver).screenClass : null,
      foregroundPackage: this.d.foreground(), mime: scaled.value.mime, imageBase64: toBase64(scaled.value.bytes),
    });
  }
}
```

`v2/services/phone/src/application/use-cases/evidence-prune.use-case.ts`:

```ts
// v2/services/phone/src/application/use-cases/evidence-prune.use-case.ts — ticker phone.evidence-prune (hourly): files
// past 30 days, then the oldest over the 10 GB quota; disk ≥ 95 % = journal only (spec §7.5 "Kanıt", §9.7, §11.3).
import { PHONE_LIMITS } from '@jeeta/contracts';
import type { EvidenceCore } from '../evidence/evidence-access';

export class EvidencePrune {
  constructor(private readonly d: { core: EvidenceCore }) {}

  async tick(): Promise<{ expired: number; overQuota: number; captureMode: 'full' | 'journal-only'; evidenceBytes: number; diskUsedPct: number }> {
    const c = this.d.core;
    const t = c.tenantId;
    const now = c.clock.wallNow();
    let expired = 0;
    let overQuota = 0;
    for (const row of await c.evidence.oldestLive(t, 1_000)) {
      if (row.expiresAt.getTime() > now.getTime()) break;
      await c.evidenceStore.remove(row.path);
      await c.evidence.markDeleted(null, t, [row.id], now);
      expired++;
    }
    let usage = await c.evidenceStore.usage();
    for (const row of await c.evidence.oldestLive(t, 1_000)) {
      if (usage.bytes <= PHONE_LIMITS.evidenceQuotaBytes) break;
      await c.evidenceStore.remove(row.path);
      await c.evidence.markDeleted(null, t, [row.id], now);
      usage = { ...usage, bytes: usage.bytes - row.bytes };
      overQuota++;
    }
    await c.evidence.pruneExpired(t, now);
    const after = await c.evidenceStore.usage();
    return { expired, overQuota, captureMode: after.diskUsedPct >= PHONE_LIMITS.evidenceStopCaptureDiskPct ? 'journal-only' : 'full', evidenceBytes: after.bytes, diskUsedPct: after.diskUsedPct };
  }
}
```

`v2/services/phone/src/application/use-cases/ledger-retention.use-case.ts`:

```ts
// v2/services/phone/src/application/use-cases/ledger-retention.use-case.ts — ticker phone.ledger-retention (hourly, spec
// §11.3; C11-22, beside plan 05's phone.retention): intents 180 days after settledAt, the journal 30 days.
import { PHONE_LIMITS } from '@jeeta/contracts';
import type { EvidenceCore } from '../evidence/evidence-access';

export class LedgerRetention {
  constructor(private readonly d: { core: EvidenceCore }) {}

  async tick(): Promise<{ intents: number; journal: number }> {
    const c = this.d.core;
    const now = c.clock.wallNow().getTime();
    return {
      intents: await c.intents.pruneSettledBefore(c.tenantId, new Date(now - PHONE_LIMITS.intentRetentionMs)),
      journal: await c.journal.pruneBefore(c.tenantId, new Date(now - PHONE_LIMITS.journalRetentionMs)),
    };
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/outbound/evidence src/application/use-cases/evidence-query src/application/use-cases/screen-query src/application/use-cases/evidence-prune src/application/use-cases/ledger-retention && pnpm exec tsc -b services/phone`
Expected: `Tests: 6 passed, 6 total` (the store 2, one per use case 4); `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/adapters/outbound/evidence v2/services/phone/src/application/evidence \
  v2/services/phone/src/application/use-cases/evidence-query.use-case.ts v2/services/phone/src/application/use-cases/evidence-query.use-case.spec.ts \
  v2/services/phone/src/application/use-cases/screen-query.use-case.ts v2/services/phone/src/application/use-cases/screen-query.use-case.spec.ts \
  v2/services/phone/src/application/use-cases/evidence-prune.use-case.ts v2/services/phone/src/application/use-cases/evidence-prune.use-case.spec.ts \
  v2/services/phone/src/application/use-cases/ledger-retention.use-case.ts v2/services/phone/src/application/use-cases/ledger-retention.use-case.spec.ts \
  && git commit -m "feat(v2-phone): store cropped evidence privately, serve scaled reads with an audit, prune by age and quota"
```

### Task 35: Read models (`devices`, `accounts`, `journal`, `probe-observe`) and `jeeta-phone account add|remove`

**Files:**
- Create: `v2/services/phone/src/application/queries/phone-queries.ts`
- Create: `v2/services/phone/src/application/accounts/account-admin.ts`
- Create: `v2/services/phone/src/adapters/inbound/cli/account.command.ts`
- Modify: `v2/services/phone/src/composition/cli.ts` (the `account` sub-command)
- Test: `v2/services/phone/src/application/queries/phone-queries.spec.ts`, `v2/services/phone/src/application/accounts/account-admin.spec.ts`

**Interfaces:**
- Consumes: `ListDevicesUseCase` (plan 05, `application/use-cases/list-devices.use-case.ts`: `execute(): Promise<Result<RpcResponse<'v2.phone.q.devices'>, AppError>>`); `AppWatch.automationModeOf` (Task 29); `UiBackendManager.state` (Task 20); `DeviceLease.current` (Task 13); `IntentRepository.{stats, countTapIntended, findProbeSend, findReplyByProbeRun, get}`, `ObservedMessageRepository.{findByProbeRun, probeSideReplies}`, `JournalRepository.list` (Task 10); `probeAckRunId` (Task 9); `toE164` (`@jeeta/kernel`); `PACKAGE_PROFILE`, `makeEvent`, `DeviceView`, `AppAccountView`, `IntentView`, `JournalEntryView`, `ChannelAccountRegistered`, `RpcResponse`, `PhonePackage` from `@jeeta/contracts`; `OutboxEventSink`, `PgOutboxStore`, `PgAuditLog`, `PrismaUnitOfWork` (plan 01b, `@jeeta/persistence-pg`) and `createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient` (plan 05 Task 2, contracts §9.2) in the CLI only.
- Produces: `type QueryCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'accounts' | 'devices' | 'intents' | 'observations' | 'journal' | 'versions'>`; `class PhoneViews implements ViewSource { constructor(d: { core: QueryCore; listDevices: { execute(): Promise<Result<RpcResponse<'v2.phone.q.devices'>, AppError>> }; watch: Pick<AppWatch, 'automationModeOf'>; ui: Pick<UiBackendManager, 'state'>; lease: Pick<DeviceLease, 'current'>; screenClass: () => ScreenClass | null }); devices(): Promise<Result<RpcResponse<'v2.phone.q.devices'>, AppError>>; device(id: string): Promise<DeviceView | null>; account(id: string): Promise<AppAccountView | null>; accounts(req: { includeRemoved: boolean }): Promise<Result<RpcResponse<'v2.phone.q.accounts'>, AppError>>; journal(req: RpcRequest<'v2.phone.q.journal'>): Promise<Result<RpcResponse<'v2.phone.q.journal'>, AppError>>; probeObserve(req: { runId: string }): Promise<Result<RpcResponse<'v2.phone.q.probe-observe'>, AppError>> }`; `registrationOf(a: AppAccountRecord, counterpart: AppAccountRecord | null): ChannelAccountRegistered`; `class AccountAdmin { constructor(d: { core: Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'accounts' | 'devices'> }); add(input: AccountAddInput): Promise<Result<AppAccountRecord, AppError>>; remove(appAccountId: string): Promise<Result<void, AppError>> }`; `interface AccountAddInput { packageName: PhonePackage; identity: string; displayName: string; androidUserId: number; deviceSerial: string | null; pairWith: string | null }`; `parseAccountArgs(args: readonly string[]): { kind: 'add'; input: AccountAddInput } | { kind: 'remove'; appAccountId: string } | { kind: 'list' } | { kind: 'usage'; message: string }`.

Spec §7.5 "Prob hesapları" (accounts are declared on the machine with `jeeta-phone account add|remove`, each one an app
session opened by hand on the phone; `account-registered` carries the channel, role, identity and probe counterpart and
the conversation builds its account projection from it), §7.8 Telefon screen data; contracts §6.5(c) views, D183, C11-10.
`DeviceView` is plan 05's view with the fields of this plan filled (C11-10): the UI backend, the last classified screen,
the lease (`{holder, intentId, since}`), the intents (`queued`, `oldestQueuedAt`, `unconfirmed` of the last 24 h) and
the newest evidence id from the journal. `q.probe-observe` (monitor only) answers from the ledger: the probe intent, the
business-side observation carrying the run's token, the business reply intent, what the probe app saw from the business
identity after the probe send (at most 20, oldest first), and whether the probe side is healthy (installed, logged in,
not halted, its version validated).

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/application/queries/phone-queries.spec.ts`:

```ts
// v2/services/phone/src/application/queries/phone-queries.spec.ts — synthetic data only (spec §10.6).
import { ok } from '@jeeta/kernel';
import { memoryWorld } from '../../../test/support/memory-world';
import { accountRow, deviceRow, evidenceRow, intentRow, journalRow, observationRow, rid, T, threadRow, versionRow } from '../../../test/support/rows';
import { PhoneViews } from './phone-queries';

async function world() {
  const w = memoryWorld();
  const d = deviceRow();
  await w.devices.insertSeen(null as never, d);
  const probe = accountRow(d.id, { role: 'PROBE', packageName: 'com.whatsapp', identityValue: '+905000000099', versionName: '9.0' });
  const business = accountRow(d.id, { probeCounterpartId: probe.id, versionName: '2.0' });
  probe.probeCounterpartId = business.id;
  w.accounts.rows.push(business, probe);
  await w.versions.ensureSeen(null as never, versionRow({ id: rid(), packageName: 'com.whatsapp', versionName: '9.0', side: 'PROBE', validatedAt: w.clock.wallNow() }));
  const base = { id: d.id, serial: d.serial, label: d.label, model: d.model, androidVersion: d.androidVersion, mode: 'AUTO' as const, state: 'ready' as const, stateSince: null,
    metaRiskAccepted: true, uiAutomation: 'down' as const, screenOn: true, screenClass: null, foregroundPackage: null,
    battery: { pct: 80, charging: true, plugged: true, tempC: 30, thermalStatus: 'none' as const }, connectivity: 'wifi' as const, lease: null,
    intents: { queued: 0, oldestQueuedAt: null, unconfirmed: 0 }, lastEvidenceId: null, observedAt: '2026-10-02T10:00:00.000Z' };
  const views = new PhoneViews({
    core: w, listDevices: { execute: () => Promise.resolve(ok({ devices: [base] })) }, watch: { automationModeOf: () => Promise.resolve('CANARY') },
    ui: { state: () => 'appium' }, lease: { current: () => ({ holder: 'REPLY', intentId: null, token: 'b:1', sinceMs: 0, ageMs: 5 }) }, screenClass: () => 'CHAT',
  });
  return { w, d, probe, business, views };
}

describe('PhoneViews (contracts §6.5(c) views, C11-10)', () => {
  it('fills the device view with the UI backend, screen class, lease, intents and the newest evidence', async () => {
    const s = await world();
    await s.w.intents.insert(null as never, intentRow({ appAccountId: s.business.id }));
    const shot = evidenceRow(s.d.id);
    await s.w.journal.append(null, journalRow(s.d.id, { step: 'CAPTURE_EVIDENCE', evidenceId: shot.id }));
    const r = await s.views.devices();
    expect(r.ok && r.value.devices[0]).toMatchObject({ uiAutomation: 'appium', screenClass: 'CHAT', lease: { holder: 'REPLY', intentId: null }, intents: { queued: 1 }, lastEvidenceId: shot.id });
  });

  it('lists the accounts with their derived mode, send counts and the registrations the conversation refreshes from', async () => {
    const s = await world();
    const r = await s.views.accounts({ includeRemoved: false });
    expect(r.ok && r.value.accounts.map((a) => [a.role, a.automationMode, a.probeCounterpartId]).sort()).toEqual([['BUSINESS', 'CANARY', s.probe.id], ['PROBE', 'CANARY', s.business.id]]);
    expect(r.ok && r.value.registrations.find((x) => x.account.role === 'BUSINESS')).toEqual({
      account: { id: s.business.id, kind: 'WHATSAPP', transport: 'phone', role: 'BUSINESS' }, address: { kind: 'PHONE_E164', value: '+905000000000' },
      displayName: 'Jeeta Test', probeCounterpart: { kind: 'PHONE_E164', value: '+905000000099' },
    });
  });

  it('answers probe-observe from the ledger: probe intent, business sighting, business reply and the PROBE-ACK the probe app saw', async () => {
    const s = await world();
    const run = rid();
    await s.w.intents.insert(null as never, intentRow({ kind: 'PROBE_SEND', priority: 'PROBE', appAccountId: s.probe.id, turnId: null, conversationId: null, author: null, probeRunId: run, probeDepth: 'transport', probeToken: `PRB:${run}.transport.0123456789abcdef`, state: 'SENT', tappedAt: s.w.clock.wallNow() }));
    const bth = threadRow(s.business.id);
    await s.w.threads.insert(null as never, bth);
    await s.w.observations.insert(null as never, observationRow(s.business.id, bth.id, { probeRunId: run }));
    await s.w.intents.insert(null as never, intentRow({ appAccountId: s.business.id, probeRunId: run, state: 'SENT' }));
    const pth = threadRow(s.probe.id);
    await s.w.threads.insert(null as never, pth);
    await s.w.observations.insert(null as never, observationRow(s.probe.id, pth.id, { state: 'LOGGED', logReason: 'PROBE_SIDE', text: `PROBE-ACK ${run}`, textNorm: `PROBE-ACK ${run}`, createdAt: new Date(s.w.clock.wallNow().getTime() + 5_000) }));
    const r = await s.views.probeObserve({ runId: run });
    expect(r).toMatchObject({ ok: true, value: { runId: run, probeIntent: { state: 'SENT' }, businessReply: { state: 'SENT' }, replies: [{ text: `PROBE-ACK ${run}`, source: 'notification' }], probeSideHealthy: true } });
    expect(await s.views.probeObserve({ runId: rid() })).toMatchObject({ ok: false, error: { code: 'PHONE_PROBE_RUN_NOT_FOUND' } });
    expect(T).toBeDefined();
  });
});
```

`v2/services/phone/src/application/accounts/account-admin.spec.ts`:

```ts
// v2/services/phone/src/application/accounts/account-admin.spec.ts — synthetic data only (spec §10.6).
import { memoryWorld } from '../../../test/support/memory-world';
import { deviceRow, T } from '../../../test/support/rows';
import { parseAccountArgs } from '../../adapters/inbound/cli/account.command';
import { AccountAdmin } from './account-admin';

describe('AccountAdmin and `jeeta-phone account` (spec §7.5 "Prob hesapları", D183)', () => {
  it('registers a business and its paired probe, normalising the identity, and publishes both registrations', async () => {
    const w = memoryWorld();
    await w.devices.insertSeen(null as never, deviceRow({ serial: 'SER-1' }));
    const admin = new AccountAdmin({ core: w });
    const business = await admin.add({ packageName: 'com.whatsapp.w4b', identity: '0500 000 00 00', displayName: 'Kaya Ltd', androidUserId: 0, deviceSerial: null, pairWith: null });
    if (!business.ok) throw new Error(business.error.message);
    expect(business.value).toMatchObject({ channel: 'WHATSAPP', role: 'BUSINESS', identityKind: 'PHONE_E164', identityValue: '+905000000000' });
    const probe = await admin.add({ packageName: 'com.whatsapp', identity: '+90 500 000 00 99', displayName: 'Prob', androidUserId: 0, deviceSerial: 'SER-1', pairWith: business.value.id });
    expect(probe.ok && probe.value.probeCounterpartId).toBe(business.value.id);
    expect((await w.accounts.get(T, business.value.id))?.probeCounterpartId).toBe(probe.ok ? probe.value.id : null);
    expect(w.events.ofType('phone.account-registered').map((e) => (e.data as { account: { role: string } }).account.role)).toEqual(['BUSINESS', 'PROBE', 'BUSINESS']);
    expect(await admin.add({ packageName: 'com.whatsapp.w4b', identity: '+905000000001', displayName: 'x', androidUserId: 0, deviceSerial: null, pairWith: null })).toMatchObject({ ok: false, error: { code: 'PHONE_INVALID_INPUT' } });
    expect(await admin.remove(business.value.id)).toEqual({ ok: true, value: undefined });
    expect(w.events.ofType('phone.account-removed')).toHaveLength(1);
    expect(w.audit.entries().map((a) => [a.action, a.actor])).toContainEqual(['ACCOUNT_REGISTERED', { kind: 'system', id: 'phone:cli' }]);
  });

  it('parses the command line', () => {
    expect(parseAccountArgs(['add', '--package', 'com.instagram.android', '--identity', '@Kaya.Ltd', '--display-name', 'Kaya'])).toEqual({
      kind: 'add', input: { packageName: 'com.instagram.android', identity: '@Kaya.Ltd', displayName: 'Kaya', androidUserId: 0, deviceSerial: null, pairWith: null },
    });
    expect(parseAccountArgs(['remove', '01900000-0000-7000-8000-000000000001'])).toEqual({ kind: 'remove', appAccountId: '01900000-0000-7000-8000-000000000001' });
    expect(parseAccountArgs(['add', '--package', 'com.example'])).toMatchObject({ kind: 'usage' });
    // contracts §6.5(i): the flag is --display-name; a bare --name is not accepted
    expect(parseAccountArgs(['add', '--package', 'com.whatsapp.w4b', '--identity', '+905000000000', '--name', 'Kaya'])).toMatchObject({ kind: 'usage' });
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/queries src/application/accounts`
Expected: FAIL with `Cannot find module './phone-queries'` and `Cannot find module './account-admin'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/queries/phone-queries.ts`:

```ts
// v2/services/phone/src/application/queries/phone-queries.ts — v2.phone.q.devices, q.accounts, q.journal, q.probe-observe
// (contracts §6.5(c); C11-10). Read-only; no lease.
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type {
  AppAccountView, AppError, ChannelAccountRegistered, DeviceView, IntentView, JournalEntryView, RpcRequest, RpcResponse, ScreenClass,
} from '@jeeta/contracts';
import { probeAckRunId } from '../../domain/observations/probe';
import type { AppWatch } from '../apps/app-watch';
import type { PhoneCore } from '../core';
import type { ViewSource } from '../device/set-mode';
import type { DeviceLease } from '../lease/device-lease';
import type { AppAccountRecord } from '../ports/app-account.repository.port';
import type { IntentRecord } from '../ports/intent.repository.port';
import type { UiBackendManager } from '../ui/ui-backend-manager';

export type QueryCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'accounts' | 'devices' | 'intents' | 'observations' | 'journal' | 'versions'>;
const iso = (d: Date | null): string | null => (d === null ? null : d.toISOString());

export function registrationOf(a: AppAccountRecord, counterpart: AppAccountRecord | null): ChannelAccountRegistered {
  return {
    account: { id: a.id, kind: a.channel, transport: 'phone', role: a.role }, address: { kind: a.identityKind, value: a.identityValue },
    displayName: a.displayName, probeCounterpart: counterpart === null || counterpart.removedAt !== null ? null : { kind: counterpart.identityKind, value: counterpart.identityValue },
  };
}
const intentView = (i: IntentRecord): IntentView => ({
  id: i.id, kind: i.kind, priority: i.priority, appAccountId: i.appAccountId, threadId: i.threadId, conversationId: i.conversationId, turnId: i.turnId,
  attemptNo: i.attemptNo, probeRunId: i.probeRunId, state: i.state, outcomeCode: i.outcomeCode, retriable: i.retriable, tombstone: i.tombstone,
  lastStep: i.lastStep, notAfter: i.notAfter.toISOString(), queuedAt: i.queuedAt.toISOString(), startedAt: iso(i.startedAt),
  tapIntendedAt: iso(i.tapIntendedAt), tappedAt: iso(i.tappedAt), settledAt: iso(i.settledAt),
});

export class PhoneViews implements ViewSource {
  constructor(private readonly d: {
    core: QueryCore; listDevices: { execute(): Promise<Result<RpcResponse<'v2.phone.q.devices'>, AppError>> };
    watch: Pick<AppWatch, 'automationModeOf'>; ui: Pick<UiBackendManager, 'state'>; lease: Pick<DeviceLease, 'current'>; screenClass: () => ScreenClass | null;
  }) {}

  async devices(): Promise<Result<RpcResponse<'v2.phone.q.devices'>, AppError>> {
    const base = await this.d.listDevices.execute();
    if (!base.ok) return base;
    const c = this.d.core;
    const now = c.clock.wallNow();
    const stats = await c.intents.stats(c.tenantId, now);
    const lease = this.d.lease.current();
    const out: DeviceView[] = [];
    for (const dv of base.value.devices) {
      const page = await c.journal.list({ tenantId: c.tenantId, deviceId: dv.id, intentId: null, turnId: null, cursor: null, limit: 50 });
      out.push({
        ...dv, uiAutomation: this.d.ui.state(), screenClass: this.d.screenClass(),
        lease: lease === null ? null : { holder: lease.holder, intentId: lease.intentId, since: new Date(now.getTime() - lease.ageMs).toISOString() },
        intents: { queued: stats.queued, oldestQueuedAt: stats.oldestQueuedAgeMs === null ? null : new Date(now.getTime() - stats.oldestQueuedAgeMs).toISOString(), unconfirmed: stats.unconfirmed24h },
        lastEvidenceId: page.rows.find((r) => r.evidenceId !== null)?.evidenceId ?? null,
      });
    }
    return ok({ devices: out });
  }

  async device(id: string): Promise<DeviceView | null> {
    const r = await this.devices();
    return r.ok ? (r.value.devices.find((dv) => dv.id === id) ?? null) : null;
  }

  async account(id: string): Promise<AppAccountView | null> {
    const a = await this.d.core.accounts.get(this.d.core.tenantId, id);
    return a === null ? null : this.view(a);
  }

  private async view(a: AppAccountRecord): Promise<AppAccountView> {
    const c = this.d.core;
    const now = c.clock.wallNow().getTime();
    const version = a.versionName === null ? null : await c.versions.get(c.tenantId, a.packageName, a.role, a.versionName);
    return {
      id: a.id, deviceId: a.deviceId, channel: a.channel, role: a.role, packageName: a.packageName, androidUserId: a.androidUserId,
      identity: { kind: a.identityKind, value: a.identityValue }, displayName: a.displayName, probeCounterpartId: a.probeCounterpartId,
      mode: a.mode, modeReason: a.modeReason, automationMode: await this.d.watch.automationModeOf(a),
      halt: a.haltedAt === null || a.haltReason === null || a.haltMinUntil === null ? null : { at: a.haltedAt.toISOString(), reason: a.haltReason, minUntil: a.haltMinUntil.toISOString(), evidenceId: a.haltEvidenceId },
      installed: a.installed, versionName: a.versionName, validated: version === null ? null : version.validatedAt !== null, loggedIn: a.loggedIn, muted: a.muted,
      lastInboundAt: iso(a.lastInboundAt), lastSendAt: iso(a.lastSendAt),
      sendsLastHour: (await c.intents.countTapIntended(c.tenantId, a.id, new Date(now - 3_600_000))).count,
      sendsLastDay: (await c.intents.countTapIntended(c.tenantId, a.id, new Date(now - 86_400_000))).count,
      removedAt: iso(a.removedAt),
    };
  }

  async accounts(req: { includeRemoved: boolean }): Promise<Result<RpcResponse<'v2.phone.q.accounts'>, AppError>> {
    const c = this.d.core;
    const rows = await c.accounts.list(c.tenantId, { includeRemoved: req.includeRemoved });
    const live = rows.filter((a) => a.removedAt === null);
    const versions = [];
    for (const a of live) {
      const v = a.versionName === null ? null : await c.versions.get(c.tenantId, a.packageName, a.role, a.versionName);
      if (v !== null) versions.push({ packageName: v.packageName, versionName: v.versionName, side: v.side, requiredTurns: v.requiredTurns, canaryTurns: v.canaryTurns, canarySuccesses: v.canarySuccesses, canaryWrongSends: v.canaryWrongSends, firstSeenAt: v.firstSeenAt.toISOString(), validatedAt: iso(v.validatedAt) });
    }
    return ok({
      accounts: await Promise.all(rows.map((a) => this.view(a))),
      registrations: live.map((a) => registrationOf(a, live.find((x) => x.id === a.probeCounterpartId) ?? null)),
      versions,
    });
  }

  async journal(req: RpcRequest<'v2.phone.q.journal'>): Promise<Result<RpcResponse<'v2.phone.q.journal'>, AppError>> {
    const c = this.d.core;
    const page = await c.journal.list({ tenantId: c.tenantId, deviceId: req.deviceId, intentId: req.intentId, turnId: req.turnId, cursor: req.cursor, limit: req.limit });
    const ids = [...new Set(page.rows.map((r) => r.intentId).filter((x): x is string => x !== null))];
    const intents: IntentView[] = [];
    for (const id of ids) { const i = await c.intents.get(c.tenantId, id); if (i !== null) intents.push(intentView(i)); }
    const entries: JournalEntryView[] = page.rows.map((r) => ({
      id: r.id, deviceId: r.deviceId, intentId: r.intentId, jobId: r.jobId, leaseHolder: r.leaseHolder, seq: r.seq, step: r.step, status: r.status,
      code: r.code, backend: r.backend, durationMs: r.durationMs, evidenceId: r.evidenceId, actorKind: r.actorKind as JournalEntryView['actorKind'], actorId: r.actorId, at: r.at.toISOString(),
    }));
    return ok({ entries, intents, nextCursor: page.nextCursor });
  }

  async probeObserve(req: { runId: string }): Promise<Result<RpcResponse<'v2.phone.q.probe-observe'>, AppError>> {
    const c = this.d.core;
    const t = c.tenantId;
    const probeIntent = await c.intents.findProbeSend(t, req.runId);
    if (probeIntent === null || probeIntent.appAccountId === null) return err(domainError('PHONE_PROBE_RUN_NOT_FOUND', 'no probe send for this run'));
    const probe = await c.accounts.get(t, probeIntent.appAccountId);
    const sighting = (await c.observations.findByProbeRun(t, req.runId)).find((o) => o.appAccountId !== probeIntent.appAccountId && o.direction === 'INBOUND') ?? null;
    const reply = await c.intents.findReplyByProbeRun(t, req.runId);
    const since = probeIntent.tappedAt ?? probeIntent.queuedAt;
    const seen = probe === null ? [] : await c.observations.probeSideReplies(t, probe.id, since, 20);
    const version = probe === null || probe.versionName === null ? null : await c.versions.get(t, probe.packageName, probe.role, probe.versionName);
    return ok({
      runId: req.runId,
      probeIntent: { id: probeIntent.id, state: probeIntent.state, outcomeCode: probeIntent.outcomeCode, tappedAt: iso(probeIntent.tappedAt) },
      businessObservedAt: sighting === null ? null : sighting.createdAt.toISOString(),
      businessReply: reply === null ? null : { intentId: reply.id, state: reply.state, outcomeCode: reply.outcomeCode },
      replies: seen.filter((o) => probeAckRunId(o.text) !== null || o.direction === 'INBOUND').slice(0, 20).map((o) => ({
        observationId: o.id, text: o.text.slice(0, 4_096), observedAt: o.createdAt.toISOString(), source: o.firstSource === 'NOTIFICATION' ? 'notification' as const : 'thread-read' as const,
      })),
      probeSideHealthy: probe !== null && probe.installed === true && probe.loggedIn === true && probe.haltedAt === null && version !== null && version.validatedAt !== null,
    });
  }
}
```

`v2/services/phone/src/application/accounts/account-admin.ts`:

```ts
// v2/services/phone/src/application/accounts/account-admin.ts — `jeeta-phone account add|remove` (spec §7.5 "Prob
// hesapları"; D183): an app account is a session opened by hand on the phone; the machine declares it.
import { domainError, err, ok, toE164, type Result } from '@jeeta/kernel';
import { PACKAGE_PROFILE, makeEvent, type Actor, type AppError, type PhonePackage } from '@jeeta/contracts';
import { audit, eventMeta, type PhoneCore } from '../core';
import type { AppAccountRecord } from '../ports/app-account.repository.port';
import { registrationOf } from '../queries/phone-queries';

export interface AccountAddInput { packageName: PhonePackage; identity: string; displayName: string; androidUserId: number; deviceSerial: string | null; pairWith: string | null }
type AdminCore = Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'events' | 'audit' | 'accounts' | 'devices'>;
const CLI: Actor = { kind: 'system', id: 'phone:cli' };

export class AccountAdmin {
  constructor(private readonly d: { core: AdminCore }) {}

  async add(input: AccountAddInput): Promise<Result<AppAccountRecord, AppError>> {
    const c = this.d.core;
    const t = c.tenantId;
    const profile = PACKAGE_PROFILE[input.packageName];
    const devices = await c.devices.list(t);
    const device = input.deviceSerial === null ? (devices.length === 1 ? devices[0] : undefined) : devices.find((x) => x.serial === input.deviceSerial);
    if (device === undefined) return err(domainError('PHONE_DEVICE_NOT_FOUND', 'name the device with --serial (or attach exactly one)'));
    const identity = profile.identityKind === 'PHONE_E164' ? toE164(input.identity) : input.identity.trim().replace(/^@/, '').toLowerCase();
    if (identity === null || identity === '') return err(domainError('PHONE_INVALID_INPUT', 'the identity is not a phone number / username'));
    const counterpart = input.pairWith === null ? null : await c.accounts.get(t, input.pairWith);
    if (input.pairWith !== null && (counterpart === null || counterpart.channel !== profile.channel || counterpart.role === profile.role || counterpart.removedAt !== null)) {
      return err(domainError('PHONE_INVALID_INPUT', '--pair must name a live account of the other role on the same channel'));
    }
    const now = c.clock.wallNow();
    const row: AppAccountRecord = {
      id: c.ids.next(), tenantId: t, deviceId: device.id, channel: profile.channel, role: profile.role, packageName: input.packageName, androidUserId: input.androidUserId,
      identityKind: profile.identityKind, identityValue: identity, displayName: input.displayName, probeCounterpartId: null, mode: 'AUTO', modeReason: 'OPERATOR',
      modeChangedAt: null, haltedAt: null, haltReason: null, haltMinUntil: null, haltEvidenceId: null, installed: null, versionName: null, versionCode: null,
      versionCheckedAt: null, loggedIn: null, loggedInCheckedAt: null, muted: null, lastTouchedAt: null, lastInboundAt: null, lastSendAt: null,
      appAutomationTexts: [], registeredAt: now, removedAt: null,
    };
    let conflict = false;
    await c.uow.run(async (tx) => {
      if (await c.accounts.insert(tx, row) === 'conflict') { conflict = true; return; }
      if (counterpart !== null) await c.accounts.setPair(tx, t, profile.role === 'BUSINESS' ? row.id : counterpart.id, profile.role === 'BUSINESS' ? counterpart.id : row.id);
      await c.audit.append(tx, audit(c, { actor: CLI, action: 'ACCOUNT_REGISTERED', targetKind: 'app_account', targetId: row.id, correlationId: null, detail: { packageName: input.packageName, role: profile.role } }));
      const saved = { ...row, probeCounterpartId: counterpart?.id ?? null };
      const events = [makeEvent('phone.account-registered', registrationOf(saved, counterpart), eventMeta(c, { correlationId: c.ids.next(), causationId: null, actor: CLI }))];
      if (counterpart !== null) events.push(makeEvent('phone.account-registered', registrationOf({ ...counterpart, probeCounterpartId: row.id }, saved), eventMeta(c, { correlationId: c.ids.next(), causationId: null, actor: CLI })));
      await c.events.emit(tx, events);
    });
    if (conflict) return err(domainError('PHONE_INVALID_INPUT', 'a live account already uses this package and Android user'));
    return ok((await c.accounts.get(t, row.id)) ?? row);
  }

  async remove(appAccountId: string): Promise<Result<void, AppError>> {
    const c = this.d.core;
    const a = await c.accounts.get(c.tenantId, appAccountId);
    if (a === null || a.removedAt !== null) return err(domainError('PHONE_APP_ACCOUNT_NOT_FOUND', 'no live app account with this id'));
    await c.uow.run(async (tx) => {
      await c.accounts.markRemoved(tx, c.tenantId, a.id, c.clock.wallNow());
      await c.audit.append(tx, audit(c, { actor: CLI, action: 'ACCOUNT_REMOVED', targetKind: 'app_account', targetId: a.id, correlationId: null, detail: null }));
      await c.events.emit(tx, [makeEvent('phone.account-removed', { account: { id: a.id, kind: a.channel, transport: 'phone', role: a.role } }, eventMeta(c, { correlationId: c.ids.next(), causationId: null, actor: CLI }))]);
    });
    return ok(undefined);
  }
}
```

`v2/services/phone/src/adapters/inbound/cli/account.command.ts`:

```ts
// v2/services/phone/src/adapters/inbound/cli/account.command.ts — argv of `jeeta-phone account add|remove|list` (D183).
import { PHONE_PACKAGES, type PhonePackage } from '@jeeta/contracts';
import type { AccountAddInput } from '../../../application/accounts/account-admin';

export const ACCOUNT_USAGE = 'usage: jeeta-phone account add --package <pkg> --identity <E.164|username> --display-name <name> [--user <n>] [--serial <serial>] [--pair <accountId>] | account remove <accountId> | account list';

export function parseAccountArgs(args: readonly string[]): { kind: 'add'; input: AccountAddInput } | { kind: 'remove'; appAccountId: string } | { kind: 'list' } | { kind: 'usage'; message: string } {
  const [sub, ...rest] = args;
  const opt = (name: string): string | null => { const i = rest.indexOf(name); return i >= 0 ? (rest[i + 1] ?? null) : null; };
  if (sub === 'list') return { kind: 'list' };
  if (sub === 'remove' && rest[0] !== undefined && /^[0-9a-f-]{36}$/.test(rest[0])) return { kind: 'remove', appAccountId: rest[0] };
  if (sub !== 'add') return { kind: 'usage', message: ACCOUNT_USAGE };
  const pkg = opt('--package');
  const identity = opt('--identity');
  const name = opt('--display-name');
  const user = Number(opt('--user') ?? '0');
  if (pkg === null || !(PHONE_PACKAGES as readonly string[]).includes(pkg) || identity === null || name === null || !Number.isInteger(user) || user < 0) return { kind: 'usage', message: ACCOUNT_USAGE };
  return { kind: 'add', input: { packageName: pkg as PhonePackage, identity, displayName: name, androidUserId: user, deviceSerial: opt('--serial'), pairWith: opt('--pair') } };
}
```

`v2/services/phone/src/composition/cli.ts` — three edits, each before → after:

1. The `USAGE` constant: `'usage: jeeta-phone doctor [--fix] [--no-ask] | jeeta-phone migrate up|down [--steps N]|status'` →
   `'usage: jeeta-phone doctor [--fix] [--no-ask] | jeeta-phone migrate up|down [--steps N]|status | jeeta-phone account add|remove|list'`.
2. Imports — the existing line
   `import { migrateDown, migrateUp, PgAuditLog, PgConsumedEvents, PgProcessedCommands, PrismaUnitOfWork } from '@jeeta/persistence-pg';` →
   `import { migrateDown, migrateUp, OutboxEventSink, PgAuditLog, PgConsumedEvents, PgOutboxStore, PgProcessedCommands, PrismaUnitOfWork } from '@jeeta/persistence-pg';`,
   and after the `RunDoctorUseCase` import add:

```ts
import { AccountAdmin } from '../application/accounts/account-admin';
import { ACCOUNT_USAGE, parseAccountArgs } from '../adapters/inbound/cli/account.command';
import { PgAppAccountRepository } from '../adapters/outbound/persistence/app-account.repository.pg';
```

3. Before `async function main(`, add the function below, and in `main` add `if (command === 'account') return account(args);`
   after the `migrate` line:

```ts
// v2/services/phone/src/composition/cli.ts (addition: the account sub-command)
async function account(args: readonly string[]): Promise<number> {
  const parsed = parseAccountArgs(args);
  if (parsed.kind === 'usage') { console.log(parsed.message); return 64; }
  const config = loadConfig(PhoneEnvSchema);
  const clock = new SystemClock();
  const prisma = createPrismaClient(readSecretFile(config.DATABASE_URL_FILE), { max: 2 });
  try {
    const accounts = new PgAppAccountRepository(prisma);
    if (parsed.kind === 'list') {
      for (const a of await accounts.list(config.TENANT_ID, { includeRemoved: false })) console.log(`${a.id}\t${a.packageName}\tuser ${a.androidUserId}\t${a.role}\t${a.displayName}${a.probeCounterpartId === null ? '' : `\tpaired ${a.probeCounterpartId}`}`);
      return 0;
    }
    const admin = new AccountAdmin({ core: {
      tenantId: config.TENANT_ID, clock, ids: new UuidV7Generator(clock), accounts, devices: new PgDeviceRepository(prisma), audit: new PgAuditLog(prisma),
      uow: new PrismaUnitOfWork(prisma, { consumed: new PgConsumedEvents(prisma), processed: new PgProcessedCommands(prisma), clock }),
      events: new OutboxEventSink(new PgOutboxStore(prisma)),        // the running service's relay publishes the rows
    } });
    const r = parsed.kind === 'add' ? await admin.add(parsed.input) : await admin.remove(parsed.appAccountId);
    if (!r.ok) { console.log(`${r.error.code}: ${r.error.message}`); console.log(ACCOUNT_USAGE); return 65; }
    console.log(parsed.kind === 'add' && r.value !== undefined ? `registered ${(r.value as { id: string }).id}` : 'removed');
    return 0;
  } finally {
    await prisma.$disconnect();
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/queries src/application/accounts && pnpm exec tsc -b services/phone`
Expected: `Tests: 5 passed, 5 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/queries v2/services/phone/src/application/accounts v2/services/phone/src/adapters/inbound/cli/account.command.ts \
  v2/services/phone/src/composition/cli.ts \
  && git commit -m "feat(v2-phone): serve the phone read models and register app accounts with jeeta-phone account"
```

### Task 36: The bus inbound adapters: every `v2.phone.*` subject and the `phone--conversation` consumer

**Files:**
- Create: `v2/services/phone/src/adapters/inbound/bus/stored-command.ts`
- Create: `v2/services/phone/src/adapters/inbound/bus/phone.handlers.ts`
- Create: `v2/services/phone/src/adapters/inbound/bus/phone--conversation.consumer.ts`
- Test: `v2/services/phone/src/adapters/inbound/bus/phone-bus.spec.ts`

**Interfaces:**
- Consumes: `MessageBus.handle`, `RpcHandler`, `RpcCall`, `EventHandler`, `RetriableEventError`, `PermanentEventError`, `BusSubscription` (`@jeeta/bus`, plan 01b); `UnitOfWork`, `AbortUnitOfWork` (`@jeeta/persistence`); `CommandCall`, `AppError`, `EventData`, `RpcSubject` from `@jeeta/contracts`; the use cases `AcceptSend`, `CancelSend`, `SendStatusQuery`, `ProbeSend` (Task 26), `SyncThread`, `RequestMessageAcceptance` (Task 32), `SetMode` (Task 32), `DeviceRecover` (Task 33), `ManualInputUseCase` (Task 30), `ValidateAppVersion` (Task 31), `EvidenceQuery`, `ScreenQuery` (Task 34), `PhoneViews` (Task 35), `OnTurnIngested` (Task 24), `EraseContact` (Task 28).
- Produces: `storedCommand<T>(uow: UnitOfWork, tenantId: string, command: CommandCall | null, fn: () => Promise<Result<T, AppError>>): Promise<Result<T, AppError>>`; `interface PhoneUseCases { accept: AcceptSend; cancel: CancelSend; status: SendStatusQuery; probe: ProbeSend; sync: SyncThread; acceptRequest: RequestMessageAcceptance; setMode: SetMode; recover: DeviceRecover; manual: ManualInputUseCase; validate: ValidateAppVersion; evidence: EvidenceQuery; screen: ScreenQuery; views: PhoneViews }`; `phoneHandlers(d: { uow: UnitOfWork; tenantId: string; useCases: PhoneUseCases }): { [S in PhoneSubject]: RpcHandler<S> }` with `type PhoneSubject` = the 16 `v2.phone.cmd.*`/`v2.phone.q.*` subjects other than `dlq-redrive`; `servePhoneBus(bus: MessageBus, handlers: ReturnType<typeof phoneHandlers>): Promise<BusSubscription[]>`; `phoneConversationConsumer(d: { ack: OnTurnIngested; erase: EraseContact }): EventHandler`.

Contracts §6.5(c) table (callers, step-up and timeouts are the §5.8 rows the bus admits before a handler runs, D63),
§6.5(d) "Consumed", §5.3 `phone--conversation` (stream `V2_CONVERSATION`, filters `turn-ingested` and `contact-erased`,
redrivable). Replay modes (D57): `im-send` and `cancel-send` answer the **current** state (their use cases are idempotent
on `turnId`); every other command is **stored**: `storedCommand` first looks the key up (a run that aborts records
nothing), runs the use case, then records the reply — a repeat with the same key gets the first reply and the effect
does not run again ("a timed-out TAP retried with the same key is not tapped twice", contracts §6.5(c)); an error is not
stored, so the same key may run again; the same key with another body is `COMMON_IDEMPOTENCY_MISMATCH`. (A use case's
own transactions cannot run inside the recording transaction: the unit of work serialises runs, plan 01b.) Responders
handle one request at a time per subject (the bus default), which keeps lookup → effect → record free of a race between
two copies of one request.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/adapters/inbound/bus/phone-bus.spec.ts`:

```ts
// v2/services/phone/src/adapters/inbound/bus/phone-bus.spec.ts — synthetic data only (spec §10.6).
import { domainError, err, FakeClock, ok } from '@jeeta/kernel';
import { InMemoryUnitOfWork } from '@jeeta/persistence';
import type { EventEnvelope, EventType } from '@jeeta/contracts';
import { phoneConversationConsumer } from './phone--conversation.consumer';
import { storedCommand } from './stored-command';

const T = '01900000-0000-7000-8000-000000000001';
const command = (requestHash = 'h1') => ({ subject: 'v2.phone.cmd.manual-input', idempotencyKey: 'k-1', requestHash });

describe('storedCommand (D57 "stored")', () => {
  it('a repeat with the same key replays the first reply and runs nothing; an error is not stored; another body is a mismatch', async () => {
    const uow = new InMemoryUnitOfWork({ clock: new FakeClock('2026-10-02T10:00:00.000Z') });
    let taps = 0;
    const tap = () => { taps++; return Promise.resolve(ok({ tapped: taps })); };
    expect(await storedCommand(uow, T, command(), tap)).toEqual({ ok: true, value: { tapped: 1 } });
    expect(await storedCommand(uow, T, command(), tap)).toEqual({ ok: true, value: { tapped: 1 } });
    expect(taps).toBe(1);
    expect(await storedCommand(uow, T, command('h2'), tap)).toMatchObject({ ok: false, error: { code: 'COMMON_IDEMPOTENCY_MISMATCH' } });
    let tries = 0;
    const flaky = () => { tries++; return Promise.resolve(tries === 1 ? err(domainError('PHONE_LEASE_BUSY', 'busy', { retriable: true })) : ok({ done: true })); };
    const k2 = { subject: 'v2.phone.cmd.set-mode', idempotencyKey: 'k-2', requestHash: 'h' };
    expect(await storedCommand(uow, T, k2, flaky)).toMatchObject({ ok: false, error: { code: 'PHONE_LEASE_BUSY' } });
    expect(await storedCommand(uow, T, k2, flaky)).toEqual({ ok: true, value: { done: true } });
    expect(await storedCommand(uow, T, null, tap)).toMatchObject({ ok: false, error: { code: 'COMMON_VALIDATION_FAILED' } });
  });
});

describe('phoneConversationConsumer (contracts §6.5(d) "Consumed")', () => {
  const envelope = (type: EventType, data: unknown): EventEnvelope<EventType> => ({
    id: '01900000-0000-7000-8000-0000000000f1', type, version: 1, occurredAt: '2026-10-02T10:00:00.000Z', tenantId: T,
    correlationId: '01900000-0000-7000-8000-0000000000f2', causationId: null, actor: { kind: 'service', id: 'conversation' }, data,
  });
  const meta = { consumer: 'phone--conversation' as const, stream: 'V2_CONVERSATION' as const, streamSeq: 7, subject: 'x', deliveryCount: 1, redrive: false };
  it('routes turn-ingested and contact-erased, skips duplicates, and classifies a failure for the runner', async () => {
    const seen: string[] = [];
    const consumer = phoneConversationConsumer({
      ack: { execute: (d: { ledgerRef: { id: string } }) => { seen.push(`ack:${d.ledgerRef.id}`); return Promise.resolve(seen.length > 1 ? 'duplicate' : 'done'); } } as never,
      erase: { execute: () => Promise.reject(new Error('db down')) } as never,
    });
    const ingested = envelope('conversation.turn-ingested', { channelAccountId: T, ledgerRef: { kind: 'observed_message', id: 'o-1' }, externalMessageId: 'obs:o-1', turnId: T, conversationId: T, contactId: T, duplicate: false });
    expect(await consumer(ingested, meta)).toBeUndefined();
    expect(await consumer(ingested, meta)).toBe('skip');
    await expect(consumer(envelope('conversation.contact-erased', { erasureId: T, contactId: T, channelAccountId: T, channel: 'WHATSAPP', mergedContactIds: [], conversationIds: [], inboundLedgerRefs: [], requestedAt: '2026-10-02T10:00:00.000Z', reapplied: false }), meta))
      .rejects.toMatchObject({ name: 'RetriableEventError' });
    expect(await consumer(envelope('conversation.turn-settled', {}), meta)).toBe('skip');
    expect(seen).toEqual(['ack:o-1', 'ack:o-1']);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/inbound/bus`
Expected: FAIL with `Cannot find module './phone--conversation.consumer'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/adapters/inbound/bus/stored-command.ts`:

```ts
// v2/services/phone/src/adapters/inbound/bus/stored-command.ts — replay mode "stored" (contracts §1.6, D57) for commands
// whose use cases run their own transactions: look the key up, run, record.
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { AppError, CommandCall } from '@jeeta/contracts';
import { AbortUnitOfWork, type UnitOfWork } from '@jeeta/persistence';

export async function storedCommand<T>(uow: UnitOfWork, tenantId: string, command: CommandCall | null, fn: () => Promise<Result<T, AppError>>): Promise<Result<T, AppError>> {
  if (command === null) return err(domainError('COMMON_VALIDATION_FAILED', 'an idempotency key is required'));
  const key = { ...command, tenantId };
  const look = await uow.run<null>(() => Promise.reject(new AbortUnitOfWork(domainError('COMMON_INTERNAL', 'lookup only'))), { command: { ...key, responseOf: () => null } });
  if (look.kind === 'replayed-command') return ok(look.response as T);
  if (look.kind === 'idempotency-mismatch') return err(domainError('COMMON_IDEMPOTENCY_MISMATCH', 'this key was used with another request'));
  const r = await fn();
  if (!r.ok) return r;                                                       // errors are not stored
  const rec = await uow.run(() => Promise.resolve(r.value), { command: { ...key, responseOf: (v: T) => v } });
  return rec.kind === 'replayed-command' ? ok(rec.response as T) : ok(r.value);
}
```

`v2/services/phone/src/adapters/inbound/bus/phone.handlers.ts`:

```ts
// v2/services/phone/src/adapters/inbound/bus/phone.handlers.ts — the responders of every v2.phone.* subject (contracts
// §6.5(c)). Admission (schema, callers, tenant, deadline, step-up) already ran in the bus (D63); the handlers map data
// and call info onto the use cases.
import type { BusSubscription, MessageBus, RpcHandler } from '@jeeta/bus';
import type { RequestEnvelope } from '@jeeta/contracts';
import type { UnitOfWork } from '@jeeta/persistence';
import type { ValidateAppVersion } from '../../../application/apps/validate-app-version';
import type { ManualInputUseCase } from '../../../application/device/manual-input';
import type { SetMode } from '../../../application/device/set-mode';
import type { AcceptSend } from '../../../application/intents/accept-send';
import type { CancelSend } from '../../../application/intents/cancel-send';
import type { ProbeSend } from '../../../application/intents/probe-send';
import type { SendStatusQuery } from '../../../application/intents/send-status';
import type { PhoneViews } from '../../../application/queries/phone-queries';
import type { DeviceRecover } from '../../../application/use-cases/device-recover.use-case';
import type { EvidenceQuery } from '../../../application/use-cases/evidence-query.use-case';
import type { RequestMessageAcceptance } from '../../../application/use-cases/request-message-acceptance.use-case';
import type { ScreenQuery } from '../../../application/use-cases/screen-query.use-case';
import type { SyncThread } from '../../../application/use-cases/sync-thread.use-case';
import { storedCommand } from './stored-command';

export interface PhoneUseCases {
  accept: AcceptSend; cancel: CancelSend; status: SendStatusQuery; probe: ProbeSend; sync: SyncThread; acceptRequest: RequestMessageAcceptance;
  setMode: SetMode; recover: DeviceRecover; manual: ManualInputUseCase; validate: ValidateAppVersion; evidence: EvidenceQuery; screen: ScreenQuery; views: PhoneViews;
}
export type PhoneSubject =
  | 'v2.phone.cmd.im-send' | 'v2.phone.cmd.cancel-send' | 'v2.phone.q.send-status' | 'v2.phone.cmd.probe-send' | 'v2.phone.cmd.sync-thread'
  | 'v2.phone.cmd.accept-message-request' | 'v2.phone.cmd.set-mode' | 'v2.phone.cmd.device-recover' | 'v2.phone.cmd.manual-input'
  | 'v2.phone.cmd.validate-app-version' | 'v2.phone.q.devices' | 'v2.phone.q.accounts' | 'v2.phone.q.screen' | 'v2.phone.q.journal'
  | 'v2.phone.q.evidence' | 'v2.phone.q.probe-observe';

const callOf = (r: RequestEnvelope<unknown>) => ({ idempotencyKey: r.idempotencyKey, correlationId: r.correlationId, causationId: r.id, actor: r.actor });
const ctxOf = (r: RequestEnvelope<unknown>) => ({ actor: r.actor, correlationId: r.correlationId });

export function phoneHandlers(d: { uow: UnitOfWork; tenantId: string; useCases: PhoneUseCases }): { [S in PhoneSubject]: RpcHandler<S> } {
  const u = d.useCases;
  return {
    'v2.phone.cmd.im-send': (r) => u.accept.execute(r.data, callOf(r)),                                  // current state
    'v2.phone.cmd.cancel-send': (r) => u.cancel.execute(r.data.turnId, callOf(r)),                       // current state
    'v2.phone.q.send-status': (r) => u.status.execute(r.data.turnId),
    'v2.phone.cmd.probe-send': (r, call) => storedCommand(d.uow, d.tenantId, call.command, () => u.probe.execute(r.data, callOf(r))),
    'v2.phone.cmd.sync-thread': (r, call) => storedCommand(d.uow, d.tenantId, call.command, () => u.sync.execute(r.data)),
    'v2.phone.cmd.accept-message-request': (r, call) => storedCommand(d.uow, d.tenantId, call.command, () => u.acceptRequest.execute(r.data, ctxOf(r))),
    'v2.phone.cmd.set-mode': (r, call) => storedCommand(d.uow, d.tenantId, call.command, () => u.setMode.execute(r.data, ctxOf(r))),
    'v2.phone.cmd.device-recover': (r, call) => storedCommand(d.uow, d.tenantId, call.command, () => u.recover.execute(r.data, ctxOf(r))),
    'v2.phone.cmd.manual-input': (r, call) => storedCommand(d.uow, d.tenantId, call.command, () => u.manual.execute(r.data, ctxOf(r))),
    'v2.phone.cmd.validate-app-version': (r, call) => storedCommand(d.uow, d.tenantId, call.command, () => u.validate.execute(r.data, ctxOf(r))),
    'v2.phone.q.devices': () => u.views.devices(),
    'v2.phone.q.accounts': (r) => u.views.accounts(r.data),
    'v2.phone.q.screen': (r) => u.screen.execute(r.data, ctxOf(r)),
    'v2.phone.q.journal': (r) => u.views.journal(r.data),
    'v2.phone.q.evidence': (r) => u.evidence.execute(r.data, ctxOf(r)),
    'v2.phone.q.probe-observe': (r) => u.views.probeObserve(r.data),
  };
}

/** Registers every responder (contracts §5.8: queue group per service; one request at a time per subject). */
export async function servePhoneBus(bus: MessageBus, h: ReturnType<typeof phoneHandlers>): Promise<BusSubscription[]> {
  return Promise.all([
    bus.handle('v2.phone.cmd.im-send', h['v2.phone.cmd.im-send']),
    bus.handle('v2.phone.cmd.cancel-send', h['v2.phone.cmd.cancel-send']),
    bus.handle('v2.phone.q.send-status', h['v2.phone.q.send-status']),
    bus.handle('v2.phone.cmd.probe-send', h['v2.phone.cmd.probe-send']),
    bus.handle('v2.phone.cmd.sync-thread', h['v2.phone.cmd.sync-thread']),
    bus.handle('v2.phone.cmd.accept-message-request', h['v2.phone.cmd.accept-message-request']),
    bus.handle('v2.phone.cmd.set-mode', h['v2.phone.cmd.set-mode']),
    bus.handle('v2.phone.cmd.device-recover', h['v2.phone.cmd.device-recover']),
    bus.handle('v2.phone.cmd.manual-input', h['v2.phone.cmd.manual-input']),
    bus.handle('v2.phone.cmd.validate-app-version', h['v2.phone.cmd.validate-app-version']),
    bus.handle('v2.phone.q.devices', h['v2.phone.q.devices']),
    bus.handle('v2.phone.q.accounts', h['v2.phone.q.accounts']),
    bus.handle('v2.phone.q.screen', h['v2.phone.q.screen']),
    bus.handle('v2.phone.q.journal', h['v2.phone.q.journal']),
    bus.handle('v2.phone.q.evidence', h['v2.phone.q.evidence']),
    bus.handle('v2.phone.q.probe-observe', h['v2.phone.q.probe-observe']),
    bus.serveDlqRedrive(),
  ]);
}
```

`v2/services/phone/src/adapters/inbound/bus/phone--conversation.consumer.ts`:

```ts
// v2/services/phone/src/adapters/inbound/bus/phone--conversation.consumer.ts — durable consumer phone--conversation
// (contracts §5.3, §6.5(d) "Consumed"): turn-ingested acks the observation, contact-erased runs the phone's erasure.
import type { EventData } from '@jeeta/contracts';
import { PermanentEventError, RetriableEventError, type EventHandler } from '@jeeta/bus';
import type { EraseContact } from '../../../application/erasure/erase-contact';
import type { OnTurnIngested } from '../../../application/observations/turn-ingested';

export function phoneConversationConsumer(d: { ack: OnTurnIngested; erase: EraseContact }): EventHandler {
  return async (event, meta) => {
    const dedupe = { tenantId: event.tenantId, consumer: meta.consumer, eventId: event.id, eventType: event.type };
    const ctx = { dedupe, correlationId: event.correlationId, causationId: event.id };
    try {
      if (event.type === 'conversation.turn-ingested') {
        const data = event.data as EventData<'conversation.turn-ingested'>;
        const out = await d.ack.execute({ ledgerRef: data.ledgerRef, turnId: data.turnId, conversationId: data.conversationId, contactId: data.contactId }, ctx);
        return out === 'done' ? undefined : 'skip';
      }
      if (event.type === 'conversation.contact-erased') {
        const data = event.data as EventData<'conversation.contact-erased'>;
        const out = await d.erase.execute({
          erasureId: data.erasureId, contactId: data.contactId, mergedContactIds: data.mergedContactIds, conversationIds: data.conversationIds,
          inboundLedgerRefs: data.inboundLedgerRefs,
        }, ctx);
        return out === 'done' ? undefined : 'skip';
      }
      return 'skip';
    } catch (e) {
      if (e instanceof PermanentEventError) throw e;
      throw new RetriableEventError('PHONE_CONSUMER_FAILED', String((e as Error)?.message ?? e));   // infrastructure: nak with back-off
    }
  };
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/inbound/bus && pnpm exec tsc -b services/phone`
Expected: `Tests: 2 passed, 2 total`; `tsc -b` prints nothing (the handler map is checked against every subject's request and response type).

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/adapters/inbound/bus/stored-command.ts v2/services/phone/src/adapters/inbound/bus/phone.handlers.ts \
  v2/services/phone/src/adapters/inbound/bus/phone--conversation.consumer.ts v2/services/phone/src/adapters/inbound/bus/phone-bus.spec.ts \
  && git commit -m "feat(v2-phone): serve every phone subject with stored replies and consume turn-ingested and contact-erased"
```

### Task 37: Composition: the messaging core in `wiring.ts`, its heartbeat checks and the architecture rules

**Files:**
- Create: `v2/services/phone/src/domain/health/messaging-evaluators.ts`
- Create: `v2/services/phone/src/composition/messaging.ts`
- Create: `v2/services/phone/src/composition/messaging-checks.ts`
- Create: `v2/services/phone/src/adapters/inbound/jobs/job-handlers.ts`
- Create: `v2/services/phone/src/adapters/inbound/schedule/tickers.ts`
- Create: `v2/tools/arch/phone-messaging.arch.spec.ts`
- Modify: `v2/services/phone/src/composition/wiring.ts` (plan 05)
- Modify: `v2/services/phone/test/support/phone-test-app.ts` (plan 05)
- Test: `v2/services/phone/src/domain/health/messaging-evaluators.spec.ts`
- Test: `v2/services/phone/src/composition/messaging-checks.spec.ts`
- Test: `v2/services/phone/src/adapters/inbound/jobs/job-handlers.spec.ts`
- Test: `v2/services/phone/src/adapters/inbound/schedule/tickers.spec.ts`

**Interfaces:**
- Consumes: every application class of Tasks 13–35 and the adapters of Tasks 14–17, 34, 36; plan 05's `configurePhoneApp`, `PhoneOverrides`, `DeviceMonitor.snapshot()`, `ListDevicesUseCase`, `KvRiskGate`, `SystemdUnits`, `AppiumStatusProbe`; plan 01b's `startTicker`, `HealthRegistry.define`, `registerStandardChecks` (`jobs` option), `JobRunner` (`JobRunnerOptions { db; handlers; workerId; clock; scheduler; logger }`), `PgJobQueue(db, { ids, clock, onEnqueued })`, `PgOutboxStore`, `BusCommandClient(bus, { tenantId, ids, clock, sleeper })`, `MessageBus.consume`, `ProcessWatchdog.registerLoop`, `GracefulShutdown.register`; `CheckVerdict` (plan 05 `domain/health/phone-evaluators.ts`); `LEASE_HOLD_MS`, `NOTIFICATION_PACKAGE_FAMILIES`, `ReconcileThreadJobPayloadSchema`, `CheckId`, `Metrics` from `@jeeta/contracts`; plan 01c's `walkFiles`, `assertSingleImportSite`, `assertNoPattern` (`@jeeta/test-kit`).
- Produces: the evaluators `evaluateUiAutomation`, `evaluateUiRoundtrip`, `evaluateNotifPoll`, `evaluateLease`, `evaluateIntents`, `evaluateInboundForward`, `evaluateSecurityDialog`, `evaluateEvidenceStore`, `evaluateApp`, `evaluateAppVersion`, `evaluateUnknownDialog`, `evaluateProbeMarker`, `evaluateChannel` (each `(input) => CheckVerdict`); in `adapters/inbound/schedule/tickers.ts` (D300): `interface PeriodicTask { name: string; intervalMs: number; run: () => Promise<void> }`, `interface PhoneTickerDeps`, `phoneTickers(d: PhoneTickerDeps): { periodic: PeriodicTask[]; retentionLastOkAgeMs(): number }`; in `adapters/inbound/jobs/job-handlers.ts` (D300): `interface PhoneJobUseCases { reconcile: Pick<ReconcileThread, 'execute'>; acceptRequest: Pick<AcceptMessageRequestJob, 'execute'>; recover: Pick<RecoverDeviceJob, 'execute'> }`, `phoneJobHandlers(u: PhoneJobUseCases): Readonly<Record<string, JobHandler>>`; `interface MessagingDeps`; `interface Messaging { core: PhoneCore; handlers: ReturnType<typeof phoneHandlers>; consumer: EventHandler; jobHandlers: Readonly<Record<string, JobHandler>>; periodic: PeriodicTask[]; intentRunner: IntentRunner; restart: RestartRecovery; reader: NotificationReader; ui: UiBackendManager; lease: DeviceLease; watch: AppWatch; functional: FunctionalRead; ingest: IngestObservations; accounts: AccountAdmin; activeDevice: () => ActiveDevice | null; retentionLastOkAgeMs: () => number }`; `buildMessaging(d: MessagingDeps): Messaging`; `defineMessagingChecks(d: MessagingCheckDeps): { onActiveDevice(deviceId: string): void; refreshAccounts(): Promise<void> }`.

Spec §6.4 (the watchdog loops; shutdown 60 s), §9.2 (the 1 Hz heartbeat reads only memory), §7.5 "Kalp atışı alanları",
§12.1 (the order: the restart rule runs before the intent runner); contracts §6.5(b) tickers and job kinds, §6.5(f) checks
of this plan (the rest are plan 05's), §8.11 catalog rows (cadence and tier must match: `phone.ui-roundtrip`, `phone.app`,
`phone.app-version` are K2 60 s, `phone.evidence-store` K1 5 s, the others K1 1 s), §13.2 rules 5 and 8, C11-12.
`messaging.ts` builds the plan's objects from plan 05's adapters and returns what `wiring.ts` registers; the job kinds
and the tickers themselves are inbound adapters (spec §6.1 puts the scheduler under `adapters/inbound/`; contracts D300,
§9.3): `adapters/inbound/jobs/job-handlers.ts` decodes each job's payload and calls its use case,
`adapters/inbound/schedule/tickers.ts` declares the tickers as thin closures over the use cases and keeps the last
successful run of `phone.evidence-prune` and `phone.ledger-retention`, which `wiring.ts` folds into the `lastOkAgeMs` of
plan 05's `phone.retention` check (contracts §6.5(f): the age of the oldest last success of the three, counted from
process start before the first; C11-22, D320). `phone.backend-return` checks the active, ready device under the lease
(Task 20, D202). `wiring.ts` replaces plan 05's `q.devices` responder with the full phone surface, starts the consumer
gated on `phone.db`, a `JobRunner` with the three job kinds, the tickers, their watchdog loops and their shutdown
steps, and runs the restart rule once before the intent runner's first tick.

The production flow registry is `PRODUCTION_FLOWS` (empty in this plan): with no driver every account is `HUMAN_ONLY`
(C11-2), the reader and the runner find nothing to do, and the phone keeps reporting the device, the apps and the
evidence store — the state plans 12 and 13 start from.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/domain/health/messaging-evaluators.spec.ts`:

```ts
// v2/services/phone/src/domain/health/messaging-evaluators.spec.ts — contracts §6.5(f) "down when" rules of plan 11.
import {
  evaluateApp, evaluateAppVersion, evaluateChannel, evaluateEvidenceStore, evaluateInboundForward, evaluateIntents, evaluateLease, evaluateNotifPoll,
  evaluateProbeMarker, evaluateSecurityDialog, evaluateUiAutomation, evaluateUiRoundtrip, evaluateUnknownDialog,
} from './messaging-evaluators';

describe('messaging check evaluators (contracts §6.5(f))', () => {
  it('device checks', () => {
    expect(evaluateUiAutomation({ state: 'raw-adb', backendSwitches1h: 1 })).toEqual({ state: 'up', detail: null, metrics: { uiAutomation: 'raw-adb', backendSwitches1h: 1 } });
    expect(evaluateUiAutomation({ state: 'down', backendSwitches1h: 0 }).state).toBe('down');
    expect(evaluateUiRoundtrip({ state: 'unknown', lastScreenReadAgeMs: null }).state).toBe('unknown');
    expect(evaluateNotifPoll({ gated: true, lagMs: null, lastOkAgeMs: null, notifUnrouted: 0, notifUnkeyed: 0, notifIgnored: 0, lastError: null }).state).toBe('unknown');
    expect(evaluateNotifPoll({ gated: false, lagMs: 120, lastOkAgeMs: 5_001, notifUnrouted: 2, notifUnkeyed: 0, notifIgnored: 0, lastError: 'MARKER_MISSING' })).toEqual({
      state: 'down', detail: 'MARKER_MISSING', metrics: { 'notifPoll.lagMs': 120, 'notifPoll.lastOkAgeMs': 5_001, notifUnrouted: 2, notifUnkeyed: 0 },
    });
    expect(evaluateLease({ holder: 'REPLY', ageMs: 130_001 }).state).toBe('down');
    expect(evaluateLease({ holder: 'REPLY', ageMs: 129_999 }).state).toBe('up');
    expect(evaluateLease(null)).toEqual({ state: 'up', detail: null, metrics: { 'lease.holder': null, 'lease.ageMs': null } });
    expect(evaluateSecurityDialog('USB_DEBUG_OTHER_KEY')).toEqual({ state: 'down', detail: 'USB_DEBUG_OTHER_KEY', metrics: { dialogId: 'USB_DEBUG_OTHER_KEY' } });
  });

  it('service and account checks', () => {
    expect(evaluateIntents({ queued: 1, oldestQueuedAgeMs: 300_001, unconfirmed24h: 0, sendsLastHour: 3 }).state).toBe('down');
    expect(evaluateInboundForward({ pending: 1, oldestAgeMs: 10, failed: 1 }).state).toBe('down');
    expect(evaluateEvidenceStore({ evidenceBytes: 10, diskUsedPct: 96, captureMode: 'journal-only' }).state).toBe('down');
    const app = { role: 'BUSINESS' as const, installed: true, versionName: '1.0', validated: true, mode: 'AUTO' as const, automationMode: 'AUTO' as const, loggedIn: true, muted: false, halted: false };
    expect(evaluateApp(app).state).toBe('up');
    expect(evaluateApp({ ...app, muted: true }).state).toBe('down');
    expect(evaluateApp({ ...app, role: 'PROBE', muted: true }).state).toBe('up');
    expect(evaluateApp({ ...app, halted: true }).state).toBe('down');
    expect(evaluateAppVersion({ versionName: '1.1', validated: false, canaryTurns: 3, requiredTurns: 20 }).state).toBe('down');
    expect(evaluateUnknownDialog({ mode: 'HUMAN_ONLY', modeReason: 'UNKNOWN_DIALOG', dialogSeenAgeMs: 5 }).state).toBe('down');
    expect(evaluateProbeMarker({ probeMarkerMissing1h: 1 }).state).toBe('down');
    expect(evaluateChannel({ lastInboundAgeMs: null, lastSendAgeMs: 5 }).state).toBe('up');
  });
});
```

`v2/services/phone/src/composition/messaging-checks.spec.ts` — every check is defined against the real `HealthRegistry`,
which refuses a name, tier or cadence that differs from `CHECK_CATALOG` (contracts §8.11):

```ts
// v2/services/phone/src/composition/messaging-checks.spec.ts — the checks of plan 11 match CHECK_CATALOG and follow the device and the accounts.
import { FakeClock } from '@jeeta/kernel';
import { HealthRegistry } from '@jeeta/platform';
import type { AppAccountRecord } from '../application/ports/app-account.repository.port';
import { accountRow, versionRow } from '../../test/support/rows';
import { defineMessagingChecks, type MessagingCheckDeps } from './messaging-checks';

describe('defineMessagingChecks (contracts §6.5(f), §8.11)', () => {
  const clock = new FakeClock('2026-10-02T10:00:00.000Z');
  let accounts: AppAccountRecord[] = [];
  const deps = (registry: HealthRegistry): MessagingCheckDeps => ({
    registry, clock,
    ui: { state: () => 'raw-adb', switchesLastHour: () => 1 } as unknown as MessagingCheckDeps['ui'],
    functional: { metrics: () => ({ state: 'unknown', lastScreenReadAgeMs: null }) } as unknown as MessagingCheckDeps['functional'],
    reader: { metrics: () => ({ gated: false, lagMs: 10, lastOkAgeMs: 900, notifUnrouted: 0, notifUnkeyed: 0, notifIgnored: 0, lastError: null }) } as unknown as MessagingCheckDeps['reader'],
    lease: { oldestUnreleased: () => null } as unknown as MessagingCheckDeps['lease'],
    watch: { securityDialog: () => null, automationModeOf: () => Promise.resolve('AUTO'), unknownDialogAgeMs: () => null } as unknown as MessagingCheckDeps['watch'],
    ingest: { probeMarkerMissing1h: () => 0 } as unknown as MessagingCheckDeps['ingest'],
    evidenceStore: { usage: () => Promise.resolve({ bytes: 10, diskUsedPct: 40 }) } as unknown as MessagingCheckDeps['evidenceStore'],
    intents: () => Promise.resolve({ queued: 0, oldestQueuedAgeMs: null, unconfirmed24h: 0, sendsLastHour: 0 }),
    forward: () => Promise.resolve({ pending: 0, oldestAgeMs: null, failed: 0 }),
    accounts: () => Promise.resolve(accounts),
    version: () => Promise.resolve(versionRow({ validatedAt: clock.wallNow() })),
  });
  const names = (r: HealthRegistry): string[] => r.evaluateAll().map((c) => c.name).sort();

  it('defines every check with the catalog tier and cadence, per device and per account', async () => {
    const registry = new HealthRegistry({ service: 'phone', clock, scheduler: clock });
    const m = defineMessagingChecks(deps(registry));
    accounts = [accountRow('D1', { id: 'A1', role: 'BUSINESS', versionName: '1.0' }), accountRow('D1', { id: 'A2', role: 'PROBE', versionName: '1.0' })];
    m.onActiveDevice('D1');
    await m.refreshAccounts();
    expect(names(registry)).toEqual([
      'phone.app-version:A1', 'phone.app-version:A2', 'phone.app:A1', 'phone.app:A2', 'phone.channel:A1', 'phone.evidence-store', 'phone.inbound-forward',
      'phone.intents', 'phone.lease:D1', 'phone.notif-poll:D1', 'phone.probe-marker:A1', 'phone.security-dialog:D1', 'phone.ui-automation:D1',
      'phone.ui-roundtrip:D1', 'phone.unknown-dialog:A1', 'phone.unknown-dialog:A2',
    ]);
  });

  it('follows the active device and re-defines the account checks without a duplicate', async () => {
    const registry = new HealthRegistry({ service: 'phone', clock, scheduler: clock });
    const m = defineMessagingChecks(deps(registry));
    accounts = [accountRow('D2', { id: 'A1', role: 'BUSINESS', versionName: '1.0' })];
    m.onActiveDevice('D1');
    m.onActiveDevice('D2');
    await m.refreshAccounts();
    accounts = [];
    await m.refreshAccounts();
    expect(names(registry)).toEqual([
      'phone.evidence-store', 'phone.inbound-forward', 'phone.intents', 'phone.lease:D2', 'phone.notif-poll:D2', 'phone.security-dialog:D2',
      'phone.ui-automation:D2', 'phone.ui-roundtrip:D2',
    ]);
  });
});
```

`v2/services/phone/src/adapters/inbound/jobs/job-handlers.spec.ts`:

```ts
// v2/services/phone/src/adapters/inbound/jobs/job-handlers.spec.ts — plan 11's job kinds decode their payload and call one
// use case each (contracts §6.5(b); D300).
import type { JobRecord, JobResult } from '@jeeta/persistence';
import { phoneJobHandlers } from './job-handlers';

const ACCOUNT = '01900000-0000-7000-8000-0000000000a1';
const THREAD = '01900000-0000-7000-8000-0000000000b1';
const job = (kind: string, payload: Record<string, unknown>): JobRecord => ({
  id: 'j1', tenantId: '01900000-0000-7000-8000-000000000001', kind, runAt: new Date(0), payload, dedupKey: null, attempts: 0, maxAttempts: 5,
  correlationId: null, createdAt: new Date(0),
});

describe('phoneJobHandlers (contracts §6.5(b); D300)', () => {
  it('registers the three job kinds and hands each use case its decoded payload', async () => {
    const seen: Array<[string, unknown]> = [];
    const use = (name: string) => ({ execute: (input: unknown): Promise<JobResult> => { seen.push([name, input]); return Promise.resolve({ kind: 'done' }); } });
    const h = phoneJobHandlers({ reconcile: use('reconcile'), acceptRequest: use('accept'), recover: use('recover') });
    expect(Object.keys(h).sort()).toEqual(['phone.accept-message-request', 'phone.reconcile-thread', 'phone.recover']);
    const signal = new AbortController().signal;
    await h['phone.reconcile-thread']?.(job('phone.reconcile-thread', { appAccountId: ACCOUNT, threadId: null, trigger: 'OPERATOR' }), signal);
    await h['phone.accept-message-request']?.(job('phone.accept-message-request', { appAccountId: ACCOUNT, threadId: THREAD, requestedBy: 'op' }), signal);
    await h['phone.recover']?.(job('phone.recover', { deviceId: 'D1', rung: 'WAKE_SCREEN', reason: 'screen off', requestedBy: 'monitor' }), signal);
    expect(seen).toEqual([
      ['reconcile', { id: 'j1', payload: { appAccountId: ACCOUNT, threadId: null, trigger: 'OPERATOR' } }],
      ['accept', { id: 'j1', payload: { appAccountId: ACCOUNT, threadId: THREAD, requestedBy: 'op' } }],
      ['recover', { id: 'j1', payload: { deviceId: 'D1', rung: 'WAKE_SCREEN', appAccountId: null, reason: 'screen off', requestedBy: 'monitor' } }],
    ]);
  });
});
```

`v2/services/phone/src/adapters/inbound/schedule/tickers.spec.ts`:

```ts
// v2/services/phone/src/adapters/inbound/schedule/tickers.spec.ts — plan 11's tickers are thin closures over use cases
// (D300); phone.backend-return checks the active device under the lease (D320); phone.retention sees both prunes (C11-22).
import { FakeClock } from '@jeeta/kernel';
import { PHONE_LIMITS } from '@jeeta/contracts';
import { phoneTickers, type PhoneTickerDeps } from './tickers';

function rig() {
  const clock = new FakeClock('2026-10-02T10:00:00.000Z');
  const calls: string[] = [];
  const state = {
    zone: false, restarted: false, pruneFails: false,
    device: { id: 'D1', serial: 'emulator-5554', ready: true } as { id: string; serial: string; ready: boolean } | null,
  };
  const tick = (name: string) => ({ tick: (): Promise<unknown> => { calls.push(name); return Promise.resolve(); } });
  const deps: PhoneTickerDeps = {
    clock, device: () => state.device, lease: { tryAcquire: () => null },
    ui: { checkReturn: (serial) => { calls.push(`backend-return:${serial}`); return Promise.resolve('BUSY'); } },
    reader: tick('notif-poll'), intentRunner: tick('intent-runner'), restart: { execute: () => { calls.push('restart'); return Promise.resolve(); } },
    watch: { versionTick: () => { calls.push('version-check'); return Promise.resolve(); }, loginTick: () => { calls.push('login-check'); return Promise.resolve(); } },
    functional: tick('functional-check'), canary: tick('canary'), sweep: tick('sweep'), forward: tick('forward-reconcile'), echo: tick('echo-recheck'),
    evidencePrune: { tick: () => (state.pruneFails ? Promise.reject(new Error('phone.db down')) : Promise.resolve()) },
    ledgerRetention: tick('ledger-retention'),
    timeZone: { known: () => state.zone, read: () => { calls.push('read-zone'); state.zone = true; return Promise.resolve(); } },
    restartDone: { done: () => state.restarted, mark: () => { state.restarted = true; } },
  };
  const t = phoneTickers(deps);
  const run = (name: string): Promise<void> => {
    const p = t.periodic.find((x) => x.name === name);
    if (p === undefined) throw new Error(`no ticker ${name}`);
    return p.run();
  };
  return { clock, calls, state, t, run };
}

describe('phoneTickers (contracts §6.5(b); C11-22, D300, D320)', () => {
  it('declares plan 11 tickers with their cadences', () => {
    const { t } = rig();
    expect(t.periodic.map((p) => [p.name, p.intervalMs])).toEqual([
      ['phone.notif-poll', PHONE_LIMITS.notifPollIntervalMs], ['phone.intent-runner', 1_000], ['phone.version-check', PHONE_LIMITS.versionCheckIntervalMs],
      ['phone.login-check', 60_000], ['phone.functional-check', 60_000], ['phone.backend-return', 60_000], ['phone.canary', 60_000],
      ['phone.sweep', PHONE_LIMITS.sweepIntervalMs], ['phone.forward-reconcile', 30_000], ['phone.evidence-prune', 3_600_000], ['phone.ledger-retention', 3_600_000],
    ]);
  });

  it('the intent runner waits for the phone time zone and runs the restart rule once before its first tick (spec §12.1, C11-16)', async () => {
    const { calls, state, run } = rig();
    await run('phone.intent-runner');
    expect(calls).toEqual([]);
    await run('phone.notif-poll');                        // the first poll reads the zone, then polls
    expect(calls).toEqual(['read-zone', 'notif-poll']);
    await run('phone.intent-runner');
    await run('phone.intent-runner');
    expect(calls.slice(2)).toEqual(['restart', 'intent-runner', 'intent-runner']);
    expect(state.restarted).toBe(true);
  });

  it('phone.backend-return checks the ready active device; without one it does nothing (D202, D320)', async () => {
    const { calls, state, run } = rig();
    await run('phone.backend-return');
    expect(calls).toEqual(['backend-return:emulator-5554']);
    state.device = { id: 'D1', serial: 'emulator-5554', ready: false };
    await run('phone.backend-return');
    state.device = null;
    await run('phone.backend-return');
    expect(calls).toHaveLength(1);
  });

  it('phone.retention sees the older of the two last prunes, counted from start; a failed prune does not refresh it (C11-22)', async () => {
    const { clock, state, t, run } = rig();
    await clock.advance(1_000);
    expect(t.retentionLastOkAgeMs()).toBe(1_000);
    await run('phone.ledger-retention');
    expect(t.retentionLastOkAgeMs()).toBe(1_000);        // the evidence prune has not succeeded yet
    await run('phone.evidence-prune');
    expect(t.retentionLastOkAgeMs()).toBe(0);
    await clock.advance(3_600_000);
    await run('phone.ledger-retention');
    state.pruneFails = true;
    await expect(run('phone.evidence-prune')).rejects.toThrow('phone.db down');
    expect(t.retentionLastOkAgeMs()).toBe(3_600_000);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/health/messaging-evaluators src/composition/messaging-checks src/adapters/inbound/jobs src/adapters/inbound/schedule`
Expected: FAIL with `Cannot find module './messaging-evaluators'`, `Cannot find module './messaging-checks'`, `Cannot find module './job-handlers'` and `Cannot find module './tickers'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/health/messaging-evaluators.ts`:

```ts
// v2/services/phone/src/domain/health/messaging-evaluators.ts — the "down when" rules of the checks plan 11 reports
// (contracts §6.5(f)); pure. Metric keys are the spec's heartbeat field names, flattened with dots (D23).
import { LEASE_HOLD_MS, type AppAccountMode, type AppModeReason, type AutomationMode, type LeaseHolder } from '@jeeta/contracts';
import type { CheckVerdict } from './phone-evaluators';

const LEASE_STUCK_GRACE_MS = 10_000;            // contracts §6.5(f) phone.lease: "> the holder's LEASE_HOLD_MS + 10 s"
const NOTIF_LAST_OK_DOWN_MS = 5_000;            // phone.notif-poll: lastOkAgeMs > 5000
const INTENT_OLDEST_DOWN_MS = 300_000;          // phone.intents: intents.oldestAgeMs > 300000
const up = (metrics: CheckVerdict['metrics'], detail: string | null = null): CheckVerdict => ({ state: 'up', detail, metrics });
const down = (detail: string, metrics: CheckVerdict['metrics']): CheckVerdict => ({ state: 'down', detail, metrics });

export const evaluateUiAutomation = (s: { state: 'appium' | 'raw-adb' | 'down'; backendSwitches1h: number }): CheckVerdict =>
  (s.state === 'down' ? down('NO_UI_BACKEND', { uiAutomation: s.state, backendSwitches1h: s.backendSwitches1h }) : up({ uiAutomation: s.state, backendSwitches1h: s.backendSwitches1h }));

export const evaluateUiRoundtrip = (s: { state: 'up' | 'down' | 'unknown'; lastScreenReadAgeMs: number | null }): CheckVerdict =>
  ({ state: s.state, detail: s.state === 'down' ? 'K2_READ_FAILED' : null, metrics: { lastScreenReadAgeMs: s.lastScreenReadAgeMs } });

export function evaluateNotifPoll(m: { gated: boolean; lagMs: number | null; lastOkAgeMs: number | null; notifUnrouted: number; notifUnkeyed: number; notifIgnored: number; lastError: string | null }): CheckVerdict {
  const metrics = { 'notifPoll.lagMs': m.lagMs, 'notifPoll.lastOkAgeMs': m.lastOkAgeMs, notifUnrouted: m.notifUnrouted, notifUnkeyed: m.notifUnkeyed };
  if (m.gated || m.lastOkAgeMs === null) return { state: 'unknown', detail: m.gated ? 'RISK_GATE_CLOSED' : null, metrics };
  return m.lastOkAgeMs > NOTIF_LAST_OK_DOWN_MS ? down(m.lastError ?? 'NO_READABLE_DUMP', metrics) : up(metrics);
}

export function evaluateLease(l: { holder: LeaseHolder; ageMs: number } | null): CheckVerdict {
  if (l === null) return up({ 'lease.holder': null, 'lease.ageMs': null });
  const metrics = { 'lease.holder': l.holder, 'lease.ageMs': l.ageMs };
  return l.ageMs > LEASE_HOLD_MS[l.holder] + LEASE_STUCK_GRACE_MS ? down('LEASE_STUCK', metrics) : up(metrics);
}

export function evaluateIntents(s: { queued: number; oldestQueuedAgeMs: number | null; unconfirmed24h: number; sendsLastHour: number }): CheckVerdict {
  const metrics = { 'intents.queued': s.queued, 'intents.oldestAgeMs': s.oldestQueuedAgeMs, unconfirmed: s.unconfirmed24h, sendsLastHour: s.sendsLastHour };
  return s.oldestQueuedAgeMs !== null && s.oldestQueuedAgeMs > INTENT_OLDEST_DOWN_MS ? down('QUEUE_STALLED', metrics) : up(metrics);
}

export function evaluateInboundForward(s: { pending: number; oldestAgeMs: number | null; failed: number }): CheckVerdict {
  const metrics = { forwardPending: s.pending, forwardOldestAgeMs: s.oldestAgeMs, forwardFailed: s.failed };
  return s.failed > 0 ? down('FORWARD_FAILED', metrics) : up(metrics);
}

export const evaluateSecurityDialog = (dialogId: string | null): CheckVerdict =>
  (dialogId === null ? up({ dialogId: null }) : down(dialogId, { dialogId }));

export function evaluateEvidenceStore(s: { evidenceBytes: number; diskUsedPct: number; captureMode: 'full' | 'journal-only' }): CheckVerdict {
  const metrics = { evidenceBytes: s.evidenceBytes, diskUsedPct: s.diskUsedPct, captureMode: s.captureMode };
  return s.captureMode === 'journal-only' ? down('DISK_FULL', metrics) : up(metrics);
}

export function evaluateApp(a: { role: 'BUSINESS' | 'PROBE'; installed: boolean | null; versionName: string | null; validated: boolean | null; mode: AppAccountMode; automationMode: AutomationMode; loggedIn: boolean | null; muted: boolean | null; halted: boolean }): CheckVerdict {
  const metrics = { installed: a.installed, versionName: a.versionName, validated: a.validated, mode: a.mode, automationMode: a.automationMode, loggedIn: a.loggedIn, muted: a.muted, halted: a.halted };
  if (a.installed === false) return down('NOT_INSTALLED', metrics);
  if (a.loggedIn === false) return down('LOGGED_OUT', metrics);
  if (a.halted) return down('HALTED', metrics);
  if (a.role === 'BUSINESS' && a.muted === true) return down('MUTED', metrics);
  return up(metrics);
}

export const evaluateAppVersion = (v: { versionName: string | null; validated: boolean | null; canaryTurns: number; requiredTurns: number }): CheckVerdict =>
  (v.validated === true ? up({ ...v }) : down('VERSION_NOT_VALIDATED', { ...v }));

export const evaluateUnknownDialog = (s: { mode: AppAccountMode; modeReason: AppModeReason; dialogSeenAgeMs: number | null }): CheckVerdict =>
  (s.mode === 'HUMAN_ONLY' && s.modeReason === 'UNKNOWN_DIALOG' ? down('UNKNOWN_DIALOG', { dialogSeenAgeMs: s.dialogSeenAgeMs }) : up({ dialogSeenAgeMs: s.dialogSeenAgeMs }));

export const evaluateProbeMarker = (s: { probeMarkerMissing1h: number }): CheckVerdict =>
  (s.probeMarkerMissing1h > 0 ? down('PROBE_MARKER_MISSING', { probeMarkerMissing1h: s.probeMarkerMissing1h }) : up({ probeMarkerMissing1h: 0 }));

export const evaluateChannel = (s: { lastInboundAgeMs: number | null; lastSendAgeMs: number | null }): CheckVerdict => up({ ...s });
```

`v2/services/phone/src/composition/messaging-checks.ts`:

```ts
// v2/services/phone/src/composition/messaging-checks.ts — the heartbeat checks plan 11 reports (contracts §6.5(f));
// plan 05's checks.ts reports the rest. Sources read memory or run short samplers; the 1 Hz heartbeat does no IO.
import type { Clock } from '@jeeta/kernel';
import type { CheckId } from '@jeeta/contracts';
import type { CheckHandle, Evaluation, HealthRegistry, SampleOutcome } from '@jeeta/platform';
import type { CheckVerdict } from '../domain/health/phone-evaluators';
import {
  evaluateApp, evaluateAppVersion, evaluateChannel, evaluateEvidenceStore, evaluateInboundForward, evaluateIntents, evaluateLease, evaluateNotifPoll,
  evaluateProbeMarker, evaluateSecurityDialog, evaluateUiAutomation, evaluateUiRoundtrip, evaluateUnknownDialog,
} from '../domain/health/messaging-evaluators';
import type { AppWatch } from '../application/apps/app-watch';
import type { FunctionalRead } from '../application/device/functional-read';
import type { DeviceLease } from '../application/lease/device-lease';
import type { IngestObservations } from '../application/observations/ingest-observations';
import type { NotificationReader } from '../application/observations/notification-reader';
import type { AppAccountRecord } from '../application/ports/app-account.repository.port';
import type { EvidenceStore } from '../application/ports/evidence-store.port';
import type { ValidatedVersionRecord } from '../application/ports/validated-version.repository.port';
import type { UiBackendManager } from '../application/ui/ui-backend-manager';

const K1 = 1_000;
const K2 = 60_000;
const EVIDENCE_MS = 5_000;
const asEval = (v: CheckVerdict, ref: Evaluation['ref'] = null): Evaluation => ({ state: v.state, detail: v.detail, metrics: v.metrics, ref });
const unknown = <V>(o: SampleOutcome<V>): Evaluation => ({ state: 'unknown', detail: o.ok ? null : o.error, metrics: {}, ref: null });

export interface MessagingCheckDeps {
  registry: HealthRegistry; clock: Clock; ui: UiBackendManager; functional: FunctionalRead; reader: NotificationReader; lease: DeviceLease;
  watch: AppWatch; ingest: IngestObservations; evidenceStore: EvidenceStore;
  intents: () => Promise<{ queued: number; oldestQueuedAgeMs: number | null; unconfirmed24h: number; sendsLastHour: number }>;
  forward: () => Promise<{ pending: number; oldestAgeMs: number | null; failed: number }>;
  accounts: () => Promise<AppAccountRecord[]>;
  version: (packageName: string, side: 'BUSINESS' | 'PROBE', versionName: string) => Promise<ValidatedVersionRecord | null>;
}

export function defineMessagingChecks(d: MessagingCheckDeps): { onActiveDevice(deviceId: string): void; refreshAccounts(): Promise<void> } {
  const r = d.registry;
  r.define<Awaited<ReturnType<MessagingCheckDeps['intents']>>>({
    name: 'phone.intents', tier: 'K1', readiness: false, cadenceMs: K1, source: { kind: 'sampler', timeoutMs: 900, sample: d.intents },
    evaluate: (o) => (o.ok ? asEval(evaluateIntents(o.value)) : unknown(o)),
  });
  r.define<Awaited<ReturnType<MessagingCheckDeps['forward']>>>({
    name: 'phone.inbound-forward', tier: 'K1', readiness: false, cadenceMs: K1, source: { kind: 'sampler', timeoutMs: 900, sample: d.forward },
    evaluate: (o) => (o.ok ? asEval(evaluateInboundForward(o.value)) : unknown(o)),
  });
  r.define<{ bytes: number; diskUsedPct: number }>({
    name: 'phone.evidence-store', tier: 'K1', readiness: false, cadenceMs: EVIDENCE_MS, source: { kind: 'sampler', timeoutMs: 4_500, sample: () => d.evidenceStore.usage() },
    evaluate: (o) => (o.ok ? asEval(evaluateEvidenceStore({ evidenceBytes: o.value.bytes, diskUsedPct: o.value.diskUsedPct, captureMode: o.value.diskUsedPct >= 95 ? 'journal-only' : 'full' })) : unknown(o)),
  });

  let deviceHandles: Array<CheckHandle<unknown>> = [];
  let accountHandles: Array<CheckHandle<unknown>> = [];
  let activeId: string | null = null;
  const id = (check: string, subject: string): CheckId => `${check}:${subject}`;

  return {
    onActiveDevice(deviceId: string): void {
      if (activeId === deviceId) return;
      for (const h of deviceHandles) h.remove();
      activeId = deviceId;
      const ref = { service: 'phone' as const, kind: 'device' as const, id: deviceId };
      deviceHandles = [
        r.define({ name: id('phone.ui-automation', deviceId), tier: 'K1', readiness: false, cadenceMs: K1, source: { kind: 'memory', read: () => ({ state: d.ui.state(), backendSwitches1h: d.ui.switchesLastHour() }) }, evaluate: (o) => (o.ok ? asEval(evaluateUiAutomation(o.value), ref) : unknown(o)) }),
        r.define({ name: id('phone.ui-roundtrip', deviceId), tier: 'K2', readiness: false, cadenceMs: K2, source: { kind: 'memory', read: () => d.functional.metrics() }, evaluate: (o) => (o.ok ? asEval(evaluateUiRoundtrip(o.value), ref) : unknown(o)) }),
        r.define({ name: id('phone.notif-poll', deviceId), tier: 'K1', readiness: false, cadenceMs: K1, source: { kind: 'memory', read: () => d.reader.metrics() }, evaluate: (o) => (o.ok ? asEval(evaluateNotifPoll(o.value), ref) : unknown(o)) }),
        r.define({ name: id('phone.lease', deviceId), tier: 'K1', readiness: false, cadenceMs: K1, source: { kind: 'memory', read: () => d.lease.oldestUnreleased() }, evaluate: (o) => (o.ok ? asEval(evaluateLease(o.value === null ? null : { holder: o.value.holder, ageMs: o.value.ageMs }), ref) : unknown(o)) }),
        r.define({ name: id('phone.security-dialog', deviceId), tier: 'K1', readiness: false, cadenceMs: K1, source: { kind: 'memory', read: () => d.watch.securityDialog()?.dialogId ?? null }, evaluate: (o) => (o.ok ? asEval(evaluateSecurityDialog(o.value), ref) : unknown(o)) }),
      ] as Array<CheckHandle<unknown>>;
    },
    async refreshAccounts(): Promise<void> {
      for (const h of accountHandles) h.remove();
      accountHandles = [];
      const now = d.clock.wallNow().getTime();
      for (const a of await d.accounts()) {
        const ref = { service: 'phone' as const, kind: 'app_account' as const, id: a.id };
        const version = a.versionName === null ? null : await d.version(a.packageName, a.role, a.versionName);
        const automationMode = await d.watch.automationModeOf(a);
        const app = { role: a.role, installed: a.installed, versionName: a.versionName, validated: version === null ? null : version.validatedAt !== null, mode: a.mode, automationMode, loggedIn: a.loggedIn, muted: a.muted, halted: a.haltedAt !== null };
        accountHandles.push(r.define({ name: id('phone.app', a.id), tier: 'K2', readiness: false, cadenceMs: K2, source: { kind: 'memory', read: () => app }, evaluate: (o) => (o.ok ? asEval(evaluateApp(o.value), ref) : unknown(o)) }) as CheckHandle<unknown>);
        accountHandles.push(r.define({ name: id('phone.app-version', a.id), tier: 'K2', readiness: false, cadenceMs: K2, source: { kind: 'memory', read: () => ({ versionName: a.versionName, validated: app.validated, canaryTurns: version?.canaryTurns ?? 0, requiredTurns: version?.requiredTurns ?? 0 }) }, evaluate: (o) => (o.ok ? asEval(evaluateAppVersion(o.value), ref) : unknown(o)) }) as CheckHandle<unknown>);
        accountHandles.push(r.define({ name: id('phone.unknown-dialog', a.id), tier: 'K1', readiness: false, cadenceMs: K1, source: { kind: 'memory', read: () => ({ mode: a.mode, modeReason: a.modeReason, dialogSeenAgeMs: d.watch.unknownDialogAgeMs(a.id) }) }, evaluate: (o) => (o.ok ? asEval(evaluateUnknownDialog(o.value), ref) : unknown(o)) }) as CheckHandle<unknown>);
        if (a.role === 'BUSINESS') {
          accountHandles.push(r.define({ name: id('phone.probe-marker', a.id), tier: 'K1', readiness: false, cadenceMs: K1, source: { kind: 'memory', read: () => ({ probeMarkerMissing1h: d.ingest.probeMarkerMissing1h(a.id) }) }, evaluate: (o) => (o.ok ? asEval(evaluateProbeMarker(o.value), ref) : unknown(o)) }) as CheckHandle<unknown>);
          accountHandles.push(r.define({ name: id('phone.channel', a.id), tier: 'K1', readiness: false, cadenceMs: K1, source: { kind: 'memory', read: () => ({ lastInboundAgeMs: a.lastInboundAt === null ? null : now - a.lastInboundAt.getTime(), lastSendAgeMs: a.lastSendAt === null ? null : now - a.lastSendAt.getTime() }) }, evaluate: (o) => (o.ok ? asEval(evaluateChannel(o.value), ref) : unknown(o)) }) as CheckHandle<unknown>);
        }
      }
    },
  };
}
```

Each account's checks are re-defined from fresh rows every minute (the version-check ticker calls `refreshAccounts`), so a
K2 60 s check always reads at most a minute-old account row.

`v2/services/phone/src/adapters/inbound/jobs/job-handlers.ts`:

```ts
// v2/services/phone/src/adapters/inbound/jobs/job-handlers.ts — plan 11's job kinds (contracts §6.5(b); D300): thin
// closures that decode a job's payload and call its use case; wiring.ts hands them to the JobRunner.
import { ReconcileThreadJobPayloadSchema, type RecoveryRung } from '@jeeta/contracts';
import type { JobHandler } from '@jeeta/persistence';
import type { ReconcileThread } from '../../../application/observations/reconcile-thread';
import type { AcceptMessageRequestJob } from '../../../application/use-cases/accept-message-request-job.use-case';
import type { RecoverDeviceJob } from '../../../application/use-cases/recover-device-job.use-case';

export interface PhoneJobUseCases {
  reconcile: Pick<ReconcileThread, 'execute'>;
  acceptRequest: Pick<AcceptMessageRequestJob, 'execute'>;
  recover: Pick<RecoverDeviceJob, 'execute'>;
}

export function phoneJobHandlers(u: PhoneJobUseCases): Readonly<Record<string, JobHandler>> {
  return {
    'phone.reconcile-thread': (job) => u.reconcile.execute({ id: job.id, payload: ReconcileThreadJobPayloadSchema.parse(job.payload) }),
    'phone.accept-message-request': (job) => u.acceptRequest.execute({ id: job.id, payload: {
      appAccountId: String(job.payload['appAccountId']), threadId: String(job.payload['threadId']), requestedBy: String(job.payload['requestedBy']),
    } }),
    'phone.recover': (job) => u.recover.execute({ id: job.id, payload: {
      deviceId: String(job.payload['deviceId']), rung: String(job.payload['rung']) as RecoveryRung,
      appAccountId: typeof job.payload['appAccountId'] === 'string' ? job.payload['appAccountId'] : null,
      reason: String(job.payload['reason']), requestedBy: String(job.payload['requestedBy']),
    } }),
  };
}
```

`v2/services/phone/src/adapters/inbound/schedule/tickers.ts`:

```ts
// v2/services/phone/src/adapters/inbound/schedule/tickers.ts — plan 11's tickers (contracts §6.5(b); C11-22, D300, D320):
// thin closures over the use cases; wiring.ts runs each through startTicker and skips a run while phone.db is not up.
// The last successful runs of phone.evidence-prune and phone.ledger-retention feed phone.retention (contracts §6.5(f):
// lastOkAgeMs is the age of the oldest last success, counted from process start before the first).
import type { Clock } from '@jeeta/kernel';
import { PHONE_LIMITS } from '@jeeta/contracts';
import type { DeviceLease } from '../../../application/lease/device-lease';
import type { ActiveDevice } from '../../../application/observations/notification-reader';
import type { UiBackendManager } from '../../../application/ui/ui-backend-manager';

export interface PeriodicTask { name: string; intervalMs: number; run: () => Promise<void> }
interface Tick { tick(): Promise<unknown> }
export interface PhoneTickerDeps {
  clock: Clock;
  device: () => ActiveDevice | null;
  lease: Pick<DeviceLease, 'tryAcquire'>;
  ui: Pick<UiBackendManager, 'checkReturn'>;
  reader: Tick; intentRunner: Tick; functional: Tick; canary: Tick; sweep: Tick; forward: Tick; echo: Tick; evidencePrune: Tick; ledgerRetention: Tick;
  restart: { execute(): Promise<unknown> };
  watch: { versionTick(): Promise<void>; loginTick(): Promise<void> };
  /** The phone's time zone (C11-16): read() tries once more; until known() nothing is read or sent. */
  timeZone: { known(): boolean; read(): Promise<void> };
  /** The restart rule ran once (spec §12.1); the composition's wake on a new intent reads the same flag. */
  restartDone: { done(): boolean; mark(): void };
}

export function phoneTickers(d: PhoneTickerDeps): { periodic: PeriodicTask[]; retentionLastOkAgeMs(): number } {
  const startedMs = d.clock.monotonicMs();
  const lastOk: { evidence: number | null; ledger: number | null } = { evidence: null, ledger: null };
  const periodic: PeriodicTask[] = [
    { name: 'phone.notif-poll', intervalMs: PHONE_LIMITS.notifPollIntervalMs, run: async () => { if (!d.timeZone.known()) await d.timeZone.read(); if (d.timeZone.known()) await d.reader.tick(); } },
    // spec §12.1: the restart rule settles every in-flight intent before the runner's first tick; until it has run once
    // (Postgres down at boot) the runner does nothing, and start() never waits for it.
    { name: 'phone.intent-runner', intervalMs: 1_000, run: async () => {
      if (!d.timeZone.known()) return;
      if (!d.restartDone.done()) { await d.restart.execute(); d.restartDone.mark(); }
      await d.intentRunner.tick();
    } },
    { name: 'phone.version-check', intervalMs: PHONE_LIMITS.versionCheckIntervalMs, run: async () => { await d.timeZone.read(); await d.watch.versionTick(); } },
    { name: 'phone.login-check', intervalMs: 60_000, run: () => d.watch.loginTick() },
    { name: 'phone.functional-check', intervalMs: 60_000, run: async () => { await d.functional.tick(); } },
    // D202, D320: a check counts only when an Appium session could be established on the active device (Task 20)
    { name: 'phone.backend-return', intervalMs: 60_000, run: async () => {
      const device = d.device();
      if (device !== null && device.ready) await d.ui.checkReturn(device.serial, d.lease);
    } },
    { name: 'phone.canary', intervalMs: 60_000, run: async () => { await d.canary.tick(); } },
    { name: 'phone.sweep', intervalMs: PHONE_LIMITS.sweepIntervalMs, run: async () => { await d.sweep.tick(); } },
    { name: 'phone.forward-reconcile', intervalMs: 30_000, run: async () => { await d.forward.tick(); await d.echo.tick(); } },
    { name: 'phone.evidence-prune', intervalMs: 3_600_000, run: async () => { await d.evidencePrune.tick(); lastOk.evidence = d.clock.monotonicMs(); } },
    { name: 'phone.ledger-retention', intervalMs: 3_600_000, run: async () => { await d.ledgerRetention.tick(); lastOk.ledger = d.clock.monotonicMs(); } },
  ];
  return {
    periodic,
    retentionLastOkAgeMs: () => {
      const now = d.clock.monotonicMs();
      return Math.max(now - (lastOk.evidence ?? startedMs), now - (lastOk.ledger ?? startedMs));
    },
  };
}
```

A watchdog rebuild restarts a ticker with the same `PeriodicTask`, so the recorded successes and the start stamp survive
it: a rebuild never makes a failing prune look fresh.

`v2/services/phone/src/composition/messaging.ts`:

```ts
// v2/services/phone/src/composition/messaging.ts — plan 11's objects, assembled from plan 05's adapters for wiring.ts.
import { RealSleeper, type Clock, type IdGenerator, type Scheduler, type Sleeper } from '@jeeta/kernel';
import { NOTIFICATION_PACKAGE_FAMILIES, type AdbPort, type NotificationSource, type UiDriver } from '@jeeta/contracts';
import type { CommandBus, EventHandler, MessageBus } from '@jeeta/bus';
import type { AuditLog, EventSink, JobHandler, JobQueue, OutboxStore, UnitOfWork } from '@jeeta/persistence';
import type { SqlClient } from '@jeeta/persistence-pg';
import type { Logger } from '@jeeta/platform';
import { phoneHandlers } from '../adapters/inbound/bus/phone.handlers';
import { phoneConversationConsumer } from '../adapters/inbound/bus/phone--conversation.consumer';
import { phoneJobHandlers } from '../adapters/inbound/jobs/job-handlers';
import { phoneTickers, type PeriodicTask } from '../adapters/inbound/schedule/tickers';
import { DumpsysNotificationSource } from '../adapters/outbound/adb/dumpsys-notification-source.adapter';
import { RawAdbUiDriver } from '../adapters/outbound/adb/raw-adb-ui-driver.adapter';
import { AppiumUiDriver, appiumConnector } from '../adapters/outbound/appium/appium-ui-driver.adapter';
import { SendTap } from '../adapters/outbound/apps/send-tap';
import { BusConversationClient } from '../adapters/outbound/bus/conversation-client.bus-adapter';
import { BusSendPermit, KvSendsHalted } from '../adapters/outbound/bus/send-fence.bus-adapter';
import { RingThreadKeyHasher } from '../adapters/outbound/crypto/thread-key-hasher.adapter';
import { FsEvidenceStore } from '../adapters/outbound/evidence/fs-evidence-store.adapter';
import { PgAppAccountRepository } from '../adapters/outbound/persistence/app-account.repository.pg';
import { PgEvidenceRepository } from '../adapters/outbound/persistence/evidence.repository.pg';
import { PgIntentRepository } from '../adapters/outbound/persistence/intent.repository.pg';
import { PgJournalRepository } from '../adapters/outbound/persistence/journal.repository.pg';
import { PgObservedMessageRepository } from '../adapters/outbound/persistence/observed-message.repository.pg';
import { PgThreadRepository } from '../adapters/outbound/persistence/thread.repository.pg';
import { PgThreadTombstoneRepository } from '../adapters/outbound/persistence/thread-tombstone.repository.pg';
import { PgValidatedVersionRepository } from '../adapters/outbound/persistence/validated-version.repository.pg';
import { AccountAdmin } from '../application/accounts/account-admin';
import { AppWatch } from '../application/apps/app-watch';
import { CanaryBookkeeping } from '../application/apps/canary';
import { ValidateAppVersion } from '../application/apps/validate-app-version';
import type { PhoneCore } from '../application/core';
import type { DeviceMonitor } from '../application/device/device-monitor';
import { FunctionalRead } from '../application/device/functional-read';
import { ManualInputUseCase } from '../application/device/manual-input';
import { SetMode } from '../application/device/set-mode';
import { EraseContact } from '../application/erasure/erase-contact';
import { FlowRunner } from '../application/flows/flow-runner';
import { RestartRecovery } from '../application/flows/restart-recovery';
import { AcceptSend } from '../application/intents/accept-send';
import { CancelSend } from '../application/intents/cancel-send';
import { IntentRunner } from '../application/intents/intent-runner';
import { ProbeSend } from '../application/intents/probe-send';
import { SendStatusQuery } from '../application/intents/send-status';
import { DeviceLease } from '../application/lease/device-lease';
import { EchoRecheck } from '../application/observations/echo-recheck';
import { ForwardReconcile } from '../application/observations/forward-reconcile';
import { IngestObservations } from '../application/observations/ingest-observations';
import { MergeIdentity } from '../application/observations/merge-identity';
import { NotificationReader, type ActiveDevice } from '../application/observations/notification-reader';
import { ReconcileThread } from '../application/observations/reconcile-thread';
import { Sweep } from '../application/observations/sweep';
import { OnTurnIngested } from '../application/observations/turn-ingested';
import type { AppFlowRegistry } from '../application/ports/app-flow-registry.port';
import type { AppiumServerProbe } from '../application/ports/appium-server.port';
import type { DeviceRepository } from '../application/ports/device.repository.port';
import type { EvidenceStore } from '../application/ports/evidence-store.port';
import type { HostUnits } from '../application/ports/host-units.port';
import type { RiskGatePort } from '../application/ports/risk-gate.port';
import type { SendTapPort } from '../application/ports/send-tap.port';
import { PhoneViews } from '../application/queries/phone-queries';
import { UiBackendManager } from '../application/ui/ui-backend-manager';
import { AcceptMessageRequestJob } from '../application/use-cases/accept-message-request-job.use-case';
import { DeviceRecover } from '../application/use-cases/device-recover.use-case';
import { EvidencePrune } from '../application/use-cases/evidence-prune.use-case';
import { EvidenceQuery } from '../application/use-cases/evidence-query.use-case';
import { LedgerRetention } from '../application/use-cases/ledger-retention.use-case';
import type { ListDevicesUseCase } from '../application/use-cases/list-devices.use-case';
import { RecoverDeviceJob } from '../application/use-cases/recover-device-job.use-case';
import { RequestMessageAcceptance } from '../application/use-cases/request-message-acceptance.use-case';
import { ScreenQuery } from '../application/use-cases/screen-query.use-case';
import { SyncThread } from '../application/use-cases/sync-thread.use-case';
import type { PhoneEnv } from './config';

export type { PeriodicTask } from '../adapters/inbound/schedule/tickers';
export interface MessagingDeps {
  config: PhoneEnv; clock: Clock; ids: IdGenerator; scheduler: Scheduler; logger: Logger; db: SqlClient; uow: UnitOfWork; events: EventSink; audit: AuditLog;
  jobs: JobQueue; outbox: Pick<OutboxStore, 'requeue'>; bus: MessageBus; commands: CommandBus; adb: AdbPort; monitor: DeviceMonitor; units: HostUnits;
  appiumStatus: AppiumServerProbe; riskGate: RiskGatePort; devices: DeviceRepository; listDevices: ListDevicesUseCase; flows: AppFlowRegistry; bootId: string;
  keyRing: string;                                                       // content of PHONE_SECRET_KEYS_FILE
  overrides?: { appium?: UiDriver; raw?: UiDriver; notifications?: NotificationSource; evidenceStore?: EvidenceStore; sleeper?: Sleeper; sendTap?: SendTapPort; families?: readonly string[] };
}
export interface Messaging {
  core: PhoneCore; handlers: ReturnType<typeof phoneHandlers>; consumer: EventHandler; jobHandlers: Readonly<Record<string, JobHandler>>;
  periodic: PeriodicTask[]; intentRunner: IntentRunner; restart: RestartRecovery; reader: NotificationReader; ui: UiBackendManager; lease: DeviceLease;
  watch: AppWatch; functional: FunctionalRead; ingest: IngestObservations; accounts: AccountAdmin; activeDevice: () => ActiveDevice | null;
  /** C11-22, D320: the age of the older last success of phone.evidence-prune and phone.ledger-retention (tickers.ts). */
  retentionLastOkAgeMs: () => number;
}

export function buildMessaging(d: MessagingDeps): Messaging {
  const c = d.config;
  const core: PhoneCore = {
    tenantId: c.TENANT_ID, clock: d.clock, ids: d.ids, uow: d.uow, events: d.events, audit: d.audit, jobs: d.jobs, log: d.logger,
    devices: d.devices, accounts: new PgAppAccountRepository(d.db), threads: new PgThreadRepository(d.db), tombstones: new PgThreadTombstoneRepository(d.db),
    observations: new PgObservedMessageRepository(d.db), intents: new PgIntentRepository(d.db), journal: new PgJournalRepository(d.db),
    evidence: new PgEvidenceRepository(d.db), evidenceStore: d.overrides?.evidenceStore ?? new FsEvidenceStore({ dir: c.PHONE_EVIDENCE_DIR }),
    versions: new PgValidatedVersionRepository(d.db), riskGate: d.riskGate, hasher: new RingThreadKeyHasher(d.keyRing), hops: d.bus,
  };
  const activeDevice = (): ActiveDevice | null => {
    const s = d.monitor.snapshot();
    return s === null ? null : { id: s.deviceId, serial: s.serial, ready: s.state === 'ready' };
  };
  // The phone's own zone: the apps print bubble times in it (spec §7.5 "Gözlem defteri": day + minute labels). Read
  // before the first notification poll and every minute after; until a device answers, nothing is read or sent.
  let timeZone: string | null = null;
  const tz = (): string => timeZone ?? 'UTC';
  const lease = new DeviceLease({ clock: d.clock, scheduler: d.scheduler, bootId: d.bootId });
  const appium = d.overrides?.appium ?? new AppiumUiDriver(appiumConnector({ url: c.PHONE_APPIUM_URL, systemPort: c.PHONE_APPIUM_SYSTEM_PORT }), c.PHONE_UI_STEP_TIMEOUT_MS);
  const raw = d.overrides?.raw ?? new RawAdbUiDriver({ adb: d.adb, dumpTimeoutMs: c.PHONE_UI_DUMP_TIMEOUT_MS, callTimeoutMs: c.PHONE_ADB_CALL_TIMEOUT_MS });
  const ui = new UiBackendManager({
    appium, raw, adb: d.adb, appiumStatus: d.appiumStatus, clock: d.clock, callTimeoutMs: c.PHONE_ADB_CALL_TIMEOUT_MS,
    onEvent: (e) => {
      const device = activeDevice();
      if (device !== null) void core.journal.append(null, { id: d.ids.next(), tenantId: core.tenantId, deviceId: device.id, intentId: null, jobId: null, leaseHolder: null, leaseToken: null, seq: 1, step: e.step, status: 'OK', code: e.code.slice(0, 80), backend: null, durationMs: null, evidenceId: null, actorKind: 'system', actorId: 'phone:ui', at: d.clock.wallNow() }).catch(() => undefined);
    },
  });
  let reader: NotificationReader | null = null;
  const watch = new AppWatch({ core, flows: d.flows, adb: d.adb, lease, ui, device: activeDevice, resetBaseline: (id) => reader?.resetBaseline(id), callTimeoutMs: c.PHONE_ADB_CALL_TIMEOUT_MS, stepTimeoutMs: c.PHONE_UI_STEP_TIMEOUT_MS });
  const ingest = new IngestObservations(core, { automationModeOf: (a) => watch.automationModeOf(a) });
  const merge = new MergeIdentity({ core, conversation: new BusConversationClient(d.commands) });
  const functional = new FunctionalRead({ lease, ui, flows: d.flows, watch, device: activeDevice, clock: d.clock });
  reader = new NotificationReader({
    core, source: d.overrides?.notifications ?? new DumpsysNotificationSource({ adb: d.adb, clock: d.clock }), flows: d.flows, ingest, riskGate: d.riskGate,
    families: d.overrides?.families ?? NOTIFICATION_PACKAGE_FAMILIES, timeoutMs: c.PHONE_NOTIF_DUMP_TIMEOUT_MS, device: activeDevice, timeZone: tz,
    onLoggedOut: async (a) => { await watch.halt(a, 'LOGGED_OUT', null); }, onIdentityUpgraded: async (threadId) => { await merge.execute(threadId, { correlationId: d.ids.next(), causationId: null }); },
  });
  const runner = new FlowRunner({
    core, ui, adb: d.adb, permit: new BusSendPermit(d.commands), halted: new KvSendsHalted(d.bus), sendTap: d.overrides?.sendTap ?? new SendTap(), ingest,
    sleeper: d.overrides?.sleeper ?? new RealSleeper(), riskGate: d.riskGate, stepTimeoutMs: c.PHONE_UI_STEP_TIMEOUT_MS, callTimeoutMs: c.PHONE_ADB_CALL_TIMEOUT_MS,
    hooks: { ...watch.hooks(), afterStep: (s) => { if (s === 'READ_THREAD') functional.noteRead(); return Promise.resolve(); } },
  });
  const intentRunner = new IntentRunner({ core, runner, lease, flows: d.flows, riskGate: d.riskGate, device: activeDevice, timeZone: tz });
  const restart = new RestartRecovery({ core, runner, lease, ui, adb: d.adb, flows: d.flows, stepTimeoutMs: c.PHONE_UI_STEP_TIMEOUT_MS, callTimeoutMs: c.PHONE_ADB_CALL_TIMEOUT_MS, timeZone: tz });
  const views = new PhoneViews({ core, listDevices: d.listDevices, watch, ui, lease, screenClass: () => null });
  let recovered = false;
  // a new intent wakes the runner at once — but never before the restart rule has run and the phone's zone is known
  const wakeRunner = (): void => { if (recovered && timeZone !== null) intentRunner.wake(); };
  const publish = (a: Parameters<AppWatch['publishAppState']>[0]): Promise<void> => watch.publishAppState(a, ['VALIDATED'], null);
  const evidencePrune = new EvidencePrune({ core });
  const retention = new LedgerRetention({ core });
  const canary = new CanaryBookkeeping({ core, publish });
  const forward = new ForwardReconcile({ core, outbox: d.outbox });
  const echo = new EchoRecheck({ core, automationModeOf: (a) => watch.automationModeOf(a) });
  const sweep = new Sweep({ core, flows: d.flows, riskGate: d.riskGate });
  const vitals = (deviceId: string) => {
    const s = d.monitor.snapshot();
    return s === null || s.deviceId !== deviceId ? null : { state: s.state, batteryPct: s.battery?.pct ?? null, thermal: s.thermalStatus };
  };
  const handlers = phoneHandlers({ uow: d.uow, tenantId: core.tenantId, useCases: {
    accept: new AcceptSend({ core, flows: d.flows, riskGate: d.riskGate, onQueued: wakeRunner }), cancel: new CancelSend({ core }),
    status: new SendStatusQuery({ core }), probe: new ProbeSend({ core, flows: d.flows, riskGate: d.riskGate, onQueued: wakeRunner }),
    sync: new SyncThread({ core, riskGate: d.riskGate }), acceptRequest: new RequestMessageAcceptance({ core, riskGate: d.riskGate }),
    setMode: new SetMode({ core, watch, riskGate: d.riskGate, views }), recover: new DeviceRecover({ core, riskGate: d.riskGate, vitals }),
    manual: new ManualInputUseCase({ core, lease, ui, adb: d.adb, flows: d.flows, riskGate: d.riskGate, device: activeDevice, foreground: () => d.monitor.snapshot()?.foregroundPackage ?? null, callTimeoutMs: c.PHONE_ADB_CALL_TIMEOUT_MS, stepTimeoutMs: c.PHONE_UI_STEP_TIMEOUT_MS }),
    validate: new ValidateAppVersion({ core, publish }), evidence: new EvidenceQuery({ core }),
    screen: new ScreenQuery({ core, ui, flows: d.flows, device: activeDevice, foreground: () => d.monitor.snapshot()?.foregroundPackage ?? null }), views,
  } });
  const reconcile = new ReconcileThread({ core, flows: d.flows, lease, ui, adb: d.adb, ingest, merge, riskGate: d.riskGate, device: activeDevice, timeZone: tz, stepTimeoutMs: c.PHONE_UI_STEP_TIMEOUT_MS, callTimeoutMs: c.PHONE_ADB_CALL_TIMEOUT_MS });
  const acceptJob = new AcceptMessageRequestJob({ core, flows: d.flows, lease, ui, adb: d.adb, ingest, riskGate: d.riskGate, device: activeDevice, timeZone: tz, stepTimeoutMs: c.PHONE_UI_STEP_TIMEOUT_MS, callTimeoutMs: c.PHONE_ADB_CALL_TIMEOUT_MS });
  const recoverJob = new RecoverDeviceJob({ core, lease, ui, appium, adb: d.adb, units: d.units, flows: d.flows, device: activeDevice, callTimeoutMs: c.PHONE_ADB_CALL_TIMEOUT_MS });
  const jobHandlers = phoneJobHandlers({ reconcile, acceptRequest: acceptJob, recover: recoverJob });
  const readTimeZone = async (): Promise<void> => {
    const device = activeDevice();
    if (device === null) return;
    const r = await d.adb.execOut({ serial: device.serial, args: ['getprop', 'persist.sys.timezone'], timeoutMs: c.PHONE_ADB_CALL_TIMEOUT_MS, successMarker: /[\s\S]*/ }, null);   // an unset property prints nothing
    if (!r.ok) return;                                                                 // not read: try again next tick
    const zone = r.text.trim() === '' ? 'UTC' : r.text.trim();                         // unset = Android's own default, GMT
    if (!/^[A-Za-z_]+(\/[A-Za-z0-9_+-]+)*$/.test(zone)) return;
    try { new Intl.DateTimeFormat('en-US', { timeZone: zone }); } catch { return; }   // an unknown zone name is not a zone
    timeZone = zone;
  };
  const tickers = phoneTickers({
    clock: d.clock, device: activeDevice, lease, ui, reader: { tick: () => (reader as NotificationReader).tick() }, intentRunner, restart, watch, functional,
    canary, sweep, forward, echo, evidencePrune, ledgerRetention: retention,
    timeZone: { known: () => timeZone !== null, read: readTimeZone },
    restartDone: { done: () => recovered, mark: () => { recovered = true; } },
  });
  const periodic: PeriodicTask[] = tickers.periodic;
  return {
    core, handlers, consumer: phoneConversationConsumer({ ack: new OnTurnIngested({ core, merge }), erase: new EraseContact({ core }) }), jobHandlers, periodic,
    intentRunner, restart, reader, ui, lease, watch, functional, ingest, accounts: new AccountAdmin({ core }), activeDevice,
    retentionLastOkAgeMs: tickers.retentionLastOkAgeMs,
  };
}
```

`v2/services/phone/src/composition/wiring.ts` (plan 05) — eight edits, each naming the exact line it changes:

1. Imports. Delete the line `import { serveDevicesQuery } from '../adapters/inbound/bus/devices.handler';` (the full phone
   surface of Task 36 serves `v2.phone.q.devices` through the same `ListDevicesUseCase`; `devices.handler.ts` stays for
   plan 05's own spec) and insert after `import type { PhoneEnv } from './config';`:

```ts
// v2/services/phone/src/composition/wiring.ts (addition: imports of plan 11)
import { randomUUID } from 'node:crypto';
import { RealSleeper } from '@jeeta/kernel';
import { BusCommandClient } from '@jeeta/bus-nats';
import { JobRunner, PgJobQueue } from '@jeeta/persistence-pg';
import { startTicker, type Ticker } from '@jeeta/platform';
import { servePhoneBus } from '../adapters/inbound/bus/phone.handlers';
import type { AppFlowRegistry } from '../application/ports/app-flow-registry.port';
import type { DeviceMonitorObserver } from '../application/device/device-monitor';
import { createFlowRegistry, PRODUCTION_FLOWS } from './flows';
import { buildMessaging, type Messaging, type MessagingDeps } from './messaging';
import { defineMessagingChecks } from './messaging-checks';
```

2. `PhoneOverrides`. Insert before the line `  exit?: (code: number) => never;`:

```ts
// v2/services/phone/src/composition/wiring.ts (addition: PhoneOverrides fields of plan 11)
  /** The app flows (component and contract tests pass the fixture flow; production uses PRODUCTION_FLOWS). */
  flows?: AppFlowRegistry;
  /** UI drivers, notification source, evidence store, sleeper, Send tap and package families of the messaging core. */
  messaging?: MessagingDeps['overrides'];
  /** The thread-key ring itself (tests); production reads PHONE_SECRET_KEYS_FILE. */
  keyRing?: string;
```

3. The standard checks. Replace `  registerStandardChecks({` with `  const { dbUp } = registerStandardChecks({` and insert
   after its line `    outbox: { stats: () => outboxStore.stats(clock.wallNow()) },`:

```ts
// v2/services/phone/src/composition/wiring.ts (addition: the phone.jobs check)
    jobs: { stats: () => jobRunner.sampleStats() },
```

   (`jobRunner` is declared by edit 5 below; the registry samples it only after `start()`.)
4. The device observer. Insert before the line `  const monitor = new DeviceMonitor({`:

```ts
// v2/services/phone/src/composition/wiring.ts (addition: the active device also selects plan 11's device checks)
  let messagingChecksRef: { onActiveDevice(deviceId: string): void } | null = null;
  const monitorObserver: DeviceMonitorObserver = {
    onActiveDevice: (deviceId, serial) => { observer.onActiveDevice(deviceId, serial); messagingChecksRef?.onActiveDevice(deviceId); },
    onVitals: (sample) => observer.onVitals(sample),
  };
```

   and in the `new DeviceMonitor({ … })` argument replace `log: logger, observer,` with `log: logger, observer: monitorObserver,`.
5. The messaging core. Insert after the line `  monitorRef = monitor;`:

```ts
// v2/services/phone/src/composition/wiring.ts (addition: plan 11's messaging core)
  const jobsStore = new PgJobQueue(prisma, { ids, clock, onEnqueued: () => jobRunner.wake() });
  const messaging: Messaging = buildMessaging({
    config, clock, ids, scheduler, logger, db: prisma, uow, events, audit, jobs: jobsStore, outbox: outboxStore, bus,
    commands: new BusCommandClient(bus, { tenantId: config.TENANT_ID, ids, clock, sleeper: new RealSleeper() }), adb, monitor, units,
    appiumStatus: appium, riskGate, devices, listDevices: new ListDevicesUseCase({ tenantId: config.TENANT_ID, monitor, devices, riskGate }),
    flows: overrides.flows ?? createFlowRegistry(PRODUCTION_FLOWS), bootId: randomUUID(), keyRing: overrides.keyRing ?? readSecretFile(config.PHONE_SECRET_KEYS_FILE),
    ...(overrides.messaging ? { overrides: overrides.messaging } : {}),
  });
  const jobRunner = new JobRunner({ db: prisma, handlers: messaging.jobHandlers, workerId: instance, clock, scheduler, logger });
  const messagingChecks = defineMessagingChecks({
    registry, clock, ui: messaging.ui, functional: messaging.functional, reader: messaging.reader, lease: messaging.lease, watch: messaging.watch,
    ingest: messaging.ingest, evidenceStore: messaging.core.evidenceStore,
    intents: () => messaging.core.intents.stats(config.TENANT_ID, clock.wallNow()),
    forward: () => messaging.core.observations.forwardStats(config.TENANT_ID, clock.wallNow()),
    accounts: () => messaging.core.accounts.listLive(config.TENANT_ID),
    version: (pkg, side, v) => messaging.core.versions.get(config.TENANT_ID, pkg, side, v),
  });
  messagingChecksRef = messagingChecks;
```

6. `start()`. Replace the line
   `      await serveDevicesQuery(bus, new ListDevicesUseCase({ tenantId: config.TENANT_ID, monitor, devices, riskGate }));` with:

```ts
// v2/services/phone/src/composition/wiring.ts (addition inside start(): the phone surface and the conversation consumer)
      await servePhoneBus(bus, messaging.handlers);
      const consumer = await bus.consume('phone--conversation', messaging.consumer, { concurrency: 1, gate: dbUp });
```

   and insert after the line `      heartbeat.start();`:

```ts
// v2/services/phone/src/composition/wiring.ts (addition inside start(): jobs, tickers, watchdog loops, shutdown steps)
      jobRunner.start();
      // every periodic task reads or writes the phone's tables: while phone.db is not up it skips its run (spec §6.3)
      const startPeriodic = (p: Messaging['periodic'][number]): Ticker => startTicker({ name: p.name, intervalMs: p.intervalMs, scheduler, clock, logger, run: () => (dbUp() ? p.run() : Promise.resolve()) });
      const tickers: Ticker[] = messaging.periodic.map(startPeriodic);
      messaging.periodic.forEach((p, i) => {
        watchdog.registerLoop({
          name: p.name, cadenceMs: p.intervalMs, lastProgressMs: () => (tickers[i] as Ticker).lastProgressMs(), hasPendingWork: () => true,
          rebuild: async () => { await (tickers[i] as Ticker).stop(); tickers[i] = startPeriodic(p); },
        });
      });
      watchdog.registerLoop({ name: 'phone.jobs', cadenceMs: 1_000, lastProgressMs: () => jobRunner.lastProgressMs(), hasPendingWork: () => jobRunner.hasPendingWork(), rebuild: () => jobRunner.restart() });
      const accountChecks = startTicker({ name: 'phone.account-checks', intervalMs: 60_000, scheduler, clock, logger, runImmediately: true, run: () => (dbUp() ? messagingChecks.refreshAccounts() : Promise.resolve()) });
      shutdown.register({ name: 'phone--conversation', phase: 'stop-intake', run: () => consumer.stop() });
      shutdown.register({ name: 'messaging-tickers', phase: 'drain', run: async () => { await Promise.all([...tickers.map((t) => t.stop()), accountChecks.stop()]); } });
      shutdown.register({ name: 'jobs', phase: 'drain', run: () => jobRunner.stop() });
      shutdown.register({ name: 'intent-runner', phase: 'drain', run: () => messaging.intentRunner.stop() });   // a woken run, too
```

7. `PhoneApp`. Insert after the line `  appModule: Type<unknown>;` of `interface PhoneApp`:

```ts
// v2/services/phone/src/composition/wiring.ts (addition: PhoneApp exposes the messaging core to the component and contract tests)
  /** Plan 11's objects (Task 37); tests drive the reader, the version check and the account admin through it. */
  messaging: Messaging;
```

   and in the returned object replace `config, logger, bus, registry, monitor, riskGate, shutdown, watchdog, notifier, appModule,`
   with `config, logger, bus, registry, monitor, riskGate, shutdown, watchdog, notifier, appModule, messaging,`.
8. `phone.retention`. Inside `start()`, replace plan 05's line `      retentionAgeMs = () => retention.lastOkAgeMs();` with:

```ts
// v2/services/phone/src/composition/wiring.ts (addition inside start(): phone.retention covers plan 11's two prunes)
      // contracts §6.5(f): lastOkAgeMs = the age of the oldest last success of phone.retention, phone.evidence-prune and
      // phone.ledger-retention (C11-22, D320); each counts from process start before its first success.
      retentionAgeMs = () => Math.max(retention.lastOkAgeMs(), messaging.retentionLastOkAgeMs());
```

   Stopping the consumer in `stop-intake` and the tickers and jobs in `drain` keeps plan 05's 60 s shutdown budget (spec
   §6.4): a running flow finishes its current step, its lease is released, and the intent is left for the restart rule.
   The account-check refresher is not watchdog-registered: a stalled refresh only leaves a minute-old account row in the
   heartbeat, which the next refresh replaces.

`v2/services/phone/test/support/phone-test-app.ts` (plan 05) — plan 05's component and NATS contract tests build the app
with `PHONE_SECRET_KEYS_FILE: '/nonexistent'`, which edit 5 now reads. Insert after the line
`import { FakeAppium, FakeDeviceTracker, FakeHostInspector, FakeHostUnits } from '../fakes/fake-host.fake';`:

```ts
// v2/services/phone/test/support/phone-test-app.ts (addition: the messaging core's test inputs)
import { InMemoryEvidenceStore } from '../fakes/in-memory-evidence.fake';

/** A fixed, public test ring (32 bytes of 0x07): never a production key. */
export const TEST_KEY_RING = `pk1:${Buffer.alloc(32, 7).toString('base64')}`;
```

and in the `configurePhoneApp(config, { … })` argument replace `units: new FakeHostUnits(), host: new FakeHostInspector(),` with
`units: new FakeHostUnits(), host: new FakeHostInspector(), keyRing: TEST_KEY_RING, messaging: { evidenceStore: new InMemoryEvidenceStore() },`.

`v2/tools/arch/phone-messaging.arch.spec.ts`:

```ts
// v2/tools/arch/phone-messaging.arch.spec.ts — plan 11's fitness rules (spec §13.2 rules 5 and 8; contracts §3.9; plan 01c X10).
import { join } from 'node:path';
import { assertNoPattern, assertSingleImportSite, walkFiles } from '@jeeta/test-kit';

const V2 = join(__dirname, '..', '..');
const PHONE = join(V2, 'services', 'phone', 'src');

describe('phone messaging fitness rules', () => {
  it('webdriverio is imported only by the Appium adapter (rule 5)', () => {
    assertSingleImportSite({ roots: [PHONE], moduleRe: /^webdriverio$/, allowedDirs: [join(PHONE, 'adapters', 'outbound', 'appium')] });
  });

  it('pngjs and jpeg-js are imported only by the evidence adapter', () => {
    assertSingleImportSite({ roots: [PHONE], moduleRe: /^(pngjs|jpeg-js)$/, allowedDirs: [join(PHONE, 'adapters', 'outbound', 'evidence')] });
  });

  it('only the flow runner calls tapSend, and only send-tap.ts implements it (rule 8)', () => {
    const files = walkFiles(PHONE, { extensions: ['.ts'], ignore: [/\.spec\.ts$/] }).filter((f) => !f.endsWith(join('application', 'flows', 'flow-runner.ts')) && !f.endsWith(join('adapters', 'outbound', 'apps', 'send-tap.ts')) && !f.endsWith(join('application', 'ports', 'send-tap.port.ts')));
    assertNoPattern({ files, patterns: [/\btapSend\s*\(/], reason: 'the Send tap has one code path (spec §13.2 rule 8)' });
  });

  it('the application layer never spawns, never reads the environment and never uses Buffer', () => {
    const files = walkFiles(join(PHONE, 'application'), { extensions: ['.ts'], ignore: [/\.spec\.ts$/] });
    assertNoPattern({ files, patterns: [/\bchild_process\b/, /\bprocess\.env\b/, /\bBuffer\./], reason: 'spec §6.1: application imports no IO' });
  });
});
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`:

```bash
pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/health src/composition/messaging-checks src/adapters/inbound/jobs src/adapters/inbound/schedule && pnpm exec tsc -b services/phone \
  && pnpm arch:test phone- && pnpm arch && pnpm --filter @jeeta/phone exec jest --config jest.config.cjs \
  && pnpm --filter @jeeta/phone exec jest --config jest.contract.config.cjs test/component/phone-liveness
```

Expected: the evaluator, check, job-handler and ticker suites pass (`Tests: 9 passed` for these four files: 2, 2, 1, 4); `tsc -b` prints nothing (the
wiring edits type-check); `pnpm arch:test phone-` runs plan 05's `phone-adb-calls` (6 cases) and this task's
`phone-messaging` (4 cases), all passing; dependency-cruiser prints `✔ no dependency violations found`; the phone's whole
unit run is green; plan 05's liveness component test passes unchanged against the edited wiring (it starts the full phone
surface, which still answers `v2.phone.q.devices`, and with no app flow registered every account check stays absent).

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/health/messaging-evaluators.ts v2/services/phone/src/domain/health/messaging-evaluators.spec.ts \
  v2/services/phone/src/composition/messaging-checks.spec.ts \
  v2/services/phone/src/composition/messaging.ts v2/services/phone/src/composition/messaging-checks.ts v2/services/phone/src/composition/wiring.ts \
  v2/services/phone/src/adapters/inbound/jobs v2/services/phone/src/adapters/inbound/schedule \
  v2/services/phone/test/support/phone-test-app.ts \
  v2/tools/arch/phone-messaging.arch.spec.ts \
  && git commit -m "feat(v2-phone): wire the messaging core with its tickers, jobs, consumer, heartbeat checks and fitness rules"
```

### Task 38: The console's Telefon screen

**Files:**
- Create: `v2/console/src/phone/phone-labels.ts`, `v2/console/src/phone/phone-api.ts`, `v2/console/src/phone/evidence-url.ts`, `v2/console/src/phone/DevicePanel.tsx`, `v2/console/src/phone/AccountsPanel.tsx`, `v2/console/src/phone/JournalPanel.tsx`, `v2/console/src/phone/ManualInputPanel.tsx`, `v2/console/src/phone/PhoneScreen.tsx`, `v2/console/src/test/phone-fixtures.ts`
- Modify: `v2/console/src/shell/router.ts`, `v2/console/src/shell/AppShell.tsx`, `v2/console/src/shell/App.tsx` (plan 04 as changed by plan 09), `v2/console/src/core/error-text.ts` (plan 04)
- Test: `v2/console/src/phone/PhoneScreen.test.tsx`, `v2/console/src/phone/phone-labels.test.ts`, `v2/console/src/phone/phone-routes.test.ts`

**Interfaces:**
- Consumes: plan 04 — `ApiClient`, `ApiError` (`api/http-client.ts`), `useAction`, `BoardAction` (`board/use-action.ts`), `Panel` (`board/panels.tsx`), `DEVICE_STATE_LABEL`, `DEVICE_MODE_LABEL` (`board/labels.ts`), `StatusPill`, `formatClock`, `formatDateTime`, `errorText`, `LiveState`, `EMPTY_LIVE_STATE`, `StreamStatus`, the kit's `Button`, `Callout`, `Field`, `Input`, `Textarea`, `Table`, `THead`, `TBody`, `TR`, `TH`, `TD`, `cn`, `T0` (`test/fixtures.ts`); plan 09 — `Route`, `ROUTE_PATH`, `routeOf` (`shell/router.ts`), `fakeApi`, `apiError` (`test/fake-api.ts`); `@tanstack/react-query` 5.101.0 `useQuery`, `keepPreviousData`, `QueryClient`, `QueryClientProvider`; from `@jeeta/contracts` `RPC`, `HTTP_ROUTES`, `requiresStepUp`, `RECOVERY_RUNGS`, `MANUAL_KEYS`, `SEND_FAILURE_CODES`, `SEND_UNCONFIRMED_CODES`, `JOURNAL_STEPS`, `type DeviceView`, `type AppAccountView`, `type JournalEntryView`, `type IntentView`, `type ManualInput` and the phone enums' types; the routes of contracts §7.3 (`/api/phone/*`, all present since plan 01a).
- Produces: `PhoneScreen({ api, live, stream, readOnly })`, the panels `DevicePanel`, `AccountsPanel`, `JournalPanel`, `ManualInputPanel`; `type PhoneApi`, `interface PhonePanelProps`; `evidenceUrl(id): string | null`, `screenUrl(deviceId, n): string | null`; the label tables and `codeText(code)`, `fixturesRefOf(pkg, version)`; `PHONE_SCREEN_SUBJECTS`; `Route` gains `'phone'` at `/telefon`; test builders `deviceView`, `appAccountView`, `versionView`, `journalEntryView`, `intentView`, `phoneLive`.

Spec §7.8 "Telefon": device state, foreground app, battery, the last screenshot, the action journal step by step with
its evidence image, the app accounts (business / probe), the app version and mode; actions: pause (drops the queued
sends and says so), run a recovery step, validate a version, supervised manual input. Rules of the same section: a code
is never printed raw; the phone's own behaviour (AUTO) is confirmed before it is turned on; read-only disables every
action. Contracts §7.3: every subject has its `HTTP_ROUTES` row already, so the gateway needs no new code (proven by
`phone-routes.test.ts` like plan 09's E6); D45: images reach the page only as `<img>` addresses of the gateway's
image-bytes routes (the CSP forbids `data:` and `blob:`), built only from UUIDv7 ids. The device and accounts come from
the live store (the gateway's `device` frames, plan 04); the journal is a query refreshed on each new phone frame.

- [ ] **Step 1: Write the failing tests**

`v2/console/src/test/phone-fixtures.ts`:

```ts
// v2/console/src/test/phone-fixtures.ts — synthetic Telefon screen data (spec §10.6: no real number, screenshot or dump).
import type { AppAccountView, DeviceView, IntentView, JournalEntryView } from '@jeeta/contracts';
import { EMPTY_LIVE_STATE, type LiveState } from '../stream/live-store';
import { T0 } from './fixtures';

type PhoneValue = NonNullable<LiveState['phone']>['value'];
type VersionView = PhoneValue['accounts']['versions'][number];
export const DEVICE_ID = '01900000-0000-7000-8000-00000000e001';
export const BUSINESS_ID = '01900000-0000-7000-8000-00000000e101';
export const PROBE_ID = '01900000-0000-7000-8000-00000000e102';
export const EVIDENCE_ID = '01900000-0000-7000-8000-00000000e301';
export const INTENT_ID = '01900000-0000-7000-8000-00000000e401';
export const JOB_ID = '01900000-0000-7000-8000-00000000e501';

export function deviceView(over: Partial<DeviceView> = {}): DeviceView {
  return {
    id: DEVICE_ID, serial: 'EMU-0001', label: 'Telefon 1', model: 'Test', androidVersion: '14', mode: 'AUTO', state: 'ready', stateSince: T0,
    metaRiskAccepted: true, uiAutomation: 'appium', screenOn: true, screenClass: 'HOME', foregroundPackage: 'com.android.launcher3',
    battery: { pct: 80, charging: true, plugged: true, tempC: 31.5, thermalStatus: 'none' }, connectivity: 'wifi', lease: null,
    intents: { queued: 0, oldestQueuedAt: null, unconfirmed: 0 }, lastEvidenceId: null, observedAt: T0, ...over,
  };
}
export function appAccountView(over: Partial<AppAccountView> = {}): AppAccountView {
  return {
    id: BUSINESS_ID, deviceId: DEVICE_ID, channel: 'WHATSAPP', role: 'BUSINESS', packageName: 'com.whatsapp.w4b', androidUserId: 0,
    identity: { kind: 'PHONE_E164', value: '+905000000010' }, displayName: 'İşletme', probeCounterpartId: PROBE_ID, mode: 'AUTO', modeReason: 'OPERATOR',
    automationMode: 'AUTO', halt: null, installed: true, versionName: '2.26.1.70', validated: true, loggedIn: true, muted: false,
    lastInboundAt: null, lastSendAt: null, sendsLastHour: 3, sendsLastDay: 12, removedAt: null, ...over,
  };
}
export function versionView(over: Partial<VersionView> = {}): VersionView {
  return {
    packageName: 'com.whatsapp.w4b', versionName: '2.26.1.70', side: 'BUSINESS', requiredTurns: 100, canaryTurns: 100, canarySuccesses: 100,
    canaryWrongSends: 0, firstSeenAt: T0, validatedAt: T0, ...over,
  };
}
export function journalEntryView(over: Partial<JournalEntryView> = {}): JournalEntryView {
  return {
    id: '01900000-0000-7000-8000-00000000e601', deviceId: DEVICE_ID, intentId: INTENT_ID, jobId: null, leaseHolder: 'REPLY', seq: 1,
    step: 'TAP_DONE', status: 'OK', code: null, backend: 'appium', durationMs: 420, evidenceId: null, actorKind: 'system', actorId: 'phone:flow', at: T0, ...over,
  };
}
export function intentView(over: Partial<IntentView> = {}): IntentView {
  return {
    id: INTENT_ID, kind: 'REPLY', priority: 'REPLY', appAccountId: BUSINESS_ID, threadId: null, conversationId: null, turnId: null, attemptNo: 1,
    probeRunId: null, state: 'SENT', outcomeCode: null, retriable: null, tombstone: false, lastStep: 'LEASE_RELEASED', notAfter: T0, queuedAt: T0,
    startedAt: T0, tapIntendedAt: T0, tappedAt: T0, settledAt: T0, ...over,
  };
}
/** A live store holding one phone state (what the gateway's `device` frame carries). */
export function phoneLive(p: { devices?: DeviceView[]; accounts?: AppAccountView[]; versions?: VersionView[] } = {}, over: Partial<LiveState> = {}): LiveState {
  const value: PhoneValue = {
    devices: { devices: p.devices ?? [deviceView()] },
    accounts: { accounts: p.accounts ?? [appAccountView()], registrations: [], versions: p.versions ?? [versionView()] },
  };
  return { ...EMPTY_LIVE_STATE, phone: { at: T0, value }, ...over };
}
```

`v2/console/src/phone/phone-labels.test.ts`:

```ts
// v2/console/src/phone/phone-labels.test.ts — spec §7.8: every code the Telefon screen can receive has a sentence.
import { describe, expect, it } from 'vitest';
import { RPC, SEND_FAILURE_CODES, SEND_UNCONFIRMED_CODES } from '@jeeta/contracts';
import { appAccountView, deviceView, intentView, journalEntryView, versionView } from '../test/phone-fixtures';
import { UNKNOWN_CODE, codeText, fixturesRefOf } from './phone-labels';
import { evidenceUrl, screenUrl } from './evidence-url';

describe('Telefon screen words and addresses', () => {
  it('every send outcome code has a sentence; an unknown code says so', () => {
    for (const code of [...SEND_FAILURE_CODES, ...SEND_UNCONFIRMED_CODES]) expect(codeText(code)).not.toBe(UNKNOWN_CODE);
    expect(codeText('SOMETHING_NEW')).toBe(UNKNOWN_CODE);
  });

  it('image addresses are built only from UUIDv7 ids', () => {
    expect(evidenceUrl('01900000-0000-7000-8000-00000000e301')).toBe('/api/phone/evidence/01900000-0000-7000-8000-00000000e301');
    expect(evidenceUrl('../../api/auth/logout')).toBeNull();
    expect(screenUrl('01900000-0000-7000-8000-00000000e001', 2)).toBe(
      `/api/phone/screen?q=${encodeURIComponent('{"deviceId":"01900000-0000-7000-8000-00000000e001"}')}&n=2`);
    expect(screenUrl('x', 1)).toBeNull();
  });

  it('the fixtures reference of a version follows the validate-app-version rule', () => {
    expect(fixturesRefOf('com.whatsapp.w4b', '2.26.1.70')).toBe('v2/services/phone/test/fixtures/com.whatsapp.w4b/2.26.1.70/');
    expect(fixturesRefOf('com.whatsapp.w4b', '2.26 beta')).toBeNull();
  });

  it('the test builders are valid replies', () => {
    expect(RPC['v2.phone.q.devices'].response.safeParse({ devices: [deviceView()] }).success).toBe(true);
    expect(RPC['v2.phone.q.accounts'].response.safeParse({ accounts: [appAccountView()], registrations: [], versions: [versionView()] }).success).toBe(true);
    expect(RPC['v2.phone.q.journal'].response.safeParse({ entries: [journalEntryView()], intents: [intentView()], nextCursor: null }).success).toBe(true);
  });
});
```

`v2/console/src/phone/phone-routes.test.ts`:

```ts
// v2/console/src/phone/phone-routes.test.ts — contracts §7.3: the Telefon screen calls only subjects with an HTTP route.
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { HTTP_ROUTES, requiresStepUp } from '@jeeta/contracts';
import { PHONE_SCREEN_SUBJECTS } from './phone-api';

describe('routes of the Telefon screen (contracts §7.3)', () => {
  it('every subject the screen calls has exactly one route', () => {
    for (const s of PHONE_SCREEN_SUBJECTS) expect(HTTP_ROUTES.filter((r) => r.subject === s)).toHaveLength(1);
  });

  it('the screen calls no subject outside that list', () => {
    const called = new Set<string>();
    for (const f of readdirSync(__dirname).filter((n) => /\.tsx?$/.test(n) && !/\.test\.tsx?$/.test(n))) {
      for (const m of readFileSync(join(__dirname, f), 'utf8').matchAll(/\.call\(\s*'(v2\.[a-z]+\.(?:cmd|q)\.[a-z-]+)'/g)) called.add(m[1] ?? '');
    }
    expect([...called].sort()).toEqual([...PHONE_SCREEN_SUBJECTS].filter((s) => s !== 'v2.phone.q.screen' && s !== 'v2.phone.q.evidence').sort());
  });

  it('the image routes answer bytes, and the step-up rules the screen relies on (spec §7.1)', () => {
    for (const s of ['v2.phone.q.screen', 'v2.phone.q.evidence']) expect(HTTP_ROUTES.find((r) => r.subject === s)?.respond).toBe('evidence');
    for (const s of ['v2.phone.cmd.set-mode', 'v2.phone.cmd.manual-input', 'v2.phone.cmd.validate-app-version']) expect(requiresStepUp(s, {})).toBe(true);
    for (const s of ['v2.phone.cmd.device-recover', 'v2.phone.cmd.sync-thread']) expect(requiresStepUp(s, {})).toBe(false);
  });
});
```

`v2/console/src/phone/PhoneScreen.test.tsx`:

```tsx
// v2/console/src/phone/PhoneScreen.test.tsx — spec §7.8 "Telefon" and its rules.
import type { ReactElement } from 'react';
import { describe, expect, it } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { EMPTY_LIVE_STATE } from '../stream/live-store';
import { T0 } from '../test/fixtures';
import { apiError, fakeApi } from '../test/fake-api';
import {
  BUSINESS_ID, DEVICE_ID, EVIDENCE_ID, JOB_ID, PROBE_ID, appAccountView, deviceView, intentView, journalEntryView, phoneLive, versionView,
} from '../test/phone-fixtures';
import { PhoneScreen } from './PhoneScreen';

const LIVE = { kind: 'live' } as const;
const JOURNAL = { entries: [], intents: [], nextCursor: null };
const wrap = (ui: ReactElement) =>
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{ui}</QueryClientProvider>);
const probe = appAccountView({ id: PROBE_ID, role: 'PROBE', packageName: 'com.whatsapp', displayName: 'Prob', identity: { kind: 'PHONE_E164', value: '+905000000011' }, probeCounterpartId: BUSINESS_ID });

describe('PhoneScreen (spec §7.8 "Telefon")', () => {
  it('an unknown phone state is said, not guessed', () => {
    wrap(<PhoneScreen api={fakeApi({}).api} live={EMPTY_LIVE_STATE} stream={LIVE} readOnly={false} />);
    expect(screen.getByText('Telefon durumu bilinmiyor.')).toBeInTheDocument();
  });

  it('draws the device and the accounts in sentences, never raw codes', async () => {
    const live = phoneLive({
      devices: [deviceView({ uiAutomation: 'raw-adb', lease: { holder: 'REPLY', intentId: null, since: T0 }, lastEvidenceId: EVIDENCE_ID, intents: { queued: 2, oldestQueuedAt: T0, unconfirmed: 1 } })],
      accounts: [
        appAccountView({ automationMode: 'HALTED', halt: { at: T0, reason: 'TRY_AGAIN_LATER', minUntil: '2026-10-03T12:00:00.000Z', evidenceId: null } }),
        probe,
      ],
    });
    wrap(<PhoneScreen api={fakeApi({ 'v2.phone.q.journal': JOURNAL }).api} live={live} stream={LIVE} readOnly={false} />);
    const device = screen.getByRole('region', { name: 'Cihaz' });
    expect(within(device).getByText('hazır')).toHaveAttribute('data-tone', 'green');
    expect(within(device).getByText('yedek yol (ham adb)')).toHaveAttribute('data-tone', 'yellow');
    expect(within(device).getByText(/yanıt gönderimi/)).toBeInTheDocument();
    expect(within(device).getByText('2 sırada, 1 doğrulanamadı')).toBeInTheDocument();
    expect(within(device).getByAltText('Son ekran görüntüsü')).toHaveAttribute('src', `/api/phone/evidence/${EVIDENCE_ID}`);
    const accounts = screen.getByRole('region', { name: 'Uygulama hesapları' });
    expect(within(accounts).getByText('durduruldu')).toHaveAttribute('data-tone', 'red');
    expect(within(accounts).getByText(/daha sonra tekrar deneyin/)).toBeInTheDocument();
    expect(within(accounts).getByText('prob hesabı')).toBeInTheDocument();
    expect(screen.queryByText(/TRY_AGAIN_LATER|raw-adb|HALTED/)).toBeNull();
    await waitFor(() => expect(screen.getByText('Henüz kayıt yok.')).toBeInTheDocument());
  });

  it('pause says how many queued sends it dropped; automation is confirmed before it is turned on', async () => {
    const user = userEvent.setup();
    const f = fakeApi({
      'v2.phone.q.journal': JOURNAL,
      'v2.phone.cmd.set-mode': (input: Record<string, unknown>) => ({
        device: deviceView({ mode: (input['target'] as { mode: 'AUTO' | 'PAUSED' }).mode }), appAccount: null,
        droppedIntents: (input['target'] as { mode: string }).mode === 'PAUSED' ? 2 : 0, haltLifted: false,
      }),
    });
    const { unmount } = wrap(<PhoneScreen api={f.api} live={phoneLive()} stream={LIVE} readOnly={false} />);
    await user.click(screen.getByRole('button', { name: 'Duraklat' }));
    expect(await screen.findByText('Cihaz duraklatıldı; sıradaki 2 gönderim düşürüldü.')).toBeInTheDocument();
    expect(f.of('v2.phone.cmd.set-mode')[0]?.input).toEqual({ target: { kind: 'device', deviceId: DEVICE_ID, mode: 'PAUSED' }, confirm: false, reason: null });
    unmount();

    wrap(<PhoneScreen api={f.api} live={phoneLive({ devices: [deviceView({ mode: 'PAUSED' })] })} stream={LIVE} readOnly={false} />);
    const auto = screen.getByRole('button', { name: 'Otomatiğe al' });
    expect(auto).toBeDisabled();
    await user.click(screen.getByRole('checkbox', { name: /kendi başına gönderim/ }));
    await user.click(auto);
    await waitFor(() => expect(f.of('v2.phone.cmd.set-mode')).toHaveLength(2));
    expect(f.of('v2.phone.cmd.set-mode')[1]?.input).toEqual({ target: { kind: 'device', deviceId: DEVICE_ID, mode: 'AUTO' }, confirm: true, reason: null });
  });

  it('a halt is lifted only with a reason of at least 10 characters; a refusal is a sentence', async () => {
    const user = userEvent.setup();
    const f = fakeApi({ 'v2.phone.q.journal': JOURNAL, 'v2.phone.cmd.set-mode': apiError('PHONE_HALT_MIN_NOT_ELAPSED') });
    const halted = appAccountView({ automationMode: 'HALTED', halt: { at: T0, reason: 'TEMPORARY_BLOCK', minUntil: '2026-10-03T12:00:00.000Z', evidenceId: null } });
    wrap(<PhoneScreen api={f.api} live={phoneLive({ accounts: [halted] })} stream={LIVE} readOnly={false} />);
    await user.click(screen.getByRole('button', { name: 'Kipi değiştir' }));
    const lift = screen.getByRole('button', { name: 'Durdurmayı kaldır ve otomatiğe al' });
    await user.click(screen.getByRole('checkbox', { name: /kendi başına gönderim/ }));
    await user.type(screen.getByLabelText('Neden (en az 10 karakter)'), 'kısa');
    expect(lift).toBeDisabled();
    await user.type(screen.getByLabelText('Neden (en az 10 karakter)'), ' değil artık');
    await user.click(lift);
    expect(await screen.findByText('Kısıtlama durdurması en erken 24 saat sonra kaldırılabilir.')).toBeInTheDocument();
    expect(f.of('v2.phone.cmd.set-mode')[0]?.input).toEqual({
      target: { kind: 'app-account', appAccountId: BUSINESS_ID, mode: 'AUTO' }, confirm: true, reason: 'kısa değil artık',
    });
  });

  it('runs a recovery step and validates a canary version', async () => {
    const user = userEvent.setup();
    const f = fakeApi({
      'v2.phone.q.journal': JOURNAL,
      'v2.phone.cmd.device-recover': { jobId: JOB_ID, deduplicated: false },
      'v2.phone.cmd.validate-app-version': versionView({ versionName: '2.26.2.1' }),
      'v2.phone.cmd.sync-thread': { jobId: JOB_ID, deduplicated: false },
    });
    const canary = appAccountView({ versionName: '2.26.2.1', validated: false, automationMode: 'CANARY' });
    wrap(<PhoneScreen api={f.api} live={phoneLive({ accounts: [canary], versions: [versionView({ versionName: '2.26.2.1', validatedAt: null, canaryTurns: 40 })] })} stream={LIVE} readOnly={false} />);
    expect(screen.getByText('2.26.2.1 (kanarya: 40 / 100 prob turu)')).toBeInTheDocument();
    await user.selectOptions(screen.getByLabelText('Kurtarma adımı'), 'WAKE_SCREEN');
    await user.type(screen.getByLabelText('Neden'), 'ekran kapalı kaldı');
    await user.click(screen.getByRole('button', { name: 'Kurtarma adımını çalıştır' }));
    expect(await screen.findByText(/“Ekranı uyandır” adımı sıraya alındı/)).toBeInTheDocument();
    expect(f.of('v2.phone.cmd.device-recover')[0]?.input).toEqual({ deviceId: DEVICE_ID, rung: 'WAKE_SCREEN', appAccountId: null, reason: 'ekran kapalı kaldı' });
    await user.click(screen.getByRole('button', { name: 'Sürümü doğrula' }));
    await waitFor(() => expect(f.of('v2.phone.cmd.validate-app-version')).toHaveLength(1));
    expect(f.of('v2.phone.cmd.validate-app-version')[0]?.input).toEqual({
      packageName: 'com.whatsapp.w4b', versionName: '2.26.2.1', fixturesRef: 'v2/services/phone/test/fixtures/com.whatsapp.w4b/2.26.2.1/', note: null,
    });
    await user.click(screen.getByRole('button', { name: 'Sohbetleri yeniden oku' }));
    await waitFor(() => expect(f.of('v2.phone.cmd.sync-thread')[0]?.input).toEqual({ appAccountId: BUSINESS_ID, threadId: null }));
  });

  it('the journal shows each step with its evidence; FAILED never looks sent', async () => {
    const user = userEvent.setup();
    const f = fakeApi({
      'v2.phone.q.journal': {
        entries: [
          journalEntryView({ step: 'VERIFY_BUBBLE', status: 'FAILED', code: 'INTERRUPTED_AFTER_TAP', evidenceId: EVIDENCE_ID, seq: 2, id: '01900000-0000-7000-8000-00000000e602' }),
          journalEntryView(),
        ],
        intents: [intentView({ state: 'FAILED', outcomeCode: 'RECIPIENT_MISMATCH', tapIntendedAt: null, tappedAt: null })],
        nextCursor: null,
      },
    });
    wrap(<PhoneScreen api={f.api} live={phoneLive()} stream={LIVE} readOnly={false} />);
    const journal = screen.getByRole('region', { name: 'Eylem günlüğü' });
    expect(await within(journal).findByText('gönderilen mesaj ekranda doğrulandı')).toBeInTheDocument();
    expect(within(journal).getByText('Gönder’e dokunulduktan sonra akış kesildi; gidip gitmediği bilinmiyor')).toBeInTheDocument();
    expect(within(journal).getByText('GÖNDERİLEMEDİ')).toBeInTheDocument();
    expect(within(journal).getByText('açılan sohbet alıcıya ait değildi; hiçbir şey gönderilmedi')).toBeInTheDocument();
    expect(within(journal).queryByText(/INTERRUPTED_AFTER_TAP|RECIPIENT_MISMATCH/)).toBeNull();
    await user.click(within(journal).getByRole('button', { name: 'Kanıtı göster' }));
    expect(within(journal).getByAltText('Kanıt görüntüsü')).toHaveAttribute('src', `/api/phone/evidence/${EVIDENCE_ID}`);
    expect(f.of('v2.phone.q.journal')[0]?.input).toEqual({ deviceId: DEVICE_ID, intentId: null, turnId: null, cursor: null, limit: 50 });
  });

  it('supervised manual input sends one input and says what the screen now is', async () => {
    const user = userEvent.setup();
    const f = fakeApi({
      'v2.phone.q.journal': JOURNAL,
      'v2.phone.cmd.manual-input': { journalEntryId: '01900000-0000-7000-8000-00000000e603', evidenceId: EVIDENCE_ID, screenClass: 'CHAT_LIST', foregroundPackage: 'com.whatsapp.w4b', leaseExpiresAt: '2026-10-02T12:05:00.000Z' },
    });
    wrap(<PhoneScreen api={f.api} live={phoneLive()} stream={LIVE} readOnly={false} />);
    await user.click(screen.getByRole('button', { name: 'Geri' }));
    expect(await screen.findByText(/Geri\. Ekran: sohbet listesi\. Oturum 15:05:00 saatine kadar açık\./)).toBeInTheDocument();
    expect(f.of('v2.phone.cmd.manual-input')[0]?.input).toEqual({ deviceId: DEVICE_ID, input: { kind: 'KEY', key: 'BACK' } });
    expect(screen.getByAltText('Elle girdiden sonraki ekran')).toHaveAttribute('src', `/api/phone/evidence/${EVIDENCE_ID}`);
  });

  it('read-only: every action is disabled', () => {
    wrap(<PhoneScreen api={fakeApi({ 'v2.phone.q.journal': JOURNAL }).api} live={phoneLive({ accounts: [appAccountView(), probe] })} stream={LIVE} readOnly />);
    for (const name of ['Duraklat', 'Kurtarma adımını çalıştır', 'Geri', 'Ekran görüntüsü al']) expect(screen.getByRole('button', { name })).toBeDisabled();
    for (const b of screen.getAllByRole('button', { name: 'Kipi değiştir' })) expect(b).toBeDisabled();
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/console exec vitest run src/phone`
Expected: FAIL — `Failed to resolve import "./phone-labels"`, `"./phone-api"` and `"./PhoneScreen"`; the fixture file itself type-checks.

- [ ] **Step 3: Implement**

`v2/console/src/phone/phone-api.ts`:

```ts
// v2/console/src/phone/phone-api.ts — what every panel of the Telefon screen receives, and the subjects it calls.
import type { RpcSubject } from '@jeeta/contracts';
import type { ApiClient } from '../api/http-client';
import type { BoardAction } from '../board/use-action';

export type PhoneApi = Pick<ApiClient, 'call'>;
export interface PhonePanelProps {
  api: PhoneApi;
  /** One action at a time on the screen (plan 04's rule: no double send). */
  action: BoardAction;
  /** Read-only, or another action running. */
  locked: boolean;
  /** The live stream is stale: values are drawn grey. */
  stale: boolean;
}
/** Every subject the screen reaches: the two image routes by `<img>` address, the rest through ApiClient.call. */
export const PHONE_SCREEN_SUBJECTS = [
  'v2.phone.cmd.set-mode', 'v2.phone.cmd.device-recover', 'v2.phone.cmd.manual-input', 'v2.phone.cmd.validate-app-version',
  'v2.phone.cmd.sync-thread', 'v2.phone.q.journal', 'v2.phone.q.screen', 'v2.phone.q.evidence',
] as const satisfies readonly RpcSubject[];
```

`v2/console/src/phone/evidence-url.ts`:

```ts
// v2/console/src/phone/evidence-url.ts — image addresses of the Telefon screen (D45: the gateway answers image bytes; the
// CSP forbids data: and blob: images, so an <img> points at the route itself). Built only from UUIDv7 ids.
const UUID_V7_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

export const evidenceUrl = (evidenceId: string): string | null => (UUID_V7_RE.test(evidenceId) ? `/api/phone/evidence/${evidenceId}` : null);

/** The live screen; every read is audited by the phone. `n` makes each click a new address (the gateway reads only `q`),
 *  so the browser fetches a new picture instead of reusing the last one. */
export const screenUrl = (deviceId: string, n: number): string | null =>
  (UUID_V7_RE.test(deviceId) ? `/api/phone/screen?q=${encodeURIComponent(JSON.stringify({ deviceId }))}&n=${n}` : null);
```

`v2/console/src/phone/phone-labels.ts`:

```ts
// v2/console/src/phone/phone-labels.ts — the Telefon screen's words (spec §7.8: a code becomes a sentence, never raw).
import type {
  AppAccountView, AppHaltReason, AppModeReason, AutomationMode, DeviceView, DisplayTone, IntentState, JournalStep, JournalStepStatus,
  LeaseHolder, MANUAL_KEYS, PhoneChannel, RecoveryRung, ScreenClass,
} from '@jeeta/contracts';

export const UNKNOWN_CODE = 'tanınmayan ayrıntı kodu';
type ManualKey = (typeof MANUAL_KEYS)[number];
type Pill = { tone: DisplayTone; label: string };

export const UI_AUTOMATION_LABEL: Readonly<Record<DeviceView['uiAutomation'], Pill>> = {
  appium: { tone: 'green', label: 'Appium' }, 'raw-adb': { tone: 'yellow', label: 'yedek yol (ham adb)' }, down: { tone: 'red', label: 'arayüz otomasyonu yok' },
};
export const SCREEN_CLASS_LABEL: Readonly<Record<ScreenClass, string>> = {
  HOME: 'ana ekran', CHAT_LIST: 'sohbet listesi', CHAT: 'sohbet', MESSAGE_REQUEST: 'mesaj isteği', CONTACT_INFO: 'kişi bilgisi', PROFILE: 'profil',
  LOGIN: 'giriş ekranı', SETTINGS_SENSITIVE: 'hassas ayar ekranı', SYSTEM_DIALOG: 'sistem penceresi', UPDATE_PROMPT: 'güncelleme istemi',
  RESTRICTION: 'kısıtlama ekranı', UNKNOWN: 'tanınmayan ekran',
};
export const LEASE_HOLDER_LABEL: Readonly<Record<LeaseHolder, string>> = {
  MANUAL: 'operatörün elle girdisi', RECOVERY: 'kurtarma adımı', REPLY: 'yanıt gönderimi', RECONCILE: 'uzlaştırma okuması', K2_CHECK: 'işlev denetimi', PROBE: 'prob',
};
export const CHANNEL_LABEL: Readonly<Record<PhoneChannel, string>> = { WHATSAPP: 'WhatsApp', INSTAGRAM: 'Instagram' };
export const ROLE_LABEL: Readonly<Record<AppAccountView['role'], string>> = { BUSINESS: 'iş hesabı', PROBE: 'prob hesabı' };
export const AUTOMATION_LABEL: Readonly<Record<AutomationMode, Pill>> = {
  AUTO: { tone: 'green', label: 'otomatik' }, HUMAN_ONLY: { tone: 'yellow', label: 'yalnız insan' },
  CANARY: { tone: 'yellow', label: 'kanarya: yalnız prob hesabına gönderir' }, HALTED: { tone: 'red', label: 'durduruldu' },
};
export const MODE_REASON_LABEL: Readonly<Record<AppModeReason, string>> = {
  OPERATOR: 'operatör seçti', UNKNOWN_DIALOG: 'tanınmayan bir pencere çıktı; düğmelerine dokunulmadı',
};
export const HALT_REASON_LABEL: Readonly<Record<AppHaltReason, string>> = {
  TRY_AGAIN_LATER: 'uygulama “daha sonra tekrar deneyin” dedi', TEMPORARY_BLOCK: 'uygulama geçici engel koydu',
  LOGGED_OUT: 'uygulamanın oturumu kapandı', VERIFICATION_REQUIRED: 'uygulama doğrulama istiyor',
};
export const INTENT_STATE_LABEL: Readonly<Record<IntentState, string>> = {
  QUEUED: 'sırada', RUNNING: 'sürüyor', VERIFYING: 'doğrulanıyor', SENT: 'gönderildi', UNCONFIRMED: 'gönderildiği doğrulanamadı', FAILED: 'GÖNDERİLEMEDİ',
};
export const STEP_LABEL: Readonly<Record<JournalStep, string>> = {
  LEASE_ACQUIRED: 'cihaz kirası alındı', WAKE: 'ekran uyandırıldı', VERSION_CHECK: 'uygulama sürümü okundu', OPEN_THREAD: 'sohbet açıldı',
  VERIFY_SCREEN: 'ekran doğrulandı', VERIFY_RECIPIENT: 'alıcı doğrulandı', READ_CONTACT_INFO: 'kişi bilgisi okundu', READ_THREAD: 'sohbet okundu',
  CHECK_STALE: 'daha yeni mesaj denetlendi', VERIFY_DRAFT: 'yazı alanı denetlendi', PERMIT: 'gönderim izni soruldu',
  TAP_INTENDED: 'Gönder’e dokunma kararı kaydedildi', SET_TEXT: 'metin yazıldı', VERIFY_TEXT: 'metin doğrulandı', TAP_DONE: 'Gönder’e dokunuldu',
  VERIFY_BUBBLE: 'gönderilen mesaj ekranda doğrulandı', CAPTURE_EVIDENCE: 'kanıt alındı', FINAL_READ: 'son okuma', CLEAR_COMPOSE: 'yazı alanı temizlendi',
  GO_HOME: 'ana ekrana dönüldü', LEASE_RELEASED: 'cihaz kirası bırakıldı', LEASE_LOST: 'cihaz kirası kaybedildi',
  RECONCILE_READ: 'uzlaştırma okuması', CHAT_LIST_READ: 'sohbet listesi okundu', ACCEPT_MESSAGE_REQUEST: 'mesaj isteği kabul edildi',
  DIALOG_ACTION: 'bilinen bir pencere kapatıldı', RESTRICTION_DETECTED: 'kısıtlama ekranı görüldü', LOGIN_CHECK: 'oturum denetlendi',
  FUNCTIONAL_READ: 'işlev denetimi okuması', BACKEND_SWITCH: 'arayüz yolu değişti', IME_RESET: 'klavye sıfırlandı',
  RESTART_RECOVERY: 'yeniden başlatmadan sonra kapatıldı', RECOVERY_RUNG: 'kurtarma adımı', MANUAL_INPUT: 'elle girdi',
};
export const STEP_STATUS_LABEL: Readonly<Record<JournalStepStatus, Pill>> = {
  OK: { tone: 'green', label: 'tamam' }, FAILED: { tone: 'red', label: 'başarısız' }, SKIPPED: { tone: 'grey', label: 'atlandı' },
};
export const RUNG_LABEL: Readonly<Record<RecoveryRung, string>> = {
  RECONNECT_ADB: 'adb’yi yeniden bağla', WAKE_SCREEN: 'Ekranı uyandır', RESTART_APP: 'Uygulamayı yeniden aç',
  RESTART_UI_AUTOMATION: 'Arayüz otomasyonunu yeniden başlat', RESTART_APPIUM_SERVER: 'Appium sunucusunu yeniden başlat',
  RESTART_ADB_SERVER: 'adb sunucusunu yeniden başlat', USB_REAUTHORIZE: 'USB iznini yeniden iste', USB_POWER_CYCLE: 'USB gücünü kapatıp aç',
  REBOOT_DEVICE: 'Telefonu yeniden başlat',
};
export const MANUAL_KEY_LABEL: Readonly<Record<ManualKey, string>> = {
  BACK: 'Geri', HOME: 'Ana ekran', ENTER: 'Enter', TAB: 'Sekme', DEL: 'Sil', APP_SWITCH: 'Son uygulamalar', WAKEUP: 'Ekranı uyandır',
};

/** Send outcomes (contracts §4.3 SEND_FAILURE_CODES, SEND_UNCONFIRMED_CODES) and the phone journal's own codes. */
const CODE_TEXT: Readonly<Record<string, string>> = {
  INVALID_RECIPIENT: 'alıcı geçersiz', ACCOUNT_PAUSED: 'hesap ya da cihaz duraklatılmış', SUPPRESSED: 'alıcı engel listesinde',
  APP_CAP_REACHED: 'uygulamanın saatlik ya da günlük gönderim sınırı doldu', REPLY_TARGET_UNKNOWN: 'yanıtlanacak sohbet bulunamadı',
  WEAK_RECIPIENT: 'alıcının kimliği henüz doğrulanmadı', GROUP_THREAD: 'grup sohbetine gönderilmez', UNVALIDATED_APP_VERSION: 'uygulama sürümü doğrulanmadı (kanarya)',
  CHANNEL_HUMAN_ONLY: 'hesap yalnız insan kipinde', CHANNEL_HALTED: 'hesap durduruldu', RISK_NOT_ACCEPTED: 'Meta riski kabul edilmedi',
  TEXT_TOO_LONG: 'metin uygulamanın sınırından uzun', CANCELLED: 'gönderim iptal edildi', PAUSED: 'insan devraldı', STALE: 'daha yeni bir mesaj geldi',
  OPTED_OUT: 'kişi otomatik mesaj istemiyor', SENDS_HALTED: 'tüm gönderimler durduruldu', AI_OFF: 'AI kapatıldı', ACCOUNT_AI_OFF: 'hesapta AI kapatıldı',
  CLOSED: 'konuşma kapatıldı', NOT_PENDING: 'gönderim artık beklemiyordu', TEXT_FIDELITY: 'metin uygulamada birebir yazılamıyor; değiştirilmeden reddedildi',
  TEXT_MISMATCH: 'yazı alanındaki metin farklı çıktı; gönderilmedi', RECIPIENT_MISMATCH: 'açılan sohbet alıcıya ait değildi; hiçbir şey gönderilmedi',
  RECIPIENT_UNKNOWN: 'alıcı uygulamada bulunamadı', REJECTED: 'uygulama reddetti', SYSTEMIC: 'kalıcı bir sorun', NEVER_ARRIVED: 'gönderim telefona hiç ulaşmadı',
  GATEWAY_REJECTED: 'kanal komutu reddetti', TRANSIENT: 'geçici bir hata', EXPIRED: 'gönderim süresi doldu', INTENT_EXPIRED: 'sırada beklerken süresi doldu',
  PERMIT_TIMEOUT: 'gönderim izni zamanında alınamadı; hiçbir şey gönderilmedi', DEVICE_UNAVAILABLE: 'telefon hazır değildi',
  FLOW_ABORTED: 'akış Gönder’e dokunmadan kesildi; hiçbir şey gönderilmedi', RATE_LIMITED: 'gönderim hızı sınırı',
  OUTCOME_UNKNOWN: 'sonuç bilinmiyor', PROCESS_RESTARTED: 'servis gönderim sırasında yeniden başladı; gidip gitmediği bilinmiyor',
  INTERRUPTED_AFTER_TAP: 'Gönder’e dokunulduktan sonra akış kesildi; gidip gitmediği bilinmiyor',
  QUEUED_ON_DEVICE: 'mesaj telefonda saat simgesiyle bekliyor', TEXT_FIELD_CHANGED: 'yazı alanı değişti ve sohbet okunamadı',
  LEASE_STALE: 'cihaz kirası geçersizdi; dokunulmadı', TIMEOUT: 'adım zaman aşımına uğradı', IO: 'telefonla iletişim hatası', BACKEND_DOWN: 'arayüz yolu yanıt vermedi',
  RESET: 'klavye eski haline getirildi', UI_STEP_FAILED: 'arayüz adımı başarısız', REQUEUED: 'yeniden sıraya alındı', SENT: 'gönderildi',
  NOT_FOUND: 'beklenen öğe ekranda bulunamadı', DEVICE_PAUSED: 'cihaz duraklatılmış', MESSAGE_REQUEST_PENDING: 'mesaj isteği önce kabul edilmeli',
  LEASE_LOST: 'cihaz kirası kaybedildi', APP_VERSION_CHANGED: 'uygulama sürümü değişti', UNKNOWN_DIALOG: 'tanınmayan bir pencere çıktı',
  SECURITY_DIALOG: 'güvenlik penceresi çıktı; hiçbir şeye dokunulmadı', DB_UNAVAILABLE: 'veritabanına ulaşılamadı', RESTRICTED: 'uygulama kısıtlama gösterdi',
  NOT_ON_WHATSAPP: 'numara WhatsApp’ta değil', TAP_UNVERIFIED: 'dokunma doğrulanamadı', NO_DRIVER: 'bu uygulama için sürücü yok',
  LADDER_NOT_BUILT: 'bu kurtarma adımı henüz yok (plan 14)',
};
export const codeText = (code: string): string => CODE_TEXT[code] ?? UNKNOWN_CODE;

/** validate-app-version's fixturesRef (contracts §6.5(c)): the committed fixtures of that exact version. */
export const fixturesRefOf = (packageName: string, versionName: string): string | null =>
  (/^[A-Za-z0-9._-]+$/.test(versionName) ? `v2/services/phone/test/fixtures/${packageName}/${versionName}/` : null);
```

`v2/console/src/phone/DevicePanel.tsx`:

```tsx
// v2/console/src/phone/DevicePanel.tsx — the device: state, foreground app, battery, the last and the live screen; pause
// (drops the queued sends and says so), automate (confirmed first) and run a recovery step (spec §7.8).
import { useState, type ReactNode } from 'react';
import { RECOVERY_RUNGS, RPC, type DeviceView, type DisplayTone, type RecoveryRung } from '@jeeta/contracts';
import { DEVICE_MODE_LABEL, DEVICE_STATE_LABEL } from '../board/labels';
import { Panel } from '../board/panels';
import { StatusPill } from '../components/StatusPill';
import { Button, Field, Input } from '../components/ui';
import { formatClock } from '../core/format';
import { evidenceUrl, screenUrl } from './evidence-url';
import type { PhonePanelProps } from './phone-api';
import { LEASE_HOLDER_LABEL, RUNG_LABEL, SCREEN_CLASS_LABEL, UI_AUTOMATION_LABEL } from './phone-labels';

const STATE_TONE: Readonly<Record<DeviceView['state'], DisplayTone>> = { ready: 'green', online: 'yellow', offline: 'red', unauthorized: 'red', absent: 'red' };

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex gap-2 text-sm">
      <dt className="w-44 shrink-0 text-muted-foreground">{label}</dt>
      <dd>{children}</dd>
    </div>
  );
}

function batteryText(b: DeviceView['battery']): string {
  if (b.pct === null) return 'bilinmiyor';
  const parts = [`%${b.pct}`];
  if (b.charging === true) parts.push('şarjda');
  if (b.tempC !== null) parts.push(`${b.tempC.toFixed(1)} °C`);
  return parts.join(', ');
}

export function DevicePanel({ device, api, action, locked, stale }: PhonePanelProps & { device: DeviceView }) {
  const [confirmAuto, setConfirmAuto] = useState(false);
  const [rung, setRung] = useState<RecoveryRung>('RECONNECT_ADB');
  const [reason, setReason] = useState('');
  const [liveShot, setLiveShot] = useState(0);
  const last = device.lastEvidenceId === null ? null : evidenceUrl(device.lastEvidenceId);
  const live = liveShot === 0 ? null : screenUrl(device.id, liveShot);
  const ui = UI_AUTOMATION_LABEL[device.uiAutomation];

  const setMode = (mode: DeviceView['mode']) => action.run('device-mode', async () => {
    const r = await api.call('v2.phone.cmd.set-mode', { target: { kind: 'device', deviceId: device.id, mode }, confirm: mode === 'AUTO', reason: null }, RPC['v2.phone.cmd.set-mode'].response);
    setConfirmAuto(false);
    return mode === 'PAUSED'
      ? { tone: 'success', text: `Cihaz duraklatıldı; sıradaki ${r.droppedIntents} gönderim düşürüldü.` }
      : { tone: 'success', text: 'Cihaz otomatik kipe alındı.' };
  });
  const recover = () => action.run('device-recover', async () => {
    await api.call('v2.phone.cmd.device-recover', { deviceId: device.id, rung, appAccountId: null, reason: reason.trim() }, RPC['v2.phone.cmd.device-recover'].response);
    setReason('');
    return { tone: 'success', text: `“${RUNG_LABEL[rung]}” adımı sıraya alındı; sonucu eylem günlüğünde görünür.` };
  });

  return (
    <Panel title="Cihaz" actions={<StatusPill tone={STATE_TONE[device.state]} stale={stale} label={DEVICE_STATE_LABEL[device.state]} />}>
      <div className="grid gap-4 md:grid-cols-2">
        <dl className="flex flex-col gap-1">
          <Row label="Cihaz">{device.model === null ? device.label : `${device.label} (${device.model})`}</Row>
          <Row label="Kip">{DEVICE_MODE_LABEL[device.mode]}</Row>
          <Row label="Arayüz otomasyonu"><StatusPill tone={ui.tone} stale={stale} label={ui.label} /></Row>
          <Row label="Pil">{batteryText(device.battery)}</Row>
          <Row label="Öndeki uygulama">{device.foregroundPackage ?? '—'}</Row>
          <Row label="Ekran">{device.screenOn === false ? 'kapalı' : device.screenClass === null ? '—' : SCREEN_CLASS_LABEL[device.screenClass]}</Row>
          <Row label="Cihaz kirası">{device.lease === null ? 'boş' : `${LEASE_HOLDER_LABEL[device.lease.holder]} (${formatClock(device.lease.since)} saatinden beri)`}</Row>
          <Row label="Gönderimler">{`${device.intents.queued} sırada, ${device.intents.unconfirmed} doğrulanamadı`}</Row>
          <Row label="Meta riski">{device.metaRiskAccepted === null ? 'bilinmiyor' : device.metaRiskAccepted ? 'kabul edildi' : 'kabul edilmedi: telefon yalnız cihazı izler'}</Row>
        </dl>
        <div className="flex flex-col gap-2">
          <p className="text-sm font-medium">Son ekran görüntüsü</p>
          {last === null
            ? <p className="text-sm text-muted-foreground">Henüz kanıt yok.</p>
            : <img src={last} alt="Son ekran görüntüsü" className="max-h-96 w-fit rounded-md border border-border" />}
          <Button size="sm" variant="outline" onClick={() => setLiveShot((n) => n + 1)}>{liveShot === 0 ? 'Canlı ekranı göster' : 'Canlı ekranı yenile'}</Button>
          {live !== null && <img src={live} alt="Canlı ekran" className="max-h-96 w-fit rounded-md border border-border" />}
          <p className="text-caption text-muted-foreground">Her görüntü okuması kayda geçer.</p>
        </div>
      </div>
      <div className="mt-4 flex flex-wrap items-center gap-3">
        {device.mode === 'AUTO' ? (
          <Button variant="outline" disabled={locked} loading={action.busy === 'device-mode'} onClick={() => void setMode('PAUSED')}>Duraklat</Button>
        ) : (
          <>
            <label className="flex items-center gap-2 text-sm">
              <input type="checkbox" checked={confirmAuto} disabled={locked} onChange={(e) => setConfirmAuto(e.target.checked)} />
              Telefonun kendi başına gönderim yapmasını onaylıyorum.
            </label>
            <Button disabled={locked || !confirmAuto} loading={action.busy === 'device-mode'} onClick={() => void setMode('AUTO')}>Otomatiğe al</Button>
          </>
        )}
      </div>
      <div className="mt-4 flex flex-wrap items-end gap-3">
        <Field label="Kurtarma adımı">
          {({ id }) => (
            <select id={id} value={rung} disabled={locked} onChange={(e) => setRung(e.target.value as RecoveryRung)}
              className="rounded-md border border-border bg-surface px-2 py-1.5 text-sm">
              {RECOVERY_RUNGS.map((r) => <option key={r} value={r}>{RUNG_LABEL[r]}</option>)}
            </select>
          )}
        </Field>
        <Field label="Neden">
          {({ id }) => <Input id={id} value={reason} maxLength={200} disabled={locked} onChange={(e) => setReason(e.target.value)} />}
        </Field>
        <Button variant="outline" disabled={locked || reason.trim() === ''} loading={action.busy === 'device-recover'} onClick={() => void recover()}>
          Kurtarma adımını çalıştır
        </Button>
      </div>
    </Panel>
  );
}
```

`v2/console/src/phone/AccountsPanel.tsx`:

```tsx
// v2/console/src/phone/AccountsPanel.tsx — the app accounts (business / probe): version and canary, mode, login, sends;
// change a mode (AUTO is confirmed; a halt is lifted only with a reason, after its minimum time), re-read the chat list,
// validate a canary version (spec §7.5 "Sürüm kapısı", §7.8).
import { useState } from 'react';
import { RPC, type AppAccountView } from '@jeeta/contracts';
import { Panel } from '../board/panels';
import { StatusPill } from '../components/StatusPill';
import { Button, Field, Input, TBody, TD, TH, THead, TR, Table } from '../components/ui';
import { formatDateTime } from '../core/format';
import type { LiveState } from '../stream/live-store';
import type { PhonePanelProps } from './phone-api';
import { AUTOMATION_LABEL, CHANNEL_LABEL, HALT_REASON_LABEL, MODE_REASON_LABEL, ROLE_LABEL, fixturesRefOf } from './phone-labels';

type VersionView = NonNullable<LiveState['phone']>['value']['accounts']['versions'][number];
const BUSINESS_PACKAGES = ['com.whatsapp.w4b', 'com.instagram.android'] as const;
type BusinessPackage = (typeof BUSINESS_PACKAGES)[number];
const isBusinessPackage = (p: string): p is BusinessPackage => (BUSINESS_PACKAGES as readonly string[]).includes(p);
const MIN_REASON = 10;

function versionText(a: AppAccountView, v: VersionView | undefined): string {
  if (a.installed === false) return 'kurulu değil';
  if (a.versionName === null) return '—';
  if (a.validated === true) return `${a.versionName} (doğrulandı)`;
  if (a.validated === false) return `${a.versionName} (kanarya: ${v?.canaryTurns ?? 0} / ${v?.requiredTurns ?? '?'} prob turu)`;
  return `${a.versionName} (doğrulama durumu bilinmiyor)`;
}
const loginText = (a: AppAccountView): string =>
  `${a.loggedIn === null ? 'bilinmiyor' : a.loggedIn ? 'açık' : 'kapalı'}${a.role === 'BUSINESS' && a.muted === true ? '; bildirimleri kapalı' : ''}`;

function ModeForm({ account, api, action, locked, onDone }: Omit<PhonePanelProps, 'stale'> & { account: AppAccountView; onDone: () => void }) {
  const lifting = account.halt !== null;
  const next: AppAccountView['mode'] = lifting || account.mode === 'HUMAN_ONLY' ? 'AUTO' : 'HUMAN_ONLY';
  const [confirm, setConfirm] = useState(false);
  const [reason, setReason] = useState('');
  const ready = !locked && (next === 'HUMAN_ONLY' || confirm) && (!lifting || reason.trim().length >= MIN_REASON);
  const submit = () => action.run('account-mode', async () => {
    await api.call('v2.phone.cmd.set-mode', {
      target: { kind: 'app-account', appAccountId: account.id, mode: next }, confirm: next === 'AUTO', reason: lifting ? reason.trim() : null,
    }, RPC['v2.phone.cmd.set-mode'].response);
    onDone();
    return { tone: 'success', text: next === 'AUTO' ? `${account.displayName} otomatik kipe alındı.` : `${account.displayName} yalnız insan kipine alındı.` };
  });
  return (
    <div className="mt-4 flex flex-col gap-3 rounded-md border border-border p-3" aria-label="Kip değişikliği">
      <p className="text-sm font-medium">{`${account.displayName}: ${next === 'AUTO' ? 'otomatik kip' : 'yalnız insan kipi'}`}</p>
      {lifting && account.halt !== null && (
        <p className="text-sm text-muted-foreground">{`Durdurma en erken ${formatDateTime(account.halt.minUntil)} kaldırılabilir.`}</p>
      )}
      {next === 'AUTO' && (
        <label className="flex items-center gap-2 text-sm">
          <input type="checkbox" checked={confirm} disabled={locked} onChange={(e) => setConfirm(e.target.checked)} />
          Bu hesabın kendi başına gönderim yapmasını onaylıyorum.
        </label>
      )}
      {lifting && (
        <Field label={`Neden (en az ${MIN_REASON} karakter)`}>
          {({ id }) => <Input id={id} value={reason} maxLength={500} disabled={locked} onChange={(e) => setReason(e.target.value)} />}
        </Field>
      )}
      <div className="flex gap-2">
        <Button disabled={!ready} loading={action.busy === 'account-mode'} onClick={() => void submit()}>
          {lifting ? 'Durdurmayı kaldır ve otomatiğe al' : next === 'AUTO' ? 'Otomatiğe al' : 'Yalnız insana al'}
        </Button>
        <Button variant="ghost" onClick={onDone}>Vazgeç</Button>
      </div>
    </div>
  );
}

export function AccountsPanel({ accounts, versions, api, action, locked, stale }: PhonePanelProps & { accounts: readonly AppAccountView[]; versions: readonly VersionView[] }) {
  const [editing, setEditing] = useState<string | null>(null);
  const target = accounts.find((a) => a.id === editing) ?? null;
  const sync = (a: AppAccountView) => action.run(`sync:${a.id}`, async () => {
    await api.call('v2.phone.cmd.sync-thread', { appAccountId: a.id, threadId: null }, RPC['v2.phone.cmd.sync-thread'].response);
    return { tone: 'success', text: `${a.displayName}: sohbet listesi yeniden okunacak.` };
  });
  const validate = (a: AppAccountView, pkg: BusinessPackage, versionName: string, fixturesRef: string) => action.run(`validate:${a.id}`, async () => {
    const v = await api.call('v2.phone.cmd.validate-app-version', { packageName: pkg, versionName, fixturesRef, note: null }, RPC['v2.phone.cmd.validate-app-version'].response);
    return { tone: 'success', text: `${v.versionName} sürümü doğrulandı.` };
  });

  return (
    <Panel title="Uygulama hesapları">
      {accounts.length === 0 ? (
        <p className="text-sm text-muted-foreground">Bu cihazda kayıtlı hesap yok; hesaplar makinede “jeeta-phone account add” ile eklenir.</p>
      ) : (
        <Table>
          <THead><TR><TH>Hesap</TH><TH>Rol</TH><TH>Sürüm</TH><TH>Kip</TH><TH>Oturum</TH><TH numeric>Gönderim (saat / gün)</TH><TH /></TR></THead>
          <TBody>
            {accounts.map((a) => {
              const v = versions.find((x) => x.packageName === a.packageName && x.versionName === a.versionName);
              const pill = AUTOMATION_LABEL[a.automationMode];
              const ref = a.versionName === null ? null : fixturesRefOf(a.packageName, a.versionName);
              const canValidate = a.role === 'BUSINESS' && a.validated === false && a.versionName !== null && ref !== null && isBusinessPackage(a.packageName);
              return (
                <TR key={a.id}>
                  <TD>
                    <div>{`${CHANNEL_LABEL[a.channel]}: ${a.displayName}`}</div>
                    <div className="text-caption text-muted-foreground">{a.identity.value}</div>
                  </TD>
                  <TD>{ROLE_LABEL[a.role]}</TD>
                  <TD>{versionText(a, v)}</TD>
                  <TD>
                    <StatusPill tone={pill.tone} stale={stale} label={pill.label} />
                    {a.halt !== null && <div className="text-caption">{`${HALT_REASON_LABEL[a.halt.reason]}; en erken ${formatDateTime(a.halt.minUntil)}`}</div>}
                    {a.halt === null && a.mode === 'HUMAN_ONLY' && <div className="text-caption">{MODE_REASON_LABEL[a.modeReason]}</div>}
                  </TD>
                  <TD>{loginText(a)}</TD>
                  <TD numeric>{`${a.sendsLastHour} / ${a.sendsLastDay}`}</TD>
                  <TD>
                    <div className="flex flex-wrap gap-1">
                      <Button size="sm" variant="outline" disabled={locked} onClick={() => setEditing(a.id)}>Kipi değiştir</Button>
                      <Button size="sm" variant="ghost" disabled={locked} loading={action.busy === `sync:${a.id}`} onClick={() => void sync(a)}>Sohbetleri yeniden oku</Button>
                      {canValidate && a.versionName !== null && ref !== null && isBusinessPackage(a.packageName) && (
                        <Button size="sm" variant="ghost" disabled={locked} loading={action.busy === `validate:${a.id}`}
                          onClick={() => void validate(a, a.packageName as BusinessPackage, a.versionName as string, ref)}>Sürümü doğrula</Button>
                      )}
                    </div>
                  </TD>
                </TR>
              );
            })}
          </TBody>
        </Table>
      )}
      {target !== null && <ModeForm account={target} api={api} action={action} locked={locked} onDone={() => setEditing(null)} />}
    </Panel>
  );
}
```

`v2/console/src/phone/JournalPanel.tsx`:

```tsx
// v2/console/src/phone/JournalPanel.tsx — the action journal step by step with its evidence image, and the latest sends
// (spec §7.8; §7.5 "Gönderim akışı": FAILED and UNCONFIRMED never look sent).
import { useState } from 'react';
import { keepPreviousData, useQuery } from '@tanstack/react-query';
import { RPC } from '@jeeta/contracts';
import { ApiError } from '../api/http-client';
import { Panel } from '../board/panels';
import { StatusPill } from '../components/StatusPill';
import { Button, Callout, TBody, TD, TH, THead, TR, Table } from '../components/ui';
import { formatClock } from '../core/format';
import { evidenceUrl } from './evidence-url';
import type { PhoneApi } from './phone-api';
import { INTENT_STATE_LABEL, STEP_LABEL, STEP_STATUS_LABEL, codeText } from './phone-labels';

const PAGE = 50;
const Code = ({ code }: { code: string | null }) => (code === null ? null : <span data-code={code}>{codeText(code)}</span>);

export function JournalPanel({ api, deviceId, refreshAt }: { api: PhoneApi; deviceId: string; refreshAt: string }) {
  const [cursor, setCursor] = useState<string | null>(null);
  const [shown, setShown] = useState<string | null>(null);
  const q = useQuery({
    queryKey: ['phone.journal', deviceId, cursor, cursor === null ? refreshAt : null],
    queryFn: () => api.call('v2.phone.q.journal', { deviceId, intentId: null, turnId: null, cursor, limit: PAGE }, RPC['v2.phone.q.journal'].response),
    placeholderData: keepPreviousData,
  });
  const image = shown === null ? null : evidenceUrl(shown);
  const data = q.data;

  return (
    <Panel title="Eylem günlüğü">
      {q.isError && <Callout tone="danger">{q.error instanceof ApiError ? q.error.message : 'Eylem günlüğü okunamadı.'}</Callout>}
      {q.isPending && <p className="text-sm text-muted-foreground">Yükleniyor.</p>}
      {data !== undefined && (
        <div className="flex flex-col gap-4">
          {data.entries.length === 0 ? <p className="text-sm text-muted-foreground">Henüz kayıt yok.</p> : (
            <Table>
              <THead><TR><TH>Saat</TH><TH>Adım</TH><TH>Sonuç</TH><TH>Ayrıntı</TH><TH>Yol</TH><TH numeric>Süre</TH><TH>Kanıt</TH></TR></THead>
              <TBody>
                {data.entries.map((e) => {
                  const pill = STEP_STATUS_LABEL[e.status];
                  return (
                    <TR key={e.id}>
                      <TD>{formatClock(e.at)}</TD>
                      <TD>{STEP_LABEL[e.step]}</TD>
                      <TD><StatusPill tone={pill.tone} label={pill.label} /></TD>
                      <TD><Code code={e.code} /></TD>
                      <TD>{e.backend === null ? '' : e.backend === 'appium' ? 'Appium' : 'ham adb'}</TD>
                      <TD numeric>{e.durationMs === null ? '' : `${e.durationMs} ms`}</TD>
                      <TD>
                        {e.evidenceId !== null && (
                          <Button size="sm" variant="ghost" onClick={() => setShown(shown === e.evidenceId ? null : e.evidenceId)}>
                            {shown === e.evidenceId ? 'Kanıtı gizle' : 'Kanıtı göster'}
                          </Button>
                        )}
                      </TD>
                    </TR>
                  );
                })}
              </TBody>
            </Table>
          )}
          {image !== null && <img src={image} alt="Kanıt görüntüsü" className="max-h-[32rem] w-fit rounded-md border border-border" />}
          {data.intents.length > 0 && (
            <Table>
              <THead><TR><TH>Gönderim</TH><TH>Durum</TH><TH>Sonuç</TH><TH>Sıraya alındı</TH><TH>Dokunuldu</TH><TH>Sonuçlandı</TH></TR></THead>
              <TBody>
                {data.intents.map((i) => (
                  <TR key={i.id}>
                    <TD>{i.kind === 'PROBE_SEND' ? 'prob' : 'yanıt'}</TD>
                    <TD>{INTENT_STATE_LABEL[i.state]}</TD>
                    <TD><Code code={i.outcomeCode} /></TD>
                    <TD>{formatClock(i.queuedAt)}</TD>
                    <TD>{formatClock(i.tappedAt)}</TD>
                    <TD>{formatClock(i.settledAt)}</TD>
                  </TR>
                ))}
              </TBody>
            </Table>
          )}
          <div className="flex gap-2">
            {cursor !== null && <Button size="sm" variant="ghost" onClick={() => setCursor(null)}>En yeni kayıtlar</Button>}
            {data.nextCursor !== null && <Button size="sm" variant="outline" onClick={() => setCursor(data.nextCursor)}>Daha eski kayıtlar</Button>}
          </div>
        </div>
      )}
    </Panel>
  );
}
```

`v2/console/src/phone/ManualInputPanel.tsx`:

```tsx
// v2/console/src/phone/ManualInputPanel.tsx — supervised manual input (spec §7.8, §7.5): every input asks for the
// operator's code (step-up `always`), holds the MANUAL lease, and is journaled with the screen it left.
import { useState } from 'react';
import { MANUAL_KEYS, RPC, type ManualInput } from '@jeeta/contracts';
import { Panel } from '../board/panels';
import { Button, Field, Input, Textarea } from '../components/ui';
import { formatClock } from '../core/format';
import { evidenceUrl } from './evidence-url';
import type { PhonePanelProps } from './phone-api';
import { MANUAL_KEY_LABEL, SCREEN_CLASS_LABEL } from './phone-labels';

export function ManualInputPanel({ deviceId, api, action, locked }: Omit<PhonePanelProps, 'stale'> & { deviceId: string }) {
  const [label, setLabel] = useState('');
  const [text, setText] = useState('');
  const [shot, setShot] = useState<string | null>(null);

  const send = (input: ManualInput, done: string) => action.run('manual-input', async () => {
    const r = await api.call('v2.phone.cmd.manual-input', { deviceId, input }, RPC['v2.phone.cmd.manual-input'].response);
    setShot(r.evidenceId === null ? null : evidenceUrl(r.evidenceId));
    const screenText = r.screenClass === null ? '' : ` Ekran: ${SCREEN_CLASS_LABEL[r.screenClass]}.`;
    const session = r.leaseExpiresAt === null ? ' Elle girdi oturumu kapandı.' : ` Oturum ${formatClock(r.leaseExpiresAt)} saatine kadar açık.`;
    return { tone: 'success', text: `${done}.${screenText}${session}` };
  });

  return (
    <Panel title="Denetimli elle girdi">
      <p className="mb-3 text-sm text-muted-foreground">
        Her girdi doğrulama kodu ister, otomatik işleri bekletir ve eylem günlüğüne ekran görüntüsüyle yazılır.
      </p>
      <div className="flex flex-wrap gap-2">
        {MANUAL_KEYS.map((k) => (
          <Button key={k} size="sm" variant="outline" disabled={locked} onClick={() => void send({ kind: 'KEY', key: k }, MANUAL_KEY_LABEL[k])}>{MANUAL_KEY_LABEL[k]}</Button>
        ))}
        <Button size="sm" variant="outline" disabled={locked} onClick={() => void send({ kind: 'SCREENSHOT' }, 'Ekran görüntüsü alındı')}>Ekran görüntüsü al</Button>
        <Button size="sm" variant="ghost" disabled={locked} onClick={() => void send({ kind: 'END_SESSION' }, 'Elle girdi bitti')}>Elle girdiyi bitir</Button>
      </div>
      <div className="mt-4 flex flex-wrap items-end gap-3">
        <Field label="Ekrandaki yazıya dokun">
          {({ id }) => <Input id={id} value={label} maxLength={200} disabled={locked} onChange={(e) => setLabel(e.target.value)} />}
        </Field>
        <Button size="sm" disabled={locked || label.trim() === ''} onClick={() => void send({ kind: 'TAP_ON', label: label.trim(), occurrence: 1 }, `“${label.trim()}” yazısına dokunuldu`)}>Dokun</Button>
      </div>
      <div className="mt-4 flex flex-wrap items-end gap-3">
        <Field label="Yazılacak metin">
          {({ id }) => <Textarea id={id} value={text} maxLength={4096} rows={3} disabled={locked} onChange={(e) => setText(e.target.value)} />}
        </Field>
        <Button size="sm" disabled={locked || text === ''} onClick={() => void send({ kind: 'TEXT', text }, 'Metin yazıldı')}>Yaz</Button>
      </div>
      {shot !== null && <img src={shot} alt="Elle girdiden sonraki ekran" className="mt-4 max-h-96 w-fit rounded-md border border-border" />}
    </Panel>
  );
}
```

`v2/console/src/phone/PhoneScreen.tsx`:

```tsx
// v2/console/src/phone/PhoneScreen.tsx — spec §7.8 "Telefon": the device, its accounts, the journal and manual input.
import { useState } from 'react';
import { useAction } from '../board/use-action';
import { Callout, cn } from '../components/ui';
import { formatClock } from '../core/format';
import type { LiveState } from '../stream/live-store';
import type { StreamStatus } from '../stream/stream-client';
import { AccountsPanel } from './AccountsPanel';
import { DevicePanel } from './DevicePanel';
import { JournalPanel } from './JournalPanel';
import { ManualInputPanel } from './ManualInputPanel';
import type { PhoneApi } from './phone-api';

export interface PhoneScreenProps {
  api: PhoneApi;
  live: LiveState;
  stream: StreamStatus;
  readOnly: boolean;
}

export function PhoneScreen({ api, live, stream, readOnly }: PhoneScreenProps) {
  const action = useAction();
  const [selected, setSelected] = useState<string | null>(null);
  const stale = stream.kind === 'stale' || stream.kind === 'closed';
  const locked = readOnly || action.busy !== null;
  const phone = live.phone;
  if (phone === null) {
    return <Callout tone="info">{live.degraded.includes('phone') ? 'Telefon servisi yanıt vermiyor; telefon durumu bilinmiyor.' : 'Telefon durumu bilinmiyor.'}</Callout>;
  }
  const devices = phone.value.devices.devices;
  const device = devices.find((d) => d.id === selected) ?? devices[0] ?? null;
  const panel = { api, action, locked, stale };

  return (
    <div className="flex flex-col gap-4">
      {stale && <Callout tone="warning">{`Bağlantı koptu; telefon bilgisi ${formatClock(phone.at)} itibarıyla bayat.`}</Callout>}
      {readOnly && <Callout tone="warning">Salt-okunur kip: telefon izlenebilir; eylemler bağlantı dönünce yapılabilir.</Callout>}
      {action.result !== null && <Callout tone={action.result.tone}>{action.result.text}</Callout>}
      {device === null ? <Callout tone="info">Kayıtlı cihaz yok.</Callout> : (
        <div className={cn('flex flex-col gap-4', stale && 'opacity-60')}>
          {devices.length > 1 && (
            <label className="flex items-center gap-2 text-sm">
              Cihaz
              <select value={device.id} onChange={(e) => setSelected(e.target.value)} className="rounded-md border border-border bg-surface px-2 py-1.5 text-sm">
                {devices.map((d) => <option key={d.id} value={d.id}>{d.label}</option>)}
              </select>
            </label>
          )}
          <DevicePanel device={device} {...panel} />
          <AccountsPanel accounts={phone.value.accounts.accounts.filter((a) => a.deviceId === device.id)} versions={phone.value.accounts.versions} {...panel} />
          <JournalPanel api={api} deviceId={device.id} refreshAt={phone.at} />
          <ManualInputPanel deviceId={device.id} api={api} action={action} locked={locked} />
        </div>
      )}
    </div>
  );
}
```

The shell (plan 04 as changed by plan 09 Task 9 and Task 12):

- `v2/console/src/shell/router.ts`: replace `export type Route = 'board' | 'conversations' | 'setup';` with
  `export type Route = 'board' | 'conversations' | 'phone' | 'setup';`; replace
  `export const ROUTE_PATH: Readonly<Record<Route, string>> = { board: '/', conversations: '/conversations', setup: '/kurulum' };` with
  `export const ROUTE_PATH: Readonly<Record<Route, string>> = { board: '/', conversations: '/conversations', phone: '/telefon', setup: '/kurulum' };`;
  and replace `  pathname === ROUTE_PATH.setup ? 'setup'` with `  pathname === ROUTE_PATH.setup ? 'setup' : pathname === ROUTE_PATH.phone ? 'phone'`.
- `v2/console/src/shell/AppShell.tsx`: insert `  { route: 'phone', label: 'Telefon' },` after the line `  { route: 'conversations', label: 'Konuşmalar' },`.
- `v2/console/src/shell/App.tsx`: insert `import { PhoneScreen } from '../phone/PhoneScreen';` after the line
  `import { ConversationsScreen } from '../conversations/ConversationsScreen';`, and insert
  `          {route === 'phone' && <PhoneScreen api={s.api} live={live} stream={stream} readOnly={readOnly} />}` after the line that
  starts with `          {route === 'conversations' && <ConversationsScreen`.
- `v2/console/src/core/error-text.ts`: insert before the closing `};` of `TEXT`:

```ts
// v2/console/src/core/error-text.ts (addition: the phone's refusals, contracts §1.7)
  PHONE_DEVICE_NOT_FOUND: 'Cihaz bulunamadı.',
  PHONE_APP_ACCOUNT_NOT_FOUND: 'Uygulama hesabı bulunamadı.',
  PHONE_THREAD_NOT_FOUND: 'Sohbet bulunamadı.',
  PHONE_EVIDENCE_NOT_FOUND: 'Kanıt bulunamadı.',
  PHONE_EVIDENCE_EXPIRED: 'Kanıtın saklama süresi (30 gün) doldu.',
  PHONE_VERSION_UNKNOWN: 'Bu uygulama sürümü telefonda hiç görülmedi.',
  PHONE_RISK_NOT_ACCEPTED: 'Meta riski kabul edilmeden telefon uygulamalara dokunmaz; önce Kurulum’da kabul kaydını yapın.',
  PHONE_DEVICE_PAUSED: 'Cihaz duraklatılmış.',
  PHONE_CONFIRMATION_REQUIRED: 'Otomatik kip ancak onayla açılır.',
  PHONE_REASON_REQUIRED: 'Durdurulmuş bir hesabı açmak için en az 10 karakterlik bir neden yazın.',
  PHONE_HALT_MIN_NOT_ELAPSED: 'Kısıtlama durdurması en erken 24 saat sonra kaldırılabilir.',
  PHONE_INVALID_INPUT: 'Bu girdi geçersiz.',
  PHONE_SCREEN_NOT_ALLOWED: 'Bu ekranda elle girdiye izin verilmiyor.',
  PHONE_NOT_MESSAGE_REQUEST: 'Bu sohbet bir mesaj isteği değil.',
  PHONE_CANARY_NOT_PASSED: 'Kanarya ölçütü henüz karşılanmadı; sürüm doğrulanamaz.',
  PHONE_RECOVERY_RATE_LIMITED: 'Bu kurtarma adımı son bir saatte 3 kez çalıştı; bir insana bakması gerekiyor.',
  PHONE_RECOVERY_NOT_ALLOWED: 'Cihazın durumu bu kurtarma adımına izin vermiyor (izin yok, aşırı sıcak ya da pil %20’nin altında).',
  PHONE_RECOVERY_UNAVAILABLE: 'Bu kurtarma adımı bu makinede yok.',
  PHONE_LEASE_BUSY: 'Telefon şu an başka bir işte; biraz sonra yeniden deneyin.',
  PHONE_DEVICE_NOT_READY: 'Telefon hazır değil.',
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/console typecheck && pnpm --filter @jeeta/console exec vitest run src/phone src/shell src/core`
Expected: PASS — `phone-labels.test.ts` (4), `phone-routes.test.ts` (3), `PhoneScreen.test.tsx` (8), plan 09's
`router.test.ts` and plan 04's `App.test.tsx` and `error-text.test.ts` unchanged; the type-check exits 0. Then
`pnpm --filter @jeeta/console build && pnpm arch:test console-safe-links` — Vite prints `✓ built in`, and the safe-links
rule still holds (the screen sets no `href`; its images use `src` built only from UUIDv7 ids).

- [ ] **Step 5: Commit**

```bash
git add v2/console/src/phone v2/console/src/test/phone-fixtures.ts v2/console/src/shell/router.ts v2/console/src/shell/AppShell.tsx \
  v2/console/src/shell/App.tsx v2/console/src/core/error-text.ts \
  && git commit -m "feat(v2-console): add the Telefon screen with device, accounts, journal, evidence and supervised manual input"
```

### Task 39: The channel-gateway contract suite against the composed phone service

**Files:**
- Create: `v2/services/phone/test/support/messaging-app-rig.ts`, `v2/services/phone/test/support/phone-channel-harness.ts`
- Test: `v2/services/phone/test/contracts/channel-gateway.contract.spec.ts`

**Interfaces:**
- Consumes: plan 01c — `describeChannelGatewayContract(name, makeHarness)`, `ChannelGatewayHarness`, `DeliveredMessage`, `startPostgres`, `createTestSchema`, `requireDocker` (`@jeeta/test-kit`); plan 01b — `InMemoryBus`, `InMemoryBusNetwork`, `BusCommandClient`, `FakeClock`; plan 05 — `configurePhoneApp`, `PhoneEnvSchema`, `createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient`, `FakeAdb`, `DUMPS`, `FakeDeviceTracker`, `FakeAppium`, `FakeHostUnits`, `FakeHostInspector`; Task 37 — `PhoneApp.messaging`, `PhoneOverrides.flows`, `.messaging`, `.keyRing`, `TEST_KEY_RING`; Tasks 17, 19 — `SendTap`, `DeviceSim`, `fixtureFlow`, `FIXTURE_PKG`; `CHANNEL_IMPLEMENTATIONS`, `ChannelInboundEnvelopeSchema`, `ChannelSendSettledSchema`, `sendAttemptKey`, `DEFAULT_TENANT_ID` (`@jeeta/contracts`).
- Produces: `startMessagingAppRig(opts: { databaseUrl: string; schema: string; clock?: FakeClock }): Promise<MessagingAppRig>` with `app`, `sim`, `clock`, `prisma`, `business`, `conversationBus`, `permit` (`answer`, `perTurn`, `hold`, `asked`), `setHalted(state)`, `breakNextOpen()`, `breakNextTapAfterTransmit()`, `deliveries()`, `call(side, subject, data, key)`, `settle(fakeMs)`, `envelopes(type)`, `threadIds()`, `dispose()`; `phoneChannelHarness(rig): ChannelGatewayHarness`; constants `CUSTOMER_NUMBER`, `BUSINESS_NUMBER`, `UNREPRODUCIBLE`.

Spec §7.3 "Kanal sözleşmesi" and §13.1 ("e-posta ve telefon geçitleri aynı takımı geçer"); contracts §3.8 (`ChannelGatewayHarness`, X6 of plan 01c: `injectExternalEcho` is required because `WHATSAPP/phone` echoes), §4.5 laws L1–L14. The suite runs the REAL composed phone service — `configurePhoneApp`, Postgres, the in-memory bus, the outbox, the job runner, the tickers on a fake clock — with only the device world simulated (`DeviceSim` behind the real `AdbPort` contract, the fixture app's flow registered for the business package). The gateway under test is the conversation's view: a bus client calling the same `v2.phone.*` subjects as plan 07's `PhoneChannelGateway`; the fake conversation answers `v2.conversation.q.send-permit` and writes `v2-control/sendsHalted` itself, so the fence's real KV and bus adapters are exercised.
How the harness reaches the four control points of §3.8: `breakNextSend('before-transmit')` fails the next deep-link
open (`am start … -d jeetafixture://chat…`), so the flow stops at `OPEN_THREAD`, before `TAP_INTENDED`:
`FAILED{retriable:true, FLOW_ABORTED}`; `'after-transmit'` lets the next Send tap reach the counterparty, then drops the
app to the launcher and reports the session lost, so the runner's read-and-close finds no thread on screen and settles
`UNCONFIRMED{INTERRUPTED_AFTER_TAP}` (with the thread still on screen it would prove the bubble and settle `SENT`, which
is the read-and-close rule of Task 21, not a broken send); `holdBeforeTransmit` holds the fake
conversation's answer to the next send-permit question — the last check before the point of no return (spec §7.5 step
5) — and answers it with the decision in force at release; `injectExternalEcho` writes in the simulated app as the owner
would and asks for a thread read (`v2.phone.cmd.sync-thread`, operator), which finds the unmatched outbound bubble.

- [ ] **Step 1: Write the test**

`v2/services/phone/test/support/messaging-app-rig.ts`:

```ts
// v2/services/phone/test/support/messaging-app-rig.ts — the composed phone service (configurePhoneApp) on a real test
// schema and the in-memory bus, every timer on one FakeClock, with only the device world simulated: DeviceSim behind
// AdbPort and UiDriver, the fixture app's flow registered for the business package, a fake conversation answering the
// send fence. Shared by the channel-gateway contract suite (Task 39) and the component test (Task 40).
import { InMemoryBus, InMemoryBusNetwork } from '@jeeta/bus';
import { BusCommandClient } from '@jeeta/bus-nats';
import { FakeClock, UuidV7Generator, ok, type Result } from '@jeeta/kernel';
import {
  DEFAULT_TENANT_ID, type Actor, type AdbCall, type AdbDeviceEntry, type AdbErrorCode, type AdbPort, type AdbResult, type AppError,
  type LeaseGuard, type RpcRequest, type RpcResponse, type RpcSubject, type SendPermitDecision, type UiError,
} from '@jeeta/contracts';
import { createLogger } from '@jeeta/platform';
import { SendTap } from '../../src/adapters/outbound/apps/send-tap';
import { createPrismaClient, type PrismaClient } from '../../src/adapters/outbound/persistence/prisma-client';
import type { AppAccountRecord } from '../../src/application/ports/app-account.repository.port';
import type { SendTapPort } from '../../src/application/ports/send-tap.port';
import { PhoneEnvSchema } from '../../src/composition/config';
import { createFlowRegistry } from '../../src/composition/flows';
import { configurePhoneApp, type PhoneApp } from '../../src/composition/wiring';
import { DUMPS, FakeAdb } from '../fakes/fake-adb.fake';
import { FakeAppium, FakeDeviceTracker, FakeHostInspector, FakeHostUnits } from '../fakes/fake-host.fake';
import { InMemoryEvidenceStore } from '../fakes/in-memory-evidence.fake';
import { DeviceSim } from './device-sim';
import { FIXTURE_PKG, fixtureFlow } from './fixture-flow';
import { TEST_KEY_RING } from './phone-test-app';

export const CUSTOMER_NUMBER = '+905000000001';
export const BUSINESS_NUMBER = '+905000000010';
/** A character the fixture flow refuses to type (law L7's refusal half); never in the kit's fidelity text. */
export const UNREPRODUCIBLE = '⁂';
/** The fake clock starts at the real time, so rows that take the database's now() (the outbox) agree with it. */
const RIG_START = new Date().toISOString();
/** The operator just stepped up (the gateway checks step-up; the phone records the actor). */
const OPERATOR: Actor = { kind: 'operator', id: '01900000-0000-7000-8000-0000000000aa', stepUpAt: Math.floor(Date.parse(RIG_START) / 1000) };
const CONVERSATION: Actor = { kind: 'service', id: 'conversation' };
const RISK = JSON.stringify({
  acceptanceId: '01900000-0000-7000-8000-000000000101', operatorId: '01900000-0000-7000-8000-0000000000aa',
  item: 'META_TERMS_PHONE_CHANNELS', statementVersion: '2026-10-02', acceptedAt: '2026-10-02T00:00:00.000Z',
});
const STEP_FAKE_MS = 50;
const STEP_REAL_MS = 10;
const realPause = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

/** The phone the monitor sees (plan 05's probes, answered like phone-test-app does) in front of the simulated apps:
 *  what the simulation answers wins; a probe it has no answer for gets the monitor's healthy reading. */
class SimulatedPhoneAdb implements AdbPort {
  private readonly monitor: FakeAdb;
  private failOpen = false;
  constructor(private readonly sim: DeviceSim, serial: string) {
    this.monitor = new FakeAdb((args) => this.monitorAnswer(args));
    this.monitor.devices = [{ serial, state: 'device', model: null }];
  }
  private monitorAnswer(args: readonly string[]): string {
    const sim = this.sim;
    const cmd = args.join(' ');
    if (cmd === 'getprop sys.boot_completed') return '1';
    if (cmd === 'getprop persist.sys.timezone') return `${sim.timeZone}\n`;
    if (cmd.startsWith('getprop ')) return 'Test';
    if (cmd === 'dumpsys battery') return DUMPS.battery({ level: 81, status: 2, usb: true });
    if (cmd === 'dumpsys thermalservice') return DUMPS.thermal(0);
    if (cmd === 'dumpsys window displays') return DUMPS.window(null);
    if (cmd === 'dumpsys connectivity') return DUMPS.connectivity(100);
    return '0';
  }
  /** The next deep link into a chat fails (the flow stops at OPEN_THREAD, before TAP_INTENDED). */
  breakNextOpen(): void { this.failOpen = true; }
  serverVersion(timeoutMs: number): Promise<AdbResult> { return this.monitor.serverVersion(); void timeoutMs; }
  listDevices(): Promise<{ ok: true; devices: AdbDeviceEntry[]; durationMs: number } | { ok: false; code: AdbErrorCode; message: string; durationMs: number }> { return this.monitor.listDevices(); }
  async execOut(call: AdbCall & { serial: string }, guard: LeaseGuard | null): Promise<AdbResult> {
    if (this.failOpen && call.args[0] === 'am' && call.args[1] === 'start' && call.args.some((a) => a.startsWith('jeetafixture://chat'))) {
      this.failOpen = false;
      return { ok: false, code: 'TIMEOUT', message: 'the deep link did not answer', durationMs: 1 };
    }
    const r = await this.sim.adb.execOut(call, guard);
    if (!r.ok && r.code === 'SPAWN_FAILED' && r.message.startsWith('the simulated phone has no answer')) return this.monitor.execOut(call, guard);
    return r;
  }
  reconnect(serial: string, timeoutMs: number): Promise<AdbResult> { return this.sim.adb.reconnect(serial, timeoutMs); }
  reboot(serial: string, timeoutMs: number, guard: LeaseGuard): Promise<AdbResult> { return this.sim.adb.reboot(serial, timeoutMs, guard); }
  forceStop(serial: string, pkg: string, guard: LeaseGuard): Promise<AdbResult> { return this.sim.adb.forceStop(serial, pkg, guard); }
}

/** The real Send tap, which can report the session lost right after the tap went out (the after-transmit break), and
 *  which remembers which intent each physical delivery belongs to (DeliveredMessage.gatewayRefId). */
class RecordingSendTap implements SendTapPort {
  private readonly real = new SendTap();
  breakAfter = false;
  readonly deliveries: Array<{ intentId: string; text: string; number: string }> = [];
  constructor(private readonly sim: DeviceSim, private readonly runningIntent: () => Promise<string | null>) {}
  async tapSend(input: Parameters<SendTapPort['tapSend']>[0]): Promise<Result<void, UiError>> {
    const intentId = await this.runningIntent();
    const before = this.sim.delivered.length;
    const r = await this.real.tapSend(input);
    for (const d of this.sim.delivered.slice(before)) this.deliveries.push({ intentId: intentId ?? '', text: d.text, number: d.number });
    if (r.ok && this.breakAfter) {
      // the message went out; then the app drops to the launcher and the UI session is lost, so nothing on screen can
      // prove the bubble any more: the read-and-close of the runner can only settle UNCONFIRMED{INTERRUPTED_AFTER_TAP}
      this.breakAfter = false;
      this.sim.screen = { kind: 'home' };
      return { ok: false, error: { code: 'SESSION_LOST', message: 'the UI session dropped right after the tap' } };
    }
    return r;
  }
}

export interface FakePermit {
  /** The default answer; 'timeout' = never answers (the 2 s budget runs out on the fake clock). */
  answer: SendPermitDecision | 'timeout';
  readonly perTurn: Map<string, SendPermitDecision>;
  readonly asked: string[];
  /** Set by holdBeforeTransmit: the next question waits for it, then gets the decision in force at that moment. */
  hold: (() => Promise<void>) | null;
}

export interface MessagingAppRig {
  app: PhoneApp; sim: DeviceSim; clock: FakeClock; prisma: PrismaClient; business: AppAccountRecord; permit: FakePermit;
  conversationBus: InMemoryBus;
  setHalted(state: 'halted' | 'running' | 'unreadable'): Promise<void>;
  breakNextOpen(): void;
  breakNextTapAfterTransmit(): void;
  /** Physical deliveries made by the Send tap (owner writes excluded), with the intent each one belongs to. */
  deliveries(): ReadonlyArray<{ intentId: string; text: string; number: string }>;
  call<S extends RpcSubject>(side: 'conversation' | 'operator', subject: S, data: RpcRequest<S>, key: string | null): Promise<Result<RpcResponse<S>, AppError>>;
  /** Advances the fake clock in 50 ms steps with 10 ms of real time each (the kit's own pace). */
  settle(fakeMs: number): Promise<void>;
  /** Outbox event data of one type, in write order. */
  envelopes(type: string): Promise<unknown[]>;
  threadIds(): Promise<string[]>;
  dispose(): Promise<void>;
}

/** `databaseUrl` is the suite's TestSchema.runtimeUrl and `schema` its TestSchema.schema: the Prisma client is bound to
 *  that schema (contracts §9.2, D82), because the search_path of runtimeUrl reaches raw SQL only. */
export async function startMessagingAppRig(opts: { databaseUrl: string; schema: string; clock?: FakeClock }): Promise<MessagingAppRig> {
  const clock = opts.clock ?? new FakeClock(RIG_START);
  const ids = new UuidV7Generator(clock);
  const network = new InMemoryBusNetwork();
  const bus = (service: 'phone' | 'conversation' | 'gateway' | 'auth'): InMemoryBus =>
    new InMemoryBus({ service, tenantId: DEFAULT_TENANT_ID, clock, scheduler: clock, network });
  const phoneBus = bus('phone');
  const conversationBus = bus('conversation');
  const gatewayBus = bus('gateway');
  const authBus = bus('auth');
  const sim = new DeviceSim(clock);
  const adb = new SimulatedPhoneAdb(sim, sim.serial);
  const prisma = createPrismaClient(opts.databaseUrl, { max: 4, schema: opts.schema });
  const tap = new RecordingSendTap(sim, async () => {
    const rows = await prisma.$queryRawUnsafe<Array<{ id: string }>>(`SELECT "id" FROM "intents" WHERE "state" = 'RUNNING' AND "tapIntendedAt" IS NOT NULL ORDER BY "tapIntendedAt" DESC LIMIT 1`);
    return rows[0]?.id ?? null;
  });
  const tracker = new FakeDeviceTracker();
  const config = PhoneEnvSchema.parse({
    NODE_ENV: 'test', LOG_LEVEL: 'warn', NATS_URL: 'nats://127.0.0.1:4222', NATS_NKEY_SEED_FILE: '/nonexistent',
    DATABASE_URL_FILE: '/nonexistent', PHONE_SECRET_KEYS_FILE: '/nonexistent', SERVICE_INSTANCE: 'phone:rig',
  });
  const exits: number[] = [];
  const app = configurePhoneApp(config, {
    clock, scheduler: clock, ids, bus: phoneBus, prisma, databaseUrl: opts.databaseUrl, adb, tracker, appium: new FakeAppium(),
    units: new FakeHostUnits(), host: new FakeHostInspector(), logger: createLogger({ service: 'phone', version: 'test', level: 'warn' }),
    exit: ((code: number) => { exits.push(code); return undefined as never; }),
    keyRing: TEST_KEY_RING,
    flows: createFlowRegistry([{ accountPackage: 'com.whatsapp.w4b', flow: fixtureFlow({ cannotType: UNREPRODUCIBLE }) }]),
    messaging: { appium: sim.appium, notifications: sim.notifications, evidenceStore: new InMemoryEvidenceStore(), sleeper: clock, sendTap: tap, families: ['dev.jeeta'] },
  });

  const permit: FakePermit = { answer: { decision: 'allow' }, perTurn: new Map(), asked: [], hold: null };
  await conversationBus.handle('v2.conversation.q.send-permit', async (req) => {
    permit.asked.push(req.data.turnId);
    const hold = permit.hold;
    if (hold !== null) { permit.hold = null; await hold(); }
    const d = permit.perTurn.get(req.data.turnId) ?? permit.answer;
    if (d === 'timeout') await new Promise<never>(() => undefined);
    return ok(d as SendPermitDecision);
  });
  const setHalted = async (state: 'halted' | 'running' | 'unreadable'): Promise<void> => {
    const value = state === 'unreadable' ? '{}' : JSON.stringify({ halted: state === 'halted', at: clock.wallNowIso(), by: CONVERSATION, reason: null });
    await conversationBus.kvPut('v2-control', 'sendsHalted', value);
  };
  await setHalted('running');
  await authBus.kvPut('v2-control', 'metaRiskAccepted', RISK);

  const clients = {
    conversation: { bus: new BusCommandClient(conversationBus, { tenantId: DEFAULT_TENANT_ID, ids, clock, sleeper: clock }), actor: CONVERSATION },
    operator: { bus: new BusCommandClient(gatewayBus, { tenantId: DEFAULT_TENANT_ID, ids, clock, sleeper: clock }), actor: OPERATOR },
  };
  const call = <S extends RpcSubject>(side: 'conversation' | 'operator', subject: S, data: RpcRequest<S>, key: string | null): Promise<Result<RpcResponse<S>, AppError>> =>
    clients[side].bus.send(subject, data, { correlationId: ids.next(), causationId: null, actor: clients[side].actor, idempotencyKey: key });
  const settle = async (fakeMs: number): Promise<void> => {
    for (let t = 0; t < fakeMs; t += STEP_FAKE_MS) { await clock.advance(STEP_FAKE_MS); await realPause(STEP_REAL_MS); }
  };

  // the app's own shutdown closes the bus subscriptions, the job runner, the tickers and prisma (plan 05's close phase)
  const dispose = async (): Promise<void> => {
    if (app.shutdown.shuttingDown) return;
    const done = app.shutdown.shutdown('test end', 0);
    for (let i = 0; i < 2_000 && exits.length === 0; i++) await settle(STEP_FAKE_MS);
    await done;
  };

  await app.start();
  let business: AppAccountRecord;
  try {
    tracker.connect([{ serial: sim.serial, state: 'device', model: null }]);
    const core = app.messaging.core;
    let device = app.messaging.activeDevice();
    for (let i = 0; i < 200 && (device === null || !device.ready || (await core.devices.get(core.tenantId, device.id)) === null); i++) {
      await settle(STEP_FAKE_MS);
      device = app.messaging.activeDevice();
    }
    if (device === null || !device.ready) throw new Error('messaging rig: the simulated phone never became ready');
    const mode = await call('operator', 'v2.phone.cmd.set-mode', { target: { kind: 'device', deviceId: device.id, mode: 'AUTO' }, confirm: true, reason: null }, ids.next());
    if (!mode.ok) throw new Error(`messaging rig: set-mode ${mode.error.code}`);
    const added = await app.messaging.accounts.add({ packageName: 'com.whatsapp.w4b', identity: BUSINESS_NUMBER, displayName: 'Fixture business', androidUserId: 0, deviceSerial: sim.serial, pairWith: null });
    if (!added.ok) throw new Error(`messaging rig: account add ${added.error.code}`);
    await app.messaging.watch.versionTick();                      // reads the fixture app's 1.0.0 into validated_app_versions
    const seen = await core.versions.get(core.tenantId, 'com.whatsapp.w4b', 'BUSINESS', sim.versionName);
    if (seen === null) throw new Error('messaging rig: the version check saw no version');
    await core.uow.run((tx) => core.versions.validate(tx, core.tenantId, seen.id, { at: clock.wallNow(), by: OPERATOR.id, fixturesRef: null, note: 'messaging rig' }));
    business = (await core.accounts.get(core.tenantId, added.value.id)) as AppAccountRecord;
    await settle(2_000);                                          // the reader takes its first (empty) baseline
  } catch (e) {
    await dispose();
    throw e;
  }

  return {
    app, sim, clock, prisma, business, permit, setHalted, conversationBus,
    breakNextOpen: () => adb.breakNextOpen(),
    breakNextTapAfterTransmit: () => { tap.breakAfter = true; },
    deliveries: () => tap.deliveries,
    call, settle,
    envelopes: async (type) => (await prisma.$queryRawUnsafe<Array<{ envelope: { data: unknown } }>>(
      `SELECT "envelope" FROM "outbox" WHERE "type" = $1 ORDER BY "createdAt", "id"`, type)).map((r) => r.envelope.data),
    threadIds: async () => (await prisma.$queryRawUnsafe<Array<{ id: string }>>(`SELECT "id" FROM "threads" WHERE "appAccountId" = $1 ORDER BY "id"`, business.id)).map((r) => r.id),
    dispose,
  };
}
```

`v2/services/phone/test/support/phone-channel-harness.ts`:

```ts
// v2/services/phone/test/support/phone-channel-harness.ts — ChannelGatewayHarness (contracts §3.8, X6 of plan 01c) over
// the messaging rig: the gateway is the conversation's bus client of v2.phone.* (plan 07's PhoneChannelGateway twin).
import {
  CHANNEL_IMPLEMENTATIONS, ChannelInboundEnvelopeSchema, ChannelSendSettledSchema, sendAttemptKey, type ChannelAccountRef, type ChannelGateway,
  type ChannelHealth, type ChannelInboundEnvelope, type ChannelSendSettled, type SendPermitDecision,
} from '@jeeta/contracts';
import type { ChannelGatewayHarness, DeliveredMessage } from '@jeeta/test-kit';
import { CUSTOMER_NUMBER, UNREPRODUCIBLE, type MessagingAppRig } from './messaging-app-rig';

const IMPL = CHANNEL_IMPLEMENTATIONS['WHATSAPP/phone'];

function busGateway(rig: MessagingAppRig, account: ChannelAccountRef): ChannelGateway {
  return {
    kind: 'WHATSAPP', transport: 'phone',
    capabilities: () => IMPL.capabilities,
    send: (command) => rig.call('conversation', 'v2.phone.cmd.im-send', command, sendAttemptKey(command.turnId, command.attemptNo)),
    cancel: (turnId) => rig.call('conversation', 'v2.phone.cmd.cancel-send', { turnId }, `cancel:${turnId}`),
    sendStatus: (turnId) => rig.call('conversation', 'v2.phone.q.send-status', { turnId }, null),
    // From v2.phone.q.accounts (contracts §4.4): a halt is "send down", a logged-out app "receive down", no reading unknown.
    health: async (): Promise<ChannelHealth> => {
      const r = await rig.call('conversation', 'v2.phone.q.accounts', { includeRemoved: false }, null);
      const at = rig.clock.wallNowIso();
      const a = r.ok ? r.value.accounts.find((x) => x.id === account.id) : undefined;
      if (a === undefined) return { account, send: 'unknown', receive: 'unknown', detail: r.ok ? 'ACCOUNT_NOT_FOUND' : r.error.code, observedAt: at };
      return {
        account, observedAt: at, detail: a.halt?.reason ?? null,
        send: a.automationMode === 'HALTED' ? 'down' : a.automationMode === 'AUTO' ? 'up' : 'unknown',
        receive: a.loggedIn === null ? 'unknown' : a.loggedIn ? 'up' : 'down',
      };
    },
  };
}

export function phoneChannelHarness(rig: MessagingAppRig): ChannelGatewayHarness {
  const account: ChannelAccountRef = { id: rig.business.id, kind: 'WHATSAPP', transport: 'phone', role: 'BUSINESS' };
  let seen = 0;
  let counterparty = CUSTOMER_NUMBER;
  /** New inbound and echo envelopes since the last look, waiting up to `fakeMs` for at least one when `want`. */
  const fresh = async (want: boolean, fakeMs: number): Promise<ChannelInboundEnvelope[]> => {
    for (let waited = 0; ; waited += 500) {
      const all = [...await rig.envelopes('phone.im-inbound-observed'), ...await rig.envelopes('phone.im-echo-observed')];
      if (all.length > seen || !want || waited >= fakeMs) {
        const out = all.slice(seen).map((d) => ChannelInboundEnvelopeSchema.parse(d));
        seen = all.length;
        return out;
      }
      await rig.settle(500);
    }
  };
  const readThreads = async (): Promise<void> => {
    for (const threadId of await rig.threadIds()) {
      const r = await rig.call('operator', 'v2.phone.cmd.sync-thread', { appAccountId: account.id, threadId }, `sync:${threadId}:${rig.clock.monotonicMs()}`);
      if (!r.ok) throw new Error(`sync-thread ${r.error.code}`);
    }
  };
  const harness = {
    gateway: busGateway(rig, account), account, clock: rig.clock,
    injectInbound: async (text: string, opts?: { counterparty?: string }) => {
      counterparty = opts?.counterparty ?? CUSTOMER_NUMBER;
      rig.sim.contact(counterparty);
      rig.sim.customerWrites(counterparty, text);
      return fresh(true, 30_000);
    },
    injectExternalEcho: async (text: string, opts?: { counterparty?: string }) => {
      rig.sim.ownerWrites(opts?.counterparty ?? counterparty, text);
      await readThreads();
      return fresh(true, 90_000);
    },
    // a re-poll from scratch (the reader forgets what it posted) and a fresh screen read of every thread
    reobserve: async () => {
      rig.app.messaging.reader.resetBaseline(account.id);
      await readThreads();
      await rig.settle(20_000);
      return fresh(false, 0);
    },
    settledFor: async (turnId: string): Promise<ChannelSendSettled[]> => (await rig.envelopes('phone.im-send-settled'))
      .map((d) => ChannelSendSettledSchema.parse(d)).filter((s) => s.turnId === turnId),
    delivered: (): Promise<DeliveredMessage[]> => Promise.resolve(rig.deliveries().map((d) => ({
      text: d.text, externalMessageId: d.intentId === '' ? null : `obs:${d.intentId}`, gatewayRefId: d.intentId, headers: null,
    }))),
    breakNextSend: (at: 'before-transmit' | 'after-transmit') => { if (at === 'before-transmit') rig.breakNextOpen(); else rig.breakNextTapAfterTransmit(); },
    setPermit: (d: SendPermitDecision | 'timeout') => { rig.permit.answer = d; },
    setSendsHalted: (state: 'halted' | 'running' | 'unreadable') => { void rig.setHalted(state); },
    // the conversation's cancel path: cancel-send, and from then on the permit for that turn is deny{NOT_PENDING}
    cancel: async (turnId: string) => {
      rig.permit.perTurn.set(turnId, { decision: 'deny', code: 'NOT_PENDING' });
      const r = await rig.call('conversation', 'v2.phone.cmd.cancel-send', { turnId }, `cancel:${turnId}`);
      if (!r.ok) throw new Error(r.error.code);
    },
    // holds the fake conversation's answer to the next send-permit question: the last check before TAP_INTENDED
    holdBeforeTransmit: () => new Promise<{ release(): void }>((reached) => {
      let release!: () => void;
      const gate = new Promise<void>((r) => { release = r; });
      rig.permit.hold = async () => { reached({ release }); await gate; };
    }),
    unreproducibleSample: () => UNREPRODUCIBLE,
    dispose: () => rig.dispose(),
  };
  return harness;
}
```

`v2/services/phone/test/contracts/channel-gateway.contract.spec.ts`:

```ts
// v2/services/phone/test/contracts/channel-gateway.contract.spec.ts — the laws of contracts §4.5 against the REAL
// composed phone service (Postgres, outbox, job runner, tickers on a fake clock); only the device is simulated.
import { join } from 'node:path';
import { createTestSchema, describeChannelGatewayContract, requireDocker, startPostgres, type PgContainer } from '@jeeta/test-kit';
import { startMessagingAppRig } from '../support/messaging-app-rig';
import { phoneChannelHarness } from '../support/phone-channel-harness';

let pg: PgContainer;
beforeAll(async () => { await requireDocker(); pg = await startPostgres(); }, 120_000);
afterAll(async () => { await pg?.stop(); });

describeChannelGatewayContract('phone (WHATSAPP/phone, fixture app)', async () => {
  const schema = await createTestSchema(pg, { service: 'phone', serviceDir: join(__dirname, '..', '..') });
  const rig = await startMessagingAppRig({ databaseUrl: schema.runtimeUrl, schema: schema.schema });
  const h = phoneChannelHarness(rig);
  return { ...h, dispose: async () => { await h.dispose(); await schema.drop(); } };
});
```

- [ ] **Step 2: Run it and see it fail**

First prove the laws catch a phone that ignores the fence: in
`v2/services/phone/src/application/flows/flow-runner.ts` make the method `permit(r)` return `ok(undefined)` as its first
statement, then run from `v2/`:
`pnpm --filter @jeeta/phone exec jest --config jest.contract.config.cjs --runInBand test/contracts/channel-gateway.contract.spec.ts`
Expected: FAIL in L8 ("a message reached the counterparty, want 0" / `want FAILED{retriable:false, PAUSED}`), L9 and
L10. Restore the method (`git checkout v2/services/phone/src/application/flows/flow-runner.ts`).

- [ ] **Step 3: Implement**

Nothing beyond the rig and the harness: Tasks 13–37 already obey the laws. A failing law is fixed in the use case or the
flow step it names, never in the harness.

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`:
`pnpm --filter @jeeta/phone exec jest --config jest.contract.config.cjs --runInBand test/contracts/channel-gateway.contract.spec.ts`
Expected: PASS — `Tests: 14 passed, 14 total` (L1–L14, one fresh composed service and schema per law).

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/test/support/messaging-app-rig.ts v2/services/phone/test/support/phone-channel-harness.ts \
  v2/services/phone/test/contracts/channel-gateway.contract.spec.ts \
  && git commit -m "test(v2-phone): the channel-gateway laws against the composed phone service"
```

### Task 40: The component test — the plan's goal end to end

**Files:**
- Test: `v2/services/phone/test/component/phone-messaging.component.spec.ts`

**Interfaces:**
- Consumes: Task 39 — `startMessagingAppRig`, `MessagingAppRig`, `CUSTOMER_NUMBER`; plan 01c — `startPostgres`, `createTestSchema`, `requireDocker`; `makeEvent`, `sendAttemptKey`, `ChannelInboundEnvelopeSchema`, `ChannelSendStatusSchema`, `DEFAULT_TENANT_ID` (`@jeeta/contracts`).
- Produces: nothing new; the proof that the composed service forwards each customer message once, survives a re-poll and a re-read, sends a reply once with its evidence and journal, takes the conversation's acknowledgement and erasure, and reports its checks on the heartbeat.

Spec §7.5 "Gelen mesaj", "Gözlem defteri", "Gönderim akışı", "Kanıt", §10.4 (erasure with the watermark tombstone), §9.2
(the heartbeat), §6.3 (the source-ledger reconciler sees the acknowledgement); Review Focus 2. One composed service per
case on a fresh schema; the device world is `DeviceSim`; every timer runs on the rig's fake clock.

- [ ] **Step 1: Write the test**

`v2/services/phone/test/component/phone-messaging.component.spec.ts`:

```ts
// v2/services/phone/test/component/phone-messaging.component.spec.ts — Review Focus 2 end to end: the composed phone
// service (real Postgres, outbox, job runner, consumer, tickers on a fake clock), only the phone simulated.
import { join } from 'node:path';
import {
  ChannelInboundEnvelopeSchema, ChannelSendStatusSchema, DEFAULT_TENANT_ID, makeEvent, sendAttemptKey,
  type ChannelInboundEnvelope, type ChannelSendCommand, type ChannelSendStatus, type EventType,
} from '@jeeta/contracts';
import { UuidV7Generator } from '@jeeta/kernel';
import { createTestSchema, requireDocker, startPostgres, type PgContainer } from '@jeeta/test-kit';
import { CUSTOMER_NUMBER, startMessagingAppRig, type MessagingAppRig } from '../support/messaging-app-rig';

let pg: PgContainer;
beforeAll(async () => { await requireDocker(); pg = await startPostgres(); }, 120_000);
afterAll(async () => { await pg?.stop(); });

async function withRig(fn: (rig: MessagingAppRig, ids: UuidV7Generator) => Promise<void>): Promise<void> {
  const schema = await createTestSchema(pg, { service: 'phone', serviceDir: join(__dirname, '..', '..') });
  const rig = await startMessagingAppRig({ databaseUrl: schema.runtimeUrl, schema: schema.schema });
  try { await fn(rig, new UuidV7Generator(rig.clock)); } finally { await rig.dispose(); await schema.drop(); }
}
async function inbound(rig: MessagingAppRig, count: number): Promise<ChannelInboundEnvelope[]> {
  for (let waited = 0; waited <= 30_000; waited += 500) {
    const all = (await rig.envelopes('phone.im-inbound-observed')).map((d) => ChannelInboundEnvelopeSchema.parse(d));
    if (all.length >= count) return all;
    await rig.settle(500);
  }
  throw new Error(`fewer than ${count} inbound envelopes after 30 s of fake time`);
}
async function reply(rig: MessagingAppRig, ids: UuidV7Generator, env: ChannelInboundEnvelope, text: string): Promise<ChannelSendStatus> {
  const command: ChannelSendCommand = {
    account: env.account, conversationId: ids.next(), turnId: ids.next(), attemptNo: 1, author: 'AI', policyException: null,
    recipient: env.counterparty, text, replyToExternalMessageId: env.externalMessageId,
    notAfter: new Date(rig.clock.wallNow().getTime() + 300_000).toISOString(), probe: null,
  };
  const accepted = await rig.call('conversation', 'v2.phone.cmd.im-send', command, sendAttemptKey(command.turnId, 1));
  if (!accepted.ok) throw new Error(accepted.error.code);
  for (let waited = 0; waited <= 60_000; waited += 250) {
    const s = await rig.call('conversation', 'v2.phone.q.send-status', { turnId: command.turnId }, null);
    if (s.ok && s.value.found && s.value.status?.phase === 'SETTLED') return ChannelSendStatusSchema.parse(s.value.status);
    await rig.settle(250);
  }
  throw new Error('the reply never settled');
}
async function publish<T extends EventType>(rig: MessagingAppRig, ids: UuidV7Generator, type: T, data: Parameters<typeof makeEvent<T>>[1]): Promise<void> {
  await rig.conversationBus.publishEvent(makeEvent(type, data, {
    id: ids.next(), occurredAt: rig.clock.wallNowIso(), tenantId: DEFAULT_TENANT_ID, correlationId: ids.next(), causationId: null,
    actor: { kind: 'service', id: 'conversation' },
  }));
  await rig.settle(3_000);
}
const rows = <T>(rig: MessagingAppRig, sql: string, ...v: unknown[]): Promise<T[]> => rig.prisma.$queryRawUnsafe<T[]>(sql, ...v);

describe('phone messaging core (plan 11 goal, Review Focus 2)', () => {
  it('forwards a customer message once; a re-poll and a re-read forward nothing; the reply goes out once with evidence', async () => {
    await withRig(async (rig, ids) => {
      rig.sim.contact(CUSTOMER_NUMBER, 'Kaya');
      rig.sim.customerWrites(CUSTOMER_NUMBER, 'Merhaba, siparişim nerede?');
      const [env] = await inbound(rig, 1);
      expect(env).toMatchObject({ direction: 'INBOUND', text: 'Merhaba, siparişim nerede?', counterparty: { kind: 'PHONE_E164', value: CUSTOMER_NUMBER }, channelMode: 'AUTO' });

      rig.app.messaging.reader.resetBaseline(rig.business.id);       // the reader forgets what it posted
      for (const threadId of await rig.threadIds()) {
        expect((await rig.call('operator', 'v2.phone.cmd.sync-thread', { appAccountId: rig.business.id, threadId }, ids.next())).ok).toBe(true);
      }
      await rig.settle(20_000);
      expect(await rig.envelopes('phone.im-inbound-observed')).toHaveLength(1);

      const settled = await reply(rig, ids, env as ChannelInboundEnvelope, 'Siparişiniz yolda 🚚');
      expect(settled.outcome).toMatchObject({ status: 'SENT' });
      expect(rig.deliveries().map((d) => [d.number, d.text])).toEqual([[CUSTOMER_NUMBER, 'Siparişiniz yolda 🚚']]);
      expect(await rig.envelopes('phone.im-send-settled')).toHaveLength(1);
      await rig.settle(5_000);                                         // evidence, the final read and the home screen follow the settlement
      const intentId = settled.ledgerRef?.id ?? '';
      const steps = (await rows<{ step: string }>(rig, `SELECT "step" FROM "action_journal" WHERE "intentId" = $1 ORDER BY "seq"`, intentId)).map((r) => r.step);
      const order = ['PERMIT', 'TAP_INTENDED', 'TAP_DONE', 'VERIFY_BUBBLE', 'CAPTURE_EVIDENCE', 'LEASE_RELEASED'].map((s) => steps.indexOf(s));
      expect(order.every((i, k) => i >= 0 && (k === 0 || i > (order[k - 1] ?? -1)))).toBe(true);
      expect((await rows<{ kind: string }>(rig, `SELECT "kind" FROM "evidence" WHERE "intentId" = $1`, intentId)).map((r) => r.kind)).toContain('SCREENSHOT');
      await rig.settle(20_000);                                        // our own bubble, read again, is never an echo
      expect(await rig.envelopes('phone.im-echo-observed')).toHaveLength(0);
    });
  }, 180_000);

  it('two identical messages in one minute are two turns; the conversation\'s acknowledgement marks both INGESTED', async () => {
    await withRig(async (rig, ids) => {
      rig.sim.contact(CUSTOMER_NUMBER);
      rig.sim.customerWrites(CUSTOMER_NUMBER, 'Merhaba');
      rig.sim.customerWrites(CUSTOMER_NUMBER, 'Merhaba');
      const envs = await inbound(rig, 2);
      expect(new Set(envs.map((e) => e.externalMessageId)).size).toBe(2);
      for (const e of envs) {
        await publish(rig, ids, 'conversation.turn-ingested', {
          channelAccountId: rig.business.id, ledgerRef: e.ledgerRef, externalMessageId: e.externalMessageId,
          turnId: ids.next(), conversationId: ids.next(), contactId: ids.next(), duplicate: false,
        });
      }
      const states = await rows<{ state: string }>(rig, `SELECT "state" FROM "observed_messages" WHERE "id" = ANY($1::text[])`, envs.map((e) => e.ledgerRef.id));
      expect(states.map((s) => s.state)).toEqual(['INGESTED', 'INGESTED']);
    });
  }, 180_000);

  it('an erased contact is gone and its old messages never come back; a later message is a new turn', async () => {
    await withRig(async (rig, ids) => {
      rig.sim.contact(CUSTOMER_NUMBER);
      rig.sim.customerWrites(CUSTOMER_NUMBER, 'Eski mesaj');
      const [env] = await inbound(rig, 1);
      const e = env as ChannelInboundEnvelope;
      const contactId = ids.next();
      await publish(rig, ids, 'conversation.turn-ingested', {                // the conversation names the contact first
        channelAccountId: rig.business.id, ledgerRef: e.ledgerRef, externalMessageId: e.externalMessageId,
        turnId: ids.next(), conversationId: ids.next(), contactId, duplicate: false,
      });
      await publish(rig, ids, 'conversation.contact-erased', {
        erasureId: ids.next(), contactId, channelAccountId: rig.business.id, channel: 'WHATSAPP', mergedContactIds: [], conversationIds: [],
        inboundLedgerRefs: [e.ledgerRef], requestedAt: rig.clock.wallNowIso(), reapplied: false,
      });
      expect(await rig.threadIds()).toEqual([]);
      expect(await rig.envelopes('phone.erasure-completed')).toHaveLength(1);

      rig.app.messaging.reader.resetBaseline(rig.business.id);       // the old notification is still on the phone
      expect((await rig.call('operator', 'v2.phone.cmd.sync-thread', { appAccountId: rig.business.id, threadId: null }, ids.next())).ok).toBe(true);
      await rig.settle(20_000);
      expect(await rig.envelopes('phone.im-inbound-observed')).toHaveLength(1);

      await rig.settle(61_000);                                        // past the tombstone's minute
      rig.sim.customerWrites(CUSTOMER_NUMBER, 'Yeni mesaj');
      const later = await inbound(rig, 2);
      expect(later.map((e) => e.text)).toEqual(['Eski mesaj', 'Yeni mesaj']);
    });
  }, 180_000);

  it('reports the messaging checks of the device and the account on the 1 s heartbeat, all up', async () => {
    await withRig(async (rig) => {
      await rig.settle(61_000);                                        // the account checks are refreshed every minute
      const checks = rig.app.registry.evaluateAll();
      const state = (name: string): string | undefined => checks.find((c) => c.name === name)?.state;
      const device = rig.app.messaging.activeDevice()?.id ?? '';
      const account = rig.business.id;
      for (const name of ['phone.intents', 'phone.inbound-forward', 'phone.evidence-store', `phone.ui-automation:${device}`, `phone.notif-poll:${device}`,
        `phone.lease:${device}`, `phone.security-dialog:${device}`, `phone.app:${account}`, `phone.app-version:${account}`, `phone.unknown-dialog:${account}`,
        `phone.probe-marker:${account}`, `phone.channel:${account}`]) {
        expect([name, state(name)]).toEqual([name, 'up']);
      }
    });
  }, 180_000);
});
```

- [ ] **Step 2: Run it and see it fail**

Prove the test can fail: in `v2/services/phone/src/application/observations/ingest-observations.ts`, method `erased`,
replace the line `      return at !== null && at <= tomb.createdAt.getTime();` with `      return false;` (an erased
thread's notifications are no longer suppressed), then run from `v2/`:
`pnpm --filter @jeeta/phone exec jest --config jest.contract.config.cjs --runInBand test/component/phone-messaging`
Expected: FAIL in "an erased contact …" (`expected length: 1, received length: 2`). Restore the line.

- [ ] **Step 3: Implement**

Nothing: Tasks 13–39 make it pass. A failure is fixed where the case points, never in the rig.

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.contract.config.cjs --runInBand test/component/phone-messaging`
Expected: PASS — `Tests: 4 passed, 4 total`.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/test/component/phone-messaging.component.spec.ts \
  && git commit -m "test(v2-phone): the messaging core end to end on Postgres with the simulated phone"
```

