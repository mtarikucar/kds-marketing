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

### Task 23: The fallback drill on the real app (experiment 8; Review Focus 4)

**Files:**
- Create: `v2/services/phone/test/device/support/device.ts` (shared by every device spec), `v2/services/phone/test/device/support/instagram-drill.ts` (the Instagram drill's own variables), `v2/services/phone/jest.device.config.cjs`
- Modify: `v2/services/phone/jest.config.cjs` (the unit lane ignores `*.device.spec.ts`), `v2/services/phone/package.json` (script `test:device`), `v2/docs/runbooks/instagram-dm.md` (appended in Task 24), `docs/v2/device-experiments.md`
- Test: `v2/services/phone/test/device/instagram-fallback-drill.device.spec.ts`

**Interfaces:**
- Consumes: plan 11 Task 41's `test/emulator/support/emulator.ts` (`SERIAL`, `APPIUM_URL`, `APPIUM_SYSTEM_PORT`, `adb`, `clock`, `exec`, `grant`, `releaseAll`, `resetIme`, `stopUiAutomator2`, `waitFor`), Task 42's drill structure; plan 11 adapters `AppiumUiDriver`, `appiumConnector`, `RawAdbUiDriver`, `DumpsysNotificationSource`, `SendTap`, `RingThreadKeyHasher`, `AppiumStatusProbe`; `FlowRunner`, `IngestObservations`, `UiBackendManager`, `createFlowIo`; `ScriptedPermit`, `ScriptedHalt`, `journalSteps`; Tasks 21–22.
- Produces (owner of the device lane, D337; plan 13 adds its WhatsApp specs to it and creates no lane of its own): `v2/services/phone/jest.device.config.cjs` running every `test/device/**/*.device.spec.ts` (no channel filter), `pnpm --filter @jeeta/phone test:device` (never in CI), the unit lane ignoring `\.device\.spec\.ts$`; `test/device/support/device.ts` — plan 11's emulator-lane helpers re-exported (`APPIUM_SYSTEM_PORT`, `APPIUM_URL`, `SERIAL`, `adb`, `clock`, `exec`, `grant`, `releaseAll`, `resetIme`, `stopUiAutomator2`, `waitFor`), `need(name: string): string` (fails, never skips, on a missing variable) and `versionOf(pkg: string): Promise<string>` — with no channel's variables, so each spec demands only its own (Instagram: `test/device/support/instagram-drill.ts` → `BUSINESS_IG`, `PROBE_IG`, `PROBE_USER` from `DRILL_RISK_CHECKED`, `DRILL_BUSINESS_IG`, `DRILL_PROBE_IG`, `DRILL_PROBE_USER`; WhatsApp: plan 13's `PHONE_TEST_BUSINESS`, `PHONE_TEST_PROBE`); the drill's record in `docs/v2/device-experiments.md`.

Spec §7.5 experiment 8 on the real Instagram app (plan 11 Task 42 proved it on the fixture app). The probe app writes
first (through the Lite flow, uninterrupted); the business app's notification puts it in the ledger; the business
answers with the uiautomator2 server stopped after `READ_THREAD` (case 1) or after `TAP_INTENDED` (case 2). The only
counterparty is the owner's probe account, which the canary rule allows on an unvalidated version.

- [ ] **Step 1: Write the test**

`v2/services/phone/test/device/support/device.ts`:

```ts
// v2/services/phone/test/device/support/device.ts — the device lane (plan 12 Task 23 owns it, D337; every channel's
// device spec imports this file): plan 11's emulator-lane helpers pointed at the owner's phone by the same PHONE_TEST_*
// variables, plus what only a real phone needs. No channel's variables are read here — each spec demands its own
// through `need` (Instagram: ./instagram-drill.ts; WhatsApp: plan 13's PHONE_TEST_BUSINESS, PHONE_TEST_PROBE), so one
// channel's spec never fails for want of the other's. Fails (never skips) without its variables (spec §13.1). Run only
// by the owner, on the machine, with the phone service stopped (runbook).
export { APPIUM_SYSTEM_PORT, APPIUM_URL, SERIAL, adb, clock, exec, grant, releaseAll, resetIme, stopUiAutomator2, waitFor } from '../../emulator/support/emulator';
import { exec } from '../../emulator/support/emulator';

/** A device-lane variable: missing or empty fails the spec that asked for it (spec §13.1: fail, never skip). */
export function need(name: string): string {
  const v = process.env[name];
  if (v === undefined || v === '') throw new Error(`device lane: ${name} must be set (spec §13.1: fail, never skip)`);
  return v.trim();
}

/** The installed versionName of a package (read-only `dumpsys package`). */
export async function versionOf(pkg: string): Promise<string> {
  const v = /versionName=(\S+)/.exec(await exec(['dumpsys', 'package', pkg], null))?.[1];
  if (v === undefined) throw new Error(`device lane: ${pkg} is not installed`);
  return v;
}
```

`v2/services/phone/test/device/support/instagram-drill.ts`:

```ts
// v2/services/phone/test/device/support/instagram-drill.ts — the Instagram drill's own variables (contracts §6.5(i)),
// read when the Instagram spec imports this file, never by another channel's spec.
import { need } from './device';

/** The runbook's last check before the phone service was stopped: /health/ready showed the risk acceptance (spec §10.3). */
if (need('DRILL_RISK_CHECKED') !== 'yes') throw new Error('device lane: DRILL_RISK_CHECKED must be "yes" (runbook instagram-dm.md §4 step 1)');
/** The owner's two Instagram accounts, typed for this run only (never written to the repository, spec §10.6). */
export const BUSINESS_IG = need('DRILL_BUSINESS_IG').replace(/^@/, '').toLowerCase();
export const PROBE_IG = need('DRILL_PROBE_IG').replace(/^@/, '').toLowerCase();
/** The Android user of the probe app: 0 for Instagram Lite; the work profile's id under Task 26 (`pm list users`). */
export const PROBE_USER = Number(process.env['DRILL_PROBE_USER'] ?? '0');
```

`v2/services/phone/test/device/instagram-fallback-drill.device.spec.ts`:

```ts
// v2/services/phone/test/device/instagram-fallback-drill.device.spec.ts — experiment 8 on the real Instagram app (spec
// §7.5 "Yedek yol tatbikatı"; plan 11 Task 42 did it on the fixture app). The probe app writes to the business account;
// the business answers it with Appium killed mid-send. Before TAP_INTENDED the same flow finishes on raw adb and sends
// exactly once; after TAP_INTENDED it settles UNCONFIRMED and nothing is typed, so nothing goes out. The only
// counterparty is the owner's own probe account (the canary rule of D197 allows nothing else on an unvalidated version).
import { RealSleeper } from '@jeeta/kernel';
import type { HopMark, JournalStep } from '@jeeta/contracts';
import { DumpsysNotificationSource } from '../../src/adapters/outbound/adb/dumpsys-notification-source.adapter';
import { RawAdbUiDriver } from '../../src/adapters/outbound/adb/raw-adb-ui-driver.adapter';
import { AppiumUiDriver, appiumConnector } from '../../src/adapters/outbound/appium/appium-ui-driver.adapter';
import { SendTap } from '../../src/adapters/outbound/apps/send-tap';
import { RingThreadKeyHasher } from '../../src/adapters/outbound/crypto/thread-key-hasher.adapter';
import { AppiumStatusProbe } from '../../src/adapters/outbound/http/appium-status.adapter';
import type { AppFlow } from '../../src/application/flows/app-flow';
import { createFlowIo } from '../../src/application/flows/flow-io';
import { FlowRunner, type FlowHooks, type RunContext } from '../../src/application/flows/flow-runner';
import { IngestObservations } from '../../src/application/observations/ingest-observations';
import type { AppAccountRecord } from '../../src/application/ports/app-account.repository.port';
import type { ThreadRecord } from '../../src/application/ports/thread.repository.port';
import { UiBackendManager } from '../../src/application/ui/ui-backend-manager';
import { PRODUCTION_FLOWS } from '../../src/composition/flows';
import type { IgDriverData } from '../../src/domain/apps/instagram-family/ig-data';
import { messagesOf } from '../../src/domain/notifications/candidates';
import { ScriptedHalt, ScriptedPermit, journalSteps } from '../support/flow-rig';
import { memoryWorld } from '../support/memory-world';
import { accountRow, deviceRow, intentRow, T } from '../support/rows';
import {
  APPIUM_SYSTEM_PORT, APPIUM_URL, SERIAL, adb, clock, exec, grant, releaseAll, resetIme, stopUiAutomator2, versionOf, waitFor,
} from './support/device';
import { BUSINESS_IG, PROBE_IG, PROBE_USER } from './support/instagram-drill';

const KEY_RING = `pk1:${Buffer.alloc(32, 7).toString('base64')}`;
/** The production flows of the two roles (Instagram Lite, or Instagram in the work profile under Task 26). */
function flowOf(role: 'BUSINESS' | 'PROBE'): AppFlow {
  const f = PRODUCTION_FLOWS.map((e) => e.flow).find((x) => (x.data as IgDriverData).ig.role === role && (role === 'PROBE' || x.packageName === 'com.instagram.android'));
  if (f === undefined) throw new Error(`device lane: no Instagram ${role} flow is registered (plan 12 Task 22)`);
  return f;
}
const business = flowOf('BUSINESS');
const probe = flowOf('PROBE');
const PROBE_PKG = probe.packageName as 'com.instagram.lite' | 'com.instagram.android';

async function drillRig(interruptAt: JournalStep) {
  const w = memoryWorld(new Date().toISOString());
  const core = { ...w, hasher: new RingThreadKeyHasher(KEY_RING), hops: { publishHop: (_m: HopMark): void => undefined } };
  const d = deviceRow({ serial: SERIAL });
  await w.devices.insertSeen(null as never, d);
  await w.devices.setMode(null as never, T, d.id, 'AUTO', 'drill', w.clock.wallNow());
  const device = await w.devices.get(T, d.id);
  if (device === null) throw new Error('drill: no device row');
  const ig = { channel: 'INSTAGRAM' as const, identityKind: 'IG_USERNAME' as const };
  const businessAccount = accountRow(device.id, { ...ig, packageName: 'com.instagram.android', identityValue: BUSINESS_IG, versionName: await versionOf('com.instagram.android') });
  const probeAccount = accountRow(device.id, { ...ig, role: 'PROBE', packageName: PROBE_PKG, androidUserId: PROBE_USER, identityValue: PROBE_IG, versionName: await versionOf(PROBE_PKG), probeCounterpartId: businessAccount.id });
  w.accounts.rows.push(businessAccount, probeAccount);
  const ingest = new IngestObservations(core, { automationModeOf: () => Promise.resolve('AUTO') });
  const zone = (await exec(['getprop', 'persist.sys.timezone'], null)).trim() || 'UTC';
  const appium = new AppiumUiDriver(appiumConnector({ url: APPIUM_URL, systemPort: APPIUM_SYSTEM_PORT }), 10_000);
  const raw = new RawAdbUiDriver({ adb, dumpTimeoutMs: 20_000, callTimeoutMs: 20_000 });
  const ui = new UiBackendManager({ appium, raw, adb, appiumStatus: new AppiumStatusProbe(APPIUM_URL), clock, callTimeoutMs: 20_000 });
  let armed = false;
  let current: RunContext | null = null;
  const hooks: FlowHooks = {
    onRestriction: () => Promise.resolve(), onUnknownDialog: () => Promise.resolve(), onSecurityDialog: () => undefined, onVersionChanged: () => Promise.resolve(),
    afterStep: async (step) => { if (armed && step === interruptAt && current !== null) { armed = false; await stopUiAutomator2(current.grant); } },
  };
  const real = new SendTap();
  let taps = 0;
  const runner = new FlowRunner({
    core, ui, adb, permit: new ScriptedPermit(), halted: new ScriptedHalt(), ingest, sleeper: new RealSleeper(), riskGate: { accepted: () => true, lastReadAgeMs: () => 0 },
    sendTap: { tapSend: (input) => { taps++; return real.tapSend(input); } }, hooks, stepTimeoutMs: 10_000, callTimeoutMs: 20_000,
  });

  async function send(account: AppAccountRecord, flow: AppFlow, thread: ThreadRecord | null, to: string, replyToMessageKey: string | null, text: string) {
    const g = grant('REPLY');
    const intent = intentRow({ appAccountId: account.id, threadId: thread?.id ?? null, replyToMessageKey, recipientKind: 'IG_USERNAME', recipientValue: to, text, state: 'RUNNING', leaseToken: g.token, startedAt: w.clock.wallNow() });
    await w.intents.insert(null as never, intent);
    current = {
      intent, account, device: device as NonNullable<typeof device>, thread: thread === null ? null : await w.threads.get(T, thread.id), flow, grant: g,
      knownVersion: account.versionName, versionValidated: false, recipientIsPairedProbe: true, timeZone: zone,
    };
    return { intentId: intent.id, outcome: await runner.run(current) };
  }

  // The probe writes first (not interrupted): the business's notification puts it in the ledger — the reply's anchor.
  const opener = `JRC drill ${Date.now()}`;
  const first = await send(probeAccount, probe, null, BUSINESS_IG, null, opener);
  if (first.outcome.kind !== 'settled' || first.outcome.settlement.state !== 'SENT') throw new Error(`drill: the probe's opening message was not sent (${JSON.stringify(first.outcome)})`);
  const source = new DumpsysNotificationSource({ adb, clock });
  const record = await waitFor(async () => {
    const r = await source.poll(SERIAL, ['com.instagram'], 10_000);
    return r.ok ? (r.records.find((x) => x.packageName === 'com.instagram.android' && messagesOf(x).some((m) => m.text === opener)) ?? null) : null;
  }, "the business app's notification of the probe's message", 60_000);
  const key = business.threadKeyOf(record);
  if (key === null || key === 'ignore') throw new Error('drill: the business notification has no thread key (D-NOTIF-STABLE-ID-IG)');
  const ingested = await ingest.execute({
    account: businessAccount, key, source: 'NOTIFICATION', backlogBefore: new Date(0), timeZone: zone,
    messages: messagesOf(record).map((m) => ({ ...business.classifyMessage(m, record), timeMs: m.timeMs, day: null, minute: null, ordinalInMinute: null, senderLabel: null, notificationKey: record.key, notifPostedAt: new Date(record.postedAtMs) })),
  });
  const thread = await w.threads.get(T, ingested.threadId ?? '');
  if (thread === null) throw new Error('drill: no business thread');
  const replyKey = `obs:${ingested.forwarded.at(-1) ?? ''}`;

  return {
    w, ui, taps: () => taps,
    async reply(text: string) {
      taps = 0;
      armed = true;
      return send(businessAccount, business, thread, PROBE_IG, replyKey, text);
    },
    /** The business's messages with this text, as the probe app shows them (read on raw adb, after the flow). */
    async seenByProbe(text: string): Promise<number> {
      const g = grant('RECONCILE');
      try {
        await stopUiAutomator2(g);
        // androidUserId is read by createFlowIo from Task 26 on (C12-11); before it the probe app runs in user 0.
        const deps = { serial: SERIAL, guard: g, adb, ui: () => raw, stepTimeoutMs: 10_000, callTimeoutMs: 20_000, data: probe.data, androidUserId: PROBE_USER };
        const io = createFlowIo(deps);
        expect((await probe.openForRead(io, { conversationKey: 'drill', identity: { kind: 'IG_USERNAME', value: BUSINESS_IG }, title: null })).ok).toBe(true);
        expect(await raw.ensureSession(SERIAL)).toMatchObject({ ok: true });
        const page = await raw.pageSource();
        await exec(['input', 'keyevent', 'KEYCODE_HOME'], g);
        return page.ok ? (probe.parseThread(page.value)?.bubbles ?? []).filter((b) => b.direction === 'INBOUND' && b.text === text).length : -1;
      } finally {
        await resetIme(g);
        g.release();
      }
    },
  };
}

describe('experiment 8 on Instagram — the fallback drill (spec §7.5, Review Focus 1)', () => {
  afterEach(() => { releaseAll(); });

  it('Appium dies before TAP_INTENDED: the same flow finishes on raw adb and sends exactly once', async () => {
    const rig = await drillRig('READ_THREAD');
    const text = `Yedek yol, tek gönderim ${Date.now()}`;
    const { intentId, outcome } = await rig.reply(text);
    expect(outcome).toMatchObject({ kind: 'settled', settlement: { state: 'SENT' } });
    expect(rig.ui.state()).toBe('raw-adb');
    expect(rig.taps()).toBe(1);
    expect(journalSteps(rig.w, intentId)).toEqual(expect.arrayContaining(['READ_THREAD', 'TAP_INTENDED', 'SET_TEXT', 'TAP_DONE', 'VERIFY_BUBBLE']));
    expect(await rig.seenByProbe(text)).toBe(1);
  }, 300_000);

  it('Appium dies after TAP_INTENDED: UNCONFIRMED, nothing was typed or sent, and the intent is never run again', async () => {
    const rig = await drillRig('TAP_INTENDED');
    const text = `Yedek yol, dokunuş sonrası ${Date.now()}`;
    const { intentId, outcome } = await rig.reply(text);
    expect(outcome).toMatchObject({ kind: 'settled', settlement: { state: 'UNCONFIRMED' } });
    expect((await rig.w.intents.get(T, intentId))?.state).toBe('UNCONFIRMED');
    expect(await rig.seenByProbe(text)).toBe(0);
  }, 300_000);
});
```

- [ ] **Step 2: Run the lane without its variables and see it fail (never skip)**

Create `v2/services/phone/jest.device.config.cjs`:

```js
// The device lane (plan 12 Task 23 owns it, D337): every channel's device spec under test/device (any file ending in
// .device.spec.ts, no channel filter; plan 13 adds the WhatsApp specs here) on the owner's phone, one case at a time.
// Never in CI; each spec fails, never skips, without its own variables (spec §13.1).
/** @type {import('jest').Config} */
module.exports = {
  ...require('../../jest.base.cjs'),
  displayName: 'phone:device',
  rootDir: __dirname,
  testMatch: ['<rootDir>/test/device/**/*.device.spec.ts'],
  testTimeout: 300_000,
};
```

In `v2/services/phone/package.json` add the script
`"test:device": "NODE_OPTIONS=--experimental-vm-modules jest --config jest.device.config.cjs --runInBand"`.

Run from `v2/`: `pnpm --filter @jeeta/phone test:device`
Expected: FAIL — `emulator lane: PHONE_TEST_SERIAL must be set (spec §13.1: fail, never skip)`.

- [ ] **Step 3: Keep the unit lane off the phone**

`v2/services/phone/jest.config.cjs`:

```diff
--- a/v2/services/phone/jest.config.cjs
+++ b/v2/services/phone/jest.config.cjs
@@ -1 +1 @@
-module.exports = { ...require('../../jest.base.cjs'), displayName: 'phone:unit', rootDir: __dirname, testMatch: ['<rootDir>/src/**/*.spec.ts', '<rootDir>/test/**/*.spec.ts'], testPathIgnorePatterns: ['/node_modules/', '\\.contract\\.spec\\.ts$', '\\.component\\.spec\\.ts$', '\\.emulator\\.spec\\.ts$'] };
+module.exports = { ...require('../../jest.base.cjs'), displayName: 'phone:unit', rootDir: __dirname, testMatch: ['<rootDir>/src/**/*.spec.ts', '<rootDir>/test/**/*.spec.ts'], testPathIgnorePatterns: ['/node_modules/', '\\.contract\\.spec\\.ts$', '\\.component\\.spec\\.ts$', '\\.emulator\\.spec\\.ts$', '\\.device\\.spec\\.ts$'] };
```

Run from `v2/`: `pnpm --filter @jeeta/phone test && pnpm --filter @jeeta/phone exec tsc -p tsconfig.json --noEmit`
Expected: the unit lane green and silent about `test/device`; exit 0.

- [ ] **Step 4: The owner runs the drill on the machine (manual; needs the phone)**

Follow runbook §4 (Task 24 writes it; its commands are the ones below). With `jeeta-phone` stopped and the checkout
copied to `/var/lib/jeeta-phone/drill-v2`:

```bash
sudo -u jeeta-phone env PATH=/opt/jeeta-phone/node/bin:/usr/bin:/bin \
  PHONE_TEST_SERIAL=<serial> PHONE_TEST_APPIUM_URL=http://127.0.0.1:4723 \
  PHONE_TEST_ADB_BIN=/opt/jeeta-phone/android-sdk/platform-tools/adb PHONE_TEST_ADB_PORT=5037 \
  DRILL_RISK_CHECKED=yes DRILL_BUSINESS_IG=<business username> DRILL_PROBE_IG=<probe username> DRILL_PROBE_USER=0 \
  bash -c 'cd /var/lib/jeeta-phone/drill-v2/services/phone && NODE_OPTIONS=--experimental-vm-modules ../../node_modules/.bin/jest --config jest.device.config.cjs --runInBand'
```

Expected: `Tests: 2 passed, 2 total`. Under the heading `## Experiment 8 — fallback drill` of
`docs/v2/device-experiments.md` (plan 11 Task 42 created it), append:
`- Instagram (plan 12): <date>, com.instagram.android <version>, com.instagram.lite <version>: before TAP_INTENDED SENT once on raw adb; after TAP_INTENDED UNCONFIRMED, nothing typed — 2 passed`.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/test/device v2/services/phone/jest.device.config.cjs v2/services/phone/jest.config.cjs v2/services/phone/package.json docs/v2/device-experiments.md \
  && git commit -m "test(v2-phone): run the fallback drill on the real Instagram app"
```

---

### Task 24: The canary (experiment 7), the version's validation and the owner's checks

**Files:**
- Modify: `v2/docs/runbooks/instagram-dm.md` (append §3–§6), `docs/v2/device-experiments.md` (experiment 7 and 8 records)

**Interfaces:**
- Consumes: Tasks 14–23 deployed (plan 10's `update.sh`); plan 11's `jeeta-phone account add` (the two Instagram accounts, `phone-messaging.md` §1), Telefon's **Kipi değiştir** and **Sürümü doğrula**, `v2.phone.cmd.validate-app-version`; Task 18's **Kanarya turlarını başlat**.
- Produces: the business Instagram version validated after its canary (D197), experiment 7 recorded, the six manual checks done.

- [ ] **Step 1: Write the rest of the runbook**

Append to `v2/docs/runbooks/instagram-dm.md`:

````markdown

## 3. After the deploy: what changes on the Telefon screen

Deploy the branch with plan 10's `update.sh` (as for every release). The two Instagram accounts registered in
`phone-messaging.md` §1 now have a driver: the business account shows **kanarya** (CANARY) while its Instagram version
is not validated — it may then write only to its paired probe, operator sends included (D197) — and the probe account
shows its own canary until its 20 turns are counted. WhatsApp accounts stay **yalnız insan** until plan 13.

**Set-up rule: hiçbir sohbeti sessize alma — never mute a chat inside the business Instagram app.** A muted business
chat is an alarm state (spec §7.5 "Sessize alınmış iş sohbeti bir alarm durumudur"), but no recording gives Instagram's
muted-chat marker, so the Instagram driver cannot tell a muted row (`ChatListRow.muted` stays absent, D330) and **no
muted-chat check exists for Instagram**: spec §7.5 puts this rule in its place. Only the app-level switch is watched —
Instagram's notifications blocked for the whole app is `phone.app` down (plan 11). If you ever mute a chat by mistake,
unmute it at once; once a month open the inbox and look for the muted icon on any row (§6 check 5).

## 4. The fallback drill on the real app (experiment 8, once per plan)

Proves that a send interrupted by Appium dying finishes on raw adb before `TAP_INTENDED`, and is closed `UNCONFIRMED`
with nothing typed after it. It writes two short messages from the business account to your probe account.

1. Check the risk acceptance while the service still runs:
   `curl -s http://127.0.0.1:4130/health/ready | grep -o '"phone.control"[^}]*ACCEPTED'` prints a match.
2. `sudo systemctl stop jeeta-phone` (nothing else may drive the phone during the drill).
3. Give `jeeta-phone` a copy of the checkout (it cannot read your home directory) and run the device lane:

   ```bash
   sudo rsync -a --delete ~/kds-marketing/v2/ /var/lib/jeeta-phone/drill-v2/ && sudo chown -R jeeta-phone: /var/lib/jeeta-phone/drill-v2
   sudo -u jeeta-phone env PATH=/opt/jeeta-phone/node/bin:/usr/bin:/bin \
     PHONE_TEST_SERIAL=<serial> PHONE_TEST_APPIUM_URL=http://127.0.0.1:4723 \
     PHONE_TEST_ADB_BIN=/opt/jeeta-phone/android-sdk/platform-tools/adb PHONE_TEST_ADB_PORT=5037 \
     DRILL_RISK_CHECKED=yes DRILL_BUSINESS_IG=<business username> DRILL_PROBE_IG=<probe username> DRILL_PROBE_USER=0 \
     bash -c 'cd /var/lib/jeeta-phone/drill-v2/services/phone && NODE_OPTIONS=--experimental-vm-modules ../../node_modules/.bin/jest --config jest.device.config.cjs --runInBand'
   ```

   (`DRILL_PROBE_USER` is `0` for Instagram Lite; if plan 12 Task 26 ran, it is the work profile's user id from
   `pm list users`.) Expected: `Tests: 2 passed, 2 total`. On the phone, the probe app's chat with the business shows the drill's
   opening messages from the probe and exactly one "Yedek yol, tek gönderim <time>" message; no "dokunuş sonrası" message.
4. `sudo rm -rf /var/lib/jeeta-phone/drill-v2 && sudo systemctl start jeeta-phone`.
5. Paste the result under "Experiment 8" in `docs/v2/device-experiments.md` (date, both Instagram versions, `2 passed`).

## 5. The canary (experiment 7) and the version's validation

1. Telefon → the business Instagram account → **Kipi değiştir** → **Otomatiğe al** (the confirmation box). In canary
   mode the account still writes only to the probe.
2. Telefon → the business Instagram account → **Kanarya turlarını başlat**. The monitor starts the missing transport
   probe turns, at least 3 minutes apart (100 for the first version of the package, 20 for a later one). Each turn:
   Instagram Lite writes `Merhaba, bu kısa bir bağlantı denemesidir. PRB:<run id>.transport.<signature>` to the business account; the AI answers
   with the acknowledgement; Lite's notification shows it. The Sağlık board shows each run.
3. When the row reads `<version> (kanarya: 100 / 100 prob turu)` and the Sağlık board shows no wrong send and at least
   99 % passed runs, press **Sürümü doğrula** (it sends `fixturesRef` =
   `v2/services/phone/test/fixtures/com.instagram.android/<version>/`). The row then reads `(doğrulandı)` and the AI
   may answer customers.
4. Paste the counts under "Experiment 7" in `docs/v2/device-experiments.md` (turns, passed, failed by class, wrong
   sends = 0, the validation time).
5. The outside pulse of the Instagram loop (spec §9.4: one dead-man check per channel, B6). Console → Kurulum →
   Alarm kanalları → Nabız servisi shows the period and grace of the `INSTAGRAM` check (`deadmanSettings`: period =
   the transport cadence, 60 min; grace = half of it). On healthchecks.io create a check "jeeta-instagram" with exactly
   those values, paste its ping URL into the Instagram field and save (step-up). Expected: after the next `PASSED`
   Instagram run the check on healthchecks.io turns green; while sends are halted or the AI is off the monitor sends no
   ping and healthchecks.io's late warning reminds you (spec §7.6).

A failed turn is classed (spec §9.6): `PROBE_SIDE` (the probe account or Lite) does not count against the business;
`SYSTEM_SIDE` twice in a row pages you; `DEFERRED` (the lease never came) is retried.

**A new Instagram version** (the row shows a new, unvalidated version): record it (§2), commit its fixtures, regenerate
(`UPDATE_DRIVER_DATA=1 pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/recorded/generate-driver-data.spec.ts`),
deploy, and run §5 again (20 turns).

## 6. The owner's manual checks (once after the canary)

Each with a second phone or a friend's account as the "customer" (never a real customer):

1. **Inbound and reply (B4).** Write "Merhaba, fiyat nedir?" to the business account, then four more short questions a
   minute apart. Each conversation turn appears in Konuşmalar; open its hop timeline: the median of the five
   "notification → `phone.im-inbound-observed`" times is at most 5 s (spec B4); each AI answer arrives in the
   customer's Instagram within a minute, once, in this chat only.
2. **Message request.** From an account that never wrote to the business, write once. Konuşmalar shows "Bir mesaj
   isteği onay bekliyor" and the AI does not answer. Press **Mesaj isteğini kabul et**: within a minute the request is
   accepted on the phone (Instagram's requests folder no longer lists it; the journal shows `ACCEPT_MESSAGE_REQUEST OK`).
   The request's own message stays unanswered by the AI (it was taken in as a request, without automation): answer it
   yourself from Konuşmalar if it needs an answer. Write once more from that account: the AI answers this one. (If the
   recording had no request, no accept control was recorded: the journal shows `ACCEPT_MESSAGE_REQUEST FAILED
   UI_STEP_FAILED` again every minute — accept the request in the app by hand and see runbook §2's note.)
3. **Restriction wording quoted by a customer.** Write "Try Again Later" to the business account. The conversation
   continues; the Telefon screen does not show a halt.
4. **Photo.** Send a photo without a caption: Konuşmalar shows a media message ("yalnız açıklamasız medya"), the AI
   does not invent an answer to it.
5. **Muted chat (the set-up rule of §3).** Mute the test chat inside Instagram for an hour and write again. If
   `D-MUTED-CHAT-NOTIFIES-IG` was `no`, the reader does not see the message; the 5-minute sweep reads it only when the
   inbox row's title is unique and known and the opened chat proves the thread (D328). Expected: **no alarm says the
   chat is muted** — no muted-chat check exists for Instagram (spec §7.5: the marker cannot be recognised from a
   recording, so the runbook's rule "hiçbir sohbeti sessize alma" replaces the check). Unmute it afterwards; never leave
   a business chat muted. Record what you saw under "Experiment 7" as a note, and repeat the monthly look of §3.
6. **A real restriction screen** (only if Instagram ever shows one): the account halts for at least 24 hours (P1 on
   the board). Record the screen with `rec-ig business` at the next version, and replace C12-10's seeded wording with
   the recorded one in a follow-up change.
````

- [ ] **Step 2: Deploy and check what the screen says**

Deploy the branch (plan 10's `update.sh`). Expected on Telefon: the business Instagram account **kanarya**, the
probe account its own canary, WhatsApp accounts **yalnız insan**; on the board no red check of `phone.app`,
`phone.app-version`, `phone.unknown-dialog` for the Instagram accounts.

- [ ] **Step 3: The canary (manual; hours, unattended)**

Runbook §5 steps 1–2. Expected: the row counts up to `100 / 100` (20 / 20 for a later version), every run on the
Sağlık board `PASSED` or a classed failure, ≥ 99 % passed, zero wrong sends.

- [ ] **Step 4: Validate and check by hand**

Runbook §5 steps 3–5, then §6 checks 1–5 (6 only if it ever happens). Expected: the row reads `(doğrulandı)`; the
"jeeta-instagram" check on healthchecks.io is green; each check behaves as written.

- [ ] **Step 5: Commit the records**

```bash
git add v2/docs/runbooks/instagram-dm.md docs/v2/device-experiments.md \
  && git commit -m "docs(v2-phone): add the Instagram runbook and record the canary"
```

---

### Task 25: Contingency — no stable conversation id in Instagram's notifications (`D-NOTIF-STABLE-ID-IG` = `none`)

**Runs only when Task 1's gate printed `RUN Task 25 (D-NOTIF-STABLE-ID-IG = none)`**, right after Task 19. With any
other value this task is skipped.

**Files:**
- Modify: `docs/v2/device-experiments.md` (a Concern under experiment 2)

**Interfaces:**
- Consumes: Task 1's gate; plan 05's experiment 2.
- Produces: the plan stopped before the recording, with the owner's decision recorded.

Instagram's chat list shows no conversation id (Task 5), so without a stable id in the notification no Instagram
thread can ever be keyed (plan 11's C11-9 weak path upgrades a key from the screen, which Instagram never shows).
Plan 12 cannot deliver its goal on this phone; spec §16 names the alternative (a notification-listener app, or a
second source of conversation ids). Nothing is built here.

- [ ] **Step 1: Confirm the condition**

Run from `v2/`: `node tools/experiments-gate/check-instagram-experiments.mjs | grep -E '^(BRANCH D-NOTIF-STABLE-ID-IG|RUN Task 25)'`
Expected: `BRANCH D-NOTIF-STABLE-ID-IG none` and `RUN Task 25 (D-NOTIF-STABLE-ID-IG = none)`.

- [ ] **Step 2: Repeat experiment 2 once (the value may have been a bad run)**

The owner re-runs plan 05's experiment 2 (`node /tmp/jeeta-phone-experiments/dist/run.js exp2`, runbook
`phone-setup.md` §9) and pastes its block. If `D-NOTIF-STABLE-ID-IG` is now `shortcut`, `tag` or `key`, return to
Task 20: this task does not apply.

- [ ] **Step 3: Record the Concern**

Append under "Experiment 2" in `docs/v2/device-experiments.md`:
`- Concern (plan 12 Task 25): Instagram notifications carry no stable conversation id on this phone (two runs); plan 12 stops before recording. Options: spec §16 notification-listener app; a different Instagram version. Owner's decision: <decision and date>.`

- [ ] **Step 4: Check nothing Instagram-specific is registered**

Run from `v2/`: `grep -c "com.instagram" services/phone/src/composition/flows.ts`
Expected: `0` (Task 22 has not run; production keeps no Instagram flow).

- [ ] **Step 5: Commit and stop**

```bash
git add docs/v2/device-experiments.md && git commit -m "docs(v2-phone): record that Instagram notifications carry no stable conversation id"
```

Stop the plan here; open a pull request with Tasks 1–19 only if the owner decides to keep them (they change no
production behaviour: `PRODUCTION_FLOWS` stays empty).

---

### Task 26: Contingency — the Instagram probe runs in a work profile (`D-IG-PROBE-APP` = `work-profile`; C12-11)

**Runs only when Task 1's gate printed `RUN Task 26 (D-IG-PROBE-APP = work-profile)`**, right after Task 19 (Steps
1–5) and in place of Task 22 (Step 6). With `lite` this task is skipped.

**Files:**
- Modify: `docs/v2/contracts.md` (C12-11 is already there marked **Conditional**, D335: §6.5(h)'s block becomes part of the `// v2/libs/contracts/src/phone/enums.ts` block after `PACKAGE_PROFILE` and §6.5(e)'s C12-11 bullet becomes current text; then `pnpm contracts:extract`)
- Modify: `v2/services/phone/src/application/accounts/account-admin.ts`, `v2/services/phone/src/application/ports/app-flow-registry.port.ts`, `v2/services/phone/src/application/flows/flow-io.ts`, `v2/services/phone/src/application/flows/flow-runner.ts`, `v2/services/phone/src/application/flows/restart-recovery.ts`, `v2/services/phone/src/application/apps/app-watch.ts`, `v2/services/phone/src/application/intents/accept-send.ts`, `v2/services/phone/src/application/intents/intent-runner.ts`, `v2/services/phone/src/application/intents/probe-send.ts`, `v2/services/phone/src/application/observations/notification-reader.ts`, `v2/services/phone/src/application/observations/reconcile-thread.ts`, `v2/services/phone/src/application/observations/sweep.ts`, `v2/services/phone/src/application/use-cases/recover-device-job.use-case.ts`, `v2/services/phone/src/application/use-cases/accept-message-request-job.use-case.ts` (plan 11 Tasks 32, 33; one use case per file, D293), `v2/services/phone/src/composition/flows.ts`, `v2/services/phone/test/recorded/render-data.ts`; Step 6: `v2/services/phone/src/composition/flows.ts`, `v2/services/phone/src/adapters/outbound/apps/send-tap.ts`, `v2/services/phone/test/registration/flows.instagram.spec.ts`
- Test: `v2/services/phone/src/composition/work-profile.spec.ts`

**Interfaces:**
- Consumes: plan 05's work-profile contingency (doctor `apps-installed` finds the managed profile and Instagram in it); plan 11's `AppFlowRegistry`, `createFlowIo`, `AccountAdmin.add`, `PACKAGE_PROFILE`.
- Produces: `accountRoleOf(packageName, androidUserId)` (C12-11); `AppFlowRegistry.get(accountPackage, role?)`; `FlowEntry.role?`; `createFlowIo(deps)` with the optional `deps.androidUserId` (`am start --user <id>`); every flow lookup by the account's role; `RECORDED_PACKAGES = ['com.instagram.android']`; production registers `com.instagram.android` twice (BUSINESS, and PROBE over the business data with `role: 'PROBE'`, `inbox: null`).

Spec §7.5 "Prob hesapları": Lite is not drivable on this phone (experiment 6), so the probe account runs in a copy of
Instagram in the managed work profile (plan 05's contingency installed it; the owner logged the probe account in
there by hand). It is the same app and version as the business app, so it needs no recording of its own: Task 20
records only the business app, and the probe flow is the business data with the probe's role. Register the probe
account with its user: `jeeta-phone account add --package com.instagram.android --user <work profile id> --identity
'<probe username>' --display-name 'Prob Instagram' --pair <business account id>` (contracts §6.5(i); the role now
follows the user). Both roles then run one package at one version: their version rows stay apart because
`validated_app_versions` is keyed `(tenantId, packageName, side, versionName)` (spec §7.5 "anahtar `(paket, sürüm, rol)`",
D324) and plan 11's version check already writes `side = account.role` — which `accountRoleOf` sets to `PROBE` for the
work-profile account — so the business copy keeps its 100/20-turn canary and the probe copy validates itself after 20
turns; nothing in the version code changes here.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/composition/work-profile.spec.ts`:

```ts
// v2/services/phone/src/composition/work-profile.spec.ts — plan 12 Task 26 (D-IG-PROBE-APP = work-profile, C12-11): the
// Instagram probe is com.instagram.android in another Android user; its role comes from that user, the registry
// keeps one flow per (package, role), and its app is started in its own user.
import { accountRoleOf, type AdbCall, type AdbPort, type AdbResult, type LeaseGuard, type UiDriver } from '@jeeta/contracts';
import type { AppFlow } from '../application/flows/app-flow';
import { createFlowIo } from '../application/flows/flow-io';
import { createFlowRegistry } from './flows';

const guard: LeaseGuard = { token: 't:1', signal: new AbortController().signal, isCurrent: () => true };

describe('the Instagram probe in a work profile (C12-11)', () => {
  it('the role of an account: com.instagram.android in user 0 is the business, in any other user the probe', () => {
    expect([accountRoleOf('com.instagram.android', 0), accountRoleOf('com.instagram.android', 10), accountRoleOf('com.instagram.lite', 0), accountRoleOf('com.whatsapp.w4b', 10)])
      .toEqual(['BUSINESS', 'PROBE', 'PROBE', 'BUSINESS']);
  });

  it('one flow per package and role; without a role the package role is meant', () => {
    const business = { packageName: 'com.instagram.android' } as AppFlow;
    const probe = { packageName: 'com.instagram.android' } as AppFlow;
    const flows = createFlowRegistry([{ accountPackage: 'com.instagram.android', flow: business }, { accountPackage: 'com.instagram.android', role: 'PROBE', flow: probe }]);
    expect(flows.get('com.instagram.android')).toBe(business);
    expect(flows.get('com.instagram.android', 'BUSINESS')).toBe(business);
    expect(flows.get('com.instagram.android', 'PROBE')).toBe(probe);
    expect(flows.get('com.instagram.lite')).toBeNull();
    expect(flows.all()).toEqual([business, probe]);
  });

  it('an app in another user is started there; user 0 needs no flag', async () => {
    const calls: string[][] = [];
    const adb = { execOut: (call: AdbCall) => { calls.push([...call.args]); return Promise.resolve<AdbResult>({ ok: true, stdout: new Uint8Array(), text: 'Status: ok', durationMs: 1 }); } } as unknown as AdbPort;
    const io10 = createFlowIo({ serial: 's', guard, adb, ui: () => ({}) as UiDriver, stepTimeoutMs: 10, callTimeoutMs: 10, androidUserId: 10 });
    await io10.openUrl('https://ig.me/m/jeeta-fixture-business', 'com.instagram.android');
    await io10.launch('com.instagram.android');
    const io0 = createFlowIo({ serial: 's', guard, adb, ui: () => ({}) as UiDriver, stepTimeoutMs: 10, callTimeoutMs: 10, androidUserId: 0 });
    await io0.launch('com.instagram.android');
    expect(calls.map((c) => c.slice(0, 4).join(' '))).toEqual(['am start --user 10', 'am start --user 10', 'am start -W -a']);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/composition/work-profile.spec.ts`
Expected: FAIL — `accountRoleOf is not a function` (and the registry returns the PROBE entry for both lookups).

- [ ] **Step 3: Implement**

`docs/v2/contracts.md` already holds C12-11 marked **Conditional** (D335); turn it into the current shape and remove
the marker:

1. §6.5(h): delete the paragraph that starts `**Conditional** (D335; plan 12 C12-11 — only under plan 12's Task 26`
   together with its `ts` block (first line `// Conditional (C12-11), not the current shape — …`). Paste that block's
   doc comment and `accountRoleOf` function — without the `// Conditional …` first line — into the `ts` block whose first
   line is `// v2/libs/contracts/src/phone/enums.ts`, right after the `PACKAGE_PROFILE` constant, and in its place write
   the sentence: `The role of an app account follows its (package, Android user) pair — accountRoleOf, phone/enums.ts —
   because docs/v2/device-experiments.md records D-IG-PROBE-APP = work-profile (plan 12 C12-11, Task 26); the version
   rows stay apart by side (D324).`
2. §6.5(e): move the bullet `plan 12 C12-11, Task 26 (…): AppFlowRegistry.get(accountPackage, role?) … when the id is not
   0.` out of the list under `**Conditional** (D335) — typing options of the flow surface` into a plain paragraph after
   that list, starting `Under D-IG-PROBE-APP = work-profile (recorded; plan 12 C12-11, Task 26):`.
3. In the header's "Mechanically verified" paragraph, drop `no accountRoleOf` from the list of shapes not in force and
   `C12-11's accountRoleOf` from the two Conditional blocks not extracted.

Run from `v2/`: `pnpm contracts:extract && pnpm contracts:check` (exit 0; `libs/contracts/src/phone/enums.ts` now
exports `accountRoleOf`), and `grep -c 'Conditional (C12-11)' ../docs/v2/contracts.md` prints `0`.

`v2/services/phone/src/composition/flows.ts` (the registry keys by package and role):

```diff
--- a/v2/services/phone/src/composition/flows.ts
+++ b/v2/services/phone/src/composition/flows.ts
@@ -1,17 +1,18 @@
 // v2/services/phone/src/composition/flows.ts — the production flow registry. Plan 11 ships none (no selector is ever
 // invented, spec §14 "Sıralama notları"); plan 12 appends Instagram, plan 13 WhatsApp Business (and their probe apps).
-import type { PhonePackage } from '@jeeta/contracts';
+import { PACKAGE_PROFILE, type AccountRole, type PhonePackage } from '@jeeta/contracts';
 import type { AppFlow } from '../application/flows/app-flow';
 import type { AppFlowRegistry } from '../application/ports/app-flow-registry.port';
 
-export interface FlowEntry { accountPackage: PhonePackage; flow: AppFlow }
+export interface FlowEntry { accountPackage: PhonePackage; role?: AccountRole; flow: AppFlow }
 
 export const PRODUCTION_FLOWS: ReadonlyArray<FlowEntry> = [];
 
 export function createFlowRegistry(entries: ReadonlyArray<FlowEntry>): AppFlowRegistry {
-  const byPackage = new Map(entries.map((e) => [e.accountPackage, e.flow] as const));
+  const keyOf = (pkg: PhonePackage, role?: AccountRole): string => `${pkg}|${role ?? PACKAGE_PROFILE[pkg].role}`;
+  const byPackage = new Map(entries.map((e) => [keyOf(e.accountPackage, e.role), e.flow] as const));
   return {
-    get: (accountPackage) => byPackage.get(accountPackage) ?? null,
+    get: (accountPackage, role) => byPackage.get(keyOf(accountPackage, role)) ?? null,
     all: () => [...new Set(byPackage.values())],
   };
 }
```

The account's role, the registry port, the user of `am start`, and every lookup by the account's role:

```diff
--- a/v2/services/phone/src/application/accounts/account-admin.ts
+++ b/v2/services/phone/src/application/accounts/account-admin.ts
@@ -1,7 +1,7 @@
 // v2/services/phone/src/application/accounts/account-admin.ts — `jeeta-phone account add|remove` (spec §7.5 "Prob
 // hesapları"; D183): an app account is a session opened by hand on the phone; the machine declares it.
 import { domainError, err, ok, toE164, type Result } from '@jeeta/kernel';
-import { PACKAGE_PROFILE, makeEvent, type Actor, type AppError, type PhonePackage } from '@jeeta/contracts';
+import { PACKAGE_PROFILE, accountRoleOf, makeEvent, type Actor, type AppError, type PhonePackage } from '@jeeta/contracts';
 import { audit, eventMeta, type PhoneCore } from '../core';
 import type { AppAccountRecord } from '../ports/app-account.repository.port';
 import { registrationOf } from '../queries/phone-queries';
@@ -16,7 +16,7 @@
   async add(input: AccountAddInput): Promise<Result<AppAccountRecord, AppError>> {
     const c = this.d.core;
     const t = c.tenantId;
-    const profile = PACKAGE_PROFILE[input.packageName];
+    const profile = { ...PACKAGE_PROFILE[input.packageName], role: accountRoleOf(input.packageName, input.androidUserId) };
     const devices = await c.devices.list(t);
     const device = input.deviceSerial === null ? (devices.length === 1 ? devices[0] : undefined) : devices.find((x) => x.serial === input.deviceSerial);
     if (device === undefined) return err(domainError('PHONE_DEVICE_NOT_FOUND', 'name the device with --serial (or attach exactly one)'));
--- a/v2/services/phone/src/application/ports/app-flow-registry.port.ts
+++ b/v2/services/phone/src/application/ports/app-flow-registry.port.ts
@@ -1,9 +1,10 @@
 // v2/services/phone/src/application/ports/app-flow-registry.port.ts — C11-3: one AppFlow per account package; the
 // composition registers plans 12/13's drivers (production) or the fixture flow (tests). No flow = HUMAN_ONLY (C11-2).
-import type { PhonePackage } from '@jeeta/contracts';
+import type { AccountRole, PhonePackage } from '@jeeta/contracts';
 import type { AppFlow } from '../flows/app-flow';
 
 export interface AppFlowRegistry {
-  get(accountPackage: PhonePackage): AppFlow | null;
+  /** `role` defaults to the package's role (PACKAGE_PROFILE); C12-11: a work-profile account passes its own. */
+  get(accountPackage: PhonePackage, role?: AccountRole): AppFlow | null;
   all(): ReadonlyArray<AppFlow>;
 }
--- a/v2/services/phone/src/application/flows/flow-io.ts
+++ b/v2/services/phone/src/application/flows/flow-io.ts
@@ -45,7 +45,9 @@
 
 /** `data`: the driver data of the app the flow drives. Every flow, read, recovery and job of the service passes it
  *  (so tapOn refuses on SETTINGS_SENSITIVE); only the emulator lane's raw adapter checks omit it. */
-export function createFlowIo(deps: { serial: string; guard: LeaseGuard; adb: AdbPort; ui: () => UiDriver; stepTimeoutMs: number; callTimeoutMs: number; data?: DriverData }): FlowIo {
+export function createFlowIo(deps: { serial: string; guard: LeaseGuard; adb: AdbPort; ui: () => UiDriver; stepTimeoutMs: number; callTimeoutMs: number; data?: DriverData; androidUserId?: number }): FlowIo {
+  /** C12-11: an app in a work profile is started in its own Android user (`am start --user <id>`). */
+  const user = deps.androidUserId === undefined || deps.androidUserId === 0 ? [] : ['--user', String(deps.androidUserId)];
   const run = async (args: string[], marker: string | RegExp | null): Promise<Result<string, UiError>> => {
     const r = await deps.adb.execOut({ serial: deps.serial, args, timeoutMs: deps.callTimeoutMs, successMarker: marker }, deps.guard);
     return r.ok ? ok(r.text) : err(adbUiError(r));
@@ -56,11 +58,11 @@
     stepTimeoutMs: deps.stepTimeoutMs,
     ui: deps.ui,
     async openUrl(url, pkg) {
-      const r = await run(['am', 'start', '-W', '-a', 'android.intent.action.VIEW', '-d', url, ...(pkg === null ? [] : ['-p', pkg])], AM_START_OK_MARKER);
+      const r = await run(['am', 'start', ...user, '-W', '-a', 'android.intent.action.VIEW', '-d', url, ...(pkg === null ? [] : ['-p', pkg])], AM_START_OK_MARKER);
       return r.ok ? ok(undefined) : r;
     },
     async launch(pkg) {
-      const r = await run(['am', 'start', '-W', '-a', 'android.intent.action.MAIN', '-c', 'android.intent.category.LAUNCHER', '-p', pkg], AM_START_OK_MARKER);
+      const r = await run(['am', 'start', ...user, '-W', '-a', 'android.intent.action.MAIN', '-c', 'android.intent.category.LAUNCHER', '-p', pkg], AM_START_OK_MARKER);
       return r.ok ? ok(undefined) : r;
     },
     async key(code) {
--- a/v2/services/phone/src/application/flows/flow-runner.ts
+++ b/v2/services/phone/src/application/flows/flow-runner.ts
@@ -101,7 +101,7 @@
   constructor(private readonly d: FlowRunnerDeps) { this.pollMs = d.verifyPollMs ?? 1_000; }
 
   async run(ctx: RunContext): Promise<FlowOutcome> {
-    const io = createFlowIo({ serial: ctx.device.serial, guard: ctx.grant, adb: this.d.adb, ui: () => this.d.ui.current(), stepTimeoutMs: this.d.stepTimeoutMs, callTimeoutMs: this.d.callTimeoutMs, data: ctx.flow.data });
+    const io = createFlowIo({ serial: ctx.device.serial, guard: ctx.grant, adb: this.d.adb, ui: () => this.d.ui.current(), stepTimeoutMs: this.d.stepTimeoutMs, callTimeoutMs: this.d.callTimeoutMs, data: ctx.flow.data, androidUserId: ctx.account.androidUserId });
     const r: Run = { ctx, io, seq: 0, irreversible: false, composeMayHoldText: false, allowAtMs: null, anchor: { count: 0, last: null }, dialogs: new Map(), backTried: false };
     this.d.hooks.onFlowStarted?.(ctx.account);
     try {
--- a/v2/services/phone/src/application/flows/restart-recovery.ts
+++ b/v2/services/phone/src/application/flows/restart-recovery.ts
@@ -40,7 +40,7 @@
     let s: Settlement = unconfirmed('PROCESS_RESTARTED', null);
     const account = intent.appAccountId === null ? null : await c.accounts.get(t, intent.appAccountId);
     const device = account === null ? null : await c.devices.get(t, account.deviceId);
-    const flow = account === null ? null : this.d.flows.get(account.packageName);
+    const flow = account === null ? null : this.d.flows.get(account.packageName, account.role);
     const thread = intent.threadId === null ? null : await c.threads.get(t, intent.threadId);
     const anchorRow = intent.anchorObservationId === null ? null : await c.observations.get(t, intent.anchorObservationId);
     const grant = device === null ? null : this.d.lease.tryAcquire({ holder: 'RECONCILE', intentId: intent.id });
@@ -49,7 +49,7 @@
         const ui = await this.d.ui.ensure(device.serial, grant);
         if (ui.ok) {
           await this.d.ui.resetIme(device.serial, grant);
-          const io = createFlowIo({ serial: device.serial, guard: grant, adb: this.d.adb, ui: () => this.d.ui.current(), stepTimeoutMs: this.d.stepTimeoutMs, callTimeoutMs: this.d.callTimeoutMs, data: flow.data });
+          const io = createFlowIo({ serial: device.serial, guard: grant, adb: this.d.adb, ui: () => this.d.ui.current(), stepTimeoutMs: this.d.stepTimeoutMs, callTimeoutMs: this.d.callTimeoutMs, data: flow.data, androidUserId: account.androidUserId });
           const identity = thread.identityKind !== null && thread.identityValue !== null ? { kind: thread.identityKind, value: thread.identityValue } : null;
           const newest = await c.observations.newestInbound(t, thread.id);
           const opened = await flow.openForRead(io, { conversationKey: thread.conversationKey, identity, title: thread.lastTitle, lastInboundText: newest?.text ?? null });
--- a/v2/services/phone/src/application/apps/app-watch.ts
+++ b/v2/services/phone/src/application/apps/app-watch.ts
@@ -32,7 +32,7 @@
   async automationModeOf(account: AppAccountRecord): Promise<AutomationMode> {
     const c = this.d.core;
     const version = account.versionName === null ? null : await c.versions.get(c.tenantId, account.packageName, account.role, account.versionName);
-    return deriveAutomationMode({ mode: account.mode, haltedAt: account.haltedAt, role: account.role, versionValidated: version === null ? null : version.validatedAt !== null, hasFlow: this.d.flows.get(account.packageName) !== null });
+    return deriveAutomationMode({ mode: account.mode, haltedAt: account.haltedAt, role: account.role, versionValidated: version === null ? null : version.validatedAt !== null, hasFlow: this.d.flows.get(account.packageName, account.role) !== null });
   }
 
   /** The FlowHooks the flow runner calls (Task 21). */
@@ -103,7 +103,7 @@
     if (device === null || !device.ready) return;
     const c = this.d.core;
     for (const account of await c.accounts.listLive(c.tenantId)) {
-      const pkg = this.d.flows.get(account.packageName)?.packageName ?? account.packageName;
+      const pkg = this.d.flows.get(account.packageName, account.role)?.packageName ?? account.packageName;
       const r = await this.d.adb.execOut({ serial: device.serial, args: ['dumpsys', 'package', pkg], timeoutMs: this.d.callTimeoutMs, successMarker: null }, null);
       if (!r.ok) continue;
       const v = parsePackageVersion(r.text);
@@ -154,7 +154,7 @@
     const c = this.d.core;
     const nowMs = c.clock.monotonicMs();
     for (const account of await c.accounts.listLive(c.tenantId)) {
-      const flow = this.d.flows.get(account.packageName);
+      const flow = this.d.flows.get(account.packageName, account.role);
       if (flow === null || account.haltedAt !== null) continue;
       const last = this.touched.get(account.id);
       if (last === undefined) { this.touched.set(account.id, nowMs); continue; }       // start-up counts as use
@@ -164,7 +164,7 @@
       try {
         const ui = await this.d.ui.ensure(device.serial, grant);
         if (!ui.ok) continue;
-        const io = createFlowIo({ serial: device.serial, guard: grant, adb: this.d.adb, ui: () => this.d.ui.current(), stepTimeoutMs: this.d.stepTimeoutMs, callTimeoutMs: this.d.callTimeoutMs, data: flow.data });
+        const io = createFlowIo({ serial: device.serial, guard: grant, adb: this.d.adb, ui: () => this.d.ui.current(), stepTimeoutMs: this.d.stepTimeoutMs, callTimeoutMs: this.d.callTimeoutMs, data: flow.data, androidUserId: account.androidUserId });
         await io.launch(flow.packageName);
         // Plan 12: an app may open on a screen no rule names (Instagram's feed); only reaching the chat list proves a
         // session. openChatList stops at a login, a restriction or a dialog, which the classification below sees.
--- a/v2/services/phone/src/application/use-cases/recover-device-job.use-case.ts
+++ b/v2/services/phone/src/application/use-cases/recover-device-job.use-case.ts
@@ -38,7 +38,7 @@
         case 'WAKE_SCREEN': status = await run(['input', 'keyevent', 'KEYCODE_WAKEUP'], ANY_OUTPUT) ? 'OK' : 'FAILED'; break;
         case 'RESTART_APP': {
           const account = p.appAccountId === null ? null : await c.accounts.get(t, p.appAccountId);
-          const pkg = account === null ? null : (this.d.flows.get(account.packageName)?.packageName ?? account.packageName);
+          const pkg = account === null ? null : (this.d.flows.get(account.packageName, account.role)?.packageName ?? account.packageName);
           const stopped = pkg !== null && (await this.d.adb.forceStop(device.serial, pkg, grant)).ok;
           status = stopped && pkg !== null && await run(['am', 'start', '-W', '-a', 'android.intent.action.MAIN', '-c', 'android.intent.category.LAUNCHER', '-p', pkg], 'Status: ok') ? 'OK' : 'FAILED';
           break;
--- a/v2/services/phone/src/application/intents/accept-send.ts
+++ b/v2/services/phone/src/application/intents/accept-send.ts
@@ -49,7 +49,7 @@
     const device = await c.devices.get(t, account.deviceId);
     const version = account.versionName === null ? null : await c.versions.get(t, account.packageName, account.role, account.versionName);
     const probe = account.probeCounterpartId === null ? null : await c.accounts.get(t, account.probeCounterpartId);
-    const flow = this.d.flows.get(account.packageName);
+    const flow = this.d.flows.get(account.packageName, account.role);
     const hour = await c.intents.countTapIntended(t, account.id, new Date(now.getTime() - 3_600_000));
     const day = await c.intents.countTapIntended(t, account.id, new Date(now.getTime() - 86_400_000));
     const refusal = evaluateAcceptanceGates({
--- a/v2/services/phone/src/application/intents/intent-runner.ts
+++ b/v2/services/phone/src/application/intents/intent-runner.ts
@@ -68,7 +68,7 @@
     if (next.notAfter.getTime() <= now.getTime()) { await this.settle(next, failed('INTENT_EXPIRED', null)); return 'ran'; }
     const account = accounts.find((a) => a.id === next.appAccountId);
     const deviceRow = account === undefined ? null : await c.devices.get(t, account.deviceId);
-    const flow = account === undefined ? null : this.d.flows.get(account.packageName);
+    const flow = account === undefined ? null : this.d.flows.get(account.packageName, account.role);
     if (account === undefined || deviceRow === null || flow === null) { await this.settle(next, failed('CHANNEL_HUMAN_ONLY', 'NO_DRIVER')); return 'ran'; }
     const hour = await c.intents.countTapIntended(t, account.id, new Date(now.getTime() - 3_600_000));
     const day = await c.intents.countTapIntended(t, account.id, new Date(now.getTime() - 86_400_000));
--- a/v2/services/phone/src/application/intents/probe-send.ts
+++ b/v2/services/phone/src/application/intents/probe-send.ts
@@ -30,7 +30,7 @@
     const token = probeTokenIn(req.text);
     if (token === null || token.runId !== req.runId || token.depth !== req.depth) return err(domainError('COMMON_VALIDATION_FAILED', 'text must carry this run\'s PRB token'));
     const now = c.clock.wallNow();
-    const flow = this.d.flows.get(probe.packageName);
+    const flow = this.d.flows.get(probe.packageName, probe.role);
     const hour = await c.intents.countTapIntended(t, probe.id, new Date(now.getTime() - 3_600_000));
     const day = await c.intents.countTapIntended(t, probe.id, new Date(now.getTime() - 86_400_000));
     const impl = CHANNEL_IMPLEMENTATIONS[req.channel === 'WHATSAPP' ? 'WHATSAPP/phone' : 'INSTAGRAM/phone'];
--- a/v2/services/phone/src/application/observations/notification-reader.ts
+++ b/v2/services/phone/src/application/observations/notification-reader.ts
@@ -72,7 +72,7 @@
     if (device === null || !device.ready) return;
     const routable: Routable[] = [];
     for (const account of await c.accounts.listLive(c.tenantId)) {
-      const flow = this.d.flows.get(account.packageName);
+      const flow = this.d.flows.get(account.packageName, account.role);
       if (flow !== null) routable.push({ id: account.id, packageName: flow.packageName, androidUserId: account.androidUserId, account, flow });
     }
     if (routable.length === 0) return;
--- a/v2/services/phone/src/application/use-cases/accept-message-request-job.use-case.ts
+++ b/v2/services/phone/src/application/use-cases/accept-message-request-job.use-case.ts
@@ -27,7 +27,7 @@
     if (device === null || !device.ready) return { kind: 'retry', error: 'DEVICE_NOT_READY', delayMs: 30_000 };
     const account = await c.accounts.get(t, job.payload.appAccountId);
     const thread = await c.threads.get(t, job.payload.threadId);
-    const flow = account === null ? null : this.d.flows.get(account.packageName);
+    const flow = account === null ? null : this.d.flows.get(account.packageName, account.role);
     if (account === null || thread === null || flow === null) return { kind: 'done' };
     const grant = this.d.lease.tryAcquire({ holder: 'RECONCILE', jobId: job.id });
     if (grant === null) return { kind: 'retry', error: 'LEASE_BUSY', delayMs: 5_000 };
@@ -39,7 +39,7 @@
     try {
       const ui = await this.d.ui.ensure(device.serial, grant);
       if (!ui.ok) return { kind: 'retry', error: ui.error.code, delayMs: 30_000 };
-      const io = createFlowIo({ serial: device.serial, guard: grant, adb: this.d.adb, ui: () => this.d.ui.current(), stepTimeoutMs: this.d.stepTimeoutMs, callTimeoutMs: this.d.callTimeoutMs, data: flow.data });
+      const io = createFlowIo({ serial: device.serial, guard: grant, adb: this.d.adb, ui: () => this.d.ui.current(), stepTimeoutMs: this.d.stepTimeoutMs, callTimeoutMs: this.d.callTimeoutMs, data: flow.data, androidUserId: account.androidUserId });
       const identity = thread.identityKind !== null && thread.identityValue !== null ? { kind: thread.identityKind, value: thread.identityValue } : null;
       const newest = await c.observations.newestInbound(t, thread.id);
       const opened = await flow.openForRead(io, { conversationKey: thread.conversationKey, identity, title: thread.lastTitle, lastInboundText: newest?.text ?? null });
--- a/v2/services/phone/src/application/observations/reconcile-thread.ts
+++ b/v2/services/phone/src/application/observations/reconcile-thread.ts
@@ -35,11 +35,11 @@
     const device = this.d.device();
     if (device === null || !device.ready) return { kind: 'retry', error: 'DEVICE_NOT_READY', delayMs: 30_000 };
     const account = await c.accounts.get(c.tenantId, job.payload.appAccountId);
-    const flow = account === null || account.removedAt !== null ? null : this.d.flows.get(account.packageName);
+    const flow = account === null || account.removedAt !== null ? null : this.d.flows.get(account.packageName, account.role);
     if (account === null || flow === null) return { kind: 'done' };
     const grant = this.d.lease.tryAcquire({ holder: 'RECONCILE', jobId: job.id });
     if (grant === null) return { kind: 'retry', error: 'LEASE_BUSY', delayMs: 5_000 };
-    const r: Read = { account, flow, grant, device, job, seq: 0, io: createFlowIo({ serial: device.serial, guard: grant, adb: this.d.adb, ui: () => this.d.ui.current(), stepTimeoutMs: this.d.stepTimeoutMs, callTimeoutMs: this.d.callTimeoutMs, data: flow.data }) };
+    const r: Read = { account, flow, grant, device, job, seq: 0, io: createFlowIo({ serial: device.serial, guard: grant, adb: this.d.adb, ui: () => this.d.ui.current(), stepTimeoutMs: this.d.stepTimeoutMs, callTimeoutMs: this.d.callTimeoutMs, data: flow.data, androidUserId: account.androidUserId }) };
     try {
       const ui = await this.d.ui.ensure(device.serial, grant);
       if (!ui.ok) return { kind: 'retry', error: ui.error.code, delayMs: 30_000 };
--- a/v2/services/phone/src/application/observations/sweep.ts
+++ b/v2/services/phone/src/application/observations/sweep.ts
@@ -13,7 +13,7 @@
     const c = this.d.core;
     let queued = 0;
     for (const account of await c.accounts.listLive(c.tenantId)) {
-      if (account.role !== 'BUSINESS' || this.d.flows.get(account.packageName) === null) continue;
+      if (account.role !== 'BUSINESS' || this.d.flows.get(account.packageName, account.role) === null) continue;
       await enqueueReconcile(c, account.id, null, 'SWEEP');
       queued++;
     }
--- a/v2/services/phone/test/recorded/render-data.ts
+++ b/v2/services/phone/test/recorded/render-data.ts
@@ -5,7 +5,7 @@
 import type { IgDriverData } from '../../src/domain/apps/instagram-family/ig-data';
 
 /** The business app and the probe app of the Instagram channel (D-IG-PROBE-APP = lite; Task 26 changes it). */
-export const RECORDED_PACKAGES = ['com.instagram.android', 'com.instagram.lite'] as const;
+export const RECORDED_PACKAGES = ['com.instagram.android'] as const;   // C12-11: no Lite recording
 
 export interface GeneratedNames { dataConst: string; packageConst: string; sendConst: string }
```

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/composition/work-profile.spec.ts && pnpm --filter @jeeta/phone test && pnpm --filter @jeeta/phone exec tsc -p tsconfig.json --noEmit`
Expected: `Tests: 3 passed, 3 total`; the unit lane green (every plan 11 suite: the optional role keeps one flow per
package); exit 0.

- [ ] **Step 5: Commit**

```bash
git add docs/v2/contracts.md v2/libs/contracts/src v2/services/phone/src v2/services/phone/test/recorded/render-data.ts \
  && git commit -m "feat(v2-phone): run the Instagram probe in a work profile"
```

- [ ] **Step 6: After Task 21, instead of Task 22 — register the business app and its work-profile probe**

`v2/services/phone/test/registration/flows.instagram.spec.ts`:

```ts
// v2/services/phone/test/registration/flows.instagram.spec.ts — plan 12 Tasks 22 and 26 (D-IG-PROBE-APP = work-profile):
// the business app and its work-profile copy (the probe) are both com.instagram.android; the account's role picks the
// flow, and the work-profile app is started in its own Android user. Outside src/ (plan 01c X10).
import { ok } from '@jeeta/kernel';
import { accountRoleOf, type AdbCall, type AdbPort, type AdbResult, type LeaseGuard, type UiDriver, type UiSelectorChain } from '@jeeta/contracts';
import { SendTap } from '../../src/adapters/outbound/apps/send-tap';
import { createFlowIo } from '../../src/application/flows/flow-io';
import { igDriverDataProblems, type IgDriverData } from '../../src/domain/apps/instagram-family/ig-data';
import { INSTAGRAM_DATA } from '../../src/domain/apps/com.instagram.android/recorded-data';
import { SEND_BUTTON_INSTAGRAM } from '../../src/domain/apps/com.instagram.android/selectors';
import { createFlowRegistry, PRODUCTION_FLOWS } from '../../src/composition/flows';

const guard: LeaseGuard = { token: 't:1', signal: new AbortController().signal, isCurrent: () => true };

describe('the production flow registry with the probe in a work profile (C12-11)', () => {
  it('an account of com.instagram.android in user 0 is the business, in any other user the probe', () => {
    expect([accountRoleOf('com.instagram.android', 0), accountRoleOf('com.instagram.android', 10), accountRoleOf('com.whatsapp', 0)]).toEqual(['BUSINESS', 'PROBE', 'PROBE']);
  });

  it('the role picks the flow: the business searches its inbox, the probe opens its chat by ig.me; both data usable', () => {
    const flows = createFlowRegistry(PRODUCTION_FLOWS);
    const business = flows.get('com.instagram.android', 'BUSINESS');
    const probe = flows.get('com.instagram.android', 'PROBE');
    expect(flows.get('com.instagram.android')).toBe(business);
    expect((business?.data as IgDriverData).ig.role).toBe('BUSINESS');
    expect((probe?.data as IgDriverData).ig).toMatchObject({ role: 'PROBE', inbox: null });
    expect(igDriverDataProblems(probe?.data as IgDriverData)).toEqual([]);
    expect(flows.get('com.instagram.lite')).toBeNull();
  });

  it('the work-profile app is opened in its own user; the Send tap is the one recorded chain', async () => {
    const calls: string[][] = [];
    const adb = { execOut: (call: AdbCall) => { calls.push([...call.args]); return Promise.resolve<AdbResult>({ ok: true, stdout: new Uint8Array(), text: 'Status: ok', durationMs: 1 }); } } as unknown as AdbPort;
    const io = createFlowIo({ serial: 's', guard, adb, ui: () => ({}) as UiDriver, stepTimeoutMs: 10, callTimeoutMs: 10, androidUserId: 10 });
    await io.openUrl('https://ig.me/m/jeeta-fixture-business', 'com.instagram.android');
    expect(calls[0]?.slice(0, 4)).toEqual(['am', 'start', '--user', '10']);
    const asked: UiSelectorChain[] = [];
    const ui = { find: (c: UiSelectorChain) => { asked.push(c); return Promise.resolve(ok({ id: 'x' })); }, tap: () => Promise.resolve(ok(undefined)) } as unknown as UiDriver;
    expect(await new SendTap().tapSend({ targetPackage: 'com.instagram.android', ui, guard, timeoutMs: 10 })).toEqual(ok(undefined));
    expect(asked).toEqual([SEND_BUTTON_INSTAGRAM]);
    expect(igDriverDataProblems(INSTAGRAM_DATA)).toEqual([]);
  });
});
```

Run it first (from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/registration`) and see it
fail (`Received: null` for the PROBE flow). Then `v2/services/phone/src/composition/flows.ts`:

```diff
--- a/v2/services/phone/src/composition/flows.ts
+++ b/v2/services/phone/src/composition/flows.ts
@@ -2,11 +2,24 @@
 // invented, spec §14 "Sıralama notları"); plan 12 appends Instagram, plan 13 WhatsApp Business (and their probe apps).
 import { PACKAGE_PROFILE, type AccountRole, type PhonePackage } from '@jeeta/contracts';
 import type { AppFlow } from '../application/flows/app-flow';
+import { createInstagramFlow, type InstagramFlowOptions } from '../application/flows/com.instagram.android/instagram.flow';
 import type { AppFlowRegistry } from '../application/ports/app-flow-registry.port';
+import { INSTAGRAM_DATA } from '../domain/apps/com.instagram.android/recorded-data';
 
 export interface FlowEntry { accountPackage: PhonePackage; role?: AccountRole; flow: AppFlow }
 
-export const PRODUCTION_FLOWS: ReadonlyArray<FlowEntry> = [];
+/** How Instagram's compose field is typed into, as experiment 5 recorded it: the contingency Tasks 27, 28 and 30 of
+ *  plan 12 each add their own line here (empty = setValue holds the text exactly, enables Send, a line feed is text). */
+export const INSTAGRAM_FLOW_OPTIONS: InstagramFlowOptions = {
+};
+
+/** Plan 12: the Instagram business app and (C12-11, Task 26) its work-profile copy as the probe, over the business data. */
+export const PRODUCTION_FLOWS: ReadonlyArray<FlowEntry> = [
+  { accountPackage: 'com.instagram.android', flow: createInstagramFlow(INSTAGRAM_DATA, INSTAGRAM_FLOW_OPTIONS) },
+  // C12-11: the probe account is Instagram itself in the work profile — the same app and version, so the business
+  // recording's data with the probe's role (it opens its one chat by ig.me; it has no inbox to search).
+  { accountPackage: 'com.instagram.android', role: 'PROBE', flow: createInstagramFlow({ ...INSTAGRAM_DATA, ig: { ...INSTAGRAM_DATA.ig, role: 'PROBE', inbox: null } }, INSTAGRAM_FLOW_OPTIONS) },
+];
 
 export function createFlowRegistry(entries: ReadonlyArray<FlowEntry>): AppFlowRegistry {
   const keyOf = (pkg: PhonePackage, role?: AccountRole): string => `${pkg}|${role ?? PACKAGE_PROFILE[pkg].role}`;
```

`v2/services/phone/src/adapters/outbound/apps/send-tap.ts`:

```diff
--- a/v2/services/phone/src/adapters/outbound/apps/send-tap.ts
+++ b/v2/services/phone/src/adapters/outbound/apps/send-tap.ts
@@ -2,11 +2,13 @@
 import { err, type Result } from '@jeeta/kernel';
 import type { LeaseGuard, UiDriver, UiError, UiSelectorChain } from '@jeeta/contracts';
 import type { SendTapPort } from '../../../application/ports/send-tap.port';
+import { INSTAGRAM_PACKAGE, SEND_BUTTON_INSTAGRAM } from '../../../domain/apps/com.instagram.android/selectors';
 import { FIXTURE_PACKAGE, SEND_BUTTON_FIXTURECHAT } from '../../../domain/apps/dev.jeeta.fixturechat/selectors';
 
 /** Package → its Send button. Plans 12 and 13 add the BUSINESS and PROBE apps here (probe-send taps the probe app's). */
 const SEND_BUTTONS: Readonly<Record<string, UiSelectorChain>> = {
   [FIXTURE_PACKAGE]: SEND_BUTTON_FIXTURECHAT,
+  [INSTAGRAM_PACKAGE]: SEND_BUTTON_INSTAGRAM,             // plan 12: the business app and (C12-11) its work-profile copy
 };
 
 export class SendTap implements SendTapPort {
```

If plan 13 landed first, its W4B/WA imports and `SEND_BUTTONS` entries are already in this file and the hunk above does
not apply as written: insert the Instagram import line right after the `SEND_BUTTON_FIXTURECHAT` import and the
entry right after `[FIXTURE_PACKAGE]: SEND_BUTTON_FIXTURECHAT,`, keeping plan 13's lines.

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/registration && pnpm arch:test`
Expected: `Tests: 3 passed, 3 total`; the architecture lane green. Commit:

```bash
git add v2/services/phone/src/composition/flows.ts v2/services/phone/src/adapters/outbound/apps/send-tap.ts v2/services/phone/test/registration \
  && git commit -m "feat(v2-phone): register Instagram and its work-profile probe"
```

---

### Task 27: Contingency — `setValue` does not hold the text exactly (`D-SETVALUE-EXACT-IG` = `no`; C12-12)

**Runs only when Task 1's gate printed `RUN Task 27 (D-SETVALUE-EXACT-IG = no)`**, right after Task 22. With `yes`
this task is skipped.

**Files:**
- Modify: `v2/services/phone/src/application/flows/app-flow.ts`, `v2/services/phone/src/application/flows/flow-runner.ts`, `v2/services/phone/src/application/flows/com.instagram.android/instagram.flow.ts`, `v2/services/phone/src/composition/flows.ts`, `docs/v2/contracts.md` (C12-12's first bullet is already there marked **Conditional**, D335: it becomes current text)
- Test: `v2/services/phone/src/application/flows/raw-typing.spec.ts`

**Interfaces:**
- Consumes: plan 11 `UiBackendManager.switchToRaw(serial, guard, reason)`, `RawAdbUiDriver.setText` (ADBKeyboard `ADB_INPUT_B64`), `flowRig({ textEntry })`.
- Produces: `AppFlow.typeOnRawAdb?: boolean`; `InstagramFlowOptions.typeOnRawAdb`; production Instagram types on raw adb.

Plan 05 decision table: "`no`: that app types through ADBKeyboard `ADB_INPUT_B64` on both backends". Before the send
fence (step 5) the runner switches the UI backend to raw adb (the switch rule: Appium's server stopped, the dump proven,
ADBKeyboard selected); step 7 then types there; `VERIFY_TEXT` still compares exactly, and every flow's end resets the
IME (plan 11). Switching before `TAP_INTENDED` keeps a failed switch retriable, and keeps the permit's 5 s validity.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/flows/raw-typing.spec.ts`:

```ts
// v2/services/phone/src/application/flows/raw-typing.spec.ts — plan 12 Task 27 (D-SETVALUE-EXACT-IG = no): step 7 types
// through raw adb and ADBKeyboard; the text arrives exactly and Send is tapped once (fixture app, simulated phone).
import { err } from '@jeeta/kernel';
import { flowRig, journalSteps } from '../../../test/support/flow-rig';
import { createFlowRegistry, PRODUCTION_FLOWS } from '../../composition/flows';

describe('step 7 on raw adb (plan 12 Task 27)', () => {
  it('switches to raw adb before typing, types the exact text with ADBKeyboard and sends once', async () => {
    const rig = await flowRig({ textEntry: 'after-tap-intended' });
    const ctx = await rig.context({ text: 'Kargonuz yolda 🚚 çğıİöşü' }, { flow: { ...rig.flow, typeOnRawAdb: true } });
    expect(rig.ui.state()).not.toBe('raw-adb');
    expect(await rig.runner.run(ctx)).toMatchObject({ kind: 'settled', settlement: { state: 'SENT' } });
    expect(rig.ui.state()).toBe('raw-adb');
    expect((rig.sim.adb as unknown as { calls: Array<readonly string[]> }).calls.some((c) => c[0] === 'am' && c[3] === 'ADB_INPUT_B64')).toBe(true);
    expect(rig.taps()).toBe(1);
    expect(journalSteps(rig.w, ctx.intent.id)).toEqual(expect.arrayContaining(['SET_TEXT', 'VERIFY_TEXT', 'TAP_DONE', 'VERIFY_BUBBLE']));
  });

  it('a switch that fails leaves the intent before TAP_INTENDED: FAILED (FLOW_ABORTED), nothing typed or tapped', async () => {
    const rig = await flowRig({ textEntry: 'after-tap-intended' });
    const ctx = await rig.context({}, { flow: { ...rig.flow, typeOnRawAdb: true } });
    rig.ui.switchToRaw = () => Promise.resolve(err({ code: 'IO', message: 'the uiautomator dump failed twice' }));
    expect(await rig.runner.run(ctx)).toMatchObject({ kind: 'settled', settlement: { state: 'FAILED', outcomeCode: 'FLOW_ABORTED', detail: 'UI_STEP_FAILED' } });
    expect(journalSteps(rig.w, ctx.intent.id)).not.toContain('TAP_INTENDED');
    expect(rig.taps()).toBe(0);
  });
});

describe('production Instagram flow under Task 27', () => {
  it('types on raw adb', () => {
    expect(createFlowRegistry(PRODUCTION_FLOWS).get('com.instagram.android')?.typeOnRawAdb).toBe(true);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows/raw-typing.spec.ts`
Expected: FAIL — `Expected: "raw-adb" Received: "appium"`, the failing switch is never asked (the intent settles
`SENT` on Appium), and `Received: undefined` for the production flow's `typeOnRawAdb`.

- [ ] **Step 3: Implement**

```diff
--- a/v2/services/phone/src/application/flows/app-flow.ts
+++ b/v2/services/phone/src/application/flows/app-flow.ts
@@ -26,6 +26,9 @@
   /** 'prefilled': the open step puts the body into the compose field (WhatsApp wa.me; checked at VERIFY_DRAFT);
    *  'after-tap-intended': the body is typed at SET_TEXT, after TAP_INTENDED (Instagram, spec §7.5 step 7). */
   readonly textEntry: 'prefilled' | 'after-tap-intended';
+  /** Plan 12 Task 27 (D-SETVALUE-EXACT-IG = no): setValue cannot hold the text exactly, so step 7 types on the raw-adb
+   *  backend (ADBKeyboard ADB_INPUT_B64), switching to it first. */
+  readonly typeOnRawAdb?: boolean;
   /** Gate 9 TEXT_FIDELITY: characters this app path cannot reproduce exactly (spec §7.5 "Metin sadakati"). */
   cannotReproduce(text: string): boolean;
   /** The stable thread key of a record; 'ignore' = broadcast list, community, channel or status (never written,
--- a/v2/services/phone/src/application/flows/flow-runner.ts
+++ b/v2/services/phone/src/application/flows/flow-runner.ts
@@ -145,6 +145,13 @@
     if (ctx.flow.textEntry === 'prefilled') {                                                                          // 4
       await this.step(r, 'VERIFY_DRAFT', () => (queue.composeText === ctx.intent.text ? Promise.resolve(ok(undefined)) : Promise.reject(new Stop(failed('TEXT_MISMATCH', null)))));
     }
+    // Plan 12 Task 27: the switch to raw adb happens BEFORE the fence — a failed switch is then a plain, retriable
+    // FAILED with nothing committed (after TAP_INTENDED it could only end UNCONFIRMED), and the permit's 5-second
+    // validity (SEND_PERMIT_VALID_MS) is not eaten by the switch, which force-stops Appium and proves the dump.
+    if (ctx.flow.typeOnRawAdb === true && this.d.ui.state() !== 'raw-adb') {
+      const switched = await this.d.ui.switchToRaw(ctx.device.serial, ctx.grant, 'SETVALUE_NOT_EXACT');
+      if (!switched.ok) throw new Stop(switched.error.code === 'LEASE_STALE' ? failed('FLOW_ABORTED', 'LEASE_LOST') : failed('FLOW_ABORTED', 'UI_STEP_FAILED'));
+    }
     for (let attempt = 0; ; attempt++) {                                                                               // 5
       await this.step(r, 'PERMIT', () => this.permit(r));
       if (this.d.core.clock.monotonicMs() - (r.allowAtMs ?? 0) <= SEND_PERMIT_VALID_MS) break;
```

In `v2/services/phone/src/application/flows/com.instagram.android/instagram.flow.ts`: in `interface
InstagramFlowOptions`, after `  refuseNewlines?: boolean;` add
```ts
  /** Task 27 (D-SETVALUE-EXACT-IG = no): step 7 types on raw adb with ADBKeyboard. */
  typeOnRawAdb?: boolean;
```
and in the returned object, after `    textEntry: 'after-tap-intended',` add `    typeOnRawAdb: opts.typeOnRawAdb === true,`.
In `v2/services/phone/src/composition/flows.ts`, inside `INSTAGRAM_FLOW_OPTIONS = {` add the line `  typeOnRawAdb: true,`.
In `docs/v2/contracts.md` §6.5(e), C12-12's Task 27 bullet is already present under `**Conditional** (D335) — typing
options of the flow surface`: move that bullet (`plan 12 C12-12, Task 27 (D-SETVALUE-EXACT-IG = no): AppFlow.typeOnRawAdb?:
boolean — …`) out of the list into a plain paragraph after it, starting `Under D-SETVALUE-EXACT-IG = no (recorded; plan 12
C12-12, Task 27):`, and run `pnpm contracts:check` from `v2/` (exit 0; the flow surface is not an extracted block).

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows test/instagram && pnpm --filter @jeeta/phone exec tsc -p tsconfig.json --noEmit`
Expected: `raw-typing` 3 passed, the flow suites and the goal test green; exit 0.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/flows v2/services/phone/src/composition/flows.ts docs/v2/contracts.md \
  && git commit -m "feat(v2-phone): type Instagram text with ADBKeyboard where setValue is not exact"
```

---

### Task 28: Contingency — `setValue` leaves Send disabled (`D-SETVALUE-ENABLES-SEND-IG` = `no` or `unclear`; C12-12)

**Runs only when Task 1's gate printed `RUN Task 28 (D-SETVALUE-ENABLES-SEND-IG = no)` or `RUN Task 28 (D-SETVALUE-ENABLES-SEND-IG = unclear)`**, right
after Task 22 (after Task 27 when both run). With `yes` this task is skipped.

**Files:**
- Modify: `v2/services/phone/src/application/flows/flow-io.ts`, `v2/services/phone/src/application/flows/app-flow.ts`, `v2/services/phone/src/application/flows/flow-runner.ts`, `v2/services/phone/src/application/flows/com.instagram.android/instagram.flow.ts`, `v2/services/phone/src/composition/flows.ts`, `docs/v2/contracts.md` (C12-12's second bullet is already there marked **Conditional**, D335: it becomes current text)
- Test: `v2/services/phone/src/application/flows/typing-options.spec.ts`

**Interfaces:**
- Consumes: plan 11 `FlowIo.key(code)`, `flowRig`.
- Produces: `FlowKey` gains `'KEYCODE_MOVE_END'`; `AppFlow.keyAfterTyping?: 'KEYCODE_MOVE_END'`; `InstagramFlowOptions.keyAfterTyping`.

Plan 05: "`no`: the flow adds one key event after `setValue` before the Send button counts as enabled". The key moves
the cursor to the end — it changes no text, so `VERIFY_TEXT` still compares the body exactly; `unclear` is treated
as `no` (the key is harmless when Send was already enabled).

- [ ] **Step 1: Write the failing test**

`v2/services/phone/src/application/flows/typing-options.spec.ts`:

```ts
// v2/services/phone/src/application/flows/typing-options.spec.ts — plan 12 Task 28 (D-SETVALUE-ENABLES-SEND-IG = no |
// unclear): after typing, one key event that changes no text, then Send; the fixture app on the simulated phone.
import { flowRig, journalSteps } from '../../../test/support/flow-rig';
import { createFlowRegistry, PRODUCTION_FLOWS } from '../../composition/flows';

describe('step 7 with a key after typing (plan 12 Task 28)', () => {
  it('types, sends KEYCODE_MOVE_END, then taps Send once; the text is unchanged', async () => {
    const rig = await flowRig({ textEntry: 'after-tap-intended' });
    const ctx = await rig.context({}, { flow: { ...rig.flow, keyAfterTyping: 'KEYCODE_MOVE_END' } });
    const before = (rig.sim.adb as unknown as { calls: Array<readonly string[]> }).calls.length;
    expect(await rig.runner.run(ctx)).toMatchObject({ kind: 'settled', settlement: { state: 'SENT' } });
    const keys = (rig.sim.adb as unknown as { calls: Array<readonly string[]> }).calls.slice(before).filter((c) => c[0] === 'input' && c[1] === 'keyevent').map((c) => c[2]);
    expect(keys).toContain('KEYCODE_MOVE_END');
    expect(rig.taps()).toBe(1);
    expect(journalSteps(rig.w, ctx.intent.id)).toEqual(expect.arrayContaining(['SET_TEXT', 'VERIFY_TEXT', 'TAP_DONE', 'VERIFY_BUBBLE']));
  });
});

describe('production Instagram flow under Task 28', () => {
  it('presses KEYCODE_MOVE_END after typing', () => {
    expect(createFlowRegistry(PRODUCTION_FLOWS).get('com.instagram.android')?.keyAfterTyping).toBe('KEYCODE_MOVE_END');
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows/typing-options.spec.ts`
Expected: FAIL — `expect(received).toContain(expected) Expected value: "KEYCODE_MOVE_END"`.

- [ ] **Step 3: Implement**

```diff
--- a/v2/services/phone/src/application/flows/flow-io.ts
+++ b/v2/services/phone/src/application/flows/flow-io.ts
@@ -7,7 +7,8 @@
 import { parseScreenOn } from '../../domain/device/screen';
 import { classifyScreen } from '../../domain/screens/classify-screen';
 
-export type FlowKey = 'KEYCODE_BACK' | 'KEYCODE_HOME' | 'KEYCODE_WAKEUP';
+/** KEYCODE_MOVE_END: plan 12 Task 28's key after typing (moves the cursor, changes no text). */
+export type FlowKey = 'KEYCODE_BACK' | 'KEYCODE_HOME' | 'KEYCODE_WAKEUP' | 'KEYCODE_MOVE_END';
 export interface ScreenRead { pageSource: string; screenClass: ScreenClass; dialogId: string | null }
 export interface FlowIo {
   readonly serial: string;
--- a/v2/services/phone/src/application/flows/app-flow.ts
+++ b/v2/services/phone/src/application/flows/app-flow.ts
@@ -28,6 +28,9 @@
   readonly textEntry: 'prefilled' | 'after-tap-intended';
   /** Gate 9 TEXT_FIDELITY: characters this app path cannot reproduce exactly (spec §7.5 "Metin sadakati"). */
   cannotReproduce(text: string): boolean;
+  /** Plan 12 Task 28 (D-SETVALUE-ENABLES-SEND-IG = no | unclear): one key event after typing that changes no text, so
+   *  the app enables its Send button. */
+  readonly keyAfterTyping?: 'KEYCODE_MOVE_END';
   /** The stable thread key of a record; 'ignore' = broadcast list, community, channel or status (never written,
    *  spec §7.5); null = no stable key in this record (C11-9). */
   threadKeyOf(record: NotificationRecord): ThreadKeyInfo | 'ignore' | null;
--- a/v2/services/phone/src/application/flows/flow-runner.ts
+++ b/v2/services/phone/src/application/flows/flow-runner.ts
@@ -449,6 +449,10 @@
       const el = await ui.find(ctx.flow.data.selectors['composeField'] ?? [], { timeoutMs: this.d.stepTimeoutMs });
       if (!el.ok) return el;
       const typed = await ui.setText(el.value, ctx.intent.text, ctx.grant);
+      if (typed.ok && ctx.flow.keyAfterTyping !== undefined) {
+        const nudged = await r.io.key(ctx.flow.keyAfterTyping);                        // plan 12 Task 28
+        if (!nudged.ok) return nudged;
+      }
       return typed.ok ? ok(el.value) : typed;
     });
     r.composeMayHoldText = true;
```

In `instagram.flow.ts`: in `InstagramFlowOptions` add
```ts
  /** Task 28 (D-SETVALUE-ENABLES-SEND-IG = no | unclear): one key after typing enables Send. */
  keyAfterTyping?: 'KEYCODE_MOVE_END';
```
and in the returned object, after the `textEntry` line, add
`    ...(opts.keyAfterTyping === undefined ? {} : { keyAfterTyping: opts.keyAfterTyping }),`. In `flows.ts`, inside
`INSTAGRAM_FLOW_OPTIONS = {` add `  keyAfterTyping: 'KEYCODE_MOVE_END',`. In `docs/v2/contracts.md` §6.5(e), move the bullet
`plan 12 C12-12, Task 28 (D-SETVALUE-ENABLES-SEND-IG = no | unclear): AppFlow.keyAfterTyping?: …` out of the
`**Conditional** (D335) — typing options of the flow surface` list into a plain paragraph after it, starting `Under
D-SETVALUE-ENABLES-SEND-IG = <recorded value> (plan 12 C12-12, Task 28):`; run `pnpm contracts:check` from `v2/` (exit 0).

- [ ] **Step 4: Run it and see it pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows test/instagram && pnpm --filter @jeeta/phone exec tsc -p tsconfig.json --noEmit`
Expected: `typing-options` 2 passed, the rest green; exit 0.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src/application/flows v2/services/phone/src/composition/flows.ts docs/v2/contracts.md \
  && git commit -m "feat(v2-phone): press one key after typing so Instagram enables Send"
```

---

### Task 29: Contingency — Instagram keeps fewer than 1,000 characters (`D-MAX-TEXT-IG` < 1000; C12-13)

**Runs only when Task 1's gate printed `RUN Task 29 (D-MAX-TEXT-IG = <n> < 1000)`**, right after Task 22. Otherwise
skipped.

**Files:**
- Modify: `docs/v2/contracts.md` (§4.1 `CHANNEL_IMPLEMENTATIONS['INSTAGRAM/phone'].capabilities.maxTextLength`, and C12-13's **Conditional** bullet under §4.1, D335; then `pnpm contracts:extract`)
- Test: `v2/services/phone/test/setup/instagram-max-text.spec.ts`

**Interfaces:**
- Consumes: contracts §4.1; the recorded `D-MAX-TEXT-IG`.
- Produces: the lower limit everywhere it is read (the conversation's `maxReplyLength`, the agent's reply budget, the phone's acceptance gate) — no code changes.

- [ ] **Step 1: Write the failing test**

`v2/services/phone/test/setup/instagram-max-text.spec.ts`:

```ts
// v2/services/phone/test/setup/instagram-max-text.spec.ts — plan 12 Task 29 (D-MAX-TEXT-IG below 1000, C12-13): the
// registry's Instagram text limit is the longest text experiment 5 saw the compose field keep.
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { CHANNEL_IMPLEMENTATIONS } from '@jeeta/contracts';

const DOC = process.env['DEVICE_EXPERIMENTS_MD'] ?? join(__dirname, '..', '..', '..', '..', '..', 'docs', 'v2', 'device-experiments.md');

describe('the Instagram text limit (C12-13)', () => {
  it('equals the recorded D-MAX-TEXT-IG', () => {
    const doc = existsSync(DOC) ? readFileSync(DOC, 'utf8') : '';
    const recorded = Number([...doc.matchAll(/^- `D-MAX-TEXT-IG`: `(\d+)`\s*$/gm)].at(-1)?.[1] ?? 'NaN');   // the newest run wins (Task 1)
    expect(CHANNEL_IMPLEMENTATIONS['INSTAGRAM/phone'].capabilities.maxTextLength).toBe(recorded);
  });
});
```

- [ ] **Step 2: Run it and see it fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/setup/instagram-max-text.spec.ts`
Expected: FAIL — `Expected: <the recorded number> Received: 1000`.

- [ ] **Step 3: Implement**

In `docs/v2/contracts.md`, in the `ts` block whose first line is `// v2/libs/contracts/src/channel/channel.ts (part 1)`,
in `'INSTAGRAM/phone'`'s capabilities replace `maxTextLength: 1_000` with `maxTextLength: <n>` (the recorded
number, e.g. `maxTextLength: 640`), and in the comment above
`CHANNEL_IMPLEMENTATIONS` replace `Instagram 1,000` with `Instagram <n> (D-MAX-TEXT-IG, C12-13)`. Below the block,
remove the bullet `plan 12 C12-13 (its Task 29, only when D-MAX-TEXT-IG < 1000): …` from the list under
`**Conditional** (D335) — the phone limits above change only when …` (if plan 13's C13-14 bullet is no longer in that
list either, delete the list's lead-in line too), and in the header's "Mechanically verified" paragraph replace
`Instagram and WhatsApp text limits 1,000 / 4,096` by the limits now in force. Run from `v2/`:
`pnpm contracts:extract && pnpm contracts:check`.

- [ ] **Step 4: Run it and see it pass; every service that reads the limit**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/setup && pnpm --filter @jeeta/contracts test && pnpm --filter @jeeta/conversation test && pnpm --filter @jeeta/agent test`
Expected: `instagram-max-text` 1 passed; the other lanes green (a test that pinned `1000` for Instagram reads the
constant, not the literal — fix any that pinned the literal to read `CHANNEL_IMPLEMENTATIONS`).

- [ ] **Step 5: Commit**

```bash
git add docs/v2/contracts.md v2/libs/contracts/src v2/services/phone/test/setup/instagram-max-text.spec.ts \
  && git commit -m "feat(v2-contracts): lower Instagram's text limit to what the compose field keeps"
```

---

### Task 30: Contingency — a line feed sends an Instagram message (`D-NEWLINE-SENDS-IG` = `yes`; C12-14)

**Runs only when Task 1's gate printed `RUN Task 30 (D-NEWLINE-SENDS-IG = yes)`**, right after Task 22. With `no`
this task is skipped. The same recorded value is the trigger for plan 08 Task 20 (`SINGLE_PARAGRAPH_CHANNELS` /
`toSingleParagraph`, in `v2/services/agent/src/domain/prompt/single-paragraph.ts`), which makes the agent's Instagram
replies one paragraph.

**Files:**
- Modify: `v2/services/phone/src/composition/flows.ts`; `docs/v2/contracts.md` (C12-14 is already there marked **Conditional**, D335: its block replaces `noticeAppendix` and `maxReplyLength` in the `// v2/libs/contracts/src/conversation/rules.ts` block, and D167 is rewritten; then `pnpm contracts:extract`); `v2/services/conversation/src/application/use-cases/write-outbound-turn.use-case.ts`, `v2/services/conversation/src/application/use-cases/queries.use-case.ts` (plan 07)
- Test: `v2/services/phone/src/application/flows/newline-refusal.spec.ts`, `v2/libs/contracts/test/notice-line-break.spec.ts`

**Interfaces:**
- Consumes: Task 6's `igCannotReproduce(text, { refuseNewlines })`, Task 8's `InstagramFlowOptions.refuseNewlines`; plan 07's `write()` (`const text = body + noticeAppendix(kind, f.settings);`) and the history query (`maxReplyLength(account.capabilities.maxTextLength, settings)`).
- Produces: production Instagram refuses a text with a line feed (`FAILED{false, TEXT_FIDELITY}`); `NOTICE_LINE_BREAK`, `noticeAppendix(kind, s, br?)`, `maxReplyLength(max, s, br?)` (C12-14); the conversation joins Instagram's notice with spaces.

Plan 05: "`yes`: Instagram texts with a newline are refused up front as `FAILED{false, TEXT_FIDELITY}`". The text is
never changed (spec §7.5 "Metin sadakati"), so v2's own appendix (D167 `\n\n<notice>`) must not put a line feed into
an Instagram reply; the agent's own replies with a line feed are refused and surface as attention until the remedy
runs: run plan 08 Task 20 (`SINGLE_PARAGRAPH_CHANNELS` / `toSingleParagraph`) — recorded as a Concern naming that task
in Step 3.

- [ ] **Step 1: Write the failing tests**

`v2/services/phone/src/application/flows/newline-refusal.spec.ts`:

```ts
// v2/services/phone/src/application/flows/newline-refusal.spec.ts — plan 12 Task 30 (D-NEWLINE-SENDS-IG = yes): a line
// feed would send the message early on Instagram, so a text with one is refused up front (acceptance gate 9).
import { createFlowRegistry, PRODUCTION_FLOWS } from '../../composition/flows';

describe('Instagram refuses line feeds under Task 30', () => {
  it('the business flow refuses a text with a line feed and accepts the same text on one line', () => {
    const flow = createFlowRegistry(PRODUCTION_FLOWS).get('com.instagram.android');
    expect(flow?.cannotReproduce('Merhaba\nSiparişiniz yolda')).toBe(true);
    expect(flow?.cannotReproduce('Merhaba. Siparişiniz yolda 🚚')).toBe(false);
  });
});
```

`v2/libs/contracts/test/notice-line-break.spec.ts`:

```ts
// v2/libs/contracts/test/notice-line-break.spec.ts — C12-14 (plan 12 Task 30): on Instagram the notice appendix is
// joined with spaces, so the AI notice never puts a line feed into an Instagram reply.
import { NOTICE_LINE_BREAK, maxReplyLength, noticeAppendix, textLength } from '../src/index';

const s = { aiNoticeText: 'Bu yanıtı yapay zekâ asistanımız yazdı.', privacyNoticeUrl: 'https://example.com/gizlilik' };

describe('noticeAppendix with a channel line break (C12-14)', () => {
  it('keeps the line feeds by default and joins with spaces for Instagram', () => {
    expect(noticeAppendix('AI_NOTICE', s)).toBe('\n\nBu yanıtı yapay zekâ asistanımız yazdı.\nhttps://example.com/gizlilik');
    expect(noticeAppendix('AI_NOTICE', s, NOTICE_LINE_BREAK.INSTAGRAM)).toBe('  Bu yanıtı yapay zekâ asistanımız yazdı. https://example.com/gizlilik');
    expect(noticeAppendix('PRIVACY_ONLY', s, NOTICE_LINE_BREAK.INSTAGRAM)).toBe('  https://example.com/gizlilik');
    expect(noticeAppendix(null, s, ' ')).toBe('');
    expect(NOTICE_LINE_BREAK).toEqual({ EMAIL: '\n', WHATSAPP: '\n', INSTAGRAM: ' ' });
  });
  it('maxReplyLength subtracts the same appendix', () => {
    expect(maxReplyLength(1_000, s, ' ')).toBe(1_000 - textLength(noticeAppendix('AI_NOTICE', s, ' ')));
  });
});
```

- [ ] **Step 2: Run them and see them fail**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows/newline-refusal.spec.ts; pnpm --filter @jeeta/contracts exec jest --config jest.config.cjs test/notice-line-break.spec.ts`
Expected: FAIL — `Expected: true Received: false` (a line feed is accepted); `NOTICE_LINE_BREAK` is undefined.

- [ ] **Step 3: Implement**

1. In `v2/services/phone/src/composition/flows.ts`, inside `INSTAGRAM_FLOW_OPTIONS = {` add `  refuseNewlines: true,`.
2. In `docs/v2/contracts.md` (C12-14 is already there marked **Conditional**, D335): in the block whose first line
   starts with `// v2/libs/contracts/src/conversation/rules.ts`, replace the functions `noticeAppendix` and
   `maxReplyLength` (with the comment line between them) by the body of §6.3(e)'s Conditional block — its doc comment,
   `NOTICE_LINE_BREAK`, `noticeAppendix(kind, s, br = '\n')` and `maxReplyLength(maxTextLength, s, br = '\n')`, without
   its first line `// Conditional (C12-14), not the current shape — …`; then delete that Conditional paragraph (it
   starts `**Conditional** (D335; plan 12 C12-14, D167`) with its block, and write in its place `The conversation passes
   the channel's entry of NOTICE_LINE_BREAK (Instagram joins the appendix with a space: D-NEWLINE-SENDS-IG = yes is
   recorded; plan 12 C12-14, Task 30).` Rewrite D167's decision cell so it states the rule in force — `\n\n<aiNoticeText>[\n<url>]`
   (AI) and `\n\n<url>` (privacy only), each line break being the channel's `NOTICE_LINE_BREAK` (a space on Instagram,
   C12-14, D-NEWLINE-SENDS-IG = yes); `maxReplyLength` subtracts the worst case; lengths in code points — with no
   **Conditional** sentence left in it. In the header's "Mechanically verified" paragraph drop `the two-argument
   noticeAppendix joining with line feeds` from the shapes not in force and `C12-14's notice line break` from the
   Conditional blocks not extracted. Run from `v2/`: `pnpm contracts:extract && pnpm contracts:check`, and
   `grep -c 'Conditional (C12-14)' ../docs/v2/contracts.md` prints `0`.
3. In `v2/services/conversation/src/application/use-cases/write-outbound-turn.use-case.ts` replace
   `    const text = body + noticeAppendix(kind, f.settings);` with
   `    const text = body + noticeAppendix(kind, f.settings, NOTICE_LINE_BREAK[f.account.kind]);` and add
   `NOTICE_LINE_BREAK` to its `@jeeta/contracts` import.
4. In `v2/services/conversation/src/application/use-cases/queries.use-case.ts` replace
   `maxReplyLength(account.capabilities.maxTextLength, settings)` with
   `maxReplyLength(account.capabilities.maxTextLength, settings, NOTICE_LINE_BREAK[account.kind])` and add
   `NOTICE_LINE_BREAK` to its `@jeeta/contracts` import.
5. Append under "Experiment 5" in `docs/v2/device-experiments.md`:
   `- Concern (plan 12 Task 30): a line feed sends on Instagram; v2 refuses such texts and joins its notice with spaces. Remedy: run plan 08 Task 20 (SINGLE_PARAGRAPH_CHANNELS / toSingleParagraph), which makes the agent's Instagram replies one paragraph (until it runs, an agent reply with a line feed fails TEXT_FIDELITY).`

- [ ] **Step 4: Run them and see them pass**

Run from `v2/`: `pnpm --filter @jeeta/phone exec jest --config jest.config.cjs src/application/flows test/registration && pnpm --filter @jeeta/contracts test && pnpm --filter @jeeta/conversation test`
Expected: `newline-refusal` 1 passed, `notice-line-break` 2 passed; every lane green.

- [ ] **Step 5: Commit**

```bash
git add v2/services/phone/src v2/services/phone/test docs/v2/contracts.md docs/v2/device-experiments.md v2/libs/contracts \
  v2/services/conversation/src/application/use-cases/write-outbound-turn.use-case.ts v2/services/conversation/src/application/use-cases/queries.use-case.ts \
  && git commit -m "feat(v2-phone): refuse line feeds on Instagram and join its notice with spaces"
```

---

### Task 31: Contingency — Instagram's message list has no resource id (`DERIVE_LIST_WITHOUT_ID`)

**Runs only when Task 21 Step 3's generator stopped with `DERIVE_LIST_WITHOUT_ID`** (twice, after a second recording).

**Files:**
- Modify: `docs/v2/device-experiments.md` (a Concern), `v2/docs/runbooks/instagram-dm.md` (a note in §2)

**Interfaces:**
- Consumes: Task 21's derivation error; plan 11's C11-5 (`messageListContainerIds` are resource ids).
- Produces: the plan stopped before production registration, with the owner's decision recorded.

C11-5 keeps the classifier and the restriction detector off customer text by resource id; a list without one cannot
be excluded, and a customer quoting "Try Again Later" would then halt the business (Review Focus 2). Keying the
container by class and path is a contract change to plan 11's `DriverData` that this plan does not invent. Nothing
is registered: Instagram stays **yalnız insan**.

- [ ] **Step 1: Confirm the condition**

Run from `v2/`: `UPDATE_DRIVER_DATA=1 pnpm --filter @jeeta/phone exec jest --config jest.config.cjs test/recorded/generate-driver-data.spec.ts 2>&1 | grep -o 'DERIVE_LIST_WITHOUT_ID: [^)]*'`
Expected: `DERIVE_LIST_WITHOUT_ID: <capture>: the message list has no resource id` (or the inbox list).

- [ ] **Step 2: Rule out a bad recording**

Record the business app again (Task 20 Step 2) with the conversation scrolled to its newest message, and run Step 1
again. If the error is gone, return to Task 21.

- [ ] **Step 3: Record the Concern**

Append under "Experiment 5" in `docs/v2/device-experiments.md`:
`- Concern (plan 12 Task 31): Instagram <version>'s message list (or inbox list) has no resource id; C11-5 cannot keep customer text away from the classifier. Plan 12 stops before registering Instagram. Options: a contract change keying containers by class + structural path; another Instagram version. Owner's decision: <decision and date>.`
Add to `v2/docs/runbooks/instagram-dm.md` §2: "If the generator reports `DERIVE_LIST_WITHOUT_ID`, see plan 12 Task 31."

- [ ] **Step 4: Check nothing is registered**

Run from `v2/`: `grep -c "com.instagram" services/phone/src/composition/flows.ts`
Expected: `0`.

- [ ] **Step 5: Commit and stop**

```bash
git add docs/v2/device-experiments.md v2/docs/runbooks/instagram-dm.md \
  && git commit -m "docs(v2-phone): record that Instagram's message list has no resource id"
```

---

### Task 32: Verification — the plan's goal end to end

**Files:**
- None created. This task runs every gate of the plan, the owner's evidence, and opens the pull request.

**Interfaces:**
- Consumes: Tasks 1–24 and each contingency 25–31 whose condition held.
- Produces: a green branch `feat/v2-12-instagram-dm` and its pull request.

- [ ] **Step 1: The experiment gate and the contingencies**

Run from `v2/`: `node tools/experiments-gate/check-instagram-experiments.mjs && git log --oneline main..HEAD`
Expected: exit 0; for every printed `RUN Task <n>` the log shows that task's commit.

- [ ] **Step 2: Clean install and the workspace gates**

Run from `v2/`:

```bash
pnpm install --frozen-lockfile && pnpm generate && pnpm check:catalog && pnpm contracts:check && pnpm build && pnpm typecheck && pnpm lint \
  && pnpm arch && pnpm arch:test && pnpm scan:test-data
```

Expected: `Lockfile is up to date` (no dependency was added); the generated contracts in sync; build, type-check and
`eslint .` silent; `✔ no dependency violations found`; the architecture lane green, including plan 01c's
`phone-send-tap.arch.spec.ts`; `scan:test-data` exits 0 over every test-data file (the fixtures included).

- [ ] **Step 3: Unit lanes**

Run from `v2/`:

```bash
pnpm --filter @jeeta/phone test && pnpm --filter @jeeta/monitor test && pnpm --filter @jeeta/phone-experiments test \
  && pnpm --filter @jeeta/test-kit test && pnpm --filter @jeeta/contracts test && pnpm --filter @jeeta/console test \
  && pnpm --filter @jeeta/console build
```

Expected: every run ends with `0 failed` and no skipped test; among them this plan's suites — `ig-data` 2,
`thread-parser` 6, `inbox-parser` 6, `notification` 7, `ig-sim` 3, `reply-target` 1, `reconcile-titled-rows` 4,
`instagram.flow` 7, `instagram-lite.flow` 1, `login-check` 3, `request-message-acceptance.use-case` 2, `accept-message-request-job.use-case` 1, `derive` 10,
`generate-driver-data` 2 (1 under Task 26), `recorded-conformance` 1 + 7 per recorded version, `flows.instagram` 2 (3
under Task 26), `instagram-dm.goal` 4, `plan12-setup` 5; monitor `phone-probe.bus-adapter` 3, `phone-probe.scenario` 12,
`phone-probes` 1; experiments `sanitise-fixture` 6, `record-instagram` 3; test-kit `personal-data.masked-words` 2 (and
plan 01c's `personal-data` unchanged); console `PhoneScreen` 9 and `ContactActions` 4; Vite prints `✓ built in`.

- [ ] **Step 4: Contract and component lanes (Docker: PostgreSQL 16.15, NATS 2.15)**

Run from `v2/`: `pnpm --filter @jeeta/phone test:contract && pnpm --filter @jeeta/monitor test:contract`
Expected: `0 failed` — plan 11's channel-gateway laws and component test, plan 03/09's monitor suites, unchanged by
this plan (no table, subject or route was added; C12-6's widened request schema was already in the contracts, D326,
and the laws' `accept-message-request` case still passes with a `threadId`).

- [ ] **Step 5: The owner's evidence on the real phone**

`docs/v2/device-experiments.md` holds the Instagram row of experiment 8 (Task 23: `2 passed`) and experiment 7's
counts (Task 24: the required turns, ≥ 99 % passed, zero wrong sends, the validation time); Telefon shows the business
Instagram version `(doğrulandı)`; the board shows `monitor.probe:INSTAGRAM-transport` up and no red `phone.app`,
`phone.app-version`, `phone.unknown-dialog` for the Instagram accounts; the "jeeta-instagram" dead-man check on
healthchecks.io is green (runbook §5 step 5); the runbook's §6 checks 1–5 were done (check 1: median detection ≤ 5 s).

- [ ] **Step 6: Scope and hygiene checks**

Run from the repository root:

```bash
grep -rnE "com\.instagram[^\"']*:id/" v2/services/phone/src --include='*.ts' | grep -vE '/com\.instagram\.(android|lite)/(recorded-data|selectors)\.ts:'; echo "hand-written Instagram selector hits: $?"
grep -rlE 'JRC-[0-9a-f]{8}-[0-9]{2}' v2/services/phone/test/fixtures | wc -l
git status --short desktop/ backend/ frontend/ | wc -l
git log --format=%B main..HEAD | grep -ciE 'co-authored|generated with|claude|anthropic'
grep -rn "accountRoleOf\|typeOnRawAdb\|keyAfterTyping\|NOTICE_LINE_BREAK" v2/libs/contracts/src v2/services/phone/src --include='*.ts' -l | wc -l
```

Expected: nothing before `hand-written Instagram selector hits: 1` (every Instagram id is in a generated module); a
number ≥ 1 (the fixtures hold only the run's own tokens as message texts); `0` (v1 untouched); `0` (no AI trailer or
marker in any commit); `0` unless contingencies 26–28 or 30 ran (then the files they name).

- [ ] **Step 7: Supervision is part of done**

The phone service's heartbeat and health are plan 11's; this plan adds no port. Check on the board, with the phone
idle: per Instagram account `phone.app`, `phone.app-version`, `phone.unknown-dialog` (+ `phone.probe-marker`,
`phone.channel` for the business account) green; the monitor's `monitor.probe:INSTAGRAM-transport` and
`monitor.probe-evidence:INSTAGRAM-transport` green after the canary, `monitor.probe-class:INSTAGRAM` green (a
`PROBE_SIDE` failure turns it red with "gözetim kör: prob hesabı", never K3 `down`).

- [ ] **Step 8: Open the pull request**

```bash
git push -u origin feat/v2-12-instagram-dm
gh pr create --base main --title "v2 phone: Instagram DM (plan 12)" \
  --body "Plan 12: Instagram and Instagram Lite drivers from recorded, sanitised fixtures (recorder, derivation, generated data), message requests accepted by conversation key, the monitor's phone probe scenario (Instagram), the canary and the real-app fallback drill."
```

Expected: the PR URL; CI green (type-check, lint, architecture, unit, contract, console). The PR body carries no AI
trailer or marker.

**Deliberately not in this plan:**

- WhatsApp: the WhatsApp Business driver, its probe app and the `WHATSAPP` entry of `PHONE_PROBE_KINDS` — plan 13
  (it reuses Tasks 15–17 and this plan's recorder).
- Per-chat mute detection inside Instagram (spec §7.5 "Sessize alınmış iş sohbeti bir alarm durumudur … tanınamıyorsa
  (Instagram'da olabilir) kurulum runbook'u 'hiçbir sohbeti sessize alma' kuralını koyar ve denetim yapılmaz"; D330):
  no recording step captures Instagram's muted-chat marker, so the Instagram driver leaves `ChatListRow.muted` absent
  and a single muted Instagram chat raises no alarm; the runbook's set-up rule (§3) and §6 check 5 take the check's
  place. An app-level mute does raise one (plan 11). WhatsApp's marker is recorded by plan 13 (C13-4).
- Passive logout detection from Instagram's notifications (`loggedOutNotificationTexts` stays empty: the notice cannot
  be provoked and recorded safely). A lost session is seen by the active login check (C12-2: two inconclusive checks a
  minute apart after 30 idle minutes → `loggedIn: false`), by a flow's classifier, or by failing probes — spec B2's
  "≤ 35 dk" branch, never the "saniyeler" one.
- Recording Instagram's login screen, a real restriction screen and its dialogs: they cannot be provoked without
  risking the accounts. The restriction wording is seeded (C12-10); an unknown dialog follows plan 11's policy.
- Inbox scrolling: a row is searched on the first screen of the inbox, its folders and the requests folder; a
  conversation pushed below fails `ROW_NOT_FOUND` (retriable) until its next message brings it to the top.
- Edits and unsends as their own kinds (`EDIT`, `DELETE`): a vanished notification triggers plan 11's reconciliation,
  and the screen read is the truth.
- Sending media, voice notes, reactions or story replies: v2 sends text only.
- A second phone for the probe (spec §7.5's last fallback): not needed with `lite` or `work-profile`.
