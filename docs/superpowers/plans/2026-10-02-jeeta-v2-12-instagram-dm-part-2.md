# Instagram DM Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The phone service answers Instagram direct messages on the owner's phone — customer messages read from the notification dump, replies typed after `TAP_INTENDED` into the chat opened from the inbox row that carried the message and verified in their bubble, message requests accepted on the operator's command — with every selector derived from recorded, sanitised dumps of the owner's own two accounts (never invented), the probe side running in Instagram Lite, the monitor's Instagram probe scenario running the canary (experiment 7), and the fallback drill (experiment 8) passed on the real app.

**Architecture:** Pure Instagram rules live in `services/phone/src/domain/apps/instagram-family/` (driver-data shape, thread and inbox parsers, notification rules, text fidelity) and are fed by data that a test generates from fixtures: the owner records each app once per version with a deny-by-default sanitising recorder in the experiments package, `test/recorded/derive.ts` turns the recording into `IgDriverData` and a Send chain, and a golden test keeps `src/domain/apps/<package>/{recorded-data,selectors}.ts` equal to that derivation. One `AppFlow` implementation (`application/flows/com.instagram.android/`) serves both roles — the business app searches its inbox, the probe app opens its one chat by `ig.me` — behind plan 11's ten-step runner; the monitor gets the phone probe port, its bus adapter and the `PhoneProbeScenario` (Instagram registered here, WhatsApp by plan 13), and the console gets the request-acceptance and canary buttons.

**Tech Stack:** Node 24.21.0, pnpm 12.8.1, TypeScript 6.0.3 (strict), zod 4.6.5, Jest 30.5.2 + `@swc/jest` 0.2.39; webdriverio 9.32.0, Appium 3.8.0 + `appium-uiautomator2-driver` 8.7.0, Android platform-tools 37.0.1, ADBKeyboard v2.4-dev; NATS through `@jeeta/bus` / `@jeeta/bus-nats` (`@nats-io/*` 3.4.0); console: React 18.3.1, Vitest 2.1.9, @testing-library/react 16.3.2. No new dependency and no database change (Prisma 7.10.0 schemas untouched: this plan has no migration).

**Spec:** `docs/superpowers/specs/2026-10-02-jeeta-v2-architecture-design.md` (sections §7.5 "Sürücüler, diyaloglar ve sürüm kapısı", "Prob hesapları", "Metin sadakati", "Kısıtlama ekranı", "Gelen mesaj", "Uzlaştırma", "Instagram yanıtı", device experiments 5–8; §7.8 "Konuşmalar" and "Telefon"; §8.4; §9.1 K3; §9.6; §10.3; §10.6; §13.1; §13.2 rule 8; §14 plan 12 row and "Sıralama notları"; milestone M3) and
`docs/v2/contracts.md` (§4.1 `CHANNEL_IMPLEMENTATIONS`, §4.6 probe token, §3.8 `findPersonalData` (C13-13's masked-word clause), §6.5(b) `app_accounts` / `validated_app_versions.fixturesRef`, §6.5(c) acceptance gate 9, §6.5(e) `DriverData` with C11-3, C11-5, C11-9, §6.5(h) `PACKAGE_PROFILE`, §6.5(i) recording sessions and the device lane, §6.6(e) `PhoneProbeClient`, §6.6(h) "Phone scenario" and "Failure classes", §7.3 routes `/api/phone/message-requests/accept` and `/api/monitor/probes/run`, D197, D236, D323–D337, §11 Toolchain)

**Depends on:** `2026-10-02-jeeta-v2-01a-foundation-workspace-libs.md`, `2026-10-02-jeeta-v2-01b-foundation-bus-persistence-infra.md` (all parts), `2026-10-02-jeeta-v2-01c-foundation-arch-testkit-ci.md` (X10 Send-tap detector, `pnpm scan:test-data`), `2026-10-02-jeeta-v2-03-monitor-service.md` (all parts), `2026-10-02-jeeta-v2-04-gateway-console.md`, `2026-10-02-jeeta-v2-05-phone-liveness-device-experiments.md` (both parts, with the owner's runs of experiments 2, 3, 5 — once with `--newline` — and 6 recorded in `docs/v2/device-experiments.md`), `2026-10-02-jeeta-v2-08-agent-service.md`, `2026-10-02-jeeta-v2-09-email-end-to-end.md` (the monitor's probe marker key, `RUN_DEADLINE_RESERVE_MS`, the console's conversation screens and `SCREEN_SUBJECTS`), `2026-10-02-jeeta-v2-10-operations-baseline.md` (both parts; `update.sh`), `2026-10-02-jeeta-v2-11-phone-messaging-core.md` (all four parts).

**Parts:** this plan is split in three files with this same header (PLAN-RULES 18): `2026-10-02-jeeta-v2-12-instagram-dm.md` holds Tasks 1–13 (the gate, the Instagram rules, the simulated phone, the flows, the recorder and the derivation); `2026-10-02-jeeta-v2-12-instagram-dm-part-2.md` holds Tasks 14–22 (request acceptance, the monitor's probe scenario, the console, the goal test, the owner's recording, the generated data and the production registration); `2026-10-02-jeeta-v2-12-instagram-dm-part-3.md` holds Tasks 23–32 (the real-app fallback drill, the canary and the owner's checks, the experiment-gated contingencies 25–31, the verification). Execute in number order, with the contingencies where their condition puts them: Tasks 25 and 26 right after Task 19 (they change what Task 20 records), Tasks 27–30 right after Task 22 (they change the registered flow), each only when Task 1's gate printed its `RUN` line; Task 31 only when Task 21's generator reports `DERIVE_LIST_WITHOUT_ID`.

## Global Constraints

- No selector, label, resource id, status wording or notification channel of Instagram is written by hand: production data is generated by Task 21 from the owner's recordings (Task 20); hand-written data is synthetic only (`test.synthetic:id/<name>`, labels starting `SYN-`, hyphenated identities no Instagram username can have) (spec §7.5 "Seçiciler veri olarak tutulur", §14 "Sıralama notları").
- Fixtures leave the machine only sanitised: deny by default (letters → `x`/`X`, digits → `0`, `+`, `.` and non-ASCII symbols → `*`), the run's tokens `JRC-<8 hex>-<2 digits>` kept, the two accounts replaced by `jeeta-self`/`Jeeta Self`/`jeeta-peer`/`Jeeta Peer`, conversation ids aliased `k<n>`, only operator-approved app wording kept; raw captures stay in `/var/lib/jeeta-phone/experiments/rec-ig-<run>/raw` (0700 directory, 0600 files) and `pnpm scan:test-data` runs before a fixture is committed (spec §10.6, PLAN-RULES 13).
- The Send button is tapped only by `src/adapters/outbound/apps/send-tap.ts`; `SEND_BUTTON_INSTAGRAM` / `SEND_BUTTON_INSTAGRAM_LITE` exist only in the generated `src/domain/apps/<package>/selectors.ts` (spec §13.2 rule 8, plan 01c X10).
- Instagram text is typed only after `TAP_INTENDED` (`textEntry: 'after-tap-intended'`), `VERIFY_TEXT` compares the field to the body exactly, and `VERIFY_BUBBLE` needs a delivery state `sent`, `delivered` or `read` (business app) or a settled bubble without a pending label (probe app) (spec §7.5 steps 7–8).
- A reply goes only into the chat opened from the inbox row that carries the conversation: more than one fitting row is `AMBIGUOUS_ROW`, none is `ROW_NOT_FOUND`, never a guess; the header's username is proven by `VERIFY_RECIPIENT` before anything is typed (spec §7.5 "Instagram yanıtı").
- `https://ig.me/m/<username>` is opened only by the probe app, with the username verified in the chat or profile header in the same flow (spec §7.5 "Prob hesapları").
- The screen classifier and the restriction detector read only frame nodes: the conversation list and the inbox list are message-list containers (C11-5); a restriction wording inside a bubble or an inbox preview never halts the app; on a frame it halts it ≥ 24 h (spec §7.5 "Kısıtlama ekranı").
- The login check claims a session only after reaching `CHAT_LIST` or `CHAT`; two inconclusive checks a minute apart record `loggedIn: false` (never a halt) (spec §7.5 "etkin denetim", B2 "≤ 35 dk").
- Instagram limits (contracts §4.1): `maxTextLength` 1,000 code points, `notAfterMs` 300,000, `maxSettleMs` 420,000; text fidelity refuses C0/C1 control characters other than `\n` and `\t`, and lone surrogates, as `FAILED{false, TEXT_FIDELITY}` — never changes the text (acceptance gate 9).
- A message request is never accepted automatically: only `v2.phone.cmd.accept-message-request` (operator) does, and only on a `MESSAGE_REQUEST` screen with a recorded accept control (spec §7.5, §7.8).
- Canary (D197): an unvalidated BUSINESS version sends only to its paired probe; validation after 100 counted probe turns for the first version of a package, 20 for a later one, turns ≥ 3 min apart, success ≥ 99 %, zero wrong sends; the probe turn times out after `PROBE_TURN_TIMEOUT_MS.PHONE` = 900,000 ms or `RUN_DEADLINE_RESERVE_MS` = 30,000 ms before the run deadline, polling `observe` every 5,000 ms (contracts §6.6(h)).
- Probe text = `PROBE_TRANSPORT_TEXT` / `PROBE_FULL_QUESTION_TEXT` + `' '` + `PRB:<runId>.<depth>.<sig16>`; it passes on `probeAckText(runId)` (transport) or `PROBE_FULL_EXPECTED_TOKEN` (full, any case) seen by the probe app (contracts §4.6, §6.6(h)); probe commands carry actor `{ kind: 'probe', id: runId }` and key `probe:<runId>` (D236, D56).
- Recording, the device drill and the canary touch the Meta apps: only after the owner's risk acceptance (spec §10.3), with `jeeta-phone` stopped for recording and drill so nothing else drives the phone; the device lane never runs in CI and fails, never skips, without its variables (spec §13.1).

## Review Focus

1. **A wrong chat is never written to.** Two inbox rows with one display name → `AMBIGUOUS_ROW`; a row that fits nobody → `ROW_NOT_FOUND`; a strong thread whose notification title is the username finds its row by its newest inbound text and the header's username is then proven — pinned by `inbox-parser.spec.ts` (Task 5), `instagram.flow.spec.ts` (Task 8) and the goal test (Task 19).
2. **A customer quoting Instagram's restriction wording never halts the business.** The wording inside a bubble or an inbox preview keeps `CHAT` / `CHAT_LIST`; on a frame node it is `RESTRICTION` — pinned by `thread-parser.spec.ts` (Task 4), `inbox-parser.spec.ts` (Task 5), `derive.spec.ts` (Task 13) and `recorded-conformance.spec.ts` (Task 21).
3. **No customer text, name, username or number reaches the repository.** Deny-by-default sanitising, aliasing and the final identity leak check — pinned by `sanitise-fixture.spec.ts` (Task 11) and `record-instagram.spec.ts` (Task 12).
4. **Appium dying mid-send on the real app.** Before `TAP_INTENDED` the same flow finishes on raw adb and sends exactly once; after it, `UNCONFIRMED` and nothing is typed — pinned by `instagram-fallback-drill.device.spec.ts` (Task 23; plan 11 Task 42 is the fixture-app twin).
5. **A probe failure is classed where it happened.** A dead probe account or app is `PROBE_SIDE` (K3 `unknown`, never `down`), a lease that never came is `DEFERRED`, only the business side is `SYSTEM_SIDE` — pinned by `phone-probe.scenario.spec.ts` (Task 16).

---

## Contract additions

Every block below is already in the merged `docs/v2/contracts.md` (third merge pass, D323–D337), in the place its
title names, merged with plan 13's overlapping additions where both wrote one (owners: D323 recording toolkit, D325
login check, D327 monitor phone probe, D328 flow targets, D336 canary control, D337 device lane, decision reader and the
masked-word clause — all this plan). The task in brackets only **verifies** its block is present and runs
`pnpm contracts:check` (exit 0); it inserts nothing. C12-11, C12-12, C12-13 and C12-14 are in the document marked
**Conditional** (D335): their contingency task, when its recorded condition holds, turns the block into the current
shape, removes the marker and (for a block under `v2/libs/contracts/src/`) runs `pnpm contracts:extract`.

**C12-1 — §6.5(e) the flow surface (C11-3): reply and read targets carry what an inbox without conversation ids needs; the "Sweep" bullet** [Task 7] (merged with plan 13's C13-5/C13-6, D328)

```ts
// v2/services/phone/src/application/flows/app-flow.ts (the targets; the rest of the file is plan 11 Task 19's AppFlow)
import type { ContactAddress } from '@jeeta/contracts';
// C12-1: ReplyTarget gains title and lastInboundText; ReadTarget gains lastInboundText. C13-6: ReadTarget gains expectTexts.
export interface ReplyTarget { recipient: ContactAddress; text: string; conversationKey: string; title?: string | null; lastInboundText?: string | null }
export interface ReadTarget {
  conversationKey: string; identity: ContactAddress | null; title: string | null; lastInboundText?: string | null;
  /** C13-6: for a weak thread (no identity), the normalised texts of its newest inbound rows; a driver that finds the
   *  chat by its title opens it only when the chat shows them (a display name is never proof, spec §7.5). */
  expectTexts?: readonly string[];
}
```

The runner's `OPEN_THREAD` passes the thread's `lastTitle` and the text of the observation being answered
(`replyToMessageKey`); every `openForRead` caller passes the thread's newest inbound observation text
(`ObservedMessageRepository.newestInbound`, plan 11's `observed-message.repository.port.ts`), and for a weak thread its
newest inbound texts (at most three) as `expectTexts` (plan 13). A chat-list row without a conversation key stands for
the single non-group thread of the account whose `lastTitle` equals the row's title (none or several, or a title
repeated on the screen: the row is skipped), and is read only when the opened chat proves the thread — its identity
equals the thread's, or, for a weak thread, the chat shows every one of the thread's newest inbound texts (plan 13);
otherwise nothing is ingested and the journal row is `RECONCILE_READ FAILED TITLE_MISMATCH`. This plan adds
`lastInboundText` and the identity proof; plan 13 adds `expectTexts` and the weak-thread proof.

**C12-2 — §6.5(e) "Restriction and login": the active login check, one rule for every app** [Task 10] (D325; plan 13's C13-7 replaced by it)

`AppWatch.loginTick` launches the app, walks to its chat list with `flow.openChatList(io)` and records
`loggedIn: true` only when the screen is then `CHAT_LIST` or `CHAT`; `LOGIN` → halt `LOGGED_OUT`, `RESTRICTION` →
halt `TEMPORARY_BLOCK`; any other end screen is inconclusive: the check is repeated at the next `phone.login-check`
tick (the account is not marked as used), and `LOGIN_MISSES_FOR_LOGGED_OUT` = 2 inconclusive checks in a row record
`loggedIn: false` (`phone.app-state-changed{LOGIN}`; `phone.app` down) without a halt (spec B2 "≤ 35 dk").

**C12-3 — §6.5(b), after the `validated_app_versions` model: the recorded fixtures of an app version (`validated_app_versions.fixturesRef`), the layout of every app** [Task 12] (D323; plan 13's C13-2 layout folded in)

`v2/services/phone/test/fixtures/<package>/<versionName>/` holds, per recording: `manifest.json`, one
`<capture>.appium.xml` and one `<capture>.uiautomator.xml` per screen, and one `notif-<case>.txt` per notification
case — all sanitised. `manifest.json` of an Instagram-family recording:

```ts
// v2/experiments/phone/src/rec/manifest.ts — manifest.json of an Instagram-family recording (C12-3; written by `rec-ig`,
// read by v2/services/phone/test/recorded/manifest.ts as a strict zod schema). A WhatsApp-family recording (`rec-wa`,
// plan 13) writes the same header fields (schema … runId, approvedLabels) with its own packageName, and plan 13's
// `WaManifest` part (marker → the run's tokens, identities, screens, notifications, unrecorded, roles) instead of
// captures / notifications / statusLabels (D323).
interface RecordingManifest {
  schema: 1;
  packageName: 'com.instagram.android' | 'com.instagram.lite';
  versionName: string; role: 'BUSINESS' | 'PROBE'; userId: number;      // the Android user the app ran in
  recordedOn: string;                                                    // YYYY-MM-DD
  device: { model: string; androidVersion: string }; runId: string;      // 8 hex digits; tokens are JRC-<runId>-<nn>
  captures: Array<{
    name: string; screenClass: 'CHAT' | 'CHAT_LIST' | 'MESSAGE_REQUEST' | 'PROFILE' | 'SETTINGS_SENSITIVE' | 'OTHER';
    appium: string; uiautomator: string;
    tokens: Array<{ token: string; direction: 'INBOUND' | 'OUTBOUND' }>;
    anchors: Array<{ name: 'directEntry' | 'requestsEntry' | 'folder' | 'threadHeader' | 'send' | 'acceptButton';
      index: number; resourceId: string; className: string; bounds: string }>;   // index: document order below <hierarchy>
    compose: { index: number } | null;                                   // the focused text field
  }>;
  notifications: Array<{ name: string; case: 'REQUEST' | 'TEXT' | 'TEXT_SECOND' | 'PHOTO' | 'REACTION' | 'CALL' | 'VOICE' | 'TEXT_LAST'; file: string; token: string | null }>;
  statusLabels: Record<string, 'clock' | 'sent' | 'delivered' | 'read' | 'failed'>;
  approvedLabels: string[];                                              // app wording kept verbatim by the sanitiser
}
```

Placeholders: `jeeta-self` / `Jeeta Self` (the recorded account), `jeeta-peer` / `Jeeta Peer` (its counterpart); a
WhatsApp recording replaces numbers instead, by reserved numbers of the same shape (§6.5(i) "Recording sessions").
The generated modules of a package are `v2/services/phone/src/domain/apps/<package>/recorded-data.ts`
(`INSTAGRAM_DATA` / `INSTAGRAM_LITE_DATA: IgDriverData`) and `v2/services/phone/src/domain/apps/<package>/selectors.ts` (`INSTAGRAM_PACKAGE`,
`SEND_BUTTON_INSTAGRAM` / `INSTAGRAM_LITE_PACKAGE`, `SEND_BUTTON_INSTAGRAM_LITE`) — for WhatsApp
`src/domain/apps/<package>/driver-spec.generated.ts` (`W4B_DRIVER_SPEC` / `WA_DRIVER_SPEC`) and the same `selectors.ts`
(`W4B_PACKAGE` + `SEND_BUTTON_W4B` / `WA_PACKAGE` + `SEND_BUTTON_WA`) — written only by
`UPDATE_DRIVER_DATA=1 pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/recorded/generate-driver-data.spec.ts`
(D323; a golden test keeps them equal to the derivation). The code-location table row "Phone app drivers" (§9.3) names
both layouts. The one sanitiser of every recording is `v2/experiments/phone/src/rec/sanitise-fixture.ts`; plan 05's
`lib/sanitize.ts` (value shapes for the experiment reports) is not reused for fixtures (Task 11).

**C12-4 — §6.5(i) "Recording sessions and the device lane": the recording command and the device lane's variables** [Tasks 12, 23] (D323, D337; merged with plan 13's C13-1, C13-11)

`node dist/run.js rec-ig business|probe [--cases photo,reaction,call,voice] [--package <pkg>] [--user <n>]` (as
`jeeta-phone`, after `requireRiskAccepted`, with `jeeta-phone.service` stopped; plan 13 adds `rec-wa business|probe
[--package <pkg>]` to the same toolkit). Raw captures stay under `/var/lib/jeeta-phone/experiments/rec-<ig|wa>-<runId>/raw`
(0700/0600). Variables read only by `rec-ig`, typed for the run, never stored: `EXP_BUSINESS_IG_USERNAME`,
`EXP_PROBE_IG_USERNAME` (plan 05), `EXP_BUSINESS_IG_NAME`, `EXP_PROBE_IG_NAME` (the two display names, so the sanitiser
can replace them); `rec-wa` asks for the two numbers the same way. The phone package's test variables:
`RECORDED_FIXTURES_ROOT` (default `test/fixtures`), `UPDATE_DRIVER_DATA` (`1` rewrites the generated modules),
`DEVICE_EXPERIMENTS_MD` (default `docs/v2/device-experiments.md`; also read by `tools/experiments-gate/decisions.mjs`,
the one reader of recorded decisions — the newest recorded line of a key wins, a real value over an earlier
`not-run` — that every plan's experiment gate uses, D337). The device lane (this plan's Task 23 owns it; plan 13 adds its
specs): `v2/services/phone/jest.device.config.cjs` runs `test/device/**/*.device.spec.ts` with
`pnpm --filter @jeeta/phone test:device` on the owner's phone only, never in CI; it fails, never skips, without its
variables; the unit lane ignores `.device.spec.ts`. Variables: plan 11's `PHONE_TEST_SERIAL`, `PHONE_TEST_APPIUM_URL`,
`PHONE_TEST_ADB_BIN`, `PHONE_TEST_ADB_PORT`; Instagram's `DRILL_RISK_CHECKED` (`yes`), `DRILL_BUSINESS_IG`,
`DRILL_PROBE_IG`, `DRILL_PROBE_USER` (the probe app's Android user, default `0`); WhatsApp's `PHONE_TEST_BUSINESS`,
`PHONE_TEST_PROBE` (plan 13). Each spec demands only its own channel's variables.

**C12-5 — §6.5(e) the Instagram driver data (phone-internal, recorded per version)** [Task 13] (D329)

`IgDriverData extends DriverData { ig: IgData }` (`src/domain/apps/instagram-family/ig-data.ts`): bubble text
signatures, the direction rule (`text-signature` | `row-signature` | `geometry`), status labels → delivery (a label
also matches when followed by a space and a changing tail), the empty compose texts, `sentWhenNoPendingIndicator`
(PROBE only), the inbox signatures (BUSINESS), the folders, and the notification rules (`dmChannelIds`,
`requestChannelIds`, `keyField: 'shortcut' | 'tag' | 'key'` = `D-NOTIF-STABLE-ID-IG`, `identityField`,
`textPrefixedWithTitle`, anchored patterns of app-generated texts). Conversation keys are `ig:<value of keyField>`.
Selectors a flow may use: `composeField`, `messageList`, `headerTitle`, `headerUsername`, `threadHeader`,
`profileUsername`, `directEntry`, `requestsEntry`, `acceptButton` — never a Send button.

**C12-6 — §6.5(c) `v2.phone.cmd.accept-message-request` names the thread by id or by conversation key** [Task 14] (D326; the union is in the `// v2/libs/contracts/src/phone/schemas.ts` block)

```ts
/** C12-6: the console names the thread by the conversation's gateway key (it never holds a phone thread id). */
export const PhoneAcceptMessageRequestRequestSchema = z.union([
  z.strictObject({ appAccountId: z.uuidv7(), threadId: z.uuidv7() }),
  z.strictObject({ appAccountId: z.uuidv7(), conversationKey: z.string().min(1).max(200) }),
]);
```

The job (`phone.accept-message-request`, dedup `accept:<threadId>`) always carries the resolved `threadId`.
`ConversationView.gatewayThreadKey` is the phone's `conversationKey` and `channelAccountId` its `appAccountId`.

**C12-7 — §6.6(e) the monitor's `PhoneProbeClient` observation** [Task 15] (= plan 13's C13-9, one block; owner this plan, D327)

```ts
/** phone-probe.port.ts — over CommandBus: v2.phone.cmd.probe-send (key probe:<runId>, D56) and v2.phone.q.probe-observe.
 *  Plans 12 C12-7 = 13 C13-9 (owner plan 12 Task 15, D327): `observe` also returns the two fields probe-observe already
 *  answers. `intentFailureCode` is the probe intent's `outcomeCode` when it is FAILED or UNCONFIRMED, else null. */
export interface PhoneProbeObservation {
  intentState: IntentState | null;
  intentFailureCode: string | null;          // FAILED or UNCONFIRMED probe intent only
  businessObservedAt: Date | null;
  replies: Array<{ text: string; observedAt: Date }>;
  /** C13-9: the business account's reply intent (null while none). */
  businessReply: { state: IntentState; outcomeCode: string | null } | null;
  /** C13-9: the probe app is installed, logged in and its version validated (PROBE side). */
  probeSideHealthy: boolean;
}
export interface PhoneProbeClient {
  send(input: { runId: string; channel: 'WHATSAPP' | 'INSTAGRAM'; depth: ProbeDepth; text: string }): Promise<Result<{ intentId: string }, AppError>>;
  observe(runId: string): Promise<Result<PhoneProbeObservation, AppError>>;
}
```

**C12-8 — §6.6(h) the "Phone scenario" bullet** [Task 16] (merged with plan 13's C13-10 into one bullet; owner this plan, D327)

One class `PhoneProbeScenario(kind: 'WHATSAPP' | 'INSTAGRAM', deps)` in
`services/monitor/src/application/probes/phone-probe.scenario.ts`, registered per kind by `PHONE_PROBE_KINDS` in
`services/monitor/src/composition/phone-probes.ts` (`INSTAGRAM` by plan 12, `WHATSAPP` appended by plan 13). READY iff
`targets.phone[kind]` has a BUSINESS and a PROBE account and the marker key signs a token. Text =
`PROBE_TRANSPORT_TEXT` / `PROBE_FULL_QUESTION_TEXT` + `' '` + `imToken(runId, depth, probeIdentity, businessIdentity)`;
`PhoneProbeClient.send` (single turn); poll `observe` every 5 s until `PROBE_TURN_TIMEOUT_MS.PHONE` after the send or
`RUN_DEADLINE_RESERVE_MS` before the run's deadline, whichever is first; pass (steps `monitor.probe-reply-seen` OK,
`monitor.probe-reply-verified` OK) when a reply the probe app observed contains `probeAckText(runId)` (transport, D88) or `PROBE_FULL_EXPECTED_TOKEN` case-insensitive (full). Otherwise:
probe-send refused `PHONE_PROBE_ACCOUNT_MISSING` → `PROBE_SIDE PROBE_ACCOUNT_UNAVAILABLE`; `PHONE_RISK_NOT_ACCEPTED` →
`PROBE_SIDE PROBE_INTERNAL`; any other refusal or an unreachable phone service → `SYSTEM_SIDE DEVICE_UNAVAILABLE`; the
probe intent `FAILED{INTENT_EXPIRED}` or still `QUEUED` at the deadline → `DEFERRED`; `FAILED{DEVICE_UNAVAILABLE}` →
`SYSTEM_SIDE DEVICE_UNAVAILABLE`; any other `FAILED` → `PROBE_SIDE PROBE_SEND_FAILED` at once; at the deadline: never
observed by the business and the probe intent `UNCONFIRMED` → `PROBE_SIDE PROBE_SEND_FAILED`, still
`RUNNING`/`VERIFYING` or no observation at all → `SYSTEM_SIDE DEVICE_UNAVAILABLE`, else not observed → `SYSTEM_SIDE
INBOUND_NOT_SEEN`; observed (`businessObservedAt` or a `phone.im-inbound-observed` hop of the run) with replies but none
matching → `SYSTEM_SIDE WRONG_CONTENT`; observed without a reply and `probeSideHealthy = false` → `PROBE_SIDE
PROBE_ACCOUNT_UNAVAILABLE`; observed without a reply → `SYSTEM_SIDE NO_REPLY`.

**C12-9 — §7.3 the console screens' subjects** [Tasks 14, 18] (D336: the Telefon screen's per-account button is this plan's; the board's "Kanarya: 20 tur" / "Kanarya: 100 tur" are plan 13's, C13-12)

The conversation screen also calls `v2.phone.cmd.accept-message-request` (route `POST /api/phone/message-requests/accept`,
already in §7.3); the Telefon screen also calls `v2.monitor.cmd.run-probe` (route `POST /api/monitor/probes/run`) with
`{ kind: <account channel>, depth: 'transport', count: min(100, max(1, requiredTurns − canaryTurns)) }` (an unknown
version row counts as 100 required turns).

**C12-10 — §6.5(e) "Restriction and login": the restriction wording of Instagram (seeded, unverified)** [Task 13] (D331)

`IG_RESTRICTION_TEXTS = ['Try Again Later', 'We limit how often you can do certain things']` — from the research
notes, not recorded (a restriction cannot be provoked on purpose). Matched case-insensitively as substrings of frame
texts only. The first real restriction screen seen in production is recorded (runbook §6) and replaces them.

**C12-11 — §6.5(h) the Instagram probe in a work profile, and §6.5(e)'s registry/`createFlowIo` bullet** [Task 26, only when `D-IG-PROBE-APP` = `work-profile`] (in the document marked **Conditional**, D335; version rows already kept per side, D324)

```ts
/** C12-11 (only under D-IG-PROBE-APP = work-profile, spec §7.5 "Prob hesapları"): the Instagram PROBE account runs in
 *  a managed work profile — the business app's package in another Android user. Everywhere else the role is the
 *  package's. */
export function accountRoleOf(packageName: PhonePackage, androidUserId: number): 'BUSINESS' | 'PROBE' {
  return packageName === 'com.instagram.android' && androidUserId !== 0 ? 'PROBE' : PACKAGE_PROFILE[packageName].role;
}
```

`AppFlowRegistry.get(accountPackage, role?)` (role defaults to the package's); `createFlowIo({ serial, guard, adb, ui, stepTimeoutMs, callTimeoutMs, data, androidUserId })`
starts apps with `am start --user <id>` when the id is not 0.

**C12-12 — §6.5(e) typing options of the flow surface** [Tasks 27 and 28, only under their conditions] (in the document marked **Conditional**, D335)

`AppFlow.typeOnRawAdb?: boolean` (Task 27, `D-SETVALUE-EXACT-IG` = `no`: the runner switches to raw adb before the
send fence — a failed switch is `FAILED{FLOW_ABORTED, UI_STEP_FAILED}`, nothing committed — and step 7 types with
ADBKeyboard); `AppFlow.keyAfterTyping?: 'KEYCODE_MOVE_END'` and `FlowKey` gains `'KEYCODE_MOVE_END'` (Task 28,
`D-SETVALUE-ENABLES-SEND-IG` = `no` | `unclear`).

**C12-13 — §4.1 Instagram's text limit** [Task 29, only when `D-MAX-TEXT-IG` < 1000] (in the document marked **Conditional**, D335)

`CHANNEL_IMPLEMENTATIONS['INSTAGRAM/phone'].capabilities.maxTextLength` = the recorded `D-MAX-TEXT-IG`.

**C12-14 — §6.3(e) and D167: the notice appendix on a channel where a line feed sends** [Task 30, only when `D-NEWLINE-SENDS-IG` = `yes`] (in the document marked **Conditional**, D335)

```ts
/** Spec §7.3 notice rule; C12-14: on a channel whose line feed sends (Instagram under D-NEWLINE-SENDS-IG = yes) the
 *  appendix is joined with a space instead. */
export const NOTICE_LINE_BREAK: Readonly<Record<ChannelKind, string>> = { EMAIL: '\n', WHATSAPP: '\n', INSTAGRAM: ' ' };
export function noticeAppendix(kind: NoticeKind | null, s: NoticeSettings, br = '\n'): string {
  if (kind === null) return '';
  if (kind === 'AI_NOTICE') return `${br}${br}${s.aiNoticeText}${s.privacyNoticeUrl ? `${br}${s.privacyNoticeUrl}` : ''}`;
  return s.privacyNoticeUrl ? `${br}${br}${s.privacyNoticeUrl}` : '';
}
export function maxReplyLength(maxTextLength: number, s: NoticeSettings, br = '\n'): number {
  return Math.max(0, maxTextLength - textLength(noticeAppendix('AI_NOTICE', s, br)));
}
```

---

## File map

| File | Responsibility | Task |
|---|---|---|
| `v2/tools/experiments-gate/{decisions,check-instagram-experiments}.mjs`, `check-device-experiments.mjs` (modify) | the experiment gate of this plan; the shared decision reader | 1 |
| `v2/services/phone/src/domain/apps/instagram-family/{ig-data,ig-tree}.ts` (+ spec) | the Instagram driver-data shape, its checks, tree helpers | 2 |
| `v2/services/phone/test/support/{ig-synthetic,ig-sim}.ts` (+ spec) | synthetic data; the simulated phone with both Instagram apps | 2, 3 |
| `v2/services/phone/src/domain/apps/instagram-family/{thread-parser,inbox-parser,notification}.ts` (+ specs) | conversation screen, inbox, notification rules, text fidelity | 4–6 |
| `v2/services/phone/src/application/flows/{app-flow,flow-runner,restart-recovery}.ts`, `v2/services/phone/src/application/observations/reconcile-thread.ts` (modify) | C12-1 | 7 |
| `v2/services/phone/src/application/flows/com.instagram.android/instagram.flow.ts`, `v2/services/phone/src/application/flows/com.instagram.lite/instagram-lite.flow.ts` (+ specs) | the AppFlow of both apps | 8, 9 |
| `v2/services/phone/src/application/apps/app-watch.ts` (modify, + `login-check.spec.ts`) | C12-2 | 10 |
| `v2/experiments/phone/src/rec/{sanitise-fixture,catalogue,manifest,rec-nodes,record-instagram,record}.ts` (+ specs), `run.ts` (modify) | the recorder (the one recording toolkit, D323) | 11, 12 |
| `v2/libs/test-kit/src/arch/personal-data.ts` (modify, + `personal-data.masked-words.spec.ts`) | rule 13 accepts masked words (C13-13's masked-word clause, D337) | 11 |
| `v2/services/phone/test/recorded/{manifest,derive,render-data,synthetic-recording}.ts` (+ `derive.spec.ts`) | derivation of driver data from a recording | 13 |
| `v2/services/phone/src/application/use-cases/{request-message-acceptance,accept-message-request-job}.use-case.ts` (+ specs), `v2/console/src/conversations/ContactActions.tsx`, `v2/console/src/test/fixtures.ts` (modify) | accepting a request by conversation key | 14 |
| `v2/services/monitor/src/application/ports/phone-probe.port.ts`, `adapters/outbound/bus/phone-probe.bus-adapter.ts`, `test/fakes/phone-probe.fake.ts` | the monitor's phone probe port (owner, D327) | 15 |
| `v2/services/monitor/src/application/probes/phone-probe.scenario.ts` (+ spec) | the phone probe scenario (owner, D327) | 16 |
| `v2/services/monitor/src/composition/phone-probes.ts` (+ spec), `wiring.ts` (modify) | the Instagram probe registered; `PHONE_PROBE_KINDS` (owner, D327) | 17 |
| `v2/console/src/phone/AccountsPanel.tsx`, `v2/console/src/phone/phone-api.ts`, `v2/console/src/phone/PhoneScreen.test.tsx` (modify) | the canary button | 18 |
| `v2/services/phone/test/instagram/instagram-dm.goal.spec.ts` | the goal on the simulated phone | 19 |
| `v2/services/phone/test/fixtures/com.instagram.android/<version>/**`, `v2/services/phone/test/fixtures/com.instagram.lite/<version>/**` | the owner's sanitised recordings | 20 |
| `v2/services/phone/test/recorded/{generate-driver-data,recorded-conformance}.spec.ts`, `src/domain/apps/com.instagram.{android,lite}/{recorded-data,selectors}.ts` (generated) | production data and its conformance | 21 |
| `v2/services/phone/src/composition/flows.ts`, `src/adapters/outbound/apps/send-tap.ts` (modify, + `flows.instagram.spec.ts`) | production registration | 22 |
| `v2/services/phone/test/device/**` (`support/device.ts` shared, `support/instagram-drill.ts`), `v2/services/phone/jest.device.config.cjs`, `v2/services/phone/jest.config.cjs` and `package.json` (modify) | the device lane (owner, D337) and the fallback drill on the real app | 23 |
| `v2/docs/runbooks/instagram-dm.md`, `docs/v2/device-experiments.md` (experiments 7, 8) | the owner's runbook, the canary, manual checks | 24 |
| the files each contingency names (Tasks 25–31) | experiment-gated branches | 25–31 |

---

### Task 14: Accepting a message request by its conversation key (C12-6, C12-9)

**Files:**
- Verify (no edit): `docs/v2/contracts.md` already holds C12-6 (§6.5(c): the `PhoneAcceptMessageRequestRequestSchema` union in the `// v2/libs/contracts/src/phone/schemas.ts` block and the command-table row, D326) and C12-9 (§7.3, D336); `v2/libs/contracts/src/phone/schemas.ts` was extracted from it by plan 01a
- Modify: `v2/services/phone/src/application/use-cases/request-message-acceptance.use-case.ts`, `v2/services/phone/src/application/use-cases/request-message-acceptance.use-case.spec.ts`, `v2/services/phone/src/application/use-cases/accept-message-request-job.use-case.ts` (plan 11 Task 32; one use case per file, D293)
- Modify: `v2/console/src/conversations/ContactActions.tsx`, `v2/console/src/conversations/ContactActions.test.tsx`, `v2/console/src/test/fixtures.ts` (plan 09)

**Interfaces:**
- Consumes: plan 11 Task 32 `RequestMessageAcceptance` (`v2/services/phone/src/application/use-cases/request-message-acceptance.use-case.ts`; `constructor(d: { core: Pick<PhoneCore, 'tenantId' | 'clock' | 'jobs' | 'accounts' | 'devices' | 'threads'>; riskGate: RiskGatePort })`, `execute(req, ctx: { actor: Actor })`) and `AcceptMessageRequestJob` (`v2/services/phone/src/application/use-cases/accept-message-request-job.use-case.ts`; `execute(job: { id; payload: { appAccountId; threadId; requestedBy } }): Promise<JobResult>`); plan 11 Task 11 `ThreadRepository.findByKey`, plan 11 Tasks 10/11 `ObservedMessageRepository.newestInbound(tenantId, threadId)` (`v2/services/phone/src/application/ports/observed-message.repository.port.ts`, reached as `core.observations`); `PhoneAcceptMessageRequestRequestSchema` (the C12-6 union) from `@jeeta/contracts` (`v2/libs/contracts/src/phone/schemas.ts`, contracts §6.5(c)); plan 09's `ContactActions({ api, conversation, readOnly, onErased })`, `fakeApi`, `conversationView`, `ACCOUNT_ID`, `T0`, `SCREEN_SUBJECTS`; `ConversationView.channel`, `.attention`, `.gatewayThreadKey`, `.channelAccountId` (contracts §6.4).
- Produces: `v2.phone.cmd.accept-message-request` accepts `{ appAccountId, threadId }` or `{ appAccountId, conversationKey }`; the job payload always carries the resolved `threadId`; the job passes the newest inbound text to `openForRead` (C12-1); the console's "Mesaj isteğini kabul et" button on an Instagram conversation whose attention is `MESSAGE_REQUEST`.

The console never holds a phone thread id: it knows the conversation's `gatewayThreadKey` (the phone's
`conversationKey`) and `channelAccountId` (the phone's `appAccountId`). The acceptance itself stays plan 11's job:
the request screen, the recorded accept control (Task 8), the audit row `MESSAGE_REQUEST_ACCEPTED`.

- [ ] **Step 1: Write the failing tests**

In `v2/services/phone/src/application/use-cases/request-message-acceptance.use-case.spec.ts` (plan 11 Task 32; it
already imports `flowRig`, `T` and `RequestMessageAcceptance`), add inside the `describe`, after the test "needs a
pending message request and enqueues one acceptance job per thread":

```ts
  it('C12-6: the console names the request by its conversation key; the job is the same one, keyed by the thread', async () => {
    const rig = await flowRig();
    const ask = new RequestMessageAcceptance({ core: rig.core, riskGate: { accepted: () => true, lastReadAgeMs: () => 0 } });
    const op = { actor: { kind: 'operator' as const, id: 'op', stepUpAt: 0 } };
    await rig.w.threads.update(null as never, T, rig.thread.id, { isMessageRequest: true });
    expect(await ask.execute({ appAccountId: rig.account.id, conversationKey: rig.thread.conversationKey }, op)).toMatchObject({ ok: true, value: { deduplicated: false } });
    expect(await ask.execute({ appAccountId: rig.account.id, threadId: rig.thread.id }, op)).toMatchObject({ ok: true, value: { deduplicated: true } });
    expect(rig.w.jobs.pending('phone.accept-message-request').map((j) => j.payload['threadId'])).toEqual([rig.thread.id]);
    expect(await ask.execute({ appAccountId: rig.account.id, conversationKey: 'ig:unknown' }, op)).toMatchObject({ ok: false, error: { code: 'PHONE_THREAD_NOT_FOUND' } });
  });
```

`v2/console/src/conversations/ContactActions.test.tsx`:

```diff
--- a/v2/console/src/conversations/ContactActions.test.tsx
+++ b/v2/console/src/conversations/ContactActions.test.tsx
@@ -3,7 +3,7 @@
 import userEvent from '@testing-library/user-event';
 import { ContactActions } from './ContactActions';
 import { fakeApi } from '../test/fake-api';
-import { CONTACT_ID, T0, contactView, conversationView } from '../test/fixtures';
+import { ACCOUNT_ID, CONTACT_ID, T0, contactView, conversationView } from '../test/fixtures';
 
 describe('ContactActions (spec §7.8 "vazgeçmeyi kaldır", "kişiyi sil"; §10.4)', () => {
   it('offers clearing the opt-out only for an opted-out contact, and says what it does', async () => {
@@ -35,6 +35,20 @@
     expect(f.of('v2.conversation.cmd.erase-contact').map((c) => c.input)).toEqual([{ contactId: CONTACT_ID }]);
   });
 
+  it('a pending Instagram message request is accepted by the conversation key (plan 12, C12-6)', async () => {
+    const user = userEvent.setup();
+    const f = fakeApi({ 'v2.phone.cmd.accept-message-request': { jobId: '01900000-0000-7000-8000-00000000f001', deduplicated: false } });
+    const request = conversationView({ channel: 'INSTAGRAM', gatewayThreadKey: 'ig:k1', attention: { kind: 'MESSAGE_REQUEST', code: null, since: T0 } });
+    const { rerender } = render(<ContactActions api={f.api} conversation={conversationView({ channel: 'INSTAGRAM', gatewayThreadKey: 'ig:k1' })} readOnly={false} onErased={vi.fn()} />);
+    expect(screen.queryByRole('button', { name: 'Mesaj isteğini kabul et' })).toBeNull();
+    rerender(<ContactActions api={f.api} conversation={request} readOnly={false} onErased={vi.fn()} />);
+    await user.click(screen.getByRole('button', { name: 'Mesaj isteğini kabul et' }));
+    expect(await screen.findByText('Mesaj isteği kabul edilecek: telefon isteği açıp kabul ettiğinde AI yanıt verebilir.')).toBeInTheDocument();
+    expect(f.of('v2.phone.cmd.accept-message-request').map((c) => c.input)).toEqual([{ appAccountId: ACCOUNT_ID, conversationKey: 'ig:k1' }]);
+    rerender(<ContactActions api={f.api} conversation={request} readOnly onErased={vi.fn()} />);
+    expect(screen.getByRole('button', { name: 'Mesaj isteğini kabul et' })).toBeDisabled();
+  });
+
   it('read-only: nothing can be sent', () => {
     render(<ContactActions api={fakeApi({}).api} conversation={conversationView({ contact: contactView({ optedOutAt: T0 }) })} readOnly onErased={vi.fn()} />);
     expect(screen.getByRole('button', { name: 'Vazgeçmeyi kaldır' })).toBeDisabled();
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/use-cases/request-message-acceptance.use-case.spec.ts; pnpm --filter @jeeta/console exec vitest run src/conversations/ContactActions.test.tsx`
Expected: FAIL — phone: `ok: false … PHONE_THREAD_NOT_FOUND` where `ok: true` was expected (the key is ignored);
console: `Unable to find an accessible element with the role "button" and name "Mesaj isteğini kabul et"`.

- [ ] **Step 3: Implement**

`docs/v2/contracts.md` already holds C12-6 (D326): verify it is present —
`grep -n 'C12-6: the console names the thread' docs/v2/contracts.md` prints the comment above the
`PhoneAcceptMessageRequestRequestSchema = z.union([` lines of the `// v2/libs/contracts/src/phone/schemas.ts` block, and `grep -n 'PhoneAcceptMessageRequestRequestSchema = z.union' v2/libs/contracts/src/phone/schemas.ts`
(run from the repository root) prints one line — and run `pnpm contracts:check` from `v2/` (exit 0). Nothing is
inserted or extracted.

`v2/services/phone/src/application/use-cases/request-message-acceptance.use-case.ts` (the request is named by its
thread id or by its conversation key; the job is always keyed by the resolved thread):

```diff
--- a/v2/services/phone/src/application/use-cases/request-message-acceptance.use-case.ts
+++ b/v2/services/phone/src/application/use-cases/request-message-acceptance.use-case.ts
@@ -13,12 +13,13 @@
   async execute(req: RpcRequest<'v2.phone.cmd.accept-message-request'>, ctx: { actor: Actor }): Promise<Result<RpcResponse<'v2.phone.cmd.accept-message-request'>, AppError>> {
     const c = this.d.core;
     if (this.d.riskGate.accepted() !== true) return err(domainError('PHONE_RISK_NOT_ACCEPTED', 'the Meta risk acceptance is not recorded'));
-    const thread = await c.threads.get(c.tenantId, req.threadId);
+    const thread = 'threadId' in req ? await c.threads.get(c.tenantId, req.threadId)
+      : await c.threads.findByKey(c.tenantId, req.appAccountId, req.conversationKey);
     if (thread === null || thread.appAccountId !== req.appAccountId) return err(domainError('PHONE_THREAD_NOT_FOUND', 'no such thread on this account'));
     if (!thread.isMessageRequest || thread.messageRequestAcceptedAt !== null) return err(domainError('PHONE_NOT_MESSAGE_REQUEST', 'the thread is not a pending message request'));
     const job = await c.jobs.enqueue(null, {
       tenantId: c.tenantId, kind: 'phone.accept-message-request', runAt: c.clock.wallNow(),
-      payload: { appAccountId: req.appAccountId, threadId: req.threadId, requestedBy: ctx.actor.id }, dedupKey: `accept:${req.threadId}`,
+      payload: { appAccountId: req.appAccountId, threadId: thread.id, requestedBy: ctx.actor.id }, dedupKey: `accept:${thread.id}`,
     });
     return ok({ jobId: job.id, deduplicated: job.deduplicated });
   }
```

`v2/services/phone/src/application/use-cases/accept-message-request-job.use-case.ts` (the job hands the newest inbound
text to `openForRead`, C12-1):

```diff
--- a/v2/services/phone/src/application/use-cases/accept-message-request-job.use-case.ts
+++ b/v2/services/phone/src/application/use-cases/accept-message-request-job.use-case.ts
@@ -14,7 +14,7 @@
 
 export class AcceptMessageRequestJob {
   constructor(private readonly d: {
-    core: Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'audit' | 'accounts' | 'threads' | 'journal'>; flows: AppFlowRegistry; lease: DeviceLease;
+    core: Pick<PhoneCore, 'tenantId' | 'clock' | 'ids' | 'uow' | 'audit' | 'accounts' | 'threads' | 'journal' | 'observations'>; flows: AppFlowRegistry; lease: DeviceLease;
     ui: UiBackendManager; adb: AdbPort; ingest: IngestObservations; riskGate: RiskGatePort; device: () => ActiveDevice | null; timeZone: () => string;
     stepTimeoutMs: number; callTimeoutMs: number;
   }) {}
@@ -41,7 +41,8 @@
       if (!ui.ok) return { kind: 'retry', error: ui.error.code, delayMs: 30_000 };
       const io = createFlowIo({ serial: device.serial, guard: grant, adb: this.d.adb, ui: () => this.d.ui.current(), stepTimeoutMs: this.d.stepTimeoutMs, callTimeoutMs: this.d.callTimeoutMs, data: flow.data });
       const identity = thread.identityKind !== null && thread.identityValue !== null ? { kind: thread.identityKind, value: thread.identityValue } : null;
-      const opened = await flow.openForRead(io, { conversationKey: thread.conversationKey, identity, title: thread.lastTitle });
+      const newest = await c.observations.newestInbound(t, thread.id);
+      const opened = await flow.openForRead(io, { conversationKey: thread.conversationKey, identity, title: thread.lastTitle, lastInboundText: newest?.text ?? null });
       const screen = opened.ok ? await io.screen(flow.data) : null;
       if (screen === null || !screen.ok || screen.value.screenClass !== 'MESSAGE_REQUEST') { await journal('SKIPPED', 'NOT_A_REQUEST_SCREEN'); return { kind: 'done' }; }
       const accepted = await flow.acceptMessageRequest(io);
```

`v2/console/src/conversations/ContactActions.tsx`:

```diff
--- a/v2/console/src/conversations/ContactActions.tsx
+++ b/v2/console/src/conversations/ContactActions.tsx
@@ -8,12 +8,13 @@
 type Erased = RpcResponse<'v2.conversation.cmd.erase-contact'>;
 type Message = { tone: 'success' | 'danger'; text: string };
 
-/** Spec §7.8 "vazgeçmeyi kaldır", "kişiyi sil" (§10.4: the contact, its conversations and turns, everywhere). */
+/** Spec §7.8 "vazgeçmeyi kaldır", "kişiyi sil" (§10.4: the contact, its conversations and turns, everywhere), and the
+ *  acceptance of a pending Instagram message request (spec §7.5; plan 12, C12-6: named by the conversation's key). */
 export function ContactActions({ api, conversation, readOnly, onErased }: {
   api: ContactActionsApi; conversation: ConversationView; readOnly: boolean; onErased: (r: Erased) => void;
 }) {
   const contact = conversation.contact;
-  const [busy, setBusy] = useState<'clear' | 'erase' | null>(null);
+  const [busy, setBusy] = useState<'clear' | 'erase' | 'accept' | null>(null);
   const [message, setMessage] = useState<Message | null>(null);
   const [asking, setAsking] = useState(false);
   const [sure, setSure] = useState(false);
@@ -26,6 +27,23 @@
     try {
       await api.call('v2.conversation.cmd.clear-opt-out', { contactId: contact.id }, RPC['v2.conversation.cmd.clear-opt-out'].response);
       setMessage({ tone: 'success', text: 'Vazgeçme kaldırıldı; AI bu kişiye yeniden yazabilir.' });
+    } catch (e) {
+      fail(e);
+    } finally {
+      setBusy(null);
+    }
+  };
+
+  const threadKey = conversation.gatewayThreadKey;
+  const pendingRequest = conversation.channel === 'INSTAGRAM' && conversation.attention?.kind === 'MESSAGE_REQUEST' && threadKey !== null;
+  const acceptRequest = async (): Promise<void> => {
+    if (busy !== null || threadKey === null) return;
+    setBusy('accept');
+    setMessage(null);
+    try {
+      await api.call('v2.phone.cmd.accept-message-request', { appAccountId: conversation.channelAccountId, conversationKey: threadKey },
+        RPC['v2.phone.cmd.accept-message-request'].response);
+      setMessage({ tone: 'success', text: 'Mesaj isteği kabul edilecek: telefon isteği açıp kabul ettiğinde AI yanıt verebilir.' });
     } catch (e) {
       fail(e);
     } finally {
@@ -55,6 +73,11 @@
       )}
       {message !== null && <Callout tone={message.tone}>{message.text}</Callout>}
       <div className="flex flex-wrap gap-2">
+        {pendingRequest && (
+          <Button type="button" size="sm" disabled={readOnly || busy !== null} loading={busy === 'accept'} onClick={() => void acceptRequest()}>
+            Mesaj isteğini kabul et
+          </Button>
+        )}
         {contact.optedOutAt !== null && (
           <Button type="button" size="sm" variant="outline" disabled={readOnly || busy !== null} loading={busy === 'clear'} onClick={() => void clearOptOut()}>
             Vazgeçmeyi kaldır
```

In `v2/console/src/test/fixtures.ts`, in `SCREEN_SUBJECTS`, replace the line
`  'v2.monitor.q.alert-channels', 'v2.monitor.cmd.set-probe-mailbox',` with
`  'v2.monitor.q.alert-channels', 'v2.monitor.cmd.set-probe-mailbox', 'v2.phone.cmd.accept-message-request',` (C12-9:
plan 09's route test then proves the subject has its route, `POST /api/phone/message-requests/accept`). C12-9 is
already in `docs/v2/contracts.md` §7.3 ("Plans 12 and 13 add no route either (D336)"); nothing is inserted.

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/use-cases/request-message-acceptance src/application/use-cases/accept-message-request-job src/application/observations && pnpm --filter @jeeta/phone exec tsc -p tsconfig.json --noEmit && pnpm --filter @jeeta/console exec vitest run src/conversations src/shell && pnpm --filter @jeeta/console typecheck`
Expected: the phone suites pass (`request-message-acceptance.use-case` 2, `accept-message-request-job.use-case` 1, the observations directory unchanged); the phone's `tsc` exits 0; the console's `ContactActions` 4 tests and plan 09's
route test pass; typecheck exits 0.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/use-cases/request-message-acceptance.use-case.ts v2/services/phone/src/application/use-cases/request-message-acceptance.use-case.spec.ts \
  v2/services/phone/src/application/use-cases/accept-message-request-job.use-case.ts v2/console/src/conversations/ContactActions.tsx \
  v2/console/src/conversations/ContactActions.test.tsx v2/console/src/test/fixtures.ts \
  && git commit -m "feat(v2-phone): accept an Instagram message request by its conversation key"
```

---

### Task 15: The monitor's phone probe port and its bus adapter (C12-7)

**Files:**
- Create: `v2/services/monitor/src/application/ports/phone-probe.port.ts`, `v2/services/monitor/src/adapters/outbound/bus/phone-probe.bus-adapter.ts`, `v2/services/monitor/test/fakes/phone-probe.fake.ts`
- Modify: `v2/services/monitor/src/application/ports/index.ts` (append `export type * from './phone-probe.port';`)
- Verify (no edit): `docs/v2/contracts.md` §6.6(e) already holds the merged `PhoneProbeObservation` / `PhoneProbeClient` (C12-7 = C13-9, owner this plan, D327)
- Test: `v2/services/monitor/src/adapters/outbound/bus/phone-probe.bus-adapter.spec.ts`

**Interfaces:**
- Consumes: plan 01b `CommandBus`, `CallContext` (`@jeeta/bus`), `BusCommandClient` (`@jeeta/bus-nats`), `InMemoryBus`, `InMemoryBusNetwork`; contracts `v2.phone.cmd.probe-send` (`PhoneProbeSendRequest` → `{ intentId, … }`) and `v2.phone.q.probe-observe` (`PhoneProbeObserveResponseSchema`: `probeIntent`, `businessObservedAt`, `businessReply`, `replies`, `probeSideHealthy`).
- Produces (owner of these files, D327; plan 13 consumes them unchanged): `PhoneProbeObservation`, `PhoneProbeClient` (C12-7 = C13-9); `class BusPhoneProbeClient implements PhoneProbeClient { constructor(bus: CommandBus) }`; test fake `FakePhoneProbeClient` (`sent`, `observeCalls`, `sendError`, `down`, `timeline`, `at(n, observation)`), `quietObservation(over)`.

`probe-send` goes with the key `probe:<runId>` (D56) and both calls as the probe actor `{ kind: 'probe', id: runId }`
(D236), correlated by the run id (spec §6.3). The observation maps the phone's answer: a failure code only for a
`FAILED` or `UNCONFIRMED` probe intent, times as dates; a phone that does not answer is an error, never an empty
observation. This plan owns these files and Task 16's scenario (D327); plan 13 creates none of them — it appends
`'WHATSAPP'` to Task 17's `PHONE_PROBE_KINDS` and adds its own cases to the scenario's spec.

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/adapters/outbound/bus/phone-probe.bus-adapter.spec.ts`:

```ts
// v2/services/monitor/src/adapters/outbound/bus/phone-probe.bus-adapter.spec.ts — the subjects, the key and the actor
// of the phone probe (D56, D236), and the observation mapping (C12-7).
import { InMemoryBus, InMemoryBusNetwork } from '@jeeta/bus';
import { BusCommandClient } from '@jeeta/bus-nats';
import { FakeClock, SequenceIdGenerator } from '@jeeta/kernel';
import { BusPhoneProbeClient } from './phone-probe.bus-adapter';

const T = '01900000-0000-7000-8000-000000000001';
const RUN = '0192d000-0000-7000-8000-00000000e002';
const INTENT = '0192d000-0000-7000-8000-0000000000a1';

function world() {
  const clock = new FakeClock();
  const ids = new SequenceIdGenerator(clock);
  const network = new InMemoryBusNetwork();
  const monitor = new InMemoryBus({ service: 'monitor', tenantId: T, clock, scheduler: clock, network });
  const phone = new InMemoryBus({ service: 'phone', tenantId: T, clock, scheduler: clock, network });
  return { phone, client: new BusPhoneProbeClient(new BusCommandClient(monitor, { tenantId: T, ids, clock, sleeper: clock })) };
}

describe('BusPhoneProbeClient', () => {
  it('sends probe-send with the key probe:<runId> as the probe actor, correlated by the run id', async () => {
    const w = world();
    const seen: unknown[] = [];
    await w.phone.handle('v2.phone.cmd.probe-send', (req) => {
      seen.push({ key: req.idempotencyKey, actor: req.actor, correlationId: req.correlationId, data: req.data });
      return Promise.resolve({ ok: true as const, value: { intentId: INTENT, probeAppAccountId: INTENT, businessAppAccountId: INTENT, state: 'QUEUED' as const, deduplicated: false } });
    });
    expect(await w.client.send({ runId: RUN, channel: 'INSTAGRAM', depth: 'transport', text: 'Merhaba PRB:x' })).toEqual({ ok: true, value: { intentId: INTENT } });
    expect(seen).toEqual([{ key: `probe:${RUN}`, actor: { kind: 'probe', id: RUN }, correlationId: RUN, data: { runId: RUN, channel: 'INSTAGRAM', depth: 'transport', text: 'Merhaba PRB:x' } }]);
  });

  it('maps probe-observe: the failure code only for a failed or unconfirmed probe intent, times as dates', async () => {
    const w = world();
    await w.phone.handle('v2.phone.q.probe-observe', () => Promise.resolve({ ok: true as const, value: {
      runId: RUN, probeIntent: { id: INTENT, state: 'SENT' as const, outcomeCode: null, tappedAt: '2026-10-02T00:00:10.000Z' },
      businessObservedAt: '2026-10-02T00:00:12.000Z', businessReply: { intentId: INTENT, state: 'SENT' as const, outcomeCode: null },
      replies: [{ observationId: INTENT, text: 'ack', observedAt: '2026-10-02T00:00:40.000Z', source: 'notification' as const }], probeSideHealthy: true,
    } }));
    expect(await w.client.observe(RUN)).toEqual({ ok: true, value: {
      intentState: 'SENT', intentFailureCode: null, businessObservedAt: new Date('2026-10-02T00:00:12.000Z'),
      replies: [{ text: 'ack', observedAt: new Date('2026-10-02T00:00:40.000Z') }], businessReply: { state: 'SENT', outcomeCode: null }, probeSideHealthy: true,
    } });
  });

  it('a phone service that does not answer is an error, never an empty observation', async () => {
    expect(await world().client.observe(RUN)).toMatchObject({ ok: false, error: { code: 'BUS_UNAVAILABLE' } });
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/adapters/outbound/bus/phone-probe.bus-adapter.spec.ts`
Expected: FAIL — `Cannot find module './phone-probe.bus-adapter'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/application/ports/phone-probe.port.ts`:

```ts
// v2/services/monitor/src/application/ports/phone-probe.port.ts — contracts §6.6(e)/(h) Phone scenario (C12-7/C13-9,
// C12-8/C13-10; owner plan 12, D327): the observation also carries what v2.phone.q.probe-observe already answers about
// the business reply and the probe side.
import type { Result } from '@jeeta/kernel';
import type { AppError, IntentState, ProbeDepth } from '@jeeta/contracts';

export interface PhoneProbeObservation {
  intentState: IntentState | null;
  intentFailureCode: string | null;
  businessObservedAt: Date | null;
  replies: Array<{ text: string; observedAt: Date }>;
  /** C12-7/C13-9: the business account's reply intent (null while none). */
  businessReply: { state: IntentState; outcomeCode: string | null } | null;
  /** C12-7/C13-9: the probe app is installed, logged in and its version validated (PROBE side). */
  probeSideHealthy: boolean;
}

/** phone-probe.port.ts — over CommandBus: v2.phone.cmd.probe-send (key probe:<runId>, D56) and v2.phone.q.probe-observe. */
export interface PhoneProbeClient {
  send(input: { runId: string; channel: 'WHATSAPP' | 'INSTAGRAM'; depth: ProbeDepth; text: string }): Promise<Result<{ intentId: string }, AppError>>;
  observe(runId: string): Promise<Result<PhoneProbeObservation, AppError>>;
}
```

`v2/services/monitor/src/adapters/outbound/bus/phone-probe.bus-adapter.ts`:

```ts
// v2/services/monitor/src/adapters/outbound/bus/phone-probe.bus-adapter.ts — contracts §6.6(e)/(h) Phone scenario
// (C12-7/C13-9, C12-8/C13-10; owner plan 12, D327). PhoneProbeClient over the CommandBus: v2.phone.cmd.probe-send
// with the key probe:<runId> (D56) and v2.phone.q.probe-observe, both as the probe actor {kind: 'probe', id: runId}
// (D236), correlation id = the run id (spec §6.3).
import type { CallContext, CommandBus } from '@jeeta/bus';
import { ok, type Result } from '@jeeta/kernel';
import type { AppError, ProbeDepth } from '@jeeta/contracts';
import type { PhoneProbeClient, PhoneProbeObservation } from '../../../application/ports/phone-probe.port';

const probeCtx = (runId: string, idempotencyKey: string | null): CallContext => ({ correlationId: runId, causationId: null, actor: { kind: 'probe', id: runId }, idempotencyKey });

export class BusPhoneProbeClient implements PhoneProbeClient {
  constructor(private readonly bus: CommandBus) {}

  async send(input: { runId: string; channel: 'WHATSAPP' | 'INSTAGRAM'; depth: ProbeDepth; text: string }): Promise<Result<{ intentId: string }, AppError>> {
    const r = await this.bus.send('v2.phone.cmd.probe-send', { runId: input.runId, channel: input.channel, depth: input.depth, text: input.text }, probeCtx(input.runId, `probe:${input.runId}`));
    return r.ok ? ok({ intentId: r.value.intentId }) : r;
  }

  async observe(runId: string): Promise<Result<PhoneProbeObservation, AppError>> {
    const r = await this.bus.send('v2.phone.q.probe-observe', { runId }, probeCtx(runId, null));
    if (!r.ok) return r;
    const v = r.value;
    const failed = v.probeIntent !== null && v.probeIntent.state === 'FAILED';
    return ok({
      intentState: v.probeIntent?.state ?? null,
      intentFailureCode: failed || v.probeIntent?.state === 'UNCONFIRMED' ? (v.probeIntent?.outcomeCode ?? null) : null,
      businessObservedAt: v.businessObservedAt === null ? null : new Date(v.businessObservedAt),
      replies: v.replies.map((x) => ({ text: x.text, observedAt: new Date(x.observedAt) })),
      businessReply: v.businessReply === null ? null : { state: v.businessReply.state, outcomeCode: v.businessReply.outcomeCode },
      probeSideHealthy: v.probeSideHealthy,
    });
  }
}
```

`v2/services/monitor/test/fakes/phone-probe.fake.ts` (used by Tasks 16 and 17):

```ts
// v2/services/monitor/test/fakes/phone-probe.fake.ts — contracts §6.6(e)/(h) Phone scenario (C12-7/C13-9,
// C12-8/C13-10; owner plan 12, D327). The phone as the probe sees it, scripted by time: what probe-send answers and,
// from a given number of observe calls on, what probe-observe answers.
import { domainError, err, ok, type Result } from '@jeeta/kernel';
import type { AppError, ProbeDepth } from '@jeeta/contracts';
import type { PhoneProbeClient, PhoneProbeObservation } from '../../src/application/ports/phone-probe.port';

export const quietObservation = (over: Partial<PhoneProbeObservation> = {}): PhoneProbeObservation => ({
  intentState: 'QUEUED', intentFailureCode: null, businessObservedAt: null, replies: [], businessReply: null, probeSideHealthy: true, ...over,
});

export class FakePhoneProbeClient implements PhoneProbeClient {
  readonly sent: Array<{ runId: string; channel: 'WHATSAPP' | 'INSTAGRAM'; depth: ProbeDepth; text: string }> = [];
  observeCalls = 0;
  /** The error probe-send answers with (null: accepted). */
  sendError: AppError | null = null;
  /** observe is unreachable while true. */
  down = false;
  /** [from the n-th observe call on, the observation] — the last entry whose n ≤ the call count wins. */
  readonly timeline: Array<[number, PhoneProbeObservation]> = [[1, quietObservation()]];

  send(input: { runId: string; channel: 'WHATSAPP' | 'INSTAGRAM'; depth: ProbeDepth; text: string }): Promise<Result<{ intentId: string }, AppError>> {
    if (this.sendError !== null) return Promise.resolve(err(this.sendError));
    this.sent.push(input);
    return Promise.resolve(ok({ intentId: '0192d000-0000-7000-8000-0000000000a1' }));
  }
  observe(): Promise<Result<PhoneProbeObservation, AppError>> {
    this.observeCalls += 1;
    if (this.down) return Promise.resolve(err(domainError('BUS_UNAVAILABLE', 'phone not answering', { retriable: true })));
    const hit = [...this.timeline].reverse().find(([n]) => n <= this.observeCalls);
    return Promise.resolve(ok(hit?.[1] ?? quietObservation()));
  }
  /** From the n-th observe call on, the phone answers `o`. */
  at(n: number, o: Partial<PhoneProbeObservation>): this { this.timeline.push([n, quietObservation(o)]); return this; }
}
```

Append `export type * from './phone-probe.port';` to `v2/services/monitor/src/application/ports/index.ts`.
`docs/v2/contracts.md` §6.6(e) already holds the merged block (D327): verify it is present —
`grep -n 'Plans 12 C12-7 = 13 C13-9' docs/v2/contracts.md` prints one line above `export interface PhoneProbeObservation`,
whose fields equal this port's — and run `pnpm contracts:check` from `v2/` (exit 0). Nothing is inserted.

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/adapters/outbound/bus/phone-probe.bus-adapter.spec.ts && pnpm --filter @jeeta/monitor exec tsc -p tsconfig.json --noEmit`
Expected: `Tests: 3 passed, 3 total`; exit 0.

- [ ] **Step 5: Commit**

```bash
git add v2/services/monitor/src/application/ports v2/services/monitor/src/adapters/outbound/bus/phone-probe.bus-adapter.ts \
  v2/services/monitor/src/adapters/outbound/bus/phone-probe.bus-adapter.spec.ts v2/services/monitor/test/fakes/phone-probe.fake.ts \
  && git commit -m "feat(v2-monitor): add the phone probe port over probe-send and probe-observe"
```

---

### Task 16: The phone probe scenario (C12-8, Review Focus 5)

**Files:**
- Create: `v2/services/monitor/src/application/probes/phone-probe.scenario.ts`
- Verify (no edit): `docs/v2/contracts.md` §6.6(h) already holds the merged "Phone scenario" bullet (C12-8 + C13-10, owner this plan, D327)
- Test: `v2/services/monitor/src/application/probes/phone-probe.scenario.spec.ts`

**Interfaces:**
- Consumes: Task 15; plan 03 `MonitorState` (`targets.phone.INSTAGRAM: { business: { appAccountId, deviceId, identity, aiEnabled } | null; probe: { appAccountId, identity } | null } | null`), `ProbeScenario`, `ProbeScenarioResult`, `ProbeRunIo` (`step(…)`, `hopsOf(runId)`), `ProbeRunRecord`, `classifyProbeFailure(facts)` (`src/domain/probes/failure-class.ts`), `makeHarness()`; plan 09 `ProbeMarkerSigner.imToken(runId, depth, from, to)`, `RUN_DEADLINE_RESERVE_MS` (`application/probes/email-probe.scenario.ts`), `FakeProbeMarkerSigner`, `RecordingRunIo` (`test/fakes/email-probe.fake.ts`); contracts `PROBE_TRANSPORT_TEXT`, `PROBE_FULL_QUESTION_TEXT`, `PROBE_FULL_EXPECTED_TOKEN`, `PROBE_TURN_TIMEOUT_MS.PHONE`, `probeAckText(runId)`.
- Produces (owner, D327; plan 13 adds its cases in its own spec file): `type PhoneProbeKind = 'WHATSAPP' | 'INSTAGRAM'`, `PHONE_PROBE_POLL_MS = 5_000`, `class PhoneProbeScenario implements ProbeScenario { constructor(kind, deps: { state; clock; sleeper; signer; client; pollMs? }) }` with `readiness()` and `run(input, io, signal)`.

Spec §8.4 last paragraph and §9.1: the paired PROBE app on the same phone writes to the BUSINESS account like a
customer; the probe confirms the reply from its own notification. One turn for both depths. The scenario classifies
before the run deadline (900 s or 30 s before `deadlineMs`), so a dead phone is a classified failure, never an
`ABORTED` run, and a probe-side failure is never a business outage.

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/application/probes/phone-probe.scenario.spec.ts`:

```ts
// v2/services/monitor/src/application/probes/phone-probe.scenario.spec.ts — the phone probe (spec §8.4, §9.1, §9.6;
// contracts §6.6(e)/(h) Phone scenario (C12-7/C13-9, C12-8/C13-10; owner plan 12, D327)), plan 12 Review Focus 5: a
// probe failure is classed where it happened.
import { domainError, type FakeClock } from '@jeeta/kernel';
import { probeAckText, type ProbeDepth } from '@jeeta/contracts';
import { FakeProbeMarkerSigner, RecordingRunIo } from '../../../test/fakes/email-probe.fake';
import { makeHarness } from '../../../test/fakes/monitor-harness';
import { FakePhoneProbeClient } from '../../../test/fakes/phone-probe.fake';
import type { ProbeRunRecord } from '../ports/records';
import { PhoneProbeScenario } from './phone-probe.scenario';

const RUN = '0192d000-0000-7000-8000-00000000e002';
const SYS = { kind: 'system' as const, id: 'monitor:test' };
const T0 = new Date('2026-10-02T00:00:00.000Z');
const BUSINESS = 'jeeta-fixture-business';
const PROBE = 'jeeta-fixture-probe';
const runOf = (depth: ProbeDepth): ProbeRunRecord => ({
  id: RUN, kind: 'INSTAGRAM', depth, trigger: 'OPERATOR', turns: 1, state: 'RUNNING', failureClass: null, failureCode: null,
  failureTurn: null, retryOfRunId: null, retryNo: 0, requestedBy: SYS, startedAt: T0, finishedAt: null, totalMs: null,
});

function setup(opts: { probe?: boolean } = {}) {
  const h = makeHarness();
  h.state.targets.phone.INSTAGRAM = {
    business: { appAccountId: '0192d000-0000-7000-8000-0000000000c1', deviceId: '0192d000-0000-7000-8000-0000000000d1', identity: BUSINESS, aiEnabled: true },
    probe: opts.probe === false ? null : { appAccountId: '0192d000-0000-7000-8000-0000000000c2', identity: PROBE },
  };
  const client = new FakePhoneProbeClient();
  const signer = new FakeProbeMarkerSigner();
  const scenario = new PhoneProbeScenario('INSTAGRAM', { state: h.state, clock: h.clock, sleeper: h.clock, signer, client });
  return { h, client, signer, scenario, io: new RecordingRunIo() };
}
async function drive<T>(clock: FakeClock, p: Promise<T>, stepMs = 5_000): Promise<T> {
  let done = false;
  void p.then(() => { done = true; }, () => { done = true; });
  for (let t = 0; t < 3_600_000 && !done; t += stepMs) await clock.advance(stepMs);
  return p;
}
const run = (s: ReturnType<typeof setup>, depth: ProbeDepth = 'transport', signal = new AbortController().signal) =>
  drive(s.h.clock, s.scenario.run({ run: runOf(depth), deadlineMs: 900_000 }, s.io, signal));
const seenAt = new Date('2026-10-02T00:01:00.000Z');

describe('PhoneProbeScenario readiness', () => {
  it('is READY only with both accounts of the channel', async () => {
    expect(await setup().scenario.readiness()).toBe('READY');
    expect(await setup({ probe: false }).scenario.readiness()).toBe('NOT_CONFIGURED');
    const s = setup();
    s.h.state.targets.phone.INSTAGRAM = null;
    expect(await s.scenario.readiness()).toBe('NOT_CONFIGURED');
  });
});

describe('PhoneProbeScenario passes (spec §8.4: the probe confirms the reply from its own notification)', () => {
  it('transport: the text and the signed token go out once; the ack seen by the probe app passes', async () => {
    const s = setup();
    s.client.at(3, { intentState: 'SENT', businessObservedAt: seenAt, replies: [{ text: `Merhaba! ${probeAckText(RUN)}`, observedAt: seenAt }], businessReply: { state: 'SENT', outcomeCode: null } });
    expect(await run(s)).toEqual({ state: 'PASSED' });
    expect(s.client.sent).toEqual([{ runId: RUN, channel: 'INSTAGRAM', depth: 'transport', text: `Merhaba, bu kısa bir bağlantı denemesidir. PRB:${RUN}.transport.${'0'.repeat(16)}` }]);
    expect(s.io.steps.map((x) => [x.step, x.state])).toEqual([['monitor.probe-sent', 'OK'], ['monitor.probe-reply-seen', 'OK'], ['monitor.probe-reply-verified', 'OK']]);
    expect(s.client.observeCalls).toBe(3);                                  // every 5 s, not faster
  });
  it('full: the expected token in any case passes; the question goes out', async () => {
    const s = setup();
    s.client.at(2, { intentState: 'SENT', businessObservedAt: seenAt, replies: [{ text: 'Fener kodumuz kestane-42.', observedAt: seenAt }] });
    expect(await run(s, 'full')).toEqual({ state: 'PASSED' });
    expect(s.client.sent[0]?.text.startsWith('Merhaba, işletmenizin fener kodu nedir? PRB:')).toBe(true);
  });
});

describe('PhoneProbeScenario failure classes (spec §9.6, Review Focus 5)', () => {
  it('probe-send refused: no probe account → PROBE_SIDE; device paused or phone unreachable → SYSTEM_SIDE DEVICE_UNAVAILABLE', async () => {
    const a = setup();
    a.client.sendError = domainError('PHONE_PROBE_ACCOUNT_MISSING', 'no probe');
    expect(await run(a)).toEqual({ state: 'FAILED', failureClass: 'PROBE_SIDE', failureCode: 'PROBE_ACCOUNT_UNAVAILABLE', failureTurn: 1 });
    expect(a.io.steps).toMatchObject([{ step: 'monitor.probe-sent', state: 'FAILED', detail: 'PHONE_PROBE_ACCOUNT_MISSING' }]);
    const b = setup();
    b.client.sendError = domainError('PHONE_DEVICE_PAUSED', 'paused');
    expect(await run(b)).toMatchObject({ failureClass: 'SYSTEM_SIDE', failureCode: 'DEVICE_UNAVAILABLE' });
    const c = setup();
    c.client.sendError = domainError('BUS_UNAVAILABLE', 'down', { retriable: true });
    expect(await run(c)).toMatchObject({ failureClass: 'SYSTEM_SIDE', failureCode: 'DEVICE_UNAVAILABLE' });
  });
  it('probe-send is not answered by the phone service (the caller-side timeout, D50) → SYSTEM_SIDE DEVICE_UNAVAILABLE, nothing polled', async () => {
    const s = setup();
    s.client.sendError = domainError('COMMON_TIMEOUT', 'no reply before deadlineAt', { retriable: true });
    expect(await run(s)).toEqual({ state: 'FAILED', failureClass: 'SYSTEM_SIDE', failureCode: 'DEVICE_UNAVAILABLE', failureTurn: 1 });
    expect(s.io.steps).toMatchObject([{ step: 'monitor.probe-sent', state: 'FAILED', detail: 'COMMON_TIMEOUT' }]);
    expect(s.client.observeCalls).toBe(0);
  });
  it('observe fails on every poll until min(PROBE_TURN_TIMEOUT_MS.PHONE, deadline − RUN_DEADLINE_RESERVE_MS) → SYSTEM_SIDE DEVICE_UNAVAILABLE', async () => {
    const s = setup();
    s.client.down = true;
    const started = s.h.clock.monotonicMs();
    expect(await run(s)).toEqual({ state: 'FAILED', failureClass: 'SYSTEM_SIDE', failureCode: 'DEVICE_UNAVAILABLE', failureTurn: 1 });
    const elapsed = s.h.clock.monotonicMs() - started;
    expect(elapsed).toBeGreaterThanOrEqual(900_000 - 30_000);              // min(900 000, deadlineMs 900 000 − 30 000)
    expect(elapsed).toBeLessThan(900_000);
    expect(s.client.observeCalls).toBeGreaterThan(100);                    // polled every 5 s the whole window
    expect(s.io.steps.at(-1)).toMatchObject({ step: 'monitor.probe-reply-seen', state: 'MISSING' });
  });
  it('the probe intent failed: INTENT_EXPIRED → DEFERRED; DEVICE_UNAVAILABLE → SYSTEM_SIDE; any other code → PROBE_SIDE, at once', async () => {
    const a = setup();
    a.client.at(2, { intentState: 'FAILED', intentFailureCode: 'INTENT_EXPIRED' });
    expect(await run(a)).toEqual({ state: 'DEFERRED' });
    const b = setup();
    b.client.at(2, { intentState: 'FAILED', intentFailureCode: 'DEVICE_UNAVAILABLE' });
    expect(await run(b)).toMatchObject({ failureClass: 'SYSTEM_SIDE', failureCode: 'DEVICE_UNAVAILABLE' });
    const c = setup();
    c.client.at(2, { intentState: 'FAILED', intentFailureCode: 'RECIPIENT_MISMATCH' });
    const started = c.h.clock.monotonicMs();
    expect(await run(c)).toEqual({ state: 'FAILED', failureClass: 'PROBE_SIDE', failureCode: 'PROBE_SEND_FAILED', failureTurn: 1 });
    expect(c.h.clock.monotonicMs() - started).toBeLessThan(60_000);
  });
  it('the lease never came within the window (still QUEUED) → DEFERRED, never a failure', async () => {
    const s = setup();
    expect(await run(s)).toEqual({ state: 'DEFERRED' });
  });
  it('sent but never observed by the business → SYSTEM_SIDE INBOUND_NOT_SEEN; UNCONFIRMED and never observed → PROBE_SIDE', async () => {
    const a = setup();
    a.client.at(2, { intentState: 'SENT' });
    expect(await run(a)).toEqual({ state: 'FAILED', failureClass: 'SYSTEM_SIDE', failureCode: 'INBOUND_NOT_SEEN', failureTurn: 1 });
    expect(a.io.steps.at(-1)).toMatchObject({ step: 'monitor.probe-reply-seen', state: 'MISSING' });
    const b = setup();
    b.client.at(2, { intentState: 'UNCONFIRMED', intentFailureCode: 'QUEUED_ON_DEVICE' });
    expect(await run(b)).toMatchObject({ failureClass: 'PROBE_SIDE', failureCode: 'PROBE_SEND_FAILED' });
  });
  it('observed by the business, no reply → NO_REPLY; a reply without the ack → WRONG_CONTENT; a probe app that cannot read → PROBE_SIDE', async () => {
    const a = setup();
    a.client.at(2, { intentState: 'SENT', businessObservedAt: seenAt });
    expect(await run(a)).toMatchObject({ failureClass: 'SYSTEM_SIDE', failureCode: 'NO_REPLY' });
    const b = setup();
    b.client.at(2, { intentState: 'SENT', businessObservedAt: seenAt, replies: [{ text: 'Size döneceğiz.', observedAt: seenAt }] });
    expect(await run(b)).toMatchObject({ failureClass: 'SYSTEM_SIDE', failureCode: 'WRONG_CONTENT' });
    expect(b.io.steps.at(-1)).toMatchObject({ step: 'monitor.probe-reply-verified', state: 'FAILED', detail: 'WRONG_CONTENT' });
    const c = setup();
    c.client.at(2, { intentState: 'SENT', businessObservedAt: seenAt, probeSideHealthy: false });
    expect(await run(c)).toMatchObject({ failureClass: 'PROBE_SIDE', failureCode: 'PROBE_ACCOUNT_UNAVAILABLE' });
  });
  it('the business hop alone counts as seen; a device stuck mid-flow is DEVICE_UNAVAILABLE', async () => {
    const a = setup();
    a.client.at(2, { intentState: 'SENT' });
    a.io.hops = [{ correlationId: RUN, hop: 'phone.im-inbound-observed', service: 'phone', at: T0.toISOString(), turnId: null, probeRunId: RUN, probeTurn: 1, sourceAt: null }];
    expect(await run(a)).toMatchObject({ failureCode: 'NO_REPLY' });
    const b = setup();
    b.client.at(2, { intentState: 'RUNNING' });
    expect(await run(b)).toMatchObject({ failureClass: 'SYSTEM_SIDE', failureCode: 'DEVICE_UNAVAILABLE' });
  });
  it('classifies before the run deadline, so RunProbeUseCase\'s abort never turns a dead phone into ABORTED', async () => {
    const s = setup();
    s.client.at(2, { intentState: 'SENT' });
    const ac = new AbortController();
    s.h.clock.setTimeout(() => ac.abort(), 900_000);                   // what RunProbeUseCase arms for a PHONE run
    expect(await run(s, 'transport', ac.signal)).toMatchObject({ state: 'FAILED', failureCode: 'INBOUND_NOT_SEEN' });
    expect(ac.signal.aborted).toBe(false);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/application/probes/phone-probe.scenario.spec.ts`
Expected: FAIL — `Cannot find module './phone-probe.scenario'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/application/probes/phone-probe.scenario.ts`:

```ts
// v2/services/monitor/src/application/probes/phone-probe.scenario.ts — the phone probe of spec §8.4 last paragraph and
// §9.1 (contracts §6.6(e)/(h) Phone scenario (C12-7/C13-9, C12-8/C13-10; owner plan 12, D327)): the paired PROBE app
// on the same phone writes to the BUSINESS account like a customer, and the probe confirms the reply from its own
// notification. One turn for both depths. One class serves WHATSAPP (plan 13) and INSTAGRAM (plan 12).
import {
  PROBE_FULL_EXPECTED_TOKEN, PROBE_FULL_QUESTION_TEXT, PROBE_TRANSPORT_TEXT, PROBE_TURN_TIMEOUT_MS, probeAckText,
  type ProbeFailureClass, type ProbeFailureCode,
} from '@jeeta/contracts';
import type { Clock, Sleeper } from '@jeeta/kernel';
import { classifyProbeFailure } from '../../domain/probes/failure-class';
import type { MonitorState } from '../monitor-state';
import type { PhoneProbeClient, PhoneProbeObservation } from '../ports/phone-probe.port';
import type { ProbeMarkerSigner } from '../ports/probe-marker.port';
import type { ProbeRunIo, ProbeScenario, ProbeScenarioResult } from '../ports/probe-scenario.port';
import type { ProbeRunRecord } from '../ports/records';
import { RUN_DEADLINE_RESERVE_MS } from './email-probe.scenario';

export type PhoneProbeKind = 'WHATSAPP' | 'INSTAGRAM';
/** Contracts §6.6(h): poll observe every 5 s. */
export const PHONE_PROBE_POLL_MS = 5_000;
/** A run id that never runs: readiness signs a token with it to learn whether the marker key is in memory. */
const READINESS_RUN_ID = '00000000-0000-7000-8000-000000000000';
/** The phone answers these intent failure codes for a device that could not be used (a SYSTEM_SIDE cause). */
const DEVICE_CODES: ReadonlySet<string> = new Set(['DEVICE_UNAVAILABLE']);

const failed = (failureClass: ProbeFailureClass, failureCode: ProbeFailureCode): ProbeScenarioResult =>
  ({ state: 'FAILED', failureClass, failureCode, failureTurn: 1 });

export class PhoneProbeScenario implements ProbeScenario {
  constructor(readonly kind: PhoneProbeKind, private readonly d: {
    state: MonitorState; clock: Clock; sleeper: Sleeper; signer: ProbeMarkerSigner; client: PhoneProbeClient; pollMs?: number;
  }) {}

  /** READY with a BUSINESS and a PROBE account of the channel and a marker key to sign the token with. */
  readiness(): Promise<'READY' | 'NOT_CONFIGURED'> {
    const t = this.d.state.targets.phone[this.kind];
    if (t === null || t.business === null || t.probe === null) return Promise.resolve('NOT_CONFIGURED');
    return Promise.resolve(this.d.signer.imToken(READINESS_RUN_ID, 'transport', t.probe.identity, t.business.identity).ok ? 'READY' : 'NOT_CONFIGURED');
  }

  async run(input: { run: ProbeRunRecord; deadlineMs: number }, io: ProbeRunIo, signal: AbortSignal): Promise<ProbeScenarioResult> {
    const { run } = input;
    const clock = this.d.clock;
    const t = this.d.state.targets.phone[this.kind];
    if (t === null || t.business === null || t.probe === null) return failed('PROBE_SIDE', 'PROBE_ACCOUNT_UNAVAILABLE');
    const token = this.d.signer.imToken(run.id, run.depth, t.probe.identity, t.business.identity);
    if (!token.ok) return failed('PROBE_SIDE', 'PROBE_INTERNAL');
    const text = `${run.depth === 'full' ? PROBE_FULL_QUESTION_TEXT : PROBE_TRANSPORT_TEXT} ${token.value}`;
    const windowStart = clock.monotonicMs();
    const sent = await this.d.client.send({ runId: run.id, channel: this.kind, depth: run.depth, text });
    if (!sent.ok) {
      io.step({ turn: 1, step: 'monitor.probe-sent', state: 'FAILED', at: clock.wallNow(), durationMs: null, detail: sent.error.code });
      switch (sent.error.code) {
        case 'PHONE_PROBE_ACCOUNT_MISSING': return failed('PROBE_SIDE', 'PROBE_ACCOUNT_UNAVAILABLE');
        case 'PHONE_RISK_NOT_ACCEPTED': return failed('PROBE_SIDE', 'PROBE_INTERNAL');
        // PHONE_DEVICE_PAUSED; the phone service unreachable (BUS_UNAVAILABLE) or not answering (COMMON_TIMEOUT, D50)
        default: return failed('SYSTEM_SIDE', 'DEVICE_UNAVAILABLE');
      }
    }
    io.step({ turn: 1, step: 'monitor.probe-sent', state: 'OK', at: clock.wallNow(), durationMs: null, detail: null });

    const deadline = Math.min(windowStart + PROBE_TURN_TIMEOUT_MS.PHONE, windowStart + input.deadlineMs - RUN_DEADLINE_RESERVE_MS);
    let last: PhoneProbeObservation | null = null;
    for (;;) {
      const o = await this.d.client.observe(run.id);
      if (o.ok) {                                                         // a failed observe keeps the last answer: never
        last = o.value;                                                   // one at all → timedOut sees null → DEVICE_UNAVAILABLE
        const matching = last.replies.find((r) => this.passes(run, r.text));
        if (matching !== undefined) {
          io.step({ turn: 1, step: 'monitor.probe-reply-seen', state: 'OK', at: clock.wallNow(), durationMs: null, detail: null });
          io.step({ turn: 1, step: 'monitor.probe-reply-verified', state: 'OK', at: clock.wallNow(), durationMs: null, detail: null });
          return { state: 'PASSED' };
        }
        if (last.intentState === 'FAILED') return this.probeSendFailed(last, io);
      }
      const left = deadline - clock.monotonicMs();
      if (left <= 0) break;
      await this.d.sleeper.sleep(Math.min(this.d.pollMs ?? PHONE_PROBE_POLL_MS, left), signal);
    }
    return this.timedOut(run, last, io);
  }

  private passes(run: ProbeRunRecord, text: string): boolean {
    return run.depth === 'full' ? text.toUpperCase().includes(PROBE_FULL_EXPECTED_TOKEN.toUpperCase()) : text.includes(probeAckText(run.id));
  }

  /** The probe's own send failed: INTENT_EXPIRED = the lease never came (DEFERRED, spec §9.1); a device code is the
   *  system's; any other code is the probe side's (contracts §6.6(h) failure classes). */
  private probeSendFailed(o: PhoneProbeObservation, io: ProbeRunIo): ProbeScenarioResult {
    io.step({ turn: 1, step: 'monitor.probe-reply-seen', state: 'MISSING', at: this.d.clock.wallNow(), durationMs: null, detail: o.intentFailureCode });
    if (o.intentFailureCode === 'INTENT_EXPIRED') return { state: 'DEFERRED' };
    if (o.intentFailureCode !== null && DEVICE_CODES.has(o.intentFailureCode)) return failed('SYSTEM_SIDE', 'DEVICE_UNAVAILABLE');
    return failed('PROBE_SIDE', 'PROBE_SEND_FAILED');
  }

  private timedOut(run: ProbeRunRecord, o: PhoneProbeObservation | null, io: ProbeRunIo): ProbeScenarioResult {
    const at = this.d.clock.wallNow();
    if (o !== null && o.intentState === 'QUEUED') {                     // the device lease never came (spec §9.1)
      io.step({ turn: 1, step: 'monitor.probe-reply-seen', state: 'MISSING', at, durationMs: null, detail: 'DEFERRED' });
      return { state: 'DEFERRED' };
    }
    const hopSeen = io.hopsOf(run.id).some((h) => h.hop === 'phone.im-inbound-observed');
    const inboundSeen = (o !== null && o.businessObservedAt !== null) || hopSeen;
    const replies = o?.replies ?? [];
    io.step({ turn: 1, step: replies.length > 0 ? 'monitor.probe-reply-verified' : 'monitor.probe-reply-seen', state: replies.length > 0 ? 'FAILED' : 'MISSING', at, durationMs: null, detail: replies.length > 0 ? 'WRONG_CONTENT' : null });
    const probeSide = o === null ? null
      : !inboundSeen && o.intentState === 'UNCONFIRMED' ? 'PROBE_SEND_FAILED' as const
        : inboundSeen && replies.length === 0 && !o.probeSideHealthy ? 'PROBE_ACCOUNT_UNAVAILABLE' as const
          : null;
    const deviceStuck = o === null || o.intentState === 'RUNNING' || o.intentState === 'VERIFYING';
    const verdict = classifyProbeFailure({
      kind: this.kind, probeSide, markerMissing: false, deviceUnavailable: !inboundSeen && deviceStuck,
      inboundSeen, businessInboxHealthy: false, laterHop: replies.length > 0 ? 'WRONG_CONTENT' : 'NO_REPLY',
    });
    return failed(verdict.failureClass, verdict.failureCode);
  }
}
```

`docs/v2/contracts.md` §6.6(h) already holds the merged "Phone scenario" bullet (D327): verify it is present —
`grep -n 'Phone scenario (plans 12 C12-8 and 13 C13-10, merged' docs/v2/contracts.md` prints one line — and run
`pnpm contracts:check` from `v2/` (exit 0). Nothing is inserted. Each outcome that bullet names has its case above
(the two no-answer cases included: probe-send not answered, and no successful observe until the deadline).

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/application/probes`
Expected: `phone-probe.scenario` 12 passed, and plan 09's `email-probe.scenario` suite still green.

- [ ] **Step 5: Commit**

```bash
git add v2/services/monitor/src/application/probes/phone-probe.scenario.ts v2/services/monitor/src/application/probes/phone-probe.scenario.spec.ts \
  && git commit -m "feat(v2-monitor): run the phone probe and class its failures where they happen"
```

---

### Task 17: The monitor runs the Instagram probe

**Files:**
- Create: `v2/services/monitor/src/composition/phone-probes.ts`
- Modify: `v2/services/monitor/src/composition/wiring.ts` (after plan 09 Task 6's `EMAIL` scenario block)
- Test: `v2/services/monitor/src/composition/phone-probes.spec.ts`

**Interfaces:**
- Consumes: Task 15 `BusPhoneProbeClient`, Task 16 `PhoneProbeScenario`; plan 09 `ContractProbeMarkerSigner(ring: () => ProbeMarkerKeyRing | null)` (`adapters/outbound/crypto/probe-marker.adapter.ts`), `probeConfig.ring()`; plan 03's `scenarios` map, `commands` (the CommandBus client of `wiring.ts`), `state`, `clock`, `sleeper`.
- Produces (owner, D327): `PHONE_PROBE_KINDS: readonly PhoneProbeKind[] = ['INSTAGRAM']` (plan 13 appends `'WHATSAPP'`), `phoneProbeScenarios(d: { state: MonitorState; clock: Clock; sleeper: Sleeper; signer: ProbeMarkerSigner; client: PhoneProbeClient }): Array<[ProbeKind, ProbeScenario]>`, and the one wiring loop `phoneProbeScenarios({ state, clock, sleeper, signer: new ContractProbeMarkerSigner(() => probeConfig.ring()?.ring ?? null), client: new BusPhoneProbeClient(commands) })` in `wiring.ts`; the monitor's `INSTAGRAM` scenario, `READY` once both Instagram accounts are known and the marker key is in memory.

- [ ] **Step 1: Write the failing test**

`v2/services/monitor/src/composition/phone-probes.spec.ts`:

```ts
// v2/services/monitor/src/composition/phone-probes.spec.ts — the monitor runs the Instagram probe once both Instagram
// accounts are known and the marker key is in memory (contracts §6.6(h)).
import { domainError, err } from '@jeeta/kernel';
import { FakeProbeMarkerSigner } from '../../test/fakes/email-probe.fake';
import { makeHarness } from '../../test/fakes/monitor-harness';
import { FakePhoneProbeClient } from '../../test/fakes/phone-probe.fake';
import { phoneProbeScenarios } from './phone-probes';

describe('phoneProbeScenarios', () => {
  it('registers INSTAGRAM, READY only with both Instagram accounts and a marker key', async () => {
    const h = makeHarness();
    const signer = new FakeProbeMarkerSigner();
    const entries = phoneProbeScenarios({ state: h.state, clock: h.clock, sleeper: h.clock, signer, client: new FakePhoneProbeClient() });
    expect(entries.map(([k]) => k)).toEqual(['INSTAGRAM']);
    const scenario = entries[0]?.[1];
    expect(await scenario?.readiness()).toBe('NOT_CONFIGURED');
    h.state.targets.phone.INSTAGRAM = {
      business: { appAccountId: '0192d000-0000-7000-8000-0000000000c1', deviceId: '0192d000-0000-7000-8000-0000000000d1', identity: 'jeeta-fixture-business', aiEnabled: true },
      probe: { appAccountId: '0192d000-0000-7000-8000-0000000000c2', identity: 'jeeta-fixture-probe' },
    };
    expect(await scenario?.readiness()).toBe('READY');
    const keyless = phoneProbeScenarios({
      state: h.state, clock: h.clock, sleeper: h.clock, client: new FakePhoneProbeClient(),
      signer: { mailHeader: () => err(domainError('COMMON_INTERNAL', 'no key')), imToken: () => err(domainError('COMMON_INTERNAL', 'no key')) },
    });
    expect(await keyless[0]?.[1].readiness()).toBe('NOT_CONFIGURED');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/composition/phone-probes.spec.ts`
Expected: FAIL — `Cannot find module './phone-probes'`.

- [ ] **Step 3: Implement**

`v2/services/monitor/src/composition/phone-probes.ts`:

```ts
// v2/services/monitor/src/composition/phone-probes.ts — the phone probe scenarios the monitor runs (spec §8.4, §9.1;
// contracts §6.6(h) "Phone scenario"; owner plan 12, D327). Plan 12 registers INSTAGRAM; plan 13 appends WHATSAPP to
// PHONE_PROBE_KINDS (giving ['INSTAGRAM', 'WHATSAPP']) and adds no other loop to wiring.ts.
import type { Clock, Sleeper } from '@jeeta/kernel';
import type { ProbeKind } from '@jeeta/contracts';
import type { MonitorState } from '../application/monitor-state';
import type { PhoneProbeClient } from '../application/ports/phone-probe.port';
import type { ProbeMarkerSigner } from '../application/ports/probe-marker.port';
import type { ProbeScenario } from '../application/ports/probe-scenario.port';
import { PhoneProbeScenario, type PhoneProbeKind } from '../application/probes/phone-probe.scenario';

export const PHONE_PROBE_KINDS: readonly PhoneProbeKind[] = ['INSTAGRAM'];

export function phoneProbeScenarios(d: { state: MonitorState; clock: Clock; sleeper: Sleeper; signer: ProbeMarkerSigner; client: PhoneProbeClient }):
  Array<[ProbeKind, ProbeScenario]> {
  return PHONE_PROBE_KINDS.map((kind) => [kind, new PhoneProbeScenario(kind, d)]);
}
```

In `v2/services/monitor/src/composition/wiring.ts`:

1. Next to plan 09's imports add:
   ```ts
   import { BusPhoneProbeClient } from '../adapters/outbound/bus/phone-probe.bus-adapter';
   import { phoneProbeScenarios } from './phone-probes';
   ```
2. Right after plan 09's block that ends
   ```ts
       ledger: new BusMailLedgerReader(commands, ids), ...(overrides.emailProbe === undefined ? {} : { timing: overrides.emailProbe }),
     }));
   }
   ```
   add:
   ```ts
   for (const [kind, scenario] of phoneProbeScenarios({
     state, clock, sleeper, signer: new ContractProbeMarkerSigner(() => probeConfig.ring()?.ring ?? null), client: new BusPhoneProbeClient(commands),
   })) {
     if (!scenarios.has(kind)) scenarios.set(kind, scenario);
   }
   ```

- [ ] **Step 4: Run it and see it pass; the monitor's unit lane**

Run from `v2/`: `pnpm --filter @jeeta/monitor exec jest --config jest.config.cjs src/composition/phone-probes.spec.ts && pnpm --filter @jeeta/monitor test && pnpm --filter @jeeta/monitor exec tsc -p tsconfig.json --noEmit`
Expected: `Tests: 1 passed, 1 total`; the whole monitor unit lane green; exit 0.

- [ ] **Step 5: Commit**

```bash
git add v2/services/monitor/src/composition/phone-probes.ts v2/services/monitor/src/composition/phone-probes.spec.ts v2/services/monitor/src/composition/wiring.ts \
  && git commit -m "feat(v2-monitor): register the Instagram probe scenario"
```

---

### Task 18: The console starts the canary turns (C12-9)

**Files:**
- Modify: `v2/console/src/phone/AccountsPanel.tsx`, `v2/console/src/phone/phone-api.ts`, `v2/console/src/phone/PhoneScreen.test.tsx` (plan 11 Task 38)

**Interfaces:**
- Consumes: plan 11 Task 38 `AccountsPanel`, `PHONE_SCREEN_SUBJECTS`, `phoneLive`, `appAccountView`, `versionView`; contracts `v2.monitor.cmd.run-probe` (`MonRunProbeRequest { kind, depth, count ≤ 100 }` → `{ runIds, firstStartsAt }`), D197.
- Produces: the button "Kanarya turlarını başlat" on an unvalidated BUSINESS account, asking for `min(100, requiredTurns − canaryTurns)` transport turns of the account's channel.

The canary needs counted probe turns (D197); the monitor schedules a series with `count > 1` `CANARY_SPACING_MS`
apart (plan 03). The owner starts them from the account's row instead of typing a command.

- [ ] **Step 1: Write the failing test**

`v2/console/src/phone/PhoneScreen.test.tsx`:

```diff
--- a/v2/console/src/phone/PhoneScreen.test.tsx
+++ b/v2/console/src/phone/PhoneScreen.test.tsx
@@ -114,6 +114,16 @@
     await waitFor(() => expect(f.of('v2.phone.cmd.sync-thread')[0]?.input).toEqual({ appAccountId: BUSINESS_ID, threadId: null }));
   });
 
+  it('starts the missing canary turns of an unvalidated Instagram version, at most 100 (plan 12, D197)', async () => {
+    const user = userEvent.setup();
+    const f = fakeApi({ 'v2.phone.q.journal': JOURNAL, 'v2.monitor.cmd.run-probe': { runIds: [JOB_ID], firstStartsAt: T0 } });
+    const ig = appAccountView({ channel: 'INSTAGRAM', packageName: 'com.instagram.android', identity: { kind: 'IG_USERNAME', value: 'jeeta-fixture-business' }, versionName: '400.0.0.1', validated: false, automationMode: 'CANARY' });
+    wrap(<PhoneScreen api={f.api} live={phoneLive({ accounts: [ig], versions: [versionView({ packageName: 'com.instagram.android', versionName: '400.0.0.1', validatedAt: null, canaryTurns: 40 })] })} stream={LIVE} readOnly={false} />);
+    await user.click(screen.getByRole('button', { name: 'Kanarya turlarını başlat' }));
+    expect(await screen.findByText(/1 kanarya turu sıraya alındı/)).toBeInTheDocument();
+    expect(f.of('v2.monitor.cmd.run-probe')[0]?.input).toEqual({ kind: 'INSTAGRAM', depth: 'transport', count: 60 });
+  });
+
   it('the journal shows each step with its evidence; FAILED never looks sent', async () => {
     const user = userEvent.setup();
     const f = fakeApi({
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/console exec vitest run src/phone`
Expected: FAIL — `Unable to find an accessible element with the role "button" and name "Kanarya turlarını başlat"`.

- [ ] **Step 3: Implement**

`v2/console/src/phone/AccountsPanel.tsx`:

```diff
--- a/v2/console/src/phone/AccountsPanel.tsx
+++ b/v2/console/src/phone/AccountsPanel.tsx
@@ -1,6 +1,6 @@
 // v2/console/src/phone/AccountsPanel.tsx — the app accounts (business / probe): version and canary, mode, login, sends;
 // change a mode (AUTO is confirmed; a halt is lifted only with a reason, after its minimum time), re-read the chat list,
-// validate a canary version (spec §7.5 "Sürüm kapısı", §7.8).
+// start the canary probe turns of an unvalidated version, validate a canary version (spec §7.5 "Sürüm kapısı", §7.8).
 import { useState } from 'react';
 import { RPC, type AppAccountView } from '@jeeta/contracts';
 import { Panel } from '../board/panels';
@@ -74,6 +74,12 @@
     await api.call('v2.phone.cmd.sync-thread', { appAccountId: a.id, threadId: null }, RPC['v2.phone.cmd.sync-thread'].response);
     return { tone: 'success', text: `${a.displayName}: sohbet listesi yeniden okunacak.` };
   });
+  /** Plan 12: the canary needs counted probe turns (D197); the monitor runs them CANARY_SPACING_MS apart. */
+  const canary = (a: AppAccountView, v: VersionView | undefined) => action.run(`canary:${a.id}`, async () => {
+    const count = Math.min(100, Math.max(1, (v?.requiredTurns ?? 100) - (v?.canaryTurns ?? 0)));
+    const r = await api.call('v2.monitor.cmd.run-probe', { kind: a.channel, depth: 'transport', count }, RPC['v2.monitor.cmd.run-probe'].response);
+    return { tone: 'success', text: `${a.displayName}: ${r.runIds.length} kanarya turu sıraya alındı; ilki ${formatDateTime(r.firstStartsAt)}.` };
+  });
   const validate = (a: AppAccountView, pkg: BusinessPackage, versionName: string, fixturesRef: string) => action.run(`validate:${a.id}`, async () => {
     const v = await api.call('v2.phone.cmd.validate-app-version', { packageName: pkg, versionName, fixturesRef, note: null }, RPC['v2.phone.cmd.validate-app-version'].response);
     return { tone: 'success', text: `${v.versionName} sürümü doğrulandı.` };
@@ -111,6 +117,9 @@
                     <div className="flex flex-wrap gap-1">
                       <Button size="sm" variant="outline" disabled={locked} onClick={() => setEditing(a.id)}>Kipi değiştir</Button>
                       <Button size="sm" variant="ghost" disabled={locked} loading={action.busy === `sync:${a.id}`} onClick={() => void sync(a)}>Sohbetleri yeniden oku</Button>
+                      {canValidate && (
+                        <Button size="sm" variant="ghost" disabled={locked} loading={action.busy === `canary:${a.id}`} onClick={() => void canary(a, v)}>Kanarya turlarını başlat</Button>
+                      )}
                       {canValidate && a.versionName !== null && ref !== null && isBusinessPackage(a.packageName) && (
                         <Button size="sm" variant="ghost" disabled={locked} loading={action.busy === `validate:${a.id}`}
                           onClick={() => void validate(a, a.packageName as BusinessPackage, a.versionName as string, ref)}>Sürümü doğrula</Button>
```

`v2/console/src/phone/phone-api.ts` (plan 11's route test then proves the subject's route, `POST /api/monitor/probes/run`):

```diff
--- a/v2/console/src/phone/phone-api.ts
+++ b/v2/console/src/phone/phone-api.ts
@@ -17,4 +17,5 @@
 export const PHONE_SCREEN_SUBJECTS = [
   'v2.phone.cmd.set-mode', 'v2.phone.cmd.device-recover', 'v2.phone.cmd.manual-input', 'v2.phone.cmd.validate-app-version',
   'v2.phone.cmd.sync-thread', 'v2.phone.q.journal', 'v2.phone.q.screen', 'v2.phone.q.evidence',
+  'v2.monitor.cmd.run-probe',   // plan 12: the canary turns of an unvalidated version
 ] as const satisfies readonly RpcSubject[];
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/console typecheck && pnpm --filter @jeeta/console exec vitest run src/phone`
Expected: `Test Files 3 passed`, `Tests 16 passed` (PhoneScreen 9, phone-routes 3, phone-labels 4).

- [ ] **Step 5: Commit**

```bash
git add v2/console/src/phone/AccountsPanel.tsx v2/console/src/phone/phone-api.ts v2/console/src/phone/PhoneScreen.test.tsx \
  && git commit -m "feat(v2-console): start the canary turns of an unvalidated version"
```

---

### Task 19: The goal on the simulated phone

**Files:**
- Test: `v2/services/phone/test/instagram/instagram-dm.goal.spec.ts`

**Interfaces:**
- Consumes: Tasks 2–14 (the flows over data derived by Task 13 from the synthetic recording); plan 11 `FlowRunner`, `IngestObservations`, `RingThreadKeyHasher`, `RawAdbUiDriver`, `UiBackendManager`, `DeviceLease`, `createFlowRegistry`, `messagesOf`, `memoryWorld`, `rows`; plan 05 `FakeAppium` (`v2/services/phone/test/fakes/fake-host.fake.ts`).
- Produces: the plan's goal proven without a phone: inbound → ledger, reply into the chat opened from the inbox row with `TAP_INTENDED` before `SET_TEXT`, a message request accepted by its conversation key, the probe app writing to the business by `ig.me` with `VERIFY_RECIPIENT`, a reply verified in a full chat that scrolls when it arrives.

The test uses data derived from a recording (Task 13) — the same path production data takes in Task 21 — and a
tap double for the synthetic Send button (production taps the recorded one in `send-tap.ts`).

- [ ] **Step 1: Write the test**

`v2/services/phone/test/instagram/instagram-dm.goal.spec.ts`:

```ts
// v2/services/phone/test/instagram/instagram-dm.goal.spec.ts — plan 12's goal on the simulated phone: data DERIVED from
// a recording (here the synthetic one, Task 13) drives the whole Instagram path — a customer's message is read from the
// notification dump into the ledger, the reply is typed after TAP_INTENDED into the chat opened from the inbox row and
// verified in its bubble, a message request is accepted by its conversation key, and the probe app writes to the
// business account by ig.me with the header checked. The real apps are proven by Tasks 21, 23 and 24.
import type { Result } from '@jeeta/kernel';
import type { HopMark, LeaseGuard, UiDriver, UiError } from '@jeeta/contracts';
import { RawAdbUiDriver } from '../../src/adapters/outbound/adb/raw-adb-ui-driver.adapter';
import { RingThreadKeyHasher } from '../../src/adapters/outbound/crypto/thread-key-hasher.adapter';
import { createInstagramFlow } from '../../src/application/flows/com.instagram.android/instagram.flow';
import { createInstagramLiteFlow } from '../../src/application/flows/com.instagram.lite/instagram-lite.flow';
import type { AppFlow } from '../../src/application/flows/app-flow';
import { FlowRunner, type FlowHooks } from '../../src/application/flows/flow-runner';
import { DeviceLease } from '../../src/application/lease/device-lease';
import { IngestObservations } from '../../src/application/observations/ingest-observations';
import type { AppAccountRecord } from '../../src/application/ports/app-account.repository.port';
import type { ThreadRecord } from '../../src/application/ports/thread.repository.port';
import { UiBackendManager } from '../../src/application/ui/ui-backend-manager';
import { AcceptMessageRequestJob } from '../../src/application/use-cases/accept-message-request-job.use-case';
import { RequestMessageAcceptance } from '../../src/application/use-cases/request-message-acceptance.use-case';
import { createFlowRegistry } from '../../src/composition/flows';
import { messagesOf } from '../../src/domain/notifications/candidates';
import { FakeAppium } from '../fakes/fake-host.fake';
import { deriveIgData } from '../recorded/derive';
import { syntheticBusinessRecording, syntheticProbeRecording } from '../recorded/synthetic-recording';
import { IgPhoneSim, type IgPeer } from '../support/ig-sim';
import { BUSINESS, CUSTOMER_IG, PROBE, SYN_SEND_CHAIN } from '../support/ig-synthetic';
import { memoryWorld } from '../support/memory-world';
import { accountRow, deviceRow, intentRow, T } from '../support/rows';

const TZ = 'Europe/Istanbul';
const RISK = { accepted: () => true, lastReadAgeMs: () => 0 };

/** The tests' Send tap: the synthetic Send button (production taps the recorded one, send-tap.ts). */
const synSendTap = {
  async tapSend(input: { targetPackage: string; ui: UiDriver; guard: LeaseGuard; timeoutMs: number }): Promise<Result<void, UiError>> {
    const b = await input.ui.find(SYN_SEND_CHAIN, { timeoutMs: input.timeoutMs });
    return b.ok ? input.ui.tap(b.value, input.guard) : b;
  },
};

async function rig() {
  const w = memoryWorld();
  const sim = new IgPhoneSim(w.clock);
  const businessFlow = createInstagramFlow(deriveIgData(syntheticBusinessRecording()).data);
  const probeFlow = createInstagramLiteFlow(deriveIgData(syntheticProbeRecording()).data);
  const d = deviceRow({ serial: sim.serial });
  await w.devices.insertSeen(null as never, d);
  await w.devices.setMode(null as never, T, d.id, 'AUTO', 'test', w.clock.wallNow());
  const device = await w.devices.get(T, d.id);
  if (device === null) throw new Error('no device');
  const ig = { channel: 'INSTAGRAM' as const, identityKind: 'IG_USERNAME' as const, versionName: '1.0.0-syn' };
  const business = accountRow(d.id, { ...ig, packageName: 'com.instagram.android', identityValue: BUSINESS.username, displayName: BUSINESS.displayName });
  const probe = accountRow(d.id, { ...ig, role: 'PROBE', packageName: 'com.instagram.lite', identityValue: PROBE.username, displayName: PROBE.displayName, probeCounterpartId: business.id });
  w.accounts.rows.push(business, probe);
  const hops: HopMark[] = [];
  const core = { ...w, hasher: new RingThreadKeyHasher(`pk1:${Buffer.alloc(32, 7).toString('base64')}`), hops: { publishHop: (m: HopMark): void => { hops.push(m); } } };
  const ingest = new IngestObservations(core, { automationModeOf: () => Promise.resolve('AUTO') });
  const ui = new UiBackendManager({ appium: sim.appium, raw: new RawAdbUiDriver({ adb: sim.adb, dumpTimeoutMs: 1_000, callTimeoutMs: 1_000, pollMs: 1 }), adb: sim.adb, appiumStatus: new FakeAppium(), clock: w.clock, callTimeoutMs: 1_000 });
  const hooks: FlowHooks = {
    onRestriction: () => Promise.resolve(), onUnknownDialog: () => Promise.resolve(), onSecurityDialog: () => undefined,
    onVersionChanged: () => Promise.resolve(), afterStep: () => Promise.resolve(),
  };
  const runner = new FlowRunner({
    core, ui, adb: sim.adb, permit: { check: () => Promise.resolve({ decision: 'allow' }) }, halted: { read: () => Promise.resolve('running') },
    sendTap: synSendTap, ingest, sleeper: { sleep: () => Promise.resolve() }, riskGate: RISK, hooks, stepTimeoutMs: 200, callTimeoutMs: 1_000,
  });
  const lease = new DeviceLease({ clock: w.clock, scheduler: w.clock, bootId: 'boot' });
  const flows = createFlowRegistry([{ accountPackage: 'com.instagram.android', flow: businessFlow }, { accountPackage: 'com.instagram.lite', flow: probeFlow }]);

  /** One notification poll of `account`'s app, read into the ledger as the reader does. */
  async function read(account: AppAccountRecord, flow: AppFlow): Promise<{ thread: ThreadRecord; messageKeys: string[] }> {
    const polled = await sim.notifications.poll(sim.serial, ['com.instagram'], 800);
    const record = polled.ok ? polled.records.find((r) => r.packageName === account.packageName) : undefined;
    const key = record === undefined ? null : flow.threadKeyOf(record);
    if (record === undefined || key === null || key === 'ignore') throw new Error(`no Instagram notification for ${account.packageName}`);
    const r = await ingest.execute({
      account, key, source: 'NOTIFICATION', backlogBefore: new Date(0), timeZone: TZ,
      messages: messagesOf(record).map((m) => ({ ...flow.classifyMessage(m, record), timeMs: m.timeMs, day: null, minute: null, ordinalInMinute: null, senderLabel: null, notificationKey: record.key, notifPostedAt: new Date(record.postedAtMs) })),
    });
    const thread = await w.threads.get(T, r.threadId ?? '');
    if (thread === null) throw new Error('no thread');
    return { thread, messageKeys: r.forwarded.map((id) => `obs:${id}`) };
  }

  /** A reply intent of `account` to `to` in `thread`, run by the ten-step flow under a REPLY lease. */
  async function reply(account: AppAccountRecord, flow: AppFlow, thread: ThreadRecord | null, to: IgPeer, replyToMessageKey: string | null, text: string) {
    const grant = lease.tryAcquire({ holder: 'REPLY' });
    if (grant === null) throw new Error('lease busy');
    const intent = intentRow({
      appAccountId: account.id, threadId: thread?.id ?? null, replyToMessageKey, recipientKind: 'IG_USERNAME', recipientValue: to.username, text,
      state: 'RUNNING', leaseToken: grant.token, startedAt: w.clock.wallNow(),
    });
    await w.intents.insert(null as never, intent);
    const outcome = await runner.run({
      intent, account, device: device as NonNullable<typeof device>, thread: thread === null ? null : await w.threads.get(T, thread.id), flow, grant,
      knownVersion: '1.0.0-syn', versionValidated: true, recipientIsPairedProbe: account.role === 'PROBE', timeZone: TZ,
    });
    grant.release();
    return { outcome, steps: w.journal.rows.filter((j) => j.intentId === intent.id).sort((a, b) => a.seq - b.seq).map((j) => (j.status === 'OK' ? j.step : `${j.step}:${j.status}`)) };
  }
  return { w, sim, business, probe, businessFlow, probeFlow, read, reply, lease, ui, ingest, flows, device, core };
}

describe('Instagram DM on the simulated phone, with data derived from a recording (plan 12 goal)', () => {
  it('a customer writes, the reply goes into the chat opened from the inbox row and is verified in its bubble', async () => {
    const r = await rig();
    r.sim.receive(r.sim.business, CUSTOMER_IG, 'Merhaba, kargom nerede?');
    const { thread, messageKeys } = await r.read(r.business, r.businessFlow);
    expect(thread).toMatchObject({ conversationKey: `ig:syn-th-${CUSTOMER_IG.username}`, identityKind: 'IG_USERNAME', identityValue: CUSTOMER_IG.username, isMessageRequest: false });
    const sent = await r.reply(r.business, r.businessFlow, thread, CUSTOMER_IG, messageKeys[0] ?? null, 'Bugün kargoda 🚚 çğıİöşü');
    expect(sent.outcome).toMatchObject({ kind: 'settled', settlement: { state: 'SENT' } });
    expect(r.sim.delivered).toEqual([{ from: BUSINESS.username, to: CUSTOMER_IG.username, text: 'Bugün kargoda 🚚 çğıİöşü' }]);
    expect(sent.steps.indexOf('TAP_INTENDED')).toBeLessThan(sent.steps.indexOf('SET_TEXT'));
    expect(sent.steps).toContain('VERIFY_BUBBLE');
  });

  it('a message request is accepted by its conversation key, then answered', async () => {
    const r = await rig();
    r.sim.receive(r.sim.business, CUSTOMER_IG, 'İlk kez yazıyorum', { request: true });
    const { thread, messageKeys } = await r.read(r.business, r.businessFlow);
    expect(thread.isMessageRequest).toBe(true);
    const ask = new RequestMessageAcceptance({ core: r.core, riskGate: RISK });
    const op = { actor: { kind: 'operator' as const, id: 'op', stepUpAt: 0 } };
    expect(await ask.execute({ appAccountId: r.business.id, conversationKey: thread.conversationKey }, op)).toMatchObject({ ok: true });
    const job = new AcceptMessageRequestJob({
      core: r.core, flows: r.flows, lease: r.lease, ui: r.ui, adb: r.sim.adb, ingest: r.ingest, riskGate: RISK,
      device: () => ({ id: r.device?.id ?? '', serial: r.sim.serial, ready: true }), timeZone: () => TZ, stepTimeoutMs: 200, callTimeoutMs: 1_000,
    });
    const [pending] = r.w.jobs.pending('phone.accept-message-request');
    expect(await job.execute({ id: pending?.id ?? 'j', payload: { appAccountId: r.business.id, threadId: thread.id, requestedBy: 'op' } })).toEqual({ kind: 'done' });
    expect((await r.w.threads.get(T, thread.id))?.messageRequestAcceptedAt).not.toBeNull();
    expect(r.sim.business.threads.get(CUSTOMER_IG.username)?.request).toBe(false);
    const sent = await r.reply(r.business, r.businessFlow, await r.w.threads.get(T, thread.id), CUSTOMER_IG, messageKeys[0] ?? null, 'Hoş geldiniz');
    expect(sent.outcome).toMatchObject({ kind: 'settled', settlement: { state: 'SENT' } });
  });

  it('the probe app writes to the business by ig.me (header checked), and the business reads the probe token', async () => {
    const r = await rig();
    const token = 'PRB:0192d000-0000-7000-8000-00000000e002.transport.0000000000000000';
    const sent = await r.reply(r.probe, r.probeFlow, null, BUSINESS, null, `Merhaba, bu kısa bir bağlantı denemesidir. ${token}`);
    expect(sent.outcome).toMatchObject({ kind: 'settled', settlement: { state: 'SENT' } });
    expect(sent.steps).toContain('VERIFY_RECIPIENT');
    const { thread } = await r.read(r.business, r.businessFlow);
    expect(thread.identityValue).toBe(PROBE.username);
    expect(r.w.observations.rows.some((o) => o.appAccountId === r.business.id && (o.text ?? '').includes(token))).toBe(true);
  });

  it('a full chat scrolls by one when the reply arrives: the reply is still found below the anchor and verified, sent once', async () => {
    const r = await rig();
    r.sim.business.visibleRows = 3;                                          // the screen holds three messages
    for (const t of ['Merhaba', 'Bir sorum var', 'Kargom nerede?']) r.sim.receive(r.sim.business, CUSTOMER_IG, t);
    const { thread, messageKeys } = await r.read(r.business, r.businessFlow);
    const sent = await r.reply(r.business, r.businessFlow, thread, CUSTOMER_IG, messageKeys.at(-1) ?? null, 'Yarın teslim edilecek');
    expect(sent.outcome).toMatchObject({ kind: 'settled', settlement: { state: 'SENT' } });
    expect(r.sim.delivered.map((d) => d.text)).toEqual(['Yarın teslim edilecek']);
  });
});
```

- [ ] **Step 2: Prove it can fail**

In `v2/services/phone/src/domain/apps/instagram-family/inbox-parser.ts`, function `pickInboxRow`, delete the line that
starts `  if (hits.length === 0 && !t.requirePreview && user !== null && text0 !== null)`, then run from `v2/`:
`pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/instagram`
Expected: FAIL — 3 failed: both replies settle `FAILED` (`UI_STEP_FAILED`, `ROW_NOT_FOUND`: the notification titled
the customer by username, the inbox row shows the display name) and the accept job ends `NOT_A_REQUEST_SCREEN`. Restore
the line. Then, in `thread-parser.ts`, replace `ordinalInMinute: ordinal` with `ordinalInMinute: bubbles.length` and run
the same command: 1 failed — the full-chat reply settles `UNCONFIRMED` (`TAP_UNVERIFIED`: the anchor moved when the
chat scrolled). Restore it.

- [ ] **Step 3: Implement**

Nothing: Tasks 2–14 make it pass.

- [ ] **Step 4: Run it and see it pass; the phone's unit lane**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/instagram && pnpm --filter @jeeta/phone test && pnpm --filter @jeeta/phone exec tsc -p tsconfig.json --noEmit`
Expected: `Tests: 4 passed, 4 total`; the unit lane green (plan 11's suites and Tasks 1–19's); exit 0.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/test/instagram/instagram-dm.goal.spec.ts \
  && git commit -m "test(v2-phone): prove the Instagram path on the simulated phone with derived data"
```

---

### Task 20: The owner records both Instagram apps (manual; needs the phone and the risk acceptance)

**Files:**
- Create: `v2/services/phone/test/fixtures/com.instagram.android/<business app version>/**`, `v2/services/phone/test/fixtures/com.instagram.lite/<Lite version>/**` (the recorder's sanitised output; the version directory names are printed by the recorder)

**Interfaces:**
- Consumes: Task 12's `rec-ig` command and runbook §2; Task 1's `RECORD-CASES` line; contingency Tasks 25 and 26 done where their `RUN` line was printed.
- Produces: one recording per app in the layout of C12-3, scanned clean, for Task 21.

Only the owner can do this: it needs the phone with both accounts logged in by hand and the risk acceptance. An
executor without the phone stops here, reports "Task 20 needs the owner", and resumes at Task 21 once the fixtures
are committed.

- [ ] **Step 1: The gate, once more**

Run from `v2/`: `node tools/experiments-gate/check-instagram-experiments.mjs`
Expected: exit 0; a printed `RUN Task 25` stopped the plan (you are not here) and a printed `RUN Task 26` has its
commit on the branch (`git log --oneline main..HEAD`); note the `RECORD-CASES` value.

- [ ] **Step 2: Record the business app**

Follow `v2/docs/runbooks/instagram-dm.md` §2 steps 1–2 with `rec-ig business --cases <RECORD-CASES>`.
Expected: the recorder ends with `Recorded <n> screens and <m> notification cases of com.instagram.android <version>.`
— at least 6 screens (`feed`, `inbox`, `thread-inbound`, `thread-draft`, `thread-outbound`, `profile`) and 4
notification cases (`notif-text`, `notif-text-2`, the photo, `notif-text-3`).

- [ ] **Step 3: Record the probe app**

§2 step 3: `rec-ig probe` (skip when Task 26 ran). Expected: `Recorded 5 screens and 2 notification cases of
com.instagram.lite <version>.` (6 with the optional pending capture). Then §2 step 4 (start `jeeta-phone` again).

- [ ] **Step 4: Copy, scan and read the fixtures**

§2 step 5 for each package. Expected: `pnpm scan:test-data` exits 0, the grep prints `clean`, and the files you open
hold nothing but masks, tokens, placeholders, aliases and approved wording.

- [ ] **Step 5: Commit the fixtures, then delete the raw captures (§2 step 6)**

```bash
git add v2/services/phone/test/fixtures/com.instagram.android v2/services/phone/test/fixtures/com.instagram.lite \
  && git commit -m "test(v2-phone): add the sanitised recordings of Instagram and Instagram Lite"
```

---

### Task 21: The generated driver data and the recorded conformance suite

**Files:**
- Create: `v2/services/phone/test/recorded/generate-driver-data.spec.ts`, `v2/services/phone/test/recorded/recorded-conformance.spec.ts`
- Create (generated by the first test): `v2/services/phone/src/domain/apps/com.instagram.android/recorded-data.ts`, `v2/services/phone/src/domain/apps/com.instagram.android/selectors.ts`, `v2/services/phone/src/domain/apps/com.instagram.lite/recorded-data.ts`, `v2/services/phone/src/domain/apps/com.instagram.lite/selectors.ts` (the Lite pair only when Task 26 did not run: it removes Lite from `RECORDED_PACKAGES`)

**Interfaces:**
- Consumes: Task 13 (`deriveIgData`, `recordingsOf`, `RECORDED_PACKAGES`, `GENERATED`, `renderDataModule`, `renderSelectorsModule`, `PEER`, `IG_RESTRICTION_TEXTS`); Task 20's fixtures; Tasks 4–6 parsers; plan 11 `classifyScreen`, `resolveChain`, `parseNotificationDump`, `messagesOf`.
- Produces: `INSTAGRAM_DATA: IgDriverData`, `INSTAGRAM_PACKAGE = 'com.instagram.android'`, `SEND_BUTTON_INSTAGRAM: UiSelectorChain`, `INSTAGRAM_LITE_DATA`, `INSTAGRAM_LITE_PACKAGE = 'com.instagram.lite'`, `SEND_BUTTON_INSTAGRAM_LITE` — generated, never edited by hand; the conformance suite over every recorded version.

- [ ] **Step 1: Write the tests**

`v2/services/phone/test/recorded/generate-driver-data.spec.ts`:

```ts
// v2/services/phone/test/recorded/generate-driver-data.spec.ts — the production driver data and Send chains are the
// derivation of the newest recording of each package (spec §7.5 "Sürücüler"): this test fails while a generated module
// differs from it, and with UPDATE_DRIVER_DATA=1 it (re)writes them. Nothing is typed by hand.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { deriveIgData } from './derive';
import { recordingsOf } from './manifest';
import { GENERATED, RECORDED_PACKAGES, renderDataModule, renderSelectorsModule } from './render-data';

const APPS = join(__dirname, '..', '..', 'src', 'domain', 'apps');
const WRITE = process.env['UPDATE_DRIVER_DATA'] === '1';

describe.each(RECORDED_PACKAGES)('generated driver data of %s', (pkg) => {
  it('equals the derivation of its newest recording (regenerate: UPDATE_DRIVER_DATA=1)', () => {
    const recordings = recordingsOf(pkg);
    const newest = recordings[recordings.length - 1];
    if (newest === undefined) throw new Error(`no recording of ${pkg} under test/fixtures/${pkg}/: record it first (runbook instagram-dm.md §2)`);
    const derived = deriveIgData(newest);
    const names = GENERATED[pkg];
    const modules: Record<string, string> = {
      'recorded-data.ts': renderDataModule(derived.data, names),
      'selectors.ts': renderSelectorsModule(pkg, derived.data.versionName, derived.sendChain, names),
    };
    for (const [file, text] of Object.entries(modules)) {
      const path = join(APPS, pkg, file);
      if (WRITE) { mkdirSync(dirname(path), { recursive: true }); writeFileSync(path, text); }
      expect(existsSync(path) ? readFileSync(path, 'utf8') : `(${path} is missing)`).toBe(text);
    }
  });
});
```

`v2/services/phone/test/recorded/recorded-conformance.spec.ts`:

```ts
// v2/services/phone/test/recorded/recorded-conformance.spec.ts — every recorded version of the Instagram apps, read by
// the production parsers with the data derived from it (spec §7.5; PLAN-RULES 4: adapters against recorded fixtures).
// Both dumps of every screen are read: Appium's and the raw-adb backend's uiautomator dump.
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { UiSelectorChain } from '@jeeta/contracts';
import { parseIgInbox, pickInboxRow } from '../../src/domain/apps/instagram-family/inbox-parser';
import { classifyIgMessage, igThreadKeyOf } from '../../src/domain/apps/instagram-family/notification';
import { parseIgThread } from '../../src/domain/apps/instagram-family/thread-parser';
import { messagesOf } from '../../src/domain/notifications/candidates';
import { parseNotificationDump } from '../../src/domain/notifications/parse-dumpsys';
import { classifyScreen } from '../../src/domain/screens/classify-screen';
import { parseUiDump, resolveChain } from '../../src/domain/ui/ui-dump';
import { deriveIgData, IG_RESTRICTION_TEXTS, PEER } from './derive';
import { recordingsOf, type Recording } from './manifest';
import { RECORDED_PACKAGES } from './render-data';

const RECORDINGS: Recording[] = RECORDED_PACKAGES.flatMap((p) => recordingsOf(p));
const DOC = process.env['DEVICE_EXPERIMENTS_MD'] ?? join(__dirname, '..', '..', '..', '..', '..', 'docs', 'v2', 'device-experiments.md');

const found = (xml: string, chain: UiSelectorChain | undefined): string => {
  const tree = parseUiDump(xml);
  return chain === undefined || tree === null ? 'NO_CHAIN' : resolveChain(tree, chain).kind;
};

it('every package has a recording', () => {
  for (const p of RECORDED_PACKAGES) expect([p, RECORDINGS.some((r) => r.manifest.packageName === p)]).toEqual([p, true]);
});

describe.each(RECORDINGS.map((r) => [`${r.manifest.packageName} ${r.manifest.versionName}`, r] as const))('recording %s', (_name, rec) => {
  const { data, sendChain } = deriveIgData(rec);
  const m = rec.manifest;
  const both = (c: (typeof m.captures)[number]): string[] => [rec.read(c.appium), rec.read(c.uiautomator)];

  it('every capture classifies as recorded on both backends (the feed as no class of its own)', () => {
    for (const c of m.captures) {
      for (const xml of both(c)) expect([c.name, classifyScreen(xml, data).screenClass]).toEqual([c.name, c.screenClass === 'OTHER' ? 'UNKNOWN' : c.screenClass]);
    }
  });

  it("every conversation screen parses: the run's messages with their directions, the draft in the compose field", () => {
    for (const c of m.captures.filter((x) => x.screenClass === 'CHAT')) {
      for (const xml of both(c)) {
        const q = parseIgThread(xml, data);
        expect([c.name, q === null]).toEqual([c.name, false]);
        const draft = c.compose === null ? null : c.tokens.find((t) => t.direction === 'OUTBOUND' && q?.composeText === t.token) ?? null;
        for (const t of c.tokens.filter((x) => x !== draft)) {
          expect([c.name, t.token, q?.bubbles.find((b) => b.text === t.token)?.direction ?? 'MISSING']).toEqual([c.name, t.token, t.direction]);
        }
        if (data.selectors['headerUsername'] !== undefined) expect(q?.identity).toEqual({ kind: 'IG_USERNAME', value: PEER.username });
      }
    }
  });

  it('every chain finds its node on its screens on both backends; the Send chain too', () => {
    const on = (cls: string, name: string, chain: UiSelectorChain | undefined): void => {
      for (const c of m.captures.filter((x) => x.screenClass === cls && (x.anchors.length === 0 || name === 'composeField' || x.anchors.some((a) => a.name === name) || !['threadHeader', 'directEntry', 'requestsEntry', 'acceptButton'].includes(name)))) {
        for (const xml of both(c)) expect([c.name, name, found(xml, chain)]).toEqual([c.name, name, 'found']);
      }
    };
    on('CHAT', 'composeField', data.selectors['composeField']);
    on('CHAT', 'messageList', data.selectors['messageList']);
    on('CHAT', 'headerTitle', data.selectors['headerTitle']);
    on('CHAT', 'threadHeader', data.selectors['threadHeader']);
    on('PROFILE', 'profileUsername', data.selectors['profileUsername']);
    if (m.role === 'BUSINESS') on('OTHER', 'directEntry', data.selectors['directEntry']);
    if (data.selectors['acceptButton'] !== undefined) on('MESSAGE_REQUEST', 'acceptButton', data.selectors['acceptButton']);
    const draft = m.captures.find((c) => c.anchors.some((a) => a.name === 'send'));
    for (const xml of draft === undefined ? [] : both(draft)) expect(found(xml, sendChain)).toBe('found');
  });

  it("business app: the peer's inbox row is found by its title", () => {
    if (m.role !== 'BUSINESS') return;
    const lists = m.captures.filter((c) => c.screenClass === 'CHAT_LIST').flatMap((c) => both(c).map((xml) => parseIgInbox(xml, data) ?? []));
    const picks = lists.map((rows) => pickInboxRow(rows, { title: PEER.name, username: null, lastInboundText: null, requirePreview: false }));
    expect(picks.some((p) => p.kind === 'row')).toBe(true);
  });

  it('notifications: one conversation key for the conversation (a request may differ), the recorded kinds, the request channel', () => {
    const keys = new Set<string>();
    for (const n of m.notifications) {
      const records = (parseNotificationDump(rec.read(n.file), 0) ?? []).filter((r) => r.packageName === m.packageName);
      const record = records.find((r) => n.token === null || messagesOf(r).some((x) => x.text.includes(n.token ?? ''))) ?? records[0];
      if (record === undefined) throw new Error(`${n.name}: no record`);
      const key = igThreadKeyOf(record, data);
      if (key === null || key === 'ignore') throw new Error(`${n.name}: no thread key`);
      if (n.case !== 'REQUEST') keys.add(key.conversationKey);
      if (data.ig.notification.identityField !== null) expect([n.name, key.identity]).toEqual([n.name, { kind: 'IG_USERNAME', value: PEER.username }]);
      if (n.case === 'REQUEST') expect(key.isMessageRequest).toBe(data.ig.notification.requestChannelIds.length > 0);
      const last = messagesOf(record)[messagesOf(record).length - 1];
      if (last === undefined) continue;
      const shape = classifyIgMessage(last, record, data);
      const kind = { PHOTO: 'MEDIA', VOICE: 'MEDIA', REACTION: 'REACTION', CALL: 'CALL' }[n.case as string] ?? 'TEXT';
      expect([n.name, shape.kind]).toEqual([n.name, kind]);
      if (kind === 'TEXT' && n.token !== null) expect(shape.text).toBe(n.token);
    }
    expect(keys.size).toBe(1);
  });

  it('a customer quoting the restriction wording inside the list never halts the app (C11-5)', () => {
    for (const c of m.captures.filter((x) => x.screenClass === 'CHAT' && x.tokens.length > 0)) {
      const token = c.tokens.find((t) => t.direction === 'INBOUND')?.token;
      if (token === undefined) continue;
      for (const text of IG_RESTRICTION_TEXTS) expect(classifyScreen(rec.read(c.appium).split(token).join(text), data).screenClass).toBe('CHAT');
    }
  });

  it('the conversation key field is the one experiment 2 recorded (D-NOTIF-STABLE-ID-IG)', () => {
    const doc = existsSync(DOC) ? readFileSync(DOC, 'utf8') : '';
    const recorded = [...doc.matchAll(/^- `D-NOTIF-STABLE-ID-IG`: `(\w+)`\s*$/gm)].at(-1)?.[1] ?? '(not recorded)';   // the newest run wins (Task 1)
    expect(data.ig.notification.keyField).toBe(recorded);
  });
});
```

- [ ] **Step 2: Run them and see the generator fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/recorded`
Expected: FAIL — `generated driver data of com.instagram.android …`: `Received: "(<v2>/services/phone/src/domain/apps/com.instagram.android/recorded-data.ts is missing)"` (`<v2>` = your checkout's absolute `v2` path)
(and the same for Lite). The conformance suite either passes or names the derivation error (Step 3's table).

- [ ] **Step 3: Generate**

Run from `v2/`: `UPDATE_DRIVER_DATA=1 pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/recorded/generate-driver-data.spec.ts`
Expected: `Tests: 2 passed, 2 total` and four new files under `services/phone/src/domain/apps/com.instagram.*/`.

If the derivation throws, its code says what the recording lacks; fix the recording (Task 20 again, the step named),
never the data:

| Code | What to do |
|---|---|
| `DERIVE_LIST_WITHOUT_ID` | Task 31 (stop) |
| `DERIVE_NO_STABLE_KEY` | the recording contradicts `D-NOTIF-STABLE-ID-IG`: re-run plan 05's experiment 2; if it is then `none`, Task 25 |
| `DERIVE_ANCHOR_MISMATCH`, `DERIVE_ANCHOR_MISSING` | record again and point at the control on the step that asks for it |
| `DERIVE_NO_COMPOSE` | record again; tap into the message field before pressing Enter on the draft step |
| `DERIVE_COMPOSE_HINT_NOT_APPROVED`, `DERIVE_PATTERN_NOT_APPROVED`, `DERIVE_CHAIN` | record again and approve the app's own wording it names (the empty field's hint, "sent a photo.", the control's description) |
| `DERIVE_STATUS_UNSEEN`, `DERIVE_PROBLEMS` (no status label proves a sent message) | record again; on the outbound step name the label exactly and say what it means |
| `DERIVE_NO_HEADER_TITLE`, `DERIVE_NO_PROFILE_USERNAME`, `DERIVE_INBOX_WITHOUT_ROW` | the `EXP_*_IG_NAME` / `_USERNAME` values did not match the screen exactly: record again with the exact values |
| `DERIVE_NO_DM_RECORD` | keep the app in the background during the notification steps; check `D-NOTIF-TEXT-IN-DUMP-IG` |
| `DERIVE_LIST_INCONSISTENT`, `DERIVE_BUBBLE_INCONSISTENT`, `DERIVE_NO_DIRECTION_RULE`, `DERIVE_NO_SCREEN_RULE` | record again (all optional captures included); a second failure is a Concern for the owner: stop |

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/recorded && pnpm --filter @jeeta/phone exec tsc -p tsconfig.json --noEmit`
Expected: every test passes — the generator 2, `derive.spec` 10, the conformance suite 1 + 7 per recorded version
(15 with one recording of each app); exit 0. Read the generated `selectors.ts` files: each holds only the Send chain.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/test/recorded/generate-driver-data.spec.ts v2/services/phone/test/recorded/recorded-conformance.spec.ts \
  v2/services/phone/src/domain/apps/com.instagram.android v2/services/phone/src/domain/apps/com.instagram.lite \
  && git commit -m "feat(v2-phone): generate the Instagram driver data from the recordings"
```

---

### Task 22: Production drives the two Instagram apps

When Task 1's gate printed `RUN Task 26 …`, do Task 26's Step 6 instead of this task (it registers the work-profile
probe); otherwise:

**Files:**
- Modify: `v2/services/phone/src/composition/flows.ts`, `v2/services/phone/src/adapters/outbound/apps/send-tap.ts` (plan 11 Tasks 19 and 17)
- Test: `v2/services/phone/test/registration/flows.instagram.spec.ts` (outside `src/`: plan 01c X10 lets only `send-tap.ts` name a Send chain there)

**Interfaces:**
- Consumes: Task 21's generated modules; Tasks 8–9; plan 11 `createFlowRegistry`, `FlowEntry`, `SendTap`.
- Produces: `PRODUCTION_FLOWS` with `com.instagram.android` → `createInstagramFlow(INSTAGRAM_DATA, INSTAGRAM_FLOW_OPTIONS)` and `com.instagram.lite` → `createInstagramLiteFlow(INSTAGRAM_LITE_DATA)`; `INSTAGRAM_FLOW_OPTIONS: InstagramFlowOptions` (contingency Tasks 27, 28 and 30 each add one line); `SEND_BUTTONS` gains the two recorded chains.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/registration/flows.instagram.spec.ts`:

```ts
// v2/services/phone/test/registration/flows.instagram.spec.ts — plan 12 Task 22 (outside src/: plan 01c X10 lets only
// send-tap.ts name a Send chain there): production drives the two Instagram
// apps with their generated data, and the Send tap of each is the recorded chain.
import { ok } from '@jeeta/kernel';
import type { LeaseGuard, UiDriver, UiSelectorChain } from '@jeeta/contracts';
import { SendTap } from '../../src/adapters/outbound/apps/send-tap';
import { igDriverDataProblems } from '../../src/domain/apps/instagram-family/ig-data';
import { INSTAGRAM_DATA } from '../../src/domain/apps/com.instagram.android/recorded-data';
import { SEND_BUTTON_INSTAGRAM } from '../../src/domain/apps/com.instagram.android/selectors';
import { INSTAGRAM_LITE_DATA } from '../../src/domain/apps/com.instagram.lite/recorded-data';
import { SEND_BUTTON_INSTAGRAM_LITE } from '../../src/domain/apps/com.instagram.lite/selectors';
import { createFlowRegistry, PRODUCTION_FLOWS } from '../../src/composition/flows';

describe('the production flow registry (plan 12)', () => {
  it('registers the business app and the probe app, each over usable generated data of its role', () => {
    const flows = createFlowRegistry(PRODUCTION_FLOWS);
    expect(flows.get('com.instagram.android')?.packageName).toBe('com.instagram.android');
    expect(flows.get('com.instagram.lite')?.packageName).toBe('com.instagram.lite');
    expect(flows.get('com.instagram.android')?.textEntry).toBe('after-tap-intended');
    expect([INSTAGRAM_DATA.ig.role, INSTAGRAM_LITE_DATA.ig.role]).toEqual(['BUSINESS', 'PROBE']);
    expect(igDriverDataProblems(INSTAGRAM_DATA)).toEqual([]);
    expect(igDriverDataProblems(INSTAGRAM_LITE_DATA)).toEqual([]);
    expect(flows.get('com.whatsapp.w4b')).toBeNull();
  });

  it("each app's Send tap uses that app's recorded chain", async () => {
    const asked: UiSelectorChain[] = [];
    const ui = {
      find: (chain: UiSelectorChain) => { asked.push(chain); return Promise.resolve(ok({ id: 'send' })); },
      tap: () => Promise.resolve(ok(undefined)),
    } as unknown as UiDriver;
    const guard: LeaseGuard = { token: 't:1', signal: new AbortController().signal, isCurrent: () => true };
    const tap = new SendTap();
    expect(await tap.tapSend({ targetPackage: 'com.instagram.android', ui, guard, timeoutMs: 100 })).toEqual(ok(undefined));
    expect(await tap.tapSend({ targetPackage: 'com.instagram.lite', ui, guard, timeoutMs: 100 })).toEqual(ok(undefined));
    expect(asked).toEqual([SEND_BUTTON_INSTAGRAM, SEND_BUTTON_INSTAGRAM_LITE]);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/registration`
Expected: FAIL — `Expected: "com.instagram.android" Received: undefined` (no flow is registered) and
`NOT_FOUND … no Send button registered for com.instagram.android`.

- [ ] **Step 3: Implement**

`v2/services/phone/src/composition/flows.ts`:

```diff
--- a/v2/services/phone/src/composition/flows.ts
+++ b/v2/services/phone/src/composition/flows.ts
@@ -2,11 +2,24 @@
 // invented, spec §14 "Sıralama notları"); plan 12 appends Instagram, plan 13 WhatsApp Business (and their probe apps).
 import type { PhonePackage } from '@jeeta/contracts';
 import type { AppFlow } from '../application/flows/app-flow';
+import { createInstagramFlow, type InstagramFlowOptions } from '../application/flows/com.instagram.android/instagram.flow';
+import { createInstagramLiteFlow } from '../application/flows/com.instagram.lite/instagram-lite.flow';
 import type { AppFlowRegistry } from '../application/ports/app-flow-registry.port';
+import { INSTAGRAM_DATA } from '../domain/apps/com.instagram.android/recorded-data';
+import { INSTAGRAM_LITE_DATA } from '../domain/apps/com.instagram.lite/recorded-data';
 
 export interface FlowEntry { accountPackage: PhonePackage; flow: AppFlow }
 
-export const PRODUCTION_FLOWS: ReadonlyArray<FlowEntry> = [];
+/** How Instagram's compose field is typed into, as experiment 5 recorded it: the contingency Tasks 27, 28 and 30 of
+ *  plan 12 each add their own line here (empty = setValue holds the text exactly, enables Send, a line feed is text). */
+export const INSTAGRAM_FLOW_OPTIONS: InstagramFlowOptions = {
+};
+
+/** Plan 12: the Instagram business app and its probe app, over the data generated from their recordings (Task 21). */
+export const PRODUCTION_FLOWS: ReadonlyArray<FlowEntry> = [
+  { accountPackage: 'com.instagram.android', flow: createInstagramFlow(INSTAGRAM_DATA, INSTAGRAM_FLOW_OPTIONS) },
+  { accountPackage: 'com.instagram.lite', flow: createInstagramLiteFlow(INSTAGRAM_LITE_DATA) },
+];
 
 export function createFlowRegistry(entries: ReadonlyArray<FlowEntry>): AppFlowRegistry {
   const byPackage = new Map(entries.map((e) => [e.accountPackage, e.flow] as const));
```

`v2/services/phone/src/adapters/outbound/apps/send-tap.ts`:

```diff
--- a/v2/services/phone/src/adapters/outbound/apps/send-tap.ts
+++ b/v2/services/phone/src/adapters/outbound/apps/send-tap.ts
@@ -2,11 +2,15 @@
 import { err, type Result } from '@jeeta/kernel';
 import type { LeaseGuard, UiDriver, UiError, UiSelectorChain } from '@jeeta/contracts';
 import type { SendTapPort } from '../../../application/ports/send-tap.port';
+import { INSTAGRAM_PACKAGE, SEND_BUTTON_INSTAGRAM } from '../../../domain/apps/com.instagram.android/selectors';
+import { INSTAGRAM_LITE_PACKAGE, SEND_BUTTON_INSTAGRAM_LITE } from '../../../domain/apps/com.instagram.lite/selectors';
 import { FIXTURE_PACKAGE, SEND_BUTTON_FIXTURECHAT } from '../../../domain/apps/dev.jeeta.fixturechat/selectors';
 
 /** Package → its Send button. Plans 12 and 13 add the BUSINESS and PROBE apps here (probe-send taps the probe app's). */
 const SEND_BUTTONS: Readonly<Record<string, UiSelectorChain>> = {
   [FIXTURE_PACKAGE]: SEND_BUTTON_FIXTURECHAT,
+  [INSTAGRAM_PACKAGE]: SEND_BUTTON_INSTAGRAM,             // plan 12: generated from the recording (Task 21)
+  [INSTAGRAM_LITE_PACKAGE]: SEND_BUTTON_INSTAGRAM_LITE,   // the probe app's own Send (probe-send)
 };
 
 export class SendTap implements SendTapPort {
```

If plan 13 landed first, its W4B/WA imports and `SEND_BUTTONS` entries are already in this file and the hunk above does
not apply as written: insert the Instagram import lines right after the `SEND_BUTTON_FIXTURECHAT` import and the
two entries right after `[FIXTURE_PACKAGE]: SEND_BUTTON_FIXTURECHAT,`, keeping plan 13's lines.

- [ ] **Step 4: Run it and see it pass; the architecture lane**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/registration && pnpm --filter @jeeta/phone test && pnpm arch && pnpm arch:test`
Expected: `Tests: 2 passed, 2 total`; the phone unit lane green; `✔ no dependency violations found`; plan 01c's
`phone-send-tap.arch.spec.ts` green (the Send chains are named only in the generated `selectors.ts` files and in
`send-tap.ts`).

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/composition/flows.ts v2/services/phone/src/adapters/outbound/apps/send-tap.ts v2/services/phone/test/registration \
  && git commit -m "feat(v2-phone): register the Instagram and Instagram Lite drivers"
```
