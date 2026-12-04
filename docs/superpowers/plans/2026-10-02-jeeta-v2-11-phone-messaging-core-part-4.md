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

### Task 41: The emulator lane — the fixture app, both UI drivers, the notification source and the quoting law on Android

**Files:**
- Create: `v2/services/phone/test/fixture-app/AndroidManifest.xml`, `v2/services/phone/test/fixture-app/res/values/ids.xml`, `v2/services/phone/test/fixture-app/src/dev/jeeta/fixturechat/{Store,MainActivity,Notifications,InjectReceiver}.java`, `v2/services/phone/test/fixture-app/build.sh`
- Create: `v2/services/phone/test/emulator/support/emulator.ts`, `v2/services/phone/test/emulator/run-lane.sh`
- Modify: `.github/workflows/v2-ci.yml` (plan 05's job `emulator`, replaced whole below; plan 01c's workflow), `v2/services/phone/jest.emulator.config.cjs`, `v2/services/phone/jest.contract.config.cjs` (plan 05)
- Test: `v2/services/phone/test/emulator/ui-drivers.emulator.spec.ts`, `v2/services/phone/test/emulator/notification-source.emulator.spec.ts`, `v2/services/phone/test/contracts/adb-quoting.contract.spec.ts`

**Interfaces:**
- Consumes: plan 05 — `AdbCliAdapter`, `NodeProcessRunner`, `AM_START_OK_MARKER`, the job `emulator` of `.github/workflows/v2-ci.yml` (its change-detection step `id: phone` with output `changed`, its pinned adb in `PINNED_ADB`), `deploy/host/phone/appium/{package.json,package-lock.json}`; plan 01c — `.github/actions/v2-setup` and the architecture lane's `checkCiWorkflows` (every job of `v2-ci.yml` starts with `actions/checkout@v5` then `./.github/actions/v2-setup`); plan 10 — `release.needs` lists `emulator` (D311, D321); Tasks 13, 15–17, 19 — `DeviceLease`, `AppiumUiDriver`, `appiumConnector`, `RawAdbUiDriver`, `ADB_KEYBOARD_IME`, `BROADCAST_MARKER`, `ANY_OUTPUT`, `DumpsysNotificationSource`, `SendTap`, `createFlowIo`, `fixtureFlow`, `FIXTURE_PKG`, `FIXTURE_DATA`.
- Produces: the fixture app `dev.jeeta.fixturechat` 1.0.0 (deep links `jeetafixture://chat?phone=<digits>[&text=<url-encoded>]`, `jeetafixture://chats`; explicit broadcasts to `dev.jeeta.fixturechat/.InjectReceiver`: `dev.jeeta.fixturechat.INBOUND` / `.OWNER` with `--es from <+E.164> --es text <text> [--es title <name>] [--ez group true]`, `.RESTRICT`); `test/emulator/support/emulator.ts` exports `SERIAL`, `APPIUM_URL`, `APPIUM_SYSTEM_PORT`, `adb`, `clock` (a `SystemClock`), `lease`, `CUSTOMER`, `grant(holder)`, `exec(args, guard, marker?)`, `launchFixture(guard)`, `home(guard)`, `customerWrites(guard, from, text)`, `ownerWrites(guard, from, text)`, `useAdbKeyboard(guard)`, `resetIme(guard)`, `stopUiAutomator2(guard)`, `waitFor(check, what)`, `releaseAll()` (plan 12 Task 23's `test/device/support/device.ts` re-exports `APPIUM_SYSTEM_PORT`, `APPIUM_URL`, `SERIAL`, `adb`, `clock`, `exec`, `grant`, `releaseAll`, `resetIme`, `stopUiAutomator2` and `waitFor`; plan 14 imports `adb`, `exec`, `grant`, `releaseAll`, `SERIAL`; keep these names and signatures).

Spec §13.1 layer 3 (emulator lane, required when the phone service changes; fails, never skips), §7.5 "Sürücüler"
(Appium primary, raw adb + ADBKeyboard fallback), "adb çağrıları" (no quoting of ours; adb escapes), §10.6 (the fixture
app is ours: no Meta app, no real account, no real number ever runs on the emulator); contracts §6.5(e) quoting law —
its test lives at the path contracts names, `test/contracts/adb-quoting.contract.spec.ts`, and runs in the emulator
lane (C11-17); C11-11 as merged (D321: the lane is the job `emulator` of `v2-ci.yml`, so `release` can need it). The
fixture app renders exactly the resource ids, content descriptions and notification shape
that `DeviceSim` simulates and `fixtureFlow` parses (Task 19), so every unit, contract and component proof above
transfers to a real Android `uiautomator`, a real Appium session and a real `dumpsys notification`.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/test/emulator/support/emulator.ts`:

```ts
// v2/services/phone/test/emulator/support/emulator.ts — what the emulator lane's suites share: the pinned adb, one
// device lease, the fixture app's deep links and broadcasts. Fails (never skips) without the lane's variables (§13.1).
import { RealScheduler, SystemClock } from '@jeeta/kernel';
import type { LeaseGuard, LeaseHolder } from '@jeeta/contracts';
import { AdbCliAdapter } from '../../../src/adapters/outbound/adb/adb-cli.adapter';
import { NodeProcessRunner } from '../../../src/adapters/outbound/adb/process-runner';
import { ADB_KEYBOARD_IME, ANY_OUTPUT, BROADCAST_MARKER } from '../../../src/adapters/outbound/adb/raw-adb-ui-driver.adapter';
import { DeviceLease, type LeaseGrant } from '../../../src/application/lease/device-lease';
import { AM_START_OK_MARKER } from '../../../src/domain/device/markers';
import { FIXTURE_PKG } from '../../support/fixture-flow';

const need = (name: string): string => {
  const v = process.env[name];
  if (v === undefined || v === '') throw new Error(`emulator lane: ${name} must be set (spec §13.1: fail, never skip)`);
  return v;
};
export const SERIAL = need('PHONE_TEST_SERIAL');
export const APPIUM_URL = need('PHONE_TEST_APPIUM_URL');
export const APPIUM_SYSTEM_PORT = 8200;
export const adb = new AdbCliAdapter({
  adbBin: need('PHONE_TEST_ADB_BIN'), serverSocket: `tcp:localhost:${process.env['PHONE_TEST_ADB_PORT'] ?? '5037'}`, runner: new NodeProcessRunner(),
});
export const clock = new SystemClock();
export const lease = new DeviceLease({ clock, scheduler: new RealScheduler(), bootId: 'emulator' });
export const CUSTOMER = '+905000000001';
const RECEIVER = `${FIXTURE_PKG}/.InjectReceiver`;
const UIA2_PACKAGES = ['io.appium.uiautomator2.server', 'io.appium.uiautomator2.server.test'];

const granted: LeaseGrant[] = [];
export function grant(holder: LeaseHolder): LeaseGrant {
  const g = lease.tryAcquire({ holder });
  if (g === null) throw new Error(`emulator lane: the lease is held (${lease.current()?.holder ?? 'unknown'})`);
  granted.push(g);
  return g;
}
/** After a failed case: every grant of the lane released (release is idempotent), so the next case can start. */
export function releaseAll(): void { for (const g of granted.splice(0)) g.release(); }

export async function exec(args: string[], guard: LeaseGuard | null, marker: string | RegExp | null = ANY_OUTPUT): Promise<string> {
  const r = await adb.execOut({ serial: SERIAL, args, timeoutMs: 20_000, successMarker: marker }, guard);
  if (!r.ok) throw new Error(`${args.join(' ')}: ${r.code} ${r.message}`);
  return r.text;
}

export async function launchFixture(guard: LeaseGuard): Promise<void> {
  await exec(['am', 'start', '-W', '-n', `${FIXTURE_PKG}/.MainActivity`], guard, AM_START_OK_MARKER);
}
export const home = async (guard: LeaseGuard): Promise<void> => { await exec(['input', 'keyevent', 'KEYCODE_HOME'], guard); };

const inject = (action: 'INBOUND' | 'OWNER', from: string, text: string) =>
  ['am', 'broadcast', '-n', RECEIVER, '-a', `${FIXTURE_PKG}.${action}`, '--es', 'from', from, '--es', 'text', text];
/** A customer writes (the app adds the bubble and posts a MessagingStyle notification unless that chat is open). */
export async function customerWrites(guard: LeaseGuard, from: string, text: string): Promise<void> {
  await exec(inject('INBOUND', from, text), guard, BROADCAST_MARKER);
}
/** The business owner writes from the phone, outside v2. */
export async function ownerWrites(guard: LeaseGuard, from: string, text: string): Promise<void> {
  await exec(inject('OWNER', from, text), guard, BROADCAST_MARKER);
}

export async function useAdbKeyboard(guard: LeaseGuard): Promise<void> {
  await exec(['ime', 'enable', ADB_KEYBOARD_IME], guard);
  await exec(['ime', 'set', ADB_KEYBOARD_IME], guard);
}
export const resetIme = async (guard: LeaseGuard): Promise<void> => { await exec(['ime', 'reset'], guard); };
/** What killing Appium mid-flow does to the phone: the uiautomator2 server dies (experiment 8, Task 42). */
export async function stopUiAutomator2(guard: LeaseGuard): Promise<void> {
  for (const pkg of UIA2_PACKAGES) {
    const r = await adb.forceStop(SERIAL, pkg, guard);
    if (!r.ok) throw new Error(`force-stop ${pkg}: ${r.code}`);
  }
}

export async function waitFor<T>(check: () => Promise<T | null>, what: string, timeoutMs = 15_000): Promise<T> {
  const end = Date.now() + timeoutMs;
  for (;;) {
    const v = await check();
    if (v !== null) return v;
    if (Date.now() > end) throw new Error(`emulator lane: ${what} did not happen within ${timeoutMs} ms`);
    await new Promise((r) => setTimeout(r, 300));
  }
}
```

`v2/services/phone/test/emulator/ui-drivers.emulator.spec.ts`:

```ts
// v2/services/phone/test/emulator/ui-drivers.emulator.spec.ts — both UiDriver adapters against the fixture app on a
// real Android (spec §7.5 "Sürücüler"; C11-11): find, exact text, read back, the one Send tap, a stale guard refused.
import type { UiDriver } from '@jeeta/contracts';
import { RawAdbUiDriver } from '../../src/adapters/outbound/adb/raw-adb-ui-driver.adapter';
import { AppiumUiDriver, appiumConnector } from '../../src/adapters/outbound/appium/appium-ui-driver.adapter';
import { SendTap } from '../../src/adapters/outbound/apps/send-tap';
import { createFlowIo } from '../../src/application/flows/flow-io';
import { FIXTURE_PKG, fixtureFlow, fixtureRid } from '../support/fixture-flow';
import {
  APPIUM_SYSTEM_PORT, APPIUM_URL, CUSTOMER, SERIAL, adb, customerWrites, grant, home, launchFixture, resetIme, stopUiAutomator2, useAdbKeyboard, waitFor,
} from './support/emulator';

const TEXT = 'Siparişiniz yola çıktı, İzmir şubesinden 🚚 — teşekkürler!';
const flow = fixtureFlow();
const COMPOSE = [{ strategy: 'resource-id' as const, value: fixtureRid('compose') }];

function driverSuite(name: string, make: () => UiDriver, before: () => Promise<void>, after: () => Promise<void>): void {
  describe(`${name} UiDriver on the fixture app`, () => {
    const driver = make();
    beforeAll(async () => { await before(); expect(await driver.ensureSession(SERIAL)).toMatchObject({ ok: true }); }, 120_000);
    afterAll(async () => { await driver.endSession(); await after(); }, 60_000);

    it('opens a chat, sets an exact text, reads it back, and one Send tap posts exactly one bubble', async () => {
      const g = grant('REPLY');
      try {
        await launchFixture(g);
        await customerWrites(g, CUSTOMER, 'Merhaba');
        const io = createFlowIo({ serial: SERIAL, guard: g, adb, ui: () => driver, stepTimeoutMs: 10_000, callTimeoutMs: 20_000 });
        expect((await io.openUrl(`jeetafixture://chat?phone=${CUSTOMER.slice(1)}`, FIXTURE_PKG)).ok).toBe(true);
        const compose = await driver.find(COMPOSE, { timeoutMs: 10_000 });
        if (!compose.ok) throw new Error(compose.error.code);
        expect(await driver.setText(compose.value, TEXT, g)).toMatchObject({ ok: true });
        expect(await driver.readText(compose.value)).toEqual({ ok: true, value: TEXT });
        const before = (flow.parseThread(await source(driver))?.bubbles ?? []).filter((b) => b.direction === 'OUTBOUND' && b.text === TEXT).length;
        expect(await new SendTap().tapSend({ targetPackage: FIXTURE_PKG, ui: driver, guard: g, timeoutMs: 10_000 })).toMatchObject({ ok: true });
        await waitFor(async () => {
          const q = flow.parseThread(await source(driver));
          return (q?.bubbles ?? []).filter((b) => b.direction === 'OUTBOUND' && b.text === TEXT).length === before + 1 ? true : null;
        }, 'the sent bubble');
        expect(flow.parseThread(await source(driver))?.composeText).toBe('');
        await home(g);
      } finally {
        g.release();
      }
      expect(await driver.setText({ backend: driver.backend, handle: 'x', bounds: { x: 0, y: 0, w: 1, h: 1 } }, 'x', g)).toMatchObject({ ok: false, error: { code: 'LEASE_STALE' } });
    }, 120_000);

    it('reads the chat list rows the flow opens threads from', async () => {
      const g = grant('RECONCILE');
      try {
        const io = createFlowIo({ serial: SERIAL, guard: g, adb, ui: () => driver, stepTimeoutMs: 10_000, callTimeoutMs: 20_000 });
        expect((await flow.openChatList(io)).ok).toBe(true);
        const rows = flow.parseChatList(await source(driver));
        expect(rows?.find((r) => r.conversationKey === `th-${CUSTOMER.slice(1)}`)).toMatchObject({ title: CUSTOMER, isGroup: false });
        await home(g);
      } finally {
        g.release();
      }
    }, 60_000);
  });
}

async function source(driver: UiDriver): Promise<string> {
  const s = await driver.pageSource();
  if (!s.ok) throw new Error(`pageSource: ${s.error.code}`);
  return s.value;
}

driverSuite('Appium (uiautomator2)', () => new AppiumUiDriver(appiumConnector({ url: APPIUM_URL, systemPort: APPIUM_SYSTEM_PORT }), 10_000),
  () => Promise.resolve(), async () => { const g = grant('RECOVERY'); try { await stopUiAutomator2(g); } finally { g.release(); } });
driverSuite('raw adb (uiautomator dump + ADBKeyboard)', () => new RawAdbUiDriver({ adb, dumpTimeoutMs: 20_000, callTimeoutMs: 20_000 }),
  async () => { const g = grant('RECOVERY'); try { await stopUiAutomator2(g); await useAdbKeyboard(g); } finally { g.release(); } },
  async () => { const g = grant('RECOVERY'); try { await resetIme(g); } finally { g.release(); } });
```

`v2/services/phone/test/emulator/notification-source.emulator.spec.ts`:

```ts
// v2/services/phone/test/emulator/notification-source.emulator.spec.ts — the notification line on a real Android
// (spec §7.5 "Gelen mesaj"): the fixture app's MessagingStyle notification, read by the dumpsys source outside the lease,
// keyed by its shortcut and routed by (package, user).
import { DumpsysNotificationSource } from '../../src/adapters/outbound/adb/dumpsys-notification-source.adapter';
import { FIXTURE_PKG, fixtureFlow } from '../support/fixture-flow';
import { SERIAL, adb, clock, customerWrites, grant, home, launchFixture, waitFor } from './support/emulator';

const FROM = '+905000000002';
const TEXTS = ['Merhaba', 'Merhaba, siparişim nerede? İzmir’den yazıyorum 😀'];

it('a customer message is read verbatim from the notification dump, keyed by the shortcut, without the lease', async () => {
  const g = grant('PROBE');
  try {
    await launchFixture(g);
    await home(g);                                                   // the chat is not open: the app posts a notification
    for (const t of TEXTS) await customerWrites(g, FROM, t);
  } finally {
    g.release();
  }
  const source = new DumpsysNotificationSource({ adb, clock });
  const record = await waitFor(async () => {
    const r = await source.poll(SERIAL, ['dev.jeeta'], 10_000);
    if (!r.ok) throw new Error(`poll: ${r.code} ${r.message}`);
    const rec = r.records.find((x) => x.shortcutId === `th-${FROM.slice(1)}`);
    return rec !== undefined && rec.messages.length === TEXTS.length ? rec : null;
  }, 'the notification with both messages');
  expect(record).toMatchObject({ packageName: FIXTURE_PKG, userId: 0, channelId: 'msgs', isGroupConversation: false, title: FROM });
  expect(record.messages.map((m) => m.text)).toEqual(TEXTS);
  expect(fixtureFlow().threadKeyOf(record)).toMatchObject({ conversationKey: `th-${FROM.slice(1)}`, identity: { kind: 'PHONE_E164', value: FROM }, isGroup: false });
}, 60_000);
```

`v2/services/phone/test/contracts/adb-quoting.contract.spec.ts`:

```ts
// v2/services/phone/test/contracts/adb-quoting.contract.spec.ts — contracts §6.5(e) quoting law, on the emulator lane
// (C11-17: jest.emulator.config.cjs runs it, the contract lane leaves it out): the text passes through every
// text-carrying command the drivers use and reads back byte-identical from the fixture app's compose field.
import { RawAdbUiDriver } from '../../src/adapters/outbound/adb/raw-adb-ui-driver.adapter';
import { createFlowIo } from '../../src/application/flows/flow-io';
import { FIXTURE_PKG, fixtureFlow, fixtureRid } from '../support/fixture-flow';
import { CUSTOMER, SERIAL, adb, customerWrites, grant, home, launchFixture, resetIme, stopUiAutomator2, useAdbKeyboard } from '../emulator/support/emulator';

const TEXT = "a;b 'c' $(id) & \"d\" \\e\nf ğüşıöçİ 😀 `uname` | > /x * $HOME %s";
const raw = new RawAdbUiDriver({ adb, dumpTimeoutMs: 20_000, callTimeoutMs: 20_000 });
const flow = fixtureFlow();
const COMPOSE = [{ strategy: 'resource-id' as const, value: fixtureRid('compose') }];

beforeAll(async () => {
  const g = grant('RECOVERY');
  try { await stopUiAutomator2(g); await launchFixture(g); await customerWrites(g, CUSTOMER, 'Merhaba'); } finally { g.release(); }
  expect(await raw.ensureSession(SERIAL)).toMatchObject({ ok: true });
}, 60_000);

it('am start -W … -d <URL with the URL-encoded text> pre-fills the compose field byte-identical', async () => {
  const g = grant('REPLY');
  try {
    const io = createFlowIo({ serial: SERIAL, guard: g, adb, ui: () => raw, stepTimeoutMs: 10_000, callTimeoutMs: 20_000 });
    expect((await flow.openForReply(io, { recipient: { kind: 'PHONE_E164', value: CUSTOMER }, text: TEXT, conversationKey: `th-${CUSTOMER.slice(1)}` })).ok).toBe(true);
    const page = await raw.pageSource();
    expect(page.ok && flow.parseThread(page.value)?.composeText).toBe(TEXT);
    await home(g);
  } finally {
    g.release();
  }
}, 60_000);

it('am broadcast -a ADB_INPUT_B64 --es msg <base64> types it byte-identical', async () => {
  const g = grant('REPLY');
  try {
    await useAdbKeyboard(g);
    const io = createFlowIo({ serial: SERIAL, guard: g, adb, ui: () => raw, stepTimeoutMs: 10_000, callTimeoutMs: 20_000 });
    expect((await io.openUrl(`jeetafixture://chat?phone=${CUSTOMER.slice(1)}`, FIXTURE_PKG)).ok).toBe(true);
    const compose = await raw.find(COMPOSE, { timeoutMs: 10_000 });
    if (!compose.ok) throw new Error(compose.error.code);
    expect(await raw.setText(compose.value, TEXT, g)).toMatchObject({ ok: true });
    expect(await raw.readText(compose.value)).toEqual({ ok: true, value: TEXT });
    expect(await raw.setText(compose.value, '', g)).toMatchObject({ ok: true });
    await home(g);
  } finally {
    await resetIme(g);
    g.release();
  }
}, 60_000);
```

- [ ] **Step 2: Run them and see them fail**

With an Android 14 emulator booted and the pinned adb on port 5037 (plan 05 Task 26's local recipe), run from `v2/`:
`PHONE_TEST_ADB_BIN="$PINNED_ADB" PHONE_TEST_SERIAL=emulator-5554 PHONE_TEST_APPIUM_URL=http://127.0.0.1:4723 pnpm --filter @jeeta/phone test:emulator`
Expected: FAIL — the jest emulator config does not match `adb-quoting.contract.spec.ts` yet, and every new suite fails
in `launchFixture` with `am start -W -n dev.jeeta.fixturechat/.MainActivity: MARKER_MISSING` (the app is not installed).

- [ ] **Step 3: Implement**

`v2/services/phone/test/fixture-app/AndroidManifest.xml`:

```xml
<?xml version="1.0" encoding="utf-8"?>
<!-- v2/services/phone/test/fixture-app/AndroidManifest.xml — the fixture messaging app of the emulator lane (C11-11).
     Ours, synthetic, never installed on the owner's phone (spec §10.6). -->
<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="dev.jeeta.fixturechat">
  <uses-permission android:name="android.permission.POST_NOTIFICATIONS" />
  <application android:label="Fixture Chat" android:allowBackup="false">
    <activity android:name=".MainActivity" android:exported="true" android:launchMode="singleTask">
      <intent-filter>
        <action android:name="android.intent.action.MAIN" />
        <category android:name="android.intent.category.LAUNCHER" />
      </intent-filter>
      <intent-filter>
        <action android:name="android.intent.action.VIEW" />
        <category android:name="android.intent.category.DEFAULT" />
        <category android:name="android.intent.category.BROWSABLE" />
        <data android:scheme="jeetafixture" />
      </intent-filter>
    </activity>
    <receiver android:name=".InjectReceiver" android:exported="true" />
  </application>
</manifest>
```

`v2/services/phone/test/fixture-app/res/values/ids.xml`:

```xml
<?xml version="1.0" encoding="utf-8"?>
<!-- v2/services/phone/test/fixture-app/res/values/ids.xml — every resource id the fixture flow (test/support/fixture-flow.ts)
     and DeviceSim name; a view keeps its id in the UI dump as dev.jeeta.fixturechat:id/<name>. -->
<resources>
  <item type="id" name="banner" />
  <item type="id" name="screen_title" />
  <item type="id" name="chat_list" />
  <item type="id" name="row" />
  <item type="id" name="row_title" />
  <item type="id" name="row_preview" />
  <item type="id" name="row_time" />
  <item type="id" name="row_group" />
  <item type="id" name="chat_title" />
  <item type="id" name="chat_number" />
  <item type="id" name="chat_members" />
  <item type="id" name="messages" />
  <item type="id" name="day" />
  <item type="id" name="bubble_in" />
  <item type="id" name="bubble_out" />
  <item type="id" name="compose" />
  <item type="id" name="send" />
  <item type="id" name="accept" />
  <item type="id" name="info_title" />
  <item type="id" name="info_number" />
  <item type="id" name="not_on_app" />
  <item type="id" name="not_on_app_ok" />
</resources>
```

`v2/services/phone/test/fixture-app/src/dev/jeeta/fixturechat/Store.java`:

```java
// v2/services/phone/test/fixture-app/src/dev/jeeta/fixturechat/Store.java — the fixture app's whole state, in memory.
package dev.jeeta.fixturechat;

import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Date;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/** Synthetic chats only; the emulator lane starts the app fresh. Used on the main thread by the activity and the receiver. */
final class Store {
  static final class Msg {
    final boolean inbound;
    final String text;
    final long timeMs;
    /** "-" for inbound; outbound "sent" | "delivered" | "read" | "clock" (the bubble's content description). */
    final String status;

    Msg(boolean inbound, String text, long timeMs, String status) {
      this.inbound = inbound;
      this.text = text;
      this.timeMs = timeMs;
      this.status = status;
    }

    /** The device's own zone, as the real apps print it (the phone service reads persist.sys.timezone). */
    String day() { return new SimpleDateFormat("yyyy-MM-dd", Locale.ROOT).format(new Date(timeMs)); }
    String minute() { return new SimpleDateFormat("HH:mm", Locale.ROOT).format(new Date(timeMs)); }
  }

  static final class Chat {
    final String number;
    final String title;
    final boolean group;
    final int notificationId;
    final List<Msg> messages = new ArrayList<>();
    int unread;

    Chat(String number, String title, boolean group, int notificationId) {
      this.number = number;
      this.title = title;
      this.group = group;
      this.notificationId = notificationId;
    }

    String shortcutId() { return "th-" + number.substring(1); }
  }

  static final Map<String, Chat> CHATS = new LinkedHashMap<>();
  static boolean restricted;
  /** The chat on screen, or null: an open chat posts no notification. */
  static String openChat;
  /** The visible activity re-renders on a change. */
  static Runnable onChange;
  private static int nextNotificationId = 1;

  private Store() {}

  static Chat chat(String number, String title, boolean group) {
    Chat c = CHATS.get(number);
    if (c == null) {
      c = new Chat(number, title == null || title.isEmpty() ? number : title, group, nextNotificationId++);
      CHATS.put(number, c);
    }
    return c;
  }

  static Chat find(String number) { return CHATS.get(number); }

  static void addInbound(Chat c, String text) {
    c.messages.add(new Msg(true, text, System.currentTimeMillis(), "-"));
    if (!c.number.equals(openChat)) c.unread++;
  }

  static void addOutbound(Chat c, String text, String status) {
    c.messages.add(new Msg(false, text, System.currentTimeMillis(), status));
  }

  static void changed() {
    Runnable r = onChange;
    if (r != null) r.run();
  }
}
```

`v2/services/phone/test/fixture-app/src/dev/jeeta/fixturechat/MainActivity.java`:

```java
// v2/services/phone/test/fixture-app/src/dev/jeeta/fixturechat/MainActivity.java — the four screens DeviceSim simulates:
// chat list, chat, contact info, "not on the app" (plus the restriction banner), built in code with the ids of ids.xml.
package dev.jeeta.fixturechat;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.text.Editable;
import android.text.InputType;
import android.text.TextWatcher;
import android.view.View;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

public final class MainActivity extends Activity {
  private static final int LIST = 0;
  private static final int CHAT = 1;
  private static final int INFO = 2;
  private static final int NOT_ON_APP = 3;
  private int screen = LIST;
  private String number;
  private String draft = "";
  private FrameLayout root;

  @Override protected void onCreate(Bundle state) {
    super.onCreate(state);
    root = new FrameLayout(this);
    setContentView(root);
    Notifications.ensureChannel(this);
    route(getIntent());
  }

  @Override protected void onNewIntent(Intent intent) {
    super.onNewIntent(intent);
    setIntent(intent);
    route(intent);
  }

  @Override protected void onResume() {
    super.onResume();
    Store.onChange = () -> runOnUiThread(this::render);
    render();
  }

  @Override protected void onPause() {
    Store.onChange = null;
    Store.openChat = null;
    super.onPause();
  }

  @Override public void onBackPressed() {
    if (screen == INFO) { screen = CHAT; render(); return; }
    if (screen == CHAT || screen == NOT_ON_APP) { screen = LIST; render(); return; }
    super.onBackPressed();
  }

  private void route(Intent intent) {
    Uri uri = intent == null ? null : intent.getData();
    if (uri != null && "jeetafixture".equals(uri.getScheme()) && "chat".equals(uri.getHost())) {
      String phone = uri.getQueryParameter("phone");
      openChat(phone == null ? "" : "+" + phone, uri.getQueryParameter("text"));
    } else {
      screen = LIST;
    }
    render();
  }

  private void openChat(String chatNumber, String prefill) {
    Store.Chat chat = Store.find(chatNumber);
    if (chat == null) { screen = NOT_ON_APP; return; }
    screen = CHAT;
    number = chatNumber;
    chat.unread = 0;
    Notifications.cancel(this, chat);
    draft = prefill == null ? "" : prefill;
  }

  private void render() {
    root.removeAllViews();
    Store.openChat = screen == CHAT ? number : null;
    if (Store.restricted) { root.addView(text(R.id.banner, "Your account has been restricted")); return; }
    switch (screen) {
      case CHAT: renderChat(); break;
      case INFO: renderInfo(); break;
      case NOT_ON_APP: renderNotOnApp(); break;
      default: renderList(); break;
    }
  }

  private TextView text(int id, String value) {
    TextView v = new TextView(this);
    v.setId(id);
    v.setText(value);
    v.setPadding(24, 16, 24, 16);
    return v;
  }

  private LinearLayout column() {
    LinearLayout l = new LinearLayout(this);
    l.setOrientation(LinearLayout.VERTICAL);
    return l;
  }

  private void renderList() {
    LinearLayout page = column();
    page.addView(text(R.id.screen_title, "Chats"));
    LinearLayout list = column();
    list.setId(R.id.chat_list);
    for (Store.Chat chat : Store.CHATS.values()) {
      if (chat.messages.isEmpty()) continue;
      Store.Msg last = chat.messages.get(chat.messages.size() - 1);
      LinearLayout row = column();
      row.setId(R.id.row);
      row.setContentDescription(chat.number);
      row.setClickable(true);
      row.setOnClickListener(v -> { openChat(chat.number, null); render(); });
      row.addView(text(R.id.row_title, chat.title));
      row.addView(text(R.id.row_preview, last.text));
      row.addView(text(R.id.row_time, last.minute()));
      if (chat.group) row.addView(text(R.id.row_group, "group"));
      list.addView(row);
    }
    page.addView(list);
    root.addView(page);
  }

  private void renderChat() {
    Store.Chat chat = Store.find(number);
    if (chat == null) { screen = LIST; renderList(); return; }
    LinearLayout page = column();
    TextView title = text(R.id.chat_title, chat.title);
    title.setClickable(true);
    title.setOnClickListener(v -> { screen = INFO; render(); });
    page.addView(title);
    if (chat.title.equals(chat.number)) page.addView(text(R.id.chat_number, chat.number));
    if (chat.group) page.addView(text(R.id.chat_members, "3 participants"));
    LinearLayout messages = column();
    messages.setId(R.id.messages);
    String day = null;
    for (Store.Msg m : chat.messages) {
      if (!m.day().equals(day)) { day = m.day(); messages.addView(text(R.id.day, day)); }
      TextView bubble = text(m.inbound ? R.id.bubble_in : R.id.bubble_out, m.text);
      bubble.setContentDescription(m.minute() + "|" + m.status);
      messages.addView(bubble);
    }
    ScrollView scroll = new ScrollView(this);
    scroll.addView(messages);
    page.addView(scroll, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));
    LinearLayout bottom = new LinearLayout(this);
    EditText compose = new EditText(this);
    compose.setId(R.id.compose);
    compose.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE);
    compose.setText(draft);
    compose.addTextChangedListener(new TextWatcher() {
      @Override public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
      @Override public void onTextChanged(CharSequence s, int start, int before, int count) {}
      @Override public void afterTextChanged(Editable s) { draft = s.toString(); }
    });
    bottom.addView(compose, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
    Button send = new Button(this);
    send.setId(R.id.send);
    send.setText("Send");
    send.setContentDescription("Send");
    send.setOnClickListener(v -> {
      String typed = compose.getText().toString();
      if (typed.isEmpty()) return;
      Store.addOutbound(chat, typed, "sent");
      draft = "";
      render();
    });
    bottom.addView(send);
    page.addView(bottom);
    root.addView(page);
    scroll.post(() -> scroll.fullScroll(View.FOCUS_DOWN));
  }

  private void renderInfo() {
    LinearLayout page = column();
    page.addView(text(R.id.info_title, "Contact info"));
    page.addView(text(R.id.info_number, number));
    root.addView(page);
  }

  private void renderNotOnApp() {
    LinearLayout page = column();
    page.addView(text(R.id.not_on_app, "The number is not on the fixture app."));
    Button ok = new Button(this);
    ok.setId(R.id.not_on_app_ok);
    ok.setText("OK");
    ok.setOnClickListener(v -> { screen = LIST; render(); });
    page.addView(ok);
    root.addView(page);
  }
}
```

`v2/services/phone/test/fixture-app/src/dev/jeeta/fixturechat/Notifications.java`:

```java
// v2/services/phone/test/fixture-app/src/dev/jeeta/fixturechat/Notifications.java — a conversation notification as the
// real apps post it: MessagingStyle with the last unread inbound messages (≤ 25), a long-lived shortcut "th-<digits>"
// (the stable thread key the reader reads from `shortcut=… found valid?`), tag = the shortcut id, channel "msgs".
package dev.jeeta.fixturechat;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Person;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ShortcutInfo;
import android.content.pm.ShortcutManager;
import android.net.Uri;
import java.util.ArrayList;
import java.util.List;

final class Notifications {
  static final String CHANNEL = "msgs";

  private Notifications() {}

  static void ensureChannel(Context c) {
    c.getSystemService(NotificationManager.class)
        .createNotificationChannel(new NotificationChannel(CHANNEL, "Messages", NotificationManager.IMPORTANCE_HIGH));
  }

  static void post(Context c, Store.Chat chat) {
    ensureChannel(c);
    String digits = chat.number.substring(1);
    Intent open = new Intent(Intent.ACTION_VIEW, Uri.parse("jeetafixture://chat?phone=" + digits)).setPackage(c.getPackageName());
    Person sender = new Person.Builder().setName(chat.title).setKey(chat.number).build();
    c.getSystemService(ShortcutManager.class).pushDynamicShortcut(new ShortcutInfo.Builder(c, chat.shortcutId())
        .setShortLabel(chat.title).setLongLived(true).setPerson(sender).setIntent(open).build());
    List<Store.Msg> inbound = new ArrayList<>();
    for (Store.Msg m : chat.messages) if (m.inbound) inbound.add(m);
    if (inbound.isEmpty()) return;
    int shown = Math.min(Math.max(chat.unread, 1), 25);
    List<Store.Msg> recent = inbound.subList(Math.max(0, inbound.size() - shown), inbound.size());
    Notification.MessagingStyle style = new Notification.MessagingStyle(new Person.Builder().setName("Ben").build());
    style.setGroupConversation(chat.group);
    for (Store.Msg m : recent) style.addMessage(new Notification.MessagingStyle.Message(m.text, m.timeMs, sender));
    Store.Msg last = recent.get(recent.size() - 1);
    PendingIntent tap = PendingIntent.getActivity(c, chat.notificationId, open, PendingIntent.FLAG_IMMUTABLE);
    Notification note = new Notification.Builder(c, CHANNEL)
        .setSmallIcon(android.R.drawable.sym_action_chat)
        .setContentTitle(chat.title)
        .setContentText(last.text)
        .setStyle(style)
        .setShortcutId(chat.shortcutId())
        .setCategory(Notification.CATEGORY_MESSAGE)
        .setContentIntent(tap)
        .setWhen(last.timeMs)
        .setShowWhen(true)
        .build();
    c.getSystemService(NotificationManager.class).notify(chat.shortcutId(), chat.notificationId, note);
  }

  static void cancel(Context c, Store.Chat chat) {
    c.getSystemService(NotificationManager.class).cancel(chat.shortcutId(), chat.notificationId);
  }
}
```

`v2/services/phone/test/fixture-app/src/dev/jeeta/fixturechat/InjectReceiver.java`:

```java
// v2/services/phone/test/fixture-app/src/dev/jeeta/fixturechat/InjectReceiver.java — the emulator lane's hand on the app
// (explicit broadcasts only): a customer writes, the owner writes from the phone, the account is restricted.
package dev.jeeta.fixturechat;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

public final class InjectReceiver extends BroadcastReceiver {
  static final String INBOUND = "dev.jeeta.fixturechat.INBOUND";
  static final String OWNER = "dev.jeeta.fixturechat.OWNER";
  static final String RESTRICT = "dev.jeeta.fixturechat.RESTRICT";

  @Override public void onReceive(Context context, Intent intent) {
    String action = intent.getAction();
    if (RESTRICT.equals(action)) { Store.restricted = true; Store.changed(); return; }
    String from = intent.getStringExtra("from");
    String text = intent.getStringExtra("text");
    if (from == null || !from.matches("\\+\\d{8,15}") || text == null) return;
    Store.Chat chat = Store.chat(from, intent.getStringExtra("title"), intent.getBooleanExtra("group", false));
    if (INBOUND.equals(action)) {
      Store.addInbound(chat, text);
      if (!from.equals(Store.openChat)) Notifications.post(context, chat);
    } else if (OWNER.equals(action)) {
      Store.addOutbound(chat, text, "delivered");
    } else {
      return;
    }
    Store.changed();
  }
}
```

`v2/services/phone/test/fixture-app/build.sh`:

```bash
#!/usr/bin/env bash
# v2/services/phone/test/fixture-app/build.sh — builds dev.jeeta.fixturechat 1.0.0 with the SDK's own tools (C11-11):
# aapt2 compile + link → javac → d8 → zip → zipalign → apksigner. No Gradle. CI only; never shipped, never installed on
# the owner's phone. Usage: build.sh <out-dir>   (needs ANDROID_HOME with build-tools 35.0.0 and platforms;android-34)
set -euo pipefail
: "${ANDROID_HOME:?ANDROID_HOME must point at the Android SDK}"
BT="$ANDROID_HOME/build-tools/35.0.0"
PLATFORM="$ANDROID_HOME/platforms/android-34/android.jar"
HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="$(mkdir -p "${1:?usage: build.sh <out-dir>}" && cd "$1" && pwd)"
rm -rf "$OUT/res" "$OUT/gen" "$OUT/classes" "$OUT/dex" "$OUT"/*.apk "$OUT/fixture.keystore"
mkdir -p "$OUT/res" "$OUT/gen" "$OUT/classes" "$OUT/dex"

"$BT/aapt2" compile --dir "$HERE/res" -o "$OUT/res/resources.zip"
"$BT/aapt2" link -o "$OUT/base.apk" -I "$PLATFORM" --manifest "$HERE/AndroidManifest.xml" --java "$OUT/gen" \
  --min-sdk-version 26 --target-sdk-version 34 --version-code 1 --version-name 1.0.0 "$OUT/res/resources.zip"
javac --release 11 -encoding UTF-8 -classpath "$PLATFORM" -d "$OUT/classes" \
  $(find "$HERE/src" "$OUT/gen" -name '*.java')
"$BT/d8" --release --min-api 26 --lib "$PLATFORM" --output "$OUT/dex" $(find "$OUT/classes" -name '*.class')
cp "$OUT/base.apk" "$OUT/with-dex.apk"
zip -q -j "$OUT/with-dex.apk" "$OUT/dex/classes.dex"
"$BT/zipalign" -f -p 4 "$OUT/with-dex.apk" "$OUT/aligned.apk"
keytool -genkeypair -keystore "$OUT/fixture.keystore" -storepass fixture -keypass fixture -alias fixture \
  -keyalg RSA -keysize 2048 -validity 2 -dname "CN=Jeeta fixture app" -noprompt >/dev/null 2>&1
"$BT/apksigner" sign --ks "$OUT/fixture.keystore" --ks-pass pass:fixture --key-pass pass:fixture --out "$OUT/fixturechat.apk" "$OUT/aligned.apk"
"$BT/apksigner" verify "$OUT/fixturechat.apk"
echo "$OUT/fixturechat.apk"
```

The keystore is generated per build (2-day validity) and never committed: the APK is a test artefact only.

`v2/services/phone/test/emulator/run-lane.sh` (the emulator action runs each `script:` line as its own command, so the
lane's sequence lives in one file):

```bash
#!/usr/bin/env bash
# v2/services/phone/test/emulator/run-lane.sh — the emulator lane after the emulator booted (C11-11): the pinned adb
# server, the fixture app and ADBKeyboard, Appium on 127.0.0.1:4723 with the pinned adb, then test:emulator.
# Needs PINNED_ADB, FIXTURE_APK, ADBKEYBOARD_APK, APPIUM_DIR, APPIUM_HOME and ANDROID_HOME (the runner's SDK).
set -euo pipefail
: "${PINNED_ADB:?}" "${FIXTURE_APK:?}" "${ADBKEYBOARD_APK:?}" "${APPIUM_DIR:?}" "${APPIUM_HOME:?}" "${ANDROID_HOME:?}"
SERIAL=emulator-5554
"$ANDROID_HOME/platform-tools/adb" kill-server || true
"$PINNED_ADB" start-server
"$PINNED_ADB" -s "$SERIAL" wait-for-device
"$PINNED_ADB" version | grep -q '^Version 37\.0\.1-'
"$PINNED_ADB" -s "$SERIAL" install -r -g "$FIXTURE_APK"            # -g grants POST_NOTIFICATIONS
"$PINNED_ADB" -s "$SERIAL" install -r "$ADBKEYBOARD_APK"
"$PINNED_ADB" -s "$SERIAL" shell ime enable com.android.adbkeyboard/.AdbIME
# Appium finds adb as $ANDROID_HOME/platform-tools/adb: point it at the pinned one, so no client of another version
# ever talks to (and restarts) the server under test (plan 05 C1); build-tools stay the runner's.
SDK_FOR_APPIUM="$(mktemp -d)"
ln -s "$(dirname "$PINNED_ADB")" "$SDK_FOR_APPIUM/platform-tools"
ln -s "$ANDROID_HOME/build-tools" "$SDK_FOR_APPIUM/build-tools"
ANDROID_HOME="$SDK_FOR_APPIUM" nohup node "$APPIUM_DIR/node_modules/appium/index.js" --address 127.0.0.1 --port 4723 \
  > "${RUNNER_TEMP:-/tmp}/appium.log" 2>&1 &
APPIUM_PID=$!
trap 'kill "$APPIUM_PID" 2>/dev/null || true' EXIT
for _ in $(seq 1 60); do curl -fsS http://127.0.0.1:4723/status >/dev/null 2>&1 && break; sleep 1; done
curl -fsS http://127.0.0.1:4723/status >/dev/null
status=0
PHONE_TEST_ADB_BIN="$PINNED_ADB" PHONE_TEST_SERIAL="$SERIAL" PHONE_TEST_ADB_PORT=5037 PHONE_TEST_APPIUM_URL=http://127.0.0.1:4723 \
  pnpm --filter @jeeta/phone test:emulator || status=$?
if [ "$status" -ne 0 ]; then tail -n 200 "${RUNNER_TEMP:-/tmp}/appium.log"; fi
exit "$status"
```

`v2/services/phone/jest.emulator.config.cjs` (plan 05) — replace the line
`  testMatch: ['<rootDir>/test/emulator/**/*.emulator.spec.ts'],` with
`  testMatch: ['<rootDir>/test/emulator/**/*.emulator.spec.ts', '<rootDir>/test/contracts/adb-quoting.contract.spec.ts'],`
and replace `  testTimeout: 60_000,` with `  testTimeout: 120_000,`.

`v2/services/phone/jest.contract.config.cjs` (plan 05) — insert after the `testMatch` line:
`  testPathIgnorePatterns: ['/node_modules/', '/adb-quoting\\.contract\\.spec\\.ts$'],   // the quoting law needs a device (C11-17)`.

`.github/workflows/v2-ci.yml` (plan 01c's workflow; plan 05 appended the job `emulator`): replace that whole job —
from the line `  emulator:` to the line before the next job at the same indentation, or to the end of `jobs:` — with the
block below. Its first three steps are plan 05's unchanged (checkout, `v2-setup`, the change detection); the detection
also looks at plan 05's Appium lock, which the lane installs; the later steps all carry plan 05's condition. Leave every
other job alone: the job keeps its name `emulator`, so plan 10's `release` job (merged with milestone M2) still `needs`
it and plan 10's `ci-workflow.spec.ts` stays green.

```yaml
  emulator:
    # spec §13.1 layer 3, §13.3 (contracts D321; plan 11 C11-11): the phone's adapters against a real Android emulator,
    # with plan 11's fixture app. The job always reports a result, so plan 10's release job can need it; its device steps
    # run only when the run changes v2/services/phone/** (or plan 05's Appium lock), and always on a jeeta2-* tag or a
    # manual run. When they run they fail — never skip — if the emulator does not come up. Never a real account, never a
    # Meta app.
    name: emulator
    runs-on: ubuntu-24.04
    timeout-minutes: 60
    steps:
      - uses: actions/checkout@v5
      - uses: ./.github/actions/v2-setup
      - name: Does this run change the phone service?
        id: phone
        env:
          EVENT: ${{ github.event_name }}
          REF: ${{ github.ref }}
          BASE: ${{ github.event_name == 'pull_request' && github.event.pull_request.base.sha || github.event.before }}
        # Runs from v2/ (defaults.run.working-directory). Every doubt runs the lane: a tag, a manual run, a first push
        # (no base), a base that cannot be fetched.
        run: |
          if [[ "$REF" == refs/tags/jeeta2-* || "$EVENT" == workflow_dispatch || -z "$BASE" || "$BASE" =~ ^0+$ ]]; then
            echo 'changed=true' >> "$GITHUB_OUTPUT"; echo 'emulator lane required: tag, manual run or no base commit'; exit 0
          fi
          if ! git fetch --no-tags --depth=1 origin "$BASE"; then
            echo 'changed=true' >> "$GITHUB_OUTPUT"; echo "emulator lane required: base $BASE cannot be fetched"; exit 0
          fi
          if git diff --quiet "$BASE" HEAD -- services/phone deploy/host/phone/appium; then
            echo 'changed=false' >> "$GITHUB_OUTPUT"; echo 'v2/services/phone unchanged: the device steps are not required (spec §13.1)'
          else
            echo 'changed=true' >> "$GITHUB_OUTPUT"; echo 'emulator lane required: v2/services/phone changed'
          fi
      - name: Pinned platform-tools 37.0.1 (the same adb as the machine, contracts §6.5(i))
        if: steps.phone.outputs.changed == 'true'
        working-directory: ${{ runner.temp }}
        run: |
          curl -fsSLO https://dl.google.com/android/repository/platform-tools_r37.0.1-linux.zip
          unzip -q platform-tools_r37.0.1-linux.zip -d pinned
          ./pinned/platform-tools/adb version | grep -q '^Version 37\.0\.1-'
          echo "PINNED_ADB=$RUNNER_TEMP/pinned/platform-tools/adb" >> "$GITHUB_ENV"
      - name: Enable KVM
        if: steps.phone.outputs.changed == 'true'
        run: |
          echo 'KERNEL=="kvm", GROUP="kvm", MODE="0666", OPTIONS+="static_node=kvm"' | sudo tee /etc/udev/rules.d/99-kvm4all.rules
          sudo udevadm control --reload-rules
          sudo udevadm trigger --name-match=kvm
      - name: Fixture app (build-tools 35.0.0, platform android-34; no Gradle)
        if: steps.phone.outputs.changed == 'true'
        run: |
          yes | "$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" --install "build-tools;35.0.0" "platforms;android-34" > /dev/null
          bash services/phone/test/fixture-app/build.sh "$RUNNER_TEMP/fixture-app"
          echo "FIXTURE_APK=$RUNNER_TEMP/fixture-app/fixturechat.apk" >> "$GITHUB_ENV"
      - name: ADBKeyboard v2.4-dev (pinned by SHA-256)
        if: steps.phone.outputs.changed == 'true'
        working-directory: ${{ runner.temp }}
        run: |
          curl -fsSL -o adbkeyboard.apk https://github.com/senzhk/ADBKeyBoard/releases/download/v2.4-dev/keyboardservice-debug.apk
          echo "e0d0cf276b710cb34c46121f58720f5285a83ed410b0d45f57a0677b67dc2852  adbkeyboard.apk" | sha256sum -c -
          echo "ADBKEYBOARD_APK=$RUNNER_TEMP/adbkeyboard.apk" >> "$GITHUB_ENV"
      - name: Appium 3.8.0 + uiautomator2 8.7.0 (plan 05's lock file, the machine's versions)
        if: steps.phone.outputs.changed == 'true'
        run: |
          mkdir -p "$RUNNER_TEMP/appium" "$RUNNER_TEMP/appium-home"
          cp deploy/host/phone/appium/package.json deploy/host/phone/appium/package-lock.json "$RUNNER_TEMP/appium/"
          (cd "$RUNNER_TEMP/appium" && npm ci --omit=dev --no-audit --no-fund)
          APPIUM_HOME="$RUNNER_TEMP/appium-home" node "$RUNNER_TEMP/appium/node_modules/appium/index.js" driver install uiautomator2@8.7.0
          echo "APPIUM_DIR=$RUNNER_TEMP/appium" >> "$GITHUB_ENV"
          echo "APPIUM_HOME=$RUNNER_TEMP/appium-home" >> "$GITHUB_ENV"
      - name: Emulator lane (Android 14, API 34)
        if: steps.phone.outputs.changed == 'true'
        uses: reactivecircus/android-emulator-runner@a421e43855164a8197daf9d8d40fe71c6996bb0d # v2.38.0
        with:
          api-level: 34
          arch: x86_64
          target: google_apis
          disable-animations: true
          emulator-options: -no-window -no-audio -no-boot-anim -gpu swiftshader_indirect -no-snapshot
          working-directory: v2
          script: bash services/phone/test/emulator/run-lane.sh
```

- [ ] **Step 4: Run them and see them pass**

Locally (Android 14 emulator booted, `$ANDROID_HOME` with build-tools 35.0.0 and platform android-34, the pinned adb
unpacked at `$PINNED_ADB`, Appium installed from plan 05's lock file into `$APPIUM_DIR` with the driver in
`$APPIUM_HOME`, ADBKeyboard downloaded and checked as in the workflow), from `v2/`:

```bash
bash services/phone/test/fixture-app/build.sh /tmp/fixture-app
FIXTURE_APK=/tmp/fixture-app/fixturechat.apk ADBKEYBOARD_APK=/tmp/adbkeyboard.apk bash services/phone/test/emulator/run-lane.sh
```

Expected: `build.sh` ends with `Verifies` from `apksigner verify` and prints the APK path; the lane prints
`Tests: 15 passed, 15 total` — plan 05's `adb.emulator.spec.ts` (8), `ui-drivers.emulator.spec.ts` (4: two per backend),
`notification-source.emulator.spec.ts` (1), `adb-quoting.contract.spec.ts` (2). The workflow guard, from `v2/`:
`pnpm exec jest --config tools/arch/jest.config.cjs ci-workflow` — PASS (the replaced job still starts with
`actions/checkout@v5` then `./.github/actions/v2-setup` and has no `continue-on-error`, `--if-present` or
`--passWithNoTests`); then `pnpm --filter @jeeta/ops exec jest --config jest.config.cjs test/unit/ci-workflow.spec.ts` —
PASS (`release.needs` still lists every other job, `emulator` included). Then push: the workflow `v2 CI` runs, its job
`emulator` (`v2-ci / emulator`) prints `emulator lane required: v2/services/phone changed` (the branch changes
`v2/services/phone/**`), runs the device steps and ends green.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/test/fixture-app v2/services/phone/test/emulator v2/services/phone/test/contracts/adb-quoting.contract.spec.ts \
  v2/services/phone/jest.emulator.config.cjs v2/services/phone/jest.contract.config.cjs .github/workflows/v2-ci.yml \
  && git commit -m "test(v2-phone): the emulator lane with the fixture app, both UI drivers, the notification source and the quoting law"
```

### Task 42: The fallback drill (experiment 8) on the emulator, and the owner's runbook

**Files:**
- Create: `v2/docs/runbooks/phone-messaging.md`
- Test: `v2/services/phone/test/emulator/fallback-drill.emulator.spec.ts`

**Interfaces:**
- Consumes: Task 41 — `test/emulator/support/emulator.ts`, the fixture app; Tasks 13, 15–21 — `DeviceLease`, `AppiumUiDriver`, `appiumConnector`, `RawAdbUiDriver`, `DumpsysNotificationSource`, `SendTap`, `UiBackendManager`, `FlowRunner`, `IngestObservations`, `RingThreadKeyHasher`, `messagesOf`; Task 19's `memoryWorld`, `rows`, `fixtureFlow`; Task 21's `ScriptedPermit`, `ScriptedHalt`, `journalSteps`; plan 05's `AppiumStatusProbe`.
- Produces: the acceptance proof of experiment 8 on the fixture app (plans 12 and 13 repeat it on the real apps); the owner's runbook of this plan.

Spec §7.5 experiment 8 ("Yedek yol tatbikatı: gönderim ortasında Appium öldürülünce, `TAP_INTENDED` öncesindeyse akışın
ham adb ile tamamlanması; sonrasındaysa `UNCONFIRMED` kapanması") — plan 11's acceptance test, on the emulator with the
fixture app; Review Focus 1. The flow runs on the real adapters (Appium, raw adb, ADBKeyboard, `dumpsys`) with the
ledger in memory; "Appium dies" is what the phone sees when it does: the uiautomator2 server is stopped mid-flow.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/emulator/fallback-drill.emulator.spec.ts`:

```ts
// v2/services/phone/test/emulator/fallback-drill.emulator.spec.ts — experiment 8 (spec §7.5), Review Focus 1: Appium
// dies mid-send. Before TAP_INTENDED the same flow finishes on raw adb and sends exactly once; after TAP_INTENDED it
// settles UNCONFIRMED, nothing goes out and nothing is re-run.
import { RealSleeper } from '@jeeta/kernel';
import type { HopMark, JournalStep } from '@jeeta/contracts';
import { RawAdbUiDriver } from '../../src/adapters/outbound/adb/raw-adb-ui-driver.adapter';
import { DumpsysNotificationSource } from '../../src/adapters/outbound/adb/dumpsys-notification-source.adapter';
import { AppiumUiDriver, appiumConnector } from '../../src/adapters/outbound/appium/appium-ui-driver.adapter';
import { SendTap } from '../../src/adapters/outbound/apps/send-tap';
import { RingThreadKeyHasher } from '../../src/adapters/outbound/crypto/thread-key-hasher.adapter';
import { AppiumStatusProbe } from '../../src/adapters/outbound/http/appium-status.adapter';
import { createFlowIo } from '../../src/application/flows/flow-io';
import { FlowRunner, type FlowHooks, type RunContext } from '../../src/application/flows/flow-runner';
import { IngestObservations } from '../../src/application/observations/ingest-observations';
import type { ThreadRecord } from '../../src/application/ports/thread.repository.port';
import { UiBackendManager } from '../../src/application/ui/ui-backend-manager';
import { messagesOf } from '../../src/domain/notifications/candidates';
import { ScriptedHalt, ScriptedPermit, journalSteps } from '../support/flow-rig';
import { FIXTURE_PKG, fixtureFlow } from '../support/fixture-flow';
import { memoryWorld } from '../support/memory-world';
import { accountRow, deviceRow, intentRow, T } from '../support/rows';
import {
  APPIUM_SYSTEM_PORT, APPIUM_URL, CUSTOMER, SERIAL, adb, clock, customerWrites, exec, grant, home, launchFixture, releaseAll, resetIme, stopUiAutomator2, waitFor,
} from './support/emulator';

const KEY_RING = `pk1:${Buffer.alloc(32, 7).toString('base64')}`;
const flow = fixtureFlow();

async function drillRig(afterStep: (step: JournalStep, ctx: () => RunContext) => Promise<void>) {
  const w = memoryWorld(new Date().toISOString());
  const core = { ...w, hasher: new RingThreadKeyHasher(KEY_RING), hops: { publishHop: (_m: HopMark): void => undefined } };
  const d = deviceRow({ serial: SERIAL });
  await w.devices.insertSeen(null as never, d);
  await w.devices.setMode(null as never, T, d.id, 'AUTO', 'test', w.clock.wallNow());
  const device = await w.devices.get(T, d.id);
  if (device === null) throw new Error('drill: no device row');
  const account = accountRow(device.id);
  w.accounts.rows.push(account);
  const ingest = new IngestObservations(core, { automationModeOf: () => Promise.resolve('AUTO') });
  const zone = (await exec(['getprop', 'persist.sys.timezone'], null)).trim() || 'UTC';

  // a customer writes; the reader's notification line puts the message in the ledger (the anchor of the reply)
  const g = grant('RECONCILE');
  try { await launchFixture(g); await home(g); await customerWrites(g, CUSTOMER, `Merhaba ${Date.now()}`); } finally { g.release(); }
  const source = new DumpsysNotificationSource({ adb, clock });
  const record = await waitFor(async () => {
    const r = await source.poll(SERIAL, ['dev.jeeta'], 10_000);
    return r.ok ? (r.records.find((x) => x.shortcutId === `th-${CUSTOMER.slice(1)}`) ?? null) : null;
  }, 'the customer notification');
  const key = flow.threadKeyOf(record);
  if (key === null || key === 'ignore') throw new Error('drill: the notification has no thread key');
  const ingested = await ingest.execute({
    account, key, source: 'NOTIFICATION', backlogBefore: new Date(0), timeZone: zone,
    messages: messagesOf(record).map((m) => ({ ...flow.classifyMessage(m, record), timeMs: m.timeMs, day: null, minute: null, ordinalInMinute: null, senderLabel: null, notificationKey: record.key, notifPostedAt: new Date(record.postedAtMs) })),
  });
  const thread = (await w.threads.get(T, ingested.threadId ?? '')) as ThreadRecord;
  const replyKey = `obs:${ingested.forwarded.at(-1) ?? ''}`;

  const appium = new AppiumUiDriver(appiumConnector({ url: APPIUM_URL, systemPort: APPIUM_SYSTEM_PORT }), 10_000);
  const raw = new RawAdbUiDriver({ adb, dumpTimeoutMs: 20_000, callTimeoutMs: 20_000 });
  const ui = new UiBackendManager({ appium, raw, adb, appiumStatus: new AppiumStatusProbe(APPIUM_URL), clock, callTimeoutMs: 20_000 });
  let current: RunContext | null = null;
  const hooks: FlowHooks = {
    onRestriction: () => Promise.resolve(), onUnknownDialog: () => Promise.resolve(), onSecurityDialog: () => undefined, onVersionChanged: () => Promise.resolve(),
    afterStep: (step) => afterStep(step, () => current as RunContext),
  };
  const real = new SendTap();
  let taps = 0;
  const runner = new FlowRunner({
    core, ui, adb, permit: new ScriptedPermit(), halted: new ScriptedHalt(), ingest, sleeper: new RealSleeper(), riskGate: { accepted: () => true, lastReadAgeMs: () => 0 },
    sendTap: { tapSend: (input) => { taps++; return real.tapSend(input); } }, hooks, stepTimeoutMs: 10_000, callTimeoutMs: 20_000,
  });
  return {
    w, ui, runner, taps: () => taps,
    async run(text: string) {
      const grantReply = grant('REPLY');
      const intent = intentRow({ appAccountId: account.id, threadId: thread.id, replyToMessageKey: replyKey, recipientValue: CUSTOMER, text, state: 'RUNNING', leaseToken: grantReply.token, startedAt: w.clock.wallNow() });
      await w.intents.insert(null as never, intent);
      current = { intent, account, device, thread: (await w.threads.get(T, thread.id)) as ThreadRecord, flow, grant: grantReply, knownVersion: '1.0.0', versionValidated: true, recipientIsPairedProbe: false, timeZone: zone };
      return { intentId: intent.id, outcome: await runner.run(current) };
    },
    /** Our bubbles with this text in the fixture app's chat (read after the flow, on raw adb). */
    async sentCount(text: string): Promise<number> {
      const g2 = grant('RECONCILE');
      try {
        await stopUiAutomator2(g2);
        const io = createFlowIo({ serial: SERIAL, guard: g2, adb, ui: () => raw, stepTimeoutMs: 10_000, callTimeoutMs: 20_000 });
        expect((await io.openUrl(`jeetafixture://chat?phone=${CUSTOMER.slice(1)}`, FIXTURE_PKG)).ok).toBe(true);
        expect(await raw.ensureSession(SERIAL)).toMatchObject({ ok: true });
        const page = await raw.pageSource();
        await home(g2);
        return page.ok ? (flow.parseThread(page.value)?.bubbles ?? []).filter((b) => b.direction === 'OUTBOUND' && b.text === text).length : -1;
      } finally {
        await resetIme(g2);
        g2.release();
      }
    },
  };
}

describe('experiment 8 — the fallback drill (spec §7.5, Review Focus 1)', () => {
  afterEach(() => { releaseAll(); });

  it('Appium dies before TAP_INTENDED: the same flow finishes on raw adb and sends exactly once', async () => {
    // Killed after READ_THREAD: steps 3–4 touch no device, so the PERMIT step's screen read (Task 21) is what finds the
    // lost session — before TAP_INTENDED, where the switch rule resumes on raw adb.
    const rig = await drillRig(async (step, ctx) => { if (step === 'READ_THREAD') await stopUiAutomator2(ctx().grant); });
    const text = `Yedek yol: tek gönderim 🚚 ${Date.now()}`;
    const { intentId, outcome } = await rig.run(text);
    expect(outcome).toMatchObject({ kind: 'settled', settlement: { state: 'SENT' } });
    expect(rig.ui.state()).toBe('raw-adb');
    expect(rig.taps()).toBe(1);
    expect(journalSteps(rig.w, intentId)).toEqual(expect.arrayContaining(['READ_THREAD', 'TAP_INTENDED', 'TAP_DONE', 'VERIFY_BUBBLE']));
    expect(await rig.sentCount(text)).toBe(1);
  }, 180_000);

  it('Appium dies after TAP_INTENDED: UNCONFIRMED, nothing went out, and the intent is never run again', async () => {
    const rig = await drillRig(async (step, ctx) => { if (step === 'TAP_INTENDED') await stopUiAutomator2(ctx().grant); });
    const text = `Yedek yol: dokunuş sonrası ${Date.now()}`;
    const { intentId, outcome } = await rig.run(text);
    expect(outcome).toMatchObject({ kind: 'settled', settlement: { state: 'UNCONFIRMED', outcomeCode: 'INTERRUPTED_AFTER_TAP' } });
    expect(rig.taps()).toBe(1);                                      // the one attempt, which found no session
    expect((await rig.w.intents.get(T, intentId))?.state).toBe('UNCONFIRMED');
    expect(await rig.sentCount(text)).toBe(0);
  }, 180_000);
});
```

- [ ] **Step 2: Run it and see it fail**

Prove the drill catches a runner that re-runs after the point of no return: in
`v2/services/phone/src/application/flows/flow-runner.ts`, method `run`, replace the line
`      if (r.irreversible) return this.closeAfterTap(r);` with `      if (r.irreversible) return this.flow({ ...r, irreversible: false });`,
then run the lane (`bash services/phone/test/emulator/run-lane.sh` as in Task 41, or with
`pnpm --filter @jeeta/phone test:emulator -- fallback-drill` against a prepared emulator).
Expected: FAIL in "Appium dies after TAP_INTENDED" (`expected 0, received 1` for the sent count, or `taps 2`). Restore
the line.

- [ ] **Step 3: Implement**

Nothing in the product: Tasks 20–21 make it pass. The runbook:

`v2/docs/runbooks/phone-messaging.md`:

````markdown
# Phone messaging core — the owner's runbook (plan 11)

What plan 11 adds to the phone service, and what you check by hand. Plan 11 drives only the fixture app on the
emulator: on your phone every account stays **yalnız insan** (HUMAN_ONLY) until plans 12 (Instagram) and 13 (WhatsApp)
register their app drivers. Nothing here sends a message from your phone.

## 1. Register the app accounts (once per app, on the machine)

The apps are logged in **by hand on the phone**; v2 only declares them. As `jeeta-phone` on the machine:

```bash
sudo -u jeeta-phone jeeta-phone account add --package com.whatsapp.w4b --identity '<business number, +90…>' --display-name 'İşletme WhatsApp'
sudo -u jeeta-phone jeeta-phone account add --package com.whatsapp --identity '<probe number>' --display-name 'Prob WhatsApp' --pair <business account id>
sudo -u jeeta-phone jeeta-phone account add --package com.instagram.android --identity '<business username>' --display-name 'İşletme Instagram'
sudo -u jeeta-phone jeeta-phone account add --package com.instagram.lite --identity '<probe username>' --display-name 'Prob Instagram' --pair <business account id>
```

Each prints the new account's id. `jeeta-phone account remove <id>` takes one out (its history stays until erasure).
The Telefon screen shows the accounts within a second (`phone.account-registered`).

## 2. What the Telefon screen tells you

| You see | It means | You do |
|---|---|---|
| Kip **durduruldu** with a reason (kısıtlama ekranı, oturum kapandı, doğrulama) | the app showed a restriction or logged out; nothing is sent for at least 24 h | open the app on the phone, resolve it by hand; after 24 h "Kipi değiştir" → reason (≥ 10 characters) → "Durdurmayı kaldır ve otomatiğe al" |
| Kip **yalnız insan**: "tanınmayan bir pencere çıktı" | a dialog v2 does not know; its buttons were not touched | look at the last screenshot; close the dialog by hand or with denetimli elle girdi; then put the account back to otomatik |
| Sürüm **kanarya** | the app updated to a version not yet proven; only probe replies are sent | nothing; after the probe turns (100 for a package's first version, 20 later) "Sürümü doğrula" |
| Arayüz otomasyonu **yedek yol (ham adb)** | Appium failed; sends continue on raw adb | nothing; it returns to Appium after three checks in a row (a minute apart) at which an Appium session could be opened |
| Gönderimler: *n* doğrulanamadı | a send whose outcome is unknown (never retried automatically) | open the conversation in Konuşmalar and decide |

## 3. Pausing the phone

"Duraklat" stops every automatic send from the phone at once and tells you how many queued sends it dropped (each
one returns to its conversation as not sent). "Otomatiğe al" asks you to confirm first. Pausing is a stop, not a delay.

## 4. Evidence

Every send keeps a screenshot cropped to the chat pane (and the screen's UI dump) for 30 days under
`/var/lib/jeeta-phone/evidence` (owner `jeeta-phone`, mode 0700). The console shows a downscaled copy; every view is
recorded in the audit log. Evidence never leaves the machine; an erased contact's evidence is deleted with it.

## 5. Manual checks (do these yourself; the emulator cannot)

1. **Notification text:** with the business app logged in and its notifications on, have someone write to it. Within
   five seconds the message appears in Konuşmalar with a **yalnız insan** badge (no driver yet), its text exactly as
   written. If not, look at `phone.notif-poll` on the board: `MARKER_MISSING` means the notification dump is not
   readable on this phone (experiment 2 of plan 05).
2. **Erasure:** erase a test contact in Konuşmalar. Its thread disappears from the phone's ledger; the messages still
   on the phone are not re-imported; a new message from the same number arrives as a new conversation.
3. **Never twice:** unplug the USB cable for ten seconds while the board shows a send in progress (only once plans 12–13
   send). The send ends **doğrulanamadı** or **gönderildi**, never twice.
4. **Muted:** in Android's settings turn the business app's notifications off. Within a minute the board shows
   `phone.app` red for that account (bildirimleri kapalı) — the phone cannot read its messages while they are off. Turn
   them back on: it goes green within a minute.

## 6. If something is wrong

- `phone.inbound-forward` red (`FORWARD_FAILED`): a message reached the phone's ledger but the conversation service
  never confirmed it after five republishes over two hours — check the conversation service on the board.
- `phone.lease` red: a phone job held the screen longer than its limit — run the recovery step "Uygulamayı yeniden aç"
  from the Telefon screen; it is journaled with its evidence.
- `phone.security-dialog` red: a USB-debugging or system security dialog is on screen. Nothing was touched. Look at the
  phone yourself.
````

- [ ] **Step 4: Run it and see it pass**

Run the lane as in Task 41 Step 4 (or, on a prepared emulator with Appium up, from `v2/`:
`PHONE_TEST_ADB_BIN="$PINNED_ADB" PHONE_TEST_SERIAL=emulator-5554 PHONE_TEST_APPIUM_URL=http://127.0.0.1:4723 pnpm --filter @jeeta/phone test:emulator -- fallback-drill`).
Expected: `fallback-drill.emulator.spec.ts` passes both cases; the whole lane prints `Tests: 17 passed, 17 total`.
Then record the result in `docs/v2/device-experiments.md` under experiment 8 ("fixture app on the emulator: before
TAP_INTENDED → SENT on raw adb, one bubble; after → UNCONFIRMED{INTERRUPTED_AFTER_TAP}, zero bubbles; date, emulator
API 34, Appium 3.8.0 / uiautomator2 8.7.0") — plans 12 and 13 add the real-app rows.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/test/emulator/fallback-drill.emulator.spec.ts v2/docs/runbooks/phone-messaging.md docs/v2/device-experiments.md \
  && git commit -m "test(v2-phone): the fallback drill (experiment 8) on the emulator, and the owner's runbook of plan 11"
```

### Task 43: Contingency — the notification-listener app as the inbound source (`D-NOTIF-SOURCE` = `listener-app`)

**Run only when** Task 1's gate printed `BRANCH D-NOTIF-SOURCE listener-app` (the dump lacks the text, the time or a
stable id on the owner's phone), **or** Task 45 sent you here. Otherwise skip to Task 44.

**Files:**
- Create: `v2/deploy/host/phone/listener-app/AndroidManifest.xml`, `v2/deploy/host/phone/listener-app/src/dev/jeeta/notiflistener/JeetaNotificationListener.java`, `v2/deploy/host/phone/listener-app/build.sh`
- Create: `v2/services/phone/src/domain/notifications/parse-listener.ts`, `v2/services/phone/src/adapters/outbound/adb/listener-notification-source.adapter.ts`
- Modify: `v2/services/phone/src/composition/messaging.ts` (Task 37), `v2/services/phone/test/emulator/run-lane.sh`, `.github/workflows/v2-ci.yml` (the job `emulator` of Task 41), `v2/docs/runbooks/phone-messaging.md` (Task 42)
- Test: `v2/services/phone/src/domain/notifications/parse-listener.spec.ts`, `v2/services/phone/src/adapters/outbound/adb/listener-notification-source.adapter.spec.ts`, `v2/services/phone/test/emulator/listener-source.emulator.spec.ts`

**Interfaces:**
- Consumes: `NotificationSource`, `NotificationRecord`, `NotificationPollResult`, `AdbPort` (`@jeeta/contracts`); `FakeAdb` (plan 05); Task 41's emulator support and fixture app.
- Produces: `LISTENER_COMPONENT = 'dev.jeeta.notiflistener/.JeetaNotificationListener'`, `LISTENER_MARKER = 'JEETA-LISTENER v1'`, `parseListenerDump(text: string): { connected: boolean; records: NotificationRecord[] } | null`; `class ListenerNotificationSource implements NotificationSource` (`constructor(deps: { adb: AdbPort })`).

Spec §7.5 "Bildirim dökümü mesaj içeriğini vermezse": option (1), our own notification-listener app — the second
adapter of the `NotificationSource` port (contracts §6.5(e) names it: "later a listener-app adapter (spec §16)"). The app
is read the same way as the dump: `dumpsys activity service <component>` (a read-only command, guard null, outside the
lease); its `dump()` prints the active notifications of the families, one base64 JSON line each, under a marker of its
own. If the phone refuses `cmd notification allow_listener` (option (1) impossible), stop: option (2) — the chat list
polled every 15 s under the lease with B4 relaxed to ≤ 20 s — is a spec change the owner decides; record it as a
Concern on the plan's pull request and do not build it here.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/domain/notifications/parse-listener.spec.ts`:

```ts
// v2/services/phone/src/domain/notifications/parse-listener.spec.ts — synthetic dumps only (spec §10.6).
import { LISTENER_MARKER, parseListenerDump } from './parse-listener';

const b64 = (o: unknown): string => btoa(String.fromCodePoint(...new TextEncoder().encode(JSON.stringify(o))));
const REC = {
  key: '0|dev.jeeta.fixturechat|3|th-905000000001|10123', packageName: 'dev.jeeta.fixturechat', userId: 0, postedAtMs: 1_790_000_000_000, whenMs: 1_790_000_000_000,
  channelId: 'msgs', category: 'msg', isGroupSummary: false, isGroupConversation: false, shortcutId: 'th-905000000001', tag: 'th-905000000001',
  title: 'Kaya', conversationTitle: null, text: 'Merhaba, nasılsınız? 😀', selfDisplayName: 'Ben',
  messages: [{ text: 'Merhaba, nasılsınız? 😀', timeMs: 1_790_000_000_000, sender: 'Kaya', senderKey: '+905000000001' }], extras: { 'android.title': 'Kaya' },
};

describe('parseListenerDump (spec §7.5 option 1)', () => {
  it('reads every record line under the marker, text and emoji intact', () => {
    const dump = `SERVICE dev.jeeta.notiflistener/.JeetaNotificationListener 1a2b pid=4242\n  Client:\n${LISTENER_MARKER} connected=true count=1\nN ${b64(REC)}\n`;
    expect(parseListenerDump(dump)).toEqual({ connected: true, records: [REC] });
  });

  it('reads the client lines as `dumpsys activity service` prints them: indented under "Client:"', () => {
    // ActivityManager copies the service's own dump() output through a pipe that prefixes every line with spaces.
    const dump = `SERVICE dev.jeeta.notiflistener/.JeetaNotificationListener 1a2b pid=4242 user=0\n  Client:\n    ${LISTENER_MARKER} connected=true count=1\n    N ${b64(REC)}\n`;
    expect(parseListenerDump(dump)).toEqual({ connected: true, records: [REC] });
  });

  it('a dump without the marker is unreadable (null), never "no messages"; a disconnected listener says so', () => {
    expect(parseListenerDump('SERVICE dev.jeeta.notiflistener/.JeetaNotificationListener 1a2b pid=4242\n')).toBeNull();
    expect(parseListenerDump(`${LISTENER_MARKER} connected=false count=0\n`)).toEqual({ connected: false, records: [] });
  });

  it('a malformed line makes the whole dump unparsable rather than silently short', () => {
    expect(parseListenerDump(`${LISTENER_MARKER} connected=true count=2\nN ${b64(REC)}\nN %%%\n`)).toBeNull();
    expect(parseListenerDump(`${LISTENER_MARKER} connected=true count=2\nN ${b64(REC)}\n`)).toBeNull();          // count says 2
    expect(parseListenerDump(`${LISTENER_MARKER} connected=true count=1\nN ${b64({ ...REC, userId: 'x' })}\n`)).toBeNull();
  });
});
```

`v2/services/phone/src/adapters/outbound/adb/listener-notification-source.adapter.spec.ts`:

```ts
// v2/services/phone/src/adapters/outbound/adb/listener-notification-source.adapter.spec.ts
import { FakeAdb } from '../../../../test/fakes/fake-adb.fake';
import { LISTENER_COMPONENT, LISTENER_MARKER } from '../../../domain/notifications/parse-listener';
import { ListenerNotificationSource } from './listener-notification-source.adapter';

const b64 = (o: unknown): string => btoa(String.fromCodePoint(...new TextEncoder().encode(JSON.stringify(o))));
const rec = (packageName: string) => ({
  key: `0|${packageName}|1|t|1`, packageName, userId: 0, postedAtMs: 1, whenMs: 1, channelId: null, category: null, isGroupSummary: false,
  isGroupConversation: false, shortcutId: null, tag: null, title: null, conversationTitle: null, text: 'x', selfDisplayName: null, messages: [], extras: {},
});

describe('ListenerNotificationSource', () => {
  it('reads the listener once, read-only (no guard), and keeps only the polled families', async () => {
    const adb = new FakeAdb((args) => (args.join(' ') === `dumpsys activity service ${LISTENER_COMPONENT}`
      ? `${LISTENER_MARKER} connected=true count=2\nN ${b64(rec('com.whatsapp.w4b'))}\nN ${b64(rec('com.android.systemui'))}\n` : { error: 'SPAWN_FAILED' }));
    const r = await new ListenerNotificationSource({ adb }).poll('SER', ['com.whatsapp', 'com.instagram'], 1_000);
    expect(r.ok && r.records.map((x) => x.packageName)).toEqual(['com.whatsapp.w4b']);
    expect(adb.calls).toEqual([{ serial: 'SER', args: ['dumpsys', 'activity', 'service', LISTENER_COMPONENT], guarded: false }]);
  });

  it('no marker, a disconnected listener and an unparsable dump are failures, never an empty list', async () => {
    const answer = { text: '' };
    const adb = new FakeAdb(() => answer.text);
    const src = new ListenerNotificationSource({ adb });
    answer.text = 'SERVICE x\n';
    expect(await src.poll('SER', ['com.whatsapp'], 1_000)).toMatchObject({ ok: false, code: 'MARKER_MISSING' });
    answer.text = `${LISTENER_MARKER} connected=false count=0\n`;
    expect(await src.poll('SER', ['com.whatsapp'], 1_000)).toMatchObject({ ok: false, code: 'DEVICE_UNAVAILABLE' });
    answer.text = `${LISTENER_MARKER} connected=true count=1\nN !!\n`;
    expect(await src.poll('SER', ['com.whatsapp'], 1_000)).toMatchObject({ ok: false, code: 'PARSE_FAILED' });
  });
});
```

`v2/services/phone/test/emulator/listener-source.emulator.spec.ts`:

```ts
// v2/services/phone/test/emulator/listener-source.emulator.spec.ts — the listener app on a real Android: granted by
// `cmd notification allow_listener`, it reports the fixture app's notification verbatim (spec §7.5 option 1).
import { ListenerNotificationSource } from '../../src/adapters/outbound/adb/listener-notification-source.adapter';
import { FIXTURE_PKG } from '../support/fixture-flow';
import { SERIAL, adb, customerWrites, grant, home, launchFixture, waitFor } from './support/emulator';

it('reads a MessagingStyle notification through the listener, keyed by its shortcut', async () => {
  const from = '+905000000003';
  const g = grant('PROBE');
  try { await launchFixture(g); await home(g); await customerWrites(g, from, 'Merhaba, dinleyici 😀'); } finally { g.release(); }
  const source = new ListenerNotificationSource({ adb });
  const record = await waitFor(async () => {
    const r = await source.poll(SERIAL, ['dev.jeeta'], 10_000);
    return r.ok ? (r.records.find((x) => x.shortcutId === `th-${from.slice(1)}`) ?? null) : null;
  }, 'the listener record');
  expect(record).toMatchObject({ packageName: FIXTURE_PKG, userId: 0, title: from });
  expect(record.messages.map((m) => m.text)).toEqual(['Merhaba, dinleyici 😀']);
}, 60_000);
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/notifications/parse-listener src/adapters/outbound/adb/listener-notification-source`
Expected: FAIL with `Cannot find module './parse-listener'` and `Cannot find module './listener-notification-source.adapter'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/notifications/parse-listener.ts`:

```ts
// v2/services/phone/src/domain/notifications/parse-listener.ts — the listener app's dump (spec §7.5 option 1): under
// its marker line, one `N <base64 of UTF-8 JSON>` line per active notification. Pure; every field checked.
import type { NotificationMessage, NotificationRecord } from '@jeeta/contracts';

export const LISTENER_COMPONENT = 'dev.jeeta.notiflistener/.JeetaNotificationListener';
export const LISTENER_MARKER = 'JEETA-LISTENER v1';

const str = (v: unknown): v is string => typeof v === 'string';
const strOrNull = (v: unknown): v is string | null => v === null || typeof v === 'string';
const int = (v: unknown): v is number => typeof v === 'number' && Number.isInteger(v);

function message(v: unknown): NotificationMessage | null {
  if (typeof v !== 'object' || v === null) return null;
  const m = v as Record<string, unknown>;
  if (!str(m['text']) || !(m['timeMs'] === null || int(m['timeMs'])) || !strOrNull(m['sender']) || !strOrNull(m['senderKey'])) return null;
  return { text: m['text'], timeMs: m['timeMs'] as number | null, sender: m['sender'], senderKey: m['senderKey'] };
}

function record(v: unknown): NotificationRecord | null {
  if (typeof v !== 'object' || v === null) return null;
  const r = v as Record<string, unknown>;
  const nullableStrings = ['channelId', 'category', 'shortcutId', 'tag', 'title', 'conversationTitle', 'text', 'selfDisplayName'] as const;
  if (!str(r['key']) || !str(r['packageName']) || !int(r['userId']) || !int(r['postedAtMs']) || !(r['whenMs'] === null || int(r['whenMs']))) return null;
  if (typeof r['isGroupSummary'] !== 'boolean' || typeof r['isGroupConversation'] !== 'boolean') return null;
  if (!nullableStrings.every((k) => strOrNull(r[k]))) return null;
  if (!Array.isArray(r['messages']) || r['messages'].length > 25) return null;
  const messages = r['messages'].map(message);
  if (messages.some((m) => m === null)) return null;
  const extras = r['extras'];
  if (typeof extras !== 'object' || extras === null || !Object.values(extras).every(str)) return null;
  return {
    key: r['key'], packageName: r['packageName'], userId: r['userId'], postedAtMs: r['postedAtMs'], whenMs: r['whenMs'] as number | null,
    channelId: r['channelId'] as string | null, category: r['category'] as string | null, isGroupSummary: r['isGroupSummary'],
    isGroupConversation: r['isGroupConversation'], shortcutId: r['shortcutId'] as string | null, tag: r['tag'] as string | null,
    title: r['title'] as string | null, conversationTitle: r['conversationTitle'] as string | null, text: r['text'] as string | null,
    selfDisplayName: r['selfDisplayName'] as string | null, messages: messages as NotificationMessage[], extras: extras as Record<string, string>,
  };
}

function decodeLine(b64: string): unknown {
  try {
    const bin = atob(b64);
    return JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(Uint8Array.from(bin, (c) => c.charCodeAt(0))));
  } catch {
    return undefined;
  }
}

/** null = unreadable (no marker, a bad line, or fewer lines than the header's count): never "no messages".
 *  `dumpsys activity service` prints the service's dump() under "  Client:" with every line prefixed by spaces, so
 *  lines are compared without their leading whitespace. */
export function parseListenerDump(text: string): { connected: boolean; records: NotificationRecord[] } | null {
  const lines = text.split('\n').map((l) => l.trim());
  const at = lines.findIndex((l) => l.startsWith(LISTENER_MARKER));
  if (at < 0) return null;
  const head = /^JEETA-LISTENER v1 connected=(true|false) count=(\d+)$/.exec(lines[at] ?? '');
  if (head === null) return null;
  const records: NotificationRecord[] = [];
  for (const line of lines.slice(at + 1)) {
    if (!line.startsWith('N ')) continue;
    const r = record(decodeLine(line.slice(2).trim()));
    if (r === null) return null;
    records.push(r);
  }
  if (records.length !== Number(head[2])) return null;
  return { connected: head[1] === 'true', records };
}
```

`v2/services/phone/src/adapters/outbound/adb/listener-notification-source.adapter.ts`:

```ts
// v2/services/phone/src/adapters/outbound/adb/listener-notification-source.adapter.ts — NotificationSource over the
// listener app's dump (spec §7.5 option 1; contracts §6.5(e) "a listener-app adapter"): read-only, no lease.
import type { AdbPort, NotificationPollResult, NotificationSource } from '@jeeta/contracts';
import { LISTENER_COMPONENT, LISTENER_MARKER, parseListenerDump } from '../../../domain/notifications/parse-listener';

export class ListenerNotificationSource implements NotificationSource {
  constructor(private readonly deps: { adb: AdbPort }) {}

  async poll(serial: string, packages: readonly string[], timeoutMs: number): Promise<NotificationPollResult> {
    const r = await this.deps.adb.execOut({ serial, args: ['dumpsys', 'activity', 'service', LISTENER_COMPONENT], timeoutMs, successMarker: LISTENER_MARKER }, null);
    if (!r.ok) {
      const code = r.code === 'MARKER_MISSING' ? 'MARKER_MISSING' : r.code === 'TIMEOUT' ? 'TIMEOUT' : 'DEVICE_UNAVAILABLE';
      return { ok: false, code, message: `listener: ${r.code} ${r.message}`, durationMs: r.durationMs };
    }
    const parsed = parseListenerDump(r.text);
    if (parsed === null) return { ok: false, code: 'PARSE_FAILED', message: 'listener: unparsable dump', durationMs: r.durationMs };
    if (!parsed.connected) return { ok: false, code: 'DEVICE_UNAVAILABLE', message: 'listener: not connected (permission revoked?)', durationMs: r.durationMs };
    return { ok: true, records: parsed.records.filter((x) => packages.some((p) => x.packageName.startsWith(p))), durationMs: r.durationMs };
  }
}
```

`v2/deploy/host/phone/listener-app/AndroidManifest.xml`:

```xml
<?xml version="1.0" encoding="utf-8"?>
<!-- v2/deploy/host/phone/listener-app/AndroidManifest.xml — our notification listener (spec §7.5 option 1): no UI, no
     network permission; it only answers `dumpsys activity service` on the machine's adb connection. -->
<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="dev.jeeta.notiflistener">
  <application android:label="Jeeta notifications" android:allowBackup="false">
    <service android:name=".JeetaNotificationListener" android:exported="true"
        android:permission="android.permission.BIND_NOTIFICATION_LISTENER_SERVICE">
      <intent-filter>
        <action android:name="android.service.notification.NotificationListenerService" />
      </intent-filter>
    </service>
  </application>
</manifest>
```

`v2/deploy/host/phone/listener-app/src/dev/jeeta/notiflistener/JeetaNotificationListener.java`:

```java
// v2/deploy/host/phone/listener-app/src/dev/jeeta/notiflistener/JeetaNotificationListener.java — prints the active
// notifications of the messaging families when `dumpsys activity service` asks (the phone service polls it once a second).
package dev.jeeta.notiflistener;

import android.app.Notification;
import android.app.Person;
import android.os.Bundle;
import android.os.Parcelable;
import android.service.notification.NotificationListenerService;
import android.service.notification.StatusBarNotification;
import android.util.Base64;
import java.io.FileDescriptor;
import java.io.PrintWriter;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

public final class JeetaNotificationListener extends NotificationListenerService {
  private static final String[] FAMILIES = { "com.whatsapp", "com.instagram", "dev.jeeta" };
  private volatile boolean connected;

  @Override public void onListenerConnected() { connected = true; }
  @Override public void onListenerDisconnected() { connected = false; }

  @Override protected void dump(FileDescriptor fd, PrintWriter out, String[] args) {
    List<String> lines = new ArrayList<>();
    if (connected) {
      StatusBarNotification[] active = getActiveNotifications();
      if (active != null) {
        for (StatusBarNotification sbn : active) {
          if (!ofFamily(sbn.getPackageName())) continue;
          try {
            lines.add("N " + Base64.encodeToString(record(sbn).toString().getBytes(StandardCharsets.UTF_8), Base64.NO_WRAP));
          } catch (JSONException e) {
            out.println("JEETA-LISTENER error " + e.getMessage());
            return;                                   // no marker line: the dump is unreadable, never "no messages"
          }
        }
      }
    }
    out.println("JEETA-LISTENER v1 connected=" + connected + " count=" + lines.size());
    for (String line : lines) out.println(line);
    out.flush();
  }

  private static boolean ofFamily(String pkg) {
    for (String f : FAMILIES) if (pkg.startsWith(f)) return true;
    return false;
  }

  private static Object nullable(CharSequence v) { return v == null ? JSONObject.NULL : v.toString(); }

  private static JSONObject record(StatusBarNotification sbn) throws JSONException {
    Notification n = sbn.getNotification();
    Bundle x = n.extras;
    JSONArray messages = new JSONArray();
    Parcelable[] raw = x.getParcelableArray(Notification.EXTRA_MESSAGES);
    if (raw != null) {
      for (int i = Math.max(0, raw.length - 25); i < raw.length; i++) {
        if (!(raw[i] instanceof Bundle)) continue;
        Bundle m = (Bundle) raw[i];
        Person person = m.getParcelable("sender_person");
        CharSequence sender = person != null ? person.getName() : m.getCharSequence("sender");
        messages.put(new JSONObject()
            .put("text", m.getCharSequence("text") == null ? "" : m.getCharSequence("text").toString())
            .put("timeMs", m.containsKey("time") ? m.getLong("time") : JSONObject.NULL)
            .put("sender", nullable(sender))
            .put("senderKey", person != null && person.getKey() != null ? person.getKey() : JSONObject.NULL));
      }
    }
    JSONObject extras = new JSONObject();
    for (String key : x.keySet()) {
      Object v = x.get(key);
      if (key.startsWith("android.") && (v instanceof CharSequence || v instanceof Boolean || v instanceof Number)) extras.put(key, String.valueOf(v));
    }
    return new JSONObject()
        .put("key", sbn.getKey())
        .put("packageName", sbn.getPackageName())
        .put("userId", sbn.getUser().getIdentifier())
        .put("postedAtMs", sbn.getPostTime())
        .put("whenMs", n.when > 0 ? n.when : JSONObject.NULL)
        .put("channelId", nullable(n.getChannelId()))
        .put("category", nullable(n.category))
        .put("isGroupSummary", (n.flags & Notification.FLAG_GROUP_SUMMARY) != 0)
        .put("isGroupConversation", x.getBoolean(Notification.EXTRA_IS_GROUP_CONVERSATION, false))
        .put("shortcutId", nullable(n.getShortcutId()))
        .put("tag", nullable(sbn.getTag()))
        .put("title", nullable(x.getCharSequence(Notification.EXTRA_TITLE)))
        .put("conversationTitle", nullable(x.getCharSequence(Notification.EXTRA_CONVERSATION_TITLE)))
        .put("text", nullable(x.getCharSequence(Notification.EXTRA_TEXT)))
        .put("selfDisplayName", nullable(x.getCharSequence(Notification.EXTRA_SELF_DISPLAY_NAME)))
        .put("messages", messages)
        .put("extras", extras);
  }
}
```

`v2/deploy/host/phone/listener-app/build.sh` — the same tool chain as the fixture app (Task 41), with this directory's
manifest and sources and version `1.0.0`:

```bash
#!/usr/bin/env bash
# v2/deploy/host/phone/listener-app/build.sh — builds dev.jeeta.notiflistener with the SDK's own tools (no Gradle).
# Usage: build.sh <out-dir>   (ANDROID_HOME with build-tools 35.0.0 and platforms;android-34)
set -euo pipefail
: "${ANDROID_HOME:?ANDROID_HOME must point at the Android SDK}"
BT="$ANDROID_HOME/build-tools/35.0.0"
PLATFORM="$ANDROID_HOME/platforms/android-34/android.jar"
HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="$(mkdir -p "${1:?usage: build.sh <out-dir>}" && cd "$1" && pwd)"
rm -rf "$OUT/classes" "$OUT/dex" "$OUT"/*.apk "$OUT/listener.keystore"
mkdir -p "$OUT/classes" "$OUT/dex"
"$BT/aapt2" link -o "$OUT/base.apk" -I "$PLATFORM" --manifest "$HERE/AndroidManifest.xml" \
  --min-sdk-version 28 --target-sdk-version 34 --version-code 1 --version-name 1.0.0
javac --release 11 -encoding UTF-8 -classpath "$PLATFORM" -d "$OUT/classes" $(find "$HERE/src" -name '*.java')
"$BT/d8" --release --min-api 28 --lib "$PLATFORM" --output "$OUT/dex" $(find "$OUT/classes" -name '*.class')
cp "$OUT/base.apk" "$OUT/with-dex.apk"
zip -q -j "$OUT/with-dex.apk" "$OUT/dex/classes.dex"
"$BT/zipalign" -f -p 4 "$OUT/with-dex.apk" "$OUT/aligned.apk"
keytool -genkeypair -keystore "$OUT/listener.keystore" -storepass listener -keypass listener -alias listener \
  -keyalg RSA -keysize 2048 -validity 3650 -dname "CN=Jeeta notification listener" -noprompt >/dev/null 2>&1
"$BT/apksigner" sign --ks "$OUT/listener.keystore" --ks-pass pass:listener --key-pass pass:listener --out "$OUT/notiflistener.apk" "$OUT/aligned.apk"
"$BT/apksigner" verify "$OUT/notiflistener.apk"
echo "$OUT/notiflistener.apk"
```

`v2/services/phone/src/composition/messaging.ts` (Task 37) — add
`import { ListenerNotificationSource } from '../adapters/outbound/adb/listener-notification-source.adapter';` after the
`DumpsysNotificationSource` import, and replace
`source: d.overrides?.notifications ?? new DumpsysNotificationSource({ adb: d.adb, clock: d.clock }),` with
`source: d.overrides?.notifications ?? new ListenerNotificationSource({ adb: d.adb }),   // D-NOTIF-SOURCE = listener-app (Task 43)`.

`v2/services/phone/test/emulator/run-lane.sh` (Task 41) — insert after the line `"$PINNED_ADB" -s "$SERIAL" install -r "$ADBKEYBOARD_APK"`:

```bash
"$PINNED_ADB" -s "$SERIAL" install -r "$LISTENER_APK"
"$PINNED_ADB" -s "$SERIAL" shell cmd notification allow_listener dev.jeeta.notiflistener/.JeetaNotificationListener
```

and add `"${LISTENER_APK:?}"` to its first `: …` line. `.github/workflows/v2-ci.yml`, job `emulator` (Task 41) — in the
step "Fixture app …" append the two lines
`bash deploy/host/phone/listener-app/build.sh "$RUNNER_TEMP/listener-app"` and
`echo "LISTENER_APK=$RUNNER_TEMP/listener-app/notiflistener.apk" >> "$GITHUB_ENV"`, and in the step "Does this run
change the phone service?" replace `git diff --quiet "$BASE" HEAD -- services/phone deploy/host/phone/appium` with
`git diff --quiet "$BASE" HEAD -- services/phone deploy/host/phone/appium deploy/host/phone/listener-app` (the job always
runs; only its change detection learns the listener's directory).

`v2/docs/runbooks/phone-messaging.md` (Task 42) — insert before `## 2. What the Telefon screen tells you`:

````markdown
## 1b. The notification listener (this phone's dump does not carry the messages)

Build it once on any machine with the Android SDK (`bash v2/deploy/host/phone/listener-app/build.sh /tmp/listener`),
copy `notiflistener.apk` to the machine, then as `jeeta-phone`:

```bash
sudo -u jeeta-phone /opt/jeeta-phone/android-sdk/platform-tools/adb -L tcp:127.0.0.1:5037 install -r notiflistener.apk
sudo -u jeeta-phone /opt/jeeta-phone/android-sdk/platform-tools/adb -L tcp:127.0.0.1:5037 shell cmd notification allow_listener dev.jeeta.notiflistener/.JeetaNotificationListener
```

The second command must print nothing. If the phone refuses it, stop and tell the developer (the spec's option 2 is a
decision for you, not a fix). The board's `phone.notif-poll` turns green within a few seconds. A rebuilt listener has a
new signing key: uninstall the old one first (`… uninstall dev.jeeta.notiflistener`) and grant again.
````

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/notifications/parse-listener src/adapters/outbound/adb/listener-notification-source && pnpm exec tsc -b services/phone && pnpm arch:test phone-`
Expected: `Tests: 6 passed` for the two files; `tsc` prints nothing; the phone arch rules pass. Then the emulator lane
(Task 41 Step 4, with the listener built): `listener-source.emulator.spec.ts` passes; the lane prints `Tests: 18 passed, 18 total`.

- [ ] **Step 5: Commit**

```bash
git add v2/deploy/host/phone/listener-app v2/services/phone/src/domain/notifications/parse-listener.ts v2/services/phone/src/domain/notifications/parse-listener.spec.ts \
  v2/services/phone/src/adapters/outbound/adb/listener-notification-source.adapter.ts v2/services/phone/src/adapters/outbound/adb/listener-notification-source.adapter.spec.ts \
  v2/services/phone/src/composition/messaging.ts v2/services/phone/test/emulator v2/docs/runbooks/phone-messaging.md .github/workflows/v2-ci.yml \
  && git commit -m "feat(v2-phone): read notifications through our listener app where the dump lacks them"
```

### Task 44: Contingency — a slower notification poll (`D-NOTIF-POLL-1HZ` = `no`)

**Run only when** Task 1's gate printed `BRANCH D-NOTIF-POLL-1HZ no` (experiment 1's p95 of one dump call was above
400 ms, or a call failed). Otherwise skip to Task 45.

**Files:**
- Create: `v2/tools/experiments-gate/limits.mjs`
- Modify: `docs/v2/contracts.md` (the `phone/constants.ts` block), then `pnpm contracts:extract`
- Modify: `v2/services/phone/src/domain/health/messaging-evaluators.ts` (Task 37)
- Test: `v2/services/phone/src/domain/health/messaging-evaluators.spec.ts` (Task 37)

**Interfaces:**
- Consumes: experiment 1's report in `docs/v2/device-experiments.md` (its `p95` criterion row, observed value in ms).
- Produces: `PHONE_LIMITS.notifPollIntervalMs` = that p95 rounded up to a multiple of 250 ms; `NOTIF_LAST_OK_DOWN_MS` = `max(5_000, 5 × notifPollIntervalMs)`.

Plan 05's decision table: "`no`: plan 11 polls at the measured p95 rounded up to 250 ms and records the change of spec
§9.1". The ticker of Task 37 already reads `PHONE_LIMITS.notifPollIntervalMs`; the heartbeat check stays a 1 s memory
read (its catalog cadence is unchanged), but its "down" threshold must allow five missed polls at the new interval.

- [ ] **Step 1: Write the failing test**

Append to the `describe` of `v2/services/phone/src/domain/health/messaging-evaluators.spec.ts`, and add
`import { PHONE_LIMITS } from '@jeeta/contracts';` and `NOTIF_LAST_OK_DOWN_MS` to the import from `./messaging-evaluators`:

```ts
// v2/services/phone/src/domain/health/messaging-evaluators.spec.ts (addition: Task 44)
  it('the poll interval is the measured p95 rounded up to 250 ms, and the check tolerates five missed polls', () => {
    expect(PHONE_LIMITS.notifPollIntervalMs % 250).toBe(0);
    expect(PHONE_LIMITS.notifPollIntervalMs).toBeGreaterThan(1_000);
    expect(NOTIF_LAST_OK_DOWN_MS).toBe(Math.max(5_000, 5 * PHONE_LIMITS.notifPollIntervalMs));
    const m = { gated: false, lagMs: 10, notifUnrouted: 0, notifUnkeyed: 0, notifIgnored: 0, lastError: null };
    expect(evaluateNotifPoll({ ...m, lastOkAgeMs: NOTIF_LAST_OK_DOWN_MS }).state).toBe('up');
    expect(evaluateNotifPoll({ ...m, lastOkAgeMs: NOTIF_LAST_OK_DOWN_MS + 1 }).state).toBe('down');
  });
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/health/messaging-evaluators`
Expected: FAIL — `NOTIF_LAST_OK_DOWN_MS` is not exported, and `notifPollIntervalMs` is still `1000`.

- [ ] **Step 3: Implement**

`v2/tools/experiments-gate/limits.mjs` (shared with Task 47; create it once):

```js
#!/usr/bin/env node
// v2/tools/experiments-gate/limits.mjs — the numbers plan 11's contingencies (Tasks 44, 47) take from the owner's
// experiment reports in docs/v2/device-experiments.md (plan 05's toMarkdown format: criteria rows, decision lines).
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const doc = readFileSync(join(import.meta.dirname, '..', '..', '..', 'docs', 'v2', 'device-experiments.md'), 'utf8');
const cells = (row) => row.split(/(?<!\\)\|/).slice(1, -1).map((c) => c.trim());
// experiment 1: `| poll duration p95 | ≤ 400 ms | 437 ms (p50 …) | no |` → rounded up to 250 ms, never under 1,250 ms
const p95Row = doc.split('\n').find((l) => l.startsWith('| poll duration p95 |'));
const p95 = p95Row === undefined ? NaN : Number(/^(\d+) ms/.exec(cells(p95Row)[2] ?? '')?.[1]);
console.log(Number.isFinite(p95) ? `  notifPollIntervalMs: ${Math.max(1_250, Math.ceil(p95 / 250) * 250)},` : '  notifPollIntervalMs: — (no experiment 1 p95 row)');
// experiment 2: `- \`D-NOTIF-LONG-TEXT-CHARS-WA\`: \`700\`` and the -IG twin → the smaller one
const decision = (key) => new RegExp('^- `' + key + '`: `(\\d+)`$', 'm').exec(doc)?.[1];
const chars = ['WA', 'IG'].map((t) => Number(decision(`D-NOTIF-LONG-TEXT-CHARS-${t}`))).filter((n) => Number.isFinite(n) && n >= 1);   // 0 = no text in the dump (Task 43), not a limit
console.log(chars.length > 0 ? `  notificationTextLimit: ${Math.min(...chars)},` : '  notificationTextLimit: — (no experiment 2 decision)');
```

Run from `v2/`: `node tools/experiments-gate/limits.mjs` — it prints, for example, `  notifPollIntervalMs: 1500,`.
In `docs/v2/contracts.md`, block `// v2/libs/contracts/src/phone/constants.ts`, replace the line `  notifPollIntervalMs: 1_000,`
with the printed `notifPollIntervalMs` line followed by the comment `// D-NOTIF-POLL-1HZ = no (plan 11 Task 44, C11-18)`,
then run `pnpm contracts:extract`.

In `v2/services/phone/src/domain/health/messaging-evaluators.ts` add `PHONE_LIMITS` to the `@jeeta/contracts` import
and replace the line `const NOTIF_LAST_OK_DOWN_MS = 5_000;            // phone.notif-poll: lastOkAgeMs > 5000` with:

```ts
// v2/services/phone/src/domain/health/messaging-evaluators.ts (addition: Task 44)
/** phone.notif-poll: down after five missed polls, never sooner than 5 s (contracts §6.5(f); D-NOTIF-POLL-1HZ = no). */
export const NOTIF_LAST_OK_DOWN_MS = Math.max(5_000, 5 * PHONE_LIMITS.notifPollIntervalMs);
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm contracts:check && pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/health && pnpm exec tsc -b services/phone`
Expected: `contracts:check` reports the generated files in sync; `src/domain/health` passes with `Tests: 9 passed, 9 total`
(plan 05's 6 evaluator cases, Task 37's 2 and this one); `tsc` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/tools/experiments-gate/limits.mjs docs/v2/contracts.md v2/libs/contracts/src v2/services/phone/src/domain/health \
  && git commit -m "feat(v2-phone): poll notifications at the measured p95 where 1 Hz is not reachable"
```

### Task 45: Contingency — the dump has no reliable header (`D-NOTIF-DUMP-MARKER` = `NOT_CONFIRMED`)

**Run only when** Task 1's gate printed `BRANCH D-NOTIF-DUMP-MARKER NOT_CONFIRMED` (experiment 1 saw a dump without
`Current Notification Manager state`). Otherwise skip to Task 46.

**Files:**
- Modify: `docs/v2/device-experiments.md` (the Concern line), then run Task 43
- Test: `v2/services/phone/test/setup/plan11-setup.spec.ts` (Task 1)

**Interfaces:**
- Consumes: Task 43 (the listener app and `ListenerNotificationSource`).
- Produces: the recorded Concern; the listener as the inbound source.

Plan 05's decision table: "`NOT_CONFIRMED`: the reader cannot tell 'no messages' from 'unreadable' — plan 11 records a
Concern before building it". Treating a dump without the header as readable would turn every failed read into "no
messages" — the silent loss Review Focus 2 forbids — and no other literal of the dump is proven on that phone. The
listener app of Task 43 prints a marker of our own, so it is the source.

- [ ] **Step 1: Write the failing test**

Append to `v2/services/phone/test/setup/plan11-setup.spec.ts`:

```ts
// v2/services/phone/test/setup/plan11-setup.spec.ts (addition: Task 45)
it('D-NOTIF-DUMP-MARKER = NOT_CONFIRMED: the Concern is recorded and the listener app is the inbound source', () => {
  const doc = readFileSync(join(__dirname, '..', '..', '..', '..', '..', 'docs', 'v2', 'device-experiments.md'), 'utf8');
  expect(doc).toContain('Concern (plan 11 Task 45): the notification dump has no reliable header on this phone; inbound is read through the listener app.');
  const messaging = readFileSync(join(__dirname, '..', '..', 'src', 'composition', 'messaging.ts'), 'utf8');
  expect(messaging).toContain('new ListenerNotificationSource({ adb: d.adb })');
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/setup/plan11-setup`
Expected: FAIL — the Concern line is missing.

- [ ] **Step 3: Implement**

Append under "Experiment 1" in `docs/v2/device-experiments.md` the line
`Concern (plan 11 Task 45): the notification dump has no reliable header on this phone; inbound is read through the listener app.`
Then execute Task 43 in full (its condition is met through this task).

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/setup/plan11-setup`
Expected: PASS, including the new case.

- [ ] **Step 5: Commit**

```bash
git add docs/v2/device-experiments.md v2/services/phone/test/setup/plan11-setup.spec.ts \
  && git commit -m "docs(v2-phone): record that this phone's notification dump has no reliable header"
```

### Task 46: Contingency — exact package filters (`D-NOTIF-FILTER-SUBSTRING` = `not-observed`)

**Run only when** Task 1's gate printed `BRANCH D-NOTIF-FILTER-SUBSTRING not-observed` (experiment 2 did not see
`dumpsys notification p com.whatsapp` return the business app's records). Otherwise skip to Task 47.

**Files:**
- Modify: `docs/v2/contracts.md` (the `phone/enums.ts` block), then `pnpm contracts:extract`
- Test: `v2/services/phone/src/application/observations/notification-reader.spec.ts` (Task 23)

**Interfaces:**
- Consumes: `PHONE_PACKAGES`, `NOTIFICATION_PACKAGE_FAMILIES` (`@jeeta/contracts`).
- Produces: `NOTIFICATION_PACKAGE_FAMILIES` = the four exact packages; one dump per package per poll.

Spec §7.5 "Gelen mesaj": "dökümün paket süzgeci alt dizi eşlemesi gibi davranır … 2. deney doğrular". When it does
not, a family filter misses the business app; the reader polls every exact package instead (four calls per poll —
experiment 1's p95 is per call, so Task 44 may apply too). Routing stays the exact `(package, user)` pair.

- [ ] **Step 1: Write the failing test**

Append to the `describe` of `v2/services/phone/src/application/observations/notification-reader.spec.ts`, and add
`NOTIFICATION_PACKAGE_FAMILIES, PHONE_PACKAGES` to its `@jeeta/contracts` import:

```ts
// v2/services/phone/src/application/observations/notification-reader.spec.ts (addition: Task 46)
  it('the dump filter is exact on this phone: every package of the four is polled by name (D-NOTIF-FILTER-SUBSTRING)', () => {
    expect([...NOTIFICATION_PACKAGE_FAMILIES].sort()).toEqual([...PHONE_PACKAGES].sort());
  });
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/observations/notification-reader`
Expected: FAIL — `['com.instagram', 'com.whatsapp']` is not the four packages.

- [ ] **Step 3: Implement**

In `docs/v2/contracts.md`, block `// v2/libs/contracts/src/phone/enums.ts`, replace
`export const NOTIFICATION_PACKAGE_FAMILIES = ['com.whatsapp', 'com.instagram'] as const;` with
`export const NOTIFICATION_PACKAGE_FAMILIES = PHONE_PACKAGES;   // D-NOTIF-FILTER-SUBSTRING = not-observed (plan 11 Task 46): one dump per exact package`,
and record the change as C11-19 of this plan. Run `pnpm contracts:extract`.

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm contracts:check && pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/observations src/adapters/outbound/adb && pnpm exec tsc -b services/phone`
Expected: in sync; the reader and adapter suites pass (the dumpsys source already loops over whatever list it gets); `tsc` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add docs/v2/contracts.md v2/libs/contracts/src v2/services/phone/src/application/observations/notification-reader.spec.ts \
  && git commit -m "feat(v2-phone): poll each messaging package by name where the dump filter is exact"
```

### Task 47: Contingency — the notification cuts text below 1,024 characters (`D-NOTIF-LONG-TEXT-CHARS-*` < 1024)

**Run only when** Task 1's gate printed `BRANCH D-NOTIF-LONG-TEXT-CHARS-WA <n>` or the `-IG` twin with `n` below
`1024` and at least `1` (experiment 2 sent a longer text and the dump carried only `n` characters). `0` means the dump
carried no text at all: that is `D-NOTIF-SOURCE` = `listener-app` (Task 43), never a limit of 0 — a limit of 0 would
mark every message as cut. Otherwise skip to Task 48. `limits.mjs` below ignores a recorded `0`.

**Files:**
- Create (unless Task 44 did): `v2/tools/experiments-gate/limits.mjs`
- Modify: `docs/v2/contracts.md` (the `phone/constants.ts` block), then `pnpm contracts:extract`
- Modify: `v2/services/phone/src/domain/observations/text.ts` (Task 4), `v2/services/phone/src/domain/reconcile/triggers.ts` (Task 5)
- Test: `v2/services/phone/src/domain/reconcile/triggers.spec.ts` (Task 5)

**Interfaces:**
- Consumes: the recorded `D-NOTIF-LONG-TEXT-CHARS-WA` and `-IG`.
- Produces: `PHONE_LIMITS.notificationTextLimit` = the smaller recorded number; "may be truncated" = length **≥** the limit.

Spec §7.5 "Uzlaştırma": a text of exactly 1,024 characters may be cut and triggers a thread read. With a lower and
per-app limit, one limit for both apps works only as a lower bound: any text at least that long may be cut. More
reads, never a missed cut (a thread read is the reconciliation the spec already allows).

- [ ] **Step 1: Write the failing test**

In `v2/services/phone/src/domain/reconcile/triggers.spec.ts` (Task 5): add `import { PHONE_LIMITS } from '@jeeta/contracts';`
as its second line, and replace the case `it('1,023 characters is not a cut text; 24 messages are not full', …);` (its
three lines) with:

```ts
// v2/services/phone/src/domain/reconcile/triggers.spec.ts (addition: Task 47)
  it('one character under the limit is not a cut text; 24 messages are not full', () => {
    const under = 'a'.repeat(PHONE_LIMITS.notificationTextLimit - 1);
    expect(reconcileTriggers({ messages: [msg(under), ...Array.from({ length: 23 }, () => msg('x'))], oldestEntryContinuesLedger: true, vanishedUnseen: false, weakIdentity: false })).toEqual([]);
  });
  it('a text at or above the recorded limit may be cut, whichever app cut it (D-NOTIF-LONG-TEXT-CHARS below 1024)', () => {
    expect(PHONE_LIMITS.notificationTextLimit).toBeLessThan(1_024);
    const quiet = { oldestEntryContinuesLedger: true, vanishedUnseen: false, weakIdentity: false };
    expect(reconcileTriggers({ ...quiet, messages: [msg('a'.repeat(PHONE_LIMITS.notificationTextLimit))] })).toEqual(['TRUNCATED_TEXT']);
    expect(reconcileTriggers({ ...quiet, messages: [msg('a'.repeat(1_024))] })).toEqual(['TRUNCATED_TEXT']);
  });
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/reconcile`
Expected: FAIL — the limit is still `1024`, and a longer text does not trigger.

- [ ] **Step 3: Implement**

If Task 44 did not run, create `v2/tools/experiments-gate/limits.mjs` exactly as in Task 44 Step 3. Run from `v2/`:
`node tools/experiments-gate/limits.mjs` — it prints, for example, `  notificationTextLimit: 700,`. In
`docs/v2/contracts.md`, block `// v2/libs/contracts/src/phone/constants.ts`, replace the line
`  notificationTextLimit: 1_024,            // a text of exactly this length may be cut → TRUNCATED_TEXT` with the printed
line followed by the comment `// D-NOTIF-LONG-TEXT-CHARS (plan 11 Task 47, C11-20): this long or longer may be cut`, then
run `pnpm contracts:extract`.
In `v2/services/phone/src/domain/observations/text.ts` replace
`export const isNotificationTruncated = (text: string): boolean => [...text].length === PHONE_LIMITS.notificationTextLimit;` with
`export const isNotificationTruncated = (text: string): boolean => [...text].length >= PHONE_LIMITS.notificationTextLimit;`;
in `v2/services/phone/src/domain/reconcile/triggers.ts` replace
`[...m.text].length === PHONE_LIMITS.notificationTextLimit` with `[...m.text].length >= PHONE_LIMITS.notificationTextLimit`.

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm contracts:check && pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain && pnpm exec tsc -b services/phone`
Expected: in sync; every domain suite passes; `tsc` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/tools/experiments-gate docs/v2/contracts.md v2/libs/contracts/src v2/services/phone/src/domain \
  && git commit -m "feat(v2-phone): treat any text at the phone's notification limit as possibly cut"
```

### Task 48: Verification — the plan's goal end to end

**Files:**
- None created. This task runs every gate of the plan, the owner's checks, and opens the pull request.

**Interfaces:**
- Consumes: everything of Tasks 1–42, and of each contingency 43–47 whose condition held.
- Produces: a green branch `feat/v2-11-phone-messaging-core`, the pull request, experiment 8 recorded on the fixture app.

- [ ] **Step 1: The experiment gate and the contingencies**

Run from `v2/`: `node tools/experiments-gate/check-device-experiments.mjs`
Expected: twelve `BRANCH …` lines and exit code 0; for every row of Task 1's table whose condition the printed values
meet, that task's commit is on the branch (`git log --oneline main..HEAD` shows it).

- [ ] **Step 2: Clean install and the workspace gates**

Run from `v2/`:

```bash
pnpm install --frozen-lockfile && pnpm generate && pnpm check:catalog && pnpm contracts:check && pnpm build && pnpm typecheck && pnpm lint \
  && pnpm arch && pnpm arch:test
```

Expected: `Lockfile is up to date`; `catalog check OK (…)` (now with `webdriverio`, `pngjs`, `jpeg-js`, `@types/pngjs`);
the generated contracts in sync; build, type-check and `eslint .` silent; `✔ no dependency violations found`; the
architecture lane green, including `phone-adb-calls.arch.spec.ts` (6), `phone-messaging.arch.spec.ts` (4), plan 01c's
`phone-send-tap.arch.spec.ts` (Send selectors only in `domain/apps/*/selectors.ts` and `send-tap.ts`) and
`console-safe-links.arch.spec.ts`.

- [ ] **Step 3: Unit lanes**

Run from `v2/`: `pnpm --filter @jeeta/phone test && pnpm --filter @jeeta/console test && pnpm --filter @jeeta/console build`
Expected: both test runs end with `0 failed` and no skipped test (plan 01c's reporter fails a skip); among them every
suite this plan names: domain (Tasks 2–9), the lease (13), the adapters (14–17, 34), ingestion (18), the flow runner
(21: "permit deny, halt, unreadable halt and permit timeout each send nothing and clear the compose field", "an
interruption after TAP_INTENDED settles UNCONFIRMED and never taps twice", "a chat whose header number differs settles
RECIPIENT_MISMATCH with zero taps"), restart recovery (22), the reader (23), the follow-ups and reconcile (24–25), the
intents (26–27, with "stop() waits for a woken run"), erasure (28, three cases), the evaluators and the check
definitions (37: `Tests: 4 passed`), and the console's `src/phone` (`Tests: 15 passed`); Vite prints `✓ built in`.

- [ ] **Step 4: Contract and component lane (Docker: PostgreSQL 16.15, NATS 2.15)**

Run from `v2/`: `pnpm --filter @jeeta/phone test:contract`
Expected: `0 failed` — the repository suites `[memory]` and `[postgres]` (Tasks 11–12, 28), the channel-gateway laws
against the composed service (`L1` … `L14`: 14 passed, Task 39), the messaging component test (4 passed, Task 40), and
plan 05's liveness component test and NATS permissions, unchanged.

- [ ] **Step 5: Migration round trip**

Run Task 1 Step 4's block again from `v2/services/phone`.
Expected, in order: `1`; `reverted 20261003110000_intent_canary_counted` then `0`; `second down: no-op`; `1`;
`parity OK`; `round trip OK for phone`; `jeeta-v2-11-pg`.

- [ ] **Step 6: Emulator lane**

Locally (Task 41 Step 4) or in CI: the `v2-ci / emulator` job (the job `emulator` of `.github/workflows/v2-ci.yml`, shown
by GitHub as `v2 CI / emulator`) is green on the branch and printed `emulator lane required: v2/services/phone changed`.
Expected: `Tests: 17 passed, 17 total` (18 with Task 43's listener suite): plan 05's adb suite (8), both UI drivers (4),
the notification source (1), the quoting law (2), the fallback drill (2).

- [ ] **Step 7: Scope and hygiene checks**

Run from the repository root:

```bash
grep -rnE "com\.whatsapp[^\"']*:id/|com\.instagram[^\"']*:id/" v2/services/phone/src --include='*.ts'; echo "real-app selector hits: $?"
grep -rn "PRODUCTION_FLOWS: ReadonlyArray<FlowEntry> = \[\];" v2/services/phone/src/composition/flows.ts | wc -l
git status --short desktop/ backend/ frontend/ | wc -l
git log --format=%B main..HEAD | grep -ciE 'co-authored|generated with|claude|anthropic'
grep -rlE '\+90 ?5[0-9]{2} ?[0-9]{3} ?[0-9]{2} ?[0-9]{2}' v2/services/phone v2/console/src | xargs grep -hoE '\+90 ?5[0-9]{2} ?[0-9]{3} ?[0-9]{2} ?[0-9]{2}' | sort -u | grep -vcE '^\+90 ?500 ?000 ?00 ?[0-9]{2}$'
```

Expected: no line before `real-app selector hits: 1` (no WhatsApp or Instagram selector exists — plans 12/13); `1`
(production ships no app flow); `0` (v1 untouched); `0` (no AI trailer or marker in any commit); `0` (every Turkish
mobile number in the tests is in the synthetic `+90 500 000 00 xx` range, spec §10.6).

- [ ] **Step 8: Supervision is part of done**

With the branch deployed to the machine (plan 10's `update.sh`) and the phone attached, the owner checks on the board
and the Telefon screen:

1. The heartbeat carries `phone.intents`, `phone.inbound-forward`, `phone.evidence-store`, and per device
   `phone.ui-automation`, `phone.ui-roundtrip`, `phone.notif-poll`, `phone.lease`, `phone.security-dialog`, and per
   registered account `phone.app`, `phone.app-version`, `phone.unknown-dialog` (+ `phone.probe-marker`, `phone.channel`
   for business accounts) — none red with the phone idle; the monitor's catalog grades them (contracts §8.11).
2. Every registered account shows **yalnız insan** with "uygulama sürücüsü yok" behaviour: inbound messages arrive in
   Konuşmalar with channel mode HUMAN_ONLY, and the AI never sends from the phone (no driver, C11-2).
3. The runbook's manual checks 1 (notification text), 2 (erasure) and 4 (muted) of `v2/docs/runbooks/phone-messaging.md` §5.
4. `docs/v2/device-experiments.md` holds experiment 8's emulator row (Task 42 Step 4).

- [ ] **Step 9: Open the pull request**

```bash
git push -u origin feat/v2-11-phone-messaging-core
gh pr create --base main --title "v2 phone: messaging core (plan 11)" \
  --body "Plan 11: fenced device lease, intents and journal, notification reader, observation ledger, version gate, evidence, Telefon screen; proven on the fixture app (contract laws, component test, emulator lane with the fallback drill)."
```

Expected: the PR URL; CI green (type-check, lint, architecture, unit, contract, migration, console, emulator). The PR
body carries no AI trailer or marker.

**Deliberately not in this plan:**

- The WhatsApp Business and Instagram app drivers (`AppFlow`s, selectors, driver data, `PRODUCTION_FLOWS` entries),
  their probe apps, the canary on the real apps and the real-app fallback drill — plans 12 (Instagram) and 13
  (WhatsApp). Until then every registered account is HUMAN_ONLY (C11-2).
- Detecting a single muted chat inside an app (its mute icon on the app's own chat list): driver data of plans 12 and 13,
  which set `threads.muted` and the account's `muted`. Plan 11 records only the app-level switch (Android's
  `AppSettings … importance=NONE`, Task 29).
- The L3 recovery rungs (`RESTART_ADB_SERVER`, `USB_REAUTHORIZE`, `USB_POWER_CYCLE`, `REBOOT_DEVICE`) and the ticker
  `phone.recovery-ladder`: `device-recover` answers `PHONE_RECOVERY_UNAVAILABLE {reason: 'LADDER_NOT_BUILT'}` (C11-8) — plan 14.
- The phone probe scenario of the monitor (`v2.phone.cmd.probe-send` is served here; the monitor's scenario and its
  schedule are plans 12–13), and the agent's reply on phone channels (plan 08 is channel-agnostic; plans 12–13 enable
  AUTO per account).
- The spec's inbound option (2) (the chat list polled every 15 s under the lease, B4 relaxed to ≤ 20 s): an owner's
  decision if the listener permission is refused (Task 43), not built here.
- The 72-hour soak, the power-loss drill and the clean-machine drill — plan 14.
