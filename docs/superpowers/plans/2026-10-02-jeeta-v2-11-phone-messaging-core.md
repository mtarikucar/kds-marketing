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

### Task 1: Branch, the experiment gate, the contract additions, the pins and the canary column

**Files:**
- Modify: `docs/v2/contracts.md` (Contract additions C11-1 … C11-17, C11-21 … C11-23; C11-18 … C11-20 belong to Tasks 44, 46, 47), then regenerate `v2/libs/contracts/src/**` with `pnpm contracts:extract`
- Modify: `v2/pnpm-workspace.yaml` (catalog), `v2/services/phone/package.json`, `v2/services/phone/prisma/schema.prisma`
- Create: `v2/services/phone/prisma/migrations/20261003110000_intent_canary_counted/migration.sql`, `down.sql`
- Create: `v2/tools/experiments-gate/check-device-experiments.mjs`
- Test: `v2/services/phone/test/setup/plan11-setup.spec.ts`

**Interfaces:**
- Consumes: `docs/v2/device-experiments.md` (plan 05 Task 26: decision table rows `| \`D-…\` | <set by> | <values> | <decides> | <read by> | <recorded value> |`); `pnpm contracts:extract` / `pnpm contracts:check` (plan 01a A8); `PHONE_OUTCOME_DETAILS` from `@jeeta/contracts`; the phone baseline migration `20261002000000_baseline` (plan 05 Task 2); `jeeta-migration-roundtrip` (plan 01b, contracts §3.4).
- Produces: branch `feat/v2-11-phone-messaging-core`; `PHONE_OUTCOME_DETAILS` containing `'NO_DRIVER'`; catalog entries `pngjs: 7.0.0`, `jpeg-js: 0.4.4`, `'@types/pngjs': 6.0.5`; column `intents."canaryCountedAt"`; the gate script `node tools/experiments-gate/check-device-experiments.mjs` (prints one `BRANCH <key> <value>` line per key plan 11 reads — twelve, each `-WA`/`-IG` twin on its own line, read from the experiment's decision line `- \`<key>\`: \`<value>\`` and else from the table's "Recorded value" cell — and exits 1 while any is `—`).

- [ ] **Step 0: Branch and the experiment gate (PLAN-RULES 17)**

Run from the repository root (plans 01a, 01b, 01c, 03, 04, 05 and 07 are merged into `main`; plan 05's Task 26 step 6
has recorded the owner's runs):

```bash
git switch main && git pull --ff-only && git switch -c feat/v2-11-phone-messaging-core
```

Expected: `Switched to a new branch 'feat/v2-11-phone-messaging-core'`.

Create `v2/tools/experiments-gate/check-device-experiments.mjs`:

```js
#!/usr/bin/env node
// v2/tools/experiments-gate/check-device-experiments.mjs — plan 11's gate on docs/v2/device-experiments.md (plan 05
// Task 26). Prints the recorded branch of every key plan 11 reads, one line per key (the WhatsApp and Instagram twins
// separately); exits 1 while any of them is still `—` (spec §7.5 "Kim, ne zaman": if the owner deferred the risk
// acceptance, experiments 2–6 run at the start of plan 11).
// A key's value is read from the decision line its experiment printed (`- \`D-…\`: \`<value>\``, plan 05 toMarkdown) —
// exact per key — and only when there is none from the decision table's "Recorded value" cell (a twin row such as
// `D-NOTIF-TEXT-IN-DUMP-WA`, `-IG` holds both apps in one cell, which cannot tell them apart).
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const doc = readFileSync(join(import.meta.dirname, '..', '..', '..', 'docs', 'v2', 'device-experiments.md'), 'utf8');
const KEYS = [
  'D-NOTIF-DUMP-MARKER', 'D-NOTIF-POLL-1HZ', 'D-NOTIF-SOURCE', 'D-NOTIF-FILTER-SUBSTRING',
  'D-NOTIF-TEXT-IN-DUMP-WA', 'D-NOTIF-TEXT-IN-DUMP-IG', 'D-NOTIF-TIME-IN-DUMP-WA', 'D-NOTIF-TIME-IN-DUMP-IG',
  'D-NOTIF-STABLE-ID-WA', 'D-NOTIF-STABLE-ID-IG', 'D-NOTIF-LONG-TEXT-CHARS-WA', 'D-NOTIF-LONG-TEXT-CHARS-IG',
];
const cells = (row) => row.split(/(?<!\\)\|/).slice(1, -1).map((c) => c.trim());
const unquote = (v) => v.replace(/`/g, '').trim();
const escape = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

function decisionLine(key) {
  const m = new RegExp('^- `' + escape(key) + '`: `([^`]*)`\\s*$', 'm').exec(doc);
  return m === null ? null : m[1].trim();
}
function tableCell(key) {
  const twin = /-(WA|IG)$/.exec(key);
  const wa = twin === null ? key : key.replace(/-(WA|IG)$/, '-WA');
  const row = doc.split('\n').find((l) => {
    if (!l.startsWith('| `')) return false;
    const first = cells(l)[0] ?? '';
    return first.includes('`' + key + '`') || (twin !== null && twin[1] === 'IG' && first.includes('`' + wa + '`') && first.includes('`-IG`'));
  });
  return row === undefined ? null : unquote(cells(row)[5] ?? '');
}

let missing = 0;
for (const key of KEYS) {
  const value = decisionLine(key) ?? tableCell(key) ?? '';
  const recorded = value === '' ? '—' : value;
  if (recorded === '—') missing++;
  console.log(`BRANCH ${key} ${recorded}`);
}
if (missing > 0) {
  console.log(`${missing} key(s) not recorded: run plan 05 Tasks 23–26 (experiments 1–6) first`);
  process.exit(1);
}
```

Run from `v2/`: `node tools/experiments-gate/check-device-experiments.mjs`

Expected: twelve `BRANCH …` lines (the WhatsApp and Instagram twins of a key on lines of their own) and exit 0. If it
exits 1 the owner has not recorded the experiments yet: stop here and run plan 05 Tasks 23–26 (after the risk acceptance,
runbook `v2/docs/runbooks/phone-setup.md` §7–§9), then start again. The recorded values decide which contingency tasks
of part 4 run (each begins with its condition):

| Recorded | Task |
|---|---|
| `D-NOTIF-SOURCE` = `listener-app` | Task 43 |
| `D-NOTIF-POLL-1HZ` = `no` | Task 44 |
| `D-NOTIF-DUMP-MARKER` = `NOT_CONFIRMED` | Task 45 |
| `D-NOTIF-FILTER-SUBSTRING` = `not-observed` | Task 46 |
| `D-NOTIF-LONG-TEXT-CHARS-WA` or `-IG` below `1024` (and at least `1`) | Task 47 |

`D-NOTIF-TEXT-IN-DUMP-*`, `D-NOTIF-TIME-IN-DUMP-*` and `D-NOTIF-STABLE-ID-*` need no task here: the parser reads
`android.messages` and falls back to `android.text`, matching uses the exact time when the record has one and the
screen minute otherwise, and the thread key is the driver's `threadKeyOf` (C11-9) — plans 12 and 13 set it per app.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/setup/plan11-setup.spec.ts`:

```ts
// v2/services/phone/test/setup/plan11-setup.spec.ts — plan 11's pins, its contract change and its migration pair.
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { PHONE_OUTCOME_DETAILS } from '@jeeta/contracts';

const SERVICE = join(__dirname, '..', '..');
const V2 = join(SERVICE, '..', '..');
const read = (p: string): string => readFileSync(p, 'utf8');

describe('plan 11 set-up', () => {
  it('pins the evidence libraries exactly in the catalog (C11-1, PLAN-RULES 14)', () => {
    const ws = read(join(V2, 'pnpm-workspace.yaml'));
    expect(ws).toMatch(/^ {2}pngjs: 7\.0\.0$/m);
    expect(ws).toMatch(/^ {2}jpeg-js: 0\.4\.4$/m);
    expect(ws).toMatch(/^ {2}'@types\/pngjs': 6\.0\.5$/m);
    expect(ws).toMatch(/^ {2}webdriverio: 9\.32\.0$/m);
  });

  it('the phone package takes them from the catalog, and the emulator lane loads webdriverio with vm-modules', () => {
    const pkg = JSON.parse(read(join(SERVICE, 'package.json'))) as {
      scripts: Record<string, string>; dependencies: Record<string, string>; devDependencies: Record<string, string>;
    };
    for (const d of ['webdriverio', 'pngjs', 'jpeg-js']) expect(pkg.dependencies[d]).toBe('catalog:');
    expect(pkg.dependencies['@jeeta/crypto']).toBe('workspace:*');
    expect(pkg.devDependencies['@types/pngjs']).toBe('catalog:');
    expect(pkg.scripts['test:emulator']).toBe('NODE_OPTIONS=--experimental-vm-modules jest --config jest.emulator.config.cjs --runInBand');
  });

  it('a phone without a driver has its own outcome detail (C11-2)', () => {
    expect(PHONE_OUTCOME_DETAILS).toContain('NO_DRIVER');
  });

  it('the canary column ships as a reversible pair (C11-7, spec §11.2)', () => {
    const dir = join(SERVICE, 'prisma', 'migrations', '20261003110000_intent_canary_counted');
    expect(read(join(dir, 'migration.sql'))).toContain('ADD COLUMN IF NOT EXISTS "canaryCountedAt" TIMESTAMPTZ(3)');
    expect(read(join(dir, 'down.sql'))).toContain('DROP COLUMN IF EXISTS "canaryCountedAt"');
    expect(read(join(SERVICE, 'prisma', 'schema.prisma'))).toMatch(/canaryCountedAt\s+DateTime\?\s+@db\.Timestamptz\(3\)/);
    expect(existsSync(join(dir, '..', '20261002000000_baseline', 'down.sql'))).toBe(true);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/setup/plan11-setup.spec.ts`
Expected: FAIL — the first case with `expect(received).toMatch(expected)` on `pngjs: 7.0.0`, the others likewise.

- [ ] **Step 3: Implement**

1. In `docs/v2/contracts.md` insert each block of this plan's "Contract additions" section at the place it names
   (C11-2 replaces the `PHONE_OUTCOME_DETAILS` statement inside the `ts` block whose first line is
   `// v2/libs/contracts/src/phone/enums.ts`, and adds the gate row `5b` after row `5` of the §6.5(c) acceptance-gate
   table; C11-7 adds the `canaryCountedAt` line after `cancelledAt` in §6.5(b) `model Intent` and the two SQL blocks
   after the baseline `down.sql` block; the rest are prose or new blocks). Then, from `v2/`:

   ```bash
   pnpm contracts:extract && pnpm contracts:check
   ```

   Expected: `contracts extracted: <n> files into …/v2/libs/contracts/src`, then `contracts in sync with docs/v2/contracts.md (<n> files)`.

2. In `v2/pnpm-workspace.yaml`, under `catalog:`, after the `webdriverio: 9.32.0` line of plan 05 (C16):

   ```yaml
     # phone evidence (plan 11): pure-JS image scaling, no native build on the host (D206)
     pngjs: 7.0.0
     jpeg-js: 0.4.4
     '@types/pngjs': 6.0.5
   ```

3. In `v2/services/phone/package.json`: `"test:emulator": "NODE_OPTIONS=--experimental-vm-modules jest --config jest.emulator.config.cjs --runInBand"`;
   add to `dependencies` `"@jeeta/crypto": "workspace:*"`, `"jpeg-js": "catalog:"`, `"pngjs": "catalog:"`,
   `"webdriverio": "catalog:"`; add to `devDependencies` `"@types/pngjs": "catalog:"`. In
   `v2/services/phone/tsconfig.json` and `tsconfig.build.json` add `{ "path": "../../libs/crypto/tsconfig.build.json" }`
   to `references`.

4. In `v2/services/phone/prisma/schema.prisma`, `model Intent`, after the line `cancelledAt           DateTime? @db.Timestamptz(3)`:

   ```prisma
     canaryCountedAt       DateTime? @db.Timestamptz(3)       // a PROBE_SEND counted once for its version's canary (D197)
   ```

5. `v2/services/phone/prisma/migrations/20261003110000_intent_canary_counted/migration.sql`:

   ```sql
   -- Plan 11 (C11-7): a PROBE_SEND intent is counted once for its app version's canary (spec §7.5 "Sürüm kapısı").
   ALTER TABLE "intents" ADD COLUMN IF NOT EXISTS "canaryCountedAt" TIMESTAMPTZ(3);
   ```

   `v2/services/phone/prisma/migrations/20261003110000_intent_canary_counted/down.sql`:

   ```sql
   -- Removes exactly what migration.sql added; a no-op when already reverted or when the table is gone.
   ALTER TABLE IF EXISTS "intents" DROP COLUMN IF EXISTS "canaryCountedAt";
   ```

6. From `v2/`: `pnpm install && pnpm check:catalog && pnpm --filter @jeeta/phone prisma:generate`.

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/setup/plan11-setup.spec.ts`
Expected: `Tests: 4 passed, 4 total`.

Round trip up → down → up against a throwaway PostgreSQL 16.15 (run from `v2/services/phone`):

```bash
docker run -d --name jeeta-v2-11-pg --label jeeta-v2-11=1 -e POSTGRES_PASSWORD=pw -p 127.0.0.1:55441:5432 postgres:16.15-alpine
until docker exec jeeta-v2-11-pg psql -U postgres -Atc 'select 1' >/dev/null 2>&1; do sleep 1; done; sleep 2
docker exec jeeta-v2-11-pg psql -U postgres -c 'CREATE DATABASE v2_phone' -c 'CREATE DATABASE v2_phone_shadow'
export DATABASE_URL=postgresql://postgres:pw@127.0.0.1:55441/v2_phone
export SHADOW_DATABASE_URL=postgresql://postgres:pw@127.0.0.1:55441/v2_phone_shadow
export ADMIN_DATABASE_URL=postgresql://postgres:pw@127.0.0.1:55441/postgres
col() { docker exec jeeta-v2-11-pg psql -U postgres -d v2_phone -Atc "SELECT count(*) FROM information_schema.columns WHERE table_name='intents' AND column_name='canaryCountedAt'"; }
pnpm migrate:up && col
pnpm migrate:down && col
docker exec -i jeeta-v2-11-pg psql -U postgres -d v2_phone -v ON_ERROR_STOP=1 -q -1 < prisma/migrations/20261003110000_intent_canary_counted/down.sql && echo "second down: no-op"
pnpm migrate:up && col
pnpm exec prisma migrate diff --config prisma.config.ts --from-migrations prisma/migrations --to-schema prisma/schema.prisma --exit-code && echo "parity OK"
pnpm exec jeeta-migration-roundtrip --service-dir . --url-env DATABASE_URL
docker rm -f jeeta-v2-11-pg
```

Expected, in order: `1`; `reverted 20261003110000_intent_canary_counted` then `0`; `second down: no-op`; `1`;
`parity OK`; `round trip OK for phone`; `jeeta-v2-11-pg`.

- [ ] **Step 5: Commit**

```bash
git add docs/v2/contracts.md v2/libs/contracts/src v2/pnpm-workspace.yaml v2/pnpm-lock.yaml v2/services/phone/package.json \
  v2/services/phone/tsconfig.json v2/services/phone/tsconfig.build.json v2/services/phone/prisma v2/tools/experiments-gate \
  v2/services/phone/test/setup && git commit -m "feat(v2-phone): pin the evidence libraries, add the plan-11 contract additions and the canary column"
```

### Task 2: The UI dump tree (lift of `desktop/src/ui-dump.ts`)

**Files:**
- Copy: `desktop/src/ui-dump.ts` → `v2/services/phone/src/domain/ui/ui-dump.ts` (then replace — see Step 3)
- Test: `v2/services/phone/src/domain/ui/ui-dump.spec.ts`

**Interfaces:**
- Consumes: `UiSelector`, `UiSelectorChain` from `@jeeta/contracts` (contracts §6.5(e) `ports/device.ts`).
- Produces: `interface Bounds { x: number; y: number; w: number; h: number }`; `interface UiNode { path; index; packageName; className; resourceId; text; contentDesc; hint; bounds: Bounds | null; checkable; checked; clickable; enabled; focusable; focused; scrollable; longClickable; password; selected; children: UiNode[] }`; `interface UiTree { roots: UiNode[] }`; `parseUiDump(xml: string): UiTree | null`; `flattenTree(tree: UiTree): UiNode[]`; `nodeAtPath(tree: UiTree, path: string): UiNode | null`; `matchesSelector(node: UiNode, s: UiSelector): boolean`; `type ChainResolution = { kind: 'found'; node: UiNode } | { kind: 'NOT_FOUND' } | { kind: 'AMBIGUOUS'; count: number }`; `resolveChain(tree: UiTree, chain: UiSelectorChain): ChainResolution`; `frameNodes(tree: UiTree, messageListContainerIds: readonly string[]): UiNode[]`; `insideAny(tree: UiTree, node: UiNode, containerIds: readonly string[]): boolean`; `parseBounds(value: string): Bounds | null`; `centreOf(b: Bounds): { x: number; y: number }`; `decodeXmlText(value: string): string`.

Spec §7.5 "v1'den taşınanlar": the v1 parser flattened the dump to 80 elements and cut labels at 120 characters;
v2 needs the package name, the full resource id, the bounds, the state flags, the parent/child hierarchy and the
untruncated text (a message bubble of 4,000 characters must compare byte for byte). One parser reads both shapes the
phone produces: `uiautomator dump` (`<hierarchy><node index=… class=…>`) and Appium's page source (`<hierarchy>` whose
children are named after their class, `<android.widget.FrameLayout index=… class=…>`). The structural selector is the
slash-separated `index` path from the first node under `<hierarchy>` (plan 01c X7: `'0/2/1'`).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/domain/ui/ui-dump.spec.ts`:

```ts
// v2/services/phone/src/domain/ui/ui-dump.spec.ts — synthetic dumps only (spec §10.6).
import {
  centreOf, decodeXmlText, flattenTree, frameNodes, nodeAtPath, parseBounds, parseUiDump, resolveChain,
} from './ui-dump';

const LONG = 'ç'.repeat(300) + ' – ' + 'x'.repeat(900);
const UIAUTOMATOR = `<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><hierarchy rotation="0">
<node index="0" text="" resource-id="" class="android.widget.FrameLayout" package="dev.jeeta.fixturechat" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[0,0][1080,2400]">
<node index="0" text="Kaya &amp; Oğul" resource-id="dev.jeeta.fixturechat:id/title" class="android.widget.TextView" package="dev.jeeta.fixturechat" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[0,84][1080,231]" />
<node index="1" text="" resource-id="dev.jeeta.fixturechat:id/messages" class="android.widget.ListView" package="dev.jeeta.fixturechat" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focusable="true" focused="false" scrollable="true" long-clickable="false" password="false" selected="false" bounds="[0,231][1080,2100]">
<node index="0" text="Your account has been restricted&#10;ikinci satır ${LONG}" resource-id="dev.jeeta.fixturechat:id/bubble_text" class="android.widget.TextView" package="dev.jeeta.fixturechat" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="true" password="false" selected="false" bounds="[40,300][900,420]" />
</node>
<node index="2" text="" resource-id="dev.jeeta.fixturechat:id/compose" class="android.widget.EditText" package="dev.jeeta.fixturechat" content-desc="" checkable="false" checked="false" clickable="true" enabled="true" focusable="true" focused="true" scrollable="false" long-clickable="true" password="false" selected="false" bounds="[0,2100][900,2300]" />
<node index="3" text="" resource-id="dev.jeeta.fixturechat:id/send" class="android.widget.ImageButton" package="dev.jeeta.fixturechat" content-desc="Send" checkable="false" checked="false" clickable="true" enabled="true" focusable="true" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[900,2100][1080,2300]" />
</node>
</hierarchy>
UI hierchary dumped to: /dev/tty`;

const APPIUM = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><hierarchy index="0" class="hierarchy" rotation="0" width="1080" height="2400">
  <android.widget.FrameLayout index="0" package="dev.jeeta.fixturechat" class="android.widget.FrameLayout" text="" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" long-clickable="false" password="false" scrollable="false" selected="false" bounds="[0,0][1080,2400]" displayed="true">
    <android.widget.Button index="0" package="dev.jeeta.fixturechat" class="android.widget.Button" text="Tamam" content-desc="ok-button" resource-id="dev.jeeta.fixturechat:id/ok" checkable="false" checked="false" clickable="true" enabled="true" focusable="true" focused="false" long-clickable="false" password="false" scrollable="false" selected="false" bounds="[10,20][110,220]" displayed="true" />
    <android.widget.Button index="1" package="dev.jeeta.fixturechat" class="android.widget.Button" text="Tamam" content-desc="" resource-id="dev.jeeta.fixturechat:id/ok2" checkable="false" checked="false" clickable="true" enabled="false" focusable="true" focused="false" long-clickable="false" password="false" scrollable="false" selected="false" bounds="[10,240][110,440]" displayed="true" />
  </android.widget.FrameLayout>
</hierarchy>`;

describe('parseUiDump (spec §7.5 "v1\'den taşınanlar": hierarchy, full ids, bounds, flags, untruncated text)', () => {
  it('reads a uiautomator dump into a tree with paths, packages, full resource ids and flags', () => {
    const tree = parseUiDump(UIAUTOMATOR);
    expect(tree).not.toBeNull();
    const nodes = flattenTree(tree!);
    expect(nodes.map((n) => n.path)).toEqual(['0', '0/0', '0/1', '0/1/0', '0/2', '0/3']);
    expect(nodeAtPath(tree!, '0/0')).toMatchObject({ text: 'Kaya & Oğul', resourceId: 'dev.jeeta.fixturechat:id/title', packageName: 'dev.jeeta.fixturechat', className: 'android.widget.TextView' });
    expect(nodeAtPath(tree!, '0/2')).toMatchObject({ focused: true, clickable: true, className: 'android.widget.EditText' });
    expect(nodeAtPath(tree!, '0/1')?.children.map((c) => c.path)).toEqual(['0/1/0']);
  });

  it('keeps the text untruncated, with the numeric line break decoded and nothing collapsed', () => {
    const bubble = nodeAtPath(parseUiDump(UIAUTOMATOR)!, '0/1/0');
    expect(bubble?.text).toBe(`Your account has been restricted\nikinci satır ${LONG}`);
    expect([...(bubble?.text ?? '')].length).toBeGreaterThan(1_200);
  });

  it('reads Appium\'s page source (elements named after their class) the same way', () => {
    const tree = parseUiDump(APPIUM)!;
    expect(flattenTree(tree).map((n) => `${n.path}:${n.className}`)).toEqual(['0:android.widget.FrameLayout', '0/0:android.widget.Button', '0/1:android.widget.Button']);
    expect(nodeAtPath(tree, '0/1')).toMatchObject({ enabled: false, bounds: { x: 10, y: 240, w: 100, h: 200 } });
  });

  it('resolves a selector chain in order: the first selector with matches decides; two matches are AMBIGUOUS, never a guess', () => {
    const tree = parseUiDump(APPIUM)!;
    expect(resolveChain(tree, [{ strategy: 'resource-id', value: 'dev.jeeta.fixturechat:id/missing' }, { strategy: 'content-desc', value: 'ok-button' }]))
      .toMatchObject({ kind: 'found', node: { path: '0/0' } });
    expect(resolveChain(tree, [{ strategy: 'text', value: 'Tamam' }])).toEqual({ kind: 'AMBIGUOUS', count: 2 });
    expect(resolveChain(tree, [{ strategy: 'structural', value: '0/1' }])).toMatchObject({ kind: 'found', node: { resourceId: 'dev.jeeta.fixturechat:id/ok2' } });
    expect(resolveChain(tree, [{ strategy: 'text', value: 'Yok' }])).toEqual({ kind: 'NOT_FOUND' });
  });

  it('frame nodes exclude everything inside the message list container (spec §7.5 classifier rule)', () => {
    const tree = parseUiDump(UIAUTOMATOR)!;
    const frame = frameNodes(tree, ['dev.jeeta.fixturechat:id/messages']).map((n) => n.path);
    expect(frame).toEqual(['0', '0/0', '0/1', '0/2', '0/3']);
    expect(frame).not.toContain('0/1/0');
  });

  it('is null for something that is not a dump, and tolerates a dump cut short', () => {
    expect(parseUiDump('ERROR: could not get idle state.')).toBeNull();
    expect(parseUiDump('<hierarchy rotation="0"><node index="0" text="a" class="x" bounds="[0,0][1,1]">')?.roots[0]?.text).toBe('a');
  });

  it('bounds, centre and entity decoding', () => {
    expect(parseBounds('[0,84][1080,231]')).toEqual({ x: 0, y: 84, w: 1080, h: 147 });
    expect(parseBounds('[5,5][5,9]')).toBeNull();
    expect(centreOf({ x: 900, y: 2100, w: 180, h: 200 })).toEqual({ x: 990, y: 2200 });
    expect(decodeXmlText('a &lt;b&gt; &quot;c&quot; &apos;d&apos; &#231; &#x1F600;')).toBe('a <b> "c" \'d\' ç 😀');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/ui/ui-dump.spec.ts`
Expected: FAIL with `Cannot find module './ui-dump' from 'src/domain/ui/ui-dump.spec.ts'`.

- [ ] **Step 3: Implement (copy, then the edits)**

From the repository root:

```bash
mkdir -p v2/services/phone/src/domain/ui && cp desktop/src/ui-dump.ts v2/services/phone/src/domain/ui/ui-dump.ts
```

The edits, each before → after (the result is the file below, which replaces the copied content):

1. `UiElement`, `UiScreen`, `distillUiDump()` and `findElement()` (v1 `desktop/src/ui-dump.ts:18-43,99-175`: a flat list of
   at most 80 touchable elements) → the tree `UiNode` / `UiTree`, `parseUiDump()` and `resolveChain()` (every node, nested,
   with `path`, `packageName`, the full `resourceId`, `bounds` and the ten state flags).
2. `MAX_ELEMENTS = 80` and `MAX_TEXT = 120` (`:45-46`) → removed: nothing is dropped and no text is cut.
3. `decode()` (`:66-83`) → `decodeXmlText()`: the named-entity and numeric-reference rules are kept unchanged; the
   whitespace collapse `.replace(/\s+/g, ' ')` and `.slice(0, MAX_TEXT)` are removed (a bubble's newline is content).
4. `centre()` (`:50-56`) → `parseBounds()` (the same regex and the same zero-area rule) plus `centreOf()`.
5. `attr()` (`:85-88`) → one attribute map per tag (`/([\w:-]+)="([^"]*)"/g`); the "regex, not an XML library"
   decision of `:90-98` is kept, extended to nested open/close tags.
6. `findElement()`'s loose "contains" fallback (`:166-174`) is NOT carried over: a selector matches exactly, and two
   matches are `AMBIGUOUS` (plan 01c X7) — a guessed tap on a message screen is the failure this plan exists to prevent.

`v2/services/phone/src/domain/ui/ui-dump.ts`:

```ts
// v2/services/phone/src/domain/ui/ui-dump.ts — lifted from v1 desktop/src/ui-dump.ts (copy, then the edits of plan 11
// Task 2). Reads `uiautomator dump` output and Appium's page source into one tree. Pure: no IO, no clock.
import type { UiSelector, UiSelectorChain } from '@jeeta/contracts';

export interface Bounds { x: number; y: number; w: number; h: number }

export interface UiNode {
  /** Slash-separated `index` attributes from the first node under <hierarchy> ('0/2/1'): the structural selector. */
  path: string;
  index: number;
  packageName: string;
  className: string;
  /** Full resource id, e.g. 'dev.jeeta.fixturechat:id/compose' ('' when none). */
  resourceId: string;
  /** Untruncated, entities decoded, line breaks kept. */
  text: string;
  contentDesc: string;
  hint: string;
  bounds: Bounds | null;
  checkable: boolean; checked: boolean; clickable: boolean; enabled: boolean; focusable: boolean; focused: boolean;
  scrollable: boolean; longClickable: boolean; password: boolean; selected: boolean;
  children: UiNode[];
}
export interface UiTree { roots: UiNode[] }

const ENTITIES: Record<string, string> = { '&amp;': '&', '&lt;': '<', '&gt;': '>', '&quot;': '"', '&apos;': "'" };

/** v1 decode(): named entities and numeric references (uiautomator writes newlines and non-ASCII as `&#10;`, `&#231;`);
 *  the whitespace collapse and the 120-character cut are gone (Task 2 edit 3). */
export function decodeXmlText(value: string): string {
  return value
    .replace(/&(amp|lt|gt|quot|apos);/g, (m) => ENTITIES[m] ?? m)
    .replace(/&#(\d{1,7});/g, (_m, n: string) => String.fromCodePoint(Number(n)))
    .replace(/&#x([0-9a-f]{1,6});/gi, (_m, n: string) => String.fromCodePoint(parseInt(n, 16)));
}

/** `[0,84][1080,231]` → {x,y,w,h}; null for the malformed and the zero-area, both untappable (v1 centre()). */
export function parseBounds(value: string): Bounds | null {
  const m = /\[(-?\d+),(-?\d+)\]\[(-?\d+),(-?\d+)\]/.exec(value);
  if (!m) return null;
  const [x1, y1, x2, y2] = [m[1], m[2], m[3], m[4]].map(Number) as [number, number, number, number];
  if (x2 <= x1 || y2 <= y1) return null;
  return { x: x1, y: y1, w: x2 - x1, h: y2 - y1 };
}

export const centreOf = (b: Bounds): { x: number; y: number } => ({ x: Math.round(b.x + b.w / 2), y: Math.round(b.y + b.h / 2) });

const TAG_RE = /<(\/?)([A-Za-z_][\w.$-]*)((?:\s+[\w:-]+="[^"]*")*)\s*(\/?)>/g;
const ATTR_RE = /([\w:-]+)="([^"]*)"/g;
const flag = (a: ReadonlyMap<string, string>, k: string): boolean => a.get(k) === 'true';

function nodeOf(tag: string, attrs: ReadonlyMap<string, string>, path: string, index: number): UiNode {
  return {
    path, index,
    packageName: attrs.get('package') ?? '',
    className: attrs.get('class') ?? (tag === 'node' ? '' : tag),
    resourceId: attrs.get('resource-id') ?? '',
    text: decodeXmlText(attrs.get('text') ?? ''),
    contentDesc: decodeXmlText(attrs.get('content-desc') ?? ''),
    hint: decodeXmlText(attrs.get('hint') ?? ''),
    bounds: parseBounds(attrs.get('bounds') ?? ''),
    checkable: flag(attrs, 'checkable'), checked: flag(attrs, 'checked'), clickable: flag(attrs, 'clickable'),
    enabled: flag(attrs, 'enabled'), focusable: flag(attrs, 'focusable'), focused: flag(attrs, 'focused'),
    scrollable: flag(attrs, 'scrollable'), longClickable: flag(attrs, 'long-clickable'), password: flag(attrs, 'password'),
    selected: flag(attrs, 'selected'),
    children: [],
  };
}

/** Parses with a tag scanner rather than an XML library (v1's decision, kept): the phone emits flat attribute
 *  lists with double-quoted, entity-escaped values. A dump cut short keeps what it has; text that is not a dump at
 *  all (`ERROR: could not get idle state.`) is null — "okunamadı", never an empty screen. */
export function parseUiDump(xml: string): UiTree | null {
  const roots: UiNode[] = [];
  const stack: UiNode[] = [];
  let inHierarchy = false;
  let sawHierarchy = false;
  for (const m of xml.matchAll(TAG_RE)) {
    const closing = m[1] === '/';
    const tag = m[2] ?? '';
    const selfClosing = m[4] === '/';
    if (tag === 'hierarchy') {
      if (closing) inHierarchy = false;
      else { inHierarchy = true; sawHierarchy = true; }
      continue;
    }
    if (!inHierarchy) continue;
    if (closing) { stack.pop(); continue; }
    const attrs = new Map<string, string>();
    for (const a of (m[3] ?? '').matchAll(ATTR_RE)) attrs.set(a[1] ?? '', a[2] ?? '');
    const parent = stack[stack.length - 1];
    const siblings = parent ? parent.children : roots;
    const declared = Number(attrs.get('index'));
    const index = Number.isInteger(declared) && declared >= 0 ? declared : siblings.length;
    const node = nodeOf(tag, attrs, parent ? `${parent.path}/${index}` : String(index), index);
    siblings.push(node);
    if (!selfClosing) stack.push(node);
  }
  return sawHierarchy ? { roots } : null;
}

export function flattenTree(tree: UiTree): UiNode[] {
  const out: UiNode[] = [];
  const visit = (n: UiNode): void => { out.push(n); for (const c of n.children) visit(c); };
  for (const r of tree.roots) visit(r);
  return out;
}

export function nodeAtPath(tree: UiTree, path: string): UiNode | null {
  return flattenTree(tree).find((n) => n.path === path) ?? null;
}

export function matchesSelector(node: UiNode, s: UiSelector): boolean {
  switch (s.strategy) {
    case 'resource-id': return node.resourceId === s.value;
    case 'content-desc': return node.contentDesc === s.value;
    case 'text': return node.text === s.value;
    case 'structural': return node.path === s.value;
  }
}

export type ChainResolution = { kind: 'found'; node: UiNode } | { kind: 'NOT_FOUND' } | { kind: 'AMBIGUOUS'; count: number };

/** Spec §7.5 "seçici zincirleri": resource id → content description → text → structural, tried in order. The first
 *  selector with any match decides: exactly one node → found; more → AMBIGUOUS (plan 01c X7: never a guess). */
export function resolveChain(tree: UiTree, chain: UiSelectorChain): ChainResolution {
  const nodes = flattenTree(tree);
  for (const s of chain) {
    const hits = nodes.filter((n) => matchesSelector(n, s));
    if (hits.length === 1 && hits[0]) return { kind: 'found', node: hits[0] };
    if (hits.length > 1) return { kind: 'AMBIGUOUS', count: hits.length };
  }
  return { kind: 'NOT_FOUND' };
}

/** True when an ancestor of `node` (not the node itself) carries one of the container resource ids. */
export function insideAny(tree: UiTree, node: UiNode, containerIds: readonly string[]): boolean {
  if (containerIds.length === 0) return false;
  const containers = flattenTree(tree).filter((n) => containerIds.includes(n.resourceId)).map((n) => `${n.path}/`);
  return containers.some((p) => node.path.startsWith(p));
}

/** System and app-frame nodes: every node that is not inside a message-list container (spec §7.5: the classifier and
 *  the restriction detector never read a message bubble). The container node itself is frame. */
export function frameNodes(tree: UiTree, messageListContainerIds: readonly string[]): UiNode[] {
  return flattenTree(tree).filter((n) => !insideAny(tree, n, messageListContainerIds));
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/ui/ui-dump.spec.ts && pnpm exec tsc -b services/phone`
Expected: `Tests: 7 passed, 7 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/ui && git commit -m "feat(v2-phone): lift the UI dump parser as a full tree with exact selector chains"
```

### Task 3: Manual input rules (lift of `backend/src/modules/marketing/devices/device-commands.ts`)

**Files:**
- Copy: `backend/src/modules/marketing/devices/device-commands.ts` → `v2/services/phone/src/domain/manual/manual-input-validator.ts` (then replace — see Step 3)
- Test: `v2/services/phone/src/domain/manual/manual-input-validator.spec.ts`

**Interfaces:**
- Consumes: `ManualInput`, `MANUAL_KEYS`, `ScreenClass` from `@jeeta/contracts` (contracts §6.5(c), (h)); `domainError`, `err`, `ok`, `Result`, `DomainError` from `@jeeta/kernel`.
- Produces: `type ManualKey = (typeof MANUAL_KEYS)[number]`; `KEYCODE_OF: Readonly<Record<ManualKey, string>>`; `MANUAL_ALLOWED_SCREENS: readonly ScreenClass[]`; `validateManualInput(input: ManualInput): Result<ManualInput, DomainError<'PHONE_INVALID_INPUT'>>`; `manualInputMutates(input: ManualInput): boolean`; `manualInputAllowedWhileRiskClosed(input: ManualInput): boolean`; `describeManualInput(input: ManualInput): string`.

The zod schema `ManualInputSchema` (contracts §6.5(c)) already fixes the shape (kinds, coordinate ranges, lengths); this
module keeps v1's semantic rules on top of it: only `https:` and `tel:` links (an `intent:` URL can name a component
and its extras), an Android package name instead of a shell fragment, keys by name, never a number. What changes
(contracts §6.5 "Lifted with edits"): `TEXT` accepts full Unicode — it is typed with `setValue` or ADBKeyboard
`ADB_INPUT_B64`, never `input text` — but still refuses NUL and the C0 control characters other than line feed and
tab; `KEY` gains `WAKEUP`; `END_SESSION` releases the operator's lease; `MIN_BRIDGE_VERSION` and the command queue
statuses are gone (there is no bridge). Spec §7.5: manual input runs only on `CHAT_LIST`, `CHAT` and `SYSTEM_DIALOG`
screens; while the risk gate is closed only `SCREENSHOT` and `UI_DUMP` run (D186).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/domain/manual/manual-input-validator.spec.ts`:

```ts
// v2/services/phone/src/domain/manual/manual-input-validator.spec.ts
import type { ManualInput } from '@jeeta/contracts';
import {
  KEYCODE_OF, MANUAL_ALLOWED_SCREENS, describeManualInput, manualInputAllowedWhileRiskClosed, manualInputMutates, validateManualInput,
} from './manual-input-validator';

const code = (i: ManualInput): string | null => { const r = validateManualInput(i); return r.ok ? null : r.error.code; };

describe('validateManualInput (lifted from v1 device-commands.ts, spec §7.5)', () => {
  it('accepts full Unicode text now that typing goes through setValue / ADBKeyboard (v1 refused non-ASCII)', () => {
    const r = validateManualInput({ kind: 'TEXT', text: 'Merhaba Ayşe, siparişiniz yolda 😀\nikinci satır\t.' });
    expect(r).toEqual({ ok: true, value: { kind: 'TEXT', text: 'Merhaba Ayşe, siparişiniz yolda 😀\nikinci satır\t.' } });
  });

  it('refuses NUL and the C0 controls other than line feed and tab', () => {
    expect(code({ kind: 'TEXT', text: 'a\u0000b' })).toBe('PHONE_INVALID_INPUT');
    expect(code({ kind: 'TEXT', text: 'a\u001bb' })).toBe('PHONE_INVALID_INPUT');
  });

  it('opens only https: and tel: links, and stores the normalised URL', () => {
    expect(validateManualInput({ kind: 'OPEN_URL', url: 'https://example.com/a b' }))
      .toEqual({ ok: true, value: { kind: 'OPEN_URL', url: 'https://example.com/a%20b' } });
    expect(code({ kind: 'OPEN_URL', url: 'https://' })).toBe('PHONE_INVALID_INPUT');
    // the schema's prefix regex is the first gate; this one parses: any other scheme is refused
    expect(code({ kind: 'OPEN_URL', url: 'file:///sdcard/x' })).toBe('PHONE_INVALID_INPUT');
    expect(code({ kind: 'OPEN_URL', url: 'intent://scan/#Intent;end' })).toBe('PHONE_INVALID_INPUT');
  });

  it('launches an Android package name, never a shell fragment', () => {
    expect(code({ kind: 'LAUNCH_APP', packageName: 'dev.jeeta.fixturechat' })).toBeNull();
    expect(code({ kind: 'LAUNCH_APP', packageName: 'a.b;reboot' })).toBe('PHONE_INVALID_INPUT');
  });

  it('a TAP_ON label must have a visible character', () => {
    expect(code({ kind: 'TAP_ON', label: '   ', occurrence: 1 })).toBe('PHONE_INVALID_INPUT');
  });

  it('keys go by name to Android keycodes; WAKEUP is new', () => {
    expect(KEYCODE_OF.WAKEUP).toBe('KEYCODE_WAKEUP');
    expect(KEYCODE_OF.BACK).toBe('KEYCODE_BACK');
  });
});

describe('what an input does (spec §7.5, D186)', () => {
  it('only SCREENSHOT and UI_DUMP run while the risk gate is closed; they and END_SESSION change nothing', () => {
    const all: ManualInput[] = [
      { kind: 'TAP', x: 1, y: 1 }, { kind: 'TAP_ON', label: 'a', occurrence: 1 }, { kind: 'SWIPE', x1: 0, y1: 0, x2: 1, y2: 1, durationMs: 300 },
      { kind: 'TEXT', text: 'a' }, { kind: 'KEY', key: 'BACK' }, { kind: 'OPEN_URL', url: 'https://example.com' },
      { kind: 'LAUNCH_APP', packageName: 'a.b' }, { kind: 'SCREENSHOT' }, { kind: 'UI_DUMP' }, { kind: 'END_SESSION' },
    ];
    expect(all.filter(manualInputAllowedWhileRiskClosed).map((i) => i.kind)).toEqual(['SCREENSHOT', 'UI_DUMP']);
    expect(all.filter((i) => !manualInputMutates(i)).map((i) => i.kind)).toEqual(['SCREENSHOT', 'UI_DUMP', 'END_SESSION']);
    expect(MANUAL_ALLOWED_SCREENS).toEqual(['CHAT_LIST', 'CHAT', 'SYSTEM_DIALOG']);
  });

  it('describes an input in the owner\'s language (the journal and the console show it), text cut for display only', () => {
    expect(describeManualInput({ kind: 'TAP', x: 10, y: 20 })).toBe('Ekrana dokun (10, 20)');
    expect(describeManualInput({ kind: 'TAP_ON', label: 'Gönder', occurrence: 2 })).toBe('Şuna dokun: "Gönder" (2. eşleşme)');
    expect(describeManualInput({ kind: 'KEY', key: 'WAKEUP' })).toBe('Tuş: WAKEUP');
    expect(describeManualInput({ kind: 'TEXT', text: 'x'.repeat(200) })).toBe(`Yaz: "${'x'.repeat(120)}"`);
    expect(describeManualInput({ kind: 'END_SESSION' })).toBe('Elle denetimi bitir');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/manual`
Expected: FAIL with `Cannot find module './manual-input-validator'`.

- [ ] **Step 3: Implement (copy, then the edits)**

From the repository root:

```bash
mkdir -p v2/services/phone/src/domain/manual && cp backend/src/modules/marketing/devices/device-commands.ts v2/services/phone/src/domain/manual/manual-input-validator.ts
```

The edits, each before → after (the result is the file below, which replaces the copied content):

1. `import { BadRequestException } from '@nestjs/common'` (`:1`) → `domainError`/`err`/`ok` from `@jeeta/kernel`; every
   `throw new BadRequestException(msg)` → `err(domainError('PHONE_INVALID_INPUT', msg))` (spec §6.4: use cases return
   `Result`, the domain never throws for an expected failure).
2. `DEVICE_COMMAND_KINDS` (`:14-35`) → the kinds of contracts `ManualInputSchema` (v1's nine plus `END_SESSION`); the
   `TAP_ON` "exactly one of text, id, desc" rule (`:149-162`) → the schema's single `label` (matched against the text,
   then the content description, then the resource id by the use case, Task 30).
3. `MIN_BRIDGE_VERSION`, `bridgeIsOutdated()`, `DEVICE_COMMAND_STATUSES`, `DEVICE_MODES`, `DEVICE_STATUSES`
   (`:37-82`) → removed (no bridge, no queue; the device modes are `DEVICE_MODES` of contracts §6.5(h)).
4. `ALLOWED_KEYS` (`:97`) → `MANUAL_KEYS` of contracts (v1 list + `WAKEUP`) and `KEYCODE_OF`.
5. `TEXT`'s ASCII-only rule (`:178-199`) → full Unicode; NUL and C0 controls except `\n` and `\t` refused.
6. `OPEN_URL` (`:209-223`) and `LAUNCH_APP` (`:225-234`) keep v1's parse-then-scheme rule and package regex.
7. `describeDeviceCommand()` (`:250-277`) → `describeManualInput()` with the same Turkish sentences and the same
   120-character display cut, plus `KEY`'s name and `END_SESSION`.

`v2/services/phone/src/domain/manual/manual-input-validator.ts`:

```ts
// v2/services/phone/src/domain/manual/manual-input-validator.ts — lifted from v1
// backend/src/modules/marketing/devices/device-commands.ts (copy, then the edits of plan 11 Task 3).
// The instruction set an operator may send to the phone is small on purpose: there is no SHELL (v1's reasoning, kept).
import { domainError, err, ok, type DomainError, type Result } from '@jeeta/kernel';
import type { MANUAL_KEYS, ManualInput, ScreenClass } from '@jeeta/contracts';

export type ManualKey = (typeof MANUAL_KEYS)[number];

/** Android keycodes by name: a number is not accepted, so a typo cannot become a different button (v1). */
export const KEYCODE_OF: Readonly<Record<ManualKey, string>> = {
  BACK: 'KEYCODE_BACK', HOME: 'KEYCODE_HOME', ENTER: 'KEYCODE_ENTER', TAB: 'KEYCODE_TAB', DEL: 'KEYCODE_DEL',
  APP_SWITCH: 'KEYCODE_APP_SWITCH', WAKEUP: 'KEYCODE_WAKEUP',
};

/** Spec §7.5: "operatörün elle girdisi de yalnız izinli ekran sınıflarında (sohbet listesi, sohbet, sistem diyaloğu) çalışır". */
export const MANUAL_ALLOWED_SCREENS: readonly ScreenClass[] = ['CHAT_LIST', 'CHAT', 'SYSTEM_DIALOG'];

/** Only schemes a phone should be asked to open (v1): an intent URL can name a component and its extras. */
const ALLOWED_URL_SCHEMES = new Set(['https:', 'tel:']);
/** An Android package name, not a shell fragment (v1). */
const PACKAGE_RE = /^[a-zA-Z][a-zA-Z0-9_]*(\.[a-zA-Z0-9_]+)+$/;
/** NUL and C0 controls except line feed (0x0a) and tab (0x09): a phone cannot type them, so they are refused. */
const FORBIDDEN_CONTROL_RE = /[\u0000-\u0008\u000b-\u001f\u007f]/;

const invalid = (message: string): Result<never, DomainError<'PHONE_INVALID_INPUT'>> => err(domainError('PHONE_INVALID_INPUT', message));

/** Validates an input BEFORE it runs (v1: refuse where the mistake was made). Returns the NORMALISED input, so the
 *  journal records what actually ran. */
export function validateManualInput(input: ManualInput): Result<ManualInput, DomainError<'PHONE_INVALID_INPUT'>> {
  switch (input.kind) {
    case 'TEXT':
      if (FORBIDDEN_CONTROL_RE.test(input.text)) return invalid('text holds a control character the phone cannot type');
      return ok(input);
    case 'TAP_ON':
      if (input.label.trim() === '') return invalid('label is required');
      return ok(input);
    case 'OPEN_URL': {
      let parsed: URL;
      try {
        parsed = new URL(input.url);
      } catch {
        return invalid('url is not a valid URL');
      }
      if (!ALLOWED_URL_SCHEMES.has(parsed.protocol) || (parsed.protocol === 'https:' && parsed.hostname === '')) {
        return invalid(`"${parsed.protocol}" links are not opened on the phone — only https: and tel:`);
      }
      return ok({ kind: 'OPEN_URL', url: parsed.toString() });
    }
    case 'LAUNCH_APP':
      if (!PACKAGE_RE.test(input.packageName)) return invalid('not an Android package name');
      return ok(input);
    case 'TAP': case 'SWIPE': case 'KEY': case 'SCREENSHOT': case 'UI_DUMP': case 'END_SESSION':
      return ok(input);
  }
}

/** SCREENSHOT, UI_DUMP and END_SESSION change nothing on the device (they run without the mutating-call guard rule). */
export const manualInputMutates = (input: ManualInput): boolean =>
  input.kind !== 'SCREENSHOT' && input.kind !== 'UI_DUMP' && input.kind !== 'END_SESSION';

/** D186: while the risk gate is closed only the two reads run. */
export const manualInputAllowedWhileRiskClosed = (input: ManualInput): boolean => input.kind === 'SCREENSHOT' || input.kind === 'UI_DUMP';

const cut = (s: string): string => s.slice(0, 120);

/** A one-line description in the owner's language (v1 describeDeviceCommand): the journal and the console show the
 *  same sentence. */
export function describeManualInput(input: ManualInput): string {
  switch (input.kind) {
    case 'TAP': return `Ekrana dokun (${input.x}, ${input.y})`;
    case 'TAP_ON': return `Şuna dokun: "${cut(input.label)}"${input.occurrence > 1 ? ` (${input.occurrence}. eşleşme)` : ''}`;
    case 'SWIPE': return `Ekranı kaydır (${input.x1}, ${input.y1}) → (${input.x2}, ${input.y2})`;
    case 'TEXT': return `Yaz: "${cut(input.text)}"`;
    case 'KEY': return `Tuş: ${input.key}`;
    case 'OPEN_URL': return `Aç: ${cut(input.url)}`;
    case 'LAUNCH_APP': return `Uygulamayı başlat: ${input.packageName}`;
    case 'SCREENSHOT': return 'Ekran görüntüsü al';
    case 'UI_DUMP': return 'Ekrandaki öğeleri oku';
    case 'END_SESSION': return 'Elle denetimi bitir';
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/manual && pnpm exec tsc -b services/phone`
Expected: `Tests: 8 passed, 8 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/manual && git commit -m "feat(v2-phone): lift the manual input rules with full Unicode text and END_SESSION"
```

### Task 4: Observation text, screen positions, matching and the watermark

**Files:**
- Create: `v2/services/phone/src/domain/observations/text.ts`, `v2/services/phone/src/domain/observations/matching.ts`
- Test: `v2/services/phone/src/domain/observations/text.spec.ts`, `v2/services/phone/src/domain/observations/matching.spec.ts`

**Interfaces:**
- Consumes: `ObservationDirection`, `ObservationKind`, `PHONE_LIMITS` (`notificationTextLimit`) from `@jeeta/contracts`.
- Produces (`text.ts`): `normalizeObservedText(text: string): string`; `interface ScreenPos { day: string | null; minute: string | null; ordinal: number | null }`; `dayMinuteOf(ms: number, timeZone: string): { day: string; minute: string }`; `minuteIndex(day: string | null, minute: string | null): number | null`; `comparePos(a: ScreenPos, b: ScreenPos): number | null`; `isNotificationTruncated(text: string): boolean`. (`matching.ts`): `interface ObservedCandidate { direction; kind; textNorm; textTruncated; day; minute; ordinalInMinute; ordinalFromAnchor; timeMs }`, `interface LedgerWindowRow { id; direction; kind; textNorm; textTruncated; day; minute; ordinalFromAnchor; expectedOwnSend; timeMs }`, `type MatchResult = { kind: 'match'; observationId: string } | { kind: 'new' } | { kind: 'not-new' }`, `textsMatch(a: string, aTruncated: boolean, b: string, bTruncated: boolean): boolean`, `matchObservation(c, window, watermark: ScreenPos): MatchResult`, `watermarkCovers(watermark: ScreenPos, pos: ScreenPos): boolean`, `laterPos(a: ScreenPos, b: ScreenPos): ScreenPos`, `bubbleBelongsToIntent(input: { identicalOutboundBelowAnchorOnScreen: number; identicalOutboundBelowAnchorInLedger: number }): boolean`.

Spec §7.5 "Gözlem defteri ve eşleştirme": phone messages carry no provider id, so every observation is tested against the
ledger by a pure function. The conversation is keyed by a stable key (the caller's job); the ordinal counts from the
anchor (the last matched message), the time matches within ± 1 minute of the device's time zone with date separators
parsed, a truncated side (≥ 1,024 characters or a "read more" node) matches by prefix over the shorter length,
formatting marks are dropped by the normalisation, and the first unmatched ledger row in order wins. A bubble at or
before the watermark is never new. Contract addition C11-4: a notification's exact `android.messages[].time` makes two
equal texts of one minute different messages (`timeMs`). The caller passes only the not-yet-matched rows of the
window, so the second of two identical "Merhaba" can never take the first one's row.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/domain/observations/text.spec.ts`:

```ts
// v2/services/phone/src/domain/observations/text.spec.ts
import { comparePos, dayMinuteOf, isNotificationTruncated, minuteIndex, normalizeObservedText } from './text';

describe('normalizeObservedText (contracts §6.5(e): comparison only, the stored text is never normalised)', () => {
  it('drops WhatsApp formatting marks around words, zero-width characters and whitespace runs', () => {
    const t3 = '`'.repeat(3);
    expect(normalizeObservedText('  *Merhaba*   _Ayşe_\u200b ~eski~  ' + t3 + 'kod' + t3 + '  ')).toBe('Merhaba Ayşe eski kod');
  });
  it('composes to NFC, so a decomposed "ş" equals the composed one', () => {
    expect(normalizeObservedText('şipariş')).toBe(normalizeObservedText('şipariş'));
  });
  it('keeps marks that are content: a lone asterisk, a snake_case word, a price', () => {
    expect(normalizeObservedText('2 * 3 = 6, kod a_b_c, 5*')).toBe('2 * 3 = 6, kod a_b_c, 5*');
  });
});

describe('device-time positions (spec §7.5: ± 1 minute in the device time zone)', () => {
  it('turns an epoch millisecond into the device day and minute', () => {
    // 2026-10-02T21:59:30Z is 00:59 on 2026-10-03 in Istanbul (UTC+3)
    expect(dayMinuteOf(Date.parse('2026-10-02T21:59:30.000Z'), 'Europe/Istanbul')).toEqual({ day: '2026-10-03', minute: '00:59' });
  });
  it('minute indices make a day boundary one minute wide, and positions compare day, minute, then ordinal', () => {
    expect((minuteIndex('2026-10-03', '00:00') ?? 0) - (minuteIndex('2026-10-02', '23:59') ?? 0)).toBe(1);
    expect(comparePos({ day: '2026-10-02', minute: '10:00', ordinal: 1 }, { day: '2026-10-02', minute: '10:00', ordinal: 0 })).toBeGreaterThan(0);
    expect(comparePos({ day: '2026-10-02', minute: '09:59', ordinal: 5 }, { day: '2026-10-02', minute: '10:00', ordinal: 0 })).toBeLessThan(0);
    expect(comparePos({ day: null, minute: '10:00', ordinal: 0 }, { day: '2026-10-02', minute: '10:00', ordinal: 0 })).toBeNull();
  });
  it('a notification text of exactly 1,024 characters may have been cut (spec §7.5 trigger)', () => {
    expect(isNotificationTruncated('a'.repeat(1_024))).toBe(true);
    expect(isNotificationTruncated('😀'.repeat(1_024))).toBe(true);   // code points, not UTF-16 units
    expect(isNotificationTruncated('a'.repeat(1_023))).toBe(false);
  });
});
```

`v2/services/phone/src/domain/observations/matching.spec.ts`:

```ts
// v2/services/phone/src/domain/observations/matching.spec.ts — Review Focus 2.
import { bubbleBelongsToIntent, laterPos, matchObservation, textsMatch, watermarkCovers, type LedgerWindowRow, type ObservedCandidate } from './matching';

const NO_WATERMARK = { day: null, minute: null, ordinal: null };
const cand = (over: Partial<ObservedCandidate> = {}): ObservedCandidate => ({
  direction: 'INBOUND', kind: 'TEXT', textNorm: 'Merhaba', textTruncated: false, day: '2026-10-02', minute: '10:00',
  ordinalInMinute: 0, ordinalFromAnchor: 0, timeMs: null, ...over,
});
const row = (id: string, over: Partial<LedgerWindowRow> = {}): LedgerWindowRow => ({
  id, direction: 'INBOUND', kind: 'TEXT', textNorm: 'Merhaba', textTruncated: false, day: '2026-10-02', minute: '10:00',
  ordinalFromAnchor: 0, expectedOwnSend: false, timeMs: null, ...over,
});

describe('matchObservation (spec §7.5 "Eşleştirme kuralı")', () => {
  it('a re-poll of the same notification message matches its row: nothing new', () => {
    const t = Date.parse('2026-10-02T07:00:10.000Z');
    expect(matchObservation(cand({ timeMs: t }), [row('o1', { timeMs: t })], NO_WATERMARK)).toEqual({ kind: 'match', observationId: 'o1' });
  });

  it('two identical "Merhaba" in one minute: the second finds no unmatched row and is new', () => {
    // the caller removes o1 from the window once the first candidate matched it
    expect(matchObservation(cand({ ordinalInMinute: 1, ordinalFromAnchor: 1 }), [], NO_WATERMARK)).toEqual({ kind: 'new' });
  });

  it('equal text and minute but a different exact notification time is a different message (C11-4)', () => {
    expect(matchObservation(cand({ timeMs: 1_000 }), [row('o1', { timeMs: 2_000 })], NO_WATERMARK)).toEqual({ kind: 'new' });
  });

  it('the time window is ± 1 minute; two minutes apart is another message', () => {
    expect(matchObservation(cand({ minute: '10:01' }), [row('o1')], NO_WATERMARK)).toEqual({ kind: 'match', observationId: 'o1' });
    expect(matchObservation(cand({ minute: '10:02' }), [row('o1')], NO_WATERMARK)).toEqual({ kind: 'new' });
    expect(matchObservation(cand({ day: '2026-10-03', minute: '00:00' }), [row('o1', { day: '2026-10-02', minute: '23:59' })], NO_WATERMARK))
      .toEqual({ kind: 'match', observationId: 'o1' });
  });

  it('a truncated side matches by prefix over the shorter length; untruncated texts must be equal', () => {
    const long = 'a'.repeat(1_500);
    expect(matchObservation(cand({ textNorm: long.slice(0, 1_024), textTruncated: true }), [row('o1', { textNorm: long })], NO_WATERMARK))
      .toEqual({ kind: 'match', observationId: 'o1' });
    expect(matchObservation(cand({ textNorm: 'Merhaba!' }), [row('o1')], NO_WATERMARK)).toEqual({ kind: 'new' });
    expect(textsMatch('abc', false, 'abcd', false)).toBe(false);
    expect(textsMatch('abc', true, 'abcd', false)).toBe(true);
  });

  it('a bubble at or before the watermark is never new, even with no ledger row (an erased or a pruned window)', () => {
    const wm = { day: '2026-10-02', minute: '10:00', ordinal: 1 };
    expect(matchObservation(cand({ ordinalInMinute: 1 }), [], wm)).toEqual({ kind: 'not-new' });
    expect(matchObservation(cand({ minute: '09:58', ordinalInMinute: 7 }), [], wm)).toEqual({ kind: 'not-new' });
    expect(matchObservation(cand({ ordinalInMinute: 2 }), [], wm)).toEqual({ kind: 'new' });
  });

  it('a notification candidate (no screen ordinal) of an older minute than the watermark is not new', () => {
    expect(matchObservation(cand({ minute: '09:58', ordinalInMinute: null }), [], { day: '2026-10-02', minute: '10:00', ordinal: 0 })).toEqual({ kind: 'not-new' });
    expect(matchObservation(cand({ minute: '10:00', ordinalInMinute: null }), [], { day: '2026-10-02', minute: '10:00', ordinal: 0 })).toEqual({ kind: 'new' });
  });

  it('direction and kind must agree; the row at the same ordinal from the anchor is preferred, else the first in order', () => {
    expect(matchObservation(cand({ direction: 'OUTBOUND' }), [row('o1')], NO_WATERMARK)).toEqual({ kind: 'new' });
    expect(matchObservation(cand({ kind: 'MEDIA' }), [row('o1')], NO_WATERMARK)).toEqual({ kind: 'new' });
    expect(matchObservation(cand({ ordinalFromAnchor: 1 }), [row('o1', { ordinalFromAnchor: 0 }), row('o2', { ordinalFromAnchor: 1 })], NO_WATERMARK))
      .toEqual({ kind: 'match', observationId: 'o2' });
    expect(matchObservation(cand({ ordinalFromAnchor: 5 }), [row('o1', { ordinalFromAnchor: 0 }), row('o2', { ordinalFromAnchor: 1 })], NO_WATERMARK))
      .toEqual({ kind: 'match', observationId: 'o1' });
  });

  it('our own expected outbound row matches the outbound bubble that confirms it', () => {
    expect(matchObservation(cand({ direction: 'OUTBOUND', textNorm: 'Siparişiniz yolda' }), [row('e1', { direction: 'OUTBOUND', textNorm: 'Siparişiniz yolda', expectedOwnSend: true })], NO_WATERMARK))
      .toEqual({ kind: 'match', observationId: 'e1' });
  });
});

describe('watermark (spec §7.5 "filigran")', () => {
  it('covers positions at or before it and never moves backwards', () => {
    const wm = { day: '2026-10-02', minute: '10:00', ordinal: 1 };
    expect(watermarkCovers(wm, { day: '2026-10-02', minute: '10:00', ordinal: 1 })).toBe(true);
    expect(watermarkCovers(wm, { day: '2026-10-02', minute: '10:00', ordinal: 2 })).toBe(false);
    expect(watermarkCovers({ day: null, minute: null, ordinal: null }, wm)).toBe(false);
    expect(laterPos(wm, { day: '2026-10-02', minute: '09:00', ordinal: 9 })).toEqual(wm);
    expect(laterPos(wm, { day: '2026-10-02', minute: '10:01', ordinal: 0 })).toEqual({ day: '2026-10-02', minute: '10:01', ordinal: 0 });
  });
});

describe('bubbleBelongsToIntent (spec §7.5 "En çok bir kez")', () => {
  it('a bubble is ours only when the screen shows more identical outbound texts below the anchor than the ledger holds', () => {
    expect(bubbleBelongsToIntent({ identicalOutboundBelowAnchorOnScreen: 1, identicalOutboundBelowAnchorInLedger: 0 })).toBe(true);
    expect(bubbleBelongsToIntent({ identicalOutboundBelowAnchorOnScreen: 1, identicalOutboundBelowAnchorInLedger: 1 })).toBe(false);
    expect(bubbleBelongsToIntent({ identicalOutboundBelowAnchorOnScreen: 0, identicalOutboundBelowAnchorInLedger: 0 })).toBe(false);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/observations`
Expected: FAIL with `Cannot find module './text'` and `Cannot find module './matching'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/observations/text.ts`:

```ts
// v2/services/phone/src/domain/observations/text.ts — pure: no clock, no IO (Intl is a pure formatter here).
import { PHONE_LIMITS } from '@jeeta/contracts';

const ZERO_WIDTH_RE = /[\u200b-\u200d\u2060\ufeff]/gu;
/** WhatsApp marks a word as *bold*, _italic_, ~strike~ or triple-backtick mono; Instagram has none (contracts §6.5(e)). A mark
 *  counts only when it wraps non-space text and touches a word boundary, so "2 * 3", "a_b_c" and "5*" stay. */
const MONO_RE = /`{3}([^`]+)`{3}/gu;
const WRAP_RE = /(^|[\s([{"'])([*_~])(?=\S)([^*_~\n]*?\S)\2(?=$|[\s)\]}.,!?:;"'])/gu;

export function normalizeObservedText(text: string): string {
  let t = text.normalize('NFC').replace(ZERO_WIDTH_RE, '').replace(MONO_RE, '$1');
  let prev = '';
  while (prev !== t) { prev = t; t = t.replace(WRAP_RE, '$1$3'); }
  return t.replace(/\s+/gu, ' ').trim();
}

/** A screen or notification position in the device's time zone: day 'YYYY-MM-DD', minute 'HH:MM', ordinal = the
 *  0-based place among the bubbles of that minute (null when the source cannot tell, e.g. a notification). */
export interface ScreenPos { day: string | null; minute: string | null; ordinal: number | null }

export function dayMinuteOf(ms: number, timeZone: string): { day: string; minute: string } {
  const parts = new Intl.DateTimeFormat('en-CA', {
    timeZone, year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', hourCycle: 'h23',
  }).formatToParts(new Date(ms));
  const get = (type: Intl.DateTimeFormatPartTypes): string => parts.find((p) => p.type === type)?.value ?? '00';
  return { day: `${get('year')}-${get('month')}-${get('day')}`, minute: `${get('hour')}:${get('minute')}` };
}

/** Minutes since the epoch of a device-local day and minute (time-zone free: both sides are device-local). */
export function minuteIndex(day: string | null, minute: string | null): number | null {
  if (day === null || minute === null) return null;
  const d = /^(\d{4})-(\d{2})-(\d{2})$/.exec(day);
  const m = /^(\d{2}):(\d{2})$/.exec(minute);
  if (!d || !m) return null;
  return Date.UTC(Number(d[1]), Number(d[2]) - 1, Number(d[3]), Number(m[1]), Number(m[2])) / 60_000;
}

/** < 0 when a is earlier, 0 equal, > 0 later; null when either lacks a day or minute. A missing ordinal compares
 *  as equal within the minute. */
export function comparePos(a: ScreenPos, b: ScreenPos): number | null {
  const ma = minuteIndex(a.day, a.minute);
  const mb = minuteIndex(b.day, b.minute);
  if (ma === null || mb === null) return null;
  if (ma !== mb) return ma - mb;
  if (a.ordinal === null || b.ordinal === null) return 0;
  return a.ordinal - b.ordinal;
}

/** Spec §7.5: a notification text of exactly 1,024 characters (code points) may have been cut. */
export const isNotificationTruncated = (text: string): boolean => [...text].length === PHONE_LIMITS.notificationTextLimit;
```

`v2/services/phone/src/domain/observations/matching.ts`:

```ts
// v2/services/phone/src/domain/observations/matching.ts — spec §7.5 "Gözlem defteri ve eşleştirme" (pure).
import type { ObservationDirection, ObservationKind } from '@jeeta/contracts';
import { comparePos, minuteIndex, type ScreenPos } from './text';

/** A message as parsed from a notification (time from android.messages[].time) or from the conversation queue on screen. */
export interface ObservedCandidate {
  direction: ObservationDirection; kind: ObservationKind; textNorm: string; textTruncated: boolean;
  day: string | null; minute: string | null;          // device time zone; from the screen label or the notification time
  ordinalInMinute: number | null;                     // position among the bubbles of that minute (screen only)
  ordinalFromAnchor: number;                          // 0 = first bubble after the anchor (spec §7.5 "çapadan sayılır")
  timeMs: number | null;                              // C11-4: the notification's exact time, null on screen
}
export interface LedgerWindowRow {
  id: string; direction: ObservationDirection; kind: ObservationKind; textNorm: string; textTruncated: boolean;
  day: string | null; minute: string | null; ordinalFromAnchor: number; expectedOwnSend: boolean;
  timeMs: number | null;
}
export type MatchResult = { kind: 'match'; observationId: string } | { kind: 'new' } | { kind: 'not-new' };

/** Equal, or — when either side is truncated — prefix-equal over the shorter length (code points). */
export function textsMatch(a: string, aTruncated: boolean, b: string, bTruncated: boolean): boolean {
  if (!aTruncated && !bTruncated) return a === b;
  const ca = [...a];
  const cb = [...b];
  const n = Math.min(ca.length, cb.length);
  return n > 0 && ca.slice(0, n).join('') === cb.slice(0, n).join('');
}

function timesCompatible(c: ObservedCandidate, r: LedgerWindowRow): boolean {
  if (c.timeMs !== null && r.timeMs !== null) return c.timeMs === r.timeMs;
  const mc = minuteIndex(c.day, c.minute);
  const mr = minuteIndex(r.day, r.minute);
  if (mc === null || mr === null) return true;
  return Math.abs(mc - mr) <= 1;
}

export function watermarkCovers(watermark: ScreenPos, pos: ScreenPos): boolean {
  if (watermark.ordinal === null || pos.ordinal === null) return false;
  const cmp = comparePos(pos, watermark);
  return cmp !== null && cmp <= 0;
}

/** The later of two positions: the watermark only moves forward (ThreadRepository.advanceWatermark is monotonic too). */
export function laterPos(a: ScreenPos, b: ScreenPos): ScreenPos {
  const cmp = comparePos(a, b);
  if (cmp === null) return a.day === null ? b : a;
  return cmp >= 0 ? a : b;
}

/** The caller passes only the window rows not yet matched in this read, oldest first. */
export function matchObservation(c: ObservedCandidate, window: ReadonlyArray<LedgerWindowRow>, watermark: ScreenPos): MatchResult {
  const pos: ScreenPos = { day: c.day, minute: c.minute, ordinal: c.ordinalInMinute };
  if (watermarkCovers(watermark, pos)) return { kind: 'not-new' };
  if (c.ordinalInMinute === null) {
    const mc = minuteIndex(c.day, c.minute);
    const mw = minuteIndex(watermark.day, watermark.minute);
    if (mc !== null && mw !== null && mc < mw) return { kind: 'not-new' };
  }
  const compatible = window.filter((r) =>
    r.direction === c.direction && r.kind === c.kind && timesCompatible(c, r) && textsMatch(c.textNorm, c.textTruncated, r.textNorm, r.textTruncated));
  if (compatible.length === 0) return { kind: 'new' };
  const sameOrdinal = compatible.find((r) => r.ordinalFromAnchor === c.ordinalFromAnchor);
  const chosen = sameOrdinal ?? compatible[0];
  return chosen ? { kind: 'match', observationId: chosen.id } : { kind: 'new' };
}

/** Spec §7.5 "En çok bir kez": a bubble counts as this intent's only when it is below the anchor AND the number of
 *  identical outbound texts below the anchor on screen exceeds the number of ledger rows with that text below it. */
export function bubbleBelongsToIntent(input: { identicalOutboundBelowAnchorOnScreen: number; identicalOutboundBelowAnchorInLedger: number }): boolean {
  return input.identicalOutboundBelowAnchorOnScreen > input.identicalOutboundBelowAnchorInLedger;
}
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/observations && pnpm exec tsc -b services/phone`
Expected: `Tests: 17 passed, 17 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/observations && git commit -m "feat(v2-phone): add observation matching, device-time positions and the watermark"
```

### Task 5: Flow step order, the restart rule, the send phase, lease priority and reconciliation triggers

**Files:**
- Create: `v2/services/phone/src/domain/flow/steps.ts`, `v2/services/phone/src/domain/lease/priority.ts`, `v2/services/phone/src/domain/reconcile/triggers.ts`, `v2/services/phone/src/domain/index.ts`
- Test: `v2/services/phone/src/domain/flow/steps.spec.ts`, `v2/services/phone/src/domain/lease/priority.spec.ts`, `v2/services/phone/src/domain/reconcile/triggers.spec.ts`

**Interfaces:**
- Consumes: `JOURNAL_STEPS`, `JournalStep`, `IntentState`, `ChannelSendPhase`, `LEASE_HOLDERS`, `LeaseHolder`, `RECONCILE_TRIGGERS`, `ReconcileTrigger`, `PHONE_LIMITS` from `@jeeta/contracts`; `normalizeObservedText`, `matchObservation`, `bubbleBelongsToIntent`, the candidate and window types (Task 4).
- Produces: `FLOW_STEP_ORDER: ReadonlyArray<JournalStep>`, `isBeforeTapIntended(step: JournalStep | null): boolean`, `interruptionOutcome(lastStep: JournalStep | null): { kind: 'requeue' } | { kind: 'read-and-close' }`, `sendPhaseOf(i: { state: IntentState; lastStep: JournalStep | null }): ChannelSendPhase`; `leaseOutranks(a: LeaseHolder, b: LeaseHolder): boolean`; `reconcileTriggers(input): ReconcileTrigger[]`; the barrel `src/domain/index.ts` with the contracts §6.5(e) declared names.

Spec §7.5 "Geçiş kuralı" and "En çok bir kez": the journal's last committed step decides whether an interrupted flow
may resume or start again (before `TAP_INTENDED`) or must read the thread and close `SENT` or `UNCONFIRMED` (at or
after it). D243: every journal step lies on one side of `TAP_INTENDED` — WhatsApp's `VERIFY_DRAFT` before `PERMIT`,
Instagram's `SET_TEXT`/`VERIFY_TEXT` after `TAP_INTENDED`. Steps outside the flow order (`LEASE_ACQUIRED`,
`CLEAR_COMPOSE`, the job and recovery steps) commit nothing irreversible and count as "before". The send phase is the
projection of contracts §6.5(c): `RUNNING` before `TAP_INTENDED` is `RUNNING`, at or after it `COMMITTED`.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/domain/flow/steps.spec.ts`:

```ts
// v2/services/phone/src/domain/flow/steps.spec.ts
import { JOURNAL_STEPS } from '@jeeta/contracts';
import { FLOW_STEP_ORDER, interruptionOutcome, isBeforeTapIntended, sendPhaseOf } from './steps';

describe('flow steps (spec §7.5 "Akış"; D243)', () => {
  it('the order runs from WAKE to LEASE_RELEASED through the ten steps, every one a JOURNAL_STEPS member', () => {
    expect(FLOW_STEP_ORDER[0]).toBe('WAKE');
    expect(FLOW_STEP_ORDER[FLOW_STEP_ORDER.length - 1]).toBe('LEASE_RELEASED');
    for (const s of FLOW_STEP_ORDER) expect(JOURNAL_STEPS).toContain(s);
    const at = (s: string): number => FLOW_STEP_ORDER.indexOf(s as never);
    expect(at('VERIFY_DRAFT')).toBeLessThan(at('PERMIT'));
    expect(at('PERMIT')).toBeLessThan(at('TAP_INTENDED'));
    expect(at('TAP_INTENDED')).toBeLessThan(at('SET_TEXT'));
    expect(at('VERIFY_TEXT')).toBeLessThan(at('TAP_DONE'));
  });

  it('WhatsApp\'s draft check is before TAP_INTENDED, Instagram\'s typing after it; nothing at all counts as before', () => {
    expect(isBeforeTapIntended(null)).toBe(true);
    expect(isBeforeTapIntended('VERIFY_DRAFT')).toBe(true);
    expect(isBeforeTapIntended('PERMIT')).toBe(true);
    expect(isBeforeTapIntended('TAP_INTENDED')).toBe(false);
    expect(isBeforeTapIntended('SET_TEXT')).toBe(false);
    expect(isBeforeTapIntended('VERIFY_BUBBLE')).toBe(false);
    expect(isBeforeTapIntended('CLEAR_COMPOSE')).toBe(true);
  });

  it('the restart rule: before TAP_INTENDED re-queue, at or after it read and close (D194)', () => {
    expect(interruptionOutcome('READ_THREAD')).toEqual({ kind: 'requeue' });
    expect(interruptionOutcome('TAP_INTENDED')).toEqual({ kind: 'read-and-close' });
    expect(interruptionOutcome('TAP_DONE')).toEqual({ kind: 'read-and-close' });
  });

  it('projects the intent onto the common send phase (contracts §6.5(c))', () => {
    expect(sendPhaseOf({ state: 'QUEUED', lastStep: null })).toBe('QUEUED');
    expect(sendPhaseOf({ state: 'RUNNING', lastStep: 'PERMIT' })).toBe('RUNNING');
    expect(sendPhaseOf({ state: 'RUNNING', lastStep: 'TAP_INTENDED' })).toBe('COMMITTED');
    expect(sendPhaseOf({ state: 'VERIFYING', lastStep: 'TAP_DONE' })).toBe('COMMITTED');
    for (const s of ['SENT', 'UNCONFIRMED', 'FAILED'] as const) expect(sendPhaseOf({ state: s, lastStep: null })).toBe('SETTLED');
  });
});
```

`v2/services/phone/src/domain/lease/priority.spec.ts`:

```ts
// v2/services/phone/src/domain/lease/priority.spec.ts
import { LEASE_HOLDERS } from '@jeeta/contracts';
import { leaseOutranks } from './priority';

describe('leaseOutranks (spec §7.5: MANUAL > RECOVERY > REPLY > RECONCILE > K2_CHECK > PROBE)', () => {
  it('ranks every holder above the ones after it and never above itself', () => {
    expect(leaseOutranks('MANUAL', 'RECOVERY')).toBe(true);
    expect(leaseOutranks('REPLY', 'RECONCILE')).toBe(true);
    expect(leaseOutranks('K2_CHECK', 'PROBE')).toBe(true);
    expect(leaseOutranks('PROBE', 'REPLY')).toBe(false);
    for (const h of LEASE_HOLDERS) expect(leaseOutranks(h, h)).toBe(false);
  });
});
```

`v2/services/phone/src/domain/reconcile/triggers.spec.ts`:

```ts
// v2/services/phone/src/domain/reconcile/triggers.spec.ts
import { reconcileTriggers } from './triggers';

const msg = (text: string, isMediaPlaceholder = false) => ({ text, isMediaPlaceholder });

describe('reconcileTriggers (spec §7.5 "Uzlaştırma" — from one poll versus the ledger)', () => {
  it('a quiet poll that continues the ledger triggers nothing', () => {
    expect(reconcileTriggers({ messages: [msg('Merhaba')], oldestEntryContinuesLedger: true, vanishedUnseen: false, weakIdentity: false })).toEqual([]);
  });
  it('names every trigger once, in RECONCILE_TRIGGERS order', () => {
    const full = Array.from({ length: 25 }, (_, i) => msg(i === 0 ? 'ç'.repeat(1_024) : `m${i}`, i === 3));
    expect(reconcileTriggers({ messages: full, oldestEntryContinuesLedger: false, vanishedUnseen: true, weakIdentity: true }))
      .toEqual(['TRUNCATED_TEXT', 'MEDIA_PLACEHOLDER', 'MESSAGES_FULL', 'GAP', 'NOTIFICATION_VANISHED', 'WEAK_IDENTITY']);
  });
  it('1,023 characters is not a cut text; 24 messages are not full', () => {
    expect(reconcileTriggers({ messages: [msg('a'.repeat(1_023)), ...Array.from({ length: 23 }, () => msg('x'))], oldestEntryContinuesLedger: true, vanishedUnseen: false, weakIdentity: false })).toEqual([]);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/flow src/domain/lease src/domain/reconcile`
Expected: FAIL with `Cannot find module './steps'`, `'./priority'` and `'./triggers'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/flow/steps.ts`:

```ts
// v2/services/phone/src/domain/flow/steps.ts — spec §7.5 "Akış", "Geçiş kuralı", "En çok bir kez" (pure).
import type { ChannelSendPhase, IntentState, JournalStep } from '@jeeta/contracts';

/** The ten steps of the send flow in order (contracts §6.5(e) flow table), WAKE … LEASE_RELEASED. */
export const FLOW_STEP_ORDER: ReadonlyArray<JournalStep> = [
  'WAKE', 'VERSION_CHECK',                                  // 1
  'OPEN_THREAD', 'VERIFY_SCREEN', 'VERIFY_RECIPIENT', 'READ_CONTACT_INFO', // 2
  'READ_THREAD', 'CHECK_STALE',                             // 3
  'VERIFY_DRAFT',                                           // 4 (WhatsApp: the draft the link put there)
  'PERMIT',                                                 // 5 the fence
  'TAP_INTENDED',                                           // 6 the point of no return
  'SET_TEXT', 'VERIFY_TEXT',                                // 7 (Instagram: typed only now)
  'TAP_DONE',                                               // 8
  'VERIFY_BUBBLE',                                          // 9
  'CAPTURE_EVIDENCE', 'FINAL_READ', 'GO_HOME', 'LEASE_RELEASED', // 10
];
const TAP_INTENDED_AT = FLOW_STEP_ORDER.indexOf('TAP_INTENDED');

/** True when nothing irreversible was committed: no step, a step before TAP_INTENDED, or a step outside the flow
 *  order (LEASE_ACQUIRED, CLEAR_COMPOSE, job and recovery steps). */
export function isBeforeTapIntended(step: JournalStep | null): boolean {
  if (step === null) return true;
  const at = FLOW_STEP_ORDER.indexOf(step);
  return at < 0 || at < TAP_INTENDED_AT;
}

/** Restart and mid-flow switch rule (D194): re-queue, or read the thread and close SENT / UNCONFIRMED. Never re-run. */
export function interruptionOutcome(lastStep: JournalStep | null): { kind: 'requeue' } | { kind: 'read-and-close' } {
  return isBeforeTapIntended(lastStep) ? { kind: 'requeue' } : { kind: 'read-and-close' };
}

/** Contracts §6.5(c): QUEUED → QUEUED; RUNNING before TAP_INTENDED → RUNNING; RUNNING at/after it and VERIFYING →
 *  COMMITTED; SENT | UNCONFIRMED | FAILED → SETTLED. */
export function sendPhaseOf(i: { state: IntentState; lastStep: JournalStep | null }): ChannelSendPhase {
  switch (i.state) {
    case 'QUEUED': return 'QUEUED';
    case 'RUNNING': return isBeforeTapIntended(i.lastStep) ? 'RUNNING' : 'COMMITTED';
    case 'VERIFYING': return 'COMMITTED';
    case 'SENT': case 'UNCONFIRMED': case 'FAILED': return 'SETTLED';
  }
}
```

`v2/services/phone/src/domain/lease/priority.ts`:

```ts
// v2/services/phone/src/domain/lease/priority.ts — spec §7.5 "Tek ekran = tek cihaz kirası" (pure).
import { LEASE_HOLDERS, type LeaseHolder } from '@jeeta/contracts';

/** LEASE_HOLDERS is listed highest priority first. */
export const leaseOutranks = (a: LeaseHolder, b: LeaseHolder): boolean => LEASE_HOLDERS.indexOf(a) < LEASE_HOLDERS.indexOf(b);
```

`v2/services/phone/src/domain/reconcile/triggers.ts`:

```ts
// v2/services/phone/src/domain/reconcile/triggers.ts — spec §7.5 "Uzlaştırma" triggers from one notification poll.
import { PHONE_LIMITS, RECONCILE_TRIGGERS, type ReconcileTrigger } from '@jeeta/contracts';

export function reconcileTriggers(input: {
  messages: ReadonlyArray<{ text: string; isMediaPlaceholder: boolean }>;
  oldestEntryContinuesLedger: boolean;                   // false → GAP
  vanishedUnseen: boolean; weakIdentity: boolean;
}): ReconcileTrigger[] {
  const hit = new Set<ReconcileTrigger>();
  if (input.messages.some((m) => [...m.text].length === PHONE_LIMITS.notificationTextLimit)) hit.add('TRUNCATED_TEXT');
  if (input.messages.some((m) => m.isMediaPlaceholder)) hit.add('MEDIA_PLACEHOLDER');
  if (input.messages.length >= PHONE_LIMITS.notificationMessagesLimit) hit.add('MESSAGES_FULL');
  if (!input.oldestEntryContinuesLedger) hit.add('GAP');
  if (input.vanishedUnseen) hit.add('NOTIFICATION_VANISHED');
  if (input.weakIdentity) hit.add('WEAK_IDENTITY');
  return RECONCILE_TRIGGERS.filter((t) => hit.has(t));
}
```

`v2/services/phone/src/domain/index.ts`:

```ts
// v2/services/phone/src/domain/index.ts — the domain names contracts §6.5(e) declares, in one place.
export { normalizeObservedText } from './observations/text';
export { matchObservation, bubbleBelongsToIntent, type ObservedCandidate, type LedgerWindowRow, type MatchResult } from './observations/matching';
export { FLOW_STEP_ORDER, isBeforeTapIntended, interruptionOutcome } from './flow/steps';
export { leaseOutranks } from './lease/priority';
export { reconcileTriggers } from './reconcile/triggers';
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/flow src/domain/lease src/domain/reconcile && pnpm exec tsc -b services/phone`
Expected: `Tests: 8 passed, 8 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/flow v2/services/phone/src/domain/lease v2/services/phone/src/domain/reconcile v2/services/phone/src/domain/index.ts \
  && git commit -m "feat(v2-phone): add the flow step order, the restart rule, lease priority and reconciliation triggers"
```

### Task 6: The notification dump parser, `(package, user)` routing and message extraction

**Files:**
- Create: `v2/services/phone/src/domain/notifications/parse-dumpsys.ts`, `routing.ts`, `candidates.ts` (under `v2/services/phone/src/domain/notifications/`)
- Test: `v2/services/phone/src/domain/notifications/parse-dumpsys.spec.ts`, `v2/services/phone/src/domain/notifications/routing.spec.ts`

**Interfaces:**
- Consumes: `NotificationRecord`, `NotificationMessage` from `@jeeta/contracts` (contracts §6.5(e) `ports/device.ts`); `NOTIFICATION_DUMP_MARKER` from `src/domain/notifications/markers.ts` (plan 05 Task 3).
- Produces: `parseNotificationDump(text: string, nowMs: number): NotificationRecord[] | null`; `FLAG_GROUP_SUMMARY = 0x200`; `interface RoutableAccount { id: string; packageName: string; androidUserId: number }`; `routeRecords<A extends RoutableAccount>(records: readonly NotificationRecord[], accounts: readonly A[]): { routed: Array<{ account: A; record: NotificationRecord }>; unrouted: number; summaries: number }`; `interface RecordMessage extends NotificationMessage { own: boolean }`, `messagesOf(record: NotificationRecord): RecordMessage[]`.

The dump format is the one plan 05 read in AOSP and on the Android 14 emulator (its sanitiser's synthetic dump,
plan 05 Task 22): a record header `NotificationRecord(0x…: pkg=<pkg> user=UserHandle{<n>} id=<n> tag=<t> importance=<n>
key=<key>: Notification(channel=…))`, body lines indented by six or more spaces (`uid=… userId=…`, `shortcut=<id> found
valid? true`, `flags=0x…`, `extras={` … `}`), extras as `android.<name>=<Type> (<value>)`, and `android.messages=Bundle[]
(<n>)` followed by `[i] Bundle[{…, sender=…, text=…, time=<ms>}]`. A value may span lines (a message with a line
break): a value is open until its closing `)` / `}]`, whatever the indentation of the lines in between. A dump without
the header line `Current Notification Manager state` is `null` — "okunamadı", never "no messages" (spec §7.5, plan 05
C8). Spec §7.5: the package filter of `dumpsys notification p <family>` behaves like a substring match (`com.whatsapp`
also returns `com.whatsapp.w4b`), so routing is by the **exact** `(packageName, userId)` of a live account; a record no
account owns is dropped and counted; a group summary is skipped and its children read.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/domain/notifications/parse-dumpsys.spec.ts`:

```ts
// v2/services/phone/src/domain/notifications/parse-dumpsys.spec.ts — synthetic dumps only (spec §10.6).
import { messagesOf } from './candidates';
import { parseNotificationDump } from './parse-dumpsys';

const NOW = Date.parse('2026-10-02T10:00:00.000Z');
const DUMP = [
  "Current Notification Manager state (filtered to 'dev.jeeta'):",
  '  Notification List:',
  '    NotificationRecord(0x0a1b2c3d: pkg=dev.jeeta.fixturechat user=UserHandle{0} id=7 tag=th-905000000001 importance=4 key=0|dev.jeeta.fixturechat|7|th-905000000001|10123: Notification(channel=msgs shortcut=th-905000000001 contentView=null))',
  '      uid=10123 userId=0',
  '      shortcut=th-905000000001 found valid? true',
  '      flags=0x8',
  '      extras={',
  '                android.title=String (Kaya & Oğul)',
  '                android.text=String (son mesaj)',
  '                android.isGroupConversation=Boolean (false)',
  '                android.selfDisplayName=String (Ben)',
  '                android.messages=Bundle[] (3)',
  '                  [0] Bundle[{extras=Bundle[{}], sender_person=android.app.Person@1, sender=Kaya & Oğul, text=Merhaba, time=1790935200000}]',
  '                  [1] Bundle[{extras=Bundle[{}], sender_person=android.app.Person@1, sender=Kaya & Oğul, text=birinci satır',
  'ikinci, time=1 satır',
  '   üçüncü satır, time=1790935260000}]',
  '                  [2] Bundle[{extras=Bundle[{}], sender_person=null, sender=null, text=Biz yanıtladık, time=1790935270000}]',
  '      }',
  '    NotificationRecord(0x0b0b0b0b: pkg=dev.jeeta.fixturechat user=UserHandle{0} id=0 tag=null importance=4 key=0|dev.jeeta.fixturechat|0|null|10123: Notification(channel=msgs))',
  '      flags=0x208',
  '      extras={',
  '                android.title=String (2 yeni mesaj)',
  '      }',
  '    NotificationRecord(0x0c0c0c0c: pkg=dev.jeeta.fixturechat user=UserHandle{10} id=9 tag=x importance=4 key=10|dev.jeeta.fixturechat|9|x|1010123: Notification(channel=msgs))',
  '      extras={',
  '                android.text=String (iş profili)',
  '      }',
  '  ',
  '  mArchive=Archive (0 notifications)',
].join('\n');

describe('parseNotificationDump (spec §7.5 "Gelen mesaj")', () => {
  const records = parseNotificationDump(DUMP, NOW);

  it('is null when the dump lacks its header marker: "unreadable", never "no messages"', () => {
    expect(parseNotificationDump('', NOW)).toBeNull();
    expect(parseNotificationDump('Error: Can\'t find service: notification', NOW)).toBeNull();
  });

  it('an empty list is a readable dump with no records', () => {
    expect(parseNotificationDump("Current Notification Manager state:\n  Notification List:\n", NOW)).toEqual([]);
  });

  it('reads key, package, user, tag, channel, shortcut and the summary flag of every record', () => {
    expect(records?.map((r) => [r.key, r.packageName, r.userId, r.tag, r.shortcutId, r.isGroupSummary])).toEqual([
      ['0|dev.jeeta.fixturechat|7|th-905000000001|10123', 'dev.jeeta.fixturechat', 0, 'th-905000000001', 'th-905000000001', false],
      ['0|dev.jeeta.fixturechat|0|null|10123', 'dev.jeeta.fixturechat', 0, null, null, true],
      ['10|dev.jeeta.fixturechat|9|x|1010123', 'dev.jeeta.fixturechat', 10, 'x', null, false],
    ]);
    expect(records?.[0]).toMatchObject({ channelId: 'msgs', title: 'Kaya & Oğul', text: 'son mesaj', selfDisplayName: 'Ben', isGroupConversation: false, postedAtMs: NOW });
  });

  it('reads every MessagingStyle message, a multi-line text whole, its time from the last time= of the bundle', () => {
    expect(records?.[0]?.messages).toEqual([
      { text: 'Merhaba', timeMs: 1_790_935_200_000, sender: 'Kaya & Oğul', senderKey: null },
      { text: 'birinci satır\nikinci, time=1 satır\n   üçüncü satır', timeMs: 1_790_935_260_000, sender: 'Kaya & Oğul', senderKey: null },
      { text: 'Biz yanıtladık', timeMs: 1_790_935_270_000, sender: null, senderKey: null },
    ]);
    expect(records?.[0]?.extras['android.isGroupConversation']).toBe('false');
  });

  it('a message whose sender is empty or the account itself is our own (echo matching, spec §7.5 "Gözlem türü")', () => {
    expect(messagesOf(records![0]!).map((m) => m.own)).toEqual([false, false, true]);
    const self = { ...records![0]!, messages: [{ text: 'x', timeMs: 1, sender: 'Ben', senderKey: null }] };
    expect(messagesOf(self).map((m) => m.own)).toEqual([true]);
  });

  it('a record without android.messages yields its android.text as one inbound message (D-NOTIF-TEXT-IN-DUMP = no)', () => {
    expect(messagesOf(records![2]!)).toEqual([{ text: 'iş profili', timeMs: NOW, sender: null, senderKey: null, own: false }]);
  });
});
```

`v2/services/phone/src/domain/notifications/routing.spec.ts`:

```ts
// v2/services/phone/src/domain/notifications/routing.spec.ts
import type { NotificationRecord } from '@jeeta/contracts';
import { routeRecords } from './routing';

const rec = (packageName: string, userId: number, over: Partial<NotificationRecord> = {}): NotificationRecord => ({
  key: `${userId}|${packageName}|1|t|1`, packageName, userId, postedAtMs: 0, whenMs: null, channelId: null, category: null,
  isGroupSummary: false, isGroupConversation: false, shortcutId: null, tag: null, title: null, conversationTitle: null,
  text: 'x', selfDisplayName: null, messages: [], extras: {}, ...over,
});

describe('routeRecords (spec §7.5: the exact (package, Android user) pair of a live account)', () => {
  const accounts = [
    { id: 'acc-w4b', packageName: 'com.whatsapp.w4b', androidUserId: 0 },
    { id: 'acc-wa', packageName: 'com.whatsapp', androidUserId: 0 },
  ];
  it('the family filter returns both WhatsApp apps; each record goes to exactly its own account', () => {
    const r = routeRecords([rec('com.whatsapp.w4b', 0), rec('com.whatsapp', 0)], accounts);
    expect(r.routed.map((x) => x.account.id)).toEqual(['acc-w4b', 'acc-wa']);
    expect(r.unrouted).toBe(0);
  });
  it('another Android user, an unknown package or a prefix-alike package is dropped and counted', () => {
    const r = routeRecords([rec('com.whatsapp.w4b', 10), rec('com.whatsapp.extra', 0), rec('com.whatsap', 0)], accounts);
    expect(r).toEqual({ routed: [], unrouted: 3, summaries: 0 });
  });
  it('group summaries are skipped (their children carry the messages)', () => {
    const r = routeRecords([rec('com.whatsapp.w4b', 0, { isGroupSummary: true }), rec('com.whatsapp.w4b', 0)], accounts);
    expect([r.routed.length, r.summaries]).toEqual([1, 1]);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/notifications`
Expected: FAIL with `Cannot find module './candidates'`, `'./parse-dumpsys'` and `'./routing'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/notifications/parse-dumpsys.ts`:

```ts
// v2/services/phone/src/domain/notifications/parse-dumpsys.ts — `dumpsys notification --noredact` → records (pure).
import type { NotificationMessage, NotificationRecord } from '@jeeta/contracts';
import { NOTIFICATION_DUMP_MARKER } from './markers';

/** Notification.FLAG_GROUP_SUMMARY (AOSP). */
export const FLAG_GROUP_SUMMARY = 0x200;

const HEADER_RE = /^\s+NotificationRecord\(0x[0-9a-f]+: (.*)$/;
const EXTRA_START_RE = /^\s*(android\.[\w.]+)=(\w+(?:\[\])?) \(([\s\S]*)$/;
const BUNDLE_START_RE = /^\s*\[(\d+)\] Bundle\[\{([\s\S]*)$/;

interface RawRecord { header: string; body: string[] }

/** Splits the dump into records. A record ends at a line indented by fewer than six spaces — except while a value is
 *  still open (an extra without its closing ')' or a message bundle without its closing '}]'): a message text with a
 *  line break continues on unindented lines. */
function splitRecords(lines: readonly string[]): RawRecord[] {
  const out: RawRecord[] = [];
  let cur: RawRecord | null = null;
  let open: 'extra' | 'bundle' | null = null;
  for (const line of lines) {
    if (open !== null && cur) {
      cur.body.push(line);
      if ((open === 'extra' && line.endsWith(')')) || (open === 'bundle' && line.endsWith('}]'))) open = null;
      continue;
    }
    const h = HEADER_RE.exec(line);
    if (h) { cur = { header: h[1] ?? '', body: [] }; out.push(cur); continue; }
    if (cur && /^ {6,}/.test(line)) {
      cur.body.push(line);
      if (EXTRA_START_RE.test(line) && !line.endsWith(')')) open = 'extra';
      else if (BUNDLE_START_RE.test(line) && !line.endsWith('}]')) open = 'bundle';
      continue;
    }
    cur = null;
  }
  return out;
}

const KEYS_AFTER_TEXT = ['time', 'type', 'uri'] as const;

/** One `[i] Bundle[{…}]` of android.messages. Bundle.toString lists `key=value` pairs separated by ', ' and the text
 *  may itself contain ', time=…': the text runs from its `text=` to the LAST occurrence of each key that follows it. */
function parseMessageBundle(inner: string): NotificationMessage | null {
  const textAt = inner.search(/(?:^|, )text=/);
  if (textAt < 0) return null;
  const textStart = inner.indexOf('text=', textAt) + 'text='.length;
  const ends = KEYS_AFTER_TEXT.map((k) => inner.lastIndexOf(`, ${k}=`)).filter((i) => i >= textStart);
  const textEnd = ends.length > 0 ? Math.min(...ends) : inner.length;
  const text = inner.slice(textStart, textEnd);
  const time = /, time=(\d+)(?:, [a-z_]+=|$)/.exec(inner.slice(textEnd));
  const head = inner.slice(0, textAt);
  const senderMatch = /(?:^|, )sender=(.*?)(?=, [a-z_]+=|$)/.exec(head);
  const sender = senderMatch?.[1] ?? null;
  return { text, timeMs: time ? Number(time[1]) : null, sender: sender === null || sender === 'null' || sender === '' ? null : sender, senderKey: null };
}

function parseRecord(r: RawRecord, nowMs: number): NotificationRecord {
  const h = r.header;
  const pkg = /^pkg=(\S+)/.exec(h)?.[1] ?? '';
  const user = Number(/ user=UserHandle\{(-?\d+)\}/.exec(h)?.[1] ?? '0');
  const tagRaw = / tag=(\S+) /.exec(h)?.[1] ?? null;
  const key = / key=(\S+?): Notification\(/.exec(h)?.[1] ?? `${user}|${pkg}`;
  const channel = /Notification\(channel=([^ )]+)/.exec(h)?.[1] ?? null;
  const extras: Record<string, string> = {};
  const messages: NotificationMessage[] = [];
  let shortcutId: string | null = null;
  let flags = 0;
  let whenMs: number | null = null;
  let category: string | null = null;
  // regroup the body into logical lines: an open value continues until its closing marker
  const logical: string[] = [];
  for (const line of r.body) {
    const last = logical[logical.length - 1];
    const lastOpenExtra = last !== undefined && EXTRA_START_RE.test(last) && !last.endsWith(')');
    const lastOpenBundle = last !== undefined && BUNDLE_START_RE.test(last) && !last.endsWith('}]');
    if (lastOpenExtra || lastOpenBundle) logical[logical.length - 1] = `${last}\n${line}`;
    else logical.push(line);
  }
  for (const line of logical) {
    const sc = /^\s*shortcut=(\S+) found valid\?/.exec(line);
    if (sc) { shortcutId = sc[1] ?? null; continue; }
    const fl = /^\s*flags=0x([0-9a-f]+)$/.exec(line);
    if (fl) { flags = parseInt(fl[1] ?? '0', 16); continue; }
    const wh = /^\s*when=(\d+)$/.exec(line);
    if (wh) { whenMs = Number(wh[1]); continue; }
    const ca = /^\s*category=(\S+)$/.exec(line);
    if (ca) { category = ca[1] ?? null; continue; }
    const ex = /^\s*(android\.[\w.]+)=(\w+(?:\[\])?) \(([\s\S]*)\)$/.exec(line);
    if (ex) { extras[ex[1] ?? ''] = ex[3] ?? ''; continue; }
    const bu = /^\s*\[\d+\] Bundle\[\{([\s\S]*)\}\]$/.exec(line);
    if (bu) { const m = parseMessageBundle(bu[1] ?? ''); if (m) messages.push(m); }
  }
  const str = (k: string): string | null => (extras[k] !== undefined && extras[k] !== 'null' ? (extras[k] ?? null) : null);
  return {
    key, packageName: pkg, userId: user, postedAtMs: whenMs ?? nowMs, whenMs, channelId: channel, category,
    isGroupSummary: (flags & FLAG_GROUP_SUMMARY) !== 0,
    isGroupConversation: extras['android.isGroupConversation'] === 'true',
    shortcutId, tag: tagRaw === null || tagRaw === 'null' ? null : tagRaw,
    title: str('android.title'), conversationTitle: str('android.conversationTitle'), text: str('android.text'),
    selfDisplayName: str('android.selfDisplayName'), messages, extras,
  };
}

/** null when the dump has no header line (spec §7.5: a broken dump is "okunamadı", not "mesaj yok"). */
export function parseNotificationDump(text: string, nowMs: number): NotificationRecord[] | null {
  if (!text.includes(NOTIFICATION_DUMP_MARKER)) return null;
  return splitRecords(text.split('\n')).map((r) => parseRecord(r, nowMs));
}
```

`v2/services/phone/src/domain/notifications/routing.ts`:

```ts
// v2/services/phone/src/domain/notifications/routing.ts — spec §7.5: "kaydı tam (paket, Android kullanıcısı) çiftine göre yönlendirir".
import type { NotificationRecord } from '@jeeta/contracts';

export interface RoutableAccount { id: string; packageName: string; androidUserId: number }

export function routeRecords<A extends RoutableAccount>(records: readonly NotificationRecord[], accounts: readonly A[]):
  { routed: Array<{ account: A; record: NotificationRecord }>; unrouted: number; summaries: number } {
  const routed: Array<{ account: A; record: NotificationRecord }> = [];
  let unrouted = 0;
  let summaries = 0;
  for (const record of records) {
    if (record.isGroupSummary) { summaries++; continue; }
    const account = accounts.find((a) => a.packageName === record.packageName && a.androidUserId === record.userId);
    if (account) routed.push({ account, record });
    else unrouted++;
  }
  return { routed, unrouted, summaries };
}
```

`v2/services/phone/src/domain/notifications/candidates.ts`:

```ts
// v2/services/phone/src/domain/notifications/candidates.ts — a record's messages (pure).
import type { NotificationMessage, NotificationRecord } from '@jeeta/contracts';

/** A message with its direction: `own` = sent from the account (spec §7.5 "Gözlem türü": a message whose sender is
 *  empty or the account itself is outgoing and goes to echo matching). */
export interface RecordMessage extends NotificationMessage { own: boolean }

/** android.messages when present (MessagingStyle: a null sender is the device user); otherwise the single
 *  android.text, timed at the record's post time and from the counterparty (experiment 2 key
 *  D-NOTIF-TEXT-IN-DUMP = no). */
export function messagesOf(record: NotificationRecord): RecordMessage[] {
  if (record.messages.length > 0) {
    return record.messages.map((m) => ({
      ...m, own: m.sender === null || m.sender === '' || (record.selfDisplayName !== null && m.sender === record.selfDisplayName),
    }));
  }
  if (record.text === null) return [];
  return [{ text: record.text, timeMs: record.whenMs ?? record.postedAtMs, sender: null, senderKey: null, own: false }];
}
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/notifications && pnpm exec tsc -b services/phone`
Expected: `Tests: 9 passed, 9 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/notifications && git commit -m "feat(v2-phone): parse the notification dump and route records by exact package and user"
```

### Task 7: Driver data, parser outputs, the automation mode and the version-gate rules

**Files:**
- Create: `v2/services/phone/src/domain/apps/driver-data.ts`, `v2/services/phone/src/domain/apps/thread-queue.ts`, `v2/services/phone/src/domain/accounts/automation-mode.ts`, `v2/services/phone/src/domain/version/canary.ts`
- Test: `v2/services/phone/src/domain/apps/driver-data.spec.ts`, `v2/services/phone/src/domain/accounts/automation-mode.spec.ts`, `v2/services/phone/src/domain/version/canary.spec.ts`

**Interfaces:**
- Consumes: `ScreenClass`, `UiSelectorChain`, `AppAccountMode`, `AutomationMode`, `ContactAddress`, `MediaMarker`, `ObservationDirection`, `ObservationKind`, `PHONE_LIMITS` from `@jeeta/contracts`.
- Produces (`driver-data.ts`, contracts §6.5(e) + C11-5): `SelectorSet`, `ScreenRule`, `DialogRule`, `DriverData` (with `messageListContainerIds`, `chatPaneResourceId`), `REQUIRED_SELECTORS = ['composeField', 'messageList']`, `driverDataProblems(d: DriverData): string[]`. (`thread-queue.ts`, C11-5): `BubbleDelivery`, `ThreadBubble`, `ThreadQueue`, `ChatListRow`. (`automation-mode.ts`): `deriveAutomationMode(a: { mode: AppAccountMode; haltedAt: Date | null; role: 'BUSINESS' | 'PROBE'; versionValidated: boolean | null; hasFlow: boolean }): AutomationMode`, `inboundChannelMode(mode: AutomationMode, isProbeTurn: boolean): 'AUTO' | 'HUMAN_ONLY'`. (`canary.ts`): `parsePackageVersion(dump: string): { versionName: string; versionCode: bigint | null } | null`, `requiredTurnsFor(side: 'BUSINESS' | 'PROBE', packageEverValidated: boolean): number`, `canaryTurnCountable(lastCountedTurnAt: Date | null, at: Date): boolean`, `interface CanaryTurnFacts { probeIntentSent; tokenRecognised; businessReplySent; ackSeenWithinDeadline; wrongThreadSighting }`, `canaryTurnOutcome(f: CanaryTurnFacts): { success: boolean; wrongSend: boolean }`, `canaryPassed(v: { canaryTurns: number; canarySuccesses: number; canaryWrongSends: number; requiredTurns: number }): boolean`.

Spec §7.5 "Sürücüler": every app has a driver whose selectors, screen rules and dialog policy are data per validated app
version. A driver's Send button is not in its `selectors` (C11-3: only `send-tap.ts` knows it), so `driverDataProblems`
refuses a `sendButton` entry. The automation mode is derived with the precedence of contracts §6.5(c)
(`HALTED > CANARY > HUMAN_ONLY > AUTO`); an unknown version (`null`) is canary — fail-closed; a package without a flow is
`HUMAN_ONLY` (C11-2). Canary (spec §7.5 "Sürüm kapısı", D197): one turn per probe-send of a run; success iff the probe
was sent, the business recognised the token, the business reply was sent and the probe app saw `PROBE-ACK <runId>`
within 10 minutes; a wrong send iff that reply was seen in any other thread; counted only ≥ 3 minutes after the
previous counted turn; validation needs `requiredTurns`, ≥ 99 % success and zero wrong sends.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/domain/apps/driver-data.spec.ts`:

```ts
// v2/services/phone/src/domain/apps/driver-data.spec.ts
import { driverDataProblems, type DriverData } from './driver-data';

const data = (over: Partial<DriverData> = {}): DriverData => ({
  packageName: 'dev.jeeta.fixturechat', versionName: '1.0.0',
  selectors: {
    composeField: [{ strategy: 'resource-id', value: 'dev.jeeta.fixturechat:id/compose' }],
    messageList: [{ strategy: 'resource-id', value: 'dev.jeeta.fixturechat:id/messages' }],
  },
  screens: [], dialogs: [], restrictionTexts: [], loggedOutNotificationTexts: [], notOnWhatsAppTexts: [],
  messageListContainerIds: ['dev.jeeta.fixturechat:id/messages'], chatPaneResourceId: 'dev.jeeta.fixturechat:id/chat_pane',
  ...over,
});

describe('driverDataProblems (spec §7.5 "Seçiciler veri olarak tutulur"; C11-3, C11-5)', () => {
  it('a complete driver has no problems', () => {
    expect(driverDataProblems(data())).toEqual([]);
  });
  it('needs a compose field, a message list and its container ids; never a Send button among its selectors', () => {
    expect(driverDataProblems(data({ selectors: { sendButton: [{ strategy: 'content-desc', value: 'Send' }] }, messageListContainerIds: [] })))
      .toEqual([
        'selectors.composeField missing', 'selectors.messageList missing', 'messageListContainerIds empty',
        'selectors.sendButton not allowed: the Send selector lives in send-tap.ts (spec §13.2 rule 8)',
      ]);
  });
});
```

`v2/services/phone/src/domain/accounts/automation-mode.spec.ts`:

```ts
// v2/services/phone/src/domain/accounts/automation-mode.spec.ts
import { deriveAutomationMode, inboundChannelMode } from './automation-mode';

const base = { mode: 'AUTO' as const, haltedAt: null, role: 'BUSINESS' as const, versionValidated: true, hasFlow: true };

describe('deriveAutomationMode (contracts §6.5(c): HALTED > CANARY > HUMAN_ONLY > AUTO)', () => {
  it('follows the precedence', () => {
    expect(deriveAutomationMode(base)).toBe('AUTO');
    expect(deriveAutomationMode({ ...base, mode: 'HUMAN_ONLY' })).toBe('HUMAN_ONLY');
    expect(deriveAutomationMode({ ...base, mode: 'HUMAN_ONLY', versionValidated: false })).toBe('CANARY');
    expect(deriveAutomationMode({ ...base, versionValidated: false, haltedAt: new Date(0) })).toBe('HALTED');
  });
  it('an unknown version is canary (fail-closed); no flow for the package is human-only (C11-2)', () => {
    expect(deriveAutomationMode({ ...base, versionValidated: null })).toBe('CANARY');
    expect(deriveAutomationMode({ ...base, hasFlow: false })).toBe('HUMAN_ONLY');
  });
  it('a PROBE app\'s version never puts anything in canary (spec §7.5: only that channel\'s probe goes unknown)', () => {
    expect(deriveAutomationMode({ ...base, role: 'PROBE', versionValidated: false })).toBe('AUTO');
  });
});

describe('inboundChannelMode (contracts §4.3 "channelMode")', () => {
  it('only AUTO, or a probe turn in CANARY, lets automation run; everything else is HUMAN_ONLY', () => {
    expect(inboundChannelMode('AUTO', false)).toBe('AUTO');
    expect(inboundChannelMode('CANARY', true)).toBe('AUTO');
    expect(inboundChannelMode('CANARY', false)).toBe('HUMAN_ONLY');
    expect(inboundChannelMode('HALTED', true)).toBe('HUMAN_ONLY');
    expect(inboundChannelMode('HUMAN_ONLY', false)).toBe('HUMAN_ONLY');
  });
});
```

`v2/services/phone/src/domain/version/canary.spec.ts`:

```ts
// v2/services/phone/src/domain/version/canary.spec.ts
import { canaryPassed, canaryTurnCountable, canaryTurnOutcome, parsePackageVersion, requiredTurnsFor } from './canary';

describe('the version gate and the canary (spec §7.5 "Sürüm kapısı", D197)', () => {
  it('reads versionName and versionCode from `dumpsys package`; a package that is not installed is null', () => {
    const dump = 'Packages:\n  Package [dev.jeeta.fixturechat] (a1b2c3):\n    versionCode=42 minSdk=30 targetSdk=34\n    versionName=1.0.42\n';
    expect(parsePackageVersion(dump)).toEqual({ versionName: '1.0.42', versionCode: 42n });
    expect(parsePackageVersion('Unable to find package: x')).toBeNull();
  });
  it('100 turns for a business package\'s first version, 20 later; a probe package revalidates with 20', () => {
    expect([requiredTurnsFor('BUSINESS', false), requiredTurnsFor('BUSINESS', true), requiredTurnsFor('PROBE', false)]).toEqual([100, 20, 20]);
  });
  it('counts a turn only three minutes after the previous counted one', () => {
    const at = new Date('2026-10-02T10:03:00.000Z');
    expect(canaryTurnCountable(null, at)).toBe(true);
    expect(canaryTurnCountable(new Date('2026-10-02T10:00:00.000Z'), at)).toBe(true);
    expect(canaryTurnCountable(new Date('2026-10-02T10:00:01.000Z'), at)).toBe(false);
  });
  it('a turn succeeds only when all four facts hold; a reply seen in another thread is a wrong send', () => {
    const ok = { probeIntentSent: true, tokenRecognised: true, businessReplySent: true, ackSeenWithinDeadline: true, wrongThreadSighting: false };
    expect(canaryTurnOutcome(ok)).toEqual({ success: true, wrongSend: false });
    expect(canaryTurnOutcome({ ...ok, ackSeenWithinDeadline: false })).toEqual({ success: false, wrongSend: false });
    expect(canaryTurnOutcome({ ...ok, wrongThreadSighting: true })).toEqual({ success: false, wrongSend: true });
  });
  it('passes with the required turns, ≥ 99 % success and zero wrong sends', () => {
    expect(canaryPassed({ canaryTurns: 100, canarySuccesses: 99, canaryWrongSends: 0, requiredTurns: 100 })).toBe(true);
    expect(canaryPassed({ canaryTurns: 100, canarySuccesses: 98, canaryWrongSends: 0, requiredTurns: 100 })).toBe(false);
    expect(canaryPassed({ canaryTurns: 120, canarySuccesses: 120, canaryWrongSends: 1, requiredTurns: 100 })).toBe(false);
    expect(canaryPassed({ canaryTurns: 19, canarySuccesses: 19, canaryWrongSends: 0, requiredTurns: 20 })).toBe(false);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/apps src/domain/accounts src/domain/version`
Expected: FAIL with `Cannot find module './driver-data'`, `'./automation-mode'` and `'./canary'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/apps/driver-data.ts`:

```ts
// v2/services/phone/src/domain/apps/driver-data.ts — contracts §6.5(e) shapes with Contract addition C11-5.
import type { ScreenClass, UiSelectorChain } from '@jeeta/contracts';

export interface SelectorSet { readonly [name: string]: UiSelectorChain }              // e.g. composeField, messageList, inboxRow
export interface ScreenRule {
  screenClass: ScreenClass;
  /** Matched only against system/app-frame nodes (resource ids outside the message list container). */
  frameResourceIds: readonly string[];
  frameTexts: readonly string[];                                                       // English (device language fixed, spec §7.5)
}
/** Spec §7.5 "Diyalog politikası": one allowed action per known dialog, per app version. */
export interface DialogRule {
  id: string;                                                                          // 'ANR', 'SAVE_LOGIN_INFO', 'USB_DEBUG_OTHER_KEY', …
  kind: 'KNOWN' | 'SECURITY';
  match: { packages: readonly string[]; frameResourceIds: readonly string[]; frameTexts: readonly string[] };
  /** KNOWN only: tried in order, one per occurrence (ANR: [tap "Wait"], then [tap "Close", restart app]).
   *  SECURITY: empty — P1 at once, nothing is touched. */
  actions: ReadonlyArray<ReadonlyArray<{ do: 'TAP'; selector: UiSelectorChain } | { do: 'RESTART_APP' }>>;
}
export interface DriverData {
  packageName: string;
  versionName: string;                                                                 // the validated version the data was derived from
  selectors: SelectorSet;
  screens: readonly ScreenRule[];
  dialogs: readonly DialogRule[];
  restrictionTexts: readonly string[];                                                 // "Try again later", "Your account has been restricted", …
  loggedOutNotificationTexts: readonly string[];                                       // passive logout detection from the notification dump
  notOnWhatsAppTexts: readonly string[];                                               // WhatsApp only
  /** C11-5: resource ids of the message list container(s); the classifier never reads a node inside them. */
  messageListContainerIds: readonly string[];
  /** C11-5: resource id of the chat pane the evidence screenshot is cropped to. */
  chatPaneResourceId: string | null;
}

export const REQUIRED_SELECTORS = ['composeField', 'messageList'] as const;

/** What is wrong with a driver's data, in a fixed order (an empty list = usable). */
export function driverDataProblems(d: DriverData): string[] {
  const problems: string[] = [];
  for (const name of REQUIRED_SELECTORS) if (!d.selectors[name] || d.selectors[name].length === 0) problems.push(`selectors.${name} missing`);
  if (d.messageListContainerIds.length === 0) problems.push('messageListContainerIds empty');
  if ('sendButton' in d.selectors) problems.push('selectors.sendButton not allowed: the Send selector lives in send-tap.ts (spec §13.2 rule 8)');
  return problems;
}
```

`v2/services/phone/src/domain/apps/thread-queue.ts`:

```ts
// v2/services/phone/src/domain/apps/thread-queue.ts — what a driver's screen parsers return (Contract addition C11-5).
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

`v2/services/phone/src/domain/accounts/automation-mode.ts`:

```ts
// v2/services/phone/src/domain/accounts/automation-mode.ts — contracts §6.5(c) AppAccountView.automationMode (pure).
import type { AppAccountMode, AutomationMode } from '@jeeta/contracts';

/** HALTED > CANARY > HUMAN_ONLY > AUTO. An unknown version (null) of a BUSINESS app is canary (fail-closed); a
 *  package without a registered AppFlow is HUMAN_ONLY (C11-2). A PROBE app's version only affects its own probe. */
export function deriveAutomationMode(a: {
  mode: AppAccountMode; haltedAt: Date | null; role: 'BUSINESS' | 'PROBE'; versionValidated: boolean | null; hasFlow: boolean;
}): AutomationMode {
  if (a.haltedAt !== null) return 'HALTED';
  if (a.role === 'BUSINESS' && a.versionValidated !== true) return 'CANARY';
  if (a.mode === 'HUMAN_ONLY' || !a.hasFlow) return 'HUMAN_ONLY';
  return 'AUTO';
}

/** Contracts §4.3: everything but AUTO publishes inbound with channelMode HUMAN_ONLY; a probe turn in CANARY stays AUTO. */
export function inboundChannelMode(mode: AutomationMode, isProbeTurn: boolean): 'AUTO' | 'HUMAN_ONLY' {
  if (mode === 'AUTO') return 'AUTO';
  return mode === 'CANARY' && isProbeTurn ? 'AUTO' : 'HUMAN_ONLY';
}
```

`v2/services/phone/src/domain/version/canary.ts`:

```ts
// v2/services/phone/src/domain/version/canary.ts — spec §7.5 "Sürüm kapısı" (pure); D197.
import { PHONE_LIMITS } from '@jeeta/contracts';

/** `dumpsys package <pkg>` (read-only system metadata) → its version; null when the package is not installed. */
export function parsePackageVersion(dump: string): { versionName: string; versionCode: bigint | null } | null {
  const name = /^\s*versionName=(\S+)\s*$/m.exec(dump)?.[1];
  if (name === undefined) return null;
  const code = /^\s*versionCode=(\d+)/m.exec(dump)?.[1];
  return { versionName: name, versionCode: code === undefined ? null : BigInt(code) };
}

export function requiredTurnsFor(side: 'BUSINESS' | 'PROBE', packageEverValidated: boolean): number {
  if (side === 'PROBE') return PHONE_LIMITS.probeSideRevalidationTurns;
  return packageEverValidated ? PHONE_LIMITS.canaryUpdateTurns : PHONE_LIMITS.canaryInitialTurns;
}

export function canaryTurnCountable(lastCountedTurnAt: Date | null, at: Date): boolean {
  return lastCountedTurnAt === null || at.getTime() - lastCountedTurnAt.getTime() >= PHONE_LIMITS.canaryMinSpacingMs;
}

export interface CanaryTurnFacts {
  probeIntentSent: boolean; tokenRecognised: boolean; businessReplySent: boolean; ackSeenWithinDeadline: boolean;
  wrongThreadSighting: boolean;
}

export function canaryTurnOutcome(f: CanaryTurnFacts): { success: boolean; wrongSend: boolean } {
  const wrongSend = f.wrongThreadSighting;
  return { success: !wrongSend && f.probeIntentSent && f.tokenRecognised && f.businessReplySent && f.ackSeenWithinDeadline, wrongSend };
}

export function canaryPassed(v: { canaryTurns: number; canarySuccesses: number; canaryWrongSends: number; requiredTurns: number }): boolean {
  return v.canaryTurns >= v.requiredTurns && v.canaryTurns > 0
    && v.canarySuccesses / v.canaryTurns >= PHONE_LIMITS.canaryMinSuccessRatio && v.canaryWrongSends === 0;
}
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/apps src/domain/accounts src/domain/version && pnpm exec tsc -b services/phone`
Expected: `Tests: 11 passed, 11 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/apps v2/services/phone/src/domain/accounts v2/services/phone/src/domain/version \
  && git commit -m "feat(v2-phone): add driver data, parser outputs, the automation mode and the canary rules"
```

### Task 8: The screen classifier and the dialog policy

**Files:**
- Create: `v2/services/phone/src/domain/screens/classify-screen.ts`, `v2/services/phone/src/domain/dialogs/dialog-policy.ts`
- Modify: `v2/services/phone/src/domain/index.ts` (export `classifyScreen`)
- Test: `v2/services/phone/src/domain/screens/classify-screen.spec.ts`, `v2/services/phone/src/domain/dialogs/dialog-policy.spec.ts`

**Interfaces:**
- Consumes: `parseUiDump`, `frameNodes`, `UiNode` (Task 2); `DriverData`, `DialogRule` (Task 7); `ScreenClass` from `@jeeta/contracts`.
- Produces: `SYSTEM_DIALOG_PACKAGES = ['android', 'com.android.systemui', 'com.android.permissioncontroller']`; `classifyScreen(pageSource: string, driver: DriverData): { screenClass: ScreenClass; dialogId: string | null }` (C11-4); `type DialogDecision = { kind: 'act'; ruleId: string; actions: DialogRule['actions'][number] } | { kind: 'back' } | { kind: 'human-only'; reason: 'UNKNOWN_DIALOG' | 'ACTIONS_EXHAUSTED' } | { kind: 'security'; ruleId: string }`; `decideDialog(input: { dialogId: string | null; rules: readonly DialogRule[]; occurrence: number; backTried: boolean }): DialogDecision`.

Spec §7.5: "Ekran sınıflandırıcı ve kısıtlama algılayıcı yalnız sistem ve uygulama çerçevesi düğümlerine bakar, mesaj
listesi kabının içindeki düğümlere asla bakmaz" — otherwise a customer writing "Your account has been restricted" would
stop the channel for everyone; every rule must also hold on a dump where the same text sits inside a bubble. The order
is: a known or security dialog (by the driver's dialog rules), a restriction screen (the driver's restriction texts on
frame nodes), an unclassified system dialog (a frame node of a system dialog package), the driver's screen rules,
then `HOME` when no node of the app is on screen. Dialog policy: a known dialog gets its next allowed action list
(one per occurrence); an unclassified dialog gets one BACK, and if it is still there the channel goes human-only;
the buttons of an unclassified dialog are never touched; a security dialog touches nothing (P1).

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/domain/screens/classify-screen.spec.ts`:

```ts
// v2/services/phone/src/domain/screens/classify-screen.spec.ts — Review Focus 4; synthetic dumps only.
import type { DriverData } from '../apps/driver-data';
import { classifyScreen } from './classify-screen';

const PKG = 'dev.jeeta.fixturechat';
const id = (n: string): string => `${PKG}:id/${n}`;
const DRIVER: DriverData = {
  packageName: PKG, versionName: '1.0.0',
  selectors: { composeField: [{ strategy: 'resource-id', value: id('compose') }], messageList: [{ strategy: 'resource-id', value: id('messages') }] },
  screens: [
    { screenClass: 'CHAT', frameResourceIds: [id('compose')], frameTexts: [] },
    { screenClass: 'CHAT_LIST', frameResourceIds: [id('chat_list')], frameTexts: [] },
    { screenClass: 'LOGIN', frameResourceIds: [id('login_button')], frameTexts: ['Log in'] },
  ],
  dialogs: [
    { id: 'ANR', kind: 'KNOWN', match: { packages: ['android'], frameResourceIds: ['android:id/aerr_wait'], frameTexts: [] },
      actions: [[{ do: 'TAP', selector: [{ strategy: 'resource-id', value: 'android:id/aerr_wait' }] }], [{ do: 'RESTART_APP' }]] },
    { id: 'USB_DEBUG_OTHER_KEY', kind: 'SECURITY', match: { packages: ['com.android.systemui'], frameResourceIds: [], frameTexts: ['Allow USB debugging?'] }, actions: [] },
  ],
  restrictionTexts: ['Your account has been restricted', 'Try again later'],
  loggedOutNotificationTexts: [], notOnWhatsAppTexts: [],
  messageListContainerIds: [id('messages')], chatPaneResourceId: id('chat_pane'),
};

const node = (attrs: string, children = ''): string =>
  children ? `<node ${attrs} bounds="[0,0][10,10]">${children}</node>` : `<node ${attrs} bounds="[0,0][10,10]" />`;
const dump = (...nodes: string[]): string => `<hierarchy rotation="0">${node(`index="0" class="android.widget.FrameLayout" package="${PKG}" text="" resource-id=""`, nodes.join(''))}</hierarchy>`;
const chat = (bubbleText: string): string => dump(
  node(`index="0" class="android.widget.TextView" package="${PKG}" text="Kaya" resource-id="${id('title')}"`),
  node(`index="1" class="android.widget.ListView" package="${PKG}" text="" resource-id="${id('messages')}"`,
    node(`index="0" class="android.widget.TextView" package="${PKG}" text="${bubbleText}" resource-id="${id('bubble_text')}"`)),
  node(`index="2" class="android.widget.EditText" package="${PKG}" text="" resource-id="${id('compose')}"`),
);

describe('classifyScreen (spec §7.5: frame nodes only)', () => {
  it('a restriction text inside the message list is still CHAT (a customer cannot halt the channel)', () => {
    expect(classifyScreen(chat('Your account has been restricted'), DRIVER)).toEqual({ screenClass: 'CHAT', dialogId: null });
    expect(classifyScreen(chat('Allow USB debugging?'), DRIVER)).toEqual({ screenClass: 'CHAT', dialogId: null });
  });

  it('the same restriction text in the app frame is a RESTRICTION screen', () => {
    const restricted = dump(node(`index="0" class="android.widget.TextView" package="${PKG}" text="Your account has been restricted for 24 hours" resource-id="${id('banner')}"`));
    expect(classifyScreen(restricted, DRIVER)).toEqual({ screenClass: 'RESTRICTION', dialogId: null });
  });

  it('a known dialog and a security dialog are SYSTEM_DIALOG with their rule id; an unclassified one has no id', () => {
    const anr = `<hierarchy rotation="0">${node('index="0" class="android.widget.FrameLayout" package="android" text="" resource-id=""', node('index="0" class="android.widget.Button" package="android" text="Wait" resource-id="android:id/aerr_wait"'))}</hierarchy>`;
    expect(classifyScreen(anr, DRIVER)).toEqual({ screenClass: 'SYSTEM_DIALOG', dialogId: 'ANR' });
    const usb = `<hierarchy rotation="0">${node('index="0" class="android.widget.FrameLayout" package="com.android.systemui" text="" resource-id=""', node('index="0" class="android.widget.TextView" package="com.android.systemui" text="Allow USB debugging?" resource-id="android:id/alertTitle"'))}</hierarchy>`;
    expect(classifyScreen(usb, DRIVER)).toEqual({ screenClass: 'SYSTEM_DIALOG', dialogId: 'USB_DEBUG_OTHER_KEY' });
    const other = `<hierarchy rotation="0">${node('index="0" class="android.widget.FrameLayout" package="android" text="" resource-id=""', node('index="0" class="android.widget.TextView" package="android" text="Something odd" resource-id="android:id/alertTitle"'))}</hierarchy>`;
    expect(classifyScreen(other, DRIVER)).toEqual({ screenClass: 'SYSTEM_DIALOG', dialogId: null });
  });

  it('screen rules by frame resource id or frame text; no app node is HOME; garbage is UNKNOWN', () => {
    expect(classifyScreen(dump(node(`index="0" class="android.widget.ListView" package="${PKG}" text="" resource-id="${id('chat_list')}"`)), DRIVER)).toEqual({ screenClass: 'CHAT_LIST', dialogId: null });
    expect(classifyScreen(dump(node(`index="0" class="android.widget.Button" package="${PKG}" text="Log in" resource-id=""`)), DRIVER)).toEqual({ screenClass: 'LOGIN', dialogId: null });
    expect(classifyScreen('<hierarchy rotation="0"><node index="0" class="x" package="com.android.launcher3" text="" resource-id="" bounds="[0,0][1,1]" /></hierarchy>', DRIVER)).toEqual({ screenClass: 'HOME', dialogId: null });
    expect(classifyScreen('not a dump', DRIVER)).toEqual({ screenClass: 'UNKNOWN', dialogId: null });
  });
});
```

`v2/services/phone/src/domain/dialogs/dialog-policy.spec.ts`:

```ts
// v2/services/phone/src/domain/dialogs/dialog-policy.spec.ts — Review Focus 4.
import type { DialogRule } from '../apps/driver-data';
import { decideDialog } from './dialog-policy';

const ANR: DialogRule = { id: 'ANR', kind: 'KNOWN', match: { packages: ['android'], frameResourceIds: [], frameTexts: [] },
  actions: [[{ do: 'TAP', selector: [{ strategy: 'text', value: 'Wait' }] }], [{ do: 'TAP', selector: [{ strategy: 'text', value: 'Close app' }] }, { do: 'RESTART_APP' }]] };
const USB: DialogRule = { id: 'USB_DEBUG_OTHER_KEY', kind: 'SECURITY', match: { packages: [], frameResourceIds: [], frameTexts: [] }, actions: [] };

describe('decideDialog (spec §7.5 "Diyalog politikası")', () => {
  it('a known dialog gets its allowed action list per occurrence, then the channel goes human-only', () => {
    expect(decideDialog({ dialogId: 'ANR', rules: [ANR], occurrence: 0, backTried: false })).toEqual({ kind: 'act', ruleId: 'ANR', actions: ANR.actions[0] });
    expect(decideDialog({ dialogId: 'ANR', rules: [ANR], occurrence: 1, backTried: false })).toEqual({ kind: 'act', ruleId: 'ANR', actions: ANR.actions[1] });
    expect(decideDialog({ dialogId: 'ANR', rules: [ANR], occurrence: 2, backTried: false })).toEqual({ kind: 'human-only', reason: 'ACTIONS_EXHAUSTED' });
  });
  it('an unknown dialog gets one BACK, then human-only — never a tap', () => {
    expect(decideDialog({ dialogId: null, rules: [ANR], occurrence: 0, backTried: false })).toEqual({ kind: 'back' });
    expect(decideDialog({ dialogId: null, rules: [ANR], occurrence: 1, backTried: true })).toEqual({ kind: 'human-only', reason: 'UNKNOWN_DIALOG' });
  });
  it('a security dialog touches nothing', () => {
    expect(decideDialog({ dialogId: 'USB_DEBUG_OTHER_KEY', rules: [USB], occurrence: 0, backTried: false })).toEqual({ kind: 'security', ruleId: 'USB_DEBUG_OTHER_KEY' });
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/screens src/domain/dialogs`
Expected: FAIL with `Cannot find module './classify-screen'` and `'./dialog-policy'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/screens/classify-screen.ts`:

```ts
// v2/services/phone/src/domain/screens/classify-screen.ts — spec §7.5 "Sürücüler, diyaloglar ve sürüm kapısı" (pure).
import type { ScreenClass } from '@jeeta/contracts';
import type { DialogRule, DriverData } from '../apps/driver-data';
import { frameNodes, parseUiDump, type UiNode } from '../ui/ui-dump';

/** Packages that draw system dialogs (ANR, permission prompts, the USB-debugging prompt). */
export const SYSTEM_DIALOG_PACKAGES = ['android', 'com.android.systemui', 'com.android.permissioncontroller'] as const;

const has = (frame: readonly UiNode[], ids: readonly string[], texts: readonly string[]): boolean =>
  frame.some((n) => ids.includes(n.resourceId) || texts.some((t) => n.text === t || n.contentDesc === t));

function dialogMatches(rule: DialogRule, frame: readonly UiNode[]): boolean {
  const packages = new Set(frame.map((n) => n.packageName));
  if (rule.match.packages.length > 0 && !rule.match.packages.some((p) => packages.has(p))) return false;
  return has(frame, rule.match.frameResourceIds, rule.match.frameTexts);
}

/** The classifier and the restriction detector read ONLY frame nodes (outside driver.messageListContainerIds). */
export function classifyScreen(pageSource: string, driver: DriverData): { screenClass: ScreenClass; dialogId: string | null } {
  const tree = parseUiDump(pageSource);
  if (tree === null) return { screenClass: 'UNKNOWN', dialogId: null };
  const frame = frameNodes(tree, driver.messageListContainerIds);

  const security = driver.dialogs.find((d) => d.kind === 'SECURITY' && dialogMatches(d, frame));
  if (security) return { screenClass: 'SYSTEM_DIALOG', dialogId: security.id };
  const known = driver.dialogs.find((d) => d.kind === 'KNOWN' && dialogMatches(d, frame));
  if (known) return { screenClass: 'SYSTEM_DIALOG', dialogId: known.id };

  const lower = driver.restrictionTexts.map((t) => t.toLowerCase());
  if (frame.some((n) => lower.some((t) => n.text.toLowerCase().includes(t)))) return { screenClass: 'RESTRICTION', dialogId: null };

  if (frame.some((n) => (SYSTEM_DIALOG_PACKAGES as readonly string[]).includes(n.packageName))) return { screenClass: 'SYSTEM_DIALOG', dialogId: null };

  const rule = driver.screens.find((s) => has(frame, s.frameResourceIds, s.frameTexts));
  if (rule) return { screenClass: rule.screenClass, dialogId: null };

  if (!frame.some((n) => n.packageName === driver.packageName)) return { screenClass: 'HOME', dialogId: null };
  return { screenClass: 'UNKNOWN', dialogId: null };
}
```

`v2/services/phone/src/domain/dialogs/dialog-policy.ts`:

```ts
// v2/services/phone/src/domain/dialogs/dialog-policy.ts — spec §7.5 "Diyalog politikası" (pure).
import type { DialogRule } from '../apps/driver-data';

export type DialogDecision =
  | { kind: 'act'; ruleId: string; actions: DialogRule['actions'][number] }
  | { kind: 'back' }
  | { kind: 'human-only'; reason: 'UNKNOWN_DIALOG' | 'ACTIONS_EXHAUSTED' }
  | { kind: 'security'; ruleId: string };

/** `occurrence`: how many times this dialog was already handled in this flow (0 the first time). */
export function decideDialog(input: { dialogId: string | null; rules: readonly DialogRule[]; occurrence: number; backTried: boolean }): DialogDecision {
  const rule = input.dialogId === null ? undefined : input.rules.find((r) => r.id === input.dialogId);
  if (!rule) return input.backTried ? { kind: 'human-only', reason: 'UNKNOWN_DIALOG' } : { kind: 'back' };
  if (rule.kind === 'SECURITY') return { kind: 'security', ruleId: rule.id };
  const actions = rule.actions[input.occurrence];
  return actions ? { kind: 'act', ruleId: rule.id, actions } : { kind: 'human-only', reason: 'ACTIONS_EXHAUSTED' };
}
```

In `v2/services/phone/src/domain/index.ts` append:

```ts
export { classifyScreen } from './screens/classify-screen';
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/screens src/domain/dialogs && pnpm exec tsc -b services/phone`
Expected: `Tests: 7 passed, 7 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/screens v2/services/phone/src/domain/dialogs v2/services/phone/src/domain/index.ts \
  && git commit -m "feat(v2-phone): classify screens from frame nodes only and add the dialog policy"
```

### Task 9: Acceptance gates, the send-status projection, the new-observation decision and the probe token

**Files:**
- Create: `v2/services/phone/src/domain/intents/acceptance-gates.ts`, `v2/services/phone/src/domain/intents/send-status.ts`, `v2/services/phone/src/domain/observations/decide.ts`, `v2/services/phone/src/domain/observations/probe.ts`
- Test: `v2/services/phone/src/domain/intents/acceptance-gates.spec.ts`, `v2/services/phone/src/domain/intents/send-status.spec.ts`, `v2/services/phone/src/domain/observations/decide.spec.ts`

**Interfaces:**
- Consumes: `AddressKind`, `AppAccountMode`, `AutomationMode`, `DeviceMode`, `IntentState`, `IntentOutcomeCode`, `JournalStep`, `ObservationKind`, `ObservationLogReason`, `PhoneIdentityKind`, `PhoneOutcomeDetail`, `PhoneSuppressionCode`, `ProbeDepth`, `SendFailureCode`, `SendOutcome`, `ChannelSendStatus`, `PHONE_LIMITS`, `PROBE_ACK_PREFIX`, `PROBE_IM_TOKEN_RE`, `isRetriableSendFailure`, `SEND_UNCONFIRMED_CODES` from `@jeeta/contracts`; `sendPhaseOf` (Task 5).
- Produces (`acceptance-gates.ts`): `interface AcceptanceFacts { command; replyTargetKnown; riskAccepted; deviceMode; halted; versionValidated; recipientIsPairedProbe; author; appMode; hasFlow; recipientKind; accountIdentityKind; threadIsGroup; messageRequestPending; textLength; maxTextLength; cannotReproduce; sendsLastHour; sendsLastDay; notAfterPassed }`, `interface GateRefusal { gate: string; code: SendFailureCode; retriable: boolean; detail: PhoneOutcomeDetail | null }`, `evaluateAcceptanceGates(f: AcceptanceFacts): GateRefusal | null`, `evaluateRunnerGates(f: AcceptanceFacts): GateRefusal | null`, `evaluatePreTapGates(f: AcceptanceFacts): GateRefusal | null`, `ceilingReached(lastHour: number, lastDay: number): boolean`. (`send-status.ts`): `interface IntentStatusInput { id; state; lastStep; attemptNo; outcomeCode; retriable; retryAfterMs; detail; tombstone; settledAt: Date | null; sentMessageKey: string | null }`, `outcomeOf(i: IntentStatusInput): SendOutcome | null`, `toChannelSendStatus(turnId: string, i: IntentStatusInput): ChannelSendStatus`, `failed(code: SendFailureCode, detail: PhoneOutcomeDetail | null, retryAfterMs?: number | null): { state: 'FAILED'; outcomeCode: SendFailureCode; retriable: boolean; retryAfterMs: number | null; detail: string | null }`, `unconfirmed(code: (typeof SEND_UNCONFIRMED_CODES)[number], detail: PhoneOutcomeDetail | null): { state: 'UNCONFIRMED'; outcomeCode: IntentOutcomeCode; retriable: null; retryAfterMs: null; detail: string | null }`. (`decide.ts`): `interface NewObservationFacts`, `type ObservationDecision`, `decideNewObservation(f: NewObservationFacts): ObservationDecision`. (`probe.ts`): `probeTokenIn(text: string): { token: string; runId: string; depth: ProbeDepth } | null`, `probeAckRunId(text: string): string | null`.

The gates are contracts §6.5(c) "Acceptance gates" with C11-2's gate 5b, in their order; the runner re-checks gates
1–3, 5, 10 and 11 when it picks an intent, and gates 1–3 and 10 right before `TAP_INTENDED`. Every refusal is a
settled outcome whose `retriable` follows `isRetriableSendFailure` (D98) — the zod refinement of `SendOutcomeSchema`
refuses anything else. The new-observation decision is contracts §6.5(e) "Inbound", "Probe recognition" and "Echo":
groups are logged, PROBE-app rows are logged and served by `q.probe-observe`, `EDIT`/`DELETE` update their target and
emit nothing, `REACTION`/`CALL`/`SYSTEM` are logged, an uncaptioned medium is forwarded `MEDIA_ONLY`, an unmatched
outbound bubble is a foreign echo except in canary (logged), for a recorded WhatsApp Business automation text
(logged) and right after our own `TAP_INTENDED` (`ECHO_PENDING`, a second reconciliation decides). A message from the
probe identity without a valid unconsumed token is logged `PROBE_MARKER_MISSING`; a recognised probe turn is forwarded
unsuppressed (its thread's first sync does not suppress it: the token proves it).

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/domain/intents/acceptance-gates.spec.ts`:

```ts
// v2/services/phone/src/domain/intents/acceptance-gates.spec.ts — contracts §6.5(c) gates 0–11 (+ 5b, C11-2).
import { ceilingReached, evaluateAcceptanceGates, evaluatePreTapGates, evaluateRunnerGates, type AcceptanceFacts } from './acceptance-gates';

const OK: AcceptanceFacts = {
  command: 'im-send', replyTargetKnown: true, riskAccepted: true, deviceMode: 'AUTO', halted: false, versionValidated: true,
  recipientIsPairedProbe: false, author: 'AI', appMode: 'AUTO', hasFlow: true, recipientKind: 'PHONE_E164', accountIdentityKind: 'PHONE_E164',
  threadIsGroup: false, messageRequestPending: false, textLength: 10, maxTextLength: 4_096, cannotReproduce: false,
  sendsLastHour: 0, sendsLastDay: 0, notAfterPassed: false,
};
const gate = (over: Partial<AcceptanceFacts>) => evaluateAcceptanceGates({ ...OK, ...over });

describe('evaluateAcceptanceGates (contracts §6.5(c), in order)', () => {
  it('a sound command passes', () => expect(gate({})).toBeNull());
  it('maps every gate to its outcome', () => {
    expect(gate({ replyTargetKnown: false })).toEqual({ gate: '0', code: 'REPLY_TARGET_UNKNOWN', retriable: false, detail: null });
    expect(gate({ riskAccepted: null })).toEqual({ gate: '1', code: 'RISK_NOT_ACCEPTED', retriable: false, detail: null });
    expect(gate({ deviceMode: 'PAUSED' })).toEqual({ gate: '2', code: 'ACCOUNT_PAUSED', retriable: false, detail: 'DEVICE_PAUSED' });
    expect(gate({ halted: true })).toEqual({ gate: '3', code: 'CHANNEL_HALTED', retriable: false, detail: null });
    expect(gate({ versionValidated: false })).toEqual({ gate: '4', code: 'UNVALIDATED_APP_VERSION', retriable: false, detail: null });
    expect(gate({ appMode: 'HUMAN_ONLY' })).toEqual({ gate: '5', code: 'CHANNEL_HUMAN_ONLY', retriable: false, detail: null });
    expect(gate({ hasFlow: false, author: 'OPERATOR' })).toEqual({ gate: '5b', code: 'CHANNEL_HUMAN_ONLY', retriable: false, detail: 'NO_DRIVER' });
    expect(gate({ recipientKind: 'THREAD_KEY' })).toEqual({ gate: '6', code: 'WEAK_RECIPIENT', retriable: false, detail: null });
    expect(gate({ recipientKind: 'IG_USERNAME' })).toEqual({ gate: '6', code: 'WEAK_RECIPIENT', retriable: false, detail: null });
    expect(gate({ threadIsGroup: true })).toEqual({ gate: '7', code: 'GROUP_THREAD', retriable: false, detail: null });
    expect(gate({ messageRequestPending: true })).toEqual({ gate: '8', code: 'CHANNEL_HUMAN_ONLY', retriable: false, detail: 'MESSAGE_REQUEST_PENDING' });
    expect(gate({ textLength: 4_097 })).toEqual({ gate: '9', code: 'TEXT_TOO_LONG', retriable: false, detail: null });
    expect(gate({ cannotReproduce: true })).toEqual({ gate: '9', code: 'TEXT_FIDELITY', retriable: false, detail: null });
    expect(gate({ sendsLastHour: 60 })).toEqual({ gate: '10', code: 'APP_CAP_REACHED', retriable: false, detail: null });
    expect(gate({ sendsLastDay: 400 })).toEqual({ gate: '10', code: 'APP_CAP_REACHED', retriable: false, detail: null });
    expect(gate({ notAfterPassed: true })).toEqual({ gate: '11', code: 'INTENT_EXPIRED', retriable: true, detail: null });
  });
  it('canary refuses AI and operator sends alike; only the paired probe identity may be sent to (spec §7.5)', () => {
    expect(gate({ versionValidated: false, author: 'OPERATOR' })?.code).toBe('UNVALIDATED_APP_VERSION');
    expect(gate({ versionValidated: null })?.code).toBe('UNVALIDATED_APP_VERSION');
    expect(gate({ versionValidated: false, recipientIsPairedProbe: true })).toBeNull();
  });
  it('human-only blocks only the AI; an operator reply passes gate 5', () => {
    expect(gate({ appMode: 'HUMAN_ONLY', author: 'OPERATOR' })).toBeNull();
  });
  it('a probe-send is never refused for a version and has no thread', () => {
    expect(gate({ command: 'probe-send', versionValidated: false, author: null, threadIsGroup: true, messageRequestPending: true, replyTargetKnown: false })).toBeNull();
  });
  it('the runner re-checks 1–3, 5, 10, 11; right before TAP_INTENDED 1–3 and 10 (contracts §6.5(c))', () => {
    expect(evaluateRunnerGates({ ...OK, cannotReproduce: true, threadIsGroup: true })).toBeNull();
    expect(evaluateRunnerGates({ ...OK, notAfterPassed: true })?.gate).toBe('11');
    expect(evaluatePreTapGates({ ...OK, notAfterPassed: true, appMode: 'HUMAN_ONLY' })).toBeNull();
    expect(evaluatePreTapGates({ ...OK, sendsLastHour: 60 })?.gate).toBe('10');
  });
  it('the ceiling is 60 per rolling hour and 400 per rolling day (D192)', () => {
    expect([ceilingReached(59, 399), ceilingReached(60, 0), ceilingReached(0, 400)]).toEqual([false, true, true]);
  });
});
```

`v2/services/phone/src/domain/intents/send-status.spec.ts`:

```ts
// v2/services/phone/src/domain/intents/send-status.spec.ts
import { ChannelSendStatusSchema } from '@jeeta/contracts';
import { failed, toChannelSendStatus, unconfirmed, type IntentStatusInput } from './send-status';

const TURN = '01900000-0000-7000-8000-0000000000e1';
const base: IntentStatusInput = {
  id: '01900000-0000-7000-8000-0000000000f1', state: 'QUEUED', lastStep: null, attemptNo: 1, outcomeCode: null, retriable: null,
  retryAfterMs: null, detail: null, tombstone: false, settledAt: null, sentMessageKey: null,
};
const SETTLED = new Date('2026-10-02T10:00:00.000Z');

describe('toChannelSendStatus (contracts §4.3, §6.5(c) phase mapping)', () => {
  it('QUEUED, RUNNING before TAP_INTENDED, COMMITTED at/after it', () => {
    expect(toChannelSendStatus(TURN, base)).toMatchObject({ phase: 'QUEUED', outcome: null, ledgerRef: { kind: 'intent', id: base.id } });
    expect(toChannelSendStatus(TURN, { ...base, state: 'RUNNING', lastStep: 'PERMIT' }).phase).toBe('RUNNING');
    expect(toChannelSendStatus(TURN, { ...base, state: 'RUNNING', lastStep: 'TAP_INTENDED' }).phase).toBe('COMMITTED');
  });
  it('SENT carries the messageKey of our confirmed bubble; every settled status passes the zod schema', () => {
    const sent = toChannelSendStatus(TURN, { ...base, state: 'SENT', settledAt: SETTLED, sentMessageKey: 'obs:01900000-0000-7000-8000-0000000000aa' });
    expect(sent).toMatchObject({ phase: 'SETTLED', outcome: { status: 'SENT', externalMessageId: 'obs:01900000-0000-7000-8000-0000000000aa', sentAt: SETTLED.toISOString() }, externalMessageId: 'obs:01900000-0000-7000-8000-0000000000aa' });
    const f = toChannelSendStatus(TURN, { ...base, ...failed('FLOW_ABORTED', 'LEASE_LOST'), settledAt: SETTLED });
    const u = toChannelSendStatus(TURN, { ...base, ...unconfirmed('INTERRUPTED_AFTER_TAP', null), settledAt: SETTLED });
    for (const s of [sent, f, u]) expect(ChannelSendStatusSchema.safeParse(s).success).toBe(true);
    expect(f.outcome).toEqual({ status: 'FAILED', retriable: true, code: 'FLOW_ABORTED', retryAfterMs: null, detail: 'LEASE_LOST' });
  });
  it('a tombstone answers SETTLED, tombstoned, FAILED{CANCELLED}, with no row and no attempt (contracts §4.3)', () => {
    const t = toChannelSendStatus(TURN, { ...base, tombstone: true, ...failed('CANCELLED', null) });
    expect(t).toEqual({ turnId: TURN, attemptNo: null, ledgerRef: null, phase: 'SETTLED', tombstoned: true,
      outcome: { status: 'FAILED', retriable: false, code: 'CANCELLED', retryAfterMs: null, detail: null }, externalMessageId: null });
    expect(ChannelSendStatusSchema.safeParse(t).success).toBe(true);
  });
  it('failed() fixes retriability by code (D98); a retry hint only on a retriable failure', () => {
    expect(failed('TEXT_MISMATCH', null, 5_000)).toEqual({ state: 'FAILED', outcomeCode: 'TEXT_MISMATCH', retriable: false, retryAfterMs: null, detail: null });
    expect(failed('PERMIT_TIMEOUT', null, 5_000)).toEqual({ state: 'FAILED', outcomeCode: 'PERMIT_TIMEOUT', retriable: true, retryAfterMs: 5_000, detail: null });
  });
});
```

`v2/services/phone/src/domain/observations/decide.spec.ts`:

```ts
// v2/services/phone/src/domain/observations/decide.spec.ts — contracts §6.5(e) "Inbound", "Probe recognition", "Echo".
import { decideNewObservation, type NewObservationFacts } from './decide';
import { probeAckRunId, probeTokenIn } from './probe';

const IN: NewObservationFacts = {
  direction: 'INBOUND', kind: 'TEXT', mediaCaption: null, accountRole: 'BUSINESS', threadIsGroup: false, threadFirstSync: false,
  threadWeak: false, messageRequestPending: false, automationMode: 'AUTO', probe: 'not-probe', ownAutomationText: false, withinEchoGrace: false,
};
const d = (over: Partial<NewObservationFacts>) => decideNewObservation({ ...IN, ...over });

describe('decideNewObservation', () => {
  it('a customer text is forwarded unsuppressed', () => expect(d({})).toEqual({ state: 'FORWARDED', suppression: null, isProbe: false }));
  it('groups and PROBE-app rows are logged; a group never becomes a turn', () => {
    expect(d({ threadIsGroup: true })).toEqual({ state: 'LOGGED', logReason: 'GROUP_THREAD' });
    expect(d({ accountRole: 'PROBE' })).toEqual({ state: 'LOGGED', logReason: 'PROBE_SIDE' });
  });
  it('edits and deletes update their target and emit nothing; reactions, calls and system rows are logged', () => {
    expect(d({ kind: 'EDIT' })).toEqual({ state: 'TARGET_UPDATE', action: 'EDIT' });
    expect(d({ kind: 'DELETE' })).toEqual({ state: 'TARGET_UPDATE', action: 'DELETE' });
    for (const kind of ['REACTION', 'CALL', 'SYSTEM'] as const) expect(d({ kind })).toEqual({ state: 'LOGGED', logReason: 'NON_MESSAGE_KIND' });
  });
  it('suppressions: first sync, message request, weak identity, uncaptioned media — in that order', () => {
    expect(d({ threadFirstSync: true, threadWeak: true })).toEqual({ state: 'FORWARDED', suppression: 'FIRST_SYNC', isProbe: false });
    expect(d({ messageRequestPending: true, threadWeak: true })).toEqual({ state: 'FORWARDED', suppression: 'MESSAGE_REQUEST', isProbe: false });
    expect(d({ threadWeak: true })).toEqual({ state: 'FORWARDED', suppression: 'WEAK_IDENTITY', isProbe: false });
    expect(d({ kind: 'MEDIA', mediaCaption: null })).toEqual({ state: 'FORWARDED', suppression: 'MEDIA_ONLY', isProbe: false });
    expect(d({ kind: 'MEDIA', mediaCaption: 'fatura' })).toEqual({ state: 'FORWARDED', suppression: null, isProbe: false });
  });
  it('probe identity: a recognised token is a probe turn (even on a first sync); no token is logged and alarms', () => {
    expect(d({ probe: 'recognised', threadFirstSync: true })).toEqual({ state: 'FORWARDED', suppression: null, isProbe: true });
    expect(d({ probe: 'from-probe-without-token' })).toEqual({ state: 'LOGGED', logReason: 'PROBE_MARKER_MISSING' });
  });
  it('an unmatched outbound bubble is a foreign echo, except canary, a recorded app automation text, or right after our tap', () => {
    const out = { direction: 'OUTBOUND' as const };
    expect(d(out)).toEqual({ state: 'ECHO' });
    expect(d({ ...out, automationMode: 'CANARY' })).toEqual({ state: 'LOGGED', logReason: 'CANARY_OBSERVE_ONLY' });
    expect(d({ ...out, ownAutomationText: true })).toEqual({ state: 'LOGGED', logReason: 'APP_AUTOMATION' });
    expect(d({ ...out, withinEchoGrace: true })).toEqual({ state: 'ECHO_PENDING' });
  });
});

describe('probe tokens (contracts §4.6: the phone holds no key)', () => {
  it('finds a PRB token at the end of a probe text, and the run id of a PROBE-ACK', () => {
    const run = '01900000-0000-7000-8000-00000000abcd';
    expect(probeTokenIn(`Merhaba, bu bir deneme. PRB:${run}.transport.0123456789abcdef`)).toEqual({ token: `PRB:${run}.transport.0123456789abcdef`, runId: run, depth: 'transport' });
    expect(probeTokenIn('PRB:not-a-run.full.0123')).toBeNull();
    expect(probeAckRunId(`PROBE-ACK ${run}`)).toBe(run);
    expect(probeAckRunId('PROBE-ACK later')).toBeNull();
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/intents src/domain/observations/decide.spec.ts`
Expected: FAIL with `Cannot find module './acceptance-gates'`, `'./send-status'`, `'./decide'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/domain/intents/acceptance-gates.ts`:

```ts
// v2/services/phone/src/domain/intents/acceptance-gates.ts — contracts §6.5(c) "Acceptance gates" + C11-2 (pure).
import {
  PHONE_LIMITS, isRetriableSendFailure, type AddressKind, type AppAccountMode, type DeviceMode, type PhoneIdentityKind,
  type PhoneOutcomeDetail, type SendFailureCode,
} from '@jeeta/contracts';

export interface AcceptanceFacts {
  command: 'im-send' | 'probe-send';
  replyTargetKnown: boolean;                 // 0: replyToExternalMessageId is a messageKey of this account's ledger
  riskAccepted: boolean | null;              // 1
  deviceMode: DeviceMode | null;             // 2 (null = no device row: treated as PAUSED, D185)
  halted: boolean;                           // 3
  versionValidated: boolean | null;          // 4: the BUSINESS app's installed version
  recipientIsPairedProbe: boolean;           // 4: the canary exception
  author: 'AI' | 'OPERATOR' | 'SYSTEM' | null;
  appMode: AppAccountMode;                   // 5
  hasFlow: boolean;                          // 5b (C11-2)
  recipientKind: AddressKind;                // 6
  accountIdentityKind: PhoneIdentityKind;    // 6
  threadIsGroup: boolean;                    // 7
  messageRequestPending: boolean;            // 8
  textLength: number; maxTextLength: number; cannotReproduce: boolean;  // 9
  sendsLastHour: number; sendsLastDay: number;                          // 10
  notAfterPassed: boolean;                   // 11
}
export interface GateRefusal { gate: string; code: SendFailureCode; retriable: boolean; detail: PhoneOutcomeDetail | null }

const refuse = (gate: string, code: SendFailureCode, detail: PhoneOutcomeDetail | null = null): GateRefusal =>
  ({ gate, code, retriable: isRetriableSendFailure(code), detail });

export const ceilingReached = (lastHour: number, lastDay: number): boolean =>
  lastHour >= PHONE_LIMITS.appSendsPerHour || lastDay >= PHONE_LIMITS.appSendsPerDay;

type Gate = (f: AcceptanceFacts) => GateRefusal | null;
const G: Record<string, Gate> = {
  '0': (f) => (f.command === 'im-send' && !f.replyTargetKnown ? refuse('0', 'REPLY_TARGET_UNKNOWN') : null),
  '1': (f) => (f.riskAccepted !== true ? refuse('1', 'RISK_NOT_ACCEPTED') : null),
  '2': (f) => (f.deviceMode !== 'AUTO' ? refuse('2', 'ACCOUNT_PAUSED', 'DEVICE_PAUSED') : null),
  '3': (f) => (f.halted ? refuse('3', 'CHANNEL_HALTED') : null),
  '4': (f) => (f.command === 'im-send' && f.versionValidated !== true && !f.recipientIsPairedProbe ? refuse('4', 'UNVALIDATED_APP_VERSION') : null),
  '5': (f) => (f.author === 'AI' && f.appMode === 'HUMAN_ONLY' ? refuse('5', 'CHANNEL_HUMAN_ONLY') : null),
  '5b': (f) => (!f.hasFlow ? refuse('5b', 'CHANNEL_HUMAN_ONLY', 'NO_DRIVER') : null),
  '6': (f) => (f.recipientKind === 'THREAD_KEY' || f.recipientKind !== f.accountIdentityKind ? refuse('6', 'WEAK_RECIPIENT') : null),
  '7': (f) => (f.command === 'im-send' && f.threadIsGroup ? refuse('7', 'GROUP_THREAD') : null),
  '8': (f) => (f.command === 'im-send' && f.messageRequestPending ? refuse('8', 'CHANNEL_HUMAN_ONLY', 'MESSAGE_REQUEST_PENDING') : null),
  '9': (f) => (f.textLength > f.maxTextLength ? refuse('9', 'TEXT_TOO_LONG') : f.cannotReproduce ? refuse('9', 'TEXT_FIDELITY') : null),
  '10': (f) => (ceilingReached(f.sendsLastHour, f.sendsLastDay) ? refuse('10', 'APP_CAP_REACHED') : null),
  '11': (f) => (f.notAfterPassed ? refuse('11', 'INTENT_EXPIRED') : null),
};
const run = (order: readonly string[], f: AcceptanceFacts): GateRefusal | null => {
  for (const g of order) { const r = G[g]?.(f) ?? null; if (r) return r; }
  return null;
};

/** When the command arrives (im-send, probe-send). */
export const evaluateAcceptanceGates = (f: AcceptanceFacts): GateRefusal | null =>
  run(['0', '1', '2', '3', '4', '5', '5b', '6', '7', '8', '9', '10', '11'], f);
/** When the runner picks the intent (QUEUED → RUNNING). */
export const evaluateRunnerGates = (f: AcceptanceFacts): GateRefusal | null => run(['1', '2', '3', '5', '10', '11'], f);
/** Right before TAP_INTENDED (flow step 5). */
export const evaluatePreTapGates = (f: AcceptanceFacts): GateRefusal | null => run(['1', '2', '3', '10'], f);
```

`v2/services/phone/src/domain/intents/send-status.ts`:

```ts
// v2/services/phone/src/domain/intents/send-status.ts — the intent as the channel contract sees it (contracts §4.3, §6.5(c)).
import {
  isRetriableSendFailure, type ChannelSendStatus, type IntentOutcomeCode, type IntentState, type JournalStep,
  type PhoneOutcomeDetail, type SEND_UNCONFIRMED_CODES, type SendFailureCode, type SendOutcome,
} from '@jeeta/contracts';
import { sendPhaseOf } from '../flow/steps';

export interface IntentStatusInput {
  id: string; state: IntentState; lastStep: JournalStep | null; attemptNo: number;
  outcomeCode: IntentOutcomeCode | null; retriable: boolean | null; retryAfterMs: number | null; detail: string | null;
  tombstone: boolean; settledAt: Date | null;
  /** The messageKey of our CONFIRMED bubble (observed_messages.intentId = id), for SENT. */
  sentMessageKey: string | null;
}

/** A FAILED settlement with the retriability its code fixes (D98) and a retry hint only when retriable. */
export function failed(code: SendFailureCode, detail: PhoneOutcomeDetail | null, retryAfterMs: number | null = null):
  { state: 'FAILED'; outcomeCode: SendFailureCode; retriable: boolean; retryAfterMs: number | null; detail: string | null } {
  const retriable = isRetriableSendFailure(code);
  return { state: 'FAILED', outcomeCode: code, retriable, retryAfterMs: retriable ? retryAfterMs : null, detail };
}

export function unconfirmed(code: (typeof SEND_UNCONFIRMED_CODES)[number], detail: PhoneOutcomeDetail | null):
  { state: 'UNCONFIRMED'; outcomeCode: IntentOutcomeCode; retriable: null; retryAfterMs: null; detail: string | null } {
  return { state: 'UNCONFIRMED', outcomeCode: code, retriable: null, retryAfterMs: null, detail };
}

export function outcomeOf(i: IntentStatusInput): SendOutcome | null {
  const at = (i.settledAt ?? new Date(0)).toISOString();
  switch (i.state) {
    case 'SENT':
      return { status: 'SENT', externalMessageId: i.sentMessageKey ?? `out:${i.id}`, sentAt: at };
    case 'FAILED': {
      const code = (i.outcomeCode ?? 'TRANSIENT') as SendFailureCode;
      const retriable = isRetriableSendFailure(code);
      return { status: 'FAILED', retriable, code, retryAfterMs: retriable ? i.retryAfterMs : null, detail: i.detail };
    }
    case 'UNCONFIRMED':
      return { status: 'UNCONFIRMED', code: (i.outcomeCode ?? 'OUTCOME_UNKNOWN') as (typeof SEND_UNCONFIRMED_CODES)[number], detail: i.detail };
    case 'QUEUED': case 'RUNNING': case 'VERIFYING':
      return null;
  }
}

/** Reply of im-send, cancel-send and send-status: the intent's CURRENT state (replyOnRepeat 'current', §1.6). */
export function toChannelSendStatus(turnId: string, i: IntentStatusInput): ChannelSendStatus {
  if (i.tombstone) {
    return { turnId, attemptNo: null, ledgerRef: null, phase: 'SETTLED', tombstoned: true,
      outcome: { status: 'FAILED', retriable: false, code: 'CANCELLED', retryAfterMs: null, detail: null }, externalMessageId: null };
  }
  const outcome = outcomeOf(i);
  return {
    turnId, attemptNo: i.attemptNo, ledgerRef: { kind: 'intent', id: i.id }, phase: sendPhaseOf(i), tombstoned: false, outcome,
    externalMessageId: outcome?.status === 'SENT' ? outcome.externalMessageId : null,
  };
}
```

`v2/services/phone/src/domain/observations/decide.ts`:

```ts
// v2/services/phone/src/domain/observations/decide.ts — what a NEW observation becomes (contracts §6.5(e), pure).
import type { AutomationMode, ObservationKind, ObservationLogReason, PhoneSuppressionCode } from '@jeeta/contracts';

export interface NewObservationFacts {
  direction: 'INBOUND' | 'OUTBOUND';
  kind: ObservationKind;
  mediaCaption: string | null;
  accountRole: 'BUSINESS' | 'PROBE';
  threadIsGroup: boolean;
  threadFirstSync: boolean;            // the thread had no watermark yet, or a reinstall / re-login reset it
  threadWeak: boolean;                 // only the THREAD_KEY is known
  messageRequestPending: boolean;      // Instagram request screen, not accepted
  automationMode: AutomationMode;      // the account's derived mode
  probe: 'recognised' | 'from-probe-without-token' | 'not-probe';
  ownAutomationText: boolean;          // an outbound text equal to a recorded appAutomationTexts entry
  withinEchoGrace: boolean;            // first seen ≤ PHONE_LIMITS.echoGraceMs after our TAP_INTENDED in this thread
}
export type ObservationDecision =
  | { state: 'LOGGED'; logReason: ObservationLogReason }
  | { state: 'FORWARDED'; suppression: PhoneSuppressionCode | null; isProbe: boolean }
  | { state: 'ECHO' }
  | { state: 'ECHO_PENDING' }
  | { state: 'TARGET_UPDATE'; action: 'EDIT' | 'DELETE' };

export function decideNewObservation(f: NewObservationFacts): ObservationDecision {
  if (f.threadIsGroup) return { state: 'LOGGED', logReason: 'GROUP_THREAD' };
  if (f.accountRole === 'PROBE') return { state: 'LOGGED', logReason: 'PROBE_SIDE' };
  if (f.kind === 'EDIT' || f.kind === 'DELETE') return { state: 'TARGET_UPDATE', action: f.kind };
  if (f.kind === 'REACTION' || f.kind === 'CALL' || f.kind === 'SYSTEM') return { state: 'LOGGED', logReason: 'NON_MESSAGE_KIND' };
  if (f.direction === 'OUTBOUND') {
    if (f.automationMode === 'CANARY') return { state: 'LOGGED', logReason: 'CANARY_OBSERVE_ONLY' };
    if (f.ownAutomationText) return { state: 'LOGGED', logReason: 'APP_AUTOMATION' };
    return f.withinEchoGrace ? { state: 'ECHO_PENDING' } : { state: 'ECHO' };
  }
  if (f.probe === 'from-probe-without-token') return { state: 'LOGGED', logReason: 'PROBE_MARKER_MISSING' };
  if (f.probe === 'recognised') return { state: 'FORWARDED', suppression: null, isProbe: true };
  if (f.threadFirstSync) return { state: 'FORWARDED', suppression: 'FIRST_SYNC', isProbe: false };
  if (f.messageRequestPending) return { state: 'FORWARDED', suppression: 'MESSAGE_REQUEST', isProbe: false };
  if (f.threadWeak) return { state: 'FORWARDED', suppression: 'WEAK_IDENTITY', isProbe: false };
  if (f.kind === 'MEDIA' && (f.mediaCaption === null || f.mediaCaption.trim() === '')) return { state: 'FORWARDED', suppression: 'MEDIA_ONLY', isProbe: false };
  return { state: 'FORWARDED', suppression: null, isProbe: false };
}
```

`v2/services/phone/src/domain/observations/probe.ts`:

```ts
// v2/services/phone/src/domain/observations/probe.ts — contracts §4.6 "Phone": the phone recognises a probe turn from
// its own ledger, without the key (the HMAC lives only in monitor and mail).
import { PROBE_ACK_PREFIX, PROBE_IM_TOKEN_RE, type ProbeDepth } from '@jeeta/contracts';

export function probeTokenIn(text: string): { token: string; runId: string; depth: ProbeDepth } | null {
  const m = PROBE_IM_TOKEN_RE.exec(text);
  if (!m || m[1] === undefined || (m[2] !== 'transport' && m[2] !== 'full')) return null;
  return { token: m[0], runId: m[1], depth: m[2] };
}

const ACK_RE = new RegExp(`${PROBE_ACK_PREFIX} ([0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12})`);
/** The run id of a transport-depth reply `PROBE-ACK <runId>` (D88). */
export const probeAckRunId = (text: string): string | null => ACK_RE.exec(text)?.[1] ?? null;
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/domain/intents src/domain/observations/decide.spec.ts && pnpm exec tsc -b services/phone`
Expected: `Tests: 18 passed, 18 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/domain/intents v2/services/phone/src/domain/observations/decide.ts v2/services/phone/src/domain/observations/decide.spec.ts \
  v2/services/phone/src/domain/observations/probe.ts && git commit -m "feat(v2-phone): add the acceptance gates, the send-status projection and the new-observation decision"
```

### Task 10: The application ports of this plan and `PhoneCore`

**Files:**
- Create (under `v2/services/phone/src/application/ports/`): `app-account.repository.port.ts`, `thread.repository.port.ts`, `thread-tombstone.repository.port.ts`, `observed-message.repository.port.ts`, `intent.repository.port.ts`, `journal.repository.port.ts`, `evidence.repository.port.ts`, `evidence-store.port.ts`, `validated-version.repository.port.ts`, `conversation-client.port.ts`, `thread-key-hasher.port.ts`, `ui-driver.port.ts`, `notification-source.port.ts`, `send-fence.port.ts`, `send-tap.port.ts`
- Create: `v2/services/phone/src/application/core.ts`
- Test: `v2/services/phone/src/application/core.spec.ts`

**Interfaces:**
- Consumes: the port blocks of contracts §6.5(e) (`// v2/services/phone/src/application/ports/*.port.ts`, one file each) with Contract addition C11-6; `TxHandle`, `UnitOfWork`, `EventSink`, `AuditLog`, `AuditEntry`, `JobQueue` from `@jeeta/persistence`; `MessageBus` from `@jeeta/bus`; `Clock`, `IdGenerator`, `Result` from `@jeeta/kernel`; `DeviceRepository` (plan 05 Task 6), `RiskGatePort`, `LogPort` (plan 05 Task 6); `Actor`, `EventMeta`, `PHONE_AUDIT_ACTIONS` from `@jeeta/contracts`.
- Produces: the interfaces `AppAccountRecord`, `AppAccountRepository`, `ThreadWatermark`, `ThreadRecord`, `ThreadRepository` (+ `listWeak`), `ThreadTombstoneRecord`, `ThreadTombstoneRepository`, `ObservedMessageRecord`, `ObservedMessageRepository` (+ `echoPendingBefore`, `newestInbound`), `IntentRecord`, `IntentRepository` (+ `findReplyByProbeRun`, `uncountedProbeSends`, `markCanaryCounted`, `pruneSettledBefore`), `JournalEntryRecord`, `JournalRepository`, `EvidenceRecord`, `EvidenceRepository`, `EvidenceStore`, `ValidatedVersionRecord`, `ValidatedVersionRepository`, `ConversationClient`, `ThreadKeyHasher`, `SendTapPort` (C11-3), re-exports `UiDriver`, `UiError`, `UiElementRef`, `UiSelectorChain`, `NotificationSource`, `SendPermitPort`, `SendsHaltedPort`, `SendPermitAnswer`; `interface PhoneCore`, `type PhoneAuditAction = (typeof PHONE_AUDIT_ACTIONS)[number]`, `eventMeta(core: Pick<PhoneCore, 'ids' | 'clock' | 'tenantId'>, ctx: { correlationId: string; causationId: string | null; actor: Actor }): EventMeta`, `audit(core: Pick<PhoneCore, 'ids' | 'clock' | 'tenantId'>, e: { actor: Actor; action: PhoneAuditAction; targetKind: string; targetId: string | null; correlationId: string | null; detail?: AuditEntry['detail'] }): AuditEntry`, `SYSTEM_ACTOR: Actor` (`{ kind: 'system', id: 'phone:core' }`), `SERVICE_ACTOR: Actor` (`{ kind: 'service', id: 'phone' }`).

The port blocks are pasted from contracts §6.5(e) as they stand (plan 05 already created `adb.port.ts`,
`device.repository.port.ts`, `risk-gate.port.ts`, `host-units.port.ts`, `appium-server.port.ts` and `log.port.ts`; they are
not touched). `PhoneCore` bundles what nearly every use case needs, so a use case declares
`Pick<PhoneCore, …>` instead of a dozen constructor parameters; only `composition/` builds one. `application/`
imports only the core packages (spec §13.2 rule 1).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/core.spec.ts`:

```ts
// v2/services/phone/src/application/core.spec.ts
import { FakeClock, SequenceIdGenerator } from '@jeeta/kernel';
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import { SERVICE_ACTOR, SYSTEM_ACTOR, audit, eventMeta } from './core';

describe('PhoneCore helpers', () => {
  const clock = new FakeClock('2026-10-02T10:00:00.000Z');
  const core = { clock, ids: new SequenceIdGenerator(clock), tenantId: DEFAULT_TENANT_ID };

  it('builds event metadata from the ports: id, wall time, tenant and the causal chain', () => {
    const m = eventMeta(core, { correlationId: '01900000-0000-7000-8000-0000000000c1', causationId: null, actor: SERVICE_ACTOR });
    expect(m).toMatchObject({ occurredAt: '2026-10-02T10:00:00.000Z', tenantId: DEFAULT_TENANT_ID, correlationId: '01900000-0000-7000-8000-0000000000c1', causationId: null, actor: { kind: 'service', id: 'phone' } });
    expect(m.id).toMatch(/^[0-9a-f-]{36}$/);
  });

  it('builds an audit entry with ids and codes only (spec §10.1)', () => {
    const e = audit(core, { actor: SYSTEM_ACTOR, action: 'TAP_INTENDED', targetKind: 'intent', targetId: 'i1', correlationId: null, detail: { attemptNo: 1 } });
    expect(e).toMatchObject({ tenantId: DEFAULT_TENANT_ID, action: 'TAP_INTENDED', targetKind: 'intent', targetId: 'i1', detail: { attemptNo: 1 }, actor: { kind: 'system', id: 'phone:core' } });
    expect(e.at.toISOString()).toBe('2026-10-02T10:00:00.000Z');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/core.spec.ts`
Expected: FAIL with `Cannot find module './core'`.

- [ ] **Step 3: Implement**

Paste, from contracts §6.5(e) block `// v2/services/phone/src/application/ports/*.port.ts — one file each (kebab name in the
comment)`, each commented section into its own file under `v2/services/phone/src/application/ports/`, with the block's
imports reduced to what that file uses. The sections and their files: `app-account.repository.port.ts`,
`thread.repository.port.ts`, `thread-tombstone.repository.port.ts`, `observed-message.repository.port.ts`,
`intent.repository.port.ts`, `journal.repository.port.ts`, `evidence.repository.port.ts` + `evidence-store.port.ts` (the
block's combined section is split into these two files), `validated-version.repository.port.ts`,
`conversation-client.port.ts`, `thread-key-hasher.port.ts`. Then add C11-6's members (`listWeak`, `echoPendingBefore`,
`newestInbound`, `findReplyByProbeRun`, `uncountedProbeSends`, `markCanaryCounted`, `pruneSettledBefore`) at the end of
their interfaces, and give `JournalRepository.pruneBefore` and `EvidenceRepository.pruneExpired` the leading parameter
`tenantId: string` (C11-6). The two files whose content differs from a plain paste:

`v2/services/phone/src/application/ports/intent.repository.port.ts`:

```ts
// v2/services/phone/src/application/ports/intent.repository.port.ts — contracts §6.5(e) + C11-6.
import type { TxHandle } from '@jeeta/persistence';
import type { IntentKind, IntentOutcomeCode, IntentState, JournalStep, PhoneIdentityKind, ProbeDepth, SendFailureCode } from '@jeeta/contracts';

export interface IntentRecord {
  id: string; tenantId: string; kind: IntentKind; priority: 'REPLY' | 'PROBE';
  appAccountId: string | null; threadId: string | null; conversationId: string | null; turnId: string | null; attemptNo: number;
  probeRunId: string | null; probeDepth: ProbeDepth | null; probeToken: string | null; probeTokenConsumedAt: Date | null;
  author: 'AI' | 'OPERATOR' | 'SYSTEM' | null; recipientKind: PhoneIdentityKind | null; recipientValue: string | null;
  replyToMessageKey: string | null; text: string; state: IntentState;
  outcomeCode: IntentOutcomeCode | null; retriable: boolean | null; retryAfterMs: number | null; detail: string | null;
  tombstone: boolean; lastStep: JournalStep | null; leaseToken: string | null; anchorObservationId: string | null;
  appVersionName: string | null; notAfter: Date; queuedAt: Date; startedAt: Date | null; tapIntendedAt: Date | null;
  tappedAt: Date | null; verifyingSince: Date | null; settledAt: Date | null; cancelledAt: Date | null; correlationId: string;
}
export interface IntentRepository {
  insert(tx: TxHandle, row: IntentRecord): Promise<'inserted' | 'exists'>;
  get(tenantId: string, id: string): Promise<IntentRecord | null>;
  findByTurn(tenantId: string, turnId: string): Promise<IntentRecord | null>;
  findProbeSend(tenantId: string, probeRunId: string): Promise<IntentRecord | null>;
  /** FAILED{retriable:true} → QUEUED with the new attempt (same row); false in every other state. */
  requeueForAttempt(tx: TxHandle, tenantId: string, id: string, attemptNo: number, notAfter: Date, at: Date): Promise<boolean>;
  /** Highest priority (PROBE last), then queuedAt. */
  nextQueued(tenantId: string, appAccountIds: ReadonlyArray<string>): Promise<IntentRecord | null>;
  transition(tx: TxHandle, tenantId: string, id: string, from: ReadonlyArray<IntentState>, to: IntentState,
    patch: Partial<Pick<IntentRecord, 'outcomeCode' | 'retriable' | 'retryAfterMs' | 'detail' | 'leaseToken' | 'startedAt' | 'tappedAt' | 'verifyingSince' | 'settledAt' | 'cancelledAt' | 'threadId' | 'appVersionName'>>): Promise<boolean>;
  /** Flow step progress; fenced: updates only while leaseToken matches. */
  recordStep(tx: TxHandle, tenantId: string, id: string, step: JournalStep, leaseToken: string, patch?: { anchorObservationId?: string | null; tapIntendedAt?: Date }): Promise<boolean>;
  writeTombstone(tx: TxHandle, row: Pick<IntentRecord, 'id' | 'tenantId' | 'turnId' | 'correlationId' | 'notAfter' | 'queuedAt'> & { at: Date }): Promise<'inserted' | 'exists'>;
  /** QUEUED → FAILED{retriable:false, code} for the device's or account's intents; returns their ids (settled events follow). */
  dropQueued(tx: TxHandle, tenantId: string, where: { deviceId?: string; appAccountId?: string }, code: SendFailureCode, detail: string | null, at: Date): Promise<string[]>;
  inFlight(tenantId: string): Promise<IntentRecord[]>;                                     // RUNNING | VERIFYING (restart rule)
  countTapIntended(tenantId: string, appAccountId: string, since: Date): Promise<{ count: number; oldest: Date | null }>;
  stats(tenantId: string, now: Date): Promise<{ queued: number; oldestQueuedAgeMs: number | null; unconfirmed24h: number; sendsLastHour: number }>;
  consumeProbeToken(tx: TxHandle, tenantId: string, token: string, at: Date): Promise<IntentRecord | null>;   // once
  deleteForErasure(tx: TxHandle, tenantId: string, where: { threadIds: ReadonlyArray<string>; conversationIds: ReadonlyArray<string> }): Promise<string[]>;
  // ── C11-6 ──
  findReplyByProbeRun(tenantId: string, probeRunId: string): Promise<IntentRecord | null>;
  uncountedProbeSends(tenantId: string, settledBefore: Date, limit: number): Promise<IntentRecord[]>;
  markCanaryCounted(tx: TxHandle, tenantId: string, id: string, at: Date): Promise<boolean>;
  pruneSettledBefore(tenantId: string, before: Date): Promise<number>;
}
```

`v2/services/phone/src/application/ports/send-tap.port.ts`:

```ts
// v2/services/phone/src/application/ports/send-tap.port.ts — C11-3: the one Send tap (spec §13.2 rule 8), implemented
// only by src/adapters/outbound/apps/send-tap.ts.
import type { Result } from '@jeeta/kernel';
import type { LeaseGuard, UiDriver, UiError } from '@jeeta/contracts';

export interface SendTapPort {
  /** Finds the Send button of `targetPackage` on the current screen with `ui` and taps it under `guard`. */
  tapSend(input: { targetPackage: string; ui: UiDriver; guard: LeaseGuard; timeoutMs: number }): Promise<Result<void, UiError>>;
}
```

`v2/services/phone/src/application/ports/ui-driver.port.ts`, `notification-source.port.ts` and `send-fence.port.ts`
(the shared device and fence ports live in `@jeeta/contracts`, D28):

```ts
// v2/services/phone/src/application/ports/ui-driver.port.ts
export type { UiDriver, UiError, UiElementRef, UiSelector, UiSelectorChain, UiBackend, LeaseGuard } from '@jeeta/contracts';
```

```ts
// v2/services/phone/src/application/ports/notification-source.port.ts
export type { NotificationSource, NotificationRecord, NotificationMessage, NotificationPollResult } from '@jeeta/contracts';
```

```ts
// v2/services/phone/src/application/ports/send-fence.port.ts
export type { SendPermitPort, SendsHaltedPort, SendPermitAnswer } from '@jeeta/contracts';
```

`v2/services/phone/src/application/core.ts`:

```ts
// v2/services/phone/src/application/core.ts — the dependency bundle the use cases take (Pick<PhoneCore, …>); built only in composition/.
import type { Clock, IdGenerator } from '@jeeta/kernel';
import type { MessageBus } from '@jeeta/bus';
import type { AuditEntry, AuditLog, EventSink, JobQueue, UnitOfWork } from '@jeeta/persistence';
import type { Actor, EventMeta, PHONE_AUDIT_ACTIONS } from '@jeeta/contracts';
import type { AppAccountRepository } from './ports/app-account.repository.port';
import type { DeviceRepository } from './ports/device.repository.port';
import type { EvidenceRepository } from './ports/evidence.repository.port';
import type { EvidenceStore } from './ports/evidence-store.port';
import type { IntentRepository } from './ports/intent.repository.port';
import type { JournalRepository } from './ports/journal.repository.port';
import type { LogPort } from './ports/log.port';
import type { ObservedMessageRepository } from './ports/observed-message.repository.port';
import type { RiskGatePort } from './ports/risk-gate.port';
import type { ThreadKeyHasher } from './ports/thread-key-hasher.port';
import type { ThreadRepository } from './ports/thread.repository.port';
import type { ThreadTombstoneRepository } from './ports/thread-tombstone.repository.port';
import type { ValidatedVersionRepository } from './ports/validated-version.repository.port';

export type PhoneAuditAction = (typeof PHONE_AUDIT_ACTIONS)[number];

export interface PhoneCore {
  tenantId: string;
  clock: Clock;
  ids: IdGenerator;
  uow: UnitOfWork;
  events: EventSink;
  audit: AuditLog;
  jobs: JobQueue;
  log: LogPort;
  devices: DeviceRepository;
  accounts: AppAccountRepository;
  threads: ThreadRepository;
  tombstones: ThreadTombstoneRepository;
  observations: ObservedMessageRepository;
  intents: IntentRepository;
  journal: JournalRepository;
  evidence: EvidenceRepository;
  evidenceStore: EvidenceStore;
  versions: ValidatedVersionRepository;
  riskGate: RiskGatePort;
  hasher: ThreadKeyHasher;
  /** Core NATS hop marks (contracts §2.7): fire-and-forget, metadata only. */
  hops: Pick<MessageBus, 'publishHop'>;
}

/** A component of the phone acting on its own (spec §2.1 "system" actor, "<service>:<component>"). */
export const SYSTEM_ACTOR: Actor = { kind: 'system', id: 'phone:core' };
/** The phone acting on its own decision on another service's subject (send-permit, merge-contact; contracts §2.1). */
export const SERVICE_ACTOR: Actor = { kind: 'service', id: 'phone' };

export function eventMeta(core: Pick<PhoneCore, 'ids' | 'clock' | 'tenantId'>, ctx: { correlationId: string; causationId: string | null; actor: Actor }): EventMeta {
  return { id: core.ids.next(), occurredAt: core.clock.wallNowIso(), tenantId: core.tenantId, correlationId: ctx.correlationId, causationId: ctx.causationId, actor: ctx.actor };
}

/** Spec §10.1: ids and codes only — no message text, no address. */
export function audit(core: Pick<PhoneCore, 'ids' | 'clock' | 'tenantId'>, e: {
  actor: Actor; action: PhoneAuditAction; targetKind: string; targetId: string | null; correlationId: string | null; detail?: AuditEntry['detail'];
}): AuditEntry {
  return { id: core.ids.next(), tenantId: core.tenantId, at: core.clock.wallNow(), actor: e.actor, action: e.action,
    targetKind: e.targetKind, targetId: e.targetId, correlationId: e.correlationId, detail: e.detail ?? null };
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/core.spec.ts && pnpm exec tsc -b services/phone`
Expected: `Tests: 2 passed, 2 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/ports v2/services/phone/src/application/core.ts v2/services/phone/src/application/core.spec.ts \
  && git commit -m "feat(v2-phone): add the messaging ports of contracts §6.5(e) and the PhoneCore bundle"
```

### Task 11: In-memory fakes, the memory world and one contract suite per repository port

**Files:**
- Create (under `v2/services/phone/test/fakes/`): `in-memory-app-account.repository.fake.ts`, `in-memory-thread.repository.fake.ts`, `in-memory-thread-tombstone.repository.fake.ts`, `in-memory-observed-message.repository.fake.ts`, `in-memory-intent.repository.fake.ts`, `in-memory-journal.repository.fake.ts`, `in-memory-evidence.fake.ts`, `in-memory-validated-version.repository.fake.ts`
- Create: `v2/services/phone/test/support/memory-world.ts`, `v2/services/phone/test/support/rows.ts`
- Create: `v2/services/phone/test/contracts/phone-repositories.contract.ts`
- Test: `v2/services/phone/test/contracts/phone-repositories.memory.spec.ts`

**Interfaces:**
- Consumes: the ports of Task 10; `InMemoryDeviceRepository` (plan 05 Task 6, `test/fakes/in-memory-device.repository.fake.ts`); `InMemoryUnitOfWork`, `InMemoryAuditLog`, `InMemoryJobQueue`, `RecordingEventSink`, `TxHandle` from `@jeeta/persistence`; `FakeClock`, `SequenceIdGenerator` from `@jeeta/kernel`; `describeRepositoryContract` from `@jeeta/test-kit`; `DEFAULT_TENANT_ID` from `@jeeta/contracts`.
- Produces: the eight `InMemory…` fakes (same names as their ports with the `InMemory` prefix; `InMemoryEvidenceRepository` and `InMemoryEvidenceStore` share one file); `interface PhoneRepos { devices; accounts; threads; tombstones; observations; intents; journal; evidence; versions }`; `memoryRepos(): PhoneRepos` (wires the fakes' cross-table hooks: a thread delete cascades its observations, an intent's account maps to its device, a journal `turnId` filter reads the intents); `interface MemoryWorld extends PhoneRepos { clock: FakeClock; ids: SequenceIdGenerator; uow: InMemoryUnitOfWork; events: RecordingEventSink; audit: InMemoryAuditLog; jobs: InMemoryJobQueue; evidenceStore: InMemoryEvidenceStore; tenantId: string }`, `memoryWorld(startIso?: string): MemoryWorld`; row builders `deviceRow`, `accountRow`, `threadRow`, `observationRow`, `intentRow`, `journalRow`, `evidenceRow`, `versionRow` (each `(over?: Partial<…>) => …Record` with valid defaults); `interface PhoneRepoSubject { repos: PhoneRepos; tx<T>(fn: (tx: TxHandle) => Promise<T>): Promise<T> }`; `phoneRepositoryCases(subject: () => PhoneRepoSubject): void` (one `describe` per port).

Spec §13.1: "Her depo portunun tek bir sözleşme test takımı vardır ve hem bellek içi sahteye hem Postgres adaptörüne
karşı çalışır" — v1's fake once accepted for eight weeks a query Prisma refused. The suite below runs here against the
fakes (unit lane) and in Task 12 against Postgres (contract lane). The fakes hold rows in arrays and apply exactly the
rules the Postgres adapters apply in SQL: the unique keys of the baseline (one live account per package and Android
user; one thread per key; one intent per turn; one PROBE_SEND per run), the monotonic watermark, the lease-fenced step
record, re-queue only from `FAILED{retriable:true}`, a probe token consumed once, the later tombstone watermark.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/support/rows.ts`:

```ts
// v2/services/phone/test/support/rows.ts — valid default rows for the phone's tables (synthetic data only, spec §10.6).
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import type { AppAccountRecord } from '../../src/application/ports/app-account.repository.port';
import type { DeviceRecord } from '../../src/application/ports/device.repository.port';
import type { EvidenceRecord } from '../../src/application/ports/evidence.repository.port';
import type { IntentRecord } from '../../src/application/ports/intent.repository.port';
import type { JournalEntryRecord } from '../../src/application/ports/journal.repository.port';
import type { ObservedMessageRecord } from '../../src/application/ports/observed-message.repository.port';
import type { ThreadRecord } from '../../src/application/ports/thread.repository.port';
import type { ValidatedVersionRecord } from '../../src/application/ports/validated-version.repository.port';

export const T = DEFAULT_TENANT_ID;
export const T0 = new Date('2026-10-02T10:00:00.000Z');
let n = 0;
/** Deterministic, valid UUIDv7 ids for test rows (the last 12 hex digits count up). */
export const rid = (): string => `01900000-0000-7000-8000-${(++n).toString(16).padStart(12, '0')}`;

export const deviceRow = (over: Partial<DeviceRecord> = {}): Omit<DeviceRecord, 'mode' | 'modeChangedAt' | 'modeChangedBy'> => ({
  id: rid(), tenantId: T, serial: `SER-${n}`, model: 'Test Phone', androidVersion: '14', label: 'Test Phone', lastState: 'ready',
  lastStateAt: T0, firstSeenAt: T0, ...over,
});
export const accountRow = (deviceId: string, over: Partial<AppAccountRecord> = {}): AppAccountRecord => ({
  id: rid(), tenantId: T, deviceId, channel: 'WHATSAPP', role: 'BUSINESS', packageName: 'com.whatsapp.w4b', androidUserId: 0,
  identityKind: 'PHONE_E164', identityValue: '+905000000000', displayName: 'Jeeta Test', probeCounterpartId: null,
  mode: 'AUTO', modeReason: 'OPERATOR', modeChangedAt: null, haltedAt: null, haltReason: null, haltMinUntil: null, haltEvidenceId: null,
  installed: true, versionName: '1.0.0', versionCode: 1n, versionCheckedAt: T0, loggedIn: true, loggedInCheckedAt: T0, muted: false,
  lastTouchedAt: null, lastInboundAt: null, lastSendAt: null, appAutomationTexts: [], registeredAt: T0, removedAt: null, ...over,
});
export const threadRow = (appAccountId: string, over: Partial<ThreadRecord> = {}): ThreadRecord => ({
  id: rid(), tenantId: T, appAccountId, conversationKey: `th-${n}`, keySource: 'NOTIFICATION_SHORTCUT', identityKind: 'PHONE_E164',
  identityValue: '+905000000001', identityProvenAt: T0, recordedTitle: null, lastTitle: 'Kaya', isGroup: false, isMessageRequest: false,
  messageRequestAcceptedAt: null, muted: false, contactId: null, conversationId: null,
  watermark: { observationId: null, day: null, minute: null, ordinal: null }, firstSyncedAt: T0, lastReadAt: null,
  lastNotificationAt: null, listPreviewHash: null, listTimeLabel: null, ...over,
});
export const observationRow = (appAccountId: string, threadId: string, over: Partial<ObservedMessageRecord> = {}): ObservedMessageRecord => {
  const id = over.id ?? rid();
  return {
    id, tenantId: T, appAccountId, threadId, messageKey: `obs:${id}`, direction: 'INBOUND', kind: 'TEXT', mediaKind: null,
    text: 'Merhaba', textNorm: 'Merhaba', textTruncated: false, targetObservationId: null, senderLabel: null, notificationKey: null,
    notifPostedAt: null, notifMessageAt: null, screenDay: null, screenMinute: null, screenOrdinal: null, firstSource: 'NOTIFICATION',
    seenInNotificationAt: T0, seenInThreadAt: null, state: 'FORWARDED', logReason: null, automationAllowed: true, suppressionReason: null,
    intentId: null, turnId: null, eventId: null, forwardedAt: T0, forwardAttempts: 0, nextRepublishAt: new Date(T0.getTime() + 120_000),
    ingestedAt: null, probeRunId: null, probeToken: null, editedAt: null, deletedAt: null, correlationId: rid(), createdAt: T0, lastSeenAt: T0,
    ...over,
  };
};
export const intentRow = (over: Partial<IntentRecord> = {}): IntentRecord => ({
  id: rid(), tenantId: T, kind: 'REPLY', priority: 'REPLY', appAccountId: null, threadId: null, conversationId: rid(), turnId: rid(),
  attemptNo: 1, probeRunId: null, probeDepth: null, probeToken: null, probeTokenConsumedAt: null, author: 'AI', recipientKind: 'PHONE_E164',
  recipientValue: '+905000000001', replyToMessageKey: 'obs:x', text: 'Siparişiniz yolda', state: 'QUEUED', outcomeCode: null,
  retriable: null, retryAfterMs: null, detail: null, tombstone: false, lastStep: null, leaseToken: null, anchorObservationId: null,
  appVersionName: null, notAfter: new Date(T0.getTime() + 300_000), queuedAt: T0, startedAt: null, tapIntendedAt: null, tappedAt: null,
  verifyingSince: null, settledAt: null, cancelledAt: null, correlationId: rid(), ...over,
});
export const journalRow = (deviceId: string, over: Partial<JournalEntryRecord> = {}): JournalEntryRecord => ({
  id: rid(), tenantId: T, deviceId, intentId: null, jobId: null, leaseHolder: 'REPLY', leaseToken: 'boot:1', seq: 1, step: 'WAKE',
  status: 'OK', code: null, backend: 'appium', durationMs: 5, evidenceId: null, actorKind: 'system', actorId: 'phone:core', at: T0, ...over,
});
export const evidenceRow = (deviceId: string, over: Partial<EvidenceRecord> = {}): EvidenceRecord => {
  const id = over.id ?? rid();
  return {
    id, tenantId: T, deviceId, intentId: null, threadId: null, kind: 'SCREENSHOT', path: `2026/10/02/${id}.png`, sha256: 'a'.repeat(64),
    bytes: 100, width: 10, height: 10, cropped: true, capturedAt: T0, expiresAt: new Date(T0.getTime() + 2_592_000_000), deletedAt: null, ...over,
  };
};
export const versionRow = (over: Partial<ValidatedVersionRecord> = {}): ValidatedVersionRecord => ({
  id: rid(), tenantId: T, packageName: 'com.whatsapp.w4b', versionName: '1.0.0', side: 'BUSINESS', firstSeenAt: T0, requiredTurns: 100,
  canaryTurns: 0, canarySuccesses: 0, canaryWrongSends: 0, lastCountedTurnAt: null, validatedAt: null, validatedBy: null,
  fixturesRef: null, note: null, ...over,
});
```

`v2/services/phone/test/contracts/phone-repositories.contract.ts`:

```ts
// v2/services/phone/test/contracts/phone-repositories.contract.ts — ONE contract suite per repository port of this plan
// (spec §13.1), run against the in-memory fakes (unit lane) and Postgres (contract lane, Task 12).
import type { TxHandle } from '@jeeta/persistence';
import type { PhoneRepos } from '../support/memory-world';
import { T, T0, accountRow, deviceRow, evidenceRow, intentRow, journalRow, observationRow, rid, threadRow, versionRow } from '../support/rows';

export interface PhoneRepoSubject { repos: PhoneRepos; tx: <X>(fn: (tx: TxHandle) => Promise<X>) => Promise<X> }

const at = (ms: number): Date => new Date(T0.getTime() + ms);

async function seedAccount(s: PhoneRepoSubject, over: Parameters<typeof accountRow>[1] = {}) {
  const device = deviceRow();
  await s.tx((h) => s.repos.devices.insertSeen(h, device));
  const account = accountRow(device.id, over);
  expect(await s.tx((h) => s.repos.accounts.insert(h, account))).toBe('inserted');
  return { device, account };
}
async function seedThread(s: PhoneRepoSubject, over: Parameters<typeof threadRow>[1] = {}) {
  const { device, account } = await seedAccount(s);
  const thread = threadRow(account.id, over);
  expect(await s.tx((h) => s.repos.threads.insert(h, thread))).toBe('inserted');
  return { device, account, thread };
}

export function phoneRepositoryCases(subject: () => PhoneRepoSubject): void {
  describe('AppAccountRepository', () => {
    it('one live account per (package, Android user); a removed row frees the pair and stays for the ledger', async () => {
      const s = subject();
      const { device, account } = await seedAccount(s);
      expect(await s.tx((h) => s.repos.accounts.insert(h, accountRow(device.id)))).toBe('conflict');
      expect(await s.tx((h) => s.repos.accounts.markRemoved(h, T, account.id, at(1)))).toBe(true);
      expect(await s.tx((h) => s.repos.accounts.insert(h, accountRow(device.id)))).toBe('inserted');
      expect((await s.repos.accounts.findLiveByPackageUser(T, 'com.whatsapp.w4b', 0))?.id).not.toBe(account.id);
      expect((await s.repos.accounts.list(T, { includeRemoved: true })).some((a) => a.id === account.id && a.removedAt !== null)).toBe(true);
      expect((await s.repos.accounts.listLive(T)).some((a) => a.id === account.id)).toBe(false);
    });
    it('a halt lasts until haltMinUntil; a second halt is a no-op; pairs are written both ways', async () => {
      const s = subject();
      const { device, account } = await seedAccount(s, { packageName: 'com.instagram.android', channel: 'INSTAGRAM', identityKind: 'IG_USERNAME', identityValue: 'jeeta_test' });
      const probe = accountRow(device.id, { packageName: 'com.instagram.lite', channel: 'INSTAGRAM', role: 'PROBE', identityKind: 'IG_USERNAME', identityValue: 'jeeta_probe' });
      await s.tx((h) => s.repos.accounts.insert(h, probe));
      await s.tx((h) => s.repos.accounts.setPair(h, T, account.id, probe.id));
      expect((await s.repos.accounts.get(T, probe.id))?.probeCounterpartId).toBe(account.id);
      expect(await s.tx((h) => s.repos.accounts.halt(h, T, account.id, { at: at(0), reason: 'TRY_AGAIN_LATER', minUntil: at(86_400_000), evidenceId: null }))).toBe(true);
      expect(await s.tx((h) => s.repos.accounts.halt(h, T, account.id, { at: at(5), reason: 'LOGGED_OUT', minUntil: at(99_999_999), evidenceId: null }))).toBe(false);
      expect(await s.tx((h) => s.repos.accounts.liftHalt(h, T, account.id, at(86_399_999)))).toBe(false);
      expect(await s.tx((h) => s.repos.accounts.liftHalt(h, T, account.id, at(86_400_000)))).toBe(true);
      const row = await s.repos.accounts.get(T, account.id);
      expect([row?.haltedAt, row?.haltReason, row?.haltMinUntil]).toEqual([null, null, null]);
    });
    it('records app state and modes on the tenant\'s row only', async () => {
      const s = subject();
      const { account } = await seedAccount(s);
      await s.repos.accounts.recordAppState(null, T, account.id, { versionName: '2.0.0', versionCode: 2n, muted: true, appAutomationTexts: ['Merhaba, hoş geldiniz'] });
      await s.tx((h) => s.repos.accounts.setMode(h, T, account.id, 'HUMAN_ONLY', 'UNKNOWN_DIALOG', at(1)));
      expect(await s.repos.accounts.get(T, account.id)).toMatchObject({ versionName: '2.0.0', versionCode: 2n, muted: true, mode: 'HUMAN_ONLY', modeReason: 'UNKNOWN_DIALOG', appAutomationTexts: ['Merhaba, hoş geldiniz'] });
      expect(await s.repos.accounts.get('01900000-0000-7000-8000-00000000c0de', account.id)).toBeNull();
    });
  });

  describe('ThreadRepository', () => {
    it('one thread per (account, key); identity and contact lookups; a weak listing', async () => {
      const s = subject();
      const { account, thread } = await seedThread(s, { contactId: '01900000-0000-7000-8000-0000000c0001' });
      expect(await s.tx((h) => s.repos.threads.insert(h, threadRow(account.id, { conversationKey: thread.conversationKey })))).toBe('exists');
      expect((await s.repos.threads.findByKey(T, account.id, thread.conversationKey))?.id).toBe(thread.id);
      expect((await s.repos.threads.findByIdentity(T, account.id, 'PHONE_E164', '+905000000001')).map((t) => t.id)).toEqual([thread.id]);
      expect((await s.repos.threads.findByContact(T, '01900000-0000-7000-8000-0000000c0001')).map((t) => t.id)).toEqual([thread.id]);
      const weak = threadRow(account.id, { identityKind: null, identityValue: null, identityProvenAt: null });
      await s.tx((h) => s.repos.threads.insert(h, weak));
      expect((await s.repos.threads.listWeak(T, account.id, 10)).map((t) => t.id)).toEqual([weak.id]);
    });
    it('the watermark never moves backwards (spec §7.5)', async () => {
      const s = subject();
      const { thread } = await seedThread(s);
      expect(await s.tx((h) => s.repos.threads.advanceWatermark(h, T, thread.id, { observationId: null, day: '2026-10-02', minute: '10:00', ordinal: 2 }))).toBe(true);
      expect(await s.tx((h) => s.repos.threads.advanceWatermark(h, T, thread.id, { observationId: null, day: '2026-10-02', minute: '10:00', ordinal: 1 }))).toBe(false);
      expect(await s.tx((h) => s.repos.threads.advanceWatermark(h, T, thread.id, { observationId: null, day: '2026-10-02', minute: '10:01', ordinal: 0 }))).toBe(true);
      expect((await s.repos.threads.get(T, thread.id))?.watermark).toEqual({ observationId: null, day: '2026-10-02', minute: '10:01', ordinal: 0 });
    });
    it('a reinstall resets the first sync of every thread of the account; deleting a thread deletes its observations', async () => {
      const s = subject();
      const { account, thread } = await seedThread(s);
      const o = observationRow(account.id, thread.id);
      await s.tx((h) => s.repos.observations.insert(h, o));
      expect(await s.tx((h) => s.repos.threads.resetFirstSync(h, T, account.id))).toBe(1);
      expect((await s.repos.threads.get(T, thread.id))?.firstSyncedAt).toBeNull();
      await s.tx((h) => s.repos.threads.delete(h, T, thread.id));
      expect(await s.repos.observations.get(T, o.id)).toBeNull();
    });
  });

  describe('ThreadTombstoneRepository', () => {
    it('finds by any key of the ring; the later watermark wins on conflict (spec §10.4)', async () => {
      const s = subject();
      const { account } = await seedAccount(s);
      const base = { tenantId: T, appAccountId: account.id, conversationKeyHmac: 'ab'.repeat(32), keyId: 'k1', erasureId: rid(), createdAt: T0 };
      await s.tx((h) => s.repos.tombstones.upsert(h, { ...base, id: rid(), watermarkDay: '2026-10-02', watermarkMinute: '10:00', watermarkOrdinal: 3 }));
      await s.tx((h) => s.repos.tombstones.upsert(h, { ...base, id: rid(), watermarkDay: '2026-10-01', watermarkMinute: '23:00', watermarkOrdinal: 0 }));
      const found = await s.repos.tombstones.find(T, account.id, [{ keyId: 'k0', hex: 'cd'.repeat(32) }, { keyId: 'k1', hex: 'ab'.repeat(32) }]);
      expect(found).toMatchObject({ watermarkDay: '2026-10-02', watermarkMinute: '10:00', watermarkOrdinal: 3 });
      expect(await s.repos.tombstones.find(T, account.id, [{ keyId: 'k1', hex: 'ef'.repeat(32) }])).toBeNull();
    });
  });

  describe('ObservedMessageRepository', () => {
    it('the window after the anchor is oldest first; touch and guarded transitions', async () => {
      const s = subject();
      const { account, thread } = await seedThread(s);
      const a = observationRow(account.id, thread.id, { createdAt: at(1) });
      const b = observationRow(account.id, thread.id, { createdAt: at(2), text: 'İkinci', textNorm: 'İkinci' });
      const c = observationRow(account.id, thread.id, { createdAt: at(3), text: 'Üçüncü', textNorm: 'Üçüncü' });
      for (const o of [c, a, b]) await s.tx((h) => s.repos.observations.insert(h, o));
      expect((await s.repos.observations.afterAnchor(T, thread.id, a.id, 10)).map((o) => o.id)).toEqual([b.id, c.id]);
      expect((await s.repos.observations.afterAnchor(T, thread.id, null, 2)).map((o) => o.id)).toEqual([b.id, c.id]);
      expect((await s.repos.observations.findByMessageKey(T, account.id, b.messageKey))?.id).toBe(b.id);
      await s.tx((h) => s.repos.observations.touch(h, T, b.id, { text: 'İkinci uzun', textNorm: 'İkinci uzun', seenInThreadAt: at(9), screenDay: '2026-10-02', screenMinute: '10:00', screenOrdinal: 0 }));
      expect(await s.repos.observations.get(T, b.id)).toMatchObject({ text: 'İkinci uzun', screenOrdinal: 0 });
      expect(await s.tx((h) => s.repos.observations.transition(h, T, b.id, ['FORWARDED'], 'INGESTED', { ingestedAt: at(10), turnId: rid() }))).toBe(true);
      expect(await s.tx((h) => s.repos.observations.transition(h, T, b.id, ['FORWARDED'], 'FORWARD_FAILED', {}))).toBe(false);
      expect((await s.repos.observations.newestInbound(T, thread.id))?.id).toBe(c.id);
      expect((await s.repos.observations.lastMatched(T, thread.id))?.id).toBe(c.id);
    });
    it('the source-ledger reconciler sees due FORWARDED rows; stats count pending and failed', async () => {
      const s = subject();
      const { account, thread } = await seedThread(s);
      const due = observationRow(account.id, thread.id, { nextRepublishAt: at(100) });
      const later = observationRow(account.id, thread.id, { nextRepublishAt: at(999_999) });
      const failed = observationRow(account.id, thread.id, { state: 'FORWARD_FAILED', nextRepublishAt: null });
      for (const o of [due, later, failed]) await s.tx((h) => s.repos.observations.insert(h, o));
      expect((await s.repos.observations.dueForRepublish(T, at(200), 10)).map((o) => o.id)).toEqual([due.id]);
      await s.tx((h) => s.repos.observations.recordRepublish(h, T, due.id, 1, at(800_000)));
      expect(await s.repos.observations.get(T, due.id)).toMatchObject({ forwardAttempts: 1, nextRepublishAt: at(800_000) });
      expect(await s.repos.observations.forwardStats(T, at(60_000))).toEqual({ pending: 2, oldestAgeMs: 60_000, failed: 1 });
    });
    it('probe run lookups, probe-side replies, echo-pending rows and deletion by thread', async () => {
      const s = subject();
      const { account, thread } = await seedThread(s);
      const run = rid();
      const p = observationRow(account.id, thread.id, { probeRunId: run, createdAt: at(5) });
      const e = observationRow(account.id, thread.id, { direction: 'OUTBOUND', state: 'ECHO_PENDING', forwardedAt: null, nextRepublishAt: null, createdAt: at(6) });
      for (const o of [p, e]) await s.tx((h) => s.repos.observations.insert(h, o));
      expect((await s.repos.observations.findByProbeRun(T, run)).map((o) => o.id)).toEqual([p.id]);
      expect((await s.repos.observations.probeSideReplies(T, account.id, at(5), 10)).map((o) => o.id)).toEqual([p.id]);
      expect((await s.repos.observations.echoPendingBefore(T, at(7), 10)).map((o) => o.id)).toEqual([e.id]);
      expect(await s.tx((h) => s.repos.observations.deleteForThreads(h, T, [thread.id]))).toBe(2);
    });
  });

  describe('IntentRepository', () => {
    it('one row per turn; re-queued only from FAILED{retriable:true}; a lower or equal attempt runs nothing', async () => {
      const s = subject();
      const { account } = await seedAccount(s);
      const i = intentRow({ appAccountId: account.id });
      expect(await s.tx((h) => s.repos.intents.insert(h, i))).toBe('inserted');
      expect(await s.tx((h) => s.repos.intents.insert(h, intentRow({ appAccountId: account.id, turnId: i.turnId })))).toBe('exists');
      expect(await s.tx((h) => s.repos.intents.requeueForAttempt(h, T, i.id, 2, at(400_000), at(1)))).toBe(false);
      await s.tx((h) => s.repos.intents.transition(h, T, i.id, ['QUEUED'], 'FAILED', { outcomeCode: 'PERMIT_TIMEOUT', retriable: true, settledAt: at(2) }));
      expect(await s.tx((h) => s.repos.intents.requeueForAttempt(h, T, i.id, 2, at(400_000), at(3)))).toBe(true);
      expect(await s.repos.intents.get(T, i.id)).toMatchObject({ state: 'QUEUED', attemptNo: 2, outcomeCode: null, retriable: null, settledAt: null, notAfter: at(400_000) });
      await s.tx((h) => s.repos.intents.transition(h, T, i.id, ['QUEUED'], 'FAILED', { outcomeCode: 'TEXT_MISMATCH', retriable: false, settledAt: at(4) }));
      expect(await s.tx((h) => s.repos.intents.requeueForAttempt(h, T, i.id, 3, at(500_000), at(5)))).toBe(false);
    });
    it('the step record is fenced by the lease token (spec §7.5 "Çit jetonu")', async () => {
      const s = subject();
      const { account } = await seedAccount(s);
      const i = intentRow({ appAccountId: account.id });
      await s.tx((h) => s.repos.intents.insert(h, i));
      await s.tx((h) => s.repos.intents.transition(h, T, i.id, ['QUEUED'], 'RUNNING', { leaseToken: 'boot:7', startedAt: at(1) }));
      expect(await s.tx((h) => s.repos.intents.recordStep(h, T, i.id, 'TAP_INTENDED', 'boot:6', { tapIntendedAt: at(2) }))).toBe(false);
      expect(await s.tx((h) => s.repos.intents.recordStep(h, T, i.id, 'TAP_INTENDED', 'boot:7', { tapIntendedAt: at(2), anchorObservationId: null }))).toBe(true);
      expect(await s.repos.intents.get(T, i.id)).toMatchObject({ lastStep: 'TAP_INTENDED', tapIntendedAt: at(2) });
      expect((await s.repos.intents.inFlight(T)).map((x) => x.id)).toEqual([i.id]);
      expect(await s.repos.intents.countTapIntended(T, account.id, at(0))).toEqual({ count: 1, oldest: at(2) });
    });
    it('next queued: REPLY before PROBE, then oldest first; drop queued by account; tombstones', async () => {
      const s = subject();
      const { account } = await seedAccount(s);
      const probe = intentRow({ appAccountId: account.id, priority: 'PROBE', queuedAt: at(0) });
      const reply = intentRow({ appAccountId: account.id, queuedAt: at(5) });
      for (const x of [probe, reply]) await s.tx((h) => s.repos.intents.insert(h, x));
      expect((await s.repos.intents.nextQueued(T, [account.id]))?.id).toBe(reply.id);
      expect((await s.tx((h) => s.repos.intents.dropQueued(h, T, { appAccountId: account.id }, 'ACCOUNT_PAUSED', 'DEVICE_PAUSED', at(9)))).sort()).toEqual([probe.id, reply.id].sort());
      expect(await s.repos.intents.get(T, reply.id)).toMatchObject({ state: 'FAILED', outcomeCode: 'ACCOUNT_PAUSED', retriable: false, detail: 'DEVICE_PAUSED' });
      const turnId = rid();
      expect(await s.tx((h) => s.repos.intents.writeTombstone(h, { id: rid(), tenantId: T, turnId, correlationId: rid(), notAfter: at(1), queuedAt: at(1), at: at(1) }))).toBe('inserted');
      expect(await s.repos.intents.findByTurn(T, turnId)).toMatchObject({ tombstone: true, state: 'FAILED', outcomeCode: 'CANCELLED', retriable: false, appAccountId: null, text: '' });
    });
    it('a probe token is consumed once; the probe run\'s reply and canary bookkeeping; prune after 180 days', async () => {
      const s = subject();
      const { account } = await seedAccount(s);
      const run = rid();
      const ps = intentRow({ kind: 'PROBE_SEND', priority: 'PROBE', appAccountId: account.id, turnId: null, conversationId: null, author: null, probeRunId: run, probeDepth: 'transport', probeToken: `PRB:${run}.transport.0123456789abcdef`, state: 'SENT', settledAt: at(1) });
      const reply = intentRow({ appAccountId: account.id, probeRunId: run, priority: 'PROBE' });
      for (const x of [ps, reply]) await s.tx((h) => s.repos.intents.insert(h, x));
      expect((await s.tx((h) => s.repos.intents.consumeProbeToken(h, T, ps.probeToken ?? '', at(2))))?.id).toBe(ps.id);
      expect(await s.tx((h) => s.repos.intents.consumeProbeToken(h, T, ps.probeToken ?? '', at(3)))).toBeNull();
      expect((await s.repos.intents.findProbeSend(T, run))?.probeTokenConsumedAt).toEqual(at(2));
      expect((await s.repos.intents.findReplyByProbeRun(T, run))?.id).toBe(reply.id);
      expect((await s.repos.intents.uncountedProbeSends(T, at(10), 10)).map((x) => x.id)).toEqual([ps.id]);
      expect(await s.tx((h) => s.repos.intents.markCanaryCounted(h, T, ps.id, at(11)))).toBe(true);
      expect(await s.repos.intents.uncountedProbeSends(T, at(10), 10)).toEqual([]);
      expect(await s.repos.intents.pruneSettledBefore(T, at(2))).toBe(1);
      expect(await s.repos.intents.get(T, ps.id)).toBeNull();
    });
  });

  describe('JournalRepository', () => {
    it('appends, counts a step since a time, lists newest first with a cursor and by turn, prunes', async () => {
      const s = subject();
      const { device, account } = await seedAccount(s);
      const i = intentRow({ appAccountId: account.id });
      await s.tx((h) => s.repos.intents.insert(h, i));
      for (let k = 0; k < 3; k++) await s.repos.journal.append(null, journalRow(device.id, { seq: k + 1, step: 'RECOVERY_RUNG', code: 'WAKE_SCREEN', at: at(k * 1_000), intentId: k === 2 ? i.id : null }));
      expect(await s.repos.journal.countSince(T, device.id, 'RECOVERY_RUNG', 'WAKE_SCREEN', at(500))).toBe(2);
      const page1 = await s.repos.journal.list({ tenantId: T, deviceId: device.id, intentId: null, turnId: null, cursor: null, limit: 2 });
      expect(page1.rows.map((r) => r.seq)).toEqual([3, 2]);
      const page2 = await s.repos.journal.list({ tenantId: T, deviceId: device.id, intentId: null, turnId: null, cursor: page1.nextCursor, limit: 2 });
      expect([page2.rows.map((r) => r.seq), page2.nextCursor]).toEqual([[1], null]);
      expect((await s.repos.journal.list({ tenantId: T, deviceId: null, intentId: null, turnId: i.turnId, cursor: null, limit: 10 })).rows.map((r) => r.seq)).toEqual([3]);
      expect(await s.repos.journal.pruneBefore(T, at(1_500))).toBe(2);
    });
  });

  describe('EvidenceRepository', () => {
    it('oldest live first, by intent and thread, marks files deleted, deletes rows, prunes expired', async () => {
      const s = subject();
      const { device, account, thread } = await seedThread(s);
      const i = intentRow({ appAccountId: account.id });
      await s.tx((h) => s.repos.intents.insert(h, i));
      const e1 = evidenceRow(device.id, { capturedAt: at(1), intentId: i.id });
      const e2 = evidenceRow(device.id, { capturedAt: at(2), threadId: thread.id, expiresAt: at(10) });
      for (const e of [e2, e1]) await s.repos.evidence.insert(null, e);
      expect((await s.repos.evidence.oldestLive(T, 10)).map((e) => e.id)).toEqual([e1.id, e2.id]);
      expect((await s.repos.evidence.forIntents(T, [i.id])).map((e) => e.id)).toEqual([e1.id]);
      expect((await s.repos.evidence.forThreads(T, [thread.id])).map((e) => e.id)).toEqual([e2.id]);
      await s.repos.evidence.markDeleted(null, T, [e1.id], at(3));
      expect((await s.repos.evidence.oldestLive(T, 10)).map((e) => e.id)).toEqual([e2.id]);
      expect(await s.repos.evidence.pruneExpired(T, at(11))).toBe(1);
      expect(await s.tx((h) => s.repos.evidence.deleteRows(h, T, [e1.id]))).toBe(1);
    });
  });

  describe('ValidatedVersionRepository', () => {
    it('insert-or-get, counts canary turns, validates once', async () => {
      const s = subject();
      const v = versionRow({ versionName: '9.9.9' });
      const first = await s.tx((h) => s.repos.versions.ensureSeen(h, v));
      const again = await s.tx((h) => s.repos.versions.ensureSeen(h, { ...versionRow({ versionName: '9.9.9' }) }));
      expect(again.id).toBe(first.id);
      expect(await s.repos.versions.anyValidated(T, 'com.whatsapp.w4b', 'BUSINESS')).toBe(false);
      await s.tx((h) => s.repos.versions.countCanaryTurn(h, T, first.id, { success: true, wrongSend: false, at: at(1) }));
      await s.tx((h) => s.repos.versions.countCanaryTurn(h, T, first.id, { success: false, wrongSend: true, at: at(2) }));
      expect(await s.repos.versions.get(T, 'com.whatsapp.w4b', 'BUSINESS', '9.9.9')).toMatchObject({ canaryTurns: 2, canarySuccesses: 1, canaryWrongSends: 1, lastCountedTurnAt: at(2) });
      expect(await s.tx((h) => s.repos.versions.validate(h, T, first.id, { at: at(3), by: 'op', fixturesRef: null, note: null }))).toBe(true);
      expect(await s.tx((h) => s.repos.versions.validate(h, T, first.id, { at: at(4), by: 'op', fixturesRef: null, note: null }))).toBe(false);
      expect(await s.repos.versions.anyValidated(T, 'com.whatsapp.w4b', 'BUSINESS')).toBe(true);
    });

    it('keys a row by its side too: one package and version keeps a BUSINESS and a PROBE canary (D324)', async () => {
      const s = subject();
      const business = await s.tx((h) => s.repos.versions.ensureSeen(h, versionRow({ packageName: 'com.instagram.android', versionName: '7.7.7', side: 'BUSINESS', requiredTurns: 100 })));
      const probe = await s.tx((h) => s.repos.versions.ensureSeen(h, versionRow({ packageName: 'com.instagram.android', versionName: '7.7.7', side: 'PROBE', requiredTurns: 20 })));
      expect(probe.id).not.toBe(business.id);
      expect(await s.repos.versions.get(T, 'com.instagram.android', 'PROBE', '7.7.7')).toMatchObject({ id: probe.id, side: 'PROBE', requiredTurns: 20 });
      expect(await s.repos.versions.get(T, 'com.instagram.android', 'BUSINESS', '7.7.7')).toMatchObject({ id: business.id, side: 'BUSINESS', requiredTurns: 100 });
      expect(await s.tx((h) => s.repos.versions.validate(h, T, probe.id, { at: at(5), by: 'phone:canary', fixturesRef: null, note: null }))).toBe(true);
      expect(await s.repos.versions.anyValidated(T, 'com.instagram.android', 'PROBE')).toBe(true);
      expect(await s.repos.versions.anyValidated(T, 'com.instagram.android', 'BUSINESS')).toBe(false);
    });
  });
}
```

`v2/services/phone/test/contracts/phone-repositories.memory.spec.ts`:

```ts
// v2/services/phone/test/contracts/phone-repositories.memory.spec.ts — the suite against the fakes (unit lane).
import type { TxHandle } from '@jeeta/persistence';
import { describeRepositoryContract } from '@jeeta/test-kit';
import { memoryRepos } from '../support/memory-world';
import { phoneRepositoryCases, type PhoneRepoSubject } from './phone-repositories.contract';

describeRepositoryContract<PhoneRepoSubject>('phone repositories', {
  memory: () => Promise.resolve({ repos: memoryRepos(), tx: (fn) => fn({} as TxHandle) }),
}, phoneRepositoryCases);
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/contracts/phone-repositories.memory.spec.ts`
Expected: FAIL with `Cannot find module '../support/memory-world'`.

- [ ] **Step 3: Implement**

`v2/services/phone/test/fakes/in-memory-app-account.repository.fake.ts`:

```ts
// v2/services/phone/test/fakes/in-memory-app-account.repository.fake.ts — same semantics as PgAppAccountRepository.
import type { TxHandle } from '@jeeta/persistence';
import type { AppAccountMode, AppHaltReason, AppModeReason } from '@jeeta/contracts';
import type { AppAccountRecord, AppAccountRepository } from '../../src/application/ports/app-account.repository.port';

const copy = (r: AppAccountRecord): AppAccountRecord => ({ ...r, appAutomationTexts: [...r.appAutomationTexts] });

export class InMemoryAppAccountRepository implements AppAccountRepository {
  readonly rows: AppAccountRecord[] = [];
  private find(t: string, id: string): AppAccountRecord | undefined { return this.rows.find((r) => r.tenantId === t && r.id === id); }

  listLive(t: string): Promise<AppAccountRecord[]> { return this.list(t, { includeRemoved: false }); }
  list(t: string, opts: { includeRemoved: boolean }): Promise<AppAccountRecord[]> {
    return Promise.resolve(this.rows.filter((r) => r.tenantId === t && (opts.includeRemoved || r.removedAt === null))
      .sort((a, b) => a.registeredAt.getTime() - b.registeredAt.getTime() || (a.id < b.id ? -1 : 1)).map(copy));
  }
  get(t: string, id: string): Promise<AppAccountRecord | null> { const r = this.find(t, id); return Promise.resolve(r ? copy(r) : null); }
  findLiveByPackageUser(t: string, packageName: string, androidUserId: number): Promise<AppAccountRecord | null> {
    const r = this.rows.find((x) => x.tenantId === t && x.packageName === packageName && x.androidUserId === androidUserId && x.removedAt === null);
    return Promise.resolve(r ? copy(r) : null);
  }
  insert(_tx: TxHandle, a: AppAccountRecord): Promise<'inserted' | 'conflict'> {
    if (this.rows.some((r) => r.tenantId === a.tenantId && r.packageName === a.packageName && r.androidUserId === a.androidUserId && r.removedAt === null)) return Promise.resolve('conflict');
    this.rows.push(copy(a));
    return Promise.resolve('inserted');
  }
  markRemoved(_tx: TxHandle, t: string, id: string, at: Date): Promise<boolean> {
    const r = this.find(t, id);
    if (!r || r.removedAt !== null) return Promise.resolve(false);
    r.removedAt = at;
    return Promise.resolve(true);
  }
  setPair(_tx: TxHandle, t: string, businessId: string, probeId: string): Promise<void> {
    const b = this.find(t, businessId); const p = this.find(t, probeId);
    if (b) b.probeCounterpartId = probeId;
    if (p) p.probeCounterpartId = businessId;
    return Promise.resolve();
  }
  setMode(_tx: TxHandle, t: string, id: string, mode: AppAccountMode, reason: AppModeReason, at: Date): Promise<boolean> {
    const r = this.find(t, id);
    if (!r) return Promise.resolve(false);
    Object.assign(r, { mode, modeReason: reason, modeChangedAt: at });
    return Promise.resolve(true);
  }
  halt(_tx: TxHandle, t: string, id: string, h: { at: Date; reason: AppHaltReason; minUntil: Date; evidenceId: string | null }): Promise<boolean> {
    const r = this.find(t, id);
    if (!r || r.haltedAt !== null) return Promise.resolve(false);
    Object.assign(r, { haltedAt: h.at, haltReason: h.reason, haltMinUntil: h.minUntil, haltEvidenceId: h.evidenceId });
    return Promise.resolve(true);
  }
  liftHalt(_tx: TxHandle, t: string, id: string, at: Date): Promise<boolean> {
    const r = this.find(t, id);
    if (!r || r.haltedAt === null || r.haltMinUntil === null || r.haltMinUntil.getTime() > at.getTime()) return Promise.resolve(false);
    Object.assign(r, { haltedAt: null, haltReason: null, haltMinUntil: null, haltEvidenceId: null });
    return Promise.resolve(true);
  }
  recordAppState(_tx: TxHandle | null, t: string, id: string, s: Partial<AppAccountRecord>): Promise<void> {
    const r = this.find(t, id);
    if (r) Object.assign(r, s.appAutomationTexts ? { ...s, appAutomationTexts: [...s.appAutomationTexts] } : s);
    return Promise.resolve();
  }
}
```

`v2/services/phone/test/fakes/in-memory-thread.repository.fake.ts`:

```ts
// v2/services/phone/test/fakes/in-memory-thread.repository.fake.ts
import type { TxHandle } from '@jeeta/persistence';
import type { PhoneIdentityKind } from '@jeeta/contracts';
import type { ThreadRecord, ThreadRepository, ThreadWatermark } from '../../src/application/ports/thread.repository.port';
import { comparePos } from '../../src/domain/observations/text';

const copy = (r: ThreadRecord): ThreadRecord => ({ ...r, watermark: { ...r.watermark } });

export class InMemoryThreadRepository implements ThreadRepository {
  readonly rows: ThreadRecord[] = [];
  /** Postgres cascades a thread's observations (FK ON DELETE CASCADE); the memory world wires the same here. */
  constructor(private readonly onDelete: (threadId: string) => void = () => undefined) {}
  private find(t: string, id: string): ThreadRecord | undefined { return this.rows.find((r) => r.tenantId === t && r.id === id); }

  get(t: string, id: string): Promise<ThreadRecord | null> { const r = this.find(t, id); return Promise.resolve(r ? copy(r) : null); }
  findByKey(t: string, appAccountId: string, conversationKey: string): Promise<ThreadRecord | null> {
    const r = this.rows.find((x) => x.tenantId === t && x.appAccountId === appAccountId && x.conversationKey === conversationKey);
    return Promise.resolve(r ? copy(r) : null);
  }
  findByIdentity(t: string, appAccountId: string, kind: PhoneIdentityKind, value: string): Promise<ThreadRecord[]> {
    return Promise.resolve(this.rows.filter((x) => x.tenantId === t && x.appAccountId === appAccountId && x.identityKind === kind && x.identityValue === value).map(copy));
  }
  findByContact(t: string, contactId: string): Promise<ThreadRecord[]> {
    return Promise.resolve(this.rows.filter((x) => x.tenantId === t && x.contactId === contactId).map(copy));
  }
  listForAccount(t: string, appAccountId: string): Promise<ThreadRecord[]> {
    return Promise.resolve(this.rows.filter((x) => x.tenantId === t && x.appAccountId === appAccountId).map(copy));
  }
  listWeak(t: string, appAccountId: string, limit: number): Promise<ThreadRecord[]> {
    return Promise.resolve(this.rows.filter((x) => x.tenantId === t && x.appAccountId === appAccountId && x.identityKind === null && !x.isGroup).slice(0, limit).map(copy));
  }
  insert(_tx: TxHandle, row: ThreadRecord): Promise<'inserted' | 'exists'> {
    if (this.rows.some((x) => x.tenantId === row.tenantId && x.appAccountId === row.appAccountId && x.conversationKey === row.conversationKey)) return Promise.resolve('exists');
    this.rows.push(copy(row));
    return Promise.resolve('inserted');
  }
  advanceWatermark(_tx: TxHandle, t: string, id: string, w: ThreadWatermark): Promise<boolean> {
    const r = this.find(t, id);
    if (!r || w.day === null || w.minute === null || w.ordinal === null) return Promise.resolve(false);
    const cmp = comparePos({ day: w.day, minute: w.minute, ordinal: w.ordinal }, { day: r.watermark.day, minute: r.watermark.minute, ordinal: r.watermark.ordinal });
    if (r.watermark.day !== null && (cmp === null || cmp <= 0)) return Promise.resolve(false);
    r.watermark = { ...w };
    return Promise.resolve(true);
  }
  update(_tx: TxHandle, t: string, id: string, patch: Partial<ThreadRecord>): Promise<void> {
    const r = this.find(t, id);
    if (r) Object.assign(r, patch);
    return Promise.resolve();
  }
  resetFirstSync(_tx: TxHandle, t: string, appAccountId: string): Promise<number> {
    const hit = this.rows.filter((x) => x.tenantId === t && x.appAccountId === appAccountId && x.firstSyncedAt !== null);
    for (const r of hit) r.firstSyncedAt = null;
    return Promise.resolve(hit.length);
  }
  delete(_tx: TxHandle, t: string, id: string): Promise<void> {
    const i = this.rows.findIndex((x) => x.tenantId === t && x.id === id);
    if (i >= 0) { this.rows.splice(i, 1); this.onDelete(id); }
    return Promise.resolve();
  }
}
```

`v2/services/phone/test/fakes/in-memory-thread-tombstone.repository.fake.ts`:

```ts
// v2/services/phone/test/fakes/in-memory-thread-tombstone.repository.fake.ts
import type { TxHandle } from '@jeeta/persistence';
import type { ThreadTombstoneRecord, ThreadTombstoneRepository } from '../../src/application/ports/thread-tombstone.repository.port';
import { comparePos } from '../../src/domain/observations/text';

const later = (a: ThreadTombstoneRecord, b: ThreadTombstoneRecord): boolean =>
  (comparePos({ day: a.watermarkDay, minute: a.watermarkMinute, ordinal: a.watermarkOrdinal }, { day: b.watermarkDay, minute: b.watermarkMinute, ordinal: b.watermarkOrdinal }) ?? 0) > 0;

export class InMemoryThreadTombstoneRepository implements ThreadTombstoneRepository {
  readonly rows: ThreadTombstoneRecord[] = [];
  find(t: string, appAccountId: string, hmacs: ReadonlyArray<{ keyId: string; hex: string }>): Promise<ThreadTombstoneRecord | null> {
    const hits = this.rows.filter((r) => r.tenantId === t && r.appAccountId === appAccountId && hmacs.some((h) => h.keyId === r.keyId && h.hex === r.conversationKeyHmac));
    let best: ThreadTombstoneRecord | null = null;
    for (const h of hits) if (best === null || later(h, best)) best = h;
    return Promise.resolve(best ? { ...best } : null);
  }
  upsert(_tx: TxHandle, row: ThreadTombstoneRecord): Promise<void> {
    const cur = this.rows.find((r) => r.tenantId === row.tenantId && r.appAccountId === row.appAccountId && r.conversationKeyHmac === row.conversationKeyHmac && r.keyId === row.keyId);
    if (!cur) this.rows.push({ ...row });
    else if (later(row, cur)) Object.assign(cur, { watermarkDay: row.watermarkDay, watermarkMinute: row.watermarkMinute, watermarkOrdinal: row.watermarkOrdinal, erasureId: row.erasureId });
    return Promise.resolve();
  }
}
```

`v2/services/phone/test/fakes/in-memory-observed-message.repository.fake.ts`:

```ts
// v2/services/phone/test/fakes/in-memory-observed-message.repository.fake.ts
import type { TxHandle } from '@jeeta/persistence';
import type { ObservationState } from '@jeeta/contracts';
import type { ObservedMessageRecord, ObservedMessageRepository } from '../../src/application/ports/observed-message.repository.port';

const byCreated = (a: ObservedMessageRecord, b: ObservedMessageRecord): number =>
  a.createdAt.getTime() - b.createdAt.getTime() || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);

export class InMemoryObservedMessageRepository implements ObservedMessageRepository {
  readonly rows: ObservedMessageRecord[] = [];
  private find(t: string, id: string): ObservedMessageRecord | undefined { return this.rows.find((r) => r.tenantId === t && r.id === id); }
  private thread(t: string, threadId: string): ObservedMessageRecord[] { return this.rows.filter((r) => r.tenantId === t && r.threadId === threadId).sort(byCreated); }
  /** The memory world's cascade of a deleted thread. */
  removeThread(threadId: string): void { for (let i = this.rows.length - 1; i >= 0; i--) if (this.rows[i]?.threadId === threadId) this.rows.splice(i, 1); }

  afterAnchor(t: string, threadId: string, anchorObservationId: string | null, limit: number): Promise<ObservedMessageRecord[]> {
    const rows = this.thread(t, threadId);
    if (anchorObservationId === null) return Promise.resolve(rows.slice(Math.max(0, rows.length - limit)).map((r) => ({ ...r })));
    const anchor = rows.find((r) => r.id === anchorObservationId);
    const after = anchor ? rows.filter((r) => byCreated(r, anchor) > 0) : [];   // an unknown anchor: nothing (as in SQL)
    return Promise.resolve(after.slice(0, limit).map((r) => ({ ...r })));
  }
  lastMatched(t: string, threadId: string): Promise<ObservedMessageRecord | null> {
    const rows = this.thread(t, threadId).filter((r) => r.state !== 'EXPECTED');
    const last = rows[rows.length - 1];
    return Promise.resolve(last ? { ...last } : null);
  }
  get(t: string, id: string): Promise<ObservedMessageRecord | null> { const r = this.find(t, id); return Promise.resolve(r ? { ...r } : null); }
  findByMessageKey(t: string, appAccountId: string, messageKey: string): Promise<ObservedMessageRecord | null> {
    const r = this.rows.find((x) => x.tenantId === t && x.appAccountId === appAccountId && x.messageKey === messageKey);
    return Promise.resolve(r ? { ...r } : null);
  }
  insert(_tx: TxHandle, row: ObservedMessageRecord): Promise<void> {
    if (this.rows.some((r) => r.tenantId === row.tenantId && r.appAccountId === row.appAccountId && r.messageKey === row.messageKey)) {
      return Promise.reject(new Error('observed_messages_tenantId_appAccountId_messageKey_key'));
    }
    if (row.intentId !== null && this.rows.some((r) => r.tenantId === row.tenantId && r.intentId === row.intentId)) {
      return Promise.reject(new Error('observed_messages_one_expected'));
    }
    this.rows.push({ ...row });
    return Promise.resolve();
  }
  touch(_tx: TxHandle, t: string, id: string, patch: Partial<ObservedMessageRecord>): Promise<void> {
    const r = this.find(t, id);
    if (r) Object.assign(r, patch);
    return Promise.resolve();
  }
  transition(_tx: TxHandle, t: string, id: string, from: ReadonlyArray<ObservationState>, to: ObservationState, patch: Partial<ObservedMessageRecord>): Promise<boolean> {
    const r = this.find(t, id);
    if (!r || !from.includes(r.state)) return Promise.resolve(false);
    Object.assign(r, patch, { state: to });
    return Promise.resolve(true);
  }
  dueForRepublish(t: string, now: Date, limit: number): Promise<ObservedMessageRecord[]> {
    return Promise.resolve(this.rows.filter((r) => r.tenantId === t && r.state === 'FORWARDED' && r.nextRepublishAt !== null && r.nextRepublishAt.getTime() <= now.getTime())
      .sort((a, b) => (a.nextRepublishAt?.getTime() ?? 0) - (b.nextRepublishAt?.getTime() ?? 0)).slice(0, limit).map((r) => ({ ...r })));
  }
  recordRepublish(_tx: TxHandle, t: string, id: string, attempts: number, next: Date | null): Promise<void> {
    const r = this.find(t, id);
    if (r) Object.assign(r, { forwardAttempts: attempts, nextRepublishAt: next });
    return Promise.resolve();
  }
  forwardStats(t: string, now: Date): Promise<{ pending: number; oldestAgeMs: number | null; failed: number }> {
    const pending = this.rows.filter((r) => r.tenantId === t && r.state === 'FORWARDED');
    const oldest = pending.reduce<number | null>((m, r) => (r.forwardedAt === null ? m : m === null ? r.forwardedAt.getTime() : Math.min(m, r.forwardedAt.getTime())), null);
    return Promise.resolve({ pending: pending.length, oldestAgeMs: oldest === null ? null : now.getTime() - oldest, failed: this.rows.filter((r) => r.tenantId === t && r.state === 'FORWARD_FAILED').length });
  }
  probeSideReplies(t: string, probeAppAccountId: string, since: Date, limit: number): Promise<ObservedMessageRecord[]> {
    return Promise.resolve(this.rows.filter((r) => r.tenantId === t && r.appAccountId === probeAppAccountId && r.direction === 'INBOUND' && r.createdAt.getTime() >= since.getTime())
      .sort(byCreated).slice(0, limit).map((r) => ({ ...r })));
  }
  findByProbeRun(t: string, probeRunId: string): Promise<ObservedMessageRecord[]> {
    return Promise.resolve(this.rows.filter((r) => r.tenantId === t && r.probeRunId === probeRunId).sort(byCreated).map((r) => ({ ...r })));
  }
  deleteForThreads(_tx: TxHandle, t: string, threadIds: ReadonlyArray<string>): Promise<number> {
    const before = this.rows.length;
    for (let i = this.rows.length - 1; i >= 0; i--) { const r = this.rows[i]; if (r && r.tenantId === t && threadIds.includes(r.threadId)) this.rows.splice(i, 1); }
    return Promise.resolve(before - this.rows.length);
  }
  echoPendingBefore(t: string, before: Date, limit: number): Promise<ObservedMessageRecord[]> {
    return Promise.resolve(this.rows.filter((r) => r.tenantId === t && r.state === 'ECHO_PENDING' && r.createdAt.getTime() < before.getTime()).sort(byCreated).slice(0, limit).map((r) => ({ ...r })));
  }
  newestInbound(t: string, threadId: string): Promise<ObservedMessageRecord | null> {
    const rows = this.thread(t, threadId).filter((r) => r.direction === 'INBOUND');
    const last = rows[rows.length - 1];
    return Promise.resolve(last ? { ...last } : null);
  }
}
```

`v2/services/phone/test/fakes/in-memory-intent.repository.fake.ts`:

```ts
// v2/services/phone/test/fakes/in-memory-intent.repository.fake.ts
import type { TxHandle } from '@jeeta/persistence';
import { isRetriableSendFailure, type IntentState, type JournalStep, type SendFailureCode } from '@jeeta/contracts';
import type { IntentRecord, IntentRepository } from '../../src/application/ports/intent.repository.port';

const SETTLED: readonly IntentState[] = ['SENT', 'UNCONFIRMED', 'FAILED'];

export class InMemoryIntentRepository implements IntentRepository {
  readonly rows: IntentRecord[] = [];
  readonly canaryCounted = new Set<string>();
  /** Postgres joins app_accounts for dropQueued({deviceId}); the memory world gives the same mapping. */
  constructor(private readonly deviceOf: (appAccountId: string) => string | null = () => null) {}
  private find(t: string, id: string): IntentRecord | undefined { return this.rows.find((r) => r.tenantId === t && r.id === id); }
  private out(r: IntentRecord | undefined): IntentRecord | null { return r ? { ...r } : null; }

  insert(_tx: TxHandle, row: IntentRecord): Promise<'inserted' | 'exists'> {
    if (row.turnId !== null && this.rows.some((r) => r.tenantId === row.tenantId && r.turnId === row.turnId)) return Promise.resolve('exists');
    if (row.kind === 'PROBE_SEND' && this.rows.some((r) => r.tenantId === row.tenantId && r.kind === 'PROBE_SEND' && r.probeRunId === row.probeRunId)) return Promise.resolve('exists');
    this.rows.push({ ...row });
    return Promise.resolve('inserted');
  }
  get(t: string, id: string): Promise<IntentRecord | null> { return Promise.resolve(this.out(this.find(t, id))); }
  findByTurn(t: string, turnId: string): Promise<IntentRecord | null> { return Promise.resolve(this.out(this.rows.find((r) => r.tenantId === t && r.turnId === turnId))); }
  findProbeSend(t: string, probeRunId: string): Promise<IntentRecord | null> {
    return Promise.resolve(this.out(this.rows.find((r) => r.tenantId === t && r.kind === 'PROBE_SEND' && r.probeRunId === probeRunId)));
  }
  requeueForAttempt(_tx: TxHandle, t: string, id: string, attemptNo: number, notAfter: Date, at: Date): Promise<boolean> {
    const r = this.find(t, id);
    if (!r || r.state !== 'FAILED' || r.retriable !== true || r.tombstone || attemptNo <= r.attemptNo) return Promise.resolve(false);
    Object.assign(r, {
      state: 'QUEUED', attemptNo, notAfter, queuedAt: at, outcomeCode: null, retriable: null, retryAfterMs: null, detail: null, settledAt: null,
      lastStep: null, leaseToken: null, startedAt: null, anchorObservationId: null, verifyingSince: null, tappedAt: null,
    });
    return Promise.resolve(true);
  }
  nextQueued(t: string, appAccountIds: ReadonlyArray<string>): Promise<IntentRecord | null> {
    const q = this.rows.filter((r) => r.tenantId === t && r.state === 'QUEUED' && r.appAccountId !== null && appAccountIds.includes(r.appAccountId))
      .sort((a, b) => (a.priority === b.priority ? 0 : a.priority === 'REPLY' ? -1 : 1) || a.queuedAt.getTime() - b.queuedAt.getTime() || (a.id < b.id ? -1 : 1));
    return Promise.resolve(this.out(q[0]));
  }
  transition(_tx: TxHandle, t: string, id: string, from: ReadonlyArray<IntentState>, to: IntentState, patch: Partial<IntentRecord>): Promise<boolean> {
    const r = this.find(t, id);
    if (!r || !from.includes(r.state)) return Promise.resolve(false);
    Object.assign(r, patch, { state: to });
    return Promise.resolve(true);
  }
  recordStep(_tx: TxHandle, t: string, id: string, step: JournalStep, leaseToken: string, patch: { anchorObservationId?: string | null; tapIntendedAt?: Date } = {}): Promise<boolean> {
    const r = this.find(t, id);
    if (!r || r.leaseToken !== leaseToken) return Promise.resolve(false);
    r.lastStep = step;
    if ('anchorObservationId' in patch) r.anchorObservationId = patch.anchorObservationId ?? null;
    if (patch.tapIntendedAt) r.tapIntendedAt = patch.tapIntendedAt;
    return Promise.resolve(true);
  }
  writeTombstone(_tx: TxHandle, row: Pick<IntentRecord, 'id' | 'tenantId' | 'turnId' | 'correlationId' | 'notAfter' | 'queuedAt'> & { at: Date }): Promise<'inserted' | 'exists'> {
    if (this.rows.some((r) => r.tenantId === row.tenantId && r.turnId === row.turnId)) return Promise.resolve('exists');
    this.rows.push({
      id: row.id, tenantId: row.tenantId, kind: 'REPLY', priority: 'REPLY', appAccountId: null, threadId: null, conversationId: null,
      turnId: row.turnId, attemptNo: 1, probeRunId: null, probeDepth: null, probeToken: null, probeTokenConsumedAt: null, author: null,
      recipientKind: null, recipientValue: null, replyToMessageKey: null, text: '', state: 'FAILED', outcomeCode: 'CANCELLED', retriable: false,
      retryAfterMs: null, detail: null, tombstone: true, lastStep: null, leaseToken: null, anchorObservationId: null, appVersionName: null,
      notAfter: row.notAfter, queuedAt: row.queuedAt, startedAt: null, tapIntendedAt: null, tappedAt: null, verifyingSince: null,
      settledAt: row.at, cancelledAt: row.at, correlationId: row.correlationId,
    });
    return Promise.resolve('inserted');
  }
  dropQueued(_tx: TxHandle, t: string, where: { deviceId?: string; appAccountId?: string }, code: SendFailureCode, detail: string | null, at: Date): Promise<string[]> {
    const hit = this.rows.filter((r) => r.tenantId === t && r.state === 'QUEUED' && r.appAccountId !== null
      && (where.appAccountId === undefined || r.appAccountId === where.appAccountId)
      && (where.deviceId === undefined || this.deviceOf(r.appAccountId) === where.deviceId));
    for (const r of hit) Object.assign(r, { state: 'FAILED', outcomeCode: code, retriable: isRetriableSendFailure(code), retryAfterMs: null, detail, settledAt: at, cancelledAt: at });
    return Promise.resolve(hit.map((r) => r.id));
  }
  inFlight(t: string): Promise<IntentRecord[]> {
    return Promise.resolve(this.rows.filter((r) => r.tenantId === t && (r.state === 'RUNNING' || r.state === 'VERIFYING')).map((r) => ({ ...r })));
  }
  countTapIntended(t: string, appAccountId: string, since: Date): Promise<{ count: number; oldest: Date | null }> {
    const hit = this.rows.filter((r) => r.tenantId === t && r.appAccountId === appAccountId && r.tapIntendedAt !== null && r.tapIntendedAt.getTime() >= since.getTime());
    const oldest = hit.reduce<Date | null>((m, r) => (r.tapIntendedAt && (m === null || r.tapIntendedAt < m) ? r.tapIntendedAt : m), null);
    return Promise.resolve({ count: hit.length, oldest });
  }
  stats(t: string, now: Date): Promise<{ queued: number; oldestQueuedAgeMs: number | null; unconfirmed24h: number; sendsLastHour: number }> {
    const mine = this.rows.filter((r) => r.tenantId === t);
    const queued = mine.filter((r) => r.state === 'QUEUED');
    const oldest = queued.reduce<number | null>((m, r) => (m === null ? r.queuedAt.getTime() : Math.min(m, r.queuedAt.getTime())), null);
    return Promise.resolve({
      queued: queued.length, oldestQueuedAgeMs: oldest === null ? null : now.getTime() - oldest,
      unconfirmed24h: mine.filter((r) => r.state === 'UNCONFIRMED' && r.settledAt !== null && now.getTime() - r.settledAt.getTime() <= 86_400_000).length,
      sendsLastHour: mine.filter((r) => r.tapIntendedAt !== null && now.getTime() - r.tapIntendedAt.getTime() <= 3_600_000).length,
    });
  }
  consumeProbeToken(_tx: TxHandle, t: string, token: string, at: Date): Promise<IntentRecord | null> {
    const r = this.rows.find((x) => x.tenantId === t && x.kind === 'PROBE_SEND' && x.probeToken === token && x.probeTokenConsumedAt === null);
    if (!r) return Promise.resolve(null);
    r.probeTokenConsumedAt = at;
    return Promise.resolve({ ...r });
  }
  deleteForErasure(_tx: TxHandle, t: string, where: { threadIds: ReadonlyArray<string>; conversationIds: ReadonlyArray<string> }): Promise<string[]> {
    const hit = this.rows.filter((r) => r.tenantId === t && ((r.threadId !== null && where.threadIds.includes(r.threadId)) || (r.conversationId !== null && where.conversationIds.includes(r.conversationId))));
    for (const h of hit) this.rows.splice(this.rows.indexOf(h), 1);
    return Promise.resolve(hit.map((r) => r.id));
  }
  findReplyByProbeRun(t: string, probeRunId: string): Promise<IntentRecord | null> {
    return Promise.resolve(this.out(this.rows.find((r) => r.tenantId === t && r.kind === 'REPLY' && r.probeRunId === probeRunId)));
  }
  uncountedProbeSends(t: string, settledBefore: Date, limit: number): Promise<IntentRecord[]> {
    return Promise.resolve(this.rows.filter((r) => r.tenantId === t && r.kind === 'PROBE_SEND' && r.settledAt !== null && r.settledAt.getTime() < settledBefore.getTime() && !this.canaryCounted.has(r.id))
      .sort((a, b) => (a.settledAt?.getTime() ?? 0) - (b.settledAt?.getTime() ?? 0)).slice(0, limit).map((r) => ({ ...r })));
  }
  markCanaryCounted(_tx: TxHandle, t: string, id: string): Promise<boolean> {
    if (!this.find(t, id) || this.canaryCounted.has(id)) return Promise.resolve(false);
    this.canaryCounted.add(id);
    return Promise.resolve(true);
  }
  pruneSettledBefore(t: string, before: Date): Promise<number> {
    const hit = this.rows.filter((r) => r.tenantId === t && SETTLED.includes(r.state) && r.settledAt !== null && r.settledAt.getTime() < before.getTime());
    for (const h of hit) this.rows.splice(this.rows.indexOf(h), 1);
    return Promise.resolve(hit.length);
  }
}
```

`v2/services/phone/test/fakes/in-memory-journal.repository.fake.ts`:

```ts
// v2/services/phone/test/fakes/in-memory-journal.repository.fake.ts
import type { TxHandle } from '@jeeta/persistence';
import type { JournalStep } from '@jeeta/contracts';
import type { JournalEntryRecord, JournalRepository } from '../../src/application/ports/journal.repository.port';

const newestFirst = (a: JournalEntryRecord, b: JournalEntryRecord): number => b.at.getTime() - a.at.getTime() || (a.id < b.id ? 1 : -1);
const cursorOf = (r: JournalEntryRecord): string => `${r.at.toISOString()}|${r.id}`;

export class InMemoryJournalRepository implements JournalRepository {
  readonly rows: JournalEntryRecord[] = [];
  /** Postgres joins intents for the turnId filter; the memory world gives the intent ids of a turn. */
  constructor(private readonly intentsOfTurn: (tenantId: string, turnId: string) => string[] = () => []) {}

  append(_tx: TxHandle | null, e: JournalEntryRecord): Promise<void> { this.rows.push({ ...e }); return Promise.resolve(); }
  countSince(t: string, deviceId: string, step: JournalStep, code: string | null, since: Date): Promise<number> {
    return Promise.resolve(this.rows.filter((r) => r.tenantId === t && r.deviceId === deviceId && r.step === step && (code === null || r.code === code) && r.at.getTime() >= since.getTime()).length);
  }
  list(q: { tenantId: string; deviceId: string | null; intentId: string | null; turnId: string | null; cursor: string | null; limit: number }): Promise<{ rows: JournalEntryRecord[]; nextCursor: string | null }> {
    const ofTurn = q.turnId === null ? null : this.intentsOfTurn(q.tenantId, q.turnId);
    let rows = this.rows.filter((r) => r.tenantId === q.tenantId && (q.deviceId === null || r.deviceId === q.deviceId)
      && (q.intentId === null || r.intentId === q.intentId) && (ofTurn === null || (r.intentId !== null && ofTurn.includes(r.intentId)))).sort(newestFirst);
    if (q.cursor !== null) { const [iso, id] = q.cursor.split('|'); const cAt = Date.parse(iso ?? ''); rows = rows.filter((r) => r.at.getTime() < cAt || (r.at.getTime() === cAt && r.id < (id ?? ''))); }
    const page = rows.slice(0, q.limit).map((r) => ({ ...r }));
    const last = page[page.length - 1];
    return Promise.resolve({ rows: page, nextCursor: rows.length > q.limit && last ? cursorOf(last) : null });
  }
  pruneBefore(t: string, before: Date): Promise<number> {
    const n = this.rows.length;
    for (let i = this.rows.length - 1; i >= 0; i--) { const r = this.rows[i]; if (r && r.tenantId === t && r.at.getTime() < before.getTime()) this.rows.splice(i, 1); }
    return Promise.resolve(n - this.rows.length);
  }
}
```

`v2/services/phone/test/fakes/in-memory-evidence.fake.ts`:

```ts
// v2/services/phone/test/fakes/in-memory-evidence.fake.ts — evidence rows and a file store in memory.
import { createHash } from 'node:crypto';
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { TxHandle } from '@jeeta/persistence';
import type { AppError, EvidenceKind } from '@jeeta/contracts';
import type { EvidenceRecord, EvidenceRepository } from '../../src/application/ports/evidence.repository.port';
import type { EvidenceStore } from '../../src/application/ports/evidence-store.port';

export class InMemoryEvidenceRepository implements EvidenceRepository {
  readonly rows: EvidenceRecord[] = [];
  insert(_tx: TxHandle | null, e: EvidenceRecord): Promise<void> { this.rows.push({ ...e }); return Promise.resolve(); }
  get(t: string, id: string): Promise<EvidenceRecord | null> { const r = this.rows.find((x) => x.tenantId === t && x.id === id); return Promise.resolve(r ? { ...r } : null); }
  oldestLive(t: string, limit: number): Promise<EvidenceRecord[]> {
    return Promise.resolve(this.rows.filter((r) => r.tenantId === t && r.deletedAt === null).sort((a, b) => a.capturedAt.getTime() - b.capturedAt.getTime()).slice(0, limit).map((r) => ({ ...r })));
  }
  markDeleted(_tx: TxHandle | null, t: string, ids: ReadonlyArray<string>, at: Date): Promise<void> {
    for (const r of this.rows) if (r.tenantId === t && ids.includes(r.id)) r.deletedAt = at;
    return Promise.resolve();
  }
  forIntents(t: string, intentIds: ReadonlyArray<string>): Promise<EvidenceRecord[]> {
    return Promise.resolve(this.rows.filter((r) => r.tenantId === t && r.intentId !== null && intentIds.includes(r.intentId)).map((r) => ({ ...r })));
  }
  forThreads(t: string, threadIds: ReadonlyArray<string>): Promise<EvidenceRecord[]> {
    return Promise.resolve(this.rows.filter((r) => r.tenantId === t && r.threadId !== null && threadIds.includes(r.threadId)).map((r) => ({ ...r })));
  }
  deleteRows(_tx: TxHandle, t: string, ids: ReadonlyArray<string>): Promise<number> {
    const n = this.rows.length;
    for (let i = this.rows.length - 1; i >= 0; i--) { const r = this.rows[i]; if (r && r.tenantId === t && ids.includes(r.id)) this.rows.splice(i, 1); }
    return Promise.resolve(n - this.rows.length);
  }
  pruneExpired(t: string, before: Date): Promise<number> {
    const n = this.rows.length;
    for (let i = this.rows.length - 1; i >= 0; i--) { const r = this.rows[i]; if (r && r.tenantId === t && r.expiresAt.getTime() < before.getTime()) this.rows.splice(i, 1); }
    return Promise.resolve(n - this.rows.length);
  }
}

export class InMemoryEvidenceStore implements EvidenceStore {
  readonly files = new Map<string, Uint8Array>();
  diskUsedPct = 10;
  failNextSave = false;
  save(f: { id: string; kind: EvidenceKind; bytes: Uint8Array; capturedAt: Date; crop: { x: number; y: number; w: number; h: number } | null }):
    Promise<Result<{ path: string; sha256: string; bytes: number; width: number | null; height: number | null }, AppError>> {
    if (this.failNextSave) { this.failNextSave = false; return Promise.resolve(err(domainError('COMMON_INTERNAL', 'disk write failed', { retriable: true }))); }
    const d = f.capturedAt.toISOString();
    const path = `${d.slice(0, 4)}/${d.slice(5, 7)}/${d.slice(8, 10)}/${f.id}.${f.kind === 'SCREENSHOT' ? 'png' : 'xml'}`;
    this.files.set(path, f.bytes);
    return Promise.resolve(ok({ path, sha256: createHash('sha256').update(f.bytes).digest('hex'), bytes: f.bytes.byteLength, width: null, height: null }));
  }
  readScaled(path: string, maxBytes: number): Promise<Result<{ mime: 'image/jpeg' | 'image/png'; bytes: Uint8Array }, AppError>> {
    const b = this.files.get(path);
    if (!b) return Promise.resolve(err(domainError('PHONE_EVIDENCE_EXPIRED', 'file gone')));
    return this.scale(b, maxBytes);
  }
  scale(png: Uint8Array, maxBytes: number): Promise<Result<{ mime: 'image/jpeg' | 'image/png'; bytes: Uint8Array }, AppError>> {
    return Promise.resolve(ok({ mime: 'image/png', bytes: png.subarray(0, Math.min(png.byteLength, maxBytes)) }));
  }
  remove(path: string): Promise<void> { this.files.delete(path); return Promise.resolve(); }
  usage(): Promise<{ bytes: number; diskUsedPct: number }> {
    let bytes = 0;
    for (const b of this.files.values()) bytes += b.byteLength;
    return Promise.resolve({ bytes, diskUsedPct: this.diskUsedPct });
  }
}
```

`v2/services/phone/test/fakes/in-memory-validated-version.repository.fake.ts`:

```ts
// v2/services/phone/test/fakes/in-memory-validated-version.repository.fake.ts
import type { TxHandle } from '@jeeta/persistence';
import type { ValidatedVersionRecord, ValidatedVersionRepository } from '../../src/application/ports/validated-version.repository.port';

export class InMemoryValidatedVersionRepository implements ValidatedVersionRepository {
  readonly rows: ValidatedVersionRecord[] = [];
  // keyed (tenantId, packageName, side, versionName), like the table's unique index (D324)
  get(t: string, packageName: string, side: 'BUSINESS' | 'PROBE', versionName: string): Promise<ValidatedVersionRecord | null> {
    const r = this.rows.find((x) => x.tenantId === t && x.packageName === packageName && x.side === side && x.versionName === versionName);
    return Promise.resolve(r ? { ...r } : null);
  }
  anyValidated(t: string, packageName: string, side: 'BUSINESS' | 'PROBE'): Promise<boolean> {
    return Promise.resolve(this.rows.some((x) => x.tenantId === t && x.packageName === packageName && x.side === side && x.validatedAt !== null));
  }
  ensureSeen(_tx: TxHandle, row: ValidatedVersionRecord): Promise<ValidatedVersionRecord> {
    const cur = this.rows.find((x) => x.tenantId === row.tenantId && x.packageName === row.packageName && x.side === row.side && x.versionName === row.versionName);
    if (cur) return Promise.resolve({ ...cur });
    this.rows.push({ ...row });
    return Promise.resolve({ ...row });
  }
  countCanaryTurn(_tx: TxHandle, t: string, id: string, turn: { success: boolean; wrongSend: boolean; at: Date }): Promise<void> {
    const r = this.rows.find((x) => x.tenantId === t && x.id === id);
    if (r) Object.assign(r, { canaryTurns: r.canaryTurns + 1, canarySuccesses: r.canarySuccesses + (turn.success ? 1 : 0), canaryWrongSends: r.canaryWrongSends + (turn.wrongSend ? 1 : 0), lastCountedTurnAt: turn.at });
    return Promise.resolve();
  }
  validate(_tx: TxHandle, t: string, id: string, v: { at: Date; by: string; fixturesRef: string | null; note: string | null }): Promise<boolean> {
    const r = this.rows.find((x) => x.tenantId === t && x.id === id);
    if (!r || r.validatedAt !== null) return Promise.resolve(false);
    Object.assign(r, { validatedAt: v.at, validatedBy: v.by, fixturesRef: v.fixturesRef, note: v.note });
    return Promise.resolve(true);
  }
}
```

`v2/services/phone/test/support/memory-world.ts`:

```ts
// v2/services/phone/test/support/memory-world.ts — every port of the phone in memory, wired like the database.
import { FakeClock, SequenceIdGenerator } from '@jeeta/kernel';
import { InMemoryAuditLog, InMemoryJobQueue, InMemoryUnitOfWork, RecordingEventSink } from '@jeeta/persistence';
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import type { AppAccountRepository } from '../../src/application/ports/app-account.repository.port';
import { InMemoryAppAccountRepository } from '../fakes/in-memory-app-account.repository.fake';
import { InMemoryDeviceRepository } from '../fakes/in-memory-device.repository.fake';
import { InMemoryEvidenceRepository, InMemoryEvidenceStore } from '../fakes/in-memory-evidence.fake';
import { InMemoryIntentRepository } from '../fakes/in-memory-intent.repository.fake';
import { InMemoryJournalRepository } from '../fakes/in-memory-journal.repository.fake';
import { InMemoryObservedMessageRepository } from '../fakes/in-memory-observed-message.repository.fake';
import { InMemoryThreadRepository } from '../fakes/in-memory-thread.repository.fake';
import { InMemoryThreadTombstoneRepository } from '../fakes/in-memory-thread-tombstone.repository.fake';
import { InMemoryValidatedVersionRepository } from '../fakes/in-memory-validated-version.repository.fake';

export interface PhoneRepos {
  devices: InMemoryDeviceRepository | import('../../src/application/ports/device.repository.port').DeviceRepository;
  accounts: AppAccountRepository;
  threads: import('../../src/application/ports/thread.repository.port').ThreadRepository;
  tombstones: import('../../src/application/ports/thread-tombstone.repository.port').ThreadTombstoneRepository;
  observations: import('../../src/application/ports/observed-message.repository.port').ObservedMessageRepository;
  intents: import('../../src/application/ports/intent.repository.port').IntentRepository;
  journal: import('../../src/application/ports/journal.repository.port').JournalRepository;
  evidence: import('../../src/application/ports/evidence.repository.port').EvidenceRepository;
  versions: import('../../src/application/ports/validated-version.repository.port').ValidatedVersionRepository;
}

export interface MemoryRepos extends PhoneRepos {
  devices: InMemoryDeviceRepository; accounts: InMemoryAppAccountRepository; threads: InMemoryThreadRepository;
  tombstones: InMemoryThreadTombstoneRepository; observations: InMemoryObservedMessageRepository; intents: InMemoryIntentRepository;
  journal: InMemoryJournalRepository; evidence: InMemoryEvidenceRepository; versions: InMemoryValidatedVersionRepository;
}

export function memoryRepos(): MemoryRepos {
  const devices = new InMemoryDeviceRepository();
  const accounts = new InMemoryAppAccountRepository();
  const observations = new InMemoryObservedMessageRepository();
  const threads = new InMemoryThreadRepository((threadId) => observations.removeThread(threadId));
  const intents = new InMemoryIntentRepository((appAccountId) => accounts.rows.find((a) => a.id === appAccountId)?.deviceId ?? null);
  const journal = new InMemoryJournalRepository((t, turnId) => intents.rows.filter((i) => i.tenantId === t && i.turnId === turnId).map((i) => i.id));
  return {
    devices, accounts, threads, observations, intents, journal, tombstones: new InMemoryThreadTombstoneRepository(),
    evidence: new InMemoryEvidenceRepository(), versions: new InMemoryValidatedVersionRepository(),
  };
}

export interface MemoryWorld extends MemoryRepos {
  clock: FakeClock; ids: SequenceIdGenerator; uow: InMemoryUnitOfWork; events: RecordingEventSink; audit: InMemoryAuditLog;
  jobs: InMemoryJobQueue; evidenceStore: InMemoryEvidenceStore; tenantId: string;
}

export function memoryWorld(startIso = '2026-10-02T10:00:00.000Z'): MemoryWorld {
  const clock = new FakeClock(startIso);
  const ids = new SequenceIdGenerator(clock);
  return {
    ...memoryRepos(), clock, ids, uow: new InMemoryUnitOfWork({ clock }), events: new RecordingEventSink(), audit: new InMemoryAuditLog(),
    jobs: new InMemoryJobQueue({ ids }), evidenceStore: new InMemoryEvidenceStore(), tenantId: DEFAULT_TENANT_ID,
  };
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/contracts/phone-repositories.memory.spec.ts && pnpm exec tsc -b services/phone`
Expected: `Tests: 18 passed, 18 total` (the `ValidatedVersionRepository` suite has two cases: the canary counts and the side key of D324); `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/test/fakes v2/services/phone/test/support/memory-world.ts v2/services/phone/test/support/rows.ts \
  v2/services/phone/test/contracts/phone-repositories.contract.ts v2/services/phone/test/contracts/phone-repositories.memory.spec.ts \
  && git commit -m "test(v2-phone): add the in-memory fakes and one contract suite per messaging repository port"
```

### Task 12: Postgres repositories and the Postgres run of the suite

**Files:**
- Create (under `v2/services/phone/src/adapters/outbound/persistence/`): `sql.ts`, `app-account.repository.pg.ts`, `thread.repository.pg.ts`, `thread-tombstone.repository.pg.ts`, `observed-message.repository.pg.ts`, `intent.repository.pg.ts`, `journal.repository.pg.ts`, `evidence.repository.pg.ts`, `validated-version.repository.pg.ts`
- Test: `v2/services/phone/test/contracts/phone-repositories.pg.contract.spec.ts`

**Interfaces:**
- Consumes: `txOf`, `SqlClient`, `PrismaUnitOfWork`, `PgConsumedEvents`, `PgProcessedCommands` from `@jeeta/persistence-pg` (plan 01b, contracts §3.4); `createPrismaClient(connectionString: string, opts: { max: number; schema?: string }): PrismaClient` (plan 05 Task 2, contracts §9.2, D82); `PgDeviceRepository` (plan 05 Task 11); `createTestSchema`, `startPostgres`, `requireDocker`, `describeRepositoryContract` from `@jeeta/test-kit`; the ports (Task 10); `phoneRepositoryCases` (Task 11).
- Produces: `class PgAppAccountRepository`, `PgThreadRepository`, `PgThreadTombstoneRepository`, `PgObservedMessageRepository`, `PgIntentRepository`, `PgJournalRepository`, `PgEvidenceRepository`, `PgValidatedVersionRepository` — each `constructor(db: SqlClient)` and `implements` its port; `q(db: SqlClient, tx: TxHandle | null): SqlClient`, `setClause(patch: Record<string, unknown>, allowed: readonly string[], firstParam: number): { sql: string; values: unknown[] }` (in `sql.ts`).

Raw SQL through the service's Prisma client, exactly as plan 05's `PgDeviceRepository`: every statement carries
`"tenantId"` (spec §13.2 rule 6), columns are the quoted camelCase names of contracts §6.5(b), `@updatedAt` columns are
set explicitly (Prisma does not set them for raw SQL), a parameter that may be `NULL` is cast (`$4::text`) so PostgreSQL
can type it. The unique keys and the partial indexes of the baseline do the work the fakes do in memory: `ON CONFLICT
DO NOTHING` returns 0 rows for the second live account of a `(package, user)` pair (`app_accounts_one_live`) and for a
second intent of a turn; the watermark moves only forward by a row comparison on the zero-padded `'YYYY-MM-DD'`,
`'HH:MM'` and the ordinal; the step record is fenced by `"leaseToken"`; a probe token is consumed by one
`UPDATE … WHERE "probeTokenConsumedAt" IS NULL RETURNING`. Evidence rows reference intents with `ON DELETE RESTRICT`,
so the 180-day intent prune skips an intent that still has evidence rows (they expire after 30 days).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/contracts/phone-repositories.pg.contract.spec.ts`:

```ts
// v2/services/phone/test/contracts/phone-repositories.pg.contract.spec.ts — the Task 11 suite against Postgres.
import { join } from 'node:path';
import { SystemClock } from '@jeeta/kernel';
import { PgConsumedEvents, PgProcessedCommands, PrismaUnitOfWork } from '@jeeta/persistence-pg';
import { createTestSchema, describeRepositoryContract, requireDocker, startPostgres, type PgContainer, type TestSchema } from '@jeeta/test-kit';
import { createPrismaClient } from '../../src/adapters/outbound/persistence/prisma-client';
import { PgAppAccountRepository } from '../../src/adapters/outbound/persistence/app-account.repository.pg';
import { PgDeviceRepository } from '../../src/adapters/outbound/persistence/device.repository.pg';
import { PgEvidenceRepository } from '../../src/adapters/outbound/persistence/evidence.repository.pg';
import { PgIntentRepository } from '../../src/adapters/outbound/persistence/intent.repository.pg';
import { PgJournalRepository } from '../../src/adapters/outbound/persistence/journal.repository.pg';
import { PgObservedMessageRepository } from '../../src/adapters/outbound/persistence/observed-message.repository.pg';
import { PgThreadRepository } from '../../src/adapters/outbound/persistence/thread.repository.pg';
import { PgThreadTombstoneRepository } from '../../src/adapters/outbound/persistence/thread-tombstone.repository.pg';
import { PgValidatedVersionRepository } from '../../src/adapters/outbound/persistence/validated-version.repository.pg';
import { memoryRepos } from '../support/memory-world';
import { phoneRepositoryCases, type PhoneRepoSubject } from './phone-repositories.contract';
import type { TxHandle } from '@jeeta/persistence';

let pg: PgContainer;
const schemas: TestSchema[] = [];
beforeAll(async () => {
  await requireDocker();
  pg = await startPostgres();
}, 120_000);
afterAll(async () => {
  for (const s of schemas) await s.drop();
  await pg?.stop();
});

describeRepositoryContract<PhoneRepoSubject>('phone repositories', {
  memory: () => Promise.resolve({ repos: memoryRepos(), tx: (fn) => fn({} as TxHandle) }),
  // one fresh schema per case: the suite's unique keys (one live account per package and user) must not collide
  postgres: async () => {
    const schema = await createTestSchema(pg, { service: 'phone', serviceDir: join(__dirname, '..', '..') });
    schemas.push(schema);
    const prisma = createPrismaClient(schema.runtimeUrl, { max: 2, schema: schema.schema });
    const uow = new PrismaUnitOfWork(prisma, { consumed: new PgConsumedEvents(prisma), processed: new PgProcessedCommands(prisma), clock: new SystemClock() });
    const subject: PhoneRepoSubject = {
      repos: {
        devices: new PgDeviceRepository(prisma), accounts: new PgAppAccountRepository(prisma), threads: new PgThreadRepository(prisma),
        tombstones: new PgThreadTombstoneRepository(prisma), observations: new PgObservedMessageRepository(prisma),
        intents: new PgIntentRepository(prisma), journal: new PgJournalRepository(prisma), evidence: new PgEvidenceRepository(prisma),
        versions: new PgValidatedVersionRepository(prisma),
      },
      tx: async (fn) => {
        const out = await uow.run(fn);
        if (out.kind !== 'ran') throw new Error(`unit of work ${out.kind}`);
        return out.value;
      },
    };
    return { subject, dispose: () => prisma.$disconnect() };
  },
}, phoneRepositoryCases);
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.contract.config.cjs test/contracts/phone-repositories.pg.contract.spec.ts`
Expected: FAIL with `Cannot find module '../../src/adapters/outbound/persistence/app-account.repository.pg'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/adapters/outbound/persistence/sql.ts`:

```ts
// v2/services/phone/src/adapters/outbound/persistence/sql.ts — helpers shared by the phone's Postgres repositories.
import type { TxHandle } from '@jeeta/persistence';
import { txOf, type SqlClient } from '@jeeta/persistence-pg';

/** The transaction's client when a handle is given, the pool otherwise. */
export const q = (db: SqlClient, tx: TxHandle | null): SqlClient => (tx ? txOf<SqlClient>(tx) : db);

/** `"a" = $n, "b" = $n+1` for the keys of `patch` that are in `allowed` (unknown keys are ignored, never interpolated). */
export function setClause(patch: Record<string, unknown>, allowed: readonly string[], firstParam: number): { sql: string; values: unknown[] } {
  const parts: string[] = [];
  const values: unknown[] = [];
  for (const k of allowed) {
    if (!(k in patch)) continue;
    values.push(patch[k]);
    parts.push(`"${k}" = $${firstParam + values.length - 1}`);
  }
  return { sql: parts.join(', '), values };
}
```

`v2/services/phone/src/adapters/outbound/persistence/app-account.repository.pg.ts`:

```ts
// v2/services/phone/src/adapters/outbound/persistence/app-account.repository.pg.ts
import type { TxHandle } from '@jeeta/persistence';
import type { SqlClient } from '@jeeta/persistence-pg';
import type { AppAccountMode, AppHaltReason, AppModeReason } from '@jeeta/contracts';
import type { AppAccountRecord, AppAccountRepository } from '../../../application/ports/app-account.repository.port';
import { q, setClause } from './sql';

const COLS = ['id', 'tenantId', 'deviceId', 'channel', 'role', 'packageName', 'androidUserId', 'identityKind', 'identityValue', 'displayName',
  'probeCounterpartId', 'mode', 'modeReason', 'modeChangedAt', 'haltedAt', 'haltReason', 'haltMinUntil', 'haltEvidenceId', 'installed',
  'versionName', 'versionCode', 'versionCheckedAt', 'loggedIn', 'loggedInCheckedAt', 'muted', 'lastTouchedAt', 'lastInboundAt', 'lastSendAt',
  'appAutomationTexts', 'registeredAt', 'removedAt'] as const;
const SELECT = `SELECT ${COLS.map((c) => `"${c}"`).join(', ')} FROM "app_accounts"`;
/** Every column but the tenant, which each INSERT names literally. */
const INSERT_COLS = COLS.filter((c) => c !== 'tenantId');
const STATE_COLS = ['installed', 'versionName', 'versionCode', 'versionCheckedAt', 'loggedIn', 'loggedInCheckedAt', 'muted', 'lastTouchedAt', 'lastInboundAt', 'lastSendAt', 'appAutomationTexts'] as const;

export class PgAppAccountRepository implements AppAccountRepository {
  constructor(private readonly db: SqlClient) {}

  listLive(t: string): Promise<AppAccountRecord[]> {
    return this.db.$queryRawUnsafe<AppAccountRecord[]>(`${SELECT} WHERE "tenantId" = $1 AND "removedAt" IS NULL ORDER BY "registeredAt", "id"`, t);
  }
  list(t: string, opts: { includeRemoved: boolean }): Promise<AppAccountRecord[]> {
    return this.db.$queryRawUnsafe<AppAccountRecord[]>(`${SELECT} WHERE "tenantId" = $1 AND ($2::boolean OR "removedAt" IS NULL) ORDER BY "registeredAt", "id"`, t, opts.includeRemoved);
  }
  async get(t: string, id: string): Promise<AppAccountRecord | null> {
    return (await this.db.$queryRawUnsafe<AppAccountRecord[]>(`${SELECT} WHERE "tenantId" = $1 AND "id" = $2`, t, id))[0] ?? null;
  }
  async findLiveByPackageUser(t: string, packageName: string, androidUserId: number): Promise<AppAccountRecord | null> {
    return (await this.db.$queryRawUnsafe<AppAccountRecord[]>(
      `${SELECT} WHERE "tenantId" = $1 AND "packageName" = $2 AND "androidUserId" = $3 AND "removedAt" IS NULL`, t, packageName, androidUserId))[0] ?? null;
  }
  async insert(tx: TxHandle, a: AppAccountRecord): Promise<'inserted' | 'conflict'> {
    // "tenantId" is written literally ($1): the tenant-scope detector reads the statement text (spec §13.2 rule 6, D263)
    const params = INSERT_COLS.map((c, i) => (c === 'appAutomationTexts' ? `$${i + 2}::text[]` : `$${i + 2}`)).join(', ');
    const n = await q(this.db, tx).$executeRawUnsafe(
      `INSERT INTO "app_accounts" ("tenantId", ${INSERT_COLS.map((c) => `"${c}"`).join(', ')}, "updatedAt") VALUES ($1, ${params}, now()) ON CONFLICT DO NOTHING`,
      a.tenantId, ...INSERT_COLS.map((c) => a[c]));
    return n === 1 ? 'inserted' : 'conflict';
  }
  async markRemoved(tx: TxHandle, t: string, id: string, at: Date): Promise<boolean> {
    return (await q(this.db, tx).$executeRawUnsafe(
      `UPDATE "app_accounts" SET "removedAt" = $3, "updatedAt" = $3 WHERE "tenantId" = $1 AND "id" = $2 AND "removedAt" IS NULL`, t, id, at)) === 1;
  }
  async setPair(tx: TxHandle, t: string, businessId: string, probeId: string): Promise<void> {
    await q(this.db, tx).$executeRawUnsafe(
      `UPDATE "app_accounts" SET "probeCounterpartId" = CASE WHEN "id" = $2 THEN $3 ELSE $2 END, "updatedAt" = now()
       WHERE "tenantId" = $1 AND "id" IN ($2, $3)`, t, businessId, probeId);
  }
  async setMode(tx: TxHandle, t: string, id: string, mode: AppAccountMode, reason: AppModeReason, at: Date): Promise<boolean> {
    return (await q(this.db, tx).$executeRawUnsafe(
      `UPDATE "app_accounts" SET "mode" = $3, "modeReason" = $4, "modeChangedAt" = $5, "updatedAt" = $5 WHERE "tenantId" = $1 AND "id" = $2`, t, id, mode, reason, at)) === 1;
  }
  async halt(tx: TxHandle, t: string, id: string, h: { at: Date; reason: AppHaltReason; minUntil: Date; evidenceId: string | null }): Promise<boolean> {
    return (await q(this.db, tx).$executeRawUnsafe(
      `UPDATE "app_accounts" SET "haltedAt" = $3, "haltReason" = $4, "haltMinUntil" = $5, "haltEvidenceId" = $6::text, "updatedAt" = $3
       WHERE "tenantId" = $1 AND "id" = $2 AND "haltedAt" IS NULL`, t, id, h.at, h.reason, h.minUntil, h.evidenceId)) === 1;
  }
  async liftHalt(tx: TxHandle, t: string, id: string, at: Date): Promise<boolean> {
    return (await q(this.db, tx).$executeRawUnsafe(
      `UPDATE "app_accounts" SET "haltedAt" = NULL, "haltReason" = NULL, "haltMinUntil" = NULL, "haltEvidenceId" = NULL, "updatedAt" = $3
       WHERE "tenantId" = $1 AND "id" = $2 AND "haltedAt" IS NOT NULL AND "haltMinUntil" <= $3`, t, id, at)) === 1;
  }
  async recordAppState(tx: TxHandle | null, t: string, id: string, s: Partial<AppAccountRecord>): Promise<void> {
    const set = setClause(s, STATE_COLS, 3);
    if (set.values.length === 0) return;
    await q(this.db, tx).$executeRawUnsafe(`UPDATE "app_accounts" SET ${set.sql}, "updatedAt" = now() WHERE "tenantId" = $1 AND "id" = $2`, t, id, ...set.values);
  }
}
```

`v2/services/phone/src/adapters/outbound/persistence/thread.repository.pg.ts`:

```ts
// v2/services/phone/src/adapters/outbound/persistence/thread.repository.pg.ts
import type { TxHandle } from '@jeeta/persistence';
import type { SqlClient } from '@jeeta/persistence-pg';
import type { PhoneIdentityKind } from '@jeeta/contracts';
import type { ThreadRecord, ThreadRepository, ThreadWatermark } from '../../../application/ports/thread.repository.port';
import { q, setClause } from './sql';

const PLAIN = ['id', 'tenantId', 'appAccountId', 'conversationKey', 'keySource', 'identityKind', 'identityValue', 'identityProvenAt',
  'recordedTitle', 'lastTitle', 'isGroup', 'isMessageRequest', 'messageRequestAcceptedAt', 'muted', 'contactId', 'conversationId',
  'firstSyncedAt', 'lastReadAt', 'lastNotificationAt', 'listPreviewHash', 'listTimeLabel'] as const;
const UPDATABLE = PLAIN.filter((c) => !['id', 'tenantId', 'appAccountId', 'conversationKey'].includes(c));
const SELECT = `SELECT ${PLAIN.map((c) => `"${c}"`).join(', ')}, "watermarkObservationId", "watermarkDay", "watermarkMinute", "watermarkOrdinal" FROM "threads"`;

type Row = Omit<ThreadRecord, 'watermark'> & { watermarkObservationId: string | null; watermarkDay: string | null; watermarkMinute: string | null; watermarkOrdinal: number | null };
const toRecord = ({ watermarkObservationId, watermarkDay, watermarkMinute, watermarkOrdinal, ...r }: Row): ThreadRecord =>
  ({ ...r, watermark: { observationId: watermarkObservationId, day: watermarkDay, minute: watermarkMinute, ordinal: watermarkOrdinal } });

export class PgThreadRepository implements ThreadRepository {
  constructor(private readonly db: SqlClient) {}
  private async many(sql: string, ...v: unknown[]): Promise<ThreadRecord[]> { return (await this.db.$queryRawUnsafe<Row[]>(sql, ...v)).map(toRecord); }

  async get(t: string, id: string): Promise<ThreadRecord | null> { return (await this.many(`${SELECT} WHERE "tenantId" = $1 AND "id" = $2`, t, id))[0] ?? null; }
  async findByKey(t: string, appAccountId: string, conversationKey: string): Promise<ThreadRecord | null> {
    return (await this.many(`${SELECT} WHERE "tenantId" = $1 AND "appAccountId" = $2 AND "conversationKey" = $3`, t, appAccountId, conversationKey))[0] ?? null;
  }
  findByIdentity(t: string, appAccountId: string, kind: PhoneIdentityKind, value: string): Promise<ThreadRecord[]> {
    return this.many(`${SELECT} WHERE "tenantId" = $1 AND "appAccountId" = $2 AND "identityKind" = $3 AND "identityValue" = $4 ORDER BY "createdAt", "id"`, t, appAccountId, kind, value);
  }
  findByContact(t: string, contactId: string): Promise<ThreadRecord[]> {
    return this.many(`${SELECT} WHERE "tenantId" = $1 AND "contactId" = $2 ORDER BY "createdAt", "id"`, t, contactId);
  }
  listForAccount(t: string, appAccountId: string): Promise<ThreadRecord[]> {
    return this.many(`${SELECT} WHERE "tenantId" = $1 AND "appAccountId" = $2 ORDER BY "createdAt", "id"`, t, appAccountId);
  }
  listWeak(t: string, appAccountId: string, limit: number): Promise<ThreadRecord[]> {
    return this.many(`${SELECT} WHERE "tenantId" = $1 AND "appAccountId" = $2 AND "identityKind" IS NULL AND NOT "isGroup" ORDER BY "createdAt", "id" LIMIT $3`, t, appAccountId, limit);
  }
  async insert(tx: TxHandle, r: ThreadRecord): Promise<'inserted' | 'exists'> {
    const values = [...PLAIN.map((c) => r[c]), r.watermark.observationId, r.watermark.day, r.watermark.minute, r.watermark.ordinal];
    const n = await q(this.db, tx).$executeRawUnsafe(
      `INSERT INTO "threads" (${PLAIN.map((c) => `"${c}"`).join(', ')}, "watermarkObservationId", "watermarkDay", "watermarkMinute", "watermarkOrdinal", "updatedAt")
       VALUES (${values.map((_v, i) => `$${i + 1}`).join(', ')}, now()) ON CONFLICT ("tenantId", "appAccountId", "conversationKey") DO NOTHING`, ...values);
    return n === 1 ? 'inserted' : 'exists';
  }
  async advanceWatermark(tx: TxHandle, t: string, id: string, w: ThreadWatermark): Promise<boolean> {
    if (w.day === null || w.minute === null || w.ordinal === null) return false;
    return (await q(this.db, tx).$executeRawUnsafe(
      `UPDATE "threads" SET "watermarkObservationId" = $3::text, "watermarkDay" = $4, "watermarkMinute" = $5, "watermarkOrdinal" = $6, "updatedAt" = now()
       WHERE "tenantId" = $1 AND "id" = $2
         AND ("watermarkDay" IS NULL OR ("watermarkDay", "watermarkMinute", "watermarkOrdinal") < ($4::text, $5::text, $6::int))`,
      t, id, w.observationId, w.day, w.minute, w.ordinal)) === 1;
  }
  async update(tx: TxHandle, t: string, id: string, patch: Partial<ThreadRecord>): Promise<void> {
    const set = setClause(patch, UPDATABLE, 3);
    if (set.values.length === 0) return;
    await q(this.db, tx).$executeRawUnsafe(`UPDATE "threads" SET ${set.sql}, "updatedAt" = now() WHERE "tenantId" = $1 AND "id" = $2`, t, id, ...set.values);
  }
  resetFirstSync(tx: TxHandle, t: string, appAccountId: string): Promise<number> {
    return q(this.db, tx).$executeRawUnsafe(
      `UPDATE "threads" SET "firstSyncedAt" = NULL, "updatedAt" = now() WHERE "tenantId" = $1 AND "appAccountId" = $2 AND "firstSyncedAt" IS NOT NULL`, t, appAccountId);
  }
  async delete(tx: TxHandle, t: string, id: string): Promise<void> {
    await q(this.db, tx).$executeRawUnsafe(`DELETE FROM "threads" WHERE "tenantId" = $1 AND "id" = $2`, t, id);
  }
}
```

`v2/services/phone/src/adapters/outbound/persistence/thread-tombstone.repository.pg.ts`:

```ts
// v2/services/phone/src/adapters/outbound/persistence/thread-tombstone.repository.pg.ts
import type { TxHandle } from '@jeeta/persistence';
import type { SqlClient } from '@jeeta/persistence-pg';
import type { ThreadTombstoneRecord, ThreadTombstoneRepository } from '../../../application/ports/thread-tombstone.repository.port';
import { q } from './sql';

const COLS = ['id', 'tenantId', 'appAccountId', 'conversationKeyHmac', 'keyId', 'watermarkDay', 'watermarkMinute', 'watermarkOrdinal', 'erasureId', 'createdAt'] as const;

export class PgThreadTombstoneRepository implements ThreadTombstoneRepository {
  constructor(private readonly db: SqlClient) {}

  async find(t: string, appAccountId: string, hmacs: ReadonlyArray<{ keyId: string; hex: string }>): Promise<ThreadTombstoneRecord | null> {
    if (hmacs.length === 0) return null;
    const rows = await this.db.$queryRawUnsafe<ThreadTombstoneRecord[]>(
      `SELECT ${COLS.map((c) => `"${c}"`).join(', ')} FROM "thread_tombstones"
       WHERE "tenantId" = $1 AND "appAccountId" = $2 AND ("keyId", "conversationKeyHmac") IN (SELECT * FROM unnest($3::text[], $4::text[]))
       ORDER BY "watermarkDay" DESC NULLS LAST, "watermarkMinute" DESC NULLS LAST, "watermarkOrdinal" DESC NULLS LAST LIMIT 1`,
      t, appAccountId, hmacs.map((h) => h.keyId), hmacs.map((h) => h.hex));
    return rows[0] ?? null;
  }
  async upsert(tx: TxHandle, r: ThreadTombstoneRecord): Promise<void> {
    await q(this.db, tx).$executeRawUnsafe(
      `INSERT INTO "thread_tombstones" (${COLS.map((c) => `"${c}"`).join(', ')}) VALUES ($1, $2, $3, $4, $5, $6::text, $7::text, $8::int, $9, $10)
       ON CONFLICT ("tenantId", "appAccountId", "conversationKeyHmac", "keyId") DO UPDATE
         SET "watermarkDay" = EXCLUDED."watermarkDay", "watermarkMinute" = EXCLUDED."watermarkMinute",
             "watermarkOrdinal" = EXCLUDED."watermarkOrdinal", "erasureId" = EXCLUDED."erasureId"
       WHERE EXCLUDED."watermarkDay" IS NOT NULL AND ("thread_tombstones"."watermarkDay" IS NULL
         OR (EXCLUDED."watermarkDay", EXCLUDED."watermarkMinute", EXCLUDED."watermarkOrdinal")
          > ("thread_tombstones"."watermarkDay", "thread_tombstones"."watermarkMinute", "thread_tombstones"."watermarkOrdinal"))`,
      ...COLS.map((c) => r[c]));
  }
}
```

`v2/services/phone/src/adapters/outbound/persistence/observed-message.repository.pg.ts`:

```ts
// v2/services/phone/src/adapters/outbound/persistence/observed-message.repository.pg.ts
import type { TxHandle } from '@jeeta/persistence';
import type { SqlClient } from '@jeeta/persistence-pg';
import type { ObservationState } from '@jeeta/contracts';
import type { ObservedMessageRecord, ObservedMessageRepository } from '../../../application/ports/observed-message.repository.port';
import { q, setClause } from './sql';

const COLS = ['id', 'tenantId', 'appAccountId', 'threadId', 'messageKey', 'direction', 'kind', 'mediaKind', 'text', 'textNorm', 'textTruncated',
  'targetObservationId', 'senderLabel', 'notificationKey', 'notifPostedAt', 'notifMessageAt', 'screenDay', 'screenMinute', 'screenOrdinal',
  'firstSource', 'seenInNotificationAt', 'seenInThreadAt', 'state', 'logReason', 'automationAllowed', 'suppressionReason', 'intentId',
  'turnId', 'eventId', 'forwardedAt', 'forwardAttempts', 'nextRepublishAt', 'ingestedAt', 'probeRunId', 'probeToken', 'editedAt',
  'deletedAt', 'correlationId', 'createdAt', 'lastSeenAt'] as const;
const LIST = COLS.map((c) => `"${c}"`).join(', ');
const SELECT = `SELECT ${LIST} FROM "observed_messages"`;
/** Every column but the tenant, which the INSERT names literally (the tenant-scope detector reads the statement text, D263). */
const INSERT_COLS = COLS.filter((c) => c !== 'tenantId');
const INSERT_LIST = INSERT_COLS.map((c) => `"${c}"`).join(', ');
const TOUCHABLE = ['text', 'textNorm', 'textTruncated', 'screenDay', 'screenMinute', 'screenOrdinal', 'seenInNotificationAt', 'seenInThreadAt', 'lastSeenAt'] as const;
const TRANSITION_PATCH = ['logReason', 'automationAllowed', 'suppressionReason', 'eventId', 'forwardedAt', 'nextRepublishAt', 'ingestedAt', 'turnId', 'editedAt', 'deletedAt'] as const;
/** Nullable text parameters must be cast for PostgreSQL to type them. */
const CASTS: Partial<Record<(typeof COLS)[number], string>> = {
  mediaKind: '::text', targetObservationId: '::text', senderLabel: '::text', notificationKey: '::text', screenDay: '::text', screenMinute: '::text',
  screenOrdinal: '::int', logReason: '::text', suppressionReason: '::text', intentId: '::text', turnId: '::text', eventId: '::text',
  probeRunId: '::text', probeToken: '::text', automationAllowed: '::boolean',
};

export class PgObservedMessageRepository implements ObservedMessageRepository {
  constructor(private readonly db: SqlClient) {}
  private many(sql: string, ...v: unknown[]): Promise<ObservedMessageRecord[]> { return this.db.$queryRawUnsafe<ObservedMessageRecord[]>(sql, ...v); }
  private async one(sql: string, ...v: unknown[]): Promise<ObservedMessageRecord | null> { return (await this.many(sql, ...v))[0] ?? null; }

  afterAnchor(t: string, threadId: string, anchorObservationId: string | null, limit: number): Promise<ObservedMessageRecord[]> {
    if (anchorObservationId === null) {
      return this.many(`SELECT * FROM (${SELECT} WHERE "tenantId" = $1 AND "threadId" = $2 ORDER BY "createdAt" DESC, "id" DESC LIMIT $3) w ORDER BY "createdAt", "id"`, t, threadId, limit);
    }
    return this.many(
      `${SELECT} WHERE "tenantId" = $1 AND "threadId" = $2
         AND ("createdAt", "id") > (SELECT "createdAt", "id" FROM "observed_messages" WHERE "tenantId" = $1 AND "id" = $3)
       ORDER BY "createdAt", "id" LIMIT $4`, t, threadId, anchorObservationId, limit);
  }
  lastMatched(t: string, threadId: string): Promise<ObservedMessageRecord | null> {
    return this.one(`${SELECT} WHERE "tenantId" = $1 AND "threadId" = $2 AND "state" <> 'EXPECTED' ORDER BY "createdAt" DESC, "id" DESC LIMIT 1`, t, threadId);
  }
  get(t: string, id: string): Promise<ObservedMessageRecord | null> { return this.one(`${SELECT} WHERE "tenantId" = $1 AND "id" = $2`, t, id); }
  findByMessageKey(t: string, appAccountId: string, messageKey: string): Promise<ObservedMessageRecord | null> {
    return this.one(`${SELECT} WHERE "tenantId" = $1 AND "appAccountId" = $2 AND "messageKey" = $3`, t, appAccountId, messageKey);
  }
  async insert(tx: TxHandle, row: ObservedMessageRecord): Promise<void> {
    await q(this.db, tx).$executeRawUnsafe(
      `INSERT INTO "observed_messages" ("tenantId", ${INSERT_LIST}) VALUES ($1, ${INSERT_COLS.map((c, i) => `$${i + 2}${CASTS[c] ?? ''}`).join(', ')})`,
      row.tenantId, ...INSERT_COLS.map((c) => row[c]));
  }
  async touch(tx: TxHandle, t: string, id: string, patch: Partial<ObservedMessageRecord>): Promise<void> {
    const set = setClause(patch, TOUCHABLE, 3);
    if (set.values.length === 0) return;
    await q(this.db, tx).$executeRawUnsafe(`UPDATE "observed_messages" SET ${set.sql} WHERE "tenantId" = $1 AND "id" = $2`, t, id, ...set.values);
  }
  async transition(tx: TxHandle, t: string, id: string, from: ReadonlyArray<ObservationState>, to: ObservationState, patch: Partial<ObservedMessageRecord>): Promise<boolean> {
    const set = setClause(patch, TRANSITION_PATCH, 5);
    return (await q(this.db, tx).$executeRawUnsafe(
      `UPDATE "observed_messages" SET "state" = $4${set.sql ? `, ${set.sql}` : ''} WHERE "tenantId" = $1 AND "id" = $2 AND "state" = ANY($3::text[])`,
      t, id, [...from], to, ...set.values)) === 1;
  }
  dueForRepublish(t: string, now: Date, limit: number): Promise<ObservedMessageRecord[]> {
    return this.many(`${SELECT} WHERE "tenantId" = $1 AND "state" = 'FORWARDED' AND "nextRepublishAt" <= $2 ORDER BY "nextRepublishAt", "id" LIMIT $3`, t, now, limit);
  }
  async recordRepublish(tx: TxHandle, t: string, id: string, attempts: number, next: Date | null): Promise<void> {
    await q(this.db, tx).$executeRawUnsafe(
      `UPDATE "observed_messages" SET "forwardAttempts" = $3, "nextRepublishAt" = $4::timestamptz WHERE "tenantId" = $1 AND "id" = $2`, t, id, attempts, next);
  }
  async forwardStats(t: string, now: Date): Promise<{ pending: number; oldestAgeMs: number | null; failed: number }> {
    const [r] = await this.db.$queryRawUnsafe<Array<{ pending: number; oldest: Date | null; failed: number }>>(
      `SELECT count(*) FILTER (WHERE "state" = 'FORWARDED')::int AS pending, min("forwardedAt") FILTER (WHERE "state" = 'FORWARDED') AS oldest,
              count(*) FILTER (WHERE "state" = 'FORWARD_FAILED')::int AS failed
       FROM "observed_messages" WHERE "tenantId" = $1`, t);
    return { pending: r?.pending ?? 0, oldestAgeMs: r?.oldest ? now.getTime() - r.oldest.getTime() : null, failed: r?.failed ?? 0 };
  }
  probeSideReplies(t: string, probeAppAccountId: string, since: Date, limit: number): Promise<ObservedMessageRecord[]> {
    return this.many(`${SELECT} WHERE "tenantId" = $1 AND "appAccountId" = $2 AND "direction" = 'INBOUND' AND "createdAt" >= $3 ORDER BY "createdAt", "id" LIMIT $4`, t, probeAppAccountId, since, limit);
  }
  findByProbeRun(t: string, probeRunId: string): Promise<ObservedMessageRecord[]> {
    return this.many(`${SELECT} WHERE "tenantId" = $1 AND "probeRunId" = $2 ORDER BY "createdAt", "id"`, t, probeRunId);
  }
  deleteForThreads(tx: TxHandle, t: string, threadIds: ReadonlyArray<string>): Promise<number> {
    return q(this.db, tx).$executeRawUnsafe(`DELETE FROM "observed_messages" WHERE "tenantId" = $1 AND "threadId" = ANY($2::text[])`, t, [...threadIds]);
  }
  echoPendingBefore(t: string, before: Date, limit: number): Promise<ObservedMessageRecord[]> {
    return this.many(`${SELECT} WHERE "tenantId" = $1 AND "state" = 'ECHO_PENDING' AND "createdAt" < $2 ORDER BY "createdAt", "id" LIMIT $3`, t, before, limit);
  }
  newestInbound(t: string, threadId: string): Promise<ObservedMessageRecord | null> {
    return this.one(`${SELECT} WHERE "tenantId" = $1 AND "threadId" = $2 AND "direction" = 'INBOUND' ORDER BY "createdAt" DESC, "id" DESC LIMIT 1`, t, threadId);
  }
}
```

`v2/services/phone/src/adapters/outbound/persistence/intent.repository.pg.ts`:

```ts
// v2/services/phone/src/adapters/outbound/persistence/intent.repository.pg.ts
import type { TxHandle } from '@jeeta/persistence';
import type { SqlClient } from '@jeeta/persistence-pg';
import { isRetriableSendFailure, type IntentState, type JournalStep, type SendFailureCode } from '@jeeta/contracts';
import type { IntentRecord, IntentRepository } from '../../../application/ports/intent.repository.port';
import { q, setClause } from './sql';

const COLS = ['id', 'tenantId', 'kind', 'priority', 'appAccountId', 'threadId', 'conversationId', 'turnId', 'attemptNo', 'probeRunId', 'probeDepth',
  'probeToken', 'probeTokenConsumedAt', 'author', 'recipientKind', 'recipientValue', 'replyToMessageKey', 'text', 'state', 'outcomeCode',
  'retriable', 'retryAfterMs', 'detail', 'tombstone', 'lastStep', 'leaseToken', 'anchorObservationId', 'appVersionName', 'notAfter', 'queuedAt',
  'startedAt', 'tapIntendedAt', 'tappedAt', 'verifyingSince', 'settledAt', 'cancelledAt', 'correlationId'] as const;
const LIST = COLS.map((c) => `"${c}"`).join(', ');
const SELECT = `SELECT ${LIST} FROM "intents"`;
/** Every column but the tenant, which the INSERT names literally (the tenant-scope detector reads the statement text, D263). */
const INSERT_COLS = COLS.filter((c) => c !== 'tenantId');
const INSERT_LIST = INSERT_COLS.map((c) => `"${c}"`).join(', ');
const NULLABLE_TEXT = new Set(['appAccountId', 'threadId', 'conversationId', 'turnId', 'probeRunId', 'probeDepth', 'probeToken', 'author', 'recipientKind',
  'recipientValue', 'replyToMessageKey', 'outcomeCode', 'detail', 'lastStep', 'leaseToken', 'anchorObservationId', 'appVersionName']);
const TRANSITION_PATCH = ['outcomeCode', 'retriable', 'retryAfterMs', 'detail', 'leaseToken', 'startedAt', 'tappedAt', 'verifyingSince', 'settledAt', 'cancelledAt', 'threadId', 'appVersionName'] as const;

export class PgIntentRepository implements IntentRepository {
  constructor(private readonly db: SqlClient) {}
  private many(sql: string, ...v: unknown[]): Promise<IntentRecord[]> { return this.db.$queryRawUnsafe<IntentRecord[]>(sql, ...v); }
  private async one(sql: string, ...v: unknown[]): Promise<IntentRecord | null> { return (await this.many(sql, ...v))[0] ?? null; }

  async insert(tx: TxHandle, row: IntentRecord): Promise<'inserted' | 'exists'> {
    const params = INSERT_COLS.map((c, i) => `$${i + 2}${NULLABLE_TEXT.has(c) ? '::text' : ''}`).join(', ');
    const n = await q(this.db, tx).$executeRawUnsafe(
      `INSERT INTO "intents" ("tenantId", ${INSERT_LIST}, "updatedAt") VALUES ($1, ${params}, now()) ON CONFLICT DO NOTHING`, row.tenantId, ...INSERT_COLS.map((c) => row[c]));
    return n === 1 ? 'inserted' : 'exists';
  }
  get(t: string, id: string): Promise<IntentRecord | null> { return this.one(`${SELECT} WHERE "tenantId" = $1 AND "id" = $2`, t, id); }
  findByTurn(t: string, turnId: string): Promise<IntentRecord | null> { return this.one(`${SELECT} WHERE "tenantId" = $1 AND "turnId" = $2`, t, turnId); }
  findProbeSend(t: string, probeRunId: string): Promise<IntentRecord | null> {
    return this.one(`${SELECT} WHERE "tenantId" = $1 AND "kind" = 'PROBE_SEND' AND "probeRunId" = $2`, t, probeRunId);
  }
  async requeueForAttempt(tx: TxHandle, t: string, id: string, attemptNo: number, notAfter: Date, at: Date): Promise<boolean> {
    return (await q(this.db, tx).$executeRawUnsafe(
      `UPDATE "intents" SET "state" = 'QUEUED', "attemptNo" = $3, "notAfter" = $4, "queuedAt" = $5, "outcomeCode" = NULL, "retriable" = NULL,
         "retryAfterMs" = NULL, "detail" = NULL, "settledAt" = NULL, "lastStep" = NULL, "leaseToken" = NULL, "startedAt" = NULL,
         "anchorObservationId" = NULL, "verifyingSince" = NULL, "tappedAt" = NULL, "updatedAt" = $5
       WHERE "tenantId" = $1 AND "id" = $2 AND "state" = 'FAILED' AND "retriable" AND NOT "tombstone" AND "attemptNo" < $3`,
      t, id, attemptNo, notAfter, at)) === 1;
  }
  nextQueued(t: string, appAccountIds: ReadonlyArray<string>): Promise<IntentRecord | null> {
    return this.one(`${SELECT} WHERE "tenantId" = $1 AND "state" = 'QUEUED' AND "appAccountId" = ANY($2::text[])
                     ORDER BY ("priority" = 'PROBE'), "queuedAt", "id" LIMIT 1`, t, [...appAccountIds]);
  }
  async transition(tx: TxHandle, t: string, id: string, from: ReadonlyArray<IntentState>, to: IntentState, patch: Partial<IntentRecord>): Promise<boolean> {
    const set = setClause(patch, TRANSITION_PATCH, 5);
    return (await q(this.db, tx).$executeRawUnsafe(
      `UPDATE "intents" SET "state" = $4${set.sql ? `, ${set.sql}` : ''}, "updatedAt" = now() WHERE "tenantId" = $1 AND "id" = $2 AND "state" = ANY($3::text[])`,
      t, id, [...from], to, ...set.values)) === 1;
  }
  async recordStep(tx: TxHandle, t: string, id: string, step: JournalStep, leaseToken: string, patch: { anchorObservationId?: string | null; tapIntendedAt?: Date } = {}): Promise<boolean> {
    return (await q(this.db, tx).$executeRawUnsafe(
      `UPDATE "intents" SET "lastStep" = $3,
         "anchorObservationId" = CASE WHEN $5::boolean THEN $6::text ELSE "anchorObservationId" END,
         "tapIntendedAt" = COALESCE($7::timestamptz, "tapIntendedAt"), "updatedAt" = now()
       WHERE "tenantId" = $1 AND "id" = $2 AND "leaseToken" = $4`,
      t, id, step, leaseToken, 'anchorObservationId' in patch, patch.anchorObservationId ?? null, patch.tapIntendedAt ?? null)) === 1;
  }
  async writeTombstone(tx: TxHandle, r: Pick<IntentRecord, 'id' | 'tenantId' | 'turnId' | 'correlationId' | 'notAfter' | 'queuedAt'> & { at: Date }): Promise<'inserted' | 'exists'> {
    const n = await q(this.db, tx).$executeRawUnsafe(
      `INSERT INTO "intents" ("id", "tenantId", "kind", "priority", "turnId", "text", "state", "outcomeCode", "retriable", "tombstone",
         "notAfter", "queuedAt", "settledAt", "cancelledAt", "correlationId", "updatedAt")
       VALUES ($1, $2, 'REPLY', 'REPLY', $3, '', 'FAILED', 'CANCELLED', false, true, $4, $5, $6, $6, $7, $6)
       ON CONFLICT ("tenantId", "turnId") DO NOTHING`, r.id, r.tenantId, r.turnId, r.notAfter, r.queuedAt, r.at, r.correlationId);
    return n === 1 ? 'inserted' : 'exists';
  }
  async dropQueued(tx: TxHandle, t: string, where: { deviceId?: string; appAccountId?: string }, code: SendFailureCode, detail: string | null, at: Date): Promise<string[]> {
    const rows = await q(this.db, tx).$queryRawUnsafe<Array<{ id: string }>>(
      `UPDATE "intents" SET "state" = 'FAILED', "outcomeCode" = $2, "retriable" = $3, "retryAfterMs" = NULL, "detail" = $4::text,
         "settledAt" = $5, "cancelledAt" = $5, "updatedAt" = $5
       WHERE "tenantId" = $1 AND "state" = 'QUEUED' AND "appAccountId" IS NOT NULL
         AND ($6::text IS NULL OR "appAccountId" = $6)
         AND ($7::text IS NULL OR "appAccountId" IN (SELECT "id" FROM "app_accounts" WHERE "tenantId" = $1 AND "deviceId" = $7))
       RETURNING "id"`, t, code, isRetriableSendFailure(code), detail, at, where.appAccountId ?? null, where.deviceId ?? null);
    return rows.map((r) => r.id);
  }
  inFlight(t: string): Promise<IntentRecord[]> {
    return this.many(`${SELECT} WHERE "tenantId" = $1 AND "state" IN ('RUNNING', 'VERIFYING') ORDER BY "queuedAt", "id"`, t);
  }
  async countTapIntended(t: string, appAccountId: string, since: Date): Promise<{ count: number; oldest: Date | null }> {
    const [r] = await this.db.$queryRawUnsafe<Array<{ count: number; oldest: Date | null }>>(
      `SELECT count(*)::int AS count, min("tapIntendedAt") AS oldest FROM "intents" WHERE "tenantId" = $1 AND "appAccountId" = $2 AND "tapIntendedAt" >= $3`,
      t, appAccountId, since);
    return { count: r?.count ?? 0, oldest: r?.oldest ?? null };
  }
  async stats(t: string, now: Date): Promise<{ queued: number; oldestQueuedAgeMs: number | null; unconfirmed24h: number; sendsLastHour: number }> {
    const [r] = await this.db.$queryRawUnsafe<Array<{ queued: number; oldest: Date | null; unconfirmed: number; sends: number }>>(
      `SELECT count(*) FILTER (WHERE "state" = 'QUEUED')::int AS queued, min("queuedAt") FILTER (WHERE "state" = 'QUEUED') AS oldest,
              count(*) FILTER (WHERE "state" = 'UNCONFIRMED' AND "settledAt" >= $2::timestamptz - interval '24 hours')::int AS unconfirmed,
              count(*) FILTER (WHERE "tapIntendedAt" >= $2::timestamptz - interval '1 hour')::int AS sends
       FROM "intents" WHERE "tenantId" = $1`, t, now);
    return { queued: r?.queued ?? 0, oldestQueuedAgeMs: r?.oldest ? now.getTime() - r.oldest.getTime() : null, unconfirmed24h: r?.unconfirmed ?? 0, sendsLastHour: r?.sends ?? 0 };
  }
  async consumeProbeToken(tx: TxHandle, t: string, token: string, at: Date): Promise<IntentRecord | null> {
    const rows = await q(this.db, tx).$queryRawUnsafe<IntentRecord[]>(
      `UPDATE "intents" SET "probeTokenConsumedAt" = $3, "updatedAt" = $3
       WHERE "tenantId" = $1 AND "kind" = 'PROBE_SEND' AND "probeToken" = $2 AND "probeTokenConsumedAt" IS NULL RETURNING ${LIST}`, t, token, at);
    return rows[0] ?? null;
  }
  async deleteForErasure(tx: TxHandle, t: string, where: { threadIds: ReadonlyArray<string>; conversationIds: ReadonlyArray<string> }): Promise<string[]> {
    const rows = await q(this.db, tx).$queryRawUnsafe<Array<{ id: string }>>(
      `DELETE FROM "intents" WHERE "tenantId" = $1 AND ("threadId" = ANY($2::text[]) OR "conversationId" = ANY($3::text[])) RETURNING "id"`,
      t, [...where.threadIds], [...where.conversationIds]);
    return rows.map((r) => r.id);
  }
  findReplyByProbeRun(t: string, probeRunId: string): Promise<IntentRecord | null> {
    return this.one(`${SELECT} WHERE "tenantId" = $1 AND "kind" = 'REPLY' AND "probeRunId" = $2 ORDER BY "queuedAt" LIMIT 1`, t, probeRunId);
  }
  uncountedProbeSends(t: string, settledBefore: Date, limit: number): Promise<IntentRecord[]> {
    return this.many(`${SELECT} WHERE "tenantId" = $1 AND "kind" = 'PROBE_SEND' AND "settledAt" < $2 AND "canaryCountedAt" IS NULL ORDER BY "settledAt", "id" LIMIT $3`, t, settledBefore, limit);
  }
  async markCanaryCounted(tx: TxHandle, t: string, id: string, at: Date): Promise<boolean> {
    return (await q(this.db, tx).$executeRawUnsafe(
      `UPDATE "intents" SET "canaryCountedAt" = $3, "updatedAt" = $3 WHERE "tenantId" = $1 AND "id" = $2 AND "canaryCountedAt" IS NULL`, t, id, at)) === 1;
  }
  pruneSettledBefore(t: string, before: Date): Promise<number> {
    return this.db.$executeRawUnsafe(
      `DELETE FROM "intents" i WHERE i."tenantId" = $1 AND i."state" IN ('SENT', 'UNCONFIRMED', 'FAILED') AND i."settledAt" < $2
         AND NOT EXISTS (SELECT 1 FROM "evidence" e WHERE e."tenantId" = $1 AND e."intentId" = i."id")`, t, before);
  }
}
```

`v2/services/phone/src/adapters/outbound/persistence/journal.repository.pg.ts`:

```ts
// v2/services/phone/src/adapters/outbound/persistence/journal.repository.pg.ts
import type { TxHandle } from '@jeeta/persistence';
import type { SqlClient } from '@jeeta/persistence-pg';
import type { JournalStep } from '@jeeta/contracts';
import type { JournalEntryRecord, JournalRepository } from '../../../application/ports/journal.repository.port';
import { q } from './sql';

const COLS = ['id', 'tenantId', 'deviceId', 'intentId', 'jobId', 'leaseHolder', 'leaseToken', 'seq', 'step', 'status', 'code', 'backend',
  'durationMs', 'evidenceId', 'actorKind', 'actorId', 'at'] as const;
const LIST = COLS.map((c) => `"${c}"`).join(', ');
/** Every column but the tenant, which the INSERT names literally (the tenant-scope detector reads the statement text, D263). */
const INSERT_COLS = COLS.filter((c) => c !== 'tenantId');
const INSERT_LIST = INSERT_COLS.map((c) => `"${c}"`).join(', ');
const CASTS: Partial<Record<(typeof COLS)[number], string>> = {
  intentId: '::text', jobId: '::text', leaseHolder: '::text', leaseToken: '::text', code: '::text', backend: '::text', durationMs: '::int', evidenceId: '::text',
};

export class PgJournalRepository implements JournalRepository {
  constructor(private readonly db: SqlClient) {}

  async append(tx: TxHandle | null, e: JournalEntryRecord): Promise<void> {
    await q(this.db, tx).$executeRawUnsafe(
      `INSERT INTO "action_journal" ("tenantId", ${INSERT_LIST}) VALUES ($1, ${INSERT_COLS.map((c, i) => `$${i + 2}${CASTS[c] ?? ''}`).join(', ')})`,
      e.tenantId, ...INSERT_COLS.map((c) => e[c]));
  }
  async countSince(t: string, deviceId: string, step: JournalStep, code: string | null, since: Date): Promise<number> {
    const [r] = await this.db.$queryRawUnsafe<Array<{ n: number }>>(
      `SELECT count(*)::int AS n FROM "action_journal" WHERE "tenantId" = $1 AND "deviceId" = $2 AND "step" = $3 AND ($4::text IS NULL OR "code" = $4) AND "at" >= $5`,
      t, deviceId, step, code, since);
    return r?.n ?? 0;
  }
  async list(qy: { tenantId: string; deviceId: string | null; intentId: string | null; turnId: string | null; cursor: string | null; limit: number }): Promise<{ rows: JournalEntryRecord[]; nextCursor: string | null }> {
    const [cAt, cId] = qy.cursor === null ? [null, null] : qy.cursor.split('|');
    const rows = await this.db.$queryRawUnsafe<JournalEntryRecord[]>(
      `SELECT ${LIST} FROM "action_journal" WHERE "tenantId" = $1
         AND ($2::text IS NULL OR "deviceId" = $2) AND ($3::text IS NULL OR "intentId" = $3)
         AND ($4::text IS NULL OR "intentId" IN (SELECT "id" FROM "intents" WHERE "tenantId" = $1 AND "turnId" = $4))
         AND ($5::timestamptz IS NULL OR ("at", "id") < ($5::timestamptz, $6::text))
       ORDER BY "at" DESC, "id" DESC LIMIT $7`,
      qy.tenantId, qy.deviceId, qy.intentId, qy.turnId, cAt ?? null, cId ?? null, qy.limit + 1);
    const page = rows.slice(0, qy.limit);
    const last = page[page.length - 1];
    return { rows: page, nextCursor: rows.length > qy.limit && last ? `${last.at.toISOString()}|${last.id}` : null };
  }
  pruneBefore(t: string, before: Date): Promise<number> {
    return this.db.$executeRawUnsafe(`DELETE FROM "action_journal" WHERE "tenantId" = $1 AND "at" < $2`, t, before);
  }
}
```

`v2/services/phone/src/adapters/outbound/persistence/evidence.repository.pg.ts`:

```ts
// v2/services/phone/src/adapters/outbound/persistence/evidence.repository.pg.ts
import type { TxHandle } from '@jeeta/persistence';
import type { SqlClient } from '@jeeta/persistence-pg';
import type { EvidenceRecord, EvidenceRepository } from '../../../application/ports/evidence.repository.port';
import { q } from './sql';

const COLS = ['id', 'tenantId', 'deviceId', 'intentId', 'threadId', 'kind', 'path', 'sha256', 'bytes', 'width', 'height', 'cropped', 'capturedAt', 'expiresAt', 'deletedAt'] as const;
const LIST = COLS.map((c) => `"${c}"`).join(', ');
const SELECT = `SELECT ${LIST} FROM "evidence"`;
/** Every column but the tenant, which the INSERT names literally (the tenant-scope detector reads the statement text, D263). */
const INSERT_COLS = COLS.filter((c) => c !== 'tenantId');
const INSERT_LIST = INSERT_COLS.map((c) => `"${c}"`).join(', ');
const CASTS: Partial<Record<(typeof COLS)[number], string>> = { intentId: '::text', threadId: '::text', width: '::int', height: '::int', deletedAt: '::timestamptz' };

export class PgEvidenceRepository implements EvidenceRepository {
  constructor(private readonly db: SqlClient) {}

  async insert(tx: TxHandle | null, e: EvidenceRecord): Promise<void> {
    await q(this.db, tx).$executeRawUnsafe(
      `INSERT INTO "evidence" ("tenantId", ${INSERT_LIST}) VALUES ($1, ${INSERT_COLS.map((c, i) => `$${i + 2}${CASTS[c] ?? ''}`).join(', ')})`,
      e.tenantId, ...INSERT_COLS.map((c) => e[c]));
  }
  async get(t: string, id: string): Promise<EvidenceRecord | null> {
    return (await this.db.$queryRawUnsafe<EvidenceRecord[]>(`${SELECT} WHERE "tenantId" = $1 AND "id" = $2`, t, id))[0] ?? null;
  }
  oldestLive(t: string, limit: number): Promise<EvidenceRecord[]> {
    return this.db.$queryRawUnsafe<EvidenceRecord[]>(`${SELECT} WHERE "tenantId" = $1 AND "deletedAt" IS NULL ORDER BY "capturedAt", "id" LIMIT $2`, t, limit);
  }
  async markDeleted(tx: TxHandle | null, t: string, ids: ReadonlyArray<string>, at: Date): Promise<void> {
    await q(this.db, tx).$executeRawUnsafe(`UPDATE "evidence" SET "deletedAt" = $3 WHERE "tenantId" = $1 AND "id" = ANY($2::text[]) AND "deletedAt" IS NULL`, t, [...ids], at);
  }
  forIntents(t: string, intentIds: ReadonlyArray<string>): Promise<EvidenceRecord[]> {
    return this.db.$queryRawUnsafe<EvidenceRecord[]>(`${SELECT} WHERE "tenantId" = $1 AND "intentId" = ANY($2::text[]) ORDER BY "capturedAt", "id"`, t, [...intentIds]);
  }
  forThreads(t: string, threadIds: ReadonlyArray<string>): Promise<EvidenceRecord[]> {
    return this.db.$queryRawUnsafe<EvidenceRecord[]>(`${SELECT} WHERE "tenantId" = $1 AND "threadId" = ANY($2::text[]) ORDER BY "capturedAt", "id"`, t, [...threadIds]);
  }
  deleteRows(tx: TxHandle, t: string, ids: ReadonlyArray<string>): Promise<number> {
    return q(this.db, tx).$executeRawUnsafe(`DELETE FROM "evidence" WHERE "tenantId" = $1 AND "id" = ANY($2::text[])`, t, [...ids]);
  }
  pruneExpired(t: string, before: Date): Promise<number> {
    return this.db.$executeRawUnsafe(`DELETE FROM "evidence" WHERE "tenantId" = $1 AND "expiresAt" < $2`, t, before);
  }
}
```

`v2/services/phone/src/adapters/outbound/persistence/validated-version.repository.pg.ts`:

```ts
// v2/services/phone/src/adapters/outbound/persistence/validated-version.repository.pg.ts
import type { TxHandle } from '@jeeta/persistence';
import type { SqlClient } from '@jeeta/persistence-pg';
import type { ValidatedVersionRecord, ValidatedVersionRepository } from '../../../application/ports/validated-version.repository.port';
import { q } from './sql';

const COLS = ['id', 'tenantId', 'packageName', 'versionName', 'side', 'firstSeenAt', 'requiredTurns', 'canaryTurns', 'canarySuccesses', 'canaryWrongSends',
  'lastCountedTurnAt', 'validatedAt', 'validatedBy', 'fixturesRef', 'note'] as const;
const LIST = COLS.map((c) => `"${c}"`).join(', ');
const SELECT = `SELECT ${LIST} FROM "validated_app_versions"`;
const CASTS: Partial<Record<(typeof COLS)[number], string>> = { lastCountedTurnAt: '::timestamptz', validatedAt: '::timestamptz', validatedBy: '::text', fixturesRef: '::text', note: '::text' };

export class PgValidatedVersionRepository implements ValidatedVersionRepository {
  constructor(private readonly db: SqlClient) {}

  // A row is keyed (tenantId, packageName, side, versionName) (D324; plan 05's baseline unique index).
  async get(t: string, packageName: string, side: 'BUSINESS' | 'PROBE', versionName: string): Promise<ValidatedVersionRecord | null> {
    return (await this.db.$queryRawUnsafe<ValidatedVersionRecord[]>(
      `${SELECT} WHERE "tenantId" = $1 AND "packageName" = $2 AND "side" = $3 AND "versionName" = $4`, t, packageName, side, versionName))[0] ?? null;
  }
  async anyValidated(t: string, packageName: string, side: 'BUSINESS' | 'PROBE'): Promise<boolean> {
    const [r] = await this.db.$queryRawUnsafe<Array<{ yes: boolean }>>(
      `SELECT EXISTS (SELECT 1 FROM "validated_app_versions" WHERE "tenantId" = $1 AND "packageName" = $2 AND "side" = $3 AND "validatedAt" IS NOT NULL) AS yes`, t, packageName, side);
    return r?.yes ?? false;
  }
  async ensureSeen(tx: TxHandle, row: ValidatedVersionRecord): Promise<ValidatedVersionRecord> {
    const db = q(this.db, tx);
    await db.$executeRawUnsafe(
      `INSERT INTO "validated_app_versions" (${LIST}) VALUES (${COLS.map((c, i) => `$${i + 1}${CASTS[c] ?? ''}`).join(', ')})
       ON CONFLICT ("tenantId", "packageName", "side", "versionName") DO NOTHING`, ...COLS.map((c) => row[c]));
    const [r] = await db.$queryRawUnsafe<ValidatedVersionRecord[]>(
      `${SELECT} WHERE "tenantId" = $1 AND "packageName" = $2 AND "side" = $3 AND "versionName" = $4`, row.tenantId, row.packageName, row.side, row.versionName);
    if (!r) throw new Error('validated_app_versions row vanished');
    return r;
  }
  async countCanaryTurn(tx: TxHandle, t: string, id: string, turn: { success: boolean; wrongSend: boolean; at: Date }): Promise<void> {
    await q(this.db, tx).$executeRawUnsafe(
      `UPDATE "validated_app_versions" SET "canaryTurns" = "canaryTurns" + 1, "canarySuccesses" = "canarySuccesses" + $3,
         "canaryWrongSends" = "canaryWrongSends" + $4, "lastCountedTurnAt" = $5 WHERE "tenantId" = $1 AND "id" = $2`,
      t, id, turn.success ? 1 : 0, turn.wrongSend ? 1 : 0, turn.at);
  }
  async validate(tx: TxHandle, t: string, id: string, v: { at: Date; by: string; fixturesRef: string | null; note: string | null }): Promise<boolean> {
    return (await q(this.db, tx).$executeRawUnsafe(
      `UPDATE "validated_app_versions" SET "validatedAt" = $3, "validatedBy" = $4, "fixturesRef" = $5::text, "note" = $6::text
       WHERE "tenantId" = $1 AND "id" = $2 AND "validatedAt" IS NULL`, t, id, v.at, v.by, v.fixturesRef, v.note)) === 1;
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.contract.config.cjs test/contracts/phone-repositories.pg.contract.spec.ts && pnpm exec tsc -b services/phone`
Expected: `Tests: 36 passed, 36 total` (18 cases × `[memory]` and `[postgres]`; the side-keyed version case proves the conflict target `("tenantId", "packageName", "side", "versionName")` against plan 05's unique index, D324); `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/adapters/outbound/persistence v2/services/phone/test/contracts/phone-repositories.pg.contract.spec.ts \
  && git commit -m "feat(v2-phone): add the Postgres repositories of the messaging tables, proven by the shared suite"
```

### Task 13: The fenced device lease

**Files:**
- Create: `v2/services/phone/src/application/lease/device-lease.ts`
- Test: `v2/services/phone/src/application/lease/device-lease.spec.ts`

**Interfaces:**
- Consumes: `Clock`, `Scheduler`, `TimerHandle`, `FakeClock` from `@jeeta/kernel`; `LeaseGuard`, `LeaseHolder`, `LEASE_HOLD_MS` from `@jeeta/contracts`; `leaseOutranks` (Task 5).
- Produces: `interface LeaseGrant extends LeaseGuard { readonly holder: LeaseHolder; readonly intentId: string | null; readonly jobId: string | null; readonly acquiredAtMs: number; expiresAtMs(): number; renew(): boolean; release(): void; preemptRequested(): boolean; enterIrreversible(): void; leaveIrreversible(): void }`; `interface LeaseView { holder: LeaseHolder; intentId: string | null; token: string; sinceMs: number; ageMs: number }`; `class DeviceLease { constructor(deps: { clock: Clock; scheduler: Scheduler; bootId: string }); tryAcquire(req: { holder: LeaseHolder; intentId?: string | null; jobId?: string | null }): LeaseGrant | null; current(): LeaseView | null; oldestUnreleased(): LeaseView | null }`; `LEASE_STUCK_GRACE_MS = 10_000`.

Spec §7.5 "Tek ekran = tek cihaz kirası" and "Çit jetonunu adaptör denetler", D187: one lease per device, in memory (the
phone must work while Postgres is down), token `"<bootId>:<n>"` with `n` counting acquisitions in this process, an
`AbortController` per grant aborted at expiry, release or preemption. A guard whose grant expired is stale: every
device-mutating adapter call refuses it (`LEASE_STALE`), so a flow stuck in an Appium call cannot land its
`setValue` in another customer's chat after the lease moved on. A higher holder never takes the device out from under a
running step: it raises `preemptRequested()`, which the running flow checks at its next step boundary — and which stays
false while the flow is between `TAP_INTENDED` and the end of `VERIFY_BUBBLE` (`enterIrreversible`/`leaveIrreversible`).
`REPLY` renews while `VERIFYING`, `MANUAL` per input. `oldestUnreleased()` feeds `phone.lease:<dev>` (down when a grant
is held — or expired without being released — longer than its hold + 10 s: a flow that ignores its abort signal).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/lease/device-lease.spec.ts`:

```ts
// v2/services/phone/src/application/lease/device-lease.spec.ts — Review Focus 1.
import { FakeClock } from '@jeeta/kernel';
import { DeviceLease } from './device-lease';

const make = () => { const clock = new FakeClock(); return { clock, lease: new DeviceLease({ clock, scheduler: clock, bootId: 'boot' }) }; };

describe('DeviceLease (spec §7.5, D187)', () => {
  it('one holder at a time; tokens count up per acquisition', () => {
    const { lease } = make();
    const a = lease.tryAcquire({ holder: 'REPLY', intentId: 'i1' });
    expect(a?.token).toBe('boot:1');
    expect(lease.tryAcquire({ holder: 'RECONCILE' })).toBeNull();
    a?.release();
    expect(lease.tryAcquire({ holder: 'RECONCILE' })?.token).toBe('boot:2');
  });

  it('an expired grant\'s guard is stale and its signal aborted; the device is free for the next holder', async () => {
    const { clock, lease } = make();
    const a = lease.tryAcquire({ holder: 'PROBE' });
    expect(a?.isCurrent()).toBe(true);
    await clock.advance(30_000);
    expect(a?.isCurrent()).toBe(false);
    expect(a?.signal.aborted).toBe(true);
    const b = lease.tryAcquire({ holder: 'REPLY' });
    expect(b?.isCurrent()).toBe(true);
    expect(a?.isCurrent()).toBe(false);
  });

  it('a higher holder raises preemption at the next step boundary, never inside the irreversible section', () => {
    const { lease } = make();
    const reply = lease.tryAcquire({ holder: 'REPLY', intentId: 'i1' });
    reply?.enterIrreversible();
    expect(lease.tryAcquire({ holder: 'RECOVERY' })).toBeNull();
    expect(reply?.preemptRequested()).toBe(false);
    reply?.leaveIrreversible();
    expect(reply?.preemptRequested()).toBe(true);
    reply?.release();
    expect(lease.tryAcquire({ holder: 'RECOVERY' })?.holder).toBe('RECOVERY');
  });

  it('a lower holder never preempts', () => {
    const { lease } = make();
    const reply = lease.tryAcquire({ holder: 'REPLY' });
    expect(lease.tryAcquire({ holder: 'PROBE' })).toBeNull();
    expect(reply?.preemptRequested()).toBe(false);
  });

  it('renew extends the hold from now; a released grant cannot renew', async () => {
    const { clock, lease } = make();
    const a = lease.tryAcquire({ holder: 'REPLY' });
    await clock.advance(100_000);
    expect(a?.renew()).toBe(true);
    await clock.advance(100_000);
    expect(a?.isCurrent()).toBe(true);
    a?.release();
    expect(a?.renew()).toBe(false);
    expect(a?.signal.aborted).toBe(true);
  });

  it('reports the holder and age, and an expired grant nobody released as the oldest unreleased', async () => {
    const { clock, lease } = make();
    const a = lease.tryAcquire({ holder: 'K2_CHECK' });
    await clock.advance(5_000);
    expect(lease.current()).toMatchObject({ holder: 'K2_CHECK', ageMs: 5_000, token: 'boot:1' });
    await clock.advance(20_000);
    expect(lease.current()).toBeNull();
    expect(lease.oldestUnreleased()).toMatchObject({ holder: 'K2_CHECK', ageMs: 25_000 });
    a?.release();
    expect(lease.oldestUnreleased()).toBeNull();
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/lease`
Expected: FAIL with `Cannot find module './device-lease'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/application/lease/device-lease.ts`:

```ts
// v2/services/phone/src/application/lease/device-lease.ts — spec §7.5 "cihaz kirası" and "çit jetonu"; D187.
import type { Clock, Scheduler, TimerHandle } from '@jeeta/kernel';
import { LEASE_HOLD_MS, type LeaseGuard, type LeaseHolder } from '@jeeta/contracts';
import { leaseOutranks } from '../../domain/lease/priority';

/** phone.lease:<dev> is down when a grant is unreleased this long past its hold (contracts §6.5(f)). */
export const LEASE_STUCK_GRACE_MS = 10_000;

export interface LeaseGrant extends LeaseGuard {
  readonly holder: LeaseHolder;
  readonly intentId: string | null;
  readonly jobId: string | null;
  readonly acquiredAtMs: number;
  expiresAtMs(): number;
  /** Extends the hold by the holder's LEASE_HOLD_MS from now (REPLY while VERIFYING, MANUAL per input). */
  renew(): boolean;
  release(): void;
  /** A higher holder is waiting: yield at the next step boundary. Always false inside the irreversible section. */
  preemptRequested(): boolean;
  enterIrreversible(): void;
  leaveIrreversible(): void;
}
export interface LeaseView { holder: LeaseHolder; intentId: string | null; token: string; sinceMs: number; ageMs: number }

interface Live {
  grant: LeaseGrant;
  controller: AbortController;
  timer: TimerHandle | null;
  expiresAtMs: number;
  current: boolean;
  released: boolean;
  preempt: boolean;
  irreversible: boolean;
}

export class DeviceLease {
  private n = 0;
  private live: Live | null = null;
  private readonly unreleased = new Set<Live>();

  constructor(private readonly deps: { clock: Clock; scheduler: Scheduler; bootId: string }) {}

  tryAcquire(req: { holder: LeaseHolder; intentId?: string | null; jobId?: string | null }): LeaseGrant | null {
    const cur = this.live;
    if (cur && cur.current) {
      if (leaseOutranks(req.holder, cur.grant.holder)) cur.preempt = true;
      return null;
    }
    const controller = new AbortController();
    const now = this.deps.clock.monotonicMs();
    const token = `${this.deps.bootId}:${++this.n}`;
    const self = this;
    const state: Live = { grant: undefined as unknown as LeaseGrant, controller, timer: null, expiresAtMs: now + LEASE_HOLD_MS[req.holder], current: true, released: false, preempt: false, irreversible: false };
    const end = (reason: string): void => {
      if (!state.current) return;
      state.current = false;
      state.timer?.cancel();
      controller.abort(new Error(reason));
      if (self.live === state) self.live = null;
    };
    const arm = (): void => {
      state.timer?.cancel();
      state.timer = self.deps.scheduler.setTimeout(() => end('LEASE_EXPIRED'), Math.max(0, state.expiresAtMs - self.deps.clock.monotonicMs()));
    };
    state.grant = {
      token, signal: controller.signal, holder: req.holder, intentId: req.intentId ?? null, jobId: req.jobId ?? null, acquiredAtMs: now,
      isCurrent: () => state.current && !controller.signal.aborted,
      expiresAtMs: () => state.expiresAtMs,
      renew: () => {
        if (!state.current) return false;
        state.expiresAtMs = self.deps.clock.monotonicMs() + LEASE_HOLD_MS[req.holder];
        arm();
        return true;
      },
      release: () => { state.released = true; self.unreleased.delete(state); end('LEASE_RELEASED'); },
      preemptRequested: () => state.preempt && !state.irreversible,
      enterIrreversible: () => { state.irreversible = true; },
      leaveIrreversible: () => { state.irreversible = false; },
    };
    this.live = state;
    this.unreleased.add(state);
    arm();
    return state.grant;
  }

  current(): LeaseView | null {
    const s = this.live;
    return s && s.current ? this.view(s) : null;
  }

  oldestUnreleased(): LeaseView | null {
    let oldest: Live | null = null;
    for (const s of this.unreleased) if (oldest === null || s.grant.acquiredAtMs < oldest.grant.acquiredAtMs) oldest = s;
    return oldest ? this.view(oldest) : null;
  }

  private view(s: Live): LeaseView {
    return { holder: s.grant.holder, intentId: s.grant.intentId, token: s.grant.token, sinceMs: s.grant.acquiredAtMs, ageMs: this.deps.clock.monotonicMs() - s.grant.acquiredAtMs };
  }
}
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/lease && pnpm exec tsc -b services/phone`
Expected: `Tests: 6 passed, 6 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/lease && git commit -m "feat(v2-phone): add the fenced in-memory device lease with step-boundary preemption"
```

### Task 14: The send fence, the conversation client and the thread-key hasher (outbound adapters)

**Files:**
- Create: `v2/services/phone/src/adapters/outbound/bus/send-fence.bus-adapter.ts`, `v2/services/phone/src/adapters/outbound/bus/conversation-client.bus-adapter.ts`, `v2/services/phone/src/adapters/outbound/crypto/thread-key-hasher.adapter.ts`
- Test: `v2/services/phone/src/adapters/outbound/bus/send-fence.bus-adapter.spec.ts`, `v2/services/phone/src/adapters/outbound/bus/conversation-client.bus-adapter.spec.ts`, `v2/services/phone/src/adapters/outbound/crypto/thread-key-hasher.adapter.spec.ts`

**Interfaces:**
- Consumes: `CommandBus`, `MessageBus`, `InMemoryBus`, `InMemoryBusNetwork` from `@jeeta/bus`; `BusCommandClient` from `@jeeta/test-kit` (re-export of `@jeeta/bus-nats`, contracts §3.8); `SEND_PERMIT_TIMEOUT_MS`, `SendsHaltedValueSchema`, `SendPermitAnswer`, `SendPermitPort`, `SendsHaltedPort`, `ContactAddress`, `AppError` from `@jeeta/contracts`; `parseKeyRing`, `hmacSha256Hex` from `@jeeta/crypto` (contracts §3.6); `SERVICE_ACTOR` (Task 10); `ConversationClient`, `ThreadKeyHasher` (Task 10).
- Produces: `class BusSendPermit implements SendPermitPort { constructor(commands: CommandBus) }`, `class KvSendsHalted implements SendsHaltedPort { constructor(bus: Pick<MessageBus, 'kvGet'>) }`; `class BusConversationClient implements ConversationClient { constructor(commands: CommandBus) }`; `class RingThreadKeyHasher implements ThreadKeyHasher { constructor(keyRingSpec: string) }` (the content of `PHONE_SECRET_KEYS_FILE`).

The fence is contracts §4.4, identical in both channels: `SendsHaltedPort.read()` gives `'unreadable'` when the key is
absent, invalid or the bus is down (D100: nothing is sent then), and `SendPermitPort.check()` maps every non-answer —
timeout, an error reply, no responder, a disconnected bus — to `{ decision: 'timeout' }` within `SEND_PERMIT_TIMEOUT_MS`
(2 s). The phone asks with the actor `{ kind: 'service', id: 'phone' }` (contracts §2.1: a service-issued request never
carries the probe actor). `merge-contact` is sent with the key `merge:<weakContactId>` (D56) and the bus client's retry
budget (60 s, same key). The tombstone HMAC uses the phone's own key ring (spec §10.2, D40, D196): written with the
current key, looked up under every key of the ring.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/adapters/outbound/bus/send-fence.bus-adapter.spec.ts`:

```ts
// v2/services/phone/src/adapters/outbound/bus/send-fence.bus-adapter.spec.ts — contracts §4.4 (laws L8, L9).
import { RealScheduler, SystemClock, UuidV7Generator, RealSleeper, domainError, err, ok } from '@jeeta/kernel';
import { InMemoryBus, InMemoryBusNetwork } from '@jeeta/bus';
import { BusCommandClient } from '@jeeta/test-kit';
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import { BusSendPermit, KvSendsHalted } from './send-fence.bus-adapter';

const clock = new SystemClock();
const scheduler = new RealScheduler();
const net = new InMemoryBusNetwork();
const phone = new InMemoryBus({ service: 'phone', tenantId: DEFAULT_TENANT_ID, clock, scheduler, network: net });
const conversation = new InMemoryBus({ service: 'conversation', tenantId: DEFAULT_TENANT_ID, clock, scheduler, network: net });
const commands = new BusCommandClient(phone, { tenantId: DEFAULT_TENANT_ID, ids: new UuidV7Generator(clock), clock, sleeper: new RealSleeper(scheduler) });
const TURN = '01900000-0000-7000-8000-0000000000a1';
const ctx = { correlationId: '01900000-0000-7000-8000-0000000000c1', causationId: null };

describe('BusSendPermit (v2.conversation.q.send-permit)', () => {
  it('no responder is a timeout: nothing may be sent (contracts §4.4)', async () => {
    expect(await new BusSendPermit(commands).check(TURN, ctx)).toEqual({ decision: 'timeout' });
  });
  it('passes allow and deny through; an error reply is a timeout too', async () => {
    let answer: 'allow' | 'deny' | 'error' = 'allow';
    let actor: unknown = null;
    await conversation.handle('v2.conversation.q.send-permit', (req) => {
      actor = req.actor;
      if (answer === 'error') return Promise.resolve(err(domainError('COMMON_DB_UNAVAILABLE', 'down', { retriable: true })));
      return Promise.resolve(ok(answer === 'allow' ? { decision: 'allow' as const } : { decision: 'deny' as const, code: 'PAUSED' as const }));
    });
    const permit = new BusSendPermit(commands);
    expect(await permit.check(TURN, ctx)).toEqual({ decision: 'allow' });
    expect(actor).toEqual({ kind: 'service', id: 'phone' });
    answer = 'deny';
    expect(await permit.check(TURN, ctx)).toEqual({ decision: 'deny', code: 'PAUSED' });
    answer = 'error';
    expect(await permit.check(TURN, ctx)).toEqual({ decision: 'timeout' });
  });
});

describe('KvSendsHalted (v2-control/sendsHalted, D100)', () => {
  const value = (halted: boolean) => JSON.stringify({ halted, at: '2026-10-02T10:00:00.000Z', by: { kind: 'service', id: 'conversation' }, reason: null });
  it('absent is unreadable; a valid value is halted or running; garbage is unreadable', async () => {
    const halted = new KvSendsHalted(phone);
    expect(await halted.read()).toBe('unreadable');
    await conversation.kvPut('v2-control', 'sendsHalted', value(true));
    expect(await halted.read()).toBe('halted');
    await conversation.kvPut('v2-control', 'sendsHalted', value(false));
    expect(await halted.read()).toBe('running');
    await conversation.kvPut('v2-control', 'sendsHalted', '{"halted":"yes"}');
    expect(await halted.read()).toBe('unreadable');
  });
  it('a disconnected bus is unreadable, never "running"', async () => {
    phone.setConnected(false);
    expect(await new KvSendsHalted(phone).read()).toBe('unreadable');
    phone.setConnected(true);
  });
});
```

`v2/services/phone/src/adapters/outbound/bus/conversation-client.bus-adapter.spec.ts`:

```ts
// v2/services/phone/src/adapters/outbound/bus/conversation-client.bus-adapter.spec.ts — the only publisher of merge-contact (spec §6.3).
import { RealScheduler, SystemClock, UuidV7Generator, RealSleeper, ok } from '@jeeta/kernel';
import { InMemoryBus, InMemoryBusNetwork } from '@jeeta/bus';
import { BusCommandClient } from '@jeeta/test-kit';
import { DEFAULT_TENANT_ID } from '@jeeta/contracts';
import { BusConversationClient } from './conversation-client.bus-adapter';

describe('BusConversationClient.mergeContact', () => {
  it('sends merge-contact with the key merge:<weakContactId> and returns the surviving contact', async () => {
    const clock = new SystemClock(); const scheduler = new RealScheduler(); const net = new InMemoryBusNetwork();
    const phone = new InMemoryBus({ service: 'phone', tenantId: DEFAULT_TENANT_ID, clock, scheduler, network: net });
    const conversation = new InMemoryBus({ service: 'conversation', tenantId: DEFAULT_TENANT_ID, clock, scheduler, network: net });
    const seen: Array<{ key: string | null; data: unknown }> = [];
    await conversation.handle('v2.conversation.cmd.merge-contact', (req) => {
      seen.push({ key: req.idempotencyKey, data: req.data });
      return Promise.resolve(ok({ contactId: '01900000-0000-7000-8000-0000000000d2', outcome: 'MERGED' as const, movedTurns: 3 }));
    });
    const client = new BusConversationClient(new BusCommandClient(phone, { tenantId: DEFAULT_TENANT_ID, ids: new UuidV7Generator(clock), clock, sleeper: new RealSleeper(scheduler) }));
    const r = await client.mergeContact(
      { weakContactId: '01900000-0000-7000-8000-0000000000d1', strongAddress: { kind: 'PHONE_E164', value: '+905000000001' } },
      { correlationId: '01900000-0000-7000-8000-0000000000c1', causationId: null });
    expect(r).toEqual({ ok: true, value: { contactId: '01900000-0000-7000-8000-0000000000d2' } });
    expect(seen).toEqual([{ key: 'merge:01900000-0000-7000-8000-0000000000d1', data: { weakContactId: '01900000-0000-7000-8000-0000000000d1', strongAddress: { kind: 'PHONE_E164', value: '+905000000001' } } }]);
  });
});
```

`v2/services/phone/src/adapters/outbound/crypto/thread-key-hasher.adapter.spec.ts`:

```ts
// v2/services/phone/src/adapters/outbound/crypto/thread-key-hasher.adapter.spec.ts — spec §10.4 tombstones, D196.
import { RingThreadKeyHasher } from './thread-key-hasher.adapter';

const K1 = Buffer.alloc(32, 1).toString('base64');
const K0 = Buffer.alloc(32, 7).toString('base64');

describe('RingThreadKeyHasher', () => {
  it('hashes with the current key and offers every key of the ring for lookups', () => {
    const h = new RingThreadKeyHasher(`k1:${K1},k0:${K0}`);
    const cur = h.current('th-905000000001');
    expect(cur.keyId).toBe('k1');
    expect(cur.hex).toMatch(/^[0-9a-f]{64}$/);
    expect(h.all('th-905000000001').map((x) => x.keyId)).toEqual(['k1', 'k0']);
    expect(h.all('th-905000000001')[0]).toEqual(cur);
    expect(new RingThreadKeyHasher(`k0:${K0}`).current('th-905000000001').hex).toBe(h.all('th-905000000001')[1]?.hex);
    expect(h.current('th-905000000002').hex).not.toBe(cur.hex);
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/outbound/bus src/adapters/outbound/crypto`
Expected: FAIL with `Cannot find module './send-fence.bus-adapter'`, `'./conversation-client.bus-adapter'`, `'./thread-key-hasher.adapter'`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/adapters/outbound/bus/send-fence.bus-adapter.ts`:

```ts
// v2/services/phone/src/adapters/outbound/bus/send-fence.bus-adapter.ts — contracts §4.4, the fence's two reads.
import type { CommandBus, MessageBus } from '@jeeta/bus';
import { SEND_PERMIT_TIMEOUT_MS, SendsHaltedValueSchema, type SendPermitAnswer, type SendPermitPort, type SendsHaltedPort } from '@jeeta/contracts';
import { SERVICE_ACTOR } from '../../../application/core';

export class BusSendPermit implements SendPermitPort {
  constructor(private readonly commands: CommandBus) {}
  /** Never rejects; anything but an answer (timeout, error reply, no responder, bus down) is 'timeout'. */
  async check(turnId: string, ctx: { correlationId: string; causationId: string | null }): Promise<SendPermitAnswer> {
    try {
      const r = await this.commands.send('v2.conversation.q.send-permit', { turnId }, {
        correlationId: ctx.correlationId, causationId: ctx.causationId, actor: SERVICE_ACTOR, idempotencyKey: null, timeoutMs: SEND_PERMIT_TIMEOUT_MS,
      });
      return r.ok ? r.value : { decision: 'timeout' };
    } catch {
      return { decision: 'timeout' };
    }
  }
}

export class KvSendsHalted implements SendsHaltedPort {
  constructor(private readonly bus: Pick<MessageBus, 'kvGet'>) {}
  /** 'unreadable' when the key is absent, invalid, or the bus is down (D100: then nothing is sent). */
  async read(): Promise<'halted' | 'running' | 'unreadable'> {
    try {
      const entry = await this.bus.kvGet('v2-control', 'sendsHalted');
      if (entry === null) return 'unreadable';
      const parsed = SendsHaltedValueSchema.safeParse(JSON.parse(entry.value));
      if (!parsed.success) return 'unreadable';
      return parsed.data.halted ? 'halted' : 'running';
    } catch {
      return 'unreadable';
    }
  }
}
```

`v2/services/phone/src/adapters/outbound/bus/conversation-client.bus-adapter.ts`:

```ts
// v2/services/phone/src/adapters/outbound/bus/conversation-client.bus-adapter.ts — v2.conversation.cmd.merge-contact (phone only).
import { err, ok, type Result } from '@jeeta/kernel';
import type { CommandBus } from '@jeeta/bus';
import type { AppError, ContactAddress } from '@jeeta/contracts';
import { SERVICE_ACTOR } from '../../../application/core';
import type { ConversationClient } from '../../../application/ports/conversation-client.port';

export class BusConversationClient implements ConversationClient {
  constructor(private readonly commands: CommandBus) {}
  async mergeContact(input: { weakContactId: string; strongAddress: ContactAddress }, ctx: { correlationId: string; causationId: string | null }):
    Promise<Result<{ contactId: string }, AppError>> {
    const r = await this.commands.send('v2.conversation.cmd.merge-contact', input, {
      correlationId: ctx.correlationId, causationId: ctx.causationId, actor: SERVICE_ACTOR, idempotencyKey: `merge:${input.weakContactId}`,
    });
    return r.ok ? ok({ contactId: r.value.contactId }) : err(r.error);
  }
}
```

`v2/services/phone/src/adapters/outbound/crypto/thread-key-hasher.adapter.ts`:

```ts
// v2/services/phone/src/adapters/outbound/crypto/thread-key-hasher.adapter.ts — HMAC-SHA256 with PHONE_SECRET_KEYS_FILE's ring (D40).
import { hmacSha256Hex, parseKeyRing, type KeyRing } from '@jeeta/crypto';
import type { ThreadKeyHasher } from '../../../application/ports/thread-key-hasher.port';

export class RingThreadKeyHasher implements ThreadKeyHasher {
  private readonly ring: KeyRing;
  constructor(keyRingSpec: string) { this.ring = parseKeyRing(keyRingSpec); }
  current(conversationKey: string): { keyId: string; hex: string } {
    return { keyId: this.ring.current.id, hex: hmacSha256Hex(this.ring.current.key, conversationKey) };
  }
  all(conversationKey: string): ReadonlyArray<{ keyId: string; hex: string }> {
    return this.ring.all.map((k) => ({ keyId: k.id, hex: hmacSha256Hex(k.key, conversationKey) }));
  }
}
```

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/adapters/outbound/bus src/adapters/outbound/crypto && pnpm exec tsc -b services/phone`
Expected: `Tests: 6 passed, 6 total`; `tsc -b` prints nothing.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/adapters/outbound/bus v2/services/phone/src/adapters/outbound/crypto \
  && git commit -m "feat(v2-phone): add the send fence reads, the merge-contact client and the tombstone hasher"
```

